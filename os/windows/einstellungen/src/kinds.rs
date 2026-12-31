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

/// Von NyuOS, siehe `shell32/src/with.rs`: nur fragen und merken, liefert die Stelle in `assoc::applications` ab 1.
const HERE: u32 = 0x4000_0000;
/// Fragt für ein anderes Programm: „FLAGS PFAD“. Liefert die Stelle, 0 = abgebrochen.
pub unsafe fn ask(order: &str) -> u32 {
    let Some((flags, file)) = order.split_once(' ') else { return 0 };
    let Ok(flags) = flags.parse::<u32>() else { return 0 };
    let file: Vec<u16> = file.encode_utf16().chain([0]).collect();
    match SHOpenWithDialog(0, &OpenAs { file: file.as_ptr(), class: core::ptr::null(), flags: flags | HERE }) as u32 {
        0x8007_04c7 => 0,
        at => at, // Fehler sind riesige Zahlen, dort steht kein Programm.
    }
}
pub unsafe fn change(window: u64, ending: &[u16], usual: bool) -> Result<(), &'static str> {
    if usual {
        return if assoc::choose(ending, None) { Ok(()) } else { Err("Das ließ sich nicht zurücksetzen.") };
    }
    let name: Vec<u16> = ending.iter().copied().chain([0]).collect();
    // OAIF_REGISTER_EXT und OAIF_FORCE_REGISTRATION: Das Häkchen ist gesetzt und bleibt es.
    match SHOpenWithDialog(window, &OpenAs { file: name.as_ptr(), class: core::ptr::null(), flags: 2 | 8 | HERE }) as u32 {
        1..0x8000_0000 | 0x8007_04c7 => Ok(()), // geändert oder abgebrochen
        _ => Err("Das ließ sich nicht ändern."),
    }
}
