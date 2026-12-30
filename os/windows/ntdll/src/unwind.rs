// SPDX-License-Identifier: GPL-2.0-or-later
//! Ausnahmen in Programmen und das Zurückgehen über den Stapel, wie es die öffentliche
//! x64-Beschreibung von Microsoft festlegt ("x64 exception handling").
//!
//! Zu jeder Funktion steht in der Programmdatei, wie ihr Anfang den Stapel verändert.
//! Damit lässt sich rückwärts jeder Aufrufer finden, und ob er die Ausnahme behandelt.
use crate::*;
use core::{arch::global_asm, ptr::{null, null_mut}};
use nt::context;

const NONCONTINUABLE: u32 = 0x1;
const UNWINDING: u32 = 0x2;
const EXIT_UNWIND: u32 = 0x4;
const TARGET_UNWIND: u32 = 0x20;
const ANY_UNWIND: u32 = 0x66;
/// Die Funktion behandelt Ausnahmen, die Funktion räumt beim Zurückgehen auf.
const EXCEPTION_HANDLER: u8 = 1;
const UNWIND_HANDLER: u8 = 2;
const CHAINED: u8 = 4;

#[repr(C, align(16))]
#[derive(Clone, Copy)]
pub struct Context([u8; context::SIZE]);
impl Context {
    pub const fn new() -> Self {
        Context([0; context::SIZE])
    }
    fn get(&self, at: usize) -> u64 {
        u64::from_le_bytes(self.0[at..at + 8].try_into().unwrap())
    }
    fn set(&mut self, at: usize, value: u64) {
        self.0[at..at + 8].copy_from_slice(&value.to_le_bytes());
    }
    fn register(&self, index: u8) -> u64 {
        self.get(context::REGISTERS + 8 * usize::from(index))
    }
    fn set_register(&mut self, index: u8, value: u64) {
        self.set(context::REGISTERS + 8 * usize::from(index), value);
    }
    fn rip(&self) -> u64 {
        self.get(context::RIP)
    }
    fn rsp(&self) -> u64 {
        self.get(context::RSP)
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Record {
    pub code: Status,
    pub flags: u32,
    pub next: *mut Record,
    pub address: u64,
    pub count: u32,
    pub information: [u64; 15],
}
#[repr(C)]
pub struct Pointers {
    pub record: *mut Record,
    context: *mut Context,
}

/// RUNTIME_FUNCTION: Anfang, Ende, Beschreibung, alles relativ zum Modul
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Function {
    pub start: u32,
    pub end: u32,
    pub information: u32,
}

/// DISPATCHER_CONTEXT
#[repr(C)]
pub struct Dispatcher {
    pc: u64,
    base: u64,
    function: *const Function,
    frame: u64,
    target: u64,
    context: *mut Context,
    handler: Option<Handler>,
    data: *const u8,
    history: *mut u8,
    scope: u32,
    fill: u32,
}
/// Antwort: 0 = weitermachen, wo es passiert ist, 1 = weitersuchen
type Handler = unsafe extern "system" fn(*mut Record, u64, *mut Context, *mut Dispatcher) -> i32;

global_asm!(
    ".globl RtlCaptureContext, RtlRestoreContext",
    "RtlCaptureContext:",
    "mov [rcx + 0x78], rax",
    "mov [rcx + 0x80], rcx",
    "mov [rcx + 0x88], rdx",
    "mov [rcx + 0x90], rbx",
    "lea rax, [rsp + 8]",
    "mov [rcx + 0x98], rax",
    "mov [rcx + 0xa0], rbp",
    "mov [rcx + 0xa8], rsi",
    "mov [rcx + 0xb0], rdi",
    "mov [rcx + 0xb8], r8",
    "mov [rcx + 0xc0], r9",
    "mov [rcx + 0xc8], r10",
    "mov [rcx + 0xd0], r11",
    "mov [rcx + 0xd8], r12",
    "mov [rcx + 0xe0], r13",
    "mov [rcx + 0xe8], r14",
    "mov [rcx + 0xf0], r15",
    "mov rax, [rsp]",
    "mov [rcx + 0xf8], rax",
    "fxsave64 [rcx + 0x100]",
    "stmxcsr [rcx + 0x34]",
    "mov dword ptr [rcx + 0x30], 0x10000f",
    "mov word ptr [rcx + 0x38], cs",
    "mov word ptr [rcx + 0x42], ss",
    "pushfq",
    "pop rax",
    "mov [rcx + 0x44], eax",
    "ret",
    // Alles auf einmal zurückladen geht nur mit iretq. Das ist auch Programmen erlaubt.
    "RtlRestoreContext:",
    "fxrstor64 [rcx + 0x100]",
    // Stehen die oberen Hälften der AVX-Register dahinter? Wer den Zustand kopiert hat, hat sie womöglich nicht mitgenommen.
    "test dword ptr [rcx + 0x30], 0x40",
    "jz 2f",
    "cmp dword ptr [rcx + 0x4d0], -0x4d0",
    "jne 2f",
    "cmp dword ptr [rcx + 0x4e4], 0x140",
    "jb 2f",
    "movsxd rax, dword ptr [rcx + 0x4e0]",
    "lea rax, [rcx + rax + 0x4d0]",
    "test dword ptr [rax], 4",
    "jnz 3f",
    "vzeroupper",
    "jmp 2f",
    "3:",
    "vinsertf128 ymm0, ymm0, [rax + 64], 1",
    "vinsertf128 ymm1, ymm1, [rax + 80], 1",
    "vinsertf128 ymm2, ymm2, [rax + 96], 1",
    "vinsertf128 ymm3, ymm3, [rax + 112], 1",
    "vinsertf128 ymm4, ymm4, [rax + 128], 1",
    "vinsertf128 ymm5, ymm5, [rax + 144], 1",
    "vinsertf128 ymm6, ymm6, [rax + 160], 1",
    "vinsertf128 ymm7, ymm7, [rax + 176], 1",
    "vinsertf128 ymm8, ymm8, [rax + 192], 1",
    "vinsertf128 ymm9, ymm9, [rax + 208], 1",
    "vinsertf128 ymm10, ymm10, [rax + 224], 1",
    "vinsertf128 ymm11, ymm11, [rax + 240], 1",
    "vinsertf128 ymm12, ymm12, [rax + 256], 1",
    "vinsertf128 ymm13, ymm13, [rax + 272], 1",
    "vinsertf128 ymm14, ymm14, [rax + 288], 1",
    "vinsertf128 ymm15, ymm15, [rax + 304], 1",
    "2:",
    "mov eax, ss",
    "push rax",
    "push qword ptr [rcx + 0x98]",
    "mov eax, [rcx + 0x44]",
    "and eax, 0xdd5", // auch den Einzelschritt, den braucht jeder Debugger
    "or eax, 0x202",
    "push rax",
    "mov eax, cs",
    "push rax",
    "push qword ptr [rcx + 0xf8]",
    "mov rax, [rcx + 0x78]",
    "mov rdx, [rcx + 0x88]",
    "mov rbx, [rcx + 0x90]",
    "mov rbp, [rcx + 0xa0]",
    "mov rsi, [rcx + 0xa8]",
    "mov rdi, [rcx + 0xb0]",
    "mov r8, [rcx + 0xb8]",
    "mov r9, [rcx + 0xc0]",
    "mov r10, [rcx + 0xc8]",
    "mov r11, [rcx + 0xd0]",
    "mov r12, [rcx + 0xd8]",
    "mov r13, [rcx + 0xe0]",
    "mov r14, [rcx + 0xe8]",
    "mov r15, [rcx + 0xf0]",
    "mov rcx, [rcx + 0x80]",
    "iretq",
);
// Ruft am Ende von `RtlUnwindEx` die Funktion in rcx mit dem Argument in rdx auf. Für alles, was
// darin geschieht, sieht es aus, als hätte der Rahmen in r8 sie aufgerufen, siehe `skip`.
global_asm!(
    ".globl consolidate, consolidate_return, call_unwinder, unwinder_return",
    // Ruft einen Behandler zum Aufräumen auf und legt dessen Angaben ab, falls dabei etwas schiefgeht, siehe `skip`.
    "call_unwinder:",
    "sub rsp, 0x38",
    "mov [rsp + 0x28], r9",
    "call qword ptr [rsp + 0x60]",
    "unwinder_return:",
    "add rsp, 0x38",
    "ret",
    "consolidate:",
    "sub rsp, 0x38",
    "mov [rsp + 0x20], r8",
    "mov rax, rcx",
    "mov rcx, rdx",
    "call rax",
    "consolidate_return:",
    "add rsp, 0x38",
    "ret",
);
extern "system" {
    fn consolidate(work: u64, record: *const Record, context: *const Context) -> u64;
    fn consolidate_return();
    fn call_unwinder(record: *mut Record, frame: u64, context: *mut Context, found: *mut Dispatcher, handler: Handler) -> i32;
    fn unwinder_return();
}
const STATUS_UNWIND_CONSOLIDATE: Status = Status(0x8000_0029);
const STATUS_LONGJUMP: Status = Status(0x8000_0026);
/// `longjmp` stellt die Register aus seinem Puffer wieder her. Aufbau siehe `setjmp` in `msvcrt/src/start.rs`.
unsafe fn take_registers(context: &mut Context, buffer: u64) {
    for (i, register) in [3, 4, 5, 6, 7, 12, 13, 14, 15].into_iter().enumerate() {
        context.set_register(register, load(buffer + 8 + 8 * i as u64));
    }
    let mut put = |at: usize, from: u64, size: usize| {
        context.0[at..at + size].copy_from_slice(core::slice::from_raw_parts((buffer + from) as *const u8, size));
    };
    put(context::MXCSR, 88, 4);
    put(context::FLOAT + 24, 88, 4);
    put(context::FLOAT, 92, 2);
    put(context::FLOAT + 0xa0 + 6 * 16, 96, 160);
}

/// Überspringt Stellen, an denen der Stapel nicht durch einen Aufruf entstanden ist. Kam die Ausnahme beim Aufräumen, geht es in der
/// Funktion weiter, die gerade dran war. Die Antwort sagt, wie viele ihrer Abschnitte schon erledigt sind.
unsafe fn skip(context: &mut Context) -> u32 {
    let mut done = 0;
    loop {
        let pc = context.rip();
        if pc == start::exception_return as *const () as u64 {
            // Hier hat der Kernel eine Ausnahme gemeldet. Weiter geht es dort, wo sie auftrat.
            *context = load(context.rsp() + 0x40);
            leave_nowhere(context);
        } else if pc == consolidate_return as *const () as u64 {
            *context = load(load(context.rsp() + 0x20));
        } else if pc == unwinder_return as *const () as u64 {
            let found = load::<*const Dispatcher>(context.rsp() + 0x28);
            done = (*found).scope;
            *context = *(*found).context;
        } else {
            return done;
        }
    }
}

/// Hat das Programm die Adresse 0 aufgerufen, geht es beim Aufrufer weiter. Sonst steht eine 0 für das Ende des Stapels.
unsafe fn leave_nowhere(context: &mut Context) {
    let rsp = context.rsp();
    let limits = [TEB_STACK_LIMIT, TEB_STACK_BASE].map(|at| base::thread_block(at));
    if context.rip() == 0 && rsp % 8 == 0 && rsp >= limits[0] && rsp + 8 <= limits[1] {
        context.set(context::RIP, load(rsp));
        context.set(context::RSP, rsp + 8);
    }
}

extern "system" {
    fn RtlCaptureContext(context: *mut Context);
    fn RtlRestoreContext(context: *const Context, record: *const Record) -> !;
}

unsafe fn load<T: Copy>(address: u64) -> T {
    (address as *const T).read_unaligned()
}

/// Beschreibung der Funktion, in der `pc` liegt. Fehlt sie, verändert die Funktion den
/// Stapel nicht.
#[bridge::export]
pub unsafe extern "system" fn RtlLookupFunctionEntry(pc: u64, base: *mut nt::Full, _history: *mut u8)
    -> *const Function {
    let Some((module, functions)) = loader::functions(pc) else { return null() };
    *base = module;
    let at = (pc - module) as u32;
    let index = functions.partition_point(|f| f.end <= at);
    match functions.get(index) {
        Some(function) if function.start <= at => function,
        _ => null(),
    }
}

/// Macht in `context` die Wirkung einer Funktion rückgängig, als wäre sie zurückgekehrt.
/// Liefert ihren Behandler, falls sie einen von der Art `kind` hat.
#[bridge::export]
pub unsafe extern "system" fn RtlVirtualUnwind(kind: u32, base: u64, pc: u64,
    function: *const Function, context: *mut Context, data: *mut *const u8, frame: *mut nt::Full,
    _pointers: *mut u8) -> Option<Handler> {
    let context = &mut *context;
    let mut function = *function;
    let mut offset = pc - base - u64::from(function.start);
    let information = base + u64::from(function.information);
    let [_, prologue, _, register] = load::<[u8; 4]>(information);
    let (register, scale) = (register & 15, u64::from(register >> 4) * 16);
    let codes = |information: u64| {
        let count = u64::from(load::<u8>(information + 2));
        (0..count).map(move |i| load::<[u8; 2]>(information + 4 + 2 * i))
    };
    // Steht der Rahmenzeiger schon, gehört der Rahmen zu ihm, sonst zum Stapelzeiger.
    let set_at = codes(information).find(|code| code[1] & 15 == 3).map_or(0, |code| code[0]);
    let established = register != 0 && offset >= set_at.into();
    let in_prologue = offset < prologue.into();
    // Im Ende der Funktion kann der Rahmenzeiger schon der des Aufrufers sein.
    *frame = context.rsp();
    if !in_prologue && leave_epilogue(context, pc, base, &function, register) {
        return None;
    }
    let start = if established { context.register(register).wrapping_sub(scale) } else { context.rsp() };
    *frame = start;
    let mut information = information;
    loop {
        let count = u64::from(load::<u8>(information + 2));
        let slots = information + 4;
        let slot = |i: u64| u64::from(load::<u16>(slots + 2 * i));
        let mut i = 0;
        while i < count {
            let [at, operation] = load::<[u8; 2]>(slots + 2 * i);
            let (operation, value) = (operation & 15, operation >> 4);
            let length = match operation {
                0 | 2 | 3 | 10 => 1,
                1 if value == 0 => 2,
                1 | 5 | 9 => 3,
                _ => 2,
            };
            if offset >= at.into() {
                let far = || slot(i + 1) | slot(i + 2) << 16;
                let mut rsp = context.rsp();
                match operation {
                    0 => {
                        context.set_register(value, load(rsp));
                        rsp += 8;
                    }
                    1 if value == 0 => rsp += slot(i + 1) * 8,
                    1 => rsp += far(),
                    2 => rsp += u64::from(value) * 8 + 8,
                    3 => rsp = context.register(register).wrapping_sub(scale),
                    4 => context.set_register(value, load(start + slot(i + 1) * 8)),
                    5 => context.set_register(value, load(start + far())),
                    8 | 9 => {
                        let from = start + if operation == 8 { slot(i + 1) * 16 } else { far() };
                        let at = context::FLOAT + 160 + 16 * usize::from(value);
                        context.0[at..at + 16].copy_from_slice(&load::<[u8; 16]>(from));
                    }
                    10 => {
                        rsp += u64::from(value) * 8;
                        context.set(context::RIP, load(rsp));
                        context.set(context::RSP, load(rsp + 24));
                        return None;
                    }
                    _ => {}
                }
                context.set(context::RSP, rsp);
            }
            i += length;
        }
        let after = slots + 2 * count.next_multiple_of(2);
        if load::<u8>(information) >> 3 & CHAINED == 0 {
            break;
        }
        function = load(after);
        information = base + u64::from(function.information);
        offset = u64::MAX; // der frühere Teil ist ganz durchlaufen
    }
    let rsp = context.rsp();
    context.set(context::RIP, load(rsp));
    context.set(context::RSP, rsp + 8);

    // Der Behandler steht immer beim letzten, ursprünglichen Teil.
    if in_prologue || load::<u8>(information) >> 3 & kind as u8 & (EXCEPTION_HANDLER | UNWIND_HANDLER) == 0 {
        return None;
    }
    let count = u64::from(load::<u8>(information + 2));
    let after = information + 4 + 2 * count.next_multiple_of(2);
    *data = (after + 4) as *const u8;
    Some(core::mem::transmute::<u64, Handler>(base + u64::from(load::<u32>(after))))
}

/// Verlässt ein Sprung nach `target` die Funktion? Auch der an ihren eigenen Anfang tut das, damit ruft sie sich selbst auf. Eine
/// Funktion kann aus mehreren Teilen bestehen, die auf denselben Anfang verweisen.
unsafe fn jumps_out(base: u64, function: &Function, target: u64) -> bool {
    let first = |mut part: Function| {
        loop {
            let information = base + u64::from(part.information);
            if load::<u8>(information) >> 3 & CHAINED == 0 {
                return part.start;
            }
            part = load(information + 4 + 2 * u64::from(load::<u8>(information + 2)).next_multiple_of(2));
        }
    };
    let mut other = 0;
    let part = RtlLookupFunctionEntry(target, &mut other, null_mut());
    let start = first(*function);
    part.is_null() || other != base || first(*part) != start || target == base + u64::from(start)
}

/// Steht `pc` mitten im Ende einer Funktion, ist ein Teil der Register schon zurückgeholt.
/// Dann einfach den Rest der Befehle nachspielen. Das Ende sieht laut Vorgabe immer gleich
/// aus: Stapel anheben, Register holen, `ret` oder Sprung hinaus.
unsafe fn leave_epilogue(context: &mut Context, pc: u64, base: u64, function: &Function, register: u8) -> bool {
    let end = base + u64::from(function.end);
    let (mut at, mut rsp) = (pc, context.rsp());
    let byte = |at: u64| if at < end { load::<u8>(at) } else { 0 };
    match (byte(at), byte(at + 1), byte(at + 2)) {
        (0x48, 0x83, 0xc4) => {
            rsp += load::<i8>(at + 3) as u64;
            at += 4;
        }
        (0x48, 0x81, 0xc4) => {
            rsp += u64::from(load::<u32>(at + 3));
            at += 7;
        }
        // lea rsp, [Rahmenzeiger + Abstand]
        (rex @ (0x48 | 0x49), 0x8d, mode) if register != 0 && mode >> 3 & 7 == 4
            && mode & 7 | (rex & 1) << 3 == register && mode & 7 != 4 => {
            let from = context.register(register);
            let (add, length) = match mode >> 6 {
                1 => (i64::from(load::<i8>(at + 3)), 4),
                2 => (i64::from(load::<i32>(at + 3)), 7),
                _ => return false,
            };
            rsp = from.wrapping_add_signed(add);
            at += length;
        }
        _ => {}
    }
    let mut popped = [None; 16];
    loop {
        let high = byte(at) == 0x41;
        let code = byte(at + u64::from(high));
        if !(0x58..0x60).contains(&code) {
            break;
        }
        popped[usize::from(code - 0x58) + 8 * usize::from(high)] = Some(load(rsp));
        rsp += 8;
        at += 1 + u64::from(high);
    }
    let leaves = match (byte(at), byte(at + 1)) {
        (0xc3, _) | (0xf3, 0xc3) => true,
        (0xeb, _) => jumps_out(base, function, (at + 2).wrapping_add_signed(load::<i8>(at + 1).into())),
        (0xe9, _) => jumps_out(base, function, (at + 5).wrapping_add_signed(load::<i32>(at + 1).into())),
        (0xff, 0x25) => true,
        // Nur mit der 4 an dieser Stelle ist es ein Sprung, `inc rax` sieht fast genauso aus.
        (0x48, 0xff) => byte(at + 2) >> 3 & 7 == 4,
        _ => false,
    };
    if !leaves {
        return false;
    }
    for (index, value) in popped.into_iter().enumerate() {
        if let Some(value) = value {
            context.set_register(index as u8, value);
        }
    }
    context.set(context::RIP, load(rsp));
    context.set(context::RSP, rsp + 8);
    true
}

/// Ein Schritt nach außen. `None`, wenn der Stapel zu Ende oder beschädigt ist.
unsafe fn step(context: &mut Context, kind: u8) -> Option<Dispatcher> {
    let scope = skip(context);
    let rsp = context.rsp();
    let limits = [TEB_STACK_LIMIT, TEB_STACK_BASE].map(|at| base::thread_block(at));
    if context.rip() == 0 || rsp % 8 != 0 || rsp < limits[0] || rsp + 8 > limits[1] {
        return None;
    }
    let mut result = Dispatcher { pc: context.rip(), base: 0, function: null(), frame: rsp, target: 0,
        context, handler: None, data: null(), history: null_mut(), scope, fill: 0 };
    result.function = RtlLookupFunctionEntry(result.pc, &mut result.base, null_mut());
    if result.function.is_null() {
        context.set(context::RIP, load(rsp));
        context.set(context::RSP, rsp + 8);
    } else {
        result.handler = RtlVirtualUnwind(kind.into(), result.base, result.pc, result.function,
            context, &mut result.data, &mut result.frame, null_mut());
    }
    // Der Stapel muss immer kürzer werden, sonst liefe das hier endlos.
    (context.rsp() > rsp).then_some(result)
}

/// Die innersten Stellen, damit eine Absturzmeldung sagt, welche Bibliothek es war.
unsafe fn trail(mut at: Context) -> nt::Trail {
    leave_nowhere(&mut at);
    filter::trail(|| {
        let pc = at.rip();
        (pc, step(&mut at, 0).is_some())
    })
}

/// Sucht jemanden, der die Ausnahme behandelt. Kehrt nie zurück.
pub unsafe extern "system" fn dispatch(record: *mut Record, context: *mut Context) -> ! {
    let pointers = Pointers { record, context };
    if filter::first(&pointers) {
        filter::continues(&pointers);
        RtlRestoreContext(context, null());
    }
    let mut at = *context;
    leave_nowhere(&mut at);
    while let Some(mut found) = step(&mut at, EXCEPTION_HANDLER) {
        let Some(handler) = found.handler else { continue };
        if handler(record, found.frame, context, &mut found) == 0 {
            if (*record).flags & NONCONTINUABLE != 0 {
                // Hier geht es nicht weiter. Das ist selbst eine Ausnahme.
                let mut own = Record { code: Status(0xc000_0025), flags: NONCONTINUABLE, next: record, address: 0, count: 0, information: [0; 15] };
                RtlRaiseException(&mut own);
            }
            filter::continues(&pointers);
            RtlRestoreContext(context, null());
        }
    }
    if filter::last(&pointers) {
        RtlRestoreContext(context, null());
    }
    NtRaiseException(record.cast(), context.cast(), 0, &trail(*context));
    NtTerminateProcess(CURRENT_PROCESS, (*record).code);
    loop {}
}

/// Die Aufrufer von innen nach außen, der erste ist der, der hier fragt. `hash` ist die Summe der Stellen.
#[bridge::export]
pub unsafe extern "system" fn RtlCaptureStackBackTrace(skip: u32, count: u32, places: *mut u64, hash: *mut u32) -> u16 {
    let mut at = Context::new();
    RtlCaptureContext(&mut at);
    let (mut found, mut sum) = (0, 0u32);
    let mut passed = 0;
    while found < count.min(0xffff) && step(&mut at, 0).is_some() && at.rip() != 0 {
        if passed >= skip {
            places.add(found as usize).write(at.rip());
            sum = sum.wrapping_add(at.rip() as u32);
            found += 1;
        }
        passed += 1;
    }
    if !hash.is_null() {
        hash.write(sum);
    }
    found as u16
}
#[bridge::export]
pub unsafe extern "system" fn RtlRaiseException(record: *mut Record) {
    let mut context = Context::new();
    RtlCaptureContext(&mut context);
    // Aus Sicht des Programms passiert es beim Aufrufer, nicht hier.
    let mut outside = context;
    step(&mut outside, 0);
    (*record).address = outside.rip();
    dispatch(record, &mut outside)
}
#[bridge::export]
pub unsafe extern "system" fn RtlRaiseStatus(code: Status) -> ! {
    let mut record = Record { code, flags: NONCONTINUABLE, next: null_mut(), address: 0, count: 0,
        information: [0; 15] };
    RtlRaiseException(&mut record);
    unreachable!()
}

/// Geht bis zum Rahmen `frame` zurück, lässt unterwegs alle aufräumen und macht dann bei
/// `target` weiter.
#[bridge::export]
pub unsafe extern "system" fn RtlUnwindEx(frame: u64, target: u64, record: *mut Record, value: u64,
    context: *mut Context, _history: *mut u8) {
    let mut own = Record { code: Status(0xc000_0027), flags: 0, next: null_mut(), address: target,
        count: 0, information: [0; 15] };
    let record = if record.is_null() { &mut own } else { &mut *record };
    record.flags |= UNWINDING | if frame == 0 { EXIT_UNWIND } else { 0 };
    let context = &mut *context;
    RtlCaptureContext(context);
    loop {
        let scope = skip(context);
        let mut next = *context;
        let Some(mut found) = step(&mut next, UNWIND_HANDLER) else {
            die(Status(0xc000_0028), format_args!("Stapel beschädigt"));
        };
        found.scope = scope;
        found.target = target;
        found.context = context;
        let last = found.frame == frame;
        if last {
            record.flags |= TARGET_UNWIND;
        }
        if let Some(handler) = found.handler {
            call_unwinder(record, found.frame, context, &mut found, handler);
        }
        if last {
            break;
        }
        if frame != 0 && found.frame > frame {
            die(Status(0xc000_0028), format_args!("Ziel der Ausnahme liegt nicht auf dem Stapel"));
        }
        *context = next;
    }
    let mut target = target;
    if record.code == STATUS_UNWIND_CONSOLIDATE {
        target = consolidate(record.information[0], record, context);
    }
    if record.code == STATUS_LONGJUMP && record.count > 0 {
        take_registers(context, record.information[0]);
    }
    context.set_register(0, value);
    context.set(context::RIP, target);
    // Unterwegs kam vielleicht der Zustand einer Ausnahme hinein. Dessen obere Hälften liegen woanders, und kein Aufrufer rechnet mit ihnen.
    let flags = context.get(context::FLAGS) & !u64::from(nt::CONTEXT_WIDE);
    context.set(context::FLAGS, flags);
    RtlRestoreContext(context, null())
}
pub unsafe fn restore(context: *const Context) -> ! {
    RtlRestoreContext(context, null())
}
#[bridge::export]
pub unsafe extern "system" fn RtlUnwind(frame: u64, target: u64, record: *mut Record, value: u64) {
    RtlUnwindEx(frame, target, record, value, &mut Context::new(), null_mut());
}

/// Fängt `__except` ein C++-Objekt, holt das niemand mehr ab. Aufbau siehe `msvcrt/src/objects.rs`.
unsafe fn drop_thrown(record: &Record) {
    let [magic, object, description, module, ..] = record.information;
    if record.code.0 != 0xe06d_7363 || record.count != 4 || !(0x1993_0520..=0x1993_0522).contains(&magic) || object == 0 || description == 0 {
        return;
    }
    let destructor = load::<u32>(description + 4);
    if destructor != 0 {
        core::mem::transmute::<u64, extern "system" fn(u64)>(module + u64::from(destructor))(object);
    }
}
/// Behandler für `__try`, `__except` und `__finally` in C. Die Tabelle dahinter nennt je
/// Abschnitt: Anfang, Ende, Filter oder Aufräumer, Sprungziel.
#[bridge::export]
pub unsafe extern "system" fn __C_specific_handler(record: *mut Record, frame: u64,
    context: *mut Context, found: *mut Dispatcher) -> i32 {
    let found = &mut *found;
    let at = (found.pc - found.base) as u32;
    let table = found.data as u64;
    let scopes = load::<u32>(table);
    let unwinding = (*record).flags & ANY_UNWIND != 0;
    for i in found.scope..scopes {
        let [start, end, handler, jump] = load::<[u32; 4]>(table + 4 + 16 * u64::from(i));
        if !(start..end).contains(&at) {
            continue;
        }
        let code = found.base + u64::from(handler);
        if unwinding {
            let target = found.target.wrapping_sub(found.base);
            if (*record).flags & TARGET_UNWIND != 0
                && (jump != 0 && target == jump.into()
                    || (u64::from(start)..u64::from(end)).contains(&target)) {
                return 1;
            }
            if jump == 0 {
                found.scope = i + 1;
                core::mem::transmute::<u64, extern "system" fn(u8, u64)>(code)(1, frame);
            }
        } else if jump != 0 {
            let pointers = Pointers { record, context };
            let answer = match handler {
                1 => 1,
                _ => core::mem::transmute::<u64, extern "system" fn(*const Pointers, u64) -> i32>(code)(
                    &pointers, frame),
            };
            if answer < 0 {
                return 0;
            }
            if answer > 0 {
                drop_thrown(&*record);
                RtlUnwindEx(frame, found.base + u64::from(jump), record, (*record).code.0.into(),
                    &mut Context::new(), null_mut());
            }
        }
    }
    1
}
