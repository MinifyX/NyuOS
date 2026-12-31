// SPDX-License-Identifier: GPL-2.0-or-later
//! Die farbigen Felder mit weißem Zeichen, an denen man die Bereiche der Einstellungen erkennt.
//!
//! Alle Zeichen sind gleich dick und liegen auf einem Netz aus 24 mal 24 Feldern. Eine Linie ist zwei Felder breit und liegt mit ihrer
//! Mitte auf einer ganzen, am besten ungeraden Zahl. So fallen ihre Kanten bei 100, 150 und 200 Prozent genau auf Bildpunkte.
use crate::{mix, sign::{self, Stroke}, Canvas, Color, Path, Rect};

/// Kopf und eine Figur mit ausgebreiteten Armen
pub const HUMAN: &[Stroke] = &[Stroke::Dot((100, 54), 16), Stroke::Line(&[(50, 85), (100, 93), (150, 85)]), Stroke::Line(&[(100, 92), (100, 121), (77, 163)]), Stroke::Line(&[(100, 121), (123, 163)])];

/// Von Zehnteln eines Felds in das Maß der Zeichen, das 200 breit ist
const fn on(tenths: i32) -> i32 {
    (tenths * 5 + 3) / 6
}
const fn at(x: i32, y: i32) -> (i32, i32) {
    (on(x), on(y))
}
const WIDE: i32 = on(20);
/// Viertelkreis um eine Ecke, `from` in Grad
const fn turn(x: i32, y: i32, radius: i32, from: i32) -> Stroke {
    Stroke::Arc(at(x, y), on(radius), from, 90)
}

