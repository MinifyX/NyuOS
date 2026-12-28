// SPDX-License-Identifier: GPL-2.0-or-later
//! Fragen an einen Nameserver (RFC 1035), nach IPv4- oder IPv6-Adressen
use crate::wire::{as_v4, u16_at, u32_at, v4};
use alloc::{string::String, vec::Vec};

const POINTERS: usize = 32;

/// Name in Kleinbuchstaben, Teile mit Länge davor. `None`, wenn es keiner sein kann.
fn encode(name: &str) -> Option<Vec<u8>> {
    let name = name.strip_suffix('.').unwrap_or(name);
    let mut out = Vec::new();
    for part in name.split('.') {
        let fine = |&byte: &u8| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_');
        if !(1..=63).contains(&part.len()) || !part.as_bytes().iter().all(fine) {
            return None;
        }
        out.push(part.len() as u8);
        out.extend(part.bytes().map(|byte| byte.to_ascii_lowercase()));
    }
    out.push(0);
    (out.len() <= 255).then_some(out)
}
/// Nach IPv4 oder nach IPv6 (RFC 3596)
fn kind_of(six: bool) -> u8 {
    if six { 28 } else { 1 }
}
pub fn question(id: u16, name: &str, six: bool) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    // Eine Frage, der Server soll selbst weitersuchen.
    for word in [id, 0x0100, 1, 0, 0, 0] {
        out.extend(word.to_be_bytes());
    }
    out.extend(encode(name)?);
    out.extend([0, kind_of(six), 0, 1]);
    Some(out)
}

