// SPDX-License-Identifier: GPL-2.0-or-later
//! Welche Verfahren es gibt. Bei uns ist es nur eines, unter seinen drei Namen
use crate::{errors::*, keep, keep_text};
use alloc::{string::String, vec::Vec};
use client::letters::Letters::{self, *};
use nt::Word;

pub const NAMES: [&str; 3] = ["Schannel", "Microsoft Unified Security Protocol Provider", "Default TLS SSP"];
const COMMENT: &str = "Schannel Security Package";
const ABILITIES: u32 = 0x0041_07b3;
const LONGEST: u32 = 24576;

/// SecPkgInfo
#[repr(C)]
pub struct Info {
    abilities: u32,
    version: u16,
    rpc: u16,
    longest: u32,
    name: Word,
    comment: Word,
}
/// Alles in einem Stück, weil das Programm es auch in einem freigibt
pub unsafe fn describe(letters: Letters, names: &[&str]) -> *mut Info {
    let texts: Vec<Vec<u8>> = names.iter().flat_map(|name| [letters.bytes(name), letters.bytes(COMMENT)]).collect();
    let head = names.len() * size_of::<Info>();
    let place = keep(head + texts.iter().map(Vec::len).sum::<usize>());
    if place.is_null() {
        return place.cast();
    }
    let mut at = head;
    let mut put = |text: &[u8]| {
        let start = place.add(at);
        core::ptr::copy_nonoverlapping(text.as_ptr(), start, text.len());
        at += text.len();
        start as Word
    };
    for (i, pair) in texts.chunks(2).enumerate() {
        let info = Info { abilities: ABILITIES, version: 1, rpc: 14, longest: LONGEST, name: put(&pair[0]), comment: put(&pair[1]) };
        place.cast::<Info>().add(i).write(info);
    }
    place.cast()
}
pub fn find(name: &str) -> Option<usize> {
    NAMES.iter().position(|own| own.eq_ignore_ascii_case(name))
}

unsafe fn enumerate(letters: Letters, count: *mut u32, list: *mut u64) -> u32 {
    let found = describe(letters, &NAMES);
    if found.is_null() {
        return NO_MEMORY;
    }
    count.write(NAMES.len() as u32);
    list.write(found as u64);
    OK
}
#[bridge::export]
pub unsafe extern "system" fn EnumerateSecurityPackagesW(count: *mut u32, list: *mut u64) -> u32 {
    enumerate(W, count, list)
}
#[bridge::export]
pub unsafe extern "system" fn EnumerateSecurityPackagesA(count: *mut u32, list: *mut u64) -> u32 {
    enumerate(A, count, list)
}
unsafe fn query(letters: Letters, name: *const u8, info: *mut u64) -> u32 {
    let Some(at) = letters.read(name, None).and_then(|name| find(&name)) else { return NO_PACKAGE };
    let found = describe(letters, &NAMES[at..=at]);
    if found.is_null() {
        return NO_MEMORY;
    }
    info.write(found as u64);
    OK
}
#[bridge::export]
pub unsafe extern "system" fn QuerySecurityPackageInfoW(name: *const u16, info: *mut u64) -> u32 {
    query(W, name.cast(), info)
}
#[bridge::export]
pub unsafe extern "system" fn QuerySecurityPackageInfoA(name: *const u8, info: *mut u64) -> u32 {
    query(A, name, info)
}

#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn GetUserNameW(buffer: *mut u16, size: *mut u32) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetComputerNameW(buffer: *mut u16, size: *mut u32) -> i32;
}
/// Name des Angemeldeten. Ohne Domäne gibt es nur die Form `PC\Name`.
unsafe fn user(letters: Letters, format: u32, buffer: *mut u8, size: *mut u32) -> u8 {
    const LIKE_NT4: u32 = 2;
    const NONE_MAPPED: u32 = 1332;
    const MORE_DATA: u32 = 234;
    if format != LIKE_NT4 {
        client::set_last_error(NONE_MAPPED);
        return 0;
    }
    let mut name = [[0u16; 257]; 2];
    let (mut one, mut two) = (257, 257);
    if GetComputerNameW(name[0].as_mut_ptr(), &mut one) == 0 || GetUserNameW(name[1].as_mut_ptr(), &mut two) == 0 {
        return 0;
    }
    let text: String = name.iter().map(|part| W.read(part.as_ptr().cast(), None).unwrap_or_default()).collect::<Vec<_>>().join("\\");
    let (bytes, fits) = letters.write(&text, buffer, size.read() as usize * letters.size());
    size.write(bytes / letters.size() as u32 - u32::from(fits));
    if !fits {
        client::set_last_error(MORE_DATA);
    }
    fits.into()
}
#[bridge::export]
pub unsafe extern "system" fn GetUserNameExW(format: u32, buffer: *mut u16, size: *mut u32) -> u8 {
    user(W, format, buffer.cast(), size)
}
#[bridge::export]
pub unsafe extern "system" fn GetUserNameExA(format: u32, buffer: *mut u8, size: *mut u32) -> u8 {
    user(A, format, buffer, size)
}

/// SecPkgContext_KeyInfo mit Texten, die das Programm einzeln freigibt
pub unsafe fn key_info(letters: Letters, target: *mut u8, signature: (&str, u32), cipher: (&str, u32), bits: u32) {
    #[repr(C)]
    struct Key {
        signature: Word,
        cipher: Word,
        bits: u32,
        signature_code: u32,
        cipher_code: u32,
    }
    target.cast::<Key>().write(Key { signature: keep_text(letters, signature.0) as Word, cipher: keep_text(letters, cipher.0) as Word, bits,
        signature_code: signature.1, cipher_code: cipher.1 });
}
