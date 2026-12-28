// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Zugriffsliste eines Tokens für neue Objekte (`TokenDefaultDacl`). Die Sandbox der Browser setzt sie, bevor sie etwas startet.
//! Dazu die Statistik und die Kennung der Anmeldung, die sie vorher abfragt. Läuft genauso auf echtem Windows, die Zeilen sind dort dieselben.
use alloc::{format, string::String, vec, vec::Vec};
use core::ptr::null;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CloseHandle(handle: u64) -> i32;
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn OpenProcessToken(process: u64, access: u32, token: *mut u64) -> i32;
    fn DuplicateTokenEx(token: u64, access: u32, security: u64, level: u32, kind: u32, new: *mut u64) -> i32;
    fn CreateRestrictedToken(token: u64, flags: u32, deny: u32, denied: *const [nt::Word; 2], drop: u32, dropped: *const [u32; 3],
        limit: u32, limiting: *const [nt::Word; 2], new: *mut u64) -> i32;
    fn GetTokenInformation(token: u64, class: u32, data: *mut u8, size: u32, needed: *mut u32) -> i32;
    fn SetTokenInformation(token: u64, class: u32, data: *const u8, size: u32) -> i32;
}
const ALL: u32 = 0xf_01ff;
const LIST: u32 = 6;
const POINTER: u32 = size_of::<nt::Word>() as u32;

static mut SEEN: String = String::new();
macro_rules! say {
    ($($text:tt)*) => {{
        let line = format!($($text)*);
        let seen = &mut *&raw mut SEEN;
        seen.push_str(&line);
        seen.push('\n');
    }};
}
macro_rules! result {
    ($call:expr) => {{
        SetLastError(0);
        if $call != 0 { String::from("ja") } else { format!("Fehler {}", GetLastError()) }
    }};
}
unsafe fn set(token: u64, list: *const u32, size: u32) -> String {
    let info = [list as nt::Word, 0];
    result!(SetTokenInformation(token, LIST, info.as_ptr().cast(), size))
}
/// Größe hinter dem Zeiger, dann die Liste in Wörtern
unsafe fn show(token: u64) -> String {
    let (mut data, mut size) = ([0 as nt::Word; 256], 0);
    let empty = result!(GetTokenInformation(token, LIST, core::ptr::null_mut(), 0, &mut size));
    let needed = size - POINTER;
    let answer = result!(GetTokenInformation(token, LIST, data.as_mut_ptr().cast(), size_of_val(&data) as u32, &mut size));
    if answer != "ja" || data[0] == 0 {
        return format!("{empty}, {needed}, {answer}, keine Liste");
    }
    let at = data[0] as usize - data.as_ptr() as usize;
    let words = core::slice::from_raw_parts(data[0] as usize as *const u32, needed as usize / 4);
    format!("{empty}, {needed}, {answer}, {} {words:x?}", at == POINTER as usize)
}

