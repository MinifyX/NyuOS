// SPDX-License-Identifier: GPL-2.0-or-later
//! Ausnahmen: fangen, aufräumen, fortsetzen, Stapel zurückverfolgen.
use crate::{api::*, say};
use alloc::{vec, vec::Vec};
use core::{arch::{asm, global_asm}, sync::atomic::{AtomicU32, AtomicU64, Ordering::*}};
use nt::context;

global_asm!(
    // __try { work(argument) } __except (Filter) { return Code }
    ".globl try_call, finally_call, odd_frame, big_frame",
    ".seh_proc try_call",
    "try_call:",
    "push rbx",
    ".seh_pushreg rbx",
    "sub rsp, 48",
    ".seh_stackalloc 48",
    ".seh_endprologue",
    "mov [rsp + 40], r8",
    "mov rax, rcx",
    "mov rcx, rdx",
    "10:",
    "call rax",
    "nop",
    "11:",
    "xor eax, eax",
    "12:",
    "add rsp, 48",
    "pop rbx",
    "ret",
    ".seh_handler {handler}, @unwind, @except",
    ".seh_handlerdata",
    ".long 1",
    ".long 10b@IMGREL, 11b@IMGREL, try_filter@IMGREL, 12b@IMGREL",
    ".text",
    ".seh_endproc",
    // Der Filter bekommt den Stapelzeiger der Funktion und findet dort seinen Wert.
    "try_filter:",
    "mov rdx, [rdx + 40]",
    "jmp {filter}",
    // __try { work(argument) } __finally { cleanup(abnormal) }
    ".seh_proc finally_call",
    "finally_call:",
    "sub rsp, 40",
    ".seh_stackalloc 40",
    ".seh_endprologue",
    "mov rax, rcx",
    "mov rcx, rdx",
    "20:",
    "call rax",
    "nop",
    "21:",
    "xor ecx, ecx",
    "call {cleanup}",
    "add rsp, 40",
    "ret",
    ".seh_handler {handler}, @unwind, @except",
    ".seh_handlerdata",
    ".long 1",
    ".long 20b@IMGREL, 21b@IMGREL, {cleanup}@IMGREL, 0",
    ".text",
    ".seh_endproc",
    // Viele Arten, den Stapel zu benutzen, in einer Funktion
    ".seh_proc odd_frame",
    "odd_frame:",
    "push rbp",
    ".seh_pushreg rbp",
    "push r12",
    ".seh_pushreg r12",
    "sub rsp, 104",
    ".seh_stackalloc 104",
    "lea rbp, [rsp + 32]",
    ".seh_setframe rbp, 32",
    "mov [rsp + 88], rsi",
    ".seh_savereg rsi, 88",
    "movaps [rsp + 48], xmm6",
    ".seh_savexmm xmm6, 48",
    ".seh_endprologue",
    "mov rsi, 7",
    "mov r12, 8",
    "xorps xmm6, xmm6",
    "sub rsp, 64", // danach gilt nur noch der Rahmenzeiger
    "test rcx, rcx",
    "jz 30f",
    "call rcx",
    "30:",
    "movaps xmm6, [rbp + 16]",
    "mov rsi, [rbp + 56]",
    "lea rsp, [rbp + 72]",
    "pop r12",
    "pop rbp",
    "ret",
    ".seh_endproc",
    ".seh_proc big_frame",
    "big_frame:",
    "push rdi",
    ".seh_pushreg rdi",
    "sub rsp, 5008",
    ".seh_stackalloc 5008",
    ".seh_endprologue",
    "xor ecx, ecx",
    "call odd_frame",
    "add rsp, 5008",
    "pop rdi",
    "ret",
    ".seh_endproc",
    handler = sym __C_specific_handler,
    filter = sym filter,
    cleanup = sym cleanup,
);
type Work = unsafe extern "system" fn(u64);
extern "system" {
    fn try_call(work: Work, argument: u64, wanted: u64) -> u32;
    fn finally_call(work: Work, argument: u64);
    fn odd_frame(work: Option<Work>);
    fn big_frame();
}
#[bridge::import]
#[link(name = "msvcrt", kind = "raw-dylib")]
extern "C" {
    fn __C_specific_handler();
}

