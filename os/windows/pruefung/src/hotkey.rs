// SPDX-License-Identifier: GPL-2.0-or-later
//! `RegisterHotKey`: was es annimmt und womit es ablehnt. Läuft genauso auf echtem Windows, `hotkey.txt` stammt von dort.
//! Die Kombinationen benutzt sonst niemand, am Ende sind sie wieder frei.
use alloc::{format, string::String};

#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn RegisterHotKey(window: u64, id: i32, modifiers: u32, code: u32) -> i32;
    fn UnregisterHotKey(window: u64, id: i32) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
}
const ALT: u32 = 1;
const CONTROL: u32 = 2;
const SHIFT: u32 = 4;
const WIN: u32 = 8;
const NO_REPEAT: u32 = 0x4000;
const F20: u32 = 0x83;

pub unsafe fn run() -> String {
    let mut out = String::new();
    let mut note = |name: &str, work: &dyn Fn() -> i32| {
        SetLastError(0);
        let done = work();
        out += &format!("{name}: {done} {}\n", if done == 0 { GetLastError() } else { 0 });
    };
    let all = ALT | CONTROL | SHIFT;
    note("Anmelden", &|| RegisterHotKey(0, 1, all, F20));
    note("Noch einmal", &|| RegisterHotKey(0, 1, all, F20));
    note("Andere Nummer", &|| RegisterHotKey(0, 2, all, F20));
    note("Ohne Wiederholung ist es dieselbe", &|| RegisterHotKey(0, 2, all | NO_REPEAT, F20));
    note("Gleiche Nummer, andere Taste", &|| RegisterHotKey(0, 1, all, F20 + 1));
    note("Mit Starttaste", &|| RegisterHotKey(0, 3, all | WIN, F20));
    note("Sperren gehört dem System", &|| RegisterHotKey(0, 4, WIN, b'L'.into()));
    note("Falscher Merker", &|| RegisterHotKey(0, 4, all | 0x100, F20 + 2));
    note("Falsches Fenster", &|| RegisterHotKey(0x7ff0, 4, all, F20 + 2));
    note("Abmelden", &|| UnregisterHotKey(0, 1));
    note("Noch einmal abmelden", &|| UnregisterHotKey(0, 1));
    note("Falsches Fenster abmelden", &|| UnregisterHotKey(0x7ff0, 1));
    note("Wieder frei", &|| RegisterHotKey(0, 5, all, F20));
    note("Die zweite Taste auch", &|| RegisterHotKey(0, 6, all, F20 + 1));
    for id in [3, 5, 6] {
        note("Aufräumen", &|| UnregisterHotKey(0, id));
    }
    out
}
