// SPDX-License-Identifier: GPL-2.0-or-later
//! Was der Benutzer gewählt hat, steht in seinem Teil der Registry.
use alloc::{string::String, vec::Vec};
use core::ptr::null_mut;
use gui::wide;

#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn RegGetValueW(key: u64, below: *const u16, name: *const u16, flags: u32, kind: *mut u32, data: *mut u8, size: *mut u32) -> u32;
    fn RegOpenKeyExW(parent: u64, name: *const u16, options: u32, access: u32, result: *mut nt::Word) -> u32;
    fn RegCloseKey(key: u64) -> u32;
    fn RegDeleteKeyValueW(key: u64, below: *const u16, name: *const u16) -> u32;
    fn RegEnumValueW(key: u64, index: u32, name: *mut u16, size: *mut u32, reserved: u64, kind: *mut u32, data: *mut u8, data_size: *mut u32) -> u32;
    fn RegSetKeyValueW(key: u64, below: *const u16, name: *const u16, kind: u32, data: *const u8, size: u32) -> u32;
}
const USER: u64 = 0xffff_ffff_8000_0001;

pub fn text(key: &str, name: &str) -> Option<String> {
    let mut text = [0u16; 1024];
    let mut size = 2 * text.len() as u32;
    let code = unsafe { RegGetValueW(USER, wide(key).as_ptr(), wide(name).as_ptr(), 2, null_mut(), text.as_mut_ptr().cast(), &mut size) };
    (code == 0).then(|| String::from_utf16_lossy(text.split(|&unit| unit == 0).next().unwrap_or(&[])))
}
/// Mehrere Texte unter einem Namen (REG_MULTI_SZ). Fehlen sie, sind es keine.
pub fn lines(key: &str, name: &str) -> Vec<String> {
    let (key, name, mut size) = (wide(key), wide(name), 0);
    // RRF_RT_REG_MULTI_SZ
    let get = |data: *mut u8, size: &mut u32| unsafe { RegGetValueW(USER, key.as_ptr(), name.as_ptr(), 0x20, null_mut(), data, size) };
    if get(null_mut(), &mut size) != 0 {
        return Vec::new();
    }
    // Zwischen den beiden Fragen kann etwas dazukommen.
    let mut text = alloc::vec![0u16; size as usize / 2 + 2048];
    size = 2 * text.len() as u32;
    if get(text.as_mut_ptr().cast(), &mut size) != 0 {
        return Vec::new();
    }
    text[..size as usize / 2].split(|&unit| unit == 0).filter(|line| !line.is_empty()).map(String::from_utf16_lossy).collect()
}
#[allow(dead_code)] // Das braucht nur der Dateimanager.
pub fn set_lines(key: &str, name: &str, lines: &[String]) -> bool {
    let value: Vec<u16> = lines.iter().flat_map(|line| line.encode_utf16().chain([0])).chain([0]).collect();
    unsafe { RegSetKeyValueW(USER, wide(key).as_ptr(), wide(name).as_ptr(), 7, value.as_ptr().cast(), 2 * value.len() as u32) == 0 }
}
pub fn set_text(key: &str, name: &str, value: &str) -> bool {
    let value = wide(value);
    unsafe { RegSetKeyValueW(USER, wide(key).as_ptr(), wide(name).as_ptr(), 1, value.as_ptr().cast(), 2 * value.len() as u32) == 0 }
}
#[allow(dead_code)] // Bytes braucht nur das Sperrbild.
/// Bytes, höchstens `most`. Ist es mehr oder etwas anderes, gilt es als nicht vorhanden.
pub fn bytes(key: &str, name: &str, most: usize) -> Option<Vec<u8>> {
    let (mut bytes, mut size) = (alloc::vec![0u8; most], most as u32);
    // RRF_RT_REG_BINARY
    let code = unsafe { RegGetValueW(USER, wide(key).as_ptr(), wide(name).as_ptr(), 0x8, null_mut(), bytes.as_mut_ptr(), &mut size) };
    bytes.truncate(size as usize);
    (code == 0).then_some(bytes)
}
#[allow(dead_code)]
pub fn set_bytes(key: &str, name: &str, bytes: &[u8]) -> bool {
    unsafe { RegSetKeyValueW(USER, wide(key).as_ptr(), wide(name).as_ptr(), 3, bytes.as_ptr(), bytes.len() as u32) == 0 }
}
pub fn number(key: &str, name: &str) -> Option<u32> {
    let (mut value, mut size) = (0u32, 4);
    // RRF_RT_REG_DWORD
    let code = unsafe { RegGetValueW(USER, wide(key).as_ptr(), wide(name).as_ptr(), 0x10, null_mut(), (&raw mut value).cast(), &mut size) };
    (code == 0).then_some(value)
}
pub fn set_number(key: &str, name: &str, value: u32) -> bool {
    unsafe { RegSetKeyValueW(USER, wide(key).as_ptr(), wide(name).as_ptr(), 4, (&raw const value).cast(), 4) == 0 }
}
pub fn remove(key: &str, name: &str) {
    unsafe { RegDeleteKeyValueW(USER, wide(key).as_ptr(), wide(name).as_ptr()) };
}
#[allow(dead_code)] // Das braucht nur der Dateimanager.
/// Alle Zahlen unter einem Schlüssel mit ihren Namen
pub fn numbers(key: &str) -> Vec<(String, u32)> {
    let (mut handle, mut all) = (0, Vec::new());
    unsafe {
        // KEY_QUERY_VALUE
        if RegOpenKeyExW(USER, wide(key).as_ptr(), 0, 1, &mut handle) != 0 {
            return all;
        }
        let handle = handle as u64;
        for index in 0.. {
            let (mut name, mut length, mut kind, mut value, mut size) = ([0u16; 1024], 1024, 0, 0u32, 4);
            match RegEnumValueW(handle, index, name.as_mut_ptr(), &mut length, 0, &mut kind, (&raw mut value).cast(), &mut size) {
                0 if kind == 4 => all.push((String::from_utf16_lossy(&name[..length as usize]), value)),
                0 | 234 => {} // ERROR_MORE_DATA: keine Zahl
                _ => break,
            }
        }
        RegCloseKey(handle);
    }
    all
}
