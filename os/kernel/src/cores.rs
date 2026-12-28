// SPDX-License-Identifier: GPL-2.0-or-later
//! Startet die übrigen Kerne der CPU.
//!
//! Nach dem Einschalten läuft nur einer. Die anderen warten auf ein Zeichen und beginnen dann wie eine CPU von 1978, mit
//! 16 Bit und unter 1 MiB. Ein kurzes Stück Code bringt sie von dort direkt zu 64 Bit und in den Kernel.
use crate::{acpi::Hardware, apic, cpu, interrupts::{self, Core, MAX_CORES}, memory::{self, frames, paging, pointer, PAGE},
    port, println, random, scheduler, time};
use core::{arch::{global_asm, x86_64::{__cpuid, __cpuid_count, _mm_lfence, _rdtsc}}, mem::size_of,
    sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, AtomicUsize, Ordering::{Acquire, Relaxed, Release, SeqCst}}};

global_asm!(
    ".section .rodata",
    ".global core_code, core_code_end, core_far, core_table, core_values",
    ".code16",
    "core_code:",
    "cli",
    "cld",
    "mov ax, cs",
    "mov ds, ax",
    ".byte 0x66, 0x0f, 0x01, 0x16", // lgdt mit 32 Bit
    ".word core_table - core_code",
    "mov eax, 0x20", // PAE
    "mov cr4, eax",
    ".byte 0x66, 0xa1", // eax = Seitentabelle
    ".word core_values - core_code",
    "mov cr3, eax",
    "mov ecx, 0xc0000080",
    ".byte 0x66, 0xa1", // eax = EFER
    ".word core_values - core_code + 4",
    "xor edx, edx",
    "wrmsr",
    "mov eax, 0x80010033", // Seiten, Schreibschutz und geschützter Modus auf einmal
    "mov cr0, eax",
    ".byte 0x66, 0xea",
    "core_far:",
    ".long 0", // Adresse von 2:, trägt `write_code` ein
    ".word 8",
    ".balign 8",
    "core_values:",
    ".long 0, 0",
    ".quad 0, 0, 0", // Stapel, Einsprung, Nummer
    "core_segments:",
    ".quad 0, 0x00af9b000000ffff",
    "core_table:",
    ".word 15",
    ".long 0",
    ".code64",
    ".balign 8",
    ".global core_long",
    "core_long:",
    "xor eax, eax",
    "mov ss, ax",
    "mov ds, ax",
    "mov es, ax",
    "mov rsp, [rip + core_values + 8]",
    "mov rdi, [rip + core_values + 24]",
    "xor ebp, ebp",
    "call [rip + core_values + 16]",
    "ud2",
    ".global core_segments",
    "core_code_end:",
    ".text",
);
extern "C" {
    static core_code: u8;
    static core_code_end: u8;
    static core_far: u8;
    static core_table: u8;
    static core_values: u8;
    static core_segments: u8;
    static core_long: u8;
}

/// Hier liegen die Daten der weiteren Kerne: im selben obersten Eintrag wie der Kernel, aber weit unter ihm.
const AREAS: u64 = 0xffff_ff80_0000_0000;
const AREA: u64 = 128 * 1024;
const _: () = assert!(size_of::<Core>() as u64 + PAGE <= AREA);
const AREA_PAGES: u64 = (size_of::<Core>() as u64).div_ceil(PAGE);

/// So viel ist davon auch zu sehen, während ein Programm läuft.
#[cfg(feature = "selftest")]
pub fn entry_bytes() -> u64 {
    (interrupts::core_count() as u64 - 1) * AREA_PAGES * PAGE
}

/// Der Kern, der gerade startet, ist so weit gekommen.
static STAGE: AtomicUsize = AtomicUsize::new(0);
const RUNNING: usize = 1;
const COMPARE: usize = 2;
const READY: usize = 3;
const REJECTED: usize = 4;
static NEW_CORE: AtomicU64 = AtomicU64::new(0);
/// Kerne, die es gibt, aber nicht benutzt werden: weil ihr Nachbar schon läuft
static SPARED: AtomicU32 = AtomicU32::new(0);

/// Wie viele Bits der Kennung die Threads eines Kerns unterscheiden
fn thread_bits() -> u32 {
    let last = __cpuid(0).eax;
    if last >= 11 && __cpuid_count(11, 0).ebx & 0xffff != 0 {
        return __cpuid_count(11, 0).eax & 31;
    }
    let shared = (__cpuid(1).ebx >> 16 & 255).max(1);
    let cores = if last >= 4 { (__cpuid_count(4, 0).eax >> 26) + 1 } else { 1 };
    if __cpuid(1).edx & 1 << 28 == 0 { 0 } else { (shared / cores).max(1).next_power_of_two().ilog2() }
}

/// Teilen sich zwei, die mitmachen, einen Kern?
static SHARED: AtomicBool = AtomicBool::new(false);
pub fn are_shared() -> bool {
    SHARED.load(Relaxed)
}

