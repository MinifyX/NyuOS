// SPDX-License-Identifier: GPL-2.0-or-later
//! Ein- und Ausstieg des Kernels: Segmenttabelle, Notfall-Stapel, CPU-Ausnahmen,
//! Interrupts und Systemaufrufe.
use crate::{apic, console, halt, keyboard, memory::{space::Roots, stacks, tlb, user}, network, port::write_msr,
    process, scheduler, sound, syscall, usb, virtio};
use nt::Status;
use core::{arch::{asm, global_asm}, mem::{offset_of, size_of}, ptr::{addr_of, addr_of_mut, null_mut},
    sync::atomic::{AtomicBool, AtomicPtr, AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering}};

// Dieselben Nummern wie bei Windows. Manche Programme haben sie fest eingebaut, um zwischen 32 und 64 Bit zu wechseln.
const CODE: u16 = 0x10;
const DATA: u16 = 0x18;
/// `sysret` verlangt die Reihenfolge 32-Bit-Code, Daten, Code. Die 3 heißt: Programm-Rechte.
const USER_CODE_32: u16 = 0x20 | 3;
const USER_DATA: u16 = 0x28 | 3;
const USER_CODE: u16 = 0x30 | 3;
const TASK: u16 = 0x40;
/// `fs` eines 32-Bit-Programms. Zeigt immer auf den TEB des laufenden Threads.
const USER_BLOCK: u16 = 0x50 | 3;

pub const TIMER: usize = 32;
pub const KEYBOARD: usize = 33;
pub const DISK: usize = 34;
pub const MOUSE: usize = 35;
pub const USB: usize = 36;
pub const NETWORK: usize = 37;
pub const GRAPHICS: usize = 38;
/// Ein anderer Kern hat Seitentabellen geändert.
pub const TABLES: usize = 39;
/// Ein anderer Kern bittet, neu zu entscheiden, wer läuft.
pub const RESCHEDULE: usize = 40;
pub const SOUND: usize = 42;
pub const SPURIOUS: usize = 255;
/// `int 29h`: So beendet sich ein Windows-Programm sofort, wenn es einen Angriff bemerkt.
pub const FAST_FAIL: usize = 0x29;
/// Alle Nummern ohne eigenen Eintrag. Falsch eingestellte Geräte dürfen nicht stören.
const UNEXPECTED: usize = 254;
/// Hierhin kommen Störimpulse des alten Interrupt-Controllers.
pub const OLD_CONTROLLER: usize = 0xe0;
const DEVICES: [usize; 13] = [TIMER, KEYBOARD, DISK, MOUSE, USB, NETWORK, GRAPHICS, TABLES, RESCHEDULE, FAST_FAIL, SOUND, UNEXPECTED, SPURIOUS];
const GS_BASE: u32 = 0xc000_0101;
/// Damit tauscht `swapgs`.
const OTHER_GS_BASE: u32 = 0xc000_0102;
/// Kein echter Interrupt, sondern der Befehl `syscall`.
const SYSCALL: usize = 256;

const DEBUG: usize = 1;
const NMI: usize = 2;
pub const BREAKPOINT: usize = 3;
const DOUBLE_FAULT: usize = 8;
pub const PAGE_FAULT: u64 = 14;
const MACHINE_CHECK: usize = 18;

/// Diese Fehler können auftreten, wenn der normale Stapel kaputt ist, und bekommen eigene.
const EMERGENCY: [usize; 4] = [DOUBLE_FAULT, NMI, MACHINE_CHECK, DEBUG];
const EMERGENCY_STACK: usize = 16 * 1024;
#[repr(C, align(16))]
struct Stack([u8; EMERGENCY_STACK]);

// Alles in `.entry.data` ist auch sichtbar, während ein Programm läuft. Es bleibt für
// Programme gesperrt, könnte auf CPUs mit Meltdown-Lücke aber ausgelesen werden. Deshalb
// steht hier nur, was der Einstieg braucht.
/// Hier landet jede Unterbrechung eines Programms, bevor auf den Stapel des Threads
/// gewechselt wird, und hier beginnt die Rückkehr.
#[repr(C, align(16))]
struct EntryStack([u8; 1024]);

