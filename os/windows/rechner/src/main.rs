// SPDX-License-Identifier: GPL-2.0-or-later
//! „Rechner“: Was zu sehen ist und was ein Klick bewirkt, steht in `rechenblatt`, gerechnet wird in `rechenwerk`. Hier sind Zwischenablage,
//! Uhrzeit und die Kurse der Europäischen Zentralbank. Sie holt er höchstens einmal am Tag und nur, wenn jemand Währungen umrechnet.
#![no_std]
#![no_main]
#![allow(clippy::missing_safety_doc)]
extern crate alloc;

use alloc::{boxed::Box, format, string::String};
use blatt::base::BAR;
use grafik::{Surface, TextCache};
use rahmen::{clip, files, variable, web::Getting, window::{run, Held, Look, Part, Pointer, Program, Setup, Shape}};
use rechenblatt::state::{Act, Job, Mode, State};
use rechenwerk::{days::Day, rates};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn ExitProcess(code: u32) -> !;
    fn GetLocalTime(parts: *mut [u16; 8]);
}
const KEPT: &str = "stand.txt";
/// Erste Zeile: an welchem Tag geholt. Darunter die Datei der EZB.
const RATES: &str = "kurse.txt";
const SOURCE: (&str, &str) = ("www.ecb.europa.eu", "/stats/eurofxref/eurofxref-daily.xml");
const MOST: usize = 1 << 18;

struct Calculator {
    state: State,
    getting: Option<Getting>,
}
unsafe fn place(name: &str) -> String {
    format!(r"{}\NyuOS\Rechner\{name}", variable("LOCALAPPDATA"))
}
unsafe fn text(name: &str) -> String {
    files::read(&place(name), 2 * MOST as u64).map_or(String::new(), |bytes| String::from_utf8_lossy(&bytes).into_owned())
}
unsafe fn today() -> Day {
    let mut parts = [0; 8];
    GetLocalTime(&mut parts);
    Day::new(parts[0].into(), parts[1].into(), parts[3].into()).or(Day::new(2026, 1, 1)).unwrap_or_else(|| ExitProcess(1))
}
impl Calculator {
    unsafe fn new() -> Self {
        let mut state = State::new(today());
        state.restore(&text(KEPT));
        Calculator { state, getting: None }
    }
    unsafe fn job(&mut self, window: u64, job: Job) {
        match job {
            Job::Copy(text) => _ = clip::copy(window, &text),
            Job::Paste => self.state.paste(&clip::paste(window)),
            Job::Rates => {
                let kept = text(RATES);
                match kept.split_once('\n').filter(|parts| parts.0 == self.state.today.text()).and_then(|parts| rates::read(parts.1)) {
                    Some(rates) => self.state.set_rates(Some(rates), true),
                    None if self.getting.is_none() => self.getting = Some(Getting::start(SOURCE.0, SOURCE.1, MOST)),
                    None => {}
                }
            }
        }
    }
    unsafe fn got(&mut self, data: Option<alloc::vec::Vec<u8>>) {
        let new = data.map(|data| String::from_utf8_lossy(&data).into_owned());
        let list = new.as_deref().and_then(rates::read);
        match (new, list) {
            (Some(new), Some(list)) => {
                // Geht das Ablegen nicht, fragt er beim nächsten Start noch einmal.
                _ = files::write(&place(RATES), format!("{}\n{new}", self.state.today.text()).as_bytes());
                self.state.set_rates(Some(list), true);
            }
            // Dann eben die alten, das Datum steht darunter.
            _ => self.state.set_rates(text(RATES).split_once('\n').and_then(|parts| rates::read(parts.1)), false),
        }
    }
}
impl Program for Calculator {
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
        self.state.pressed(code, held.ctrl, held.shift, held.alt)
    }
    fn letter(&mut self, c: char) {
        self.state.letter(c);
    }
    fn context(&mut self, x: i32, y: i32) {
        self.state.context(x, y);
    }
    fn pointer(&self, x: i32, y: i32) -> Pointer {
        match self.state.base.at(x, y) {
            Some(Act::Field(_)) => Pointer::Text,
            Some(Act::Plot) if self.state.mode == Mode::Graph => Pointer::Hand,
            _ => Pointer::Arrow,
        }
    }
    fn set_time(&mut self, now: u64) {
        self.state.base.tick = now;
    }
    fn next(&self) -> u32 {
        if self.getting.is_some() { self.state.next_tick().min(100) } else { self.state.next_tick() }
    }
    fn shape(&self) -> Option<Shape> {
        Some(Shape { size: self.state.size(), least: self.state.least(), above: self.state.mini })
    }
    fn front(&mut self) {
        self.state.today = unsafe { today() };
    }
    fn work(&mut self, window: u64) {
        if let Some(data) = self.getting.as_ref().and_then(Getting::take) {
            self.getting = None;
            unsafe { self.got(data) };
        }
        for job in core::mem::take(&mut self.state.jobs) {
            unsafe { self.job(window, job) };
        }
    }
    fn close(&mut self, _window: u64) -> bool {
        _ = unsafe { files::write(&place(KEPT), self.state.keep().as_bytes()) };
        true
    }
}
#[bridge::export]
pub unsafe extern "system" fn start(_peb: u64) -> u32 {
    let setup = Setup { class: "NyuRechner", name: "Rechner", size: (372, 600), least: (332, 480), drops: false, prepare: |_| String::new() };
    ExitProcess(run(setup, || Box::new(Calculator::new())))
}
