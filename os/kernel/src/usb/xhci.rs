// SPDX-License-Identifier: GPL-2.0-or-later
//! USB-Controller nach „eXtensible Host Controller Interface for USB“, Fassung 1.2.
//!
//! Der Kernel legt Aufträge in Ringe im Speicher, der Controller meldet in einem weiteren Ring,
//! was fertig ist. Pro Leitung (`Pipe`) läuft höchstens ein Auftrag. Geräte schreiben nur in
//! Puffer, die der Kernel ihnen dafür gibt.
use crate::{memory::{frames, pointer, PAGE}, pci, scheduler::{self, Event, Mutex}, sync::SpinLock,
    time::{self, MILLISECOND, SECOND}};
use alloc::{sync::Arc, vec::Vec};
use core::sync::atomic::{fence, AtomicBool, Ordering::{Acquire, Relaxed, Release, SeqCst}};

/// Mehr Geräte pro Controller nehmen wir nicht an.
const MAX_SLOTS: u32 = 64;
/// Einträge pro Ring. Der letzte verweist auf den Anfang.
const RING: usize = PAGE as usize / 16;
const LAST: usize = RING - 1;

/// Eintrag eines Rings
type Trb = [u32; 4];
const NORMAL: u32 = 1;
const SETUP: u32 = 2;
const DATA: u32 = 3;
const STATUS: u32 = 4;
const LINK: u32 = 6;
const ENABLE_SLOT: u32 = 9;
const DISABLE_SLOT: u32 = 10;
const ADDRESS_DEVICE: u32 = 11;
const CONFIGURE: u32 = 12;
const EVALUATE: u32 = 13;
const RESET_ENDPOINT: u32 = 14;
const STOP_ENDPOINT: u32 = 15;
const SET_DEQUEUE: u32 = 16;
const TRANSFER_EVENT: u32 = 32;
const COMMAND_EVENT: u32 = 33;
const PORT_EVENT: u32 = 34;
/// Meldung, wenn der Auftrag fertig ist, und auch, wenn weniger kam als erwartet
const ON_DONE: u32 = 1 << 5;
const ON_SHORT: u32 = 1 << 2;

const SUCCESS: u8 = 1;
const SHORT: u8 = 13;
const STALL: u8 = 6;

// Register zum Bedienen
const COMMAND: usize = 0x00;
const STATE: usize = 0x04;
const PAGE_SIZE: usize = 0x08;
const COMMAND_RING: usize = 0x18;
const CONTEXTS: usize = 0x30;
const CONFIG: usize = 0x38;
const PORTS: usize = 0x400;
const HALTED: u32 = 1;
const NOT_READY: u32 = 1 << 11;

// Zustand eines Anschlusses
pub const CONNECTED: u32 = 1;
pub const ENABLED: u32 = 1 << 1;
const RESET: u32 = 1 << 4;
const POWER: u32 = 1 << 9;
const WARM_RESET: u32 = 1 << 31;
/// Meldungen über Änderungen. Eine 1 löscht sie.
const CHANGES: u32 = 0x7f << 17;
/// Was beim Schreiben erhalten bleiben muss
const KEEP: u32 = 0x0e00_c200;

/// Warum ein Auftrag gescheitert ist
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Fail {
    /// Das Gerät lehnt ab.
    Refused,
    /// Übertragung gestört oder Gerät weg
    Broken,
    Timeout,
}

/// Schaut jede Millisekunde nach, höchstens `limit` lang.
fn wait_until(limit: u64, mut ready: impl FnMut() -> bool) -> bool {
    let deadline = time::now() + limit;
    loop {
        if ready() {
            return true;
        }
        if time::now() > deadline {
            return false;
        }
        scheduler::sleep_until(time::now() + MILLISECOND);
    }
}

/// Stellen im Ring und der laufende Auftrag
struct Ring {
    next: usize,
    cycle: bool,
    first: usize,
    count: usize,
    active: bool,
    missing: u32,
    result: Option<(u8, u32)>,
}

