// SPDX-License-Identifier: GPL-2.0-or-later
//! Fasern: mehrere Stapel in einem Thread, zwischen denen das Programm selbst umschaltet. Der Kernel weiß davon nichts.
use crate::*;
use core::{arch::naked_asm, ptr::null_mut};

const DEFAULT_SIZE: usize = 256 * 1024;
const GRANULARITY: usize = 64 * 1024;
const FLOAT_SWITCH: u32 = 1;
/// Kennzeichen im TEB: Der Thread ist gerade eine Faser.
const HAS_FIBER: u16 = 4;
const ALREADY_FIBER: u32 = 1280;
const ALREADY_THREAD: u32 = 1281;
#[cfg(target_arch = "x86_64")]
mod place {
    pub const HANDLERS: Option<u64> = None;
    pub const BASE: u64 = 8;
    pub const LIMIT: u64 = 0x10;
    pub const FIBER: u64 = 0x20;
    pub const FREE: u64 = 0x1478;
    pub const FLAGS: u64 = 0x17ee;
    pub const SLOTS: u64 = 0x17c8;
}
#[cfg(target_arch = "x86")]
mod place {
    pub const HANDLERS: Option<u64> = Some(0);
    pub const BASE: u64 = 4;
    pub const LIMIT: u64 = 8;
    pub const FIBER: u64 = 0x10;
    pub const FREE: u64 = 0xe0c;
    pub const FLAGS: u64 = 0xfca;
    pub const SLOTS: u64 = 0xfb4;
}
use place::*;

#[bridge::import]
#[link(name = "ntdll", kind = "raw-dylib")]
extern "system" {
    fn RtlProcessFlsData(values: *mut u8, flags: u32);
}
/// Vorn steht der Wert des Programms, `GetFiberData` liest ihn selbst von dort.
#[repr(C)]
struct Fiber {
    data: usize,
    entry: usize,
    /// Wo es weitergeht. Alle Register liegen dort auf dem Stapel.
    top: usize,
    /// Oberes und unteres Ende des Stapels, und was davon einmal zurückzugeben ist
    base: usize,
    limit: usize,
    free: usize,
    /// Kette der Behandler, nur bei 32 Bit
    handlers: usize,
    slots: *mut u8,
    flags: u32,
    control: Control,
}
/// Rundung und Meldungen beim Rechnen mit Gitkommazahlen
#[repr(C)]
#[derive(Clone, Copy)]
struct Control {
    vector: u32,
    old: u16,
}
impl Control {
    unsafe fn now() -> Self {
        let mut control = Control { vector: 0, old: 0 };
        core::arch::asm!("stmxcsr [{}]", "fnstcw [{}]", in(reg) &mut control.vector, in(reg) &mut control.old);
        control
    }
    unsafe fn apply(self) {
        core::arch::asm!("ldmxcsr [{}]", "fldcw [{}]", in(reg) &self.vector, in(reg) &self.old);
    }
}
fn field(offset: u64) -> *mut usize {
    base::thread_field(offset)
}
unsafe fn is_fiber() -> bool {
    base::thread_field::<u16>(FLAGS).read() & HAS_FIBER != 0
}
unsafe fn current() -> *mut Fiber {
    field(FIBER).read() as *mut Fiber
}

