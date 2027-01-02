// SPDX-License-Identifier: GPL-2.0-or-later
//! FAT32 mit langen Dateinamen (Microsoft FAT32 File System Specification).
//!
//! Der Inhalt eines Datenträgers ist nicht vertrauenswürdig. Jede Nummer daraus wird vor
//! der Benutzung geprüft, und jede Kette hat eine Obergrenze, denn sie kann im Kreis
//! laufen.
//!
//! Hier steht, wie Sektoren, Ketten und Verzeichnisse abgelegt sind. Darüber liegen `tree`
//! (Pfade, Anlegen, Löschen, Umbenennen, Rechte) und `file` (Inhalt lesen und schreiben).
//!
//! Reihenfolge beim Schreiben: Neues wird erst fertig angelegt und dann eingetragen, Altes erst
//! ausgetragen und dann freigegeben. Fällt mittendrin der Strom aus, geht höchstens Platz
//! verloren. Zwei Dateien teilen sich nur dann einen Inhalt, wenn es beim Umbenennen passiert.
mod file;
mod locks;
pub mod name;
mod partition;
#[cfg(feature = "selftest")]
pub mod test;
mod tree;
mod watch;

pub use file::{File, Start};
pub use partition::find as find_volumes;

/// Setzt vor den Pfad einer offenen Datei `C:`, wenn sie auf dem Laufwerk mit dem System liegt. Bei anderen steht ihr Buchstabe schon davor.
pub fn with_drive(path: &str) -> alloc::string::String {
    if path.starts_with('\\') { alloc::format!("C:{path}") } else { path.into() }
}
#[cfg(feature = "selftest")]
pub use partition::test as test_partitions;
pub use name::Name;
pub use watch::Watch;
#[cfg(feature = "selftest")]
pub use tree::remembered_pages;
pub use tree::{label, rooms, make_agent_home, make_home, owner, number_value, set_number_value, set_text_value, text_value, text_values, PLACES, PLACE_KEYS, make_locked, make_service_home, make_shown, SYSTEM_TEMP, drives, places, shut_down, mount_data, mount_system, open, open_as, open_traced, rename, Change, Folder, Request, Version};

use crate::{scheduler::{self, Mutex}, virtio::{Disk, SECTOR}};
use alloc::{collections::BTreeMap, vec, vec::Vec};
use nt::{access::{DELETE, FILE_ALL}, Status, FILE_DELETE_ON_CLOSE, FILE_OVERWRITE_IF};
use tree::Tree;

const ENTRY: usize = 32;
const MAX_NAME: usize = 255;
/// Laut Spezifikation höchstens 2 MiB pro Verzeichnis.
const MAX_ENTRIES: usize = 65536;
const READ_ONLY: u8 = 0x01;
const LABEL: u8 = 0x08;
const DIRECTORY: u8 = 0x10;
const LONG_NAME: u8 = 0x0f;
/// Erstes Byte eines gelöschten Eintrags
const DELETED: u8 = 0xe5;
/// So viele Einträge darf eine Pfadsuche insgesamt ansehen. Sonst könnte ein Ordner, der
/// sich selbst enthält, sie fast beliebig verlängern.
const MAX_SEARCH: usize = 4 * MAX_ENTRIES;
/// Ende einer Kette
const LAST: u32 = 0x0fff_ffff;
/// Einträge der Dateitabelle pro Sektor
const PER_SECTOR: u32 = SECTOR as u32 / 4;

/// Speichert Einstellungen des Kernels: erst daneben, dann tauschen. Die alten überleben auch einen Stromausfall mittendrin.
pub fn replace(place: &str, beside: &str, text: &[u8]) -> Result<(), Status> {
    let wide = |text: &str| text.encode_utf16().collect::<Vec<u16>>();
    let request = Request { access: FILE_ALL, share: 0, disposition: FILE_OVERWRITE_IF, ..Request::reading() };
    let (file, ..) = open_as(&wide(beside), None, &request)?;
    let mut rest = text;
    file.write(Start::At(0), text.len() as u64, |place| {
        let (now, later) = rest.split_at(place.len());
        place.copy_from_slice(now);
        rest = later;
        Ok(())
    })?;
    file.flush()?;
    file.rename(&wide(place)[2..], true, None)
}

/// Entfernt so eine Datei. Gibt es sie nicht, ist es auch recht.
pub fn discard(place: &str) -> Result<(), Status> {
    let request = Request { access: DELETE, share: 0, options: FILE_DELETE_ON_CLOSE, ..Request::reading() };
    match open_as(&place.encode_utf16().collect::<Vec<u16>>(), None, &request) {
        Err(Status::OBJECT_NAME_NOT_FOUND) => Ok(()),
        done => done.map(drop),
    }
}

