// SPDX-License-Identifier: GPL-2.0-or-later
//! „Automationen“: Was zu sehen ist, steht in `ablaufblatt`, wie ein Lauf geht, in `ablauf`. Hier geschieht es wirklich.
//! Mit `/schalte an KONTO NAME` schaltet das Admin Center eine ein oder aus.
//! Mit `/zeige NAME` öffnet es gleich eine davon. Mit `/lauf NAME` läuft eine Automation ohne Fenster, so startet sie die Aufgabenplanung. Mit `/wache` wartet das Programm auf neue Dateien,
//! Datenträger und Programme.
#![no_std]
#![no_main]
#![allow(clippy::missing_safety_doc)]
extern crate alloc;

mod guard;
mod owner;
#[path = "../../dienste/src/plan.rs"]
#[allow(dead_code)]
mod plan;
mod planner;
mod real;
mod store;
mod sys;
#[path = "../../dienste/src/wire.rs"]
#[allow(dead_code)]
mod wire;

use ablauf::{run::{Begin, Event}, Flow};
use ablaufblatt::{view, Act, Job, State};
use alloc::{boxed::Box, format, string::String, sync::Arc, vec::Vec};
use blatt::base::BAR;
use client::{kernel32::*, Mutex};
use core::sync::atomic::{AtomicBool, Ordering};
use grafik::{Surface, TextCache};
use gui::{wide, *};
use planner::Planner;
use rahmen::{clip, files::{self, Ask, Place}, window::{rest_of_line, run_with, Held, Look, Part, Pointer, Program, Setup}};
use real::{Done, Order};
use store::Store;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn ExitProcess(code: u32) -> !;
}
const NAME: &str = "Automationen";
const FILTER: &str = "Automationen\0*.ablauf\0Alle Dateien\0*.*\0";
const PROGRAMS: &str = "Programme\0*.exe;*.cmd;*.bat;*.com\0Alle Dateien\0*.*\0";

