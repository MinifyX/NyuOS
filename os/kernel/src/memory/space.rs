// SPDX-License-Identifier: GPL-2.0-or-later
//! Adressraum eines Programms.
//!
//! Die untere Hälfte gehört dem Programm, die obere ist der Kernel und für Programme
//! gesperrt. Auf CPUs mit Meltdown-Lücke reicht diese Sperre nicht: Dort bekommt jeder
//! Prozess eine zweite Tabelle, in der vom Kernel nur der Einstieg zu sehen ist.
//! Umgeschaltet wird beim Ein- und Ausstieg in `interrupts`.
use super::{frames, image::{Fresh, Lazy}, paging::{self, Evict, Rights}, pointer, shared, section::{Section, GROUP}, user, LARGE_PAGE, PAGE};
use crate::{fat::{self, File}, inspect::Usage, job::Job, random};
use alloc::{boxed::Box, collections::BTreeMap, sync::Arc, vec::Vec};
use core::sync::atomic::Ordering::Relaxed;
use nt::Status;

/// Adressen werden wie bei Windows in Schritten von 64 KiB vergeben.
pub const GRANULARITY: u64 = 0x1_0000;

/// Physische Adressen der obersten Tabellen: im Kernel und im Programm. Die zweite ist 0,
/// wenn beide dieselbe benutzen dürfen.
#[derive(Clone, Copy, PartialEq)]
pub struct Roots {
    pub kernel: u64,
    pub user: u64,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum State {
    Free,
    Reserved,
    Committed,
}
pub struct Region {
    pub start: u64,
    pub end: u64,
    /// Anfang der Reservierung, zu der er gehört.
    pub base: u64,
    pub state: State,
    pub rights: Option<Rights>,
    /// Ansicht eines Abschnitts
    pub mapped: bool,
    /// Programm oder Bibliothek
    pub image: bool,
    /// Placeholder
    pub vacant: bool,
}

/// Eingeblendeter Teil eines Abschnitts
struct View {
    section: Arc<Section>,
    /// Stelle im Abschnitt
    offset: u64,
    /// Mehr als beim Einblenden erlaubt war, lässt sich später nicht herausholen.
    limit: Rights,
    /// Nur bei Dateien, deren Seiten erst bei Bedarf kommen: ab welcher Stelle der Ansicht welche Rechte gelten.
    /// Nachbarn unterscheiden sich immer.
    rights: Option<BTreeMap<u64, Rights>>,
    /// Hier sucht `reclaim` weiter.
    hand: u64,
}
/// So oft dürfen die Rechte innerhalb einer Ansicht wechseln. Die Liste liegt im Speicher des Kernels.
const MAX_CHANGES: usize = 1024;
impl View {
    /// `None`, wenn alle Seiten schon da sind
    fn rights_at(&self, at: u64) -> Option<Rights> {
        self.rights.as_ref()?.range(..=at).next_back().map(|(_, &rights)| rights)
    }
    fn set_rights(&mut self, start: u64, end: u64, new: Rights) -> Result<(), Status> {
        let (before, after) = (start.checked_sub(1).and_then(|at| self.rights_at(at)), self.rights_at(end));
        let Some(rights) = &mut self.rights else { return Ok(()) };
        if rights.len() - rights.range(start..=end).count() + 2 > MAX_CHANGES {
            return Err(Status::NO_MEMORY);
        }
        while let Some((&at, _)) = rights.range(start..=end).next() {
            rights.remove(&at);
        }
        if before != Some(new) {
            rights.insert(start, new);
        }
        if let Some(after) = after.filter(|&after| after != new) {
            rights.insert(end, after); // hinter dem Ende der Ansicht stört er nicht
        }
        Ok(())
    }
    /// Schreibt eine ausgeblendete Seite zurück, wenn nötig, und gibt sie dem Abschnitt.
    fn give_back(&self, at: u64, dirty: bool, always: bool) -> Result<(), Status> {
        let offset = self.offset + at;
        let saved = if dirty { self.section.save(offset) } else { Ok(()) };
        if saved.is_ok() || always {
            self.section.give_back(offset, &[1]);
        }
        saved
    }
}
/// Wie jemand einen Abschnitt sehen will
#[derive(Clone, Copy)]
pub struct Look {
    /// Wunschadresse oder 0
    pub base: u64,
    pub offset: u64,
    pub size: u64,
    pub rights: Rights,
    /// Eigene Kopie: Änderungen sieht sonst niemand.
    pub copy: bool,
    /// Takes the place of the placeholder at `base`.
    pub replace: bool,
}

/// Wo etwas liegen darf: ab `low`, vor `high`, auf einer durch `step` teilbaren Stelle
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reach {
    pub low: u64,
    pub high: u64,
    pub step: u64,
}

/// Ranges that came into being as placeholders
#[derive(Clone, Copy, PartialEq)]
enum Holder {
    /// Still one: nothing is in it, and nothing else gets in.
    Empty,
    /// Memory or a view took its place, and it can come back.
    Filled,
}

pub struct Space {
    roots: Roots,
    /// Vergebene Bereiche: Anfang -> Ende.
    regions: BTreeMap<u64, u64>,
    /// Which of them are or were placeholders
    holders: BTreeMap<u64, Holder>,
    /// Welche davon Ansichten sind
    views: BTreeMap<u64, View>,
    /// Und welche davon Programme und Bibliotheken. Bei großen steht dabei, woher die fehlenden Seiten kommen.
    images: BTreeMap<u64, Option<Box<Lazy>>>,
    /// Where libraries were loaded so far, also by the starter if it is the same program. They go there again.
    places: Vec<(fat::Version, u64)>,
    /// Where those of the starter lie. Nothing without a fixed address goes there until one of them is loaded.
    kept: BTreeMap<u64, u64>,
    /// So viele Seiten aus Dateien sind gerade eingeblendet.
    loaded: usize,
    /// Ab hier wird ohne Wunschadresse gesucht, in jedem Prozess woanders.
    base: u64,
    /// Eigene Seiten, dauerhaft eingeblendete aus Abschnitten, reservierte Bytes. Davon lebt `usage`.
    own: usize,
    shared: usize,
    size: u64,
    usage: Arc<Usage>,
    /// Darüber wird nichts vergeben. Bei 32-Bit-Programmen liegt das weit vor `user::END`.
    limit: u64,
    /// Der Job, dessen Grenzen gelten, und die Nummer des Prozesses darin
    job: Option<(Arc<Job>, u32)>,
    /// Gab es hier schon Seiten, die beschreibbar und ausführbar sein sollen?
    turns: bool,
}

fn round_up(value: u64, to: u64) -> Option<u64> {
    Some(value.checked_add(to - 1)? & !(to - 1))
}

impl Space {
    pub fn new() -> Option<Self> {
        Some(Space {
            roots: paging::new_roots()?,
            regions: BTreeMap::new(),
            holders: BTreeMap::new(),
            views: BTreeMap::new(),
            images: BTreeMap::new(),
            places: Vec::new(),
            kept: BTreeMap::new(),
            loaded: 0,
            own: 0,
            shared: 0,
            size: 0,
            usage: Arc::default(),
            base: random::below(1 << 26) * GRANULARITY + (1 << 32),
            limit: user::END,
            job: None,
            turns: false,
        })
    }
    /// Der Prozess kommt in einen Job. `joined` sind die, die ihn bisher nicht hatten.
    pub fn join(&mut self, job: Arc<Job>, process: u32, joined: &[Arc<Job>]) {
        joined.iter().for_each(|job| job.count(self.own as u64));
        self.job = Some((job, process));
    }
    /// Für ein 32-Bit-Programm: Alles muss unter 4 GiB liegen. `large`: Es kommt mit Adressen ab 2 GiB zurecht.
    /// Nur, solange noch nichts vergeben ist.
    pub fn restrict(&mut self, large: bool) {
        assert!(self.regions.is_empty());
        self.limit = if large { 0xffff_0000 } else { 0x7ffe_0000 };
        self.base = user::START + random::below(256) * GRANULARITY;
    }
    pub fn is_32(&self) -> bool {
        self.limit <= 1 << 32
    }

