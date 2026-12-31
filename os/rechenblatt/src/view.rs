// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeichnet das Fenster des Rechners.
use crate::{pages, signs, state::{Act, Answer, Key, Mode, State, COLOR, ICON, MODES}};
use alloc::format;
use blatt::{base::{grid, BAR, EDGE}, Ui};
use grafik::{is_dark, mix, sign, theme::*, tone, Rect, Surface, TextCache, BOLD, CONSOLE, NORMAL};
use rechenwerk::show::{based, number};

/// Zeichen, die es als Taste gibt, für die Tastatur
pub const PLAIN: &str = "()0123456789,+-×÷%";
pub const SCIENCE: &str = "^!²πe";
const STANDARD_KEYS: [Key; 20] = [Key::Clear, Key::Sign('('), Key::Sign(')'), Key::Back, Key::Sign('7'), Key::Sign('8'), Key::Sign('9'), Key::Sign('÷'), Key::Sign('4'), Key::Sign('5'), Key::Sign('6'), Key::Sign('×'),
    Key::Sign('1'), Key::Sign('2'), Key::Sign('3'), Key::Sign('-'), Key::Sign('%'), Key::Sign('0'), Key::Sign(','), Key::Sign('+')];
const SCIENCE_KEYS: [Key; 30] = [Key::Word("sin"), Key::Word("cos"), Key::Word("tan"), Key::Clear, Key::Back, Key::Word("√"), Key::Sign('²'), Key::Sign('^'), Key::Sign('!'), Key::Sign('÷'), Key::Word("log"), Key::Sign('7'), Key::Sign('8'),
    Key::Sign('9'), Key::Sign('×'), Key::Word("ln"), Key::Sign('4'), Key::Sign('5'), Key::Sign('6'), Key::Sign('-'), Key::Sign('π'), Key::Sign('1'), Key::Sign('2'), Key::Sign('3'), Key::Sign('+'), Key::Sign('('), Key::Sign(')'), Key::Sign('0'),
    Key::Sign(','), Key::Equals];
const CODER_KEYS: [Key; 30] = [Key::Word("AND"), Key::Word("OR"), Key::Word("XOR"), Key::Word("NOT"), Key::Word("<<"), Key::Word(">>"), Key::Sign('A'), Key::Sign('B'), Key::Sign('7'), Key::Sign('8'), Key::Sign('9'), Key::Sign('÷'), Key::Sign('C'),
    Key::Sign('D'), Key::Sign('4'), Key::Sign('5'), Key::Sign('6'), Key::Sign('×'), Key::Sign('E'), Key::Sign('F'), Key::Sign('1'), Key::Sign('2'), Key::Sign('3'), Key::Sign('-'), Key::Sign('('), Key::Sign(')'), Key::Sign('0'), Key::Clear, Key::Back,
    Key::Sign('+')];
const UNIT_KEYS: [Key; 12] = [Key::Sign('7'), Key::Sign('8'), Key::Sign('9'), Key::Sign('4'), Key::Sign('5'), Key::Sign('6'), Key::Sign('1'), Key::Sign('2'), Key::Sign('3'), Key::Back, Key::Sign('0'), Key::Sign(',')];

pub type View<'a, 'b> = Ui<'a, 'b, Act>;

