// SPDX-License-Identifier: GPL-2.0-or-later
//! Liest Signaturen in den Textformaten von ClamAV und sucht damit in Dateien. Nach der Doku des Formats geschrieben, ohne Code von dort.
//!
//! - `.hdb` und `.hsb`: Prüfsummen ganzer Dateien, `Summe:Größe:Name`
//! - `.mdb` und `.msb`: Prüfsummen einzelner Abschnitte von Programmen, `Größe:Summe:Name`
//! - `.ndb`: Muster aus Bytes, `Name:Ziel:Stelle:Muster`
//!
//! Im Speicher steht je Signatur nur ein Vorfilter: etwa drei Bytes je Prüfsumme, zwölf je Muster. Schlägt er an, wird die Zeile in der Datei
//! nachgelesen. Was hier jemand prüft, kann absichtlich kaputt sein, deshalb hat jede Suche eine Obergrenze.
#![cfg_attr(not(test), no_std)]
extern crate alloc;

mod pattern;
mod program;
#[cfg(any(test, feature = "probe"))]
pub mod tests;

use alloc::{string::String, vec, vec::Vec};
use krypto::{hash::{Hash, Sha256}, old::{Md5, Sha1}};
use pattern::Pattern;
use program::Program;

/// Etwas zum Lesen: die Datei, die geprüft wird, oder eine mit Signaturen
pub trait Source {
    fn size(&self) -> u64;
    /// Liest ab `at` und liefert, wie viele Bytes es waren. Weniger als gewünscht gibt es nur am Ende. `None`: Es geht nicht mehr.
    fn read(&mut self, at: u64, to: &mut [u8]) -> Option<usize>;
}

const PIECE: usize = 64 << 10;
/// Längere Zeilen sind keine Signaturen.
const LONGEST: usize = 32 << 10;
/// So viele Bits je Prüfsumme hat der Vorfilter. Damit schlägt er bei etwa jeder 400. Datei falsch an.
const BITS: u64 = 16;
/// Kürzer ist keine Zeile mit einer Prüfsumme.
const SHORTEST: u64 = 36;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Files,
    Sections,
    Patterns,
}
impl Kind {
    pub fn of(name: &str) -> Option<Self> {
        match name.rsplit_once('.')?.1.to_ascii_lowercase().as_str() {
            "hdb" | "hsb" => Some(Kind::Files),
            "mdb" | "msb" => Some(Kind::Sections),
            "ndb" => Some(Kind::Patterns),
            _ => None,
        }
    }
}

/// Merkt sich viele Prüfsummen auf wenig Platz. Sagt manchmal fälschlich ja, nie fälschlich nein.
#[derive(Default)]
struct Filter {
    bits: Vec<u64>,
    /// Kommen MD5, SHA-1 und SHA-256 darin vor?
    lengths: [bool; 3],
    /// Zu welchen Größen es etwas gibt, ein Bit für alle mit demselben Rest. Leer: noch keine
    sizes: Vec<u64>,
}
impl Filter {
    const SIZES: u64 = 1 << 16;
    /// Lohnt sich das Rechnen bei so vielen Bytes überhaupt?
    fn knows(&self, size: u64) -> bool {
        let at = size % Self::SIZES;
        self.sizes.get(at as usize / 64).is_some_and(|word| word & 1 << (at % 64) != 0)
    }
    fn grow(&mut self, bytes: u64) -> Option<()> {
        let words = (bytes / SHORTEST + 1).checked_mul(BITS)?.div_ceil(64) as usize;
        self.bits.try_reserve_exact(words).ok()?;
        self.bits.resize(words, 0);
        Some(())
    }
    fn places(&self, sum: &[u8]) -> [(usize, u64); 4] {
        let all = self.bits.len() as u64 * 64;
        core::array::from_fn(|i| {
            let word = u32::from_le_bytes([sum[4 * i], sum[4 * i + 1], sum[4 * i + 2], sum[4 * i + 3]]);
            // Verteilt 32 Bit gleichmäßig auf den ganzen Filter.
            let bit = u64::from(word) * all >> 32;
            ((bit / 64) as usize, 1 << (bit % 64))
        })
    }
    fn add(&mut self, sum: &[u8], size: Option<u64>) {
        self.sizes.resize(Self::SIZES as usize / 64, 0);
        match size.map(|size| size % Self::SIZES) {
            Some(at) => self.sizes[at as usize / 64] |= 1 << (at % 64),
            None => self.sizes.fill(u64::MAX),
        }
        self.lengths[which(sum.len())] = true;
        self.places(sum).into_iter().for_each(|(word, bit)| self.bits[word] |= bit);
    }
    fn has(&self, sum: &[u8]) -> bool {
        self.lengths[which(sum.len())] && self.places(sum).into_iter().all(|(word, bit)| self.bits[word] & bit != 0)
    }
}
fn which(length: usize) -> usize {
    match length {
        16 => 0,
        20 => 1,
        _ => 2,
    }
}

