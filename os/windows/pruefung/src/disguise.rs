// SPDX-License-Identifier: GPL-2.0-or-later
//! Ein Token, das jemanden vertritt, in einen AppContainer stecken. Browser geben so eines dem ersten Thread ihres eingesperrten
//! Hilfsprozesses. Läuft genauso auf echtem Windows, `disguise.txt` ist von dort.
use crate::wide;
use alloc::{format, string::{String, ToString}};
use core::ptr::null;

#[repr(C)]
struct Capabilities { sid: *const u8, list: *const nt::Word, count: u32, reserved: u32 }
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn OpenProcessToken(process: u64, access: u32, token: *mut u64) -> i32;
    fn OpenThreadToken(thread: u64, access: u32, own: i32, token: *mut u64) -> i32;
    fn SetThreadToken(thread: *const u64, token: u64) -> i32;
    fn DuplicateTokenEx(token: u64, access: u32, security: u64, level: u32, kind: u32, new: *mut u64) -> i32;
    fn GetTokenInformation(token: u64, class: u32, buffer: *mut u8, length: u32, needed: *mut u32) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CloseHandle(handle: u64) -> i32;
    fn GetLastError() -> u32;
    fn GetModuleHandleW(name: *const u16) -> u64;
    fn GetProcAddress(module: u64, name: *const u8) -> u64;
    fn CreateFileW(path: *const u16, access: u32, share: u32, security: u64, disposition: u32, flags: u32, template: u64) -> u64;
}
type Contain = unsafe extern "system" fn(nt::Word, *const Capabilities, *mut nt::Word) -> i32;

/// S-1-15-2 und sieben erfundene Teile
static CONTAINER: [u32; 10] = [1 | 8 << 8, 0x0f00_0000, 2, 11, 12, 13, 14, 15, 16, 17];
static OTHER: [u32; 10] = [1 | 8 << 8, 0x0f00_0000, 2, 21, 12, 13, 14, 15, 16, 17];
/// Die Fähigkeit internetClient
static ABILITY: [u32; 4] = [1 | 2 << 8, 0x0f00_0000, 3, 1];

unsafe fn number(token: u64, class: u32) -> String {
    let mut value = 0u32;
    match GetTokenInformation(token, class, (&raw mut value).cast(), 4, &mut 0) {
        0 => format!("[{}]", GetLastError()),
        _ => value.to_string(),
    }
}
/// Art, wie weit es vertritt, ob im Container, ob streng, und die Stufe
unsafe fn seen(token: u64) -> String {
    let mut label = [0 as nt::Word; 16];
    let level = if GetTokenInformation(token, 25, label.as_mut_ptr().cast(), size_of_val(&label) as u32, &mut 0) != 0 { (label[0] as *const u32).add(2).read() } else { 1 };
    format!("Art {}, vertritt {}, Container {}, streng {}, Stufe {level:x}", number(token, 8), number(token, 9), number(token, 29), number(token, 46))
}

pub unsafe fn run() -> String {
    let mut out = String::new();
    let contain: Contain = core::mem::transmute(GetProcAddress(GetModuleHandleW(wide("kernelbase.dll").as_ptr()), c"CreateAppContainerToken".as_ptr().cast()) as usize);
    let wanted = Capabilities { sid: CONTAINER.as_ptr().cast(), list: null(), count: 0, reserved: 0 };
    let mut own = 0;
    OpenProcessToken(u64::MAX, 0xf01ff, &mut own);
    for (kind, level) in [(1, 0), (1, 2), (2, 0), (2, 1), (2, 2), (2, 3)] {
        let mut from = 0;
        out += &format!("{kind} {level}: {}", DuplicateTokenEx(own, 0xf01ff, 0, level, kind, &mut from));
        let mut raw = 0;
        if contain(from as nt::Word, &wanted, &mut raw) == 0 {
            out += &format!(" Fehler {}\n", GetLastError());
            CloseHandle(from);
            continue;
        }
        let new = raw as u64;
        out += &format!(" {}\n", seen(new));
        let able = [ABILITY.as_ptr() as nt::Word, 4];
        let more = Capabilities { sid: CONTAINER.as_ptr().cast(), list: able.as_ptr(), count: 1, reserved: 0 };
        let other = Capabilities { sid: OTHER.as_ptr().cast(), ..wanted };
        for (name, wanted) in [("noch einmal", &wanted), ("mit mehr", &more), ("ein anderer", &other)] {
            let mut twice = 0;
            let done = contain(raw, wanted, &mut twice);
            out += &format!("  {name} {done} {}\n", if done == 0 { GetLastError().to_string() } else if twice == 0 { "nichts".into() } else { seen(twice as u64) });
            if done != 0 {
                CloseHandle(twice as u64);
            }
        }
        let done = SetThreadToken(null(), new);
        out += &format!("  vertreten {done} {}", if done == 0 { GetLastError() } else { 0 });
        if done != 0 {
            let mut now = 0;
            let done = OpenThreadToken(u64::MAX - 1, 8, 1, &mut now);
            out += &format!(", offen {done} {}", if done == 0 { GetLastError().to_string() } else { seen(now) });
            for access in [0x8000_0000u32, 0x4000_0000] {
                let file = CreateFileW(wide("C:\\Windows\\System32\\kernel32.dll").as_ptr(), access, 7, 0, 3, 0, 0);
                out += &format!(", {}", if file as u32 == u32::MAX { GetLastError() } else { 0 });
                CloseHandle(file);
            }
            SetThreadToken(null(), 0);
            CloseHandle(now);
        }
        out += "\n";
        CloseHandle(new);
        CloseHandle(from);
    }
    CloseHandle(own);
    out
}
