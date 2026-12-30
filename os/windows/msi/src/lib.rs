// SPDX-License-Identifier: GPL-2.0-or-later
//! Windows Installer: Pakete öffnen, abfragen und installieren. Was in einem Paket steht und was daraus folgt, weiß `msikern`,
//! hier stehen die Funktionen für Programme.
#![no_std]
#![allow(non_snake_case, clippy::missing_safety_doc, clippy::too_many_arguments)]
extern crate alloc;
mod database;
mod files;
mod handles;
mod host;
mod machine;
mod package;
mod product;
mod record;
mod runner;
mod session;
mod window;

use client::letters::Letters;
use msikern::code;

/// Dieselbe Funktion für „A“ und „W“: Beide rufen `$work` mit ihrer Art Text.
#[macro_export]
macro_rules! both {
    ($($a:ident $w:ident $work:path => ($($name:ident: [$($kind:tt)*]),*);)*) => {$(
        #[bridge::export]
        pub unsafe extern "system" fn $a($($name: $($kind)*),*) -> u32 {
            $work(client::letters::Letters::A, $($name),*)
        }
        #[bridge::export]
        pub unsafe extern "system" fn $w($($name: $($kind)*),*) -> u32 {
            $work(client::letters::Letters::W, $($name),*)
        }
    )*};
}
/// Gibt Text zurück, wie es alle diese Funktionen tun: `room` nennt vorher den Platz samt Null, danach die Länge ohne sie. Was zu lang ist,
/// steht gekürzt da.
unsafe fn put(letters: Letters, text: &str, buffer: *mut u8, room: *mut u32) -> u32 {
    let bytes = letters.bytes(text);
    let length = bytes.len() / letters.size() - 1;
    if room.is_null() {
        return code::INVALID_PARAMETER;
    }
    let free = room.read() as usize;
    room.write(length as u32);
    if buffer.is_null() {
        return code::SUCCESS;
    }
    if length < free {
        core::ptr::copy_nonoverlapping(bytes.as_ptr(), buffer, bytes.len());
        return code::SUCCESS;
    }
    if free > 0 {
        core::ptr::copy_nonoverlapping(bytes.as_ptr(), buffer, (free - 1) * letters.size());
        core::ptr::write_bytes(buffer.add((free - 1) * letters.size()), 0, letters.size());
    }
    code::MORE_DATA
}