/// Leitung zu einem Endpunkt eines Geräts, oder die für Befehle an den Controller selbst
pub struct Pipe {
    slot: u8,
    /// Nummer des Endpunkts beim Controller, 1 = Steuerung in beide Richtungen
    index: u8,
    page: u64,
    ring: SpinLock<Ring>,
    done: Event,
    /// Weckt den USB-Thread statt eines Wartenden.
    reports: bool,
}
impl Drop for Pipe {
    fn drop(&mut self) {
        unsafe { frames::free(self.page, 0) };
    }
}
impl Pipe {
    fn new(slot: u8, index: u8, reports: bool) -> Option<Self> {
        let page = frames::allocate(0)?;
        let ring = Ring { next: 0, cycle: true, first: 0, count: 0, active: false, missing: 0, result: None };
        Some(Pipe { slot, index, page, ring: SpinLock::new(ring), done: Event::new(false), reports })
    }

    fn entry(&self, index: usize) -> *mut Trb {
        unsafe { pointer(self.page).cast::<Trb>().add(index) }
    }

    /// Legt einen Auftrag in den Ring. Der erste Eintrag wird als letzter gültig, damit der
    /// Controller nie einen halben sieht.
    fn push(&self, trbs: &[Trb]) {
        self.done.reset();
        let mut ring = self.ring.lock();
        let (first, cycle) = (ring.next, ring.cycle);
        for (i, trb) in trbs.iter().enumerate() {
            let mut trb = *trb;
            trb[3] |= u32::from(if i == 0 { !cycle } else { ring.cycle });
            unsafe { self.entry(ring.next).write_volatile(trb) };
            ring.next += 1;
            if ring.next == LAST {
                let chain = trb[3] & 1 << 4;
                let link = [self.page as u32, (self.page >> 32) as u32, 0,
                    LINK << 10 | 1 << 1 | chain | u32::from(ring.cycle)];
                unsafe { self.entry(LAST).write_volatile(link) };
                ring.next = 0;
                ring.cycle = !ring.cycle;
            }
        }
        (ring.first, ring.count, ring.active, ring.missing, ring.result) = (first, trbs.len(), true, 0, None);
        fence(SeqCst);
        unsafe { (&raw mut (*self.entry(first))[3]).write_volatile(trbs[0][3] | u32::from(cycle)) };
        fence(SeqCst);
    }

    /// Meldung des Controllers. Er ist nicht vertrauenswürdig, deshalb zählt nur, was zum
    /// laufenden Auftrag gehört.
    fn finish(&self, address: u64, code: u8, value: u32) {
        let offset = address.wrapping_sub(self.page);
        if offset >= PAGE {
            return;
        }
        {
            let mut ring = self.ring.lock();
            let at = (offset as usize / 16 + LAST - ring.first) % LAST;
            if !ring.active || at >= ring.count {
                return;
            }
            // Nach zu wenigen Daten folgt beim Steuern noch die Bestätigung.
            if matches!(code, SUCCESS | SHORT) && at + 1 < ring.count {
                ring.missing = value;
                return;
            }
            let missing = if ring.count > 1 { ring.missing } else { value };
            ring.active = false;
            ring.result = Some((code, missing));
        }
        if self.reports { super::WORK.set() } else { self.done.set() }
    }
    fn result(&self) -> Option<(u8, u32)> {
        self.ring.lock().result.take()
    }
}

struct Events {
    page: u64,
    next: usize,
    cycle: bool,
}

pub struct Controller {
    operation: usize,
    runtime: usize,
    doorbells: usize,
    pub ports: u8,
    /// Größe eines Abschnitts der Gerätebeschreibungen: 32 oder 64 Byte
    context: usize,
    /// Zeiger auf die Beschreibung jedes Geräts
    contexts: u64,
    events: SpinLock<Events>,
    pipes: SpinLock<Vec<[Option<Arc<Pipe>>; 32]>>,
    commands: Pipe,
    turn: Mutex<()>,
    /// Für jeden Anschluss, ob er zu USB 3 gehört, und die Art seines Platzes
    kinds: Vec<(bool, u8)>,
    pub changed: AtomicBool,
    /// Er antwortet nicht mehr.
    dead: AtomicBool,
}
unsafe impl Send for Controller {}
unsafe impl Sync for Controller {}

