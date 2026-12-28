// SPDX-License-Identifier: GPL-2.0-or-later
//! Eingriffe: beenden, anhalten, starten. Ob es erlaubt ist, entscheidet immer der Kernel.
use crate::data::{Data, CONTROL};
use alloc::{format, string::String, vec, vec::Vec};
use client::{kernel32::*, ntdll::*};
use core::ptr::{null, null_mut};
use gui::{template::*, *};
use nt::Status;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn OpenProcess(access: u32, inherit: i32, id: u32) -> u64;
    fn TerminateProcess(process: u64, code: u32) -> i32;
    fn GetProcessTimes(process: u64, start: *mut nt::Full, end: *mut nt::Full, kernel: *mut nt::Full, user: *mut nt::Full) -> i32;
    fn SetPriorityClass(process: u64, class: u32) -> i32;
    fn WaitForSingleObject(handle: u64, time: u32) -> u32;
}
#[bridge::import]
#[link(name = "shell32", kind = "raw-dylib")]
extern "system" {
    fn ShellExecuteW(window: u64, verb: *const u16, file: *const u16, line: *const u16, folder: *const u16, show: i32) -> i64;
    fn DragAcceptFiles(window: u64, accept: i32);
    fn DragQueryFileW(drop: u64, index: u32, target: *mut u16, size: u32) -> u32;
    fn DragFinish(drop: u64);
    fn ExtractIconExW(file: *const u16, index: i32, large: *mut nt::Word, small: *mut nt::Word, count: u32) -> u32;
}
#[bridge::import]
#[link(name = "rstrtmgr", kind = "raw-dylib")]
extern "system" {
    fn RmStartSession(session: *mut u32, flags: u32, key: *mut u16) -> u32;
    fn RmRegisterResources(session: u32, files: u32, names: *const *const u16, processes: u32, list: *const u8, services: u32, more: *const *const u16) -> u32;
    fn RmGetList(session: u32, needed: *mut u32, room: *mut u32, list: *mut Info, reasons: *mut u32) -> u32;
    fn RmEndSession(session: u32) -> u32;
}
/// Nimmt das Fenster gerade hineingezogene Dateien?
pub unsafe fn accept(window: u64, on: bool) {
    DragAcceptFiles(window, on.into());
}
/// Die erste der hineingezogenen Dateien
pub unsafe fn dropped(list: u64) -> Option<String> {
    let mut name = alloc::vec![0u16; DragQueryFileW(list, 0, null_mut(), 0) as usize + 1];
    let length = DragQueryFileW(list, 0, name.as_mut_ptr(), name.len() as u32) as usize;
    DragFinish(list);
    (length > 0).then(|| String::from_utf16_lossy(&name[..length]))
}
#[bridge::import]
#[link(name = "comdlg32", kind = "raw-dylib")]
extern "system" {
    fn GetOpenFileNameW(request: *mut Request) -> i32;
}
/// RM_PROCESS_INFO, der Start liegt nur auf einer durch 4 teilbaren Stelle.
#[repr(C)]
#[derive(Clone, Copy)]
struct Info {
    id: u32,
    started: [u32; 2],
    name: [u16; 256],
    service: [u16; 64],
    rest: [u32; 4],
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
    rest: [nt::Word; 6],
}
const _: () = assert!(size_of::<Request>() == 152 && size_of::<Info>() == 668);

