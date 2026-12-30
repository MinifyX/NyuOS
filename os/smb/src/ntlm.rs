// SPDX-License-Identifier: GPL-2.0-or-later
//! Anmeldung mit NTLMv2 (MS-NLMP), eingepackt in SPNEGO (RFC 4178). Das Kennwort verlässt den PC nie, nur eine Antwort auf die Frage des
//! Servers. MD4 und RC4 sind längst gebrochen und nur hier drin, weil das Verfahren sie vorschreibt. Die Verbindung selbst schützen sie nicht.
use crate::{bytes::{put, utf16, View}, Error, Login};
use alloc::{format, vec::Vec};
use krypto::{hash::Hmac, old::Md5, wipe, Secret};

const SIGNATURE: &[u8; 8] = b"NTLMSSP\0";
/// Unicode, Name des Servers, Signieren, NTLM, erweiterte Sicherheit, Angaben zum Ziel, Version, 128 Bit, eigener Schlüssel, 56 Bit
const FLAGS: u32 = 0xe288_8215;
const TARGET_INFO: u32 = 0x80_0000;
const KEY_EXCHANGE: u32 = 0x4000_0000;
/// Version 10.0 und die Fassung 15 des Verfahrens
const VERSION: [u8; 8] = [10, 0, 0, 0, 0, 0, 0, 15];

fn md4(bytes: &[u8]) -> [u8; 16] {
    let mut text = Secret::new(bytes);
    text.extend(&[0x80]);
    while text.len() % 64 != 56 {
        text.extend(&[0]);
    }
    text.extend(&(8 * bytes.len() as u64).to_le_bytes());
    let mut state = [0x67452301u32, 0xefcdab89, 0x98badcfe, 0x10325476];
    for block in text.chunks(64) {
        let word = |at: usize| u32::from_le_bytes([block[4 * at], block[4 * at + 1], block[4 * at + 2], block[4 * at + 3]]);
        let [mut a, mut b, mut c, mut d] = state;
        for i in 0..48usize {
            let (f, at, turn) = match i / 16 {
                0 => (b & c | !b & d, i, [3, 7, 11, 19][i % 4]),
                1 => ((b & c | b & d | c & d).wrapping_add(0x5a827999), i % 4 * 4 + i / 4 % 4, [3, 5, 9, 13][i % 4]),
                _ => ((b ^ c ^ d).wrapping_add(0x6ed9eba1), [0, 8, 4, 12, 2, 10, 6, 14, 1, 9, 5, 13, 3, 11, 7, 15][i % 16], [3, 9, 11, 15][i % 4]),
            };
            (a, d, c, b) = (d, c, b, a.wrapping_add(f).wrapping_add(word(at)).rotate_left(turn));
        }
        state.iter_mut().zip([a, b, c, d]).for_each(|(state, value)| *state = state.wrapping_add(value));
    }
    let mut out = [0; 16];
    out.chunks_mut(4).zip(state).for_each(|(bytes, word)| bytes.copy_from_slice(&word.to_le_bytes()));
    out
}
fn rc4(key: &[u8], data: &mut [u8]) {
    let mut box_: [u8; 256] = core::array::from_fn(|i| i as u8);
    let mut j = 0u8;
    for i in 0..256 {
        j = j.wrapping_add(box_[i]).wrapping_add(key[i % key.len()]);
        box_.swap(i, j.into());
    }
    let (mut i, mut j) = (0u8, 0u8);
    for byte in data {
        i = i.wrapping_add(1);
        j = j.wrapping_add(box_[usize::from(i)]);
        box_.swap(i.into(), j.into());
        *byte ^= box_[usize::from(box_[usize::from(i)].wrapping_add(box_[usize::from(j)]))];
    }
    wipe(&mut box_);
}
fn mac(key: &[u8], parts: &[&[u8]]) -> [u8; 16] {
    Hmac::<Md5>::of(key, parts)
}

