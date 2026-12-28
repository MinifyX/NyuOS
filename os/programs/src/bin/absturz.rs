// SPDX-License-Identifier: GPL-2.0-or-later
//! Stürzt absichtlich ab. Das System muss weiterlaufen.
#![no_std]
#![no_main]
use programs::println;

programs::entry!(main);

fn main() {
    println!("Dieses Programm greift gleich auf fremden Speicher zu.");
    unsafe { core::hint::black_box(0xffff_8000_0000_0000 as *const u64).read_volatile() };
}