/// Öffnet genau diesen Prozess. Eine Nummer allein reicht nicht, sie kann inzwischen einem anderen gehören.
unsafe fn open(id: u32, started: u64) -> Option<u64> {
    let process = OpenProcess(CONTROL | 0x10_0000, 0, id);
    if process == 0 {
        return None;
    }
    let mut times = [0u64; 4];
    let [start, end, kernel, user] = times.each_mut().map(|time| time as *mut u64);
    if GetProcessTimes(process, start, end, kernel, user) != 0 && times[0] == started {
        return Some(process);
    }
    CloseHandle(process);
    None
}
unsafe fn with(id: u32, started: u64, work: impl FnOnce(u64) -> bool) -> bool {
    open(id, started).is_some_and(|process| {
        let done = work(process);
        CloseHandle(process);
        done
    })
}
/// Ist er schon weg, ist das auch recht.
pub unsafe fn end(id: u32, started: u64) -> bool {
    with(id, started, |process| {
        let done = TerminateProcess(process, 1) != 0;
        WaitForSingleObject(process, 2000);
        done
    }) || OpenProcess(0x1000, 0, id) == 0
}
pub unsafe fn pause(id: u32, started: u64, on: bool) -> bool {
    with(id, started, |process| (if on { NtSuspendProcess(process) } else { NtResumeProcess(process) }) == Status::SUCCESS)
}
pub unsafe fn prioritize(id: u32, started: u64, class: u32) -> bool {
    with(id, started, |process| SetPriorityClass(process, class) != 0)
}
/// Er selbst und alles, was er gestartet hat, Kinder zuerst
pub fn tree(data: &Data, id: u32) -> Vec<u32> {
    let mut all = vec![id];
    let mut at = 0;
    while let Some(parent) = all.get(at).and_then(|&id| data.process(id)) {
        let below: Vec<u32> = data.processes.iter().filter(|process| process.parent == parent.id && process.started >= parent.started && !all.contains(&process.id))
            .map(|process| process.id).collect();
        all.extend(below);
        at += 1;
    }
    all.reverse();
    all
}
fn folder(path: &str) -> &str {
    path.rsplit_once('\\').map_or(path, |parts| parts.0)
}
pub unsafe fn start(path: &str, command: &str) -> bool {
    // STARTUPINFOW und PROCESS_INFORMATION
    let (mut info, mut result) = ([0u64; 13], [0u64; 3]);
    info[0] = 104;
    let mut line = wide(command);
    let done = CreateProcessW(wide(path).as_ptr(), line.as_mut_ptr(), 0, 0, 0, 0, 0, wide(folder(path)).as_ptr(), info.as_mut_ptr().cast(), result.as_mut_ptr().cast()) != 0;
    if done {
        CloseHandle(result[0]);
        CloseHandle(result[1]);
    }
    done
}
/// Wer diese Datei benutzt
pub fn users(file: &str) -> Vec<u32> {
    unsafe {
        let (mut session, mut key) = (0, [0u16; 33]);
        if RmStartSession(&mut session, 0, key.as_mut_ptr()) != 0 {
            return Vec::new();
        }
        let name = wide(file);
        let mut found = Vec::new();
        if RmRegisterResources(session, 1, &name.as_ptr(), 0, null(), 0, null()) == 0 {
            let mut list = vec![Info { id: 0, started: [0; 2], name: [0; 256], service: [0; 64], rest: [0; 4] }; 32];
            let (mut needed, mut room, mut reasons) = (0, 32, 0);
            let mut code = RmGetList(session, &mut needed, &mut room, list.as_mut_ptr(), &mut reasons);
            if code == 234 {
                list.resize(needed as usize + 8, list[0]);
                room = list.len() as u32;
                code = RmGetList(session, &mut needed, &mut room, list.as_mut_ptr(), &mut reasons);
            }
            if code == 0 {
                found.extend(list.iter().take(room as usize).map(|info| info.id));
            }
        }
        RmEndSession(session);
        found
    }
}
pub fn icon(path: &str) -> u64 {
    let mut icon = 0;
    unsafe { ExtractIconExW(wide(path).as_ptr(), 0, &mut icon, null_mut(), 1) };
    icon
}
pub unsafe fn pick(window: u64) -> Option<String> {
    let (mut file, filter, caption) = ([0u16; 1024], wide("Alle Dateien (*.*)\0*.*\0"), wide("Datei auswählen"));
    // OFN_FILEMUSTEXIST, OFN_PATHMUSTEXIST, OFN_HIDEREADONLY
    let mut request = Request { size: size_of::<Request>() as u32, owner: window, instance: 0, filter: filter.as_ptr(), custom: 0, custom_size: 0, filter_index: 1, file: file.as_mut_ptr(),
        file_size: file.len() as u32, title: [0; 2], folder: null(), caption: caption.as_ptr(), flags: 0x1804, offsets: 0, rest: [0; 6] };
    (GetOpenFileNameW(&mut request) != 0).then(|| String::from_utf16_lossy(file.split(|&unit| unit == 0).next().unwrap_or(&[])))
}
const COMMAND: i32 = 10;
const ADMIN: i32 = 11;
/// Dialog „Programm starten“
pub unsafe fn run(window: u64) {
    Template::new("Programm starten", 230, 78)
        .add(STATIC, 0xffff, VISIBLE, [8, 8, 210, 10], "Name, Datei oder Befehl")
        // WS_BORDER, ES_AUTOHSCROLL
        .add(EDIT, COMMAND as u16, TAB | 0x80_0080, [8, 20, 214, 15], "")
        .add(BUTTON, ADMIN as u16, TAB | 3, [8, 40, 140, 12], "Als &Administrator")
        .add(BUTTON, 1, TAB | 1, [98, 57, 60, 15], "Starten")
        .add(BUTTON, 2, TAB, [162, 57, 60, 15], "Abbrechen")
        .show(window, run_proc, 0);
}
#[bridge::callback]
unsafe extern "system" fn run_proc(dialog: u64, message: u32, first: u64, _second: i64) -> i64 {
    match (message, first & 0xffff) {
        (0x110, _) => return 1,
        (0x111, 1) => {
            let text = String::from_utf16_lossy(&item_text(dialog, COMMAND));
            let text = text.trim();
            if text.is_empty() {
                return 1;
            }
            // Ein Name in Anführungszeichen oder bis zum ersten Leerzeichen, außer der ganze Text ist eine Datei.
            let whole = GetFileAttributesW(wide(text).as_ptr()) != u32::MAX;
            let (file, line) = match text.strip_prefix('"') {
                Some(rest) => rest.split_once('"').unwrap_or((rest, "")),
                None if whole => (text, ""),
                None => text.split_once(' ').unwrap_or((text, "")),
            };
            let verb = wide(if IsDlgButtonChecked(dialog, ADMIN) != 0 { "runas" } else { "open" });
            let code = ShellExecuteW(dialog, verb.as_ptr(), wide(file).as_ptr(), wide(line.trim()).as_ptr(), null(), 1);
            // SE_ERR_ACCESSDENIED: Der Benutzer hat Nein gesagt.
            if code > 32 {
                EndDialog(dialog, 1);
            } else if code != 5 {
                MessageBoxW(dialog, wide(&format!("„{file}“ wurde nicht gefunden.")).as_ptr(), wide(crate::NAME).as_ptr(), 0x30);
            }
        }
        (0x111, 2) => drop(EndDialog(dialog, 0)),
        _ => return 0,
    }
    1
}
