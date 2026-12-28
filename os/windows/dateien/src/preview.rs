// SPDX-License-Identifier: GPL-2.0-or-later
//! Vorschau für Bilder und Text. Fremde Dateien liest nicht das Fenster selbst, sondern ein eigener Prozess: `Dateien.exe
//! /vorschau`. Er bekommt nur die geöffnete Datei und eine Leitung für das Ergebnis. Stürzt er ab oder hängt er, bleibt das
//! Fenster davon unberührt.
use crate::{art::Kind, disk::spawn, fetch::*};
use alloc::{boxed::Box, string::String, vec, vec::Vec};
use client::kernel32::*;
use grafik::{jpeg, png};
use ordner::Path;

/// Eine Vorschau ist da (`Finished`).
pub const READY: u32 = 0x8003;
const MOST_BYTES: u64 = 128 << 20;
const MOST_SIDE: u32 = 16_384;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetStdHandle(which: u32) -> u64;
}
pub struct Finished {
    pub path: Path,
    pub time: u64,
    pub preview: Preview,
}
/// Wofür es eine Vorschau gibt
pub fn possible(kind: Kind) -> bool {
    matches!(kind, Kind::Picture | Kind::Text | Kind::Code)
}
/// Holt eine Vorschau, die in dieses Quadrat passt. Das Ergebnis kommt als `READY`.
pub fn ask(window: u64, path: Path, time: u64, side: u32) {
    spawn(Box::new(move || {
        let mut program = [0u16; 1024];
        let preview = unsafe {
            GetModuleFileNameW(0, program.as_mut_ptr(), 1023);
            fetch(&program, &path, side).unwrap_or(Preview::Nothing)
        };
        let finished = Box::into_raw(Box::new(Finished { path, time, preview }));
        unsafe {
            if gui::PostMessageW(window, READY, 0, finished as i64) == 0 {
                drop(Box::from_raw(finished));
            }
        }
    }));
}
/// Der andere Prozess. `room` ist die Seite des Quadrats, das Startmenü nennt Breite und Höhe wie `760x476`.
pub unsafe fn serve(room: &str) -> u32 {
    let (file, target) = (GetStdHandle(-10i32 as u32), GetStdHandle(-11i32 as u32));
    let (across, down) = room.split_once('x').unwrap_or((room, room));
    let [across, down] = [across, down].map(|side| side.parse().unwrap_or(256u32).clamp(16, 1024));
    let mut size = 0;
    if GetFileSizeEx(file, &mut size) == 0 {
        return 1;
    }
    let mut data = vec![0u8; size.min(TEXT as u64) as usize];
    if !read_all(file, &mut data) {
        return 1;
    }
    let picture = jpeg::is_jpeg(&data) || png::is_png(&data);
    let (head, body) = if picture {
        if size > MOST_BYTES {
            return 1;
        }
        let start = data.len();
        data.resize(size as usize, 0);
        if !read_all(file, &mut data[start..]) {
            return 1;
        }
        let Some(found) = (if jpeg::is_jpeg(&data) { jpeg::read_up_to(&data, MOST_SIDE) } else { png::read_up_to(&data, MOST_SIDE) }) else { return 1 };
        // Ganz hinein, kleine Bilder bleiben klein. Es zählt die Seite, an der es zuerst anstößt.
        let (wide, high) = (i64::from(found.width.max(1)), i64::from(found.height.max(1)));
        let (part, whole) = if wide * i64::from(down) > high * i64::from(across) { (across.into(), wide) } else { (down.into(), high) };
        let fit = |length: i32| (i64::from(length) * whole.min(part) / whole).max(1) as i32;
        let (width, height) = (fit(found.width), fit(found.height));
        let bytes: Vec<u8> = grafik::cover(&found, width, height).into_iter().flat_map(u32::to_le_bytes).collect();
        ([PICTURE, width as u32, height as u32, found.width as u32, found.height as u32], bytes)
    } else {
        let Some(text) = decode(&data) else { return 1 };
        ([LETTERS, text.len() as u32, 0, 0, 0], text.into_bytes())
    };
    let all: Vec<u8> = head.into_iter().flat_map(u32::to_le_bytes).chain(body).collect();
    let (mut at, mut count) = (0, 0);
    while at < all.len() {
        if WriteFile(target, all[at..].as_ptr(), (all.len() - at).min(1 << 16) as u32, &mut count, 0) == 0 || count == 0 {
            return 1;
        }
        at += count as usize;
    }
    0
}
/// Text aus dem Anfang einer Datei: UTF-8, UTF-16 mit Kennung, sonst Windows-1252. Mit einer 0 darin ist es keiner.
fn decode(data: &[u8]) -> Option<String> {
    let pairs = |data: &[u8], order: fn([u8; 2]) -> u16| {
        char::decode_utf16(data.chunks_exact(2).map(|two| order([two[0], two[1]]))).map(|c| c.unwrap_or('\u{fffd}')).collect::<String>()
    };
    let text = match data {
        [0xff, 0xfe, rest @ ..] => pairs(rest, u16::from_le_bytes),
        [0xfe, 0xff, rest @ ..] => pairs(rest, u16::from_be_bytes),
        _ if data.contains(&0) => return None,
        _ => {
            let data = data.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(data);
            match core::str::from_utf8(data) {
                Ok(text) => text.into(),
                // Am Ende kann ein Zeichen durchgeschnitten sein.
                Err(error) if error.error_len().is_none() => String::from_utf8_lossy(&data[..error.valid_up_to()]).into_owned(),
                Err(_) => data.iter().map(|&byte| if (0x80..0xa0).contains(&byte) { WESTERN[usize::from(byte - 0x80)] } else { byte.into() }).collect(),
            }
        }
    };
    Some(text.chars().filter(|&c| c == '\n' || c == '\t' || c >= ' ').collect())
}
/// Die 32 Stellen, an denen Windows-1252 von Latin-1 abweicht
const WESTERN: [char; 32] = ['€', '\u{fffd}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{fffd}', 'Ž', '\u{fffd}', '\u{fffd}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™',
    'š', '›', 'œ', '\u{fffd}', 'ž', 'Ÿ'];
