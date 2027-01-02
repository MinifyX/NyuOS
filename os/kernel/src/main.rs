// SPDX-License-Identifier: GPL-2.0-or-later
//! Einstieg des Kernels.
#![no_std]
#![no_main]

mod accounts;
mod alarm;
mod adapter;
mod authorities;
mod devices;
mod layouts;
mod agents;
mod acpi;
mod apic;
mod atoms;
mod care;
mod clipboard;
mod clock;
mod computer;
mod console;
mod cores;
mod cpu;
mod delivery;
mod desktop;
mod events;
mod fat;
mod firewall;
mod font;
mod hearing;
mod helper;
mod history;
mod input;
mod identity;
mod inspect;
mod intel;
mod interrupts;
mod job;
mod keyboard;
mod measure;
mod memory;
mod mouse;
mod network;
mod object;
mod packages;
mod pci;
mod pe;
mod pipe;
mod port;
mod power;
mod process;
mod pseudo;
mod random;
mod registers;
mod registry;
mod resource;
mod revocation;
mod rights;
mod rules;
mod scheduler;
mod screen;
mod security;
mod services;
#[cfg(feature = "selftest")]
mod selftest;
mod serial;
mod shares;
mod shell;
mod shield;
mod signature;
mod splash;
mod station;
mod sound;
mod sync;
mod syscall;
mod time;
mod times;
mod timer;
mod trace;
mod usb;
mod virtio;
mod watch;

extern crate alloc;

use alloc::boxed::Box;
use bootinfo::{BootInfo, DISK_PART, MAGIC};
use core::arch::{asm, global_asm};

// Damit cargo bei Änderungen am Linker-Skript neu baut.
const _: &[u8] = include_bytes!("../linker.ld");

// Eigener Stapel (siehe linker.ld), denn der von UEFI gehört uns nach dem Start nicht mehr.
global_asm!(
    ".text",
    ".global _start",
    "_start:",
    "cli",
    "cld",
    "lea rsp, [rip + stack_top]",
    "xor ebp, ebp",
    "call {main}",
    "ud2",
    main = sym kernel_main,
);