pub enum Source {
    /// Ein Stück davon: Anfang und Länge in Sektoren
    Disk(&'static Disk, u64, u64),
    /// Vom Startmedium in den Arbeitsspeicher geladen
    Ram(Mutex<&'static mut [u8]>),
    /// Inhalt und wie viele Sektoren noch geschrieben werden, bevor der „Strom ausfällt“
    #[cfg(feature = "selftest")]
    Memory(Mutex<(Vec<u8>, usize)>),
}
impl Source {
    /// Stelle auf dem ganzen Datenträger. Über das eigene Stück hinaus geht nichts.
    fn place(&self, sector: u64, count: usize) -> Result<u64, Status> {
        let Source::Disk(_, start, length) = self else { return Ok(sector) };
        let end = sector.checked_add(count as u64).ok_or(Status::INVALID_PARAMETER)?;
        if end > *length { Err(Status::INVALID_PARAMETER) } else { Ok(start + sector) }
    }
    /// Der wievielte Datenträger es ist und wie viele Sektoren der ganze hat
    fn origin(&self) -> (u32, u64) {
        match self {
            Source::Disk(disk, ..) => (crate::virtio::number(disk), disk.sectors),
            _ => (u32::MAX, self.sectors()),
        }
    }
    fn sectors(&self) -> u64 {
        match self {
            Source::Disk(_, _, length) => *length,
            Source::Ram(memory) => (memory.lock().len() / SECTOR) as u64,
            #[cfg(feature = "selftest")]
            Source::Memory(memory) => (memory.lock().0.len() / SECTOR) as u64,
        }
    }
    fn read(&self, sector: u64, count: usize, sink: impl FnOnce(&[u8]) -> Result<(), Status>)
        -> Result<(), Status> {
        match self {
            Source::Disk(disk, ..) => disk.read(self.place(sector, count)?, count, sink),
            Source::Ram(memory) => {
                let start = sector as usize * SECTOR;
                sink(memory.lock().get(start..start + count * SECTOR).ok_or(Status::INVALID_PARAMETER)?)
            }
            #[cfg(feature = "selftest")]
            Source::Memory(memory) => {
                let start = sector as usize * SECTOR;
                sink(memory.lock().0.get(start..start + count * SECTOR).ok_or(Status::INVALID_PARAMETER)?)
            }
        }
    }
    fn write(&self, sector: u64, count: usize, fill: impl FnOnce(&mut [u8]) -> Result<(), Status>)
        -> Result<(), Status> {
        match self {
            Source::Disk(disk, ..) => disk.write(self.place(sector, count)?, count, fill),
            Source::Ram(memory) => {
                let start = sector as usize * SECTOR;
                fill(memory.lock().get_mut(start..start + count * SECTOR).ok_or(Status::INVALID_PARAMETER)?)
            }
            #[cfg(feature = "selftest")]
            Source::Memory(memory) => {
                let mut new = vec![0; count * SECTOR];
                fill(&mut new)?;
                let (data, left) = &mut *memory.lock();
                let written = count.min(*left);
                *left -= written;
                let start = sector as usize * SECTOR;
                let target = data.get_mut(start..start + count * SECTOR).ok_or(Status::INVALID_PARAMETER)?;
                target[..written * SECTOR].copy_from_slice(&new[..written * SECTOR]);
                if written == count { Ok(()) } else { Err(Status::IO_DEVICE_ERROR) }
            }
        }
    }
    fn flush(&self) -> Result<(), Status> {
        match self {
            Source::Disk(disk, ..) => disk.flush(),
            Source::Ram(_) => Ok(()),
            #[cfg(feature = "selftest")]
            Source::Memory(_) => Ok(()),
        }
    }
    fn read_only(&self) -> bool {
        match self {
            Source::Disk(disk, ..) => disk.read_only,
            Source::Ram(_) => false,
            #[cfg(feature = "selftest")]
            Source::Memory(_) => false,
        }
    }
}

const BLOCK: usize = 4096;
/// Einträge eines Verzeichnisses je Sektor
const PER_ENTRY_SECTOR: u32 = (SECTOR / ENTRY) as u32;
/// Zusammen 4 MiB, sie entstehen erst bei Bedarf. Auch ein Ordner mit ein paar Tausend langen Namen soll hineinpassen, sonst liest jede Suche darin
/// alles neu. So einer ist `SharedDLLs` in der Registry, sobald ein großes Paket installiert ist.
const BLOCKS: usize = 1024;

/// Zwischenspeicher für kleine Zugriffe: Dateitabelle, Verzeichnisse, kurze Stücke. Was
/// geschrieben wird, geht immer sofort auch auf den Datenträger.
struct Cache {
    /// Nummer des Blocks und wann er zuletzt gebraucht wurde
    blocks: Vec<(u64, u64)>,
    /// Welcher Block wo liegt
    places: BTreeMap<u64, usize>,
    clock: u64,
    /// Jeder für sich, so große Stücke am Stück hat der Kernel nicht.
    data: Vec<Vec<u8>>,
    most: usize,
}

impl Cache {
    fn new(most: usize) -> Cache {
        Cache { blocks: vec![(u64::MAX, 0)], places: BTreeMap::new(), clock: 0, data: vec![vec![0; BLOCK]], most }
    }
    /// Ein Block mehr, solange Speicher da ist
    fn grow(&mut self) -> Option<usize> {
        let mut block = Vec::new();
        if self.data.len() >= self.most || block.try_reserve_exact(BLOCK).is_err() {
            return None;
        }
        block.resize(BLOCK, 0);
        self.data.push(block);
        self.blocks.push((u64::MAX, 0));
        Some(self.data.len() - 1)
    }
    /// Platz des Blocks, falls nötig wird er gelesen.
    fn load(&mut self, source: &Source, number: u64) -> Result<usize, Status> {
        let index = match self.places.get(&number) {
            Some(&index) => index,
            None => {
                let mut oldest = (0..self.blocks.len()).min_by_key(|&i| self.blocks[i].1).unwrap_or(0);
                if self.blocks[oldest].0 != u64::MAX {
                    oldest = self.grow().unwrap_or(oldest);
                }
                // Bleibt ungültig, falls das Lesen scheitert.
                self.forget(oldest);
                let first = number * (BLOCK / SECTOR) as u64;
                let left = source.sectors().saturating_sub(first);
                let sectors = left.min((BLOCK / SECTOR) as u64) as usize;
                let data = &mut self.data[oldest];
                data[sectors * SECTOR..].fill(0);
                source.read(first, sectors, |bytes| {
                    data[..bytes.len()].copy_from_slice(bytes);
                    Ok(())
                })?;
                self.blocks[oldest].0 = number;
                self.places.insert(number, oldest);
                oldest
            }
        };
        self.clock += 1;
        self.blocks[index].1 = self.clock;
        Ok(index)
    }
    /// Was dort liegt, gilt nicht mehr.
    fn forget(&mut self, index: usize) {
        let (number, _) = core::mem::replace(&mut self.blocks[index], (u64::MAX, 0));
        self.places.remove(&number);
    }
}

pub struct Volume {
    source: Source,
    /// Laufwerksbuchstabe
    pub letter: u8,
    /// Nummer, die beim Formatieren vergeben wird
    pub serial: u32,
    cache: Mutex<Cache>,
    /// Anfang der Dateitabelle und der Daten in Sektoren
    table: u64,
    /// Abstand zur zweiten, gespiegelten Tabelle, falls es sie gibt
    mirror: Option<u64>,
    data: u64,
    /// Sektoren pro Cluster
    cluster: u32,
    /// Gültige Cluster-Nummern sind 2 bis ausschließlich `end`.
    end: u32,
    root: u32,
    /// Sektor mit der Anzahl freier Cluster
    summary: u64,
    /// Where a rename in progress is noted, see `note_move`. `None` if someone else uses that sector.
    note: Option<u64>,
    /// Schützt alle Verzeichnisse und die Vergabe von Platz.
    tree: Mutex<Tree>,
}

/// Eintrag eines Verzeichnisses
#[derive(Clone, Copy)]
pub struct Entry {
    raw: [u8; ENTRY],
}
impl Entry {
    pub fn directory(&self) -> bool {
        self.raw[11] & DIRECTORY != 0
    }
    pub fn size(&self) -> u32 {
        if self.directory() { 0 } else { u32_at(&self.raw, 28) }
    }
    fn first(&self) -> u32 {
        (u32::from(u16_at(&self.raw, 20)) << 16 | u32::from(u16_at(&self.raw, 26))) & 0x0fff_ffff
    }
    fn set(&mut self, first: u32, size: u32) {
        self.raw[20..22].copy_from_slice(&((first >> 16) as u16).to_le_bytes());
        self.raw[26..28].copy_from_slice(&(first as u16).to_le_bytes());
        self.raw[28..32].copy_from_slice(&size.to_le_bytes());
    }
}

/// Fundstelle eines Eintrags: Nummer im Verzeichnis und Einträge des langen Namens davor
#[derive(Clone, Copy, PartialEq)]
struct Slot {
    index: u32,
    parts: u32,
}

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}
fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from(u16_at(bytes, at)) | u32::from(u16_at(bytes, at + 2)) << 16
}