#[derive(Debug, PartialEq, Eq)]
pub enum Answer {
    Found(Vec<u128>),
    /// Den Namen gibt es nicht.
    Unknown,
    /// Es gibt ihn, aber ohne Adresse dieser Art.
    Empty,
    /// Der Server kann gerade nicht.
    Failed,
}
/// Liest einen Namen, auch mit Verweisen nach vorn. Dahinter steht die Stelle nach ihm.
fn name_at(bytes: &[u8], mut at: usize) -> Option<(Vec<u8>, usize)> {
    let (mut name, mut end, mut jumps) = (Vec::new(), None, 0);
    loop {
        let length = usize::from(*bytes.get(at)?);
        match length >> 6 {
            0 => {
                at += 1;
                name.push(length as u8);
                if length == 0 {
                    return Some((name, end.unwrap_or(at)));
                }
                name.extend(bytes.get(at..at + length)?.iter().map(u8::to_ascii_lowercase));
                at += length;
                if name.len() > 255 {
                    return None;
                }
            }
            3 => {
                let target = usize::from(u16_at(bytes, at)? & 0x3fff);
                end = end.or(Some(at + 2));
                jumps += 1;
                // Nur nach vorn, sonst ginge es im Kreis.
                if target >= at || jumps > POINTERS {
                    return None;
                }
                at = target;
            }
            _ => return None,
        }
    }
}
/// `None`: Das ist keine Antwort auf diese Frage, also weiter warten.
pub fn answer(id: u16, name: &str, six: bool, bytes: &[u8]) -> Option<Answer> {
    let flags = u16_at(bytes, 2)?;
    let mut wanted = encode(name)?;
    // Dieselbe Nummer, eine Antwort, dieselbe Frage
    if u16_at(bytes, 0)? != id || flags >> 15 != 1 || flags >> 11 & 15 != 0 || u16_at(bytes, 4)? != 1 {
        return None;
    }
    let (asked, at) = name_at(bytes, 12)?;
    if asked != wanted || u32_at(bytes, at)? != u32::from(kind_of(six)) << 16 | 1 {
        return None;
    }
    match flags & 15 {
        0 => {}
        3 => return Some(Answer::Unknown),
        _ => return Some(Answer::Failed),
    }
    let (mut at, mut addresses, mut others) = (at + 4, Vec::new(), Vec::new());
    for _ in 0..u16_at(bytes, 6)?.min(64) {
        // Was hinten abgeschnitten ist, stört nicht, solange vorn schon eine Adresse stand.
        let Some((owner, kind, data, next)) = record(bytes, at) else { break };
        at = next;
        match kind {
            1 if !six && data.len() == 4 => addresses.push((owner, v4(u32_at(data, 0)?))),
            // IPv4 in der Schreibweise von IPv6 wäre ein Umweg ins andere Netz.
            28 if six && data.len() == 16 => match u128::from_be_bytes(data.try_into().ok()?) {
                ip if as_v4(ip).is_some() => {}
                ip => addresses.push((owner, ip)),
            },
            5 => others.push((owner, name_at(bytes, next - data.len())?.0)),
            _ => {}
        }
    }
    // Andere Namen für dasselbe dürfen in beliebiger Reihenfolge stehen.
    for _ in 0..others.len() {
        let Some((_, next)) = others.iter().find(|(owner, _)| *owner == wanted) else { break };
        wanted = next.clone();
    }
    let found: Vec<u128> = addresses.into_iter().filter(|(owner, _)| *owner == wanted).map(|(_, ip)| ip).take(32).collect();
    Some(if !found.is_empty() { Answer::Found(found) } else if flags & 0x200 != 0 { Answer::Failed } else { Answer::Empty })
}
/// Ein Name aus Teilen mit Länge davor als Text. `None`, wenn darin etwas steht, das in keinem Rechnernamen vorkommt.
fn text(labels: &[u8]) -> Option<String> {
    let (mut name, mut rest) = (String::new(), labels);
    while let Some((&length @ 1.., after)) = rest.split_first() {
        let (part, next) = after.split_at_checked(length.into())?;
        if !part.iter().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')) {
            return None;
        }
        if !name.is_empty() {
            name.push('.');
        }
        name.extend(part.iter().map(|&byte| char::from(byte)));
        rest = next;
    }
    (!name.is_empty()).then_some(name)
}
/// Wonach ein Programm hier fragt, in Kleinbuchstaben. `None`, wenn es keine schlichte Frage ist: Es darf nichts weiter darin stehen,
/// sonst ginge auf diesem Weg etwas mit hinaus.
pub fn asked(bytes: &[u8]) -> Option<String> {
    // Eine Frage, höchstens mit den Wünschen „such selbst weiter“ und nach Unterschriften
    if u16_at(bytes, 2)? & !0x0130 != 0 || u16_at(bytes, 4)? != 1 || u32_at(bytes, 6)? != 0 {
        return None;
    }
    let (labels, at) = name_at(bytes, 12)?;
    // Ohne Verweise, und nur nach dem, was es im Internet gibt
    if at != 12 + labels.len() || u16_at(bytes, at + 2)? != 1 {
        return None;
    }
    let rest = bytes.get(at + 4..)?;
    let plain = match u16_at(bytes, 10)? {
        0 => rest.is_empty(),
        // Nur ein leeres OPT (RFC 6891): kein Name, Art 41, Größe, nichts dahinter
        1 => rest.len() == 11 && rest[..3] == [0, 0, 41] && rest[5..7] == [0, 0] && matches!(rest[7], 0 | 0x80) && rest[8..] == [0, 0, 0],
        _ => false,
    };
    if plain { text(&labels).map(|name| name.to_ascii_lowercase()) } else { None }
}
/// Wonach gefragt war und alle Adressen, die in dieser Antwort stehen. `None`, wenn es keine brauchbare Antwort ist.
pub fn told(bytes: &[u8]) -> Option<(String, Vec<u128>)> {
    if u16_at(bytes, 2)? >> 15 != 1 || u16_at(bytes, 4)? != 1 {
        return None;
    }
    let (labels, at) = name_at(bytes, 12)?;
    let name = text(&labels)?;
    let (mut at, mut addresses) = (at + 4, Vec::new());
    for _ in 0..u16_at(bytes, 6)?.min(64) {
        let Some((_, kind, data, next)) = record(bytes, at) else { break };
        at = next;
        match kind {
            1 if data.len() == 4 => addresses.push(v4(u32_at(data, 0)?)),
            28 => addresses.extend(<[u8; 16]>::try_from(data).map(u128::from_be_bytes)),
            _ => {}
        }
    }
    (!addresses.is_empty()).then_some((name, addresses))
}
/// Name, Art (nur für das Internet), Inhalt, Stelle dahinter
fn record(bytes: &[u8], at: usize) -> Option<(Vec<u8>, u16, &[u8], usize)> {
    let (owner, at) = name_at(bytes, at)?;
    let end = at + 10 + usize::from(u16_at(bytes, at + 8)?);
    let kind = if u16_at(bytes, at + 2)? == 1 { u16_at(bytes, at)? } else { 0 };
    Some((owner, kind, bytes.get(at + 10..end)?, end))
}
