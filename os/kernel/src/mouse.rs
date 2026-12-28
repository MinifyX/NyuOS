// SPDX-License-Identifier: GPL-2.0-or-later
//! Maus am PS/2-Anschluss. Virtuelle Maschinen melden darüber hinaus die genaue Stelle des
//! Zeigers, dann muss das Fenster der VM die Maus nicht einfangen.
use crate::sync::SpinLock;
use alloc::{collections::VecDeque, vec::Vec};
use core::{arch::asm, sync::atomic::{AtomicBool, Ordering::Relaxed}};

const LIMIT: usize = 512;
static EVENTS: SpinLock<VecDeque<Event>> = SpinLock::new(VecDeque::new());
static BYTES: SpinLock<VecDeque<u8>> = SpinLock::new(VecDeque::new());
/// Es kommen Pakete aus vier statt drei Bytes, das letzte ist das Rad.
static WHEEL: AtomicBool = AtomicBool::new(false);
/// Die VM liefert genaue Stellen.
static ABSOLUTE: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Motion {
    /// Punkte nach rechts und unten
    By(i32, i32),
    /// Stelle auf dem Bildschirm, 0 bis 65535
    To(i32, i32),
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Event {
    pub motion: Motion,
    /// 1 links, 2 rechts, 4 Mitte
    pub buttons: u8,
    /// Rasten des Rads, positiv = vom Benutzer weg
    pub wheel: i32,
}

/// `command` schickt ein Byte an die Maus und liefert ihre Antwort.
///
/// # Safety
/// Nur einmal beim Start aufrufen, nachdem der PS/2-Controller eingestellt ist.
pub unsafe fn init(mut command: impl FnMut(u8) -> Option<u8>, answer: impl Fn() -> Option<u8>) -> Option<()> {
    BYTES.lock().reserve(LIMIT);
    let mut send = |byte: u8| (command(byte)? == 0xfa).then_some(());
    send(0xf6)?; // Grundeinstellung
    // Diese Folge schaltet bei Mäusen mit Rad dessen Meldungen ein.
    for rate in [200, 100, 80] {
        send(0xf3)?;
        send(rate)?;
    }
    send(0xf2)?;
    WHEEL.store(answer()? == 3, Relaxed);
    send(0xf4)?; // melden
    absolute::start();
    Some(())
}

/// Fertige Meldung einer USB-Maus
pub fn add(event: Event) {
    crate::desktop::timing::arrived();
    let mut events = EVENTS.lock();
    if events.len() >= LIMIT {
        events.pop_front();
    }
    events.push_back(event);
}

/// Aus der Interrupt-Routine
pub fn push(byte: u8) {
    crate::desktop::timing::arrived();
    let mut bytes = BYTES.lock();
    if bytes.len() == LIMIT {
        bytes.clear();
    }
    bytes.push_back(byte);
}

/// Setzt aus den Bytes Meldungen zusammen.
#[derive(Default)]
pub struct Decoder {
    packet: Vec<u8>,
}
impl Decoder {
    pub fn next(&mut self) -> Option<Event> {
        let ready = EVENTS.lock().pop_front();
        if ready.is_some() {
            return ready;
        }
        if ABSOLUTE.load(Relaxed) {
            // Die Bytes sagen hier nur, dass es etwas abzuholen gibt.
            BYTES.lock().clear();
            return absolute::next();
        }
        loop {
            let byte = BYTES.lock().pop_front()?;
            if let Some(event) = self.add(byte, WHEEL.load(Relaxed)) {
                return Some(event);
            }
        }
    }

    fn add(&mut self, byte: u8, wheel: bool) -> Option<Event> {
        // Bit 3 ist im ersten Byte immer gesetzt. So findet man nach einem verlorenen Byte
        // wieder den Anfang.
        if self.packet.is_empty() && byte & 8 == 0 {
            return None;
        }
        self.packet.push(byte);
        if self.packet.len() < 3 + usize::from(wheel) {
            return None;
        }
        let packet = core::mem::take(&mut self.packet);
        let signed = |value: u8, bit: u8| i32::from(value) - if packet[0] & bit != 0 { 256 } else { 0 };
        // Bei Überlauf steht dort Unsinn.
        let motion = if packet[0] & 0xc0 != 0 { (0, 0) } else { (signed(packet[1], 0x10), -signed(packet[2], 0x20)) };
        let wheel = packet.get(3).map_or(0, |&z| -i32::from((z << 4) as i8 >> 4));
        Some(Event { motion: Motion::By(motion.0, motion.1), buttons: packet[0] & 7, wheel })
    }
}

/// Schnittstelle von VMware, die auch QEMU und VirtualBox bieten.
mod absolute {
    use super::*;

    const PORT: u16 = 0x5658;
    const MAGIC: u32 = 0x564d_5868;
    const VERSION: u32 = 10;
    const DATA: u32 = 39;
    const STATUS: u32 = 40;
    const COMMAND: u32 = 41;

    unsafe fn call(command: u32, value: u32) -> [u32; 4] {
        let (mut a, mut b, mut c, mut d) = (MAGIC, u64::from(value), command, u32::from(PORT));
        // rbx gehört dem Übersetzer, deshalb der Umweg.
        asm!("xchg {b}, rbx", "in eax, dx", "xchg {b}, rbx", b = inout(reg) b, inout("eax") a,
            inout("ecx") c, inout("edx") d, options(nostack));
        [a, b as u32, c, d]
    }

    pub fn start() {
        unsafe {
            // Auf echten PCs hört an diesem Anschluss niemand.
            if call(VERSION, 0)[1] != MAGIC {
                return;
            }
            call(COMMAND, 0x4541_4552); // Kennung lesen
            if call(STATUS, 0)[0] as u16 == 0 {
                return;
            }
            call(DATA, 1);
            call(COMMAND, 0x5342_4152); // genaue Stellen anfordern
        }
        ABSOLUTE.store(true, Relaxed);
    }

    pub fn next() -> Option<Event> {
        unsafe {
            let status = call(STATUS, 0)[0];
            if status >> 16 == 0xffff {
                // Warteschlange übergelaufen, neu anfangen
                call(COMMAND, 0xf5);
                start();
                return None;
            }
            if (status as u16) < 4 {
                return None;
            }
            let [state, x, y, wheel] = call(DATA, 4);
            let button = |from: u32, to: u8| if state & from != 0 { to } else { 0 };
            Some(Event {
                motion: Motion::To((x & 0xffff) as i32, (y & 0xffff) as i32),
                buttons: button(0x20, 1) | button(0x10, 2) | button(8, 4),
                wheel: -i32::from(wheel as i8),
            })
        }
    }
}

#[cfg(feature = "selftest")]
pub fn test() {
    let mut decoder = Decoder::default();
    let mut add = |bytes: &[u8], wheel| bytes.iter().filter_map(|&b| decoder.add(b, wheel)).last();
    let event = |x, y, buttons, wheel| Some(Event { motion: Motion::By(x, y), buttons, wheel });
    assert!(add(&[0x09, 5, 3], false) == event(5, -3, 1, 0));
    assert!(add(&[0x3a, 0xfb, 0xfd], false) == event(-5, 3, 2, 0));
    assert!(add(&[0x08, 0, 0, 0xff], true) == event(0, 0, 0, 1));
    assert!(add(&[0x08, 0, 0, 0x01], true) == event(0, 0, 0, -1));
    // Übergelaufen, und ein verlorenes Byte: Danach geht es richtig weiter.
    assert!(add(&[0xc8, 255, 255], false) == event(0, 0, 0, 0));
    assert!(add(&[0x03, 0x00, 0x08, 1, 1], false) == event(1, -1, 0, 0));
}
