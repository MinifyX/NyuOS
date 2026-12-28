// SPDX-License-Identifier: GPL-2.0-or-later
//! Pakete mit CBC prüfen. Hier steckt die Prüfsumme unter der Verschlüsselung, und wie lang der Inhalt ist, sagt erst das Füllwerk am
//! Ende. Verrät die Dauer etwas darüber, lässt sich der Inhalt Byte für Byte erraten („Lucky Thirteen“). Deshalb hängt hier weder ein
//! Sprung noch eine Stelle im Speicher vom Inhalt ab, nur von der Länge des Pakets.
use core::hint::black_box;
use krypto::{hash::{Hash, Hmac}, wipe};

/// Lauter Einsen, wenn a < b, sonst 0. Beide unter 2^62
fn below(a: usize, b: usize) -> usize {
    black_box(0usize.wrapping_sub(a.wrapping_sub(b) >> (usize::BITS - 1)))
}
fn equal(a: usize, b: usize) -> usize {
    !(below(a, b) | below(b, a))
}

/// `head`: Nummer, Art und Fassung, `data`: entschlüsselt. Gibt die Länge des Inhalts zurück, wenn Füllwerk und Prüfsumme stimmen.
/// Vorher darf niemand den Inhalt sehen.
pub fn open<H: Hash>(key: &[u8], head: &[u8; 11], data: &[u8]) -> Option<usize> {
    const HEAD: usize = 13;
    let all = data.len();
    if all < H::SIZE + 1 {
        return None;
    }
    let most = all - H::SIZE - 1;
    let given = usize::from(data[all - 1]);
    let mut good = !below(most, given);
    let filling = given & good;
    for back in 0..all.min(256) {
        let wrong = usize::from(data[all - 1 - back] ^ given as u8) & !below(filling, back);
        good &= equal(wrong, 0);
    }
    // Stimmt das Füllwerk nicht, wird trotzdem weitergerechnet, als gäbe es keins.
    let length = most - (filling & good);

    let mut start = [0; HEAD];
    start[..11].copy_from_slice(head);
    start[11..].copy_from_slice(&(length as u16).to_be_bytes());
    let (block_size, longest, end) = (H::BLOCK, HEAD + most, HEAD + length);
    // Bis hierher reicht jeder mögliche Inhalt, das geht auf dem schnellen Weg.
    let sure = longest.saturating_sub(255) / block_size;
    let size_field = if block_size == 128 { 16 } else { 8 };
    let last = (end + size_field) >> block_size.trailing_zeros();
    let byte = |at: usize| if at < HEAD { start[at] } else { data.get(at - HEAD).copied().unwrap_or(0) };
    let mut inner = H::default();
    let mut block = [0u8; 128];
    block[..key.len()].copy_from_slice(key);
    block[..block_size].iter_mut().for_each(|byte| *byte ^= 0x36);
    inner.add(&block[..block_size]);
    for number in 0..sure {
        block[..block_size].iter_mut().enumerate().for_each(|(at, out)| *out = byte(number * block_size + at));
        inner.add(&block[..block_size]);
    }
    let bits = (8 * (block_size + end) as u64).to_be_bytes();
    let mut found = [0u8; 64];
    for number in sure..=(longest + size_field) / block_size {
        let is_last = equal(number, last);
        for (at, out) in block[..block_size].iter_mut().enumerate() {
            let place = number * block_size + at;
            *out = byte(place) & below(place, end) as u8 | 0x80 & equal(place, end) as u8;
            if at >= block_size - 8 {
                *out |= bits[at + 8 - block_size] & is_last as u8;
            }
        }
        inner.add(&block[..block_size]);
        found.iter_mut().zip(inner.state().as_ref()).for_each(|(out, byte)| *out |= byte & is_last as u8);
    }
    block.fill(0);
    block[..key.len()].copy_from_slice(key);
    block[..block_size].iter_mut().for_each(|byte| *byte ^= 0x5c);
    let wanted = H::of(&[&block[..block_size], &found[..H::SIZE]]);
    let mut wrong = 0;
    for (at, wanted) in wanted.as_ref().iter().enumerate() {
        let mut given = 0;
        for place in most.saturating_sub(255) + at..=most + at {
            given |= data[place] & equal(place, length + at) as u8;
        }
        wrong |= given ^ wanted;
    }
    wipe(&mut block);
    good &= equal(usize::from(wrong), 0);
    (good != 0).then_some(length)
}
/// Die gewöhnliche Richtung: Prüfsumme und Füllwerk anhängen
pub fn close<H: Hash>(key: &[u8], head: &[u8; 11], data: &mut alloc::vec::Vec<u8>) {
    let mac = Hmac::<H>::of(key, &[head, &(data.len() as u16).to_be_bytes(), data]);
    data.extend_from_slice(mac.as_ref());
    let filling = 15 - data.len() % 16;
    data.resize(data.len() + filling + 1, filling as u8);
}
