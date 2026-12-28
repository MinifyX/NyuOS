// SPDX-License-Identifier: GPL-2.0-or-later
//! `LoadImage` mit LR_LOADFROMFILE: Bilder (.bmp), Symbole (.ico) und Mauszeiger (.cur)
use crate::{gdi::*, *};
use client::kernel32::{CloseHandle, CreateFileW, GetFileSizeEx, ReadFile};

/// LR_CREATEDIBSECTION: Das Bild behält sein Format.
pub const OWN_FORMAT: u32 = 0x2000;
/// Größer ist kein Bild, das Programme so laden.
const MOST: u64 = 256 << 20;

/// `None`: Die Datei ist nicht zu lesen, den Grund nennt `GetLastError`.
pub unsafe fn read(path: &[u16]) -> Option<Vec<u8>> {
    let path: Vec<u16> = path.iter().copied().chain([0]).collect();
    // GENERIC_READ, andere dürfen lesen, OPEN_EXISTING
    let file = CreateFileW(path.as_ptr(), 0x8000_0000, 1, 0, 3, 0, 0);
    if file == client::NO_HANDLE {
        return None;
    }
    let (mut size, mut count, mut data) = (0, 0, Vec::new());
    let mut good = GetFileSizeEx(file, &mut size) != 0 && u64::from(size) <= MOST && data.try_reserve_exact(size as usize).is_ok();
    if good {
        data.resize(size as usize, 0);
        good = ReadFile(file, data.as_mut_ptr(), size as u32, &mut count, 0) != 0 && count as usize == data.len();
    }
    CloseHandle(file);
    good.then_some(data)
}
fn word(data: &[u8], at: usize) -> Option<u32> {
    Some(u16::from_le_bytes(data.get(at..at + 2)?.try_into().ok()?).into())
}
fn long(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at.checked_add(4)?)?.try_into().ok()?))
}
/// Kopf samt Masken und Farbtafel, wie `gdi32` ihn liest, dazu die Punkte. Alle Längen sind geprüft.
fn parse(data: &[u8]) -> Option<(Vec<u32>, &[u8])> {
    if data.get(..2)? != b"BM" {
        return None;
    }
    let (size, mut from) = (long(data, 14)? as usize, 14 + long(data, 14)? as usize);
    let mut info: Vec<u32>;
    let entry = if size == 12 {
        // Alter Kopf mit kurzen Zahlen, die Farben darin haben nur drei Bytes.
        info = alloc::vec![40, word(data, 18)?, i32::from(word(data, 20)? as u16 as i16) as u32, 1 | word(data, 24)? << 16, 0, 0, 0, 0, 0, 0];
        3
    } else {
        if !(40..=1024).contains(&size) || size % 4 != 0 {
            return None;
        }
        info = (0..size / 4).map(|at| long(data, 14 + 4 * at)).collect::<Option<_>>()?;
        4
    };
    let (depth, packed) = (info[3] >> 16, info[4]);
    // Beim kurzen Kopf stehen die Masken dahinter, sonst darin.
    if packed == 3 && size == 40 {
        for _ in 0..3 {
            info.push(long(data, from)?);
            from += 4;
        }
    }
    if matches!(depth, 1 | 4 | 8) {
        let count = if info[8] == 0 { 1 << depth } else { info[8].min(1 << depth) } as usize;
        // Was in der Datei fehlt, ist schwarz.
        info.extend((0..count).map(|i| data.get(from + entry * i..from + entry * i + 3).map_or(0, |c| u32::from_le_bytes([c[0], c[1], c[2], 0]))));
    }
    let points = data.get(long(data, 10)? as usize..)?;
    let (width, height) = (info[1] as i32, info[2] as i32);
    if width <= 0 || height == 0 || width >= 1 << 16 || height.saturating_abs() >= 1 << 16 {
        return None;
    }
    if matches!(packed, 1 | 2) {
        info[5] = points.len() as u32;
    } else {
        let need = (width as usize * depth as usize).div_ceil(32) * 4 * height.unsigned_abs() as usize;
        points.get(..need)?;
    }
    Some((info, points))
}
/// Bild aus einer Datei. 0 lässt Breite oder Höhe, wie sie ist.
pub unsafe fn bitmap(data: &[u8], width: i32, height: i32, flags: u32) -> u64 {
    let Some((info, points)) = parse(data) else { return 0 };
    let (own_width, own_height) = (info[1] as i32, (info[2] as i32).abs());
    let (width, height) = (if width == 0 { own_width } else { width.saturating_abs() }, if height == 0 { own_height } else { height.saturating_abs() });
    let bitmap = if flags & OWN_FORMAT != 0 {
        let mut kept = info.clone();
        (kept[1], kept[2]) = (width as u32, height as u32);
        kept[4] = if kept[4] == 3 { 3 } else { 0 };
        CreateDIBSection(0, kept.as_ptr(), 0, &mut core::ptr::null_mut(), 0, 0)
    } else {
        CreateBitmap(width, height, 1, 32, core::ptr::null())
    };
    if bitmap == 0 {
        return 0;
    }
    let dc = CreateCompatibleDC(0);
    let old = SelectObject(dc, bitmap);
    const COPY: u32 = 0xcc_0020;
    let done = StretchDIBits(dc, 0, 0, width, height, 0, 0, own_width, own_height, points.as_ptr(), info.as_ptr(), 0, COPY);
    SelectObject(dc, old);
    DeleteDC(dc);
    if done == 0 {
        DeleteObject(bitmap);
        return 0;
    }
    bitmap
}
/// Bilder einer Datei, geordnet wie eine Gruppe in den Ressourcen: Nummer statt Stelle. Dazu bei Zeigern, wohin sie zeigen.
pub struct Group<'a> {
    pub entries: Vec<u8>,
    pub images: Vec<(&'a [u8], (u32, u32))>,
}
pub fn group(data: &[u8], cursor: bool) -> Option<Group<'_>> {
    if word(data, 0)? != 0 || word(data, 2)? != if cursor { 2 } else { 1 } {
        return None;
    }
    let mut found = Group { entries: data.get(..6)?.to_vec(), images: Vec::new() };
    for at in 0..word(data, 4)? as usize {
        let entry = data.get(6 + 16 * at..22 + 16 * at)?;
        let (size, from) = (long(entry, 8)? as usize, long(entry, 12)? as usize);
        let Some(image) = data.get(from..from.checked_add(size)?) else { continue };
        found.entries.extend_from_slice(&entry[..12]);
        if cursor {
            // Hier steht bei Zeigern die Stelle, auf die sie zeigen, statt der Farben.
            let end = found.entries.len();
            found.entries[end - 8..end - 4].fill(0);
        }
        found.entries.extend_from_slice(&(found.images.len() as u16).to_le_bytes());
        found.images.push((image, (word(entry, 4)?, word(entry, 6)?)));
    }
    Some(found)
}