/// Was jeder Kern für sich braucht. Im Kernel zeigt `gs` darauf, im Programm auf den TEB, getauscht wird beim Ein- und
/// Ausstieg. `gs` gilt nur mit ausgeschalteten Interrupts, sonst läuft der Thread womöglich gleich auf einem anderen Kern.
#[repr(C, align(16))]
pub struct Core {
    entry_top: AtomicU64,
    /// Seitentabellen für Kernel und Programm. 0 = nicht umschalten.
    kernel_root: AtomicU64,
    user_root: AtomicU64,
    /// Oberes Ende des Kernel-Stapels vom laufenden Thread.
    kernel_stack: AtomicU64,
    /// Zwischenablage für den Stapelzeiger des Programms.
    user_stack: AtomicU64,
    /// Welche Tabelle gerade gilt, auch wenn ein Thread des Kernels sie nur behalten hat
    active: AtomicU64,
    /// Tabelle, die er gerade verlässt, solange cr3 noch auf sie zeigen kann
    leaving: AtomicU64,
    index: AtomicU32,
    /// So viele Sperren hält dieser Kern gerade, siehe `sync`.
    held: AtomicU32,
    /// Der laufende Thread braucht die Tabelle nicht.
    lazy: AtomicBool,
    /// Was für das laufende Programm in SPEC_CTRL steht, siehe `cpu::confine`
    pub speculation: AtomicU8,
    segments: [u64; 11],
    task: TaskState,
    entry_stack: EntryStack,
    stacks: [Stack; 4],
}
impl Core {
    const fn new() -> Self {
        Core {
            entry_top: AtomicU64::new(0), kernel_root: AtomicU64::new(0), user_root: AtomicU64::new(0),
            kernel_stack: AtomicU64::new(0), user_stack: AtomicU64::new(0), active: AtomicU64::new(0), leaving: AtomicU64::new(0),
            index: AtomicU32::new(0), held: AtomicU32::new(0), lazy: AtomicBool::new(true), speculation: AtomicU8::new(0),
            segments: SEGMENTS, task: TASK_STATE, entry_stack: EntryStack([0; 1024]),
            stacks: [const { Stack([0; EMERGENCY_STACK]) }; 4],
        }
    }
    /// Kann er diese Tabelle gerade benutzen? Erst die neue lesen, dann die alte: Beim Umschalten ist es umgekehrt.
    pub fn uses(&self, root: u64) -> bool {
        self.active() == root || self.leaving.load(Ordering::SeqCst) == root
    }
    pub fn active(&self) -> u64 {
        self.active.load(Ordering::SeqCst)
    }
    pub fn is_lazy(&self) -> bool {
        self.lazy.load(Ordering::Relaxed)
    }
    pub fn set_lazy(&self, lazy: bool) {
        self.lazy.store(lazy, Ordering::Relaxed);
    }
}
#[link_section = ".entry.data"]
static mut FIRST: Core = Core::new();
/// So viele Kerne nutzt der Kernel höchstens. Windows fasst auch 64 zu einer Gruppe zusammen.
pub const MAX_CORES: usize = 64;
static CORES: [AtomicPtr<Core>; MAX_CORES] = [const { AtomicPtr::new(null_mut()) }; MAX_CORES];
static COUNT: AtomicUsize = AtomicUsize::new(1);

/// So viele Kerne laufen.
pub fn core_count() -> usize {
    COUNT.load(Ordering::Acquire)
}
/// Erst aufrufen, wenn der Kern mit dieser Nummer alles kann.
pub fn add_core() {
    COUNT.fetch_add(1, Ordering::Release);
}
pub fn core(index: usize) -> &'static Core {
    unsafe { &*CORES[index].load(Ordering::Acquire) }
}
/// Nummer dieses Kerns
pub fn this_core() -> usize {
    let index: u32;
    unsafe { asm!("mov {:e}, gs:[{}]", out(reg) index, const offset_of!(Core, index), options(nostack, preserves_flags)) };
    index as usize
}
pub fn held() -> u32 {
    let held: u32;
    unsafe { asm!("mov {:e}, gs:[{}]", out(reg) held, const offset_of!(Core, held), options(nostack, preserves_flags)) };
    held
}
pub fn hold(more: bool) {
    let change = if more { 1u32 } else { u32::MAX };
    unsafe { asm!("add dword ptr gs:[{}], {:e}", const offset_of!(Core, held), in(reg) change, options(nostack)) };
}
#[link_section = ".entry.data"]
pub static SMAP: AtomicBool = AtomicBool::new(false);
#[link_section = ".entry.data"]
pub static IBRS_ON_ENTRY: AtomicBool = AtomicBool::new(false);
/// 1 = beim Eintritt die Sprungvorhersage vergessen (IBPB), 2 = dazu den Rücksprungstapel füllen, siehe `cpu`
#[link_section = ".entry.data"]
pub static FORGET_ON_ENTRY: AtomicU8 = AtomicU8::new(0);

#[repr(C, packed)]
struct TaskState {
    reserved0: u32,
    privilege_stacks: [u64; 3],
    reserved1: u64,
    emergency_stacks: [u64; 7],
    reserved2: [u8; 10],
    io_map: u16,
}
const TASK_STATE: TaskState = TaskState {
    reserved0: 0,
    privilege_stacks: [0; 3],
    reserved1: 0,
    emergency_stacks: [0; 7],
    reserved2: [0; 10],
    io_map: size_of::<TaskState>() as u16, // außerhalb: Programme dürfen keine Ports benutzen
};
/// Zwei leere, Kernel-Code, Kernel-Daten, Programm-Code mit 32 Bit, Programm-Daten,
/// Programm-Code, leer, Task-Status (zwei Einträge), TEB mit 32 Bit.
const SEGMENTS: [u64; 11] = [0, 0, 0x00af_9b00_0000_ffff, 0x00cf_9300_0000_ffff, 0x00cf_fb00_0000_ffff,
    0x00cf_f300_0000_ffff, 0x00af_fb00_0000_ffff, 0, 0, 0, BLOCK_SEGMENT];
/// Daten für Programme, eine Seite lang, Anfang noch 0
const BLOCK_SEGMENT: u64 = 0x0040_f300_0000_0fff;