pub fn hello() -> Vec<u8> {
    [&SIGNATURE[..], &1u32.to_le_bytes(), &FLAGS.to_le_bytes(), &[0; 16], &VERSION].concat()
}
/// Zufall und Uhrzeit für eine Antwort. Die Zeit gilt nur, wenn der Server keine eigene nennt.
pub struct Fresh {
    pub challenge: [u8; 8],
    pub key: [u8; 16],
    pub time: u64,
}
/// Antwort auf die Frage des Servers und der Schlüssel der Sitzung
pub fn answer(login: &Login, server: &str, first: &[u8], question: &[u8], fresh: &Fresh) -> Result<(Vec<u8>, Secret), Error> {
    let view = View(question);
    if view.part(0, 8)? != SIGNATURE || view.u32(8)? != 2 {
        return Err(Error::Protocol);
    }
    let flags = view.u32(20)? & FLAGS;
    let challenge = view.part(24, 8)?;
    if flags & TARGET_INFO == 0 {
        return Err(Error::Protocol); // Nur mit diesen Angaben gibt es NTLMv2.
    }
    let given = view.part(view.u32(44)? as usize, view.u16(40)?.into())?;
    // Angaben des Servers, dazu unsere: Es gibt eine Prüfsumme über alles, und wohin wir wollten.
    let (mut info, mut time, mut at) = (Vec::new(), None, 0);
    loop {
        let (kind, length) = (View(given).u16(at)?, usize::from(View(given).u16(at + 2)?));
        let value = View(given).part(at + 4, length)?;
        match kind {
            0 => break,
            6 | 9 | 10 => {}
            _ => {
                if kind == 7 {
                    time = Some(View(value).u64(0)?);
                }
                info.extend_from_slice(&given[at..at + 4 + length]);
            }
        }
        at += 4 + length;
    }
    let target = utf16(&format!("cifs/{server}"));
    for (kind, value) in [(6u16, &2u32.to_le_bytes()[..]), (9, &target), (10, &[0; 16]), (0, &[])] {
        info.extend(kind.to_le_bytes().into_iter().chain((value.len() as u16).to_le_bytes()));
        info.extend_from_slice(value);
    }
    let mut hash = md4(&Secret::from(utf16(login.password)));
    let own = Secret::new(&mac(&hash, &[&utf16(&login.user.chars().flat_map(char::to_uppercase).collect::<alloc::string::String>()), &utf16(login.domain)]));
    wipe(&mut hash);
    let body = [&[1, 1, 0, 0, 0, 0, 0, 0], &time.unwrap_or(fresh.time).to_le_bytes()[..], &fresh.challenge, &[0; 4], &info, &[0; 4]].concat();
    let proof = mac(&own, &[challenge, &body]);
    let base = Secret::new(&mac(&own, &[&proof]));
    // Die alte Antwort braucht nur, wer keine Zeit nennt.
    let old = if time.is_some() { [0; 24].to_vec() } else { [&mac(&own, &[challenge, &fresh.challenge])[..], &fresh.challenge].concat() };
    let (key, sealed) = if flags & KEY_EXCHANGE != 0 {
        let mut sealed = fresh.key.to_vec();
        rc4(&base, &mut sealed);
        (Secret::new(&fresh.key), sealed)
    } else {
        (base, Vec::new())
    };
    let mut message = [&SIGNATURE[..], &3u32.to_le_bytes()].concat();
    message.resize(88, 0);
    for (at, value) in [(28, utf16(login.domain)), (36, utf16(login.user)), (12, old), (20, [&proof[..], &body].concat()), (44, Vec::new()), (52, sealed)] {
        put(&mut message, at, &(value.len() as u16).to_le_bytes());
        put(&mut message, at + 2, &(value.len() as u16).to_le_bytes());
        let place = message.len() as u32;
        put(&mut message, at + 4, &place.to_le_bytes());
        message.extend(value);
    }
    put(&mut message, 60, &flags.to_le_bytes());
    put(&mut message, 64, &VERSION);
    let sum = mac(&key, &[first, question, &message]);
    put(&mut message, 72, &sum);
    Ok((message, key))
}

