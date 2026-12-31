// SPDX-License-Identifier: GPL-2.0-or-later
//! Was die Seite weiß und was ein Klick oder eine Taste ändert
use alloc::{format, string::{String, ToString}, vec, vec::Vec};
use aufgaben::{edit::{change, fresh, Change, Plan, AUTOMATIONS, IDLE, NETWORK, OWN, POWER}, time::{date, DAY}, words::{self, read_clock, read_day}, Task};
use blatt::{entry::Style, menu::Pressed, Acts, Base, Entry, Item, Menu};
use grafik::NORMAL;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    All,
    Own,
    Programs,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Name,
    Words,
    /// Datum oder Tag im Monat
    Day,
    Time,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Once,
    Daily,
    Weekly,
    Monthly,
    Logon,
    Boot,
    Idle,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Only {
    Power,
    Network,
    Idle,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Minimize,
    Maximize,
    Close,
    /// Zurück zur Liste, von dort zu den Bereichen
    Back,
    Tab(Tab),
    Load,
    New,
    /// Kennzahl aus dem Pfad
    Task(u64),
    Switch(u64),
    Start,
    Stop,
    Menu,
    Save,
    Delete,
    Undo,
    When,
    Plan(Kind),
    Weekday(u8),
    Program,
    Only(Only),
    Highest,
    Field(Field),
    More,
    Elevate,
    /// Dort öffnen, wo sie gebaut ist
    Automation,
}
impl Acts for Act {
    const MINIMIZE: Act = Act::Minimize;
    const MAXIMIZE: Act = Act::Maximize;
    const CLOSE: Act = Act::Close;
}
/// Auftrag an die Dienstverwaltung, Aufgaben stehen darin mit ihrem Pfad.
#[derive(Clone, Debug, PartialEq)]
pub enum Order {
    List,
    /// Pfad, Beschreibung, und ob sie erst einmal aus bleibt
    Add(String, String, bool),
    Set(String, String),
    Rename(String, String),
    Enable(String, bool),
    Run(String),
    Stop(String),
    Delete(String),
}
#[derive(Clone, Debug, PartialEq)]
pub enum Job {
    Order(Order),
    /// Ein Programm aussuchen, für eine neue Aufgabe oder die gewählte
    Program(bool),
    Load,
    /// Name und Inhalt
    Save(String, String),
    Copy(String),
    Paste,
    /// Zu den Bereichen des Admin Centers
    Leave,
    /// Dieselbe Seite noch einmal als Administrator
    Elevate,
    /// Name der Automation
    Automation(String),
}
/// Was die Dienstverwaltung über eine Aufgabe sagt. Alle Zeiten sind Sekunden seit 1970 an der Wand, 0 heißt nie.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Told {
    pub path: String,
    pub text: String,
    pub state: u32,
    pub result: u32,
    pub last: i64,
    pub next: i64,
    /// Darf dieses Programm sie ändern?
    pub managed: bool,
    pub history: Vec<(i64, u32)>,
    /// Name des Kontos, für das sie läuft
    pub who: String,
}
pub const RUNNING: u32 = 4;
pub const WAITING: u32 = 2;
/// Eine Zeile der Liste
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub told: Told,
    pub task: Task,
}
impl Line {
    fn new(told: Told) -> Option<Line> {
        Some(Line { task: Task::read(&told.text).ok()?, told })
    }
    pub fn name(&self) -> &str {
        name(&self.told.path)
    }
    pub fn key(&self) -> u64 {
        key(&self.told.path)
    }
    pub fn is_own(&self) -> bool {
        self.task.source == OWN
    }
    /// Gehört sie zu einer Automation?
    pub fn is_automation(&self) -> bool {
        self.task.source == AUTOMATIONS
    }
    pub fn plan(&self, zone: i64) -> Option<Plan> {
        match &self.task.triggers[..] {
            [one] => Plan::of(one, zone),
            _ => None,
        }
    }
}
const FIELDS: usize = 4;
/// So oft wird nachgesehen, in Millisekunden.
const LOOK: u64 = 2000;
/// Zeit für eine neue Aufgabe: abends um acht
const EVENING: i64 = 20 * 3600;

