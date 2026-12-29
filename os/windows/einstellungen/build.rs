// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeichnet das Symbol und legt es als Ressource bei, damit es im Startmenü und in der Taskleiste steht.
use grafik::{Canvas, Rect, Surface};

const SIDES: [i32; 6] = [16, 20, 24, 32, 48, 128];

/// Drei Schieberegler auf dunklem Grund wie bei der Konsole. `ink` = nur die Form, für die Durchsichtigkeit
fn draw(side: i32, shape: bool) -> Surface {
    let mut image = Surface::new(side, side, if shape { 0 } else { 0x1b1a1f }).unwrap();
    let mut canvas = Canvas::new(&mut image);
    if shape {
        canvas.rounded(&Rect::new(0, 0, side, side), side * 9 / 40, 0xffffff);
        return image;
    }
    for (i, (place, color)) in [(62, 0xff6b9a), (36, 0xffc23d), (68, 0x4aa8ff)].into_iter().enumerate() {
        let middle = side * (27 + 23 * i as i32) / 100;
        let (line, knob) = ((side / 16).max(1), (side * 9 / 100).max(2));
        canvas.rounded(&Rect::new(side / 5, middle - line / 2, side - side / 5, middle - line / 2 + line), line / 2, 0x86858e);
        let x = side * place / 100;
        canvas.rounded(&Rect::new(x - knob, middle - knob, x + knob, middle + knob), knob, color);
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

/// Was Git dazu sagt. `None` ohne Git, zum Beispiel aus einem ZIP von GitHub
fn git(arguments: &[&str]) -> Option<String> {
    let out = std::process::Command::new("git").args(arguments).current_dir("../..").output().ok()?;
    let text = String::from_utf8(out.stdout).ok()?.trim().to_string();
    (out.status.success() && !text.is_empty()).then_some(text)
}
/// Version, Build und Tag der letzten Änderung von NyuOS und seinen Teilen, siehe `teile.txt`
fn versions() {
    println!("cargo:rerun-if-changed=../../teile.txt");
    let full = std::env::var("CARGO_PKG_VERSION").unwrap();
    let (number, preview) = full.split_once('-').map_or((&full[..], false), |(number, _)| (number, true));
    // Die erste Fassung eines Monats heißt nur nach ihm.
    let name = format!("{}{}", number.strip_suffix(".0").unwrap_or(number), if preview { " Vorschau" } else { "" });
    let build = git(&["rev-list", "--count", "HEAD"]).map_or(String::new(), |count| format!(", Build {count}"));
    println!("cargo:rustc-env=FASSUNG={name}{build}");
    let list = std::fs::read_to_string("../../teile.txt").unwrap();
    let parts: Vec<[String; 3]> = list.lines().filter(|line| !line.is_empty() && !line.starts_with('#')).map(|line| {
        let [name, version, folders] = line.split('|').map(str::trim).collect::<Vec<_>>().try_into().expect("teile.txt: Name | Version | Ordner");
        let folders: Vec<&str> = folders.split(' ').collect();
        let ask = |arguments: &[&str]| git(&[arguments, &["HEAD", "--"], &folders].concat());
        let build = ask(&["rev-list", "--count"]).map_or(String::new(), |count| format!(".{count}"));
        [name.to_string(), format!("{version}{build}"), ask(&["log", "-1", "--format=%cd", "--date=format:%d.%m.%Y"]).unwrap_or_default()]
    }).collect();
    let path = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("teile.rs");
    std::fs::write(path, format!("&{parts:?}")).unwrap();
}

fn main() {
    versions();
    println!("cargo:rerun-if-changed=build.rs");
    // Der Stand ist der Tag der letzten Änderung, die eingecheckt ist. Ohne Git steht dort nur, dass er fehlt.
    println!("cargo:rerun-if-changed=../../../.git/logs/HEAD");
    println!("cargo:rustc-env=STAND={}", git(&["log", "-1", "--format=%cd", "--date=format:%d.%m.%Y"]).as_deref().unwrap_or("unbekanntem Tag"));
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
