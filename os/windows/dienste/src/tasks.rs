// SPDX-License-Identifier: GPL-2.0-or-later
//! Geplante Aufgaben. Jede ist wie bei Windows eine XML-Datei unter `C:\Windows\System32\Tasks`, lesen und ändern darf sie dort nur das System.
//!
//! Für wen eine Aufgabe läuft, steht in ihr. Beim Anlegen wird geprüft, ob der Aufrufer das bestimmen darf: Ohne Administratorrechte geht nur
//! das eigene Konto ohne besondere Rechte. Wer eingesperrt ist, etwa ein Hilfsprozess eines Browsers, darf gar nichts planen.
use crate::{spawn, wide, wire::{Reader, Writer}, world::ENDING};
use alloc::{format, string::String, vec, vec::Vec};
use aufgaben::{edit::{put, write, INFO, PARTS}, Problem, Several, Task, When};
use client::{kernel32::*, last_error, ntdll::{RtlWaitOnAddress, RtlWakeAddressAll}, Mutex};
use core::{ptr::null, sync::atomic::{AtomicU32, Ordering::*}};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: *const u64, how: u32, flags: u32, template: u64) -> u64;
    fn CreateDirectoryW(name: *const u16, security: *const u64) -> i32;
    fn RemoveDirectoryW(name: *const u16) -> i32;
    fn DeleteFileW(name: *const u16) -> i32;
    fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
    fn FindFirstFileW(name: *const u16, found: *mut Found) -> u64;
    fn FindNextFileW(search: u64, found: *mut Found) -> i32;
    fn FindClose(search: u64) -> i32;
    fn GetSystemTimeAsFileTime(time: *mut nt::Full);
    fn FileTimeToLocalFileTime(time: *const nt::Full, local: *mut nt::Full) -> i32;
    fn WaitForSingleObject(handle: u64, milliseconds: u32) -> u32;
    fn TerminateProcess(process: u64, code: u32) -> i32;
    fn GetExitCodeProcess(process: u64, code: *mut u32) -> i32;
    fn GetSystemPowerStatus(status: *mut u8) -> i32;
}
#[bridge::import]
#[link(name = "ntdll", kind = "raw-dylib")]
extern "system" {
    fn NyuQueryMode(state: *mut [u32; nt::window::MODE_WORDS]) -> nt::Status;
    fn NyuQueryNetwork(info: *mut nt::net::NetworkInfo) -> nt::Status;
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn ConvertStringSecurityDescriptorToSecurityDescriptorW(text: *const u16, revision: u32, result: *mut u64, size: *mut u32) -> i32;
    fn SystemFunction036(buffer: *mut u8, length: u32) -> u8;
}
/// WIN32_FIND_DATAW
#[repr(C)]
struct Found {
    attributes: u32,
    head: [u32; 10],
    name: [u16; 260],
    short: [u16; 14],
}

const PLACE: &str = r"C:\Windows\System32\Tasks";
/// Wann jede Aufgabe zuletzt lief. Die Beschreibungen ändert ein Lauf nicht.
const RUNS: &str = r"C:\Windows\System32\config\Aufgaben.txt";
const RUNS_NEW: &str = r"C:\Windows\System32\config\Aufgaben.neu";
/// So viele Aufgaben darf jemand ohne Administratorrechte haben, und so viele gibt es insgesamt.
const MOST_OWN: usize = 256;
const MOST: usize = 4096;
/// Jeder Lauf kostet hier einen Thread.
const MOST_RUNNING: usize = 128;
/// So lange nach der Zeit startet eine Aufgabe noch, die Verpasstes nicht nachholen will.
const LATE: i64 = 60;
/// So viele Sekunden muss niemand etwas getan haben, damit „gerade nichts los ist“.
const IDLE_AFTER: i64 = 600;
/// So viele Läufe bleiben je Aufgabe im Verlauf.
const MOST_HISTORY: usize = 10;

const FILE_NOT_FOUND: u32 = 0x8007_0002;
const PATH_NOT_FOUND: u32 = 0x8007_0003;
const ACCESS_DENIED: u32 = 0x8007_0005;
const NOT_SUPPORTED: u32 = 0x8007_0032;
const INVALID: u32 = 0x8007_0057;
const BAD_NAME: u32 = 0x8007_007b;
const NOT_EMPTY: u32 = 0x8007_0091;
const EXISTS: u32 = 0x8007_00b7;
const NO_ACCOUNT: u32 = 0x8007_0534;
const DISABLED: u32 = 0x8004_1326; // SCHED_E_TASK_DISABLED
const ALREADY_RUNNING: u32 = 0x8004_131f;
/// SCHED_S_TASK_QUEUED und der Grund, warum etwas nicht anlief
const QUEUED: u32 = 0x4_1325;
const NOT_NOW: u32 = 0x8007_10e0; // ERROR_REQUEST_REFUSED
const NOT_RUNNING: u32 = 0x8004_130b;
/// Kein Fehler: lief noch nie, läuft gerade, vom Benutzer beendet
const NEVER_RAN: u32 = 0x4_1303;
const RUNS_NOW: u32 = 0x4_1301;
const TERMINATED: u32 = 0x4_1306;

