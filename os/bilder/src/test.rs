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
