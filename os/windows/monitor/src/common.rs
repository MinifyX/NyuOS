// SPDX-License-Identifier: GPL-2.0-or-later
//! Kleinigkeiten, die der Systemmonitor und das Admin Center gleich brauchen
use alloc::string::String;
use base::text::slice;
use client::kernel32::CloseHandle;
use gui::*;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn WaitForSingleObject(handle: u64, time: u32) -> u32;
    fn GetExitCodeProcess(process: u64, code: *mut u32) -> i32;
    fn GetModuleFileNameW(module: u64, target: *mut u16, size: u32) -> u32;
    fn GlobalAlloc(flags: u32, size: usize) -> u64;
    fn GlobalLock(block: u64) -> *mut u8;
    fn GlobalUnlock(block: u64) -> i32;
    fn GlobalFree(block: u64) -> u64;
}
#[bridge::import]
#[link(name = "shell32", kind = "raw-dylib")]
extern "system" {
    fn ShellExecuteExW(order: *mut [u64; 14]) -> i32;
}


/// FNV über den Pfad, Groß und klein ist egal
pub fn key(path: &str) -> u64 {
    path.chars().flat_map(char::to_lowercase).fold(0xcbf2_9ce4_8422_2325, |sum, c| (sum ^ u64::from(c)).wrapping_mul(0x100_0000_01b3))
}
/// Startet das eigene Programm noch einmal als Administrator, vorher fragt NyuOS nach. `wait` = er erledigt nur etwas.
/// `false`: Es wurde Nein gesagt.
pub unsafe fn as_admin(window: u64, line: &str, wait: bool) -> bool {
    elevated(window, line, if wait { 5000 } else { 0 }).is_some()
}
/// Ebenso, wartet höchstens so viele Millisekunden und liefert, womit er endet.
pub unsafe fn elevated(window: u64, line: &str, wait: u32) -> Option<u32> {
    let mut path = [0u16; 1024];
    GetModuleFileNameW(0, path.as_mut_ptr(), 1023);
    let (verb, line) = (wide("runas"), wide(line));
    // SHELLEXECUTEINFOW: Größe und SEE_MASK_NOCLOSEPROCESS, Fenster, Verb, Datei, Angaben, SW_SHOWNORMAL, hinten der Prozess
    let mut order = [0u64; 14];
    (order[0], order[1], order[2], order[3], order[4], order[6]) = (112 | 0x40 << 32, window, verb.as_ptr() as u64, path.as_ptr() as u64, line.as_ptr() as u64, 1);
    if ShellExecuteExW(&mut order) == 0 {
        return None;
    }
    let mut code = 0;
    if order[13] != 0 {
        if wait > 0 {
            WaitForSingleObject(order[13], wait);
            GetExitCodeProcess(order[13], &mut code);
        }
        CloseHandle(order[13]);
    }
    Some(code)
}
pub unsafe fn copy(window: u64, text: &str) -> bool {
    let text = wide(text);
    if OpenClipboard(window) == 0 {
        return false;
    }
    EmptyClipboard();
    // GMEM_MOVEABLE, CF_UNICODETEXT
    let block = GlobalAlloc(2, 2 * text.len());
    let target = GlobalLock(block);
    let done = !target.is_null() && {
        target.cast::<u16>().copy_from_nonoverlapping(text.as_ptr(), text.len());
        GlobalUnlock(block);
        SetClipboardData(13, block) != 0
    };
    if !done && block != 0 {
        GlobalFree(block);
    }
    CloseClipboard();
    done
}
/// Was hinter dem eigenen Programm und diesem Wort steht, wenn das Wort dort als Erstes kommt
pub fn argument<'a>(line: &'a str, word: &str) -> Option<&'a str> {
    let rest = match line.strip_prefix('"') {
        Some(rest) => rest.split_once('"')?.1,
        None => line.split_once(' ')?.1,
    };
    rest.trim_start().strip_prefix(word)
}
pub fn command_line() -> String {
    #[bridge::import]
    #[link(name = "kernel32", kind = "raw-dylib")]
    extern "system" {
        fn GetCommandLineW() -> *const u16;
    }
    unsafe { String::from_utf16_lossy(slice(GetCommandLineW())) }
}
