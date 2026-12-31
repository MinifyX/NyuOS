// SPDX-License-Identifier: GPL-2.0-or-later
//! Was die Seite weiß und was ein Klick oder eine Taste ändert
use alloc::{format, string::{String, ToString}, vec, vec::Vec};
use blatt::{entry::Style, menu::Pressed, Acts, Base, Entry, Item, Menu};
use grafik::{sign, NORMAL};
use netz::{filter::{read_filters, read_peers, read_ports, slot_of, write_line, write_peers, write_ports, Defaults, Filter, Peers, Preset, Protocol, Until}, firewall::{DOMAIN, PRIVATE, PUBLIC}};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    In,
    Out,
    Blocked,
    Test,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Name,
    Ports,
    Peers,
    TestIp,
    TestPort,
}
/// Wofür ein Programm gewählt wird
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum For {
    New,
    Rule,
    Test,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Minimize,
    Maximize,
    Close,
    /// Zurück zur Liste, von dort zu den Bereichen
    Back,
    Tab(Tab),
    Keep,
    Save,
    Load,
    New,
    NewProgram,
    NewPort,
    NewSsh,
    NewEmpty,
    Net(usize),
    /// Netz, von außen ganz zu oder nach außen streng, an oder aus
    Preset(usize, bool, bool),
    Rule(u32),
    Switch(u32),
    Delete,
    Undo,
    Blocks(bool),
    Program,
    /// Eins der bekannten Programme, 0 = alle
    Known(For, usize),
    Browse(For),
    Protocol(Protocol),
    Peers,
    Everywhere,
    Near,
    Typed,
    InNet(u8),
    Until,
    Always,
    Hour,
    Restart,
    Apply,
    Discard,
    /// Das Programm ist ein anderes als beim Erlauben. Es soll wieder gelten.
    Renew,
    Field(Field),
    Blocked(usize),
    TestProgram,
    TestIn(bool),
    TestTcp(bool),
    Test,
}
impl Acts for Act {
    const MINIMIZE: Act = Act::Minimize;
    const MAXIMIZE: Act = Act::Maximize;
    const CLOSE: Act = Act::Close;
}
/// Worauf eine Antwort des Kernels wartet
#[derive(Clone, Debug, PartialEq)]
pub enum Sent {
    List,
    Set(Filter),
    Drop(Filter),
    Preset,
    Blocked,
    Test,
}
/// Was außerhalb zu tun ist
#[derive(Clone, Debug, PartialEq)]
pub enum Job {
    Order(Sent, String),
    Program(For),
    Save(String),
    Load,
    Copy(String),
    Paste,
    /// Zu den Bereichen des Admin Centers
    Leave,
}
/// Eine Zeile unter „Blockiert“
#[derive(Clone, Debug, PartialEq)]
pub struct Stopped {
    pub at: u64,
    pub count: u32,
    pub incoming: bool,
    pub tcp: bool,
    pub ip: String,
    pub port: u16,
    pub why: String,
    pub path: String,
}
pub struct Try {
    pub path: String,
    pub incoming: bool,
    pub tcp: bool,
    /// Kommt es durch und warum. `None` in der Mitte: Es wird gefragt.
    pub answer: Option<(Option<bool>, String)>,
}
pub const NETS: [(&str, u8); 3] = [("Privat", PRIVATE), ("Domäne", DOMAIN), ("Öffentlich", PUBLIC)];
const FIELDS: usize = 5;
/// So oft wird nachgesehen, in Millisekunden.
const LOOK: u64 = 1000;

