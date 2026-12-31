// SPDX-License-Identifier: GPL-2.0-or-later
//! Was mehrere Seiten gleich brauchen: Schalter, Auswahlfelder, Hinweise und Teile zum Schieben
use crate::{ui::wrap, Ui};
use alloc::vec;
use grafik::{is_dark, mix, plate::Shadow, sign, theme::*, tone, Color, Rect, NORMAL};

/// Zeichnet einen Teil, der nicht über `area` hinausragt. Auch klicken lässt sich nur, was darin liegt.
pub fn inside<A: Copy + PartialEq>(ui: &mut Ui<A>, area: &Rect, work: impl FnOnce(&mut Ui<A>)) {
    let (hot, down, depths) = (ui.hot, ui.down, core::mem::take(&mut ui.depths));
    let (fill, link, sheet, lit) = (ui.fill, ui.link, ui.sheet, ui.lit);
    let mut canvas = ui.canvas.clipped(area);
    let mut part = Ui { canvas: &mut canvas, cache: ui.cache, hits: vec![], hot, down, depths, lit, fill, link, sheet };
    work(&mut part);
    let (hits, depths) = (part.hits, part.depths);
    ui.depths = depths;
    ui.hits.extend(hits.into_iter().map(|(place, act)| (place.meet(area), act)).filter(|hit| hit.0.width() > 0 && hit.0.height() > 0));
}
pub fn switch<A: Copy + PartialEq>(ui: &mut Ui<A>, x: i32, middle: i32, on: bool, act: A) {
    let area = Rect::sized(x, middle - 12, 44, 25);
    let back = if on { ui.fill } else { mix(tone(CONTROL), tone(SURFACE), 90) };
    ui.canvas.rounded(&area, 12, if ui.hot == Some(act) { mix(back, tone(INK), 16) } else { back });
    let knob = Rect::sized(if on { area.right - 22 } else { area.left + 3 }, area.top + 3, 19, 19);
    ui.plate(&knob, 9, (WHITE, 255), (0, 0), Some(Shadow { color: 0, alpha: 50, blur: 3, down: 1 }));
    ui.hit(area.grown(4), act);
}
/// Ein Feld, das ein Menü öffnet
pub fn pick<A: Copy + PartialEq>(ui: &mut Ui<A>, area: Rect, text: &str, act: A) {
    let place = ui.key(area, 9, act, tone(if is_dark() { ELEVATED } else { SURFACE }));
    ui.within(&NORMAL, 14, place.left + 12, &place, place.width() - 44, text, tone(INK));
    ui.sign(sign::DOWN, &Rect::new(place.right - 32, place.top, place.right - 6, place.bottom), 15, tone(MUTED));
}
pub fn hint<A: Copy + PartialEq>(ui: &mut Ui<A>, left: i32, top: i32, wide: i32, text: &str, color: Color) -> i32 {
    let lines = wrap(&NORMAL, 13, wide, text);
    for (at, line) in lines.iter().enumerate() {
        ui.line(&NORMAL, 13, left, &Rect::sized(left, top + 19 * at as i32, wide, 19), line, color);
    }
    top + 19 * lines.len() as i32
}