/// Ein Wert in DER
fn wrap(kind: u8, parts: &[&[u8]]) -> Vec<u8> {
    let length: usize = parts.iter().map(|part| part.len()).sum();
    let mut out = alloc::vec![kind];
    match length {
        0..0x80 => out.push(length as u8),
        0x80..0x100 => out.extend([0x81, length as u8]),
        _ => out.extend([0x82, (length >> 8) as u8, length as u8]),
    }
    parts.iter().for_each(|part| out.extend_from_slice(part));
    out
}
/// Art, Inhalt und was dahinter kommt
fn unwrap(bytes: &[u8]) -> Result<(u8, &[u8], &[u8]), Error> {
    let (&[kind, length], rest) = bytes.split_first_chunk().ok_or(Error::Protocol)?;
    let long = if length < 0x80 { 0 } else { usize::from(length - 0x80) };
    if long > 3 {
        return Err(Error::Protocol);
    }
    let (digits, rest) = rest.split_at_checked(long).ok_or(Error::Protocol)?;
    let length = if long == 0 { length.into() } else { digits.iter().fold(0, |sum, &digit| sum << 8 | usize::from(digit)) };
    let (inside, rest) = rest.split_at_checked(length).ok_or(Error::Protocol)?;
    Ok((kind, inside, rest))
}
const SPNEGO: [u8; 8] = [6, 6, 0x2b, 6, 1, 5, 5, 2];
const NTLM: [u8; 12] = [6, 10, 0x2b, 6, 1, 4, 1, 0x82, 0x37, 2, 2, 10];
pub fn pack_first(token: &[u8]) -> Vec<u8> {
    let list = wrap(0xa0, &[&wrap(0x30, &[&NTLM])]);
    wrap(0x60, &[&SPNEGO, &wrap(0xa0, &[&wrap(0x30, &[&list, &wrap(0xa2, &[&wrap(4, &[token])])])])])
}
pub fn pack_next(token: &[u8]) -> Vec<u8> {
    wrap(0xa1, &[&wrap(0x30, &[&wrap(0xa2, &[&wrap(4, &[token])])])])
}
/// Was in der Antwort des Servers für NTLM steht. Manche Server lassen die Verpackung weg.
pub fn unpack(bytes: &[u8]) -> Result<&[u8], Error> {
    if bytes.starts_with(SIGNATURE) {
        return Ok(bytes);
    }
    let (0xa1, list, _) = unwrap(bytes)? else { return Err(Error::Protocol) };
    let (0x30, mut list, _) = unwrap(list)? else { return Err(Error::Protocol) };
    while !list.is_empty() {
        let (kind, inside, rest) = unwrap(list)?;
        if kind == 0xa2 {
            return match unwrap(inside)? { (4, token, _) => Ok(token), _ => Err(Error::Protocol) };
        }
        list = rest;
    }
    Err(Error::Protocol)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }
    #[test]
    fn old_hashes() {
        // RFC 1320, Anhang A.5
        for (text, sum) in [("", "31d6cfe0d16ae931b73c59d7e0c089c0"), ("abc", "a448017aaf21d8525fc10ae87aa6729d"), ("message digest", "d9130a8164549fe818874806e1c7014b"),
            ("12345678901234567890123456789012345678901234567890123456789012345678901234567890", "e33b4ddc9c38f2199c3e7b164fcc0536")] {
            assert_eq!(hex(&md4(text.as_bytes())), sum);
        }
        let mut text = *b"Plaintext";
        rc4(b"Key", &mut text);
        assert_eq!(hex(&text), "bbf316e8d940af0ad3");
    }
    /// Die Schlüssel aus MS-NLMP, Abschnitt 4.2.4
    #[test]
    fn keys_of_the_specification() {
        let own = mac(&md4(&utf16("Password")), &[&utf16("USER"), &utf16("Domain")]);
        assert_eq!(hex(&own), "0c868a403bfd7a93a3001ef22ef02e3f");
        let info = [&[2u8, 0, 12, 0][..], &utf16("Domain"), &[1, 0, 12, 0], &utf16("Server"), &[0; 4]].concat();
        let body = [&[1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0][..], &[0xaa; 8], &[0; 4], &info, &[0; 4]].concat();
        let proof = mac(&own, &[&[1, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef], &body]);
        assert_eq!(hex(&proof), "68cd0ab851e51c96aabc927bebef6a1c");
        let base = mac(&own, &[&proof]);
        assert_eq!(hex(&base), "8de40ccadbc14a82f15cb0ad0de95ca3");
        let mut key = [0x55; 16];
        rc4(&base, &mut key);
        assert_eq!(hex(&key), "c5dad2544fc9799094ce1ce90bc9d03e");
    }
    #[test]
    fn wrapping() {
        for length in [0, 1, 0x70, 0x7f, 0x80, 0xff, 0x100, 3000] {
            let token = vec![7; length];
            assert_eq!(unpack(&pack_next(&token)).unwrap(), token);
            let whole = pack_next(&token);
            (0..whole.len()).for_each(|end| assert!(unpack(&whole[..end]).is_err()));
        }
        assert!(unpack(&pack_first(b"x")).is_err() && unpack(&[0xa1, 0x84, 0xff, 0xff, 0xff, 0xff]).is_err());
    }
}
