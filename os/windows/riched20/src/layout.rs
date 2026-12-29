// SPDX-License-Identifier: GPL-2.0-or-later
//! Umbruch, Lage der Zeichen und Zeichnen. Schickt keine Nachrichten, die Daten dürfen dabei gesperrt sein.
use crate::{control::Control, format::*, ole, picture::Picture, text::*};
use alloc::{format, string::String, vec, vec::Vec};
use core::ops::Range;
use grafik::{theme, Rect};
use gui::*;
use gui::own_color as color;

/// Eine Zeile, Zeichen ab dem Anfang ihres Absatzes gezählt
pub struct Line {
    pub start: usize,
    pub end: usize,
    pub x: i32,
    /// Oberkante im Absatz
    pub top: i32,
    pub height: i32,
    pub ascent: i32,
}
/// Ein umbrochener Absatz
pub struct Broken {
    pub lines: Vec<Line>,
    /// Breite je Zeichen
    pub steps: Vec<i32>,
    pub height: i32,
    pub width: i32,
    /// Für diese Breite umbrochen
    room: i32,
}
/// Eine Zelle: ihre Absätze und ihre Ränder, ab dem linken Rand des Texts
#[derive(Clone)]
pub struct Slot {
    pub paras: Range<usize>,
    pub left: i32,
    pub right: i32,
}
/// Eine angeordnete Zeile einer Tabelle, mit dem Absatz, der sie beendet
#[derive(Clone)]
pub struct Grid {
    start: usize,
    level: u8,
    end: usize,
    top: i32,
    height: i32,
    cells: Vec<Slot>,
}
/// Lage von allem, ab der linken oberen Ecke des Texts
#[derive(Default)]
pub struct Frame {
    /// Oberkante und linker Rand jedes Absatzes
    pub tops: Vec<i32>,
    pub lefts: Vec<i32>,
    /// Zeilen von Tabellen, geordnet nach erstem Absatz und Stufe
    pub grids: Vec<Grid>,
    /// Absätze und Zeilen, die in keiner Tabelle stehen, mit ihrem ersten Absatz
    pub flow: Vec<usize>,
    pub height: i32,
    pub wide: i32,
}
/// Was gezeichnet wird
pub struct View {
    pub dc: u64,
    pub origin: (i32, i32),
    pub area: Rect,
    pub selection: Range<usize>,
    pub enabled: bool,
    /// Nur Zeilen, deren Oberkante darin liegt
    pub tops: Range<i32>,
    /// Ab hier fehlt der Text.
    pub end: usize,
}
/// Platz für einen umbrochenen Text
struct Room {
    first: i32,
    rest: i32,
    /// Hier bricht er um.
    limit: i32,
    /// So breit ist er zum Ausrichten.
    width: i32,
    align: u16,
    top: i32,
}
#[derive(Clone, Copy)]
pub struct Face {
    pub font: u64,
    ascent: i32,
    height: i32,
    /// So weit rückt die Schrift nach oben.
    raise: i32,
}
/// So viele Schriften bleiben höchstens angelegt.
const MOST_FACES: usize = 200;
/// Luft über und unter dem Text einer Zelle, in Twips
const CELL_PADDING: i32 = 45;

fn roman(mut number: u32) -> String {
    let mut text = String::new();
    if number > 3999 {
        return format!("{number}");
    }
    for (value, part) in [(1000, "m"), (900, "cm"), (500, "d"), (400, "cd"), (100, "c"), (90, "xc"), (50, "l"), (40, "xl"), (10, "x"),
        (9, "ix"), (5, "v"), (4, "iv"), (1, "i")] {
        while number >= value {
            number -= value;
            text += part;
        }
    }
    text
}
fn letters(mut number: u32) -> String {
    let mut text = Vec::new();
    while number > 0 {
        number -= 1;
        text.push(b'a' + (number % 26) as u8);
        number /= 26;
    }
    text.into_iter().rev().map(char::from).collect()
}

