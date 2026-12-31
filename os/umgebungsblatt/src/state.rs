// SPDX-License-Identifier: GPL-2.0-or-later
//! Was die Seite weiß und was ein Klick oder eine Taste ändert
use crate::hosts;
use alloc::{format, string::{String, ToString}, vec, vec::Vec};
use blatt::{entry::Style, Acts, Base, Entry};
use core::net::IpAddr;
use grafik::NORMAL;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Vars,
    Hosts,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Name,
    /// Wert oder Adresse
    Value,
    Note,
    /// Ein Ordner aus der Liste oder ein neuer
    Folder,
}
const FIELDS: usize = 4;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Minimize,
    Maximize,
    Close,
    /// Zurück zur Liste, von dort zu den Bereichen
    Back,
    /// Mein Konto oder der ganze PC
    All(bool),
    New,
    Row(u32),
    Switch(u32),
    Delete,
    Save,
    Discard,
    Undo,
    Elevate,
    Field(Field),
    Folder(usize),
    Up(usize),
    Down(usize),
    Drop(usize),
    /// Übernimmt das Feld in die Liste der Ordner.
    Put,
    Browse,
}
impl Acts for Act {
    const MINIMIZE: Act = Act::Minimize;
    const MAXIMIZE: Act = Act::Maximize;
    const CLOSE: Act = Act::Close;
}
/// Eine Variable, oder ein Eintrag der Hosts-Datei: dann sind `name` die Namen und `value` die Adresse.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    /// 0 = noch nicht gespeichert
    pub id: u32,
    pub on: bool,
    pub name: String,
    pub value: String,
    pub note: String,
}
/// Eine Variable vorher und nachher. `None`: Es gibt sie nicht.
pub type Pair = Option<(String, String)>;
#[derive(Clone, Debug, PartialEq)]
pub enum Order {
    Load,
    Var { all: bool, old: Pair, new: Pair },
    /// Der ganze Text. Steht nicht mehr `old` in der Datei, hat sie jemand anderes geändert.
    Hosts { old: String, new: String },
    /// Gibt es diesen Ordner?
    Check(String),
}
#[derive(Clone, Debug, PartialEq)]
pub enum Job {
    Order(Order),
    Browse,
    Copy(String),
    Paste,
    /// Zu den Bereichen des Admin Centers
    Leave,
    /// Dieselbe Seite noch einmal als Administrator
    Elevate,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Loaded {
    pub own: Vec<(String, String)>,
    pub all: Vec<(String, String)>,
    pub hosts: String,
}
/// Die Datei ist nicht mehr so, wie sie hier zu sehen war. (ERROR_REVISION_MISMATCH)
pub const CHANGED: u32 = 1306;
/// So oft wird nachgesehen, in Millisekunden.
const LOOK: u64 = 5000;
/// Die legt NyuOS für jedes Programm selbst fest, siehe `accounts.rs` im Kernel.
const FIXED: [&str; 22] = ["ComSpec", "OS", "PROCESSOR_ARCHITECTURE", "SystemDrive", "SystemRoot", "HOMEDRIVE", "HOMEPATH", "windir", "ProgramData", "ALLUSERSPROFILE", "COMPUTERNAME", "NUMBER_OF_PROCESSORS",
    "ProgramFiles", "ProgramFiles(x86)", "ProgramW6432", "CommonProgramFiles", "CommonProgramFiles(x86)", "CommonProgramW6432", "USERNAME", "USERPROFILE", "APPDATA", "LOCALAPPDATA"];
pub fn is_fixed(name: &str) -> bool {
    FIXED.iter().any(|fixed| fixed.eq_ignore_ascii_case(name.trim()))
}
/// Steht darin eine Liste von Ordnern?
pub fn is_path(name: &str) -> bool {
    let name = name.trim();
    name.len() >= 4 && name.is_char_boundary(name.len() - 4) && name[name.len() - 4..].eq_ignore_ascii_case("path") && !is_fixed(name)
}
pub fn folders(value: &str) -> Vec<&str> {
    value.split(';').map(str::trim).filter(|folder| !folder.is_empty()).collect()
}
fn key(name: &str) -> u32 {
    name.to_lowercase().bytes().fold(0x811c_9dc5, |sum: u32, byte| (sum ^ u32::from(byte)).wrapping_mul(0x0100_0193)).max(1)
}

pub struct State {
    pub base: Base<Act>,
    pub jobs: Vec<Job>,
    pub kind: Kind,
    /// Der ganze PC statt nur das eigene Konto
    pub all: bool,
    /// Darf dieses Programm den ganzen PC ändern?
    pub admin: bool,
    /// Was für Programme gerade gilt, um `%NAME%` einzusetzen
    pub known: Vec<(String, String)>,
    pub data: Loaded,
    pub loaded: bool,
    pub rows: Vec<Row>,
    pub chosen: Option<u32>,
    /// Das Gewählte, wie es gerade dasteht
    pub draft: Option<Row>,
    pub entries: [Entry; FIELDS],
    pub focus: Option<Field>,
    /// Dieser Ordner steht im Feld.
    pub folder: Option<usize>,
    dragging: bool,
    checked: Vec<(String, Option<bool>)>,
    /// Meldung unten, vielleicht mit einem Weg zurück
    pub note: Option<(String, Option<Order>)>,
    /// Im schmalen Fenster ist das Gewählte allein zu sehen.
    pub detail: bool,
    pub narrow: bool,
    /// Die Leiste mit den Bereichen ist nicht zu sehen, dorthin führt dann ein Pfeil.
    pub alone: bool,
    pub(crate) mark: grafik::Color,
    pub busy: bool,
    pub scroll: i32,
    pub side_scroll: i32,
    pub(crate) most: (i32, i32),
    pub(crate) side: i32,
    looked: u64,
}
impl State {
    pub fn new(kind: Kind, admin: bool) -> Self {
        State { base: Base::default(), jobs: vec![], kind, all: false, admin, known: vec![], data: Loaded::default(), loaded: false, rows: vec![], chosen: None, draft: None, entries: core::array::from_fn(|_| Entry::default()),
            focus: None, folder: None, dragging: false, checked: vec![], note: None, detail: false, narrow: false, alone: false, mark: 0, busy: false, scroll: 0, side_scroll: 0, most: (0, 0), side: i32::MAX, looked: 0 }
    }
    pub fn may_change(&self) -> bool {
        self.admin || self.kind == Kind::Vars && !self.all
    }
    pub fn saved(&self) -> Option<&Row> {
        self.rows.iter().find(|row| Some(row.id) == self.chosen)
    }
    pub fn is_changed(&self) -> bool {
        self.draft.as_ref().is_some_and(|draft| self.saved() != Some(draft))
    }
    /// Setzt `%NAME%` ein, soweit es ihn gibt.
    pub fn filled(&self, text: &str) -> String {
        let (mut done, mut rest) = (String::new(), text);
        while let Some((before, after)) = rest.split_once('%') {
            done += before;
            let known = after.split_once('%').and_then(|(name, more)| Some((&self.known.iter().find(|one| !name.is_empty() && one.0.to_lowercase() == name.to_lowercase())?.1, more)));
            match known {
                Some((value, more)) => {
                    done += value;
                    rest = more;
                }
                None => {
                    done.push('%');
                    rest = after;
                }
            }
        }
        done + rest
    }
    /// Fehlt dieser Ordner? Solange es niemand weiß, gilt er als da.
    pub fn is_missing(&self, folder: &str) -> bool {
        self.checked.iter().any(|one| one.0 == folder && one.1 == Some(false))
    }
    /// Was am Gewählten nicht stimmt, und in welchem Feld
    pub fn problem(&self) -> Option<(Field, String)> {
        let draft = self.draft.as_ref()?;
        let others = || self.rows.iter().filter(|row| row.id != draft.id);
        let name = draft.name.trim();
        match self.kind {
            Kind::Vars => {
                if name.is_empty() {
                    return Some((Field::Name, "Gib ihr einen Namen.".into()));
                }
                if name.contains(['=', '%', '\\']) || name.encode_utf16().count() > 255 {
                    return Some((Field::Name, "Im Namen gehen die Zeichen = % und \\ nicht.".into()));
                }
                if is_fixed(name) {
                    return Some((Field::Name, "Diese Variable legt NyuOS selbst fest.".into()));
                }
                if others().any(|row| row.name.to_lowercase() == name.to_lowercase()) {
                    return Some((Field::Name, "Diese Variable gibt es schon.".into()));
                }
                if draft.value.trim().is_empty() {
                    return Some((Field::Value, "Ohne Inhalt gibt es die Variable nicht.".into()));
                }
                (draft.value.encode_utf16().count() > 32_000).then(|| (Field::Value, "Das ist zu lang.".into()))
            }
            Kind::Hosts => {
                if draft.value.trim().parse::<IpAddr>().is_err() {
                    return Some((Field::Value, "Das ist keine Adresse. Sie sieht aus wie 192.168.1.20 oder fd00::20.".into()));
                }
                let mut names = name.split_whitespace().peekable();
                if names.peek().is_none() {
                    return Some((Field::Name, "Gib mindestens einen Namen an.".into()));
                }
                names.find(|name| !hosts::is_name(name)).map(|name| (Field::Name, format!("„{name}“ geht nicht. Erlaubt sind a bis z, Ziffern, Punkt und Bindestrich.")))
            }
        }
    }
    /// Steht einer der Namen noch in einer anderen Zeile, die an ist?
    pub fn twice(&self) -> Option<&str> {
        let draft = self.draft.as_ref().filter(|draft| self.kind == Kind::Hosts && draft.on)?;
        let six = |row: &Row| row.value.contains(':');
        draft.name.split_whitespace().find(|name| self.rows.iter().any(|row| row.id != draft.id && row.on && six(row) == six(draft) && row.name.split_whitespace().any(|other| other.eq_ignore_ascii_case(name))))
    }
    pub(crate) fn style(&self, field: Field) -> Style {
        let wrong = field != Field::Folder && self.is_changed() && self.problem().is_some_and(|problem| problem.0 == field && !self.entries[field as usize].text.is_empty());
        Style { font: &NORMAL, right: false, focused: self.focus == Some(field), wrong }
    }
    fn order(&mut self, order: Order) {
        self.busy |= matches!(order, Order::Var { .. } | Order::Hosts { .. });
        self.jobs.push(Job::Order(order));
    }
    /// Vor jedem Ereignis: die Zeit, und ob es etwas nachzusehen gibt
    pub fn set_time(&mut self, now: u64) {
        self.base.tick = now;
        if self.looked == 0 || now >= self.looked + LOOK {
            self.looked = now;
            self.order(Order::Load);
            // Vielleicht hat jemand den Ordner inzwischen angelegt.
            let parts = self.parts();
            self.checked.retain(|one| parts.contains(&one.0));
            self.jobs.extend(self.checked.iter().map(|one| Job::Order(Order::Check(one.0.clone()))));
        }
    }
    fn list(&mut self) {
        self.rows = match self.kind {
            Kind::Hosts => hosts::rows(&self.data.hosts),
            Kind::Vars => {
                let mut rows: Vec<Row> = if self.all { &self.data.all } else { &self.data.own }.iter().map(|(name, value)| Row { id: key(name), on: true, name: name.clone(), value: value.clone(), note: String::new() }).collect();
                // Suchpfade zuerst, die braucht man am häufigsten.
                rows.sort_by_cached_key(|row| (!is_path(&row.name), row.name.to_lowercase()));
                rows
            }
        };
    }
    fn fill(&mut self) {
        let draft = self.draft.clone().unwrap_or_default();
        for (field, text) in [(Field::Name, &draft.name), (Field::Value, &draft.value), (Field::Note, &draft.note)] {
            self.entries[field as usize] = Entry::new(text);
        }
        self.entries[Field::Folder as usize] = Entry::default();
        (self.focus, self.folder) = (None, None);
        self.check();
    }
    fn choose(&mut self, id: Option<u32>) {
        self.chosen = id;
        self.draft = self.saved().cloned();
        self.side_scroll = 0;
        self.fill();
    }
    fn choose_first(&mut self) {
        let first = self.rows.first().map(|row| row.id);
        self.choose(first);
    }
    /// Lässt nach allen Ordnern sehen, von denen noch niemand weiß, ob es sie gibt.
    fn check(&mut self) {
        let Some(draft) = self.draft.as_ref().filter(|draft| self.kind == Kind::Vars && is_path(&draft.name)) else { return };
        let new: Vec<String> = folders(&draft.value).into_iter().filter(|folder| !self.checked.iter().any(|one| one.0 == *folder)).map(Into::into).collect();
        for folder in new {
            self.jobs.push(Job::Order(Order::Check(folder.clone())));
            self.checked.push((folder, None));
        }
    }
    pub fn found(&mut self, folder: &str, there: bool) {
        self.checked.iter_mut().filter(|one| one.0 == folder).for_each(|one| one.1 = Some(there));
    }
    /// Ein Auftrag ist erledigt. `data` ist der Stand danach.
    pub fn answered(&mut self, order: Order, answer: Result<(), u32>, data: Option<Loaded>) {
        let is_change = matches!(order, Order::Var { .. } | Order::Hosts { .. });
        if is_change {
            self.busy = false;
            match answer {
                Ok(()) => self.done(order),
                Err(code) => self.note = Some((match code {
                    5 => "Dafür braucht es Administratorrechte.".into(),
                    CHANGED => "Jemand anderes hat die Hosts-Datei gerade geändert. Sieh sie dir noch einmal an.".into(),
                    _ => format!("Das ließ sich nicht speichern. Fehler {code}"),
                }, None)),
            }
        }
        let Some(data) = data.filter(|_| !self.busy) else { return };
        let changed = self.is_changed();
        self.data = data;
        self.list();
        let first = !core::mem::replace(&mut self.loaded, true);
        if is_change && answer.is_ok() {
            // Eine neue Zeile steht ganz unten.
            if self.chosen == Some(0) {
                self.chosen = self.rows.last().map(|row| row.id);
            }
            let chosen = self.chosen;
            self.choose(chosen);
        } else if !changed && self.focus.is_none() {
            let old = self.draft.take();
            self.draft = self.saved().cloned();
            if self.draft != old {
                self.fill();
            }
        }
        if self.draft.is_none() || first && self.chosen.is_none() {
            self.detail = false;
            self.choose_first();
        }
    }
    fn done(&mut self, order: Order) {
        match order {
            Order::Var { all, old, new } => {
                let text = match (&old, &new) {
                    (Some(old), None) => format!("„{}“ gelöscht", old.0),
                    _ => "Gespeichert. Aus dem Startmenü geöffnete Programme bekommen es gleich, schon offene erst nach einem Neustart.".into(),
                };
                self.chosen = new.as_ref().map(|new| key(&new.0));
                self.draft = None;
                self.note = Some((text, Some(Order::Var { all, old: new, new: old })));
            }
            Order::Hosts { old, new } => {
                let count = |text: &str| hosts::rows(text).len();
                let text = if count(&new) < count(&old) { "Eintrag gelöscht" } else { "Gespeichert. Es gilt sofort." };
                if self.draft.as_ref().is_some_and(|draft| draft.id == 0) && count(&new) > count(&old) {
                    self.chosen = Some(0);
                }
                self.draft = None;
                self.note = Some((text.into(), Some(Order::Hosts { old: new, new: old })));
            }
            _ => {}
        }
    }
    /// Der Benutzer hat einen Ordner ausgesucht.
    pub fn browsed(&mut self, folder: String) {
        self.entries[Field::Folder as usize] = Entry::new(&folder);
        self.put();
    }
    fn set_folders(&mut self, all: &[String]) {
        if let Some(draft) = &mut self.draft {
            draft.value = all.join(";");
        }
        self.check();
    }
    fn parts(&self) -> Vec<String> {
        self.draft.as_ref().map_or(vec![], |draft| folders(&draft.value).into_iter().map(Into::into).collect())
    }
    fn put(&mut self) {
        // In Anführungszeichen kopiert man Pfade oft aus „Dateien“.
        let text = self.entries[Field::Folder as usize].text.trim().trim_matches('"').to_string();
        let mut all = self.parts();
        let new = folders(&text).into_iter().map(String::from);
        match self.folder {
            Some(at) if at < all.len() => _ = all.splice(at..=at, new).collect::<Vec<_>>(),
            _ => all.extend(new),
        }
        let mut kept: Vec<String> = vec![];
        for folder in all {
            if !kept.iter().any(|other| other.trim_end_matches('\\').to_lowercase() == folder.trim_end_matches('\\').to_lowercase()) {
                kept.push(folder);
            }
        }
        self.set_folders(&kept);
        self.entries[Field::Folder as usize] = Entry::default();
        self.folder = None;
    }
    fn focus(&mut self, field: Field) {
        self.focus = Some(field);
        self.base.blink = self.base.tick;
    }
    /// Was in den Feldern steht, gilt sofort als Entwurf.
    fn take(&mut self) {
        let text = |field: Field| self.entries[field as usize].text.clone();
        let (name, value, note) = (text(Field::Name), text(Field::Value), text(Field::Note));
        let Some(draft) = &mut self.draft else { return };
        match self.focus {
            Some(Field::Name) => {
                draft.name = name;
                self.entries[Field::Value as usize] = Entry::new(&draft.value);
            }
            Some(Field::Value) => draft.value = value,
            Some(Field::Note) => draft.note = note,
            _ => {}
        }
    }
    pub fn press(&mut self, x: i32, y: i32) {
        let act = self.base.press(x, y);
        if let Some(Act::Field(field)) = act {
            if self.may_change() {
                self.focus(field);
                let at = self.place(field, x);
                self.entries[field as usize].go(at, false);
                self.dragging = true;
            }
        } else if act.is_none() {
            self.focus = None;
        }
    }
    fn place(&self, field: Field, x: i32) -> usize {
        let area = self.base.area_of(Act::Field(field)).unwrap_or_default();
        self.entries[field as usize].at(&area, &self.style(field), self.base.scale.from(x))
    }
    pub fn hover(&mut self, x: i32, y: i32) -> bool {
        if let Some(field) = self.focus.filter(|_| self.dragging) {
            let at = self.place(field, x);
            self.entries[field as usize].go(at, true);
            return true;
        }
        self.base.hover(x, y)
    }
    pub fn release(&mut self, x: i32, y: i32) {
        self.dragging = false;
        if let Some(act) = self.base.release(x, y) {
            self.act(act);
        }
    }
    pub fn wheel(&mut self, delta: i32, x: i32) {
        let by = -delta / 2;
        if self.base.scale.from(x) >= self.side { self.side_scroll = (self.side_scroll + by).clamp(0, self.most.1) } else { self.scroll = (self.scroll + by).clamp(0, self.most.0) }
    }
    /// Bevor etwas anderes gewählt wird: Was noch nicht gespeichert ist, soll nicht einfach verschwinden.
    fn holds(&mut self) -> bool {
        let empty = self.draft.as_ref().is_some_and(|draft| draft.id == 0 && draft.name.trim().is_empty() && draft.value.trim().is_empty());
        if self.is_changed() && !empty {
            self.note = Some(("Speichere oder verwirf zuerst deine Änderung.".into(), None));
            self.detail = true;
            return true;
        }
        false
    }
    fn var(&mut self, old: Pair, new: Pair) {
        self.order(Order::Var { all: self.all, old, new });
    }
    fn write(&mut self, id: u32, row: Option<&Row>) {
        let old = self.data.hosts.clone();
        self.order(Order::Hosts { new: hosts::with(&old, id, row), old });
    }
    pub fn act(&mut self, act: Act) {
        if let Act::Field(_) = act {
            return;
        }
        let note = self.note.take();
        self.focus = None;
        if self.busy {
            return;
        }
        match act {
            Act::Minimize | Act::Maximize | Act::Close | Act::Field(_) => {}
            Act::Back if self.detail && self.narrow => {
                if !self.holds() {
                    self.detail = false;
                    if self.draft.as_ref().is_some_and(|draft| draft.id == 0) {
                        self.choose_first();
                    }
                }
            }
            Act::Back => self.jobs.push(Job::Leave),
            Act::Elevate => self.jobs.push(Job::Elevate),
            Act::All(all) => if self.all != all && !self.holds() {
                (self.all, self.scroll, self.detail) = (all, 0, false);
                self.list();
                self.choose_first();
            },
            Act::Row(id) => {
                if self.chosen != Some(id) {
                    if self.holds() {
                        return;
                    }
                    self.choose(Some(id));
                }
                self.detail = true;
            }
            Act::Undo => if let Some((_, Some(order))) = note {
                self.order(order);
            },
            _ if !self.may_change() => {}
            Act::New => if !self.holds() {
                self.chosen = None;
                self.draft = Some(Row { on: true, ..Row::default() });
                self.side_scroll = 0;
                self.fill();
                self.detail = true;
                self.focus(if self.kind == Kind::Vars { Field::Name } else { Field::Value });
            },
            Act::Switch(id) => {
                if self.chosen != Some(id) {
                    if self.holds() {
                        return;
                    }
                    self.choose(Some(id));
                }
                let Some(draft) = &mut self.draft else { return };
                draft.on = !draft.on;
                // Stimmt der Rest, gilt es gleich, sonst erst beim Speichern.
                if id != 0 && self.problem().is_none() {
                    self.act(Act::Save);
                }
            }
            Act::Delete => {
                let Some(row) = self.saved().cloned() else {
                    self.choose_first();
                    self.detail = false;
                    return;
                };
                match self.kind {
                    Kind::Vars => self.var(Some((row.name, row.value)), None),
                    Kind::Hosts => self.write(row.id, None),
                }
                self.detail = false;
            }
            Act::Save => {
                // Was noch im Feld steht, gehört dazu.
                if !self.entries[Field::Folder as usize].text.trim().is_empty() {
                    self.put();
                }
                let Some(draft) = self.draft.clone().filter(|_| self.is_changed() && self.problem().is_none()) else { return };
                let row = Row { name: draft.name.split_whitespace().collect::<Vec<_>>().join(" "), value: draft.value.trim().into(), note: draft.note.trim().into(), ..draft };
                match self.kind {
                    Kind::Vars => {
                        let old = self.saved().map(|row| (row.name.clone(), row.value.clone()));
                        self.var(old, Some((draft.name.trim().into(), row.value)));
                    }
                    Kind::Hosts => self.write(row.id, Some(&row)),
                }
            }
            Act::Discard => {
                self.draft = self.saved().cloned();
                self.fill();
                if self.draft.is_none() {
                    self.detail = false;
                    self.choose_first();
                }
            }
            Act::Folder(at) => {
                let same = self.folder == Some(at);
                self.folder = if same { None } else { Some(at) };
                self.entries[Field::Folder as usize] = Entry::new(&if same { String::new() } else { self.parts().into_iter().nth(at).unwrap_or_default() });
                self.focus(Field::Folder);
            }
            Act::Up(at) | Act::Down(at) => {
                let mut all = self.parts();
                let to = if let Act::Up(_) = act { at.wrapping_sub(1) } else { at + 1 };
                if at < all.len() && to < all.len() {
                    all.swap(at, to);
                    self.set_folders(&all);
                    self.folder = self.folder.map(|folder| if folder == at { to } else if folder == to { at } else { folder });
                }
            }
            Act::Drop(at) => {
                let mut all = self.parts();
                if at < all.len() {
                    all.remove(at);
                    self.set_folders(&all);
                    self.folder = None;
                    self.entries[Field::Folder as usize] = Entry::default();
                }
            }
            Act::Put => self.put(),
            Act::Browse => self.jobs.push(Job::Browse),
        }
    }
    fn fields(&self) -> &'static [Field] {
        match (self.kind, &self.draft) {
            (_, None) => &[],
            (Kind::Hosts, _) => &[Field::Value, Field::Name, Field::Note],
            (_, Some(draft)) if is_path(&draft.name) => &[Field::Name, Field::Folder],
            _ => &[Field::Name, Field::Value],
        }
    }
    /// `false`, wenn die Taste hier nichts bedeutet
    pub fn key(&mut self, code: u32, ctrl: bool, shift: bool) -> bool {
        self.base.blink = self.base.tick;
        if code == 0x53 && ctrl {
            self.act(Act::Save);
            return true;
        }
        if code == 9 && self.may_change() {
            let all = self.fields();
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
                0xd if field == Field::Folder && !entry.text.trim().is_empty() => {
                    self.put();
                    return true;
                }
                0xd => {
                    self.act(Act::Save);
                    return true;
                }
                0x1b => {
                    self.focus = None;
                    if field == Field::Folder {
                        self.folder = None;
                        self.entries[field as usize] = Entry::default();
                    }
                    return true;
                }
                0x43 | 0x58 if ctrl => {
                    let text = entry.text[entry.selected()].into();
                    if code == 0x58 {
                        entry.insert("");
                    }
                    self.jobs.push(Job::Copy(text));
                }
                0x56 if ctrl => self.jobs.push(Job::Paste),
                _ => if !entry.key(code, ctrl, shift) {
                    return false;
                },
            }
            self.take();
            return true;
        }
        match code {
            0x1b if self.detail && self.narrow => self.act(Act::Back),
            0x74 => self.order(Order::Load),
            0x4e if ctrl => self.act(Act::New),
            0x2e if self.saved().is_some() => self.act(Act::Delete),
            0x20 if self.kind == Kind::Hosts && self.saved().is_some() => self.act(Act::Switch(self.chosen.unwrap_or(0))),
            0x26 | 0x28 => {
                let at = self.rows.iter().position(|row| Some(row.id) == self.chosen);
                let next = if code == 0x26 { at.map(|at| at.saturating_sub(1)) } else { Some(at.map_or(0, |at| at + 1)) };
                if let Some(id) = next.and_then(|next| self.rows.get(next)).map(|row| row.id) {
                    if !self.holds() {
                        self.choose(Some(id));
                    }
                }
            }
            _ => return false,
        }
        true
    }
    pub fn insert(&mut self, text: &str) {
        let Some(field) = self.focus.filter(|_| self.may_change()) else { return };
        self.entries[field as usize].insert(text);
        self.base.blink = self.base.tick;
        self.take();
    }
}