/// Wer fragt
#[derive(Clone, Copy)]
pub struct Caller {
    pub rank: u32,
    pub account: u32,
}
/// Für wen eine Aufgabe läuft
#[derive(Clone, Copy, PartialEq)]
enum Who {
    /// Konto eines Diensts, siehe `PS_ATTRIBUTE_SERVICE`
    Service(u64),
    User(u32),
    /// Alle Angemeldeten
    Everyone,
}
impl Who {
    fn read(task: &Task, caller: Caller) -> Result<Self, u32> {
        match (task.user.as_deref(), task.group.as_deref()) {
            (None, None) if caller.account != 0 => Ok(Who::User(caller.account)),
            (None, None) => Ok(Who::Service(0)),
            (None, Some("S-1-5-32-545" | "S-1-5-4" | "S-1-5-11" | "S-1-1-0")) => Ok(Who::Everyone),
            (Some("S-1-5-18"), None) => Ok(Who::Service(0)),
            (Some("S-1-5-19"), None) => Ok(Who::Service(1)),
            (Some("S-1-5-20"), None) => Ok(Who::Service(2)),
            (Some(user), None) => user.strip_prefix("S-1-5-21-0-0-0-").and_then(|id| id.parse().ok()).map(Who::User).ok_or(NO_ACCOUNT),
            _ => Err(NO_ACCOUNT),
        }
    }
    fn sid(self) -> Option<String> {
        match self {
            Who::Service(kind) => Some(format!("S-1-5-{}", 18 + kind)),
            Who::User(id) => Some(format!("S-1-5-21-0-0-0-{id}")),
            Who::Everyone => None,
        }
    }
}
struct Entry {
    /// Ändert sich mit jeder neuen Fassung. Wer noch auf eine alte wartet, merkt es daran.
    id: u32,
    path: String,
    text: String,
    task: Task,
    who: Who,
    /// Wann sie angelegt wurde oder zuletzt dran war, Weltzeit in Sekunden
    since: i64,
    last: i64,
    result: u32,
    /// Zeit an der Wand
    next: Option<i64>,
    running: Vec<u32>,
    queued: bool,
    /// Fällig, aber die Bedingungen passen gerade nicht: bis wann sie wartet (Weltzeit) und was ihr mitgegeben wurde
    waiting: Option<(i64, Option<String>)>,
    /// Zeit und Ergebnis, das neueste zuletzt
    history: Vec<(i64, u32)>,
}
impl Entry {
    fn plan(&mut self, after: i64, here: i64) {
        let most = self.task.triggers.iter().map(|trigger| trigger.random).max().unwrap_or(0);
        self.next = self.task.next(after, here).filter(|_| self.task.enabled).map(|next| if next > after { next + random(most) } else { next });
    }
    fn state(&self) -> u32 {
        if !self.running.is_empty() { 4 } else if self.queued || self.waiting.is_some() { 2 } else if self.task.enabled { 3 } else { 1 }
    }
    fn is_managed_by(&self, caller: Caller) -> bool {
        caller.rank > 0 || self.who == Who::User(caller.account) && !self.task.highest
    }
    fn is_seen_by(&self, caller: Caller) -> bool {
        caller.rank > 0 || matches!(self.who, Who::User(id) if id == caller.account)
    }
}
/// Eine Zahl von 0 bis `most`
fn random(most: i64) -> i64 {
    let mut bytes = [0; 8];
    if most <= 0 || unsafe { SystemFunction036(bytes.as_mut_ptr(), 8) } == 0 {
        return 0;
    }
    (u64::from_le_bytes(bytes) % (most as u64 + 1)) as i64
}
/// Wie es am PC gerade aussieht
#[derive(Clone, Copy)]
struct Now {
    /// Sekunden, seit jemand etwas getan hat
    idle: i64,
    online: bool,
    battery: bool,
}
impl Now {
    fn look() -> Self {
        unsafe {
            let mut mode = [0; nt::window::MODE_WORDS];
            // Ohne Schreibtisch sitzt auch niemand davor.
            let touched = if NyuQueryMode(&mut mode) == nt::Status::SUCCESS { i64::from(mode[nt::window::MODE_TOUCHED]) } else { 0 };
            let mut net: nt::net::NetworkInfo = core::mem::zeroed();
            let online = NyuQueryNetwork(&mut net) == nt::Status::SUCCESS && net.card != 0 && net.line != 0 && (net.ip != 0 && net.gateway != 0 || net.gateway6 != [0; 16]);
            let mut power = [255; 12];
            Now { idle: (GetTickCount64() / 1000) as i64 - touched, online, battery: GetSystemPowerStatus(power.as_mut_ptr()) != 0 && power[0] == 0 }
        }
    }
    fn fits(self, task: &Task) -> bool {
        !(task.power && self.battery || task.network && !self.online || task.idle && self.idle < IDLE_AFTER)
    }
}
/// Ein laufendes Programm und ob es jemand beendet haben will
struct Run {
    id: u32,
    process: u64,
    stop: bool,
}
struct Plan {
    entries: Vec<Entry>,
    /// Ordner ohne den obersten
    folders: Vec<String>,
    runs: Vec<Run>,
    /// Wer angemeldet ist, soweit gemeldet
    here: Vec<u32>,
    numbers: u32,
}
static PLAN: Mutex<Plan> = Mutex::new(Plan { entries: Vec::new(), folders: Vec::new(), runs: Vec::new(), here: Vec::new(), numbers: 0 });
static TURN: AtomicU32 = AtomicU32::new(0);
/// Erst eine schreibt, dann die nächste. Sonst bliebe vielleicht die ältere Fassung liegen.
static WRITING: Mutex<()> = Mutex::new(());

