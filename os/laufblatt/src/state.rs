// SPDX-License-Identifier: GPL-2.0-or-later
//! Was die Seite weiß und was ein Klick oder eine Taste ändert
use ablauf::run::Line;
use ablaufblatt::Auto;
use alloc::{format, string::String, vec, vec::Vec};
use blatt::{Acts, Base};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    All,
    On,
    /// Zuletzt schiefgegangen
    Failed,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Minimize,
    Maximize,
    Close,
    /// Zurück zur Liste, von dort zu den Bereichen
    Back,
    Tab(Tab),
    /// Kennzahl aus Konto und Datei
    Choose(u64),
    Switch(u64),
    More,
    Elevate,
    /// Dort öffnen, wo sie gebaut ist
    Open,
}
impl Acts for Act {
    const MINIMIZE: Act = Act::Minimize;
    const MAXIMIZE: Act = Act::Maximize;
    const CLOSE: Act = Act::Close;
}
#[derive(Clone, Debug, PartialEq)]
pub enum Order {
    List,
    /// Konto, Datei, und ob sie danach an ist
    Switch(u32, String, bool),
}
#[derive(Clone, Debug, PartialEq)]
pub enum Job {
    Order(Order),
    /// Zu den Bereichen des Admin Centers
    Leave,
    /// Dieselbe Seite noch einmal als Administrator
    Elevate,
    /// Datei der Automation
    Open(String),
}
/// Eine Automation und wem sie gehört
#[derive(Clone, Debug, PartialEq)]
pub struct Told {
    pub account: u32,
    /// Name des Kontos
    pub who: String,
    /// Gehört sie dem, der hier davor sitzt?
    pub own: bool,
    pub auto: Auto,
    /// Ihre Läufe, der neueste zuerst
    pub history: Vec<Line>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Never,
    Good,
    Bad,
    Stopped,
    /// An, aber sie darf noch nicht alles oder ist nicht fertig gebaut
    Waiting,
}
impl Told {
    pub fn key(&self) -> u64 {
        self.auto.file.bytes().chain(self.account.to_le_bytes()).fold(0xcbf2_9ce4_8422_2325, |sum, byte| (sum ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3))
    }
    pub fn name(&self) -> &str {
        &self.auto.flow.name
    }
    /// Kann sie laufen, sobald sie an ist?
    pub fn is_fit(&self) -> bool {
        self.auto.missing().is_empty() && self.auto.flow.problem().is_none()
    }
    pub fn outcome(&self) -> Outcome {
        match self.history.first() {
            _ if self.auto.on && !self.is_fit() => Outcome::Waiting,
            None => Outcome::Never,
            Some(line) if line.failed > 0 => Outcome::Bad,
            Some(line) if line.stopped => Outcome::Stopped,
            Some(_) => Outcome::Good,
        }
    }
}
/// So oft wird nachgesehen, in Millisekunden.
const LOOK: u64 = 3000;

