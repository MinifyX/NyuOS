// SPDX-License-Identifier: GPL-2.0-or-later
//! „Spark“: Was zu sehen ist und was ein Klick bewirkt, steht in `ideenblatt`. Hier sind Dateien, Zwischenablage und das kleine Feld zum
//! Festhalten, das mit `/festhalten` aufgeht.
#![no_std]
#![no_main]
#![allow(clippy::missing_safety_doc)]
extern crate alloc;

mod capture;
mod store;

use alloc::{boxed::Box, format, string::String, vec::Vec};
use blatt::base::BAR;
use core::ptr::null;
use grafik::{Surface, TextCache};
use gui::{wide, *};
use ideenblatt::{date, picture::Picture, state::{Act, Job, State}, view};
use rahmen::{clip, files::{self, Ask, Place}, window::{rest_of_line, run_with, Held, Look, Part, Pointer, Program, Setup}};
use store::Store;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn ExitProcess(code: u32) -> !;
    fn GetLocalTime(parts: *mut [u16; 8]);
    fn GetModuleFileNameW(module: u64, target: *mut u16, size: u32) -> u32;
}
#[bridge::import]
#[link(name = "shell32", kind = "raw-dylib")]
extern "system" {
    fn ShellExecuteW(window: u64, verb: *const u16, file: *const u16, arguments: *const u16, folder: *const u16, show: i32) -> nt::SignedWord;
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    /// `RtlGenRandom`
    fn SystemFunction036(target: *mut u32, size: u32) -> u8;
}
const NAME: &str = "Spark";
/// Etwas Größeres gehört nicht auf eine Fläche.
const MOST: u64 = 256 << 20;
/// Mit diesem Wort geht nur das kleine Feld auf.
pub const CAPTURE: &str = "/festhalten";

