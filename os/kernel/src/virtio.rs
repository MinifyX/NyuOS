// SPDX-License-Identifier: GPL-2.0-or-later
//! Treiber für VirtIO-Datenträger (Virtual I/O Device, Version 1.x, OASIS). Die Netzwerkkarte steht in `net`.
//!
//! Mehrere Threads können gleichzeitig Aufträge stellen. Jeder schläft, bis der
//! Interrupt seinen Auftrag als erledigt meldet.
use crate::{interrupts::DISK, memory::{frames, pointer, PAGE}, pci::{self, Device},
    scheduler::{self, Event, Mutex}, sync::SpinLock, time::{self, SECOND}};
use core::sync::atomic::{fence, AtomicPtr, AtomicU16, AtomicU64, Ordering};
use nt::Status;

macro_rules! read {
    ($place:expr) => { unsafe { (&raw const $place).read_volatile() } };
}
macro_rules! write {
    ($place:expr, $value:expr) => { unsafe { (&raw mut $place).write_volatile($value) } };
}

pub mod gpu;
pub mod net;

pub const SECTOR: usize = 512;
/// Größtes Stück pro Auftrag, eine Zweierpotenz von Seiten.
pub const MAX_READ: usize = 128 * 1024;
const BUFFER_ORDER: usize = (MAX_READ / PAGE as usize).ilog2() as usize;

/// Gleichzeitige Aufträge. Jeder hat drei feste Einträge in der Warteschlange.
const SLOTS: usize = 8;
const QUEUE: usize = 32;
/// So lange darf der Datenträger für eine Antwort brauchen. Nur Tests ändern das.
pub static TIMEOUT: AtomicU64 = AtomicU64::new(10 * SECOND);
fn deadline() -> u64 {
    time::now() + TIMEOUT.load(Ordering::Relaxed)
}

const VENDOR_CAPABILITY: u32 = 0x09;
const STATUS_ACKNOWLEDGE: u8 = 1;
const STATUS_DRIVER: u8 = 2;
const STATUS_READY: u8 = 4;
const STATUS_FEATURES: u8 = 8;
/// Aufbau nach Version 1, ohne Altlasten.
const VERSION_1: u32 = 1; // Bit 32
/// Der Datenträger ist nur lesbar.
const READ_ONLY: u32 = 1 << 5;
/// Er hat einen Zwischenspeicher, den man leeren kann.
const FLUSH: u32 = 1 << 9;

/// Art eines Auftrags
const IN: u32 = 0;
const OUT: u32 = 1;
const SYNC: u32 = 4;

#[repr(C)]
struct Common {
    device_feature_select: u32,
    device_feature: u32,
    driver_feature_select: u32,
    driver_feature: u32,
    config_vector: u16,
    queues: u16,
    status: u8,
    generation: u8,
    queue_select: u16,
    queue_size: u16,
    queue_vector: u16,
    queue_enable: u16,
    queue_notify: u16,
    queue_address: [[u32; 2]; 3],
}

#[repr(C)]
struct Descriptor {
    address: u64,
    length: u32,
    flags: u16,
    next: u16,
}
const NEXT: u16 = 1;
const DEVICE_WRITES: u16 = 2;

#[repr(C)]
struct Available<const N: usize> {
    flags: u16,
    index: AtomicU16,
    ring: [u16; N],
}
#[repr(C)]
struct Used<const N: usize> {
    flags: u16,
    index: AtomicU16,
    ring: [[u32; 2]; N],
}

#[repr(C)]
struct Request {
    kind: u32,
    reserved: u32,
    sector: u64,
    status: u8,
}

/// Alles, was Treiber und Gerät gemeinsam benutzen, auf einer Seite.
#[repr(C)]
struct Shared {
    descriptors: [Descriptor; QUEUE],
    available: Available<QUEUE>,
    used: Used<QUEUE>,
    requests: [Request; SLOTS],
}
const _: () = assert!(size_of::<Shared>() <= PAGE as usize);

