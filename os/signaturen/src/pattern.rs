// SPDX-License-Identifier: GPL-2.0-or-later
//! Ein Muster aus Bytes: `Name:Ziel:Stelle:Muster`, etwa `Probe:1:EP+16:4d5a??90{4-8}0f05*c3`.
//!
//! Nicht dabei sind Alternativen in Klammern und Ziele, für die ClamAV den Inhalt erst umschreibt (HTML, Briefe, Text).
use crate::{program::Program, Window};
use alloc::vec::Vec;

/// So viele Vergleiche darf das Nachprüfen einer Datei kosten. Sonst könnte jemand eine bauen, an der sich die Suche festfährt.
const BUDGET: u64 = 8 << 20;
/// In einer großen Datei schlägt von allein öfter etwas an, deshalb wächst es mit ihr. Ohne das ließe sich keine sehr große je prüfen.
pub fn budget(size: u64) -> u64 {
    BUDGET + size / 2
}
/// Und so viele davon zählt es, ein Muster vom Datenträger zu holen.
pub const LOOK_UP: u64 = 1 << 10;
/// Und so viele, ein anderes Stück der Datei zu holen.
const READ: u64 = 1 << 6;
/// So viele Stücke hat ein Muster höchstens, sonst reicht der Stapel nicht.
const MOST_PARTS: usize = 64;

/// Zusammenhängende Bytes und der Abstand zum Stück davor
struct Part {
    gap: (u64, u64),
    /// Welche Bits zählen und welchen Wert sie haben
    bytes: Vec<(u8, u8)>,
}
#[derive(Clone, Copy)]
enum From {
    Start,
    End,
    Entry,
    Section(usize),
    LastSection,
}
pub struct Pattern {
    target: u8,
    /// Wo es anfangen muss: wovon aus gezählt, um wie viel, und wie weit danach noch
    place: Option<(From, i64, u64)>,
    parts: Vec<Part>,
    /// Stück und Stelle darin, an der die vier Bytes liegen, nach denen gesucht wird
    found: (usize, usize),
    pub anchor: u32,
}

/// Wofür Muster gelten können: 0 für alles, sonst die Nummer von ClamAV
pub fn target(window: &mut Window, program: bool) -> u8 {
    let head = window.get(0, 8).unwrap_or(&[]);
    match () {
        () if program => 1,
        () if head.starts_with(&[0xd0, 0xcf, 0x11, 0xe0]) => 2,
        () if head.starts_with(b"\x7fELF") => 6,
        () if head.starts_with(b"%PDF") => 10,
        () => 0,
    }
}

