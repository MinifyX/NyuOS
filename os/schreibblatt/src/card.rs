// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Suchkarte: Felder mit Marken, ein Satz, was gefunden wird, und jeder Treffer mit dem, was daraus wird.
use crate::{sheet::{chip_width, field_rows, flow, FIELD_ROW}, state::{Act, Focus, State, Which}, view::{wrap, Ui, CROSS}};
use alloc::{format, string::String, vec::Vec};
use grafik::{is_dark, mix, sign, theme::*, tone, Color, Rect, BOLD, CONSOLE, NORMAL};
use core::ops::Range;

/// Höhe einer Zeile in der Liste und Schrift darin
const ROW: i32 = 29;
const SIZE: i32 = 13;

/// Zwei Möglichkeiten nebeneinander
fn pair(ui: &mut Ui, x: i32, y: i32, labels: [(&str, Act); 2], chosen: usize) -> i32 {
    let widths = labels.map(|label| BOLD.width(label.0, 13) + 22);
    let area = Rect::sized(x, y, widths[0] + widths[1] + 6, 34);
    ui.canvas.rounded(&area, 10, tone(ELEVATED));
    let mut left = x + 3;
    for (at, ((label, act), wide)) in labels.into_iter().zip(widths).enumerate() {
        let place = Rect::sized(left, y + 3, wide, 28);
        if at == chosen {
            ui.canvas.rounded(&place, 8, ui.fill);
        } else {
            ui.hover(&place, 8, act);
        }
        let font = if at == chosen { &BOLD } else { &NORMAL };
        ui.line(font, 13, left + (wide - font.width(label, 13)) / 2, &place, label, if at == chosen { WHITE } else { tone(MUTED) });
        ui.hit(place, act);
        left += wide;
    }
    area.right
}
/// Höchstens so viele Zeichen, Umbrüche werden zu Leerzeichen
fn short(text: &str, most: usize) -> String {
    let mut out: String = text.chars().take(most + 1).map(|c| if c.is_control() { ' ' } else { c }).collect();
    if out.chars().count() > most {
        out = out.chars().take(most.saturating_sub(1)).chain(['…']).collect();
    }
    out
}
/// Was in derselben Zeile um den Treffer herum steht, davor höchstens `front` Zeichen
fn around(text: &str, at: &Range<usize>, front: usize) -> (String, String) {
    let line = text[..at.start].rfind('\n').map_or(0, |at| at + 1);
    let mut before: Vec<char> = text[line..at.start].chars().rev().take(front).collect();
    before.reverse();
    let after = text[at.end..].split('\n').next().unwrap_or("");
    (before.into_iter().map(|c| if c.is_control() { ' ' } else { c }).collect(), after.chars().take(60).map(|c| if c.is_control() { ' ' } else { c }).collect())
}

