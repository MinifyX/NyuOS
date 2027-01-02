// SPDX-License-Identifier: GPL-2.0-or-later
//! Dateien und ganze Ordner kopieren, verschieben, umbenennen und löschen (SHFileOperation)
use crate::info::name;
use alloc::{string::String, vec::Vec};
use base::text::{from_utf16, slice};
use client::{kernel32::*, last_error};
use papierkorb::{delete, ended, join, search, Path, ALREADY_THERE};

const MOVE: u32 = 1;
const COPY: u32 = 2;
const DELETE: u32 = 3;
const RENAME: u32 = 4;

const MANY_TARGETS: u16 = 1;
const RENAME_ON_COLLISION: u16 = 8;
const NO_QUESTIONS: u16 = 0x10;
/// Das Programm möchte es zurücknehmen können, also in den Papierkorb
const UNDO: u16 = 0x40;
const NO_ERRORS: u16 = 0x400;
/// Fragen, bevor etwas statt in den Papierkorb für immer verschwindet
const WARN: u16 = 0x4000;

/// Fehler, die nur diese Funktion kennt
const SAME_FILE: u32 = 0x71;
const INTO_ITSELF: u32 = 0x7d;
/// Der Benutzer will nicht mehr. Kein Fehler, steht aber im Auftrag.
const STOPPED: u32 = 1223;

/// SHFILEOPSTRUCTW, mit 32 Bit ohne Lücken
#[cfg_attr(target_pointer_width = "64", repr(C))]
#[cfg_attr(target_pointer_width = "32", repr(C, packed))]
pub struct Order {
    owner: nt::Word,
    work: u32,
    from: *const u16,
    to: *const u16,
    flags: u16,
    aborted: i32,
    names: nt::Word,
    title: *const u16,
}

/// Liste von Pfaden, am Ende eine leere Zeichenkette
unsafe fn list(mut text: *const u16) -> Vec<Path> {
    let mut all = Vec::new();
    while !text.is_null() && text.read() != 0 {
        let one = slice(text);
        text = text.add(one.len() + 1);
        all.push(one.strip_suffix(&[92]).filter(|short| short.len() > 2).unwrap_or(one).to_vec());
    }
    all
}
unsafe fn attributes(path: &[u16]) -> Option<u32> {
    let found = GetFileAttributesW(ended(path).as_ptr());
    (found != u32::MAX).then_some(found)
}
unsafe fn is_folder(path: &[u16]) -> bool {
    attributes(path).is_some_and(|found| found & 0x10 != 0)
}
fn check(done: i32) -> Result<(), u32> {
    if done != 0 { Ok(()) } else { Err(last_error().max(1)) }
}
fn text(path: &[u16]) -> String {
    from_utf16(path).collect()
}

