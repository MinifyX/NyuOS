// SPDX-License-Identifier: GPL-2.0-or-later
//! Weitere Steuerelemente: Baum, Liste, Leisten, Karteireiter, Eigenschaftsseiten
#![no_std]
#![allow(non_snake_case, clippy::missing_safety_doc)]
extern crate alloc;

mod calendar;
mod combo;
mod common;
mod date;
mod drag;
mod entries;
mod field;
mod film;
mod header;
mod images;
mod link;
mod list;
mod pager;
mod rebar;
mod sheet;
mod slider;
mod small;
mod status;
mod subclass;
mod tabs;
mod task;
mod tips;
mod toolbar;
mod tree;

use gui::{wide, Class, LoadCursorW, Proc, RegisterClassExW};

unsafe fn register(name: &str, proc: Proc, module: u64) {
    let name = wide(name);
    let cursor = LoadCursorW(0, 32512 as *const u16);
    // Hinweise sind wie aufgeklappte Listen kleine Fenster für kurze Zeit (CS_SAVEBITS).
    let style = if proc as usize == tips::proc as *const () as usize { 0x4800 } else { 0x4008 };
    RegisterClassExW(&Class { size: 80, style, proc, class_extra: 0, window_extra: 0, instance: module as nt::Word, icon: 0,
        cursor: cursor as nt::Word, background: 0, menu: core::ptr::null(), name: name.as_ptr(), small_icon: 0 });
}
#[bridge::export]
unsafe extern "system" fn library_entry(module: u64, reason: u32, _reserved: u64) -> i32 {
    if reason == 1 {
        for (name, proc) in [("SysTreeView32", tree::proc as Proc), ("SysListView32", list::proc), ("SysHeader32", header::proc),
            ("ToolbarWindow32", toolbar::proc),
            ("msctls_statusbar32", status::proc), ("msctls_progress32", small::progress), ("msctls_updown32", small::up_down),
            ("SysTabControl32", tabs::proc), ("ComboBoxEx32", combo::proc),
            ("ReBarWindow32", rebar::proc), ("msctls_trackbar32", slider::proc), ("tooltips_class32", tips::proc),
            ("SysLink", link::proc), ("SysMonthCal32", calendar::proc), ("SysDateTimePick32", date::proc),
            ("SysIPAddress32", entries::ip), ("msctls_hotkey32", entries::hotkey),
            ("SysPager", pager::proc), (pager::BUTTON_CLASS, pager::button), ("SysAnimate32", film::proc)] {
            register(name, proc, module);
        }
    }
    1
}
/// Die Klassen sind schon seit dem Laden da. Programme holen diese Funktion oft über ihre Nummer 17.
#[bridge::export]
pub extern "system" fn InitCommonControls() {}
/// Listen samt Kopfzeile, Baum, Reiter, Drehfeld, Fortschritt, Auswahlfeld mit Bildern, Sammelleiste,
/// Leisten samt Hinweisen und Reglern, eingebaute Klassen, Verweise,
/// Kalender und Datumsfeld, IP-Adresse, Tastenkürzel, Blättern, kleine Filme
const THERE: u32 = 0x8000 | 0x100 | 0x800 | 0x40 | 0x1 | 0x2 | 0x8 | 0x10 | 0x20 | 0x200 | 0x400 | 0x4000 | 0x4 | 0x1000 | 0x80;
/// Meldet nur Erfolg, wenn es alles Verlangte gibt.
#[bridge::export]
pub unsafe extern "system" fn InitCommonControlsEx(wanted: *const [u32; 2]) -> i32 {
    i32::from((*wanted)[0] == 8 && (*wanted)[1] & !THERE == 0)
}
/// Bei Windows gleich der Fassung in user32
#[bridge::export]
pub unsafe extern "system" fn _TrackMouseEvent(track: *const gui::Track) -> i32 {
    gui::TrackMouseEvent(track)
}
/// Programme fragen so, was sie benutzen dürfen: die Fassung 5.82, die ohne Manifest gilt.
#[bridge::export]
pub unsafe extern "system" fn DllGetVersion(info: *mut [u32; 5]) -> i32 {
    let size = info.cast::<u32>().read();
    if size < 20 {
        return 0x8007_0057_u32 as i32;
    }
    info.write([size, 5, 82, 0, 2]);
    0
}

/// Farbe der wichtigsten Aktion, der Benutzer kann sie ändern.
fn accent() -> u32 {
    gui::color(unsafe { gui::GetSysColor(13) }) // tauscht Rot und Blau zurück
}
