// SPDX-License-Identifier: GPL-2.0-or-later
//! Ausschalten und Neustart: erst die Fenster schließen, dann die Programme beenden, dann der Datenträger, dann der PC.
use crate::{accounts, acpi::Power, clipboard, desktop, events, fat, history, port, println, process, services, scheduler::{self, Mutex, NORMAL},
    time::{self, MILLISECOND, SECOND}};
use core::{arch::asm, sync::atomic::{AtomicBool, AtomicU8, Ordering::Relaxed}};
use nt::Status;

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Off,
    Restart,
    /// Nur die Programme des angemeldeten Benutzers, der PC bleibt an.
    SignOut,
}

static HARDWARE: Mutex<Option<Power>> = Mutex::new(None);
static RUNNING: AtomicBool = AtomicBool::new(false);
/// Antwort auf die Karte „ist noch offen"
static ANSWER: AtomicU8 = AtomicU8::new(WAITING);
const WAITING: u8 = 0;
const NOW: u8 = 1;
const CANCEL: u8 = 2;

pub fn init(hardware: Power) {
    *HARDWARE.lock() = Some(hardware);
}
/// Meldet dieser PC seine Ein/Aus-Taste?
pub fn has_button() -> bool {
    HARDWARE.lock().as_ref().is_some_and(|power| power.button.is_some())
}
/// Hört auf die Ein/Aus-Taste. Alle 200 ms nachsehen kostet fast nichts und kommt ohne die Leitung aus, die sich viele Geräte teilen.
pub fn watch_button() {
    const PRESSED: u16 = 1 << 8;
    let Some((status, enable)) = HARDWARE.lock().as_ref().and_then(|power| {
        unsafe { take_over(power) };
        power.button
    }) else { return };
    unsafe {
        port::write16(status, PRESSED); // Vielleicht noch vom Einschalten, eine Eins löscht.
        port::write16(enable, PRESSED);
    }
    scheduler::spawn("Ein/Aus-Taste", NORMAL, move || loop {
        scheduler::sleep_until(time::now() + SECOND / 5);
        if unsafe { port::read16(status) } & PRESSED != 0 {
            unsafe { port::write16(status, PRESSED) };
            desktop::energy::button_pressed();
        }
    });
}
/// `now`: ohne auf offene Fenster zu warten, sonst doch nicht
pub fn answer(now: bool) {
    ANSWER.store(if now { NOW } else { CANCEL }, Relaxed);
}

/// Meldet sich gerade jemand ab, oder geht der PC aus?
#[cfg_attr(feature = "selftest", allow(dead_code))]
pub fn is_ending() -> bool {
    RUNNING.load(Relaxed)
}
/// Fängt in einem eigenen Thread an. Läuft schon einer, gilt der.
pub fn start(kind: Kind) -> Result<(), &'static str> {
    if kind == Kind::Off && HARDWARE.lock().as_ref().is_none_or(|power| power.sleep.is_none()) {
        return Err("Die Firmware verrät nicht, wie sich dieser PC ausschalten lässt.");
    }
    if RUNNING.swap(true, Relaxed) {
        return Ok(());
    }
    let started = scheduler::spawn("Ausschalten", NORMAL, move || {
        if close_windows(kind) {
            if kind == Kind::SignOut { sign_out() } else { finish(kind) }
        }
        RUNNING.store(false, Relaxed);
    });
    if started.is_none() {
        RUNNING.store(false, Relaxed);
        return Err("Zu wenig Speicher");
    }
    Ok(())
}

/// Bittet alle Fenster zu schließen und wartet darauf. So lange kann man noch speichern.
/// Liefert `false`, wenn der Benutzer abbricht.
fn close_windows(kind: Kind) -> bool {
    ANSWER.store(WAITING, Relaxed);
    let all = kind != Kind::SignOut;
    desktop::close_all(all);
    let patience = time::now() + 2 * SECOND;
    let done = loop {
        let Some(title) = desktop::open_title(all) else { break true };
        match ANSWER.load(Relaxed) {
            NOW => break true,
            CANCEL => break false,
            _ => {}
        }
        if time::now() > patience {
            desktop::notice::ask(&title, kind);
        }
        scheduler::sleep_until(time::now() + 50 * MILLISECOND);
    };
    desktop::notice::unask();
    done
}