/// Alle Prüfsummen, die gerade jemand braucht
struct Sums(Option<Md5>, Option<Sha1>, Option<Sha256>);
impl Sums {
    fn new(filter: &Filter) -> Self {
        let [md5, sha1, sha256] = filter.lengths;
        Sums(md5.then(Md5::default), sha1.then(Sha1::default), sha256.then(Sha256::default))
    }
    fn add(&mut self, bytes: &[u8]) {
        if let Some(sum) = &mut self.0 { sum.add(bytes) }
        if let Some(sum) = &mut self.1 { sum.add(bytes) }
        if let Some(sum) = &mut self.2 { sum.add(bytes) }
    }
    fn finish(self) -> Vec<Vec<u8>> {
        [self.0.map(|sum| sum.finish().as_ref().to_vec()), self.1.map(|sum| sum.finish().as_ref().to_vec()), self.2.map(|sum| sum.finish().as_ref().to_vec())]
            .into_iter().flatten().collect()
    }
}

/// Alles, was im Speicher bleibt
#[derive(Default)]
pub struct Base {
    files: Filter,
    sections: Filter,
    /// Vier Bytes aus dem Muster, in welcher Datei es steht und ab wo. Sortiert
    anchors: Vec<(u32, u8, u32)>,
    /// Ein Bit für je 4096 Anker. Die allermeisten Stellen einer Datei fallen schon hier heraus.
    quick: Vec<u64>,
    kinds: Vec<Kind>,
    /// Gelesene Signaturen, und wie viele Zeilen dieser Leser nicht versteht
    pub count: u32,
    pub skipped: u32,
}

/// Ruft `visit` für jede Zeile mit ihrer Stelle auf, bis es `true` liefert.
fn lines(source: &mut dyn Source, mut at: u64, mut visit: impl FnMut(u64, &str) -> bool) -> Option<()> {
    let (mut rest, mut piece) = (Vec::new(), vec![0; PIECE]);
    let mut start = at;
    // Mitten in einer zu langen Zeile
    let mut skipping = false;
    loop {
        let count = source.read(at, &mut piece)?;
        at += count as u64;
        let mut left = &piece[..count];
        while let Some(end) = left.iter().position(|&byte| byte == b'\n') {
            rest.extend_from_slice(&left[..end]);
            left = &left[end + 1..];
            let line = core::str::from_utf8(&rest).map(str::trim).unwrap_or("?");
            if !core::mem::take(&mut skipping) && visit(start, line) {
                return Some(());
            }
            rest.clear();
            start = at - left.len() as u64;
        }
        rest.extend_from_slice(left);
        if rest.len() > LONGEST {
            skipping = true;
            rest.clear();
        }
        if count < piece.len() {
            if !skipping && !rest.is_empty() {
                visit(start, core::str::from_utf8(&rest).map(str::trim).unwrap_or("?"));
            }
            return Some(());
        }
    }
}
fn hex(text: &str) -> Option<Vec<u8>> {
    let half = |byte: u8| char::from(byte).to_digit(16).map(|value| value as u8);
    text.as_bytes().chunks(2).map(|pair| Some(half(pair[0])? << 4 | half(*pair.get(1)?)?)).collect()
}
/// Prüfsumme, Größe (`None`: egal) und Name aus einer Zeile
fn sum_line(line: &str, kind: Kind) -> Option<(Vec<u8>, Option<u64>, &str)> {
    let mut parts = line.split(':');
    let (first, second, name) = (parts.next()?, parts.next()?, parts.next()?);
    let (sum, size) = if kind == Kind::Files { (first, second) } else { (second, first) };
    let size = if size == "*" { None } else { Some(size.parse().ok()?) };
    Some((hex(sum).filter(|sum| [16, 20, 32].contains(&sum.len()))?, size, name))
}
/// Namen landen in Meldungen und Protokollen, also nur gewöhnliche Zeichen.
fn tidy(name: &str) -> String {
    name.chars().filter(|c| c.is_ascii_graphic()).take(80).collect()
}

