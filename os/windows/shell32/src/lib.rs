// SPDX-License-Identifier: GPL-2.0-or-later
//! Bekannte Ordner, Angaben zu Dateien, Dateien bewegen, Programme starten und die
//! Befehlszeile. Welches Programm zu einer Datei gehört, steht in der Registry, siehe `assoc`.
#![no_std]
#![allow(non_snake_case, clippy::missing_safety_doc)]
extern crate alloc;

mod apps;
mod defaults;
mod files;
mod formats;
mod info;
mod link;
mod notify;
mod places;
mod properties;
mod recent;
mod rights;
#[path = "../../dateien/src/art.rs"]
#[allow(dead_code, unused_imports)] // Von den Zeichen braucht das Fenster nur wenige.
mod art;
#[path = "../../monitor/src/ui.rs"]
#[allow(dead_code)]
mod ui;
mod with;

use alloc::vec::Vec;
use base::text::{from_utf16, from_utf8, slice, utf16, utf8};
use client::{kernel32::*, ntdll::*, set_last_error};
use properties::{Action, App, TINT};

const NO_FILE: u32 = 2;
const NO_PROGRAM: u32 = 31; // SE_ERR_NOASSOC
const INVALID: i32 = 0x8007_0057_u32 as i32;

fn fail(error: u32) {
    set_last_error(error);
}
unsafe fn from_ansi(text: *const u8) -> Vec<u16> {
    if text.is_null() { alloc::vec![0] } else { utf16(from_utf8(slice(text))).chain([0]).collect() }
}
/// Startet ein Programm oder das, das zu einer Datei, einem Ordner oder einer Adresse gehört. Liefert sein Handle.
/// Mit `asking`, dem Fenster darüber, darf „Öffnen mit“ erscheinen.
unsafe fn open(asking: Option<u64>, verb: *const u16, file: *const u16, parameters: *const u16, folder: *const u16, show: i32)
    -> Result<u64, u32> {
    let text = |text: *const u16| if text.is_null() { &[][..] } else { slice(text) };
    let same = |text: &[u16], wanted: &str| text.len() == wanted.len() && text.iter().zip(wanted.bytes()).all(|(&c, w)| c | 0x20 == u16::from(w | 0x20));
    let (verb, name) = (text(verb), text(file));
    if name.is_empty() {
        return Err(NO_FILE);
    }
    // Auch ein Link, der Edge erzwingen will, geht im gewählten Browser auf. Gibt es gar keinen, bleibt er, wie er ist.
    let page = assoc::page(name).filter(|page| assoc::scheme(page).is_some_and(|kind| assoc::command(assoc::Target::Scheme(kind), &[]).is_some()));
    let name = page.as_deref().unwrap_or(name);
    if let Some(scheme) = assoc::scheme(name) {
        let command = assoc::command(assoc::Target::Scheme(scheme), verb).ok_or(NO_PROGRAM)?;
        // Eine Adresse kommt oft von außen. Mit einem Anführungszeichen könnte sie dem Programm eigene Schalter geben.
        let address: Vec<u16> = name.iter().flat_map(|&c| match c {
            0..=32 | 34 => alloc::format!("%{c:02X}").encode_utf16().collect(),
            _ => alloc::vec![c],
        }).collect();
        return start(assoc::fill(&command, &address, text(parameters)), folder, show);
    }
    let last = name.rsplit(|&c| c == 92 || c == 47).next().unwrap_or(name);
    let program = last.len() > 4 && same(&last[last.len() - 4..], ".exe") || !last.contains(&46);
    let path = assoc::full(name, text(folder));
    let known = GetFileAttributesW(path.iter().copied().chain([0]).collect::<Vec<_>>().as_ptr());
    let is_folder = known != u32::MAX && known & 0x10 != 0;
    if known != u32::MAX && !is_folder && ordner::link::is_link(last) && (verb.is_empty() || same(verb, "open") || same(verb, "runas")) {
        let link = read_link(&path).ok_or(NO_FILE)?;
        // Eine Verknüpfung auf eine Verknüpfung gibt es nicht, sonst könnte es im Kreis gehen.
        if ordner::link::is_link(&link.target) {
            return Err(NO_FILE);
        }
        let more: Vec<u16> = link.arguments.iter().copied().chain((!text(parameters).is_empty()).then_some(32)).chain(text(parameters).iter().copied()).chain([0]).collect();
        let admin: Vec<u16> = "runas".encode_utf16().collect();
        let verb = if link.admin { &admin[..] } else { verb };
        let [verb, target, start] = [verb, &link.target, &link.folder].map(|text| text.iter().copied().chain([0]).collect::<Vec<u16>>());
        // Ob das Fenster groß oder klein aufgeht, bestimmt die Verknüpfung, solange der Aufrufer nichts Besonderes will.
        let show = if matches!(show, 1 | 10) && matches!(link.show, 3 | 7) { link.show as i32 } else { show };
        return open(asking, verb.as_ptr(), target.as_ptr(), more.as_ptr(), if start.len() > 1 { start.as_ptr() } else { folder }, show);
    }
    if is_folder || !program {
        if known == u32::MAX {
            return Err(NO_FILE);
        }
        // Der Benutzer soll wählen, oder es ist noch nichts eingerichtet.
        if let (false, Some(owner)) = (is_folder, asking) {
            let usual = verb.is_empty() || same(verb, "open");
            if same(verb, "openas") || usual && assoc::command(assoc::Target::File(&path), verb).is_none() {
                return with::open_with(owner, &path).inspect(|_| recent::add(&path));
            }
        }
        let target = if is_folder { assoc::Target::Folder } else { assoc::Target::File(&path) };
        let verb = if is_folder && same(verb, "explore") { &[] } else { verb };
        let command = assoc::command(target, verb).ok_or(NO_PROGRAM)?;
        let started = start(assoc::fill(&command, &path, text(parameters)), folder, show);
        if started.is_ok() && !is_folder {
            recent::add(&path);
        }
        return started;
    }
    let elevated = same(verb, "runas");
    if !(verb.is_empty() || same(verb, "open") || elevated) {
        return Err(NO_PROGRAM);
    }
    let run = |name: &[u16]| launch([34].iter().chain(name).chain(&[34, 32]).chain(text(parameters)).copied().collect(), folder, show, elevated);
    match run(name) {
        // `msedge` und Ähnliches liegt nicht im Suchpfad, sagt aber unter `App Paths`, wo es ist.
        Err(NO_FILE) if !name.iter().any(|c| [92, 47, 58].contains(c)) => {
            let name = alloc::string::String::from_utf16_lossy(name);
            let file = if name.contains('.') { name } else { name + ".exe" };
            assoc::app_path(&file).map_or(Err(NO_FILE), |path| run(&path))
        }
        started => started,
    }
}
/// Liest eine Verknüpfung, alle Pfade darin sind danach vollständig.
unsafe fn read_link(path: &[u16]) -> Option<ordner::link::Link> {
    let mut link = ordner::link::read(&link::load(path).ok()?, path)?;
    for part in [&mut link.target, &mut link.folder] {
        let mut full = [0u16; 1024];
        part.push(0);
        let length = ExpandEnvironmentStringsW(part.as_ptr(), full.as_mut_ptr(), 1024) as usize;
        *part = full[..length.clamp(1, 1024) - 1].to_vec();
    }
    Some(link)
}
unsafe fn start(line: Vec<u16>, folder: *const u16, show: i32) -> Result<u64, u32> {
    launch(line, folder, show, false)
}
/// Mit `elevated` fragt der Kernel, ob es Administratorrechte bekommt, und auch, wenn das Programm sie selbst verlangt.
unsafe fn launch(mut line: Vec<u16>, folder: *const u16, show: i32, elevated: bool) -> Result<u64, u32> {
    line.push(0);
    const USE_SHOW: u32 = 1;
    const EXTENDED: u32 = 0x8_0000;
    const NEEDS_RIGHTS: u32 = 740;
    // Liste von `kernel32`: Platz, belegt, dann Art, Größe und Wert. Dahinter steht STARTUPINFOEX mit dem Zeiger darauf.
    let list = [1, 1, nt::PS_ATTRIBUTE_ELEVATED as nt::Word, 8, 0];
    let mut startup = (client::Startup { window: [0, 0, 0, 0, 0, 0, 0, USE_SHOW], show: show as u16, ..client::Startup::EMPTY }, core::ptr::null());
    let folder = if folder.is_null() || slice(folder).is_empty() { core::ptr::null() } else { folder };
    let mut result = client::Started::default();
    let mut attempt = |elevated: bool| {
        startup.1 = if elevated { list.as_ptr() } else { core::ptr::null() };
        startup.0.size = if elevated { size_of_val(&startup) } else { size_of_val(&startup.0) } as u32;
        CreateProcessW(core::ptr::null(), line.as_mut_ptr(), 0, 0, 0, if elevated { EXTENDED } else { 0 }, 0, folder, (&raw const startup).cast(), &mut result) != 0
    };
    if !attempt(elevated) && (elevated || client::last_error() != NEEDS_RIGHTS || !attempt(true)) {
        return Err(match client::last_error() {
            995 => with::CANCELLED, // Der Benutzer wollte nicht.
            error => error,
        });
    }
    CloseHandle(client::sign(result.thread));
    Ok(client::sign(result.process))
}
/// Antwort im Stil von Windows 3.1: über 32 heißt Erfolg.
fn answer(result: Result<u64, u32>) -> u64 {
    const STARTED: u64 = 42;
    match result {
        Ok(process) => {
            unsafe { CloseHandle(process) };
            STARTED
        }
        Err(error) => {
            fail(if error == NO_PROGRAM { 1155 } else { error });
            error.min(32).into()
        }
    }
}
#[bridge::export]
pub unsafe extern "system" fn ShellExecuteW(owner: u64, verb: *const u16, file: *const u16, parameters: *const u16,
    folder: *const u16, show: i32) -> u64 {
    answer(open(Some(owner), verb, file, parameters, folder, show))
}
#[bridge::export]
pub unsafe extern "system" fn ShellExecuteA(owner: u64, verb: *const u8, file: *const u8, parameters: *const u8,
    folder: *const u8, show: i32) -> u64 {
    let [verb, file, parameters, folder] = [verb, file, parameters, folder].map(|text| from_ansi(text));
    answer(open(Some(owner), verb.as_ptr(), file.as_ptr(), parameters.as_ptr(), folder.as_ptr(), show))
}
/// Programm, das eine Datei öffnen würde. `path` hat laut Doku Platz für 260 Zeichen.
unsafe fn find_program(file: &[u16], folder: &[u16]) -> Result<Vec<u16>, u32> {
    let path = assoc::full(file, folder);
    let known = GetFileAttributesW(path.iter().copied().chain([0]).collect::<Vec<_>>().as_ptr());
    if known == u32::MAX {
        return Err(NO_FILE);
    }
    if path.len() > 4 && path[path.len() - 4..].iter().zip(b".exe").all(|(&c, &w)| c | 0x20 == u16::from(w | 0x20)) {
        return Ok(path);
    }
    let target = if known & 0x10 != 0 { assoc::Target::Folder } else { assoc::Target::File(&path) };
    let command = assoc::command(target, &[]).ok_or(NO_PROGRAM)?;
    let program = assoc::program(&command);
    if program.len() < 260 { Ok(program.to_vec()) } else { Err(NO_PROGRAM) }
}
#[bridge::export]
pub unsafe extern "system" fn FindExecutableW(file: *const u16, folder: *const u16, path: *mut u16) -> u64 {
    path.write(0);
    if file.is_null() {
        return NO_FILE.into();
    }
    match find_program(slice(file), if folder.is_null() { &[] } else { slice(folder) }) {
        Ok(found) => {
            core::ptr::copy_nonoverlapping(found.as_ptr(), path, found.len());
            path.add(found.len()).write(0);
            42
        }
        Err(error) => error.into(),
    }
}
#[bridge::export]
pub unsafe extern "system" fn FindExecutableA(file: *const u8, folder: *const u8, path: *mut u8) -> u64 {
    path.write(0);
    let (file, folder) = (from_ansi(file), from_ansi(folder));
    let found = match find_program(slice(file.as_ptr()), slice(folder.as_ptr())) {
        Ok(found) => utf8(from_utf16(&found)).collect::<Vec<u8>>(),
        Err(error) => return error.into(),
    };
    if found.len() >= 260 {
        return NO_PROGRAM.into();
    }
    core::ptr::copy_nonoverlapping(found.as_ptr(), path, found.len());
    path.add(found.len()).write(0);
    42
}
/// SHELLEXECUTEINFOW
#[repr(C)]
pub struct Execute {
    size: u32,
    mask: u32,
    owner: nt::Word,
    verb: *const u16,
    file: *const u16,
    parameters: *const u16,
    folder: *const u16,
    show: i32,
    result: nt::Word,
    more: [nt::Word; 4],
    icon: nt::Word,
    process: nt::Word,
}
#[bridge::export]
pub unsafe extern "system" fn ShellExecuteExW(order: *mut Execute) -> i32 {
    const KEEP_PROCESS: u32 = 0x40; // SEE_MASK_NOCLOSEPROCESS
    const SILENT: u32 = 0x400; // SEE_MASK_FLAG_NO_UI
    let Execute { mask, owner, verb, file, parameters, folder, show, .. } = *order;
    // SEE_MASK_INVOKEIDLIST. Ohne das kennt auch Windows dieses Verb nicht.
    if mask & 0xc == 0xc && !verb.is_null() && from_utf16(slice(verb)).collect::<alloc::string::String>().eq_ignore_ascii_case("properties") {
        let shown = properties::for_file(client::sign(owner), file);
        ((*order).process, (*order).result) = (0, if shown { 42 } else { NO_FILE as nt::Word });
        if !shown {
            fail(NO_FILE);
        }
        return shown.into();
    }
    let mut result = open((mask & SILENT == 0).then_some(client::sign(owner)), verb, file, parameters, folder, show);
    (*order).process = 0;
    if let (Ok(process), true) = (result, mask & KEEP_PROCESS != 0) {
        (*order).process = process as nt::Word;
        (*order).result = 42;
        return 1;
    }
    if let (Err(error), true) = (result, mask & SILENT == 0 && result != Err(with::CANCELLED)) {
        // Dann sagt die Shell selbst, was los ist.
        let reason = match error {
            NO_PROGRAM => "Dafür ist kein Programm eingerichtet.",
            NO_FILE | 3 => "Die Datei oder das Programm wurde nicht gefunden.",
            5 => "Dafür fehlen die Rechte.",
            193 => "Das ist kein Programm, das hier läuft.",
            225 => "Der Virenschutz hat eine Bedrohung blockiert.",
            1260 => "Der Virenschutz konnte das Programm nicht prüfen, deshalb startet es nicht.",
            _ => "Das Programm lässt sich nicht starten.",
        };
        gui::MessageBoxW(client::sign(owner), gui::wide(reason).as_ptr(), gui::wide("Öffnen").as_ptr(), 0x30);
        result = Err(error);
    }
    (*order).result = answer(result) as nt::Word;
    i32::from((*order).result > 32)
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
/// Dafür gibt es keine alte Nummer, nur die neue Kennung.
const DOWNLOADS: i32 = 0xff;
/// Ordner zu einer Nummer (CSIDL)
fn folder(number: i32) -> Option<&'static str> {
    Some(match number & 0xff {
        0x00 | 0x10 => "%USERPROFILE%\\Desktop",
        0x05 => "%USERPROFILE%\\Dokumente",
        0x02 | 0x0b => "%APPDATA%\\Startmenü",
        0x0d => "%USERPROFILE%\\Musik",
        0x0e => "%USERPROFILE%\\Videos",
        0x27 => "%USERPROFILE%\\Bilder",
        DOWNLOADS => "%USERPROFILE%\\Downloads",
        0x1a => "%APPDATA%",
        0x1c => "%LOCALAPPDATA%",
        0x19 => "C:\\ProgramData\\Desktop", // für alle Benutzer
        0x23 => "C:\\ProgramData",
        0x24 => "C:\\Windows",
        0x14 => "C:\\Windows\\Fonts",
        0x25 => "C:\\Windows\\System32",
        0x29 => "C:\\Windows\\SysWOW64",
        0x07 | 0x1d => "%APPDATA%\\Startmenü\\Startup",
        0x08 => "%APPDATA%\\Microsoft\\Windows\\Recent",
        0x09 => "%APPDATA%\\Microsoft\\Windows\\SendTo",
        0x15 => "%APPDATA%\\Microsoft\\Windows\\Templates",
        0x16 | 0x17 => "C:\\ProgramData\\Startmenü",
        0x18 | 0x1e => "C:\\ProgramData\\Startmenü\\Startup",
        0x20 => "%LOCALAPPDATA%\\Microsoft\\Windows\\INetCache",
        0x21 => "%LOCALAPPDATA%\\Microsoft\\Windows\\INetCookies",
        0x22 => "%LOCALAPPDATA%\\Microsoft\\Windows\\History",
        0x26 | 0x2a => "C:\\Programme", // 0x2a für 32 Bit, das ist derselbe Ordner
        0x2b | 0x2c => "C:\\Programme\\Common Files",
        0x28 => "%USERPROFILE%",
        _ => return None,
    })
}
/// Eigene Ordner, die sich verlegen lassen, und ihr Name in der Registry. Wie bei Windows steht der Ort unter „User Shell Folders“ mit
/// Variablen, das gilt. Unter „Shell Folders“ steht er noch einmal ausgeschrieben für Programme, die selbst nachsehen.
const MOVABLE: [(i32, &str); 6] = [(0x05, "Personal"), (0x27, "My Pictures"), (0x0d, "My Music"), (0x0e, "My Video"), (DOWNLOADS, "{374DE290-123F-4565-9164-39C4925E467B}"), (0x10, "Desktop")];
const PLACES: [&str; 2] = [r"Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders", r"Software\Microsoft\Windows\CurrentVersion\Explorer\Shell Folders"];
const USER: u64 = 0xffff_ffff_8000_0001;
const MACHINE: u64 = 0xffff_ffff_8000_0002;
/// Diese Ordner liegen in einem davon.
const SCREENSHOTS: &str = "Screenshots";