    pub fn usage(&self) -> Arc<Usage> {
        self.usage.clone()
    }
    fn note(&self) {
        self.usage.set(self.own, self.shared + self.loaded, self.size);
    }
    /// Ist etwas aus dieser Datei eingeblendet?
    pub fn uses(&self, file: &File) -> bool {
        self.views.values().any(|view| view.section.is_of(file)) || self.images.values().flatten().any(|lazy| lazy.section.is_of(file))
    }

    pub fn roots(&self) -> Roots {
        self.roots
    }

    fn is_free(&self, start: u64, end: u64) -> bool {
        !shared::meets(start, end) && self.regions.range(..end).next_back().is_none_or(|(_, &last)| last <= start)
    }

    /// Reserviert einen Bereich an einer festen Adresse.
    pub fn reserve_at(&mut self, start: u64, size: u64) -> Result<(), Status> {
        let end = start.checked_add(size).ok_or(Status::INVALID_PARAMETER)?;
        if size == 0 || start % PAGE != 0 || start < user::START || end > self.limit {
            return Err(Status::INVALID_PARAMETER);
        }
        if !self.is_free(start, end) {
            return Err(Status::CONFLICTING_ADDRESSES);
        }
        self.regions.insert(start, end);
        self.size += size;
        self.note();
        // Whoever wants exactly this place gets it, and then nobody has to keep it free any longer.
        while let Some((&place, _)) = self.kept.range(..end).next_back().filter(|&(_, &last)| last > start) {
            self.kept.remove(&place);
        }
        Ok(())
    }
    /// The last range that begins before `end`, used or with `kept` also kept free
    fn last_before(&self, end: u64, kept: bool) -> Option<(u64, u64)> {
        let last = |ranges: &BTreeMap<u64, u64>| ranges.range(..end).next_back().map(|(&start, &end)| (start, end));
        last(&self.regions).max(if kept { last(&self.kept) } else { None })
    }

    /// This whole reservation is a placeholder now.
    pub fn hold(&mut self, start: u64) {
        self.holders.insert(start, Holder::Empty);
    }
    /// Takes the place of a placeholder. It has to fit exactly.
    pub fn fill(&mut self, start: u64, size: u64) -> Result<(), Status> {
        if self.regions.get(&start) != start.checked_add(size).as_ref() {
            return Err(Status::CONFLICTING_ADDRESSES);
        }
        match self.holders.get_mut(&start) {
            Some(holder @ Holder::Empty) => *holder = Holder::Filled,
            _ => return Err(Status::CONFLICTING_ADDRESSES),
        }
        Ok(())
    }
    /// Makes this part a placeholder of its own, and with it the parts before and behind it separate. What was in it is gone.
    pub fn split(&mut self, start: u64, end: u64) -> Result<(), Status> {
        let (&base, &last) = self.regions.range(..=start).next_back().filter(|(_, &last)| start < last).ok_or(Status::MEMORY_NOT_ALLOCATED)?;
        if start >= end || end > last {
            return Err(Status::UNABLE_TO_FREE_VM);
        }
        let Some(&holder) = self.holders.get(&base) else { return Err(Status::CONFLICTING_ADDRESSES) };
        if self.views.contains_key(&base) {
            return Err(Status::UNABLE_TO_DELETE_SECTION); // A view only goes as a whole.
        }
        if holder == Holder::Empty && (base, last) == (start, end) {
            return Err(Status::CONFLICTING_ADDRESSES); // It already is one.
        }
        self.decommit(start, end);
        for (from, to, holder) in [(base, start, holder), (start, end, Holder::Empty), (end, last, holder)] {
            if from < to {
                self.regions.insert(from, to);
                self.holders.insert(from, holder);
            }
        }
        Ok(())
    }
    /// Makes one placeholder out of several that lie side by side and cover exactly this range.
    pub fn merge(&mut self, start: u64, end: u64) -> Result<(), Status> {
        // There may be any number of them, so they do not go into a list.
        let (mut at, mut parts) = (start, 0);
        while at < end && self.is_empty(at) {
            parts += 1;
            at = self.regions[&at];
        }
        if at != end || parts < 2 {
            return Err(Status::CONFLICTING_ADDRESSES);
        }
        let mut at = self.regions[&start];
        while at < end {
            self.holders.remove(&at);
            at = self.regions.remove(&at).unwrap_or(end);
        }
        self.regions.insert(start, end);
        Ok(())
    }

