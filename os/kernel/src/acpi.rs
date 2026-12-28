// SPDX-License-Identifier: GPL-2.0-or-later
//! Liest aus den ACPI-Tabellen der Firmware, wo Interrupt-Controller und Zeitgeber liegen.
use crate::{memory::paging::{map, Access}, println};
use alloc::vec::Vec;

pub struct Hardware {
    /// Port des ACPI-Zeitgebers, läuft immer mit 3,579545 MHz. 0 = keiner
    pub timer_port: u16,
    /// Adresse und erste Leitung jedes I/O-APIC.
    pub io_apics: Vec<(u64, u32)>,
    /// Kennungen aller CPU-Kerne
    pub cores: Vec<u32>,
    pub keyboard: Line,
    pub mouse: Line,
    pub power: Power,
}
/// Was man zum Ausschalten braucht
#[derive(Clone, Copy, Default)]
pub struct Power {
    /// Ein oder zwei Steuerregister, 0 = keines
    pub control: [u16; 2],
    /// Werte dafür, `None` = unbekannt
    pub sleep: Option<(u8, u8)>,
    /// Port und Wert, mit denen die Firmware die Register hergibt
    pub command: u16,
    pub enable: u8,
    /// Statusregister der Ein/Aus-Taste und das, mit dem man sie einschaltet. `None`: Es gibt sie nicht, oder nur im Code der Firmware.
    pub button: Option<(u16, u16)>,
    /// Port und Wert für einen Neustart
    pub reset: Option<(u16, u8)>,
}
/// Leitung eines Geräts, über alle I/O-APICs gezählt.
#[derive(Clone, Copy, PartialEq)]
pub struct Line {
    pub number: u32,
    pub active_low: bool,
    pub level: bool,
}
impl Line {
    const fn normal(number: u32) -> Self {
        Line { number, active_low: false, level: false }
    }
}

const HEADER: usize = 36;
const MAX_TABLE: usize = 1024 * 1024;

unsafe fn bytes(address: u64, length: usize) -> &'static [u8] {
    core::slice::from_raw_parts(map(address, length as u64, Access::Read), length)
}
fn u16_at(data: &[u8], at: usize) -> u16 {
    u16::from_le_bytes(data[at..at + 2].try_into().unwrap())
}
fn u32_at(data: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(data[at..at + 4].try_into().unwrap())
}
fn u64_at(data: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(data[at..at + 8].try_into().unwrap())
}

/// Tabelle mit geprüfter Länge.
unsafe fn table(address: u64) -> Option<&'static [u8]> {
    let length = u32_at(bytes(address, HEADER), 4) as usize;
    (HEADER..=MAX_TABLE).contains(&length).then(|| bytes(address, length))
}
/// Falsche Prüfsummen kommen auf echten PCs vor, die Tabellen sind trotzdem brauchbar.
fn check(data: &[u8]) {
    if data.iter().fold(0u8, |sum, &b| sum.wrapping_add(b)) != 0 {
        println!("ACPI-Tabelle {} hat eine falsche Prüfsumme", data[..4].escape_ascii());
    }
}

/// Sucht im Code der Firmware die Werte für das Ausschalten: `Name (_S5_, Package () { 5, 5, … })`
fn sleep_values(code: &[u8]) -> Option<(u8, u8)> {
    code.windows(5).enumerate().filter(|(_, part)| *part == b"_S5_\x12").find_map(|(at, _)| {
        let rest = &code[at + 5..];
        // Die Länge des Pakets nennt in den oberen zwei Bits, wie viele Bytes ihr folgen.
        let content = rest.get(1 + usize::from(rest.first()? >> 6)..)?;
        let mut values = content.get(1..)?;
        let mut next = || {
            let (value, size) = match values.first()? {
                0 => (0, 1),
                1 => (1, 1),
                0x0a => (*values.get(1)?, 2),
                0x0b => (*values.get(1)?, 3),
                0x0c => (*values.get(1)?, 5),
                _ => return None,
            };
            values = values.get(size..)?;
            (value < 8).then_some(value)
        };
        let first = next()?;
        Some((first, if content[0] > 1 { next()? } else { 0 }))
    })
}