impl Base {
    /// Nimmt eine Datei mit Signaturen auf. Beim Prüfen muss sie an derselben Stelle der Liste stehen wie hier. `None`: Sie ließ sich nicht lesen, oder
    /// der Speicher reicht nicht.
    pub fn load(&mut self, kind: Kind, source: &mut dyn Source) -> Option<()> {
        let number = u8::try_from(self.kinds.len()).ok()?;
        self.kinds.push(kind);
        let (mut count, mut skipped, mut full) = (0, 0, false);
        if kind == Kind::Patterns {
            let anchors = &mut self.anchors;
            lines(source, 0, |at, line| {
                if line.is_empty() || line.starts_with('#') {
                    return false;
                }
                match Pattern::read(line).and_then(|(pattern, _)| Some((pattern.anchor, u32::try_from(at).ok()?))) {
                    Some((anchor, at)) => {
                        full = anchors.try_reserve(1).is_err();
                        if !full {
                            anchors.push((anchor, number, at));
                            count += 1;
                        }
                    }
                    None => skipped += 1,
                }
                full
            })?;
            anchors.sort_unstable();
            anchors.shrink_to_fit();
            self.quick = vec![0; 1 << 14];
            anchors.iter().for_each(|anchor| self.quick[(anchor.0 >> 18) as usize] |= 1 << (anchor.0 >> 12 & 63));
        } else {
            let filter = if kind == Kind::Files { &mut self.files } else { &mut self.sections };
            // Jede Art kann in mehreren Dateien stehen, dann muss der Filter vorher für alle reichen, siehe `expect`.
            if filter.bits.is_empty() {
                filter.grow(source.size())?;
            }
            lines(source, 0, |_, line| {
                if line.is_empty() || line.starts_with('#') {
                    return false;
                }
                match sum_line(line, kind) {
                    Some((sum, size, _)) => {
                        filter.add(&sum, size);
                        count += 1;
                    }
                    None => skipped += 1,
                }
                false
            })?;
        }
        self.count += count;
        self.skipped += skipped;
        (!full).then_some(())
    }
    /// Wie groß alle Dateien einer Art zusammen sind. Kommt vor dem ersten `load`.
    pub fn expect(&mut self, kind: Kind, bytes: u64) -> Option<()> {
        match kind {
            Kind::Files => self.files.grow(bytes),
            Kind::Sections => self.sections.grow(bytes),
            Kind::Patterns => Some(()),
        }
    }
    /// So viel Speicher belegen die Vorfilter.
    pub fn memory(&self) -> usize {
        8 * [&self.files, &self.sections].iter().map(|filter| filter.bits.len() + filter.sizes.len()).sum::<usize>() + 8 * self.quick.len() + self.anchors.capacity() * size_of::<(u32, u8, u32)>()
    }

