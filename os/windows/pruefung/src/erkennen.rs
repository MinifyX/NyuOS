// SPDX-License-Identifier: GPL-2.0-or-later
//! Wer die richtigen Tasten drückt, landet bei jedem Layout am Ende genau dort. Nur bei vier Paaren steht auf allen Tasten dasselbe, dort
//! bleiben beide übrig.
use crate::guess::{answer, keys, printed, question, remaining};
use alloc::vec::Vec;
use nt::keyboard::{Layout, LAYOUTS};

/// Finnisch und Schwedisch, Kroatisch und Slowenisch, Schweiz deutsch und französisch, Großbritannien und Irland
const SAME: [[u32; 2]; 4] = [[0x40b, 0x41d], [0x41a, 0x424], [0x807, 0x100c], [0x809, 0x1809]];

/// Was auf dieser Taste steht, egal ob oben oder unten
fn signs(layout: &Layout, scan: u8) -> [Option<char>; 2] {
    let mut all = [false, true].map(|shift| printed(layout, scan, shift));
    all.sort_unstable();
    all
}

pub fn run() {
    let all: Vec<&Layout> = LAYOUTS.iter().collect();
    assert!(question(&all) == Some('Z'), "Erste Frage: {:?}", question(&all));
    for wanted in &all {
        let (mut left, mut steps) = (all.clone(), 0);
        while let Some(c) = question(&left) {
            // So sucht ein Mensch: Wo steht das auf meiner Tastatur?
            let pressed = keys().find(|&scan| [false, true].iter().any(|&shift| printed(wanted, scan, shift) == Some(c)) || wanted.alt_gr.iter().any(|one| one.0 == scan && one.1 == c));
            let before = left.len();
            left = answer(&left, c, pressed);
            steps += 1;
            assert!(left.len() < before && left.iter().any(|one| one.id == wanted.id), "{}: {c} bei {pressed:?}", wanted.name);
        }
        let mut ids: Vec<u32> = left.iter().map(|one| one.id).collect();
        ids.sort_unstable();
        let is_exact = match SAME.iter().find(|pair| pair.contains(&wanted.id)) {
            Some(pair) => ids == *pair && keys().all(|scan| signs(left[0], scan) == signs(left[1], scan)),
            None => ids == [wanted.id],
        };
        assert!(is_exact && steps <= remaining(&all), "{}: {ids:x?} übrig nach {steps}", wanted.name);
    }
}
