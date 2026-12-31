// SPDX-License-Identifier: GPL-2.0-or-later
//! „Editor“: Texte in Tabs, Suchen und Ersetzen mit Bausteinen und eine Vorschau für Markdown. Was zu sehen ist und was ein Klick bewirkt,
//! steht in `schreibblatt`. Hier sind Dateien, Zwischenablage und Drucker.
#![no_std]
#![no_main]
#![allow(clippy::missing_safety_doc)]
extern crate alloc;

use alloc::{boxed::Box, format, string::String, vec::Vec};
use core::{mem::take, ptr::null, sync::atomic::{AtomicU32, Ordering::Relaxed}};
use grafik::{Surface, TextCache};
use gui::wide;
use rahmen::{clip, files::{self, Ask, Place}, float::Float, paper, variable, window::{at_pointer, open, raise, run_with, Held, Look, Part, Pointer, Program, Setup, Style}, Host};
use schreibblatt::{sheet::BAR, state::{Act, Job, State, Tab}, view, HEIGHT, WIDTH};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn ExitProcess(code: u32) -> !;
    fn GetLocalTime(parts: *mut [u16; 8]);
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn PostMessageW(window: u64, message: u32, first: u64, second: i64) -> i32;
    fn GetCursorPos(point: *mut grafik::Point) -> i32;
}
#[bridge::import]
#[link(name = "shell32", kind = "raw-dylib")]
extern "system" {
    fn ShellExecuteW(window: u64, verb: *const u16, file: *const u16, arguments: *const u16, folder: *const u16, show: i32) -> nt::SignedWord;
}
/// Größere Dateien öffnet er nicht, sie stehen ganz im Speicher.
const MOST: u64 = 512 << 20;
/// Fenster haben Nummern ab 0, bis hierher.
const WINDOWS: u32 = 32;
const SETUP: Setup = Setup { class: "NyuEditorText", name: "Editor", size: (WIDTH, HEIGHT), least: (420, 300), drops: true, prepare: path };
/// Welche Fenster offen sind, je ein Bit
static OPEN: AtomicU32 = AtomicU32::new(0);
/// Ungespeichertes aus einem Fenster, das zuging, während andere noch offen waren. Eines davon übernimmt es, danach darf die Sicherung dazu weg.
static LEFT: client::Mutex<Vec<(u32, Vec<Tab>)>> = client::Mutex::new(Vec::new());
const KINDS: &str = "Textdatei (*.txt)\0*.txt\0Markdown (*.md)\0*.md\0Alle Dateien (*.*)\0*.*\0";

struct Editor {
    state: State,
    number: u32,
    host: Host,
    /// Weitere Fenster vom letzten Mal, die noch aufgehen
    others: Vec<u32>,
    /// Ein herausgezogener Tab am Zeiger, daneben seine Ecke ab dem Zeiger
    loose: Option<(Float, (i32, i32))>,
}

