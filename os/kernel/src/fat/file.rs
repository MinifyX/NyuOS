// SPDX-License-Identifier: GPL-2.0-or-later
//! Inhalt geöffneter Dateien lesen und schreiben.
use super::{tree::{Node, Opening, Tree, Version}, Entry, Name, Volume, LAST, MAX_SEARCH};
use crate::{delivery::Binding, memory::frames, scheduler::{self, Event, Mutex, MutexGuard, FOREVER}, sync::SpinLock,
    shield, trace::Link, virtio::{MAX_READ, SECTOR}};
use alloc::{sync::Arc, vec::Vec};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::{Relaxed, SeqCst}};
use nt::{Status, FILE_MODE, FILE_SYNCHRONOUS_ALERT, FILE_SYNCHRONOUS_NONALERT};

/// Größer dürfen Dateien nicht sein, die der Kernel am Stück braucht. Mehr gibt der Heap nicht her.
const MAX_LOAD: usize = 2 * 1024 * 1024;

/// So viele Stücke einer Datei merkt sich der Kernel höchstens. Die Liste bleibt damit unter 1 MiB.
const MAX_RUNS: usize = 1 << 16;

/// Wer Stück für Stück anhängt, bekommt höchstens so viel Platz auf Vorrat. Sonst kostet jedes kleine Stück vier Schreibzugriffe auf die
/// Dateitabelle, und davon lebt kein Kopieren in Schritten von 4 KiB.
const SPARE: u64 = 1 << 20;

/// Wer der Reihe nach kleine Stücke liest, bekommt sie aus einem Vorrat dieser Größe.
const AHEAD: usize = 32 * 1024;
/// Vorausgelesenes
#[derive(Default)]
struct Ahead {
    /// Hier hörte das letzte Lesen auf.
    end: u64,
    /// Stelle, an der der Vorrat anfängt, und bei welchem Stand der Datei er gelesen wurde
    start: u64,
    changes: u64,
    data: Vec<u8>,
}

/// Wo die Cluster einer Datei liegen, soweit schon jemand dort war: Stelle in der Kette und Cluster, bei dem ein Stück anfängt. Alle, die
/// sie offen haben, teilen sich das. Sonst liefe bei großen Dateien jeder für sich Zehntausende Cluster ab.
#[derive(Default)]
pub(super) struct Chain {
    epoch: u32,
    runs: Vec<(u32, u32)>,
    /// So viele Cluster vom Anfang an sind bekannt.
    known: u32,
}
impl Chain {
    pub const fn new() -> Self {
        Chain { epoch: 0, runs: Vec::new(), known: 0 }
    }
    fn last(&self) -> u32 {
        self.runs.last().map_or(0, |run| run.1 + (self.known - 1 - run.0))
    }
    /// Der nächste in der Kette. Platz für ein neues Stück muss da sein.
    fn add(&mut self, cluster: u32) {
        if self.known == 0 || cluster != self.last() + 1 {
            self.runs.push((self.known, cluster));
        }
        self.known += 1;
    }
    /// Neue Cluster, die hinter dem letzten hängen. Fehlt der Platz dafür, liest sie später jemand nach.
    fn append(&mut self, epoch: u32, at: u32, first: u32, count: u32) {
        if at == 0 {
            *self = Chain { epoch, runs: Vec::new(), known: 0 };
        }
        if self.epoch == epoch && self.known == at && self.runs.len() < MAX_RUNS && self.runs.try_reserve(1).is_ok() {
            self.add(first);
            self.known += count - 1;
        }
    }
    fn find(&self, index: u32) -> Option<(u32, u32)> {
        if index >= self.known {
            return None;
        }
        let after = self.runs.partition_point(|run| run.0 <= index);
        let (start, cluster) = self.runs[after - 1];
        let end = self.runs.get(after).map_or(self.known, |run| run.0);
        Some((cluster + (index - start), end - 1 - index))
    }
    /// Geht ein Stück weiter, höchstens bis `index`. Nicht alles auf einmal, damit andere nicht so lange warten.
    fn extend(&mut self, volume: &Volume, index: u32) -> Result<(), Status> {
        let mut cluster = self.last();
        let mut sector = [0; SECTOR];
        for _ in 0..16 {
            // Ein Sektor der Tabelle auf einmal: Meistens steht der nächste Eintrag gleich daneben.
            let here = cluster / ENTRIES;
            volume.table_sector(here, &mut sector)?;
            while cluster / ENTRIES == here {
                if self.known > index || self.runs.len() >= MAX_RUNS {
                    return Ok(());
                }
                self.runs.try_reserve(1).map_err(|_| Status::NO_MEMORY)?;
                let value = &sector[(cluster % ENTRIES) as usize * 4..][..4];
                cluster = volume.follow(u32::from_le_bytes([value[0], value[1], value[2], value[3]]))?.ok_or(Status::FILE_CORRUPT)?;
                self.add(cluster);
            }
        }
        Ok(())
    }
}
/// Einträge der Dateitabelle je Sektor
const ENTRIES: u32 = SECTOR as u32 / 4;

