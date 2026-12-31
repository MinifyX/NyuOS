// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Vorschau von Markdown, einmal gesetzt und dann nur noch gezeichnet. Farben stehen hier so, wie sie im Design heißen.
use alloc::{format, string::{String, ToString}, vec::Vec};
use grafik::{theme::*, Color, Font, Rect, BOLD, CONSOLE, NORMAL};
use schreibwerk::markdown::{parse, Block, Kind, Mark, Span};

/// Steht für die Farbe des Editors, die sich wählen lässt.
pub const LINK: Color = 0x01_0203;
const SIZE: i32 = 15;
const LINE: i32 = 24;

pub enum Op {
    Word { x: i32, y: i32, font: &'static Font, size: i32, text: String, slant: bool, strike: bool, link: Option<usize>, color: Color },
    Plate { area: Rect, radius: i32, color: Color },
    /// Kästchen mit oder ohne Haken und seine Zeile im Text
    Check { x: i32, y: i32, on: bool, line: usize },
    Picture { x: i32, y: i32, link: usize },
}
#[derive(Default)]
pub struct Page {
    pub links: Vec<String>,
    pub ops: Vec<Op>,
    pub height: i32,
    /// So weit hat man sie selbst weitergerollt.
    pub shift: i32,
    /// Zeile im Text und Höhe hier
    marks: Vec<(usize, i32)>,
    key: (u64, i32),
}
/// Ein Stück Text, das am Stück gleich aussieht. `last` heißt, danach darf umgebrochen werden.
struct Piece {
    text: String,
    font: &'static Font,
    size: i32,
    slant: bool,
    strike: bool,
    code: bool,
    picture: bool,
    link: Option<usize>,
    last: bool,
}
impl Piece {
    fn pad(&self) -> i32 {
        if self.code { 6 } else if self.picture { 12 } else { 0 }
    }
    fn width(&self) -> i32 {
        self.font.width(&self.text, self.size) + 2 * self.pad() + if self.picture { 24 } else { 0 }
    }
    /// Ohne das Leerzeichen dahinter, das am Rand überstehen darf
    fn tight(&self) -> i32 {
        self.width() - if self.text.ends_with(' ') { self.font.advance(' ', self.size) } else { 0 }
    }
}
impl Page {
    pub fn set(&mut self, version: u64, width: i32, text: impl FnOnce() -> String) {
        if self.key == (version, width) {
            return;
        }
        *self = Page { key: (version, width), shift: self.shift, ..Page::default() };
        let blocks = parse(&text());
        let mut y = 0;
        for (at, block) in blocks.iter().enumerate() {
            y += gap(at.checked_sub(1).map(|at| &blocks[at].kind), &block.kind);
            self.marks.push((block.line, y));
            y = self.block(block, y, width);
        }
        self.height = y;
    }
    fn block(&mut self, block: &Block, y: i32, width: i32) -> i32 {
        match &block.kind {
            Kind::Title(level, spans) => {
                let (size, line) = match level { 1 => (26, 36), 2 => (19, 28), 3 => (16, 25), _ => (15, 24) };
                self.flow(spans, (0, y), width, (size, line), true, INK)
            }
            Kind::Text(spans) => self.flow(spans, (0, y), width, (SIZE, LINE), false, INK),
            Kind::Item(deep, mark, spans) => {
                let left = i32::from(*deep) * 24;
                match mark {
                    Mark::Bullet => self.ops.push(Op::Plate { area: Rect::sized(left + 6, y + 9, 6, 6), radius: 3, color: MUTED }),
                    Mark::Number(number) => {
                        let text = format!("{number}.");
                        let x = left + 20 - NORMAL.width(&text, SIZE);
                        self.word(x.max(left), y + (LINE - NORMAL.line(SIZE)) / 2, text);
                    }
                    Mark::Check(on) => self.ops.push(Op::Check { x: left, y: y + 3, on: *on, line: block.line }),
                }
                self.flow(spans, (left + 28, y), (width - left - 28).max(60), (SIZE, LINE), false, INK)
            }
            Kind::Quote(spans) => {
                let at = self.plate(y, width);
                let end = self.flow(spans, (15, y + 9), width - 30, (SIZE, LINE), false, INK) + 9;
                self.stretch(at, end);
                end
            }
            Kind::Code(lines) => {
                let at = self.plate(y, width);
                let mut end = y + 12;
                let most = ((width - 30) / CONSOLE.advance('x', 14)).max(4) as usize;
                for line in lines {
                    let letters: Vec<char> = line.replace('\t', "    ").chars().collect();
                    for part in letters.chunks(most).chain(letters.is_empty().then_some(&[][..])) {
                        self.ops.push(Op::Word { x: 15, y: end + (22 - CONSOLE.line(14)) / 2, font: &CONSOLE, size: 14, text: part.iter().collect(), slant: false, strike: false, link: None, color: INK });
                        end += 22;
                    }
                }
                self.stretch(at, end + 12);
                end + 12
            }
            Kind::Table(rows) => self.table(rows, y, width),
            Kind::Line => {
                self.ops.push(Op::Plate { area: Rect::sized(0, y + 6, width, 1), radius: 0, color: BORDER });
                y + 13
            }
        }
    }
    fn word(&mut self, x: i32, y: i32, text: String) {
        self.ops.push(Op::Word { x, y, font: &NORMAL, size: SIZE, text, slant: false, strike: false, link: None, color: INK });
    }
    /// Eine Fläche, deren Ende erst später feststeht
    fn plate(&mut self, y: i32, width: i32) -> usize {
        self.ops.push(Op::Plate { area: Rect::sized(0, y, width, 0), radius: 10, color: ELEVATED });
        self.ops.len() - 1
    }
    fn stretch(&mut self, at: usize, end: i32) {
        if let Op::Plate { area, .. } = &mut self.ops[at] {
            area.bottom = end;
        }
    }
    fn table(&mut self, rows: &[Vec<Vec<Span>>], mut y: i32, width: i32) -> i32 {
        let count = rows.first().map_or(0, Vec::len);
        if count == 0 {
            return y;
        }
        // Jede Spalte so breit, wie sie es braucht. Reicht der Platz nicht, werden alle im selben Verhältnis schmaler.
        let natural = |spans: &Vec<Span>| spans.iter().map(|span| BOLD.width(&span.text, SIZE)).sum::<i32>() + 26;
        let mut wide: Vec<i32> = (0..count).map(|at| rows.iter().map(|row| natural(&row[at])).max().unwrap_or(26)).collect();
        let all: i32 = wide.iter().sum();
        if all > width {
            wide.iter_mut().for_each(|one| *one = (*one * width / all).max(40));
        }
        let all = wide.iter().sum::<i32>().min(width);
        for (at, row) in rows.iter().enumerate() {
            let (mut x, mut end) = (0, y);
            for (cell, wide) in row.iter().zip(&wide) {
                end = end.max(self.flow(cell, (x + 2, y + 5), wide - 14, (SIZE, LINE), at == 0, INK));
                x += wide;
            }
            y = end + 5;
            self.ops.push(Op::Plate { area: Rect::sized(0, y, all, 1), radius: 0, color: if at == 0 { CONTROL } else { HAIRLINE } });
            y += 1;
        }
        y
    }
    fn pieces(&mut self, spans: &[Span], size: i32, bold: bool) -> Vec<Piece> {
        let mut out = Vec::new();
        for span in spans {
            let link = span.link.as_ref().or(span.image.as_ref()).map(|link| {
                self.links.push(link.clone());
                self.links.len() - 1
            });
            let font = if span.code { &CONSOLE } else if bold || span.bold { &BOLD } else { &NORMAL };
            let size = if span.code { size - 1 } else { size };
            let piece = |text: &str, last: bool| Piece { text: text.into(), font, size, slant: span.italic, strike: span.strike, code: span.code, picture: span.image.is_some(), link, last };
            if span.code || span.image.is_some() {
                out.push(piece(if span.image.is_some() && span.text.is_empty() { "Bild" } else { &span.text }, false));
                continue;
            }
            for (at, line) in span.text.split('\n').enumerate() {
                if at > 0 {
                    out.push(piece("\n", true));
                }
                for word in line.trim_start_matches('\u{200b}').split_inclusive(' ') {
                    out.push(piece(word, word.ends_with(' ')));
                }
            }
        }
        out
    }
    /// Setzt Text in dieser Breite und liefert, wo er aufhört.
    fn flow(&mut self, spans: &[Span], (left, top): (i32, i32), width: i32, (size, line): (i32, i32), bold: bool, color: Color) -> i32 {
        let pieces = self.pieces(spans, size, bold);
        let (mut x, mut y) = (0, top);
        let mut at = 0;
        while at < pieces.len() {
            if pieces[at].text == "\n" {
                (x, y, at) = (0, y + line, at + 1);
                continue;
            }
            // Bis zum nächsten Leerzeichen gehört alles zusammen, auch wenn es verschieden aussieht.
            let end = pieces[at..].iter().position(|piece| piece.last).map_or(pieces.len(), |more| at + more + 1);
            let unit = &pieces[at..end];
            let wide = unit.iter().rev().skip(1).map(Piece::width).sum::<i32>() + unit.last().map_or(0, Piece::tight);
            if x > 0 && x + wide > width {
                (x, y) = (0, y + line);
            }
            for piece in unit {
                let mut rest = piece.text.as_str();
                // Ein Wort, das breiter ist als die ganze Zeile, wird irgendwo geteilt.
                while !rest.is_empty() {
                    let room = width - x - 2 * piece.pad() - if piece.picture { 24 } else { 0 };
                    let mut used = 0;
                    let cut = rest.char_indices().find(|(at, c)| {
                        used += piece.font.advance(*c, piece.size);
                        used > room && *c != ' ' && (*at > 0 || x > 0)
                    }).map_or(rest.len(), |(at, _)| at);
                    if cut > 0 {
                        x += self.put(piece, &rest[..cut], left + x, y, line, color);
                    }
                    rest = &rest[cut..];
                    if !rest.is_empty() {
                        (x, y) = (0, y + line);
                    }
                }
            }
            at = end;
        }
        y + line
    }
    fn put(&mut self, piece: &Piece, text: &str, x: i32, y: i32, line: i32, color: Color) -> i32 {
        let wide = piece.font.width(text, piece.size) + 2 * piece.pad();
        let middle = y + (line - piece.font.line(piece.size)) / 2;
        let mut left = x + piece.pad();
        if piece.code || piece.picture {
            let area = Rect::new(x, y + 1, x + wide + if piece.picture { 24 } else { 0 }, y + line - 1);
            self.ops.push(Op::Plate { area, radius: 6, color: ELEVATED });
        }
        if let Some(link) = piece.link.filter(|_| piece.picture) {
            self.ops.push(Op::Picture { x: x + 8, y: y + (line - 18) / 2, link });
            left += 20;
        }
        let color = if piece.link.is_some() { LINK } else { color };
        self.ops.push(Op::Word { x: left, y: middle, font: piece.font, size: piece.size, text: text.to_string(), slant: piece.slant, strike: piece.strike, link: piece.link, color });
        wide + if piece.picture { 24 } else { 0 }
    }
    /// Wie weit die Vorschau gerollt ist, damit oben dasselbe steht wie im Text. Ganz unten im Text ist auch sie ganz unten.
    pub fn top(&self, line: usize, last: usize, room: i32) -> i32 {
        let most = (self.height - room).max(0);
        let place = |line: usize| {
            let after = self.marks.partition_point(|mark| mark.0 <= line);
            let from = after.checked_sub(1).map_or((0, 0), |at| self.marks[at]);
            let to = self.marks.get(after).copied().unwrap_or((from.0 + 1, self.height));
            from.1 + ((to.1 - from.1) as i64 * (line - from.0).min(to.0 - from.0) as i64 / (to.0 - from.0).max(1) as i64) as i32
        };
        if last == 0 {
            return 0;
        }
        let rest = i64::from(most - place(last)) * line.min(last) as i64 / last as i64;
        (place(line) + rest as i32).clamp(0, most)
    }
}
/// Abstand vor einem Block. Zeilen einer Liste gehören zusammen.
fn gap(before: Option<&Kind>, here: &Kind) -> i32 {
    match (before, here) {
        (None, _) => 0,
        (Some(Kind::Item(..)), Kind::Item(..)) => 0,
        (_, Kind::Title(1 | 2, _)) => 20,
        (Some(Kind::Title(..)), _) => 8,
        _ => 12,
    }
}