unsafe fn place(name: &str) -> String {
    format!(r"{}\NyuOS\Editor\{name}", variable("LOCALAPPDATA"))
}
/// Hierin steht, was in diesem Fenster offen ist.
fn list(number: u32) -> String {
    if number == 0 { "sitzung.txt".into() } else { format!("sitzung-{number}.txt") }
}
/// Und hier alles davon, was noch in keiner Datei ist.
fn kept(number: u32, id: u32) -> String {
    if number == 0 { format!("text-{id}.txt") } else { format!("text-{number}-{id}.txt") }
}
/// Gehört diese Sicherung zu diesem Fenster?
fn is_of(name: &str, number: u32) -> bool {
    let name = name.to_ascii_lowercase();
    let Some(rest) = name.strip_prefix("text-").and_then(|rest| rest.strip_suffix(".txt")) else { return false };
    match rest.split_once('-') {
        Some((window, _)) => window.parse() == Ok(number),
        None => number == 0,
    }
}
/// Räumt auf, was von einem Fenster nicht mehr gebraucht wird.
unsafe fn clean(number: u32, needed: &[String]) {
    for name in files::names(&place("text-*.txt")) {
        if is_of(&name, number) && !needed.iter().any(|other| name.eq_ignore_ascii_case(other)) {
            files::remove(&place(&name));
        }
    }
}
/// Dieses Fenster gibt es nicht mehr, auch nicht beim nächsten Mal.
unsafe fn forget(number: u32) {
    files::remove(&place(&list(number)));
    clean(number, &[]);
}
impl Editor {
    unsafe fn new(host: Host, number: u32) -> Editor {
        let mut state = State::new();
        if let Ok(list) = files::read(&place(&list(number)), 1 << 24) {
            state.restore(&String::from_utf8_lossy(&list), |id| String::from_utf8(files::read(&place(&kept(number, id)), MOST).ok()?).ok());
        }
        Editor::with(state, host, number)
    }
    fn with(state: State, host: Host, number: u32) -> Editor {
        OPEN.fetch_or(1 << number, Relaxed);
        Editor { state, number, host, others: Vec::new(), loose: None }
    }
    /// Alle Fenster vom letzten Mal. Das erste öffnet die anderen.
    unsafe fn all(host: Host) -> Editor {
        let names = files::names(&place("sitzung*.txt"));
        let mut numbers = (0..WINDOWS).filter(|&number| names.iter().any(|name| name.eq_ignore_ascii_case(&list(number))));
        let mut first = Editor::new(host, numbers.next().unwrap_or(0));
        first.others = numbers.collect();
        first
    }
    /// Macht aus dem herausgezogenen Tab ein eigenes Fenster.
    unsafe fn part(&mut self, window: u64, tab: Tab) {
        let used = OPEN.load(Relaxed);
        let Some(number) = (0..WINDOWS).find(|number| used & 1 << number == 0) else {
            self.state.adopt(alloc::vec![tab]);
            return self.state.say("Mehr Fenster gehen nicht");
        };
        let mut new = Editor::with(self.state.beside(tab), self.host, number);
        // Erst sichert das neue Fenster den Text, dann gibt ihn dieses her. Dazwischen steht er doppelt da, aber er fehlt nie.
        if new.keep() {
            self.keep();
        }
        if open(&SETUP, self.host, Style::Next(at_pointer(window, &SETUP, self.host)), Box::new(new), "") == 0 {
            self.state.say("Das Fenster ließ sich nicht öffnen");
        }
    }
    /// Zeigt am Zeiger, was gerade herausgezogen ist.
    unsafe fn carry(&mut self) {
        let Some(name) = self.state.loose() else { return self.loose = None };
        let mut at = grafik::Point { x: 0, y: 0 };
        GetCursorPos(&mut at);
        if let Some((float, corner)) = &mut self.loose {
            return float.move_to((at.x + corner.0, at.y + corner.1));
        }
        // WS_EX_TRANSPARENT: Die Maus bleibt bei diesem Fenster.
        let Some(mut float) = Float::new(self.host, 0x20, false) else { return };
        if let Some((pixels, size, corner)) = view::loose(&self.state, name, float.scale(), &mut TextCache::new()) {
            let percent = self.host.window_percent();
            let corner = (corner.0 * percent / 100, corner.1 * percent / 100);
            float.show((at.x + corner.0, at.y + corner.1), size, &pixels);
            self.loose = Some((float, corner));
        }
    }
    unsafe fn open(&mut self, path: &str) {
        match files::read(path, MOST) {
            Ok(bytes) => self.state.opened(path, &bytes, files::stamp(path).unwrap_or(0)),
            // Es gibt sie noch nicht, dann legt das erste Speichern sie an.
            Err(2) => self.state.opened(path, &[], 0),
            Err(code) => self.state.unreadable(path, code),
        }
    }
    /// Sichert alles, was noch in keiner Datei steht. Erst die Texte, dann die Liste, so fehlt nie einer, der darin vorkommt.
    unsafe fn keep(&mut self) -> bool {
        let (list, texts) = self.state.keep();
        let good = texts.iter().all(|(id, text)| files::write(&place(&kept(self.number, *id)), text.as_bytes()).is_ok()) && files::write(&place(&crate::list(self.number)), list.as_bytes()).is_ok();
        if !good {
            self.state.not_kept();
            return false;
        }
        let needed: Vec<String> = self.state.tabs.iter().filter(|tab| tab.doc.is_changed()).map(|tab| kept(self.number, tab.id)).collect();
        clean(self.number, &needed);
        true
    }
    /// Öffnet, worauf ein Link in der Vorschau zeigt. Programme startet er nie: Der Text kann von irgendwem sein.
    unsafe fn follow(&mut self, window: u64, link: &str) {
        let small = link.to_ascii_lowercase();
        let known = |endings: &[&str]| endings.iter().any(|ending| small.ends_with(ending));
        if ["https://", "http://", "mailto:"].iter().any(|start| small.starts_with(start)) {
            return self.shell(window, link);
        }
        let folder = self.state.tab().path.as_deref().and_then(|path| path.rsplit_once('\\')).map(|parts| String::from(parts.0));
        // Ein Pfad im Netz würde sich dort anmelden, und ein `:` ist irgendeine andere Adresse.
        let Some(folder) = folder.filter(|_| !link.contains(':') && !link.starts_with(['/', '\\', '#'])) else { return self.state.say("Dieser Link führt nirgends hin") };
        let path = files::full(&format!(r"{folder}\{}", link.replace('/', "\\").replace("%20", " ")));
        if known(&[".md", ".txt"]) {
            self.open(&path);
        } else if known(&[".png", ".jpg", ".jpeg", ".gif", ".bmp", ".webp"]) {
            self.shell(window, &path);
        } else {
            self.state.say("Solche Dateien öffnet der Editor nicht");
        }
    }
    unsafe fn shell(&mut self, window: u64, what: &str) {
        if ShellExecuteW(window, wide("open").as_ptr(), wide(what).as_ptr(), null(), null(), 1) <= 32 {
            self.state.say("Das ließ sich nicht öffnen");
        }
    }
    unsafe fn job(&mut self, window: u64, job: Job) {
        match job {
            Job::Open => if let Some(path) = files::ask(window, &Ask { caption: "Öffnen", filter: KINDS, index: 3, name: "", ending: None, folder: Place::Documents }) {
                self.open(&path);
            },
            Job::OpenPath(path) => self.open(&path),
            Job::Load(id, path) => match files::read(&path, MOST) {
                Ok(bytes) => self.state.loaded(id, &bytes, files::stamp(&path).unwrap_or(0)),
                Err(_) => self.state.missing(id),
            },
            Job::Save { id, path, name, bytes } => {
                let asked = || {
                    let index = if name.ends_with(".txt") { 1 } else if name.ends_with(".md") { 2 } else { 3 };
                    files::ask(window, &Ask { caption: "Speichern unter", filter: KINDS, index, name: &name, ending: Some("txt"), folder: Place::Documents })
                };
                let Some(path) = path.or_else(asked) else { return self.state.not_saved() };
                match files::write(&path, &bytes) {
                    Ok(()) => self.state.saved(id, &path, files::stamp(&path).unwrap_or(0)),
                    Err(code) => self.state.unsaved(&path, code),
                }
            }
            Job::Copy(text) => if !clip::copy(window, &text) {
                self.state.say("Kopieren ging nicht");
            },
            Job::Paste => {
                let text = clip::paste(window);
                if !text.is_empty() {
                    self.state.insert(&text);
                }
            }
            Job::Now => {
                let mut time = [0; 8];
                GetLocalTime(&mut time);
                let [year, month, _, day, hour, minute, ..] = time;
                self.state.insert(&format!("{hour:02}:{minute:02} {day:02}.{month:02}.{year}"));
            }
            Job::Print(name, text) => match paper::print(window, &name, &text) {
                Ok(true) => self.state.say("Gedruckt"),
                Ok(false) => {}
                Err(code) => self.state.fail("Nicht gedruckt", "Der Drucker hat den Auftrag nicht angenommen.", code),
            },
            Job::Link(link) => self.follow(window, &link),
            Job::Look(list) => for (id, path) in list {
                self.state.seen(id, files::stamp(&path));
            },
            Job::Keep => _ = self.keep(),
            // WM_CLOSE. Erst danach darf das Fenster weg sein, hier arbeitet es noch.
            Job::Quit => _ = PostMessageW(window, 0x10, 0, 0),
        }
    }
}
impl Program for Editor {
    fn draw(&mut self, look: &Look, image: &mut Surface, cache: &mut TextCache) {
        let state = &mut self.state;
        (state.scale, state.tint, state.front, state.maximized) = (look.scale, look.tint, look.front, look.maximized);
        view::draw(state, image, cache);
    }
    fn part(&self, x: i32, y: i32) -> Part {
        match self.state.at(x, y) {
            Some(Act::Minimize) => Part::Minimize,
            Some(Act::Maximize) => Part::Maximize,
            Some(Act::Close) => Part::Close,
            None if self.state.scale.from(y) < BAR => Part::Title,
            _ => Part::Inside,
        }
    }
    fn point_at(&mut self, part: Option<Part>) {
        self.state.hot = match part {
            Some(Part::Minimize) => Some(Act::Minimize),
            Some(Part::Maximize) => Some(Act::Maximize),
            Some(Part::Close) => Some(Act::Close),
            _ => None,
        };
    }
    fn press(&mut self, x: i32, y: i32, held: Held) {
        self.state.press(x, y, held.shift);
    }
    fn release(&mut self, x: i32, y: i32) {
        self.state.release(x, y);
    }
    fn hover(&mut self, x: i32, y: i32) -> bool {
        self.state.hover(x, y)
    }
    fn leave(&mut self) {
        self.state.leave();
    }
    fn wheel(&mut self, delta: i32, x: i32, y: i32, held: Held) {
        self.state.wheel(delta, x, y, held.ctrl, held.shift);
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
    fn middle(&mut self, x: i32, y: i32) {
        self.state.middle(x, y);
    }
    fn pointer(&self, x: i32, y: i32) -> Pointer {
        match self.state.pointer(x, y) {
            Some(true) => Pointer::Hand,
            Some(false) => Pointer::Text,
            None => Pointer::Arrow,
        }
    }
    fn set_time(&mut self, now: u64) {
        self.state.set_time(now);
    }
    fn next(&self) -> u32 {
        self.state.next_tick()
    }
    fn front(&mut self) {
        self.state.look();
    }
    fn work(&mut self, window: u64) {
        // Ein Auftrag kann den nächsten auslösen.
        while !self.state.jobs.is_empty() {
            for job in take(&mut self.state.jobs) {
                unsafe { self.job(window, job) };
            }
        }
        unsafe {
            self.state.calm = calm();
            self.carry();
            if let Some(tab) = self.state.pulled.take() {
                self.part(window, tab);
            }
            let left = take(&mut *LEFT.lock());
            for (number, tabs) in left {
                self.state.adopt(tabs);
                self.state.say("Ungespeichertes aus dem anderen Fenster ist jetzt hier");
                if self.keep() {
                    forget(number);
                }
            }
            let others = take(&mut self.others);
            if !others.is_empty() {
                for number in others {
                    open(&SETUP, self.host, Style::Usual(true), Box::new(Editor::new(self.host, number)), "");
                }
                raise(window);
            }
        }
    }
    /// Gefragt wird nicht: Ungespeichertes ist beim nächsten Mal wieder da. Nur wenn das Sichern nicht geht, bleibt das Fenster offen.
    fn close(&mut self, _window: u64) -> bool {
        let good = unsafe { self.keep() } || !self.state.has_unsaved();
        if !good {
            self.state.fail("Noch nicht gesichert", "Deine Texte ließen sich nicht ablegen. Speichere sie zuerst, sonst sind sie weg.", 112);
        }
        good
    }
    fn start(&mut self, line: &str) {
        if !line.is_empty() {
            self.state.jobs.push(Job::OpenPath(line.into()));
        }
    }
    fn dropped(&mut self, paths: Vec<String>) {
        self.state.jobs.extend(paths.into_iter().map(Job::OpenPath));
    }
}
/// Mag es jemand ruhig? Unter Windows fehlt die Frage, dort gleiten die Tabs.
unsafe fn calm() -> bool {
    let mut info = [0u32; nt::window::INFO_WORDS];
    let ask = rahmen::optional::<unsafe extern "system" fn(*mut u32) -> i32>("ntdll.dll", c"NtUserGetDesktopInfo");
    ask.is_some_and(|ask| ask(info.as_mut_ptr()) >= 0) && info[23] & nt::option::BAR_CALM != 0
}
impl Drop for Editor {
    fn drop(&mut self) {
        OPEN.fetch_and(!(1 << self.number), Relaxed);
        // Das letzte Fenster geht beim nächsten Mal wieder so auf. Von jedem anderen bleibt nur, was sonst verloren wäre.
        if OPEN.load(Relaxed) != 0 {
            let tabs = self.state.unsaved_tabs();
            if tabs.is_empty() { unsafe { forget(self.number) } } else { LEFT.lock().push((self.number, tabs)) }
        }
    }
}
/// Wie bei Windows ist alles hinter dem Namen ein einziger Pfad, mit oder ohne Anführungszeichen.
fn path(line: String) -> String {
    let line = line.trim().trim_matches('"');
    if line.is_empty() { String::new() } else { unsafe { files::full(line) } }
}
#[bridge::export]
pub unsafe extern "system" fn start(_peb: u64) -> u32 {
    ExitProcess(run_with(SETUP, |host| Box::new(Editor::all(host)), || {}))
}
