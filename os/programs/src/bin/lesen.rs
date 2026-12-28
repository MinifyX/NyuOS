// SPDX-License-Identifier: GPL-2.0-or-later
//! Gibt eine Textdatei aus: `start lesen C:\Willkommen.txt`
#![no_std]
#![no_main]
use nt::Status;
use programs::{arguments, exit, open, output, println, read, NtWriteFile};

programs::entry!(main);

fn main() {
    let mut buffer = [0; 4096];
    let result = open(arguments()).and_then(|file| loop {
        match read(file, &mut buffer) {
            Ok(count) => unsafe {
                NtWriteFile(output(), 0, 0, 0, &mut [0; 2], buffer.as_ptr(), count as u32, 0, 0);
            },
            Err(Status::END_OF_FILE) => break Ok(()),
            Err(error) => break Err(error),
        }
    });
    if let Err(status) = result {
        println!("Datei nicht lesbar: {}", status.text());
        exit(status);
    }
}
