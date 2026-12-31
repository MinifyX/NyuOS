// SPDX-License-Identifier: GPL-2.0-or-later
//! Geschützte Ordner: Darin ändern nur Programme etwas, die jemand erlaubt hat, und die von NyuOS. Lesen dürfen alle wie sonst.
//!
//! Durchgesetzt wird es dort, wo ein `Node` sagt, was jemand mit ihm darf (`fat::tree`). Deshalb hilft kein anderer Name, kein Umbenennen
//! des Ordners darüber und auch kein Administratorrecht. Eine Erlaubnis gilt für eine Datei mit genau diesem Inhalt.
use super::{is_inside, path_of, sum, SETTINGS};
use crate::{fat, firewall, process::Process, scheduler::{self, Mutex}};
use alloc::{string::String, vec::Vec};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use nt::access::*;

static ON: AtomicBool = AtomicBool::new(false);
/// Zählt mit jeder Änderung hoch, dann gilt nichts mehr, was sich ein Prozess gemerkt hat.
static ROUND: AtomicU32 = AtomicU32::new(1);
/// Kleingeschrieben und mit Laufwerk
static FOLDERS: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// Wer zuletzt nicht durfte: Programm und Ort. Jedes nur einmal bis zum nächsten Hochfahren
static REFUSED: Mutex<(Vec<String>, Vec<(String, String)>)> = Mutex::new((Vec::new(), Vec::new()));

const CHANGES: u32 = FILE_WRITE_DATA | FILE_APPEND_DATA | FILE_WRITE_EA | FILE_WRITE_ATTRIBUTES | FILE_DELETE_CHILD | DELETE | WRITE_DAC | WRITE_OWNER;
const YES: u32 = 1;