fn read(address: usize) -> u32 {
    unsafe { (address as *const u32).read_volatile() }
}
fn write(address: usize, value: u32) {
    unsafe { (address as *mut u32).write_volatile(value) }
}
fn write64(address: usize, value: u64) {
    write(address, value as u32);
    write(address + 4, (value >> 32) as u32);
}

/// Manche Mainboards von Intel (2012 bis 2014) hängen ihre Anschlüsse erst auf Wunsch an diesen
/// Controller statt an den alten.
fn take_ports(device: pci::Device) {
    if matches!(device.read(0), 0x1e31_8086 | 0x8c31_8086 | 0x9c31_8086 | 0x8cb1_8086 | 0x9cb1_8086) {
        for (choice, allowed) in [(0xd8, 0xdc), (0xd0, 0xd4)] {
            device.write(choice, device.read(allowed));
        }
    }
}

impl Controller {
    /// Übernimmt den Controller von der Firmware und schaltet ihn ein.
    pub fn start(device: pci::Device, vector: usize) -> Result<Self, &'static str> {
        device.wake();
        let map = |length| device.map(0, 0, length).map(|p| p as usize).ok_or("Register fehlen");
        let base = map(PAGE as u32)?;
        let first = read(base);
        let (operation, sizes, more) = ((first & 0xff) as usize, read(base + 4), read(base + 8));
        let abilities = read(base + 0x10);
        if first == u32::MAX || operation < 0x20 {
            return Err("antwortet nicht");
        }
        if abilities & 1 == 0 {
            return Err("erreicht nur 4 GiB Speicher");
        }
        let (doorbells, runtime) = ((read(base + 0x14) & !3) as usize, (read(base + 0x18) & !31) as usize);
        let (slots, ports) = ((sizes & 0xff).min(MAX_SLOTS), (sizes >> 24) as u8);
        let length = (operation + PORTS + 16 * usize::from(ports)).max(doorbells + 4 * (slots as usize + 1))
            .max(runtime + 0x40).max(0x1_0000);
        if length > 1 << 20 {
            return Err("Register liegen an unmöglicher Stelle");
        }
        let base = map(length as u32)?;
        let mut kinds = alloc::vec![(false, 0); usize::from(ports) + 1];
        let mut at = (abilities >> 16) as usize * 4;
        for _ in 0..64 {
            if at < 0x20 || at + 16 > length {
                break;
            }
            let head = read(base + at);
            match head & 0xff {
                1 => {
                    // Die Firmware hat Tastatur und Maus bisher selbst bedient und gibt sie jetzt ab.
                    write(base + at, head | 1 << 24);
                    wait_until(SECOND, || read(base + at) & 1 << 16 == 0);
                    write(base + at, read(base + at) & !(1 << 16) | 1 << 24);
                    // Sie soll auch nicht mehr dazwischenfunken.
                    write(base + at + 4, read(base + at + 4) & 0x1f_1fee | 0xe000_0000);
                }
                2 => {
                    let range = read(base + at + 8);
                    let kind = (read(base + at + 12) & 31) as u8;
                    let from = (range & 0xff) as usize;
                    kinds.iter_mut().skip(from).take((range >> 8 & 0xff) as usize)
                        .for_each(|k| *k = (head >> 24 >= 3, kind));
                }
                _ => {}
            }
            match (head >> 8 & 0xff) as usize {
                0 => break,
                next => at += 4 * next,
            }
        }
        take_ports(device);

        let operation = base + operation;
        write(operation + COMMAND, read(operation + COMMAND) & !0b1101);
        if !wait_until(100 * MILLISECOND, || read(operation + STATE) & HALTED != 0) {
            return Err("hält nicht an");
        }
        write(operation + COMMAND, 1 << 1);
        scheduler::sleep_until(time::now() + MILLISECOND);
        if !wait_until(SECOND, || read(operation + COMMAND) & 2 == 0 && read(operation + STATE) & NOT_READY == 0) {
            return Err("startet nicht neu");
        }
        if read(operation + PAGE_SIZE) & 1 == 0 {
            return Err("benutzt eine andere Seitengröße");
        }

