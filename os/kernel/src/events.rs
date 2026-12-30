// SPDX-License-Identifier: GPL-2.0-or-later
//! Das Ereignisprotokoll: was auf diesem PC passiert ist. Format und Grenzen stehen in der Kiste `ereignisse`.
//!
//! `add` hängt nur an und kehrt sofort zurück, auch mitten in einem Absturz. Auf den Datenträger schreibt ein eigener Thread. Wer
//! etwas tat und mit welchem Programm, trägt der Kernel selbst ein. In die Protokolle des Systems schreibt außer ihm nur die
//! Dienstverwaltung, die über Sicherheit sehen nur Administratoren, und nach dem Leeren steht darin, wer es war.
use crate::{accounts, desktop::notice, fat, println, process::{self, Process}, scheduler::{self, Event, Mutex, FOREVER, NORMAL}, security::{Sid, Token},
    services, time::{self, SystemTime, SECOND}};
use alloc::{collections::BTreeSet, format, string::{String, ToString}, vec::Vec};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
pub use ereignisse::{kind, AUDIT_FAILURE, AUDIT_SUCCESS, ERROR, INFORMATION, PROGRAMS, RUNS, SECURITY, SYSTEM, WARNING};
use ereignisse::{Entry, Log, CHANNELS, MOST_DATA, MOST_TEXT, MOST_TEXTS};
use nt::{event::EventHead, Status};

/// Die Dateien gehören allein dem Kernel, siehe `fat::tree`.
const PLACES: [&str; CHANNELS] = [r"C:\Windows\Ereignisse.system", r"C:\Windows\Ereignisse.sicherheit", r"C:\Windows\Ereignisse.programme", r"C:\Windows\Ereignisse.ablauf"];
const PLACE_NEW: &str = r"C:\Windows\Ereignisse.neu";
/// So lange sammelt der Thread, bevor er schreibt. Ein Stromausfall kostet höchstens das.
const PAUSE: u64 = 3 * SECOND;

static LOGS: Mutex<[Log; CHANNELS]> = Mutex::new([const { Log::new() }; CHANNELS]);
/// Je Protokoll ein Bit: Es steht noch nicht auf dem Datenträger.
static CHANGED: AtomicU32 = AtomicU32::new(0);
static WAKE: Event = Event::new(false);
/// Immer nur einer schreibt.
static SAVING: Mutex<()> = Mutex::new(());
/// Wer angemeldet ist, auch wenn gerade ein anderer am PC sitzt
static HERE: Mutex<BTreeSet<u32>> = Mutex::new(BTreeSet::new());
/// Der Datenträger nahm etwas nicht an. Das meldet der Thread, denn wer schreibt, hält vielleicht Sperren.
static REFUSED: AtomicBool = AtomicBool::new(false);

/// Läuft, sobald Konten und Uhr bereit sind. `unreadable`: Laufwerke, die sich nicht öffnen ließen
pub fn init(unreadable: &[Status]) {
    let read = PLACES.map(|place| {
        let text = fat::open(&place.encode_utf16().collect::<Vec<_>>()).and_then(|file| file.load());
        text.map(|text| Log::read(&String::from_utf8_lossy(&text))).unwrap_or_default()
    });
    let ended = |log: &Log| log.all().iter().rev().find(|entry| [kind::STARTED, kind::ENDED].contains(&entry.id)).is_none_or(|entry| entry.id == kind::ENDED);
    let proper = ended(&read[SYSTEM as usize]);
    *LOGS.lock() = read;
    if !proper {
        add(SYSTEM, WARNING, kind::UNEXPECTED, None, Vec::new());
    }
    add(SYSTEM, INFORMATION, kind::STARTED, None, Vec::new());
    for status in unreadable {
        add(SYSTEM, ERROR, kind::DISK_UNREADABLE, None, alloc::vec![status.text().into()]);
    }
    // Ohne Kennwort gibt es kein Anmeldebild, dann ist er einfach da.
    if !accounts::asks() {
        arrived(accounts::current().id);
    }
    if scheduler::spawn("Ereignisse", NORMAL, write_down).is_none() {
        println!("Zu wenig Speicher für das Ereignisprotokoll");
    }
}
fn write_down() {
    /// Ein kaputter Datenträger steht nur alle zehn Minuten einmal da.
    const REST: u64 = 600 * SECOND;
    let mut quiet = 0;
    loop {
        WAKE.wait(FOREVER);
        scheduler::sleep_until(time::now() + PAUSE);
        if REFUSED.swap(false, Relaxed) && time::now() >= quiet {
            quiet = time::now() + REST;
            add(SYSTEM, ERROR, kind::DISK_UNSAVED, None, Vec::new());
        }
        save();
    }
}
pub fn save() {
    static TOLD: AtomicBool = AtomicBool::new(false);
    let _one = SAVING.lock();
    let changed = CHANGED.swap(0, Relaxed);
    for (channel, place) in PLACES.iter().enumerate().filter(|(channel, _)| changed & 1 << channel != 0) {
        let entries = LOGS.lock()[channel].all();
        if let Err(status) = fat::replace(place, PLACE_NEW, ereignisse::write(&entries).as_bytes()) {
            // Der nächste Eintrag versucht es wieder. Bis dahin steht alles noch im Speicher.
            CHANGED.fetch_or(1 << channel, Relaxed);
            if !TOLD.swap(true, Relaxed) {
                println!("Ereignisse nicht gespeichert: {}", status.text());
            }
        }
    }
}

