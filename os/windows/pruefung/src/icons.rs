// SPDX-License-Identifier: GPL-2.0-or-later
//! Symbole aus Dateien. Läuft genauso auf Windows.
use crate::{say, wide, Random};
use alloc::{format, string::String, vec, vec::Vec};
use core::ptr::null_mut;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetTempPathW(size: u32, buffer: *mut u16) -> u32;
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: u64, disposition: u32, flags: u32, template: u64) -> u64;
    fn ReadFile(file: u64, buffer: *mut u8, length: u32, count: *mut u32, overlapped: u64) -> i32;
    fn WriteFile(file: u64, buffer: *const u8, length: u32, count: *mut u32, overlapped: u64) -> i32;
    fn CloseHandle(handle: u64) -> i32;
    fn DeleteFileW(name: *const u16) -> i32;
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn PrivateExtractIconsW(file: *const u16, index: i32, width: i32, height: i32, icons: *mut nt::Word, numbers: *mut u32, count: u32, flags: u32) -> u32;
    fn GetIconInfo(icon: u64, info: *mut IconInfo) -> i32;
    fn DestroyIcon(icon: u64) -> i32;
    fn GetDC(window: u64) -> u64;
    fn ReleaseDC(window: u64, dc: u64) -> i32;
}
#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn GetObjectW(object: u64, size: i32, target: *mut u8) -> i32;
    fn CreateCompatibleDC(dc: u64) -> u64;
    fn SelectObject(dc: u64, object: u64) -> u64;
    fn GetPixel(dc: u64, x: i32, y: i32) -> u32;
    fn DeleteDC(dc: u64) -> i32;
    fn DeleteObject(object: u64) -> i32;
}
#[bridge::import]
#[link(name = "shell32", kind = "raw-dylib")]
extern "system" {
    fn ExtractIconExW(file: *const u16, index: i32, large: *mut nt::Word, small: *mut nt::Word, count: u32) -> u32;
    fn ExtractIconW(instance: u64, file: *const u16, index: i32) -> u64;
}

