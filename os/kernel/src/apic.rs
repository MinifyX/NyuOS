// SPDX-License-Identifier: GPL-2.0-or-later
//! Interrupt-Controller: lokaler APIC (Zeitgeber der CPU) und I/O-APIC (Geräte).
use crate::{acpi::Hardware, interrupts::{KEYBOARD, MOUSE, OLD_CONTROLLER, SPURIOUS, TIMER},
    memory::paging::{map, Access}, port, println};
use crate::interrupts::{self, MAX_CORES};
use core::sync::atomic::{fence, AtomicU32, AtomicU64, Ordering};

const ID: u32 = 0x20;
const VERSION: u32 = 0x30;
const PRIORITY: u32 = 0x80;
const END: u32 = 0xb0;
const SPURIOUS_VECTOR: u32 = 0xf0;
const TIMER_MODE: u32 = 0x320;
const TIMER_START: u32 = 0x380;
const TIMER_NOW: u32 = 0x390;
const TIMER_DIVIDE: u32 = 0x3e0;

const REQUEST_LOW: u32 = 0x300;
const REQUEST_HIGH: u32 = 0x310;

/// Adresse der Register, 0 = neuere Variante x2APIC über CPU-Register.
static LOCAL: AtomicU64 = AtomicU64::new(0);

fn write(register: u32, value: u32) {
    match LOCAL.load(Ordering::Relaxed) {
        0 => unsafe { port::write_msr(0x800 + (register >> 4), value.into()) },
        base => unsafe { ((base + u64::from(register)) as *mut u32).write_volatile(value) },
    }
}
fn read(register: u32) -> u32 {
    match LOCAL.load(Ordering::Relaxed) {
        0 => unsafe { port::read_msr(0x800 + (register >> 4)) as u32 },
        base => unsafe { ((base + u64::from(register)) as *const u32).read_volatile() },
    }
}

/// Der Teil, den jeder Kern für sich hat
unsafe fn init_local() {
    write(PRIORITY, 0);
    // Was die Firmware sonst noch angeschlossen hat, brauchen wir nicht. Ausgenommen sind
    // Meldungen an die Firmware selbst (2) und nicht maskierbare Interrupts (4).
    let entries = read(VERSION) >> 16 & 0xff;
    for (register, needed) in [(0x350, 3), (0x360, 3), (0x370, 3), (0x340, 4), (0x330, 5), (0x2f0, 6)] {
        if entries >= needed && !matches!(read(register) >> 8 & 7, 2 | 4) {
            write(register, read(register) | 1 << 16);
        }
    }
    write(SPURIOUS_VECTOR, 0x100 | SPURIOUS as u32);
    write(TIMER_DIVIDE, 0b1011); // Teiler 1
    write(TIMER_MODE, TIMER as u32); // einmalig auslösen
    IDS[interrupts::this_core()].store(id(), Ordering::Relaxed);
}
/// # Safety
/// Einmal auf jedem weiteren Kern, Interrupts müssen aus sein.
pub unsafe fn init_core() {
    let on = 1 << 11 | if is_modern() { 1 << 10 } else { 0 };
    port::write_msr(0x1b, port::read_msr(0x1b) | on);
    init_local();
}

