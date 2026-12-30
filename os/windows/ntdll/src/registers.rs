// SPDX-License-Identifier: GPL-2.0-or-later
//! Register eines angehaltenen Threads lesen und ändern. Der Kernel kennt nur alle auf einmal, die Auswahl nach
//! den Merkmalen im Zustand passiert hier.
use crate::*;
use core::{ops::Range, ptr::null_mut};
use nt::THREAD_REGISTERS;

#[cfg(target_pointer_width = "64")]
mod layout {
    use super::*;
    pub use nt::context::{FLAGS, SIZE};
    /// Merkmal und was dazu gehört
    pub const PARTS: &[(u32, Range<usize>)] = &[
        (1, 0x38..0x3a), (1, 0x42..0x48), (1, 0x98..0xa0), (1, 0xf8..0x100), // cs, ss und Flags, rsp, rip
        (2, 0x78..0x98), (2, 0xa0..0xf8),                                    // die übrigen Register
        (4, 0x3a..0x42),
        (8, 0x34..0x38), (8, 0x100..0x300),
    ];
    pub type Context = crate::unwind::Context;
}
#[cfg(target_pointer_width = "32")]
mod layout {
    use super::*;
    pub use nt::context_32::SIZE;
    pub const FLAGS: usize = 0;
    pub const PARTS: &[(u32, Range<usize>)] = &[
        (1, 0xb4..0xcc), (2, 0x9c..0xb4), (4, 0x8c..0x9c), (8, 0x1c..0x8c), (0x20, 0xcc..0x2cc),
    ];
    pub type Context = crate::unwind::Context;
}
use layout::*;

#[repr(align(16))]
struct Whole([u8; SIZE]);
unsafe fn all(thread: u64) -> Result<Whole, Status> {
    let mut whole = Whole([0; SIZE]);
    match NtQueryInformationThread(thread, THREAD_REGISTERS, whole.0.as_mut_ptr().cast(), SIZE as u32, null_mut()) {
        Status::SUCCESS => Ok(whole),
        status => Err(status),
    }
}
unsafe fn chosen(context: *const u8) -> impl Iterator<Item = Range<usize>> {
    let flags = context.add(FLAGS).cast::<u32>().read_unaligned();
    PARTS.iter().filter(move |(flag, _)| flags & flag != 0).map(|(_, range)| range.clone())
}
#[bridge::export]
pub unsafe extern "system" fn NtGetContextThread(thread: u64, context: *mut u8) -> Status {
    if context.is_null() {
        return Status::ACCESS_VIOLATION;
    }
    let whole = match all(thread) {
        Ok(whole) => whole,
        Err(status) => return status,
    };
    for range in chosen(context) {
        context.add(range.start).copy_from_nonoverlapping(whole.0.as_ptr().add(range.start), range.len());
    }
    Status::SUCCESS
}
#[bridge::export]
pub unsafe extern "system" fn NtSetContextThread(thread: u64, context: *const u8) -> Status {
    if context.is_null() {
        return Status::ACCESS_VIOLATION;
    }
    let mut whole = match all(thread) {
        Ok(whole) => whole,
        Err(status) => return status,
    };
    for range in chosen(context) {
        whole.0.as_mut_ptr().add(range.start).copy_from_nonoverlapping(context.add(range.start), range.len());
    }
    NtSetInformationThread(thread, THREAD_REGISTERS, whole.0.as_ptr().cast(), SIZE as u32)
}
/// Macht mit diesen Registern weiter und kehrt nur zurück, wenn das nicht geht.
#[bridge::export]
pub unsafe extern "system" fn NtContinue(context: *const Context, _alert: u8) -> Status {
    if context.is_null() {
        return Status::ACCESS_VIOLATION;
    }
    crate::unwind::restore(context)
}
