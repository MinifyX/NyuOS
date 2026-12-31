// SPDX-License-Identifier: GPL-2.0-or-later
//! Was die Seite weiß und was ein Klick oder eine Taste ändert
use alloc::{format, string::{String, ToString}, vec, vec::Vec};
use blatt::{Acts, Base};
use regwerk::{bound, risk, Before, Change, Risk, Sheet, What, LARGE};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Minimize,
    Maximize,
    Close,
    /// Zurück zur Übersicht, von dort zu den Bereichen
    Back,
    Open,
    /// Einen gesicherten Stand ansehen oder wegwerfen
    Saved(usize),
    Forget(usize),
    /// Im schmalen Fenster: der Text statt der Änderungen
    Text(bool),
    Row(usize),
    Check(usize),
    /// Alle an oder alle aus
    All,
    Line(usize),
    Write,
    Undo,
    Elevate,
}
impl Acts for Act {
    const MINIMIZE: Act = Act::Minimize;
    const MAXIMIZE: Act = Act::Maximize;
    const CLOSE: Act = Act::Close;
}
#[derive(Clone, Debug, PartialEq)]
pub enum Order {
    /// Liest die Datei und was jetzt an diesen Stellen steht.
    Read(String),
    /// Noch einmal nachsehen, ohne die Datei zu lesen
    Look(Vec<Change>),
    /// Sichern und eintragen. Die Zahl ist der Platz in der Datei.
    Write { name: String, changes: Vec<(usize, Change)> },
    /// Den Stand aus dieser Sicherung wiederherstellen
    Restore(String),
    /// Welche Sicherungen gibt es?
    List,
    Forget(String),
}
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    Sheet(Option<Sheet>, Vec<Before>),
    Look(Vec<Before>),
    /// Wo die Sicherung liegt, und zu jedem Platz der Fehler, 0 = eingetragen
    Written(String, Vec<(usize, u32)>),
    /// So viele gingen nicht.
    Restored(usize),
    List(Vec<String>),
    Forgotten,
    /// Es wurde nichts geändert.
    Failed(u32),
}
#[derive(Clone, Debug, PartialEq)]
pub enum Job {
    Order(Order),
    Open,
    /// Zu den Bereichen des Admin Centers
    Leave,
    /// Dieselbe Seite noch einmal als Administrator
    Elevate,
}
#[derive(Clone, Debug)]
pub struct Row {
    pub change: Change,
    pub before: Before,
    pub risk: Option<Risk>,
    pub on: bool,
    /// Hängt von etwas weiter oben in der Datei ab, siehe `regwerk::bound`.
    pub bound: bool,
    /// Womit das Eintragen endete, 0 = gut
    pub done: Option<u32>,
}
impl Row {
    pub fn is_same(&self) -> bool {
        !self.bound && self.before.is_same(&self.change.what)
    }
}
/// So oft wird nachgesehen, ob etwas anderes die Werte geändert hat, in Millisekunden.
const LOOK: u64 = 5000;
/// Bei mehr Änderungen nur auf Wunsch, sonst käme der Helfer nicht zur Ruhe.
const OFTEN: usize = 2000;

