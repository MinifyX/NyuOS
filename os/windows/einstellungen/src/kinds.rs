// SPDX-License-Identifier: GPL-2.0-or-later
//! Welches Programm eine Dateiart öffnet. Gewählt wird im selben Dialog wie bei „Öffnen mit“.
use alloc::vec::Vec;

#[bridge::import]
#[link(name = "shell32", kind = "raw-dylib")]
extern "system" {
    fn SHOpenWithDialog(owner: u64, given: *const OpenAs) -> i32;
}
/// OPENASINFO
#[repr(C)]
struct OpenAs {
    file: *const u16,
    class: *const u16,
    flags: u32,
}

pub unsafe fn change(window: u64, ending: &[u16], usual: bool) -> Result<(), &'static str> {
    if usual {
        return if assoc::choose(ending, None) { Ok(()) } else { Err("Das ließ sich nicht zurücksetzen.") };
    }
    let name: Vec<u16> = ending.iter().copied().chain([0]).collect();
    // OAIF_REGISTER_EXT und OAIF_FORCE_REGISTRATION: Das Häkchen ist gesetzt und bleibt es.
    match SHOpenWithDialog(window, &OpenAs { file: name.as_ptr(), class: core::ptr::null(), flags: 2 | 8 }) as u32 {
        0 | 0x8007_04c7 => Ok(()), // geändert oder abgebrochen
        _ => Err("Das ließ sich nicht ändern."),
    }
}
