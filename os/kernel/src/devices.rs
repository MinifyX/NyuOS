// SPDX-License-Identifier: GPL-2.0-or-later
//! Welche Geräte es gibt, wer sie bedient, und welche der Benutzer ausgeschaltet hat.
//!
//! Ausschalten lassen sich nur Netzwerkkarten und Eingabegeräte an USB. Eine Tastatur muss immer übrig bleiben, sonst käme niemand mehr
//! an den PC. Das gilt auch später: Fällt die letzte andere weg, zählt eine ausgeschaltete wieder.
use crate::{fat, firewall, intel, keyboard, network, pci, println, process::Process, rights, scheduler::Mutex, sync::SpinLock, usb, virtio};
use alloc::{format, string::String, vec::Vec};
use core::sync::atomic::{AtomicBool, Ordering::Relaxed};
use nt::{device::*, Status};

const PLACE: &str = r"C:\Windows\Ausgeschaltet.txt";
const PLACE_NEW: &str = r"C:\Windows\Ausgeschaltet.neu";
const HEAD: &str = "NyuOS Ausgeschaltet 1";
/// Mehr merkt sich NyuOS nicht.
const MOST: usize = 64;

/// Kennungen der ausgeschalteten Geräte. Danach fragt auch der USB-Thread bei jeder Meldung.
static OFF: SpinLock<Vec<u64>> = SpinLock::new(Vec::new());
/// Nur eine Änderung zugleich. `false`: Die Datei ließ sich nicht lesen, dann wird sie auch nicht überschrieben.
static CHANGING: Mutex<bool> = Mutex::new(false);
/// Der Bus wird einmal abgesucht, das dauert.
static CARDS: Mutex<Vec<(pci::Device, u32)>> = Mutex::new(Vec::new());
/// An PS/2 hat eine Tastatur und eine Maus geantwortet.
static OLD: [AtomicBool; 2] = [const { AtomicBool::new(false) }; 2];

/// Beim Start: Was am alten Anschluss für Tastatur und Maus antwortet
pub fn old(keyboard: bool, mouse: bool) {
    OLD[0].store(keyboard, Relaxed);
    OLD[1].store(mouse, Relaxed);
}
pub fn has_old_keyboard() -> bool {
    OLD[0].load(Relaxed)
}
/// Vor dem Netzwerk, damit eine ausgeschaltete Karte gar nicht erst etwas sendet.
pub fn init() {
    match firewall::load(PLACE) {
        Err(status) => println!("Ausgeschaltete Geräte nicht lesbar: {}", status.text()),
        Ok(text) => {
            *OFF.lock() = core::str::from_utf8(&text).map(read).unwrap_or_default();
            *CHANGING.lock() = true;
        }
    }
}
fn read(text: &str) -> Vec<u64> {
    let mut lines = text.lines();
    if lines.next() != Some(HEAD) {
        return Vec::new();
    }
    lines.filter_map(|line| u64::from_str_radix(line, 16).ok()).take(MOST).collect()
}
fn write(all: &[u64]) -> String {
    all.iter().fold(format!("{HEAD}\r\n"), |text, key| text + &format!("{key:016x}\r\n"))
}
pub fn is_off(key: u64) -> bool {
    OFF.lock().contains(&key)
}
/// Kennung eines Geräts am PCI-Bus. Steckt an seiner Stelle ein anderes, ist es wieder an.
pub fn card_key(place: u32, id: u32) -> u64 {
    u64::from(place) << 32 | u64::from(id)
}

