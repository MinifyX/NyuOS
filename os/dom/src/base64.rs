// SPDX-License-Identifier: GPL-2.0-or-later
//! Bytes als Text: Base64 in Zeilen zu 72 Zeichen, und hexadezimal
use alloc::{string::String, vec::Vec};

const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const LINE: usize = 54;

pub fn encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() / 3 * 4 + bytes.len() / LINE + 4);
    for (number, line) in bytes.chunks(LINE).enumerate() {
        if number > 0 {
            out.push('\n');
        }
        for part in line.chunks(3) {
            let all = part.iter().enumerate().fold(0u32, |all, (at, &byte)| all | u32::from(byte) << (16 - 8 * at));
            (0..4).for_each(|at| out.push(if at <= part.len() { LETTERS[(all >> (18 - 6 * at) & 63) as usize] as char } else { '=' }));
        }
    }
    out
}
/// Leerraum zählt nicht. Alles andere Fremde macht den Text ungültig.
pub fn decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut all, mut count, mut end) = (0u32, 0, 0);
    for byte in text.bytes().filter(|byte| !byte.is_ascii_whitespace()) {
        if byte == b'=' {
            end += 1;
            continue;
        }
        let value = LETTERS.iter().position(|&letter| letter == byte).filter(|_| end == 0)?;
        all = all << 6 | value as u32;
        count += 1;
        if count % 4 == 0 {
            out.extend_from_slice(&all.to_be_bytes()[1..]);
            all = 0;
        }
    }
    match (count % 4, end) {
        (0, 0) => {}
        (2, 2) => out.push((all >> 4) as u8),
        (3, 1) => out.extend_from_slice(&((all >> 2) as u16).to_be_bytes()),
        _ => return None,
    }
    Some(out)
}
pub fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().flat_map(|byte| [byte >> 4, byte & 15]).filter_map(|digit| char::from_digit(digit.into(), 16)).collect()
}
pub fn from_hex(text: &str) -> Option<Vec<u8>> {
    let digits: Vec<u8> = text.chars().filter(|c| !c.is_ascii_whitespace()).map(|c| c.to_digit(16).map(|digit| digit as u8)).collect::<Option<_>>()?;
    let (pairs, rest) = digits.as_chunks::<2>();
    rest.is_empty().then(|| pairs.iter().map(|[high, low]| high << 4 | low).collect())
}
