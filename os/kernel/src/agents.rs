// SPDX-License-Identifier: GPL-2.0-or-later
//! KI-Agenten laufen in einem eigenen Raum: Sie kommen nur in die Ordner und an die Ziele im Netz, die ihnen der Benutzer gegeben hat.
//!
//! Alles hängt am Agenten und nicht am Programm. Was er startet, steckt im selben Raum, und heraus führt kein Weg: Der Raum ist ein
//! Container, der nur hier entsteht, und zugleich ein Job. Administratorrechte gibt es darin nie, auch nicht auf Nachfrage.
//! - Dateien: `allowed`, gefragt bei jedem Öffnen aus `fat::tree`
//! - Netz: der Paketstapel, siehe `netz::agent`
//! - Registry und Umgebung: Statt des Benutzerordners bekommt er einen eigenen, siehe `home`.
//!
//! Mehr erlauben kann nur ein Ja auf der Karte, die der Kernel selbst zeichnet. Weniger gilt sofort.
//!
//! Reihenfolge der Sperren: `AGENTS`, `Agent::run`, dann alles andere. `Agent::places` kommt zuletzt, das Dateisystem hält schon seine.
use crate::{accounts, desktop::{self, notice::plain, rights::{Answer, Card, Lasting}, Agent as Shown}, fat, firewall, input::Tab, job::Job, network, println, process::{self, Launch, Process}, rights,
    scheduler::{self, Event, Mutex, FOREVER, NORMAL}, security::{Sid, Token, LOW}, time::{self, SECOND}};
use alloc::{format, string::String, sync::Arc, vec, vec::Vec};
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};
use grafik::sign;
use netz::agent::{is_below, read_all, write_all, write_shown, Rules, Target, MOST_AGENTS, MOST_TARGETS, USUAL_MEMORY};
use nt::{access::*, agent::*, job::{Limits, ACTIVE_PROCESS, JOB_MEMORY}, upper, Status};

const PLACE: &str = r"C:\Windows\Agenten.txt";
const PLACE_NEW: &str = r"C:\Windows\Agenten.neu";
const HOMES: &str = r"C:\Benutzer\";
/// So viele Programme laufen in einem Raum höchstens zugleich.
const MOST_PROGRAMS: u32 = 256;
/// So viele Fragen eines Agenten warten höchstens zugleich, und nach so vielen Nein hintereinander fragt er bis zu seinem Ende nicht mehr.
const MOST_OPEN: usize = 8;
const MOST_NO: usize = 5;
/// So viele Einträge zeigt eine Zeile auf der Karte, von den übrigen nur die Zahl.
const MOST_LINES: usize = 4;
const LOOK: u32 = 0x12_00a9;
const SYSTEM_DRIVE: u8 = b'C';

/// Alle Agenten mit dem, was der Benutzer ihnen erlaubt hat. `None`, solange sich das nicht lesen ließ. Dann startet keiner.
static AGENTS: Mutex<Option<Vec<(Arc<Agent>, Rules)>>> = Mutex::new(None);

/// Es gibt eine neue Frage.
static ASK: Event = Event::new(false);

