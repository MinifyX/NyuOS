// SPDX-License-Identifier: GPL-2.0-or-later
//! Schreibt PNG-Bilder ohne Verlust, acht Bit je Farbe, mit und ohne Durchsicht. Aufbau nach RFC 2083.
use alloc::{vec, vec::Vec};
use grafik::Surface;
use ordner::deflate::{Deflate, BLOCK};

const fn table() -> [u32; 256] {
    let mut table = [0; 256];
    let mut at = 0;
    while at < 256 {
        let (mut value, mut bit) = (at as u32, 0);
        while bit < 8 {
            value = if value & 1 == 1 { value >> 1 ^ 0xedb8_8320 } else { value >> 1 };
            bit += 1;
        }
        table[at] = value;
        at += 1;
    }
    table
}
static TABLE: [u32; 256] = table();

fn part(out: &mut Vec<u8>, kind: &[u8; 4], content: &[u8]) {
    out.extend((content.len() as u32).to_be_bytes());
    let from = out.len();
    out.extend(kind);
    out.extend(content);
    let sum = !out[from..].iter().fold(!0u32, |sum, &byte| TABLE[(sum as u8 ^ byte) as usize] ^ sum >> 8);
    out.extend(sum.to_be_bytes());
}
/// Prüfsumme nach RFC 1950
fn adler(sum: &mut (u32, u32), data: &[u8]) {
    for piece in data.chunks(5552) {
        for &byte in piece {
            sum.0 += u32::from(byte);
            sum.1 += sum.0;
        }
        *sum = (sum.0 % 65521, sum.1 % 65521);
    }
}
fn guess(left: u8, up: u8, corner: u8) -> u8 {
    let [a, b, c] = [left, up, corner].map(i32::from);
    let away = [b - c, a - c, a + b - 2 * c].map(i32::abs);
    if away[0] <= away[1] && away[0] <= away[2] { left } else if away[1] <= away[2] { up } else { corner }
}
/// `percent` sagt, wie fein der Bildschirm war, damit das Bild gedruckt und in Texten die richtige Größe hat.
pub fn write(image: &Surface, percent: i32) -> Vec<u8> {
    let size = image.bounds();
    lines::<3>((size.width(), size.height()), fine(percent), &[], |y, now| now.extend(image.read(y).iter().flat_map(|&pixel| [(pixel >> 16) as u8, (pixel >> 8) as u8, pixel as u8])))
}
/// Dasselbe mit Durchsicht. `pixels` sind 0xAARRGGBB, Zeile für Zeile.
pub fn write_clear(pixels: &[u32], size: (i32, i32), percent: i32) -> Vec<u8> {
    let wide = size.0 as usize;
    lines::<4>(size, fine(percent), &[], |y, now| now.extend(pixels[y as usize * wide..][..wide].iter().flat_map(|&pixel| (pixel << 8 | pixel >> 24).to_be_bytes())))
}
/// Dasselbe mit Punkten je Meter und weiteren Teilen wie dem Farbprofil. Ist nichts durchsichtig, steht auch keine Durchsicht darin.
pub fn write_with(pixels: &[u32], size: (i32, i32), meter: u32, parts: &[([u8; 4], Vec<u8>)]) -> Vec<u8> {
    let wide = size.0 as usize;
    let line = |y: i32| pixels[y as usize * wide..][..wide].iter();
    if pixels.iter().all(|pixel| pixel >> 24 == 255) {
        lines::<3>(size, meter, parts, |y, now| now.extend(line(y).flat_map(|&pixel| [(pixel >> 16) as u8, (pixel >> 8) as u8, pixel as u8])))
    } else {
        lines::<4>(size, meter, parts, |y, now| now.extend(line(y).flat_map(|&pixel| (pixel << 8 | pixel >> 24).to_be_bytes())))
    }
}
/// zlib, wie es in `iCCP` steht
pub fn packed(data: &[u8]) -> Vec<u8> {
    let (mut packer, mut sum) = (Deflate::default(), (1, 0));
    packer.out.extend([0x78, 0x9c]);
    adler(&mut sum, data);
    let count = data.chunks(BLOCK).count();
    if count == 0 {
        packer.add(&[], true);
    }
    data.chunks(BLOCK).enumerate().for_each(|(at, piece)| packer.add(piece, at + 1 == count));
    packer.out.extend((sum.1 << 16 | sum.0).to_be_bytes());
    packer.out
}
/// Punkte je Meter, 96 je Zoll bei 100 %
fn fine(percent: i32) -> u32 {
    percent as u32 * 3780 / 100
}
/// `COUNT` Bytes je Punkt, `line` legt eine Zeile ab.
fn lines<const COUNT: usize>(size: (i32, i32), meter: u32, parts: &[([u8; 4], Vec<u8>)], line: impl Fn(i32, &mut Vec<u8>)) -> Vec<u8> {
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let [width, height] = [size.0, size.1].map(|side| (side as u32).to_be_bytes());
    part(&mut out, b"IHDR", &[&width[..], &height[..], &[8, if COUNT == 4 { 6 } else { 2 }, 0, 0, 0]].concat());
    parts.iter().for_each(|(kind, content)| part(&mut out, kind, content));
    let fine = meter.to_be_bytes();
    part(&mut out, b"pHYs", &[&fine[..], &fine[..], &[1]].concat());
    let wide = size.0 as usize * COUNT;
    let (mut before, mut now) = (vec![0u8; wide], vec![0u8; wide]);
    let mut tries: [Vec<u8>; 4] = [(); 4].map(|_| Vec::with_capacity(wide + 1));
    let (mut packer, mut waiting, mut sum) = (Deflate::default(), Vec::with_capacity(BLOCK + wide), (1, 0));
    packer.out.extend([0x78, 0x9c]);
    for y in 0..size.1 {
        now.clear();
        line(y, &mut now);
        // Nichts, links, oben oder Paeth: Genommen wird, was am wenigsten von null abweicht.
        for (kind, line) in [0u8, 1, 2, 4].into_iter().zip(&mut tries) {
            line.clear();
            line.push(kind);
            let near = |at: usize| (if at < COUNT { 0 } else { now[at - COUNT] }, before[at], if at < COUNT { 0 } else { before[at - COUNT] });
            match kind {
                0 => line.extend(&now),
                1 => line.extend((0..wide).map(|at| now[at].wrapping_sub(near(at).0))),
                2 => line.extend((0..wide).map(|at| now[at].wrapping_sub(before[at]))),
                _ => line.extend((0..wide).map(|at| { let (left, up, corner) = near(at); now[at].wrapping_sub(guess(left, up, corner)) })),
            }
        }
        let best = tries.iter().min_by_key(|line| line[1..].iter().map(|&byte| u64::from((byte as i8).unsigned_abs())).sum::<u64>());
        waiting.extend(best.into_iter().flatten());
        core::mem::swap(&mut before, &mut now);
        while waiting.len() > BLOCK {
            adler(&mut sum, &waiting[..BLOCK]);
            packer.add(&waiting[..BLOCK], false);
            waiting.drain(..BLOCK);
        }
    }
    adler(&mut sum, &waiting);
    packer.add(&waiting, true);
    packer.out.extend((sum.1 << 16 | sum.0).to_be_bytes());
    for piece in packer.out.chunks(1 << 20) {
        part(&mut out, b"IDAT", piece);
    }
    part(&mut out, b"IEND", &[]);
    out
}
/// Liest ein Bild zum Bearbeiten. Was durchsichtig ist, liegt dann auf Weiß.
pub fn read(file: &[u8]) -> Option<Surface> {
    let picture = grafik::png::read_up_to(file, 16384)?;
    let mut image = Surface::new(picture.width, picture.height, 0)?;
    for (y, line) in (0..).zip(picture.pixels.chunks(picture.width.max(1) as usize)) {
        grafik::Pixels::row(&mut image, y).iter_mut().zip(line).for_each(|(to, &from)| *to = grafik::mix(0xff_ffff, from, from >> 24));
    }
    Some(image)
}
