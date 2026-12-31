// SPDX-License-Identifier: GPL-2.0-or-later
//! Der Rahmen um die eigenen Programme: ein Fenster, das ganz selbst gezeichnet wird, dazu Dateien, Zwischenablage und Drucken. Läuft unter NyuOS
//! und unter Windows. Was es nur auf einem davon gibt, wird erst beim Start gesucht.
#![no_std]
#![allow(clippy::missing_safety_doc)]
extern crate alloc;
pub mod clip;
pub mod files;
pub mod float;
pub mod paper;
pub mod pin;
pub mod web;
pub mod window;

use base::text::slice;
use alloc::{format, string::String};
use client::kernel32::*;
use core::ptr::null_mut;
use grafik::Rect;
use gui::wide;

#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn RegGetValueW(key: u64, below: *const u16, name: *const u16, flags: u32, kind: *mut u32, data: *mut u8, size: *mut u32) -> u32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn LoadLibraryExW(name: *const u16, reserved: u64, flags: u32) -> u64;
}
type Draw = unsafe extern "system" fn(u64, *const Rect, *const u32, i32, i32);

unsafe fn find(module: &str, name: &core::ffi::CStr) -> u64 {
    let module = GetModuleHandleW(wide(module).as_ptr());
    GetProcAddress(module, name.as_ptr().cast())
}
/// Holt eine Funktion, die es nur auf manchen Systemen gibt. `T` ist ihr Typ.
pub unsafe fn optional<T: Copy>(module: &str, name: &core::ffi::CStr) -> Option<T> {
    let place = find(module, name) as usize;
    (place != 0).then(|| core::mem::transmute_copy::<usize, T>(&place))
}
/// Dasselbe aus einer Bibliothek, die vielleicht noch nicht geladen ist
pub unsafe fn library<T: Copy>(module: &str, name: &core::ffi::CStr) -> Option<T> {
    // LOAD_LIBRARY_SEARCH_SYSTEM32
    LoadLibraryExW(wide(module).as_ptr(), 0, 0x800);
    optional(module, name)
}
/// Wer zeichnet: NyuOS in jeder Feinheit des Bildschirms oder Windows Punkt für Punkt
#[derive(Clone, Copy)]
pub struct Host {
    draw: Option<Draw>,
    percent: Option<unsafe extern "system" fn(u64) -> i32>,
    /// Unter Windows misst das Fenster in echten Punkten, dann ist es entsprechend größer.
    dots: i32,
}
impl Host {
    pub unsafe fn new() -> Self {
        let new = Host { draw: optional("user32.dll", c"NyuDrawPixels").or(optional("gdi32.dll", c"NyuDrawPixels")),
            percent: optional("gdi32.dll", c"NyuPercent").or(optional("user32.dll", c"NyuPercent")), dots: 100 };
        if new.is_nyu() {
            return new;
        }
        // DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2
        if let Some(aware) = optional::<unsafe extern "system" fn(i64) -> i32>("user32.dll", c"SetProcessDpiAwarenessContext") {
            aware(-4);
        }
        let system = optional::<unsafe extern "system" fn() -> u32>("user32.dll", c"GetDpiForSystem");
        Host { dots: system.map_or(100, |system| system() as i32 * 100 / 96), ..new }
    }
    pub fn is_nyu(&self) -> bool {
        self.draw.is_some()
    }
    /// So viele Punkte des Fensters sind hundert im Entwurf.
    pub fn window_percent(&self) -> i32 {
        self.dots.clamp(100, 300)
    }
    /// So viele echte Punkte sind hundert des Fensters.
    pub unsafe fn percent(&self, dc: u64) -> i32 {
        match (self.percent, self.draw) {
            (Some(percent), Some(_)) => percent(dc).clamp(50, 400),
            _ => 100,
        }
    }
    pub unsafe fn draw(&self, dc: u64, area: &Rect, pixels: &[u32], width: i32, height: i32) -> bool {
        self.draw.map(|draw| draw(dc, area, pixels.as_ptr(), width, height)).is_some()
    }
}
/// Unter Windows gibt es nur hell und dunkel, und die eigenen Funktionen von NyuOS fehlen dort. Danach gilt es auch für `grafik::tone`.
pub unsafe fn is_dark() -> bool {
    if let (Some(join), Some(own)) = (optional::<unsafe extern "system" fn()>("user32.dll", c"NyuUseShade"), optional::<unsafe extern "system" fn() -> u32>("user32.dll", c"NyuShade")) {
        join();
        grafik::set_shade(own());
        return grafik::is_dark();
    }
    let (mut light, mut size) = (1u32, 4u32);
    // HKEY_CURRENT_USER, RRF_RT_REG_DWORD
    let failed = RegGetValueW(0x8000_0001, wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize").as_ptr(), wide("AppsUseLightTheme").as_ptr(), 0x10,
        null_mut(), (&raw mut light).cast(), &mut size);
    let dark = failed == 0 && light == 0;
    grafik::set_shade(if dark { grafik::shade::DARK } else { 0 });
    dark
}
/// Die Farbe des Benutzers, wenn er eine gewählt hat. Windows merkt sie sich mit Rot ganz hinten.
pub unsafe fn tint() -> Option<u32> {
    if let Some(own) = optional::<unsafe extern "system" fn() -> u32>("user32.dll", c"NyuTint") {
        return Some(own()).filter(|&tint| tint != 0).map(|tint| tint & 0xff_ffff);
    }
    let (mut color, mut size) = (0u32, 4u32);
    let failed = RegGetValueW(0x8000_0001, wide(r"Software\Microsoft\Windows\DWM").as_ptr(), wide("AccentColor").as_ptr(), 0x10, null_mut(), (&raw mut color).cast(), &mut size);
    (failed == 0).then(|| color.swap_bytes() >> 8)
}
pub unsafe fn variable(name: &str) -> String {
    let mut text = [0u16; 512];
    let length = GetEnvironmentVariableW(wide(name).as_ptr(), text.as_mut_ptr(), 512) as usize;
    String::from_utf16_lossy(&text[..if length < 512 { length } else { 0 }])
}
/// Eine Datei im selben Ordner wie dieses Programm
pub unsafe fn beside(name: &str) -> String {
    let mut path = [0u16; 512];
    GetModuleFileNameW(0, path.as_mut_ptr(), 511);
    let path = String::from_utf16_lossy(slice(path.as_ptr()));
    format!(r"{}\{name}", path.rsplit_once('\\').map_or("", |parts| parts.0))
}
