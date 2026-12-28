// SPDX-License-Identifier: GPL-2.0-or-later
//! `services.exe`, die Dienstverwaltung. Der Kernel startet sie mit den Rechten des Systems, noch bevor sich jemand anmeldet,
//! und sieht nach, dass sie läuft. Programme reden über `advapi32` mit ihr, siehe `wire`.
//!
//! Wer etwas darf, entscheidet sich allein hier. Wer am anderen Ende sitzt, sagt der Kernel.
#![no_std]
#![no_main]
extern crate alloc;
mod classes;
mod report;
mod store;
mod tasks;
#[allow(dead_code)] // Manches brauchen nur die Programme auf der anderen Seite.
mod wire;
mod world;

use alloc::{boxed::Box, string::ToString, vec::Vec};
use client::{kernel32::*, last_error};
use core::sync::atomic::{AtomicU32, Ordering::SeqCst};
use nt::{pipe::FSCTL_PIPE_CLIENT, Status};
use report::kind;
use wire::*;
use world::*;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateNamedPipeW(name: *const u16, mode: u32, kind: u32, most: u32, out: u32, into: u32, wait: u32, security: *const u64) -> u64;
    fn ConnectNamedPipe(pipe: u64, overlapped: u64) -> i32;
    fn CreateThread(security: u64, stack: u64, entry: usize, argument: u64, flags: u32, id: *mut u32) -> u64;
    fn ExitProcess(code: u32) -> !;
    fn GetCommandLineW() -> *const u16;
}
#[bridge::import]
#[link(name = "ntdll", kind = "raw-dylib")]
extern "system" {
    fn NtFsControlFile(file: u64, event: u64, routine: u64, context: u64, result: *mut [u64; 2], code: u32, input: *const u8, input_length: u32,
        output: *mut u8, output_length: u32) -> Status;
    fn NyuWaitBreak(count: *mut u32, milliseconds: u32) -> Status;
}

pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
/// Erledigt etwas nebenbei. `false`: kein Platz für noch einen Thread
pub fn spawn(work: impl FnOnce() + Send + 'static) -> bool {
    type Work = Box<dyn FnOnce() + Send>;
    unsafe extern "system" fn run(work: *mut Work) -> u32 {
        Box::from_raw(work)();
        0
    }
    const STACK: u64 = 64 * 1024;
    const STACK_IS_RESERVE: u32 = 0x10000;
    let work = Box::into_raw(Box::new(Box::new(work) as Work));
    unsafe {
        let thread = CreateThread(0, STACK, run as *const () as usize, work as u64, STACK_IS_RESERVE, core::ptr::null_mut());
        if thread == 0 {
            drop(Box::from_raw(work));
            return false;
        }
        CloseHandle(thread);
    }
    true
}

/// So viele Verbindungen gibt es höchstens, und so viele davon für ein einzelnes Programm. Jede kostet hier einen Thread.
const MOST: usize = 512;
const MOST_EACH: usize = 128;
static CLIENTS: client::Mutex<Vec<u32>> = client::Mutex::new(Vec::new());

const FIRST_START: [u8; 4] = *b"/neu";
const ADMIN: u32 = 1;
const GENERIC: [u32; 4] = [0x8000_0000, 0x4000_0000, 0x2000_0000, 0x1000_0000];
const MAXIMUM: u32 = 0x200_0000;
/// Lesen, Schreiben, Ausführen, alles, und was jeder darf
const MANAGER_RIGHTS: ([u32; 4], u32) = ([0x20014, 0x20022, 0x20009, 0xf003f], 0x20015);
const SERVICE_RIGHTS: ([u32; 4], u32) = ([0x2008d, 0x20002, 0x20170, 0xf01ff], 0x2018d);

/// Welche Rechte bekommt, wer `wanted` will?
fn grant(wanted: u32, (general, everyone): ([u32; 4], u32), rank: u32) -> Result<u32, u32> {
    let allowed = if rank >= ADMIN { general[3] } else { everyone };
    let mut access = wanted & !GENERIC.iter().fold(MAXIMUM, |all, bit| all | bit);
    for (bit, own) in GENERIC.iter().zip(general) {
        access |= if wanted & bit != 0 { own } else { 0 };
    }
    if access & !allowed != 0 {
        return Err(ACCESS_DENIED);
    }
    Ok(if wanted & MAXIMUM != 0 { allowed } else { access })
}

