// SPDX-License-Identifier: GPL-2.0-or-later
//! Was gerade offen ist und was ein Klick oder eine Taste bewirkt. Dateien, Zwischenablage und Drucker holt sich das Programm über `jobs`.
use crate::{view, field::{Field, Look}, page::Page, rows::{Line, Lines}, search::Find, sheet};
use alloc::{format, rc::Rc, string::{String, ToString}, vec, vec::Vec};
use core::ops::Range;
use grafik::{shift::{Shift, SURE}, Color, Rect, Scale, CONSOLE};
use muster::{BLOCKS, TEMPLATES};
use schreibwerk::{colors::{self, Language}, encode::{Ending, ENCODINGS}, moves, Document, Selection};

/// Die zuletzt geöffneten Dateien im Menü
const RECENT: usize = 8;
pub const ZOOM: (i32, i32) = (50, 400);
/// Bis hierher werden Farben, Vorschau und Wörter gerechnet. Darüber würde Tippen ruckeln.
const HANDY: usize = 4 << 20;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Which {
    File,
    Edit,
    View,
    Blocks,
    Templates,
    Options,
    Zoom,
    Ending,
    Charset,
    Context,
    Chip,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Focus {
    #[default]
    Text,
    Find,
    With,
    Ask,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    Minimize,
    Maximize,
    Close,
    Tab(usize),
    CloseTab(usize),
    New,
    Menu(Which),
    Item(usize),
    // Flächen
    Text,
    Bar,
    Page,
    Card,
    Shade,
    Field(Focus),
    /// Eine Marke im Feld, die wievielte
    Chip(Focus, usize),
    // Datei
    OpenFile,
    Save,
    SaveAs,
    SaveAll,
    Print,
    Shut,
    Quit,
    Recent(usize),
    // Bearbeiten
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    Erase,
    All,
    Find,
    Replace,
    Goto,
    Now,
    // Ansicht
    Wrap,
    Numbers,
    Colors,
    Preview,
    /// Um so viel, 0 ist wieder normal
    Zoom(i32),
    ZoomTo(i32),
    Ending(Ending),
    Charset(usize),
    Reopen(usize),
    // Suche
    Mode(bool),
    Way(bool),
    Hide,
    Block(usize),
    Template(usize),
    Own(usize),
    Past(usize),
    Remember,
    Example,
    Number(usize),
    Toggle(usize),
    /// Zu diesem Treffer
    Match(usize),
    Next(bool),
    One,
    Every,
    Case,
    Whole,
    KeepCase,
    Digits(u8),
    Optional,
    Choices,
    DropChip,
    // Frage und Vorschau
    Answer(usize),
    More,
    Link(usize),
    Check(usize),
}
/// Was das Programm für die Ansicht erledigt
#[derive(Clone, Debug, PartialEq)]
pub enum Job {
    Open,
    /// Diese Datei noch einmal lesen, für den Tab mit dieser Nummer
    Load(u32, String),
    /// Eine Datei aus „Zuletzt benutzt“
    OpenPath(String),
    /// Ohne Pfad fragt das Programm nach einem.
    Save { id: u32, path: Option<String>, name: String, bytes: Vec<u8> },
    Copy(String),
    Paste,
    /// Datum und Uhrzeit einfügen
    Now,
    Print(String, String),
    Link(String),
    /// Hat sich eine der Dateien geändert?
    Look(Vec<(u32, String)>),
    /// Alles sichern, was noch in keiner Datei steht, siehe `State::keep`
    Keep,
    Quit,
}
pub struct Tab {
    pub id: u32,
    pub path: Option<String>,
    pub name: String,
    pub doc: Document,
    /// Mit jeder Änderung eine neue, nie zweimal dieselbe
    pub version: u64,
    /// Zeit der Datei, als sie zuletzt gelesen oder geschrieben wurde
    pub stamp: u64,
    /// Oberste Zeile und welche davon am Bildschirm
    pub top: (usize, usize),
    /// Felder nach rechts gerollt
    pub side: usize,
    pub numbers: Option<bool>,
    pub lines: Lines,
    /// Feld, in dem man beim Hoch- und Runtergehen bleibt
    column: Option<usize>,
    /// Was vor jeder Zeile offen ist, so weit wie schon gerechnet
    opens: Vec<u8>,
    words: (u64, usize),
    kept: u64,
    /// Diesen Zeichensatz nimmt es beim nächsten Lesen, ohne selbst zu raten.
    reopen: Option<usize>,
}
impl Tab {
    fn new(id: u32, version: u64, name: &str, doc: Document) -> Tab {
        Tab { id, path: None, name: name.into(), doc, version, stamp: 0, top: (0, 0), side: 0, numbers: None, lines: Lines::default(), column: None, opens: vec![colors::START], words: (0, 0), kept: 0, reopen: None }
    }
    pub fn language(&self) -> Option<Language> {
        colors::language(&self.name).filter(|_| self.doc.rope().len() <= HANDY)
    }
    pub fn has_numbers(&self) -> bool {
        self.numbers.unwrap_or(self.language().is_some_and(|language| language != Language::Markdown))
    }
    pub fn line(&mut self, columns: Option<usize>, line: usize) -> Rc<Line> {
        self.lines.get(&self.doc, self.version, columns, line)
    }
    /// Was vor dieser Zeile offen ist
    pub fn open(&mut self, language: Language, line: usize) -> u8 {
        while self.opens.len() <= line {
            let at = self.opens.len() - 1;
            let text = self.doc.rope().slice(self.doc.rope().line(at));
            self.opens.push(colors::line(language, self.opens[at], &text).1);
        }
        self.opens[line]
    }
    pub fn words(&mut self) -> Option<usize> {
        let rope = self.doc.rope();
        if rope.len() > HANDY {
            return None;
        }
        if self.words.0 != self.version {
            self.words = (self.version, moves::count(rope.parts(0..rope.len())).0);
        }
        Some(self.words.1)
    }
    /// So viele Zeilen am Bildschirm weiter, und ob es so weit ging
    pub fn walk(&mut self, columns: Option<usize>, (mut line, mut row): (usize, usize), by: isize) -> (usize, usize) {
        let last = self.doc.rope().lines() - 1;
        line = line.min(last);
        row = row.min(self.line(columns, line).rows() - 1);
        let mut left = by.unsigned_abs();
        while left > 0 {
            if by > 0 {
                let rest = self.line(columns, line).rows() - 1 - row;
                if left <= rest {
                    return (line, row + left);
                }
                if line == last {
                    return (line, row + rest);
                }
                left -= rest + 1;
                (line, row) = (line + 1, 0);
            } else {
                if left <= row {
                    return (line, row - left);
                }
                if line == 0 {
                    return (0, 0);
                }
                left -= row + 1;
                line -= 1;
                row = self.line(columns, line).rows() - 1;
            }
        }
        (line, row)
    }
    /// Wo ein Zeichen steht: Zeile, Zeile am Bildschirm und Feld
    pub fn place(&mut self, columns: Option<usize>, at: usize) -> (usize, usize, usize) {
        let line = self.doc.rope().line_at(at);
        let found = self.line(columns, line);
        let (row, column) = found.place(at - found.start);
        (line, row, column)
    }
}

pub struct Item {
    /// Leer ist es ein Strich, ohne `act` eine Überschrift.
    pub text: String,
    pub hint: String,
    pub check: bool,
    pub act: Option<Act>,
    pub on: bool,
}
impl Item {
    fn new(text: &str, hint: &str, act: Act) -> Item {
        Item { text: text.into(), hint: hint.into(), check: false, act: Some(act), on: true }
    }
    fn line() -> Item {
        Item { text: String::new(), hint: String::new(), check: false, act: None, on: false }
    }
    fn title(text: &str) -> Item {
        Item { text: text.into(), ..Item::line() }
    }
    fn on(self, on: bool) -> Item {
        Item { on, ..self }
    }
    fn check(self, check: bool) -> Item {
        Item { check, ..self }
    }
}
pub struct Menu {
    pub which: Which,
    /// Darunter klappt es auf.
    pub from: Rect,
    pub items: Vec<Item>,
    pub hot: Option<usize>,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    /// Diesen Tab vor dem Schließen speichern?
    Save(u32),
    Goto,
    /// Die Auswahl der Marke „Eins von“
    Choices,
    /// Das Zeichen gibt es im Zeichensatz nicht.
    Unknown(u32),
    /// Nur eine Nachricht
    Tell,
    /// Die Datei hat jemand anderes geändert.
    Changed(u32),
    /// Beim Lesen ging etwas verloren.
    Damaged(u32),
}
pub struct Question {
    pub ask: Ask,
    pub title: String,
    pub text: String,
    /// Fehlercode, erst auf Klick
    pub more: Option<String>,
    pub open: bool,
    pub field: Option<Field>,
    /// Der erste ist gefüllt.
    pub answers: &'static [&'static str],
}
enum Drag {
    /// Was der erste Klick markiert hat, und ob es um Zeichen, Wörter oder Zeilen geht
    Text(Range<usize>, u8),
    /// Wie weit über dem Griff man ihn hält
    Bar(i32),
    Field(Focus),
    /// Wo er angefasst wurde, und ob er sich schon bewegt
    Tab(u32, (i32, i32), bool),
}

