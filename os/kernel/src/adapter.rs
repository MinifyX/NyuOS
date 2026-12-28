// SPDX-License-Identifier: GPL-2.0-or-later
//! Selbst eingetragene IPv4-Adressen: merkt sie sich, wendet sie im richtigen Netz an und fragt vor jeder Änderung.
//!
//! Eine neue gilt erst auf Probe. Antwortet der Router nicht, gelten wieder die alten Werte, und gespeichert wird nichts.
use crate::{fat, firewall, network, println, process::Process, rights, scheduler::{self, Event, Mutex, FOREVER, NORMAL}};
use alloc::{format, string::String, vec::Vec};
use netz::{manual::{self, Entry, Manual}, wire::Mac};
use nt::Status;

const PLACE: &str = r"C:\Windows\Adressen.txt";
const PLACE_NEW: &str = r"C:\Windows\Adressen.neu";

struct State {
    /// `None`, solange sie sich nicht lesen ließen. Dann wird auch nichts überschrieben.
    entries: Option<Vec<Entry>>,
    /// Das Netz, dessen Eintrag gerade gilt, siehe `Manual::here`
    active: Option<Mac>,
    /// Und sein Router hat ihn schon einmal bestätigt.
    proved: bool,
    /// Hier hat der Router auf den Eintrag nicht geantwortet, also nicht gleich wieder versuchen.
    failed: Option<Mac>,
    /// Vom Benutzer bestätigt, aber noch nicht vom Router
    pending: Option<(Option<Mac>, Option<Manual>)>,
}
/// Wird immer vor dem Netzstapel gesperrt, nie danach.
static STATE: Mutex<State> = Mutex::new(State { entries: None, active: None, proved: false, failed: None, pending: None });
static CHANGED: Event = Event::new(false);

/// Liefert, was von Anfang an gilt.
pub fn init() -> Option<Manual> {
    let entries = match firewall::load(PLACE) {
        Err(status) => {
            println!("Eigene Adressen nicht lesbar: {}", status.text());
            return None;
        }
        Ok(text) => core::str::from_utf8(&text).map(manual::read).unwrap_or_default(),
    };
    scheduler::spawn("Adapter", NORMAL, || loop {
        CHANGED.wait(FOREVER);
        settle(&mut STATE.lock());
    })?;
    let first = manual::find(&entries, None);
    STATE.lock().entries = Some(entries);
    first
}
/// Ein anderes Netz, oder eine Probe ist zu Ende. Läuft mit gesperrtem Netzstapel, also nur Bescheid sagen.
pub fn changed() {
    CHANGED.signal();
}
fn settle(state: &mut State) {
    let Some((now, tries, router)) = network::manual() else { return };
    if tries {
        return;
    }
    let State { entries: Some(entries), active, proved, failed, pending } = state else { return };
    if let Some((place, new)) = pending.take() {
        if now != new {
            return println!("Eigene Adresse: Der Router antwortet nicht, es gelten wieder die alten Werte.");
        }
        manual::set(entries, place, new);
        *active = place.filter(|_| new.is_some_and(|new| new.here));
        (*proved, *failed) = (true, None);
        return match fat::replace(PLACE, PLACE_NEW, manual::write(entries).as_bytes()) {
            Err(status) => println!("Eigene Adresse nicht gespeichert: {}", status.text()),
            Ok(()) => println!("Eigene Adresse: {}", if new.is_some() { "gespeichert" } else { "entfernt" }),
        };
    }
    if now.is_some_and(|now| now.here) {
        *proved = true;
        return;
    }
    // Der Eintrag für dieses Netz galt. Schwieg sein Router von Anfang an, hilft auch ein zweiter Versuch nicht. War er nur später weg, darf er wiederkommen.
    if let Some(place) = active.take().filter(|_| !core::mem::take(proved)) {
        *failed = Some(place);
    }
    if let Some(all) = manual::find(entries, None).filter(|_| now.is_none()) {
        let _ = network::set_manual(Some(all), false); // Schon beim Lesen geprüft
    }
    let Some(router) = router else { return };
    if *failed == Some(router) {
        return;
    }
    *failed = None;
    let Some(wanted) = manual::find(entries, Some(router)).filter(|wanted| wanted.here) else { return };
    if network::set_manual(Some(wanted), true).is_ok() {
        (*active, *proved) = (Some(router), false);
    }
}
/// Die Einstellungen wollen die Adresse ändern: `hier` oder `alle` und die Werte, oder nichts, dann kommt sie wieder von selbst.
pub fn change(caller: &Process, text: &str) -> Result<(), Status> {
    if !firewall::is_settings(caller) {
        return Err(Status::ACCESS_DENIED);
    }
    let new = match text.split_once(' ') {
        None if text.is_empty() => None,
        Some((scope @ ("hier" | "alle"), values)) => Some(Manual { config: manual::read_config(values).ok_or(Status::INVALID_PARAMETER)?, here: scope == "hier" }),
        _ => return Err(Status::INVALID_PARAMETER),
    };
    let place = |state: &State| -> Result<Option<Mac>, Status> {
        state.entries.as_ref().ok_or(Status::IO_DEVICE_ERROR)?;
        let place = state.active.or_else(|| network::place().map(|place| place.0));
        // Ein Netz, das sich nicht erkennen lässt, fände er später nicht wieder.
        if place.is_none() && new.is_some_and(|new| new.here) { Err(Status::NETWORK_UNREACHABLE) } else { Ok(place) }
    };
    let asked = place(&STATE.lock())?;
    rights::for_change(caller, describe(new))?;
    let mut state = STATE.lock();
    // Inzwischen kann der Rechner woanders hängen, und dafür gilt das Ja nicht.
    let place = place(&state)?;
    if place != asked {
        return Err(Status::NETWORK_UNREACHABLE);
    }
    network::set_manual(new, true)?;
    state.pending = Some((place, new));
    settle(&mut state);
    Ok(())
}
fn describe(new: Option<Manual>) -> String {
    let Some(Manual { config, here }) = new else { return "IPv4-Adresse wieder automatisch beziehen".into() };
    let ip = |ip: u32| {
        let [a, b, c, d] = ip.to_be_bytes();
        format!("{a}.{b}.{c}.{d}")
    };
    let mut text = format!("{} die Adresse {} benutzen", if here { "In diesem Netzwerk" } else { "In allen Netzwerken" }, ip(config.ip));
    if config.gateway != 0 {
        text += &format!(", Gateway {}", ip(config.gateway));
    }
    for name in config.names.into_iter().filter(|&name| name != 0) {
        text += &format!(", DNS-Server {}", ip(name));
    }
    text
}
