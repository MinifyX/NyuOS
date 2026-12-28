// SPDX-License-Identifier: GPL-2.0-or-later
//! Alle Dienste und die Programme, in denen sie laufen: starten, Aufträge geben, nach Fehlern neu starten.
//!
//! Alles steht hinter einer Sperre. Gewartet wird nie mit ihr, sondern in `until`.
use crate::{report::{self, kind, names, report}, spawn, store, wide, wire::*};
use alloc::{collections::VecDeque, format, string::{String, ToString}, vec::Vec};
use client::{kernel32::*, last_error, ntdll::{RtlWaitOnAddress, RtlWakeAddressAll}, Mutex};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::*};

pub const STOPPED: u32 = 1;
pub const START_PENDING: u32 = 2;
pub const STOP_PENDING: u32 = 3;
pub const RUNNING: u32 = 4;
pub const PAUSED: u32 = 7;

pub const ACCESS_DENIED: u32 = 5;
pub const INVALID_HANDLE: u32 = 6;
pub const INVALID_DATA: u32 = 13;
pub const NOT_SUPPORTED: u32 = 50;
pub const INVALID_PARAMETER: u32 = 87;
pub const INVALID_NAME: u32 = 123;
pub const INVALID_LEVEL: u32 = 124;
pub const DEPENDENT_RUNNING: u32 = 1051;
pub const INVALID_CONTROL: u32 = 1052;
pub const REQUEST_TIMEOUT: u32 = 1053;
pub const ALREADY_RUNNING: u32 = 1056;
pub const INVALID_ACCOUNT: u32 = 1057;
pub const DISABLED: u32 = 1058;
pub const CIRCULAR: u32 = 1059;
pub const DOES_NOT_EXIST: u32 = 1060;
pub const CANNOT_ACCEPT: u32 = 1061;
pub const NOT_ACTIVE: u32 = 1062;
pub const NO_PROCESS: u32 = 1063;
pub const PROCESS_ABORTED: u32 = 1067;
pub const DEPENDENCY_FAILED: u32 = 1068;
pub const MARKED: u32 = 1072;
pub const EXISTS: u32 = 1073;
pub const DEPENDENCY_DELETED: u32 = 1075;
pub const DUPLICATE_NAME: u32 = 1078;
pub const SHUTTING_DOWN: u32 = 1115;

pub const CONTROL_STOP: u32 = 1;
pub const CONTROL_SHUTDOWN: u32 = 5;
pub const CONTROL_PRESHUTDOWN: u32 = 15;
const SHARED: u32 = 0x20;
/// So lange darf ein Dienst brauchen, um sich zu melden oder zu antworten.
const PATIENCE: u64 = 30_000;