/// # Safety
/// `root` muss die von UEFI gemeldete Adresse der ACPI-Wurzel sein.
pub unsafe fn read(root: u64) -> Hardware {
    assert!(root != 0, "Firmware meldet keine ACPI-Tabellen");
    let pointer = bytes(root, 36);
    assert!(&pointer[..8] == b"RSD PTR ", "ACPI-Wurzel ist ungültig");
    let (list, size) = if pointer[15] >= 2 {
        (u64_at(pointer, 24), 8)
    } else {
        (u64::from(u32_at(pointer, 16)), 4)
    };
    let list = table(list).expect("ACPI-Tabellenliste ist beschädigt");
    check(list);
    let find = |name: &[u8; 4]| {
        list[HEADER..].chunks_exact(size).find_map(|entry| {
            let address = if size == 8 { u64_at(entry, 0) } else { u32_at(entry, 0).into() };
            unsafe { table(address) }.filter(|t| &t[..4] == name)
        }).inspect(|t| check(t))
    };

    let fixed = find(b"FACP").expect("ACPI-Tabelle FADT fehlt");
    let timer_port = u32_at(fixed, 76) as u16;

    let port = |at: usize| u16::try_from(u32_at(fixed, at)).unwrap_or(0);
    let mut power = Power { control: [port(64), port(68)], command: port(48), enable: fixed[52], ..Power::default() };
    // Ein Register zum Neustarten gibt es nur, wenn die Tabelle es meldet, und nur als Port ist es üblich.
    if fixed.len() >= 129 && u32_at(fixed, 112) & 1 << 10 != 0 && fixed[116] == 1 {
        power.reset = u16::try_from(u64_at(fixed, 120)).ok().filter(|&port| port != 0).map(|port| (port, fixed[128]));
    }
    // Zwei Register hintereinander, erst alle Zustände, dann was sich melden darf. Bit 4 der Merkmale heißt: keine feste Taste.
    if port(56) != 0 && fixed[88] >= 4 && u32_at(fixed, 112) & 1 << 4 == 0 {
        power.button = port(56).checked_add(u16::from(fixed[88] / 2)).map(|enable| (port(56), enable));
    }
    if power.control[0] != 0 {
        let main = match u32_at(fixed, 40) {
            0 if fixed.len() >= 148 => u64_at(fixed, 140),
            address => address.into(),
        };
        power.sleep = (main != 0).then(|| table(main)).flatten().and_then(sleep_values)
            .or_else(|| find(b"SSDT").and_then(sleep_values));
    }

    let interrupts = find(b"APIC").expect("ACPI-Tabelle MADT fehlt");
    let mut hardware = Hardware {
        timer_port,
        io_apics: Vec::new(),
        cores: Vec::new(),
        keyboard: Line::normal(1),
        mouse: Line::normal(12),
        power,
    };
    hardware.read_interrupts(interrupts.get(44..).unwrap_or(&[]));
    assert!(!hardware.io_apics.is_empty(), "Kein I/O-APIC gefunden");
    hardware
}

impl Hardware {
    fn read_interrupts(&mut self, mut rest: &[u8]) {
        while rest.len() >= 2 {
            let length = rest[1] as usize;
            if length < 2 || length > rest.len() {
                break;
            }
            let entry = &rest[..length];
            match entry[0] {
                // Nur wer schon eingeschaltet werden darf. Die neuere Form fasst größere Kennungen.
                0 if length >= 8 && entry[4] & 1 != 0 => self.cores.push(entry[3].into()),
                9 if length >= 16 && entry[8] & 1 != 0 => self.cores.push(u32_at(entry, 4)),
                1 if length >= 12 => {
                    self.io_apics.push((u32_at(entry, 4).into(), u32_at(entry, 8)));
                }
                // Abweichende Verdrahtung, 1 = Tastatur, 12 = Maus
                2 if length >= 10 => {
                    let line = Line {
                        number: u32_at(entry, 4),
                        active_low: u16_at(entry, 8) & 3 == 3,
                        level: u16_at(entry, 8) >> 2 & 3 == 3,
                    };
                    match entry[3] {
                        1 => self.keyboard = line,
                        12 => self.mouse = line,
                        _ => {}
                    }
                }
                _ => {}
            }
            rest = &rest[length..];
        }
    }
}

#[cfg(feature = "selftest")]
pub fn test() {
    let mut hardware = Hardware { timer_port: 1, io_apics: Vec::new(), cores: Vec::new(), keyboard: Line::normal(1),
        mouse: Line::normal(12), power: Power::default() };
    let entries = [1, 12, 0, 0, 0, 0, 0xc0, 0xfe, 0, 0, 0, 0, // erster I/O-APIC
        1, 12, 1, 0, 0, 16, 0xc0, 0xfe, 24, 0, 0, 0, // zweiter ab Leitung 24
        2, 10, 0, 1, 25, 0, 0, 0, 0xf, 0, // Tastatur an Leitung 25
        2, 10, 0, 12, 7, 0, 0, 0, 0, 0, // Maus an Leitung 7
        2, 10, 0, 9, 9, 0, 0, 0, 0xf, 0, // geht uns nichts an
        0, 8, 0, 0, 1, 0, 0, 0, // Kern 0
        0, 8, 1, 2, 0, 0, 0, 0, // abgeschaltet
        9, 16, 0, 0, 0, 1, 0, 0, 1, 0, 0, 0, 7, 0, 0, 0, // Kern 256
        1, 200, 0]; // abgeschnitten
    hardware.read_interrupts(&entries);
    assert!(hardware.io_apics == [(0xfec0_0000, 0), (0xfec0_1000, 24)]);
    assert!(hardware.keyboard == Line { number: 25, active_low: true, level: true });
    assert!(hardware.mouse == Line::normal(7));
    assert!(hardware.cores == [0, 256]);
    for length in 0..entries.len() {
        hardware.read_interrupts(&entries[..length]);
    }
    let code = b"_S5_ nur ein Wort \x08_S5_\x12\x06\x04\x0a\x05\x0a\x07\x00\x00";
    assert!(sleep_values(code) == Some((5, 7)));
    assert!(sleep_values(b"_S5_\x12\x47\x00\x02\x01\x00") == Some((1, 0)));
    assert!(sleep_values(b"_S5_\x12\x06\x02\x0a\x09\x00").is_none());
    (0..code.len()).for_each(|length| assert!(sleep_values(&code[..length]).is_none_or(|(a, b)| a < 8 && b < 8)));
}
