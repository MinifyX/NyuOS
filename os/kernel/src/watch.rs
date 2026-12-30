// SPDX-License-Identifier: GPL-2.0-or-later
//! Sieht nach Anzeichen dafür, dass jemand mithört, und meldet sie. Was im Netz auffällt, erkennt `netz::watch`. Dazu kommt hier, was
//! dieser PC selbst weiß: die Nameserver vom letzten Mal, seine Stammzertifikate und ein eingetragener Vermittler.
//!
//! Wer nur still mitliest, fällt nie auf. Deshalb heißt es überall höchstens „Keine Anzeichen gefunden“.
use crate::{accounts, authorities, desktop::notice, events, fat, firewall, identity, network, println, scheduler::{self, Event, Mutex, NORMAL}, time::{self, SECOND}};
use alloc::{collections::BTreeSet, format, string::{String, ToString}, vec, vec::Vec};
use netz::{sha256::Sha256, watch::{strange_name, Sign}, wire::Mac};
use nt::net::*;

const ROOTS: &str = r"C:\Windows\Stammzertifikate.bin";
/// Prüfsummen der Stammzertifikate, die NyuOS mitbringt, je 32 Bytes. `run.py` hält sie aktuell.
const SHIPPED: &[u8] = include_bytes!("../../daten/stammzertifikate.sum");
/// Welche fremden schon gemeldet sind, damit es bei einer Meldung bleibt
const TOLD: &str = r"C:\Windows\Stammzertifikate.txt";
const TOLD_NEW: &str = r"C:\Windows\Stammzertifikate.neu";
const HEAD: &str = "NyuOS Stammzertifikate 1";
/// So oft sieht er nach, was sich auf dem PC geändert hat.
const PAUSE: u64 = 60 * SECOND;

static WAKE: Event = Event::new(false);
struct State {
    /// Zum wievielten Mal die Leitung da war, als das im Netz auffiel
    line: u32,
    net: u32,
    /// Was auf dem PC auffällt, unabhängig vom Netz
    pc: u32,
    /// Zum Netz mit dieser Leitung und diesem Router sind die Nameserver bekannt.
    names: Option<(u32, Mac)>,
    /// Wartet darauf, dass der Benutzer sagt, was für ein Netz es ist
    open: Vec<Sign>,
}
static STATE: Mutex<State> = Mutex::new(State { line: 0, net: 0, pc: 0, names: None, open: Vec::new() });