/// Viele dürfen gleichzeitig lesen, aber nur einer schreiben, und dann liest niemand. Sonst
/// sähe ein Leser Cluster, die inzwischen einer anderen Datei gehören.
pub(super) struct Shared {
    gate: Mutex<()>,
    readers: AtomicU32,
    empty: Event,
}
pub(super) struct Reading<'a>(&'a Shared);
impl Shared {
    pub const fn new() -> Self {
        Shared { gate: Mutex::new(()), readers: AtomicU32::new(0), empty: Event::new(false) }
    }
    fn read(&self) -> Reading<'_> {
        let _gate = self.gate.lock();
        self.readers.fetch_add(1, SeqCst);
        Reading(self)
    }
    fn write(&self) -> MutexGuard<'_, ()> {
        let gate = self.gate.lock();
        while self.readers.load(SeqCst) != 0 {
            self.empty.wait(FOREVER);
        }
        gate
    }
}
impl Drop for Reading<'_> {
    fn drop(&mut self) {
        if self.0.readers.fetch_sub(1, SeqCst) == 1 {
            self.0.empty.signal();
        }
    }
}

/// Wo geschrieben wird
#[derive(Clone, Copy)]
pub enum Start {
    At(u64),
    End,
}

/// Geöffnete Datei oder geöffnetes Verzeichnis.
pub struct File {
    pub(super) volume: Arc<Volume>,
    pub(super) node: Arc<Node>,
    pub(super) opening: Opening,
    /// Zuletzt benutzter Cluster: Stand der Kette, Stelle darin, Nummer. Beim Lesen der
    /// Reihe nach muss die Kette so nicht jedes Mal von vorne durchlaufen werden.
    hint: SpinLock<(u32, u32, u32)>,
    /// Stelle fürs Lesen und Schreiben der Reihe nach
    pub position: Mutex<u64>,
    /// Für Aufträge im Hintergrund geöffnet: Jeder nennt seine Stelle selbst, `position` rückt nicht weiter.
    /// Setzen lässt sie sich trotzdem, denn daraus macht `SetEndOfFile` die Größe. Ordner laufen nie so.
    pub background: bool,
    /// Ohne eigene Stelle geöffnet. Nur solche Ordner nehmen einen Port an, ihre Meldungen verteilt `kernel32`.
    pub overlapped: bool,
    /// How it was opened, as `FILE_MODE`
    pub mode: u32,
    /// Wohin fertige Aufträge gemeldet werden, wenn die Datei im Hintergrund läuft
    pub binding: Mutex<Binding>,
    /// Gehört der, der sie geöffnet hat, zu einer Installation? Siehe `trace`
    pub(super) trace: Option<Link>,
    /// So viele Cluster hat er schon angehängt. Daran bemisst sich der Vorrat.
    grown: AtomicU32,
    ahead: Mutex<Ahead>,
    /// Der Stand vor der ersten Änderung ist schon festgehalten.
    kept: AtomicBool,
    /// Wird auch dann zu Ende geschrieben, wenn das Programm gerade beendet wird. Nur für kurze Texte des Kernels
    steady: bool,
    /// Liest nur für den Virenschutz mit und zählt nirgends als offen, siehe `silent`.
    pub(super) quiet: bool,
    /// Ein Programm hat etwas geändert. Nach dem Schließen sieht der Virenschutz nach.
    pub(super) written: AtomicBool,
    /// Was davor darin stand, falls ein beobachtetes Programm sie ändert
    pub(super) before: Mutex<Option<shield::Before>>,
}

