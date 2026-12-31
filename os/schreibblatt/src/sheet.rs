// SPDX-License-Identifier: GPL-2.0-or-later
//! Wo im Fenster was liegt. Bedienung und Zeichnen rechnen damit gleich.
use crate::{field::{Chip, Field}, state::{metrics, Act, Focus, State}};
use alloc::vec::Vec;
use core::ops::Range;
use grafik::{Rect, BOLD, CONSOLE};
use schreibwerk::colors::Language;

/// Höhe der Titelleiste mit den Tabs
pub const BAR: i32 = 46;
/// Rand um die Fläche
pub const EDGE: i32 = 10;
/// Zeile mit den Menüs und unten die mit den Angaben
pub const TOOLS: i32 = 52;
pub const STATUS: i32 = 36;
pub const CARD: i32 = 450;
/// Schrift und Zeilen in den Feldern
pub const FIELD: i32 = 15;
pub const FIELD_ROW: i32 = 26;
const FIELD_ROWS: i32 = 5;

pub struct Places {
    /// Größe in Punkten
    pub width: i32,
    pub height: i32,
    /// Die helle Fläche unter den Tabs
    pub sheet: Rect,
    /// Der Text samt Nummern
    pub text: Rect,
    /// Nur der Text, in echten Punkten
    pub real: Rect,
    /// Schrift, Feld und Zeile in echten Punkten
    pub size: i32,
    pub cell: i32,
    pub line: i32,
    /// Felder je Zeile, wenn umgebrochen wird
    pub columns: Option<usize>,
    pub wide: usize,
    pub rows: usize,
    pub page: Option<Rect>,
    /// Die Suchkarte, so hoch wie sie höchstens wird
    pub card: Option<Rect>,
}
pub fn places(state: &State) -> Places {
    let (width, height) = (state.scale.from(state.size.0), state.scale.from(state.size.1));
    let sheet = Rect::new(EDGE, BAR, (width - EDGE).max(EDGE + 1), (height - EDGE).max(BAR + 1));
    let bottom = sheet.bottom - STATUS;
    let tab = state.tab();
    let page = (state.preview && sheet.width() > 560 && tab.language() == Some(Language::Markdown)).then(|| Rect::new(sheet.left + sheet.width() * 53 / 100, sheet.top + TOOLS, sheet.right - 12, bottom - 14));
    let card = state.find.open.then(|| {
        let right = sheet.right - 15;
        Rect::new((right - CARD).max(sheet.left + 8), sheet.top + 54, right, bottom - 8)
    });
    // Neben Karte und Vorschau bleibt der Text ganz zu sehen, wenn das Fenster dafür breit genug ist.
    let left = sheet.left + 26;
    let mut right = sheet.right - 24;
    for beside in [page, card].into_iter().flatten() {
        if beside.left - left > 300 {
            right = right.min(beside.left - 24);
        }
    }
    let text = Rect::new(left, sheet.top + 66, right, bottom);
    let (size, cell, line) = metrics(state.scale, state.zoom);
    let mut real = state.scale.rect(&text);
    if tab.has_numbers() {
        let digits = tab.doc.rope().lines().max(100).ilog10() as i32 + 1;
        real.left += digits * cell + state.scale.size(18);
    }
    let wide = (real.width() / cell).max(8) as usize;
    let rows = (real.height() / line).max(1) as usize;
    Places { width, height, sheet, text, real, size, cell, line, columns: state.wrap.then_some(wide), wide, rows, page, card }
}