/// Im Netz ist etwas anders. Läuft mit gesperrtem Netzstapel.
pub fn moved() {
    firewall::moved();
}
/// Alles, was gerade auffällt, für die Einstellungen. Läuft mit gesperrtem Netzstapel, und mit `STATE` fragt niemand nach dem Netz.
pub fn signs(line: u32) -> u32 {
    let state = STATE.lock();
    state.pc | if state.line == line { state.net } else { 0 }
}
/// Sieht sich an, was im Netz aufgefallen ist. Das macht der Thread der Firewall, sobald er die Art des Netzes kennt.
pub fn look() {
    let Some((line, router, names, found)) = network::watched() else { return };
    let kind = firewall::kind_of(router);
    let home = firewall::is_home(router);
    let before = if names == [0; 2] || kind == 0 { None } else { identity::names(router, names) };
    let mut told = Vec::new();
    {
        let mut state = STATE.lock();
        if state.line != line {
            (state.line, state.net) = (line, 0);
            state.open.clear();
        }
        let live = state.names.replace((line, router)) == Some((line, router));
        let mut signs = core::mem::take(&mut state.open);
        signs.extend(found);
        for sign in signs {
            if sign.counts(home) && (kind != 0 || sign.counts(true)) {
                state.net |= bit(&sign);
                told.push(sign);
            } else if kind == 0 {
                state.open.push(sign);
            }
        }
        if let Some(name) = before.and_then(|before| strange_name(before, names, home, live)) {
            state.net |= SIGN_NAMES;
            drop(state);
            let old: Vec<_> = before.iter().flatten().filter(|&&old| old != 0).map(|&old| address(old)).collect();
            report(events::kind::OTHER_NAMES, vec![address(name), old.join(", ")], true);
        }
    }
    for sign in told {
        let (id, texts, loud) = match sign {
            Sign::TwoRouters { ip, known, other } => (events::kind::TWO_ROUTERS, vec![address6(ip), card(known), card(other)], true),
            // Zu Hause ist es fast immer einfach ein neuer Router.
            Sign::OtherRouter { ip, known, other } => (events::kind::OTHER_ROUTER, vec![address6(ip), card(known), card(other)], !firewall::is_home(known)),
            Sign::TwoServers { server, other, .. } => (events::kind::TWO_SERVERS, vec![address(server), address(other)], true),
            Sign::Proxy(place) => (events::kind::PROXY, vec![place, "netz".into()], true),
        };
        report(id, texts, loud);
    }
}
fn bit(sign: &Sign) -> u32 {
    match sign {
        Sign::TwoRouters { .. } => SIGN_ROUTERS,
        Sign::OtherRouter { .. } => SIGN_ROUTER,
        Sign::TwoServers { .. } => SIGN_SERVERS,
        Sign::Proxy(_) => SIGN_PROXY,
    }
}
fn address(ip: u32) -> String {
    let [a, b, c, d] = ip.to_be_bytes();
    format!("{a}.{b}.{c}.{d}")
}
fn address6(ip: u128) -> String {
    netz::as_v4(ip).map_or_else(|| core::net::Ipv6Addr::from(ip).to_string(), address)
}
fn card(mac: Mac) -> String {
    mac.map(|byte| format!("{byte:02x}")).join("-")
}
/// Schreibt es ins Ereignisprotokoll, und mit `loud` auch auf den Bildschirm.
fn report(id: u32, texts: Vec<String>, loud: bool) {
    println!("Anzeichen fürs Mithören: {id} {}", texts.join(" "));
    let (title, text) = match id {
        events::kind::TWO_ROUTERS => ("Zwei Geräte geben sich als Router aus", "Vielleicht leitet jemand deine Daten um. Gib hier lieber keine Kennwörter ein, bis das geklärt ist."),
        events::kind::OTHER_ROUTER => ("Ein anderer Router antwortet", "Das Gerät, über das deine Daten laufen, hat mitten in der Verbindung gewechselt."),
        events::kind::TWO_SERVERS => ("Zwei Geräte verteilen Adressen", "Ein zweites Gerät will bestimmen, welchen Weg deine Daten nehmen."),
        events::kind::OTHER_NAMES => ("Fremder Nameserver", "Dieses Netzwerk nennt plötzlich einen Nameserver im Internet, den es vorher nicht gab."),
        events::kind::PROXY => ("Vermittler für Webseiten", "Deine Webseiten sollen über einen fremden Rechner laufen."),
        _ => ("Neues Stammzertifikat", "Wer es ausgestellt hat, kann sich als jede Webseite ausgeben."),
    };
    events::add(events::SECURITY, events::WARNING, id, None, texts);
    if loud {
        notice::threat(accounts::current().id, title, text.into(), "ms-settings:network");
    }
}