/// Was die Verbindung geöffnet hat
#[derive(Clone, Copy)]
enum Open {
    Nothing,
    Manager(u32),
    Service(u32, u32),
    Host,
}
struct Client {
    /// Jede Verbindung hat ihre eigene.
    number: u32,
    process: u32,
    rank: u32,
    account: u32,
    open: Open,
}
impl Drop for Client {
    fn drop(&mut self) {
        self.release();
        classes::forget(self.number);
        let mut clients = CLIENTS.lock();
        if let Some(at) = clients.iter().position(|&process| process == self.process) {
            clients.swap_remove(at);
        }
    }
}
type Answer = Result<Writer, u32>;
fn good() -> Writer {
    Writer::new(0)
}

impl Client {
    fn release(&mut self) {
        if let Open::Service(id, _) = core::mem::replace(&mut self.open, Open::Nothing) {
            let mut world = WORLD.lock();
            if let Ok(service) = world.get(id) {
                service.handles -= 1;
            }
            world.settle(id);
        }
    }
    fn manager(&self, needed: u32) -> Result<(), u32> {
        match self.open {
            Open::Manager(access) if access & needed == needed => Ok(()),
            Open::Manager(_) => Err(ACCESS_DENIED),
            _ => Err(INVALID_HANDLE),
        }
    }
    fn service(&self, needed: u32) -> Result<u32, u32> {
        match self.open {
            Open::Service(id, access) if access & needed == needed => Ok(id),
            Open::Service(..) => Err(ACCESS_DENIED),
            _ => Err(INVALID_HANDLE),
        }
    }
    fn hold(&mut self, world: &mut World, id: u32, access: u32) {
        if let Ok(service) = world.get(id) {
            service.handles += 1;
            self.open = Open::Service(id, access);
        }
    }
    /// `None`: Das war keine richtige Nachricht.
    fn answer(&mut self, message: &[u8]) -> Option<Answer> {
        let mut from = Reader(message);
        let kind = from.number()?;
        if kind >= CLASS_WHO {
            return classes::answer(kind, &mut from, tasks::Caller { rank: self.rank, account: self.account }, self.process, self.number);
        }
        if kind >= tasks::FIRST {
            return tasks::answer(kind, &mut from, tasks::Caller { rank: self.rank, account: self.account });
        }
        // Eine Verbindung öffnet nur einmal etwas.
        if matches!(kind, MANAGER | OPEN | CREATE | SERVE) && !matches!(self.open, Open::Nothing) {
            return None;
        }
        Some(match kind {
            MANAGER => {
                let wanted = from.number()?;
                grant(wanted | 1, MANAGER_RIGHTS, self.rank).map(|access| {
                    self.open = Open::Manager(access);
                    good().number(access)
                })
            }
            OPEN => self.open(&from.text()?, from.number()?),
            CREATE => self.create(from.number()?, from.text()?, Config::read(&mut from)?),
            CONFIG => self.service(1).and_then(|id| Ok(WORLD.lock().get(id)?.config.write(good()))),
            CHANGE => {
                let new = Config::read(&mut from)?;
                self.service(2).and_then(|id| change(id, new))
            }
            EXTRA => {
                let level = from.number()?;
                self.service(1).and_then(|id| extra(id, level))
            }
            CHANGE_EXTRA => {
                let level = from.number()?;
                // Wer Neustarts einrichtet, muss den Dienst auch starten dürfen.
                match self.service(if level == 2 { 0x12 } else { 2 }) {
                    Ok(id) => change_extra(id, level, &mut from)?,
                    Err(error) => Err(error),
                }
            }
            STATUS => self.service(4).and_then(|id| Ok(status(WORLD.lock().get(id)?, good()))),
            START => {
                let words = from.texts()?;
                self.service(0x10).and_then(|id| world::start(id, &words)).map(|()| good())
            }
            CONTROL => {
                let code = from.number()?;
                let needed = match code {
                    CONTROL_STOP => 0x20,
                    2 | 3 | 6..=10 => 0x40,
                    4 => 0x80,
                    128..=255 => 0x100,
                    // Alles andere bekommt ein Dienst nur vom System.
                    _ => return Some(Err(INVALID_PARAMETER)),
                };
                self.service(needed).and_then(|id| {
                    let result = control(id, code);
                    Ok(status(WORLD.lock().get(id)?, Writer::new(result.err().unwrap_or(0))))
                })
            }
            DELETE => self.service(0x10000).and_then(|id| {
                let mut world = WORLD.lock();
                let service = world.get(id)?;
                if core::mem::replace(&mut service.deleted, true) {
                    return Err(MARKED);
                }
                store::mark_deleted(&service.name);
                let names = report::names(service);
                drop(world);
                report::report(report::INFORMATION, kind::SERVICE_REMOVED, &names, &[]);
                Ok(good())
            }),
            LIST => {
                let (kind, state, group) = (from.number()?, from.number()?, from.maybe()?);
                self.manager(4).and_then(|()| {
                    let world = WORLD.lock();
                    let own = |service: &&Service| service.config.kind & kind & 0x3f != 0 && state & if service.state() == STOPPED { 2 } else { 1 } != 0;
                    let group_of = |service: &Service| service.config.group.clone().unwrap_or_default();
                    if let Some(group) = group.as_ref().filter(|group| !group.is_empty()) {
                        if !world.services.iter().any(|service| same(&group_of(service), group)) {
                            return Err(DOES_NOT_EXIST);
                        }
                    }
                    let fits = |service: &&Service| group.as_ref().is_none_or(|group| same(&group_of(service), group));
                    Ok(list(world.services.iter().filter(own).filter(fits)))
                })
            }
            DEPENDENTS => {
                let state = from.number()?;
                self.service(8).map(|id| {
                    let world = WORLD.lock();
                    let ids = world.dependents(id);
                    let found = ids.iter().filter_map(|&id| world.services.iter().find(|service| service.id == id));
                    list(found.filter(|service| state & if service.state() == STOPPED { 2 } else { 1 } != 0))
                })
            }
            KEY_NAME => {
                let shown = from.text()?;
                self.manager(1).and_then(|()| {
                    let world = WORLD.lock();
                    let found = world.services.iter().find(|service| same(display(service), &shown)).or(world.services.iter().find(|service| same(&service.name, &shown)));
                    found.map(|service| good().text(&service.name)).ok_or(DOES_NOT_EXIST)
                })
            }
            DISPLAY_NAME => {
                let name = from.text()?;
                self.manager(1).and_then(|()| Ok(good().text(display(WORLD.lock().find(&name)?))))
            }
            CLOSE => {
                self.release();
                Ok(good())
            }
            SERVE => serve(self.process).map(|()| {
                self.open = Open::Host;
                good()
            }),
            NEXT => {
                let result = from.number()?;
                match self.open {
                    Open::Host => return Some(Ok(Writer(next(self.process, result)))),
                    _ => Err(INVALID_HANDLE),
                }
            }
            SET_STATUS => {
                let name = from.text()?;
                let mut status = [0; 7];
                for number in &mut status {
                    *number = from.number()?;
                }
                set_status(self.process, &name, status).map(|()| good())
            }
            _ => return None,
        })
    }
    fn open(&mut self, name: &[u16], wanted: u32) -> Answer {
        check_name(name)?;
        let mut world = WORLD.lock();
        let (id, fixed) = world.find(name).map(|service| (service.id, service.fixed))?;
        // Wer nichts will, bekommt wie bei Windows auch nichts.
        if wanted == 0 {
            return Err(ACCESS_DENIED);
        }
        // Den eigenen darf auch ein Administrator nur ansehen.
        let access = grant(wanted, SERVICE_RIGHTS, if fixed { 0 } else { self.rank })?;
        self.hold(&mut world, id, access);
        Ok(good().number(access))
    }
    fn create(&mut self, wanted: u32, name: Vec<u16>, mut config: Config) -> Answer {
        if self.rank < ADMIN {
            return Err(ACCESS_DENIED);
        }
        check_name(&name)?;
        check(&config, true)?;
        let access = grant(wanted, SERVICE_RIGHTS, self.rank)?;
        config.account = Some(plain_account(config.account.as_deref())?);
        // Ohne eigenen Anzeigenamen zeigt er seinen gewöhnlichen.
        config.display = Some(config.display.filter(|shown| !shown.is_empty()).unwrap_or_else(|| name.clone()));
        let mut world = WORLD.lock();
        if let Ok(old) = world.find(&name) {
            return Err(if old.deleted { MARKED } else { EXISTS });
        }
        check_display(&world, None, &name, config.display.as_deref().unwrap_or(&[]))?;
        if world.is_circle(&name, config.needs.as_deref().unwrap_or(&[])) {
            return Err(CIRCULAR);
        }
        let service = Service::new(name, config);
        let (id, names) = (service.id, report::names(&service));
        store::save(&service, true)?;
        world.add(service);
        self.hold(&mut world, id, access);
        drop(world);
        report::report(report::INFORMATION, kind::SERVICE_ADDED, &names, &[]);
        Ok(good().number(access))
    }
}