/// Startet alle Kerne, die es gibt und die sicher sind. Braucht laufende Threads.
pub fn start(hardware: &Hardware) {
    let me = apic::id();
    // Auf manchen CPUs liest ein Thread Reste aus den Puffern des anderen, der denselben Kern benutzt. Dort bleibt der zweite aus.
    let shift = if cpu::siblings_leak() { thread_bits() } else { 0 };
    let mut chosen = alloc::vec![me];
    for &id in &hardware.cores {
        if id == me || chosen.contains(&id) {
            continue;
        }
        if chosen.iter().any(|&other| other >> shift == id >> shift) {
            SPARED.fetch_add(1, Relaxed);
        } else if chosen.len() < MAX_CORES && (id < 255 || apic::is_modern()) {
            chosen.push(id);
        }
    }
    let bits = thread_bits();
    SHARED.store(chosen.iter().enumerate().any(|(i, one)| chosen[..i].iter().any(|other| one >> bits == other >> bits)), Relaxed);
    let Some(low) = memory::low_pages().filter(|_| chosen.len() > 1) else {
        return report(chosen.len());
    };
    unsafe { write_code(low) };
    for &id in &chosen[1..] {
        apic::reset(id);
    }
    scheduler::sleep_until(time::now() + 10 * time::MILLISECOND);
    let first = AREAS + random::below(1 << 20) * AREA * 2;
    for &id in &chosen[1..] {
        let index = interrupts::core_count();
        let Some((area, stack)) = unsafe { new_area(first + index as u64 * AREA) }.zip(scheduler::prepare_core(index)) else {
            println!("Für weitere Kerne fehlt Speicher");
            break;
        };
        if !unsafe { start_one(low, id, index, area, stack) } {
            // Sein Speicher und seine Nummer bleiben vergeben, er könnte sie sonst doch noch benutzen. Weitere kommen dann nicht.
            println!("Kern {id} startet nicht");
            apic::reset(id);
            break;
        }
    }
    // Wer jetzt noch käme, hält sofort an.
    unsafe { value(low, 2).write_volatile(late as *const () as u64) };
    report(chosen.len());
}
fn report(found: usize) {
    println!("CPU-Kerne: {} von {}", interrupts::core_count(), found + SPARED.load(Relaxed) as usize);
    if SPARED.load(Relaxed) > 0 {
        println!("Der zweite Thread je Kern bleibt aus: Auf dieser CPU könnte er den ersten belauschen.");
    }
}

unsafe fn new_area(address: u64) -> Option<*mut Core> {
    for at in (address..).step_by(PAGE as usize).take(AREA_PAGES as usize) {
        if !paging::map_entry_page(at, frames::allocate(0)?) {
            return None;
        }
    }
    interrupts::prepare_core(address as *mut Core);
    Some(address as *mut Core)
}

/// Adresse, unter der der Code unter 1 MiB zum Schreiben eingeblendet ist
static CODE: AtomicU64 = AtomicU64::new(0);
/// 0: Tabelle und EFER, dann Stapel, Einsprung und Nummer
unsafe fn value(_low: u64, index: usize) -> *mut u64 {
    let at = &raw const core_values as usize - &raw const core_code as usize;
    ((CODE.load(Relaxed) as usize + at) as *mut u64).add(index)
}

/// Legt den Code und eigene Tabellen unter 1 MiB ab: eine Seite für den Code, vier für Tabellen.
unsafe fn write_code(low: u64) {
    let code = paging::map(low, memory::LOW_PAGES * PAGE, paging::Access::Write);
    code.write_bytes(0, (memory::LOW_PAGES * PAGE) as usize);
    let start = &raw const core_code;
    let length = &raw const core_code_end as usize - start as usize;
    assert!(length < PAGE as usize);
    code.copy_from_nonoverlapping(start, length);
    let place = |symbol: *const u8| symbol as usize - start as usize;
    let put = |at: usize, value: u32| code.add(at).cast::<u32>().write_unaligned(value);
    put(place(&raw const core_far), low as u32 + place(&raw const core_long) as u32);
    put(place(&raw const core_table) + 2, low as u32 + place(&raw const core_segments) as u32);

    // Der Kernel wie immer, dazu nur diese eine Seite an ihrer echten Adresse, und nur zum Ausführen
    let table = |i: u64| code.add((i * PAGE) as usize).cast::<u64>();
    let root = pointer(paging::kernel_roots().kernel).cast::<u64>();
    table(1).add(256).copy_from_nonoverlapping(root.add(256), 256);
    for (level, index) in [(1, 0), (2, 0), (3, 0)] {
        table(level).add(index).write(low + (level + 1) * PAGE | 1);
    }
    table(4).add((low / PAGE) as usize).write(low | 1);
    CODE.store(code as u64, Relaxed);
    // SCE, LME und NXE. Ohne das letzte gälten die Einträge des Kernels als falsch.
    value(low, 0).write_volatile(low + PAGE | 0x901 << 32);
}

