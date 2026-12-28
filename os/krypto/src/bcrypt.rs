// SPDX-License-Identifier: GPL-2.0-or-later
//! `bcrypt_pbkdf` von OpenBSD: So schützt OpenSSH Schlüsseldateien mit einem Kennwort.
//!
//! Blowfish liest Tabellen an geheimen Stellen, das Verfahren geht nicht anders. Es läuft nur auf dem eigenen PC, wenn der
//! Benutzer sein Kennwort eingibt.
use crate::{hash::{Hash, Sha512}, wipe};
use alloc::{vec, vec::Vec};

/// 18 Rundenschlüssel, dahinter vier Tabellen zu 256
const WORDS: usize = 18 + 4 * 256;
type State = [u32];

/// Am Anfang stehen dort die Nachkommastellen von Pi: 16 · arctan(1/5) - 4 · arctan(1/239), ausgerechnet statt abgeschrieben.
fn digits_of_pi() -> Vec<u32> {
    // Vorn die ganze Zahl, hinten zwei Wörter für Rundungsfehler
    const LENGTH: usize = WORDS + 3;
    fn divide(number: &mut [u32], by: u32) {
        number.iter_mut().fold(0, |rest, word| {
            let whole = u64::from(rest) << 32 | u64::from(*word);
            *word = (whole / u64::from(by)) as u32;
            (whole % u64::from(by)) as u32
        });
    }
    let mut sum = vec![0u32; LENGTH];
    for (start, by, first) in [(16, 5, true), (4, 239, false)] {
        let mut power = vec![0u32; LENGTH];
        power[0] = start;
        divide(&mut power, by);
        let (mut plus, mut n, mut from) = (first, 1, 0);
        while from < LENGTH {
            let mut part = power[from..].to_vec();
            divide(&mut part, n);
            let mut carry = false;
            for (word, &part) in sum[from..].iter_mut().zip(&part).rev() {
                (*word, carry) = if plus { word.carrying_add(part, carry) } else { word.borrowing_sub(part, carry) };
            }
            for word in sum[..from].iter_mut().rev() {
                (*word, carry) = if plus { word.carrying_add(0, carry) } else { word.borrowing_sub(0, carry) };
            }
            divide(&mut power[from..], by * by);
            (plus, n) = (!plus, n + 2);
            while power.get(from) == Some(&0) {
                from += 1;
            }
        }
    }
    sum[1..=WORDS].to_vec()
}

fn encrypt(state: &State, [mut l, mut r]: [u32; 2]) -> [u32; 2] {
    let (keys, tables) = state.split_at(18);
    let look = |table: usize, x: u32| tables[256 * table + (x >> (24 - 8 * table) & 255) as usize];
    for i in 0..16 {
        l ^= keys[i];
        r ^= (look(0, l).wrapping_add(look(1, l)) ^ look(2, l)).wrapping_add(look(3, l));
        (l, r) = (r, l);
    }
    [r ^ keys[17], l ^ keys[16]]
}
fn word(bytes: &[u8], at: usize) -> u32 {
    (0..4).fold(0, |sum, i| sum << 8 | u32::from(bytes[(at + i) % bytes.len()]))
}
fn expand(state: &mut State, salt: Option<&[u8; 64]>, key: &[u8; 64]) {
    (0..18).for_each(|i| state[i] ^= word(key, 4 * i));
    let mut last = [0; 2];
    for i in 0..WORDS / 2 {
        if let Some(salt) = salt {
            last[0] ^= word(salt, 8 * i);
            last[1] ^= word(salt, 8 * i + 4);
        }
        last = encrypt(state, last);
        state[2 * i..2 * i + 2].copy_from_slice(&last);
    }
}
fn hash(pi: &State, state: &mut State, password: &[u8; 64], salt: &[u8; 64]) -> [u8; 32] {
    state.copy_from_slice(pi);
    expand(state, Some(salt), password);
    for _ in 0..64 {
        expand(state, None, salt);
        expand(state, None, password);
    }
    let text = b"OxychromaticBlowfishSwatDynamite";
    let mut out = [0; 32];
    for (at, bytes) in out.as_chunks_mut::<8>().0.iter_mut().enumerate() {
        let [l, r] = (0..64).fold([word(text, 8 * at), word(text, 8 * at + 4)], |pair, _| encrypt(state, pair));
        bytes[..4].copy_from_slice(&l.to_le_bytes());
        bytes[4..].copy_from_slice(&r.to_le_bytes());
    }
    out
}

/// Mehr nimmt der Leser nicht an, sonst legt eine kaputte Datei den Rechner lahm. Üblich sind 16 bis 24.
pub const MOST_ROUNDS: u32 = 1000;
/// Leitet einen Schlüssel aus einem Kennwort ab. `false`, wenn die Angaben nicht taugen.
#[must_use]
pub fn derive(password: &[u8], salt: &[u8], rounds: u32, key: &mut [u8]) -> bool {
    if password.is_empty() || salt.is_empty() || key.is_empty() || key.len() > 1024 || !(1..=MOST_ROUNDS).contains(&rounds) {
        return false;
    }
    let pi = digits_of_pi();
    let mut state = vec![0; WORDS];
    let mut password = Sha512::of(&[password]);
    // Die Bytes der Blöcke liegen verschränkt im Schlüssel.
    let count = key.len().div_ceil(32);
    for block in 0..count {
        let mut last = hash(&pi, &mut state, &password, &Sha512::of(&[salt, &(block as u32 + 1).to_be_bytes()]));
        let mut sum = last;
        for _ in 1..rounds {
            last = hash(&pi, &mut state, &password, &Sha512::of(&[&last]));
            sum.iter_mut().zip(last).for_each(|(sum, byte)| *sum ^= byte);
        }
        key[block..].iter_mut().step_by(count).zip(sum).for_each(|(byte, sum)| *byte = sum);
        wipe(&mut last);
        wipe(&mut sum);
    }
    wipe(&mut state);
    wipe(&mut password);
    true
}

#[cfg(test)]
#[test]
fn pi() {
    let pi = digits_of_pi();
    assert_eq!(pi[..4], [0x243f6a88, 0x85a308d3, 0x13198a2e, 0x03707344]);
    // Anfang und Ende der Tabellen
    assert_eq!((pi[18], pi[WORDS - 1]), (0xd1310ba6, 0x3ac372e6));
}
