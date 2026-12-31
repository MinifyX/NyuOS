// SPDX-License-Identifier: GPL-2.0-or-later
//! Das Fenster zum Bearbeiten: was offen ist und was Klicks und Tasten bewirken
use crate::{cover::Place, sheet::{Brush, Sheet, Tool}};
use alloc::{format, string::String, vec::Vec};
use blatt::{base::Acts, menu::Pressed, Base, Item, Menu};
use grafik::{Color, Rect, Surface, TextCache};

pub const COLORS: [Color; 6] = [0xd92d44, 0xe58a2b, 0xf2b705, 0x1f9d76, 0x2f8fe0, 0x1b1a1f];
pub const TOOLS: [Tool; 8] = [Tool::Arrow, Tool::Frame, Tool::Marker, Tool::Pen, Tool::Text, Tool::Number, Tool::Ruler, Tool::Dropper];
pub const COVERS: [(Tool, &str); 3] = [(Tool::Black, "für Geheimes"), (Tool::Pixels, ""), (Tool::Blur, "")];
/// Der Regler für die Dicke geht von 1 bis hierhin.
pub const WIDEST: i32 = 24;
const ZOOMS: [i32; 12] = [5, 10, 17, 25, 33, 50, 67, 80, 100, 150, 200, 300];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act {
    Minimize,
    Maximize,
    Close,
    New,
    History,
    Undo,
    Redo,
    Tool(Tool),
    Covers,
    Color(usize),
    Wide,
    Pin,
    SaveAs,
    Copy,
    Sheet,
    Zoom,
    Folder,
    /// Die leere Fläche der Liste, damit ein Klick dort nichts malt
    List,
    Past(usize),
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
    Copy,
    /// An derselben Stelle ablegen
    Save,
    SaveAs,
    Pin,
    Folder,
    /// Die Liste der letzten Aufnahmen ist aufgegangen.
    List,
    Open(usize),
    CopyText(String),
}
/// Eine frühere Aufnahme
pub struct Past {
    pub path: String,
    pub label: String,
    pub small: Option<Surface>,
}
#[derive(Clone, Copy, PartialEq)]
enum Drag {
    Draw,
    Wide,
}
pub struct State {
    pub base: Base<Act>,
    pub sheet: Option<Sheet>,
    pub name: String,
    pub folder: String,
    pub tool: Tool,
    /// Zuletzt gewählt zum Verdecken
    pub cover: Tool,
    pub color: Color,
    pub wide: i32,
    pub list: bool,
    pub past: Vec<Past>,
    pub scroll: i32,
    /// Was unten steht, bis es etwas Neues gibt
    pub note: Option<String>,
    pub jobs: Vec<Job>,
    /// So viele Punkte im Fenster sind hundert des Bilds. `None`: so groß wie möglich
    pub zoom: Option<i32>,
    /// Wo das Bild gerade liegt, in echten Punkten, und wie groß es ist
    pub origin: (i32, i32),
    pub percent: i32,
    /// So weit ist es verschoben, wenn es nicht ganz hineinpasst.
    pub moved: (i32, i32),
    pub place: Rect,
    /// Das verkleinerte Bild, damit nicht jedes Mal alles neu gerechnet wird
    pub shown: Option<(i32, Surface)>,
    pub seed: u64,
    saved: u32,
    drag: Option<Drag>,
    cache: TextCache,
}
impl Default for State {
    fn default() -> Self {
        State { base: Base::default(), sheet: None, name: String::new(), folder: String::new(), tool: Tool::Arrow, cover: Tool::Black, color: COLORS[0], wide: 5, list: false, past: Vec::new(), scroll: 0, note: None, jobs: Vec::new(),
            zoom: None, origin: (0, 0), percent: 100, moved: (0, 0), place: Rect::default(), shown: None, seed: 1, saved: 0, drag: None, cache: TextCache::new() }
    }
}
impl State {
    /// Zeigt ein anderes Bild. `folder` steht unten rechts, etwa „Bilder › Screenshots“.
    pub fn open(&mut self, image: Surface, name: &str, folder: &str) {
        self.sheet = Some(Sheet::new(image));
        (self.name, self.folder) = (name.into(), folder.into());
        (self.zoom, self.moved, self.shown, self.saved, self.note, self.drag) = (None, (0, 0), None, 0, None, None);
    }
    pub fn is_changed(&self) -> bool {
        self.sheet.as_ref().is_some_and(|sheet| sheet.version != self.saved)
    }
    pub fn set_saved(&mut self, note: &str) {
        self.saved = self.sheet.as_ref().map_or(0, |sheet| sheet.version);
        self.note = Some(note.into());
    }
    /// Text, der noch offen ist, gehört mit ins Bild, bevor es jemand kopiert oder speichert.
    pub fn settle(&mut self) {
        if let Some(sheet) = &mut self.sheet {
            sheet.typed(&mut self.cache);
        }
    }
    pub fn draw(&mut self, image: &mut Surface, cache: &mut TextCache) {
        crate::view::draw(self, image, cache);
    }
    pub fn next_tick(&self) -> u32 {
        if self.sheet.as_ref().is_some_and(|sheet| sheet.typing.is_some()) { self.base.next() } else { self.base.next().max(15) }
    }
    /// Echter Punkt im Fenster als Stelle im Bild
    fn spot(&self, x: i32, y: i32) -> Place {
        let to = |at: i32, from: i32| ((i64::from(at - from) * 256 + 128) * 100 / i64::from(self.percent.max(1))) as i32;
        (to(x, self.origin.0), to(y, self.origin.1))
    }
    fn brush(&self) -> Brush {
        Brush { tool: self.tool, color: self.color, wide: self.wide, unit: self.base.scale.percent() * 256 / self.percent.max(1), seed: self.seed ^ self.base.tick << 17 }
    }
    fn set_wide(&mut self, x: i32) {
        if let Some(area) = self.base.area_of(Act::Wide) {
            let at = self.base.scale.from(x) - area.left - 9;
            self.wide = (1 + (at * (WIDEST - 1) + (area.width() - 18) / 2).div_euclid((area.width() - 18).max(1))).clamp(1, WIDEST);
        }
    }

