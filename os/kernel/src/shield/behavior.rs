// SPDX-License-Identifier: GPL-2.0-or-later
//! Verhalten: Programme, die auffallen, hält der Kernel an und fragt den Benutzer. Dafür braucht es keine Signatur.
//!
//! - Verschlüsseln: Viele fremde Dateien sehen danach wie Zufall aus, sind umbenannt oder durch so etwas ersetzt.
//! - Dauerlast: Ein unbekanntes Programm rechnet lange mit hoher Last und zeigt kein Fenster.
//! - Ausbreitung: Ein Programm spricht in kurzer Zeit sehr viele Geräte oder Ports an.
//!
//! Gezählt wird je Programm, egal in wie vielen Prozessen. Was zum System gehört, zählt nicht, außer jemand hat hineingegriffen.
use super::{file_name, record, shown_path, Find, SETTINGS};
use crate::{accounts, desktop::rights::{self as card, Card, Halted}, events, fat::{self, File}, firewall, inspect, process::{Process, Program}, rights, scheduler::{self, Event, Mutex, FOREVER, NORMAL},
    services, signature, time::{self, SystemTime, SECOND}};
use alloc::{collections::{BTreeMap, BTreeSet, VecDeque}, format, string::{String, ToString}, sync::Arc, vec, vec::Vec};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use nt::{shield::*, Status};

/// Alle Grenzwerte. In den Tests geht es schneller, die Zahlen bleiben gleich.
mod limits {
    use super::SECOND;
    /// Darüber vergeben Server die Ports von selbst, etwa bei FTP für jede Datei einen neuen.
    pub const FIXED_PORTS: u16 = 20_000;
    /// Mehr merkt sich der Kernel nicht. Tauschbörsen sprechen Tausende an.
    pub const REACHED: usize = 2048;
    const FAST: bool = cfg!(feature = "selftest");
    /// So viele fremde Dateien in dieser Zeit
    pub const FILES: usize = 20;
    pub const FILES_TIME: u64 = 30 * SECOND;
    /// Geräte im eigenen Netz, Ports an einem Gerät und Adressen im Internet mit demselben Port in dieser Zeit. Ein Browser mit vielen Tabs
    /// kommt auf ein paar Dutzend Adressen, aber nur an ein, zwei Ports.
    pub const NEAR: usize = 30;
    pub const PORTS: usize = 40;
    pub const FAR: usize = 400;
    pub const REACH_TIME: u64 = 60 * SECOND;
    /// So viele Hundertstel eines Kerns, so lange am Stück
    pub const LOAD: u64 = 60;
    pub const LOAD_TIME: u64 = if FAST { 3 * SECOND } else { 600 * SECOND };
    pub const LOOK: u64 = if FAST { SECOND / 2 } else { 10 * SECOND };
}
/// Davon hängt ab, ob ein Inhalt wie Zufall aussieht.
const SAMPLE: usize = 4096;
const LEAST: usize = 256;
const MOST_TRACKS: usize = 64;
const MOST_OWN: usize = 8192;

/// Ein Blick auf eine Stelle einer Datei
#[derive(Clone, Copy, PartialEq, Debug)]
enum Look {
    /// Zu kurz, um etwas zu sagen
    Short,
    /// Ein bekanntes Format, auch wenn der Rest gepackt ist
    Known,
    Plain,
    Random,
}
/// Was in einer Datei stand, bevor ein Programm sie änderte
#[derive(Clone, Copy)]
pub struct Before {
    size: u32,
    head: Look,
    middle: Look,
}
struct Hit {
    time: u64,
    process: u32,
    path: String,
}
#[derive(Clone, Copy, PartialEq)]
enum State {
    Free,
    /// Es steht, und der Benutzer wird gefragt.
    Halted,
    /// Er kennt es. Das gilt bis zum nächsten Hochfahren.
    Spared,
}
struct Track {
    program: Arc<Program>,
    state: State,
    used: u64,
    /// Unlesbar gemacht oder umbenannt, gelöschte Lesbare, neue Unlesbare
    ruined: VecDeque<Hit>,
    gone: VecDeque<Hit>,
    made: VecDeque<Hit>,
    /// Was es selbst angelegt hat, darf es auch ändern und löschen. Prüfsummen der Pfade
    own: BTreeSet<u64>,
    reached: VecDeque<(u64, u32, u128, u16)>,
}
static TRACKS: Mutex<Vec<Track>> = Mutex::new(Vec::new());
/// Prozesse, die stehen
static HALTED: Mutex<BTreeSet<u32>> = Mutex::new(BTreeSet::new());
static WATCHING: AtomicBool = AtomicBool::new(false);
/// Programme, nach denen gerade gefragt wird
static OPEN_CASES: AtomicU32 = AtomicU32::new(0);