#[derive(Clone, Default)]
pub struct Failure {
    /// Nach so vielen Sekunden ohne Fehler wird neu gezählt.
    pub reset: u32,
    pub message: Option<Vec<u16>>,
    pub command: Option<Vec<u16>>,
    /// Was zu tun ist (1 = neu starten, 2 = PC neu starten, 3 = Befehl), und nach wie vielen Millisekunden
    pub steps: Vec<[u32; 2]>,
}
type Settings = (Config, Option<Vec<u16>>, Failure, Option<Vec<u16>>, [u32; 4]);
pub struct Service {
    pub id: u32,
    pub name: Vec<u16>,
    pub config: Config,
    pub about: Option<Vec<u16>>,
    pub failure: Failure,
    pub delayed: u32,
    /// Zählt auch ein Ende mit Fehlernummer als Fehler?
    pub flag: u32,
    pub sid: u32,
    pub privileges: Option<Vec<u16>>,
    /// So viele Millisekunden bekommt er vor dem Ausschalten.
    pub patience: u32,
    /// SERVICE_STATUS
    pub status: [u32; 7],
    /// Prozess, in dem er läuft
    pub host: Option<u32>,
    pub handles: u32,
    pub deleted: bool,
    /// Gehört zur Verwaltung selbst: Er läuft immer, und niemand ändert oder beendet ihn.
    pub fixed: bool,
    failures: (u32, u64),
}
impl Service {
    pub const PATIENCE: u32 = 10_000;
    pub fn new(name: Vec<u16>, config: Config) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(1);
        let kind = config.kind;
        Service { id: NEXT.fetch_add(1, Relaxed), name, config, about: None, failure: Failure::default(), delayed: 0, flag: 0, sid: 0, privileges: None,
            patience: Self::PATIENCE, status: [kind, STOPPED, 0, 1077, 0, 0, 0], host: None, handles: 0, deleted: false, fixed: false, failures: (0, 0) }
    }
    /// Die Vermittlung zwischen Programmen (COM) erledigt die Verwaltung selbst. Fast jeder fremde Dienst sagt, dass er ohne sie nicht läuft.
    fn broker() -> Self {
        let text = |text: &str| Some(text.encode_utf16().collect::<Vec<u16>>());
        let config = Config { kind: SHARED, start: 2, error: 1, path: text(r"C:\Windows\System32\services.exe"), group: text("COM Infrastructure"), needs: None,
            account: text("LocalSystem"), display: text("Remoteprozeduraufruf (RPC)") };
        let mut service = Service::new("RpcSs".encode_utf16().collect(), config);
        service.about = text("Vermittelt zwischen Programmen, die sich über COM gegenseitig benutzen. Gehört zur Dienstverwaltung.");
        service.status = [SHARED, RUNNING, 0, 0, 0, 0, 0];
        service.host = Some(unsafe { GetCurrentProcessId() });
        service.fixed = true;
        service
    }
    pub fn state(&self) -> u32 {
        self.status[1]
    }
    fn stop(&mut self, error: u32) {
        self.status = [self.config.kind, STOPPED, 0, error, 0, 0, 0];
        self.host = None;
    }
    /// Alles, was in der Registry steht
    pub fn settings(&self) -> Settings {
        (self.config.clone(), self.about.clone(), self.failure.clone(), self.privileges.clone(), [self.delayed, self.flag, self.sid, self.patience])
    }
    pub fn set_settings(&mut self, old: Settings) {
        (self.config, self.about, self.failure, self.privileges, [self.delayed, self.flag, self.sid, self.patience]) = old;
    }
    /// Namen, ohne die er nicht läuft
    pub fn needs(&self) -> impl Iterator<Item = &[u16]> {
        self.config.needs.as_deref().unwrap_or(&[]).split(|&c| c == 0).filter(|name| !name.is_empty())
    }
}
/// Ein Programm mit einem oder mehreren Diensten
struct Host {
    id: u32,
    path: Vec<u16>,
    account: u64,
    shared: bool,
    /// Hat es sich gemeldet?
    ready: bool,
    orders: VecDeque<(u32, Vec<u8>)>,
    /// Daran arbeitet es gerade.
    current: Option<u32>,
}
pub struct World {
    pub services: Vec<Service>,
    hosts: Vec<Host>,
    /// Aufträge, auf deren Antwort jemand wartet
    answers: Vec<(u32, Option<u32>)>,
    numbers: u32,
}
pub static WORLD: Mutex<World> = Mutex::new(World { services: Vec::new(), hosts: Vec::new(), answers: Vec::new(), numbers: 0 });
static TURN: AtomicU32 = AtomicU32::new(0);
pub static ENDING: AtomicBool = AtomicBool::new(false);

