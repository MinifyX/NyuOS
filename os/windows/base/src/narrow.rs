// SPDX-License-Identifier: GPL-2.0-or-later
//! Dasselbe für 32-Bit-Programme: Kopieren, große lokale Variablen, Rechnen mit 64 Bit und der Weg in den Kernel.
use core::arch::global_asm;

// Bei `cdecl` stehen alle Parameter auf dem Stapel, und C-Namen bekommen einen Unterstrich davor.
global_asm!(
    ".globl _memcpy, _memmove, _memset, __chkstk, ___CxxFrameHandler3",
    // Rusts fertige Teile nennen diesen Behandler, brauchen ihn bei uns aber nie: 1 = nicht zuständig, weitersuchen.
    "___CxxFrameHandler3:",
    "mov eax, 1",
    "ret",
    "_memcpy:",
    "_memmove:",
    "push edi",
    "push esi",
    "mov edi, [esp + 12]",
    "mov esi, [esp + 16]",
    "mov ecx, [esp + 20]",
    "mov eax, edi",
    "sub eax, esi",
    "cmp eax, ecx",
    "jb 2f", // Ziel beginnt mitten in der Quelle, also von hinten kopieren
    "rep movsb",
    "jmp 3f",
    "2:",
    "lea edi, [edi + ecx - 1]",
    "lea esi, [esi + ecx - 1]",
    "std",
    "rep movsb",
    "cld",
    "3:",
    "mov eax, [esp + 12]",
    "pop esi",
    "pop edi",
    "ret",
    "_memset:",
    "push edi",
    "mov edi, [esp + 8]",
    "mov eax, [esp + 12]",
    "mov ecx, [esp + 16]",
    "rep stosb",
    "mov eax, [esp + 8]",
    "pop edi",
    "ret",
    // Große lokale Variablen: jede Seite einmal berühren, damit ein Überlauf auffällt. Anders als mit 64 Bit senkt diese Funktion
    // den Stapel auch gleich um eax.
    "__chkstk:",
    "push ecx",
    "lea ecx, [esp + 8]",
    "4:",
    "cmp eax, 0x1000",
    "jb 5f",
    "sub ecx, 0x1000",
    "test [ecx], ecx",
    "sub eax, 0x1000",
    "jmp 4b",
    "5:",
    "sub ecx, eax",
    "test [ecx], ecx",
    "mov eax, esp",
    "mov esp, ecx",
    "mov ecx, [eax]",
    "push dword ptr [eax + 4]",
    "ret",
    // The same, but the stack pointer ends up on a multiple of 8 or 16: eax grows by what is missing. Too much stays too much.
    ".globl __alloca_probe_8, __alloca_probe_16",
    "__alloca_probe_8:",
    "push ecx",
    "lea ecx, [esp + 8]",
    "sub ecx, eax",
    "and ecx, 7",
    "jmp 6f",
    "__alloca_probe_16:",
    "push ecx",
    "lea ecx, [esp + 8]",
    "sub ecx, eax",
    "and ecx, 15",
    "6:",
    "add eax, ecx",
    "pop ecx",
    "jnc __chkstk",
    "mov eax, -1",
    "jmp __chkstk",
);

// Alles, was eine 32-Bit-CPU nicht mit einem Befehl rechnet. Die Parameter räumt die aufgerufene Funktion weg.
global_asm!(
    ".globl __allmul, __aulldiv, __aullrem, __alldiv, __allrem, __aulldvrm, __alldvrm, __allshl, __allshr, __aullshr",
    "__allmul:",
    "mov eax, [esp + 8]",
    "imul eax, [esp + 12]",
    "mov ecx, [esp + 4]",
    "imul ecx, [esp + 16]",
    "add ecx, eax",
    "mov eax, [esp + 4]",
    "mul dword ptr [esp + 12]",
    "add edx, ecx",
    "ret 16",
    "__allshl:",
    "cmp cl, 64",
    "jae 9f",
    "cmp cl, 32",
    "jae 2f",
    "shld edx, eax, cl",
    "shl eax, cl",
    "ret",
    "2:",
    "mov edx, eax",
    "xor eax, eax",
    "shl edx, cl",
    "ret",
    "__aullshr:",
    "cmp cl, 64",
    "jae 9f",
    "cmp cl, 32",
    "jae 3f",
    "shrd eax, edx, cl",
    "shr edx, cl",
    "ret",
    "3:",
    "mov eax, edx",
    "xor edx, edx",
    "shr eax, cl",
    "ret",
    "9:",
    "xor eax, eax",
    "xor edx, edx",
    "ret",
    "__allshr:",
    "cmp cl, 64",
    "jae 5f",
    "cmp cl, 32",
    "jae 4f",
    "shrd eax, edx, cl",
    "sar edx, cl",
    "ret",
    "4:",
    "mov eax, edx",
    "sar edx, 31",
    "sar eax, cl",
    "ret",
    "5:",
    "sar edx, 31",
    "mov eax, edx",
    "ret",
    // Alle Teilungen gehen über eine Funktion in Rust: Zahl, Teiler, Ergebnis und Rest liegen im Speicher.
    ".macro NYU_DIVIDE name signed",
    "\\name:",
    "push ebp",
    "mov ebp, esp",
    "sub esp, 16",
    "lea eax, [ebp - 16]",
    "push eax",
    "push \\signed",
    "push dword ptr [ebp + 20]",
    "push dword ptr [ebp + 16]",
    "push dword ptr [ebp + 12]",
    "push dword ptr [ebp + 8]",
    "call {divide}",
    "add esp, 24",
    ".endm",
    "NYU_DIVIDE __aulldiv 0",
    "mov eax, [ebp - 16]",
    "mov edx, [ebp - 12]",
    "leave",
    "ret 16",
    "NYU_DIVIDE __aullrem 0",
    "mov eax, [ebp - 8]",
    "mov edx, [ebp - 4]",
    "leave",
    "ret 16",
    "NYU_DIVIDE __alldiv 1",
    "mov eax, [ebp - 16]",
    "mov edx, [ebp - 12]",
    "leave",
    "ret 16",
    "NYU_DIVIDE __allrem 1",
    "mov eax, [ebp - 8]",
    "mov edx, [ebp - 4]",
    "leave",
    "ret 16",
    // Beides auf einmal: Ergebnis in edx:eax, Rest in ebx:ecx
    "NYU_DIVIDE __aulldvrm 0",
    "mov eax, [ebp - 16]",
    "mov edx, [ebp - 12]",
    "mov ecx, [ebp - 8]",
    "mov ebx, [ebp - 4]",
    "leave",
    "ret 16",
    "NYU_DIVIDE __alldvrm 1",
    "mov eax, [ebp - 16]",
    "mov edx, [ebp - 12]",
    "mov ecx, [ebp - 8]",
    "mov ebx, [ebp - 4]",
    "leave",
    "ret 16",
    divide = sym divide,
);