impl Plan {
    fn number(&mut self) -> u32 {
        self.numbers = self.numbers.wrapping_add(1);
        self.numbers
    }
    fn find(&mut self, path: &str) -> Option<&mut Entry> {
        self.entries.iter_mut().find(|entry| same(&entry.path, path))
    }
    fn by_id(&mut self, id: u32) -> Option<&mut Entry> {
        self.entries.iter_mut().find(|entry| entry.id == id)
    }
    /// Ohne Administratorrechte bleibt immer Platz für andere übrig.
    fn has_room(&self, caller: Caller) -> bool {
        self.folders.len() < if caller.rank == 0 { MOST / 2 } else { MOST }
    }
    fn has_folder(&self, path: &str) -> bool {
        path.is_empty() || self.folders.iter().any(|folder| same(folder, path))
    }
}
fn same(one: &str, other: &str) -> bool {
    one.chars().flat_map(char::to_lowercase).eq(other.chars().flat_map(char::to_lowercase))
}
fn until_end(text: &[u16]) -> &[u16] {
    text.split(|&c| c == 0).next().unwrap_or(&[])
}
fn parent(path: &str) -> &str {
    path.rsplit_once('\\').map_or("", |(parent, _)| parent)
}
fn changed() {
    TURN.fetch_add(1, AcqRel);
    unsafe { RtlWakeAddressAll(TURN.as_ptr().cast()) };
}
/// Weltzeit in Sekunden und der Abstand der Zeit an der Wand dazu
fn now() -> (i64, i64) {
    const SINCE_1601: i64 = 11_644_473_600;
    let (mut time, mut local) = (0u64, 0u64);
    unsafe {
        GetSystemTimeAsFileTime(&mut time);
        FileTimeToLocalFileTime(&time, &mut local);
    }
    let [time, local] = [time, local].map(|time| (time / 10_000_000) as i64);
    (time - SINCE_1601, local - time)
}
fn windows(error: u32) -> u32 {
    if error == 0 { INVALID } else { 0x8007_0000 | error & 0xffff }
}
/// Vorne ein `\`, hinten keiner. Der oberste Ordner ist leer.
fn clean(path: &[u16]) -> Result<String, u32> {
    let path = String::from_utf16(path).map_err(|_| BAD_NAME)?;
    let path = path.trim_end_matches('\\');
    if path.is_empty() {
        return Ok(String::new());
    }
    let good = |name: &str| !name.is_empty() && !name.ends_with(['.', ' ']) && !name.contains(|c: char| c < ' ' || "<>:\"/|?*".contains(c));
    if path.encode_utf16().count() > 200 || !path.strip_prefix('\\').is_some_and(|path| path.split('\\').all(good)) {
        return Err(BAD_NAME);
    }
    Ok(path.into())
}

/// Nur das System und Administratoren kommen heran. In den Befehlszeilen kann Vertrauliches stehen.
fn guard() -> Option<u64> {
    static GUARD: Mutex<u64> = Mutex::new(0);
    let mut guard = GUARD.lock();
    if *guard == 0 {
        unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(wide("O:SYD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)").as_ptr(), 1, &mut *guard, core::ptr::null_mut()) };
    }
    Some(*guard).filter(|&guard| guard != 0)
}
fn make_folder(path: &str) -> Result<(), u32> {
    let security = [24, guard().ok_or(ACCESS_DENIED)?, 0];
    if unsafe { CreateDirectoryW(wide(path).as_ptr(), security.as_ptr()) } != 0 || last_error() == 183 { Ok(()) } else { Err(windows(last_error())) }
}
fn write_file(path: &str, fresh: &str, data: &[u8]) -> Result<(), u32> {
    const WRITE: u32 = 0x4000_0000;
    const ALWAYS: u32 = 2;
    const REPLACE_AND_WAIT: u32 = 1 | 8;
    let security = [24, guard().ok_or(ACCESS_DENIED)?, 0];
    let new = wide(fresh);
    unsafe {
        let file = CreateFileW(new.as_ptr(), WRITE, 0, security.as_ptr(), ALWAYS, 0, 0);
        if file == u64::MAX {
            return Err(windows(last_error()));
        }
        let mut count = 0;
        let good = WriteFile(file, data.as_ptr(), data.len() as u32, &mut count, 0) != 0 && count as usize == data.len();
        let error = last_error();
        CloseHandle(file);
        if !good {
            DeleteFileW(new.as_ptr());
            return Err(windows(error));
        }
        if MoveFileExW(new.as_ptr(), wide(path).as_ptr(), REPLACE_AND_WAIT) == 0 {
            let error = last_error();
            DeleteFileW(new.as_ptr());
            return Err(windows(error));
        }
    }
    Ok(())
}
fn read_file(path: &str) -> Option<Vec<u8>> {
    const READ: u32 = 0x8000_0000;
    const SHARE: u32 = 1;
    const EXISTING: u32 = 3;
    let file = unsafe { CreateFileW(wide(path).as_ptr(), READ, SHARE, null(), EXISTING, 0, 0) };
    if file == u64::MAX {
        return None;
    }
    let mut all = Vec::new();
    let good = loop {
        let (mut piece, mut count) = ([0; 4096], 0);
        if unsafe { ReadFile(file, piece.as_mut_ptr(), 4096, &mut count, 0) } == 0 || all.len() > 4 << 20 {
            break false;
        }
        if count == 0 {
            break true;
        }
        all.extend_from_slice(&piece[..count as usize]);
    };
    unsafe { CloseHandle(file) };
    good.then_some(all)
}
/// Namen in einem Ordner und ob es selbst Ordner sind
fn names(path: &str) -> Vec<(String, bool)> {
    let mut found = Found { attributes: 0, head: [0; 10], name: [0; 260], short: [0; 14] };
    let search = unsafe { FindFirstFileW(wide(&format!("{path}\\*")).as_ptr(), &mut found) };
    let mut all = Vec::new();
    if search != u64::MAX {
        loop {
            let name = String::from_utf16_lossy(until_end(&found.name));
            if name != "." && name != ".." {
                all.push((name, found.attributes & 0x10 != 0));
            }
            if unsafe { FindNextFileW(search, &mut found) } == 0 {
                break;
            }
        }
        unsafe { FindClose(search) };
    }
    all
}