        const FULL: &str = "Zu wenig Speicher";
        let contexts = frames::allocate(0).ok_or(FULL)?;
        // Arbeitsspeicher, den der Controller für sich selbst haben will
        let spare = ((more >> 21 & 31) << 5 | more >> 27) as usize;
        if spare > 0 {
            let list = frames::allocate(usize::from(spare > 512)).ok_or(FULL)?;
            for i in 0..spare {
                unsafe { pointer(list).cast::<u64>().add(i).write_volatile(frames::allocate(0).ok_or(FULL)?) };
            }
            unsafe { pointer(contexts).cast::<u64>().write_volatile(list) };
        }
        let commands = Pipe::new(0, 0, false).ok_or(FULL)?;
        let events = frames::allocate(0).ok_or(FULL)?;
        let table = frames::allocate(0).ok_or(FULL)?;
        unsafe { pointer(table).cast::<[u64; 2]>().write_volatile([events, RING as u64]) };

        write(operation + CONFIG, slots);
        write64(operation + CONTEXTS, contexts);
        write64(operation + COMMAND_RING, commands.page | 1);
        let runtime = base + runtime + 0x20;
        write(runtime + 8, 1);
        write64(runtime + 0x18, events);
        write64(runtime + 0x10, table);
        write(runtime + 4, 160); // höchstens alle 40 us ein Interrupt
        write(runtime, 3);
        // Ohne Interrupts geht es auch, dann schaut der USB-Thread oft genug selbst nach.
        let interrupts = device.enable(vector).is_some();
        if !interrupts {
            super::POLL.store(true, Relaxed);
        }
        write(operation + COMMAND, 1 | u32::from(interrupts) << 2);
        if !wait_until(100 * MILLISECOND, || read(operation + STATE) & HALTED == 0) {
            return Err("läuft nicht an");
        }
        let mut pipes = Vec::new();
        pipes.resize_with(slots as usize + 1, || [const { None }; 32]);
        let controller = Controller {
            operation,
            runtime,
            doorbells: base + doorbells,
            ports,
            context: if abilities & 4 != 0 { 64 } else { 32 },
            contexts,
            events: SpinLock::new(Events { page: events, next: 0, cycle: true }),
            pipes: SpinLock::new(pipes),
            commands,
            turn: Mutex::new(()),
            kinds,
            changed: AtomicBool::new(true),
            dead: AtomicBool::new(false),
        };
        for port in 1..=ports {
            if controller.port(port) & POWER == 0 {
                controller.set_port(port, POWER);
            }
        }
        Ok(controller)
    }

    /// Verarbeitet, was der Controller gemeldet hat. Wechselt nicht den Thread, siehe `Event::set`.
    pub fn collect(&self) {
        let mut events = self.events.lock();
        let state = read(self.operation + STATE);
        if state == u32::MAX || state & (1 << 2 | 1 << 12) != 0 {
            self.dead.store(true, Relaxed); // abgezogen oder abgestürzt
            return;
        }
        write(self.operation + STATE, 1 << 3);
        write(self.runtime, 3);
        for _ in 0..4 * RING {
            let place = unsafe { pointer(events.page).cast::<Trb>().add(events.next) };
            let last = unsafe { (&raw const (*place)[3]).read_volatile() };
            if (last & 1 != 0) != events.cycle {
                break;
            }
            fence(Acquire);
            let [low, high, state, _] = unsafe { place.read_volatile() };
            events.next += 1;
            if events.next == RING {
                events.next = 0;
                events.cycle = !events.cycle;
            }
            let (address, code, slot) = (u64::from(high) << 32 | u64::from(low), (state >> 24) as u8, last >> 24);
            match last >> 10 & 63 {
                TRANSFER_EVENT => {
                    let pipes = self.pipes.lock();
                    if let Some(Some(pipe)) = pipes.get(slot as usize).map(|p| &p[(last >> 16 & 31) as usize]) {
                        pipe.finish(address, code, state & 0xff_ffff);
                    }
                }
                COMMAND_EVENT => self.commands.finish(address, code, slot),
                PORT_EVENT => {
                    self.changed.store(true, Release);
                    super::WORK.set();
                }
                _ => {}
            }
        }
        write64(self.runtime + 0x18, events.page + events.next as u64 * 16 | 1 << 3);
    }

    fn ring(&self, pipe: &Pipe) {
        write(self.doorbells + 4 * usize::from(pipe.slot), pipe.index.into());
    }

    /// Führt einen Befehl aus, liefert die Nummer des Geräts.
    fn command(&self, kind: u32, address: u64, extra: u32) -> Result<u8, Fail> {
        let _turn = self.turn.lock();
        if self.dead.load(Relaxed) {
            return Err(Fail::Broken);
        }
        self.commands.push(&[[address as u32, (address >> 32) as u32, 0, kind << 10 | extra]]);
        self.ring(&self.commands);
        let result = self.wait(&self.commands, 5 * SECOND).or_else(|| {
            // Abbrechen. Auch das bestätigt er, sonst ist ihm nicht mehr zu trauen.
            write(self.operation + COMMAND_RING, 1 << 2);
            self.wait(&self.commands, 5 * SECOND)
        });
        match result {
            Some((SUCCESS, slot)) => Ok(slot as u8),
            Some(_) => Err(Fail::Broken),
            None => {
                self.dead.store(true, Relaxed);
                Err(Fail::Timeout)
            }
        }
    }

    fn wait(&self, pipe: &Pipe, limit: u64) -> Option<(u8, u32)> {
        let deadline = time::now() + limit;
        loop {
            // Nicht die ganze Zeit am Stück: Ein Interrupt kann verloren gehen oder ganz fehlen.
            let step = if super::POLL.load(Relaxed) { MILLISECOND } else { 100 * MILLISECOND };
            if !pipe.done.wait(deadline.min(time::now() + step)) {
                self.collect();
            }
            if let Some(result) = pipe.result() {
                return Some(result);
            }
            if time::now() >= deadline || self.dead.load(Relaxed) {
                return None;
            }
        }
    }

    pub fn is_dead(&self) -> bool {
        self.dead.load(Relaxed)
    }
    pub fn port(&self, port: u8) -> u32 {
        read(self.operation + PORTS + 16 * (usize::from(port) - 1))
    }
    fn set_port(&self, port: u8, bits: u32) {
        write(self.operation + PORTS + 16 * (usize::from(port) - 1), self.port(port) & KEEP | bits);
    }
    /// Löscht die Meldungen über Änderungen und liefert den Zustand davor.
    pub fn take_changes(&self, port: u8) -> u32 {
        let state = self.port(port);
        self.set_port(port, state & CHANGES);
        state
    }
    /// Setzt das Gerät an einem Anschluss zurück. Liefert seine Geschwindigkeit.
    pub fn reset_port(&self, port: u8, again: bool) -> Option<u8> {
        let modern = self.kinds[usize::from(port)].0;
        // Bei USB 3 ist der Anschluss schon bereit, sobald etwas daran hängt.
        if !modern || again || self.port(port) & ENABLED == 0 {
            self.set_port(port, if modern { WARM_RESET } else { RESET });
            wait_until(800 * MILLISECOND, || self.port(port) & (RESET | 1 << 21) == 1 << 21);
        }
        scheduler::sleep_until(time::now() + 20 * MILLISECOND);
        let state = self.take_changes(port);
        (state & (CONNECTED | ENABLED) == CONNECTED | ENABLED).then_some((state >> 10 & 15) as u8)
    }
}