/// Jemand ist aufgefallen.
struct Case {
    program: Arc<Program>,
    processes: Vec<u32>,
    origin: u32,
    text: String,
    rows: Vec<(&'static str, String)>,
    files: Vec<String>,
}
static CASES: Mutex<Vec<Case>> = Mutex::new(Vec::new());
static NEW: Event = Event::new(false);
static ASKS: Mutex<VecDeque<(Case, Vec<Arc<Process>>)>> = Mutex::new(VecDeque::new());
static ASK: Event = Event::new(false);

pub fn set(on: bool) {
    WATCHING.store(on, Relaxed);
    if !on {
        TRACKS.lock().retain(|track| track.state != State::Free);
    }
}
pub fn is_on() -> bool {
    WATCHING.load(Relaxed)
}
pub fn start() -> bool {
    scheduler::spawn("Verhalten", NORMAL, watch).is_some() && scheduler::spawn("Rückfrage", NORMAL, ask_all).is_some()
}
/// Steht dieser Prozess, weil der Benutzer gefragt wird? Dann lässt ihn kein anderer weiterlaufen.
pub fn is_halted(process: u32) -> bool {
    HALTED.lock().contains(&process)
}

/// Steht am Anfang von allem, was Dateien öffnet oder umbenennt: Wer aufgefallen ist, kommt nicht weiter, bis jemand geantwortet hat. Bis der
/// Kernel den Prozess angehalten hat, wären sonst noch viele Dateien weg.
pub fn hold() {
    while OPEN_CASES.load(Relaxed) != 0 && !scheduler::program_is_ending() {
        let Some(process) = scheduler::program().map(|thread| thread.process.clone()) else { return };
        if !TRACKS.lock().iter().any(|track| track.state == State::Halted && track.program.is_same_file(&process.program)) {
            return;
        }
        scheduler::sleep_until(time::now() + SECOND / 50);
    }
}
/// Kein Programm, das zu beobachten ist: der Kernel, ein Dienst oder etwas von NyuOS, in das niemand eingegriffen hat
fn suspect() -> Option<Arc<Process>> {
    if !WATCHING.load(Relaxed) {
        return None;
    }
    scheduler::program().map(|thread| thread.process.clone()).filter(|process| !is_trusted(process))
}
fn is_trusted(process: &Process) -> bool {
    let path = String::from_utf16_lossy(&process.program.path);
    (process.program.seat == services::SEAT || firewall::is_ours_on(&path)) && process.touched.lock().is_empty()
}
/// Ändert den Eintrag eines Programms, notfalls einen neuen.
fn with_track<T>(process: &Process, work: impl FnOnce(&mut Track) -> T) -> T {
    let mut tracks = TRACKS.lock();
    let now = time::now();
    let program = &process.program;
    let at = tracks.iter().position(|track| Arc::ptr_eq(&track.program, program) || track.program.is_same_file(program)).unwrap_or_else(|| {
        if tracks.len() >= MOST_TRACKS {
            let oldest = tracks.iter().enumerate().filter(|(_, track)| track.state == State::Free).min_by_key(|(_, track)| track.used).map(|(at, _)| at);
            if let Some(oldest) = oldest {
                tracks.swap_remove(oldest);
            }
        }
        tracks.push(Track { program: program.clone(), state: State::Free, used: now, ruined: VecDeque::new(), gone: VecDeque::new(), made: VecDeque::new(), own: BTreeSet::new(), reached: VecDeque::new() });
        tracks.len() - 1
    });
    tracks[at].used = now;
    work(&mut tracks[at])
}
/// Dort legen Programme ständig etwas ab, und niemand vermisst es.
fn is_busy_place(path: &str) -> bool {
    [r"c:\windows\", r"c:\programme\", r"c:\programdata\"].iter().any(|start| path.starts_with(start)) || path.contains(r"\appdata\") || path.contains(r"\registry\") || path.get(2..).is_some_and(|path| path.starts_with(r"\$"))
}
/// FNV-1a
fn short(path: &str) -> u64 {
    path.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3))
}