/// # Safety
/// Nur einmal beim Start aufrufen, Interrupts müssen aus sein.
pub unsafe fn init(hardware: &Hardware) {
    // Alten Interrupt-Controller stumm schalten. Einzelne Störimpulse meldet er trotzdem,
    // deshalb weg von den Nummern der CPU-Ausnahmen.
    for (port, vector, wiring) in [(0x20, OLD_CONTROLLER, 4), (0xa0, OLD_CONTROLLER + 8, 2)] {
        port::write8(port, 0x11);
        for value in [vector as u8, wiring, 1, 0xff] {
            port::write8(port + 1, value);
        }
    }

    let base = port::read_msr(0x1b);
    port::write_msr(0x1b, base | 1 << 11);
    let modern = base & 1 << 10 != 0;
    if !modern {
        let address = map(base & 0x000f_ffff_ffff_f000, 4096, Access::Device) as u64;
        LOCAL.store(address, Ordering::Relaxed);
    }
    init_local();
    let devices = [(&hardware.keyboard, KEYBOARD), (&hardware.mouse, MOUSE)];
    let mut found = false;
    for &(address, first) in &hardware.io_apics {
        let io = map(address, 32, Access::Device).cast::<u32>();
        let set = |register: u32, value: u32| {
            io.write_volatile(register);
            io.add(4).write_volatile(value);
        };
        io.write_volatile(1);
        let lines = (io.add(4).read_volatile() >> 16 & 0xff) + 1;
        for line in 0..lines {
            set(0x10 + 2 * line, 1 << 16); // aus
        }
        for (device, vector) in devices {
            let line = device.number.wrapping_sub(first);
            if line < lines {
                found |= vector == KEYBOARD;
                set(0x11 + 2 * line, first_id() << 24);
                set(0x10 + 2 * line, vector as u32 | u32::from(device.active_low) << 13
                    | u32::from(device.level) << 15);
            }
        }
    }
    if !found {
        println!("Tastatur hängt an einem unbekannten Interrupt-Controller");
    }
}

/// Kennungen aller Kerne, die laufen oder gerade starten
static IDS: [AtomicU32; MAX_CORES] = [const { AtomicU32::new(0) }; MAX_CORES];
/// Der Kern vom Start. An ihn schicken alle Geräte ihre Interrupts.
pub fn first_id() -> u32 {
    IDS[0].load(Ordering::Relaxed)
}
/// Neuere Variante? Nur die kennt Kennungen ab 255.
pub fn is_modern() -> bool {
    LOCAL.load(Ordering::Relaxed) == 0
}

/// Interrupts müssen aus sein, bei der alten Variante sind es zwei Schritte.
fn request(target: u32, value: u32) {
    fence(Ordering::SeqCst);
    if is_modern() {
        unsafe {
            core::arch::asm!("mfence", "lfence", options(nostack, preserves_flags));
            port::write_msr(0x830, u64::from(target) << 32 | u64::from(value));
        }
        return;
    }
    let sent = || while read(REQUEST_LOW) & 1 << 12 != 0 {
        core::hint::spin_loop();
    };
    sent();
    write(REQUEST_HIGH, target << 24);
    write(REQUEST_LOW, value);
    sent();
}
fn request_safely(target: u32, value: u32) {
    let flags: u64;
    unsafe { core::arch::asm!("pushfq", "pop {}", "cli", out(reg) flags) };
    request(target, value);
    if flags & 0x200 != 0 {
        unsafe { core::arch::asm!("sti") };
    }
}
/// Löst auf einem anderen Kern einen Interrupt aus.
pub fn send(core: usize, vector: usize) {
    request(IDS[core].load(Ordering::Relaxed), 1 << 14 | vector as u32);
}
/// Hält alle anderen Kerne sofort an, auch wenn sie gerade keine Interrupts annehmen.
pub fn stop_others() {
    request(0, 3 << 18 | 1 << 14 | 4 << 8);
}
/// Bringt einen Kern in den Zustand nach dem Einschalten. Danach braucht er 10 ms.
pub fn reset(id: u32) {
    request_safely(id, 1 << 15 | 1 << 14 | 5 << 8);
    request_safely(id, 1 << 15 | 5 << 8);
}
/// Lässt ihn bei `start` loslaufen, einer ganzen Seite unter 1 MiB.
pub fn wake(id: u32, start: u64) {
    request_safely(id, 1 << 14 | 6 << 8 | (start >> 12) as u32);
}

/// Kennung dieses Kerns
pub fn id() -> u32 {
    match LOCAL.load(Ordering::Relaxed) {
        0 => read(ID),
        _ => read(ID) >> 24,
    }
}
pub fn end_of_interrupt() {
    write(END, 0);
}
pub fn start_timer(count: u32) {
    write(TIMER_START, count);
}
pub fn timer_count() -> u32 {
    read(TIMER_NOW)
}
