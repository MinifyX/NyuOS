// SPDX-License-Identifier: GPL-2.0-or-later
//! Gemeinsamer Speicher und Abbildungen von Dateien.
//!
//! Die Seiten gehören dem Abschnitt, nicht den Prozessen, die ihn einblenden. Er lebt, solange ihn
//! jemand eingeblendet oder offen hat. Eine Datei wird erst gelesen, wenn jemand hinsieht, und nur dort.
//! Was über eine Ansicht geändert wurde, kommt spätestens beim Ausblenden zurück in die Datei.
//!
//! Reihenfolge der Sperren: Adressraum, Abschnitt, Datei.
use super::{frames, pointer, PAGE};
use crate::{fat::{File, Start}, scheduler::{self, Mutex}};
use alloc::{sync::Arc, vec::Vec};
use nt::Status;

/// So viele Seiten kommen auf einmal aus der Datei (64 KiB).
pub const GROUP: usize = 16;
const PER_TABLE: usize = 512;
/// Ein Eintrag ist die Adresse der Seite, bei Dateien steht in den freien unteren Bits, wie viele Ansichten sie zeigen.
const USES: u64 = PAGE - 1;

pub struct Section {
    /// Tabellen mit je 512 Einträgen. 0 = noch nicht da
    tables: Mutex<Vec<u64>>,
    /// In Bytes, nicht auf Seiten gerundet
    pub size: u64,
    /// Darf jemand über eine Ansicht hineinschreiben?
    pub writable: bool,
    file: Option<Arc<File>>,
    /// Wird als Bibliothek geladen, nicht als Daten abgebildet.
    image: bool,
    /// Eine Programmdatei zum Ansehen: Diese Stücke der Datei liegen anderswo, dazwischen ist nichts. Leer: Alles liegt, wie es ist.
    parts: Vec<Piece>,
}
/// Ein Stück einer Programmdatei
pub struct Piece {
    /// Stelle im Speicher, Stelle in der Datei, Länge
    pub to: u64,
    pub from: u64,
    pub length: u64,
}

/// Eintrag einer Seite. Legt die Tabelle an, wenn sie fehlt.
fn slot(tables: &mut [u64], index: usize) -> Option<&mut u64> {
    let table = &mut tables[index / PER_TABLE];
    if *table == 0 {
        *table = frames::allocate_user()?;
    }
    Some(unsafe { &mut *pointer(*table).cast::<u64>().add(index % PER_TABLE) })
}

impl Section {
    pub fn new(size: u64, writable: bool, file: Option<Arc<File>>) -> Result<Arc<Self>, Status> {
        let count = usize::try_from(size.div_ceil(PAGE)).map_err(|_| Status::NO_MEMORY)?;
        if file.is_none() && count > frames::user_pages() {
            return Err(Status::NO_MEMORY);
        }
        let mut tables = Vec::new();
        tables.try_reserve_exact(count.div_ceil(PER_TABLE)).map_err(|_| Status::NO_MEMORY)?;
        tables.resize(count.div_ceil(PER_TABLE), 0);
        if let Some(file) = &file {
            file.set_mapped(true);
        }
        let section = Section { tables: Mutex::new(tables), size, writable, file, image: false, parts: Vec::new() };
        if !section.is_file() {
            let mut tables = section.tables.lock();
            for i in 0..count {
                if i % 1024 == 0 && scheduler::program_is_ending() {
                    return Err(Status::PROCESS_IS_TERMINATING);
                }
                *slot(&mut tables, i).ok_or(Status::NO_MEMORY)? = frames::allocate_user().ok_or(Status::NO_MEMORY)?;
            }
        }
        Ok(Arc::new(section))
    }
    /// Eine Bibliothek. Geprüft wird sie erst beim Laden, denn bis dahin kann sich die Datei noch ändern.
    pub fn of_image(file: Arc<File>) -> Arc<Self> {
        file.set_mapped(true);
        Arc::new(Section { tables: Mutex::new(Vec::new()), size: file.size().into(), writable: false, file: Some(file), image: true, parts: Vec::new() })
    }
    /// Eine Programmdatei zum Ansehen, `size` Bytes groß, wie sie im Speicher läge. Gelesen wird auch hier nur, was jemand braucht.
    pub fn laid_out(file: Arc<File>, size: u64, parts: Vec<Piece>) -> Result<Arc<Self>, Status> {
        let mut section = Self::new(size, false, Some(file))?;
        if let Some(section) = Arc::get_mut(&mut section) {
            section.parts = parts;
        }
        Ok(section)
    }
    /// Reicht an `sink`, was von `start` bis `end` in der Datei steht, und an welche Stelle nach `start` es gehört.
    fn read(&self, file: &File, start: u64, end: u64, mut sink: impl FnMut(usize, &[u8])) -> Result<(), Status> {
        let mut read = |to: u64, from: u64, length: u64| {
            let mut at = (to - start) as usize;
            file.read(from, length, |bytes| {
                sink(at, bytes);
                at += bytes.len();
                Ok(())
            }).map(|_| ())
        };
        if self.parts.is_empty() {
            return read(start, start, end - start);
        }
        self.parts.iter().try_for_each(|part| {
            let (first, last) = (start.max(part.to), end.min(part.to + part.length));
            if first < last { read(first, part.from + (first - part.to), last - first) } else { Ok(()) }
        })
    }
    pub fn image(&self) -> Option<&File> {
        self.file.as_deref().filter(|_| self.image)
    }

