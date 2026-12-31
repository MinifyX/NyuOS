// SPDX-License-Identifier: GPL-2.0-or-later
//! „Bildgröße“: Was zu sehen ist, steht in `groessenblatt`, gerechnet wird in `groesse`. Hier sind Fenster und Dateien.
#![no_std]
#![no_main]
#![allow(clippy::missing_safety_doc)]
extern crate alloc;
mod helper;

use alloc::{boxed::Box, format, string::String, vec, vec::Vec};
use blatt::base::BAR;
use grafik::{Surface, TextCache};
use groessenblatt::{state::Zoomed, Act, Job, State};
use gui::wide;
use helper::{Done, Helper, Task};
use rahmen::{clip, files::{self, Ask, Place}, variable, window::{run, Held, Look, Part, Pointer, Program, Setup}};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn ExitProcess(code: u32) -> !;
}
#[bridge::import]
#[link(name = "shell32", kind = "raw-dylib")]
extern "system" {
    fn ILCreateFromPathW(path: *const u16) -> *mut u8;
    fn ILFree(list: *mut u8);
    fn SHOpenFolderAndSelectItems(folder: *const u8, count: u32, items: *const nt::Word, flags: u32) -> u32;
}
#[bridge::import]
#[link(name = "ole32", kind = "raw-dylib")]
extern "system" {
    fn CoInitializeEx(reserved: u64, how: u32) -> u32;
}
const PICTURES: &str = "Bilder\0*.jpg;*.jpeg;*.jpe;*.jfif;*.png;*.webp;*.tif;*.tiff;*.bmp;*.gif\0Alle Dateien\0*.*\0";