/// Ziehpunkte an einem Bild, je Richtung 0 = Anfang, 1 = Mitte, 2 = Ende
pub const GRIPS: [(i32, i32); 8] = [(0, 0), (1, 0), (2, 0), (0, 1), (2, 1), (0, 2), (1, 2), (2, 2)];
impl Control {
    pub fn pixels(&self, twips: i32) -> i32 {
        let (over, under) = self.zoom;
        (i64::from(twips) * i64::from(over) / (15 * i64::from(under))) as i32
    }
    /// Größe eines Bilds in Punkten. Bei Objekten rundet Windows, sie nennen ihre Größe in Hundertstelmillimetern.
    pub fn picture_sides(&self, picture: &Picture) -> (i32, i32) {
        let side = |twips: i32| match picture.object {
            Some(_) => {
                let (over, under) = (i64::from(self.zoom.0), 15 * i64::from(self.zoom.1));
                ((i64::from(twips) * over * 2 + under) / (2 * under)) as i32
            }
            None => self.pixels(twips),
        };
        (side(picture.size.0).max(1), side(picture.size.1).max(1))
    }
    unsafe fn make_face(&mut self, look: &Look) -> Face {
        let small = look.effects & (SUPERSCRIPT | SUBSCRIPT) != 0;
        let full = self.pixels(look.height).max(1);
        let size = if small { (full * 2 / 3).max(1) } else { full };
        // LOGFONTW
        let mut data = [0u8; 92];
        data[..4].copy_from_slice(&(-size).to_le_bytes());
        data[16..20].copy_from_slice(&i32::from(look.weight).to_le_bytes());
        data[20] = (look.effects & ITALIC != 0).into();
        data[21] = (look.effects & (UNDERLINE | LINK) != 0).into();
        data[22] = (look.effects & STRIKE != 0).into();
        (data[23], data[27]) = (look.charset, look.pitch);
        data[28..].chunks_mut(2).zip(look.name).for_each(|(to, unit)| to.copy_from_slice(&unit.to_le_bytes()));
        let font = CreateFontIndirectW(data.as_ptr());
        SelectObject(self.dc, font);
        let mut metrics = [0i32; 16];
        GetTextMetricsW(self.dc, metrics.as_mut_ptr().cast());
        let raise = self.pixels(look.offset) + match look.effects & (SUPERSCRIPT | SUBSCRIPT) {
            0 => 0,
            SUBSCRIPT => -full / 6,
            _ => full / 3,
        };
        Face { font, ascent: metrics[1], height: metrics[0], raise }
    }
    pub unsafe fn face(&mut self, mark: u32) -> Face {
        if let Some(&face) = self.faces.get(&mark) {
            return face;
        }
        if self.faces.len() >= MOST_FACES {
            self.drop_faces();
        }
        let look = self.document.look(mark).clone();
        let face = self.make_face(&look);
        self.faces.insert(mark, face);
        face
    }
    pub unsafe fn drop_faces(&mut self) {
        SelectObject(self.dc, GetStockObject(17));
        for face in core::mem::take(&mut self.faces).into_values() {
            DeleteObject(face.font);
        }
    }
    /// Alles neu umbrechen
    pub fn rebreak(&mut self) {
        self.document.broken.iter_mut().for_each(|broken| *broken = None);
    }
    /// Platz für Text
    pub fn area(&self) -> Rect {
        let area = self.rect.unwrap_or(Rect::new(4, if self.multi { 3 } else { 0 }, self.size.right - 4, self.size.bottom - if self.multi { 3 } else { 0 }));
        Rect { left: area.left + self.margins.0, right: area.right - self.margins.1, ..area }
    }
    /// Einrückung der ersten und der weiteren Zeilen. Eine Aufzählung steht im Einzug der ersten.
    fn indents(&self, para: &Para) -> (i32, i32) {
        let (first, rest) = (self.pixels(para.start), self.pixels((para.start + para.offset).max(0)));
        let room = if para.number == 0 { 0 } else { self.pixels(if para.tab != 0 { para.tab.into() } else { para.offset.max(0) }).max(self.pixels(240)) };
        (first + room, if para.number != 0 { rest.max(first + room) } else { rest })
    }
    /// `inner`: Platz für den Absatz, in Punkten
    unsafe fn break_para(&mut self, number: usize, inner: i32) -> Broken {
        let (range, para) = (self.document.para_range(number), self.document.paras()[number].clone());
        // Breiten, noch ohne Tabulatoren
        let mut steps = vec![0; range.len()];
        let mut faces = Vec::new(); // Ende und Schrift jedes Stücks
        let mut at = range.start;
        while at < range.end {
            let mark = self.document.marks()[at];
            let end = self.document.marks()[at..range.end].iter().position(|&other| other != mark).map_or(range.end, |n| at + n);
            let face = self.face(mark);
            faces.push((end - range.start, face));
            if let Some(picture) = self.document.picture(mark) {
                // Ein Bild steht auf der Grundlinie wie ein Buchstabe.
                let (wide, high) = self.picture_sides(picture);
                steps[at - range.start..end - range.start].fill(wide);
                faces.pop();
                faces.push((end - range.start, Face { ascent: high, height: high, ..face }));
            } else if self.document.look(mark).effects & HIDDEN == 0 {
                SelectObject(self.dc, face.font);
                let part = &mut steps[at - range.start..end - range.start];
                let text = &self.document.text()[at..end];
                if self.password != 0 {
                    part.fill(measure_with(self.dc, &[self.password]));
                } else {
                    GetTextExtentExPointW(self.dc, text.as_ptr(), text.len() as i32, i32::MAX, core::ptr::null_mut(), part.as_mut_ptr(), &mut [0; 2]);
                    for i in (1..part.len()).rev() {
                        part[i] -= part[i - 1];
                    }
                    part.iter_mut().zip(text).filter(|(_, &unit)| matches!(unit, BREAK | CELL)).for_each(|(step, _)| *step = 0);
                }
            }
            at = end;
        }
        let empty = self.document.mark_at(range.end);
        let empty = self.face(if range.is_empty() && range.end < self.document.len() { self.document.marks()[range.end] } else { empty });
        let text = self.document.text()[range.clone()].to_vec();
        if para.opens || para.table.is_some() {
            // Anfang und Ende einer Zeile sind nicht zu sehen.
            return Broken { lines: vec![Line { start: 0, end: range.len(), x: 0, top: 0, height: 0, ascent: 0 }], steps, height: 0, width: 0, room: inner };
        }
        let (first, rest) = self.indents(&para);
        let width = inner - self.pixels(para.right);
        let limit = if self.wrap || para.depth > 0 { width.max(1) } else { i32::MAX };
        let mut lines = Vec::new();
        let room = Room { first, rest, limit, width, align: para.align, top: self.pixels(para.before) };
        let (top, widest) = self.break_text(&text, 0..text.len(), &mut steps, &faces, &empty, &para, &room, &mut lines);
        Broken { lines, steps, height: top.saturating_add(self.pixels(para.after)), width: widest, room: inner }
    }
    /// Ränder der Zellen in Punkten. Was mit der Zelle links verbunden ist, hat keine Breite, die bekommt der Nachbar.
    fn columns(&self, row: &Row, count: usize, inner: i32) -> Vec<(i32, i32)> {
        let mut rights: Vec<i32> = row.cells.iter().map(|cell| cell.right).take(count).collect();
        while rights.len() < count {
            rights.push(rights.last().unwrap_or(&row.left) + 1440);
        }
        let end = rights.last().copied().unwrap_or(row.left);
        let free = inner - self.pixels(end - row.left);
        // Word lässt Tabellen etwas links vom Text beginnen, hier wäre das abgeschnitten.
        let shift = match row.align { 2 => free.max(0) - self.pixels(row.left), 3 => free.max(0) / 2 - self.pixels(row.left), _ => self.pixels((-row.left).max(0)) };
        let mut left = self.pixels(row.left) + shift;
        let mut columns: Vec<(i32, i32)> = Vec::new();
        for (i, right) in rights.into_iter().enumerate() {
            let right = (self.pixels(right) + shift).max(left);
            if row.cells.get(i).is_some_and(|cell| cell.merged) && i > 0 {
                let owner = (0..i).rev().find(|&other| other == 0 || !row.cells.get(other).is_some_and(|cell| cell.merged)).unwrap_or(0);
                columns[owner].1 = right;
                columns.push((right, right));
            } else {
                columns.push((left, right));
            }
            left = right;
        }
        columns
    }
    /// Ordnet Absätze einer Stufe untereinander an. Liefert die Unterkante und den rechten Rand.
    unsafe fn arrange_flow(&mut self, paras: Range<usize>, level: u8, (left, mut top): (i32, i32), inner: i32) -> (i32, i32) {
        let (mut para, mut right) = (paras.start, 0);
        while para < paras.end {
            if level == 0 {
                self.frame.flow.push(para);
            }
            let row = if self.document.paras()[para].depth > level { row_end(self.document.paras(), para, level + 1) } else { None };
            if let Some(end) = row {
                let (height, edge) = self.arrange_row(para..end, level + 1, (left, top), inner);
                (para, top, right) = (end + 1, top.saturating_add(height), right.max(edge));
                continue;
            }
            if self.document.broken[para].as_ref().is_none_or(|broken| broken.room != inner) {
                self.document.broken[para] = Some(self.break_para(para, inner));
            }
            (self.frame.tops[para], self.frame.lefts[para]) = (top, left);
            let broken = self.broken(para);
            (top, right) = (top.saturating_add(broken.height), right.max(left.saturating_add(broken.width)));
            para += 1;
        }
        (top, right)
    }
    /// Jede Zelle bricht für sich um, die höchste bestimmt die Höhe.
    unsafe fn arrange_row(&mut self, paras: Range<usize>, level: u8, (left, top): (i32, i32), inner: i32) -> (i32, i32) {
        let row = self.document.paras()[paras.end].table.clone().unwrap_or_default();
        let (mut cells, mut start) = (Vec::new(), self.document.first_cell(paras.end, level));
        for para in paras.clone() {
            if self.document.paras()[para].depth == level && self.document.closes(para) {
                cells.push(start..para + 1);
                start = para + 1;
            }
        }
        let place = self.frame.grids.len();
        self.frame.grids.push(Grid { start: paras.start, level, end: paras.end, top, height: 0, cells: Vec::new() });
        let (padding, gap) = (self.pixels(CELL_PADDING), self.pixels(row.gap));
        let columns = self.columns(&row, cells.len(), inner);
        let mut edge = columns.last().map_or(left, |last| left.saturating_add(last.1));
        let (mut slots, mut laid) = (Vec::new(), Vec::new());
        for (paras, &(from, to)) in cells.into_iter().zip(&columns) {
            let first = self.frame.grids.len();
            let (from, to) = (left.saturating_add(from), left.saturating_add(to));
            let (bottom, right) = self.arrange_flow(paras.clone(), level, (from.saturating_add(gap), top.saturating_add(padding)), (to - from - 2 * gap).max(1));
            edge = edge.max(right);
            laid.push((bottom.saturating_add(padding).saturating_sub(top), first..self.frame.grids.len()));
            slots.push(Slot { paras, left: from, right: to });
        }
        let natural = laid.iter().map(|(height, _)| *height).max().unwrap_or(0);
        let height = if row.height < 0 { self.pixels(-row.height).max(1) } else { natural.max(self.pixels(row.height)) };
        for ((slot, (own, grids)), cell) in slots.iter().zip(laid).zip(&row.cells).filter(|(_, cell)| cell.vertical > 0) {
            let down = (height - own).max(0) * i32::from(cell.vertical) / 2;
            self.frame.tops[slot.paras.clone()].iter_mut().for_each(|top| *top = top.saturating_add(down));
            self.frame.grids[grids].iter_mut().for_each(|grid| grid.top = grid.top.saturating_add(down));
        }
        if self.document.broken[paras.end].is_none() {
            self.document.broken[paras.end] = Some(self.break_para(paras.end, 0));
        }
        // Die Schreibmarke hinter der letzten Zelle steht am rechten Rand.
        (self.frame.tops[paras.end], self.frame.lefts[paras.end]) = (top, edge);
        if self.document.paras()[paras.start].opens {
            if self.document.broken[paras.start].is_none() {
                self.document.broken[paras.start] = Some(self.break_para(paras.start, 0));
            }
            (self.frame.tops[paras.start], self.frame.lefts[paras.start]) = (top, left);
        }
        let grid = &mut self.frame.grids[place];
        (grid.height, grid.cells) = (height, slots);
        (height, edge)
    }
    fn grid(&self, start: usize, level: u8) -> Option<&Grid> {
        self.frame.grids.binary_search_by_key(&(start, level), |grid| (grid.start, grid.level)).ok().map(|at| &self.frame.grids[at])
    }
    /// Bricht einen Teil des Absatzes um. Liefert die Unterkante und die größte Breite.
    #[allow(clippy::too_many_arguments)]
    fn break_text(&self, text: &[u16], span: Range<usize>, steps: &mut [i32], faces: &[(usize, Face)], empty: &Face, para: &Para, room: &Room,
        lines: &mut Vec<Line>) -> (i32, i32) {
        let tab = self.pixels(self.tab).max(1);
        let tabs: Vec<(i32, i32)> = para.tabs.iter().map(|&tab| (self.pixels(tab & 0xff_ffff), tab >> 24 & 15)).collect();
        let (mut start, mut top, mut widest) = (span.start, room.top, 0);
        let mut face_at = 0;
        loop {
            let indent = if start == span.start { room.first } else { room.rest };
            let (mut x, mut end, mut fits, mut seen) = (indent, start, None, indent);
            let mut last = false;
            loop {
                if end == span.end {
                    last = true;
                    break;
                }
                let unit = text[end];
                if unit == BREAK {
                    end += 1;
                    break;
                }
                if unit == 9 && self.password == 0 {
                    // Der nächste gesetzte Halt, danach die üblichen
                    let (stop, align) = tabs.iter().copied().filter(|&(stop, _)| stop > x).min().unwrap_or(((x / tab + 1) * tab, 0));
                    // Rechts, mittig und am Komma zählt, wie breit das ist, was danach kommt.
                    let after = end + 1..span.end;
                    let decimal = |unit: u16| align == 3 && matches!(unit, 0x2c | 0x2e);
                    let wide = after.take_while(|&i| !matches!(text[i], 9 | BREAK) && !decimal(text[i])).fold(0i32, |sum, i| sum.saturating_add(steps[i]));
                    steps[end] = (stop - x - match align { 1 => wide / 2, 2 | 3 => wide, _ => 0 }).max(0);
                }
                let wide = x.saturating_add(steps[end]);
                let gap = matches!(unit, 9 | 32);
                // Eine Lücke am Ende darf überstehen, sonst geht es hinter der letzten weiter.
                if wide > room.limit && !gap && end > start {
                    end = fits.unwrap_or(if text[end] & 0xfc00 == 0xdc00 && end > start + 1 { end - 1 } else { end });
                    break;
                }
                x = wide;
                end += 1;
                if !gap {
                    seen = x;
                }
                if text.get(end).is_some_and(|&next| end < span.end && next != 32 && breaks(unit, next, self.document.modern)) {
                    fits = Some(end);
                }
            }
            if !last && fits == Some(end) || last {
                seen = steps[start..end].iter().zip(&text[start..end]).rev().skip_while(|(_, unit)| **unit == 32 && !last).fold(indent, |sum, (step, _)| sum.saturating_add(*step));
            }
            let (mut ascent, mut below) = (0, 0);
            let mut add = |face: &Face| {
                ascent = ascent.max(face.ascent + face.raise);
                below = below.max(face.height - face.ascent - face.raise);
            };
            while faces.get(face_at).is_some_and(|&(face_end, _)| face_end <= start) {
                face_at += 1;
            }
            faces[face_at..].iter().enumerate().take_while(|&(i, _)| i == 0 || faces[face_at + i - 1].0 < end).for_each(|(_, (_, face))| add(face));
            // Eine leere Zelle ist so hoch wie ihr Ende.
            if start == end && face_at >= faces.len() {
                add(empty);
            }
            let natural = ascent + below;
            let height = match para.rule {
                1 => natural * 3 / 2,
                2 => natural * 2,
                3 => natural.max(self.pixels(para.line)),
                4 if para.line > 0 => self.pixels(para.line).max(1),
                5 if para.line > 0 => (i64::from(natural) * i64::from(para.line) / 20).clamp(1, 1 << 16) as i32,
                _ => natural,
            };
            let free = (room.width - seen).max(0);
            let x = indent + match room.align { 2 => free, 3 => free / 2, _ => 0 };
            widest = widest.max(seen);
            lines.push(Line { start, end, x, top, height, ascent: ascent + height - natural });
            top = top.saturating_add(height);
            if last {
                break;
            }
            start = end;
        }
        (top, widest)
    }
    /// Bricht um, was sich geändert hat, und ordnet alles an.
    pub unsafe fn arrange(&mut self) {
        let count = self.document.broken.len();
        let inner = self.wrap_at.map_or(self.area().width() - i32::from(self.hosted), |wrap| self.pixels(wrap));
        self.frame = Frame { tops: vec![0; count], lefts: vec![0; count], ..Frame::default() };
        let (height, wide) = self.arrange_flow(0..count, 0, (0, 0), inner);
        (self.frame.height, self.frame.wide) = (height, wide);
    }
    pub fn broken(&self, para: usize) -> &Broken {
        self.document.broken[para].as_ref().expect("nicht umbrochen")
    }
    /// Zeile einer Stelle: Absatz und Nummer darin
    pub fn line_at(&self, at: usize) -> (usize, usize) {
        let para = self.document.para_at(at);
        let inside = at - self.document.para_range(para).start;
        (para, self.broken(para).lines.iter().rposition(|line| line.start <= inside).unwrap_or(0))
    }
    /// Programme zählen eine Zeile einer Tabelle mit allem darin als eine Zeile.
    pub fn line_number(&self, (para, line): (usize, usize)) -> usize {
        let table = self.document.paras()[para].depth > 0;
        let before = self.frame.flow.partition_point(|&item| item <= para) - 1;
        self.frame.flow[..before].iter().map(|&item| self.lines_of(item)).sum::<usize>() + if table { 0 } else { line }
    }
    fn lines_of(&self, item: usize) -> usize {
        if self.document.paras()[item].depth > 0 { 1 } else { self.broken(item).lines.len() }
    }
    pub fn line_count(&self) -> usize {
        self.frame.flow.iter().map(|&item| self.lines_of(item)).sum()
    }
    pub fn nth_line(&self, mut number: usize) -> Option<(usize, usize)> {
        for &para in &self.frame.flow {
            let count = self.lines_of(para);
            if number < count {
                return Some((para, number));
            }
            number -= count;
        }
        None
    }
    /// Zeichen einer Zeile. Das \r am Ende des Absatzes gehört nicht dazu.
    pub fn line_range(&self, (para, line): (usize, usize)) -> Range<usize> {
        let (start, line) = (self.document.para_range(para).start, &self.broken(para).lines[line]);
        start + line.start..start + line.end
    }
    /// Dasselbe, wie Programme es sehen. Bei `RICHEDIT50W` gehört das \r am Ende einer Tabellenzeile dazu.
    pub fn row_range(&self, place: (usize, usize)) -> Range<usize> {
        let paras = self.document.paras();
        match row_end(paras, place.0, 1) {
            Some(end) if paras[place.0].depth > 0 => {
                self.document.para_range(row_start(paras, place.0, 1)).start..self.document.para_range(end).end + usize::from(self.document.modern)
            }
            _ => self.line_range(place),
        }
    }
    /// Ende einer Zeile für die Schreibstelle: vor der Lücke, hinter der es unten weitergeht
    pub fn line_end(&self, place: (usize, usize)) -> usize {
        let range = self.line_range(place);
        if place.1 + 1 < self.broken(place.0).lines.len() && range.end > range.start { self.document.next(range.end, false) } else { range.end }
    }
    /// Linke obere Ecke des Texts, schon gerollt
    pub fn corner(&self) -> (i32, i32) {
        let area = self.area();
        let top = if self.multi || self.hosted { area.top } else { area.top + ((area.height() - self.frame.height) / 2).max(0) };
        (area.left - self.scroll.0, top - self.scroll.1)
    }
    /// Lage einer Stelle: links, oben, Höhe der Zeile
    pub fn place(&self, at: usize) -> (i32, i32, i32) {
        let (para, number) = self.line_at(at);
        if self.document.paras()[para].table.is_some() {
            let level = self.document.paras()[para].depth;
            let height = self.grid(row_start(self.document.paras(), para, level), level).map_or(0, |grid| grid.height);
            return (self.corner().0.saturating_add(self.frame.lefts[para]), self.corner().1.saturating_add(self.frame.tops[para]), height);
        }
        let (broken, inside) = (self.broken(para), at - self.document.para_range(para).start);
        let (line, corner) = (&broken.lines[number], self.corner());
        let x = broken.steps[line.start..inside].iter().fold(line.x, |sum, &step| sum.saturating_add(step));
        (corner.0.saturating_add(self.frame.lefts[para]).saturating_add(x), corner.1.saturating_add(self.frame.tops[para]).saturating_add(line.top), line.height)
    }
    pub fn index_at(&self, x: i32, y: i32) -> usize {
        let corner = self.corner();
        let (x, y) = (x.saturating_sub(corner.0), y.saturating_sub(corner.1).max(0));
        self.index_in(self.near(x, y), x)
    }
    /// Zeile, die einer Stelle am nächsten liegt
    pub fn near(&self, x: i32, y: i32) -> (usize, usize) {
        let flow = &self.frame.flow;
        let item = flow[flow.partition_point(|&para| self.item_top(para, 0) <= y).max(1) - 1];
        self.near_in(item..item + 1, 0, x, y)
    }
    /// Oberkante eines Absatzes oder der Zeile, die mit ihm beginnt
    fn item_top(&self, para: usize, level: u8) -> i32 {
        if self.document.paras()[para].depth > level { self.grid(para, level + 1).map_or(0, |grid| grid.top) } else { self.frame.tops[para] }
    }
    fn near_in(&self, paras: Range<usize>, level: u8, x: i32, y: i32) -> (usize, usize) {
        let (mut item, mut para) = (paras.start, paras.start);
        while para < paras.end {
            if self.item_top(para, level) <= y {
                item = para;
            }
            para = if self.document.paras()[para].depth > level { self.grid(para, level + 1).map_or(para, |grid| grid.end) } else { para } + 1;
        }
        if let Some(grid) = self.grid(item, level + 1).filter(|_| self.document.paras()[item].depth > level) {
            let open = grid.cells.iter().filter(|slot| slot.right > slot.left);
            return match open.take_while(|slot| slot.left <= x).last().or(grid.cells.first()) {
                Some(slot) => self.near_in(slot.paras.clone(), level + 1, x, y),
                None => (item, 0),
            };
        }
        let y = y.saturating_sub(self.frame.tops[item]);
        (item, self.broken(item).lines.iter().rposition(|line| line.top <= y).unwrap_or(0))
    }
    /// Zeile darüber oder darunter. In einer Tabelle bleibt es in der Zelle, danach geht es zur nächsten Zeile der Tabelle.
    pub fn line_beside(&self, (para, line): (usize, usize), down: bool, x: i32) -> Option<(usize, usize)> {
        if down && line + 1 < self.broken(para).lines.len() {
            return Some((para, line + 1));
        } else if !down && line > 0 {
            return Some((para, line - 1));
        }
        let paras = self.document.paras();
        let closes = |para: usize, level: u8| paras[para].depth == level && self.document.closes(para);
        let mut level = paras[para].depth;
        if down {
            let mut last = para;
            if level > 0 && (closes(para, level) || paras[para].table.is_some()) {
                last = row_end(paras, para, level)?;
                level -= 1;
            }
            return Some(last + 1).filter(|&next| next < paras.len()).map(|next| self.near_in(next..next + 1, level, x, 0));
        }
        let mut first = para;
        while level > 0 && (self.document.first_cell(first, level) >= first || closes(first - 1, level)) {
            first = row_start(paras, first, level);
            level -= 1;
        }
        let last = first.checked_sub(1)?;
        let start = if paras[last].table.is_some() { row_start(paras, last, level + 1) } else { last };
        Some(self.near_in(start..start + 1, level, x, i32::MAX))
    }
    /// Zeichen unter einem Punkt
    pub fn under(&self, x: i32, y: i32) -> Option<usize> {
        let at = self.index_at(x, y);
        // `index_at` rundet, das Zeichen unter der Maus kann das davor sein.
        let hit = |at: usize| {
            let (left, top, height) = self.place(at);
            let next = self.document.next(at, true);
            let right = if self.line_at(next) == self.line_at(at) { self.place(next).0 } else { i32::MAX };
            (left..right).contains(&x) && (top..top.saturating_add(height)).contains(&y)
        };
        [Some(at), at.checked_sub(1)].into_iter().flatten().find(|&at| at < self.document.len() && hit(at))
    }
    pub fn index_in(&self, place: (usize, usize), x: i32) -> usize {
        let (broken, start) = (self.broken(place.0), self.document.para_range(place.0).start);
        let line = &broken.lines[place.1];
        let (mut left, mut at) = (self.frame.lefts[place.0].saturating_add(line.x), start + line.start);
        let end = self.line_end(place);
        while at < end {
            let next = self.document.next(at, true).min(end);
            let wide = broken.steps[at - start..next - start].iter().fold(0i32, |sum, &step| sum.saturating_add(step));
            if x.saturating_sub(left).saturating_mul(2) < wide {
                break;
            }
            (left, at) = (left.saturating_add(wide), next);
        }
        at
    }
    /// Zeichen vor einem Absatz einer Aufzählung
    fn bullet(&self, number: usize) -> String {
        let paras = self.document.paras();
        let para = &paras[number];
        if para.number == 1 {
            return "\u{2022}".into();
        }
        let same = |&other: &usize| paras[other].number == para.number && paras[other].start == para.start && paras[other].depth == para.depth
            && self.document.text()[self.document.para_range(other).end] == END;
        let before = (0..number).rev().take_while(same).count() as u32;
        let count = before + u32::from(para.first.max(1));
        let text = match para.number {
            3 => letters(count),
            4 => letters(count).to_uppercase(),
            5 => roman(count),
            6 => roman(count).to_uppercase(),
            _ => format!("{count}"),
        };
        match para.style & 0xf00 {
            0x100 => format!("({text})"),
            0x200 => format!("{text}."),
            0x300 => text,
            0x400 => String::new(),
            _ => format!("{text})"),
        }
    }
    /// `selection`: was hervorgehoben ist
    pub unsafe fn paint(&mut self, dc: u64, selection: Range<usize>, enabled: bool) {
        let back = self.background.unwrap_or(if enabled { color(theme::SURFACE) } else { GetSysColor(15) });
        if !self.clear {
            fill(dc, &self.size, back);
        }
        let area = self.area();
        let level = SaveDC(dc);
        SetBkMode(dc, 1);
        let edge = i32::from(!self.hosted);
        IntersectClipRect(dc, area.left - edge, area.top.min(self.size.bottom), area.right + edge, area.bottom);
        let (corner, mut borders) = (self.corner(), Vec::new());
        let first = self.frame.flow.partition_point(|&para| corner.1.saturating_add(self.item_top(para, 0)) <= self.size.top).max(1) - 1;
        let view = View { dc, origin: corner, area: self.size, selection, enabled, tops: i32::MIN..i32::MAX, end: usize::MAX };
        for item in first..self.frame.flow.len() {
            let para = self.frame.flow[item];
            if corner.1.saturating_add(self.item_top(para, 0)) > view.area.bottom {
                break;
            }
            self.paint_flow(&view, para..para + 1, 0, &mut borders);
        }
        // Die Linien zuletzt, sonst lägen Flächen der nächsten Zeile darüber.
        borders.iter().for_each(|(area, ink)| fill(dc, area, *ink));
        RestoreDC(dc, level);
    }
    /// Lage des gewählten Bilds im Fenster
    pub fn picture_area(&self) -> Option<Rect> {
        self.chosen_picture()?;
        self.area_at(self.selection().start)
    }
    /// Lage des Bilds an einer Stelle
    pub fn area_at(&self, at: usize) -> Option<Rect> {
        let picture = self.document.picture(*self.document.marks().get(at)?)?;
        let ((x, y, _), (para, number)) = (self.place(at), self.line_at(at));
        let (wide, high) = self.picture_sides(picture);
        Some(Rect::sized(x, y.saturating_add(self.broken(para).lines[number].ascent) - high, wide, high))
    }
    fn grips(&self) -> Option<[Rect; 8]> {
        let area = self.picture_area().filter(|_| self.writable() && !self.chosen_picture().is_some_and(ole::fixed))?;
        let side = 9;
        // Auf einem kleinen Bild liegen sie außen.
        let out = if area.width().min(area.height()) < 4 * side { side / 2 } else { 0 };
        let at = |part: i32, low: i32, high: i32| match part { 0 => low - out, 1 => (low + high) / 2, _ => high + out } - side / 2;
        Some(GRIPS.map(|(x, y)| Rect::sized(at(x, area.left, area.right), at(y, area.top, area.bottom), side, side)))
    }
    pub fn grip_under(&self, x: i32, y: i32) -> Option<usize> {
        self.grips()?.iter().position(|grip| (grip.left - 2..grip.right + 2).contains(&x) && (grip.top - 2..grip.bottom + 2).contains(&y))
    }
    /// Ziehpunkte am gewählten Bild und die neue Größe, solange die Maus zieht
    pub unsafe fn paint_grips(&self, dc: u64) {
        let Some(grips) = self.grips() else { return };
        if let Some(grip) = &self.grip {
            let (area, edge) = (grip.now, 2);
            NyuDrawPixels(dc, &area, &(0x3000_0000 | own(theme::ACCENT)), 1, 1);
            for line in [Rect { right: area.left + edge, ..area }, Rect { left: area.right - edge, ..area }, Rect { bottom: area.top + edge, ..area }, Rect { top: area.bottom - edge, ..area }] {
                fill(dc, &line, color(theme::ACCENT));
            }
            return;
        }
        grips.iter().for_each(|grip| round(dc, grip, grip.width(), color(theme::SURFACE), color(theme::ACCENT)));
    }
    /// Zeichnet Absätze und Zeilen von Tabellen einer Stufe. Die Linien kommen nach `borders`.
    unsafe fn paint_flow(&mut self, view: &View, paras: Range<usize>, level: u8, borders: &mut Vec<(Rect, u32)>) {
        let mut para = paras.start;
        while para < paras.end {
            if self.document.paras()[para].depth == level {
                self.paint_para(view, para);
                para += 1;
                continue;
            }
            let Some(grid) = self.grid(para, level + 1).cloned() else { return };
            self.paint_cells(view, &grid, borders);
            let y = view.origin.1.saturating_add(grid.top);
            if y <= view.area.bottom && y.saturating_add(grid.height) >= view.area.top {
                for slot in grid.cells.iter().filter(|slot| slot.right > slot.left) {
                    self.paint_flow(view, slot.paras.clone(), level + 1, borders);
                }
            }
            para = grid.end + 1;
        }
    }
    unsafe fn paint_cells(&self, view: &View, grid: &Grid, borders: &mut Vec<(Rect, u32)>) {
        let (Some(row), (x, y)) = (&self.document.paras()[grid.end].table, view.origin) else { return };
        // Geht die Zelle darunter weiter, die mit ihr verbunden ist?
        let below = self.grid(grid.end + 1, grid.level).and_then(|grid| self.document.paras()[grid.end].table.as_ref());
        let goes_on = |right: i32| below.is_some_and(|row| row.cells.iter().any(|cell| cell.above && cell.right == right));
        for (cell, slot) in row.cells.iter().zip(&grid.cells).filter(|(_, slot)| slot.right > slot.left) {
            let top = y.saturating_add(grid.top);
            let area = Rect::new(x.saturating_add(slot.left), top, x.saturating_add(slot.right), top.saturating_add(grid.height));
            if let Some(back) = cell.back {
                fill(view.dc, &area, back);
            }
            for (side, border) in cell.borders.iter().enumerate() {
                if border.width <= 0 || side == 1 && cell.above || side == 3 && goes_on(cell.right) {
                    continue;
                }
                let wide = self.pixels(border.width).max(1);
                let line = match side {
                    0 => Rect { right: area.left + wide, bottom: area.bottom + wide, ..area },
                    1 => Rect { bottom: area.top + wide, right: area.right + wide, ..area },
                    2 => Rect { left: area.right, right: area.right + wide, bottom: area.bottom + wide, ..area },
                    _ => Rect { top: area.bottom, bottom: area.bottom + wide, right: area.right + wide, ..area },
                };
                borders.push((line, if view.enabled { border.color.unwrap_or(color(theme::INK)) } else { color(theme::FAINT) }));
            }
        }
    }
    unsafe fn paint_para(&mut self, view: &View, para: usize) {
        let (dc, selection, enabled) = (view.dc, &view.selection, view.enabled);
        let (left, top) = (view.origin.0.saturating_add(self.frame.lefts[para]), view.origin.1.saturating_add(self.frame.tops[para]));
        let start = self.document.para_range(para).start;
        for number in 0..self.broken(para).lines.len() {
            let line = &self.broken(para).lines[number];
            let (range, y, height, ascent, mut x) = (start + line.start..start + line.end, top.saturating_add(line.top), line.height, line.ascent, left.saturating_add(line.x));
            if y > view.area.bottom {
                break;
            }
            if y.saturating_add(height) < view.area.top || !view.tops.contains(&self.frame.tops[para].saturating_add(line.top)) || range.start >= view.end && !range.is_empty() {
                continue;
            }
            if number == 0 && self.document.paras()[para].number != 0 {
                let text: Vec<u16> = self.bullet(para).encode_utf16().collect();
                let mark = self.document.marks().get(start).copied().unwrap_or(self.document.normal);
                let from = left + line.x;
                let (face, look) = (self.face(mark), self.document.look(mark));
                let left = from - self.indents(&self.document.paras()[para]).0 + self.pixels(self.document.paras()[para].start);
                SelectObject(dc, face.font);
                SetTextColor(dc, self.ink(look, enabled));
                ExtTextOutW(dc, left, y + ascent - face.ascent, 0, core::ptr::null(), text.as_ptr(), text.len() as u32, core::ptr::null());
            }
            let mut at = range.start;
            while at < range.end {
                let (mark, chosen) = (self.document.marks()[at], selection.contains(&at));
                let picture = self.document.picture(mark).is_some();
                let end = (at..range.end).find(|&i| self.document.marks()[i] != mark || selection.contains(&i) != chosen
                    || i > at && (picture || self.document.text()[i] == 9 || self.document.text()[i - 1] == 9)).unwrap_or(range.end);
                let steps = &self.broken(para).steps[at - start..end - start];
                let wide = steps.iter().fold(0i32, |sum, &step| sum.saturating_add(step));
                let look = self.document.look(mark);
                if chosen && !picture || look.effects & AUTO_BACK == 0 {
                    fill(dc, &Rect::sized(x, y, wide, height), if chosen && !picture { color(theme::ACCENT) } else { look.back });
                }
                let shown = x < view.area.right && x.saturating_add(wide) > view.area.left;
                if let Some(picture) = self.document.picture(mark).filter(|_| shown) {
                    let high = self.picture_sides(picture).1;
                    let area = Rect::sized(x, y + ascent - high, wide, high);
                    let edge = self.pixels(30).max(2);
                    // Objekte zeichnen sich selbst, aber erst, wenn das Feld nicht mehr gesperrt ist.
                    let later = ole::drawable(picture);
                    if later {
                        let sight = ole::sight(picture, area, chosen.then_some(edge));
                        self.sights.extend(sight);
                    } else if picture.pixels.is_empty() {
                        round(dc, &area, 0, color(theme::SURFACE), color(theme::BORDER));
                    } else {
                        NyuDrawPixels(dc, &area, picture.pixels.as_ptr(), picture.wide, picture.high);
                    }
                    if chosen && !later {
                        mark_chosen(dc, &area, edge);
                    }
                }
                let (face, look) = (self.face(mark), self.document.look(mark));
                let text = &self.document.text()[at..end];
                if shown && !picture && look.effects & HIDDEN == 0 && !matches!(text[0], 9 | BREAK) {
                    SelectObject(dc, face.font);
                    SetTextColor(dc, if chosen { color(theme::ON_ACCENT) } else { self.ink(look, enabled) });
                    let hidden = vec![self.password; if self.password != 0 { text.len() } else { 0 }];
                    let text = if self.password != 0 { &hidden } else { text };
                    let count = text.len() - usize::from(text.last() == Some(&BREAK));
                    ExtTextOutW(dc, x, y + ascent - face.ascent - face.raise, 0, core::ptr::null(), text.as_ptr(), count as u32, core::ptr::null());
                }
                (x, at) = (x.saturating_add(wide), end);
            }
            // Ein gewähltes Ende eines Absatzes oder einer Zelle ist ein schmaler Streifen.
            if self.document.text().get(range.end).is_some_and(|&unit| matches!(unit, END | CELL)) && selection.contains(&range.end) {
                fill(dc, &Rect::sized(x, y, (height / 4).max(3), height), color(theme::ACCENT));
            }
        }
    }
    /// Zeichnet oder misst eine Seite (EM_FORMATRANGE). `area` ist der Platz darauf. Liefert, wo die nächste beginnt, und die Unterkante.
    ///
    /// Passt eine Zeile einer Tabelle auf keine Seite, geht sie auf der nächsten weiter. Dafür nennt die Stelle die Zeile des
    /// Texts, die dort als Erste oben steht.
    pub unsafe fn page(&mut self, dc: Option<u64>, area: &Rect, range: &Range<usize>) -> (usize, i32) {
        let (para, line) = self.line_at(range.start);
        let paras = self.document.paras();
        let outer = if paras[para].depth > 0 { row_start(paras, para, 1) } else { para };
        let at_start = outer == para && range.start == self.document.para_range(para).start && paras[para].depth > 0;
        let line_top = |para: usize, line: usize| self.frame.tops[para].saturating_add(self.broken(para).lines[line].top);
        // Oben auf der Seite zählt der Abstand vor einem Absatz nicht.
        let from = if at_start { self.item_top(outer, 0) } else { line_top(para, line) };
        let limit = from.saturating_add(area.height());
        let first = self.frame.flow.partition_point(|&item| item <= outer).max(1) - 1;
        let (mut end, mut next) = (from, None);
        for (number, &item) in self.frame.flow.iter().enumerate().skip(first) {
            let start = self.document.para_range(item).start;
            if start >= range.end && number > first {
                next = Some(range.end);
                break;
            }
            let alone = number == first;
            if self.document.paras()[item].depth > 0 {
                let Some(grid) = self.grid(item, 1) else { break };
                let bottom = grid.top.saturating_add(grid.height);
                if bottom > limit && !alone {
                    next = Some(start);
                } else if bottom > limit {
                    // Bis zur ersten Zeile, die nicht mehr passt
                    let cut = (grid.start..grid.end).flat_map(|para| self.broken(para).lines.iter().map(move |line| (para, line)))
                        .map(|(para, line)| (self.frame.tops[para].saturating_add(line.top), line.height, self.document.para_range(para).start + line.start))
                        .filter(|&(top, height, at)| at > start && top > from && top.saturating_add(height) > limit).min();
                    if let Some((top, _, at)) = cut {
                        (end, next) = (top, Some(at));
                    }
                }
                if next.is_some() {
                    break;
                }
                end = bottom;
                continue;
            }
            for (i, line) in self.broken(item).lines.iter().enumerate() {
                let (top, at) = (self.frame.tops[item].saturating_add(line.top), start + line.start);
                if top < from {
                    continue;
                }
                if (top.saturating_add(line.height) > limit || at >= range.end && i > 0) && !(alone && top == from) {
                    next = Some(at.min(range.end));
                    break;
                }
                end = top.saturating_add(line.height);
            }
            if next.is_some() {
                break;
            }
            end = self.frame.tops[item].saturating_add(self.broken(item).height);
        }
        if let Some(dc) = dc {
            let level = SaveDC(dc);
            SetBkMode(dc, 1);
            let bottom = area.top.saturating_add(end - from).min(area.bottom);
            IntersectClipRect(dc, area.left - 1, area.top, area.right + 1, (bottom + 1).min(area.bottom));
            let view = View { dc, origin: (area.left, area.top.saturating_sub(from)), area: Rect { bottom, ..*area }, selection: 0..0, enabled: true, tops: from..end.max(from + 1), end: range.end };
            let mut borders = Vec::new();
            for number in first..self.frame.flow.len() {
                let item = self.frame.flow[number];
                if self.item_top(item, 0) >= end && number > first {
                    break;
                }
                self.paint_flow(&view, item..item + 1, 0, &mut borders);
            }
            borders.iter().for_each(|(area, ink)| fill(dc, area, *ink));
            RestoreDC(dc, level);
        }
        (next.unwrap_or(range.end).min(range.end), area.top.saturating_add(end - from).min(area.bottom))
    }
    fn ink(&self, look: &Look, enabled: bool) -> u32 {
        match () {
            _ if !enabled => color(theme::FAINT),
            _ if look.effects & LINK != 0 => color(theme::ACCENT),
            _ if look.effects & AUTO_COLOR != 0 => self.text_color.unwrap_or(color(theme::INK)),
            _ => look.color,
        }
    }
}
/// Ein gewähltes Bild: leicht getönt, mit einem Rahmen. Vom Bild soll man noch etwas sehen.
pub unsafe fn mark_chosen(dc: u64, area: &Rect, edge: i32) {
    NyuDrawPixels(dc, area, &(0x3000_0000 | own(theme::ACCENT)), 1, 1);
    for line in [Rect { right: area.left + edge, ..*area }, Rect { left: area.right - edge, ..*area }, Rect { bottom: area.top + edge, ..*area },
        Rect { top: area.bottom - edge, ..*area }] {
        fill(dc, &line, color(theme::ACCENT));
    }
}
unsafe fn measure_with(dc: u64, text: &[u16]) -> i32 {
    let mut size = [0; 2];
    GetTextExtentPoint32W(dc, text.as_ptr(), text.len() as i32, &mut size);
    size[0]
}
#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn GetTextMetricsW(dc: u64, target: *mut u8) -> i32;
}