/// Beginnt es wie eine Datei, die jemand öffnen kann?
fn is_known(bytes: &[u8]) -> bool {
    const STARTS: [&[u8]; 26] = [b"PK\x03\x04", b"%PDF", b"\x89PNG", b"\xff\xd8\xff", b"GIF8", b"RIFF", b"\x1f\x8b", b"7z\xbc\xaf", b"Rar!", b"\xd0\xcf\x11\xe0", b"ID3", b"OggS", b"fLaC", b"BZh", b"\xfd7zXZ",
        b"\x28\xb5\x2f\xfd", b"MSCF", b"SQLite format 3", b"\x78\x01", b"\x78\x9c", b"\x78\xda", b"\x1a\x45\xdf\xa3", b"wOF2", b"\xff\xfb", b"MZ", b"BM"];
    STARTS.iter().any(|start| bytes.starts_with(start)) || bytes.get(4..8) == Some(b"ftyp")
}
/// Zählt, wie oft jedes Byte vorkommt. Bei Zufall und Verschlüsseltem kommen alle fast gleich oft vor, dann ist die Summe der Quadrate am kleinsten.
fn is_random(bytes: &[u8]) -> bool {
    let mut counts = [0u32; 256];
    bytes.iter().for_each(|&byte| counts[usize::from(byte)] += 1);
    let (length, sum) = (bytes.len() as u64, counts.iter().map(|&count| u64::from(count) * u64::from(count)).sum::<u64>());
    // Erwartet: n + n² / 256. Ein Achtel mehr lässt etwa Gepacktes schon nicht mehr sicher durch, Text liegt weit darüber.
    sum * 256 * 8 < (length * 256 + length * length) * 9
}
fn look(file: &File, at: u32) -> Look {
    let mut bytes = Vec::with_capacity(SAMPLE);
    let _ = file.read(at.into(), SAMPLE as u64, |piece| {
        bytes.extend_from_slice(piece);
        Ok(())
    });
    match () {
        _ if at == 0 && is_known(&bytes) => Look::Known,
        _ if bytes.len() < LEAST => Look::Short,
        _ if is_random(&bytes) => Look::Random,
        _ => Look::Plain,
    }
}
/// Die Mitte, wenn sie nicht schon zum Anfang gehört
fn middle(file: &File, size: u32) -> Look {
    if size as usize >= 3 * SAMPLE { look(file, size / 2 & !(SAMPLE as u32 - 1)) } else { Look::Short }
}
/// Gleich ändert ein Programm zum ersten Mal den Inhalt.
pub fn before(file: &File) -> Option<Before> {
    suspect()?;
    let size = file.size();
    if size == 0 {
        return Some(Before { size, head: Look::Short, middle: Look::Short });
    }
    if is_busy_place(&shown_path(file).to_lowercase()) {
        return None;
    }
    Some(Before { size, head: look(file, 0), middle: middle(file, size) })
}
/// Es hat sie zugemacht.
pub fn after(file: &File, before: Before) {
    let Some(process) = suspect() else { return };
    let path = shown_path(file);
    let small = path.to_lowercase();
    if is_busy_place(&small) {
        return;
    }
    let head = look(file, 0);
    if before.size == 0 {
        return add(&process, path, |track, hit| {
            keep_own(track, &small);
            if head == Look::Random {
                track.made.push_back(hit);
            }
        });
    }
    let ruined = head == Look::Random && matches!(before.head, Look::Known | Look::Plain)
        // Vorn blieb es, wie es war, und dahinter ist nichts mehr zu lesen.
        || head == before.head && before.middle == Look::Plain && look(file, before.size / 2 & !(SAMPLE as u32 - 1)) == Look::Random;
    if ruined {
        add(&process, path, |track, hit| if !track.own.contains(&short(&small)) {
            track.ruined.push_back(hit);
        });
    }
}
/// Ein Programm löscht eine Datei.
pub fn deleting(file: &File) {
    let Some(process) = suspect().filter(|_| !file.is_directory()) else { return };
    let path = shown_path(file);
    let small = path.to_lowercase();
    if !is_busy_place(&small) && matches!(look(file, 0), Look::Known | Look::Plain) {
        add(&process, path, |track, hit| if !track.own.contains(&short(&small)) {
            track.gone.push_back(hit);
        });
    }
}
/// Ein Programm benennt eine Datei um. `target`: was dort lag und ersetzt wird
pub fn renaming(file: &File, new: &str, target: Option<&File>) {
    let Some(process) = suspect().filter(|_| !file.is_directory()) else { return };
    let old = shown_path(file);
    let [small, new_small] = [&old[..], new].map(str::to_lowercase);
    if is_busy_place(&new_small) {
        return;
    }
    let replaced = target.is_some_and(|target| matches!(look(target, 0), Look::Known | Look::Plain)) && look(file, 0) == Look::Random;
    let sealed = !is_busy_place(&small) && gets_strange(file_name(&small), file_name(&new_small));
    let path = if replaced { new.into() } else { old };
    add(&process, path, |track, hit| {
        let own = track.own.contains(&short(&small));
        if own {
            keep_own(track, &new_small);
        }
        if replaced && !track.own.contains(&short(&hit.path.to_lowercase())) || sealed && !own {
            track.ruined.push_back(hit);
        }
    });
}
/// Bekommt sie eine Endung dazu oder eine andere, die niemand kennt? Beides klein geschrieben
fn gets_strange(old: &str, new: &str) -> bool {
    const USUAL: [&str; 38] = ["txt", "md", "log", "csv", "json", "xml", "htm", "html", "jpg", "jpeg", "png", "gif", "bmp", "webp", "tif", "tiff", "heic", "mp3", "wav", "flac", "ogg", "m4a", "mp4", "mkv", "avi", "mov",
        "pdf", "doc", "docx", "xls", "xlsx", "zip", "bak", "old", "orig", "tmp", "part", "disabled"];
    match new.rsplit_once('.') {
        Some((_, ending)) => old.rsplit_once('.').is_none_or(|parts| parts.1 != ending) && !USUAL.contains(&ending),
        None => false,
    }
}
fn keep_own(track: &mut Track, path: &str) {
    if track.own.len() >= MOST_OWN {
        track.own.clear();
    }
    track.own.insert(short(path));
}
/// Trägt etwas ein und sieht nach, ob es jetzt zu viel ist. Jede Datei zählt nur einmal.
fn add(process: &Arc<Process>, path: String, work: impl FnOnce(&mut Track, Hit)) {
    let now = time::now();
    let case = with_track(process, |track| {
        if track.state != State::Free {
            return None;
        }
        let known = track.ruined.iter().chain(&track.gone).chain(&track.made).any(|hit| hit.path == path);
        if !known {
            work(track, Hit { time: now, process: process.id, path });
        }
        for list in [&mut track.ruined, &mut track.gone, &mut track.made] {
            while list.front().is_some_and(|hit| hit.time + limits::FILES_TIME < now) {
                list.pop_front();
            }
        }
        // Gelöscht und dafür Unlesbares angelegt ist dasselbe. Wer packt, legt nur eines an.
        let pairs = track.gone.len().min(track.made.len());
        let count = track.ruined.len() + pairs;
        if count < limits::FILES {
            return None;
        }
        let hits: Vec<&Hit> = track.ruined.iter().chain(track.gone.iter().rev().take(pairs)).collect();
        let first = hits.iter().map(|hit| hit.time).min().unwrap_or(now);
        let mut processes: Vec<u32> = hits.iter().map(|hit| hit.process).chain([process.id]).collect();
        processes.sort_unstable();
        processes.dedup();
        let files: Vec<String> = hits.iter().map(|hit| hit.path.clone()).collect();
        let seconds = ((now - first) / SECOND).max(1);
        track.state = State::Halted;
        let text = format!("Es hat in {seconds} {} {count} Dateien verschlüsselt oder unlesbar gemacht. Kennst du das Programm?", if seconds == 1 { "Sekunde" } else { "Sekunden" });
        let mut folders: Vec<&str> = files.iter().filter_map(|path| path.rsplit_once('\\')).map(|(folder, _)| file_name(folder)).collect();
        folders.sort_unstable();
        folders.dedup();
        let more = folders.len().saturating_sub(3);
        let folders = folders[..folders.len().min(3)].join(", ") + &if more > 0 { format!(" und {more} weitere") } else { String::new() };
        Some(Case { program: track.program.clone(), processes, origin: FOUND_CRYPT, text, rows: vec![("Ordner", folders)], files })
    });
    raise(case);
}
fn raise(case: Option<Case>) {
    if let Some(case) = case {
        OPEN_CASES.fetch_add(1, Relaxed);
        CASES.lock().push(case);
        NEW.signal();
    }
}