static SEEN: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
static CLEANED: AtomicU32 = AtomicU32::new(0);

/// `wanted`: 0 = nicht zuständig, 1 = fangen, 2 = nach der Stelle weitermachen
unsafe extern "system" fn filter(pointers: *const [*mut u64; 2], wanted: u64) -> i32 {
    let [record, state] = *pointers;
    SEEN[0].store(record.read() & 0xffff_ffff, Relaxed);
    for i in 0..3 {
        SEEN[1 + i].store(record.add(3 + i).read(), Relaxed);
    }
    if wanted == 2 {
        // Der Test springt mit einem 2 Byte langen Befehl ins Verbotene.
        *state.byte_add(context::RIP) += 2;
        return -1;
    }
    wanted as i32
}
unsafe extern "system" fn cleanup(abnormal: u8, _frame: u64) {
    CLEANED.fetch_add(if abnormal != 0 { 100 } else { 1 }, Relaxed);
}
pub unsafe extern "system" fn last_filter(pointers: *const [*mut u64; 2]) -> i32 {
    say!("Letzter Filter: {:x}", (*(*pointers)[0]) as u32);
    1
}

unsafe extern "system" fn write_at(address: u64) {
    (address as *mut u8).write_volatile(1);
}
unsafe extern "system" fn read_at(address: u64) {
    (address as *const u8).read_volatile();
}
unsafe extern "system" fn divide(by: u64) {
    asm!("xor edx, edx", "div {}", in(reg) by, inout("rax") 5u64 => _, out("rdx") _);
}
unsafe extern "system" fn raise(code: u64) {
    RaiseException(code as u32, 0, 2, [11u64, 22].as_ptr());
}
unsafe extern "system" fn raise_in_odd_frame(_: u64) {
    odd_frame(Some(raise));
}
unsafe extern "system" fn nested(depth: u64) {
    if depth == 0 {
        raise(0xe000_0001);
    }
    finally_call(nested, depth - 1);
}
unsafe extern "system" fn inner_not_responsible(_: u64) {
    try_call(raise, 0xe000_0002, 0);
    unreachable!("Der innere Filter war nicht zuständig");
}
unsafe extern "system" fn illegal(_: u64) {
    asm!("ud2");
}
unsafe extern "system" fn nothing(_: u64) {}
/// Ein Zeiger auf eine Funktion, den niemand gefüllt hat. Dort steht kein Befehl, gefunden werden muss trotzdem der Aufrufer.
unsafe extern "system" fn call_nowhere(target: u64) {
    asm!("call {}", in(reg) target, clobber_abi("system"));
}
unsafe extern "system" fn call_nowhere_inside(target: u64) {
    finally_call(call_nowhere, target);
}
unsafe extern "system" fn skip_and_go_on(target: u64) {
    asm!("mov byte ptr [rax], cl", in("rax") 0x10, in("cl") 1u8);
    (target as *mut u32).write(5);
}

