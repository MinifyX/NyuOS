// SPDX-License-Identifier: GPL-2.0-or-later
//! Zahlen und Texte, wie sie über die Leitung gehen (RFC 4251, Abschnitt 5)
use alloc::{format, string::String, vec::Vec};
use core::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// Der Server hält sich nicht an das Protokoll.
    Broken(&'static str),
    /// Prüfsumme eines Pakets falsch: Unterwegs hat jemand etwas geändert.
    Changed,
    /// Kein gemeinsames Verfahren: wofür, und was der Server kann
    NoMatch(&'static str, String),
    /// Der Server hat aufgelegt und sagt, warum.
    Disconnected(String),
    /// Unterschrift falsch: Der Server besitzt den Schlüssel nicht, den er zeigt.
    WrongSignature,
    /// Mitten in der Verbindung kam ein anderer Schlüssel.
    OtherKey,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Broken(what) => write!(f, "Der Server hält sich nicht an das Protokoll ({what})."),
            Error::Changed => f.write_str("Ein Paket kam verändert an. Die Verbindung ist nicht mehr sicher."),
            Error::NoMatch(what, theirs) => write!(f, "Kein gemeinsames Verfahren für {what}. Der Server bietet: {theirs}"),
            Error::Disconnected(why) if why.is_empty() => f.write_str("Der Server hat die Verbindung beendet."),
            Error::Disconnected(why) => write!(f, "Der Server hat die Verbindung beendet: {why}"),
            Error::WrongSignature => f.write_str("Der Server kann nicht beweisen, dass ihm sein Schlüssel gehört."),
            Error::OtherKey => f.write_str("Der Server zeigt mitten in der Verbindung einen anderen Schlüssel."),
        }
    }
}
pub type Result<T> = core::result::Result<T, Error>;

/// Text vom Server zum Anzeigen: ohne Steuerzeichen, damit er nichts vortäuschen kann, und nicht endlos
pub fn clean(bytes: &[u8]) -> String {
    const MOST: usize = 4000;
    /// Zeichen, die die Richtung umkehren oder unsichtbar sind
    fn is_sly(c: char) -> bool {
        matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
    }
    let text = String::from_utf8_lossy(&bytes[..bytes.len().min(4 * MOST)]);
    text.chars().filter(|&c| matches!(c, '\n' | '\t') || !c.is_control() && !is_sly(c)).take(MOST).collect()
}

/// Liest der Reihe nach und nie über das Ende hinaus.
#[derive(Clone)]
pub struct Reader<'a>(pub &'a [u8]);
impl<'a> Reader<'a> {
    pub fn take(&mut self, length: usize) -> Result<&'a [u8]> {
        let (now, rest) = self.0.split_at_checked(length).ok_or(Error::Broken("Nachricht zu kurz"))?;
        self.0 = rest;
        Ok(now)
    }
    fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        self.take(N).map(|bytes| bytes.try_into().unwrap_or([0; N]))
    }
    pub fn byte(&mut self) -> Result<u8> {
        self.array().map(|[byte]| byte)
    }
    pub fn flag(&mut self) -> Result<bool> {
        self.byte().map(|byte| byte != 0)
    }
    pub fn number(&mut self) -> Result<u32> {
        self.array().map(u32::from_be_bytes)
    }
    pub fn long(&mut self) -> Result<u64> {
        self.array().map(u64::from_be_bytes)
    }
    pub fn string(&mut self) -> Result<&'a [u8]> {
        let length = self.number()?;
        self.take(length as usize)
    }
    pub fn text(&mut self) -> Result<String> {
        self.string().map(clean)
    }
    /// Eine Zahl ohne Vorzeichen, ohne Nullen vorn
    pub fn big(&mut self) -> Result<&'a [u8]> {
        let bytes = self.string()?;
        match bytes {
            [0, rest @ ..] if rest.first().is_some_and(|first| first >> 7 != 0) => Ok(rest),
            [] => Ok(bytes),
            [first, ..] if (1..128).contains(first) => Ok(bytes),
            _ => Err(Error::Broken("Zahl falsch geschrieben")),
        }
    }
    /// Durch Kommas getrennte Namen
    pub fn names(&mut self) -> Result<&'a str> {
        core::str::from_utf8(self.string()?).ok().filter(|names| names.bytes().all(|c| (0x21..0x7f).contains(&c)))
            .ok_or(Error::Broken("Liste mit unerlaubten Zeichen"))
    }
    pub fn end(&self) -> Result<()> {
        if self.0.is_empty() { Ok(()) } else { Err(Error::Broken("Nachricht zu lang")) }
    }
}

pub trait Put {
    fn raw(&mut self, bytes: &[u8]);
    fn byte(&mut self, value: u8) {
        self.raw(&[value]);
    }
    fn flag(&mut self, value: bool) {
        self.byte(value.into());
    }
    fn number(&mut self, value: u32) {
        self.raw(&value.to_be_bytes());
    }
    fn long(&mut self, value: u64) {
        self.raw(&value.to_be_bytes());
    }
    fn string(&mut self, bytes: &[u8]) {
        self.number(bytes.len() as u32);
        self.raw(bytes);
    }
    /// Eine Zahl ohne Vorzeichen, das höchste Byte zuerst
    fn big(&mut self, bytes: &[u8]) {
        let bytes = &bytes[bytes.iter().position(|&byte| byte != 0).unwrap_or(bytes.len())..];
        let sign = bytes.first().is_some_and(|first| first >> 7 != 0);
        self.number(bytes.len() as u32 + u32::from(sign));
        if sign {
            self.byte(0);
        }
        self.raw(bytes);
    }
}
impl Put for Vec<u8> {
    fn raw(&mut self, bytes: &[u8]) {
        self.extend_from_slice(bytes);
    }
}
impl Put for krypto::Secret {
    fn raw(&mut self, bytes: &[u8]) {
        self.extend(bytes);
    }
}

const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
/// Base64, ohne `=` am Ende
pub fn base64(bytes: &[u8]) -> String {
    let mut out = String::new();
    for part in bytes.chunks(3) {
        let bits = part.iter().fold(0u32, |sum, &byte| sum << 8 | u32::from(byte)) << (8 * (3 - part.len()));
        (0..=part.len()).for_each(|i| out.push(LETTERS[(bits >> (18 - 6 * i) & 63) as usize].into()));
    }
    out
}
/// Auch mit `=` am Ende, Zeilenumbrüche zählen nicht.
pub fn from_base64(text: &str) -> Option<krypto::Secret> {
    let (mut out, mut bits, mut count) = (krypto::Secret::default(), 0u32, 0);
    for byte in text.trim_end().trim_end_matches('=').bytes().filter(|byte| !matches!(byte, b'\r' | b'\n')) {
        let value = LETTERS.iter().position(|&letter| letter == byte)?;
        bits = bits << 6 | value as u32;
        count += 1;
        if count == 4 {
            out.extend(&bits.to_be_bytes()[1..]);
            (bits, count) = (0, 0);
        }
    }
    match count {
        0 => {}
        2 if bits & 15 == 0 => out.extend(&[(bits >> 4) as u8]),
        3 if bits & 3 == 0 => out.extend(&[(bits >> 10) as u8, (bits >> 2) as u8]),
        _ => return None,
    }
    Some(out)
}
pub fn padded_base64(bytes: &[u8]) -> String {
    let text = base64(bytes);
    format!("{text}{}", &"==="[..(4 - text.len() % 4) % 4])
}
