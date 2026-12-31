// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Seiten rechts neben dem Bild: Pinsel, Ebenen, Farben, Filter und die Größe des Bilds
use crate::{brush::{Grain, Kind, Pool, Tip, Turn, BUILT_IN}, hue, pixel::{faded, over, Ink, Mode, MODES}, signs, state::{checked, Act, Side, Slider, State}, view::{color, slider, View}};
use alloc::{format, vec, vec::Vec};
use blatt::{entry::Style, ui::CROSS};
use grafik::{is_dark, mix, plate::{plate, Shadow}, sign, theme::*, tone, Canvas, Color, Rect, Scale, BOLD, NORMAL};

/// Höhe eines Pinsels und einer Ebene in der Liste
const BRUSH: i32 = 70;
const LAYER: i32 = 53;
/// Kleines Bild einer Ebene und die Probe eines Pinsels
const SMALL: (i32, i32) = (64, 38);
const PROBE: (i32, i32) = (220, 36);

/// Bilder, die nur neu gerechnet werden, wenn sich etwas geändert hat
#[derive(Default)]
pub struct Thumbs {
    layers: Option<(u32, (i32, i32), Vec<Vec<Ink>>)>,
    brushes: Vec<(Kind, Color, (i32, i32), Vec<Ink>)>,
    ring: Option<(i32, Vec<Ink>)>,
}
fn put(canvas: &mut Canvas, corner: (i32, i32), wide: i32, inks: &[Ink]) {
    let area = Rect::sized(corner.0, corner.1, wide, inks.len() as i32 / wide.max(1));
    canvas.rows(&area, |y, first, row| {
        let from = ((y - area.top) * wide + first - area.left) as usize;
        row.iter_mut().zip(&inks[from..]).for_each(|(to, &new)| *to = over(0xff00_0000 | *to, new) & 0xff_ffff);
    });
}
/// Eine Wellenlinie, wie dieser Pinsel sie malt
fn probe(kind: &Kind, color: Color, scale: Scale) -> ((i32, i32), Vec<Ink>) {
    let size = (scale.size(PROBE.0), scale.size(PROBE.1));
    let mut inks = vec![0; (size.0 * size.1) as usize];
    // Dicke Pinsel zeigen sich etwas dünner, sonst passen sie nicht hinein.
    let wide = if kind.form == crate::brush::Form::Blocks { scale.size(5) * 256 } else { (scale.size(9 * 256 / 2)).min(size.1 * 256 * 500 / kind.size.max(1)) };
    let mut tip = Tip::new(kind, color, wide, 77);
    let mut pool = Pool { inks: &mut inks, size };
    let place = |at: i32| {
        let (sine, _) = grafik::around(i64::from(at) * grafik::TURN / 30, 4096);
        let (half, _) = grafik::around(i64::from(at) * grafik::TURN / 60, 1000);
        let x = size.0 * 256 * 6 / 100 + at * (size.0 * 256 * 88 / 100) / 30;
        ((x, size.1 * 128 + (i64::from(size.1) * 256 * sine / 4096 / 5) as i32), (50 + half * 95 / 100) as i32)
    };
    for at in 1..=30 {
        tip.line(&mut pool, &Turn::NONE, place(at - 1), place(at));
    }
    let (grain, strong) = (Grain::default(), kind.strong as u32 * 255 / 1000);
    for (at, ink) in (0..).zip(&mut inks) {
        *ink = faded(faded(*ink, grain.left(at % size.0, at / size.0, kind.grain)), strong);
    }
    (size, inks)
}
/// Ein kleines Bild jeder Ebene auf Kästchen, aus neun Stellen je Punkt gemittelt
fn small(state: &State, size: (i32, i32)) -> Vec<Vec<Ink>> {
    let whole = state.painting.size();
    state.painting.layers().iter().map(|layer| (0..size.0 * size.1).map(|at| {
        let mut sums = [4u32; 4];
        for part in 0..9 {
            let spot = |at: i32, part: i32, size: i32, whole: i32| (i64::from(3 * at + part) * i64::from(whole) / i64::from(3 * size)).min(i64::from(whole - 1)) as usize;
            let ink = layer.inks[spot(at / size.0, part / 3, size.1, whole.1) * whole.0 as usize + spot(at % size.0, part % 3, size.0, whole.0)];
            sums.iter_mut().zip(crate::pixel::channels(ink)).for_each(|(sum, part)| *sum += part);
        }
        checked(crate::pixel::join(sums.map(|sum| sum / 9)), at % size.0 * 13 / size.0 + at / size.0 * 8 / size.1)
    }).collect()).collect()
}

