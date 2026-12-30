// SPDX-License-Identifier: GPL-2.0-or-later
//! Wie lange dauert es noch? Bekommt nur Messwerte und gibt Balken, Zeit und Verlauf zurück, ohne Fenster und ohne Uhr.
//!
//! Gerechnet wird mit zwei Preisen, Zeit je Datei und Zeit je Byte. „Rest durch bisheriges Tempo“ geht schief, sobald erst kleine und
//! dann große Dateien kommen. Wie gut das ist, steht im Plan unter „Ladeanzeigen und Restzeit“.
#![no_std]
extern crate alloc;
#[cfg(test)]
extern crate std;
#[cfg(test)]
mod test;

use alloc::{format, string::String, vec::Vec};

/// Preis je Datei in Millisekunden und je Byte ebenso
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Price {
    pub file: f64,
    pub byte: f64,
}
const MIB: f64 = 1048576.0;
/// Von einem fremden Gerät ist nichts bekannt, dann gilt etwas Mittleres.
const USUAL: Price = Price { file: 1.0, byte: 1000.0 / (100.0 * MIB) };
impl Price {
    /// Zum Merken: Mikrosekunden je Datei, Nanosekunden je KiB
    pub fn pack(self) -> [u32; 2] {
        [(self.file * 1e3) as u32, (self.byte * 1024.0 * 1e6) as u32]
    }
    pub fn unpack([file, byte]: [u32; 2]) -> Option<Price> {
        (byte > 0).then(|| Price { file: f64::from(file.max(1)) / 1e3, byte: f64::from(byte) / 1024.0 / 1e6 })
    }
}

/// So weit ist es: fertige Dateien und Bytes
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Amount {
    pub files: u64,
    pub bytes: u64,
}
/// Ein Stück des Verlaufs: gemessen von `from` bis `to`, in Millisekunden Arbeitszeit
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    pub from: u64,
    pub to: u64,
    pub done: Amount,
}
/// Länger wird der Verlauf nie. Ist er voll, werden je zwei Stücke eins.
const PIECES: usize = 160;
/// Öfter wird nicht gemessen, sonst zählt vor allem, wann das System gerade Zeit hatte.
const STEP: u64 = 100;
/// So lange muss eine neue Schätzung abweichen, bis sie zu sehen ist. Ganz am Anfang geht es schneller.
const PATIENCE: u64 = 3000;
/// Vorher wäre es geraten.
const FIRST: u64 = 1500;

