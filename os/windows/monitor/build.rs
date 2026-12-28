// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeichnet das Symbol und legt es als Ressource bei, damit es im Startmenü und in der Taskleiste steht.
use grafik::{Canvas, Rect, Surface};

const SIDES: [i32; 6] = [16, 20, 24, 32, 48, 128];

/// Eine Messkurve auf dunklem Grund wie bei den Einstellungen. `shape` = nur die Form, für die Durchsichtigkeit
fn draw(side: i32, shape: bool) -> Surface {
    let mut image = Surface::new(side, side, if shape { 0 } else { 0x1b1a1f }).unwrap();
    let mut canvas = Canvas::new(&mut image);
    if shape {
        canvas.rounded(&Rect::new(0, 0, side, side), side * 9 / 40, 0xffffff);
        return image;
    }
    // Punkte in Hundertsteln der Seite. Dicht gesetzte runde Punkte ergeben einen Strich mit runden Enden.
    let line = [(17, 53), (33, 53), (43, 28), (58, 74), (67, 53), (83, 53)];
    let colors = [0xff6b9a, 0xff6b9a, 0xffc23d, 0x3ddc84, 0x4aa8ff];
    let radius = (side * 256 * 4 / 100).max(210);
    for (part, color) in line.windows(2).zip(colors) {
        let steps = side * 2;
        for i in 0..=steps {
            let at = |from: i32, to: i32| (from * (steps - i) + to * i) * side * 256 / steps / 100;
            canvas.dot((at(part[0].0, part[1].0), at(part[0].1, part[1].1)), radius, color, 255);
        }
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