/// Rollbalken und sein Griff, wenn es etwas zu rollen gibt
pub fn bar(state: &mut State) -> Option<(Rect, Rect)> {
    let places = places(state);
    let last = state.last_top();
    if last == (0, 0) {
        return None;
    }
    let track = Rect::new(places.text.right + 6, places.text.top, places.text.right + 14, places.text.bottom - 6);
    let (at, most) = part(state.tab().top, last);
    let thumb = (track.height() as i64 * places.rows as i64 / (most + places.rows as i64)).max(28).min(track.height().into()) as i32;
    let top = track.top + (i64::from(track.height() - thumb) * at.min(most) / most) as i32;
    Some((track, Rect::sized(track.left, top, track.width(), thumb)))
}
/// Gerollt wird nach Zeilen im Text. Gibt es nur eine einzige lange, zählen ihre Zeilen am Bildschirm.
fn part(at: (usize, usize), last: (usize, usize)) -> (i64, i64) {
    if last.0 > 0 { (at.0 as i64, last.0 as i64) } else { (at.1 as i64, last.1 as i64) }
}
/// Die oberste Zeile, wenn der Griff bei `top` anfängt
pub fn bar_top(state: &mut State, top: i32) -> (usize, usize) {
    let last = state.last_top();
    let Some((track, thumb)) = bar(state) else { return (0, 0) };
    let way = i64::from((track.height() - thumb.height()).max(1));
    let at = i64::from((top - track.top).max(0)).min(way) * part(last, last).1 / way;
    if at == part(last, last).1 {
        return last;
    }
    if last.0 > 0 { (at as usize, 0) } else { (0, at as usize) }
}

/// Ein Zeichen oder eine Marke im Feld, ab dessen linker oberer Ecke
pub struct Spot {
    pub at: Range<usize>,
    pub chip: Option<Chip>,
    pub area: Rect,
    pub row: i32,
}
pub fn chip_width(chip: &Chip) -> i32 {
    BOLD.width(&chip.label, 13) + if chip.number.is_some() { 42 } else { 20 }
}
pub fn flow(field: &Field, width: i32) -> Vec<Spot> {
    let (mut x, mut row) = (0, 0);
    let room = width - 22;
    field.atoms().into_iter().map(|atom| {
        let wide = match &atom.chip {
            Some(chip) => chip_width(chip).min(room) + 4,
            None => CONSOLE.advance(field.text[atom.at.clone()].chars().next().unwrap_or(' '), FIELD),
        };
        if x + wide > room && x > 0 {
            (x, row) = (0, row + 1);
        }
        let area = Rect::sized(11 + x, 6 + row * FIELD_ROW, wide, FIELD_ROW);
        x += wide;
        Spot { at: atom.at, chip: atom.chip, area, row }
    }).collect()
}
/// Wo die Schreibstelle ist: von links und in welcher Zeile
pub fn caret(spots: &[Spot], caret: usize) -> (i32, i32) {
    match (spots.iter().find(|spot| spot.at.start == caret), spots.last()) {
        (Some(spot), _) => (spot.area.left, spot.row),
        (_, Some(last)) => (last.area.right, last.row),
        _ => (11, 0),
    }
}
/// So viele Zeilen hat das Feld, und die erste, die zu sehen ist. Sehr lange Muster rollen mit der Schreibstelle.
pub fn field_rows(spots: &[Spot], at: usize) -> (i32, i32) {
    let all = spots.last().map_or(1, |spot| spot.row + 1);
    (all.min(FIELD_ROWS), (caret(spots, at).1 + 1 - FIELD_ROWS).max(0))
}
pub fn field_at(state: &mut State, which: Focus, x: i32, y: i32) -> Option<usize> {
    let area = state.area_of(Act::Field(which))?;
    let field = state.field(which)?;
    let spots = flow(field, area.width());
    let row = ((y - area.top - 6).div_euclid(FIELD_ROW) + field_rows(&spots, field.caret).1).clamp(0, spots.last().map_or(0, |spot| spot.row));
    let mut inside = spots.iter().filter(|spot| spot.row == row).peekable();
    let end = spots.iter().rev().find(|spot| spot.row == row).map_or(0, |spot| spot.at.end);
    Some(inside.find(|spot| x - area.left < (spot.area.left + spot.area.right) / 2).map_or(end, |spot| spot.at.start))
}
