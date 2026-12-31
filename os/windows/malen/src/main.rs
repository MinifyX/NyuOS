// SPDX-License-Identifier: GPL-2.0-or-later
//! „Malen“: Was zu sehen ist und was ein Zug bewirkt, steht in `malblatt`. Hier sind Dateien, Zwischenablage und angeheftete Vorlagen.
#![no_std]
#![no_main]
#![allow(clippy::missing_safety_doc)]
extern crate alloc;

use alloc::{boxed::Box, format, rc::Rc, string::String, vec::Vec};
use bildblatt::card;
use blatt::base::BAR;
use core::cell::RefCell;
use grafik::{Surface, TextCache};
use gui::{wide, *};
use malblatt::{file::{self, Kind}, state::{Act, Job, State, NEW}, view};
use rahmen::{clip, files::{self, Ask, Place}, pin::Pins, variable, window::{run_with, Held, Look, Part, Pointer, Program, Setup}, Host};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn ExitProcess(code: u32) -> !;
    fn GetLocalTime(parts: *mut [u16; 8]);
}
/// Größere Dateien nimmt „Malen“ nicht an.
const MOST: u64 = 1 << 30;
const ALL: &str = "Bilder\0*.png;*.ora;*.jpg;*.jpeg;*.bmp;*.dib;*.webp;*.tif;*.tiff\0Alle Dateien\0*.*\0";

