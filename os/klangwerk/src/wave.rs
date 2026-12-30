// SPDX-License-Identifier: GPL-2.0-or-later
//! Schreibt den fertigen Klang als WAV, in der Form, die der Mischer ohne Umrechnen nimmt.
use crate::{Pair, RATE};
use alloc::vec::Vec;

pub fn write(pairs: &[Pair]) -> Vec<u8> {
    let long = pairs.len() as u32 * 4;
    let mut bytes = Vec::with_capacity(44 + long as usize);
    bytes.extend(b"RIFF");
    bytes.extend((36 + long).to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16u32.to_le_bytes());
    bytes.extend([1u16, 2].iter().flat_map(|value| value.to_le_bytes()));
    bytes.extend([RATE as u32, RATE as u32 * 4].iter().flat_map(|value| value.to_le_bytes()));
    bytes.extend([4u16, 16].iter().flat_map(|value| value.to_le_bytes()));
    bytes.extend(b"data");
    bytes.extend(long.to_le_bytes());
    bytes.extend(pairs.iter().flatten().flat_map(|value| ((value.clamp(-1.0, 1.0) * 32_767.0) as i16).to_le_bytes()));
    bytes
}
