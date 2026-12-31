// SPDX-License-Identifier: GPL-2.0-or-later
//! Browser starten einen Hilfsprozess im Container und geben seinem ersten Thread für den Anfang ein anderes Token.
//! Hier steht, wie weit er es wirklich vertreten darf. Läuft genauso auf echtem Windows, `lent.txt` ist von dort.
use crate::wide;
use alloc::{format, string::String, vec::Vec};
use client::{Started, Startup, StartupMore};
use core::ptr::null;

#[repr(C)]
struct Capabilities { container: *const u8, list: *const [nt::Word; 2], count: u32, reserved: u32 }
#[bridge::import]
#[link(name = "userenv", kind = "raw-dylib")]
extern "system" {
    fn CreateAppContainerProfile(name: *const u16, title: *const u16, about: *const u16, list: *const [nt::Word; 2], count: u32, sid: *mut *mut u8) -> i32;
    fn DeleteAppContainerProfile(name: *const u16) -> i32;
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn OpenProcessToken(process: u64, access: u32, token: *mut u64) -> i32;
    fn OpenThreadToken(thread: u64, access: u32, own: i32, token: *mut u64) -> i32;
    fn SetThreadToken(thread: *const u64, token: u64) -> i32;
    fn DuplicateTokenEx(token: u64, access: u32, security: u64, level: u32, kind: u32, new: *mut u64) -> i32;
    fn CreateRestrictedToken(token: u64, flags: u32, deny: u32, denied: *const [nt::Word; 2], drop: u32, dropped: *const [u32; 3],
        limit: u32, limiting: *const [nt::Word; 2], new: *mut u64) -> i32;
    fn GetTokenInformation(token: u64, class: u32, buffer: *mut u8, length: u32, needed: *mut u32) -> i32;
    fn SetTokenInformation(token: u64, class: u32, data: *const u8, size: u32) -> i32;
    fn CreateProcessAsUserW(token: u64, name: *const u16, line: *mut u16, process: u64, thread: u64, inherit: i32, flags: u32,
        environment: u64, folder: *const u16, startup: *const Startup, result: *mut Started) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn InitializeProcThreadAttributeList(list: *mut nt::Word, count: u32, flags: u32, size: *mut u64) -> i32;
    fn UpdateProcThreadAttribute(list: *mut nt::Word, flags: u32, kind: u64, value: *const u8, size: u64, old: u64, old_size: u64) -> i32;
    fn GetModuleFileNameW(module: u64, name: *mut u16, size: u32) -> u32;
    fn TerminateProcess(process: u64, code: u32) -> i32;
    fn CloseHandle(handle: u64) -> i32;
    fn GetLastError() -> u32;
    fn GetModuleHandleW(name: *const u16) -> u64;
    fn GetProcAddress(module: u64, name: *const u8) -> u64;
}
type Contain = unsafe extern "system" fn(nt::Word, *const Capabilities, *mut nt::Word) -> i32;

/// Ohne Anmeldung startet Windows nichts in einem Container. Am Ende ist sie wieder weg.
const NAME: &str = "NyuOS.Pruefung.Geliehen";
static OTHER: [u32; 10] = [1 | 8 << 8, 0x0f00_0000, 2, 21, 12, 13, 14, 15, 16, 17];
/// internetClient
static ABILITY: [u32; 4] = [1 | 2 << 8, 0x0f00_0000, 3, 1];
/// Die Stufe, die auch der Container hat
static LOW: [u32; 3] = [1 | 1 << 8, 0x1000_0000, 0x1000];

