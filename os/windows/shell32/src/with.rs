// SPDX-License-Identifier: GPL-2.0-or-later
//! „Öffnen mit“: Der Benutzer sucht ein Programm für eine Datei aus, einmal oder für immer.
//!
//! Merken dürfen sich das nur die Einstellungen, sonst wählte ein Programm sich selbst. Lässt sich im Dialog etwas merken, zeigen
//! deshalb sie ihn (`/oeffnenmit`), und hierher kommt nur zurück, was gewählt wurde.
use crate::{info, start};
use alloc::{string::String, vec::Vec};
use assoc::Application;
use base::text::slice;
use gui::{template::*, *};

#[bridge::import]
#[link(name = "comdlg32", kind = "raw-dylib")]
extern "system" {
    fn GetOpenFileNameW(request: *mut Request) -> i32;
}
/// OPENFILENAMEW
#[repr(C)]
struct Request {
    size: u32,
    owner: nt::Word,
    instance: nt::Word,
    filter: *const u16,
    custom: nt::Word,
    custom_size: u32,
    filter_index: u32,
    file: *mut u16,
    file_size: u32,
    title: [nt::Word; 2],
    folder: *const u16,
    caption: *const u16,
    flags: u32,
    offsets: u32,
    rest: [nt::Word; 7],
}
// Verrutscht hier ein Feld, stürzt der Dialog ab.
const _: () = assert!(core::mem::offset_of!(Request, file) == if size_of::<usize>() == 8 { 48 } else { 28 });
/// OPENASINFO
#[repr(C)]
pub struct OpenAs {
    file: *const u16,
    class: *const u16,
    flags: u32,
}
/// Häkchen erlauben, danach merken, danach öffnen, Häkchen gesetzt, Häkchen verstecken, Adresse statt Datei
const ALLOW: u32 = 1;
const REGISTER: u32 = 2;
const EXECUTE: u32 = 4;
const FORCE: u32 = 8;
const HIDE: u32 = 0x20;
const ADDRESS: u32 = 0x40 | 0x80;
/// Von NyuOS: Die Einstellungen fragen für ein anderes Programm. Öffnet nichts und liefert die Stelle in `assoc::applications` ab 1.
const HERE: u32 = 0x4000_0000;
pub const CANCELLED: u32 = 1223;