/// Ein Programm will diese Adresse erreichen. Fällt es damit auf, geht nichts mehr hinaus.
pub fn reaching(process: &Arc<Process>, ip: u128, port: u16, near: bool) -> Result<(), Status> {
    if !WATCHING.load(Relaxed) || is_trusted(process) {
        return Ok(());
    }
    let now = time::now();
    let (case, result) = with_track(process, |track| {
        match track.state {
            State::Spared => return (None, Ok(())),
            State::Halted => return (None, Err(Status::ACCESS_DENIED)),
            State::Free => {}
        }
        while track.reached.len() >= limits::REACHED || track.reached.front().is_some_and(|one| one.0 + limits::REACH_TIME < now) {
            track.reached.pop_front();
        }
        if track.reached.iter().any(|one| (one.2, one.3) == (ip, port)) {
            return (None, Ok(()));
        }
        track.reached.push_back((now, process.id, ip, port));
        let mut devices: BTreeMap<u128, usize> = BTreeMap::new();
        track.reached.iter().filter(|one| one.3 < limits::FIXED_PORTS).for_each(|one| *devices.entry(one.2).or_default() += 1);
        let most = devices.values().copied().max().unwrap_or(0);
        // Nahe zählt nur gegen Nahes. Im Internet sind viele Adressen normal.
        let count = track.reached.iter().filter(|one| netz::wire::is_private(one.2) == near && (near || one.3 == port)).map(|one| one.2).collect::<BTreeSet<_>>().len();
        if most < limits::PORTS && count < if near { limits::NEAR } else { limits::FAR } {
            return (None, Ok(()));
        }
        let seconds = ((now - track.reached.front().map_or(now, |one| one.0)) / SECOND).max(1);
        let mut processes: Vec<u32> = track.reached.iter().map(|one| one.1).collect();
        processes.sort_unstable();
        processes.dedup();
        track.state = State::Halted;
        let what = match () {
            _ if most >= limits::PORTS => format!("{most} Ports an einem Gerät"),
            _ if near => format!("{count} Geräte in deinem Netzwerk"),
            _ => format!("{count} Adressen im Internet"),
        };
        let text = format!("Es wollte in {seconds} {} {what} erreichen. So suchen Schädlinge nach dem nächsten Rechner. Kennst du das Programm?", if seconds == 1 { "Sekunde" } else { "Sekunden" });
        (Some(Case { program: track.program.clone(), processes, origin: FOUND_SPREAD, text, rows: vec![("Angesprochen", what)], files: Vec::new() }), Err(Status::ACCESS_DENIED))
    });
    raise(case);
    result
}

