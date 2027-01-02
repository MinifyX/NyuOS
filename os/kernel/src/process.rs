// SPDX-License-Identifier: GPL-2.0-or-later
//! Prozesse und Threads von Programmen.
//!
//! Ein Prozess hat einen eigenen Adressraum, eigene Handles und ein Token. Beendet wird
//! ein Thread immer nur an einer Stelle: kurz bevor er vom Kernel ins Programm
//! zurückkehren würde. Dort hält er garantiert keine Sperren mehr.
use crate::{accounts, agents, cpu, registers, rules::{self, Rules}, desktop, events, station::{self, Chosen, Desk, Place}, fat, firewall, services, input, job, pseudo, inspect::{Traffic, Usage}, interrupts::{self, Frame, BREAKPOINT, FAST_FAIL, PAGE_FAULT}, memory::{frames, paging::Rights, shared, space::{Roots, Space, GRANULARITY},
    user, PAGE}, network, object::{Handles, Mutant, Object}, pe, pipe,
    scheduler::{self, Event, Mutex, REALTIME}, security::{self, Descriptor, Sid, Token}, shield, sync::{self, SpinLock}, time::SystemTime, trace::{self, Link}};
use alloc::{boxed::Box, collections::BTreeSet, format, string::{String, ToString}, sync::Arc, vec::Vec};
use core::{arch::asm, sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::{Relaxed, Release}}};
use nt::{access::*, context, context_32, offset::*, offset_32, Status, EXCEPTION_RECORD_SIZE, EXCEPTION_RECORD_SIZE_32};


/// Wie groß der Stapel eines Threads werden darf und wie viel davon gleich belegt ist. 0 = wie es das Programm vorsieht
#[derive(Clone, Copy)]
pub struct StackSize {
    pub reserve: u64,
    pub commit: u64,
}
impl StackSize {
    /// Passt nicht alles hinein, was gleich belegt sein soll, wird der Stapel größer, und zwar in ganzen MiB. So macht es Windows.
    fn or(self, usual: StackSize) -> Option<(u64, u64)> {
        let pick = |wanted, usual| if wanted == 0 { usual } else { wanted };
        let (mut reserve, commit) = (pick(self.reserve, usual.reserve), pick(self.commit, usual.commit));
        if commit >= reserve {
            reserve = commit.checked_next_multiple_of(1 << 20)?;
        }
        Some((reserve.max(1).checked_next_multiple_of(GRANULARITY)?, commit))
    }
}
/// Die unterste Seite bleibt immer frei. Ein Zugriff dort heißt: endgültig übergelaufen.
const STACK_GUARD: u64 = PAGE;
/// Darüber hält jeder Stapel so viel zurück, damit das Programm einen Überlauf behandeln kann. Dazu kommt, was es selbst mit
/// `SetThreadStackGuarantee` verlangt.
const STACK_SPARE: u64 = 5 * PAGE;
const MOST_GUARANTEED: u64 = 32 * 1024;
/// So viel kommt beim Wachsen auf einmal dazu.
const STACK_STEP: u64 = 4 * PAGE;
/// Stapel von Programmen, die direkt den Kernel benutzen. Der ist sofort ganz belegt.
const DIRECT_STACK: core::ops::RangeInclusive<u64> = 64 * 1024..=8 * 1024 * 1024;
/// Und so groß wird er höchstens, wenn niemand eine Größe verlangt.
const DIRECT_USUAL: u64 = 256 * 1024;
const MAX_THREADS: u32 = 1024;
const NORMAL_CLASS: (u8, u8) = nt::system::CLASSES[2];
const THREAD_BLOCK: u64 = 2 * PAGE;
/// Stelle der Texte im Block eines Prozesses: PEB, Prozessparameter, Texte.
const TEXTS: u64 = PAGE + PARAMETERS_SIZE;
const LIBRARY: &str = r"C:\Windows\System32\ntdll.dll";
const LIBRARY_32: &str = r"C:\Windows\SysWOW64\ntdll.dll";
/// So weit hinter dem TEB liegt der für 32 Bit, wie bei Windows.
const BLOCK_32: u64 = nt::BLOCK_32;
/// Nummer eines Prozesses oder Threads, ein Vielfaches von 4. Sie wird erst wieder
/// vergeben, wenn es ihn nicht mehr gibt.
struct Id(u32);
/// 4 gehört wie bei Windows dem Kernel selbst.
static USED_IDS: SpinLock<(u32, BTreeSet<u32>)> = SpinLock::new((nt::system::SYSTEM_PROCESS, BTreeSet::new()));

impl Id {
    fn new() -> Self {
        let mut ids = USED_IDS.lock();
        loop {
            ids.0 = ids.0.wrapping_add(4);
            let id = ids.0;
            if id > nt::system::SYSTEM_PROCESS && ids.1.insert(id) {
                return Id(id);
            }
        }
    }
}
impl Drop for Id {
    fn drop(&mut self) {
        USED_IDS.lock().1.remove(&self.0);
    }
}

/// Woran der Kernel erkennt, dass zwei Prozesse dasselbe Programm sind: dieselbe Datei, seit dem Start des ersten
/// unverändert, und genau dieselben Rechte. Der Name allein sagt nichts.
pub struct Program {
    file: Option<fat::Version>,
    /// Woher es gestartet wurde. Dort könnte inzwischen etwas anderes liegen, siehe `is_from`.
    pub path: Box<[u16]>,
    token: Arc<Token>,
    /// Konto, an dessen Schreibtisch es läuft. Mit den Rechten eines Administrators gehört es selbst vielleicht dem.
    pub seat: u32,
    /// Was der Benutzer davon gesehen hat. Steht hier, weil auch seine Fenster darauf zeigen.
    pub sight: Sight,
}
/// Was der Benutzer von einem Prozess zu sehen bekam. Danach entscheidet sich, ob er von seinem Ende erfahren muss.
#[derive(Default)]
pub struct Sight {
    shown: AtomicBool,
    /// Wann er zuletzt dort geklickt oder getippt hat
    touched: AtomicU64,
    pub family: Option<Arc<Family>>,
}
impl Sight {
    /// Ein Fenster, ein Symbol neben der Uhr oder eine Mitteilung von ihm ist zu sehen.
    pub fn show(&self) {
        self.shown.store(true, Relaxed);
        if let Some(family) = &self.family {
            family.settled.store(true, Relaxed);
        }
    }
    pub fn touch(&self) {
        self.touched.store(SystemTime::now().0, Relaxed);
    }
}
/// Kommen zwei Programme vom selben Hersteller? Sagt es keines von beiden, zählt der Ordner.
fn is_same_maker(one: &[u16], other: &[u16]) -> bool {
    let maker = |path| fat::open(path).ok().and_then(|file| crate::resource::maker(&file));
    let folder = |path: &[u16]| String::from_utf16_lossy(path).rsplit_once('\\').map(|(folder, _)| folder.to_lowercase());
    match (maker(one), maker(other)) {
        (None, None) => folder(one) == folder(other),
        (one, other) => one == other,
    }
}
/// Ein Programm, das der Benutzer gestartet hat, mit allem, was es selbst startet. Viele bestehen aus mehreren Prozessen, und
/// erst wenn auch der letzte weg ist, steht fest, dass nichts mehr kommt.
pub struct Family {
    name: Box<str>,
    /// Die Nummer des ersten Prozesses
    first: AtomicU32,
    since: SystemTime,
    /// Angeklickt und nicht aus einer Konsole gestartet
    chosen: bool,
    /// Pfad des Programms, aus dem heraus es gestartet wurde, wenn das schon zu sehen war
    starter: Option<Box<[u16]>>,
    living: AtomicU32,
    /// Es war etwas zu sehen, der Benutzer weiß schon Bescheid, oder ein anderes Programm hat übernommen.
    settled: AtomicBool,
}
impl Program {
    pub fn is_same(&self, other: &Program) -> bool {
        let file = self.file.as_ref().zip(other.file.as_ref());
        file.is_some_and(|(own, other)| own == other) && self.token == other.token
    }
    /// Dieselbe unveränderte Datei, egal mit welchen Rechten
    pub fn is_same_file(&self, other: &Program) -> bool {
        self.file.as_ref().zip(other.file.as_ref()).is_some_and(|(own, other)| own == other)
    }
    /// Aus demselben Ordner, also Teile eines Programms
    fn is_beside(&self, other: &Program) -> bool {
        let folder = |path: &[u16]| {
            let end = path.iter().rposition(|&c| c == u16::from(b'\\'))?;
            Some(String::from_utf16_lossy(&path[..end]).to_lowercase())
        };
        folder(&self.path).is_some_and(|own| folder(&other.path) == Some(own))
    }
    /// Ist das genau die Datei, aus der es läuft, und seitdem unverändert?
    pub fn is_from(&self, file: &fat::File) -> bool {
        self.file.as_ref().is_some_and(|own| *own == file.version())
    }
    /// Läuft es aus dieser Datei, auch wenn sich ihr Inhalt geändert hat?
    pub fn runs(&self, file: &fat::File) -> bool {
        self.file.as_ref().is_some_and(|own| own.is_of(file))
    }
    /// Ohne Datei ist jedes nur mit sich selbst dasselbe.
    #[cfg(feature = "selftest")]
    pub fn unknown() -> Arc<Self> {
        Self::at("")
    }
    #[cfg(feature = "selftest")]
    pub fn at(path: &str) -> Arc<Self> {
        Arc::new(Program { file: None, path: path.encode_utf16().collect(), token: Arc::new(Token::user()), seat: 1000, sight: Sight::default() })
    }
}