pub fn changed() {
    TURN.fetch_add(1, AcqRel);
    unsafe { RtlWakeAddressAll(TURN.as_ptr().cast()) };
}
/// Fragt nach jeder Änderung noch einmal, bis etwas herauskommt oder die Zeit um ist (`u64::MAX`: nie).
pub fn until<T>(limit: u64, mut ready: impl FnMut(&mut World) -> Option<T>) -> Option<T> {
    let end = unsafe { GetTickCount64() }.saturating_add(limit);
    loop {
        let turn = TURN.load(Acquire);
        if let Some(result) = ready(&mut WORLD.lock()) {
            return Some(result);
        }
        let now = unsafe { GetTickCount64() };
        if now >= end {
            return None;
        }
        // Höchstens eine Stunde am Stück, das reicht als Zahl immer.
        let time = -10_000 * (end - now).min(3_600_000) as i64;
        unsafe { RtlWaitOnAddress(TURN.as_ptr().cast(), (&raw const turn).cast(), 4, &time) };
    }
}

fn lower(name: &[u16]) -> Vec<char> {
    char::decode_utf16(name.iter().copied()).map(|c| c.unwrap_or('?')).flat_map(char::to_lowercase).collect()
}
pub fn same(one: &[u16], other: &[u16]) -> bool {
    lower(one) == lower(other)
}

impl World {
    /// Was in der Registry steht und was die Verwaltung selbst macht
    pub fn fill(&mut self, found: Vec<Service>) {
        let broker = Service::broker();
        self.services = found;
        self.services.retain(|service| !same(&service.name, &broker.name));
        self.add(broker);
    }
    /// Listen zeigen die Dienste nach Namen geordnet.
    pub fn sort(&mut self) {
        self.services.sort_by_cached_key(|service| lower(&service.name));
    }
    pub fn add(&mut self, service: Service) {
        self.services.push(service);
        self.sort();
    }
    pub fn get(&mut self, id: u32) -> Result<&mut Service, u32> {
        self.services.iter_mut().find(|service| service.id == id).ok_or(DOES_NOT_EXIST)
    }
    pub fn find(&mut self, name: &[u16]) -> Result<&mut Service, u32> {
        self.services.iter_mut().find(|service| same(&service.name, name)).ok_or(DOES_NOT_EXIST)
    }
    /// Die Dienste, ohne die `id` nicht läuft. Bei einer Gruppe reicht einer daraus.
    fn wanted(&self, id: u32) -> Result<Vec<Vec<u32>>, u32> {
        let service = self.services.iter().find(|service| service.id == id).ok_or(DOES_NOT_EXIST)?;
        service.needs().map(|name| {
            let found: Vec<u32> = self.services.iter().filter(|other| match name.strip_prefix(&[43]) {
                Some(group) => other.config.group.as_deref().is_some_and(|own| same(own, group)),
                None => same(&other.name, name),
            }).map(|other| other.id).collect();
            if found.is_empty() { Err(DEPENDENCY_DELETED) } else { Ok(found) }
        }).collect()
    }
    /// Alle, die direkt oder über andere an `id` hängen, die äußersten zuerst
    pub fn dependents(&self, id: u32) -> Vec<u32> {
        let mut found = alloc::vec![id];
        let mut at = 0;
        while at < found.len() {
            let more: Vec<u32> = self.services.iter().filter(|other| !found.contains(&other.id)
                && self.wanted(other.id).is_ok_and(|all| all.iter().any(|one| *one == [found[at]]))).map(|other| other.id).collect();
            found.extend(more);
            at += 1;
        }
        found.remove(0);
        found.reverse();
        found
    }
    /// Hängt `name` mit diesen Wünschen über andere an sich selbst?
    pub fn is_circle(&self, name: &[u16], needs: &[u16]) -> bool {
        let mut waiting: Vec<Vec<u16>> = needs.split(|&c| c == 0).filter(|part| !part.is_empty()).map(<[u16]>::to_vec).collect();
        let mut seen: Vec<Vec<u16>> = Vec::new();
        while let Some(next) = waiting.pop() {
            if same(&next, name) {
                return true;
            }
            if seen.iter().any(|other| same(other, &next)) {
                continue;
            }
            if let Some(service) = self.services.iter().find(|service| same(&service.name, &next)) {
                waiting.extend(service.needs().map(<[u16]>::to_vec));
            }
            seen.push(next);
        }
        false
    }
    /// Zum Löschen vorgemerkt, steht und niemand schaut mehr hin: Jetzt verschwindet er.
    pub fn settle(&mut self, id: u32) {
        if let Some(at) = self.services.iter().position(|service| service.id == id && service.deleted && service.handles == 0 && service.state() == STOPPED) {
            store::remove(&self.services.remove(at).name);
        }
    }
    pub fn is_host(&self, process: u32) -> bool {
        self.hosts.iter().any(|host| host.id == process)
    }
    /// Läuft in diesem Programm nichts mehr, erfährt es das bei `NEXT`.
    fn is_idle(&self, host: u32) -> bool {
        !self.services.iter().any(|service| service.host == Some(host))
    }
}

