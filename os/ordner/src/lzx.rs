// SPDX-License-Identifier: GPL-2.0-or-later
//! Entpacken von LZX, wie es in Cabinet-Dateien steckt, nach Microsofts offener Beschreibung (MS-PATCH). Die Daten kommen in Rahmen,
//! jeder ergibt höchstens 32 KiB und beginnt an einer vollen Stelle. Fenster und Längen der Zeichen gelten über alle Rahmen hinweg.
use alloc::{vec, vec::Vec};

pub const FRAME: usize = 32 << 10;
/// Längen, die im Hauptcode selbst stehen. Längere haben einen eigenen.
const SHORT: usize = 7;
const LONG: usize = 249;
/// Nur im ersten Gigabyte werden Sprungziele umgerechnet.
const MOST_JUMPS: usize = 1 << 30;

/// Bits ab dem höchsten von je zwei Bytes. Hinter dem Ende stehen Nullen, wer sie wirklich braucht, scheitert in `skip`.
struct Bits<'a> {
    data: &'a [u8],
    at: usize,
    store: u64,
    count: u32,
}
impl Bits<'_> {
    fn fill(&mut self) {
        while self.count <= 48 && self.at < self.data.len() {
            let word = u64::from(self.data[self.at]) | u64::from(self.data.get(self.at + 1).copied().unwrap_or(0)) << 8;
            self.store |= word << (48 - self.count);
            (self.count, self.at) = (self.count + 16, self.at + 2);
        }
    }
    fn skip(&mut self, count: u32) -> Option<()> {
        self.count = self.count.checked_sub(count)?;
        self.store <<= count;
        Some(())
    }
    /// Höchstens 32
    fn take(&mut self, count: u32) -> Option<usize> {
        self.fill();
        let value = if count == 0 { 0 } else { self.store >> (64 - count) };
        self.skip(count)?;
        Some(value as usize)
    }
    /// Weiter bei den ganzen Bytes. Auch wer schon an einer vollen Stelle steht, überspringt zwei.
    fn bytes(&mut self) -> Option<()> {
        self.fill();
        self.skip(match self.count % 16 { 0 => 16, rest => rest })?;
        self.at -= self.count as usize / 8;
        (self.store, self.count) = (0, 0);
        Some(())
    }
}