extern "sysv64" fn kernel_main(info: *const BootInfo) -> ! {
    unsafe { interrupts::init() };
    let (info, mut seed) = unsafe {
        let seed = core::ptr::replace(&raw mut (*info.cast_mut()).seed, [0; 4]);
        (*info, seed)
    };
    assert!(info.magic == MAGIC, "Startprogramm und Kernel passen nicht zusammen");
    random::init(&seed);
    unsafe { core::ptr::write_volatile(&mut seed, [0; 4]) };
    let fb = info.framebuffer;
    unsafe { console::init(fb, info.show_text != 0) };

    println!("NyuOS {}", env!("CARGO_PKG_VERSION"));
    println!();
    println!("Bildschirm: {} x {}", fb.width, fb.height);
    unsafe { memory::init(&info) };
    console::keep_log();
    #[cfg(feature = "selftest")]
    let force = selftest::force_protection();
    #[cfg(not(feature = "selftest"))]
    let force = false;
    unsafe { cpu::init(force) };
    memory::paging::init_isolation();
    println!("Freier Speicher: {} MiB", memory::frames::free_pages() / 256);

    #[cfg(feature = "selftest")]
    selftest::run();

    const RUNS: u32 = 1000;
    let time = measure::cycles(RUNS, interrupts::breakpoint);
    assert!(interrupts::breakpoints() == u64::from(RUNS), "Haltepunkte gingen verloren");
    println!("Ausnahme und zurück: {} Takte (Mittel {})", time.fastest, time.average);
    let time = measure::cycles(RUNS, || {
        let page = memory::frames::allocate(0).expect("Speicher voll");
        unsafe { memory::frames::free(page, 0) };
    });
    println!("Seite holen und zurück: {} Takte (Mittel {})", time.fastest, time.average);
    let time = measure::cycles(RUNS, || drop(core::hint::black_box(Box::new([0u8; 64]))));
    println!("64 Byte holen und zurück: {} Takte (Mittel {})", time.fastest, time.average);

    let hardware = unsafe { acpi::read(info.acpi) };
    unsafe { inspect::init(info.smbios, info.edid) };
    unsafe {
        apic::init(&hardware);
        time::init(hardware.timer_port, &info.time);
    }
    let keyboard = unsafe { keyboard::init() };
    println!("Tastatur: {}", if keyboard.is_some() { "bereit" } else { "nicht gefunden" });
    let mouse = keyboard.and_then(|()| unsafe { keyboard::init_mouse() });
    println!("Maus: {}", if mouse.is_some() { "bereit" } else { "nicht gefunden" });
    devices::old(keyboard.is_some(), mouse.is_some());
    scheduler::init();
    cores::start(&hardware);
    splash::run();
    power::init(hardware.power);
    usb::start();
    // Ein Laufwerk vom Startmedium geht vor. Was sich darauf ändert, ist nach dem Neustart weg.
    let loaded = (info.disk_size > 0).then(|| unsafe {
        let count = info.disk_size.div_ceil(DISK_PART) as usize;
        let list = memory::paging::map(info.disk, count as u64 * 8, memory::paging::Access::Read);
        let base = memory::paging::map_parts(core::slice::from_raw_parts(list.cast(), count), DISK_PART, info.disk_size);
        fat::Source::Ram(scheduler::Mutex::new(core::slice::from_raw_parts_mut(base, info.disk_size as usize)))
    });
    let mut disks = virtio::init().into_iter().map(|disk| disk.ok_or(nt::Status::IO_DEVICE_ERROR).and_then(fat::find_volumes));
    // C: kommt nur vom ersten Datenträger. Ist er kaputt, startet das System nicht mit einem anderen, der zufällig auch da ist.
    let first = if loaded.is_some() { None } else { disks.next() };
    let (system, more) = match (loaded, first) {
        (Some(loaded), _) => (Some(Ok(loaded)), alloc::vec::Vec::new()),
        (None, Some(Ok(mut found))) if !found.is_empty() => (Some(Ok(found.remove(0))), found),
        (None, first) => (first.map(|found| Err(found.err().unwrap_or(nt::Status::UNRECOGNIZED_VOLUME))), alloc::vec::Vec::new()),
    };
    let mut unreadable = alloc::vec::Vec::new();
    match system.map(|system| system.and_then(fat::mount_system)) {
        Some(Ok(volume)) => println!("Datenträger: {} MiB", volume.megabytes()),
        Some(Err(status)) => {
            println!("Datenträger nicht lesbar: {}", status.text());
            unreadable.push(status);
        }
        None => println!("Datenträger: nicht gefunden"),
    }
    for source in more.into_iter().map(Ok).chain(disks.flat_map(|found| found.map_or_else(|status| alloc::vec![Err(status)], |found| found.into_iter().map(Ok).collect()))) {
        match source.and_then(fat::mount_data) {
            Ok((letter, volume)) => println!("Laufwerk {letter}: {} MiB", volume.megabytes()),
            Err(status) => {
                println!("Weiteres Laufwerk nicht lesbar: {}", status.text());
                unreadable.push(status);
            }
        }
    }
    if info.disk_size > 0 {
        println!("Laufwerk C: liegt im Arbeitsspeicher. Nach dem Ausschalten sind Änderungen weg.");
    }
    accounts::init();
    computer::init();
    agents::init();
    clock::init(info.disk_size == 0);
    authorities::init();
    shield::init();
    events::init(&unreadable);
    devices::init();
    layouts::init();
    desktop::shortcuts::init();
    network::init();
    watch::init();
    sound::init();
    alarm::init();
    pipe::init();
    timer::init();
    console::open_window();
    #[cfg(feature = "selftest")]
    {
        selftest::with_threads(hardware.timer_port);
        selftest::MEASURED.signal();
        if network::info().card != 0 {
            scheduler::spawn("Unterschriften", scheduler::NORMAL, signature::test_revoked);
        }
    }
    let now = time::SystemTime::now();
    println!("Uhrzeit: {}, UTC{:+}", now.local(), time::zone().minutes(now.0) / 60);
    println!();
    println!("Grundsystem: OK");
    println!();
    shell::run()
}

fn halt() -> ! {
    loop {
        unsafe { asm!("cli", "hlt", options(nomem, nostack)) };
    }
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    // Sonst liefen andere Threads weiter, obwohl der Kernel nicht mehr verlässlich ist.
    unsafe { asm!("cli", options(nomem, nostack)) };
    interrupts::stop_if_crashing();
    console::crash(format_args!("KERNEL-FEHLER: {info}\n\nSystem angehalten.\n"));
    halt()
}