/// Teilt wie auf dem Papier: höchstens zwei Schritte mit dem Befehl der CPU, bei großen Teilern erst geschätzt und dann berichtigt.
fn divide_plain(number: u64, by: u64) -> [u64; 2] {
    /// 64 durch 32 Bit. `high` muss kleiner als `by` sein.
    fn step(high: u32, low: u32, by: u32) -> [u32; 2] {
        let (result, rest);
        unsafe { core::arch::asm!("div {:e}", in(reg) by, inout("eax") low => result, inout("edx") high => rest, options(nomem, nostack)) };
        [result, rest]
    }
    let (high, low) = ((number >> 32) as u32, number as u32);
    let (by_high, by_low) = ((by >> 32) as u32, by as u32);
    if by_high == 0 {
        // Durch null: Die CPU meldet es selbst.
        let [upper, rest] = step(0, high, by_low);
        let [lower, rest] = step(rest, low, by_low);
        return [u64::from(upper) << 32 | u64::from(lower), rest.into()];
    }
    // Der Teiler hat mehr als 32 Bit, das Ergebnis also höchstens 32. Nach vorn geschoben ist die Schätzung höchstens um eins zu groß.
    let shift = by_high.leading_zeros();
    let top = if shift == 0 { by_high } else { by_high << shift | by_low >> (32 - shift) };
    let half = number >> 1;
    let [guess, _] = step((half >> 32) as u32, half as u32, top);
    let mut result = guess >> (31 - shift);
    result = result.saturating_sub(1);
    let product = u64::from(result).wrapping_mul(by_low.into()).wrapping_add(u64::from(result.wrapping_mul(by_high)) << 32);
    let mut rest = number.wrapping_sub(product);
    while rest >= by {
        rest -= by;
        result += 1;
    }
    [result.into(), rest]
}
unsafe extern "C" fn divide(number: u64, by: u64, signed: u32, answer: *mut [u64; 2]) {
    let (minus, by_minus) = (signed != 0 && number >> 63 != 0, signed != 0 && by >> 63 != 0);
    let turn = |value: u64, wanted: bool| if wanted { value.wrapping_neg() } else { value };
    let [result, rest] = divide_plain(turn(number, minus), turn(by, by_minus));
    answer.write([turn(result, minus != by_minus), turn(rest, minus)]);
}

// Der Weg in den Kernel: `nyu_gate(Nummer, Parameter)`. Einen eigenen für 32 Bit hat er nicht, deshalb wechselt das Programm kurz in
// den 64-Bit-Modus. Von den Registern oben überlebt dort nichts, was hier jemand bräuchte.
global_asm!(
    ".globl _nyu_gate",
    "_nyu_gate:",
    "push ebp",
    "mov ebp, esp",
    "push ebx",
    "push esi",
    "push edi",
    "mov eax, [ebp + 8]",
    "mov esi, [ebp + 12]",
    "and esp, -16",
    "sub esp, 0x90",
    "mov ebx, offset nyu_gate_32",
    "push 0x33",
    "mov edx, offset nyu_gate_64",
    "push edx",
    "retf",
    ".code64",
    "nyu_gate_64:",
    "mov esp, esp",
    "mov esi, esi",
    // Ab dem fünften Parameter liegen sie über 32 Bytes, die dem Aufgerufenen gehören, und dem Rücksprung.
    "xor ecx, ecx",
    "3:",
    "mov rdx, [rsi + 8 * rcx + 32]",
    "mov [rsp + 8 * rcx + 0x28], rdx",
    "inc ecx",
    "cmp ecx, 12",
    "jb 3b",
    "mov r10, [rsi]",
    "mov rdx, [rsi + 8]",
    "mov r8, [rsi + 16]",
    "mov r9, [rsi + 24]",
    "syscall",
    "sub rsp, 8",
    "mov [rsp], ebx",
    "mov dword ptr [rsp + 4], 0x23",
    "retf",
    ".code32",
    "nyu_gate_32:",
    "lea esp, [ebp - 12]",
    "pop edi",
    "pop esi",
    "pop ebx",
    "pop ebp",
    "ret",
);
