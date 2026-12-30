// SPDX-License-Identifier: GPL-2.0-or-later
//! Textsatz mit den Tabellen `GSUB` und `GPOS`: Zeichen verschmelzen, ersetzen, rücken zusammen und Akzente sitzen an ihrer Stelle. Aufbau nach
//! der öffentlichen Beschreibung von OpenType.
use crate::{from, i16_at, u16_at, u32_at, Font};
use alloc::{vec, vec::Vec};

/// Ein Zeichen auf dem Weg vom Text zum Bild
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Glyph {
    pub glyph: u16,
    /// Erste Stelle im Text, zu der es gehört
    pub from: u32,
    /// Eine Ligatur besteht aus mehreren Teilen. Hier steht, an welchem ein Akzent sitzt.
    pub part: u16,
    /// In Einheiten der Schrift
    pub step: i32,
    pub offset: [i32; 2],
    /// Ein Akzent hängt an dem Zeichen so viele Plätze vor ihm.
    pub base: u16,
}
/// Eine Eigenschaft der Schrift, für einen Teil des Textes ein- oder ausgeschaltet
#[derive(Clone, Copy, Debug)]
pub struct Feature {
    pub name: [u8; 4],
    pub value: u32,
    pub from: u32,
    pub to: u32,
}
/// Die Datei bestimmt, was hier geschieht. Deshalb hat alles eine Grenze.
const DEEPEST: u32 = 8;
const LONGEST: usize = 1 << 17;
const MOST_WORK: u32 = 1 << 22;
const NOWHERE: usize = 0xffff;

/// Die Teile mit den Nummern der Zeichen
fn covered(table: &[u8], glyph: u16) -> Option<usize> {
    let count = u16_at(table, 2);
    let glyph = usize::from(glyph);
    match u16_at(table, 0) {
        1 => find(count, |at| u16_at(table, 4 + 2 * at).cmp(&glyph)),
        2 => {
            let at = find(count, |at| range(table, 4 + 6 * at, glyph))?;
            Some(u16_at(table, 8 + 6 * at) + glyph - u16_at(table, 4 + 6 * at))
        }
        _ => None,
    }
}
fn range(table: &[u8], at: usize, glyph: usize) -> core::cmp::Ordering {
    use core::cmp::Ordering::*;
    if u16_at(table, at + 2) < glyph { Less } else if u16_at(table, at) > glyph { Greater } else { Equal }
}
fn find(count: usize, test: impl Fn(usize) -> core::cmp::Ordering) -> Option<usize> {
    let (mut low, mut high) = (0, count);
    while low < high {
        let middle = (low + high) / 2;
        match test(middle) {
            core::cmp::Ordering::Less => low = middle + 1,
            core::cmp::Ordering::Greater => high = middle,
            core::cmp::Ordering::Equal => return Some(middle),
        }
    }
    None
}
fn class(table: &[u8], glyph: u16) -> usize {
    let glyph = usize::from(glyph);
    match u16_at(table, 0) {
        1 => match glyph.checked_sub(u16_at(table, 2)) {
            Some(at) if at < u16_at(table, 4) => u16_at(table, 6 + 2 * at),
            _ => 0,
        },
        2 => find(u16_at(table, 2), |at| range(table, 4 + 6 * at, glyph)).map_or(0, |at| u16_at(table, 8 + 6 * at)),
        _ => 0,
    }
}
/// Eine Tabelle, auf die eine Stelle zeigt. Null zeigt auf nichts.
fn at(table: &[u8], place: usize) -> &[u8] {
    match u16_at(table, place) {
        0 => &[],
        start => from(table, start),
    }
}

struct Lookup<'a> {
    kind: usize,
    flags: usize,
    set: usize,
    parts: Vec<&'a [u8]>,
}
struct Work<'a, 'b> {
    /// `GSUB` oder `GPOS`
    table: &'a [u8],
    is_place: bool,
    classes: &'a [u8],
    marks: &'a [u8],
    sets: &'a [u8],
    line: &'b mut Vec<Glyph>,
    left: u32,
    leftward: bool,
}
const BASE: usize = 1;
const LIGATURE: usize = 2;
const MARK: usize = 3;

