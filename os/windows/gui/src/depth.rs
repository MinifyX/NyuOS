// SPDX-License-Identifier: GPL-2.0-or-later
//! „Fenster mit Tiefe“: schwebende Karten und Knöpfe, dazu die Inhaltsfläche neben der Seitenleiste und der Schein um das Symbol neben dem Titel.
use crate::{fill, IntersectClipRect, NyuDrawPixels, NyuPercent, RestoreDC, SaveDC};
use alloc::vec::Vec;
pub use grafik::depth::{back, Height, MARK, SHINE};
use grafik::{depth::Tile, mix, Canvas, Rect, Scale, Surface};

/// Ecken von Karten, Knöpfen und der Inhaltsfläche
pub const CARD_RADIUS: i32 = 17;
pub const BUTTON_RADIUS: i32 = 10;
const SHEET_RADIUS: i32 = 14;
/// So weit bleibt die Inhaltsfläche rechts und unten vom Rand des Fensters weg.
const SHEET: i32 = 10;

/// Fertige schwebende Flächen: Größe, Ecken, Maßstab, Farbe und Höhe
type Floating = ((i32, i32), i32, i32, u32, Height, Tile);
static FLOATING: client::Mutex<Vec<Floating>> = client::Mutex::new(Vec::new());
/// Schwebende Fläche mit weichem Schatten statt Rahmen, die Farbe wie im Design
pub unsafe fn float(dc: u64, area: &Rect, radius: i32, fill: u32, height: Height) {
    if area.is_empty() {
        return;
    }
    let (reach, percent) = (height.reach(), NyuPercent(dc));
    // Der gerade Teil dazwischen ist überall gleich, ein Streifen davon reicht. So ist das Bild klein und passt für jede Größe.
    let end = reach + radius + reach;
    let short = |long: i32| if long + 2 * reach > 2 * end { (2 * end + 2 - 2 * reach, true) } else { (long, false) };
    let ((width, wide), (tall, high)) = (short(area.width()), short(area.height()));
    let mut kept = FLOATING.lock();
    let same = |one: &Floating| one.0 == (width, tall) && one.1 == radius && one.2 == percent && one.3 == fill && one.4 == height;
    let found = match kept.iter().position(same) {
        Some(found) => found,
        None => {
            if kept.len() >= 48 {
                kept.remove(0);
            }
            kept.push(((width, tall), radius, percent, fill, height, grafik::depth::floating((width, tall), radius, grafik::Scale::new(percent), fill, height)));
            kept.len() - 1
        }
    };
    let tile = &kept[found].5;
    let outer = area.grown(reach);
    // Je Richtung: wo im Bild, wie viel davon und wohin
    let cuts = |stretch: bool, whole: i32, from: i32, to: i32| {
        let side = grafik::Scale::new(percent).size(end).min(whole / 2);
        if stretch { [(0, side, from, from + end), (whole / 2, 1, from + end, to - end), (whole - side, side, to - end, to)] } else { [(0, whole, from, to), (0, 0, 0, 0), (0, 0, 0, 0)] }
    };
    let mut part = Vec::new();
    for (y, rows, top, bottom) in cuts(high, tile.height, outer.top, outer.bottom) {
        for (x, columns, left, right) in cuts(wide, tile.width, outer.left, outer.right) {
            if rows == 0 || columns == 0 {
                continue;
            }
            part.clear();
            part.extend((y..y + rows).flat_map(|y| &tile.pixels[(y * tile.width + x) as usize..][..columns as usize]));
            NyuDrawPixels(dc, &Rect::new(left, top, right, bottom), part.as_ptr(), columns, rows);
        }
    }
}
/// Selbst gezeichnetes Bild auf einer Fläche dieser Farbe. Alle Farben schon so, wie sie erscheinen.
pub unsafe fn draw_picture(dc: u64, area: &Rect, back: u32, work: impl FnOnce(&mut Canvas)) {
    let Some(mut image) = Surface::scaled(area.width(), area.height(), Scale::new(NyuPercent(dc)), back) else { return };
    work(&mut Canvas::new(&mut image));
    let bounds = image.bounds();
    let pixels: Vec<u32> = (0..bounds.bottom).flat_map(|y| image.read(y)).map(|&pixel| pixel | 0xff00_0000).collect();
    NyuDrawPixels(dc, area, pixels.as_ptr(), bounds.right, bounds.bottom);
}
/// Weißes Zeichen in einem Feld dieser Farbe, die Striche in Zehnteln von 17 Punkten
pub unsafe fn draw_sign(dc: u64, place: &Rect, back: u32, lines: &[&[(i32, i32)]]) {
    // Entworfen ist das Feld 24 breit.
    let scale = Scale::new(NyuPercent(dc) * place.width() / 24);
    let Some(mut image) = Surface::scaled(24, 24, scale, back) else { return };
    let side = image.bounds().right;
    // Oben etwas heller wie in den Einstellungen
    Canvas::new(&mut image).rows(&Rect::sized(0, 0, 24, 24), |y, _, row| row.fill(mix(back, 0xffffff, (52 - 52 * y / side) as u32)));
    {
        let mut whole = Canvas::new(&mut image);
        let mut canvas = whole.from(4, 4);
        for line in lines {
            for pair in line.windows(2) {
                let steps = (pair[0].0 - pair[1].0).abs().max((pair[0].1 - pair[1].1).abs()).max(1);
                for i in 0..=steps {
                    let at = |from: i32, to: i32| (from * (steps - i) + to * i) * 256 / steps / 10;
                    canvas.dot((at(pair[0].0, pair[1].0), at(pair[0].1, pair[1].1)), 215, 0xffffff, 255);
                }
            }
        }
    }
    let mut pixels: Vec<u32> = (0..side).flat_map(|y| image.read(y).to_vec()).collect();
    grafik::depth::cut(&mut pixels, side, scale.size(7));
    NyuDrawPixels(dc, place, pixels.as_ptr(), side, side);
}
/// Fängt die Inhaltsfläche an: Rundherum liegt `frame`, darauf ab `left` eine Fläche in `ground`, beide Farben wie im Design.
/// Bis `end_sheet` bleibt alles, was gemalt wird, in ihr.
pub unsafe fn sheet(dc: u64, client: &Rect, left: i32, [frame, ground]: [u32; 2]) {
    let place = Rect::new(left, 0, client.right - SHEET, client.bottom - SHEET);
    fill(dc, client, crate::color(frame));
    SaveDC(dc);
    IntersectClipRect(dc, place.left, place.top, place.right, place.bottom);
    fill(dc, &place, crate::color(ground));
}
/// Der Schein um die Mitte des Symbols neben dem Titel, in dessen Farbe. Er liegt unter allem, also gleich nach der Fläche malen.
pub unsafe fn shine(dc: u64, (x, y): (i32, i32), ground: u32, tone: u32) {
    static KEPT: client::Mutex<Option<([u32; 2], Tile)>> = client::Mutex::new(None);
    let mut kept = KEPT.lock();
    if !kept.as_ref().is_some_and(|one| one.0 == [ground, tone]) {
        // Halb so fein reicht, es gibt darin keine Kanten.
        *kept = Some(([ground, tone], grafik::depth::glow(SHINE / 2, ground, tone)));
    }
    if let Some((_, tile)) = &*kept {
        NyuDrawPixels(dc, &Rect::sized(x - SHINE, y - SHINE, 2 * SHINE, 2 * SHINE), tile.pixels.as_ptr(), tile.width, tile.height);
    }
}
/// Macht die Ecken der Inhaltsfläche rund, `client`, `left` und `frame` wie bei `sheet`.
pub unsafe fn end_sheet(dc: u64, client: &Rect, left: i32, frame: u32) {
    RestoreDC(dc, -1);
    round_off(dc, &Rect::new(left, 0, client.right - SHEET, client.bottom - SHEET), frame);
}
/// Runde Ecken für eine eckig gemalte Fläche auf `frame`
pub unsafe fn round_off(dc: u64, place: &Rect, frame: u32) {
    let tile = grafik::depth::corners(SHEET_RADIUS, Scale::new(NyuPercent(dc)), frame);
    let half = tile.width / 2;
    for (x, y) in [(0, 0), (half, 0), (0, half), (half, half)] {
        let part: Vec<u32> = (y..y + half).flat_map(|y| &tile.pixels[(y * tile.width + x) as usize..][..half as usize]).copied().collect();
        let corner = (if x > 0 { place.right - SHEET_RADIUS } else { place.left }, if y > 0 { place.bottom - SHEET_RADIUS } else { place.top });
        NyuDrawPixels(dc, &Rect::sized(corner.0, corner.1, SHEET_RADIUS, SHEET_RADIUS), part.as_ptr(), half, half);
    }
}