pub struct Agent {
    pub number: u32,
    /// Konto dessen, für den er arbeitet
    pub user: u32,
    /// Sein eigener Ordner, unter `C:\Benutzer`
    pub folder: String,
    /// Was der Benutzer selbst dürfte. Mehr geht auch in einem erlaubten Ordner nicht.
    plain: Token,
    places: Mutex<Arc<Places>>,
    run: Mutex<Option<Run>>,
}
/// Von „Starten“ bis zum Ende des letzten Programms
struct Run {
    job: Arc<Job>,
    /// Ziele, die nur bis dahin gelten
    targets: Vec<Target>,
    /// Wohin er will, solange der Benutzer noch nicht geantwortet hat, und wohin er nicht darf
    open: Vec<Arc<Question>>,
    refused: Vec<Target>,
    /// So oft hieß es zuletzt nein.
    row: usize,
}
struct Question {
    number: u32,
    target: Target,
    /// Welches Programm dorthin wollte
    who: String,
    done: Event,
}
impl Run {
    /// Räumt weg, was sich erledigt hat, und lässt weiterlaufen, wer darauf wartet. `None`: Der Raum schließt.
    fn settle(&mut self, rules: Option<&Rules>) {
        let quiet = self.row >= MOST_NO || rules.is_none_or(|rules| !rules.asks);
        let known: Vec<&Target> = rules.iter().flat_map(|rules| &rules.targets).chain(&self.targets).chain(&self.refused).collect();
        self.open.retain(|question| {
            let done = quiet || known.iter().any(|known| known.covers(&question.target));
            if done {
                question.done.signal();
                desktop::rights::withdraw_target(question.number);
            }
            !done
        });
    }
}
/// Ein Ordner, in den er darf. Pfade ohne Laufwerk und in Großbuchstaben
struct Place {
    letter: u8,
    path: Vec<u16>,
    changes: bool,
    /// Sein eigener Ordner. Darin gehört ihm alles.
    own: bool,
}
struct Places {
    folders: Vec<Place>,
    /// Sein eigenes Programm darf er lesen, wo immer es liegt.
    program: Place,
}
impl Place {
    fn new(path: &str, changes: bool) -> Self {
        Place { letter: path.as_bytes().first().map_or(0, u8::to_ascii_uppercase), path: path.encode_utf16().skip(2).map(upper).collect(), changes, own: false }
    }
    fn holds(&self, letter: u8, path: &[u16]) -> bool {
        self.letter == letter && path.strip_prefix(&self.path[..]).is_some_and(|rest| rest.is_empty() || rest[0] == u16::from(b'\\'))
    }
    fn is_below(&self, letter: u8, path: &[u16]) -> bool {
        let rest = self.path.strip_prefix(path).filter(|_| self.letter == letter);
        rest.is_some_and(|rest| path.len() == 1 || rest.first() == Some(&u16::from(b'\\')))
    }
}
impl PartialEq for Agent {
    fn eq(&self, other: &Self) -> bool {
        core::ptr::eq(self, other)
    }
}
impl core::fmt::Debug for Agent {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        write!(f, "Agent {}", self.number)
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}
fn with_agents<T>(work: impl FnOnce(&mut Vec<(Arc<Agent>, Rules)>) -> Result<T, Status>) -> Result<T, Status> {
    AGENTS.lock().as_mut().ok_or(Status::IO_DEVICE_ERROR).and_then(work)
}
fn save(agents: &[(Arc<Agent>, Rules)]) -> Result<(), Status> {
    fat::replace(PLACE, PLACE_NEW, write_all(agents.iter().map(|(agent, rules)| (agent.number, rules))).as_bytes())
}
/// Läuft nach den Konten und vor dem ersten Programm.
pub fn init() {
    let text = match fat::open(&wide(PLACE)).and_then(|file| file.load()) {
        Err(Status::OBJECT_NAME_NOT_FOUND | Status::OBJECT_PATH_NOT_FOUND) => Vec::new(),
        Err(status) => return println!("KI-Agenten nicht lesbar: {}", status.text()),
        Ok(text) => text,
    };
    let all = core::str::from_utf8(&text).map(read_all).unwrap_or_default();
    *AGENTS.lock() = Some(all.into_iter().filter_map(|(number, rules)| Some((Agent::new(number, &rules)?, rules))).collect());
    let asks = scheduler::spawn("Agentenfragen", NORMAL, || {
        loop {
            let user = accounts::current().id;
            let open: Vec<_> = with_agents(|agents| Ok(agents.iter().filter_map(|(agent, rules)| Some((agent.clone(), rules.clone(), agent.run.lock().as_ref()?.open.first()?.clone()))).collect())).unwrap_or_default();
            match open.iter().find(|(agent, ..)| agent.user == user) {
                Some((agent, rules, question)) => agent.show(rules, question),
                // Die eines anderen Benutzers warten, bis er wieder hier sitzt.
                None => {
                    ASK.wait(if open.is_empty() { FOREVER } else { time::now() + SECOND });
                }
            }
        }
    });
    if asks.is_none() {
        println!("KI-Agenten: Kein Thread für Fragen");
    }
}
/// Kennung des Benutzers und Ordner jedes Agenten, für die Namen der Registry
pub fn homes() -> Vec<(Sid, String)> {
    with_agents(|agents| Ok(agents.iter().map(|(agent, _)| (Sid::account(agent.user), agent.home())).collect())).unwrap_or_default()
}

