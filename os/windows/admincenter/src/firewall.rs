// SPDX-License-Identifier: GPL-2.0-or-later
//! Der Bereich „Firewall“. Die Seite selbst zeichnet `regelblatt` in einem eigenen Fenster in diesem hier. Alles, was sie wissen oder ändern will,
//! fragt ein Helfer beim Kernel, denn bei einer Karte wartet der Aufruf, bis der Benutzer antwortet.
use alloc::{boxed::Box, collections::VecDeque, string::String, sync::Arc, vec, vec::Vec};
use client::Mutex;
use grafik::{Rect, Surface, TextCache};
use gui::PostMessageW;
use nt::Status;
use rahmen::{clip, files::{self, Ask, Place}, window::{self, Held, Look, Part, Pointer, Program, Setup, Style}, Host};
use regelblatt::{state::For, Act, Job, Sent, State};

nt::calls!(#[link(name = "ntdll", kind = "raw-dylib")]);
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
}
/// Die Seite will zurück zu den Bereichen.
pub const LEAVE: u32 = 0x8010;
const PROGRAMS: &str = "Programme\0*.exe\0Alle Dateien\0*.*\0";
const RULES: &str = "Regeln der Firewall\0*.nyuregeln\0Alle Dateien\0*.*\0";
/// So lang ist eine Antwort höchstens, bevor ein zweiter Versuch nötig ist. Ändern darf immer nur der erste.
const ANSWER: usize = 1 << 16;

struct Inner {
    tasks: Mutex<VecDeque<(Sent, String)>>,
    done: Mutex<Vec<(Sent, Result<String, String>)>>,
    wake: u64,
    window: Mutex<u64>,
}
struct Page {
    state: State,
    inner: Arc<Inner>,
    parent: u64,
}
unsafe fn order(text: &str) -> Result<String, Status> {
    let (mut buffer, mut needed) = (vec![0u8; ANSWER], 0);
    let mut status = NyuOrderFirewall(text.as_ptr(), text.len() as u32, buffer.as_mut_ptr(), buffer.len() as u32, &mut needed);
    if status == Status::BUFFER_TOO_SMALL {
        buffer.resize(needed as usize + 4096, 0);
        status = NyuOrderFirewall(text.as_ptr(), text.len() as u32, buffer.as_mut_ptr(), buffer.len() as u32, &mut needed);
    }
    if status != Status::SUCCESS {
        return Err(status);
    }
    buffer.truncate(needed as usize);
    Ok(String::from_utf8(buffer).unwrap_or_default())
}
/// Was dem Benutzer zu sagen ist. Leer, wenn er selbst Nein gesagt hat
fn problem(status: Status) -> String {
    match status {
        Status::CANCELLED => "",
        Status::DEVICE_BUSY => "Beantworte erst die Frage, die schon offen ist.",
        Status::OBJECT_NAME_NOT_FOUND | Status::OBJECT_PATH_NOT_FOUND => "Dieses Programm gibt es nicht mehr.",
        Status::INVALID_PARAMETER => "Mit diesen Angaben geht die Regel nicht.",
        Status::INSUFFICIENT_RESOURCES => "Mehr Regeln passen nicht. Lösche erst eine.",
        Status::IO_DEVICE_ERROR => "Die Regeln lassen sich gerade nicht lesen. Bis dahin ist von außen alles zu.",
        Status::ACCESS_DENIED => "Das darf hier nur das Admin Center selbst. Starte es neu.",
        _ => "Das ließ sich nicht speichern.",
    }.into()
}
#[bridge::callback]
unsafe extern "system" fn run(own: u64) -> u32 {
    let inner = *Box::from_raw(own as *mut Arc<Inner>);
    loop {
        let task = inner.tasks.lock().pop_front();
        let Some((sent, text)) = task else {
            WaitForSingleObject(inner.wake, u32::MAX);
            continue;
        };
        let answer = order(&text).map_err(problem);
        inner.done.lock().push((sent, answer));
        // WM_TIMER: Danach arbeitet das Fenster weiter.
        PostMessageW(*inner.window.lock(), 0x113, 0, 0);
    }
}
impl Page {
    unsafe fn job(&mut self, window: u64, job: Job) {
        match job {
            Job::Order(sent, text) => {
                let mut tasks = self.inner.tasks.lock();
                // Nachsehen reicht einmal, auch wenn der Helfer gerade auf eine Karte wartet.
                if !matches!(sent, Sent::Blocked) && text != "liste" || tasks.iter().all(|task| task.1 != text) {
                    tasks.push_back((sent, text));
                }
                drop(tasks);
                SetEvent(self.inner.wake);
            }
            Job::Program(what) => {
                let caption = if what == For::New { "Regel für ein Programm" } else { "Programm suchen" };
                if let Some(path) = files::ask(window, &Ask { caption, filter: PROGRAMS, index: 1, name: "", ending: None, folder: Place::Documents }) {
                    self.state.program(what, path);
                }
            }
            Job::Save(text) => if let Some(path) = files::ask(window, &Ask { caption: "Regeln sichern", filter: RULES, index: 1, name: "Firewall.nyuregeln", ending: Some("nyuregeln"), folder: Place::Documents }) {
                self.state.note = Some((if files::write(&path, text.as_bytes()).is_ok() { "Regeln gesichert".into() } else { "Dort ließ sich die Datei nicht speichern.".into() }, None));
            },
            Job::Load => if let Some(path) = files::ask(window, &Ask { caption: "Regeln einlesen", filter: RULES, index: 1, name: "", ending: None, folder: Place::Documents }) {
                match files::read(&path, 1 << 20) {
                    Ok(data) => self.state.load(&String::from_utf8_lossy(&data)),
                    Err(_) => self.state.note = Some(("Diese Datei ließ sich nicht lesen.".into(), None)),
                }
            },
            Job::Copy(text) => _ = clip::copy(window, &text),
            Job::Paste => self.state.insert(&clip::paste(window)),
            Job::Leave => _ = PostMessageW(self.parent, LEAVE, 0, 0),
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
            done.into_iter().for_each(|(sent, answer)| self.state.answered(sent, answer));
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
    let setup = Setup { class: "NyuFirewall", name: "Firewall", size: (400, 300), least: (0, 0), drops: false, prepare: |line| line };
    window::open(&setup, Host::new(), Style::Inside(parent, place), Box::new(Page { state: State::default(), inner, parent }), "")
}