    /// Sucht in `file`. `sources` sind die Dateien mit Signaturen in der Reihenfolge von `load`. `Ok(None)`: nichts gefunden, `Err`: Lesen ging nicht, oder es wäre zu viel Arbeit.
    pub fn scan<S: Source>(&self, file: &mut dyn Source, sources: &mut [S]) -> Result<Option<String>, ()> {
        if self.count == 0 {
            return Ok(None);
        }
        let size = file.size();
        let nothing = Filter::default();
        let mut window = Window::new(file);
        let program = Program::read(&mut window);
        let mut whole = Sums::new(if self.files.knows(size) { &self.files } else { &nothing });
        let mut sections: Vec<(u64, u64, Sums)> = Vec::new();
        if let Some(program) = program.as_ref().filter(|_| self.sections.lengths.contains(&true)) {
            // Überlappen sich viele, liefe dasselbe hundertmal durch die Rechnung.
            let mut left = 4 * size;
            for &(start, length) in &program.sections {
                if length != 0 && self.sections.knows(length) && start.checked_add(length).is_some_and(|end| end <= size) {
                    // Echte Programme kommen da nie hin. Den Rest auszulassen und „sauber“ zu sagen wäre gelogen.
                    left = left.checked_sub(length).ok_or(())?;
                    sections.push((start, start + length, Sums::new(&self.sections)));
                }
            }
        }
        let kind = pattern::target(&mut window, program.is_some());
        let mut budget = pattern::budget(size);
        // Zuletzt gelesene Muster, denn oft schlägt dasselbe viele Male an.
        let mut known: Vec<(u8, u32, Pattern, String)> = Vec::new();
        if self.anchors.is_empty() && sections.is_empty() && !self.files.knows(size) {
            return Ok(None); // Das meiste muss niemand auch nur lesen.
        }
        let mut piece = vec![0; PIECE];
        let (mut at, mut last) = (0u64, 0u32);
        while at < size {
            let wanted = piece.len().min((size - at) as usize);
            let count = window.file.read(at, &mut piece[..wanted]).ok_or(())?;
            if count == 0 {
                break; // inzwischen gekürzt, das Ergebnis zählt dann ohnehin nicht
            }
            let bytes = &piece[..count];
            whole.add(bytes);
            for (start, end, sums) in &mut sections {
                let (from, to) = ((*start).max(at), (*end).min(at + count as u64));
                if from < to {
                    sums.add(&bytes[(from - at) as usize..(to - at) as usize]);
                }
            }
            if !self.anchors.is_empty() {
                for (i, &byte) in bytes.iter().enumerate() {
                    last = last << 8 | u32::from(byte);
                    if self.quick[(last >> 18) as usize] & 1 << (last >> 12 & 63) == 0 || at + (i as u64) < 3 {
                        continue;
                    }
                    let first = self.anchors.partition_point(|anchor| anchor.0 < last);
                    for &(_, source, line) in self.anchors[first..].iter().take_while(|anchor| anchor.0 == last) {
                        if !known.iter().any(|one| (one.0, one.1) == (source, line)) {
                            budget = budget.saturating_sub(pattern::LOOK_UP);
                            if known.len() == 64 {
                                known.remove(0);
                            }
                            lines(sources.get_mut(usize::from(source)).ok_or(())?, line.into(), |_, text| {
                                known.extend(Pattern::read(text).map(|(pattern, name)| (source, line, pattern, tidy(name))));
                                true
                            }).ok_or(())?;
                        }
                        let Some(one) = known.iter().find(|one| (one.0, one.1) == (source, line)) else { continue };
                        if one.2.matches(&mut window, at + i as u64 - 3, kind, program.as_ref(), &mut budget) {
                            return Ok(Some(one.3.clone()));
                        }
                        if budget == 0 {
                            return Err(()); // „Sauber“ wäre gelogen.
                        }
                    }
                }
            }
            at += count as u64;
        }
        for sum in whole.finish() {
            if self.files.has(&sum) {
                if let Some(name) = self.look_up(Kind::Files, &sum, size, sources)? {
                    return Ok(Some(name));
                }
            }
        }
        for (start, end, sums) in sections {
            for sum in sums.finish() {
                if self.sections.has(&sum) {
                    if let Some(name) = self.look_up(Kind::Sections, &sum, end - start, sources)? {
                        return Ok(Some(name));
                    }
                }
            }
        }
        Ok(None)
    }
    /// Der Vorfilter schlug an. Ob es stimmt, steht in der Datei.
    fn look_up<S: Source>(&self, kind: Kind, wanted: &[u8], size: u64, sources: &mut [S]) -> Result<Option<String>, ()> {
        let mut found = None;
        for (_, source) in self.kinds.iter().zip(sources).filter(|(own, _)| **own == kind) {
            lines(source, 0, |_, line| {
                if let Some((sum, expected, name)) = sum_line(line, kind) {
                    if sum == wanted && expected.is_none_or(|expected| expected == size) {
                        found = Some(tidy(name));
                    }
                }
                found.is_some()
            }).ok_or(())?;
            if found.is_some() {
                break;
            }
        }
        Ok(found)
    }
}

/// Ein Ausschnitt der Datei, damit nicht jedes Byte einzeln geholt wird
struct Window<'a> {
    file: &'a mut dyn Source,
    start: u64,
    bytes: Vec<u8>,
}
impl<'a> Window<'a> {
    const SIZE: usize = 16 << 10;
    fn new(file: &'a mut dyn Source) -> Self {
        Window { file, start: 0, bytes: Vec::new() }
    }
    /// `length` Bytes ab `at`, höchstens `SIZE`. `None`, wenn die Datei vorher zu Ende ist.
    fn get(&mut self, at: u64, length: usize) -> Option<&[u8]> {
        let end = at.checked_add(length as u64)?;
        if length > Self::SIZE || end > self.file.size() {
            return None;
        }
        if at < self.start || end > self.start + self.bytes.len() as u64 {
            // Rückwärts geht die Suche auch, darum liegt die Stelle nicht ganz am Anfang.
            self.start = at.saturating_sub(((Self::SIZE - length) / 4) as u64);
            self.bytes.resize(Self::SIZE, 0);
            let count = self.file.read(self.start, &mut self.bytes)?;
            self.bytes.truncate(count);
        }
        let from = (at - self.start) as usize;
        self.bytes.get(from..from + length)
    }
}
