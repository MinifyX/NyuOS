// SPDX-License-Identifier: GPL-2.0-or-later
//! uxtheme ohne Design: Farben und Schriften sind dann die des Systems. Wer danach fragt, hat user32 längst geladen.
use core::{mem::transmute, ptr::null};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetModuleHandleW(name: *const u16) -> u64;
    pub fn GetProcAddress(module: u64, name: *const u8) -> *const u8;
}
/// Funktion aus `user32`, wenn der Prozess es geladen hat
pub unsafe fn find(name: &core::ffi::CStr) -> *const u8 {
    let library = "user32.dll\0".encode_utf16().collect::<alloc::vec::Vec<_>>();
    match GetModuleHandleW(library.as_ptr()) {
        0 => null(),
        module => GetProcAddress(module, name.as_ptr().cast()),
    }
}
/// Glas über das ganze Fenster (Ränder mit -1), so machen Browser ihre Menüs durchsichtig. Nur ein Streifen am Rand geht nicht, denn den
/// Rahmen setzt der Kernel deckend davor.
#[bridge::export]
pub unsafe extern "system" fn DwmExtendFrameIntoClientArea(window: u64, borders: *const [i32; 4]) -> u32 {
    let Some(borders) = borders.as_ref() else { return 0x8007_0057 };
    let (all, none) = (borders.iter().any(|&side| side < 0), *borders == [0; 4]);
    let found = find(c"NyuSetGlass");
    if found.is_null() || !all && !none {
        return crate::NO_COMPOSITION;
    }
    match transmute::<*const u8, unsafe extern "system" fn(nt::Word, i32) -> u32>(found)(window as nt::Word, all.into()) {
        0 => 0,
        1400 => 0x8007_0006, // E_HANDLE
        _ => crate::NO_COMPOSITION,
    }
}
#[bridge::export]
pub unsafe extern "system" fn GetThemeSysColor(_theme: u64, index: i32) -> u32 {
    let found = find(c"GetSysColor");
    if found.is_null() { 0 } else { transmute::<*const u8, unsafe extern "system" fn(i32) -> u32>(found)(index) }
}
#[bridge::export]
pub unsafe extern "system" fn GetThemeSysFont(_theme: u64, which: i32, font: *mut [u8; 92]) -> u32 {
    const INVALID: u32 = 0x8007_0057;
    const NONCLIENTMETRICS: u32 = 0x29;
    // Stellen in NONCLIENTMETRICSW: Titel, kleiner Titel, Menü, Statuszeile, Meldung
    let place = match which {
        801 => 24,
        802 => 124,
        803 => 224,
        804 => 316,
        805 | 806 => 408,
        807 => return 0, // ohne etwas hineinzuschreiben, wie Windows
        _ => return INVALID,
    };
    let found = find(c"SystemParametersInfoW");
    let mut all = [0u32; 126];
    all[0] = 504;
    if font.is_null() || found.is_null()
        || transmute::<*const u8, unsafe extern "system" fn(u32, u32, *mut u32, u32) -> i32>(found)(NONCLIENTMETRICS, 504, all.as_mut_ptr(), 0) == 0 {
        return INVALID;
    }
    font.write(all.as_ptr().cast::<u8>().add(place).cast::<[u8; 92]>().read_unaligned());
    0
}
/// Was ein Programm mit Designs zeichnen will. Voreingestellt sind Rahmen und Bedienelemente, gemessen an Windows.
static WANTED: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(3);
#[bridge::export]
pub unsafe extern "system" fn GetThemeAppProperties() -> u32 {
    WANTED.load(core::sync::atomic::Ordering::Relaxed)
}
#[bridge::export]
pub unsafe extern "system" fn SetThemeAppProperties(wanted: u32) {
    WANTED.store(wanted, core::sync::atomic::Ordering::Relaxed);
}
