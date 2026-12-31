// SPDX-License-Identifier: GPL-2.0-or-later
//! Setzt Text, Tabellen und Bilder auf Seiten. Gerechnet wird in Punkten bei 96 DPI, kleiner oder größer macht es erst das Zeichnen.
use crate::doc::*;
use alloc::{string::{String, ToString}, vec, vec::Vec};
use grafik::{Color, Font, Rect, BOLD, NORMAL};

const INK: Color = 0x1c1c1e;
/// Abstand zwischen Rand und Text in einer Zelle
const PAD: i32 = 7;
const TAB: i32 = 48;
const RULE: Color = 0xb4b4ba;
/// Mehr Seiten zeigt die Vorschau nicht.
const MOST: usize = 400;

#[derive(Clone)]
pub enum Op {
    Fill { area: Rect, color: Color },
    Word { x: i32, y: i32, font: &'static Font, size: i32, slant: bool, text: String, color: Color },
    Picture { area: Rect, at: u32 },
}
impl Op {
    fn moved(self, x: i32, y: i32) -> Op {
        match self {
            Op::Fill { area, color } => Op::Fill { area: area.moved(x, y), color },
            Op::Picture { area, at } => Op::Picture { area: area.moved(x, y), at },
            Op::Word { x: left, y: top, font, size, slant, text, color } => Op::Word { x: left + x, y: top + y, font, size, slant, text, color },
        }
    }
}
/// Was zusammen auf eine Seite muss: eine Zeile, eine Reihe einer Tabelle, ein Bild
#[derive(Default)]
struct Unit {
    height: i32,
    ops: Vec<Op>,
    /// Davor kommt eine neue Seite.
    apart: bool,
    /// Hat seine feste Stelle und schiebt nichts weiter.
    fixed: bool,
}
pub struct Set {
    pub size: (i32, i32),
    pub pages: Vec<Vec<Op>>,
    /// Nach so vielen Seiten hört die Vorschau auf.
    pub cut: bool,
}
fn dots(length: i32) -> i32 {
    length / 15
}
/// Schrift ohne eigene Farbe ist auf dunklem Grund weiß.
fn on(fill: Color) -> Color {
    let part = |by: u32| fill >> by & 255;
    if fill != NONE && 299 * part(16) + 587 * part(8) + 114 * part(0) < 110_000 { 0xffffff } else { INK }
}
struct Setter<'a> {
    pictures: &'a [Picture],
}
struct Piece {
    text: String,
    font: &'static Font,
    size: i32,
    raise: i32,
    width: i32,
    /// Danach darf eine neue Zeile kommen.
    last: bool,
    span: usize,
}
pub fn set(doc: &Pages) -> Set {
    let size = (dots(doc.size.0), dots(doc.size.1));
    let edges = if doc.slides { (0, 0, 0, 0) } else { (dots(doc.edges.0), dots(doc.edges.1), dots(doc.edges.2), dots(doc.edges.3)) };
    let (width, room) = ((size.0 - edges.0 - edges.2).max(40), (size.1 - edges.1 - edges.3).max(40));
    let setter = Setter { pictures: &doc.pictures };
    let mut units = Vec::new();
    setter.stack(&doc.blocks, width, NONE, &mut units, 0);
    let mut out = Set { size, pages: vec![Vec::new()], cut: false };
    let mut y = 0;
    let fresh = |out: &mut Set| {
        out.cut = out.pages.len() == MOST;
        if !out.cut {
            out.pages.push(Vec::new());
        }
        !out.cut
    };
    for mut unit in units {
        if unit.apart || !unit.fixed && y > 0 && y + unit.height > room && unit.height <= room {
            if !fresh(&mut out) {
                return out;
            }
            y = 0;
        }
        // Was auf keine Seite passt, wird zerschnitten. Zeilen bleiben dabei ganz.
        while !unit.fixed && y + unit.height > room {
            let cut = room - y;
            let (mut here, mut rest) = (Vec::new(), Vec::new());
            for op in unit.ops {
                match op {
                    Op::Fill { area, color } => {
                        let (first, second) = (Rect { bottom: area.bottom.min(cut), ..area }, Rect { top: area.top.max(cut), ..area });
                        here.extend((first.height() > 0).then_some(Op::Fill { area: first, color }));
                        rest.extend((second.height() > 0).then_some(Op::Fill { area: second, color }));
                    }
                    Op::Word { y, font, size, .. } if y + font.line(size) <= cut => here.push(op),
                    Op::Picture { area, .. } if area.top < cut => here.push(op),
                    _ => rest.push(op),
                }
            }
            if let Some(page) = out.pages.last_mut() {
                page.extend(here.into_iter().map(|op| op.moved(edges.0, edges.1 + y)));
            }
            if !fresh(&mut out) {
                return out;
            }
            // Eine Zeile an der Schnittstelle beginnt auf der nächsten Seite ganz oben.
            let up = rest.iter().filter_map(|op| if let Op::Word { y, .. } = op { Some(*y) } else { None }).min().map_or(cut, |first| first.min(cut));
            unit.ops = rest.into_iter().map(|op| op.moved(0, -up)).collect();
            unit.height = (unit.height - cut).min(unit.height - 1) + (cut - up).min(cut - 1);
            y = 0;
        }
        if let Some(page) = out.pages.last_mut() {
            page.extend(unit.ops.into_iter().map(|op| op.moved(edges.0, edges.1 + if unit.fixed { 0 } else { y })));
        }
        if !unit.fixed {
            y += unit.height;
        }
    }
    out
}
impl Setter<'_> {
    fn stack(&self, blocks: &[Block], width: i32, back: Color, out: &mut Vec<Unit>, deep: u32) {
        let mut gap = 0;
        for (at, block) in blocks.iter().enumerate() {
            match block {
                Block::Text(paragraph) => {
                    // Zwischen zwei Absätzen gilt der größere Abstand.
                    let before = if at == 0 { 0 } else { (dots(paragraph.before) - gap).max(0) };
                    self.paragraph(paragraph, width, back, before, out);
                    gap = dots(paragraph.after);
                }
                Block::Table(table) if deep < 8 => {
                    self.table(table, width, back, out, deep);
                    gap = 0;
                }
                Block::Table(_) => {}
                Block::Picture(picture) => {
                    let (wide, high) = (dots(picture.width).max(1), dots(picture.height).max(1));
                    let wide_now = wide.min(width);
                    let high = (i64::from(high) * i64::from(wide_now) / i64::from(wide)).clamp(1, 4000) as i32;
                    let left = match picture.align { Align::Left => 0, Align::Middle => (width - wide_now) / 2, Align::Right => width - wide_now };
                    let ops = if (picture.at as usize) < self.pictures.len() { vec![Op::Picture { area: Rect::sized(left, 0, wide_now, high), at: picture.at }] } else { Vec::new() };
                    out.push(Unit { height: high + 6, ops, ..Unit::default() });
                    gap = 0;
                }
                Block::Frame(frame) => {
                    let area = Rect::new(dots(frame.area.left), dots(frame.area.top), dots(frame.area.right), dots(frame.area.bottom));
                    let mut units = Vec::new();
                    self.stack(&frame.blocks, area.width().max(20), if frame.fill == NONE { back } else { frame.fill }, &mut units, deep + 1);
                    let rest = area.height() - units.iter().map(|unit| unit.height).sum::<i32>();
                    let mut ops = Vec::new();
                    if frame.fill != NONE {
                        ops.push(Op::Fill { area, color: frame.fill });
                    }
                    let mut y = area.top + match frame.down { 0 => 0, 1 => rest / 2, _ => rest };
                    for unit in units {
                        ops.extend(unit.ops.into_iter().map(|op| op.moved(area.left, y)));
                        y += unit.height;
                    }
                    out.push(Unit { ops, fixed: true, ..Unit::default() });
                }
                Block::Break => out.push(Unit { apart: true, ..Unit::default() }),
            }
        }
    }
    fn table(&self, table: &Table, width: i32, back: Color, out: &mut Vec<Unit>, deep: u32) {
        let count = table.rows.iter().map(|row| row.iter().map(|field| field.span as usize).sum::<usize>()).max().unwrap_or(0).clamp(1, 256);
        let mut columns: Vec<i32> = table.columns.iter().map(|&column| dots(column)).collect();
        let usual = width / count as i32;
        columns.resize(count.max(columns.len()), usual.max(4));
        let all: i32 = columns.iter().sum();
        if all > width {
            columns.iter_mut().for_each(|column| *column = (i64::from(*column) * i64::from(width) / i64::from(all)).max(2) as i32);
        }
        for (number, row) in table.rows.iter().enumerate() {
            let (mut x, mut at) = (0, 0);
            let mut cells = Vec::new();
            let mut height = 18;
            for field in row {
                let to = (at + field.span.max(1) as usize).min(columns.len());
                let wide = columns.get(at..to).map_or(0, |own| own.iter().sum());
                at = to;
                let mut units = Vec::new();
                let fill = if field.fill == NONE { back } else { field.fill };
                self.stack(&field.blocks, (wide - 2 * PAD).max(10), fill, &mut units, deep + 1);
                height = height.max(units.iter().map(|unit| unit.height).sum::<i32>() + 4);
                cells.push((x, wide, field.fill, units));
                x += wide;
            }
            let mut ops = Vec::new();
            for (x, wide, fill, units) in cells {
                if fill != NONE {
                    ops.push(Op::Fill { area: Rect::sized(x, 0, wide, height), color: fill });
                }
                for line in [Rect::sized(x, 0, 1, height), Rect::sized(x + wide, 0, 1, height), Rect::sized(x, height, wide + 1, 1)] {
                    ops.push(Op::Fill { area: line, color: RULE });
                }
                if number == 0 {
                    ops.push(Op::Fill { area: Rect::sized(x, 0, wide, 1), color: RULE });
                }
                let mut y = 2;
                for unit in units {
                    ops.extend(unit.ops.into_iter().map(|op| op.moved(x + PAD, y)));
                    y += unit.height;
                }
            }
            out.push(Unit { height, ops, ..Unit::default() });
        }
        out.push(Unit { height: 8, ..Unit::default() });
    }
    fn paragraph(&self, paragraph: &Paragraph, width: i32, back: Color, before: i32, out: &mut Vec<Unit>) {
        let back = if paragraph.fill == NONE { back } else { paragraph.fill };
        let left = dots(paragraph.left).clamp(-40, width - 20);
        let room = (width - left - dots(paragraph.right).max(0)).max(20);
        let first = dots(paragraph.first).max(-left.max(0));
        let pieces = pieces(&paragraph.spans);
        let usual = paragraph.spans.first().map_or(220, |span| span.size).max(15);
        let (mut at, mut start) = (0, true);
        let begin = out.len();
        loop {
            let mut x = if start { first } else { 0 };
            let mut line: Vec<(i32, &Piece, Option<String>)> = Vec::new();
            let mark = start && !paragraph.mark.is_empty();
            if mark {
                // Der Text danach fängt am Einzug an, außer das Zeichen ist breiter.
                x = (x + NORMAL.width(&paragraph.mark, dots(usual)) + 4).max(0);
            }
            while let Some(piece) = pieces.get(at) {
                if piece.text == "\n" {
                    break;
                }
                if piece.text == "\t" {
                    x = (x.div_euclid(TAB) + 1) * TAB;
                    at += 1;
                    continue;
                }
                let end = pieces[at..].iter().position(|piece| piece.last).map_or(pieces.len(), |more| at + more + 1);
                let tight = |piece: &Piece| piece.width - if piece.text.ends_with(' ') { piece.font.advance(' ', piece.size) } else { 0 };
                let word = &pieces[at..end];
                let wide = word.iter().rev().skip(1).map(|piece| piece.width).sum::<i32>() + word.last().map_or(0, tight);
                if !line.is_empty() && x + wide > room {
                    break;
                }
                for piece in word {
                    line.push((x, piece, None));
                    x += piece.width;
                }
                at = end;
                // Ein Wort, das breiter ist als die Zeile, läuft auf der Seite weiter in die nächste.
                if x > room && wide > room {
                    self.break_word(&mut line, room, out, &|line, out| self.line(paragraph, line, (left, room), back, usual, 0, None, out));
                    x = line.last().map_or(0, |one| one.0 + one.1.font.width(one.2.as_deref().unwrap_or(&one.1.text), one.1.size));
                }
            }
            let above = if start { before } else { 0 };
            self.line(paragraph, &line, (left, room), back, usual, above, mark.then_some(first), out);
            start = false;
            if pieces.get(at).is_some_and(|piece| piece.text == "\n") {
                at += 1;
                if at < pieces.len() {
                    continue;
                }
            }
            if at >= pieces.len() {
                break;
            }
        }
        if paragraph.fill != NONE {
            for (number, unit) in out[begin..].iter_mut().enumerate() {
                let top = if number == 0 { before } else { 0 };
                unit.ops.insert(0, Op::Fill { area: Rect::new(left, top, left + room, unit.height), color: paragraph.fill });
            }
        }
        if let Some(last) = out.last_mut() {
            last.height += dots(paragraph.after);
        }
    }
    #[allow(clippy::type_complexity)]
    fn break_word<'a>(&self, line: &mut Vec<(i32, &'a Piece, Option<String>)>, room: i32, out: &mut Vec<Unit>, put: &dyn Fn(&[(i32, &'a Piece, Option<String>)], &mut Vec<Unit>)) {
        let (mut full, mut x) = (Vec::new(), 0);
        for (_, piece, _) in core::mem::take(line) {
            let mut text = String::new();
            let mut from = x;
            for c in piece.text.chars() {
                let wide = piece.font.advance(c, piece.size);
                if x + wide > room && c != ' ' && (x > from || !full.is_empty()) {
                    full.push((from, piece, Some(core::mem::take(&mut text))));
                    put(&full, out);
                    full.clear();
                    (x, from) = (0, 0);
                }
                text.push(c);
                x += wide;
            }
            full.push((from, piece, Some(text)));
        }
        *line = full;
    }
    #[allow(clippy::too_many_arguments)]
    fn line(&self, paragraph: &Paragraph, line: &[(i32, &Piece, Option<String>)], (left, room): (i32, i32), back: Color, usual: i32, above: i32, mark: Option<i32>, out: &mut Vec<Unit>) {
        let sizes = || line.iter().map(|one| (one.1.font, if one.1.raise == 0 { one.1.size } else { one.1.size * 3 / 2 })).chain(line.is_empty().then_some((&NORMAL, dots(usual).max(1))));
        let (up, down) = (sizes().map(|one| one.0.ascent(one.1)).max().unwrap_or(0), sizes().map(|one| one.0.descent(one.1)).max().unwrap_or(0));
        let height = ((up + down) * paragraph.line / 100).max(1);
        let base = above + (height - up - down) / 2 + up;
        let end = line.last().map_or(0, |one| {
            let text = one.2.as_deref().unwrap_or(&one.1.text).trim_end_matches(' ');
            one.0 + one.1.font.width(text, one.1.size)
        });
        let shift = left + match paragraph.align { Align::Left => 0, Align::Middle => (room - end) / 2, Align::Right => room - end };
        let mut ops = Vec::new();
        if let Some(first) = mark {
            let color = paragraph.spans.first().map_or(NONE, |span| span.color);
            let size = dots(usual).max(1);
            ops.push(Op::Word { x: shift + first, y: base - NORMAL.ascent(size), font: &NORMAL, size, slant: false, text: paragraph.mark.clone(), color: if color == NONE { on(back) } else { color } });
        }
        for (x, piece, text) in line {
            let span = &paragraph.spans[piece.span];
            let text = text.as_deref().unwrap_or(&piece.text);
            let (x, wide) = (x + shift, piece.font.width(text, piece.size));
            let color = if span.color == NONE { on(if span.fill == NONE { back } else { span.fill }) } else { span.color };
            let base = base - piece.raise * piece.size / if piece.raise > 0 { 2 } else { 4 };
            if span.fill != NONE {
                ops.push(Op::Fill { area: Rect::new(x, base - piece.font.ascent(piece.size), x + wide, base + piece.font.descent(piece.size)), color: span.fill });
            }
            let thick = (piece.size / 14).max(1);
            if span.under {
                ops.push(Op::Fill { area: Rect::sized(x, base + 2, wide, thick), color });
            }
            if span.strike {
                ops.push(Op::Fill { area: Rect::sized(x, base - piece.size * 3 / 10, wide, thick), color });
            }
            if !text.trim().is_empty() {
                ops.push(Op::Word { x, y: base - piece.font.ascent(piece.size), font: piece.font, size: piece.size, slant: span.italic, text: text.to_string(), color });
            }
        }
        out.push(Unit { height: above + height, ops, ..Unit::default() });
    }
}
fn pieces(spans: &[Span]) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::new();
    for (at, span) in spans.iter().enumerate() {
        let font: &'static Font = if span.bold { &BOLD } else { &NORMAL };
        let size = (span.size + 7) / 15 * if span.raised == 0 { 3 } else { 2 } / 3;
        let size = size.clamp(1, 400);
        let mut put = |text: &str, last: bool| out.push(Piece { text: text.into(), font, size, raise: span.raised, width: font.width(text, size), last, span: at });
        let mut from = 0;
        for (here, c) in span.text.char_indices() {
            let end = here + c.len_utf8();
            match c {
                '\n' | '\t' => {
                    if from < here {
                        put(&span.text[from..here], true);
                    }
                    put(if c == '\n' { "\n" } else { "\t" }, true);
                    from = end;
                }
                // Auch zwischen chinesischen und japanischen Zeichen darf eine Zeile enden.
                ' ' | '-' | '\u{3000}'..='\u{30ff}' | '\u{4e00}'..='\u{9fff}' => {
                    put(&span.text[from..end], true);
                    from = end;
                }
                _ => {}
            }
        }
        if from < span.text.len() {
            put(&span.text[from..], false);
        }
    }
    out
}