pub const FULL_SPEED: u8 = 1;
pub const LOW_SPEED: u8 = 2;
pub const HIGH_SPEED: u8 = 3;
pub const SUPER_SPEED: u8 = 4;

/// Wo ein Gerät angeschlossen ist
#[derive(Clone, Copy)]
pub struct Place {
    pub root: u8,
    /// Anschlüsse der Verteiler auf dem Weg, je 4 Bit
    pub route: u32,
    pub depth: u8,
    pub speed: u8,
    /// Verteiler und Anschluss, der für langsame Geräte übersetzt
    pub translator: Option<(u8, u8)>,
}

/// Ein Endpunkt laut Beschreibung des Geräts
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Endpoint {
    pub address: u8,
    /// 2 Massendaten, 3 Meldungen
    pub kind: u8,
    pub packet: u16,
    pub burst: u8,
    pub interval: u8,
}
impl Endpoint {
    pub fn is_in(&self) -> bool {
        self.address & 0x80 != 0
    }
    /// Nummer beim Controller
    fn index(&self) -> u8 {
        (self.address & 15) * 2 + u8::from(self.is_in())
    }
    /// Abstand der Abfragen als Zweierpotenz von 125 us
    fn period(&self, speed: u8) -> u32 {
        match (self.kind, speed) {
            (3, FULL_SPEED | LOW_SPEED) => self.interval.max(1).ilog2() + 3,
            (3, _) => u32::from(self.interval.clamp(1, 16)) - 1,
            _ => 0,
        }
    }
}