/// Name eines verlegbaren Ordners in der Registry
fn movable(number: i32) -> Option<&'static str> {
    let number = if number & 0xff == 0 { 0x10 } else { number & 0xff };
    MOVABLE.iter().find(|one| one.0 == number).map(|one| one.1)
}
/// Text aus der Registry mit ersetzten Variablen, wenn es ein vollständiger Pfad ist
unsafe fn stored(root: u64, key: &str, name: &str) -> Option<Vec<u16>> {
    let (mut path, mut size) = ([0u16; 260], 520);
    // RRF_RT_REG_SZ
    if RegGetValueW(root, wide(key).as_ptr(), wide(name).as_ptr(), 2, core::ptr::null_mut(), path.as_mut_ptr().cast(), &mut size) != 0 {
        return None;
    }
    let path = slice(path.as_ptr());
    is_full(path).then(|| path.to_vec())
}
fn is_full(path: &[u16]) -> bool {
    matches!(path, [letter, 58, 92, ..] if u8::try_from(*letter).is_ok_and(|letter| letter.is_ascii_alphabetic()))
}
unsafe fn folder_path(number: i32) -> Option<Vec<u16>> {
    let moved = match number & 0xff {
        // Neue Programme. Der Wert steht einmal für jede Art von Programm, beide sagen dasselbe.
        0x26 | 0x2a => stored(MACHINE, r"Software\Microsoft\Windows\CurrentVersion", "ProgramFilesDir"),
        _ => movable(number).and_then(|name| stored(USER, PLACES[0], name)),
    };
    match moved {
        Some(path) => made(path.into_iter().chain([0]).collect(), number),
        None => full_path(folder(number)?, number),
    }
}
/// Verlegt einen eigenen Ordner. Dateien zieht das wie bei Windows nicht mit um.
unsafe fn move_folder(number: i32, path: &[u16], literal: bool) -> Result<(), u32> {
    let name = movable(number).ok_or(87u32)?;
    if !is_full(path) || path.len() >= 259 {
        return Err(87);
    }
    let whole: Vec<u16> = path.iter().copied().chain([0]).collect();
    let attributes = GetFileAttributesW(whole.as_ptr());
    if attributes == u32::MAX || attributes & 0x10 == 0 {
        return Err(NO_FILE);
    }
    // Im Ordner des Benutzers steht die Variable davor.
    let home = full_path("%USERPROFILE%", 0).unwrap_or_default();
    let home = &home[..home.len().saturating_sub(1)];
    let low = |text: &[u16]| from_utf16(text).flat_map(char::to_lowercase).collect::<Vec<_>>();
    let inside = !literal && !home.is_empty() && path.len() > home.len() && path[home.len()] == 92 && low(&path[..home.len()]) == low(home);
    let short: Vec<u16> = if inside { "%USERPROFILE%".encode_utf16().chain(whole[home.len()..].iter().copied()).collect() } else { whole.clone() };
    // Erst das Ausgeschriebene: Geht das zweite schief, gilt weiter der alte Ort.
    for (key, kind, text) in [(PLACES[1], 1, &whole), (PLACES[0], 2, &short)] {
        let code = RegSetKeyValueW(USER, wide(key).as_ptr(), wide(name).as_ptr(), kind, text.as_ptr().cast(), 2 * text.len() as u32);
        if code != 0 {
            return Err(code);
        }
    }
    Ok(())
}
unsafe fn full_path(name: &str, flags: i32) -> Option<Vec<u16>> {
    let name = wide(name);
    let mut path = alloc::vec![0u16; 260];
    let length = ExpandEnvironmentStringsW(name.as_ptr(), path.as_mut_ptr(), 260) as usize;
    if length == 0 || length > 260 {
        return None;
    }
    path.truncate(length); // mit der 0 am Ende
    made(path, flags)
}
/// Legt den Ordner auf Wunsch an. Fehlt sein Laufwerk, entsteht nirgends etwas.
unsafe fn made(mut path: Vec<u16>, flags: i32) -> Option<Vec<u16>> {
    const CREATE: i32 = 0x8000;
    if flags & CREATE != 0 {
        // Auch die Ordner darüber
        for at in (3..path.len()).filter(|&at| path[at] == b'\\'.into() || path[at] == 0).collect::<Vec<_>>() {
            let last = core::mem::replace(&mut path[at], 0);
            CreateDirectoryW(path.as_ptr(), 0);
            path[at] = last;
        }
    }
    Some(path)
}
#[bridge::export]
pub unsafe extern "system" fn SHGetFolderPathW(_owner: u64, number: i32, _token: u64, _flags: u32, path: *mut u16) -> i32 {
    let Some(found) = folder_path(number) else { return INVALID };
    core::ptr::copy_nonoverlapping(found.as_ptr(), path, found.len());
    0
}
/// `path` hat laut Doku Platz für 260 Zeichen.
#[bridge::export]
pub unsafe extern "system" fn SHGetFolderPathA(_owner: u64, number: i32, _token: u64, _flags: u32, path: *mut u8) -> i32 {
    let Some(found) = folder_path(number) else { return INVALID };
    let found: Vec<u8> = utf8(from_utf16(&found)).collect();
    if found.len() > 260 {
        return INVALID;
    }
    core::ptr::copy_nonoverlapping(found.as_ptr(), path, found.len());
    0
}
#[bridge::export]
pub unsafe extern "system" fn SHGetSpecialFolderPathW(owner: u64, path: *mut u16, number: i32, create: i32) -> i32 {
    let create = if create != 0 { 0x8000 } else { 0 };
    (SHGetFolderPathW(owner, number | create, 0, 0, path) == 0).into()
}
#[bridge::export]
pub unsafe extern "system" fn SHGetSpecialFolderPathA(owner: u64, path: *mut u8, number: i32, create: i32) -> i32 {
    let create = if create != 0 { 0x8000 } else { 0 };
    (SHGetFolderPathA(owner, number | create, 0, 0, path) == 0).into()
}

