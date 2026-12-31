// SPDX-License-Identifier: GPL-2.0-or-later
//! Was gewählt ist und was ein Klick, eine Taste oder ein Ergebnis daran ändert
use crate::paint::Shot;
use alloc::{format, rc::Rc, string::{String, ToString}, vec, vec::Vec};
use blatt::{base::Acts, entry::Style, menu::Pressed, Base, Entry};
use grafik::{Rect, NORMAL};
use groesse::{plan::plan, Fit, Format, Method, Plan, Settings, Unit, Wish};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Field {
    Wide,
    High,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Act {
    Minimize,
    Maximize,
    Close,
    Add,
    Pick(usize),
    Drop(usize),
    Grow(bool),
    /// Klein, Mittel, Groß, Eigene
    Size(usize),
    Field(Field),
    Unit(Unit),
    Fit(Fit),
    Times(i32),
    Method(Method),
    Format(Option<Format>),
    Quality(usize),
    Exif,
    Copy,
    Save,
    Stop,
    Folder,
    /// Der Griff zwischen Vorher und Nachher
    Split,
    /// Das Bild selbst, vergrößert lässt es sich verschieben.
    Picture,
}
impl Acts for Act {
    const MINIMIZE: Self = Act::Minimize;
    const MAXIMIZE: Self = Act::Maximize;
    const CLOSE: Self = Act::Close;
}
/// Die längste Seite bei Klein, Mittel und Groß
pub const SIZES: [(&str, i32); 3] = [("Klein", 1280), ("Mittel", 1920), ("Groß", 3840)];
pub const OWN: usize = 3;
pub const QUALITIES: [(&str, i32); 3] = [("Sparsam", 70), ("Gut", 85), ("Beste", 95)];

/// Ein Bild in der Liste
pub struct Item {
    pub path: String,
    pub size: (i32, i32),
    pub bytes: u64,
    pub format: Format,
    pub clear: bool,
    pub moves: bool,
    pub dpi: i32,
    /// Verkleinert zum Ansehen
    pub shot: Rc<Shot>,
}
impl Item {
    pub fn name(&self) -> &str {
        self.path.rsplit(['\\', '/']).next().unwrap_or(&self.path)
    }
}
/// Ein Stück vergrößert, `part` im alten Bild
pub struct Zoomed {
    pub part: Rect,
    pub times: i32,
    pub method: Method,
    pub path: String,
    /// Das Stück, wie es ist. Beim Zeichnen wird es weich größer, wie in jeder Bildanzeige.
    pub before: Rc<Shot>,
    pub after: Rc<Shot>,
    /// So viele Bytes braucht ein Punkt etwa, als JPEG und als PNG, je Tausend
    pub weight: [u64; 2],
}
/// Was das Programm tun soll
#[derive(Clone, PartialEq, Debug)]
pub enum Job {
    Ask,
    /// Wie groß wird die Datei? Dazu rechnet es das Bild einmal ganz.
    Weigh(String, Settings),
    Zoom { path: String, part: Rect, times: i32, method: Method, quality: i32 },
    Save { paths: Vec<String>, settings: Settings, copy: bool },
    Stop,
    Folder(String),
    Keep,
}
/// Während gespeichert wird
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Progress {
    pub done: usize,
    pub all: usize,
}
pub struct State {
    pub base: Base<Act>,
    pub items: Vec<Item>,
    pub at: usize,
    pub loading: usize,
    pub grow: bool,
    pub size: usize,
    pub wide: Entry,
    pub high: Entry,
    pub unit: Unit,
    pub fit: Fit,
    pub times: i32,
    pub method: Method,
    pub format: Option<Format>,
    pub quality: usize,
    pub exif: bool,
    pub copy: bool,
    pub focus: Option<Field>,
    pub progress: Option<Progress>,
    /// Was zuletzt geschah, und ob es schiefging
    pub note: Option<(String, bool)>,
    /// Hier liegt das zuletzt Gespeicherte.
    pub saved: Option<String>,
    pub jobs: Vec<Job>,
    pub zoomed: Option<Zoomed>,
    /// Die Mitte des vergrößerten Stücks im alten Bild
    pub center: (i32, i32),
    /// Wo Vorher und Nachher sich treffen, in Tausendsteln
    pub split: i32,
    /// Größe der alten und der neuen Datei
    pub weighed: Option<(Job, u64)>,
    pub(crate) asked: Option<Job>,
    /// Seit wann sich nichts mehr geändert hat
    changed: u64,
    pub(crate) scroll: i32,
    pub(crate) most: i32,
    pub(crate) strip: i32,
    /// Wo die Regler und das Bild stehen
    pub(crate) controls: Rect,
    pub(crate) shown: Rect,
    grabbed: Option<((i32, i32), (i32, i32))>,
}
impl Default for State {
    fn default() -> Self {
        State { base: Base::default(), items: vec![], at: 0, loading: 0, grow: false, size: 1, wide: Entry::default(), high: Entry::default(), unit: Unit::Pixel, fit: Fit::Inside, times: 2, method: Method::Sharp,
            format: None, quality: 1, exif: true, copy: true, focus: None, progress: None, note: None, saved: None, jobs: vec![], zoomed: None, center: (0, 0), split: 500, weighed: None, asked: None, changed: 0,
            scroll: 0, most: 0, strip: 0, controls: Rect::default(), shown: Rect::default(), grabbed: None }
    }
}
/// Hundertstel aus einem Text wie „12,5“
pub fn number(text: &str) -> Option<u32> {
    let text = text.trim();
    let (whole, part) = text.split_once([',', '.']).unwrap_or((text, ""));
    if whole.is_empty() || part.len() > 2 || !(whole.to_string() + part).bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let part = match part.len() { 0 => 0, 1 => part.parse::<u32>().ok()? * 10, _ => part.parse().ok()? };
    whole.parse::<u32>().ok()?.checked_mul(100)?.checked_add(part).filter(|&value| value > 0)
}
pub(crate) fn style(focused: bool, wrong: bool) -> Style {
    Style { font: &NORMAL, right: false, focused, wrong }
}
/// So lange muss Ruhe sein, bevor es eine Datei probeweise rechnet.
const REST: u64 = 250;

impl State {
    pub fn item(&self) -> Option<&Item> {
        self.items.get(self.at)
    }
    fn side(&self, field: Field) -> Result<Option<u32>, ()> {
        let text = &if field == Field::Wide { &self.wide } else { &self.high }.text;
        if text.trim().is_empty() { Ok(None) } else { number(text).map(Some).ok_or(()) }
    }
    /// Steht in diesem Feld etwas, das keine Zahl ist?
    pub(crate) fn is_wrong(&self, field: Field) -> bool {
        self.side(field).is_err()
    }
    pub fn wish(&self) -> Option<Wish> {
        Some(if self.grow {
            Wish::Times(self.times)
        } else if let Some(&(_, long)) = SIZES.get(self.size) {
            Wish::Longest(long)
        } else {
            let (wide, high) = (self.side(Field::Wide).ok()?, self.side(Field::High).ok()?);
            if wide.is_none() && high.is_none() {
                return None;
            }
            Wish::Own { wide, high, unit: self.unit, fit: self.fit }
        })
    }
    pub fn settings(&self) -> Option<Settings> {
        Some(Settings { wish: self.wish()?, method: if self.grow { self.method } else { Method::Sharp }, format: self.format, quality: QUALITIES[self.quality].1, exif: self.exif })
    }
    pub fn plan_of(&self, item: &Item) -> Option<Plan> {
        plan(item.size, item.dpi, self.wish()?)
    }
    /// Welche Art aus diesem Bild wird
    pub fn target(&self, item: &Item) -> Format {
        match self.format.unwrap_or(item.format) {
            format @ (Format::Jpeg | Format::Png) => format,
            Format::Bmp if !item.clear => Format::Bmp,
            _ if item.clear => Format::Png,
            _ => Format::Jpeg,
        }
    }
    /// Zählt die Qualität gerade?
    pub(crate) fn has_quality(&self) -> bool {
        self.items.is_empty() || self.items.iter().any(|item| self.target(item) == Format::Jpeg)
    }
    pub fn can_save(&self) -> bool {
        self.progress.is_none() && self.loading == 0 && !self.items.is_empty() && self.items.iter().all(|item| self.plan_of(item).is_some())
    }
    /// Bytes vorher und nachher, `true`: nur geschätzt
    pub fn weight(&self) -> Option<(u64, u64, bool)> {
        let old = self.items.iter().map(|item| item.bytes).sum();
        let points = |item: &Item| self.plan_of(item).map(|plan| plan.size.0 as u64 * plan.size.1 as u64);
        let item = self.item()?;
        if self.grow {
            let zoomed = self.zoomed.as_ref().filter(|zoomed| zoomed.path == item.path && zoomed.times == self.times && zoomed.method == self.method)?;
            let new = self.items.iter().map(|item| Some(points(item)? * match self.target(item) { Format::Jpeg => zoomed.weight[0], Format::Bmp => 3000, _ => zoomed.weight[1] } / 1000)).sum::<Option<u64>>()?;
            return Some((old, new, true));
        }
        let (job, bytes) = self.weighed.as_ref()?;
        if *job != Job::Weigh(item.path.clone(), self.settings()?) {
            return None;
        }
        if self.items.len() == 1 {
            return Some((old, *bytes, false));
        }
        let own = points(item)?.max(1);
        let new = self.items.iter().map(|item| Some(points(item)? as u128 * u128::from(*bytes) / u128::from(own))).sum::<Option<u128>>()?;
        Some((old, new as u64, true))
    }
    /// Welches Stück des Bilds beim Vergrößern zu sehen ist
    pub(crate) fn zoom_part(&self) -> Option<Rect> {
        let item = self.item()?;
        // Ein neuer Punkt soll ein Punkt auf dem Bildschirm sein.
        let real = self.base.scale.rect(&self.shown);
        let side = |room: i32, own: i32| (room / self.times).clamp(1, own);
        let (wide, high) = (side(real.width(), item.size.0), side(real.height(), item.size.1));
        let from = |middle: i32, wide: i32, own: i32| (middle - wide / 2).clamp(0, own - wide);
        (real.width() > 8 && real.height() > 8).then(|| Rect::sized(from(self.center.0, wide, item.size.0), from(self.center.1, high, item.size.1), wide, high))
    }
    /// Was als Nächstes nebenher gerechnet werden soll
    fn wanted(&self) -> Option<Job> {
        let item = self.item()?;
        self.plan_of(item)?;
        if self.grow {
            Some(Job::Zoom { path: item.path.clone(), part: self.zoom_part()?, times: self.times, method: self.method, quality: QUALITIES[self.quality].1 })
        } else {
            Some(Job::Weigh(item.path.clone(), self.settings()?))
        }
    }
    pub fn set_time(&mut self, now: u64) {
        self.base.tick = now;
        if self.progress.is_some() {
            return;
        }
        let want = self.wanted();
        if want.is_some() && want != self.asked && (self.grow || now >= self.changed + REST) {
            self.jobs.extend(want.clone());
            self.asked = want;
        }
    }
    pub fn next(&self) -> u32 {
        let rest = (self.changed + REST).saturating_sub(self.base.tick) as u32;
        if rest > 0 && self.wanted() != self.asked { self.base.next().min(rest.max(10)) } else { self.base.next() }
    }
    fn touch(&mut self) {
        self.changed = self.base.tick;
        self.note = None;
        self.saved = None;
    }

    // ---- Was vom Programm kommt ----

    pub fn add(&mut self, item: Item) {
        if self.items.iter().any(|old| old.path == item.path) {
            return;
        }
        self.items.push(item);
        if self.items.len() == 1 {
            self.choose(0);
        }
    }
    pub fn weighed(&mut self, job: Job, bytes: u64) {
        self.weighed = Some((job, bytes));
    }
    pub fn progress(&mut self, done: usize, all: usize) {
        self.progress = Some(Progress { done, all });
    }
    /// Fertig. `failed` sind die, bei denen es nicht ging, mit dem Grund.
    pub fn finished(&mut self, saved: usize, failed: &[(String, String)], place: Option<String>) {
        self.progress = None;
        self.saved = place;
        let count = |count: usize| if count == 1 { "1 Bild".into() } else { format!("{count} Bilder") };
        self.note = Some(match failed {
            [] => (format!("{} gespeichert", count(saved)), false),
            [(name, why)] => (format!("{name}: {why}"), true),
            [(name, why), ..] => (format!("{} nicht gespeichert. {name}: {why}", count(failed.len())), true),
        });
        // Ersetzte Originale gibt es so nicht mehr.
        (self.asked, self.weighed) = (None, None);
    }
    pub fn say(&mut self, text: &str) {
        self.note = Some((text.into(), true));
    }
    /// Die Einstellungen für das nächste Mal
    pub fn keep(&self) -> String {
        let place = |all: &[Unit], one| all.iter().position(|unit| *unit == one).unwrap_or(0);
        format!("{} {} {} {} {} {} {} {} {} {}\n{}\n{}\n", u8::from(self.grow), self.size, place(&UNITS, self.unit), FITS.iter().position(|fit| *fit == self.fit).unwrap_or(0), self.times, u8::from(self.method == Method::Pixel),
            match self.format { Some(Format::Jpeg) => 1, Some(Format::Png) => 2, _ => 0 }, self.quality, u8::from(self.exif), u8::from(self.copy), self.wide.text, self.high.text)
    }
    pub fn restore(&mut self, text: &str) {
        let mut lines = text.lines();
        let numbers: Vec<usize> = lines.next().unwrap_or("").split(' ').filter_map(|part| part.parse().ok()).collect();
        let [grow, size, unit, fit, times, pixel, format, quality, exif, copy] = numbers[..] else { return };
        if size > OWN || times < 2 || times > 4 || quality >= QUALITIES.len() {
            return;
        }
        (self.grow, self.size, self.times, self.quality) = (grow == 1, size, times as i32, quality);
        (self.unit, self.fit) = (UNITS[unit.min(2)], FITS[fit.min(2)]);
        self.method = if pixel == 1 { Method::Pixel } else { Method::Sharp };
        self.format = match format { 1 => Some(Format::Jpeg), 2 => Some(Format::Png), _ => None };
        (self.exif, self.copy) = (exif == 1, copy == 1);
        let mut entry = || Entry::new(lines.next().filter(|line| line.len() < 12).unwrap_or(""));
        (self.wide, self.high) = (entry(), entry());
    }

    // ---- Bedienung ----

    fn choose(&mut self, at: usize) {
        self.at = at.min(self.items.len().saturating_sub(1));
        if let Some(item) = self.item() {
            self.center = (item.size.0 / 2, item.size.1 / 2);
        }
        self.changed = self.base.tick;
    }
    pub fn press(&mut self, x: i32, y: i32, shift: bool) {
        let act = self.base.press(x, y);
        let place = (self.base.scale.from(x), self.base.scale.from(y));
        self.focus = None;
        match act {
            Some(Act::Field(field)) => self.point(field, place.0, shift),
            Some(Act::Split) => self.slide(place.0),
            Some(Act::Picture) if self.grow => self.grabbed = Some(((x, y), self.center)),
            _ => {}
        }
    }
    fn point(&mut self, field: Field, x: i32, extend: bool) {
        self.focus = Some(field);
        self.base.blink = self.base.tick;
        if let Some(area) = self.base.area_of(Act::Field(field)) {
            let entry = if field == Field::Wide { &mut self.wide } else { &mut self.high };
            let to = entry.at(&area, &style(true, false), x);
            entry.go(to, extend);
        }
    }
    fn slide(&mut self, x: i32) {
        if self.shown.width() > 0 {
            self.split = ((x - self.shown.left) * 1000 / self.shown.width()).clamp(0, 1000);
        }
    }
    pub fn hover(&mut self, x: i32, y: i32) -> bool {
        let changed = self.base.hover(x, y);
        let place = self.base.scale.from(x);
        match (self.base.down, self.grabbed) {
            (Some(Act::Split), _) => self.slide(place),
            (Some(Act::Field(field)), _) => self.point(field, place, true),
            (Some(Act::Picture), Some((from, center))) => {
                if let Some(size) = self.item().map(|item| item.size) {
                    // Was unter dem Zeiger liegt, geht mit.
                    self.center = ((center.0 - (x - from.0) / self.times).clamp(0, size.0), (center.1 - (y - from.1) / self.times).clamp(0, size.1));
                    // Hinter dem Rand sammelt sich nichts an.
                    if let Some(part) = self.zoom_part() {
                        self.center = (part.left + part.width() / 2, part.top + part.height() / 2);
                    }
                }
            }
            _ => return changed,
        }
        true
    }
    pub fn release(&mut self, x: i32, y: i32) {
        self.grabbed = None;
        if let Some(act) = self.base.release(x, y) {
            self.act(act);
        }
    }
    pub fn wheel(&mut self, delta: i32, x: i32, y: i32) {
        let (x, y) = (self.base.scale.from(x), self.base.scale.from(y));
        if self.controls.contains(x, y) {
            self.scroll = (self.scroll - delta * 48 / 120).clamp(0, self.most);
        } else if self.items.len() > 1 {
            self.strip -= delta * 80 / 120;
        }
    }
    pub fn act(&mut self, act: Act) {
        if self.progress.is_some() && act != Act::Stop {
            return;
        }
        match act {
            Act::Minimize | Act::Maximize | Act::Close | Act::Field(_) | Act::Split | Act::Picture => return,
            Act::Add => {
                self.jobs.push(Job::Ask);
                return;
            }
            Act::Stop => {
                self.jobs.push(Job::Stop);
                return;
            }
            Act::Folder => {
                self.jobs.extend(self.saved.clone().map(Job::Folder));
                return;
            }
            Act::Save => {
                if let Some(settings) = self.settings().filter(|_| self.can_save()) {
                    self.touch();
                    self.progress(0, self.items.len());
                    self.jobs.extend([Job::Keep, Job::Save { paths: self.items.iter().map(|item| item.path.clone()).collect(), settings, copy: self.copy }]);
                }
                return;
            }
            Act::Pick(at) => return self.choose(at),
            Act::Drop(at) if at < self.items.len() => {
                self.items.remove(at);
                self.choose(if self.at > at { self.at - 1 } else { self.at });
            }
            Act::Drop(_) => {}
            Act::Grow(grow) => (self.grow, self.scroll) = (grow, 0),
            Act::Size(size) => {
                self.size = size;
                if size == OWN {
                    self.go_to(Field::Wide);
                }
            }
            Act::Unit(unit) => self.unit = unit,
            Act::Fit(fit) => self.fit = fit,
            Act::Times(times) => self.times = times,
            Act::Method(method) => self.method = method,
            Act::Format(format) => self.format = format,
            Act::Quality(quality) => self.quality = quality,
            Act::Exif => self.exif = !self.exif,
            Act::Copy => self.copy = !self.copy,
        }
        self.touch();
    }
    fn go_to(&mut self, field: Field) {
        self.focus = Some(field);
        self.base.blink = self.base.tick;
        if field == Field::Wide { self.wide.all() } else { self.high.all() }
    }
    pub fn key(&mut self, code: u32, ctrl: bool, shift: bool) -> bool {
        if let Some(menu) = &mut self.base.menu {
            match menu.key(code) {
                Pressed::Chosen(act) => {
                    self.base.menu = None;
                    self.act(act);
                }
                Pressed::Closed => self.base.menu = None,
                _ => {}
            }
            return true;
        }
        let own = !self.grow && self.size == OWN;
        match code {
            // Tab
            9 if own => self.go_to(if self.focus == Some(Field::Wide) { Field::High } else { Field::Wide }),
            13 => {
                self.base.flash(Act::Save);
                self.act(Act::Save);
            }
            27 if self.progress.is_some() => self.act(Act::Stop),
            27 if self.focus.is_some() => self.focus = None,
            0x4f if ctrl => self.act(Act::Add),
            _ => {
                if let Some(field) = self.focus.filter(|_| own) {
                    self.base.blink = self.base.tick;
                    let entry = if field == Field::Wide { &mut self.wide } else { &mut self.high };
                    let old = entry.text.len();
                    let known = entry.key(code, ctrl, shift);
                    if entry.text.len() != old {
                        self.touch();
                    }
                    return known;
                }
                match code {
                    0x25 if self.at > 0 => self.choose(self.at - 1),
                    0x27 if self.at + 1 < self.items.len() => self.choose(self.at + 1),
                    // Entf nimmt das Bild nur aus der Liste.
                    0x2e if !self.items.is_empty() => self.act(Act::Drop(self.at)),
                    _ => return false,
                }
            }
        }
        true
    }
    pub fn letter(&mut self, c: char) {
        self.paste(c.encode_utf8(&mut [0; 4]));
    }
    pub fn paste(&mut self, text: &str) {
        let Some(field) = self.focus.filter(|_| self.progress.is_none()) else { return };
        let clean: String = text.chars().filter(|c| c.is_ascii_digit() || matches!(c, ',' | '.')).take(8).collect();
        if !clean.is_empty() {
            let entry = if field == Field::Wide { &mut self.wide } else { &mut self.high };
            entry.insert(&clean);
            entry.text.truncate(9);
            entry.go(entry.caret, false);
            self.base.blink = self.base.tick;
            self.touch();
        }
    }
    /// Was im gewählten Feld markiert ist
    pub fn marked(&self) -> Option<&str> {
        let entry = if self.focus? == Field::Wide { &self.wide } else { &self.high };
        Some(&entry.text[entry.selected()]).filter(|text| !text.is_empty())
    }
}
pub const UNITS: [Unit; 3] = [Unit::Pixel, Unit::Percent, Unit::Cm];
pub const FITS: [Fit; 3] = [Fit::Inside, Fit::Fill, Fit::Stretch];
