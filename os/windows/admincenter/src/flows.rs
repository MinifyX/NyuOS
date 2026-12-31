// SPDX-License-Identifier: GPL-2.0-or-later
//! Der Bereich „Automationen“. Die Seite selbst zeichnet `laufblatt` in einem eigenen Fenster in diesem hier. Gelesen wird nur, umgeschaltet hat
//! „Automationen.exe“: Dort steht, wie eine Automation gespeichert und eingeplant wird. Beides macht ein Helfer, denn es kann dauern.
use crate::owner::{owners, Owner};
use ablauf::run::Line;
use ablaufblatt::Auto;
use alloc::{boxed::Box, collections::VecDeque, format, string::String, sync::Arc, vec::Vec};
use client::{kernel32::CreateFileW, Mutex};
use core::ptr::null;
use grafik::{Rect, Surface, TextCache};
use gui::{wide, PostMessageW};
use laufblatt::{Act, Job, Order, State, Told};
use rahmen::{files, window::{self, Held, Look, Part, Pointer, Program, Setup, Style}, Host};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateThread(security: u64, stack: u64, entry: unsafe extern "system" fn(u64) -> u32, argument: u64, flags: u32, id: u64) -> u64;
    fn CreateEventW(security: u64, manual: i32, set: i32, name: *const u16) -> u64;
    fn SetEvent(event: u64) -> i32;
    fn WaitForSingleObject(handle: u64, time: u32) -> u32;
    fn CloseHandle(handle: u64) -> i32;
    fn GetExitCodeProcess(process: u64, code: *mut u32) -> i32;
    fn GetSystemTimeAsFileTime(time: *mut u64);
    fn FileTimeToLocalFileTime(time: *const u64, local: *mut u64) -> i32;
}
#[bridge::import]
#[link(name = "shell32", kind = "raw-dylib")]
extern "system" {
    fn ShellExecuteW(window: u64, verb: *const u16, file: *const u16, arguments: *const u16, folder: *const u16, show: i32) -> nt::SignedWord;
    fn ShellExecuteExW(order: *mut [u64; 14]) -> i32;
}
const DENIED: u32 = 5;
const TIMEOUT: u32 = 1460;
/// Größer wird keine Datei, die „Automationen“ selbst schreibt.
const MOST: u64 = 64 << 20;

