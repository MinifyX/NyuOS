// SPDX-License-Identifier: GPL-2.0-or-later
//! Gesicherter Zeitabgleich (NTS, RFC 8915).
//!
//! Erst holt ein Programm über TLS Schlüssel und Marken beim Zeitserver, siehe `windows/zeit`. Danach fragt der Kernel wie immer über NTP, nur
//! ist jede Antwort damit unterschrieben. Eine Marke gilt für eine einzige Frage, mit jeder Antwort kommt Nachschub.
#![cfg_attr(not(test), no_std)]
extern crate alloc;
#[cfg(test)]
mod tests;

use alloc::{string::String, vec, vec::Vec};
use krypto::{siv::Siv, Secret};
use netz::ntp::{self, Answer};

pub const PORT: u16 = 4460;
/// So heißt das Protokoll in TLS (ALPN) und der Zweck der Schlüssel.
pub const PROTOCOL: &[u8] = b"ntske/1";
pub const LABEL: &str = "EXPORTER-network-time-security";
/// NTPv4 mit AEAD_AES_SIV_CMAC_256, dahinter die Richtung: 0 zum Server, 1 von ihm
pub const CONTEXTS: [[u8; 5]; 2] = [[0, 0, 0, 15, 0], [0, 0, 0, 15, 1]];
/// So viele Marken hebt man höchstens auf.
const MOST: usize = 8;
const LONGEST: usize = 512;
/// Länger wird keine Antwort auf die Bitte um Schlüssel.
pub const MOST_ANSWER: usize = 1 << 14;
/// Größer soll keine Frage werden, sonst kommt sie nicht in einem Stück an.
const LARGEST: usize = 1200;

/// Was in der TLS-Verbindung zuerst hinausgeht: Wir wollen NTPv4 und können ein Verfahren.
pub const REQUEST: [u8; 16] = [0x80, 1, 0, 2, 0, 0, 0x80, 4, 0, 2, 0, 15, 0x80, 0, 0, 0];

/// Abmachung mit einem Zeitserver
#[derive(Clone, Default)]
pub struct Deal {
    /// Wer die Zeit gibt. Leer heißt derselbe, der die Schlüssel gab.
    pub server: String,
    pub port: u16,
    /// Zum Server und von ihm
    pub keys: [Secret; 2],
    pub cookies: Vec<Vec<u8>>,
}
fn split(bytes: &[u8], at: usize) -> Option<(u16, &[u8])> {
    let (kind, rest) = bytes.get(at..)?.split_first_chunk()?;
    let (length, rest) = rest.split_first_chunk()?;
    Some((u16::from_be_bytes(*kind), rest.get(..u16::from_be_bytes(*length).into())?))
}
fn is_name(name: &str) -> bool {
    !name.contains(' ') && ntp::servers(name).is_some()
}
/// Liest die Antwort. `None`, solange noch etwas fehlt, `Some(None)`, wenn daraus nichts wird. Die Schlüssel kommen aus TLS dazu.
pub fn read_answer(bytes: &[u8]) -> Option<Option<Deal>> {
    let (mut deal, mut at, mut agreed) = (Deal { port: ntp::PORT, ..Deal::default() }, 0, [false; 2]);
    loop {
        let Some((kind, body)) = split(bytes, at) else { return if bytes.len() >= MOST_ANSWER { Some(None) } else { None } };
        at += 4 + body.len();
        match (kind & 0x7fff, body) {
            (0, []) => break,
            (1, [0, 0]) => agreed[0] = true,
            (4, [0, 15]) => agreed[1] = true,
            (5, cookie) => add(&mut deal.cookies, cookie),
            (6, name) => match core::str::from_utf8(name).ok().map(|name| name.trim_end_matches('.')).filter(|name| is_name(name)) {
                Some(name) => deal.server = name.into(),
                None => return Some(None),
            },
            (7, &[high, low]) if high | low != 0 => deal.port = u16::from_be_bytes([high, low]),
            // Fehler, Warnung, oder etwas, das wir verstehen müssten
            (0..=4 | 7, _) => return Some(None),
            _ if kind & 0x8000 != 0 => return Some(None),
            _ => {}
        }
    }
    Some((agreed == [true; 2] && !deal.cookies.is_empty()).then_some(deal))
}
/// Anders lange Marken ließen sich nicht von ihrem Füllstoff unterscheiden.
fn add(cookies: &mut Vec<Vec<u8>>, cookie: &[u8]) {
    if cookies.len() < MOST && (16..=LONGEST).contains(&cookie.len()) && cookie.len() % 4 == 0 {
        cookies.push(cookie.to_vec());
    }
}