    /// Reserviert den nächsten freien Bereich.
    pub fn reserve(&mut self, size: u64) -> Result<u64, Status> {
        let mut at = self.base;
        // Mit 32 Bit ist der Platz knapp, da zählt auch, was vor dem zufälligen Anfang liegt.
        self.reserve_after(&mut at, size).or_else(|status| match self.is_32() {
            true => { at = user::START; self.reserve_after(&mut at, size) }
            false => Err(status),
        })?;
        Ok(at)
    }
    fn reserve_after(&mut self, place: &mut u64, size: u64) -> Result<(), Status> {
        *place = [true, false].iter().find_map(|&kept| self.search(*place, self.limit, GRANULARITY, size, kept)).ok_or(Status::NO_MEMORY)?;
        self.reserve_at(*place, size).map_err(|_| Status::NO_MEMORY)
    }
    fn search(&self, from: u64, high: u64, step: u64, size: u64, kept: bool) -> Option<u64> {
        let mut at = round_up(from, step)?;
        loop {
            let end = at.checked_add(size).filter(|&end| end <= high)?;
            let taken = match shared::meets(at, end) {
                true => shared::END,
                false => self.last_before(end, kept).map_or(0, |(_, last)| last),
            };
            if taken <= at {
                return Some(at);
            }
            at = round_up(taken, step)?;
        }
    }

    /// Sucht einen freien Platz in diesen Grenzen, am liebsten dort, wo auch ohne Wunsch gesucht wird. Reserviert ist er damit noch nicht.
    pub fn find(&self, size: u64, reach: Reach) -> Option<u64> {
        let (low, high) = (reach.low.max(user::START), reach.high.min(self.limit));
        [true, false].iter().find_map(|&kept| {
            let search = |from: u64| self.search(from, high, reach.step, size, kept);
            Some(self.base).filter(|&base| base > low).and_then(search).or_else(|| search(low))
        })
    }

    /// Reserviert an einer zufälligen Stelle, für Programme und Stapel.
    pub fn reserve_random(&mut self, size: u64) -> Result<u64, Status> {
        if self.is_32() {
            return self.reserve_high(size);
        }
        for _ in 0..16 {
            let start = user::START + random::below((user::END - user::START) / GRANULARITY)
                * GRANULARITY;
            if self.last_before(start + size, true).is_none_or(|(_, last)| last <= start) && self.reserve_at(start, size).is_ok() {
                return Ok(start);
            }
        }
        self.reserve(size)
    }

    /// Mit 32 Bit von oben her, nur wenige MiB verschoben. Lägen Programme und Stapel überall verstreut, fände ein großer
    /// Block keinen Platz mehr am Stück.
    fn reserve_high(&mut self, size: u64) -> Result<u64, Status> {
        // Zuerst unter 2 GiB, das vertragen alle Programme. Darüber nur, wenn unten nichts mehr frei ist.
        let slack = random::below(128) * GRANULARITY;
        self.reserve_below(self.limit.min(shared::START), size, slack).or_else(|_| self.reserve_below(self.limit, size, slack))
    }
    fn reserve_below(&mut self, mut top: u64, size: u64, slack: u64) -> Result<u64, Status> {
        while let Some((start, _)) = self.last_before(top, true).filter(|&(_, end)| top.saturating_sub(end) < size + slack) {
            top = start;
        }
        let start = top.checked_sub(size + slack).map(|start| start & !(GRANULARITY - 1)).filter(|&start| start >= user::START);
        match start {
            Some(start) if self.reserve_at(start, size).is_ok() => Ok(start),
            _ => self.reserve(size),
        }
    }

    /// Liegt der Bereich vollständig in einer einzigen Reservierung? A placeholder is none yet.
    pub fn contains(&self, start: u64, end: u64) -> bool {
        start < end && self.regions.range(..=start).next_back().is_some_and(|(base, &e)| end <= e && !self.is_empty(*base))
    }
    /// Does a placeholder begin here that nothing took the place of?
    fn is_empty(&self, start: u64) -> bool {
        self.holders.get(&start) == Some(&Holder::Empty)
    }
    /// Reserved, or a placeholder
    pub fn is_taken(&self, address: u64) -> bool {
        self.regions.range(..=address).next_back().is_some_and(|(_, &end)| address < end)
    }