#[repr(C)]
#[derive(Clone, Copy)]
struct Gate {
    low: u16,
    selector: u16,
    stack: u8,
    kind: u8,
    middle: u16,
    high: u32,
    reserved: u32,
}
#[link_section = ".entry.data"]
static mut GATES: [Gate; 256] =
    [Gate { low: 0, selector: 0, stack: 0, kind: 0, middle: 0, high: 0, reserved: 0 }; 256];

#[repr(C, packed)]
struct TablePointer {
    limit: u16,
    base: u64,
}

/// Zustand der CPU beim Eintritt in den Kernel, Reihenfolge wie im Assembler unten.
#[repr(C)]
#[derive(Clone)]
pub struct Frame {
    pub r15: u64, pub r14: u64, pub r13: u64, pub r12: u64, pub r11: u64, pub r10: u64,
    pub r9: u64, pub r8: u64, pub rdi: u64, pub rsi: u64, pub rbp: u64, pub rbx: u64,
    pub rdx: u64, pub rcx: u64, pub rax: u64,
    pub vector: u64,
    pub error: u64,
    pub rip: u64,
    pub cs: u64,
    pub flags: u64,
    pub rsp: u64,
    pub ss: u64,
}
impl Frame {
    pub const EMPTY: Self = Frame {
        r15: 0, r14: 0, r13: 0, r12: 0, r11: 0, r10: 0, r9: 0, r8: 0, rdi: 0, rsi: 0, rbp: 0, rbx: 0, rdx: 0, rcx: 0, rax: 0,
        vector: 0, error: 0, rip: 0, cs: 0, flags: 0, rsp: 0, ss: 0,
    };
    /// Lief gerade 32-Bit-Code?
    pub fn is_32(&self) -> bool {
        self.cs == USER_CODE_32.into()
    }
    /// Lässt es im 64-Bit-Modus weitergehen, was auch immer das Programm eingestellt hatte.
    pub fn leave_32(&mut self) {
        (self.cs, self.ss) = (USER_CODE.into(), USER_DATA.into());
    }
    pub fn enter_32(&mut self) {
        (self.cs, self.ss) = (USER_CODE_32.into(), USER_DATA.into());
    }
}

