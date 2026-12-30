// SPDX-License-Identifier: GPL-2.0-or-later
//! Das Programm „Wohlbefinden“: wofür die Zeit da war, wie streng NyuOS sein soll, Fokuszeiten und Pausen. Es teilt sich Fenster und
//! Zeichnen mit der „Uhr“. Hingesehen wird im Kernel, gerechnet in `uhrwerk::care`.
use crate::{paint::{Arc, Hit, Shadow, Ui}, state::{Act, Field, Glide, Job, State, Typing, DAYS}, view::{choice, field, shut, veil, INK}};
use alloc::{format, string::{String, ToString}, vec::Vec};
use grafik::{clocks as signs, mix, sign::{self, Stroke}, Color, Rect, BOLD, NORMAL, TURN};
use uhrwerk::{care::{Day, Level, Limit, Place, Span, SITES}, times::Program};

const OFF: &[Stroke] = &[Stroke::Line(&[(100, 30), (100, 90)]), Stroke::Arc((100, 105), 63, 38, 284)];
const HAND: &[Stroke] = &[Stroke::Line(&[(58, 112), (58, 66)]), Stroke::Arc((70, 66), 12, 270, 180), Stroke::Line(&[(82, 96), (82, 48)]), Stroke::Arc((94, 48), 12, 270, 180), Stroke::Line(&[(106, 96), (106, 56)]),
    Stroke::Arc((118, 56), 12, 270, 180), Stroke::Line(&[(130, 98), (130, 72)]), Stroke::Arc((142, 72), 12, 270, 180), Stroke::Line(&[(154, 72), (154, 122)]), Stroke::Curve([(154, 122), (154, 172), (92, 188), (64, 148)]),
    Stroke::Line(&[(64, 148), (38, 114)]), Stroke::Curve([(38, 114), (32, 102), (48, 92), (58, 106)])];
const STOP: &[Stroke] = &[Stroke::Line(&[(70, 30), (130, 30), (170, 70), (170, 130), (130, 170), (70, 170), (30, 130), (30, 70), (70, 30)]), Stroke::Line(&[(70, 100), (130, 100)])];
const SCROLL: &[Stroke] = &[Stroke::Line(&[(55, 73), (55, 127)]), Stroke::Arc((100, 73), 45, 270, 180), Stroke::Line(&[(145, 73), (145, 127)]), Stroke::Arc((100, 127), 45, 90, 180), Stroke::Line(&[(100, 60), (100, 90)]),
    Stroke::Line(&[(85, 125), (100, 140), (115, 125)])];
const WALK: &[Stroke] = &[Stroke::Dot((107, 36), 15), Stroke::Line(&[(100, 75), (87, 120), (115, 140), (122, 175)]), Stroke::Line(&[(87, 120), (75, 145), (55, 170)]), Stroke::Line(&[(65, 105), (75, 85), (100, 75), (115, 95), (140, 102)])];
const DROP: &[Stroke] = &[Stroke::Curve([(100, 30), (100, 30), (150, 82), (150, 117)]), Stroke::Arc((100, 117), 50, 90, 180), Stroke::Curve([(50, 117), (50, 82), (100, 30), (100, 30)])];
const TARGET: &[Stroke] = &[Stroke::Arc((100, 100), 68, 0, 360), Stroke::Arc((100, 100), 32, 0, 360), Stroke::Dot((100, 100), 9)];
const BARS: &[Stroke] = &[Stroke::Line(&[(40, 160), (40, 100)]), Stroke::Line(&[(80, 160), (80, 50)]), Stroke::Line(&[(120, 160), (120, 80)]), Stroke::Line(&[(160, 160), (160, 120)])];
pub const HEART: &[Stroke] = &[Stroke::Curve([(100, 165), (100, 165), (35, 126), (35, 82)]), Stroke::Curve([(35, 82), (35, 44), (84, 34), (100, 69)]), Stroke::Curve([(100, 69), (116, 34), (165, 44), (165, 82)]),
    Stroke::Curve([(165, 82), (165, 126), (100, 165), (100, 165)])];
const CAMERA: &[Stroke] = &[Stroke::Line(&[(66, 32), (134, 32)]), Stroke::Arc((134, 66), 34, 0, 90), Stroke::Line(&[(168, 66), (168, 134)]), Stroke::Arc((134, 134), 34, 90, 90), Stroke::Line(&[(134, 168), (66, 168)]),
    Stroke::Arc((66, 134), 34, 180, 90), Stroke::Line(&[(32, 134), (32, 66)]), Stroke::Arc((66, 66), 34, 270, 90), Stroke::Arc((100, 100), 30, 0, 360), Stroke::Dot((139, 61), 9)];

