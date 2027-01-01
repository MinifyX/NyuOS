// SPDX-License-Identifier: GPL-2.0-or-later
//! Lädt Programme im PE-Format von Windows (`.exe`). Aufbau nach der öffentlichen
//! PE-Spezifikation von Microsoft.
//!
//! Der Dateiinhalt gilt als feindlich: Jeder Wert daraus wird geprüft, bevor er benutzt
//! wird. Beschreibbarer und zugleich ausführbarer Code wird abgelehnt.
use crate::{fat, memory::{image::{Block, Lazy, Part}, kept, paging::Rights, pointer, section::{Piece, Section}, space::Space, PAGE}};
use alloc::{boxed::Box, sync::Arc, vec::Vec};
use nt::Status;

const MAX_SIZE: u64 = 1 << 30;
const MAX_SECTIONS: usize = 96;
/// Ab dieser Größe kommt von einer Bibliothek nur, was jemand braucht, siehe `memory::image`.
pub const LARGE: u64 = 4 << 20;
/// So viele Seiten mit festen Adressen passen am Stück in den Heap.
const MAX_BLOCKS: usize = 1 << 16;
/// So viele feste Adressen dürfen über das Ende ihrer Seite reichen. Beim Laden einer Seite werden sie einzeln gelesen.
const MAX_EDGES: usize = 256;
/// So weit vorn müssen alle Köpfe liegen.
const MAX_HEADERS: u64 = 1 << 16;
const BAD: Status = Status::INVALID_IMAGE_FORMAT;

/// Programme, die ohne Bibliotheken direkt mit dem Kernel sprechen.
const NATIVE: u16 = 1;
const CONSOLE: u16 = 3;

/// Verzeichnisse am Ende des Kopfes.
const IMPORTS: usize = 1;
const RELOCATIONS: usize = 5;
const THREAD_LOCAL: usize = 9;
const DELAY_IMPORTS: usize = 13;
const DOT_NET: usize = 14;

pub struct Image {
    pub base: u64,
    pub size: u64,
    pub entry: u64,
    /// Größe des Stapels, und was davon gleich belegt ist
    pub stack: u64,
    pub stack_commit: u64,
    /// Normales Windows-Programm. Um Importe und alles Weitere kümmert sich `ntdll`.
    pub needs_library: bool,
    pub is_32: bool,
}

