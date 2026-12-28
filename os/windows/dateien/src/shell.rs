// SPDX-License-Identifier: GPL-2.0-or-later
//! Was „Dateien“ vom übrigen System braucht: Programme starten, Zwischenablage, Ordner des Benutzers, Symbole
use crate::disk;
use alloc::{boxed::Box, string::String, vec, vec::Vec};
use client::kernel32::*;
use core::ptr::{null, null_mut};
use gui::*;
use crate::art::Kind;
use ordner::{link::Link, names::*, Path};
use papierkorb::ended;

/// Ein Symbol aus einem Programm ist da (`Icon`).
pub const ICON: u32 = 0x8004;
/// Etwas ließ sich nicht öffnen (`Refused`).
pub const REFUSED: u32 = 0x8006;
pub struct Refused {
    pub path: Path,
    pub error: u32,
    /// Ohne passendes Programm darf der Benutzer eines aussuchen.
    pub choose: bool,
}
/// Dateiliste und die übliche Angabe, ob sie ausgeschnitten ist
const FILES: u32 = 15;
const EFFECT: &str = "Preferred DropEffect";
const MOVE: u32 = 2;
const COPY: u32 = 5; // DROPEFFECT_COPY und DROPEFFECT_LINK, wie im Explorer

nt::calls!(#[link(name = "ntdll", kind = "raw-dylib")]);

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetCommandLineW() -> *const u16;
    fn GlobalAlloc(flags: u32, size: usize) -> u64;
    fn GlobalLock(block: u64) -> *mut u8;
    fn GlobalUnlock(block: u64) -> i32;
    fn GlobalFree(block: u64) -> u64;
    fn GlobalSize(block: u64) -> usize;
    fn GetExitCodeProcess(process: u64, code: *mut u32) -> i32;
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    pub fn GetClipboardSequenceNumber() -> u32;
    pub fn DestroyIcon(icon: u64) -> i32;
    fn PrivateExtractIconsW(file: *const u16, index: i32, width: i32, height: i32, icons: *mut nt::Word, numbers: *mut u32, count: u32, flags: u32) -> u32;
    /// 0 über einem eigenen Fenster, 1 über einem Programm, das Dateien nimmt, 2 sonst
    pub fn NyuOverFiles() -> u32;
    pub fn NyuTakeFiles(window: u64, handler: unsafe extern "system" fn(u64, u64, grafik::Point, u32) -> u32);
    fn NyuGiveFiles(list: *const u8, length: u32, allowed: u32) -> u32;
}
#[bridge::import]
#[link(name = "shell32", kind = "raw-dylib")]
extern "system" {
    pub fn NyuShowProperties(window: u64, paths: *const u16) -> i32;
    pub fn NyuChangeProperties(line: *const u16) -> u32;
    fn ShellExecuteExW(order: *mut [u64; 14]) -> i32;
    fn SHOpenWithDialog(window: u64, request: *const OpenAs) -> i32;
    fn SHGetFolderPathW(window: u64, number: i32, token: u64, flags: u32, path: *mut u16) -> i32;
    fn SHGetKnownFolderPath(kind: *const [u8; 16], flags: u32, token: u64, path: *mut *mut u16) -> u32;
    fn DragQueryFileW(drop: u64, index: u32, target: *mut u16, size: u32) -> u32;
    fn ExtractIconExW(file: *const u16, index: i32, large: *mut nt::Word, small: *mut nt::Word, count: u32) -> u32;
}
#[bridge::import]
#[link(name = "ole32", kind = "raw-dylib")]
extern "system" {
    fn CoTaskMemFree(block: *mut u8);
}
/// OPENASINFO
#[repr(C)]
struct OpenAs {
    file: *const u16,
    class: *const u16,
    flags: u32,
}
pub struct Icon {
    pub path: Path,
    pub icon: u64,
}
/// Ein Symbol, das geholt werden soll: für welchen Eintrag, aus welcher Datei und welches darin
pub struct Wanted {
    pub path: Path,
    file: Path,
    index: i32,
}
impl Wanted {
    /// `None`: Dafür reicht das gezeichnete.
    pub fn of(entry: &crate::folder::Entry) -> Option<Self> {
        let path = entry.path.clone();
        match &entry.link {
            Some(Link { icon: Some((file, index)), .. }) => Some(Wanted { path, file: file.clone(), index: *index }),
            Some(link) if entry.kind == Kind::Program && !link.target.starts_with(&[92, 92]) => Some(Wanted { path, file: link.target.clone(), index: 0 }),
            Some(_) => None,
            None => (entry.kind == Kind::Program).then(|| Wanted { file: path.clone(), path, index: 0 }),
        }
    }
}