/// Übernimmt, was in den Einstellungen steht.
pub fn update() {
    let (on, folders) = { let settings = SETTINGS.lock(); (settings.on && settings.guards, settings.folders.iter().map(|folder| folder.to_lowercase()).collect::<Vec<_>>()) };
    let on = on && !folders.is_empty();
    *FOLDERS.lock() = folders;
    ROUND.fetch_add(1, Relaxed);
    ON.store(on, Relaxed);
}
/// Vor jedem Öffnen und Umbenennen für ein Programm, solange nichts gesperrt ist: Darf es in geschützten Ordnern etwas ändern?
pub fn prepare() {
    super::behavior::hold();
    let Some(thread) = scheduler::program() else { return };
    learn(&thread.process);
    if !ON.load(Relaxed) {
        return;
    }
    let (process, round) = (&thread.process, ROUND.load(Relaxed));
    if process.pass.load(Relaxed) >> 1 != round {
        let pass = u32::from(may_pass(process));
        process.pass.store(round << 1 | pass, Relaxed);
    }
}
fn may_pass(process: &Process) -> bool {
    let clean = process.touched.lock().is_empty();
    if !clean {
        return false;
    }
    let Ok(file) = fat::open(&process.program.path) else { return false };
    let path = path_of(&file);
    if !process.program.is_from(&file) {
        return false;
    }
    // Was der Kernel selbst als Dienst startet, und was wir mitbringen
    if process.program.seat == crate::services::SEAT || firewall::is_ours_on(&path) {
        return true;
    }
    let listed: Vec<[u8; 32]> = SETTINGS.lock().programs.iter().filter(|one| one.0.to_lowercase() == path).map(|one| one.1).collect();
    !listed.is_empty() && sum(&file).is_ok_and(|sum| listed.contains(&sum))
}
/// In der Registry eines Benutzers: Womit öffnen sich Links? Das ändert nur er selbst, in den Einstellungen.
const CHOICES: [&str; 2] = [r"registry\software\microsoft\windows\shell\associations\urlassociations", r"registry\software\microsoft\windows\currentversion\explorer\fileexts"];
/// So heißen die Ordner. `fat::tree` fragt nur, wenn er so einen über sich hat, denn das kommt bei jedem Öffnen vor.
pub const CHOICES_NAMES: [&str; 2] = ["UrlAssociations", "FileExts"];
const NOT_ALLOWED: u32 = 1;
const ALLOWED: u32 = 2;
/// Merkt sich je Prozess, ob es die Einstellungen sind und niemand in sie eingegriffen hat. Braucht einen Blick in den Verzeichnisbaum.
fn learn(process: &Process) {
    if process.chooses.load(Relaxed) == 0 {
        let may = String::from_utf16_lossy(&process.program.path).to_lowercase().ends_with(r"\einstellungen.exe") && firewall::is_settings(process);
        process.chooses.store(if may { ALLOWED } else { NOT_ALLOWED }, Relaxed);
    }
}
/// Das hinter dem Ordner eines Benutzers, `path` ohne Laufwerk. Leer für den Ordner selbst
fn in_home(path: &str) -> Option<String> {
    path.to_lowercase().strip_prefix(r"\benutzer\").map(|rest| rest.split_once('\\').map_or("", |(_, rest)| rest).into())
}
/// Sind es die Einstellungen, in die niemand eingegriffen hat?
#[cfg(feature = "selftest")]
pub fn chooses(process: &Process) -> bool {
    learn(process);
    process.chooses.load(Relaxed) == ALLOWED
}
fn may_choose() -> bool {
    scheduler::program().is_none_or(|thread| thread.process.chooses.load(Relaxed) == ALLOWED)
}
/// Welche Rechte dem laufenden Programm an der Wahl fehlen, womit Links und Dateien aufgehen
pub fn withheld_choice(path: &str) -> u32 {
    if in_home(path).is_some_and(|path| CHOICES.iter().any(|choices| is_inside(&path, choices))) && !may_choose() { CHANGES } else { 0 }
}
/// Verschieben ließe sich auch ein Ordner darüber, und ein selbst gebauter an seine Stelle.
pub fn holds_choice(path: &str) -> bool {
    in_home(path).is_some_and(|path| path.is_empty() || CHOICES.iter().any(|choices| is_inside(choices, &path))) && !may_choose()
}
/// Welche Rechte dem laufenden Programm hier fehlen. Läuft mit dem gesperrten Verzeichnisbaum, also nur das Nötigste.
pub fn withheld(path: impl FnOnce() -> String) -> u32 {
    if !ON.load(Relaxed) {
        return 0;
    }
    let Some(thread) = scheduler::program() else { return 0 };
    if thread.process.pass.load(Relaxed) == ROUND.load(Relaxed) << 1 | YES {
        return 0;
    }
    let path = path().to_lowercase();
    let folders = FOLDERS.lock();
    match () {
        _ if folders.iter().any(|folder| is_inside(&path, folder)) => CHANGES,
        // Mit einem Ordner darüber ließe er sich wegschieben.
        _ if folders.iter().any(|folder| is_inside(folder, &path)) => DELETE,
        _ => 0,
    }
}
/// Ein Programm durfte etwas nicht. Lag es an uns, erfährt es der Benutzer.
pub fn refused(path: &[u16]) {
    if !ON.load(Relaxed) {
        return;
    }
    let Some(thread) = scheduler::program().filter(|thread| thread.process.pass.load(Relaxed) & YES == 0) else { return };
    let path = String::from_utf16_lossy(path);
    let small = path.to_lowercase();
    if !FOLDERS.lock().iter().any(|folder| is_inside(&small, folder)) {
        return;
    }
    let program = String::from_utf16_lossy(&thread.process.program.path);
    let mut refused = REFUSED.lock();
    if refused.0.len() < 256 && !refused.0.contains(&program) {
        refused.0.push(program.clone());
        refused.1.push((program, path));
        super::FOUND.signal();
    }
}
pub fn next_refused() -> Option<(String, String)> {
    REFUSED.lock().1.pop()
}
