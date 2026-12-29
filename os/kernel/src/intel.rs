// SPDX-License-Identifier: GPL-2.0-or-later
//! Intel-Netzwerkkarten mit Kabel, nach den öffentlichen Datenblättern (82574, 82576, I210, I217).
//!
//! Zwei Familien mit fast gleichen Registern: Die neuere hat eigene Register je Warteschlange und andere Einträge
//! im Ring. Geprüft sind die 82574L und die 82576, die QEMU nachbildet.
use crate::{interrupts::NETWORK, memory::{frames, pointer, PAGE}, network::Card, pci::{self, Device},
    scheduler::sleep_until, time::{self, MILLISECOND}};
use core::sync::atomic::{fence, Ordering};
use netz::wire::{Mac, FRAME};

const RING: usize = 128;
const BUFFER: usize = 2048;
const BUFFERS_ORDER: usize = (RING * BUFFER / PAGE as usize).ilog2() as usize;
const _: () = assert!(FRAME <= BUFFER && RING * size_of::<Entry>() <= PAGE as usize);
/// So viel von den Registern braucht der Treiber.
const REGISTERS: u32 = 0x1_0000;

const CONTROL: u32 = 0x0000;
const STATUS: u32 = 0x0008;
const CONTROL_MORE: u32 = 0x0018;
/// Zugang zum Baustein, der am Kabel hängt
const CABLE: u32 = 0x0020;
const CAUSE: u32 = 0x00c0;
const ALLOW: u32 = 0x00d0;
const FORBID: u32 = 0x00d8;
const RECEIVE: u32 = 0x0100;
const SEND: u32 = 0x0400;
/// Welche Warteschlange welchen Interrupt auslöst, nur bei der neueren Familie
const ASSIGNMENT: u32 = 0x1700;
const FILTER: u32 = 0x5008;
const GROUPS: u32 = 0x5200;
const ADDRESS: u32 = 0x5400;

/// Abstände in einer Warteschlange
const BASE: u32 = 0x00;
const LENGTH: u32 = 0x08;
const FORMAT: u32 = 0x0c;
const HEAD: u32 = 0x10;
const TAIL: u32 = 0x18;
const QUEUE_CONTROL: u32 = 0x28;

/// Ein Paket kam an, eins ist verschickt, der Vorrat wird knapp oder ging aus, das Kabel wurde gesteckt oder gezogen.
const CAUSES: u32 = 1 << 7 | 1 << 0 | 1 << 4 | 1 << 6 | 1 << 2;
const ENABLE: u32 = 1 << 1;
/// Die Verbindung steht.
const LINK: u32 = 1 << 1;
const QUEUE_ENABLE: u32 = 1 << 25;
/// Der Eintrag gehört wieder uns.
const DONE: u32 = 1;
/// Hier endet der Rahmen.
const LAST: u32 = 2;

/// Karten der älteren Familie: 82574, 82583, dann I217, I218 und I219 im Chipsatz
const OLDER: &[u16] = &[0x10d3, 0x10f6, 0x150c,
    0x153a, 0x153b, 0x155a, 0x1559, 0x15a0, 0x15a1, 0x15a2, 0x15a3,
    0x156f, 0x1570, 0x15b7, 0x15b8, 0x15b9, 0x15d6, 0x15d7, 0x15d8, 0x15e3, 0x15bb, 0x15bc, 0x15bd, 0x15be, 0x15df, 0x15e0,
    0x15e1, 0x15e2, 0x0d4c, 0x0d4d, 0x0d4e, 0x0d4f, 0x0d53, 0x0d55, 0x15f4, 0x15f5, 0x15f9, 0x15fa, 0x15fb, 0x15fc,
    0x1a1c, 0x1a1d, 0x1a1e, 0x1a1f, 0x550a, 0x550b, 0x550c, 0x550d];
/// Die neuere: 82576, I350, I210, I211, I225 und I226
const NEWER: &[u16] = &[0x10c9, 0x1521, 0x1533, 0x157b, 0x1539, 0x15f2, 0x15f3, 0x125b, 0x125c];

/// Eintrag im Ring. Was die Wörter bedeuten, hängt von Familie und Richtung ab.
type Entry = [u32; 4];

