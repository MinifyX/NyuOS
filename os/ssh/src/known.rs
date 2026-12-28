// SPDX-License-Identifier: GPL-2.0-or-later
//! `known_hosts`: welcher Server welchen Schlüssel hat, im Format von OpenSSH
use crate::{keys::Public, wire::{from_base64, padded_base64}};
use alloc::{format, string::String, vec::Vec};

#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    Known,
    New,
    /// Bekannt ist nur eine andere Art von Schlüssel, in dieser Zeile.
    OtherKind(usize),
    /// Bekannt ist ein anderer Schlüssel derselben Art, in dieser Zeile.
    Changed(usize),
    /// Dieser Schlüssel ist in dieser Zeile gesperrt.
    Revoked(usize),
}

/// Name in der Datei: `host`, bei anderem Port `[host]:port`
pub fn place(host: &str, port: u16) -> String {
    let host = host.to_lowercase();
    if port == 22 { host } else { format!("[{host}]:{port}") }
}
struct Line<'a> {
    number: usize,
    revoked: bool,
    key: Option<Public>,
    kind: &'a str,
}
/// Alle Zeilen, die für diesen Namen gelten
fn lines<'a>(text: &'a str, place: &'a str) -> impl Iterator<Item = Line<'a>> {
    text.lines().enumerate().filter_map(move |(at, line)| {
        let mut words = line.split_ascii_whitespace();
        let mut first = words.next().filter(|word| !word.starts_with('#'))?;
        let mark = first.starts_with('@').then_some(first);
        if mark.is_some() {
            first = words.next()?;
        }
        // Zeilen für Zertifikate gelten hier nicht, die kennt NyuOS nicht.
        if mark.is_some_and(|mark| mark != "@revoked") || !fits(first, place) {
            return None;
        }
        let kind = words.next()?;
        let key = words.next().and_then(from_base64).and_then(|blob| Public::read(&blob).ok()).filter(|key| key.name() == kind);
        Some(Line { number: at + 1, revoked: mark.is_some(), key, kind })
    })
}
pub fn check(text: &str, place: &str, key: &Public) -> Verdict {
    let all: Vec<Line> = lines(text, place).collect();
    let is_same = |line: &&Line| line.key.as_ref() == Some(key);
    if let Some(line) = all.iter().find(|line| line.revoked && is_same(line)) {
        return Verdict::Revoked(line.number);
    }
    let good = || all.iter().filter(|line| !line.revoked);
    if good().any(|line| is_same(&line)) {
        return Verdict::Known;
    }
    match (good().find(|line| line.kind == key.name()), good().next()) {
        (Some(line), _) => Verdict::Changed(line.number),
        (None, Some(line)) => Verdict::OtherKind(line.number),
        _ => Verdict::New,
    }
}
/// Diese Arten sind schon bekannt. Danach fragt der Client zuerst, sonst sähe ein gewöhnlicher Server plötzlich neu aus.
pub fn kinds(text: &str, place: &str) -> Vec<&'static str> {
    lines(text, place).filter(|line| !line.revoked).filter_map(|line| line.key.map(|key| key.name())).collect()
}
pub fn entry(place: &str, key: &Public) -> String {
    format!("{place} {} {}\n", key.name(), padded_base64(&key.write()))
}

fn fits(patterns: &str, place: &str) -> bool {
    if let Some(hashed) = patterns.strip_prefix("|1|") {
        let Some((salt, hash)) = hashed.split_once('|') else { return false };
        let (Some(salt), Some(hash)) = (from_base64(salt), from_base64(hash)) else { return false };
        return hash[..] == hmac_sha1(&salt, place.as_bytes());
    }
    let mut found = false;
    for pattern in patterns.split(',') {
        let (not, pattern) = pattern.strip_prefix('!').map_or((false, pattern), |pattern| (true, pattern));
        if matches(pattern.as_bytes(), place.as_bytes()) {
            if not {
                return false;
            }
            found = true;
        }
    }
    found
}
fn matches(pattern: &[u8], text: &[u8]) -> bool {
    fits_pattern(&pattern.to_ascii_lowercase(), &text.to_ascii_lowercase())
}
/// `*` steht für beliebig viele, `?` für ein Zeichen. Braucht höchstens Länge mal Länge Schritte.
pub fn fits_pattern<T: Copy + PartialEq + From<u8>>(pattern: &[T], text: &[T]) -> bool {
    let (any, one) = (T::from(b'*'), T::from(b'?'));
    let (mut p, mut t, mut star) = (0, 0, None);
    while t < text.len() {
        match pattern.get(p) {
            Some(c) if *c == any => {
                star = Some((p, t));
                p += 1;
            }
            Some(c) if *c == one || *c == text[t] => (p, t) = (p + 1, t + 1),
            _ => match &mut star {
                Some((at, from)) => {
                    *from += 1;
                    (p, t) = (*at + 1, *from);
                }
                None => return false,
            },
        }
    }
    pattern[p..].iter().all(|&c| c == any)
}