pub struct State {
    pub base: Base<Act>,
    pub jobs: Vec<Job>,
    pub admin: bool,
    /// Voller Pfad der Datei
    pub path: Option<String>,
    pub lines: Vec<String>,
    pub troubles: Vec<(usize, &'static str)>,
    pub rows: Vec<Row>,
    /// In dieser Reihenfolge stehen sie rechts, Heikles zuerst.
    pub order: Vec<usize>,
    pub chosen: Option<usize>,
    /// Dateinamen der Sicherungen, die neueste zuerst
    pub saved: Vec<String>,
    /// Meldung unten, vielleicht mit einer Sicherung, die alles zurücknimmt
    pub note: Option<(String, Option<String>)>,
    pub busy: bool,
    pub text: bool,
    pub narrow: bool,
    pub alone: bool,
    pub scroll: i32,
    pub text_scroll: (i32, i32),
    /// So viele Zeichen hat die längste Zeile.
    pub(crate) long: i32,
    pub(crate) most: i32,
    pub(crate) text_most: (i32, i32),
    /// Wo der Text aufhört und die Änderungen anfangen
    pub(crate) split: i32,
    pub(crate) mark: grafik::Color,
    /// Beim nächsten Zeichnen soll die gewählte Zeile zu sehen sein, hier links und rechts.
    pub(crate) show: (bool, bool),
    looked: u64,
}
/// Der Name ohne Ordner
pub fn name_of(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}
impl State {
    pub fn new(admin: bool) -> Self {
        State { base: Base::default(), jobs: vec![Job::Order(Order::List)], admin, path: None, lines: vec![], troubles: vec![], rows: vec![], order: vec![], chosen: None, saved: vec![], note: None, busy: false, text: false, narrow: false,
            alone: false, scroll: 0, text_scroll: (0, 0), long: 0, most: 0, text_most: (0, 0), split: 0, mark: 0, show: (false, false), looked: 0 }
    }
    fn order(&mut self, order: Order) {
        self.busy |= matches!(order, Order::Read(_) | Order::Write { .. } | Order::Restore(_));
        self.jobs.push(Job::Order(order));
    }
    pub fn open(&mut self, path: &str) {
        if !self.busy {
            self.note = None;
            self.order(Order::Read(path.into()));
        }
    }
    /// Was zum Eintragen gewählt ist und noch etwas ändert
    pub fn wanted(&self) -> impl Iterator<Item = (usize, &Row)> {
        self.rows.iter().enumerate().filter(|(_, row)| row.on)
    }
    /// Braucht das Gewählte einen Administrator, und ist hier keiner?
    pub fn is_locked(&self) -> bool {
        !self.admin && self.wanted().any(|(_, row)| row.change.is_shared())
    }
    pub fn set_time(&mut self, now: u64) {
        self.base.tick = now;
        if self.path.is_some() && !self.busy && self.rows.len() <= OFTEN && now >= self.looked + LOOK {
            self.look(now);
        }
    }
    fn look(&mut self, now: u64) {
        self.looked = now;
        self.order(Order::Look(self.rows.iter().map(|row| row.change.clone()).collect()));
    }
    fn fill(&mut self, sheet: Sheet, before: Vec<Before>) {
        self.lines = sheet.lines;
        self.troubles = sheet.troubles;
        let all = sheet.changes;
        // Ein Schlüssel, der gleich darauf Werte bekommt, entsteht damit von selbst.
        let plain = |at: usize| all[at].what == What::Key && all.get(at + 1).is_some_and(|next| next.key == all[at].key && matches!(next.what, What::Value { .. }));
        let bound = bound(&all);
        self.long = self.lines.iter().map(|line| line.chars().count()).max().unwrap_or(0) as i32;
        self.rows = all.iter().zip(before).enumerate().filter(|(at, _)| !plain(*at)).map(|(at, (change, before))| {
            let mut row = Row { risk: risk(change), change: change.clone(), before, on: true, bound: bound[at], done: None };
            row.on = !row.is_same();
            row
        }).collect();
        // Die Reihenfolge bleibt innerhalb von beiden Teilen die der Datei.
        self.order = (0..self.rows.len()).collect();
        self.order.sort_by_key(|&at| self.rows[at].risk.is_none());
        (self.scroll, self.text_scroll, self.text) = (0, (0, 0), false);
        self.chosen = self.order.first().copied();
    }
    /// `order` ist erledigt.
    pub fn answered(&mut self, order: Order, answer: Answer) {
        if matches!(order, Order::Read(_) | Order::Write { .. } | Order::Restore(_)) {
            self.busy = false;
        }
        match (order, answer) {
            (Order::Read(path), Answer::Sheet(Some(sheet), before)) => {
                self.path = Some(path);
                self.looked = self.base.tick;
                self.fill(sheet, before);
            }
            (Order::Read(path), Answer::Sheet(None, _)) => self.note = Some((format!("„{}“ ist keine Registrierungsdatei.", name_of(&path)), None)),
            (Order::Read(path), Answer::Failed(code)) => self.note = Some((match code {
                2 | 3 => format!("„{}“ gibt es nicht mehr.", name_of(&path)),
                LARGE => format!("„{}“ ist zu groß.", name_of(&path)),
                _ => format!("„{}“ ließ sich nicht öffnen. (Fehler {code})", name_of(&path)),
            }, None)),
            (Order::Look(changes), Answer::Look(before)) => {
                // Inzwischen kann eine andere Datei offen sein.
                if changes.len() == self.rows.len() && changes.iter().zip(&self.rows).all(|(one, row)| *one == row.change) {
                    self.rows.iter_mut().zip(before).for_each(|(row, before)| row.before = before);
                }
            }
            (Order::Write { changes, .. }, Answer::Written(backup, results)) => {
                for &(at, code) in &results {
                    if let Some(row) = self.rows.get_mut(at) {
                        (row.done, row.on) = (Some(code), code != 0);
                    }
                }
                let good = results.iter().filter(|one| one.1 == 0).count();
                self.note = Some((match (good, changes.len()) {
                    (1, 1) => "Eingetragen.".into(),
                    (good, all) if good == all => format!("{good} Änderungen eingetragen."),
                    (0, _) => "Davon ließ sich nichts eintragen.".into(),
                    (good, all) => format!("{good} von {all} eingetragen. Der Rest ist rot markiert."),
                }, (good > 0).then_some(backup)));
                self.look(self.base.tick);
                self.order(Order::List);
            }
            (Order::Write { .. }, Answer::Failed(code)) => self.note = Some((match code {
                LARGE => "Ein Bereich zum Löschen ist zu groß, um ihn vorher zu sichern. Es wurde nichts geändert.".into(),
                5 => "Einen Teil davon darf hier niemand lesen, also lässt er sich nicht sichern. Es wurde nichts geändert.".into(),
                _ => format!("Der alte Stand ließ sich nicht sichern. Es wurde nichts geändert. (Fehler {code})"),
            }, None)),
            (Order::Restore(_), answer) => {
                self.note = Some((match answer {
                    Answer::Restored(0) => "Alles ist wieder wie vorher.".into(),
                    Answer::Restored(count) => format!("{count} Einträge ließen sich nicht zurücknehmen."),
                    Answer::Failed(code) => format!("Die Sicherung ließ sich nicht lesen. (Fehler {code})"),
                    _ => return,
                }, None));
                for row in &mut self.rows {
                    if row.done.take() == Some(0) {
                        row.on = true;
                    }
                }
                self.look(self.base.tick);
            }
            (_, Answer::List(saved)) => self.saved = saved,
            (Order::Forget(_), Answer::Failed(code)) => {
                self.note = Some((format!("Das Löschen ging nicht. (Fehler {code})"), None));
                self.order(Order::List);
            }
            (Order::Forget(_), _) => self.order(Order::List),
            _ => {}
        }
    }
    pub fn hover(&mut self, x: i32, y: i32) -> bool {
        self.base.hover(x, y)
    }
    pub fn press(&mut self, x: i32, y: i32) {
        // Eine Zeile wählt man sofort, ein Knopf gilt erst beim Loslassen.
        if let Some(act @ (Act::Row(_) | Act::Line(_))) = self.base.press(x, y) {
            self.act(act);
        }
    }
    pub fn release(&mut self, x: i32, y: i32) {
        if let Some(act) = self.base.release(x, y).filter(|act| !matches!(act, Act::Row(_) | Act::Line(_))) {
            self.act(act);
        }
    }
    pub fn wheel(&mut self, delta: i32, x: i32, sideways: bool) {
        let by = -delta / 2;
        if self.path.is_none() || self.base.scale.from(x) >= self.split {
            self.scroll = (self.scroll + by).clamp(0, self.most);
        } else if sideways {
            self.text_scroll.0 = (self.text_scroll.0 + by).clamp(0, self.text_most.0);
        } else {
            self.text_scroll.1 = (self.text_scroll.1 + by).clamp(0, self.text_most.1);
        }
    }
    fn choose(&mut self, at: usize, show: (bool, bool)) {
        self.chosen = Some(at);
        self.show = show;
    }
    pub fn act(&mut self, act: Act) {
        let back = self.note.take().and_then(|note| note.1);
        if self.busy {
            return;
        }
        match act {
            Act::Minimize | Act::Maximize | Act::Close => {}
            Act::Back if self.path.is_some() => {
                self.path = None;
                (self.lines, self.rows, self.order, self.troubles, self.chosen, self.scroll) = (vec![], vec![], vec![], vec![], None, 0);
                self.order(Order::List);
            }
            Act::Back => self.jobs.push(Job::Leave),
            Act::Open => self.jobs.push(Job::Open),
            Act::Saved(at) => if let Some(name) = self.saved.get(at).cloned() {
                self.open(&name);
            },
            Act::Forget(at) => if let Some(name) = self.saved.get(at).cloned() {
                self.order(Order::Forget(name));
            },
            Act::Text(text) => self.text = text,
            Act::Row(at) => self.choose(at, (true, false)),
            Act::Line(line) => if let Some(at) = self.rows.iter().position(|row| row.change.lines.contains(&line)) {
                self.choose(at, (false, true));
            },
            Act::Check(at) => {
                self.choose(at, (true, false));
                if let Some(row) = self.rows.get_mut(at).filter(|row| !row.is_same()) {
                    row.on = !row.on;
                }
            }
            Act::All => {
                let on = !self.rows.iter().all(|row| row.on || row.is_same());
                self.rows.iter_mut().for_each(|row| row.on = on && !row.is_same());
            }
            Act::Write => {
                let changes: Vec<_> = self.wanted().map(|(at, row)| (at, row.change.clone())).collect();
                if let (Some(path), false, false) = (&self.path, changes.is_empty(), self.is_locked()) {
                    let name = name_of(path).to_string();
                    self.order(Order::Write { name, changes });
                }
            }
            Act::Undo => if let Some(path) = back {
                self.order(Order::Restore(path));
            },
            Act::Elevate => self.jobs.push(Job::Elevate),
        }
    }
    /// `false`, wenn die Taste hier nichts bedeutet
    pub fn key(&mut self, code: u32, ctrl: bool) -> bool {
        match code {
            0x4f if ctrl => self.act(Act::Open),
            0x41 if ctrl && self.path.is_some() => self.act(Act::All),
            0x1b if self.path.is_some() => self.act(Act::Back),
            0x74 if self.path.is_some() && !self.busy => self.look(self.base.tick),
            0x20 => match self.chosen {
                Some(at) => self.act(Act::Check(at)),
                None => return false,
            },
            0x26 | 0x28 if !self.order.is_empty() => {
                let at = self.order.iter().position(|&at| Some(at) == self.chosen);
                let next = if code == 0x26 { at.map_or(0, |at| at.saturating_sub(1)) } else { at.map_or(0, |at| (at + 1).min(self.order.len() - 1)) };
                self.choose(self.order[next], (true, true));
            }
            _ => return false,
        }
        true
    }
}