unsafe fn statistics(token: u64) -> [u32; 14] {
    let (mut data, mut size) = ([0; 14], 0);
    let empty = result!(GetTokenInformation(token, 10, core::ptr::null_mut(), 0, &mut size));
    let answer = result!(GetTokenInformation(token, 10, data.as_mut_ptr().cast(), 56, &mut size));
    assert!(empty == "Fehler 122" && answer == "ja" && size == 56, "{empty} {answer} {size}");
    data
}
/// Merkmale, die Kennung ohne ihren letzten Teil und ob sie auch in den Gruppen steht
unsafe fn logon(token: u64) -> (String, Vec<u8>) {
    let (mut data, mut size) = ([0 as nt::Word; 32], 0);
    let answer = result!(GetTokenInformation(token, 28, data.as_mut_ptr().cast(), size_of_val(&data) as u32, &mut size));
    if answer != "ja" {
        return (answer, Vec::new());
    }
    let sid = core::slice::from_raw_parts(data[1] as usize as *const u8, 20);
    let mut groups = vec![0 as nt::Word; 2500];
    GetTokenInformation(token, 2, groups.as_mut_ptr().cast(), 10_000, &mut size);
    let inside = groups[1..].chunks(2).take(groups[0] as u32 as usize)
        .find(|group| core::slice::from_raw_parts(group[0] as usize as *const u8, 20) == sid).map(|group| group[1] as u32);
    (format!("{} {:#x} {:?} {inside:x?}", data[0] as u32, data[2] as u32, &sid[..12]), sid.into())
}
unsafe fn numbers(own: u64) {
    let (first, again) = (statistics(own), statistics(own));
    // Nummer, Anmeldung, Ablauf, Art, Stufe, Platz, freier Platz, Gruppen, Rechte, Nummer der Änderung
    say!("bleibt gleich: {}, läuft ab {:x?}, Art {}, Stufe {}, belegt {}", first == again, &first[4..6], first[6], first[7], first[8]);
    let mut groups = vec![0u32; 5000];
    let mut size = 0;
    GetTokenInformation(own, 2, groups.as_mut_ptr().cast(), 20_000, &mut size);
    say!("Gruppen stimmen: {}", groups[0] == first[10]);
    let mut copy = 0;
    DuplicateTokenEx(own, ALL, 0, 2, 2, &mut copy);
    let second = statistics(copy);
    say!("Kopie: gleiche Nummer {}, gleiche Anmeldung {}, Art {}, Stufe {}", first[..2] == second[..2], first[2..4] == second[2..4], second[6], second[7]);
    let empty = [2u32 | 8 << 16, 0];
    set(copy, empty.as_ptr(), POINTER);
    let changed = statistics(copy);
    say!("geändert: gleiche Nummer {}, gleiche Änderung {}", second[..2] == changed[..2], second[12..] == changed[12..]);
    let (text, sid) = logon(own);
    say!("Anmeldung: {text}");
    let one = [sid.as_ptr() as nt::Word, 0];
    let (mut denied, mut limited) = (0, 0);
    say!("verboten: {}", result!(CreateRestrictedToken(own, 0, 1, &one, 0, null(), 0, null(), &mut denied)));
    say!("  {}", logon(denied).0);
    say!("als Grenze: {}", result!(CreateRestrictedToken(own, 0, 0, null(), 0, null(), 1, &one, &mut limited)));
    say!("  {}", logon(limited).0);
    [copy, denied, limited].into_iter().for_each(|handle| { CloseHandle(handle); });
}

pub unsafe fn run() -> String {
    let mut own = 0;
    assert!(OpenProcessToken(u64::MAX, ALL, &mut own) != 0);
    numbers(own);
    let mut token = 0;
    assert!(CreateRestrictedToken(own, 0, 0, null(), 0, null(), 0, null(), &mut token) != 0);
    // Jeder darf alles, niemand die Rechte ändern, dahinter etwas Platz
    let list = [2u32 | 0x38 << 16, 2, 0x14_0000, 0x1000_0000, 0x101, 0x100_0000, 0, 0x14_0001, 0x4_0000, 0x101, 0x100_0000, 0, 0, 0];
    say!("setzen: {}", set(token, list.as_ptr(), POINTER));
    say!("  {}", show(token));
    let mut copy = 0;
    say!("verdoppelt: {}", result!(DuplicateTokenEx(token, ALL, 0, 2, 2, &mut copy)));
    say!("  {}", show(copy));
    let mut less = 0;
    say!("eingeschränkt: {}", result!(CreateRestrictedToken(token, 1, 0, null(), 0, null(), 0, null(), &mut less)));
    say!("  {}", show(less));

    let empty = [2u32 | 8 << 16, 0];
    say!("leere Liste: {}", set(token, empty.as_ptr(), POINTER));
    say!("  {}", show(token));
    say!("keine Liste: {}", set(token, null(), POINTER));
    say!("  {}", show(token));
    say!("die Kopie bleibt: {}", show(copy));

    set(token, empty.as_ptr(), POINTER);
    for (name, list) in [("zu klein", [2u32 | 4 << 16, 0]), ("falsche Fassung", [9 | 8 << 16, 0]), ("Einträge fehlen", [2 | 8 << 16, 1])] {
        say!("{name}: {}", set(token, list.as_ptr(), POINTER));
    }
    say!("falscher Zeiger: {}, zu kurz: {}", set(token, 16 as *const u32, POINTER), set(token, empty.as_ptr(), POINTER - 1));
    say!("  {}", show(token));
    let mut look = 0;
    DuplicateTokenEx(token, 8, 0, 2, 1, &mut look);
    say!("nur ansehen: {}", set(look, empty.as_ptr(), POINTER));
    [own, token, copy, less, look].into_iter().for_each(|handle| { CloseHandle(handle); });
    core::mem::take(&mut *&raw mut SEEN)
}
