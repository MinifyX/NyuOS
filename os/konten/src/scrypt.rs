// SPDX-License-Identifier: GPL-2.0-or-later
//! HMAC-SHA-256 (RFC 2104), PBKDF2 (RFC 8018) und scrypt (RFC 7914). scrypt braucht viel Speicher, deshalb
//! hilft es kaum, Kennwörter auf Grafikkarten durchzuprobieren.
use crate::Error;
use alloc::{vec, vec::Vec};
use netz::sha256::Sha256;

pub fn hmac(key: &[u8], parts: &[&[u8]]) -> [u8; 32] {
    let mut block = [0; 64];
    if key.len() > 64 {
        let mut hash = Sha256::default();
        hash.add(key);
        block[..32].copy_from_slice(&hash.finish());
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let (mut inner, mut outer) = (Sha256::default(), Sha256::default());
    inner.add(&block.map(|byte| byte ^ 0x36));
    parts.iter().for_each(|part| inner.add(part));
    outer.add(&block.map(|byte| byte ^ 0x5c));
    outer.add(&inner.finish());
    outer.finish()
}

pub fn pbkdf2(password: &[u8], salt: &[u8], rounds: u32, out: &mut [u8]) {
    for (i, target) in out.chunks_mut(32).enumerate() {
        let mut last = hmac(password, &[salt, &(i as u32 + 1).to_be_bytes()]);
        let mut sum = last;
        for _ in 1..rounds {
            last = hmac(password, &[&last]);
            sum.iter_mut().zip(last).for_each(|(sum, byte)| *sum ^= byte);
        }
        target.copy_from_slice(&sum[..target.len()]);
    }
}

type Block = [u32; 16];

fn salsa(block: &mut Block) {
    let mut x = *block;
    // Ausgeschrieben, damit jede Stelle feststeht: So ist es im Kernel, der hier ohne SSE auskommt, um ein Vielfaches schneller.
    macro_rules! quarter {
        ($($a:literal $b:literal $c:literal $d:literal),*) => { $(
            x[$b] ^= x[$a].wrapping_add(x[$d]).rotate_left(7);
            x[$c] ^= x[$b].wrapping_add(x[$a]).rotate_left(9);
            x[$d] ^= x[$c].wrapping_add(x[$b]).rotate_left(13);
            x[$a] ^= x[$d].wrapping_add(x[$c]).rotate_left(18);
        )* };
    }
    for _ in 0..4 {
        // Erst die Spalten, dann die Zeilen
        quarter!(0 4 8 12, 5 9 13 1, 10 14 2 6, 15 3 7 11);
        quarter!(0 1 2 3, 5 6 7 4, 10 11 8 9, 15 12 13 14);
    }
    block.iter_mut().zip(x).for_each(|(word, x)| *word = word.wrapping_add(x));
}
fn mix(from: &[Block], to: &mut [Block]) {
    let mut x = from[from.len() - 1];
    for (i, block) in from.iter().enumerate() {
        x.iter_mut().zip(block).for_each(|(x, word)| *x ^= word);
        salsa(&mut x);
        to[i / 2 + if i % 2 == 0 { 0 } else { from.len() / 2 }] = x;
    }
}

/// Aufwand: `1 << cost` Schritte mit je 1 KiB Speicher, das Ganze `lanes`-mal nacheinander
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Work {
    pub cost: u8,
    pub lanes: u8,
}
impl Work {
    /// 32 MiB, dreimal
    pub const USUAL: Work = Work { cost: 15, lanes: 3 };
    /// Mehr nimmt der Leser nicht an, sonst legt eine kaputte Datei den Rechner lahm.
    pub fn is_fine(self) -> bool {
        (10..=17).contains(&self.cost) && (1..=8).contains(&self.lanes)
    }
}
/// Zwei Hälften mal acht
const WIDTH: usize = 16;
/// So viele Schritte liegen am Stück im Speicher, zusammen 1 MiB.
const PIECE: usize = 1024;

/// Die erste Hälfte weist das Kennwort nach, die zweite kann etwas verschließen: Aus der einen folgt nichts über die andere.
pub fn scrypt(password: &[u8], salt: &[u8], work: Work) -> Result<[[u8; 32]; 2], Error> {
    let mut bytes = vec![0; usize::from(work.lanes) * WIDTH * 64];
    pbkdf2(password, salt, 1, &mut bytes);
    let count = 1usize << work.cost;
    let mut memory: Vec<Vec<Block>> = Vec::new();
    for at in (0..count).step_by(PIECE) {
        let mut piece = Vec::new();
        piece.try_reserve_exact((count - at).min(PIECE) * WIDTH).map_err(|_| Error::Memory)?;
        piece.resize((count - at).min(PIECE) * WIDTH, [0; 16]);
        memory.push(piece);
    }
    for lane in bytes.chunks_exact_mut(WIDTH * 64) {
        let mut x = [[0u32; 16]; WIDTH];
        for (word, bytes) in x.as_flattened_mut().iter_mut().zip(lane.chunks_exact(4)) {
            *word = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        }
        let mut next = x;
        for at in 0..count {
            memory[at / PIECE][at % PIECE * WIDTH..][..WIDTH].copy_from_slice(&x);
            mix(&x, &mut next);
            core::mem::swap(&mut x, &mut next);
        }
        for _ in 0..count {
            let at = x[WIDTH - 1][0] as usize % count;
            let old = &memory[at / PIECE][at % PIECE * WIDTH..][..WIDTH];
            x.as_flattened_mut().iter_mut().zip(old.as_flattened()).for_each(|(x, old)| *x ^= old);
            mix(&x, &mut next);
            core::mem::swap(&mut x, &mut next);
        }
        for (bytes, word) in lane.chunks_exact_mut(4).zip(x.as_flattened()) {
            bytes.copy_from_slice(&word.to_le_bytes());
        }
    }
    let mut out = [[0; 32]; 2];
    pbkdf2(password, &bytes, 1, out.as_flattened_mut());
    Ok(out)
}
/// Vergleicht immer alles. Die Dauer verrät nicht, wie weit es stimmt.
pub fn same(a: &[u8; 32], b: &[u8; 32]) -> bool {
    core::hint::black_box(a.iter().zip(b).fold(0, |sum, (a, b)| sum | a ^ b)) == 0
}