pub struct Process {
    pub id: u32,
    _id: Id,
    pub name: Box<str>,
    pub token: Arc<Token>,
    pub program: Arc<Program>,
    pub handles: Mutex<Handles>,
    /// Programme derselben Eingabezeile. Nur eine Gruppe kann gerade lesen.
    pub session: u64,
    /// Tab der Konsole, aus dem er stammt. Nur dort liest und schreibt er.
    pub tab: Option<Arc<input::Tab>>,
    /// `None`, sobald der letzte Thread fertig ist.
    pub space: Mutex<Option<Space>>,
    roots: Roots,
    /// Adresse des PEB
    pub block: u64,
    /// Bei 32-Bit-Programmen der zweite, den sie selbst benutzen
    pub block_32: Option<u32>,
    /// Einstieg der `ntdll`. Dort beginnen alle Threads von Windows-Programmen, und dort
    /// kommen ihre Ausnahmen an. `None` bei Programmen, die direkt den Kernel benutzen.
    library: Option<u64>,
    /// Hier liegt das Programm selbst.
    base: u64,
    /// Stapel seiner Threads, wenn niemand etwas anderes verlangt
    stack: StackSize,
    pub started: SystemTime,
    /// Ende, 0 solange er läuft
    pub ended: AtomicU64,
    /// Wer ihn gestartet hat. Den gibt es vielleicht schon nicht mehr.
    pub parent: u32,
    /// Wo die Befehlszeile beim Start lag, und wie viele Bytes
    pub command_line: (u64, u32),
    pub traffic: Traffic,
    pub usage: Arc<Usage>,
    /// Prioritätsklasse und womit neue Threads anfangen
    priority: Mutex<(u8, u8)>,
    /// Auf diesen Kernen dürfen seine Threads laufen, ein Bit je Kern. Kinder erben es.
    pub affinity: AtomicU64,
    /// CPU-Zeit der schon beendeten Threads
    pub runtime: AtomicU64,
    /// Kümmert er sich selbst um Strg+C, und wie oft kam es schon?
    minds_break: AtomicBool,
    /// Ended, and its tab knows.
    pub left: AtomicBool,
    /// Wie es die Konsole eingestellt hat, Eingabe und Ausgabe, siehe `nt::console`
    pub console: [AtomicU32; 2],
    pub member: Mutex<job::Member>,
    pub rules: Rules,
    /// Gehört er zu einer Installation? Leer, sobald er fertig ist
    trace: Mutex<Option<Link>>,
    breaks: (AtomicU32, Event),
    /// Andere Programme, die in diesen Prozess eingegriffen haben. Was er tut, könnte seitdem von ihnen kommen.
    pub touched: Mutex<Vec<Arc<Program>>>,
    /// Darf er in geschützten Ordnern etwas ändern? Siehe `shield::guard`
    pub pass: AtomicU32,
    /// Darf er ändern, womit sich Links öffnen? 0 = noch nicht nachgesehen, siehe `shield::guard`
    pub chooses: AtomicU32,
    /// Station und Desktop. `None`, wenn es den gewünschten nicht gibt, dann startet nur, was keine Fenster braucht.
    pub place: Mutex<Option<Place>>,
    /// Laufende Threads. Bei 0 ist der Prozess endgültig beendet.
    threads: AtomicU32,
    /// Kein Programm für die Eingabezeile
    has_windows: bool,
    /// Ein anderer hat ihn beendet, etwa der Benutzer oder das Herunterfahren.
    stopped: AtomicBool,
    /// Wer ihn öffnen darf, wenn er das selbst festgelegt hat
    guard: SpinLock<Option<Arc<Descriptor>>>,
    /// Hat ihn der Benutzer selbst angeklickt?
    chosen: bool,
    /// Wo er abgestürzt ist: Stelle und die Adresse, auf die er zugreifen wollte
    fault: Mutex<Option<(String, Option<u64>)>>,
    ending: AtomicBool,
    status: AtomicU32,
    pub finished: Event,
}

pub struct Thread {
    pub id: u32,
    _id: Id,
    /// Für `NtWaitForAlertByThreadId`, die Grundlage aller Sperren im Programm.
    pub alert: Event,
    /// Nachrichten für seine Fenster
    pub messages: Arc<desktop::Queue>,
    pub process: Arc<Process>,
    entry: u64,
    argument: u64,
    /// Der ganze Bereich des Stapels. Belegt ist davon nur der obere Teil, er wächst nach unten.
    stack: (u64, u64),
    /// Der Stapel ist übergelaufen, die Reserve gehört jetzt dazu.
    overflowed: AtomicBool,
    /// Unterste belegte Stelle des Stapels
    lowest: AtomicU64,
    /// Adresse des TEB
    pub block: u64,
    /// So oft ist er angehalten. `released` ist genau dann gesetzt, wenn hier 0 steht und `starting` nicht mehr gilt.
    pauses: Mutex<u32>,
    /// Wer ihn anlegt, hat ihn noch nicht losgelassen. Das zählt für sich: Sonst nähme `start` ein Anhalten zurück, das dazwischen kam.
    /// Ändert sich nur mit gesperrtem `pauses`.
    starting: AtomicBool,
    pub released: Event,
    /// Er war schon im Programm, seine Register liegen also oben auf seinem Stapel im Kernel.
    pub entered: AtomicBool,
    /// Register, mit denen er im Programm weitermachen soll, siehe `registers`. `wanted_waits` spart auf jedem Rückweg die Sperre.
    pub wanted: Mutex<Option<Vec<u8>>>,
    pub wanted_waits: AtomicBool,
    /// Eigener Desktop, sonst gilt der des Prozesses
    pub desk: Mutex<Option<Chosen>>,
    pub started: SystemTime,
    /// Wann er endete und wie viel Zeit er bis dahin verbraucht hat, vorher 0
    pub ended: AtomicU64,
    pub runtime: AtomicU64,
    /// Mutexe, die ihm gerade gehören
    pub mutants: Mutex<Vec<Arc<Mutant>>>,
    /// In wessen Namen er gerade handelt, wenn nicht in dem seines Prozesses
    pub acting: Mutex<Option<Arc<Token>>>,
    /// Priorität, zu der er aus dem Hintergrund zurückkehrt. 0: Er ist nicht darin.
    pub resting: AtomicU32,
    /// It asked to make code although its process must not, see `rules::CODE_BY_THREAD`.
    pub makes_code: AtomicBool,
    ending: AtomicBool,
    status: AtomicU32,
    pub finished: Event,
}

/// Was ein Programm zum Start braucht.
pub struct Launch<'a> {
    pub name: &'a str,
    /// Vollständiger Pfad, für Programme sichtbar.
    pub path: &'a str,
    pub file: &'a dyn pe::Source,
    pub arguments: &'a str,
    /// Ordner, in dem es anfängt
    pub directory: &'a str,
    pub token: Arc<Token>,
    /// Liest die Eingabe in diesem Tab der Konsole.
    pub tab: Option<Arc<input::Tab>>,
    /// Teilt sie mit allen, die zusammen gestartet werden.
    pub session: u64,
    /// Statt Tastatur und Bildschirm: daraus lesen, dahinein schreiben, je mit den Rechten dafür
    pub ends: [Option<(Object, u32)>; 3],
    /// Siehe `Process::chosen`
    pub chosen: bool,
    /// Aus welchem Programm heraus
    pub starter: Option<Arc<Program>>,
}

/// Alles, woraus ein Prozess entsteht. Texte ohne 0 am Ende.
pub struct Plan<'a> {
    pub name: &'a str,
    pub path: &'a [u16],
    pub file: &'a dyn pe::Source,
    pub command_line: &'a [u16],
    pub directory: &'a [u16],
    /// Einträge mit je einer 0, danach noch eine
    pub environment: &'a [u16],
    /// Wunsch für das erste Fenster, und nur zum Nachlesen: sein Titel und der genannte Desktop
    pub window: [u32; 9],
    pub title: &'a [u16],
    pub desktop: &'a [u16],
    /// Bytes the starter leaves for it. Programs in the style of Unix tell their copy this way that it is one.
    pub runtime: &'a [u8],
    pub token: Arc<Token>,
    /// Siehe `Program::seat`
    pub seat: u32,
    pub desk: Option<Arc<Desk>>,
    /// Schutzregeln, siehe `rules`
    pub rules: u32,
    pub handles: Handles,
    pub parent: u32,
    /// Von dem, der ihn startet
    pub trace: Option<Link>,
    /// Prioritätsklasse, siehe `nt::system::CLASSES`
    pub priority: (u8, u8),
    /// Eingabe, Ausgabe, Fehlerausgabe. Sie stehen schon in `handles`.
    pub standard: [u64; 3],
    pub session: u64,
    pub tab: Option<Arc<input::Tab>>,
    /// Siehe `Process::chosen`
    pub chosen: bool,
    /// Wer ihn startet
    pub starter: Option<Arc<Program>>,
}

/// Nummer für alle Programme, die sich eine Eingabezeile teilen. Kommt nie wieder vor.
pub fn new_session() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Relaxed)
}

/// Endet ein Prozess so, ist er abgestürzt. Dieselbe Liste wie bei JOB_OBJECT_MSG_ABNORMAL_EXIT_PROCESS
pub fn is_crash(status: Status) -> bool {
    matches!(status.0, 0x8000_0001..=0x8000_0004 | 0xc000_0005 | 0xc000_0006 | 0xc000_001d | 0xc000_0025 | 0xc000_0026
        | 0xc000_008c..=0xc000_0096 | 0xc000_00fd | 0xc000_013a)
}

/// Strg+C: beendet alle Programme, die sich diese Eingabezeile teilen.
pub fn terminate_session(session: u64, status: Status) {
    terminate_where(|thread| thread.process.session == session, status);
}
fn terminate_where(member: impl Fn(&Arc<Thread>) -> bool, status: Status) {
    scheduler::visit_programs(|thread| if member(thread) {
        let process = &thread.process;
        process.stopped.fetch_or(process.status() == Status::PENDING, Relaxed);
        let _ = process.status.compare_exchange(Status::PENDING.0, status.0, Relaxed, Relaxed);
        process.ending.store(true, Relaxed);
    });
    scheduler::interrupt(member);
}