impl File {
    pub(super) fn new(volume: Arc<Volume>, node: Arc<Node>, opening: Opening, options: u32) -> Self {
        let positioned = options & (FILE_SYNCHRONOUS_ALERT | FILE_SYNCHRONOUS_NONALERT) != 0;
        let hint = SpinLock::new((node.epoch.load(Relaxed), 0, node.first.load(Relaxed)));
        let background = !positioned && !node.directory;
        let binding = Mutex::new(Binding::default());
        File { volume, node, opening, hint, position: Mutex::new(0), background, overlapped: !positioned, mode: options & FILE_MODE, binding, trace: None, grown: AtomicU32::new(0), ahead: Mutex::new(Ahead::default()), kept: AtomicBool::new(false), steady: false, quiet: false, written: AtomicBool::new(false), before: Mutex::new(None) }
    }

    pub fn steady(mut self) -> Self {
        self.steady = true;
        self
    }
    /// Dieselbe Datei noch einmal zum Lesen, ohne jemanden zu stören: Sie lässt sich trotzdem löschen und ersetzen, danach gibt es hier
    /// nichts mehr zu lesen.
    pub fn silent(&self) -> File {
        let mut file = File::new(self.volume.clone(), self.node.clone(), Opening::default(), FILE_SYNCHRONOUS_NONALERT);
        file.quiet = true;
        file
    }
    /// Gleich ändert sich der Inhalt. Noch darf nichts gesperrt sein.
    fn before_change(&self) -> Result<(), Status> {
        if !self.node.private && scheduler::program().is_some() {
            if !self.written.swap(true, Relaxed) {
                let before = shield::before(self);
                *self.before.lock() = before;
            }
        }
        if let Some(trace) = self.trace.as_ref().filter(|_| !self.kept.load(Relaxed)) {
            trace.changing(self)?;
            self.kept.store(true, Relaxed);
        }
        Ok(())
    }

    /// Dieselbe Datei, egal wie sie geöffnet wurde
    pub fn is_same(&self, other: &File) -> bool {
        Arc::ptr_eq(&self.node, &other.node)
    }
    pub fn version(&self) -> Version {
        Version::of(&self.node)
    }
    pub fn size(&self) -> u32 {
        self.node.size.load(Relaxed)
    }
    /// Solange ein Abschnitt sie abbildet, wird sie nicht kürzer.
    pub fn set_mapped(&self, mapped: bool) {
        match mapped {
            true => self.node.mapped.fetch_add(1, Relaxed),
            false => self.node.mapped.fetch_sub(1, Relaxed),
        };
    }
    pub fn is_directory(&self) -> bool {
        self.node.directory
    }
    /// The folder everything on the drive is in
    pub fn is_top(&self) -> bool {
        self.node.parent().is_none()
    }
    pub fn volume(&self) -> &Volume {
        &self.volume
    }

    /// Einträge ab der Nummer `from`, jeder mit seiner Nummer. Nummern bleiben gleich, auch
    /// wenn unterwegs Dateien gelöscht werden.
    pub fn list_from(&self, from: u32, mut visit: impl FnMut(&Name, Entry, u32) -> bool) -> Result<(), Status> {
        if !self.node.directory {
            return Err(Status::NOT_A_DIRECTORY);
        }
        let tree = self.volume.tree.lock();
        let first = self.node.first.load(Relaxed);
        self.volume.list(first, from, &mut { MAX_SEARCH }, |name, entry, slot| {
            // Von offenen Dateien kennt nur der Kernel den neuesten Stand.
            let entry = tree.open_node((first, slot.index)).map_or(entry, |node| node.entry());
            visit(name, entry, slot.index)
        })
    }
    /// Was `number` für den Eintrag mit dieser Nummer in diesem Ordner meldet
    pub fn number_of(&self, index: u32) -> u64 {
        u64::from(self.node.first.load(Relaxed)) << 32 | u64::from(index)
    }
    /// Alle Einträge, bis `visit` mit `true` aufhören will.
    pub fn list(&self, mut visit: impl FnMut(&Name, Entry) -> bool) -> Result<(), Status> {
        self.list_from(0, |name, entry, _| visit(name, entry))
    }

