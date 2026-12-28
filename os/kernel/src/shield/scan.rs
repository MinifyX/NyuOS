// SPDX-License-Identifier: GPL-2.0-or-later
//! Prüfen auf Wunsch: geht Ordner durch und stellt jede Datei an, die noch kein Ergebnis hat. Es sieht nur, was auch der sehen darf, der es wollte.
use super::{is_excepted, order, save, verdict, ON, SETTINGS};
use crate::{accounts, fat::{self, Request}, scheduler::{self, Mutex, FOREVER, NORMAL}, security::Token, time::SystemTime};
use alloc::{format, string::String, vec, vec::Vec};
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use nt::{access::{FILE_READ_DATA}, shield::*, Status};

static RUNNING: AtomicBool = AtomicBool::new(false);
static STOP: AtomicBool = AtomicBool::new(false);
static FILES: AtomicU64 = AtomicU64::new(0);
static FINDS: AtomicU64 = AtomicU64::new(0);
/// Tiefer verschachtelt niemand, und ein kaputter Datenträger könnte sich im Kreis drehen.
const DEEPEST: usize = 64;
static TURN: Mutex<()> = Mutex::new(());

/// Läuft eine, wie viele Dateien und Funde hat sie oder hatte die letzte?
pub fn state() -> (bool, u64, u64) {
    (RUNNING.load(Relaxed), FILES.load(Relaxed), FINDS.load(Relaxed))
}
pub fn stop() {
    STOP.store(true, Relaxed);
}
pub fn begin(kind: u64, folder: &str, who: &Token) -> Result<(), Status> {
    if !ON.load(Relaxed) {
        return Err(Status::DEVICE_NOT_READY);
    }
    let home = accounts::current().home();
    let folders: Vec<String> = match kind {
        SCAN_QUICK => ["Desktop", "Downloads", r"AppData\Local\Temp", r"AppData\Roaming", r"AppData\Local\Programs"].iter().map(|name| format!("{home}\\{name}")).collect(),
        SCAN_ALL => fat::places().iter().map(|place| format!("{}:", char::from(place.0))).collect(),
        SCAN_FOLDER if folder.len() >= 2 => vec![folder.trim_end_matches('\\').into()],
        _ => return Err(Status::INVALID_PARAMETER),
    };
    let _turn = TURN.lock();
    if RUNNING.swap(true, Relaxed) {
        return Err(Status::DEVICE_BUSY);
    }
    STOP.store(false, Relaxed);
    FILES.store(0, Relaxed);
    FINDS.store(0, Relaxed);
    let (who, user) = (who.acting(None), accounts::current().id);
    let work = move || {
        walk(folders, &who, user);
        if !STOP.load(Relaxed) {
            SETTINGS.lock().scanned = SystemTime::now().0;
            let _ = save();
        }
        RUNNING.store(false, Relaxed);
    };
    scheduler::spawn("Prüfung", NORMAL, work).map(drop).ok_or_else(|| {
        RUNNING.store(false, Relaxed);
        Status::NO_MEMORY
    })
}
fn walk(folders: Vec<String>, who: &Token, user: u32) {
    let mut left: Vec<(String, usize)> = folders.into_iter().rev().map(|folder| (folder, 0)).collect();
    let open = |path: &str, access| {
        fat::open_as(&path.encode_utf16().collect::<Vec<u16>>(), Some(who), &Request { access, ..Request::reading() }).map(|opened| opened.0)
    };
    while let Some((path, depth)) = left.pop() {
        let whole = if path.len() == 2 { format!("{path}\\") } else { path.clone() };
        let Ok(folder) = open(&whole, FILE_READ_DATA) else { continue };
        if !folder.is_directory() {
            continue;
        }
        let mut files = Vec::new();
        let _ = folder.list(|name, entry| {
            let name = String::from_utf16_lossy(name.text());
            if name != "." && name != ".." {
                match entry.directory() {
                    true if depth < DEEPEST => left.push((format!("{path}\\{name}"), depth + 1)),
                    true => {}
                    false => files.push(name),
                }
            }
            false // weiter
        });
        drop(folder);
        for name in files {
            if STOP.load(Relaxed) || !ON.load(Relaxed) {
                STOP.store(true, Relaxed);
                return;
            }
            let Ok(file) = open(&format!("{path}\\{name}"), FILE_READ_DATA) else { continue };
            let infected = match verdict(file.mark().1) {
                Some(infected) => infected,
                None if is_excepted(&file) => continue,
                None => {
                    let ticket = order(&file, FOUND_SCAN, user, false);
                    drop(file); // Sonst ließe sie sich nicht wegschließen.
                    ticket.done.wait(FOREVER);
                    u64::from(ticket.state.load(Relaxed)) == SHIELD_INFECTED
                }
            };
            FILES.fetch_add(1, Relaxed);
            FINDS.fetch_add(infected.into(), Relaxed);
        }
    }
}
