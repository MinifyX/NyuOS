// SPDX-License-Identifier: GPL-2.0-or-later
//! Bytes als Text und zurück: Base64, mit oder ohne Zeilen drumherum, und hexadezimal in mehreren Schreibweisen
use crate::{fail, INVALID, MORE_DATA};
use alloc::{format, string::String, vec::Vec};
use base::text::slice;

const INVALID_DATA: u32 = 13;
const HEADER: u32 = 0;
const BASE64: u32 = 1;
const BINARY: u32 = 2;
const REQUEST: u32 = 3;
const HEX: u32 = 4;
const HEX_ASCII: u32 = 5;
const BASE64_ANY: u32 = 6;
const ANY: u32 = 7;
const HEX_ANY: u32 = 8;
const LIST: u32 = 9;
const HEX_PLACE: u32 = 10;
const HEX_BOTH: u32 = 11;
const HEX_RAW: u32 = 12;
const LINK: u32 = 13;
const NO_LINES: u32 = 0x4000_0000;
const SHORT_LINES: u32 = 0x8000_0000;

/// Ein Text dazu. `None`: Diese Schreibweise gibt es nicht.
fn encode(bytes: &[u8], flags: u32) -> Option<String> {
    let how = flags & 0xffff;
    let end = if flags & NO_LINES != 0 { "" } else if flags & SHORT_LINES != 0 { "\n" } else { "\r\n" };
    Some(match how {
        HEADER | REQUEST | LIST => {
            let name = match how {
                HEADER => "CERTIFICATE",
                REQUEST => "NEW CERTIFICATE REQUEST",
                _ => "X509 CRL",
            };
            format!("-----BEGIN {name}-----{end}{}-----END {name}-----{end}", base64(bytes, end, false))
        }
        BASE64 | BASE64_ANY | ANY => base64(bytes, end, false),
        LINK => base64(bytes, end, true),
        HEX_RAW => bytes.iter().map(|byte| format!("{byte:02x}")).collect::<String>() + end,
        HEX | HEX_ANY if flags & NO_LINES != 0 => bytes.iter().map(|byte| format!("{byte:02x}")).collect::<Vec<_>>().join(" "),
        HEX | HEX_ANY | HEX_ASCII | HEX_PLACE | HEX_BOTH => bytes.chunks(16).enumerate().map(|(row, line)| {
            let mut text = if matches!(how, HEX_PLACE | HEX_BOTH) { format!("{:04x}\t", 16 * row) } else { String::new() };
            for (n, byte) in line.iter().enumerate() {
                text += match n {
                    0 => "",
                    8 => "  ",
                    _ => " ",
                };
                text += &format!("{byte:02x}");
            }
            if matches!(how, HEX_ASCII | HEX_BOTH) {
                // Die Zeichen stehen in jeder Zeile untereinander.
                let width = 3 * line.len() - 1 + usize::from(line.len() > 8);
                text.extend(core::iter::repeat_n(' ', 51 - width));
                text.extend(line.iter().map(|&byte| if (32..127).contains(&byte) { char::from(byte) } else { '.' }));
            }
            text + end
        }).collect(),
        _ => return None,
    })
}
/// Je Zeile 64 Zeichen. In Links stehen zwei andere und am Ende keine `=`.
fn base64(bytes: &[u8], end: &str, link: bool) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::new();
    for line in bytes.chunks(48) {
        for part in line.chunks(3) {
            let all = part.iter().fold(0, |sum, &byte| sum << 8 | u32::from(byte)) << (8 * (3 - part.len()));
            for n in 0..4 {
                text.push(match LETTERS[(all >> (18 - 6 * n) & 63) as usize] {
                    _ if n > part.len() && link => continue,
                    _ if n > part.len() => '=',
                    b'+' if link => '-',
                    b'/' if link => '_',
                    letter => char::from(letter),
                });
            }
        }
        text += end;
    }
    text
}