/// Ein angeschlossenes Gerät
pub struct Device {
    pub controller: &'static Controller,
    pub slot: u8,
    pub place: Place,
    /// Vom Controller geführte Beschreibung und unsere Änderungswünsche dazu
    context: u64,
    wishes: u64,
    control: Arc<Pipe>,
    /// Puffer für Steuerbefehle
    buffer: Mutex<u64>,
    pub gone: AtomicBool,
}
impl Drop for Device {
    fn drop(&mut self) {
        // Erst wenn der Controller das Gerät vergessen hat, ist sein Speicher frei.
        if self.controller.command(DISABLE_SLOT, 0, u32::from(self.slot) << 24).is_err()
            && !self.controller.is_dead() {
            self.controller.dead.store(true, Relaxed);
        }
        let pipes = core::mem::replace(&mut self.controller.pipes.lock()[usize::from(self.slot)], [const { None }; 32]);
        if self.controller.is_dead() {
            // Er könnte noch hineinschreiben.
            pipes.into_iter().for_each(core::mem::forget);
            core::mem::forget(self.control.clone());
            return;
        }
        drop(pipes);
        unsafe {
            pointer(self.controller.contexts).cast::<u64>().add(self.slot.into()).write_volatile(0);
            for page in [self.context, self.wishes, *self.buffer.lock()] {
                frames::free(page, 0);
            }
        }
    }
}

impl Device {
    /// Meldet ein Gerät an, das gerade zurückgesetzt wurde.
    pub fn new(controller: &'static Controller, place: Place) -> Result<Self, Fail> {
        let kind = controller.kinds[usize::from(place.root)].1;
        let slot = controller.command(ENABLE_SLOT, 0, u32::from(kind) << 16)?;
        if slot == 0 || usize::from(slot) >= controller.pipes.lock().len() {
            return Err(Fail::Broken);
        }
        let page = || frames::allocate(0).ok_or(Fail::Broken);
        let device = Device {
            controller,
            slot,
            place,
            context: page()?,
            wishes: page()?,
            control: Arc::new(Pipe::new(slot, 1, false).ok_or(Fail::Broken)?),
            buffer: Mutex::new(page()?),
            gone: AtomicBool::new(false),
        };
        controller.pipes.lock()[usize::from(slot)][1] = Some(device.control.clone());
        let (hub, port) = place.translator.unwrap_or_default();
        device.wish(0, [0, 0b11, 0, 0, 0]);
        device.wish(1, [1 << 27 | u32::from(place.speed) << 20 | place.route, u32::from(place.root) << 16,
            u32::from(hub) | u32::from(port) << 8, 0, 0]);
        let packet = match place.speed {
            SUPER_SPEED.. => 512,
            HIGH_SPEED => 64,
            _ => 8,
        };
        device.wish(2, Self::endpoint_words(4, packet, 0, 0, device.control.page, 8));
        unsafe {
            pointer(controller.contexts).cast::<u64>().add(slot.into()).write_volatile(device.context);
        }
        fence(SeqCst);
        controller.command(ADDRESS_DEVICE, device.wishes, u32::from(slot) << 24)?;
        scheduler::sleep_until(time::now() + 10 * MILLISECOND);

        // Erst die ersten acht Bytes: Darin steht, wie groß Pakete sein dürfen.
        let mut start = [0; 8];
        if device.get(0x80, 6, 0x100, 0, &mut start)? < 8 {
            return Err(Fail::Broken);
        }
        let real = if place.speed >= SUPER_SPEED { 512 } else { u32::from(start[7]) };
        if real != packet {
            if ![8, 16, 32, 64].contains(&real) {
                return Err(Fail::Broken);
            }
            device.wish(0, [0, 0b10, 0, 0, 0]);
            device.wish(2, Self::endpoint_words(4, real, 0, 0, device.control.page, 8));
            controller.command(EVALUATE, device.wishes, u32::from(slot) << 24)?;
        }
        Ok(device)
    }