/// Wie viel ein Prozess bis zum letzten Blick gerechnet hat, und seit wann er so viel rechnet
struct Load {
    runtime: u64,
    since: u64,
}
/// Hält an, wer aufgefallen ist, und sieht ab und zu nach, wer viel rechnet.
fn watch() {
    let (mut loads, mut last) = (BTreeMap::new(), time::now());
    loop {
        NEW.wait(last + limits::LOOK);
        while let Some(case) = { let case = CASES.lock().pop(); case } {
            halt(case);
        }
        let now = time::now();
        if now >= last + limits::LOOK {
            if WATCHING.load(Relaxed) {
                weigh(&mut loads, now, now - last);
            } else {
                loads.clear();
            }
            last = now;
        }
    }
}
fn weigh(loads: &mut BTreeMap<u32, Load>, now: u64, passed: u64) {
    let mut found: BTreeMap<u32, (Arc<Process>, u64)> = BTreeMap::new();
    for (thread, seen) in scheduler::seen() {
        let process = &thread.process;
        found.entry(process.id).or_insert_with(|| (process.clone(), process.runtime.load(Relaxed))).1 += seen.runtime;
    }
    loads.retain(|id, _| found.contains_key(id));
    let mut busy = Vec::new();
    for (&id, (process, runtime)) in &found {
        let load = loads.entry(id).or_insert(Load { runtime: *runtime, since: now });
        let part = runtime.saturating_sub(load.runtime) * 100 / passed.max(1);
        load.runtime = *runtime;
        if part < limits::LOAD {
            load.since = now;
        } else if now - load.since >= limits::LOAD_TIME {
            load.since = now;
            busy.push((process, part));
        }
    }
    for (process, part) in busy {
        // Wer etwas zeigt oder aus einer Konsole kommt, den sieht der Benutzer. Ebenso, was so ein Programm für sich rechnen lässt.
        let mut above = Some(process.clone());
        let mut seen = false;
        for _ in 0..16 {
            let Some(one) = above.take().filter(|one| one.id == process.id || !is_trusted(one)) else { break };
            if one.tab.is_some() || crate::desktop::shows(one.id) {
                seen = true;
                break;
            }
            above = found.get(&one.parent).filter(|parent| parent.0.started.0 <= one.started.0).map(|parent| parent.0.clone());
        }
        if seen || is_trusted(process) || maker(&process.program).is_ok() {
            continue;
        }
        let case = with_track(process, |track| (track.state == State::Free).then(|| {
            track.state = State::Halted;
            let minutes = limits::LOAD_TIME / SECOND / 60;
            Case { program: track.program.clone(), processes: vec![process.id], origin: FOUND_BUSY, files: Vec::new(),
                text: format!("Es rechnet seit {minutes} Minuten mit hoher Last, ohne ein Fenster zu zeigen. Schädlinge nutzen so fremde Rechner aus. Kennst du das Programm?"),
                rows: vec![("Last", if part < 100 { format!("{part} % eines Kerns") } else { format!("{},{} Kerne", part / 100, part / 10 % 10) })] }
        }));
        raise(case);
    }
}
/// Der bestätigte Hersteller, wenn die Datei noch dieselbe ist
fn maker(program: &Program) -> Result<String, ()> {
    let file = fat::open(&program.path).map_err(drop)?;
    if program.is_from(&file) { signature::signer(&file).map_err(drop) } else { Err(()) }
}