    /// Belegt die Seiten von `start` bis `end` mit geleertem Speicher. Schon belegte
    /// behalten ihren Inhalt und bekommen die neuen Rechte.
    pub fn commit(&mut self, start: u64, end: u64, rights: Rights) -> Result<(), Status> {
        if !self.contains(start, end) {
            return Err(Status::CONFLICTING_ADDRESSES);
        }
        if self.view(start).is_some() {
            return self.protect(start, end, rights).map(|_| ()); // schon belegt
        }
        self.complete(start, end)?;
        self.allow_turns(rights);
        let wanted = ((end - start) / PAGE) as usize;
        if wanted > frames::user_pages() {
            // Dazu kommen die Seitentabellen.
            self.reclaim(wanted + wanted / 512 + 16 - frames::user_pages());
        }
        if let Some((job, process)) = &self.job {
            let more = wanted as u64 - unsafe { paging::count_user(self.roots, start, end) };
            job.take(*process, self.own as u64, more)?;
            match unsafe { paging::commit_user(self.roots, start, end, rights) } {
                Ok(added) => self.own += added,
                Err(status) => {
                    job.give_back(more);
                    return Err(status);
                }
            }
        } else {
            self.own += unsafe { paging::commit_user(self.roots, start, end, rights) }?;
        }
        self.note();
        Ok(())
    }

    pub fn decommit(&mut self, start: u64, end: u64) {
        let [own, shared] = unsafe { paging::unmap_user(self.roots, start, end) };
        (self.own, self.shared) = (self.own - own, self.shared - shared);
        if let Some((job, _)) = &self.job {
            job.give_back(own as u64);
        }
        self.note();
    }

    /// Anfang der Ansicht, zu der diese Adresse gehört
    pub fn view(&self, address: u64) -> Option<u64> {
        let (&start, &end) = self.regions.range(..=address).next_back()?;
        (address < end && self.views.contains_key(&start)).then_some(start)
    }

    pub fn is_image(&self, address: u64) -> bool {
        self.regions.range(..=address).next_back().is_some_and(|(start, &end)| address < end && self.images.contains_key(start))
    }

    /// Zu welchem Programm oder welcher Bibliothek gehört diese Adresse? Anfang und Pfad, der fehlt beim Programm selbst.
    pub fn image_at(&self, address: u64) -> Option<(u64, Option<Vec<u16>>)> {
        let (&start, &end) = self.regions.range(..=address).next_back()?;
        let lazy = self.images.get(&start).filter(|_| address < end)?;
        Some((start, lazy.as_ref().and_then(|lazy| lazy.section.image()).map(File::path)))
    }

    /// Blendet einen Teil eines Abschnitts ein. `look` ist schon gegen Größe und Rechte geprüft.
    pub fn map(&mut self, section: Arc<Section>, look: Look) -> Result<u64, Status> {
        let Look { base, offset, size, rights, copy, replace } = look;
        let start = match base {
            _ if replace => self.fill(base, size).map(|_| base)?,
            0 => self.reserve(size)?,
            _ => self.reserve_at(base, size).map(|_| base)?,
        };
        let end = start + size;
        if section.is_file() && !copy {
            let rights_now = Some(BTreeMap::from([(0, rights)]));
            self.views.insert(start, View { section, offset, limit: rights, rights: rights_now, hand: 0 });
            return Ok(start);
        }
        let fill = |space: &mut Self| {
            if copy {
                space.commit(start, end, Rights::Write)?;
            }
            for at in (0..size).step_by(GROUP * PAGE as usize).filter(|_| section.is_file()) {
                let mut pages = [0; GROUP];
                let pages = &mut pages[..((size - at) / PAGE).min(GROUP as u64) as usize];
                section.take(offset + at, 0, pages)?;
                // Fehlte der Platz für manche, kommen sie einzeln.
                let result = (0..pages.len()).filter(|&i| pages[i] == 0).collect::<Vec<_>>().into_iter()
                    .try_for_each(|i| section.take(offset + at + i as u64 * PAGE, 0, &mut pages[i..=i]));
                let targets = (start + at..).step_by(PAGE as usize);
                let result = result.and_then(|_| pages.iter().zip(targets).try_for_each(|(&page, address)| {
                    let target = space.page(address)?;
                    unsafe { pointer(target).copy_from_nonoverlapping(pointer(page), PAGE as usize) };
                    Ok(())
                }));
                section.give_back(offset + at, pages);
                result?;
            }
            for at in (0..size).step_by(PAGE as usize).filter(|_| !section.is_file()) {
                let page = section.page(offset + at);
                if copy {
                    let target = space.page(start + at)?;
                    unsafe { pointer(target).copy_from_nonoverlapping(pointer(page), PAGE as usize) };
                } else {
                    unsafe { paging::map_shared(space.roots, start + at, page, rights)? };
                    space.shared += 1;
                }
            }
            if copy && rights != Rights::Write {
                space.protect(start, end, rights)?;
            }
            Ok(())
        };
        if let Err(status) = fill(self) {
            let _ = if replace { self.split(start, end) } else { self.release(start).map(|_| ()) };
            return Err(status);
        }
        self.views.insert(start, View { section, offset, limit: if copy { Rights::Write } else { rights }, rights: None, hand: 0 });
        Ok(start)
    }

    /// Zeigt dieser Bereich irgendwo auf eine Datei, deren Seiten erst bei Bedarf kommen?
    pub fn is_lazy(&self, start: u64, length: u64) -> bool {
        let end = start.saturating_add(length);
        // Beim Umschalten braucht es dieselben Sperren wie beim Holen.
        self.turns || self.images.range(..end).rev().take_while(|(image, _)| self.regions[image] > start).any(|(_, lazy)| lazy.is_some())
            || self.views.range(..end).rev().take_while(|(view, _)| self.regions[view] > start).any(|(_, view)| view.rights.is_some())
    }

