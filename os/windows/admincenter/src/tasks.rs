// SPDX-License-Identifier: GPL-2.0-or-later
//! Der Bereich „Aufgabenplaner“. Die Seite selbst zeichnet `aufgabenblatt` in einem eigenen Fenster in diesem hier. Mit der Dienstverwaltung redet
//! ein Helfer, denn sie antwortet manchmal erst nach einer Weile.
use alloc::{boxed::Box, collections::VecDeque, string::{String, ToString}, sync::Arc, vec::Vec};
use aufgabenblatt::{Act, Job, Order, State, Told};
use crate::plan;
use client::Mutex;
use grafik::{Rect, Surface, TextCache};
use gui::PostMessageW;
use rahmen::{clip, files::{self, Ask, Place}, window::{self, Held, Look, Part, Pointer, Program, Setup, Style}, Host};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateThread(security: u64, stack: u64, entry: unsafe extern "system" fn(u64) -> u32, argument: u64, flags: u32, id: u64) -> u64;
    fn CreateEventW(security: u64, manual: i32, set: i32, name: *const u16) -> u64;
    fn SetEvent(event: u64) -> i32;
    fn WaitForSingleObject(handle: u64, time: u32) -> u32;
    fn CloseHandle(handle: u64) -> i32;
    fn GetSystemTimeAsFileTime(time: *mut u64);
    fn FileTimeToLocalFileTime(time: *const u64, local: *mut u64) -> i32;
    fn LocalFree(memory: *mut u8) -> *mut u8;
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn LookupAccountSidW(system: *const u16, sid: *const u8, name: *mut u16, size: *mut u32, domain: *mut u16, domain_size: *mut u32, kind: *mut u32) -> i32;
    fn ConvertStringSidToSidW(text: *const u16, sid: *mut *mut u8) -> i32;
}
#[bridge::import]
#[link(name = "shell32", kind = "raw-dylib")]
extern "system" {
    fn ShellExecuteW(window: u64, verb: *const u16, file: *const u16, arguments: *const u16, folder: *const u16, show: i32) -> nt::SignedWord;
}
/// Dieselbe Seite noch einmal als Administrator
pub const ELEVATE: u32 = 0x8011;
const PROGRAMS: &str = "Programme\0*.exe;*.cmd;*.bat;*.com\0Alle Dateien\0*.*\0";
const TASKS: &str = "Aufgaben\0*.xml\0Alle Dateien\0*.*\0";

