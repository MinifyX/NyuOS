// SPDX-License-Identifier: GPL-2.0-or-later
//! Der Bereich „Registrierung“. Die Seite zeichnet `eintragsblatt` in einem eigenen Fenster in diesem hier. Gelesen, gesichert und eingetragen wird in
//! einem Helfer, denn ein Zweig mit vielen Schlüsseln braucht seine Zeit.
use crate::hive::Hive;
use alloc::{boxed::Box, collections::VecDeque, format, string::String, sync::Arc, vec::Vec};
use client::Mutex;
use core::mem::take;
use eintragsblatt::{plain_name, Act, Answer, Job, Order, State};
use grafik::{Rect, Surface, TextCache};
use gui::PostMessageW;
use rahmen::{files::{self, Ask, Place}, window::{self, Held, Look, Part, Pointer, Program, Setup, Style}, Host};
use regwerk::{Before, Change, Store};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateThread(security: u64, stack: u64, entry: unsafe extern "system" fn(u64) -> u32, argument: u64, flags: u32, id: u64) -> u64;
    fn CreateEventW(security: u64, manual: i32, set: i32, name: *const u16) -> u64;
    fn SetEvent(event: u64) -> i32;
    fn WaitForSingleObject(handle: u64, time: u32) -> u32;
    fn CloseHandle(handle: u64) -> i32;
    fn GetLocalTime(time: *mut [u16; 8]);
}
const MOST: u64 = 16 << 20;
/// So viele Sicherungen bleiben, die ältesten gehen zuerst.
const KEPT: usize = 50;
/// Diese Datei ist offen, oder sie soll es gleich sein.
static FILE: Mutex<String> = Mutex::new(String::new());

pub fn set_file(path: &str) {
    *FILE.lock() = path.into();
}
/// So steht die offene Datei auf der Befehlszeile, wenn dieselbe Seite noch einmal aufgeht.
pub fn argument() -> String {
    let file = FILE.lock().clone();
    if file.is_empty() { String::new() } else { format!(" \"{file}\"") }
}

