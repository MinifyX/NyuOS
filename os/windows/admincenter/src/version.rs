// SPDX-License-Identifier: GPL-2.0-or-later
//! Welche Fassung eines Programms auf dem Datenträger liegt. Gemerkt wird nur die letzte, gefragt wird beim Zeichnen immer dieselbe.
use alloc::{format, string::String, vec};
use client::Mutex;
use gui::wide;

#[bridge::import]
#[link(name = "version", kind = "raw-dylib")]
extern "system" {
    fn GetFileVersionInfoSizeW(file: *const u16, unused: *mut u32) -> u32;
    fn GetFileVersionInfoW(file: *const u16, unused: u32, size: u32, data: *mut u8) -> i32;
    fn VerQueryValueW(data: *const u8, name: *const u16, value: *mut *const u32, length: *mut u32) -> i32;
}
static LAST: Mutex<Option<(String, Option<String>)>> = Mutex::new(None);

pub fn of(path: &str) -> Option<String> {
    let mut last = LAST.lock();
    if last.as_ref().is_none_or(|known| known.0 != path) {
        *last = Some((path.into(), unsafe { read(path) }));
    }
    last.as_ref().and_then(|known| known.1.clone())
}
unsafe fn read(path: &str) -> Option<String> {
    let path = wide(path);
    let size = GetFileVersionInfoSizeW(path.as_ptr(), &mut 0);
    let mut data = vec![0u64; size as usize / 8 + 1];
    if size == 0 || GetFileVersionInfoW(path.as_ptr(), 0, size, data.as_mut_ptr().cast()) == 0 {
        return None;
    }
    // VS_FIXEDFILEINFO: Kennzeichen, Fassung des Aufbaus, dann die der Datei in zwei Zahlen
    let (mut value, mut length) = (core::ptr::null(), 0);
    if VerQueryValueW(data.as_ptr().cast(), wide("\\").as_ptr(), &mut value, &mut length) == 0 || length < 16 {
        return None;
    }
    let (high, low) = (value.add(2).read_unaligned(), value.add(3).read_unaligned());
    let mut text = format!("{}.{}.{}.{}", high >> 16, high & 0xffff, low >> 16, low & 0xffff);
    while text.ends_with(".0") && text.matches('.').count() > 1 {
        text.truncate(text.len() - 2);
    }
    Some(text)
}