/// Liest alles ein. Was kaputt ist, bleibt liegen und läuft nicht.
fn load() {
    let _ = make_folder(PLACE);
    let text = read_file(RUNS).and_then(|data| String::from_utf8(data).ok()).unwrap_or_default();
    let runs: Vec<(i64, i64, u32, &str)> = text.lines().filter_map(|line| {
        let mut parts = line.splitn(4, ' ');
        Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?, parts.next()?.parse().ok()?, parts.next()?))
    }).collect();
    let past: Vec<(i64, u32, &str)> = text.lines().filter_map(|line| {
        let mut parts = line.strip_prefix("+ ")?.splitn(3, ' ');
        Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?, parts.next()?))
    }).collect();
    let (time, here) = now();
    let mut open = vec![String::new()];
    while let Some(folder) = open.pop() {
        for (name, is_folder) in names(&format!("{PLACE}{folder}")) {
            let path = format!("{folder}\\{name}");
            if is_folder {
                PLAN.lock().folders.push(path.clone());
                open.push(path);
                continue;
            }
            let Some(text) = read_file(&format!("{PLACE}{path}")).and_then(|data| xml::decode(&data).ok().map(|text| text.into_owned())) else { continue };
            let Ok(task) = Task::read(&text) else { continue };
            // Angelegt wird immer mit Konto. Fehlt es, hat jemand die Datei verändert, und es soll nicht als System laufen.
            if task.user.is_none() && task.group.is_none() {
                continue;
            }
            let Ok(who) = Who::read(&task, Caller { rank: 2, account: 0 }) else { continue };
            let history: Vec<(i64, u32)> = past.iter().filter(|one| same(one.2, &path)).map(|one| (one.0, one.1)).collect();
            let (since, last, result) = runs.iter().find(|run| same(run.3, &path)).map_or((time, 0, NEVER_RAN), |run| (run.0, run.1, run.2));
            let mut plan = PLAN.lock();
            let id = plan.number();
            let mut entry = Entry { id, path, text, task, who, since, last, result, next: None, running: Vec::new(), queued: false, waiting: None, history };
            // Nachgeholt wird einmal, auch wenn mehrere Male ausfielen.
            entry.plan(if entry.task.catch_up { since.min(time) + here } else { time + here }, here);
            plan.entries.push(entry);
        }
    }
}
fn save_runs() {
    let _turn = WRITING.lock();
    let text = PLAN.lock().entries.iter().fold(String::new(), |all, entry| {
        let all = all + &format!("{} {} {} {}\n", entry.since, entry.last, entry.result, entry.path);
        entry.history.iter().fold(all, |all, (time, result)| all + &format!("+ {time} {result} {}\n", entry.path))
    });
    // Von einem schreibgeschützten Datenträger läuft alles, nur merken lässt sich nichts.
    let _ = write_file(RUNS, RUNS_NEW, text.as_bytes());
}

/// `fresh`: Der PC ist gerade angegangen. Nach einem Absturz startet nichts doppelt.
pub fn serve(fresh: bool) {
    load();
    if fresh {
        happen(|when| *when == When::Boot, None);
    }
    let mut before = 0;
    let mut was_idle = true;
    while !ENDING.load(Relaxed) {
        let turn = TURN.load(Acquire);
        let (time, here) = now();
        let local = time + here;
        let mut due = Vec::new();
        let mut wait = 3600;
        {
            let mut plan = PLAN.lock();
            for entry in &mut plan.entries {
                // Jemand hat die Uhr zurückgestellt, oder die Winterzeit beginnt.
                if local < before - 5 {
                    entry.plan(local, here);
                }
                if let Some(next) = entry.next.filter(|&next| next <= local) {
                    if entry.task.catch_up || local - next <= LATE {
                        due.push(entry.id);
                    }
                    entry.since = time;
                    entry.plan(local, here);
                }
                wait = entry.next.map_or(wait, |next| wait.min(next - local));
            }
        }
        before = local;
        for id in due {
            let _ = begin(id, None, false);
        }
        let state = Now::look();
        if !core::mem::replace(&mut was_idle, state.idle >= IDLE_AFTER) && was_idle {
            happen(|when| *when == When::Idle, None);
        }
        // Was auf bessere Bedingungen wartet
        let mut ready = Vec::new();
        for entry in &mut PLAN.lock().entries {
            if entry.waiting.is_some() && (!entry.task.enabled || entry.waiting.as_ref().is_some_and(|waiting| waiting.0 < time)) {
                entry.waiting = None;
            } else if entry.waiting.is_some() && state.fits(&entry.task) {
                ready.extend(entry.waiting.take().map(|waiting| (entry.id, waiting.1)));
            }
        }
        for (id, words) in ready {
            let _ = begin(id, words, false);
        }
        // Öfter nachsehen als nötig: Die Uhr kann jemand stellen, und davon erfährt hier niemand.
        let time = -10_000_000 * wait.clamp(1, 20);
        unsafe { RtlWaitOnAddress(TURN.as_ptr().cast(), (&raw const turn).cast(), 4, &time) };
    }
}
/// Etwas ist passiert, worauf Aufgaben warten: Einschalten, Anmelden, Anlegen
fn happen(fits: impl Fn(&When) -> bool, only: Option<u32>) {
    let (time, here) = now();
    let mut found = Vec::new();
    for entry in PLAN.lock().entries.iter().filter(|entry| entry.task.enabled && only.is_none_or(|only| only == entry.id)) {
        for trigger in entry.task.triggers.iter().filter(|trigger| trigger.enabled && fits(&trigger.when)) {
            let local = time + here;
            if trigger.start.is_none_or(|start| start.local(here) <= local) && trigger.end.is_none_or(|end| end.local(here) >= local) {
                found.push((entry.id, trigger.delay, trigger.repeat));
            }
        }
    }
    for (id, delay, repeat) in found {
        spawn(move || {
            let mut at = delay;
            let mut slept = 0;
            loop {
                while slept < at {
                    let step = (at - slept).min(3600);
                    unsafe { Sleep(step as u32 * 1000) };
                    slept += step;
                }
                if ENDING.load(Relaxed) || begin(id, None, false) == Err(FILE_NOT_FOUND) {
                    return;
                }
                let Some((interval, length)) = repeat else { return };
                at += interval;
                if length.is_some_and(|length| at >= delay + length) {
                    return;
                }
            }
        });
    }
}
/// Ein Benutzer ist da. Meldet es ein Programm mehrmals, zählt nur das erste Mal seit dem Einschalten.
fn arrive(account: u32) {
    {
        let mut plan = PLAN.lock();
        if plan.here.contains(&account) {
            return;
        }
        plan.here.push(account);
    }
    let sid = Who::User(account).sid();
    happen(|when| matches!(when, When::Logon(user) if user.is_none() || *user == sid), None);
}