    /// Belegter Platz auf dem Datenträger.
    pub fn allocated(&self) -> u64 {
        u64::from(self.size()).next_multiple_of(self.volume.cluster_bytes())
    }

    /// Cluster an dieser Stelle der Kette und wie viele dahinter bekanntlich direkt anschließen. Nur mit gesperrtem Inhalt.
    fn cluster(&self, index: u32) -> Result<(u32, u32), Status> {
        let epoch = self.node.epoch.load(Relaxed);
        loop {
            {
                let mut chain = self.node.chain.lock();
                let first = self.node.first.load(Relaxed);
                if chain.epoch != epoch || chain.runs.first().is_none_or(|run| run.1 != first) {
                    self.volume.sector(first)?;
                    *chain = Chain { epoch, runs: Vec::new(), known: 0 };
                    chain.runs.try_reserve(1).map_err(|_| Status::NO_MEMORY)?;
                    chain.add(first);
                }
                if let Some(found) = chain.find(index) {
                    return Ok(found);
                }
                if chain.runs.len() < MAX_RUNS {
                    chain.extend(&self.volume, index)?;
                } else {
                    let (at, cluster) = (chain.known - 1, chain.last());
                    drop(chain);
                    return self.walk(epoch, at, cluster, index);
                }
            }
            if scheduler::program_is_ending() {
                return Err(Status::PROCESS_IS_TERMINATING);
            }
        }
    }
    /// So zerstückelt, dass die Liste zu groß würde: Ab dem Ende der Liste zu Fuß, möglichst vom letzten Mal aus.
    fn walk(&self, epoch: u32, mut at: u32, mut cluster: u32, index: u32) -> Result<(u32, u32), Status> {
        let hint = *self.hint.lock();
        if hint.0 == epoch && hint.1 > at && hint.1 <= index {
            (at, cluster) = (hint.1, hint.2);
        }
        while at < index {
            cluster = self.volume.next(cluster)?.ok_or(Status::FILE_CORRUPT)?;
            at += 1;
            if at % 16 == 0 && scheduler::program_is_ending() {
                return Err(Status::PROCESS_IS_TERMINATING);
            }
        }
        *self.hint.lock() = (epoch, at, cluster);
        Ok((cluster, 0))
    }

    /// Aufeinanderfolgende Sektoren ab der Stelle `at`: der erste und wie viele Bytes ab `at`
    /// dort liegen, höchstens `wanted`.
    fn run(&self, at: u64, wanted: u64) -> Result<(u64, u64), Status> {
        let volume = &*self.volume;
        let size = volume.cluster_bytes();
        let (first, more) = self.cluster((at / size) as u32)?;
        let inside = at % size;
        let (mut last, mut available) = (first + more, size - inside + u64::from(more) * size);
        while available < wanted && volume.next(last)? == Some(last + 1) {
            last += 1;
            available += size;
        }
        Ok((volume.sector(first)? + inside / SECTOR as u64, wanted.min(available)))
    }

