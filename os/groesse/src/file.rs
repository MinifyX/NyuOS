// SPDX-License-Identifier: GPL-2.0-or-later
//! Bilder lesen und schreiben. Das Farbprofil kommt immer mit, sonst sähen die Farben danach anders aus. Die Aufnahmedaten nur, wenn man will.
use crate::{plan::DENSITY, LARGEST};
use alloc::{vec, vec::Vec};
use grafik::png::Picture;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    Jpeg,
    Png,
    Bmp,
    /// Das alles kann NyuOS nur lesen. Heraus kommt JPEG, oder PNG, wenn etwas durchsichtig ist.
    Webp,
    Tiff,
    Gif,
}
impl Format {
    pub fn of(data: &[u8]) -> Option<Format> {
        Some(if grafik::jpeg::is_jpeg(data) {
            Format::Jpeg
        } else if grafik::png::is_png(data) {
            Format::Png
        } else if data.starts_with(b"BM") {
            Format::Bmp
        } else if bilder::webp::is_webp(data) {
            Format::Webp
        } else if bilder::tiff::is_tiff(data) {
            Format::Tiff
        } else if bilder::gif::is_gif(data) {
            Format::Gif
        } else {
            return None;
        })
    }
    pub fn ending(self) -> &'static str {
        match self {
            Format::Jpeg => "jpg",
            Format::Png => "png",
            Format::Bmp => "bmp",
            Format::Webp => "webp",
            Format::Tiff => "tif",
            Format::Gif => "gif",
        }
    }
}
/// Ein gelesenes Bild, schon richtig herum gedreht
pub struct Source {
    pub format: Format,
    pub size: (i32, i32),
    /// 0xAARRGGBB
    pub pixels: Vec<u32>,
    pub clear: bool,
    /// Punkte je Zoll, wenn das Bild es sagt
    pub density: Option<i32>,
    pub profile: Option<Vec<u8>>,
    /// Aufnahmedaten, aufgebaut wie ein TIFF
    pub exif: Option<Vec<u8>>,
    /// Mehrere Bilder in einer Datei, gelesen ist nur das erste.
    pub moves: bool,
}
impl Source {
    pub fn dpi(&self) -> i32 {
        self.density.unwrap_or(DENSITY)
    }
}
/// `None`: kein Bild, kaputt oder zu groß
pub fn read(data: &[u8]) -> Option<Source> {
    const SIDE: u32 = LARGEST as u32;
    let format = Format::of(data)?;
    let mut moves = false;
    let picture = match format {
        Format::Jpeg => grafik::jpeg::read_up_to(data, SIDE)?,
        Format::Png => grafik::png::read_up_to(data, SIDE)?,
        Format::Bmp => bilder::bmp::read_up_to(data, SIDE)?,
        Format::Webp => bilder::webp::read_up_to(data, SIDE)?,
        Format::Tiff => grafik::jpeg::turned(bilder::tiff::read_up_to(data, SIDE)?, bilder::tiff::orientation(data))?,
        Format::Gif => {
            let mut gif = bilder::gif::read_up_to(data, SIDE)?;
            moves = gif.frames.len() > 1;
            let first = if gif.frames.is_empty() { return None } else { gif.frames.swap_remove(0) };
            Picture { width: gif.width, height: gif.height, pixels: first }
        }
    };
    let Picture { width, height, mut pixels } = picture;
    if width < 1 || height < 1 || pixels.len() as i64 != i64::from(width) * i64::from(height) {
        return None;
    }
    if format == Format::Jpeg {
        pixels.iter_mut().for_each(|pixel| *pixel |= 0xff00_0000);
    }
    let profile = match format {
        Format::Jpeg | Format::Png => mediathek::head::profile(data),
        Format::Webp => bilder::webp::profile(data).map(Vec::from),
        Format::Tiff => bilder::tiff::profile(data).map(Vec::from),
        _ => None,
    };
    let exif = match format {
        Format::Jpeg => segments(data).find_map(|(kind, part)| if kind == 0xe1 { part.strip_prefix(b"Exif\0\0") } else { None }),
        Format::Png => png_part(data, b"eXIf"),
        Format::Webp => bilder::webp::exif(data),
        _ => None,
    };
    Some(Source { format, size: (width, height), clear: pixels.iter().any(|pixel| pixel >> 24 != 255), pixels, density: bilder::density(data).map(|both| (both[0] + 0.5) as i32), profile, exif: exif.map(Vec::from), moves })
}
/// Die Abschnitte vor dem Bild selbst
fn segments(data: &[u8]) -> impl Iterator<Item = (u8, &[u8])> {
    let mut at = 2;
    core::iter::from_fn(move || {
        while data.get(at)? == &0xff && data.get(at + 1)? == &0xff {
            at += 1;
        }
        let kind = (data.get(at)? == &0xff).then(|| data.get(at + 1).copied()).flatten()?;
        let length = usize::from(u16::from_be_bytes(data.get(at + 2..at + 4)?.try_into().ok()?));
        if kind == 0xda || length < 2 {
            return None;
        }
        let part = data.get(at + 4..at + 2 + length)?;
        at += 2 + length;
        Some((kind, part))
    })
}
fn png_part<'a>(data: &'a [u8], wanted: &[u8; 4]) -> Option<&'a [u8]> {
    let mut at = 8usize;
    loop {
        let size = u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?) as usize;
        let part = data.get(at + 8..(at + 8).checked_add(size)?)?;
        if data[at + 4..at + 8] == *wanted {
            return Some(part);
        }
        at += 12 + size;
    }
}
/// Die Aufnahmedaten für das neue Bild: Es liegt schon richtig herum, hat neue Maße, und das alte kleine Vorschaubild gilt nicht mehr.
pub fn fresh_exif(exif: &[u8], size: (i32, i32)) -> Option<Vec<u8>> {
    let mut out = exif.to_vec();
    let little = match exif.get(..4)? {
        b"II\x2a\0" => true,
        b"MM\0\x2a" => false,
        _ => return None,
    };
    let short = |data: &[u8], at: usize| Some(u16::from_le_bytes(data.get(at..at + 2)?.try_into().ok()?)).map(|value| if little { value } else { value.swap_bytes() });
    let long = |data: &[u8], at: usize| Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?)).map(|value| if little { value } else { value.swap_bytes() });
    // Eine Zahl in einem Eintrag, kurz oder lang
    let set = |out: &mut Vec<u8>, at: usize, value: u32| {
        let kind = short(out, at + 2);
        let bytes = match kind {
            Some(3) if little => [value as u8, (value >> 8) as u8, 0, 0],
            Some(3) => [(value >> 8) as u8, value as u8, 0, 0],
            Some(4) if little => value.to_le_bytes(),
            Some(4) => value.to_be_bytes(),
            _ => return,
        };
        if let Some(place) = out.get_mut(at + 8..at + 12) {
            place.copy_from_slice(&bytes);
        }
    };
    let mut more = None;
    let first = long(exif, 4)? as usize;
    let mut at = Some(first);
    while let Some(start) = at.take() {
        let count = usize::from(short(exif, start)?);
        for entry in (0..count).map(|i| start + 2 + 12 * i) {
            match short(exif, entry)? {
                0x112 => set(&mut out, entry, 1),
                0x100 | 0xa002 => set(&mut out, entry, size.0 as u32),
                0x101 | 0xa003 => set(&mut out, entry, size.1 as u32),
                0x8769 if start == first => more = Some(long(exif, entry + 8)? as usize),
                _ => {}
            }
        }
        if start == first {
            out.get_mut(start + 2 + 12 * count..start + 6 + 12 * count)?.fill(0);
            at = more.filter(|&more| more != first);
        }
    }
    Some(out)
}

