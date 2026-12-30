// SPDX-License-Identifier: GPL-2.0-or-later
//! Welches Layout für welche Tastatur gilt. Es hängt am Gerät, damit zwei verschiedene Tastaturen gleichzeitig passen, und liegt für alle
//! Benutzer an einer Stelle, damit es schon beim Anmelden gilt.
//!
//! Starttaste+Umschalt+Leertaste wechselt zwischen den eingerichteten. Das gilt nur bis zum Ausschalten, die Einstellungen merken es sich.
use crate::{desktop::{self, start}, fat, firewall, println, process::Process, scheduler::Mutex, sync::SpinLock, usb};
use alloc::{format, string::String, vec::Vec};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use nt::{device::{GEAR_KEYBOARD, GEAR_PS2, GEAR_USB}, keyboard::{Layout, LAYOUTS}, layout::*, Status};

const PLACE: &str = r"C:\Windows\Tastaturen.txt";
const PLACE_NEW: &str = r"C:\Windows\Tastaturen.neu";
const HEAD: &str = "NyuOS Tastaturen 1";
/// Mehr Tastaturen merkt sich NyuOS nicht, dann fällt die älteste weg.
const MOST: usize = 64;

#[derive(Clone, PartialEq)]
struct Known {
    /// Tastatur (Hersteller und Modell, 0 = am alten Anschluss) und ihr Layout, die neuesten hinten
    boards: Vec<(u32, u32)>,
    /// Damit wechselt Starttaste+Umschalt+Leertaste zusätzlich.
    more: Vec<u32>,
}
static KNOWN: SpinLock<Known> = SpinLock::new(Known { boards: Vec::new(), more: Vec::new() });
/// Mit Starttaste+Umschalt+Leertaste gewählt: Tastatur und Layout
static CHOSEN: SpinLock<Vec<(u32, u32)>> = SpinLock::new(Vec::new());
/// Für Tastaturen, die noch niemand eingerichtet hat
struct Guess {
    board: u32,
    layout: u32,
    /// Die Tastatur hat es selbst gemeldet. Sonst gilt, was beim Anstecken galt.
    said: bool,
    /// Bei der ersten Taste kommt die Frage, ob es stimmt.
    ask: bool,
}
static GUESSES: SpinLock<Vec<Guess>> = SpinLock::new(Vec::new());
/// Bei diesen soll es bleiben, das muss noch gespeichert werden.
static KEEP: SpinLock<Vec<u32>> = SpinLock::new(Vec::new());
/// Das Fenster „Tastatur erkennen“ soll aufgehen.
static DETECT: AtomicBool = AtomicBool::new(false);
/// Nur eine Änderung zugleich. `false`: Die Datei ließ sich nicht lesen, dann wird sie auch nicht überschrieben.
static CHANGING: Mutex<bool> = Mutex::new(false);
/// Auf dieser Tastatur wurde zuletzt getippt.
static LAST: AtomicU32 = AtomicU32::new(0);

pub fn init() {
    match firewall::load(PLACE) {
        Err(status) => println!("Tastaturlayouts nicht lesbar: {}", status.text()),
        Ok(text) => {
            *KNOWN.lock() = read(core::str::from_utf8(&text).unwrap_or_default());
            *CHANGING.lock() = true;
        }
    }
}
fn read(text: &str) -> Known {
    let mut known = Known { boards: Vec::new(), more: Vec::new() };
    let mut lines = text.lines();
    if lines.next() != Some(HEAD) {
        return known;
    }
    let number = |text: &str| u32::from_str_radix(text, 16).ok();
    for line in lines {
        let Some((name, layout)) = line.split_once(' ') else { continue };
        let Some(layout) = number(layout).filter(|&id| Layout::find(id).is_some()) else { continue };
        if name == "auch" {
            known.add(layout);
        } else if let Some(board) = number(name) {
            known.set(board, layout);
        }
    }
    known
}
fn write(known: &Known) -> String {
    let text = known.boards.iter().fold(format!("{HEAD}\r\n"), |text, (board, layout)| text + &format!("{board:08x} {layout:08x}\r\n"));
    known.more.iter().fold(text, |text, layout| text + &format!("auch {layout:08x}\r\n"))
}
impl Known {
    fn set(&mut self, board: u32, layout: u32) {
        self.boards.retain(|one| one.0 != board);
        if self.boards.len() >= MOST {
            self.boards.remove(0);
        }
        self.boards.push((board, layout));
    }
    fn add(&mut self, layout: u32) {
        if !self.more.contains(&layout) {
            self.more.push(layout);
        }
    }
    fn of(&self, board: u32) -> u32 {
        let own = self.boards.iter().find(|one| one.0 == board).map(|one| one.1);
        own.or_else(|| GUESSES.lock().iter().find(|one| one.board == board).map(|one| one.layout)).unwrap_or(LAYOUTS[0].id)
    }
}