/// Alles hinter dem Namen des Programms
pub fn arguments() -> String {
    let line = unsafe {
        let start = GetCommandLineW();
        String::from_utf16_lossy(core::slice::from_raw_parts(start, (0..).take_while(|&at| *start.add(at) != 0).count()))
    };
    let rest = match line.strip_prefix('"') {
        Some(rest) => rest.split_once('"').map_or("", |parts| parts.1),
        None => line.split_once(' ').map_or("", |parts| parts.1),
    };
    rest.trim().into()
}
/// Teile einer Befehlszeile, Anführungszeichen halten zusammen. In Pfaden kommen sie nicht vor.
pub fn split(line: &str) -> Vec<String> {
    let (mut all, mut part, mut inside) = (Vec::new(), String::new(), false);
    for c in line.chars() {
        match c {
            '"' => inside = !inside,
            ' ' if !inside => all.extend(Some(core::mem::take(&mut part)).filter(|part| !part.is_empty())),
            c => part.push(c),
        }
    }
    all.extend(Some(part).filter(|part| !part.is_empty()));
    all
}
/// Dokumente 5, Musik 0xd, Videos 0xe, Bilder 0x27, Ordner des Benutzers 0x28
pub fn special(number: i32) -> Option<Path> {
    let mut path = [0u16; 260];
    (unsafe { SHGetFolderPathW(0, number, 0, 0, path.as_mut_ptr()) } == 0).then(|| path.split(|&unit| unit == 0).next().unwrap_or(&[]).to_vec())
}
/// Dafür gibt es keine Nummer, nur eine Kennung (FOLDERID_Downloads).
pub fn downloads() -> Option<Path> {
    const DOWNLOADS: [u8; 16] = [0x90, 0xe2, 0x4d, 0x37, 0x3f, 0x12, 0x65, 0x45, 0x91, 0x64, 0x39, 0xc4, 0x92, 0x5e, 0x46, 0x7b];
    let mut path = null_mut();
    unsafe {
        if SHGetKnownFolderPath(&DOWNLOADS, 0, 0, &mut path) != 0 {
            return None;
        }
        let found = base::text::slice(path).to_vec();
        CoTaskMemFree(path.cast());
        Some(found)
    }
}
pub fn full(path: &str) -> Path {
    let mut target = [0u16; 1024];
    let length = unsafe { GetFullPathNameW(wide(path).as_ptr(), 1024, target.as_mut_ptr(), null_mut()) } as usize;
    let mut path = target[..length.min(1023)].to_vec();
    while path.len() > 3 && path.last() == Some(&92) {
        path.pop();
    }
    path
}
/// SHELLEXECUTEINFOW: Größe und Merkmale, Fenster, Verb, Datei, Angaben, Ordner, SW_SHOWNORMAL, hinten der Prozess
unsafe fn execute(window: u64, verb: &str, file: &[u16], line: &str, folder: &[u16], flags: u64) -> Result<u64, u32> {
    let (verb, file, line, folder) = (wide(verb), ended(file), wide(line), ended(folder));
    let mut order = [0u64; 14];
    (order[0], order[1], order[2], order[3], order[4], order[5], order[6]) =
        (112 | flags << 32, window, verb.as_ptr() as u64, file.as_ptr() as u64, line.as_ptr() as u64, if folder.len() > 1 { folder.as_ptr() as u64 } else { 0 }, 1);
    if ShellExecuteExW(&mut order) != 0 { Ok(order[13]) } else { Err(client::last_error()) }
}
pub unsafe fn open(window: u64, path: &[u16]) -> Result<(), u32> {
    // SEE_MASK_FLAG_NO_UI, gemeldet wird hier.
    execute(window, "open", path, "", &parent(path).unwrap_or_default(), 0x400).map(drop)
}
pub unsafe fn run(window: u64, verb: &str, file: &[u16], line: &str, folder: &[u16]) -> Result<(), u32> {
    execute(window, verb, file, line, folder, 0x400).map(drop)
}
/// Startet etwas in einem eigenen Thread. Prüft der Virenschutz dabei eine große Datei, dauert das, und das Fenster soll nicht stehen bleiben.
/// Klappt es nicht, kommt `REFUSED` mit diesem Pfad.
pub fn apart(window: u64, path: &[u16], choose: bool, work: impl FnOnce() -> Result<(), u32> + Send + 'static) {
    let path = path.to_vec();
    disk::spawn(Box::new(move || {
        if let Err(error) = work() {
            let refused = Box::into_raw(Box::new(Refused { path, error, choose }));
            unsafe {
                if PostMessageW(window, REFUSED, 0, refused as i64) == 0 {
                    drop(Box::from_raw(refused));
                }
            }
        }
    }));
}
/// Ein Befehl aus der Registry für diese Datei
pub unsafe fn command(window: u64, command: &[u16], path: &[u16]) -> Result<(), u32> {
    let line = assoc::fill(command, path, &[]);
    let program = assoc::program(&line);
    let rest = &line[(program.len() + if line.first() == Some(&34) { 2 } else { 0 }).min(line.len())..];
    run(window, "open", &disk::expanded(program), text(rest).trim_start(), &parent(path).unwrap_or_default())
}
/// Öffnet einen Tab der Konsole in diesem Ordner.
pub fn console(folder: &[u16]) -> Result<(), nt::Status> {
    match unsafe { NyuOpenConsole(&nt::Text::new(folder)) } {
        nt::Status::SUCCESS => Ok(()),
        status => Err(status),
    }
}
/// Dieser Name, oder einer mit Nummer, wenn es ihn schon gibt
pub fn free_or(name: Path, mut taken: impl FnMut(&[u16]) -> bool) -> Option<Path> {
    if taken(&name) { free(&name, false, false, taken) } else { Some(name) }
}
pub unsafe fn open_with(window: u64, path: &[u16]) {
    let file = ended(path);
    // OAIF_ALLOW_REGISTRATION, OAIF_REGISTER_EXT, OAIF_EXEC
    SHOpenWithDialog(window, &OpenAs { file: file.as_ptr(), class: null(), flags: 7 });
}
pub fn own_path() -> Path {
    let mut path = [0u16; 1024];
    let length = unsafe { GetModuleFileNameW(0, path.as_mut_ptr(), 1023) } as usize;
    path[..length].to_vec()
}
/// Neues Fenster an dieser Stelle
pub unsafe fn window(line: &str) {
    let _ = execute(0, "open", &own_path(), line, &[], 0x400);
}
/// Lässt sich selbst als Administrator etwas erledigen, vorher fragt NyuOS nach. Zurück kommt, wie viel davon nicht ging,
/// oder `None`, wenn Nein gesagt wurde.
pub unsafe fn as_admin(line: &str) -> Option<u32> {
    // SEE_MASK_NOCLOSEPROCESS
    let process = execute(0, "runas", &own_path(), line, &[], 0x440).ok().filter(|&process| process != 0)?;
    disk::WaitForSingleObject(process, u32::MAX);
    let mut code = 1;
    GetExitCodeProcess(process, &mut code);
    CloseHandle(process);
    Some(code)
}