/// Was mit dem Bild in die Datei kommt
#[derive(Clone, Copy, Default)]
pub struct Extras<'a> {
    pub density: Option<i32>,
    pub profile: Option<&'a [u8]>,
    pub exif: Option<&'a [u8]>,
}
/// Welche Art wirklich entsteht, `wish` ist die gewählte
pub fn target(source: &Source, wish: Option<Format>) -> Format {
    match wish.unwrap_or(source.format) {
        Format::Jpeg => Format::Jpeg,
        Format::Png => Format::Png,
        Format::Bmp if !source.clear => Format::Bmp,
        _ if source.clear => Format::Png,
        _ => Format::Jpeg,
    }
}
/// `None`, wenn sich die Maße so nicht schreiben lassen.
pub fn write(pixels: &[u32], size: (i32, i32), format: Format, quality: i32, extras: Extras) -> Option<Vec<u8>> {
    if size.0 < 1 || size.1 < 1 || pixels.len() as i64 != i64::from(size.0) * i64::from(size.1) {
        return None;
    }
    let meter = (i64::from(extras.density.unwrap_or(96).clamp(1, 10_000)) * 10_000 + 127) / 254;
    match format {
        Format::Png => {
            let mut parts = vec![];
            if let Some(profile) = extras.profile {
                parts.push((*b"iCCP", [&b"Profil\0\0"[..], &bildblatt::png::packed(profile)].concat()));
            }
            if let Some(exif) = extras.exif {
                parts.push((*b"eXIf", exif.to_vec()));
            }
            Some(bildblatt::png::write_with(pixels, size, meter as u32, &parts))
        }
        Format::Bmp => {
            let line = (size.0 as usize * 3).div_ceil(4) * 4;
            let body = u32::try_from(line as u64 * size.1 as u64).ok()?;
            let mut out = b"BM".to_vec();
            out.extend([body.checked_add(54)?, 0, 54, 40, size.0 as u32, size.1 as u32, 24 << 16 | 1, 0, body, meter as u32, meter as u32, 0, 0].iter().flat_map(|value| value.to_le_bytes()));
            for row in pixels.chunks(size.0 as usize).rev() {
                let start = out.len();
                out.extend(row.iter().flat_map(|&pixel| white(pixel).to_le_bytes().into_iter().take(3)));
                out.resize(start + line, 0);
            }
            Some(out)
        }
        _ => {
            let clear = pixels.iter().any(|pixel| pixel >> 24 != 255);
            let flat: Vec<u32> = if clear { pixels.iter().map(|&pixel| white(pixel)).collect() } else { vec![] };
            let mut out = mediathek::write::jpeg(if clear { &flat } else { pixels }, size.0, size.1, quality)?;
            if let Some(density) = extras.density {
                out[13] = 1;
                out[14..18].copy_from_slice(&[density.clamp(1, 10_000) as u16; 2].map(u16::to_be_bytes).concat());
            }
            let mut parts = vec![];
            let mut put = |kind: u8, head: &[u8], body: &[u8]| {
                let length = 2 + head.len() + body.len();
                // Länger darf ein Abschnitt nicht sein.
                if let Ok(length) = u16::try_from(length) {
                    parts.extend([0xff, kind]);
                    parts.extend(length.to_be_bytes());
                    parts.extend(head);
                    parts.extend(body);
                }
            };
            if let Some(exif) = extras.exif {
                put(0xe1, b"Exif\0\0", exif);
            }
            if let Some(profile) = extras.profile {
                let pieces = profile.chunks(65_000);
                if let Ok(count) = u8::try_from(pieces.len()) {
                    for (at, piece) in (1u8..=count).zip(pieces) {
                        put(0xe2, &[&b"ICC_PROFILE\0"[..], &[at, count]].concat(), piece);
                    }
                }
            }
            // Hinter dem ersten Abschnitt
            out.splice(20..20, parts);
            Some(out)
        }
    }
}
/// Durchsichtiges liegt auf Weiß.
fn white(pixel: u32) -> u32 {
    grafik::mix(0xff_ffff, pixel & 0xff_ffff, pixel >> 24)
}
