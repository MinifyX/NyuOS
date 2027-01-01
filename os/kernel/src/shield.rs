// SPDX-License-Identifier: GPL-2.0-or-later
//! Der Virenschutz: Vor dem Starten und nach dem Schreiben fragt der Kernel ein eigenes Programm (`virenschutz.exe`), ob eine Datei sauber ist.
//!
//! Dieses Programm liest Fremdes, das kaputt oder bösartig sein kann, deshalb läuft es eingesperrt: Es bekommt nur Nummern, liest darüber
//! den Inhalt und nennt ein Ergebnis. Namen von Dateien erfährt es nie. Antworten nimmt der Kernel nur von genau dem Prozess an, den er selbst
//! gestartet hat, und beenden kann den kein anderer.
//!
//! Das Ergebnis steht bei der Datei (`fat::File::mark`) und gilt, bis sich ihr Inhalt ändert oder der Dienst neu startet. Gewartet wird nie
//! mit einer Sperre in der Hand.
mod behavior;
mod guard;
mod scan;
mod vault;
pub use behavior::{after, before, deleting, is_halted, reaching, renaming, Before};
#[cfg(feature = "selftest")]
pub use guard::chooses;
pub use guard::{holds_choice, prepare, refused, withheld, withheld_choice, CHOICES_NAMES};

use crate::{accounts, desktop::notice, events, fat::{self, File, Version}, firewall, inspect, pe, println, process::{self, Launch, Process, Thread}, rights, scheduler::{self, Event, Mutex, FOREVER, NORMAL},
    security::Token, time::{self, SystemTime, MILLISECOND, SECOND}};
use alloc::{collections::{BTreeSet, VecDeque}, format, string::{String, ToString}, sync::Arc, vec, vec::Vec};
use core::{fmt::Write, sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed}};
use krypto::hash::Sha256;
use nt::{shield::*, Status};

const PATH: &str = r"C:\Windows\System32\virenschutz.exe";
/// Gehört allein dem Kernel, siehe `fat::tree`.
const PLACE: &str = r"C:\Windows\Virenschutz.txt";
const PLACE_NEW: &str = r"C:\Windows\Virenschutz.neu";
/// So lange wartet auf die Prüfung, was zu NyuOS selbst gehört. Danach startet es trotzdem, sonst ließe sich bei einem kaputten Dienst nicht
/// einmal der Schutz abschalten. Ein späterer Fund wird gemeldet.
const PATIENCE: u64 = 3 * SECOND;
/// Rührt sich der Dienst bei einer Datei so lange nicht, startet er neu.
const STALL: u64 = if cfg!(feature = "selftest") { 2 * SECOND } else { 30 * SECOND };
/// Alles andere wartet, solange der Dienst vorankommt, auch über seinen Neustart hinweg. Tut sich so lange gar nichts, startet es nicht.
const SILENCE: u64 = 4 * STALL;
/// Schreibt jemand dauernd in die Datei, wird die Prüfung nie fertig. So oft fängt sie höchstens neu an.
const MOST_TRIES: usize = 8;
/// So lange nach dem Schließen geht es los, dann ist ein Programm, das viel schreibt, oft schon fertig damit.
const SETTLE: u64 = 300 * MILLISECOND;
/// Mehr geschriebene Dateien warten nicht gleichzeitig. Was herausfällt, kommt beim Starten dran.
const MOST_JOBS: usize = 4096;
/// Stürzt der Dienst an derselben Datei so oft ab, prüft er sie nicht mehr, und sie startet nicht. Beim zweiten Mal hat er nur sie in Arbeit,
/// siehe `wait`, es trifft also keine andere.
const MOST_CRASHES: u8 = 2;
/// So viele davon merkt er sich, mit genau dem Inhalt, den sie hatten.
const MOST_HOPELESS: usize = 64;
/// Steht nur im `Ticket`: Es prüft gerade niemand, wer wartet, sieht noch einmal von vorn nach.
const AGAIN: u64 = u32::MAX as u64;
const MOST_LIST: usize = 256;
const MOST_FINDS: usize = 100;

/// Was in `Virenschutz.txt` steht
#[derive(Clone)]
struct Settings {
    on: bool,
    /// Damit ist die Quarantäne verschlüsselt.
    key: [u8; 32],
    /// Mit Laufwerk, so geschrieben, wie es auf dem Datenträger heißt
    exceptions: Vec<String>,
    folders: Vec<String>,
    /// Programme, die in geschützten Ordnern etwas ändern dürfen, solange sie genau diese Prüfsumme haben
    programs: Vec<(String, [u8; 32])>,
    guards: bool,
    /// Prüfsummen (SHA-256) von Dateien, die jemand aus der Quarantäne zurückgeholt hat
    allowed: BTreeSet<[u8; 32]>,
    finds: Vec<Find>,
    scanned: u64,
}
/// Ein Eintrag im Verlauf
#[derive(Clone)]
struct Find {
    time: u64,
    /// Konto, an dessen Schreibtisch es geschah
    user: u32,
    origin: u32,
    done: u32,
    name: String,
    path: String,
}
static SETTINGS: Mutex<Settings> = Mutex::new(Settings { on: false, key: [0; 32], exceptions: Vec::new(), folders: Vec::new(), programs: Vec::new(), guards: false,
    allowed: BTreeSet::new(), finds: Vec::new(), scanned: 0 });
/// Immer nur einer speichert.
static SAVING: Mutex<()> = Mutex::new(());