/// Links die Seiten, rechts der Inhalt
const SIDE: i32 = 230;
const LEFT: i32 = 266;
const RIGHT: i32 = 1192;
const TOP: i32 = 12;
const BOTTOM: i32 = 848;
const GRAY: Color = 0x8d93a8;
const RED: Color = 0xc8344a;
/// So oft wird der heutige Tag neu gelesen, in Millisekunden.
const FRESH: u64 = 10_000;
/// Einmal ein- oder ausatmen, und wie oft in einer Minute
const BREATH: u64 = 4000;
const BREATHS: u64 = 15;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Do {
    Page(u8),
    Week(bool),
    Level(u8),
    /// Stelle in `Care::limits`, fünf Minuten mehr oder weniger
    Limit(usize, bool),
    /// Klappt die Auswahl neuer Seiten und Programme auf.
    Add,
    Site(usize),
    Program(usize),
    OwnProgram,
    Endless,
    Work,
    Videos,
    DropVideo(usize),
    OnlyFocus,
    Show,
    Turn(usize),
    /// Bearbeiten, hinter den vorhandenen ist es eine neue.
    Span(usize),
    Name,
    Day(u8),
    From(bool),
    To(bool),
    Keep,
    Drop,
    Shut,
    Allow,
    AllowProgram(usize),
    Refuse(usize),
    Focus,
    Hint(u8),
    Evening,
    EveningAt(bool),
    Breathe,
    Forget,
}
/// Eine Fokuszeit, die gerade bearbeitet wird
pub struct Edit {
    at: usize,
    days: u8,
    from: u16,
    to: u16,
}
#[derive(Default)]
pub struct Care {
    /// Dieses Fenster ist „Wohlbefinden“ und nicht die „Uhr“.
    pub on: bool,
    pub page: u8,
    pub week: bool,
    /// Die letzten acht Tage, heute zuletzt, auch die leeren
    pub days: Vec<(u64, Day)>,
    looked: u64,
    pub adding: bool,
    pub videos: bool,
    pub allowing: bool,
    pub sure: bool,
    pub edit: Option<Edit>,
    pub name: Field,
    pub scroll: Glide,
    pub most: i32,
    /// Seit wann die Atemübung läuft
    pub breath: Option<u64>,
}
impl State {
    fn wohl(&mut self, what: &str) -> bool {
        self.order(format!("wohl\t{what}")).is_some()
    }
    pub fn open_care(&mut self) {
        (self.care.on, self.shown) = (true, true);
        if self.clock.care.is_on() {
            self.wohl("jetzt");
        }
        self.fetch_care();
        self.care.looked = self.tick.saturating_sub(FRESH - 700);
    }
    fn fetch_care(&mut self) {
        self.care.looked = self.tick;
        let today = self.wall / 86_400;
        self.jobs.push(Job::CareDays(today.saturating_sub(7), today));
    }
    pub(crate) fn follow_care(&mut self) {
        if self.tick >= self.care.looked + FRESH {
            self.fetch_care();
        }
        if self.care.breath.is_some_and(|since| self.tick >= since + BREATH * BREATHS) {
            self.care.breath = None;
        }
    }
    /// Die gespeicherten Tage. Fehlt einer, wurde nichts gezählt.
    pub fn give_care(&mut self, days: Vec<(u64, Day)>) {
        let today = self.wall / 86_400;
        self.care.days = (today.saturating_sub(7)..=today).map(|date| (date, days.iter().find(|day| day.0 == date).map(|day| day.1.clone()).unwrap_or_default())).collect();
        self.want_pictures();
    }
    fn want_pictures(&mut self) {
        let mut new: Vec<String> = Vec::new();
        let care = &self.clock.care;
        let listed = care.limits.iter().map(|limit| &limit.what.path).chain(care.allowed.iter().map(|program| &program.path));
        for path in self.care.days.iter().flat_map(|day| day.1.places.iter().map(|place| &place.path)).chain(listed) {
            if !path.is_empty() && !new.contains(path) && !self.book.pictures.iter().any(|picture| picture.path == *path) {
                new.push(path.clone());
            }
        }
        if !new.is_empty() {
            self.jobs.push(Job::Pictures(new));
        }
    }
    /// Heute, oder in der Wochenansicht die letzten sieben Tage: zuerst die Programme, dann die Seiten, die längsten oben
    fn places(&self, sites: bool) -> Vec<Place> {
        let first = if self.care.week { 1 } else { 7 };
        let mut all: Vec<Place> = Vec::new();
        for place in self.care.days.iter().skip(first).flat_map(|day| &day.1.places).filter(|place| place.path.is_empty() == sites) {
            match all.iter_mut().find(|own| own.path == place.path && own.name == place.name) {
                Some(own) => for part in &place.parts {
                    match own.parts.iter_mut().find(|own| own.0 == part.0) {
                        Some(own) => own.1 += part.1,
                        None => own.parts.push(part.clone()),
                    }
                },
                None => all.push(place.clone()),
            }
        }
        all.sort_by_key(|place| core::cmp::Reverse(place.total()));
        all
    }
    fn care_day(&self) -> Option<&Day> {
        self.care.days.last().map(|day| &day.1)
    }
    /// Programme der letzten Tage, die `listed` noch nicht kennt
    fn known(&self, listed: &[Program]) -> Vec<Program> {
        let mut all: Vec<Program> = Vec::new();
        for place in self.care.days.iter().rev().flat_map(|day| &day.1.places).filter(|place| !place.path.is_empty()) {
            if !listed.iter().any(|own| own.path.eq_ignore_ascii_case(&place.path)) && !all.iter().any(|own| own.path == place.path) {
                all.push(Program::new(&place.path, &place.name));
            }
        }
        all.truncate(8);
        all
    }
    fn free_sites(&self) -> Vec<&'static str> {
        SITES.iter().map(|site| site.0).filter(|name| !self.clock.care.limits.iter().any(|limit| limit.what.path.is_empty() && limit.what.name == *name)).collect()
    }
    fn limited(&self) -> Vec<Program> {
        self.clock.care.limits.iter().map(|limit| limit.what.clone()).filter(|what| !what.path.is_empty()).collect()
    }
    pub(crate) fn care_act(&mut self, act: Do) {
        let tick = self.tick;
        self.care.sure &= act == Do::Forget;
        let shift = |minute: u16, on: bool| (i32::from(minute) + if on { 15 } else { -15 }).rem_euclid(1440) as u16;
        match act {
            Do::Page(page) => {
                (self.care.page, self.care.scroll, self.care.adding, self.care.videos, self.care.allowing) = (page, Glide::at(0), false, false, false);
                (self.typing, self.care.edit) = (None, None);
            }
            Do::Week(week) => self.care.week = week,
            Do::Level(level) => _ = self.wohl(&format!("stufe\t{level}")),
            Do::Limit(at, more) => if let Some(Limit { what, minutes }) = self.clock.care.limits.get(at).cloned() {
                // Unter fünf Minuten verschwindet der Eintrag.
                let minutes = if more { minutes + 5 } else { minutes - 5 };
                self.wohl(&format!("grenze\t{}\t{}\t{minutes}", what.path, what.name));
            },
            Do::Add => self.care.adding ^= true,
            Do::Site(at) => if let Some(name) = self.free_sites().get(at) {
                self.care.adding = !self.wohl(&format!("grenze\t\t{name}\t30"));
            },
            Do::Program(at) => if let Some(program) = self.known(&self.limited()).get(at).cloned() {
                self.care.adding = !self.wohl(&format!("grenze\t{}\t{}\t30", program.path, program.name));
            },
            Do::OwnProgram => self.jobs.push(Job::OwnProgram),
            Do::Endless => _ = self.wohl("endlos"),
            Do::Work => _ = self.wohl("arbeit"),
            Do::Videos => self.care.videos ^= true,
            Do::DropVideo(at) => if let Some(title) = self.clock.care.videos.get(at).map(|video| video.0.clone()) {
                self.wohl(&format!("video-weg\t{title}"));
                self.care.videos &= !self.clock.care.videos.is_empty();
            },
            Do::OnlyFocus => _ = self.wohl("nur-fokus"),
            Do::Show => _ = self.wohl("zeigen"),
            Do::Turn(at) => _ = self.wohl(&format!("zeit-an\t{at}")),
            Do::Span(at) => {
                let span = self.clock.care.spans.get(at);
                self.care.edit = Some(span.map_or(Edit { at, days: 31, from: 540, to: 1020 }, |span| Edit { at, days: span.days, from: span.from, to: span.to }));
                self.care.name = Field::new(span.map_or("", |span| &span.name));
                (self.typing, self.typed) = (span.is_none().then_some(Typing::Span), tick);
            }
            Do::Name => (self.typing, self.typed) = (Some(Typing::Span), tick),
            Do::Day(day) => if let Some(edit) = &mut self.care.edit {
                // Ein Tag muss bleiben.
                if edit.days != 1 << day {
                    edit.days ^= 1 << day;
                }
            },
            Do::From(on) => if let Some(edit) = &mut self.care.edit {
                edit.from = shift(edit.from, on);
                if edit.from == edit.to {
                    edit.to = shift(edit.to, on);
                }
            },
            Do::To(on) => if let Some(edit) = &mut self.care.edit {
                edit.to = shift(edit.to, on);
                if edit.from == edit.to {
                    edit.to = shift(edit.to, on);
                }
            },
            Do::Keep => {
                self.typing = None;
                let name = self.care.name.text.trim().to_string();
                let name = if name.is_empty() { "Fokuszeit" } else { &name };
                if let Some(Edit { at, days, from, to }) = self.care.edit.take() {
                    self.wohl(&format!("zeit\t{at}\t{name}\t{days}\t{from}\t{to}"));
                }
            }
            Do::Drop => if let Some(edit) = self.care.edit.take() {
                self.wohl(&format!("zeit-weg\t{}", edit.at));
            },
            Do::Shut => (self.care.edit, self.typing) = (None, None),
            Do::Allow => self.care.allowing ^= true,
            Do::AllowProgram(at) => if let Some(program) = self.known(&self.clock.care.allowed).get(at).cloned() {
                self.care.allowing = !self.wohl(&format!("darf\t{}\t{}", program.path, program.name));
            },
            Do::Refuse(at) => if let Some(program) = self.clock.care.allowed.get(at).cloned() {
                self.wohl(&format!("darf\t{}\t{}", program.path, program.name));
            },
            Do::Focus => _ = self.order("fokus\tweiter".into()),
            Do::Hint(at) => _ = self.wohl(&format!("hinweis\t{at}")),
            Do::Evening => _ = self.wohl(if self.clock.care.evening.is_some() { "feierabend\t" } else { "feierabend\t1080" }),
            Do::EveningAt(on) => if let Some(at) = self.clock.care.evening {
                self.wohl(&format!("feierabend\t{}", (i32::from(at) + if on { 30 } else { -30 }).rem_euclid(1440)));
            },
            Do::Breathe => self.care.breath = if self.care.breath.is_some() { None } else { Some(tick) },
            Do::Forget if !self.care.sure => self.care.sure = true,
            Do::Forget => {
                self.wohl("leeren");
                self.jobs.push(Job::Forget);
                self.care.sure = false;
                self.give_care(Vec::new());
            }
        }
        self.want_pictures();
    }
    /// Ein Programm, das jemand als Datei ausgesucht hat
    pub(crate) fn care_program(&mut self, path: &str, name: &str) {
        if self.care.page == 2 {
            self.care.allowing = !self.wohl(&format!("darf\t{path}\t{name}"));
        } else {
            self.care.adding = !self.wohl(&format!("grenze\t{path}\t{name}\t30"));
        }
        self.want_pictures();
    }
    /// Tasten, die nur hier etwas bedeuten
    pub(crate) fn care_key(&mut self, key: u32, ctrl: bool, shift: bool) -> Option<bool> {
        match key {
            9 if ctrl => self.care_act(Do::Page((self.care.page + if shift { 3 } else { 1 }) % 4)),
            0x31..=0x34 if ctrl => self.care_act(Do::Page((key - 0x31) as u8)),
            0x1b if self.care.edit.is_some() => self.care_act(Do::Shut),
            0x1b if self.care.adding || self.care.videos || self.care.allowing => (self.care.adding, self.care.videos, self.care.allowing) = (false, false, false),
            0xd if self.care.edit.is_some() && self.focus.is_none() => self.care_act(Do::Keep),
            0x26 | 0x28 => self.care_scroll(if key == 0x26 { -80 } else { 80 }),
            0x21 | 0x22 => self.care_scroll(if key == 0x21 { -600 } else { 600 }),
            0xd | 0x20 if self.focus.is_none() => return Some(false),
            0xd | 0x20 | 9 => return None,
            _ => return Some(false),
        }
        Some(true)
    }
    pub(crate) fn care_scroll(&mut self, by: i32) {
        if self.care.edit.is_none() {
            self.care.scroll.go((self.care.scroll.goal() + by).clamp(0, self.care.most), 300, self.tick);
        }
    }
}