/// Der Benutzer beendet ein Programm, das nicht mehr reagiert.
pub fn terminate_one(id: u32, status: Status) {
    terminate_where(|thread| thread.process.id == id, status);
}
/// Ends every program in this tab.
pub fn terminate_tab(tab: u32, status: Status) {
    terminate_where(|thread| thread.process.tab() == Some(tab), status);
}
/// Strg+C: Wer sich selbst darum kümmert, erfährt davon, alle anderen dieser Gruppe enden.
pub fn interrupt_session(session: u64) {
    let member = |thread: &Arc<Thread>| thread.process.session == session && !thread.process.minds_break.load(Relaxed);
    // Signale erst danach: Hier läuft der Scheduler nicht, deshalb kommt auch der Platz vorher.
    let mut minding: Vec<Arc<Process>> = Vec::with_capacity(64);
    scheduler::visit_programs(|thread| if thread.process.session == session && !member(thread)
        && !minding.iter().any(|other| Arc::ptr_eq(other, &thread.process)) && minding.len() < minding.capacity() {
        minding.push(thread.process.clone());
    });
    // Vor dem Ende der anderen: Wer auf so ein Programm wartet, soll dann schon wissen, warum es endet.
    for process in minding {
        process.tell_break();
    }
    terminate_where(member, Status::CONTROL_C_EXIT);
}

/// Beendet jedes Programm, oder jedes am Schreibtisch dieses Kontos. Liefert, ob noch eines läuft.
pub fn terminate_all(account: Option<u32>, status: Status) -> bool {
    let mut any = false;
    let guard = shield::guard_id();
    scheduler::visit_programs(|thread| {
        let process = &thread.process;
        // Der Virenschutz gehört zu keiner Dienstverwaltung und keinem Schreibtisch.
        if account.is_some_and(|account| process.program.seat != account || guard == Some(process.id)) {
            return;
        }
        process.stopped.fetch_or(process.status() == Status::PENDING, Relaxed);
        let _ = process.status.compare_exchange(Status::PENDING.0, status.0, Relaxed, Relaxed);
        process.ending.store(true, Relaxed);
        any = true;
    });
    scheduler::interrupt(|_| true);
    any
}

impl Process {
    /// Startet ein Programm im Hintergrund.
    #[cfg(feature = "selftest")]
    pub fn start(name: &str, file: &dyn pe::Source, arguments: &str, token: Token)
        -> Result<Arc<Process>, Status> {
        let path = &format!(r"C:\Programme\{name}.exe");
        Self::launch(Launch { name, path, file, arguments, directory: r"C:\Benutzer\Nutzer", token: Arc::new(token),
            tab: None, session: new_session(), ends: [None, None, None], chosen: false, starter: None })
    }

    /// Startet ein Programm für den Benutzer.
    pub fn launch(launch: Launch) -> Result<Arc<Process>, Status> {
        let thread = Self::prepare(launch)?;
        thread.resume();
        Ok(thread.process.clone())
    }
    /// Dasselbe, aber es läuft erst nach `resume` los.
    pub fn prepare(Launch { name, path, file, arguments, directory, token, tab, session, ends, chosen, starter }: Launch) -> Result<Arc<Thread>, Status> {
        check_memory()?;
        let mut handles = Handles::new();
        // Wie bei Windows vererbbar, damit ein gestartetes Programm sie übernehmen kann, auch die der Konsole
        let console = handles.insert(Object::Console(None), FILE_WRITE_DATA | SYNCHRONIZE, true)?;
        let mut give = |(end, access): (Object, u32)| {
            handles.insert(end, access | FILE_READ_ATTRIBUTES | READ_CONTROL | SYNCHRONIZE, true)
        };
        let [from, into, errors] = ends;
        let output = into.map_or(Ok(console), &mut give)?;
        let errors = errors.map_or(Ok(console), &mut give)?;
        let stdin = match from {
            Some(end) => give(end)?,
            None => match &tab {
                Some(tab) => handles.insert(Object::Console(Some(tab.clone())), FILE_READ_DATA | SYNCHRONIZE, true)?,
                None => 0,
            },
        };
        let quote = if name.contains(' ') { "\"" } else { "" };
        let wide = |text: &str| text.encode_utf16().collect::<Vec<_>>();
        let seat = if token.contains(&Sid::service()) { services::SEAT } else { accounts::current().id };
        let thread = Self::create(Plan {
            name,
            path: &wide(path),
            file,
            command_line: &wide(&format!("{quote}{name}{quote} {arguments}")),
            directory: &wide(directory),
            environment: &wide(&accounts::environment(&token, true)),
            window: [0; 9],
            title: &wide(path),
            desktop: &[],
            runtime: &[],
            seat,
            desk: Some(station::first(seat)?),
            rules: 0,
            token,
            handles,
            parent: nt::system::SYSTEM_PROCESS,
            trace: None,
            priority: NORMAL_CLASS,
            standard: [stdin, output, errors],
            session,
            tab: tab.clone(),
            chosen,
            starter,
        })?;
        if let Some(tab) = tab {
            // Vor dem ersten Befehl, sonst sähe ein schnelles Programm das Ende der Eingabe.
            tab.give_to(Some(session));
        }
        Ok(thread)
    }