/// In der Reihenfolge, in der die Bereiche links stehen. Danach das für alle im Admin Center.
const SIGNS: [&[Stroke]; 14] = [
    // Aussehen: ein Bild mit Sonne und Berg
    &[Stroke::Line(&[at(70, 60), at(170, 60)]), turn(170, 80, 20, 0), Stroke::Line(&[at(190, 80), at(190, 160)]), turn(170, 160, 20, 90), Stroke::Line(&[at(170, 180), at(70, 180)]), turn(70, 160, 20, 180),
        Stroke::Line(&[at(50, 160), at(50, 80)]), turn(70, 80, 20, 270), Stroke::Dot(at(150, 100), on(14)), Stroke::Line(&[at(50, 160), at(95, 115), at(155, 175)])],
    // Bildschirm auf einem Fuß
    &[Stroke::Line(&[at(70, 50), at(170, 50)]), turn(170, 70, 20, 0), Stroke::Line(&[at(190, 70), at(190, 130)]), turn(170, 130, 20, 90), Stroke::Line(&[at(170, 150), at(70, 150)]), turn(70, 130, 20, 180),
        Stroke::Line(&[at(50, 130), at(50, 70)]), turn(70, 70, 20, 270), Stroke::Line(&[at(120, 150), at(120, 190)]), Stroke::Line(&[at(90, 190), at(150, 190)])],
    // Ton: Lautsprecher und eine Welle
    &[Stroke::Line(&[at(50, 100), at(75, 100), at(110, 65), at(110, 175), at(75, 140), at(50, 140), at(50, 100)]), Stroke::Arc(at(110, 120), on(40), 45, 90), Stroke::Arc(at(110, 120), on(78), 48, 84)],
    // Tastatur
    &[Stroke::Line(&[at(60, 70), at(180, 70)]), turn(180, 90, 20, 0), Stroke::Line(&[at(200, 90), at(200, 150)]), turn(180, 150, 20, 90), Stroke::Line(&[at(180, 170), at(60, 170)]), turn(60, 150, 20, 180),
        Stroke::Line(&[at(40, 150), at(40, 90)]), turn(60, 90, 20, 270), Stroke::Dot(at(80, 105), on(11)), Stroke::Dot(at(120, 105), on(11)), Stroke::Dot(at(160, 105), on(11)), Stroke::Line(&[at(90, 140), at(150, 140)])],
    // Konto: Kopf und Schultern
    &[Stroke::Arc(at(120, 85), on(35), 0, 360), Stroke::Line(&[at(60, 190), at(60, 180)]), Stroke::Curve([at(60, 180), at(60, 135), at(180, 135), at(180, 180)]), Stroke::Line(&[at(180, 180), at(180, 190)]), Stroke::Line(&[at(60, 190), at(180, 190)])],
    // Speicher: zwei Laufwerke übereinander
    &[Stroke::Line(&[at(50, 50), at(190, 50), at(190, 110), at(50, 110), at(50, 50)]), Stroke::Line(&[at(50, 110), at(50, 190), at(190, 190), at(190, 110)]), Stroke::Line(&[at(50, 130), at(190, 130)]),
        Stroke::Dot(at(155, 80), on(12)), Stroke::Dot(at(155, 160), on(12))],
    // Netzwerk: eins oben, zwei unten
    &[Stroke::Line(&[at(100, 50), at(140, 50), at(140, 80), at(100, 80), at(100, 50)]), Stroke::Line(&[at(50, 160), at(90, 160), at(90, 190), at(50, 190), at(50, 160)]), Stroke::Line(&[at(150, 160), at(190, 160), at(190, 190), at(150, 190), at(150, 160)]),
        Stroke::Line(&[at(120, 80), at(120, 120)]), Stroke::Line(&[at(70, 160), at(70, 120), at(170, 120), at(170, 160)])],
    // Datum und Uhrzeit
    &[Stroke::Arc(at(120, 120), on(70), 0, 360), Stroke::Line(&[at(120, 80), at(120, 120), at(150, 135)])],
    // Energie
    &[Stroke::Line(&[at(130, 45), at(65, 130), at(115, 130), at(110, 195), at(175, 110), at(125, 110), at(130, 45)])],
    HUMAN,
    // Standardprogramme: vier Kacheln, eine davon gewählt
    &[Stroke::Line(&[at(50, 50), at(100, 50), at(100, 100), at(50, 100), at(50, 50)]), Stroke::Line(&[at(50, 140), at(100, 140), at(100, 190), at(50, 190), at(50, 140)]), Stroke::Line(&[at(140, 50), at(190, 50), at(190, 100), at(140, 100), at(140, 50)]),
        Stroke::Line(&[at(135, 168), at(155, 188), at(195, 142)])],
    // Datenschutz: ein Schild
    &[Stroke::Line(&[at(120, 45), at(180, 65), at(180, 115)]), Stroke::Curve([at(180, 115), at(180, 155), at(155, 180), at(120, 195)]), Stroke::Curve([at(120, 195), at(85, 180), at(60, 155), at(60, 115)]), Stroke::Line(&[at(60, 115), at(60, 65), at(120, 45)])],
    // Über dieses System
    &[Stroke::Dot(at(120, 70), on(15)), Stroke::Line(&[at(100, 110), at(120, 110), at(120, 180)]), Stroke::Line(&[at(95, 180), at(145, 180)])],
    // Admin Center: zwei Regler
    &[Stroke::Line(&[at(45, 85), at(115, 85)]), Stroke::Arc(at(140, 85), on(25), 0, 360), Stroke::Line(&[at(165, 85), at(195, 85)]),
        Stroke::Line(&[at(45, 155), at(75, 155)]), Stroke::Arc(at(100, 155), on(25), 0, 360), Stroke::Line(&[at(125, 155), at(195, 155)])],
];

/// `page` zählt die Bereiche wie in den Einstellungen links. Entworfen sind die Felder 24 mal 24 groß.
pub fn badge(canvas: &mut Canvas, page: usize, left: i32, top: i32, side: i32, back: Color) {
    plate(canvas, SIGNS[page.min(SIGNS.len() - 1)], (left, top), side, back, WIDE);
}
/// Dasselbe Feld mit einem beliebigen Zeichen, `wide` ist die Dicke seiner Linien
pub fn plate(canvas: &mut Canvas, sign: &[Stroke], (left, top): (i32, i32), side: i32, back: Color, wide: i32) {
    let scale = canvas.scale();
    let (x, y, size) = (scale.to(left), scale.to(top), scale.size(side));
    let mut path = Path::default();
    path.rounded(Rect::sized(x, y, size, size), size * 7 / 24, size * 7 / 24);
    // Oben etwas heller, so wirkt das Feld nicht flach. Weißes darauf bleibt gut zu sehen.
    let mut real = canvas.real();
    let mask = path.fill(&real.visible());
    for row in 0..size {
        let color = mix(back, 0xffffff, (52 - 52 * row / size.max(1)) as u32);
        real.clipped(&Rect::sized(x, y + row, size, 1)).mask(&mask, 0, 0, color);
    }
    sign::drawn(canvas, sign, left, top, side, 0xffffff, wide);
}