pub struct State {
    pub base: Base<Act>,
    pub jobs: Vec<Job>,
    pub tab: Tab,
    pub filters: Vec<Filter>,
    pub defaults: Defaults,
    /// Regeln, deren Programm sich geändert hat
    pub stale: Vec<u32>,
    pub net: u8,
    /// Sekunden seit 1970 beim letzten Nachsehen und wie weit die Ortszeit davor liegt
    pub now: u64,
    pub zone: i64,
    pub loaded: bool,
    pub blocked: Vec<Stopped>,
    pub chosen: Option<u32>,
    /// Die gewählte Regel, wie sie gerade eingestellt ist
    pub draft: Option<Filter>,
    /// Die Adresse wird eingetippt.
    pub typed: bool,
    pub entries: [Entry; FIELDS],
    pub focus: Option<Field>,
    dragging: bool,
    pub test: Try,
    /// Meldung unten, vielleicht mit einer gelöschten Regel zum Zurückholen
    pub note: Option<(String, Option<Filter>)>,
    /// Im schmalen Fenster ist die Regel allein zu sehen.
    pub detail: bool,
    pub narrow: bool,
    /// Die Leiste mit den Bereichen ist nicht zu sehen, dorthin führt dann ein Pfeil.
    pub alone: bool,
    /// Farbe des Symbols neben dem Titel
    pub(crate) mark: grafik::Color,
    /// Eine Änderung ist unterwegs, vielleicht wartet eine Karte auf ein Ja.
    pub busy: bool,
    pub scroll: i32,
    pub side_scroll: i32,
    /// Wie weit sich beides schieben lässt und ab wo rechts die Regel steht, vom letzten Zeichnen
    pub(crate) most: (i32, i32),
    pub(crate) side: i32,
    looked: u64,
    programs: Vec<String>,
}
impl Default for State {
    fn default() -> Self {
        State { base: Base::default(), jobs: vec![], tab: Tab::In, filters: vec![], defaults: Defaults::default(), stale: vec![], net: PRIVATE, now: 0, zone: 0, loaded: false, blocked: vec![], chosen: None, draft: None,
            typed: false, entries: core::array::from_fn(|_| Entry::default()), focus: None, dragging: false, test: Try { path: String::new(), incoming: true, tcp: true, answer: None }, note: None, detail: false, narrow: false, alone: false, mark: crate::COLOR,
            busy: false, scroll: 0, side_scroll: 0, most: (0, 0), side: i32::MAX, looked: 0, programs: vec![] }
    }
}
/// Name einer Datei ohne Ordner
pub fn file(path: &str) -> &str {
    path.rsplit('\\').next().unwrap_or(path)
}
fn plain(path: &str) -> String {
    let name = file(path);
    name.strip_suffix(".exe").or(name.strip_suffix(".EXE")).unwrap_or(name).into()
}
impl State {
    pub fn shown(&self) -> impl Iterator<Item = &Filter> {
        let incoming = self.tab == Tab::In;
        self.filters.iter().filter(move |filter| filter.incoming == incoming)
    }
    fn order(&mut self, sent: Sent, text: String) {
        self.busy |= matches!(sent, Sent::Set(_) | Sent::Drop(_) | Sent::Preset);
        self.jobs.push(Job::Order(sent, text));
    }
    pub fn refresh(&mut self) {
        self.looked = self.base.tick;
        match self.tab {
            Tab::Blocked => self.order(Sent::Blocked, "blockiert".into()),
            _ => self.order(Sent::List, "liste".into()),
        }
    }
    /// Vor jedem Ereignis: die Zeit, und ob es etwas nachzusehen gibt
    pub fn set_time(&mut self, now: u64) {
        self.base.tick = now;
        let wait = if self.tab == Tab::Blocked { LOOK } else { 5 * LOOK };
        if self.looked == 0 || now >= self.looked + wait {
            self.refresh();
        }
    }
    pub fn saved(&self) -> Option<&Filter> {
        self.filters.iter().find(|filter| Some(filter.id) == self.chosen)
    }
    /// Ist etwas eingestellt, was noch nicht gilt?
    pub fn is_changed(&self) -> bool {
        self.draft.as_ref().zip(self.saved()).is_some_and(|(draft, saved)| Filter { last: 0, ..draft.clone() } != Filter { last: 0, ..saved.clone() })
    }
    /// Stimmt, was in den Feldern der Regel steht?
    pub fn is_right(&self, field: Field) -> bool {
        let text = &self.entries[field as usize].text;
        match field {
            Field::Name => !text.trim().is_empty() && text.chars().count() <= netz::filter::MOST_NAME,
            Field::Ports => read_ports(text).is_some(),
            Field::Peers => !self.typed || read_peers(text).is_some_and(|peers| peers != Peers::default()),
            Field::TestIp => self.ip().is_some(),
            Field::TestPort => self.port().is_some(),
        }
    }
    fn ip(&self) -> Option<String> {
        let text = &self.entries[Field::TestIp as usize].text;
        read_peers(text).filter(|peers| !peers.near && peers.ranges.len() == 1 && peers.ranges[0].0 == peers.ranges[0].1).map(|peers| write_peers(&peers))
    }
    fn port(&self) -> Option<u16> {
        self.entries[Field::TestPort as usize].text.trim().parse().ok().filter(|&port| port != 0)
    }
    /// Ein Klick auf eine Regel oder eine neue
    pub fn choose(&mut self, id: Option<u32>) {
        self.leave();
        self.chosen = id;
        self.draft = self.saved().cloned();
        self.fill();
        self.side_scroll = 0;
    }
    fn fill(&mut self) {
        let Some(draft) = &self.draft else { return };
        self.typed = !draft.peers.ranges.is_empty();
        self.entries[Field::Name as usize] = Entry::new(&draft.name);
        self.entries[Field::Ports as usize] = Entry::new(&write_ports(&draft.ports));
        self.entries[Field::Peers as usize] = Entry::new(&if self.typed { write_peers(&draft.peers) } else { String::new() });
        self.focus = None;
    }
    /// Übernimmt, was in den Feldern steht, soweit es stimmt.
    fn take(&mut self) {
        let text = |field: Field| &self.entries[field as usize].text;
        let (name, ports) = (self.is_right(Field::Name).then(|| text(Field::Name).trim().to_string()), read_ports(text(Field::Ports)));
        let peers = if self.typed { read_peers(text(Field::Peers)).filter(|peers| *peers != Peers::default()) } else { None };
        let Some(draft) = &mut self.draft else { return };
        name.into_iter().for_each(|name| draft.name = name);
        ports.into_iter().for_each(|ports| draft.ports = ports);
        peers.into_iter().for_each(|peers| draft.peers = peers);
    }
    /// Eine Regel, die aus ist, lässt nichts durch und hält nichts auf. Sie wird gleich gespeichert, sonst fragt erst ein Knopf.
    fn settle(&mut self) {
        self.take();
        if self.saved().is_some_and(|saved| !saved.on) && self.is_changed() {
            self.apply();
        }
    }
    fn apply(&mut self) {
        let Some(draft) = self.draft.clone().filter(|draft| draft.is_good()) else { return };
        self.order(Sent::Set(draft.clone()), format!("setze\n{}", write_line(&draft)));
    }
    /// Der Benutzer verlässt das Feld.
    fn leave(&mut self) {
        if self.focus.take().is_some_and(|field| matches!(field, Field::Name | Field::Ports | Field::Peers)) {
            self.settle();
        }
    }
    fn edit(&mut self, work: impl FnOnce(&mut Filter)) {
        self.leave();
        if let Some(draft) = &mut self.draft {
            work(draft);
        }
        self.settle();
    }
    /// Legt eine Regel an. Sie ist erst aktiv, wenn der Benutzer sie einschaltet.
    fn add(&mut self, new: Filter) {
        self.leave();
        self.tab = if new.incoming { Tab::In } else { Tab::Out };
        let new = Filter { id: 0, on: false, nets: if new.nets == 0 { self.net } else { new.nets }, ..new };
        self.order(Sent::Set(new.clone()), format!("setze\n{}", write_line(&new)));
    }
    fn blank(&self) -> Filter {
        let incoming = self.tab != Tab::Out;
        Filter { name: "Neue Regel".into(), incoming, protocol: Protocol::Tcp, peers: Peers { near: incoming, ranges: vec![] }, ..Filter::default() }
    }
    /// Programme, die hier schon vorkommen, damit man sie nicht suchen muss
    fn known(&mut self) {
        let mut all: Vec<String> = vec![];
        for path in self.filters.iter().map(|filter| &filter.path).chain(self.blocked.iter().map(|one| &one.path)).chain([&self.test.path]) {
            if !path.is_empty() && all.len() < 12 && !all.iter().any(|other| other.eq_ignore_ascii_case(path)) {
                all.push(path.clone());
            }
        }
        all.sort_by_key(|path| file(path).to_lowercase());
        self.programs = all;
    }
    fn open(&mut self, act: Act, items: Vec<Item<Act>>) {
        self.base.menu = self.base.area_of(act).map(|from| Menu::new(from, items));
    }
    fn programs(&mut self, act: Act, what: For) {
        self.known();
        let now = if what == For::Test { self.test.path.clone() } else { self.draft.as_ref().map_or(String::new(), |draft| draft.path.clone()) };
        let mut items = vec![Item::new("Alle Programme", "", Act::Known(what, 0)).checked(now.is_empty())];
        items.extend(self.programs.iter().enumerate().map(|(at, path)| Item::new(file(path), "", Act::Known(what, at + 1)).checked(path.eq_ignore_ascii_case(&now))));
        items.extend([Item::line(), Item::new("Programm suchen …", "", Act::Browse(what))]);
        self.open(act, items);
    }
    /// Der Benutzer hat ein Programm ausgesucht.
    pub fn program(&mut self, what: For, path: String) {
        match what {
            For::New => {
                let new = Filter { name: plain(&path), path, ..self.blank() };
                self.add(new);
            }
            For::Rule => self.edit(|draft| (draft.path, draft.hash) = (path, [0; 32])),
            For::Test => (self.test.path, self.test.answer) = (path, None),
        }
    }
    /// Was in einer gesicherten Datei steht. Alles daraus kommt ausgeschaltet dazu, damit niemand mit einer Datei die Firewall öffnet.
    pub fn load(&mut self, text: &str) {
        let Some((filters, _)) = read_filters(text) else {
            self.note = Some(("In dieser Datei stehen keine Regeln der NyuOS-Firewall.".into(), None));
            return;
        };
        let bare = |filter: &Filter| Filter { id: 0, on: false, last: 0, hash: [0; 32], ..filter.clone() };
        let new: Vec<Filter> = filters.iter().map(bare).filter(|new| !self.filters.iter().any(|old| bare(old) == *new)).collect();
        self.note = Some((match new.len() {
            0 => "Alle Regeln aus der Datei gibt es schon.".into(),
            1 => "Eine Regel eingelesen. Sie ist noch aus.".into(),
            count => format!("{count} Regeln eingelesen. Sie sind noch aus."),
        }, None));
        for filter in new {
            self.jobs.push(Job::Order(Sent::List, format!("setze\n{}", write_line(&filter))));
        }
        self.refresh();
    }
    /// Der Kernel hat geantwortet. Ein leerer Fehler heißt: Der Benutzer hat Nein gesagt.
    pub fn answered(&mut self, sent: Sent, answer: Result<String, String>) {
        self.busy &= !matches!(sent, Sent::Set(_) | Sent::Drop(_) | Sent::Preset);
        let text = match answer {
            Ok(text) => text,
            Err(text) => {
                if !text.is_empty() {
                    self.note = Some((text, None));
                }
                return;
            }
        };
        match sent {
            Sent::List => self.list(&text),
            Sent::Set(filter) => {
                let id = text.trim().parse().unwrap_or(filter.id);
                let new = Filter { id, ..filter.clone() };
                match self.filters.iter_mut().find(|old| old.id == id) {
                    Some(old) => *old = new,
                    None => self.filters.push(new),
                }
                self.stale.retain(|old| *old != id);
                if filter.id == 0 {
                    self.choose(Some(id));
                    self.detail = true;
                } else if self.chosen == Some(id) && self.focus.is_none() {
                    self.draft = Some(Filter { id, ..filter });
                    self.fill();
                }
                self.refresh(); // Den genauen Pfad und die Prüfsumme kennt der Kernel.
            }
            Sent::Drop(filter) => {
                self.filters.retain(|old| old.id != filter.id);
                if self.chosen == Some(filter.id) {
                    let next = self.shown().next().map(|filter| filter.id);
                    self.focus = None;
                    self.choose(next);
                    self.detail = false;
                }
                self.note = Some((format!("„{}“ gelöscht", filter.name), Some(filter)));
            }
            Sent::Preset => self.refresh(),
            Sent::Blocked => self.blocked = text.lines().filter_map(|line| {
                let parts: Vec<&str> = line.split('\t').collect();
                let &[at, count, incoming, tcp, ip, port, why, path] = &parts[..] else { return None };
                Some(Stopped { at: at.parse().ok()?, count: count.parse().ok()?, incoming: incoming == "1", tcp: tcp == "1", ip: ip.into(), port: port.parse().ok()?, why: why.into(), path: path.into() })
            }).collect(),
            Sent::Test => {
                let (what, why) = text.split_once('\t').unwrap_or((&text, ""));
                self.test.answer = Some((match what { "ja" => Some(true), "nein" => Some(false), _ => None }, why.into()));
            }
        }
    }
    fn list(&mut self, text: &str) {
        // Netz, sein Name, die Zeit, geänderte Programme, dann die Regeln
        let Some((head, rest)) = text.split_once('\n') else { return };
        let parts: Vec<&str> = head.split('\t').collect();
        let (&[net, _, now, stale], Some((filters, defaults))) = (&parts[..], read_filters(rest)) else { return };
        (self.net, self.now) = (net.parse().unwrap_or(PUBLIC), now.parse().unwrap_or(0));
        self.stale = stale.split(',').filter_map(|id| id.parse().ok()).collect();
        let changed = self.is_changed();
        (self.filters, self.defaults) = (filters, defaults);
        if !core::mem::replace(&mut self.loaded, true) || self.chosen.is_some() && self.saved().is_none() {
            let first = self.shown().next().map(|filter| filter.id);
            self.focus = None;
            self.choose(first);
        } else if !changed && self.focus.is_none() {
            self.draft = self.saved().cloned();
            self.fill();
        }
    }
    /// Warum etwas nicht durchkam oder doch, in Worten
    pub fn reason(&self, why: &str, incoming: bool) -> String {
        match why {
            "ja" => "Du hast es erlaubt".into(),
            "nein" => "In diesem Netz nicht erlaubt".into(),
            "vorgabe" if incoming => "Von außen ist alles zu".into(),
            "vorgabe" => "Voreinstellung des Netzes".into(),
            "nichts" => "Keine Regel".into(),
            id => self.filters.iter().find(|filter| filter.id.to_string() == id).map_or("Gelöschte Regel".into(), |filter| format!("„{}“", filter.name)),
        }
    }
    pub fn style(&self, field: Field) -> Style {
        Style { font: &NORMAL, right: false, focused: self.focus == Some(field), wrong: !self.is_right(field) && (matches!(field, Field::Ports | Field::Peers) || !self.entries[field as usize].text.is_empty()) && self.focus != Some(field) }
    }
    fn focus(&mut self, field: Field) {
        if self.focus != Some(field) {
            self.leave();
        }
        (self.focus, self.base.blink) = (Some(field), self.base.tick);
    }