    fn endpoint_words(kind: u32, packet: u32, burst: u32, period: u32, ring: u64, average: u32) -> [u32; 5] {
        let most = if period > 0 || matches!(kind, 3 | 7) { packet * (burst + 1) } else { 0 };
        [period << 16, 3 << 1 | kind << 3 | burst << 8 | packet << 16, ring as u32 | 1, (ring >> 32) as u32,
            average | most << 16]
    }

    /// Schreibt einen Abschnitt der Änderungswünsche.
    fn wish(&self, part: usize, words: [u32; 5]) {
        let at = pointer(self.wishes + (part * self.controller.context) as u64).cast::<[u32; 8]>();
        let mut full = [0; 8];
        full[..5].copy_from_slice(&words);
        unsafe { at.write_volatile(full) };
    }

    /// Richtet Endpunkte ein. Verteiler geben an, wie viele Anschlüsse sie haben.
    pub fn configure(&self, endpoints: &[Endpoint], hub: Option<(u8, u8)>) -> Result<Vec<Arc<Pipe>>, Fail> {
        let last = endpoints.iter().map(Endpoint::index).max().unwrap_or(1).max(1);
        let mut pipes = Vec::new();
        let mut add = 1;
        for endpoint in endpoints {
            let index = endpoint.index();
            if index < 2 || add & 1 << index != 0 || !matches!(endpoint.kind, 2 | 3) {
                return Err(Fail::Broken);
            }
            add |= 1 << index;
            let pipe = Arc::new(Pipe::new(self.slot, index, endpoint.kind == 3).ok_or(Fail::Broken)?);
            let packet = u32::from(endpoint.packet & 0x7ff);
            let burst = match self.place.speed {
                SUPER_SPEED.. => endpoint.burst.min(15).into(),
                HIGH_SPEED if endpoint.kind == 3 => u32::from(endpoint.packet >> 11 & 3),
                _ => 0,
            };
            if packet == 0 {
                return Err(Fail::Broken);
            }
            self.wish(usize::from(index) + 1, Self::endpoint_words(
                u32::from(endpoint.kind) | u32::from(endpoint.is_in()) << 2, packet, burst,
                endpoint.period(self.place.speed), pipe.page, if endpoint.kind == 3 { packet } else { 3072 }));
            pipes.push(pipe);
        }
        self.wish(0, [0, add, 0, 0, 0]);
        let mut words = [0; 5];
        let current = pointer(self.context).cast::<u32>();
        for (i, word) in words.iter_mut().take(4).enumerate() {
            *word = unsafe { current.add(i).read_volatile() };
        }
        words[0] = words[0] & 0x07ff_ffff | u32::from(last) << 27;
        words[3] = 0;
        if let Some((ports, think)) = hub {
            words[0] |= 1 << 26;
            words[1] = words[1] & 0xff_ffff | u32::from(ports) << 24;
            words[2] |= u32::from(think) << 16;
        }
        self.wish(1, words);
        {
            let mut table = self.controller.pipes.lock();
            for pipe in &pipes {
                table[usize::from(self.slot)][usize::from(pipe.index)] = Some(pipe.clone());
            }
        }
        fence(SeqCst);
        self.controller.command(CONFIGURE, self.wishes, u32::from(self.slot) << 24)?;
        Ok(pipes)
    }

