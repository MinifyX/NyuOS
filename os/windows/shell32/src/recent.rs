// SPDX-License-Identifier: GPL-2.0-or-later
//! Merkt sich, welche Dateien der Benutzer geöffnet hat, für „Zuletzt benutzt“ im Startmenü. Der Kernel liest es dort, siehe
//! `shell/memory.rs`. Je Zeile stehen Zeit und Pfad. Will der Benutzer das nicht, steht unter `SHOWN` eine 0 und die Liste ist leer.
use alloc::{format, vec, vec::Vec};

const USER: u64 = 0x8000_0001;
const KEY: &str = r"Software\NyuOS\Startmenü";
const NAME: &str = "Dateien";
const SHOWN: &str = "Zuletzt benutzt";
const LIST: u32 = 7; // REG_MULTI_SZ
const MOST: usize = 20;

#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn RegGetValueW(root: u64, path: *const u16, name: *const u16, flags: u32, kind: *mut u32, data: *mut u8, size: *mut u32) -> u32;
    fn RegDeleteKeyValueW(root: u64, path: *const u16, name: *const u16) -> u32;
    fn RegSetKeyValueW(root: u64, path: *const u16, name: *const u16, kind: u32, data: *const u8, size: u32) -> u32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetSystemTimeAsFileTime(time: *mut nt::Full);
}

/// Setzt `path` nach vorn. Klappt es nicht, fehlt es im Menü, mehr passiert nicht.
pub unsafe fn add(path: &[u16]) {
    let [key, name, shown] = [KEY, NAME, SHOWN].map(|text| text.encode_utf16().chain([0]).collect::<Vec<u16>>());
    let (mut wanted, mut size) = (1u32, 4);
    // RRF_RT_REG_DWORD
    if RegGetValueW(USER, key.as_ptr(), shown.as_ptr(), 0x10, core::ptr::null_mut(), (&raw mut wanted).cast(), &mut size) == 0 && wanted == 0 {
        RegDeleteKeyValueW(USER, key.as_ptr(), name.as_ptr());
        return;
    }
    // In Bytes, Platz für 20 lange Pfade
    let mut old = vec![0u16; MOST * 300];
    let mut size = 2 * old.len() as u32;
    if RegGetValueW(USER, key.as_ptr(), name.as_ptr(), 0x20, core::ptr::null_mut(), old.as_mut_ptr().cast(), &mut size) != 0 {
        size = 0;
    }
    let mut now = 0;
    GetSystemTimeAsFileTime(&mut now);
    let mut new: Vec<u16> = format!("{now}|").encode_utf16().chain(path.iter().copied()).chain([0]).collect();
    let same = |line: &[u16]| line.splitn(2, |&c| c == b'|'.into()).nth(1).is_none_or(|old| ordner::names::same(old, path));
    let lines = old[..size as usize / 2].split(|&c| c == 0).take_while(|line| !line.is_empty());
    lines.filter(|line| !same(line)).take(MOST - 1).for_each(|line| new.extend(line.iter().chain(&[0])));
    new.push(0);
    RegSetKeyValueW(USER, key.as_ptr(), name.as_ptr(), LIST, new.as_ptr().cast(), 2 * new.len() as u32);
}