/// Was gerade da steht
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Time {
    /// Restzeit in Millisekunden, wahrscheinlich dazwischen
    pub low: u64,
    pub high: u64,
}
#[derive(Clone, Debug)]
pub struct Estimate {
    known: Price,
    /// So viel wiegt der Anfangswert, in Millisekunden Erfahrung
    trust: f64,
    seen: (u64, Amount),
    all: Amount,
    /// Gewichtete Summen: Dateien², Dateien × Bytes, Bytes², Dateien × Zeit, Bytes × Zeit
    sums: [f64; 5],
    price: Price,
    /// Wie weit die letzten Messungen neben dem Preis lagen, als Anteil
    noise: f64,
    /// Anteil der Zeit, 0 bis 1. Er geht nie zurück.
    share: f64,
    /// Wann es fertig ist, so wie es gerade da steht, und seit wann die Schätzung davon abweicht
    end: Option<f64>,
    apart: Option<u64>,
    /// Bester Preis je Byte, der eine Weile galt. Daran zeigt sich, ob es langsamer geworden ist.
    best: Option<f64>,
    slower: bool,
    first: Option<Time>,
    pieces: Vec<Piece>,
    wide: u64,
}
impl Estimate {
    pub fn new(known: Option<Price>) -> Estimate {
        let trust = if known.is_some() { 500.0 } else { 20.0 };
        let known = known.unwrap_or(USUAL);
        Estimate { known, trust, seen: (0, Amount::default()), all: Amount::default(), sums: [0.0; 5], price: known, noise: 0.0, share: 0.0, end: None, apart: None,
            best: None, slower: false, first: None, pieces: Vec::new(), wide: STEP }
    }
    /// Neuer Stand nach `time` Millisekunden Arbeit, Pausen zählen nicht mit.
    pub fn see(&mut self, time: u64, done: Amount, all: Amount) {
        self.all = all;
        let step = time.saturating_sub(self.seen.0);
        if step < STEP && (step == 0 || done != all) {
            return;
        }
        // Übersprungenes fällt heraus, dann kann es auch weniger werden.
        let new = Amount { files: done.files.saturating_sub(self.seen.1.files), bytes: done.bytes.saturating_sub(self.seen.1.bytes) };
        if new != Amount::default() {
            self.learn(step as f64, new);
            self.keep(Piece { from: self.seen.0, to: time, done: new });
            self.seen = (time, done);
        }
        self.settle(time, step.min(STEP * 10));
    }
    fn learn(&mut self, step: f64, new: Amount) {
        let (files, bytes) = (new.files as f64, new.bytes as f64);
        let told = self.price.file * files + self.price.byte * bytes;
        let keep = half(step / 5000.0);
        self.noise = self.noise * keep + (1.0 - keep) * ((step - told) / step).abs().min(1.0);
        // Jede Sekunde zählt gleich viel. Nach Menge gewogen, bestimmten die schnellen Augenblicke alles, und bei langsamen stünde „Gleich fertig“ da.
        let much = self.known.file * files + self.known.byte * bytes;
        let much = much * much / step;
        for (sum, new) in self.sums.iter_mut().zip([files * files / much, files * bytes / much, bytes * bytes / much, files * step / much, bytes * step / much]) {
            *sum = *sum * keep + new;
        }
        let [ff, fb, bb, ft, bt] = self.sums;
        let (pf, pb) = self.weight();
        let (ff, bb, ft, bt) = (ff + pf, bb + pb, ft + pf * self.known.file, bt + pb * self.known.byte);
        let under = ff * bb - fb * fb;
        let (file, byte) = ((ft * bb - bt * fb) / under, (bt * ff - ft * fb) / under);
        self.price = if file < 0.0 { Price { file: 0.0, byte: bt / bb } } else if byte < 0.0 { Price { file: ft / ff, byte: 0.0 } } else { Price { file, byte } };
    }
    fn weight(&self) -> (f64, f64) {
        (self.trust / (self.known.file * self.known.file), self.trust / (self.known.byte * self.known.byte))
    }
    fn keep(&mut self, piece: Piece) {
        match self.pieces.last_mut() {
            Some(last) if piece.to - last.from <= self.wide => {
                (last.to, last.done.files, last.done.bytes) = (piece.to, last.done.files + piece.done.files, last.done.bytes + piece.done.bytes);
            }
            _ => self.pieces.push(piece),
        }
        if self.pieces.len() > PIECES {
            self.wide *= 2;
            self.pieces = self.pieces.chunks(2).map(|two| {
                let last = two[two.len() - 1];
                Piece { from: two[0].from, to: last.to, done: two.iter().fold(Amount::default(), |sum, one| Amount { files: sum.files + one.done.files, bytes: sum.bytes + one.done.bytes }) }
            }).collect();
        }
    }
    fn left(&self) -> (f64, f64) {
        let left = Amount { files: self.all.files.saturating_sub(self.seen.1.files), bytes: self.all.bytes.saturating_sub(self.seen.1.bytes) };
        (self.price.file * left.files as f64, self.price.byte * left.bytes as f64)
    }
    /// Um welchen Anteil es daneben liegen kann
    fn doubt(&self) -> f64 {
        let ((file, byte), (pf, pb)) = (self.left(), self.weight());
        // Was in diesem Auftrag noch kaum vorkam, ist nur geraten.
        let guess = file * pf / (self.sums[0] + pf) + byte * pb / (self.sums[2] + pb);
        let strange = self.trust < 100.0;
        let guess = guess / (file + byte).max(1.0) * if strange { 1.0 } else { 0.4 };
        // Ein fremdes Gerät zeigt sich in den ersten Sekunden oft schneller, als es ist.
        let early = if strange { 0.45 * (1.0 - self.seen.0 as f64 / 8000.0).max(0.0) } else { 0.0 };
        (guess + early + self.noise * 0.5).min(0.8)
    }
    /// Zieht nach, was zu sehen ist.
    fn settle(&mut self, time: u64, step: u64) {
        let (file, byte) = self.left();
        let left = file + byte;
        if left <= 0.0 {
            self.share = 1.0;
            return;
        }
        // Der Balken geht immer so schnell, dass er mit der Schätzung ankommt. Dauert es länger, wird er nur langsamer.
        // Am Anfang hält er sich an das, was es höchstens dauern kann, sonst wäre er voll, bevor es fertig ist.
        let most = left * (1.0 + 2.0 * self.doubt());
        let true_share = time as f64 / (time as f64 + most);
        let speed = if self.share > true_share { 0.35 } else { 1.0 };
        self.share += (1.0 - self.share) * (speed * step as f64 / (most + step as f64));
        if self.sums[2] > 0.0 && time > 5000 {
            let worse = self.price.byte > 1.6 * *self.best.get_or_insert(self.price.byte);
            self.best = self.best.map(|best| best.min(self.price.byte));
            self.slower = worse && byte > file;
        }
        if time < FIRST {
            return;
        }
        let now = time as f64;
        let end = now + left;
        match self.end {
            None => {
                self.end = Some(end);
                self.first = self.time(time);
            }
            Some(shown) if (end - shown).abs() > (0.15 * left).max(2000.0) => {
                let since = *self.apart.get_or_insert(time);
                if time - since >= (time / 4).min(PATIENCE) {
                    (self.end, self.apart) = (Some(end), None);
                }
            }
            Some(_) => self.apart = None,
        }
    }
    /// Anteil der Zeit von 0 bis `whole`
    pub fn share(&self, whole: u64) -> u64 {
        ((self.share * whole as f64) as u64).min(whole)
    }
    /// Restzeit nach `time` Millisekunden Arbeit. `None` = noch wäre sie geraten
    pub fn time(&self, time: u64) -> Option<Time> {
        let left = (self.end? - time as f64).max(0.0);
        let doubt = self.doubt();
        Some(if doubt < 0.3 { Time { low: left as u64, high: left as u64 } } else { Time { low: (left * (1.0 - doubt * 0.6)) as u64, high: (left * (1.0 + doubt)) as u64 } })
    }
    /// Die erste Schätzung, zum Vergleichen
    pub fn first(&self) -> Option<Time> {
        self.first
    }
    /// Ist es deutlich langsamer als am Anfang?
    pub fn slower(&self) -> bool {
        self.slower
    }
    /// Das lohnt sich für das nächste Mal zu merken. Kurze Aufträge sagen zu wenig.
    pub fn learned(&self) -> Option<Price> {
        (self.seen.0 > 2000 && self.price.byte > 0.0).then_some(self.price)
    }
    pub fn price(&self) -> Price {
        self.price
    }
    pub fn pieces(&self) -> &[Piece] {
        &self.pieces
    }
}
/// 0,5 hoch `x`, für `x` ab 0
fn half(x: f64) -> f64 {
    let whole = x as u32;
    if whole > 60 {
        return 0.0;
    }
    let part = (x - f64::from(whole)) * core::f64::consts::LN_2;
    let part = 1.0 / (1.0 + part * (1.0 + part / 2.0 * (1.0 + part / 3.0 * (1.0 + part / 4.0 * (1.0 + part / 5.0)))));
    part / (1u64 << whole) as f64
}