    /// Legt einen Prozess an. Sein erster Thread läuft erst, wenn `released` gesetzt wird.
    pub fn create(plan: Plan) -> Result<Arc<Thread>, Status> {
        check_memory()?;
        let checked = shield::check(plan.file, Some(&plan.token))?;
        let mut space = Space::new().ok_or(Status::NO_MEMORY)?;
        // Vor dem Laden: Ändert jemand die Datei noch währenddessen, passt sie danach zu keinem mehr.
        // Jeder Prozess hat sein eigenes. Senkt er darin seine Stufe, gilt das nur für ihn.
        let token = Arc::new(plan.token.acting(None));
        let desk = plan.desk.map(|desk| Place::new(desk, &token));
        // Ohne Fenster an der Eingabezeile sieht der Benutzer selbst, wie es ausgeht.
        let has_windows = !pe::is_console(plan.file)?;
        let above = plan.starter.as_ref().and_then(|starter| starter.sight.family.clone());
        // Startet ein Programm mit Fenstern ein anderes, etwa Steam ein Spiel, steht das für sich.
        let starter = plan.starter.filter(|starter| !plan.chosen && starter.sight.shown.load(Relaxed)).map(|starter| starter.path.clone());
        let family = if has_windows && (plan.chosen || starter.is_some() || plan.tab.is_some() && above.is_none()) {
            Some(Arc::new(Family { name: plan.name.into(), first: AtomicU32::new(0), since: SystemTime::now(), chosen: plan.chosen, starter, living: AtomicU32::new(0), settled: AtomicBool::new(false) }))
        } else if plan.chosen { None } else { above };
        let program = Arc::new(Program { file: plan.file.version(), path: plan.path.into(), token: token.clone(), seat: plan.seat,
            sight: Sight { family, ..Sight::default() } });
        // Startet ein Programm sich selbst noch einmal, liegen es und die `ntdll` dort wie beim ersten. Darauf bauen Chrome und
        // Firefox, wenn sie ihre eigenen Hilfsprozesse einsperren. Unter Windows liegt beides bis zum Neustart überall gleich,
        // hier hat sonst jeder seine eigene Stelle, und wer mehr darf als sein Starter, bekommt immer eine neue.
        // Bei einem anderen Programm aus demselben Ordner gilt das nur für die `ntdll`: So startet Firefox `plugin-container.exe`.
        // Nicht im Ordner des Systems, sonst wüsste jedes Programm von dort, wo sie bei dem Dienst liegt, der es gestartet hat.
        let near = scheduler::program().map(|thread| thread.process.clone()).filter(|maker| token.level() <= maker.token.level());
        let same = near.clone().filter(|maker| maker.program.is_same_file(&program));
        let is_apart = plan.file.file().is_none_or(|file| [false, true].iter().any(|&is_32| pe::is_from_system(file, is_32)));
        let near = near.filter(|maker| same.is_some() || !is_apart && maker.program.is_beside(&program));
        let kind = pe::Kind::Program { fixed: plan.rules & rules::RELOCATABLE == 0, base: same.as_ref().map(|maker| maker.base) };
        // All other libraries too: `fork` in Git Bash copies the memory of the starter and only works if everything lies in the same place.
        // Its other programs, such as `ls`, get addresses inside `msys-2.0.dll` from it.
        if let Some(maker) = &near {
            maker.space.lock().iter().for_each(|other| space.place_like(other));
        }
        let image = pe::load(plan.file, &mut space, kind)?;
        checked.holds(plan.file)?;
        let near = near.filter(|maker| maker.block_32.is_some() == image.is_32);
        let library = match image.needs_library {
            true => {
                let path: Vec<u16> = if image.is_32 { LIBRARY_32 } else { LIBRARY }.encode_utf16().collect();
                // Ohne die 32-Bit-Bibliotheken ist es einfach kein Programm, das hier läuft.
                let missing = if image.is_32 { Status::INVALID_IMAGE_FORMAT } else { Status::DLL_NOT_FOUND };
                let file = fat::open(&path).map_err(|_| missing)?;
                let checked = shield::check(&file, Some(&plan.token))?;
                let library = pe::load(&file, &mut space, pe::Kind::First { entry: near.and_then(|maker| maker.library) })?;
                checked.holds(&file)?;
                Some(library)
            }
            false => None,
        };

        let texts = [plan.command_line, plan.path, plan.directory, plan.title, plan.desktop, plan.environment];
        let size = TEXTS + texts.iter().map(|text| 2 * text.len() as u64 + 8).sum::<u64>() + plan.runtime.len() as u64 + 16;
        let size = size.next_multiple_of(PAGE);
        // Dahinter dasselbe noch einmal mit 32 Bit. Die Texte sind dieselben.
        let more = if image.is_32 { 2 * PAGE } else { 0 };
        let block = space.reserve_random(size + more)?;
        space.commit(block, block + size + more, Rights::Write)?;
        let parameters = block + PAGE;
        // Legt einen Text mit 0 ab und liefert die zwei Werte eines UNICODE_STRING.
        let mut at = block + TEXTS;
        let mut place_bytes = |bytes: &[u8]| {
            // Dahinter steht schon eine 0, die Seiten sind neu.
            space.write(at, bytes)?;
            let length = bytes.len() as u64;
            let result = (length & 0xffff | (length + 2 & 0xffff) << 16, at);
            at = (at + length + 2).next_multiple_of(8);
            Ok(result)
        };
        let runtime = place_bytes(plan.runtime)?;
        let mut place = |text: &[u16]| place_bytes(unsafe { core::slice::from_raw_parts(text.as_ptr().cast::<u8>(), size_of_val(text)) });
        let (command_line, path) = (place(plan.command_line)?, place(plan.path)?);
        let (directory, environment) = (place(plan.directory)?, place(plan.environment)?);
        let (title, desktop) = (place(plan.title)?, place(plan.desktop)?);
        for (address, value) in [
            (block + PEB_IMAGE_BASE, image.base),
            (block + PEB_PARAMETERS, parameters),
            (parameters, (size - PAGE) << 32 | size - PAGE),
            (parameters + PARAMETERS_FLAGS, 1), // Zeiger sind fertig umgerechnet
            (parameters + PARAMETERS_STDIN, plan.standard[0]),
            (parameters + PARAMETERS_STDOUT, plan.standard[1]),
            (parameters + PARAMETERS_STDERR, plan.standard[2]),
            (parameters + PARAMETERS_DIRECTORY, directory.0),
            (parameters + PARAMETERS_DIRECTORY + 8, directory.1),
            (parameters + PARAMETERS_IMAGE, path.0),
            (parameters + PARAMETERS_IMAGE + 8, path.1),
            (parameters + PARAMETERS_COMMAND_LINE, command_line.0),
            (parameters + PARAMETERS_COMMAND_LINE + 8, command_line.1),
            (parameters + PARAMETERS_TITLE, title.0),
            (parameters + PARAMETERS_TITLE + 8, title.1),
            (parameters + PARAMETERS_DESKTOP, desktop.0),
            (parameters + PARAMETERS_DESKTOP + 8, desktop.1),
            (parameters + PARAMETERS_RUNTIME, runtime.0),
            (parameters + PARAMETERS_RUNTIME + 8, runtime.1),
            (parameters + PARAMETERS_ENVIRONMENT, environment.1),
            (parameters + PARAMETERS_ENVIRONMENT_SIZE, size_of_val(plan.environment) as u64),
        ] {
            space.write(address, &value.to_le_bytes())?;
        }
        for (i, value) in plan.window.iter().enumerate() {
            space.write(parameters + PARAMETERS_WINDOW + 4 * i as u64, &value.to_le_bytes())?;
        }
        let block_32 = image.is_32.then_some((block + size) as u32);
        if image.is_32 {
            use offset_32::*;
            let (block, parameters) = (block + size, block + size + PAGE);
            let [input, output, errors] = plan.standard;
            for (address, values) in [
                (block + PEB_IMAGE_BASE, &[image.base][..]),
                (block + PEB_PARAMETERS, &[parameters]),
                (parameters, &[PAGE, PAGE, 1]),
                (parameters + PARAMETERS_STDIN, &[input, output, errors]),
                (parameters + PARAMETERS_DIRECTORY, &[directory.0, directory.1]),
                (parameters + PARAMETERS_IMAGE, &[path.0, path.1]),
                (parameters + PARAMETERS_COMMAND_LINE, &[command_line.0, command_line.1]),
                (parameters + PARAMETERS_TITLE, &[title.0, title.1]),
                (parameters + PARAMETERS_DESKTOP, &[desktop.0, desktop.1]),
                (parameters + PARAMETERS_RUNTIME, &[runtime.0, runtime.1]),
                (parameters + PARAMETERS_ENVIRONMENT, &[environment.1]),
                (parameters + PARAMETERS_ENVIRONMENT_SIZE, &[size_of_val(plan.environment) as u64]),
            ] {
                for (i, &value) in values.iter().enumerate() {
                    space.write(address + 4 * i as u64, &(value as u32).to_le_bytes())?;
                }
            }
            for (i, value) in plan.window.iter().enumerate() {
                space.write(parameters + PARAMETERS_WINDOW + 4 * i as u64, &value.to_le_bytes())?;
            }
        }

        let trace = trace::for_program(plan.trace.as_ref(), plan.file, plan.path, plan.command_line, &plan.token);
        let id = Id::new();
        // On Windows the console itself knows whether it understands sequences, so whoever is started in there finds it the same way.
        // `ls` in Git Bash relies on that for its colors.
        let output = scheduler::program().filter(|maker| maker.process.tab.as_ref().zip(plan.tab.as_ref()).is_some_and(|(own, new)| Arc::ptr_eq(own, new)))
            .map_or(nt::console::USUAL_OUTPUT, |maker| maker.process.console[1].load(Relaxed));
        let process = Arc::new(Process {
            id: id.0,
            _id: id,
            name: plan.name.into(),
            token,
            program,
            handles: Mutex::new(plan.handles),
            session: plan.session,
            tab: plan.tab,
            roots: space.roots(),
            usage: space.usage(),
            space: Mutex::new(Some(space)),
            block,
            block_32,
            library: library.as_ref().map(|image| image.entry),
            base: image.base,
            started: SystemTime::now(),
            ended: AtomicU64::new(0),
            parent: plan.parent,
            command_line: (command_line.1, size_of_val(plan.command_line) as u32),
            traffic: Traffic::default(),
            priority: Mutex::new(plan.priority),
            affinity: AtomicU64::new(scheduler::program().map_or(u64::MAX, |thread| thread.process.affinity.load(Relaxed))),
            stack: StackSize { reserve: image.stack, commit: image.stack_commit },
            runtime: AtomicU64::new(0),
            minds_break: AtomicBool::new(false),
            left: AtomicBool::new(false),
            has_windows,
            stopped: AtomicBool::new(false),
            guard: SpinLock::new(None),
            chosen: plan.chosen,
            fault: Mutex::new(None),
            console: [nt::console::USUAL_INPUT, output].map(AtomicU32::new),
            trace: Mutex::new(trace),
            member: Mutex::new(job::Member::default()),
            rules: Rules::new(plan.rules),
            breaks: (AtomicU32::new(0), Event::new(true)),
            touched: Mutex::new(Vec::new()), pass: AtomicU32::new(0), chooses: AtomicU32::new(0),
            place: Mutex::new(desk),
            threads: AtomicU32::new(1),
            ending: AtomicBool::new(false),
            status: AtomicU32::new(Status::PENDING.0),
            finished: Event::new(true),
        });
        // Wie bei Windows bekommt der erste Thread die Adresse des PEB.
        let thread = process.new_thread(image.entry, block_32.map_or(block, u64::from), StackSize { reserve: 0, commit: 0 }, true)?;
        // Ab hier endet er auch wieder, vorher zählte ihn niemand herunter.
        if let Some(family) = &process.program.sight.family {
            family.living.fetch_add(1, Relaxed);
            let _ = family.first.compare_exchange(0, process.id, Relaxed, Relaxed);
        }
        if process.chosen {
            events::run(&process);
        }
        Ok(thread)
    }

    /// Der Desktop, auf dem neue Threads anfangen
    pub fn desk(&self) -> Option<Arc<Desk>> {
        self.place.lock().as_ref().map(|place| place.desk.clone())
    }
    pub fn trace(&self) -> Option<Link> {
        self.trace.lock().clone()
    }

    /// Weiterer Thread in einem laufenden Prozess. Ist er nicht angehalten, läuft er nach `Thread::start` los.
    pub fn add_thread(self: &Arc<Self>, entry: u64, argument: u64, stack: StackSize, suspended: bool)
        -> Result<Arc<Thread>, Status> {
        // Mit 32 Bit muss auch der Einstieg dort liegen. Sonst scheitert erst die Rückkehr ins Programm, und zwar im Kernel.
        let end = if self.block_32.is_some() { 1 << 32 } else { user::END };
        if !(user::START..end).contains(&entry) {
            return Err(Status::INVALID_PARAMETER);
        }
        // Von 0 geht es nicht zurück, dann ist der Adressraum schon weg.
        #[allow(deprecated)] // heißt erst in neuen Rust-Versionen `try_update`
        match self.threads.fetch_update(Relaxed, Relaxed,
            |n| (n > 0 && n < MAX_THREADS).then_some(n + 1)) {
            Ok(_) => {}
            Err(0) => return Err(Status::PROCESS_IS_TERMINATING),
            Err(_) => return Err(Status::TOO_MANY_THREADS),
        }
        self.new_thread(entry, argument, stack, suspended).inspect_err(|&status| self.thread_gone(status))
    }