/// Bekannte Ordner nach ihrer Kennung (KNOWNFOLDERID)
const KNOWN: [(com::Guid, i32); 39] = [
    (com::guid(0xb4bf_cc3a, 0xdb2c, 0x424c, [0xb0, 0x29, 0x7f, 0xe9, 0x9a, 0x87, 0xc6, 0x41]), 0x10), // Schreibtisch
    (com::guid(0xc4aa_340d, 0xf20f, 0x4863, [0xaf, 0xef, 0xf8, 0x7e, 0xf2, 0xe6, 0xba, 0x25]), 0x19), // Schreibtisch für alle Benutzer
    (com::guid(0xfdd3_9ad0, 0x238f, 0x46af, [0xad, 0xb4, 0x6c, 0x85, 0x48, 0x03, 0x69, 0xc7]), 0x05), // Dokumente
    (com::guid(0x374d_e290, 0x123f, 0x4565, [0x91, 0x64, 0x39, 0xc4, 0x92, 0x5e, 0x46, 0x7b]), DOWNLOADS),
    (com::guid(0x33e2_8130, 0x4e1e, 0x4676, [0x83, 0x5a, 0x98, 0x39, 0x5c, 0x3b, 0xc3, 0xbb]), 0x27), // Bilder
    (com::guid(0x4bd8_d571, 0x6d19, 0x48d3, [0xbe, 0x97, 0x42, 0x22, 0x20, 0x08, 0x0e, 0x43]), 0x0d), // Musik
    (com::guid(0x1898_9b1d, 0x99b5, 0x455b, [0x84, 0x1c, 0xab, 0x7c, 0x74, 0xe4, 0xdd, 0xfc]), 0x0e), // Videos
    (com::guid(0x3eb6_85db, 0x65f9, 0x4cf6, [0xa0, 0x3a, 0xe3, 0xef, 0x65, 0x72, 0x9f, 0x3d]), 0x1a), // AppData\Roaming
    (com::guid(0xf1b3_2785, 0x6fba, 0x4fcf, [0x9d, 0x55, 0x7b, 0x8e, 0x7f, 0x15, 0x70, 0x91]), 0x1c), // AppData\Local
    (com::guid(0x62ab_5d82, 0xfdc1, 0x4dc3, [0xa9, 0xdd, 0x07, 0x0d, 0x1d, 0x49, 0x5d, 0x97]), 0x23), // ProgramData
    (com::guid(0x5e6c_858f, 0x0e22, 0x4760, [0x9a, 0xfe, 0xea, 0x33, 0x17, 0xb6, 0x71, 0x73]), 0x28), // Ordner des Benutzers
    (com::guid(0xf38b_f404, 0x1d43, 0x42f2, [0x93, 0x05, 0x67, 0xde, 0x0b, 0x28, 0xfc, 0x23]), 0x24), // Windows
    (com::guid(0x1ac1_4e77, 0x02e7, 0x4e5d, [0xb7, 0x44, 0x2e, 0xb1, 0xae, 0x51, 0x98, 0xb7]), 0x25), // System32
    (com::guid(0x905e_63b6, 0xc1bf, 0x494e, [0xb2, 0x9c, 0x65, 0xb7, 0x32, 0xd3, 0xd2, 0x1a]), 0x26), // Programme
    (com::guid(0x625b_53c3, 0xab48, 0x4ec1, [0xba, 0x1f, 0xa1, 0xef, 0x41, 0x46, 0xfc, 0x19]), 0x0b), // Startmenü
    (com::guid(0xd652_31b0, 0xb2f1, 0x4857, [0xa4, 0xce, 0xa8, 0xe7, 0xc6, 0xea, 0x7d, 0x27]), 0x29),
    (com::guid(0x6d80_9377, 0x6af0, 0x444b, [0x89, 0x57, 0xa3, 0x77, 0x3f, 0x02, 0x20, 0x0e]), 0x26),
    (com::guid(0x7c5a_40ef, 0xa0fb, 0x4bfc, [0x87, 0x4a, 0xc0, 0xf2, 0xe0, 0xb9, 0xfa, 0x8e]), 0x2a),
    (com::guid(0xf7f1_ed05, 0x9f6d, 0x47a2, [0xaa, 0xae, 0x29, 0xd3, 0x17, 0xc6, 0xf0, 0x66]), 0x2b),
    (com::guid(0x6365_d5a7, 0x0f0d, 0x45e5, [0x87, 0xf6, 0x0d, 0xa5, 0x6b, 0x6a, 0x4f, 0x7d]), 0x2b),
    (com::guid(0xde97_4d24, 0xd9c6, 0x4d3e, [0xbf, 0x91, 0xf4, 0x45, 0x51, 0x20, 0xb9, 0x17]), 0x2c),
    (com::guid(0xfd22_8cb7, 0xae11, 0x4ae3, [0x86, 0x4c, 0x16, 0xf3, 0x91, 0x0a, 0xb8, 0xfe]), 0x14),
    (com::guid(0xa77f_5d77, 0x2e2b, 0x44c3, [0xa6, 0xa2, 0xab, 0xa6, 0x01, 0x05, 0x4a, 0x51]), 0x02),
    (com::guid(0xb97d_20bb, 0xf46a, 0x4c97, [0xba, 0x10, 0x5e, 0x36, 0x08, 0x43, 0x08, 0x54]), 0x07),
    (com::guid(0xae50_c081, 0xebd2, 0x438a, [0x86, 0x55, 0x8a, 0x09, 0x2e, 0x34, 0x98, 0x7a]), 0x08),
    (com::guid(0x8983_036c, 0x27c0, 0x404b, [0x8f, 0x08, 0x10, 0x2d, 0x10, 0xdc, 0xfd, 0x74]), 0x09),
    (com::guid(0xa632_93e8, 0x664e, 0x48db, [0xa0, 0x79, 0xdf, 0x75, 0x9e, 0x05, 0x09, 0xf7]), 0x15),
    (com::guid(0xa411_5719, 0xd62e, 0x491d, [0xaa, 0x7c, 0xe7, 0x4b, 0x8b, 0xe3, 0xb0, 0x67]), 0x16),
    (com::guid(0x0139_d44e, 0x6afe, 0x49f2, [0x86, 0x90, 0x3d, 0xaf, 0xca, 0xe6, 0xff, 0xb8]), 0x17),
    (com::guid(0x82a5_ea35, 0xd9cd, 0x47c5, [0x96, 0x29, 0xe1, 0x5d, 0x2f, 0x71, 0x4e, 0x6e]), 0x18),
    (com::guid(0x3524_81e8, 0x33be, 0x4251, [0xba, 0x85, 0x60, 0x07, 0xca, 0xed, 0xcf, 0x9d]), 0x20),
    (com::guid(0x2b0f_765d, 0xc0e9, 0x4171, [0x90, 0x8e, 0x08, 0xa6, 0x11, 0xb8, 0x4f, 0xf6]), 0x21),
    (com::guid(0xd9dc_8a3b, 0xb784, 0x432e, [0xa7, 0x81, 0x5a, 0x11, 0x30, 0xa7, 0x59, 0x63]), 0x22),
    // Noch einmal dieselben, ohne die Cloud
    (com::guid(0x0ddd_015d, 0xb06c, 0x45d5, [0x8c, 0x4c, 0xf5, 0x97, 0x13, 0x85, 0x46, 0x39]), 0x27),
    (com::guid(0x3528_6a68, 0x3c57, 0x41a1, [0xbb, 0xb1, 0x0e, 0xae, 0x73, 0xd7, 0x6c, 0x95]), 0x0e),
    (com::guid(0xa0c6_9a99, 0x21c8, 0x4671, [0x87, 0x03, 0x79, 0x34, 0x16, 0x2f, 0xcf, 0x1d]), 0x0d),
    (com::guid(0x7d83_ee9b, 0x2244, 0x4e70, [0xb1, 0xf5, 0x53, 0x93, 0x04, 0x2a, 0xf1, 0xe4]), DOWNLOADS),
    (com::guid(0xf42e_e2d3, 0x909f, 0x4907, [0x88, 0x71, 0x4c, 0x22, 0xfc, 0x0b, 0xf7, 0x56]), 0x05),
    (com::guid(0x754a_c886, 0xdf64, 0x4cba, [0x86, 0xb5, 0xf7, 0xfb, 0xf4, 0xfb, 0xce, 0xf5]), 0x10),
];
/// Weitere, für die es nie eine Nummer gab
const PATHS: [(com::Guid, &str); 8] = [
    (com::guid(0x5cd7_aee2, 0x2219, 0x4a67, [0xb8, 0x5d, 0x6c, 0x9c, 0xe1, 0x56, 0x60, 0xcb]), r"%LOCALAPPDATA%\Programs"), // Programme eines Benutzers
    (com::guid(0xbcbd_3057, 0xca5c, 0x4622, [0xb4, 0x2d, 0xbc, 0x56, 0xdb, 0x0a, 0xe5, 0x16]), r"%LOCALAPPDATA%\Programs\Common"),
    (com::guid(0xa520_a1a4, 0x1780, 0x4ff6, [0xbd, 0x18, 0x16, 0x73, 0x43, 0xc5, 0xaf, 0x16]), r"%USERPROFILE%\AppData\LocalLow"),
    (com::guid(0x0762_d272, 0xc50a, 0x4bb0, [0xa3, 0x82, 0x69, 0x7d, 0xcd, 0x72, 0x9b, 0x80]), r"C:\Benutzer"), // alle Benutzer
    (com::guid(0xb7be_de81, 0xdf94, 0x4682, [0xa7, 0xd8, 0x57, 0xa5, 0x26, 0x20, 0xb8, 0x6f]), SCREENSHOTS),
    (com::guid(0x4c5c_32ff, 0xbb9d, 0x43b0, [0xb5, 0xb4, 0x2d, 0x72, 0xe5, 0x4e, 0xaa, 0xa4]), r"%USERPROFILE%\Saved Games"),
    (com::guid(0x52a4_f021, 0x7b75, 0x48a9, [0x9f, 0x6b, 0x4b, 0x87, 0xa2, 0x10, 0xbc, 0x8f]), r"%APPDATA%\Microsoft\Internet Explorer\Quick Launch"),
    (com::guid(0x9e39_95ab, 0x1f9c, 0x4f13, [0xb8, 0x27, 0x48, 0xb2, 0x4b, 0x6c, 0x71, 0x74]), r"%APPDATA%\Microsoft\Internet Explorer\Quick Launch\User Pinned"),
];
#[bridge::export]
pub unsafe extern "system" fn SHGetKnownFolderPath(kind: *const com::Guid, flags: u32, _token: u64, path: *mut *mut u16) -> u32 {
    if kind.is_null() || path.is_null() {
        return 0x8007_0057;
    }
    path.write(core::ptr::null_mut());
    const CREATE: u32 = 0x8000;
    const DONT_VERIFY: u32 = 0x4000;
    let number = KNOWN.iter().find(|known| known.0 == *kind).map(|known| known.1);
    let create = (flags & CREATE) as i32;
    let found = match number {
        Some(number) => folder_path(number | create),
        None => PATHS.iter().find(|known| known.0 == *kind).and_then(|known| match known.1 {
            SCREENSHOTS => folder_path(0x27).and_then(|pictures| made(pictures[..pictures.len() - 1].iter().copied().chain([92]).chain(wide(SCREENSHOTS)).collect(), create)),
            path => full_path(path, create),
        }),
    };
    let Some(found) = found else { return 0x8007_0002 };
    if flags & DONT_VERIFY == 0 && GetFileAttributesW(found.as_ptr()) == u32::MAX {
        return 0x8007_0002; // HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND)
    }
    com::give(&found[..found.len() - 1], path)
}
/// Verlegen lassen sich nur eigene Ordner und nur an einen Ort, den es gibt.
#[bridge::export]
pub unsafe extern "system" fn SHSetKnownFolderPath(kind: *const com::Guid, flags: u32, token: u64, path: *const u16) -> u32 {
    const DONT_UNEXPAND: u32 = 0x2000;
    if kind.is_null() || path.is_null() || flags & !DONT_UNEXPAND != 0 {
        return 0x8007_0057;
    }
    // Für einen anderen Benutzer gibt es das hier nicht.
    if token != 0 {
        return 0x8000_4001; // E_NOTIMPL
    }
    let Some(known) = KNOWN.iter().find(|known| known.0 == *kind) else { return 0x8007_0057 };
    match move_folder(known.1, slice(path), flags & DONT_UNEXPAND != 0) {
        Ok(()) => 0,
        Err(error) => 0x8007_0000 | error & 0xffff,
    }
}