global_asm!(
    r#"
    .macro EXCEPTION number has_error target=exception_common
    exception_\number:
        .if \has_error == 0
        push 0
        .endif
        push \number
        jmp \target
    .endm

    /* Alles außer rax */
    .macro PUSH_REGISTERS
        push rcx
        push rdx
        push rbx
        push rbp
        push rsi
        push rdi
        push r8
        push r9
        push r10
        push r11
        push r12
        push r13
        push r14
        push r15
    .endm
    .macro POP_REGISTERS
        pop r15
        pop r14
        pop r13
        pop r12
        pop r11
        pop r10
        pop r9
        pop r8
        pop rdi
        pop rsi
        pop rbp
        pop rbx
        pop rdx
        pop rcx
    .endm

    /* Programme können das AC-Flag setzen, das SMAP abschaltet. */
    .macro PROTECT_USER_MEMORY
        cld
        cmp byte ptr [rip + {smap}], 0
        je 77f
        clac
    77:
    .endm
    .macro SPECULATION_CONTROL load, value
        cmp byte ptr [rip + {ibrs}], 0
        je 78f
        mov ecx, 0x48
        \load eax, \value
        xor edx, edx
        wrmsr
    78:
        lfence
    .endm

    /* Rücksprünge, die nur spekulativ genommen werden, landen danach bei `int3`. Ändert ecx nicht. */
    .macro FILL_RETURN_STACK
        .rept 32
        call 80f
        int3
    80:
        .endr
        add rsp, 32 * 8
        lfence
    .endm
    /* Vor dem ersten `ret` und dem ersten Sprung über ein Register: Beides könnte das Programm vorher angelernt haben. */
    .macro FORGET_PREDICTIONS
        cmp byte ptr [rip + {forget}], 0
        je 79f
        mov ecx, 0x49
        mov eax, 1
        xor edx, edx
        wrmsr
        cmp byte ptr [rip + {forget}], 2
        jne 79f
        FILL_RETURN_STACK
    79: lfence
    .endm

    .global fill_return_stack
    .global syscall_entry, syscall_entry_32, enter_user, exception_table, device_table
    .section .entry.text, "ax"
    EXCEPTION 0 0
    EXCEPTION 1 0 exception_emergency
    EXCEPTION 2 0 exception_emergency
    EXCEPTION 3 0
    EXCEPTION 4 0
    EXCEPTION 5 0
    EXCEPTION 6 0
    EXCEPTION 7 0
    EXCEPTION 8 1 exception_emergency
    EXCEPTION 9 0
    EXCEPTION 10 1
    EXCEPTION 11 1
    EXCEPTION 12 1
    EXCEPTION 13 1
    EXCEPTION 14 1
    EXCEPTION 15 0
    EXCEPTION 16 0
    EXCEPTION 17 1
    EXCEPTION 18 0 exception_emergency
    EXCEPTION 19 0
    EXCEPTION 20 0
    EXCEPTION 21 1
    EXCEPTION 22 0
    EXCEPTION 23 0
    EXCEPTION 24 0
    EXCEPTION 25 0
    EXCEPTION 26 0
    EXCEPTION 27 0
    EXCEPTION 28 0
    EXCEPTION 29 1
    EXCEPTION 30 1
    EXCEPTION 31 0
    EXCEPTION 32 0
    EXCEPTION 33 0
    EXCEPTION 34 0
    EXCEPTION 35 0
    EXCEPTION 36 0
    EXCEPTION 37 0
    EXCEPTION 38 0
    EXCEPTION 39 0
    EXCEPTION 40 0
    EXCEPTION 255 0
    EXCEPTION 41 0
    EXCEPTION 42 0
    EXCEPTION 254 0

    exception_common:
        test byte ptr [rsp + 24], 3
        jnz from_user
        lfence
        push rax
        PUSH_REGISTERS
        PROTECT_USER_MEMORY
        mov rdi, rsp
        call {handler}
        POP_REGISTERS
        pop rax
        add rsp, 16
        iretq

    /* Kann den Kernel an jeder Stelle treffen, auch wenn schon die Tabelle oder das gs des Programms
       gilt. Welcher Kern es ist, verrät deshalb seine Segmenttabelle. Kehrt dann nicht zurück. */
    exception_emergency:
        test byte ptr [rsp + 24], 3
        jnz from_user
        push rax
        push rcx
        push rdx
        sub rsp, 16
        sgdt [rsp]
        mov rax, [rsp + 2]
        add rsp, 16
        sub rax, {segments}
        mov rdx, rax
        shr rdx, 32
        mov ecx, 0xc0000101
        wrmsr
        mov rax, gs:[{kernel_root}]
        test rax, rax
        jz 2f
        mov cr3, rax
    2:  pop rdx
        pop rcx
        PUSH_REGISTERS
        PROTECT_USER_MEMORY
        mov rdi, rsp
        call {handler}
        ud2

    /* Vom Einstiegs- auf den Kernel-Stapel des Threads wechseln. */
    from_user:
        swapgs
        lfence /* sonst liefe es spekulativ mit dem gs des Programms weiter */
        push rax
        mov rax, gs:[{kernel_root}]
        test rax, rax
        jz 2f
        mov cr3, rax
    2:  mov rax, rsp
        mov rsp, gs:[{kernel_stack}]
        push [rax + 56]
        push [rax + 48]
        push [rax + 40]
        push [rax + 32]
        push [rax + 24]
        push [rax + 16]
        push [rax + 8]
        push [rax]
        jmp user_common

    /* `syscall` lässt rsp unverändert, legt rip in rcx und die Flags in r11 ab. */
    syscall_entry:
        swapgs
        mov gs:[{user_stack}], rsp
        mov rsp, gs:[{kernel_root}]
        test rsp, rsp
        jz 2f
        mov cr3, rsp
    2:  mov rsp, gs:[{kernel_stack}]
        push {user_data}
        push gs:[{user_stack}]
        push r11
        push {user_code}
        push rcx
        push 0
        push {syscall}
        push rax
        jmp user_common

    /* `syscall` im 32-Bit-Modus. Intel lehnt das selbst ab, AMD springt hierher. Es zählt als ungültiger Befehl. */
    syscall_entry_32:
        swapgs
        mov gs:[{user_stack}], rsp
        mov rsp, gs:[{kernel_root}]
        test rsp, rsp
        jz 2f
        mov cr3, rsp
    2:  mov rsp, gs:[{kernel_stack}]
        push {user_data}
        push gs:[{user_stack}]
        push r11
        push {user_code_32}
        /* rcx zeigt schon dahinter, der Befehl hat zwei Bytes. */
        sub ecx, 2
        push rcx
        push 0
        push 6
        push rax

    user_common:
        PUSH_REGISTERS
        PROTECT_USER_MEMORY
        SPECULATION_CONTROL mov, 1
        FORGET_PREDICTIONS
        /* Werte des Programms nicht in spekulativer Ausführung stehen lassen. */
        xor ebx, ebx
        xor ebp, ebp
        xor esi, esi
        xor r8d, r8d
        xor r9d, r9d
        xor r10d, r10d
        xor r11d, r11d
        xor r12d, r12d
        xor r13d, r13d
        xor r14d, r14d
        xor r15d, r15d
        mov rdi, rsp
        call {handler}

    /* rsp zeigt auf einen vollständigen Frame, Interrupts sind aus. */
    return_to_user:
        SPECULATION_CONTROL movzx, "byte ptr gs:[{outside}]"
        cmp qword ptr [rsp + 120], {syscall}
        je 3f
        /* `iretq` liest vom Stapel, der muss auch in der Tabelle des Programms stehen. */
        mov rdi, gs:[{entry_top}]
        mov rax, [rsp + 168]
        mov [rdi - 8], rax
        mov rax, [rsp + 160]
        mov [rdi - 16], rax
        mov rax, [rsp + 152]
        mov [rdi - 24], rax
        mov rax, [rsp + 144]
        mov [rdi - 32], rax
        mov rax, [rsp + 136]
        mov [rdi - 40], rax
        mov rax, [rsp + 112]
        mov [rdi - 48], rax
        POP_REGISTERS
        mov rsp, gs:[{entry_top}]
        sub rsp, 48
        mov rax, gs:[{user_root}]
        test rax, rax
        jz 2f
        mov cr3, rax
    2:  verw word ptr [rip + entry_data_selector]
        pop rax
        swapgs
        iretq

    3:  POP_REGISTERS
        pop rax
        mov rcx, [rsp + 40]
        mov gs:[{user_stack}], rcx
        mov rcx, [rsp + 16]
        mov r11, [rsp + 32]
        mov rsp, gs:[{user_root}]
        test rsp, rsp
        jz 2f
        mov cr3, rsp
    2:  verw word ptr [rip + entry_data_selector]
        mov rsp, gs:[{user_stack}]
        swapgs
        sysretq

    fill_return_stack:
        FILL_RETURN_STACK
        ret

    enter_user:
        mov rsp, rdi
        jmp return_to_user

    .section .entry.data, "aw"
    .balign 8
    entry_data_selector:
        .quad {data}
    .section .data.rel.ro, "aw"
    .balign 8
    exception_table:
        .irp number, 0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31
        .quad exception_\number
        .endr
    device_table:
        .set device_count, 0
        .irp number, 32,33,34,35,36,37,38,39,40,41,42,254,255
        .quad exception_\number
        .set device_count, device_count + 1
        .endr
        /* Fehlt hier einer, landen alle danach beim falschen. */
        .if device_count - {devices}
        .error "device_table passt nicht zu DEVICES"
        .endif
    .text
    "#,
    devices = const DEVICES.len(),
    handler = sym handle,
    smap = sym SMAP,
    ibrs = sym IBRS_ON_ENTRY,
    forget = sym FORGET_ON_ENTRY,
    outside = const offset_of!(Core, speculation),
    kernel_root = const offset_of!(Core, kernel_root),
    user_root = const offset_of!(Core, user_root),
    kernel_stack = const offset_of!(Core, kernel_stack),
    user_stack = const offset_of!(Core, user_stack),
    entry_top = const offset_of!(Core, entry_top),
    segments = const offset_of!(Core, segments),
    user_data = const USER_DATA,
    user_code = const USER_CODE,
    user_code_32 = const USER_CODE_32,
    data = const DATA,
    syscall = const SYSCALL,
);

