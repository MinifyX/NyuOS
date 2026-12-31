// SPDX-License-Identifier: GPL-2.0-or-later
//! „Player“: Was zu sehen ist und was ein Klick bewirkt, steht in `klangblatt`, gelesen wird Musik in `tonleser`. Hier sind Fenster, Ton und
//! Dateien.
#![no_std]
#![no_main]
#![allow(clippy::missing_safety_doc)]
extern crate alloc;
mod helper;
mod sound;

use alloc::{boxed::Box, format, rc::Rc, string::String, vec, vec::Vec};
use blatt::base::BAR;
use client::kernel32::GetTickCount64;
use grafik::{Surface, TextCache};
use helper::{Done, Helper, Task};
use klangblatt::{ear::LISTEN, state::{Act, Job, State, Track, Want}};
use rahmen::{files::{self, Ask, Place}, variable, window::{run, Held, Look, Part, Pointer, Program, Setup}};
use sound::Sound;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn ExitProcess(code: u32) -> !;
    fn SetThreadExecutionState(flags: u32) -> u32;
}
#[bridge::import]
#[link(name = "shell32", kind = "raw-dylib")]
extern "system" {
    fn SHBrowseForFolderW(request: *const [u64; 8]) -> *mut u8;
    fn SHGetPathFromIDListW(list: *const u8, path: *mut u16) -> i32;
}
#[bridge::import]
#[link(name = "ole32", kind = "raw-dylib")]
extern "system" {
    fn CoTaskMemFree(place: *mut u8);
}
const KEPT: &str = "stand.txt";
const LIBRARY: &str = "mediathek.txt";
const MUSIC: &str = "Musik\0*.mp3;*.flac;*.wav;*.ogg;*.opus;*.oga\0Alle Dateien\0*.*\0";
const PICTURES: &str = "Bilder\0*.jpg;*.jpeg;*.png\0Alle Dateien\0*.*\0";