/// Woher ein Programm kommt. Gelesen wird stückweise, denn große Programme passen nicht am Stück in den Heap.
pub trait Source {
    fn size(&self) -> u64;
    /// Nur bei Dateien auf einem Datenträger
    fn version(&self) -> Option<fat::Version> {
        None
    }
    fn file(&self) -> Option<&fat::File> {
        None
    }
    /// Ohne Laufwerk. Auch das nur bei Dateien auf einem Datenträger
    fn path(&self) -> Option<Vec<u16>> {
        None
    }
    /// Wird als Bibliothek geladen und bald sicher wieder.
    fn keep(&self) {}
    /// Reicht genau `length` Bytes in Stücken an `sink` weiter oder scheitert.
    fn read(&self, start: u64, length: u64, sink: &mut dyn FnMut(&[u8]) -> Result<(), Status>) -> Result<(), Status>;
}
impl Source for fat::File {
    fn keep(&self) {
        kept::keep(self);
    }
    fn version(&self) -> Option<fat::Version> {
        Some(fat::File::version(self))
    }
    fn file(&self) -> Option<&fat::File> {
        Some(self)
    }
    fn path(&self) -> Option<Vec<u16>> {
        Some(fat::File::path(self))
    }
    fn size(&self) -> u64 {
        fat::File::size(self).into()
    }
    fn read(&self, start: u64, length: u64, sink: &mut dyn FnMut(&[u8]) -> Result<(), Status>) -> Result<(), Status> {
        let done = kept::read(self, start, length, sink)?;
        // Kürzer ist sie, wenn sie jemand inzwischen abgeschnitten hat.
        if done == length || fat::File::read(self, start + done, length - done, sink)? == length - done { Ok(()) } else { Err(BAD) }
    }
}
#[cfg(feature = "selftest")]
impl Source for &[u8] {
    fn size(&self) -> u64 {
        self.len() as u64
    }
    fn read(&self, start: u64, length: u64, sink: &mut dyn FnMut(&[u8]) -> Result<(), Status>) -> Result<(), Status> {
        sink(self.get(start as usize..(start + length) as usize).ok_or(BAD)?)
    }
}
/// Liegt sie im Ordner des Systems für diese Breite? Dorthin schreibt nur das System.
pub fn is_from_system(file: &fat::File, is_32: bool) -> bool {
    let path = alloc::string::String::from_utf16_lossy(&file.path()).to_ascii_lowercase();
    path.strip_prefix(if is_32 { r"\windows\syswow64\" } else { r"\windows\system32\" }).is_some_and(|rest| !rest.contains('\\'))
}
/// Könnte ein Programm im Container oder auf niedriger Stufe sie dort abgelegt haben? In den eigenen Ordnern zählt der Ort, denn
/// dort darf es auch die Rechte ändern. Im Zweifel ja.
pub fn is_low(file: &fat::File) -> bool {
    let path = alloc::string::String::from_utf16_lossy(&file.local_path()).to_lowercase();
    let home = path.strip_prefix(r"\benutzer\").and_then(|rest| rest.split_once('\\')).map_or("", |(_, rest)| rest);
    home.starts_with(r"appdata\local\packages\") || home.starts_with(r"appdata\locallow\") || file.rights().map_or(true, |rights| rights.is_low())
}
/// Der Anfang mit allen Köpfen
pub fn head(file: &dyn Source) -> Result<Vec<u8>, Status> {
    let length = file.size().min(MAX_HEADERS);
    let mut head = Vec::new();
    head.try_reserve_exact(length as usize).map_err(|_| Status::NO_MEMORY)?;
    file.read(0, length, &mut |bytes| {
        head.extend_from_slice(bytes);
        Ok(())
    })?;
    Ok(head)
}

fn bytes<const N: usize>(file: &[u8], offset: usize) -> Result<[u8; N], Status> {
    let end = offset.checked_add(N).ok_or(BAD)?;
    Ok(file.get(offset..end).ok_or(BAD)?.try_into().unwrap())
}
fn u16_at(file: &[u8], offset: usize) -> Result<u16, Status> {
    bytes(file, offset).map(u16::from_le_bytes)
}
fn u32_at(file: &[u8], offset: usize) -> Result<u32, Status> {
    bytes(file, offset).map(u32::from_le_bytes)
}
fn u64_at(file: &[u8], offset: usize) -> Result<u64, Status> {
    bytes(file, offset).map(u64::from_le_bytes)
}

/// Der Kopf von .NET (`IMAGE_COR20_HEADER`), so weit es auf ihn ankommt
struct DotNet {
    /// Nur Zwischencode. Übersetzt wird er erst beim Laufen, die Datei passt damit zu jedem Prozessor.
    is_pure: bool,
    /// Läuft in einem 64-Bit-Prozess, auch wenn der Kopf der Datei einer mit 32 Bit ist („AnyCPU“).
    fits_64: bool,
}
impl DotNet {
    const SIZE: u32 = 72;
    /// Liest ihn aus der Datei. `sections`: Stelle der Abschnitte in `head`, `at`: wo er im Speicher liegen soll
    fn read(source: &dyn Source, head: &[u8], sections: usize, count: usize, at: u32, library: bool) -> Result<Self, Status> {
        const PURE: u32 = 1;
        const ONLY_32: u32 = 2;
        for section in (0..count.min(MAX_SECTIONS)).map(|i| sections + 40 * i) {
            let [start, stored, raw] = [12, 16, 20].map(|offset| u32_at(head, section + offset));
            let Some(inside) = at.checked_sub(start?).filter(|_| stored.is_ok()) else { continue };
            if inside.checked_add(Self::SIZE).is_none_or(|end| stored.is_ok_and(|stored| end > stored)) {
                continue;
            }
            let (from, mut bytes) = (u64::from(raw?) + u64::from(inside), Vec::with_capacity(Self::SIZE as usize));
            if from + u64::from(Self::SIZE) > source.size() {
                return Err(BAD);
            }
            source.read(from, Self::SIZE.into(), &mut |part| {
                bytes.extend_from_slice(part);
                Ok(())
            })?;
            let (version, flags) = ((u16_at(&bytes, 4)?, u16_at(&bytes, 6)?), u32_at(&bytes, 16)?);
            let is_pure = flags & PURE != 0;
            // Aus der Zeit vor .NET 2.0 stammt, wer eine kleinere Fassung nennt. So ein Programm startet Windows nur mit 32 Bit, eine
            // Bibliothek lädt es trotzdem überall. Wine Mono hat noch solche.
            return Ok(Self { is_pure, fits_64: is_pure && flags & ONLY_32 == 0 && (library || version >= (2, 5)) });
        }
        Err(BAD)
    }
}
/// Schreibt einen Kopf mit 32 Bit in einen mit 64 um. So findet das Programm ihn auch unter Windows vor, nur der Prozessor bleibt stehen.
fn widened(head: &[u8], optional: usize, optional_size: usize, count: usize) -> Result<Vec<u8>, Status> {
    const NARROW: usize = 96;
    // Vier Werte von 4 auf 8 Bytes, die Wunschadresse nimmt den Platz von `BaseOfData` dazu.
    const MORE: usize = 16;
    let end = optional + optional_size + 40 * count;
    if optional_size < NARROW || end + MORE > head.len() {
        return Err(BAD);
    }
    let mut new = Vec::with_capacity(head.len());
    new.extend_from_slice(&head[..optional + 24]);
    new.extend(u64::from(u32_at(head, optional + 28)?).to_le_bytes());
    new.extend_from_slice(&head[optional + 32..optional + 72]);
    for at in (72..88).step_by(4) {
        new.extend(u64::from(u32_at(head, optional + at)?).to_le_bytes());
    }
    new.extend_from_slice(&head[optional + 88..end]);
    // Dahinter gehört dem Kopf nichts mehr.
    new.resize(head.len(), 0);
    new[optional..optional + 2].copy_from_slice(&0x20bu16.to_le_bytes());
    new[optional - 4..optional - 2].copy_from_slice(&((optional_size + MORE) as u16).to_le_bytes());
    Ok(new)
}

/// Wie viel Platz eine Programmdatei im Speicher braucht und welches Stück wohin gehört, zum Ansehen
pub fn pieces(source: &dyn Source) -> Result<(u64, Vec<Piece>), Status> {
    let file = &head(source)?;
    let header = u32_at(file, 0x3c)? as usize;
    if bytes(file, 0)? != *b"MZ" || bytes(file, header)? != *b"PE\0\0" {
        return Err(BAD);
    }
    let (count, optional) = (usize::from(u16_at(file, header + 6)?), header + 24);
    let (sections, size) = (optional + usize::from(u16_at(file, header + 20)?), u64::from(u32_at(file, optional + 56)?));
    if size == 0 || size > MAX_SIZE || count > MAX_SECTIONS {
        return Err(BAD);
    }
    let number = |at| u32_at(file, at).map(u64::from);
    let mut pieces = alloc::vec![Piece { to: 0, from: 0, length: number(optional + 60)? }];
    for at in (0..count).map(|i| sections + 40 * i) {
        let (wanted, stored) = (number(at + 8)?, number(at + 16)?);
        pieces.push(Piece { to: number(at + 12)?, from: number(at + 20)?, length: if wanted == 0 { stored } else { stored.min(wanted) } });
    }
    pieces.retain(|piece| piece.length != 0);
    let fits = |piece: &Piece| piece.to + piece.length <= size && piece.from + piece.length <= source.size();
    if pieces.iter().all(fits) { Ok((size, pieces)) } else { Err(BAD) }
}

/// Gehört das Programm an eine Eingabezeile? Der Rest der Datei ist hier noch ungeprüft.
pub fn is_console(file: &dyn Source) -> Result<bool, Status> {
    let file = &head(file)?;
    let at = (u32_at(file, 0x3c)? as usize).checked_add(24 + 68).ok_or(BAD)?;
    Ok(matches!(u16_at(file, at)?, NATIVE | CONSOLE))
}

/// Was geladen wird
#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    /// `fixed`: auch eines, das nur an seiner Wunschadresse läuft. `base`: Ist dort Platz, soll es dort liegen.
    /// `clear`: Anfang und Größe eines Platzes, der frei bleiben soll.
    Program { fixed: bool, base: Option<u64>, clear: Option<(u64, u64)> },
    /// Die `ntdll`, die selbst keine andere Bibliothek braucht. `entry`: Ist dort Platz, soll ihr Einstieg dort liegen.
    First { entry: Option<u64> },
    /// Jede andere. Um Importe und Speicher je Thread kümmert sich dann die `ntdll`. `base` as for a program
    Library { base: Option<u64> },
}
/// Lädt ein Programm in einen noch leeren Adressraum oder danach die Bibliotheken dazu.
pub fn load(source: &dyn Source, space: &mut Space, kind: Kind) -> Result<Image, Status> {
    put(source, space, kind, None)
}
/// Lädt eine Bibliothek. Ist sie mindestens `least` Bytes groß, kommt das meiste davon erst bei Bedarf.
pub fn load_section(section: &Arc<Section>, space: &mut Space, least: u64) -> Result<Image, Status> {
    let file = section.image().ok_or(BAD)?;
    let version = file.version();
    let kind = Kind::Library { base: space.place_of(&version) };
    let image = load_library(section, file, space, least, kind)?;
    space.set_place(version, image.base);
    Ok(image)
}
fn load_library(section: &Arc<Section>, file: &fat::File, space: &mut Space, least: u64, kind: Kind) -> Result<Image, Status> {
    if fat::File::size(file) as u64 >= least && !file.has_writers() {
        let lazy = Lazy { section: section.clone(), version: file.version(), parts: Vec::new(), blocks: Vec::new(), edges: Vec::new(), slide: 0, is_32: false };
        // Geht es so nicht, dann wie jede andere. Ist sie wirklich kaputt, scheitert auch das.
        match put(file, space, kind, Some(Box::new(lazy))) {
            Err(BAD | Status::ACCESS_VIOLATION) => {}
            result => return result,
        }
    }
    put(file, space, kind, None)
}
fn put(source: &dyn Source, space: &mut Space, kind: Kind, mut lazy: Option<Box<Lazy>>) -> Result<Image, Status> {
    let mut start = None;
    let result = place(source, space, kind, &mut start, lazy.as_deref_mut());
    match (&result, start) {
        (Ok(image), _) => space.set_image(image.base, lazy),
        (Err(_), Some(start)) => _ = space.release(start),
        _ => {}
    }
    result
}
/// `started`: Dieser Platz ist schon vergeben und bei einem Fehler wieder freizugeben. In `lazy` kommt, was erst später geladen wird.
fn place(source: &dyn Source, space: &mut Space, kind: Kind, started: &mut Option<u64>, mut lazy: Option<&mut Lazy>) -> Result<Image, Status> {
    let library = !matches!(kind, Kind::Program { .. });
    if library {
        source.keep();
    }
    let file = &head(source)?;
    let header = u32_at(file, 0x3c)? as usize;
    if bytes(file, 0)? != *b"MZ" || bytes(file, header)? != *b"PE\0\0" {
        return Err(BAD);
    }
    let count = usize::from(u16_at(file, header + 6)?);
    let optional = header + 24;
    let optional_size = usize::from(u16_at(file, header + 20)?);
    let traits = u16_at(file, header + 22)?;
    // So steht es in der Datei. Was nur Zwischencode ist, kann trotzdem als Programm mit 64 Bit laufen.
    let narrow = match (u16_at(file, header + 4)?, u16_at(file, optional)?) {
        (0x8664, 0x20b) => false,
        (0x014c, 0x10b) => true,
        _ => return Err(BAD),
    };
    let table = if narrow { 96 } else { 112 };
    let directories = u32_at(file, optional + table - 4)? as usize;
    let directory = |index: usize| {
        if index >= directories || table + 8 * index + 8 > optional_size {
            return Ok((0, 0));
        }
        let at = optional + table + 8 * index;
        Ok((u32_at(file, at)?, u32_at(file, at + 4)?))
    };
    let dot_net = match directory(DOT_NET)? {
        (_, 0) => None,
        // Dafür braucht es die `ntdll`, und die ist selbst keines.
        _ if matches!(kind, Kind::First { .. }) || !library && u16_at(file, optional + 68)? == NATIVE => return Err(Status::NOT_SUPPORTED),
        (at, _) => Some(DotNet::read(source, file, optional + optional_size, count, at, library)?),
    };
    let is_pure = dot_net.as_ref().is_some_and(|it| it.is_pure);
    let is_widened = narrow && dot_net.is_some_and(|it| it.fits_64) && !(library && space.is_32());
    let is_32 = narrow && !is_widened;
    // Auch ein Programm lässt sich wie eine Bibliothek laden, etwa um nachzusehen, wo darin etwas liegt. Verbunden und gestartet wird es dann nicht.
    let is_plain = matches!(kind, Kind::Library { .. });
    let is_wrong = !is_plain && (traits & 0x2000 != 0) != library;
    // Beide Arten in einem Prozess gibt es nicht.
    if library && is_32 != space.is_32() || traits & 0x2 == 0 || is_wrong || count > MAX_SECTIONS {
        return Err(BAD);
    }
    let entry = u64::from(u32_at(file, optional + 16)?);
    // Die Köpfe unterscheiden sich nur darin, wie breit und damit wo diese Werte stehen.
    let wide = |file: &[u8], at| if narrow { u32_at(file, at).map(u64::from) } else { u64_at(file, at) };
    let place = optional + if narrow { 28 } else { 24 };
    let preferred = wide(file, place)?;
    let size = u64::from(u32_at(file, optional + 56)?).next_multiple_of(PAGE);
    let headers = u32_at(file, optional + 60)? as usize;
    // Zwischen den Abschnitten darf Platz bleiben, bei .NET ist es meist eine ganze Seite.
    let step = u32_at(file, optional + 32)?;
    if !step.is_power_of_two() || u64::from(step) < PAGE || size == 0 || size > MAX_SIZE
        || headers as u64 > size || headers > file.len() {
        return Err(BAD);
    }
    let needs_library = !library && u16_at(file, optional + 68)? != NATIVE;
    if !is_plain && !needs_library && (directory(IMPORTS)?.1 != 0 || directory(DELAY_IMPORTS)?.1 != 0) {
        return Err(Status::DLL_NOT_FOUND);
    }
    if !is_plain && !needs_library && directory(THREAD_LOCAL)?.1 != 0 {
        return Err(Status::NOT_SUPPORTED);
    }

    if is_32 && !library {
        space.restrict(traits & 0x20 != 0);
    }

    if is_pure && lazy.is_some() {
        return Err(BAD); // Diese paar kommen immer ganz.
    }

    // Kopf nur lesbar, dann die Abschnitte lückenlos aufsteigend und ohne Überschneidung.
    let (table, mut length) = directory(RELOCATIONS)?;
    if is_widened {
        length = 0; // Darin steht nur der Sprung, mit dem 32-Bit-Programme anfangen.
    }
    // Zwischencode nennt keine Adressen und läuft deshalb überall.
    let moves = length != 0 || is_pure;
    let wanted = match kind {
        Kind::First { entry: Some(at) } => at.checked_sub(entry),
        Kind::Program { base, .. } | Kind::Library { base } => base,
        _ => None,
    };
    let wanted = wanted.filter(|&at| moves && space.reserve_at(at, size).is_ok());
    let base = if let Some(base) = wanted {
        base
    } else if moves {
        let clear = match kind {
            Kind::Program { clear, .. } => clear.filter(|&(at, size)| space.reserve_at(at, size).is_ok()),
            _ => None,
        };
        let base = space.reserve_random(size);
        if let Some((at, _)) = clear {
            space.release(at)?;
        }
        base?
    } else if matches!(kind, Kind::Program { fixed: false, .. }) {
        return Err(Status::CONFLICTING_ADDRESSES);
    } else {
        // Ohne diese Tabelle läuft das Programm nur an seiner Wunschadresse. Es verzichtet
        // damit selbst auf zufällige Adressen, für alle anderen Programme gelten sie weiter.
        space.reserve_at(preferred, size).map_err(|_| Status::CONFLICTING_ADDRESSES)?;
        preferred
    };
    *started = Some(base);
    let mut end = (headers as u64).next_multiple_of(PAGE);
    if end == 0 {
        return Err(BAD);
    }
    space.commit(base, base + end, Rights::Read)?;
    if is_widened {
        space.write(base, &widened(&file[..headers], optional, optional_size, count)?)?;
    } else {
        space.write(base, &file[..headers])?;
    }
    // Eine Bibliothek kann auch nur Bilder und Texte enthalten, und reiner Zwischencode fängt in der Laufzeit an, nicht in der Datei.
    let mut entry_is_code = is_plain && entry == 0 || is_pure;
    for i in 0..count {
        let section = optional + optional_size + 40 * i;
        let virtual_size = u64::from(u32_at(file, section + 8)?);
        let start = u64::from(u32_at(file, section + 12)?);
        let raw_size = u64::from(u32_at(file, section + 16)?);
        let raw = u64::from(u32_at(file, section + 20)?);
        let flags = u32_at(file, section + 36)?;
        let length = if virtual_size == 0 { raw_size } else { virtual_size };
        if length == 0 {
            continue;
        }
        let stop = (start + length).next_multiple_of(PAGE);
        if start < end || start % PAGE != 0 || stop > size {
            return Err(BAD);
        }
        let rights = match (flags & 0x2000_0000 != 0, flags & 0x8000_0000 != 0) {
            (true, _) if is_pure => Rights::Read, // wie bei Windows, ausgeführt wird daraus nichts
            (true, true) => Rights::Both, // gepackte Programme
            (true, false) => Rights::Execute,
            (false, true) => Rights::Write,
            (false, false) => Rights::Read,
        };
        let used = raw_size.min(length);
        if raw + used > source.size() {
            return Err(BAD);
        }
        entry_is_code |= matches!(rights, Rights::Execute | Rights::Both) && (start..start + length).contains(&entry);
        end = stop;
        // Die festen Adressen selbst stehen immer im Speicher.
        if let Some(lazy) = lazy.as_mut().filter(|_| matches!(rights, Rights::Read | Rights::Execute) && !(start..stop).contains(&u64::from(table))) {
            lazy.parts.push(Part { start, end: stop, rights, raw, used });
            continue;
        }
        space.commit(base + start, base + stop, rights)?;
        let mut at = base + start;
        source.read(raw, used, &mut |bytes| {
            space.write(at, bytes)?;
            at += bytes.len() as u64;
            Ok(())
        })?;
    }
    if !entry_is_code {
        return Err(BAD);
    }

    if length != 0 {
        relocate(space, base, size, table.into(), length.into(), base.wrapping_sub(preferred),
            source.size(), is_32, lazy)?;
    }
    // Damit das Programm seine tatsächliche Adresse auch im Kopf findet.
    let place = if is_widened { optional + 24 } else { place };
    space.write(base + place as u64, &base.to_le_bytes()[..if is_32 { 4 } else { 8 }])?;
    let (stack, stack_commit) = (wide(file, optional + 72)?, wide(file, optional + if is_32 { 76 } else { 80 })?);
    Ok(Image { base, size, entry: base + entry, stack, stack_commit, needs_library, is_32 })
}

/// Eintrag einer Liste fester Adressen: Stelle in der Seite und wie breit sie ist, 0 bei Füllwerten
pub fn fixed_place(value: u16, is_32: bool) -> Result<(u64, u64), Status> {
    match value >> 12 {
        0 => Ok((0, 0)),
        3 if is_32 => Ok((u64::from(value & 0xfff), 4)),
        10 if !is_32 => Ok((u64::from(value & 0xfff), 8)),
        _ => Err(BAD),
    }
}
/// # Safety
/// `place` zeigt auf 4 oder 8 Bytes, die gerade niemand sonst benutzt.
pub unsafe fn shift(place: *mut u8, slide: u64, is_32: bool) {
    if is_32 {
        let place = place.cast::<u32>();
        place.write_unaligned(place.read_unaligned().wrapping_add(slide as u32));
    } else {
        let place = place.cast::<u64>();
        place.write_unaligned(place.read_unaligned().wrapping_add(slide));
    }
}

/// Passt alle festen Adressen im Programm an seinen tatsächlichen Platz an.
fn relocate(space: &mut Space, base: u64, size: u64, table: u64, length: u64, slide: u64,
    file_size: u64, is_32: bool, mut lazy: Option<&mut Lazy>) -> Result<(), Status> {
    // Die Tabelle steht in der Datei, kann also nicht länger sein als sie. Ohne diese
    // Grenze könnte eine kleine Datei den Kernel lange beschäftigen.
    if table + length > size || length > file_size {
        return Err(BAD);
    }
    // Die Seite, in der zuletzt etwas geändert wurde. Bei großen Bibliotheken sind es Hunderttausende Stellen.
    let mut last = (u64::MAX, 0);
    let mut list = Vec::new();
    let mut at = table;
    if let Some(lazy) = &mut lazy {
        (lazy.slide, lazy.is_32) = (slide, is_32);
    }
    while at + 8 <= table + length {
        let mut block = [0; 8];
        space.read(base + at, &mut block)?;
        let (page, bytes) = (u64::from(u32_at(&block, 0)?), u64::from(u32_at(&block, 4)?));
        // Ein Block beschreibt genau eine Seite. Ohne Obergrenze könnte eine winzige Datei
        // den Kernel sehr lange beschäftigen.
        if !(8..=8 + 2 * 4096).contains(&bytes) || at + bytes > table + length {
            return Err(BAD);
        }
        list.resize(bytes as usize - 8, 0);
        space.read(base + at + 8, &mut list)?;
        // Was erst später kommt, bekommt seine Adressen dann auch erst. Die Listen werden trotzdem schon jetzt geprüft.
        let later = lazy.as_mut().filter(|lazy| lazy.part(page).is_some());
        let is_later = later.is_some();
        if let Some(lazy) = later {
            if page % PAGE != 0 || lazy.blocks.len() == MAX_BLOCKS {
                return Err(BAD);
            }
            lazy.blocks.push(Block { page: page as u32, at: (at + 8) as u32, bytes: list.len() as u32 });
        }
        for value in list.chunks_exact(2) {
            let (offset, width) = fixed_place(u16::from_le_bytes([value[0], value[1]]), is_32)?;
            let target = page + offset;
            if target + width > size {
                return Err(BAD);
            }
            if let Some(lazy) = lazy.as_mut().filter(|_| is_later && offset + width > PAGE) {
                // Reicht sie aus dem Teil hinaus oder sind es zu viele, lädt `load_section` sie ganz.
                if lazy.part(target).is_none_or(|part| target + width > part.end) || lazy.edges.len() == MAX_EDGES {
                    return Err(BAD);
                }
                lazy.edges.push(target as u32);
            }
            if is_later || width == 0 {
                continue;
            }
            let (address, offset) = (base + target, target % PAGE);
            let mut bytes = [0; 8];
            if offset + width > PAGE {
                // Reicht in die nächste Seite.
                let bytes = &mut bytes[..width as usize];
                space.read(address, bytes)?;
                let old = bytes.iter().rev().fold(0u64, |value, &byte| value << 8 | u64::from(byte));
                bytes.copy_from_slice(&old.wrapping_add(slide).to_le_bytes()[..width as usize]);
                space.write(address, bytes)?;
                continue;
            }
            if last.0 != address - offset {
                last = (address - offset, space.page(address - offset)?);
            }
            unsafe { shift(pointer(last.1).add(offset as usize), slide, is_32) };
        }
        at += bytes;
    }
    if let Some(lazy) = lazy {
        lazy.blocks.sort_by_key(|block| block.page);
        lazy.edges.sort_unstable();
    }
    Ok(())
}