/// Alle Geräte, wie sie gerade sind
pub fn all() -> Vec<GearRow> {
    let cards = {
        let mut cards = CARDS.lock();
        if cards.is_empty() {
            *cards = pci::devices().collect();
        }
        cards.clone()
    };
    let screen = cards.iter().find(|(device, _)| device.read(8) >> 24 == 3).map(|card| card.0.place());
    let mut all: Vec<GearRow> = cards.into_iter().map(|(device, id)| {
        let (class, place, used) = (device.read(8) >> 8, device.place(), device.is_claimed());
        let key = card_key(place, id);
        let network = class >> 8 == 0x0200;
        let state = match class >> 8 {
            _ if used => if is_off(key) { GEAR_OFF } else { GEAR_WORKS },
            0x0200 if intel::knows(id) || virtio::net::knows(id) => GEAR_SPARE,
            0x0300..=0x03ff if virtio::gpu::active().is_none() && screen == Some(place) => GEAR_FIRMWARE,
            // Speicher, Brücken, Zeitgeber und Prozessoren laufen ohne eigenen Treiber, SD-Karten nicht.
            0x0805 => GEAR_UNKNOWN,
            0x0500..=0x06ff | 0x0800..=0x08ff | 0x0b00..=0x0bff | 0x0c05 => GEAR_PART,
            _ => GEAR_UNKNOWN,
        };
        GearRow { key: halves(key), id, class, link: device.link(), place, bus: GEAR_PCI, state, flags: if used && network { GEAR_SWITCH } else { 0 } }
    }).collect();
    all.extend(usb::seen().into_iter().map(|seen| GearRow { key: halves(seen.key), id: seen.key as u32, class: seen.class, link: 0, place: seen.port.into(), bus: GEAR_USB,
        state: if !seen.answers { GEAR_SILENT } else if seen.flags == 0 && seen.class >> 16 != 9 { GEAR_UNKNOWN } else if is_muted(seen.key) { GEAR_OFF } else { GEAR_WORKS },
        flags: seen.flags | if seen.flags != 0 && (is_off(seen.key) || may_go(seen.key)) { GEAR_SWITCH } else { 0 } }));
    for (at, (class, flags)) in [(0x03_0101, GEAR_KEYBOARD), (0x03_0102, GEAR_MOUSE)].into_iter().enumerate() {
        if OLD[at].load(Relaxed) {
            all.push(GearRow { key: [u32::MAX, at as u32], class, bus: GEAR_PS2, state: GEAR_WORKS, flags, ..GearRow::default() });
        }
    }
    all
}
fn halves(key: u64) -> [u32; 2] {
    [key as u32, (key >> 32) as u32]
}
/// Ist es keine Tastatur, oder gibt es sicher noch eine andere? Am alten Anschluss antwortet auch die Firmware,
/// deshalb zählt dort nur eine, auf der schon jemand getippt hat.
fn may_go(key: u64) -> bool {
    let all = usb::seen();
    let keyboard = |seen: &usb::Seen| seen.answers && seen.flags & GEAR_KEYBOARD != 0;
    !all.iter().any(|seen| seen.key == key && keyboard(seen)) || keyboard::was_used() || all.iter().any(|seen| seen.key != key && keyboard(seen) && !is_off(seen.key))
}
/// Soll niemand auf dieses Gerät hören?
pub fn is_muted(key: u64) -> bool {
    is_off(key) && may_go(key)
}

/// Das Admin Center will ein Gerät ein- oder ausschalten oder noch einmal suchen lassen.
pub fn change(caller: &Process, key: u64, action: u32) -> Result<(), Status> {
    if !firewall::is_admin_center(caller) {
        return Err(Status::ACCESS_DENIED);
    }
    let on = match action {
        GEAR_SEARCH if key == 0 => {
            CARDS.lock().clear();
            usb::search();
            return Ok(());
        }
        GEAR_TURN_ON => true,
        GEAR_TURN_OFF => false,
        _ => return Err(Status::INVALID_PARAMETER),
    };
    let find = || all().into_iter().find(|row| row.key == halves(key)).ok_or(Status::NO_SUCH_DEVICE);
    // Eine ausgeschaltete Tastatur, die gerade doch zählt, darf man auch wieder einschalten.
    let may = |row: &GearRow| if row.flags & GEAR_SWITCH != 0 && (on || may_go(key)) { Ok(()) } else { Err(Status::INVALID_DEVICE_REQUEST) };
    let row = find()?;
    may(&row)?;
    let name = match (row.bus, row.flags & (GEAR_KEYBOARD | GEAR_MOUSE)) {
        (GEAR_USB, GEAR_KEYBOARD) => "Eine USB-Tastatur",
        (GEAR_USB, GEAR_MOUSE) => "Eine USB-Maus",
        (GEAR_USB, _) => "Tastatur und Maus an einem USB-Anschluss",
        _ => "Die Netzwerkkarte",
    };
    rights::for_device(caller, format!("{name} {}", if on { "wieder einschalten" } else { "ausschalten, bis jemand sie wieder einschaltet" }))?;
    let changing = CHANGING.lock();
    if !*changing {
        return Err(Status::IO_DEVICE_ERROR);
    }
    // Inzwischen kann es abgezogen worden sein, oder die andere Tastatur.
    may(&find()?)?;
    let mut new: Vec<u64> = OFF.lock().iter().copied().filter(|&old| old != key).collect();
    if !on {
        if new.len() >= MOST {
            return Err(Status::INSUFFICIENT_RESOURCES);
        }
        new.push(key);
    }
    fat::replace(PLACE, PLACE_NEW, write(&new).as_bytes())?;
    *OFF.lock() = new;
    println!("Gerät {:04x}:{:04x}: {}", row.id & 0xffff, row.id >> 16, if on { "eingeschaltet" } else { "ausgeschaltet" });
    if row.bus == GEAR_PCI {
        network::set_power(on);
    }
    Ok(())
}

#[cfg(feature = "selftest")]
pub fn test() {
    let all = [1, u64::MAX, card_key(0x18, 0x10d3_8086)];
    assert!(read(&write(&all)) == all && read("").is_empty() && read("NyuOS Ausgeschaltet 2\r\n1").is_empty() && read(&format!("{HEAD}\nx\n-1\n")).is_empty());
    let rows = self::all();
    assert!(rows.iter().enumerate().all(|(at, row)| rows[..at].iter().all(|other| other.key != row.key)));
}
