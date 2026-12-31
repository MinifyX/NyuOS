// SPDX-License-Identifier: GPL-2.0-or-later
//! Das Fenster von „Malen“: was offen ist und was Klicks und Tasten bewirken
use crate::{brush::{self, Kind, BUILT_IN, INK}, file, hue::{self, Hue}, paint::{Painting, Shape, Symmetry, LARGEST}, pixel::{over, Ink, MODES}, signs};
use alloc::{format, string::{String, ToString}, vec, vec::Vec};
use bildblatt::cover::Place;
use blatt::{base::Acts, menu::Pressed, Base, Entry, Item, Menu};
use grafik::{sign, Color, Pixels, Rect, Surface, TextCache, BOLD};

pub const COLORS: [Color; 12] = [0x1b1a1f, 0x6b6a72, 0xffffff, 0xd92d44, 0xe8628f, 0xe58a2b, 0xf2b705, 0x1f9d76, 0x2f8fe0, 0x4f6bd8, 0x8a5ce6, 0x8a5a3b];
const ZOOMS: [i32; 16] = [5, 10, 17, 25, 33, 50, 67, 80, 100, 150, 200, 300, 400, 800, 1600, 3200];
/// So groß ist ein neues Bild.
pub const NEW: (i32, i32) = (1280, 720);
/// So lange muss der Stift am Ende einer Form stillhalten, damit sie sauber wird.
const HOLD: u64 = 520;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tool {
    Pen,
    Brush,
    Eraser,
    Smear,
    Liquid,
    Fill,
    Gradient,
    Dropper,
    Text,
    Move,
    Line,
    Arrow,
    Frame,
    Ellipse,
    Crop,
}
pub const TOOLS: [Tool; 14] = [Tool::Pen, Tool::Brush, Tool::Eraser, Tool::Smear, Tool::Liquid, Tool::Fill, Tool::Gradient, Tool::Dropper, Tool::Text, Tool::Move, Tool::Line, Tool::Arrow, Tool::Frame, Tool::Ellipse];
/// Buchstaben, mit denen man ein Werkzeug wählt
const LETTERS: [(char, Tool); 10] = [('s', Tool::Pen), ('b', Tool::Brush), ('e', Tool::Eraser), ('w', Tool::Smear), ('g', Tool::Fill), ('i', Tool::Dropper), ('t', Tool::Text), ('v', Tool::Move), ('l', Tool::Line), ('c', Tool::Crop)];
/// Was rechts neben dem Bild offen ist
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Side {
    Brushes,
    Layers,
    Colors,
    Filter,
    Size,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Slider {
    Wide,
    Strong,
    Grain,
    Smooth,
    Layer,
    Light,
    Contrast,
    Rich,
    Soft,
}
impl Slider {
    pub fn range(self) -> (i32, i32) {
        match self {
            Slider::Wide => (1, 24),
            Slider::Strong => (5, 100),
            Slider::Grain | Slider::Smooth | Slider::Layer => (0, 100),
            Slider::Light | Slider::Contrast | Slider::Rich => (0, 200),
            Slider::Soft => (0, 30),
        }
    }
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act {
    Minimize,
    Maximize,
    Close,
    Sheet,
    /// Leere Stelle rechts, damit ein Klick dort nichts malt
    Panel,
    Tool(Tool),
    Side(Side),
    Shut,
    Slide(Slider),
    Color(Color),
    Undo,
    Redo,
    Save,
    SaveAs,
    New,
    Open,
    Copy,
    Pin,
    Picture,
    Mirror(bool, bool),
    Turn,
    Crop,
    Symmetries,
    Symmetry(Symmetry),
    Zooms,
    Zoom(i32),
    Fit,
    Brush(usize),
    AddBrush,
    DropBrush,
    Layer(usize),
    AddLayer,
    Eye(usize),
    More(usize),
    Rename(usize),
    Naming,
    Raise(usize, bool),
    Double(usize),
    Clip(usize),
    Merge(usize),
    Remove(usize),
    Lock,
    Modes,
    Mode(usize),
    Wheel,
    Field,
    Keep,
    Reset,
    Take,
    CutOut,
    Width,
    Height,
    Bound,
    Sharp,
    Resize,
}
impl Acts for Act {
    const MINIMIZE: Self = Act::Minimize;
    const MAXIMIZE: Self = Act::Maximize;
    const CLOSE: Self = Act::Close;
}
/// Was nur das Programm selbst kann
#[derive(Debug, PartialEq)]
pub enum Job {
    New,
    Open,
    Save,
    SaveAs,
    Copy,
    Pin,
    CopyText(String),
    /// Eigene Pinsel und Farben haben sich geändert.
    Keep,
}
pub struct Typing {
    pub at: Place,
    pub size: i32,
    pub entry: Entry,
}
impl Typing {
    /// Linke obere Ecke des Texts. Geklickt wird auf seine halbe Höhe.
    pub fn corner(&self) -> (i32, i32) {
        (self.at.0 >> 8, (self.at.1 >> 8) - BOLD.line(self.size) / 2)
    }
}
/// Neue Größe des Bilds: zwei Felder und wie sie zusammenhängen
pub struct Sizing {
    pub fields: [Entry; 2],
    pub focus: usize,
    pub bound: bool,
    pub sharp: bool,
}
#[derive(Clone, Copy, PartialEq)]
enum Drag {
    Draw,
    Slide(Slider),
    Wheel,
    Field,
}
pub struct State {
    pub base: Base<Act>,
    pub painting: Painting,
    pub name: String,
    pub tool: Tool,
    pub color: Color,
    /// Dieselbe Farbe, damit der Farbton auch bei Grau nicht verloren geht
    pub hue: Hue,
    pub wide: i32,
    pub smooth: i32,
    pub kinds: Vec<Kind>,
    pub brush: usize,
    pub side: Option<Side>,
    pub scroll: i32,
    pub palette: Vec<Color>,
    pub typing: Option<Typing>,
    pub naming: Option<(usize, Entry)>,
    pub sizing: Sizing,
    pub crop: Option<(Place, Place)>,
    /// Was unten steht, bis es etwas Neues gibt
    pub note: Option<String>,
    pub jobs: Vec<Job>,
    /// So viele Punkte im Fenster sind hundert des Bilds. `None`: so groß wie möglich
    pub zoom: Option<i32>,
    /// Wo das Bild gerade liegt, in echten Punkten, und wie groß es ist
    pub origin: (i32, i32),
    pub percent: i32,
    pub moved: (i32, i32),
    pub place: Rect,
    /// Das Bild auf grauen und weißen Kästchen und wie groß diese sind
    pub sheet: Option<(i32, Surface)>,
    /// Dasselbe verkleinert
    pub shown: Option<(i32, Surface)>,
    /// Kleine Bilder der Ebenen und der Pinsel
    pub thumbs: crate::panel::Thumbs,
    pub seed: u64,
    saved: u32,
    drag: Option<Drag>,
    /// Deckkraft der Ebene, bevor jemand am Regler zog
    strong: u32,
    /// Seit wann die Maus stillsteht
    still: u64,
    cache: TextCache,
}
impl Default for State {
    fn default() -> Self {
        let color = COLORS[4];
        State { base: Base::default(), painting: file::blank(NEW), name: String::new(), tool: Tool::Brush, color, hue: hue::hue(color, 0), wide: 7, smooth: 45, kinds: brush::kinds(), brush: INK, side: None, scroll: 0, palette: Vec::new(), typing: None,
            naming: None, sizing: Sizing { fields: [Entry::default(), Entry::default()], focus: 0, bound: true, sharp: false }, crop: None, note: None, jobs: Vec::new(), zoom: None, origin: (0, 0), percent: 100, moved: (0, 0), place: Rect::default(), sheet: None,
            shown: None, thumbs: Default::default(), seed: 1, saved: 0, drag: None, strong: 100, still: 0, cache: TextCache::new() }
    }
}
impl State {
    pub fn open(&mut self, painting: Painting, name: &str) {
        (self.painting, self.name) = (painting, name.into());
        (self.typing, self.naming, self.crop, self.note, self.drag, self.saved) = (None, None, None, None, None, 0);
        self.scroll = 0;
        self.refit();
        if self.side == Some(Side::Size) {
            self.side = None;
        }
    }
    pub fn is_changed(&self) -> bool {
        self.painting.version != self.saved
    }
    pub fn set_saved(&mut self, note: &str) {
        (self.saved, self.note) = (self.painting.version, Some(note.into()));
    }
    /// Alles, was noch offen ist, gehört mit ins Bild, bevor es jemand kopiert oder speichert.
    pub fn settle(&mut self) {
        if let Some(typing) = self.typing.take() {
            self.painting.write(&mut self.cache, &typing.entry.text, typing.size, typing.corner(), self.color);
        }
        if let Some((at, entry)) = self.naming.take() {
            let name = entry.text.trim();
            if !name.is_empty() && at < self.painting.layers().len() && self.painting.layers()[at].name != name {
                self.painting.set(at, |layer| layer.name = name.chars().take(60).collect());
            }
        }
    }
    pub fn draw(&mut self, image: &mut Surface, cache: &mut TextCache) {
        if self.drag == Some(Drag::Draw) && self.base.tick >= self.still + HOLD && self.painting.straighten() {
            self.note = Some("Form begradigt".into());
        }
        crate::view::draw(self, image, cache);
    }
    pub fn next_tick(&self) -> u32 {
        let next = if self.typing.is_some() || self.naming.is_some() || self.side == Some(Side::Size) || self.base.next() < 30 { self.base.next().max(15) } else { 60_000 };
        match self.drag {
            Some(Drag::Draw) if self.base.tick < self.still + HOLD => next.min((self.still + HOLD - self.base.tick) as u32),
            _ => next,
        }
    }
    /// Echter Punkt im Fenster als Stelle im Bild
    pub fn spot(&self, x: i32, y: i32) -> Place {
        let to = |at: i32, from: i32| ((i64::from(at - from) * 256 + 128) * 100 / i64::from(self.percent.max(1))) as i32;
        (to(x, self.origin.0), to(y, self.origin.1))
    }
    /// Auf großen Bildern ist alles entsprechend dicker, damit man es noch sieht.
    fn dots(&self, value: i32) -> i32 {
        let side = self.painting.size().0.max(self.painting.size().1);
        (i64::from(value) * i64::from(side.max(NEW.0)) * 256 / i64::from(NEW.0)) as i32
    }
    pub fn set_color(&mut self, color: Color) {
        (self.color, self.hue) = (color, hue::hue(color, self.hue[0]));
    }
    pub fn value(&self, slider: Slider) -> i32 {
        let kind = &self.kinds[self.brush];
        match slider {
            Slider::Wide => self.wide,
            Slider::Strong => kind.strong / 10,
            Slider::Grain => kind.grain / 10,
            Slider::Smooth => self.smooth,
            Slider::Layer => self.painting.layer().strong as i32,
            Slider::Light => self.painting.filter()[0],
            Slider::Contrast => self.painting.filter()[1],
            Slider::Rich => self.painting.filter()[2],
            Slider::Soft => self.painting.filter()[3],
        }
    }
    fn slide(&mut self, slider: Slider, x: i32) {
        let Some(area) = self.base.area_of(Act::Slide(slider)) else { return };
        let (low, high) = slider.range();
        let (at, room) = (self.base.scale.from(x) - area.left - 9, (area.width() - 18).max(1));
        self.set(slider, (low + (at * (high - low) + room / 2).div_euclid(room)).clamp(low, high));
    }
    fn set(&mut self, slider: Slider, value: i32) {
        let mut filter = self.painting.filter();
        let kind = &mut self.kinds[self.brush];
        match slider {
            Slider::Wide => self.wide = value,
            Slider::Strong => kind.strong = value * 10,
            Slider::Grain => kind.grain = value * 10,
            Slider::Smooth => self.smooth = value,
            Slider::Layer => self.painting.set_strong(value as u32),
            Slider::Light => filter[0] = value,
            Slider::Contrast => filter[1] = value,
            Slider::Rich => filter[2] = value,
            Slider::Soft => filter[3] = value,
        }
        self.painting.set_filter(filter);
    }
    /// Auf dem Farbring oder im Feld darin
    fn pick(&mut self, x: i32, y: i32, ring: bool) {
        let (x, y) = (self.base.scale.from(x), self.base.scale.from(y));
        if ring {
            let Some(area) = self.base.area_of(Act::Wheel) else { return };
            let (dx, dy) = (i64::from(2 * x - area.left - area.right), i64::from(2 * y - area.top - area.bottom));
            // Die Stelle, deren Richtung am besten passt, erst grob, dann fein
            let near = |at: i64| { let to = grafik::around(at, 4096); to.0 * dx + to.1 * dy };
            let best = |from: i64, step: i64| (0..64).map(|at| from + at * step).max_by_key(|&at| near(at)).unwrap_or(0);
            let coarse = best(0, 1024);
            self.hue[0] = best(coarse - 1024, 32).rem_euclid(65536);
        } else {
            let Some(area) = self.base.area_of(Act::Field) else { return };
            let part = |at: i32, room: i32| i64::from((at * 1000 / room.max(1)).clamp(0, 1000));
            (self.hue[1], self.hue[2]) = (part(x - area.left, area.width()), 1000 - part(y - area.top, area.height()));
        }
        self.color = hue::color(self.hue);
    }

    pub fn press(&mut self, x: i32, y: i32) {
        let Some(act) = self.base.press(x, y) else { return };
        if !matches!(act, Act::Naming | Act::Sheet | Act::Color(_)) {
            self.settle();
        }
        match act {
            Act::Sheet => self.begin(self.spot(x, y)),
            Act::Slide(slider) => {
                self.strong = self.painting.layer().strong;
                self.slide(slider, x);
                self.drag = Some(Drag::Slide(slider));
            }
            Act::Wheel | Act::Field => {
                self.pick(x, y, act == Act::Wheel);
                self.drag = Some(if act == Act::Wheel { Drag::Wheel } else { Drag::Field });
            }
            Act::Width | Act::Height => {
                self.sizing.focus = usize::from(act == Act::Height);
                self.sizing.fields[self.sizing.focus].all();
                self.base.blink = self.base.tick;
            }
            _ => {}
        }
    }
    fn begin(&mut self, at: Place) {
        self.note = None;
        if self.typing.is_some() || self.naming.is_some() {
            self.settle();
            return;
        }
        if self.tool == Tool::Dropper {
            if let Some(color) = self.painting.color_at(at) {
                let text = format!("#{color:06X}");
                self.note = Some(format!("{text} kopiert"));
                self.set_color(color);
                self.jobs.push(Job::CopyText(text));
            }
            return;
        }
        if self.tool == Tool::Crop {
            (self.crop, self.drag) = (Some((at, at)), Some(Drag::Draw));
            return;
        }
        if !self.painting.layer().shown {
            self.note = Some("Diese Ebene ist ausgeblendet.".into());
            return;
        }
        let (wide, color, seed) = (self.dots(self.wide), self.color, self.seed ^ self.base.tick << 17);
        let shape = match self.tool {
            Tool::Pen | Tool::Brush | Tool::Eraser => {
                let erase = self.tool == Tool::Eraser;
                let kind = if erase { brush::eraser() } else { self.kinds[if self.tool == Tool::Pen { INK } else { self.brush }].clone() };
                // Ein Kästchen soll genau so viele Punkte breit sein, wie der Regler sagt.
                let wide = if kind.form == brush::Form::Blocks { self.wide << 8 } else { wide };
                self.painting.stroke(&kind, color, wide, self.smooth, erase, at, 350, seed);
                None
            }
            Tool::Smear | Tool::Liquid => {
                self.painting.smear(self.tool == Tool::Liquid, self.dots(8 + 3 * self.wide), at);
                None
            }
            Tool::Gradient => {
                self.painting.gradient(color, at);
                None
            }
            Tool::Move => {
                self.painting.shift(at);
                None
            }
            Tool::Fill => {
                self.painting.fill(color, at);
                return;
            }
            Tool::Text => {
                self.typing = Some(Typing { at, size: (self.dots(14 + 3 * self.wide) >> 8).clamp(6, 900), entry: Entry::default() });
                self.base.blink = self.base.tick;
                return;
            }
            Tool::Line => Some(Shape::Line),
            Tool::Arrow => Some(Shape::Arrow),
            Tool::Frame => Some(Shape::Frame),
            _ => Some(Shape::Ellipse),
        };
        if let Some(shape) = shape {
            self.painting.shape(shape, color, wide, at);
        }
        (self.drag, self.still) = (Some(Drag::Draw), self.base.tick);
    }
    pub fn release(&mut self, x: i32, y: i32) {
        if let Some(drag) = self.drag.take() {
            self.base.down = None;
            match drag {
                Drag::Draw => {
                    if let Some(area) = self.cropped() {
                        self.painting.crop(&area);
                        self.refit();
                    } else if self.crop.is_none() {
                        self.painting.finish();
                    }
                    self.crop = None;
                }
                Drag::Slide(Slider::Layer) => self.painting.keep_strong(self.strong),
                Drag::Slide(Slider::Strong | Slider::Grain | Slider::Smooth | Slider::Wide) => self.jobs.push(Job::Keep),
                _ => {}
            }
            return;
        }
        if let Some(act) = self.base.release(x, y) {
            self.act(act);
        }
    }
    /// Was beim Zuschneiden übrig bliebe, in ganzen Punkten
    pub fn cropped(&self) -> Option<Rect> {
        let (a, b) = self.crop?;
        let near = |value: i32| value + 128 >> 8;
        let area = Rect::new(near(a.0.min(b.0)), near(a.1.min(b.1)), near(a.0.max(b.0)), near(a.1.max(b.1))).meet(&self.painting.bounds());
        Some(area).filter(|area| !area.is_empty())
    }
    pub fn hover(&mut self, x: i32, y: i32) -> bool {
        match self.drag {
            Some(Drag::Draw) => {
                let at = self.spot(x, y);
                self.still = self.base.tick;
                match &mut self.crop {
                    Some(crop) => crop.1 = at,
                    None => self.painting.drag(at, None),
                }
            }
            Some(Drag::Slide(slider)) => self.slide(slider, x),
            Some(Drag::Wheel) => self.pick(x, y, true),
            Some(Drag::Field) => self.pick(x, y, false),
            None => return self.base.hover(x, y),
        }
        true
    }
    pub fn refit(&mut self) {
        (self.zoom, self.moved, self.sheet, self.shown) = (None, (0, 0), None, None);
    }
    /// Mit Strg vergrößert das Rad, sonst schiebt es.
    pub fn wheel(&mut self, delta: i32, x: i32, y: i32, ctrl: bool, shift: bool) {
        if self.drag.is_some() {
            return;
        }
        if self.side.is_some() && self.base.scale.from(x) >= self.place.right {
            self.scroll = (self.scroll - delta * 70 / 120).max(0);
        } else if ctrl {
            let next = if delta > 0 { ZOOMS.iter().copied().find(|&zoom| zoom > self.percent) } else { ZOOMS.iter().rev().copied().find(|&zoom| zoom < self.percent) };
            if let Some(next) = next {
                self.zoom_at(next, x, y);
            }
        } else if shift {
            self.moved.0 += delta / 2;
        } else {
            self.moved.1 += delta / 2;
        }
    }
    /// Was an dieser Stelle im Fenster liegt, bleibt dort.
    fn zoom_at(&mut self, next: i32, x: i32, y: i32) {
        let at = self.spot(x, y);
        self.zoom = Some(next).filter(|&next| next != self.fitting());
        self.place_image();
        let to = |at: i32, mouse: i32, origin: i32| mouse - origin - (i64::from(at) * i64::from(self.percent) / 25_600) as i32;
        let by = (to(at.0, x, self.origin.0), to(at.1, y, self.origin.1));
        self.moved = (self.moved.0 + by.0, self.moved.1 + by.1);
    }
    fn zoom_to(&mut self, next: i32) {
        let area = self.base.scale.rect(&self.place);
        self.zoom_at(next, (area.left + area.right) / 2, (area.top + area.bottom) / 2);
    }
    /// So groß passt das ganze Bild hinein. Sehr kleine Bilder werden dafür in ganzen Schritten größer.
    pub fn fitting(&self) -> i32 {
        let area = self.base.scale.rect(&self.place.grown(-20));
        let (width, height) = self.painting.size();
        let fit = (i64::from(area.width()) * 100 / i64::from(width)).min(i64::from(area.height()) * 100 / i64::from(height)) as i32;
        if width.max(height) <= 128 { (fit / 100 * 100).clamp(100, 1600) } else { fit.clamp(1, 100) }
    }
    /// Rechnet aus, wo das Bild liegt.
    pub fn place_image(&mut self) {
        let size = self.painting.size();
        self.percent = self.zoom.unwrap_or_else(|| self.fitting());
        let area = self.base.scale.rect(&self.place.grown(-20));
        let side = |from: i32, to: i32, size: i32, moved: &mut i32| {
            let (size, room) = ((i64::from(size) * i64::from(self.percent) / 100) as i32, to - from);
            let most = ((size - room + 1) / 2).max(0);
            *moved = (*moved).clamp(-most, most);
            from + (room - size) / 2 + *moved
        };
        let mut moved = self.moved;
        self.origin = (side(area.left, area.right, size.0, &mut moved.0), side(area.top, area.bottom, size.1, &mut moved.1));
        self.moved = moved;
    }
    /// Bringt das Bild auf seinen Kästchen auf den neuesten Stand und liefert, was sich geändert hat.
    pub fn refresh(&mut self) -> Rect {
        // Die Kästchen sehen in jeder Vergrößerung gleich groß aus.
        let cell = (self.base.scale.size(8) * 100 / self.percent.max(1)).max(1);
        let size = self.painting.size();
        let mut dirty = core::mem::take(&mut self.painting.dirty);
        if self.sheet.as_ref().is_none_or(|sheet| sheet.1.bounds() != self.painting.bounds()) {
            self.sheet = Surface::new(size.0, size.1, 0).map(|new| (cell, new));
            dirty = self.painting.bounds();
        }
        let Some((old, sheet)) = &mut self.sheet else { return dirty };
        if *old != cell && self.painting.is_clear() {
            dirty = self.painting.bounds();
        }
        *old = cell;
        for y in dirty.top..dirty.bottom {
            let line = y as usize * size.0 as usize;
            let row = &mut sheet.row(y)[dirty.left as usize..dirty.right as usize];
            for ((x, to), &new) in (dirty.left..).zip(row).zip(&self.painting.flat()[line + dirty.left as usize..]) {
                *to = checked(new, x / cell + y / cell) & 0xff_ffff;
            }
        }
        dirty
    }

    fn show_menu(&mut self, act: Act, items: Vec<Item<Act>>) {
        if let Some(area) = self.base.area_of(act) {
            self.base.menu = Some(Menu::new(area, items));
        }
    }
    fn act(&mut self, act: Act) {
        let layers = self.painting.layers().len();
        match act {
            Act::Tool(tool) => {
                if tool == Tool::Brush && self.tool != Tool::Brush && self.side.is_none() {
                    self.set_side(Some(Side::Brushes));
                } else if tool == Tool::Brush && self.tool == Tool::Brush {
                    self.set_side(if self.side == Some(Side::Brushes) { None } else { Some(Side::Brushes) });
                }
                self.tool = tool;
            }
            Act::Side(side) => self.set_side(if self.side == Some(side) { None } else { Some(side) }),
            Act::Shut => self.set_side(None),
            Act::Color(color) => self.set_color(color),
            Act::Undo | Act::Redo => {
                let size = self.painting.size();
                if act == Act::Undo { self.painting.undo() } else { self.painting.redo() }
                if self.painting.size() != size {
                    self.refit();
                }
            }
            Act::Save => self.jobs.push(Job::Save),
            Act::SaveAs => self.jobs.push(Job::SaveAs),
            Act::New => self.jobs.push(Job::New),
            Act::Open => self.jobs.push(Job::Open),
            Act::Copy => self.jobs.push(Job::Copy),
            Act::Pin => self.jobs.push(Job::Pin),
            Act::Picture => self.show_menu(act, vec![Item::new("Neu", "Strg+N", Act::New).signed(sign::PLUS), Item::new("Öffnen …", "Strg+O", Act::Open).signed(sign::DIRECTORY), Item::new("Speichern unter …", "Strg+Umschalt+S", Act::SaveAs).signed(bildblatt::signs::DISK),
                Item::new("Kopieren", "Strg+C", Act::Copy).signed(signs::COPY), Item::line(), Item::new("Waagerecht spiegeln", "", Act::Mirror(true, false)).signed(signs::SYMMETRY), Item::new("Senkrecht spiegeln", "", Act::Mirror(false, true)).signed(signs::MIRROR),
                Item::new("Nach rechts drehen", "", Act::Turn).signed(sign::RESTART), Item::line(), Item::new("Zuschneiden …", "", Act::Crop).signed(Tool::Crop.sign()), Item::new("Größe ändern …", "", Act::Side(Side::Size)).signed(signs::SIZE), Item::line(),
                Item::new("Vorlage anheften …", "", Act::Pin).signed(bildblatt::signs::TACK)]),
            Act::Mirror(across, down) => self.painting.mirror(across, down),
            Act::Turn => {
                self.painting.turn();
                self.refit();
            }
            Act::Crop => {
                self.tool = Tool::Crop;
                self.note = Some("Zieh auf, was bleiben soll.".into());
            }
            Act::Symmetries => {
                let now = self.painting.symmetry;
                let items = [(Symmetry::None, "Aus"), (Symmetry::Sides, "Links und rechts"), (Symmetry::Four, "Vier Seiten"), (Symmetry::Circle, "Kreis")];
                self.show_menu(act, items.into_iter().map(|(one, name)| Item::new(name, "", Act::Symmetry(one)).checked(one == now)).collect());
            }
            Act::Symmetry(one) => self.painting.symmetry = one,
            Act::Zooms => {
                let now = self.percent;
                let mut items = vec![Item::new("Ganzes Bild", "Strg+0", Act::Fit).checked(self.zoom.is_none()), Item::line()];
                items.extend([50, 100, 200, 400, 800].map(|zoom| Item::new(&format!("{zoom} %"), "", Act::Zoom(zoom)).checked(self.zoom.is_some() && now == zoom)));
                self.show_menu(act, items);
            }
            Act::Zoom(zoom) => self.zoom_to(zoom),
            Act::Fit => (self.zoom, self.moved) = (None, (0, 0)),
            Act::Brush(at) => (self.brush, self.tool) = (at, Tool::Brush),
            Act::AddBrush => {
                let name = (1..).map(|at| format!("Eigener {at}")).find(|name| self.kinds.iter().all(|kind| kind.name != *name)).unwrap_or_default();
                self.kinds.push(Kind { name, ..self.kinds[self.brush].clone() });
                (self.brush, self.tool, self.scroll) = (self.kinds.len() - 1, Tool::Brush, i32::MAX);
                self.jobs.push(Job::Keep);
            }
            Act::DropBrush => if self.brush >= BUILT_IN {
                self.kinds.remove(self.brush);
                self.brush -= 1;
                self.jobs.push(Job::Keep);
            },
            Act::Layer(at) => self.painting.choose(at),
            Act::AddLayer => self.painting.add(),
            Act::Eye(at) => self.painting.set(at, |layer| layer.shown = !layer.shown),
            Act::More(at) => {
                let layer = &self.painting.layers()[at];
                let mut items = vec![Item::new("Umbenennen", "", Act::Rename(at)).signed(sign::PEN), Item::new("Verdoppeln", "", Act::Double(at)).signed(signs::COPY)];
                if at + 1 < layers {
                    items.push(Item::new("Nach oben", "", Act::Raise(at, true)).signed(sign::UP));
                }
                if at > 0 {
                    items.push(Item::new("Nach unten", "", Act::Raise(at, false)).signed(sign::DOWN));
                    items.push(Item::new("Mit der darunter vereinen", "", Act::Merge(at)).signed(signs::LAYERS));
                    items.push(Item::new("Nur auf der darunter zeigen", "", Act::Clip(at)).checked(layer.clipped));
                }
                if layers > 1 {
                    items.extend([Item::line(), Item::new("Löschen", "", Act::Remove(at)).signed(sign::BIN)]);
                }
                self.show_menu(act, items);
            }
            Act::Rename(at) => {
                let mut entry = Entry::new(&self.painting.layers()[at].name);
                entry.all();
                (self.naming, self.base.blink) = (Some((at, entry)), self.base.tick);
            }
            Act::Raise(at, up) => self.painting.raise(at, up),
            Act::Double(at) => self.painting.double(at),
            Act::Clip(at) => self.painting.set(at, |layer| layer.clipped = !layer.clipped),
            Act::Merge(at) => self.painting.merge(at),
            Act::Remove(at) => self.painting.remove(at),
            Act::Lock => self.painting.set(self.painting.now(), |layer| layer.locked = !layer.locked),
            Act::Modes => {
                let now = self.painting.layer().mode;
                self.show_menu(act, MODES.iter().enumerate().map(|(at, mode)| Item::new(mode.1, "", Act::Mode(at)).checked(mode.0 == now)).collect());
            }
            Act::Mode(at) => self.painting.set(self.painting.now(), |layer| layer.mode = MODES[at].0),
            Act::Keep => {
                self.palette.retain(|&color| color != self.color);
                self.palette.push(self.color);
                // Mehr als vier Reihen passen nicht.
                let extra = self.palette.len().saturating_sub(27);
                self.palette.drain(..extra);
                self.jobs.push(Job::Keep);
            }
            Act::Reset => self.painting.set_filter(crate::change::PLAIN),
            Act::Take => self.painting.take_filter(),
            Act::CutOut => self.painting.cut_out(),
            Act::Bound => self.sizing.bound = !self.sizing.bound,
            Act::Sharp => self.sizing.sharp = !self.sizing.sharp,
            Act::Resize => if let Some(size) = self.new_size() {
                self.painting.resize(size, self.sizing.sharp);
                self.set_side(None);
                self.refit();
            },
            Act::Minimize | Act::Maximize | Act::Close | Act::Sheet | Act::Panel | Act::Slide(_) | Act::Naming | Act::Wheel | Act::Field | Act::Width | Act::Height => {}
        }
    }
    /// Ein Filter, den niemand übernommen hat, verfällt mit seiner Seite.
    fn set_side(&mut self, side: Option<Side>) {
        self.painting.set_filter(crate::change::PLAIN);
        (self.side, self.scroll) = (side, 0);
        if side == Some(Side::Size) {
            let size = self.painting.size();
            self.sizing.fields = [size.0, size.1].map(|side| Entry::new(&side.to_string()));
            self.sizing.focus = 0;
            self.sizing.fields[0].all();
            self.base.blink = self.base.tick;
        }
    }
    /// Was in den Feldern steht, wenn es eine brauchbare Größe ist
    pub fn new_size(&self) -> Option<(i32, i32)> {
        let side = |at: usize| self.sizing.fields[at].text.trim().parse::<i32>().ok().filter(|side| (1..=LARGEST).contains(side));
        let (wide, high) = (side(0)?, side(1)?);
        // Mehr Punkte passen mit ein paar Ebenen nicht mehr sicher in den Speicher.
        (i64::from(wide) * i64::from(high) <= 120_000_000).then_some((wide, high))
    }
    /// Das andere Feld geht mit, wenn das Verhältnis bleiben soll.
    fn follow(&mut self) {
        let (size, now) = (self.painting.size(), self.sizing.focus);
        let (own, other) = if now == 0 { size } else { (size.1, size.0) };
        if let Some(value) = self.sizing.fields[now].text.trim().parse::<i64>().ok().filter(|_| self.sizing.bound) {
            let new = ((value.min(1 << 20) * i64::from(other) + i64::from(own) / 2) / i64::from(own)).max(1);
            self.sizing.fields[1 - now] = Entry::new(&new.to_string());
        }
    }

    /// `false`, wenn die Taste hier nichts bedeutet
    pub fn pressed(&mut self, code: u32, ctrl: bool, shift: bool, alt: bool) -> bool {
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
        if alt {
            return false;
        }
        let sizing = self.side == Some(Side::Size);
        let own = self.typing.is_some() || self.naming.is_some();
        let field = match (&mut self.typing, &mut self.naming) {
            (Some(typing), _) => Some(&mut typing.entry),
            (_, Some(naming)) => Some(&mut naming.1),
            _ if sizing => Some(&mut self.sizing.fields[self.sizing.focus]),
            _ => None,
        };
        if let Some(entry) = field {
            self.base.blink = self.base.tick;
            match code {
                0xd if own => self.settle(),
                0xd => self.act(Act::Resize),
                0x1b if own => (self.typing, self.naming) = (None, None),
                0x1b => self.set_side(None),
                9 if !own => {
                    self.sizing.focus = 1 - self.sizing.focus;
                    self.sizing.fields[self.sizing.focus].all();
                }
                _ if entry.key(code, ctrl, shift) => if !own {
                    self.follow();
                },
                _ if ctrl && own => {
                    self.settle();
                    return self.pressed(code, ctrl, shift, alt);
                }
                _ if ctrl => return self.command(code, shift),
                _ => {}
            }
            return true;
        }
        if ctrl {
            return self.command(code, shift);
        }
        match code {
            0x1b if self.drag == Some(Drag::Draw) => {
                self.painting.cancel();
                (self.drag, self.crop, self.base.down) = (None, None, None);
            }
            0x1b if self.tool == Tool::Crop => (self.tool, self.note) = (Tool::Brush, None),
            0x1b if self.side.is_some() => self.set_side(None),
            _ => return false,
        }
        true
    }
    fn command(&mut self, code: u32, shift: bool) -> bool {
        let act = match code {
            0x5a if shift => Act::Redo,
            0x5a => Act::Undo,
            0x59 => Act::Redo,
            0x53 if shift => Act::SaveAs,
            0x53 => Act::Save,
            0x4e => Act::New,
            0x4f => Act::Open,
            0x43 => Act::Copy,
            0x30 | 0x60 => Act::Fit,
            0x6b | 0xbb | 0x6d | 0xbd => {
                let up = matches!(code, 0x6b | 0xbb);
                let next = if up { ZOOMS.iter().copied().find(|&zoom| zoom > self.percent) } else { ZOOMS.iter().rev().copied().find(|&zoom| zoom < self.percent) };
                next.into_iter().for_each(|next| self.zoom_to(next));
                return true;
            }
            _ => return false,
        };
        if self.drag.is_none() {
            self.base.flash(act);
            self.act(act);
        }
        true
    }
    pub fn letter(&mut self, c: char) {
        if c.is_control() || self.base.menu.is_some() || self.drag.is_some() {
            return;
        }
        self.base.blink = self.base.tick;
        if let Some(typing) = &mut self.typing {
            typing.entry.insert(c.encode_utf8(&mut [0; 4]));
        } else if let Some(naming) = &mut self.naming {
            naming.1.insert(c.encode_utf8(&mut [0; 4]));
        } else if self.side == Some(Side::Size) {
            if c.is_ascii_digit() {
                self.sizing.fields[self.sizing.focus].insert(c.encode_utf8(&mut [0; 4]));
                self.follow();
            }
        } else if let Some(&(_, tool)) = LETTERS.iter().find(|one| one.0 == c.to_ascii_lowercase()) {
            self.tool = tool;
        } else if matches!(c, '+' | '-') {
            self.wide = (self.wide + if c == '+' { 1 } else { -1 }).clamp(1, Slider::Wide.range().1);
        }
    }

    /// Eigene Pinsel, geänderte Regler und Farben als Text, eine Zeile je Eintrag
    pub fn kept(&self) -> String {
        let mut out = format!("dicke {}\nglatt {}\n", self.wide, self.smooth);
        self.palette.iter().for_each(|color| out += &format!("farbe {color:06x}\n"));
        for (at, kind) in self.kinds.iter().enumerate() {
            if at < BUILT_IN { out += &format!("fest {at} {} {}\n", kind.strong, kind.grain) } else {
                let from = brush::kinds().iter().position(|one| one.form == kind.form && one.hard == kind.hard && one.size == kind.size).unwrap_or(INK);
                out += &format!("eigen {from} {} {} {}\n", kind.strong, kind.grain, kind.name);
            }
        }
        out
    }
    pub fn restore(&mut self, text: &str) {
        self.kinds.truncate(BUILT_IN);
        self.palette.clear();
        for line in text.lines() {
            let Some((what, rest)) = line.split_once(' ') else { continue };
            let numbers: Vec<i32> = rest.split(' ').map_while(|part| part.parse().ok()).collect();
            let part = |value: i32| value.clamp(0, 1000);
            match (what, &numbers[..]) {
                ("farbe", _) => self.palette.extend(u32::from_str_radix(rest, 16).ok().filter(|&color| color <= 0xff_ffff && self.palette.len() < 27)),
                ("dicke", &[wide]) => self.wide = wide.clamp(1, 24),
                ("glatt", &[smooth]) => self.smooth = smooth.clamp(0, 100),
                ("fest", &[at, strong, grain]) => if let Some(kind) = self.kinds.get_mut(at.max(0) as usize) {
                    (kind.strong, kind.grain) = (part(strong).max(50), part(grain));
                },
                ("eigen", &[from, strong, grain, ..]) if self.kinds.len() < 100 => if let (Some(kind), Some(name)) = (brush::kinds().get(from.max(0) as usize), rest.splitn(4, ' ').nth(3)) {
                    self.kinds.push(Kind { name: name.chars().take(40).collect(), strong: part(strong).max(50), grain: part(grain), ..kind.clone() });
                },
                _ => {}
            }
        }
        self.brush = self.brush.min(self.kinds.len() - 1);
    }
    /// Das ganze Bild auf Weiß, zum Kopieren und Anheften
    pub fn image(&self) -> Option<Surface> {
        file::image(&self.painting)
    }
}
/// Ein Punkt auf dem Muster, das Durchsichtiges zeigt
pub fn checked(new: Ink, cell: i32) -> Ink {
    over(if cell & 1 == 0 { 0xffff_ffff } else { 0xffd9_d9e0 }, new)
}
