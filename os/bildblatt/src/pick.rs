// SPDX-License-Identifier: GPL-2.0-or-later
//! Das eingefrorene Bild, auf dem man auswählt, was aufgenommen wird: ein Bereich, ein Fenster, ein Bildschirm oder alles
use crate::{color::{self, Format, FORMATS}, ease, signs, COLOR, ICON};
use alloc::{format, rc::Rc, string::String, vec::Vec};
use blatt::{base::Acts, menu::Pressed, ui::CROSS, Base, Item, Menu, Ui};
use core::cell::RefCell;
use grafik::{mix, plate::{cover, root, Shadow}, sign, theme::*, tone, Canvas, Pixels, Rect, Surface, TextCache, BOLD, NORMAL};

/// So lange dauert das Abdunkeln und so lange gleitet der Rahmen zum nächsten Fenster, in Millisekunden.
const FADE: u64 = 300;
const GLIDE: u64 = 350;
/// Kleinere Bereiche waren ein Klick aus Versehen.
const LEAST: i32 = 12;
pub const WAITS: [(u32, &str); 4] = [(0, "Sofort"), (3, "3 s"), (5, "5 s"), (10, "10 s")];
const KINDS: [(Kind, &str); 4] = [(Kind::Area, "Bereich"), (Kind::Window, "Fenster"), (Kind::Screen, "Bildschirm"), (Kind::All, "Alles")];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Area,
    Window,
    Screen,
    All,
    /// Kein Bild, sondern eine Farbe
    Color,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act {
    Kind(Kind),
    Waits,
    Wait(u32),
    Pointer,
    /// Bei der Farbpipette: die Schreibweise und eine der letzten Farben
    Formats,
    Format(Format),
    Recent(usize),
    Cancel,
    /// Die Leiste selbst
    Bar,
}
/// Hier gibt es keine Knöpfe am Fenster. Schließen heißt abbrechen, und die anderen beiden zeichnet niemand.
impl Acts for Act {
    const MINIMIZE: Self = Act::Bar;
    const MAXIMIZE: Self = Act::Bar;
    const CLOSE: Self = Act::Cancel;
}
/// Wofür sich jemand entschieden hat
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Taken {
    Cancel,
    /// Ein Stück des Bildschirms `screen` in dessen echten Punkten
    Part(usize, Rect),
    All,
    Color(u32),
}
/// Gilt für alle Bildschirme zusammen.
pub struct Choice {
    pub kind: Kind,
    /// So viele Sekunden später wird aufgenommen.
    pub wait: u32,
    pub pointer: bool,
    pub screens: usize,
    pub format: Format,
    pub recent: Vec<u32>,
    pub taken: Option<Taken>,
}
impl Choice {
    pub fn new(screens: usize) -> Rc<RefCell<Self>> {
        Rc::new(RefCell::new(Choice { kind: Kind::Area, wait: 0, pointer: false, screens, format: Format::Hex, recent: Vec::new(), taken: None }))
    }
}
/// Ein Bildschirm davon
pub struct Pick {
    pub base: Base<Act>,
    pub choice: Rc<RefCell<Choice>>,
    pub screen: usize,
    pub image: Surface,
    /// Der Mauszeiger mit dem, was um ihn herum war, und seine Ecke
    pub pointer: Option<((i32, i32), Surface)>,
    /// Fenster auf diesem Bildschirm in echten Punkten, das vorderste zuerst
    pub windows: Vec<Rect>,
    /// Zeigt die Leiste.
    pub main: bool,
    since: Option<u64>,
    from: Option<(i32, i32)>,
    chosen: Option<Rect>,
    /// Von hier gleitet der Rahmen seit diesem Moment.
    glide: Option<(Rect, u64)>,
    mouse: Option<(i32, i32)>,
}
impl Pick {
    pub fn new(choice: &Rc<RefCell<Choice>>, screen: usize, image: Surface) -> Self {
        Pick { base: Base::default(), choice: choice.clone(), screen, image, pointer: None, windows: Vec::new(), main: screen == 0, since: None, from: None, chosen: None, glide: None, mouse: None }
    }
    /// Das fertige Bild. `None` nimmt alles.
    pub fn cut(&self, area: Option<&Rect>) -> Option<Surface> {
        cut(&self.image, self.pointer.as_ref().filter(|_| self.choice.borrow().pointer), area.unwrap_or(&self.image.bounds()))
    }
    fn frame(&self) -> Option<Rect> {
        let chosen = self.chosen?;
        let Some((from, since)) = self.glide else { return Some(chosen) };
        let at = ease(self.base.tick.saturating_sub(since), GLIDE) as i32;
        let side = |from: i32, to: i32| from + ((to - from) * at >> 10);
        Some(Rect::new(side(from.left, chosen.left), side(from.top, chosen.top), side(from.right, chosen.right), side(from.bottom, chosen.bottom)))
    }
    fn point(&mut self) {
        let kind = self.choice.borrow().kind;
        let new = match (kind, self.mouse) {
            (Kind::Area, _) if self.from.is_some() => return,
            (Kind::Window, Some((x, y))) => self.windows.iter().find(|area| area.contains(x, y)).copied(),
            (Kind::Screen, Some(_)) | (Kind::All, _) => Some(self.image.bounds()),
            _ => None,
        };
        if new != self.chosen {
            self.glide = self.frame().filter(|_| kind == Kind::Window && new.is_some()).map(|from| (from, self.base.tick));
            self.chosen = new;
        }
    }
    fn take(&self, taken: Taken) {
        self.choice.borrow_mut().taken = Some(taken);
    }
    fn act(&mut self, act: Act) {
        match act {
            Act::Kind(kind) => {
                self.choice.borrow_mut().kind = kind;
                match kind {
                    // Gibt es nur einen, ist mit dem Knopf schon alles gesagt.
                    Kind::Screen if self.choice.borrow().screens == 1 => self.take(Taken::Part(self.screen, self.image.bounds())),
                    Kind::All => self.take(Taken::All),
                    _ => {}
                }
            }
            Act::Waits => if let Some(area) = self.base.area_of(act) {
                let wait = self.choice.borrow().wait;
                self.base.menu = Some(Menu::new(area, WAITS.iter().map(|&(time, name)| Item::new(name, "", Act::Wait(time)).checked(time == wait)).collect()));
            },
            Act::Wait(time) => self.choice.borrow_mut().wait = time,
            Act::Pointer => {
                let mut choice = self.choice.borrow_mut();
                choice.pointer = !choice.pointer;
            }
            Act::Formats => if let Some(area) = self.base.area_of(act) {
                let format = self.choice.borrow().format;
                self.base.menu = Some(Menu::new(area, FORMATS.iter().map(|&(one, name)| Item::new(name, "", Act::Format(one)).checked(one == format)).collect()));
            },
            Act::Format(format) => self.choice.borrow_mut().format = format,
            Act::Recent(at) => {
                let color = self.choice.borrow().recent.get(at).copied();
                color.into_iter().for_each(|color| self.take(Taken::Color(color)));
            }
            Act::Cancel => self.take(Taken::Cancel),
            Act::Bar => {}
        }
    }
    pub fn press(&mut self, x: i32, y: i32) {
        let menu = self.base.menu.is_some();
        if self.base.press(x, y).is_some() || menu {
            return;
        }
        self.mouse = Some((x, y));
        if self.choice.borrow().kind == Kind::Area {
            (self.from, self.chosen, self.glide) = (Some((x, y)), None, None);
        }
    }
    pub fn release(&mut self, x: i32, y: i32) {
        if self.base.down.is_some() {
            if let Some(act) = self.base.release(x, y) {
                self.act(act);
            }
            return;
        }
        if self.choice.borrow().kind == Kind::Color {
            if self.mouse.is_some() {
                self.take(Taken::Color(color::line_color(&self.image, (x, y))));
            }
            return;
        }
        let area = self.chosen;
        let clicks = matches!(self.choice.borrow().kind, Kind::Window | Kind::Screen);
        if self.from.take().is_some() {
            match area.filter(|area| area.width() >= LEAST && area.height() >= LEAST) {
                Some(area) => self.take(Taken::Part(self.screen, area)),
                None => self.chosen = None,
            }
        } else if let (true, Some(area), Some(_)) = (clicks, area, self.mouse) {
            self.take(Taken::Part(self.screen, area));
        }
    }
    pub fn hover(&mut self, x: i32, y: i32) -> bool {
        if let Some(from) = self.from {
            let bounds = self.image.bounds();
            self.chosen = Some(Rect::new(from.0.min(x), from.1.min(y), from.0.max(x), from.1.max(y)).meet(&bounds));
            self.mouse = Some((x, y));
            return true;
        }
        self.base.hover(x, y);
        // Über der Leiste ist kein Fenster gemeint.
        self.mouse = Some((x, y)).filter(|_| self.base.hot.is_none() && self.base.menu.is_none());
        true
    }
    pub fn leave(&mut self) {
        self.base.hot = None;
        if self.from.is_none() {
            self.mouse = None;
        }
    }
    pub fn context(&mut self) {
        if self.base.menu.take().is_none() && self.from.take().is_none() {
            self.take(Taken::Cancel);
        }
        self.chosen = None;
    }
    pub fn pressed(&mut self, code: u32) -> bool {
        if let Some(menu) = &mut self.base.menu {
            match menu.key(code) {
                Pressed::Nothing => {}
                Pressed::Closed => self.base.menu = None,
                Pressed::Chosen(act) => {
                    self.base.menu = None;
                    self.act(act);
                }
            }
            return true;
        }
        match code {
            0x1b => self.context(),
            0xd | 0x20 if self.choice.borrow().kind == Kind::Color => {
                if let Some(at) = self.mouse {
                    self.take(Taken::Color(color::line_color(&self.image, at)));
                }
            }
            0xd | 0x20 => self.take(Taken::Part(self.screen, self.chosen.unwrap_or(self.image.bounds()))),
            _ => return false,
        }
        true
    }
    pub fn next_tick(&self) -> u32 {
        let now = self.base.tick;
        let moving = self.since.is_none_or(|since| now < since + FADE) || self.glide.is_some_and(|glide| now < glide.1 + GLIDE);
        if moving { 10 } else { self.base.next().min(100) }
    }
    pub fn draw(&mut self, image: &mut Surface, cache: &mut TextCache) {
        self.point();
        let since = *self.since.get_or_insert(self.base.tick);
        let (kind, wait, pointer) = { let choice = self.choice.borrow(); (choice.kind, choice.wait, choice.pointer) };
        let dim = if kind == Kind::Color { 0 } else { (107 * ease(self.base.tick - since, FADE) >> 10) as u32 };
        let (frame, size, main) = (self.frame(), self.chosen, self.main);
        let (format, recent) = { let choice = self.choice.borrow(); (choice.format, choice.recent.clone()) };
        let mut base = core::mem::take(&mut self.base);
        base.draw_bare(image, cache, COLOR, |ui, (width, height)| {
            let bounds = self.image.bounds();
            let scale = ui.canvas.scale();
            let mut canvas = ui.canvas.real();
            canvas.rows(&bounds, |y, first, row| row.copy_from_slice(&self.image.read(y)[first as usize..first as usize + row.len()]));
            if let Some((corner, over)) = self.pointer.as_ref().filter(|_| pointer) {
                canvas.rows(&over.bounds().moved(corner.0, corner.1), |y, first, row| {
                    let from = (first - corner.0) as usize;
                    row.copy_from_slice(&over.read(y - corner.1)[from..from + row.len()]);
                });
            }
            if kind == Kind::Color {
                if main {
                    color::bar(ui, width, format, &recent);
                }
                if let Some(at) = self.mouse {
                    color::lens(ui, &self.image, at, format, (width, height));
                }
                return;
            }
            let radius = if kind == Kind::Window { scale.size(21) } else { 0 };
            veil(&mut canvas, &bounds, &frame.unwrap_or_default(), radius, dim, scale.line(2));
            if let (Some(frame), Some(size)) = (frame, size.filter(|_| kind != Kind::All)) {
                let text = format!("{} × {}", size.width(), size.height());
                let near = scale.around(&frame);
                let (wide, high) = (BOLD.width(&text, 13) + 18, 26);
                let outside = near.bottom + 10 + high <= height;
                let label = Rect::sized(near.left.clamp(6, (width - wide - 6).max(6)) + if outside { 0 } else { 12 }, if outside { near.bottom + 10 } else { near.bottom - 12 - high }, wide, high);
                ui.plate(&label, 8, (0x141422, 219), (0, 0), None);
                ui.line(&BOLD, 13, label.left + 9, &label, &text, WHITE);
            }
            if main {
                bar(ui, width, kind, wait, pointer.then_some(true).or(self.pointer.is_some().then_some(false)));
            }
        });
        self.base = base;
    }
}
fn bar(ui: &mut Ui<Act>, width: i32, kind: Kind, wait: u32, pointer: Option<bool>) {
    let name = WAITS.iter().find(|one| one.0 == wait).map_or("", |one| one.1);
    let button = |text: &str| NORMAL.width(text, 14).max(BOLD.width(text, 14)) + 52;
    let long = 44 + KINDS.iter().map(|one| button(one.1) + 4).sum::<i32>() + 17 + button("Sofort") + 20 + if pointer.is_some() { 42 } else { 0 } + 17 + 38 + 14;
    let area = Rect::sized((width - long) / 2, 22, long, 52);
    let glass = mix(tone(SURFACE), tone(CANVAS), 90);
    ui.plate(&area, 15, (glass, 240), (tone(BORDER), 255), Some(Shadow { color: 0x0c0c1a, alpha: 110, blur: 26, down: 9 }));
    ui.hit(area, Act::Bar);
    let icon = Rect::sized(area.left + 8, area.top + 11, 30, 30);
    ui.plate(&icon, 9, (ICON, 255), (mix(ICON, 0, 40), 255), None);
    ui.sign(signs::SHOT, &icon, 21, WHITE);
    let mut x = area.left + 52;
    for (one, text) in KINDS {
        let place = Rect::sized(x, area.top + 7, button(text), 38);
        let on = one == kind;
        if on { ui.card(&place, 10) } else { ui.hover(&place, 10, Act::Kind(one)) }
        let color = if on { ui.link } else { tone(INK) };
        let strokes = match one { Kind::Area => signs::AREA, Kind::Window => signs::WINDOW, Kind::Screen => sign::SCREEN, Kind::All => signs::ALL, Kind::Color => signs::DROPPER };
        ui.sign(strokes, &Rect { left: place.left + 11, right: place.left + 31, ..place }, 18, color);
        ui.line(if on { &BOLD } else { &NORMAL }, 14, place.left + 38, &place, text, color);
        ui.hit(place, Act::Kind(one));
        x = place.right + 4;
    }
    let line = |ui: &mut Ui<Act>, x: &mut i32| {
        ui.canvas.fill(&Rect::sized(*x + 6, area.top + 16, 1, 20), tone(HAIRLINE));
        *x += 17;
    };
    line(ui, &mut x);
    let place = Rect::sized(x, area.top + 7, button("Sofort") + 20, 38);
    ui.hover(&place, 10, Act::Waits);
    ui.sign(signs::CLOCK, &Rect { left: place.left + 11, right: place.left + 31, ..place }, 18, tone(INK));
    ui.line(&NORMAL, 14, place.left + 38, &place, name, tone(INK));
    ui.sign(sign::DOWN, &Rect { left: place.right - 28, right: place.right - 10, ..place }, 14, tone(INK));
    ui.hit(place, Act::Waits);
    x = place.right + 4;
    if let Some(on) = pointer {
        ui.tool(signs::POINTER, Rect::sized(x, area.top + 7, 38, 38), Act::Pointer, on);
        x += 42;
    }
    line(ui, &mut x);
    let place = Rect::sized(x, area.top + 7, 38, 38);
    ui.hover(&place, 10, Act::Cancel);
    ui.sign(CROSS, &place, 18, tone(INK));
    ui.hit(place, Act::Cancel);
}
/// Schneidet aus einer Aufnahme `area` heraus, auf Wunsch mit Zeiger.
pub fn cut(image: &Surface, pointer: Option<&((i32, i32), Surface)>, area: &Rect) -> Option<Surface> {
    let area = area.meet(&image.bounds());
    let mut new = Surface::new(area.width(), area.height(), 0)?;
    for y in area.top..area.bottom {
        new.row(y - area.top).copy_from_slice(image.span(y, area.left, area.right));
    }
    if let Some((corner, over)) = pointer {
        crate::sheet::lay(&mut new, over, (corner.0 - area.left, corner.1 - area.top), 255);
    }
    Some(new)
}
/// Alle Bildschirme in einem Bild. `areas` sagt, wo sie nebeneinander stehen, in echten Punkten.
pub fn together(shots: &[(Rect, Surface)]) -> Option<Surface> {
    let all = shots.iter().fold(Rect::default(), |all, shot| all.join(&shot.0));
    let mut new = Surface::new(all.width(), all.height(), 0)?;
    shots.iter().for_each(|(area, image)| crate::sheet::lay(&mut new, image, (area.left - all.left, area.top - all.top), 255));
    Some(new)
}
/// Abstand zum Rand eines abgerundeten Rechtecks in 1/256 Punkten, innen negativ
fn away(x: i32, y: i32, area: &Rect, radius: i32) -> i64 {
    let fine = |value: i32| i64::from(value) * 256;
    let (x, y, radius) = (fine(x) + 128, fine(y) + 128, fine(radius));
    let dx = (fine(area.left) + radius - x).max(x - fine(area.right) + radius);
    let dy = (fine(area.top) + radius - y).max(y - fine(area.bottom) + radius);
    if dx <= 0 || dy <= 0 { dx.max(dy) - radius } else { root(dx * dx + dy * dy) - radius }
}
/// Dunkelt `area` ab, nur `kept` bleibt hell und bekommt einen weißen Rand. Alles in echten Punkten.
pub fn veil(canvas: &mut Canvas, area: &Rect, kept: &Rect, radius: i32, amount: u32, line: i32) {
    const NIGHT: u32 = 0x0c0c1a;
    let outer = kept.grown(line + 1);
    let radius = radius.min(kept.width() / 2).min(kept.height() / 2).max(0);
    canvas.rows(area, |y, first, row| {
        let dim = |row: &mut [u32]| row.iter_mut().for_each(|pixel| *pixel = mix(*pixel, NIGHT, amount));
        if kept.is_empty() || y < outer.top || y >= outer.bottom {
            return dim(row);
        }
        let long = row.len() as i32;
        let at = |x: i32| (x - first).clamp(0, long) as usize;
        dim(&mut row[..at(outer.left)]);
        dim(&mut row[at(outer.right)..]);
        // Zwischen den Rändern ist nichts zu tun.
        let rim = if y >= kept.top + radius + 1 && y < kept.bottom - radius - 1 { 1 } else { radius + 1 };
        let quiet = if y > kept.top && y < kept.bottom - 1 { kept.left + rim..kept.right - rim } else { 0..0 };
        let mut x = outer.left.max(first);
        while x < outer.right.min(first + long) {
            if quiet.contains(&x) {
                x = quiet.end;
                continue;
            }
            let away = away(x, y, kept, radius);
            let (inside, framed) = (cover(away), cover(away - i64::from(line) * 256));
            let pixel = &mut row[(x - first) as usize];
            let dark = mix(*pixel, NIGHT, amount);
            *pixel = mix(mix(*pixel, dark, (256 - inside).min(255) as u32), WHITE, ((framed - inside) * 235 >> 8) as u32);
            x += 1;
        }
    });
}
/// Zeichnet ein Bild mit runden Ecken an eine Stelle in echten Punkten.
pub fn picture(canvas: &mut Canvas, image: &Surface, corner: (i32, i32), radius: i32) {
    let area = image.bounds().moved(corner.0, corner.1);
    canvas.real().rows(&area, |y, first, row| {
        let line = &image.read(y - corner.1)[(first - corner.0) as usize..];
        let round = y < area.top + radius || y >= area.bottom - radius;
        for ((x, pixel), &new) in (first..).zip(row).zip(line) {
            let amount = if round && (x < area.left + radius || x >= area.right - radius) { (cover(away(x, y, &area, radius)) * 255 >> 8) as u32 } else { 255 };
            *pixel = mix(*pixel, new & 0xff_ffff, amount);
        }
    });
}
/// Der Name der Datei
pub fn file_name(time: &[u16; 8]) -> String {
    format!("Bildschirmfoto {:02}.{:02}.{} {:02}.{:02}.{:02}", time[3], time[1], time[0], time[4], time[5], time[6])
}
