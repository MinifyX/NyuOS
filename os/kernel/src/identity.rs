// SPDX-License-Identifier: GPL-2.0-or-later
//! Mit welcher Adresse der Karte und welchem Namen sich der PC im Netz zeigt. Die Regeln stehen in `netz::identity`, hier kommen der
//! Datenträger, die Uhr und die Einstellungen dazu.
//!
//! Beim Einstecken weiß noch niemand, welches Netz es ist, also beginnt er immer mit einer zufälligen Adresse. Antwortet der Router eines
//! bekannten Netzes, nimmt er gleich die, die dort zuletzt galt. Nennt der Benutzer ein neues Netz privat, wechselt er zur echten.
use crate::{computer, fat, firewall, network, println, process::Process, random, rights, scheduler::Mutex, time::SystemTime};
use alloc::{format, string::String, vec::Vec};
use core::sync::atomic::{AtomicBool, Ordering::Relaxed};
use netz::{identity::{random_mac, Choice, Identities, Known}, wire::Mac};
use nt::Status;

const PLACE: &str = r"C:\Windows\Netzadressen.txt";
const PLACE_NEW: &str = r"C:\Windows\Netzadressen.neu";

struct State {
    /// `None`, solange sie sich nicht lesen ließen. Dann wird auch nichts überschrieben, und jede Adresse ist eine neue.
    all: Option<Identities>,
    /// Das wievielte Verbinden es war, und der Router, für den dabei schon entschieden ist
    settled: Option<(u32, Mac)>,
}
/// Wird immer vor dem Netzstapel gesperrt, nie danach.
static STATE: Mutex<State> = Mutex::new(State { all: None, settled: None });
/// Was beim nächsten Verbinden gleich erkannt wird, und für welchen Tag das ausgerechnet ist. Diese Sperre hält niemand länger.
static NEXT: Mutex<(u32, Vec<Known>)> = Mutex::new((0, Vec::new()));

