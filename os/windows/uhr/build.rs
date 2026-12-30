// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeichnet die Symbole und legt sie als Ressource bei, damit sie im Startmenü und in der Taskleiste stehen.
use grafik::{mix, sign::{drawn, Stroke}, Canvas, Pixels, Rect, Surface};

const SIDES: [i32; 6] = [16, 20, 24, 32, 48, 128];

/// Das Blau der Uhr, oben etwas heller
const GROUND: [u32; 2] = [0x7d95f5, 0x3f58c4];
/// Das Blau von „Wohlbefinden“ und sein Herz
const CARE: [u32; 2] = [0x7089f0, 0x4460d0];
/// „Klang bearbeiten“, violett wie sein Hintergrund
const SOUND: [u32; 2] = [0x9a7cf2, 0x6a48d0];
/// Eine kleine Welle
const BARS: [Stroke; 5] = [Stroke::Line(&[(46, 80), (46, 120)]), Stroke::Line(&[(73, 54), (73, 146)]), Stroke::Line(&[(100, 38), (100, 162)]), Stroke::Line(&[(127, 64), (127, 136)]), Stroke::Line(&[(154, 84), (154, 116)])];
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Clock,
    Care,
    Sound,
}
const HEART: [Stroke; 4] = [Stroke::Curve([(100, 157), (100, 157), (42, 122), (42, 84)]), Stroke::Curve([(42, 84), (42, 50), (86, 41), (100, 72)]), Stroke::Curve([(100, 72), (114, 41), (158, 50), (158, 84)]),
    Stroke::Curve([(158, 84), (158, 122), (100, 157), (100, 157)])];

/// Ein weißer Ring, der fast voll ist, und zwei Zeiger, oder das Herz. `shape` = nur die Form, für die Durchsichtigkeit
fn draw(side: i32, kind: Kind, shape: bool) -> Surface {
    let mut image = Surface::new(side, side, 0).unwrap();
    if shape {
        Canvas::new(&mut image).rounded(&Rect::new(0, 0, side, side), side * 9 / 40, 0xffffff);
        return image;
    }
    let ground = match kind { Kind::Clock => GROUND, Kind::Care => CARE, Kind::Sound => SOUND };
    for y in 0..side {
        image.row(y).fill(mix(ground[0], ground[1], (y * 255 / side) as u32));
    }
    let mut canvas = Canvas::new(&mut image);
    // Sehr klein braucht es dickere Striche, sonst werden sie grau.
    let wide = if side < 32 { 24 } else { 18 };
    if kind == Kind::Sound {
        drawn(&mut canvas, &BARS, 0, 0, side, 0xffffff, wide);
        return image;
    }
    if kind == Kind::Care {
        drawn(&mut canvas, &HEART, 0, 0, side, 0xffffff, wide);
        return image;
    }
    drawn(&mut canvas, &[Stroke::Arc((100, 100), 62, 0, 360)], 0, 0, side, mix(0xffffff, GROUND[0], 130), wide);
    drawn(&mut canvas, &[Stroke::Arc((100, 100), 62, 0, 270), Stroke::Line(&[(100, 66), (100, 100), (124, 114)])], 0, 0, side, 0xffffff, wide);
    image
}
/// BITMAPINFOHEADER, Punkte von unten nach oben, dahinter die leere Maske
fn bitmap(side: i32, kind: Kind) -> Vec<u8> {
    let (colors, shape) = (draw(side, kind, false), draw(side, kind, true));
    let mut out = Vec::new();
    for value in [40, side as u32, 2 * side as u32, 1 | 32 << 16, 0, 0, 0, 0, 0, 0] {
        out.extend(value.to_le_bytes());
    }
    for y in (0..side).rev() {
        for (color, cover) in colors.read(y).iter().zip(shape.read(y)) {
            out.extend((color & 0xff_ffff | cover << 24).to_le_bytes());
        }
    }
    out.resize(out.len() + ((side + 31) / 32 * 4 * side) as usize, 0);
    out
}
/// Ein Eintrag einer .res-Datei
fn entry(out: &mut Vec<u8>, kind: u16, number: u16, data: &[u8]) {
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(32u32.to_le_bytes());
    for word in [0xffff, kind, 0xffff, number, 0, 0, 0x1010, 0x407, 0, 0, 0, 0] {
        out.extend(word.to_le_bytes());
    }
    out.extend(data);
    out.resize(out.len().next_multiple_of(4), 0);
}

fn write(name: &str, kind: Kind) {
    let (mut out, mut group) = (Vec::new(), vec![0u8, 0, 1, 0, SIDES.len() as u8, 0]);
    entry(&mut out, 0, 0, &[]);
    for (i, side) in SIDES.into_iter().enumerate() {
        let (data, number) = (bitmap(side, kind), i as u16 + 1);
        entry(&mut out, 3, number, &data);
        group.extend([side as u8, side as u8, 0, 0, 1, 0, 32, 0]);
        group.extend((data.len() as u32).to_le_bytes());
        group.extend(number.to_le_bytes());
    }
    entry(&mut out, 14, 1, &group);
    let path = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join(format!("{name}.res"));
    std::fs::write(&path, out).unwrap();
    println!("cargo:rustc-link-arg-bin={name}={}", path.display());
}
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    write("uhr", Kind::Clock);
    write("wohlbefinden", Kind::Care);
    write("klangbearbeiten", Kind::Sound);
    println!("cargo:rustc-link-arg=/ENTRY:start");
    println!("cargo:rustc-link-arg=/SUBSYSTEM:WINDOWS");
}