fn sign_out() {
    let (id, deadline) = (accounts::current().id, time::now() + 5 * SECOND);
    while process::terminate_all(Some(id), Status::SUCCESS) && time::now() < deadline {
        scheduler::sleep_until(time::now() + 10 * MILLISECOND);
    }
    crate::sound::events::play_out(&accounts::current(), nt::sounds::number("WindowsLogoff"));
    events::left(id);
    crate::shell::forget(id);
    crate::alarm::hide(true);
    history::left(id);
    crate::shares::signed_out(id);
    accounts::forget_key(id);
    clipboard::clear();
    desktop::empty_console();
    desktop::lock::lock();
}

/// Beendet alles von einem Benutzer, der nicht am PC sitzt. Speichern kann dort gerade niemand, das muss vorher klar sein.
pub fn sign_out_other(id: u32) -> Result<(), Status> {
    // Unter der 0 laufen die Dienste, die hat kein Konto.
    if accounts::name_of(id).is_none() {
        return Err(Status::NO_SUCH_USER);
    }
    if RUNNING.swap(true, Relaxed) {
        return Err(Status::ACCESS_DENIED);
    }
    let deadline = time::now() + 5 * SECOND;
    let result = loop {
        // Vielleicht meldet er sich gerade wieder an.
        if desktop::lock::is_here(id) {
            break Err(Status::ACCESS_DENIED);
        }
        if !process::terminate_all(Some(id), Status::SUCCESS) {
            events::left(id);
            crate::shell::forget(id);
            history::left(id);
            crate::shares::signed_out(id);
            accounts::forget_key(id);
            break Ok(());
        }
        if time::now() > deadline {
            break Err(Status::DEVICE_BUSY);
        }
        scheduler::sleep_until(time::now() + 10 * MILLISECOND);
    };
    RUNNING.store(false, Relaxed);
    result
}

fn finish(kind: Kind) {
    services::shut_down();
    let deadline = time::now() + 5 * SECOND;
    // Ein Programm kann bis zuletzt weitere starten.
    while process::terminate_all(None, Status::SUCCESS) && time::now() < deadline {
        scheduler::sleep_until(time::now() + 10 * MILLISECOND);
    }
    crate::sound::events::play_out(&accounts::current(), nt::sounds::number("SystemExit"));
    history::shut_down();
    events::shut_down(kind == Kind::Restart);
    if let Err(status) = fat::shut_down() {
        println!("Datenträger: {}", status.text());
    }
    println!("{}", if kind == Kind::Off { "PC geht aus" } else { "PC startet neu" });
    let hardware = HARDWARE.lock();
    let Some(power) = hardware.as_ref() else { return };
    unsafe {
        match kind {
            Kind::Off => switch_off(power),
            Kind::Restart => restart(power),
            Kind::SignOut => {}
        }
    }
    drop(hardware);
    // Der Datenträger ist zu, weiterarbeiten geht nicht mehr.
    desktop::notice::show_last("Du kannst den PC jetzt ausschalten".into(), "Von selbst geht er leider nicht aus.".into());
}

/// ACPI-Zustand S5
unsafe fn switch_off(power: &Power) {
    const SLEEP: u16 = 1 << 13;
    const TYPE: u16 = 7 << 10;
    let Some((first, second)) = power.sleep else { return };
    take_over(power);
    // Erst die Art, dann der Auftrag, so will es die Spezifikation.
    for start in [0, SLEEP] {
        for (register, kind) in power.control.into_iter().zip([first, second]).filter(|(register, _)| *register != 0) {
            let value = port::read16(register) & !(TYPE | SLEEP) | u16::from(kind & 7) << 10;
            port::write16(register, value | start);
        }
    }
    scheduler::sleep_until(time::now() + 3 * SECOND);
}
/// Manche Firmware gibt die Register erst auf Wunsch her.
unsafe fn take_over(power: &Power) {
    if power.control[0] != 0 && port::read16(power.control[0]) & 1 == 0 && power.command != 0 && power.enable != 0 {
        port::write8(power.command, power.enable);
        let deadline = time::now() + 3 * SECOND;
        while port::read16(power.control[0]) & 1 == 0 && time::now() < deadline {
            scheduler::sleep_until(time::now() + MILLISECOND);
        }
    }
}

unsafe fn restart(power: &Power) {
    let wait = || scheduler::sleep_until(time::now() + SECOND / 2);
    if let Some((register, value)) = power.reset {
        port::write8(register, value);
        wait();
    }
    // Das Register der meisten Chipsätze
    port::write8(0xcf9, 2);
    port::write8(0xcf9, 6);
    wait();
    // Ohne Interrupt-Tabelle startet jede CPU bei einer Ausnahme neu.
    let empty = [0u8; 10];
    asm!("cli", "lidt [{}]", "int3", in(reg) &empty, options(nostack));
}
