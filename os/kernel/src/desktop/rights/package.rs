// SPDX-License-Identifier: GPL-2.0-or-later
//! Auf der Karte für ein Paket: was es danach darf. Den Rest zeichnet `draw` wie bei allen Fragen.
use super::{draw::{centered_sign, Look, INSET, LINE, SMALL_LINE}, *};
use crate::desktop::paint::plate;

/// Kachel mit dem Zeichen, und wo danach der Text beginnt
const TILE: i32 = 34;
const TEXT: i32 = INSET + TILE + 12;

pub struct Package {
    /// Fassung und Größe
    pub about: String,
    /// Quadratisch, mit der Durchsichtigkeit oben. Leer steht dort das Zeichen der Karte.
    pub picture: Vec<Color>,
    pub rights: Vec<Right>,
}
/// Etwas, das es dann darf
pub struct Right {
    pub sign: &'static [Stroke],
    pub color: Color,
    pub title: Cow<'static, str>,
    pub about: Cow<'static, str>,
}
impl Right {
    fn lines(&self, width: i32) -> Vec<&str> {
        wrap_small(&self.about, width - TEXT - INSET)
    }
    /// Auf einem niedrigen Bildschirm rücken die Zeilen zusammen.
    pub(super) fn height(&self, width: i32, tight: bool) -> i32 {
        LINE + SMALL_LINE * self.lines(width).len() as i32 + if tight { 8 } else { 18 }
    }
    pub(super) fn into(&self, canvas: &mut Canvas, cache: &mut TextCache, look: &Look, place: &Rect, first: bool) {
        let inks = &look.inks;
        if !first {
            canvas.blend(&Rect::new(place.left + INSET, place.top, place.right - INSET, place.top + 1), inks.hair.0, inks.hair.1);
        }
        let tile = Rect::sized(place.left + INSET, place.top + (place.height() - TILE) / 2, TILE, TILE);
        canvas.rounded(&tile, 11, self.color);
        centered_sign(canvas, self.sign, &tile, 18);
        let lines = self.lines(place.width());
        let top = place.top + (place.height() - LINE - SMALL_LINE * lines.len() as i32) / 2;
        canvas.text(cache, &BOLD, TEXT_SIZE, place.left + TEXT, top, &self.title, inks.ink);
        for (at, line) in (0..).zip(lines) {
            canvas.text(cache, &NORMAL, SMALL, place.left + TEXT, top + LINE + SMALL_LINE * at, line, inks.second);
        }
    }
}
/// Überschrift und darunter alle Rechte in einem Rahmen
pub(super) fn into(canvas: &mut Canvas, cache: &mut TextCache, look: &Look, package: &Package, top: i32, places: &[Rect]) {
    let Some(frame) = places.iter().copied().reduce(|all, one| all.join(&one)) else { return };
    canvas.text(cache, &BOLD, TEXT_SIZE, frame.left + 2, top, "Das darf es dann", look.inks.ink);
    plate(canvas, &frame, 16, look.inks.plate);
    for (at, (right, place)) in package.rights.iter().zip(places).enumerate() {
        right.into(canvas, cache, look, place, at == 0);
    }
}