struct Slots {
    /// Ein Bit pro freiem Platz.
    free: u32,
    /// Aufträge, auf deren Antwort niemand mehr wartet. Solange es welche gibt, gilt der
    /// Datenträger als gestört.
    abandoned: u32,
    /// Bis hierhin sind die Antworten des Geräts verarbeitet.
    seen: u16,
    /// Laufende Aufträge, seit wann es welche gibt, und wie lange es insgesamt schon welche gab
    running: u32,
    since: u64,
    busy: u64,
}
/// Der wievielte Datenträger ist das?
pub fn number(disk: &'static Disk) -> u32 {
    found().position(|other| core::ptr::eq(other, disk)).map_or(u32::MAX, |at| at as u32)
}
/// Für den Datenträger mit dem System: Größe, gelesen, geschrieben in Bytes, beschäftigt in Nanosekunden
pub fn usage() -> [u64; 4] {
    let Some(disk) = found().next() else { return [0; 4] };
    let slots = disk.slots.lock();
    let busy = slots.busy + if slots.running > 0 { time::now().saturating_sub(slots.since) } else { 0 };
    let [read, written] = disk.moved.each_ref().map(|moved| moved.load(Ordering::Relaxed));
    [disk.sectors * SECTOR as u64, read, written, busy]
}

pub struct Disk {
    shared: *mut Shared,
    notify: *mut u16,
    pub sectors: u64,
    pub read_only: bool,
    can_flush: bool,
    /// Zielspeicher pro Platz. Das Gerät schreibt nie direkt in fremden Speicher.
    buffers: [u64; SLOTS],
    slots: SpinLock<Slots>,
    /// Gelesene und geschriebene Bytes
    moved: [AtomicU64; 2],
    done: [Event; SLOTS],
    slot_free: Event,
    /// Nur wer das hält, darf einen Platz nehmen. So geht es streng der Reihe nach, und
    /// wichtige Threads können andere nicht dauerhaft verdrängen.
    turn: Mutex<()>,
}
unsafe impl Send for Disk {}
unsafe impl Sync for Disk {}

/// Mehr Datenträger nehmen wir nicht in Betrieb, jeder braucht eigenen Speicher.
const MOST_DISKS: usize = 8;
/// Der Reihe nach, wie sie gefunden wurden
static FOUND: [AtomicPtr<Disk>; MOST_DISKS] = [const { AtomicPtr::new(core::ptr::null_mut()) }; MOST_DISKS];
fn found() -> impl Iterator<Item = &'static Disk> {
    FOUND.iter().map_while(|disk| unsafe { disk.load(Ordering::Acquire).as_ref() })
}

/// Nimmt alle Datenträger in Betrieb. Fällt der erste aus, rückt kein anderer nach: Der Platz bleibt `None`.
pub fn init() -> alloc::vec::Vec<Option<&'static Disk>> {
    let mut places = FOUND.iter();
    pci::devices().filter(|&(_, id)| matches!(id, 0x1042_1af4 | 0x1001_1af4)).take(MOST_DISKS).map(|(device, _)| {
        let disk: &'static Disk = alloc::boxed::Box::leak(alloc::boxed::Box::new(start(device)?));
        places.next()?.store((&raw const *disk).cast_mut(), Ordering::Release);
        device.claim();
        Some(disk)
    }).collect()
}

