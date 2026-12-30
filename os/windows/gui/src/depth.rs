// SPDX-License-Identifier: GPL-2.0-or-later
//! „Fenster mit Tiefe“: schwebende Karten und Knöpfe, dazu die Inhaltsfläche neben der Seitenleiste mit dem Schein ihres Bereichs.
use crate::{fill, IntersectClipRect, NyuDrawPixels, NyuPercent, RestoreDC, SaveDC};
use alloc::vec::Vec;
pub use grafik::depth::Height;
use grafik::{depth::Tile, theme, Rect, Scale};

/// Ecken von Karten, Knöpfen und der Inhaltsfläche
pub const CARD_RADIUS: i32 = 17;
pub const BUTTON_RADIUS: i32 = 10;
const SHEET_RADIUS: i32 = 14;
/// So weit bleibt die Inhaltsfläche rechts und unten vom Rand des Fensters weg.
const SHEET: i32 = 10;
/// So hoch reicht der farbige Schein.
const SHINE: i32 = 300;

/// Farbe von etwas zum Anklicken, unter der Maus eine andere. Einen Schatten sieht man im Dunkeln kaum, dort hebt sich ein Knopf durch seine Farbe ab.
pub fn back(hot: bool, height: Height) -> u32 {
    match (hot, grafik::is_dark() && height == Height::Button) {
        (false, false) => theme::SURFACE,
        (true, true) => theme::BORDER,
        _ => theme::ELEVATED,
    }
}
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
/// Fängt die Inhaltsfläche an: Rundherum liegt `frame`, darauf ab `left` eine Fläche in `ground` mit einem Schein in `tone`, alle Farben wie im Design.
/// Bis `end_sheet` bleibt alles, was gemalt wird, in ihr.
pub unsafe fn sheet(dc: u64, client: &Rect, left: i32, [frame, ground, tone]: [u32; 3]) {
    type Shine = ([u32; 2], i32, Tile);
    static KEPT: client::Mutex<Option<Shine>> = client::Mutex::new(None);
    let place = Rect::new(left, 0, client.right - SHEET, client.bottom - SHEET);
    fill(dc, client, crate::color(frame));
    SaveDC(dc);
    IntersectClipRect(dc, place.left, place.top, place.right, place.bottom);
    fill(dc, &place, crate::color(ground));
    if place.is_empty() {
        return;
    }
    let mut kept = KEPT.lock();
    if !kept.as_ref().is_some_and(|one| one.0 == [ground, tone] && one.1 == place.width()) {
        // Halb so fein reicht, es gibt darin keine Kanten.
        *kept = Some(([ground, tone], place.width(), grafik::depth::glow((place.width() / 2, SHINE / 2), Scale::new(100), ground, tone)));
    }
    if let Some((.., tile)) = &*kept {
        NyuDrawPixels(dc, &Rect { bottom: place.top + SHINE, ..place }, tile.pixels.as_ptr(), tile.width, tile.height);
    }
}
/// Macht die Ecken der Inhaltsfläche rund, `client`, `left` und `frame` wie bei `sheet`.
pub unsafe fn end_sheet(dc: u64, client: &Rect, left: i32, frame: u32) {
    RestoreDC(dc, -1);
    let place = Rect::new(left, 0, client.right - SHEET, client.bottom - SHEET);
    let tile = grafik::depth::corners(SHEET_RADIUS, Scale::new(NyuPercent(dc)), frame);
    let half = tile.width / 2;
    for (x, y) in [(0, 0), (half, 0), (0, half), (half, half)] {
        let part: Vec<u32> = (y..y + half).flat_map(|y| &tile.pixels[(y * tile.width + x) as usize..][..half as usize]).copied().collect();
        let corner = (if x > 0 { place.right - SHEET_RADIUS } else { place.left }, if y > 0 { place.bottom - SHEET_RADIUS } else { place.top });
        NyuDrawPixels(dc, &Rect::sized(corner.0, corner.1, SHEET_RADIUS, SHEET_RADIUS), part.as_ptr(), half, half);
    }
}