struct Job {
    owner: u64,
    flags: u16,
}
impl Job {
    unsafe fn ask(&self, question: &str, title: &str) -> bool {
        // MB_YESNO mit Warnzeichen, „Nein“ ist vorgewählt.
        gui::MessageBoxW(self.owner, gui::wide(question).as_ptr(), gui::wide(title).as_ptr(), 0x134) == 6
    }
    /// Darf hierhin geschrieben werden? Liefert den endgültigen Namen.
    unsafe fn free(&mut self, target: Path) -> Result<Path, u32> {
        if attributes(&target).is_none() {
            return Ok(target);
        }
        if self.flags & RENAME_ON_COLLISION != 0 {
            let start = target.len() - name(&target).len();
            let dot = target[start..].iter().rposition(|&unit| unit == 46).filter(|&at| at > 0).map_or(target.len(), |at| start + at);
            for number in 2..10_000 {
                let mut other = target[..dot].to_vec();
                other.extend(alloc::format!(" ({number})").encode_utf16());
                other.extend(&target[dot..]);
                if attributes(&other).is_none() {
                    return Ok(other);
                }
            }
            return Err(80);
        }
        if self.flags & NO_QUESTIONS == 0 {
            let question = alloc::format!("„{}“ gibt es schon. Ersetzen?", text(name(&target)));
            if !self.ask(&question, "Datei ersetzen") {
                return Err(STOPPED);
            }
        }
        Ok(target)
    }
    unsafe fn copy(&mut self, from: &[u16], to: Path) -> Result<(), u32> {
        if !is_folder(from) {
            let to = self.free(to)?;
            if same(from, &to) {
                return Err(SAME_FILE);
            }
            return check(CopyFileW(ended(from).as_ptr(), ended(&to).as_ptr(), 0));
        }
        if inside(from, &to) {
            return Err(INTO_ITSELF);
        }
        if !is_folder(&to) {
            check(CreateDirectoryW(ended(&to).as_ptr(), 0))?;
        }
        for one in search(&join(from, &[42])) {
            self.copy(&join(from, one.name()), join(&to, one.name()))?;
        }
        Ok(())
    }
    unsafe fn relocate(&mut self, from: &[u16], to: Path) -> Result<(), u32> {
        if same(from, &to) {
            // Nur andere Groß- und Kleinschreibung
            return if from == to { Err(SAME_FILE) } else { check(MoveFileExW(ended(from).as_ptr(), ended(&to).as_ptr(), 0)) };
        }
        if inside(from, &to) {
            return Err(INTO_ITSELF);
        }
        if is_folder(from) && is_folder(&to) {
            // Zwei Ordner wachsen zusammen. Gelöscht wird erst, wenn alles drüben ist.
            self.copy(from, to)?;
            return delete(from);
        }
        let to = self.free(to)?;
        // Ersetzen, notfalls auf einen anderen Datenträger kopieren
        check(MoveFileExW(ended(from).as_ptr(), ended(&to).as_ptr(), 3))
    }
    unsafe fn run(&mut self, order: &Order) -> Result<(), u32> {
        let (mut from, to) = (Vec::new(), list(order.to));
        for path in list(order.from) {
            if name(&path).iter().any(|&unit| unit == 42 || unit == 63) {
                let folder = path[..path.len() - name(&path).len()].to_vec();
                from.extend(search(&path).iter().map(|one| join(&folder, one.name())));
            } else if attributes(&path).is_none() {
                return Err(2);
            } else {
                from.push(path);
            }
        }
        if order.work == DELETE {
            return self.delete_all(&from);
        }
        let Some(first) = to.first() else { return Err(87) };
        let many = self.flags & MANY_TARGETS != 0;
        if many && to.len() != from.len() || order.work == RENAME && from.len() != 1 {
            return Err(87);
        }
        // Mehrere Quellen brauchen einen Ordner als Ziel, notfalls einen neuen.
        let folder = !many && order.work != RENAME && (from.len() > 1 || is_folder(first));
        if folder && !is_folder(first) {
            check(CreateDirectoryW(ended(first).as_ptr(), 0))?;
        }
        for (at, path) in from.iter().enumerate() {
            let target = if many { to[at].clone() } else if folder { join(first, name(path)) } else { first.clone() };
            match order.work {
                COPY => self.copy(path, target)?,
                _ => self.relocate(path, target)?,
            }
        }
        Ok(())
    }
    unsafe fn delete_all(&mut self, from: &[Path]) -> Result<(), u32> {
        // Ohne Papierkorb, oder was schon darin liegt, geht nur für immer.
        let mut rest = Vec::new();
        for path in from {
            let thrown = if self.flags & UNDO != 0 { papierkorb::throw(&full(path)) } else { Err(ALREADY_THERE) };
            match thrown {
                Ok(_) => {}
                Err(ALREADY_THERE) => rest.push(path),
                Err(error) => return Err(error),
            }
        }
        let quiet = self.flags & NO_QUESTIONS != 0 && (self.flags & UNDO == 0 || self.flags & WARN == 0);
        // Wer den Papierkorb erwartet und nichts hören will, muss erfahren, dass es so nicht geht.
        if self.flags & UNDO != 0 && quiet && !rest.is_empty() {
            return Err(ALREADY_THERE);
        }
        if !quiet && !rest.is_empty() {
            let what = if let [one] = rest[..] { alloc::format!("„{}“", text(name(one))) } else { alloc::format!("{} Einträge", rest.len()) };
            if !self.ask(&alloc::format!("{what} endgültig löschen?"), "Löschen") {
                return Err(STOPPED);
            }
        }
        rest.into_iter().try_for_each(|path| delete(path))
    }
}
/// Der volle Pfad, von dem aus es auch wieder zurückfindet
unsafe fn full(path: &[u16]) -> Path {
    let mut buffer = alloc::vec![0u16; 32_768];
    let count = GetFullPathNameW(ended(path).as_ptr(), 32_768, buffer.as_mut_ptr(), core::ptr::null_mut()) as usize;
    if count == 0 || count >= buffer.len() { path.to_vec() } else { buffer[..count].to_vec() }
}
/// SHQUERYRBINFO: eigene Größe, belegter Platz, Zahl der Einträge. Mit 32 Bit ohne Lücken
#[cfg_attr(target_pointer_width = "64", repr(C))]
#[cfg_attr(target_pointer_width = "32", repr(C, packed))]
pub struct BinInfo {
    size: u32,
    bytes: i64,
    count: i64,
}
#[bridge::export]
pub unsafe extern "system" fn SHQueryRecycleBinW(_root: *const u16, info: *mut BinInfo) -> u32 {
    if info.is_null() || (*info).size < size_of::<BinInfo>() as u32 {
        return 0x8007_0057; // E_INVALIDARG
    }
    let all = papierkorb::items();
    (*info).bytes = all.iter().map(|item| item.size as i64).sum();
    (*info).count = all.len() as i64;
    0
}
#[bridge::export]
pub unsafe extern "system" fn SHEmptyRecycleBinW(owner: u64, _root: *const u16, flags: u32) -> u32 {
    let count = papierkorb::items().len();
    if count == 0 {
        return papierkorb::empty().map_or_else(|error| 0x8007_0000 | error, |()| 0x8000_ffff); // E_UNEXPECTED: Er war schon leer.
    }
    let what = if count == 1 { String::from("Den Eintrag") } else { alloc::format!("Alle {count} Einträge") };
    // SHERB_NOCONFIRMATION
    if flags & 1 == 0 && !(Job { owner, flags: 0 }).ask(&alloc::format!("{what} im Papierkorb endgültig löschen?"), "Papierkorb leeren") {
        return 0x8007_0000 | STOPPED;
    }
    match papierkorb::empty() {
        Ok(()) => {
            // SHERB_NOSOUND
            if flags & 4 == 0 {
                client::ntdll::NyuControlSound(0, nt::sound::SOUND_PLAY, nt::sounds::number("EmptyRecycleBin") as nt::Full);
            }
            0
        }
        Err(error) => 0x8007_0000 | error,
    }
}
fn folded(path: &[u16]) -> Vec<char> {
    from_utf16(path).flat_map(char::to_lowercase).collect()
}
fn same(a: &[u16], b: &[u16]) -> bool {
    folded(a) == folded(b)
}
/// Liegt `path` in `folder` oder ist es selbst?
fn inside(folder: &[u16], path: &[u16]) -> bool {
    folded(path).strip_prefix(folded(folder).as_slice()).is_some_and(|rest| matches!(rest, [] | ['\\', ..]))
}
#[bridge::export]
pub unsafe extern "system" fn SHFileOperationW(order: *mut Order) -> i32 {
    let order = &mut *order;
    order.aborted = 0;
    if !(MOVE..=RENAME).contains(&{ order.work }) {
        return 87;
    }
    let mut job = Job { owner: client::sign(order.owner), flags: order.flags };
    match job.run(order) {
        Ok(()) => 0,
        Err(STOPPED) => {
            order.aborted = 1;
            0
        }
        Err(error) => {
            if order.flags & NO_ERRORS == 0 {
                let message = match error {
                    2 | 3 => "Die Datei oder den Ordner gibt es nicht.",
                    5 => "Dafür fehlen die Rechte, oder die Datei ist schreibgeschützt.",
                    32 => "Die Datei ist noch geöffnet.",
                    112 => "Auf dem Datenträger ist kein Platz mehr.",
                    SAME_FILE => "Quelle und Ziel sind dieselbe Datei.",
                    INTO_ITSELF => "Der Zielordner liegt im Quellordner.",
                    _ => "Das hat nicht geklappt.",
                };
                gui::MessageBoxW(client::sign(order.owner), gui::wide(message).as_ptr(), gui::wide("Dateien").as_ptr(), 0x10);
            }
            error as i32
        }
    }
}
/// Niemand hört auf solche Meldungen, bis es einen Explorer gibt.
#[bridge::export]
pub extern "system" fn SHChangeNotify(_event: i32, _flags: u32, _first: u64, _second: u64) {}
#[bridge::export]
pub extern "system" fn SHChangeNotifyRegister(_: nt::Values<6>) -> u32 {
    client::set_last_error(50);
    0
}
#[bridge::export]
pub extern "system" fn SHChangeNotifyDeregister(_number: u32) -> i32 {
    0
}
#[bridge::export]
pub extern "system" fn SHChangeNotification_Lock(_: nt::Values<4>) -> u64 {
    0
}
#[bridge::export]
pub extern "system" fn SHChangeNotification_Unlock(_lock: u64) -> i32 {
    1
}
/// Woher ein Objekt der Oberfläche kommt. Unsere geben ihren Platz nur als Pfad her.
#[bridge::export]
pub unsafe extern "system" fn SHGetIDListFromObject(_object: *mut u8, list: *mut nt::Word) -> u32 {
    if !list.is_null() {
        list.write(0);
    }
    com::NO_INTERFACE
}
/// Die Leiste gehört dem Kernel, eigene Leisten meldet hier niemand an.
#[bridge::export]
pub extern "system" fn SHAppBarMessage(_message: u32, _data: u64) -> usize {
    client::set_last_error(50);
    0
}
#[bridge::export]
pub unsafe extern "system" fn SHGetMalloc(result: *mut u64) -> u32 {
    #[bridge::import]
    #[link(name = "ole32", kind = "raw-dylib")]
    extern "system" {
        fn CoGetMalloc(context: u32, result: *mut u64) -> u32;
    }
    CoGetMalloc(1, result)
}

