// SPDX-License-Identifier: GPL-2.0-or-later
//! Sucht Geräte am PCI-Bus und liest ihre Eigenschaften.
//!
//! Benutzt den alten Zugang über zwei Ports. Der reicht für die ersten 256 Byte pro
//! Gerät und funktioniert überall.
use crate::{apic, memory::paging::{map, Access}, port, scheduler, sync::SpinLock, time};
use alloc::vec::Vec;

const COMMAND: u32 = 0x04;
const CAPABILITIES: u32 = 0x34;
const POWER: u32 = 0x01;
const MSI: u32 = 0x05;
const EXPRESS: u32 = 0x10;
const MSIX: u32 = 0x11;

/// Beide Ports gehören zusammen, dazwischen darf niemand anders zugreifen.
static PORTS: SpinLock<()> = SpinLock::new(());

#[derive(Clone, Copy)]
pub struct Device(u32);

/// Geräte, die ein Treiber von uns bedient
static CLAIMED: SpinLock<Vec<u32>> = SpinLock::new(Vec::new());

impl Device {
    /// Bus, Gerät und Funktion, eindeutig für jedes
    pub fn place(self) -> u32 {
        self.0
    }
    /// Ab jetzt bedient es ein Treiber.
    pub fn claim(self) {
        CLAIMED.lock().push(self.0);
    }
    pub fn is_claimed(self) -> bool {
        CLAIMED.lock().contains(&self.0)
    }
    pub fn read(self, offset: u32) -> u32 {
        let _lock = PORTS.lock();
        unsafe {
            port::write32(0xcf8, 1 << 31 | self.0 << 8 | offset & 0xfc);
            port::read32(0xcfc)
        }
    }
    pub fn write(self, offset: u32, value: u32) {
        let _lock = PORTS.lock();
        unsafe {
            port::write32(0xcf8, 1 << 31 | self.0 << 8 | offset & 0xfc);
            port::write32(0xcfc, value);
        }
    }
    pub fn byte(self, offset: u32) -> u8 {
        (self.read(offset) >> (offset % 4 * 8)) as u8
    }

    /// Zusatzfunktionen als (Kennung, Abstand). Die Liste ist verkettet und könnte bei
    /// einem defekten Gerät im Kreis laufen, deshalb die Obergrenze.
    pub fn capabilities(self) -> impl Iterator<Item = (u32, u32)> {
        let has_list = self.read(COMMAND) & 1 << 20 != 0;
        let mut next = if has_list { u32::from(self.byte(CAPABILITIES)) & 0xfc } else { 0 };
        core::iter::from_fn(move || {
            if next < 0x40 {
                return None;
            }
            let (at, header) = (next, self.read(next));
            next = header >> 8 & 0xfc;
            Some((header & 0xff, at))
        }).take(48)
    }

    /// Höchstes Tempo und benutzte Leitungen bei PCI Express, 0 = gewöhnliches PCI. Das jetzige Tempo sinkt beim Sparen.
    pub fn link(self) -> u32 {
        let Some((_, at)) = self.capabilities().find(|&(kind, _)| kind == EXPRESS) else { return 0 };
        let (most, now) = (self.read(at + 12) & 15, self.read(at + 16) >> 20 & 63);
        if most == 0 || now == 0 { 0 } else { most | now << 8 }
    }

    /// Blendet einen Teil eines Speicherbereichs des Geräts ein.
    pub fn map(self, bar: u32, offset: u32, length: u32) -> Option<*mut u8> {
        if bar > 5 || length == 0 {
            return None;
        }
        let low = self.read(0x10 + 4 * bar);
        if low & 1 != 0 {
            return None; // Ports statt Speicher
        }
        let high = match low >> 1 & 3 {
            2 if bar < 5 => self.read(0x14 + 4 * bar),
            0 => 0,
            _ => return None,
        };
        let base = u64::from(high) << 32 | u64::from(low & !0xf);
        if base == 0 {
            return None;
        }
        let address = base.checked_add(offset.into())?;
        Some(unsafe { map(address, length.into(), Access::Device) })
    }

    /// Holt es aus dem Stromsparen und erlaubt ihm Speicherzugriffe.
    pub fn wake(self) {
        self.power();
        self.allow_memory();
    }
    /// Nur die Register freigeben. In den Speicher darf es erst, wenn sein Treiber es zurückgesetzt hat.
    pub fn open(self) {
        self.power();
        self.write(COMMAND, self.read(COMMAND) & 0xffff | 1 << 1 | 1 << 10);
    }
    /// Verbietet ihm alle Speicherzugriffe und damit auch Interrupts.
    pub fn silence(self) {
        self.write(COMMAND, self.read(COMMAND) & 0xffff & !(1 << 2));
    }
    fn power(self) {
        if let Some((_, at)) = self.capabilities().find(|&(kind, _)| kind == POWER) {
            let state = self.read(at + 4);
            if state & 3 != 0 {
                self.write(at + 4, state & !3);
                scheduler::sleep_until(time::now() + 10 * time::MILLISECOND);
            }
        }
    }
    fn allow_memory(self) {
        // Bit 10: keine Interrupts über die alte Leitung
        self.write(COMMAND, self.read(COMMAND) & 0xffff | 1 << 1 | 1 << 2 | 1 << 10);
    }

    /// Erlaubt dem Gerät Speicherzugriffe und schaltet seine Interrupts auf `vector`.
    pub fn enable(self, vector: usize) -> Option<()> {
        let Some((_, msix)) = self.capabilities().find(|&(kind, _)| kind == MSIX) else {
            return self.enable_single(vector);
        };
        let table = self.read(msix + 4);
        let entry = self.map(table & 7, table & !7, 16)?.cast::<u32>();
        self.allow_memory();
        unsafe {
            for (i, value) in [target(), 0, vector as u32, 0].into_iter().enumerate() {
                entry.add(i).write_volatile(value);
            }
        }
        self.write(msix, self.read(msix) & !(1 << 30) | 1 << 31);
        Some(())
    }
    /// Wie `enable`, aber auf die ältere Art, mit einem Interrupt für alles
    pub fn enable_single(self, vector: usize) -> Option<()> {
        let (_, msi) = self.capabilities().find(|&(kind, _)| kind == MSI)?;
        self.allow_memory();
        self.write(msi + 4, target());
        let long = self.read(msi) & 1 << 23 != 0;
        if long {
            self.write(msi + 8, 0);
        }
        let data = msi + if long { 12 } else { 8 };
        self.write(data, self.read(data) & 0xffff_0000 | vector as u32);
        self.write(msi, self.read(msi) & !(7 << 20) | 1 << 16);
        Some(())
    }
}
/// Dorthin schreibt ein Gerät, um diesen Prozessor zu unterbrechen.
fn target() -> u32 {
    0xfee0_0000 | apic::first_id() << 12
}

/// Alle vorhandenen Geräte mit Hersteller und Gerätenummer.
pub fn devices() -> impl Iterator<Item = (Device, u32)> {
    (0..1 << 13).flat_map(|slot| {
        let first = Device(slot << 3);
        // Weitere Funktionen gibt es nur, wenn die erste das ankündigt.
        let functions = match first.read(0) {
            u32::MAX => 0,
            _ if first.byte(0x0e) & 0x80 != 0 => 8,
            _ => 1,
        };
        (0..functions).map(move |function| Device(first.0 | function))
    }).map(|device| (device, device.read(0))).filter(|&(_, id)| id != u32::MAX)
}
