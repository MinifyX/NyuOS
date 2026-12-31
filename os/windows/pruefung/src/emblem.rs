// SPDX-License-Identifier: GPL-2.0-or-later
//! Eigene Symbole und Zeiger unter den Nummern, die auch die von Windows haben. UwUMail hat sein Symbol unter 32512.
//! Läuft genauso auf echtem Windows, `emblem.txt` ist von dort.
use crate::wide;
use alloc::{format, string::String, vec::Vec};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetTempPathW(size: u32, buffer: *mut u16) -> u32;
    fn GetModuleFileNameW(module: u64, name: *mut u16, size: u32) -> u32;
    fn CopyFileW(from: *const u16, to: *const u16, new: i32) -> i32;
    fn DeleteFileW(name: *const u16) -> i32;
    fn BeginUpdateResourceW(name: *const u16, delete: i32) -> u64;
    fn UpdateResourceW(update: u64, kind: *const u16, name: *const u16, language: u16, data: *const u8, size: u32) -> i32;
    fn EndUpdateResourceW(update: u64, discard: i32) -> i32;
    fn LoadLibraryExW(name: *const u16, file: u64, flags: u32) -> u64;
    fn FreeLibrary(module: u64) -> i32;
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn LoadIconW(module: u64, name: *const u16) -> u64;
    fn LoadCursorW(module: u64, name: *const u16) -> u64;
    fn LoadImageW(module: u64, name: *const u16, kind: u32, width: i32, height: i32, flags: u32) -> u64;
}
/// Ein 32 Punkte breites Bild und die Gruppe dazu, bei Zeigern steht davor, wo er zeigt
fn parts(cursor: bool) -> [Vec<u8>; 2] {
    let mut picture = Vec::new();
    if cursor {
        picture.extend([3u8, 0, 4, 0]);
    }
    [40u32, 32, 64, 1 | 32 << 16, 0, 0, 0, 0, 0, 0].iter().for_each(|value| picture.extend(value.to_le_bytes()));
    (0..32 * 32).for_each(|_| picture.extend(0xff12_3456u32.to_le_bytes()));
    picture.resize(picture.len() + 128, 0);
    let mut group = Vec::new();
    let sizes: [u16; 4] = if cursor { [32, 64, 1, 32] } else { [32 | 32 << 8, 0, 1, 32] };
    [0u16, if cursor { 2 } else { 1 }, 1].iter().chain(&sizes).for_each(|value| group.extend(value.to_le_bytes()));
    group.extend((picture.len() as u32).to_le_bytes());
    group.extend(77u16.to_le_bytes());
    [picture, group]
}

pub unsafe fn run() -> String {
    let (mut folder, mut own) = ([0u16; 300], [0u16; 300]);
    let length = GetTempPathW(300, folder.as_mut_ptr()) as usize;
    let name = wide(&format!("{}nyu-symbol.dll", String::from_utf16_lossy(&folder[..length])));
    GetModuleFileNameW(0, own.as_mut_ptr(), 300);
    let number = |value: usize| value as *const u16;
    let mut out = format!("kopiert {}", CopyFileW(own.as_ptr(), name.as_ptr(), 0));
    let update = BeginUpdateResourceW(name.as_ptr(), 1);
    // RT_CURSOR und RT_GROUP_CURSOR, RT_ICON und RT_GROUP_ICON
    for (cursor, one, all) in [(true, 1, 12), (false, 3, 14)] {
        let [picture, group] = parts(cursor);
        out += &format!(" {}", UpdateResourceW(update, number(one), number(77), 0, picture.as_ptr(), picture.len() as u32));
        for at in [32512, 5] {
            out += &format!(" {}", UpdateResourceW(update, number(all), number(at), 0, group.as_ptr(), group.len() as u32));
        }
    }
    out += &format!(" {}\n", EndUpdateResourceW(update, 0));
    let module = LoadLibraryExW(name.as_ptr(), 0, 2);
    let usual = [LoadIconW(0, number(32512)), LoadIconW(0, number(32513)), LoadCursorW(0, number(32512)), LoadCursorW(0, number(32513))];
    let mut tell = |what: &str, handle: u64| {
        let error = GetLastError();
        out += &format!("{what}: {}\n", if handle == 0 { format!("nichts {error}") } else if usual.contains(&handle) { "das übliche".into() } else { "das eigene".into() });
        SetLastError(0);
    };
    SetLastError(0);
    for at in [32512, 32513, 5, 6] {
        tell(&format!("Symbol {at}"), LoadIconW(module, number(at)));
        tell(&format!("Symbol als Bild {at}"), LoadImageW(module, number(at), 1, 16, 16, 0));
        tell(&format!("Zeiger {at}"), LoadCursorW(module, number(at)));
        tell(&format!("Zeiger als Bild {at}"), LoadImageW(module, number(at), 2, 0, 0, 0));
    }
    tell("Symbol ohne Datei", LoadIconW(0, number(5)));
    FreeLibrary(module);
    out + &format!("weg {}\n", DeleteFileW(name.as_ptr()))
}