    pub fn press(&mut self, x: i32, y: i32) {
        let had = self.base.menu.is_some();
        let act = self.base.press(x, y);
        match act {
            Some(Act::Field(field)) => {
                self.focus(field);
                if let Some(area) = self.base.area_of(Act::Field(field)) {
                    let (style, x) = (self.style(field), self.base.scale.from(x));
                    let entry = &mut self.entries[field as usize];
                    let at = entry.at(&area, &style, x);
                    entry.go(at, false);
                    self.dragging = true;
                }
            }
            None if !had => self.leave(),
            _ => {}
        }
    }
    pub fn hover(&mut self, x: i32, y: i32) -> bool {
        let changed = self.base.hover(x, y);
        let Some(field) = self.focus.filter(|_| self.dragging) else { return changed };
        if let Some(area) = self.base.area_of(Act::Field(field)) {
            let (style, x) = (self.style(field), self.base.scale.from(x));
            let entry = &mut self.entries[field as usize];
            let at = entry.at(&area, &style, x);
            entry.go(at, true);
        }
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
    pub fn act(&mut self, act: Act) {
        if !matches!(act, Act::Field(_) | Act::Undo) {
            self.note = None;
        }
        // Solange eine Karte offen ist, kommt keine zweite Änderung.
        if self.busy && !matches!(act, Act::Back | Act::Tab(_) | Act::Rule(_) | Act::Field(_)) {
            return;
        }
        match act {
            Act::Minimize | Act::Maximize | Act::Close | Act::Field(_) => {}
            Act::Back if self.detail => {
                self.leave();
                self.detail = false;
            }
            Act::Back => self.jobs.push(Job::Leave),
            Act::Tab(tab) => {
                self.leave();
                (self.tab, self.scroll, self.detail) = (tab, 0, false);
                if matches!(tab, Tab::In | Tab::Out) && self.saved().is_none_or(|filter| filter.incoming != (tab == Tab::In)) {
                    let first = self.shown().next().map(|filter| filter.id);
                    self.choose(first);
                }
                self.refresh();
            }
            Act::Keep => self.open(act, vec![Item::new("Regeln sichern …", "", Act::Save), Item::new("Regeln einlesen …", "", Act::Load)]),
            Act::Save => {
                self.leave();
                let text = netz::filter::write_filters(&self.filters, &self.defaults, true);
                self.jobs.push(Job::Save(text));
            }
            Act::Load => self.jobs.push(Job::Load),
            Act::New => self.open(act, vec![Item::new("Für ein Programm …", "", Act::NewProgram).signed(crate::view::WINDOW), Item::new("Für einen Port", "", Act::NewPort).signed(sign::NET),
                Item::new("Für SSH", "", Act::NewSsh).signed(sign::CONSOLE), Item::new("Alles selbst einstellen", "", Act::NewEmpty).signed(sign::SLIDERS)]),
            Act::NewProgram => self.jobs.push(Job::Program(For::New)),
            Act::NewPort | Act::NewSsh => {
                let (name, port) = if act == Act::NewSsh { ("SSH", 22) } else { ("Port 80", 80) };
                self.add(Filter { name: name.into(), ports: vec![(port, port)], ..self.blank() });
            }
            Act::NewEmpty => self.add(self.blank()),
            Act::Net(at) => {
                let (now, incoming) = (self.defaults[at], self.tab == Tab::In);
                let (on, one, two) = if incoming { (now.closed, "Zu, außer es gibt eine Regel", "Alles zu, auch bei einer Regel") } else { (now.strict, "Jedes Programm fragt einmal", "Zu, außer es gibt eine Regel") };
                self.open(act, vec![Item::new(one, "", Act::Preset(at, incoming, false)).checked(!on), Item::new(two, "", Act::Preset(at, incoming, true)).checked(on)]);
            }
            Act::Preset(at, incoming, on) => {
                let old = self.defaults[at];
                let new = if incoming { Preset { closed: on, ..old } } else { Preset { strict: on, ..old } };
                if new != old {
                    self.order(Sent::Preset, format!("vorgabe\t{at}\t{}", u8::from(new.closed) | u8::from(new.strict) << 1));
                }
            }
            Act::Rule(id) => {
                if self.chosen != Some(id) {
                    self.choose(Some(id));
                }
                self.detail = true;
            }
            Act::Switch(id) => {
                if self.chosen != Some(id) {
                    self.choose(Some(id));
                }
                // Was noch offen ist, gilt dann gleich mit.
                self.leave();
                self.take();
                if let Some(draft) = &mut self.draft {
                    draft.on = !self.filters.iter().any(|filter| filter.id == id && filter.on);
                    let new = draft.clone();
                    self.apply();
                    // Bis zum Ja auf der Karte bleibt der Schalter, wo er war.
                    self.draft = Some(Filter { on: !new.on, ..new });
                }
            }
            Act::Delete => if let Some(filter) = self.saved().cloned() {
                self.order(Sent::Drop(filter.clone()), format!("weg\t{}", filter.id));
            },
            Act::Undo => if let Some((_, Some(filter))) = self.note.take() {
                self.add(filter);
            },
            Act::Blocks(blocks) => self.edit(|draft| draft.blocks = blocks),
            Act::Program => self.programs(act, For::Rule),
            Act::TestProgram => self.programs(act, For::Test),
            Act::Known(what, at) => {
                let path = at.checked_sub(1).and_then(|at| self.programs.get(at).cloned()).unwrap_or_default();
                self.program(what, path);
            }
            Act::Browse(what) => self.jobs.push(Job::Program(what)),
            Act::Protocol(protocol) => self.edit(|draft| draft.protocol = protocol),
            Act::Peers => {
                let near = self.draft.as_ref().is_some_and(|draft| draft.peers.near);
                self.open(act, vec![Item::new("Überall", "", Act::Everywhere).checked(!self.typed && !near), Item::new("Eigenes Netz", "", Act::Near).checked(!self.typed && near), Item::new("Bestimmte Adressen", "", Act::Typed).checked(self.typed)]);
            }
            Act::Everywhere | Act::Near => {
                self.typed = false;
                self.edit(|draft| draft.peers = Peers { near: act == Act::Near, ranges: vec![] });
            }
            Act::Typed => {
                self.typed = true;
                self.focus(Field::Peers);
            }
            Act::InNet(net) => self.edit(|draft| if draft.nets != net { draft.nets ^= net }),
            Act::Until => {
                let until = self.draft.as_ref().map_or(Until::Always, |draft| draft.until);
                self.open(act, vec![Item::new("Immer", "", Act::Always).checked(until == Until::Always), Item::new("Eine Stunde", "", Act::Hour).checked(matches!(until, Until::Time(_))), Item::new("Bis zum Neustart", "", Act::Restart).checked(until == Until::Restart)]);
            }
            Act::Always => self.edit(|draft| draft.until = Until::Always),
            Act::Hour => {
                let end = self.now + 3600;
                self.edit(|draft| draft.until = Until::Time(end));
            }
            Act::Restart => self.edit(|draft| draft.until = Until::Restart),
            Act::Apply => {
                self.leave();
                self.take();
                self.apply();
            }
            Act::Discard => {
                self.focus = None;
                self.draft = self.saved().cloned();
                self.fill();
            }
            Act::Renew => {
                self.edit(|draft| draft.hash = [0; 32]);
                self.apply();
            }
            Act::Blocked(at) => if let Some(one) = self.blocked.get(at).cloned() {
                let name = if one.path.is_empty() { format!("Port {}", one.port) } else { plain(&one.path) };
                self.add(Filter { name, incoming: one.incoming, path: one.path, protocol: if one.tcp { Protocol::Tcp } else { Protocol::Udp }, ports: vec![(one.port, one.port)],
                    peers: Peers { near: one.incoming, ranges: vec![] }, ..Filter::default() });
            },
            Act::TestIn(incoming) => (self.test.incoming, self.test.answer) = (incoming, None),
            Act::TestTcp(tcp) => (self.test.tcp, self.test.answer) = (tcp, None),
            Act::Test => {
                self.leave();
                if let (Some(ip), Some(port)) = (self.ip(), self.port()) {
                    let text = format!("pruefen\t{}\t{}\t{port}\t{ip}\t{}", u8::from(self.test.incoming), u8::from(self.test.tcp), self.test.path);
                    self.order(Sent::Test, text);
                }
            }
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
            let all: &[Field] = match self.tab {
                Tab::Test => &[Field::TestIp, Field::TestPort],
                Tab::Blocked => return false,
                _ if self.draft.is_none() => return false,
                _ if self.typed => &[Field::Name, Field::Ports, Field::Peers],
                _ => &[Field::Name, Field::Ports],
            };
            let at = self.focus.and_then(|focus| all.iter().position(|field| *field == focus));
            let next = if shift { at.unwrap_or(0) + all.len() - 1 } else { at.map_or(0, |at| at + 1) } % all.len();
            self.focus(all[next]);
            self.entries[all[next] as usize].all();
            return true;
        }
        if let Some(field) = self.focus {
            let entry = &mut self.entries[field as usize];
            match code {
                0xd if matches!(field, Field::TestIp | Field::TestPort) => self.act(Act::Test),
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
            self.changed(field);
            return true;
        }
        match code {
            0x1b if self.detail && self.narrow => self.detail = false,
            0x74 => self.refresh(),
            0x2e if matches!(self.tab, Tab::In | Tab::Out) => self.act(Act::Delete),
            0x26 | 0x28 if matches!(self.tab, Tab::In | Tab::Out) => {
                let ids: Vec<u32> = self.shown().map(|filter| filter.id).collect();
                let at = ids.iter().position(|id| Some(*id) == self.chosen);
                let next = if code == 0x26 { at.map(|at| at.saturating_sub(1)) } else { Some(at.map_or(0, |at| at + 1)) };
                if let Some(&id) = next.and_then(|next| ids.get(next)) {
                    self.choose(Some(id));
                }
            }
            0x20 if self.chosen.is_some() && matches!(self.tab, Tab::In | Tab::Out) => self.act(Act::Switch(self.chosen.unwrap_or(0))),
            _ => return false,
        }
        true
    }
    fn changed(&mut self, field: Field) {
        if matches!(field, Field::TestIp | Field::TestPort) && self.jobs.iter().all(|job| !matches!(job, Job::Order(Sent::Test, _))) {
            self.test.answer = None;
        }
    }
    pub fn insert(&mut self, text: &str) {
        let Some(field) = self.focus else { return };
        self.entries[field as usize].insert(text);
        self.base.blink = self.base.tick;
        self.changed(field);
    }
    pub fn slot(&self) -> usize {
        slot_of(self.net)
    }
}