/// Wird gerade geprüft?
static ON: AtomicBool = AtomicBool::new(false);
/// Der Dienst ließ sich zuletzt gar nicht erst starten. Dann lohnt langes Warten nicht, aber ungeprüft startet deshalb trotzdem nichts Fremdes.
static BROKEN: AtomicBool = AtomicBool::new(false);
/// Ergebnisse aus einer früheren Runde gelten nicht mehr. Eine neue beginnt mit jedem Start des Dienstes.
static ROUND: AtomicU32 = AtomicU32::new(1);
/// Wann der Dienst zuletzt aus einer Datei las oder mit einer fertig wurde. Dass er startet oder wartet, zählt nicht: Sonst hielte einer, der
/// immer wieder abstürzt, alle für immer hin.
static PROGRESS: AtomicU64 = AtomicU64::new(0);
/// `PROGRESS`, als zuletzt etwas von NyuOS vergeblich wartete. Tat sich seitdem nichts, wartet die nächste Bibliothek nicht auch noch.
static IN_VAIN: AtomicU64 = AtomicU64::new(FOREVER);
/// Daran ist der Dienst zu oft gescheitert.
static HOPELESS: Mutex<VecDeque<Version>> = Mutex::new(VecDeque::new());
/// Was ohne Ergebnis nicht startete und noch zu melden ist: Pfad, Konto, und ob es ein Programm war
static UNCHECKED: Mutex<Vec<(String, u32, bool)>> = Mutex::new(Vec::new());
/// Signaturen, übersprungene, Bytes im Speicher. `None`, solange er nicht bereit ist
static READY: Mutex<Option<[u64; 3]>> = Mutex::new(None);
static GUARD: Mutex<Option<Arc<Process>>> = Mutex::new(None);
/// Mit genau diesem Token startet ihn der Kernel gerade. Sich selbst kann er schlecht prüfen.
static OWN: Mutex<Option<Arc<Token>>> = Mutex::new(None);
static JOBS: Mutex<VecDeque<Job>> = Mutex::new(VecDeque::new());
static NEW: Event = Event::new(true);
/// An oder aus wurde umgestellt.
static WAKE: Event = Event::new(false);
static FINDINGS: Mutex<Vec<Finding>> = Mutex::new(Vec::new());
static FOUND: Event = Event::new(false);

/// Hier wartet, wer das Ergebnis braucht.
struct Ticket {
    done: Event,
    state: AtomicU32,
}
struct Job {
    number: u64,
    file: Arc<File>,
    /// Jemand wartet darauf, dass ein Programm startet.
    urgent: bool,
    /// Seit wann sie ansteht
    since: u64,
    due: u64,
    /// Ab der Abholung: welcher Stand geprüft wird, in welcher Runde, und wann der Dienst zuletzt daran las
    taken: Option<(Version, u32, u64)>,
    crashes: u8,
    ticket: Arc<Ticket>,
    origin: u32,
    user: u32,
}
struct Finding {
    file: Arc<File>,
    version: Version,
    name: String,
    origin: u32,
    user: u32,
}