    fn new_thread(self: &Arc<Self>, entry: u64, argument: u64, stack: StackSize, suspended: bool)
        -> Result<Arc<Thread>, Status> {
        let (size, commit) = match self.library {
            Some(_) => stack.or(self.stack).ok_or(Status::NO_MEMORY)?,
            None => {
                let wanted = match stack.reserve.max(stack.commit) {
                    0 => self.stack.reserve.min(DIRECT_USUAL),
                    wanted => wanted,
                };
                let size = wanted.clamp(*DIRECT_STACK.start(), *DIRECT_STACK.end()).next_multiple_of(PAGE);
                (size + STACK_GUARD + STACK_SPARE, size)
            }
        };
        let id = Id::new();
        let (stack, lowest, block) = {
            let mut space = self.space.lock();
            let space = space.as_mut().ok_or(Status::PROCESS_IS_TERMINATING)?;
            let start = space.reserve_random(size)?;
            let mut build = || {
                let stack = (start, start + size);
                let most = size - STACK_GUARD - STACK_SPARE;
                let lowest = stack.1 - commit.clamp(STACK_STEP, most).next_multiple_of(PAGE).min(most);
                space.commit(lowest, stack.1, Rights::Write)?;
                let size = if self.block_32.is_some() { THREAD_BLOCK + BLOCK_32 } else { THREAD_BLOCK };
                let block = space.reserve_random(size)?;
                let fill = |space: &mut Space| {
                    space.commit(block, block + size, Rights::Write)?;
                    for (offset, value) in [
                        (TEB_STACK_BASE, stack.1),
                        (TEB_STACK_LIMIT, lowest),
                        (TEB_STACK_WHOLE, stack.0),
                        (TEB_SELF, block),
                        (TEB_PROCESS_ID, self.id.into()),
                        (TEB_THREAD_ID, id.0.into()),
                        (TEB_PEB, self.block),
                    ] {
                        space.write(block + offset, &value.to_le_bytes())?;
                    }
                    if let Some(process) = self.block_32 {
                        use offset_32::*;
                        let block = block + BLOCK_32;
                        for (offset, value) in [
                            (TEB_EXCEPTIONS, u64::MAX),
                            (TEB_STACK_BASE, stack.1),
                            (TEB_STACK_LIMIT, lowest),
                            (TEB_STACK_WHOLE, stack.0),
                            (TEB_SELF, block),
                            (TEB_PROCESS_ID, self.id.into()),
                            (TEB_THREAD_ID, id.0.into()),
                            (TEB_PEB, process.into()),
                        ] {
                            space.write(block + offset, &(value as u32).to_le_bytes())?;
                        }
                    }
                    Ok(())
                };
                fill(space).inspect_err(|_| { let _ = space.release(block); })?;
                Ok((stack, lowest, block))
            };
            let built = build();
            built.inspect_err(|_| { let _ = space.release(start); })?
        };
        let thread = Arc::new(Thread {
            id: id.0,
            _id: id,
            alert: Event::new(false),
            messages: Arc::new(desktop::Queue::new()),
            process: self.clone(),
            entry,
            argument,
            stack,
            overflowed: AtomicBool::new(false),
            lowest: AtomicU64::new(lowest),
            block,
            pauses: Mutex::new(suspended.into()),
            starting: AtomicBool::new(!suspended),
            released: Event::new(true),
            entered: AtomicBool::new(false),
            wanted: Mutex::new(None),
            wanted_waits: AtomicBool::new(false),
            desk: Mutex::new(None),
            started: SystemTime::now(),
            ended: AtomicU64::new(0),
            runtime: AtomicU64::new(0),
            mutants: Mutex::new(Vec::new()),
            acting: Mutex::new(None),
            resting: AtomicU32::new(0),
            makes_code: AtomicBool::new(false),
            ending: AtomicBool::new(false),
            status: AtomicU32::new(Status::PENDING.0),
            finished: Event::new(true),
        });
        if let Err(status) = scheduler::spawn_program(thread.clone(), self.priority.lock().1) {
            thread.free_memory();
            return Err(status);
        }
        Ok(thread)
    }

    pub fn priority(&self) -> (u8, u8) {
        *self.priority.lock()
    }
    /// Neue Prioritätsklasse. Schreibt sie ein Job vor, bleibt es wie bei Windows ohne Wirkung.
    pub fn set_priority(self: &Arc<Self>, new: (u8, u8)) {
        if !job::fixes_priority(self) {
            self.apply_priority(new);
        }
    }
    /// Die Threads behalten ihren Abstand zueinander.
    pub fn apply_priority(self: &Arc<Self>, new: (u8, u8)) {
        let mut priority = self.priority.lock();
        let old = core::mem::replace(&mut *priority, new);
        for (thread, seen) in scheduler::seen().into_iter().filter(|(thread, _)| Arc::ptr_eq(&thread.process, self)) {
            let (least, most) = if new.1 >= REALTIME { (REALTIME, 31) } else { (1, REALTIME - 1) };
            let base = i32::from(seen.base) + i32::from(new.1) - i32::from(old.1);
            scheduler::set_priority(&thread, base.clamp(least.into(), most.into()) as u8);
        }
    }

    /// Nummer seines Tabs der Konsole
    pub fn tab(&self) -> Option<u32> {
        self.tab.as_ref().map(|tab| tab.number)
    }
    pub fn roots(&self) -> Roots {
        self.roots
    }

    /// Soll er schon enden?
    pub fn is_ending(&self) -> bool {
        self.ending.load(Relaxed)
    }
    /// `PENDING`, solange er läuft.
    pub fn status(&self) -> Status {
        Status(self.status.load(Relaxed))
    }

    /// Beendet alle Threads. Kehrt sofort zurück, `finished` meldet den Vollzug.
    pub fn terminate(self: &Arc<Self>, status: Status) {
        if scheduler::program().is_none_or(|own| !Arc::ptr_eq(&own.process, self)) {
            self.stopped.fetch_or(self.status() == Status::PENDING, Relaxed);
        }
        // Der erste Status gilt. Er steht fest, bevor irgendein Thread das Ende bemerkt.
        let _ = self.status.compare_exchange(Status::PENDING.0, status.0, Relaxed, Relaxed);
        self.ending.store(true, Relaxed);
        scheduler::interrupt(|thread| Arc::ptr_eq(&thread.process, self));
    }

    /// Ein Thread ist fertig. Der letzte räumt den Prozess auf.
    /// Wartet auf das nächste Strg+C nach dem `seen`-ten und liefert, wie viele es jetzt sind.
    /// Strg+C, oder für die Dienstverwaltung: Der PC geht aus.
    pub fn tell_break(&self) {
        self.breaks.0.fetch_add(1, Relaxed);
        self.breaks.1.signal();
    }
    pub fn wait_break(&self, seen: u32, deadline: u64) -> u32 {
        self.minds_break.store(true, Relaxed);
        let turn = self.breaks.1.turn();
        if self.breaks.0.load(Relaxed) == seen {
            self.breaks.1.wait_change(turn, deadline);
        }
        self.breaks.0.load(Relaxed)
    }

    fn thread_gone(&self, status: Status) {
        if self.threads.fetch_sub(1, Relaxed) != 1 {
            return;
        }
        let handles = self.handles.lock().close();
        drop(handles);
        firewall::forget(self.id);
        crate::hearing::forget(self.id);
        pipe::process_ended(self.id);
        desktop::mode::ended(self.id);
        input::gone(self);
        desktop::escape::ended(self);
        pseudo::left(self);
        let place = self.place.lock().take();
        drop(place);
        let space = self.space.lock().take();
        drop(space);
        let trace = self.trace.lock().take();
        drop(trace);
        // Ohne ausdrückliches Ende bestimmt der letzte Thread das Ergebnis.
        let _ = self.status.compare_exchange(Status::PENDING.0, status.0, Relaxed, Relaxed);
        job::left(self);
        agents::ended(self);
        if !job::dies_quietly(self) {
            let fault = self.fault.lock().take();
            // Im Protokoll des Systems steht es auch, wenn niemand die Ausgabe des Programms liest.
            if desktop::notice::is_crash(self.status()) {
                let words = fault.as_ref().map_or("", |fault| &fault.0);
                crate::println!("{} abgestürzt: {} (0x{:08x}) {words}", self.name, self.status().text(), self.status().0);
            }
            events::ended(self, self.chosen, self.block_32.is_some(), fault);
        }
        // Wer an der Eingabezeile läuft, dessen Ende steht schon dort.
        let tells = !input::is_reading(self) && !job::dies_quietly(self);
        let crashed = tells && desktop::notice::is_crash(self.status());
        let surprise = self.surprise(crashed).filter(|_| tells && !crashed);
        let reason = match &surprise {
            _ if crashed => Some("Das Programm ist abgestürzt."),
            Some((_, Status::SUCCESS, _)) => Some("Das Programm hat sich gleich wieder beendet."),
            Some(_) => Some("Das Programm hat sich mit einem Fehler beendet."),
            None => None,
        };
        // Steht es schon über seinem Symbol, springt nicht auch noch eine Meldung auf. In der Liste steht sie trotzdem.
        let seen = desktop::launch::ended(self.id, reason);
        if crashed {
            desktop::notice::ended(&self.name, self.status(), self.program.seat, seen);
        } else if let Some((name, status, shown)) = surprise {
            crate::println!("{name} hat sich selbst beendet: Ergebnis {} (0x{:08x}), {}", status.0, status.0, if shown { "das Fenster war offen" } else { "ein Fenster gab es nicht" });
            desktop::notice::unseen(&name, status, self.program.seat, shown, seen);
        }
        self.ended.store(SystemTime::now().0, Relaxed);
        self.finished.signal();
    }
}

