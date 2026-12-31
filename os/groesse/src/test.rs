// SPDX-License-Identifier: GPL-2.0-or-later
use crate::{file::{self, Extras, Format}, plan::plan, scale::{Method, Work}, Fit, Unit, Wish};
use alloc::{format, vec, vec::Vec};
use std::println;

fn own(wide: Option<u32>, high: Option<u32>, unit: Unit, fit: Fit) -> Wish {
    Wish::Own { wide: wide.map(|value| value * 100), high: high.map(|value| value * 100), unit, fit }
}
#[test]
fn sizes() {
    let size = |wish| plan((6000, 4000), 300, wish).map(|plan| plan.size);
    assert_eq!(size(Wish::Longest(1920)), Some((1920, 1280)));
    assert_eq!(size(Wish::Longest(8000)), Some((6000, 4000)));
    assert_eq!(plan((400, 3000), 72, Wish::Longest(1500)).unwrap().size, (200, 1500));
    assert_eq!(size(Wish::Times(2)), Some((12000, 8000)));
    assert_eq!(size(Wish::Times(4)), None);
    assert_eq!(size(own(Some(50), None, Unit::Percent, Fit::Inside)), Some((3000, 2000)));
    assert_eq!(size(own(Some(50), Some(25), Unit::Percent, Fit::Stretch)), Some((3000, 1000)));
    assert_eq!(size(own(None, Some(1000), Unit::Pixel, Fit::Fill)), Some((1500, 1000)));
    // 10 cm bei 300 Punkten je Zoll
    assert_eq!(size(own(Some(10), None, Unit::Cm, Fit::Inside)), Some((1181, 787)));
    assert_eq!(size(own(Some(1000), Some(1000), Unit::Pixel, Fit::Inside)), Some((1000, 667)));
    assert_eq!(size(own(Some(1000), Some(500), Unit::Pixel, Fit::Inside)), Some((750, 500)));
    let filled = plan((6000, 4000), 300, own(Some(1000), Some(1000), Unit::Pixel, Fit::Fill)).unwrap();
    assert!(filled.size == (1000, 1000) && filled.cut == grafik::Rect::sized(1000, 0, 4000, 4000), "{filled:?}");
    let filled = plan((6000, 4000), 300, own(Some(1600), Some(900), Unit::Pixel, Fit::Fill)).unwrap();
    assert!(filled.cut.width() == 6000 && filled.cut.height() == 3375, "{filled:?}");
    assert_eq!(size(own(None, None, Unit::Pixel, Fit::Fill)), None);
    assert_eq!(size(own(Some(0), None, Unit::Pixel, Fit::Fill)), None);
    assert_eq!(size(own(Some(40_000_000), None, Unit::Percent, Fit::Fill)), None);
    assert_eq!(plan((1, 9000), 72, own(None, Some(10), Unit::Pixel, Fit::Inside)).unwrap().size, (1, 10));
}
fn scaled(pixels: &[u32], old: (i32, i32), new: (i32, i32), method: Method) -> Vec<u32> {
    let wish = Wish::Own { wide: Some(new.0 as u32 * 100), high: Some(new.1 as u32 * 100), unit: Unit::Pixel, fit: Fit::Stretch };
    let work = Work::new(pixels, old, plan(old, 72, wish).unwrap(), method).unwrap();
    let all = work.all();
    assert_eq!(all.len(), (new.0 * new.1) as usize);
    // In Streifen kommt genau dasselbe heraus.
    let mut parts = vec![];
    (0..new.1).step_by(7).for_each(|y| parts.extend(work.band(y, y + 7)));
    assert!(parts == all);
    all
}
#[test]
fn plain_areas_stay() {
    for color in [0xff00_0000, 0xffff_ffff, 0xff12_80c0, 0xff01_0203, 0x8040_80c0] {
        let pixels = vec![color; 40 * 30];
        for new in [(20, 15), (7, 5), (1, 1), (39, 29), (41, 31), (80, 60), (133, 100), (10, 90)] {
            for method in [Method::Sharp, Method::Pixel] {
                for &one in &scaled(&pixels, (40, 30), new, method) {
                    let far = [24, 16, 8, 0].iter().map(|shift| (one >> shift & 255).abs_diff(color >> shift & 255)).max().unwrap();
                    assert!(far <= 1, "{new:?} {method:?}: {one:08x} statt {color:08x}");
                }
            }
        }
    }
    assert!(scaled(&[0xff11_2233], (1, 1), (9, 9), Method::Sharp).iter().all(|&one| one == 0xff11_2233));
}
#[test]
fn thin_lines_keep_their_light() {
    // Abwechselnd schwarz und weiß ist halbes Licht, und das ist als Wert 188, nicht 128.
    let pixels: Vec<u32> = (0..200 * 200).map(|at| if (at / 200 + at) % 2 == 0 { 0xffff_ffff } else { 0xff00_0000 }).collect();
    let small = scaled(&pixels, (200, 200), (50, 50), Method::Sharp);
    let middle = small[25 * 50 + 25] & 255;
    assert!(middle.abs_diff(188) <= 2, "{middle}");
}
#[test]
fn clear_points_leave_no_color() {
    // Links rot, rechts durchsichtig mit grüner Farbe darunter: Das Grün darf nirgends auftauchen.
    let pixels: Vec<u32> = (0..64 * 64).map(|at| if at % 64 < 32 { 0xffff_0000 } else { 0x0000_ff00 }).collect();
    for new in [(20, 20), (150, 150)] {
        for &one in &scaled(&pixels, (64, 64), new, Method::Sharp) {
            assert!(one >> 24 == 0 || one >> 8 & 255 <= 1, "{new:?}: {one:08x}");
        }
    }
}
/// Ein Kreis und Linien in jeder Größe gezeichnet: Was größer gerechnet ist, soll dem groß gezeichneten nahekommen.
fn drawn(side: i32) -> Vec<u32> {
    let of = side as f64;
    (0..side * side).map(|at| {
        let mut sum = 0.0;
        for part in 0..16 {
            let (x, y) = ((f64::from(at % side) + f64::from(part % 4) / 4.0 + 0.125) / of, (f64::from(at / side) + f64::from(part / 4) / 4.0 + 0.125) / of);
            let ring = ((x - 0.4).powi(2) + (y - 0.45).powi(2)).sqrt();
            let slope = y - 0.3 * x - 0.55;
            if (0.2..0.26).contains(&ring) || (0.0..0.05).contains(&slope) || (0.7..0.76).contains(&(x + y * 0.1)) {
                sum += 1.0;
            }
        }
        let value = (255.0 - sum * 200.0 / 16.0) as u32;
        0xff00_0000 | value << 16 | value << 8 | value
    }).collect()
}
fn far(one: &[u32], other: &[u32]) -> f64 {
    let sum: u64 = one.iter().zip(other).map(|(a, b)| u64::from((a & 255).abs_diff(b & 255)).pow(2)).sum();
    (sum as f64 / one.len() as f64).sqrt()
}
#[test]
fn edges_stay_smooth() {
    let small = drawn(96);
    for times in [2, 3, 4] {
        let (side, real) = (96 * times, drawn(96 * times));
        let sharp = scaled(&small, (96, 96), (side, side), Method::Sharp);
        let pixel = scaled(&small, (96, 96), (side, side), Method::Pixel);
        // Zum Vergleich der übliche weiche Weg
        let soft: Vec<u32> = (0..side * side).map(|at| {
            let place = |at: i32| { let value = (f64::from(at) + 0.5) / f64::from(times) - 0.5; let low = value.floor(); (low as i32, value - low) };
            let ((x, right), (y, down)) = (place(at % side), place(at / side));
            let get = |x: i32, y: i32| f64::from(small[(y.clamp(0, 95) * 96 + x.clamp(0, 95)) as usize] & 255);
            let value = (get(x, y) * (1.0 - right) + get(x + 1, y) * right) * (1.0 - down) + (get(x, y + 1) * (1.0 - right) + get(x + 1, y + 1) * right) * down;
            value as u32
        }).collect();
        let (a, b, c) = (far(&sharp, &real), far(&soft, &real), far(&pixel, &real));
        println!("{times}-fach: scharf {a:.2}, weich {b:.2}, Rechtecke {c:.2}");
        assert!(a < b * 0.9 && b < c);
        if let Ok(folder) = std::env::var("GROESSE_BILDER") {
            for (name, image) in [("scharf", &sharp), ("weich", &soft), ("pixel", &pixel), ("echt", &real)] {
                let png = file::write(&image.iter().map(|one| one | 0xff00_0000).collect::<Vec<_>>(), (side, side), Format::Png, 0, Extras::default()).unwrap();
                std::fs::write(format!("{folder}/{name}{times}.png"), png).unwrap();
            }
        }
    }
}
fn exif(big: bool) -> Vec<u8> {
    let short = |value: u16| if big { value.to_be_bytes() } else { value.to_le_bytes() };
    let long = |value: u32| if big { value.to_be_bytes() } else { value.to_le_bytes() };
    let entry = |tag: u16, kind: u16, value: u32| {
        let value = if kind == 3 { [short(value as u16), [0, 0]].concat() } else { long(value).to_vec() };
        [&short(tag)[..], &short(kind), &long(1), &value].concat()
    };
    [if big { &b"MM\0\x2a"[..] } else { b"II\x2a\0" }, &long(8), &short(2), &entry(0x112, 3, 6), &entry(0x8769, 4, 38), &long(999), &short(2), &entry(0xa002, 4, 6000), &entry(0xa003, 3, 4000), &long(0)].concat()
}
#[test]
fn files_there_and_back() {
    let size = (61, 43);
    let pixels: Vec<u32> = (0..61 * 43).map(|at| 0xff00_0000 | (at % 61 * 4) << 16 | (at / 61 * 5) << 8 | 90).collect();
    let profile: Vec<u8> = (0..150_000u32).map(|at| (at.wrapping_mul(at) >> 7) as u8).collect();
    for big in [false, true] {
        let fresh = file::fresh_exif(&exif(big), size).unwrap();
        let get = |at: usize| if big { u32::from_be_bytes(fresh[at..at + 4].try_into().unwrap()) } else { u32::from_le_bytes(fresh[at..at + 4].try_into().unwrap()) };
        let half = |at: usize| if big { u16::from_be_bytes([fresh[at], fresh[at + 1]]) } else { u16::from_le_bytes([fresh[at], fresh[at + 1]]) };
        assert!(half(18) == 1 && get(34) == 0 && get(48) == 61 && half(60) == 43);
        for format in [Format::Jpeg, Format::Png, Format::Bmp] {
            let data = file::write(&pixels, size, format, 92, Extras { density: Some(300), profile: Some(&profile), exif: Some(&fresh) }).unwrap();
            let back = file::read(&data).unwrap();
            assert!(back.format == format && back.size == size && !back.clear && back.density == Some(300), "{format:?} {:?}", back.density);
            if format != Format::Bmp {
                assert!(back.exif.as_ref() == Some(&fresh), "{format:?}");
                assert!(back.profile.as_ref() == Some(&profile), "{format:?} {:?}", back.profile.as_ref().map(Vec::len));
            }
            let most = back.pixels.iter().zip(&pixels).flat_map(|(a, b)| [16, 8, 0].map(|shift| (a >> shift & 255).abs_diff(b >> shift & 255))).max().unwrap();
            assert!(most <= if format == Format::Jpeg { 14 } else { 0 }, "{format:?} {most}");
        }
    }
    // Durchsichtiges bleibt in PNG und liegt in JPEG auf Weiß.
    let clear = vec![0u32; 64];
    let png = file::read(&file::write(&clear, (8, 8), Format::Png, 0, Extras::default()).unwrap()).unwrap();
    assert!(png.clear && png.pixels == clear && file::target(&png, None) == Format::Png && file::target(&png, Some(Format::Jpeg)) == Format::Jpeg);
    let jpeg = file::read(&file::write(&clear, (8, 8), Format::Jpeg, 90, Extras::default()).unwrap()).unwrap();
    assert!(jpeg.pixels.iter().all(|&one| one == 0xffff_ffff));
}
#[test]
fn broken_files() {
    for start in [&b""[..], b"BM", b"\xff\xd8\xff", b"\x89PNG\r\n\x1a\n", b"GIF89a", b"RIFF\0\0\0\0WEBP", b"II\x2a\0"] {
        assert!(file::read(start).is_none());
    }
    let good = exif(false);
    for length in 0..good.len() {
        let _ = file::fresh_exif(&good[..length], (1, 1));
    }
    let mut seed = 7u32;
    for _ in 0..4000 {
        let mut bad = good.clone();
        for _ in 0..3 {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let at = seed as usize / 65_536 % bad.len();
            bad[at] = (seed >> 8) as u8;
        }
        let _ = file::fresh_exif(&bad, (70_000, 5));
    }
}
/// Mit `GROESSE_BILD` an einer echten Datei, mit Zeit
#[test]
fn real_picture() {
    let Ok(path) = std::env::var("GROESSE_BILD") else { return };
    let data = std::fs::read(path).unwrap();
    let begun = std::time::Instant::now();
    let source = file::read(&data).unwrap();
    println!("{:?} {:?} {:?} Profil {:?} Exif {:?} gelesen in {:?}", source.format, source.size, source.density, source.profile.as_ref().map(Vec::len), source.exif.as_ref().map(Vec::len), begun.elapsed());
    for (name, wish) in [("klein", Wish::Longest(1920)), ("mini", Wish::Longest(400)), ("doppelt", Wish::Times(2))] {
        let begun = std::time::Instant::now();
        let Some(plan) = plan(source.size, source.dpi(), wish) else { continue };
        let done = Work::new(&source.pixels, source.size, plan, Method::Sharp).unwrap().all();
        let scaled = begun.elapsed();
        let out = file::write(&done, plan.size, Format::Jpeg, 85, Extras { density: source.density, profile: source.profile.as_deref(), exif: source.exif.as_deref().and_then(|exif| file::fresh_exif(exif, plan.size)).as_deref() }).unwrap();
        println!("{name}: {:?} gerechnet in {scaled:?}, mit Schreiben {:?}, {} KB", plan.size, begun.elapsed(), out.len() / 1024);
        std::fs::write(format!("{}/{name}.jpg", std::env::var("GROESSE_BILDER").unwrap()), out).unwrap();
    }
}
#[test]
fn jobs() {
    use crate::job::{copy_name, make, sample, Settings};
    let pixels: Vec<u32> = drawn(96).iter().map(|one| one | 0xff00_0000).collect();
    let data = file::write(&pixels, (96, 96), Format::Png, 0, Extras { exif: Some(&exif(false)), ..Extras::default() }).unwrap();
    let source = file::read(&data).unwrap();
    let settings = Settings { wish: Wish::Longest(48), method: Method::Sharp, format: None, quality: 85, exif: false };
    let made = make(&source, &settings, &|work| work.all()).unwrap();
    assert!(made.size == (48, 48) && made.format == Format::Png && file::read(&made.data).unwrap().exif.is_none());
    let kept = make(&source, &Settings { exif: true, format: Some(Format::Jpeg), ..settings }, &|work| work.all()).unwrap();
    assert!(file::read(&kept.data).unwrap().exif.is_some());
    // Abgebrochen
    assert!(make(&source, &settings, &|_| vec![]).is_err());
    // Ein Ausschnitt sieht aus wie dieselbe Stelle im ganzen Bild.
    let whole = Work::new(&source.pixels, source.size, plan((96, 96), 72, Wish::Times(3)).unwrap(), Method::Sharp).unwrap().all();
    let part = sample(&source, &grafik::Rect::sized(40, 0, 30, 20), 3, Method::Sharp).unwrap();
    for y in 0..60 {
        assert!(part[y * 90..][..90] == whole[y * 288 + 120..][..90], "Zeile {y}");
    }
    let taken = |name: &str| name == "Foto 10x20.JPG" || name == "Foto 10x20 (2).JPG";
    assert_eq!(copy_name("Foto.JPG", (10, 20), Format::Jpeg, &taken), "Foto 10x20 (3).JPG");
    assert_eq!(copy_name("Foto.a.webp", (10, 20), Format::Png, &taken), "Foto.a 10x20.png");
}
