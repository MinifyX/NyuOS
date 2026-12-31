// SPDX-License-Identifier: GPL-2.0-or-later
//! „Editor“: Texte in Tabs, Suchen und Ersetzen mit Bausteinen und eine Vorschau für Markdown. Was zu sehen ist und was ein Klick bewirkt,
//! steht in `schreibblatt`. Hier sind Dateien, Zwischenablage und Drucker.
#![no_std]
#![no_main]
#![allow(clippy::missing_safety_doc)]
extern crate alloc;

use alloc::{boxed::Box, format, string::String, vec::Vec};
use core::ptr::null;
use grafik::{Surface, TextCache};
use gui::wide;
use rahmen::{clip, files::{self, Ask, Place}, paper, variable, window::{run, Held, Look, Part, Pointer, Program, Setup}};
use schreibblatt::{sheet::BAR, state::{Act, Job, State}, view, HEIGHT, WIDTH};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn ExitProcess(code: u32) -> !;
    fn GetLocalTime(parts: *mut [u16; 8]);
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn DestroyWindow(window: u64) -> i32;
}
#[bridge::import]
#[link(name = "shell32", kind = "raw-dylib")]
extern "system" {
    fn ShellExecuteW(window: u64, verb: *const u16, file: *const u16, arguments: *const u16, folder: *const u16, show: i32) -> nt::SignedWord;
}
/// Größere Dateien öffnet er nicht, sie stehen ganz im Speicher.
const MOST: u64 = 512 << 20;
/// Hierin steht, was offen ist, daneben `text-<Nummer>.txt` mit allem, was noch in keiner Datei ist.
const LIST: &str = "sitzung.txt";
const TEXT: &str = "text-";
const KINDS: &str = "Textdatei (*.txt)\0*.txt\0Markdown (*.md)\0*.md\0Alle Dateien (*.*)\0*.*\0";

struct Editor(State);