pub fn init() {
    // Die Prüfungen haben eigene Stammzertifikate dabei und brauchen den Bildschirm für sich.
    if cfg!(feature = "selftest") {
        return;
    }
    scheduler::spawn("Wächter", NORMAL, || loop {
        check_roots();
        check_proxy();
        WAKE.wait(time::now() + PAUSE);
    });
}
fn sum(bytes: &[u8]) -> [u8; 32] {
    let mut hash = Sha256::default();
    hash.add(bytes);
    hash.finish()
}
/// Alle Stammzertifikate, die nicht von NyuOS kommen: Prüfsumme und Inhalt
fn foreign_roots() -> Vec<([u8; 32], Vec<u8>)> {
    let mut found: Vec<([u8; 32], Vec<u8>)> = Vec::new();
    let mut look = |one: &[u8], taken: &[u8]| {
        let sum = sum(one);
        if !SHIPPED.chunks_exact(32).chain(taken.chunks_exact(32)).any(|known| known == sum) && found.iter().all(|other| other.0 != sum) {
            found.push((sum, one.into()));
        }
    };
    let file = firewall::load(ROOTS).unwrap_or_default();
    let mut rest = &file[..];
    while let Some((length, tail)) = rest.split_first_chunk() {
        let Some((one, tail)) = tail.split_at_checked(u32::from_le_bytes(*length) as usize) else { break };
        look(one, &[]);
        rest = tail;
    }
    // Wem NyuOS bei Programmen glaubt, ändert sich mit der Liste von Microsoft. Nur wer nicht von dort kommt, fällt auf.
    let (listed, taken) = authorities::listed();
    listed.iter().for_each(|one| look(one.raw(), &taken));
    found
}
fn check_roots() {
    let found = foreign_roots();
    {
        let mut state = STATE.lock();
        state.pc = state.pc & !SIGN_ROOT | if found.is_empty() { 0 } else { SIGN_ROOT };
    }
    let Ok(text) = firewall::load(TOLD) else { return };
    let text = String::from_utf8_lossy(&text).into_owned();
    let told: BTreeSet<&str> = text.lines().skip(1).collect();
    let all: Vec<(String, &[u8])> = found.iter().map(|(sum, one)| (sum.iter().map(|byte| format!("{byte:02x}")).collect(), &one[..])).collect();
    if all.len() == told.len() && all.iter().all(|one| told.contains(&one.0[..])) {
        return;
    }
    // Erst merken, dann melden. Von einem schreibgeschützten Datenträger kommt die Meldung dafür nach jedem Start wieder.
    let lines: String = all.iter().map(|one| format!("{}\n", one.0)).collect();
    if fat::replace(TOLD, TOLD_NEW, format!("{HEAD}\n{lines}").as_bytes()).is_err() && REFUSED.swap(true, core::sync::atomic::Ordering::Relaxed) {
        return;
    }
    for (_, one) in all.iter().filter(|one| !told.contains(&one.0[..])) {
        let name = zert::Certificate::read(one).ok().and_then(|one| one.label()).map_or_else(|| "ohne Namen".into(), |name| notice::plain(&name));
        report(events::kind::NEW_ROOT, vec![name], true);
    }
}
static REFUSED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// NyuOS selbst benutzt keinen Vermittler, viele Browser und Programme sehen aber dort nach, wo Windows ihn einträgt.
fn proxy() -> Option<String> {
    const KEY: &str = r"Registry\Software\Microsoft\Windows\CurrentVersion\Internet Settings";
    let user = accounts::current();
    let place = |name: &str| format!(r"{}\{KEY}\={name}", user.home());
    let token = user.token();
    let text = |name: &str| fat::text_value(&place(name), Some(&token)).filter(|text| !text.is_empty());
    // Ein Wert ist eine Datei: erst die Art, dann der Inhalt.
    let is_on = firewall::load(&place("ProxyEnable")).is_ok_and(|value| value.len() == 8 && value[4..] != [0; 4]);
    let far = |text: String| {
        let near = ["localhost", "127.", "[::1]"].iter().any(|own| text.trim_start_matches("http://").trim_start_matches("https://").starts_with(own));
        (!near).then_some(text)
    };
    text("AutoConfigURL").and_then(far).or_else(|| text("ProxyServer").filter(|_| is_on).and_then(far))
}
fn check_proxy() {
    /// Zuletzt gesehen, `None` ganz am Anfang
    static LAST: Mutex<Option<Option<String>>> = Mutex::new(None);
    let now = proxy().map(|place| notice::plain(&place));
    {
        let mut state = STATE.lock();
        state.pc = state.pc & !SIGN_PROXY | if now.is_some() { SIGN_PROXY } else { 0 };
    }
    let before = LAST.lock().replace(now.clone());
    // Was beim Start schon da war, hat der Benutzer längst gesehen oder selbst eingetragen.
    if let (Some(before), Some(place)) = (before, now) {
        if before.as_ref() != Some(&place) {
            report(events::kind::PROXY, vec![place, "pc".into()], true);
        }
    }
}

#[cfg(feature = "selftest")]
pub fn test() {
    // Auf dem Datenträger der Prüfungen liegen vier zusätzliche Stammzertifikate, siehe `roots` in run.py.
    assert!(firewall::load(ROOTS).is_ok_and(|file| !file.is_empty()) && authorities::listed().0.iter().count() > 300, "Eine Liste fehlt");
    let found = foreign_roots();
    assert!(found.len() == 4, "{} fremde Stammzertifikate", found.len());
    let names: Vec<_> = found.iter().filter_map(|one| zert::Certificate::read(&one.1).ok()?.label()).collect();
    assert!(names.len() == 4 && names.iter().all(|name| !name.is_empty()), "{names:?}");
    // Noch hat niemand einen Vermittler eingetragen. Einer auf dem PC selbst zählt nicht.
    let key = format!(r"{}\Registry\Software\Microsoft\Windows\CurrentVersion\Internet Settings", &accounts::current().home()[2..]);
    assert!(proxy().is_none());
    for (place, wanted) in [("http://192.0.2.9/wpad.dat", true), ("http://127.0.0.1:8080/a.pac", false), ("", false)] {
        fat::set_text_value(&key, "AutoConfigURL", place).unwrap();
        assert!(proxy().as_deref() == wanted.then_some(place), "{place}");
    }
    assert!(address6(1 | 0xfe80 << 112) == "fe80::1" && address6(netz::v4(0xc000_0201)) == "192.0.2.1" && card([2, 0, 0, 0, 0, 0xab]) == "02-00-00-00-00-ab");
}