/// Legt die Register auf den Stapel, merkt sich die Stelle in `old` und macht bei `new` weiter.
#[cfg(target_arch = "x86_64")]
#[unsafe(naked)]
unsafe extern "system" fn switch(old: *mut usize, new: usize) {
    naked_asm!(
        "push rbx", "push rbp", "push rdi", "push rsi", "push r12", "push r13", "push r14", "push r15",
        "sub rsp, 168",
        "movaps [rsp], xmm6", "movaps [rsp + 16], xmm7", "movaps [rsp + 32], xmm8", "movaps [rsp + 48], xmm9", "movaps [rsp + 64], xmm10",
        "movaps [rsp + 80], xmm11", "movaps [rsp + 96], xmm12", "movaps [rsp + 112], xmm13", "movaps [rsp + 128], xmm14",
        "movaps [rsp + 144], xmm15",
        "mov [rcx], rsp",
        "mov rsp, rdx",
        // Der Stapel einer neuen Faser liegt um 8 Bytes anders, damit ihre erste Funktion ihn wie nach einem Aufruf vorfindet.
        "movups xmm6, [rsp]", "movups xmm7, [rsp + 16]", "movups xmm8, [rsp + 32]", "movups xmm9, [rsp + 48]", "movups xmm10, [rsp + 64]",
        "movups xmm11, [rsp + 80]", "movups xmm12, [rsp + 96]", "movups xmm13, [rsp + 112]", "movups xmm14, [rsp + 128]",
        "movups xmm15, [rsp + 144]",
        "add rsp, 168",
        "pop r15", "pop r14", "pop r13", "pop r12", "pop rsi", "pop rdi", "pop rbp", "pop rbx",
        "ret",
    )
}
#[cfg(target_arch = "x86")]
#[unsafe(naked)]
unsafe extern "C" fn switch(old: *mut usize, new: usize) {
    naked_asm!(
        "mov eax, [esp + 4]", "mov edx, [esp + 8]",
        "push ebx", "push ebp", "push edi", "push esi",
        "mov [eax], esp",
        "mov esp, edx",
        "pop esi", "pop edi", "pop ebp", "pop ebx",
        "ret",
    )
}
/// Was `switch` auf einem neuen Stapel herunternimmt, ohne den Rücksprung
#[cfg(target_arch = "x86_64")]
const SAVED: usize = 168 + 64;
#[cfg(target_arch = "x86")]
const SAVED: usize = 16;