pub struct State {
    pub base: Base<Act>,
    pub jobs: Vec<Job>,
    pub tab: Tab,
    pub all: Vec<Told>,
    pub loaded: bool,
    /// Konten, in deren Ordner dieses Programm nicht sehen darf
    pub hidden: u32,
    pub chosen: Option<u64>,
    pub note: Option<String>,
    /// Sekunden seit 1970 an der Wand
    pub now: i64,
    /// Mehr als die letzten drei Läufe
    pub more: bool,
    /// Im schmalen Fenster ist die gewählte allein zu sehen.
    pub detail: bool,
    pub narrow: bool,
    /// Die Leiste mit den Bereichen ist nicht zu sehen, dorthin führt dann ein Pfeil.
    pub alone: bool,
    pub(crate) mark: grafik::Color,
    pub scroll: i32,
    pub side_scroll: i32,
    /// Wie weit sich beides schieben lässt und ab wo rechts die gewählte steht, vom letzten Zeichnen
    pub(crate) most: (i32, i32),
    pub(crate) side: i32,
    looked: u64,
    /// Aufträge, auf die noch keine Antwort kam
    busy: u32,
}
impl Default for State {
    fn default() -> Self {
        State { base: Base::default(), jobs: vec![], tab: Tab::All, all: vec![], loaded: false, hidden: 0, chosen: None, note: None, now: 0, more: false, detail: false, narrow: false, alone: false,
            mark: crate::COLOR, scroll: 0, side_scroll: 0, most: (0, 0), side: i32::MAX, looked: 0, busy: 0 }
    }
}
impl State {
    pub fn shown(&self) -> impl Iterator<Item = &Told> {
        let tab = self.tab;
        self.all.iter().filter(move |one| match tab {
            Tab::All => true,
            Tab::On => one.auto.on,
            Tab::Failed => matches!(one.outcome(), Outcome::Bad | Outcome::Waiting),
        })
    }
    pub fn told(&self) -> Option<&Told> {
        self.all.iter().find(|one| Some(one.key()) == self.chosen)
    }
    fn order(&mut self, order: Order) {
        self.busy += u32::from(order != Order::List);
        self.jobs.push(Job::Order(order));
    }
    /// Vor jedem Ereignis: die Zeit, und ob es etwas nachzusehen gibt
    pub fn set_time(&mut self, now: u64) {
        self.base.tick = now;
        if self.looked == 0 || now >= self.looked + LOOK {
            self.looked = now;
            self.order(Order::List);
        }
    }
    pub fn choose(&mut self, wanted: Option<u64>) {
        (self.chosen, self.side_scroll, self.more) = (wanted, 0, false);
    }
    fn choose_first(&mut self) {
        let first = self.shown().next().map(Told::key);
        self.choose(first);
    }
    /// Ein Auftrag ist erledigt. `all` kommt nur mit, wenn danach nachgesehen wurde, dazu, wie viele Konten verborgen blieben.
    pub fn answered(&mut self, order: Order, answer: Result<(), u32>, all: Option<(Vec<Told>, u32)>) {
        self.busy = self.busy.saturating_sub(u32::from(order != Order::List));
        if let (Order::Switch(..), Err(code)) = (&order, answer) {
            self.note = Some(match code {
                5 => "Dafür braucht es Administratorrechte.".into(),
                2 => "Diese Automation gibt es nicht mehr.".into(),
                0x8007_06ba => "Die Aufgabenplanung antwortet nicht. Von selbst läuft gerade nichts.".into(),
                _ => format!("Das ging gerade nicht. Fehler 0x{code:08x}"),
            });
        }
        // Kam inzwischen noch eine Änderung dazu, ist diese Liste schon alt.
        if let Some((all, hidden)) = all.filter(|_| self.busy == 0) {
            (self.all, self.hidden, self.loaded) = (all, hidden, true);
            // Die eigenen zuerst
            self.all.sort_by_cached_key(|one| (!one.own, one.who.to_lowercase(), one.name().to_lowercase()));
            if self.told().is_none() {
                self.detail = false;
                self.choose_first();
            }
        }
    }
    pub fn press(&mut self, x: i32, y: i32) {
        self.base.press(x, y);
    }
    pub fn hover(&mut self, x: i32, y: i32) -> bool {
        self.base.hover(x, y)
    }
    pub fn release(&mut self, x: i32, y: i32) {
        if let Some(act) = self.base.release(x, y) {
            self.act(act);
        }
    }
    pub fn wheel(&mut self, delta: i32, x: i32) {
        let by = -delta / 2;
        if self.base.scale.from(x) >= self.side { self.side_scroll = (self.side_scroll + by).clamp(0, self.most.1) } else { self.scroll = (self.scroll + by).clamp(0, self.most.0) }
    }
    pub fn act(&mut self, act: Act) {
        self.note = None;
        match act {
            Act::Minimize | Act::Maximize | Act::Close => {}
            Act::Back if self.detail && self.narrow => self.detail = false,
            Act::Back => self.jobs.push(Job::Leave),
            Act::Tab(tab) => {
                (self.tab, self.scroll, self.detail) = (tab, 0, false);
                if self.shown().all(|one| Some(one.key()) != self.chosen) {
                    self.choose_first();
                }
            }
            Act::Choose(wanted) => {
                self.choose(Some(wanted));
                self.detail = true;
            }
            Act::Switch(wanted) => {
                let Some(one) = self.all.iter_mut().find(|one| one.key() == wanted) else { return };
                // Was sie darf, erlaubt nur, wem sie gehört. Auch ein Administrator nimmt ihm das nicht ab.
                if !one.auto.on && !one.is_fit() {
                    self.note = Some(match one.auto.flow.problem() {
                        Some((_, problem)) => format!("Sie ist noch nicht fertig: {problem}."),
                        None if one.own => "Schalte sie zuerst in „Automationen“ ein. Dort fragt NyuOS dich, was sie darf.".into(),
                        None => format!("Das geht erst, wenn {} ihr in „Automationen“ erlaubt, was sie braucht.", one.who),
                    });
                    return;
                }
                one.auto.on = !one.auto.on;
                let order = Order::Switch(one.account, one.auto.file.clone(), one.auto.on);
                self.order(order);
            }
            Act::More => self.more = !self.more,
            Act::Elevate => self.jobs.push(Job::Elevate),
            Act::Open => if let Some(one) = self.told().filter(|one| one.own) {
                let job = Job::Open(one.auto.file.clone());
                self.jobs.push(job);
            },
        }
    }
    /// `false`, wenn die Taste hier nichts bedeutet
    pub fn key(&mut self, code: u32) -> bool {
        match code {
            0x1b if self.detail && self.narrow => self.detail = false,
            0x74 => self.order(Order::List),
            0xd => self.act(Act::Open),
            0x26 | 0x28 => {
                let keys: Vec<u64> = self.shown().map(Told::key).collect();
                let at = keys.iter().position(|key| Some(*key) == self.chosen);
                let next = if code == 0x26 { at.map(|at| at.saturating_sub(1)) } else { Some(at.map_or(0, |at| at + 1)) };
                if let Some(key) = next.and_then(|next| keys.get(next)) {
                    self.choose(Some(*key));
                }
            }
            0x20 => if let Some(wanted) = self.chosen {
                self.act(Act::Switch(wanted));
            },
            _ => return false,
        }
        true
    }
}