/// Zugang zu einem Gerät, gleich für alle Arten
struct Transport {
    common: *mut Common,
    notify: *mut u8,
    notify_length: u32,
    /// Abstand der Stellen zum Anstoßen, je Warteschlange
    notify_step: u32,
    config: *mut u8,
    /// Angebotene unter den gewünschten Merkmalen, ab jetzt eingeschaltet
    features: u32,
}
impl Transport {
    /// Setzt das Gerät zurück und einigt sich auf Merkmale. `config` = so viele Bytes braucht der Treiber davon.
    fn open(device: Device, vector: usize, wanted: u32, config: u32) -> Option<Self> {
        device.enable(vector)?;
        let area = |wanted: u8, length: u32| {
            let (_, at) = device.capabilities()
                .find(|&(kind, at)| kind == VENDOR_CAPABILITY && device.byte(at + 3) == wanted)?;
            if device.read(at + 12) < length {
                return None;
            }
            Some((device.map(device.byte(at + 4).into(), device.read(at + 8),
                device.read(at + 12).min(1 << 16))?, at))
        };
        let common = area(1, size_of::<Common>() as u32)?.0.cast::<Common>();
        let (notify, notify_at) = area(2, 2)?;
        let config = area(4, config)?.0;

        // Zurücksetzen und warten, bis das Gerät fertig ist.
        write!((*common).status, 0);
        let deadline = time::now() + SECOND;
        while read!((*common).status) != 0 {
            if time::now() > deadline {
                return None;
            }
        }
        let status = STATUS_ACKNOWLEDGE | STATUS_DRIVER;
        write!((*common).status, status);
        write!((*common).device_feature_select, 1);
        if read!((*common).device_feature) & VERSION_1 == 0 {
            return None;
        }
        write!((*common).device_feature_select, 0);
        let features = read!((*common).device_feature) & wanted;
        for (select, features) in [(0, features), (1, VERSION_1)] {
            write!((*common).driver_feature_select, select);
            write!((*common).driver_feature, features);
        }
        write!((*common).status, status | STATUS_FEATURES);
        if read!((*common).status) & STATUS_FEATURES == 0 {
            return None;
        }
        write!((*common).config_vector, u16::MAX);
        Some(Transport { common, notify, notify_length: device.read(notify_at + 12).min(1 << 16),
            notify_step: device.read(notify_at + 16), config, features })
    }
    /// Richtet eine Warteschlange ein. Liefert die Stelle zum Anstoßen.
    fn queue(&self, index: u16, size: usize, parts: [u64; 3]) -> Option<*mut u16> {
        let common = self.common;
        write!((*common).queue_select, index);
        if usize::from(read!((*common).queue_size)) < size {
            return None;
        }
        write!((*common).queue_size, size as u16);
        write!((*common).queue_vector, 0);
        if read!((*common).queue_vector) != 0 {
            return None;
        }
        for (i, address) in parts.into_iter().enumerate() {
            write!((*common).queue_address[i][0], address as u32);
            write!((*common).queue_address[i][1], (address >> 32) as u32);
        }
        let offset = u64::from(read!((*common).queue_notify)) * u64::from(self.notify_step);
        if offset + 2 > self.notify_length.into() {
            return None;
        }
        write!((*common).queue_enable, 1);
        Some(unsafe { self.notify.add(offset as usize) }.cast())
    }
    fn ready(&self) {
        let common = self.common;
        write!((*common).status, STATUS_ACKNOWLEDGE | STATUS_DRIVER | STATUS_FEATURES | STATUS_READY);
    }
}

fn start(device: Device) -> Option<Disk> {
    let transport = Transport::open(device, DISK, READ_ONLY | FLUSH, 8)?;
    let page = frames::allocate(0)?;
    let parts = [
        core::mem::offset_of!(Shared, descriptors),
        core::mem::offset_of!(Shared, available),
        core::mem::offset_of!(Shared, used),
    ];
    let mut buffers = [0; SLOTS];
    for buffer in &mut buffers {
        *buffer = frames::allocate(BUFFER_ORDER)?;
    }
    let notify = transport.queue(0, QUEUE, parts.map(|offset| page + offset as u64))?;
    transport.ready();
    let config = transport.config.cast::<u32>();
    let sectors = u64::from(read!(*config)) | u64::from(read!(*config.add(1))) << 32;
    Some(Disk {
        shared: pointer(page).cast(),
        notify,
        sectors,
        read_only: transport.features & READ_ONLY != 0,
        can_flush: transport.features & FLUSH != 0,
        buffers,
        slots: SpinLock::new(Slots { free: (1 << SLOTS) - 1, abandoned: 0, seen: 0, running: 0, since: 0, busy: 0 }),
        moved: [const { AtomicU64::new(0) }; 2],
        done: [const { Event::new(false) }; SLOTS],
        slot_free: Event::new(false),
        turn: Mutex::new(()),
    })
}