/// Startet eine Aufgabe, wenn ihre Regeln es erlauben. `now`: auch wenn die Bedingungen gerade nicht passen
fn begin(id: u32, words: Option<String>, now: bool) -> Result<(), u32> {
    let state = Now::look();
    let mut plan = PLAN.lock();
    if plan.runs.len() >= MOST_RUNNING {
        return Err(windows(1450));
    }
    let run = plan.number();
    let entry = plan.by_id(id).ok_or(FILE_NOT_FOUND)?;
    if !entry.task.enabled {
        return Err(DISABLED);
    }
    if !now && !state.fits(&entry.task) {
        let time = self::now().0;
        // Auf Ruhe wartet sie so lange, wie in ihr steht. Auf Strom und Netz nur, wenn sie Verpasstes nachholt.
        let until = if (Now { idle: i64::MAX, ..state }).fits(&entry.task) { time + entry.task.patience } else if entry.task.catch_up { i64::MAX } else { return Err(NOT_NOW) };
        entry.waiting.get_or_insert((until, words));
        return Ok(());
    }
    entry.waiting = None;
    let mut stop = Vec::new();
    if !entry.running.is_empty() {
        match entry.task.several {
            Several::Parallel => {}
            Several::IgnoreNew => return Err(ALREADY_RUNNING),
            Several::Queue => {
                entry.queued = true;
                return Ok(());
            }
            Several::StopExisting => stop = entry.running.clone(),
        }
    }
    entry.running.push(run);
    let (task, who) = (entry.task.clone(), entry.who);
    plan.runs.push(Run { id: run, process: 0, stop: false });
    end(&mut plan, &stop);
    let users = if who == Who::Everyone { plan.here.clone() } else { Vec::new() };
    drop(plan);
    if !spawn(move || work(id, run, &task, who, &users, words.as_deref())) {
        finish(id, run, windows(8));
        return Err(windows(8));
    }
    Ok(())
}
/// Beendet Läufe. Das Handle gehört dem Lauf und bleibt gültig, solange er in der Liste steht.
fn end(plan: &mut Plan, runs: &[u32]) {
    for run in plan.runs.iter_mut().filter(|run| runs.contains(&run.id)) {
        run.stop = true;
        if run.process != 0 {
            unsafe { TerminateProcess(run.process, TERMINATED) };
        }
    }
}
fn finish(id: u32, run: u32, result: u32) {
    let again = {
        let mut plan = PLAN.lock();
        plan.runs.retain(|other| other.id != run);
        plan.by_id(id).is_some_and(|entry| {
            entry.running.retain(|&other| other != run);
            entry.last = now().0;
            entry.result = result;
            entry.history.push((entry.last, result));
            let more = entry.history.len().saturating_sub(MOST_HISTORY);
            entry.history.drain(..more);
            entry.running.is_empty() && core::mem::take(&mut entry.queued)
        })
    };
    save_runs();
    if again {
        let _ = begin(id, None, false);
    }
}
fn work(id: u32, run: u32, task: &Task, who: Who, users: &[u32], words: Option<&str>) {
    let elevated = if task.highest { nt::SERVICE_ELEVATED } else { 0 };
    let accounts: Vec<u64> = match who {
        Who::Service(kind) => vec![kind],
        Who::User(id) => vec![nt::SERVICE_FOR_USER | elevated | u64::from(id)],
        // Bei einer Gruppe bekommt niemand mehr Rechte, als er selbst hat.
        Who::Everyone => users.iter().map(|&id| nt::SERVICE_FOR_USER | u64::from(id)).collect(),
    };
    let limit = if task.limit == 0 { u64::MAX } else { unsafe { GetTickCount64() }.saturating_add(task.limit as u64 * 1000) };
    // Niemand ist da, für den sie laufen könnte.
    let mut result = windows(1317);
    'all: for account in accounts {
        for command in &task.commands {
            let fill = |text: &str| text.replace("$(Arg0)", words.unwrap_or(""));
            let start = || launch(&fill(&command.path), &fill(&command.arguments), &command.folder, account);
            let mut started = start();
            let (mut left, interval) = task.retry.unwrap_or((0, 0));
            while started.is_err() && left > 0 && pause(run, interval) {
                started = start();
                left -= 1;
            }
            match started {
                Ok(process) => {
                    let stopped = {
                        let mut plan = PLAN.lock();
                        let run = plan.runs.iter_mut().find(|other| other.id == run);
                        run.is_none_or(|run| {
                            run.process = process;
                            run.stop
                        })
                    };
                    if stopped {
                        unsafe { TerminateProcess(process, TERMINATED) };
                    }
                    result = wait(process, limit);
                    let stopped = {
                        let mut plan = PLAN.lock();
                        let run = plan.runs.iter_mut().find(|other| other.id == run);
                        run.is_none_or(|run| {
                            run.process = 0;
                            run.stop
                        })
                    };
                    unsafe { CloseHandle(process) };
                    if stopped {
                        result = TERMINATED;
                        break 'all;
                    }
                }
                Err(error) => result = windows(error),
            }
        }
    }
    finish(id, run, result);
}
/// Wartet bis zum nächsten Versuch. `false`: Jemand hat den Lauf beendet.
fn pause(run: u32, seconds: i64) -> bool {
    for _ in 0..seconds {
        unsafe { Sleep(1000) };
        if ENDING.load(Relaxed) || PLAN.lock().runs.iter().find(|other| other.id == run).is_none_or(|run| run.stop) {
            return false;
        }
    }
    true
}
fn wait(process: u64, limit: u64) -> u32 {
    let mut code = 0;
    unsafe {
        loop {
            let left = limit.saturating_sub(GetTickCount64()).min(3_600_000);
            if WaitForSingleObject(process, left as u32) == 0 {
                GetExitCodeProcess(process, &mut code);
                return code;
            }
            if left == 0 {
                TerminateProcess(process, TERMINATED);
                WaitForSingleObject(process, 5000);
                return TERMINATED;
            }
        }
    }
}
/// Der Kernel gibt dem Programm Rechte, Umgebung und Schreibtisch dieses Kontos, oder lehnt ab, wenn niemand angemeldet ist.
fn launch(path: &str, arguments: &str, folder: &str, account: u64) -> Result<u64, u32> {
    const EXTENDED: u32 = 0x8_0000;
    let path = path.trim_matches('"');
    if path.contains('"') || path.contains('\0') || arguments.contains('\0') {
        return Err(87);
    }
    let expand = |text: &str| {
        let mut out = vec![0u16; 32768];
        // `%USERPROFILE%` und Ähnliches wäre hier das des Systems, also bleibt es stehen.
        if ["%user", "%appdata", "%localappdata", "%temp", "%tmp", "%home"].iter().any(|name| text.to_lowercase().contains(name)) {
            return wide(text);
        }
        unsafe { ExpandEnvironmentStringsW(wide(text).as_ptr(), out.as_mut_ptr(), 32768) };
        until_end(&out).iter().copied().chain([0]).collect()
    };
    let mut line = expand(&if arguments.is_empty() { format!("\"{path}\"") } else { format!("\"{path}\" {arguments}") });
    let folder = expand(if folder.is_empty() { r"C:\Windows\System32" } else { folder.trim_matches('"') });
    let list = [1, 1, nt::PS_ATTRIBUTE_SERVICE, 8, account];
    let mut startup = (client::Startup::EMPTY, list.as_ptr());
    startup.0.size = size_of_val(&startup) as u32;
    let mut result = client::Started::default();
    unsafe {
        if CreateProcessW(null(), line.as_mut_ptr(), 0, 0, 0, EXTENDED, 0, folder.as_ptr(), (&raw const startup).cast(), &mut result) == 0 {
            return Err(last_error());
        }
        CloseHandle(client::sign(result.thread));
    }
    Ok(client::sign(result.process))
}