struct Sizer {
    state: State,
    helper: Helper,
    /// Diese Dateien sind noch zu lesen.
    paths: Vec<String>,
    window: u64,
}
unsafe fn kept() -> String {
    format!(r"{}\NyuOS\Bildgröße\stand.txt", variable("LOCALAPPDATA"))
}
/// `/liste DATEI` nennt eine Datei mit einem Pfad je Zeile, sonst stehen die Pfade selbst da.
unsafe fn paths(line: &str) -> Vec<String> {
    if let Some(list) = line.trim().strip_prefix("/liste ") {
        let list = list.trim().trim_matches('"');
        let text = files::read(list, 1 << 24).map_or(String::new(), |bytes| String::from_utf8_lossy(&bytes).into_owned());
        // Nur was „Dateien“ dafür angelegt hat, wird danach wieder weggeräumt.
        if list.rsplit('\\').next().is_some_and(|name| name.starts_with("nyu-bilder-")) {
            files::remove(list);
        }
        return text.lines().filter(|line| !line.is_empty()).map(String::from).collect();
    }
    let (mut all, mut now, mut quoted) = (vec![], String::new(), false);
    for c in line.chars().chain([' ']) {
        match c {
            '"' => quoted = !quoted,
            ' ' if !quoted => if !now.is_empty() {
                all.push(files::full(&core::mem::take(&mut now)));
            },
            _ => now.push(c),
        }
    }
    all
}
impl Sizer {
    unsafe fn new() -> Self {
        let mut state = State::default();
        state.restore(&files::read(&kept(), 4096).map_or(String::new(), |bytes| String::from_utf8_lossy(&bytes).into_owned()));
        Sizer { state, helper: Helper::start(), paths: vec![], window: 0 }
    }
    fn open(&mut self, paths: Vec<String>) {
        self.state.loading += paths.len();
        self.paths.extend(paths);
    }
    unsafe fn job(&mut self, window: u64, job: Job) {
        match job {
            Job::Ask => if let Some(path) = files::ask(window, &Ask { caption: "Welches Bild?", filter: PICTURES, index: 1, name: "", ending: None, folder: Place::Pictures }) {
                self.open(vec![path]);
            },
            Job::Keep => _ = files::write(&kept(), self.state.keep().as_bytes()),
            Job::Folder(path) => {
                CoInitializeEx(0, 2);
                let list = ILCreateFromPathW(wide(&path).as_ptr());
                if !list.is_null() {
                    SHOpenFolderAndSelectItems(list, 0, core::ptr::null(), 0);
                    ILFree(list);
                }
            }
            job => self.helper.give(window, Task::Job(job)),
        }
    }
    fn done(&mut self, done: Done) {
        match done {
            Done::Loaded(result) => {
                self.state.loading = self.state.loading.saturating_sub(1);
                match result {
                    Ok(loaded) => self.state.add(loaded.item()),
                    Err((path, why)) => self.state.say(&format!("{}: {why}", path.rsplit('\\').next().unwrap_or(&path))),
                }
            }
            Done::Weighed(job, bytes) => self.state.weighed(job, bytes),
            Done::Zoomed { job, before, after, weight } => if let Job::Zoom { path, part, times, method, .. } = job {
                self.state.zoomed = Some(Zoomed { part, times, method, path, before: before.shot(), after: after.shot(), weight });
            },
            Done::Progress(done, all) => self.state.progress(done, all),
            Done::Finished { saved, failed, place } => self.state.finished(saved, &failed, place),
        }
    }
}
impl Program for Sizer {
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
    fn wheel(&mut self, delta: i32, x: i32, y: i32, _held: Held) {
        self.state.wheel(delta, x, y);
    }
    fn key(&mut self, code: u32, held: Held) -> bool {
        if held.ctrl && !held.alt && self.state.focus.is_some() {
            // Strg+C, Strg+X und Strg+V
            match code {
                0x43 | 0x58 => {
                    if let Some(text) = self.state.marked() {
                        unsafe { clip::copy(self.window, text) };
                        if code == 0x58 {
                            self.state.key(8, false, false);
                        }
                    }
                    return true;
                }
                0x56 => {
                    let text = unsafe { clip::paste(self.window) };
                    self.state.paste(&text);
                    return true;
                }
                _ => {}
            }
        }
        self.state.key(code, held.ctrl, held.shift)
    }
    fn letter(&mut self, c: char) {
        self.state.letter(c);
    }
    fn pointer(&self, x: i32, y: i32) -> Pointer {
        match self.state.base.at(x, y) {
            Some(Act::Field(_)) => Pointer::Text,
            _ => Pointer::Arrow,
        }
    }
    fn set_time(&mut self, now: u64) {
        self.state.set_time(now);
    }
    fn next(&self) -> u32 {
        self.state.next()
    }
    fn work(&mut self, window: u64) {
        self.window = window;
        for done in self.helper.take() {
            self.done(done);
        }
        for job in core::mem::take(&mut self.state.jobs) {
            unsafe { self.job(window, job) };
        }
        if !self.paths.is_empty() {
            unsafe { self.helper.give(window, Task::Load(core::mem::take(&mut self.paths))) };
        }
    }
    fn start(&mut self, line: &str) {
        let paths = unsafe { paths(line) };
        self.open(paths);
    }
    fn dropped(&mut self, paths: Vec<String>) {
        if self.state.progress.is_none() {
            self.open(paths);
        }
    }
    fn close(&mut self, window: u64) -> bool {
        unsafe {
            // Was gerade gespeichert wird, bleibt als Ganzes liegen oder gar nicht.
            self.helper.give(window, Task::Job(Job::Stop));
            _ = files::write(&kept(), self.state.keep().as_bytes());
        }
        true
    }
}
/// Ein schon offenes Fenster steht vielleicht in einem anderen Ordner, es bekommt ganze Pfade.
fn prepare(line: String) -> String {
    if line.trim().starts_with("/liste ") {
        return line;
    }
    unsafe { paths(&line) }.iter().map(|path| format!("\"{path}\"")).collect::<Vec<_>>().join(" ")
}
#[bridge::export]
pub unsafe extern "system" fn start(_peb: u64) -> u32 {
    let setup = Setup { class: "NyuBildgroesse", name: "Bildgröße", size: (980, 740), least: (660, 460), drops: true, prepare };
    ExitProcess(run(setup, || Box::new(Sizer::new())))
}
