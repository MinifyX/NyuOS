// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Bilder in `pruefbilder` sind selbst erzeugt und zeigen alle dasselbe: 40 x 24, rot nach rechts, grün nach unten, blau fest.
//! In `durchsichtig`, `bewegt` und `tief` nimmt dazu die Deckung ab. `gedreht` liegt auf der Seite und sagt es.
use crate::{tiff, webp};
use alloc::vec::Vec;
use grafik::png::Picture;

macro_rules! files {
    ($($name:literal $slack:literal),*) => { [$(($name, include_bytes!(concat!("../pruefbilder/", $name)), $slack)),*] };
}
/// Name, Inhalt und wie weit eine Farbe daneben liegen darf
const FILES: [(&str, &[u8], i32); 10] = files!["verlustfrei.webp" 0, "verlust.webp" 14, "durchsichtig.webp" 14, "gedreht.webp" 14, "bewegt.webp" 0,
    "lzw.tif" 0, "kacheln.tif" 0, "tief.tif" 0, "grau.tif" 0, "palette.tif" 24];

fn read(data: &[u8], side: u32) -> Option<Picture> {
    let _ = (webp::size(data), webp::profile(data), webp::exif(data).map(tiff::orientation), tiff::size(data), tiff::profile(data));
    if webp::is_webp(data) { webp::read_up_to(data, side) } else { tiff::read_up_to(data, side) }
}

#[test]
fn kinds() {
    for (name, file, slack) in FILES {
        let picture = read(file, 40).unwrap_or_else(|| panic!("{name}"));
        assert_eq!((picture.width, picture.height), (40, 24), "{name}");
        for (i, pixel) in picture.pixels.iter().enumerate() {
            let (x, y) = (i as i32 % 40, i as i32 / 40);
            let alpha = match name {
                "durchsichtig.webp" | "bewegt.webp" => 255 - 6 * x,
                "tief.tif" => 255 - x - y,
                _ => 255,
            };
            let wanted = if name == "grau.tif" { [alpha, 6 * x, 6 * x, 6 * x] } else { [alpha, 6 * x, 10 * y, 120] };
            let found = pixel.to_be_bytes().map(i32::from);
            assert!(wanted[0] == found[0] && wanted.iter().zip(found).all(|(a, b)| (a - b).abs() <= slack), "{name} {x} {y}: {wanted:?} {found:?}");
        }
        assert!(read(file, 39).is_none(), "{name}");
    }
}
#[test]
fn sizes() {
    for (name, file, _) in FILES {
        let wanted = if name == "gedreht.webp" { (24, 40) } else { (40, 24) };
        assert_eq!(webp::size(file).or_else(|| tiff::size(file)), Some(wanted), "{name}");
    }
    assert_eq!(webp::exif(FILES[3].1).map(tiff::orientation), Some(6));
}
/// Eine kleine Datei darf kein riesiges Bild versprechen.
#[test]
fn promises() {
    let mut file = FILES[1].1.to_vec();
    file[26..30].copy_from_slice(&[0xff, 0x3f, 0xff, 0x3f]);
    assert_eq!(webp::size(&file), Some((16_383, 16_383)));
    assert!(read(&file, 16_384).is_none());
}
#[test]
fn broken() {
    let mut random = 1u32;
    let mut next = |most: usize| {
        random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (random >> 8) as usize % most
    };
    for (_, file, _) in FILES {
        for end in 0..file.len() {
            read(&file[..end], 100);
        }
        for _ in 0..3000 {
            let mut file: Vec<u8> = file.to_vec();
            for _ in 0..1 + next(6) {
                let at = next(file.len());
                file[at] = next(256) as u8;
            }
            read(&file, 512);
        }
    }
}
/// Zwei Bilder, 100 und 250 Millisekunden, dreimal
const MOVING: &[u8] = &[
    71, 73, 70, 56, 57, 97, 5, 0, 4, 0, 129, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255, 9, 9, 9, 33, 255, 11, 78, 69, 84, 83, 67, 65, 80, 69, 50, 46, 48, 3,
    1, 3, 0, 0, 33, 249, 4, 0, 10, 0, 0, 0, 44, 0, 0, 0, 0, 5, 0, 4, 0, 0, 8, 17, 0, 1, 4, 16, 32, 48, 128, 65, 131, 2, 18, 38, 4, 192, 112, 96, 64, 0,
    33, 249, 4, 0, 25, 0, 0, 0, 44, 0, 0, 0, 0, 5, 0, 4, 0, 129, 255, 0, 0, 0, 255, 0, 0, 0, 255, 9, 9, 9, 8, 13, 0, 1, 8, 28, 8, 64, 0, 193, 131, 2, 3,
    4, 4, 0, 59,
];
#[test]
fn moving() {
    let gif = crate::gif::read_up_to(MOVING, 100).unwrap();
    assert_eq!((gif.width, gif.height, gif.frames.len(), &gif.delays[..], gif.rounds), (5, 4, 2, &[10, 25][..], Some(3)));
    const COLORS: [u32; 3] = [0xffff_0000, 0xff00_ff00, 0xff00_00ff];
    let first = [0, 1, 2, 0, 1, 1, 1, 1, 1, 1, 2, 2, 2, 2, 2, 0, 0, 0, 1, 2].map(|i: usize| COLORS[i]);
    let second: Vec<u32> = (0..20).map(|i| COLORS[match i { 7 => 2, 19 => 1, _ => 0 }]).collect();
    assert_eq!((&gif.frames[0][..], &gif.frames[1]), (&first[..], &second));
    assert!(crate::gif::read_up_to(MOVING, 4).is_none());
    // Kaputte Dateien dürfen nichts umwerfen.
    let mut random = 7u32;
    for round in 0..20_000 {
        let mut file = MOVING.to_vec();
        for _ in 0..1 + round % 4 {
            random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let at = (random >> 8) as usize % file.len();
            file[at] = (random >> 4) as u8;
        }
        file.truncate(MOVING.len() - round % 40);
        crate::gif::read_up_to(&file, 512);
    }
}
/// Was wir schreiben, lesen wir genauso wieder.
#[test]
fn written() {
    for (width, height) in [(1u32, 1u32), (300, 2), (37, 41), (64, 64)] {
        let pixels: Vec<u32> = (0..width * height).map(|i| if i % 97 < 60 { 0x80ff_0040 } else { i.wrapping_mul(0x9e37_79b9) | 1 << 24 }).collect();
        let file = crate::write::png(width, height, &pixels, [3780, 3780]);
        let picture = grafik::png::read(&file).unwrap();
        assert_eq!((picture.width as u32, picture.height as u32), (width, height));
        let same = picture.pixels.iter().zip(&pixels).all(|(a, b)| a >> 24 == b >> 24 && (a >> 24 < 255 || a == b));
        assert!(same, "{width} mal {height}");
    }
}
