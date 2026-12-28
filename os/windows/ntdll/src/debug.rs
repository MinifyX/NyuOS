// SPDX-License-Identifier: GPL-2.0-or-later
//! Was Debugger betrifft. Ein Programm kann ein anderes bei uns nicht überwachen, das lehnt deshalb alles ehrlich ab.
use crate::*;

/// Platz im TEB für das Objekt, an dem ein Debugger auf Ereignisse wartet
const DEBUG_OBJECT: u64 = if size_of::<Word>() == 8 { 0x16a8 } else { 0xf24 };

/// Hält das Programm an, damit ein Debugger übernehmen kann.
#[bridge::export]
pub unsafe extern "system" fn DbgBreakPoint() {
    core::arch::asm!("int3");
}
#[bridge::export]
pub unsafe extern "system" fn DbgUserBreakPoint() {
    core::arch::asm!("int3");
}
#[bridge::export]
pub extern "system" fn NtCreateDebugObject(_: nt::Values<4>) -> Status {
    Status::NOT_SUPPORTED
}
#[bridge::export]
pub extern "system" fn NtSetInformationDebugObject(_: nt::Values<5>) -> Status {
    Status::INVALID_HANDLE
}
#[bridge::export]
pub unsafe extern "system" fn DbgUiConnectToDbg() -> Status {
    if DbgUiGetThreadDebugObject() != 0 { Status::SUCCESS } else { Status::NOT_SUPPORTED }
}
#[bridge::export]
pub unsafe extern "system" fn DbgUiGetThreadDebugObject() -> u64 {
    base::thread_field::<Word>(DEBUG_OBJECT).read().into()
}
#[bridge::export]
pub unsafe extern "system" fn DbgUiSetThreadDebugObject(object: u64) {
    base::thread_field::<Word>(DEBUG_OBJECT).write(object as Word);
}
