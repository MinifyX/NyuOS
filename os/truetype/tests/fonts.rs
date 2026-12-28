// SPDX-License-Identifier: GPL-2.0-or-later
use truetype::{paint::Shape, Font};

const SANS: &[u8] = include_bytes!("../../grafik/schrift/UwUSans-Regular.ttf");

#[test]
fn reads_our_font() {
    let font = Font::new(SANS, 0).unwrap();
    assert_eq!((font.units(), font.style(), font.is_symbol()), (1000, (400, 5, false), false));
    assert!(font.glyph('A'.into()) != 0 && font.glyph('ä'.into()) != 0 && font.glyph(0x4e00) == 0);
    assert_eq!(String::from_utf16(&font.names(1)[0].1).unwrap(), "UwU Sans");
    assert!(font.ranges().iter().any(|&(first, last)| (first..=last).contains(&65)));
}
#[test]
fn fills_what_the_outline_covers() {
    let font = Font::new(SANS, 0).unwrap();
    for c in "AÄgo8@".chars() {
        let mut shape = Shape::new([0.05, 0.0, 0.0, -0.05, 10.0, 60.0]);
        assert!(font.outline(font.glyph(c.into()), &mut shape), "{c}");
        let bounds = shape.bounds().unwrap();
        let image = shape.fill(0, 0, 90, 90).unwrap();
        for (i, &part) in image.iter().enumerate() {
            let (x, y) = ((i % 90) as f32, (i / 90) as f32);
            assert!((0.0..=1.0).contains(&part));
            let inside = x + 1.0 > bounds[0] && x < bounds[2] && y + 1.0 > bounds[1] && y < bounds[3];
            assert!(inside || part < 0.001, "{c} {x} {y} {part}");
        }
        assert!(image.iter().any(|&part| part > 0.9), "{c}");
    }
}
#[test]
fn a_box_is_exact() {
    use truetype::Pen;
    let mut shape = Shape::new([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    shape.go(0.5, 0.25);
    shape.line(2.25, 0.25);
    shape.line(2.25, 2.0);
    shape.line(0.5, 2.0);
    shape.close();
    let image = shape.fill(0, 0, 3, 3).unwrap();
    let right = [0.375, 0.75, 0.1875, 0.5, 1.0, 0.25, 0.0, 0.0, 0.0];
    assert!(image.iter().zip(right).all(|(a, b)| (a - b).abs() < 1e-5), "{image:?}");
}
/// Kaputte Dateien dürfen alles liefern, nur nicht abstürzen oder hängen.
#[test]
fn survives_damage() {
    let mut random = 0x1234_5678_9abc_def1u64;
    let mut next = |below: usize| {
        random ^= random << 13;
        random ^= random >> 7;
        random ^= random << 17;
        (random % below as u64) as usize
    };
    for round in 0..3000 {
        let mut data = SANS.to_vec();
        for _ in 0..1 + next(12) {
            // Oft in den Verzeichnissen am Anfang, dort tut es am meisten weh.
            let at = if next(2) == 0 { next(300) } else { next(data.len()) };
            data[at] = next(256) as u8;
        }
        if round % 4 == 0 {
            data.truncate(next(SANS.len()));
        }
        let Some(font) = Font::new(&data, 0) else { continue };
        font.metrics();
        font.names(4);
        if round % 20 == 0 {
            font.ranges();
        }
        for _ in 0..30 {
            let glyph = next(500) as u16;
            let mut shape = Shape::new([0.02, 0.0, 0.0, -0.02, 0.0, 0.0]);
            font.outline(glyph, &mut shape);
            (font.step(glyph), font.bounds(glyph), font.glyph(next(0x11_0000) as u32));
            if shape.bounds().is_some() {
                shape.fill(-20, -20, 60, 60);
            }
        }
    }
}