pub fn draw(ui: &mut Ui, state: &mut State, most: Rect) {
    let lit = state.is_lit() && state.question.is_none();
    let selection = state.tab().doc.selection.range();
    let focus = state.focus;
    let wide = most.width() - 26;
    let find = &mut state.find;
    let doc = &state.tabs[state.active].doc;
    let high = |spots: &[_], caret| field_rows(spots, caret).0 * FIELD_ROW + 12;
    let find_high = high(&flow(&find.find, wide), find.find.caret);
    let with_high = high(&flow(&find.with, wide), find.with.caret);
    let sentence = find.sentence();
    let mut lines = wrap(&NORMAL, 13, wide, &sentence);
    lines.truncate(3);
    let numbers = if find.regex { Vec::new() } else { find.numbers() };
    let chips = find.replace && !find.regex;
    let mut used = 13 + 34 + 10 + find_high + 10 + 13 + 34 + 13;
    used += if find.regex { 0 } else { 44 } + if lines.is_empty() { 0 } else { 18 * lines.len() as i32 + 10 } + if find.replace { with_high + 10 } else { 0 } + if chips { 36 } else { 0 };
    let room = ((most.height() - used) / ROW).max(0) as usize;
    find.shown = find.matches.len().min(room).min(12);
    find.top = find.top.min(find.matches.len() - find.shown);
    let area = Rect::sized(most.left, most.top, most.width(), used + find.shown as i32 * ROW);
    ui.raised(&area, 14);
    ui.hit(area, Act::Card);

    let (left, right, mut y) = (area.left + 13, area.right - 13, area.top + 13);
    pair(ui, left, y, [("Suchen", Act::Mode(false)), ("Ersetzen", Act::Mode(true))], usize::from(find.replace));
    let ways = [("Einfach", Act::Way(false)), ("Regex", Act::Way(true))];
    let way = ways.iter().map(|way| BOLD.width(way.0, 13) + 22).sum::<i32>() + 6;
    pair(ui, right - 42 - way, y, ways, usize::from(find.regex));
    ui.tool(CROSS, Rect::sized(right - 32, y + 1, 32, 32), Act::Hide, true);
    y += 44;
    ui.field(Rect::sized(left, y, wide, find_high), &find.find, Focus::Find, focus == Focus::Find, lit, "Suchen nach …");
    y += find_high + 10;
    if !find.regex {
        let mut x = left;
        for (label, act, mark) in [("Baustein", Act::Menu(Which::Blocks), Some((sign::PLUS, true))), ("Vorlagen", Act::Menu(Which::Templates), Some((sign::DOWN, false))), ("Aus Markierung", Act::Example, None)] {
            let wide = BOLD.width(label, 13) + if mark.is_some() { 54 } else { 28 };
            ui.button(Rect::sized(x, y, wide, 34), label, act, false, mark);
            x += wide + 7;
        }
        y += 44;
    }
    for line in &lines {
        ui.text(&NORMAL, 13, left, y, line, tone(MUTED));
        y += 18;
    }
    y += if lines.is_empty() { 0 } else { 10 };
    if find.replace {
        ui.field(Rect::sized(left, y, wide, with_high), &find.with, Focus::With, focus == Focus::With, lit, "Ersetzen durch …");
        y += with_high + 10;
    }
    if chips {
        let mut x = left + 2;
        for (number, label) in numbers.iter().map(|one| (one.0, one.1)).chain([(0, "Nr")]) {
            let chip = crate::field::Chip { label: label.into(), number: (number > 0).then_some(number) };
            let place = Rect::sized(x, y, chip_width(&chip), 24);
            if place.right > right {
                break;
            }
            let act = Act::Number(number);
            ui.chip(&place, label, chip.number, if ui.hot == Some(act) { 66 } else { 40 });
            ui.hit(place, act);
            x = place.right + 9;
        }
        y += 36;
    }

    let cell = CONSOLE.advance('x', SIZE);
    let (red, green) = if is_dark() { (0xff8fa0, 0x74d3ae) } else { (0xb3263c, 0x147a57) };
    let back = |color: Color| mix(tone(SURFACE), color, 34);
    for at in find.top..find.top + find.shown {
        let row = Rect::sized(left, y, wide, ROW);
        y += ROW;
        let range = find.matches[at].whole();
        let on = !find.off.contains(&at);
        ui.hover(&row, 7, Act::Match(at));
        ui.hit(row, Act::Match(at));
        let mut x = left + 6;
        if find.replace {
            ui.check(x, row.top + 5, on);
            ui.hit(Rect::sized(left, row.top, 30, ROW), Act::Toggle(at));
            x += 28;
        }
        let number = format!("{}", doc.rope().line_at(range.start) + 1);
        x += 26;
        ui.line(&NORMAL, 11, x - NORMAL.width(&number, 11), &row, &number, tone(MUTED));
        x += 8;
        let letters = ((right - x) / cell).max(12) as usize;
        let ink = tone(if on { INK } else { FAINT });
        let (before, after) = around(&find.text, &range, if find.replace { 7 } else { 14 });
        let old = if range.is_empty() || find.text[range.clone()].trim_matches('\n').is_empty() { crate::search::empty_name(find).into() } else { String::from(&find.text[range.clone()]) };
        x = ui.line(&CONSOLE, SIZE, x, &row, &before, ink);
        let band = |x: i32, wide: i32| Rect::sized(x, row.top + 5, wide, ROW - 10);
        let mut rest = letters.saturating_sub(before.chars().count());
        if find.replace && on {
            let old = short(&old, rest / 2);
            let long = old.chars().count() as i32 * cell;
            ui.canvas.rounded(&band(x, long), 4, back(red));
            ui.line(&CONSOLE, SIZE, x, &row, &old, red);
            ui.canvas.fill(&Rect::sized(x, row.top + ROW / 2, long, 1), red);
            x += long + 3;
            let new = short(&find.expanded(at), rest.saturating_sub(old.chars().count() + 1));
            ui.canvas.rounded(&band(x, new.chars().count() as i32 * cell), 4, back(green));
            ui.line(&CONSOLE, SIZE, x, &row, &new, green);
        } else {
            let old = short(&old, rest);
            let long = old.chars().count();
            if on {
                ui.canvas.rounded(&band(x - 1, long as i32 * cell + 2), 4, if is_dark() { 0x5c4a1c } else { 0xfbe5a4 });
            }
            x = ui.line(&CONSOLE, SIZE, x, &row, &old, ink);
            rest = rest.saturating_sub(long);
            ui.line(&CONSOLE, SIZE, x, &row, &short(&after, rest), ink);
        }
    }
    y += 13;

    let foot = Rect::sized(left, y, wide, 34);
    let mut x = right;
    let any = !find.matches.is_empty();
    if find.replace {
        let count = find.matches.len() - find.off.len();
        for (label, act, filled) in [(format!("{count} ersetzen"), Act::Every, true), (String::from("Ersetzen"), Act::One, false)] {
            if filled && count == 0 {
                continue;
            }
            let wide = BOLD.width(&label, 13) + 30;
            ui.button(Rect::sized(x - wide, y, wide, 34), &label, act, filled, None);
            x -= wide + 7;
        }
    }
    for (strokes, act, on) in [(sign::DOWN, Act::Next(false), any), (sign::UP, Act::Next(true), any), (sign::SLIDERS, Act::Menu(Which::Options), true)] {
        ui.tool(strokes, Rect::sized(x - 34, y + 1, 32, 32), act, on);
        x -= 38;
    }
    let error = find.error.is_some();
    ui.within(&NORMAL, 13, left, &foot, x - left - 6, &find.summary(&selection), tone(if error { DANGER } else { MUTED }));
}