/// Namen in einer Liste gezogener oder kopierter Dateien
#[bridge::export]
pub unsafe extern "system" fn DragQueryFileW(drop: u64, index: u32, target: *mut u16, size: u32) -> u32 {
    let files = dropped(drop);
    if index == u32::MAX {
        return files.len() as u32;
    }
    let Some(name) = files.get(index as usize) else { return 0 };
    if target.is_null() || size == 0 {
        return name.len() as u32;
    }
    let count = name.len().min(size as usize - 1);
    core::ptr::copy_nonoverlapping(name.as_ptr(), target, count);
    target.add(count).write(0);
    count as u32
}
/// Namen aus einer Dateiliste (DROPFILES): vorn die Stelle des ersten Namens und ob sie aus UTF-16 bestehen, am Ende ein
/// leerer Name. Sie kann über die Zwischenablage von einem anderen Programm kommen, also nie über das Ende hinaus.
unsafe fn dropped(drop: u64) -> Vec<Vec<u16>> {
    if drop == 0 {
        return Vec::new();
    }
    let bytes = core::slice::from_raw_parts(drop as *const u8, client::ntdll::RtlSizeHeap(client::heap(), 0, drop as *mut u8));
    let number = |at: usize| bytes.get(at..at + 4).map_or(0, |four| u32::from_le_bytes([four[0], four[1], four[2], four[3]]));
    let Some(names) = bytes.get(number(0) as usize..).filter(|_| number(0) >= 20) else { return Vec::new() };
    let units: Vec<u16> = match number(16) {
        0 => names.iter().map(|&byte| byte.into()).collect(),
        _ => names.chunks_exact(2).map(|two| u16::from_le_bytes([two[0], two[1]])).collect(),
    };
    let found = units.split(|&unit| unit == 0).take_while(|name| !name.is_empty());
    if number(16) != 0 {
        return found.map(<[u16]>::to_vec).collect();
    }
    found.map(|name| {
        let bytes: Vec<u8> = name.iter().map(|&unit| unit as u8).collect();
        alloc::string::String::from_utf8_lossy(&bytes).encode_utf16().collect()
    }).collect()
}
#[bridge::export]
pub unsafe extern "system" fn DragQueryPoint(drop: u64, point: *mut [i32; 2]) -> i32 {
    if drop == 0 || point.is_null() {
        return 0;
    }
    point.write((drop as *const [i32; 2]).byte_add(4).read_unaligned());
    // Im Inhalt des Fensters und nicht im Rahmen
    i32::from((drop as *const i32).byte_add(12).read_unaligned() == 0)
}
#[bridge::export]
pub unsafe extern "system" fn DragFinish(drop: u64) {
    if drop != 0 {
        client::ntdll::RtlFreeHeap(client::heap(), 0, drop as *mut u8);
    }
}
/// Zeigt eine Datei in ihrem Ordner. Sind es mehrere, wählt unser Programm nur die erste aus.
/// Ohne Dateien ist `folder` selbst gemeint.
#[bridge::export]
pub unsafe extern "system" fn SHOpenFolderAndSelectItems(folder: *const u8, count: u32, items: *const nt::Word, _flags: u32) -> u32 {
    let Some(folder) = crate::places::path(folder) else { return crate::INVALID as u32 };
    let path = if count == 0 || items.is_null() {
        folder
    } else {
        let Some(item) = crate::places::path(items.read() as *const u8) else { return crate::INVALID as u32 };
        // Unsere Kennungen nennen auch bei einem Eintrag den ganzen Pfad.
        if item.get(1) == Some(&58) || item.starts_with(&[92, 92]) { item } else { ordner::names::join(&folder, &item) }
    };
    let name: Vec<u16> = path.iter().copied().chain([0]).collect();
    if client::kernel32::GetFileAttributesW(name.as_ptr()) == u32::MAX {
        return 0x8007_0002; // ERROR_FILE_NOT_FOUND
    }
    let line: Vec<u16> = "/zeigen \"".encode_utf16().chain(path).chain([34, 0]).collect();
    let started = crate::ShellExecuteW(0, core::ptr::null(), gui::wide("C:\\Programme\\Dateien.exe").as_ptr(), line.as_ptr(), core::ptr::null(), 1);
    if started > 32 { 0 } else { 0x8000_4005 }
}
#[bridge::export]
pub unsafe extern "system" fn SHCreateItemFromParsingName(name: *const u16, _context: u64, kind: *const com::Guid,
    object: *mut u64) -> u32 {
    com::parse(name, kind, object)
}
#[bridge::import]
#[link(name = "ole32", kind = "raw-dylib")]
extern "system" {
    fn ReleaseStgMedium(medium: *mut Medium);
}
/// FORMATETC und STGMEDIUM
#[repr(C)]
struct Format {
    format: u16,
    device: nt::Word,
    aspect: u32,
    index: i32,
    medium: u32,
}
#[repr(C)]
struct Medium {
    kind: u32,
    value: nt::Word,
    owner: nt::Word,
}
/// Die Dateien, die jemand herüberzieht oder kopiert hat, als Liste von Einträgen
#[bridge::export]
pub unsafe extern "system" fn SHCreateShellItemArrayFromDataObject(data: u64, kind: *const com::Guid, result: *mut u64) -> u32 {
    if result.is_null() {
        return com::NULL_POINTER;
    }
    result.write(0);
    if data == 0 || kind.is_null() {
        return com::INVALID;
    }
    let files = Format { format: 15, device: 0, aspect: 1, index: -1, medium: 1 }; // CF_HDROP in gewöhnlichem Speicher
    let mut medium = Medium { kind: 0, value: 0, owner: 0 };
    let status = com::method::<unsafe extern "system" fn(nt::Word, *const Format, *mut Medium) -> u32>(data, 3)(data as nt::Word, &files, &mut medium);
    if status != com::OK {
        return if status as i32 >= 0 { com::FAILED } else { status };
    }
    let paths = if medium.kind == 1 { dropped(client::sign(medium.value)) } else { Vec::new() };
    ReleaseStgMedium(&mut medium);
    if paths.is_empty() {
        return com::FAILED;
    }
    let list = com::items(paths);
    let status = com::query(list, kind, result);
    com::release(list);
    status
}
#[bridge::export]
pub unsafe extern "system" fn SHGetKnownFolderItem(folder: *const com::Guid, flags: u32, token: u64, kind: *const com::Guid, object: *mut u64) -> u32 {
    if object.is_null() {
        return 0x8007_0057;
    }
    object.write(0);
    if folder.is_null() || kind.is_null() {
        return 0x8007_0057;
    }
    // This one has no path.
    if *folder == crate::apps::FOLDER {
        return crate::apps::folder(kind, object);
    }
    let mut path = core::ptr::null_mut();
    let mut status = crate::SHGetKnownFolderPath(folder, flags, token, &mut path);
    if status == 0 {
        status = com::parse(path, kind, object);
        client::ntdll::RtlFreeHeap(client::heap(), 0, path.cast());
    }
    status
}
/// Legt einen Ordner an, auch die darüber. Liefert 0 oder den Fehlercode.
#[bridge::export]
pub unsafe extern "system" fn SHCreateDirectoryExW(_owner: u64, name: *const u16, security: u64) -> i32 {
    let path = slice(name);
    // `C:\Ordner`, so kurz muss es mindestens sein
    if path.len() < 3 || path[1] != 58 || path[2] != 92 {
        return 161; // ERROR_BAD_PATHNAME
    }
    if CreateDirectoryW(name, security) != 0 {
        return 0;
    }
    const PATH_NOT_FOUND: u32 = 3;
    if client::last_error() != PATH_NOT_FOUND {
        return client::last_error() as i32;
    }
    for end in (3..=path.len()).filter(|&end| end == path.len() || path[end] == 92) {
        let part: Vec<u16> = path[..end].iter().copied().chain([0]).collect();
        if CreateDirectoryW(part.as_ptr(), security) == 0 && (end == path.len() || GetFileAttributesW(part.as_ptr()) == u32::MAX) {
            return client::last_error() as i32;
        }
    }
    0
}
#[bridge::export]
pub unsafe extern "system" fn SHCreateDirectory(owner: u64, name: *const u16) -> i32 {
    SHCreateDirectoryExW(owner, name, 0)
}