pub struct State {
    pub base: Base<Act>,
    pub jobs: Vec<Job>,
    pub tab: Tab,
    pub lines: Vec<Line>,
    pub loaded: bool,
    /// Pfad der gewählten Aufgabe
    pub chosen: Option<String>,
    pub entries: [Entry; FIELDS],
    pub focus: Option<Field>,
    dragging: bool,
    /// Meldung unten, vielleicht mit einer gelöschten Aufgabe zum Zurückholen
    pub note: Option<(String, Option<(String, String)>)>,
    /// Sekunden seit 1970 an der Wand und wie weit das vor der Weltzeit liegt
    pub now: i64,
    pub zone: i64,
    pub admin: bool,
    /// Alle Läufe, mit ihren Fehlernummern
    pub more: bool,
    /// Im schmalen Fenster ist die Aufgabe allein zu sehen.
    pub detail: bool,
    pub narrow: bool,
    /// Die Leiste mit den Bereichen ist nicht zu sehen, dorthin führt dann ein Pfeil.
    pub alone: bool,
    pub(crate) mark: grafik::Color,
    pub scroll: i32,
    pub side_scroll: i32,
    /// Wie weit sich beides schieben lässt und ab wo rechts die Aufgabe steht, vom letzten Zeichnen
    pub(crate) most: (i32, i32),
    pub(crate) side: i32,
    looked: u64,
    /// Aufträge, auf die noch keine Antwort kam
    busy: u32,
}
impl Default for State {
    fn default() -> Self {
        State { base: Base::default(), jobs: vec![], tab: Tab::All, lines: vec![], loaded: false, chosen: None, entries: core::array::from_fn(|_| Entry::default()), focus: None, dragging: false, note: None, now: 0, zone: 0,
            admin: false, more: false, detail: false, narrow: false, alone: false, mark: crate::COLOR, scroll: 0, side_scroll: 0, most: (0, 0), side: i32::MAX, looked: 0, busy: 0 }
    }
}
pub fn name(path: &str) -> &str {
    path.rsplit('\\').next().unwrap_or(path)
}
fn key(path: &str) -> u64 {
    path.bytes().fold(0xcbf2_9ce4_8422_2325, |sum, byte| (sum ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3))
}
/// Was dem Benutzer zu sagen ist
fn problem(code: u32) -> &'static str {
    match code {
        0x8007_0005 => "Dafür braucht es Administratorrechte.",
        0x8007_00b7 => "So heißt schon eine andere Aufgabe.",
        0x8007_007b => "Dieser Name geht nicht.",
        0x8007_0032 => "Diese Aufgabe startet bei einem Ereignis. Das kann NyuOS noch nicht.",
        0x8007_0534 => "Das Konto, für das sie laufen soll, gibt es hier nicht.",
        0x8007_0002 => "Diese Aufgabe gibt es nicht mehr.",
        0x8004_1326 => "Schalte die Aufgabe erst ein.",
        0x8004_1328 => "Diese Aufgabe startet nur von selbst.",
        0x8004_131f => "Sie läuft schon.",
        0x8004_130b => "Sie ist schon fertig.",
        0x8004_1316..=0x8004_131d => "Darin steht keine Aufgabe, die NyuOS versteht.",
        _ => "Das ging gerade nicht. Versuch es gleich noch einmal.",
    }
}
impl State {
    pub fn shown(&self) -> impl Iterator<Item = &Line> {
        let tab = self.tab;
        self.lines.iter().filter(move |line| match tab {
            Tab::All => true,
            Tab::Own => line.is_own(),
            Tab::Programs => !line.is_own(),
        })
    }
    pub fn line(&self) -> Option<&Line> {
        self.lines.iter().find(|line| Some(&line.told.path) == self.chosen.as_ref())
    }
    fn order(&mut self, order: Order) {
        self.busy += u32::from(order != Order::List);
        self.jobs.push(Job::Order(order));
    }
    fn say(&mut self, text: &str) {
        self.note = Some((text.into(), None));
    }
    /// Vor jedem Ereignis: die Zeit, und ob es etwas nachzusehen gibt
    pub fn set_time(&mut self, now: u64) {
        self.base.tick = now;
        if self.looked == 0 || now >= self.looked + LOOK {
            self.looked = now;
            self.order(Order::List);
        }
    }
    pub fn choose(&mut self, path: Option<String>) {
        self.leave();
        (self.chosen, self.side_scroll, self.more) = (path, 0, false);
        self.fill();
    }
    /// Schreibt in die Felder, was gilt.
    fn fill(&mut self) {
        let Some(line) = self.line() else { return };
        let plan = line.plan(self.zone);
        let day = match plan {
            Some(Plan::Once(start)) => words::day(start),
            Some(Plan::Monthly(_, day)) => day.to_string(),
            _ => String::new(),
        };
        let texts = [line.name().into(), line.task.commands.first().map_or(String::new(), |command| command.arguments.clone()), day, plan.and_then(Plan::start).map_or(String::new(), words::clock)];
        for (entry, text) in self.entries.iter_mut().zip(texts) {
            if entry.text != text {
                *entry = Entry::new(&text);
            }
        }
    }
    pub fn is_right(&self, field: Field) -> bool {
        let text = &self.entries[field as usize].text;
        match field {
            Field::Name => !text.trim().is_empty() && text.chars().count() <= 100 && !text.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|']) && !text.trim().ends_with('.'),
            Field::Words => true,
            Field::Time => read_clock(text).is_some(),
            Field::Day => match self.line().and_then(|line| line.plan(self.zone)) {
                Some(Plan::Monthly(..)) => text.trim().trim_end_matches('.').parse::<u8>().is_ok_and(|day| (1..=31).contains(&day)),
                _ => read_day(text, self.now).is_some(),
            },
        }
    }
    /// Ändert die gewählte Aufgabe. Zu sehen ist das gleich, die Dienstverwaltung hat aber das letzte Wort.
    fn edit(&mut self, changes: &[Change]) {
        let Some(path) = self.chosen.clone() else { return };
        let Some(line) = self.lines.iter_mut().find(|line| line.told.path == path && line.told.managed) else { return };
        let Ok(text) = change(&line.told.text, changes) else { return };
        let Ok(task) = Task::read(&text) else { return };
        if task == line.task {
            return;
        }
        (line.told.text, line.task) = (text.clone(), task);
        self.order(Order::Set(path, text));
        self.fill();
    }
    fn plan(&mut self, plan: Plan) {
        let user = self.line().and_then(|line| line.task.user.clone());
        self.edit(&[Change::Start(plan, user.as_deref())]);
    }
    /// Der Benutzer verlässt das Feld.
    fn leave(&mut self) {
        let Some(field) = self.focus.take() else { return };
        let Some(line) = self.line().filter(|_| self.is_right(field)) else { return self.fill() };
        let text = self.entries[field as usize].text.trim().to_string();
        let plan = line.plan(self.zone);
        match field {
            Field::Name if text != line.name() => {
                let old = line.told.path.clone();
                let new = format!("{}{text}", &old[..old.len() - line.name().len()]);
                self.order(Order::Rename(old, new));
            }
            Field::Name => {}
            Field::Words => if let Some(command) = line.task.commands.first().cloned() {
                self.edit(&[Change::Command(&command.path, &text, &command.folder)]);
            },
            Field::Time => if let (Some(plan), Some(clock)) = (plan, read_clock(&text)) {
                let at = |start: i64| start.div_euclid(DAY) * DAY + clock;
                self.plan(match plan {
                    Plan::Once(start) => Plan::Once(at(start)),
                    Plan::Daily(start) => Plan::Daily(at(start)),
                    Plan::Weekly(start, days) => Plan::Weekly(at(start), days),
                    Plan::Monthly(start, day) => Plan::Monthly(at(start), day),
                    other => other,
                });
            },
            Field::Day => match plan {
                Some(Plan::Once(start)) => if let Some(day) = read_day(&text, self.now) {
                    self.plan(Plan::Once(day + start.rem_euclid(DAY)));
                },
                Some(Plan::Monthly(start, _)) => if let Ok(day) = text.trim_end_matches('.').parse() {
                    self.plan(Plan::Monthly(start, day));
                },
                _ => {}
            },
        }
        self.fill();
    }
    fn free(&self, wanted: &str) -> String {
        let is_taken = |path: &str| self.lines.iter().any(|line| line.told.path.to_lowercase() == path.to_lowercase());
        let mut path = format!("\\{wanted}");
        let mut count = 2;
        while is_taken(&path) {
            path = format!("\\{wanted} {count}");
            count += 1;
        }
        path
    }
    /// Der Benutzer hat ein Programm ausgesucht.
    pub fn program(&mut self, new: bool, path: &str) {
        if !new {
            let words = self.line().and_then(|line| line.task.commands.first()).map_or(String::new(), |command| command.arguments.clone());
            return self.edit(&[Change::Command(path, &words, "")]);
        }
        let file = name(path);
        let plain = file.rsplit_once('.').map_or(file, |(name, _)| name);
        let start = self.now.div_euclid(DAY) * DAY + EVENING;
        if let Ok(text) = change(&fresh(), &[Change::Start(Plan::Daily(start), None), Change::Command(path, "", "")]) {
            let path = self.free(plain);
            self.order(Order::Add(path, text, true));
        }
    }
    /// Eine Beschreibung aus einer Datei. Sie bleibt aus, bis der Benutzer sie einschaltet.
    pub fn load(&mut self, file: &str, data: &[u8]) {
        let text = xml::decode(data).ok().map(|text| text.into_owned()).filter(|text| Task::read(text).is_ok());
        let Some(text) = text else { return self.say("In dieser Datei steht keine Aufgabe, die NyuOS versteht.") };
        let file = name(file);
        let path = self.free(file.rsplit_once('.').map_or(file, |(name, _)| name));
        self.order(Order::Add(path, text, true));
    }
    /// Die Dienstverwaltung hat geantwortet, dahinter steht, was jetzt gilt.
    pub fn answered(&mut self, order: Order, answer: Result<(), u32>, all: Option<Vec<Told>>) {
        self.busy -= u32::from(order != Order::List && self.busy > 0);
        let done = answer.is_ok();
        if let Err(code) = answer {
            self.say(problem(code));
        }
        let mut show = None;
        match order {
            Order::Add(path, _, off) if done => {
                if off {
                    self.say("Angelegt. Sie ist noch aus.");
                }
                show = Some(path);
            }
            Order::Rename(old, new) if done && self.chosen.as_ref() == Some(&old) => self.chosen = Some(new),
            Order::Delete(path) if done => if let Some(line) = self.lines.iter().find(|line| line.told.path == path) {
                self.note = Some((format!("„{}“ gelöscht", line.name()), Some((path, line.told.text.clone()))));
                self.detail = false;
            },
            _ => {}
        }
        // Kam inzwischen noch eine Änderung dazu, ist diese Liste schon alt.
        if let Some(all) = all.filter(|_| self.busy == 0) {
            self.lines = all.into_iter().filter_map(Line::new).collect();
            self.lines.sort_by_cached_key(|line| (line.name().to_lowercase(), line.told.path.clone()));
            self.loaded = true;
            if let Some(path) = show {
                self.tab = Tab::All;
                self.choose(Some(path));
                self.detail = true;
            } else if self.line().is_none() {
                let first = self.shown().next().map(|line| line.told.path.clone());
                self.focus = None;
                self.choose(first);
            } else if self.focus.is_none() {
                self.fill();
            }
        }
    }
    pub fn style(&self, field: Field) -> Style {
        Style { font: &NORMAL, right: false, focused: self.focus == Some(field), wrong: !self.is_right(field) }
    }
    fn focus(&mut self, field: Field) {
        if self.focus != Some(field) {
            self.leave();
        }
        (self.focus, self.base.blink) = (Some(field), self.base.tick);
    }
    pub fn press(&mut self, x: i32, y: i32) {
        let had = self.base.menu.is_some();
        match self.base.press(x, y) {
            Some(Act::Field(field)) => {
                self.focus(field);
                self.dragging = true;
                self.place(field, x, false);
            }
            None if !had => self.leave(),
            _ => {}
        }
    }
    fn place(&mut self, field: Field, x: i32, extend: bool) {
        let Some(area) = self.base.area_of(Act::Field(field)) else { return };
        let (style, x) = (self.style(field), self.base.scale.from(x));
        let entry = &mut self.entries[field as usize];
        let at = entry.at(&area, &style, x);
        entry.go(at, extend);
    }
    pub fn hover(&mut self, x: i32, y: i32) -> bool {
        let changed = self.base.hover(x, y);
        let Some(field) = self.focus.filter(|_| self.dragging) else { return changed };
        self.place(field, x, true);
        true
    }
    pub fn release(&mut self, x: i32, y: i32) {
        self.dragging = false;
        if let Some(act) = self.base.release(x, y) {
            self.act(act);
        }
    }
    pub fn wheel(&mut self, delta: i32, x: i32) {
        self.base.menu = None;
        let by = -delta / 2;
        if self.base.scale.from(x) >= self.side { self.side_scroll = (self.side_scroll + by).clamp(0, self.most.1) } else { self.scroll = (self.scroll + by).clamp(0, self.most.0) }
    }
    fn open(&mut self, act: Act, items: Vec<Item<Act>>) {
        self.base.menu = self.base.area_of(act).map(|from| Menu::new(from, items));
    }
    fn path(&self, wanted: u64) -> Option<String> {
        self.lines.iter().find(|line| line.key() == wanted).map(|line| line.told.path.clone())
    }
    pub fn act(&mut self, act: Act) {
        if !matches!(act, Act::Field(_) | Act::Undo) {
            self.note = None;
            self.leave();
        }
        match act {
            Act::Minimize | Act::Maximize | Act::Close | Act::Field(_) => {}
            Act::Back if self.detail && self.narrow => self.detail = false,
            Act::Back => self.jobs.push(Job::Leave),
            Act::Tab(tab) => {
                (self.tab, self.scroll, self.detail) = (tab, 0, false);
                if self.shown().all(|line| Some(&line.told.path) != self.chosen.as_ref()) {
                    let first = self.shown().next().map(|line| line.told.path.clone());
                    self.choose(first);
                }
            }
            Act::Load => self.jobs.push(Job::Load),
            Act::New => self.jobs.push(Job::Program(true)),
            Act::Task(wanted) => {
                let path = self.path(wanted);
                if path != self.chosen {
                    self.choose(path);
                }
                self.detail = true;
            }
            Act::Switch(wanted) => {
                let Some(line) = self.lines.iter_mut().find(|line| line.key() == wanted) else { return };
                if !line.told.managed {
                    return self.say(problem(0x8007_0005));
                }
                line.task.enabled = !line.task.enabled;
                let order = Order::Enable(line.told.path.clone(), line.task.enabled);
                self.order(order);
            }
            Act::Start => if let Some(path) = self.chosen.clone() {
                self.order(Order::Run(path));
            },
            Act::Stop => if let Some(path) = self.chosen.clone() {
                self.order(Order::Stop(path));
            },
            Act::Menu => {
                let managed = self.line().is_some_and(|line| line.told.managed);
                let mut items = vec![Item::new("Als XML sichern …", "", Act::Save)];
                if managed {
                    items.push(Item::new("Löschen", "Entf", Act::Delete));
                }
                self.open(act, items);
            }
            Act::Save => if let Some(line) = self.line() {
                let job = Job::Save(format!("{}.xml", line.name()), line.told.text.clone());
                self.jobs.push(job);
            },
            Act::Delete => if let Some(path) = self.line().filter(|line| line.told.managed).map(|line| line.told.path.clone()) {
                self.order(Order::Delete(path));
            },
            Act::Undo => if let Some((_, Some((path, text)))) = self.note.take() {
                self.order(Order::Add(path, text, false));
            },
            Act::When => {
                let plan = self.line().and_then(|line| line.plan(self.zone));
                let mut all = vec![(Kind::Daily, "Täglich"), (Kind::Weekly, "An Wochentagen"), (Kind::Monthly, "Einmal im Monat"), (Kind::Once, "Nur einmal"), (Kind::Logon, "Beim Anmelden"), (Kind::Idle, "Wenn nichts los ist")];
                if self.admin {
                    all.insert(5, (Kind::Boot, "Beim Einschalten"));
                }
                let now = plan.map(kind);
                self.open(act, all.into_iter().map(|(kind, text)| Item::new(text, "", Act::Plan(kind)).checked(Some(kind) == now)).collect());
            }
            Act::Plan(wanted) => {
                let old = self.line().and_then(|line| line.plan(self.zone));
                if old.map(kind) == Some(wanted) {
                    return;
                }
                let today = self.now.div_euclid(DAY);
                let start = today * DAY + old.and_then(Plan::start).map_or(EVENING, |start| start.rem_euclid(DAY));
                self.plan(match wanted {
                    Kind::Once => Plan::Once(if start > self.now { start } else { start + DAY }),
                    Kind::Daily => Plan::Daily(start),
                    Kind::Weekly => Plan::Weekly(start, 1 << aufgaben::time::weekday(today)),
                    Kind::Monthly => Plan::Monthly(start, date(today).2 as u8),
                    Kind::Logon => Plan::Logon,
                    Kind::Boot => Plan::Boot,
                    Kind::Idle => Plan::Idle,
                });
            }
            Act::Weekday(day) => if let Some(Plan::Weekly(start, days)) = self.line().and_then(|line| line.plan(self.zone)) {
                // Einer bleibt übrig, sonst liefe sie nie.
                if days != 1 << day {
                    self.plan(Plan::Weekly(start, days ^ 1 << day));
                }
            },
            Act::Program => self.jobs.push(Job::Program(false)),
            Act::Only(only) => if let Some(task) = self.line().map(|line| &line.task) {
                let (name, on) = match only {
                    Only::Power => (POWER, task.power),
                    Only::Network => (NETWORK, task.network),
                    Only::Idle => (IDLE, task.idle),
                };
                self.edit(&[Change::Switch(name, !on)]);
            },
            Act::Highest => if let Some(on) = self.line().map(|line| line.task.highest) {
                self.edit(&[Change::Highest(!on)]);
            },
            Act::More => self.more = !self.more,
            Act::Elevate => self.jobs.push(Job::Elevate),
            Act::Automation => if let Some(line) = self.line() {
                let job = Job::Automation(line.name().into());
                self.jobs.push(job);
            },
        }
    }
    /// `false`, wenn die Taste hier nichts bedeutet
    pub fn key(&mut self, code: u32, ctrl: bool, shift: bool) -> bool {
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
        if code == 9 {
            let all: Vec<Field> = [Field::Name, Field::Words, Field::Day, Field::Time].into_iter().filter(|field| self.base.area_of(Act::Field(*field)).is_some()).collect();
            if all.is_empty() {
                return false;
            }
            let at = self.focus.and_then(|focus| all.iter().position(|field| *field == focus));
            let next = if shift { at.unwrap_or(0) + all.len() - 1 } else { at.map_or(0, |at| at + 1) } % all.len();
            self.focus(all[next]);
            self.entries[all[next] as usize].all();
            return true;
        }
        if let Some(field) = self.focus {
            let entry = &mut self.entries[field as usize];
            match code {
                0xd => self.leave(),
                0x1b => {
                    self.focus = None;
                    self.fill();
                }
                0x43 | 0x58 if ctrl => {
                    let text = entry.text[entry.selected()].into();
                    if code == 0x58 {
                        entry.insert("");
                    }
                    self.jobs.push(Job::Copy(text));
                }
                0x56 if ctrl => self.jobs.push(Job::Paste),
                _ => return entry.key(code, ctrl, shift),
            }
            return true;
        }
        match code {
            0x1b if self.detail && self.narrow => self.detail = false,
            0x74 => self.order(Order::List),
            0x2e => self.act(Act::Delete),
            0x26 | 0x28 => {
                let paths: Vec<String> = self.shown().map(|line| line.told.path.clone()).collect();
                let at = paths.iter().position(|path| Some(path) == self.chosen.as_ref());
                let next = if code == 0x26 { at.map(|at| at.saturating_sub(1)) } else { Some(at.map_or(0, |at| at + 1)) };
                if let Some(path) = next.and_then(|next| paths.get(next)) {
                    self.choose(Some(path.clone()));
                }
            }
            0x20 => if let Some(line) = self.line() {
                let wanted = line.key();
                self.act(Act::Switch(wanted));
            },
            _ => return false,
        }
        true
    }
    pub fn insert(&mut self, text: &str) {
        let Some(field) = self.focus else { return };
        self.entries[field as usize].insert(text);
        self.base.blink = self.base.tick;
    }
}
fn kind(plan: Plan) -> Kind {
    match plan {
        Plan::Once(_) => Kind::Once,
        Plan::Daily(_) => Kind::Daily,
        Plan::Weekly(..) => Kind::Weekly,
        Plan::Monthly(..) => Kind::Monthly,
        Plan::Logon => Kind::Logon,
        Plan::Boot => Kind::Boot,
        Plan::Idle => Kind::Idle,
    }
}