impl Agent {
    /// `None`, wenn es seinen Benutzer nicht mehr gibt
    fn new(number: u32, rules: &Rules) -> Option<Arc<Self>> {
        let home = accounts::find(rules.user)?.home();
        let folder = format!(r"{}\AppData\Local\Agenten\{number}", home.strip_prefix(HOMES)?);
        let places = Mutex::new(Arc::new(places(&folder, rules)));
        Some(Arc::new(Agent { number, user: rules.user, folder, plain: Token::of(Sid::account(rules.user)), places, run: Mutex::new(None) }))
    }
    pub fn home(&self) -> String {
        format!("{HOMES}{}", self.folder)
    }
    /// Was `who`, ein Programm in diesem Raum, mit dieser Datei darf. `usual` sagt, was sonst für jemanden gilt. Läuft mit gesperrtem
    /// Verzeichnisbaum. `path` steht in Großbuchstaben und beginnt mit `\`.
    pub fn allowed(&self, who: &Token, letter: u8, path: &[u16], usual: impl Fn(&Token) -> u32) -> u32 {
        let places = self.places.lock().clone();
        // Wer sich darin selbst noch weiter einsperrt, wie ein Browser seine Hilfsprozesse, bekommt davon nichts.
        let whole = !who.is_restricted() && !who.is_strict() && who.level() >= LOW;
        let mut found = 0;
        if whole {
            for place in places.folders.iter().filter(|place| place.holds(letter, path)) {
                // Rechte ändert er nur bei sich, sonst bliebe etwas offen, wenn ihm der Ordner genommen wird. Und der Ordner selbst bleibt, wo er ist.
                let most = if place.own { FILE_ALL } else if place.changes { FILE_ALL & !(WRITE_DAC | WRITE_OWNER) } else { LOOK };
                found |= most & if place.path.len() == path.len() { !DELETE } else { !0 };
            }
            if places.program.holds(letter, path) {
                found |= LOOK;
            }
        }
        if found != 0 {
            return usual(&self.plain) & found;
        }
        // Ansehen, dass es den Weg dorthin gibt, mehr nicht. Danach fragen viele Programme bei jedem Ordner darüber.
        let above = whole && places.folders.iter().chain([&places.program]).any(|place| place.is_below(letter, path));
        // Außerhalb gilt, was jeder Container darf, und das nur dort, wo das System liegt.
        let homes = Place::new(HOMES.trim_end_matches('\\'), false);
        let rest = if letter != SYSTEM_DRIVE || homes.holds(letter, path) { 0 } else { usual(who) };
        rest | if above { FILE_READ_ATTRIBUTES | SYNCHRONIZE } else { 0 }
    }
    /// Ein Programm wollte irgendwohin und durfte nicht. `true`: Es soll es noch einmal versuchen.
    /// Fragt der Benutzer selbst gerade nicht, erscheint die Frage trotzdem, nur wartet niemand darauf.
    pub fn ask(&self, caller: &Process, waits: bool) -> bool {
        let found = with_agents(|agents| {
            let (_, rules) = agents.iter().find(|(agent, _)| **agent == *self).ok_or(Status::NOT_FOUND)?;
            let mut run = self.run.lock();
            let run = run.as_mut().filter(|_| rules.asks).ok_or(Status::ACCESS_DENIED)?;
            let missed = network::missed(self.number);
            // Hat ein anderes seiner Programme den Wunsch schon abgeholt, ist die Frage eine der offenen.
            let (mut again, mut waiting) = (missed.is_empty(), if missed.is_empty() { run.open.clone() } else { Vec::new() });
            for target in missed {
                if rules.targets.iter().chain(&run.targets).any(|known| known.covers(&target)) {
                    again = true;
                } else if let Some(question) = run.open.iter().find(|question| question.target.covers(&target)) {
                    waiting.push(question.clone());
                } else if run.row < MOST_NO && run.open.len() < MOST_OPEN && !run.refused.iter().any(|known| known.covers(&target)) {
                    static NUMBER: AtomicU32 = AtomicU32::new(1);
                    let path = fat::with_drive(&String::from_utf16_lossy(&caller.program.path));
                    let name = plain(path.rsplit('\\').next().unwrap_or(&path));
                    let who = if path.eq_ignore_ascii_case(&rules.program) { name } else { name + ", vom Agenten gestartet" };
                    let question = Arc::new(Question { number: NUMBER.fetch_add(1, Relaxed), target, who, done: Event::new(true) });
                    run.open.push(question.clone());
                    waiting.push(question);
                }
            }
            Ok((again || !waiting.is_empty(), waiting))
        });
        let Ok((again, waiting)) = found else { return false };
        if !waiting.is_empty() {
            ASK.signal();
        }
        again && (waiting.is_empty() || waits) && waiting.iter().all(|question| question.done.wait_program(FOREVER))
    }
    /// Stellt eine Frage und trägt die Antwort ein.
    fn show(&self, rules: &Rules, question: &Arc<Question>) {
        let is_open = || accounts::current().id == self.user && self.run.lock().as_ref().is_some_and(|run| run.open.iter().any(|open| Arc::ptr_eq(open, question)));
        #[cfg(feature = "selftest")]
        println!("Frage: {} erreichen?", question.target.shown());
        let Some(answer) = rights::ask_target(target_card(rules, question), is_open) else { return scheduler::sleep_until(time::now() + SECOND) };
        let done = with_agents(|agents| {
            let (_, rules) = agents.iter_mut().find(|(agent, _)| **agent == *self).ok_or(Status::NOT_FOUND)?;
            let always = matches!(answer, Answer::Lasts(true)) && rules.targets.len() < MOST_TARGETS;
            if let Some(run) = &mut *self.run.lock() {
                // Inzwischen kann sie sich erledigt haben.
                if !run.open.iter().any(|open| Arc::ptr_eq(open, question)) {
                    return Ok(());
                }
                let target = question.target.clone();
                if !matches!(answer, Answer::Lasts(_)) {
                    run.refused.push(target);
                    run.row += 1;
                } else {
                    run.row = 0;
                    if always { rules.targets.push(target) } else { run.targets.push(target) }
                }
            }
            self.apply(rules);
            if !always {
                return Ok(());
            }
            desktop::agents_changed();
            save(agents)
        });
        if let Err(status) = done {
            println!("Antwort für einen KI-Agenten nicht gespeichert: {}", status.text());
        }
    }
    /// Nummern der Programme, die gerade darin laufen
    fn programs(&self) -> Vec<u32> {
        self.run.lock().as_ref().map_or_else(Vec::new, |run| run.job.processes())
    }
    /// Was ab jetzt gilt, auch für alles, was schon läuft
    fn apply(&self, rules: &Rules) {
        *self.places.lock() = Arc::new(places(&self.folder, rules));
        if let Some(run) = &mut *self.run.lock() {
            network::set_room(self.number, rules.targets.iter().chain(&run.targets).cloned().collect());
            let _ = limit(&run.job, rules);
            run.settle(Some(rules));
        }
    }
}
fn places(folder: &str, rules: &Rules) -> Places {
    let own = Place { own: true, ..Place::new(&format!("{HOMES}{folder}"), true) };
    Places { folders: rules.folders.iter().map(|folder| Place::new(&folder.path, folder.changes)).chain([own]).collect(), program: Place::new(&rules.program, false) }
}
fn limit(job: &Arc<Job>, rules: &Rules) -> Result<(), Status> {
    let limits = Limits { flags: JOB_MEMORY | ACTIVE_PROCESS, active: MOST_PROGRAMS, ..Limits::default() };
    job.set_limits(limits, Some([0, u64::from(rules.memory) << 20]))
}