    /// Liest bis zu `length` Bytes und reicht sie stückweise an `sink` weiter. Liefert,
    /// wie viele es waren. Am Dateiende sind das weniger als gewünscht.
    pub fn read(&self, start: u64, length: u64,
        mut sink: impl FnMut(&[u8]) -> Result<(), Status>) -> Result<u64, Status> {
        if self.node.directory {
            return Err(Status::INVALID_DEVICE_REQUEST);
        }
        let volume = &*self.volume;
        let _reading = self.node.content.read();
        if self.quiet && self.is_gone() {
            return Err(Status::DELETE_PENDING);
        }
        let end = start.saturating_add(length).min(self.size().into());
        let mut at = start;
        if start < end && end - start < AHEAD as u64 && self.from_ahead(start, end, &mut sink)? {
            return Ok(end - start);
        }
        while at < end {
            if scheduler::program_is_ending() {
                return Err(Status::PROCESS_IS_TERMINATING);
            }
            let skipped = at % SECTOR as u64;
            let (sector, count) = self.run(at, (end - at).min(MAX_READ as u64 - skipped))?;
            if count <= SECTOR as u64 {
                let mut small = [0u8; SECTOR];
                let small = &mut small[..count as usize];
                volume.bytes(sector * SECTOR as u64 + skipped, small)?;
                sink(small)?;
            } else {
                let sectors = (skipped + count).div_ceil(SECTOR as u64) as usize;
                volume.source.read(sector, sectors, |bytes| {
                    sink(&bytes[skipped as usize..][..count as usize])
                })?;
            }
            at += count;
        }
        Ok(at.saturating_sub(start))
    }

    /// Bedient ein kleines Stück aus dem Vorrat und füllt ihn, wenn es dort weitergeht, wo das letzte aufhörte. `false`: Der Vorrat hilft
    /// hier nicht. Nur mit gesperrtem Inhalt, dann ändert sich so lange nichts.
    fn from_ahead(&self, start: u64, end: u64, sink: &mut impl FnMut(&[u8]) -> Result<(), Status>) -> Result<bool, Status> {
        let mut ahead = self.ahead.lock();
        let follows = core::mem::replace(&mut ahead.end, end) == start && start != 0;
        let changes = self.node.changes();
        let has = |ahead: &Ahead| ahead.changes == changes && ahead.start <= start && end <= ahead.start + ahead.data.len() as u64;
        if !has(&ahead) {
            let size = u64::from(self.size());
            // Ganz am Ende lohnt es nicht mehr, dann wird der Speicher auch wieder frei.
            if !follows || end == size {
                ahead.data = Vec::new();
                return Ok(false);
            }
            let from = start - start % SECTOR as u64;
            let (sector, count) = self.run(from, (size - from).min(AHEAD as u64))?;
            ahead.data.clear();
            if from + count < end || ahead.data.try_reserve_exact(AHEAD).is_err() {
                return Ok(false);
            }
            let data = &mut ahead.data;
            self.volume.source.read(sector, count.div_ceil(SECTOR as u64) as usize, |bytes| {
                data.extend_from_slice(&bytes[..count as usize]);
                Ok(())
            })?;
            (ahead.start, ahead.changes) = (from, changes);
        }
        let inside = (start - ahead.start) as usize;
        sink(&ahead.data[inside..][..(end - start) as usize])?;
        Ok(true)
    }

    /// Ganzer Inhalt am Stück
    pub fn load(&self) -> Result<Vec<u8>, Status> {
        if self.node.directory {
            return Err(Status::FILE_IS_A_DIRECTORY);
        }
        let size = self.size() as usize;
        if size > MAX_LOAD {
            return Err(Status::FILE_TOO_LARGE);
        }
        let mut data = Vec::new();
        // Der Heap rundet auf die nächste Zweierpotenz auf.
        if frames::user_pages() < 2 * size / 4096 + 64 || data.try_reserve_exact(size).is_err() {
            return Err(Status::NO_MEMORY);
        }
        self.read(0, size as u64, |bytes| {
            data.extend_from_slice(bytes);
            Ok(())
        })?;
        Ok(data)
    }