impl Volume {
    pub fn mount(source: Source, letter: u8) -> Result<Self, Status> {
        let mut boot = [0u8; SECTOR];
        source.read(0, 1, |bytes| {
            boot.copy_from_slice(bytes);
            Ok(())
        })?;
        let cluster = u32::from(boot[13]);
        let (reserved, tables) = (u64::from(u16_at(&boot, 14)), u64::from(boot[16]));
        let (total, table_size) = (u64::from(u32_at(&boot, 32)), u64::from(u32_at(&boot, 36)));
        let data = reserved + tables * table_size;
        // Sind die Tabellen nicht gespiegelt, gilt nur die hier genannte.
        let flags = u64::from(u16_at(&boot, 40));
        let mirrored = flags & 0x80 == 0;
        let active = if mirrored { 0 } else { flags & 0xf };
        let valid = u16_at(&boot, 510) == 0xaa55
            && usize::from(u16_at(&boot, 11)) == SECTOR
            && cluster.is_power_of_two()
            && reserved != 0
            && matches!(tables, 1 | 2)
            && active < tables
            && [17, 19, 22, 42].iter().all(|&at| u16_at(&boot, at) == 0) // nicht FAT12/16
            && table_size != 0
            && total <= source.sectors()
            && data < total;
        if !valid {
            return Err(Status::UNRECOGNIZED_VOLUME);
        }
        let clusters = (total - data) / u64::from(cluster);
        let end = clusters + 2;
        if clusters == 0 || end > 0x0fff_fff7 || end > table_size * u64::from(PER_SECTOR) {
            return Err(Status::UNRECOGNIZED_VOLUME);
        }
        let root = u32_at(&boot, 44) & 0x0fff_ffff;
        let mut volume = Volume {
            source,
            letter,
            serial: u32_at(&boot, 67),
            cache: Mutex::new(Cache::new(BLOCKS)),
            table: reserved + active * table_size,
            mirror: (mirrored && tables == 2).then_some(table_size),
            data,
            cluster,
            end: end as u32,
            root,
            summary: Some(u64::from(u16_at(&boot, 48))).filter(|&at| at < reserved).unwrap_or(0),
            tree: Mutex::new(Tree::new(root, letter)),
            note: None,
        };
        volume.sector(volume.root)?;
        if reserved >= 32 && !volume.source.read_only() {
            volume.finish_move()?;
        }
        Ok(volume)
    }