unsafe fn place(name: &str) -> String {
    format!(r"{}\NyuOS\Editor\{name}", variable("LOCALAPPDATA"))
}
fn kept(id: u32) -> String {
    format!("{TEXT}{id}.txt")
}
impl Editor {
    unsafe fn new() -> Editor {
        let mut state = State::new();
        if let Ok(list) = files::read(&place(LIST), 1 << 24) {
            state.restore(&String::from_utf8_lossy(&list), |id| String::from_utf8(files::read(&place(&kept(id)), MOST).ok()?).ok());
        }
        Editor(state)
    }
    unsafe fn open(&mut self, path: &str) {
        match files::read(path, MOST) {
            Ok(bytes) => self.0.opened(path, &bytes, files::stamp(path).unwrap_or(0)),
            // Es gibt sie noch nicht, dann legt das erste Speichern sie an.
            Err(2) => self.0.opened(path, &[], 0),
            Err(code) => self.0.unreadable(path, code),
        }
    }
    /// Sichert alles, was noch in keiner Datei steht. Erst die Texte, dann die Liste, so fehlt nie einer, der darin vorkommt.
    unsafe fn keep(&mut self) -> bool {
        let (list, texts) = self.0.keep();
        let good = texts.iter().all(|(id, text)| files::write(&place(&kept(*id)), text.as_bytes()).is_ok()) && files::write(&place(LIST), list.as_bytes()).is_ok();
        if !good {
            self.0.not_kept();
            return false;
        }
        let needed: Vec<String> = self.0.tabs.iter().filter(|tab| tab.doc.is_changed()).map(|tab| kept(tab.id)).collect();
        for name in files::names(&place(&format!("{TEXT}*.txt"))) {
            if !needed.iter().any(|other| name.eq_ignore_ascii_case(other)) {
                files::remove(&place(&name));
            }
        }
        true
    }
    /// Öffnet, worauf ein Link in der Vorschau zeigt. Programme startet er nie: Der Text kann von irgendwem sein.
    unsafe fn follow(&mut self, window: u64, link: &str) {
        let small = link.to_ascii_lowercase();
        let known = |endings: &[&str]| endings.iter().any(|ending| small.ends_with(ending));
        if ["https://", "http://", "mailto:"].iter().any(|start| small.starts_with(start)) {
            return self.shell(window, link);
        }
        let folder = self.0.tab().path.as_deref().and_then(|path| path.rsplit_once('\\')).map(|parts| String::from(parts.0));
        // Ein Pfad im Netz würde sich dort anmelden, und ein `:` ist irgendeine andere Adresse.
        let Some(folder) = folder.filter(|_| !link.contains(':') && !link.starts_with(['/', '\\', '#'])) else { return self.0.say("Dieser Link führt nirgends hin") };
        let path = files::full(&format!(r"{folder}\{}", link.replace('/', "\\").replace("%20", " ")));
        if known(&[".md", ".txt"]) {
            self.open(&path);
        } else if known(&[".png", ".jpg", ".jpeg", ".gif", ".bmp", ".webp"]) {
            self.shell(window, &path);
        } else {
            self.0.say("Solche Dateien öffnet der Editor nicht");
        }
    }
    unsafe fn shell(&mut self, window: u64, what: &str) {
        if ShellExecuteW(window, wide("open").as_ptr(), wide(what).as_ptr(), null(), null(), 1) <= 32 {
            self.0.say("Das ließ sich nicht öffnen");
        }
    }
    unsafe fn job(&mut self, window: u64, job: Job) {
        match job {
            Job::Open => if let Some(path) = files::ask(window, &Ask { caption: "Öffnen", filter: KINDS, index: 3, name: "", ending: None, folder: Place::Documents }) {
                self.open(&path);
            },
            Job::OpenPath(path) => self.open(&path),
            Job::Load(id, path) => match files::read(&path, MOST) {
                Ok(bytes) => self.0.loaded(id, &bytes, files::stamp(&path).unwrap_or(0)),
                Err(_) => self.0.missing(id),
            },
            Job::Save { id, path, name, bytes } => {
                let asked = || {
                    let index = if name.ends_with(".txt") { 1 } else if name.ends_with(".md") { 2 } else { 3 };
                    files::ask(window, &Ask { caption: "Speichern unter", filter: KINDS, index, name: &name, ending: Some("txt"), folder: Place::Documents })
                };
                let Some(path) = path.or_else(asked) else { return self.0.not_saved() };
                match files::write(&path, &bytes) {
                    Ok(()) => self.0.saved(id, &path, files::stamp(&path).unwrap_or(0)),
                    Err(code) => self.0.unsaved(&path, code),
                }
            }
            Job::Copy(text) => if !clip::copy(window, &text) {
                self.0.say("Kopieren ging nicht");
            },
            Job::Paste => {
                let text = clip::paste(window);
                if !text.is_empty() {
                    self.0.insert(&text);
                }
            }
            Job::Now => {
                let mut time = [0; 8];
                GetLocalTime(&mut time);
                let [year, month, _, day, hour, minute, ..] = time;
                self.0.insert(&format!("{hour:02}:{minute:02} {day:02}.{month:02}.{year}"));
            }
            Job::Print(name, text) => match paper::print(window, &name, &text) {
                Ok(true) => self.0.say("Gedruckt"),
                Ok(false) => {}
                Err(code) => self.0.fail("Nicht gedruckt", "Der Drucker hat den Auftrag nicht angenommen.", code),
            },
            Job::Link(link) => self.follow(window, &link),
            Job::Look(list) => for (id, path) in list {
                self.0.seen(id, files::stamp(&path));
            },
            Job::Keep => _ = self.keep(),
            Job::Quit => if self.close(window) {
                DestroyWindow(window);
            },
        }
    }
}
impl Program for Editor {
    fn draw(&mut self, look: &Look, image: &mut Surface, cache: &mut TextCache) {
        let state = &mut self.0;
        (state.scale, state.tint, state.front, state.maximized) = (look.scale, look.tint, look.front, look.maximized);
        view::draw(state, image, cache);
    }
    fn part(&self, x: i32, y: i32) -> Part {
        match self.0.at(x, y) {
            Some(Act::Minimize) => Part::Minimize,
            Some(Act::Maximize) => Part::Maximize,
            Some(Act::Close) => Part::Close,
            None if self.0.scale.from(y) < BAR => Part::Title,
            _ => Part::Inside,
        }
    }
    fn point_at(&mut self, part: Option<Part>) {
        self.0.hot = match part {
            Some(Part::Minimize) => Some(Act::Minimize),
            Some(Part::Maximize) => Some(Act::Maximize),
            Some(Part::Close) => Some(Act::Close),
            _ => None,
        };
    }
    fn press(&mut self, x: i32, y: i32, held: Held) {
        self.0.press(x, y, held.shift);
    }
    fn release(&mut self, x: i32, y: i32) {
        self.0.release(x, y);
    }
    fn hover(&mut self, x: i32, y: i32) -> bool {
        self.0.hover(x, y)
    }
    fn leave(&mut self) {
        self.0.leave();
    }
    fn wheel(&mut self, delta: i32, x: i32, y: i32, held: Held) {
        self.0.wheel(delta, x, y, held.ctrl, held.shift);
    }
    fn key(&mut self, code: u32, held: Held) -> bool {
        self.0.key(code, held.ctrl, held.shift, held.alt)
    }
    fn letter(&mut self, c: char) {
        self.0.letter(c);
    }
    fn context(&mut self, x: i32, y: i32) {
        self.0.context(x, y);
    }
    fn middle(&mut self, x: i32, y: i32) {
        self.0.middle(x, y);
    }
    fn pointer(&self, x: i32, y: i32) -> Pointer {
        match self.0.pointer(x, y) {
            Some(true) => Pointer::Hand,
            Some(false) => Pointer::Text,
            None => Pointer::Arrow,
        }
    }
    fn set_time(&mut self, now: u64) {
        self.0.set_time(now);
    }
    fn next(&self) -> u32 {
        self.0.next_tick()
    }
    fn front(&mut self) {
        self.0.look();
    }
    fn work(&mut self, window: u64) {
        // Ein Auftrag kann den nächsten auslösen.
        while !self.0.jobs.is_empty() {
            for job in core::mem::take(&mut self.0.jobs) {
                unsafe { self.job(window, job) };
            }
        }
    }
    /// Gefragt wird nicht: Ungespeichertes ist beim nächsten Mal wieder da. Nur wenn das Sichern nicht geht, bleibt das Fenster offen.
    fn close(&mut self, _window: u64) -> bool {
        let good = unsafe { self.keep() } || !self.0.has_unsaved();
        if !good {
            self.0.fail("Noch nicht gesichert", "Deine Texte ließen sich nicht ablegen. Speichere sie zuerst, sonst sind sie weg.", 112);
        }
        good
    }
    fn start(&mut self, line: &str) {
        if !line.is_empty() {
            self.0.jobs.push(Job::OpenPath(line.into()));
        }
    }
    fn dropped(&mut self, paths: Vec<String>) {
        self.0.jobs.extend(paths.into_iter().map(Job::OpenPath));
    }
}
/// Wie bei Windows ist alles hinter dem Namen ein einziger Pfad, mit oder ohne Anführungszeichen.
fn path(line: String) -> String {
    let line = line.trim().trim_matches('"');
    if line.is_empty() { String::new() } else { unsafe { files::full(line) } }
}
#[bridge::export]
pub unsafe extern "system" fn start(_peb: u64) -> u32 {
    let setup = Setup { class: "NyuEditorText", name: "Editor", size: (WIDTH, HEIGHT), least: (420, 300), drops: true, prepare: path };
    ExitProcess(run(setup, || Box::new(Editor::new())))
}