/// Wie der Versuch bei einem Server ausging
pub enum Report {
    Deal(Deal),
    /// Sein Zertifikat gilt nach unserer Uhr nicht. Vielleicht geht sie falsch.
    Time,
}
/// So reicht das Programm sein Ergebnis an den Kernel weiter: Stelle in der Liste, Art, Länge, Inhalt.
pub fn write_report(at: u8, report: &Report) -> Vec<u8> {
    let mut body = Vec::new();
    if let Report::Deal(deal) = report {
        body.extend(deal.port.to_be_bytes());
        deal.keys.iter().for_each(|key| body.extend_from_slice(key));
        body.push(deal.server.len() as u8);
        body.extend(deal.server.as_bytes());
        for cookie in &deal.cookies {
            body.extend((cookie.len() as u16).to_be_bytes());
            body.extend(cookie);
        }
    }
    let mut out = vec![at, matches!(report, Report::Deal(_)).into()];
    out.extend((body.len() as u16).to_be_bytes());
    out.extend(body);
    out
}
/// Liest alles, was ganz da ist. Was nicht stimmt, zählt nicht.
pub fn read_reports(mut bytes: &[u8]) -> Vec<(usize, Report)> {
    fn deal(body: &[u8]) -> Option<Deal> {
        let (port, rest) = body.split_first_chunk()?;
        let (keys, rest) = rest.split_first_chunk::<64>()?;
        let (&length, rest) = rest.split_first()?;
        let (name, mut rest) = rest.split_at_checked(length.into())?;
        let mut deal = Deal { server: core::str::from_utf8(name).ok()?.into(), port: u16::from_be_bytes(*port), keys: [&keys[..32], &keys[32..]].map(Secret::new), cookies: Vec::new() };
        while let Some((length, after)) = rest.split_first_chunk() {
            let (cookie, after) = after.split_at_checked(u16::from_be_bytes(*length).into())?;
            add(&mut deal.cookies, cookie);
            rest = after;
        }
        (deal.port != 0 && !deal.cookies.is_empty() && (deal.server.is_empty() || is_name(&deal.server))).then_some(deal)
    }
    let mut found = Vec::new();
    while let [at, kind, high, low, rest @ ..] = bytes {
        let Some((body, after)) = rest.split_at_checked(u16::from_be_bytes([*high, *low]).into()) else { break };
        let report = if *kind == 1 { deal(body).map(Report::Deal) } else { Some(Report::Time) };
        found.extend(report.map(|report| (usize::from(*at), report)));
        bytes = after;
    }
    found
}

const UNIQUE: u16 = 0x104;
const COOKIE: u16 = 0x204;
const PLACE: u16 = 0x304;
const SEAL: u16 = 0x404;
fn field(out: &mut Vec<u8>, kind: u16, body: &[u8]) {
    out.extend(kind.to_be_bytes());
    out.extend((4 + body.len() as u16).to_be_bytes());
    out.extend(body);
}
/// Feld an dieser Stelle: Art, Inhalt und wo das nächste anfängt
fn next(bytes: &[u8], at: usize) -> Option<(u16, &[u8], usize)> {
    let head: &[u8; 4] = bytes.get(at..)?.first_chunk()?;
    let length = usize::from(u16::from_be_bytes([head[2], head[3]]));
    let body = bytes.get(at + 4..at.checked_add(length)?)?;
    (length % 4 == 0).then_some((u16::from_be_bytes([head[0], head[1]]), body, at + length))
}

/// Zufall für eine Frage
#[derive(Clone, Copy)]
pub struct Dice {
    pub number: u64,
    pub unique: [u8; 32],
    pub nonce: [u8; 16],
}
impl Deal {
    /// Verbraucht eine Marke und bittet um so viele neue, dass der Vorrat wieder voll wird.
    pub fn question(&mut self, dice: &Dice) -> Option<Vec<u8>> {
        let cookie = self.cookies.pop()?;
        let mut out = ntp::question(dice.number).to_vec();
        field(&mut out, UNIQUE, &dice.unique);
        field(&mut out, COOKIE, &cookie);
        for _ in self.cookies.len() + 1..MOST {
            if out.len() + cookie.len() + 64 > LARGEST {
                break;
            }
            field(&mut out, PLACE, &vec![0; cookie.len()]);
        }
        let sum = Siv::new(self.keys[0][..].try_into().ok()?).seal(&[&out, &dice.nonce], &mut []);
        field(&mut out, SEAL, &[&[0, 16, 0, 16], &dice.nonce[..], &sum].concat());
        Some(out)
    }
    /// `None`: Das ist keine Antwort auf diese Frage oder nicht vom Server, also weiter warten.
    pub fn answer(&mut self, dice: &Dice, bytes: &[u8]) -> Option<Answer> {
        let answer = ntp::answer(dice.number, bytes)?;
        let (mut at, mut ours) = (ntp::SIZE, false);
        while let Some((kind, body, after)) = next(bytes, at) {
            match kind {
                UNIQUE if body != dice.unique => return None,
                UNIQUE => ours = true,
                SEAL if ours => {
                    let (sizes, rest) = body.split_first_chunk::<4>()?;
                    let [nonce, sealed] = [[sizes[0], sizes[1]], [sizes[2], sizes[3]]].map(|size| usize::from(u16::from_be_bytes(size)));
                    let (sum, data) = rest.get(nonce.next_multiple_of(4)..)?.get(..sealed)?.split_first_chunk()?;
                    let mut data = data.to_vec();
                    if !Siv::new(self.keys[1][..].try_into().ok()?).open(&[&bytes[..at], &rest[..nonce]], &mut data, sum) {
                        return None;
                    }
                    let mut at = 0;
                    while let Some((kind, body, after)) = next(&data, at) {
                        if kind == COOKIE {
                            add(&mut self.cookies, body);
                        }
                        at = after;
                    }
                    return Some(answer);
                }
                _ => {}
            }
            at = after;
        }
        // Der Server kennt unsere Marken nicht mehr. Unterschreiben kann er das nicht, aber nur er hat die Frage gesehen.
        (ours && answer == Answer::Refused && bytes[12..16] == *b"NTSN").then(|| {
            self.cookies.clear();
            answer
        })
    }
}