    /// Kommen die Seiten erst bei Bedarf?
    pub fn is_of(&self, file: &File) -> bool {
        self.file.as_ref().is_some_and(|own| own.is_same(file))
    }
    pub fn is_file(&self) -> bool {
        self.file.is_some()
    }

    /// Physische Adresse der Seite an dieser Stelle. Sie muss da sein.
    pub fn page(&self, offset: u64) -> u64 {
        let index = (offset / PAGE) as usize;
        slot(&mut self.tables.lock(), index).map_or(0, |slot| *slot & !USES)
    }

    /// Holt die Seiten ab `offset` für eine Ansicht, was fehlt, aus der Datei. Sicher ist danach nur die Seite
    /// `needed`, für die anderen kann der Speicher fehlen, dann steht dort 0. Jede braucht später ein `give_back`.
    pub fn take(&self, offset: u64, needed: usize, pages: &mut [u64]) -> Result<(), Status> {
        let file = self.file.as_ref().ok_or(Status::NOT_MAPPED_VIEW)?;
        let first = (offset / PAGE) as usize;
        let mut tables = self.tables.lock();
        let mut fresh = [0u64; GROUP];
        let fresh = &mut fresh[..pages.len()];
        let give_up = |fresh: &[u64], status| {
            fresh.iter().filter(|&&page| page != 0).for_each(|&page| unsafe { frames::free(page, 0) });
            Err(status)
        };
        for i in 0..fresh.len() {
            let empty = slot(&mut tables, first + i).map(|slot| *slot == 0);
            if empty == Some(true) {
                fresh[i] = frames::allocate_user().unwrap_or(0);
            }
            if i == needed && (empty.is_none() || empty == Some(true) && fresh[i] == 0) {
                return give_up(fresh, Status::NO_MEMORY);
            }
        }
        if let Some(from) = fresh.iter().position(|&page| page != 0) {
            let to = fresh.iter().rposition(|&page| page != 0).unwrap_or(from) + 1;
            let start = (first + from) as u64 * PAGE;
            // Ist die Datei inzwischen kürzer, bleibt der Rest leer.
            let result = self.read(file, start, ((first + to) as u64 * PAGE).min(self.size), |at, mut bytes| {
                let mut at = from * PAGE as usize + at;
                while !bytes.is_empty() {
                    let (page, inside) = (fresh[at / PAGE as usize], at % PAGE as usize);
                    let count = bytes.len().min(PAGE as usize - inside);
                    if page != 0 {
                        unsafe { pointer(page).add(inside).copy_from_nonoverlapping(bytes.as_ptr(), count) };
                    }
                    at += count;
                    bytes = &bytes[count..];
                }
            });
            if let Err(status) = result {
                let failed = give_up(fresh, status);
                if pages.len() == 1 || status == Status::PROCESS_IS_TERMINATING {
                    return failed;
                }
                // Vielleicht ist nur ein Nachbar nicht lesbar.
                drop(tables);
                pages.fill(0);
                return self.take(offset + needed as u64 * PAGE, 0, &mut pages[needed..=needed]);
            }
        }
        for (i, page) in pages.iter_mut().enumerate() {
            *page = 0;
            let Some(slot) = slot(&mut tables, first + i) else { continue };
            if fresh[i] != 0 {
                *slot = fresh[i];
            }
            if *slot != 0 && *slot & USES != USES {
                *slot += 1;
                *page = *slot & !USES;
            }
        }
        if pages[needed] == 0 {
            // Mehr Ansichten derselben Seite kann niemand zählen.
            drop(tables);
            self.give_back(offset, pages);
            return Err(Status::NO_MEMORY);
        }
        Ok(())
    }

    /// Diese Seiten zeigt eine Ansicht weniger. Die letzte gibt den Speicher frei.
    pub fn give_back(&self, offset: u64, pages: &[u64]) {
        let mut tables = self.tables.lock();
        for (i, _) in pages.iter().enumerate().filter(|(_, &page)| page != 0) {
            let Some(slot) = slot(&mut tables, (offset / PAGE) as usize + i) else { continue };
            assert!(*slot & USES != 0, "Seite eines Abschnitts zu oft zurückgegeben");
            *slot -= 1;
            if *slot & USES == 0 {
                unsafe { frames::free(*slot, 0) };
                *slot = 0;
            }
        }
    }

    /// Schreibt eine Seite zurück in die Datei. Ihre Größe ändert sich dadurch nie.
    pub fn save(&self, offset: u64) -> Result<(), Status> {
        let Some(file) = &self.file else { return Ok(()) };
        let length = self.size.min(file.size().into()).saturating_sub(offset).min(PAGE);
        let mut from = self.page(offset);
        file.write(Start::At(offset), length, |bytes| {
            // Das Programm darf gleichzeitig weiterschreiben, deshalb entsteht hier nie eine Referenz.
            unsafe { bytes.as_mut_ptr().copy_from_nonoverlapping(pointer(from), bytes.len()) };
            from += bytes.len() as u64;
            Ok(())
        }).map(|_| ())
    }
}

impl Drop for Section {
    /// Jede Ansicht hält ihn fest, also zeigt keine Seitentabelle mehr hierher.
    fn drop(&mut self) {
        for &table in self.tables.lock().iter().filter(|&&table| table != 0) {
            for i in 0..PER_TABLE {
                let page = unsafe { pointer(table).cast::<u64>().add(i).read() } & !USES;
                if page != 0 {
                    unsafe { frames::free(page, 0) };
                }
            }
            unsafe { frames::free(table, 0) };
        }
        if let Some(file) = &self.file {
            file.set_mapped(false);
        }
    }
}
