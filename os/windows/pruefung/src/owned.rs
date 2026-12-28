// SPDX-License-Identifier: GPL-2.0-or-later
//! Welche Handles hat ein Prozess? Chrome schließt damit vor dem Einsperren, was übrig ist. Läuft genauso auf echtem Windows,
//! `owned.txt` ist von dort.
use alloc::{format, string::String, vec, vec::Vec};
use core::ptr::null_mut;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CloseHandle(handle: u64) -> i32;
    fn CreateEventW(security: u64, manual: i32, set: i32, name: *const u16) -> u64;
    fn OpenProcess(access: u32, inherit: i32, id: u32) -> u64;
    fn GetCurrentProcessId() -> u32;
}
#[bridge::import]
#[link(name = "ntdll", kind = "raw-dylib")]
extern "system" {
    fn NtQueryInformationProcess(process: u64, class: u32, buffer: *mut u8, length: u32, needed: *mut u32) -> i32;
}
const OWN: u64 = u64::MAX;
const LIST: u32 = 58;

unsafe fn list(process: u64, room: usize) -> (i32, u32, Vec<u32>) {
    let (mut data, mut needed) = (vec![0u32; room.max(1)], 7);
    let status = NtQueryInformationProcess(process, LIST, data.as_mut_ptr().cast(), 4 * room as u32, &mut needed);
    data.truncate(if status == 0 { needed as usize / 4 } else { 0 });
    (status, needed, data)
}
pub unsafe fn run() -> String {
    let mut out = String::new();
    macro_rules! say { ($($part:tt)*) => { { out += &format!($($part)*); out.push('\n'); } } }
    let event = CreateEventW(0, 1, 0, null_mut());
    let (status, needed, all) = list(OWN, 4000);
    say!("Liste {status:x}, genau so lang {}, dabei {}, aufsteigend {}", needed as usize == 4 * all.len() && !all.is_empty(),
        all.contains(&(event as u32)), all.is_sorted());
    say!("Vielfache von 4 {}, ohne 0 {}", all.iter().all(|handle| handle % 4 == 0), !all.contains(&0));
    CloseHandle(event);
    say!("geschlossen noch dabei {}", list(OWN, 4000).2.contains(&(event as u32)));
    for room in [0, 1] {
        let (status, needed, _) = list(OWN, room);
        say!("Platz für {room}: {status:x}, nötig {}", match needed { 7 => "unberührt", 0 => "0", 4 => "4", _ if needed as usize >= 4 * all.len() - 4 => "alles", _ => "weniger" });
    }
    let mut data = [0u8; 16000];
    let odd = NtQueryInformationProcess(OWN, LIST, data.as_mut_ptr().add(1), 15996, null_mut());
    say!("ungerade Adresse {odd:x}, Länge 15997: {:x}", NtQueryInformationProcess(OWN, LIST, data.as_mut_ptr(), 15997, null_mut()));
    for access in [0x400, 0x1000, 0x40, 0x440, 0x1040] {
        let process = OpenProcess(access, 0, GetCurrentProcessId());
        say!("Recht {access:x}: {:x}", list(process, 4000).0);
        CloseHandle(process);
    }
    say!("falsches Handle {:x}", list(0x7ffc, 4000).0);
    out
}
