// SPDX-License-Identifier: GPL-2.0-or-later
//! Was ein Fenster beim Verschieben, Zeigen und Vergrößern erfährt. Firefox kennt seine Größe nur daher.
//! Läuft genauso auf echtem Windows, die Zeilen sind dort dieselben.
use crate::wide;
use alloc::{format, string::String};

#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn RegisterClassA(class: *const Class) -> u16;
    fn UnregisterClassW(name: *const u16, instance: u64) -> i32;
    fn CreateWindowExW(ex_style: u32, class: *const u16, text: *const u16, style: u32, x: i32, y: i32, width: i32, height: i32,
        parent: u64, menu: u64, instance: u64, parameter: u64) -> u64;
    fn DefWindowProcW(window: u64, message: u32, first: u64, second: i64) -> i64;
    fn DestroyWindow(window: u64) -> i32;
    fn SetWindowPos(window: u64, after: u64, x: i32, y: i32, width: i32, height: i32, flags: u32) -> i32;
    fn ShowWindow(window: u64, command: i32) -> i32;
    fn GetWindowRect(window: u64, rect: *mut [i32; 4]) -> i32;
}
#[repr(C)]
struct Class {
    style: u32,
    proc: nt::Word,
    extra: [i32; 2],
    instance: nt::Word,
    icon: nt::Word,
    cursor: nt::Word,
    brush: nt::Word,
    menu: *const u8,
    name: *const u8,
}
#[repr(C)]
struct Place {
    window: nt::Word,
    after: nt::Word,
    area: [i32; 4],
    flags: u32,
}

static mut SEEN: String = String::new();
static mut DEPTH: usize = 0;
/// Was das Fenster selbst tut: 1 behält WM_WINDOWPOSCHANGED für sich, 2 ändert die Breite, 3 nennt eine kleinste Größe, 4 gehört nicht dazu
static mut OWN: u32 = 0;
/// Beim Vergrößern zählt nur, was danach kommt, und ohne die Stelle. Die hängt am Bildschirm.
static mut BRIEF: bool = false;
macro_rules! say {
    ($($text:tt)*) => {{
        let line = format!($($text)*);
        let seen = &mut *&raw mut SEEN;
        seen.push_str(&line);
        seen.push('\n');
    }};
}

#[bridge::callback]
unsafe extern "system" fn proc(window: u64, message: u32, first: u64, second: i64) -> i64 {
    let space = 2 * DEPTH;
    match message {
        _ if OWN == 4 => {}
        // Unsichtbares wird bei Windows nicht gezeichnet (8), und an der Reihenfolge ändert sich manchmal nichts (4).
        0x46 | 0x47 if !BRIEF || message == 0x47 => {
            let place = &*(second as *const Place);
            let flags = place.flags & 0xffff & !12;
            if BRIEF { say!("{:space$}{message:x} {:#x}", "", flags & !0x110) } else { say!("{:space$}{message:x} {:?} {flags:#x}", "", place.area) }
        }
        3 => say!("{:space$}3", ""),
        5 => say!("{:space$}5 {}", "", first),
        0x24 | 0x18 if !BRIEF => say!("{:space$}{message:x}", ""),
        _ => {}
    }
    match (OWN, message) {
        (1, 0x47) => return 0,
        (2, 0x46) => (*(second as *mut Place)).area[2] = 333,
        (3, 0x24) => (second as *mut [[i32; 2]; 5]).as_mut().unwrap()[3] = [280, 170],
        _ => {}
    }
    DEPTH += 1;
    let answer = DefWindowProcW(window, message, first, second);
    DEPTH -= 1;
    answer
}

pub unsafe fn run() -> String {
    let name = wide("nyu-lage");
    let class = Class { style: 0, proc: proc as *const () as usize as nt::Word, extra: [0; 2], instance: 0, icon: 0, cursor: 0, brush: 0, menu: core::ptr::null(), name: b"nyu-lage\0".as_ptr() };
    assert!(RegisterClassA(&class) != 0);
    const QUIET: u32 = 0x0800_0000; // nimmt den Fokus nicht
    OWN = 4;
    let outer = CreateWindowExW(QUIET, name.as_ptr(), name.as_ptr(), 0x10cf_0000, 50, 50, 600, 500, 0, 0, 0, 0);
    assert!(outer != 0);
    for (kind, style, parent) in [("mit Titelleiste", 0x00cf_0000u32, 0u64), ("ohne", 0x8000_0000, 0), ("Kind", 0x4000_0000, outer)] {
        OWN = 4;
        let window = CreateWindowExW(if parent == 0 { QUIET } else { 0 }, name.as_ptr(), name.as_ptr(), style, 100, 100, 300, 200, parent, 0, 0, 0);
        assert!(window != 0, "{kind}");
        OWN = 0;
        for (what, own, area, flags) in [("beides", 0u32, [120, 110, 310, 210], 0x14u32), ("dasselbe", 0, [120, 110, 310, 210], 0x14), ("nur Stelle", 0, [130, 110, 310, 210], 0x14),
            ("nur Größe", 0, [130, 110, 320, 210], 0x14), ("Rahmen", 0, [0; 4], 0x37), ("zeigen", 0, [0; 4], 0x57), ("nochmal zeigen", 0, [0; 4], 0x57),
            ("ohne Größe", 0, [21, 22, 0, 0], 0x15), ("ohne Stelle", 0, [0, 0, 340, 220], 0x16), ("ohne Frage", 0, [30, 40, 350, 230], 0x414),
            ("behalten", 1, [40, 50, 360, 240], 0x14), ("geändert", 2, [50, 50, 360, 240], 0x14), ("zu klein", 3, [50, 50, 200, 100], 0x14),
            ("verstecken", 0, [0; 4], 0x97), ("nochmal verstecken", 0, [0; 4], 0x97), ("zeigen und verschieben", 0, [60, 60, 300, 200], 0x54)] {
            say!("{kind}, {what}:");
            OWN = own;
            let [x, y, width, height] = area;
            SetWindowPos(window, 0, x, y, width, height, flags);
            OWN = 0;
        }
        for command in [0, 0, 4] {
            say!("{kind}, ShowWindow {command}:");
            ShowWindow(window, command);
        }
        let mut rect = [0; 4];
        GetWindowRect(window, &mut rect);
        say!("{kind}: {} mal {}", rect[2] - rect[0], rect[3] - rect[1]);
        if parent == 0 {
            BRIEF = true;
            for command in [3, 9, 6, 9] {
                say!("{kind}, ShowWindow {command}:");
                ShowWindow(window, command);
            }
            BRIEF = false;
        }
        OWN = 4;
        DestroyWindow(window);
    }
    DestroyWindow(outer);
    UnregisterClassW(name.as_ptr(), 0);
    core::mem::take(&mut *&raw mut SEEN)
}