    /// Schreibt `length` Bytes, `fill` liefert sie stückweise. Liefert Anfang und Anzahl. Nach
    /// einem Fehler mittendrin zählt, was bis dahin angekommen ist.
    pub fn write(&self, start: Start, length: u64, mut fill: impl FnMut(&mut [u8]) -> Result<(), Status>)
        -> Result<(u64, u64), Status> {
        if self.node.directory {
            return Err(Status::INVALID_DEVICE_REQUEST);
        }
        if length != 0 {
            self.before_change()?;
        }
        let volume = &*self.volume;
        let _writing = self.node.content.write();
        let start = match start {
            Start::At(at) => at,
            Start::End => self.size().into(),
        };
        if length == 0 {
            return Ok((start, 0));
        }
        let end = start.checked_add(length).ok_or(Status::INVALID_PARAMETER)?;
        self.grow(end, true)?;
        self.fill_gap(start)?;
        self.node.touch();
        let mut at = start;
        while at < end {
            if !self.steady && scheduler::program_is_ending() {
                return Err(Status::PROCESS_IS_TERMINATING);
            }
            let skipped = at % SECTOR as u64;
            let (sector, available) = self.run(at, (end - at).min(MAX_READ as u64))?;
            let count = if skipped != 0 || available < SECTOR as u64 {
                let count = available.min(SECTOR as u64 - skipped);
                let mut small = [0u8; SECTOR];
                let small = &mut small[..count as usize];
                fill(small)?;
                volume.store(sector * SECTOR as u64 + skipped, small)?;
                count
            } else {
                let sectors = available / SECTOR as u64;
                volume.write_sectors(sector, sectors as usize, &mut fill)?;
                sectors * SECTOR as u64
            };
            at += count;
            self.node.size.fetch_max(at as u32, Relaxed);
        }
        self.notify_content();
        Ok((start, length))
    }

    /// Setzt die Größe. Was dazukommt, ist mit Nullen gefüllt.
    pub fn set_size(&self, new: u64) -> Result<(), Status> {
        if self.node.directory {
            return Err(Status::INVALID_DEVICE_REQUEST);
        }
        self.before_change()?;
        let _writing = self.node.content.write();
        if new < self.size().into() && self.node.mapped.load(Relaxed) != 0 {
            return Err(Status::USER_MAPPED_FILE);
        }
        if new > self.size().into() {
            self.lengthen(new)?;
        } else {
            // Erst melden, dann kürzen: Wer sich den Stand davor gemerkt hat, darf nicht den neuen Inhalt dafür halten.
            self.node.touch();
            self.node.size.store(new as u32, Relaxed);
            self.trim()?;
        }
        self.notify_content();
        Ok(())
    }

    fn lengthen(&self, new: u64) -> Result<(), Status> {
        self.grow(new, false)?;
        self.fill_gap(new)?;
        self.node.touch();
        Ok(())
    }
    /// Macht die Datei mindestens so lang. Ist sie es inzwischen schon, bleibt sie, wie sie ist.
    pub fn reach(&self, new: u64) -> Result<(), Status> {
        if self.node.directory {
            return Err(Status::INVALID_DEVICE_REQUEST);
        }
        self.before_change()?;
        let _writing = self.node.content.write();
        if new > self.size().into() {
            self.lengthen(new)?;
            self.notify_content();
        }
        Ok(())
    }

