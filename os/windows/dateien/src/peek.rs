// SPDX-License-Identifier: GPL-2.0-or-later
//! Die große Vorschau nach der Leertaste: ein eigenes Fenster über „Dateien“, das zeigt, was dort gerade ausgewählt ist. Es ändert an der Datei
//! nie etwas, auch Drehen gilt nur für die Ansicht.
use crate::{act::reveal, app, art::Kind, folder::Entry, preview::{self, Finished, Shown}, repaint, update, view};
use alloc::{boxed::Box, format, rc::Rc, string::String, vec::Vec};
use blatt::{Acts, Base, ui::CROSS};
use core::{cell::RefCell, mem::take};
use grafik::{is_dark, mix, sign::Stroke, theme::*, tone, Rect, Surface, TextCache, BOLD, NORMAL};
use gui::*;
use leseblatt::view::{round_corners, Act as Inside, Shape};
use ordner::{names, Path};
use rahmen::{window::{self, Held, Look, Part, Program, Setup, Style}, Host};

/// Geht an „Dateien“: Einer der Knöpfe wurde gedrückt.
pub const PRESSED: u32 = 0x8020;
const BACK: u64 = 1;
const NEXT: u64 = 2;
const OPEN: u64 = 3;

const HEAD: i32 = 54;
const EDGE: i32 = 10;
/// So lange dauert der Wechsel in eine andere Form, in Millisekunden.
const GROWS: u64 = 260;
/// Erst danach steht da, dass noch gelesen wird. Sonst flackerte es bei jeder Datei.
const PATIENCE: u64 = 300;
const LEFT: &[Stroke] = &[Stroke::Line(&[(118, 48), (66, 100), (118, 152)])];
const RIGHT: &[Stroke] = &[Stroke::Line(&[(82, 48), (134, 100), (82, 152)])];
/// Ein Bogen mit Pfeil
const TURN: &[Stroke] = &[Stroke::Line(&[(158, 100), (152, 126), (135, 147), (111, 157), (85, 156), (62, 144), (47, 122), (43, 96), (51, 71), (69, 52), (94, 43), (120, 46), (142, 59)]), Stroke::Line(&[(146, 26), (146, 62), (110, 62)])];

