// SPDX-License-Identifier: GPL-2.0-or-later
//! Zählt für den Netzwerkverlauf mit, wer wie viel mit wem austauscht. Nie Inhalte, nur Mengen und Gegenstellen.
//!
//! Der Platz steht fest: Beim Zählen wird kein Speicher angefordert. Wer nicht aufgezeichnet wird, kostet einen Vergleich.
use alloc::{string::String, vec::Vec};

/// So viele Prozesse werden gleichzeitig gezählt, weitere nicht.
pub const MOST_WATCHED: usize = 256;
/// Paare aus Prozess und Gegenstelle bis zum nächsten Abholen. Was nicht mehr hineinpasst, zählt ohne Gegenstelle.
pub const SLOTS: usize = 512;
/// So viele Plätze werden für ein Paar höchstens angesehen.
const PROBES: usize = 8;
pub const MOST_NAMES: usize = 512;

#[derive(Clone, Copy, Default)]
struct Slot {
    /// 0 = frei
    owner: u32,
    ip: u128,
    moved: [u64; 2],
}
struct Known {
    owner: u32,
    ip: u128,
    name: String,
}
/// Was seit dem letzten Abholen zusammenkam: empfangen, gesendet. `ip` 0 = mehrere, die keinen eigenen Platz hatten
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Moved {
    pub owner: u32,
    pub ip: u128,
    /// Leer, wenn der Prozess nie nach einem Namen dafür gefragt hat
    pub name: String,
    pub moved: [u64; 2],
}
#[derive(Default)]
pub struct Meter {
    /// Nach Nummer geordnet, dahinter, was keinen Platz hatte
    watched: Vec<(u32, [u64; 2])>,
    slots: Vec<Slot>,
    /// Aus den Antworten der Nameserver, zuletzt gebrauchte hinten
    names: Vec<Known>,
}
impl Meter {
    /// Ab jetzt zählen.
    pub fn watch(&mut self, owner: u32) {
        if self.slots.is_empty() {
            self.slots = alloc::vec![Slot::default(); SLOTS];
            self.watched.reserve_exact(MOST_WATCHED);
        }
        if let (Err(at), true) = (self.find(owner), owner != 0 && self.watched.len() < MOST_WATCHED) {
            self.watched.insert(at, (owner, [0; 2]));
        }
    }
    /// Nicht mehr zählen. Was noch nicht abgeholt ist, fällt weg. Nach dem letzten ist auch der Speicher wieder frei.
    pub fn unwatch(&mut self, owner: u32) {
        if let Ok(at) = self.find(owner) {
            self.watched.remove(at);
            self.slots.iter_mut().filter(|slot| slot.owner == owner).for_each(|slot| *slot = Slot::default());
            self.names.retain(|known| known.owner != owner);
        }
        if self.watched.is_empty() {
            *self = Meter::default();
        }
    }
    fn find(&self, owner: u32) -> Result<usize, usize> {
        self.watched.binary_search_by_key(&owner, |one| one.0)
    }
    pub fn watches(&self, owner: u32) -> bool {
        !self.watched.is_empty() && self.find(owner).is_ok()
    }
    /// `way`: 0 empfangen, 1 gesendet
    pub fn add(&mut self, owner: u32, ip: u128, way: usize, count: usize) {
        let Ok(at) = self.find(owner) else { return };
        let mixed = (ip as u64 ^ (ip >> 64) as u64 ^ u64::from(owner) << 32).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let first = (mixed >> 48) as usize;
        for step in 0..PROBES {
            let slot = &mut self.slots[(first + step) % SLOTS];
            if slot.owner == 0 {
                (slot.owner, slot.ip) = (owner, ip);
            }
            if (slot.owner, slot.ip) == (owner, ip) {
                slot.moved[way] += count as u64;
                return;
            }
        }
        self.watched[at].1[way] += count as u64;
    }
    /// Ein Nameserver hat diesem Prozess geantwortet.
    pub fn learn(&mut self, owner: u32, name: &str, addresses: &[u128]) {
        for &ip in addresses {
            self.names.retain(|known| (known.owner, known.ip) != (owner, ip));
            if self.names.len() >= MOST_NAMES {
                self.names.remove(0);
            }
            self.names.push(Known { owner, ip, name: name.into() });
        }
    }
    fn name(&mut self, owner: u32, ip: u128) -> String {
        let Some(at) = self.names.iter().position(|known| (known.owner, known.ip) == (owner, ip)) else { return String::new() };
        self.names[at..].rotate_left(1);
        self.names.last().map(|known| known.name.clone()).unwrap_or_default()
    }
    /// Gibt alles heraus und beginnt von vorn.
    pub fn take(&mut self) -> Vec<Moved> {
        let mut all: Vec<Moved> = self.watched.iter_mut().filter(|one| one.1 != [0; 2])
            .map(|one| Moved { owner: one.0, ip: 0, name: String::new(), moved: core::mem::take(&mut one.1) }).collect();
        for at in 0..self.slots.len() {
            let slot = core::mem::take(&mut self.slots[at]);
            if slot.owner != 0 {
                let name = self.name(slot.owner, slot.ip);
                all.push(Moved { owner: slot.owner, ip: slot.ip, name, moved: slot.moved });
            }
        }
        all
    }
}
