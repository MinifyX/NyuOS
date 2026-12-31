// SPDX-License-Identifier: GPL-2.0-or-later
//! `Shell_NotifyIcon` mit einem verborgenen Symbol, was gelingt und was nicht. Läuft genauso auf echtem Windows, `hints.txt` ist von dort.
//! Zu sehen ist dabei nichts.
use crate::wide;
use alloc::{format, string::String};
use core::mem::{offset_of, size_of, zeroed};

#[bridge::import]
#[link(name = "shell32", kind = "raw-dylib")]
extern "system" {
    fn Shell_NotifyIconW(action: u32, data: *const Data<u16>) -> i32;
    fn Shell_NotifyIconA(action: u32, data: *const Data<u8>) -> i32;
    fn Shell_NotifyIconGetRect(which: *const Which, place: *mut [i32; 4]) -> u32;
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn CreateWindowExW(more: u32, class: *const u16, title: *const u16, style: u32, x: i32, y: i32, width: i32, height: i32, parent: u64, menu: u64,
        instance: u64, data: u64) -> u64;
    fn DestroyWindow(window: u64) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
}
/// NOTIFYICONDATA
#[repr(C)]
struct Data<T> {
    size: u32,
    window: nt::Word,
    id: u32,
    flags: u32,
    message: u32,
    icon: nt::Word,
    tip: [T; 128],
    state: u32,
    mask: u32,
    info: [T; 256],
    version: u32,
    title: [T; 64],
    kind: u32,
    guid: [u32; 4],
    balloon: nt::Word,
}
/// NOTIFYICONIDENTIFIER
#[repr(C)]
struct Which {
    size: u32,
    window: nt::Word,
    id: u32,
    guid: [u32; 4],
}
/// Wo liegt das Symbol? Ein verborgenes liegt nirgends in der Leiste.
unsafe fn place(window: u64, id: u32, guid: u32, size: usize) -> String {
    let (which, mut place) = (Which { size: size as u32, window: window as nt::Word, id, guid: [guid, 0, 0, 0] }, [7; 4]);
    let status = Shell_NotifyIconGetRect(&which, &mut place);
    format!("{status:x} {}", if place == [7; 4] { "unberührt" } else if place == [0; 4] { "leer" } else { "gesetzt" })
}
pub unsafe fn run() -> String {
    let mut text = String::new();
    let window = CreateWindowExW(0, wide("STATIC").as_ptr(), wide("").as_ptr(), 0, 0, 0, 10, 10, 0, 0, 0, 0);
    let whole = size_of::<Data<u16>>() as u32;
    let mut ask = |name: &str, action: u32, size: u32, id: u32, flags: u32, version: u32, window: u64| {
        // NIF_STATE mit NIS_HIDDEN
        let mut data: Data<u16> = zeroed();
        (data.size, data.window, data.id, data.flags, data.message) = (size, window as nt::Word, id, flags | 8, 0x8003);
        (data.state, data.mask, data.version) = (1, 1, version);
        SetLastError(77);
        let done = Shell_NotifyIconW(action, &data);
        text += &format!("{name}: {done} {:x}\n", GetLastError());
    };
    ask("ändern ohne Symbol", 1, whole, 1, 1, 0, window);
    ask("löschen ohne Symbol", 2, whole, 1, 0, 0, window);
    ask("Version ohne Symbol", 4, whole, 1, 0, 4, window);
    ask("anlegen ohne Fenster", 0, whole, 1, 1, 0, 0);
    ask("anlegen mit falschem Fenster", 0, whole, 1, 1, 0, 0x777_7777);
    ask("anlegen", 0, whole, 1, 1, 0, window);
    ask("noch einmal anlegen", 0, whole, 1, 1, 0, window);
    ask("ändern", 1, whole, 1, 1, 0, window);
    ask("andere Nummer ändern", 1, whole, 2, 1, 0, window);
    for version in [0, 3, 4, 5, 2] {
        ask(&format!("Version {version}"), 4, whole, 1, 0, version, window);
    }
    ask("Aktion 9", 9, whole, 1, 0, 0, window);
    for (name, size) in [("0", 0), ("7", 7), ("von 95", offset_of!(Data<u16>, tip) + 128), ("von 2000", offset_of!(Data<u16>, guid)),
        ("von XP", offset_of!(Data<u16>, balloon)), ("5000", 5000)] {
        ask(&format!("Größe {name}"), 1, size as u32, 1, 1, 0, window);
    }
    let whole_which = size_of::<Which>();
    let places = [("mein", window, 1, 0, whole_which), ("fremde Nummer", window, 2, 0, whole_which), ("ohne Fenster", 0, 1, 0, whole_which),
        ("falsches Fenster", 0x777_7777, 1, 0, whole_which), ("unbekannte Kennung", 0, 0, 0x4e79_7531, whole_which), ("Größe 0", window, 1, 0, 0),
        ("Größe 7", window, 1, 0, 7), ("zu groß", window, 1, 0, whole_which + 8)].map(|(name, window, id, guid, size)| format!("Platz {name}: {}\n", place(window, id, guid, size)));
    ask("leerer Hinweis", 1, whole, 1, 0x10, 0, window);
    ask("löschen", 2, whole, 1, 0, 0, window);
    ask("noch einmal löschen", 2, whole, 1, 0, 0, window);
    // Dasselbe mit der Fassung für alte Programme
    let mut data: Data<u8> = zeroed();
    (data.size, data.window, data.id, data.flags, data.state, data.mask) = (size_of::<Data<u8>>() as u32, window as nt::Word, 5, 9, 1, 1);
    let old = [1, 0, 0, 1, 2, 2].map(|action| Shell_NotifyIconA(action, &data));
    DestroyWindow(window);
    text += &format!("alt {old:?}\n");
    text += &places.concat();
    text += &format!("Platz gelöscht: {}\n", place(window, 1, 0, whole_which));
    text
}