/// Startet ihn in diesem Tab der Konsole. Läuft er schon, kommt das neue Programm in denselben Raum.
pub fn start(number: u32, tab: Option<Arc<Tab>>, arguments: &str) -> Result<Arc<Process>, Status> {
    let user = accounts::current().id;
    let (agent, rules) = with_agents(|agents| agents.iter().find(|(agent, _)| agent.number == number && agent.user == user).cloned().ok_or(Status::NOT_FOUND))?;
    let home = agent.home();
    fat::make_agent_home(&home, &agent.plain.user)?;
    let token = Token::of_agent(&agent);
    let (file, ..) = fat::open_as(&wide(&rules.program), Some(&token), &fat::Request { access: FILE_READ_DATA | FILE_EXECUTE, ..fat::Request::reading() })?;
    if rights::is_needed(&file, &token) {
        return Err(Status::ELEVATION_REQUIRED);
    }
    let name = rules.program.rsplit('\\').next().unwrap_or(&rules.program);
    let name = name.get(..name.len().saturating_sub(4)).filter(|_| name.to_ascii_lowercase().ends_with(".exe")).unwrap_or(name);
    let directory = rules.folders.first().map_or(&home, |folder| &folder.path);
    let token = Arc::new(token);
    // Das kann dauern, und an der Sperre unten warten Schreibtisch und Firewall.
    crate::shield::ahead(&file, &token)?;
    // Solange das gesperrt ist, endet der Raum nicht.
    let mut run = agent.run.lock();
    let now = match &*run {
        Some(run) => run.job.clone(),
        None => {
            let job = Arc::new(Job::new());
            limit(&job, &rules)?;
            network::set_room(number, rules.targets.clone());
            *run = Some(Run { job: job.clone(), targets: Vec::new(), open: Vec::new(), refused: Vec::new(), row: 0 });
            job
        }
    };
    let started = Process::prepare(Launch { name, path: &rules.program, file: &file, arguments, directory, token, tab,
        session: process::new_session(), ends: [None, None, None], chosen: false, starter: None }).and_then(|thread| match now.enter(&thread.process) {
        Ok(()) => Ok(thread),
        Err(status) => {
            thread.process.terminate(status);
            Err(status)
        }
    });
    if started.is_err() {
        close_empty(&agent, &mut run);
    }
    drop(run);
    let thread = started?;
    thread.resume();
    desktop::agents_changed();
    Ok(thread.process.clone())
}
/// Ist niemand mehr darin, gibt es den Raum nicht mehr.
fn close_empty(agent: &Agent, run: &mut Option<Run>) {
    if let Some(old) = run.take_if(|run| run.job.processes().is_empty()).as_mut() {
        old.settle(None);
        network::drop_room(agent.number);
        desktop::agents_changed();
    }
}
/// Ein Prozess ist zu Ende und nicht mehr in seinem Job.
pub fn ended(process: &Process) {
    if let Some(agent) = process.token.agent() {
        close_empty(agent, &mut agent.run.lock());
    }
}
/// Beendet alles, was in seinem Raum läuft, auch was gerade erst startet.
fn stop(agent: &Agent) {
    let job = agent.run.lock().as_ref().map(|run| run.job.clone());
    if let Some(job) = job {
        job.close(Status::SUCCESS);
    }
}
pub fn stop_all(user: u32) {
    let all: Vec<Arc<Agent>> = with_agents(|agents| Ok(agents.iter().filter(|(agent, _)| agent.user == user).map(|(agent, _)| agent.clone()).collect())).unwrap_or_default();
    all.iter().for_each(|agent| stop(agent));
}