/// 0 = LocalSystem, 1 = LocalService, 2 = NetworkService. Andere Konten gibt es für Dienste noch nicht.
pub fn account(name: Option<&[u16]>) -> Result<u64, u32> {
    let name: String = lower(name.unwrap_or(&[])).into_iter().collect();
    let name = name.rsplit_once('\\').map_or(&name[..], |(domain, own)| {
        if ["nt authority", "nt-autorität", "."].contains(&domain) { own } else { "fremd" }
    });
    match name {
        "" | "localsystem" | "system" => Ok(0),
        "localservice" | "lokaler dienst" | "local service" => Ok(1),
        "networkservice" | "netzwerkdienst" | "network service" => Ok(2),
        _ => Err(INVALID_ACCOUNT),
    }
}
/// Startet das Programm eines Diensts. Der Kernel gibt ihm die Rechte und Umgebung dieses Kontos. Es läuft erst mit `resume` los.
fn launch(path: &[u16], account: u64) -> Result<client::Started, u32> {
    const EXTENDED: u32 = 0x8_0000;
    const SUSPENDED: u32 = 4;
    let given: Vec<u16> = path.iter().copied().chain([0]).collect();
    let mut line = alloc::vec![0u16; 32768];
    unsafe {
        if ExpandEnvironmentStringsW(given.as_ptr(), line.as_mut_ptr(), 32768) == 0 {
            return Err(last_error());
        }
        let list = [1, 1, nt::PS_ATTRIBUTE_SERVICE, 8, account];
        let mut startup = (client::Startup::EMPTY, list.as_ptr());
        startup.0.size = size_of_val(&startup) as u32;
        let mut result = client::Started::default();
        if CreateProcessW(core::ptr::null(), line.as_mut_ptr(), 0, 0, 0, EXTENDED | SUSPENDED, 0, wide(r"C:\Windows\System32").as_ptr(), (&raw const startup).cast(), &mut result) == 0 {
            return Err(last_error());
        }
        Ok(result)
    }
}
/// Lässt es los und liefert den Prozess.
fn resume(started: client::Started) -> u64 {
    unsafe {
        ResumeThread(started.thread);
        CloseHandle(started.thread);
    }
    started.process
}
/// Daraus wird doch nichts.
fn discard(started: client::Started) {
    unsafe {
        TerminateProcess(started.process, 1);
        CloseHandle(started.thread);
        CloseHandle(started.process);
    }
}

