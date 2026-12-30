// SPDX-License-Identifier: GPL-2.0-or-later
//! Netzwerkkarte: schickt und holt nur fertige Rahmen. Was darin steht, entscheidet `network`.
use super::{Available, Descriptor, Transport, Used, DEVICE_WRITES};
use crate::{devices, interrupts::NETWORK, memory::{frames, pointer, PAGE}, network, pci};
use core::sync::atomic::{fence, Ordering};
use netz::wire::{Mac, FRAME};

const RING: usize = 128;
const BUFFER: usize = 2048;
const BUFFERS_ORDER: usize = (RING * BUFFER / PAGE as usize).ilog2() as usize;
/// Vor jedem Rahmen steht ein Kopf für Sonderwünsche, die wir nicht haben.
const HEAD: usize = 12;
/// Die Karte kennt ihre Adresse.
const HAS_MAC: u32 = 1 << 5;
/// Hinter der Adresse steht, ob ein Kabel steckt.
const HAS_STATUS: u32 = 1 << 16;

#[repr(C)]
struct Shared {
    descriptors: [Descriptor; RING],
    available: Available<RING>,
    used: Used<RING>,
}
const _: () = assert!(size_of::<Shared>() <= PAGE as usize && HEAD + FRAME <= BUFFER);

/// Eine Richtung. Jeder Eintrag hat seinen festen Puffer.
struct Queue {
    shared: *mut Shared,
    buffers: u64,
    notify: *mut u16,
    index: u16,
    seen: u16,
}
impl Queue {
    fn new(transport: &Transport, index: u16) -> Option<Self> {
        let page = frames::allocate(0)?;
        let buffers = frames::allocate(BUFFERS_ORDER)?;
        let parts = [
            core::mem::offset_of!(Shared, descriptors),
            core::mem::offset_of!(Shared, available),
            core::mem::offset_of!(Shared, used),
        ];
        let notify = transport.queue(index, RING, parts.map(|offset| page + offset as u64))?;
        Some(Queue { shared: pointer(page).cast(), buffers, notify, index, seen: 0 })
    }
    fn buffer(&self, slot: usize) -> *mut u8 {
        pointer(self.buffers + (slot * BUFFER) as u64)
    }
    /// Gibt dem Gerät einen Puffer.
    fn give(&self, slot: usize, length: usize, flags: u16) {
        let shared = self.shared;
        let address = self.buffers + (slot * BUFFER) as u64;
        write!((*shared).descriptors[slot], Descriptor { address, length: length as u32, flags, next: 0 });
        let index = unsafe { &(*shared).available.index };
        let at = index.load(Ordering::Relaxed);
        write!((*shared).available.ring[usize::from(at) % RING], slot as u16);
        index.store(at.wrapping_add(1), Ordering::Release);
    }
    fn announce(&self) {
        fence(Ordering::SeqCst);
        unsafe { self.notify.write_volatile(self.index) };
    }
    /// Der nächste Puffer, mit dem das Gerät fertig ist, und die gemeldete Länge. Beides ist nur seine Behauptung.
    fn done(&mut self) -> Option<(usize, usize)> {
        let used = unsafe { &(*self.shared).used };
        if used.index.load(Ordering::Acquire) == self.seen {
            return None;
        }
        let [slot, length] = read!(used.ring[usize::from(self.seen) % RING]);
        self.seen = self.seen.wrapping_add(1);
        Some((slot as usize, length as usize))
    }
}

pub struct Card {
    key: u64,
    mac: Mac,
    /// Das unterste Bit: Ein Kabel steckt. `None`: Das Gerät sagt es nicht.
    status: Option<*const u16>,
    incoming: Queue,
    outgoing: Queue,
    /// Ein Bit je Puffer, den gerade das Gerät hat. Doppelt gemeldete zählen so nicht.
    lent: [u128; 2],
}
unsafe impl Send for Card {}
const _: () = assert!(RING == 128);

pub fn knows(id: u32) -> bool {
    matches!(id, 0x1041_1af4 | 0x1000_1af4)
}

impl Card {
    /// Sucht die erste Karte und nimmt sie in Betrieb.
    pub fn find() -> Option<Self> {
        let (device, id) = pci::devices().find(|&(_, id)| knows(id))?;
        let transport = Transport::open(device, NETWORK, HAS_MAC | HAS_STATUS, 6)?;
        if transport.features & HAS_MAC == 0 {
            return None;
        }
        let mac = core::array::from_fn(|i| read!(*transport.config.add(i)));
        let (incoming, outgoing) = (Queue::new(&transport, 0)?, Queue::new(&transport, 1)?);
        let status = (transport.features & HAS_STATUS != 0).then(|| transport.config.wrapping_add(6).cast_const().cast());
        transport.ready();
        (0..RING).for_each(|slot| incoming.give(slot, BUFFER, DEVICE_WRITES));
        incoming.announce();
        device.claim();
        Some(Card { key: devices::card_key(device.place(), id), mac, status, incoming, outgoing, lent: [u128::MAX, 0] })
    }
}
impl network::Card for Card {
    fn name(&self) -> &'static str {
        "VirtIO"
    }
    fn key(&self) -> u64 {
        self.key
    }
    fn mac(&self) -> Mac {
        self.mac
    }
    /// Filtern soll das Gerät nichts, denn darum haben wir es nicht gebeten. Dann gibt es alles weiter, und der Paketstapel sortiert aus.
    fn listen_to(&mut self, _mac: Mac) {}
    fn cable(&mut self) -> bool {
        self.status.is_none_or(|status| unsafe { status.read_volatile() } & 1 != 0)
    }
    /// Kopiert den nächsten Rahmen heraus. Erst danach wird er gelesen, das Gerät kann ihn dann nicht mehr ändern.
    fn receive(&mut self, into: &mut [u8; FRAME]) -> Option<usize> {
        for _ in 0..RING {
            let (slot, length) = self.incoming.done()?;
            if slot >= RING || self.lent[0] & 1 << slot == 0 {
                continue;
            }
            let length = length.min(BUFFER).saturating_sub(HEAD);
            if length <= FRAME {
                unsafe { core::ptr::copy_nonoverlapping(self.incoming.buffer(slot).add(HEAD), into.as_mut_ptr(), length) };
            }
            self.incoming.give(slot, BUFFER, DEVICE_WRITES);
            self.incoming.announce();
            if (1..=FRAME).contains(&length) {
                return Some(length);
            }
        }
        None
    }
    fn can_send(&mut self) -> bool {
        for _ in 0..RING {
            let Some((slot, _)) = self.outgoing.done() else { break };
            if slot < RING {
                self.lent[1] &= !(1 << slot);
            }
        }
        self.lent[1] != u128::MAX
    }
    fn send(&mut self, frame: &[u8]) {
        let slot = self.lent[1].trailing_ones() as usize;
        if slot >= RING || frame.len() > FRAME {
            return;
        }
        self.lent[1] |= 1 << slot;
        unsafe {
            let buffer = self.outgoing.buffer(slot);
            buffer.write_bytes(0, HEAD);
            core::ptr::copy_nonoverlapping(frame.as_ptr(), buffer.add(HEAD), frame.len());
        }
        self.outgoing.give(slot, HEAD + frame.len(), 0);
        self.outgoing.announce();
    }
}
