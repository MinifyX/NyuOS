// SPDX-License-Identifier: GPL-2.0-or-later
//! Das Fenster zum Bearbeiten
use crate::{folder, now};
use alloc::{format, rc::Rc, string::{String, ToString}, vec::Vec};
use bildblatt::{card, pick, png, state::{Act, Job, Past, State}, view};
use blatt::base::BAR;
use core::{cell::RefCell, ptr::null};
use grafik::{Surface, TextCache};
use gui::{wide, *};
use rahmen::{clip, files::{self, Ask, Place}, window::{Held, Look, Part, Program}};

#[bridge::import]
#[link(name = "shell32", kind = "raw-dylib")]
extern "system" {
    fn ShellExecuteW(window: u64, verb: *const u16, file: *const u16, arguments: *const u16, folder: *const u16, show: i32) -> nt::SignedWord;
}
/// Größere Dateien sind keine Bildschirmfotos.
const MOST: u64 = 256 << 20;
/// So viele frühere Aufnahmen stehen in der Liste.
const PAST: usize = 12;
const KINDS: &str = "PNG-Bild (*.png)\0*.png\0";

pub enum Open {
    Image(Surface, String),
    Path(String),
}
pub enum Wish {
    New,
    Pin(Surface),
}
/// Was das Fenster und der Rest des Programms einander sagen
#[derive(Default)]
pub struct Desk {
    pub open: Option<Open>,
    pub wishes: Vec<Wish>,
    /// Es gibt eine neue Aufnahme.
    pub changed: bool,
}
pub struct Editor {
    state: State,
    desk: Rc<RefCell<Desk>>,
    path: String,
    /// Diese Aufnahmen fehlen noch in der Liste.
    missing: Vec<String>,
}
/// Der Name einer Datei ohne Ordner und Endung
fn title(path: &str) -> &str {
    let name = path.rsplit('\\').next().unwrap_or(path);
    name.rsplit_once('.').map_or(name, |parts| parts.0)
}
/// „22:04“ von heute, davor steht sonst der Tag. Andere Dateien heißen, wie sie heißen.
fn moment(name: &str, today: &[u16; 8]) -> String {
    let parts: Vec<u16> = name.strip_prefix("Bildschirmfoto ").unwrap_or("").split([' ', '.']).map_while(|part| part.parse().ok()).collect();
    match parts[..] {
        [day, month, year, hour, minute, _, ..] if (day, month, year) == (today[3], today[1], today[0]) => format!("{hour:02}:{minute:02}"),
        [day, month, _, hour, minute, _, ..] => format!("{day:02}.{month:02}., {hour:02}:{minute:02}"),
        _ => name.chars().take(20).collect(),
    }
}
impl Editor {
    pub fn new(desk: &Rc<RefCell<Desk>>) -> Self {
        Editor { state: State::default(), desk: desk.clone(), path: String::new(), missing: Vec::new() }
    }
    unsafe fn show(&mut self, image: Surface, path: String) {
        let place = path.rsplit_once('\\').map_or("", |parts| parts.0).to_string();
        let pictures = files::folder(Place::Pictures);
        // Von „Bilder“ an reicht es zu wissen, wo man ist.
        let short = match place.get(..pictures.len()) {
            Some(start) if start.eq_ignore_ascii_case(&pictures) => format!("Bilder{}", &place[pictures.len()..]),
            _ => place.rsplit('\\').next().unwrap_or("").into(),
        };
        self.state.open(image, title(&path), &short.replace('\\', " › "));
        self.path = path;
    }
    /// Ist noch etwas zu retten? `false`: Der Benutzer will lieber hierbleiben.
    unsafe fn may_leave(&mut self, window: u64) -> bool {
        self.state.settle();
        if !self.state.is_changed() {
            return true;
        }
        // MB_YESNOCANCEL, MB_ICONQUESTION
        match MessageBoxW(window, wide("Änderungen an diesem Bild speichern?").as_ptr(), wide("Bildschirmfoto").as_ptr(), 0x23) {
            6 => {
                self.save(window, false);
                !self.state.is_changed()
            }
            7 => true,
            _ => false,
        }
    }
    unsafe fn save(&mut self, window: u64, ask: bool) {
        let mut path = self.path.clone();
        if ask || path.is_empty() {
            let name = format!("{} bearbeitet", title(&path));
            match files::ask(window, &Ask { caption: "Speichern unter", filter: KINDS, index: 1, name: &name, ending: Some("png"), folder: Place::Pictures }) {
                Some(new) => path = new,
                None => return,
            }
        }
        let Some(sheet) = &self.state.sheet else { return };
        match files::write(&path, &png::write(sheet.image(), 100)) {
            Ok(()) => {
                self.path = path;
                self.state.name = title(&self.path).into();
                self.state.set_saved("Gespeichert");
                self.fill();
            }
            Err(code) => _ = MessageBoxW(window, wide(&format!("Das Bild ließ sich nicht speichern.\n\nFehler {code}")).as_ptr(), wide("Bildschirmfoto").as_ptr(), 0x30),
        }
    }
    unsafe fn open_path(&mut self, window: u64, path: &str) {
        match files::read(path, MOST).ok().and_then(|file| png::read(&file)) {
            Some(image) => self.show(image, path.into()),
            None => _ = MessageBoxW(window, wide(&format!("„{}“ lässt sich nicht öffnen. Hier gehen nur PNG-Bilder.", path.rsplit('\\').next().unwrap_or(path))).as_ptr(), wide("Bildschirmfoto").as_ptr(), 0x30),
        }
    }
    /// Sucht die letzten Aufnahmen. Die kleinen Bilder kommen danach eines nach dem anderen.
    unsafe fn fill(&mut self) {
        self.missing.clear();
        self.state.past.clear();
        if !self.state.list {
            return;
        }
        let folder = folder();
        let mut all: Vec<(u64, String)> = files::names(&format!(r"{folder}\*.png")).into_iter().map(|name| format!(r"{folder}\{name}")).map(|path| (files::stamp(&path).unwrap_or(0), path)).collect();
        all.sort_by(|one, other| other.cmp(one));
        self.missing = all.into_iter().take(PAST).map(|one| one.1).rev().collect();
    }
    unsafe fn job(&mut self, window: u64, job: Job) {
        match job {
            Job::New => self.desk.borrow_mut().wishes.push(Wish::New),
            Job::Pin => if let Some(image) = self.state.sheet.as_ref().and_then(|sheet| pick::cut(sheet.image(), None, &sheet.image().bounds())) {
                self.desk.borrow_mut().wishes.push(Wish::Pin(image));
                self.state.note = Some("Angeheftet".into());
            },
            Job::Copy => if let Some(sheet) = &self.state.sheet {
                self.state.note = Some(if clip::copy_image(window, sheet.image()) { "Kopiert" } else { "Kopieren ging nicht" }.into());
            },
            Job::CopyText(text) => _ = clip::copy(window, &text),
            Job::Save => self.save(window, false),
            Job::SaveAs => self.save(window, true),
            Job::Folder => {
                let place = self.path.rsplit_once('\\').map_or("", |parts| parts.0);
                ShellExecuteW(window, wide("open").as_ptr(), wide(place).as_ptr(), null(), null(), 1);
            }
            Job::List => self.fill(),
            Job::Open(at) => if let Some(path) = self.state.past.get(at).map(|past| past.path.clone()) {
                if self.may_leave(window) {
                    self.open_path(window, &path);
                }
            },
        }
    }
}
impl Program for Editor {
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
    fn work(&mut self, window: u64) {
        let (open, changed) = { let mut desk = self.desk.borrow_mut(); (desk.open.take(), core::mem::take(&mut desk.changed)) };
        unsafe {
            if let Some(open) = open {
                if self.may_leave(window) {
                    match open {
                        Open::Image(image, path) => self.show(image, path),
                        Open::Path(path) => self.open_path(window, &path),
                    }
                }
            }
            for job in core::mem::take(&mut self.state.jobs) {
                self.job(window, job);
            }
            if changed && self.state.list {
                self.fill();
            } else if let Some(path) = self.missing.pop() {
                if let Some(image) = files::read(&path, MOST).ok().and_then(|file| png::read(&file)) {
                    let (size, most) = (image.bounds(), view::small_size(self.state.base.scale));
                    let label = format!("{}, {} × {}", moment(title(&path), &now()), size.width(), size.height());
                    self.state.past.push(Past { small: card::fitted(&image, most), path, label });
                }
            }
        }
    }
    fn set_time(&mut self, now: u64) {
        self.state.base.tick = now;
    }
    fn next(&self) -> u32 {
        if self.missing.is_empty() { self.state.next_tick() } else { 10 }
    }
    fn close(&mut self, window: u64) -> bool {
        unsafe { self.may_leave(window) }
    }
    fn start(&mut self, _line: &str) {}
    fn dropped(&mut self, paths: Vec<String>) {
        if let Some(path) = paths.into_iter().next() {
            self.desk.borrow_mut().open = Some(Open::Path(path));
        }
    }
}