#[derive(Clone, Copy)]
struct Registers(*mut u32);
impl Registers {
    fn read(self, at: u32) -> u32 {
        debug_assert!(at < REGISTERS);
        unsafe { self.0.add(at as usize / 4).read_volatile() }
    }
    fn write(self, at: u32, value: u32) {
        debug_assert!(at < REGISTERS);
        unsafe { self.0.add(at as usize / 4).write_volatile(value) };
    }
    /// Wartet, bis die Karte ein Bit gesetzt oder gelöscht hat.
    fn wait(self, at: u32, bit: u32, set: bool) -> bool {
        let deadline = time::now() + 100 * MILLISECOND;
        while (self.read(at) & bit != 0) != set {
            if time::now() > deadline {
                return false;
            }
            sleep_until(time::now() + MILLISECOND);
        }
        true
    }
}

/// Eine Richtung. Jeder Eintrag hat seinen festen Puffer.
struct Queue {
    ring: *mut Entry,
    buffers: u64,
    registers: Registers,
    /// Hier beginnen ihre Register.
    base: u32,
}
impl Queue {
    fn new(registers: Registers, base: u32) -> Option<Self> {
        let page = frames::allocate(0)?;
        let Some(buffers) = frames::allocate(BUFFERS_ORDER) else {
            unsafe { frames::free(page, 0) };
            return None;
        };
        let ring = pointer(page).cast::<Entry>();
        unsafe { ring.write_bytes(0, RING) };
        registers.write(base + BASE, page as u32);
        registers.write(base + BASE + 4, (page >> 32) as u32);
        registers.write(base + LENGTH, (RING * size_of::<Entry>()) as u32);
        registers.write(base + HEAD, 0);
        registers.write(base + TAIL, 0);
        Some(Queue { ring, buffers, registers, base })
    }
    fn buffer(&self, slot: usize) -> *mut u8 {
        pointer(self.buffers + (slot * BUFFER) as u64)
    }
    fn read(&self, slot: usize) -> Entry {
        let entry = unsafe { self.ring.add(slot).read_volatile() };
        // Erst danach den Puffer lesen
        fence(Ordering::Acquire);
        entry
    }
    /// Legt einen Eintrag bereit. Die Karte sieht ihn erst nach `announce`.
    fn fill(&self, slot: usize, words: [u32; 2]) {
        let address = self.buffers + (slot * BUFFER) as u64;
        unsafe { self.ring.add(slot).write_volatile([address as u32, (address >> 32) as u32, words[0], words[1]]) };
    }
    /// Alles vor `slot` gehört der Karte.
    fn announce(&self, slot: usize) {
        fence(Ordering::SeqCst);
        self.registers.write(self.base + TAIL, slot as u32);
    }
}

pub struct Intel {
    key: u64,
    mac: Mac,
    registers: Registers,
    newer: bool,
    incoming: Queue,
    outgoing: Queue,
    /// Dieser Eintrag wird als nächster fertig.
    arriving: usize,
    /// Mitten in einem Rahmen, der nicht in einen Puffer passt. Er fällt ganz weg.
    broken: bool,
    /// Der nächste freie Platz zum Senden und der älteste, den die Karte noch hat
    next: usize,
    oldest: usize,
}
unsafe impl Send for Intel {}

/// Könnte dieser Treiber die Karte bedienen?
pub fn knows(id: u32) -> bool {
    id & 0xffff == 0x8086 && (NEWER.contains(&((id >> 16) as u16)) || OLDER.contains(&((id >> 16) as u16)))
}