fn sid_text(sid: &Sid) -> String {
    let bytes = sid.bytes();
    let mut text = format!("S-1-{}", bytes[2..8].iter().fold(0, |value, &byte| value << 8 | u64::from(byte)));
    bytes[8..].chunks_exact(4).for_each(|part| text += &format!("-{}", u32::from_le_bytes([part[0], part[1], part[2], part[3]])));
    text
}
fn account_text(who: &Token) -> String {
    services::account_of(who).map_or_else(|| who.user.to_string(), |account| account.name.into())
}
fn put(channel: u32, who: Option<&Token>, entry: Entry) {
    let entry = Entry { time: SystemTime::now().0, user: who.map(|who| sid_text(&who.user)).unwrap_or_default(), account: who.map(account_text).unwrap_or_default(), ..entry };
    LOGS.lock()[channel as usize].add(entry);
    CHANGED.fetch_or(1 << channel, Relaxed);
    WAKE.signal();
}
/// Ein Eintrag des Systems
pub fn add(channel: u32, level: u32, id: u32, who: Option<&Token>, texts: Vec<String>) {
    put(channel, who, Entry { level, id, source: "NyuOS".into(), texts, ..Entry::default() });
}

/// Ein Programm, das der Benutzer angeklickt hat, läuft jetzt.
pub fn run(process: &Process) {
    about(process, RUNS, INFORMATION, kind::RUN, alloc::vec![short_name(process), process.id.to_string()]);
}
/// Ein Programm ist zu Ende. `fault` steht fest, wenn es an einem Fehler lag: wo und bei welcher Adresse.
pub fn ended(process: &Process, chosen: bool, narrow: bool, fault: Option<(String, Option<u64>)>) {
    let status = process.status();
    if notice::is_crash(status) {
        let (place, address) = fault.unwrap_or_default();
        let address = address.map(|address| format!("0x{address:x}")).unwrap_or_default();
        about(process, SYSTEM, ERROR, kind::CRASHED, alloc::vec![short_name(process), format!("0x{:08x}", status.0), place, address,
            if narrow { "32" } else { "64" }.into(), process.id.to_string()]);
    } else if chosen {
        about(process, RUNS, INFORMATION, kind::LEFT, alloc::vec![short_name(process), process.id.to_string(), status.0.to_string()]);
    }
}
fn about(process: &Process, channel: u32, level: u32, id: u32, texts: Vec<String>) {
    put(channel, Some(&process.token), Entry { level, id, source: "NyuOS".into(), program: path(process), texts, ..Entry::default() });
}
fn path(process: &Process) -> String {
    fat::with_drive(&String::from_utf16_lossy(&process.program.path))
}
fn short_name(process: &Process) -> String {
    let path = path(process);
    path.rsplit('\\').next().unwrap_or(&path).into()
}