    pub fn press(&mut self, x: i32, y: i32) {
        let Some(act) = self.base.press(x, y) else { return };
        match act {
            Act::Sheet => {
                let (at, brush) = (self.spot(x, y), self.brush());
                let Some(sheet) = &mut self.sheet else { return };
                self.note = None;
                if sheet.typing.is_some() {
                    sheet.typed(&mut self.cache);
                    return;
                }
                match self.tool {
                    Tool::Text => {
                        sheet.type_at(brush, at);
                        self.base.blink = self.base.tick;
                    }
                    Tool::Dropper => if let Some(color) = sheet.color_at(at) {
                        let text = format!("#{color:06X}");
                        self.note = Some(format!("{text} kopiert"));
                        self.color = color;
                        self.jobs.push(Job::CopyText(text));
                    },
                    _ => {
                        sheet.begin(brush, at, &mut self.cache);
                        self.drag = Some(Drag::Draw);
                    }
                }
            }
            Act::Wide => {
                self.set_wide(x);
                self.drag = Some(Drag::Wide);
            }
            _ => {}
        }
    }
    pub fn release(&mut self, x: i32, y: i32) {
        if let Some(drag) = self.drag.take() {
            self.base.down = None;
            if let (Drag::Draw, Some(sheet)) = (drag, &mut self.sheet) {
                sheet.finish();
                if sheet.take_resized() {
                    self.refit();
                }
            }
            return;
        }
        if let Some(act) = self.base.release(x, y) {
            self.act(act);
        }
    }
    pub fn hover(&mut self, x: i32, y: i32) -> bool {
        match self.drag {
            Some(Drag::Draw) => {
                let at = self.spot(x, y);
                if let Some(sheet) = &mut self.sheet {
                    sheet.drag(at, &mut self.cache);
                }
                true
            }
            Some(Drag::Wide) => {
                self.set_wide(x);
                true
            }
            None => self.base.hover(x, y),
        }
    }
    fn refit(&mut self) {
        (self.zoom, self.moved, self.shown) = (None, (0, 0), None);
    }
    /// Mit Strg vergrößert das Rad, sonst schiebt es.
    pub fn wheel(&mut self, delta: i32, x: i32, y: i32, ctrl: bool, shift: bool) {
        if self.drag.is_some() {
            return;
        }
        if matches!(self.base.at(x, y), Some(Act::List | Act::Past(_))) {
            self.scroll = (self.scroll - delta * 70 / 120).max(0);
        } else if ctrl {
            let next = if delta > 0 { ZOOMS.iter().copied().find(|&zoom| zoom > self.percent) } else { ZOOMS.iter().rev().copied().find(|&zoom| zoom < self.percent) };
            let Some(next) = next else { return };
            let fit = self.fitting();
            let at = self.spot(x, y);
            self.zoom = Some(next).filter(|&next| next > fit);
            self.place_image();
            // Was unter der Maus liegt, bleibt dort.
            let to = |at: i32, mouse: i32, origin: i32| mouse - origin - (i64::from(at) * i64::from(self.percent) / 25_600) as i32;
            let by = (to(at.0, x, self.origin.0), to(at.1, y, self.origin.1));
            self.moved = (self.moved.0 + by.0, self.moved.1 + by.1);
        } else if shift {
            self.moved.0 += delta / 2;
        } else {
            self.moved.1 += delta / 2;
        }
    }
    /// So groß passt das ganze Bild hinein, höchstens in seiner echten Größe.
    pub fn fitting(&self) -> i32 {
        let (Some(sheet), area) = (&self.sheet, self.base.scale.rect(&self.place.grown(-14))) else { return 100 };
        let (width, height) = sheet.size();
        (area.width() * 100 / width.max(1)).min(area.height() * 100 / height.max(1)).clamp(5, 100)
    }
    /// Rechnet aus, wo das Bild liegt.
    pub fn place_image(&mut self) {
        let Some(size) = self.sheet.as_ref().map(Sheet::size) else { return };
        self.percent = self.zoom.unwrap_or_else(|| self.fitting());
        let area = self.base.scale.rect(&self.place.grown(-14));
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
    fn act(&mut self, act: Act) {
        if !matches!(act, Act::Color(_) | Act::Zoom | Act::Sheet | Act::List) {
            self.settle();
        }
        match act {
            Act::New => self.jobs.push(Job::New),
            Act::Pin => self.jobs.push(Job::Pin),
            Act::SaveAs => self.jobs.push(Job::SaveAs),
            Act::Copy => self.jobs.push(Job::Copy),
            Act::Folder => self.jobs.push(Job::Folder),
            Act::Past(at) => self.jobs.push(Job::Open(at)),
            Act::History => {
                (self.list, self.scroll) = (!self.list, 0);
                if self.list {
                    self.jobs.push(Job::List);
                }
            }
            Act::Undo | Act::Redo => if let Some(sheet) = &mut self.sheet {
                if act == Act::Undo { sheet.undo() } else { sheet.redo() }
                if sheet.take_resized() {
                    self.refit();
                }
            },
            Act::Tool(tool) => {
                self.tool = tool;
                if COVERS.iter().any(|one| one.0 == tool) {
                    self.cover = tool;
                }
            }
            Act::Covers => if let Some(area) = self.base.area_of(act) {
                let items = COVERS.iter().map(|&(tool, hint)| Item::new(tool.name(), hint, Act::Tool(tool)).checked(tool == self.tool).signed(tool.sign())).collect();
                self.base.menu = Some(Menu::new(area, items));
            },
            Act::Color(at) => {
                self.color = COLORS[at];
                if let Some(typing) = self.sheet.as_mut().and_then(|sheet| sheet.typing.as_mut()) {
                    typing.brush.color = COLORS[at];
                }
            }
            Act::Zoom => (self.zoom, self.moved) = (if self.percent == 100 { None } else { Some(100) }, (0, 0)),
            Act::Minimize | Act::Maximize | Act::Close | Act::Wide | Act::Sheet | Act::List => {}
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
        if let Some(typing) = self.sheet.as_mut().and_then(|sheet| sheet.typing.as_mut()) {
            self.base.blink = self.base.tick;
            match code {
                0xd => self.settle(),
                0x1b => self.sheet.iter_mut().for_each(|sheet| sheet.typing = None),
                _ => if !typing.entry.key(code, ctrl, shift) && ctrl {
                    self.settle();
                    return self.pressed(code, ctrl, shift, alt);
                },
            }
            return true;
        }
        let act = match (code, ctrl) {
            (0x1b, _) => {
                if self.drag.take().is_some() {
                    self.base.down = None;
                    self.sheet.iter_mut().for_each(Sheet::cancel);
                } else if self.list {
                    self.list = false;
                } else {
                    return false;
                }
                return true;
            }
            _ if self.drag.is_some() => return true,
            (0x5a, true) if !shift => Act::Undo,
            (0x5a | 0x59, true) => Act::Redo,
            (0x43, true) => Act::Copy,
            (0x4e, true) => Act::New,
            (0x53, true) if shift => Act::SaveAs,
            (0x53, true) => {
                self.jobs.push(Job::Save);
                return true;
            }
            (0x30 | 0x60, true) => Act::Zoom,
            _ => return false,
        };
        self.act(act);
        true
    }
    pub fn letter(&mut self, c: char) {
        if let Some(typing) = self.sheet.as_mut().and_then(|sheet| sheet.typing.as_mut()) {
            typing.entry.insert(c.encode_utf8(&mut [0; 4]));
            self.base.blink = self.base.tick;
        }
    }
}