/// Aufträge, eigene Nummern neben denen der Dienste. Eine Antwort beginnt mit einem HRESULT.
pub const FIRST: u32 = 100;
/// Pfad: Namen der Ordner darin, dann Pfade der Aufgaben, auch versteckter, wenn die Zahl dahinter 1 ist
pub const LIST: u32 = 100;
/// Pfad: Pfad, Text, Zustand, letztes Ergebnis, dann je zwei Zahlen für das letzte und das nächste Mal (Sekunden seit 1970, Zeit an der Wand).
/// Danach, ob der Fragende sie ändern darf, und der Verlauf: Anzahl, dann je Lauf zwei Zahlen für die Zeit und das Ergebnis
pub const GET: u32 = 101;
/// Pfad, Text, Art (Bits wie bei `RegisterTask`)
pub const SET: u32 = 102;
pub const DELETE: u32 = 103;
pub const NEW_FOLDER: u32 = 104;
pub const DELETE_FOLDER: u32 = 105;
/// Pfad, Wörter, auf Wunsch eine 1: auch wenn die Bedingungen gerade nicht passen
pub const RUN: u32 = 106;
pub const STOP: u32 = 107;
/// Pfad, 0 oder 1
pub const ENABLE: u32 = 108;
/// Der Benutzer dieses Programms hat sich angemeldet.
pub const ARRIVED: u32 = 109;

/// Pfad, neuer Pfad
pub const RENAME: u32 = 110;