/// Einer davon, oder mit 0 alle. Das wünscht der Benutzer am Schreibtisch.
pub fn stop_one(user: u32, number: u32) {
    if number == 0 {
        return stop_all(user);
    }
    let found = with_agents(|agents| Ok(agents.iter().find(|(agent, _)| agent.number == number && agent.user == user).map(|one| one.0.clone())));
    if let Ok(Some(agent)) = found {
        stop(&agent);
    }
}
/// Name des Ordners, in dem er arbeitet
fn workplace(rules: &Rules) -> &str {
    rules.folders.first().map_or("", |folder| folder.path.rsplit('\\').find(|part| !part.is_empty()).unwrap_or(""))
}
/// Was von ihnen gerade läuft, für das Zeichen neben der Uhr
pub fn shown(user: u32) -> Vec<Shown> {
    let own: Vec<(Arc<Agent>, Rules)> = with_agents(|agents| Ok(agents.iter().filter(|(agent, _)| agent.user == user).cloned().collect())).unwrap_or_default();
    own.into_iter().filter_map(|(agent, rules)| {
        Some(Shown { number: agent.number, folder: workplace(&rules).into(), programs: agent.programs().len(), name: rules.name }).filter(|shown| shown.programs != 0)
    }).collect()
}

/// Die Agenten des Aufrufers, siehe `netz::agent::read_shown`
pub fn list(caller: &Process) -> Result<String, Status> {
    let user = caller.token.user.account_id().filter(|_| !caller.token.is_confined()).ok_or(Status::ACCESS_DENIED)?;
    let own: Vec<(Arc<Agent>, Rules)> = with_agents(|agents| Ok(agents.iter().filter(|(agent, _)| agent.user == user).cloned().collect()))?;
    let running: Vec<_> = own.iter().map(|(agent, _)| (agent.number, agent.programs().len())).filter(|(_, count)| *count != 0).collect();
    Ok(write_shown(&running, own.iter().map(|(agent, rules)| (agent.number, rules))))
}
/// Nur die Einstellungen und der Dateimanager ändern etwas, sonst gäbe sich ein Programm selbst einen Agenten und durch ihn mehr Rechte im Netz.
pub fn change(caller: &Process, action: u32, number: u32, text: &str) -> Result<(), Status> {
    if !firewall::is_settings(caller) && !firewall::is_files(caller) {
        return Err(Status::ACCESS_DENIED);
    }
    let user = caller.token.user.account_id().ok_or(Status::ACCESS_DENIED)?;
    let find = || with_agents(|agents| agents.iter().find(|(agent, _)| agent.number == number && agent.user == user).cloned().ok_or(Status::NOT_FOUND));
    match action {
        AGENT_ADD => {
            let mut rules = Rules::read(text).ok_or(Status::INVALID_PARAMETER)?;
            rules.user = user;
            check(&mut rules, None)?;
            rights::for_agent(caller, start_card(&rules, None))?;
            let name = rules.name.clone();
            desktop::open_agent(add(rules)?, name)
        }
        AGENT_SET => {
            let (agent, old) = find()?;
            let mut rules = Rules::read(text).ok_or(Status::INVALID_PARAMETER)?;
            rules.user = user;
            check(&mut rules, Some(&old))?;
            if rules.is_more_than(&old) {
                rights::for_agent(caller, start_card(&rules, Some(&old)))?;
            }
            // Weniger gilt sofort, auch wenn es sich nicht speichern lässt. Das meldet erst der Rückgabewert.
            with_agents(|agents| {
                let place = agents.iter_mut().find(|(other, _)| *other == agent).ok_or(Status::NOT_FOUND)?;
                // Hat sich inzwischen etwas geändert, galt die Frage etwas anderem.
                if place.1 != old {
                    return Err(Status::CANCELLED);
                }
                place.1 = rules.clone();
                agent.apply(&rules);
                desktop::agents_changed();
                save(agents)
            })
        }
        AGENT_REMOVE => {
            let (agent, _) = find()?;
            stop(&agent);
            with_agents(|agents| {
                agents.retain(|(other, _)| *other != agent);
                save(agents)
            })
        }
        AGENT_START => find().and_then(|(agent, rules)| desktop::open_agent(agent.number, rules.name)),
        AGENT_STOP => find().map(|(agent, _)| stop(&agent)),
        AGENT_STOP_ALL => {
            stop_all(user);
            Ok(())
        }
        _ => Err(Status::INVALID_PARAMETER),
    }
}
fn add(rules: Rules) -> Result<u32, Status> {
    with_agents(|agents| {
        if agents.len() >= MOST_AGENTS {
            return Err(Status::QUOTA_EXCEEDED);
        }
        // Eine Nummer kommt nicht wieder, solange noch der Ordner eines früheren Agenten da ist, sonst erbte er dessen Sachen.
        let free = |number: &u32| agents.iter().all(|(agent, _)| agent.number != *number);
        for number in (1..).filter(free).take(4 * MOST_AGENTS) {
            let agent = Agent::new(number, &rules).ok_or(Status::NO_SUCH_USER)?;
            if fat::owner(&agent.home()).is_none() {
                fat::make_agent_home(&agent.home(), &agent.plain.user)?;
                agents.push((agent, rules));
                return save(agents).map(|()| number);
            }
        }
        Err(Status::QUOTA_EXCEEDED)
    })
}
/// Der volle Pfad, so wie er wirklich heißt. Der Benutzer muss selbst herankommen.
fn real_path(path: &str, who: &Token, folder: bool) -> Result<String, Status> {
    let options = if folder { nt::FILE_DIRECTORY_FILE } else { nt::FILE_NON_DIRECTORY_FILE };
    let (file, ..) = fat::open_as(&wide(path), Some(who), &fat::Request { options, ..fat::Request::reading() })?;
    String::from_utf16(&file.folder().full_path()).map_err(|_| Status::OBJECT_NAME_INVALID)
}
/// Darf ein Agent diesen Ordner überhaupt bekommen? Was dem System gehört, sowieso nicht, und auch nicht, worin Schlüssel, Kennwörter
/// und Einstellungen des Benutzers stehen: alles mit einem Punkt davor und `AppData`.
fn may_share(path: &str, home: &str) -> bool {
    if [r"C:\Windows", r"C:\ProgramData"].iter().chain(&[home]).any(|other| is_below(path, other) && *other != home || is_below(other, path)) {
        return false;
    }
    if accounts::all_programs().iter().any(|programs| is_below(path, programs) || is_below(programs, path)) {
        return false;
    }
    if is_below(path, HOMES.trim_end_matches('\\')) {
        let first = path.get(home.len() + 1..).filter(|_| is_below(path, home)).and_then(|rest| rest.split('\\').next());
        return first.is_some_and(|first| !first.starts_with('.') && !["AppData", "Registry"].iter().any(|own| first.eq_ignore_ascii_case(own)));
    }
    true
}
/// Bringt die Pfade in ihre wirkliche Form und lehnt ab, was kein Agent bekommt. Was schon in `old` stand, darf auch gerade fehlen,
/// etwa auf einem abgezogenen Laufwerk.
fn check(rules: &mut Rules, old: Option<&Rules>) -> Result<(), Status> {
    let user = accounts::find(rules.user).ok_or(Status::NO_SUCH_USER)?;
    let (token, home) = (user.token(), user.home());
    if old.is_none_or(|old| old.program != rules.program) {
        rules.program = real_path(&rules.program, &token, false)?;
    }
    if !rules.program.to_ascii_lowercase().ends_with(".exe") {
        return Err(Status::INVALID_IMAGE_FORMAT);
    }
    for folder in &mut rules.folders {
        if old.is_none_or(|old| old.folders.iter().all(|known| known.path != folder.path)) {
            folder.path = real_path(&folder.path, &token, true)?;
        }
        if !may_share(&folder.path, &home) {
            return Err(Status::ACCESS_DENIED);
        }
    }
    // Zwei Angaben für denselben Ordner, oder einer nur zum Lesen in einem zum Ändern: Das hielte nicht, was es verspricht.
    let clash = |i: usize| rules.folders.iter().enumerate().any(|(j, other)| i != j && is_below(&rules.folders[i].path, &other.path) && (other.changes || !rules.folders[i].changes));
    if (0..rules.folders.len()).any(clash) || !rules.is_fine() {
        return Err(Status::INVALID_PARAMETER);
    }
    Ok(())
}
/// „Diesen Agenten starten?“ mit allem, was er bekommt, oder „Diesem Agenten mehr erlauben?“, wenn es ihn schon gibt. Was seit `old` neu ist, steht vorn.
fn start_card(rules: &Rules, old: Option<&Rules>) -> Card {
    let home = accounts::find(rules.user).map_or(String::new(), |user| user.home());
    let folders = |changes: bool| {
        let mut all: Vec<_> = rules.folders.iter().filter(|folder| folder.changes == changes).collect();
        all.sort_by_key(|folder| old.is_some_and(|old| old.folders.contains(folder)));
        lines(all.into_iter().map(|folder| folder.path.get(home.len() + 1..).filter(|_| is_below(&folder.path, &home)).unwrap_or(&folder.path).into()))
    };
    let mut targets: Vec<_> = rules.targets.iter().collect();
    targets.sort_by_key(|target| old.is_some_and(|old| old.targets.iter().any(|old| old.covers(target))));
    let memory = if rules.memory <= old.map_or(USUAL_MEMORY, |old| old.memory) { String::new() } else if rules.memory % 1024 == 0 { format!("Höchstens {} GB", rules.memory / 1024) } else { format!("Höchstens {} MB", rules.memory) };
    let mut rows = vec![("Datei", plain(&rules.program)), ("Ändern", folders(true)), ("Lesen", folders(false)), ("Netz", lines(targets.into_iter().map(Target::shown))), ("Speicher", memory)];
    rows.retain(|row| !row.1.is_empty());
    Card { name: rules.name.clone(), kind: if old.is_none() { "KI-Agent, neu" } else { "KI-Agent" }.into(), sign: sign::BUBBLE, question: if old.is_none() { "Diesen Agenten starten?" } else { "Diesem Agenten mehr erlauben?" }.into(),
        about: "Er und alles, was er startet, bekommt nur das hier.".into(), rows, hint: "Gilt auch für spätere Starts. Du kannst es jederzeit in den Einstellungen ändern.", wished: true, lists: true, ..Card::default() }
}
/// Je Zeile ein Eintrag, am Ende, wie viele fehlen
fn lines(all: impl ExactSizeIterator<Item = String>) -> String {
    let count = all.len();
    // Statt „und 1 weiterer“ steht er selbst da.
    let most = if count == MOST_LINES + 1 { count } else { MOST_LINES };
    let mut lines: Vec<String> = all.take(most).map(|line| plain(&line)).collect();
    if count > most {
        lines.push(format!("und {} weitere", count - most));
    }
    lines.join("\n")
}
/// „ZIEL erreichen?“
fn target_card(rules: &Rules, question: &Question) -> Card {
    let target = &question.target;
    let host = Target { port: None, ..target.clone() }.shown();
    let place = workplace(rules);
    // Beim Nachschlagen eines Namens steht noch nicht fest, welchen Port er will. Ein Ja gilt dann für jeden.
    let shown = if target.port.is_none() { format!("{host}, alle Ports") } else { target.shown() };
    Card { name: rules.name.clone(), kind: if place.is_empty() { "KI-Agent".into() } else { format!("KI-Agent, arbeitet in „{place}“").into() }, sign: sign::BUBBLE,
        question: format!("{} erreichen?", plain(&host)).into(), about: "Dorthin kann er alles schicken, was er lesen darf.".into(),
        rows: vec![("Programm", question.who.clone()), ("Ziel", plain(&shown))], lasts: Some(Lasting { number: question.number, always: false }), ..Card::default() }
}