/// Gibt einem Programm einen Auftrag und wartet auf dessen Antwort.
fn order(host: u32, message: Vec<u8>) -> Result<u32, u32> {
    let number = {
        let mut world = WORLD.lock();
        world.numbers = world.numbers.wrapping_add(1);
        let number = world.numbers;
        let found = world.hosts.iter_mut().find(|other| other.id == host).ok_or(PROCESS_ABORTED)?;
        found.orders.push_back((number, message));
        world.answers.push((number, None));
        number
    };
    changed();
    let answer = until(PATIENCE, |world| {
        let answer = world.answers.iter().find(|other| other.0 == number).and_then(|other| other.1);
        let gone = !world.hosts.iter().any(|other| other.id == host);
        answer.map(Ok).or(gone.then_some(Err(PROCESS_ABORTED)))
    }).unwrap_or(Err(REQUEST_TIMEOUT));
    let mut world = WORLD.lock();
    world.answers.retain(|other| other.0 != number);
    if let Some(host) = world.hosts.iter_mut().find(|other| other.id == host) {
        host.orders.retain(|other| other.0 != number);
    }
    answer
}
/// Das Programm `host` ist mit dem letzten Auftrag fertig und will den nächsten.
pub fn next(host: u32, result: u32) -> Vec<u8> {
    {
        let mut world = WORLD.lock();
        let done = world.hosts.iter_mut().find(|other| other.id == host).and_then(|host| host.current.take());
        if let Some(answer) = world.answers.iter_mut().find(|answer| Some(answer.0) == done) {
            answer.1 = Some(result);
        }
    }
    changed();
    let end = || Writer::new(0).number(DO_END).0;
    until(u64::MAX, |world| {
        let idle = world.is_idle(host);
        let Some(found) = world.hosts.iter_mut().find(|other| other.id == host) else { return Some(end()) };
        if let Some((number, message)) = found.orders.pop_front() {
            found.current = Some(number);
            return Some(message);
        }
        if idle {
            // Für einen weiteren Dienst ist es damit zu spät.
            found.shared = false;
            return Some(end());
        }
        None
    }).unwrap_or_else(end)
}
/// Ein Programm meldet sich als Dienst. Das darf es einmal.
pub fn serve(host: u32) -> Result<(), u32> {
    let mut world = WORLD.lock();
    let found = world.hosts.iter_mut().find(|other| other.id == host).ok_or(NO_PROCESS)?;
    if core::mem::replace(&mut found.ready, true) {
        return Err(ALREADY_RUNNING);
    }
    drop(world);
    changed();
    Ok(())
}
pub fn set_status(host: u32, name: &[u16], status: [u32; 7]) -> Result<(), u32> {
    // Die Art nennt der Dienst selbst, sie muss nicht die eingerichtete sein.
    if !(STOPPED..=PAUSED).contains(&status[1]) || status[0] & 0x30 == 0 || status[0] & !0x1ff != 0 {
        return Err(INVALID_DATA);
    }
    let mut world = WORLD.lock();
    let mut own = world.services.iter_mut().filter(|service| service.host == Some(host));
    // Ist es der einzige, zählt sein Name nicht.
    let service = match own.next() {
        Some(first) if same(&first.name, name) || first.config.kind & SHARED == 0 => Some(first),
        _ => own.find(|service| same(&service.name, name)),
    };
    let service = service.ok_or(INVALID_HANDLE)?;
    let (id, before, names) = (service.id, service.state(), names(service));
    service.status = status;
    let mut failed = false;
    if status[1] == STOPPED {
        service.host = None;
        failed = status[3] != 0 && service.flag != 0;
        world.settle(id);
    }
    drop(world);
    changed();
    // ERROR_SERVICE_SPECIFIC_ERROR: Dann steht dahinter eine eigene Nummer.
    let error = if status[3] == 1066 { status[4] } else { status[3] };
    match (before, status[1]) {
        (START_PENDING | STOPPED, RUNNING) => report(report::INFORMATION, kind::SERVICE_RUNNING, &names, &[]),
        (START_PENDING, STOPPED) if error != 0 => report(report::ERROR, kind::SERVICE_FAILED, &names, &[error.to_string()]),
        (STOPPED, _) => {}
        (_, STOPPED) => report(if error == 0 { report::INFORMATION } else { report::WARNING }, kind::SERVICE_STOPPED, &names, &[error.to_string()]),
        _ => {}
    }
    if failed {
        spawn(move || recover(id));
    }
    Ok(())
}

