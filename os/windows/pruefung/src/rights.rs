// SPDX-License-Identifier: GPL-2.0-or-later
//! Programme mit Administratorrechten starten. Was der Benutzer auf der Karte antwortet, tut `selftest::windows`.
use crate::{api::*, assoc::open, wide};
use core::ptr::null;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: u64, disposition: u32, flags: u32, template: u64) -> u64;
}
const PROGRAM: &str = r"C:\Programme\pruefung.exe";
const NEEDS: &str = r"C:\Test\verlangt.exe";
const SECRET: &[u8] = b"NYU_GEERBT\0";

pub unsafe fn run(wanted: &str) {
    assert!(SetEnvironmentVariableA(SECRET.as_ptr(), c"1".as_ptr().cast()) != 0);
    match wanted {
        "nein" => assert!(open("runas", PROGRAM, "rechte-hoch", "") == Err(1223)),
        "ja" => assert!(open("runas", PROGRAM, "rechte-hoch", "") == Ok(47)),
        "verlangt" => {
            // Ohne die Shell fragt niemand, der Start scheitert nur.
            let (mut line, mut startup, mut result) = (wide(NEEDS), [0; 13], [0; 3]);
            startup[0] = 104;
            assert!(CreateProcessW(null(), line.as_mut_ptr(), 0, 0, 0, 0, 0, null(), &startup, &mut result) == 0 && GetLastError() == 740);
            assert!(open("", NEEDS, "", "") == Ok(48));
        }
        _ => panic!("{wanted}"),
    }
}
/// Mit Administratorrechten, aber ohne etwas vom Aufrufer
pub unsafe fn elevated() -> u32 {
    assert!(GetEnvironmentVariableA(SECRET.as_ptr(), core::ptr::null_mut(), 0) == 0, "Umgebung geerbt");
    let file = CreateFileW(wide(r"C:\Windows\rechte.txt").as_ptr(), 0x4001_0000, 0, 0, 2, 0x400_0000, 0); // weg beim Schließen
    assert!(file != u64::MAX, "Keine Administratorrechte");
    CloseHandle(file);
    47
}
