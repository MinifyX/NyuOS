// SPDX-License-Identifier: GPL-2.0-or-later
//! Liest MP3: MPEG 1, 2 und 2.5, Schicht 3. Der Ablauf folgt ISO 11172-3, die Aufteilung der Tabellen minimp3 (gemeinfrei, CC0).
use crate::{math, tables::*, Pair, Reading, Source};
use alloc::{boxed::Box, vec, vec::Vec};

/// Kürzer als das ist keine MP3-Datei.
const RIGHT_AFTER: usize = 3;

#[derive(Clone, Copy, PartialEq, Debug)]
struct Head {
    /// 0: MPEG 1, 1: MPEG 2, 2: MPEG 2.5
    kind: u8,
    /// Zeile in `LONG` und `SHORT`
    row: usize,
    rate: u32,
    mono: bool,
    /// Mitte und Seite statt links und rechts, und die Seite nur als Richtung
    middle: bool,
    place: bool,
    checked: bool,
    long: usize,
}
impl Head {
    fn read(bytes: &[u8]) -> Option<Head> {
        let &[a, b, c, d] = bytes.get(..4)? else { return None };
        if a != 0xff || b & 0xe6 != 0xe2 || b >> 3 & 3 == 1 {
            return None;
        }
        let (kind, at) = (match b >> 3 & 3 { 3 => 0, 2 => 1, _ => 2 }, usize::from(c >> 2 & 3));
        let rates = [[0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320], [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160]];
        let kilo: usize = *rates[usize::from(kind > 0)].get(usize::from(c >> 4)).filter(|&&kilo| kilo > 0)?;
        let rate = *[44_100u32, 48_000, 32_000].get(at)? >> kind;
        let long = if kind == 0 { 144_000 } else { 72_000 } * kilo / rate as usize + usize::from(c >> 1 & 1);
        let row = [5, 2, 0][usize::from(kind)] + at;
        // MPEG 2.5 hat bei 11025 und 12000 dieselben Bänder.
        let row = if kind == 2 { [0, 0, 1][at] } else { row };
        let mode = d >> 6;
        Some(Head { kind, row, rate, mono: mode == 3, middle: mode == 1 && d & 0x20 != 0, place: mode == 1 && d & 0x10 != 0, checked: b & 1 == 0, long })
    }
    fn like(&self, other: &Head) -> bool {
        (self.kind, self.rate, self.mono) == (other.kind, other.rate, other.mono)
    }
    fn side(&self) -> usize {
        match (self.kind, self.mono) { (0, false) => 32, (0, true) | (_, false) => 17, _ => 9 }
    }
    fn count(&self) -> usize {
        if self.kind == 0 { 1152 } else { 576 }
    }
}
struct Bits<'a> {
    bytes: &'a [u8],
    at: usize,
}
impl Bits<'_> {
    /// Die nächsten 32 Bits, hinter dem Ende sind es Nullen.
    fn look(&self) -> u32 {
        let mut all = [0u8; 8];
        let from = self.bytes.get(self.at / 8..).unwrap_or(&[]);
        let count = from.len().min(8);
        all[..count].copy_from_slice(&from[..count]);
        (u64::from_be_bytes(all) << (self.at % 8) >> 32) as u32
    }
    fn take(&mut self, count: u32) -> u32 {
        if count == 0 {
            return 0;
        }
        let value = self.look() >> (32 - count);
        self.at += count as usize;
        value
    }
}
#[derive(Clone, Copy, Default)]
struct Part {
    /// So viele Bits gehören dazu.
    long: usize,
    pairs: usize,
    gain: i32,
    squeeze: usize,
    /// 0: normal, 1: Anfang, 2: kurz, 3: Ende
    kind: usize,
    mixed: bool,
    tables: [usize; 3],
    regions: [usize; 2],
    quiet: [i32; 3],
    lift: bool,
    steep: bool,
    fours: usize,
    shared: u32,
}
/// Tabellen, die beim Öffnen einmal ausgerechnet werden
struct Set {
    powers: Vec<f32>,
    long: [[f32; 18]; 36],
    short: [[f32; 6]; 12],
    windows: [[f32; 36]; 4],
    spread: [[f32; 32]; 64],
    window: [f32; 512],
    alias: [(f32, f32); 8],
}
impl Set {
    fn new() -> Box<Set> {
        let mut set = Box::new(Set { powers: (0..8207).map(|i| math::power(f64::from(i), 4.0 / 3.0) as f32).collect(), long: [[0.0; 18]; 36], short: [[0.0; 6]; 12], windows: [[0.0; 36]; 4],
            spread: [[0.0; 32]; 64], window: [0.0; 512], alias: [(0.0, 0.0); 8] });
        let turn = |count: usize, i: usize, k: usize| math::cos(math::PI / (2 * count) as f64 * ((2 * i + 1 + count / 2) * (2 * k + 1)) as f64) as f32;
        (0..36).for_each(|i| (0..18).for_each(|k| set.long[i][k] = turn(36, i, k)));
        (0..12).for_each(|i| (0..6).for_each(|k| set.short[i][k] = turn(12, i, k)));
        let wave = |i: usize, of: f64| math::sin(math::PI / of * (i as f64 + 0.5)) as f32;
        for i in 0..36 {
            set.windows[0][i] = wave(i, 36.0);
            set.windows[1][i] = match i { 0..=17 => wave(i, 36.0), 18..=23 => 1.0, 24..=29 => wave(i - 18, 12.0), _ => 0.0 };
            set.windows[3][i] = match i { 0..=5 => 0.0, 6..=11 => wave(i - 6, 12.0), 12..=17 => 1.0, _ => wave(i, 36.0) };
        }
        (0..12).for_each(|i| set.windows[2][i] = wave(i, 12.0));
        (0..64).for_each(|i| (0..32).for_each(|k| set.spread[i][k] = math::cos(((16 + i) * (2 * k + 1)) as f64 * math::PI / 64.0) as f32));
        for i in 0..512 {
            let half = WINDOW[i.min(512 - i)] as f32 / 65_536.0;
            set.window[i] = if i > 256 && i % 64 != 0 { -half } else { half };
        }
        for (own, c) in set.alias.iter_mut().zip([-0.6f64, -0.535, -0.33, -0.185, -0.095, -0.041, -0.0142, -0.0037]) {
            let long = math::power(1.0 + c * c, 0.5);
            *own = ((1.0 / long) as f32, (c / long) as f32);
        }
        set
    }
}
/// Was von einem Block zum nächsten bleibt
struct Kept {
    /// Reste früherer Blöcke, aus denen ein lauter Block sich bedienen darf
    store: Vec<u8>,
    overlap: [[f32; 576]; 2],
    voice: [[f32; 1024]; 2],
    at: usize,
}
impl Kept {
    fn new() -> Box<Kept> {
        Box::new(Kept { store: Vec::new(), overlap: [[0.0; 576]; 2], voice: [[0.0; 1024]; 2], at: 0 })
    }
}
pub struct Mp3<'a> {
    data: &'a [u8],
    head: Head,
    /// Wo jeder Block anfängt
    frames: Vec<u32>,
    next: usize,
    /// So viele Paare am Anfang und am Ende hat nur das Verfahren dazugetan.
    front: usize,
    whole: u64,
    done: u64,
    skip: usize,
    set: Box<Set>,
    kept: Box<Kept>,
}
impl<'a> Mp3<'a> {
    pub fn open(data: &'a [u8]) -> Option<Self> {
        let first = start(data)?;
        let mut head = Head::read(&data[first..])?;
        let (mut frames, mut at) = (Vec::new(), first);
        while let Some(found) = data.get(at..).and_then(Head::read) {
            if !found.like(&head) || at + found.long > data.len() + 4 {
                break;
            }
            frames.push(u32::try_from(at).ok()?);
            at += found.long;
            // Mitten in der Datei kann Unsinn stehen, danach geht es weiter.
            if data.get(at..).and_then(Head::read).is_none_or(|next| !next.like(&head)) {
                let until = data.len().min(at + 65_536);
                match (at..until).find(|&at| sure(data, at, 2).is_some_and(|next| next.like(&head))) {
                    Some(next) => at = next,
                    None => break,
                }
            }
        }
        // Der erste Block nennt oft nur Zahlen zur Datei: wie viel Stille vorn und hinten dazukam.
        let block = &data[first..(first + head.long).min(data.len())];
        let tag = block.get(4 + head.side()..).unwrap_or(&[]);
        let (mut front, mut back) = (0, 0);
        if tag.starts_with(b"Xing") || tag.starts_with(b"Info") || block.get(36..40) == Some(b"VBRI") {
            frames.remove(0);
            let flags = tag.get(7).copied().unwrap_or(0);
            let own = 8 + [4, 4, 100, 4].iter().enumerate().filter(|one| flags >> one.0 & 1 != 0).map(|one| one.1).sum::<usize>();
            if let Some(&[a, b, c]) = tag.get(own + 21..own + 24).filter(|_| tag.starts_with(b"Xing") || tag.starts_with(b"Info")) {
                let (delay, padding) = (usize::from(a) << 4 | usize::from(b >> 4), usize::from(b & 15) << 8 | usize::from(c));
                if delay > 0 && delay < 3000 && padding < 3000 {
                    (front, back) = (delay + 529, padding.saturating_sub(529));
                }
            }
            head = Head::read(&data[*frames.first()? as usize..])?;
        }
        let whole = (frames.len() * head.count()).checked_sub(front + back)? as u64;
        Some(Mp3 { data, head, frames, next: 0, front, whole, done: 0, skip: front, set: Set::new(), kept: Kept::new() })
    }
    fn frame(&mut self, out: &mut [[f32; 1152]; 2]) -> Option<()> {
        let at = *self.frames.get(self.next)? as usize;
        self.next += 1;
        let head = Head::read(&self.data[at..])?;
        let block = &self.data[at..(at + head.long).min(self.data.len())];
        let side = 4 + if head.checked { 2 } else { 0 };
        let (channels, parts) = (if head.mono { 1 } else { 2 }, if head.kind == 0 { 2 } else { 1 });
        let main = block.get(side + head.side()..)?;
        let mut bits = Bits { bytes: block, at: 8 * side };
        let (back, mut shared);
        if head.kind == 0 {
            back = bits.take(9) as usize;
            shared = bits.take(7 + 2 * channels as u32);
        } else {
            back = bits.take(8) as usize;
            bits.take(channels as u32);
            shared = 0;
        }
        let mut all = [Part::default(); 4];
        for part in &mut all[..channels * parts] {
            if head.mono {
                shared <<= 4;
            }
            part.long = bits.take(12) as usize;
            part.pairs = (bits.take(9) as usize).min(288);
            part.gain = bits.take(8) as i32;
            part.squeeze = bits.take(if head.kind == 0 { 4 } else { 9 }) as usize;
            let picks;
            if bits.take(1) != 0 {
                part.kind = bits.take(2) as usize;
                part.mixed = bits.take(1) != 0;
                part.regions = [7, 255];
                if part.kind == 2 {
                    shared &= 0x0f0f;
                    if !part.mixed {
                        part.regions[0] = 8;
                    }
                }
                picks = bits.take(10) << 5;
                part.quiet = [0; 3].map(|_: i32| bits.take(3) as i32);
            } else {
                picks = bits.take(15);
                part.regions = [bits.take(4) as usize, bits.take(3) as usize];
            }
            part.tables = [10, 5, 0].map(|down| (picks >> down & 31) as usize);
            part.lift = if head.kind == 0 { bits.take(1) != 0 } else { part.squeeze >= 500 };
            part.steep = bits.take(1) != 0;
            part.fours = bits.take(1) as usize;
            part.shared = shared >> 12 & 15;
            shared <<= 4;
        }
        let kept = &mut *self.kept;
        let ready = kept.store.len() >= back;
        let mut whole = if ready { kept.store[kept.store.len() - back..].to_vec() } else { vec![0; back] };
        whole.extend(main);
        kept.store.clear();
        kept.store.extend(&whole[whole.len().saturating_sub(511)..]);
        let mut bits = Bits { bytes: &whole, at: 0 };
        let mut places = [[0u8; 39]; 2];
        for number in 0..parts {
            let mut lines = [[0.0f32; 576]; 2];
            // Nach einem Sprung fehlen die Reste davor. Dann bleibt dieser Block still.
            if ready {
                for channel in 0..channels {
                    let part = &all[number * channels + channel];
                    let end = bits.at + part.long;
                    let (bands, count) = bands(&head, part);
                    let scales = factors(&head, part, count, &mut bits, &mut places[channel], channel);
                    values(part, &bands[..count], &scales, &self.set.powers, &mut bits, end, &mut lines[channel]);
                    bits.at = end;
                }
                let part = &all[number * channels + channels - 1];
                if head.place && channels == 2 {
                    directions(&head, part, &mut lines, &mut places[1]);
                } else if head.middle && channels == 2 {
                    let [left, right] = &mut lines;
                    turned(left, right);
                }
            }
            for channel in 0..channels {
                let part = &all[number * channels + channel];
                let own = &mut lines[channel];
                let first = if part.mixed { if head.kind == 2 && head.rate == 8000 { 4 } else { 2 } } else { 0 };
                let mut seams = 31;
                if part.kind == 2 {
                    seams = if first > 0 { first - 1 } else { 0 };
                    let (bands, count) = bands(&head, part);
                    let long = if part.mixed { count - 30 } else { 0 };
                    sort(&bands[long..count], &mut own[18 * first..]);
                }
                for band in 0..seams {
                    for (i, &(near, far)) in self.set.alias.iter().enumerate() {
                        let (up, down) = (18 * band + 18 + i, 18 * band + 17 - i);
                        (own[down], own[up]) = (own[down] * near - own[up] * far, own[up] * near + own[down] * far);
                    }
                }
                let mut times = [[0.0f32; 32]; 18];
                for band in 0..32 {
                    let kind = if band < first { 0 } else { part.kind };
                    let new = self.set.back(&own[18 * band..18 * band + 18], kind);
                    let overlap = &mut kept.overlap[channel][18 * band..18 * band + 18];
                    for i in 0..18 {
                        let value = new[i] + overlap[i];
                        times[i][band] = if band & i & 1 == 1 { -value } else { value };
                        overlap[i] = new[18 + i];
                    }
                }
                let mut at = kept.at;
                for (i, slot) in times.iter().enumerate() {
                    at = (at + 1024 - 64) % 1024;
                    let voice = &mut kept.voice[channel];
                    self.set.spread(slot, &mut voice[at..at + 64]);
                    let target = &mut out[channel][576 * number + 32 * i..][..32];
                    for (j, value) in target.iter_mut().enumerate() {
                        *value = (0..8).map(|k| voice[(at + 128 * k + j) % 1024] * self.set.window[64 * k + j] + voice[(at + 128 * k + 96 + j) % 1024] * self.set.window[64 * k + 32 + j]).sum();
                    }
                }
                if channel + 1 == channels {
                    kept.at = at;
                }
            }
        }
        if channels == 1 {
            out[1] = out[0];
        }
        Some(())
    }
}
impl Set {
    /// Aus 18 Höhen werden 36 Werte in der Zeit, schon mit Fenster.
    fn back(&self, lines: &[f32], kind: usize) -> [f32; 36] {
        let mut out = [0.0; 36];
        if lines.iter().all(|&line| line == 0.0) {
            return out;
        }
        if kind == 2 {
            for block in 0..3 {
                for (i, row) in self.short.iter().enumerate() {
                    let sum: f32 = row.iter().enumerate().map(|(k, turn)| turn * lines[3 * k + block]).sum();
                    out[6 + 6 * block + i] += sum * self.windows[2][i];
                }
            }
        } else {
            for (i, (value, row)) in out.iter_mut().zip(&self.long).enumerate() {
                *value = row.iter().zip(lines).map(|(turn, line)| turn * line).sum::<f32>() * self.windows[kind][i];
            }
        }
        out
    }
    fn spread(&self, bands: &[f32; 32], out: &mut [f32]) {
        for (value, row) in out.iter_mut().zip(&self.spread) {
            *value = row.iter().zip(bands).map(|(turn, band)| turn * band).sum();
        }
    }
}
/// Breiten der Bänder und ihre Zahl. Kurze Blöcke zählen jedes dreimal.
fn bands(head: &Head, part: &Part) -> ([u8; 39], usize) {
    let (mut all, long, short) = ([0; 39], &LONG[head.row], &SHORT[head.row]);
    if part.kind != 2 {
        all[..22].copy_from_slice(long);
        return (all, 22);
    }
    let front = match (part.mixed, head.kind) { (false, _) => 0, (_, 0) => 8, _ => 6 };
    all[..front].copy_from_slice(&long[..front]);
    let rest = &short[if front > 0 { 3 } else { 0 }..];
    (0..3 * rest.len()).for_each(|i| all[front + i] = rest[i / 3]);
    (all, front + 3 * rest.len())
}
/// Lautstärke je Band
fn factors(head: &Head, part: &Part, count: usize, bits: &mut Bits, places: &mut [u8; 39], channel: usize) -> [f32; 39] {
    let mut parts = &PARTS[match (part.kind == 2, part.mixed) { (false, _) => 0, (_, true) => 1, _ => 2 }][..];
    let mut sizes = [0u32; 4];
    let mut shared = part.shared;
    let older = head.kind > 0;
    if older {
        let place = usize::from(head.place && channel == 1);
        let (mut left, mut k) = (part.squeeze >> place, 12 * place);
        while k < 24 {
            let steps = &STEPS[k..k + 4];
            let all: usize = steps.iter().map(|&step| usize::from(step)).product();
            if left < all {
                let mut each = 1;
                for i in (0..4).rev() {
                    sizes[i] = (left / each % usize::from(steps[i])) as u32;
                    each *= usize::from(steps[i]);
                }
                break;
            }
            left -= all;
            k += 4;
        }
        parts = &parts[(k + 4).min(24)..];
        shared = 0;
    } else {
        let both = u32::from(SIZES[part.squeeze]);
        sizes = [both >> 2, both >> 2, both & 3, both & 3];
    }
    let mut raw = [0i32; 39];
    let mut at = 0;
    for (i, &size) in sizes.iter().enumerate() {
        let own = usize::from(parts.get(i).copied().unwrap_or(0)).min(39 - at);
        for slot in at..at + own {
            if shared & 8 >> i == 0 {
                let value = bits.take(size);
                // Bei MPEG 2 heißt der größte Wert: keine Richtung.
                places[slot] = if older && value == (1 << size) - 1 && size > 0 { 255 } else { value as u8 };
            }
            raw[slot] = if places[slot] == 255 { (1 << size) - 1 } else { places[slot].into() };
        }
        at += own;
    }
    places[at..].fill(0);
    if part.kind == 2 {
        let front = if part.mixed { count - 30 } else { 0 };
        let down = if part.steep { 1 } else { 2 };
        (front..count).for_each(|i| raw[i] += part.quiet[(i - front) % 3] << down);
    } else if part.lift {
        (0..10).for_each(|i| raw[11 + i] += i32::from(LIFT[i]));
    }
    let base = part.gain - 210 - if head.middle { 2 } else { 0 };
    let down = if part.steep { 2 } else { 1 };
    raw.map(|value| quarter(base - (value << down)))
}
/// 2 hoch ein Viertel davon
fn quarter(by: i32) -> f32 {
    const PARTS: [f32; 4] = [1.0, 1.189_207_1, core::f32::consts::SQRT_2, 1.681_792_8];
    f32::from_bits(((127 + by.div_euclid(4)).clamp(1, 254) as u32) << 23) * PARTS[by.rem_euclid(4) as usize]
}
fn values(part: &Part, bands: &[u8], scales: &[f32; 39], powers: &[f32], bits: &mut Bits, end: usize, out: &mut [f32; 576]) {
    let mut ends = bands.iter().scan(0, |sum, &wide| { *sum += usize::from(wide); Some(*sum) }).zip(scales);
    let mut now = ends.next();
    let (mut at, mut band) = (0, 0);
    let borders = [part.regions[0] + 1, part.regions[0].saturating_add(part.regions[1]) + 2];
    while at < 2 * part.pairs {
        let Some((until, &scale)) = now else { return };
        let table = part.tables[borders.iter().filter(|&&border| band >= border).count()];
        let (codes, extra) = (&PAIRS[usize::from(STARTS[table])..], u32::from(EXTRA[table]));
        while at < until.min(2 * part.pairs) {
            let mut wide = 5;
            let mut leaf = codes[(bits.look() >> 27) as usize];
            while leaf < 0 {
                bits.at += wide;
                wide = (leaf & 7) as usize;
                leaf = codes[(bits.look() >> (32 - wide)) as usize + (-(leaf >> 3)) as usize];
            }
            bits.at += (leaf >> 8) as usize;
            for shift in [0, 4] {
                let mut value = (leaf >> shift & 15) as usize;
                if value == 15 {
                    value += bits.take(extra) as usize;
                }
                if value > 0 {
                    let size = powers[value] * scale;
                    out[at] = if bits.take(1) != 0 { -size } else { size };
                }
                at += 1;
            }
        }
        if bits.at > end {
            return;
        }
        if at >= until {
            now = ends.next();
            band += 1;
        }
    }
    let codes = &FOURS[part.fours];
    while at + 4 <= 576 {
        let look = bits.look();
        let mut leaf = codes[(look >> 28) as usize];
        if leaf & 8 == 0 {
            let more = u32::from(leaf & 3);
            leaf = codes[usize::from(leaf >> 3) + if more == 0 { 0 } else { (look << 4 >> (32 - more)) as usize }];
        }
        bits.at += usize::from(leaf & 7);
        if bits.at > end {
            return;
        }
        for i in 0..4 {
            while now.is_some_and(|now| at >= now.0) {
                now = ends.next();
            }
            let Some((_, &scale)) = now else { return };
            if leaf & 128 >> i != 0 {
                out[at] = if bits.take(1) != 0 { -scale } else { scale };
            }
            at += 1;
        }
    }
}
/// Mitte und Seite zurück in links und rechts. Die Wurzel aus 2 steckt schon in der Lautstärke.
fn turned(left: &mut [f32], right: &mut [f32]) {
    left.iter_mut().zip(right).for_each(|(a, b)| (*a, *b) = (*a + *b, *a - *b));
}
/// Über den höchsten Tönen von rechts steht nur noch, aus welcher Richtung links kommt.
fn directions(head: &Head, part: &Part, lines: &mut [[f32; 576]; 2], places: &mut [u8; 39]) {
    let (bands, count) = bands(head, part);
    let bands = &bands[..count];
    let blocks = if part.kind == 2 { 3 } else { 1 };
    let mut top = [-1i32; 3];
    let mut at = 0;
    for (i, &wide) in bands.iter().enumerate() {
        if lines[1][at..at + usize::from(wide)].iter().any(|&value| value != 0.0) {
            top[i % 3] = i as i32;
        }
        at += usize::from(wide);
    }
    if part.kind != 2 || part.mixed {
        top = [top[0].max(top[1]).max(top[2]); 3];
    }
    let usual = if head.kind == 0 { 3 } else { 0 };
    for (i, &top) in top.iter().enumerate().take(blocks) {
        let last = count - blocks + i;
        let before = last - blocks;
        places[last] = if top >= before as i32 { usual } else { places[before] };
    }
    let [left, right] = lines;
    let mut at = 0;
    for (i, &wide) in bands.iter().enumerate() {
        let range = at..at + usize::from(wide);
        at = range.end;
        let (left, right, place) = (&mut left[range.clone()], &mut right[range], places[i]);
        if i as i32 > top[i % 3] && place < if head.kind == 0 { 7 } else { 64 } {
            let loud = if head.middle { core::f32::consts::SQRT_2 } else { 1.0 };
            let (a, b) = if head.kind == 0 {
                const PAN: [f32; 7] = [0.0, 0.211_324_87, 0.366_025_4, 0.5, 0.633_974_6, 0.788_675_1, 1.0];
                (PAN[usize::from(place)], PAN[usize::from(6 - place)])
            } else {
                let less = quarter(-(i32::from(place + 1) >> 1 << (part.squeeze & 1)));
                if place & 1 != 0 { (less, 1.0) } else { (1.0, less) }
            };
            left.iter_mut().zip(right).for_each(|(left, right)| (*left, *right) = (*left * a * loud, *left * b * loud));
        } else if head.middle {
            turned(left, right);
        }
    }
}
/// Kurze Blöcke stehen Band für Band hintereinander, gebraucht werden sie nach Höhen sortiert.
fn sort(bands: &[u8], lines: &mut [f32]) {
    let old = lines.to_vec();
    let mut at = 0;
    for three in bands.chunks_exact(3) {
        let wide = usize::from(three[0]);
        for i in 0..wide {
            (0..3).for_each(|block| lines[at + 3 * i + block] = old[at + block * wide + i]);
        }
        at += 3 * wide;
    }
}
/// Hier fängt ein Block an, und so viele weitere passen dahinter.
fn sure(data: &[u8], mut at: usize, count: usize) -> Option<Head> {
    let first = Head::read(data.get(at..)?)?;
    let mut now = first;
    for _ in 0..count {
        at += now.long;
        if at >= data.len() {
            break;
        }
        now = Head::read(&data[at..]).filter(|now| now.like(&first))?;
    }
    Some(first)
}
/// Der erste Block hinter Titel und Bild
fn start(data: &[u8]) -> Option<usize> {
    let from = crate::tags::front(data);
    let until = data.len().min(from + 262_144);
    (from..until).find(|&at| sure(data, at, RIGHT_AFTER).is_some())
}
impl Source for Mp3<'_> {
    fn about(&self) -> Reading {
        Reading { rate: self.head.rate, channels: if self.head.mono { 1 } else { 2 }, length: self.whole }
    }
    fn more(&mut self, out: &mut Vec<Pair>) -> bool {
        let mut block = [[0.0f32; 1152]; 2];
        while self.next < self.frames.len() && self.done < self.whole {
            block.iter_mut().for_each(|one| one.fill(0.0));
            // Ein kaputter Block bleibt still, dahinter geht es weiter.
            self.frame(&mut block);
            let count = self.head.count();
            let from = self.skip.min(count);
            self.skip -= from;
            let until = count.min(from + (self.whole - self.done) as usize);
            if until > from {
                self.done += (until - from) as u64;
                out.extend((from..until).map(|i| [block[0][i], block[1][i]]));
                return true;
            }
        }
        false
    }
    fn seek(&mut self, to: u64) {
        let to = to.min(self.whole);
        let (all, count) = (to as usize + self.front, self.head.count());
        // Ein paar Blöcke früher anfangen: Einer braucht die Reste der vorigen.
        self.next = (all / count).saturating_sub(10).min(self.frames.len());
        self.skip = all - self.next * count;
        self.done = to;
        self.kept = Kept::new();
    }
}