#[cfg(feature = "selftest")]
pub fn test_card() {
    let home = accounts::current().home();
    let read = |more: &str| Rules { user: accounts::current().id, ..Rules::read(&format!("name Prüfung\ndatei C:\\Programme\\pruefung.exe\nspeicher 4096\n{more}")).unwrap() };
    let old = read(&format!("ändern {home}\\Dokumente\\a\nlesen D:\\b\nziel example.com\n"));
    let card = start_card(&old, None);
    let rows: Vec<_> = card.rows.iter().map(|row| (row.0, &row.1[..])).collect();
    assert!(card.kind == "KI-Agent, neu" && card.question == "Diesen Agenten starten?" && rows == [("Datei", r"C:\Programme\pruefung.exe"), ("Ändern", r"Dokumente\a"), ("Lesen", r"D:\b"), ("Netz", "example.com")], "{rows:?}");
    // Neues steht vorn, und was nicht mehr hinpasst, wird gezählt.
    let mut new = old.clone();
    new.memory = 6144;
    new.targets.extend((1..7).map(|port| Target::read(&format!("192.0.2.7:{port}")).unwrap()));
    let card = start_card(&new, Some(&old));
    assert!(card.kind == "KI-Agent" && card.question == "Diesem Agenten mehr erlauben?" && card.rows[3].1 == "192.0.2.7, Port 1\n192.0.2.7, Port 2\n192.0.2.7, Port 3\n192.0.2.7, Port 4\nund 3 weitere" && card.rows[4].1 == "Höchstens 6 GB", "{:?}", card.rows);
}
/// Für den Selbsttest: ein Agent ohne Karte
#[cfg(feature = "selftest")]
pub fn test_agent(text: &str) -> Result<u32, Status> {
    let mut rules = Rules::read(text).ok_or(Status::INVALID_PARAMETER)?;
    rules.user = accounts::current().id;
    check(&mut rules, None)?;
    add(rules)
}
#[cfg(feature = "selftest")]
pub fn test_change(number: u32, work: impl FnOnce(&mut Rules)) {
    with_agents(|agents| {
        let (agent, rules) = agents.iter_mut().find(|(agent, _)| agent.number == number).ok_or(Status::NOT_FOUND)?;
        work(rules);
        agent.apply(rules);
        Ok(())
    }).unwrap();
}
#[cfg(feature = "selftest")]
pub fn running(number: u32) -> usize {
    with_agents(|agents| Ok(agents.iter().find(|(agent, _)| agent.number == number).map_or(0, |(agent, _)| agent.programs().len()))).unwrap()
}