/// ICONINFO
#[repr(C)]
#[derive(Default)]
struct IconInfo {
    kind: i32,
    hot: [u32; 2],
    mask: nt::Word,
    color: nt::Word,
}
/// Breite und Farbe in der Mitte. Danach ist das Symbol weg.
unsafe fn look(icon: u64) -> (i32, u32) {
    let mut info = IconInfo::default();
    assert!(GetIconInfo(icon, &mut info) != 0);
    let (mask, color) = (info.mask, info.color);
    let mut bitmap = [0u8; 32];
    assert!(GetObjectW(client::sign(color), crate::api::PICTURE, bitmap.as_mut_ptr()) != 0);
    let width = i32::from_le_bytes(bitmap[4..8].try_into().unwrap());
    // BITMAP der Maske: ein Bit je Punkt, Zeilen auf gerade Längen
    let mut flat = [0u8; 32];
    assert!(GetObjectW(client::sign(mask), crate::api::PICTURE, flat.as_mut_ptr()) != 0);
    let field = |at: usize| i32::from_le_bytes(flat[at..at + 4].try_into().unwrap());
    assert_eq!((field(4), field(8), field(12), field(16)), (width, width, (width + 15) / 16 * 2, 1 | 1 << 16), "Maske eines Symbols");
    let screen = GetDC(0);
    let dc = CreateCompatibleDC(screen);
    let old = SelectObject(dc, client::sign(color));
    let pixel = GetPixel(dc, width / 2, width / 2);
    SelectObject(dc, old);
    DeleteDC(dc);
    ReleaseDC(0, screen);
    DeleteObject(client::sign(mask));
    DeleteObject(client::sign(color));
    DestroyIcon(icon);
    (width, pixel)
}
/// Ein einfarbiges Bild mit 32 Bit je Punkt, dahinter die leere Maske
fn picture(side: u32, color: u32) -> Vec<u8> {
    let mut out = Vec::new();
    [40, side, 2 * side, 1 | 32 << 16, 0, 0, 0, 0, 0, 0].iter().for_each(|value: &u32| out.extend(value.to_le_bytes()));
    (0..side * side).for_each(|_| out.extend((color | 0xff00_0000).to_le_bytes()));
    out.resize(out.len() + (side.div_ceil(32) * 4 * side) as usize, 0);
    out
}
fn ico(pictures: &[(u32, u32)]) -> Vec<u8> {
    let mut out = vec![0, 0, 1, 0, pictures.len() as u8, 0];
    let mut at = 6 + 16 * pictures.len() as u32;
    let all: Vec<_> = pictures.iter().map(|&(side, color)| picture(side, color)).collect();
    for (data, (side, _)) in all.iter().zip(pictures) {
        out.extend([*side as u8, *side as u8, 0, 0, 1, 0, 32, 0]);
        out.extend((data.len() as u32).to_le_bytes());
        out.extend(at.to_le_bytes());
        at += data.len() as u32;
    }
    all.iter().for_each(|data| out.extend(data));
    out
}
unsafe fn write(name: &[u16], bytes: &[u8]) {
    let file = CreateFileW(name.as_ptr(), 0x4000_0000, 0, 0, 2, 0, 0);
    let mut count = 0;
    assert!(file != u64::MAX && WriteFile(file, bytes.as_ptr(), bytes.len() as u32, &mut count, 0) != 0);
    CloseHandle(file);
}
/// Ein Programm mit eigenem Symbol: hier die Einstellungen, auf Windows der Editor
unsafe fn program() -> Vec<u16> {
    [r"C:\Programme\Einstellungen.exe", r"C:\Windows\regedit.exe"].map(wide).into_iter().find(|name| {
        let file = CreateFileW(name.as_ptr(), 0x8000_0000, 7, 0, 3, 0, 0);
        file != u64::MAX && CloseHandle(file) != 0
    }).expect("kein Programm mit Symbol")
}