impl Process {
    /// Eine Stelle im Code, so wie man sie weitergeben kann: `user32.dll+0x1f2c`
    fn name_place(&self, rip: u64) -> String {
        let found = self.space.lock().as_ref().and_then(|space| space.image_at(rip));
        let Some((start, path)) = found else { return format!("0x{rip:x}") };
        let path = path.map_or_else(|| self.name.to_string(), |path| String::from_utf16_lossy(&path));
        format!("{}+0x{:x}", path.rsplit(['\\', '/']).next().unwrap_or(&path), rip - start)
    }
    /// Die erste Meldung zählt, was danach kommt, ist nur die Folge. `place` liegt irgendwo in der Bibliothek, die sie schreibt.
    /// Mit 0 geht das Programm nicht daran zu Ende, dann steht sie nur im Protokoll.
    pub fn say_last(&self, words: &str, place: u64) {
        if place == 0 {
            return crate::println!("{}: {}", self.name, desktop::notice::plain(words));
        }
        let words = format!("{}: {words}", self.name_place(place));
        self.fault.lock().get_or_insert_with(|| (desktop::notice::plain(&words), None));
    }
    /// Kein Programm verschwindet still. Hat der Benutzer es nicht selbst beendet und merkt sonst nichts davon, kommt hier sein Name,
    /// das Ergebnis, und ob ein Fenster zu sehen war. Gerufen wird es für jeden genau einmal, denn es zählt auch mit, wer noch läuft.
    fn surprise(&self, crashed: bool) -> Option<(Box<str>, Status, bool)> {
        const SOON: u64 = 100_000_000; // 10 s
        const JUST: u64 = 300_000_000; // 30 s
        let (sight, now, status) = (&self.program.sight, SystemTime::now().0, self.status());
        let family = sight.family.as_ref();
        let last = family.is_some_and(|family| family.living.fetch_sub(1, Relaxed) == 1);
        let wanted = self.stopped.load(Relaxed) || status == Status::CONTROL_C_EXIT;
        let failed = !wanted && !crashed && status != Status::SUCCESS && self.has_windows;
        if sight.shown.load(Relaxed) {
            // Wer eben noch etwas angeklickt hat, hat es wohl selbst geschlossen. Manche melden auch dann ein Ergebnis.
            let quiet = now.saturating_sub(sight.touched.load(Relaxed)) > JUST;
            return (failed && quiet).then(|| (self.name.clone(), status, true));
        }
        let family = family?;
        let is_first = family.first.load(Relaxed) == self.id;
        if wanted && is_first || crashed {
            family.settled.store(true, Relaxed);
        }
        if failed && is_first && !family.settled.swap(true, Relaxed) {
            // Mit seinen eigenen Helfern kommt ein Programm selbst zurecht, viele enden immer mit einem Ergebnis.
            if family.starter.as_ref().is_some_and(|starter| is_same_maker(starter, &self.program.path)) {
                return None;
            }
            return Some((self.name.clone(), status, false));
        }
        // Läuft dasselbe Programm schon, hat es den Auftrag wohl dorthin weitergegeben.
        scheduler::visit_programs(|thread| {
            let other = &thread.process.program;
            let related = other.sight.family.as_ref().is_some_and(|other| Arc::ptr_eq(other, family));
            if !related && thread.process.id != self.id && other.is_same_file(&self.program) {
                family.settled.store(true, Relaxed);
            }
        });
        let soon = now.saturating_sub(family.since.0) <= SOON;
        (last && family.chosen && soon && !family.settled.swap(true, Relaxed)).then(|| (family.name.clone(), Status::SUCCESS, false))
    }
    /// Wer ihn öffnen darf: ab Werk der Benutzer, seine Administratoren, das System und der Container darin
    pub fn guard(&self) -> Arc<Descriptor> {
        let own = self.guard.lock().clone();
        own.unwrap_or_else(|| {
            let token = &self.token;
            let who = [Some(token.user.clone()), token.is_admin().then(Sid::admins), Some(Sid::system()), token.container.as_ref().map(|container| container.sid.clone())];
            Arc::new(Descriptor::mixed(token.user.clone(), who.into_iter().flatten().map(|sid| (0, nt::access::PROCESS_ALL, sid))))
        })
    }
    /// Übernimmt die Zugriffsliste aus dem SECURITY_DESCRIPTOR eines Programms.
    pub fn set_guard(&self, descriptor: u64) -> Result<(), Status> {
        fn map(mask: u32) -> u32 {
            [(nt::access::GENERIC_ALL, nt::access::PROCESS_ALL), (nt::access::GENERIC_READ, 0x2_0410), (nt::access::GENERIC_WRITE, 0x2_0bea), (nt::access::GENERIC_EXECUTE, 0x12_1001)].into_iter()
                .filter(|&(general, _)| mask & general != 0).fold(mask & nt::access::PROCESS_ALL, |mapped, (_, own)| mapped | own)
        }
        let new = security::read_descriptor_for(descriptor, map)?;
        let mut rights = Descriptor::clone(&self.guard());
        rights.replace(nt::DACL_SECURITY_INFORMATION, &new)?;
        rights.check()?;
        let _old = self.guard.lock().replace(Arc::new(rights));
        Ok(())
    }
    /// Was `who` nach einer geänderten Liste darf. Ohne eine spricht nichts dagegen, und Administratoren hält sie nicht auf.
    pub fn openable(&self, who: &Token) -> u32 {
        const LOOK: u32 = 0x2_1400;
        let own = self.guard.lock().clone().filter(|_| !who.is_admin());
        own.map_or(u32::MAX, |rights| rights.allowed_of(who, self.token.level(), LOOK, LOOK, nt::access::PROCESS_ALL))
    }
}

impl Thread {
    /// May it make memory executable that is not from a library?
    pub fn may_make_code(&self) -> bool {
        use crate::rules::{CODE, CODE_BY_THREAD};
        !self.process.rules.has(CODE) || self.process.rules.has(CODE_BY_THREAD) && self.makes_code.load(Relaxed)
    }
    /// Der TEB, den 32-Bit-Code über `fs` erreicht
    pub fn block_32(&self) -> Option<u32> {
        self.process.block_32.map(|_| (self.block + BLOCK_32) as u32)
    }

    /// Wo seine Fenster aufgehen, und ob er dort welche öffnen darf
    pub fn desk(&self) -> Option<(Arc<Desk>, bool)> {
        let chosen = self.desk.lock().clone();
        chosen.map(|chosen| (chosen.desk, chosen.may_open)).or_else(|| Some((self.process.desk()?, true)))
    }

    /// `PENDING`, solange er läuft.
    pub fn status(&self) -> Status {
        Status(self.status.load(Relaxed))
    }

    /// Muss dieser Thread aufhören, statt ins Programm zurückzukehren?
    pub fn is_ending(&self) -> bool {
        self.ending.load(Relaxed) || self.process.ending.load(Relaxed)
    }

    /// Hält ihn an, sobald er ins Programm zurückkehren will. Was er im Kernel angefangen hat, macht er vorher fertig,
    /// er hält also nie eine Sperre des Kernels fest. Liefert, wie oft er schon angehalten war.
    pub fn pause(&self) -> Result<u32, Status> {
        const MOST: u32 = 127;
        let mut pauses = self.pauses.lock();
        if self.is_ending() {
            return Err(Status::THREAD_IS_TERMINATING);
        }
        if *pauses >= MOST {
            return Err(Status::SUSPEND_COUNT_EXCEEDED);
        }
        self.released.reset();
        *pauses += 1;
        scheduler::nudge(|thread| core::ptr::eq(&**thread, self));
        Ok(*pauses - 1)
    }
    pub fn is_paused(&self) -> bool {
        let pauses = self.pauses.lock();
        *pauses > 0 || self.starting.load(Relaxed)
    }
    /// Nimmt ein Anhalten zurück und liefert, wie viele es vorher waren.
    pub fn resume(&self) -> u32 {
        let mut pauses = self.pauses.lock();
        let before = *pauses;
        *pauses = before.saturating_sub(1);
        if before == 1 && !self.starting.load(Relaxed) {
            self.released.signal();
        }
        before
    }
    /// Lässt ihn zum ersten Mal los, wenn er nicht angehalten angelegt wurde.
    pub fn start(&self) {
        let pauses = self.pauses.lock();
        if self.starting.swap(false, Relaxed) && *pauses == 0 {
            self.released.signal();
        }
    }

    pub fn terminate(self: &Arc<Self>, status: Status) {
        let _ = self.status.compare_exchange(Status::PENDING.0, status.0, Relaxed, Relaxed);
        self.ending.store(true, Relaxed);
        scheduler::interrupt(|thread| Arc::ptr_eq(thread, self));
    }

    /// Beendet alle anderen Threads dieses Prozesses.
    pub fn terminate_others(self: &Arc<Self>, status: Status) {
        let other = |thread: &Arc<Self>| Arc::ptr_eq(&thread.process, &self.process)
            && !Arc::ptr_eq(thread, self);
        scheduler::visit_programs(|thread| if other(thread) {
            let _ = thread.status.compare_exchange(Status::PENDING.0, status.0, Relaxed, Relaxed);
            thread.ending.store(true, Relaxed);
        });
        scheduler::interrupt(other);
    }