enum Told {
    Event(Event),
    Done(Box<Done>),
}
/// Ein Lauf, dem das Fenster zusieht
struct Trial {
    file: String,
    flow: Flow,
    begin: Option<Begin>,
    dry: bool,
    window: u64,
    stop: AtomicBool,
    told: Mutex<Vec<Told>>,
}
#[bridge::callback]
unsafe extern "system" fn try_out(own: u64) -> u32 {
    let trial = *Box::from_raw(own as *mut Arc<Trial>);
    let tell = |told: Told| {
        trial.told.lock().push(told);
        // WM_TIMER: Danach arbeitet das Fenster weiter.
        PostMessageW(trial.window, 0x113, 0, 0);
    };
    let done = real::carry_out(&Store::new(), Order { file: &trial.file, flow: &trial.flow, begin: trial.begin.clone(), dry: trial.dry, window: trial.window }, &trial.stop, &|event| tell(Told::Event(event)));
    tell(Told::Done(Box::new(done)));
    0
}
struct Automations {
    state: State,
    store: Store,
    planner: Planner,
    trial: Option<Arc<Trial>>,
    /// Eine Datei zum Einlesen oder `/zeige NAME`
    opens: Option<String>,
    looked: u64,
    said: bool,
}
unsafe fn say(window: u64, text: &str) {
    MessageBoxW(window, wide(text).as_ptr(), wide(NAME).as_ptr(), 0x30);
}
impl Automations {
    unsafe fn new() -> Self {
        let mut store = Store::new();
        let (autos, history) = store.read();
        let mut state = State::new(autos, history);
        (state.now, state.downloads, state.documents) = (sys::now(), sys::downloads(), files::folder(Place::Documents));
        Automations { state, store, planner: Planner::start(), trial: None, opens: None, looked: 0, said: false }
    }
    unsafe fn save(&mut self, window: u64) {
        if !self.state.changed {
            return;
        }
        match self.store.write(&mut self.state.autos, &mut self.state.history) {
            Ok(()) => (self.state.changed, self.said) = (false, false),
            Err(code) if !self.said => {
                self.said = true;
                say(window, &format!("Deine Änderungen ließen sich nicht speichern. „Automationen“ versucht es weiter.\n\nFehler {code}"));
            }
            Err(_) => {}
        }
    }
    unsafe fn begin(&mut self, window: u64, file: String, begin: Option<Begin>, dry: bool) {
        let Some(auto) = self.state.autos.iter().find(|auto| auto.file == file) else { return };
        let trial = Arc::new(Trial { file, flow: auto.flow.clone(), begin, dry, window, stop: AtomicBool::new(false), told: Mutex::new(Vec::new()) });
        let own = Box::into_raw(Box::new(trial.clone()));
        let thread = sys::CreateThread(0, 0, try_out, own as u64, 0, 0);
        if thread == 0 {
            drop(Box::from_raw(own));
            return say(window, "Der Lauf ließ sich nicht starten.");
        }
        CloseHandle(thread);
        self.trial = Some(trial);
    }
    unsafe fn read_in(&mut self, path: &str) {
        match files::read(path, 4 << 20) {
            Ok(data) => self.state.loaded(&String::from_utf8_lossy(&data)),
            Err(_) => self.state.say("Diese Datei ließ sich nicht lesen."),
        }
    }
    unsafe fn job(&mut self, window: u64, job: Job) {
        match job {
            Job::Load => if let Some(path) = files::ask(window, &Ask { caption: "Automation einlesen", filter: FILTER, index: 1, name: "", ending: None, folder: Place::Documents }) {
                self.read_in(&path);
            },
            Job::Export(name, text) => if let Some(path) = files::ask(window, &Ask { caption: "Automation sichern", filter: FILTER, index: 1, name: &ablauf::place::clean(&name), ending: Some("ablauf"), folder: Place::Documents }) {
                self.state.say(if files::write(&path, text.as_bytes()).is_ok() { "Gesichert" } else { "Dort ließ sich die Datei nicht speichern." });
            },
            Job::Folder(id, name) => if let Some(path) = sys::ask_folder(window) {
                self.state.chosen(id, name, &path);
            },
            Job::Program(id, name) => if let Some(path) = files::ask(window, &Ask { caption: "Was soll es sein?", filter: PROGRAMS, index: 1, name: "", ending: None, folder: Place::Documents }) {
                self.state.chosen(id, name, &path);
            },
            Job::Run { file, dry, only } => self.begin(window, file, only.map(|(id, bag)| Begin::Only(id, bag)), dry),
            Job::Again(file) => {
                let failed = self.state.autos.iter().find(|auto| auto.file == file).and_then(|auto| auto.report.as_ref()).map(|report| report.failures.iter().map(|one| (one.node, one.bag.clone())).collect::<Vec<_>>());
                self.begin(window, file, failed.map(Begin::Again), false);
            }
            Job::Stop => if let Some(trial) = &self.trial {
                trial.stop.store(true, Ordering::Relaxed);
            },
            Job::Copy(text) => _ = clip::copy(window, &text),
            Job::Paste => self.state.insert(&clip::paste(window)),
        }
    }
    unsafe fn follow(&mut self) {
        let Some(trial) = &self.trial else { return };
        let told = core::mem::take(&mut *trial.told.lock());
        let file = trial.file.clone();
        for one in told {
            match one {
                Told::Event(event) => self.state.event(event),
                Told::Done(done) => {
                    self.state.ended(&file, done.report, done.line);
                    self.trial = None;
                }
            }
        }
    }
}
impl Program for Automations {
    fn draw(&mut self, look: &Look, image: &mut Surface, cache: &mut TextCache) {
        let base = &mut self.state.base;
        (base.scale, base.tint, base.front, base.maximized) = (look.scale, look.tint, look.front, look.maximized);
        self.state.draw(image, cache);
    }
    fn part(&self, x: i32, y: i32) -> Part {
        match self.state.base.at(x, y) {
            Some(Act::Minimize) => Part::Minimize,
            Some(Act::Maximize) => Part::Maximize,
            Some(Act::Close) => Part::Close,
            None if self.state.base.scale.from(y) < BAR => Part::Title,
            _ => Part::Inside,
        }
    }
    fn point_at(&mut self, part: Option<Part>) {
        self.state.base.hot = match part {
            Some(Part::Minimize) => Some(Act::Minimize),
            Some(Part::Maximize) => Some(Act::Maximize),
            Some(Part::Close) => Some(Act::Close),
            _ => None,
        };
    }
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
    fn wheel(&mut self, delta: i32, x: i32, y: i32, held: Held) {
        self.state.wheel(delta, x, y, held.shift);
    }
    fn key(&mut self, code: u32, held: Held) -> bool {
        self.state.key(code, held.ctrl, held.shift, held.alt)
    }
    fn letter(&mut self, c: char) {
        self.state.letter(c);
    }
    fn context(&mut self, x: i32, y: i32) {
        self.state.context(x, y);
    }
    fn pointer(&self, x: i32, y: i32) -> Pointer {
        if view::is_text(self.state.base.at(x, y), &self.state) { Pointer::Text } else { Pointer::Arrow }
    }
    fn set_time(&mut self, now: u64) {
        self.state.now = sys::now();
        self.state.set_time(now);
    }
    fn next(&self) -> u32 {
        self.state.next()
    }
    fn start(&mut self, line: &str) {
        if !line.trim().is_empty() {
            self.opens = Some(line.trim().into());
        }
    }
    fn work(&mut self, window: u64) {
        unsafe {
            if let Some(what) = self.opens.take() {
                match what.strip_prefix("/zeige ") {
                    Some(file) => self.state.show_file(file.trim().trim_matches('"')),
                    None => self.read_in(what.trim_matches('"')),
                }
            }
            self.follow();
            // Erst speichern: Ein Lauf braucht die Datei, und eine neue Automation hat vorher noch keine.
            if !self.state.is_dragging() {
                self.save(window);
            }
            for job in core::mem::take(&mut self.state.jobs) {
                self.job(window, job);
            }
            let now = self.state.base.tick;
            if now >= self.looked + 1000 {
                self.looked = now;
                if self.trial.is_none() && !self.state.is_busy() && !self.state.changed && self.store.is_old() {
                    let (autos, history) = self.store.read();
                    self.state.load(autos, history);
                }
                if !self.state.changed {
                    self.planner.tell(&self.state.autos, self.state.now);
                }
                if let Some(text) = self.planner.said() {
                    self.state.say(&text);
                }
            }
        }
    }
    fn close(&mut self, window: u64) -> bool {
        self.state.leave();
        unsafe {
            if self.trial.as_ref().is_some_and(|trial| !trial.dry) && MessageBoxW(window, wide("Eine Automation läuft noch. Trotzdem schließen?").as_ptr(), wide(NAME).as_ptr(), 0x34) != 6 {
                return false;
            }
            self.save(window);
            // Ging es nicht, bleibt das Fenster offen, dann ist nichts verloren.
            if self.state.changed && MessageBoxW(window, wide("Deine letzten Änderungen sind nicht gespeichert. Trotzdem schließen?").as_ptr(), wide(NAME).as_ptr(), 0x34) != 6 {
                return false;
            }
            self.planner.finish(&self.state.autos, self.state.now);
        }
        true
    }
}
/// Eine Automation ohne Fenster, gestartet von der Aufgabenplanung
unsafe fn run_alone(file: &str) -> u32 {
    let store = Store::new();
    static NEVER: AtomicBool = AtomicBool::new(false);
    // Darf sie etwas davon noch nicht, wartet sie auf den Benutzer.
    let Some(auto) = store.one(file).filter(|auto| auto.is_ready()) else { return 1 };
    let done = real::carry_out(&store, Order { file, flow: &auto.flow, begin: Some(Begin::Start(ablauf::Bag::default())), dry: false, window: 0 }, &NEVER, &|_| {});
    u32::from(done.report.failed > 0)
}
/// `an 1000 Name`: schaltet die Automation dieses Kontos ein und plant sie. So macht es das Admin Center. Zurück kommt 0 oder die Fehlernummer.
unsafe fn switch(rest: &str) -> Option<u32> {
    let (word, rest) = rest.trim().split_once(' ')?;
    let (id, file) = rest.trim().split_once(' ')?;
    let (id, on) = (id.parse::<u32>().ok()?, match word { "an" => true, "aus" => false, _ => return None });
    let file = file.trim().trim_matches('"');
    // Der Name führt sonst aus dem Ordner heraus.
    if file.is_empty() || file.contains(['\\', '/', ':']) {
        return None;
    }
    let owner = owner::owners().into_iter().find(|owner| owner.id == id)?;
    let mut store = Store::at(&owner.local);
    const NOT_THERE: u32 = 2;
    let Some(mut auto) = store.one(file) else { return Some(NOT_THERE) };
    // Erlauben muss es der, dem sie gehört, und zwar im Fenster.
    if on && (!auto.missing().is_empty() || auto.flow.problem().is_some()) {
        return None;
    }
    auto.on = on;
    if let Err(code) = store.stand(&auto) {
        return Some(code);
    }
    let autos = store.read().0;
    Some(planner::plan_for(&owner, &autos, sys::now()).err().unwrap_or(0))
}
#[bridge::export]
pub unsafe extern "system" fn start(_peb: u64) -> u32 {
    let line = rest_of_line();
    let line = line.trim();
    if line.eq_ignore_ascii_case("/wache") {
        ExitProcess(guard::run());
    }
    if let Some(rest) = line.strip_prefix("/schalte ") {
        ExitProcess(switch(rest).unwrap_or(87));
    }
    if let Some(file) = line.strip_prefix("/lauf ") {
        ExitProcess(run_alone(file.trim().trim_matches('"')));
    }
    let setup = Setup { class: "NyuAutomationen", name: NAME, size: view::SIZE, least: view::LEAST, drops: false, prepare: |line| line };
    ExitProcess(run_with(setup, |_| Box::new(Automations::new()), || {}))
}