fn display(service: &Service) -> &[u16] {
    service.config.display.as_deref().unwrap_or(&service.name)
}
fn status(service: &Service, to: Writer) -> Writer {
    service.status.iter().fold(to, |to, &number| to.number(number)).number(service.host.unwrap_or(0))
}
fn list<'a>(found: impl Iterator<Item = &'a Service>) -> Writer {
    let found: Vec<&Service> = found.collect();
    found.iter().fold(good().number(found.len() as u32), |to, service| status(service, to.text(&service.name).text(display(service))))
}
fn check_name(name: &[u16]) -> Result<(), u32> {
    if name.is_empty() || name.len() > 256 || name.iter().any(|&c| c == 47 || c == 92 || c == 0) { Err(INVALID_NAME) } else { Ok(()) }
}
/// Der Anzeigename eines Diensts darf nicht der eines anderen sein, sonst ließen sie sich nicht unterscheiden.
fn check_display(world: &World, own: Option<u32>, name: &[u16], shown: &[u16]) -> Result<(), u32> {
    let mut others = world.services.iter().filter(|other| Some(other.id) != own);
    if others.any(|other| [&other.name[..], display(other)].iter().any(|taken| same(taken, shown) || own.is_none() && same(taken, name))) {
        return Err(DUPLICATE_NAME);
    }
    Ok(())
}
fn check(config: &Config, new: bool) -> Result<(), u32> {
    let skip = |value: u32| !new && value == NO_CHANGE;
    if matches!(config.kind, 1 | 2 | 8) {
        // Treiber für Windows laufen hier nicht.
        return Err(NOT_SUPPORTED);
    }
    if !(skip(config.kind) || matches!(config.kind & !0x100, 0x10 | 0x20)) || !(skip(config.start) || matches!(config.start, 2..=4))
        || !(skip(config.error) || config.error <= 3) || new && config.path.as_ref().is_none_or(|path| path.is_empty()) {
        return Err(INVALID_PARAMETER);
    }
    if config.kind != NO_CHANGE && config.kind & 0x100 != 0 && account(config.account.as_deref()) != Ok(0) {
        return Err(INVALID_PARAMETER);
    }
    // Was in die Registry kommt, darf nicht länger sein als bei Windows.
    let texts = [&config.path, &config.group, &config.needs, &config.display];
    if texts.iter().zip([32_767, 256, 32_767, 256]).any(|(text, most)| text.as_ref().is_some_and(|text| text.len() > most)) {
        return Err(INVALID_PARAMETER);
    }
    Ok(())
}
/// So heißt ein Konto in der Registry und in jeder Antwort.
fn plain_account(name: Option<&[u16]>) -> Result<Vec<u16>, u32> {
    Ok(["LocalSystem", r"NT AUTHORITY\LocalService", r"NT AUTHORITY\NetworkService"][account(name)? as usize].encode_utf16().collect())
}
fn change(id: u32, new: Config) -> Answer {
    check(&new, false)?;
    let account = new.account.as_deref().map(|name| plain_account(Some(name))).transpose()?;
    let mut world = WORLD.lock();
    let service = world.get(id)?;
    if service.deleted {
        return Err(MARKED);
    }
    let (name, old) = (service.name.clone(), service.config.clone());
    let before = old.start;
    let number = |new: u32, old: u32| if new == NO_CHANGE { old } else { new };
    let config = Config { kind: number(new.kind, old.kind), start: number(new.start, old.start), error: number(new.error, old.error),
        path: new.path.filter(|path| !path.is_empty()).or(old.path), group: new.group.or(old.group), needs: new.needs.or(old.needs),
        account: account.or(old.account), display: new.display.map(|shown| if shown.is_empty() { name.clone() } else { shown }).or(old.display) };
    check_display(&world, Some(id), &name, config.display.as_deref().unwrap_or(&name))?;
    if world.is_circle(&name, config.needs.as_deref().unwrap_or(&[])) {
        return Err(CIRCULAR);
    }
    let now = config.start;
    let service = world.get(id)?;
    let answer = save(service, |service| service.config = config)?;
    let names = report::names(service);
    drop(world);
    if before != now {
        report::report(report::INFORMATION, kind::SERVICE_START, &names, &[now.to_string()]);
    }
    Ok(answer)
}
/// Ändert etwas und schreibt es auf. Geht das nicht, bleibt alles, wie es war.
fn save(service: &mut Service, work: impl FnOnce(&mut Service)) -> Answer {
    let old = service.settings();
    work(service);
    if let Err(error) = store::save(service, false) {
        service.set_settings(old);
        return Err(error);
    }
    Ok(good())
}
fn extra(id: u32, level: u32) -> Answer {
    let mut world = WORLD.lock();
    let service = world.get(id)?;
    let failure = &service.failure;
    Ok(match level {
        1 => good().maybe(service.about.as_deref()),
        2 => {
            let to = good().number(failure.reset).maybe(failure.message.as_deref()).maybe(failure.command.as_deref()).number(failure.steps.len() as u32);
            failure.steps.as_flattened().iter().fold(to, |to, &number| to.number(number))
        }
        3 => good().number(service.delayed),
        4 => good().number(service.flag),
        5 => good().number(service.sid),
        6 => good().maybe(service.privileges.as_deref()),
        7 => good().number(service.patience),
        // Auslöser und besonderer Schutz: Das hat hier keiner.
        8 | 11 | 12 => good(),
        9 => return Err(INVALID_PARAMETER),
        _ => return Err(INVALID_LEVEL),
    })
}
fn change_extra(id: u32, level: u32, from: &mut Reader) -> Option<Answer> {
    let mut world = WORLD.lock();
    let service = match world.get(id) {
        Ok(service) if service.deleted => return Some(Err(MARKED)),
        Ok(service) => service,
        Err(error) => return Some(Err(error)),
    };
    Some(match level {
        1 | 6 => {
            let text = from.maybe()?.filter(|text| !text.is_empty());
            if text.as_ref().is_some_and(|text| text.len() > 8192) {
                return Some(Err(INVALID_PARAMETER));
            }
            save(service, |service| if level == 1 { service.about = text } else { service.privileges = text })
        }
        2 => {
            let (reset, message, command) = (from.number()?, from.maybe()?, from.maybe()?);
            // `None`: Schritte bleiben, wie sie sind.
            let steps = match from.number()? {
                NO_CHANGE => None,
                count @ 0..=64 => Some((0..count).map(|_| Some([from.number()?, from.number()?])).collect::<Option<Vec<_>>>()?),
                _ => return Some(Err(INVALID_PARAMETER)),
            };
            if steps.iter().flatten().any(|step| step[0] > 3) {
                return Some(Err(INVALID_PARAMETER));
            }
            save(service, |service| {
                let failure = &mut service.failure;
                if let Some(steps) = steps {
                    failure.reset = if steps.is_empty() { 0 } else { reset };
                    failure.steps = steps;
                }
                // Leer heißt löschen, nichts heißt so lassen.
                for (own, new) in [(&mut failure.message, message), (&mut failure.command, command)] {
                    if let Some(new) = new {
                        *own = Some(new).filter(|new| !new.is_empty());
                    }
                }
            })
        }
        3 if service.config.start != 2 => Err(INVALID_PARAMETER),
        3 | 4 | 5 | 7 => {
            let value = from.number()?;
            if level == 5 && !matches!(value, 0 | 1 | 3) {
                return Some(Err(INVALID_PARAMETER));
            }
            save(service, |service| match level {
                3 => service.delayed = (value != 0).into(),
                4 => service.flag = (value != 0).into(),
                5 => service.sid = value,
                _ => service.patience = value,
            })
        }
        8 | 12 => Err(NOT_SUPPORTED),
        9 => Err(INVALID_PARAMETER),
        _ => Err(INVALID_LEVEL),
    })
}

