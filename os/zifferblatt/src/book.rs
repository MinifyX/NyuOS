// SPDX-License-Identifier: GPL-2.0-or-later
//! „Zeiten“: die Seite der Zeiterfassung. Kräftig ist, womit jemand gearbeitet hat, blass, was nur offen war. Gezählt wird im Kernel,
//! gerechnet in `uhrwerk::times`.
use crate::{paint::{Hit, Shadow, Ui}, state::{Act, Export, Field, Glide, Job, State, Typing, DAYS}, view::{choice, field, shut, veil, INK, MONTHS}, HEIGHT, WIDTH};
use alloc::{format, string::{String, ToString}, vec::Vec};
use grafik::{clocks as signs, mix, sign, sign::Stroke, Color, Rect, BOLD, NORMAL};
use uhrwerk::times::{self, hours, Day, Line, Program};

/// Kantenlänge der geholten Symbole
pub const PICTURE: i32 = 96;
/// So oft wird der heutige Tag neu gelesen, in Millisekunden.
const FRESH: u64 = 10_000;
const LEFT: i32 = 60;
const RIGHT: i32 = 1180;
/// Höhe einer Zeile und wo die Liste liegt
const ROW: i32 = 62;
const LIST: (i32, i32) = (352, 764);
/// Ein Programm ohne Farbe im Symbol
const PLAIN: Color = 0x8a90a6;
const RED: Color = 0xc8344a;