extern "C" {
    /// Damit nach einem Wechsel kein Rücksprung mehr aus dem vorigen Programm übrig ist
    pub fn fill_return_stack();
    static exception_table: [u64; 32];
    static device_table: [u64; DEVICES.len()];
    static stack_guard: u8;
    static kernel_start: u8;
}

/// Zufällige Startadresse. Nur für Fehlermeldungen des Kernels, nie für Programme.
pub fn kernel_base() -> u64 {
    addr_of!(kernel_start) as u64
}
extern "sysv64" {
    fn syscall_entry();
    fn syscall_entry_32();
    fn enter_user(frame: *const Frame) -> !;
}

/// # Safety
/// Nur einmal beim Start aufrufen, Interrupts müssen aus sein.
pub unsafe fn init() {
    init_gates();
    init_core(addr_of_mut!(FIRST), 0);
}

/// Bereitet den Speicher eines weiteren Kerns vor. Danach ruft er selbst `init_core` auf.
///
/// # Safety
/// `core` ist leer, auch in den Tabellen der Programme zu sehen und bleibt für immer.
pub unsafe fn prepare_core(core: *mut Core) {
    // Nicht über den Stapel, dafür ist er zu groß. Bis auf diese Werte ist alles 0.
    addr_of_mut!((*core).segments).write(SEGMENTS);
    addr_of_mut!((*core).task).write(TASK_STATE);
    addr_of_mut!((*core).lazy).write(AtomicBool::new(true));
}

/// Einmal auf jedem Kern
///
/// # Safety
/// `core` gehört nur ihm, Interrupts müssen aus sein.
pub unsafe fn init_core(core: *mut Core, index: usize) {
    let mut tops = [0u64; 7];
    for (i, top) in tops.iter_mut().enumerate().take(EMERGENCY.len()) {
        *top = addr_of!((*core).stacks[i]) as u64 + EMERGENCY_STACK as u64;
    }
    let entry = addr_of!((*core).entry_stack) as u64 + size_of::<EntryStack>() as u64;
    (*core).entry_top.store(entry, Ordering::Relaxed);
    (*core).index.store(index as u32, Ordering::Relaxed);
    let task = &mut *addr_of_mut!((*core).task);
    task.emergency_stacks = tops;
    task.privilege_stacks = [entry, 0, 0];

    let base = addr_of!((*core).task) as u64;
    let limit = size_of::<TaskState>() as u64 - 1;
    let segments = &mut *addr_of_mut!((*core).segments);
    segments[8] = limit | (base & 0xff_ffff) << 16 | 0x89 << 40 | (base >> 24 & 0xff) << 56;
    segments[9] = base >> 32;
    let pointer = TablePointer {
        limit: size_of::<[u64; 11]>() as u16 - 1,
        base: segments.as_ptr() as u64,
    };
    asm!(
        "lgdt [{pointer}]",
        "push {code}",
        "lea {scratch}, [rip + 2f]",
        "push {scratch}",
        "retfq",
        "2:",
        "mov ds, {data:x}",
        "mov es, {data:x}",
        "mov ss, {data:x}",
        "mov fs, {zero:x}",
        "mov gs, {zero:x}",
        "lldt {zero:x}",
        "ltr {task:x}",
        pointer = in(reg) &pointer,
        code = in(reg) u64::from(CODE),
        scratch = out(reg) _,
        data = in(reg) DATA,
        zero = in(reg) 0u16,
        task = in(reg) TASK,
    );
    write_msr(GS_BASE, core as u64); // erst jetzt, das Laden von gs hat die Adresse gelöscht
    CORES[index].store(core, Ordering::Release);
    let pointer = TablePointer { limit: size_of::<[Gate; 256]>() as u16 - 1, base: addr_of!(GATES) as u64 };
    asm!("lidt [{}]", in(reg) &pointer, options(readonly, nostack, preserves_flags));
}

