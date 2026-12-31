// SPDX-License-Identifier: GPL-2.0-or-later
//! `Beep`: ein Ton mit dieser Höhe und Länge. Die Funktion kehrt erst zurück, wenn er vorbei ist.
use crate::*;
use alloc::vec::Vec;
use nt::sound::{SoundState, SOUND_RATE, SOUND_RUN};

/// Ein Viertel der vollen Lautstärke, sonst sticht er aus allem heraus
const LOUD: i64 = 8192;
/// So lange wird er am Anfang lauter und am Ende leiser, sonst knackt es. 5 ms
const EDGE: u64 = 240;
/// So viele Paare kommen auf einmal, 100 ms
const PART: u64 = 4800;

/// Sinus einer Stelle der Welle, `at` von 0 bis 2^32, als -32768 bis 32768
fn wave(at: u32) -> i64 {
    let x = i64::from(at as i32 >> 15); // -65536 bis 65535
    let y = (x * (65_536 - x.abs())) >> 15; // Parabel, bis 32768
    // Noch ein Stück ihres Quadrats dazu, dann weicht sie höchstens ein Tausendstel ab.
    y + (((y * y.abs() >> 15) - y) * 7373 >> 15)
}
/// Die Paare ab `from`, von `all`
fn pairs(frequency: u32, from: u64, count: u64, all: u64) -> Vec<[i16; 2]> {
    let step = (u64::from(frequency) << 32) / u64::from(SOUND_RATE);
    (from..from + count).map(|at| {
        let edge = at.min(all - 1 - at).min(EDGE) as i64;
        let value = (wave(at.wrapping_mul(step) as u32) * LOUD / 32_768 * edge / EDGE as i64) as i16;
        [value, value]
    }).collect()
}
#[bridge::export]
pub unsafe extern "system" fn Beep(frequency: u32, milliseconds: u32) -> i32 {
    let all = u64::from(milliseconds) * u64::from(SOUND_RATE) / 1000;
    let mut stream = 0;
    // Höher als die halbe Zahl der Paare lässt sich kein Ton darstellen, zu hören wäre er auch nicht. Fehlen Lautsprecher, bleibt die Pause.
    let plays = all > 0 && (37..=SOUND_RATE / 2).contains(&frequency) && NyuOpenSound(&mut stream, 2 * PART as u32) == Status::SUCCESS;
    if !plays {
        sync::Sleep(milliseconds);
        return 1;
    }
    let mut from = 0;
    while from < all {
        let part = pairs(frequency, from, PART.min(all - from), all);
        if NyuWriteSound(stream, part.as_ptr(), part.len() as u32) != Status::SUCCESS {
            break;
        }
        if from == 0 {
            NyuControlSound(stream, SOUND_RUN, 1);
        }
        from += part.len() as u64;
        wait(stream, if from < all { PART as u32 } else { 0 });
    }
    NtClose(stream);
    1
}
/// Bis nur noch so viele Paare warten
unsafe fn wait(stream: u64, left: u32) {
    let mut state = SoundState::default();
    let mut last = (u32::MAX, 0);
    // Zieht jemand den Lautsprecher ab, geht es nicht weiter. Nach einer halben Sekunde ist dann Schluss.
    while NyuQuerySound(stream, &mut state) == Status::SUCCESS && state.waiting > left && last.1 < 50 {
        last = if state.waiting == last.0 { (last.0, last.1 + 1) } else { (state.waiting, 0) };
        sync::Sleep(10);
    }
}