pub fn draw(ui: &mut View, state: &mut State, area: &Rect) {
    let Some(side) = state.side else { return };
    let title = match side {
        Side::Brushes => "Pinsel",
        Side::Layers => "Ebenen",
        Side::Colors => "Farben",
        Side::Filter => "Filter",
        Side::Size => "Größe ändern",
    };
    let head = Rect::sized(area.left + 16, area.top + 9, area.width() - 26, 34);
    ui.line(&BOLD, 15, head.left, &head, title, tone(INK));
    let button = |at: i32| Rect::sized(head.right - 34 - 36 * at, head.top, 34, 34);
    ui.tool(CROSS, button(0), Act::Shut, false);
    match side {
        Side::Brushes => {
            ui.tool(sign::PLUS, button(1), Act::AddBrush, false);
            if state.brush >= BUILT_IN {
                ui.tool(sign::BIN, button(2), Act::DropBrush, false);
            }
        }
        Side::Layers => ui.tool(sign::PLUS, button(1), Act::AddLayer, false),
        _ => {}
    }
    let inside = Rect::new(area.left + 10, head.bottom + 9, area.right - 10, area.bottom);
    match side {
        Side::Brushes => brushes(ui, state, &inside),
        Side::Layers => layers(ui, state, &inside),
        Side::Colors => colors(ui, state, &inside),
        Side::Filter => filter(ui, state, &inside),
        Side::Size => size(ui, state, &inside),
    }
}
/// Eine Zeile mit Namen, Regler und Zahl
fn row(ui: &mut View, state: &State, area: &Rect, y: &mut i32, name: &str, which: Slider) {
    let line = Rect::sized(area.left + 6, *y, area.width() - 12, 37);
    ui.line(&NORMAL, 13, line.left, &line, name, tone(INK));
    let value = state.value(which);
    slider(ui, &Rect { left: line.left + 98, right: line.right - 36, ..line }, which, value);
    ui.right(&NORMAL, 13, &line, &format!("{value}"), tone(MUTED));
    *y += 37;
}
fn part(ui: &mut View, area: &Rect, y: i32) {
    ui.canvas.fill(&Rect::new(area.left - 9, y, area.right + 10, y + 1), tone(HAIRLINE));
}
fn brushes(ui: &mut View, state: &mut State, area: &Rect) {
    let list = Rect { bottom: area.bottom - 128, ..*area };
    let most = (state.kinds.len() as i32 * BRUSH - list.height()).max(0);
    state.scroll = state.scroll.clamp(0, most);
    let (ink, scale) = (tone(INK), ui.canvas.scale());
    state.thumbs.brushes.truncate(state.kinds.len());
    for (at, kind) in state.kinds.iter().enumerate() {
        let place = Rect::sized(list.left, list.top + at as i32 * BRUSH - state.scroll, list.width(), BRUSH - 4);
        let seen = place.meet(&list);
        if seen.is_empty() {
            continue;
        }
        let chosen = state.brush == at;
        let mut canvas = ui.canvas.clipped(&Rect { left: list.left - 9, right: list.right + 9, ..list });
        if chosen {
            let dark = is_dark();
            plate(&mut canvas, &place, 10, (tone(if dark { ELEVATED } else { SURFACE }), 255), (0, 0), Some(Shadow { color: 0x1b1a1f, alpha: if dark { 60 } else { 34 }, blur: 9, down: 2 }));
        } else if ui.hot == Some(Act::Brush(at)) {
            plate(&mut canvas, &place, 10, (ink, 16), (0, 0), None);
        }
        canvas.text(ui.cache, if chosen { &BOLD } else { &NORMAL }, 13, place.left + 10, place.top + 6, &kind.name, if chosen { ui.link } else { tone(MUTED) });
        let size = (scale.size(PROBE.0), scale.size(PROBE.1));
        if state.thumbs.brushes.get(at).is_none_or(|old| old.0 != *kind || old.1 != ink || old.2 != size) {
            let (size, inks) = probe(kind, ink, scale);
            let new = (kind.clone(), ink, size, inks);
            // Weiter unten liegende fehlen, bis man zu ihnen rollt.
            while state.thumbs.brushes.len() <= at {
                state.thumbs.brushes.push((kind.clone(), !0, (1, 1), vec![0]));
            }
            state.thumbs.brushes[at] = new;
        }
        let shown = &state.thumbs.brushes[at];
        let real = scale.rect(&place);
        put(&mut canvas.real(), (real.left + scale.size(12), real.top + scale.size(26)), shown.2.0, &shown.3);
        ui.hit(seen, Act::Brush(at));
    }
    part(ui, area, list.bottom);
    let mut y = list.bottom + 8;
    row(ui, state, area, &mut y, "Deckkraft", Slider::Strong);
    row(ui, state, area, &mut y, "Körnung", Slider::Grain);
    row(ui, state, area, &mut y, "Glätten", Slider::Smooth);
}
fn layers(ui: &mut View, state: &mut State, area: &Rect) {
    let list = Rect { bottom: area.bottom - 134, ..*area };
    let count = state.painting.layers().len();
    state.scroll = state.scroll.clamp(0, (count as i32 * LAYER - list.height()).max(0));
    let scale = ui.canvas.scale();
    let size = (scale.size(SMALL.0), scale.size(SMALL.1));
    if !state.painting.is_busy() && state.thumbs.layers.as_ref().is_none_or(|old| old.0 != state.painting.version || old.1 != size || old.2.len() != count) {
        state.thumbs.layers = Some((state.painting.version, size, small(state, size)));
    }
    for at in 0..count {
        let layer = &state.painting.layers()[at];
        let place = Rect::sized(list.left, list.top + (count - 1 - at) as i32 * LAYER - state.scroll, list.width(), LAYER - 4);
        let seen = place.meet(&list);
        if seen.is_empty() {
            continue;
        }
        let chosen = state.painting.now() == at;
        ui.hit(seen, Act::Layer(at));
        let mut canvas = ui.canvas.clipped(&Rect { left: list.left - 9, right: list.right + 9, ..list });
        let mut row = View { canvas: &mut canvas, cache: ui.cache, hits: Vec::new(), hot: ui.hot, down: ui.down, depths: Vec::new(), lit: ui.lit, fill: ui.fill, link: ui.link, sheet: ui.sheet };
        if chosen { row.card(&place, 10) } else { row.hover(&place, 10, Act::Layer(at)) }
        let faint = if layer.shown { tone(INK) } else { mix(tone(INK), ui.sheet, 140) };
        // Was nur auf der darunter zu sehen ist, steht eingerückt.
        let inset = if layer.clipped { 12 } else { 0 };
        let eye = Rect::sized(place.left + 3 + inset, place.top + 8, 33, 33);
        row.hover(&eye, 9, Act::Eye(at));
        row.sign(if layer.shown { sign::EYE } else { signs::EYE_SHUT }, &eye, 18, faint);
        row.hit(eye.meet(&list), Act::Eye(at));
        let small = Rect::sized(eye.right + 6, place.top + (place.height() - SMALL.1) / 2, SMALL.0, SMALL.1);
        row.plate(&small.grown(1), 5, (tone(HAIRLINE), 255), (0, 0), None);
        if let Some(inks) = state.thumbs.layers.as_ref().and_then(|thumbs| thumbs.2.get(at)) {
            let real = scale.rect(&small);
            put(&mut row.canvas.real(), (real.left, real.top), size.0, inks);
        }
        let text = Rect::new(small.right + 10, place.top, place.right - 38, place.bottom);
        let naming = state.naming.as_ref().filter(|naming| naming.0 == at);
        if let Some((_, entry)) = naming {
            entry.draw(&mut row, Rect::new(text.left - 4, place.top + 8, place.right - 6, place.bottom - 8), Act::Naming, &Style { font: &NORMAL, right: false, focused: true, wrong: false }, "Name");
        } else {
            let mode = MODES.iter().find(|mode| mode.0 == layer.mode && layer.mode != Mode::Normal).map(|mode| mode.1);
            let about: Vec<&str> = [mode, layer.locked.then_some("Gesperrt"), layer.clipped.then_some("Nur darunter")].into_iter().flatten().collect();
            let line = if about.is_empty() { text } else { Rect { bottom: text.top + 29, top: text.top + 5, ..text } };
            row.within(&BOLD, 13, text.left, &line, text.width(), &layer.name, faint);
            if !about.is_empty() {
                row.within(&NORMAL, 12, text.left, &Rect { top: text.top + 25, bottom: text.bottom - 3, ..text }, text.width(), &about.join(", "), tone(MUTED));
            }
            let more = Rect::sized(place.right - 36, place.top + 8, 33, 33);
            row.hover(&more, 9, Act::More(at));
            row.sign(sign::MORE, &more, 16, tone(INK));
            row.hit(more.meet(&list), Act::More(at));
        }
        let hits = row.hits;
        ui.hits.extend(hits.into_iter().filter(|hit| !hit.0.is_empty()));
    }
    part(ui, area, list.bottom);
    let mut y = list.bottom + 8;
    row(ui, state, area, &mut y, "Deckkraft", Slider::Layer);
    let layer = state.painting.layer();
    let line = Rect::sized(area.left + 6, y, area.width() - 12, 40);
    ui.line(&NORMAL, 13, line.left, &line, "Mischen", tone(INK));
    let modes = ui.key(Rect::new(line.left + 98, line.top + 3, line.right, line.bottom - 3), 9, Act::Modes, tone(if is_dark() { ELEVATED } else { SURFACE }));
    let name = MODES.iter().find(|mode| mode.0 == layer.mode).map_or("", |mode| mode.1);
    ui.line(&BOLD, 13, modes.left + 14, &modes, name, tone(INK));
    ui.sign(sign::DOWN, &Rect { left: modes.right - 32, right: modes.right - 14, ..modes }, 14, tone(INK));
    check(ui, &line.moved(0, 41), "Nur auf Bemaltem malen", layer.locked, Act::Lock);
}
fn check(ui: &mut View, line: &Rect, name: &str, on: bool, act: Act) {
    ui.line(&NORMAL, 13, line.left, line, name, tone(INK));
    ui.check(line.right - 18, line.top + (line.height() - 18) / 2, on);
    ui.hit(*line, act);
}
/// Außen und innen misst der Farbring so viel, in Hundertsteln seines Radius.
const RING: (i64, i64) = (100, 80);
fn ring(side: i32) -> Vec<Ink> {
    let half = i64::from(side) * 128;
    (0..i64::from(side) * i64::from(side)).map(|at| {
        let (x, y) = (at % i64::from(side) * 256 + 128 - half, at / i64::from(side) * 256 + 128 - half);
        let far = grafik::plate::root(x * x + y * y);
        let cover = (half * RING.0 / 100 - far + 128).min(far - half * RING.1 / 100 + 128).clamp(0, 255) as u32;
        if cover == 0 {
            return 0;
        }
        // Die Richtung findet sich in acht Schritten, jeder halbiert den Bogen.
        let mut turn = if x >= 0 { 0 } else { grafik::TURN / 2 };
        let mut step = grafik::TURN / 4;
        while step > 0 {
            let edge = grafik::around(turn + step, 4096);
            // Rechts herum liegt die Stelle dahinter, wenn das Kreuzprodukt nicht negativ ist.
            if edge.0 * y - edge.1 * x >= 0 {
                turn += step;
            }
            step /= 2;
        }
        crate::pixel::ink(hue::color([turn, 1000, 1000]), cover)
    }).collect()
}
fn colors(ui: &mut View, state: &mut State, area: &Rect) {
    let scale = ui.canvas.scale();
    let wheel = Rect::sized((area.left + area.right) / 2 - 118, area.top + 6, 236, 236);
    let real = scale.rect(&wheel);
    if state.thumbs.ring.as_ref().is_none_or(|ring| ring.0 != real.width()) {
        state.thumbs.ring = Some((real.width(), ring(real.width())));
    }
    if let Some((side, inks)) = &state.thumbs.ring {
        put(&mut ui.canvas.real(), (real.left, real.top), *side, inks);
    }
    ui.hit(wheel, Act::Wheel);
    let knob = |ui: &mut View, x: i32, y: i32, color: Color| {
        ui.plate(&Rect::sized(x - 10, y - 10, 20, 20), 10, (WHITE, 255), (0, 0), Some(Shadow { color: 0x1b1a1f, alpha: 90, blur: 5, down: 1 }));
        ui.canvas.rounded(&Rect::sized(x - 7, y - 7, 14, 14), 7, color);
    };
    let middle = ((wheel.left + wheel.right) / 2, (wheel.top + wheel.bottom) / 2);
    let to = grafik::around(state.hue[0], 118 * 90 / 100 * 256);
    knob(ui, middle.0 + (to.0 / 256) as i32, middle.1 + (to.1 / 256) as i32, hue::color([state.hue[0], 1000, 1000]));
    let field = Rect::sized(middle.0 - 62, middle.1 - 62, 124, 124);
    let (inner, tint) = (scale.rect(&field), state.hue[0]);
    let (across, down) = (i64::from(inner.width() - 1).max(1), i64::from(inner.height() - 1).max(1));
    let pure = hue::color([tint, 1000, 1000]);
    ui.canvas.real().rows(&inner, |y, first, row| {
        let dark = 255 - (i64::from(y - inner.top) * 255 / down) as u32;
        for (x, pixel) in (i64::from(first - inner.left)..).zip(row) {
            *pixel = mix(0, mix(WHITE, pure, (x * 255 / across) as u32), dark);
        }
    });
    ui.hit(field, Act::Field);
    knob(ui, field.left + (state.hue[1] * 124 / 1000) as i32, field.top + ((1000 - state.hue[2]) * 124 / 1000) as i32, state.color);
    let mut y = wheel.bottom + 14;
    let left = area.left + 6;
    let mut group = |ui: &mut View, name: &str, all: &[Color], more: bool| {
        ui.line(&BOLD, 13, left, &Rect::sized(left, y, 1, 26), name, tone(MUTED));
        y += 32;
        for (at, &one) in all.iter().enumerate() {
            let at = at as i32;
            color(ui, &Rect::sized(left + at % 7 * 36, y + at / 7 * 35, 27, 27), one, one == state.color, Act::Color(one));
        }
        let count = all.len() as i32;
        if more {
            ui.tool(sign::PLUS, Rect::sized(left + count % 7 * 36 - 2, y + count / 7 * 35 - 2, 31, 31), Act::Keep, false);
        }
        y += (count + i32::from(more) + 6) / 7 * 35 + 10;
    };
    group(ui, "Passt dazu", &hue::fitting(state.hue), false);
    group(ui, "Meine Palette", &state.palette, true);
    ui.line(&NORMAL, 13, left, &Rect::sized(left, y, 1, 24), &format!("#{:06X}", state.color), tone(MUTED));
}
fn filter(ui: &mut View, state: &State, area: &Rect) {
    let mut y = area.top + 4;
    row(ui, state, area, &mut y, "Helligkeit", Slider::Light);
    row(ui, state, area, &mut y, "Kontrast", Slider::Contrast);
    row(ui, state, area, &mut y, "Sättigung", Slider::Rich);
    row(ui, state, area, &mut y, "Weichzeichnen", Slider::Soft);
    y += 8;
    let half = (area.width() - 12 - 8) / 2;
    ui.button(Rect::sized(area.left + 6, y, half, 34), "Zurücksetzen", Act::Reset, false);
    ui.button(Rect::sized(area.left + 14 + half, y, half, 34), "Übernehmen", Act::Take, true);
    y += 44;
    ui.within(&NORMAL, 13, area.left + 6, &Rect::sized(area.left, y, 1, 24), area.width() - 12, &format!("Wirkt auf die Ebene „{}“.", state.painting.layer().name), tone(MUTED));
    y += 40;
    part(ui, area, y);
    let place = ui.key(Rect::sized(area.left + 6, y + 14, area.width() - 12, 36), 9, Act::CutOut, tone(if is_dark() { ELEVATED } else { SURFACE }));
    ui.sign(signs::SCISSORS, &Rect { left: place.left + 12, right: place.left + 32, ..place }, 18, tone(INK));
    ui.line(&BOLD, 13, place.left + 42, &place, "Hintergrund entfernen", tone(INK));
}
fn size(ui: &mut View, state: &State, area: &Rect) {
    let mut y = area.top + 4;
    let good = state.new_size().is_some();
    for (at, (name, act)) in [("Breite", Act::Width), ("Höhe", Act::Height)].into_iter().enumerate() {
        let line = Rect::sized(area.left + 6, y, area.width() - 12, 36);
        ui.line(&NORMAL, 13, line.left, &line, name, tone(INK));
        state.sizing.fields[at].draw(ui, Rect { left: line.left + 98, ..line }, act, &Style { font: &NORMAL, right: false, focused: state.sizing.focus == at, wrong: !good }, "Punkte");
        y += 46;
    }
    let line = Rect::sized(area.left + 6, y, area.width() - 12, 38);
    check(ui, &line, "Verhältnis behalten", state.sizing.bound, Act::Bound);
    check(ui, &line.moved(0, 38), "Harte Kanten", state.sizing.sharp, Act::Sharp);
    ui.button(Rect::sized(line.left, y + 90, line.width(), 36), "Übernehmen", Act::Resize, true);
}