type All = (Vec<Told>, u32);
type Stamps = Vec<(String, Option<u64>)>;
struct Inner {
    tasks: Mutex<VecDeque<Order>>,
    done: Mutex<Vec<(Order, Result<(), u32>, Option<All>)>>,
    wake: u64,
    window: Mutex<u64>,
}
struct Page {
    state: State,
    inner: Arc<Inner>,
    parent: u64,
}
/// Lässt sich dieser Ordner nicht ansehen, obwohl es ihn gibt?
unsafe fn is_closed(folder: &str) -> bool {
    // FILE_LIST_DIRECTORY, teilen mit allen, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS
    let handle = CreateFileW(wide(folder).as_ptr(), 1, 7, 0, 3, 0x0200_0000, 0);
    if handle == u64::MAX {
        return client::last_error() == DENIED;
    }
    CloseHandle(handle);
    false
}
unsafe fn text(path: &str) -> String {
    files::read(path, MOST).map_or(String::new(), |data| String::from_utf8_lossy(&data).into_owned())
}
fn folder(owner: &Owner) -> String {
    format!(r"{}\NyuOS\Automationen", owner.local)
}
unsafe fn names(owner: &Owner) -> Vec<String> {
    files::names(&format!(r"{}\*.ablauf", folder(owner))).into_iter().filter_map(|name| Some(name.get(..name.len().checked_sub(7)?)?.into())).collect()
}
/// Woran zu erkennen ist, dass sich etwas geändert hat
unsafe fn stamps(owners: &[Owner]) -> Stamps {
    let mut all = Vec::new();
    for owner in owners {
        let folder = folder(owner);
        for file in names(owner) {
            all.extend(["ablauf", "stand", "lauf"].map(|part| format!(r"{folder}\{file}.{part}")));
        }
        all.push(format!(r"{folder}\Verlauf.txt"));
    }
    all.into_iter().map(|path| (path.clone(), files::stamp(&path))).collect()
}
unsafe fn read(owner: &Owner) -> Vec<Told> {
    let folder = folder(owner);
    let history: Vec<Line> = text(&format!(r"{folder}\Verlauf.txt")).lines().filter_map(Line::read).collect();
    names(owner).into_iter().filter_map(|file| {
        let part = |part: &str| text(&format!(r"{folder}\{file}.{part}"));
        let auto = Auto::read(&file, &part("ablauf"), &part("stand"), &part("lauf"))?;
        Some(Told { account: owner.id, who: owner.name.clone(), own: owner.own, auto, history: history.iter().filter(|line| line.file == file).cloned().collect() })
    }).collect()
}
/// Lässt „Automationen“ eine umschalten und einplanen. Unter diesem Fenster hat es dieselben Rechte.
unsafe fn switch(account: u32, file: &str, on: bool) -> Result<(), u32> {
    let program = wide(&rahmen::beside("Automationen.exe"));
    let words = wide(&format!("/schalte {} {account} \"{file}\"", if on { "an" } else { "aus" }));
    // SHELLEXECUTEINFOW: Größe, SEE_MASK_NOCLOSEPROCESS und SEE_MASK_FLAG_NO_UI, Datei, Angaben, SW_HIDE, hinten der Prozess
    let mut order = [0u64; 14];
    (order[0], order[3], order[4]) = (112 | 0x440 << 32, program.as_ptr() as u64, words.as_ptr() as u64);
    if ShellExecuteExW(&mut order) == 0 {
        return Err(client::last_error().max(1));
    }
    let process = order[13];
    let mut code = 1;
    let done = WaitForSingleObject(process, 60_000) == 0 && GetExitCodeProcess(process, &mut code) != 0;
    CloseHandle(process);
    match code {
        _ if !done => Err(TIMEOUT),
        0 => Ok(()),
        code => Err(code),
    }
}
#[bridge::callback]
unsafe extern "system" fn run(own: u64) -> u32 {
    let inner = *Box::from_raw(own as *mut Arc<Inner>);
    let mut kept: Option<(Stamps, All)> = None;
    loop {
        let task = inner.tasks.lock().pop_front();
        let Some(order) = task else {
            WaitForSingleObject(inner.wake, u32::MAX);
            continue;
        };
        let answer = match &order {
            Order::List => Ok(()),
            Order::Switch(account, file, on) => switch(*account, file, *on),
        };
        // Erst nach dem letzten Auftrag lohnt sich eine neue Liste.
        let all = if inner.tasks.lock().iter().any(|order| *order != Order::List) { None } else {
            let (closed, open): (Vec<Owner>, Vec<Owner>) = owners().into_iter().partition(|owner| !owner.own && is_closed(&owner.local));
            // Zuerst nachsehen: Was sich danach ändert, fällt beim nächsten Mal auf.
            let now = stamps(&open);
            if kept.as_ref().is_none_or(|kept| kept.0 != now || kept.1.1 != closed.len() as u32) {
                kept = Some((now, (open.iter().flat_map(|owner| read(owner)).collect(), closed.len() as u32)));
            }
            kept.as_ref().map(|kept| kept.1.clone())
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
            Job::Leave => _ = PostMessageW(self.parent, crate::firewall::LEAVE, 0, 0),
            Job::Elevate => _ = PostMessageW(self.parent, crate::tasks::ELEVATE, 0, 0),
            Job::Open(file) => {
                let (program, words) = (wide(&rahmen::beside("Automationen.exe")), wide(&format!("/zeige \"{file}\"")));
                if ShellExecuteW(window, null(), program.as_ptr(), words.as_ptr(), null(), 1) <= 32 {
                    self.state.note = Some("„Automationen“ ließ sich nicht öffnen.".into());
                }
            }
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
    fn wheel(&mut self, delta: i32, x: i32, _y: i32, _held: Held) {
        self.state.wheel(delta, x);
    }
    fn key(&mut self, code: u32, held: Held) -> bool {
        // Alt gehört dem Fenster darüber.
        !held.alt && self.state.key(code)
    }
    fn letter(&mut self, _c: char) {}
    fn pointer(&self, _x: i32, _y: i32) -> Pointer {
        Pointer::Arrow
    }
    fn set_time(&mut self, now: u64) {
        let (mut time, mut local) = (0, 0);
        unsafe {
            GetSystemTimeAsFileTime(&mut time);
            FileTimeToLocalFileTime(&time, &mut local);
        }
        // Von 1601 bis 1970
        self.state.now = (local / 10_000_000) as i64 - 11_644_473_600;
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
    let inner = Arc::new(Inner { tasks: Mutex::new(VecDeque::new()), done: Mutex::new(Vec::new()), wake: CreateEventW(0, 0, 0, null()), window: Mutex::new(0) });
    let own = Box::into_raw(Box::new(inner.clone()));
    let thread = CreateThread(0, 0, run, own as u64, 0, 0);
    if thread == 0 {
        drop(Box::from_raw(own));
        return 0;
    }
    CloseHandle(thread);
    let setup = Setup { class: "NyuAlleAutomationen", name: "Automationen", size: (400, 300), least: (0, 0), drops: false, prepare: |line| line };
    window::open(&setup, Host::new(), Style::Inside(parent, place), Box::new(Page { state: State::default(), inner, parent }), "")
}