/// Das Layout dieser Tastatur
pub fn of(board: u32) -> &'static Layout {
    let chosen = CHOSEN.lock().iter().find(|one| one.0 == board).map(|one| one.1);
    let id = chosen.unwrap_or_else(|| KNOWN.lock().of(board));
    Layout::find(id).unwrap_or(&LAYOUTS[0])
}
pub fn used(board: u32) {
    LAST.store(board, Relaxed);
}
/// Was gerade gilt: das Layout der Tastatur, auf der zuletzt getippt wurde
pub fn current() -> &'static Layout {
    of(LAST.load(Relaxed))
}
/// Was USB-Tastaturen über sich melden (`bCountryCode`, HID 1.11, Abschnitt 6.2.1). Viele melden nichts.
fn said(country: u8) -> Option<u32> {
    match country {
        5 => Some(0x405),
        6 => Some(0x406),
        7 => Some(0x40b),
        8 => Some(0x40c),
        9 => Some(0x407),
        12 => Some(0x40e),
        14 => Some(0x410),
        17 => Some(0x80a),
        18 => Some(0x413),
        19 => Some(0x414),
        21 => Some(0x415),
        22 => Some(0x816),
        24 => Some(0x41b),
        25 => Some(0x40a),
        26 => Some(0x41d),
        27 => Some(0x100c),
        28 => Some(0x807),
        31 => Some(0x41f),
        32 => Some(0x809),
        33 => Some(0x409),
        _ => None,
    }
}
/// Diese Tastatur ist jetzt angeschlossen. `late`: nicht schon beim Start
pub fn plugged(board: u32, country: u8, late: bool) {
    let (said, now) = (said(country), current().id);
    // Eingerichtet ist sie, oder die Datei war nicht lesbar, dann lässt sich auch nichts merken.
    let ask = late && *CHANGING.lock() && !KNOWN.lock().boards.iter().any(|one| one.0 == board);
    let mut guesses = GUESSES.lock();
    // Wer sie noch einmal ansteckt, wird nicht noch einmal gefragt.
    if guesses.iter().any(|one| one.board == board) {
        return;
    }
    if guesses.len() >= MOST {
        guesses.remove(0);
    }
    if said.is_some() || late {
        guesses.push(Guess { board, layout: said.unwrap_or(now), said: said.is_some(), ask });
    }
}
/// Auf dieser Tastatur wurde getippt. Viele Mäuse und Empfänger geben sich auch als Tastatur aus, deshalb wird erst jetzt gefragt.
pub fn typed(board: u32) {
    if !GUESSES.lock().iter().any(|one| one.board == board && one.ask) || !desktop::lock::is_open() {
        return;
    }
    let mut said = false;
    GUESSES.lock().iter_mut().filter(|one| one.board == board).for_each(|one| (one.ask, said) = (false, one.said));
    desktop::notice::keyboard(board, of(board).name, said);
}
/// „Passt so“ in der Mitteilung
pub fn want_keep(board: u32) {
    KEEP.lock().push(board);
    start::WANTED.signal();
}
/// „Layout erkennen“ in der Mitteilung
pub fn want_detect() {
    DETECT.store(true, Relaxed);
    start::WANTED.signal();
}
pub fn wants_detect() -> bool {
    DETECT.swap(false, Relaxed)
}
/// Speichert das. Hat inzwischen jemand etwas gewählt, bleibt es dabei.
pub fn keep() {
    while let Some(board) = { let next = KEEP.lock().pop(); next } {
        let known = KNOWN.lock().clone();
        if known.boards.iter().any(|one| one.0 == board) {
            continue;
        }
        if let Err(status) = set(LAYOUT_SET, board, known.of(board)) {
            println!("Layout nicht gespeichert: {}", status.text());
        }
    }
}
/// Kürzel für neben der Uhr. Gibt es nichts zu wechseln, steht dort nichts.
pub fn sign() -> Option<&'static str> {
    let board = LAST.load(Relaxed);
    let several = {
        let known = KNOWN.lock();
        known.more.iter().any(|&id| id != known.of(board))
    };
    several.then(|| of(board).short)
}
/// Starttaste+Umschalt+Leertaste. Gibt es nur eins, passiert nichts.
pub fn next() {
    let board = LAST.load(Relaxed);
    let now = of(board).id;
    let all = {
        let known = KNOWN.lock();
        let own = known.of(board);
        let mut all = known.more.clone();
        all.retain(|&id| id != own);
        all.insert(0, own);
        all
    };
    let at = all.iter().position(|&id| id == now).map_or(0, |at| (at + 1) % all.len());
    let mut chosen = CHOSEN.lock();
    chosen.retain(|one| one.0 != board);
    if at != 0 {
        chosen.push((board, all[at]));
    }
}

