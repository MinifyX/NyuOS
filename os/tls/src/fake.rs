// SPDX-License-Identifier: GPL-2.0-or-later
//! Nur für Tests: „Zufall“, der jedes Mal gleich ausfällt, damit sich aufgenommene Sitzungen wieder abspielen lassen
use std::cell::Cell;

pub const REQUEST: &[u8] = b"GET / HTTP/1.0\r\nHost: example.test\r\n\r\n";
thread_local!(static STATE: Cell<u64> = const { Cell::new(1) });
#[allow(dead_code)]
pub fn restart() {
    STATE.set(1);
}
pub fn random(out: &mut [u8]) {
    for byte in out {
        let next = STATE.get().wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        STATE.set(next);
        *byte = (next >> 56) as u8;
    }
}