    pub fn megabytes(&self) -> u64 {
        u64::from(self.end - 2) * u64::from(self.cluster) / 2048
    }

    /// Alle Cluster, davon freie, und Sektoren pro Cluster.
    pub fn space(&self) -> Result<(u32, u32, u32), Status> {
        let mut tree = self.tree.lock();
        let free = match tree.free {
            Some(free) => free,
            None => {
                let mut free = 0;
                let mut sector = 0;
                while sector * PER_SECTOR < self.end {
                    if sector % 64 == 0 && scheduler::program_is_ending() {
                        return Err(Status::PROCESS_IS_TERMINATING);
                    }
                    let (entries, first) = (self.entries(sector)?, sector * PER_SECTOR);
                    free += (0..PER_SECTOR).filter(|i| (2..self.end).contains(&(first + i))
                        && entries[*i as usize] & LAST == 0).count() as u32;
                    sector += 1;
                }
                tree.free = Some(free);
                free
            }
        };
        Ok((self.end - 2, free, self.cluster))
    }

    /// Eintrag mit dem Namen des Datenträgers: wo er steht und die 11 Zeichen darin
    fn find_label(&self) -> Result<Option<(u64, [u8; 11])>, Status> {
        let mut cluster = self.root;
        for _ in 0..MAX_ENTRIES * ENTRY / self.cluster_bytes() as usize + 1 {
            let start = self.sector(cluster)? * SECTOR as u64;
            for at in (start..start + self.cluster_bytes()).step_by(ENTRY) {
                let mut raw = [0; ENTRY];
                self.bytes(at, &mut raw)?;
                if raw[0] == 0 {
                    return Ok(None);
                }
                if raw[0] != DELETED && raw[11] & 0x3f != LONG_NAME && raw[11] & (LABEL | DIRECTORY) == LABEL {
                    return Ok(raw[..11].try_into().ok().map(|name| (at, name)));
                }
            }
            let Some(next) = self.next(cluster)? else { return Ok(None) };
            cluster = next;
        }
        Err(Status::FILE_CORRUPT)
    }
    /// Name des Datenträgers. Der mit dem System heißt ohne eigenen Namen wie das System, andere haben dann keinen.
    pub fn label(&self) -> Result<Vec<u16>, Status> {
        let _tree = self.tree.lock();
        Ok(match self.find_label()? {
            Some((_, name)) => {
                let end = name.iter().rposition(|&c| c != b' ').map_or(0, |at| at + 1);
                // Zeichen außerhalb von ASCII hängen von der Sprache des Schreibers ab.
                name[..end].iter().map(|&c| if (0x20..0x7f).contains(&c) { c.into() } else { b'?'.into() }).collect()
            }
            None if self.letter == b'C' => "NyuOS".encode_utf16().collect(),
            None => Vec::new(),
        })
    }
    /// Wie bei Windows höchstens 11 Zeichen, und alle werden groß. Leer nimmt den Namen weg.
    pub fn set_label(&self, name: &[u16]) -> Result<(), Status> {
        let mut raw = [0; ENTRY];
        raw[..11].fill(b' ');
        raw[11] = LABEL;
        for (at, &c) in name.iter().enumerate() {
            let Some(c) = u8::try_from(c).ok().filter(|c| (0x20..0x7f).contains(c) && !b"\"*+,./:;<=>?[\\]|".contains(c)) else {
                return Err(Status::INVALID_PARAMETER);
            };
            *raw[..11].get_mut(at).ok_or(Status::INVALID_PARAMETER)? = c.to_ascii_uppercase();
        }
        if self.source.read_only() {
            return Err(Status::MEDIA_WRITE_PROTECTED);
        }
        let mut tree = self.tree.lock();
        let old = self.find_label()?;
        match old {
            Some((at, _)) if raw[..11] == [b' '; 11] => self.store(at, &[DELETED]),
            Some((at, _)) => self.store(at, &raw[..11]),
            None if raw[..11] == [b' '; 11] => Ok(()),
            None => self.insert(&mut tree, self.root, &[raw]).map(drop),
        }
    }

