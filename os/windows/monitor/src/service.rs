// SPDX-License-Identifier: GPL-2.0-or-later
//! Dienste abfragen und ändern, gemeinsam für den Systemmonitor und das Admin Center. Gefragt wird die Dienstverwaltung, und zwar immer nebenher: Sie darf sich Zeit lassen, ohne dass das Fenster
//! stehen bleibt. Ob jemand etwas ändern darf, entscheidet nur sie. Ohne Administratorrechte erledigt das das eigene Programm in
//! einem zweiten Prozess, vor dem NyuOS nachfragt.
use crate::{common, user};
use alloc::{boxed::Box, format, string::String, vec, vec::Vec};
use client::{kernel32::*, last_error, Mutex};
use core::{ptr::{null, null_mut}, sync::atomic::{AtomicBool, Ordering::Relaxed}};
use gui::{wide, PostMessageW};

#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn OpenSCManagerW(machine: *const u16, database: *const u16, access: u32) -> u64;
    fn OpenServiceW(manager: u64, name: *const u16, access: u32) -> u64;
    fn CloseServiceHandle(handle: u64) -> i32;
    fn EnumServicesStatusExW(manager: u64, level: u32, kind: u32, state: u32, buffer: *mut u64, size: u32, needed: *mut u32, count: *mut u32,
        resume: *mut u32, group: *const u16) -> i32;
    fn QueryServiceConfigW(service: u64, buffer: *mut u64, size: u32, needed: *mut u32) -> i32;
    fn QueryServiceConfig2W(service: u64, level: u32, buffer: *mut u64, size: u32, needed: *mut u32) -> i32;
    fn QueryServiceStatusEx(service: u64, level: u32, status: *mut [u32; 9], size: u32, needed: *mut u32) -> i32;
    fn StartServiceW(service: u64, count: u32, words: *const *const u16) -> i32;
    fn ControlService(service: u64, code: u32, status: *mut [u32; 9]) -> i32;
    fn ChangeServiceConfigW(service: u64, kind: u32, start: u32, error: u32, path: *const u16, group: *const u16, tag: *mut u32,
        needs: *const u16, account: *const u16, password: *const u16, display: *const u16) -> i32;
    fn ChangeServiceConfig2W(service: u64, level: u32, info: *const u64) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateThread(security: u64, stack: u64, entry: unsafe extern "system" fn(u64) -> u32, argument: u64, flags: u32, id: u64) -> u64;
}

const STOPPED: u32 = 1;
const START_PENDING: u32 = 2;
const STOP_PENDING: u32 = 3;
const RUNNING: u32 = 4;
const AUTOMATIC: u32 = 2;
const BY_HAND: u32 = 3;
const DISABLED: u32 = 4;
const KEEP: u32 = u32::MAX;
const MORE_DATA: u32 = 234;
/// Der Benutzer hat selbst Nein gesagt.
const CANCELLED: u32 = 1223;
/// Seit dem Hochfahren hat ihn noch niemand gestartet.
const NEVER: u32 = 1077;
/// So lange darf ein Dienst brauchen, um anzuhalten oder zu starten.
const PATIENCE: u32 = 30_000;

/// Fenster: Die Antwort liegt bereit, oder eine Änderung ist fertig. Der Inhalt steht in `ANSWER` und `RESULT`, denn eine Nachricht
/// kann auch ein anderes Programm schicken.
pub const ANSWERED: u32 = 0x8001;
pub const CHANGED: u32 = 0x8002;
static ANSWER: Mutex<Option<Result<Vec<Service>, u32>>> = Mutex::new(None);
static RESULT: Mutex<Option<u32>> = Mutex::new(None);
/// Es fragt schon einer, und es ändert schon einer.
static ASKING: AtomicBool = AtomicBool::new(false);
static CHANGING: AtomicBool = AtomicBool::new(false);

