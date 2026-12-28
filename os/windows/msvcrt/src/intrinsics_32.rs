// SPDX-License-Identifier: GPL-2.0-or-later
//! Rechenhilfen, die der Compiler von Microsoft in 32-Bit-Programmen ohne gewöhnliche Aufrufregeln benutzt: Die Werte liegen im alten
//! Rechenwerk (`_CIpow`) oder in den SSE-Registern (`_libm_sse2_pow_precise`), das Ergebnis kommt auf demselben Weg zurück.
use crate::*;
use core::arch::global_asm;

/// Je Funktion mit einem oder zwei Werten: der Name fürs Rechenwerk, die beiden für SSE und der mit kurzen Kommazahlen
macro_rules! intrinsics {
    ($($count:literal $function:ident $name:literal;)*) => { $(global_asm!(
        concat!(".globl __CI", $name, ", ___libm_sse2_", $name, ", ___libm_sse2_", $name, "f, __libm_sse2_", $name, "_precise"),
        concat!("__CI", $name, ":"),
        "sub esp, 16",
        concat!(".if ", $count, " == 2"),
        "fstp qword ptr [esp + 8]", // der zweite Wert liegt zuoberst
        ".endif",
        "fstp qword ptr [esp]",
        "call {function}",
        "add esp, 16",
        "ret",
        concat!("___libm_sse2_", $name, ":"),
        concat!("__libm_sse2_", $name, "_precise:"),
        "sub esp, 16",
        "movsd [esp], xmm0",
        "movsd [esp + 8], xmm1",
        "call {function}",
        "fstp qword ptr [esp]",
        "movsd xmm0, [esp]",
        "add esp, 16",
        "ret",
        concat!("___libm_sse2_", $name, "f:"),
        "sub esp, 16",
        "cvtss2sd xmm0, xmm0",
        "cvtss2sd xmm1, xmm1",
        "movsd [esp], xmm0",
        "movsd [esp + 8], xmm1",
        "call {function}",
        "fstp dword ptr [esp]",
        "movss xmm0, [esp]",
        "add esp, 16",
        "ret",
        function = sym math::$function,
    );)* };
}
intrinsics! {
    1 acos "acos"; 1 asin "asin"; 1 atan "atan"; 2 atan2 "atan2"; 1 cos "cos"; 1 cosh "cosh"; 1 exp "exp"; 2 fmod "fmod";
    1 log "log"; 1 log10 "log10"; 2 pow "pow"; 1 sin "sin"; 1 sinh "sinh"; 1 sqrt "sqrt"; 1 tan "tan"; 1 tanh "tanh";
}
// EXPORT: _CIacos _CIasin _CIatan _CIatan2 _CIcos _CIcosh _CIexp _CIfmod _CIlog _CIlog10 _CIpow _CIsin _CIsinh _CIsqrt _CItan _CItanh
// EXPORT: __libm_sse2_acos __libm_sse2_asin __libm_sse2_atan __libm_sse2_atan2 __libm_sse2_cos __libm_sse2_exp __libm_sse2_log
// EXPORT: __libm_sse2_log10 __libm_sse2_pow __libm_sse2_sin __libm_sse2_tan __libm_sse2_acosf __libm_sse2_asinf __libm_sse2_atanf
// EXPORT: __libm_sse2_cosf __libm_sse2_expf __libm_sse2_logf __libm_sse2_log10f __libm_sse2_powf __libm_sse2_sinf __libm_sse2_tanf
// EXPORT: _libm_sse2_acos_precise _libm_sse2_asin_precise _libm_sse2_atan_precise _libm_sse2_cos_precise _libm_sse2_exp_precise
// EXPORT: _libm_sse2_log10_precise _libm_sse2_log_precise _libm_sse2_pow_precise _libm_sse2_sin_precise _libm_sse2_sqrt_precise
// EXPORT: _libm_sse2_tan_precise

global_asm!(
    // Kommazahl aus dem Rechenwerk als ganze Zahl in edx:eax, die Stellen dahinter fallen weg.
    ".globl __ftol, __EH_prolog, __chkesp",
    "__ftol:",
    "sub esp, 12",
    "fnstcw [esp + 8]",
    "mov ax, [esp + 8]",
    "or ax, 0xc00",
    "mov [esp + 10], ax",
    "fldcw [esp + 10]",
    "fistp qword ptr [esp]",
    "fldcw [esp + 8]",
    "mov eax, [esp]",
    "mov edx, [esp + 4]",
    "add esp, 12",
    "ret",
    // Anfang einer Funktion mit C++-Objekten in kleinen Programmen: trägt sie mit dem Behandler aus eax ein und legt ihren Rahmen an.
    "__EH_prolog:",
    "push -1",
    "push eax",
    "push dword ptr fs:[0]",
    "mov fs:[0], esp",
    "mov eax, [esp + 12]",
    "mov [esp + 12], ebp",
    "lea ebp, [esp + 12]",
    "push eax",
    "ret",
    // Prüft in Debug-Fassungen, ob ein Aufruf den Stapel verschoben hat.
    "__chkesp:",
    "jne 2f",
    "ret",
    "2:",
    "call {abort}",
    abort = sym start::abort,
);
// EXPORT: _ftol _ftol2=_ftol _ftol2_sse=_ftol _EH_prolog _chkesp

/// SSE2 hat jede CPU, auf der NyuOS läuft.
#[no_mangle]
extern "C" fn _set_SSE2_enable(_wanted: i32) -> i32 {
    1
}
/// Einstellungen und Fehler getrennt nach altem Rechenwerk und SSE
#[no_mangle]
unsafe extern "C" fn __control87_2(new: u32, mask: u32, old_unit: *mut u32, simd: *mut u32) -> i32 {
    let value = float::_controlfp(new, mask);
    [old_unit, simd].into_iter().filter(|to| !to.is_null()).for_each(|to| to.write(value));
    1
}
#[no_mangle]
unsafe extern "C" fn _statusfp2(old_unit: *mut u32, simd: *mut u32) {
    let value = float::_statusfp();
    [old_unit, simd].into_iter().filter(|to| !to.is_null()).for_each(|to| to.write(value));
}
/// Hierüber sehen Debugger, wohin eine Ausnahme springt.
#[no_mangle]
extern "C" fn _NLG_Return2() {}
