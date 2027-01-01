// SPDX-License-Identifier: GPL-2.0-or-later
//! Was der Rechner gerade weiß und was Klicks und Tasten bewirken
use crate::{graph::Graph, signs, view::{PLAIN, SCIENCE}};
use alloc::{format, string::{String, ToString}, vec::Vec};
use blatt::{base::Acts, menu::Pressed, Base, Entry, Item, Menu};
use grafik::{sign::{self, Stroke}, Color, Rect, Surface, TextCache};
use rechenwerk::{days::{Day, Moment, Span}, rates::Rates, show::{based, number, pasted, tidy, typed}, sums::{bits, solve}, units::{convert, KINDS}, Ratio, Trouble, World};

/// Das Orange des Rechners
pub const COLOR: Color = 0xc9731a;
pub const ICON: Color = 0xe58a2b;
/// So viele Stellen zeigt er höchstens.
const DIGITS: u32 = 15;
const KEPT: usize = 30;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode {
    Standard,
    Science,
    Coder,
    Graph,
    Units,
    Days,
    Wage,
}
pub const MODES: [(Mode, &str, &[Stroke]); 7] = [(Mode::Standard, "Standard", sign::SUM), (Mode::Science, "Wissenschaft", signs::ROOT), (Mode::Coder, "Programmierer", sign::CONSOLE), (Mode::Graph, "Grafik", signs::CURVE),
    (Mode::Units, "Umrechnen", signs::SWAP), (Mode::Days, "Datum", signs::CALENDAR), (Mode::Wage, "Gehalt", signs::EURO)];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Key {
    /// Ziffern, Rechenzeichen, Klammern und Komma
    Sign(char),
    /// Funktionen und Wörter
    Word(&'static str),
    Clear,
    Back,
    Equals,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Slot {
    Curve(usize),
    From,
    To,
    Count,
    Gross,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act {
    Minimize,
    Maximize,
    Close,
    Modes,
    Mode(Mode),
    Mini,
    History,
    Past(usize),
    Forget,
    Key(Key),
    Base(u32),
    Radians(bool),
    Keep,
    KeepAs(char),
    Name(char),
    Value,
    Copy,
    Paste,
    Kind(usize),
    Side(usize),
    Units(usize),
    Unit(usize, usize),
    Field(Slot),
    Plot,
    Way(usize),
    Spans,
    Span(Span),
    /// BC or AD
    Era(Slot),
    Class(u8),
    Children(u8),
    Church(i64),
}
impl Acts for Act {
    const MINIMIZE: Self = Act::Minimize;
    const MAXIMIZE: Self = Act::Maximize;
    const CLOSE: Self = Act::Close;
}
/// Was nur das Programm selbst kann
#[derive(Debug, PartialEq)]
pub enum Job {
    Copy(String),
    Paste,
    /// Holt die Kurse, wenn es heute noch nicht geschehen ist.
    Rates,
}
/// Ein Ergebnis, das schon feststeht
#[derive(Clone, PartialEq)]
pub enum Answer {
    Number(Ratio),
    Bits(i64),
}
pub struct State {
    pub base: Base<Act>,
    pub mode: Mode,
    pub mini: bool,
    /// Die Rechnung, so wie man sie tippt
    pub text: String,
    /// Steht das Ergebnis eben erst da, beginnt eine Ziffer neu, und ein Rechenzeichen rechnet damit weiter.
    pub answer: Option<Answer>,
    pub trouble: Option<Trouble>,
    /// Beginnt die Rechnung mit einem Ergebnis, zählt dessen genauer Wert.
    start: Option<(String, Ratio)>,
    pub radix: u32,
    pub radians: bool,
    pub names: Vec<(char, Ratio)>,
    /// Rechnung und Ergebnis, die neueste zuerst
    pub past: Vec<(String, String)>,
    pub history: bool,
    pub scroll: i32,
    /// 0 sind Währungen, danach kommen `KINDS`.
    pub kind: usize,
    pub picks: [[usize; 2]; KINDS.len() + 1],
    pub side: usize,
    pub amount: String,
    pub rates: Option<Rates>,
    /// An diesem Tag geholt, öfter fragt er nicht.
    pub fetched: Option<Day>,
    /// Die Kurse ließen sich nicht holen.
    pub offline: bool,
    pub graph: Graph,
    pub drag: Option<(i32, i32)>,
    pub mouse: (i32, i32),
    pub plot: Rect,
    pub today: Day,
    /// Dazwischen, dazu oder davor
    pub way: usize,
    pub span: Span,
    /// What the time in between is shown in
    pub unit: Span,
    pub from: Entry,
    pub to: Entry,
    pub count: Entry,
    pub gross: Entry,
    pub class: u8,
    pub children: u8,
    pub church: i64,
    pub slot: Option<Slot>,
    pub jobs: Vec<Job>,
}
fn is_step(c: char) -> bool {
    matches!(c, '+' | '-' | '×' | '÷' | '^')
}
impl State {
    pub fn new(today: Day) -> State {
        let next = Day::new(today.year + 1, 1, 1).unwrap_or(today);
        let mut picks = [[0, 1]; KINDS.len() + 1];
        (picks[1], picks[5]) = ([0, 4], [0, 1]);
        State { base: Base::default(), mode: Mode::Standard, mini: false, text: String::new(), answer: None, trouble: None, start: None, radix: 10, radians: false, names: Vec::new(), past: Vec::new(), history: false, scroll: 0, kind: 1,
            picks, side: 0, amount: "1".into(), rates: None, fetched: None, offline: false, graph: Graph::default(), drag: None, mouse: (0, 0), plot: Rect::default(), today, way: 0, span: Span::Days, unit: Span::Days, from: Entry::new(&today.text()), to: Entry::new(&next.text()),
            count: Entry::new("100"), gross: Entry::new("3.800"), class: 1, children: 0, church: 0, slot: None, jobs: Vec::new() }
    }
    pub fn has_keys(&self) -> bool {
        matches!(self.mode, Mode::Standard | Mode::Science | Mode::Coder)
    }
    /// So groß soll das Fenster sein.
    pub fn size(&self) -> (i32, i32) {
        if self.mini {
            return (258, 350);
        }
        let (width, height) = match self.mode {
            Mode::Standard => (372, 600),
            Mode::Science => (440, 640),
            Mode::Coder => (470, 700),
            Mode::Graph => (780, 600),
            Mode::Units => (372, 720),
            Mode::Days => (430, 540),
            Mode::Wage => (440, 630),
        };
        (width + if self.history && self.has_keys() { 280 } else { 0 }, height)
    }
    pub fn least(&self) -> (i32, i32) {
        let (width, height) = self.size();
        match self.mode {
            _ if self.mini => (220, 300),
            Mode::Days | Mode::Wage => (width, height),
            Mode::Units => (width, 600), // Auf kleinen Bildschirmen werden nur die Tasten flacher.
            Mode::Graph => (420, 360),
            _ => (width - 40, height * 4 / 5),
        }
    }
    pub fn next_tick(&self) -> u32 {
        if self.mode == Mode::Graph && !self.graph.done { 10 } else { self.base.next() }
    }
    pub fn draw(&mut self, image: &mut Surface, cache: &mut TextCache) {
        crate::view::draw(self, image, cache);
    }

    fn world(&self) -> World<'_> {
        World { radians: self.radians, names: &self.names, start: self.start.as_ref().map(|start| (start.0.as_str(), &start.1)), coarse: false }
    }
    fn compute(&self) -> Result<Answer, Trouble> {
        if self.mode == Mode::Coder { bits(&self.text, self.radix).map(Answer::Bits) } else { solve(&self.text, self.world()).map(Answer::Number) }
    }
    /// Was schon herauskommt, während man noch tippt
    pub fn value(&self) -> Option<Answer> {
        self.answer.clone().or_else(|| if self.text.is_empty() { None } else { self.compute().ok() })
    }
    pub fn bits(&self) -> i64 {
        match self.value() {
            Some(Answer::Bits(bits)) => bits,
            _ => 0,
        }
    }
    pub fn shown(&self, answer: &Answer) -> String {
        match answer {
            Answer::Number(value) => number(value, DIGITS),
            Answer::Bits(value) => based(*value, self.radix),
        }
    }
    /// Die Rechnung zum Lesen
    pub fn sum(&self) -> String {
        if self.mode == Mode::Coder { self.text.replace('-', "−") } else { tidy(&self.text) }
    }
    fn restart(&mut self) {
        (self.text, self.answer, self.trouble, self.start) = (String::new(), None, None, None);
    }
    pub fn key(&mut self, key: Key) {
        self.trouble = None;
        if self.mode == Mode::Units {
            return self.amount_key(key);
        }
        match key {
            Key::Clear => self.restart(),
            Key::Back => if self.answer.take().is_none() {
                // Funktionen und Wörter gehen im Ganzen weg.
                let text = self.text.trim_end();
                let end = ["sin(", "cos(", "tan(", "log(", "ln(", "√(", "AND", "XOR", "OR", "NOT", "<<", ">>"].iter().find_map(|word| text.strip_suffix(word)).map_or_else(|| text.len() - text.chars().next_back().map_or(0, char::len_utf8), str::len);
                let gone = self.mode == Mode::Coder && !text[end..].starts_with(|c: char| c.is_ascii_hexdigit());
                self.text.truncate(end);
                if gone {
                    self.text.truncate(self.text.trim_end().len());
                }
            },
            Key::Equals => if self.answer.is_none() && !self.text.is_empty() {
                match self.compute() {
                    Ok(answer) => {
                        self.past.insert(0, (self.sum(), self.shown(&answer)));
                        self.past.truncate(KEPT);
                        self.answer = Some(answer);
                    }
                    Err(trouble) => self.trouble = Some(trouble),
                }
            },
            Key::Sign(c) => {
                let goes_on = is_step(c) || matches!(c, '%' | '!' | '²');
                self.continue_with(goes_on);
                if self.mode != Mode::Coder && is_step(c) {
                    // Ein neues Rechenzeichen ersetzt das alte, nur ein Minus darf dahinter.
                    let end = self.text.chars().next_back();
                    if c != '-' {
                        self.text.truncate(self.text.trim_end_matches(is_step).len());
                        if self.text.is_empty() || self.text.ends_with('(') {
                            return;
                        }
                    } else if end == Some('-') {
                        return;
                    }
                }
                if self.text.len() < 400 {
                    self.text.push(c);
                }
            }
            Key::Word(word) => {
                let between = matches!(word, "AND" | "OR" | "XOR" | "<<" | ">>");
                self.continue_with(between);
                if self.mode != Mode::Coder {
                    self.text += word;
                    self.text.push('(');
                } else if !between || !self.text.is_empty() {
                    let gap = if self.text.is_empty() || self.text.ends_with([' ', '(']) { "" } else { " " };
                    self.text = format!("{}{gap}{word} ", self.text);
                }
            }
        }
    }
    /// Nach einem Ergebnis: weiter damit oder von vorn
    fn continue_with(&mut self, goes_on: bool) {
        let Some(answer) = self.answer.take() else { return };
        self.restart();
        match answer {
            Answer::Number(value) if goes_on => {
                self.text = typed(&value, DIGITS);
                // „1,5×10^20“ und −3 brauchen eine Klammer, sonst träfe ein Hoch nur das Ende.
                if self.text.contains(['^', '-']) {
                    self.text = format!("({})", self.text);
                }
                self.start = Some((self.text.clone(), value));
            }
            Answer::Bits(value) if goes_on => self.text = based(value, self.radix).replace(['.', ' '], "").replace('−', "-"),
            _ => {}
        }
    }
    fn amount_key(&mut self, key: Key) {
        match key {
            Key::Clear => self.amount.clear(),
            Key::Back => _ = self.amount.pop(),
            Key::Sign(',') if !self.amount.contains(',') => {
                if self.amount.is_empty() || self.amount == "-" {
                    self.amount.push('0');
                }
                self.amount.push(',');
            }
            Key::Sign('-') => if let Some(rest) = self.amount.strip_prefix('-') { self.amount = rest.into() } else { self.amount.insert(0, '-') },
            Key::Sign(c) if c.is_ascii_digit() && self.amount.len() < 18 => {
                if self.amount == "0" {
                    self.amount.clear();
                }
                self.amount.push(c);
            }
            _ => {}
        }
    }
    /// Name und Zeichen aller Einheiten der gewählten Art
    pub fn units(&self) -> Vec<(&'static str, &'static str)> {
        match self.kind.checked_sub(1) {
            Some(kind) => KINDS[kind].units.iter().map(|unit| (unit.name, unit.sign)).collect(),
            None => self.rates.iter().flat_map(|rates| &rates.list).map(|money| (money.name, money.sign)).collect(),
        }
    }
    /// Was auf der anderen Seite steht
    pub fn converted(&self) -> Option<Ratio> {
        let amount = Ratio::read(&self.amount.trim_end_matches(',').replace(',', ".")).unwrap_or(Ratio::from(0));
        let [from, to] = [self.picks[self.kind][self.side], self.picks[self.kind][1 - self.side]];
        match self.kind.checked_sub(1) {
            Some(kind) => convert(&amount, KINDS[kind].units.get(from)?, KINDS[kind].units.get(to)?).ok(),
            None => {
                let list = &self.rates.as_ref()?.list;
                amount.div(&list.get(from)?.rate).ok()?.mul(&list.get(to)?.rate).ok()
            }
        }
    }
    /// Neue Kurse, oder alte, wenn es heute keine gab. Eine Auswahl, die es nicht mehr gibt, fällt auf Euro und Dollar zurück.
    pub fn set_rates(&mut self, rates: Option<Rates>, fresh: bool) {
        self.fetched = Some(self.today).filter(|_| fresh);
        self.offline = rates.is_none();
        if let Some(rates) = rates {
            if self.picks[0].iter().any(|&at| at >= rates.list.len()) {
                self.picks[0] = [0, 1];
            }
            self.rates = Some(rates);
        }
    }
    fn entry(&mut self, slot: Slot) -> &mut Entry {
        match slot {
            Slot::Curve(at) => &mut self.graph.entries[at],
            Slot::From => &mut self.from,
            Slot::To => &mut self.to,
            Slot::Count => &mut self.count,
            Slot::Gross => &mut self.gross,
        }
    }
    fn slots(&self) -> &'static [Slot] {
        match self.mode {
            Mode::Graph => &[Slot::Curve(0), Slot::Curve(1), Slot::Curve(2)],
            Mode::Days if self.way == 0 => &[Slot::From, Slot::To],
            Mode::Days => &[Slot::From, Slot::Count],
            Mode::Wage => &[Slot::Gross],
            _ => &[],
        }
    }
    fn edited(&mut self) {
        self.base.blink = self.base.tick;
        if self.mode == Mode::Graph {
            self.graph.changed();
        }
    }
    fn open(&mut self, from: Act, items: Vec<Item<Act>>) {
        if let Some(area) = self.base.area_of(from) {
            self.base.menu = Some(Menu::new(area, items));
        }
    }
    pub fn act(&mut self, act: Act) {
        match act {
            Act::Minimize | Act::Maximize | Act::Close | Act::Plot | Act::Field(_) => {}
            Act::Modes => {
                let items = MODES.iter().map(|&(mode, name, sign)| Item::new(name, "", Act::Mode(mode)).checked(mode == self.mode).signed(sign)).collect();
                self.open(act, items);
            }
            Act::Mode(mode) => {
                if (self.mode == Mode::Coder) != (mode == Mode::Coder) || !self.has_keys() {
                    self.restart();
                }
                (self.mode, self.mini, self.slot) = (mode, false, None);
                self.slot = self.slots().first().copied().filter(|_| mode != Mode::Graph);
                if let Some(slot) = self.slot {
                    self.entry(slot).all();
                }
                self.want_rates();
            }
            Act::Mini => (self.mini, self.history) = (!self.mini, false),
            Act::History => self.history = !self.history,
            Act::Forget => self.past.clear(),
            Act::Past(at) => if let Some((sum, result)) = self.past.get(at).cloned() {
                self.restart();
                // Aus dem anderen Teil des Rechners passt die Zahl nicht immer, dann kommt die Rechnung.
                let result = result.replace(['.', ' '], "").replace('−', "-");
                self.text = result;
                if self.compute().is_err() {
                    self.text = sum.replace(['.', ' '], "").replace('−', "-");
                }
            },
            Act::Key(key) => self.key(key),
            Act::Base(radix) => {
                let now = self.bits();
                self.restart();
                self.radix = radix;
                if now != 0 {
                    self.text = based(now, radix).replace(['.', ' '], "").replace('−', "-");
                }
            }
            Act::Radians(on) => {
                self.radians = on;
                self.answer = None;
            }
            Act::Keep => if self.value().is_some() {
                let items = "abcd".chars().map(|name| {
                    let old = self.names.iter().find(|one| one.0 == name).map_or(String::new(), |one| number(&one.1, 8));
                    Item::new(&format!("Als {name} merken"), &old, Act::KeepAs(name))
                }).collect();
                self.open(act, items);
            },
            Act::KeepAs(name) => if let Some(Answer::Number(value)) = self.value() {
                self.names.retain(|one| one.0 != name);
                self.names.push((name, value));
                self.names.sort_by_key(|one| one.0);
                self.restart();
            },
            Act::Name(name) => self.key(Key::Sign(name)),
            Act::Value => {}
            Act::Copy => self.copy(),
            Act::Paste => self.jobs.push(Job::Paste),
            Act::Kind(kind) => {
                (self.kind, self.side) = (kind, 0);
                self.want_rates();
            }
            Act::Side(side) => if side != self.side {
                if let Some(value) = self.converted() {
                    self.amount = typed(&value, 9);
                    if self.amount.contains('^') {
                        self.amount = "1".into();
                    }
                }
                self.side = side;
            },
            Act::Units(side) => {
                let now = self.picks[self.kind][side];
                let items = self.units().iter().enumerate().map(|(at, &(name, sign))| Item::new(name, sign, Act::Unit(side, at)).checked(at == now)).collect();
                self.open(act, items);
            }
            Act::Unit(side, at) => self.picks[self.kind][side] = at,
            Act::Way(way) => {
                self.way = way;
                self.slot = None;
            }
            Act::Spans => {
                let now = if self.way == 0 { self.unit } else { self.span };
                let items = SPANS.iter().map(|&(span, name, _)| Item::new(name, "", Act::Span(span)).checked(span == now)).collect();
                self.open(act, items);
            }
            Act::Span(span) => if self.way == 0 { self.unit = span } else { self.span = span },
            Act::Era(slot) => if let Some(text) = Moment::other_era(&self.entry(slot).text) {
                *self.entry(slot) = Entry::new(&text);
                self.slot = Some(slot);
                self.edited();
            },
            Act::Class(class) => self.class = class,
            Act::Children(count) => self.children = count,
            Act::Church(rate) => self.church = rate,
        }
    }
    fn want_rates(&mut self) {
        if self.mode == Mode::Units && self.kind == 0 && self.fetched != Some(self.today) {
            self.jobs.push(Job::Rates);
        }
    }
    fn copy(&mut self) {
        let text = match self.mode {
            Mode::Units => self.converted().map(|value| typed(&value, 9)),
            _ => self.value().map(|value| self.shown(&value).replace(['.', ' '], "").replace('−', "-")),
        };
        self.jobs.extend(text.map(Job::Copy));
    }
    /// Text aus der Zwischenablage
    pub fn paste(&mut self, text: &str) {
        if let Some(slot) = self.slot {
            self.entry(slot).insert(text.lines().next().unwrap_or(""));
            return self.edited();
        }
        match self.mode {
            Mode::Units => if let Some(value) = pasted(text).and_then(|text| solve(&text, World::default()).ok()) {
                self.amount = typed(&value, 12);
            },
            Mode::Coder => {
                if self.answer.is_some() {
                    self.restart();
                }
                let text = text.trim().trim_start_matches("0x").to_uppercase();
                self.text.extend(text.chars().filter(|c| c.is_ascii_alphanumeric() || " ()+-<>".contains(*c)).take(200));
            }
            _ => if let Some(text) = pasted(text) {
                if self.answer.is_some() {
                    self.restart();
                }
                self.text += &text;
            },
        }
    }

    pub fn press(&mut self, x: i32, y: i32, shift: bool) {
        let act = self.base.press(x, y);
        let at = (self.base.scale.from(x), self.base.scale.from(y));
        self.slot = match act {
            Some(Act::Field(slot)) => {
                if let Some(area) = self.base.area_of(Act::Field(slot)) {
                    let style = crate::pages::style(self, slot);
                    let to = self.entry(slot).at(&area, &style, at.0);
                    self.entry(slot).go(to, shift);
                }
                self.base.blink = self.base.tick;
                Some(slot)
            }
            Some(Act::Plot) => {
                self.drag = Some(at);
                None
            }
            _ => self.slot,
        };
    }
    pub fn release(&mut self, x: i32, y: i32) {
        self.drag = None;
        if let Some(act) = self.base.release(x, y) {
            self.act(act);
        }
    }
    pub fn hover(&mut self, x: i32, y: i32) -> bool {
        let changed = self.base.hover(x, y);
        let at = (self.base.scale.from(x), self.base.scale.from(y));
        self.mouse = at;
        if let Some(from) = self.drag {
            self.graph.move_by(at.0 - from.0, at.1 - from.1);
            self.drag = Some(at);
            return true;
        }
        if let (Some(Act::Field(slot)), Some(area)) = (self.base.down, self.base.down.and_then(|down| self.base.area_of(down))) {
            let style = crate::pages::style(self, slot);
            let to = self.entry(slot).at(&area, &style, at.0);
            self.entry(slot).go(to, true);
            return true;
        }
        changed || self.base.hot == Some(Act::Plot)
    }
    pub fn wheel(&mut self, delta: i32, x: i32, y: i32) {
        let (x, y) = (self.base.scale.from(x), self.base.scale.from(y));
        if self.mode == Mode::Graph && self.plot.contains(x, y) {
            self.graph.wheel(delta, x - self.plot.left - self.plot.width() / 2, y - self.plot.top - self.plot.height() / 2);
        } else if self.history && self.has_keys() {
            self.scroll = (self.scroll - delta / 3).max(0);
        }
    }
    /// Rechte Taste
    pub fn context(&mut self, x: i32, y: i32) {
        self.base.menu = None;
        if self.has_keys() || self.mode == Mode::Units {
            let at = Rect::sized(self.base.scale.from(x), self.base.scale.from(y) - 4, 1, 1);
            self.base.menu = Some(Menu::new(at, alloc::vec![Item::new("Ergebnis kopieren", "Strg+C", Act::Copy), Item::new("Einfügen", "Strg+V", Act::Paste)]));
        }
    }
    /// Tasten, die kein Zeichen sind. `false`, wenn die Taste hier nichts bedeutet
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
        if alt && !ctrl {
            let Some(&(mode, ..)) = code.checked_sub(0x31).and_then(|at| MODES.get(at as usize)) else { return false };
            self.act(Act::Mode(mode));
            return true;
        }
        if ctrl && !alt {
            match code {
                0x56 => self.act(Act::Paste),
                0x43 | 0x58 => if let Some(slot) = self.slot {
                    let entry = self.entry(slot);
                    let text = entry.text[entry.selected()].to_string();
                    if code == 0x58 && !text.is_empty() {
                        entry.insert("");
                        self.edited();
                    }
                    if !text.is_empty() {
                        self.jobs.push(Job::Copy(text));
                    }
                } else {
                    self.copy();
                },
                0x48 if self.has_keys() && !self.mini => self.act(Act::History),
                _ => if let Some(slot) = self.slot {
                    let used = self.entry(slot).key(code, true, shift);
                    self.edited();
                    return used;
                } else {
                    return false;
                },
            }
            return true;
        }
        if code == 9 {
            let slots = self.slots();
            if !slots.is_empty() {
                let now = self.slot.and_then(|slot| slots.iter().position(|one| *one == slot));
                let next = match (now, shift) {
                    (None, _) => 0,
                    (Some(now), false) => (now + 1) % slots.len(),
                    (Some(now), true) => (now + slots.len() - 1) % slots.len(),
                };
                self.slot = Some(slots[next]);
                self.entry(slots[next]).all();
                self.edited();
            }
            return true;
        }
        if let Some(slot) = self.slot {
            let used = self.entry(slot).key(code, false, shift);
            if used {
                self.edited();
            }
            return used;
        }
        let key = match code {
            0xd => Key::Equals,
            8 => Key::Back,
            0x1b | 0x2e => Key::Clear,
            _ => return false,
        };
        self.hit(key);
        true
    }
    fn hit(&mut self, key: Key) {
        self.base.flash(Act::Key(key));
        self.key(key);
    }
    pub fn letter(&mut self, c: char) {
        if let Some(slot) = self.slot {
            self.entry(slot).insert(&c.to_string());
            return self.edited();
        }
        let c = match c {
            '*' | '·' => '×',
            '/' | ':' => '÷',
            '−' | '–' => '-',
            '.' => ',',
            _ => c,
        };
        let key = match self.mode {
            _ if c == '=' => Key::Equals,
            Mode::Coder => match c.to_ascii_uppercase() {
                '&' => Key::Word("AND"),
                '|' => Key::Word("OR"),
                '^' => Key::Word("XOR"),
                '~' => Key::Word("NOT"),
                '<' => Key::Word("<<"),
                '>' => Key::Word(">>"),
                c if c.to_digit(self.radix).is_some() || "+-×÷()".contains(c) => Key::Sign(c),
                _ => return,
            },
            Mode::Units if c.is_ascii_digit() || ",-".contains(c) => Key::Sign(c),
            Mode::Standard | Mode::Science => match c {
                's' => Key::Word("sin"),
                'c' if self.mode == Mode::Science && !self.names.iter().any(|one| one.0 == 'c') => Key::Word("cos"),
                't' => Key::Word("tan"),
                'l' => Key::Word("ln"),
                'w' | '√' => Key::Word("√"),
                'p' | 'π' => Key::Sign('π'),
                'x' | 'X' => Key::Sign('×'),
                '²' => Key::Sign('²'),
                _ if PLAIN.contains(c) || SCIENCE.contains(c) || self.names.iter().any(|one| one.0 == c) => Key::Sign(c),
                _ => return,
            },
            _ => return,
        };
        self.hit(key);
    }
    /// Was beim nächsten Mal wieder da sein soll
    pub fn keep(&self) -> String {
        let mode = MODES.iter().position(|one| one.0 == self.mode).unwrap_or(0);
        let mut out = format!("art {mode}\nbogen {}\ngehalt {} {} {} {}\neinheit {}\nzeit {}\n", i32::from(self.radians), self.class, self.children, self.church, self.gross.text.replace(' ', ""), self.kind, SPANS.iter().position(|one| one.0 == self.unit).unwrap_or(0));
        self.names.iter().for_each(|(name, value)| out += &format!("merk {name} {}\n", typed(value, 40)));
        self.past.iter().for_each(|(sum, result)| out += &format!("alt {sum}\t{result}\n"));
        out
    }
    pub fn restore(&mut self, text: &str) {
        for line in text.lines().take(100) {
            let (what, rest) = line.split_once(' ').unwrap_or((line, ""));
            let mut words = rest.split(' ');
            match what {
                "art" => self.mode = rest.parse().ok().and_then(|at: usize| MODES.get(at)).map_or(self.mode, |one| one.0),
                "bogen" => self.radians = rest == "1",
                "einheit" => self.kind = rest.parse().ok().filter(|kind| *kind <= KINDS.len()).unwrap_or(self.kind),
                "zeit" => self.unit = rest.parse().ok().and_then(|at: usize| SPANS.get(at)).map_or(self.unit, |one| one.0),
                "gehalt" => {
                    let mut number = || words.next().and_then(|word| word.parse::<u8>().ok());
                    if let (Some(class @ 1..=6), Some(children @ 0..=5), Some(church @ (0 | 8 | 9))) = (number(), number(), number()) {
                        (self.class, self.children, self.church) = (class, children, church.into());
                        self.gross = Entry::new(words.next().unwrap_or("3.800"));
                    }
                }
                "merk" => if let (Some(name @ ("a" | "b" | "c" | "d")), Some(value)) = (words.next(), words.next().and_then(|text| solve(text, World::default()).ok())) {
                    self.names.extend(name.chars().map(|name| (name, value.clone())));
                },
                "alt" if self.past.len() < KEPT => self.past.extend(rest.split_once('\t').map(|(sum, result)| (sum.into(), result.into()))),
                _ => {}
            }
        }
        self.slot = self.slots().first().copied().filter(|_| self.mode != Mode::Graph);
        self.want_rates();
    }
}
/// Many and one
pub const SPANS: [(Span, &str, &str); 7] = [(Span::Years, "Jahre", "Jahr"), (Span::Months, "Monate", "Monat"), (Span::Weeks, "Wochen", "Woche"), (Span::Days, "Tage", "Tag"),
    (Span::Hours, "Stunden", "Stunde"), (Span::Minutes, "Minuten", "Minute"), (Span::Seconds, "Sekunden", "Sekunde")];