/// Holt Symbole von Programmen in einem eigenen Thread, mit `side` in genau dieser Größe.
pub fn icons(window: u64, all: Vec<Wanted>, side: Option<i32>) {
    disk::spawn(Box::new(move || {
        for Wanted { path, file, index } in all {
            let (mut icon, file) = (0, ended(&disk::expanded(&file)));
            unsafe {
                match side {
                    Some(side) => drop(PrivateExtractIconsW(file.as_ptr(), index, side, side, &mut icon, null_mut(), 1, 0)),
                    None => drop(ExtractIconExW(file.as_ptr(), index, &mut icon, null_mut(), 1)),
                }
                let found = Box::into_raw(Box::new(Icon { path, icon }));
                if PostMessageW(window, ICON, 0, found as i64) == 0 {
                    drop(Box::from_raw(found));
                    return;
                }
            }
        }
    }));
}

unsafe fn put(format: u32, data: &[u8]) -> bool {
    // GMEM_MOVEABLE
    let block = GlobalAlloc(2, data.len());
    let target = GlobalLock(block);
    let done = !target.is_null() && {
        target.copy_from_nonoverlapping(data.as_ptr(), data.len());
        GlobalUnlock(block);
        SetClipboardData(format, block) != 0
    };
    if !done && block != 0 {
        GlobalFree(block);
    }
    done
}
pub unsafe fn copy_text(window: u64, text: &str) -> bool {
    if OpenClipboard(window) == 0 {
        return false;
    }
    EmptyClipboard();
    let done = put(13, &wide(text).iter().flat_map(|unit| unit.to_le_bytes()).collect::<Vec<_>>());
    CloseClipboard();
    done
}
/// DROPFILES: Stelle des ersten Namens, Punkt, Nichtclientbereich, UTF-16, dann die Namen
fn pack(files: &[Path]) -> Vec<u8> {
    let mut list: Vec<u8> = [20u32, 0, 0, 0, 1].into_iter().flat_map(u32::to_le_bytes).collect();
    list.extend(files.iter().flat_map(|file| ended(file)).chain([0]).flat_map(u16::to_le_bytes));
    list
}
/// Namen aus so einer Liste, nur vollständige Pfade
pub unsafe fn unpack(list: u64) -> Vec<Path> {
    (0..DragQueryFileW(list, u32::MAX, null_mut(), 0)).map(|index| {
        let mut name = vec![0u16; DragQueryFileW(list, index, null_mut(), 0) as usize + 1];
        let length = DragQueryFileW(list, index, name.as_mut_ptr(), name.len() as u32) as usize;
        name.truncate(length);
        name
    }).filter(|file: &Path| file.len() > 3 && file[1] == 58 && file[2] == 92).collect()
}
/// Gibt gezogene Dateien an das Programm unter der Maus. `false`, wenn es sie nicht wollte
pub unsafe fn give(files: &[Path], allowed: u32) -> bool {
    let list = pack(files);
    NyuGiveFiles(list.as_ptr(), list.len() as u32, allowed) != 0
}
/// Legt Dateien in die Zwischenablage, für alle Programme.
pub unsafe fn copy_files(window: u64, files: &[Path], cut: bool) -> bool {
    if OpenClipboard(window) == 0 {
        return false;
    }
    EmptyClipboard();
    let done = put(FILES, &pack(files)) && put(RegisterClipboardFormatW(wide(EFFECT).as_ptr()), &if cut { MOVE } else { COPY }.to_le_bytes());
    CloseClipboard();
    done
}
pub fn can_paste() -> bool {
    unsafe { IsClipboardFormatAvailable(FILES) != 0 }
}
/// Dateien aus der Zwischenablage, und ob sie ausgeschnitten sind
pub unsafe fn paste(window: u64) -> Option<(Vec<Path>, bool)> {
    if OpenClipboard(window) == 0 {
        return None;
    }
    let drop = GetClipboardData(FILES);
    let files = if drop != 0 { unpack(drop) } else { Vec::new() };
    let block = GetClipboardData(RegisterClipboardFormatW(wide(EFFECT).as_ptr()));
    let mut cut = false;
    if block != 0 && GlobalSize(block) >= 4 {
        let data = GlobalLock(block);
        if !data.is_null() {
            cut = data.cast::<u32>().read_unaligned() & 3 == MOVE;
            GlobalUnlock(block);
        }
    }
    CloseClipboard();
    // Ein fremdes Programm kann alles hineinlegen, gebraucht werden volle Pfade.
    (!files.is_empty()).then_some((files, cut))
}
/// Nach dem Verschieben gibt es die Dateien dort nicht mehr.
pub unsafe fn clear_clipboard(window: u64) {
    if OpenClipboard(window) != 0 {
        EmptyClipboard();
        CloseClipboard();
    }
}