/// Unter welchem Namen die Fenster dieses Programms zusammengehören. Unsere Taskleiste ordnet nach Programmen. Ist es dort angeheftet, steht er in seiner Verknüpfung.
static OWN_NAME: client::Mutex<Vec<u16>> = client::Mutex::new(Vec::new());
#[bridge::export]
pub unsafe extern "system" fn SetCurrentProcessExplicitAppUserModelID(name: *const u16) -> u32 {
    if name.is_null() || slice(name).is_empty() || slice(name).len() > 128 {
        return INVALID as u32;
    }
    *OWN_NAME.lock() = slice(name).to_vec();
    // In a sandbox this fails, and nobody pins from there.
    client::ntdll::NyuTray(nt::notify::TRAY_NAME, 0, 0, 0, 0, core::ptr::null(), &nt::Text::new(slice(name)), core::ptr::null_mut());
    0
}
#[bridge::export]
pub unsafe extern "system" fn GetCurrentProcessExplicitAppUserModelID(name: *mut *mut u16) -> u32 {
    if name.is_null() {
        return INVALID as u32;
    }
    name.write(core::ptr::null_mut());
    let own = OWN_NAME.lock().clone();
    if own.is_empty() { 0x8000_4005 } else { com::give(&own, name) }
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn GetForegroundWindow() -> u64;
    fn GetWindowRect(window: u64, area: *mut [i32; 4]) -> i32;
    fn GetWindowLongW(window: u64, at: i32) -> u32;
    fn MonitorFromWindow(window: u64, flags: u32) -> u64;
    fn GetMonitorInfoW(monitor: u64, info: *mut [i32; 10]) -> i32;
}
/// Füllt das vorderste Fenster einen ganzen Bildschirm, etwa bei einem Film oder Spiel?
unsafe fn is_whole() -> bool {
    const CAPTION: u32 = 0xc0_0000;
    let window = GetForegroundWindow();
    let (mut area, mut info) = ([0; 4], [40, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    window != 0 && GetWindowLongW(window, -16) & CAPTION != CAPTION && GetWindowRect(window, &mut area) != 0
        && GetMonitorInfoW(MonitorFromWindow(window, 2), &mut info) != 0 && area[..] == info[1..5]
}
/// QUNS_BUSY, solange etwas den ganzen Bildschirm füllt, sonst QUNS_ACCEPTS_NOTIFICATIONS
#[bridge::export]
pub unsafe extern "system" fn SHQueryUserNotificationState(state: *mut u32) -> u32 {
    if state.is_null() {
        return INVALID as u32;
    }
    state.write(if is_whole() { 2 } else { 5 });
    0
}
/// Nur Dateien mit Pfad (2 = ANSI, 3 = UTF-16). Leeren lässt sich die Liste nur in den Einstellungen.
#[bridge::export]
pub unsafe extern "system" fn SHAddToRecentDocs(kind: u32, name: *const u8) {
    let path: Vec<u16> = match kind {
        _ if name.is_null() => return,
        2 => utf16(base::text::from_ansi(slice(name))).collect(),
        3 => slice(name.cast::<u16>()).to_vec(),
        _ => return,
    };
    recent::add(&path);
}
/// Eigene Angaben eines Fensters für die Taskleiste und Symbole aus dem Vorrat des Systems gibt es noch nicht.
#[bridge::export]
pub unsafe extern "system" fn SHGetPropertyStoreForWindow(_window: u64, _kind: *const com::Guid, object: *mut nt::Word) -> u32 {
    if !object.is_null() {
        object.write(0);
    }
    0x8000_4001
}
#[bridge::export]
pub extern "system" fn SHGetStockIconInfo(_number: u32, _flags: u32, _info: *mut u8) -> u32 {
    0x8000_4001
}
/// Zerlegt eine Befehlszeile: Leerzeichen trennen, Anführungszeichen halten zusammen. Vor einem
/// Anführungszeichen stehen zwei `\` für eines, ein einzelnes macht es zum normalen Zeichen.
fn split(line: &[u16]) -> Vec<Vec<u16>> {
    const QUOTE: u16 = b'"' as u16;
    const SLASH: u16 = b'\\' as u16;
    let blank = |c: u16| c == 32 || c == 9;
    let mut all = Vec::new();
    // Der Name des Programms kennt keine Ausnahmen.
    let (first, mut at) = if line.first() == Some(&QUOTE) {
        let end = line[1..].iter().position(|&c| c == QUOTE).map_or(line.len(), |at| at + 1);
        (&line[1..end], (end + 1).min(line.len()))
    } else {
        let end = line.iter().position(|&c| blank(c)).unwrap_or(line.len());
        (&line[..end], end)
    };
    all.push(first.to_vec());
    loop {
        while at < line.len() && blank(line[at]) {
            at += 1;
        }
        if at == line.len() {
            return all;
        }
        let (mut word, mut quoted) = (Vec::new(), false);
        while at < line.len() && (quoted || !blank(line[at])) {
            let slashes = line[at..].iter().take_while(|&&c| c == SLASH).count();
            at += slashes;
            if line.get(at) == Some(&QUOTE) {
                word.extend(core::iter::repeat_n(SLASH, slashes / 2));
                if slashes % 2 == 1 {
                    word.push(QUOTE);
                } else if quoted && line.get(at + 1) == Some(&QUOTE) {
                    word.push(QUOTE);
                    at += 1;
                } else {
                    quoted = !quoted;
                }
                at += 1;
            } else {
                word.extend(core::iter::repeat_n(SLASH, slashes));
                if slashes == 0 {
                    word.push(line[at]);
                    at += 1;
                }
            }
        }
        all.push(word);
    }
}
/// Das Ergebnis ist ein Stück Speicher, das `LocalFree` zurücknimmt: erst die Adressen, dann die Texte.
#[bridge::export]
pub unsafe extern "system" fn CommandLineToArgvW(line: *const u16, count: *mut i32) -> *mut *mut u16 {
    let line = slice(line);
    let words = if line.is_empty() {
        let mut name = alloc::vec![0u16; 260];
        let length = GetModuleFileNameW(0, name.as_mut_ptr(), 260) as usize;
        name.truncate(length);
        alloc::vec![name]
    } else {
        split(line)
    };
    let head = 8 * (words.len() + 1);
    let size = head + words.iter().map(|word| 2 * word.len() + 2).sum::<usize>();
    let block = RtlAllocateHeap(client::heap(), 8, size);
    if block.is_null() {
        set_last_error(8);
        return core::ptr::null_mut();
    }
    let (list, mut text) = (block.cast::<*mut u16>(), block.add(head).cast::<u16>());
    for (i, word) in words.iter().enumerate() {
        list.add(i).write(text);
        core::ptr::copy_nonoverlapping(word.as_ptr(), text, word.len());
        text = text.add(word.len() + 1); // die 0 steht schon da
    }
    count.write(words.len() as i32);
    list
}
#[bridge::export]
pub unsafe extern "system" fn DragAcceptFiles(window: u64, accept: i32) {
    // GWL_EXSTYLE und WS_EX_ACCEPTFILES, den Rest macht `user32`.
    let style = gui::GetWindowLongPtrW(window, -20);
    gui::SetWindowLongPtrW(window, -20, if accept != 0 { style | 0x10 } else { style & !0x10 });
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn CheckTokenMembership(token: u64, group: *const u8, member: *mut i32) -> i32;
    fn RegGetValueW(root: u64, path: *const u16, name: *const u16, flags: u32, kind: *mut u32, data: *mut u8, size: *mut u32) -> u32;
    fn RegSetKeyValueW(root: u64, path: *const u16, name: *const u16, kind: u32, data: *const u8, size: u32) -> u32;
}
/// Mit Administratorrechten gestartet, nicht nur ein Konto, das sie haben könnte
#[bridge::export]
pub unsafe extern "system" fn IsUserAnAdmin() -> i32 {
    const ADMINS: [u8; 16] = [1, 2, 0, 0, 0, 0, 0, 5, 32, 0, 0, 0, 0x20, 2, 0, 0]; // S-1-5-32-544
    let mut member = 0;
    i32::from(CheckTokenMembership(0, ADMINS.as_ptr(), &mut member) != 0 && member != 0)
}