unsafe fn start_one(low: u64, id: u32, index: usize, area: *mut Core, stack: u64) -> bool {
    STAGE.store(0, SeqCst);
    NEW_CORE.store(area as u64, Relaxed);
    for (at, new) in [(1, stack), (2, core_main as *const () as u64), (3, index as u64)] {
        value(low, at).write_volatile(new);
    }
    core::sync::atomic::fence(SeqCst);
    let wait = |stage: usize, limit: u64| {
        let end = time::now() + limit * time::MILLISECOND;
        while STAGE.load(Acquire) < stage && time::now() < end {
            core::hint::spin_loop();
        }
        STAGE.load(Acquire) >= stage
    };
    // Manche brauchen das Zeichen zweimal.
    apic::wake(id, low);
    if !wait(RUNNING, 1) {
        apic::wake(id, low);
    }
    if !wait(RUNNING, 1000) {
        value(low, 2).write_volatile(late as *const () as u64);
        return false;
    }
    if !compare_clocks() || !wait(READY, 1000) || STAGE.load(Acquire) == REJECTED {
        return false;
    }
    interrupts::add_core();
    // Er wartet darauf, damit er sich nicht schon einmischt, während ihn noch niemand kennt.
    scheduler::open_core(index);
    true
}
extern "sysv64" fn late() -> ! {
    crate::halt()
}

/// Erster Schritt eines neuen Kerns im Kernel
extern "sysv64" fn core_main(index: usize) -> ! {
    unsafe {
        paging::init_core();
        interrupts::init_core(NEW_CORE.load(Relaxed) as *mut Core, index);
        cpu::init_core();
        apic::init_core();
        STAGE.store(RUNNING, Release);
        let fits = follow_clock();
        STAGE.store(if fits { READY } else { REJECTED }, Release);
        if !fits {
            crate::halt()
        }
    }
    scheduler::run_core(index)
}

/// Ein Austausch der Uhrzeit zwischen zwei Kernen: Runde des ersten, Antwort des neuen und seine Zeit
static ASK: AtomicU64 = AtomicU64::new(0);
static ANSWER: AtomicU64 = AtomicU64::new(0);
static ANSWER_TIME: AtomicU64 = AtomicU64::new(0);
/// Um so viele Takte geht der neue Kern vor, und wie genau das gemessen ist
static AHEAD: AtomicI64 = AtomicI64::new(0);
const CLOCK_ROUNDS: u64 = 100;
const CLOCK_TRIES: u64 = 4;

fn cycles() -> u64 {
    unsafe {
        _mm_lfence();
        let now = _rdtsc();
        _mm_lfence();
        now
    }
}
/// `now()` zählt die Takte des Kerns, auf dem es gerade läuft. Gingen die verschieden, liefe die Zeit rückwärts, wenn ein Thread
/// den Kern wechselt. Gemessen wird, wann der neue zwischen Frage und Antwort war. Liegt er außerhalb, stellt er sich um.
fn compare_clocks() -> bool {
    // Ohne auf die Uhr zu sehen, das würde die Messung verfälschen. Es sind mindestens einige Zehntelsekunden.
    const PATIENCE: u32 = 1 << 26;
    let answered = |id: u64| (0..PATIENCE).any(|_| {
        core::hint::spin_loop();
        ANSWER.load(Acquire) == id
    });
    STAGE.store(COMPARE, Release);
    for number in 0..CLOCK_TRIES {
        let (mut low, mut high) = (i64::MIN, i64::MAX);
        for round in 1..=CLOCK_ROUNDS {
            let id = number * (CLOCK_ROUNDS + 1) + round;
            let before = cycles();
            ASK.store(id, Release);
            if !answered(id) {
                return false;
            }
            let after = cycles();
            let theirs = ANSWER_TIME.load(Relaxed);
            low = low.max(theirs.wrapping_sub(after) as i64);
            high = high.min(theirs.wrapping_sub(before) as i64);
        }
        // Der wahre Unterschied liegt dazwischen. Ist 0 möglich, passt es.
        AHEAD.store(if low <= 0 && high >= 0 { 0 } else { low / 2 + high / 2 }, Relaxed);
        let id = (number + 1) * (CLOCK_ROUNDS + 1);
        ASK.store(id, Release);
        if !answered(id) {
            return false;
        }
    }
    ASK.store(0, Release);
    true
}
unsafe fn follow_clock() -> bool {
    while STAGE.load(Acquire) != COMPARE {
        core::hint::spin_loop();
    }
    let mut next = 1;
    while next <= CLOCK_TRIES * (CLOCK_ROUNDS + 1) {
        while ASK.load(Acquire) != next {
            core::hint::spin_loop();
        }
        if next % (CLOCK_ROUNDS + 1) == 0 {
            match AHEAD.load(Relaxed) {
                0 => {}
                ahead => port::write_msr(0x10, cycles().wrapping_sub(ahead as u64)),
            }
        } else {
            ANSWER_TIME.store(cycles(), Relaxed);
        }
        ANSWER.store(next, Release);
        next += 1;
    }
    while ASK.load(Acquire) != 0 {
        core::hint::spin_loop();
    }
    ANSWER.store(0, Relaxed);
    AHEAD.load(Relaxed) == 0
}