unsafe fn init_gates() {
    let gates = &mut *addr_of_mut!(GATES);
    let exceptions = (*addr_of!(exception_table)).iter().enumerate();
    let devices = DEVICES.iter().copied().zip(&*addr_of!(device_table));
    for (vector, &target) in exceptions.chain(devices) {
        let stack = EMERGENCY.iter().position(|&v| v == vector).map_or(0, |i| i as u8 + 1);
        gates[vector] = Gate {
            low: target as u16,
            selector: CODE,
            stack,
            // Vorhanden, Interrupts dabei aus. Nur `int3` und `int 29h` dürfen Programme
            // selbst auslösen.
            kind: if vector == BREAKPOINT || vector == FAST_FAIL { 0xee } else { 0x8e },
            middle: (target >> 16) as u16,
            high: (target >> 32) as u32,
            reserved: 0,
        };
    }
    let fallback = gates[UNEXPECTED];
    gates[32..].iter_mut().filter(|gate| gate.kind == 0).for_each(|gate| *gate = fallback);
}

/// # Safety
/// Nur aus `cpu::init`.
pub unsafe fn enable_syscalls() {
    // Diese Flags löscht die CPU beim Einstieg: TF, IF, DF, IOPL, NT, RF, AC.
    const CLEARED: u64 = 0x5_7700;
    let segments = u64::from(USER_DATA - 8) << 48 | u64::from(CODE) << 32;
    write_msr(0xc000_0081, segments);
    write_msr(0xc000_0082, syscall_entry as *const () as u64);
    // Niemals 0: Auf AMD liefe der Kernel sonst an Adresse 0 weiter, mit dem Stapel des Programms.
    write_msr(0xc000_0083, syscall_entry_32 as *const () as u64);
    write_msr(0xc000_0084, CLEARED);
    write_msr(0x174, 0); // `sysenter` löst einen Fehler aus
}

/// Bereitet die CPU auf ein anderes Programm vor.
///
/// # Safety
/// Nur beim Threadwechsel mit ausgeschalteten Interrupts. Die Tabellen müssen gültig
/// bleiben, solange der Thread lebt.
pub unsafe fn switch_program(roots: Roots, stack_top: u64, thread_block: u64, block_32: Option<u32>) {
    let core = core(this_core());
    core.set_lazy(false);
    set_roots(roots);
    core.kernel_stack.store(stack_top, Ordering::Relaxed);
    asm!(
        "mov ds, {data:x}",
        "mov es, {data:x}",
        "mov fs, {zero:x}",
        "mov gs, {zero:x}",
        data = in(reg) USER_DATA,
        zero = in(reg) 0u16,
        options(nostack, preserves_flags)
    );
    let base = u64::from(block_32.unwrap_or(0));
    let segments = addr_of!(core.segments).cast_mut().cast::<u64>();
    // Oben in der Länge steht wie bei Windows die Nummer des Kerns, ein Programm liest sie mit `lsl`.
    let number = u64::from(core.index.load(Ordering::Relaxed)) << 14;
    let segment = BLOCK_SEGMENT | number & 0xffff | (number >> 16) << 48;
    segments.add(usize::from(USER_BLOCK) / 8).write_volatile(segment | (base & 0xff_ffff) << 16 | (base >> 24) << 56);
    if block_32.is_some() {
        asm!("mov fs, {:x}", in(reg) USER_BLOCK, options(nostack, preserves_flags));
    }
    write_msr(0xc000_0100, base); // FS
    // Das Laden von gs oben hat unsere Adresse gelöscht. Im Programm zeigt es wie bei Windows auf den TEB.
    write_msr(GS_BASE, addr_of!(*core) as u64);
    write_msr(OTHER_GS_BASE, thread_block);
}

/// # Safety
/// Wie `switch_program`.
pub unsafe fn set_roots(roots: Roots) {
    let (split, core) = (roots.user != 0, core(this_core()));
    core.kernel_root.store(if split { roots.kernel } else { 0 }, Ordering::Relaxed);
    core.user_root.store(roots.user, Ordering::Relaxed);
    // Vor dem Umschalten: Wer die Tabellen danach ändert, muss uns Bescheid geben, siehe `tlb`.
    core.leaving.store(core.active(), Ordering::SeqCst);
    core.active.store(roots.kernel, Ordering::SeqCst);
    let current: u64;
    asm!("mov {}, cr3", out(reg) current, options(nomem, nostack));
    if current != roots.kernel {
        asm!("mov cr3, {}", in(reg) roots.kernel, options(nostack));
    }
    core.leaving.store(0, Ordering::Release);
}

