// SPDX-License-Identifier: GPL-2.0-or-later
//! `conpty`: pseudo consoles as a library that programs bring along. Here the system does it, as with the C runtimes.
use client::ntdll::NyuControlConsole;
use nt::{console::{PSEUDO_CLEAR, PSEUDO_RELEASE}, Status, Word};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreatePseudoConsole(size: u32, input: u64, output: u64, flags: u32, console: *mut Word) -> u32;
    fn ResizePseudoConsole(console: u64, size: u32) -> u32;
    fn ClosePseudoConsole(console: u64);
}
const E_NOTIMPL: u32 = 0x8000_4001;
const E_HANDLE: u32 = 0x8007_0006;

unsafe fn order(console: u64, what: u32, how: u32) -> u32 {
    match NyuControlConsole(console, what, how, &mut [0; 6]) {
        Status::SUCCESS => 0,
        _ => E_HANDLE,
    }
}
#[bridge::export]
pub unsafe extern "system" fn ConptyCreatePseudoConsole(size: u32, input: u64, output: u64, flags: u32, console: *mut Word) -> u32 {
    CreatePseudoConsole(size, input, output, flags, console)
}
#[bridge::export]
pub unsafe extern "system" fn ConptyResizePseudoConsole(console: u64, size: u32) -> u32 {
    ResizePseudoConsole(console, size)
}
#[bridge::export]
pub unsafe extern "system" fn ConptyClosePseudoConsole(console: u64) {
    ClosePseudoConsole(console)
}
/// The caller only keeps it to change it. It ends with the last program inside.
#[bridge::export]
pub unsafe extern "system" fn ConptyReleasePseudoConsole(console: u64) -> u32 {
    order(console, PSEUDO_RELEASE, 0)
}
/// The caller has emptied what it shows. `keep`: except for the line with the cursor, and that is the first now.
#[bridge::export]
pub unsafe extern "system" fn ConptyClearPseudoConsole(console: u64, keep: i32) -> u32 {
    order(console, PSEUDO_CLEAR, (keep != 0).into())
}
/// For another user, a window of its own and a console that is already there: not possible yet.
#[bridge::export]
pub extern "system" fn ConptyCreatePseudoConsoleAsUser(_: nt::Values<6>) -> u32 {
    E_NOTIMPL
}
#[bridge::export]
pub extern "system" fn ConptyShowHidePseudoConsole(_: nt::Values<2>) -> u32 {
    E_NOTIMPL
}
#[bridge::export]
pub extern "system" fn ConptyReparentPseudoConsole(_: nt::Values<2>) -> u32 {
    E_NOTIMPL
}
#[bridge::export]
pub extern "system" fn ConptyPackPseudoConsole(_: nt::Values<4>) -> u32 {
    E_NOTIMPL
}
