// SPDX-License-Identifier: GPL-2.0-or-later
//! Liest Klänge aus WAV-Dateien und bringt sie auf die eine Form des Mischers: 48000 Paare in der Sekunde zu je 16 Bit.
//! Die Datei kann von irgendwem kommen, deshalb wird jede Zahl darin geprüft.
use alloc::vec::Vec;

const RATE: u64 = 48_000;
/// Länger ist kein Klang des Systems. So belegt eine verirrte Aufnahme nicht den Speicher.
pub const LONGEST: usize = 60 * RATE as usize;

struct Form {
    channels: usize,
    rate: u64,
    /// Bytes je Wert
    wide: usize,
}
fn form(part: &[u8]) -> Option<Form> {
    let short = |at: usize| Some(u16::from_le_bytes(part.get(at..at + 2)?.try_into().ok()?));
    let kind = short(0)?;
    // Bei der erweiterten Form steht dahinter, was wirklich darin ist.
    let plain = kind == 1 || kind == 0xfffe && short(24)? == 1;
    let (channels, bits) = (usize::from(short(2)?), usize::from(short(14)?));
    let rate = u32::from_le_bytes(part.get(4..8)?.try_into().ok()?).into();
    (plain && (1..=8).contains(&channels) && matches!(bits, 8 | 16 | 24 | 32) && (4_000..=384_000).contains(&rate)).then_some(Form { channels, rate, wide: bits / 8 })
}
/// Ein Wert mit 16 Bit
fn value(bytes: &[u8]) -> i32 {
    match *bytes {
        [one] => (i32::from(one) - 128) << 8,
        [.., low, high] => i32::from(i16::from_le_bytes([low, high])),
        [] => 0,
    }
}
/// Nimmt Paare in irgendeinem Takt und legt sie im Takt des Mischers ab. Dazwischen geht es gerade weiter.
pub struct Slow {
    rate: u64,
    most: usize,
    last: [i32; 2],
    /// So viele kamen schon.
    count: u64,
    all: Vec<[i16; 2]>,
}
impl Slow {
    pub fn new(rate: u64, most: usize) -> Option<Slow> {
        (rate > 0).then_some(Slow { rate, most, last: [0; 2], count: 0, all: Vec::new() })
    }
    pub fn is_full(&self) -> bool {
        self.all.len() >= self.most
    }
    pub fn add(&mut self, pair: [i32; 2]) {
        // Alle neuen Stellen zwischen dem letzten und diesem
        while !self.is_full() && self.all.len() as u64 * self.rate <= self.count * RATE {
            let place = self.all.len() as u64 * self.rate;
            let part = (place + RATE - self.count * RATE) as i64;
            let (from, whole) = (if self.count == 0 { pair } else { self.last }, RATE as i64);
            if self.all.try_reserve(1).is_err() {
                self.most = self.all.len();
                return;
            }
            self.all.push([0, 1].map(|side| ((i64::from(from[side]) * (whole - part) + i64::from(pair[side]) * part) / whole).clamp(-32_768, 32_767) as i16));
        }
        (self.last, self.count) = (pair, self.count + 1);
    }
    pub fn finish(self) -> Option<Vec<[i16; 2]>> {
        (!self.all.is_empty()).then_some(self.all)
    }
}
/// `None`, wenn es keine WAV-Datei ist oder eine Art, die hier niemand kennt
pub fn read(bytes: &[u8]) -> Option<Vec<[i16; 2]>> {
    read_up_to(bytes, LONGEST)
}
/// Dasselbe für eine Aufnahme, aus der erst noch ein Klang wird. Höchstens `most` Paare
pub fn read_up_to(bytes: &[u8], most: usize) -> Option<Vec<[i16; 2]>> {
    if bytes.get(..4)? != b"RIFF" || bytes.get(8..12)? != b"WAVE" {
        return None;
    }
    let (mut rest, mut known) = (&bytes[12..], None);
    let (form, data) = loop {
        let (name, long) = (rest.get(..4)?, u32::from_le_bytes(rest.get(4..8)?.try_into().ok()?) as usize);
        let body = &rest[8..];
        let part = &body[..long.min(body.len())];
        match name {
            b"fmt " => known = Some(form(part)?),
            b"data" => break (known?, part),
            _ => {}
        }
        rest = body.get(long.checked_add(long % 2)?..)?;
    };
    let frame = form.channels * form.wide;
    let count = data.len() / frame;
    let pair = |at: usize| {
        let at = at.min(count - 1) * frame;
        // Mehr als zwei Kanäle: Die ersten beiden sind immer links und rechts.
        [0, 1].map(|side| {
            let from = at + side.min(form.channels - 1) * form.wide;
            value(&data[from..from + form.wide])
        })
    };
    let long = usize::try_from(count as u64 * RATE / form.rate).ok()?.min(most);
    let mut all = Vec::new();
    all.try_reserve_exact(long).ok()?;
    all.extend((0..long as u64).map(|at| {
        // Dazwischen geht es gerade weiter.
        let place = at * form.rate;
        let (whole, part) = ((place / RATE) as usize, (place % RATE) as i64);
        let (from, to) = (pair(whole), if part == 0 { [0; 2] } else { pair(whole + 1) });
        [0, 1].map(|side| ((i64::from(from[side]) * (RATE as i64 - part) + i64::from(to[side]) * part) / RATE as i64) as i16)
    }));
    Some(all)
}