/// Startet ein Programm mit genau diesen Registern, sonst sind alle 0. Der bisherige
/// Inhalt des Kernel-Stapels ist danach verloren.
///
/// # Safety
/// Interrupts aus, `rip` und `rsp` unterhalb von `user::END`, mit `is_32` unter 4 GiB.
pub unsafe fn start_user(rip: u64, rsp: u64, [rcx, rdx, r8]: [u64; 3], is_32: bool) -> ! {
    let frame = Frame {
        r15: 0, r14: 0, r13: 0, r12: 0, r11: 0, r10: 0, r9: 0, r8, rdi: 0, rsi: 0, rbp: 0,
        rbx: 0, rdx, rcx, rax: 0, vector: 0, error: 0,
        rip,
        cs: if is_32 { USER_CODE_32 } else { USER_CODE }.into(),
        flags: 0x202, // Interrupts an
        rsp,
        ss: USER_DATA.into(),
    };
    enter_user(&frame)
}

pub static UNEXPECTED_COUNT: AtomicU64 = AtomicU64::new(0);
static BREAKPOINTS: AtomicU64 = AtomicU64::new(0);

/// Löst einen harmlosen Haltepunkt aus und kehrt zurück.
pub fn breakpoint() {
    unsafe { asm!("int3") };
}
pub fn breakpoints() -> u64 {
    BREAKPOINTS.load(Ordering::Relaxed)
}

extern "sysv64" fn handle(frame: &mut Frame) {
    let from_user = frame.cs & 3 != 0;
    #[cfg(feature = "selftest")]
    check_entry(from_user);
    match frame.vector as usize {
        // Erst bestätigen: Danach läuft womöglich ein anderer Thread weiter.
        TIMER => {
            apic::end_of_interrupt();
            scheduler::tick();
        }
        KEYBOARD | MOUSE => {
            keyboard::collect();
            apic::end_of_interrupt();
            keyboard::INPUT.signal();
        }
        DISK => {
            apic::end_of_interrupt();
            virtio::interrupt();
        }
        USB => {
            apic::end_of_interrupt();
            usb::interrupt();
        }
        NETWORK => {
            apic::end_of_interrupt();
            network::interrupt();
        }
        SOUND => {
            apic::end_of_interrupt();
            sound::interrupt();
        }
        TABLES => {
            tlb::serve();
            apic::end_of_interrupt();
        }
        RESCHEDULE => {
            apic::end_of_interrupt();
            scheduler::tick();
        }
        GRAPHICS => {
            apic::end_of_interrupt();
            virtio::gpu::interrupt();
        }
        SPURIOUS => {}
        UNEXPECTED => {
            // Ohne Bestätigung kämen auch die erwarteten Interrupts nicht mehr durch.
            apic::end_of_interrupt();
            UNEXPECTED_COUNT.fetch_add(1, Ordering::Relaxed);
        }
        SYSCALL => syscall::dispatch(frame),
        _ => exception(frame, from_user),
    }
    if from_user {
        process::before_return(Some(frame));
    }
}

/// Prüft bei jedem Eintritt, dass das Programm nichts am Zustand des Kernels ändern
/// konnte und mit den richtigen Tabellen lief.
#[cfg(feature = "selftest")]
fn check_entry(from_user: bool) {
    let flags: u64;
    unsafe { asm!("pushfq", "pop {}", out(reg) flags) };
    let smap = SMAP.load(Ordering::Relaxed);
    assert!(flags & 0x4600 == 0 && !(smap && flags & 0x4_0000 != 0), "Flags {flags:x} im Kernel");
    let core = core(this_core());
    let roots = (core.kernel_root.load(Ordering::Relaxed), core.user_root.load(Ordering::Relaxed));
    let split = roots.0 != 0 && roots.1 != 0 && roots.0 != roots.1;
    assert!(!from_user || split == crate::cpu::isolate_kernel(), "Tabellen nicht getrennt");
}