/// Jemand ist am PC: Er hat sich angemeldet oder war es schon.
/// Hat er sich angemeldet und nicht nur entsperrt?
pub fn arrived(id: u32) -> bool {
    let new = HERE.lock().insert(id);
    account(AUDIT_SUCCESS, if new { kind::SIGNED_IN } else { kind::UNLOCKED }, id);
    new
}
pub fn left(id: u32) {
    if HERE.lock().remove(&id) {
        account(AUDIT_SUCCESS, kind::SIGNED_OUT, id);
    }
}
/// Das Kennwort stimmte nicht. Einen Namen, den es nicht gibt, schreibt niemand auf: Es könnte ein Kennwort im falschen Feld sein.
pub fn turned_away(id: Option<u32>, status: Status) {
    match (id, status) {
        (Some(id), Status::ACCOUNT_LOCKED_OUT) => account(AUDIT_FAILURE, kind::LOCKED_OUT, id),
        (Some(id), Status::WRONG_PASSWORD) => account(AUDIT_FAILURE, kind::WRONG_PASSWORD, id),
        (None, _) => add(SECURITY, AUDIT_FAILURE, kind::UNKNOWN_NAME, None, Vec::new()),
        _ => {}
    }
}
fn account(level: u32, id: u32, account: u32) {
    let who = Token::of(Sid::account(account));
    add(SECURITY, level, id, Some(&who), alloc::vec![accounts::name_of(account).unwrap_or_default()]);
}
/// Antwort auf eine Karte, die nach Administratorrechten fragte
pub fn decided(name: &str, user: u32, admin: Option<&Token>) {
    let who = Token::of(Sid::account(user));
    match admin {
        Some(admin) => add(SECURITY, AUDIT_SUCCESS, kind::GRANTED, Some(&who), alloc::vec![name.into(), account_text(admin)]),
        None => add(SECURITY, AUDIT_FAILURE, kind::REFUSED, Some(&who), alloc::vec![name.into()]),
    }
}
/// Kurz bevor der Datenträger zugeht. Danach steht nichts mehr darin.
pub fn shut_down(again: bool) {
    add(SYSTEM, INFORMATION, kind::ENDED, None, alloc::vec![if again { "neu" } else { "aus" }.into()]);
    save();
}
/// Der Datenträger hat etwas nicht angenommen. Geht überall, denn es merkt sich das nur.
pub fn disk_refused() {
    if !REFUSED.swap(true, Relaxed) {
        WAKE.signal();
    }
}

/// Siehe `NyuWriteEvent`
pub fn write(caller: &Process, who: &Token, head: EventHead, text: u64, data: u64) -> Result<(), Status> {
    if who.is_confined() || caller.token.is_confined() {
        return Err(Status::ACCESS_DENIED);
    }
    if head.channel != PROGRAMS && !(head.channel == SYSTEM && services::is_manager(caller)) {
        return Err(if (head.channel as usize) < CHANNELS { Status::ACCESS_DENIED } else { Status::INVALID_PARAMETER });
    }
    // 0 heißt bei Windows Erfolg.
    if ![0, ERROR, WARNING, INFORMATION, AUDIT_SUCCESS, AUDIT_FAILURE].contains(&head.level) || head.named > 1 {
        return Err(Status::INVALID_PARAMETER);
    }
    if head.text as usize > MOST_TEXT || head.data as usize > MOST_DATA {
        return Err(Status::NAME_TOO_LONG);
    }
    process::check_memory()?;
    let load = |from: u64, length: u32| -> Result<Vec<u8>, Status> {
        let mut bytes = alloc::vec![0; length as usize];
        if length > 0 {
            crate::memory::user::read_bytes(from, &mut bytes)?;
        }
        Ok(bytes)
    };
    let (text, data) = (load(text, head.text)?, load(data, head.data)?);
    let text = core::str::from_utf8(&text).ok().and_then(|text| text.strip_suffix('\0')).ok_or(Status::INVALID_PARAMETER)?;
    let mut parts = text.split('\0').map(String::from);
    let source = parts.next().filter(|source| !source.is_empty()).ok_or(Status::INVALID_PARAMETER)?;
    let texts: Vec<String> = parts.take(MOST_TEXTS + 1).collect();
    if texts.len() > MOST_TEXTS {
        return Err(Status::INVALID_PARAMETER);
    }
    put(head.channel, Some(who), Entry { level: head.level, id: head.id, category: head.category, source, program: path(caller), data, texts, named: head.named != 0, ..Entry::default() });
    Ok(())
}
/// Siehe `NyuQueryEvents`
pub fn list(who: &Token, channel: u32, after: u32) -> Result<String, Status> {
    if channel as usize >= CHANNELS {
        return Err(Status::INVALID_PARAMETER);
    }
    if who.is_confined() || channel == SECURITY && !who.is_admin() {
        return Err(Status::ACCESS_DENIED);
    }
    process::check_room(2 * ereignisse::MOST_BYTES)?;
    let own = sid_text(&who.user);
    let mut entries = LOGS.lock()[channel as usize].all();
    // Was andere Benutzer tun, geht nur Administratoren etwas an. Das System und seine Dienste haben die Nummern 18 bis 20.
    entries.retain(|entry| entry.number > after
        && (who.is_admin() || entry.user.is_empty() || entry.user == own || ["S-1-5-18", "S-1-5-19", "S-1-5-20"].contains(&&entry.user[..])));
    Ok(ereignisse::write(&entries))
}
/// Siehe `NyuClearEvents`
pub fn clear(who: &Token, channel: u32) -> Result<(), Status> {
    if channel as usize >= CHANNELS {
        return Err(Status::INVALID_PARAMETER);
    }
    if !who.is_admin() || who.is_confined() {
        return Err(Status::ACCESS_DENIED);
    }
    LOGS.lock()[channel as usize].clear();
    let name = ["System", "Sicherheit", "Programme", "Ablauf"][channel as usize];
    // Auch dort, wo es jeder sieht
    for channel in [channel, SECURITY].into_iter().take(if channel == SECURITY { 1 } else { 2 }) {
        add(channel, WARNING, kind::CLEARED, Some(who), alloc::vec![name.into()]);
    }
    Ok(())
}