/// Bedient eine Verbindung, bis sie zu ist.
fn talk(pipe: u64) {
    let (mut result, mut who) = ([0; 2], [0u32; 3]);
    let known = unsafe { NtFsControlFile(pipe, 0, 0, 0, &mut result, FSCTL_PIPE_CLIENT, core::ptr::null(), 0, who.as_mut_ptr().cast(), 12) } == Status::SUCCESS;
    let serves = WORLD.lock().is_host(who[0]);
    let room = known && {
        let mut clients = CLIENTS.lock();
        // Ein Dienst muss sich immer melden können, auch wenn andere alles belegen.
        let room = who[1] >= ADMIN || serves || clients.len() < MOST && clients.iter().filter(|&&process| process == who[0]).count() < MOST_EACH;
        if room {
            clients.push(who[0]);
        }
        room
    };
    if room {
        static NUMBER: AtomicU32 = AtomicU32::new(0);
        let mut client = Client { number: NUMBER.fetch_add(1, SeqCst), process: who[0], rank: who[1], account: who[2], open: Open::Nothing };
        while let Some(message) = receive(pipe) {
            let Some(answer) = client.answer(&message) else { break };
            let answer = answer.unwrap_or_else(Writer::new).0;
            // Zu lang ist eine Antwort nie, solange es keine Tausende von Diensten gibt.
            if !send(pipe, if answer.len() <= LONGEST { &answer } else { &[8, 0, 0, 0] }) {
                break;
            }
        }
    }
    unsafe { CloseHandle(pipe) };
}

