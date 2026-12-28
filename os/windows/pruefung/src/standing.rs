// SPDX-License-Identifier: GPL-2.0-or-later
//! Feste Handles für das eigene Token (`GetCurrentProcessToken` = -4, Thread = -5, was gerade gilt = -6), in den Headern von Windows
//! nur Zahlen. Läuft genauso auf echtem Windows, `standing.txt` ist von dort.
use alloc::{format, string::String};
use core::ptr::null;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CloseHandle(handle: u64) -> i32;
    fn DuplicateHandle(process: u64, handle: u64, target: u64, new: *mut u64, access: u32, inherit: i32, options: u32) -> i32;
    fn GetHandleInformation(handle: u64, flags: *mut u32) -> i32;
    fn WaitForSingleObject(handle: u64, time: u32) -> u32;
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn SetThreadToken(thread: *const u64, token: u64) -> i32;
    fn ImpersonateLoggedOnUser(token: u64) -> i32;
    fn ImpersonateSelf(level: u32) -> i32;
    fn RevertToSelf() -> i32;
    fn DuplicateToken(token: u64, level: u32, new: *mut u64) -> i32;
    fn DuplicateTokenEx(token: u64, access: u32, security: u64, level: u32, kind: u32, new: *mut u64) -> i32;
    fn CreateRestrictedToken(token: u64, flags: u32, deny: u32, denied: *const [nt::Word; 2], drop: u32, dropped: *const [u32; 3],
        limit: u32, limiting: *const [nt::Word; 2], new: *mut u64) -> i32;
    fn IsTokenRestricted(token: u64) -> i32;
    fn CheckTokenMembership(token: u64, sid: *const u8, member: *mut i32) -> i32;
    fn GetTokenInformation(token: u64, class: u32, data: *mut u8, size: u32, needed: *mut u32) -> i32;
    fn SetTokenInformation(token: u64, class: u32, data: *const u8, size: u32) -> i32;
    fn AdjustTokenPrivileges(token: u64, all_off: i32, new: *const u32, length: u32, old: *mut u32, needed: *mut u32) -> i32;
    fn AccessCheck(descriptor: *const u8, token: u64, access: u32, mapping: *const [u32; 4], privileges: *mut u8, length: *mut u32,
        granted: *mut u32, allowed: *mut i32) -> i32;
    fn ConvertStringSecurityDescriptorToSecurityDescriptorW(text: *const u16, revision: u32, result: *mut *mut u8, size: *mut u32) -> i32;
}
#[repr(align(8))]
struct Aligned([u8; 12]);
static EVERYONE: Aligned = Aligned([1, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0]);
const ME: u64 = u64::MAX;

macro_rules! result {
    ($call:expr) => {{
        SetLastError(0);
        if $call != 0 { String::from("ja") } else { format!("Fehler {}", GetLastError()) }
    }};
}
unsafe fn number(token: u64, class: u32) -> String {
    let (mut data, mut size) = ([0u64; 32], 0);
    let done = result!(GetTokenInformation(token, class, data.as_mut_ptr().cast(), 256, &mut size));
    if done == "ja" { format!("{:#x}", data[0] as u32) } else { done }
}
unsafe fn closed(token: u64) {
    if token != 0 {
        CloseHandle(token);
    }
}

pub unsafe fn run() -> String {
    let mut out = String::new();
    macro_rules! say {
        ($($text:tt)*) => {{ out.push_str(&format!($($text)*)); out.push('\n'); }};
    }
    let mut descriptor = core::ptr::null_mut();
    ConvertStringSecurityDescriptorToSecurityDescriptorW(crate::wide("O:WDG:WDD:(A;;1;;;WD)").as_ptr(), 1, &mut descriptor, core::ptr::null_mut());
    for acting in 0..4 {
        if acting > 0 {
            say!("Vertretung {acting}: {}", result!(ImpersonateSelf(acting)));
        }
        for token in [-4i64 as u64, -5i64 as u64, -6i64 as u64, -7i64 as u64] {
            say!("{}: Art {}, Vertretung {}", token as i64, number(token, 8), number(token, 9));
            let mut new = 0;
            say!("  verdoppeln {} {}", result!(DuplicateToken(token, 1, &mut new)), number(new, 9));
            closed(new);
            new = 0;
            say!("  als Haupttoken {}", result!(DuplicateTokenEx(token, 8, 0, 2, 1, &mut new)));
            closed(new);
            new = 0;
            say!("  einschränken {}", result!(CreateRestrictedToken(token, 1, 0, null(), 0, null(), 0, null(), &mut new)));
            closed(new);
            let mut member = 9;
            say!("  Mitglied {} {member}, eingeschränkt {}", result!(CheckTokenMembership(token, EVERYONE.0.as_ptr(), &mut member)), result!(IsTokenRestricted(token)));
            say!("  Sitzung setzen {}", result!(SetTokenInformation(token, 24, (&raw const member).cast(), 4)));
            say!("  Rechte ändern {}", result!(AdjustTokenPrivileges(token, 0, [1u32, 23, 0, 2].as_ptr(), 16, core::ptr::null_mut(), core::ptr::null_mut())));
            let (mut rights, mut size, mut granted, mut allowed) = ([0u32; 64], 256, 9, 9);
            let answer = result!(AccessCheck(descriptor, token, 1, &[1, 2, 4, 7], rights.as_mut_ptr().cast(), &mut size, &mut granted, &mut allowed));
            say!("  Zugriff prüfen {answer} {}", if answer == "ja" { format!("{granted} {allowed}") } else { String::new() });
            say!("  schließen {}", result!(CloseHandle(token)));
            new = 0;
            say!("  Handle verdoppeln {}", result!(DuplicateHandle(ME, token, ME, &mut new, 0, 0, 2)));
            closed(new);
            say!("  Merkmale {}, warten {:x}", result!(GetHandleInformation(token, &mut 0)), WaitForSingleObject(token, 0));
        }
        RevertToSelf();
    }
    // Wer sich gar nicht ausweist, bleibt auch so unbekannt.
    say!("ohne Ausweis: {}", result!(ImpersonateSelf(0)));
    for token in [-4i64 as u64, -5i64 as u64, -6i64 as u64] {
        let mut member = 9;
        say!("  {}: Art {}, Vertretung {}, Mitglied {}", token as i64, number(token, 8), number(token, 9), result!(CheckTokenMembership(token, EVERYONE.0.as_ptr(), &mut member)));
    }
    RevertToSelf();
    // Als Token zum Handeln
    for token in [-4i64 as u64, -5i64 as u64, -6i64 as u64] {
        say!("{} vertreten: {} {}", token as i64, result!(ImpersonateLoggedOnUser(token)), number(-5i64 as u64, 9));
        RevertToSelf();
        say!("  setzen: {}", result!(SetThreadToken(null(), token)));
        RevertToSelf();
    }
    out
}