/// Ruft `work` für jeden Prozess, um den es geht. Bei Dauerlast nur den einen, sonst alles, was aus dieser Datei läuft. Einer allein machte sonst weiter.
fn each_of(case: &Case, mut work: impl FnMut(Arc<Process>)) {
    let whole = case.origin != FOUND_BUSY;
    let mut known = BTreeSet::new();
    loop {
        // Beim Durchgehen gibt es keinen neuen Speicher, deshalb in Stücken und so lange, bis niemand mehr dazukommt.
        let mut found: Vec<Arc<Process>> = Vec::with_capacity(64);
        scheduler::visit_programs(|thread| if found.len() < 64 && (case.processes.contains(&thread.process.id) || whole && thread.process.program.is_same_file(&case.program))
            && !known.contains(&thread.process.id) && !found.iter().any(|one| one.id == thread.process.id) {
            found.push(thread.process.clone());
        });
        if found.is_empty() {
            return;
        }
        known.extend(found.iter().map(|process| process.id));
        found.into_iter().for_each(&mut work);
    }
}
fn halt(mut case: Case) {
    let mut found = Vec::new();
    each_of(&case, |process| {
        HALTED.lock().insert(process.id);
        if inspect::suspend(&process).is_ok() {
            found.push(process);
        } else {
            HALTED.lock().remove(&process.id);
        }
    });
    case.rows.push(("Hersteller", maker(&case.program).unwrap_or_else(|()| "Unbekannt".into())));
    #[cfg(feature = "selftest")]
    crate::println!("Angehalten: {}, Anlass {}", String::from_utf16_lossy(&case.program.path), case.origin);
    ASKS.lock().push_back((case, found));
    ASK.signal();
}
fn ask_all() {
    loop {
        ASK.wait(FOREVER);
        while let Some((case, processes)) = { let next = ASKS.lock().pop_front(); next } {
            let path = String::from_utf16_lossy(&case.program.path);
            let go_on = ask(&case, file_name(&path));
            if go_on {
                processes.iter().for_each(inspect::resume);
            } else {
                processes.iter().for_each(|process| process.terminate(Status::VIRUS_INFECTED));
                // Auch, was erst während der Frage dazukam.
                each_of(&case, |process| process.terminate(Status::VIRUS_INFECTED));
            }
            {
                let mut halted = HALTED.lock();
                processes.iter().for_each(|process| { halted.remove(&process.id); });
            }
            let mut tracks = TRACKS.lock();
            if let Some(at) = tracks.iter().position(|track| track.program.is_same_file(&case.program) || Arc::ptr_eq(&track.program, &case.program)) {
                if go_on { tracks[at].state = State::Spared } else { drop(tracks.swap_remove(at)) }
            }
            drop(tracks);
            OPEN_CASES.fetch_sub(1, Relaxed);
            let name = match case.origin { FOUND_CRYPT => "Massenhaftes Verschlüsseln", FOUND_BUSY => "Dauerlast ohne Fenster", _ => "Ausbreitung im Netzwerk" };
            let done = if go_on { DONE_LET } else { DONE_ENDED };
            events::add(events::SECURITY, events::WARNING, events::kind::THREAT, None, vec![name.into(), path.clone(), case.origin.to_string(), done.to_string()]);
            record(Find { time: SystemTime::now().0, user: accounts::current().id, origin: case.origin, done, name: name.into(), path });
        }
    }
}
/// Fragt so lange, bis jemand antwortet. Wer den PC sperrt, bekommt die Frage danach noch einmal. Soll es weiterlaufen?
fn ask(case: &Case, name: &str) -> bool {
    #[cfg(feature = "selftest")]
    if let Some(answer) = super::test::asked(case.origin, &case.text, &case.files) {
        return answer;
    }
    loop {
        let card = Card { rows: case.rows.clone(),
            halted: Some(Halted { title: format!("{name} wurde angehalten"), text: case.text.clone(), files: case.files.clone(), open: false }), ..Card::default() };
        match rights::ask_halted(card) {
            Some(card::Answer::Yes(_)) => return true,
            Some(card::Answer::No) => return false,
            _ => scheduler::sleep_until(time::now() + SECOND),
        }
        // Abgeschaltet: Dann fragt niemand mehr, und es läuft weiter.
        if !SETTINGS.lock().on {
            return true;
        }
    }
}