/// Wartet auf das Ende eines Programms. Was dann noch darin lief, ist abgestürzt.
fn watch(process: u64, host: u32) {
    unsafe { WaitForSingleObject(process, u32::MAX) };
    let mut crashed = Vec::new();
    {
        let mut world = WORLD.lock();
        world.hosts.retain(|other| other.id != host);
        for service in world.services.iter_mut().filter(|service| service.host == Some(host)) {
            crashed.push((service.id, names(service)));
            service.stop(PROCESS_ABORTED);
        }
        crashed.iter().for_each(|one| world.settle(one.0));
    }
    changed();
    let mut code = 0;
    unsafe {
        GetExitCodeProcess(process, &mut code);
        // Erst jetzt kann seine Nummer jemand anderem gehören.
        CloseHandle(process);
    }
    for (id, names) in crashed {
        report(report::ERROR, kind::SERVICE_CRASHED, &names, &[format!("{code:#010x}"), host.to_string()]);
        spawn(move || recover(id));
    }
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetCurrentProcessId() -> u32;
    fn WaitForSingleObject(handle: u64, milliseconds: u32) -> u32;
    fn TerminateProcess(process: u64, code: u32) -> i32;
    fn ResumeThread(thread: u64) -> u32;
    fn GetExitCodeProcess(process: u64, code: *mut u32) -> i32;
}

/// Nach einem Fehler: was für diesen Dienst eingerichtet ist, beim ersten Mal der erste Schritt und so weiter.
fn recover(id: u32) {
    let (what, delay, command, account, names) = {
        let mut world = WORLD.lock();
        let Ok(service) = world.get(id) else { return };
        let now = unsafe { GetTickCount64() };
        let (count, last) = service.failures;
        let reset = service.failure.reset;
        let count = if reset != u32::MAX && now - last > u64::from(reset) * 1000 { 0 } else { count };
        service.failures = (count + 1, now);
        let steps = &service.failure.steps;
        let Some(&[what, delay]) = steps.get((count as usize).min(steps.len().saturating_sub(1))) else { return };
        (what, delay, service.failure.command.clone(), self::account(service.config.account.as_deref()), names(service))
    };
    unsafe { Sleep(delay.min(u32::MAX - 1)) };
    match (what, command, account) {
        _ if ENDING.load(Relaxed) => {}
        (1, ..) => if start(id, &[]).is_ok() { report(report::INFORMATION, kind::SERVICE_AGAIN, &names, &[]) },
        (3, Some(command), Ok(account)) => {
            if let Ok(started) = launch(&command, account) {
                unsafe { CloseHandle(resume(started)) };
            }
        }
        // Den ganzen PC startet hier kein Dienst neu.
        _ => {}
    }
}