/// Grob gerundet: Zahl und Einheit
fn rough(time: u64) -> (u64, usize) {
    match time.div_ceil(1000) {
        seconds @ 0..=55 => (seconds.div_ceil(10).max(1) * 10, 0),
        seconds @ 56..=3540 => (seconds.div_ceil(60), 1),
        seconds => (seconds.div_ceil(3600), 2),
    }
}
const UNITS: [(&str, &str); 3] = [("Sekunde", "Sekunden"), ("Minute", "Minuten"), ("Stunde", "Stunden")];
fn amount((count, unit): (u64, usize)) -> String {
    format!("{count} {}", if count == 1 { UNITS[unit].0 } else { UNITS[unit].1 })
}
impl Time {
    /// „3 Minuten“ oder „2 bis 5 Minuten“
    pub fn words(self) -> String {
        let (low, high) = (rough(self.low), rough(self.high));
        if low == high { amount(low) } else if low.1 == high.1 { format!("{} bis {}", low.0, amount(high)) } else { format!("{} bis {}", amount(low), amount(high)) }
    }
    /// Der ganze Satz
    pub fn text(self) -> String {
        if self.high < 10_000 { "Gleich fertig".into() } else if rough(self.low) == rough(self.high) { format!("Noch etwa {}", self.words()) } else { format!("Noch {}", self.words()) }
    }
}