impl Pattern {
    /// Das Muster und sein Name
    pub fn read(line: &str) -> Option<(Self, &str)> {
        let mut fields = line.split(':');
        let (name, target, place, text) = (fields.next()?, fields.next()?.parse().ok()?, fields.next()?, fields.next()?);
        if ![0, 1, 2, 6, 10].contains(&target) {
            return None;
        }
        let parts = parts(text)?;
        let (rating, found) = parts.iter().enumerate().flat_map(|(number, part)| part.bytes.windows(4).enumerate().map(move |(at, four)| (rate(four), (number, at))))
            .max_by_key(|(rating, (number, at))| (*rating, usize::MAX - number, usize::MAX - at))?;
        if rating == 0 {
            return None;
        }
        let anchor = parts[found.0].bytes[found.1..found.1 + 4].iter().fold(0, |all, byte| all << 8 | u32::from(byte.1));
        Some((Pattern { target, place: read_place(place)?, parts, found, anchor }, name))
    }
    /// Passt es, wenn die vier Bytes des Ankers an der Stelle `at` stehen?
    pub fn matches(&self, window: &mut Window, at: u64, kind: u8, program: Option<&Program>, budget: &mut u64) -> bool {
        if self.target != 0 && self.target != kind {
            return false;
        }
        let Some(start) = at.checked_sub(self.found.1 as u64) else { return false };
        self.fits(self.found.0, start, window, budget) && self.after(self.found.0, start, window, budget)
            && self.before(self.found.0, start, window, program, budget)
    }
    fn fits(&self, part: usize, at: u64, window: &mut Window, budget: &mut u64) -> bool {
        let wanted = &self.parts[part].bytes;
        *budget = budget.saturating_sub(1);
        let before = window.start;
        let fits = *budget != 0 && window.get(at, wanted.len()).is_some_and(|bytes| bytes.iter().zip(wanted).all(|(byte, (mask, value))| byte & mask == *value));
        // Nachlesen ist viel teurer als Vergleichen. Sonst baute jemand eine Datei, in der es bei jedem Schritt hin und her springt.
        if window.start != before {
            *budget = budget.saturating_sub(READ);
        }
        fits
    }
    /// Stehen alle Stücke hinter `part` richtig?
    fn after(&self, part: usize, at: u64, window: &mut Window, budget: &mut u64) -> bool {
        let Some(next) = self.parts.get(part + 1) else { return true };
        let end = at + self.parts[part].bytes.len() as u64;
        let last = window.file.size().saturating_sub(next.bytes.len() as u64);
        let (from, to) = (end.saturating_add(next.gap.0), end.saturating_add(next.gap.1).min(last));
        let mut at = from;
        while at <= to && *budget != 0 {
            if self.fits(part + 1, at, window, budget) && self.after(part + 1, at, window, budget) {
                return true;
            }
            at += 1;
        }
        false
    }
    /// Und die davor, und fängt das erste an der verlangten Stelle an?
    fn before(&self, part: usize, at: u64, window: &mut Window, program: Option<&Program>, budget: &mut u64) -> bool {
        if part == 0 {
            return self.is_placed(at, window.file.size(), program);
        }
        let (least, most) = self.parts[part].gap;
        let length = self.parts[part - 1].bytes.len() as u64;
        let Some(last) = at.checked_sub(least.saturating_add(length)) else { return false };
        let first = at.saturating_sub(most.saturating_add(length));
        let mut at = last;
        while *budget != 0 {
            if self.fits(part - 1, at, window, budget) && self.before(part - 1, at, window, program, budget) {
                return true;
            }
            if at == first {
                break;
            }
            at -= 1;
        }
        false
    }
    fn is_placed(&self, at: u64, size: u64, program: Option<&Program>) -> bool {
        let Some((from, by, shift)) = self.place else { return true };
        let base = match from {
            From::Start => Some(0),
            From::End => Some(size),
            From::Entry => program.and_then(|program| program.entry),
            From::Section(number) => program.and_then(|program| program.sections.get(number)).map(|section| section.0),
            From::LastSection => program.and_then(|program| program.sections.last()).map(|section| section.0),
        };
        base.and_then(|base| base.checked_add_signed(by)).is_some_and(|first| at >= first && at - first <= shift)
    }
}
/// Wie gut sich vier Bytes zum Suchen eignen: viele verschiedene, und nicht die, aus denen Dateien sonst bestehen. 0: gar nicht
fn rate(four: &[(u8, u8)]) -> usize {
    if four.iter().any(|byte| byte.0 != 0xff) {
        return 0;
    }
    let different = (0..4).filter(|&i| four[..i].iter().all(|other| other.1 != four[i].1)).count();
    1 + 4 * different + four.iter().filter(|byte| ![0, 0xff, 0x20, 0x90, 0xcc].contains(&byte.1)).count()
}
/// Außen `None`: unverständlich, innen: überall
#[allow(clippy::type_complexity)]
fn read_place(text: &str) -> Option<Option<(From, i64, u64)>> {
    if text == "*" {
        return Some(None);
    }
    let (place, shift) = text.split_once(',').map_or(Some((text, 0)), |(place, shift)| Some((place, shift.parse().ok()?)))?;
    let cut = place.find(['+', '-']).unwrap_or(place.len());
    let (word, by) = place.split_at(cut);
    let by = |default: Option<i64>| if by.is_empty() { default } else { by.parse().ok() };
    let (from, by) = match word {
        "EP" => (From::Entry, by(Some(0))?),
        "EOF" => (From::End, by(Some(0))?),
        "SL" => (From::LastSection, by(Some(0))?),
        _ => match word.strip_prefix('S') {
            Some(number) => (From::Section(number.parse().ok()?), by(Some(0))?),
            None if by(None).is_none() => (From::Start, word.parse().ok().filter(|&by| by >= 0)?),
            None => return None,
        },
    };
    Some(Some((from, by, shift)))
}
fn parts(text: &str) -> Option<Vec<Part>> {
    let (mut parts, mut now) = (Vec::new(), Part { gap: (0, 0), bytes: Vec::new() });
    let mut rest = text.as_bytes();
    while let Some(&first) = rest.first() {
        let gap = match first {
            b'*' => {
                rest = &rest[1..];
                (0, u64::MAX)
            }
            b'{' => {
                let end = rest.iter().position(|&byte| byte == b'}')?;
                let inside = core::str::from_utf8(&rest[1..end]).ok()?;
                rest = &rest[end + 1..];
                let number = |text: &str, empty| if text.is_empty() { Some(empty) } else { text.parse::<u64>().ok() };
                match inside.split_once('-') {
                    Some((least, most)) => (number(least, 0)?, number(most, u64::MAX)?),
                    None => [inside.parse().ok()?; 2].into(),
                }
            }
            _ => {
                let half = |byte: u8| if byte == b'?' { Some((0, 0)) } else { char::from(byte).to_digit(16).map(|value| (15, value as u8)) };
                let (high, low) = (half(first)?, half(*rest.get(1)?)?);
                now.bytes.push((high.0 << 4 | low.0, high.1 << 4 | low.1));
                rest = &rest[2..];
                continue;
            }
        };
        if now.bytes.is_empty() || gap.0 > gap.1 || parts.len() + 1 >= MOST_PARTS {
            return None;
        }
        parts.push(core::mem::replace(&mut now, Part { gap, bytes: Vec::new() }));
    }
    if now.bytes.is_empty() || now.bytes.len() > Window::SIZE {
        return None;
    }
    parts.push(now);
    Some(parts)
}