#[cfg(feature = "selftest")]
pub fn test() {
    // Text, Quelltext, Gepacktes mit und ohne Kennung, Zufall
    let mut state = 1u32;
    let mut noise = |count: usize| -> Vec<u8> { (0..count).map(|_| { state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223); (state >> 24) as u8 }).collect() };
    for length in [LEAST, 1024, SAMPLE] {
        for _ in 0..64 {
            assert!(is_random(&noise(length)), "Zufall mit {length} Bytes");
        }
    }
    let text = include_bytes!("behavior.rs");
    assert!(text.chunks_exact(LEAST).all(|part| !is_random(part)));
    let hex: Vec<u8> = noise(SAMPLE).iter().map(|byte| b"0123456789abcdef"[usize::from(byte & 15)]).collect();
    assert!(!is_random(&hex) && is_known(b"PK\x03\x04") && is_known(b"\0\0\0\x20ftypmp42") && !is_known(b"Hallo"));
    for (old, new, strange) in [("brief.docx", "brief.docx.gesperrt", true), ("brief.docx", "brief.xyz", true), ("brief.docx", "antwort.docx", false), ("bild.jpeg", "bild.jpg", false),
        ("brief.docx", "brief.docx.bak", false), ("brief", "brief.x1", true), ("a.b", "a", false)] {
        assert!(gets_strange(old, new) == strange, "{old} {new}");
    }
}