/// Damit gemeldete Abstürze nicht wie verlorener Speicher aussehen
#[cfg(feature = "selftest")]
pub fn forget() {
    LOGS.lock().iter_mut().for_each(|log| *log = Log::new());
}
#[cfg(feature = "selftest")]
pub fn test() {
    let (user, admin) = (Token::user(), Token::admin());
    let newest = |channel: u32| LOGS.lock()[channel as usize].newest().cloned().unwrap();
    // Wer was sieht
    turned_away(Some(1000), Status::WRONG_PASSWORD);
    assert!(newest(SECURITY).id == kind::WRONG_PASSWORD && newest(SECURITY).account == "Nutzer", "{:?}", newest(SECURITY));
    assert!(list(&user, SECURITY, 0) == Err(Status::ACCESS_DENIED) && list(&admin, SECURITY, 0).is_ok_and(|text| !text.is_empty()));
    let other = Token::of(Sid::account(1234));
    add(SYSTEM, ERROR, kind::CRASHED, Some(&other), alloc::vec!["fremd.exe".into()]);
    let seen = |who: &Token| list(who, SYSTEM, 0).unwrap().contains("fremd.exe");
    assert!(!seen(&user) && seen(&other) && seen(&admin), "Ereignisse anderer Benutzer sind sichtbar");
    assert!(list(&user, 4, 0) == Err(Status::INVALID_PARAMETER) && list(&user, SYSTEM, u32::MAX).as_deref() == Ok(""));
    let low = user.clone().at(crate::security::LOW);
    assert!(list(&low, SYSTEM, 0) == Err(Status::ACCESS_DENIED));
    // Leeren hinterlässt, wer es war.
    assert!(clear(&user, SYSTEM) == Err(Status::ACCESS_DENIED) && seen(&admin));
    clear(&admin, SYSTEM).unwrap();
    assert!(!seen(&admin) && [SYSTEM, SECURITY].iter().all(|&channel| newest(channel).id == kind::CLEARED && newest(channel).account == "Nutzer"));
    clear(&admin, SECURITY).unwrap();
    assert!(LOGS.lock()[SECURITY as usize].all().len() == 1 && newest(SECURITY).id == kind::CLEARED);
    // Nach dem Speichern steht dasselbe da, und an die Datei kommt niemand.
    save();
    let wide = |place: &str| place.encode_utf16().collect::<Vec<_>>();
    let text = fat::open(&wide(PLACES[SECURITY as usize])).and_then(|file| file.load()).unwrap();
    assert!(Log::read(core::str::from_utf8(&text).unwrap()).all() == LOGS.lock()[SECURITY as usize].all());
    for place in PLACES.iter().chain(&[PLACE_NEW]) {
        assert!(fat::open_as(&wide(place), Some(&Token::system()), &fat::Request::reading()).is_err(), "{place} ist offen");
    }
    forget();
    println!("Ereignisprotokoll: OK");
}