/// Aus dem Interrupt: Threads wecken, deren Aufträge fertig sind.
pub fn interrupt() {
    // Alle teilen sich diesen Interrupt.
    for disk in found() {
        disk.collect(&mut disk.slots.lock());
    }
    scheduler::tick();
}

impl Disk {
    /// Verarbeitet neue Antworten. Wechselt selbst nicht den Thread, siehe `Event::set`.
    fn collect(&self, slots: &mut Slots) {
        let used = unsafe { &(*self.shared).used };
        let index = used.index.load(Ordering::Acquire);
        // Das Gerät ist nicht vertrauenswürdig: höchstens so viele, wie es Plätze gibt.
        for _ in 0..SLOTS {
            if slots.seen == index {
                break;
            }
            let first = read!(used.ring[usize::from(slots.seen) % QUEUE][0]) as usize;
            slots.seen = slots.seen.wrapping_add(1);
            let slot = first / 3;
            if first % 3 != 0 || slot >= SLOTS {
                continue;
            }
            if slots.abandoned & 1 << slot != 0 {
                // Verspätet, aber jetzt benutzt das Gerät den Puffer nicht mehr.
                slots.abandoned &= !(1 << slot);
                slots.free |= 1 << slot;
                self.slot_free.set();
            } else {
                self.done[slot].set();
            }
        }
    }

    /// Liest ganze Sektoren und gibt sie an `sink`. So kommen Daten mit einer einzigen
    /// Kopie bis ins Programm.
    pub fn read(&self, sector: u64, count: usize,
        sink: impl FnOnce(&[u8]) -> Result<(), Status>) -> Result<(), Status> {
        self.check(sector, count)?;
        self.with_slot(|slot, buffer| {
            self.transfer(slot, IN, sector, count * SECTOR)?;
            sink(&buffer[..count * SECTOR])
        })
    }

    /// Schreibt ganze Sektoren, `fill` legt den Inhalt bereit. Scheitert es, wird nichts
    /// geschrieben.
    pub fn write(&self, sector: u64, count: usize,
        fill: impl FnOnce(&mut [u8]) -> Result<(), Status>) -> Result<(), Status> {
        if self.read_only {
            return Err(Status::MEDIA_WRITE_PROTECTED);
        }
        self.check(sector, count)?;
        self.with_slot(|slot, buffer| {
            fill(&mut buffer[..count * SECTOR])?;
            self.transfer(slot, OUT, sector, count * SECTOR)
        })
    }

    /// Kehrt zurück, wenn alles bisher Geschriebene einen Stromausfall übersteht.
    pub fn flush(&self) -> Result<(), Status> {
        if !self.can_flush || self.read_only {
            return Ok(());
        }
        self.with_slot(|slot, _| self.transfer(slot, SYNC, 0, 0))
    }

    fn check(&self, sector: u64, count: usize) -> Result<(), Status> {
        let end = sector.checked_add(count as u64).ok_or(Status::INVALID_PARAMETER)?;
        if count == 0 || count > MAX_READ / SECTOR || end > self.sectors {
            return Err(Status::INVALID_PARAMETER);
        }
        Ok(())
    }