impl<'a> Work<'a, '_> {
    fn new<'b>(font: &Font<'a>, is_place: bool, line: &'b mut Vec<Glyph>, leftward: bool) -> Work<'a, 'b> {
        let about = font.table(b"GDEF").unwrap_or_default();
        let table = font.table(if is_place { b"GPOS" } else { b"GSUB" }).unwrap_or_default();
        let sets = if u16_at(about, 2) >= 2 { at(about, 12) } else { &[] };
        Work { table, is_place, classes: at(about, 4), marks: at(about, 10), sets, line, left: MOST_WORK, leftward }
    }
    fn lookup(&self, number: usize) -> Option<Lookup<'a>> {
        let list = at(self.table, 8);
        if number >= u16_at(list, 0) {
            return None;
        }
        let own = at(list, 2 + 2 * number);
        let (mut kind, flags, count) = (u16_at(own, 0), u16_at(own, 2), u16_at(own, 4));
        let mut parts: Vec<&[u8]> = (0..count.min(own.len() / 2)).map(|i| at(own, 6 + 2 * i)).collect();
        if kind == if self.is_place { 9 } else { 7 } {
            // Die Teile liegen weiter weg, als zwei Bytes reichen.
            kind = parts.first().map_or(0, |part| u16_at(part, 2));
            parts.iter_mut().for_each(|part| *part = from(part, u32_at(part, 4)));
        }
        Some(Lookup { kind, flags, set: u16_at(own, 6 + 2 * count), parts })
    }
    fn skips(&self, lookup: &Lookup, glyph: u16) -> bool {
        let kind = class(self.classes, glyph);
        match kind {
            BASE if lookup.flags & 2 != 0 => true,
            LIGATURE if lookup.flags & 4 != 0 => true,
            MARK if lookup.flags & 8 != 0 => true,
            MARK if lookup.flags & 0x10 != 0 => covered(from(self.sets, u32_at(self.sets, 4 + 4 * lookup.set)), glyph).is_none(),
            MARK if lookup.flags >> 8 != 0 => class(self.marks, glyph) != lookup.flags >> 8,
            _ => false,
        }
    }
    fn next(&self, lookup: &Lookup, at: usize) -> Option<usize> {
        (at + 1..self.line.len()).find(|&i| !self.skips(lookup, self.line[i].glyph))
    }
    fn before(&self, lookup: &Lookup, at: usize) -> Option<usize> {
        (0..at).rev().find(|&i| !self.skips(lookup, self.line[i].glyph))
    }
    /// Einmal über die ganze Zeile. `is_on` sagt, wo die Eigenschaft gilt und welchen Wert sie hat.
    fn run(&mut self, number: usize, is_on: impl Fn(u32) -> u32) {
        let Some(lookup) = self.lookup(number) else { return };
        // Diese eine Art geht von hinten nach vorn.
        if lookup.kind == 8 && !self.is_place {
            for i in (0..self.line.len()).rev() {
                if is_on(self.line[i].from) != 0 && !self.skips(&lookup, self.line[i].glyph) {
                    self.backwards(&lookup, i);
                }
            }
            return;
        }
        let mut i = 0;
        while i < self.line.len() {
            let value = is_on(self.line[i].from);
            let next = if value != 0 { self.apply(&lookup, i, value, 0) } else { None };
            i = next.unwrap_or(i + 1).max(i + 1);
        }
    }
    /// Wendet die erste passende Regel an und gibt zurück, wo es weitergeht.
    fn apply(&mut self, lookup: &Lookup<'a>, i: usize, value: u32, depth: u32) -> Option<usize> {
        let glyph = self.line.get(i)?.glyph;
        if depth > DEEPEST || self.skips(lookup, glyph) {
            return None;
        }
        for part in &lookup.parts {
            self.left = self.left.checked_sub(1)?;
            let done = match (self.is_place, lookup.kind) {
                (false, 1) => self.single(part, i),
                (false, 2) => self.multiple(part, i),
                (false, 3) => self.alternate(part, i, value),
                (false, 4) => self.ligature(lookup, part, i),
                (false, 5) | (true, 7) => self.context(lookup, part, i, depth, false),
                (false, 6) | (true, 8) => self.context(lookup, part, i, depth, true),
                (true, 1) => self.move_one(part, i),
                (true, 2) => self.move_pair(lookup, part, i),
                (true, 3) => self.join(lookup, part, i),
                (true, 4..=6) => self.mark(lookup, part, i),
                _ => None,
            };
            if done.is_some() {
                return done;
            }
        }
        None
    }
    fn single(&mut self, part: &[u8], i: usize) -> Option<usize> {
        let glyph = self.line[i].glyph;
        let index = covered(at(part, 2), glyph)?;
        self.line[i].glyph = match u16_at(part, 0) {
            1 => glyph.wrapping_add(u16_at(part, 4) as u16),
            2 if index < u16_at(part, 4) => u16_at(part, 6 + 2 * index) as u16,
            _ => return None,
        };
        Some(i + 1)
    }
    fn multiple(&mut self, part: &[u8], i: usize) -> Option<usize> {
        let index = covered(at(part, 2), self.line[i].glyph)?;
        let row = at(part, 6 + 2 * index);
        let count = u16_at(row, 0);
        if index >= u16_at(part, 4) || self.line.len() + count > LONGEST {
            return None;
        }
        let old = self.line[i];
        self.line.splice(i..=i, (0..count).map(|k| Glyph { glyph: u16_at(row, 2 + 2 * k) as u16, ..old }));
        // Ganz verschwunden: An dieser Stelle steht schon das nächste.
        if count == 0 { None } else { Some(i + count) }
    }
    fn alternate(&mut self, part: &[u8], i: usize, value: u32) -> Option<usize> {
        let index = covered(at(part, 2), self.line[i].glyph)?;
        let row = at(part, 6 + 2 * index);
        let wanted = value as usize - 1;
        if index >= u16_at(part, 4) || wanted >= u16_at(row, 0) {
            return None;
        }
        self.line[i].glyph = u16_at(row, 2 + 2 * wanted) as u16;
        Some(i + 1)
    }
    fn ligature(&mut self, lookup: &Lookup, part: &[u8], i: usize) -> Option<usize> {
        let index = covered(at(part, 2), self.line[i].glyph)?;
        if index >= u16_at(part, 4) {
            return None;
        }
        let set = at(part, 6 + 2 * index);
        'rules: for rule in 0..u16_at(set, 0).min(set.len() / 2) {
            self.left = self.left.checked_sub(1)?;
            let row = at(set, 2 + 2 * rule);
            let count = u16_at(row, 2);
            if count == 0 {
                continue;
            }
            let mut found = vec![i];
            for k in 1..count {
                match self.next(lookup, *found.last().unwrap_or(&i)) {
                    Some(at) if usize::from(self.line[at].glyph) == u16_at(row, 2 + 2 * k) => found.push(at),
                    _ => continue 'rules,
                }
            }
            self.line[i].glyph = u16_at(row, 0) as u16;
            // Akzente dazwischen bleiben und merken sich, zu welchem Teil sie gehören.
            let last = *found.last().unwrap_or(&i);
            let start = self.line[i].from;
            let mut piece = 0;
            for at in i + 1..=last {
                if found.contains(&at) {
                    piece += 1;
                } else {
                    self.line[at].part = piece;
                }
                self.line[at].from = start;
            }
            let end = (last + 1..self.line.len()).take_while(|&at| class(self.classes, self.line[at].glyph) == MARK).count();
            self.line[last + 1..last + 1 + end].iter_mut().for_each(|mark| mark.part = piece);
            for &at in found[1..].iter().rev() {
                self.line.remove(at);
            }
            return Some(i + 1);
        }
        None
    }
    /// Regeln, die auch auf die Nachbarn sehen
    fn context(&mut self, lookup: &Lookup<'a>, part: &'a [u8], i: usize, depth: u32, is_chain: bool) -> Option<usize> {
        let glyph = self.line[i].glyph;
        // Vorher, Eingabe, nachher: Regel und wie ein Eintrag darin zu lesen ist
        let (mut place, shape) = (2, u16_at(part, 0));
        if shape == 3 {
            let mut lists: [Vec<usize>; 3] = Default::default();
            let read = |place: &mut usize| {
                let count = u16_at(part, *place).min(part.len() / 2);
                *place += 2 + 2 * count;
                (0..count).map(|k| u16_at(part, *place - 2 * (count - k))).collect::<Vec<_>>()
            };
            let orders;
            if is_chain {
                lists = [read(&mut place), read(&mut place), read(&mut place)];
                orders = from(part, place);
            } else {
                // Hier stehen beide Anzahlen vorn.
                let count = u16_at(part, 2).min(part.len() / 2);
                lists[1] = (0..count).map(|k| u16_at(part, 6 + 2 * k)).collect();
                orders = &part[..0];
            }
            let found = self.matches(lookup, i, &lists, |_, wanted, glyph| covered(from(part, wanted), glyph).is_some())?;
            return if is_chain { self.obey(found, u16_at(orders, 0), from(orders, 2), depth) } else {
                self.obey(found, u16_at(part, 4), from(part, 6 + 2 * lists[1].len()), depth)
            };
        }
        let index = covered(at(part, 2), glyph)?;
        let classes: [&[u8]; 3] = match (shape, is_chain) {
            (1, _) => [&[]; 3],
            (2, true) => [at(part, 4), at(part, 6), at(part, 8)],
            (2, false) => [&[], at(part, 4), &[]],
            _ => return None,
        };
        let (row, start) = match (shape, is_chain) {
            (1, _) => (index, 4),
            (_, true) => (class(classes[1], glyph), 10),
            _ => (class(classes[1], glyph), 6),
        };
        if row >= u16_at(part, start) {
            return None;
        }
        let set = at(part, start + 2 + 2 * row);
        for rule in 0..u16_at(set, 0).min(set.len() / 2) {
            self.left = self.left.checked_sub(1)?;
            let rule = at(set, 2 + 2 * rule);
            let mut place = 0;
            let mut lists: [Vec<usize>; 3] = Default::default();
            let mut count = 0;
            if is_chain {
                for (k, list) in lists.iter_mut().enumerate() {
                    // Das erste Zeichen der Eingabe steht nicht noch einmal da.
                    let count = u16_at(rule, place).min(rule.len() / 2);
                    let count = if k == 1 { count.saturating_sub(1) } else { count };
                    *list = (0..count).map(|n| u16_at(rule, place + 2 + 2 * n)).collect();
                    place += 2 + 2 * count;
                }
                count = u16_at(rule, place);
                place += 2;
            } else {
                let length = u16_at(rule, 0).min(rule.len() / 2).saturating_sub(1);
                lists[1] = (0..length).map(|n| u16_at(rule, 4 + 2 * n)).collect();
                place = 4 + 2 * length;
                count += u16_at(rule, 2);
            }
            lists[1].insert(0, NOWHERE);
            let found = self.matches(lookup, i, &lists, |k, wanted, glyph| {
                wanted == NOWHERE && k == 1 || if shape == 1 { wanted == usize::from(glyph) } else { class(classes[k], glyph) == wanted }
            });
            if let Some(found) = found {
                return self.obey(found, count, from(rule, place), depth);
            }
        }
        None
    }
    fn matches(&self, lookup: &Lookup, i: usize, lists: &[Vec<usize>; 3], test: impl Fn(usize, usize, u16) -> bool) -> Option<Vec<usize>> {
        let mut found = Vec::with_capacity(lists[1].len());
        for &wanted in &lists[1] {
            let place = if found.is_empty() { i } else { self.next(lookup, *found.last()?)? };
            if !test(1, wanted, self.line[place].glyph) {
                return None;
            }
            found.push(place);
        }
        let mut place = i;
        for &wanted in &lists[0] {
            place = self.before(lookup, place)?;
            if !test(0, wanted, self.line[place].glyph) {
                return None;
            }
        }
        place = *found.last()?;
        for &wanted in &lists[2] {
            place = self.next(lookup, place)?;
            if !test(2, wanted, self.line[place].glyph) {
                return None;
            }
        }
        Some(found)
    }
    /// Führt aus, was eine Regel für die gefundenen Zeichen verlangt.
    fn obey(&mut self, mut found: Vec<usize>, count: usize, orders: &[u8], depth: u32) -> Option<usize> {
        for order in orders.chunks_exact(4).take(count) {
            let Some(&place) = found.get(u16_at(order, 0)) else { continue };
            let Some(lookup) = self.lookup(u16_at(order, 2)) else { continue };
            let before = self.line.len();
            self.apply(&lookup, place, 1, depth + 1);
            // Was dahinter liegt, ist vielleicht gerutscht.
            let after = self.line.len();
            for at in found.iter_mut().filter(|at| **at > place) {
                *at = (*at + after).saturating_sub(before).max(place);
            }
        }
        Some(found.last()? + 1)
    }
    fn backwards(&mut self, lookup: &Lookup, i: usize) {
        for part in &lookup.parts {
            let Some(index) = covered(at(part, 2), self.line[i].glyph) else { continue };
            let mut place = 4;
            let mut lists: [Vec<usize>; 3] = Default::default();
            for k in [0, 2] {
                let count = u16_at(part, place).min(part.len() / 2);
                lists[k] = (0..count).map(|n| u16_at(part, place + 2 + 2 * n)).collect();
                place += 2 + 2 * count;
            }
            lists[1].push(NOWHERE);
            let fits = self.matches(lookup, i, &lists, |k, wanted, glyph| k == 1 || covered(from(part, wanted), glyph).is_some());
            if fits.is_some() && index < u16_at(part, place) {
                self.line[i].glyph = u16_at(part, place + 2 + 2 * index) as u16;
                return;
            }
        }
    }
    /// Versatz und Schritt aus einem Eintrag, `format` sagt, was darin steht.
    fn shift(&mut self, i: usize, format: usize, data: &[u8]) {
        let mut place = 0;
        let mut next = |bit: usize| if format & bit != 0 { place += 2; i16_at(data, place - 2) } else { 0 };
        let (x, y, step) = (next(1), next(2), next(4));
        // Von rechts nach links wandert ein Zeichen mit, wenn sein Schritt sich ändert. So macht es auch Windows.
        let along = if self.leftward { step } else { 0 };
        let own = &mut self.line[i];
        own.offset = [own.offset[0] + x + along, own.offset[1] + y];
        own.step += step;
    }
    fn move_one(&mut self, part: &[u8], i: usize) -> Option<usize> {
        let index = covered(at(part, 2), self.line[i].glyph)?;
        let format = u16_at(part, 4);
        let size = 2 * format.count_ones() as usize;
        match u16_at(part, 0) {
            1 => self.shift(i, format, from(part, 6)),
            2 if index < u16_at(part, 6) => self.shift(i, format, from(part, 8 + size * index)),
            _ => return None,
        }
        Some(i + 1)
    }
    fn move_pair(&mut self, lookup: &Lookup, part: &[u8], i: usize) -> Option<usize> {
        let index = covered(at(part, 2), self.line[i].glyph)?;
        let second = self.next(lookup, i)?;
        let next = self.line[second].glyph;
        let formats = [4, 6].map(|at| u16_at(part, at));
        let sizes = formats.map(|format| 2 * format.count_ones() as usize);
        let values = match u16_at(part, 0) {
            1 if index < u16_at(part, 8) => {
                let set = at(part, 10 + 2 * index);
                let size = 2 + sizes[0] + sizes[1];
                let row = find(u16_at(set, 0), |at| u16_at(set, 2 + size * at).cmp(&next.into()))?;
                from(set, 4 + size * row)
            }
            2 => {
                let (first, next) = (class(at(part, 8), self.line[i].glyph), class(at(part, 10), next));
                let [rows, columns] = [12, 14].map(|at| u16_at(part, at));
                if first >= rows || next >= columns {
                    return None;
                }
                from(part, 16 + (first * columns + next) * (sizes[0] + sizes[1]))
            }
            _ => return None,
        };
        self.shift(i, formats[0], values);
        self.shift(second, formats[1], from(values, sizes[0]));
        // Hat das zweite einen eigenen Wert, ist es damit erledigt.
        Some(if formats[1] != 0 { second + 1 } else { second })
    }
    /// Geschwungene Schrift: Das Ende des einen trifft den Anfang des nächsten.
    fn join(&mut self, lookup: &Lookup, part: &[u8], i: usize) -> Option<usize> {
        let second = self.next(lookup, i)?;
        let places = [(i, 8), (second, 6)].map(|(i, side)| {
            let index = covered(at(part, 2), self.line[i].glyph).filter(|&index| index < u16_at(part, 4));
            index.and_then(|index| anchor(at(part, side + 4 * index)))
        });
        let [Some(out), Some(into)] = places else { return None };
        if self.leftward {
            self.line[i].step -= out[0];
            self.line[i].offset[0] -= out[0];
            self.line[second].step = into[0];
        } else {
            self.line[i].step = out[0] + self.line[i].offset[0];
            self.line[second].step -= into[0];
            self.line[second].offset[0] -= into[0];
        }
        self.line[second].offset[1] = self.line[i].offset[1] + out[1] - into[1];
        Some(second)
    }
    /// Setzt einen Akzent auf ein Zeichen, auf einen Teil einer Ligatur oder auf einen anderen Akzent.
    fn mark(&mut self, lookup: &Lookup, part: &[u8], i: usize) -> Option<usize> {
        let index = covered(at(part, 2), self.line[i].glyph)?;
        let base = if lookup.kind == 6 {
            self.before(lookup, i).filter(|&at| class(self.classes, self.line[at].glyph) == MARK)?
        } else {
            (0..i).rev().find(|&at| class(self.classes, self.line[at].glyph) != MARK)?
        };
        let row = covered(at(part, 4), self.line[base].glyph)?;
        let (classes, marks, bases) = (u16_at(part, 6), at(part, 8), at(part, 10));
        if index >= u16_at(marks, 0) || row >= u16_at(bases, 0) {
            return None;
        }
        let kind = u16_at(marks, 2 + 4 * index);
        let own = anchor(at(marks, 4 + 4 * index))?;
        if kind >= classes {
            return None;
        }
        let target = if lookup.kind == 5 {
            let pieces = at(bases, 2 + 2 * row);
            let piece = usize::from(self.line[i].part).min(u16_at(pieces, 0).checked_sub(1)?);
            anchor(at(pieces, 2 + 2 * (piece * classes + kind)))?
        } else {
            anchor(at(bases, 2 + 2 * (row * classes + kind)))?
        };
        self.line[i].offset = [target[0] - own[0], target[1] - own[1]];
        self.line[i].base = (i - base).min(0xffff) as u16;
        Some(i + 1)
    }
}
fn anchor(table: &[u8]) -> Option<[i32; 2]> {
    matches!(u16_at(table, 0), 1..=3).then(|| [2, 4].map(|at| i16_at(table, at)))
}

