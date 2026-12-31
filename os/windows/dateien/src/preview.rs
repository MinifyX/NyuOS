// SPDX-License-Identifier: GPL-2.0-or-later
//! Vorschau für Bilder, Text und Dokumente. Fremde Dateien liest nicht das Fenster selbst, sondern ein eigener Prozess: `Dateien.exe
//! /vorschau`. Er bekommt nur die geöffnete Datei und eine Leitung für das Ergebnis. Stürzt er ab oder hängt er, bleibt das
//! Fenster davon unberührt.
use crate::{art::Kind, disk::spawn, fetch::*};
use alloc::{boxed::Box, string::String, vec, vec::Vec};
use client::kernel32::*;
use core::cell::RefCell;
use grafik::{jpeg, png};
use leseblatt::{doc::{Doc, Drawn, Picture}, view::View};
use ordner::{names, Path};

/// Eine Vorschau ist da (`Finished`).
pub const READY: u32 = 0x8003;
const MOST_BYTES: u64 = 128 << 20;
const MOST_SIDE: u32 = 16_384;
/// Größer als das ist kein Bild in der Vorschau.
const SCREEN: i32 = 4096;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetStdHandle(which: u32) -> u64;
}
/// Was es zu sehen gibt, oder in einem Satz, warum nicht
pub type Shown = Result<RefCell<View>, &'static str>;
pub struct Finished {
    pub path: Path,
    pub time: u64,
    pub shown: Shown,
    /// Wie groß ein Bild wirklich ist
    pub real: Option<(u32, u32)>,
}
const TOO_BIG: u32 = 1;
const LOCKED: u32 = 2;
const BROKEN: u32 = 3;
pub const NONE: &str = "Dafür gibt es noch keine Vorschau.";

/// Wofür es eine Vorschau gibt
pub fn possible(kind: Kind, path: &[u16]) -> bool {
    kind == Kind::Print && ending(path) == "pdf" || matches!(kind, Kind::Picture | Kind::Text | Kind::Code | Kind::Paper | Kind::Sheet | Kind::Slides)
}
/// Holt eine Vorschau, die in dieses Rechteck aus echten Punkten passt. Das Ergebnis kommt als `READY`, `first` sagt, für wen es ist.
pub fn ask(window: u64, first: u64, path: Path, time: u64, room: (i32, i32)) {
    spawn(Box::new(move || {
        let mut program = [0u16; 1024];
        let preview = unsafe {
            GetModuleFileNameW(0, program.as_mut_ptr(), 1023);
            let [across, down] = [room.0, room.1].map(|side| side.clamp(16, SCREEN) as u32);
            fetch_in(&program, &path, (across, down), true)
        };
        let mut real = None;
        let shown = match preview {
            Some(Preview::Picture { pixels, width, height, real: size }) => {
                real = Some(size);
                Ok(View::picture(Picture { width, height, pixels: pixels.into_iter().map(|pixel| pixel | 0xff00_0000).collect() }))
            }
            Some(Preview::Text(text)) => Ok(match ending(&path).as_str() {
                "md" => View::markdown(text),
                "csv" => View::doc(leseblatt::table(&text)),
                _ => View::text(&text),
            }),
            Some(Preview::Paper(data)) => leseblatt::unpack(&data).map(View::doc).ok_or("Die Datei ist beschädigt."),
            Some(Preview::Reason(TOO_BIG)) => Err("Die Datei ist zu groß für die Vorschau."),
            Some(Preview::Reason(LOCKED)) => Err("Die Datei hat ein Kennwort oder ein altes Format."),
            Some(Preview::Reason(BROKEN)) => Err("Die Datei ist beschädigt."),
            Some(_) => Err(NONE),
            None => Err("Die Datei lässt sich nicht öffnen."),
        };
        let finished = Box::into_raw(Box::new(Finished { path, time, shown: shown.map(RefCell::new), real }));
        unsafe {
            if gui::PostMessageW(window, READY, first, finished as i64) == 0 {
                drop(Box::from_raw(finished));
            }
        }
    }));
}
pub fn ending(path: &[u16]) -> String {
    let name = names::name(path);
    names::text(name.get(names::ending(name, false) + 1..).unwrap_or(&[])).to_lowercase()
}
/// Der andere Prozess. `room` ist die Seite des Quadrats, das Startmenü nennt Breite und Höhe wie `760x476`. Mit `+` dahinter kommen auch
/// Dokumente, mehr Text und der Grund, wenn etwas nicht geht.
pub unsafe fn serve(room: &str) -> u32 {
    let (file, target) = (GetStdHandle(-10i32 as u32), GetStdHandle(-11i32 as u32));
    let rich = room.ends_with('+');
    let room = room.trim_end_matches('+');
    let (across, down) = room.split_once('x').unwrap_or((room, room));
    let [across, down] = [across, down].map(|side| side.parse().unwrap_or(256u32).clamp(16, if rich { SCREEN as u32 } else { 1024 }));
    let (head, body) = match look(file, (across, down), rich) {
        Ok(answer) => answer,
        Err(reason) if rich => ([REASON, reason, 0, 0, 0], Vec::new()),
        Err(_) => return 1,
    };
    let head: Vec<u8> = head.into_iter().flat_map(u32::to_le_bytes).collect();
    if send(target, &head) && send(target, &body) { 0 } else { 1 }
}
unsafe fn send(target: u64, all: &[u8]) -> bool {
    let (mut at, mut count) = (0, 0);
    while at < all.len() {
        if WriteFile(target, all[at..].as_ptr(), (all.len() - at).min(1 << 16) as u32, &mut count, 0) == 0 || count == 0 {
            return false;
        }
        at += count as usize;
    }
    true
}
unsafe fn look(file: u64, (across, down): (u32, u32), rich: bool) -> Result<([u32; 5], Vec<u8>), u32> {
    let mut size = 0;
    if GetFileSizeEx(file, &mut size) == 0 {
        return Err(BROKEN);
    }
    let mut data = vec![0u8; size.min(if rich { LONG } else { TEXT } as u64) as usize];
    if !read_all(file, &mut data) {
        return Err(BROKEN);
    }
    let more = rich && (bilder::webp::is_webp(&data) || bilder::tiff::is_tiff(&data));
    let (picture, paper, printed) = (jpeg::is_jpeg(&data) || png::is_png(&data) || more, rich && data.starts_with(b"PK\x03\x04"), rich && pdfblatt::is_pdf(&data));
    // Wer nur kleine Bilder und Text kennt, bekommt keinen Quelltext einer PDF-Datei zu sehen.
    if !rich && pdfblatt::is_pdf(&data) {
        return Err(0);
    }
    // So beginnen die alten Formate von Office und alles, was mit einem Kennwort geschützt ist.
    if rich && data.starts_with(&[0xd0, 0xcf, 0x11, 0xe0]) {
        return Err(LOCKED);
    }
    if picture || paper || printed {
        if size > MOST_BYTES {
            return Err(TOO_BIG);
        }
        let start = data.len();
        data.try_reserve_exact(size as usize - start).map_err(|_| TOO_BIG)?;
        data.resize(size as usize, 0);
        if !read_all(file, &mut data[start..]) {
            return Err(BROKEN);
        }
    }
    if printed {
        let body = leseblatt::pack(&Doc::Drawn(pages(&data, (across, down))?));
        return Ok(([PAPER, body.len() as u32, 0, 0, 0], body));
    }
    if paper {
        let body = leseblatt::pack(&leseblatt::read(&data).ok_or(BROKEN)?);
        return Ok(([PAPER, body.len() as u32, 0, 0, 0], body));
    }
    if picture {
        let found = if jpeg::is_jpeg(&data) {
            jpeg::read_up_to(&data, MOST_SIDE)
        } else if png::is_png(&data) {
            png::read_up_to(&data, MOST_SIDE)
        } else if bilder::webp::is_webp(&data) {
            bilder::webp::read_up_to(&data, MOST_SIDE)
        } else {
            bilder::tiff::read_up_to(&data, MOST_SIDE).and_then(|found| jpeg::turned(found, bilder::tiff::orientation(&data)))
        }.ok_or(BROKEN)?;
        // Ganz hinein, kleine Bilder bleiben klein. Es zählt die Seite, an der es zuerst anstößt.
        let (wide, high) = (i64::from(found.width.max(1)), i64::from(found.height.max(1)));
        let (part, whole) = if wide * i64::from(down) > high * i64::from(across) { (across.into(), wide) } else { (down.into(), high) };
        let fit = |length: i32| (i64::from(length) * whole.min(part) / whole).max(1) as i32;
        let (width, height) = (fit(found.width), fit(found.height));
        let bytes: Vec<u8> = grafik::cover(&found, width, height).into_iter().flat_map(u32::to_le_bytes).collect();
        return Ok(([PICTURE, width as u32, height as u32, found.width as u32, found.height as u32], bytes));
    }
    let mut text = decode(&data).ok_or(0u32)?;
    if rich && size > LONG as u64 {
        text += "\n\n… Hier endet die Vorschau, die Datei geht weiter.";
    }
    Ok(([LETTERS, text.len() as u32, 0, 0, 0], text.into_bytes()))
}
/// So lange zeichnet es Seiten, die erste darf länger brauchen, beides in Millisekunden.
const DRAWS: u64 = 3000;
const FIRST: u64 = 9000;
/// So viele Punkte dürfen alle Seiten zusammen haben.
const DOTS: i64 = 24 << 20;