/// Zeit in Worten, unter einer Stunde nur Minuten
fn long(seconds: u64) -> String {
    let minutes = seconds / 60;
    if minutes < 60 { format!("{minutes} Min.") } else { format!("{}:{:02} Std.", minutes / 60, minutes % 60) }
}
fn clock_text(minute: u16) -> String {
    format!("{}:{:02}", minute / 60, minute % 60)
}
/// „Montag bis Freitag“, „Dienstag und Donnerstag“
fn days_text(days: u8) -> String {
    let on: Vec<usize> = (0..7).filter(|day| days >> day & 1 != 0).collect();
    match on[..] {
        [] => String::new(),
        [_, .., _] if on.len() == 7 => "Jeden Tag".into(),
        [first, .., last] if on.len() > 2 && last - first + 1 == on.len() => format!("{} bis {}", DAYS[first], DAYS[last]),
        [ref most @ .., last] if !most.is_empty() => format!("{} und {}", most.iter().map(|&day| if most.len() > 1 { &DAYS[day][..2] } else { DAYS[day] }).collect::<Vec<_>>().join(", "), if most.len() > 1 { &DAYS[last][..2] } else { DAYS[last] }),
        [only, ..] => DAYS[only].into(),
    }
}
/// Farbige Kachel mit Zeichen, oben heller als unten
fn tile(ui: &mut Ui, area: &Rect, strokes: &[Stroke], color: Color) {
    let side = area.width();
    ui.plate(area, side * 32 / 100, (color, 255), (0, 0), Some(Shadow { color, alpha: 80, blur: side / 5, down: side / 10 }));
    for step in 0..3 {
        ui.plate(&Rect { bottom: area.top + side * (3 - step) / 4 + side / 8, ..*area }, side * 32 / 100, (0xffffff, 16), (0, 0), None);
    }
    ui.sign(strokes, ((area.left + area.right) / 2, (area.top + area.bottom) / 2), side * 6 / 10, if ui.look.on_accent == 0xffffff || color != ui.look.accent { 0xffffff } else { ui.look.on_accent });
}
/// Das Symbol eines Programms oder das Zeichen einer Seite
fn picture(state: &State, ui: &mut Ui, area: &Rect, path: &str, name: &str) {
    if !path.is_empty() {
        return crate::book::picture(state, ui, area, path);
    }
    let (color, strokes): (Color, &[Stroke]) = match name {
        "YouTube" => (0xf00000, sign::PLAY),
        "Instagram" => (0xd7327e, CAMERA),
        "TikTok" => (0x1b1a1f, sign::NOTE),
        "Facebook" => (0x1877f2, sign::PERSON),
        "X" | "Threads" => (0x1b1a1f, sign::BUBBLE),
        "Reddit" => (0xff4500, sign::BUBBLE),
        "Twitch" => (0x9146ff, sign::GAMEPAD),
        "Pinterest" => (0xe60023, sign::PIN),
        "Netflix" => (0xb20710, sign::PLAY),
        "Bluesky" => (0x1185fe, sign::BUBBLE),
        _ => (0x8a90a6, signs::WORLD),
    };
    tile(ui, area, strokes, color);
}
fn card(ui: &mut Ui, area: &Rect) {
    let look = ui.look;
    ui.plate(area, 22, (look.card, 255), (0, 0), Some(Shadow { color: INK, alpha: 26, blur: 18, down: 7 }));
}
fn line(ui: &mut Ui, left: i32, right: i32, y: i32) {
    let look = ui.look;
    ui.plate(&Rect::new(left, y, right, y + 1), 0, (look.text, 18), (0, 0), None);
}
/// Knopf mit Schrift, `main` in der Akzentfarbe. Liefert seine Fläche.
fn button(ui: &mut Ui, area: Rect, word: &str, main: bool, act: Do) {
    let (look, act) = (ui.look, Act::Care(act));
    let hot = ui.is_hot(act);
    if main {
        ui.plate(&area, 14, (look.accent, 255), (0, 0), Some(Shadow { color: look.accent, alpha: if hot { 150 } else { 100 }, blur: 16, down: 7 }));
    } else {
        ui.plate(&area, 14, (look.text, if hot { 30 } else { 16 }), (0, 0), None);
    }
    ui.center(&BOLD, 15, ((area.left + area.right) / 2, (area.top + area.bottom) / 2), word, if main { look.on_accent } else { look.text });
    ui.hit(area, act);
}
fn small(ui: &mut Ui, x: i32, y: i32, strokes: &[Stroke], act: Do) {
    let (look, act, area) = (ui.look, Act::Care(act), Rect::sized(x - 17, y - 17, 34, 34));
    ui.plate(&area, 17, (look.text, if ui.is_hot(act) { 34 } else { 16 }), (0, 0), None);
    ui.sign(strokes, (x, y), 20, look.text);
    ui.hit(area, act);
}
/// Eine Zeile mit Kachel, Titel und Erklärung. Liefert ihre Mitte.
fn entry(ui: &mut Ui, (left, right): (i32, i32), top: i32, (strokes, color): (&[Stroke], Color), title: &str, below: &str, room: i32) -> i32 {
    let (look, middle) = (ui.look, top + 31);
    tile(ui, &Rect::sized(left, middle - 19, 38, 38), strokes, color);
    ui.within(&BOLD, 16, (left + 54, if below.is_empty() { middle } else { middle - 10 }), right - left - 54 - room, title, look.text);
    ui.within(&NORMAL, 14, (left + 54, middle + 11), right - left - 54 - room, below, look.soft);
    middle
}
fn toggle(ui: &mut Ui, right: i32, middle: i32, on: bool, act: Do) {
    let off = (ui.look.text, 38);
    ui.switch(right, middle, on, Act::Care(act), off);
}
/// Balken mit Beschriftung, der letzte ist heute oder jetzt.
fn bars(ui: &mut Ui, area: &Rect, values: &[(String, u64)]) {
    let look = ui.look;
    let (count, most) = (values.len() as i32, values.iter().map(|value| value.1).max().unwrap_or(0).max(1));
    let gap = if count > 10 { 10 } else { 14 };
    for (at, (word, value)) in values.iter().enumerate() {
        let left = area.left + (area.width() + gap) * at as i32 / count;
        let right = area.left + (area.width() + gap) * (at as i32 + 1) / count - gap;
        let last = at + 1 == values.len();
        let tall = if *value == 0 { 0 } else { ((value * (area.height() - 28) as u64 / most) as i32).max(6) };
        let bar = Rect::new(left, area.bottom - 28 - tall, right, area.bottom - 28);
        if tall > 0 {
            let color = if last { look.accent } else { mix(look.accent, look.card, 95) };
            ui.plate(&bar, 8, (color, 255), (0, 0), last.then_some(Shadow { color: look.accent, alpha: 90, blur: 12, down: 5 }));
            // Oben heller, wie im Rest des Systems
            for step in 1..4 {
                ui.plate(&Rect { bottom: bar.top + (tall * step / 4).max(4), ..bar }, 8, (look.card, 14), (0, 0), None);
            }
        }
        ui.center(if last { &BOLD } else { &NORMAL }, 13, ((left + right) / 2, area.bottom - 9), word, if last { look.text } else { look.soft });
    }
}
/// Zeichnet alles außer den Fensterknöpfen.
pub(crate) fn draw(state: &mut State, ui: &mut Ui, whole: &Rect) {
    let look = ui.look;
    ui.text(&BOLD, 18, 24, 34, "Wohlbefinden", look.ink);
    let pages: [(&str, &[Stroke]); 4] = [("Übersicht", BARS), ("Beim Scrollen", SCROLL), ("Fokuszeiten", TARGET), ("Gut zu dir", HEART)];
    for (at, (word, strokes)) in pages.into_iter().enumerate() {
        let (area, act) = (Rect::sized(14, 66 + 50 * at as i32, SIDE - 26, 46), Act::Care(Do::Page(at as u8)));
        let on = usize::from(state.care.page) == at;
        if on {
            ui.plate(&area, 14, (look.card, 255), (0, 0), Some(Shadow { color: INK, alpha: 26, blur: 12, down: 5 }));
        } else if ui.is_hot(act) {
            ui.plate(&area, 14, look.glass, (0, 0), None);
        }
        let middle = area.top + 23;
        tile(ui, &Rect::sized(area.left + 12, middle - 14, 28, 28), strokes, look.accent);
        ui.text(if on { &BOLD } else { &NORMAL }, 15, area.left + 52, middle, word, look.text);
        ui.hit(area, act);
    }
    let shown = Rect::new(SIDE, whole.top.max(0) + TOP, whole.right - TOP, whole.bottom.min(BOTTOM + 200) - TOP);
    ui.plate(&shown, 18, look.glass, look.edge, None);
    let first = shown.top - state.care.scroll.now(state.tick).min(state.care.most);
    let hits = {
        let mut canvas = ui.canvas.clipped(&shown);
        let mut part = Ui { canvas: &mut canvas, cache: ui.cache, hits: Vec::new(), hot: ui.hot, down: ui.down, focus: ui.focus, look };
        let end = match state.care.page {
            0 => overview(state, &mut part, first),
            1 => scrolling(state, &mut part, first),
            2 => spans(state, &mut part, first),
            _ => good(state, &mut part, first),
        };
        state.care.most = (end - first + 24 - shown.height()).max(0);
        part.hits
    };
    ui.hits.extend(hits.into_iter().map(|hit| Hit { area: hit.area.meet(&shown), ..hit }).filter(|hit| !hit.area.is_empty()));
}
fn heading(ui: &mut Ui, top: i32, title: &str, below: &str) {
    let look = ui.look;
    ui.text(&BOLD, 27, LEFT, top + 46, title, look.text);
    ui.text(&NORMAL, 15, LEFT, top + 78, below, look.soft);
}
fn overview(state: &State, ui: &mut Ui, top: i32) -> i32 {
    let (look, care) = (ui.look, &state.care);
    let empty = Day::default();
    let today = state.care_day().unwrap_or(&empty);
    let week: u64 = care.days.iter().skip(1).map(|day| day.1.total()).sum();
    let counted = care.days.iter().skip(1).filter(|day| day.1.total() > 0).count() as u64;
    ui.text(&NORMAL, 15, LEFT, top + 38, if care.week { "Im Schnitt am Tag" } else { "Heute am Bildschirm" }, look.soft);
    let time = if care.week { week / counted.max(1) } else { today.total() };
    let text = format!("{}:{:02}", time / 3600, time / 60 % 60);
    ui.digits(&NORMAL, 54, (LEFT - 2, top + 80), 0, &text, look.text);
    ui.text(&NORMAL, 22, LEFT + Ui::digits_width(&NORMAL, 54, &text) + 12, top + 89, "Std.", look.text);
    let before = care.days.iter().rev().nth(1).map_or(0, |day| day.1.total() / 60);
    let below = match (care.week, before, today.total() / 60) {
        (true, ..) => "Letzte sieben Tage".to_string(),
        (_, 0, _) => if state.clock.care.is_on() { "Gezählt wird, seit es eingeschaltet ist".into() } else { "Es wird nichts gezählt, solange unten „Aus“ steht".into() },
        (_, before, now) if now < before => format!("{} weniger als gestern", long((before - now) * 60)),
        (_, before, now) if now > before => format!("{} mehr als gestern", long((now - before) * 60)),
        _ => "So viel wie gestern".into(),
    };
    ui.text(&NORMAL, 15, LEFT, top + 128, &below, look.soft);
    choice(ui, Rect::sized(RIGHT - 160, top + 62, 160, 42), &[("Tag", !care.week, Act::Care(Do::Week(false))), ("Woche", care.week, Act::Care(Do::Week(true)))]);
    let mut y = top + 154;
    let chart = Rect::new(LEFT, y, RIGHT, y + 190);
    card(ui, &chart);
    let now = (state.wall % 86_400 / 3600) as usize;
    let values: Vec<(String, u64)> = if care.week {
        care.days.iter().skip(1).map(|(date, day)| (if *date == state.wall / 86_400 { "Heute".into() } else { DAYS[(date % 7) as usize][..2].into() }, day.total())).collect()
    } else {
        // Vom ersten Mal am PC bis jetzt, und immer wenigstens acht Stunden
        let first = today.hours.iter().position(|&hour| hour > 0).unwrap_or(now).min(now.saturating_sub(7));
        (first..=now.max(first + 7).min(23)).map(|hour| (format!("{hour} Uhr"), u64::from(today.hours[hour]))).collect()
    };
    bars(ui, &Rect::new(chart.left + 22, chart.top + 18, chart.right - 22, chart.bottom - 8), &values);
    y = chart.bottom + 18;
    let half = (RIGHT - LEFT - 18) / 2;
    for sites in [false, true] {
        let left = if sites { RIGHT - half } else { LEFT };
        let area = Rect::sized(left, y, half, 318);
        card(ui, &area);
        ui.text(&BOLD, 16, left + 22, y + 32, if sites { "Seiten" } else { "Programme" }, look.text);
        if sites {
            ui.right(&NORMAL, 14, (area.right - 22, y + 32), "aus allen Browsern", look.soft);
        }
        let places = state.places(sites);
        let most = places.first().map_or(1, Place::total).max(1);
        if places.is_empty() {
            ui.center(&NORMAL, 15, ((area.left + area.right) / 2, y + 170), if sites { "Noch keine bekannte Seite" } else { "Noch nichts gezählt" }, look.soft);
        }
        for (at, place) in places.iter().take(4).enumerate() {
            let row = y + 56 + 64 * at as i32;
            picture(state, ui, &Rect::sized(left + 22, row + 10, 36, 36), &place.path, &place.name);
            let (from, to) = (left + 72, area.right - 22);
            let time = long(u64::from(place.total()));
            ui.within(&BOLD, 15, (from, row + if sites { 9 } else { 17 }), to - from - BOLD.width(&time, 15) - 12, &place.name, look.text);
            ui.right(&BOLD, 15, (to, row + if sites { 9 } else { 17 }), &time, look.text);
            if sites {
                let words = match &place.parts[..] {
                    [only] => format!("Nur in {}", only.0),
                    parts => parts.iter().take(3).map(|part| format!("{} {}", part.0, part.1 / 60)).collect::<Vec<_>>().join(", ") + ", zusammen gezählt",
                };
                ui.within(&NORMAL, 13, (from, row + 29), to - from, &words, look.soft);
            }
            let bar = Rect::new(from, row + 41, to, row + 48);
            ui.plate(&bar, 3, look.track, (0, 0), None);
            ui.plate(&Rect { right: from + ((to - from) as i64 * i64::from(place.total()) / i64::from(most)).max(8) as i32, ..bar }, 3, (look.accent, 255), (0, 0), None);
            if at < 3 && at + 1 < places.len() {
                line(ui, from, to, row + 61);
            }
        }
    }
    y += 336;
    let area = Rect::new(LEFT, y, RIGHT, y + 66);
    card(ui, &area);
    let level = state.clock.care.level;
    let below = ["NyuOS sagt nichts", "Stupst dich an, wenn du hängen bleibst", "Legt es nach zehn Sekunden klein zur Seite"][level as usize];
    entry(ui, (LEFT + 22, RIGHT), y + 2, (SCROLL, look.accent), "Beim Scrollen", below, 300);
    choice(ui, Rect::sized(RIGHT - 262, y + 12, 246, 42), &levels(level));
    area.bottom
}
fn levels(level: Level) -> [(&'static str, bool, Act); 3] {
    [("Aus", level == Level::Off, Act::Care(Do::Level(0))), ("Erinnern", level == Level::Remind, Act::Care(Do::Level(1))), ("Streng", level == Level::Strict, Act::Care(Do::Level(2)))]
}
/// Bekannte Programme und eine Datei zum Hinzufügen. Liefert, wo es aufhört.
fn programs(state: &State, ui: &mut Ui, (left, right): (i32, i32), mut top: i32, listed: &[Program], act: impl Fn(usize) -> Do) -> i32 {
    let look = ui.look;
    for (at, program) in state.known(listed).iter().enumerate() {
        let (row, act) = (Rect::new(left - 10, top, right + 10, top + 50), Act::Care(act(at)));
        if ui.is_hot(act) {
            ui.plate(&row, 14, (look.accent, 26), (0, 0), None);
        }
        picture(state, ui, &Rect::sized(left + 3, top + 9, 32, 32), &program.path, &program.name);
        ui.within(&NORMAL, 16, (left + 54, top + 25), right - left - 100, &program.name, look.text);
        ui.sign(sign::PLUS, (right - 17, top + 25), 20, look.soft);
        ui.hit(row, act);
        top += 50;
    }
    let (row, act) = (Rect::new(left - 10, top, right + 10, top + 50), Act::Care(Do::OwnProgram));
    if ui.is_hot(act) {
        ui.plate(&row, 14, (look.accent, 26), (0, 0), None);
    }
    ui.sign(sign::DIRECTORY, (left + 19, top + 25), 26, look.accent);
    ui.text(&NORMAL, 16, left + 54, top + 25, "Datei auswählen …", look.text);
    ui.hit(row, act);
    top + 58
}
fn scrolling(state: &State, ui: &mut Ui, top: i32) -> i32 {
    let (look, rules) = (ui.look, &state.clock.care);
    heading(ui, top, "Beim Scrollen", "Du entscheidest, wie streng NyuOS mit dir ist. Ab Werk ist es aus.");
    let mut y = top + 104;
    let wide = (RIGHT - LEFT - 32) / 3;
    let cards: [(&[Stroke], &str, &str, Level); 3] = [(OFF, "Aus", "Sagt nichts", Level::Off), (HAND, "Erinnern", "Stupst dich an, ein Klick und weg", Level::Remind), (STOP, "Streng", "Legt es nach 10 Sekunden zur Seite", Level::Strict)];
    for (at, (strokes, word, below, level)) in cards.into_iter().enumerate() {
        let (area, act) = (Rect::sized(LEFT + (wide + 16) * at as i32, y, wide, 124), Act::Care(Do::Level(at as u8)));
        let on = rules.level == level;
        if on {
            ui.plate(&area.grown(2), 24, (look.accent, 255), (0, 0), Some(Shadow { color: look.accent, alpha: 70, blur: 22, down: 9 }));
        }
        ui.plate(&area, 22, (look.card, if on || ui.is_hot(act) { 255 } else { 200 }), (0, 0), None);
        tile(ui, &Rect::sized(area.left + 18, y + 16, 44, 44), strokes, if on && level > Level::Off { look.accent } else { GRAY });
        ui.text(&BOLD, 16, area.left + 18, y + 80, word, look.text);
        ui.within(&NORMAL, 14, (area.left + 18, y + 102), wide - 32, below, look.soft);
        ui.hit(area, act);
    }
    y += 142;
    let (left, right) = (LEFT + 22, RIGHT - 22);
    // Wie hoch eine Karte wird, steht fest, bevor sie gemalt wird.
    let (sites, known) = (state.free_sites(), state.known(&state.limited()));
    let more = if state.care.adding { (sites.len() as i32 + 2) / 3 * 50 + 50 * (known.len() as i32 + 1) + 20 } else { 0 };
    let high = 48 + 62 * (rules.limits.len() as i32 + 1) + more;
    card(ui, &Rect::new(LEFT, y, RIGHT, y + high));
    ui.text(&BOLD, 16, left, y + 28, "So viel pro Tag", look.text);
    let mut row = y + 44;
    for (at, limit) in rules.limits.iter().enumerate() {
        let middle = row + 31;
        picture(state, ui, &Rect::sized(left, middle - 19, 38, 38), &limit.what.path, &limit.what.name);
        ui.within(&BOLD, 16, (left + 54, middle - 10), 420, &limit.what.name, look.text);
        let used = state.care_day().and_then(|day| day.places.iter().find(|place| place.path.eq_ignore_ascii_case(&limit.what.path) && (!place.path.is_empty() || place.name == limit.what.name))).map_or(0, Place::total) / 60;
        let below = format!("Heute {used} Minuten{}", if limit.what.path.is_empty() { ", in allen Browsern zusammen" } else { "" });
        ui.text(&NORMAL, 14, left + 54, middle + 11, &below, look.soft);
        small(ui, right - 142, middle, if limit.minutes <= 5 { sign::BIN } else { signs::MINUS }, Do::Limit(at, false));
        ui.center(&BOLD, 15, (right - 80, middle), &format!("{} Min.", limit.minutes), look.text);
        small(ui, right - 17, middle, sign::PLUS, Do::Limit(at, true));
        line(ui, left + 54, right, row + 62);
        row += 62;
    }
    let area = Rect::new(LEFT + 8, row + 2, RIGHT - 8, row + 60);
    if ui.is_hot(Act::Care(Do::Add)) {
        ui.plate(&area, 16, (look.text, 10), (0, 0), None);
    }
    entry(ui, (left, right), row, (sign::PLUS, GRAY), "Seite oder Programm …", "Was dich ablenkt, weißt nur du", 0);
    ui.hit(area, Act::Care(Do::Add));
    row += 62;
    if state.care.adding {
        row += 4;
        let wide = (right - left) / 3;
        for (at, name) in sites.iter().enumerate() {
            let (cell, act) = (Rect::sized(left + wide * (at as i32 % 3), row + 50 * (at as i32 / 3), wide, 50), Act::Care(Do::Site(at)));
            if ui.is_hot(act) {
                ui.plate(&cell.grown(-2), 14, (look.accent, 26), (0, 0), None);
            }
            picture(state, ui, &Rect::sized(cell.left + 3, cell.top + 9, 32, 32), "", name);
            ui.text(&NORMAL, 16, cell.left + 50, cell.top + 25, name, look.text);
            ui.hit(cell, act);
        }
        row += (sites.len() as i32 + 2) / 3 * 50;
        programs(state, ui, (left, right), row, &state.limited(), Do::Program);
    }
    y += high + 16;
    let shown = if state.care.videos { rules.videos.len() as i32 } else { 0 };
    let high = 62 * 3 + 12 + 40 * shown;
    card(ui, &Rect::new(LEFT, y, RIGHT, y + high));
    let mut row = y + 6;
    let middle = entry(ui, (left, right), row, (SCROLL, look.accent), "Endloses Scrollen erkennen", "Auch auf anderen Seiten: zehn Minuten scrollen, ohne zu tippen", 90);
    toggle(ui, right, middle, rules.endless, Do::Endless);
    line(ui, left + 54, right, row + 62);
    row += 62;
    let middle = entry(ui, (left, right), row, (sign::PEN, look.accent), "Videos für die Arbeit laufen weiter", "Ist es unklar, fragt NyuOS einmal und merkt es sich", 200);
    toggle(ui, right, middle, rules.work, Do::Work);
    if !rules.videos.is_empty() {
        let word = if rules.videos.len() == 1 { "1 Video".into() } else { format!("{} Videos", rules.videos.len()) };
        let wide = BOLD.width(&word, 15) + 32;
        button(ui, Rect::sized(right - 74 - wide, middle - 18, wide, 36), &word, false, Do::Videos);
    }
    row += 62;
    for (at, (title, work)) in rules.videos.iter().enumerate().take(shown as usize) {
        ui.within(&NORMAL, 15, (left + 54, row + 20), right - left - 220, title, look.text);
        ui.right(&NORMAL, 14, (right - 48, row + 20), if *work { "Arbeit" } else { "Freizeit" }, look.soft);
        shut(ui, right - 17, row + 20, Act::Care(Do::DropVideo(at)));
        row += 40;
    }
    line(ui, left + 54, right, row);
    let middle = entry(ui, (left, right), row, (TARGET, look.accent), "Nur in Fokuszeiten", "Sonst lässt NyuOS dich in Ruhe", 90);
    toggle(ui, right, middle, rules.only_focus, Do::OnlyFocus);
    y += high + 18;
    ui.text(&NORMAL, 14, LEFT, y + 22, "Alles bleibt auf diesem PC. Private Fenster zählen nie mit.", look.soft);
    let mut end = RIGHT;
    if rules.level > Level::Off {
        button(ui, Rect::sized(RIGHT - 172, y, 172, 44), "So sieht das aus", true, Do::Show);
        end -= 184;
    }
    let (word, act) = (if state.care.sure { "Wirklich alles?" } else { "Alles löschen …" }, Do::Forget);
    let wide = BOLD.width(word, 15) + 34;
    let area = Rect::sized(end - wide, y, wide, 44);
    ui.plate(&area, 14, (look.text, if ui.is_hot(Act::Care(act)) { 30 } else { 14 }), (0, 0), None);
    ui.center(&BOLD, 15, ((area.left + area.right) / 2, y + 22), word, if look.text == INK { RED } else { 0xff8a96 });
    ui.hit(area, Act::Care(act));
    y + 44
}
/// Die Woche als Plan geht von acht bis zweiundzwanzig Uhr. Was früher oder später liegt, macht ihn weiter.
fn spans(state: &State, ui: &mut Ui, top: i32) -> i32 {
    let (look, rules) = (ui.look, &state.clock.care);
    heading(ui, top, "Fokuszeiten", "In dieser Zeit bleibt alles still, was nicht dazugehört.");
    let mut y = top + 104;
    let area = Rect::new(LEFT, y, RIGHT, y + 372);
    card(ui, &area);
    let over = |span: &Span| span.to < span.from;
    let first = rules.spans.iter().map(|span| if over(span) { 0 } else { span.from / 60 }).min().unwrap_or(8).min(8);
    let last = rules.spans.iter().map(|span| if over(span) { 24 } else { span.to.div_ceil(60) }).max().unwrap_or(22).max(22);
    let (from, to) = (LEFT + 56, RIGHT - 22);
    let place = |minute: u16| from + (to - from) * (i32::from(minute) - i32::from(first) * 60) / (i32::from(last - first) * 60);
    let today = state.wall / 86_400 % 7;
    for day in 0..7 {
        let row = Rect::sized(from, y + 20 + 45 * day, to - from, 35);
        ui.text(if today == day as u64 { &BOLD } else { &NORMAL }, 14, LEFT + 22, row.top + 17, &DAYS[day as usize][..2], if today == day as u64 { look.text } else { look.soft });
        ui.plate(&row, 9, look.track, (0, 0), None);
        for (at, span) in rules.spans.iter().enumerate().filter(|(_, span)| span.on) {
            let on = |day: i32| span.days >> day.rem_euclid(7) & 1 != 0;
            let parts = if over(span) { [on(day).then_some((span.from, last * 60)), on(day - 1).then_some((first * 60, span.to))] } else { [on(day).then_some((span.from, span.to)), None] };
            for (begin, end) in parts.into_iter().flatten() {
                let (block, act) = (Rect::new(place(begin), row.top, place(end), row.bottom), Act::Care(Do::Span(at)));
                let soft = at % 2 == 1;
                ui.plate(&block, 9, (if soft { mix(look.accent, look.card, 100) } else { look.accent }, 255), (0, 0), Some(Shadow { color: look.accent, alpha: if ui.is_hot(act) { 130 } else { 60 }, blur: 8, down: 3 }));
                ui.within(&BOLD, 14, (block.left + 12, row.top + 17), block.width() - 18, &span.name, if soft { INK } else { look.on_accent });
                ui.hit(block, act);
            }
        }
    }
    for hour in (first + 1..last).step_by(2) {
        ui.center(&NORMAL, 13, (place(hour * 60), y + 350), &format!("{hour}:00"), look.soft);
    }
    y = area.bottom + 18;
    let half = (RIGHT - LEFT - 18) / 2;
    let high = 44 + 62 * (rules.spans.len() as i32 + 1) + 8;
    card(ui, &Rect::sized(LEFT, y, half, high));
    let (left, right) = (LEFT + 22, LEFT + half - 22);
    ui.text(&BOLD, 16, left, y + 28, "Deine Zeiten", look.text);
    let mut row = y + 44;
    for (at, span) in rules.spans.iter().enumerate() {
        let (area, act) = (Rect::new(LEFT + 8, row + 2, right - 66, row + 60), Act::Care(Do::Span(at)));
        if ui.is_hot(act) {
            ui.plate(&area, 16, (look.text, 10), (0, 0), None);
        }
        let below = format!("{}, {} bis {}", days_text(span.days), clock_text(span.from), clock_text(span.to));
        let middle = entry(ui, (left, right), row, (sign::PEN, look.accent), &span.name, &below, 72);
        ui.hit(area, act);
        toggle(ui, right, middle, span.on, Do::Turn(at));
        line(ui, left + 54, right, row + 62);
        row += 62;
    }
    let (area, act) = (Rect::new(LEFT + 8, row + 2, right + 14, row + 60), Do::Span(rules.spans.len()));
    if ui.is_hot(Act::Care(act)) {
        ui.plate(&area, 16, (look.text, 10), (0, 0), None);
    }
    entry(ui, (left, right), row, (sign::PLUS, GRAY), "Neue Fokuszeit …", "", 0);
    ui.hit(area, Act::Care(act));

    let (left, right) = (RIGHT - half + 22, RIGHT - 22);
    let lines = (rules.allowed.len() as i32 + 1).div_euclid(7) + i32::from((rules.allowed.len() + 1) % 7 != 0);
    let more = if state.care.allowing { 50 * (state.known(&rules.allowed).len() as i32 + 1) + 12 } else { 0 };
    let tall = 44 + 56 * lines + more + 76;
    card(ui, &Rect::sized(RIGHT - half, y, half, tall));
    ui.text(&BOLD, 16, left, y + 28, "Das darf trotzdem", look.text);
    let cell = |at: usize| Rect::sized(left + 56 * (at as i32 % 7), y + 48 + 56 * (at as i32 / 7), 42, 42);
    for (at, program) in rules.allowed.iter().enumerate() {
        let (area, act) = (cell(at), Act::Care(Do::Refuse(at)));
        picture(state, ui, &area, &program.path, &program.name);
        if ui.is_hot(act) {
            ui.plate(&area, 12, (0x1b1a1f, 150), (0, 0), None);
            ui.sign(signs::CROSS, ((area.left + area.right) / 2, (area.top + area.bottom) / 2), 24, 0xffffff);
        }
        ui.hit(area, act);
    }
    let (area, act) = (cell(rules.allowed.len()), Act::Care(Do::Allow));
    ui.plate(&area, 14, (look.text, if ui.is_hot(act) { 30 } else { 16 }), (0, 0), None);
    ui.sign(sign::PLUS, ((area.left + area.right) / 2, (area.top + area.bottom) / 2), 22, look.text);
    ui.hit(area, act);
    let mut row = y + 44 + 56 * lines;
    if state.care.allowing {
        programs(state, ui, (left, right), row + 4, &rules.allowed, Do::AllowProgram);
        row += more;
    }
    line(ui, left, right, row + 6);
    let focus = &state.clock.focus;
    let running = focus.is_running();
    let (title, below) = if running {
        (format!("Noch {}", uhrwerk::left_text(focus.left(state.now))), "Fokus läuft".to_string())
    } else {
        ("Jetzt gleich".into(), format!("{} Minuten Ruhe", focus.left(state.now) / 60_000))
    };
    ui.text(&BOLD, 16, left, row + 32, &title, look.text);
    ui.text(&NORMAL, 14, left, row + 53, &below, look.soft);
    button(ui, Rect::sized(right - 144, row + 20, 144, 44), if running { "Anhalten" } else { "Fokus starten" }, true, Do::Focus);
    y + high.max(tall)
}
/// Eine Fokuszeit bearbeiten, über allem anderen
pub(crate) fn popup(state: &State, ui: &mut Ui, whole: &Rect) {
    let (Some(edit), look) = (&state.care.edit, ui.look) else { return };
    veil(ui, whole, 4096, Act::Care(Do::Shut));
    let area = Rect::sized((whole.left + whole.right) / 2 - 240, (whole.top + whole.bottom) / 2 - 190, 480, 380);
    ui.plate(&area, 26, (look.panel, 255), (0, 0), Some(Shadow { color: 0, alpha: 120, blur: 60, down: 28 }));
    ui.hit(area, Act::Nothing);
    let (left, right, new) = (area.left + 26, area.right - 26, edit.at >= state.clock.care.spans.len());
    ui.text(&BOLD, 20, left, area.top + 40, if new { "Neue Fokuszeit" } else { "Fokuszeit" }, look.text);
    shut(ui, area.right - 42, area.top + 40, Act::Care(Do::Shut));
    let place = Rect::new(left, area.top + 72, right, area.top + 120);
    ui.plate(&place, 14, (look.card, 255), (look.text, 26), None);
    if state.typing == Some(Typing::Span) {
        ui.plate(&place.grown(1), 15, (0, 0), (look.accent, 255), None);
    }
    field(ui, state, &place, &state.care.name, Typing::Span, (17, look.text), "Wie heißt sie? Zum Beispiel Arbeit", false);
    ui.hit(place, Act::Care(Do::Name));
    let step = (right - left + 8) / 7;
    for day in 0..7u8 {
        let (cell, act, on) = (Rect::sized(left + step * i32::from(day), area.top + 136, step - 8, 44), Act::Care(Do::Day(day)), edit.days >> day & 1 != 0);
        ui.plate(&cell, 14, if on { (look.accent, 255) } else { (look.text, if ui.is_hot(act) { 30 } else { 15 }) }, (0, 0), None);
        ui.center(&BOLD, 15, ((cell.left + cell.right) / 2, cell.top + 22), &DAYS[usize::from(day)][..2], if on { look.on_accent } else { look.text });
        ui.hit(cell, act);
    }
    for (at, (word, minute)) in [("Von", edit.from), ("Bis", edit.to)].into_iter().enumerate() {
        let y = area.top + 218 + 50 * at as i32;
        let act = |on| if at == 0 { Do::From(on) } else { Do::To(on) };
        ui.text(&NORMAL, 16, left, y, word, look.text);
        small(ui, right - 142, y, signs::MINUS, act(false));
        ui.digits(&BOLD, 18, (right - 80, y), 1, &clock_text(minute), look.text);
        small(ui, right - 17, y, sign::PLUS, act(true));
    }
    let y = area.bottom - 68;
    if !new {
        button(ui, Rect::sized(left, y, 120, 44), "Löschen", false, Do::Drop);
    }
    button(ui, Rect::sized(right - 130, y, 130, 44), "Fertig", true, Do::Keep);
}
fn good(state: &State, ui: &mut Ui, top: i32) -> i32 {
    let (look, rules, care) = (ui.look, &state.clock.care, &state.care);
    heading(ui, top, "Gut zu dir", "Kleine Hinweise, jeder einzeln an und aus.");
    let y = top + 104;
    let split = LEFT + 506;
    card(ui, &Rect::new(LEFT, y, split, y + 256));
    let (left, right) = (LEFT + 22, split - 22);
    let hints: [(&[Stroke], &str, &str); 3] = [(sign::EYE, "Augen ausruhen", "Alle 20 Minuten kurz in die Ferne schauen"), (WALK, "Aufstehen", "Nach einer Stunde am Stück"), (DROP, "Trinken", "Alle 90 Minuten")];
    for (at, (strokes, word, below)) in hints.into_iter().enumerate() {
        let row = y + 4 + 62 * at as i32;
        let middle = entry(ui, (left, right), row, (strokes, look.accent), word, below, 72);
        toggle(ui, right, middle, rules.hints[at], Do::Hint(at as u8));
        line(ui, left + 54, right, row + 62);
    }
    let below = rules.evening.map_or("Abends Ruhe und wärmere Farben".to_string(), |at| format!("Ab {} Ruhe und wärmere Farben", clock_text(at)));
    let middle = entry(ui, (left, right), y + 190, (sign::MOON, look.accent), "Feierabend", &below, if rules.evening.is_some() { 148 } else { 72 });
    toggle(ui, right, middle, rules.evening.is_some(), Do::Evening);
    if rules.evening.is_some() {
        small(ui, right - 124, middle, signs::MINUS, Do::EveningAt(false));
        small(ui, right - 85, middle, sign::PLUS, Do::EveningAt(true));
    }
    let area = Rect::new(LEFT, y + 274, split, y + 606);
    card(ui, &area);
    ui.text(&BOLD, 16, left, area.top + 30, "Pausen", look.text);
    ui.right(&NORMAL, 14, (right, area.top + 30), "letzte 7 Tage", look.soft);
    let values: Vec<(String, u64)> = care.days.iter().skip(1).map(|(date, day)| (if *date == state.wall / 86_400 { "Heute".into() } else { DAYS[(date % 7) as usize][..2].into() }, u64::from(day.pauses))).collect();
    if !values.is_empty() {
        bars(ui, &Rect::new(left, area.top + 72, right, area.bottom - 10), &values);
        let (count, wide) = (values.len() as i32, right - left + 14);
        let (most, high) = (values.iter().map(|value| value.1).max().unwrap_or(0).max(1), area.bottom - 10 - (area.top + 72) - 28);
        for (at, value) in values.iter().enumerate().filter(|(_, value)| value.1 > 0) {
            let x = left + wide * at as i32 / count + (wide / count - 14) / 2;
            ui.center(&BOLD, 13, (x, area.bottom - 38 - (value.1 as i32 * high / most as i32).max(6) - 12), &value.1.to_string(), look.soft);
        }
    }

    let area = Rect::new(split + 18, y, RIGHT, y + 606);
    card(ui, &area);
    let x = (area.left + area.right) / 2;
    ui.center(&BOLD, 16, (x, y + 30), "Durchatmen", look.text);
    ui.center(&NORMAL, 14, (x, y + 58), "Eine Minute, vier Sekunden ein und vier aus", look.soft);
    let gone = care.breath.map(|since| state.tick.saturating_sub(since));
    // Weich hin und her, ohne Ruck beim Wechsel
    let part = gone.map_or(0, |gone| {
        let half = (gone % BREATH) as i64 * 4096 / BREATH as i64;
        let soft = half * half / 4096 * (3 * 4096 - 2 * half) / 4096;
        if gone / BREATH % 2 == 0 { soft } else { 4096 - soft }
    }) as i32;
    let radius = 82 + 34 * part / 4096;
    let middle = (x, y + 262);
    for (more, alpha) in [(44, 26), (24, 48)] {
        let size = radius + more * (2048 + part / 2) / 4096;
        ui.plate(&Rect::new(middle.0 - size, middle.1 - size, middle.0 + size, middle.1 + size), size, (look.accent, alpha), (0, 0), None);
    }
    ui.plate(&Rect::new(middle.0 - radius, middle.1 - radius, middle.0 + radius, middle.1 + radius), radius, (look.accent, 255), (0, 0), Some(Shadow { color: look.accent, alpha: 110, blur: 34, down: 16 }));
    if let Some(gone) = gone {
        // Außen herum läuft die Minute mit.
        ui.arc(middle, 140, &Arc { from: 0, length: TURN, half: 3 * 128, glow: None }, |_, _| look.track);
        let part = (gone * TURN as u64 / (BREATH * BREATHS)).min(TURN as u64) as i64;
        ui.arc(middle, 140, &Arc { from: 0, length: part.max(200), half: 3 * 128, glow: None }, |_, _| (look.accent, 255));
    }
    let word = gone.map_or("Bereit?", |gone| if gone / BREATH % 2 == 0 { "Einatmen" } else { "Ausatmen" });
    ui.center(&BOLD, 19, middle, word, look.on_accent);
    button(ui, Rect::sized(x - 70, y + 470, 140, 46), if gone.is_some() { "Beenden" } else { "Los geht’s" }, true, Do::Breathe);
    y + 606
}