impl Intel {
    /// Sucht die erste Karte und nimmt sie in Betrieb.
    pub fn find() -> Option<Self> {
        pci::devices().filter(|&(device, id)| id & 0xffff == 0x8086 && device.read(8) >> 16 == 0x0200).find_map(|(device, id)| {
            let id = (id >> 16) as u16;
            let newer = NEWER.contains(&id);
            if newer || OLDER.contains(&id) { Self::start(device, newer) } else { None }
        })
    }
    fn start(device: Device, newer: bool) -> Option<Self> {
        device.open();
        let registers = Registers(device.map(0, 0, REGISTERS)?.cast());
        // Manche Karten merken sich ihre Adresse nur, bis sie zurückgesetzt werden.
        let before = address(registers);
        reset(registers)?;
        let mac = address(registers).or(before)?;
        // Erst jetzt darf sie in den Speicher schreiben. Ringe der Firmware kennt sie nicht mehr.
        device.enable_single(NETWORK)?;

        listen_to(registers, mac);
        (0..128).for_each(|i| registers.write(GROUPS + 4 * i, 0));
        // Der Treiber hat die Karte, nicht mehr die Firmware.
        registers.write(CONTROL_MORE, registers.read(CONTROL_MORE) | 1 << 28);

        let (incoming, outgoing) = if newer { (0xc000, 0xe000) } else { (0x2800, 0x3800) };
        let queues = Queue::new(registers, incoming).zip(Queue::new(registers, outgoing));
        let Some((incoming, outgoing)) = queues else {
            // Sie darf nichts mehr anfassen, die Puffer bleiben sicherheitshalber belegt.
            device.silence();
            return None;
        };
        if newer {
            // Beide Warteschlangen lösen den ersten Interrupt aus.
            registers.write(ASSIGNMENT, 0x8080);
            // Puffer mit 2 KiB und je ein Eintrag im neuen Aufbau
            registers.write(incoming.base + FORMAT, 1 << 25 | 2);
            for queue in [&incoming, &outgoing] {
                let control = queue.base + QUEUE_CONTROL;
                registers.write(control, registers.read(control) | QUEUE_ENABLE);
                if !registers.wait(control, QUEUE_ENABLE, true) {
                    device.silence();
                    return None;
                }
            }
        } else {
            // Einfache Einträge beim Empfang, und jeder gesendete wird sofort zurückgemeldet.
            registers.write(FILTER, registers.read(FILTER) & !(1 << 15));
            let control = outgoing.base + QUEUE_CONTROL;
            registers.write(control, registers.read(control) & !0x3f_3f3f | 1 << 24 | 1 << 22 | 1 << 16);
        }
        // Senden: kurze Rahmen auffüllen, übliche Werte für Zusammenstöße
        registers.write(SEND, ENABLE | 1 << 3 | 0x0f << 4 | 0x3f << 12 | 1 << 24);
        // Empfangen: eigene Adresse, Rundruf und Gruppen (für IPv6), Puffer mit 2 KiB, ohne Prüfsumme am Ende
        registers.write(RECEIVE, ENABLE | 1 << 4 | 1 << 15 | 1 << 26);
        (0..RING).for_each(|slot| incoming.fill(slot, [0; 2]));
        // Einer bleibt frei, sonst sähe ein voller Ring aus wie ein leerer.
        incoming.announce(RING - 1);
        registers.write(ALLOW, CAUSES);
        if newer && registers.read(STATUS) & LINK == 0 {
            negotiate(registers);
        }
        device.claim();
        Some(Intel { key: crate::devices::card_key(device.place(), device.read(0)), mac, registers, newer, incoming, outgoing, arriving: 0, broken: false, next: 0, oldest: 0 })
    }
}

/// Bringt die Karte zur Ruhe und setzt sie zurück.
fn reset(registers: Registers) -> Option<()> {
    registers.write(FORBID, u32::MAX);
    registers.write(RECEIVE, 0);
    registers.write(SEND, 1 << 3);
    // Keine neuen Speicherzugriffe. Scheitert das, hilft nur noch das Zurücksetzen.
    registers.write(CONTROL, registers.read(CONTROL) | 1 << 2);
    registers.wait(STATUS, 1 << 19, false);
    sleep_until(time::now() + 10 * MILLISECOND);
    registers.write(CONTROL, registers.read(CONTROL) | 1 << 26);
    sleep_until(time::now() + 20 * MILLISECOND);
    if !registers.wait(CONTROL, 1 << 26, false) {
        return None;
    }
    registers.write(FORBID, u32::MAX);
    registers.read(CAUSE);
    // Verbindung aufbauen, Tempo und Richtung handelt sie selbst aus.
    let control = registers.read(CONTROL);
    registers.write(CONTROL, control & !(1 << 2 | 1 << 11 | 1 << 12 | 1 << 30) | 1 << 6);
    Some(())
}