    fn cluster_bytes(&self) -> u64 {
        u64::from(self.cluster) * SECTOR as u64
    }

    /// Erster Sektor eines Clusters.
    fn sector(&self, cluster: u32) -> Result<u64, Status> {
        if !(2..self.end).contains(&cluster) {
            return Err(Status::FILE_CORRUPT);
        }
        Ok(self.data + u64::from(cluster - 2) * u64::from(self.cluster))
    }

    /// Nächster Cluster der Kette, `None` am Ende.
    fn next(&self, cluster: u32) -> Result<Option<u32>, Status> {
        self.sector(cluster)?;
        let mut value = [0; 4];
        self.bytes(self.table * SECTOR as u64 + u64::from(cluster) * 4, &mut value)?;
        self.follow(u32::from_le_bytes(value))
    }
    /// Ein ganzer Sektor der Tabelle
    fn table_sector(&self, number: u32, target: &mut [u8; SECTOR]) -> Result<(), Status> {
        self.bytes((self.table + u64::from(number)) * SECTOR as u64, target)
    }
    /// Wohin ein Eintrag der Tabelle zeigt
    fn follow(&self, value: u32) -> Result<Option<u32>, Status> {
        match value & LAST {
            0x0fff_fff8.. => Ok(None),
            next => self.sector(next).map(|_| Some(next)),
        }
    }

    /// Liest über den Zwischenspeicher. `offset` zählt ab Anfang des Datenträgers.
    fn bytes(&self, mut offset: u64, mut target: &mut [u8]) -> Result<(), Status> {
        let mut cache = self.cache.lock();
        while !target.is_empty() {
            let start = offset as usize % BLOCK;
            let count = target.len().min(BLOCK - start);
            let index = cache.load(&self.source, offset / BLOCK as u64)?;
            target[..count].copy_from_slice(&cache.data[index][start..][..count]);
            target = &mut target[count..];
            offset += count as u64;
        }
        Ok(())
    }

