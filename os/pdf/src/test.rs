// SPDX-License-Identifier: GPL-2.0-or-later
use crate::*;

static SANS: &[u8] = include_bytes!("../../grafik/schrift/UwUSans-Regular.ttf");

fn letters(text: &str, size: f32) -> Vec<Letter> {
    let font = truetype::Font::new(SANS, 0).unwrap();
    text.chars().map(|c| {
        let glyph = font.glyph(c.into());
        (glyph, c, (f32::from(font.step(glyph).0) * size / f32::from(font.units()) + 0.5) as i32 as f32)
    }).collect()
}
fn sample() -> Pdf {
    let mut pdf = Pdf::new("Prüfung (1) \\");
    pdf.page(4961, 7016, 600);
    pdf.text(SANS, 200.0, (400.0, 600.0), (1.0, 0.0), 0.0, &letters("Grüße aus NyuOS: ÄÖÜ äöü ß é", 200.0), 0x102030);
    pdf.text(SANS, 100.0, (400.0, 900.0), (1.0, 0.0), 0.2, &letters("Kursiv geschrieben", 100.0), 0xc02040);
    pdf.text(SANS, 100.0, (3000.0, 2400.0), (0.0, -1.0), 0.0, &letters("Von unten nach oben", 100.0), 0);
    pdf.fill(&[400, 1000, 2000, 1400], 0x4b69d6);
    pdf.mix(Mix::Multiply, 255);
    pdf.fill(&[1500, 1200, 2500, 1600], 0xffd000);
    pdf.mix(Mix::Cover, 128);
    pdf.fill(&[2200, 1000, 2700, 1400], 0xd02040);
    pdf.mix(Mix::Cover, 255);
    pdf.shape(&[vec![(400.0, 1800.0), (1400.0, 1800.0), (900.0, 2600.0)], vec![(700.0, 1950.0), (1100.0, 1950.0), (900.0, 2300.0)]], 0x208060, true);
    pdf.line((400.0, 2800.0), (2600.0, 2800.0), 8.0, 0, &[60, 40], 0);
    let pixels: Vec<u32> = (0..64 * 32).map(|i| (i % 64 * 4) << 16 | (i / 64 * 8) << 8 | 0x40).collect();
    let alpha: Vec<u8> = (0..64 * 32).map(|i| if (i % 64i32 - 32).pow(2) / 4 + (i / 64 - 16).pow(2) < 250 { 255 } else { 0 }).collect();
    pdf.image((64, 32), &pixels, None, [(400.0, 3000.0), (1280.0, 0.0), (0.0, 640.0)]);
    pdf.image((64, 32), &pixels, Some(&alpha), [(1900.0, 3000.0), (1280.0, 0.0), (0.0, 640.0)]);
    pdf.clip(Some(&[[400, 3800, 900, 4300], [1000, 4000, 1500, 4500]]));
    pdf.fill(&[0, 0, 4961, 7016], 0x9060c0);
    pdf.clip(None);
    pdf.page(7016, 4961, 600);
    pdf.text(SANS, 200.0, (400.0, 600.0), (1.0, 0.0), 0.0, &letters("Zweite Seite, quer", 200.0), 0);
    pdf
}
fn find(data: &[u8], text: &str) -> Vec<usize> {
    data.windows(text.len()).enumerate().filter(|(_, part)| *part == text.as_bytes()).map(|(at, _)| at).collect()
}
#[test]
fn table_names_every_object() {
    let file = sample().finish();
    if let Some(path) = option_env!("PDF_PROBE") {
        extern crate std;
        std::fs::write(path, &file).unwrap();
    }
    let start = *find(&file, "\nxref\n").last().unwrap() + 1;
    let table = core::str::from_utf8(&file[start..]).unwrap();
    let mut lines = table.lines().skip(1);
    let count: usize = lines.next().unwrap().strip_prefix("0 ").unwrap().parse().unwrap();
    lines.next();
    for number in 1..count {
        let place: usize = lines.next().unwrap()[..10].parse().unwrap();
        assert!(file[place..].starts_with(format!("{number} 0 obj\n").as_bytes()), "{number}");
    }
    assert!(table.contains(&format!("startxref\n{start}\n%%EOF")));
    assert_eq!(find(&file, "/Type /Page ").len(), 2);
    // Dieselbe Schrift steht nur einmal darin, der Titel nie lesbar im Klartext.
    assert_eq!((find(&file, "/FontFile2").len(), find(&file, "Prüfung").len()), (1, 0));
}
#[test]
fn keeps_only_used_letters() {
    let font = truetype::Font::new(SANS, 0).unwrap();
    let mut pdf = Pdf::new("");
    pdf.page(100, 100, 72);
    pdf.text(SANS, 10.0, (0.0, 0.0), (1.0, 0.0), 0.0, &letters("Ä", 10.0), 0);
    let small = pdf.finish();
    assert!(small.len() < SANS.len() / 3, "{}", small.len());
    // Ein Umlaut besteht aus zwei Teilen, beide müssen mit.
    assert!(font.parts(font.glyph('Ä'.into())).len() != 1);
}
#[test]
fn numbers_are_plain() {
    let show = |value: f32| format!("{}", Number(value));
    assert_eq!((show(1e-9), show(-1e-9), show(0.12), show(-3.5), show(100.0), show(f32::NAN)), ("0".into(), "0".into(), "0.12".into(), "-3.5".into(), "100".into(), "0".into()));
}
#[test]
fn nothing_without_a_page() {
    let mut pdf = Pdf::new("");
    pdf.fill(&[0, 0, 5, 5], 0);
    pdf.clip(Some(&[]));
    pdf.end();
    assert!(pdf.pages() == 0 && find(&pdf.finish(), "/Count 0").len() == 1);
}
