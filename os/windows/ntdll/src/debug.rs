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
/// Meldungen für einen Debugger. Ohne ihn liest sie auch bei Windows niemand, und der Aufruf gelingt. Den Rest der Werte räumt der Aufrufer weg.
#[bridge::export]
pub extern "C" fn DbgPrint(_format: *const u8) -> Status {
    Status::SUCCESS
}
#[bridge::export]
pub extern "C" fn DbgPrintEx(_component: u32, _level: u32, _format: *const u8) -> Status {
    Status::SUCCESS
}
/// Fragt im Debugger nach. Ohne ihn hält das Programm an wie bei Windows. Fängt es das ab, gibt es keine Antwort.
#[bridge::export]
pub unsafe extern "system" fn DbgPrompt(_question: *const u8, _answer: *mut u8, _room: u32) -> u32 {
    core::arch::asm!("int3");
    0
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