    /// Schreibt wenige Bytes, der Rest der betroffenen Sektoren bleibt, wie er ist.
    fn store(&self, mut offset: u64, mut bytes: &[u8]) -> Result<(), Status> {
        let mut cache = self.cache.lock();
        while !bytes.is_empty() {
            let (number, start) = (offset / BLOCK as u64, offset as usize % BLOCK);
            let count = bytes.len().min(BLOCK - start);
            let index = cache.load(&self.source, number)?;
            let block = &mut cache.data[index];
            block[start..start + count].copy_from_slice(&bytes[..count]);
            let (first, end) = (start / SECTOR, (start + count).div_ceil(SECTOR));
            let result = self.source.write(number * (BLOCK / SECTOR) as u64 + first as u64, end - first, |target| {
                target.copy_from_slice(&block[first * SECTOR..end * SECTOR]);
                Ok(())
            });
            if result.is_err() {
                cache.forget(index); // Was wirklich dort steht, ist unklar.
                return result;
            }
            bytes = &bytes[count..];
            offset += count as u64;
        }
        Ok(())
    }

    /// Schreibt ganze Sektoren am Zwischenspeicher vorbei.
    fn write_sectors(&self, sector: u64, count: usize, fill: impl FnOnce(&mut [u8]) -> Result<(), Status>)
        -> Result<(), Status> {
        let result = self.source.write(sector, count, fill);
        if result == Err(Status::IO_DEVICE_ERROR) {
            crate::events::disk_refused();
        }
        // Erst danach: Wer den Block inzwischen gelesen hat, könnte noch das Alte haben.
        let per_block = (BLOCK / SECTOR) as u64;
        let changed = sector / per_block..(sector + count as u64).div_ceil(per_block);
        let mut cache = self.cache.lock();
        let old: Vec<usize> = cache.places.range(changed).map(|place| *place.1).collect();
        old.into_iter().for_each(|index| cache.forget(index));
        drop(cache);
        result
    }

    /// Füllt einen Bereich mit Nullen.
    fn clear(&self, mut offset: u64, mut length: u64) -> Result<(), Status> {
        const NULLS: [u8; SECTOR] = [0; SECTOR];
        while length > 0 {
            let inside = offset % SECTOR as u64;
            let count = if inside != 0 || length < SECTOR as u64 {
                let count = length.min(SECTOR as u64 - inside);
                self.store(offset, &NULLS[..count as usize])?;
                count
            } else {
                let sectors = (length / SECTOR as u64).min((crate::virtio::MAX_READ / SECTOR) as u64);
                self.write_sectors(offset / SECTOR as u64, sectors as usize, |target| {
                    target.fill(0);
                    Ok(())
                })?;
                sectors * SECTOR as u64
            };
            offset += count;
            length -= count;
        }
        Ok(())
    }

    /// Ein Sektor der Dateitabelle.
    fn entries(&self, sector: u32) -> Result<[u32; PER_SECTOR as usize], Status> {
        let mut bytes = [0u8; SECTOR];
        self.bytes((self.table + u64::from(sector)) * SECTOR as u64, &mut bytes)?;
        Ok(core::array::from_fn(|i| u32_at(&bytes, 4 * i)))
    }

    /// Setzt aufeinanderfolgende Einträge der Dateitabelle innerhalb eines Sektors.
    fn set_entries(&self, first: u32, values: impl ExactSizeIterator<Item = u32>) -> Result<(), Status> {
        let (sector, start, count) = (first / PER_SECTOR, (first % PER_SECTOR) as usize, values.len());
        let mut entries = self.entries(sector)?;
        // Die oberen vier Bits sind reserviert und bleiben.
        entries[start..].iter_mut().zip(values).for_each(|(entry, value)| *entry = *entry & !LAST | value);
        let mut bytes = [0u8; SECTOR];
        bytes.chunks_exact_mut(4).zip(entries).for_each(|(bytes, entry)| bytes.copy_from_slice(&entry.to_le_bytes()));
        let offset = self.table * SECTOR as u64 + u64::from(first) * 4;
        let changed = &bytes[4 * start..4 * (start + count)];
        self.store(offset, changed)?;
        match self.mirror {
            Some(distance) => self.store(offset + distance * SECTOR as u64, changed),
            None => Ok(()),
        }
    }