/// Für die Einstellungen: erst die angeschlossenen Tastaturen, dann die weiteren Layouts
pub fn all() -> Vec<LayoutRow> {
    let mut rows: Vec<LayoutRow> = Vec::new();
    let known = KNOWN.lock().clone();
    let mut add = |board: u32, bus: u32| {
        // Zwei gleiche Modelle teilen sich das Layout.
        if !rows.iter().any(|row| row.kind == LAYOUT_BOARD && row.board == board && row.bus == bus) {
            let is_known = known.boards.iter().any(|one| one.0 == board);
            rows.push(LayoutRow { kind: LAYOUT_BOARD, board, bus, layout: known.of(board), known: if is_known { LAYOUT_KNOWN } else if GUESSES.lock().iter().any(|one| one.board == board && one.said) { LAYOUT_SAID } else { 0 } | if LAST.load(Relaxed) == board { LAYOUT_LAST } else { 0 } });
        }
    };
    usb::seen().iter().filter(|seen| seen.flags & GEAR_KEYBOARD != 0).for_each(|seen| add(seen.key as u32, GEAR_USB));
    if crate::devices::has_old_keyboard() {
        add(0, GEAR_PS2);
    }
    rows.extend(known.more.iter().map(|&layout| LayoutRow { kind: LAYOUT_MORE, layout, ..LayoutRow::default() }));
    rows
}
/// Das dürfen nur die Einstellungen: Sonst sperrte ein Programm jemanden aus, dessen Kennwort er dann nicht mehr tippen kann.
pub fn change(caller: &Process, action: u32, board: u32, layout: u32) -> Result<(), Status> {
    if !firewall::is_settings(caller) {
        return Err(Status::ACCESS_DENIED);
    }
    if action == LAYOUT_BACK {
        CHOSEN.lock().retain(|one| one.0 != board);
        return Ok(());
    }
    Layout::find(layout).ok_or(Status::INVALID_PARAMETER)?;
    if action == LAYOUT_TRY {
        let mut chosen = CHOSEN.lock();
        chosen.retain(|one| one.0 != board);
        // So viele Tastaturen hat niemand.
        if chosen.len() >= MOST {
            return Err(Status::NO_MEMORY);
        }
        chosen.push((board, layout));
        return Ok(());
    }
    set(action, board, layout)
}
fn set(action: u32, board: u32, layout: u32) -> Result<(), Status> {
    let changing = CHANGING.lock();
    if !*changing {
        return Err(Status::IO_DEVICE_ERROR);
    }
    let mut new = KNOWN.lock().clone();
    match action {
        LAYOUT_SET => new.set(board, layout),
        LAYOUT_ADD => new.add(layout),
        LAYOUT_REMOVE => new.more.retain(|&id| id != layout),
        _ => return Err(Status::INVALID_PARAMETER),
    }
    fat::replace(PLACE, PLACE_NEW, write(&new).as_bytes())?;
    *KNOWN.lock() = new;
    // Wer hier etwas wählt, meint das ab sofort.
    CHOSEN.lock().clear();
    match action {
        LAYOUT_SET => println!("Tastatur {:04x}:{:04x}: {layout:x}", board & 0xffff, board >> 16),
        LAYOUT_ADD => println!("Weiteres Layout: {layout:x}"),
        _ => println!("Layout entfernt: {layout:x}"),
    }
    Ok(())
}

/// Der Selbsttest hat auf „Passt so“ geklickt.
#[cfg(feature = "selftest")]
pub fn forget_kept() -> bool {
    KEEP.lock().pop().is_some()
}
/// Als wären zum Wechseln diese Layouts eingerichtet. Zurück kommt, was vorher galt.
#[cfg(feature = "selftest")]
pub fn pretend(more: Vec<u32>) -> Vec<u32> {
    core::mem::replace(&mut KNOWN.lock().more, more)
}
#[cfg(feature = "selftest")]
pub fn test() {
    let known = Known { boards: alloc::vec![(0, 0x407), (0x1_0627, 0x409)], more: alloc::vec![0x809] };
    assert!(read(&write(&known)) == known && read("").boards.is_empty());
    let odd = read(&format!("{HEAD}\nauch 9999\nauch 409\nauch 409\nx 409\n5\n5 409\n5 407\n"));
    assert!(odd.more == [0x409] && odd.boards == [(5, 0x407)]);
    // Was die Tastatur meldet, gilt, bis jemand etwas anderes wählt.
    plugged(0x9999_9999, 33, false);
    plugged(0x9999_9999, 9, true);
    assert!(known.of(0x9999_9999) == 0x409 && said(0).is_none());
    assert!(Known { boards: alloc::vec![(0x9999_9999, 0x809)], more: Vec::new() }.of(0x9999_9999) == 0x809);
    GUESSES.lock().retain(|one| one.board != 0x9999_9999);
    // Wechseln und wieder zurück, danach ist alles wie vorher.
    let (before, last) = (KNOWN.lock().clone(), LAST.load(Relaxed));
    *KNOWN.lock() = known;
    used(0x1_0627);
    let mut seen = Vec::new();
    for _ in 0..3 {
        seen.push(current().id);
        next();
    }
    assert!(seen == [0x409, 0x809, 0x409] && sign() == Some("GB") && of(0).id == 0x407 && of(7).id == 0x407);
    *KNOWN.lock() = before;
    CHOSEN.lock().clear();
    used(last);
}