struct Painter {
    state: State,
    host: Host,
    pins: Rc<RefCell<Pins>>,
    path: String,
    /// Das soll gleich aufgehen.
    open: Option<String>,
}
unsafe fn kept() -> String {
    format!(r"{}\NyuOS\Malen\stand.txt", variable("LOCALAPPDATA"))
}
unsafe fn say(window: u64, text: &str) {
    MessageBoxW(window, wide(text).as_ptr(), wide("Malen").as_ptr(), 0x30);
}
/// Der Name einer Datei ohne Ordner
fn name(path: &str) -> &str {
    path.rsplit('\\').next().unwrap_or(path)
}
fn title(path: &str) -> &str {
    name(path).rsplit_once('.').map_or(name(path), |parts| parts.0)
}
/// Datum und Uhrzeit, wie ein ZIP-Archiv sie aufschreibt
unsafe fn time() -> u32 {
    let mut parts = [0; 8];
    GetLocalTime(&mut parts);
    let [year, month, _, day, hour, minute, second, _] = parts.map(u32::from);
    (year.saturating_sub(1980) << 9 | month << 5 | day) << 16 | hour << 11 | minute << 5 | second / 2
}
impl Painter {
    unsafe fn new(host: Host, pins: Rc<RefCell<Pins>>) -> Self {
        let mut state = State::default();
        if let Ok(text) = files::read(&kept(), 1 << 16) {
            state.restore(&String::from_utf8_lossy(&text));
        }
        Painter { state, host, pins, path: String::new(), open: None }
    }
    /// Ist noch etwas zu retten? `false`: Der Benutzer will lieber hierbleiben.
    unsafe fn may_leave(&mut self, window: u64) -> bool {
        self.state.settle();
        if !self.state.is_changed() {
            return true;
        }
        // MB_YESNOCANCEL, MB_ICONQUESTION
        match MessageBoxW(window, wide("Änderungen an diesem Bild speichern?").as_ptr(), wide("Malen").as_ptr(), 0x23) {
            6 => {
                self.save(window, false);
                !self.state.is_changed()
            }
            7 => true,
            _ => false,
        }
    }
    unsafe fn save(&mut self, window: u64, ask: bool) {
        self.state.settle();
        let layered = self.state.painting.layers().len() > 1;
        let mut path = self.path.clone();
        // Was sich nur lesen lässt, etwa WebP, braucht beim Speichern einen anderen Namen.
        if ask || path.is_empty() || file::kind_of(&path).is_none() {
            let index = file::kind_of(&path).and_then(|kind| file::KINDS.iter().position(|one| one.1 == kind)).unwrap_or(usize::from(layered));
            let filter: String = file::KINDS.iter().map(|kind| format!("{} (*.{})\0*.{}\0", kind.2, kind.0, kind.0)).collect();
            let old = if path.is_empty() { "Unbenannt" } else { title(&path) };
            match files::ask(window, &Ask { caption: "Speichern unter", filter: &filter, index: index as u32 + 1, name: old, ending: Some(file::KINDS[index].0), folder: Place::Pictures }) {
                Some(new) => path = new,
                None => return,
            }
        }
        let kind = file::kind_of(&path).unwrap_or(Kind::Png);
        let Some(data) = file::write(&self.state.painting, kind, time()) else {
            return say(window, "Das Bild ließ sich nicht speichern.");
        };
        match files::write(&path, &data) {
            Ok(()) => {
                self.state.name = title(&path).into();
                self.path = path;
                self.state.set_saved(if layered && kind != Kind::Layers { "Gespeichert, ohne Ebenen. Die behält nur eine ORA-Datei." } else { "Gespeichert" });
            }
            Err(code) => say(window, &format!("Das Bild ließ sich nicht speichern.\n\nFehler {code}")),
        }
    }
    unsafe fn open_path(&mut self, window: u64, path: &str) {
        match files::read(path, MOST) {
            Ok(data) => match file::read(&data) {
                Some(painting) => {
                    self.state.open(painting, title(path));
                    self.path = path.into();
                }
                None => say(window, &format!("„{}“ ist kein Bild, das „Malen“ kennt.", name(path))),
            },
            Err(code) => say(window, &format!("„{}“ ließ sich nicht öffnen.\n\nFehler {code}", name(path))),
        }
    }
    unsafe fn job(&mut self, window: u64, job: Job) {
        let choose = |caption| files::ask(window, &Ask { caption, filter: ALL, index: 1, name: "", ending: None, folder: Place::Pictures });
        match job {
            Job::New => if self.may_leave(window) {
                self.state.open(file::blank(NEW), "");
                self.path.clear();
            },
            Job::Open => if self.may_leave(window) {
                if let Some(path) = choose("Öffnen") {
                    self.open_path(window, &path);
                }
            },
            Job::Save => self.save(window, false),
            Job::SaveAs => self.save(window, true),
            Job::Copy => {
                self.state.settle();
                let good = self.state.image().is_some_and(|image| clip::copy_image(window, &image));
                self.state.note = Some(if good { "Kopiert" } else { "Kopieren ging nicht" }.into());
            }
            Job::CopyText(text) => _ = clip::copy(window, &text),
            Job::Pin => if let Some(path) = choose("Vorlage anheften") {
                match files::read(&path, MOST).ok().and_then(|data| file::read(&data)).and_then(|painting| file::image(&painting)) {
                    Some(image) => self.pins.borrow_mut().add(self.host, card::ROOM, |scale| card::fitted(&image, (scale.size(card::PINNED.0), scale.size(card::PINNED.1)))),
                    None => say(window, &format!("„{}“ ist kein Bild, das „Malen“ kennt.", name(&path))),
                }
            },
            Job::Keep => _ = files::write(&kept(), self.state.kept().as_bytes()),
        }
    }
}
impl Program for Painter {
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
        self.state.wheel(delta, x, y, held.ctrl, held.shift);
    }
    fn key(&mut self, code: u32, held: Held) -> bool {
        self.state.pressed(code, held.ctrl, held.shift, held.alt)
    }
    fn letter(&mut self, c: char) {
        self.state.letter(c);
    }
    fn pointer(&self, x: i32, y: i32) -> Pointer {
        if matches!(self.state.base.at(x, y), Some(Act::Naming | Act::Width | Act::Height)) { Pointer::Text } else { Pointer::Arrow }
    }
    fn set_time(&mut self, now: u64) {
        self.state.base.tick = now;
    }
    fn next(&self) -> u32 {
        self.state.next_tick()
    }
    fn work(&mut self, window: u64) {
        unsafe {
            if let Some(path) = self.open.take() {
                if self.may_leave(window) {
                    self.open_path(window, &path);
                }
            }
            for job in core::mem::take(&mut self.state.jobs) {
                self.job(window, job);
            }
        }
    }
    fn close(&mut self, window: u64) -> bool {
        unsafe { self.may_leave(window) }
    }
    fn start(&mut self, line: &str) {
        let path = line.trim().trim_matches('"');
        if !path.is_empty() {
            self.open = Some(path.into());
        }
    }
    fn dropped(&mut self, paths: Vec<String>) {
        self.open = paths.into_iter().next();
    }
}
/// Pfade gelten ab dem Ordner, in dem dieser hier gestartet ist.
fn prepare(line: String) -> String {
    match line.trim().trim_matches('"') {
        "" => String::new(),
        path => unsafe { files::full(path) },
    }
}
#[bridge::export]
pub unsafe extern "system" fn start(_peb: u64) -> u32 {
    let setup = Setup { class: "NyuMalen", name: "Malen", size: view::SIZE, least: view::LEAST, drops: true, prepare };
    let pins = Rc::<RefCell<Pins>>::default();
    let own = pins.clone();
    ExitProcess(run_with(setup, |host| Box::new(Painter::new(host, own)), || if let Ok(mut pins) = pins.try_borrow_mut() {
        pins.tend(|scale, image, hot| card::pinned(scale, image, hot).map(|new| (new.size, new.pixels, new.close)));
    }))
}