/// Zeichnet die ersten Seiten einer PDF-Datei, so viele in die Zeit passen.
fn pages(data: &[u8], (across, down): (u32, u32)) -> Result<Drawn, u32> {
    let start = unsafe { GetTickCount64() } as u64;
    let since = || unsafe { GetTickCount64() } as u64 - start;
    let paper = pdfblatt::Paper::open(data).map_err(|fault| if fault == pdfblatt::Fault::Locked { LOCKED } else { BROKEN })?;
    // Hohe Seiten bekommen ein schmales Fenster. Alle Seiten haben denselben Maßstab, die breiteste der ersten füllt es aus.
    let first = paper.size(0);
    let room = if first.1 > first.0 { across.min(down * 9 / 10) } else { across }.min(1600) as f32;
    let widest = (0..paper.count().min(50)).map(|at| paper.size(at).0).fold(1.0, f32::max);
    let (mut drawn, mut dots) = (Drawn { count: paper.count() as u32, pages: Vec::new() }, 0);
    for at in 0..paper.count() {
        let (wide, high) = paper.size(at);
        let side = |own: f32| (own * room / widest) as i32;
        let (width, height) = (side(wide).clamp(1, 4096), side(high).clamp(1, 8192));
        dots += i64::from(width) * i64::from(height);
        if at > 0 && (dots > DOTS || since() > DRAWS) {
            break;
        }
        let limit = if at == 0 { FIRST } else { DRAWS };
        let page = paper.draw(at, width, height, &mut || since() < limit).ok_or(BROKEN)?;
        // Eine halbe Seite hilft nur, wenn es sonst gar keine gäbe.
        if at > 0 && page.cut {
            break;
        }
        drawn.pages.push(Picture { width: page.width, height: page.height, pixels: page.pixels });
    }
    Ok(drawn)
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