fn exception(frame: &mut Frame, from_user: bool) {
    let address: u64;
    unsafe { asm!("mov {}, cr2", out(reg) address, options(nomem, nostack)) };
    if from_user {
        if let Some(mut status) = user_error(frame) {
            let mut cause = Status::SUCCESS;
            // Vorhanden, aber zum Schreiben oder Ausführen gesperrt
            if frame.vector == PAGE_FAULT && frame.error & 1 != 0 && frame.error & 0b1_0010 != 0 && address < user::END {
                unsafe { asm!("sti", options(nostack)) };
                if process::turn(address, frame.rip, frame.error & 2 != 0) {
                    return;
                }
            }
            // Fehlt nur eine Seite einer eingeblendeten Datei?
            if frame.vector == PAGE_FAULT && frame.error & 1 == 0 && address < user::END {
                unsafe { asm!("sti", options(nostack)) };
                match process::load(address, frame.error & 2 != 0) {
                    Ok(true) | Err(Status::PROCESS_IS_TERMINATING) => return,
                    Ok(false) => {}
                    Err(error @ (Status::GUARD_PAGE_VIOLATION | Status::STACK_OVERFLOW)) => status = error,
                    Err(error) => (status, cause) = (Status::IN_PAGE_ERROR, error),
                }
            }
            if !process::report(status, frame, address, cause) {
                process::crashed(status, frame, address);
            }
            return;
        }
    } else if frame.vector == BREAKPOINT as u64 {
        BREAKPOINTS.fetch_add(1, Ordering::Relaxed);
        return;
    } else if frame.vector == PAGE_FAULT {
        if let Some(next) = user::recover(frame.rip, address) {
            frame.rip = next;
            return;
        }
    }
    stop_if_crashing();

    let guard = addr_of!(stack_guard) as u64;
    let base = kernel_base();
    let overflow = ((guard..guard + 4096).contains(&address) || stacks::contains(address))
        && (frame.vector == PAGE_FAULT || frame.vector == DOUBLE_FAULT as u64);
    let reason = if overflow { "Stapel übergelaufen" } else { name(frame.vector) };
    let detail = match frame.vector {
        PAGE_FAULT if address < 4096 => "Zugriff über einen Nullzeiger",
        PAGE_FAULT if frame.error & 1 == 0 => "Speicher nicht vorhanden",
        PAGE_FAULT if address < user::END && frame.error & 16 != 0 => "Programmcode im Kernel",
        PAGE_FAULT if address < user::END => "Ungeprüfter Zugriff auf Programmspeicher",
        PAGE_FAULT if frame.error & 16 != 0 => "Ausführen verboten",
        PAGE_FAULT if frame.error & 2 != 0 => "Schreiben verboten",
        PAGE_FAULT => "Lesen verboten",
        _ => "-",
    };
    console::crash(format_args!(
        "KERNEL-FEHLER: {reason}\n\nGrund: {detail}\nNummer: {}, Code: {:x}\n\
         Stelle: {:016x} (Kernel ab {:016x})\nAdresse: {address:016x}\nStapel: {:016x}\n\n\
         RAX {:016x}  RBX {:016x}\nRCX {:016x}  RDX {:016x}\nRSI {:016x}  RDI {:016x}\n\
         RBP {:016x}  FLAGS {:x}\n\nSystem angehalten.\n",
        frame.vector, frame.error, frame.rip, base, frame.rsp, frame.rax, frame.rbx, frame.rcx,
        frame.rdx, frame.rsi, frame.rdi, frame.rbp, frame.flags,
    ));
    halt()
}

/// Fehler eines Programms als NT-Status. `None` bei Problemen mit der Hardware, die den
/// ganzen PC betreffen.
fn user_error(frame: &Frame) -> Option<Status> {
    Some(match frame.vector as usize {
        NMI | DOUBLE_FAULT | MACHINE_CHECK => return None,
        0 => Status::INTEGER_DIVIDE_BY_ZERO,
        DEBUG => Status::SINGLE_STEP,
        BREAKPOINT => Status::BREAKPOINT,
        FAST_FAIL => Status::STACK_BUFFER_OVERRUN,
        4 => Status::INTEGER_OVERFLOW,
        6 => Status::ILLEGAL_INSTRUCTION,
        13 if is_privileged(frame.rip) => Status::PRIVILEGED_INSTRUCTION,
        16 | 19 => Status::FLOAT_ERROR,
        17 => Status::DATATYPE_MISALIGNMENT,
        _ => Status::ACCESS_VIOLATION,
    })
}

/// War es ein Befehl, den nur der Kernel benutzen darf? Nur für die Meldung, verhindert
/// hat ihn schon die CPU.
fn is_privileged(rip: u64) -> bool {
    let byte = |offset: u64| user::read::<u8>(rip.wrapping_add(offset)).unwrap_or(0);
    match byte(0) {
        0x6c..=0x6f | 0xe4..=0xe7 | 0xec..=0xef | 0xf4 | 0xfa | 0xfb => true,
        0x0f => matches!(byte(1), 0x00 | 0x01 | 0x06 | 0x08 | 0x09 | 0x20..=0x23 | 0x30 | 0x32
            | 0x33 | 0x35),
        _ => false,
    }
}

/// Hält sofort an, wenn schon ein Fehler gemeldet wird. Verhindert Endlosschleifen. Sonst halten alle anderen Kerne an.
pub fn stop_if_crashing() {
    static CRASHING: AtomicBool = AtomicBool::new(false);
    if CRASHING.swap(true, Ordering::SeqCst) {
        halt()
    }
    if core_count() > 1 {
        apic::stop_others();
    }
}

fn name(vector: u64) -> &'static str {
    match vector {
        0 => "Division durch null",
        1 => "Debug-Ausnahme",
        2 => "Nicht maskierbarer Interrupt",
        4 => "Überlauf",
        5 => "Bereich überschritten",
        6 => "Ungültiger Befehl",
        7 => "Gleitkommaeinheit nicht verfügbar",
        8 => "Doppelfehler",
        10 => "Ungültiger Task-Status",
        11 => "Segment nicht vorhanden",
        12 => "Stapelfehler",
        13 => "Schutzverletzung",
        14 => "Seitenfehler",
        16 | 19 => "Gleitkommafehler",
        17 => "Falsche Ausrichtung",
        18 => "Hardwarefehler",
        21 => "Verletzung des Kontrollflusses",
        _ => "Unbekannte Ausnahme",
    }
}