    /// Belegt bis zu `wanted` zusammenhängende Cluster und hängt sie an `previous` an.
    /// Liefert den ersten und die Anzahl.
    fn allocate(&self, tree: &mut Tree, wanted: u32, previous: Option<u32>) -> Result<(u32, u32), Status> {
        if tree.free == Some(0) {
            return Err(Status::DISK_FULL);
        }
        self.forget_summary(tree)?;
        let begin = tree.search.clamp(2, self.end - 1);
        let sectors = self.end.div_ceil(PER_SECTOR);
        // Einmal rundherum. Den ersten Sektor zweimal, denn begonnen wird mitten darin.
        for step in 0..=sectors {
            let sector = (begin / PER_SECTOR + step) % sectors;
            let from = if step == 0 { begin % PER_SECTOR } else { 0 };
            let entries = self.entries(sector)?;
            let free = |i: &u32| (2..self.end).contains(&(sector * PER_SECTOR + i)) && entries[*i as usize] & LAST == 0;
            let Some(first) = (from..PER_SECTOR).find(free) else { continue };
            let count = (first..PER_SECTOR).take(wanted as usize).take_while(free).count() as u32;
            let first = sector * PER_SECTOR + first;
            self.set_entries(first, (0..count as usize).map(|i| {
                if i as u32 + 1 == count { LAST } else { first + i as u32 + 1 }
            }))?;
            tree.search = first + count;
            tree.free = tree.free.map(|free| free.saturating_sub(count));
            if let Some(previous) = previous {
                self.sector(previous)?;
                self.set_entries(previous, [first].into_iter())?;
            }
            return Ok((first, count));
        }
        tree.free = Some(0);
        Err(Status::DISK_FULL)
    }

    /// Gibt eine Kette frei. Sie darf nirgends mehr eingetragen sein.
    fn release(&self, tree: &mut Tree, first: u32) -> Result<(), Status> {
        self.forget_summary(tree)?;
        let mut at = Some(first).filter(|&first| self.sector(first).is_ok());
        while let Some(first) = at {
            // Aufeinanderfolgende Cluster auf einmal. Schon freie beenden die Kette, dadurch
            // endet auch eine, die im Kreis läuft.
            let entries = self.entries(first / PER_SECTOR)?;
            let (mut count, mut next) = (0, first);
            while next == first + count && next / PER_SECTOR == first / PER_SECTOR {
                next = entries[(next % PER_SECTOR) as usize] & LAST;
                if next == 0 {
                    break;
                }
                count += 1;
            }
            if count > 0 {
                self.set_entries(first, (0..count as usize).map(|_| 0))?;
                tree.free = tree.free.map(|free| free.saturating_add(count));
                tree.search = tree.search.min(first);
            }
            at = Some(next).filter(|&next| self.sector(next).is_ok());
        }
        Ok(())
    }

    /// Die Anzahl freier Cluster auf dem Datenträger stimmt ab jetzt nicht mehr. „Unbekannt“
    /// ist erlaubt, eine falsche Zahl nicht.
    fn forget_summary(&self, tree: &mut Tree) -> Result<(), Status> {
        if self.source.read_only() {
            return Err(Status::MEDIA_WRITE_PROTECTED);
        }
        if !tree.summary_gone && self.summary != 0 {
            let mut mark = [0; 4];
            self.bytes(self.summary * SECTOR as u64 + 484, &mut mark)?;
            if &mark == b"rrAa" {
                self.store(self.summary * SECTOR as u64 + 488, &[0xff; 8])?;
            }
        }
        tree.summary_gone = true;
        Ok(())
    }

    /// Ruft `visit` für jeden Eintrag eines Verzeichnisses ab der Nummer `from` auf, bis es
    /// `true` liefert.
    fn list(&self, first: u32, from: u32, left: &mut usize,
        mut visit: impl FnMut(&Name, Entry, Slot) -> bool) -> Result<(), Status> {
        let mut name = Name::new();
        let mut cluster = first;
        let mut index = 0;
        // Was sicher davor liegt, wird übersprungen. Ein langer Name steht in höchstens 20 Einträgen vor seinem eigentlichen.
        let mut skip = from.saturating_sub(20) / PER_ENTRY_SECTOR;
        loop {
            let start = self.sector(cluster)?;
            let over = skip.min(self.cluster);
            (skip, index) = (skip - over, index + over * PER_ENTRY_SECTOR);
            for sector in start + u64::from(over)..start + u64::from(self.cluster) {
                if sector % 8 == 0 && scheduler::program_is_ending() {
                    return Err(Status::PROCESS_IS_TERMINATING);
                }
                *left = left.saturating_sub(SECTOR / ENTRY);
                if index as usize + SECTOR / ENTRY > MAX_ENTRIES || *left == 0 {
                    return Err(Status::FILE_CORRUPT);
                }
                let mut entries = [0u8; SECTOR];
                self.bytes(sector * SECTOR as u64, &mut entries)?;
                for raw in entries.as_chunks::<ENTRY>().0 {
                    if raw[0] == 0 {
                        return Ok(());
                    }
                    let is_entry = name.add(raw);
                    index += 1;
                    let slot = Slot { index: index - 1, parts: name.parts() };
                    if is_entry && slot.index >= from && visit(&name, Entry { raw: *raw }, slot) {
                        return Ok(());
                    }
                }
            }
            match self.next(cluster)? {
                Some(next) => cluster = next,
                None => return Ok(()),
            }
        }
    }