    /// Schaltet eine Seite um, die beschreibbar und ausführbar sein soll. `false`, wenn es keine ist.
    pub fn turn(&mut self, address: u64, write: bool) -> bool {
        self.turns && unsafe { paging::turn(self.roots.kernel, address, write) }
    }
    fn allow_turns(&mut self, rights: Rights) {
        self.turns |= rights == Rights::Both;
    }

    /// Holt die Seite einer eingeblendeten Datei und gleich ihre Nachbarn. `false`, wenn es hier nichts zu holen gibt
    /// oder der Zugriff verboten ist.
    pub fn load(&mut self, address: u64, write: bool) -> Result<bool, Status> {
        if address & !(PAGE - 1) == shared::START {
            if !write && self.page(shared::START).is_err() {
                let page = shared::page().ok_or(Status::NO_MEMORY)?;
                unsafe { paging::map_shared(self.roots, shared::START, page, Rights::Read)? };
                self.usage.clock.store(true, Relaxed);
            }
            return Ok(!write);
        }
        let Some(start) = self.view(address) else {
            return match self.lazy(address) {
                Some((base, _)) => self.load_image(base, address, write),
                None => Ok(write && self.turn(address, true)),
            };
        };
        let end = self.regions[&start];
        match self.views[&start].rights_at(address - start) {
            None => return Ok(false),
            Some(rights) if write && rights != Rights::Write => return Ok(false),
            _ => {}
        }
        if self.page(address & !(PAGE - 1)).is_ok() {
            return Ok(true); // Ein anderer Thread war schneller.
        }
        // Ein Viertel des Speichers bleibt möglichst für alles andere frei. Einen kleinen Teil behält trotzdem jeder,
        // sonst läse er dieselben Seiten immer wieder. Erst wenn es ganz eng wird, muss auch davon etwas weg.
        let (free, all) = (frames::user_pages(), frames::all_pages());
        if free < 512 {
            self.reclaim(256);
        } else if free < all / 4 && self.loaded > all / 32 {
            self.reclaim(2 * GROUP);
        }
        let view = &self.views[&start];
        // Ansichten beginnen im Speicher und in der Datei auf 64 KiB genau.
        let first = address & !(GROUP as u64 * PAGE - 1);
        let (needed, count) = ((address - first) / PAGE, ((end - first) / PAGE).min(GROUP as u64));
        let mut pages = [0; GROUP];
        let pages = &mut pages[..count as usize];
        let offset = view.offset + (first - start);
        view.section.take(offset, needed as usize, pages)?;
        let (mut result, mut count) = (Ok(true), 0);
        for (i, &page) in pages.iter().enumerate().filter(|(_, &page)| page != 0) {
            let at = i as u64 * PAGE;
            let rights = view.rights_at(first + at - start).unwrap_or(Rights::Read);
            let mapped = match self.page(first + at) {
                Ok(_) => Err(Status::CONFLICTING_ADDRESSES), // schon da
                Err(_) => unsafe { paging::map_shared(self.roots, first + at, page, rights) },
            };
            count += usize::from(mapped.is_ok());
            if let Err(status) = mapped {
                view.section.give_back(offset + at, &[page]);
                if i as u64 == needed {
                    result = Err(status);
                }
            }
        }
        self.loaded += count;
        self.usage.faults.fetch_add(1, Relaxed);
        self.note();
        result
    }

    /// Die große Bibliothek an dieser Adresse, falls deren Seiten erst bei Bedarf kommen
    fn lazy(&self, address: u64) -> Option<(u64, &Lazy)> {
        let (&base, &end) = self.regions.range(..=address).next_back()?;
        Some((base, self.images.get(&base).filter(|_| address < end)?.as_deref()?))
    }
    fn load_image(&mut self, base: u64, address: u64, write: bool) -> Result<bool, Status> {
        let page = address & !(PAGE - 1);
        if let Some(rights) = paging::rights_at(self.roots.kernel, page) {
            // Schon da: Ein anderer Thread war schneller, oder es ist wirklich verboten.
            return Ok(match rights {
                Rights::Nothing | Rights::Guard => false,
                Rights::Both if write => self.turn(address, true),
                Rights::Write => true,
                _ => !write,
            });
        }
        // Was beschreibbar ist, war von Anfang an da.
        let Some(part) = self.images[&base].as_ref().and_then(|lazy| lazy.part(page - base)).filter(|_| !write) else { return Ok(false) };
        let group = GROUP as u64 * PAGE;
        let first = page / group * group;
        let (from, to) = (first.max(base + part.start), (first + group).min(base + part.end));
        if frames::user_pages() < 512 {
            self.reclaim(256);
        }
        // Scheitert es nur an einem Nachbarn, dann ohne ihn.
        match self.bring(base, from, to) {
            Err(status) if status != Status::PROCESS_IS_TERMINATING => self.bring(base, page, page + PAGE)?,
            result => result?,
        }
        self.usage.faults.fetch_add(1, Relaxed);
        Ok(true)
    }
    /// Holt, was von `start` bis `end` noch fehlt. Das sind höchstens `GROUP` Seiten desselben Teils.
    fn bring(&mut self, base: u64, start: u64, end: u64) -> Result<(), Status> {
        let Some(lazy) = &self.images[&base] else { return Ok(()) };
        let count = ((end - start) / PAGE) as usize;
        let missing: Vec<usize> = (0..count).filter(|&i| paging::rights_at(self.roots.kernel, start + i as u64 * PAGE).is_none()).collect();
        let mut fresh = Fresh([0; GROUP]);
        for &i in &missing {
            fresh.0[i] = frames::allocate_user().ok_or(Status::NO_MEMORY)?;
        }
        let Some(&last) = missing.last() else { return Ok(()) };
        lazy.fill(start - base, &fresh.0[..=last], &|at, bytes| self.read(base + at, bytes))?;
        // Sie zählen wie jede andere Seite des Programms, auch für die Grenzen seines Jobs.
        if let Some((job, process)) = &self.job {
            job.take(*process, self.own as u64, missing.len() as u64)?;
        }
        let mut result = Ok(());
        let mut added = 0;
        for &i in &missing {
            let address = start + i as u64 * PAGE;
            let rights = lazy.part(address - base).map_or(Rights::Read, |part| part.rights);
            result = unsafe { paging::map_own(self.roots, address, fresh.0[i], rights) };
            if result.is_err() {
                break;
            }
            fresh.0[i] = 0;
            added += 1;
        }
        if let Some((job, _)) = &self.job {
            job.give_back((missing.len() - added) as u64);
        }
        self.own += added;
        self.note();
        result
    }
    /// Holt alles, was in diesem Bereich noch fehlt: Gleich ändern sich Rechte oder Inhalt.
    fn complete(&mut self, start: u64, end: u64) -> Result<(), Status> {
        let mut at = start & !(PAGE - 1);
        while at < end {
            let Some((base, lazy)) = self.lazy(at) else { return Ok(()) };
            let Some(part) = lazy.next(at - base) else { return Ok(()) };
            let from = at.max(base + part.start);
            let to = end.next_multiple_of(PAGE).min(base + part.end).min(from + GROUP as u64 * PAGE);
            if from >= to {
                return Ok(());
            }
            self.bring(base, from, to)?;
            at = to;
        }
        Ok(())
    }