    /// Bis hier darf der Stapel wachsen, darunter liegt die Reserve für einen Überlauf.
    fn floor(&self, space: &Space) -> u64 {
        (self.stack.0 + STACK_GUARD + STACK_SPARE + self.guaranteed(space)).min(self.stack.1 - STACK_STEP)
    }
    /// What `SetThreadStackGuarantee` asked for, in whole pages
    fn guaranteed(&self, space: &Space) -> u64 {
        let mut wanted = [0; 4];
        let place = self.block + if self.process.block_32.is_some() { BLOCK_32 + offset_32::TEB_STACK_GUARANTEE } else { TEB_STACK_GUARANTEE };
        let _ = space.read(place, &mut wanted);
        u64::from(u32::from_le_bytes(wanted)).min(MOST_GUARANTEED).next_multiple_of(PAGE)
    }
    /// Ein Zugriff direkt unter dem belegten Teil des Stapels macht ihn größer. Weiter unten geht das wie bei Windows nur, wenn der
    /// Kernel selbst dorthin schreibt (`far`). `false`, wenn es nicht am Stapel liegt oder er schon so groß ist wie erlaubt.
    fn grow(&self, space: &mut Space, address: u64, far: bool) -> bool {
        let (page, lowest) = (address & !(PAGE - 1), self.lowest.load(Relaxed));
        if !(self.stack.0..self.stack.1).contains(&page) || self.overflowed.load(Relaxed) {
            return false;
        }
        if page >= lowest {
            // Hat das Programm hier selbst etwas freigegeben, bleibt es dabei.
            return false;
        }
        let floor = self.floor(space);
        if page < floor || !far && page + PAGE < lowest {
            return false;
        }
        let start = page.min(lowest.saturating_sub(STACK_STEP)).max(floor);
        if space.commit(start, lowest, Rights::Write).is_err() {
            return false;
        }
        self.lowest.store(start, Relaxed);
        self.note_lowest(space).is_ok()
    }
    /// Heißt ein Zugriff hier, dass der Stapel nicht mehr reicht?
    fn in_guard(&self, address: u64) -> bool {
        let lowest = self.lowest.load(Relaxed);
        if !(self.stack.0..lowest).contains(&address) {
            return false;
        }
        // Direkt darunter hätte er wachsen können, wenn noch Speicher da gewesen wäre.
        address + PAGE >= lowest || self.process.space.lock().as_ref().is_some_and(|space| address < self.floor(space))
    }
    /// Der Stapel ist gerade zum ersten Mal übergelaufen: Gibt die Reserve frei.
    fn overflow(&self) -> Result<(), Status> {
        if self.overflowed.load(Relaxed) {
            return Err(Status::STACK_OVERFLOW);
        }
        let mut space = self.process.space.lock();
        let space = space.as_mut().ok_or(Status::PROCESS_IS_TERMINATING)?;
        let start = self.stack.0 + STACK_GUARD;
        space.commit(start, self.lowest.load(Relaxed), Rights::Write)?;
        self.lowest.store(start, Relaxed);
        self.overflowed.store(true, Relaxed);
        self.note_lowest(space)
    }
    /// Das Programm hat sich erholt und möchte beim nächsten Überlauf wieder gewarnt werden. `start` ist die Seite, die es dafür
    /// sperren will. Liefert `false`, wenn die nichts damit zu tun hat.
    pub fn recover(&self, space: &mut Space, start: u64) -> Result<bool, Status> {
        if !(self.stack.0..=self.lowest.load(Relaxed)).contains(&start) {
            return Ok(false);
        }
        if self.overflowed.swap(false, Relaxed) {
            let floor = self.floor(space);
            space.decommit(self.stack.0 + STACK_GUARD, floor);
            self.lowest.store(floor, Relaxed);
            self.note_lowest(space)?;
        }
        Ok(true)
    }
    /// Where it was told to begin
    pub fn begins_at(&self) -> u64 {
        self.entry
    }
    fn note_lowest(&self, space: &mut Space) -> Result<(), Status> {
        self.note_limit(space, self.lowest.load(Relaxed))
    }
    fn note_limit(&self, space: &mut Space, lowest: u64) -> Result<(), Status> {
        space.write(self.block + TEB_STACK_LIMIT, &lowest.to_le_bytes())?;
        match self.process.block_32 {
            Some(_) => space.write(self.block + BLOCK_32 + offset_32::TEB_STACK_LIMIT, &(lowest as u32).to_le_bytes()),
            None => Ok(()),
        }
    }
    /// Where the program says its stack is: the lowest address it may ever reach, and the end
    fn told_stack(&self, space: &Space) -> Result<(u64, u64), Status> {
        let read = |place: u64, length: usize| {
            let mut value = [0; 8];
            space.read(self.block + place, &mut value[..length]).map(|()| u64::from_le_bytes(value))
        };
        Ok(match self.process.block_32 {
            Some(_) => (read(BLOCK_32 + offset_32::TEB_STACK_WHOLE, 4)?, read(BLOCK_32 + offset_32::TEB_STACK_BASE, 4)?),
            None => (read(TEB_STACK_WHOLE, 8)?, read(TEB_STACK_BASE, 8)?),
        })
    }
    /// The first access to a page with `PAGE_GUARD` opens it. Usually the program hears of it. But if it has moved to a stack of its
    /// own, as Git Bash does, that stack grows: the next pages below become guards, one and
    /// what `SetThreadStackGuarantee` wants. Measured on real Windows, see `depth.rs`. `false` if this is no such page.
    fn warn(&self, space: &mut Space, address: u64) -> Result<bool, Status> {
        let page = address & !(PAGE - 1);
        if !space.is_guard(page) {
            return Ok(false);
        }
        space.protect(page, page + PAGE, Rights::Write)?;
        let (whole, end) = self.told_stack(space)?;
        // Our own stack grows without such pages, see `grow`.
        if !(whole..end).contains(&page) || (self.stack.0..self.stack.1).contains(&page) {
            return Err(Status::GUARD_PAGE_VIOLATION);
        }
        // The lowest page is never used.
        let last = whole.next_multiple_of(PAGE) + PAGE;
        let least = if self.process.block_32.is_some() { PAGE } else { 2 * PAGE };
        let next = page.saturating_sub(PAGE + self.guaranteed(space).max(least));
        if next >= last && space.commit(next, page, Rights::Guard).is_ok() {
            self.note_limit(space, page)?;
            return Ok(true);
        }
        // Full. What is left is for whoever handles that.
        let lowest = if last < page && space.commit(last, page, Rights::Write).is_ok() { last } else { page };
        self.note_limit(space, lowest)?;
        Err(Status::STACK_OVERFLOW)
    }

    fn free_memory(&self) {
        if let Some(space) = self.process.space.lock().as_mut() {
            let _ = space.release(self.stack.0);
            let _ = space.release(self.block);
        }
    }
}

/// Prozess, dessen Programm gerade den Kernel aufgerufen hat.
pub fn current() -> Arc<Thread> {
    scheduler::program().expect("Kernel-Thread hat kein Programm")
}

/// Letzter Halt vor jeder Rückkehr ins Programm. Danach bleiben Interrupts aus. `frame` fehlt, wenn er zum ersten Mal hineingeht.
pub fn before_return(mut frame: Option<&mut Frame>) {
    loop {
        unsafe { asm!("cli", options(nostack)) };
        match scheduler::program_way() {
            scheduler::Way::Back => {
                let Some(frame) = &mut frame else { return };
                let thread = current();
                if !thread.wanted_waits.load(Relaxed) {
                    return;
                }
                unsafe { asm!("sti", options(nostack)) };
                registers::apply(&thread, frame);
            }
            scheduler::Way::End => exit(),
            // Endet auch, wenn er währenddessen beendet wird.
            scheduler::Way::Wait => { current().released.wait_program(scheduler::FOREVER); }
        };
    }
}

/// Erster Schritt eines neuen Threads ins Programm.
pub fn enter() -> ! {
    // 32-Bit-Code sucht seine Angaben auf dem Stapel. Schreiben kann warten, geht also nur, solange Interrupts an sind.
    let is_32 = current().process.block_32.is_some();
    if is_32 {
        let thread = current();
        let arguments = match thread.process.library {
            Some(_) => [0, thread.entry as u32, thread.argument as u32, 0],
            None => [0, thread.argument as u32, 0, 0],
        };
        if let Err(status) = user::write(thread.stack.1 - 0x20, arguments) {
            thread.terminate(status);
        }
    }
    before_return(None);
    let (entry, stack, arguments) = {
        let thread = current();
        thread.entered.store(true, Release);
        let (entry, arguments) = match thread.process.library {
            // Die `ntdll` bekommt beides und ruft den Einsprung selbst auf.
            Some(library) => (library, [thread.entry, thread.argument, 0]),
            None => (thread.entry, [thread.argument, 0, 0]),
        };
        (entry, thread.stack.1, arguments)
    };
    // Platz für die Parameter, die der Aufgerufene laut Windows-Konvention ablegen darf,
    // und eine Rücksprungadresse 0.
    unsafe { interrupts::start_user(entry, stack - if is_32 { 0x20 } else { 0x28 }, if is_32 { [0; 3] } else { arguments }, is_32) }
}

fn exit() -> ! {
    unsafe { asm!("sti", options(nostack)) };
    {
        let thread = current();
        let process = &thread.process;
        network::requests::thread_ended(thread.id);
        pipe::thread_ended(thread.id);
        thread.free_memory();
        desktop::thread_gone(thread.id);
        let desk = thread.desk.lock().take();
        drop(desk);
        let mutants = core::mem::take(&mut *thread.mutants.lock());
        mutants.iter().for_each(|mutant| mutant.abandon());
        // Ab hier braucht dieser Thread die Tabellen des Prozesses nicht mehr.
        scheduler::leave_program();
        let used = scheduler::own_runtime();
        thread.runtime.store(used, Relaxed);
        thread.ended.store(SystemTime::now().0, Relaxed);
        process.runtime.fetch_add(used, Relaxed);
        process.thread_gone(Status(thread.status.load(Relaxed)));
        thread.finished.signal();
    }
    scheduler::exit()
}