/// Die Nummern der Regeln für Schriftart und Sprache, jede mit dem Namen ihrer Eigenschaft
fn lookups(table: &[u8], script: &[u8; 4], language: &[u8; 4], mut wants: impl FnMut(&[u8; 4], bool, usize)) {
    let (scripts, features) = (at(table, 4), at(table, 6));
    let entry = |list: &[u8], start: usize, name: &[u8; 4]| {
        let count = u16_at(list, start - 2).min(list.len() / 6);
        (0..count).find(|k| from(list, start + 6 * k).starts_with(name)).map(|k| u16_at(list, start + 4 + 6 * k)).filter(|&at| at != 0)
    };
    let own = [script, b"DFLT", b"latn"].into_iter().find_map(|name| entry(scripts, 2, name));
    let Some(own) = own.map(|start| from(scripts, start)) else { return };
    let system = match entry(own, 4, language) {
        Some(start) => from(own, start),
        None => at(own, 0),
    };
    let always = u16_at(system, 2);
    let count = u16_at(system, 4).min(system.len() / 2);
    let all = (0..count).map(|k| (u16_at(system, 6 + 2 * k), false)).chain((!system.is_empty() && always != NOWHERE).then_some((always, true)));
    for (number, is_needed) in all {
        if number >= u16_at(features, 0) {
            continue;
        }
        let entry = from(features, 2 + 6 * number);
        let Some(name) = entry.first_chunk::<4>() else { continue };
        let feature = at(features, 2 + 6 * number + 4);
        for k in 0..u16_at(feature, 2).min(feature.len() / 2) {
            wants(name, is_needed, u16_at(feature, 4 + 2 * k));
        }
    }
}
/// Ohne besonderen Wunsch ist das eingeschaltet.
const USUAL: [&[u8; 4]; 12] = [b"ccmp", b"locl", b"rlig", b"liga", b"clig", b"calt", b"rclt", b"kern", b"mark", b"mkmk", b"dist", b"curs"];