pub struct Picture {
    pub path: String,
    /// `PICTURE` im Quadrat mit Deckkraft, leer ohne Symbol
    pub pixels: Vec<u32>,
    color: Color,
}
impl Picture {
    pub fn new(path: String, pixels: Vec<u32>) -> Self {
        let pixels = if pixels.len() == (PICTURE * PICTURE) as usize { pixels } else { Vec::new() };
        Picture { path, color: main_color(&pixels), pixels }
    }
}
/// Der Farbton, von dem am meisten im Symbol steckt. So passt der Balken zum Programm.
fn main_color(pixels: &[u32]) -> Color {
    let mut tones = [[0u64; 4]; 12];
    for pixel in pixels.iter().filter(|pixel| *pixel >> 24 > 128) {
        let [red, green, blue] = [16, 8, 0].map(|shift| (pixel >> shift & 255) as i32);
        let (most, least) = (red.max(green).max(blue), red.min(green).min(blue));
        let range = most - least;
        if range < 48 {
            continue;
        }
        let tone = if most == red { (green - blue) * 60 / range + 360 } else if most == green { (blue - red) * 60 / range + 120 } else { (red - green) * 60 / range + 240 };
        let sum = &mut tones[(tone % 360 / 30) as usize];
        for (sum, part) in sum.iter_mut().zip([red, green, blue, 1]) {
            *sum += part as u64 * range as u64;
        }
    }
    let best = tones.iter().max_by_key(|sum| sum[3]).filter(|sum| sum[3] > 0);
    best.map_or(PLAIN, |sum| sum[..3].iter().fold(0, |color, part| color << 8 | (part / sum[3]) as u32))
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Range {
    Day,
    Week,
    Month,
}
/// Wofür das kleine Menü mit den Projekten gerade da ist
#[derive(Clone, PartialEq, Debug)]
pub enum Menu {
    /// Pfad eines Programms
    Tie(String),
    Run,
}
#[derive(Default)]
pub struct Book {
    pub days: Vec<(u64, Day)>,
    pub lines: Vec<Line>,
    pub pictures: Vec<Picture>,
    pub range: Range,
    /// Ein Tag aus dem gezeigten Zeitraum, seit 1601. 0: noch nichts geöffnet
    pub at: u64,
    pub what: Glide,
    pub give: Glide,
    pub menu: Option<Menu>,
    /// Darunter steht das Menü.
    anchor: Rect,
    pub adding: bool,
    pub sure: bool,
    pub project: Field,
    /// Nur dieses Projekt weitergeben
    pub only: Option<String>,
    looked: u64,
}
impl Default for Range {
    fn default() -> Self {
        Range::Day
    }
}
impl State {
    fn today(&self) -> u64 {
        self.wall / 86_400
    }
    /// Erster und letzter Tag des gezeigten Zeitraums
    pub fn period(&self) -> (u64, u64) {
        let at = self.book.at;
        match self.book.range {
            Range::Day => (at, at),
            // Der 1.1.1601 war ein Montag.
            Range::Week => (at - at % 7, at - at % 7 + 6),
            Range::Month => {
                let (_, month, day) = times::date(at);
                let first = at + 1 - day;
                (first, (first + 27..first + 31).take_while(|&day| times::date(day).1 == month).last().unwrap_or(at))
            }
        }
    }
    /// Holt den Zeitraum neu.
    pub(crate) fn fetch(&mut self) {
        let (first, last) = self.period();
        self.book.looked = self.tick;
        self.jobs.push(Job::Days(first, last.min(self.today())));
    }
    pub(crate) fn open_book(&mut self) {
        (self.book.at, self.book.menu, self.book.adding, self.book.sure) = (self.today(), None, false, false);
        // Gespeichert wird sonst nur jede Minute. Bis das erledigt ist, steht schon da, was es gibt.
        if self.clock.times.on {
            self.timed("jetzt");
        }
        self.fetch();
        self.book.looked = self.tick.saturating_sub(FRESH - 700);
    }
    /// Von selbst neu, solange heute zu sehen ist
    pub(crate) fn follow_book(&mut self) {
        if self.shows_today() && self.tick >= self.book.looked + FRESH {
            self.fetch();
        }
    }
    pub(crate) fn shows_today(&self) -> bool {
        let (first, last) = self.period();
        (first..=last).contains(&self.today())
    }
    /// Was in der Registry steht, älteste zuerst
    pub fn give_days(&mut self, days: Vec<(u64, Day)>) {
        self.book.days = days;
        self.sort_days();
    }
    fn sort_days(&mut self) {
        for (_, day) in &mut self.book.days {
            day.tie(&self.clock.times);
        }
        self.book.lines = times::lines(&self.book.days);
        let known = |path: &str| self.book.pictures.iter().any(|picture| picture.path == path);
        let listed = self.clock.times.lists.iter().flatten().map(|program| &program.path);
        let mut new: Vec<String> = Vec::new();
        for path in self.book.lines.iter().map(|line| &line.program.path).chain(listed) {
            if !known(path) && !new.contains(path) {
                new.push(path.clone());
            }
        }
        if !new.is_empty() {
            self.jobs.push(Job::Pictures(new));
        }
    }
    pub(crate) fn timed(&mut self, what: &str) {
        self.order(format!("zeiten\t{what}"));
    }
    /// Der Rest von `act`, der diese Seite angeht
    pub(crate) fn book_act(&mut self, act: Act) {
        let tick = self.tick;
        if !matches!(act, Act::NewProject) {
            self.typing = None;
        }
        self.book.sure &= act == Act::Forget;
        match act {
            Act::Counting(on) => {
                self.timed(if on { "an" } else { "aus" });
                self.book.looked = tick.saturating_sub(FRESH - 6000);
            }
            Act::Pauses => self.timed("pausen"),
            Act::Titles => self.timed("titel"),
            Act::Only(on) => self.timed(if on { "nur" } else { "alle" }),
            Act::Range(range) => {
                // Von heute aus bleibt es bei heute, sonst springt niemand aus dem Monat heraus.
                self.book.range = range;
                self.fetch();
                self.list = 0;
            }
            Act::Step(on) => {
                let (first, last) = self.period();
                self.book.at = if on { (last + 1).min(self.today()) } else { first.saturating_sub(1) };
                self.fetch();
                self.list = 0;
            }
            Act::What | Act::Give => {
                self.panel = Glide::at(0);
                (self.book.menu, self.book.adding) = (None, false);
                let one = if act == Act::What { &mut self.book.what } else { &mut self.book.give };
                Self::open(one, true, tick);
            }
            Act::Add => self.book.adding ^= true,
            Act::List(at) => if let Some(program) = self.clock.times.list().get(at).cloned() {
                self.timed(&format!("liste\t{}\t{}", program.path, program.name));
            },
            Act::Candidate(at) => if let Some(program) = self.candidates().into_iter().nth(at) {
                self.timed(&format!("liste\t{}\t{}", program.path, program.name));
                self.sort_days();
            },
            Act::OwnProgram => self.jobs.push(Job::OwnProgram),
            Act::Forget if !self.book.sure => self.book.sure = true,
            Act::Forget => {
                self.timed("leeren");
                self.jobs.push(Job::Forget);
                (self.book.days, self.book.lines, self.book.sure) = (Vec::new(), Vec::new(), false);
            }
            Act::Row(at) => if let Some(path) = self.book.lines.get(at).map(|line| line.program.path.clone()) {
                self.show_menu(Menu::Tie(path), act);
            },
            Act::Project => self.show_menu(Menu::Run, act),
            Act::Assign(at) => {
                let name = at.and_then(|at| self.clock.times.projects.get(usize::from(at)).cloned()).unwrap_or_default();
                self.assign(&name);
            }
            Act::DropProject(at) => if let Some(name) = self.clock.times.projects.get(usize::from(at)).cloned() {
                self.timed(&format!("projekt-weg\t{name}"));
            },
            Act::NewProject => (self.typing, self.typed) = (Some(Typing::Project), tick),
            Act::Filter(at) => self.book.only = at.and_then(|at| self.clock.times.projects.get(usize::from(at)).cloned()),
            Act::GiveAs(kind) => self.give(kind),
            _ => {}
        }
    }
    fn show_menu(&mut self, menu: Menu, act: Act) {
        let same = self.book.menu.as_ref() == Some(&menu);
        self.book.anchor = self.area_of(act).unwrap_or_default();
        (self.book.menu, self.book.project) = ((!same).then_some(menu), Field::default());
    }
    fn assign(&mut self, name: &str) {
        match self.book.menu.take() {
            Some(Menu::Tie(path)) => {
                self.timed(&format!("zuordnen\t{path}\t{name}"));
                self.fetch();
            }
            Some(Menu::Run) => self.timed(&format!("läuft\t{name}")),
            None => {}
        }
    }
    /// Eingabetaste im Feld für ein neues Projekt
    pub(crate) fn add_project(&mut self) {
        let name = self.book.project.text.trim().to_string();
        self.typing = None;
        if !name.is_empty() {
            self.timed(&format!("projekt\t{name}"));
            self.assign(&name);
        }
    }
    pub fn own_program(&mut self, path: &str) {
        let file = path.rsplit('\\').next().unwrap_or(path);
        let name = file.rsplit_once('.').map_or(file, |parts| parts.0);
        if self.care.on {
            return self.care_program(path, name);
        }
        self.timed(&format!("liste\t{path}\t{name}"));
        self.sort_days();
    }
    /// Programme, die schon einmal liefen und noch nicht in der Liste stehen
    fn candidates(&self) -> Vec<Program> {
        let listed = self.clock.times.list();
        self.book.lines.iter().map(|line| &line.program).filter(|program| !program.path.is_empty() && !listed.iter().any(|own| own.path.eq_ignore_ascii_case(&program.path))).take(8).cloned().collect()
    }
    /// Wie der gezeigte Zeitraum heißt
    fn period_name(&self) -> String {
        let (first, last) = self.period();
        let ((_, month, day), (year, end_month, end_day)) = (times::date(first), times::date(last));
        let (from, to) = (MONTHS[month as usize - 1], MONTHS[end_month as usize - 1]);
        match self.book.range {
            Range::Day => format!("{day}. {from} {year}"),
            Range::Week if month == end_month => format!("{day}. bis {end_day}. {to} {year}"),
            Range::Week => format!("{day}. {from} bis {end_day}. {to} {year}"),
            Range::Month => format!("{from} {year}"),
        }
    }
    /// Was weitergegeben wird
    fn given(&self) -> Vec<(u64, Day)> {
        let mut days = self.book.days.clone();
        if let Some(only) = &self.book.only {
            days.iter_mut().for_each(|day| day.1.keep(only));
        }
        days
    }
    fn give(&mut self, kind: Export) {
        let (days, period) = (self.given(), self.period_name());
        let title = self.book.only.as_ref().map_or_else(|| format!("Zeiten {period}"), |only| format!("{only} {period}"));
        let bytes = match kind {
            Export::Excel => times::table(&days).xlsx(),
            Export::Csv => times::table(&days).csv(),
            Export::Copy => times::table(&days).text('\t').into_bytes(),
            Export::Pdf => times::pdf(&title, &days),
            Export::Json => times::json(&days).into_bytes(),
        };
        // Diese Zeichen darf kein Dateiname enthalten.
        let name = title.chars().map(|c| if "\\/:*?\"<>|".contains(c) { '-' } else { c }).collect();
        self.jobs.push(Job::Export(kind, bytes, name));
    }
}

pub(crate) fn picture(state: &State, ui: &mut Ui, area: &Rect, path: &str) {
    let found = state.book.pictures.iter().find(|picture| picture.path == path);
    if let Some(picture) = found.filter(|picture| !picture.pixels.is_empty()) {
        let real = ui.canvas.scale().rect(area);
        let side = real.width().max(1);
        let small = grafik::icon::scaled(PICTURE, PICTURE, &picture.pixels, side);
        ui.canvas.real().rows(&real, |y, first, row| {
            let from = ((y - real.top) * side) as usize;
            for (x, pixel) in (first..).zip(row) {
                if let Some(&new) = small.get(from + (x - real.left) as usize) {
                    *pixel = mix(*pixel, new & 0xff_ffff, new >> 24);
                }
            }
        });
        return;
    }
    let look = ui.look;
    ui.plate(area, area.width() * 26 / 100, (PLAIN, 255), (0, 0), None);
    ui.sign(sign::CONSOLE, ((area.left + area.right) / 2, (area.top + area.bottom) / 2), area.width() * 6 / 10, if look.ink == INK { 0xffffff } else { look.ink });
}
fn color(state: &State, path: &str) -> Color {
    let own = state.book.pictures.iter().find(|picture| picture.path == path).map_or(PLAIN, |picture| picture.color);
    // Sehr dunkle Symbole verschwänden im Dunkeln.
    if state.dark { mix(own, 0xffffff, 40) } else { own }
}
/// Ein Tag als Band: jedes Stück dort, wo es war
fn band(state: &State, ui: &mut Ui, area: &Rect) {
    let look = ui.look;
    ui.plate(area, 16, look.track, (0, 0), None);
    let empty = Day::default();
    let day = state.book.days.first().map_or(&empty, |day| &day.1);
    let (first, last) = (day.blocks.first().map_or(32_400, |block| block.from), day.blocks.last().map_or(61_200, |block| block.to));
    // Volle Stunden, und immer wenigstens acht davon
    let start = (first / 3600).min(16);
    let end = last.div_ceil(3600).max(start + 8).min(24);
    let place = |at: u32| area.left + 14 + (i64::from(at.saturating_sub(start * 3600)) * i64::from(area.width() - 28) / i64::from((end - start) * 3600)) as i32;
    // Wer kurz woanders nachsieht, macht daraus keinen Lattenzaun.
    let mut merged: Vec<(usize, u32, u32)> = Vec::new();
    for block in &day.blocks {
        match merged.iter_mut().rev().take(2).find(|own| own.0 == block.program && block.from - own.2.min(block.from) < 90) {
            Some(own) => own.2 = block.to,
            None => merged.push((block.program, block.from, block.to)),
        }
    }
    let mut before = None;
    for &(program, from, to) in &merged {
        let (left, right) = (place(from), place(to));
        if let Some(gap) = before.map(|end| Rect::new(end, area.top, left, area.bottom)).filter(|gap: &Rect| gap.width() > 70) {
            let color = ui.faded(gap.left + 8, area.top + 20, look.ink, look.muted);
            ui.center(&NORMAL, 13, ((gap.left + gap.right) / 2, (area.top + area.bottom) / 2), "Pause", color);
        }
        before = Some(right.max(before.unwrap_or(0)));
        let bar = Rect::new(left + 1, area.top, (right - 1).max(left + 3), area.bottom);
        ui.plate(&bar, 6, (color(state, &day.programs[program].path), 255), (0, 0), None);
    }
    let step = if end - start > 12 { 3 } else { 2 };
    for hour in (start..=end).filter(|hour| (hour - start) % step == 0) {
        let at = place(hour * 3600);
        let color = ui.faded(at, area.bottom + 18, look.ink, look.muted);
        ui.center(&NORMAL, 13, (at, area.bottom + 18), &format!("{hour}:00"), color);
    }
}
/// Woche und Monat: ein Balken je Tag
fn bars(state: &State, ui: &mut Ui, area: &Rect) {
    let look = ui.look;
    let (first, last) = state.period();
    let count = (last - first + 1) as i32;
    let total = |day: u64| state.book.days.iter().find(|own| own.0 == day).map_or(0, |own| own.1.total());
    let most = (first..=last).map(total).max().unwrap_or(0).max(3600);
    let gap = if count > 7 { 6 } else { 16 };
    for at in 0..count {
        let (left, right) = (area.left + (area.width() + gap) * at / count, area.left + (area.width() + gap) * (at + 1) / count - gap);
        let (day, act) = (first + at as u64, Act::Nothing);
        let time = total(day);
        ui.plate(&Rect::new(left, area.top, right, area.bottom), 8, look.track, (0, 0), None);
        let tall = (time * area.height() as u64 / most) as i32;
        if time > 0 {
            ui.plate(&Rect::new(left, area.bottom - tall.max(6), right, area.bottom), 8, (look.accent, if day == state.today() { 255 } else { 190 }), (0, 0), None);
        }
        ui.hit(Rect::new(left, area.top, right, area.bottom), act);
        let word = if count > 7 { times::date(day).2.to_string() } else if time > 0 { format!("{} {}", &DAYS[at as usize][..2], hours(time)) } else { DAYS[at as usize][..2].to_string() };
        let color = if day == state.today() { look.ink } else { ui.faded(left, area.bottom + 18, look.ink, look.muted) };
        ui.center(if day == state.today() { &BOLD } else { &NORMAL }, 13, ((left + right) / 2, area.bottom + 18), &word, color);
    }
}
fn arrow(ui: &mut Ui, x: i32, y: i32, picture: &[Stroke], act: Act) {
    let area = Rect::sized(x - 17, y - 17, 34, 34);
    ui.glass(&area, 17, Some(act));
    let ink = ui.look.ink;
    ui.sign(picture, (x, y), 20, ink);
    ui.hit(area, act);
}
/// Noch nie benutzt: Was es ist und ein Knopf
fn welcome(ui: &mut Ui) {
    let (look, x) = (ui.look, WIDTH / 2);
    ui.sign(sign::PULSE, (x, 250), 96, look.accent);
    ui.center(&BOLD, 34, (x, 345), "Womit vergeht deine Zeit?", look.ink);
    let color = ui.faded(x, 395, look.ink, look.muted);
    ui.center(&NORMAL, 18, (x, 395), "NyuOS zählt von selbst mit, welches Programm vorn ist und welche nur offen sind.", color);
    ui.center(&NORMAL, 18, (x, 423), "Nichts davon verlässt diesen PC, und du kannst jederzeit alles löschen.", color);
    let (button, act) = (Rect::sized(x - 95, 465, 190, 56), Act::Counting(true));
    ui.plate(&button, 28, (look.accent, 255), (0, 0), Some(Shadow { color: look.accent, alpha: if ui.is_hot(act) { 170 } else { 110 }, blur: 22, down: 10 }));
    ui.center(&BOLD, 18, (x, 493), "Einschalten", look.on_accent);
    ui.hit(button, act);
}
pub(crate) fn draw(state: &State, ui: &mut Ui) {
    let (look, book, rules) = (ui.look, &state.book, &state.clock.times);
    if !rules.on && book.days.is_empty() && state.shows_today() {
        return welcome(ui);
    }
    let (first, _) = state.period();
    let title = match (book.range, state.today() - first) {
        (Range::Day, 0) => "Heute gearbeitet".into(),
        (Range::Day, 1) => "Gestern gearbeitet".into(),
        (Range::Day, _) => format!("{}, {}", DAYS[(first % 7) as usize], state.period_name()),
        _ => state.period_name(),
    };
    ui.soft(17, LEFT, 100, &title);
    let end = LEFT + NORMAL.width(&title, 17) + 32;
    arrow(ui, end, 100, sign::BACK, Act::Step(false));
    if !state.shows_today() {
        arrow(ui, end + 42, 100, sign::FORWARD, Act::Step(true));
    }
    let total = book.days.iter().map(|day| day.1.total()).sum();
    let text = hours(total);
    ui.digits(&NORMAL, 84, (LEFT - 3, 158), 0, &text, look.ink);
    ui.text(&NORMAL, 30, LEFT + Ui::digits_width(&NORMAL, 84, &text) + 18, 171, "Std.", look.ink);

    // Rechts, von rechts nach links
    let mut right = RIGHT;
    let running = rules.project.as_deref();
    let run = running.map_or("Projekt starten".to_string(), |name| format!("{name} läuft"));
    let count: (&[Stroke], &str, Act) = if rules.on { (if running.is_some() { signs::TIMER } else { sign::PLAY }, &run, Act::Project) } else { (sign::POWER, "Wieder einschalten", Act::Counting(true)) };
    for (picture, word, act) in [(signs::SHARE, "Weitergeben", Act::Give), (sign::SLIDERS, "Was zählt?", Act::What), count] {
        ui.chip(right - Ui::chip_width(word), 100, 40, picture, word, act);
        right -= Ui::chip_width(word) + 10;
    }
    choice(ui, Rect::sized(RIGHT - 300, 142, 300, 44), &[("Tag", book.range == Range::Day, Act::Range(Range::Day)), ("Woche", book.range == Range::Week, Act::Range(Range::Week)), ("Monat", book.range == Range::Month, Act::Range(Range::Month))]);

    let chart = Rect::new(LEFT, 210, RIGHT, 270);
    if book.range == Range::Day { band(state, ui, &chart) } else { bars(state, ui, &chart) }

    if book.lines.is_empty() {
        let color = ui.faded(WIDTH / 2, 470, look.ink, look.muted);
        ui.center(&NORMAL, 18, (WIDTH / 2, 470), if rules.on && state.shows_today() { "Noch nichts gezählt. Leg einfach los." } else { "An diesen Tagen wurde nichts gezählt." }, color);
    } else {
        ui.plate(&Rect::sized(LEFT, 327, 26, 10), 5, (look.accent, 255), (0, 0), None);
        ui.soft(14, LEFT + 34, 332, "Damit gearbeitet");
        let next = LEFT + 34 + NORMAL.width("Damit gearbeitet", 14) + 22;
        ui.plate(&Rect::sized(next, 327, 26, 10), 5, (look.accent, 90), (0, 0), None);
        ui.soft(14, next + 34, 332, "Nur offen");
        let color = ui.faded(RIGHT - 30, 332, look.ink, look.muted);
        ui.right(&NORMAL, 14, (RIGHT - 84, 332), "vorn", color);
        ui.right(&NORMAL, 14, (RIGHT, 332), "offen", color);
        rows(state, ui);
    }
    menu(state, ui);
}
fn rows(state: &State, ui: &mut Ui) {
    let (look, book) = (ui.look, &state.book);
    let shown = Rect::new(LEFT - 16, LIST.0, RIGHT + 16, LIST.1);
    let most = (book.lines.len() as i32 * ROW - shown.height()).max(0);
    let moved = state.list.min(most);
    let longest = book.lines.iter().map(|line| line.open).max().unwrap_or(1).max(1);
    let mut canvas = ui.canvas.clipped(&shown);
    let mut part = Ui { canvas: &mut canvas, cache: ui.cache, hits: Vec::new(), hot: ui.hot, down: ui.down, focus: ui.focus, look };
    let ui_part = &mut part;
    for (at, line) in book.lines.iter().enumerate() {
        let area = Rect::sized(LEFT - 12, LIST.0 + ROW * at as i32 - moved, RIGHT - LEFT + 24, ROW);
        if area.bottom <= shown.top || area.top >= shown.bottom {
            continue;
        }
        let (middle, act) = (area.top + ROW / 2, Act::Row(at));
        if ui_part.is_hot(act) || book.menu == Some(Menu::Tie(line.program.path.clone())) {
            ui_part.plate(&area, 16, look.glass, (0, 0), None);
        }
        picture(state, ui_part, &Rect::sized(LEFT, middle - 21, 42, 42), &line.program.path);
        ui_part.within(&BOLD, 17, (LEFT + 60, middle - 10), 250, &line.program.name, look.ink);
        let color_soft = ui_part.faded(LEFT + 62, middle + 12, look.ink, look.muted);
        ui_part.within(&NORMAL, 14, (LEFT + 60, middle + 12), 250, if line.project.is_empty() { "Kein Projekt" } else { &line.project }, color_soft);
        let bar = Rect::new(390, middle - 8, RIGHT - 165, middle + 8);
        let (own, wide) = (color(state, &line.program.path), |time: u64| (i64::from(bar.width()) * time as i64 / longest as i64) as i32);
        ui_part.plate(&bar, 8, look.track, (0, 0), None);
        for (time, alpha) in [(line.open, 90), (line.front, 255)] {
            if time > 0 {
                ui_part.plate(&Rect { right: bar.left + wide(time).max(16), ..bar }, 8, (own, alpha), (0, 0), None);
            }
        }
        ui_part.digits(&BOLD, 18, (RIGHT - 84, middle), 2, &hours(line.front), look.ink);
        ui_part.digits(&NORMAL, 16, (RIGHT, middle), 2, &hours(line.open), color_soft);
        ui_part.hit(area, act);
    }
    let hits = part.hits;
    ui.hits.extend(hits.into_iter().map(|hit| Hit { area: hit.area.meet(&shown), ..hit }).filter(|hit| !hit.area.is_empty()));
}
/// Projekte zum Aussuchen, für ein Programm oder zum Starten
fn menu(state: &State, ui: &mut Ui) {
    let (book, look, rules) = (&state.book, ui.look, &state.clock.times);
    let Some(menu) = &book.menu else { return };
    let current = match menu {
        Menu::Tie(path) => rules.tie(path),
        Menu::Run => rules.project.as_deref(),
    };
    // Die Titel seiner Fenster, wenn sie gemerkt werden: die mit der meisten Zeit
    let mut titles: Vec<(&str, u64)> = Vec::new();
    if let Menu::Tie(path) = menu {
        let all = book.days.iter().flat_map(|(_, day)| day.titles.iter().map(move |own| (&day.programs[own.0].path, &own.1, own.2)));
        for (_, title, long) in all.filter(|own| own.0 == path) {
            match titles.iter_mut().find(|own| own.0 == title) {
                Some(own) => own.1 += u64::from(long),
                None => titles.push((title, long.into())),
            }
        }
        titles.sort_by_key(|own| core::cmp::Reverse(own.1));
        titles.truncate(4);
    }
    let more = if titles.is_empty() { 0 } else { 44 + 30 * titles.len() as i32 };
    let room = rules.projects.len() < times::MOST_PROJECTS;
    // Mehr passt nicht darunter. Wer so viele hat, sieht die neuesten.
    let first = rules.projects.len().saturating_sub(8);
    let count = (rules.projects.len() - first) as i32 + 1 + i32::from(room);
    let (wide, high) = (if more > 0 { 380 } else { 290 }, 46 + 42 * count + more);
    let left = if *menu == Menu::Run { (book.anchor.right - wide).max(LEFT) } else { LEFT + 48 };
    let top = if book.anchor.bottom + 6 + high > HEIGHT - 20 { (book.anchor.top - 6 - high).max(70) } else { book.anchor.bottom + 6 };
    let area = Rect::sized(left, top, wide, high);
    ui.plate(&area, 20, (look.card, 255), (0, 0), Some(Shadow { color: INK, alpha: 90, blur: 32, down: 14 }));
    ui.hit(area, Act::Nothing);
    ui.text(&BOLD, 13, left + 20, top + 24, if *menu == Menu::Run { "Woran arbeitest du?" } else { "Gehört zum Projekt" }, look.soft);
    let row = |at: i32| Rect::sized(left + 8, top + 40 + 42 * at, wide - 16, 42);
    let names = rules.projects.iter().enumerate().skip(first).map(|(at, name)| (Some(at as u8), name.as_str()));
    let mut at = 0;
    for (project, name) in names.chain([(None, "Kein Projekt")]) {
        let (cell, act) = (row(at), Act::Assign(project));
        let drop = project.map(Act::DropProject);
        let hot = ui.is_hot(act) || drop.is_some_and(|drop| ui.is_hot(drop));
        if hot {
            ui.plate(&cell, 13, (look.accent, 28), (0, 0), None);
        }
        ui.hit(cell, act);
        let on = current == project.map(|_| name);
        ui.within(if on { &BOLD } else { &NORMAL }, 16, (cell.left + 14, (cell.top + cell.bottom) / 2), wide - 90, name, look.text);
        let end = (cell.right - 22, (cell.top + cell.bottom) / 2);
        match drop.filter(|_| hot) {
            Some(drop) => {
                ui.sign(sign::BIN, end, 20, if ui.is_hot(drop) { RED } else { look.soft });
                ui.hit(Rect::sized(end.0 - 18, end.1 - 18, 36, 36), drop);
            }
            None if on => ui.sign(sign::CHECK, end, 21, look.accent),
            None => {}
        }
        at += 1;
    }
    if room {
        let cell = row(at);
        let typing = state.typing == Some(Typing::Project);
        if typing || ui.is_hot(Act::NewProject) {
            ui.plate(&cell, 13, (look.text, 14), (0, 0), None);
        }
        ui.sign(sign::PLUS, (cell.left + 22, (cell.top + cell.bottom) / 2), 20, look.accent);
        field(ui, state, &Rect { left: cell.left + 24, ..cell }, &book.project, Typing::Project, (16, look.text), "Neues Projekt", false);
        ui.hit(cell, Act::NewProject);
    }
    if more > 0 {
        let start = top + high - more;
        line(ui, left + 20, area.right - 20, start + 2);
        ui.text(&BOLD, 13, left + 20, start + 21, "Daran hast du gearbeitet", look.soft);
        for (at, (title, long)) in titles.into_iter().enumerate() {
            let y = start + 48 + 30 * at as i32;
            ui.within(&NORMAL, 14, (left + 20, y), wide - 100, title, look.text);
            ui.digits(&BOLD, 14, (area.right - 20, y), 2, &hours(long), look.text);
        }
    }
}

/// Fläche von rechts wie die Einstellungen. Liefert, wie hoch ihr Inhalt ist.
fn panel(state: &mut State, ui: &mut Ui, whole: &Rect, open: i32, title: &str, inside: impl FnOnce(&State, &mut Ui, (i32, i32), i32) -> i32) {
    if open == 0 {
        return;
    }
    veil(ui, whole, open, Act::Shut);
    let look = ui.look;
    let left = whole.right - 480 + 510 * (4096 - open) / 4096;
    let area = Rect::new(left, whole.top + 12, left + 468, whole.bottom - 12);
    ui.plate(&area, 24, (look.panel, 255), (0, 0), Some(Shadow { color: 0, alpha: 110, blur: 50, down: 24 }));
    ui.hit(area, Act::Nothing);
    ui.text(&BOLD, 24, left + 28, area.top + 46, title, look.text);
    shut(ui, area.right - 46, area.top + 46, Act::Shut);
    let shown = Rect { top: area.top + 78, bottom: area.bottom - 1, ..area };
    let first = shown.top - state.panel.now(state.tick).min(state.panel_most);
    let mut canvas = ui.canvas.clipped(&shown);
    let mut part = Ui { canvas: &mut canvas, cache: ui.cache, hits: Vec::new(), hot: ui.hot, down: ui.down, focus: ui.focus, look };
    let end = inside(state, &mut part, (left + 22, area.right - 22), first);
    let hits = part.hits;
    state.panel_most = (end - first + 20 - shown.height()).max(0);
    ui.hits.extend(hits.into_iter().map(|hit| Hit { area: hit.area.meet(&shown), ..hit }).filter(|hit| !hit.area.is_empty()));
}
fn card(ui: &mut Ui, area: &Rect) {
    let look = ui.look;
    ui.plate(area, 22, (look.card, 255), (0, 0), Some(Shadow { color: INK, alpha: 18, blur: 14, down: 5 }));
}
fn line(ui: &mut Ui, left: i32, right: i32, y: i32) {
    let look = ui.look;
    ui.plate(&Rect::new(left, y, right, y + 1), 0, (look.text, 18), (0, 0), None);
}
pub(crate) fn panels(state: &mut State, ui: &mut Ui, whole: &Rect) {
    let (what, give) = (state.book.what.now(state.tick), state.book.give.now(state.tick));
    panel(state, ui, whole, what, "Was wird gezählt?", counted);
    panel(state, ui, whole, give, "Weitergeben", given);
}
/// Bunte Kachel mit Zeichen
fn tile(ui: &mut Ui, x: i32, middle: i32, strokes: &[Stroke], color: Color) {
    ui.plate(&Rect::sized(x, middle - 20, 40, 40), 11, (color, 255), (0, 0), None);
    ui.sign(strokes, (x + 20, middle), 24, 0xffffff);
}
fn counted(state: &State, ui: &mut Ui, (left, right): (i32, i32), first: i32) -> i32 {
    let (look, rules, book) = (ui.look, &state.clock.times, &state.book);
    ui.text(&NORMAL, 15, left + 6, first + 8, "Nichts davon verlässt diesen PC.", look.soft);
    let mut top = first + 34;
    let toggles: [(&[Stroke], Color, &str, &str, bool, Act); 3] = [
        (sign::LIST, 0x2f8fd6, "Programme mitzählen", "Welches vorn ist, welches nur offen", rules.on, Act::Counting(!rules.on)),
        (signs::TIMER, 0xe08a2e, "Pausen erkennen", "Nach 5 Minuten Ruhe, außer bei Filmen", rules.pauses, Act::Pauses),
        (sign::PEN, 0x8b62e0, "Titel der Fenster merken", "Zeigt später, an welcher Datei", rules.titles, Act::Titles)];
    card(ui, &Rect::sized(left, top, right - left, 204));
    for (at, (picture, color, word, below, on, act)) in toggles.into_iter().enumerate() {
        let middle = top + 34 + 68 * at as i32;
        tile(ui, left + 16, middle, picture, color);
        ui.text(&BOLD, 16, left + 70, middle - 10, word, look.text);
        ui.within(&NORMAL, 13, (left + 70, middle + 12), right - left - 155, below, look.soft);
        ui.switch(right - 16, middle, on, act, (look.text, 38));
        if at < 2 {
            line(ui, left + 70, right - 16, middle + 34);
        }
    }
    top += 224;
    choice(ui, Rect::sized(left, top, right - left, 44), &[("Alle außer …", !rules.only, Act::Only(false)), ("Nur diese …", rules.only, Act::Only(true))]);
    top += 60;
    let list = rules.list();
    let rows = list.len() as i32 + 1;
    card(ui, &Rect::sized(left, top, right - left, 60 * rows));
    for (at, program) in list.iter().enumerate() {
        let (middle, act) = (top + 30 + 60 * at as i32, Act::List(at));
        picture(state, ui, &Rect::sized(left + 18, middle - 18, 36, 36), &program.path);
        ui.within(&BOLD, 16, (left + 70, middle - 9), right - left - 130, &program.name, look.text);
        ui.text(&NORMAL, 13, left + 70, middle + 12, if rules.only { "Zählt mit" } else { "Zählt nicht mit" }, look.soft);
        shut(ui, right - 34, middle, act);
        line(ui, left + 70, right - 16, middle + 30);
    }
    let middle = top + 60 * rows - 30;
    tile(ui, left + 16, middle, sign::SHIELD, 0x5d6070);
    ui.text(&BOLD, 16, left + 70, middle - 9, "Private Browserfenster", look.text);
    ui.text(&NORMAL, 13, left + 70, middle + 12, "Immer ausgenommen", look.soft);
    ui.sign(sign::LOCK, (right - 34, middle), 22, look.soft);
    top += 60 * rows + 16;
    let button = |ui: &mut Ui, x: i32, top: i32, word: &str, color: Color, act: Act| {
        let area = Rect::sized(x, top, BOLD.width(word, 15) + 36, 40);
        ui.plate(&area, 20, (look.card, 255), (0, 0), Some(Shadow { color: INK, alpha: if ui.is_hot(act) { 60 } else { 30 }, blur: 10, down: 3 }));
        ui.text(&BOLD, 15, x + 18, top + 20, word, color);
        ui.hit(area, act);
        area.right
    };
    let end = button(ui, left, top, "Programm hinzufügen …", look.text, Act::Add);
    button(ui, end + 10, top, if book.sure { "Wirklich alles?" } else { "Alles löschen …" }, if look.text == INK { RED } else { 0xff8a96 }, Act::Forget);
    top += 56;
    if book.adding {
        let found = state.candidates();
        card(ui, &Rect::sized(left, top, right - left, 52 * (found.len() as i32 + 1)));
        for at in 0..=found.len() {
            let (row, act) = (Rect::sized(left, top + 52 * at as i32, right - left, 52), if at < found.len() { Act::Candidate(at) } else { Act::OwnProgram });
            let middle = row.top + 26;
            if ui.is_hot(act) {
                ui.plate(&row.grown(-4), 16, (look.accent, 26), (0, 0), None);
            }
            match found.get(at) {
                Some(program) => {
                    picture(state, ui, &Rect::sized(left + 20, middle - 16, 32, 32), &program.path);
                    ui.within(&BOLD, 16, (left + 70, middle), right - left - 130, &program.name, look.text);
                }
                None => {
                    ui.sign(sign::DIRECTORY, (left + 36, middle), 26, look.accent);
                    ui.text(&BOLD, 16, left + 70, middle, "Datei auswählen …", look.text);
                }
            }
            ui.sign(sign::PLUS, (right - 34, middle), 20, look.soft);
            ui.hit(row, act);
        }
        top += 52 * (found.len() as i32 + 1) + 12;
    }
    top
}
/// Ein Blatt mit umgeknickter Ecke
fn sheet(ui: &mut Ui, x: i32, top: i32, color: Color, lines: bool) {
    ui.plate(&Rect::sized(x - 20, top, 40, 50), 7, (color, 40), (color, 200), None);
    ui.plate(&Rect::sized(x + 8, top, 12, 12), 3, (color, 200), (0, 0), None);
    if lines {
        for (at, wide) in [22, 22, 14].into_iter().enumerate() {
            ui.plate(&Rect::sized(x - 11, top + 20 + 8 * at as i32, wide, 3), 1, (color, 255), (0, 0), None);
        }
    } else {
        ui.sign(sign::BACK, (x - 7, top + 28), 19, color);
        ui.sign(sign::FORWARD, (x + 7, top + 28), 19, color);
    }
}
fn given(state: &State, ui: &mut Ui, (left, right): (i32, i32), first: i32) -> i32 {
    let (look, book, rules) = (ui.look, &state.book, &state.clock.times);
    let total: u64 = state.given().iter().map(|day| day.1.total()).sum();
    let project = book.only.as_ref().map_or(String::new(), |only| format!("Projekt {only}, "));
    ui.within(&NORMAL, 15, (left + 6, first + 8), right - left - 12, &format!("{}, {project}{} Std.", state.period_name(), hours(total)), look.soft);
    let mut top = first + 34;
    let (wide, gap) = ((right - left - 24) / 3, 12);
    let cards: [(&str, Color, &[(&str, Export)]); 3] = [("Tabelle", 0x1f9d76, &[("Excel", Export::Excel), ("CSV", Export::Csv)]), ("Bericht", 0xd9534f, &[("PDF", Export::Pdf)]), ("Daten", 0x2a9d9d, &[("JSON", Export::Json)])];
    for (at, (word, color, kinds)) in cards.into_iter().enumerate() {
        let area = Rect::sized(left + (wide + gap) * at as i32, top, wide, 156);
        card(ui, &area);
        let middle = (area.left + area.right) / 2;
        sheet(ui, middle, top + 18, color, at < 2);
        ui.center(&BOLD, 16, (middle, top + 90), word, look.text);
        let each = (wide - 16) / kinds.len() as i32;
        for (place, &(name, kind)) in kinds.iter().enumerate() {
            let (button, act) = (Rect::sized(area.left + 8 + each * place as i32, top + 110, each, 36).grown(-2), Act::GiveAs(kind));
            ui.plate(&button, 16, (look.accent, if ui.is_hot(act) { 60 } else { 26 }), (0, 0), None);
            ui.center(&BOLD, 14, ((button.left + button.right) / 2, (button.top + button.bottom) / 2), name, look.text);
            ui.hit(button, act);
        }
    }
    top += 176;
    let word = state.notice.as_ref().map_or("Kopieren zum Einfügen", |notice| &notice.0);
    let (row, act) = (Rect::sized(left, top, right - left, 52), Act::GiveAs(Export::Copy));
    card(ui, &row);
    if ui.is_hot(act) {
        ui.plate(&row.grown(-4), 18, (look.accent, 26), (0, 0), None);
    }
    ui.sign(sign::LIST, (left + 32, top + 26), 24, look.accent);
    ui.text(&BOLD, 16, left + 60, top + 26, word, look.text);
    ui.hit(row, act);
    top += 84;
    if !rules.projects.is_empty() {
        ui.text(&BOLD, 15, left + 8, top, "Nur ein Projekt", look.soft);
        top += 20;
        let names = [(None, "Alles")].into_iter().chain(rules.projects.iter().enumerate().map(|(at, name)| (Some(at as u8), name.as_str())));
        let rows = rules.projects.len() as i32 + 1;
        card(ui, &Rect::sized(left, top, right - left, 48 * rows));
        for (at, (project, name)) in names.enumerate() {
            let (row, act) = (Rect::sized(left, top + 48 * at as i32, right - left, 48), Act::Filter(project));
            if ui.is_hot(act) {
                ui.plate(&row.grown(-4), 15, (look.accent, 26), (0, 0), None);
            }
            let on = book.only.as_deref() == project.map(|_| name);
            ui.within(if on { &BOLD } else { &NORMAL }, 16, (left + 20, row.top + 24), right - left - 80, name, look.text);
            if on {
                ui.sign(sign::CHECK, (right - 34, row.top + 24), 22, look.accent);
            }
            ui.hit(row, act);
        }
        top += 48 * rows + 16;
    }
    ui.text(&NORMAL, 13, left + 8, top + 10, "In „Daten“ steht jedes Stück für sich, für andere Programme.", look.soft);
    top + 24
}
