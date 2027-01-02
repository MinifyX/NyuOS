// SPDX-License-Identifier: GPL-2.0-or-later
//! Registry, Kennungen (SID), Token und Rechte. Verhalten nach der öffentlichen Doku von Microsoft.
#![no_std]
#![allow(non_snake_case, clippy::missing_safety_doc, clippy::too_many_arguments)]
extern crate alloc;

mod account;
mod cipher;
mod crypt;
mod events;
mod guard;
mod lists;
mod more;
mod narrow;
mod notice;
mod places;
mod policy;
mod refused;
mod registry;
mod security;
mod service;
mod shield;
mod token;
#[allow(dead_code)]
#[path = "../../dienste/src/wire.rs"]
mod wire;

use alloc::vec::Vec;
use base::text::{from_utf16, from_utf8, slice, utf16, utf8};
use client::{ntdll::*, set_last_error};
use nt::Status;

const ERROR_NOT_SUPPORTED: u32 = 50;
fn fail(error: u32) -> i32 {
    set_last_error(error);
    0
}
fn done(status: Status) -> i32 {
    if status.0 < 0x8000_0000 { 1 } else { fail(unsafe { RtlNtStatusToDosError(status) }) }
}
unsafe fn wide(text: *const u8) -> Vec<u16> {
    utf16(from_utf8(slice(text))).collect()
}
fn narrow(text: &[u16]) -> Vec<u8> {
    utf8(from_utf16(text)).collect()
}
fn encode(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

/// `RtlGenRandom`: sichere Zufallszahlen vom Kernel
#[bridge::export]
pub unsafe extern "system" fn SystemFunction036(buffer: *mut u8, length: u32) -> u8 {
    for at in (0..length).step_by(256) {
        let status = NtQuerySystemInformation(nt::SYSTEM_RANDOM, buffer.add(at as usize), (length - at).min(256),
            core::ptr::null_mut());
        if status != Status::SUCCESS {
            return 0;
        }
    }
    1
}