/// Beweis, dass eine Datei geprüft ist. Nach dem Laden sieht `holds` nach, ob es noch dieselbe war.
#[must_use]
pub struct Checked(Option<Version>);
impl Checked {
    pub fn holds(&self, source: &dyn pe::Source) -> Result<(), Status> {
        match &self.0 {
            Some(version) if source.version().is_none_or(|now| now != *version) => Err(Status::SHARING_VIOLATION),
            _ => Ok(()),
        }
    }
}
/// Steht am Anfang von allem, was Code aus einer Datei lädt. `token`: Damit soll sie als Programm starten. Der Aufrufer hält keine Sperre.
pub fn check(source: &dyn pe::Source, token: Option<&Arc<Token>>) -> Result<Checked, Status> {
    let Some(file) = source.file().filter(|_| ON.load(Relaxed)) else { return Ok(Checked(None)) };
    let caller = scheduler::program();
    if token.is_some_and(|token| OWN.lock().as_ref().is_some_and(|own| Arc::ptr_eq(own, token))) || caller.as_ref().is_some_and(|thread| is_guard(&thread.process)) {
        return Ok(Checked(None));
    }
    let begin = time::now();
    let (origin, seat) = (if token.is_some() { FOUND_START } else { FOUND_LOAD }, seat(caller.as_ref()));
    let ours = is_needed(&path_of(file));
    for _ in 0..MOST_TRIES {
        let (version, mark) = file.mark();
        match verdict(mark) {
            Some(true) => return Err(Status::VIRUS_INFECTED),
            Some(false) => return Ok(Checked(Some(version))),
            None if is_excepted(file) => return Ok(Checked(Some(version))),
            None => {}
        }
        let ticket = order(file, origin, seat, true);
        // Erst nach dem Anstellen: Wer den Schutz abschaltet, setzt es vor dem Leeren der Liste.
        if !ON.load(Relaxed) {
            return Ok(Checked(None));
        }
        let answered = if ours { wait_briefly(&ticket, begin) } else { wait_long(&ticket, begin) };
        if !answered && scheduler::program_is_ending() {
            return Err(Status::PROCESS_IS_TERMINATING);
        }
        match u64::from(ticket.state.load(Relaxed)) {
            SHIELD_INFECTED if answered => return Err(Status::VIRUS_INFECTED),
            // Mit einem anderen Inhalt fängt es von vorn an.
            SHIELD_UNKNOWN if answered && file.version() != version => {}
            SHIELD_CLEAN | AGAIN if answered => {}
            _ if ours => return Ok(Checked(Some(version))),
            _ => return Err(refuse(file, seat, token.is_some())),
        }
    }
    if ours { Ok(Checked(Some(file.version()))) } else { Err(refuse(file, seat, token.is_some())) }
}
fn wait_briefly(ticket: &Ticket, begin: u64) -> bool {
    let progress = PROGRESS.load(Relaxed);
    let until = if IN_VAIN.load(Relaxed) == progress { 0 } else { begin + PATIENCE };
    let answered = ticket.done.wait_program(until);
    if !answered && PROGRESS.load(Relaxed) == progress {
        IN_VAIN.store(progress, Relaxed);
    }
    answered
}
fn wait_long(ticket: &Ticket, begin: u64) -> bool {
    let end = || if BROKEN.load(Relaxed) { begin + PATIENCE } else { begin.max(PROGRESS.load(Relaxed)) + SILENCE };
    loop {
        // In Stücken, denn dass er nicht starten kann, stellt sich vielleicht erst beim Warten heraus.
        if ticket.done.wait_program(end().min(time::now() + SECOND)) {
            return true;
        }
        if scheduler::program_is_ending() || end() <= time::now() {
            return false;
        }
    }
}
/// Prüft schon einmal vor. Wer beim Starten eine Sperre halten muss, ruft es vorher auf, dann steht das Ergebnis danach fest.
pub fn ahead(source: &dyn pe::Source, token: &Arc<Token>) -> Result<(), Status> {
    check(source, Some(token)).map(drop)
}
/// Ohne Ergebnis startet nichts. Der Benutzer erfährt, warum, aber nicht bei jedem Versuch eines Programms, das nicht aufgibt.
fn refuse(file: &File, seat: u32, starts: bool) -> Status {
    static LAST: Mutex<VecDeque<(String, u64)>> = Mutex::new(VecDeque::new());
    let (path, now) = (shown_path(file), time::now());
    let quiet = if starts { 5 * SECOND } else { 60 * SECOND };
    let mut last = LAST.lock();
    if !last.iter().any(|(other, time)| *other == path && now - time < quiet) {
        last.retain(|one| one.0 != path);
        last.truncate(63);
        last.push_front((path.clone(), now));
        drop(last);
        UNCHECKED.lock().push((path, seat, starts));
        FOUND.signal();
    }
    Status::ACCESS_DISABLED_BY_POLICY_DEFAULT
}
/// Ein Programm hat in diese Datei geschrieben und sie zugemacht.
pub fn written(file: &File) {
    if !ON.load(Relaxed) || file.is_directory() || file.is_gone() || file.size() == 0 {
        return;
    }
    let caller = scheduler::program();
    // In der Registry ist jeder Wert eine kleine Datei. Als Programm startet dort nichts, ohne dass `check` es sieht.
    if caller.as_ref().is_some_and(|thread| is_guard(&thread.process)) || is_registry(&path_of(file)) {
        return;
    }
    let _ = order(file, FOUND_WRITTEN, seat(caller.as_ref()), false);
}
fn is_registry(path: &str) -> bool {
    path.get(2..).is_some_and(|path| path.starts_with(r"\windows\registry\") || path.strip_prefix(r"\benutzer\").and_then(|rest| rest.split_once('\\'))
        .is_some_and(|(_, rest)| rest.starts_with(r"registry\")))
}
fn seat(caller: Option<&Arc<Thread>>) -> u32 {
    caller.map(|thread| thread.process.program.seat).filter(|&seat| seat != crate::services::SEAT).unwrap_or_else(|| accounts::current().id)
}
/// In Kleinbuchstaben, mit Laufwerk
fn path_of(file: &File) -> String {
    shown_path(file).to_lowercase()
}
fn shown_path(file: &File) -> String {
    format!("{}:{}", char::from(file.volume().letter), String::from_utf16_lossy(&file.local_path()))
}
/// Liegt `path` in diesem Ordner, oder ist es das selbst?
fn is_inside(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder).is_some_and(|rest| rest.is_empty() || rest.starts_with('\\') || folder.ends_with('\\'))
}
fn file_name(path: &str) -> &str {
    path.rsplit('\\').next().unwrap_or(path)
}
/// Achtet der Kernel gerade darauf, was Programme tun?
pub fn is_watching() -> bool {
    behavior::is_on()
}
fn is_excepted(file: &File) -> bool {
    let exceptions = SETTINGS.lock().exceptions.clone();
    !exceptions.is_empty() && { let path = path_of(file); exceptions.iter().any(|one| is_inside(&path, &one.to_lowercase())) }
}
/// `Some(true)`: ein Fund. `None`: noch nichts, das in dieser Runde gilt
fn verdict(mark: u32) -> Option<bool> {
    (mark >> 1 == ROUND.load(Relaxed)).then_some(mark & 1 != 0)
}

/// Stellt eine Datei an, oder findet den Auftrag, den es dafür schon gibt.
fn order(file: &File, origin: u32, user: u32, urgent: bool) -> Arc<Ticket> {
    static NUMBER: AtomicU64 = AtomicU64::new(1);
    let due = if origin == FOUND_WRITTEN { time::now() + SETTLE } else { 0 };
    let mut jobs = JOBS.lock();
    let version = file.version();
    if HOPELESS.lock().contains(&version) {
        let ticket = Arc::new(Ticket { done: Event::new(true), state: AtomicU32::new(SHIELD_UNKNOWN as u32) });
        ticket.done.signal();
        return ticket;
    }
    let same = jobs.iter_mut().find(|job| job.file.is_same(file) && job.taken.as_ref().is_none_or(|taken| taken.0 == version));
    let ticket = if let Some(job) = same {
        if urgent && !job.urgent {
            (job.urgent, job.origin, job.user, job.since) = (true, origin, user, time::now());
        } else if origin == FOUND_WRITTEN && !job.urgent {
            job.due = due; // Es wird noch geschrieben.
        }
        job.ticket.clone()
    } else {
        if jobs.len() >= MOST_JOBS {
            if let Some(at) = jobs.iter().position(|job| job.taken.is_none() && !job.urgent) {
                jobs.remove(at).unwrap().ticket.finish(SHIELD_UNKNOWN);
            }
        }
        let ticket = Arc::new(Ticket { done: Event::new(true), state: AtomicU32::new(SHIELD_UNKNOWN as u32) });
        #[cfg(feature = "selftest")]
        test::ORDERS.fetch_add(1, Relaxed);
        jobs.push_back(Job { number: NUMBER.fetch_add(1, Relaxed), file: Arc::new(file.silent()), urgent, since: time::now(), due, taken: None, crashes: 0, ticket: ticket.clone(), origin, user });
        ticket
    };
    drop(jobs);
    NEW.signal();
    ticket
}
/// Wer noch auf ein Ergebnis wartet, bekäme jetzt nie eines. `ON` steht schon auf aus.
fn release() {
    while let Some(job) = { let job = JOBS.lock().pop_front(); job } {
        job.ticket.finish(AGAIN);
    }
}
impl Ticket {
    fn finish(&self, state: u64) {
        self.state.store(state as u32, Relaxed);
        self.done.signal();
    }
}

pub fn guard_id() -> Option<u32> {
    GUARD.lock().as_ref().map(|guard| guard.id)
}
/// Ist das der Dienst? Hat jemand hineingefasst, gilt er nicht mehr als echt.
pub fn is_guard(process: &Process) -> bool {
    GUARD.lock().as_ref().is_some_and(|guard| guard.id == process.id) && process.touched.lock().is_empty()
}
/// Aufrufe des Dienstes, siehe `nt::shield`
pub fn work(caller: &Arc<Process>, action: u32, [number, offset, length]: [u64; 3], buffer: Buffer) -> Result<[u64; 2], Status> {
    if !is_guard(caller) {
        return Err(Status::ACCESS_DENIED);
    }
    match (action, buffer) {
        (SHIELD_READY, _) => {
            *READY.lock() = Some([number, offset, length]);
            ROUND.fetch_add(1, Relaxed);
            NEW.signal();
            Ok([0; 2])
        }
        #[cfg(feature = "selftest")]
        (SHIELD_WAIT, _) if test::STUCK.load(Relaxed) => {
            // Ein Thread, der so wartet, lässt sich trotzdem beenden.
            caller.finished.wait_program(FOREVER);
            Err(Status::PROCESS_IS_TERMINATING)
        }
        (SHIELD_WAIT, _) => wait(number == 1),
        (SHIELD_READ, Buffer::Room(room)) => {
            let file = {
                let mut jobs = JOBS.lock();
                let job = jobs.iter_mut().find(|job| job.number == number).ok_or(Status::NOT_FOUND)?;
                job.taken.as_mut().ok_or(Status::NOT_FOUND)?.2 = time::now();
                job.file.clone()
            };
            PROGRESS.store(time::now(), Relaxed);
            #[cfg(feature = "selftest")]
            if test::is_poison(&file) {
                caller.terminate(Status::ACCESS_VIOLATION);
                return Err(Status::PROCESS_IS_TERMINATING);
            }
            let mut done = 0;
            file.read(offset, room.len() as u64, |bytes| {
                room[done..done + bytes.len()].copy_from_slice(bytes);
                done += bytes.len();
                Ok(())
            })?;
            Ok([done as u64, 0])
        }
        (SHIELD_ANSWER, Buffer::Text(name)) => {
            let job = {
                let mut jobs = JOBS.lock();
                let at = jobs.iter().position(|job| job.number == number && job.taken.is_some()).ok_or(Status::NOT_FOUND)?;
                jobs.remove(at).unwrap()
            };
            PROGRESS.store(time::now(), Relaxed);
            answer(job, offset, name);
            NEW.signal(); // Vielleicht wartete eine darauf, allein dranzukommen.
            Ok([0; 2])
        }
        _ => Err(Status::INVALID_PARAMETER),
    }
}
/// Was der Aufruf im Speicher des Dienstes füllen oder lesen soll
pub enum Buffer<'a> {
    None,
    Room(&'a mut [u8]),
    Text(&'a str),
}
fn wait(only_urgent: bool) -> Result<[u64; 2], Status> {
    loop {
        // Vor dem Nachsehen, sonst ginge ein Signal dazwischen verloren.
        let turn = NEW.turn();
        let next = {
            let mut jobs = JOBS.lock();
            let now = time::now();
            // Woran er vielleicht abgestürzt ist, kommt zuerst und einzeln dran. Stürzt er wieder ab, lag es sicher daran.
            let (suspects, busy) = (jobs.iter().any(|job| job.crashes > 0), jobs.iter().any(|job| job.taken.is_some()));
            let free = |job: &&mut Job| job.taken.is_none() && (!suspects || job.crashes > 0 && !busy);
            let rank = |job: &Job| (!job.urgent, job.due > now, job.origin == FOUND_SCAN, job.due);
            match jobs.iter_mut().filter(free).filter(|job| job.urgent || !only_urgent).min_by_key(|job| rank(job)) {
                Some(job) if job.urgent || job.due <= now => {
                    job.taken = Some((job.file.version(), ROUND.load(Relaxed), now));
                    return Ok([job.number, job.file.size().into()]);
                }
                Some(job) => job.due,
                None => FOREVER,
            }
        };
        if !NEW.wait_change(turn, next) && scheduler::program_is_ending() {
            return Err(Status::PROCESS_IS_TERMINATING);
        }
    }
}
fn answer(job: Job, state: u64, name: &str) {
    let Some((version, round, _)) = job.taken else { return };
    let mut state = if state > SHIELD_UNKNOWN { SHIELD_UNKNOWN } else { state };
    if state == SHIELD_INFECTED {
        // Was im System selbst liegt, sperrt der Schutz nicht: Ein Fehlalarm bei einer Bibliothek legte sonst den PC lahm.
        if is_allowed(&job.file) || is_excepted(&job.file) {
            state = SHIELD_CLEAN;
        } else {
            let ours = is_ours(&path_of(&job.file));
            if version == job.file.version() && !job.file.is_gone() {
                let name = if name.is_empty() { "Unbekannt" } else { name };
                FINDINGS.lock().push(Finding { file: job.file.clone(), version: job.file.version(), name: name.into(), origin: job.origin, user: job.user });
                FOUND.signal();
            }
            if ours {
                state = SHIELD_CLEAN;
            }
        }
    }
    if state != SHIELD_UNKNOWN {
        job.file.set_mark(&version, round << 1 | (state == SHIELD_INFECTED) as u32);
    }
    job.ticket.finish(state);
}
/// Dorthin schreiben nur Administratoren.
fn is_ours(path: &str) -> bool {
    [r"c:\windows\system32", r"c:\windows\syswow64"].iter().any(|folder| is_inside(path, folder))
}
/// Muss auch starten, wenn der Dienst nicht antwortet: das System, die Einstellungen, der Schreibtisch und die übrigen Programme von NyuOS
fn is_needed(path: &str) -> bool {
    is_ours(path) || firewall::is_ours_on(path)
}
fn is_allowed(file: &File) -> bool {
    !SETTINGS.lock().allowed.is_empty() && sum(file).is_ok_and(|sum| SETTINGS.lock().allowed.contains(&sum))
}
fn sum(file: &File) -> Result<[u8; 32], Status> {
    let mut hash = Sha256::default();
    file.read(0, u64::MAX, |bytes| {
        hash.add(bytes);
        Ok(())
    })?;
    Ok(hash.finish())
}

/// Liest die Einstellungen, sobald der Datenträger da ist. Läuft vor allem, was Programme startet.
pub fn init() {
    let wide: Vec<u16> = PLACE.encode_utf16().collect();
    let mut settings = SETTINGS.lock();
    settings.on = true;
    match fat::open(&wide).and_then(|file| file.load()) {
        Ok(text) => settings.read(&String::from_utf8_lossy(&text)),
        Err(Status::OBJECT_NAME_NOT_FOUND | Status::OBJECT_PATH_NOT_FOUND) => {}
        Err(status) => println!("Einstellungen des Virenschutzes nicht lesbar: {}", status.text()),
    }
    if settings.key == [0; 32] {
        settings.key.chunks_exact_mut(8).for_each(|eight| eight.copy_from_slice(&crate::random::next().to_le_bytes()));
    }
}
pub fn start() {
    vault::init();
    let on = SETTINGS.lock().on;
    ON.store(on, Relaxed);
    guard::update();
    if behavior::start() {
        behavior::set(on);
    }
    if scheduler::spawn("Funde", NORMAL, handle_findings).is_none() || scheduler::spawn("Virenschutz", NORMAL, watch).is_none() {
        println!("Zu wenig Speicher für den Virenschutz");
        ON.store(false, Relaxed);
    }
}
impl Settings {
    fn read(&mut self, text: &str) {
        for (word, value) in text.lines().filter_map(|line| line.split_once('\t')) {
            match word {
                "An" => self.on = value != "nein",
                "Schlüssel" => if let Some(key) = from_hex(value) { self.key = key },
                "Ausnahme" => self.exceptions.push(value.into()),
                "Ordnerschutz" => self.guards = value == "ja",
                "Ordner" => self.folders.push(value.into()),
                "Programm" => self.programs.extend(value.split_once('\t').and_then(|(sum, path)| Some((path.into(), from_hex(sum)?)))),
                "Erlaubt" => self.allowed.extend(from_hex(value)),
                "Zuletzt" => self.scanned = value.parse().unwrap_or(0),
                "Fund" => self.finds.extend(Find::read(value)),
                _ => {}
            }
        }
    }
    fn text(&self) -> String {
        let yes = |on| if on { "ja" } else { "nein" };
        let mut text = format!("An\t{}\nSchlüssel\t{}\nOrdnerschutz\t{}\nZuletzt\t{}\n", yes(self.on), hex(&self.key), yes(self.guards), self.scanned);
        for (word, all) in [("Ausnahme", &self.exceptions), ("Ordner", &self.folders)] {
            all.iter().for_each(|one| { let _ = writeln!(text, "{word}\t{one}"); });
        }
        self.programs.iter().for_each(|(path, sum)| { let _ = writeln!(text, "Programm\t{}\t{path}", hex(sum)); });
        self.allowed.iter().for_each(|sum| { let _ = writeln!(text, "Erlaubt\t{}", hex(sum)); });
        self.finds.iter().for_each(|find| { let _ = writeln!(text, "Fund\t{}\t{}", find.user, find.text()); });
        text
    }
}
impl Find {
    fn read(line: &str) -> Option<Self> {
        let mut parts = line.splitn(6, '\t');
        let mut next = || parts.next();
        Some(Find { user: next()?.parse().ok()?, time: next()?.parse().ok()?, origin: next()?.parse().ok()?, done: next()?.parse().ok()?, name: next()?.into(), path: next()?.into() })
    }
    fn text(&self) -> String {
        format!("{}\t{}\t{}\t{}\t{}", self.time, self.origin, self.done, self.name, self.path)
    }
}
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
fn from_hex(text: &str) -> Option<[u8; 32]> {
    let mut bytes = [0; 32];
    for (i, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(text.get(2 * i..2 * i + 2)?, 16).ok()?;
    }
    (text.len() == 64).then_some(bytes)
}
fn save() -> Result<(), Status> {
    let _one = SAVING.lock();
    let text = SETTINGS.lock().text();
    fat::replace(PLACE, PLACE_NEW, text.as_bytes())
}

fn launch() -> Result<Arc<Process>, Status> {
    #[cfg(feature = "selftest")]
    if test::MISSING.load(Relaxed) {
        return Err(Status::OBJECT_NAME_NOT_FOUND);
    }
    let file = fat::open(&PATH.encode_utf16().collect::<Vec<u16>>())?;
    let token = Arc::new(Token::scanning()?);
    *OWN.lock() = Some(token.clone());
    let thread = Process::prepare(Launch { name: "virenschutz", path: PATH, file: &file, arguments: "", directory: r"C:\Windows\System32", token, tab: None,
        session: process::new_session(), ends: [None, None, None], chosen: false, starter: None });
    *OWN.lock() = None;
    let thread = thread?;
    // Vor dem ersten Befehl, denn schon seine Bibliotheken lädt er als der, der er ist.
    *GUARD.lock() = Some(thread.process.clone());
    thread.resume();
    Ok(thread.process.clone())
}
/// Startet den Dienst und sieht nach ihm.
fn watch() {
    let mut pause = SECOND / 10;
    loop {
        if !SETTINGS.lock().on {
            ON.store(false, Relaxed);
            release();
            WAKE.wait(FOREVER);
            continue;
        }
        ON.store(true, Relaxed);
        let begin = time::now();
        let process = match launch() {
            Ok(process) => process,
            Err(status) => {
                // Vielleicht fehlte nur gerade Speicher. Wer das ausnutzt, soll damit nicht den Schutz los sein, also bleibt er an.
                if !BROKEN.swap(true, Relaxed) {
                    println!("Virenschutz: {}", status.text());
                    events::add(events::SYSTEM, events::ERROR, events::kind::SHIELD_FAILED, None, vec![status.text().into()]);
                }
                pause = (pause * 2).min(60 * SECOND);
                WAKE.wait(time::now() + pause);
                continue;
            }
        };
        BROKEN.store(false, Relaxed);
        while !process.finished.wait(time::now() + SECOND / 2) {
            let now = time::now();
            let still = |since: u64| now.saturating_sub(since.max(begin).max(PROGRESS.load(Relaxed))) > 2 * STALL;
            // Er liest nicht weiter, oder er holt gar nichts mehr ab, obwohl jemand wartet.
            let hangs = JOBS.lock().iter().any(|job| match &job.taken {
                Some(taken) => now.saturating_sub(taken.2) > STALL,
                None => job.urgent && still(job.since),
            });
            if hangs || !SETTINGS.lock().on || !process.touched.lock().is_empty() {
                process.terminate(Status::CANCELLED);
            }
        }
        *READY.lock() = None;
        *GUARD.lock() = None;
        if !SETTINGS.lock().on {
            continue;
        }
        #[cfg(feature = "selftest")]
        println!("Der Virenschutz ist abgestürzt und startet neu.");
        events::add(events::SYSTEM, events::ERROR, events::kind::SHIELD_CRASHED, None, Vec::new());
        give_back();
        pause = if time::now() - begin > 60 * SECOND { SECOND / 10 } else { (pause * 2).min(60 * SECOND) };
        WAKE.wait(time::now() + pause);
    }
}
/// Woran der abgestürzte Dienst gerade saß, kommt noch einmal dran. Bringt ihn eine Datei wieder zu Fall, startet sie nicht, bis sie sich ändert.
fn give_back() {
    let mut hopeless = Vec::new();
    JOBS.lock().retain_mut(|job| {
        if let Some((version, ..)) = job.taken.take() {
            job.crashes += 1;
            if job.crashes >= MOST_CRASHES {
                hopeless.push((job.ticket.clone(), job.file.clone(), version, job.urgent));
            }
        }
        job.crashes < MOST_CRASHES
    });
    for (ticket, file, version, urgent) in hopeless {
        // Wartet jemand, meldet es `refuse`.
        if !urgent || is_needed(&path_of(&file)) {
            events::add(events::SECURITY, events::WARNING, events::kind::SHIELD_SKIPPED, None, vec![shown_path(&file)]);
        }
        {
            let mut known = HOPELESS.lock();
            known.truncate(MOST_HOPELESS - 1);
            known.push_front(version);
        }
        ticket.finish(SHIELD_UNKNOWN);
    }
}

/// Nimmt Funde aus dem Verkehr. Ein eigener Thread, denn der Dienst soll so lange nicht warten.
fn handle_findings() {
    loop {
        FOUND.wait(FOREVER);
        while let Some(finding) = { let next = FINDINGS.lock().pop(); next } {
            handle(finding);
        }
        while let Some((path, seat, starts)) = { let next = UNCHECKED.lock().pop(); next } {
            let name = file_name(&path);
            let text = if starts { format!("{name} ließ sich nicht prüfen und startet deshalb nicht.") } else { format!("{name} ließ sich nicht prüfen und wird deshalb nicht geladen.") };
            #[cfg(feature = "selftest")]
            println!("Nicht geprüft: {path}");
            notice::threat(seat, "Nicht geprüft", notice::plain(&text), "ms-settings:virenschutz");
            events::add(events::SECURITY, events::WARNING, events::kind::SHIELD_SKIPPED, None, vec![path]);
        }
        while let Some((program, path)) = guard::next_refused() {
            events::add(events::SECURITY, events::WARNING, events::kind::FOLDER_GUARDED, None, vec![program.clone(), path]);
            let text = format!("{} darf in geschützten Ordnern nichts ändern.", file_name(&program));
            notice::threat(accounts::current().id, "Änderung blockiert", text, "ms-settings:virenschutz-ordner");
        }
    }
}
fn handle(finding: Finding) {
    let path = shown_path(&finding.file);
    let small = path.to_lowercase();
    let done = if is_ours(&small) {
        DONE_TOLD
    } else {
        // Es könnte schon laufen, wenn die Prüfung zu spät kam.
        let mut running: Vec<Arc<Process>> = Vec::with_capacity(64);
        scheduler::visit_programs(|thread| if running.len() < 64 && !running.iter().any(|one| Arc::ptr_eq(one, &thread.process)) && thread.process.program.is_from(&finding.file) {
            running.push(thread.process.clone());
        });
        running.iter().for_each(|process| process.terminate(Status::VIRUS_INFECTED));
        match vault::take_in(&finding) {
            Ok(()) => DONE_KEPT,
            // Gelöscht oder geändert, bevor wir dran waren. Neues kommt von selbst wieder her.
            Err(Status::DELETE_PENDING) => return,
            Err(status) => {
                println!("Nicht in Quarantäne: {path}: {}", status.text());
                DONE_BLOCKED
            }
        }
    };
    // Sonst steht es im Protokoll, hier käme es jemandem beim Tippen dazwischen.
    #[cfg(feature = "selftest")]
    println!("Bedrohung gefunden: {} in {path}", finding.name);
    events::add(events::SECURITY, events::WARNING, events::kind::THREAT, None, vec![finding.name.clone(), path.clone(), finding.origin.to_string(), done.to_string()]);
    let (title, text) = match done {
        DONE_KEPT => ("Bedrohung blockiert", format!("{} ist jetzt in Quarantäne.", file_name(&path))),
        DONE_TOLD => ("Mögliche Bedrohung", format!("{} gehört zu NyuOS und wurde nur gemeldet.", file_name(&path))),
        _ => ("Bedrohung blockiert", format!("{} startet nicht, ließ sich aber nicht wegschließen.", file_name(&path))),
    };
    notice::threat(finding.user, title, notice::plain(&text), if done == DONE_KEPT { "ms-settings:virenschutz-quarantaene" } else { "ms-settings:virenschutz-verlauf" });
    record(Find { time: SystemTime::now().0, user: finding.user, origin: finding.origin, done, name: finding.name, path });
}
fn record(find: Find) {
    {
        let mut settings = SETTINGS.lock();
        settings.finds.insert(0, find);
        settings.finds.truncate(MOST_FINDS);
    }
    if let Err(status) = save() {
        println!("Virenschutz nicht gespeichert: {}", status.text());
    }
}

/// Alles, was die Einstellungen zeigen, siehe `nt::shield`
pub fn list(caller: &Process) -> String {
    let settings = SETTINGS.lock().clone();
    let ready = *READY.lock();
    let [count, skipped, memory] = ready.unwrap_or_default();
    let state = if !settings.on { 0 } else { 1 + u32::from(ready.is_some()) };
    let (running, files, found) = scan::state();
    let mut text = format!("Stand\t{state}\t{count}\t{skipped}\t{memory}\nPrüfung\t{}\t{files}\t{found}\t{}\n", u32::from(running), settings.scanned);
    let admin = caller.token.is_admin();
    if !admin && !firewall::is_settings(caller) {
        return text;
    }
    let _ = writeln!(text, "Ordnerschutz\t{}", u32::from(settings.guards));
    for (word, all) in [("Ordner", &settings.folders), ("Programm", &settings.programs.iter().map(|one| one.0.clone()).collect()), ("Ausnahme", &settings.exceptions)] {
        all.iter().for_each(|one| { let _ = writeln!(text, "{word}\t{one}"); });
    }
    let own = |user: u32| admin || accounts::current().admin || user == caller.program.seat;
    for kept in vault::all().iter().filter(|kept| own(kept.user)) {
        let _ = writeln!(text, "Haft\t{}\t{}\t{}\t{}\t{}", kept.number, kept.time, kept.size, kept.name, kept.path);
    }
    for find in settings.finds.iter().filter(|find| own(find.user)) {
        let _ = writeln!(text, "Fund\t{}", find.text());
    }
    text
}
/// Das dürfen nur die Einstellungen, und alles außer dem Prüfen muss ein Administrator bestätigen.
pub fn change(caller: &Process, action: u32, value: u64, text: &str) -> Result<(), Status> {
    if !firewall::is_settings(caller) {
        return Err(Status::ACCESS_DENIED);
    }
    let what = match (action, value) {
        // Nachsehen schwächt nichts.
        (SHIELD_SCAN | SHIELD_STOP, _) => None,
        (SHIELD_ON, 1) => Some("Den Virenschutz einschalten".into()),
        (SHIELD_ON, _) => Some("Den Virenschutz ausschalten".into()),
        (SHIELD_EXCEPT, 1) => Some(format!("Hier nichts mehr prüfen: {text}")),
        (SHIELD_EXCEPT, _) => Some(format!("Hier wieder prüfen: {text}")),
        (SHIELD_RESTORE | SHIELD_DELETE, _) => {
            let kept = vault::find(value)?;
            let name = kept.path.rsplit('\\').next().unwrap_or(&kept.path);
            Some(if action == SHIELD_RESTORE && !text.is_empty() { format!("{name} aus der Quarantäne zurückholen und dort nichts mehr prüfen") } else if action == SHIELD_RESTORE { format!("{name} aus der Quarantäne zurückholen und erlauben") } else { format!("{name} endgültig löschen") })
        }
        (SHIELD_GUARD, _) => Some(if value == 1 { "Den Schutz für Ordner einschalten".into() } else { "Den Schutz für Ordner ausschalten".into() }),
        (SHIELD_FOLDER, 1) => Some(format!("Diesen Ordner schützen: {text}")),
        (SHIELD_FOLDER, _) => Some(format!("Diesen Ordner nicht mehr schützen: {text}")),
        (SHIELD_PROGRAM, 1) => Some(format!("In geschützte Ordner schreiben lassen: {text}")),
        (SHIELD_PROGRAM, _) => Some(format!("Nicht mehr in geschützte Ordner schreiben lassen: {text}")),
        _ => return Err(Status::INVALID_PARAMETER),
    };
    if let Some(what) = what {
        rights::for_change(caller, what)?;
    }
    apply(action, value, text, &caller.token)
}
fn apply(action: u32, value: u64, text: &str, who: &Token) -> Result<(), Status> {
    if value > 1 && matches!(action, SHIELD_ON | SHIELD_EXCEPT | SHIELD_GUARD | SHIELD_FOLDER | SHIELD_PROGRAM) {
        return Err(Status::INVALID_PARAMETER);
    }
    // Was dazukommt, muss es geben. Es zählt der Pfad, unter dem die Datei wirklich liegt, nicht der, unter dem sie jemand nennt.
    let (mut path, mut own) = (String::from(text), [0; 32]);
    if value == 1 && matches!(action, SHIELD_EXCEPT | SHIELD_FOLDER | SHIELD_PROGRAM) {
        let wide: Vec<u16> = if text.len() == 2 { format!("{text}\\") } else { text.into() }.encode_utf16().collect();
        let file = fat::open(&wide)?;
        path = shown_path(&file);
        if path.contains(char::is_control) || action == SHIELD_FOLDER && !file.is_directory() || action == SHIELD_PROGRAM && file.is_directory() {
            return Err(Status::INVALID_PARAMETER);
        }
        if action == SHIELD_PROGRAM {
            own = sum(&file)?;
        }
    }
    let small = path.to_lowercase();
    let put = |list: &mut Vec<String>| -> Result<(), Status> {
        list.retain(|one| one.to_lowercase() != small);
        if value == 1 && list.len() >= MOST_LIST {
            return Err(Status::INSUFFICIENT_RESOURCES);
        }
        list.extend((value == 1).then(|| path.clone()));
        Ok(())
    };
    // Ohne Ordner hätte der Schalter keine Wirkung, deshalb fängt er mit den üblichen an.
    let usual: Vec<String> = if action == SHIELD_GUARD && value == 1 {
        let home = accounts::current().home();
        ["Dokumente", "Bilder"].iter().filter_map(|name| fat::open(&format!("{home}\\{name}").encode_utf16().collect::<Vec<u16>>()).ok()).map(|folder| shown_path(&folder)).collect()
    } else {
        Vec::new()
    };
    let mut settings = SETTINGS.lock();
    match action {
        SHIELD_ON => settings.on = value == 1,
        SHIELD_EXCEPT => {
            put(&mut settings.exceptions)?;
            // Was dort schon als Fund gilt, wird neu beurteilt.
            ROUND.fetch_add(1, Relaxed);
        }
        SHIELD_GUARD => {
            settings.guards = value == 1;
            if settings.folders.is_empty() {
                settings.folders = usual;
            }
        }
        SHIELD_FOLDER => put(&mut settings.folders)?,
        SHIELD_PROGRAM => {
            settings.programs.retain(|one| one.0.to_lowercase() != small);
            if value == 1 && settings.programs.len() >= MOST_LIST {
                return Err(Status::INSUFFICIENT_RESOURCES);
            }
            settings.programs.extend((value == 1).then(|| (path.clone(), own)));
        }
        _ => {
            drop(settings);
            return match action {
                SHIELD_SCAN => scan::begin(value, text, who),
                SHIELD_STOP => {
                    scan::stop();
                    Ok(())
                }
                SHIELD_RESTORE => {
                    let place = vault::find(value)?.path;
                    vault::restore(value)?;
                    if text.is_empty() { Ok(()) } else { apply(SHIELD_EXCEPT, 1, &place, who) }
                }
                SHIELD_DELETE => vault::delete(value),
                _ => Err(Status::INVALID_PARAMETER),
            };
        }
    }
    drop(settings);
    guard::update();
    if action == SHIELD_ON {
        behavior::set(value == 1);
        let kind = if value == 1 { events::kind::SHIELD_ON } else { events::kind::SHIELD_OFF };
        events::add(events::SYSTEM, if value == 1 { events::INFORMATION } else { events::WARNING }, kind, Some(who), Vec::new());
        WAKE.signal();
    }
    save()
}

/// Rechte, die andere höchstens am Dienst bekommen: ansehen, mehr nicht. Auch ein Administrator schaltet ihn nur in den Einstellungen ab.
pub fn limit(process: &Process, most: u32) -> u32 {
    match () {
        _ if guard_id() == Some(process.id) => most & inspect::LOOK,
        // Solange der Benutzer gefragt wird, lässt niemand das Programm weiterlaufen. Beenden geht.
        _ if is_halted(process.id) => most & (inspect::LOOK | nt::access::PROCESS_TERMINATE),
        _ => most,
    }
}

#[cfg(feature = "selftest")]
pub mod test;
