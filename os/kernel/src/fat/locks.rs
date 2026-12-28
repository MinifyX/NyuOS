// SPDX-License-Identifier: GPL-2.0-or-later
//! Gesperrte Teile einer Datei (`LockFile`). Datenbanken wie SQLite sprechen sich darüber ab.
//! Wer eine Datei in den Speicher abbildet, merkt davon nichts, genau wie bei Windows.
use super::File;
use crate::scheduler::{Event, Mutex, FOREVER};
use alloc::vec::Vec;
use nt::Status;

/// Mehr Sperren bekommt eine Datei nicht. Jede Prüfung geht alle durch.
const MOST: usize = 4096;

/// Wem eine Sperre gehört: über welche Öffnung, welcher Prozess und mit welchem Schlüssel
#[derive(Clone, Copy, PartialEq)]
struct Owner {
    file: usize,
    process: u64,
    key: u32,
}
#[derive(Clone, Copy, PartialEq)]
struct Lock {
    start: u64,
    length: u64,
    exclusive: bool,
    owner: Owner,
}
impl Lock {
    /// Liegt eine ohne Länge genau an einer Grenze, stört sie nicht.
    fn touches(&self, start: u64, length: u64) -> bool {
        u128::from(start) < u128::from(self.start) + u128::from(self.length) && u128::from(self.start) < u128::from(start) + u128::from(length)
    }
}
pub(super) struct Locks {
    held: Mutex<Vec<Lock>>,
    /// Es ist etwas frei geworden.
    freed: Event,
}
impl Locks {
    pub const fn new() -> Self {
        Locks { held: Mutex::new(Vec::new()), freed: Event::new(true) }
    }
    /// Die Datei wird geschlossen, mit ihr gehen ihre Sperren.
    pub fn close(&self, file: &File) {
        let mut held = self.held.lock();
        let before = held.len();
        held.retain(|lock| lock.owner.file != file as *const File as usize);
        if held.len() != before {
            self.freed.set();
        }
    }
}

impl File {
    fn owner(&self, process: u64, key: u32) -> Owner {
        Owner { file: self as *const File as usize, process, key }
    }
    /// Sperrt einen Teil. Er darf hinter dem Ende der Datei liegen. `wait`: notfalls warten, bis er frei ist.
    pub fn lock_part(&self, process: u64, key: u32, start: u64, length: u64, exclusive: bool, wait: bool) -> Result<(), Status> {
        if self.is_directory() {
            return Err(Status::INVALID_PARAMETER);
        }
        if length != 0 && start.checked_add(length - 1).is_none() {
            return Err(Status::INVALID_LOCK_RANGE);
        }
        let new = Lock { start, length, exclusive, owner: self.owner(process, key) };
        let locks = &self.node.locks;
        loop {
            let mut held = locks.held.lock();
            // Eine geteilte verträgt sich mit anderen geteilten und mit der eigenen ausschließlichen.
            if !held.iter().any(|old| old.touches(start, length) && (exclusive || old.exclusive && old.owner != new.owner)) {
                if held.len() >= MOST || held.try_reserve(1).is_err() {
                    return Err(Status::INSUFFICIENT_RESOURCES);
                }
                held.push(new);
                return Ok(());
            }
            if !wait {
                return Err(Status::LOCK_NOT_GRANTED);
            }
            let turn = locks.freed.turn();
            drop(held);
            if !locks.freed.wait_change(turn, FOREVER) {
                return Err(Status::PROCESS_IS_TERMINATING);
            }
        }
    }
    /// Gibt genau einen gesperrten Teil wieder frei, die ausschließliche Sperre zuerst.
    pub fn unlock_part(&self, process: u64, key: u32, start: u64, length: u64) -> Result<(), Status> {
        let locks = &self.node.locks;
        let mut held = locks.held.lock();
        let at = [true, false].into_iter().find_map(|exclusive| {
            let wanted = Lock { start, length, exclusive, owner: self.owner(process, key) };
            held.iter().position(|lock| *lock == wanted)
        });
        held.remove(at.ok_or(Status::RANGE_NOT_LOCKED)?);
        locks.freed.set();
        Ok(())
    }
    /// Lesen darf man, was kein anderer ausschließlich hält. Schreiben darf in eine geteilte Sperre niemand.
    pub fn check_locks(&self, process: u64, start: u64, length: u64, write: bool) -> Result<(), Status> {
        let owner = self.owner(process, 0);
        let refused = self.node.locks.held.lock().iter().any(|lock| lock.touches(start, length)
            && if lock.exclusive { lock.owner != owner } else { write });
        if refused { Err(Status::FILE_LOCK_CONFLICT) } else { Ok(()) }
    }
}
