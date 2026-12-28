// SPDX-License-Identifier: GPL-2.0-or-later
//! Erstes Programm im User-Mode.
#![no_std]
#![no_main]
use programs::{arguments, println, thread_block};

programs::entry!(main);

fn main() {
    println!("Hallo aus einem eigenen Prozess!");
    println!("Prozess {}, Thread {}", thread_block(nt::offset::TEB_PROCESS_ID),
        thread_block(nt::offset::TEB_THREAD_ID));
    let arguments = arguments();
    if !arguments.is_empty() {
        let mut text = [0u8; 256];
        let mut used = 0;
        for c in char::decode_utf16(arguments.iter().copied()).flatten() {
            if used + 4 > text.len() {
                break;
            }
            used += c.encode_utf8(&mut text[used..]).len();
        }
        println!("Angaben: {}", core::str::from_utf8(&text[..used]).unwrap_or("?"));
    }
}