type Answer = Result<Writer, u32>;
/// `None`: Der Auftrag ist verstümmelt.
pub fn answer(kind: u32, from: &mut Reader, caller: Caller) -> Option<Answer> {
    if caller.rank == 0 && caller.account == 0 {
        return Some(Err(ACCESS_DENIED));
    }
    if kind == ARRIVED {
        if caller.account != 0 {
            arrive(caller.account);
        }
        return Some(Ok(Writer::new(0)));
    }
    let path = match clean(&from.text()?) {
        Ok(path) => path,
        Err(error) => return Some(Err(error)),
    };
    Some(match kind {
        LIST => {
            let hidden = from.number()? != 0;
            list(&path, hidden, caller)
        }
        GET => get(&path, caller),
        SET => {
            let text = from.text()?;
            set(&path, &text, from.number()?, caller)
        }
        DELETE => delete(&path, caller),
        NEW_FOLDER => new_folder(&path, caller),
        DELETE_FOLDER => delete_folder(&path, caller),
        RUN => {
            let words = from.text()?;
            let force = from.number() == Some(1);
            manage(&path, caller).and_then(|(id, on_demand)| {
                if !on_demand {
                    return Err(0x8004_1328); // SCHED_E_START_ON_DEMAND
                }
                begin(id, Some(String::from_utf16_lossy(&words)), force).map(|()| Writer::new(0))
            })
        }
        STOP => manage(&path, caller).and_then(|(id, _)| {
            let mut plan = PLAN.lock();
            let entry = plan.by_id(id).ok_or(FILE_NOT_FOUND)?;
            let waited = core::mem::take(&mut entry.queued) | entry.waiting.take().is_some();
            let runs = entry.running.clone();
            end(&mut plan, &runs);
            if runs.is_empty() && !waited { Err(NOT_RUNNING) } else { Ok(Writer::new(0)) }
        }),
        ENABLE => {
            let on = from.number()? != 0;
            enable(&path, on, caller)
        }
        RENAME => match clean(&from.text()?) {
            Ok(new) => rename(&path, &new, caller),
            Err(error) => Err(error),
        },
        _ => return None,
    })
}
fn manage(path: &str, caller: Caller) -> Result<(u32, bool), u32> {
    let mut plan = PLAN.lock();
    let entry = plan.find(path).ok_or(FILE_NOT_FOUND)?;
    if entry.is_managed_by(caller) { Ok((entry.id, entry.task.on_demand)) } else { Err(ACCESS_DENIED) }
}
fn list(path: &str, hidden: bool, caller: Caller) -> Answer {
    let plan = PLAN.lock();
    if !plan.has_folder(path) {
        return Err(FILE_NOT_FOUND);
    }
    let folders: Vec<Vec<u16>> = plan.folders.iter().filter(|folder| same(parent(folder), path)).map(|folder| folder.encode_utf16().collect()).collect();
    let tasks: Vec<Vec<u16>> = plan.entries.iter().filter(|entry| same(parent(&entry.path), path) && entry.is_seen_by(caller) && (hidden || !entry.task.hidden))
        .map(|entry| entry.path.encode_utf16().collect()).collect();
    Ok(Writer::new(0).texts(folders.iter().map(|text| &text[..])).texts(tasks.iter().map(|text| &text[..])))
}
fn get(path: &str, caller: Caller) -> Answer {
    let here = now().1;
    let mut plan = PLAN.lock();
    let entry = plan.find(path).ok_or(FILE_NOT_FOUND)?;
    if !entry.is_seen_by(caller) {
        return Err(ACCESS_DENIED);
    }
    let result = if entry.running.is_empty() { entry.result } else { RUNS_NOW };
    let last = if entry.last == 0 { 0 } else { entry.last + here };
    let times = [last, entry.next.unwrap_or(0)].map(|time| time as u64);
    let text: Vec<u16> = entry.text.encode_utf16().collect();
    let path: Vec<u16> = entry.path.encode_utf16().collect();
    let result = if entry.running.is_empty() && entry.waiting.is_some() { QUEUED } else { result };
    let (managed, history) = (entry.is_managed_by(caller), entry.history.clone());
    let to = times.iter().fold(Writer::new(0).text(&path).text(&text).number(entry.state()).number(result), |to, &time| to.number(time as u32).number((time >> 32) as u32));
    Ok(history.iter().fold(to.number(managed.into()).number(history.len() as u32), |to, &(time, result)| {
        let time = (time + here) as u64;
        to.number(time as u32).number((time >> 32) as u32).number(result)
    }))
}
fn store(path: &str, text: &str) -> Result<(), u32> {
    let data: Vec<u8> = [0xfeff].into_iter().chain(text.encode_utf16()).flat_map(u16::to_le_bytes).collect();
    write_file(&format!("{PLACE}{path}"), &format!("{RUNS_NEW}.xml"), &data)
}
fn set(path: &str, text: &[u16], how: u32, caller: Caller) -> Answer {
    const ONLY_CHECK: u32 = 1;
    const CREATE: u32 = 2;
    const UPDATE: u32 = 4;
    const DISABLE: u32 = 8;
    let text = String::from_utf16(text).map_err(|_| Problem::Malformed as u32)?;
    let mut tree = xml::parse(&text, false).map_err(|_| Problem::Malformed as u32)?;
    let mut task = Task::from_tree(&tree).map_err(|problem| problem as u32)?;
    let who = Who::read(&task, caller)?;
    if path.is_empty() {
        return Err(BAD_NAME);
    }
    // Ereignisse und Sitzungswechsel löst hier nichts aus. Angenommen und nie gestartet wäre schlimmer als abgelehnt.
    if task.triggers.iter().any(|trigger| trigger.when == When::Never) {
        return Err(NOT_SUPPORTED);
    }
    if caller.rank == 0 {
        let own = Who::User(caller.account);
        let sid = own.sid();
        let foreign = |when: &When| match when {
            When::Boot => true,
            When::Logon(user) => *user != sid,
            _ => false,
        };
        if who != own || task.highest || task.triggers.iter().any(|trigger| foreign(&trigger.when)) {
            return Err(ACCESS_DENIED);
        }
    }
    if how & ONLY_CHECK != 0 {
        return Ok(Writer::new(0));
    }
    if how & (CREATE | UPDATE) == 0 {
        return Err(INVALID);
    }
    let root = tree.root().ok_or(Problem::Malformed as u32)?;
    if how & DISABLE != 0 {
        let settings = put(&mut tree, root, "Settings", &PARTS);
        let enabled = put(&mut tree, settings, "Enabled", &[]);
        tree.set_text(enabled, "false");
        task.enabled = false;
    }
    // Von nun an steht fest, für wen sie läuft, egal wer sie später liest.
    if let Some(sid) = who.sid() {
        let principals = put(&mut tree, root, "Principals", &PARTS);
        let principal = put(&mut tree, principals, "Principal", &[]);
        let user = put(&mut tree, principal, "UserId", &["UserId", "LogonType", "GroupId", "DisplayName", "RunLevel"]);
        tree.set_text(user, &sid);
        task.user = Some(sid);
    }
    let info = put(&mut tree, root, "RegistrationInfo", &PARTS);
    let address = put(&mut tree, info, "URI", &INFO);
    tree.set_text(address, path);
    let text = write(&tree);
    // Nach dem nächsten Start zählt nur noch dieser Text. Er muss dasselbe bedeuten wie das, was eben geprüft wurde.
    let again = Task::read(&text).map_err(|problem| problem as u32)?;
    if Who::read(&again, Caller { rank: 2, account: 0 })? != who || again.highest != task.highest || again.user.is_none() && again.group.is_none() {
        return Err(Problem::Malformed as u32);
    }
    let id = {
        let _turn = WRITING.lock();
        let (time, here) = now();
        let mut plan = PLAN.lock();
        if plan.has_folder(path) {
            return Err(EXISTS);
        }
        let old = match plan.find(path) {
            Some(old) if !old.is_managed_by(caller) => return Err(ACCESS_DENIED),
            Some(_) if how & UPDATE == 0 => return Err(EXISTS),
            Some(old) => Some((old.path.clone(), old.last, old.result, core::mem::take(&mut old.history))),
            None if how & CREATE == 0 => return Err(FILE_NOT_FOUND),
            None => None,
        };
        if old.is_none() && (plan.entries.len() >= MOST || caller.rank == 0 && plan.entries.iter().filter(|entry| entry.who == who).count() >= MOST_OWN) {
            return Err(windows(1450));
        }
        // Fehlende Ordner entstehen wie bei Windows von selbst.
        let ends: Vec<usize> = path.match_indices('\\').skip(1).map(|(at, _)| at).collect();
        for end in ends {
            let folder = &path[..end];
            if plan.find(folder).is_some() {
                return Err(PATH_NOT_FOUND);
            }
            if !plan.has_folder(folder) {
                if !plan.has_room(caller) {
                    return Err(windows(1450));
                }
                make_folder(&format!("{PLACE}{folder}"))?;
                plan.folders.push(folder.into());
            }
        }
        let path = old.as_ref().map_or(path, |old| &old.0);
        if let Err(error) = store(path, &text) {
            if let (Some(entry), Some(old)) = (plan.find(path), &old) {
                entry.history = old.3.clone();
            }
            return Err(error);
        }
        let id = plan.number();
        let (last, result) = old.as_ref().map_or((0, NEVER_RAN), |old| (old.1, old.2));
        let history = old.as_ref().map(|old| old.3.clone()).unwrap_or_default();
        let mut entry = Entry { id, path: path.into(), text, task, who, since: time, last, result, next: None, running: Vec::new(), queued: false, waiting: None, history };
        entry.plan(time + here, here);
        // Was von der alten Fassung noch läuft, läuft zu Ende.
        plan.entries.retain(|entry| !same(&entry.path, path));
        plan.entries.push(entry);
        id
    };
    save_runs();
    changed();
    happen(|when| *when == When::Registration, Some(id));
    Ok(Writer::new(0))
}
fn enable(path: &str, on: bool, caller: Caller) -> Answer {
    manage(path, caller)?;
    {
        let _turn = WRITING.lock();
        let (time, here) = now();
        let mut plan = PLAN.lock();
        let entry = plan.find(path).filter(|entry| entry.is_managed_by(caller)).ok_or(FILE_NOT_FOUND)?;
        let mut tree = xml::parse(&entry.text, false).map_err(|_| Problem::Malformed as u32)?;
        let root = tree.root().ok_or(Problem::Malformed as u32)?;
        let settings = put(&mut tree, root, "Settings", &PARTS);
        let enabled = put(&mut tree, settings, "Enabled", &[]);
        tree.set_text(enabled, if on { "true" } else { "false" });
        let text = write(&tree);
        store(&entry.path, &text)?;
        (entry.text, entry.task.enabled) = (text, on);
        entry.plan(time + here, here);
    }
    changed();
    Ok(Writer::new(0))
}
/// Nur im selben Ordner. Was sie schon hinter sich hat, bleibt dabei.
fn rename(path: &str, new: &str, caller: Caller) -> Answer {
    manage(path, caller)?;
    if new.is_empty() || !same(parent(path), parent(new)) {
        return Err(BAD_NAME);
    }
    {
        let _turn = WRITING.lock();
        let mut plan = PLAN.lock();
        if !same(path, new) && (plan.has_folder(new) || plan.find(new).is_some()) {
            return Err(EXISTS);
        }
        let entry = plan.find(path).filter(|entry| entry.is_managed_by(caller)).ok_or(FILE_NOT_FOUND)?;
        let mut tree = xml::parse(&entry.text, false).map_err(|_| Problem::Malformed as u32)?;
        let root = tree.root().ok_or(Problem::Malformed as u32)?;
        let info = put(&mut tree, root, "RegistrationInfo", &PARTS);
        let address = put(&mut tree, info, "URI", &INFO);
        tree.set_text(address, new);
        let text = write(&tree);
        // Erst die Datei umbenennen: So gibt es sie nie doppelt, auch wenn dabei der Strom ausfällt.
        let [from, to] = [&entry.path[..], new].map(|path| wide(&format!("{PLACE}{path}")));
        if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 0) } == 0 {
            return Err(windows(last_error()));
        }
        entry.path = new.into();
        store(new, &text)?;
        entry.text = text;
    }
    save_runs();
    Ok(Writer::new(0))
}
fn delete(path: &str, caller: Caller) -> Answer {
    manage(path, caller)?;
    {
        let _turn = WRITING.lock();
        let mut plan = PLAN.lock();
        let entry = plan.find(path).filter(|entry| entry.is_managed_by(caller)).ok_or(FILE_NOT_FOUND)?;
        let (id, place) = (entry.id, wide(&format!("{PLACE}{}", entry.path)));
        if unsafe { DeleteFileW(place.as_ptr()) } == 0 && last_error() != 2 {
            return Err(windows(last_error()));
        }
        plan.entries.retain(|entry| entry.id != id);
    }
    save_runs();
    Ok(Writer::new(0))
}
fn new_folder(path: &str, caller: Caller) -> Answer {
    let mut plan = PLAN.lock();
    if plan.has_folder(path) || plan.find(path).is_some() {
        return Err(EXISTS);
    }
    // Was darüber fehlt, entsteht mit. Der Updater von Chrome verlässt sich darauf.
    let ends = path.char_indices().filter_map(|(at, c)| (c == '\\' && at > 0).then_some(at)).chain([path.len()]);
    let new: Vec<&str> = ends.map(|end| &path[..end]).filter(|part| !plan.has_folder(part)).collect();
    if new.iter().any(|part| plan.find(part).is_some()) {
        return Err(EXISTS);
    }
    for part in new {
        if !plan.has_room(caller) {
            return Err(windows(1450));
        }
        make_folder(&format!("{PLACE}{part}"))?;
        plan.folders.push(part.into());
    }
    Ok(Writer::new(0))
}
fn delete_folder(path: &str, caller: Caller) -> Answer {
    let mut plan = PLAN.lock();
    if path.is_empty() {
        return Err(ACCESS_DENIED);
    }
    if !plan.has_folder(path) {
        return Err(FILE_NOT_FOUND);
    }
    // Auch was der Aufrufer nicht sehen darf, hält den Ordner. Nur verrät ihm das keiner genauer.
    if plan.folders.iter().chain(plan.entries.iter().map(|entry| &entry.path)).any(|other| same(parent(other), path)) {
        return Err(if caller.rank == 0 && plan.entries.iter().any(|entry| same(parent(&entry.path), path) && !entry.is_seen_by(caller)) { ACCESS_DENIED } else { NOT_EMPTY });
    }
    if unsafe { RemoveDirectoryW(wide(&format!("{PLACE}{path}")).as_ptr()) } == 0 && last_error() != 2 {
        return Err(windows(last_error()));
    }
    plan.folders.retain(|folder| !same(folder, path));
    Ok(Writer::new(0))
}
