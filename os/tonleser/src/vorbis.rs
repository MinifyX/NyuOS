// SPDX-License-Identifier: GPL-2.0-or-later
//! Liest Vorbis I nach der Beschreibung von Xiph.Org. Die alte erste Art der Hüllkurve („floor 0“) schreibt seit 2002 kein Programm
//! mehr, solche Dateien bleiben zu.
use crate::{math, ogg::Codec, turn::Turn, Pair};
use alloc::{vec, vec::Vec};

struct Bits<'a> {
    bytes: &'a [u8],
    at: usize,
}
impl Bits<'_> {
    fn look(&self) -> u32 {
        let mut all = [0u8; 8];
        let from = self.bytes.get(self.at / 8..).unwrap_or(&[]);
        let count = from.len().min(8);
        all[..count].copy_from_slice(&from[..count]);
        (u64::from_le_bytes(all) >> (self.at % 8)) as u32
    }
    /// `None` hinter dem Ende
    fn take(&mut self, count: u32) -> Option<u32> {
        let value = if count == 0 { 0 } else { self.look() & (u32::MAX >> (32 - count)) };
        self.at += count as usize;
        (self.at <= 8 * self.bytes.len()).then_some(value)
    }
    fn index(&mut self, count: u32) -> Option<usize> {
        self.take(count).map(|value| value as usize)
    }
    fn yes(&mut self) -> Option<bool> {
        self.take(1).map(|bit| bit != 0)
    }
}
/// So viele Bits braucht die Zahl.
fn bits(value: usize) -> u32 {
    usize::BITS - value.leading_zeros()
}
const FAST: u32 = 10;
struct Book {
    wide: usize,
    /// Kurze Codes direkt: Länge und Eintrag
    fast: Vec<(u8, u32)>,
    /// Lange der Reihe nach: Code von oben, Länge, Eintrag
    slow: Vec<(u32, u8, u32)>,
    /// Zu jedem Eintrag so viele Werte, wie `wide` sagt; leer, wenn er nur eine Zahl ist
    values: Vec<f32>,
}
impl Book {
    fn read(from: &mut Bits) -> Option<Book> {
        if from.take(24)? != 0x56_4342 {
            return None;
        }
        let (wide, count) = (from.index(16)?, from.index(24)?);
        if count > 1 << 18 || wide == 0 {
            return None;
        }
        let mut sizes = Vec::new();
        if from.yes()? {
            let mut size = from.take(5)? as u8 + 1;
            while sizes.len() < count {
                let own = from.index(bits(count - sizes.len()))?;
                if size > 32 || own > count - sizes.len() {
                    return None;
                }
                sizes.resize(sizes.len() + own, size);
                size += 1;
            }
        } else {
            let gaps = from.yes()?;
            for _ in 0..count {
                sizes.push(if !gaps || from.yes()? { from.take(5)? as u8 + 1 } else { 0 });
            }
        }
        let mut slow = Vec::new();
        // Jeder Eintrag bekommt den kleinsten Code, der noch frei ist.
        let mut free = [0u32; 33];
        let mut first = true;
        for (entry, &size) in sizes.iter().enumerate().filter(|one| *one.1 > 0) {
            let size = usize::from(size);
            let code;
            if core::mem::take(&mut first) {
                code = 0;
                (1..=size).for_each(|at| free[at] = 1 << (32 - at));
            } else {
                let from = (1..=size).rev().find(|&at| free[at] != 0)?;
                code = core::mem::take(&mut free[from]);
                (from + 1..=size).for_each(|at| free[at] = code + (1 << (32 - at)));
            }
            slow.push((code, size as u8, entry as u32));
        }
        if let [(_, size, _)] = &mut slow[..] {
            // Ein einziger Eintrag gilt für beide Bits.
            *size = 0;
        }
        slow.sort_unstable();
        let mut fast = vec![(0, 0); 1 << FAST];
        for &(code, size, entry) in slow.iter().filter(|one| u32::from(one.1) <= FAST) {
            let (start, step) = (code.reverse_bits() as usize, 1usize << size);
            (start..1 << FAST).step_by(step).for_each(|at| fast[at] = (size.max(1), entry));
        }
        let mut values = Vec::new();
        let kind = from.take(4)?;
        if kind > 2 {
            return None;
        }
        if kind > 0 {
            let real = |all: u32| {
                let value = f64::from(all & 0x1f_ffff) * math::exp((f64::from(all >> 21 & 0x3ff) - 788.0) * core::f64::consts::LN_2);
                (if all >> 31 != 0 { -value } else { value }) as f32
            };
            let (least, step) = (real(from.take(32)?), real(from.take(32)?));
            let (fine, chained) = (from.take(4)? + 1, from.yes()?);
            if count.checked_mul(wide)? > 1 << 22 {
                return None;
            }
            let own = if kind == 2 { count * wide } else {
                let fits = |base: usize| (0..wide).try_fold(1usize, |all, _| all.checked_mul(base).filter(|&all| all <= count)).is_some();
                (1..=count).take_while(|&base| fits(base)).last().unwrap_or(0)
            };
            let mut parts = Vec::new();
            for _ in 0..own {
                parts.push(from.take(fine)? as f32);
            }
            values.reserve(count * wide);
            for entry in 0..count {
                let (mut last, mut each) = (0.0, entry);
                for i in 0..wide {
                    let part = if kind == 2 { parts[entry * wide + i] } else {
                        let part = parts[each % own];
                        each /= own;
                        part
                    };
                    let value = part * step + least + last;
                    if chained {
                        last = value;
                    }
                    values.push(value);
                }
            }
        }
        Some(Book { wide, fast, slow, values })
    }
    fn entry(&self, from: &mut Bits) -> Option<usize> {
        let look = from.look();
        let (size, entry) = self.fast[(look & ((1 << FAST) - 1)) as usize];
        if size > 0 {
            from.take(size.into())?;
            return Some(entry as usize);
        }
        let turned = look.reverse_bits();
        let &(code, size, entry) = self.slow.get(self.slow.partition_point(|one| one.0 <= turned).checked_sub(1)?)?;
        if size == 0 || (turned ^ code) >> (32 - size) != 0 {
            return None;
        }
        from.take(size.into())?;
        Some(entry as usize)
    }
    fn values(&self, from: &mut Bits) -> Option<&[f32]> {
        let entry = self.entry(from)?;
        self.values.get(entry * self.wide..(entry + 1) * self.wide)
    }
}
struct Class {
    wide: usize,
    deep: u32,
    main: usize,
    books: Vec<Option<usize>>,
}
struct Floor {
    parts: Vec<usize>,
    classes: Vec<Class>,
    times: usize,
    places: Vec<usize>,
    /// Reihenfolge nach der Stelle
    order: Vec<usize>,
    /// Der nächste links und rechts, der schon bekannt ist
    beside: Vec<(usize, usize)>,
}
struct Rest {
    kind: u32,
    from: usize,
    until: usize,
    wide: usize,
    main: usize,
    books: Vec<[Option<usize>; 8]>,
}
struct Map {
    pairs: Vec<(usize, usize)>,
    which: Vec<usize>,
    parts: Vec<(usize, usize)>,
}
pub(crate) struct Vorbis {
    channels: usize,
    rate: u32,
    sizes: [usize; 2],
    books: Vec<Book>,
    floors: Vec<Floor>,
    rests: Vec<Rest>,
    maps: Vec<Map>,
    modes: Vec<(bool, usize)>,
    turns: [Turn; 2],
    windows: [Vec<f32>; 2],
    loud: Vec<f32>,
    /// Zweite Hälfte des letzten Blocks je Kanal
    kept: Vec<Vec<f32>>,
}
impl Vorbis {
    pub fn about(&self) -> (u32, usize) {
        (self.rate, self.channels)
    }
    pub fn new(head: &[u8], setup: &[u8]) -> Option<Vorbis> {
        let head = head.strip_prefix(b"\x01vorbis\0\0\0\0")?;
        let (channels, rate) = (usize::from(*head.first()?), u32::from_le_bytes(head.get(1..5)?.try_into().ok()?));
        let both = *head.get(17)?;
        let (small, large) = (both & 15, both >> 4);
        if !(1..=8).contains(&channels) || !(4000..=192_000).contains(&rate) || small < 6 || large > 13 || small > large {
            return None;
        }
        let sizes = [1usize << small, 1 << large];
        let mut from = Bits { bytes: setup.strip_prefix(b"\x05vorbis")?, at: 0 };
        let mut books = Vec::new();
        for _ in 0..=from.take(8)? {
            books.push(Book::read(&mut from)?);
        }
        for _ in 0..=from.take(6)? {
            if from.take(16)? != 0 {
                return None;
            }
        }
        let book = |own: usize| (own < books.len()).then_some(own);
        let mut floors = Vec::new();
        for _ in 0..=from.take(6)? {
            floors.push(floor(&mut from, &book)?);
        }
        let mut rests = Vec::new();
        for _ in 0..=from.take(6)? {
            let kind = from.take(16)?;
            let (begin, until, wide, count) = (from.index(24)?, from.index(24)?, from.index(24)? + 1, from.index(6)? + 1);
            let main = book(from.index(8)?)?;
            let mut steps = Vec::new();
            for _ in 0..count {
                let low = from.take(3)?;
                steps.push(low | if from.yes()? { from.take(5)? << 3 } else { 0 });
            }
            let mut own = Vec::new();
            for steps in steps {
                let mut all = [None; 8];
                for (i, one) in all.iter_mut().enumerate() {
                    if steps >> i & 1 != 0 {
                        *one = Some(from.index(8)?).filter(|&at| books.get(at).is_some_and(|book| !book.values.is_empty()));
                        (*one)?;
                    }
                }
                own.push(all);
            }
            if kind > 2 || begin > until {
                return None;
            }
            rests.push(Rest { kind, from: begin, until, wide, main, books: own });
        }
        let mut maps = Vec::new();
        for _ in 0..=from.take(6)? {
            if from.take(16)? != 0 {
                return None;
            }
            let count = if from.yes()? { from.index(4)? + 1 } else { 1 };
            let mut pairs = Vec::new();
            if from.yes()? {
                for _ in 0..=from.take(8)? {
                    let wide = bits(channels - 1);
                    let pair = (from.index(wide)?, from.index(wide)?);
                    if pair.0 == pair.1 || pair.0.max(pair.1) >= channels {
                        return None;
                    }
                    pairs.push(pair);
                }
            }
            if from.take(2)? != 0 {
                return None;
            }
            let mut which = vec![0; channels];
            if count > 1 {
                for one in &mut which {
                    *one = Some(from.index(4)?).filter(|&one| one < count)?;
                }
            }
            let mut parts = Vec::new();
            for _ in 0..count {
                from.take(8)?;
                let part = (from.index(8)?, from.index(8)?);
                if part.0 >= floors.len() || part.1 >= rests.len() {
                    return None;
                }
                parts.push(part);
            }
            maps.push(Map { pairs, which, parts });
        }
        let mut modes = Vec::new();
        for _ in 0..=from.take(6)? {
            let long = from.yes()?;
            let (window, kind, map) = (from.take(16)?, from.take(16)?, from.index(8)?);
            if window != 0 || kind != 0 || map >= maps.len() {
                return None;
            }
            modes.push((long, map));
        }
        if !from.yes()? {
            return None;
        }
        // Die steigende Hälfte des Fensters
        let windows = sizes.map(|size| (0..size / 2).map(|i| {
            let inner = math::sin(math::PI * (i as f64 + 0.5) / size as f64);
            math::sin(math::PI / 2.0 * inner * inner) as f32
        }).collect());
        Some(Vorbis { channels, rate, sizes, books, floors, rests, maps, modes, turns: sizes.map(|size| Turn::new(size / 2)), windows,
            loud: (0..256).map(|i| math::exp((f64::from(i) - 255.0) * 0.546_875 / 20.0 * core::f64::consts::LN_10) as f32).collect(), kept: vec![Vec::new(); channels] })
    }
    /// `None`: Das Paket taugt nichts.
    fn block(&mut self, data: &[u8], out: &mut Vec<Pair>) -> Option<()> {
        let mut from = Bits { bytes: data, at: 0 };
        if from.yes()? {
            return None;
        }
        let &(long, map) = self.modes.get(from.index(bits(self.modes.len() - 1))?)?;
        if long {
            // Nachbarn, die ergeben sich auch von selbst
            from.take(2)?;
        }
        let half = self.sizes[usize::from(long)] / 2;
        let map = &self.maps[map];
        let mut lines = vec![vec![0.0f32; half]; self.channels];
        let mut curves = Vec::new();
        for channel in 0..self.channels {
            curves.push(self.floors[map.parts[map.which[channel]].0].curve(&self.books, &mut from));
        }
        let mut used: Vec<bool> = curves.iter().map(Option::is_some).collect();
        for &(a, b) in &map.pairs {
            if used[a] || used[b] {
                (used[a], used[b]) = (true, true);
            }
        }
        for (number, part) in map.parts.iter().enumerate() {
            let own: Vec<usize> = (0..self.channels).filter(|&channel| map.which[channel] == number).collect();
            // Endet das Paket zu früh, fehlt nur der Rest.
            let _ = self.rests[part.1].read(&self.books, &mut from, &own, &used, &mut lines, half);
        }
        for &(a, b) in map.pairs.iter().rev() {
            for i in 0..half {
                let (loud, angle) = (lines[a][i], lines[b][i]);
                (lines[a][i], lines[b][i]) = match (loud > 0.0, angle > 0.0) {
                    (true, true) => (loud, loud - angle),
                    (true, false) => (loud + angle, loud),
                    (false, true) => (loud, loud + angle),
                    (false, false) => (loud - angle, loud),
                };
            }
        }
        let before = self.kept[0].len();
        // So viele Paare werden jetzt fertig.
        let count = if before == 0 { 0 } else { (before + half) / 2 };
        let mut all = vec![vec![0.0f32; count]; self.channels];
        for channel in 0..self.channels {
            let lines = &mut lines[channel];
            match &curves[channel] {
                Some(curve) => self.floors[map.parts[map.which[channel]].0].draw(curve, &self.loud, lines),
                None => lines.fill(0.0),
            }
            let mut middle = vec![0.0; half];
            self.turns[usize::from(long)].half(lines, 0, 1, &mut middle);
            let kept = core::mem::replace(&mut self.kept[channel], Vec::new());
            // Der Block in der Zeit: vorn die hintere Hälfte der Mitte, dann alles gespiegelt.
            let front = |i: usize| if i < half / 2 { middle[half / 2 + i] } else { -middle[3 * half / 2 - 1 - i] };
            if count > 0 {
                let short = before.min(half);
                let window = &self.windows[usize::from(short == self.sizes[1] / 2)];
                let (old, new) = ((before - short) / 2, (half - short) / 2);
                let out = &mut all[channel];
                out[..old].copy_from_slice(&kept[..old]);
                for i in 0..short {
                    out[old + i] = kept[old + i] * window[short - 1 - i] + front(new + i) * window[i];
                }
                for (i, value) in out.iter_mut().enumerate().skip(old + short) {
                    *value = front(new + i - old);
                }
            }
            self.kept[channel] = (0..half).map(|i| if i < half / 2 { -middle[half / 2 - 1 - i] } else { -middle[i - half / 2] }).collect();
        }
        // Vorbis stellt die Mitte zwischen links und rechts und den Bass ans Ende.
        let order: &[usize] = match self.channels { 3 => &[0, 2, 1], 5 => &[0, 2, 1, 3, 4], 6 => &[0, 2, 1, 5, 3, 4], 7 => &[0, 2, 1, 6, 5, 3, 4], 8 => &[0, 2, 1, 7, 5, 6, 3, 4], _ => &[0, 1, 2, 3] };
        out.extend((0..count).map(|i| {
            let mut values = [0.0; 8];
            values.iter_mut().zip(order).take(self.channels).for_each(|(value, &from)| *value = all[from][i]);
            crate::mixed(&values[..self.channels])
        }));
        Some(())
    }
}
impl Codec for Vorbis {
    fn packet(&mut self, data: &[u8], out: &mut Vec<Pair>) {
        // Ein leeres Paket gibt es wirklich, es heißt nur: nichts Neues.
        let _ = self.block(data, out);
    }
    fn forget(&mut self) {
        self.kept.iter_mut().for_each(Vec::clear);
    }
}
fn floor(from: &mut Bits, book: &impl Fn(usize) -> Option<usize>) -> Option<Floor> {
    if from.take(16)? != 1 {
        return None;
    }
    let mut parts = Vec::new();
    for _ in 0..from.take(5)? {
        parts.push(from.index(4)?);
    }
    let mut classes = Vec::new();
    for _ in 0..parts.iter().max().map_or(0, |most| most + 1) {
        let (wide, deep) = (from.index(3)? + 1, from.take(2)?);
        let main = if deep > 0 { book(from.index(8)?)? } else { 0 };
        let mut books = Vec::new();
        for _ in 0..1 << deep {
            books.push(match from.index(8)? { 0 => None, own => Some(book(own - 1)?) });
        }
        classes.push(Class { wide, deep, main, books });
    }
    let (times, fine) = (from.index(2)? + 1, from.take(4)?);
    let mut places = vec![0, 1 << fine];
    for &part in &parts {
        for _ in 0..classes[part].wide {
            places.push(from.index(fine)?);
        }
    }
    let mut order: Vec<usize> = (0..places.len()).collect();
    order.sort_by_key(|&at| places[at]);
    if places.len() > 65 || order.windows(2).any(|two| places[two[0]] == places[two[1]]) {
        return None;
    }
    let beside = (0..places.len()).map(|i| {
        let known = || (0..i).filter(|&j| j != i);
        (known().filter(|&j| places[j] < places[i]).max_by_key(|&j| places[j]).unwrap_or(0), known().filter(|&j| places[j] > places[i]).min_by_key(|&j| places[j]).unwrap_or(0))
    }).collect();
    Some(Floor { parts, classes, times, places, order, beside })
}
fn between(low: (usize, i32), high: (usize, i32), at: usize) -> i32 {
    let (wide, rise) = ((high.0 - low.0) as i32, high.1 - low.1);
    let part = rise.abs() * (at - low.0) as i32 / wide;
    if rise < 0 { low.1 - part } else { low.1 + part }
}
impl Floor {
    /// Die Höhen an den Stellen, `None`: Der Kanal ist still.
    fn curve(&self, books: &[Book], from: &mut Bits) -> Option<Vec<Option<i32>>> {
        if !from.yes()? {
            return None;
        }
        let range = [256, 128, 86, 64][self.times - 1];
        let wide = bits(range as usize - 1);
        let mut raw = vec![from.take(wide)? as i32, from.take(wide)? as i32];
        for &part in &self.parts {
            let class = &self.classes[part];
            let mut which = if class.deep > 0 { books[class.main].entry(from)? } else { 0 };
            for _ in 0..class.wide {
                let book = class.books[which & ((1 << class.deep) - 1)];
                which >>= class.deep;
                raw.push(match book { Some(book) => books[book].entry(from)? as i32, None => 0 });
            }
        }
        let mut all: Vec<Option<i32>> = vec![Some(raw[0]), Some(raw[1])];
        let mut real = vec![raw[0], raw[1]];
        for i in 2..raw.len() {
            let (low, high) = self.beside[i];
            let guess = between((self.places[low], real[low]), (self.places[high], real[high]), self.places[i]);
            let (up, down) = (range - guess, guess);
            let own = raw[i];
            if own == 0 {
                all.push(None);
                real.push(guess);
                continue;
            }
            let room = 2 * up.min(down);
            let value = if own >= room {
                if up > down { own - down + guess } else { guess - own + up - 1 }
            } else if own & 1 != 0 { guess - (own + 1) / 2 } else { guess + own / 2 };
            all[low] = Some(real[low]);
            all[high] = Some(real[high]);
            let value = value.clamp(0, range - 1);
            all.push(Some(value));
            real.push(value);
        }
        Some(all)
    }
    fn draw(&self, curve: &[Option<i32>], loud: &[f32], lines: &mut [f32]) {
        let times = self.times as i32;
        let mut points = self.order.iter().filter_map(|&at| Some((self.places[at], curve[at]? * times)));
        let Some(mut last) = points.next() else { return };
        for next in points {
            let (wide, rise) = ((next.0 - last.0) as i32, next.1 - last.1);
            // Eine Gerade in ganzen Schritten, der Rest wird mitgezählt.
            let (step, left) = (rise / wide, rise.abs() - (rise / wide).abs() * wide);
            let (mut y, mut over) = (last.1, 0);
            for line in lines.iter_mut().take(next.0).skip(last.0) {
                *line *= loud[y.clamp(0, 255) as usize];
                over += left;
                y += step;
                if over >= wide {
                    over -= wide;
                    y += rise.signum();
                }
            }
            last = next;
        }
        lines.iter_mut().skip(last.0).for_each(|line| *line *= loud[last.1.clamp(0, 255) as usize]);
    }
}
impl Rest {
    fn read(&self, books: &[Book], from: &mut Bits, own: &[usize], used: &[bool], lines: &mut [Vec<f32>], half: usize) -> Option<()> {
        if own.is_empty() {
            return Some(());
        }
        // Art 2 verschränkt alle Kanäle zu einem.
        let mixed = self.kind == 2;
        let rows: Vec<usize> = if mixed { if own.iter().any(|&channel| used[channel]) { vec![0] } else { Vec::new() } } else { own.iter().copied().filter(|&channel| used[channel]).collect() };
        let long = if mixed { half * own.len() } else { half };
        let (begin, until) = (self.from.min(long), self.until.min(long));
        let (count, main) = ((until - begin) / self.wide, &books[self.main]);
        let mut kinds = vec![vec![0usize; count + main.wide]; rows.len()];
        for pass in 0..8 {
            let mut at = 0;
            while at < count {
                if pass == 0 {
                    for kinds in &mut kinds {
                        let mut all = main.entry(from)?;
                        for i in (0..main.wide).rev() {
                            kinds[at + i] = all % self.books.len();
                            all /= self.books.len();
                        }
                    }
                }
                for part in at..(at + main.wide).min(count) {
                    for (&row, kinds) in rows.iter().zip(&kinds) {
                        let Some(book) = self.books[kinds[part]][pass] else { continue };
                        let (book, start) = (&books[book], begin + part * self.wide);
                        let steps = self.wide / book.wide;
                        if self.kind == 0 {
                            for i in 0..steps {
                                let values = book.values(from)?;
                                values.iter().enumerate().for_each(|(j, value)| lines[row][start + i + j * steps] += value);
                            }
                        } else if mixed {
                            for i in 0..steps {
                                let values = book.values(from)?;
                                for (j, value) in values.iter().enumerate() {
                                    let to = start + i * book.wide + j;
                                    lines[own[to % own.len()]][to / own.len()] += value;
                                }
                            }
                        } else {
                            for i in 0..steps {
                                let values = book.values(from)?;
                                lines[row][start + i * book.wide..].iter_mut().zip(values).for_each(|(line, value)| *line += value);
                            }
                        }
                    }
                }
                at += main.wide;
            }
        }
        Some(())
    }
}