    /// Belegt einen Platz samt Puffer für einen Auftrag.
    fn with_slot(&self, work: impl FnOnce(usize, &mut [u8]) -> Result<(), Status>) -> Result<(), Status> {
        let slot = self.take_slot()?;
        let buffer = unsafe { core::slice::from_raw_parts_mut(pointer(self.buffers[slot]), MAX_READ) };
        {
            let mut slots = self.slots.lock();
            if slots.running == 0 {
                slots.since = time::now();
            }
            slots.running += 1;
        }
        let result = work(slot, buffer);
        {
            let mut slots = self.slots.lock();
            slots.running -= 1;
            if slots.running == 0 {
                slots.busy += time::now().saturating_sub(slots.since);
            }
        }
        if result == Err(Status::IO_TIMEOUT) {
            return result; // der Platz bleibt belegt, siehe `transfer`
        }
        self.slots.lock().free |= 1 << slot;
        self.slot_free.signal();
        result
    }

    fn take_slot(&self) -> Result<usize, Status> {
        let _turn = self.turn.lock();
        loop {
            {
                let mut slots = self.slots.lock();
                if slots.abandoned != 0 {
                    return Err(Status::IO_DEVICE_ERROR);
                }
                let slot = slots.free.trailing_zeros() as usize;
                if slot < SLOTS {
                    slots.free &= !(1 << slot);
                    return Ok(slot);
                }
            }
            self.slot_free.wait(deadline());
        }
    }

    #[cfg(feature = "selftest")]
    pub fn system() -> &'static Disk {
        found().next().expect("Kein Datenträger")
    }
    /// Sind alle Plätze zurück?
    #[cfg(feature = "selftest")]
    pub fn idle(&self) -> bool {
        let slots = self.slots.lock();
        slots.free == (1 << SLOTS) - 1 && slots.abandoned == 0
    }

    fn transfer(&self, slot: usize, kind: u32, sector: u64, length: usize) -> Result<(), Status> {
        let shared = self.shared;
        self.done[slot].reset();
        let request = unsafe { &raw mut (*shared).requests[slot] };
        write!(*request, Request { kind, reserved: 0, sector, status: 0xff });
        let physical = crate::memory::physical(request.cast());
        let status = physical + core::mem::offset_of!(Request, status) as u64;
        let first = 3 * slot;
        // Beim Leeren des Zwischenspeichers gibt es keine Daten, der mittlere Eintrag entfällt.
        let skip = if length == 0 { 2 } else { 1 };
        let direction = if kind == IN { DEVICE_WRITES } else { 0 };
        for (i, (address, length, flags, next)) in [
            (physical, 16, NEXT, skip),
            (self.buffers[slot], length as u32, NEXT | direction, 2),
            (status, 1, DEVICE_WRITES, 0),
        ].into_iter().enumerate() {
            write!((*shared).descriptors[first + i],
                Descriptor { address, length, flags, next: (first + next) as u16 });
        }
        {
            let _lock = self.slots.lock();
            let available = unsafe { &raw mut (*shared).available };
            let index = unsafe { &(*available).index };
            let at = index.load(Ordering::Relaxed);
            write!((*available).ring[usize::from(at) % QUEUE], first as u16);
            index.store(at.wrapping_add(1), Ordering::Release);
            fence(Ordering::SeqCst);
            unsafe { self.notify.write_volatile(0) };
        }
        if !self.done[slot].wait(deadline()) {
            // Vielleicht ging nur der Interrupt verloren oder die VM stand still.
            let arrived = {
                let mut slots = self.slots.lock();
                self.collect(&mut slots);
                let arrived = self.done[slot].reset();
                if !arrived {
                    // Das Gerät könnte später noch in den Puffer schreiben. Der Platz
                    // bleibt deshalb belegt, bis die Antwort doch noch kommt.
                    slots.abandoned |= 1 << slot;
                }
                arrived
            };
            self.slot_free.signal(); // Wartende sollen die Störung bemerken
            if !arrived {
                return Err(Status::IO_TIMEOUT);
            }
        }
        fence(Ordering::Acquire);
        match read!((*request).status) {
            0 => {
                self.moved[usize::from(kind != IN)].fetch_add(length as u64, Ordering::Relaxed);
                Ok(())
            }
            _ => Err(Status::IO_DEVICE_ERROR),
        }
    }
}
