// SPDX-License-Identifier: GPL-2.0-or-later
//! Der Hinweiston beim Einstellen der Lautstärke. Er heißt „Strömung“ und kommt aus `klaenge/Lautstaerke.flac`, über 5500 Hz abgeschnitten.
use super::{quieter, FRAMES};

/// Paare mit 16 Bit, 12000 in der Sekunde. Höheres kommt darin nicht vor, und so ist er nur ein Viertel so groß.
static DATA: &[u8] = include_bytes!("hinweis.pcm");
const FINE: usize = 4;
const LONG: usize = DATA.len() / 4 * FINE;

#[derive(Clone, Copy)]
pub struct Note {
    at: usize,
    loud: u32,
    /// Der nächste ist schon da. Im nächsten Stück klingt er aus, sonst würde es knacken.
    ending: bool,
}
impl Note {
    pub const NONE: Note = Note { at: LONG, loud: 0, ending: false };
    pub fn new(loud: u32) -> Note {
        Note { at: 0, loud, ending: false }
    }
    pub fn is_on(&self) -> bool {
        self.at < LONG
    }
    pub fn ending(self) -> Note {
        Note { ending: true, ..self }
    }
    /// Ein Wert bei 48000 in der Sekunde, dazwischen geht es gerade weiter.
    fn value(at: usize, side: usize) -> i32 {
        let read = |at: usize| DATA.get(at * 4 + side * 2..at * 4 + side * 2 + 2).map_or(0, |two| i32::from(i16::from_le_bytes([two[0], two[1]])));
        let (whole, rest) = (at / FINE, (at % FINE) as i32);
        (read(whole) * (FINE as i32 - rest) + read(whole + 1) * rest) / FINE as i32
    }
    pub fn mix(&mut self, sum: &mut [[i32; 2]; FRAMES]) {
        if !self.is_on() {
            return;
        }
        for (i, pair) in sum.iter_mut().enumerate() {
            for side in 0..2 {
                let value = quieter(Self::value(self.at + i, side), self.loud);
                pair[side] += if self.ending { value * (FRAMES - i) as i32 / FRAMES as i32 } else { value };
            }
        }
        self.at = if self.ending { LONG } else { self.at + FRAMES };
    }
}

#[cfg(feature = "selftest")]
pub fn test() {
    use nt::sound::SOUND_FULL;
    let play = |mut note: Note| {
        let mut all = alloc::vec::Vec::new();
        while note.is_on() {
            let mut sum = [[0; 2]; FRAMES];
            note.mix(&mut sum);
            all.extend(sum);
        }
        all
    };
    let (whole, half) = (play(Note::new(SOUND_FULL)), play(Note::new(SOUND_FULL / 2)));
    let top = |all: &[[i32; 2]]| all.iter().flatten().map(|value| value.abs()).max().unwrap_or(0);
    // Zu hören, aber nie aufdringlich, kein Knacken am Anfang, am Ende und dazwischen
    assert!((2_000..12_000).contains(&top(&whole)) && (top(&half) * 2).abs_diff(top(&whole)) <= 2, "{}", top(&whole));
    let jump = |all: &[[i32; 2]]| all.windows(2).map(|two| (two[0][0] - two[1][0]).abs()).max().unwrap_or(0);
    assert!(top(&whole[..4]) < 40 && whole[whole.len() - 1] == [0; 2] && jump(&whole) < 600, "{}", jump(&whole));
    let mut note = Note::new(SOUND_FULL);
    note.mix(&mut [[0; 2]; FRAMES]);
    let end = play(note.ending());
    assert!(end.len() == FRAMES && end[0] == whole[FRAMES] && top(&end[FRAMES - 1..]) < 40 && !Note::NONE.is_on());
}
