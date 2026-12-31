// SPDX-License-Identifier: GPL-2.0-or-later
//! Ausnahmen in 32-Bit-Programmen. Hier trägt sich jede Funktion, die eine behandeln oder dabei aufräumen will, selbst in eine
//! Liste ein, die im TEB anfängt. Aufbau und Reihenfolge nach der öffentlichen Beschreibung von Microsoft.
use crate::*;
use core::{arch::global_asm, ptr::null_mut};
use nt::context_32 as context;

const NONCONTINUABLE: u32 = 0x1;
const UNWINDING: u32 = 0x2;
const EXIT_UNWIND: u32 = 0x4;
const STACK_INVALID: u32 = 0x8;
const NESTED: u32 = 0x10;
/// Ende der Liste
const NOBODY: u32 = u32::MAX;

// Register im Zustand eines Threads
const EBP: usize = 10;
const EIP: usize = 11;
const ESP: usize = 14;

#[repr(C, align(4))]
#[derive(Clone, Copy)]
pub struct Context([u32; context::SIZE / 4]);
impl Context {
    fn register(&self, index: usize) -> u32 {
        self.0[context::REGISTERS / 4 + index]
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Record {
    pub code: Status,
    pub flags: u32,
    pub next: *mut Record,
    pub address: u32,
    pub count: u32,
    pub information: [u32; 15],
}
#[repr(C)]
pub struct Pointers {
    pub record: *mut Record,
    context: *mut Context,
}
/// Eintrag in der Liste, liegt auf dem Stapel der Funktion.
#[repr(C)]
struct Entry {
    next: *mut Entry,
    handler: u32,
}
/// Tabellen für die Rückverfolgung gibt es nur mit 64 Bit.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Function {
    pub start: u32,
    pub end: u32,
    pub information: u32,
}

global_asm!(
    ".globl _nyu_capture, _nyu_restore, _nyu_handle, _nyu_raise, _nyu_unwind",
    // nyu_capture(Zustand): der Zustand des Aufrufers unserer aufrufenden Funktion, wie ihn Windows liefert. Dafür muss die einen
    // Rahmen mit ebp haben.
    "_nyu_capture:",
    "push eax",
    "mov eax, [esp + 8]",
    "mov dword ptr [eax], {full}",
    "mov [eax + 0x9c], edi",
    "mov [eax + 0xa0], esi",
    "mov [eax + 0xa4], ebx",
    "mov [eax + 0xa8], edx",
    "mov [eax + 0xac], ecx",
    "pop ecx",
    "mov [eax + 0xb0], ecx",
    "mov ecx, [ebp]",
    "mov [eax + 0xb4], ecx",
    "mov ecx, [ebp + 4]",
    "mov [eax + 0xb8], ecx",
    "lea ecx, [ebp + 8]",
    "mov [eax + 0xc4], ecx",
    "pushfd",
    "pop dword ptr [eax + 0xc0]",
    "mov ecx, cs",
    "mov [eax + 0xbc], ecx",
    "mov ecx, ss",
    "mov [eax + 0xc8], ecx",
    "mov ecx, gs",
    "mov [eax + 0x8c], ecx",
    "mov ecx, fs",
    "mov [eax + 0x90], ecx",
    "mov ecx, es",
    "mov [eax + 0x94], ecx",
    "mov ecx, ds",
    "mov [eax + 0x98], ecx",
    "fnsave [eax + 0x1c]",
    "fwait",
    "frstor [eax + 0x1c]",
    // Das neue Format verlangt eine Adresse, die durch 16 teilbar ist.
    "push edi",
    "push esi",
    "mov edx, esp",
    "sub esp, 528",
    "and esp, -16",
    "fxsave [esp]",
    "mov esi, esp",
    "lea edi, [eax + 0xcc]",
    "mov ecx, 128",
    "rep movsd",
    "mov esp, edx",
    "pop esi",
    "pop edi",
    "ret",
    // nyu_restore(Zustand): Alle Register auf einmal lädt nur iretq, also geht es über den 64-Bit-Modus.
    "_nyu_restore:",
    "mov ebx, [esp + 4]",
    "sub esp, 528",
    "and esp, -16",
    "test dword ptr [ebx], 0x20",
    "jz 2f",
    "lea esi, [ebx + 0xcc]",
    "mov edi, esp",
    "mov ecx, 128",
    "rep movsd",
    "fxrstor [esp]",
    "2:",
    "test dword ptr [ebx], 0x40",
    "jz 2f",
    "cmp dword ptr [ebx + 0x2cc], -0x2cc",
    "jne 2f",
    "cmp dword ptr [ebx + 0x2e0], 0x140",
    "jb 2f",
    "mov eax, [ebx + 0x2dc]",
    "lea eax, [ebx + eax + 0x2cc]",
    "test dword ptr [eax], 4",
    "jnz 3f",
    "vzeroupper",
    "jmp 2f",
    "3:",
    "vinsertf128 ymm0, ymm0, [eax + 64], 1",
    "vinsertf128 ymm1, ymm1, [eax + 80], 1",
    "vinsertf128 ymm2, ymm2, [eax + 96], 1",
    "vinsertf128 ymm3, ymm3, [eax + 112], 1",
    "vinsertf128 ymm4, ymm4, [eax + 128], 1",
    "vinsertf128 ymm5, ymm5, [eax + 144], 1",
    "vinsertf128 ymm6, ymm6, [eax + 160], 1",
    "vinsertf128 ymm7, ymm7, [eax + 176], 1",
    "2:",
    "push 0x33",
    "mov eax, offset nyu_restore_64",
    "push eax",
    "retf",
    ".code64",
    "nyu_restore_64:",
    "mov esp, esp",
    "mov ebx, ebx",
    "mov eax, ss",
    "push rax",
    "mov eax, [rbx + 0xc4]",
    "push rax",
    "mov eax, [rbx + 0xc0]",
    "and eax, 0xdd5",
    "or eax, 0x202",
    "push rax",
    "push 0x23",
    "mov eax, [rbx + 0xb8]",
    "push rax",
    "mov edi, [rbx + 0x9c]",
    "mov esi, [rbx + 0xa0]",
    "mov edx, [rbx + 0xa8]",
    "mov ecx, [rbx + 0xac]",
    "mov eax, [rbx + 0xb0]",
    "mov ebp, [rbx + 0xb4]",
    "mov ebx, [rbx + 0xa4]",
    "iretq",
    ".code32",
    // nyu_handle(Beschreibung, Eintrag, Zustand, Antwort, Behandler, Wächter): Der Wächter steht dabei selbst in der Liste und
    // merkt, wenn im Behandler die nächste Ausnahme passiert.
    "_nyu_handle:",
    "push ebp",
    "mov ebp, esp",
    "push ebx",
    "push esi",
    "push edi",
    "push dword ptr [ebp + 12]",
    "push dword ptr [ebp + 28]",
    "push dword ptr fs:[0]",
    "mov fs:[0], esp",
    "push dword ptr [ebp + 20]",
    "push dword ptr [ebp + 16]",
    "push dword ptr [ebp + 12]",
    "push dword ptr [ebp + 8]",
    "call dword ptr [ebp + 24]",
    "mov esp, fs:[0]",
    "pop dword ptr fs:[0]",
    "lea esp, [ebp - 12]",
    "pop edi",
    "pop esi",
    "pop ebx",
    "pop ebp",
    "ret",
    // Die Antworten der Wächter: der Eintrag, der gerade dran war, und 2 = verschachtelt oder 3 = zusammengestoßen
    "_nyu_raise:",
    "mov eax, [esp + 4]",
    "test dword ptr [eax + 4], 6",
    "mov eax, 1",
    "jnz 4f",
    "mov eax, 2",
    "jmp 5f",
    "_nyu_unwind:",
    "mov eax, [esp + 4]",
    "test dword ptr [eax + 4], 6",
    "mov eax, 1",
    "jz 4f",
    "mov eax, 3",
    "5:",
    "mov ecx, [esp + 8]",
    "mov ecx, [ecx + 8]",
    "mov edx, [esp + 16]",
    "mov [edx], ecx",
    "4:",
    "ret",
    full = const context::FULL,
);
extern "C" {
    fn nyu_restore(context: *const Context) -> !;
    fn nyu_handle(record: *mut Record, entry: *mut Entry, context: *mut Context, found: *mut *mut Entry, handler: u32, guard: u32) -> i32;
    fn nyu_raise();
    fn nyu_unwind();
}
// Diese beiden brauchen die Register des Aufrufers, bevor der Übersetzer etwas daran ändert.
global_asm!(
    ".globl _RtlCaptureContext@4, _RtlRaiseException@4, _RtlUnwind@16",
    "_RtlCaptureContext@4:",
    "push dword ptr [esp + 4]",
    "call _nyu_capture",
    "add esp, 4",
    "ret 4",
    "_RtlRaiseException@4:",
    "push ebp",
    "mov ebp, esp",
    "sub esp, {size}",
    "push eax",
    "lea eax, [esp + 4]",
    "xchg eax, [esp]",
    "call _nyu_capture",
    // Der eigene Parameter ist danach weggeräumt.
    "pop eax",
    "add dword ptr [eax + 0xc4], 4",
    "push eax",
    "push dword ptr [ebp + 8]",
    "call {raise}",
    "ud2",
    "_RtlUnwind@16:",
    "push ebp",
    "mov ebp, esp",
    "sub esp, {size}",
    "push esp",
    "call _nyu_capture",
    "push dword ptr [ebp + 16]",
    "push dword ptr [ebp + 8]",
    "call {unwind}",
    "mov eax, [ebp + 20]",
    "leave",
    "ret 16",
    size = const context::SIZE,
    raise = sym raise,
    unwind = sym unwind,
);
extern "system" {
    fn RtlRaiseException(record: *mut Record);
}

unsafe extern "C" fn raise(record: *mut Record, context: *mut Context) -> ! {
    (*record).address = (*context).register(EIP);
    dispatch(record, context)
}
#[bridge::export]
pub unsafe extern "system" fn RtlRaiseStatus(code: Status) -> ! {
    let mut record = Record { code, flags: NONCONTINUABLE, next: null_mut(), address: 0, count: 0, information: [0; 15] };
    RtlRaiseException(&mut record);
    unreachable!()
}

/// Die Aufrufer von innen nach außen, der erste ist der, der hier fragt. Geht nur, solange Funktionen EBP als Rahmen nutzen,
/// wie bei Windows. `hash` ist die Summe der Stellen. `place` und `frame`: wohin es zurückgeht und der Rahmen dort. Das weiß nur
/// Assembler, unsere eigenen Funktionen haben keinen.
#[no_mangle]
unsafe extern "C" fn nyu_trace(skip: u32, count: u32, places: *mut u32, hash: *mut u32, mut place: u32, mut frame: u32) -> u32 {
    let limits = [TEB_STACK_LIMIT, TEB_STACK_BASE].map(|at| base::thread_block(at) as u32);
    let (mut found, mut passed, mut sum) = (0, 0, 0u32);
    while found < count.min(0xffff) && place != 0 {
        if passed >= skip {
            places.add(found as usize).write(place);
            sum = sum.wrapping_add(place);
            found += 1;
        }
        passed += 1;
        if frame % 4 != 0 || frame < limits[0] || frame.checked_add(8).is_none_or(|end| end > limits[1]) {
            break;
        }
        let [outer, next] = (frame as *const [u32; 2]).read();
        // Weiter außen liegt immer weiter oben, sonst liefe das hier endlos.
        (place, frame) = (next, if outer > frame { outer } else { 0 });
    }
    if !hash.is_null() {
        hash.write(sum);
    }
    found
}
global_asm!(
    ".globl _RtlCaptureStackBackTrace@16",
    "_RtlCaptureStackBackTrace@16:",
    "push ebp",
    "push dword ptr [esp + 4]",
    // Die vier Parameter noch einmal, der letzte zuerst
    "push dword ptr [esp + 24]",
    "push dword ptr [esp + 24]",
    "push dword ptr [esp + 24]",
    "push dword ptr [esp + 24]",
    "call _nyu_trace",
    "add esp, 24",
    "ret 16",
);

/// Liegt der Eintrag wirklich auf dem Stapel und oberhalb von `above`? Sonst hat ihn jemand überschrieben.
fn is_on_stack(entry: *mut Entry, above: u32) -> bool {
    let limits = [TEB_STACK_LIMIT, TEB_STACK_BASE].map(|at| base::thread_block(at) as u32);
    let at = entry as u32;
    at % 4 == 0 && at >= limits[0].max(above) && at.checked_add(8).is_some_and(|end| end <= limits[1])
}
/// Darf das ein Behandler sein? Programme nennen meist alle, die sie haben. Nie einer ist, was auf dem Stapel liegt.
unsafe fn is_handler(handler: u32) -> bool {
    // Die eigenen Wächter hängen mit in der Kette, solange ein Behandler läuft.
    if [nyu_raise as *const () as u32, nyu_unwind as *const () as u32].contains(&handler) {
        return true;
    }
    let limits = [TEB_STACK_LIMIT, TEB_STACK_BASE].map(|at| base::thread_block(at) as u32);
    !(limits[0]..limits[1]).contains(&handler)
        && loader::modules().find(|module| module.contains(handler.into())).is_none_or(|module| module.allows_handler(handler))
}

pub unsafe fn restore(context: *const Context) -> ! {
    nyu_restore(context)
}
/// Sucht jemanden, der die Ausnahme behandelt. Kehrt nie zurück. Hier kommt auch der Kernel an.
pub unsafe extern "C" fn dispatch(record: *mut Record, context: *mut Context) -> ! {
    let pointers = Pointers { record, context };
    if filter::first(&pointers) {
        filter::continues(&pointers);
        nyu_restore(context);
    }
    let mut entry = base::thread_field::<*mut Entry>(TEB_EXCEPTIONS).read();
    let mut nested: *mut Entry = null_mut();
    let mut last = 0;
    while entry as u32 != NOBODY {
        if !is_on_stack(entry, last) || !is_handler((*entry).handler) {
            (*record).flags |= STACK_INVALID;
            break;
        }
        let mut found = null_mut();
        let answer = nyu_handle(record, entry, context, &mut found, (*entry).handler, nyu_raise as *const () as u32);
        if entry == nested {
            nested = null_mut();
            (*record).flags &= !NESTED;
        }
        match answer {
            0 if (*record).flags & NONCONTINUABLE == 0 => {
                filter::continues(&pointers);
                nyu_restore(context)
            }
            0 => fail(record, 0xc000_0025),
            1 => {}
            2 => {
                (*record).flags |= NESTED;
                nested = nested.max(found);
            }
            _ => fail(record, 0xc000_0026),
        }
        last = entry as u32 + 8;
        entry = (*entry).next;
    }
    if filter::last(&pointers) {
        nyu_restore(context);
    }
    // Der Kernel liest die Beschreibung immer mit 64 Bit.
    let Record { code, address, count, information, .. } = *record;
    let wide = [code.0.into(), 0, address.into(), count.into(), information[0].into(), u64::from(information[1])];
    let mut state = [0u64; nt::context::RIP / 8 + 1];
    state[nt::context::RIP / 8] = (*context).register(EIP).into();
    NtRaiseException(wide.as_ptr().cast(), state.as_ptr().cast(), 0, &trail(&*context));
    NtTerminateProcess(CURRENT_PROCESS, code);
    loop {}
}
/// Der Behandler hat etwas Unmögliches geantwortet.
unsafe fn fail(record: *mut Record, code: u32) -> ! {
    let mut own = Record { code: Status(code), flags: NONCONTINUABLE, next: record, address: 0, count: 0, information: [0; 15] };
    RtlRaiseException(&mut own);
    unreachable!()
}
/// Folgt den gespeicherten Werten von ebp. Lässt eine Funktion sie aus, fehlt sie in der Meldung.
unsafe fn trail(context: &Context) -> nt::Trail {
    let (mut pc, mut frame) = (context.register(EIP), context.register(EBP));
    let mut last = context.register(ESP);
    // Hat das Programm die Adresse 0 aufgerufen, liegt der Aufrufer ganz oben auf dem Stapel.
    if pc == 0 && is_on_stack(last as *mut Entry, 0) {
        pc = (last as *const u32).read();
    }
    filter::trail(|| {
        let now = pc;
        let more = is_on_stack(frame as *mut Entry, last);
        if more {
            last = frame + 1;
            [frame, pc] = (frame as *const [u32; 2]).read();
        }
        (now.into(), more && pc != 0)
    })
}

/// `RtlUnwind(Eintrag, Ziel, Ausnahme, Antwort)`: Lässt alle bis zum Eintrag `frame` aufräumen und kehrt dann wie eine gewöhnliche
/// Funktion zurück, mit der gewünschten Antwort. Wohin das Ziel zeigt, ist wie bei Windows egal.
unsafe extern "C" fn unwind(frame: u32, record: *mut Record, context: *mut Context) {
    let mut own = Record { code: Status(0xc000_0027), flags: 0, next: null_mut(), address: 0, count: 0, information: [0; 15] };
    let record = if record.is_null() { &raw mut own } else { record };
    (*record).flags |= UNWINDING | if frame == 0 { EXIT_UNWIND } else { 0 };
    let first = base::thread_field::<*mut Entry>(TEB_EXCEPTIONS);
    let mut entry = first.read();
    while entry as u32 != NOBODY && entry as u32 != frame {
        if frame != 0 && entry as u32 > frame {
            fail(record, 0xc000_0029);
        }
        if !is_on_stack(entry, 0) || !is_handler((*entry).handler) {
            fail(record, 0xc000_0028);
        }
        let mut found = null_mut();
        match nyu_handle(record, entry, context, &mut found, (*entry).handler, nyu_unwind as *const () as u32) {
            1 => {}
            // Ein anderer war schon beim Aufräumen, hinter dem geht es weiter.
            3 => entry = found,
            _ => fail(record, 0xc000_0026),
        }
        entry = (*entry).next;
        first.write(entry);
    }
}
