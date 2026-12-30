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
use truetype::layout::{is_mark, names, place, replace, Feature, Glyph};
fn line(font: &Font, text: &str, features: &[Feature]) -> Vec<Glyph> {
    let mut line: Vec<Glyph> = text.chars().enumerate().map(|(i, c)| Glyph { glyph: font.glyph(c.into()), from: i as u32, ..Glyph::default() }).collect();
    replace(font, &mut line, false, b"latn", b"DEU ", features);
    place(font, &mut line, 0, false, b"latn", b"DEU ", features);
    line
}
fn feature(name: &[u8; 4], value: u32) -> [Feature; 1] {
    [Feature { name: *name, value, from: 0, to: u32::MAX }]
}
#[test]
fn letters_move_closer() {
    let font = Font::new(SANS, 0).unwrap();
    let width = |features: &[Feature]| line(&font, "AVAT", features).iter().map(|one| one.step).sum::<i32>();
    let plain: i32 = "AVAT".chars().map(|c| i32::from(font.step(font.glyph(c.into())).0)).sum();
    assert_eq!(width(&feature(b"kern", 0)), plain);
    assert!(width(&[]) < plain);
}
#[test]
fn accents_sit_on_their_letter() {
    let font = Font::new(SANS, 0).unwrap();
    let all = line(&font, "x\u{308}\u{301}y", &[]);
    assert_eq!(all.len(), 4);
    assert!(is_mark(&font, all[1].glyph) && is_mark(&font, all[2].glyph) && !is_mark(&font, all[0].glyph));
    assert_eq!([all[1].step, all[2].step], [0, 0]);
    // Beide liegen über der Breite von „x“, nicht dahinter.
    assert!(all[1].offset[0] < 0 && all[2].offset[0] < 0, "{all:?}");
}
#[test]
fn features_change_glyphs() {
    let font = Font::new(SANS, 0).unwrap();
    assert!(names(&font, b"latn", b"DEU ").contains(b"frac"));
    let numbers = |features: &[Feature]| line(&font, "1/2", features).iter().map(|one| one.glyph).collect::<Vec<_>>();
    assert_ne!(numbers(&feature(b"frac", 1)), numbers(&[]));
    // Nur die erste Stelle
    let part = [Feature { name: *b"sups", value: 1, from: 0, to: 1 }];
    let (some, plain) = (line(&font, "11", &part), line(&font, "11", &[]));
    assert!(some[0].glyph != plain[0].glyph && some[1].glyph == plain[1].glyph);
}
/// Kaputte Tabellen dürfen den Satz verderben, aber weder abstürzen noch hängen.
#[test]
fn layout_survives_damage() {
    let start = |name: &[u8; 4]| {
        let entry = SANS[12..].chunks_exact(16).find(|entry| entry.starts_with(name)).unwrap();
        [8, 12].map(|at| u32::from_be_bytes(entry[at..at + 4].try_into().unwrap()) as usize)
    };
    let tables = [start(b"GSUB"), start(b"GPOS"), start(b"GDEF")];
    let mut random = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = |below: usize| {
        random ^= random << 13;
        random ^= random >> 7;
        random ^= random << 17;
        (random % below as u64) as usize
    };
    let wishes = [b"aalt", b"frac", b"ordn", b"sups"].map(|name| Feature { name: *name, value: 1, from: 0, to: u32::MAX });
    for _ in 0..3000 {
        let mut data = SANS.to_vec();
        for _ in 0..1 + next(10) {
            let [from, length] = tables[next(3)];
            let at = from + if next(2) == 0 { next(length.min(200)) } else { next(length) };
            data[at] = next(256) as u8;
        }
        let font = Font::new(&data, 0).unwrap();
        line(&font, "AVATAR a\u{308}\u{301}x\u{330} 1\u{2044}2 fi 1a", &wishes);
        names(&font, b"grek", b"dflt");
    }
}
