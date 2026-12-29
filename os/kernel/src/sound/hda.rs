// SPDX-License-Identifier: GPL-2.0-or-later
//! Tonkarten nach dem öffentlichen Standard „High Definition Audio“ (Intel, Fassung 1.0a), wie sie in fast jedem PC stecken.
//!
//! Die Karte liest aus einem Ring fester Stücke und meldet jedes, das sie gespielt hat. Was darin steht, entscheidet `sound`.
//! Am Bus hängen Bausteine aus vielen kleinen Teilen. Von jedem Ausgang aus wird der Weg zurück zu einem Wandler gesucht.
//! Was ein Baustein antwortet, ist nur seine Behauptung: Alle Nummern werden geprüft und alle Wege sind begrenzt.
use crate::{interrupts::SOUND, memory::{frames, pointer, PAGE}, pci::{self, Device}, scheduler::sleep_until, time::{self, MILLISECOND}};
use alloc::{vec, vec::Vec};
use core::sync::atomic::{fence, Ordering};

/// So viele Paare hat ein Stück. Bei 48000 in der Sekunde sind das 10 ms.
pub const FRAMES: usize = 480;
/// So viele Stücke hat der Ring.
pub const PIECES: usize = 8;
const PIECE_BYTES: usize = FRAMES * 4;
const FORMAT: u16 = 0x0011;
/// Nummer, unter der Karte und Baustein sich auf diese Töne einigen
const STREAM: u32 = 1;

const REGISTERS: u32 = 0x4000;
const ABILITIES: u32 = 0x00;
const CONTROL: u32 = 0x08;
const PRESENT: u32 = 0x0e;
const ALLOW: u32 = 0x20;
const CAUSE: u32 = 0x24;
const COMMANDS: u32 = 0x40;
const ANSWERS: u32 = 0x50;
/// Abstände in beiden Listen
const LIST_WRITE: u32 = 0x08;
const LIST_READ: u32 = 0x0a;
const LIST_CONTROL: u32 = 0x0c;
const LIST_STATUS: u32 = 0x0d;
const LIST_SIZE: u32 = 0x0e;
const ENTRIES: usize = 256;

/// Abstände im Block einer Ausgabe
const FLOW_CONTROL: u32 = 0x00;
const FLOW_STATUS: u32 = 0x03;
const FLOW_PLACE: u32 = 0x04;
const FLOW_LENGTH: u32 = 0x08;
const FLOW_LAST: u32 = 0x0c;
const FLOW_FORMAT: u32 = 0x12;
const FLOW_LIST: u32 = 0x18;
const RESET: u32 = 1;
const RUN: u32 = 1 << 1;
const TELL: u32 = 1 << 2;

/// Fragen und Befehle an einen Teil des Bausteins
const ASK: u32 = 0xf00;
const ASK_LINKS: u32 = 0xf02;
const ASK_USE: u32 = 0xf1c;
const PICK_LINK: u32 = 0x701;
const POWER: u32 = 0x705;
const LISTEN: u32 = 0x706;
const PIN: u32 = 0x707;
const AMPLIFIER: u32 = 0x70c;
/// Diese beiden haben 16 Bit für ihren Wert.
const SET_FORMAT: u32 = 0x200;
const LEVEL: u32 = 0x300;
/// Was man mit `ASK` fragt
const CHILDREN: u32 = 0x04;
const GROUP: u32 = 0x05;
const KIND: u32 = 0x09;
const PIN_ABILITIES: u32 = 0x0c;
const LINKS: u32 = 0x0e;
const LEVELS_OUT: u32 = 0x12;
/// So viele Teile liegen höchstens zwischen Ausgang und Wandler.
const DEEPEST: usize = 6;
const MOST_LINKS: u32 = 32;

#[derive(Clone, Copy)]
struct Registers(*mut u8);
impl Registers {
    fn read<T: Copy>(self, at: u32) -> T {
        debug_assert!(at < REGISTERS);
        unsafe { self.0.add(at as usize).cast::<T>().read_volatile() }
    }
    fn write<T: Copy>(self, at: u32, value: T) {
        debug_assert!(at < REGISTERS);
        unsafe { self.0.add(at as usize).cast::<T>().write_volatile(value) };
    }
    fn wait(self, test: impl Fn(Self) -> bool) -> Option<()> {
        let deadline = time::now() + 100 * MILLISECOND;
        while !test(self) {
            if time::now() > deadline {
                return None;
            }
            sleep_until(time::now() + MILLISECOND / 10);
        }
        Some(())
    }
}

