// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Bibliotheken des Systems im Speicher. Jedes Programm lädt etwa zwanzig davon, und das Lesen vom Datenträger dauerte dabei am
//! längsten.
//!
//! Diese Seiten gelten weiter als frei: Fehlt irgendwo Speicher, gehen sie sofort zurück. Darum hält sie auch nie jemand fest. Wer
//! liest, kopiert unter der Sperre stückweise heraus, und was inzwischen weg ist, kommt wieder vom Datenträger.
//!
//! Reihenfolge der Sperren: Heap, hier, Seiten. Unter der Sperre darf deshalb nichts den Heap berühren.
use super::{frames, pointer, PAGE};
use crate::{fat::{File, Version}, pe, sync::SpinLock};
use alloc::boxed::Box;
use nt::Status;

const FILES: usize = 64;
/// So viele Adressen passen in die eine Seite, die sie aufzählt.
const MOST: usize = (PAGE / 8) as usize;

struct Kept {
    /// Bleibt stehen, wenn die Seiten weg sind: Wer sie holt, hält womöglich gerade die Sperre des Heaps.
    version: Option<Version>,
    /// Seite mit den Adressen aller anderen. 0 = nichts da
    list: u64,
    count: usize,
    used: u64,
}
struct All {
    files: [Kept; FILES],
    clock: u64,
}
static ALL: SpinLock<All> = SpinLock::new(All { files: [const { Kept { version: None, list: 0, count: 0, used: 0 } }; FILES], clock: 0 });

impl Kept {
    fn page(&self, index: usize) -> u64 {
        unsafe { pointer(self.list).cast::<u64>().add(index).read() }
    }
    fn clear(&mut self) {
        if self.list != 0 {
            (0..self.count).for_each(|i| unsafe { frames::free_kept(self.page(i)) });
            unsafe { frames::free_kept(self.list) };
            (self.list, self.count) = (0, 0);
        }
    }
}
impl All {
    fn oldest(&mut self) -> Option<&mut Kept> {
        self.files.iter_mut().filter(|file| file.list != 0).min_by_key(|file| file.used)
    }
}

/// Gibt her, was am längsten niemand geladen hat. `false`, wenn nichts mehr da ist.
pub(super) fn give_up() -> bool {
    ALL.lock().oldest().map(Kept::clear).is_some()
}

/// Neue Seiten, die noch niemandem gehören
struct Fresh {
    list: u64,
    count: usize,
}
impl Fresh {
    fn new(count: usize) -> Option<Self> {
        let mut fresh = Fresh { list: frames::allocate_user()?, count: 0 };
        while fresh.count < count {
            let page = frames::allocate_user()?;
            unsafe { pointer(fresh.list).cast::<u64>().add(fresh.count).write(page) };
            fresh.count += 1;
        }
        Some(fresh)
    }
    fn page(&self, index: usize) -> u64 {
        assert!(index < self.count);
        unsafe { pointer(self.list).cast::<u64>().add(index).read() }
    }
}
impl Drop for Fresh {
    fn drop(&mut self) {
        if self.list != 0 {
            (0..self.count).for_each(|i| unsafe { frames::free(self.page(i), 0) });
            unsafe { frames::free(self.list, 0) };
        }
    }
}

/// Reicht einen Teil der Datei weiter. Liefert, wie viele Bytes von hier kamen, der Rest steht nur auf dem Datenträger.
pub fn read(file: &File, start: u64, length: u64, sink: &mut dyn FnMut(&[u8]) -> Result<(), Status>) -> Result<u64, Status> {
    let version = file.version();
    let size = u64::from(file.size());
    if length == 0 || start.checked_add(length).is_none_or(|end| end > size) || !has(&version) {
        return Ok(0);
    }
    let mut buffer = Box::new([0u8; PAGE as usize]);
    let mut done = 0;
    while done < length {
        let (at, inside) = (start + done, ((start + done) % PAGE) as usize);
        let part = &mut buffer[..(length - done).min(PAGE - inside as u64) as usize];
        {
            let mut all = ALL.lock();
            all.clock += 1;
            let now = all.clock;
            let Some(kept) = all.files.iter_mut().find(|kept| kept.list != 0 && kept.version.as_ref() == Some(&version)) else { break };
            kept.used = now;
            let index = (at / PAGE) as usize;
            assert!(index < kept.count);
            unsafe { part.as_mut_ptr().copy_from_nonoverlapping(pointer(kept.page(index)).add(inside), part.len()) };
        }
        sink(part)?;
        done += part.len() as u64;
    }
    Ok(done)
}

#[cfg(feature = "selftest")]
pub fn holds(file: &File) -> bool {
    has(&file.version())
}
fn has(version: &Version) -> bool {
    ALL.lock().files.iter().any(|kept| kept.list != 0 && kept.version.as_ref() == Some(version))
}

/// Holt eine Bibliothek des Systems vom Datenträger und merkt sie sich. Nur wer eine lädt, ruft das auf: Wer bloß ein Symbol oder eine
/// Fassung sucht, geht viele Dateien durch und würde die verdrängen, um die es geht.
pub fn keep(file: &File) {
    let version = file.version();
    if !has(&version) {
        fetch(file, &version, file.size().into());
    }
}
/// Liefert, ob sie jetzt da ist.
fn fetch(file: &File, version: &Version, size: u64) -> bool {
    let count = size.div_ceil(PAGE) as usize;
    // Höchstens ein Sechzehntel des Speichers, und nur, solange reichlich da ist.
    let most = frames::all_pages() / 16;
    if count == 0 || count > MOST || count >= most || frames::user_pages() < frames::all_pages() / 4
        || !(pe::is_from_system(file, false) || pe::is_from_system(file, true)) {
        return false;
    }
    while frames::kept_pages() + count + 1 > most {
        if !give_up() {
            return false;
        }
    }
    let Some(mut fresh) = Fresh::new(count) else { return false };
    let mut at = 0;
    let read = file.read(0, size, |mut bytes| {
        while !bytes.is_empty() {
            let inside = at % PAGE as usize;
            let part = bytes.len().min(PAGE as usize - inside);
            unsafe { pointer(fresh.page(at / PAGE as usize)).add(inside).copy_from_nonoverlapping(bytes.as_ptr(), part) };
            at += part;
            bytes = &bytes[part..];
        }
        Ok(())
    });
    // Hat sie inzwischen jemand geändert, ist das ein Gemisch aus beiden.
    if read != Ok(size) || file.version() != *version {
        return false;
    }
    let new = Some(file.version());
    // Der alte Eintrag gibt beim Wegwerfen Heap frei, das geht erst nach der Sperre.
    let _old = {
        let mut all = ALL.lock();
        if all.files.iter().any(|kept| kept.list != 0 && kept.version.as_ref() == Some(version)) {
            return true; // Jemand war schneller.
        }
        all.clock += 1;
        let now = all.clock;
        let same = all.files.iter().position(|kept| kept.version.as_ref().is_some_and(|kept| kept.is_of(file)));
        let free = || all.files.iter().enumerate().min_by_key(|(_, kept)| if kept.list == 0 { 0 } else { kept.used }).map(|(i, _)| i);
        let Some(place) = same.or_else(free) else { return false };
        let kept = &mut all.files[place];
        kept.clear();
        frames::keep(count + 1);
        (kept.list, kept.count, kept.used) = (core::mem::take(&mut fresh.list), count, now);
        core::mem::replace(&mut kept.version, new)
    };
    true
}