/// Hier fängt jede neue Faser an. Kehrt ihre Funktion zurück, endet wie bei Windows der Thread.
unsafe extern "system" fn begin() -> ! {
    let fiber = current();
    core::mem::transmute::<usize, unsafe extern "system" fn(usize)>((*fiber).entry)((*fiber).data);
    RtlExitUserThread(Status(0))
}
unsafe fn leave(fiber: *mut Fiber) {
    (*fiber).base = field(BASE).read();
    (*fiber).limit = field(LIMIT).read();
    (*fiber).free = field(FREE).read();
    (*fiber).slots = field(SLOTS).read() as *mut u8;
    if let Some(at) = HANDLERS {
        (*fiber).handlers = field(at).read();
    }
    if (*fiber).flags & FLOAT_SWITCH != 0 {
        (*fiber).control = Control::now();
    }
}
#[bridge::export]
pub unsafe extern "system" fn SwitchToFiber(fiber: usize) {
    let (old, new) = (current(), fiber as *mut Fiber);
    if old == new {
        return;
    }
    leave(old);
    field(FIBER).write(new as usize);
    field(BASE).write((*new).base);
    field(LIMIT).write((*new).limit);
    field(FREE).write((*new).free);
    field(SLOTS).write((*new).slots as usize);
    if let Some(at) = HANDLERS {
        field(at).write((*new).handlers);
    }
    if (*new).flags & FLOAT_SWITCH != 0 {
        (*new).control.apply();
    }
    switch(&raw mut (*old).top, (*new).top);
}
unsafe fn create(fiber: Fiber) -> *mut Fiber {
    let place = RtlAllocateHeap(client::heap(), 0, size_of::<Fiber>()).cast::<Fiber>();
    if place.is_null() {
        fail(8);
    } else {
        place.write(fiber);
    }
    place
}
#[bridge::export]
pub unsafe extern "system" fn CreateFiberEx(commit: usize, reserve: usize, flags: u32, entry: usize, data: usize) -> usize {
    const RESERVE: u32 = 0x2000;
    const COMMIT: u32 = 0x1000;
    const WRITABLE: u32 = 4;
    if flags & !FLOAT_SWITCH != 0 {
        return fail(ERROR_INVALID_PARAMETER) as usize;
    }
    // Belegt wird gleich alles, wie bei den Threads. Darunter bleibt ein Stück frei, damit ein Überlauf auffällt.
    let size = match commit.max(reserve) {
        0 => DEFAULT_SIZE,
        size if size > 1 << 30 => return fail(8) as usize,
        size => size.next_multiple_of(GRANULARITY),
    };
    let start = memory::VirtualAlloc(0, (size + GRANULARITY) as u64, RESERVE, WRITABLE) as usize;
    if start == 0 {
        return 0;
    }
    let (limit, base) = (start + GRANULARITY, start + GRANULARITY + size);
    if memory::VirtualAlloc(limit as u64, size as u64, COMMIT, WRITABLE) == 0 {
        memory::VirtualFree(start as u64, 0, 0x8000);
        return 0;
    }
    // Über dem Rücksprung ins Nichts ist Platz für die Argumente, und beim Einsprung steht der Stapel wie nach einem Aufruf.
    let top = base - 64 - size_of::<usize>();
    let resume = top - size_of::<usize>() - SAVED;
    ((top - size_of::<usize>()) as *mut usize).write(begin as *const () as usize);
    let fiber = create(Fiber { data, entry, top: resume, base, limit, free: start, handlers: usize::MAX, slots: null_mut(), flags,
        control: Control { vector: 0x1f80, old: 0x27f } });
    if fiber.is_null() {
        memory::VirtualFree(start as u64, 0, 0x8000);
    }
    fiber as usize
}
#[bridge::export]
pub unsafe extern "system" fn CreateFiber(size: usize, entry: usize, data: usize) -> usize {
    CreateFiberEx(size, 0, 0, entry, data)
}
#[bridge::export]
pub unsafe extern "system" fn DeleteFiber(fiber: usize) {
    const CALL_AND_FREE: u32 = 3;
    let fiber = fiber as *mut Fiber;
    if fiber.is_null() {
        return;
    }
    if is_fiber() && fiber == current() {
        RtlExitUserThread(Status(1));
    }
    RtlProcessFlsData((*fiber).slots, CALL_AND_FREE);
    // Den Stapel eines umgewandelten Threads gibt der Kernel zurück.
    if (*fiber).entry != 0 {
        memory::VirtualFree((*fiber).free as u64, 0, 0x8000);
    }
    RtlFreeHeap(client::heap(), 0, fiber.cast());
}
#[bridge::export]
pub unsafe extern "system" fn ConvertThreadToFiberEx(data: usize, flags: u32) -> usize {
    if flags & !FLOAT_SWITCH != 0 {
        return fail(ERROR_INVALID_PARAMETER) as usize;
    }
    if is_fiber() {
        return fail(ALREADY_FIBER) as usize;
    }
    let fiber = create(Fiber { data, entry: 0, top: 0, base: 0, limit: 0, free: 0, handlers: 0, slots: null_mut(), flags,
        control: Control { vector: 0x1f80, old: 0x27f } });
    if !fiber.is_null() {
        field(FIBER).write(fiber as usize);
        let marks = base::thread_field::<u16>(FLAGS);
        marks.write(marks.read() | HAS_FIBER);
    }
    fiber as usize
}
#[bridge::export]
pub unsafe extern "system" fn ConvertThreadToFiber(data: usize) -> usize {
    ConvertThreadToFiberEx(data, 0)
}
#[bridge::export]
pub unsafe extern "system" fn ConvertFiberToThread() -> i32 {
    if !is_fiber() {
        return fail(ALREADY_THREAD);
    }
    let marks = base::thread_field::<u16>(FLAGS);
    marks.write(marks.read() & !HAS_FIBER);
    RtlFreeHeap(client::heap(), 0, (field(FIBER).replace(0) as *mut u8).cast());
    1
}
#[bridge::export]
pub unsafe extern "system" fn IsThreadAFiber() -> i32 {
    is_fiber().into()
}