/// Holt die fehlende Seite einer eingeblendeten Datei, siehe `Space::load`.
pub fn load(address: u64, write: bool) -> Result<bool, Status> {
    load_with(address, write, false)
}
/// `far`: Der Kernel selbst greift zu, dann darf der Stapel auch um mehr als eine Seite wachsen.
fn load_with(address: u64, write: bool, far: bool) -> Result<bool, Status> {
    let thread = current();
    let result = thread.process.space.lock().as_mut().map_or(Ok(false), |space| {
        if thread.grow(space, address, far) || thread.warn(space, address)? {
            return Ok(true);
        }
        space.load(address, write)
    });
    if shared::meets(address, address + 1) && result == Ok(true) {
        scheduler::look_again(); // Ab jetzt muss die Uhr darin gehen.
    }
    result
}
/// Das Programm darf auf dieser Seite schreiben und ausführen, aber nicht zugleich: Hat ein Zugriff an `instruction` gerade das Falsche
/// vorgefunden, schaltet das um. Ein Befehl, der in seine eigene Seite schreibt, käme so nie voran, er bleibt verboten.
pub fn turn(address: u64, instruction: u64, write: bool) -> bool {
    let thread = current();
    let process = &thread.process;
    // Mit der Regel „kein neuer Code“ wird nichts mehr ausführbar, was einmal beschreibbar war.
    if if write { address / PAGE == instruction / PAGE } else { !thread.may_make_code() } {
        return false;
    }
    let mut space = process.space.lock();
    space.as_mut().is_some_and(|space| space.turn(address, write))
}
/// Dasselbe mitten in einem Systemaufruf. `always`: auch, wenn der Thread einen `Mutex` hält
pub fn fetch(address: u64, write: bool, always: bool) -> Result<bool, Status> {
    let flags: u64;
    unsafe { asm!("pushfq", "pop {}", out(reg) flags) };
    if flags & 0x200 == 0 || sync::held() != 0 || !always && !scheduler::holds_nothing() {
        return Ok(false);
    }
    match load_with(address, write, true) {
        Err(status) if !matches!(status, Status::PROCESS_IS_TERMINATING | Status::GUARD_PAGE_VIOLATION | Status::STACK_OVERFLOW) => Err(Status::IN_PAGE_ERROR),
        result => result,
    }
}

/// Meldet einem Windows-Programm eine Ausnahme, damit es sie selbst behandeln kann: Zustand
/// und Beschreibung kommen auf seinen Stapel, weiter geht es am Einstieg der `ntdll`.
/// Liefert `false`, wenn das nicht geht. `cause` ist bei `IN_PAGE_ERROR`, warum die Datei nicht zu lesen war.
pub fn report(mut status: Status, frame: &mut Frame, address: u64, cause: Status) -> bool {
    // Die Register gehören noch dem Programm, der Kernel benutzt sie nicht.
    let mut float = cpu::FloatState::new();
    float.save();
    unsafe { asm!("sti", options(nostack)) };
    let thread = current();
    let Some(library) = thread.process.library else { return false };
    let is_page_fault = frame.vector == PAGE_FAULT;
    if frame.vector == FAST_FAIL as u64 {
        return false; // auch unter Windows endgültig
    }
    if is_page_fault && thread.in_guard(address) {
        if thread.overflow().is_err() {
            return false;
        }
        status = Status::STACK_OVERFLOW;
    }
    // Wie Windows auf den Haltepunkt selbst zeigen, nicht dahinter.
    let rip = frame.rip - u64::from(frame.vector == BREAKPOINT as u64);
    if thread.process.block_32.is_some() {
        // Im 64-Bit-Modus ist so ein Programm nur für die Aufrufe selbst. Geht dabei etwas schief, kann es das nicht behandeln.
        return frame.is_32() && report_32(status, frame, address, cause, &float, rip as u32, library);
    }

    let extra = if cpu::has_wide() { nt::WIDE_ROOM as u64 } else { 0 };
    let mut state = registers::describe(frame, &float, rip);
    if extra != 0 {
        state[context::FLAGS..context::FLAGS + 4].copy_from_slice(&(context::FULL | nt::CONTEXT_WIDE).to_le_bytes());
    }

    let mut record = [0u64; EXCEPTION_RECORD_SIZE / 8];
    record[0] = status.0.into();
    record[2] = rip;
    if is_page_fault || status == Status::ACCESS_VIOLATION {
        let kind = match frame.error {
            _ if !is_page_fault => 0,
            error if error & 16 != 0 => 8, // ausführen
            error => error >> 1 & 1,       // schreiben oder lesen
        };
        record[3..6].copy_from_slice(&[2, kind, if is_page_fault { address } else { u64::MAX }]);
        if status == Status::IN_PAGE_ERROR {
            (record[3], record[6]) = (3, cause.0.into());
        }
    }

    // Von unten: Platz für Parameter, Zustand, obere Hälften der Register, Beschreibung. Ausgerichtet wie nach `call`.
    let size = (0x40 + context::SIZE + EXCEPTION_RECORD_SIZE) as u64 + extra;
    let Some(base) = frame.rsp.checked_sub(size + 16) else { return false };
    let base = base & !15;
    let (state_at, record_at) = (base + 0x40, base + 0x40 + context::SIZE as u64 + extra);
    if user::write_bytes(state_at, &state).is_err() || user::write(record_at, record).is_err()
        || extra != 0 && write_wide(state_at, context::SIZE, &float).is_err() {
        return false;
    }
    frame.leave_32();
    frame.rip = library;
    frame.rsp = base + 8;
    (frame.rcx, frame.rdx, frame.r8) = (record_at, state_at, 1);
    // Einzelschritt, Richtung und Ausrichtungsprüfung sollen dort nicht weiterwirken.
    frame.flags &= !0x4_0500;
    true
}

/// Legt die oberen Hälften der AVX-Register hinter den Zustand, wie es Windows tut: erst, wo was liegt (CONTEXT_EX), dann der Teil,
/// den `xsave` hinter das alte Format schreibt.
fn write_wide(state: u64, size: usize, float: &cpu::FloatState) -> Result<(), Status> {
    let about = state + size as u64;
    let at = nt::wide_place(about);
    let (back, size) = ((size as u32).wrapping_neg(), size as u32);
    let whole = (at - state) as u32 + nt::WIDE_SIZE as u32;
    user::write(about, [back, whole, back, size, (at - about) as u32, nt::WIDE_SIZE as u32])?;
    user::write_bytes(at, &float.0[cpu::WIDE_AT..])
}

/// Dasselbe für ein 32-Bit-Programm. Alle Angaben kommen auf den Stapel.
fn report_32(status: Status, frame: &mut Frame, address: u64, cause: Status, float: &cpu::FloatState, eip: u32, library: u64) -> bool {
    const HEAD: u64 = 0x20;
    let extra = if cpu::has_wide() { nt::WIDE_ROOM as u64 } else { 0 };
    let mut state = registers::describe_32(frame, float, eip);
    if extra != 0 {
        state[..4].copy_from_slice(&(context_32::FULL | nt::CONTEXT_WIDE).to_le_bytes());
    }

    let mut record = [0u32; EXCEPTION_RECORD_SIZE_32 / 4];
    (record[0], record[3]) = (status.0, eip);
    let is_page_fault = frame.vector == PAGE_FAULT;
    if is_page_fault || status == Status::ACCESS_VIOLATION {
        let kind = match frame.error as u32 {
            _ if !is_page_fault => 0,
            error if error & 16 != 0 => 8,
            error => error >> 1 & 1,
        };
        record[4..7].copy_from_slice(&[2, kind, if is_page_fault { address as u32 } else { u32::MAX }]);
        if status == Status::IN_PAGE_ERROR {
            (record[4], record[7]) = (3, cause.0);
        }
    }

    // Von unten: Rücksprung und Parameter, Beschreibung, Zustand
    let size = HEAD + (EXCEPTION_RECORD_SIZE_32 + context_32::SIZE) as u64 + extra;
    let Some(base) = (frame.rsp & 0xffff_ffff).checked_sub(size).map(|base| base & !15) else { return false };
    let (record_at, state_at) = (base + HEAD, base + HEAD + EXCEPTION_RECORD_SIZE_32 as u64);
    if user::write(base, [0, record_at as u32, state_at as u32, 1]).is_err() || user::write(record_at, record).is_err()
        || user::write_bytes(state_at, &state).is_err() || extra != 0 && write_wide(state_at, context_32::SIZE, float).is_err() {
        return false;
    }
    (frame.rip, frame.rsp) = (library, base);
    frame.flags &= !0x4_0500;
    true
}

/// Das Programm hat etwas Verbotenes getan. Nur dieser Prozess endet, das System läuft
/// weiter.
pub fn crashed(status: Status, frame: &Frame, address: u64) {
    unsafe { asm!("sti", options(nostack)) };
    end_with(status, frame.rip, (frame.vector == PAGE_FAULT).then_some(address));
}

/// Meldet einen unbehandelten Fehler und beendet den Prozess.
pub fn end_with(status: Status, rip: u64, address: Option<u64>) {
    let thread = current();
    let status = if address.is_some_and(|address| thread.in_guard(address)) {
        Status::STACK_OVERFLOW
    } else {
        status
    };
    let process = &thread.process;
    crate::console::print_in(process.tab(), format_args!("{} ({}) abgestürzt: {} (0x{:08x}), Stelle {rip:x}{}\n", process.name, process.id,
        status.text(), status.0, Target(address)));
    let place = process.name_place(rip);
    process.fault.lock().get_or_insert((place, address));
    process.terminate(status);
}

struct Target(Option<u64>);
impl core::fmt::Display for Target {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        self.0.map_or(Ok(()), |address| write!(f, ", Adresse {address:x}"))
    }
}

/// Reicht der Speicher, um im Auftrag eines Programms etwas im Kernel anzulegen?
/// Kernel-Heap und Kernel-Stapel dürfen nie an die Reserve gehen.
pub fn check_memory() -> Result<(), Status> {
    check_room(0)
}
/// Dasselbe, wenn `bytes` am Stück gebraucht werden.
pub fn check_room(bytes: usize) -> Result<(), Status> {
    // Rechnet ein Programm ununterbrochen, kommt der Leerlauf nicht zum Aufräumen.
    scheduler::clean_up();
    // Der Heap rundet auf die nächste Zweierpotenz auf.
    if frames::user_pages() < 64 + bytes.div_ceil(PAGE as usize) * 2 {
        return Err(Status::NO_MEMORY);
    }
    Ok(())
}
