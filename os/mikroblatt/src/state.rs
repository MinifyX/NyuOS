// SPDX-License-Identifier: GPL-2.0-or-later
//! What is set, what is open, and what a click or a key does
use alloc::{format, string::String, vec, vec::Vec};
use blatt::{entry::Style, menu::Pressed, Acts, Base, Entry, Item, Menu};
use grafik::{motion::{Curve, WHOLE}, Rect, NORMAL};
use klang::mic::{Band, Kind, Settings, BANDS};
use klangwerk::voice::{self, gain_text, hertz_text, Picture, LEAST, PLACES, PRESETS};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Hertz,
    Gain,
    Width,
    /// The name of an own preset
    Name,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Minimize,
    Maximize,
    Close,
    Back,
    Suggest,
    Power,
    /// First those of NyuOS, then the own ones
    Preset(usize),
    Save,
    Point(usize),
    Simple,
    Fine,
    /// Bass, mids or treble
    Slide(usize),
    Field(Field),
    Reset,
    Play,
    Before,
    After,
    Record,
    Rename(usize),
    Export(usize),
    Remove(usize),
    Import,
}
impl Acts for Act {
    const MINIMIZE: Self = Act::Minimize;
    const MAXIMIZE: Self = Act::Maximize;
    const CLOSE: Self = Act::Close;
}
/// What the program has to do
#[derive(Clone, Debug, PartialEq)]
pub enum Job {
    /// These settings apply from now on.
    Tune,
    /// The own presets have changed.
    Keep,
    Play,
    Stop,
    Record,
    /// Enough recorded, what there is counts.
    Finish,
    Export(usize),
    Import,
    Back,
}
/// An own preset
#[derive(Clone, Debug, PartialEq)]
pub struct Own {
    pub name: String,
    pub bands: [Band; BANDS],
}
impl Own {
    /// As one line of text, in the registry and in an exported file
    pub fn write(&self) -> String {
        format!("{}|{}", self.name, Settings { bands: self.bands, ..Settings::NEW }.write())
    }
    /// Values beyond what is possible end up at the nearest that is. `None` for anything else than such a line
    pub fn read(line: &str) -> Option<Own> {
        let (name, set) = line.trim_end().split_once('|')?;
        Some(Own { name: clean(name), bands: Settings::read(set)?.bands })
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Recording {
    No,
    /// Nothing is heard yet, for example because the card with the question is still open.
    Waits,
    Runs,
}
/// The slider of each of the three, and its point
pub const SLIDES: [(&str, usize); 3] = [("Bass", 0), ("Mitten", 2), ("Höhen", 4)];
pub const NAMES: [&str; 5] = ["Bass", "Wärme", "Mitten", "Sprache", "Höhen"];
pub const SENTENCE: &str = "Sprich einen Satz, zum Beispiel: Zwölf Füchse suchen schnell ein Zelt";
/// The sample is never longer, in values.
pub const LONGEST: usize = 7 * klangwerk::RATE;
/// Bars in the picture of the sample
pub const BARS: usize = 96;
/// An own name is not longer, in characters.
const LONGEST_NAME: usize = 24;
pub const MOST_OWN: usize = 30;
/// So long the curve takes to its new place, in milliseconds.
const GLIDE: u64 = 650;
const EASE: Curve = Curve([160, 1000, 300, 1000]);
/// Top and bottom of the picture, in tenths of a decibel
pub const SPAN: i32 = 150;

pub struct State {
    pub base: Base<Act>,
    /// Name of the microphone, `None` if there is none
    pub name: Option<String>,
    pub set: Settings,
    pub own: Vec<Own>,
    pub chosen: Option<usize>,
    /// Something was changed since a preset was chosen.
    pub changed: bool,
    pub fine: bool,
    pub point: usize,
    /// Which version of the sample is heard
    pub after: bool,
    pub sample: Vec<i16>,
    pub picture: Option<Picture>,
    pub waves: Vec<f64>,
    /// How far it has been played, 0 to 1
    pub playing: Option<f64>,
    /// What is heard right now, for the picture
    pub live: Option<[f64; PLACES]>,
    pub recording: Recording,
    pub hint: String,
    pub entry: Option<(Field, Entry)>,
    /// The preset whose name is being written
    pub naming: Option<usize>,
    pub jobs: Vec<Job>,
    /// Without movements
    pub calm: bool,
    /// Where the keyboard is. Only shown once it is used.
    pub focus: Option<Act>,
    /// From where the curve comes, and since when
    from: Option<([Band; BANDS], u64)>,
    /// So far the presets are pushed to the left, and so far they can be.
    pub slid: i32,
    pub most: i32,
    /// The picture with the curve
    pub graph: Rect,
    /// Where the pointer is, in points
    pointer: (i32, i32),
    /// Propose a curve as soon as the sample is there.
    wanted: bool,
}
impl Default for State {
    fn default() -> Self {
        State { base: Base::default(), name: None, set: Settings::NEW, own: vec![], chosen: Some(0), changed: false, fine: false, point: 2, after: true, sample: vec![], picture: None, waves: vec![], playing: None,
            live: None, recording: Recording::No, hint: String::new(), entry: None, naming: None, jobs: vec![], calm: false, focus: None, from: None, slid: 0, most: 0, graph: Rect::default(), pointer: (0, 0), wanted: false }
    }
}
/// The bands of a preset of NyuOS
pub fn preset(at: usize) -> [Band; BANDS] {
    let mut bands = Settings::NEW.bands;
    bands[1..].iter_mut().zip(PRESETS[at].1).for_each(|(band, gain)| band.gain = gain);
    bands
}
pub fn style(focused: bool) -> Style {
    Style { font: &NORMAL, right: false, focused, wrong: false }
}
/// How wide a bell is, in tenths, as it is shown
fn wide(band: &Band) -> i32 {
    (1_000 + band.narrow / 2) / band.narrow.max(1)
}

impl State {
    /// What applied before this page was opened
    pub fn begin(&mut self, name: Option<String>, set: Settings, own: Vec<Own>) {
        (self.name, self.set, self.own) = (name, set, own);
        self.chosen = (0..PRESETS.len() + self.own.len()).find(|&at| self.bands_of(at) == Some(set.bands));
        self.changed = self.chosen.is_none();
    }
    pub fn set_time(&mut self, now: u64) {
        self.base.tick = now;
        if self.from.is_some_and(|from| now.saturating_sub(from.1) >= GLIDE) {
            self.from = None;
        }
    }
    pub fn next(&self) -> u32 {
        if self.from.is_some() || self.playing.is_some() || self.recording != Recording::No { 15 } else { self.base.next() }
    }
    pub fn bands_of(&self, at: usize) -> Option<[Band; BANDS]> {
        if at < PRESETS.len() { Some(preset(at)) } else { self.own.get(at - PRESETS.len()).map(|own| own.bands) }
    }
    pub fn name_of(&self, at: usize) -> &str {
        if at < PRESETS.len() { PRESETS[at].0 } else { self.own.get(at - PRESETS.len()).map_or("", |own| &own.name) }
    }
    /// What is shown: on its way to what is set
    pub fn shown(&self) -> [Band; BANDS] {
        let Some((from, since)) = self.from else { return self.set.bands };
        let part = EASE.at((self.base.tick.saturating_sub(since).min(GLIDE) * WHOLE as u64 / GLIDE) as i32);
        let between = |a: i32, b: i32| a + (i64::from(b - a) * i64::from(part) / i64::from(WHOLE)) as i32;
        core::array::from_fn(|at| {
            let (a, b) = (from[at], self.set.bands[at]);
            Band { kind: b.kind, hertz: between(a.hertz, b.hertz), gain: between(a.gain, b.gain), narrow: between(a.narrow, b.narrow) }
        })
    }
    /// The curve is changed step by step where it is dragged, and glides where something else is chosen.
    fn apply(&mut self, set: Settings, glides: bool) {
        let set = set.limited();
        if glides && !self.calm && set.bands != self.set.bands {
            self.from = Some((self.shown(), self.base.tick));
        } else if !glides {
            self.from = None;
        }
        if set != self.set {
            self.set = set;
            if !self.jobs.contains(&Job::Tune) {
                self.jobs.push(Job::Tune);
            }
        }
    }
    fn change(&mut self, band: usize, new: Band) {
        let mut set = self.set;
        set.bands[band] = new;
        if set.limited() != self.set {
            (self.changed, self.hint) = (true, String::new());
            self.apply(set, false);
        }
    }
    /// By how much the version with the curve is turned down, so that both are equally loud
    pub fn balance(&self) -> f64 {
        self.picture.as_ref().filter(|_| self.set.on && self.after).map_or(1.0, |picture| picture.balance(&self.set.bands))
    }

    // ---- The sample ----
    pub fn recorded(&mut self, sample: Vec<i16>) {
        self.recording = Recording::No;
        self.picture = Picture::of(&sample);
        let wanted = core::mem::take(&mut self.wanted);
        if self.picture.is_none() {
            self.sample = vec![];
            self.hint = "Davon war nichts zu hören. Sprich etwas lauter oder näher am Mikrofon".into();
            return;
        }
        (self.waves, self.sample, self.live, self.hint) = (voice::waves(&sample, BARS), sample, None, String::new());
        if wanted {
            self.suggest();
        }
        self.jobs.push(Job::Play);
    }
    /// The recording could not be made or was given up.
    pub fn failed(&mut self, why: &str) {
        (self.recording, self.wanted, self.hint) = (Recording::No, false, why.into());
    }
    pub fn hears(&mut self, sound: &[i16]) {
        let Some(picture) = &self.picture else { return };
        let new = picture.now(sound);
        let old = self.live.unwrap_or(picture.heights);
        // Up quickly, down slowly, otherwise it flickers.
        self.live = Some(core::array::from_fn(|at| (old[at] + (new[at] - old[at]) * if new[at] > old[at] { 0.5 } else { 0.16 }).max(LEAST)));
    }
    pub fn stopped(&mut self) {
        (self.playing, self.live) = (None, None);
    }
    fn suggest(&mut self) {
        let Some(picture) = &self.picture else { return };
        let (points, found) = picture.suggest();
        self.hint = if found.is_empty() { "Klingt schon ausgewogen".into() } else { format!("Gefunden: {}", found.join(", ")) };
        let mut set = Settings { on: true, ..self.set };
        for (band, (first, (hertz, gain))) in set.bands[1..].iter_mut().zip(Settings::NEW.bands[1..].iter().zip(points)) {
            *band = Band { hertz, gain, ..*first };
        }
        (self.chosen, self.changed, self.after) = (None, true, true);
        self.apply(set, true);
    }

    // ---- Own presets ----
    fn save(&mut self) {
        if self.own.len() >= MOST_OWN {
            self.hint = format!("Mehr als {MOST_OWN} eigene gibt es nicht. Lösche erst einen");
            return;
        }
        let name = (1..).map(|number| format!("Eigener {number}")).find(|name| self.own.iter().all(|own| own.name != *name)).unwrap_or_default();
        self.own.push(Own { name, bands: self.set.bands });
        let at = PRESETS.len() + self.own.len() - 1;
        (self.chosen, self.changed, self.slid) = (Some(at), false, i32::MAX);
        self.jobs.push(Job::Keep);
        // The name may be written right away.
        self.rename(at);
    }
    fn rename(&mut self, at: usize) {
        let mut entry = Entry::new(self.name_of(at));
        entry.all();
        (self.naming, self.entry, self.base.blink) = (Some(at), Some((Field::Name, entry)), self.base.tick);
    }
    pub fn imported(&mut self, mut new: Own) {
        if self.own.len() >= MOST_OWN {
            self.hint = format!("Mehr als {MOST_OWN} eigene gibt es nicht. Lösche erst einen");
            return;
        }
        new.name = clean(&new.name);
        if new.name.is_empty() {
            new.name = "Eigener".into();
        }
        self.own.push(new);
        self.slid = i32::MAX;
        self.jobs.push(Job::Keep);
        self.act(Act::Preset(PRESETS.len() + self.own.len() - 1));
    }
    /// Takes over what is written in the open field.
    pub fn finish(&mut self, keep: bool) {
        let Some((field, entry)) = self.entry.take() else { return };
        let naming = self.naming.take();
        if !keep {
            return;
        }
        if field == Field::Name {
            let name = clean(&entry.text);
            if let Some(own) = naming.and_then(|at| self.own.get_mut(at - PRESETS.len())).filter(|own| !name.is_empty() && own.name != name) {
                own.name = name;
                self.jobs.push(Job::Keep);
            }
            return;
        }
        let Some(value) = number(&entry.text) else { return };
        let mut band = self.set.bands[self.point + 1];
        match field {
            Field::Hertz => band.hertz = (value * if entry.text.to_lowercase().contains('k') { 1_000.0 } else { 1.0 }).clamp(0.0, 1e6) as i32,
            Field::Gain => band.gain = round(value * 10.0),
            _ => band.narrow = (100.0 / value.clamp(0.2, 4.0)) as i32,
        }
        self.change(self.point + 1, band);
    }
    /// What a field shows while nobody writes in it
    pub fn value(&self, field: Field) -> String {
        let band = self.shown()[self.point + 1];
        match field {
            Field::Hertz => hertz_text(band.hertz),
            Field::Gain => gain_text(band.gain),
            Field::Width if band.kind == Kind::Bell => format!("{},{}", wide(&band) / 10, wide(&band) % 10),
            _ => "–".into(),
        }
    }

    // ---- Mouse and keyboard ----
    pub fn press(&mut self, x: i32, y: i32, shift: bool) {
        self.focus = None;
        self.pointer = (self.base.scale.from(x), self.base.scale.from(y));
        let act = self.base.press(x, y);
        // Wherever else somebody clicks, what is written counts.
        if self.entry.as_ref().is_some_and(|(field, _)| act != Some(Act::Field(*field))) {
            self.finish(true);
        }
        match act {
            Some(Act::Field(field)) => self.write(field, Some((self.pointer.0, shift))),
            Some(Act::Point(at)) if self.set.on => (self.point, self.fine) = (at, true),
            Some(Act::Slide(at)) => self.slide(at),
            _ => {}
        }
    }
    /// Opens a field, or puts the caret to `x` in the open one.
    fn write(&mut self, field: Field, at: Option<(i32, bool)>) {
        self.base.blink = self.base.tick;
        if self.entry.as_ref().is_none_or(|entry| entry.0 != field) {
            let mut entry = Entry::new(&self.value(field));
            entry.all();
            self.entry = Some((field, entry));
            return;
        }
        if let (Some((x, extend)), Some(area), Some((_, entry))) = (at, self.base.area_of(Act::Field(field)), &mut self.entry) {
            let to = entry.at(&area, &style(true), x);
            entry.go(to, extend);
        }
    }
    fn slide(&mut self, at: usize) {
        let Some(area) = self.base.area_of(Act::Slide(at)) else { return };
        let band = SLIDES[at].1 + 1;
        // In steps of half a decibel
        let most = 2 * Band::MOST_GAIN / 5;
        let step = ((self.pointer.0 - area.left - 12).clamp(0, area.width() - 24) * most + (area.width() - 24) / 2) / (area.width() - 24).max(1);
        self.change(band, Band { gain: step * 5 - Band::MOST_GAIN, ..self.set.bands[band] });
    }
    fn drag(&mut self, at: usize) {
        let (graph, (x, y)) = (self.graph, self.pointer);
        let hertz = voice::hertz(f64::from((x - graph.left).clamp(0, graph.width())) / f64::from(graph.width().max(1))) as i32;
        let half = graph.height() / 2 - 14;
        let gain = ((graph.top + graph.height() / 2 - y) * SPAN / half.max(1)).clamp(-Band::MOST_GAIN, Band::MOST_GAIN);
        // Close to the middle it snaps to nothing.
        let gain = if gain.abs() < 4 { 0 } else { gain };
        self.change(at + 1, Band { hertz: hertz.clamp(Band::HERTZ[0], 15_500), gain, ..self.set.bands[at + 1] });
    }
    pub fn hover(&mut self, x: i32, y: i32) -> bool {
        let changed = self.base.hover(x, y);
        let old = core::mem::replace(&mut self.pointer, (self.base.scale.from(x), self.base.scale.from(y)));
        if old == self.pointer {
            return changed;
        }
        match self.base.down {
            Some(Act::Slide(at)) => self.slide(at),
            Some(Act::Point(at)) if self.set.on => self.drag(at),
            Some(Act::Field(field)) => self.write(field, Some((self.pointer.0, true))),
            _ => return changed,
        }
        true
    }
    pub fn release(&mut self, x: i32, y: i32) {
        if let Some(act) = self.base.release(x, y) {
            self.act(act);
        }
    }
    pub fn wheel(&mut self, delta: i32, x: i32, y: i32) {
        let (x, y) = (self.base.scale.from(x), self.base.scale.from(y));
        if self.graph.contains(x, y) {
            let band = self.set.bands[self.point + 1];
            if self.fine && self.set.on && band.kind == Kind::Bell {
                let narrow = if delta < 0 { band.narrow * 88 / 100 } else { band.narrow * 114 / 100 + 1 };
                self.change(self.point + 1, Band { narrow, ..band });
            }
        } else if y < self.graph.top {
            self.focus = None;
            self.slid = (self.slid - delta * 180 / 120).clamp(0, self.most);
        }
    }
    /// The right button on a preset
    pub fn context(&mut self, x: i32, y: i32) {
        self.finish(true);
        let Some(Act::Preset(at)) = self.base.at(x, y) else { return };
        let Some(area) = self.base.area_of(Act::Preset(at)) else { return };
        let mut items = vec![];
        if at >= PRESETS.len() {
            items.extend([Item::new("Umbenennen", "", Act::Rename(at)), Item::new("Löschen", "", Act::Remove(at)), Item::line()]);
        }
        items.extend([Item::new("Exportieren …", "", Act::Export(at)), Item::new("Importieren …", "", Act::Import)]);
        self.base.menu = Some(Menu::new(area, items));
    }
    /// Without a microphone nothing can be set, and switched off only the switch.
    fn can(&self, act: Act) -> bool {
        match act {
            Act::Back | Act::Minimize | Act::Maximize | Act::Close => true,
            _ if self.name.is_none() => false,
            Act::Play => !self.sample.is_empty() && self.recording == Recording::No,
            Act::Suggest => self.recording == Recording::No,
            Act::Power | Act::Record | Act::Before | Act::After => true,
            _ => self.set.on,
        }
    }
    pub fn act(&mut self, act: Act) {
        if !self.can(act) {
            return;
        }
        match act {
            Act::Minimize | Act::Maximize | Act::Close | Act::Point(_) | Act::Slide(_) | Act::Field(_) => {}
            Act::Back => self.jobs.push(Job::Back),
            Act::Suggest if self.picture.is_some() => self.suggest(),
            Act::Suggest => {
                // First there has to be something to listen to.
                self.wanted = true;
                self.start_recording();
            }
            Act::Power => self.apply(Settings { on: !self.set.on, ..self.set }, false),
            Act::Preset(at) => if let Some(bands) = self.bands_of(at) {
                (self.chosen, self.changed, self.hint) = (Some(at), false, String::new());
                self.apply(Settings { bands, ..self.set }, true);
            },
            Act::Save => self.save(),
            Act::Simple => self.fine = false,
            Act::Fine => self.fine = true,
            Act::Reset => self.act(Act::Preset(0)),
            Act::Play => self.jobs.push(if self.playing.is_some() { Job::Stop } else { Job::Play }),
            Act::Before | Act::After => self.after = act == Act::After,
            Act::Record if self.recording == Recording::No => self.start_recording(),
            Act::Record => self.jobs.push(Job::Finish),
            Act::Rename(at) => self.rename(at),
            Act::Export(at) => self.jobs.push(Job::Export(at)),
            Act::Import => self.jobs.push(Job::Import),
            Act::Remove(at) => if at >= PRESETS.len() && at - PRESETS.len() < self.own.len() {
                self.own.remove(at - PRESETS.len());
                self.jobs.push(Job::Keep);
                match self.chosen {
                    // What is heard stays as it is.
                    Some(chosen) if chosen == at => (self.chosen, self.changed) = (None, true),
                    Some(chosen) if chosen > at => self.chosen = Some(chosen - 1),
                    _ => {}
                }
            },
        }
    }
    fn start_recording(&mut self) {
        if self.playing.is_some() {
            self.jobs.push(Job::Stop);
        }
        (self.recording, self.hint) = (Recording::Waits, SENTENCE.into());
        self.jobs.push(Job::Record);
    }
    /// Everything the keyboard reaches, from top to bottom
    fn stops(&self) -> Vec<Act> {
        let mut all: Vec<Act> = self.base.hits.iter().map(|hit| hit.1).filter(|act| !matches!(act, Act::Minimize | Act::Maximize | Act::Close) && self.can(*act)).collect();
        all.dedup();
        all
    }
    pub fn key(&mut self, code: u32, ctrl: bool, shift: bool) -> bool {
        if let Some(menu) = &mut self.base.menu {
            match menu.key(code) {
                Pressed::Chosen(act) => {
                    self.base.menu = None;
                    self.act(act);
                }
                Pressed::Closed => self.base.menu = None,
                Pressed::Nothing => {}
            }
            return true;
        }
        if let Some((_, entry)) = &mut self.entry {
            self.base.blink = self.base.tick;
            match code {
                0x0d => self.finish(true),
                0x1b => self.finish(false),
                0x09 => {
                    self.focus = self.entry.as_ref().map(|entry| Act::Field(entry.0));
                    self.finish(true);
                    return self.key(code, ctrl, shift);
                }
                _ => return entry.key(code, ctrl, shift),
            }
            return true;
        }
        match (code, self.focus) {
            (0x09, _) => {
                let stops = self.stops();
                let at = self.focus.and_then(|focus| stops.iter().position(|one| *one == focus));
                let count = stops.len().max(1);
                let next = at.map_or(0, |at| (at + if shift { count - 1 } else { 1 }) % count);
                self.focus = stops.get(next).copied();
                match self.focus {
                    Some(Act::Point(at)) => (self.point, self.fine) = (at, true),
                    Some(Act::Field(field)) => self.write(field, None),
                    _ => {}
                }
            }
            (0x25..=0x28, Some(Act::Slide(at))) => {
                let band = SLIDES[at].1 + 1;
                let by = if matches!(code, 0x26 | 0x27) { 5 } else { -5 };
                self.change(band, Band { gain: self.set.bands[band].gain + by, ..self.set.bands[band] });
            }
            (0x25..=0x28, Some(Act::Point(at))) => {
                let band = self.set.bands[at + 1];
                self.change(at + 1, match code {
                    0x25 => Band { hertz: band.hertz * 97 / 100, ..band },
                    0x27 => Band { hertz: band.hertz * 103 / 100 + 1, ..band },
                    0x26 => Band { gain: band.gain + 5, ..band },
                    _ => Band { gain: band.gain - 5, ..band },
                });
            }
            (0x0d | 0x20, Some(act)) => {
                self.base.flash(act);
                self.act(act);
            }
            // The space bar plays, as everywhere.
            (0x20, None) => self.act(Act::Play),
            (0x1b, _) if self.recording != Recording::No => self.jobs.push(Job::Finish),
            (0x1b, Some(_)) => self.focus = None,
            _ => return false,
        }
        true
    }
    pub fn letter(&mut self, c: char) {
        self.paste(c.encode_utf8(&mut [0; 4]));
    }
    pub fn paste(&mut self, text: &str) {
        let Some((field, entry)) = &mut self.entry else { return };
        let most = if *field == Field::Name { LONGEST_NAME } else { 12 };
        let room = most.saturating_sub(entry.text.chars().count() - entry.text[entry.selected()].chars().count());
        let text: String = text.chars().filter(|&c| !c.is_control() && c != '|').take(room).collect();
        if !text.is_empty() {
            entry.insert(&text);
            self.base.blink = self.base.tick;
        }
    }
    /// What is marked in the open field
    pub fn marked(&self) -> Option<&str> {
        let entry = &self.entry.as_ref()?.1;
        Some(&entry.text[entry.selected()]).filter(|text| !text.is_empty())
    }
}
fn clean(name: &str) -> String {
    name.trim().chars().filter(|&c| !c.is_control() && c != '|').take(LONGEST_NAME).collect()
}
fn round(value: f64) -> i32 {
    (value.clamp(-1e6, 1e6) + if value < 0.0 { -0.5 } else { 0.5 }) as i32
}
/// The number at the beginning of what somebody wrote, with a comma or a point
fn number(text: &str) -> Option<f64> {
    let text: String = text.trim().chars().map(|c| match c { '−' | '–' => '-', ',' => '.', c => c }).take_while(|c| c.is_ascii_digit() || matches!(c, '-' | '+' | '.')).collect();
    text.parse().ok()
}