pub struct Decoded {
    pub bytes: Vec<u8>,
    /// So viel stand davor, und welche Schreibweise es war
    skip: u32,
    how: u32,
}
pub fn decode(text: &[u8], how: u32) -> Option<Decoded> {
    let of = |bytes: Option<Vec<u8>>, how| bytes.map(|bytes| Decoded { bytes, skip: 0, how });
    match how {
        HEADER | REQUEST | LIST => framed(text, how),
        BASE64 | LINK => from_base64(text, how),
        BINARY => of(Some(text.to_vec()), BINARY),
        HEX => of(from_hex(text), HEX),
        HEX_RAW => of(from_hex(text), HEX_RAW),
        HEX_ASCII => of(from_rows(text, false, true), HEX_ASCII),
        HEX_PLACE => of(from_rows(text, true, false), HEX_PLACE),
        HEX_BOTH => of(from_rows(text, true, true), HEX_BOTH),
        // Erst die übliche Schreibweise, dann die für Links
        BASE64_ANY => framed(text, HEADER).or_else(|| from_base64(text, BASE64_ANY).filter(|found| text.is_empty() || !found.bytes.is_empty()))
            .or_else(|| from_base64(text, BASE64)),
        ANY => decode(text, BASE64_ANY).or_else(|| decode(text, BINARY)),
        HEX_ANY => [HEX_PLACE, HEX_BOTH, HEX, HEX_RAW, HEX_ASCII].into_iter().find_map(|how| decode(text, how)),
        _ => None,
    }
}
/// Zwischen `-----BEGIN …-----` und `-----END …-----`. Was dazwischen genau genannt ist, zählt nicht.
fn framed(text: &[u8], how: u32) -> Option<Decoded> {
    let find = |from: usize, what: &[u8]| text.get(from..)?.windows(what.len()).position(|part| part == what).map(|at| from + at);
    let skip = find(0, b"-----BEGIN ")?;
    let start = find(skip + 11, b"-----")? + 5;
    let end = find(start, b"-----END ")?;
    find(end + 9, b"-----")?;
    Some(Decoded { skip: skip as u32, how, ..from_base64(&text[start..end], how)? })
}
/// Leerzeichen zählen nicht, hinter dem ersten `=` oder einem anderen fremden Zeichen ist Schluss. Fehlt am Ende etwas, ist das egal, solange kein `=` zu wenig dasteht.
fn from_base64(text: &[u8], how: u32) -> Option<Decoded> {
    let (mut bytes, mut group, mut count, mut ends) = (Vec::with_capacity(text.len() / 4 * 3), 0u32, 0, 0);
    let (mut link, mut plain, mut is_whole) = (false, false, true);
    for &letter in text {
        let value = match letter {
            b'A'..=b'Z' => letter - b'A',
            b'a'..=b'z' => letter - b'a' + 26,
            b'0'..=b'9' => letter - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'-' if how != BASE64_ANY => 62,
            b'_' if how != BASE64_ANY => 63,
            b'=' => {
                (ends, plain) = (ends + 1, true);
                continue;
            }
            _ if letter.is_ascii_whitespace() => continue,
            _ => {
                (is_whole, plain) = (ends > 0 || count == 0, true);
                break;
            }
        };
        if ends > 0 {
            break;
        }
        link |= matches!(letter, b'-' | b'_');
        plain |= matches!(letter, b'+' | b'/');
        (group, count) = (group << 6 | u32::from(value), count + 1);
        if count == 4 {
            bytes.extend(&group.to_be_bytes()[1..]);
            (group, count) = (0, 0);
        }
    }
    if !is_whole {
        return None;
    }
    if count > 0 {
        if ends > 0 && count + ends != 4 {
            return None;
        }
        let rest = (group << (6 * (4 - count))).to_be_bytes();
        bytes.extend(&rest[1..1 + (count as usize - 1).max(1)]);
    }
    Some(Decoded { bytes, skip: 0, how: if link || how == LINK && !plain { LINK } else { BASE64 } })
}
fn digit(letter: u8) -> Option<u8> {
    char::from(letter).to_digit(16).map(|digit| digit as u8)
}
fn is_gap(letter: &u8) -> bool {
    letter.is_ascii_whitespace() || matches!(letter, b',' | b'-')
}
/// Lauter Paare von Ziffern, dazwischen darf Platz sein.
fn from_hex(text: &[u8]) -> Option<Vec<u8>> {
    text.split(is_gap).flat_map(|word| word.chunks(2)).map(|pair| match pair {
        &[high, low] => Some(digit(high)? << 4 | digit(low)?),
        _ => None,
    }).collect()
}
/// Reihen zu 16 Bytes. Mit `place` steht vor der ersten und vielleicht vor den übrigen, die wievielte Stelle es ist, mit `letters` dahinter dasselbe als Zeichen.
/// Wo eine Zeile endet, zählt nur für die Zeichen.
fn from_rows(text: &[u8], place: bool, letters: bool) -> Option<Vec<u8>> {
    let (mut bytes, mut rest) = (Vec::new(), text.trim_ascii_start());
    while !rest.is_empty() {
        let digits = rest.iter().take_while(|&&c| digit(c).is_some()).count();
        if place && digits >= 4 && rest.get(digits).is_some_and(is_gap) {
            rest = &rest[digits..];
        } else if place && bytes.is_empty() {
            return None;
        }
        let mut count = 0;
        while count < 16 {
            let start = rest.iter().take_while(|c| is_gap(c)).count();
            let [high, low, after @ ..] = &rest[start..] else { break };
            let (Some(high), Some(low)) = (digit(*high), digit(*low)) else { break };
            if after.first().is_some_and(|&c| digit(c).is_some()) {
                return None;
            }
            bytes.push(high << 4 | low);
            count += 1;
            rest = after;
        }
        if letters && count > 0 {
            let line = rest.iter().position(|&c| c == b'\n').unwrap_or(rest.len());
            // Mehr Zeichen als Bytes können es nicht sein.
            if rest[..line].trim_ascii().len() > count {
                return None;
            }
            rest = &rest[line..];
        }
        rest = rest.trim_ascii_start();
        if count < 16 && !rest.is_empty() {
            return None;
        }
    }
    (!bytes.is_empty()).then_some(bytes)
}