/// Zu jeder Folge von 16 Bits das Zeichen, mit dem sie beginnt, und dessen Länge
struct Code {
    lengths: Vec<u8>,
    table: Vec<u16>,
}
const LENGTH_BITS: u32 = 5;
impl Code {
    fn new(symbols: usize) -> Self {
        Code { lengths: vec![0; symbols], table: Vec::new() }
    }
    fn build(&mut self) -> Option<()> {
        self.table.clear();
        for length in 1..=16 {
            for (symbol, _) in self.lengths.iter().enumerate().filter(|one| *one.1 == length) {
                let end = self.table.len() + (1 << (16 - length));
                if end > 1 << 16 {
                    return None; // nicht mehr eindeutig
                }
                self.table.resize(end, (symbol as u16) << LENGTH_BITS | u16::from(length));
            }
        }
        self.table.resize(1 << 16, 0);
        Some(())
    }
    fn read(&self, bits: &mut Bits) -> Option<usize> {
        bits.fill();
        let entry = *self.table.get((bits.store >> 48) as usize)?;
        if entry == 0 {
            return None;
        }
        bits.skip(u32::from(entry) & ((1 << LENGTH_BITS) - 1))?;
        Some(usize::from(entry >> LENGTH_BITS))
    }
}
/// Die Längen stehen als Unterschied zum vorigen Block da, selbst noch einmal gepackt.
fn read_lengths(bits: &mut Bits, lengths: &mut [u8]) -> Option<()> {
    let mut code = Code::new(20);
    for length in &mut code.lengths {
        *length = bits.take(4)? as u8;
    }
    code.build()?;
    let less = |old: u8, by: usize| ((usize::from(old) + 17 - by) % 17) as u8;
    let mut at = 0;
    while at < lengths.len() {
        let (count, value) = match code.read(bits)? {
            17 => (bits.take(4)? + 4, 0),
            18 => (bits.take(5)? + 20, 0),
            19 => {
                let count = bits.take(1)? + 4;
                let by = code.read(bits).filter(|&by| by < 17)?;
                (count, less(lengths[at], by))
            }
            by => (1, less(lengths[at], by)),
        };
        lengths.get_mut(at..at + count)?.fill(value);
        at += count;
    }
    Some(())
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Verbatim,
    Aligned,
    Stored,
}
pub struct Lzx {
    window: Vec<u8>,
    /// So viel ist insgesamt entpackt.
    done: usize,
    main: Code,
    long: Code,
    aligned: Code,
    /// Die letzten drei Abstände
    recent: [usize; 3],
    kind: Kind,
    /// Was vom laufenden Block noch fehlt, und ob danach ein Füllbyte steht
    left: usize,
    is_odd: bool,
    started: bool,
    /// Angegebene Größe des Programms. 0, wenn keine Sprungziele umgerechnet sind.
    program: usize,
    frame: Vec<u8>,
}
fn slot_bits(slot: usize) -> u32 {
    match slot {
        0..=3 => 0,
        4..=35 => slot as u32 / 2 - 1,
        _ => 17,
    }
}
impl Lzx {
    /// `window` ist die Größe des Fensters als Zweierpotenz, 15 bis 21.
    pub fn new(window: u32) -> Option<Self> {
        let slots = match window {
            15..=19 => window as usize * 2,
            20 => 42,
            21 => 50,
            _ => return None,
        };
        Some(Lzx { window: vec![0; 1 << window], done: 0, main: Code::new(256 + 8 * slots), long: Code::new(LONG), aligned: Code::new(8), recent: [1; 3],
            kind: Kind::Stored, left: 0, is_odd: false, started: false, program: 0, frame: Vec::with_capacity(FRAME) })
    }
    fn block(&mut self, bits: &mut Bits) -> Option<()> {
        self.kind = match bits.take(3)? {
            1 => Kind::Verbatim,
            2 => Kind::Aligned,
            3 => Kind::Stored,
            _ => return None,
        };
        self.left = bits.take(24)?;
        if self.kind == Kind::Stored {
            bits.bytes()?;
            for recent in &mut self.recent {
                *recent = u32::from_le_bytes(bits.data.get(bits.at..bits.at + 4)?.try_into().ok()?) as usize;
                bits.at += 4;
            }
            self.is_odd = self.left % 2 == 1;
            return Some(());
        }
        if self.kind == Kind::Aligned {
            for length in &mut self.aligned.lengths {
                *length = bits.take(3)? as u8;
            }
            self.aligned.build()?;
        }
        let (letters, matches) = self.main.lengths.split_at_mut(256);
        read_lengths(bits, letters)?;
        read_lengths(bits, matches)?;
        self.main.build()?;
        read_lengths(bits, &mut self.long.lengths)?;
        self.long.build()
    }
    fn distance(&mut self, slot: usize, bits: &mut Bits) -> Option<usize> {
        if slot < 3 {
            self.recent.swap(0, slot);
            return Some(self.recent[0]);
        }
        let count = slot_bits(slot);
        // Drei Anfänge entfallen auf die gemerkten Abstände.
        let start = (0..slot).map(|slot| 1usize << slot_bits(slot)).sum::<usize>() - 2;
        let more = if self.kind == Kind::Aligned && count >= 3 { bits.take(count - 3)? << 3 | self.aligned.read(bits)? } else { bits.take(count)? };
        self.recent = [start + more, self.recent[0], self.recent[1]];
        Some(start + more)
    }
    /// Entpackt einen Rahmen zu genau `size` Bytes. Nach einem Fehler ist nichts mehr zu gebrauchen.
    pub fn frame(&mut self, data: &[u8], size: usize) -> Option<&[u8]> {
        if size > FRAME {
            return None;
        }
        let mut bits = Bits { data, at: 0, store: 0, count: 0 };
        if !core::mem::replace(&mut self.started, true) && bits.take(1)? == 1 {
            self.program = bits.take(32)?;
        }
        let mask = self.window.len() - 1;
        let start = self.done;
        let end = start + size;
        while self.done < end {
            if self.left == 0 {
                if core::mem::take(&mut self.is_odd) {
                    bits.at += 1;
                }
                self.block(&mut bits)?;
                continue;
            }
            if self.kind == Kind::Stored {
                let count = self.left.min(end - self.done);
                for &byte in bits.data.get(bits.at..bits.at + count)? {
                    self.window[self.done & mask] = byte;
                    self.done += 1;
                }
                (bits.at, self.left) = (bits.at + count, self.left - count);
                continue;
            }
            let symbol = self.main.read(&mut bits)?;
            if symbol < 256 {
                self.window[self.done & mask] = symbol as u8;
                (self.done, self.left) = (self.done + 1, self.left - 1);
                continue;
            }
            let (short, slot) = ((symbol - 256) % 8, (symbol - 256) / 8);
            let length = 2 + short + if short == SHORT { self.long.read(&mut bits)? } else { 0 };
            let distance = self.distance(slot, &mut bits)?;
            // Nichts reicht über den Rahmen, den Block oder das Fenster hinaus.
            if length > end - self.done || length > self.left || distance == 0 || distance > self.done.min(self.window.len()) {
                return None;
            }
            for at in self.done..self.done + length {
                self.window[at & mask] = self.window[(at - distance) & mask];
            }
            (self.done, self.left) = (self.done + length, self.left - length);
        }
        // Im Fenster bleibt alles, wie es war, zurückgerechnet wird nur die Ausgabe.
        self.frame.clear();
        self.frame.extend((start..end).map(|at| self.window[at & mask]));
        if self.program != 0 && start < MOST_JUMPS {
            jumps(&mut self.frame, start, self.program);
        }
        Some(&self.frame)
    }
}
/// Hinter jedem 0xe8 steht statt der Entfernung das Ziel. Das packt sich besser, für das Programm muss es wieder zurück.
fn jumps(frame: &mut [u8], start: usize, program: usize) {
    let (mut at, end) = (0, frame.len().saturating_sub(10));
    while at < end {
        if frame[at] != 0xe8 {
            at += 1;
            continue;
        }
        let here = (start + at) as i64;
        let place = &mut frame[at + 1..at + 5];
        let target = i64::from(i32::from_le_bytes([place[0], place[1], place[2], place[3]]));
        if (-here..program as i64).contains(&target) {
            let away = if target >= 0 { target - here } else { target + program as i64 };
            place.copy_from_slice(&(away as i32).to_le_bytes());
        }
        at += 5;
    }
}
