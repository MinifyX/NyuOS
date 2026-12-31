// SPDX-License-Identifier: GPL-2.0-or-later
//! Ein Token, das jemanden vertritt, in einen AppContainer stecken. Browser geben so eines dem ersten Thread ihres eingesperrten
//! Hilfsprozesses und ändern vorher, wer es öffnen darf. Läuft genauso auf echtem Windows, `disguise.txt` ist von dort.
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
    fn GetKernelObjectSecurity(handle: u64, parts: u32, descriptor: *mut u8, length: u32, needed: *mut u32) -> i32;
    fn SetKernelObjectSecurity(handle: u64, parts: u32, descriptor: *const u8) -> i32;
    fn GetSecurityDescriptorDacl(descriptor: *const u8, present: *mut i32, list: *mut *const u8, default: *mut i32) -> i32;
    fn SetSecurityDescriptorDacl(descriptor: *mut u8, present: i32, list: *const u8, default: i32) -> i32;
    fn InitializeSecurityDescriptor(descriptor: *mut u8, revision: u32) -> i32;
    fn EqualSid(one: *const u8, other: *const u8) -> i32;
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

/// Jeder Eintrag der Zugriffsliste: Art, Rechte und für wen
unsafe fn list(token: u64) -> String {
    let (mut whole, mut user) = ([0u64; 128], [0 as nt::Word; 32]);
    GetTokenInformation(token, 1, user.as_mut_ptr().cast(), size_of_val(&user) as u32, &mut 0);
    if GetKernelObjectSecurity(token, 4, whole.as_mut_ptr().cast(), 1024, &mut 0) == 0 {
        return format!("[{}]", GetLastError());
    }
    let (mut present, mut start, mut default) = (0, null(), 0);
    GetSecurityDescriptorDacl(whole.as_ptr().cast(), &mut present, &mut start, &mut default);
    if start.is_null() {
        return format!("[{present} keine]");
    }
    let mut out = String::from("[");
    let mut at = start.add(8);
    for _ in 0..start.add(4).cast::<u16>().read_unaligned() {
        let sid = at.add(8);
        let parts = sid.add(8).cast::<u32>();
        let who = match (sid.add(7).read(), parts.read_unaligned()) {
            _ if EqualSid(sid, user[0] as *const u8) != 0 => "Benutzer".into(),
            (5, 18) => "System".into(),
            (5, 5) => "Anmeldung".into(),
            (5, 32) => "Administratoren".into(),
            (15, 2) if EqualSid(sid, CONTAINER.as_ptr().cast()) != 0 => "Container".into(),
            (kind, first) => format!("{kind}-{first}"),
        };
        // Ob der Aufrufer Administrator ist, hängt davon ab, wer das hier startet.
        if who != "Administratoren" {
            out += &format!("({} {:x} {who})", at.read(), at.add(4).cast::<u32>().read_unaligned());
        }
        at = at.add(at.add(2).cast::<u16>().read_unaligned().into());
    }
    out + "]"
}
/// Setzt eine Liste. `None`: gar keine, dann darf jeder alles
unsafe fn set(token: u64, list: Option<&[u32]>) -> u32 {
    let mut own = [0u64; 5];
    InitializeSecurityDescriptor(own.as_mut_ptr().cast(), 1);
    SetSecurityDescriptorDacl(own.as_mut_ptr().cast(), 1, list.map_or(null(), |list| list.as_ptr().cast()), 0);
    if SetKernelObjectSecurity(token, 4, own.as_ptr().cast()) == 0 { GetLastError() } else { 0 }
}
/// Mit diesen Rechten das eigene Token öffnen
unsafe fn reopen() -> String {
    [8u32, 2, 0x80, 0x2_0000, 0x6_0000, 0x8_0000, 0xf_01ff, 0x8000_0000, 0x200_0000].iter().map(|&access| {
        let mut token = 0;
        let done = OpenProcessToken(u64::MAX, access, &mut token);
        let error = if done == 0 { GetLastError() } else { 0 };
        CloseHandle(token);
        format!(" {access:x}:{error}")
    }).collect()
}
unsafe fn guarded(own: u64) -> String {
    let mut acting = 0;
    DuplicateTokenEx(own, 0xf01ff, 0, 2, 2, &mut acting);
    let mut out = format!("Liste {} {}\n", list(own), list(acting));
    // Jeder: ansehen. Danach mit allgemeinen Rechten, dann niemand, dann ohne Liste
    let all = |mask: u32| [2 | 28 << 16, 1, 20 << 16, mask, 1 | 1 << 8, 0x0100_0000, 0];
    for (name, new) in [("ansehen", Some(&all(8)[..])), ("lesen", Some(&all(0x8000_0000)[..])), ("schreiben", Some(&all(0x4000_0000)[..])), ("niemand", Some(&[2 | 8 << 16, 0][..])), ("ohne", None)] {
        out += &format!("{name} {} {}{}\n", set(own, new), list(own), reopen());
    }
    let mut weak = 0;
    DuplicateTokenEx(own, 8, 0, 2, 2, &mut weak);
    out += &format!("nur ansehen: {} {}, danach neu {}\n", list(weak), set(weak, None), list(acting));
    CloseHandle(weak);
    CloseHandle(acting);
    out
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
        out += &format!(" {} {}\n", seen(new), list(new));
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
    // Zuletzt, denn danach gilt die geänderte Liste für diesen Prozess.
    out += &guarded(own);
    CloseHandle(own);
    out
}