fn random() -> u32 {
    let mut value = 0;
    unsafe { SystemFunction036(&mut value, 4) };
    value
}
unsafe fn today() -> date::Day {
    let mut parts = [0; 8];
    GetLocalTime(&mut parts);
    date::day(parts[0].into(), parts[1].into(), parts[3].into())
}
pub(crate) unsafe fn say(window: u64, text: &str) {
    MessageBoxW(window, wide(text).as_ptr(), wide(NAME).as_ptr(), 0x30);
}
fn name(path: &str) -> &str {
    path.rsplit('\\').next().unwrap_or(path)
}
struct Ideas {
    state: State,
    store: Store,
    dropped: Vec<String>,
    /// Wann zuletzt nachgesehen wurde, ob jemand anderes etwas geändert hat
    looked: u64,
    /// Was sich nicht speichern ließ, wird nur einmal gesagt.
    said: bool,
}
impl Ideas {
    unsafe fn new() -> Self {
        let mut store = Store::new();
        let (boards, inbox) = store.read();
        Ideas { state: State::new(boards, inbox, today(), random), store, dropped: Vec::new(), looked: 0, said: false }
    }
    unsafe fn save(&mut self, window: u64) {
        if !self.state.changed {
            return;
        }
        match self.store.write(&self.state.boards, &mut self.state.inbox) {
            Ok(()) => (self.state.changed, self.said) = (false, false),
            Err(code) if !self.said => {
                self.said = true;
                say(window, &format!("Deine Änderungen ließen sich nicht speichern. „Spark“ versucht es weiter.\n\nFehler {code}"));
            }
            Err(_) => {}
        }
    }
    unsafe fn shell(&self, window: u64, what: &str) {
        if ShellExecuteW(window, wide("open").as_ptr(), wide(what).as_ptr(), null(), null(), 1) <= 32 {
            say(window, &format!("„{}“ ließ sich nicht öffnen.", name(what)));
        }
    }
    /// Kopiert eine Datei neben die Flächen und legt sie auf die offene.
    unsafe fn add(&mut self, window: u64, path: &str) {
        let data = match files::read(path, MOST) {
            Ok(data) => data,
            Err(223) => return say(window, &format!("„{}“ ist zu groß für eine Fläche. Bis 256 MB geht es.", name(path))),
            Err(code) => return say(window, &format!("„{}“ ließ sich nicht öffnen.\n\nFehler {code}", name(path))),
        };
        self.add_data(window, name(path), &data);
    }
    unsafe fn add_data(&mut self, window: u64, name: &str, data: &[u8]) {
        let picture = Picture::read(data);
        match self.store.keep(if picture.is_some() { "Bilder" } else { "Dateien" }, name, data) {
            Ok(file) => self.state.put_file(name, &file, data.len() as u64, picture),
            Err(code) => say(window, &format!("„{name}“ ließ sich nicht ablegen.\n\nFehler {code}")),
        }
    }
    unsafe fn job(&mut self, window: u64, job: Job) {
        match job {
            Job::Capture => {
                let mut own = [0u16; 1024];
                GetModuleFileNameW(0, own.as_mut_ptr(), 1023);
                if ShellExecuteW(window, null(), own.as_ptr(), wide(CAPTURE).as_ptr(), null(), 1) <= 32 {
                    say(window, "Das Feld zum Festhalten ließ sich nicht öffnen.");
                }
            }
            Job::Choose => if let Some(path) = files::ask(window, &Ask { caption: "Bild oder Datei auf die Fläche legen", filter: "Alle Dateien\0*.*\0Bilder\0*.png;*.jpg;*.jpeg\0", index: 1, name: "", ending: None, folder: Place::Pictures }) {
                self.add(window, &path);
            },
            Job::SaveImage => {
                let title = self.state.open_file();
                let Some(path) = files::ask(window, &Ask { caption: "Als Bild speichern", filter: "PNG (*.png)\0*.png\0", index: 1, name: &title, ending: Some("png"), folder: Place::Pictures }) else { return };
                match self.state.image(&mut TextCache::new()).map(|image| files::write(&path, &bildblatt::png::write(&image, 100))) {
                    Some(Ok(())) => self.state.done("Gespeichert"),
                    Some(Err(code)) => say(window, &format!("Das Bild ließ sich nicht speichern.\n\nFehler {code}")),
                    None => say(window, "Auf dieser Fläche liegt noch nichts."),
                }
            }
            Job::ShowFolder => self.shell(window, &self.store.folder),
            Job::Open(file) => self.shell(window, &self.store.path(&file)),
            Job::Copy(text) => _ = clip::copy(window, &text),
            Job::Paste => {
                let text = clip::paste(window);
                if !text.is_empty() {
                    self.state.paste(&text);
                } else if let Some(data) = clip::paste_png(window) {
                    self.add_data(window, "Eingefügtes Bild.png", &data);
                }
            }
        }
    }
}
impl Program for Ideas {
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
        self.state.base.hot = None;
    }
    fn wheel(&mut self, delta: i32, x: i32, y: i32, held: Held) {
        self.state.wheel(delta, x, y, held.shift);
    }
    fn key(&mut self, code: u32, held: Held) -> bool {
        self.state.pressed(code, held.ctrl, held.shift, held.alt)
    }
    fn letter(&mut self, c: char) {
        self.state.letter(c);
    }
    fn context(&mut self, x: i32, y: i32) {
        self.state.context(x, y);
    }
    fn pointer(&self, x: i32, y: i32) -> Pointer {
        if view::is_text(self.state.base.at(x, y)) { Pointer::Text } else { Pointer::Arrow }
    }
    fn set_time(&mut self, now: u64) {
        self.state.set_time(now);
    }
    fn next(&self) -> u32 {
        self.state.next()
    }
    fn work(&mut self, window: u64) {
        unsafe {
            for path in core::mem::take(&mut self.dropped) {
                self.add(window, &path);
            }
            for job in core::mem::take(&mut self.state.jobs) {
                self.job(window, job);
            }
            if !self.state.is_dragging() {
                self.save(window);
            }
            let now = self.state.base.tick;
            if now >= self.looked + 1000 {
                self.looked = now;
                self.state.today = today();
                if !self.state.is_busy() && !self.state.changed && self.store.is_old() {
                    let (boards, inbox) = self.store.read();
                    self.state.load(boards, inbox);
                }
            }
            for file in self.state.missing() {
                let picture = files::read(&self.store.path(&file), MOST).ok().and_then(|data| Picture::read(&data));
                self.state.pictures.insert(file, picture);
            }
        }
    }
    fn close(&mut self, window: u64) -> bool {
        self.state.finish();
        unsafe { self.save(window) };
        // Ging es nicht, bleibt das Fenster offen, dann ist nichts verloren.
        !self.state.changed || unsafe { MessageBoxW(window, wide("Deine letzten Änderungen sind nicht gespeichert. Trotzdem schließen?").as_ptr(), wide(NAME).as_ptr(), 0x34) == 6 }
    }
    fn dropped(&mut self, paths: Vec<String>) {
        self.dropped = paths;
    }
}
#[bridge::export]
pub unsafe extern "system" fn start(_peb: u64) -> u32 {
    if rest_of_line().eq_ignore_ascii_case(CAPTURE) {
        ExitProcess(capture::run());
    }
    let setup = Setup { class: "NyuIdeen", name: NAME, size: view::SIZE, least: view::LEAST, drops: true, prepare: |line| line };
    ExitProcess(run_with(setup, |_| Box::new(Ideas::new()), || {}))
}
