// SPDX-License-Identifier: GPL-2.0-or-later
//! Was ein Klick und eine Taste bewirken. Was nur das System kann, steht danach in `jobs`.
use crate::{board::{file_name, Board, Item, Kind, Place, Task}, date::{self, Day}, item::{Paper, Pictures}, picture::Picture, signs, surface::{fit, Sight, LEAST, MOST, TOOLS}, text::{Pen, TASK}, wheel::{Field, Wheel}, ICON, PAINTS};
use alloc::{format, string::String, vec, vec::Vec};
use blatt::{menu::Pressed, Acts, Base, Entry, Item as Line, Menu};
use grafik::{Rect, Surface, TextCache};

/// Eine Aufgabe in einer Liste auf einer Fläche
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub board: u16,
    pub id: u32,
    pub task: u16,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tool {
    Pick,
    Note,
    List,
    Pen,
    Picture,
    Area,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    Minimize,
    Maximize,
    Close,
    Nothing,
    Capture,
    Inbox,
    Today,
    Board(u16),
    NewBoard,
    /// Das Menü am Namen der Fläche und was darin steht
    Name,
    Rename,
    BoardColor(u8),
    SaveImage,
    ShowFolder,
    DeleteBoard,
    Undo,
    Search,
    SearchField,
    Tool(Tool),
    Smaller,
    Bigger,
    Fit,
    Map,
    Pane,
    Item(u32),
    /// Der Griff für eine Linie und die Ecke zum Größerziehen
    Grip(u32),
    Size(u32),
    Check(Spot),
    Row(Spot),
    Day(Spot),
    SetDay(i32),
    Add(u32),
    Color(u8),
    ToTasks,
    Open,
    Double,
    Delete,
    /// Einen Eintrag im Eingang ablegen, auf dieser Fläche, oder verwerfen
    File(u16),
    Into(u16),
    Drop(u16),
    Toast,
    Wheel,
    WheelToday,
    WheelClose,
    WheelEdit,
    Spin,
    Begin,
    Without,
    Field(u16),
    FieldDrop(u16),
    FieldAdd,
}
impl Acts for Act {
    const MINIMIZE: Self = Act::Minimize;
    const MAXIMIZE: Self = Act::Maximize;
    const CLOSE: Self = Act::Close;
}
/// Ohne Tag
const NEVER: i32 = i32::MIN;
pub enum Job {
    /// Das Feld zum Festhalten zeigen
    Capture,
    /// Nach einem Bild oder einer Datei fragen
    Choose,
    SaveImage,
    ShowFolder,
    /// Datei im Ordner der Flächen
    Open(String),
    Copy(String),
    Paste,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Page {
    Board(usize),
    Inbox,
    Today,
}
/// Worin gerade geschrieben wird
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    /// Zettel, Name einer Liste oder eines Bereichs, Unterschrift
    Item(u32),
    Task(Spot),
    /// Die neue Aufgabe am Ende einer Liste
    New(u32),
    Board,
    Search,
    Field(u16),
}
#[derive(Clone, Debug, PartialEq)]
pub enum Drag {
    None,
    /// Die Fläche selbst. Wo die Maus war und was links oben lag
    Pan((i32, i32), Sight),
    /// Elemente mit ihrer Stelle am Anfang, wo die Maus war und ob sie sich schon bewegt haben
    Move(Vec<(u32, Place)>, Place, bool),
    Size(u32, (i32, i32), Place),
    Link(u32, Place),
    Draw(Vec<Place>),
    Area(Place, Place),
    Text,
    Map,
}
#[derive(Clone)]
struct Snap {
    boards: Vec<Board>,
    inbox: Vec<String>,
    page: Page,
}
struct Toast {
    text: String,
    act: Option<(&'static str, Page)>,
    since: u64,
}
pub struct State {
    pub base: Base<Act>,
    pub boards: Vec<Board>,
    pub(crate) sights: Vec<Option<Sight>>,
    pub inbox: Vec<String>,
    pub page: Page,
    pub today: Day,
    pub pictures: Pictures,
    pub picked: Option<u32>,
    pub tool: Tool,
    pub(crate) drag: Drag,
    pub(crate) writing: Option<(Target, Pen)>,
    /// Dieses Element ist gerade erst entstanden. Bleibt es leer, verschwindet es spurlos.
    fresh: bool,
    pub wheel: Option<Wheel>,
    pub jobs: Vec<Job>,
    /// Etwas ist anders und gehört gespeichert.
    pub changed: bool,
    /// Zufall vom System
    pub random: fn() -> u32,
    past: Vec<Snap>,
    future: Vec<Snap>,
    toast: Option<Toast>,
    /// Wofür das offene Menü gilt
    spot: Option<Spot>,
    filing: usize,
    /// Fahrt zu einer anderen Lage
    glide: Option<(Sight, Sight, u64)>,
    /// Letzter Klick, für den zweiten
    last: Option<(Act, u64, (i32, i32))>,
    pub(crate) pane: Rect,
    /// Feld der Übersicht, was sie zeigt, wie klein und wie verschoben
    pub(crate) map: (Rect, Rect, i64, (i32, i32)),
    pub(crate) scroll: i32,
    /// Wie weit die Flächen links hochgeschoben sind
    pub(crate) shelf: i32,
    pub(crate) most: i32,
}
const DOUBLE: u64 = 500;
const GLIDE: u64 = 420;
const PAST: usize = 60;

impl State {
    pub fn new(boards: Vec<Board>, inbox: Vec<String>, today: Day, random: fn() -> u32) -> State {
        let mut state = State { base: Base::default(), boards: vec![], sights: vec![], inbox: vec![], page: Page::Board(0), today, pictures: Pictures::new(), picked: None, tool: Tool::Pick, drag: Drag::None,
            writing: None, fresh: false, wheel: None, jobs: vec![], changed: false, random, past: vec![], future: vec![], toast: None, spot: None, filing: 0, glide: None, last: None, pane: Rect::sized(0, 0, 1000, 700),
            map: (Rect::default(), Rect::default(), 1, (0, 0)), scroll: 0, shelf: 0, most: 0 };
        state.load(boards, inbox);
        state
    }
    /// Nimmt, was auf dem Datenträger steht, auch wenn es sich dort geändert hat. Was offen war, bleibt offen.
    pub fn load(&mut self, mut boards: Vec<Board>, inbox: Vec<String>) {
        if boards.is_empty() {
            let mut first = Board::new("Meine Ideen", ICON);
            first.file = "Meine Ideen".into();
            boards.push(first);
        }
        boards.sort_by(|a, b| (a.order, &a.name).cmp(&(b.order, &b.name)));
        let open = self.board().map(|at| self.boards[at].file.clone());
        let old: Vec<(String, Option<Sight>)> = self.boards.iter().zip(&self.sights).map(|(board, sight)| (board.file.clone(), *sight)).collect();
        self.sights = boards.iter().map(|board| old.iter().find(|one| one.0 == board.file).and_then(|one| one.1)).collect();
        (self.boards, self.inbox) = (boards, inbox);
        if let Some(file) = open {
            self.page = Page::Board(self.boards.iter().position(|board| board.file == file).unwrap_or(0));
        }
        self.picked = self.picked.filter(|&id| self.board().is_some_and(|at| self.boards[at].find(id).is_some()));
        // Alles davor gehörte zu einem anderen Stand.
        (self.wheel, self.drag, self.spot) = (None, Drag::None, None);
        self.past.clear();
        self.future.clear();
    }
    /// Ob gerade etwas geschieht, bei dem sich nichts unter der Hand ändern darf
    pub fn is_busy(&self) -> bool {
        self.writing.is_some() || self.drag != Drag::None || self.wheel.is_some() || self.base.menu.is_some()
    }
    pub fn is_dragging(&self) -> bool {
        self.drag != Drag::None
    }
    /// Name der Datei der offenen Fläche
    pub fn open_file(&self) -> String {
        self.board().map_or(String::new(), |at| self.boards[at].file.clone())
    }
    pub fn done(&mut self, text: &str) {
        self.say(text.into(), None);
    }
    pub(crate) fn board(&self) -> Option<usize> {
        match self.page {
            Page::Board(at) if at < self.boards.len() => Some(at),
            _ => None,
        }
    }
    pub(crate) fn sight(&self) -> Sight {
        self.board().and_then(|at| self.sights[at]).unwrap_or(Sight { x: 0, y: 0, zoom: 100 })
    }
    fn look(&mut self, sight: Sight) {
        if let Some(at) = self.board() {
            self.sights[at] = Some(sight);
        }
    }
    fn glide_to(&mut self, to: Sight) {
        self.glide = Some((self.sight(), to, self.base.tick));
    }
    pub(crate) fn paper(&self, at: usize) -> Paper<'_> {
        Paper { board: at as u16, today: self.today, pictures: &self.pictures, writing: self.writing.as_ref().map(|one| (one.0, &one.1)), picked: self.picked, still: false }
    }
    /// Die offene Fläche als Bild
    pub fn image(&self, cache: &mut TextCache) -> Option<Surface> {
        let at = self.board()?;
        crate::surface::image(&self.boards[at], &Paper { writing: None, picked: None, still: true, ..self.paper(at) }, cache)
    }
    /// Bilder, die jemand sehen will und die noch keiner gelesen hat
    pub fn missing(&self) -> Vec<String> {
        let Some(at) = self.board() else { return vec![] };
        self.boards[at].items.iter().filter_map(|item| match &item.kind {
            Kind::Picture(_, file) if !self.pictures.contains_key(file) => Some(file.clone()),
            _ => None,
        }).collect()
    }
    /// Wonach gesucht wird
    pub(crate) fn wanted(&self) -> Option<String> {
        self.writing.as_ref().filter(|one| one.0 == Target::Search && !one.1.text().trim().is_empty()).map(|one| one.1.text().trim().to_lowercase())
    }
    fn say(&mut self, text: String, act: Option<(&'static str, Page)>) {
        self.toast = Some(Toast { text, act, since: self.base.tick });
    }
    pub(crate) fn toast(&self) -> Option<(&str, Option<&'static str>)> {
        let toast = self.toast.as_ref()?;
        (self.base.tick < toast.since + if toast.act.is_some() { 6000 } else { 2400 }).then(|| (toast.text.as_str(), toast.act.map(|act| act.0)))
    }

    // Ändern und zurück
    fn snap(&self) -> Snap {
        Snap { boards: self.boards.clone(), inbox: self.inbox.clone(), page: self.page }
    }
    /// Vor jeder Änderung
    fn remember(&mut self) {
        self.past.push(self.snap());
        if self.past.len() > PAST {
            self.past.remove(0);
        }
        self.future.clear();
        self.changed = true;
    }
    fn restore(&mut self, snap: Snap) {
        let old: Vec<(String, Option<Sight>)> = self.boards.iter().zip(&self.sights).map(|(board, sight)| (board.file.clone(), *sight)).collect();
        self.sights = snap.boards.iter().map(|board| old.iter().find(|one| one.0 == board.file).and_then(|one| one.1)).collect();
        (self.boards, self.inbox) = (snap.boards, snap.inbox);
        // Man bleibt, wo man ist, außer die Fläche gibt es gerade nicht.
        if self.page != Page::Inbox && self.page != Page::Today {
            self.page = snap.page;
        }
        (self.picked, self.changed) = (None, true);
    }
    pub fn undo(&mut self) {
        self.finish();
        match self.past.pop() {
            Some(snap) => {
                self.future.push(self.snap());
                self.restore(snap);
            }
            None => self.say("Nichts zum Zurücknehmen".into(), None),
        }
    }
    pub fn redo(&mut self) {
        self.finish();
        if let Some(snap) = self.future.pop() {
            self.past.push(self.snap());
            self.restore(snap);
        }
    }
    fn picked_mut(&mut self) -> Option<&mut Item> {
        let (at, id) = (self.board()?, self.picked?);
        self.boards[at].find_mut(id)
    }
    pub(crate) fn task(&self, spot: Spot) -> Option<&Task> {
        match &self.boards.get(spot.board as usize)?.find(spot.id)?.kind {
            Kind::List(_, tasks) => tasks.get(spot.task as usize),
            _ => None,
        }
    }
    fn task_mut(&mut self, spot: Spot) -> Option<&mut Task> {
        match &mut self.boards.get_mut(spot.board as usize)?.find_mut(spot.id)?.kind {
            Kind::List(_, tasks) => tasks.get_mut(spot.task as usize),
            _ => None,
        }
    }
    /// Alle Aufgaben auf allen Flächen
    pub(crate) fn tasks(&self) -> Vec<Spot> {
        let mut out = vec![];
        for (board, one) in self.boards.iter().enumerate() {
            for item in &one.items {
                if let Kind::List(_, tasks) = &item.kind {
                    out.extend((0..tasks.len()).map(|task| Spot { board: board as u16, id: item.id, task: task as u16 }));
                }
            }
        }
        out
    }
    /// Heute dran und noch offen
    pub(crate) fn due(&self) -> usize {
        self.tasks().into_iter().filter_map(|spot| self.task(spot)).filter(|task| !task.done && task.day.is_some_and(|day| day <= self.today)).count()
    }
    fn add(&mut self, item: Item) -> Option<u32> {
        let at = self.board()?;
        self.remember();
        let id = self.boards[at].add(item);
        self.picked = Some(id);
        Some(id)
    }
    fn note(&mut self, x: i32, y: i32, wide: i32, text: &str) -> Option<u32> {
        self.add(Item { id: 0, x, y, wide, high: 0, color: PAINTS[0], kind: Kind::Note(text.into()) })
    }
    /// Mitte dessen, was man gerade sieht
    fn middle(&self) -> Place {
        let (sight, scale) = (self.sight(), self.base.scale);
        sight.world(scale, scale.to(self.pane.width() / 2), scale.to(self.pane.height() / 2))
    }
    /// Eine Datei, die schon im Ordner liegt, kommt auf die Fläche.
    pub fn put_file(&mut self, name: &str, file: &str, size: u64, picture: Option<Picture>) {
        self.finish();
        if self.board().is_none() {
            self.page = Page::Board(0);
        }
        let (x, y) = self.middle();
        // Mehrere auf einmal liegen etwas versetzt.
        let step = self.board().map_or(0, |at| self.boards[at].items.len() as i32 % 8 * 22);
        let item = match picture {
            Some(picture) => {
                let (wide, high) = picture.size();
                let shown = 300.min(wide.max(120));
                self.pictures.insert(file.into(), Some(picture));
                let title = name.rsplit_once('.').map_or(name, |parts| parts.0);
                Item { id: 0, x: x - 156 + step, y: y - 120 + step, wide: shown + 12, high: (i64::from(shown) * i64::from(high) / i64::from(wide.max(1))).clamp(24, 900) as i32, color: PAINTS[1], kind: Kind::Picture(title.into(), file.into()) }
            }
            None => Item { id: 0, x: x - 130 + step, y: y - 34 + step, wide: 260, high: 0, color: PAINTS[1], kind: Kind::File(name.into(), file.into(), size) },
        };
        self.add(item);
    }
    fn delete(&mut self) {
        if let (Some(at), Some(id)) = (self.board(), self.picked) {
            self.remember();
            self.boards[at].remove(id);
            self.picked = None;
        }
    }
    fn go(&mut self, page: Page) {
        self.finish();
        (self.page, self.picked, self.scroll, self.tool, self.glide) = (page, None, 0, Tool::Pick, None);
    }
    /// Zeigt ein Element in der Mitte.
    fn show(&mut self, board: usize, id: u32) {
        self.page = Page::Board(board);
        let Some(area) = self.boards[board].find(id).map(|item| item.area(self.today, None)) else { return };
        let zoom = self.sight().zoom.max(80);
        let half = |room: i32| i64::from(room) * 12_800 / i64::from(zoom);
        let to = Sight { x: i64::from(area.left + area.right) * 128 - half(self.pane.width()), y: i64::from(area.top + area.bottom) * 128 - half(self.pane.height()), zoom };
        self.glide_to(to);
        self.picked = Some(id);
    }

    // Schreiben
    fn write(&mut self, target: Target, text: &str, all: bool) {
        let mut pen = Pen::new(text);
        if all {
            pen.entry.all();
        }
        self.writing = Some((target, pen));
        self.base.blink = self.base.tick;
    }
    fn edit(&mut self, id: u32) {
        let Some(item) = self.board().and_then(|at| self.boards[at].find(id)) else { return };
        let text = match &item.kind {
            Kind::Note(text) | Kind::List(text, _) | Kind::Area(text) | Kind::Picture(text, _) | Kind::File(text, ..) => text.clone(),
            Kind::Drawing(_) => return,
        };
        self.picked = Some(id);
        self.write(Target::Item(id), &text, false);
    }
    /// Übernimmt, was geschrieben ist.
    pub fn finish(&mut self) {
        let Some((target, pen)) = self.writing.take() else { return };
        let (fresh, text) = (core::mem::take(&mut self.fresh), pen.text());
        let one: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
        match target {
            Target::Item(id) => {
                let Some(at) = self.board() else { return };
                let Some(item) = self.boards[at].find(id) else { return };
                let is_note = matches!(item.kind, Kind::Note(_));
                if is_note && text.trim().is_empty() {
                    if fresh {
                        // Als wäre nichts gewesen
                        if let Some(snap) = self.past.pop() {
                            self.restore(snap);
                        }
                    } else {
                        self.remember();
                        self.boards[at].remove(id);
                    }
                    self.picked = None;
                    return;
                }
                let new = if is_note { String::from(text.trim_end()) } else { one };
                let old = match &item.kind {
                    Kind::Note(old) | Kind::List(old, _) | Kind::Area(old) | Kind::Picture(old, _) | Kind::File(old, ..) => old.clone(),
                    Kind::Drawing(_) => return,
                };
                if new == old {
                    return;
                }
                if !fresh {
                    self.remember();
                }
                self.changed = true;
                if let Some(Kind::Note(text) | Kind::List(text, _) | Kind::Area(text) | Kind::Picture(text, _) | Kind::File(text, ..)) = self.boards[at].find_mut(id).map(|item| &mut item.kind) {
                    *text = new;
                }
            }
            Target::Task(spot) => {
                let Some(task) = self.task(spot).cloned() else { return };
                let new = self.said(&one, task.done, task.day);
                if new == task {
                    return;
                }
                self.remember();
                if new.text.is_empty() {
                    if let Some(Kind::List(_, tasks)) = self.boards[spot.board as usize].find_mut(spot.id).map(|item| &mut item.kind) {
                        tasks.remove(spot.task as usize);
                    }
                } else if let Some(task) = self.task_mut(spot) {
                    *task = new;
                }
            }
            Target::New(id) => {
                let task = self.said(&one, false, None);
                let Some(at) = self.board().filter(|_| !task.text.is_empty()) else { return };
                self.remember();
                if let Some(Kind::List(_, tasks)) = self.boards[at].find_mut(id).map(|item| &mut item.kind) {
                    tasks.push(task);
                }
            }
            Target::Board => {
                let Some(at) = self.board().filter(|&at| !one.is_empty() && self.boards[at].name != one) else { return };
                self.remember();
                let file = file_name(&one, |name| self.boards.iter().enumerate().any(|(other, board)| other != at && board.file.eq_ignore_ascii_case(name)) || name.eq_ignore_ascii_case("Eingang"));
                (self.boards[at].name, self.boards[at].file) = (one, file);
            }
            Target::Field(at) => if let Some(field) = self.wheel.as_mut().and_then(|wheel| wheel.fields.get_mut(at as usize)) {
                if field.text != one {
                    // Dann ist es nicht mehr diese Aufgabe.
                    *field = Field { text: one, task: None, from: String::new() };
                }
            },
            Target::Search => {}
        }
    }
    /// „Farbe kaufen @morgen“ bekommt gleich seinen Tag.
    fn said(&self, text: &str, done: bool, day: Option<Day>) -> Task {
        match text.rsplit_once('@').and_then(|(text, day)| Some((text.trim_end(), date::said(day.trim(), self.today)?))) {
            Some((text, day)) => Task { text: text.into(), done, day: Some(day) },
            None => Task { text: text.into(), done, day },
        }
    }
    /// Zettel und Text dürfen mehrere Zeilen haben.
    fn has_lines(&self) -> bool {
        matches!(self.writing, Some((Target::Item(id), _)) if self.board().and_then(|at| self.boards[at].find(id)).is_some_and(|item| matches!(item.kind, Kind::Note(_))))
    }
    pub fn letter(&mut self, c: char) {
        if let Some((_, pen)) = &mut self.writing {
            pen.put(c.encode_utf8(&mut [0; 4]), false);
            self.base.blink = self.base.tick;
        }
    }
    pub fn paste(&mut self, text: &str) {
        let lines = self.has_lines();
        if let Some((_, pen)) = &mut self.writing {
            pen.put(text.trim_end_matches(['\r', '\n']), lines);
            self.base.blink = self.base.tick;
        } else if !text.trim().is_empty() {
            let text = text.replace("\r\n", "\n");
            match self.page {
                Page::Board(_) => {
                    let (x, y) = self.middle();
                    self.note(x - 120, y - 40, 240, text.trim());
                }
                _ => {
                    self.remember();
                    self.inbox.insert(0, text.trim().into());
                }
            }
        }
    }
    /// Umbruch und Aussehen dessen, worin gerade geschrieben wird, und wo es auf der Fläche steht
    fn pen_place(&self) -> Option<(Place, i32, crate::text::Look)> {
        let (target, pen) = self.writing.as_ref()?;
        let find = |id: u32| self.board().and_then(|at| self.boards[at].find(id));
        match *target {
            Target::Item(id) => {
                let item = find(id)?;
                let ((x, y), wide, look) = item.text_place();
                Some(((item.x + x, item.y + y), wide, look))
            }
            Target::Task(Spot { id, task, .. }) => {
                let item = find(id)?;
                let (top, _, wide) = *item.rows(self.today, Some((*target, pen))).get(task as usize)?;
                Some(((item.x + 46, item.y + top + 7), wide, TASK))
            }
            Target::New(id) => {
                let item = find(id)?;
                let (top, _, wide) = *item.rows(self.today, Some((*target, pen))).last()?;
                Some(((item.x + 46, item.y + top + 7), wide, TASK))
            }
            _ => None,
        }
    }

    // Klicks
    pub fn press(&mut self, x: i32, y: i32, _shift: bool) {
        let act = self.base.press(x, y);
        let Some(act) = act else {
            self.finish();
            return;
        };
        let now = self.base.tick;
        let twice = self.last.take().is_some_and(|(last, since, at)| last == act && now < since + DOUBLE && (at.0 - x).abs() + (at.1 - y).abs() < 8);
        if !twice {
            self.last = Some((act, now, (x, y)));
        }
        let world = self.world(x, y);
        // Ein Klick in den Text, in dem man gerade schreibt, setzt nur die Schreibstelle.
        let own = matches!((&self.writing, act), (Some((Target::Item(id), _)), Act::Item(it)) if *id == it) || matches!((&self.writing, act), (Some((Target::Task(spot), _)), Act::Row(it)) if *spot == it)
            || matches!((&self.writing, act), (Some((Target::New(id), _)), Act::Add(it)) if *id == it);
        if own {
            if let (Some((from, wide, look)), Some((_, pen))) = (self.pen_place(), &mut self.writing) {
                let at = pen.at(look, wide, (world.0 - from.0, world.1 - from.1));
                pen.entry.go(at, false);
                self.drag = Drag::Text;
                self.base.blink = now;
            }
            return;
        }
        match act {
            Act::Rename if self.field(Target::Board).is_some() => {
                self.drag = Drag::Text;
                return self.field_go(act, x, false);
            }
            Act::SearchField | Act::Field(_) => {
                self.field_press(act, x);
                return;
            }
            // Sonst ginge das Suchen beim Verschieben zu.
            Act::Pane | Act::Map | Act::Smaller | Act::Bigger | Act::Fit if self.wanted().is_some() => {}
            _ => self.finish(),
        }
        match (act, self.tool) {
            (Act::Pane, Tool::Pick) => {
                self.picked = None;
                if twice {
                    self.fresh = self.note(world.0 - 20, world.1 - 20, 220, "").inspect(|&id| self.write(Target::Item(id), "", false)).is_some();
                } else {
                    (self.drag, self.glide) = (Drag::Pan((x, y), self.sight()), None);
                }
            }
            (Act::Pane, Tool::Note) => {
                self.tool = Tool::Pick;
                self.fresh = self.note(world.0 - 20, world.1 - 20, 220, "").inspect(|&id| self.write(Target::Item(id), "", false)).is_some();
            }
            (Act::Pane, Tool::List) => {
                self.tool = Tool::Pick;
                let item = Item { id: 0, x: world.0 - 20, y: world.1 - 20, wide: 290, high: 0, color: PAINTS[1], kind: Kind::List("Neue Liste".into(), vec![]) };
                if let Some(id) = self.add(item) {
                    self.write(Target::Item(id), "Neue Liste", true);
                }
            }
            (Act::Pane, Tool::Pen) => self.drag = Drag::Draw(vec![world]),
            (Act::Pane, Tool::Area) => self.drag = Drag::Area(world, world),
            (Act::Item(id) | Act::Row(Spot { id, .. }) | Act::Check(Spot { id, .. }), _) if self.board().is_some() => {
                let Some(at) = self.board() else { return };
                self.picked = Some(id);
                match act {
                    Act::Check(_) => return,
                    Act::Row(spot) if twice => {
                        let text = self.task(spot).map_or(String::new(), |task| task.text.clone());
                        return self.write(Target::Task(spot), &text, false);
                    }
                    Act::Item(_) if twice => {
                        return match self.boards[at].find(id).map(|item| &item.kind) {
                            // Ein Bild oder eine Datei geht auf, die Unterschrift ändert ein Klick darauf.
                            Some(Kind::Picture(_, file) | Kind::File(_, file, _)) if !self.on_text(id, world) => self.jobs.push(Job::Open(file.clone())),
                            // Auch in einem Bereich legt er einen Zettel hin. Den Namen ändert er nur auf dem Namen.
                            Some(Kind::Area(_)) if !self.on_text(id, world) => {
                                self.fresh = self.note(world.0 - 20, world.1 - 20, 220, "").inspect(|&id| self.write(Target::Item(id), "", false)).is_some();
                            }
                            _ => self.edit(id),
                        };
                    }
                    _ => {}
                }
                let board = &self.boards[at];
                let Some(item) = board.find(id) else { return };
                let area = item.area(self.today, None);
                let inside = |other: &Item| {
                    let other = other.area(self.today, None);
                    other.left >= area.left && other.top >= area.top && other.right <= area.right + 20 && other.bottom <= area.bottom + 20
                };
                let moved = board.items.iter().filter(|other| other.id == id || matches!(item.kind, Kind::Area(_)) && inside(other)).map(|item| (item.id, (item.x, item.y))).collect();
                self.drag = Drag::Move(moved, world, false);
            }
            (Act::Size(id), _) => if let Some(item) = self.board().and_then(|at| self.boards[at].find(id)) {
                let size = (item.wide, item.high);
                self.remember();
                self.drag = Drag::Size(id, size, world);
            },
            (Act::Grip(id), _) => self.drag = Drag::Link(id, world),
            (Act::Map, _) => {
                self.drag = Drag::Map;
                self.to_map(x, y);
            }
            _ => {}
        }
    }
    fn on_text(&self, id: u32, world: Place) -> bool {
        self.board().and_then(|at| self.boards[at].find(id)).is_some_and(|item| {
            let ((_, top), _, look) = item.text_place();
            (item.y + top - 4..item.y + top + look.high + 4).contains(&world.1)
        })
    }
    fn field_press(&mut self, act: Act, x: i32) {
        let target = if let Act::Field(at) = act { Target::Field(at) } else { Target::Search };
        if self.writing.as_ref().is_none_or(|one| one.0 != target) {
            self.finish();
            let text = if let Target::Field(at) = target { self.wheel.as_ref().and_then(|wheel| wheel.fields.get(at as usize)).map_or(String::new(), |field| field.text.clone()) } else { String::new() };
            self.write(target, &text, false);
        }
        self.drag = Drag::Text;
        self.field_go(act, x, false);
    }
    fn field_go(&mut self, act: Act, x: i32, extend: bool) {
        if let (Some(area), Some((_, pen))) = (self.base.area_of(act), &mut self.writing) {
            let at = pen.entry.at(&area, &crate::view::FIELD, self.base.scale.from(x));
            pen.entry.go(at, extend);
        }
        self.base.blink = self.base.tick;
    }
    fn world(&self, x: i32, y: i32) -> Place {
        let scale = self.base.scale;
        self.sight().world(scale, x - scale.to(self.pane.left), y - scale.to(self.pane.top))
    }
    /// Ein Klick in die Übersicht schiebt diese Stelle in die Mitte.
    fn to_map(&mut self, x: i32, y: i32) {
        let (field, all, part, shift) = self.map;
        let (x, y, sight) = (self.base.scale.from(x), self.base.scale.from(y), self.sight());
        let to = |at: i32, from: i32, start: i32, room: i32| (i64::from(start) + i64::from(at - from) * 1000 / part) * 256 - i64::from(room) * 12_800 / i64::from(sight.zoom);
        self.look(Sight { x: to(x, field.left + shift.0, all.left, self.pane.width()), y: to(y, field.top + shift.1, all.top, self.pane.height()), ..sight });
    }
    pub fn hover(&mut self, x: i32, y: i32) -> bool {
        let world = self.world(x, y);
        let today = self.today;
        let at = self.board();
        match &mut self.drag {
            Drag::None => return self.base.hover(x, y),
            Drag::Pan(from, sight) => {
                let (from, sight) = (*from, *sight);
                let percent = i64::from(sight.scale(self.base.scale).percent());
                let to = |start: i64, by: i32| start - i64::from(by) * 25_600 / percent;
                self.look(Sight { x: to(sight.x, x - from.0), y: to(sight.y, y - from.1), ..sight });
            }
            Drag::Move(all, from, moved) => {
                let (dx, dy) = (world.0 - from.0, world.1 - from.1);
                if !*moved && dx.abs() + dy.abs() < 4 {
                    return false;
                }
                let (first, all) = (!core::mem::replace(moved, true), all.clone());
                if first {
                    self.remember();
                }
                let Some(board) = at.map(|at| &mut self.boards[at]) else { return false };
                for (id, start) in &all {
                    if let Some(item) = board.find_mut(*id) {
                        (item.x, item.y) = (start.0 + dx, start.1 + dy);
                    }
                }
                // Was man anfasst, liegt danach oben.
                if let Some(at) = self.picked.filter(|_| first).and_then(|id| board.items.iter().position(|item| item.id == id)) {
                    let item = board.items.remove(at);
                    board.items.push(item);
                }
            }
            Drag::Size(id, size, from) => {
                let (id, size, by) = (*id, *size, (world.0 - from.0, world.1 - from.1));
                if let Some(item) = at.and_then(|at| self.boards[at].find_mut(id)) {
                    match &mut item.kind {
                        Kind::Picture(..) => {
                            let wide = (size.0 + by.0).clamp(80, 2400);
                            item.high = (i64::from(size.1) * i64::from(wide - 12) / i64::from((size.0 - 12).max(1))).max(16) as i32;
                            item.wide = wide;
                        }
                        Kind::Drawing(_) => {}
                        Kind::Area(_) => (item.wide, item.high) = ((size.0 + by.0).max(80), (size.1 + by.1).max(60)),
                        _ => item.wide = (size.0 + by.0).clamp(120, 1200),
                    }
                }
            }
            Drag::Link(_, to) | Drag::Area(_, to) => *to = world,
            Drag::Draw(points) => if points.last().is_none_or(|last| (last.0 - world.0).abs() + (last.1 - world.1).abs() >= 2) && points.len() < 4000 {
                points.push(world);
            },
            Drag::Map => self.to_map(x, y),
            Drag::Text => match self.writing.as_ref().map(|one| one.0) {
                Some(Target::Search) => self.field_go(Act::SearchField, x, true),
                Some(Target::Board) => self.field_go(Act::Rename, x, true),
                Some(Target::Field(at)) => self.field_go(Act::Field(at), x, true),
                _ => if let (Some((from, wide, look)), Some((_, pen))) = (self.pen_place(), &mut self.writing) {
                    let at = pen.at(look, wide, (world.0 - from.0, world.1 - from.1));
                    pen.entry.go(at, true);
                },
            },
        }
        _ = today;
        true
    }
    pub fn release(&mut self, x: i32, y: i32) {
        let world = self.world(x, y);
        let act = self.base.release(x, y);
        match core::mem::replace(&mut self.drag, Drag::None) {
            Drag::Link(id, _) => return self.connect(id, world),
            Drag::Draw(points) => return self.drawn(points),
            Drag::Area(from, to) => {
                self.tool = Tool::Pick;
                let (wide, high) = ((to.0 - from.0).abs(), (to.1 - from.1).abs());
                if wide > 60 && high > 50 {
                    let item = Item { id: 0, x: from.0.min(to.0), y: from.1.min(to.1), wide, high, color: ICON, kind: Kind::Area("Neuer Bereich".into()) };
                    if let Some(id) = self.add(item) {
                        self.write(Target::Item(id), "Neuer Bereich", true);
                    }
                }
                return;
            }
            Drag::Move(_, _, true) | Drag::Size(..) => {
                self.changed = true;
                return;
            }
            Drag::Pan(..) | Drag::Map | Drag::Text | Drag::Move(..) => return,
            Drag::None => {}
        }
        if let Some(act) = act {
            self.act(act);
        }
    }
    /// Eine Linie endet auf einem anderen Element oder im Leeren, dort entsteht ein neuer Zettel.
    fn connect(&mut self, id: u32, to: Place) {
        let Some(at) = self.board() else { return };
        let hit = self.boards[at].items.iter().rev().filter(|item| item.id != id && !matches!(item.kind, Kind::Area(_))).find(|item| item.area(self.today, None).grown(12).contains(to.0, to.1)).map(|item| item.id);
        if let Some(other) = hit {
            self.remember();
            self.boards[at].join(id, other);
            return;
        }
        let Some(from) = self.boards[at].find(id) else { return };
        // Wer den Griff nur anklickt, will noch keinen Zettel.
        if from.area(self.today, None).grown(24).contains(to.0, to.1) {
            return;
        }
        let color = if matches!(from.kind, Kind::Note(_)) { from.color } else { PAINTS[0] };
        if let Some(new) = self.note(to.0, to.1 - 24, 220, "") {
            self.boards[at].join(id, new);
            if let Some(item) = self.boards[at].find_mut(new) {
                item.color = color;
            }
            self.write(Target::Item(new), "", false);
            self.fresh = true;
        }
    }
    fn drawn(&mut self, points: Vec<Place>) {
        let around = |value: fn(&Place) -> i32| (points.iter().map(value).min().unwrap_or(0), points.iter().map(value).max().unwrap_or(0));
        let ((left, right), (top, bottom)) = (around(|point| point.0), around(|point| point.1));
        let area = Rect::new(left, top, right, bottom);
        let Some(at) = self.board() else { return };
        self.remember();
        // Was dicht beieinander gezeichnet ist, gehört zu einer Zeichnung.
        let last = self.boards[at].items.last_mut().filter(|item| matches!(item.kind, Kind::Drawing(_)) && !Rect::sized(item.x, item.y, item.wide, item.high).grown(60).meet(&area.grown(1)).is_empty());
        match last {
            Some(item) => {
                let all = Rect::sized(item.x, item.y, item.wide, item.high).join(&Rect { right: right + 1, bottom: bottom + 1, ..area });
                let by = (item.x - all.left, item.y - all.top);
                if let Kind::Drawing(lines) = &mut item.kind {
                    lines.iter_mut().flatten().for_each(|point| *point = (point.0 + by.0, point.1 + by.1));
                    lines.push(points.iter().map(|point| (point.0 - all.left, point.1 - all.top)).collect());
                }
                (item.x, item.y, item.wide, item.high) = (all.left, all.top, all.width().max(8), all.height().max(8));
            }
            None => {
                let lines = vec![points.iter().map(|point| (point.0 - left, point.1 - top)).collect()];
                self.boards[at].add(Item { id: 0, x: left, y: top, wide: (right - left).max(8), high: (bottom - top).max(8), color: ICON, kind: Kind::Drawing(lines) });
            }
        }
        self.picked = None;
    }
    pub fn act(&mut self, act: Act) {
        match act {
            Act::Capture => self.jobs.push(Job::Capture),
            Act::Inbox => self.go(Page::Inbox),
            Act::Today => self.go(Page::Today),
            Act::Board(at) => self.go(Page::Board(at as usize)),
            Act::NewBoard => {
                self.finish();
                self.remember();
                let name = "Neue Fläche";
                let file = file_name(name, |name| self.boards.iter().any(|board| board.file.eq_ignore_ascii_case(name)));
                let order = self.boards.iter().map(|board| board.order).filter(|&order| order < i32::MAX).max().unwrap_or(0) + 1;
                let colors = [ICON, 0x8a5ce6, 0xe58a2b, 0x3f9b63, 0xd9566b, 0x3f7fd0];
                self.boards.push(Board { file, order, ..Board::new(name, colors[self.boards.len() % colors.len()]) });
                self.sights.push(None);
                self.go(Page::Board(self.boards.len() - 1));
                self.write(Target::Board, name, true);
            }
            Act::Name => if let (Some(at), Some(from)) = (self.board(), self.base.area_of(Act::Name)) {
                let mut items = vec![Line::new("Umbenennen", "", Act::Rename).signed(signs::PENCIL), Line::new("Als Bild speichern …", "", Act::SaveImage).signed(signs::PICTURE), Line::new("Ordner öffnen", "", Act::ShowFolder).signed(signs::FOLDER)];
                if self.boards.len() > 1 {
                    items.extend([Line::line(), Line::new("Fläche löschen", "", Act::DeleteBoard).signed(signs::TRASH)]);
                }
                _ = at;
                self.base.menu = Some(Menu::new(from, items));
            },
            Act::Rename => if let Some(at) = self.board() {
                let name = self.boards[at].name.clone();
                self.write(Target::Board, &name, true);
            },
            Act::BoardColor(at) => if let Some(board) = self.board() {
                self.remember();
                self.boards[board].color = PAINTS[at as usize % PAINTS.len()];
            },
            Act::SaveImage => self.jobs.push(Job::SaveImage),
            Act::ShowFolder => self.jobs.push(Job::ShowFolder),
            Act::DeleteBoard => if let Some(at) = self.board().filter(|_| self.boards.len() > 1) {
                self.remember();
                let old = self.boards.remove(at);
                self.sights.remove(at);
                self.go(Page::Board(at.min(self.boards.len() - 1)));
                self.say(format!("„{}“ ist gelöscht. Strg+Z holt sie zurück.", old.name), None);
            },
            Act::Undo => self.undo(),
            Act::Search => {
                if self.board().is_none() {
                    self.go(Page::Board(0));
                }
                self.write(Target::Search, "", false);
            }
            Act::Tool(Tool::Picture) => self.jobs.push(Job::Choose),
            Act::Tool(tool) => (self.tool, self.picked) = (tool, None),
            Act::Smaller => self.zoom(100, 120, None),
            Act::Bigger => self.zoom(120, 100, None),
            Act::Fit => self.fit(),
            Act::Check(spot) => {
                self.remember();
                if let Some(task) = self.task_mut(spot) {
                    task.done = !task.done;
                }
            }
            // Auf „Heute“: dorthin, wo sie liegt
            Act::Row(spot) => if self.board().is_none() {
                self.go(Page::Board(spot.board as usize));
                self.show(spot.board as usize, spot.id);
            },
            Act::Day(spot) => if let Some(from) = self.base.area_of(act) {
                let now = self.task(spot).and_then(|task| task.day);
                let mut items: Vec<Line<Act>> = (0..7).map(|away| self.today + away).map(|day| Line::new(&date::name(day, self.today), &short(day), Act::SetDay(day)).checked(now == Some(day))).collect();
                items.push(Line::new("In einer Woche", &short(self.today + 7), Act::SetDay(self.today + 7)).checked(now == Some(self.today + 7)));
                if now.is_some() {
                    items.extend([Line::line(), Line::new("Ohne Tag", "", Act::SetDay(NEVER))]);
                }
                self.spot = Some(spot);
                self.base.menu = Some(Menu::new(from, items));
            },
            Act::SetDay(day) => if let Some(spot) = self.spot.take() {
                self.remember();
                if let Some(task) = self.task_mut(spot) {
                    task.day = (day != NEVER).then_some(day);
                }
            },
            Act::Add(id) => {
                self.picked = Some(id);
                self.write(Target::New(id), "", false);
            }
            Act::Color(at) => {
                self.remember();
                if let Some(item) = self.picked_mut() {
                    item.color = PAINTS[at as usize % PAINTS.len()];
                }
            }
            Act::ToTasks => {
                self.remember();
                if let Some(item) = self.picked_mut() {
                    if let Kind::Note(text) = &item.kind {
                        let (name, tasks) = tasks_of(text);
                        (item.kind, item.wide) = (Kind::List(name, tasks), item.wide.max(290));
                    }
                }
            }
            Act::Open => if let Some(Kind::Picture(_, file) | Kind::File(_, file, _)) = self.picked_mut().map(|item| item.kind.clone()) {
                self.jobs.push(Job::Open(file));
            },
            Act::Double => if let Some(item) = self.picked_mut().map(|item| item.clone()) {
                self.add(Item { x: item.x + 26, y: item.y + 26, ..item });
            },
            Act::Delete => self.delete(),
            Act::File(at) => if let Some(from) = self.base.area_of(act) {
                self.filing = at as usize;
                let items = self.boards.iter().enumerate().map(|(at, board)| Line::new(&board.name, "", Act::Into(at as u16))).collect();
                self.base.menu = Some(Menu::new(from, items));
            },
            Act::Into(at) => {
                let (at, from) = (at as usize, self.filing);
                if at < self.boards.len() && from < self.inbox.len() {
                    self.remember();
                    let text = self.inbox.remove(from);
                    // Unter allem anderen ist immer Platz.
                    let (x, y) = crate::surface::bounds(&self.boards[at], self.today).map_or((60, 60), |all| (all.left, all.bottom + 30));
                    self.boards[at].add(Item { id: 0, x, y, wide: 240, high: 0, color: PAINTS[from % PAINTS.len()], kind: Kind::Note(text) });
                    self.sights[at] = None;
                    let name = self.boards[at].name.clone();
                    self.say(format!("Liegt auf „{name}“"), Some(("Ansehen", Page::Board(at))));
                }
            }
            Act::Drop(at) => if (at as usize) < self.inbox.len() {
                self.remember();
                self.inbox.remove(at as usize);
            },
            Act::Toast => if let Some((_, page)) = self.toast.take().and_then(|toast| toast.act) {
                self.go(page);
            },
            Act::Wheel => if let (Some(at), Some(item)) = (self.board(), self.picked_mut().map(|item| item.clone())) {
                if let Kind::List(name, tasks) = &item.kind {
                    let fields = tasks.iter().enumerate().filter(|one| !one.1.done).map(|(task, one)| Field { text: one.text.clone(), task: Some(Spot { board: at as u16, id: item.id, task: task as u16 }), from: String::new() }).collect();
                    self.wheel = Some(Wheel::new(name, fields));
                }
            },
            Act::WheelToday => {
                let fields = self.tasks().into_iter().filter_map(|spot| Some((spot, self.task(spot)?))).filter(|one| !one.1.done)
                    .map(|(spot, task)| Field { text: task.text.clone(), task: Some(spot), from: self.boards[spot.board as usize].name.clone() }).collect();
                self.wheel = Some(Wheel::new("Womit anfangen?", fields));
            }
            Act::WheelClose => self.wheel = None,
            Act::WheelEdit => if let Some(wheel) = &mut self.wheel {
                wheel.fields.retain(|field| !field.text.is_empty());
                (wheel.editing, wheel.result, wheel.scroll) = (!wheel.editing, None, 0);
            },
            Act::FieldAdd => if let Some(wheel) = &mut self.wheel {
                wheel.fields.push(Field { text: String::new(), task: None, from: String::new() });
                wheel.scroll = wheel.most_scroll();
                let at = wheel.fields.len() - 1;
                self.write(Target::Field(at as u16), "", false);
            },
            Act::FieldDrop(at) => if let Some(wheel) = self.wheel.as_mut().filter(|wheel| (at as usize) < wheel.fields.len()) {
                wheel.fields.remove(at as usize);
                wheel.scroll = wheel.scroll.min(wheel.most_scroll());
            },
            Act::Spin => if let Some(wheel) = &mut self.wheel {
                wheel.spin(self.base.tick, self.random);
            },
            Act::Without => if let Some(wheel) = &mut self.wheel {
                if let Some(at) = wheel.result.take().filter(|&at| at < wheel.fields.len()) {
                    wheel.fields.remove(at);
                }
                wheel.spin(self.base.tick, self.random);
            },
            Act::Begin => if let Some(spot) = self.wheel.take().and_then(|wheel| wheel.fields.get(wheel.result?)?.task) {
                let today = self.today;
                self.remember();
                if let Some(task) = self.task_mut(spot) {
                    task.day = Some(today);
                }
                self.page = Page::Board(spot.board as usize);
                self.show(spot.board as usize, spot.id);
            },
            Act::Minimize | Act::Maximize | Act::Close | Act::Nothing | Act::Pane | Act::Map | Act::Item(_) | Act::Grip(_) | Act::Size(_) | Act::SearchField | Act::Field(_) => {}
        }
    }
    fn fit(&mut self) {
        if let Some(at) = self.board() {
            let to = fit(&self.boards[at], self.today, (self.pane.width(), self.pane.height()));
            self.glide_to(to);
        }
    }
    /// Vergrößert um `by` durch `of`. Die Stelle unter der Maus bleibt, wo sie ist, sonst die Mitte.
    fn zoom(&mut self, by: i32, of: i32, at: Option<(i32, i32)>) {
        let (old, scale) = (self.glide.take().map_or(self.sight(), |glide| glide.1), self.base.scale);
        // Feiner als 300 % kann auf einem feinen Bildschirm nichts gezeichnet werden.
        let most = (300 * 100 / scale.percent()).min(MOST);
        let zoom = (old.zoom * by / of).clamp(LEAST, most);
        let zoom = if zoom == old.zoom && by != of { (zoom + if by > of { 1 } else { -1 }).clamp(LEAST, most) } else { zoom };
        let (x, y) = at.map_or((scale.to(self.pane.width() / 2), scale.to(self.pane.height() / 2)), |(x, y)| (x - scale.to(self.pane.left), y - scale.to(self.pane.top)));
        let new = Sight { zoom, ..old };
        let (before, after) = (i64::from(old.scale(scale).percent()), i64::from(new.scale(scale).percent()));
        let to = |start: i64, at: i32| start + i64::from(at) * 25_600 / before - i64::from(at) * 25_600 / after;
        let new = Sight { x: to(old.x, x), y: to(old.y, y), zoom };
        if at.is_some() { self.look(new) } else { self.glide_to(new) }
    }
    pub fn wheel(&mut self, delta: i32, x: i32, y: i32, shift: bool) {
        if let Some(wheel) = &mut self.wheel {
            wheel.scroll = (wheel.scroll - delta * 44 / 120).clamp(0, wheel.most_scroll());
        } else if self.base.scale.from(x) < self.pane.left {
            self.shelf = (self.shelf - delta * 40 / 120).clamp(0, (self.boards.len() as i32 - 9).max(0) * 40);
        } else if self.board().is_none() {
            self.scroll = (self.scroll - delta * 72 / 120).clamp(0, self.most);
        } else if !self.pane.contains(self.base.scale.from(x), self.base.scale.from(y)) || self.base.menu.is_some() {
        } else if shift {
            let sight = self.sight();
            self.look(Sight { x: sight.x - i64::from(delta) * 25_600 / i64::from(sight.zoom), ..sight });
        } else {
            let part = 100 + 15 * delta.abs().min(480) / 120;
            if delta > 0 { self.zoom(part, 100, Some((x, y))) } else { self.zoom(100, part, Some((x, y))) }
        }
    }
    pub fn context(&mut self, x: i32, y: i32) {
        self.finish();
        if self.wheel.is_some() {
            return;
        }
        let act = self.base.at(x, y);
        if let (Some(id), Some(at)) = (crate::item::owner(act), self.board()) {
            self.picked = Some(id);
            let mut items = vec![];
            match self.boards[at].find(id).map(|item| &item.kind) {
                Some(Kind::Note(_)) => items.push(Line::new("Zu Aufgaben machen", "", Act::ToTasks).signed(signs::TASKS)),
                Some(Kind::List(..)) => items.push(Line::new("Glücksrad", "", Act::Wheel).signed(signs::WHEEL)),
                Some(Kind::Picture(..) | Kind::File(..)) => items.push(Line::new("Öffnen", "", Act::Open).signed(signs::FOLDER)),
                _ => {}
            }
            items.extend([Line::new("Verdoppeln", "Strg+D", Act::Double).signed(signs::COPY), Line::new("Löschen", "Entf", Act::Delete).signed(signs::TRASH)]);
            let (x, y) = (self.base.scale.from(x), self.base.scale.from(y));
            self.base.menu = Some(Menu::new(Rect::sized(x, y - 4, 1, 1), items));
        }
    }

    // Tasten
    pub fn pressed(&mut self, code: u32, ctrl: bool, shift: bool, alt: bool) -> bool {
        if let Some(menu) = &mut self.base.menu {
            match menu.key(code) {
                Pressed::Closed => self.base.menu = None,
                Pressed::Chosen(act) => {
                    self.base.menu = None;
                    self.act(act);
                }
                Pressed::Nothing => {}
            }
            return true;
        }
        if ctrl && !alt {
            match code {
                0x43 | 0x58 => {
                    let text = match &self.writing {
                        Some((_, pen)) => pen.picked().into(),
                        None => self.picked_mut().map_or(String::new(), |item| item.text()),
                    };
                    if !text.is_empty() {
                        self.jobs.push(Job::Copy(text));
                        match &mut self.writing {
                            Some((_, pen)) if code == 0x58 => pen.put("", true),
                            None if code == 0x58 => self.delete(),
                            _ => {}
                        }
                    }
                    return true;
                }
                0x56 => {
                    self.jobs.push(Job::Paste);
                    return true;
                }
                0x5a if self.writing.is_none() => {
                    if shift { self.redo() } else { self.undo() }
                    return true;
                }
                0x59 if self.writing.is_none() => {
                    self.redo();
                    return true;
                }
                0x46 => {
                    self.finish();
                    self.act(Act::Search);
                    return true;
                }
                0x30 | 0x60 => {
                    self.fit();
                    return true;
                }
                0xbb | 0x6b => {
                    self.act(Act::Bigger);
                    return true;
                }
                0xbd | 0x6d => {
                    self.act(Act::Smaller);
                    return true;
                }
                _ => {}
            }
        }
        if self.writing.is_some() {
            return self.write_key(code, ctrl, shift, alt);
        }
        if let Some(wheel) = &mut self.wheel {
            match code {
                0x1b => self.wheel = None,
                0xd | 0x20 if !wheel.editing => self.act(Act::Spin),
                _ => return false,
            }
            return true;
        }
        if alt || self.board().is_none() {
            return false;
        }
        match code {
            0x44 if ctrl => self.act(Act::Double),
            _ if ctrl => return false,
            0x2e | 0x8 if self.picked.is_some() => self.delete(),
            0x1b => (self.picked, self.tool) = (None, Tool::Pick),
            0xd | 0x71 => match self.picked {
                Some(id) => self.edit(id),
                None => return false,
            },
            0x25..=0x28 if self.picked.is_some() => {
                let step = if shift { 1 } else { 10 };
                let by = [(-step, 0), (0, -step), (step, 0), (0, step)][code as usize - 0x25];
                self.remember();
                if let Some(item) = self.picked_mut() {
                    (item.x, item.y) = (item.x + by.0, item.y + by.1);
                }
            }
            _ => match TOOLS.iter().find(|tool| tool.3 == code) {
                Some(tool) => self.act(Act::Tool(tool.0)),
                None => return false,
            },
        }
        true
    }
    fn write_key(&mut self, code: u32, ctrl: bool, shift: bool, alt: bool) -> bool {
        let (lines, place) = (self.has_lines(), self.pen_place());
        let Some((target, pen)) = &mut self.writing else { return false };
        let target = *target;
        self.base.blink = self.base.tick;
        match code {
            0x1b => {
                self.finish();
                if matches!(target, Target::Field(_)) {
                    self.base.blink = 0;
                }
            }
            0xd if lines && !ctrl => pen.put("\n", true),
            0xd | 0x9 => match target {
                Target::Search => self.find_next(),
                Target::New(id) => {
                    let more = !pen.text().trim().is_empty();
                    self.finish();
                    // Gleich die nächste, bis eine leer bleibt
                    if more {
                        self.write(Target::New(id), "", false);
                    }
                }
                Target::Item(id) => {
                    self.finish();
                    let empty = self.board().and_then(|at| self.boards[at].find(id)).is_some_and(|item| matches!(&item.kind, Kind::List(_, tasks) if tasks.is_empty()));
                    if empty {
                        self.write(Target::New(id), "", false);
                    }
                }
                Target::Field(at) => {
                    let more = !pen.text().trim().is_empty() && self.wheel.as_ref().is_some_and(|wheel| at as usize + 1 == wheel.fields.len() && wheel.fields.len() < crate::wheel::MOST);
                    self.finish();
                    if more {
                        self.act(Act::FieldAdd);
                    }
                }
                _ => self.finish(),
            },
            _ => {
                let used = match place {
                    Some((_, wide, look)) => pen.key(code, ctrl, shift, look, wide),
                    None => pen.entry.key(code, ctrl, shift),
                };
                // Funktionstasten und Alt gehen auch beim Schreiben.
                return used || !(ctrl || alt || (0x70..=0x87).contains(&code));
            }
        }
        true
    }
    /// Der nächste Treffer, auch auf anderen Flächen
    fn find_next(&mut self) {
        let Some(wanted) = self.wanted() else { return };
        let all: Vec<(usize, u32)> = self.boards.iter().enumerate().flat_map(|(at, board)| board.items.iter().filter(|item| item.has(&wanted)).map(move |item| (at, item.id))).collect();
        let now = self.board().unwrap_or(0);
        let next = match all.iter().position(|&one| Some(one.1) == self.picked && one.0 == now) {
            Some(at) => all.get((at + 1) % all.len()),
            None => all.iter().find(|one| one.0 >= now).or(all.first()),
        };
        if let Some(&(board, id)) = next {
            self.show(board, id);
        }
    }
    /// So viele Treffer liegen auf einer Fläche.
    pub(crate) fn hits_on(&self, at: usize) -> Option<usize> {
        let wanted = self.wanted()?;
        Some(self.boards[at].items.iter().filter(|item| item.has(&wanted)).count())
    }

    pub fn set_time(&mut self, now: u64) {
        self.base.tick = now;
        if let Some((from, to, since)) = self.glide {
            let left = GLIDE.saturating_sub(now.saturating_sub(since)) as i64;
            let left = left * 256 / GLIDE as i64;
            let sight = from.between(to, 256 - left * left * left / 65_536);
            self.look(if left == 0 { to } else { sight });
            if left == 0 {
                self.glide = None;
            }
        }
        if let Some(wheel) = &mut self.wheel {
            wheel.go(now);
        }
    }
    pub fn next(&self) -> u32 {
        if self.glide.is_some() {
            return 15;
        }
        let wheel = self.wheel.as_ref().map_or(1000, |wheel| wheel.next(self.base.tick));
        let blink = if self.writing.is_some() { self.base.next() } else { self.base.next().max(15) };
        wheel.min(blink)
    }
    pub(crate) fn field(&self, target: Target) -> Option<&Entry> {
        self.writing.as_ref().filter(|one| one.0 == target).map(|one| &one.1.entry)
    }
}
/// „24.12.“
fn short(day: Day) -> String {
    let (_, month, day) = date::parts(day);
    format!("{day}.{month}.")
}
/// Aus einem Zettel wird eine Liste: die Überschrift ihr Name, jede Zeile oder jeder Satz eine Aufgabe.
pub fn tasks_of(text: &str) -> (String, Vec<Task>) {
    let mut lines: Vec<&str> = text.lines().map(str::trim).filter(|line| !line.is_empty()).collect();
    let name = if lines.len() > 1 { lines.remove(0) } else { "Aufgaben" };
    let parts: Vec<&str> = if lines.len() == 1 { lines[0].split_inclusive(['.', '?', '!', ',']).collect() } else { lines };
    let tasks = parts.into_iter().map(|part| part.trim().trim_start_matches(['-', '*', '•']).trim_end_matches(['.', ',']).trim()).filter(|part| !part.is_empty()).map(|part| Task { text: part.into(), done: false, day: None }).collect();
    (name.trim_end_matches(':').into(), tasks)
}