unsafe fn to_text<T: Copy>(bytes: *const u8, count: u32, flags: u32, target: *mut T, size: *mut u32, letter: impl Fn(u8) -> T) -> i32 {
    if bytes.is_null() || count == 0 || size.is_null() {
        return fail(INVALID);
    }
    let bytes = core::slice::from_raw_parts(bytes, count as usize);
    // Unverändert kommen sie ohne Null am Ende.
    let binary = flags & 0xffff == BINARY;
    let text = if binary { bytes.to_vec() } else {
        match encode(bytes, flags) {
            Some(text) => text.into_bytes(),
            None => return fail(INVALID),
        }
    };
    let needed = text.len() as u32 + u32::from(!binary);
    if target.is_null() {
        size.write(needed);
        return 1;
    }
    if size.read() < needed {
        return fail(MORE_DATA);
    }
    for (n, &byte) in text.iter().chain(if binary { &[][..] } else { &[0] }).enumerate() {
        target.add(n).write(letter(byte));
    }
    size.write(text.len() as u32);
    1
}
#[bridge::export]
pub unsafe extern "system" fn CryptBinaryToStringW(bytes: *const u8, count: u32, flags: u32, target: *mut u16, size: *mut u32) -> i32 {
    to_text(bytes, count, flags, target, size, u16::from)
}
#[bridge::export]
pub unsafe extern "system" fn CryptBinaryToStringA(bytes: *const u8, count: u32, flags: u32, target: *mut u8, size: *mut u32) -> i32 {
    to_text(bytes, count, flags, target, size, |byte| byte)
}

unsafe fn from_text(text: &[u8], flags: u32, target: *mut u8, size: *mut u32, skip: *mut u32, how: *mut u32) -> i32 {
    let Some(found) = decode(text, flags & 0xffff) else { return fail(INVALID_DATA) };
    for (place, value) in [(skip, found.skip), (how, found.how)] {
        if !place.is_null() {
            place.write(value);
        }
    }
    crate::answer(&found.bytes, target, size)
}
#[bridge::export]
pub unsafe extern "system" fn CryptStringToBinaryA(text: *const u8, count: u32, flags: u32, target: *mut u8, size: *mut u32, skip: *mut u32, how: *mut u32) -> i32 {
    if text.is_null() {
        return fail(INVALID);
    }
    let text = if count == 0 { slice(text) } else { core::slice::from_raw_parts(text, count as usize) };
    from_text(text, flags, target, size, skip, how)
}
/// Was nicht in ein Byte passt, ist auch keine Ziffer.
#[bridge::export]
pub unsafe extern "system" fn CryptStringToBinaryW(text: *const u16, count: u32, flags: u32, target: *mut u8, size: *mut u32, skip: *mut u32, how: *mut u32) -> i32 {
    if text.is_null() {
        return fail(INVALID);
    }
    let text = if count == 0 { slice(text) } else { core::slice::from_raw_parts(text, count as usize) };
    let text: Vec<u8> = text.iter().map(|&c| u8::try_from(c).unwrap_or(0xff)).collect();
    from_text(&text, flags, target, size, skip, how)
}