const PROGRAMS: i32 = 100;
const BROWSE: i32 = 101;
const ALWAYS: i32 = 102;
struct Dialog {
    all: Vec<Application>,
    flags: u32,
    /// Vorgewählt
    now: usize,
    result: Option<(usize, bool)>,
}
unsafe fn show_all(dialog: u64, own: &Dialog, chosen: usize) {
    SendDlgItemMessageW(dialog, PROGRAMS, 0x184, 0, 0);
    for one in &own.all {
        let name: Vec<u16> = one.name.iter().copied().chain([0]).collect();
        SendDlgItemMessageW(dialog, PROGRAMS, 0x180, 0, name.as_ptr() as i64);
    }
    SendDlgItemMessageW(dialog, PROGRAMS, 0x186, chosen as u64, 0);
    EnableWindow(GetDlgItem(dialog, 1), (!own.all.is_empty()).into());
}
unsafe fn browse(dialog: u64, own: &mut Dialog) {
    let (mut file, filter, caption, folder) = ([0u16; 1024], wide("Programme (*.exe)\0*.exe\0"), wide("Programm auswählen"), wide(r"C:\Programme"));
    // OFN_FILEMUSTEXIST, OFN_PATHMUSTEXIST, OFN_HIDEREADONLY
    let mut request = Request { size: size_of::<Request>() as u32, owner: dialog as nt::Word, instance: 0, filter: filter.as_ptr(), custom: 0, custom_size: 0, filter_index: 1,
        file: file.as_mut_ptr(), file_size: file.len() as u32, title: [0; 2], folder: folder.as_ptr(), caption: caption.as_ptr(), flags: 0x1804,
        offsets: 0, rest: [0; 7] };
    if GetOpenFileNameW(&mut request) == 0 {
        return;
    }
    let path = slice(file.as_ptr());
    let is_program = path.len() > 4 && assoc::same(&path[path.len() - 4..], &wide(".exe")[..4]);
    let Some(new) = is_program.then(|| assoc::add_application(path)).flatten() else {
        MessageBoxW(dialog, wide("Dieses Programm lässt sich nicht verwenden.").as_ptr(), wide("Öffnen mit").as_ptr(), 0x30);
        return;
    };
    let at = own.all.iter().position(|one| assoc::same(&one.class, &new.class)).unwrap_or_else(|| {
        own.all.push(new);
        own.all.len() - 1
    });
    show_all(dialog, own, at);
}
/// DWLP_USER
const USER: i32 = 2 * size_of::<usize>() as i32;
#[bridge::callback]
unsafe extern "system" fn proc(dialog: u64, message: u32, first: u64, second: i64) -> i64 {
    if message == 0x110 {
        SetWindowLongPtrW(dialog, USER, second);
    }
    let Some(own) = (GetWindowLongPtrW(dialog, USER) as *mut Dialog).as_mut() else { return 0 };
    match message {
        0x110 => {
            show_all(dialog, own, own.now);
            let always = GetDlgItem(dialog, ALWAYS);
            CheckDlgButton(dialog, ALWAYS, (own.flags & FORCE != 0).into());
            if own.flags & HIDE != 0 {
                ShowWindow(always, 0);
            }
            EnableWindow(always, (own.flags & ALLOW != 0).into());
            SetFocus(GetDlgItem(dialog, PROGRAMS));
            return 0;
        }
        0x111 => match (first as u16, first >> 16) {
            (1, _) | (100, 2) => {
                let at = SendDlgItemMessageW(dialog, PROGRAMS, 0x188, 0, 0);
                if at >= 0 && (at as usize) < own.all.len() {
                    own.result = Some((at as usize, own.flags & HIDE == 0 && IsDlgButtonChecked(dialog, ALWAYS) == 1));
                    EndDialog(dialog, 1);
                }
            }
            (2, _) => drop(EndDialog(dialog, 0)),
            (101, 0) => browse(dialog, own),
            _ => return 0,
        },
        _ => return 0,
    }
    1
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn MsgWaitForMultipleObjects(count: u32, handles: *const nt::Word, all: i32, time: u32, wake: u32) -> u32;
    fn PeekMessageW(message: *mut [nt::Word; 7], window: u64, first: u32, last: u32, remove: u32) -> i32;
    fn TranslateMessage(message: *const [nt::Word; 7]) -> i32;
    fn DispatchMessageW(message: *const [nt::Word; 7]) -> i64;
    fn PostQuitMessage(code: i32);
    fn SetForegroundWindow(window: u64) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn WaitForSingleObject(handle: u64, time: u32) -> u32;
    fn GetExitCodeProcess(process: u64, code: *mut u32) -> i32;
}
/// Lässt die Einstellungen fragen und wartet. Das Fenster darüber zeichnet weiter, nimmt aber nichts an.
unsafe fn ask_settings(owner: u64, file: &[u16], flags: u32) -> Result<Application, u32> {
    let line = alloc::format!(r#""C:\Programme\Einstellungen.exe" /oeffnenmit {flags} "#);
    let process = start(line.encode_utf16().chain(file.iter().copied()).collect(), core::ptr::null(), 1)?;
    // Wer schon gesperrt war, bleibt es danach.
    let free = owner != 0 && EnableWindow(owner, 0) == 0;
    const INPUT: u32 = 0x4ff; // QS_ALLINPUT
    let mut quit = None;
    while quit.is_none() && MsgWaitForMultipleObjects(1, &(process as nt::Word), 0, u32::MAX, INPUT) == 1 {
        let mut message = [0; 7];
        while quit.is_none() && PeekMessageW(&mut message, 0, 0, 0, 1) != 0 {
            if message[1] as u32 == 0x12 {
                quit = Some(message[2] as i32);
            } else {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }
    WaitForSingleObject(process, u32::MAX);
    if free {
        EnableWindow(owner, 1);
        SetForegroundWindow(owner);
    }
    if let Some(code) = quit {
        PostQuitMessage(code);
    }
    let mut code = 0;
    GetExitCodeProcess(process, &mut code);
    client::kernel32::CloseHandle(process);
    match code {
        0 => Err(CANCELLED),
        _ => assoc::applications().into_iter().nth(code as usize - 1).ok_or(5),
    }
}
/// Fragt und öffnet dann. Liefert den Prozess, 0 = nur gemerkt.
unsafe fn ask(owner: u64, file: &[u16], mut flags: u32) -> Result<u64, u32> {
    if flags & ADDRESS != 0 {
        return Err(50); // Für Adressen lässt sich nichts wählen.
    }
    let ending = assoc::ending(file);
    // Ohne Endung gibt es nichts zu merken.
    if ending.is_none() {
        flags = flags & !(ALLOW | FORCE) | HIDE;
    }
    let command = |class: &[u16]| assoc::command(assoc::Target::Class(class), &[]).ok_or(crate::NO_PROGRAM);
    if flags & (REGISTER | HERE) == REGISTER && flags & (ALLOW | FORCE) != 0 {
        let chosen = ask_settings(owner, file, flags)?;
        return if flags & EXECUTE == 0 { Ok(0) } else { start(assoc::fill(&command(&chosen.class)?, file, &[]), core::ptr::null(), 1) };
    }
    let name = info::name(file);
    let text = String::from_utf16_lossy(if flags & EXECUTE == 0 { ending.unwrap_or(name) } else { name });
    let question = if flags & EXECUTE == 0 { alloc::format!("Womit sollen {text}-Dateien geöffnet werden?") } else { alloc::format!("Womit soll „{text}“ geöffnet werden?") };
    let all = assoc::applications();
    // Das bisherige Programm ist vorgewählt, damit OK allein nichts ändert.
    let usual = assoc::command(assoc::Target::File(file), &[]);
    let now = usual.and_then(|usual| all.iter().position(|one| assoc::same(&one.program, assoc::program(&usual)))).unwrap_or(0);
    let mut own = Dialog { all, flags, now, result: None };
    let always = alloc::format!("Immer für {}-Dateien verwenden", String::from_utf16_lossy(ending.unwrap_or(&[])));
    // WS_BORDER, WS_VSCROLL, LBS_NOTIFY
    Template::new("Öffnen mit", 230, 176).add(STATIC, 103, VISIBLE | 0x4080, [7, 9, 216, 10], &question)
        .add(LIST, PROGRAMS as u16, TAB | 0xa0_0001, [7, 24, 216, 92], "")
        .add(BUTTON, BROWSE as u16, TAB, [7, 121, 90, 14], "Anderes Programm …")
        .add(BUTTON, ALWAYS as u16, TAB | 3, [7, 140, 216, 12], &always)
        .add(BUTTON, 1, TAB | 1, [115, 157, 52, 14], "OK").add(BUTTON, 2, TAB, [171, 157, 52, 14], "Abbrechen")
        .show(owner, proc, &raw mut own as i64);
    let Some((at, always)) = own.result else { return Err(CANCELLED) };
    let chosen = &own.all[at];
    if let (true, true, Some(ending)) = (always, flags & REGISTER != 0, ending) {
        if !assoc::choose(ending, Some(&chosen.class)) {
            return Err(5);
        }
    }
    if flags & HERE != 0 {
        // Ein eben hinzugefügtes Programm steht hier am Ende, in der Liste des Aufrufers aber einsortiert.
        return assoc::applications().iter().position(|one| assoc::same(&one.class, &chosen.class)).map(|at| at as u64 + 1).ok_or(5);
    }
    if flags & EXECUTE == 0 {
        return Ok(0);
    }
    start(assoc::fill(&command(&chosen.class)?, file, &[]), core::ptr::null(), 1)
}
/// Für `ShellExecute`: Die Datei gibt es, aber kein Programm dafür, oder der Benutzer will wählen.
pub unsafe fn open_with(owner: u64, path: &[u16]) -> Result<u64, u32> {
    ask(owner, path, ALLOW | REGISTER | EXECUTE)
}
/// Nur für später wählen, ohne die Datei zu öffnen
pub unsafe fn choose(owner: u64, path: &[u16]) {
    let _ = ask(owner, path, ALLOW | REGISTER | FORCE);
}
#[bridge::export]
pub unsafe extern "system" fn SHOpenWithDialog(owner: u64, given: *const OpenAs) -> i32 {
    if given.is_null() || (*given).file.is_null() || slice((*given).file).is_empty() {
        return crate::INVALID;
    }
    match ask(owner, slice((*given).file), (*given).flags) {
        Ok(at) if (*given).flags & HERE != 0 => at as i32,
        Ok(process) => {
            if process != 0 {
                client::kernel32::CloseHandle(process);
            }
            0
        }
        Err(error) => (0x8007_0000 | error) as i32,
    }
}
