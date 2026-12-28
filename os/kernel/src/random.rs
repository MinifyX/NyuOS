// SPDX-License-Identifier: GPL-2.0-or-later
//! Zufallszahlen für Adressen: ChaCha20 nach RFC 8439. Der Schlüssel wird nach jedem
//! Block ersetzt, aus einem bekannten Zustand lassen sich frühere Werte nicht berechnen.
use crate::sync::SpinLock;

static KEY: SpinLock<[u32; 8]> = SpinLock::new([0; 8]);

pub fn init(seed: &[u64; 4]) {
    let mut key = KEY.lock();
    for (i, word) in seed.iter().enumerate() {
        key[2 * i] = *word as u32;
        key[2 * i + 1] = (*word >> 32) as u32;
    }
}

fn block(key: &[u32; 8], counter: u32) -> [u32; 16] {
    let mut start = [0; 16];
    start[..4].copy_from_slice(&[0x6170_7865, 0x3320_646e, 0x7962_2d32, 0x6b20_6574]);
    start[4..12].copy_from_slice(key);
    start[12] = counter;
    let mut x = start;
    for round in 0..20 {
        for i in 0..4 {
            // Abwechselnd Spalten und Diagonalen.
            let [a, b, c, d] = if round % 2 == 0 {
                [i, 4 + i, 8 + i, 12 + i]
            } else {
                [i, 4 + (i + 1) % 4, 8 + (i + 2) % 4, 12 + (i + 3) % 4]
            };
            for (first, second) in [(16, 12), (8, 7)] {
                x[a] = x[a].wrapping_add(x[b]);
                x[d] = (x[d] ^ x[a]).rotate_left(first);
                x[c] = x[c].wrapping_add(x[d]);
                x[b] = (x[b] ^ x[c]).rotate_left(second);
            }
        }
    }
    core::array::from_fn(|i| x[i].wrapping_add(start[i]))
}

pub fn next() -> u64 {
    let mut key = KEY.lock();
    let mut output = block(&key, 0);
    key.copy_from_slice(&output[..8]);
    let value = u64::from(output[8]) << 32 | u64::from(output[9]);
    // Der neue Schlüssel soll nicht auf dem Stapel liegen bleiben.
    unsafe { core::ptr::write_volatile(&mut output, [0; 16]) };
    value
}

/// Zahl von 0 bis `limit - 1`.
pub fn below(limit: u64) -> u64 {
    (u128::from(next()) * u128::from(limit) >> 64) as u64
}

/// Testwert für einen Nullschlüssel, RFC 8439 Anhang A.1 Nr. 1.
#[cfg(feature = "selftest")]
pub fn known_answer() -> bool {
    block(&[0; 8], 0)[..4] == [0xade0_b876, 0x903d_f1a0, 0xe56a_5d40, 0x28bd_8653]
}
