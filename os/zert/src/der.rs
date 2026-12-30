// SPDX-License-Identifier: GPL-2.0-or-later
//! DER lesen (X.690). Was sich auf zwei Arten schreiben ließe, gilt nur auf die eine, sonst wäre dieselbe Bedeutung zweimal da.

pub const BOOL: u8 = 1;
pub const INTEGER: u8 = 2;
pub const BITS: u8 = 3;
pub const BYTES: u8 = 4;
pub const OID: u8 = 6;
pub const UTC: u8 = 23;
pub const TIME: u8 = 24;
pub const SEQUENCE: u8 = 0x30;
pub const SET: u8 = 0x31;

/// Was von einem Stück noch zu lesen ist
#[derive(Clone, Copy)]
pub struct Der<'a>(pub &'a [u8]);
impl<'a> Der<'a> {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn peek(&self) -> Option<u8> {
        self.0.first().copied()
    }
    /// Kennung, Inhalt und alles zusammen
    pub fn any(&mut self) -> Option<(u8, &'a [u8], &'a [u8])> {
        let all = self.0;
        let (&tag, rest) = all.split_first()?;
        let (&first, mut rest) = rest.split_first()?;
        // Lange Kennungen kommen in Zertifikaten nicht vor.
        if tag & 31 == 31 {
            return None;
        }
        let mut length = usize::from(first);
        if first >= 0x80 {
            let count = usize::from(first & 0x7f);
            if !(1..=3).contains(&count) || rest.len() < count || rest[0] == 0 {
                return None;
            }
            length = rest[..count].iter().fold(0, |sum, &byte| sum << 8 | usize::from(byte));
            if length < 0x80 {
                return None;
            }
            rest = &rest[count..];
        }
        let content = rest.get(..length)?;
        self.0 = &rest[length..];
        Some((tag, content, &all[..all.len() - self.0.len()]))
    }
    pub fn take(&mut self, tag: u8) -> Option<&'a [u8]> {
        self.any().filter(|found| found.0 == tag).map(|found| found.1)
    }
    pub fn inside(&mut self, tag: u8) -> Option<Der<'a>> {
        self.take(tag).map(Der)
    }
    /// Der Inhalt, wenn als Nächstes diese Kennung kommt. Das äußere `None` heißt: kaputt.
    pub fn maybe(&mut self, tag: u8) -> Option<Option<&'a [u8]>> {
        if self.peek() == Some(tag) { self.take(tag).map(Some) } else { Some(None) }
    }
    /// Eine Zahl ab 0, ohne die Null davor
    pub fn number(&mut self) -> Option<&'a [u8]> {
        match self.take(INTEGER)? {
            [0, rest @ ..] if rest.first().is_some_and(|&byte| byte >= 0x80) => Some(rest),
            [0] => Some(&[]),
            all @ [1..=0x7f, ..] => Some(all),
            _ => None,
        }
    }
    /// Bits, die ganze Bytes füllen
    pub fn bits(&mut self) -> Option<&'a [u8]> {
        self.take(BITS)?.split_first().filter(|(&unused, _)| unused == 0).map(|(_, rest)| rest)
    }
    pub fn flag(&mut self) -> Option<bool> {
        match self.maybe(BOOL)? {
            None => Some(false),
            Some([255]) => Some(true),
            _ => None,
        }
    }
    /// Sekunden seit 1970
    pub fn time(&mut self) -> Option<u64> {
        let (tag, text, _) = self.any()?;
        let (digits, &last) = text.split_last().map(|(last, rest)| (rest, last))?;
        if last != b'Z' || !digits.iter().all(u8::is_ascii_digit) {
            return None;
        }
        let part = |from: usize, count: usize| digits.get(from..from + count).map(|digits| digits.iter().fold(0, |sum, d| 10 * sum + u64::from(d - b'0')));
        let (year, at) = match (tag, digits.len()) {
            (UTC, 12) => (part(0, 2).map(|year| if year < 50 { 2000 + year } else { 1900 + year })?, 2),
            (TIME, 14) => (part(0, 4)?, 4),
            _ => return None,
        };
        let [month, day, hour, minute, second] = [0, 2, 4, 6, 8].map(|step| part(at + step, 2).unwrap_or(99));
        let leap = |year: u64| year % 4 == 0 && year % 100 != 0 || year % 400 == 0;
        let days = [31, if leap(year) { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
        if !(1..=12).contains(&month) || !(1..=days[month as usize - 1]).contains(&day) || hour > 23 || minute > 59 || second > 59 {
            return None;
        }
        // Vor 1970 war noch nichts gültig, was heute zählt.
        let before = |year: u64| 365 * year + year.div_ceil(4) - year.div_ceil(100) + year.div_ceil(400);
        let past = before(year).checked_sub(before(1970))? + days[..month as usize - 1].iter().sum::<u64>() + day - 1;
        Some(((past * 24 + hour) * 60 + minute) * 60 + second)
    }
}
