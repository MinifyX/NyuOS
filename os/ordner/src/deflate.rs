// SPDX-License-Identifier: GPL-2.0-or-later
//! Packen und Entpacken nach RFC 1951, Stück für Stück, damit auch große Dateien nie ganz im Speicher stehen.
use alloc::{vec, vec::Vec};

const WINDOW: usize = 32 << 10;
const LENGTHS: [u16; 29] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
const LENGTH_BITS: [u8; 29] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
const DISTANCES: [u16; 30] = [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193,
    12289, 16385, 24577];
/// Reihenfolge, in der die Längen des Codes für die Längen stehen
const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];

fn distance_bits(symbol: usize) -> u32 {
    (symbol as u32 / 2).saturating_sub(1)
}

// ---- Entpacken ----

/// Bits ab dem niedrigsten jedes Bytes. `more` legt das nächste Stück ab, ein leeres ist das Ende.
struct Bits<'a, E> {
    more: &'a mut dyn FnMut(&mut Vec<u8>) -> Result<(), E>,
    data: Vec<u8>,
    at: usize,
    store: u64,
    count: u32,
    ended: bool,
}
/// Warum es nicht weiterging: Die Daten passen nicht, oder ein Fehler von außen
pub enum Stop<E> {
    Broken,
    Other(E),
}
impl<E> Bits<'_, E> {
    /// Hinter dem Ende stehen Nullen. Wer sie wirklich braucht, scheitert in `skip`.
    fn fill(&mut self) -> Result<(), Stop<E>> {
        while self.count <= 56 {
            if self.at == self.data.len() {
                if self.ended {
                    return Ok(());
                }
                (self.at, _) = (0, self.data.clear());
                (self.more)(&mut self.data).map_err(Stop::Other)?;
                self.ended = self.data.is_empty();
                continue;
            }
            self.store |= u64::from(self.data[self.at]) << self.count;
            (self.count, self.at) = (self.count + 8, self.at + 1);
        }
        Ok(())
    }
    fn skip(&mut self, count: u32) -> Result<(), Stop<E>> {
        self.count = self.count.checked_sub(count).ok_or(Stop::Broken)?;
        self.store >>= count;
        Ok(())
    }
    fn take(&mut self, count: u32) -> Result<usize, Stop<E>> {
        self.fill()?;
        let value = self.store & ((1 << count) - 1);
        self.skip(count)?;
        Ok(value as usize)
    }
}
/// Code mit unterschiedlich langen Zeichen: wie viele es je Länge gibt und die Zeichen in dieser Reihenfolge
struct Code {
    counts: [u16; 16],
    symbols: Vec<u16>,
}
impl Code {
    fn new(lengths: &[u8]) -> Option<Self> {
        let mut counts = [0u16; 16];
        lengths.iter().for_each(|&length| counts[usize::from(length)] += 1);
        counts[0] = 0;
        // Mehr Zeichen, als in die Länge passen, wären nicht eindeutig.
        counts[1..].iter().try_fold(1i32, |free, &count| Some(2 * free - i32::from(count)).filter(|&free| free >= 0))?;
        let mut symbols: Vec<u16> = (0..lengths.len() as u16).filter(|&i| lengths[usize::from(i)] != 0).collect();
        symbols.sort_by_key(|&i| lengths[usize::from(i)]); // behält die Reihenfolge bei gleicher Länge
        Some(Code { counts, symbols })
    }
    fn read<E>(&self, bits: &mut Bits<E>) -> Result<usize, Stop<E>> {
        bits.fill()?;
        let (mut code, mut first, mut index) = (0u32, 0u32, 0u32);
        for length in 1..16 {
            code |= (bits.store >> (length - 1)) as u32 & 1;
            let count = u32::from(self.counts[length]);
            if code < first + count {
                bits.skip(length as u32)?;
                return self.symbols.get((index + code - first) as usize).map(|&symbol| symbol.into()).ok_or(Stop::Broken);
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err(Stop::Broken)
    }
}
/// Längen aller Zeichen eines Blocks mit eigenen Codes
fn codes<E>(bits: &mut Bits<E>) -> Result<(Code, Code), Stop<E>> {
    let (literals, distances, count) = (bits.take(5)? + 257, bits.take(5)? + 1, bits.take(4)? + 4);
    let mut lengths = [0u8; 19];
    for &place in &ORDER[..count] {
        lengths[place] = bits.take(3)? as u8;
    }
    let code = Code::new(&lengths).ok_or(Stop::Broken)?;
    let mut lengths: Vec<u8> = Vec::with_capacity(320);
    while lengths.len() < literals + distances {
        let (value, count) = match code.read(bits)? {
            16 => (*lengths.last().ok_or(Stop::Broken)?, 3 + bits.take(2)?),
            17 => (0, 3 + bits.take(3)?),
            18 => (0, 11 + bits.take(7)?),
            length => (length as u8, 1),
        };
        lengths.extend(core::iter::repeat_n(value, count));
    }
    if lengths.len() > literals + distances {
        return Err(Stop::Broken);
    }
    let parts = lengths.split_at(literals);
    Code::new(parts.0).zip(Code::new(parts.1)).ok_or(Stop::Broken)
}
/// Entpackt alles bis zum Ende. `out` bekommt die Stücke der Reihe nach und kann jederzeit abbrechen.
pub fn inflate<E>(more: &mut dyn FnMut(&mut Vec<u8>) -> Result<(), E>, out: &mut dyn FnMut(&[u8]) -> Result<(), E>) -> Result<(), Stop<E>> {
    inflate_after(&[], more, out)
}
/// Dasselbe, wenn sich die Daten auf solche beziehen dürfen, die schon davor kamen.
pub fn inflate_after<E>(before: &[u8], more: &mut dyn FnMut(&mut Vec<u8>) -> Result<(), E>, out: &mut dyn FnMut(&[u8]) -> Result<(), E>) -> Result<(), Stop<E>> {
    let mut bits = Bits { more, data: Vec::new(), at: 0, store: 0, count: 0, ended: false };
    // Vorn bleibt immer das letzte Fenster stehen, `sent` ist davon schon weitergegeben.
    let (mut all, mut sent): (Vec<u8>, usize) = (Vec::with_capacity(5 * WINDOW), before.len());
    all.extend(before);
    let mut flush = |all: &mut Vec<u8>, whole: bool| {
        if whole || all.len() >= 4 * WINDOW {
            out(&all[sent..]).map_err(Stop::Other)?;
            all.drain(..all.len().saturating_sub(WINDOW));
            sent = all.len();
        }
        Ok(())
    };
    loop {
        let last = bits.take(1)? == 1;
        let codes = match bits.take(2)? {
            0 => {
                bits.skip(bits.count % 8)?;
                let (length, check) = (bits.take(16)?, bits.take(16)?);
                if length != !check & 0xffff {
                    return Err(Stop::Broken);
                }
                for _ in 0..length {
                    all.push(bits.take(8)? as u8);
                }
                None
            }
            1 => {
                let lengths: Vec<u8> = (0..288).map(|i| match i { 0..=143 => 8, 144..=255 => 9, 256..=279 => 7, _ => 8 }).collect();
                Code::new(&lengths).zip(Code::new(&[5; 30]))
            }
            2 => Some(codes(&mut bits)?),
            _ => return Err(Stop::Broken),
        };
        while let Some((symbols, distances)) = &codes {
            match symbols.read(&mut bits)? {
                symbol @ 0..=255 => all.push(symbol as u8),
                256 => break,
                symbol => {
                    let length = usize::from(*LENGTHS.get(symbol - 257).ok_or(Stop::Broken)?) + bits.take(LENGTH_BITS[symbol - 257].into())?;
                    let symbol = distances.read(&mut bits)?;
                    let distance = usize::from(*DISTANCES.get(symbol).ok_or(Stop::Broken)?) + bits.take(distance_bits(symbol))?;
                    let start = all.len().checked_sub(distance).ok_or(Stop::Broken)?;
                    // Beide Stellen dürfen sich überlappen, dann wiederholt sich das Stück.
                    for i in start..start + length {
                        all.push(all[i]);
                    }
                }
            }
            flush(&mut all, false)?;
        }
        flush(&mut all, last)?;
        if last {
            return Ok(());
        }
    }
}

// ---- Packen ----

/// So viel kommt auf einmal in einen Block.
pub const BLOCK: usize = 64 << 10;
/// So viele frühere Stellen werden verglichen.
const TRIES: usize = 48;

#[derive(Default)]
pub struct Deflate {
    /// Fertige Bytes, der Aufrufer nimmt sie heraus.
    pub out: Vec<u8>,
    store: u64,
    count: u32,
    /// Die letzten 32 KB davor
    before: Vec<u8>,
}
/// Ein Zeichen, oder Länge und Abstand
#[derive(Clone, Copy)]
enum Token {
    Letter(u8),
    Again(u16, u16),
}
/// Längen eines Codes nach Huffman, höchstens `most` Bits. Selten gewordene Zeichen werden dafür häufiger gezählt.
fn lengths(counts: &[u32], most: u8) -> Vec<u8> {
    let mut counts = counts.to_vec();
    // Ein Code mit nur einem Zeichen ist nicht überall erlaubt.
    for i in 0..counts.len() {
        if counts.iter().filter(|&&count| count > 0).count() >= 2 {
            break;
        }
        counts[i] = counts[i].max(1);
    }
    loop {
        // Knoten: Häufigkeit und der darüber. Die Blätter stehen vorn, neue kommen nach Häufigkeit sortiert dahinter.
        let mut nodes: Vec<(u32, usize)> = counts.iter().map(|&count| (count, 0)).collect();
        let mut leaves: Vec<usize> = (0..counts.len()).filter(|&i| counts[i] > 0).collect();
        leaves.sort_by_key(|&i| core::cmp::Reverse(counts[i]));
        let mut inner = nodes.len();
        while leaves.len() + nodes.len() - inner > 1 {
            let new = nodes.len();
            let mut sum = 0;
            for _ in 0..2 {
                let leaf = leaves.last().copied().filter(|&leaf| inner == new || nodes[leaf].0 <= nodes[inner].0);
                let at = match leaf {
                    Some(leaf) => (leaf, leaves.pop()).0,
                    None => (inner, inner += 1).0,
                };
                sum += nodes[at].0;
                nodes[at].1 = new;
            }
            nodes.push((sum, 0));
        }
        let root = nodes.len() - 1;
        let mut depth = vec![0u8; nodes.len()];
        for i in (0..root).rev() {
            depth[i] = if nodes[i].0 > 0 { depth[nodes[i].1].saturating_add(1) } else { 0 };
        }
        depth.truncate(counts.len());
        if depth.iter().all(|&depth| depth <= most) {
            return depth;
        }
        counts.iter_mut().filter(|count| **count > 0).for_each(|count| *count = *count / 2 + 1);
    }
}
/// Die Bits zu diesen Längen, schon gespiegelt
fn patterns(lengths: &[u8]) -> Vec<u16> {
    let mut next = [0u16; 17];
    for length in 1..16 {
        next[length + 1] = (next[length] + lengths.iter().filter(|&&one| usize::from(one) == length).count() as u16) << 1;
    }
    lengths.iter().map(|&length| if length == 0 { 0 } else {
        let code = next[usize::from(length)];
        next[usize::from(length)] += 1;
        code.reverse_bits() >> (16 - length)
    }).collect()
}
fn length_symbol(length: u16) -> usize {
    LENGTHS.iter().rposition(|&least| least <= length).unwrap_or(0)
}
fn distance_symbol(distance: u16) -> usize {
    DISTANCES.partition_point(|&least| least <= distance) - 1
}
/// Sucht Wiederholungen ab `start`, davor steht das Fenster.
fn search(all: &[u8], start: usize) -> Vec<Token> {
    const NONE: u32 = u32::MAX;
    // Je Anfang aus drei Bytes die letzte Stelle, und zu jeder Stelle die davor
    let (mut heads, mut links) = (vec![NONE; 1 << 15], vec![NONE; all.len()]);
    let hash = |at: usize| (u32::from_le_bytes([all[at], all[at + 1], all[at + 2], 0]).wrapping_mul(0x9e37_79b1) >> 17) as usize;
    let mut note = |links: &mut Vec<u32>, at: usize| if at + 3 <= all.len() {
        links[at] = core::mem::replace(&mut heads[hash(at)], at as u32);
    };
    (0..start).for_each(|at| note(&mut links, at));
    let mut tokens = Vec::with_capacity(all.len() - start);
    let mut at = start;
    while at < all.len() {
        note(&mut links, at);
        let (mut found, mut best, mut tries) = (links[at], (0, 0), TRIES);
        let most = (all.len() - at).min(258);
        while found != NONE && at - found as usize <= WINDOW && tries > 0 {
            let old = found as usize;
            let same = (0..most).take_while(|&i| all[old + i] == all[at + i]).count();
            if same > best.0 {
                best = (same, at - old);
            }
            (found, tries) = (links[old], tries - 1);
        }
        if best.0 >= 3 {
            tokens.push(Token::Again(best.0 as u16, best.1 as u16));
            (at + 1..at + best.0).for_each(|at| note(&mut links, at));
            at += best.0;
        } else {
            tokens.push(Token::Letter(all[at]));
            at += 1;
        }
    }
    tokens
}
impl Deflate {
    fn put(&mut self, value: u32, count: u32) {
        self.store |= u64::from(value) << self.count;
        self.count += count;
        while self.count >= 8 {
            self.out.push(self.store as u8);
            (self.store, self.count) = (self.store >> 8, self.count - 8);
        }
    }
    /// Packt das nächste Stück, höchstens `BLOCK` Bytes. Mit `last` ist danach Schluss.
    pub fn add(&mut self, data: &[u8], last: bool) {
        debug_assert!(data.len() <= BLOCK);
        let start = self.before.len();
        self.before.extend(data);
        let all = core::mem::take(&mut self.before);
        let tokens = search(&all, start);
        let (mut letters, mut distances) = ([0u32; 286], [0u32; 30]);
        letters[256] = 1;
        for token in &tokens {
            match *token {
                Token::Letter(letter) => letters[usize::from(letter)] += 1,
                Token::Again(length, distance) => {
                    letters[257 + length_symbol(length)] += 1;
                    distances[distance_symbol(distance)] += 1;
                }
            }
        }
        let (letter_lengths, distance_lengths) = (lengths(&letters, 15), lengths(&distances, 15));
        // Die Längen selbst stehen einzeln da, nur Nullen fassen wir zusammen.
        let mut plan: Vec<(usize, u32, u32)> = Vec::new();
        let both = [&letter_lengths[..], &distance_lengths[..]].concat();
        let mut at = 0;
        while at < both.len() {
            let zeros = both[at..].iter().take_while(|&&length| length == 0).count().min(138);
            let (one, count) = match zeros {
                0..=2 => ((usize::from(both[at]), 0, 0), 1),
                3..=10 => ((17, zeros as u32 - 3, 3), zeros),
                _ => ((18, zeros as u32 - 11, 7), zeros),
            };
            plan.push(one);
            at += count;
        }
        let mut counts = [0u32; 19];
        plan.iter().for_each(|one| counts[one.0] += 1);
        let plan_lengths = lengths(&counts, 7);
        let size: usize = letters.iter().zip(&letter_lengths).map(|(&count, &length)| count as usize * usize::from(length)).sum::<usize>()
            + distances.iter().zip(&distance_lengths).enumerate().map(|(i, (&count, &length))| count as usize * (usize::from(length) + distance_bits(i) as usize)).sum::<usize>()
            + (0..29).map(|i| letters[257 + i] as usize * usize::from(LENGTH_BITS[i])).sum::<usize>()
            + plan.iter().map(|one| usize::from(plan_lengths[one.0]) + one.2 as usize).sum::<usize>() + 74;
        if size / 8 >= data.len() + 5 {
            self.stored(data, last);
        } else {
            self.put(u32::from(last) | 2 << 1, 3);
            self.put(29, 5);
            self.put(29, 5);
            self.put(15, 4);
            ORDER.iter().for_each(|&place| self.put(plan_lengths[place].into(), 3));
            let codes = patterns(&plan_lengths);
            for (symbol, extra, count) in plan {
                self.put(codes[symbol].into(), plan_lengths[symbol].into());
                self.put(extra, count);
            }
            let (letter_codes, distance_codes) = (patterns(&letter_lengths), patterns(&distance_lengths));
            for token in tokens {
                match token {
                    Token::Letter(letter) => self.put(letter_codes[usize::from(letter)].into(), letter_lengths[usize::from(letter)].into()),
                    Token::Again(length, distance) => {
                        let (long, far) = (length_symbol(length), distance_symbol(distance));
                        self.put(letter_codes[257 + long].into(), letter_lengths[257 + long].into());
                        self.put((length - LENGTHS[long]).into(), LENGTH_BITS[long].into());
                        self.put(distance_codes[far].into(), distance_lengths[far].into());
                        self.put((distance - DISTANCES[far]).into(), distance_bits(far));
                    }
                }
            }
            self.put(letter_codes[256].into(), letter_lengths[256].into());
        }
        if last {
            self.put(0, (8 - self.count % 8) % 8);
        }
        self.before = all[all.len().saturating_sub(WINDOW)..].to_vec();
    }
    /// Was sich nicht packen lässt, steht einfach so da.
    fn stored(&mut self, data: &[u8], last: bool) {
        // Auch von nichts bleibt ein leerer Block, sonst fehlte das Ende.
        let mut rest = data;
        loop {
            let (part, after) = rest.split_at(rest.len().min(0xffff));
            self.put(u32::from(last && after.is_empty()), 3);
            self.put(0, (8 - self.count % 8) % 8);
            let length = part.len() as u32;
            self.put(length | (!length & 0xffff) << 16, 32);
            self.out.extend(part);
            if after.is_empty() {
                break;
            }
            rest = after;
        }
    }
}
