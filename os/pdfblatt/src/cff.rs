// SPDX-License-Identifier: GPL-2.0-or-later
//! Schriften im knappen Format von Adobe (CFF) mit Umrissen in Type 2. Die meisten PDF-Dateien aus Satzprogrammen und Office enthalten sie.
use crate::{glyph::{Outline, Walker}, math::Matrix, names};
use alloc::{collections::BTreeMap, string::String, vec::Vec};

/// Eine Liste von Stücken, gespeichert als ihre Anfänge
#[derive(Clone, Default)]
struct Index(Vec<(usize, usize)>);
#[derive(Clone, Default)]
struct Private {
    subrs: Index,
}
pub struct Cff {
    data: Vec<u8>,
    glyphs: Index,
    global: Index,
    privates: Vec<(Private, Matrix)>,
    /// Welches davon zu welchem Zeichen gehört
    select: Vec<u8>,
    /// Zu jedem Umriss seine Nummer im Zeichenvorrat, bei einfachen Schriften die seines Namens
    charset: Vec<u16>,
    names: BTreeMap<String, u16>,
    codes: Vec<u16>,
    pub is_cid: bool,
    pub matrix: Matrix,
}
fn number(data: &[u8], at: usize, size: usize) -> Option<usize> {
    Some(data.get(at..at.checked_add(size)?)?.iter().fold(0, |all, &byte| all << 8 | usize::from(byte)))
}
/// Liefert auch die Stelle dahinter.
fn index(data: &[u8], at: usize) -> Option<(Index, usize)> {
    let count = number(data, at, 2)?;
    if count == 0 {
        return Some((Index::default(), at + 2));
    }
    let size = number(data, at + 2, 1).filter(|size| (1..=4).contains(size))?;
    let base = at + 2 + (count + 1) * size;
    let places: Vec<usize> = (0..=count).map(|i| number(data, at + 3 + i * size, size).map(|place| base + place)).collect::<Option<_>>()?;
    let end = *places.last()?;
    Some((Index(places.windows(2).map(|two| (two[0], two[1].max(two[0]).min(data.len()))).collect()), end))
}
/// Ein Verzeichnis: zu jedem Befehl die Zahlen davor. Zwei Bytes lange beginnen bei 1200.
fn dict(data: &[u8]) -> BTreeMap<u16, Vec<f32>> {
    let (mut out, mut stack, mut at) = (BTreeMap::new(), Vec::new(), 0);
    while let Some(&first) = data.get(at) {
        at += 1;
        let next = |i: usize| f32::from(data.get(at + i).copied().unwrap_or(0));
        match first {
            12 => {
                out.insert(1200 + u16::from(data.get(at).copied().unwrap_or(0)), core::mem::take(&mut stack));
                at += 1;
            }
            0..=21 => _ = out.insert(first.into(), core::mem::take(&mut stack)),
            28 => {
                stack.push(f32::from(number(data, at, 2).unwrap_or(0) as u16 as i16));
                at += 2;
            }
            29 => {
                stack.push(number(data, at, 4).unwrap_or(0) as u32 as i32 as f32);
                at += 4;
            }
            30 => {
                let mut text = String::new();
                'number: while let Some(&byte) = data.get(at) {
                    at += 1;
                    for half in [byte >> 4, byte & 15] {
                        match half {
                            0..=9 => text.push((b'0' + half) as char),
                            10 => text.push('.'),
                            11 => text.push('e'),
                            12 => text.push_str("e-"),
                            14 => text.push('-'),
                            _ => break 'number,
                        }
                    }
                }
                stack.push(text.parse().unwrap_or(0.0));
            }
            32..=246 => stack.push(f32::from(first) - 139.0),
            247..=250 => {
                stack.push((f32::from(first) - 247.0) * 256.0 + next(0) + 108.0);
                at += 1;
            }
            251..=254 => {
                stack.push(-(f32::from(first) - 251.0) * 256.0 - next(0) - 108.0);
                at += 1;
            }
            _ => {}
        }
        stack.truncate(64);
    }
    out
}
impl Cff {
    pub fn open(data: Vec<u8>) -> Option<Cff> {
        let all = &data[..];
        let (_, at) = index(all, number(all, 2, 1)?)?;
        let (tops, at) = index(all, at)?;
        let (strings, at) = index(all, at)?;
        let (global, _) = index(all, at)?;
        let &(from, to) = tops.0.first()?;
        let top = dict(all.get(from..to)?);
        let place = |dict: &BTreeMap<u16, Vec<f32>>, what: u16| dict.get(&what).and_then(|all| all.first()).map(|&at| at as usize);
        let matrix = |dict: &BTreeMap<u16, Vec<f32>>| dict.get(&1207).and_then(|all| Matrix::of(all));
        let (glyphs, _) = index(all, place(&top, 17)?)?;
        let private = |dict_: &BTreeMap<u16, Vec<f32>>| -> Private {
            let Some(&[size, at]) = dict_.get(&18).map(Vec::as_slice) else { return Private::default() };
            let (size, at) = (size as usize, at as usize);
            let own = dict(all.get(at..at.saturating_add(size)).unwrap_or(&[]));
            let subrs = place(&own, 19).and_then(|to| index(all, at + to)).map(|found| found.0).unwrap_or_default();
            Private { subrs }
        };
        let is_cid = top.contains_key(&1230);
        let count = glyphs.0.len();
        let mut charset: Vec<u16> = alloc::vec![0];
        match place(&top, 15).unwrap_or(0) {
            // Bei den drei festen Listen ist die erste einfach der Reihe nach. Die anderen kommen fast nie vor.
            0..=2 => charset.extend(1..count.clamp(1, 65535) as u16),
            at => {
                let kind = number(all, at, 1)?;
                let mut at = at + 1;
                while charset.len() < count {
                    let Some(first) = number(all, at, 2) else { break };
                    let more = match kind { 0 => 0, 1 => number(all, at + 2, 1)?, _ => number(all, at + 2, 2)? };
                    at += 2 + kind.min(2);
                    charset.extend((first..=first + more).take(count - charset.len()).map(|one| one as u16));
                }
            }
        }
        let mut select = Vec::new();
        let mut privates = Vec::new();
        if is_cid {
            let (list, _) = index(all, place(&top, 1236)?)?;
            for &(from, to) in &list.0 {
                let own = dict(all.get(from..to)?);
                privates.push((private(&own), matrix(&own).unwrap_or(Matrix::ONE)));
            }
            let at = place(&top, 1237)?;
            match number(all, at, 1)? {
                0 => select = all.get(at + 1..at + 1 + count)?.to_vec(),
                _ => {
                    let ranges = number(all, at + 1, 2)?;
                    for i in 0..ranges {
                        let (which, end) = (number(all, at + 5 + 3 * i, 1)?, number(all, at + 6 + 3 * i, 2)?);
                        select.resize(end.clamp(select.len(), count.max(select.len())), which as u8);
                    }
                }
            }
        } else {
            privates.push((private(&top), Matrix::ONE));
        }
        // Steht nur bei den Teilen eine Matrix, gilt die allein.
        let own = matrix(&top);
        let whole = own.unwrap_or(if is_cid && privates.iter().any(|one| one.1 != Matrix::ONE) { Matrix::ONE } else { Matrix([0.001, 0.0, 0.0, 0.001, 0.0, 0.0]) });
        let (mut known, mut codes) = (BTreeMap::new(), alloc::vec![0u16; 256]);
        if !is_cid {
            for (glyph, &name) in charset.iter().enumerate() {
                let text = match usize::from(name).checked_sub(names::CFF_COUNT) {
                    None => names::cff(name).into(),
                    Some(at) => strings.0.get(at).and_then(|&(from, to)| all.get(from..to)).map(|text| text.iter().map(|&c| c as char).collect()).unwrap_or_default(),
                };
                known.entry(text).or_insert(glyph as u16);
            }
            match place(&top, 16).unwrap_or(0) {
                0 | 1 => for (code, name) in names::encoding(names::STANDARD).enumerate() {
                    codes[code] = known.get(name).copied().unwrap_or(0);
                },
                at => {
                    let kind = number(all, at, 1)?;
                    let count = number(all, at + 1, 1)?;
                    let mut glyph = 1;
                    for i in 0..count {
                        if kind & 127 == 0 {
                            codes[number(all, at + 2 + i, 1)?] = glyph;
                            glyph += 1;
                        } else {
                            let (first, more) = (number(all, at + 2 + 2 * i, 1)?, number(all, at + 3 + 2 * i, 1)?);
                            for code in first..=first + more {
                                if code < 256 {
                                    codes[code] = glyph;
                                }
                                glyph += 1;
                            }
                        }
                    }
                    if kind & 128 != 0 {
                        let at = at + 2 + if kind & 127 == 0 { count } else { 2 * count };
                        for i in 0..number(all, at, 1)? {
                            let (code, name) = (number(all, at + 1 + 3 * i, 1)?, number(all, at + 2 + 3 * i, 2)?);
                            codes[code] = charset.iter().position(|&one| usize::from(one) == name).unwrap_or(0) as u16;
                        }
                    }
                }
            }
        }
        Some(Cff { glyphs, global, privates, select, charset, names: known, codes, is_cid, matrix: whole, data })
    }
    pub fn named(&self, name: &str) -> Option<u16> {
        self.names.get(name).copied()
    }
    /// Was die Schrift selbst für dieses Zeichen vorsieht
    pub fn coded(&self, code: u8) -> u16 {
        self.codes[usize::from(code)]
    }
    pub fn of_cid(&self, cid: u32) -> u16 {
        if !self.is_cid {
            return cid.min(65535) as u16;
        }
        self.charset.iter().position(|&one| u32::from(one) == cid).unwrap_or(0) as u16
    }
    /// Der Umriss in Einheiten der Schrift, bei zusammengesetzten Schriften schon mit deren eigener Matrix
    pub fn outline(&self, glyph: u16) -> Outline {
        let which = usize::from(self.select.get(usize::from(glyph)).copied().unwrap_or(0));
        let Some((private, matrix)) = self.privates.get(which) else { return Outline::default() };
        let mut run = Run { font: self, private, walker: Walker::default(), stack: Vec::new(), stems: 0, first: true, steps: 0, store: [0.0; 32] };
        if let Some(&(from, to)) = self.glyphs.0.get(usize::from(glyph)) {
            run.go(self.data.get(from..to).unwrap_or(&[]), 0);
        }
        run.walker.close();
        let mut out = run.walker.out;
        if *matrix != Matrix::ONE {
            out.change(matrix);
        }
        out
    }
}
struct Run<'a> {
    font: &'a Cff,
    private: &'a Private,
    walker: Walker,
    stack: Vec<f32>,
    stems: usize,
    /// Vor dem ersten Befehl kann noch die Breite stehen.
    first: bool,
    steps: u32,
    store: [f32; 32],
}
impl Run<'_> {
    /// Nimmt die Breite weg, wenn mehr Zahlen da sind als nötig.
    fn width(&mut self, extra: bool) {
        if core::mem::take(&mut self.first) && extra && !self.stack.is_empty() {
            self.stack.remove(0);
        }
    }
    fn sub(&self, index: &Index, number: f32) -> Option<(usize, usize)> {
        let count = index.0.len();
        let shift = if count < 1240 { 107 } else if count < 33900 { 1131 } else { 32768 };
        index.0.get(usize::try_from(number as i32 + shift).ok()?).copied()
    }
    /// `true`: Das Zeichen ist fertig.
    fn go(&mut self, code: &[u8], deep: u32) -> bool {
        let mut at = 0;
        while let Some(&op) = code.get(at) {
            at += 1;
            self.steps += 1;
            if self.steps > 200_000 {
                return true;
            }
            let byte = |i: usize| f32::from(code.get(at + i).copied().unwrap_or(0));
            match op {
                28 => {
                    self.stack.push(f32::from(number(code, at, 2).unwrap_or(0) as u16 as i16));
                    at += 2;
                }
                32..=246 => self.stack.push(f32::from(op) - 139.0),
                247..=250 => {
                    self.stack.push((f32::from(op) - 247.0) * 256.0 + byte(0) + 108.0);
                    at += 1;
                }
                251..=254 => {
                    self.stack.push(-(f32::from(op) - 251.0) * 256.0 - byte(0) - 108.0);
                    at += 1;
                }
                255 => {
                    self.stack.push(number(code, at, 4).unwrap_or(0) as u32 as i32 as f32 / 65536.0);
                    at += 4;
                }
                1 | 3 | 18 | 23 => {
                    self.width(self.stack.len() % 2 == 1);
                    self.stems += self.stack.len() / 2;
                    self.stack.clear();
                }
                19 | 20 => {
                    self.width(self.stack.len() % 2 == 1);
                    self.stems += self.stack.len() / 2;
                    self.stack.clear();
                    at += self.stems.div_ceil(8);
                }
                21 | 22 | 4 => {
                    self.width(self.stack.len() > if op == 21 { 2 } else { 1 });
                    let one = |i: usize| self.stack.get(i).copied().unwrap_or(0.0);
                    let (x, y) = match op { 21 => (one(0), one(1)), 22 => (one(0), 0.0), _ => (0.0, one(0)) };
                    self.walker.go(x, y);
                    self.stack.clear();
                }
                5 => self.stack.drain(..).as_slice().chunks_exact(2).for_each(|two| self.walker.line(two[0], two[1])),
                6 | 7 => {
                    let mut flat = op == 6;
                    for one in core::mem::take(&mut self.stack) {
                        if flat { self.walker.line(one, 0.0) } else { self.walker.line(0.0, one) }
                        flat = !flat;
                    }
                }
                8 | 24 | 25 => {
                    let all = core::mem::take(&mut self.stack);
                    // 24: am Ende eine Linie, 25: erst Linien, am Ende eine Kurve
                    let (lines, rest) = all.split_at(if op == 25 { all.len().saturating_sub(6) } else { 0 });
                    lines.chunks_exact(2).for_each(|two| self.walker.line(two[0], two[1]));
                    let mut six = rest.chunks_exact(6);
                    for one in &mut six {
                        self.walker.curve([one[0], one[1], one[2], one[3], one[4], one[5]]);
                    }
                    if let (24, &[x, y, ..]) = (op, six.remainder()) {
                        self.walker.line(x, y);
                    }
                }
                26 | 27 => {
                    let all = core::mem::take(&mut self.stack);
                    let (mut aside, rest) = if all.len() % 4 == 1 { (all[0], &all[1..]) } else { (0.0, &all[..]) };
                    for one in rest.chunks_exact(4) {
                        let aside = core::mem::take(&mut aside);
                        self.walker.curve(if op == 26 { [aside, one[0], one[1], one[2], 0.0, one[3]] } else { [one[0], aside, one[1], one[2], one[3], 0.0] });
                    }
                }
                30 | 31 => {
                    let all = core::mem::take(&mut self.stack);
                    let mut flat = op == 31;
                    let count = all.len() / 4;
                    for (i, one) in all.chunks_exact(4).enumerate() {
                        let last = if i + 1 == count && all.len() % 4 == 1 { all[all.len() - 1] } else { 0.0 };
                        self.walker.curve(if flat { [one[0], 0.0, one[1], one[2], last, one[3]] } else { [0.0, one[0], one[1], one[2], one[3], last] });
                        flat = !flat;
                    }
                }
                10 | 29 => {
                    let Some(which) = self.stack.pop() else { return true };
                    let found = self.sub(if op == 10 { &self.private.subrs } else { &self.font.global }, which);
                    let font = self.font;
                    if let Some(part) = found.filter(|_| deep < 12).and_then(|(from, to)| font.data.get(from..to)) {
                        if self.go(part, deep + 1) {
                            return true;
                        }
                    }
                }
                11 => return false,
                14 => {
                    self.width(matches!(self.stack.len(), 1 | 5));
                    // Alt: ein Buchstabe und sein Akzent
                    if let (&[x, y, base, accent], true) = (&self.stack[..], deep < 12) {
                        self.stack.clear();
                        self.walker.close();
                        for (code, at) in [(base, (0.0, 0.0)), (accent, (x, y))] {
                            let name = names::encoding(names::STANDARD).nth(code as usize).unwrap_or("");
                            let mut part = self.font.named(name).filter(|_| deep == 0).map(|glyph| {
                                let mut run = Run { font: self.font, private: self.private, walker: Walker::default(), stack: Vec::new(), stems: 0, first: true, steps: self.steps, store: [0.0; 32] };
                                let (from, to) = self.font.glyphs.0[usize::from(glyph)];
                                run.go(self.font.data.get(from..to).unwrap_or(&[]), 11);
                                run.walker.close();
                                run.walker.out
                            }).unwrap_or_default();
                            part.change(&Matrix([1.0, 0.0, 0.0, 1.0, at.0, at.1]));
                            self.walker.out.0.extend(part.0);
                        }
                    }
                    return true;
                }
                12 => {
                    let op = code.get(at).copied().unwrap_or(0);
                    at += 1;
                    self.more(op);
                }
                _ => self.stack.clear(),
            }
            self.stack.truncate(96);
        }
        false
    }
    fn more(&mut self, op: u8) {
        if let 34..=37 = op {
            let all = core::mem::take(&mut self.stack);
            let one = |i: usize| all.get(i).copied().unwrap_or(0.0);
            let six = |from: usize| core::array::from_fn(|i| one(from + i));
            let (first, second): ([f32; 6], [f32; 6]) = match op {
                34 => ([one(0), 0.0, one(1), one(2), one(3), 0.0], [one(4), 0.0, one(5), -one(2), one(6), 0.0]),
                35 => (six(0), six(6)),
                36 => ([one(0), one(1), one(2), one(3), one(4), 0.0], [one(5), 0.0, one(6), one(7), one(8), -(one(1) + one(3) + one(7))]),
                _ => {
                    let (x, y) = ([0, 2, 4, 6, 8].map(one).iter().sum::<f32>(), [1, 3, 5, 7, 9].map(one).iter().sum::<f32>());
                    let end = if x.abs() > y.abs() { (one(10), -y) } else { (-x, one(10)) };
                    (six(0), [one(6), one(7), one(8), one(9), end.0, end.1])
                }
            };
            self.walker.curve(first);
            self.walker.curve(second);
            return;
        }
        let mut pop = || self.stack.pop().unwrap_or(0.0);
        let value = match op {
            9 => pop().abs(),
            10 => pop() + pop(),
            11 => {
                let b = pop();
                pop() - b
            }
            12 => {
                let b = pop();
                if b == 0.0 { 0.0 } else { pop() / b }
            }
            14 => -pop(),
            18 => {
                pop();
                return;
            }
            20 => {
                let (at, value) = (pop(), pop());
                if let Some(to) = self.store.get_mut(at as usize) {
                    *to = value;
                }
                return;
            }
            21 => {
                let at = pop();
                self.store.get(at as usize).copied().unwrap_or(0.0)
            }
            22 => {
                let (d, c, b, a) = (pop(), pop(), pop(), pop());
                if c <= d { a } else { b }
            }
            24 => pop() * pop(),
            26 => crate::math::sqrt(pop()),
            27 => {
                let a = pop();
                self.stack.push(a);
                a
            }
            28 => {
                let (b, a) = (pop(), pop());
                self.stack.push(b);
                a
            }
            _ => return,
        };
        self.stack.push(value);
    }
}