fn all(font: &Font, line: &mut Vec<Glyph>, is_place: bool, leftward: bool, script: &[u8; 4], language: &[u8; 4], features: &[Feature]) {
    let mut work = Work::new(font, is_place, line, leftward);
    // Jede Regel gilt einmal, in der Reihenfolge der Tabelle, für alle Eigenschaften zusammen, die sie nennen.
    let mut found: Vec<(usize, [u8; 4], bool)> = Vec::new();
    lookups(work.table, script, language, |name, is_needed, number| {
        let is_wanted = is_needed || USUAL.contains(&name) || name == if leftward { b"rtlm" } else { b"ltrm" } || features.iter().any(|one| one.name == *name);
        if is_wanted && found.len() < 4096 && !found.contains(&(number, *name, is_needed)) {
            found.push((number, *name, is_needed));
        }
    });
    found.sort_by_key(|one| one.0);
    for same in found.chunk_by(|a, b| a.0 == b.0) {
        work.run(same[0].0, |place| {
            same.iter().map(|(_, name, is_needed)| {
                let own = features.iter().rev().find(|one| one.name == *name && (one.from..one.to).contains(&place));
                match own {
                    _ if *is_needed => 1,
                    Some(own) => own.value,
                    None => (USUAL.contains(&name) || matches!(name, b"rtlm" | b"ltrm")).into(),
                }
            }).max().unwrap_or(0)
        });
    }
}
/// Ersetzt Zeichen durch Ligaturen, andere Formen und Teile.
pub fn replace(font: &Font, line: &mut Vec<Glyph>, leftward: bool, script: &[u8; 4], language: &[u8; 4], features: &[Feature]) {
    all(font, line, false, leftward, script, language, features);
}
/// Füllt Schritt und Versatz. Akzente haben danach keinen Schritt und sitzen über oder unter ihrem Zeichen. Geschrieben wird immer von links gedacht,
/// auch bei `leftward`.
/// `wider` macht jedes sichtbare Zeichen breiter, für nachgemachtes Fett.
pub fn place(font: &Font, line: &mut Vec<Glyph>, wider: i32, leftward: bool, script: &[u8; 4], language: &[u8; 4], features: &[Feature]) {
    for one in line.iter_mut() {
        (one.step, one.offset, one.base) = (font.step(one.glyph).0.into(), [0; 2], 0);
    }
    all(font, line, true, leftward, script, language, features);
    if wider != 0 {
        line.iter_mut().filter(|one| font.bounds(one.glyph).is_some() && !is_mark(font, one.glyph)).for_each(|one| one.step += wider);
    }
    for i in 0..line.len() {
        let base = usize::from(line[i].base);
        if base == 0 || base > i {
            continue;
        }
        // Der Versatz zählt ab dem Akzent selbst, die Schritte bis dahin müssen also wieder weg.
        let between: i32 = if leftward { line[i - base + 1..=i].iter().map(|one| one.step).sum() } else { -line[i - base..i].iter().map(|one| one.step).sum::<i32>() };
        let from = line[i - base].offset;
        let own = &mut line[i];
        own.offset = [own.offset[0] + from[0] + between, own.offset[1] + from[1]];
        own.step = 0;
    }
}
/// Ist das ein Akzent, der keinen eigenen Platz braucht?
pub fn is_mark(font: &Font, glyph: u16) -> bool {
    class(at(font.table(b"GDEF").unwrap_or_default(), 4), glyph) == MARK
}
/// Was die Schrift für diese Schriftart und Sprache kann
pub fn names(font: &Font, script: &[u8; 4], language: &[u8; 4]) -> Vec<[u8; 4]> {
    let mut all = Vec::new();
    for table in [b"GSUB", b"GPOS"] {
        lookups(font.table(table).unwrap_or_default(), script, language, |name, _, _| if !all.contains(name) { all.push(*name) });
    }
    all
}
