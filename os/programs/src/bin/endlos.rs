// SPDX-License-Identifier: GPL-2.0-or-later
//! Rechnet, bis es beendet wird. Alles andere muss dabei bedienbar bleiben.
#![no_std]
#![no_main]

programs::entry!(main);

fn main() {
    loop {
        core::hint::spin_loop();
    }
}
