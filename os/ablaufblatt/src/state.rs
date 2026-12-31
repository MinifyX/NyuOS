// SPDX-License-Identifier: GPL-2.0-or-later
//! Was offen ist und was ein Klick oder eine Taste daran ändert
use crate::{signs, surface::{bounds, node_area, HIGH, WIDE}};
use ablauf::{flow::{days, last, TROUBLES}, kind::{Group, Param, Sort, ALL, YES}, run::{Event, Line, Report}, samples::{sample, Folders}, Bag, Flow, Kind, Link, Node};
use alloc::{format, string::{String, ToString}, vec, vec::Vec};
use blatt::{entry::Style, menu::Pressed, Acts, Base, Entry, Item, Menu, Sight};
use grafik::{sign, Rect, NORMAL};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    Minimize,
    Maximize,
    Close,
    Nothing,
    Back,
    Load,
    New,
    History,
    Undo,
    Card(u16),
    Switch(u16),
    Sample(u8),
    /// Eine Zeile im Verlauf und der Knopf darin
    Row(u16),
    Repeat(u16),
    /// Das Menü am Namen und was darin steht
    Title,
    Rename,
    Double,
    Export,
    Remove,
    Pane,
    Node(u32),
    /// Anschluss, von dem eine Linie ausgeht
    Port(u32, u8),
    Link(u16),
    Insert(u16),
    Cut(u16),
    Step,
    Run,
    Dry,
    Fit,
    Kind(Kind),
    Picker,
    Search,
    Drop,
    Copy,
    Param(u8),
    Option(u8, u8),
    Choose(u8),
    Drive(u8),
    Value(u8),
    Put(u8, u8),
    Day(u8),
    NodeName,
    Only,
    Again,
    More(i8),
    Trouble,
    SetTrouble(u8),
    Allow,
    Deny,
    Restore,
}
impl Acts for Act {
    const MINIMIZE: Self = Act::Minimize;
    const MAXIMIZE: Self = Act::Maximize;
    const CLOSE: Self = Act::Close;
}
/// Was das Programm um dieses Fenster herum tun soll. Automationen heißen darin wie ihre Datei.
#[derive(Clone, Debug, PartialEq)]
pub enum Job {
    Load,
    /// Name und Inhalt
    Export(String, String),
    /// Einen Ordner oder ein Programm für diese Einstellung aussuchen
    Folder(u32, &'static str),
    Program(u32, &'static str),
    /// `only` ist ein einzelner Schritt mit den Werten, die er zuletzt bekam
    Run { file: String, dry: bool, only: Option<(u32, Bag)> },
    /// Was zuletzt gescheitert ist, noch einmal
    Again(String),
    Stop,
    Copy(String),
    Paste,
}
/// Eine Zeile bleibt eine Zeile.
fn flat(text: &str) -> String {
    text.replace('\\', "\\\\").replace('\n', "\\n").replace('\r', "")
}
fn unflat(text: &str) -> String {
    let (mut out, mut parts) = (String::new(), text.chars());
    while let Some(c) = parts.next() {
        out.push(if c != '\\' { c } else if parts.next() == Some('n') { '\n' } else { '\\' });
    }
    out
}
/// Eine Automation und was über sie bekannt ist
#[derive(Clone, Debug, PartialEq)]
pub struct Auto {
    /// Name der Datei ohne Endung
    pub file: String,
    pub flow: Flow,
    pub on: bool,
    /// Was der Benutzer ihr erlaubt hat
    pub granted: Vec<String>,
    pub runs: u32,
    pub report: Option<Report>,
}
impl Auto {
    pub fn new(flow: Flow) -> Self {
        Auto { file: String::new(), flow, on: false, granted: vec![], runs: 0, report: None }
    }
    /// An oder aus und was sie darf, so wie es neben den Schritten auf dem Datenträger steht
    pub fn standing(&self) -> String {
        self.granted.iter().fold(String::from(if self.on { "An\n" } else { "Aus\n" }), |all, right| all + "Darf: " + &flat(right) + "\n")
    }
    /// Setzt eine Automation aus ihren drei Dateien zusammen: Schritte, Stand und letzter Lauf.
    pub fn read(file: &str, steps: &str, standing: &str, last: &str) -> Option<Self> {
        let mut auto = Auto::new(Flow::read(steps)?);
        auto.file = file.into();
        for line in standing.lines() {
            match line.strip_prefix("Darf: ") {
                Some(right) => auto.granted.push(unflat(right)),
                None => auto.on = line == "An",
            }
        }
        if let Some((count, report)) = last.split_once('\n') {
            (auto.runs, auto.report) = (count.strip_prefix("Läufe ").and_then(|count| count.trim().parse().ok()).unwrap_or(0), Some(Report::read(report)));
        }
        Some(auto)
    }
    /// Was sie braucht, aber noch nicht darf
    pub fn missing(&self) -> Vec<String> {
        self.flow.rights().into_iter().filter(|right| !self.granted.contains(right)).collect()
    }
    /// Läuft sie wirklich von selbst?
    pub fn is_ready(&self) -> bool {
        self.on && self.missing().is_empty() && self.flow.problem().is_none()
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Page {
    List,
    Flow(usize),
    History,
}
/// Worin gerade geschrieben wird
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    Title,
    Name(u32),
    Param(u32, u8),
    Search,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Drag {
    None,
    /// Wo die Maus war und was links oben lag
    Pan((i32, i32), Sight),
    /// Baustein, seine Stelle am Anfang, wo die Maus war und ob er sich schon bewegt hat
    Node(u32, (i32, i32), (i32, i32), bool),
    Link(u32, u8, (i32, i32)),
    Text,
}
/// Die Auswahl eines neuen Schritts
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Picker {
    /// Dorthin kommt er auf der Fläche.
    pub at: (i32, i32),
    /// Mit diesem Ausgang verbunden
    pub from: Option<(u32, u8)>,
    /// In diese Linie hinein
    pub into: Option<Link>,
    pub scroll: i32,
    /// Mit den Pfeiltasten gewählt
    pub hot: usize,
}
/// Weshalb nach Rechten gefragt wird
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Ask {
    On(usize),
    Run(usize, Option<(u32, Bag)>),
}
pub(crate) struct Live {
    pub file: String,
    pub dry: bool,
    pub now: Option<u32>,
    pub done: Vec<(u32, bool)>,
}
pub(crate) struct Toast {
    pub text: String,
    pub gone: Option<(usize, Auto)>,
    since: u64,
}
pub struct State {
    pub base: Base<Act>,
    pub autos: Vec<Auto>,
    pub history: Vec<Line>,
    pub page: Page,
    trail: Vec<Page>,
    /// An der Wand, in Sekunden seit 1970
    pub now: i64,
    pub downloads: String,
    pub documents: String,
    pub jobs: Vec<Job>,
    /// Etwas ist anders und gehört gespeichert.
    pub changed: bool,
    pub(crate) sight: Option<Sight>,
    glide: Option<(Sight, Sight, u64)>,
    pub(crate) pane: Rect,
    pub(crate) picked: Option<u32>,
    pub(crate) line: Option<usize>,
    /// Welche Werte an dieser Linie gerade zu sehen sind
    pub(crate) bag: usize,
    pub(crate) drag: Drag,
    pub(crate) writing: Option<(Target, Entry)>,
    pub(crate) picker: Option<Picker>,
    pub(crate) ask: Option<Ask>,
    pub(crate) live: Option<Live>,
    /// Ist zu sehen, was beim letzten Lauf war?
    pub(crate) shown: bool,
    pub dry: bool,
    past: Vec<Flow>,
    pub(crate) toast: Option<Toast>,
    last: Option<(Act, u64)>,
    pub(crate) scroll: i32,
    pub(crate) most: i32,
    pub(crate) side_scroll: i32,
    pub(crate) side_most: i32,
    pub(crate) ask_scroll: i32,
    pub(crate) ask_most: i32,
}
const DOUBLE: u64 = 500;
const GLIDE: u64 = 420;
const PAST: usize = 60;
const SHOWN: u64 = 7000;
/// Bausteine rasten darauf ein.
const STEP: i32 = 14;
/// Abstand von einem Schritt zum nächsten
const NEXT: i32 = 308;

impl State {
    pub fn new(autos: Vec<Auto>, history: Vec<Line>) -> State {
        State { base: Base::default(), autos, history, page: Page::List, trail: vec![], now: 0, downloads: String::new(), documents: String::new(), jobs: vec![], changed: false, sight: None, glide: None,
            pane: Rect::sized(0, 0, 800, 600), picked: None, line: None, bag: 0, drag: Drag::None, writing: None, picker: None, ask: None, live: None, shown: false, dry: true, past: vec![], toast: None,
            last: None, scroll: 0, most: 0, side_scroll: 0, side_most: 0, ask_scroll: 0, ask_most: 0 }
    }
    pub(crate) fn at(&self) -> Option<usize> {
        match self.page { Page::Flow(at) if at < self.autos.len() => Some(at), _ => None }
    }
    pub(crate) fn flow(&self) -> Option<&Flow> {
        self.at().map(|at| &self.autos[at].flow)
    }
    fn flow_mut(&mut self) -> Option<&mut Flow> {
        self.at().map(|at| &mut self.autos[at].flow)
    }
    pub(crate) fn node(&self) -> Option<&Node> {
        self.flow()?.node(self.picked?)
    }
    pub(crate) fn sight(&self) -> Sight {
        self.sight.unwrap_or(Sight { x: 0, y: 0, zoom: 100 })
    }
    pub fn say(&mut self, text: &str) {
        self.toast = Some(Toast { text: text.into(), gone: None, since: self.base.tick });
    }
    /// Läuft gerade die offene Automation?
    pub(crate) fn live(&self) -> Option<&Live> {
        let at = self.at()?;
        self.live.as_ref().filter(|live| live.file == self.autos[at].file)
    }
    /// Was zuletzt lief, wenn es gerade zu sehen ist
    pub(crate) fn report(&self) -> Option<&Report> {
        self.autos[self.at()?].report.as_ref().filter(|_| self.shown && self.live().is_none())
    }
    pub fn is_dragging(&self) -> bool {
        self.drag != Drag::None
    }
    /// Solange jemand hier etwas tut, lädt niemand neu.
    pub fn is_busy(&self) -> bool {
        self.is_dragging() || self.writing.is_some() || self.picker.is_some() || self.ask.is_some() || self.base.menu.is_some()
    }
    /// Nimmt, was auf dem Datenträger steht. Was offen war, bleibt offen.
    pub fn load(&mut self, autos: Vec<Auto>, history: Vec<Line>) {
        let open = self.at().map(|at| self.autos[at].file.clone());
        (self.autos, self.history) = (autos, history);
        self.trail.retain(|page| !matches!(page, Page::Flow(_)));
        if let Some(open) = open {
            self.page = self.autos.iter().position(|auto| auto.file == open).map_or(Page::List, Page::Flow);
        }
    }

    // Seiten
    fn show(&mut self, page: Page) {
        self.leave();
        (self.page, self.picked, self.line, self.picker, self.shown) = (page, None, None, None, false);
        (self.sight, self.glide, self.scroll, self.side_scroll) = (None, None, 0, 0);
        self.past.clear();
        if let Page::Flow(at) = page {
            self.shown = self.autos[at].report.as_ref().is_some_and(|report| report.failed > 0);
        }
    }
    pub fn go(&mut self, page: Page) {
        if page != self.page {
            self.trail.push(self.page);
            self.show(page);
        }
    }
    /// Öffnet die Automation aus dieser Datei, ohne sie bleibt die Übersicht.
    pub fn show_file(&mut self, file: &str) {
        if let Some(at) = self.autos.iter().position(|auto| auto.file.to_lowercase() == file.to_lowercase()) {
            self.go(Page::Flow(at));
        }
    }
    fn back(&mut self) {
        let page = self.trail.pop().unwrap_or(Page::List);
        self.show(if matches!(page, Page::Flow(at) if at >= self.autos.len()) { Page::List } else { page });
    }
    /// Nimmt eine neue Automation auf und öffnet sie.
    pub fn add(&mut self, mut flow: Flow) {
        if flow.name.trim().is_empty() {
            flow.name = "Neue Automation".into();
        }
        let base = flow.name.clone();
        let mut count = 1;
        while self.autos.iter().any(|auto| auto.flow.name == flow.name) {
            count += 1;
            flow.name = format!("{base} {count}");
        }
        self.autos.push(Auto::new(flow));
        self.changed = true;
        self.go(Page::Flow(self.autos.len() - 1));
    }
    /// Eingelesen von woanders. Sie bleibt aus, bis der Benutzer sie einschaltet.
    pub fn loaded(&mut self, text: &str) {
        match Flow::read(text) {
            Some(flow) => {
                self.add(flow);
                self.say("Eingelesen. Sie läuft erst, wenn du sie einschaltest.");
            }
            None => self.say("Das ist keine Automation von NyuOS."),
        }
    }

    // Ändern
    /// Merkt sich den Ablauf für „Rückgängig“.
    fn keep(&mut self) {
        if let Some(flow) = self.flow().cloned() {
            if self.past.last() != Some(&flow) {
                self.past.push(flow);
            }
            if self.past.len() > PAST {
                self.past.remove(0);
            }
        }
        (self.shown, self.line) = (false, None);
        self.changed = true;
    }
    pub(crate) fn can_undo(&self) -> bool {
        self.past.iter().any(|flow| Some(flow) != self.flow())
    }
    fn undo(&mut self) {
        self.leave();
        while let Some(old) = self.past.pop() {
            if Some(&old) != self.flow() {
                if let Some(flow) = self.flow_mut() {
                    *flow = old;
                }
                (self.changed, self.shown, self.line) = (true, false, None);
                if self.node().is_none() {
                    self.picked = None;
                }
                return;
            }
        }
    }
    pub fn set(&mut self, id: u32, name: &str, value: &str) {
        self.keep();
        if let Some(node) = self.flow_mut().and_then(|flow| flow.node_mut(id)) {
            node.set(name, value);
        }
    }
    fn put(&mut self, kind: Kind, picker: Picker) {
        self.keep();
        let Some(flow) = self.flow_mut() else { return };
        let (x, y) = (picker.at.0.div_euclid(STEP) * STEP, picker.at.1.div_euclid(STEP) * STEP);
        if let Some(link) = picker.into {
            // Alles dahinter macht Platz.
            for id in flow.behind(link.to) {
                if let Some(node) = flow.node_mut(id) {
                    node.x += NEXT;
                }
            }
        }
        let id = flow.add(kind, x, y);
        if let Some(link) = picker.into {
            flow.links.retain(|one| *one != link);
            flow.links.push(Link { to: id, ..link });
            flow.links.push(Link { from: id, port: 0, to: link.to });
        } else if let Some((from, port)) = picker.from {
            let link = Link { from, port, to: id };
            if flow.may_link(link) {
                flow.links.push(link);
            }
        }
        self.picked = Some(id);
        self.side_scroll = 0;
        let area = self.flow().and_then(|flow| flow.node(id)).map(node_area).unwrap_or_default();
        let place = self.sight().place(self.base.scale, &self.pane, &area);
        if place.left < self.pane.left + 10 || place.right > self.pane.right - 10 || place.top < self.pane.top + 10 || place.bottom > self.pane.bottom - 90 {
            self.fit();
        }
    }
    fn delete(&mut self) {
        if let Some(id) = self.picked {
            self.keep();
            if let Some(flow) = self.flow_mut() {
                flow.remove(id);
            }
            self.picked = None;
        }
    }
    /// Ein Feld, auf das ein neuer Schritt passt, ohne einen anderen zu verdecken
    fn free(&self, (x, mut y): (i32, i32)) -> (i32, i32) {
        let taken = |y: i32| self.flow().is_some_and(|flow| flow.nodes.iter().any(|node| (node.x - x).abs() < WIDE + 20 && (node.y - y).abs() < HIGH + 20));
        while taken(y) {
            y += 98;
        }
        (x, y)
    }
    fn pick(&mut self, picker: Picker) {
        self.leave();
        self.picker = Some(picker);
        self.writing = Some((Target::Search, Entry::new("")));
        self.base.blink = self.base.tick;
    }
    /// Welche Schritte zur Auswahl stehen. Ein Auslöser reicht, ohne ihn geht nichts anderes.
    pub(crate) fn kinds(&self) -> Vec<Kind> {
        let has = self.flow().is_some_and(|flow| flow.start().is_some());
        let wanted = self.writing.as_ref().filter(|one| one.0 == Target::Search).map_or(String::new(), |one| one.1.text.trim().to_lowercase());
        ALL.into_iter().filter(|kind| (kind.group() != Group::Start) == has && kind.title().to_lowercase().contains(&wanted)).collect()
    }
    fn step(&mut self) {
        let Some(flow) = self.flow() else { return };
        let from = self.node().filter(|node| node.kind.ports().len() == 1).or_else(|| flow.nodes.iter().max_by_key(|node| node.x));
        // Bei „Wenn“ und „Für jede“ kommt zuerst der erste freie Ausgang dran.
        let from = from.map(|node| (node.id, (0..node.kind.ports().len() as u8).find(|port| !flow.links.iter().any(|link| link.from == node.id && link.port == *port)).unwrap_or(0), node.x, node.y));
        let at = from.map_or((42, 210), |(_, _, x, y)| (x + NEXT, y));
        let at = self.free(at);
        self.pick(Picker { at, from: from.map(|from| (from.0, from.1)), into: None, scroll: 0, hot: 0 });
    }

    // Ausprobieren
    fn start(&mut self, at: usize, only: Option<(u32, Bag)>) {
        self.leave();
        if self.live.is_some() {
            return self.say("Es läuft gerade noch eine Automation.");
        }
        let problem = self.autos[at].flow.problem().filter(|problem| only.is_none() || only.as_ref().map(|one| one.0) == problem.0);
        if let Some((node, text)) = problem {
            self.picked = node;
            return self.say(&text);
        }
        // Ein Probelauf ändert nichts, sieht sich aber um.
        if !self.autos[at].missing().is_empty() {
            (self.ask, self.ask_scroll) = (Some(Ask::Run(at, only)), 0);
            return;
        }
        let file = self.autos[at].file.clone();
        self.live = Some(Live { file: file.clone(), dry: self.dry, now: None, done: vec![] });
        (self.shown, self.line) = (false, None);
        self.jobs.push(Job::Run { file, dry: self.dry, only });
    }
    fn switch(&mut self, at: usize) {
        self.leave();
        if self.autos[at].on {
            self.autos[at].on = false;
            self.changed = true;
            return;
        }
        if let Some((node, text)) = self.autos[at].flow.problem() {
            if self.at() == Some(at) {
                self.picked = node.or(self.picked);
            }
            return self.say(&text);
        }
        if self.autos[at].missing().is_empty() {
            self.autos[at].on = true;
            self.changed = true;
        } else {
            (self.ask, self.ask_scroll) = (Some(Ask::On(at)), 0);
        }
    }
    fn allow(&mut self) {
        let Some(ask) = self.ask.take() else { return };
        let (Ask::On(at) | Ask::Run(at, _)) = ask;
        let Some(auto) = self.autos.get_mut(at) else { return };
        // Was sie nicht mehr braucht, ist damit auch nicht mehr erlaubt.
        auto.granted = auto.flow.rights();
        self.changed = true;
        match ask {
            Ask::On(_) => auto.on = true,
            Ask::Run(_, only) => self.start(at, only),
        }
    }
    pub fn event(&mut self, event: Event) {
        let Some(live) = &mut self.live else { return };
        match event {
            Event::Begins(id) => live.now = Some(id),
            Event::Ends(id, good) => {
                live.now = None;
                match live.done.iter_mut().find(|one| one.0 == id) {
                    Some(one) => one.1 &= good,
                    None => live.done.push((id, good)),
                }
            }
        }
    }
    /// Ein Lauf ist vorbei, den dieses Fenster gestartet hat.
    pub fn ended(&mut self, file: &str, report: Report, line: Line) {
        let dry = self.live.take().is_some_and(|live| live.dry);
        self.say(if line.stopped { "Angehalten" } else if line.failed > 0 { &line.text } else if dry { "Probelauf fertig. Verändert ist nichts." } else { "Fertig" });
        if let Some(at) = self.autos.iter().position(|auto| auto.file == file) {
            self.autos[at].report = Some(report);
            if !dry {
                self.autos[at].runs += 1;
            }
            if self.at() == Some(at) {
                self.shown = true;
            }
        }
        if !dry {
            self.history.insert(0, line);
        }
    }

    // Schreiben
    fn write_in(&mut self, target: Target, text: &str) {
        self.leave();
        if !matches!(target, Target::Search | Target::Title) {
            self.keep();
        }
        self.writing = Some((target, Entry::new(text)));
        self.base.blink = self.base.tick;
    }
    /// Beendet das Schreiben und nimmt, was dasteht.
    pub fn leave(&mut self) {
        let Some((target, entry)) = self.writing.take() else { return };
        let text = entry.text.trim();
        match target {
            Target::Title => if let Some(at) = self.at().filter(|at| !text.is_empty() && self.autos[*at].flow.name != text) {
                self.autos[at].flow.name = text.into();
                self.changed = true;
            },
            Target::Name(id) => {
                let node = self.flow_mut().and_then(|flow| flow.node_mut(id));
                if let Some(node) = node.filter(|node| node.name.trim().is_empty()) {
                    node.name = node.kind.title().into();
                }
            }
            // „8“ heißt acht Uhr.
            Target::Param(id, at) => if let Some(node) = self.flow_mut().and_then(|flow| flow.node_mut(id)) {
                let param = &node.kind.params()[usize::from(at)];
                if let Some(time) = Some(text).filter(|_| param.sort == Sort::Time).and_then(aufgaben::words::read_clock) {
                    node.set(param.name, &aufgaben::words::clock(time));
                }
            },
            Target::Search => self.picker = None,
        }
    }
    /// Was im Feld steht, gilt sofort.
    fn typed(&mut self) {
        self.base.blink = self.base.tick;
        let Some((target, entry)) = &self.writing else { return };
        let (target, text) = (*target, entry.text.clone());
        match target {
            Target::Name(id) => if let Some(node) = self.flow_mut().and_then(|flow| flow.node_mut(id)) {
                node.name = text;
                self.changed = true;
            },
            Target::Param(id, at) => if let Some(node) = self.flow_mut().and_then(|flow| flow.node_mut(id)) {
                node.set(node.kind.params()[usize::from(at)].name, &text);
                self.changed = true;
            },
            Target::Search => if let Some(picker) = &mut self.picker {
                (picker.hot, picker.scroll) = (0, 0);
            },
            Target::Title => {}
        }
    }
    pub fn insert(&mut self, text: &str) {
        if let Some((_, entry)) = &mut self.writing {
            entry.insert(&text.replace(['\r', '\n', '\t'], " "));
            self.typed();
        }
    }
    pub fn letter(&mut self, c: char) {
        if c >= ' ' && c != '\u{7f}' && self.base.menu.is_none() && self.ask.is_none() {
            let mut buffer = [0; 4];
            self.insert(c.encode_utf8(&mut buffer));
        }
    }
    pub(crate) fn style(&self, target: Target) -> Style {
        let wrong = match target {
            Target::Param(id, at) => self.flow().and_then(|flow| flow.node(id)).is_some_and(|node| {
                let name = node.kind.params()[usize::from(at)].name;
                !node.get(name).is_empty() && node.problem().is_some_and(|text| text.starts_with(&format!("„{name}“")) && text.ends_with("nicht"))
            }),
            _ => false,
        };
        Style { font: &NORMAL, right: false, focused: self.writing.as_ref().is_some_and(|one| one.0 == target), wrong }
    }
    /// Zu welchem Feld eine Klickstelle gehört
    fn target(&self, act: Act) -> Option<Target> {
        match act {
            Act::Search => Some(Target::Search),
            Act::NodeName => self.picked.map(Target::Name),
            Act::Param(at) if self.param(at).is_some_and(|param| is_field(param.sort)) => self.picked.map(|id| Target::Param(id, at)),
            Act::Rename if self.writing.as_ref().is_some_and(|one| one.0 == Target::Title) => Some(Target::Title),
            _ => None,
        }
    }
    fn param(&self, at: u8) -> Option<&'static Param> {
        self.node()?.kind.params().get(usize::from(at))
    }
    pub(crate) fn text(&self, target: Target) -> String {
        match target {
            Target::Name(id) => self.flow().and_then(|flow| flow.node(id)).map_or(String::new(), |node| node.name.clone()),
            Target::Param(id, at) => self.flow().and_then(|flow| flow.node(id)).map_or(String::new(), |node| node.get(node.kind.params()[usize::from(at)].name).into()),
            Target::Title => self.flow().map_or(String::new(), |flow| flow.name.clone()),
            Target::Search => String::new(),
        }
    }

    // Maus
    fn world(&self, x: i32, y: i32) -> (i32, i32) {
        let scale = self.base.scale;
        self.sight().world(scale, x - scale.to(self.pane.left), y - scale.to(self.pane.top))
    }
    pub fn press(&mut self, x: i32, y: i32) {
        let had = self.base.menu.is_some();
        let act = self.base.press(x, y);
        if had {
            return;
        }
        let picking = matches!(act, Some(Act::Search | Act::Kind(_) | Act::Picker));
        if self.picker.is_some() && !picking {
            (self.picker, self.writing, self.base.down) = (None, None, None);
            return;
        }
        if let Some((act, target)) = act.and_then(|act| Some((act, self.target(act)?))) {
            if self.writing.as_ref().is_none_or(|one| one.0 != target) {
                let text = self.text(target);
                self.write_in(target, &text);
            }
            self.drag = Drag::Text;
            return self.caret(act, target, x, false);
        }
        if !picking {
            self.leave();
        }
        let world = self.world(x, y);
        match act {
            Some(Act::Pane) => {
                (self.glide, self.drag) = (None, Drag::Pan((x, y), self.sight()));
                (self.picked, self.line, self.side_scroll) = (None, None, 0);
            }
            Some(Act::Node(id)) => {
                if self.picked != Some(id) {
                    (self.picked, self.line, self.side_scroll) = (Some(id), None, 0);
                }
                if let Some(node) = self.node() {
                    self.drag = Drag::Node(id, (node.x, node.y), world, false);
                }
            }
            Some(Act::Port(id, port)) => self.drag = Drag::Link(id, port, world),
            _ => {}
        }
    }
    fn caret(&mut self, act: Act, target: Target, x: i32, extend: bool) {
        let (Some(area), style, x) = (self.base.area_of(act), self.style(target), self.base.scale.from(x)) else { return };
        if let Some((_, entry)) = &mut self.writing {
            let at = entry.at(&area, &style, x);
            entry.go(at, extend);
        }
    }
    pub fn hover(&mut self, x: i32, y: i32) -> bool {
        let changed = self.base.hover(x, y);
        let world = self.world(x, y);
        match self.drag {
            Drag::None => return changed,
            Drag::Text => {
                let act = match self.writing.as_ref().map(|one| one.0) {
                    Some(Target::Search) => Act::Search,
                    Some(Target::Name(_)) => Act::NodeName,
                    Some(Target::Param(_, at)) => Act::Param(at),
                    Some(Target::Title) => Act::Rename,
                    None => return changed,
                };
                if let Some(target) = self.target(act) {
                    self.caret(act, target, x, true);
                }
            }
            Drag::Pan(from, sight) => {
                let zoom = i64::from(sight.scale(self.base.scale).percent());
                let to = |start: i64, from: i32, to: i32| start - i64::from(to - from) * 25_600 / zoom;
                self.sight = Some(Sight { x: to(sight.x, from.0, x), y: to(sight.y, from.1, y), ..sight });
            }
            Drag::Node(id, from, start, moved) => {
                let by = (world.0 - start.0, world.1 - start.1);
                if !moved && by.0.abs() + by.1.abs() < 5 {
                    return changed;
                }
                if !moved {
                    // Wohin der letzte Lauf ging, stimmt danach immer noch.
                    let shown = (self.shown, self.line);
                    self.keep();
                    (self.shown, self.line) = shown;
                    self.drag = Drag::Node(id, from, start, true);
                }
                if let Some(node) = self.flow_mut().and_then(|flow| flow.node_mut(id)) {
                    let to = |value: i32| (value + STEP / 2).div_euclid(STEP) * STEP;
                    (node.x, node.y) = (to(from.0 + by.0), to(from.1 + by.1));
                }
            }
            Drag::Link(id, port, _) => self.drag = Drag::Link(id, port, world),
        }
        true
    }
    pub fn release(&mut self, x: i32, y: i32) {
        let drag = core::mem::replace(&mut self.drag, Drag::None);
        let act = self.base.release(x, y);
        match drag {
            Drag::Link(from, port, _) => {
                let at = self.world(x, y);
                let Some(flow) = self.flow() else { return };
                let to = flow.nodes.iter().find(|node| node.id != from && node_area(node).grown(14).contains(at.0, at.1)).map(|node| node.id);
                let Some(to) = to else {
                    // Ins Leere gezogen kommt dort ein neuer Schritt hin, ein Klick auf den Anschluss legt ihn daneben.
                    let Some(node) = flow.node(from) else { return };
                    let near = (at.0 - node.x - WIDE).abs() < 30;
                    let place = if near { self.free((node.x + NEXT, node.y)) } else { (at.0, at.1 - HIGH / 2) };
                    return self.pick(Picker { at: place, from: Some((from, port)), into: None, scroll: 0, hot: 0 });
                };
                let link = Link { from, port, to };
                if flow.links.contains(&link) {
                    self.keep();
                    self.flow_mut().into_iter().for_each(|flow| flow.links.retain(|one| *one != link));
                } else if flow.may_link(link) {
                    self.keep();
                    self.flow_mut().into_iter().for_each(|flow| flow.links.push(link));
                } else {
                    self.say("Im Kreis geht es nicht, sonst liefe sie ewig.");
                }
            }
            Drag::Node(.., true) | Drag::Text => {}
            _ => if let Some(act) = act {
                let double = self.last.is_some_and(|last| last.0 == act && self.base.tick.saturating_sub(last.1) < DOUBLE);
                self.last = if double { None } else { Some((act, self.base.tick)) };
                match act {
                    Act::Pane if double => {
                        let (x, y) = self.world(x, y);
                        self.pick(Picker { at: (x, y - HIGH / 2), from: None, into: None, scroll: 0, hot: 0 });
                    }
                    _ => self.act(act),
                }
            },
        }
    }
    pub fn wheel(&mut self, delta: i32, x: i32, y: i32, shift: bool) {
        self.base.menu = None;
        let (left, top) = (self.base.scale.from(x), self.base.scale.from(y));
        if self.ask.is_some() {
            self.ask_scroll = (self.ask_scroll - delta / 2).clamp(0, self.ask_most);
        } else if let Some(picker) = &mut self.picker {
            picker.scroll -= delta / 2;
        } else if self.at().is_none() {
            self.scroll = (self.scroll - delta / 2).clamp(0, self.most);
        } else if left >= self.pane.right {
            self.side_scroll = (self.side_scroll - delta / 2).clamp(0, self.side_most);
        } else if self.pane.contains(left, top) {
            self.glide = None;
            let sight = self.sight();
            self.sight = Some(if shift { Sight { x: sight.x - i64::from(delta) * 25_600 / i64::from(sight.zoom), ..sight } } else {
                let part = 100 + 15 * delta.abs().min(480) / 120;
                let scale = self.base.scale;
                let (by, of) = if delta > 0 { (part, 100) } else { (100, part) };
                sight.zoomed(scale, by, of, (x - scale.to(self.pane.left), y - scale.to(self.pane.top)))
            });
        }
    }
    pub fn context(&mut self, x: i32, y: i32) {
        if self.picker.is_some() || self.ask.is_some() {
            return;
        }
        self.leave();
        let act = self.base.at(x, y);
        let items = match act {
            Some(Act::Node(id)) => {
                self.picked = Some(id);
                self.node_items()
            }
            Some(Act::Link(at)) => link_items(at),
            Some(Act::Card(at)) => {
                self.trail.push(self.page);
                self.show(Page::Flow(at.into()));
                return self.menu(Act::Title);
            }
            Some(Act::Pane) => vec![Item::new("Schritt", "", Act::Step).signed(sign::PLUS), Item::new("Alles zeigen", "Strg+0", Act::Fit).signed(signs::FIT)],
            _ => return,
        };
        self.base.menu = Some(Menu::new(Rect::sized(self.base.scale.from(x), self.base.scale.from(y) - 4, 1, 1), items));
    }
    fn node_items(&self) -> Vec<Item<Act>> {
        let mut items = vec![Item::new("Verdoppeln", "Strg+D", Act::Copy).signed(signs::COPY)];
        if self.node().is_some_and(|node| node.kind.is_start()) {
            items.clear();
        }
        items.push(Item::new("Löschen", "Entf", Act::Drop).signed(signs::BIN));
        items
    }
    fn open(&mut self, act: Act, items: Vec<Item<Act>>) {
        self.base.menu = self.base.area_of(act).map(|from| Menu::new(from, items));
    }
    fn menu(&mut self, act: Act) {
        let from = self.base.area_of(act).unwrap_or(Rect::sized(50, 10, 10, 30));
        self.base.menu = Some(Menu::new(from, vec![Item::new("Umbenennen", "F2", Act::Rename).signed(signs::PEN), Item::new("Verdoppeln", "", Act::Double).signed(signs::COPY),
            Item::new("Sichern …", "Strg+S", Act::Export), Item::line(), Item::new("Löschen", "", Act::Remove).signed(signs::BIN)]));
    }
    fn fit(&mut self) {
        let Some(all) = self.flow().and_then(bounds) else { return };
        let to = Sight::fit(&all, (self.pane.width(), self.pane.height()));
        if self.sight.is_none() { self.sight = Some(to) } else { self.glide = Some((self.sight(), to, self.base.tick)) }
    }
    /// Der letzte Schwung Werte, mit dem ein Schritt gearbeitet hat
    fn bag_for(&self, id: u32) -> Option<Bag> {
        let report = self.autos[self.at()?].report.as_ref()?;
        report.passes.iter().filter(|pass| pass.link.2 == id).find_map(|pass| pass.bags.first()).cloned()
    }
    pub fn act(&mut self, act: Act) {
        if !matches!(act, Act::Restore | Act::Nothing) {
            self.toast = None;
        }
        match act {
            Act::Minimize | Act::Maximize | Act::Close | Act::Nothing | Act::Pane | Act::Node(_) | Act::Port(..) | Act::Search | Act::Picker | Act::NodeName => {}
            Act::Back => self.back(),
            Act::Load => self.jobs.push(Job::Load),
            Act::New => {
                self.add(Flow::new("Neue Automation"));
                self.pick(Picker { at: (42, 210), from: None, into: None, scroll: 0, hot: 0 });
            }
            Act::History => self.go(Page::History),
            Act::Undo => self.undo(),
            Act::Card(at) => self.go(Page::Flow(at.into())),
            Act::Switch(at) => self.switch(at.into()),
            Act::Sample(at) => {
                let flow = sample(at.into(), &Folders { downloads: &self.downloads, documents: &self.documents });
                self.add(flow);
            }
            Act::Row(at) => if let Some(auto) = self.row(at) {
                self.go(Page::Flow(auto));
                self.shown = self.autos[auto].report.is_some();
            },
            Act::Repeat(at) => if let Some(auto) = self.row(at) {
                self.go(Page::Flow(auto));
                self.again(auto);
            },
            Act::Again => if let Some(at) = self.at() {
                self.again(at);
            },
            Act::Title => self.menu(act),
            Act::Rename => {
                let name = self.text(Target::Title);
                self.write_in(Target::Title, &name);
                self.writing.as_mut().into_iter().for_each(|one| one.1.all());
            }
            Act::Double => if let Some(flow) = self.flow().cloned() {
                self.add(flow);
            },
            Act::Export => if let Some(flow) = self.flow() {
                let job = Job::Export(flow.name.clone(), flow.write());
                self.jobs.push(job);
            },
            Act::Remove => if let Some(at) = self.at() {
                let gone = self.autos.remove(at);
                self.trail.clear();
                self.show(Page::List);
                self.changed = true;
                self.toast = Some(Toast { text: format!("„{}“ ist gelöscht", gone.flow.name), gone: Some((at, gone)), since: self.base.tick });
            },
            Act::Restore => if let Some((at, auto)) = self.toast.take().and_then(|toast| toast.gone) {
                self.autos.insert(at.min(self.autos.len()), auto);
                self.changed = true;
            },
            Act::Link(at) => {
                let link = self.flow().and_then(|flow| flow.links.get(usize::from(at))).copied();
                let has = link.is_some_and(|link| self.report().is_some_and(|report| report.passes.iter().any(|pass| pass.link == (link.from, link.port, link.to))));
                if has {
                    (self.line, self.picked, self.bag, self.side_scroll) = (Some(at.into()), None, 0, 0);
                } else {
                    self.open(act, link_items(at));
                }
            }
            Act::Insert(at) => if let Some(flow) = self.flow() {
                let Some(&link) = flow.links.get(usize::from(at)) else { return };
                let Some(to) = flow.node(link.to) else { return };
                let at = (to.x, to.y);
                self.pick(Picker { at, from: None, into: Some(link), scroll: 0, hot: 0 });
            },
            Act::Cut(at) => {
                self.keep();
                if let Some(flow) = self.flow_mut().filter(|flow| usize::from(at) < flow.links.len()) {
                    flow.links.remove(at.into());
                }
            }
            Act::Step => self.step(),
            Act::Run if self.live.is_some() => self.jobs.push(Job::Stop),
            Act::Run => if let Some(at) = self.at() {
                self.start(at, None);
            },
            Act::Dry => self.dry = !self.dry,
            Act::Fit => self.fit(),
            Act::Kind(kind) => if let Some(picker) = self.picker.take() {
                self.writing = None;
                self.put(kind, picker);
            },
            Act::Drop => self.delete(),
            Act::Copy => if let Some(node) = self.node().filter(|node| !node.kind.is_start()).cloned() {
                let (x, y) = self.free((node.x, node.y));
                self.keep();
                if let Some(flow) = self.flow_mut() {
                    let id = flow.add(node.kind, x, y);
                    flow.nodes.pop();
                    flow.nodes.push(Node { id, x, y, ..node });
                    self.picked = Some(id);
                }
            },
            Act::Param(at) => {
                let (Some(param), Some(node)) = (self.param(at), self.node()) else { return };
                let (id, now) = (node.id, node.get(param.name).to_string());
                match param.sort {
                    Sort::Choice(all) => {
                        // Zur Wahl steht nur, was es an dieser Stelle gibt.
                        let offers = (param.name == "Prüfen").then(|| self.flow().map(|flow| flow.offers(id))).flatten();
                        let items = all.iter().enumerate().filter(|one| offers.as_ref().is_none_or(|offers| offers.contains(one.1)));
                        let items = items.map(|(option, text)| Item::new(text, "", Act::Option(at, option as u8)).checked(*text == now)).collect();
                        self.open(act, items);
                    }
                    Sort::Folder if self.flow().is_some_and(|flow| flow.offers(id).contains(&"Laufwerk")) => {
                        let items = vec![Item::new("Ordner wählen …", "", Act::Choose(at)).signed(signs::FOLDER), Item::new("Das angesteckte Laufwerk", "", Act::Drive(at)).signed(signs::DRIVE)];
                        self.open(act, items);
                    }
                    Sort::Folder | Sort::Program => self.act(Act::Choose(at)),
                    Sort::Switch => self.set(id, param.name, if now == YES { "" } else { YES }),
                    _ => {}
                }
            }
            Act::Option(at, option) => if let (Some(Param { name, sort: Sort::Choice(all), .. }), Some(id)) = (self.param(at), self.picked) {
                self.set(id, name, all[usize::from(option)]);
            },
            Act::Choose(at) => if let (Some(param), Some(id)) = (self.param(at), self.picked) {
                self.jobs.push(if param.sort == Sort::Program { Job::Program(id, param.name) } else { Job::Folder(id, param.name) });
            },
            Act::Drive(at) => if let (Some(param), Some(id)) = (self.param(at), self.picked) {
                self.set(id, param.name, "{Laufwerk}");
            },
            Act::Value(at) => if let (Some(id), Some(flow)) = (self.picked, self.flow()) {
                let items = flow.offers(id).into_iter().enumerate().map(|(offer, name)| Item::new(name, "", Act::Put(at, offer as u8))).collect();
                self.open(act, items);
            },
            Act::Put(at, offer) => if let Some(id) = self.picked {
                let Some(name) = self.flow().and_then(|flow| flow.offers(id).get(usize::from(offer)).copied()) else { return };
                let target = Target::Param(id, at);
                if self.writing.as_ref().is_none_or(|one| one.0 != target) {
                    let text = self.text(target);
                    self.write_in(target, &text);
                }
                self.insert(&format!("{{{name}}}"));
            },
            Act::Day(day) => if let Some(node) = self.node() {
                let new = days(node.get("Tage")) ^ 1 << day;
                // Einer bleibt übrig, sonst liefe sie nie.
                if new != 0 {
                    let (id, text) = (node.id, (0..7u8).filter(|day| new >> day & 1 == 1).map(|day| char::from(b'0' + day)).collect::<String>());
                    self.set(id, "Tage", &text);
                }
            },
            Act::Only => if let (Some(at), Some(node)) = (self.at(), self.node()) {
                let id = node.id;
                let first = self.flow().and_then(Flow::start).map(|start| start.id);
                let direct = self.flow().is_some_and(|flow| flow.links.iter().any(|link| link.to == id && Some(link.from) == first)) && !node.kind.needs_file();
                match self.bag_for(id).or(direct.then(Bag::default)) {
                    Some(bag) => self.start(at, Some((id, bag))),
                    None => self.say("Probier zuerst alles aus, dann gibt es Werte für diesen Schritt."),
                }
            },
            Act::More(by) => self.bag = self.bag.saturating_add_signed(by.into()),
            Act::Trouble => {
                let now = self.flow().map(|flow| flow.trouble);
                self.open(act, TROUBLES.iter().enumerate().map(|(at, (trouble, text))| Item::new(text, "", Act::SetTrouble(at as u8)).checked(Some(*trouble) == now)).collect());
            }
            Act::SetTrouble(at) => {
                self.keep();
                if let Some(flow) = self.flow_mut() {
                    flow.trouble = TROUBLES[usize::from(at)].0;
                }
            }
            Act::Allow if self.ask.is_none() => (self.ask, self.ask_scroll) = (self.at().map(Ask::On), 0),
            Act::Allow => self.allow(),
            Act::Deny => self.ask = None,
        }
    }
    fn again(&mut self, at: usize) {
        if self.live.is_some() {
            return self.say("Es läuft gerade noch eine Automation.");
        }
        let file = self.autos[at].file.clone();
        self.live = Some(Live { file: file.clone(), dry: false, now: None, done: vec![] });
        self.jobs.push(Job::Again(file));
    }
    /// Zu welcher Automation eine Zeile im Verlauf gehört
    pub(crate) fn row(&self, at: u16) -> Option<usize> {
        let line = self.history.get(usize::from(at))?;
        self.autos.iter().position(|auto| auto.file == line.file)
    }
    /// Wiederholen geht nur beim letzten Lauf, nur dessen Werte sind noch da.
    pub(crate) fn can_repeat(&self, at: u16) -> bool {
        let line = &self.history[usize::from(at)];
        line.failed > 0 && self.history.iter().find(|one| one.file == line.file) == Some(line) && self.row(at).is_some_and(|auto| self.autos[auto].report.as_ref().is_some_and(|report| !report.failures.is_empty()))
    }
    /// Ein Ordner oder Programm ist ausgesucht.
    pub fn chosen(&mut self, id: u32, name: &str, path: &str) {
        self.set(id, name, path);
        // Der Name des Schritts sagt dann mehr als „Öffnen“.
        if let Some(node) = self.flow_mut().and_then(|flow| flow.node_mut(id)).filter(|node| node.kind == Kind::Open && node.name == node.kind.title()) {
            let short = last(path);
            node.name = format!("{} öffnen", short.rsplit_once('.').map_or(short, |parts| parts.0));
        }
    }

    // Tasten
    pub fn key(&mut self, code: u32, ctrl: bool, shift: bool, alt: bool) -> bool {
        self.base.blink = self.base.tick;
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
        if self.ask.is_some() {
            match code {
                0xd => self.act(Act::Allow),
                0x1b => self.act(Act::Deny),
                _ => {}
            }
            return true;
        }
        if let Some(picker) = self.picker {
            let kinds = self.kinds();
            let hot = match code {
                0x1b => {
                    (self.picker, self.writing) = (None, None);
                    return true;
                }
                0xd => {
                    if let Some(&kind) = kinds.get(picker.hot) {
                        self.act(Act::Kind(kind));
                    }
                    return true;
                }
                0x26 => picker.hot.saturating_sub(2),
                0x28 => picker.hot + 2,
                9 if shift => picker.hot.saturating_sub(1),
                9 => picker.hot + 1,
                _ => usize::MAX,
            };
            if hot != usize::MAX {
                self.picker = Some(Picker { hot: hot.min(kinds.len().saturating_sub(1)), ..picker });
                return true;
            }
        }
        if let Some((target, entry)) = &mut self.writing {
            let target = *target;
            match code {
                0xd => self.leave(),
                0x1b if target == Target::Title => self.writing = None,
                0x1b => {
                    self.writing = None;
                    self.undo();
                }
                9 => self.next_field(shift),
                0x43 | 0x58 if ctrl => {
                    let text = entry.text[entry.selected()].into();
                    if code == 0x58 {
                        entry.insert("");
                        self.typed();
                    }
                    self.jobs.push(Job::Copy(text));
                }
                0x56 if ctrl => self.jobs.push(Job::Paste),
                _ => {
                    let before = entry.text.len();
                    let known = entry.key(code, ctrl, shift);
                    if known && entry.text.len() != before {
                        self.typed();
                    }
                    return known;
                }
            }
            return true;
        }
        let open = self.at().is_some();
        match code {
            0x25 if alt => self.back(),
            8 => self.back(),
            0x1b if self.picked.is_some() || self.line.is_some() => (self.picked, self.line) = (None, None),
            0x1b => self.back(),
            0x4e if ctrl => self.act(Act::New),
            0x4f if ctrl => self.act(Act::Load),
            0x53 if ctrl && open => self.act(Act::Export),
            0x5a if ctrl => self.undo(),
            0x44 if ctrl => self.act(Act::Copy),
            0x30 | 0x60 if ctrl && open => self.fit(),
            0x74 if open => self.act(Act::Run),
            0x71 if open => self.act(Act::Rename),
            0x2e => self.delete(),
            9 if self.picked.is_some() => self.next_field(shift),
            0x25..=0x28 if self.picked.is_some() => {
                let by = [(-STEP, 0), (0, -STEP), (STEP, 0), (0, STEP)][code as usize - 0x25];
                self.keep();
                if let Some(node) = self.picked.and_then(|id| self.flow_mut()?.node_mut(id)) {
                    (node.x, node.y) = (node.x + by.0, node.y + by.1);
                }
            }
            0x21 | 0x22 if !open => self.scroll = (self.scroll + if code == 0x21 { -400 } else { 400 }).clamp(0, self.most),
            _ => return false,
        }
        true
    }
    fn next_field(&mut self, back: bool) {
        let Some(node) = self.node() else { return self.leave() };
        let id = node.id;
        let all: Vec<Target> = node.params().filter(|param| is_field(param.sort)).filter_map(|param| node.kind.params().iter().position(|one| one.name == param.name)).map(|at| Target::Param(id, at as u8))
            .chain([Target::Name(id)]).collect();
        let at = self.writing.as_ref().and_then(|one| all.iter().position(|target| *target == one.0));
        let next = if back { at.unwrap_or(0) + all.len() - 1 } else { at.map_or(0, |at| at + 1) } % all.len();
        let text = self.text(all[next]);
        self.write_in(all[next], &text);
        self.writing.as_mut().into_iter().for_each(|one| one.1.all());
    }

    pub fn set_time(&mut self, now: u64) {
        self.base.tick = now;
        if let Some((from, to, since)) = self.glide {
            let left = GLIDE.saturating_sub(now.saturating_sub(since)) as i64 * 256 / GLIDE as i64;
            self.sight = Some(if left == 0 { to } else { from.between(to, 256 - left * left * left / 65_536) });
            if left == 0 {
                self.glide = None;
            }
        }
        if self.toast.as_ref().is_some_and(|toast| now > toast.since + SHOWN) {
            self.toast = None;
        }
    }
    pub fn next(&self) -> u32 {
        if self.glide.is_some() || self.live().is_some() { 15 } else { self.base.next() }
    }
}
pub(crate) fn is_field(sort: Sort) -> bool {
    matches!(sort, Sort::Text | Sort::Filled | Sort::Time | Sort::Number(..))
}
fn link_items(at: u16) -> Vec<Item<Act>> {
    vec![Item::new("Schritt einfügen", "", Act::Insert(at)).signed(sign::PLUS), Item::new("Trennen", "", Act::Cut(at)).signed(blatt::ui::CROSS)]
}
