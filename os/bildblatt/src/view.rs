// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeichnet das Fenster zum Bearbeiten.
use crate::{signs, state::{Act, State, COLORS, COVERS, TOOLS, WIDEST}, COLOR, ICON};
use alloc::format;
use blatt::{base::{BAR, EDGE}, ui::CROSS, Ui};
use grafik::{is_dark, mix, plate::Shadow, sign, theme::*, tone, Pixels, Rect, Scale, Surface, TextCache, BOLD, NORMAL};

type View<'a, 'b> = Ui<'a, 'b, Act>;
/// Höhe der Leiste mit den Werkzeugen und der Zeile unten
const TOOLBAR: i32 = 52;
const STATUS: i32 = 36;
const LIST: i32 = 330;
/// Darunter fehlen der Regler und die Schrift auf dem letzten Knopf.
const ROOMY: i32 = 1150;
/// Eine Aufnahme in der Liste
const ROW: i32 = 169;

pub fn draw(state: &mut State, image: &mut Surface, cache: &mut TextCache) {
    let mut base = core::mem::take(&mut state.base);
    let menu = base.menu.is_some();
    state.base.scale = base.scale;
    base.draw(image, cache, COLOR, |ui, (width, height)| {
        let left = ui.icon(signs::SHOT, ICON) + 6;
        let name = if state.name.is_empty() { "Bildschirmfoto" } else { &state.name };
        ui.within(&BOLD, 14, left, &Rect::sized(left, 8, 1, 30), width - left - 130, name, tone(INK));
        let panel = Rect::new(EDGE, BAR, width - EDGE, height - EDGE);
        ui.panel(&panel);
        let area = Rect::new(panel.left, panel.top + TOOLBAR, panel.right, panel.bottom - STATUS);
        ui.canvas.fill(&area, mix(tone(CANVAS), tone(INK), if is_dark() { 6 } else { 5 }));
        ui.canvas.fill(&Rect::sized(area.left, area.bottom, area.width(), 1), tone(HAIRLINE));
        state.place = Rect { right: area.right - if state.list { LIST + 14 } else { 0 }, ..area };
        state.place_image();
        sheet(ui, state, &area);
        if state.list {
            list(ui, state, &Rect::new(area.right - LIST - 14, area.top + 14, area.right - 14, area.bottom - 14));
        }
        tools(ui, state, &Rect::sized(panel.left + 12, panel.top + 9, panel.width() - 24, 34), width < ROOMY, menu);
        status(ui, state, &Rect::new(panel.left + 18, area.bottom + 1, panel.right - 18, panel.bottom));
    });
    state.base = base;
}
fn tools(ui: &mut View, state: &State, area: &Rect, tight: bool, menu: bool) {
    let mut x = area.left;
    let place = |x: &mut i32, wide: i32, gap: i32| {
        let place = Rect::sized(*x, area.top, wide, 34);
        *x += wide + gap;
        place
    };
    let part = |ui: &mut View, x: &mut i32| {
        ui.canvas.fill(&Rect::sized(*x + 6, area.top + 7, 1, 20), tone(HAIRLINE));
        *x += 17;
    };
    let new = ui.key(place(&mut x, if tight { 34 } else { 74 }, 4), 9, Act::New, tone(if is_dark() { ELEVATED } else { SURFACE }));
    ui.sign(sign::PLUS, &Rect::sized(new.left + if tight { 8 } else { 9 }, new.top, 18, new.height()), 17, tone(INK));
    if !tight {
        ui.line(&BOLD, 13, new.left + 33, &new, "Neu", tone(INK));
    }
    ui.tool(signs::CLOCK, place(&mut x, 34, 4), Act::History, state.list);
    part(ui, &mut x);
    let (back, ahead) = state.sheet.as_ref().map_or((false, false), |sheet| (sheet.has_back(), sheet.has_ahead()));
    for (strokes, act, can) in [(signs::UNDO, Act::Undo, back), (signs::REDO, Act::Redo, ahead)] {
        let place = place(&mut x, 34, 4);
        if can { ui.tool(strokes, place, act, false) } else { ui.sign(strokes, &place, 18, mix(tone(INK), ui.sheet, 165)) }
    }
    part(ui, &mut x);
    for tool in TOOLS {
        ui.tool(tool.sign(), place(&mut x, 34, 4), Act::Tool(tool), state.tool == tool);
    }
    let covers = place(&mut x, 52, 4);
    let on = COVERS.iter().any(|one| one.0 == state.tool);
    if on || menu { ui.card(&covers, 9) } else { ui.hover(&covers, 9, Act::Covers) }
    let color = if on { ui.link } else { tone(INK) };
    ui.sign(state.cover.sign(), &Rect { right: covers.left + 34, ..covers }, 18, color);
    ui.sign(sign::DOWN, &Rect { left: covers.left + 31, right: covers.right - 5, ..covers }, 13, color);
    ui.hit(covers, Act::Covers);
    ui.tool(crate::sheet::Tool::Crop.sign(), place(&mut x, 34, 4), Act::Tool(crate::sheet::Tool::Crop), state.tool == crate::sheet::Tool::Crop);
    part(ui, &mut x);
    for (at, &color) in COLORS.iter().enumerate() {
        let place = Rect::sized(x + 2, area.top + 4, 26, 26);
        if state.color == color {
            ui.canvas.rounded(&place.grown(4), 13, ui.fill);
            ui.canvas.rounded(&place.grown(2), 11, ui.sheet);
        }
        ui.plate(&if ui.hot == Some(Act::Color(at)) && state.color != color { place.grown(1) } else { place }, 9, (color, 255), (mix(color, if at == 5 { WHITE } else { 0 }, 40), 255), None);
        ui.hit(place.grown(3), Act::Color(at));
        x += 33;
    }
    if !tight {
        let track = Rect::sized(x + 6, area.top, 88, 34);
        let knob = track.left + 9 + (state.wide - 1) * (track.width() - 18) / (WIDEST - 1);
        let line = Rect::sized(track.left + 4, track.top + 14, track.width() - 8, 6);
        ui.canvas.rounded(&line, 3, tone(HAIRLINE));
        ui.canvas.rounded(&Rect { right: knob, ..line }, 3, ui.fill);
        ui.plate(&Rect::sized(knob - 9, track.top + 8, 18, 18), 9, (WHITE, 255), (0, 0), Some(Shadow { color: 0x1b1a1f, alpha: 90, blur: 5, down: 1 }));
        ui.hit(track, Act::Wide);
    }
    let wide = if tight { 40 } else { 103 };
    let copy = ui.key(Rect::new(area.right - wide, area.top, area.right, area.bottom), 9, Act::Copy, ui.fill);
    ui.sign(signs::COPY, &Rect { left: copy.left + if tight { 0 } else { 11 }, right: if tight { copy.right } else { copy.left + 29 }, ..copy }, 17, WHITE);
    if !tight {
        ui.line(&BOLD, 13, copy.left + 36, &copy, "Kopieren", WHITE);
    }
    let right = area.right - wide - 6;
    ui.tool(signs::DISK, Rect::sized(right - 34, area.top, 34, 34), Act::SaveAs, false);
    ui.tool(signs::TACK, Rect::sized(right - 72, area.top, 34, 34), Act::Pin, false);
}
fn status(ui: &mut View, state: &State, area: &Rect) {
    let Some(sheet) = &state.sheet else { return };
    let size = sheet.crop().map_or(sheet.size(), |area| (area.width(), area.height()));
    let mut x = ui.line(&NORMAL, 13, area.left, area, &format!("{} × {}", size.0, size.1), tone(MUTED)) + 18;
    let hint = match ui.hot {
        Some(Act::Tool(tool)) => Some(tool.name()),
        Some(Act::Covers) => Some("Verdecken"),
        Some(Act::New) => Some("Neue Aufnahme"),
        Some(Act::Undo) => Some("Rückgängig"),
        Some(Act::Redo) => Some("Wiederholen"),
        Some(Act::History) => Some("Letzte Aufnahmen"),
        Some(Act::Pin) => Some("Anheften"),
        Some(Act::SaveAs) => Some("Speichern unter …"),
        Some(Act::Copy) => Some("Kopieren"),
        Some(Act::Wide) => Some("Dicke"),
        _ => state.note.as_deref(),
    };
    if let Some(hint) = hint {
        if ui.hot.is_none_or(|act| act == Act::Sheet) && hint.starts_with('#') {
            ui.plate(&Rect::sized(x, area.top + (area.height() - 14) / 2, 14, 14), 5, (state.color, 255), (tone(BORDER), 255), None);
            x += 21;
        }
        ui.line(&NORMAL, 13, x, area, hint, tone(MUTED));
    }
    let wide = NORMAL.width(&state.folder, 13);
    let place = Rect::new(area.right - wide - 8, area.top + 4, area.right + 8, area.bottom - 4);
    ui.hover(&place, 8, Act::Folder);
    ui.line(&NORMAL, 13, area.right - wide, area, &state.folder, tone(MUTED));
    ui.hit(place, Act::Folder);
    let zoom = format!("{} %", state.percent);
    let place = Rect::new(place.left - NORMAL.width(&zoom, 13) - 24, place.top, place.left - 8, place.bottom);
    ui.hover(&place, 8, Act::Zoom);
    ui.line(&NORMAL, 13, place.left + 8, area, &zoom, tone(MUTED));
    ui.hit(place, Act::Zoom);
}
/// Das Bild mit allem, was gerade daran geschieht
fn sheet(ui: &mut View, state: &mut State, area: &Rect) {
    let (percent, origin, lit) = (state.percent, state.origin, ui.lit);
    let Some(sheet) = &mut state.sheet else { return };
    let size = sheet.size();
    let whole = |side: i32| (i64::from(side) * i64::from(percent) / 100).max(1) as i32;
    let real = Rect::sized(origin.0, origin.1, whole(size.0), whole(size.1));
    let place = &state.place;
    ui.hit(*area, Act::Sheet);
    let scale = ui.canvas.scale();
    let near = scale.around(&real);
    let mut canvas = ui.canvas.clipped(place);
    grafik::plate::plate(&mut canvas, &near, 4, (0, 0), (0, 0), Some(Shadow { color: 0x14143c, alpha: if is_dark() { 130 } else { 60 }, blur: 22, down: 7 }));
    let dirty = core::mem::take(&mut sheet.dirty);
    let image = sheet.image();
    if percent < 100 {
        let scales = (Scale::small(100), Scale::small(percent));
        let fresh = state.shown.as_ref().is_none_or(|shown| shown.0 != percent || shown.1.bounds() != real.moved(-real.left, -real.top));
        if fresh {
            state.shown = Surface::new(real.width(), real.height(), 0).map(|new| (percent, new));
        }
        if let Some((_, small)) = &mut state.shown {
            let old = if fresh { small.bounds() } else { Rect::new(dirty.left * percent / 100 - 1, dirty.top * percent / 100 - 1, dirty.right * percent / 100 + 2, dirty.bottom * percent / 100 + 2).meet(&small.bounds()) };
            if fresh || !dirty.is_empty() {
                (old.top..old.bottom).for_each(|y| image.read_as(scales, y, old.left, &mut small.row(y)[old.left as usize..old.right as usize], true));
            }
        }
        if let Some((_, small)) = &state.shown {
            canvas.real().rows(&real, |y, first, row| {
                let from = (first - real.left) as usize;
                row.copy_from_slice(&small.read(y - real.top)[from..from + row.len()]);
            });
        }
    } else {
        canvas.real().rows(&real, |y, first, row| {
            let line = image.read(((i64::from(y - real.top) * 100 / i64::from(percent)) as i32).min(size.1 - 1));
            for (x, pixel) in (first - real.left..).zip(row) {
                *pixel = line[((i64::from(x) * 100 / i64::from(percent)) as usize).min(line.len() - 1)] & 0xff_ffff;
            }
        });
    }
    if let Some(crop) = sheet.crop() {
        let to = |at: i32, from: i32| from + (i64::from(at) * i64::from(percent) / 100) as i32;
        let kept = Rect::new(to(crop.left, real.left), to(crop.top, real.top), to(crop.right, real.left), to(crop.bottom, real.top));
        crate::pick::veil(&mut canvas.real(), &real, &kept, 0, 107, 2);
    }
    if let Some(typing) = &sheet.typing {
        let to = |at: i32, from: i32| from + (i64::from(at) * i64::from(percent) / 100) as i32;
        let (corner, size) = (typing.corner(), (typing.size * percent / 100).max(1));
        let (x, y, high) = (to(corner.0, real.left), to(corner.1, real.top), BOLD.line(size));
        let mut canvas = canvas.real();
        let before = BOLD.width(&typing.entry.text[..typing.entry.selected().start], size);
        let chosen = BOLD.width(&typing.entry.text[typing.entry.selected()], size);
        canvas.blend(&Rect::sized(x + before, y, chosen, high), ui.fill, 90);
        let end = canvas.text(ui.cache, &BOLD, size, x, y, &typing.entry.text, typing.brush.color);
        // Gestrichelt darunter, damit man das Feld auch leer sieht
        let line = scale.line(2);
        for at in (x..end.max(x + 8 * size)).step_by(8 * line as usize) {
            canvas.fill(&Rect::sized(at, y + high, 5 * line, line), typing.brush.color);
        }
        if lit {
            canvas.fill(&Rect::sized(x + BOLD.width(&typing.entry.text[..typing.entry.caret], size), y + high / 8, line, high * 3 / 4), typing.brush.color);
        }
    }
}
fn list(ui: &mut View, state: &mut State, area: &Rect) {
    ui.raised(area, 14);
    ui.hit(*area, Act::List);
    ui.line(&BOLD, 15, area.left + 16, &Rect { top: area.top + 14, bottom: area.top + 48, ..*area }, "Letzte Aufnahmen", tone(INK));
    let close = Rect::sized(area.right - 50, area.top + 14, 34, 34);
    ui.hover(&close, 9, Act::History);
    ui.sign(CROSS, &close, 16, tone(INK));
    ui.hit(close, Act::History);
    let inside = Rect::new(area.left + 8, area.top + 58, area.right - 8, area.bottom - 10);
    if state.past.is_empty() {
        ui.line(&NORMAL, 14, inside.left + 8, &Rect { bottom: inside.top + 30, ..inside }, "Noch keine Aufnahme", tone(MUTED));
        return;
    }
    state.scroll = state.scroll.min(state.past.len() as i32 * ROW - inside.height()).max(0);
    for (at, past) in state.past.iter().enumerate() {
        let place = Rect::sized(inside.left, inside.top + at as i32 * ROW - state.scroll, inside.width(), ROW - 8);
        let seen = place.meet(&inside);
        if seen.is_empty() {
            continue;
        }
        let hot = ui.hot == Some(Act::Past(at));
        let mut canvas = ui.canvas.clipped(&inside);
        if hot {
            grafik::plate::plate(&mut canvas, &place, 12, (tone(INK), 20), (0, 0), None);
        }
        let frame = Rect::sized(place.left + 8, place.top + 8, place.width() - 16, 120);
        canvas.rounded(&frame, 9, mix(tone(CANVAS), tone(INK), if is_dark() { 24 } else { 14 }));
        if let Some(small) = &past.small {
            let real = canvas.scale().rect(&frame);
            let size = small.bounds();
            let left = real.left + (real.width() - size.width()) / 2;
            let top = real.top + (real.height() - size.height()) / 2;
            canvas.real().rows(&Rect::sized(left, top, size.width(), size.height()), |y, first, row| {
                let from = (first - left) as usize;
                row.copy_from_slice(&small.read(y - top)[from..from + row.len()]);
            });
        }
        let line = Rect::sized(place.left + 8, frame.bottom + 4, frame.width(), 24);
        canvas.text(ui.cache, &NORMAL, 13, line.left, line.top + 3, &past.label, tone(MUTED));
        ui.hit(seen, Act::Past(at));
    }
}
/// So groß wird ein kleines Bild in der Liste höchstens, in echten Punkten.
pub fn small_size(scale: Scale) -> (i32, i32) {
    (scale.size(280), scale.size(120))
}
