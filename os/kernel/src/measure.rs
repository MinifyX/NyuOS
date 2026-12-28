// SPDX-License-Identifier: GPL-2.0-or-later
//! Messpunkte in CPU-Takten. In einer simulierten CPU (QEMU ohne Beschleunigung)
//! taugen die Werte nur zum Vergleich untereinander.
use core::arch::x86_64::{_mm_lfence, _rdtsc};

pub struct Result {
    pub fastest: u64,
    pub average: u64,
}

/// Führt `work` mehrmals aus. `lfence` verhindert, dass die CPU die Messung umsortiert.
pub fn cycles(runs: u32, mut work: impl FnMut()) -> Result {
    let now = || unsafe {
        _mm_lfence();
        let time = _rdtsc();
        _mm_lfence();
        time
    };
    let (mut fastest, mut total) = (u64::MAX, 0);
    for _ in 0..runs {
        let start = now();
        work();
        let time = now().saturating_sub(start);
        fastest = fastest.min(time);
        total += time;
    }
    Result { fastest, average: total / u64::from(runs.max(1)) }
}