unsafe fn start(token: u64, container: *const u8, inside: Option<bool>, strict: bool) -> Result<Started, u32> {
    let able = [ABILITY.as_ptr() as nt::Word, 4];
    let wanted = inside.map(|able_too| Capabilities { container, list: if able_too { able.as_ptr().cast() } else { null() }, count: able_too.into(), reserved: 0 });
    let (mut size, mut list, one) = (0, [0 as nt::Word; 64], 1u32);
    InitializeProcThreadAttributeList(core::ptr::null_mut(), 2, 0, &mut size);
    assert!(size as usize <= size_of_val(&list) && InitializeProcThreadAttributeList(list.as_mut_ptr(), 2, 0, &mut size) != 0);
    if let Some(wanted) = &wanted {
        assert!(UpdateProcThreadAttribute(list.as_mut_ptr(), 0, 0x2_0009, (&raw const *wanted).cast(), size_of::<Capabilities>() as u64, 0, 0) != 0);
    }
    if strict {
        assert!(UpdateProcThreadAttribute(list.as_mut_ptr(), 0, 0x2_000f, (&raw const one).cast(), 4, 0, 0) != 0);
    }
    let mut startup = StartupMore { base: Startup::EMPTY, list: list.as_ptr() as nt::Word };
    startup.base.size = size_of::<StartupMore>() as u32;
    let (mut own, mut result) = ([0u16; 300], Started::default());
    GetModuleFileNameW(0, own.as_mut_ptr(), 300);
    let mut line: Vec<u16> = wide("lent");
    // Angehalten: Es kommt gar nicht erst dazu, etwas zu tun.
    match CreateProcessAsUserW(token, own.as_ptr(), line.as_mut_ptr(), 0, 0, 0, 0x8_0004, 0, null(), &startup.base, &mut result) {
        0 => Err(GetLastError()),
        _ => Ok(result),
    }
}

pub unsafe fn run() -> String {
    let mut out = String::new();
    let contain: Contain = core::mem::transmute(GetProcAddress(GetModuleHandleW(wide("kernelbase.dll").as_ptr()), c"CreateAppContainerToken".as_ptr().cast()) as usize);
    let (mut whole, mut own) = (0, 0);
    OpenProcessToken(u64::MAX, 0xf01ff, &mut whole);
    // Ohne Privilegien, sonst dürfte ein Administrator jeden vertreten.
    CreateRestrictedToken(whole, 1, 0, null(), 0, null(), 0, null(), &mut own);
    let low = |token: u64| SetTokenInformation(token, 25, [LOW.as_ptr() as nt::Word, 0x20].as_ptr().cast(), size_of::<[nt::Word; 2]>() as u32);
    let (profile, mut home) = (wide(NAME), core::ptr::null_mut());
    let made = CreateAppContainerProfile(profile.as_ptr(), profile.as_ptr(), profile.as_ptr(), null(), 0, &mut home);
    assert!(made == 0, "Profil: {made:x}");
    let home = home.cast_const();
    let mut acting: Vec<(&str, u64)> = Vec::new();
    for (name, deep) in [("ohne Container", false), ("ohne Container, niedrig", true)] {
        let mut new = 0;
        DuplicateTokenEx(own, 0xf01ff, 0, 2, 2, &mut new);
        if deep {
            low(new);
        }
        acting.push((name, new));
    }
    for (name, sid, able) in [("derselbe", home, 0), ("derselbe mit Netz", home, 1), ("ein anderer", OTHER.as_ptr().cast(), 0)] {
        let list = [ABILITY.as_ptr() as nt::Word, 4];
        let (mut raw, mut new) = (0, 0);
        let done = contain(own as nt::Word, &Capabilities { container: sid, list: if able == 0 { null() } else { list.as_ptr().cast() }, count: able, reserved: 0 }, &mut raw);
        if done == 0 {
            out += &format!("{name}: {}\n", GetLastError());
        }
        DuplicateTokenEx(raw as u64, 0xf01ff, 0, 2, 2, &mut new);
        CloseHandle(raw as u64);
        acting.push((name, new));
    }
    for (name, inside, strict) in [("gewöhnlich", None, false), ("im Container", Some(false), false), ("mit Netz", Some(true), false), ("streng", Some(false), true), ("streng mit Netz", Some(true), true)] {
        for (what, token) in &acting {
            let child = match start(own, home, inside, strict) {
                Ok(child) => child,
                Err(error) => {
                    out += &format!("{name}: Fehler {error}\n");
                    break;
                }
            };
            let (process, thread) = (child.process as u64, child.thread as u64);
            let done = SetThreadToken(&thread, *token);
            out += &format!("{name}, {what}: {done} {}", if done == 0 { GetLastError() } else { 0 });
            let (mut now, mut level) = (0, 9u32);
            if OpenThreadToken(thread, 8, 1, &mut now) != 0 {
                GetTokenInformation(now, 9, (&raw mut level).cast(), 4, &mut 0);
                out += &format!(", vertritt {level}");
                CloseHandle(now);
            }
            out += "\n";
            TerminateProcess(process, 0);
            CloseHandle(process);
            CloseHandle(thread);
        }
    }
    acting.iter().for_each(|one| { CloseHandle(one.1); });
    CloseHandle(own);
    CloseHandle(whole);
    out + &format!("weg {}\n", DeleteAppContainerProfile(profile.as_ptr()))
}