#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn MonitorFromWindow(window: u64, otherwise: u32) -> u64;
    fn GetMonitorInfoW(monitor: u64, info: *mut u32) -> i32;
}
#[derive(Clone, Copy, PartialEq)]
enum Act {
    Minimize,
    Maximize,
    Close,
    Back,
    Next,
    Open,
    Turn,
    Inside(Inside),
}
impl Acts for Act {
    const MINIMIZE: Self = Act::Minimize;
    const MAXIMIZE: Self = Act::Maximize;
    const CLOSE: Self = Act::Close;
}
struct State {
    path: Path,
    time: u64,
    name: String,
    /// Art und Größe
    about: String,
    kind: Kind,
    /// Solange nichts Neues da ist, bleibt das Alte stehen.
    shown: Option<Shown>,
    /// Seit wann auf das Neue gewartet wird
    waits: Option<u64>,
    /// Das Fenster soll eine andere Form bekommen.
    fits: bool,
    gone: bool,
}
pub struct Peek {
    window: u64,
    host: Host,
    state: Rc<RefCell<State>>,
}
impl Peek {
    fn is_gone(&self) -> bool {
        self.state.borrow().gone
    }
}
unsafe fn work_area(window: u64) -> Rect {
    let mut info = [40u32, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    GetMonitorInfoW(MonitorFromWindow(window, 2), info.as_mut_ptr());
    Rect::new(info[5] as i32, info[6] as i32, info[7] as i32, info[8] as i32)
}
/// Wie groß das Fenster für diesen Inhalt wird: hoch für Seiten, breit für Tabellen, für Bilder genau passend
fn wanted(shape: Shape, area: &Rect) -> (i32, i32) {
    let (most, high) = (area.width() - 60, area.height() - 60);
    let (width, height) = match shape {
        Shape::Usual => (760, 700),
        Shape::Tall => ((high - HEAD) * 4 / 5, high),
        Shape::Wide => (980, 640),
        Shape::Exact(across, down) => {
            let (across, down) = (i64::from(across.max(1)), i64::from(down.max(1)));
            let (wide, tall) = (i64::from(most.min(1240) - 2 * EDGE), i64::from(high - HEAD - EDGE));
            let (wide, tall) = if across * tall > down * wide { (wide, wide * down / across) } else { (tall * across / down, tall) };
            // Kleine Bilder bleiben klein.
            let part = |now: i64, own: i64| now.min(own.max(now / 3)) as i32;
            (part(wide, across) + 2 * EDGE, part(tall, down) + HEAD + EDGE)
        }
    };
    (width.max(440).min(most), height.max(320).min(high))
}
fn placed(middle: (i32, i32), size: (i32, i32), area: &Rect) -> Rect {
    let at = |middle: i32, size: i32, from: i32, to: i32| (middle - size / 2).min(to - size - 10).max(from + 10);
    Rect::sized(at(middle.0, size.0, area.left, area.right), at(middle.1, size.1, area.top, area.bottom), size.0, size.1)
}
fn shape_of(state: &State) -> Shape {
    match &state.shown {
        Some(Ok(view)) => view.borrow().shape(),
        _ => Shape::Exact(420, 300),
    }
}
/// Schnell los und sanft ans Ziel, 0 bis 256
fn eased(passed: u64) -> i32 {
    let left = GROWS.saturating_sub(passed) as i64;
    256 - (left * left * left * 256 / (GROWS * GROWS * GROWS) as i64) as i32
}

struct Big {
    base: Base<Act>,
    state: Rc<RefCell<State>>,
    files: u64,
    /// Von wo, wohin und seit wann
    moves: Option<(Rect, Rect, u64)>,
    closes: bool,
    tick: u64,
}
impl Drop for Big {
    fn drop(&mut self) {
        self.state.borrow_mut().gone = true;
    }
}
impl Big {
    fn act(&mut self, act: Act) {
        let post = |what: u64| unsafe { _ = PostMessageW(self.files, PRESSED, what, 0) };
        match act {
            Act::Close => self.closes = true,
            Act::Back => post(BACK),
            Act::Next => post(NEXT),
            Act::Open => {
                post(OPEN);
                self.closes = true;
            }
            Act::Turn => {
                let mut state = self.state.borrow_mut();
                if let Some(Ok(view)) = &state.shown {
                    view.borrow_mut().turn_picture();
                }
                state.fits = true;
            }
            Act::Inside(act) => self.view(|view| {
                view.act(act);
                true
            }),
            Act::Minimize | Act::Maximize => {}
        }
    }
    fn view(&self, work: impl FnOnce(&mut leseblatt::view::View) -> bool) {
        if let Some(Ok(view)) = &self.state.borrow().shown {
            work(&mut view.borrow_mut());
        }
    }
}
impl Program for Big {
    fn draw(&mut self, look: &Look, image: &mut Surface, cache: &mut TextCache) {
        (self.base.scale, self.base.tint, self.base.front) = (look.scale, look.tint, look.front);
        let state = self.state.borrow();
        let tick = self.tick;
        // Während das Fenster wächst, ist sein Inhalt schon so groß wie am Ende. So muss er nicht bei jedem Schritt neu gerechnet werden.
        let end = self.moves.map(|one| (one.1.width(), one.1.height()));
        self.base.draw_bare(image, cache, 0x2f8fe0, |ui, size| {
            let (light, frame) = (mix(tone(FRAME), tone(SURFACE), if is_dark() { 0 } else { 170 }), tone(FRAME));
            let high = ui.canvas.scale().size(size.1).max(1);
            let back = |y: i32| mix(light, frame, (y * 255 / high).clamp(0, 255) as u32);
            ui.canvas.rows(&Rect::sized(0, 0, size.0 + 1, size.1 + 1), |y, _, row| row.fill(back(y)));
            ui.tool(LEFT, Rect::sized(12, 12, 32, 32), Act::Back, false);
            ui.tool(RIGHT, Rect::sized(48, 12, 32, 32), Act::Next, false);
            ui.tool(CROSS, Rect::sized(size.0 - 44, 12, 32, 32), Act::Close, false);
            let wide = NORMAL.width("Öffnen", 13) + 24;
            let open = Rect::sized(size.0 - 48 - wide, 12, wide, 32);
            ui.hover(&open, 9, Act::Open);
            ui.middle(&NORMAL, 13, &open, "Öffnen", tone(INK));
            ui.hit(open, Act::Open);
            let ready = state.shown.as_ref().filter(|_| state.waits.is_none_or(|since| tick < since + PATIENCE));
            let view = ready.and_then(|shown| shown.as_ref().ok());
            let mut right = open.left - 6;
            if view.is_some_and(|view| view.borrow().is_picture()) {
                right -= 36;
                ui.tool(TURN, Rect::sized(right, 12, 32, 32), Act::Turn, false);
            }
            let mut about = view.and_then(|view| view.borrow().count()).unwrap_or_else(|| state.about.clone());
            // Mit anderen Schriften läuft der Text anders um als in Word.
            if state.kind == Kind::Paper && view.is_some() {
                about += ", Umbrüche können abweichen";
            }
            let room = (right - 104).max(10);
            ui.within(&BOLD, 14, 94, &Rect::new(94, 10, right, 29), room, &state.name, tone(INK));
            ui.within(&NORMAL, 12, 94, &Rect::new(94, 29, right, 46), room, &about, tone(MUTED));
            let place = Rect::new(EDGE, HEAD, size.0 - EDGE, size.1 - EDGE);
            if place.is_empty() {
                return;
            }
            match view {
                Some(view) => {
                    let whole = end.map_or(place, |end| Rect::new(EDGE, HEAD, (end.0 - EDGE).max(place.left + 1), (end.1 - EDGE).max(place.top + 1)));
                    let mut canvas = ui.canvas.clipped(&place);
                    let hits = view.borrow_mut().draw(&mut canvas, ui.cache, &whole, true);
                    ui.hits.extend(hits.into_iter().map(|(area, act)| (area, Act::Inside(act))));
                    if !whole.is_empty() && (whole.right < place.right || whole.bottom < place.bottom) {
                        ui.canvas.fill(&Rect { left: whole.right.min(place.right), ..place }, tone(SURFACE));
                        ui.canvas.fill(&Rect { top: whole.bottom.min(place.bottom), ..place }, tone(SURFACE));
                    }
                }
                None => {
                    ui.canvas.fill(&place, tone(SURFACE));
                    let text = match ready { Some(Err(why)) => why, _ => "Wird gelesen …" };
                    let top = place.top + (place.height() - 140) / 2;
                    dateiart::draw(ui.canvas, state.kind, place.left + (place.width() - 88) / 2, top, 88, None);
                    ui.middle(&NORMAL, 14, &Rect::sized(place.left, top + 104, place.width(), 30), text, tone(MUTED));
                }
            }
            round_corners(ui.canvas, &place, 12, back);
        });
    }
    fn part(&self, x: i32, y: i32) -> Part {
        if self.base.at(x, y).is_none() && self.base.scale.from(y) < HEAD { Part::Title } else { Part::Inside }
    }
    fn point_at(&mut self, _part: Option<Part>) {}
    fn press(&mut self, x: i32, y: i32, _held: Held) {
        self.base.press(x, y);
    }
    fn release(&mut self, x: i32, y: i32) {
        if let Some(act) = self.base.release(x, y) {
            self.act(act);
        }
    }
    fn hover(&mut self, x: i32, y: i32) -> bool {
        self.base.hover(x, y)
    }
    fn leave(&mut self) {
        self.base.hot = None;
    }
    fn wheel(&mut self, delta: i32, _x: i32, _y: i32, held: Held) {
        self.view(|view| if held.shift { view.roll(-delta / 2, 0) } else { view.roll(0, -delta / 2) });
    }
    fn key(&mut self, code: u32, _held: Held) -> bool {
        match code {
            0x1b | 0x20 => self.act(Act::Close),
            0xd => self.act(Act::Open),
            0x25 => self.act(Act::Back),
            0x27 => self.act(Act::Next),
            0x26 => self.view(|view| view.roll(0, -60)),
            0x28 => self.view(|view| view.roll(0, 60)),
            0x21 | 0x22 => self.view(|view| view.turn(code == 0x22)),
            0x23 | 0x24 => self.view(|view| view.end(code == 0x23)),
            _ => return false,
        }
        true
    }
    fn letter(&mut self, _c: char) {}
    fn set_time(&mut self, now: u64) {
        (self.tick, self.base.tick) = (now, now);
    }
    fn next(&self) -> u32 {
        if self.moves.is_some() { 10 } else if self.state.borrow().waits.is_some() { 60 } else { self.base.next() }
    }
    fn work(&mut self, window: u64) {
        unsafe {
            if take(&mut self.closes) {
                // WM_CLOSE. Gleich hier verschwände das Fenster mitten in seiner Arbeit.
                PostMessageW(window, 0x10, 0, 0);
                return;
            }
            let mut now = Rect::default();
            GetWindowRect(window, &mut now);
            let mut state = self.state.borrow_mut();
            if take(&mut state.fits) {
                let area = work_area(window);
                let middle = ((now.left + now.right) / 2, (now.top + now.bottom) / 2);
                let to = placed(middle, wanted(shape_of(&state), &area), &area);
                self.moves = (to.width() != now.width() || to.height() != now.height()).then_some((now, to, self.tick));
            }
            if let Some((from, to, since)) = self.moves {
                let part = eased(self.tick - since);
                let at = |from: i32, to: i32| from + (to - from) * part / 256;
                let (left, top) = (at(from.left, to.left), at(from.top, to.top));
                // SWP_NOZORDER, SWP_NOACTIVATE
                SetWindowPos(window, 0, left, top, at(from.right, to.right) - left, at(from.bottom, to.bottom) - top, 0x14);
                if self.tick >= since + GROWS {
                    self.moves = None;
                }
            }
        }
    }
}

fn describe(entry: &Entry) -> String {
    let kind = entry.kind.text(&entry.name);
    if entry.folder { kind } else { format!("{kind}, {}, {}", names::size(entry.size), view::date(entry.time)) }
}
/// Die Leertaste: auf oder wieder zu
pub unsafe fn toggle(window: u64) {
    let Some(app) = app(window) else { return };
    if let Some(peek) = app.peek.take().filter(|peek| !peek.is_gone()) {
        if peek.window != 0 {
            PostMessageW(peek.window, 0x10, 0, 0);
        }
        return;
    }
    if app.pane().selected().next().is_none() {
        return;
    }
    let state = State { path: Path::new(), time: 0, name: String::new(), about: String::new(), kind: Kind::File, shown: None, waits: None, fits: false, gone: false };
    app.peek = Some(Peek { window: 0, host: Host::new(), state: Rc::new(RefCell::new(state)) });
    follow(window);
}
/// Zeigt, was jetzt ausgewählt ist. Gehört hinter jede Änderung.
pub unsafe fn follow(window: u64) {
    let Some(app) = app(window) else { return };
    if app.peek.as_ref().is_some_and(Peek::is_gone) {
        app.peek = None;
    }
    let (Some(peek), Some(entry)) = (&app.peek, app.pane().only().or_else(|| app.pane().selected().next())) else { return };
    let mut state = peek.state.borrow_mut();
    if state.path == entry.path && state.time == entry.time {
        return;
    }
    (state.path, state.time, state.kind) = (entry.path.clone(), entry.time, entry.kind);
    (state.name, state.about) = (names::text(&entry.name), describe(entry));
    if entry.folder || !preview::possible(entry.kind, &entry.path) {
        (state.shown, state.waits, state.fits) = (Some(Err(if entry.folder { "" } else { preview::NONE })), None, true);
        drop(state);
        return show(window);
    }
    state.waits = Some(client::kernel32::GetTickCount64() as u64);
    let area = work_area(window);
    let scale = crate::layer::scale();
    let room = (scale.to(area.width().min(1300) - 80), scale.to(area.height() - 60 - HEAD - EDGE));
    preview::ask(window, 1, entry.path.clone(), entry.time, room);
}
/// Die Antwort ist da.
pub unsafe fn ready(window: u64, found: Finished) {
    let Some(peek) = app(window).and_then(|app| app.peek.as_ref()) else { return };
    let mut state = peek.state.borrow_mut();
    if state.path == found.path && state.time == found.time && state.waits.is_some() {
        (state.shown, state.waits, state.fits) = (Some(found.shown), None, true);
        drop(state);
        show(window);
    }
}
/// Öffnet das Fenster, wenn es noch keines gibt, sonst zeichnet es sich neu.
unsafe fn show(window: u64) {
    let Some(peek) = app(window).and_then(|app| app.peek.as_mut()) else { return };
    if peek.window != 0 {
        SetTimer(peek.window, 1, 10, 0);
        return;
    }
    let mut place = Rect::default();
    GetWindowRect(window, &mut place);
    let area = work_area(window);
    let size = wanted(shape_of(&peek.state.borrow()), &area);
    peek.state.borrow_mut().fits = false;
    let place = placed(((place.left + place.right) / 2, (place.top + place.bottom) / 2), size, &area);
    let setup = Setup { class: "NyuDateienVorschau", name: "Vorschau", size, least: (300, 200), drops: false, prepare: |_| String::new() };
    let big = Big { base: Base::default(), state: peek.state.clone(), files: window, moves: None, closes: false, tick: 0 };
    let (host, state) = (peek.host, peek.state.clone());
    let new = window::open(&setup, host, Style::Over(window, place), Box::new(big), "");
    if let Some(peek) = app(window).and_then(|app| app.peek.as_mut()).filter(|peek| Rc::ptr_eq(&peek.state, &state)) {
        peek.window = new;
    }
}
/// Ein Knopf in der großen Vorschau
pub unsafe fn pressed(window: u64, what: u64) {
    let Some(app) = app(window) else { return };
    if what == OPEN {
        return crate::act(window, crate::Action::Open);
    }
    let pane = app.pane_mut();
    let last = pane.shown.len();
    // Ordner überspringt es, außer es gibt nichts anderes.
    let at = pane.cursor;
    let order: Vec<usize> = if what == NEXT { (at + 1..last).collect() } else { (0..at.min(last)).rev().collect() };
    let is_file = |&at: &usize| pane.at(at).is_some_and(|entry| !entry.folder);
    if let Some(next) = order.iter().copied().find(is_file) {
        pane.choose(next, false, false);
        reveal(window);
        update(window);
        repaint(window);
    }
}
