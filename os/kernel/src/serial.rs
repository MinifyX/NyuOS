// SPDX-License-Identifier: GPL-2.0-or-later
//! Serielle Schnittstelle COM1 (16550), vor allem für Tests und Fehlersuche.
use crate::port::{read8, write8};
use core::fmt;

const COM1: u16 = 0x3f8;

pub struct Serial {
    /// Viele PCs haben sie nicht mehr. Dann soll nicht jedes Zeichen neu darauf warten.
    missing: bool,
}

impl Serial {
    /// Noch nicht eingestellt
    pub const OFF: Self = Serial { missing: true };

    pub fn new() -> Self {
        // Interrupts aus, 115200 Baud, 8 Datenbits, keine Parität, 1 Stoppbit, FIFO an.
        for (offset, value) in [(1, 0), (3, 0x80), (0, 1), (1, 0), (3, 3), (2, 0xc7), (4, 3)] {
            unsafe { write8(COM1 + offset, value) };
        }
        Serial { missing: false }
    }

    fn byte(&mut self, byte: u8) {
        // Begrenzt warten: Fehlt die Schnittstelle, darf der Start nicht hängen.
        if self.missing {
            return;
        }
        self.missing = (0..100_000).all(|_| unsafe { read8(COM1 + 5) } & 0x20 == 0);
        unsafe { write8(COM1, byte) };
    }
}

impl fmt::Write for Serial {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        for byte in text.bytes() {
            if byte == b'\n' {
                self.byte(b'\r');
            }
            self.byte(byte);
        }
        Ok(())
    }
}