    /// Stelle eines Eintrags auf dem Datenträger. Gibt es ihn noch nicht, wird das Verzeichnis
    /// mit `grow` verlängert.
    fn place(&self, directory: u32, index: u32, mut grow: Option<&mut Tree>) -> Result<u64, Status> {
        let per_cluster = self.cluster * PER_SECTOR / 8;
        if index as usize >= MAX_ENTRIES {
            return Err(Status::DISK_FULL);
        }
        let mut cluster = directory;
        for _ in 0..index / per_cluster {
            cluster = match (self.next(cluster)?, &mut grow) {
                (Some(next), _) => next,
                (None, None) => return Err(Status::FILE_CORRUPT),
                (None, Some(tree)) => {
                    // Erst leeren, dann anhängen. Sonst stünde dort kurz ein alter Inhalt.
                    let (new, _) = self.allocate(tree, 1, None)?;
                    self.clear(self.sector(new)? * SECTOR as u64, self.cluster_bytes())?;
                    self.set_entries(cluster, [new].into_iter())?;
                    new
                }
            };
        }
        Ok(self.sector(cluster)? * SECTOR as u64 + u64::from(index % per_cluster) * ENTRY as u64)
    }

    /// Trägt Einträge hintereinander in ein Verzeichnis ein: erst der lange Name, zuletzt der
    /// eigentliche Eintrag.
    fn insert(&self, tree: &mut Tree, directory: u32, entries: &[[u8; ENTRY]]) -> Result<Slot, Status> {
        let wanted = entries.len() as u32;
        let (mut run, mut index, mut end) = (0, 0, None);
        let mut cluster = directory;
        'search: loop {
            let start = self.sector(cluster)?;
            for sector in start..start + u64::from(self.cluster) {
                let mut raw = [0u8; SECTOR];
                self.bytes(sector * SECTOR as u64, &mut raw)?;
                for raw in raw.as_chunks::<ENTRY>().0 {
                    if raw[0] == 0 {
                        end = Some(index);
                        break 'search;
                    }
                    run = if raw[0] == DELETED { run + 1 } else { 0 };
                    index += 1;
                    if run == wanted {
                        break 'search;
                    }
                }
                if index as usize >= MAX_ENTRIES {
                    return Err(Status::DISK_FULL);
                }
            }
            match self.next(cluster)? {
                Some(next) => cluster = next,
                None => break,
            }
        }
        let first = index - run;
        // Was hinter dem Ende steht, ist nicht unbedingt leer. Deshalb das neue Ende zuerst.
        if end.is_some() {
            let at = first + wanted;
            let per_cluster = self.cluster * PER_SECTOR / 8;
            if at % per_cluster != 0 {
                self.store(self.place(directory, at, Some(tree))?, &[0; ENTRY])?;
            } else if (at as usize) < MAX_ENTRIES {
                match self.place(directory, at, None) {
                    Ok(place) => self.store(place, &[0; ENTRY])?,
                    Err(Status::FILE_CORRUPT) => {} // Das Verzeichnis endet genau hier.
                    Err(status) => return Err(status),
                }
            }
        }
        // Zuerst alles hinter dem bisherigen Ende, das sieht noch niemand. Davor sind Teile eines
        // langen Namens ohne den eigentlichen Eintrag bedeutungslos. Als Letztes kommt der, der
        // das Ende überschreibt oder der Eintrag selbst ist: Damit ist alles auf einmal da.
        let last = if end.is_some() { run.min(wanted - 1) } else { wanted - 1 };
        for i in (last + 1..wanted).chain(0..=last) {
            self.store(self.place(directory, first + i, Some(tree))?, &entries[i as usize])?;
        }
        Ok(Slot { index: first + wanted - 1, parts: wanted - 1 })
    }

    /// Streicht einen Eintrag samt langem Namen.
    fn erase(&self, directory: u32, slot: Slot) -> Result<(), Status> {
        // Der eigentliche Eintrag zuerst, ohne ihn sind die anderen bedeutungslos.
        for index in (slot.index.saturating_sub(slot.parts)..=slot.index).rev() {
            self.store(self.place(directory, index, None)?, &[DELETED])?;
        }
        Ok(())
    }
}