/// Weckt den Baustein am Kabel und lässt ihn das Tempo neu aushandeln. Das dauert, die Verbindung kommt später von selbst.
fn negotiate(registers: Registers) {
    let (address, write, finished) = (1 << 21, 1 << 26, 1 << 28);
    registers.write(CABLE, address | write | 0x1200);
    registers.wait(CABLE, finished, true);
}

/// Diese Adresse ist die eigene.
fn listen_to(registers: Registers, mac: Mac) {
    registers.write(ADDRESS, u32::from_le_bytes([mac[0], mac[1], mac[2], mac[3]]));
    registers.write(ADDRESS + 4, u32::from(mac[4]) | u32::from(mac[5]) << 8 | 1 << 31);
}
/// Die Adresse der Karte, wenn eine brauchbare eingetragen ist
fn address(registers: Registers) -> Option<Mac> {
    let (low, high) = (registers.read(ADDRESS).to_le_bytes(), registers.read(ADDRESS + 4).to_le_bytes());
    let mac = [low[0], low[1], low[2], low[3], high[0], high[1]];
    (mac != [0; 6] && mac[0] & 1 == 0).then_some(mac)
}

impl Card for Intel {
    fn name(&self) -> &'static str {
        if self.newer { "Intel (neuere Reihe)" } else { "Intel" }
    }
    fn key(&self) -> u64 {
        self.key
    }
    fn mac(&self) -> Mac {
        self.mac
    }
    fn listen_to(&mut self, mac: Mac) {
        listen_to(self.registers, mac);
    }
    /// Ohne das käme kein weiterer Interrupt. Was danach eintrifft, löst sicher einen neuen aus.
    fn cable(&mut self) -> bool {
        self.registers.read(STATUS) & LINK != 0
    }
    fn acknowledge(&mut self) {
        let causes = self.registers.read(CAUSE);
        self.registers.write(CAUSE, causes);
    }
    /// Kopiert den nächsten Rahmen heraus. Erst danach wird er gelesen, die Karte kann ihn dann nicht mehr ändern.
    fn receive(&mut self, into: &mut [u8; FRAME]) -> Option<usize> {
        for _ in 0..RING {
            let slot = self.arriving;
            let entry = self.incoming.read(slot);
            let (state, length) = if self.newer { (entry[2], entry[3]) } else { (entry[3], entry[2]) };
            if state & DONE == 0 {
                return None;
            }
            // Beides ist nur die Behauptung der Karte.
            let length = length as usize & 0xffff;
            let whole = state & LAST != 0 && !self.broken && (1..=FRAME).contains(&length);
            self.broken = state & LAST == 0;
            if whole {
                unsafe { core::ptr::copy_nonoverlapping(self.incoming.buffer(slot), into.as_mut_ptr(), length) };
            }
            self.incoming.fill(slot, [0; 2]);
            self.incoming.announce(slot);
            self.arriving = (slot + 1) % RING;
            if whole {
                return Some(length);
            }
        }
        None
    }
    fn can_send(&mut self) -> bool {
        while self.oldest != self.next && self.outgoing.read(self.oldest)[3] & DONE != 0 {
            self.oldest = (self.oldest + 1) % RING;
        }
        (self.next + 1) % RING != self.oldest
    }
    fn send(&mut self, frame: &[u8]) {
        let slot = self.next;
        if (slot + 1) % RING == self.oldest || frame.is_empty() || frame.len() > FRAME {
            return;
        }
        unsafe { core::ptr::copy_nonoverlapping(frame.as_ptr(), self.outgoing.buffer(slot), frame.len()) };
        let length = frame.len() as u32;
        // Ein ganzer Rahmen, die Karte hängt die Prüfsumme an und meldet, wenn sie fertig ist.
        let orders = 1 << 24 | 1 << 25 | 1 << 27;
        self.outgoing.fill(slot, if self.newer { [length | 3 << 20 | orders | 1 << 29, length << 14] } else { [length | orders, 0] });
        self.next = (slot + 1) % RING;
        self.outgoing.announce(self.next);
    }
}