    /// Blendet mindestens `wanted` Seiten von Dateien wieder aus, wenn es so viele gibt, am liebsten lange unbenutzte.
    /// Sie kommen beim nächsten Zugriff wieder.
    fn reclaim(&mut self, wanted: usize) {
        let before = self.loaded;
        for how in [Evict::Unused, Evict::Any] {
            for (&start, view) in self.views.iter_mut().filter(|(_, view)| view.rights.is_some()) {
                let size = self.regions[&start] - start;
                for _ in 0..size.div_ceil(LARGE_PAGE) {
                    if before - self.loaded >= wanted {
                        return;
                    }
                    let from = view.hand;
                    let to = (from + LARGE_PAGE).min(size);
                    view.hand = if to == size { 0 } else { to };
                    self.loaded -= unsafe {
                        paging::evict(self.roots, start + from, start + to, how, &mut |address, dirty| {
                            view.give_back(address - start, dirty, false)
                        })
                    };
                }
            }
        }
    }
    /// Gibt alle Seiten einer Ansicht zurück, die erst bei Bedarf kamen.
    fn empty(&mut self, start: u64) {
        let (view, end) = (&self.views[&start], self.regions[&start]);
        if view.rights.is_some() {
            self.loaded -= unsafe {
                paging::evict(self.roots, start, end, Evict::All, &mut |address, dirty| {
                    view.give_back(address - start, dirty, true)
                })
            };
        }
    }

    /// Schreibt Änderungen in diesem Bereich einer Ansicht in ihre Datei zurück.
    pub fn save(&mut self, start: u64, end: u64) -> Result<(), Status> {
        let base = self.view(start).ok_or(Status::NOT_MAPPED_VIEW)?;
        let view = &self.views[&base];
        unsafe {
            paging::take_dirty(self.roots.kernel, start, end.min(self.regions[&base]), &mut |address| {
                view.section.save(view.offset + (address - base))
            })
        }
    }

    /// The same, and a placeholder stays. That only works where there was one before.
    pub fn unmap_holding(&mut self, address: u64) -> Result<Option<Arc<Section>>, Status> {
        let start = self.view(address).ok_or(Status::NOT_MAPPED_VIEW)?;
        if !self.holders.contains_key(&start) {
            return Err(Status::CONFLICTING_ADDRESSES);
        }
        let end = self.regions[&start];
        let section = self.unmap(address)?;
        // Nobody else gets in between, the space is locked.
        self.reserve_at(start, end - start)?;
        self.hold(start);
        Ok(section)
    }
    /// Blendet eine Ansicht aus. Den Abschnitt lässt der Aufrufer fallen, wenn nichts mehr gesperrt ist.
    pub fn unmap(&mut self, address: u64) -> Result<Option<Arc<Section>>, Status> {
        if let Some((&start, &end)) = self.regions.range(..=address).next_back() {
            if let Some(lazy) = (address < end).then(|| self.images.remove(&start)).flatten() {
                return self.release(start).map(|_| lazy.map(|lazy| lazy.section));
            }
        }
        let start = self.view(address).ok_or(Status::NOT_MAPPED_VIEW)?;
        let end = self.regions[&start];
        // Endet das Programm gerade, wird später gespeichert. Einen Fehler des Datenträgers erfährt nur,
        // wer vorher ausdrücklich speichert, wie bei Windows.
        if self.save(start, end) == Err(Status::PROCESS_IS_TERMINATING) {
            return Err(Status::PROCESS_IS_TERMINATING);
        }
        self.empty(start);
        self.decommit(start, end);
        self.regions.remove(&start);
        self.holders.remove(&start);
        self.size -= end - start;
        self.note();
        Ok(Some(self.views.remove(&start).ok_or(Status::NOT_MAPPED_VIEW)?.section))
    }

    /// Gibt eine ganze Reservierung zurück, aber keine Ansicht.
    pub fn release(&mut self, start: u64) -> Result<u64, Status> {
        if self.views.contains_key(&start) {
            return Err(Status::UNABLE_TO_DELETE_SECTION);
        }
        if self.images.contains_key(&start) {
            return Err(Status::INVALID_PARAMETER);
        }
        let end = self.regions.remove(&start).ok_or(Status::MEMORY_NOT_ALLOCATED)?;
        self.holders.remove(&start);
        self.size -= end - start;
        self.decommit(start, end);
        Ok(end - start)
    }