pub struct Card {
    registers: Registers,
    /// Zwei Listen auf einer Seite: Befehle, dahinter Antworten
    lists: u64,
    seen: usize,
    /// Der Block unserer Ausgabe
    flow: u32,
    ring: u64,
    running: bool,
}
unsafe impl Send for Card {}

/// Ein Teil eines Bausteins: welcher Baustein, welche Nummer
#[derive(Clone, Copy)]
struct Part(u32, u32);

impl Card {
    pub fn find() -> Option<Self> {
        pci::devices().filter(|(device, _)| device.read(8) >> 16 == 0x0403).find_map(|(device, _)| Card::open(device))
    }
    fn open(device: Device) -> Option<Self> {
        device.open();
        let registers = Registers(device.map(0, 0, REGISTERS)?);
        // Erst zurücksetzen, dann darf sie in den Speicher.
        registers.write(CONTROL, registers.read::<u32>(CONTROL) & !RESET);
        registers.wait(|all| all.read::<u32>(CONTROL) & RESET == 0)?;
        sleep_until(time::now() + MILLISECOND);
        registers.write(CONTROL, registers.read::<u32>(CONTROL) | RESET);
        registers.wait(|all| all.read::<u32>(CONTROL) & RESET != 0)?;
        // So lange haben die Bausteine laut Standard, sich zu melden.
        sleep_until(time::now() + MILLISECOND);
        let abilities: u16 = registers.read(ABILITIES);
        let (inputs, outputs) = (u32::from(abilities >> 8 & 15), abilities >> 12);
        if outputs == 0 {
            return None;
        }
        let (lists, ring) = (frames::allocate(0)?, frames::allocate(RING_ORDER)?);
        let mut card = Card { registers, lists, seen: 0, flow: 0x80 + 0x20 * inputs, ring, running: false };
        // Ohne eigene Meldung sieht der Mischer regelmäßig nach.
        if device.enable_single(SOUND).is_none() {
            device.wake();
        }
        card.open_lists()?;
        let present: u16 = registers.read(PRESENT);
        let mut found = false;
        for codec in (0..15).filter(|at| present & 1 << at != 0) {
            found |= card.wire(codec).unwrap_or(false);
        }
        if !found {
            device.silence();
            return None;
        }
        card.prepare()?;
        registers.write(ALLOW, 1u32 << 31 | 1 << inputs);
        device.claim();
        Some(card)
    }
    fn open_lists(&mut self) -> Option<()> {
        let all = self.registers;
        for (list, place) in [(COMMANDS, self.lists), (ANSWERS, self.lists + 1024)] {
            all.write(list + LIST_CONTROL, 0u8);
            all.wait(|all| all.read::<u8>(list + LIST_CONTROL) & 2 == 0)?;
            all.write(list + LIST_SIZE, 2u8);
            all.write(list, place as u32);
            all.write(list + 4, (place >> 32) as u32);
        }
        // Die Lesestelle der Befehle auf 0: anfordern, bestätigt sehen, loslassen.
        all.write(COMMANDS + LIST_READ, 1u16 << 15);
        let _ = all.wait(|all| all.read::<u16>(COMMANDS + LIST_READ) >> 15 != 0);
        all.write(COMMANDS + LIST_READ, 0u16);
        all.wait(|all| all.read::<u16>(COMMANDS + LIST_READ) >> 15 == 0)?;
        all.write(COMMANDS + LIST_WRITE, 0u16);
        all.write(ANSWERS + LIST_WRITE, 1u16 << 15);
        all.write(ANSWERS + LIST_READ, 1u16);
        all.write(COMMANDS + LIST_CONTROL, 2u8);
        // Bit 0: jede Antwort im Status vermerken. QEMU liefert die nächste erst, wenn der Vermerk gelöscht ist. Einen Interrupt gibt das nicht.
        all.write(ANSWERS + LIST_CONTROL, 3u8);
        Some(())
    }
    /// Schickt einen Befehl und wartet auf die Antwort.
    fn tell(&mut self, Part(codec, node): Part, verb: u32, value: u32) -> Option<u32> {
        let all = self.registers;
        let command = codec << 28 | (node & 0x7f) << 20 | if verb < 0x700 { verb << 8 | value & 0xffff } else { verb << 8 | value & 0xff };
        let at = (usize::from(all.read::<u16>(COMMANDS + LIST_WRITE)) + 1) % ENTRIES;
        unsafe { pointer(self.lists).cast::<u32>().add(at).write_volatile(command) };
        fence(Ordering::SeqCst);
        all.write(COMMANDS + LIST_WRITE, at as u16);
        loop {
            let seen = self.seen;
            all.wait(|all| usize::from(all.read::<u16>(ANSWERS + LIST_WRITE)) % ENTRIES != seen)?;
            self.seen = (seen + 1) % ENTRIES;
            fence(Ordering::Acquire);
            let [answer, more] = unsafe { pointer(self.lists + 1024).cast::<[u32; 2]>().add(self.seen).read_volatile() };
            all.write(ANSWERS + LIST_STATUS, 5u8);
            // Bit 4: Der Baustein meldet von sich aus etwas.
            if more & 1 << 4 == 0 && more & 15 == codec {
                return Some(answer);
            }
        }
    }
    fn ask(&mut self, part: Part, what: u32) -> Option<u32> {
        self.tell(part, ASK, what)
    }
    fn children(&mut self, part: Part) -> Option<core::ops::Range<u32>> {
        let answer = self.ask(part, CHILDREN)?;
        let (first, count) = (answer >> 16 & 0x7f, answer & 0xff);
        Some(first..(first + count).min(128))
    }
    /// Die Teile, von denen dieser hier etwas bekommt
    fn links(&mut self, part: Part) -> Option<Vec<u32>> {
        let answer = self.ask(part, LINKS)?;
        let (long, count) = (answer & 0x80 != 0, (answer & 0x7f).min(MOST_LINKS));
        let (each, bits) = if long { (2, 16) } else { (4, 8) };
        let mut links: Vec<u32> = Vec::new();
        for at in (0..count).step_by(each) {
            let answer = self.tell(part, ASK_LINKS, at)?;
            for i in 0..(each as u32).min(count - at) {
                let value = answer >> (i * bits) & if long { 0xffff } else { 0xff };
                let (range, node) = (value >> (bits - 1) != 0, value & 0x7f);
                // Das oberste Bit: alle vom vorigen bis hierher
                match links.last() {
                    Some(&last) if range && last < node => links.extend(last + 1..=node),
                    _ => links.push(node),
                }
            }
        }
        links.truncate(MOST_LINKS as usize);
        Some(links)
    }
    /// Sucht in einem Baustein alle Ausgänge und verbindet sie. Liefert, ob einer dabei war.
    fn wire(&mut self, codec: u32) -> Option<bool> {
        let mut found = false;
        for group in self.children(Part(codec, 0))? {
            let group = Part(codec, group);
            // 1: Ton, sonst zum Beispiel ein Modem
            if self.ask(group, GROUP)? & 0xff != 1 {
                continue;
            }
            self.tell(group, POWER, 0)?;
            sleep_until(time::now() + 10 * MILLISECOND);
            for node in self.children(group)? {
                let pin = Part(codec, node);
                let kind = self.ask(pin, KIND)?;
                if kind >> 20 & 15 != 4 || self.ask(pin, PIN_ABILITIES)? & 1 << 4 == 0 {
                    continue;
                }
                // Wozu der Anschluss dient, hat der Hersteller des PCs eingetragen: 0 Ausgang, 1 Lautsprecher, 2 Kopfhörer.
                let usage = self.tell(pin, ASK_USE, 0)?;
                if usage >> 30 == 1 || usage >> 20 & 15 > 2 {
                    continue;
                }
                if let Some(way) = self.way(pin, kind, 0)? {
                    self.connect(codec, &way)?;
                    self.tell(pin, PIN, if usage >> 20 & 15 == 2 { 0xc0 } else { 0x40 })?;
                    self.tell(pin, AMPLIFIER, 2)?;
                    found = true;
                }
            }
        }
        Some(found)
    }
    /// Der Weg von hier bis zu einem Wandler: je Teil, der wievielte seiner Zugänge gemeint ist
    fn way(&mut self, part: Part, kind: u32, deep: usize) -> Option<Option<Vec<(u32, u32)>>> {
        // Digitale Wandler gehören zu HDMI und optischen Ausgängen.
        if kind >> 20 & 15 == 0 {
            return Some((kind & 1 << 9 == 0).then(|| vec![(part.1, 0)]));
        }
        if deep == DEEPEST || kind & 1 << 8 == 0 {
            return Some(None);
        }
        for (at, node) in self.links(part)?.into_iter().enumerate() {
            let next = Part(part.0, node);
            let kind = self.ask(next, KIND)?;
            // Nur Wandler, Mischer und Umschalter führen zurück.
            if kind >> 20 & 15 != 0 && !matches!(kind >> 20 & 15, 2 | 3) {
                continue;
            }
            if let Some(mut way) = self.way(next, kind, deep + 1)? {
                way.push((part.1, at as u32));
                return Some(Some(way));
            }
        }
        Some(None)
    }
    fn connect(&mut self, codec: u32, way: &[(u32, u32)]) -> Option<()> {
        for &(node, link) in way {
            let part = Part(codec, node);
            let kind = self.ask(part, KIND)?;
            self.tell(part, POWER, 0)?;
            match kind >> 20 & 15 {
                0 => {
                    self.tell(part, SET_FORMAT, FORMAT.into())?;
                    self.tell(part, LISTEN, STREAM << 4)?;
                }
                // Ein Mischer nimmt alle Zugänge, sonst wird einer gewählt.
                2 => {}
                _ => _ = self.tell(part, PICK_LINK, link)?,
            }
            // Eingangsverstärker auf und Ausgang so laut, wie er unverändert durchlässt
            if kind & 1 << 1 != 0 {
                self.tell(part, LEVEL, 0x7000 | link << 8)?;
            }
            if kind & 1 << 2 != 0 {
                let level = self.ask(part, LEVELS_OUT)? & 0x7f;
                self.tell(part, LEVEL, 0xb000 | level)?;
            }
        }
        Some(())
    }
    /// Meldet den Ring an, noch ohne zu spielen.
    fn prepare(&mut self) -> Option<()> {
        let (all, flow) = (self.registers, self.flow);
        all.write(flow + FLOW_CONTROL, RESET as u8);
        all.wait(|all| all.read::<u8>(flow + FLOW_CONTROL) & RESET as u8 != 0)?;
        all.write(flow + FLOW_CONTROL, 0u8);
        all.wait(|all| all.read::<u8>(flow + FLOW_CONTROL) & RESET as u8 == 0)?;
        // Die Liste der Stücke steht auf der Seite hinter Befehlen und Antworten.
        let list = self.lists + 3072;
        for at in 0..PIECES {
            let place = self.ring + (at * PIECE_BYTES) as u64;
            unsafe { pointer(list).cast::<[u32; 4]>().add(at).write_volatile([place as u32, (place >> 32) as u32, PIECE_BYTES as u32, 1]) };
        }
        fence(Ordering::SeqCst);
        all.write(flow + FLOW_LIST, list as u32);
        all.write(flow + FLOW_LIST + 4, (list >> 32) as u32);
        all.write(flow + FLOW_LENGTH, (PIECES * PIECE_BYTES) as u32);
        all.write(flow + FLOW_LAST, PIECES as u16 - 1);
        all.write(flow + FLOW_FORMAT, FORMAT);
        all.write(flow + FLOW_CONTROL + 2, (STREAM << 4) as u8);
        Some(())
    }
    pub fn run(&mut self, on: bool) {
        self.running = on;
        self.registers.write(self.flow + FLOW_CONTROL, if on { (RUN | TELL) as u8 } else { 0 });
    }
    pub fn is_running(&self) -> bool {
        self.running
    }
    /// Der Interrupt ist angekommen.
    pub fn quiet(&mut self) {
        let _: u32 = self.registers.read(CAUSE);
        self.registers.write(self.flow + FLOW_STATUS, 0x1cu8);
    }
    /// Welches Paar im Ring spielt sie gerade?
    pub fn place(&self) -> usize {
        self.registers.read::<u32>(self.flow + FLOW_PLACE) as usize / 4 % (PIECES * FRAMES)
    }
    pub fn piece(&self) -> usize {
        self.place() / FRAMES
    }
    pub fn fill(&mut self, piece: usize, sound: &[[i16; 2]; FRAMES]) {
        let place = pointer(self.ring + (piece % PIECES * PIECE_BYTES) as u64).cast::<[i16; 2]>();
        unsafe { core::ptr::copy_nonoverlapping(sound.as_ptr(), place, FRAMES) };
        fence(Ordering::SeqCst);
    }
}
const RING_ORDER: usize = 2;
const _: () = assert!(PIECES * PIECE_BYTES <= (PAGE as usize) << RING_ORDER && 3072 + 16 * PIECES <= PAGE as usize);
