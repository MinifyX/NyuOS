// SPDX-License-Identifier: GPL-2.0-or-later
//! Der Teil, der nicht in Rust geht: Ein Stellvertreter hat eine Tabelle voller Methoden, deren Werte er erst zur Laufzeit kennt. Jeder Einsprung
//! hier merkt sich nur seinen Platz und springt zu einem gemeinsamen Stück, das `dispatch` die Werte zeigt. In die andere Richtung ruft `invoke`
//! eine Methode mit Werten aus einer Liste.
use core::arch::global_asm;

pub const COUNT: usize = 1024;
/// So lang ist ein Einsprung.
const STEP: usize = 16;

#[cfg(target_arch = "x86_64")]
global_asm!(
    ".globl nyu_places",
    ".p2align 4",
    "nyu_places:",
    ".set nyu_place, 0",
    ".rept {count}",
    ".p2align 4",
    ".byte 0xb8", // mov eax, Platz
    ".long nyu_place",
    "jmp nyu_common",
    ".set nyu_place, nyu_place + 1",
    ".endr",
    ".p2align 4",
    ".seh_proc nyu_common",
    "nyu_common:",
    "mov [rsp + 8], rcx",
    "mov [rsp + 16], rdx",
    "mov [rsp + 24], r8",
    "mov [rsp + 32], r9",
    "sub rsp, 72",
    ".seh_stackalloc 72",
    ".seh_endprologue",
    // Kommazahlen kommen in eigenen Registern an.
    "movsd [rsp + 40], xmm1",
    "movsd [rsp + 48], xmm2",
    "movsd [rsp + 56], xmm3",
    "mov ecx, eax",
    "lea rdx, [rsp + 80]",
    "lea r8, [rsp + 40]",
    "call {dispatch}",
    "add rsp, 72",
    "ret",
    ".seh_endproc",
    ".globl nyu_invoke",
    ".p2align 4",
    ".seh_proc nyu_invoke",
    "nyu_invoke:",
    "push rbp",
    ".seh_pushreg rbp",
    "push rsi",
    ".seh_pushreg rsi",
    "push rdi",
    ".seh_pushreg rdi",
    "mov rbp, rsp",
    ".seh_setframe rbp, 0",
    ".seh_endprologue",
    "lea rax, [r8 * 8 + 15]",
    "and rax, -16",
    "sub rsp, rax",
    "mov r10, rcx",
    "mov rsi, rdx",
    "mov rdi, rsp",
    "mov rcx, r8",
    "rep movsq",
    "mov rcx, [rsp]",
    "mov rdx, [rsp + 8]",
    "mov r8, [rsp + 16]",
    "mov r9, [rsp + 24]",
    "movq xmm1, rdx",
    "movq xmm2, r8",
    "movq xmm3, r9",
    "call r10",
    "lea rsp, [rbp]",
    "pop rdi",
    "pop rsi",
    "pop rbp",
    "ret",
    ".seh_endproc",
    count = const COUNT,
    dispatch = sym dispatch,
);
#[cfg(target_arch = "x86")]
global_asm!(
    ".globl _nyu_places",
    ".p2align 4",
    "_nyu_places:",
    ".set nyu_place, 0",
    ".rept {count}",
    ".p2align 4",
    ".byte 0xb8",
    ".long nyu_place",
    "jmp nyu_common",
    ".set nyu_place, nyu_place + 1",
    ".endr",
    ".p2align 4",
    "nyu_common:",
    "lea edx, [esp + 4]",
    "push 0", // hier steht danach, wie viel die Methode vom Stapel nimmt
    "mov ecx, esp",
    "push ecx",
    "push edx",
    "push eax",
    "call {dispatch}",
    "pop ecx",
    "pop edx",
    "add esp, ecx",
    "jmp edx",
    ".globl _nyu_invoke",
    ".p2align 4",
    "_nyu_invoke:",
    "push ebp",
    "mov ebp, esp",
    "push esi",
    "push edi",
    "mov ecx, [ebp + 16]",
    "lea eax, [ecx * 4]",
    "sub esp, eax",
    "mov esi, [ebp + 12]",
    "mov edi, esp",
    "rep movsd",
    "call dword ptr [ebp + 8]",
    "lea esp, [ebp - 8]",
    "pop edi",
    "pop esi",
    "pop ebp",
    "ret",
    count = const COUNT,
    dispatch = sym dispatch,
);
extern "C" {
    static nyu_places: u8;
    fn nyu_invoke(method: usize, words: *const usize, count: usize) -> usize;
}
pub fn place(number: usize) -> *const () {
    (&raw const nyu_places).wrapping_add(number * STEP).cast()
}
/// # Safety
/// Die Werte müssen zur Methode passen.
pub unsafe fn invoke(method: usize, words: &mut Vec<usize>) -> usize {
    // Die ersten vier Werte haben immer einen Platz, auch wenn es weniger sind.
    #[cfg(target_arch = "x86_64")]
    while words.len() < 4 {
        words.push(0);
    }
    nyu_invoke(method, words.as_ptr(), words.len())
}

use alloc::vec::Vec;
#[cfg(target_arch = "x86_64")]
unsafe extern "system" fn dispatch(place: u32, words: *mut usize, floats: *const usize) -> usize {
    super::object::called(place as usize, words, &mut |at| if (1..4).contains(&at) { floats.add(at - 1).read() } else { words.add(at).read() }).0
}
#[cfg(target_arch = "x86")]
unsafe extern "system" fn dispatch(place: u32, words: *mut usize, taken: *mut usize) -> usize {
    let (result, count) = super::object::called(place as usize, words, &mut |at| words.add(at).read());
    taken.write(count * 4);
    result
}