    /// Was hier fertig geladen ist, verschwindet nur noch als Ganzes, mit `unmap`.
    pub fn set_image(&mut self, start: u64, lazy: Option<Box<Lazy>>) {
        self.images.insert(start, lazy);
    }

    /// Libraries shall lie where they do in `other`, for a program that starts itself once more.
    pub fn place_like(&mut self, other: &Space) {
        self.places.clone_from(&other.places);
        // Stacks and blocks get random places before the libraries are loaded, and must not take theirs.
        self.kept = other.images.keys().filter_map(|&start| Some((start, other.region_end(start)?))).collect();
    }
    pub fn place_of(&self, file: &fat::Version) -> Option<u64> {
        self.places.iter().find(|place| place.0 == *file).map(|place| place.1)
    }
    pub fn set_place(&mut self, file: fat::Version, start: u64) {
        /// Nobody has that many, and nobody should be able to fill the kernel with it.
        const MOST: usize = 1024;
        self.places.retain(|place| place.0 != file);
        if self.places.len() < MOST {
            self.places.push((file, start));
        }
    }

    /// Ende der Reservierung, die bei `start` beginnt.
    pub fn region_end(&self, start: u64) -> Option<u64> {
        self.regions.get(&start).copied()
    }

    /// Ändert die Rechte. Liefert die bisherigen der ersten Seite.
    pub fn protect(&mut self, start: u64, end: u64, rights: Rights) -> Result<Rights, Status> {
        if !self.contains(start, end) {
            return Err(Status::CONFLICTING_ADDRESSES);
        }
        let base = self.view(start);
        if let Some((base, view)) = base.and_then(|base| Some((base, self.views.get_mut(&base)?))) {
            if matches!(rights, Rights::Execute | Rights::Both | Rights::Nothing | Rights::Guard) || rights == Rights::Write && view.limit != Rights::Write {
                return Err(Status::SECTION_PROTECTION);
            }
            if let Some(old) = view.rights_at(start - base) {
                view.set_rights(start - base, end - base, rights)?;
                unsafe { paging::protect_present(self.roots.kernel, start, end, rights) };
                return Ok(old);
            }
        }
        self.complete(start, end)?;
        self.allow_turns(rights);
        unsafe { paging::protect_user(self.roots.kernel, start, end, rights) }
            .ok_or(Status::NOT_COMMITTED)
    }

    pub fn is_guard(&self, page: u64) -> bool {
        paging::rights_at(self.roots.kernel, page) == Some(Rights::Guard)
    }
    /// Liegt diese Seite gerade im Speicher? Mit welchen Rechten, und gehört sie einem Abschnitt?
    pub fn resident(&self, address: u64) -> Option<(Rights, bool)> {
        if address >= user::END {
            return None;
        }
        paging::rights_at(self.roots.kernel, address).map(|rights| (rights, self.view(address).is_some()))
    }
    /// Zusammenhängender Bereich mit gleichem Zustand ab der Seite von `address`.
    pub fn query(&self, address: u64) -> Region {
        let start = address & !(PAGE - 1);
        if shared::meets(start, start + PAGE) {
            let is_page = start == shared::START;
            return Region { start, end: if is_page { start + PAGE } else { shared::END }, base: shared::START, state: if is_page { State::Committed } else { State::Reserved },
                rights: is_page.then_some(Rights::Read), mapped: false, image: false, vacant: false };
        }
        match self.regions.range(..=start).next_back() {
            Some((&base, &end)) if start < end => {
                if let Some(rights) = self.views.get(&base).and_then(|view| view.rights.as_ref()) {
                    let here = rights.range(..=start - base).next_back().map(|(_, &rights)| rights);
                    let stop = rights.range(start - base + 1..).next().map_or(end, |(&next, _)| end.min(base + next));
                    return Region { start, end: stop, base, state: State::Committed, rights: here, mapped: true, image: false, vacant: false };
                }
                let (rights, stop) = match self.lazy(start) {
                    Some((_, lazy)) => self.uniform(lazy, base, start, end),
                    None => unsafe { paging::uniform(self.roots.kernel, start, end) },
                };
                let state = if rights.is_some() { State::Committed } else { State::Reserved };
                Region { start, end: stop, base, state, rights, mapped: self.views.contains_key(&base), image: self.images.contains_key(&base), vacant: self.is_empty(base) }
            }
            _ => {
                let end = self.regions.range(start..).next().map_or(self.limit, |(&next, _)| next);
                let end = if start < shared::START { end.min(shared::START) } else { end };
                Region { start, end, base: 0, state: State::Free, rights: None, mapped: false, image: false, vacant: false }
            }
        }
    }

    /// Wie `paging::uniform`. Was noch fehlt, hat schon die Rechte seines Teils.
    fn uniform(&self, lazy: &Lazy, base: u64, start: u64, end: u64) -> (Option<Rights>, u64) {
        let rights = |at| paging::rights_at(self.roots.kernel, at).or_else(|| lazy.part(at - base).map(|part| part.rights));
        let first = rights(start);
        (first, (start..end).step_by(PAGE as usize).find(|&at| rights(at) != first).unwrap_or(end))
    }

    /// Schreibt am Schreibschutz vorbei, zum Laden von Programmen.
    pub fn write(&mut self, mut address: u64, mut bytes: &[u8]) -> Result<(), Status> {
        while !bytes.is_empty() {
            let offset = address % PAGE;
            let count = bytes.len().min((PAGE - offset) as usize);
            let page = self.page(address - offset)?;
            unsafe {
                core::ptr::copy_nonoverlapping(bytes.as_ptr(), pointer(page + offset), count)
            };
            address += count as u64;
            bytes = &bytes[count..];
        }
        Ok(())
    }

