// SPDX-License-Identifier: GPL-2.0-or-later
//! Arten von Dateien und ihre Symbole, gemeinsam für den Dateimanager und `shell32`, selbst gezeichnet und in jeder Größe scharf
#![no_std]
extern crate alloc;

use alloc::string::String;
use grafik::{mix, Canvas, Path};
use ordner::names;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Folder,
    File,
    Text,
    Picture,
    Sound,
    Video,
    Archive,
    Program,
    Library,
    Code,
    Print,
    Disk,
    /// Word und Ähnliches, Tabellen und Folien
    Paper,
    Sheet,
    Slides,
    /// Der Papierkorb, leer und voll. Den gibt es nur auf dem Schreibtisch.
    Bin,
    FullBin,
}
impl Kind {
    pub fn of(name: &[u16], folder: bool) -> Kind {
        if folder {
            return Kind::Folder;
        }
        let ending: String = names::text(name.get(names::ending(name, false) + 1..).unwrap_or(&[])).to_lowercase();
        match ending.as_str() {
            "exe" | "com" | "bat" | "cmd" | "msi" | "msix" | "appx" | "msixbundle" | "appxbundle" => Kind::Program,
            "dll" | "sys" | "ocx" | "cpl" => Kind::Library,
            "png" | "jpg" | "jpeg" | "gif" | "bmp" | "ico" | "webp" | "svg" | "tif" | "tiff" | "heic" | "avif" => Kind::Picture,
            "mp3" | "wav" | "flac" | "ogg" | "opus" | "m4a" | "aac" | "wma" | "mid" => Kind::Sound,
            "mp4" | "mkv" | "avi" | "mov" | "webm" | "wmv" | "m4v" | "mpg" | "mpeg" => Kind::Video,
            "7z" | "zip" | "rar" | "gz" | "xz" | "tar" | "bz2" | "cab" | "zst" | "tgz" | "tbz" | "tbz2" | "txz" | "tzst" => Kind::Archive,
            "iso" | "wim" | "img" | "vhd" | "vhdx" | "qcow2" => Kind::Disk,
            "txt" | "log" | "md" | "nfo" => Kind::Text,
            "doc" | "docx" | "docm" | "dotx" | "odt" | "rtf" => Kind::Paper,
            "xls" | "xlsx" | "xlsm" | "xltx" | "ods" | "csv" => Kind::Sheet,
            "ppt" | "pptx" | "pptm" | "ppsx" | "potx" | "odp" => Kind::Slides,
            "pdf" | "epub" | "xps" => Kind::Print,
            "ini" | "cfg" | "conf" | "xml" | "json" | "toml" | "yaml" | "yml" | "c" | "h" | "cpp" | "hpp" | "cs" | "rs" | "py" | "html" | "htm" | "css" | "js" | "ts" | "sh" | "ps1"
                | "java" | "go" | "lua" | "php" | "sql" | "reg" => Kind::Code,
            _ => Kind::File,
        }
    }
    /// Was in der Spalte „Art“ steht
    pub fn text(self, name: &[u16]) -> String {
        let ending = names::text(name.get(names::ending(name, self == Kind::Folder) + 1..).unwrap_or(&[])).to_uppercase();
        let known = match ending.as_str() {
            "DOC" | "DOCX" | "DOCM" => return "Word".into(),
            "XLS" | "XLSX" | "XLSM" => return "Excel".into(),
            "PPT" | "PPTX" | "PPTM" => return "PowerPoint".into(),
            "PDF" if self == Kind::Print => return "PDF".into(),
            "MD" if self == Kind::Text => return "Markdown".into(),
            _ => self,
        };
        let known = match known {
            Kind::Folder => "Ordner",
            Kind::File if ending.is_empty() => "Datei",
            Kind::File => return alloc::format!("{ending}-Datei"),
            Kind::Text => "Text",
            Kind::Picture => "Bild",
            Kind::Sound => "Ton",
            Kind::Video => "Video",
            Kind::Archive => "Archiv",
            Kind::Program => "Programm",
            Kind::Library => "Bibliothek",
            Kind::Code => "Code",
            Kind::Print | Kind::Paper => "Dokument",
            Kind::Sheet => "Tabelle",
            Kind::Slides => "Folien",
            Kind::Disk => "Abbild",
            Kind::Bin | Kind::FullBin => return "Papierkorb".into(),
        };
        if matches!(self, Kind::Folder | Kind::File | Kind::Program) { known.into() } else { alloc::format!("{known} ({ending})") }
    }
    pub fn color(self) -> u32 {
        match self {
            Kind::Folder => 0x2f8fe0,
            Kind::Picture => 0xe8628f,
            Kind::Sound => 0xe58a2b,
            Kind::Video => 0x8a5ce6,
            Kind::Archive => 0xb07a2a,
            Kind::Code => 0x1597a5,
            Kind::Print => 0xd9534f,
            Kind::Text => 0x86858e,
            Kind::Paper => 0x2f6fd0,
            Kind::Sheet => 0x1c8150,
            Kind::Slides => 0xd2603a,
            _ => 0x86858e,
        }
    }
}
/// Zeichnet das Symbol in ein Feld von `side` Punkten ab `x`, `y`. `back` ist die Farbe dahinter.
pub fn draw(canvas: &mut Canvas, kind: Kind, x: i32, y: i32, side: i32, tint: Option<u32>) {
    let color = tint.map_or(kind.color(), grafik::readable);
    // Stellen in Hundertsteln des Felds, gerechnet in 1/256 Punkt
    let at = |value: i32| value * side * 256 / 100;
    let place = |(px, py): (i32, i32)| (x * 256 + at(px), y * 256 + at(py));
    let shape = |canvas: &mut Canvas, points: &[(i32, i32)], color: u32| {
        let mut path = Path::default();
        path.polygon(points.iter().map(|&point| place(point)));
        canvas.path(path, color);
    };
    let round = |canvas: &mut Canvas, [left, top, right, bottom]: [i32; 4], radius: i32, color: u32| {
        canvas.path(rounded(place((left, top)), place((right, bottom)), at(radius)), color);
    };
    match kind {
        Kind::Bin | Kind::FullBin => bin(canvas, kind == Kind::FullBin, x, y, side, color),
        Kind::Folder => folder(canvas, color, x, y, side),
        Kind::Program | Kind::Library => {
            round(canvas, [8, 14, 92, 86], 10, mix(color, 0xffffff, 60));
            round(canvas, [12, 32, 88, 82], 6, 0xffffff);
            for dot in 0..3 {
                canvas.dot(place((20 + 11 * dot, 23)), at(3), 0xffffff, 255);
            }
            if kind == Kind::Library {
                round(canvas, [24, 44, 76, 50], 3, color);
                round(canvas, [24, 60, 60, 66], 3, color);
            } else {
                shape(canvas, &[(42, 43), (62, 57), (42, 71)], color);
            }
        }
        _ => {
            // Blatt mit umgeknickter Ecke
            let line = mix(color, 0xffffff, 110);
            shape(canvas, &[(18, 6), (62, 6), (84, 28), (84, 94), (18, 94)], line);
            shape(canvas, &[(21, 9), (60, 9), (81, 30), (81, 91), (21, 91)], 0xffffff);
            shape(canvas, &[(60, 7), (83, 30), (60, 30)], line);
            match kind {
                Kind::Picture => {
                    canvas.dot(place((38, 48)), at(6), mix(color, 0xffffff, 90), 255);
                    shape(canvas, &[(26, 80), (44, 60), (54, 70), (64, 58), (76, 80)], color);
                }
                Kind::Sound => {
                    round(canvas, [44, 42, 49, 74], 2, color);
                    round(canvas, [44, 40, 66, 47], 2, color);
                    round(canvas, [61, 42, 66, 68], 2, color);
                    canvas.dot(place((41, 74)), at(8), color, 255);
                    canvas.dot(place((58, 68)), at(8), color, 255);
                }
                Kind::Video => shape(canvas, &[(38, 42), (68, 60), (38, 78)], color),
                Kind::Archive => {
                    for tooth in 0..6 {
                        let left = if tooth % 2 == 0 { 43 } else { 51 };
                        round(canvas, [left, 12 + 9 * tooth, left + 8, 19 + 9 * tooth], 1, color);
                    }
                    round(canvas, [41, 66, 61, 84], 4, color);
                }
                Kind::Code => {
                    for (points, thick) in [([(44, 48), (31, 60), (44, 72)], 230), ([(58, 48), (71, 60), (58, 72)], 230)] {
                        for pair in points.windows(2) {
                            for step in 0..=24 {
                                let part = |from: i32, to: i32| (at(from) * (24 - step) + at(to) * step) / 24;
                                canvas.dot((x * 256 + part(pair[0].0, pair[1].0), y * 256 + part(pair[0].1, pair[1].1)), at(3).max(thick), color, 255);
                            }
                        }
                    }
                }
                Kind::Disk => {
                    canvas.dot(place((51, 60)), at(20), color, 255);
                    canvas.dot(place((51, 60)), at(6), 0xffffff, 255);
                }
                Kind::Sheet => {
                    round(canvas, [30, 46, 72, 80], 4, color);
                    for [left, top, right, bottom] in [[35, 51, 49, 60], [53, 51, 67, 60], [35, 65, 49, 75], [53, 65, 67, 75]] {
                        round(canvas, [left, top, right, bottom], 1, 0xffffff);
                    }
                }
                Kind::Slides => {
                    round(canvas, [30, 46, 72, 76], 4, color);
                    round(canvas, [36, 53, 58, 58], 1, 0xffffff);
                    round(canvas, [36, 63, 66, 67], 1, 0xffffff);
                }
                Kind::Text | Kind::Paper | Kind::Print | Kind::File => {
                    if kind == Kind::Print {
                        round(canvas, [21, 38, 81, 54], 0, color);
                    }
                    let lines: &[(i32, i32)] = match kind {
                        Kind::Text | Kind::Paper => &[(42, 70), (54, 70), (66, 70), (78, 54)],
                        Kind::Print => &[(64, 70), (76, 58)],
                        _ => &[],
                    };
                    for &(top, right) in lines {
                        round(canvas, [32, top, right, top + 5], 2, color);
                    }
                }
                _ => {}
            }
        }
    }
}
/// Ordner in dieser Farbe
pub fn folder(canvas: &mut Canvas, color: u32, x: i32, y: i32, side: i32) {
    let at = |value: i32| value * side * 256 / 100;
    let back = mix(color, 0x000000, 40);
    for ([left, top, right, bottom], radius, color) in [([6, 16, 48, 50], 8, back), ([6, 25, 94, 84], 8, back), ([6, 34, 94, 84], 8, color), ([6, 34, 94, 38], 2, mix(color, 0xffffff, 90))] {
        canvas.path(rounded((x * 256 + at(left), y * 256 + at(top)), (x * 256 + at(right), y * 256 + at(bottom)), at(radius)), color);
    }
}
/// Leer sieht man hinein, voll schauen Blätter heraus.
fn bin(canvas: &mut Canvas, full: bool, x: i32, y: i32, side: i32, color: u32) {
    // Stellen in Zehnteln eines Hundertstels
    let at = |value: i32| value * side * 256 / 1000;
    let place = |(px, py): (i32, i32)| (x * 256 + at(px), y * 256 + at(py));
    let (left, right) = ((160, 320), (840, 320));
    if full {
        for (sheet, lines) in [([(280, 340), (330, 80), (580, 140), (540, 360)], &[((380, 170), (510, 200)), ((360, 250), (480, 280))][..]),
            ([(500, 360), (580, 120), (780, 200), (700, 380)], &[((610, 210), (710, 250))][..])] {
            let mut path = Path::default();
            path.polygon(sheet.iter().map(|&point| place(point)));
            canvas.path(path, 0xffffff);
            (0..4).for_each(|i| stroke(canvas, place(sheet[i]), place(sheet[(i + 1) % 4]), at(13), 0xb9b8c0));
            let ink = if lines.len() > 1 { 0x8a5ce6 } else { 0x1f9d76 };
            lines.iter().for_each(|&(from, to)| stroke(canvas, place(from), place(to), at(15), ink));
        }
    } else {
        let mut path = Path::default();
        let (from, to) = (place(left), place(right));
        path.go(from.0, from.1);
        path.curve(place((160, 227)), place((840, 227)), to);
        path.curve(place((840, 413)), place((160, 413)), from);
        path.close();
        canvas.path(path, 0x55545c);
    }
    let rim = [place((160, 413)), place((840, 413))];
    let (from, to) = (place(left), place(right));
    let mut path = Path::default();
    path.go(from.0, from.1);
    path.curve(rim[0], rim[1], to);
    let down = place((770, 870));
    path.line(down.0, down.1);
    path.quad(place((760, 940)), place((690, 940)));
    let next = place((310, 940));
    path.line(next.0, next.1);
    path.quad(place((240, 940)), place((230, 870)));
    path.close();
    canvas.path(path, color);
    for (from, to) in [((370, 520), (395, 820)), ((500, 530), (500, 830)), ((630, 520), (605, 820))] {
        stroke(canvas, place(from), place(to), at(22), mix(color, 0xffffff, 153));
    }
    // Vorderer Rand, auf der Kurve abgelaufen
    let point = |step: i32| {
        let (t, rest) = (i64::from(step), i64::from(24 - step));
        let part = |a: i32, b: i32, c: i32, d: i32| {
            ((i64::from(a) * rest * rest * rest + 3 * i64::from(b) * rest * rest * t + 3 * i64::from(c) * rest * t * t + i64::from(d) * t * t * t) / 13_824) as i32
        };
        (part(from.0, rim[0].0, rim[1].0, to.0), part(from.1, rim[0].1, rim[1].1, to.1))
    };
    (0..24).for_each(|step| stroke(canvas, point(step), point(step + 1), at(25), mix(color, 0xffffff, 128)));
}
/// Linie mit runden Enden, `half` ist die halbe Dicke, alles in 1/256 Punkt.
fn stroke(canvas: &mut Canvas, from: (i32, i32), to: (i32, i32), half: i32, color: u32) {
    let (across, down) = (i64::from(to.0 - from.0), i64::from(to.1 - from.1));
    let length = (across * across + down * down).isqrt().max(1);
    let (x, y) = ((-down * i64::from(half) / length) as i32, (across * i64::from(half) / length) as i32);
    let mut path = Path::default();
    path.polygon([(from.0 + x, from.1 + y), (to.0 + x, to.1 + y), (to.0 - x, to.1 - y), (from.0 - x, from.1 - y)]);
    canvas.path(path, color);
    canvas.dot(from, half, color, 255);
    canvas.dot(to, half, color, 255);
}
/// Der kleine Pfeil einer Verknüpfung, unten links auf einem Symbol derselben Größe
pub fn arrow(canvas: &mut Canvas, x: i32, y: i32, side: i32) {
    // Zehntel eines Punkts bei 48 Punkten Seite, das Kästchen ist 18 groß und steht einen über.
    let at = |value: i32| value * side * 256 / 480;
    let place = |(px, py): (i32, i32)| (x * 256 + at(px - 10), y * 256 + at(py + 310));
    canvas.path(rounded(place((0, 0)), place((180, 180)), at(55)), 0xc4c4cc);
    canvas.path(rounded(place((10, 10)), place((170, 170)), at(45)), 0xffffff);
    for (from, to) in [((55, 125), (115, 65)), ((70, 60), (120, 60)), ((120, 60), (120, 110))] {
        stroke(canvas, place(from), place(to), at(9), 0x1b1a1f);
    }
}
/// Rechteck mit runden Ecken an beliebigen Stellen in 1/256 Punkt
fn rounded((left, top): (i32, i32), (right, bottom): (i32, i32), radius: i32) -> Path {
    let radius = radius.min((right - left) / 2).min((bottom - top) / 2);
    let mut path = Path::default();
    path.go(left + radius, top);
    for (corner, end) in [((right, top), (right, top + radius)), ((right, bottom), (right - radius, bottom)), ((left, bottom), (left, bottom - radius)), ((left, top), (left + radius, top))] {
        let start = match corner {
            (x, y) if (x, y) == (right, top) => (right - radius, top),
            (x, y) if (x, y) == (right, bottom) => (right, bottom - radius),
            (x, y) if (x, y) == (left, bottom) => (left + radius, bottom),
            _ => (left, top + radius),
        };
        path.line(start.0, start.1);
        path.quad(corner, end);
    }
    path.close();
    path
}