pub unsafe fn run() {
    let mut folder = [0u16; 300];
    let length = GetTempPathW(300, folder.as_mut_ptr()) as usize;
    let name = wide(&format!("{}nyu-symbol.ico", String::from_utf16_lossy(&folder[..length])));
    write(&name, &ico(&[(16, 0x0000ff), (32, 0xff0000), (48, 0x00ff00)]));

    let count = |name: &[u16]| ExtractIconExW(name.as_ptr(), -1, null_mut(), null_mut(), 0);
    assert_eq!(count(&name), 1, "eine .ico zählt als ein Symbol");
    let (mut large, mut small) = (7, 7);
    let code = ExtractIconExW(name.as_ptr(), 0, &mut large, &mut small, 1);
    assert!(code > 0 && code <= 2 && large > 7 && small > 7, "Symbole aus der .ico: {code}");
    // COLORREF hat Rot unten.
    assert_eq!((look(client::sign(large)), look(client::sign(small))), ((32, 0x0000ff), (16, 0xff0000)), "je Größe das passende Bild");
    let (mut icon, mut number) = (0, 0);
    assert_eq!(PrivateExtractIconsW(name.as_ptr(), 0, 48, 48, &mut icon, &mut number, 1, 0), 1);
    assert_eq!(look(client::sign(icon)), (48, 0x00ff00));
    assert_eq!(PrivateExtractIconsW(name.as_ptr(), 0, 24, 24, &mut icon, &mut number, 1, 0), 1);
    assert_eq!(look(client::sign(icon)).0, 24, "sonst passend gemacht");

    let missing = wide(r"C:\gibt es nicht\nichts.exe");
    assert_eq!(PrivateExtractIconsW(missing.as_ptr(), 0, 32, 32, &mut icon, &mut number, 1, 0), u32::MAX);
    assert_eq!(ExtractIconW(0, missing.as_ptr(), 0), 0);
    assert_eq!((count(&missing), ExtractIconW(0, missing.as_ptr(), -1)), (0, 0), "Zahl ohne Datei");
    large = 7;
    assert_eq!((ExtractIconExW(missing.as_ptr(), 0, &mut large, null_mut(), 1), large), (u32::MAX, 0), "Symbol ohne Datei");
    write(&name, b"Das ist nur Text und kein Programm.");
    assert_eq!(count(&name), 0);
    large = 7;
    assert_eq!(ExtractIconExW(name.as_ptr(), 0, &mut large, null_mut(), 1), 0);
    assert_eq!(large, 0);

    let program = program();
    let all = count(&program);
    assert!((1..1000).contains(&all), "{all} Symbole im Programm");
    assert_eq!(ExtractIconW(0, program.as_ptr(), -1), all.into());
    large = 7;
    assert_eq!((ExtractIconExW(program.as_ptr(), -1, &mut large, null_mut(), 1), large), (all, 0), "-1 fragt nur nach der Zahl");
    assert!(ExtractIconExW(program.as_ptr(), 0, &mut large, &mut small, 1) > 0);
    assert_eq!((look(client::sign(large)).0, look(client::sign(small)).0), (32, 16));
    assert_eq!(ExtractIconExW(program.as_ptr(), all as i32 + 5, &mut large, null_mut(), 1), 0, "hinter dem letzten");
    say!("Symbole aus Dateien: OK");
    DeleteFileW(name.as_ptr());
}
/// Beschädigte Dateien liefern vielleicht nichts, mehr darf nicht passieren. Nur in NyuOS.
pub unsafe fn broken(random: &mut Random) {
    let mut folder = [0u16; 300];
    let length = GetTempPathW(300, folder.as_mut_ptr()) as usize;
    let name = wide(&format!("{}nyu-kaputt.bin", String::from_utf16_lossy(&folder[..length])));
    let mut original = vec![0u8; 1 << 20];
    let (file, mut count) = (CreateFileW(program().as_ptr(), 0x8000_0000, 7, 0, 3, 0, 0), 0);
    assert!(ReadFile(file, original.as_mut_ptr(), original.len() as u32, &mut count, 0) != 0);
    CloseHandle(file);
    original.truncate(count as usize);
    let header = u32::from_le_bytes(original[0x3c..0x40].try_into().unwrap()) as usize;
    let sections = header + 24 + usize::from(original[header + 20]) + 256 * usize::from(original[header + 21]);
    // Wo die Ressourcen in der Datei stehen, sagt der Abschnitt .rsrc.
    let start = (0..16).map(|i| sections + 40 * i).find(|&at| original[at..].starts_with(b".rsrc"))
        .map_or(0x400, |at| u32::from_le_bytes(original[at + 20..at + 24].try_into().unwrap()) as usize);
    for source in [original, ico(&[(16, 1), (32, 2)])] {
        let start = start.min(source.len() - 1);
        for _ in 0..60 {
            let mut bytes = source.clone();
            for _ in 0..1 + random.below(4) {
                let range = if random.below(3) == 0 { (0, 0x400) } else { (start, 0x300) };
                let at = (range.0 + random.below(range.1) as usize).min(bytes.len() - 1);
                bytes[at] = [0, 1, 0x7f, 0x80, 0xff, random.below(256) as u8][random.below(6) as usize];
            }
            if random.below(4) == 0 {
                bytes.truncate(random.below(bytes.len() as u64) as usize);
            }
            write(&name, &bytes);
            let (mut large, mut small) = ([0; 4], [0; 4]);
            ExtractIconExW(name.as_ptr(), random.below(3) as i32 - 1, large.as_mut_ptr(), small.as_mut_ptr(), 4);
            large.into_iter().chain(small).filter(|&icon| icon != 0).for_each(|icon| {
                DestroyIcon(client::sign(icon));
            });
        }
    }
    DeleteFileW(name.as_ptr());
    say!("Beschädigte Symbole: OK");
}