/// Nur zum Lesen gehashter Zeilen, deren Format gibt es nicht anders. Verstecken soll es die Namen, geschützt ist damit nichts.
fn sha1(parts: &[&[u8]]) -> [u8; 20] {
    let mut data = parts.concat();
    let bits = data.len() as u64 * 8;
    data.push(0x80);
    data.resize(data.len().next_multiple_of(64), 0);
    if data.len() as u64 * 8 < bits + 72 {
        data.resize(data.len() + 64, 0);
    }
    let end = data.len() - 8;
    data[end..].copy_from_slice(&bits.to_be_bytes());
    let mut state = [0x67452301u32, 0xefcdab89, 0x98badcfe, 0x10325476, 0xc3d2e1f0];
    for block in data.as_chunks::<64>().0 {
        let mut w = [0u32; 80];
        w.iter_mut().zip(block.as_chunks().0).for_each(|(w, bytes)| *w = u32::from_be_bytes(*bytes));
        (16..80).for_each(|i| w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1));
        let [mut a, mut b, mut c, mut d, mut e] = state;
        for (i, w) in w.into_iter().enumerate() {
            let (f, k) = match i / 20 {
                0 => (b & c | !b & d, 0x5a827999),
                1 => (b ^ c ^ d, 0x6ed9eba1),
                2 => (b & c | b & d | c & d, 0x8f1bbcdc),
                _ => (b ^ c ^ d, 0xca62c1d6),
            };
            let next = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(w);
            (a, b, c, d, e) = (next, a, b.rotate_left(30), c, d);
        }
        state.iter_mut().zip([a, b, c, d, e]).for_each(|(state, value)| *state = state.wrapping_add(value));
    }
    let mut out = [0; 20];
    out.as_chunks_mut().0.iter_mut().zip(state).for_each(|(bytes, word)| *bytes = word.to_be_bytes());
    out
}
fn hmac_sha1(key: &[u8], text: &[u8]) -> [u8; 20] {
    let mut block = [0; 64];
    let short = if key.len() > 64 { &sha1(&[key])[..] } else { key };
    block[..short.len()].copy_from_slice(short);
    sha1(&[&block.map(|byte| byte ^ 0x5c), &sha1(&[&block.map(|byte| byte ^ 0x36), text])])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hashes() {
        // FIPS 180, RFC 2202
        assert_eq!(padded_base64(&sha1(&[b"abc"])), "qZk+NkcGgWq6PiVxeFDCbJzQ2J0=");
        assert_eq!(hmac_sha1(b"Jefe", b"what do ya want for nothing?")[..4], [0xef, 0xfc, 0xdf, 0x6a]);
        for length in 50..70 {
            // Jede Länge um die Blockgrenze herum läuft durch.
            assert_ne!(sha1(&[&alloc::vec![1; length]]), sha1(&[&alloc::vec![1; length + 1]]));
        }
    }
    #[test]
    fn patterns() {
        for (pattern, text, wanted) in [("*", "", true), ("a*c", "abbc", true), ("a*c", "abbd", false), ("?", "", false), ("*.test", "nyu.TEST", true), ("**x", "yx", true),
            ("[a.test]:22?2", "[a.test]:2222", true), ("a", "ab", false)] {
            assert_eq!(matches(pattern.as_bytes(), text.as_bytes()), wanted, "{pattern} {text}");
        }
        assert!(fits("a.test,*.b.test,!x.b.test", "y.b.test") && !fits("a.test,*.b.test,!x.b.test", "x.b.test") && !fits("!a", "b"));
        // Auch bei bösen Mustern bleibt es schnell.
        assert!(!matches(format!("{}b", "a*".repeat(200)).as_bytes(), "a".repeat(100_000).as_bytes()));
    }
}
