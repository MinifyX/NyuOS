// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeichnet das Fenster: links die Werkzeuge, oben Farben und Dicke, in der Mitte das Bild, rechts eine Seite.
use crate::{panel, signs, state::{Act, Side, Slider, State, Tool, COLORS, TOOLS}, COLOR, ICON};
use alloc::format;
use blatt::{base::{BAR, EDGE}, Ui};
use grafik::{is_dark, mix, plate::Shadow, sign, theme::*, tone, Color, Pixels, Rect, Scale, Surface, TextCache, BOLD, NORMAL};

pub type View<'a, 'b> = Ui<'a, 'b, Act>;
/// Bis hierhin gehen die Werkzeuge links.
const LEFT: i32 = 66;
const TOOLBAR: i32 = 52;
const STATUS: i32 = 36;
/// So breit ist eine Seite rechts. Um so viel wächst auch das Fenster.
pub const SIDE: i32 = 290;
/// So groß ist das Fenster ohne Seite, und kleiner wird es nicht.
pub const SIZE: (i32, i32) = (1240, 840);
pub const LEAST: (i32, i32) = (760, 560);

pub fn draw(state: &mut State, image: &mut Surface, cache: &mut TextCache) {
    let mut base = core::mem::take(&mut state.base);
    let menu = base.menu.is_some();
    state.base.scale = base.scale;
    base.draw(image, cache, COLOR, |ui, (width, height)| {
        let left = ui.icon(signs::PALETTE, ICON) + 6;
        let title = Rect::sized(left, 8, 1, 30);
        let room = width - left - 130;
        if state.name.is_empty() {
            ui.line(&BOLD, 14, left, &title, "Malen", tone(INK));
        } else {
            ui.within(&BOLD, 14, left, &title, room - 60, &state.name, tone(INK));
            let after = left + BOLD.width(&state.name, 14).min(room - 60);
            ui.line(&NORMAL, 14, after + 10, &title, "Malen", tone(MUTED));
        }
        tools(ui, state, &Rect::new(EDGE + 4, BAR, LEFT - 10, height - EDGE));
        let panel = Rect::new(LEFT, BAR, width - EDGE, height - EDGE);
        ui.panel(&panel);
        let area = Rect::new(panel.left, panel.top + TOOLBAR, panel.right - if state.side.is_some() { SIDE } else { 0 }, panel.bottom - STATUS);
        ui.canvas.fill(&area, mix(tone(CANVAS), tone(INK), if is_dark() { 6 } else { 5 }));
        ui.canvas.fill(&Rect::sized(panel.left, area.bottom, panel.width(), 1), tone(HAIRLINE));
        state.place = area;
        state.place_image();
        sheet(ui, state, &area);
        if state.side.is_some() {
            let side = Rect::new(area.right, area.top, panel.right, area.bottom);
            ui.canvas.fill(&Rect { right: side.left + 1, ..side }, tone(HAIRLINE));
            ui.hit(side, Act::Panel);
            panel::draw(ui, state, &side);
        }
        bar(ui, state, &Rect::sized(panel.left + 12, panel.top + 9, panel.width() - 24, 34), menu);
        status(ui, state, &Rect::new(panel.left + 18, area.bottom + 1, panel.right - 16, panel.bottom));
    });
    state.base = base;
}
fn tools(ui: &mut View, state: &State, area: &Rect) {
    // In niedrigen Fenstern rücken sie zusammen.
    let step = ((area.height() - 24) / TOOLS.len() as i32).min(43);
    let high = (step - 3).min(40);
    let mut y = area.top + 8;
    for (at, tool) in TOOLS.into_iter().enumerate() {
        if at == 10 {
            ui.canvas.fill(&Rect::sized(area.left + 8, y + 5, area.width() - 16, 1), tone(HAIRLINE));
            y += 14;
        }
        ui.tool(tool.sign(), Rect::sized(area.left, y, area.width(), high), Act::Tool(tool), state.tool == tool);
        y += step;
    }
}
/// Eine Farbe zum Anklicken. Die gewählte bekommt einen Ring.
pub fn color(ui: &mut View, area: &Rect, color: Color, chosen: bool, act: Act) {
    if chosen {
        ui.canvas.rounded(&area.grown(4), 13, ui.fill);
        ui.canvas.rounded(&area.grown(2), 11, ui.sheet);
    }
    let place = if ui.hot == Some(act) && !chosen { area.grown(1) } else { *area };
    let dark = (color >> 16 & 255) * 3 + (color >> 8 & 255) * 6 + (color & 255) < 1280;
    ui.plate(&place, 9, (color, 255), (mix(color, if dark { WHITE } else { 0 }, 40), 255), None);
    ui.hit(area.grown(3), act);
}
/// Ein Regler. Der Knopf ist 18 breit und läuft von Rand zu Rand.
pub fn slider(ui: &mut View, track: &Rect, slider: Slider, value: i32) {
    let (low, high) = slider.range();
    let knob = track.left + 9 + (value - low) * (track.width() - 18) / (high - low).max(1);
    let middle = (track.top + track.bottom) / 2;
    let line = Rect::new(track.left, middle - 3, track.right, middle + 3);
    ui.canvas.rounded(&line, 3, tone(HAIRLINE));
    ui.canvas.rounded(&Rect { right: knob, ..line }, 3, ui.fill);
    ui.plate(&Rect::sized(knob - 9, middle - 9, 18, 18), 9, (WHITE, 255), (0, 0), Some(Shadow { color: 0x1b1a1f, alpha: 90, blur: 5, down: 1 }));
    ui.hit(*track, Act::Slide(slider));
}
fn bar(ui: &mut View, state: &State, area: &Rect, menu: bool) {
    let mut x = area.left;
    let place = |x: &mut i32, wide: i32| {
        let place = Rect::sized(*x, area.top, wide, 34);
        *x += wide + 4;
        place
    };
    let part = |ui: &mut View, x: &mut i32| {
        ui.canvas.fill(&Rect::sized(*x + 6, area.top + 7, 1, 20), tone(HAIRLINE));
        *x += 17;
    };
    ui.tool(bildblatt::signs::DISK, place(&mut x, 34), Act::Save, false);
    for (strokes, act, can) in [(bildblatt::signs::UNDO, Act::Undo, state.painting.has_back()), (bildblatt::signs::REDO, Act::Redo, state.painting.has_ahead())] {
        let place = place(&mut x, 34);
        if can { ui.tool(strokes, place, act, false) } else { ui.sign(strokes, &place, 18, mix(tone(INK), ui.sheet, 165)) }
    }
    part(ui, &mut x);
    let right = area.right - 80 - 17 - 3 * 38 + 4;
    // Die Farbe, mit der gerade gemalt wird. Dahinter liegt der Farbring.
    let now = Rect::sized(x + 2, area.top + 2, 30, 30);
    ui.plate(&if ui.hot == Some(Act::Side(Side::Colors)) { now.grown(1) } else { now }, 10, (state.color, 255), (mix(state.color, tone(INK), 40), 255), Some(Shadow { color: state.color, alpha: 70, blur: 6, down: 2 }));
    ui.hit(now.grown(2), Act::Side(Side::Colors));
    x += 45;
    // Was nicht mehr passt, fehlt von hinten.
    let room = right - x;
    let slide = if room >= COLORS.len() as i32 * 33 + 17 + 180 { 180 } else if room >= 17 + 90 + 4 * 33 { 90 } else { 0 };
    let count = ((room - if slide > 0 { slide + 21 } else { 4 }) / 33).clamp(0, COLORS.len() as i32) as usize;
    for &one in &COLORS[..count] {
        color(ui, &Rect::sized(x, area.top + 4, 26, 26), one, state.color == one, Act::Color(one));
        x += 33;
    }
    if slide > 0 {
        part(ui, &mut x);
        if slide > 90 {
            x = ui.line(&NORMAL, 14, x, area, "Dicke", tone(MUTED)) + 6;
        }
        slider(ui, &Rect::sized(x, area.top, (right - x - 12).min(130), 34), Slider::Wide, state.wide);
    }
    let picture = ui.key(Rect::sized(right, area.top, 80, 34), 9, Act::Picture, tone(if is_dark() { ELEVATED } else { SURFACE }));
    ui.line(&BOLD, 13, picture.left + 14, &picture, "Bild", tone(INK));
    ui.sign(sign::DOWN, &Rect { left: picture.right - 32, right: picture.right - 14, ..picture }, 14, tone(INK));
    let mut x = right + 80;
    part(ui, &mut x);
    let symmetry = state.painting.symmetry != crate::paint::Symmetry::None;
    for (strokes, act, on) in [(signs::SYMMETRY, Act::Symmetries, symmetry), (signs::FILTER, Act::Side(Side::Filter), state.side == Some(Side::Filter)), (signs::LAYERS, Act::Side(Side::Layers), state.side == Some(Side::Layers))] {
        ui.tool(strokes, place(&mut x, 34), act, on);
    }
    _ = menu;
}
fn status(ui: &mut View, state: &State, area: &Rect) {
    let size = state.cropped().map_or(state.painting.size(), |area| (area.width(), area.height()));
    let x = ui.line(&NORMAL, 13, area.left, area, &format!("{} × {}", size.0, size.1), tone(MUTED)) + 18;
    let hint = match ui.hot {
        Some(Act::Tool(tool)) => Some(tool.name()),
        Some(Act::Save) => Some("Speichern"),
        Some(Act::Undo) => Some("Rückgängig"),
        Some(Act::Redo) => Some("Wiederholen"),
        Some(Act::Slide(Slider::Wide)) => Some("Dicke"),
        Some(Act::Symmetries) => Some("Symmetrie"),
        Some(Act::Side(Side::Colors)) => Some("Farben"),
        Some(Act::Side(Side::Filter)) => Some("Filter"),
        Some(Act::Side(Side::Layers)) => Some("Ebenen"),
        Some(Act::AddLayer) => Some("Neue Ebene"),
        Some(Act::AddBrush) => Some("Neuer Pinsel aus diesem"),
        Some(Act::DropBrush) => Some("Diesen Pinsel löschen"),
        Some(Act::Keep) => Some("Diese Farbe merken"),
        Some(Act::Eye(at)) => Some(if state.painting.layers().get(at).is_some_and(|layer| layer.shown) { "Ausblenden" } else { "Einblenden" }),
        _ => state.note.as_deref(),
    };
    let zoom = format!("{} %", state.percent);
    let place = Rect::new(area.right - NORMAL.width(&zoom, 13) - 16, area.top + 4, area.right, area.bottom - 4);
    if let Some(hint) = hint {
        ui.within(&NORMAL, 13, x, area, (place.left - 10 - x).max(0), hint, tone(MUTED));
    }
    ui.hover(&place, 8, Act::Zooms);
    ui.line(&NORMAL, 13, place.left + 8, area, &zoom, tone(MUTED));
    ui.hit(place, Act::Zooms);
}
/// Das Bild mit allem, was gerade daran geschieht
fn sheet(ui: &mut View, state: &mut State, area: &Rect) {
    let dirty = state.refresh();
    let (percent, origin, lit) = (state.percent, state.origin, ui.lit);
    let size = state.painting.size();
    let far = |at: i32| (i64::from(at) * i64::from(percent) / 100) as i32;
    let real = Rect::sized(origin.0, origin.1, far(size.0).max(1), far(size.1).max(1));
    ui.hit(*area, Act::Sheet);
    let scale = ui.canvas.scale();
    let near = scale.around(&real);
    let mut canvas = ui.canvas.clipped(area);
    grafik::plate::plate(&mut canvas, &near, 4, (0, 0), (0, 0), Some(Shadow { color: 0x14143c, alpha: if is_dark() { 130 } else { 60 }, blur: 22, down: 7 }));
    let Some((_, sheet)) = &state.sheet else { return };
    if percent < 100 {
        let scales = (Scale::small(100), Scale::small(percent));
        let fresh = state.shown.as_ref().is_none_or(|shown| shown.0 != percent || shown.1.bounds() != real.moved(-real.left, -real.top));
        if fresh {
            state.shown = Surface::new(real.width(), real.height(), 0).map(|new| (percent, new));
        }
        let Some((_, small)) = &mut state.shown else { return };
        let old = if fresh { small.bounds() } else if dirty.is_empty() { Rect::default() } else { Rect::new(far(dirty.left) - 1, far(dirty.top) - 1, far(dirty.right) + 2, far(dirty.bottom) + 2).meet(&small.bounds()) };
        (old.top..old.bottom).for_each(|y| sheet.read_as(scales, y, old.left, &mut small.row(y)[old.left as usize..old.right as usize], true));
        canvas.real().rows(&real, |y, first, row| {
            let from = (first - real.left) as usize;
            row.copy_from_slice(&small.read(y - real.top)[from..from + row.len()]);
        });
    } else {
        canvas.real().rows(&real, |y, first, row| {
            let line = sheet.read(((i64::from(y - real.top) * 100 / i64::from(percent)) as i32).min(size.1 - 1));
            for (x, pixel) in (first - real.left..).zip(row) {
                *pixel = line[((i64::from(x) * 100 / i64::from(percent)) as usize).min(line.len() - 1)];
            }
        });
    }
    // Stark vergrößert zeigt ein feines Raster die einzelnen Punkte.
    if percent >= 800 {
        let seen = real.meet(&scale.rect(area));
        let mut canvas = canvas.real();
        let step = |at: i32, from: i32| (i64::from(at - from) * 100 / i64::from(percent)) as i32;
        for x in step(seen.left, real.left).max(1)..=step(seen.right, real.left).min(size.0 - 1) {
            canvas.blend(&Rect { left: real.left + far(x), right: real.left + far(x) + 1, ..seen }, 0x7f7f8c, 70);
        }
        for y in step(seen.top, real.top).max(1)..=step(seen.bottom, real.top).min(size.1 - 1) {
            canvas.blend(&Rect { top: real.top + far(y), bottom: real.top + far(y) + 1, ..seen }, 0x7f7f8c, 70);
        }
    }
    axes(&mut canvas.real(), state, &real);
    if let Some(crop) = state.cropped() {
        let kept = Rect::new(real.left + far(crop.left), real.top + far(crop.top), real.left + far(crop.right), real.top + far(crop.bottom));
        bildblatt::pick::veil(&mut canvas.real(), &real, &kept, 0, 107, 2);
    }
    if let Some(typing) = &state.typing {
        let (corner, size) = (typing.corner(), far(typing.size).max(1));
        let (x, y, high) = (real.left + far(corner.0), real.top + far(corner.1), BOLD.line(size));
        let mut canvas = canvas.real();
        let entry = &typing.entry;
        let wide = |to: usize| BOLD.width(&entry.text[..to], size);
        canvas.blend(&Rect::new(x + wide(entry.selected().start), y, x + wide(entry.selected().end), y + high), ui.fill, 90);
        let end = canvas.text(ui.cache, &BOLD, size, x, y, &entry.text, state.color);
        // Gestrichelt darunter, damit man das Feld auch leer sieht
        let line = scale.line(2);
        for at in (x..end.max(x + 8 * size)).step_by(8 * line as usize) {
            canvas.fill(&Rect::sized(at, y + high, 5 * line, line), state.color);
        }
        if lit {
            canvas.fill(&Rect::sized(x + wide(entry.caret), y + high / 8, line, high * 3 / 4), state.color);
        }
    }
}
/// Feine Linien, an denen sich das Gemalte spiegelt
fn axes(canvas: &mut grafik::Canvas, state: &State, real: &Rect) {
    use crate::paint::Symmetry;
    if !matches!(state.tool, Tool::Pen | Tool::Brush | Tool::Eraser | Tool::Line | Tool::Arrow | Tool::Frame | Tool::Ellipse) || state.painting.symmetry == Symmetry::None {
        return;
    }
    let middle = ((real.left + real.right) / 2, (real.top + real.bottom) / 2);
    let mut dots = |from: (i32, i32), to: (i32, i32)| {
        let count = (to.0 - from.0).abs().max((to.1 - from.1).abs()).max(1);
        for at in (0..count).step_by(9) {
            let place = (from.0 + (i64::from(to.0 - from.0) * i64::from(at) / i64::from(count)) as i32, from.1 + (i64::from(to.1 - from.1) * i64::from(at) / i64::from(count)) as i32);
            canvas.blend(&Rect::sized(place.0 - 1, place.1 - 1, 2, 2).meet(real), 0x8c6bd8, 170);
        }
    };
    dots((middle.0, real.top), (middle.0, real.bottom));
    if state.painting.symmetry != Symmetry::Sides {
        dots((real.left, middle.1), (real.right, middle.1));
    }
    if state.painting.symmetry == Symmetry::Circle {
        let by = real.height().min(real.width()) / 2;
        dots((middle.0 - by, middle.1 - by), (middle.0 + by, middle.1 + by));
        dots((middle.0 - by, middle.1 + by), (middle.0 + by, middle.1 - by));
    }
}