/// Eine Adresse gilt höchstens einen Tag, nach der Uhr an der Wand.
fn today() -> u32 {
    (SystemTime::now().local().0 / 864_000_000_000) as u32
}
fn fresh() -> Mac {
    random_mac(random::next())
}
/// Läuft, sobald die Firewall ihre Netze kennt, und vor dem ersten Paket.
pub fn init(real: Mac) {
    match firewall::load(PLACE) {
        Err(status) => println!("Adressen für Netze nicht lesbar: {}", status.text()),
        Ok(text) => {
            let all = core::str::from_utf8(&text).map(Identities::read).unwrap_or_default();
            plan(&all, real);
            STATE.lock().all = Some(all);
        }
    }
}
fn plan(all: &Identities, real: Mac) {
    let day = today();
    let known = all.known(day, real, firewall::is_home);
    *NEXT.lock() = (day, known);
}
/// Womit das nächste Verbinden beginnt. Läuft mit gesperrtem Netzstapel.
pub fn next(real: Mac) -> (Mac, Vec<Known>) {
    let (day, mut known) = NEXT.lock().clone();
    if day != today() {
        known.retain(|known| known.mac == real);
    }
    (fresh(), known)
}
/// Der Benutzer hat etwas geändert: die Art des Netzes, seine Wahl oder den Namen des PCs. Nur dann darf sich die Adresse mitten in einer
/// Verbindung ändern.
static ASKED: AtomicBool = AtomicBool::new(false);
pub fn changed() {
    ASKED.store(true, Relaxed);
    firewall::moved();
}
/// Entscheidet, wie sich der PC in dem Netz zeigt, an dem er gerade hängt.
///
/// Taucht mitten in einer Verbindung ein anderer Router auf, bleibt alles, wie es ist. Sonst könnte jemand, der sich als Router ausgibt, die
/// echte Adresse hervorlocken oder alle Verbindungen beenden.
pub fn settle() {
    let mut state = STATE.lock();
    let Some(shown) = network::shown() else { return };
    let asked = ASKED.swap(false, Relaxed);
    let State { all, settled } = &mut *state;
    let same = settled.is_some_and(|settled| settled.0 == shown.line);
    if same && !asked && settled.is_some_and(|settled| settled.1 == shown.router) {
        return;
    }
    *settled = Some((shown.line, shown.router));
    let random = shown.mac != shown.real;
    let mut none = Identities::default();
    let stored = all.is_some();
    let all = all.as_mut().unwrap_or(&mut none);
    let before = all.clone();
    // Nur beim Ankommen zählt die gezeigte für heute. Später kann sie von gestern sein, und dann gilt sie beim nächsten Verbinden nicht mehr.
    let today_mac = all.arrive(shown.router, shown.gateway, today(), if random && !same { shown.mac } else { fresh() });
    // Einmal gezeigt, bleibt die zufällige bis zum nächsten Verbinden, auch über Mitternacht.
    let mac = if same && random { shown.mac } else { today_mac };
    if stored && *all != before {
        save(all);
    }
    plan(all, shown.real);
    if same && !asked {
        return;
    }
    let home = firewall::is_home(shown.router);
    let is_real = all.is_real(shown.router, home);
    network::show_as(shown.line, if is_real { shown.real } else { mac }, (is_real && home).then(computer::name));
}
/// Merkt sich die Nameserver dieses Netzes und liefert die von vorher, falls es andere waren.
pub fn names(router: Mac, names: [u32; 2]) -> Option<[u32; 2]> {
    let mut state = STATE.lock();
    let all = state.all.as_mut()?;
    let before = all.rename(router, names)?;
    save(all);
    Some(before)
}
fn save(all: &Identities) {
    // Ein schreibgeschützter Datenträger merkt sich nichts.
    let _ = fat::replace(PLACE, PLACE_NEW, all.write().as_bytes());
}
/// Was gewählt ist: für dieses Netz und für alle übrigen. Ohne erkanntes Netz steht vorn nichts.
pub fn chosen() -> (Option<Choice>, Choice) {
    let router = network::place().map(|place| place.0);
    let state = STATE.lock();
    let Some(all) = &state.all else { return (None, Choice::Auto) };
    (router.map(|router| all.find(router).map_or(Choice::Auto, |entry| entry.choice)), all.all)
}
/// Die Einstellungen wollen etwas anderes: `hier` oder `alle`, dann `automatisch`, `echt` oder `zufaellig`
pub fn change(caller: &Process, text: &str) -> Result<(), Status> {
    if !firewall::is_settings(caller) {
        return Err(Status::ACCESS_DENIED);
    }
    let (here, choice) = match text.split_once(' ') {
        Some((scope @ ("hier" | "alle"), word)) => (scope == "hier", Choice::read(word).ok_or(Status::INVALID_PARAMETER)?),
        _ => return Err(Status::INVALID_PARAMETER),
    };
    let router = || network::place().map(|place| place.0).ok_or(Status::NETWORK_UNREACHABLE);
    let asked = if here { Some(router()?) } else { None };
    rights::for_change(caller, format!("{} {}", if here { "In diesem Netzwerk" } else { "In allen Netzwerken ohne eigene Wahl" }, describe(choice)))?;
    {
        let mut state = STATE.lock();
        let all = state.all.as_mut().ok_or(Status::IO_DEVICE_ERROR)?;
        match asked {
            None => all.all = choice,
            Some(asked) => {
                // Inzwischen kann der Rechner woanders hängen, und dafür gilt das Ja nicht.
                if router()? != asked {
                    return Err(Status::NETWORK_UNREACHABLE);
                }
                all.entries.iter_mut().find(|entry| entry.router == asked).ok_or(Status::NETWORK_UNREACHABLE)?.choice = choice;
            }
        }
        fat::replace(PLACE, PLACE_NEW, all.write().as_bytes())?;
    }
    changed();
    Ok(())
}
fn describe(choice: Choice) -> String {
    match choice {
        Choice::Auto => "selbst entscheiden, ob sich dieser PC mit echter oder zufälliger Adresse zeigt",
        Choice::Real => "immer die echte Adresse dieses PCs zeigen",
        Choice::Random => "immer eine zufällige Adresse statt der echten zeigen",
    }.into()
}