struct Player {
    state: State,
    sound: Sound,
    helper: Helper,
    /// Durchsucht nur Ordner, das kann dauern.
    seeker: Helper,
    told: Want,
    /// Wann zuletzt hingehört wurde
    heard: u64,
    awake: u32,
    silent: bool,
}
unsafe fn place(name: &str) -> String {
    format!(r"{}\NyuOS\Player\{name}", variable("LOCALAPPDATA"))
}
unsafe fn text(name: &str) -> String {
    files::read(&place(name), 1 << 28).map_or(String::new(), |bytes| String::from_utf8_lossy(&bytes).into_owned())
}
unsafe fn ask_folder(window: u64) -> Option<String> {
    let title = gui::wide("Welcher Ordner?");
    // BIF_RETURNONLYFSDIRS, BIF_NEWDIALOGSTYLE
    let list = SHBrowseForFolderW(&[window, 0, 0, title.as_ptr() as u64, 0x41, 0, 0, 0]);
    if list.is_null() {
        return None;
    }
    let mut path = [0u16; 264];
    let good = SHGetPathFromIDListW(list, path.as_mut_ptr()) != 0;
    CoTaskMemFree(list);
    good.then(|| String::from_utf16_lossy(base::text::slice(path.as_ptr()))).filter(|path| !path.is_empty())
}
unsafe fn ask(window: u64, caption: &str, filter: &str, folder: Place) -> Option<String> {
    files::ask(window, &Ask { caption, filter, index: 1, name: "", ending: None, folder })
}
impl Player {
    unsafe fn new() -> Self {
        let mut state = State::default();
        state.set_library(text(LIBRARY).lines().filter_map(Track::read).collect(), false);
        state.restore(&text(KEPT));
        let player = Player { state, sound: Sound::start(), helper: Helper::start(), seeker: Helper::start(), told: Want::default(), heard: 0, awake: 0, silent: false };
        player.seek_songs();
        player
    }
    unsafe fn seek_songs(&self) {
        let folders = [files::folder(Place::Music)].into_iter().chain(self.state.folders.iter().cloned()).filter(|folder| !folder.is_empty()).collect();
        self.seeker.give(Task::Library(folders, self.state.library.iter().map(|song| (**song).clone()).collect()));
    }
    unsafe fn save(&self) {
        _ = files::write(&place(KEPT), self.state.keep().as_bytes());
    }
    unsafe fn job(&mut self, window: u64, job: Job) {
        match job {
            Job::Seek(to) => self.sound.seek(to),
            Job::Look(path) => self.helper.give(Task::Look(path)),
            Job::Cover(key, path) => self.helper.give(Task::Cover(key, path)),
            Job::OpenFile => if let Some(path) = ask(window, "Welches Lied?", MUSIC, Place::Music) {
                self.seeker.give(Task::Files(vec![path], true));
            },
            Job::OpenFolder => if let Some(path) = ask_folder(window) {
                self.seeker.give(Task::Files(vec![path], true));
            },
            Job::AddFolder => if let Some(path) = ask_folder(window) {
                if !self.state.folders.contains(&path) {
                    self.state.folders.push(path);
                }
                self.state.scanning = true;
                self.save();
                self.seek_songs();
            },
            Job::Pick(kind) => if let Some(path) = ask(window, "Welches Bild?", PICTURES, Place::Pictures) {
                self.state.paths[kind as usize] = path.clone();
                self.helper.give(Task::Picture(kind, path));
            } else {
                self.state.unpicked(kind);
            },
            Job::Picture(kind, path) => self.helper.give(Task::Picture(kind, path)),
            Job::Save => self.save(),
        }
    }
    unsafe fn done(&mut self, done: Done) {
        match done {
            Done::Details { track, words, gain, art } => self.state.details(track, &words, gain, art),
            Done::Wave(path, wave) => self.state.set_wave(&path, wave),
            Done::Cover(key, art) => self.state.set_cover(key, art),
            Done::Files(tracks, _) if tracks.is_empty() => self.state.say("Das ist keine Musik, die ich kenne".into()),
            Done::Files(tracks, play) => self.state.append(tracks.into_iter().map(Rc::new).collect(), play),
            Done::Library(tracks, done) => {
                if done {
                    let all: String = tracks.iter().map(|track| track.line() + "\n").collect();
                    _ = files::write(&place(LIBRARY), all.as_bytes());
                }
                // Halbe Listen ersetzen keine vollen vom letzten Mal.
                if done || tracks.len() > self.state.library.len() {
                    self.state.set_library(tracks, done);
                }
            }
            Done::Picture(kind, art) => {
                if art.is_none() {
                    self.state.say("Das Bild lässt sich nicht lesen".into());
                    self.state.unpicked(kind);
                }
                self.state.pictures[kind as usize] = art;
                self.state.dirty = true;
            }
        }
    }
    /// Holt ab, was gerade zu hören ist.
    unsafe fn listen(&mut self, now: u64) {
        let report = self.sound.report();
        if let Some(id) = report.failed {
            self.state.failed(id);
        } else if report.id != 0 {
            self.state.heard(report.id, report.place, report.length, report.ended);
        }
        if report.silent && !self.silent {
            self.state.playing = false;
            self.state.say("Es gibt gerade keine Tonausgabe".into());
        }
        self.silent = report.silent;
        let gone = now.saturating_sub(self.heard);
        if self.state.moves() && gone >= 12 {
            let (sound, rate) = if self.state.playing { self.sound.listen(LISTEN) } else { (Vec::new(), 48_000) };
            let soft = self.state.wish().soft as f32 / 100.0;
            self.state.ear.hear(&sound, rate, soft, gone);
            self.heard = now;
        }
    }
}
impl Program for Player {
    fn draw(&mut self, look: &Look, image: &mut Surface, cache: &mut TextCache) {
        let base = &mut self.state.base;
        if (base.scale, base.tint, base.front, base.maximized) != (look.scale, look.tint, look.front, look.maximized) {
            (base.scale, base.tint, base.front, base.maximized) = (look.scale, look.tint, look.front, look.maximized);
            self.state.dirty = true;
        }
        let begin = unsafe { GetTickCount64() } as u64;
        self.state.draw(image, cache);
        let took = (unsafe { GetTickCount64() } as u64).saturating_sub(begin) as u32;
        self.state.cost = (3 * self.state.cost + took) / 4;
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
        self.state.dirty = true;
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
        (self.state.base.hot, self.state.dirty) = (None, true);
    }
    fn wheel(&mut self, delta: i32, x: i32, y: i32, _held: Held) {
        self.state.wheel(delta, x, y);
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
        match self.state.base.at(x, y) {
            Some(Act::Search | Act::Name) => Pointer::Text,
            _ => Pointer::Arrow,
        }
    }
    fn set_time(&mut self, now: u64) {
        self.state.set_time(now);
        unsafe { self.listen(now) };
    }
    fn next(&self) -> u32 {
        self.state.next_tick()
    }
    fn whole(&self) -> bool {
        self.state.whole
    }
    fn work(&mut self, window: u64) {
        for done in self.helper.take().into_iter().chain(self.seeker.take()) {
            unsafe { self.done(done) };
        }
        for job in core::mem::take(&mut self.state.jobs) {
            unsafe { self.job(window, job) };
        }
        let want = self.state.want();
        if want != self.told {
            unsafe { self.sound.want(want.clone()) };
            self.told = want;
        }
        // ES_CONTINUOUS, dazu ES_SYSTEM_REQUIRED und im Vollbild ES_DISPLAY_REQUIRED: Musik lässt den PC nicht einschlafen.
        let awake = 0x8000_0000 | if self.state.playing { 1 | if self.state.whole { 2 } else { 0 } } else { 0 };
        if awake != self.awake {
            unsafe { SetThreadExecutionState(awake) };
            self.awake = awake;
        }
    }
    fn start(&mut self, line: &str) {
        if !line.is_empty() {
            unsafe { self.seeker.give(Task::Files(vec![line.into()], true)) };
        }
    }
    fn dropped(&mut self, paths: Vec<String>) {
        unsafe { self.seeker.give(Task::Files(paths, false)) };
    }
    fn close(&mut self, _window: u64) -> bool {
        unsafe {
            self.save();
            self.sound.stop();
        }
        true
    }
}
/// Der ganze Pfad ohne Anführungszeichen
fn prepare(line: String) -> String {
    let path = line.trim().trim_matches('"');
    if path.is_empty() { String::new() } else { unsafe { files::full(path) } }
}
#[bridge::export]
pub unsafe extern "system" fn start(_peb: u64) -> u32 {
    let setup = Setup { class: "NyuPlayer", name: "Player", size: (1240, 780), least: (560, 400), drops: true, prepare };
    ExitProcess(run(setup, || Box::new(Player::new())))
}