struct Inner {
    tasks: Mutex<VecDeque<Order>>,
    done: Mutex<Vec<(Order, Answer)>>,
    wake: u64,
    window: Mutex<u64>,
}
struct Page {
    state: State,
    inner: Arc<Inner>,
    parent: u64,
}
unsafe fn folder() -> String {
    format!("{}\\NyuOS\\Registrierung", rahmen::variable("LOCALAPPDATA"))
}
/// Die Sicherungen, die neueste zuerst. Der Name fängt mit der Zeit an.
unsafe fn saved() -> Vec<String> {
    let folder = folder();
    let mut names = files::names(&format!("{folder}\\*.reg"));
    names.sort_unstable();
    names.iter().rev().map(|name| format!("{folder}\\{name}")).collect()
}
unsafe fn save(name: &str, changes: &[Change]) -> Result<String, u32> {
    let mut time = [0; 8];
    GetLocalTime(&mut time);
    let [year, month, _, day, hour, minute, second, _] = time;
    let path = format!("{}\\{year:04}-{month:02}-{day:02} {hour:02}.{minute:02}.{second:02} {}", folder(), plain_name(name));
    let bytes: Vec<u8> = [0xfeff].into_iter().chain(regwerk::write(changes.iter()).encode_utf16()).flat_map(u16::to_le_bytes).collect();
    files::write(&path, &bytes)?;
    saved().iter().skip(KEPT).for_each(|path| files::remove(path));
    Ok(path)
}
fn look(changes: &[Change]) -> Vec<Before> {
    changes.iter().map(|change| Before::of(&Hive, change)).collect()
}
/// Trägt alles ein, der Reihe nach, und liefert zu jedem den Fehler.
fn enter<'a>(changes: impl Iterator<Item = &'a Change>) -> Vec<u32> {
    changes.map(|change| Hive.change(change).err().unwrap_or(0)).collect()
}
/// `last` ist die letzte Sicherung aus diesem Fenster. Zurück geht es nur damit und nicht mit der Datei: Die könnte ein anderes Programm inzwischen
/// geändert haben, und hier gelten vielleicht die Rechte eines Administrators.
unsafe fn work(order: &Order, last: &mut Option<(String, Vec<Change>)>) -> Answer {
    match order {
        Order::Read(path) => match files::read(path, MOST) {
            Ok(data) => {
                let sheet = regwerk::read(&data);
                let before = sheet.as_ref().map_or_else(Vec::new, |sheet| look(&sheet.changes));
                Answer::Sheet(sheet, before)
            }
            Err(code) => Answer::Failed(code),
        },
        Order::Look(changes) => Answer::Look(look(changes)),
        Order::Write { name, changes } => {
            let plain: Vec<Change> = changes.iter().map(|one| one.1.clone()).collect();
            let back = match regwerk::undo(&Hive, &plain) {
                Ok(back) => back,
                Err(code) => return Answer::Failed(code),
            };
            match save(name, &back) {
                Ok(path) => {
                    *last = Some((path.clone(), back));
                    Answer::Written(path, changes.iter().map(|one| one.0).zip(enter(plain.iter())).collect())
                }
                Err(code) => Answer::Failed(code),
            }
        }
        Order::Restore(path) => match last {
            Some((own, back)) if own == path => Answer::Restored(enter(back.iter()).into_iter().filter(|&code| code != 0).count()),
            _ => Answer::Failed(2),
        },
        Order::List => Answer::List(saved()),
        Order::Forget(path) => {
            files::remove(path);
            Answer::Forgotten
        }
    }
}
#[bridge::callback]
unsafe extern "system" fn run(own: u64) -> u32 {
    let inner = *Box::from_raw(own as *mut Arc<Inner>);
    let mut last = None;
    loop {
        let task = inner.tasks.lock().pop_front();
        let Some(order) = task else {
            WaitForSingleObject(inner.wake, u32::MAX);
            continue;
        };
        let answer = work(&order, &mut last);
        inner.done.lock().push((order, answer));
        // WM_TIMER: Danach arbeitet das Fenster weiter.
        PostMessageW(*inner.window.lock(), 0x113, 0, 0);
    }
}
impl Page {
    unsafe fn job(&mut self, window: u64, job: Job) {
        match job {
            Job::Order(order) => {
                self.inner.tasks.lock().push_back(order);
                SetEvent(self.inner.wake);
            }
            Job::Open => {
                let ask = Ask { caption: "Registrierungsdatei öffnen", filter: "Registrierungsdateien\0*.reg\0Alle Dateien\0*.*\0", index: 1, name: "", ending: None, folder: Place::Documents };
                if let Some(path) = files::ask(window, &ask) {
                    self.state.open(&path);
                }
            }
            Job::Leave => _ = PostMessageW(self.parent, crate::firewall::LEAVE, 0, 0),
            Job::Elevate => _ = PostMessageW(self.parent, crate::tasks::ELEVATE, 0, 0),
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
        self.state.base.hot = None::<Act>;
    }
    fn wheel(&mut self, delta: i32, x: i32, _y: i32, held: Held) {
        self.state.wheel(delta, x, held.shift);
    }
    fn key(&mut self, code: u32, held: Held) -> bool {
        // Alt gehört dem Fenster darüber.
        !held.alt && self.state.key(code, held.ctrl)
    }
    fn letter(&mut self, _c: char) {}
    fn pointer(&self, _x: i32, _y: i32) -> Pointer {
        Pointer::Arrow
    }
    fn set_time(&mut self, now: u64) {
        self.state.set_time(now);
    }
    fn next(&self) -> u32 {
        self.state.base.next()
    }
    fn dropped(&mut self, files: Vec<String>) {
        if let Some(path) = files.first() {
            self.state.open(path);
        }
    }
    fn work(&mut self, window: u64) {
        unsafe {
            *self.inner.window.lock() = window;
            self.state.alone = gui::size(self.parent).right < crate::ui::NARROW;
            let done = take(&mut *self.inner.done.lock());
            for (order, answer) in done {
                self.state.answered(order, answer);
            }
            set_file(self.state.path.as_deref().unwrap_or(""));
            for job in take(&mut self.state.jobs) {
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
    let setup = Setup { class: "NyuRegistrierung", name: "Registrierung", size: (400, 300), least: (0, 0), drops: true, prepare: |line| line };
    let mut state = State::new(crate::user::is_admin());
    let file = FILE.lock().clone();
    if !file.is_empty() {
        state.open(&file);
    }
    window::open(&setup, Host::new(), Style::Inside(parent, place), Box::new(Page { state, inner, parent }), "")
}
/// `regedit /s DATEI`: trägt sofort und ohne Fenster ein, mit den Rechten dessen, der es aufruft. Damit endet das Programm.
pub unsafe fn silent(path: &str) -> u32 {
    let sheet = files::read(path, MOST).ok().and_then(|data| regwerk::read(&data));
    u32::from(sheet.is_none_or(|sheet| !sheet.troubles.is_empty() | enter(sheet.changes.iter()).iter().any(|&code| code != 0)))
}
/// `regedit`: `true` = ohne Fenster, dazu die Datei. Andere Schalter wie `/e` gibt es hier nicht.
pub fn regedit(line: &str) -> Option<(bool, &str)> {
    let (mut rest, mut quiet) = (line.trim(), false);
    while let Some(after) = rest.strip_prefix(['/', '-']) {
        let (word, more) = after.split_once(' ').unwrap_or((after, ""));
        match &word.to_lowercase()[..] {
            "s" => quiet = true,
            // Mehrere Fenster zugleich gehen immer.
            "m" => {}
            _ => return None,
        }
        rest = more.trim_start();
    }
    Some((quiet, rest.trim_matches('"')))
}