pub struct Service {
    pub key: u64,
    pub name: String,
    pub display: String,
    pub about: String,
    /// SERVICE_STATUS_PROCESS
    pub status: [u32; 9],
    start: u32,
    delayed: bool,
    /// Mit ihm steht und fällt das System, oder er gehört dazu.
    pub vital: bool,
    pub path: String,
    account: String,
    /// Was beim ersten Absturz passiert: 1 neu starten, 2 PC neu starten, 3 Befehl
    failure: u32,
    pub needs: Vec<String>,
}
impl Service {
    pub fn state(&self) -> &'static str {
        match self.status[1] {
            STOPPED if self.start == DISABLED => "Ausgeschaltet",
            STOPPED => "Angehalten",
            START_PENDING => "Startet",
            STOP_PENDING => "Hält an",
            RUNNING => "Läuft",
            _ => "Pausiert",
        }
    }
    pub fn start(&self) -> &'static str {
        match self.start {
            AUTOMATIC if self.delayed => "Automatisch, verzögert",
            AUTOMATIC => "Automatisch",
            BY_HAND => "Von Hand",
            DISABLED => "Aus",
            _ => "Beim Hochfahren",
        }
    }
    pub fn account(&self) -> &str {
        let lower = self.account.to_lowercase();
        match lower.rsplit('\\').next().unwrap_or("") {
            "" | "localsystem" | "system" => "Lokales System",
            "localservice" | "local service" | "lokaler dienst" => "Lokaler Dienst",
            "networkservice" | "network service" | "netzwerkdienst" => "Netzwerkdienst",
            _ => &self.account,
        }
    }
    pub fn failure(&self) -> &'static str {
        match self.failure {
            1 => "Neu starten",
            2 => "PC neu starten",
            3 => "Befehl ausführen",
            _ => "Nichts tun",
        }
    }
    pub fn file(&self) -> &str {
        program(&self.path).rsplit('\\').next().unwrap_or("")
    }
    pub fn process(&self) -> Option<u32> {
        Some(self.status[7]).filter(|&id| id != 0 && self.status[1] != STOPPED)
    }
    pub fn runs(&self) -> bool {
        self.status[1] == RUNNING
    }
    /// Er sollte von selbst laufen, steht aber mit einem Fehler da.
    #[allow(dead_code)] // Das meldet nur das Admin Center.
    pub fn is_missing(&self) -> bool {
        self.start == AUTOMATIC && self.status[1] == STOPPED && !matches!(self.status[3], 0 | NEVER)
    }
    /// Was sich gerade mit ihm tun lässt
    pub fn orders(&self) -> Vec<(&'static str, Order)> {
        // SERVICE_ACCEPT_STOP
        let stops = self.status[1] == RUNNING && self.status[2] & 1 != 0 && !self.vital;
        match self.status[1] {
            _ if stops => Vec::from([("Neu starten", Order::Restart), ("Anhalten", Order::Stop)]),
            STOPPED if self.start != DISABLED => Vec::from([("Starten", Order::Start)]),
            _ => Vec::new(),
        }
    }
}
/// Programmdatei aus einer Befehlszeile. Ohne Anführungszeichen endet sie nach „.exe“.
fn program(line: &str) -> &str {
    let line = line.trim();
    if let Some(rest) = line.strip_prefix('"') {
        return rest.split('"').next().unwrap_or(rest);
    }
    match line.to_ascii_lowercase().find(".exe") {
        Some(at) => &line[..at + 4],
        None => line.split(' ').next().unwrap_or(line),
    }
}
/// Gehört er zum System? Dann hält ihn hier niemand aus Versehen an.
fn is_vital(path: &str, error: u32) -> bool {
    const CRITICAL: u32 = 3;
    let path = program(path).to_lowercase().replace("%systemroot%", r"c:\windows").replace("%windir%", r"c:\windows");
    error == CRITICAL || path.trim_start_matches(r"\??\").trim_start_matches(r"\systemroot\").starts_with(r"c:\windows\")
}

struct Handle(u64);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { CloseServiceHandle(self.0) };
    }
}
fn handle(value: u64) -> Result<Handle, u32> {
    if value != 0 { Ok(Handle(value)) } else { Err(last_error()) }
}
fn check(answer: i32) -> Result<(), u32> {
    if answer != 0 { Ok(()) } else { Err(last_error()) }
}
unsafe fn text(place: u64) -> String {
    if place == 0 { String::new() } else { String::from_utf16_lossy(base::text::slice(place as *const u16)) }
}
/// Eine Antwort, deren Texte weiter hinten in ihr selbst liegen
unsafe fn ask(mut query: impl FnMut(*mut u64, u32, *mut u32) -> i32) -> Result<Vec<u64>, u32> {
    let (mut buffer, mut needed) = (vec![0u64; 512], 0);
    loop {
        let room = 8 * buffer.len() as u32;
        match check(query(buffer.as_mut_ptr(), room, &mut needed)) {
            Err(122 | MORE_DATA) if needed > room => buffer.resize(needed as usize / 8 + 1, 0),
            result => return result.map(|()| buffer),
        }
    }
}
unsafe fn read(manager: &Handle, name: String, display: String, status: [u32; 9]) -> Result<Service, u32> {
    // SERVICE_QUERY_CONFIG
    let service = handle(OpenServiceW(manager.0, wide(&name).as_ptr(), 1))?;
    // QUERY_SERVICE_CONFIGW: Art und Start, Fehlerstufe, Pfad, Gruppe, Nummer, Abhängigkeiten, Konto, Anzeigename
    let config = ask(|buffer, room, needed| QueryServiceConfigW(service.0, buffer, room, needed))?;
    let extra = |level: u32| ask(|buffer, room, needed| QueryServiceConfig2W(service.0, level, buffer, room, needed));
    let mut needs = Vec::new();
    let mut at = config[5];
    while at != 0 {
        let one = text(at);
        if one.is_empty() {
            break;
        }
        at += 2 * (one.encode_utf16().count() as u64 + 1);
        needs.push(one);
    }
    let about = extra(1).map(|info| text(info[0])).unwrap_or_default();
    // SERVICE_FAILURE_ACTIONSW: Frist, Meldung, Befehl, Anzahl und Schritte zu je zwei Zahlen
    let failure = extra(2).map_or(0, |info| if info[3] as u32 != 0 && info[4] != 0 { (info[4] as *const u32).read() } else { 0 });
    let (path, start) = (text(config[2]), (config[0] >> 32) as u32);
    Ok(Service { key: common::key(&name), vital: is_vital(&path, config[1] as u32), delayed: start == AUTOMATIC && extra(3).is_ok_and(|info| info[0] as u32 != 0),
        // Ein Verweis auf eine Bibliothek ist kein Text zum Lesen.
        about: if about.starts_with('@') { String::new() } else { about }, account: text(config[6]), name, display, status, start, path, failure, needs })
}
unsafe fn read_all() -> Result<Vec<Service>, u32> {
    const PROGRAMS: u32 = 0x30;
    const ALL: u32 = 3;
    const ROOM: u32 = 65_536;
    // SC_MANAGER_CONNECT, SC_MANAGER_ENUMERATE_SERVICE
    let manager = handle(OpenSCManagerW(null(), null(), 5))?;
    let (mut found, mut resume, mut buffer) = (Vec::new(), 0, vec![0u64; ROOM as usize / 8]);
    loop {
        let mut count = 0;
        let result = check(EnumServicesStatusExW(manager.0, 0, PROGRAMS, ALL, buffer.as_mut_ptr(), ROOM, &mut 0, &mut count, &mut resume, null()));
        if let Err(error) = result.or_else(|error| if error == MORE_DATA { Ok(()) } else { Err(error) }) {
            return Err(error);
        }
        // Je Eintrag zwei Zeiger und neun Zahlen, auf acht Bytes aufgerundet
        for entry in buffer.chunks_exact(7).take(count as usize) {
            let mut status = [0; 9];
            status.iter_mut().enumerate().for_each(|(i, value)| *value = (entry[2 + i / 2] >> (32 * (i % 2))) as u32);
            // Zwischendurch kann einer verschwinden.
            found.extend(read(&manager, text(entry[0]), text(entry[1]), status));
        }
        if result.is_ok() || count == 0 {
            break;
        }
    }
    found.sort_by_cached_key(|service: &Service| service.display.to_lowercase());
    Ok(found)
}
unsafe extern "system" fn answer(window: u64) -> u32 {
    let result = read_all();
    *ANSWER.lock() = Some(result);
    ASKING.store(false, Relaxed);
    PostMessageW(window, ANSWERED, 0, 0);
    0
}
/// Holt eine neue Liste, wenn nicht schon jemand unterwegs ist.
pub unsafe fn refresh(window: u64) {
    if !ASKING.swap(true, Relaxed) {
        let thread = CreateThread(0, 0, answer, window, 0, 0);
        if thread == 0 {
            ASKING.store(false, Relaxed);
        } else {
            CloseHandle(thread);
        }
    }
}
pub fn answered() -> Option<Result<Vec<Service>, u32>> {
    ANSWER.lock().take()
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Order {
    Start,
    Stop,
    Restart,
    /// Startart, und ob verzögert
    Kind(u32, bool),
    /// Nach einem Absturz neu starten?
    Failure(bool),
}
/// So steht es auf der Karte, mit der NyuOS nachfragt.
const WORDS: [(&str, Order); 9] = [("starten", Order::Start), ("anhalten", Order::Stop), ("neustarten", Order::Restart), ("start-automatisch", Order::Kind(AUTOMATIC, false)),
    ("start-verzögert", Order::Kind(AUTOMATIC, true)), ("start-von-hand", Order::Kind(BY_HAND, false)), ("start-aus", Order::Kind(DISABLED, false)),
    ("nach-absturz-starten", Order::Failure(true)), ("nach-absturz-nichts", Order::Failure(false))];
/// Startarten zur Auswahl, in der Reihenfolge des Menüs
pub const KINDS: [(&str, Order); 4] = [("Automatisch", Order::Kind(AUTOMATIC, false)), ("Automatisch, verzögert", Order::Kind(AUTOMATIC, true)),
    ("Von Hand", Order::Kind(BY_HAND, false)), ("Aus", Order::Kind(DISABLED, false))];
pub const FAILURES: [(&str, Order); 2] = [("Neu starten", Order::Failure(true)), ("Nichts tun", Order::Failure(false))];

/// Wartet, bis er nicht mehr in diesem Zustand ist, und liefert den neuen.
unsafe fn leave(service: &Handle, pending: impl Fn(u32) -> bool) -> Result<[u32; 9], u32> {
    let end = GetTickCount64() + u64::from(PATIENCE);
    loop {
        let mut status = [0; 9];
        check(QueryServiceStatusEx(service.0, 0, &mut status, 36, &mut 0))?;
        if !pending(status[1]) {
            return Ok(status);
        }
        if GetTickCount64() > end {
            return Err(1053);
        }
        Sleep(50);
    }
}
unsafe fn stop(service: &Handle) -> Result<(), u32> {
    check(ControlService(service.0, 1, &mut [0; 9]))?;
    leave(service, |state| state != STOPPED).map(drop)
}
unsafe fn begin(service: &Handle) -> Result<(), u32> {
    check(StartServiceW(service.0, 0, null()))?;
    match leave(service, |state| state == START_PENDING)? {
        // Er hat gleich wieder aufgegeben.
        [_, STOPPED, _, error, ..] if error != 0 => Err(error),
        _ => Ok(()),
    }
}
unsafe fn work(name: &str, order: Order) -> Result<(), u32> {
    let manager = handle(OpenSCManagerW(null(), null(), 1))?;
    let name = wide(name);
    // Abfragen, ändern, Zustand abfragen, starten und anhalten, je nachdem, was nötig ist
    let access = match order {
        Order::Start => 0x14,
        Order::Stop => 0x25,
        Order::Restart => 0x35,
        Order::Kind(..) => 3,
        Order::Failure(_) => 0x13,
    };
    let service = handle(OpenServiceW(manager.0, name.as_ptr(), access))?;
    if matches!(order, Order::Stop | Order::Restart | Order::Kind(..) | Order::Failure(_)) {
        let config = ask(|buffer, room, needed| QueryServiceConfigW(service.0, buffer, room, needed))?;
        if is_vital(&text(config[2]), config[1] as u32) {
            return Err(5);
        }
    }
    match order {
        Order::Start => begin(&service),
        Order::Stop => stop(&service),
        Order::Restart => stop(&service).and_then(|()| begin(&service)),
        Order::Kind(start, delayed) => {
            check(ChangeServiceConfigW(service.0, KEEP, start, KEEP, null(), null(), null_mut(), null(), null(), null(), null()))?;
            if start == AUTOMATIC { check(ChangeServiceConfig2W(service.0, 3, &u64::from(delayed))) } else { Ok(()) }
        }
        Order::Failure(again) => {
            // Dreimal nach je einer Minute, nach einem Tag ohne Absturz zählt es von vorn. Meldung und Befehl bleiben.
            let steps = [[1u32, 60_000]; 3];
            let info = [86_400, 0, 0, if again { 3 } else { 0 }, steps.as_ptr() as u64];
            check(ChangeServiceConfig2W(service.0, 2, info.as_ptr()))
        }
    }
}
/// Erledigt, was auf der Befehlszeile steht. Das Ergebnis ist eine Fehlernummer von Windows.
pub fn run(line: &str) -> u32 {
    let Some((word, name)) = line.split_once(' ') else { return 87 };
    match WORDS.iter().find(|one| one.0 == word) {
        Some(&(_, order)) => unsafe { work(name, order) }.err().unwrap_or(0),
        None => 87,
    }
}
struct Change {
    window: u64,
    name: String,
    order: Order,
}
unsafe extern "system" fn change_now(argument: u64) -> u32 {
    let Change { window, name, order } = *Box::from_raw(argument as *mut Change);
    let code = if user::is_admin() { work(&name, order).err().unwrap_or(0) } else {
        let word = WORDS.iter().find(|one| one.1 == order).map_or("", |one| one.0);
        // Etwas länger, als der andere Prozess selbst wartet
        common::elevated(window, &format!("{}{word} {name}", crate::SERVICE), 2 * PATIENCE + 10_000).unwrap_or(CANCELLED)
    };
    *RESULT.lock() = Some(code);
    CHANGING.store(false, Relaxed);
    PostMessageW(window, CHANGED, 0, 0);
    0
}
/// Gibt einem Dienst einen Auftrag. Das kann dauern, deshalb auch nebenher.
pub unsafe fn change(window: u64, name: &str, order: Order) {
    if CHANGING.swap(true, Relaxed) {
        return;
    }
    let work = Box::into_raw(Box::new(Change { window, name: name.into(), order }));
    let thread = CreateThread(0, 0, change_now, work as u64, 0, 0);
    if thread == 0 {
        drop(Box::from_raw(work));
        CHANGING.store(false, Relaxed);
    } else {
        CloseHandle(thread);
    }
}
/// Woran die letzte Änderung gescheitert ist
pub fn problem() -> Option<String> {
    Some(match RESULT.lock().take()? {
        0 | CANCELLED => return None,
        5 => "Dafür fehlen die Rechte.".into(),
        1051 => "Andere Dienste brauchen ihn noch. Halte zuerst die an.".into(),
        1052 | 1061 => "Der Dienst nimmt das gerade nicht an.".into(),
        1053 | 258 => "Der Dienst antwortet nicht.".into(),
        1056 => "Der Dienst läuft schon.".into(),
        1058 => "Der Dienst ist ausgeschaltet.".into(),
        1060 => "Diesen Dienst gibt es nicht mehr.".into(),
        1062 => "Der Dienst läuft gerade nicht.".into(),
        1068 | 1075 => "Ein Dienst, den er braucht, lässt sich nicht starten.".into(),
        2 | 3 => "Das Programm dieses Diensts fehlt.".into(),
        code => format!("Das ging nicht (Fehler {code})."),
    })
}