    /// Sorgt dafür, dass bis `end` Platz belegt ist. Reicht er nicht, ändert sich nichts. Mit `spare` kommt etwas Vorrat dazu, wenn es
    /// nach Anhängen in kleinen Stücken aussieht. Was davon übrig bleibt, gibt der Letzte beim Schließen zurück.
    fn grow(&self, end: u64, spare: bool) -> Result<(), Status> {
        let volume = &*self.volume;
        if volume.source.read_only() {
            return Err(Status::MEDIA_WRITE_PROTECTED);
        }
        if end > u32::MAX.into() {
            return Err(Status::FILE_TOO_LARGE); // mehr kann FAT32 nicht
        }
        let size = u64::from(self.size());
        let bytes = volume.cluster_bytes();
        let wanted = end.div_ceil(bytes) as u32;
        // Innerhalb der alten Größe ist der Platz schon da.
        if end <= size.next_multiple_of(bytes) {
            return Ok(());
        }
        let epoch = self.node.epoch.load(Relaxed);
        {
            // Der Vorrat vom letzten Mal reicht noch.
            let chain = self.node.chain.lock();
            if chain.epoch == epoch && chain.known >= wanted && chain.runs.first().is_some_and(|run| run.1 == self.node.first.load(Relaxed)) {
                return Ok(());
            }
        }
        let mut tail = None;
        if self.node.first.load(Relaxed) != 0 {
            let mut index = (size.saturating_sub(1) / bytes) as u32;
            let mut cluster = self.cluster(index)?.0;
            // Dahinter kann schon Platz belegt sein, etwa nach einem Stromausfall.
            while let Some(next) = volume.next(cluster)? {
                (index, cluster) = (index + 1, next);
                if index >= volume.end {
                    return Err(Status::FILE_CORRUPT);
                }
            }
            tail = Some((index, cluster));
        }
        loop {
            let have = tail.map_or(0, |(index, _)| index + 1);
            if have >= wanted {
                return Ok(());
            }
            let result = match scheduler::program_is_ending() {
                true => Err(Status::PROCESS_IS_TERMINATING),
                false => {
                    let mut tree = volume.tree.lock();
                    let more = if spare { u64::from(self.grown.load(Relaxed)).min(SPARE / bytes) as u32 } else { 0 };
                    let more = more.min(tree.most_spare());
                    volume.allocate(&mut tree, wanted - have + more, tail.map(|(_, cluster)| cluster))
                }
            };
            match result {
                Ok((first, count)) => {
                    if tail.is_none() {
                        self.node.first.store(first, Relaxed);
                        // Sofort vormerken: Bricht es danach ab, muss der Anfang trotzdem in den
                        // Eintrag, sonst gehört der Platz niemandem.
                        self.node.touch();
                    }
                    self.node.chain.lock().append(epoch, have, first, count);
                    self.grown.fetch_add(count, Relaxed);
                    if have + count > wanted {
                        self.node.spare.store(true, Relaxed);
                    }
                    tail = Some((have + count - 1, first + count - 1));
                }
                Err(status) => {
                    self.trim()?;
                    return Err(status);
                }
            }
        }
    }

    /// Füllt von der alten Größe bis `end` mit Nullen. Dort könnten noch Daten einer gelöschten
    /// Datei stehen.
    fn fill_gap(&self, end: u64) -> Result<(), Status> {
        let mut at = u64::from(self.size());
        while at < end {
            if scheduler::program_is_ending() {
                return Err(Status::PROCESS_IS_TERMINATING);
            }
            let (sector, count) = self.run(at, (end - at).min(MAX_READ as u64))?;
            self.volume.clear(sector * SECTOR as u64 + at % SECTOR as u64, count)?;
            at += count;
            self.node.size.store(at as u32, Relaxed);
        }
        Ok(())
    }

    /// Gibt alles hinter der Größe frei.
    fn trim(&self) -> Result<(), Status> {
        self.trim_in(&mut self.volume.tree.lock())
    }
    pub(super) fn trim_in(&self, tree: &mut Tree) -> Result<(), Status> {
        let (volume, node) = (&*self.volume, &*self.node);
        node.spare.store(false, Relaxed);
        let first = node.first.load(Relaxed);
        if first == 0 {
            return node.save(volume);
        }
        let keep = u64::from(self.size()).div_ceil(volume.cluster_bytes()) as u32;
        let last = if keep == 0 { None } else { Some(self.cluster(keep - 1)?.0) };
        if last.is_none() {
            node.first.store(0, Relaxed);
        }
        node.epoch.fetch_add(1, Relaxed);
        // Erst der Eintrag, dann die Kette. Nie zeigt etwas auf schon freien Platz.
        node.save(volume)?;
        let rest = match last {
            None => Some(first),
            Some(last) => {
                let rest = volume.next(last)?;
                if rest.is_some() {
                    volume.set_entries(last, [LAST].into_iter())?;
                }
                rest
            }
        };
        match rest {
            Some(rest) => volume.release(tree, rest),
            None => Ok(()),
        }
    }

    /// Kehrt zurück, wenn alles einen Stromausfall übersteht.
    pub fn flush(&self) -> Result<(), Status> {
        let _reading = self.node.content.read();
        {
            let _tree = self.volume.tree.lock();
            if self.node.is_changed() {
                self.node.save(&self.volume)?;
            }
        }
        self.volume.source.flush()
    }
}