/// Startet einen Dienst und vorher alle, die er braucht. Kehrt zurück, sobald er seinen Auftrag hat, wie bei Windows. Ob er
/// dann läuft, steht in seinem Zustand.
pub fn start(id: u32, words: &[Vec<u16>]) -> Result<(), u32> {
    start_deep(id, words, 0)
}
fn start_deep(id: u32, words: &[Vec<u16>], depth: u32) -> Result<(), u32> {
    let check = |service: &Service| {
        if ENDING.load(Relaxed) {
            Err(SHUTTING_DOWN)
        } else if service.deleted {
            Err(MARKED)
        } else if service.config.start == 4 {
            Err(DISABLED)
        } else if service.state() != STOPPED {
            Err(ALREADY_RUNNING)
        } else {
            Ok(())
        }
    };
    if depth > 16 {
        return Err(CIRCULAR);
    }
    let needed = {
        let mut world = WORLD.lock();
        check(world.get(id)?)?;
        world.wanted(id)?
    };
    for any in needed {
        let runs = any.iter().any(|&other| {
            match start_deep(other, &[], depth + 1) {
                Ok(()) | Err(ALREADY_RUNNING) => {}
                Err(_) => return false,
            }
            until(PATIENCE, |world| match world.get(other).map(|service| service.state()) {
                Ok(RUNNING) => Some(true),
                Ok(STOPPED) | Err(_) => Some(false),
                _ => None,
            }) == Some(true)
        });
        if !runs {
            let names = names(WORLD.lock().get(id)?);
            report(report::ERROR, kind::SERVICE_FAILED, &names, &[DEPENDENCY_FAILED.to_string()]);
            return Err(DEPENDENCY_FAILED);
        }
    }
    let (name, path, account, shared) = {
        let mut world = WORLD.lock();
        let service = world.get(id)?;
        check(service)?;
        let account = account(service.config.account.as_deref())?;
        let path = service.config.path.clone().ok_or(INVALID_PARAMETER)?;
        // Ab hier gehört der Start uns.
        service.status = [service.config.kind, START_PENDING, 0, 0, 0, 0, 2000];
        (service.name.clone(), path, account, service.config.kind & SHARED != 0)
    };
    changed();
    let result = enter(id, &path, account, shared).and_then(|host| {
        let all = [name.clone()];
        let words = all.iter().chain(words).map(|word| &word[..]).collect::<Vec<_>>();
        match order(host, Writer::new(0).number(DO_START).text(&name).number(shared.into()).texts(words.into_iter()).0)? {
            0 => Ok(()),
            error => Err(error),
        }
    });
    if let Err(error) = result {
        let mut world = WORLD.lock();
        // Hat er selbst aufgegeben oder ist sein Programm abgestürzt, steht das schon im Protokoll.
        let failed = world.get(id).ok().filter(|service| service.state() != STOPPED).map(|service| {
            service.stop(error);
            names(service)
        });
        world.settle(id);
        drop(world);
        changed();
        if let Some(names) = failed {
            report(report::ERROR, kind::SERVICE_FAILED, &names, &[error.to_string()]);
        }
    }
    result
}
/// Sucht oder startet das Programm für einen Dienst und wartet, bis es sich meldet.
fn enter(id: u32, path: &[u16], account: u64, shared: bool) -> Result<u32, u32> {
    /// Zwei Dienste desselben Programms starten nacheinander, sonst bekäme jeder sein eigenes. Die übrigen warten darauf nicht.
    static TURN: Mutex<()> = Mutex::new(());
    let turn = shared.then(|| TURN.lock());
    let found = if shared {
        let mut world = WORLD.lock();
        let host = world.hosts.iter().find(|host| host.shared && host.account == account && same(&host.path, path)).map(|host| host.id);
        if host.is_some() {
            world.get(id)?.host = host;
        }
        host
    } else {
        None
    };
    let (process, host) = match found {
        Some(host) => (0, host),
        None => {
            // Ohne die Sperre, denn der Virenschutz prüft es dabei, und so lange stünde sonst die ganze Verwaltung.
            let started = launch(path, account)?;
            let host = started.process_id;
            let mut world = WORLD.lock();
            // Inzwischen kann jemand den Dienst gelöscht haben, oder der PC geht aus.
            let gone = if ENDING.load(Relaxed) { Err(SHUTTING_DOWN) } else { world.get(id).map(drop) };
            if let Err(error) = gone {
                drop(world);
                discard(started);
                return Err(error);
            }
            // Bis alles eingetragen ist, darf es sich nicht melden, also läuft es erst danach los.
            world.hosts.push(Host { id: host, path: path.to_vec(), account, shared, ready: false, orders: VecDeque::new(), current: None });
            world.get(id)?.host = Some(host);
            drop(world);
            let process = resume(started);
            if !spawn(move || watch(process, host)) {
                unsafe { TerminateProcess(process, 1) };
                WORLD.lock().hosts.retain(|other| other.id != host);
                return Err(8);
            }
            (process, host)
        }
    };
    drop(turn);
    let ready = until(PATIENCE, |world| match world.hosts.iter().find(|other| other.id == host) {
        Some(host) => host.ready.then_some(true),
        None => Some(false),
    });
    if ready != Some(true) {
        // Es ist kein Dienst oder hängt. Ist es schon zu Ende, gibt es auch den Handle nicht mehr.
        if ready.is_none() && process != 0 {
            end(host);
        }
        return Err(REQUEST_TIMEOUT);
    }
    Ok(host)
}
/// Beendet ein Programm, das nicht mehr antwortet.
fn end(host: u32) {
    const TERMINATE: u32 = 1;
    #[bridge::import]
    #[link(name = "kernel32", kind = "raw-dylib")]
    extern "system" {
        fn OpenProcess(access: u32, inherit: i32, id: u32) -> u64;
    }
    // Solange es in der Liste steht, hält `watch` es offen, und die Nummer gehört ihm.
    let world = WORLD.lock();
    if world.hosts.iter().any(|other| other.id == host) {
        unsafe {
            let process = OpenProcess(TERMINATE, 0, host);
            if process != 0 {
                TerminateProcess(process, REQUEST_TIMEOUT);
                CloseHandle(process);
            }
        }
    }
}