pub fn draw(state: &mut State, image: &mut Surface, cache: &mut TextCache) {
    let mut base = core::mem::take(&mut state.base);
    base.draw(image, cache, COLOR, |ui, (width, height)| {
        let left = ui.icon(sign::SUM, ICON);
        if !state.mini {
            let name = MODES.iter().find(|one| one.0 == state.mode).map_or("", |one| one.1);
            let place = Rect::sized(left, 8, BOLD.width(name, 14) + 38, 30);
            ui.hover(&place, 8, Act::Modes);
            let end = ui.line(&BOLD, 14, left + 7, &place, name, tone(INK));
            ui.sign(sign::DOWN, &Rect::sized(end + 5, place.top, 16, 30), 14, tone(INK));
            ui.hit(place, Act::Modes);
        }
        if state.mode == Mode::Standard {
            let place = Rect::sized(width - 152, 8, 30, 30);
            ui.hover(&place, 8, Act::Mini);
            ui.sign(if state.mini { signs::LARGE } else { signs::SMALL }, &place, 17, tone(INK));
            ui.hit(place, Act::Mini);
        }
        let aside = if state.history && state.has_keys() { 280 } else { 0 };
        let sheet = Rect::new(EDGE, BAR, width - EDGE - aside, height - EDGE);
        ui.panel(&sheet);
        match state.mode {
            Mode::Standard | Mode::Science | Mode::Coder => calculator(ui, state, &sheet),
            Mode::Units => pages::units(ui, state, &sheet),
            Mode::Graph => pages::graph(ui, state, &sheet),
            Mode::Days => pages::days(ui, state, &sheet),
            Mode::Wage => pages::wage(ui, state, &sheet),
        }
        if aside > 0 {
            history(ui, state, &Rect::new(sheet.right + EDGE, BAR, width - EDGE, height - EDGE));
        }
    });
    state.base = base;
}
fn calculator(ui: &mut View, state: &State, sheet: &Rect) {
    let mut y = sheet.top + 9;
    if !state.mini {
        let mut right = sheet.right - 12;
        let mut tool = |ui: &mut View, strokes, act, on| {
            ui.tool(strokes, Rect::sized(right - 34, y, 34, 34), act, on);
            right -= 38;
        };
        tool(ui, signs::CLOCK, Act::History, state.history);
        if state.mode == Mode::Science {
            tool(ui, signs::RIBBON, Act::Keep, false);
            ui.choice(Rect::sized(sheet.left + 12, y, 128, 32), &[("Grad", Act::Radians(false)), ("Bogen", Act::Radians(true))], state.radians.into());
        }
        y += 36;
    }
    // Die Rechnung, und bei einer langen ihr Ende
    let (side, small, row, large, high) = if state.mini { (14, 14, 20, 32, 40) } else { (20, 17, 26, 50, 62) };
    let area = Rect::sized(sheet.left + side, y, sheet.width() - 2 * side, row);
    let sum = format!("{}{}", state.sum(), if state.answer.is_some() { " =" } else { "" });
    let (hits, cache) = (&mut ui.hits, &mut *ui.cache);
    ui.canvas.clipped(&area).text(cache, &NORMAL, small, area.right - NORMAL.width(&sum, small), y + (row - NORMAL.line(small)) / 2, &sum, tone(MUTED));
    let area = Rect::sized(area.left, area.bottom, area.width(), high);
    hits.push((area, Act::Value));
    let value = state.value();
    let text = match (&state.trouble, &value) {
        (Some(trouble), _) => trouble.text().into(),
        (None, Some(value)) => state.shown(value),
        (None, None) if state.text.is_empty() => "0".into(),
        _ => "…".into(),
    };
    let most = if state.trouble.is_some() { large / 2 } else { large };
    let size = (14..=most).rev().find(|size| BOLD.width(&text, *size) <= area.width()).unwrap_or(14);
    ui.right(&BOLD, size, &area, &text, tone(if state.answer.is_some() || state.text.is_empty() || state.trouble.is_some() { INK } else { MUTED }));
    y = area.bottom + 10;
    let inside = Rect::new(sheet.left + 12, y, sheet.right - 12, sheet.bottom - 12);
    match state.mode {
        Mode::Science => {
            let mut x = inside.left;
            for (name, value) in &state.names {
                let label = format!("{name} = {}", number(value, 8));
                let place = Rect::sized(x, y, NORMAL.width(&label, 13) + 22, 28);
                if place.right <= inside.right {
                    ui.canvas.rounded(&place, 9, tone(ELEVATED));
                    ui.hover(&place, 9, Act::Name(*name));
                    ui.middle(&NORMAL, 13, &place, &label, tone(INK));
                    ui.hit(place, Act::Name(*name));
                }
                x = place.right + 6;
            }
            if state.names.is_empty() {
                ui.within(&NORMAL, 13, inside.left + 8, &Rect::sized(x, y, 1, 28), inside.width() - 12, "Merke Ergebnisse unter a, b, c oder d", tone(MUTED));
            }
            keys(ui, state, &Rect { top: y + 38, ..inside }, 5, &SCIENCE_KEYS);
        }
        Mode::Coder => {
            let bits = state.bits();
            for (name, radix) in [("HEX", 16), ("DEZ", 10), ("OKT", 8), ("BIN", 2)] {
                let place = Rect::sized(inside.left, y, inside.width(), 29);
                let (chosen, act) = (state.radix == radix, Act::Base(radix));
                if chosen { ui.card(&place, 9) } else { ui.hover(&place, 9, act) }
                ui.line(&BOLD, 12, place.left + 11, &place, name, if chosen { ui.link } else { tone(MUTED) });
                let text = based(bits, radix);
                let room = place.width() - 72;
                let size = (8..=13).rev().find(|size| CONSOLE.width(&text, *size) <= room).unwrap_or(8);
                ui.within(&CONSOLE, size, place.left + 60, &place, room, &text, tone(INK));
                ui.hit(place, act);
                y += 32;
            }
            keys(ui, state, &Rect { top: y + 8, ..inside }, 6, &CODER_KEYS);
        }
        _ => keys(ui, state, &inside, 4, &STANDARD_KEYS),
    }
}
/// Die Tasten. Fehlt das Gleich, liegt es darunter über die ganze Breite.
fn keys(ui: &mut View, state: &State, area: &Rect, columns: i32, all: &[Key]) {
    let gap = if state.mini { 5 } else { 7 };
    let rows = all.len() as i32 / columns;
    let wide = !all.contains(&Key::Equals) && state.mode != Mode::Units;
    let places = grid(area, columns, rows + i32::from(wide), gap);
    for (&key, &place) in all.iter().zip(&places) {
        one_key(ui, state, key, place);
    }
    if wide {
        let last = &places[(rows * columns) as usize..];
        one_key(ui, state, Key::Equals, last[0].join(&last[columns as usize - 1]));
    }
}
fn one_key(ui: &mut View, state: &State, key: Key, area: Rect) {
    let card = tone(if is_dark() { ELEVATED } else { SURFACE });
    let radius = if state.mini { 10 } else { 13 };
    let digit = matches!(key, Key::Sign(c) if c.is_ascii_hexdigit() || c == ',');
    let step = matches!(key, Key::Sign('+' | '-' | '×' | '÷'));
    if let Key::Sign(c) = key {
        // Ziffern, die es zu dieser Basis nicht gibt
        if state.mode == Mode::Coder && c.is_ascii_hexdigit() && c.to_digit(state.radix).is_none() {
            ui.plate(&area, radius, (card, 90), (0, 0), None);
            return ui.middle(&NORMAL, 19, &area, c.encode_utf8(&mut [0; 4]), tone(FAINT));
        }
    }
    let (back, ink) = if key == Key::Equals { (ui.fill, WHITE) } else if step { (mix(card, ui.fill, if is_dark() { 60 } else { 36 }), ui.link) } else { (card, tone(if digit { INK } else { MUTED })) };
    let place = ui.key(area, radius, Act::Key(key), back);
    let size = if digit || step || key == Key::Equals { if state.mini { 17 } else { 20 } } else { 15 };
    let mut letter = [0; 4];
    let label = match key {
        Key::Back => return ui.sign(sign::WIPE, &place, if state.mini { 17 } else { 20 }, ink),
        Key::Clear => "AC",
        Key::Equals => "=",
        Key::Word(word) => word,
        Key::Sign('²') => "x²",
        Key::Sign('^') => {
            let wide = NORMAL.width("x", 15) + NORMAL.width("y", 11) + 1;
            let x = ui.line(&NORMAL, 15, place.left + (place.width() - wide) / 2, &place, "x", ink);
            ui.line(&NORMAL, 11, x + 1, &place.moved(0, -5), "y", ink);
            return;
        }
        Key::Sign('-') => "−",
        Key::Sign(c) => c.encode_utf8(&mut letter),
    };
    ui.middle(if step || key == Key::Equals { &BOLD } else { &NORMAL }, size, &place, label, ink);
}
pub fn unit_keys(ui: &mut View, state: &State, area: &Rect) {
    keys(ui, state, area, 3, &UNIT_KEYS);
}
fn history(ui: &mut View, state: &mut State, area: &Rect) {
    ui.panel(area);
    let head = Rect::sized(area.left, area.top + 9, area.width(), 34);
    ui.line(&BOLD, 15, area.left + 18, &head, "Verlauf", tone(INK));
    if state.past.is_empty() {
        ui.line(&NORMAL, 13, area.left + 18, &head.moved(0, 38), "Noch nichts gerechnet", tone(MUTED));
        return;
    }
    ui.tool(sign::BIN, Rect::sized(area.right - 44, head.top, 34, 34), Act::Forget, false);
    let list = Rect::new(area.left + 10, head.bottom + 4, area.right - 10, area.bottom - 10);
    let high = 58;
    state.scroll = state.scroll.min((state.past.len() as i32 * high - list.height()).max(0));
    let mut hits = alloc::vec![];
    {
        let mut canvas = ui.canvas.clipped(&list);
        let mut part = Ui { canvas: &mut canvas, cache: ui.cache, hits: alloc::vec![], hot: ui.hot, down: ui.down, depths: alloc::vec![], lit: false, fill: ui.fill, link: ui.link, sheet: ui.sheet };
        for (at, (sum, result)) in state.past.iter().enumerate() {
            let place = Rect::sized(list.left, list.top + at as i32 * high - state.scroll, list.width(), high - 4);
            if place.bottom < list.top || place.top > list.bottom {
                continue;
            }
            let act = Act::Past(at);
            part.hover(&place, 11, act);
            let room = place.width() - 20;
            for (font, size, text, top, color) in [(&NORMAL, 13, sum, 6, MUTED), (&BOLD, 19, result, 23, INK)] {
                let row = Rect::sized(place.left + 10, place.top + top, room, 24);
                let size = (11..=size).rev().find(|size| font.width(text, *size) <= room).unwrap_or(11);
                if font.width(text, size) <= room { part.right(font, size, &row, text, tone(color)) } else { part.within(font, size, row.left, &row, room, text, tone(color)) }
            }
            hits.push((place.meet(&list), act));
        }
    }
    ui.hits.extend(hits);
}
/// Für Tests: was gerade groß dasteht
pub fn large(state: &State) -> alloc::string::String {
    match (&state.trouble, state.value()) {
        (Some(trouble), _) => trouble.text().into(),
        (None, Some(value @ (Answer::Number(_) | Answer::Bits(_)))) => state.shown(&value),
        _ => alloc::string::String::new(),
    }
}
