// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeichnet das Symbol und legt es als Ressource bei, damit es im Startmenü und in der Taskleiste steht.
use grafik::{Canvas, Rect, Surface};

const SIDES: [i32; 6] = [16, 20, 24, 32, 48, 128];

/// Drei Schieberegler auf dunklem Grund: Hier stellt man ein, was andere benutzen. `shape` = nur die Form, für die Durchsichtigkeit
fn draw(side: i32, shape: bool) -> Surface {
    const BACK: u32 = 0x5f5d66;
    let mut image = Surface::new(side, side, if shape { 0 } else { BACK }).unwrap();
    let mut canvas = Canvas::new(&mut image);
    if shape {
        canvas.rounded(&Rect::new(0, 0, side, side), side * 9 / 40, 0xffffff);
        return image;
    }
    // In Hundertsteln der Seite. Die Höhen sind ganze Punkte, sonst wären die Kanten unscharf.
    let at = |value: i32| (value * side + 50) / 100;
    let (line, knob) = (at(7).max(1), at(17).max(3));
    let step = at(24);
    for (i, place) in [66, 34, 56].into_iter().enumerate() {
        let middle = side / 2 + (i as i32 - 1) * step;
        canvas.rounded(&Rect::sized(at(20), middle - line / 2, side - 2 * at(20), line), line / 2, 0xffffff);
        let dot = Rect::sized(at(place) - knob / 2, middle - line / 2 + (line - knob) / 2, knob, knob);
        // Ein Rand in der Farbe des Grunds trennt Knopf und Linie.
        canvas.rounded(&dot.grown(at(4).max(1)), knob / 2 + at(4).max(1), BACK);
        canvas.rounded(&dot, knob / 2, [0x5cc8d6, 0xffb45c, 0x8fa4ff][i]);
    }
    image
}
/// BITMAPINFOHEADER, Punkte von unten nach oben, dahinter die leere Maske
fn bitmap(side: i32) -> Vec<u8> {
    let (colors, shape) = (draw(side, false), draw(side, true));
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

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let (mut out, mut group) = (Vec::new(), vec![0u8, 0, 1, 0, SIDES.len() as u8, 0]);
    entry(&mut out, 0, 0, &[]);
    for (i, side) in SIDES.into_iter().enumerate() {
        let (data, number) = (bitmap(side), i as u16 + 1);
        entry(&mut out, 3, number, &data);
        group.extend([side as u8, side as u8, 0, 0, 1, 0, 32, 0]);
        group.extend((data.len() as u32).to_le_bytes());
        group.extend(number.to_le_bytes());
    }
    entry(&mut out, 14, 1, &group);
    let path = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("symbol.res");
    std::fs::write(&path, out).unwrap();
    println!("cargo:rustc-link-arg={}", path.display());
    println!("cargo:rustc-link-arg=/ENTRY:start");
    println!("cargo:rustc-link-arg=/SUBSYSTEM:WINDOWS");
}