pub struct State {
    pub shift: Shift,
    /// Ohne Bewegungen
    pub calm: bool,
    /// Aus dem Fenster gezogen: Das Programm macht daraus ein eigenes.
    pub pulled: Option<Tab>,
    pub tabs: Vec<Tab>,
    pub active: usize,
    /// Größe in echten Punkten
    pub size: (i32, i32),
    pub scale: Scale,
    pub dark: bool,
    /// Die Farbe, die in den Einstellungen gewählt ist
    pub tint: Option<Color>,
    /// Ist das Fenster vorn, und ist es groß?
    pub front: bool,
    pub maximized: bool,
    pub tick: u64,
    pub jobs: Vec<Job>,
    pub hits: Vec<(Rect, Act)>,
    pub hot: Option<Act>,
    pub down: Option<Act>,
    pub focus: Focus,
    pub menu: Option<Menu>,
    pub question: Option<Question>,
    pub find: Find,
    pub page: Page,
    pub wrap: bool,
    pub colors: bool,
    pub preview: bool,
    pub zoom: i32,
    pub recent: Vec<String>,
    /// Kurz unten zu lesen, und seit wann
    pub notice: Option<(String, u64)>,
    /// Seit wann die Schreibstelle an ihrem Platz ist
    pub blink: u64,
    drag: Option<Drag>,
    /// Wo die Maus zuletzt war, in echten Punkten
    mouse: (i32, i32),
    /// Zeit, Stelle und Zahl der letzten Klicks
    clicks: (u64, (i32, i32), u8),
    versions: u64,
    ids: u32,
    /// Seit wann etwas zu sichern ist
    touched: Option<u64>,
    /// Dieser Tab geht zu, sobald er gespeichert ist.
    closing: Option<u32>,
    /// Die Marke, deren Menü offen ist
    chip: (Focus, Range<usize>),
}
impl Default for State {
    fn default() -> Self {
        State::new()
    }
}
impl State {
    pub fn new() -> State {
        let mut state = State { shift: Shift::default(), calm: false, pulled: None, tabs: Vec::new(), active: 0, size: (0, 0), scale: Scale::ONE, dark: false, tint: None, front: true, maximized: false, tick: 0, jobs: Vec::new(), hits: Vec::new(), hot: None, down: None,
            focus: Focus::Text, menu: None, question: None, find: Find::default(), page: Page::default(), wrap: true, colors: true, preview: true, zoom: 100, recent: Vec::new(), notice: None, blink: 0,
            drag: None, mouse: (0, 0), clicks: (0, (0, 0), 0), versions: 0, ids: 0, touched: None, closing: None, chip: (Focus::Find, 0..0) };
        state.add(None, Document::default());
        state
    }
    fn version(&mut self) -> u64 {
        self.versions += 1;
        self.versions
    }
    fn add(&mut self, path: Option<String>, doc: Document) -> u32 {
        self.ids += 1;
        let name = path.as_deref().map_or("Unbenannt", file_name).to_string();
        let version = self.version();
        self.tabs.push(Tab { path, ..Tab::new(self.ids, version, &name, doc) });
        self.ids
    }
    pub fn tab(&self) -> &Tab {
        &self.tabs[self.active]
    }
    pub fn tab_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.active]
    }
    fn find_tab(&self, id: u32) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.id == id)
    }
    pub fn say(&mut self, text: &str) {
        self.notice = Some((text.into(), self.tick));
    }
    /// Etwas ging schief. Die Nummer steht unter „Mehr anzeigen“.
    pub fn fail(&mut self, title: &str, text: &str, code: u32) {
        self.tell(title, text, Some(format!("Fehler {code}")));
    }
    fn tell(&mut self, title: &str, text: &str, more: Option<String>) {
        self.ask(Ask::Tell, title, text, None, &["OK"]);
        if let Some(question) = &mut self.question {
            question.more = more;
        }
    }
    fn ask(&mut self, ask: Ask, title: &str, text: &str, field: Option<&str>, answers: &'static [&'static str]) {
        let field = field.map(|text| Field { anchor: 0, ..Field::new(text, Look::Plain) });
        self.menu = None;
        self.focus = if field.is_some() { Focus::Ask } else { self.focus };
        self.question = Some(Question { ask, title: title.into(), text: text.into(), more: None, open: false, field, answers });
    }

    // Dateien ----------------------------------------------------------------------------------------------------------------------------

    /// Eine Datei wurde gelesen. Ist sie schon offen, kommt nur ihr Tab nach vorn.
    pub fn opened(&mut self, path: &str, bytes: &[u8], stamp: u64) {
        self.remember_file(path);
        if let Some(at) = self.tabs.iter().position(|tab| tab.path.as_deref().is_some_and(|other| other.eq_ignore_ascii_case(path))) {
            return self.turn(at);
        }
        let doc = Document::open(bytes);
        let damaged = doc.damaged;
        // Ein leerer Tab, in dem noch nichts steht, macht Platz.
        let fresh = self.tab().path.is_none() && self.tab().doc.rope().is_empty() && !self.tab().doc.is_changed();
        let id = self.add(Some(path.into()), doc);
        let last = self.tabs.len() - 1;
        self.tabs[last].stamp = stamp;
        if fresh {
            self.tabs.swap(self.active, last);
            self.tabs.pop();
            self.turn(self.active);
        } else {
            self.turn(last);
        }
        if damaged {
            self.warn_damaged(id);
        }
    }
    fn warn_damaged(&mut self, id: u32) {
        self.ask(Ask::Damaged(id), "Nicht alles ist lesbar", "Einige Zeichen passen nicht zu diesem Zeichensatz. Wenn du speicherst, gehen sie verloren.", None, &["Verstanden"]);
    }
    /// Der Inhalt für einen Tab, der schon da ist: beim Start oder nach einer Änderung von außen
    pub fn loaded(&mut self, id: u32, bytes: &[u8], stamp: u64) {
        let Some(at) = self.find_tab(id) else { return };
        let version = self.version();
        let tab = &mut self.tabs[at];
        let Selection { anchor, caret } = tab.doc.selection;
        let mut doc = match tab.reopen.take() {
            Some(at) => Document::open_as(bytes, ENCODINGS[at]),
            None => Document::open(bytes),
        };
        let damaged = doc.damaged;
        let len = doc.rope().len();
        doc.selection = Selection { anchor: whole(&doc, anchor.min(len)), caret: whole(&doc, caret.min(len)) };
        (tab.doc, tab.version, tab.stamp) = (doc, version, stamp);
        tab.opens.truncate(1);
        tab.top.0 = tab.top.0.min(tab.doc.rope().lines() - 1);
        if damaged && self.question.is_none() {
            self.warn_damaged(id);
        }
    }
    /// Die Datei gibt es nicht mehr oder sie lässt sich nicht lesen. Beim Start verschwindet der Tab einfach.
    pub fn missing(&mut self, id: u32) {
        if let Some(at) = self.find_tab(id) {
            self.remove(at);
            if self.tabs.is_empty() {
                self.add(None, Document::default());
            }
        }
    }
    pub fn unreadable(&mut self, path: &str, code: u32) {
        self.recent.retain(|other| other != path);
        self.tell("Lässt sich nicht öffnen", &format!("„{}“ konnte nicht gelesen werden.", file_name(path)), Some(format!("{path}\nFehler {code}")));
    }
    pub fn saved(&mut self, id: u32, path: &str, stamp: u64) {
        let Some(at) = self.find_tab(id) else { return };
        let tab = &mut self.tabs[at];
        let name = file_name(path).to_string();
        if tab.name != name {
            tab.opens.truncate(1);
        }
        (tab.path, tab.name, tab.stamp) = (Some(path.into()), name, stamp);
        tab.doc.set_saved();
        self.remember_file(path);
        self.touch();
        if self.closing.take() == Some(id) {
            self.close(at);
        } else {
            self.say("Gespeichert");
        }
    }
    pub fn unsaved(&mut self, path: &str, code: u32) {
        self.closing = None;
        self.tell("Nicht gespeichert", &format!("„{}“ ließ sich nicht schreiben. Dein Text ist noch hier.", file_name(path)), Some(format!("{path}\nFehler {code}")));
    }
    /// Das Fenster zum Speichern wurde abgebrochen.
    pub fn not_saved(&mut self) {
        self.closing = None;
    }
    /// Wann diese Datei zuletzt geändert wurde. `None`, wenn es sie nicht mehr gibt
    pub fn seen(&mut self, id: u32, stamp: Option<u64>) {
        let Some(at) = self.find_tab(id) else { return };
        let Some(stamp) = stamp.filter(|stamp| *stamp != self.tabs[at].stamp) else { return };
        let tab = &mut self.tabs[at];
        tab.stamp = stamp;
        let (path, name) = (tab.path.clone().unwrap_or_default(), tab.name.clone());
        if !tab.doc.is_changed() {
            self.jobs.push(Job::Load(id, path));
        } else if self.question.is_none() {
            self.ask(Ask::Changed(id), "Die Datei hat sich geändert", &format!("Ein anderes Programm hat „{name}“ gespeichert. Hier stehen noch eigene Änderungen."), None, &["Meine behalten", "Neu laden"]);
        }
    }
    /// Das Fenster kommt nach vorn: Hat sich draußen etwas getan?
    pub fn look(&mut self) {
        let files: Vec<_> = self.tabs.iter().filter_map(|tab| Some((tab.id, tab.path.clone()?))).collect();
        if !files.is_empty() {
            self.jobs.push(Job::Look(files));
        }
    }
    fn remember_file(&mut self, path: &str) {
        self.recent.retain(|other| !other.eq_ignore_ascii_case(path));
        self.recent.insert(0, path.into());
        self.recent.truncate(RECENT);
        self.touch();
    }
    fn save(&mut self, at: usize, other: bool) {
        let tab = &self.tabs[at];
        let id = tab.id;
        match tab.doc.bytes() {
            Ok(bytes) => {
                let name = if tab.path.is_none() { format!("{}.txt", tab.name) } else { tab.name.clone() };
                self.jobs.push(Job::Save { id, path: tab.path.clone().filter(|_| !other), name, bytes });
            }
            Err(unknown) => {
                let text = format!("„{}“ gibt es in {} nicht.", unknown.0, tab.doc.encoding.name());
                self.ask(Ask::Unknown(id), "Nicht jedes Zeichen passt", &text, None, &["Als UTF-8", "Abbrechen"]);
            }
        }
    }
    pub fn turn(&mut self, at: usize) {
        self.active = at.min(self.tabs.len() - 1);
        self.focus = Focus::Text;
        self.menu = None;
        self.blink = self.tick;
        self.touch();
    }
    fn remove(&mut self, at: usize) {
        self.tabs.remove(at);
        if self.active > at || self.active == self.tabs.len() {
            self.active = self.active.saturating_sub(1);
        }
        self.touch();
    }
    /// Schließt den Tab, ohne noch einmal zu fragen. Mit dem letzten geht auch das Fenster zu.
    fn close(&mut self, at: usize) {
        self.remove(at);
        if self.tabs.is_empty() {
            self.add(None, Document::default());
            self.jobs.push(Job::Quit);
        }
        self.focus = Focus::Text;
    }
    fn shut(&mut self, at: usize) {
        let tab = &self.tabs[at];
        let empty = tab.path.is_none() && tab.doc.rope().is_empty();
        if !tab.doc.is_changed() || empty {
            return self.close(at);
        }
        let (id, name) = (tab.id, tab.name.clone());
        self.turn(at);
        self.ask(Ask::Save(id), &format!("„{name}“ speichern?"), "Sonst gehen deine Änderungen verloren.", None, &["Speichern", "Verwerfen", "Abbrechen"]);
    }

    // Sicherung --------------------------------------------------------------------------------------------------------------------------

    fn touch(&mut self) {
        self.touched.get_or_insert(self.tick);
    }
    /// Alles, womit der Editor beim nächsten Mal weitermacht: eine kleine Liste und die Texte, die sich seit dem letzten Mal geändert haben.
    /// Texte ohne eigene Datei gehen so nie verloren, auch nicht bei einem Absturz.
    pub fn keep(&mut self) -> (String, Vec<(u32, String)>) {
        let flag = |on: bool| u8::from(on);
        let mut out = format!("ansicht\t{}\t{}\t{}\t{}\t{}\n", flag(self.wrap), flag(self.colors), flag(self.preview), self.zoom, self.active);
        let mut texts = Vec::new();
        for tab in &mut self.tabs {
            let changed = tab.doc.is_changed();
            if tab.path.is_none() && tab.doc.rope().is_empty() {
                continue;
            }
            let charset = ENCODINGS.iter().position(|one| *one == tab.doc.encoding).unwrap_or(0);
            let path = tab.path.as_deref().map(escape).unwrap_or_default();
            let numbers = tab.numbers.map_or(2, flag);
            out += &format!("tab\t{}\t{path}\t{}\t{charset}\t{}\t{}\t{}\t{}\t{numbers}\n", tab.id, flag(changed), tab.doc.selection.anchor, tab.doc.selection.caret, tab.top.0, tab.stamp);
            if changed && tab.kept != tab.version {
                tab.kept = tab.version;
                let text = tab.doc.rope().slice(0..tab.doc.rope().len());
                texts.push((tab.id, if tab.doc.ending() == Ending::Cr { text.replace('\n', "\r") } else { text }));
            }
        }
        for path in &self.recent {
            out += &format!("zuletzt\t{}\n", escape(path));
        }
        for (kind, list) in [("gemerkt", &self.find.own), ("gesucht", &self.find.past)] {
            for (find, with) in list {
                out += &format!("{kind}\t{}\t{}\n", escape(find), escape(with));
            }
        }
        (out, texts)
    }
    /// Das Sichern ging nicht, beim nächsten Mal muss alles noch einmal geschrieben werden.
    pub fn not_kept(&mut self) {
        self.tabs.iter_mut().for_each(|tab| tab.kept = 0);
    }
    pub fn has_unsaved(&self) -> bool {
        self.tabs.iter().any(|tab| tab.doc.is_changed() && !(tab.path.is_none() && tab.doc.rope().is_empty()))
    }
    /// Macht dort weiter, wo `keep` aufgehört hat. `read` liefert den gesicherten Text zu einer Nummer.
    pub fn restore(&mut self, list: &str, mut read: impl FnMut(u32) -> Option<String>) {
        let mut active = 0;
        let first = self.tabs.pop();
        for line in list.lines() {
            let parts: Vec<String> = line.split('\t').map(unescape).collect();
            let number = |at: usize| parts.get(at).and_then(|part| part.parse::<u64>().ok()).unwrap_or(0);
            match (parts[0].as_str(), parts.len()) {
                ("ansicht", 6) => {
                    (self.wrap, self.colors, self.preview) = (number(1) == 1, number(2) == 1, number(3) == 1);
                    self.zoom = (number(4) as i32).clamp(ZOOM.0, ZOOM.1);
                    active = number(5) as usize;
                }
                ("tab", 10) => {
                    let (id, path) = (number(1) as u32, Some(parts[2].clone()).filter(|path| !path.is_empty()));
                    let text = if number(3) == 1 { read(id) } else { None };
                    if text.is_none() && path.is_none() || self.find_tab(id).is_some() {
                        continue;
                    }
                    let mut doc = Document::new(text.as_deref().unwrap_or(""), ENCODINGS[(number(4) as usize).min(ENCODINGS.len() - 1)]);
                    match (&text, &path) {
                        (Some(_), _) => {
                            doc.set_changed();
                            let len = doc.rope().len();
                            doc.selection = Selection { anchor: whole(&doc, (number(5) as usize).min(len)), caret: whole(&doc, (number(6) as usize).min(len)) };
                        }
                        // Die Stelle gilt, sobald die Datei gelesen ist, siehe `loaded`.
                        (None, Some(path)) => {
                            doc.selection = Selection { anchor: number(5) as usize, caret: number(6) as usize };
                            self.jobs.push(Job::Load(id, path.clone()));
                        }
                        _ => {}
                    }
                    self.add(path, doc);
                    self.ids = self.ids.max(id);
                    if let Some(tab) = self.tabs.last_mut() {
                        (tab.id, tab.stamp) = (id, number(8));
                        tab.top.0 = if text.is_some() { (number(7) as usize).min(tab.doc.rope().lines() - 1) } else { number(7) as usize };
                        tab.numbers = [Some(false), Some(true), None][number(9).min(2) as usize];
                    }
                }
                ("zuletzt", 2) => self.recent.push(parts[1].clone()),
                ("gemerkt", 3) => self.find.own.push((parts[1].clone(), parts[2].clone())),
                ("gesucht", 3) => self.find.past.push((parts[1].clone(), parts[2].clone())),
                _ => {}
            }
        }
        self.recent.truncate(RECENT);
        if self.tabs.is_empty() {
            self.tabs.extend(first);
        }
        self.active = active.min(self.tabs.len() - 1);
        self.touched = None;
    }

    // Text -------------------------------------------------------------------------------------------------------------------------------

    /// Jede Änderung am Text geht hier durch.
    fn edit(&mut self, work: impl FnOnce(&mut Document)) {
        let version = self.version();
        let tab = self.tab_mut();
        let before = tab.doc.rope().line_at(tab.doc.selection.range().start);
        let many = tab.doc.rope().len();
        work(&mut tab.doc);
        let after = tab.doc.rope().line_at(tab.doc.selection.range().start.min(tab.doc.rope().len()));
        // Getippt wird immer an der Schreibstelle, davor bleiben die Farben. Nach großen Änderungen fangen sie von vorn an.
        let near = many.abs_diff(tab.doc.rope().len()) < 64;
        tab.opens.truncate(if near { before.min(after) + 1 } else { 1 });
        tab.version = version;
        tab.column = None;
        self.moved(false);
        self.touch();
    }
    /// Änderungen an mehreren Stellen, dort hilft die Schreibstelle nicht weiter.
    fn edit_all(&mut self, work: impl FnOnce(&mut Document)) {
        self.edit(work);
        self.tab_mut().opens.truncate(1);
    }
    /// Die Schreibstelle ist woanders: Sie blinkt neu und kommt ins Bild, mit `middle` in die Mitte.
    fn moved(&mut self, middle: bool) {
        self.blink = self.tick;
        let places = sheet::places(self);
        let (columns, rows, wide) = (places.columns, places.rows as isize, places.wide);
        let tab = self.tab_mut();
        let caret = tab.doc.selection.caret;
        let (line, row, column) = tab.place(columns, caret);
        let (top, bottom) = (tab.top, { let top = tab.top; tab.walk(columns, top, rows - 1) });
        if (line, row) < top || (line, row) > bottom {
            let above = if middle { rows / 2 } else if (line, row) < top { 0 } else { rows - 1 };
            tab.top = tab.walk(columns, (line, row), -above);
        }
        if columns.is_some() {
            tab.side = 0;
        } else if column < tab.side {
            tab.side = column.saturating_sub(8);
        } else if column + 2 > tab.side + wide {
            tab.side = column + 8 - wide.min(column + 8);
        }
    }
    fn go(&mut self, at: usize, extend: bool) {
        self.tab_mut().doc.go(at, extend);
        self.tab_mut().column = None;
        self.moved(false);
        self.touch();
    }
    /// So viele Zeilen am Bildschirm nach unten oder oben
    fn go_rows(&mut self, by: isize, extend: bool) {
        let columns = sheet::places(self).columns;
        let tab = self.tab_mut();
        let caret = tab.doc.selection.caret;
        let (line, row, here) = tab.place(columns, caret);
        let column = tab.column.unwrap_or(here);
        let to = tab.walk(columns, (line, row), by);
        let at = if to == (line, row) {
            // Weiter geht es nicht, dann bis ganz an den Anfang oder ans Ende.
            if by < 0 { 0 } else { tab.doc.rope().len() }
        } else {
            let line = tab.line(columns, to.0);
            line.start + line.at(to.1, 2 * column)
        };
        tab.doc.go(at, extend);
        tab.column = Some(column);
        self.moved(false);
    }
    pub fn scroll(&mut self, by: isize) {
        self.page.shift = 0;
        let places = sheet::places(self);
        let last = self.last_top();
        let tab = self.tab_mut();
        tab.top = tab.walk(places.columns, tab.top, by).min(last);
        self.touch();
    }
    /// Die oberste Zeile, wenn ganz nach unten gerollt ist
    pub fn last_top(&mut self) -> (usize, usize) {
        let places = sheet::places(self);
        let tab = self.tab_mut();
        let end = tab.doc.rope().len();
        let (line, row, _) = tab.place(places.columns, end);
        tab.walk(places.columns, (line, row), 1 - places.rows as isize)
    }
    /// Die Stelle im Text unter diesem Punkt, in echten Punkten
    fn text_at(&mut self, x: i32, y: i32) -> usize {
        let places = sheet::places(self);
        let tab = self.tab_mut();
        let row = (y - places.real.top).div_euclid(places.line);
        let half = ((x - places.real.left) * 2 / places.cell).max(0) as usize + 2 * tab.side;
        let (line, row) = tab.walk(places.columns, tab.top, row as isize);
        let line = tab.line(places.columns, line);
        line.start + line.at(row, half)
    }
    pub fn select(&mut self, range: Range<usize>, middle: bool) {
        self.tab_mut().doc.select(range);
        self.tab_mut().column = None;
        self.moved(middle);
    }
    pub fn insert(&mut self, text: &str) {
        match self.focus {
            Focus::Text => self.edit(|doc| doc.insert(text)),
            _ => self.type_in(|field| field.insert(text)),
        }
    }

    // Felder -----------------------------------------------------------------------------------------------------------------------------

    pub fn field(&mut self, which: Focus) -> Option<&mut Field> {
        match which {
            Focus::Text => None,
            Focus::Find => Some(&mut self.find.find),
            Focus::With => Some(&mut self.find.with),
            Focus::Ask => self.question.as_mut()?.field.as_mut(),
        }
    }
    fn type_in(&mut self, work: impl FnOnce(&mut Field)) {
        let which = self.focus;
        self.blink = self.tick;
        if let Some(field) = self.field(which) {
            work(field);
        }
        self.find.settle();
    }
    /// Sucht neu, wenn sich Text oder Muster geändert haben. Vor jedem Zeichnen und vor allem, was Treffer braucht
    pub fn search(&mut self) {
        let tab = &self.tabs[self.active];
        self.find.run(&tab.doc, tab.version);
    }
    fn next(&mut self, back: bool) {
        self.search();
        self.find.remember();
        let selection = self.tab().doc.selection.range();
        let Some(at) = self.find.beside(&selection, back) else { return };
        let range = self.find.matches[at].whole();
        self.find.follow(at);
        self.select(range, true);
    }
    fn replace_one(&mut self) {
        self.search();
        self.find.remember();
        let selection = self.tab().doc.selection.range();
        let Some(at) = self.find.current(&selection) else { return self.next(false) };
        let new = self.find.expanded(at);
        self.edit(|doc| doc.insert(&new));
        self.next(false);
    }
    fn replace_every(&mut self) {
        self.search();
        self.find.remember();
        let changes = self.find.changes();
        let count = changes.len();
        if count > 0 {
            self.edit_all(|doc| doc.change(changes));
            self.say(&format!("{count} ersetzt"));
        }
    }
    fn open_find(&mut self, replace: bool) {
        self.find.open = true;
        self.find.replace = replace;
        let marked = self.tab().doc.selected();
        // Ein markiertes Wort will man suchen. Ein Muster, das schon dasteht, bleibt.
        if !marked.is_empty() && !marked.contains('\n') && marked.len() < 200 && !self.find.regex && !self.find.has_blocks() {
            self.find.find.set(&marked);
        }
        self.find.find.anchor = 0;
        self.find.find.caret = self.find.find.text.len();
        self.focus = Focus::Find;
        self.blink = self.tick;
        self.find.settle();
    }

    // Menüs ------------------------------------------------------------------------------------------------------------------------------

    fn items(&self, which: Which) -> Vec<Item> {
        let (tab, item) = (self.tab(), Item::new);
        let marked = !tab.doc.selection.is_empty();
        match which {
            Which::File => {
                let mut items = vec![item("Neuer Tab", "Strg+N", Act::New), item("Öffnen …", "Strg+O", Act::OpenFile), Item::line(), item("Speichern", "Strg+S", Act::Save), item("Speichern unter …", "Strg+Umschalt+S", Act::SaveAs),
                    item("Alle speichern", "", Act::SaveAll).on(self.tabs.iter().any(|tab| tab.doc.is_changed())), Item::line(), item("Drucken …", "Strg+P", Act::Print), Item::line()];
                if !self.recent.is_empty() {
                    items.push(Item::title("Zuletzt benutzt"));
                    items.extend(self.recent.iter().enumerate().map(|(i, path)| item(file_name(path), "", Act::Recent(i))));
                    items.push(Item::line());
                }
                items.extend([item("Tab schließen", "Strg+W", Act::Shut), item("Beenden", "Alt+F4", Act::Quit)]);
                items
            }
            Which::Edit => vec![item("Rückgängig", "Strg+Z", Act::Undo).on(tab.doc.can_undo()), item("Wiederholen", "Strg+Y", Act::Redo).on(tab.doc.can_redo()), Item::line(), item("Ausschneiden", "Strg+X", Act::Cut).on(marked),
                item("Kopieren", "Strg+C", Act::Copy).on(marked), item("Einfügen", "Strg+V", Act::Paste), item("Löschen", "Entf", Act::Erase).on(marked), item("Alles markieren", "Strg+A", Act::All), Item::line(), item("Suchen", "Strg+F", Act::Find),
                item("Ersetzen", "Strg+H", Act::Replace), item("Gehe zu Zeile …", "Strg+G", Act::Goto), Item::line(), item("Datum und Uhrzeit", "F5", Act::Now)],
            Which::View => {
                let mut items = vec![item("Zeilen umbrechen", "Alt+Z", Act::Wrap).check(self.wrap), item("Zeilennummern", "", Act::Numbers).check(tab.has_numbers()), item("Farben", "", Act::Colors).check(self.colors)];
                if tab.language() == Some(Language::Markdown) {
                    items.push(item("Vorschau", "Strg+Umschalt+V", Act::Preview).check(self.preview));
                }
                items.extend([Item::line(), item("Größer", "Strg++", Act::Zoom(10)), item("Kleiner", "Strg+-", Act::Zoom(-10)), item("Normale Größe", "Strg+0", Act::Zoom(0))]);
                items
            }
            Which::Context => vec![item("Ausschneiden", "Strg+X", Act::Cut).on(marked), item("Kopieren", "Strg+C", Act::Copy).on(marked), item("Einfügen", "Strg+V", Act::Paste), item("Löschen", "Entf", Act::Erase).on(marked), Item::line(),
                item("Alles markieren", "Strg+A", Act::All)],
            Which::Zoom => [75, 100, 125, 150, 200, 300].map(|zoom| item(&format!("{zoom} %"), "", Act::ZoomTo(zoom)).check(self.zoom == zoom)).into(),
            Which::Ending => [Ending::CrLf, Ending::Lf, Ending::Cr].map(|ending| item(ending.name(), "", Act::Ending(ending)).check(tab.doc.ending() == ending)).into(),
            Which::Charset => {
                let mut items = vec![Item::title("Speichern als")];
                items.extend(ENCODINGS.iter().enumerate().map(|(i, one)| item(one.name(), "", Act::Charset(i)).check(tab.doc.encoding == *one)));
                if tab.path.is_some() && !tab.doc.is_changed() {
                    items.extend([Item::line(), Item::title("Neu öffnen als")]);
                    items.extend(ENCODINGS.iter().enumerate().filter(|(_, one)| **one != tab.doc.encoding && one.mark == (one.kind != schreibwerk::encode::Charset::Utf8 && one.kind != schreibwerk::encode::Charset::Ansi)).map(|(i, one)| item(one.name(), "", Act::Reopen(i))));
                }
                items
            }
            Which::Blocks => BLOCKS.iter().enumerate().map(|(i, block)| item(block.label, block.hint, Act::Block(i))).collect(),
            Which::Templates => {
                let shown = |(find, with): &(String, String)| if with.is_empty() { find.clone() } else { format!("{find} → {with}") };
                let mut items = Vec::new();
                if !self.find.find.text.is_empty() && !self.find.regex {
                    items.extend([item("Dieses Muster merken", "", Act::Remember), Item::line()]);
                }
                for (title, list, act) in [("Gemerkt", &self.find.own, Act::Own as fn(usize) -> Act), ("Zuletzt gesucht", &self.find.past, Act::Past)] {
                    if !list.is_empty() {
                        items.push(Item::title(title));
                        items.extend(list.iter().take(5).enumerate().map(|(i, one)| item(&shown(one), "", act(i))));
                        items.push(Item::line());
                    }
                }
                items.extend(TEMPLATES.iter().enumerate().map(|(i, one)| item(one.name, "", Act::Template(i))));
                items
            }
            Which::Options => {
                let mut items = vec![item("Groß und klein beachten", "", Act::Case).check(self.find.case), item("Nur ganze Wörter", "", Act::Whole).check(self.find.whole)];
                if self.find.replace {
                    items.push(item("Groß und klein übernehmen", "", Act::KeepCase).check(self.find.keep_case));
                }
                items
            }
            Which::Chip => self.chip_items(),
        }
    }
    fn placed(&self) -> Option<muster::Placed> {
        muster::parse(&self.find.find.text).into_iter().find_map(|piece| match piece {
            muster::Piece::Block(placed) if placed.at == self.chip.1 => Some(placed),
            _ => None,
        })
    }
    fn chip_items(&self) -> Vec<Item> {
        let Some(placed) = self.placed().filter(|_| self.chip.0 == Focus::Find) else { return vec![Item::new("Entfernen", "", Act::DropChip)] };
        let mut items = Vec::new();
        if placed.id == muster::BlockId::Number {
            items.extend((0..5).map(|count| {
                let text = match count { 0 => "Beliebig viele Stellen".into(), 1 => "1 Stelle".into(), count => format!("{count} Stellen") };
                Item::new(&text, "", Act::Digits(count)).check(placed.extra == if count == 0 { String::new() } else { count.to_string() })
            }));
            items.push(Item::line());
        }
        if placed.id == muster::BlockId::OneOf {
            items.extend([Item::new("Auswahl ändern …", "", Act::Choices), Item::line()]);
        }
        if placed.number > 0 {
            items.push(Item::new("Darf fehlen", "", Act::Optional).check(placed.optional));
        }
        items.push(Item::new("Entfernen", "", Act::DropChip));
        items
    }
    fn open_menu(&mut self, which: Which, from: Rect) {
        self.menu = Some(Menu { which, from, items: self.items(which), hot: None });
    }
    /// Der nächste Eintrag, den man wählen kann
    fn step_menu(&mut self, back: bool) {
        let Some(menu) = &mut self.menu else { return };
        let count = menu.items.len();
        let mut at = menu.hot.unwrap_or(if back { 0 } else { count - 1 });
        for _ in 0..count {
            at = if back { (at + count - 1) % count } else { (at + 1) % count };
            if menu.items[at].on && menu.items[at].act.is_some() {
                menu.hot = Some(at);
                return;
            }
        }
    }
    pub fn area_of(&self, act: Act) -> Option<Rect> {
        self.hits.iter().rev().find(|hit| hit.1 == act).map(|hit| hit.0)
    }

    // Was etwas bewirkt ------------------------------------------------------------------------------------------------------------------

    pub fn act(&mut self, act: Act) {
        let from = self.area_of(act).unwrap_or_default();
        // Ein Menü geht mit jeder Auswahl zu. Derselbe Knopf schließt es nur.
        let menu = self.menu.take();
        match act {
            Act::Menu(which) => if menu.is_none_or(|menu| menu.which != which) {
                self.open_menu(which, from);
            },
            Act::Item(at) => if let Some(act) = menu.and_then(|menu| menu.items.into_iter().nth(at)).filter(|item| item.on).and_then(|item| item.act) {
                self.act(act);
            },
            Act::Minimize | Act::Maximize | Act::Text | Act::Bar | Act::Page | Act::Card | Act::Shade => {}
            Act::Close | Act::Quit => self.jobs.push(Job::Quit),
            Act::Tab(at) => self.turn(at),
            Act::CloseTab(at) => self.shut(at),
            Act::Shut => self.shut(self.active),
            Act::New => {
                self.add(None, Document::default());
                self.turn(self.tabs.len() - 1);
            }
            Act::OpenFile => self.jobs.push(Job::Open),
            Act::Recent(at) => if let Some(path) = self.recent.get(at) {
                self.jobs.push(Job::OpenPath(path.clone()));
            },
            Act::Save => self.save(self.active, false),
            Act::SaveAs => self.save(self.active, true),
            Act::SaveAll => for at in 0..self.tabs.len() {
                if self.tabs[at].doc.is_changed() {
                    self.save(at, false);
                }
            },
            Act::Print => {
                let tab = self.tab();
                self.jobs.push(Job::Print(tab.name.clone(), tab.doc.rope().slice(0..tab.doc.rope().len())));
            }
            Act::Undo => self.edit_all(|doc| _ = doc.undo()),
            Act::Redo => self.edit_all(|doc| _ = doc.redo()),
            Act::Cut | Act::Copy => {
                let which = self.focus;
                let text = match self.field(which) {
                    Some(field) => field.text[field.selected()].to_string(),
                    None => self.tab().doc.selected(),
                };
                if !text.is_empty() {
                    self.jobs.push(Job::Copy(text));
                    if act == Act::Cut {
                        self.insert("");
                    }
                }
            }
            Act::Paste => self.jobs.push(Job::Paste),
            Act::Erase => self.insert(""),
            Act::All => match self.focus {
                Focus::Text => {
                    let end = self.tab().doc.rope().len();
                    self.tab_mut().doc.select(0..end);
                }
                _ => self.type_in(|field| (field.anchor, field.caret) = (0, field.text.len())),
            },
            Act::Find => self.open_find(false),
            Act::Replace => self.open_find(true),
            Act::Goto => {
                let (lines, here) = (self.tab().doc.rope().lines(), self.tab().doc.rope().line_at(self.tab().doc.selection.caret) + 1);
                self.ask(Ask::Goto, "Gehe zu Zeile", &format!("1 bis {lines}"), Some(&here.to_string()), &["Los", "Abbrechen"]);
            }
            Act::Now => self.jobs.push(Job::Now),
            Act::Wrap => {
                self.wrap = !self.wrap;
                self.tab_mut().top.1 = 0;
                self.moved(false);
                self.touch();
            }
            Act::Numbers => {
                let on = self.tab().has_numbers();
                self.tab_mut().numbers = Some(!on);
                self.touch();
            }
            Act::Colors => {
                self.colors = !self.colors;
                self.touch();
            }
            Act::Preview => {
                self.preview = !self.preview;
                self.touch();
            }
            Act::Zoom(by) => self.act(Act::ZoomTo(if by == 0 { 100 } else { self.zoom + by })),
            Act::ZoomTo(zoom) => {
                self.zoom = zoom.clamp(ZOOM.0, ZOOM.1);
                self.tab_mut().top.1 = 0;
                self.touch();
            }
            Act::Ending(ending) => self.edit_all(|doc| doc.set_ending(ending)),
            Act::Charset(at) => {
                self.tab_mut().doc.set_encoding(ENCODINGS[at]);
                self.tab_mut().kept = 0;
                self.touch();
            }
            // Noch einmal aus der Datei: Was sich vorher nicht lesen ließ, steht nur dort.
            Act::Reopen(at) => if let Some(path) = self.tab().path.clone() {
                self.tab_mut().reopen = Some(at);
                self.jobs.push(Job::Load(self.tab().id, path));
            },
            Act::Mode(replace) => self.find.replace = replace,
            Act::Way(regex) => if let Err(text) = self.find.turn(regex) {
                self.find.note = Some(text);
            },
            Act::Hide => {
                self.find.open = false;
                self.focus = Focus::Text;
                self.moved(false);
            }
            Act::Field(which) => self.focus = which,
            Act::Chip(which, at) => {
                self.focus = which;
                let Some(atom) = self.field(which).and_then(|field| field.atoms().into_iter().filter(|atom| atom.chip.is_some()).nth(at)) else { return };
                self.chip = (which, atom.at);
                self.open_menu(Which::Chip, from);
            }
            Act::Block(at) => {
                let one = BLOCKS[at].id == muster::BlockId::OneOf;
                self.focus = Focus::Find;
                self.type_in(|field| field.insert(&muster::write(BLOCKS[at].id, false, "")));
                if one {
                    // Ohne Auswahl findet diese Marke nichts, darum wird gleich danach gefragt.
                    let end = self.find.find.caret;
                    self.chip = (Focus::Find, end - muster::write(BLOCKS[at].id, false, "").len()..end);
                    self.act(Act::Choices);
                }
            }
            Act::Template(at) => self.find.load(TEMPLATES[at].find, TEMPLATES[at].replace),
            Act::Own(at) | Act::Past(at) => {
                let list = if matches!(act, Act::Own(_)) { &self.find.own } else { &self.find.past };
                if let Some((find, with)) = list.get(at).cloned() {
                    self.find.load(&find, &with);
                }
            }
            Act::Remember => {
                let one = (self.find.find.text.clone(), self.find.with.text.clone());
                self.find.own.retain(|other| *other != one);
                self.find.own.insert(0, one);
                self.touch();
            }
            Act::Example => {
                let marked = self.tab().doc.selected();
                match marked.lines().next().filter(|line| !line.is_empty()) {
                    Some(line) => {
                        let find = muster::from_example(line);
                        self.find.load(&find, &muster::same(&find));
                    }
                    None => self.find.note = Some("Markiere zuerst ein Beispiel im Text.".into()),
                }
            }
            Act::Number(which) => {
                self.focus = Focus::With;
                let text = if which == 0 { "{Nr}".into() } else { format!("{{{which}}}") };
                self.type_in(|field| field.insert(&text));
            }
            Act::Toggle(at) => self.find.toggle(at),
            Act::Match(at) => if let Some(range) = self.find.matches.get(at).map(|one| one.whole()) {
                self.select(range, true);
            },
            Act::Next(back) => self.next(back),
            Act::One => self.replace_one(),
            Act::Every => self.replace_every(),
            Act::Case => self.find.case = !self.find.case,
            Act::Whole => self.find.whole = !self.find.whole,
            Act::KeepCase => self.find.keep_case = !self.find.keep_case,
            Act::Digits(_) | Act::Optional => if let Some(mut placed) = self.placed() {
                match act {
                    Act::Digits(0) => placed.extra.clear(),
                    Act::Digits(count) => placed.extra = count.to_string(),
                    _ => placed.optional = !placed.optional,
                }
                let new = muster::write(placed.id, placed.optional, &placed.extra);
                self.find.find.swap(placed.at, &new);
                self.find.settle();
            },
            Act::Choices => if let Some(placed) = self.placed() {
                let list = muster::choices(&placed.extra).join(", ");
                self.ask(Ask::Choices, "Eins von", "Trenne die Möglichkeiten mit einem Komma, zum Beispiel ERROR, FATAL.", Some(&list), &["Übernehmen", "Abbrechen"]);
            },
            Act::DropChip => {
                let (which, at) = self.chip.clone();
                if let Some(field) = self.field(which).filter(|field| field.text.is_char_boundary(at.end)) {
                    field.swap(at, "");
                }
                self.find.settle();
            }
            Act::Answer(at) => self.answer(at),
            Act::More => if let Some(question) = &mut self.question {
                question.open = !question.open;
            },
            Act::Link(at) => if let Some(link) = self.page.links.get(at) {
                self.jobs.push(Job::Link(link.clone()));
            },
            Act::Check(line) => self.tick_box(line),
        }
    }
    /// Der Haken in der Vorschau steht im Text als `[x]`.
    fn tick_box(&mut self, line: usize) {
        let rope = self.tab().doc.rope();
        let range = rope.line(line.min(rope.lines() - 1));
        let text = rope.slice(range.clone());
        let Some(at) = ["[ ]", "[x]", "[X]"].iter().filter_map(|sign| text.find(sign)).min() else { return };
        let new = if text[at..].starts_with("[ ]") { "x" } else { " " };
        let at = range.start + at + 1;
        self.edit_all(|doc| doc.change(vec![(at..at + 1, new.into())]));
    }
    fn answer(&mut self, at: usize) {
        let Some(question) = self.question.take() else { return };
        if self.focus == Focus::Ask {
            self.focus = if question.ask == Ask::Choices { Focus::Find } else { Focus::Text };
        }
        let text = question.field.map(|field| field.text).unwrap_or_default();
        match (question.ask, at) {
            (Ask::Save(id), 0) => if let Some(at) = self.find_tab(id) {
                self.closing = Some(id);
                self.save(at, false);
            },
            (Ask::Save(id), 1) => if let Some(at) = self.find_tab(id) {
                self.close(at);
            },
            (Ask::Goto, 0) => if let Ok(line) = text.trim().parse::<usize>() {
                let rope = self.tab().doc.rope();
                let start = rope.line_start(line.clamp(1, rope.lines()) - 1);
                self.select(start..start, true);
            },
            (Ask::Choices, 0) => {
                let at = self.chip.1.clone();
                if let Some(placed) = self.placed() {
                    let list: Vec<&str> = text.split([',', '|']).map(str::trim).filter(|one| !one.is_empty()).collect();
                    self.find.find.swap(at, &muster::write(placed.id, placed.optional, &list.join("|")));
                    self.find.settle();
                }
            }
            (Ask::Unknown(id), 0) => if let Some(at) = self.find_tab(id) {
                self.tabs[at].doc.set_encoding(schreibwerk::encode::UTF8);
                self.save(at, false);
            },
            (Ask::Unknown(_), _) => self.closing = None,
            (Ask::Changed(id), 1) => if let Some(path) = self.find_tab(id).and_then(|at| self.tabs[at].path.clone()) {
                self.jobs.push(Job::Load(id, path));
            },
            _ => {}
        }
    }

    // Tasten -----------------------------------------------------------------------------------------------------------------------------

    pub fn letter(&mut self, c: char) {
        if self.menu.is_none() && (self.question.is_none() || self.focus == Focus::Ask) {
            self.insert(c.encode_utf8(&mut [0; 4]));
        }
    }
    /// `false`, wenn die Taste hier nichts bedeutet
    pub fn key(&mut self, code: u32, ctrl: bool, shift: bool, alt: bool) -> bool {
        if self.menu.is_some() {
            match code {
                27 => self.menu = None,
                38 => self.step_menu(true),
                40 => self.step_menu(false),
                13 | 32 => if let Some(at) = self.menu.as_ref().and_then(|menu| menu.hot) {
                    self.act(Act::Item(at));
                },
                37 | 39 => {
                    const BAR: [Which; 3] = [Which::File, Which::Edit, Which::View];
                    let which = self.menu.as_ref().map(|menu| menu.which);
                    if let Some(at) = BAR.iter().position(|one| Some(*one) == which) {
                        self.act(Act::Menu(BAR[(at + if code == 37 { 2 } else { 1 }) % 3]));
                        self.step_menu(false);
                    }
                }
                _ => return false,
            }
            return true;
        }
        if self.question.is_some() {
            let last = self.question.as_ref().map_or(0, |question| question.answers.len() - 1);
            match code {
                13 => self.answer(0),
                27 => self.answer(last),
                _ => return self.focus == Focus::Ask && self.field_key(code, ctrl, shift),
            }
            return true;
        }
        let act = match (code, ctrl, shift, alt) {
            (0x4e | 0x54, true, false, false) => Act::New,
            (0x4f, true, false, false) => Act::OpenFile,
            (0x53, true, false, false) => Act::Save,
            (0x53, true, true, false) => Act::SaveAs,
            (0x50, true, false, false) => Act::Print,
            (0x57 | 0x73, true, false, false) => Act::Shut,
            (0x46, true, false, false) => Act::Find,
            (0x48, true, false, false) => Act::Replace,
            (0x47, true, false, false) => Act::Goto,
            (0x56, true, true, false) => Act::Preview,
            (0x5a, false, false, true) => Act::Wrap,
            (0x72, false, _, false) if !self.find.find.text.is_empty() => Act::Next(shift),
            (0x74, false, false, false) => Act::Now,
            (0x79, false, false, false) => Act::Menu(Which::File),
            (0xbb | 0x6b, true, _, false) => Act::Zoom(10),
            (0xbd | 0x6d, true, _, false) => Act::Zoom(-10),
            (0x30 | 0x60, true, false, false) => Act::Zoom(0),
            (0x58, true, false, false) | (46, false, true, false) => Act::Cut,
            (0x43, true, false, false) | (45, true, false, false) => Act::Copy,
            (0x56, true, false, false) | (45, false, true, false) => Act::Paste,
            (0x41, true, false, false) => Act::All,
            // Strg+Tab
            (9, true, _, false) => Act::Tab((self.active + if shift { self.tabs.len() - 1 } else { 1 }) % self.tabs.len()),
            (0x5a, true, false, false) if self.focus == Focus::Text => Act::Undo,
            (0x59, true, false, false) | (0x5a, true, true, false) if self.focus == Focus::Text => Act::Redo,
            (27, false, false, false) if self.find.open => Act::Hide,
            // Mit AltGr sind es Zeichen wie { und @.
            _ if self.focus != Focus::Text => return !alt && self.field_key(code, ctrl, shift),
            _ => return !alt && self.text_key(code, ctrl, shift),
        };
        self.act(act);
        true
    }
    fn field_key(&mut self, code: u32, ctrl: bool, shift: bool) -> bool {
        let which = self.focus;
        match code {
            13 if which == Focus::Find => self.next(shift),
            13 if which == Focus::With => self.replace_one(),
            9 if which != Focus::Ask => self.focus = if which == Focus::Find && self.find.replace { Focus::With } else { Focus::Find },
            0x41 if ctrl => self.act(Act::All),
            0x43 if ctrl => self.act(Act::Copy),
            0x56 if ctrl => self.act(Act::Paste),
            0x58 if ctrl => self.act(Act::Cut),
            37 | 39 => self.type_in(|field| {
                let to = if field.selected().is_empty() || shift { field.step(code == 39, ctrl) } else if code == 37 { field.selected().start } else { field.selected().end };
                field.go(to, shift);
            }),
            36 => self.type_in(|field| field.go(0, shift)),
            35 => self.type_in(|field| field.go(field.text.len(), shift)),
            8 => self.type_in(|field| field.erase(false, ctrl)),
            46 => self.type_in(|field| field.erase(true, ctrl)),
            _ => return false,
        }
        true
    }
    fn text_key(&mut self, code: u32, ctrl: bool, shift: bool) -> bool {
        let places = sheet::places(self);
        let (rows, columns) = (places.rows as isize, places.columns);
        let tab = self.tab_mut();
        let (caret, end) = (tab.doc.selection.caret, tab.doc.rope().len());
        let marked = tab.doc.selection.range();
        match code {
            37 | 39 => {
                let (rope, forward) = (tab.doc.rope(), code == 39);
                let to = match (forward, ctrl) {
                    _ if !marked.is_empty() && !shift && !ctrl => if forward { marked.end } else { marked.start },
                    (true, true) => moves::next_word(rope, caret),
                    (false, true) => moves::word_before(rope, caret),
                    (true, false) => moves::next(rope, caret),
                    (false, false) => moves::before(rope, caret),
                };
                self.go(to, shift);
            }
            38 | 40 if ctrl => self.scroll(if code == 38 { -1 } else { 1 }),
            38 => self.go_rows(-1, shift),
            40 => self.go_rows(1, shift),
            33 | 34 => {
                let by = if code == 33 { 1 - rows } else { rows - 1 };
                self.scroll(by);
                self.go_rows(by, shift);
            }
            36 if ctrl => self.go(0, shift),
            35 if ctrl => self.go(end, shift),
            36 | 35 => {
                let (line, row, _) = tab.place(columns, caret);
                let line = tab.line(columns, line);
                let (from, to) = line.row(row);
                let to = if code == 35 {
                    line.at(row, usize::MAX / 4).max(from).min(to)
                } else {
                    // Zuerst vor den Text, dann ganz an den Rand
                    let text = from + line.text[from..to].len() - line.text[from..to].trim_start().len();
                    if caret - line.start == text || row > 0 { from } else { text }
                };
                self.go(line.start + to, shift);
            }
            8 | 46 => {
                let rope = tab.doc.rope();
                let to = match (code, ctrl) {
                    (8, true) => moves::word_before(rope, caret),
                    (8, false) => moves::before(rope, caret),
                    (_, true) => moves::next_word(rope, caret),
                    _ => moves::next(rope, caret),
                };
                self.edit(|doc| doc.erase(to));
            }
            13 => self.edit(Document::insert_break),
            9 => self.edit_all(|doc| if !doc.indent(shift) && !shift {
                doc.insert("\t");
            }),
            _ => return false,
        }
        true
    }

    // Maus -------------------------------------------------------------------------------------------------------------------------------

    /// Was an dieser Stelle liegt, in echten Punkten
    pub fn at(&self, x: i32, y: i32) -> Option<Act> {
        let (x, y) = (self.scale.from(x), self.scale.from(y));
        self.hits.iter().rev().find(|hit| hit.0.contains(x, y)).map(|hit| hit.1)
    }
    /// Welcher Mauszeiger passt: Schreibmarke, Hand oder keiner davon
    pub fn pointer(&self, x: i32, y: i32) -> Option<bool> {
        match self.at(x, y) {
            Some(Act::Text | Act::Field(_)) => Some(false),
            Some(Act::Link(_)) => Some(true),
            _ => None,
        }
    }
    /// Wohin in einem Feld gezeigt wird
    fn field_at(&mut self, which: Focus, x: i32, y: i32) -> Option<usize> {
        let (x, y) = (self.scale.from(x), self.scale.from(y));
        sheet::field_at(self, which, x, y)
    }
    pub fn press(&mut self, x: i32, y: i32, shift: bool) {
        let act = self.at(x, y);
        self.mouse = (x, y);
        self.down = act;
        let near = (self.clicks.1 .0 - x).abs() < 6 && (self.clicks.1 .1 - y).abs() < 6 && self.tick < self.clicks.0 + 500;
        self.clicks = (self.tick, (x, y), if near { self.clicks.2 % 3 + 1 } else { 1 });
        if self.menu.is_some() && !matches!(act, Some(Act::Item(_) | Act::Menu(_))) {
            self.menu = None;
            self.down = None;
            return;
        }
        match act {
            Some(Act::Text) => {
                self.focus = Focus::Text;
                let at = self.text_at(x, y);
                let doc = &mut self.tab_mut().doc;
                if shift {
                    let anchor = doc.selection.anchor;
                    self.go(at, true);
                    self.drag = Some(Drag::Text(anchor..anchor, 1));
                    return;
                }
                let kind = self.clicks.2;
                let range = self.unit(at, kind);
                self.select(range.clone(), false);
                self.drag = Some(Drag::Text(range, kind));
            }
            Some(Act::Bar) => {
                let (place, thumb) = sheet::bar(self).unwrap_or_default();
                let y = self.scale.from(y);
                let hold = if thumb.contains(place.left, y) { y - thumb.top } else { thumb.height() / 2 };
                self.drag = Some(Drag::Bar(hold));
                self.hover(x, self.scale.to(y));
            }
            Some(Act::Field(which)) => {
                self.focus = which;
                if let Some(at) = self.field_at(which, x, y) {
                    let all = self.clicks.2 > 1;
                    self.type_in(|field| if all { (field.anchor, field.caret) = (0, field.text.len()) } else { field.go(at, shift) });
                    self.drag = Some(Drag::Field(which)).filter(|_| !all);
                }
            }
            Some(Act::Tab(at)) => {
                self.turn(at);
                self.drag = Some(Drag::Tab(self.tab().id, (self.scale.from(x), self.scale.from(y)), false));
            }
            _ => {}
        }
    }
    /// Das Zeichen, das Wort oder die Zeile an dieser Stelle
    fn unit(&self, at: usize, kind: u8) -> Range<usize> {
        let rope = self.tab().doc.rope();
        match kind {
            1 => at..at,
            2 => moves::word(rope, at),
            _ => {
                let line = rope.line_at(at);
                rope.line_start(line)..if line + 1 < rope.lines() { rope.line_start(line + 1) } else { rope.len() }
            }
        }
    }
    /// `true`, wenn neu gezeichnet werden muss
    pub fn hover(&mut self, x: i32, y: i32) -> bool {
        self.mouse = (x, y);
        match &mut self.drag {
            Some(Drag::Text(first, kind)) => {
                let (first, kind) = (first.clone(), *kind);
                let places = sheet::places(self);
                // Außerhalb rollt der Text, je weiter weg, desto schneller.
                let beyond = if y < places.real.top { y - places.real.top - places.line } else { (y - places.real.bottom).max(0) };
                if beyond != 0 {
                    self.scroll((beyond / places.line) as isize + if beyond > 0 { 1 } else { 0 });
                }
                let at = self.text_at(x, y.clamp(places.real.top, places.real.bottom - 1));
                let here = self.unit(at, kind);
                self.tab_mut().doc.select(if here.start < first.start { first.end..here.start } else { first.start..here.end.max(first.end) });
                self.blink = self.tick;
                return true;
            }
            Some(Drag::Bar(hold)) => {
                let top = self.scale.from(y) - *hold;
                let to = sheet::bar_top(self, top);
                self.tab_mut().top = to;
                return true;
            }
            Some(Drag::Field(which)) => {
                let which = *which;
                if let Some(at) = self.field_at(which, x, y) {
                    self.type_in(|field| field.go(at, true));
                }
                return true;
            }
            Some(Drag::Tab(id, start, moves)) => {
                let (id, start, to) = (*id, *start, (self.scale.from(x), self.scale.from(y)));
                if !*moves && (to.0 - start.0).abs().max((to.1 - start.1).abs()) < SURE {
                    return false;
                }
                *moves = true;
                let Some(from) = self.find_tab(id) else { return false };
                let (places, view) = view::strip(self);
                let to = self.shift.drag(&places, view::GAP, from, start.0, to, (view.left + 4, view.right), sheet::BAR, self.tick);
                if from != to {
                    let tab = self.tabs.remove(from);
                    self.tabs.insert(to, tab);
                    self.active = to;
                    self.touch();
                }
                return true;
            }
            None => {}
        }
        let hot = self.at(x, y);
        if let Some(menu) = &mut self.menu {
            match hot {
                Some(Act::Item(at)) => menu.hot = Some(at),
                // Ist ein Menü der Leiste offen, geht das nächste schon beim Zeigen auf.
                Some(Act::Menu(which @ (Which::File | Which::Edit | Which::View))) if which != menu.which && matches!(menu.which, Which::File | Which::Edit | Which::View) => self.act(Act::Menu(which)),
                _ => {}
            }
        }
        core::mem::replace(&mut self.hot, hot) != hot
    }
    pub fn leave(&mut self) {
        if self.drag.is_none() {
            self.hot = None;
        }
    }
    /// Der gezogene Tab ist losgelassen: Er gleitet auf seinen Platz oder bekommt sein eigenes Fenster.
    fn settle(&mut self, id: u32) {
        let Some(at) = self.find_tab(id) else { return self.shift.stop() };
        if self.shift.is_out(at) {
            self.shift.taken();
            let tab = self.tabs.remove(at);
            self.active = at.min(self.tabs.len() - 1);
            self.pulled = Some(tab);
            self.focus = Focus::Text;
            self.touch();
        } else if self.shift.held().is_some() {
            let usual = view::strip(self).0[at].0;
            self.shift.release(usual, self.tick);
        }
    }
    /// Der Name des Tabs, der gerade außerhalb der Leiste am Zeiger hängt
    pub fn loose(&self) -> Option<&str> {
        self.shift.held().filter(|_| self.shift.pulled()).and_then(|at| self.tabs.get(at)).map(|tab| tab.name.as_str())
    }
    /// Ein neues Fenster mit nur diesem Tab, sonst eingestellt wie dieses
    pub fn beside(&self, mut tab: Tab) -> State {
        let mut new = State::new();
        tab.kept = 0;
        (new.versions, new.ids) = (self.versions, tab.id);
        (new.wrap, new.colors, new.preview, new.zoom) = (self.wrap, self.colors, self.preview, self.zoom);
        (new.recent, new.find.own, new.find.past) = (self.recent.clone(), self.find.own.clone(), self.find.past.clone());
        new.tabs = vec![tab];
        new.touch();
        new
    }
    /// Nimmt die Tabs eines anderen Fensters dazu, das gerade zugeht.
    pub fn adopt(&mut self, tabs: Vec<Tab>) {
        for mut tab in tabs {
            self.ids += 1;
            (tab.id, tab.version, tab.kept, tab.lines, tab.opens, tab.words) = (self.ids, self.version(), 0, Lines::default(), vec![colors::START], (0, 0));
            self.tabs.push(tab);
        }
        self.touch();
    }
    /// Gibt die Tabs heraus, die noch nirgends gespeichert sind.
    pub fn unsaved_tabs(&mut self) -> Vec<Tab> {
        core::mem::take(&mut self.tabs).into_iter().filter(|tab| tab.doc.is_changed() && !(tab.path.is_none() && tab.doc.rope().is_empty())).collect()
    }
    pub fn release(&mut self, x: i32, y: i32) {
        let dragged = match self.drag.take() {
            Some(Drag::Tab(id, ..)) => {
                self.settle(id);
                true
            }
            other => other.is_some(),
        };
        let down = self.down.take();
        if !dragged && down.is_some() && self.at(x, y) == down {
            if let Some(act) = down {
                self.act(act);
            }
        }
    }
    /// Rechte Taste. Außerhalb der Markierung setzt sie erst die Schreibstelle.
    pub fn context(&mut self, x: i32, y: i32) {
        self.menu = None;
        match self.at(x, y) {
            Some(Act::Text) => {
                self.focus = Focus::Text;
                let at = self.text_at(x, y);
                if !self.tab().doc.selection.range().contains(&at) {
                    self.go(at, false);
                }
            }
            Some(Act::Field(which)) => self.focus = which,
            _ => return,
        }
        let mut items = self.items(Which::Context);
        let which = self.focus;
        if let Some(field) = self.field(which) {
            let marked = !field.selected().is_empty();
            items.iter_mut().filter(|item| matches!(item.act, Some(Act::Cut | Act::Copy | Act::Erase))).for_each(|item| item.on = marked);
        }
        let from = Rect::sized(self.scale.from(x), self.scale.from(y), 0, 0);
        self.menu = Some(Menu { which: Which::Context, from, items, hot: None });
    }
    /// Mittlere Taste auf einem Tab schließt ihn.
    pub fn middle(&mut self, x: i32, y: i32) {
        if let Some(Act::Tab(at) | Act::CloseTab(at)) = self.at(x, y) {
            self.shut(at);
        }
    }
    pub fn wheel(&mut self, delta: i32, x: i32, y: i32, ctrl: bool, shift: bool) {
        let here = self.at(x, y);
        if self.menu.is_some() || self.question.is_some() {
            return;
        }
        let steps = (-delta * 3 / 120) as isize;
        if ctrl {
            self.act(Act::Zoom(if delta > 0 { 10 } else { -10 }));
        } else if matches!(here, Some(Act::Card | Act::Toggle(_) | Act::Match(_))) {
            self.find.roll(steps.signum());
        } else if matches!(here, Some(Act::Page | Act::Link(_) | Act::Check(_))) {
            self.page.shift += steps as i32 * 24;
        } else if shift && !self.wrap {
            let tab = self.tab_mut();
            tab.side = tab.side.saturating_add_signed(steps * 2);
        } else {
            self.scroll(steps);
        }
    }

    // Zeit -------------------------------------------------------------------------------------------------------------------------------

    pub fn set_time(&mut self, tick: u64) {
        self.tick = tick;
        self.shift.step(tick, self.calm);
        if self.notice.as_ref().is_some_and(|notice| tick > notice.1 + 2600) {
            self.notice = None;
        }
        if self.touched.is_some_and(|since| tick > since + 1000) {
            self.touched = None;
            self.jobs.push(Job::Keep);
        }
        if matches!(self.drag, Some(Drag::Text(..))) {
            let (x, y) = self.mouse;
            self.hover(x, y);
        }
    }
    /// In so vielen Millisekunden gibt es wieder etwas zu tun.
    pub fn next_tick(&self) -> u32 {
        if self.shift.runs() { 16 } else if matches!(self.drag, Some(Drag::Text(..))) { 40 } else { 530 - (self.tick.saturating_sub(self.blink) % 530) as u32 }
    }
    pub fn is_lit(&self) -> bool {
        self.front && self.tick.saturating_sub(self.blink) / 530 % 2 == 0
    }
}
pub fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}
/// Die Stelle, oder die davor, wenn sie mitten in einem Zeichen liegt
fn whole(doc: &Document, at: usize) -> usize {
    let line = doc.rope().line_start(doc.rope().line_at(at));
    let text = doc.rope().slice(line..doc.rope().line(doc.rope().line_at(at)).end.max(line));
    let mut inside = (at - line).min(text.len());
    while !text.is_char_boundary(inside) {
        inside -= 1;
    }
    line + inside
}
fn escape(text: &str) -> String {
    text.replace('\\', "\\\\").replace('\t', "\\t").replace('\n', "\\n").replace('\r', "\\r")
}
fn unescape(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        out.push(match c {
            '\\' => match chars.next() {
                Some('t') => '\t',
                Some('n') => '\n',
                Some('r') => '\r',
                Some(c) => c,
                None => '\\',
            },
            c => c,
        });
    }
    out
}
/// Größe der Schrift in echten Punkten, Breite eines Felds und Höhe einer Zeile
pub fn metrics(scale: Scale, zoom: i32) -> (i32, i32, i32) {
    let size = scale.size(16 * zoom / 100).max(6);
    (size, CONSOLE.advance('x', size).max(1), size * 163 / 100)
}
