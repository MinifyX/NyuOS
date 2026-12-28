// SPDX-License-Identifier: GPL-2.0-or-later
//! WebP (RFC 9649) mit und ohne Verlust, auch durchsichtig. Von bewegten Bildern gilt das erste.
use crate::{lossless, tiff, vp8};
use alloc::vec::Vec;
use grafik::{jpeg::turned, png::Picture};

pub fn is_webp(data: &[u8]) -> bool {
    data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP")
}
/// Die Teile der Datei, so weit sie ganz da sind
fn chunks(mut rest: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    core::iter::from_fn(move || {
        let (name, after) = rest.split_at_checked(4)?;
        let (length, after) = after.split_first_chunk::<4>()?;
        let length = u32::from_le_bytes(*length) as usize;
        let body = after.get(..length)?;
        // Ungerade Längen sind aufgefüllt.
        rest = after.get(length + length % 2..).unwrap_or_default();
        Some((name, body))
    })
}
fn find<'a>(data: &'a [u8], wanted: &[u8]) -> Option<&'a [u8]> {
    is_webp(data).then(|| chunks(&data[12..]).find(|(name, _)| *name == wanted))?.map(|(_, body)| body)
}
/// Drei Bytes
fn number(data: &[u8], at: usize) -> Option<usize> {
    Some(data.get(at..at + 3)?.iter().rev().fold(0, |sum, &byte| sum << 8 | usize::from(byte)))
}
/// Breite und Höhe, wie sie in der Datei stehen. Dafür reicht ihr Anfang.
/// Die Angaben, die das Bild drehen können ([`exif`]), stehen meist erst am Ende.
pub fn size(data: &[u8]) -> Option<(u32, u32)> {
    if !is_webp(data) {
        return None;
    }
    let body = data.get(20..)?;
    let (width, height) = match data.get(12..16)? {
        b"VP8 " => vp8::size(body)?,
        b"VP8L" => lossless::size(body)?,
        b"VP8X" => (number(body, 4)? + 1, number(body, 7)? + 1),
        _ => return None,
    };
    Some((width as u32, height as u32))
}
/// Das Farbprofil (ICC)
pub fn profile(data: &[u8]) -> Option<&[u8]> {
    find(data, b"ICCP")
}
/// Die Angaben der Kamera, aufgebaut wie ein TIFF
pub fn exif(data: &[u8]) -> Option<&[u8]> {
    let exif = find(data, b"EXIF")?;
    // Manche Programme übernehmen den Vorspann aus JPEG.
    Some(exif.strip_prefix(b"Exif\0\0").unwrap_or(exif))
}

/// Höchstens `side` breit und hoch
pub fn read_up_to(data: &[u8], side: u32) -> Option<Picture> {
    let (width, height) = size(data)?;
    if width > side || height > side {
        return None;
    }
    let picture = match find(data, b"ANMF") {
        Some(frame) => {
            let (left, top) = (number(frame, 0)? * 2, number(frame, 3)? * 2);
            let part = image(frame.get(16..)?, (number(frame, 6)? + 1, number(frame, 9)? + 1))?;
            let (width, height, across) = (width as usize, height as usize, part.width as usize);
            if left + across > width || top + part.height as usize > height {
                return None;
            }
            let mut pixels = crate::filled(width * height, 0)?;
            for (row, line) in pixels.chunks_exact_mut(width).skip(top).zip(part.pixels.chunks_exact(across)) {
                row[left..left + across].copy_from_slice(line);
            }
            Picture { width: width as i32, height: height as i32, pixels }
        }
        None => image(&data[12..], (width as usize, height as usize))?,
    };
    turned(picture, exif(data).map_or(1, tiff::orientation))
}
/// Das erste Bild unter den Teilen. Es muss so groß sein wie angekündigt.
fn image(data: &[u8], size: (usize, usize)) -> Option<Picture> {
    let mut opacity = None;
    for (name, body) in chunks(data) {
        match name {
            b"ALPH" => opacity = Some(body),
            b"VP8L" => return if lossless::size(body)? == size { lossless::read(body) } else { None },
            b"VP8 " => {
                if vp8::size(body)? != size {
                    return None;
                }
                let mut picture = vp8::read(body)?;
                if let Some(opacity) = opacity {
                    let opacity = alpha(opacity, size.0, size.1)?;
                    for (pixel, alpha) in picture.pixels.iter_mut().zip(opacity) {
                        *pixel = *pixel & 0xff_ffff | u32::from(alpha) << 24;
                    }
                }
                return Some(picture);
            }
            _ => {}
        }
    }
    None
}
/// Die Deckkraft steht bei Bildern mit Verlust extra, selbst ohne Verlust.
fn alpha(data: &[u8], width: usize, height: usize) -> Option<Vec<u8>> {
    let (&how, data) = data.split_first()?;
    let mut all = Vec::new();
    all.try_reserve_exact(width * height).ok()?;
    match how & 3 {
        0 => all.extend_from_slice(data.get(..width * height)?),
        1 => all.extend(lossless::stream(data, width, height)?.iter().map(|pixel| (pixel >> 8) as u8)),
        _ => return None,
    }
    let filter = how >> 2 & 3;
    for at in if filter == 0 { 0..0 } else { 1..all.len() } {
        let guess = match (at % width, at / width) {
            (_, 0) => all[at - 1],
            (0, _) => all[at - width],
            _ if filter == 1 => all[at - 1],
            _ if filter == 2 => all[at - width],
            _ => (i32::from(all[at - 1]) + i32::from(all[at - width]) - i32::from(all[at - width - 1])).clamp(0, 255) as u8,
        };
        all[at] = all[at].wrapping_add(guess);
    }
    Some(all)
}