pub unsafe fn run() {
    let seen = || [0, 1, 2, 3].map(|i| SEEN[i].load(Relaxed));
    assert!(try_call(nothing, 0, 1) == 0);
    assert!(try_call(write_at, 0x1000, 1) == 0xc000_0005 && seen() == [0xc000_0005, 2, 1, 0x1000]);
    assert!(try_call(read_at, 0x2000, 1) == 0xc000_0005 && seen() == [0xc000_0005, 2, 0, 0x2000]);
    assert!(try_call(divide, 0, 1) == 0xc000_0094);
    assert!(try_call(illegal, 0, 1) == 0xc000_001d);
    assert!(try_call(raise, 0xe000_1234, 1) == 0xe000_1234 && seen() == [0xe000_1234, 2, 11, 22]);
    assert!(try_call(inner_not_responsible, 0, 1) == 0xe000_0002);
    CLEANED.store(0, Relaxed);
    for target in [0, 0x3000] {
        assert!(try_call(call_nowhere_inside, target, 1) == 0xc000_0005 && seen() == [0xc000_0005, 2, 8, target], "ins Leere: {:x?}", seen());
    }
    assert!(CLEANED.load(Relaxed) == 200, "{} statt 2 Aufräumer", CLEANED.load(Relaxed));
    let mut value = 0u32;
    assert!(try_call(skip_and_go_on, &raw mut value as u64, 2) == 0 && value == 5, "nicht fortgesetzt");
    say!("Fangen: OK");

    CLEANED.store(0, Relaxed);
    finally_call(nothing, 0);
    assert!(CLEANED.swap(0, Relaxed) == 1);
    assert!(try_call(nested, 5, 1) == 0xe000_0001);
    assert!(CLEANED.load(Relaxed) == 500, "{} statt 5 Aufräumer", CLEANED.load(Relaxed));
    say!("Aufräumen: OK");

    // Register, die eine Funktion erhalten muss, sind auch nach einer Ausnahme heil.
    let (mut rsi, mut r12, mut r15): (u64, u64, u64) = (0x51, 0x12, 0x15);
    let mut float = 1234.5f64;
    asm!(
        "call {call}",
        call = sym try_call,
        inout("rsi") rsi, inout("r12") r12, inout("r15") r15, inout("xmm6") float,
        inout("rcx") raise_in_odd_frame as *const () => _, inout("rdx") 0xe000_0003u64 => _,
        inout("r8") 1u64 => _, out("rax") _, out("r9") _, out("r10") _, out("r11") _,
        out("xmm0") _, out("xmm1") _, out("xmm2") _, out("xmm3") _, out("xmm4") _, out("xmm5") _,
    );
    assert!((rsi, r12, r15) == (0x51, 0x12, 0x15) && float == 1234.5, "{rsi:x} {r12:x} {r15:x} {float}");
    for _ in 0..2000 {
        assert!(try_call(raise_in_odd_frame, 0, 1) != 0);
    }
    say!("Register: OK");

    let handle = AddVectoredExceptionHandler(1, vectored as *const () as usize);
    assert!(handle != 0);
    BREAKPOINTS.store(0, Relaxed);
    asm!("int3");
    asm!("int3");
    assert!(BREAKPOINTS.load(Relaxed) == 2);
    walk_every_instruction();
    many_tables();
    assert!(RemoveVectoredExceptionHandler(handle) != 0 && RemoveVectoredExceptionHandler(handle) == 0);
    assert!(try_call(breakpoint, 0, 1) == 0x8000_0003 && BREAKPOINTS.load(Relaxed) == 2);
    say!("Einzelschritt: OK");
}
unsafe extern "system" fn breakpoint(_: u64) {
    asm!("int3");
}

static BREAKPOINTS: AtomicU32 = AtomicU32::new(0);
static STEPS: AtomicU32 = AtomicU32::new(0);
/// Wohin die untersuchte Funktion zurückkehrt und wie Stapel und Register dann aussehen
static EXPECTED: [AtomicU64; 6] = [const { AtomicU64::new(0) }; 6];