/// Gibt einem laufenden Dienst einen Auftrag. Die Rechte sind schon geprüft.
pub fn control(id: u32, code: u32) -> Result<(), u32> {
    let (host, name) = {
        let mut world = WORLD.lock();
        let running: Vec<u32> = if code == CONTROL_STOP { world.dependents(id) } else { Vec::new() };
        let held = running.iter().any(|&other| world.get(other).is_ok_and(|other| other.state() != STOPPED));
        let service = world.get(id)?;
        if service.fixed {
            // Wie es ihm geht, steht schon da. Sonst hört er auf nichts.
            return if code == 4 { Ok(()) } else { Err(INVALID_CONTROL) };
        }
        match service.state() {
            STOPPED => return Err(NOT_ACTIVE),
            // Fragen darf man immer.
            START_PENDING | STOP_PENDING if code != 4 => return Err(CANNOT_ACCEPT),
            _ => {}
        }
        let needed = match code {
            CONTROL_STOP => 1,
            2 | 3 => 2,
            CONTROL_SHUTDOWN => 4,
            6 => 8,
            7..=10 => 0x10,
            CONTROL_PRESHUTDOWN => 0x100,
            _ => 0,
        };
        if service.status[2] & needed != needed {
            return Err(INVALID_CONTROL);
        }
        if held {
            return Err(DEPENDENT_RUNNING);
        }
        (service.host.ok_or(NOT_ACTIVE)?, service.name.clone())
    };
    match order(host, Writer::new(0).number(DO_CONTROL).text(&name).number(code).0)? {
        0 => Ok(()),
        error => Err(error),
    }
}

/// Startet alles, was von selbst laufen soll. Wer mit Verzögerung soll, kommt zwei Minuten später.
pub fn start_all() {
    for delayed in [false, true] {
        let ids: Vec<u32> = WORLD.lock().services.iter().filter(|service| service.config.start == 2 && (service.delayed != 0) == delayed).map(|service| service.id).collect();
        if delayed && !ids.is_empty() {
            unsafe { Sleep(120_000) };
        }
        for id in ids {
            let _ = start(id, &[]);
        }
    }
}
/// Der PC geht aus: Wer Bescheid wissen will, bekommt ihn und etwas Zeit.
pub fn stop_all() {
    ENDING.store(true, Relaxed);
    for (code, bit) in [(CONTROL_PRESHUTDOWN, 0x100), (CONTROL_SHUTDOWN, 4)] {
        let ids: Vec<(u32, u32)> = WORLD.lock().services.iter().filter(|service| service.state() == RUNNING && service.status[2] & bit != 0)
            .map(|service| (service.id, service.patience)).collect();
        let longest = if code == CONTROL_SHUTDOWN { 5000 } else { ids.iter().map(|id| id.1).max().unwrap_or(0).min(Service::PATIENCE) };
        for &(id, _) in &ids {
            spawn(move || _ = control(id, code));
        }
        until(longest.into(), |world| ids.iter().all(|&(id, _)| world.get(id).map_or(true, |service| service.state() == STOPPED)).then_some(()));
    }
}
