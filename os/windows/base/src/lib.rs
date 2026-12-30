// SPDX-License-Identifier: GPL-2.0-or-later
//! Was alle unsere Windows-Bibliotheken brauchen.
#![no_std]
use core::{arch::asm, ffi::c_void};

#[cfg(target_arch = "x86")]
mod narrow;
pub mod printer;
pub mod text;

use nt::Word;

// Der Übersetzer setzt diese vier voraus. Eigener Code statt Schleifen, sonst würde er
// aus der Schleife wieder einen Aufruf derselben Funktion machen.
#[cfg(target_arch = "x86_64")]
core::arch::global_asm!(
    ".globl memcpy, memmove, memset, __chkstk, __CxxFrameHandler3",
    // Rusts fertige Teile nennen diesen Behandler, brauchen ihn bei uns aber nie:
    // 1 = nicht zuständig, weitersuchen.
    "__CxxFrameHandler3:",
    "mov eax, 1",
    "ret",
    "memcpy:",
    "memmove:",
    "mov rax, rcx",
    "mov r10, rdi",
    "mov r11, rsi",
    "mov rdi, rcx",
    "mov rsi, rdx",
    "mov rcx, r8",
    "mov rdx, rdi",
    "sub rdx, rsi",
    "cmp rdx, r8",
    "jb 2f", // Ziel beginnt mitten in der Quelle, also von hinten kopieren
    "rep movsb",
    "mov rdi, r10",
    "mov rsi, r11",
    "ret",
    "2:",
    "lea rdi, [rdi + rcx - 1]",
    "lea rsi, [rsi + rcx - 1]",
    "std",
    "rep movsb",
    "cld",
    "mov rdi, r10",
    "mov rsi, r11",
    "ret",
    "memset:",
    "mov r9, rcx",
    "mov r10, rdi",
    "mov rdi, rcx",
    "mov eax, edx",
    "mov rcx, r8",
    "rep stosb",
    "mov rdi, r10",
    "mov rax, r9",
    "ret",
    // Große lokale Variablen: jede Seite einmal berühren, damit ein Überlauf auffällt.
    "__chkstk:",
    "push rcx",
    "push rax",
    "lea rcx, [rsp + 24]",
    "3:",
    "cmp rax, 0x1000",
    "jb 4f",
    "sub rcx, 0x1000",
    "test [rcx], rcx",
    "sub rax, 0x1000",
    "jmp 3b",
    "4:",
    "sub rcx, rax",
    "test [rcx], rcx",
    "pop rax",
    "pop rcx",
    "ret",
);
extern "C" {
    pub fn memcpy(to: *mut c_void, from: *const c_void, length: usize) -> *mut c_void;
    pub fn memmove(to: *mut c_void, from: *const c_void, length: usize) -> *mut c_void;
    pub fn memset(to: *mut c_void, value: i32, length: usize) -> *mut c_void;
}

/// # Safety
/// Beide Bereiche müssen lesbar sein.
#[no_mangle]
pub unsafe extern "C" fn memcmp(a: *const c_void, b: *const c_void, length: usize) -> i32 {
    let (a, b) = (a.cast::<u8>(), b.cast::<u8>());
    let mut i = 0;
    while i < length {
        let (x, y) = (a.add(i).read_volatile(), b.add(i).read_volatile());
        if x != y {
            return i32::from(x) - i32::from(y);
        }
        i += 1;
    }
    0
}

/// # Safety
/// `text` muss mit 0 enden.
#[no_mangle]
pub unsafe extern "C" fn strlen(text: *const i8) -> usize {
    text::length(text)
}

/// Merkmal, das der Übersetzer bei Gleitkommazahlen verlangt.
#[no_mangle]
#[used]
pub static _fltused: i32 = 0x9875;

/// Wert aus dem TEB des laufenden Threads.
pub fn thread_block(offset: u64) -> u64 {
    let value: Word;
    #[cfg(target_arch = "x86_64")]
    unsafe {
        asm!("mov {}, gs:[{}]", out(reg) value, in(reg) offset, options(readonly, nostack))
    };
    #[cfg(target_arch = "x86")]
    unsafe {
        asm!("mov {}, fs:[{}]", out(reg) value, in(reg) offset as u32, options(readonly, nostack))
    };
    value.into()
}
/// Adresse eines Feldes im TEB.
pub fn thread_field<T>(offset: u64) -> *mut T {
    (thread_block(nt::offset::TEB_SELF) + offset) as *mut T
}
pub fn process_field<T>(offset: u64) -> *mut T {
    (thread_block(nt::offset::TEB_PEB) + offset) as *mut T
}
pub fn parameters<T>(offset: u64) -> *mut T {
    unsafe { (u64::from(process_field::<Word>(nt::offset::PEB_PARAMETERS).read()) + offset) as *mut T }
}