type Done = (Order, Result<(), u32>, Option<Vec<Told>>);
struct Inner {
    tasks: Mutex<VecDeque<Order>>,
    done: Mutex<Vec<Done>>,
    wake: u64,
    window: Mutex<u64>,
}
struct Page {
    state: State,
    inner: Arc<Inner>,
    parent: u64,
}
/// Wie das Konto heißt, für das eine Aufgabe läuft
unsafe fn who(text: &str) -> String {
    let Ok(task) = aufgaben::Task::read(text) else { return String::new() };
    let Some(user) = task.user else { return "Alle Angemeldeten".into() };
    if matches!(&user[..], "S-1-5-18" | "S-1-5-19" | "S-1-5-20") {
        return "NyuOS selbst".into();
    }
    let mut sid = core::ptr::null_mut();
    if ConvertStringSidToSidW(gui::wide(&user).as_ptr(), &mut sid) == 0 {
        return user;
    }
    let (mut name, mut size, mut domain, mut domain_size, mut kind) = ([0u16; 257], 257, [0u16; 257], 257, 0);
    let good = LookupAccountSidW(core::ptr::null(), sid, name.as_mut_ptr(), &mut size, domain.as_mut_ptr(), &mut domain_size, &mut kind) != 0;
    LocalFree(sid);
    // Das Konto kann inzwischen gelöscht sein.
    if good { String::from_utf16_lossy(base::text::slice(name.as_ptr())) } else { user }
}
fn carry_out(order: &Order) -> Result<(), u32> {
    const CREATE: u32 = 2;
    const UPDATE: u32 = 4;
    const DISABLE: u32 = 8;
    let units = |text: &str| text.encode_utf16().collect::<Vec<u16>>();
    let to = plan::to;
    plan::ask(match order {
        Order::List => return Ok(()),
        Order::Add(path, text, off) => to(plan::SET, path).text(&units(text)).number(if *off { CREATE | DISABLE } else { CREATE }),
        Order::Set(path, text) => to(plan::SET, path).text(&units(text)).number(UPDATE),
        Order::Rename(path, new) => to(plan::RENAME, path).text(&units(new)),
        Order::Enable(path, on) => to(plan::ENABLE, path).number((*on).into()),
        Order::Run(path) => to(plan::RUN, path).text(&[]).number(1),
        Order::Stop(path) => to(plan::STOP, path),
        Order::Delete(path) => to(plan::DELETE, path),
    }).map(drop)
}
#[bridge::callback]
unsafe extern "system" fn run(own: u64) -> u32 {
    let inner = *Box::from_raw(own as *mut Arc<Inner>);
    loop {
        let task = inner.tasks.lock().pop_front();
        let Some(order) = task else {
            WaitForSingleObject(inner.wake, u32::MAX);
            continue;
        };
        let answer = carry_out(&order);
        // Erst nach dem letzten Auftrag lohnt sich eine neue Liste.
        let all = if inner.tasks.lock().iter().any(|order| *order != Order::List) { Ok(None) } else {
            plan::all().map(|all| Some(all.into_iter().map(|one| Told { who: who(&one.text), path: one.path, text: one.text, state: one.state, result: one.result, last: one.last, next: one.next,
                managed: one.managed, history: one.history }).collect()))
        };
        let (answer, all) = match all {
            Ok(all) => (answer, all),
            Err(error) => (answer.and(Err(error)), None),
        };
        inner.done.lock().push((order, answer, all));
        // WM_TIMER: Danach arbeitet das Fenster weiter.
        PostMessageW(*inner.window.lock(), 0x113, 0, 0);
    }
}
impl Page {
    unsafe fn job(&mut self, window: u64, job: Job) {
        match job {
            Job::Order(order) => {
                let mut tasks = self.inner.tasks.lock();
                // Nachsehen reicht einmal.
                if order != Order::List || !tasks.contains(&order) {
                    tasks.push_back(order);
                }
                drop(tasks);
                SetEvent(self.inner.wake);
            }
            Job::Program(new) => {
                let caption = if new { "Neue Aufgabe: Was soll starten?" } else { "Programm suchen" };
                if let Some(path) = files::ask(window, &Ask { caption, filter: PROGRAMS, index: 1, name: "", ending: None, folder: Place::Documents }) {
                    self.state.program(new, &path);
                }
            }
            Job::Save(name, text) => if let Some(path) = files::ask(window, &Ask { caption: "Aufgabe sichern", filter: TASKS, index: 1, name: &name, ending: Some("xml"), folder: Place::Documents }) {
                // UTF-16 mit Kennung davor, wie im Kopf der Beschreibung steht
                let data: Vec<u8> = [0xfeff].into_iter().chain(text.encode_utf16()).flat_map(u16::to_le_bytes).collect();
                self.state.note = Some((if files::write(&path, &data).is_ok() { "Aufgabe gesichert" } else { "Dort ließ sich die Datei nicht speichern." }.to_string(), None));
            },
            Job::Load => if let Some(path) = files::ask(window, &Ask { caption: "Aufgabe einlesen", filter: TASKS, index: 1, name: "", ending: None, folder: Place::Documents }) {
                match files::read(&path, 1 << 20) {
                    Ok(data) => self.state.load(&path, &data),
                    Err(_) => self.state.note = Some(("Diese Datei ließ sich nicht lesen.".into(), None)),
                }
            },
            Job::Copy(text) => _ = clip::copy(window, &text),
            Job::Paste => self.state.insert(&clip::paste(window)),
            Job::Leave => _ = PostMessageW(self.parent, crate::firewall::LEAVE, 0, 0),
            Job::Automation(name) => {
                let (program, words) = (gui::wide(&rahmen::beside("Automationen.exe")), gui::wide(&alloc::format!("/zeige \"{name}\"")));
                if ShellExecuteW(window, core::ptr::null(), program.as_ptr(), words.as_ptr(), core::ptr::null(), 1) <= 32 {
                    self.state.note = Some(("„Automationen“ ließ sich nicht öffnen.".into(), None));
                }
            }
            Job::Elevate => _ = PostMessageW(self.parent, ELEVATE, 0, 0),
        }
    }
}
impl Program for Page {
    fn draw(&mut self, look: &Look, image: &mut Surface, cache: &mut TextCache) {
        (self.state.base.scale, self.state.base.tint) = (look.scale, look.tint);
        self.state.draw(image, cache);
    }
    fn part(&self, _x: i32, _y: i32) -> Part {
        Part::Inside
    }
    fn point_at(&mut self, _part: Option<Part>) {}
    fn press(&mut self, x: i32, y: i32, _held: Held) {
        self.state.press(x, y);
    }
    fn release(&mut self, x: i32, y: i32) {
        self.state.release(x, y);
    }
    fn hover(&mut self, x: i32, y: i32) -> bool {
        self.state.hover(x, y)
    }
    fn leave(&mut self) {
        self.state.base.hot = None;
    }
    fn wheel(&mut self, delta: i32, x: i32, _y: i32, _held: Held) {
        self.state.wheel(delta, x);
    }
    fn key(&mut self, code: u32, held: Held) -> bool {
        // Alt gehört dem Fenster darüber.
        !held.alt && self.state.key(code, held.ctrl, held.shift)
    }
    fn letter(&mut self, c: char) {
        self.state.insert(c.encode_utf8(&mut [0; 4]));
    }
    fn pointer(&self, x: i32, y: i32) -> Pointer {
        if let Some(Act::Field(_)) = self.state.base.at(x, y) { Pointer::Text } else { Pointer::Arrow }
    }
    fn set_time(&mut self, now: u64) {
        let (mut time, mut local) = (0, 0);
        unsafe {
            GetSystemTimeAsFileTime(&mut time);
            FileTimeToLocalFileTime(&time, &mut local);
        }
        // Von 1601 bis 1970
        self.state.now = (local / 10_000_000) as i64 - 11_644_473_600;
        self.state.zone = (local as i64 - time as i64) / 10_000_000;
        self.state.set_time(now);
    }
    fn next(&self) -> u32 {
        self.state.base.next()
    }
    fn work(&mut self, window: u64) {
        unsafe {
            *self.inner.window.lock() = window;
            self.state.alone = gui::size(self.parent).right < crate::ui::NARROW;
            let done = core::mem::take(&mut *self.inner.done.lock());
            done.into_iter().for_each(|(order, answer, all)| self.state.answered(order, answer, all));
            for job in core::mem::take(&mut self.state.jobs) {
                self.job(window, job);
            }
        }
    }
}
/// Legt die Seite in das Fenster, 0 = es ging nicht.
pub unsafe fn open(parent: u64, place: Rect) -> u64 {
    let inner = Arc::new(Inner { tasks: Mutex::new(VecDeque::new()), done: Mutex::new(Vec::new()), wake: CreateEventW(0, 0, 0, core::ptr::null()), window: Mutex::new(0) });
    let own = Box::into_raw(Box::new(inner.clone()));
    let thread = CreateThread(0, 0, run, own as u64, 0, 0);
    if thread == 0 {
        drop(Box::from_raw(own));
        return 0;
    }
    CloseHandle(thread);
    let setup = Setup { class: "NyuAufgaben", name: "Aufgabenplaner", size: (400, 300), least: (0, 0), drops: false, prepare: |line| line };
    let mut state = State::default();
    state.admin = crate::user::is_admin();
    window::open(&setup, Host::new(), Style::Inside(parent, place), Box::new(Page { state, inner, parent }), "")
}