#[bridge::export]
unsafe extern "system" fn start(_peb: u64) -> u32 {
    const DUPLEX: u32 = 3;
    const INVALID: u64 = u64::MAX;
    const PIPE_CONNECTED: u32 = 535;
    store::prepare();
    let found = store::load_all();
    WORLD.lock().fill(found);
    // Zugriffsliste „keine": Hineinreden darf jeder, was er bekommt, entscheidet `grant`. Anbieten darf den Namen nur das System.
    // SECURITY_DESCRIPTOR mit Fassung 1 und SE_DACL_PRESENT, dann SECURITY_ATTRIBUTES
    let descriptor = [1 | 4 << 16, 0u64, 0, 0, 0];
    let security = [24, descriptor.as_ptr() as u64, 0];
    let name = wide(PIPE);
    // Der Kernel sagt, ob der PC gerade erst angegangen ist.
    let fresh = base::text::slice(GetCommandLineW()).ends_with(&FIRST_START.map(u16::from));
    spawn(start_all);
    spawn(move || tasks::serve(fresh));
    spawn(|| {
        let mut count = 0;
        while count == 0 {
            NyuWaitBreak(&mut count, u32::MAX);
        }
        stop_all();
        ExitProcess(0);
    });
    loop {
        let pipe = CreateNamedPipeW(name.as_ptr(), DUPLEX, 0, 255, 4096, 4096, 0, security.as_ptr());
        if pipe == INVALID {
            // Zu wenig Speicher oder zu viele offen: Gleich ist wieder Platz.
            Sleep(50);
            continue;
        }
        if ConnectNamedPipe(pipe, 0) != 0 || last_error() == PIPE_CONNECTED {
            if !spawn(move || talk(pipe)) {
                CloseHandle(pipe);
            }
        } else {
            CloseHandle(pipe);
        }
    }
}
