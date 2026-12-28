// SPDX-License-Identifier: GPL-2.0-or-later
//! `RtlEncryptMemory` und `RtlDecryptMemory`: Geheimnisse, die nicht offen im Speicher liegen sollen, etwa Kennwörter. Der Schlüssel
//! liegt beim Kernel, im Programm steht er nur, solange gerechnet wird. Nach einem Neustart gibt es ihn nicht mehr.
use client::ntdll::*;
use krypto::{aes::Aes, wipe};
use nt::{account::{GUARD_EVERYONE, GUARD_LOGON, GUARD_PROCESS}, Status};

/// Blöcke aus acht Bytes, für Längen, die nicht durch 16 gehen: acht Runden, in denen eine Hälfte die andere verändert.
fn half_block(aes: &Aes, block: &mut [u8; 8], back: bool) {
    for step in 0..8u8 {
        let round = if back { 7 - step } else { step };
        // Bei geraden Runden verändert die hintere Hälfte die vordere, sonst umgekehrt.
        let (front, rear) = block.split_at_mut(4);
        let (from, to) = if round % 2 == 0 { (rear, front) } else { (front, rear) };
        let mut input = [0xff; 16];
        input[0] = round;
        input[1..5].copy_from_slice(from);
        let mixed = aes.encrypt_one(input);
        to.iter_mut().zip(mixed).for_each(|(byte, mixed)| *byte ^= mixed);
    }
}
fn small(aes: &Aes, data: &mut [u8], back: bool) {
    let mut chain = [0; 8];
    for block in data.as_chunks_mut::<8>().0 {
        if back {
            let sealed = *block;
            half_block(aes, block, true);
            block.iter_mut().zip(chain).for_each(|(byte, chain)| *byte ^= chain);
            chain = sealed;
        } else {
            block.iter_mut().zip(chain).for_each(|(byte, chain)| *byte ^= chain);
            half_block(aes, block, false);
            chain = *block;
        }
    }
}
unsafe fn turn(data: *mut u8, size: u32, flags: u32, back: bool) -> Status {
    if data.is_null() || size == 0 || size % 8 != 0 {
        return Status::INVALID_PARAMETER;
    }
    let which = match flags {
        0 => GUARD_PROCESS,
        1 => GUARD_EVERYONE,
        2 => GUARD_LOGON,
        // RTL_ENCRYPT_OPTION_FOR_SYSTEM: öffnen könnte es nur das System, und das nimmt hier nichts entgegen. Windows verschließt es trotzdem.
        4 => return Status::ACCESS_DENIED,
        _ => return Status::INVALID_PARAMETER,
    };
    let mut key = [0; 32];
    let status = NyuQueryGuard(which, key.as_mut_ptr());
    if status != Status::SUCCESS {
        return status;
    }
    let (aes, data) = (Aes::new(&key), core::slice::from_raw_parts_mut(data, size as usize));
    wipe(&mut key);
    match (size % 16, back) {
        (0, false) => aes.cbc_encrypt(&mut [0; 16], data),
        (0, true) => aes.cbc_decrypt(&mut [0; 16], data),
        _ => small(&aes, data, back),
    }
    Status::SUCCESS
}
#[bridge::export]
pub unsafe extern "system" fn SystemFunction040(data: *mut u8, size: u32, flags: u32) -> Status {
    turn(data, size, flags, false)
}
#[bridge::export]
pub unsafe extern "system" fn SystemFunction041(data: *mut u8, size: u32, flags: u32) -> Status {
    turn(data, size, flags, true)
}
