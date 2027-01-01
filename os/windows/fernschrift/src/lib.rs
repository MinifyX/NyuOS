// SPDX-License-Identifier: GPL-2.0-or-later
//! Chinesische, koreanische und bunte Zeichen für Programme, gelesen aus `C:\Windows\Fonts`, sobald eines vorkommt
#![no_std]
extern crate alloc;

use client::{kernel32::{CloseHandle, CreateFileW, ReadFile}, Mutex};
use alloc::{format, vec::Vec};
use grafik::far::{self, Far, Known, Library, Supply, FILES};

static STORE: Mutex<(Library, Known)> = Mutex::new((Library::new(), Known::new()));

/// Ab jetzt zeichnet `grafik` in diesem Programm auch solche Zeichen.
pub fn start() {
    static SUPPLY: Supply = get;
    far::supply(&SUPPLY);
}
fn get(c: char) -> Far {
    let mut store = STORE.lock();
    let (library, known) = &mut *store;
    known.get(c).unwrap_or_else(|| {
        let found = library.load(c, &mut |number, start, length| unsafe { read(number, start, length) });
        known.put(c, found.clone());
        found
    })
}
unsafe fn read(number: usize, start: u64, length: usize) -> Option<Vec<u8>> {
    const READ: u32 = 0x8000_0000;
    let name: Vec<u16> = format!("C:\\Windows\\Fonts\\{}\0", FILES[number]).encode_utf16().collect();
    let file = CreateFileW(name.as_ptr(), READ, 7, 0, 3, 0x80, 0);
    if file == client::NO_HANDLE {
        return None;
    }
    let mut bytes = alloc::vec![0; length];
    // OVERLAPPED nennt nur die Stelle, gewartet wird trotzdem.
    let mut place: [nt::Word; 5] = [0; 5];
    let words = place.as_mut_ptr().cast::<u32>();
    let at = 2 * size_of::<nt::Word>() / 4;
    words.add(at).write(start as u32);
    words.add(at + 1).write((start >> 32) as u32);
    let mut count = 0;
    let done = ReadFile(file, bytes.as_mut_ptr(), length as u32, &mut count, place.as_mut_ptr() as u64);
    CloseHandle(file);
    (done != 0 && count as usize == length).then_some(bytes)
}