    pub fn read(&self, mut address: u64, bytes: &mut [u8]) -> Result<(), Status> {
        let mut done = 0;
        while done < bytes.len() {
            let offset = address % PAGE;
            let part = &mut bytes[done..];
            let count = part.len().min((PAGE - offset) as usize);
            let page = self.page(address - offset)?;
            unsafe { part.as_mut_ptr().copy_from_nonoverlapping(pointer(page + offset), count) };
            address += count as u64;
            done += count;
        }
        Ok(())
    }

    /// Für Aufträge, die erst fertig werden, wenn das Programm längst woanders ist: derselbe Zugriff mit denselben Rechten,
    /// aber von außen. Holt auch fehlende Seiten eingeblendeter Dateien.
    fn reach(&mut self, address: u64, write: bool) -> Result<*mut u8, Status> {
        if !(user::START..user::END).contains(&address) {
            return Err(Status::ACCESS_VIOLATION);
        }
        let page = address & !(PAGE - 1);
        let found = match paging::reach(self.roots.kernel, page, write) {
            Some(found) => found,
            None if self.load(address, write)? => paging::reach(self.roots.kernel, page, write).ok_or(Status::ACCESS_VIOLATION)?,
            None => return Err(Status::ACCESS_VIOLATION),
        };
        Ok(unsafe { pointer(found).add((address % PAGE) as usize) })
    }
    pub fn put(&mut self, mut address: u64, mut bytes: &[u8]) -> Result<(), Status> {
        while !bytes.is_empty() {
            let count = bytes.len().min((PAGE - address % PAGE) as usize);
            let target = self.reach(address, true)?;
            unsafe { core::ptr::copy_nonoverlapping(bytes.as_ptr(), target, count) };
            address = address.checked_add(count as u64).ok_or(Status::ACCESS_VIOLATION)?;
            bytes = &bytes[count..];
        }
        Ok(())
    }
    pub fn get(&mut self, mut address: u64, mut bytes: &mut [u8]) -> Result<(), Status> {
        while !bytes.is_empty() {
            let count = bytes.len().min((PAGE - address % PAGE) as usize);
            let source = self.reach(address, false)?;
            unsafe { core::ptr::copy_nonoverlapping(source, bytes.as_mut_ptr(), count) };
            address = address.checked_add(count as u64).ok_or(Status::ACCESS_VIOLATION)?;
            bytes = &mut core::mem::take(&mut bytes)[count..];
        }
        Ok(())
    }
    /// Wie `put`, sagt aber auch, wie viele Bytes ankamen. Mit `code` geht es auch in eigenen ausführbaren Seiten, deren
    /// Rechte sich dabei nie ändern: Beschreibbar und ausführbar zugleich ist nichts.
    pub fn put_some(&mut self, address: u64, bytes: &[u8], code: bool) -> usize {
        let mut done = 0;
        while done < bytes.len() {
            let at = address + done as u64;
            let count = (bytes.len() - done).min((PAGE - at % PAGE) as usize);
            let part = &bytes[done..done + count];
            let written = self.put(at, part).or_else(|status| match self.query(at) {
                Region { rights: Some(Rights::Execute), mapped: false, .. } if code => self.complete(at, at + 1).and_then(|()| self.write(at, part)),
                _ => Err(status),
            });
            if written.is_err() {
                break;
            }
            done += count;
        }
        done
    }
    /// Darf das Programm hier überall schreiben?
    pub fn check(&mut self, address: u64, length: u64) -> Result<(), Status> {
        let end = address.checked_add(length).ok_or(Status::ACCESS_VIOLATION)?;
        let mut page = address & !(PAGE - 1);
        while page < end {
            self.reach(page.max(address), true)?;
            page += PAGE;
        }
        Ok(())
    }
    /// Ein einzelner Wert, den das Programm nie halb sieht. Alles davor Geschriebene ist dann auch schon da.
    pub fn publish(&mut self, address: u64, value: u64) -> Result<(), Status> {
        if address % 8 != 0 {
            return Err(Status::DATATYPE_MISALIGNMENT);
        }
        let target = self.reach(address, true)?.cast();
        unsafe { core::sync::atomic::AtomicU64::from_ptr(target) }.store(value, core::sync::atomic::Ordering::Release);
        Ok(())
    }

    /// Dasselbe mit 32 Bit
    pub fn publish_32(&mut self, address: u64, value: u32) -> Result<(), Status> {
        if address % 4 != 0 {
            return Err(Status::DATATYPE_MISALIGNMENT);
        }
        let target = self.reach(address, true)?.cast();
        unsafe { core::sync::atomic::AtomicU32::from_ptr(target) }.store(value, core::sync::atomic::Ordering::Release);
        Ok(())
    }

    pub fn page(&self, address: u64) -> Result<u64, Status> {
        if address >= user::END {
            return Err(Status::ACCESS_VIOLATION);
        }
        paging::translate(self.roots.kernel, address).ok_or(Status::ACCESS_VIOLATION)
    }
}

impl Drop for Space {
    /// Der Adressraum darf auf keiner CPU mehr aktiv sein.
    fn drop(&mut self) {
        let views: alloc::vec::Vec<_> = self.views.keys().map(|&start| (start, self.regions[&start])).collect();
        for (start, end) in views {
            let _ = self.save(start, end);
            self.empty(start);
        }
        // Die Abschnitte selbst fallen erst danach.
        unsafe { paging::free_roots(self.roots) };
        if let Some((job, _)) = &self.job {
            job.give_back(self.own as u64);
        }
    }
}