unsafe extern "system" fn vectored(pointers: *const [*mut u64; 2]) -> i32 {
    let [record, state] = *pointers;
    let field = |at: usize| state.byte_add(at);
    match record.read() as u32 {
        0x8000_0003 => {
            BREAKPOINTS.fetch_add(1, Relaxed);
            *field(context::RIP) += 1;
            -1
        }
        0x8000_0004 => {
            let flags = field(context::EFLAGS).cast::<u32>();
            let expected = [0, 1, 2, 3, 4, 5].map(|i| EXPECTED[i].load(Relaxed));
            if *field(context::RIP) == expected[0] {
                *flags &= !0x100; // zurück beim Aufrufer, fertig
                return -1;
            }
            STEPS.fetch_add(1, Relaxed);
            check_walk(state.cast(), expected);
            *flags |= 0x100;
            -1
        }
        _ => 0,
    }
}
/// Von jedem Befehl aus muss man den Aufrufer finden, auch mitten in Anfang und Ende.
unsafe fn check_walk(state: *const u8, expected: [u64; 6]) {
    #[repr(align(16))]
    struct State([u8; context::SIZE]);
    let mut copy = State([0; context::SIZE]);
    core::ptr::copy_nonoverlapping(state, copy.0.as_mut_ptr(), context::SIZE);
    let get = |copy: &State, at: usize| u64::from_le_bytes(copy.0[at..at + 8].try_into().unwrap());
    let begin = get(&copy, context::RIP);
    for _ in 0..4 {
        let pc = get(&copy, context::RIP);
        let mut base = 0;
        let function = RtlLookupFunctionEntry(pc, &mut base, 0);
        assert!(function != 0, "keine Beschreibung für {pc:x}");
        RtlVirtualUnwind(0, base, pc, function, copy.0.as_mut_ptr(), &mut 0, &mut 0, 0);
        if get(&copy, context::RIP) == expected[0] {
            // rsp, rbp, rsi, rdi, r12
            let found = [4, 5, 6, 7, 12].map(|i| get(&copy, context::REGISTERS + 8 * i));
            assert!(found == expected[1..], "Von {begin:x}: {found:x?} statt {expected:x?}");
            let float = u128::from_le_bytes(copy.0[context::FLOAT + 256..][..16].try_into().unwrap());
            assert!(float == 77, "xmm6 von {begin:x}: {float}");
            return;
        }
    }
    panic!("Aufrufer von {begin:x} nicht gefunden");
}
/// Mono meldet für jedes Stück Code eine eigene Tabelle an, es dürfen also viele sein. Jede wird gefunden, bis sie wieder weg ist.
unsafe fn many_tables() {
    #[bridge::import]
    #[link(name = "ntdll", kind = "raw-dylib")]
    extern "system" {
        fn RtlAddGrowableFunctionTable(number: *mut u64, table: *const [u32; 3], count: u32, most: u32, base: u64, end: u64) -> i32;
        fn RtlGrowFunctionTable(number: u64, count: u32);
        fn RtlDeleteGrowableFunctionTable(number: u64);
    }
    const COUNT: usize = 300;
    let code = HeapCreate(0x4_0000, 0, 0);
    let base = HeapAlloc(code, 0, 0x100 * COUNT) as u64;
    let tables: Vec<[[u32; 3]; 2]> = vec![[[0, 0x40, 0x80], [0x40, 0x80, 0x80]]; COUNT];
    let mut numbers = [0; COUNT];
    let start = |i: usize| base + 0x100 * i as u64;
    let find = |pc: u64| {
        let mut base = 0;
        (RtlLookupFunctionEntry(pc, &mut base, 0), base)
    };
    for (i, number) in numbers.iter_mut().enumerate() {
        assert!(RtlAddGrowableFunctionTable(number, tables[i].as_ptr(), 1, 2, start(i), start(i) + 0x100) == 0);
    }
    for i in 0..COUNT {
        let entry = |at: usize| (&raw const tables[i][at] as u64, start(i));
        assert!(find(start(i) + 0x20) == entry(0) && find(start(i) + 0x50).0 == 0, "Tabelle {i}");
        RtlGrowFunctionTable(numbers[i], 2);
        assert!(find(start(i) + 0x50) == entry(1), "gewachsene Tabelle {i}");
    }
    for (i, &number) in numbers.iter().enumerate() {
        RtlDeleteGrowableFunctionTable(number);
        assert!(find(start(i) + 0x20).0 == 0 && (i + 1 == COUNT || find(start(i + 1) + 0x20).0 != 0), "Tabelle {i} ist noch da");
    }
    HeapDestroy(code);
}
unsafe fn walk_every_instruction() {
    STEPS.store(0, Relaxed);
    asm!(
        "movq xmm6, {seventy_seven}",
        "lea rax, [rip + 40f]",
        "mov [{e}], rax",
        "mov [{e} + 8], rsp",
        "mov [{e} + 16], rbp",
        "mov [{e} + 24], rsi",
        "mov [{e} + 32], rdi",
        "mov [{e} + 40], r12",
        "pushfq",
        "or qword ptr [rsp], 0x100",
        "popfq",
        "call {work}",
        "40:",
        "nop",
        "nop",
        e = in(reg) EXPECTED.as_ptr(),
        out("rax") _,
        seventy_seven = in(reg) 77u64,
        work = sym big_frame,
        out("xmm6") _,
        clobber_abi("system"),
    );
    let steps = STEPS.load(Relaxed);
    assert!(steps == 25, "{steps} Schritte"); // so viele Befehle sind es
}