    /// Steuerbefehl, der Daten liefert. Ergibt, wie viele es waren.
    pub fn get(&self, kind: u8, request: u8, value: u16, index: u16, target: &mut [u8]) -> Result<usize, Fail> {
        let length = target.len().min(PAGE as usize);
        let buffer = self.buffer.lock();
        let setup = [u32::from(kind) | u32::from(request) << 8 | u32::from(value) << 16,
            u32::from(index) | (length as u32) << 16, 8, SETUP << 10 | 1 << 6 | 3 << 16];
        let missing = self.transfer(&self.control, &[setup,
            [*buffer as u32, (*buffer >> 32) as u32, length as u32, DATA << 10 | 1 << 16 | ON_SHORT],
            [0, 0, 0, STATUS << 10 | ON_DONE]], 2 * SECOND)?;
        let count = length.saturating_sub(missing as usize);
        let bytes = unsafe { core::slice::from_raw_parts(pointer(*buffer), count) };
        target[..count].copy_from_slice(bytes);
        Ok(count)
    }
    /// Steuerbefehl ohne Daten
    pub fn set(&self, kind: u8, request: u8, value: u16, index: u16) -> Result<(), Fail> {
        let _buffer = self.buffer.lock();
        let setup = [u32::from(kind) | u32::from(request) << 8 | u32::from(value) << 16, index.into(), 8,
            SETUP << 10 | 1 << 6];
        self.transfer(&self.control, &[setup, [0, 0, 0, STATUS << 10 | 1 << 16 | ON_DONE]], 2 * SECOND).map(|_| ())
    }

    fn normal(buffer: u64, length: usize) -> Trb {
        [buffer as u32, (buffer >> 32) as u32, length as u32, NORMAL << 10 | ON_DONE | ON_SHORT]
    }

    fn transfer(&self, pipe: &Pipe, trbs: &[Trb], limit: u64) -> Result<u32, Fail> {
        if self.gone.load(Relaxed) || self.controller.is_dead() {
            return Err(Fail::Broken);
        }
        pipe.push(trbs);
        self.controller.ring(pipe);
        match self.controller.wait(pipe, limit) {
            Some(result) => self.check(pipe, result),
            None => {
                // Danach schreibt der Controller nicht mehr in den Puffer.
                let _ = self.controller.command(STOP_ENDPOINT, 0, self.number(pipe));
                self.rewind(pipe);
                Err(Fail::Timeout)
            }
        }
    }
    fn number(&self, pipe: &Pipe) -> u32 {
        u32::from(self.slot) << 24 | u32::from(pipe.index) << 16
    }
    fn check(&self, pipe: &Pipe, (code, missing): (u8, u32)) -> Result<u32, Fail> {
        if matches!(code, SUCCESS | SHORT) {
            return Ok(missing);
        }
        let _ = self.controller.command(RESET_ENDPOINT, 0, self.number(pipe));
        self.rewind(pipe);
        Err(if code == STALL { Fail::Refused } else { Fail::Broken })
    }
    /// Lässt den Controller hinter dem gescheiterten Auftrag weitermachen.
    fn rewind(&self, pipe: &Pipe) {
        let at = {
            let mut ring = pipe.ring.lock();
            ring.active = false;
            pipe.page + ring.next as u64 * 16 | u64::from(ring.cycle)
        };
        let _ = self.controller.command(SET_DEQUEUE, at, self.number(pipe));
    }
    /// Hebt die Sperre auf, die das Gerät nach einer Ablehnung behält.
    pub fn unblock(&self, pipe: &Pipe) -> Result<(), Fail> {
        self.set(2, 1, 0, u16::from(pipe.index / 2) | u16::from(pipe.index & 1) << 7)
    }

    /// Wartet im Hintergrund auf eine Meldung des Geräts.
    pub fn listen(&self, pipe: &Pipe, buffer: u64, length: usize) {
        if !self.gone.load(Relaxed) && !self.controller.is_dead() {
            pipe.push(&[Self::normal(buffer, length)]);
            self.controller.ring(pipe);
        }
    }
    /// Ist eine gekommen? Dann mit der Zahl der fehlenden Bytes.
    pub fn heard(&self, pipe: &Pipe) -> Option<Result<u32, Fail>> {
        pipe.result().map(|result| self.check(pipe, result))
    }
}
