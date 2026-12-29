// SPDX-License-Identifier: GPL-2.0-or-later
//! Startknopf und Startmenü: Angeheftetes, zuletzt Benutztes, Kategorien und die Suche. Beim Suchen steht rechts daneben eine Vorschau.
//!
//! Hier wird nur gezeigt und gewählt. Programme suchen und starten macht ein eigener Thread (`shell::serve`), Dateien sucht ein
//! zweiter (`shell::search`), und was in der Vorschau steht, holt ein dritter (`shell::sight`), sonst stünde der Bildaufbau still, solange der Datenträger arbeitet.
use super::{field::{Clip, Did, Place, Typed}, *};
use crate::power::Kind;
use alloc::{boxed::Box, format, sync::Arc};
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering::Relaxed};
use grafik::{sign::{self, Stroke}, NORMAL};
use nt::option::{BAR_BOTTOM, BAR_MIDDLE, BAR_ORDER, BAR_TOP, BAR_TWELVE};

pub mod groups;
pub mod memory;
pub mod sight;
#[cfg(feature = "selftest")]
pub mod test;
mod view;
use groups::Group;
use memory::Memory;
use sight::{Facts, Sight};

/// Maße aus dem Entwurf: das ganze Menü, sein Rand, das Feld oben und der Fuß
const SIZE: (i32, i32) = (533, 640);
/// Beim Suchen: das ganze Menü, die Treffer darin und wie schmal beides höchstens wird
const BROAD: (i32, i32) = (850, 430);
const LEAST: (i32, i32) = (340, 280);
const PAD: i32 = 20;
const TOP: i32 = 18;
const SEARCH: i32 = 38;
const HEAD: i32 = TOP + SEARCH;
const FOOT: i32 = 52;
/// Rundung ohne Glas
pub const ROUND: i32 = 18;
/// Überschrift eines Abschnitts mit dem Platz darüber und darunter
const TITLE: (i32, i32, i32) = (18, 20, 8);
/// Platz für „Nichts gefunden“
const NONE: i32 = 34;
/// Angeheftetes: Symbol, Abstand zum Namen, dessen Zeile und Abstand zur nächsten Reihe
const LARGE: i32 = 40;
const BELOW: i32 = 7;
const NAME: i32 = 20;
const NEXT: i32 = 14;
const ACROSS: i32 = 5;
/// Zeilen ragen links und rechts über den Rand hinaus, damit ihr Symbol darunter steht.
const ROW: i32 = 46;
const OUT: i32 = 10;
const SMALL: i32 = 30;
/// Kacheln der Kategorien mit bis zu vier kleinen Symbolen
const TILE: i32 = 56;
const GAP: i32 = 8;
const MINI: i32 = 16;
/// Seiten der Symbole in `Entry`
pub const SIDES: [i32; 3] = [LARGE, SMALL, MINI];
/// Knöpfe unten, Abstand von einem zum nächsten
const BUTTON: i32 = 36;
const STEP: i32 = 38;
/// So viele zuletzt benutzte stehen da.
const RECENT: usize = 2;
/// So viele Einstellungen stehen höchstens da, sonst käme man nicht bis zu den Dateien.
const TOPICS: usize = 4;
/// So kurzer Text steht irgendwo in fast jedem Namen. Einstellungen müssen dann so anfangen.
const SHORT: usize = 3;
/// Wer weniger weit gefahren ist, hat noch keine Richtung, und wer weiter gesprungen ist, meint keine.
const AIMS: core::ops::Range<i32> = 4..64;

/// Was `wish` annimmt
const WISHES: [Kind; 3] = [Kind::Restart, Kind::Off, Kind::SignOut];
/// Ganz unten: wer angemeldet ist, und rechts die Knöpfe. Ihre Nummern folgen auf die von allem darüber.
#[derive(Clone, Copy, PartialEq)]
enum Foot {
    Account,
    Lock,
    Power,
}
const FEET: [(&str, &[Stroke], Foot); 3] = [("Konto", &[], Foot::Account), ("Sperren", sign::LOCK, Foot::Lock), ("Ausschalten", sign::POWER, Foot::Power)];

/// Symbol in den Größen aus `SIDES`, jede leer, wenn das Programm keines hat
pub type Icons = [Arc<[u32]>; 3];
/// Ein Programm mit dem Pfad, unter dem es startet. Bei der Konsole ist er leer.
#[derive(Clone)]
pub struct Entry {
    pub name: String,
    /// Name der Datei ohne Endung, auch danach kann man suchen
    pub file: String,
    pub path: String,
    /// Was es ist, vielleicht leer
    pub about: String,
    /// Kategorie, solange der Benutzer keine andere wählt
    pub group: Group,
    /// Hilft nur einem anderen Programm. Steht nicht in den Listen, und die Suche nennt es nur, wenn sonst nichts passt.
    pub helper: bool,
    pub icons: Icons,
}
/// Bis zum nächsten Öffnen gewählte Programme
static CHOSEN: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());
pub static WANTED: Event = Event::new(false);

/// Was im Menü der Leiste umgestellt wurde, soll auch nach dem nächsten Anmelden gelten.
static REMEMBER: AtomicBool = AtomicBool::new(false);
pub fn remember() {
    REMEMBER.store(true, Relaxed);
    WANTED.signal();
}
pub fn remembers() -> bool {
    REMEMBER.swap(false, Relaxed)
}
pub fn next_chosen() -> Option<String> {
    CHOSEN.lock().pop_front()
}
pub const SETTINGS: &str = r"C:\Programme\Einstellungen.exe";
pub const MONITOR: &str = r"C:\Programme\Systemmonitor.exe";
pub const FILES: &str = r"C:\Programme\Dateien.exe";
/// Öffnet dieses Programm, was der Benutzer anklickt? `oeffnen.exe` nicht, es startet auch, was beim Anmelden mitstartet.
pub fn is_opener(path: &[u16]) -> bool {
    FILES.len() == path.len() && FILES.bytes().zip(path).all(|(a, &b)| u8::try_from(b).is_ok_and(|b| b.eq_ignore_ascii_case(&a)))
}
/// Steht für den Papierkorb, den zeigt auch `FILES`.
pub const BIN: &str = "Papierkorb";
/// Startet ein Programm oder öffnet eine Adresse.
pub fn choose_path(path: String) {
    let mut chosen = CHOSEN.lock();
    // Mehr will niemand auf einmal, dann hängt der Datenträger.
    if chosen.len() < 8 {
        // Bei allem anderen weiß erst `oeffnen.exe`, welches Programm es wird.
        let program = if path == BIN { Some(FILES) } else { Some(path.as_str()).filter(|path| path.to_ascii_lowercase().ends_with(".exe")) };
        launch::choose(program);
        chosen.push_back(path);
    }
    drop(chosen);
    WANTED.signal();
}
/// Gewählter Knopf aus `WISHES`, von 1 an
static WISH: AtomicU8 = AtomicU8::new(0);
/// Neustart (0), Ausschalten (1) oder Abmelden (2)
pub fn wish(at: usize) {
    WISH.store(at as u8 + 1, Relaxed);
    WANTED.signal();
}
pub fn next_wish() -> Option<Kind> {
    let at = WISH.swap(0, Relaxed);
    WISHES.get(usize::from(at).checked_sub(1)?).copied()
}
/// Als Administrator gewähltes Programm
static ADMIN: Mutex<Option<String>> = Mutex::new(None);
pub fn choose_admin(path: String) {
    launch::choose(Some(&path));
    *ADMIN.lock() = Some(path);
    WANTED.signal();
}
pub fn next_admin() -> Option<String> {
    ADMIN.lock().take()
}
/// Was in seinem Ordner gezeigt werden soll
static SHOW: Mutex<Option<String>> = Mutex::new(None);
fn choose_show(path: String) {
    *SHOW.lock() = Some(path);
    WANTED.signal();
}
pub fn next_show() -> Option<String> {
    SHOW.lock().take()
}

/// Eine Datei oder ein Ordner des Benutzers. Unter dem Namen steht, wo es liegt.
#[derive(Clone, Default)]
pub struct Found {
    pub name: String,
    pub path: String,
    pub about: String,
    pub folder: bool,
    pub size: u32,
    pub changed: u64,
}
/// Wonach gerade gesucht wird. Kommt etwas Neues dazu, ist das Alte hinfällig, ob es fertig ist oder nicht.
static SEARCH_FOR: Mutex<(u32, String)> = Mutex::new((0, String::new()));
pub static SEARCHING: Event = Event::new(false);
/// Nummer der Suche und der Text in Kleinbuchstaben, leer heißt: nichts zu tun
pub fn search_for() -> (u32, String) {
    SEARCH_FOR.lock().clone()
}
pub fn is_searching(number: u32) -> bool {
    SEARCH_FOR.lock().0 == number
}
pub fn set_files(number: u32, files: Vec<Found>) {
    with(|desktop| {
        if is_searching(number) && desktop.start.open {
            desktop.change_start(|start| {
                (start.files, start.busy) = (files, false);
                if start.selected.is_none() {
                    start.wants_best = true;
                }
            });
        }
    });
}

/// Was sich das Menü für diesen Benutzer merkt, und ob es neu gespeichert werden muss. `None`, wenn es noch zu laden ist.
pub fn memory_of(user: u32) -> Option<(Memory, bool)> {
    with(|desktop| {
        let start = &mut desktop.start;
        (start.owner == Some(user)).then(|| (start.memory.clone(), core::mem::take(&mut start.changed)))
    }).flatten()
}
pub fn set_memory(user: u32, memory: Memory) {
    with(|desktop| if desktop.session == user {
        desktop.change_start(|start| (start.memory, start.owner) = (memory, Some(user)));
    });
}
/// Vergisst, welche Programme dieser Benutzer zuletzt geöffnet hat, und zeigt auch keine Dateien mehr.
pub fn forget_used(user: u32) {
    with(|desktop| if desktop.start.owner == Some(user) && !(desktop.start.memory.used.is_empty() && desktop.start.recent.is_empty()) {
        desktop.change_start(|start| {
            start.changed |= !start.memory.used.is_empty();
            start.memory.used.clear();
            start.recent.clear();
        });
    });
}
/// Steht im Menü etwas unter „Zuletzt benutzt“, oder stünde es dort?
pub fn has_recent() -> bool {
    with(|desktop| !desktop.start.recent.is_empty()).unwrap_or(false)
}
/// Das Speichern ging schief, beim nächsten Mal klappt es vielleicht.
pub fn save_again(user: u32) {
    with(|desktop| desktop.start.changed |= desktop.start.owner == Some(user));
}
/// Der Benutzer hat dieses Programm gerade geöffnet.
pub fn note_used(path: &str) {
    with(|desktop| {
        let now = SystemTime::now().0;
        desktop.change_memory(|memory| memory.using(now, path));
    });
}
/// `recent` ist, was er zuletzt benutzt hat, Programme und Dateien, mit der Zeit und das Neueste vorn.
pub fn set_programs(user: u32, entries: Vec<Entry>, recent: Vec<(u64, String)>) {
    with(|desktop| {
        if desktop.session == user {
            desktop.change_start(|start| {
                start.set(entries);
                start.recent = recent;
            });
        }
    });
}

/// Was gerade im Menü steht. Wer sucht, sieht überall nur Treffer.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub enum View {
    #[default]
    Home,
    Group(Group),
    All,
}
/// Worauf man drücken kann. Zahlen sind Stellen in `entries`, `files`, `recent` und `facts.topics`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum What {
    Program(usize),
    File(usize),
    Setting(usize),
    /// Den Text im Browser suchen. Erst damit verlässt er den PC.
    Web,
    Recent(usize),
    Group(Group),
    All,
    Back,
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Look {
    Icon,
    Row,
    Tile,
    /// Ein Wort oder Pfeil neben einer Überschrift
    Word,
}
/// Eine Stelle, von der linken Kante des Menüs und vom Anfang des Inhalts aus gezählt
#[derive(Clone, Copy, Debug)]
pub struct Cell {
    pub what: What,
    look: Look,
    area: Rect,
}
/// Eine Kategorie mit den ersten vier Programmen darin und wie viele es sind
struct Tile {
    group: Group,
    first: Vec<usize>,
    count: usize,
}
/// Zuletzt Benutztes, so wie es dasteht
struct Recent {
    name: String,
    path: String,
    when: String,
    program: Option<usize>,
}

#[derive(Default)]
pub struct Start {
    pub open: bool,
    /// Name des angemeldeten Benutzers
    user: String,
    /// Vorn steht immer die Konsole, danach kommen die Programme nach Namen.
    entries: Vec<Entry>,
    files: Vec<Found>,
    recent: Vec<(u64, String)>,
    shown: Vec<Recent>,
    /// Die Suche nach Dateien läuft noch.
    busy: bool,
    pub memory: Memory,
    /// Für wen es geladen ist
    owner: Option<u32>,
    changed: bool,
    pub query: Box<Typed>,
    view: View,
    cells: Vec<Cell>,
    tiles: Vec<Tile>,
    titles: Vec<(&'static str, i32)>,
    /// Höhe des ganzen Inhalts, zu sehen ist er ab `scroll`.
    height: i32,
    scroll: i32,
    /// Breite des Menüs und ob die Uhr bis zwölf zählt, beides gilt, solange es offen ist.
    wide: i32,
    twelve: bool,
    /// Stelle in `cells`, dahinter die Knöpfe
    pub selected: Option<usize>,
    wants_best: bool,
    /// Rechts ist Platz für die Vorschau. Sie zeigt den Treffer `subject`, auch wenn gerade einer ihrer Knöpfe gewählt ist.
    broad: bool,
    subject: Option<usize>,
    sight: Sight,
    /// Bleibt vom letzten Mal, bis es beim nächsten Suchen neu geholt ist
    facts: Facts,
    /// Woher der Zeiger zuletzt kam
    aim: (i32, i32),
    pub ring: ring::Ring,
}
/// Woran eine Stelle zu erkennen ist, wenn sich ihre Nummer ändert
#[derive(PartialEq)]
enum Mark {
    Foot(usize),
    Cell(Look, String),
}
impl Start {
    pub fn count(&self) -> usize {
        self.cells.len()
    }
    /// Die Suche geht vor, egal woher sie kommt.
    pub fn is_searching(&self) -> bool {
        !self.query.is_empty()
    }
    pub fn set(&mut self, entries: Vec<Entry>) {
        if self.memory.known.is_none() && self.owner.is_some() && !entries.is_empty() {
            // Beim ersten Mal ist nichts neu.
            self.memory.known = Some(entries.iter().map(|entry| entry.path.clone()).collect());
            self.changed = true;
        }
        self.entries.truncate(1);
        if self.entries.is_empty() {
            self.entries.push(Entry { name: "Konsole".into(), file: String::new(), path: String::new(), about: "Befehle eingeben".into(), group: Group::System, helper: false, icons: Icons::default() });
        }
        self.entries.extend(entries);
    }
    pub fn programs(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter()
    }
    pub fn browser(&self) -> Option<&str> {
        self.facts.browser.as_deref()
    }
    fn group(&self, at: usize) -> Group {
        let entry = &self.entries[at];
        self.memory.group(&entry.path).unwrap_or(entry.group)
    }
    fn program(&self, path: &str) -> Option<usize> {
        self.entries.iter().position(|entry| entry.path.eq_ignore_ascii_case(path))
    }
    /// Das größte Symbol dieses Programms, das schon da ist
    pub fn icon_of(&self, path: &str) -> Option<&[u32]> {
        self.program(path).and_then(|at| self.entries[at].icons.iter().max_by_key(|icon| icon.len())).map(|icon| &**icon)
    }
    /// Alle, für die das gilt, nach Namen
    fn sorted(&self, fits: impl Fn(usize) -> bool) -> Vec<usize> {
        let mut found: Vec<usize> = (0..self.entries.len()).filter(|&at| fits(at)).collect();
        found.sort_by_cached_key(|&at| self.entries[at].name.to_lowercase());
        found
    }
    /// Erst alles, was so anfängt, dann alles, wo ein Wort so anfängt, dann alles, wo es irgendwo vorkommt.
    fn matches(&self) -> Vec<usize> {
        let query = self.query.with(|query| query.trim().to_lowercase());
        let mut found: Vec<(u8, usize)> = self.sorted(|_| true).into_iter().filter_map(|at| {
            let entry = &self.entries[at];
            Some(([&entry.name, &entry.file].into_iter().filter_map(|name| rank(name, &query)).min()?, at))
        }).collect();
        if found.iter().any(|&(_, at)| !self.entries[at].helper) {
            found.retain(|&(_, at)| !self.entries[at].helper);
        }
        found.sort_by_key(|found| found.0);
        found.into_iter().map(|found| found.1).collect()
    }
    /// Name eines Programms zu seinem Pfad, die Konsole hat keinen
    pub fn name_of(&self, path: &str) -> String {
        let file = path.rsplit('\\').next().unwrap_or(path);
        let known = self.program(path).map(|at| self.entries[at].name.clone());
        known.unwrap_or_else(|| if path.is_empty() { "Konsole" } else { file.rsplit_once('.').map_or(file, |parts| parts.0) }.into())
    }
    fn text_of(&self, what: What) -> &str {
        match what {
            What::Program(at) => &self.entries[at].path,
            What::File(at) => &self.files[at].path,
            What::Setting(at) => &self.facts.topics[at].title,
            What::Web => sight::WEB,
            What::Recent(at) => &self.shown[at].path,
            What::Group(group) => group.name(),
            What::All => "A bis Z",
            What::Back => "Zurück",
        }
    }
    fn mark(&self, at: usize) -> Mark {
        match self.cells.get(at) {
            Some(cell) => Mark::Cell(cell.look, self.text_of(cell.what).into()),
            None => Mark::Foot(at - self.count()),
        }
    }
    fn find(&self, mark: Mark) -> Option<usize> {
        match mark {
            Mark::Foot(at) => Some(self.count() + at),
            Mark::Cell(look, text) => self.cells.iter().position(|cell| cell.look == look && self.text_of(cell.what) == text),
        }
    }
    /// Ändert etwas und legt alles neu aus. Gewählt bleibt, was gewählt war, auch wenn es jetzt woanders steht.
    fn change(&mut self, work: impl FnOnce(&mut Self)) {
        let marks = [self.selected, self.subject].map(|at| at.map(|at| self.mark(at)));
        work(self);
        self.lay();
        // Das letzte Programm ist gerade in eine andere Kategorie gezogen.
        if matches!(self.view, View::Group(_)) && !self.is_searching() && self.count() == 1 {
            (self.view, self.scroll) = (View::Home, 0);
            self.lay();
        }
        [self.selected, self.subject] = marks.map(|mark| self.find(mark?));
        if core::mem::take(&mut self.wants_best) {
            self.selected = self.best();
        }
    }
    /// Beim Suchen ist der beste Treffer gleich gewählt, sonst nichts. Das Web nie: Wer sich vertippt und Enter drückt, will nichts verschicken.
    fn best(&self) -> Option<usize> {
        let found = self.cells.first().is_some_and(|cell| cell.what != What::Web);
        (found && self.query.get().iter().any(|c| !c.is_whitespace())).then_some(0)
    }
    /// Einstellungen, deren Name passt, danach die mit einem passenden anderen Wort
    fn settings(&self) -> Vec<usize> {
        let query = self.query.with(|query| query.trim().to_lowercase());
        let long = query.chars().count() >= SHORT;
        let mut found: Vec<(u8, usize)> = self.facts.topics.iter().enumerate().filter(|_| !query.is_empty()).filter_map(|(at, topic)| {
            let rank = rank(&topic.title, &query).filter(|&rank| long || rank < 2);
            Some((rank.or_else(|| (long && topic.words.split(' ').any(|word| word.starts_with(&query))).then_some(3))?, at))
        }).collect();
        found.sort_by_key(|found| found.0);
        found.into_iter().take(TOPICS).map(|found| found.1).collect()
    }

    /// Wo alles steht. Das hängt nur vom Inhalt und der Breite ab, nicht davon, wie weit gerollt ist.
    fn lay(&mut self) {
        let (left, right) = (PAD, self.wide - PAD);
        let (mut cells, mut titles, mut y) = (Vec::new(), Vec::new(), 0);
        let title = |titles: &mut Vec<(&'static str, i32)>, y: &mut i32, text| {
            titles.push((text, *y + TITLE.0));
            *y += TITLE.0 + TITLE.1 + TITLE.2;
        };
        let rows = |cells: &mut Vec<Cell>, y: &mut i32, all: &mut dyn Iterator<Item = What>| for what in all {
            cells.push(Cell { what, look: Look::Row, area: Rect::new(left - OUT, *y, right + OUT, *y + ROW) });
            *y += ROW;
        };
        self.shown = self.recents();
        if self.is_searching() {
            let found = self.matches();
            if !found.is_empty() {
                title(&mut titles, &mut y, "Programme");
                rows(&mut cells, &mut y, &mut found.into_iter().map(What::Program));
            }
            let settings = self.settings();
            if !settings.is_empty() {
                title(&mut titles, &mut y, "Einstellungen");
                rows(&mut cells, &mut y, &mut settings.into_iter().map(What::Setting));
            }
            if !self.files.is_empty() {
                title(&mut titles, &mut y, "Dateien");
                rows(&mut cells, &mut y, &mut (0..self.files.len()).map(What::File));
            }
            if self.facts.browser.is_some() && self.facts.engine.is_some() && self.query.with(|query| !query.trim().is_empty()) {
                // Ohne Treffer steht darüber, dass es keine gibt.
                y += if cells.is_empty() { NONE } else { 0 };
                title(&mut titles, &mut y, sight::WEB);
                rows(&mut cells, &mut y, &mut [What::Web].into_iter());
            }
        } else if self.view != View::Home {
            y = GAP;
            let view = self.view;
            let all = self.sorted(|at| !self.entries[at].helper && (view == View::All || view == View::Group(self.group(at))));
            rows(&mut cells, &mut y, &mut all.into_iter().map(What::Program));
            cells.push(Cell { what: What::Back, look: Look::Word, area: Rect::sized(left - 6, TOP - HEAD, 32, SEARCH) });
        } else {
            let pinned: Vec<usize> = self.memory.pinned.iter().filter_map(|path| self.program(path)).collect();
            if !pinned.is_empty() {
                title(&mut titles, &mut y, "Angeheftet");
                let across = ((right - left) / 76).clamp(1, ACROSS);
                let (high, count) = (LARGE + BELOW + NAME, pinned.len() as i32);
                for (i, at) in (0..).zip(pinned) {
                    let (column, top) = (i % across, y + i / across * (high + NEXT));
                    let side = |column: i32| left + (right - left) * column / across;
                    cells.push(Cell { what: What::Program(at), look: Look::Icon, area: Rect::new(side(column), top, side(column + 1), top + high) });
                }
                y += (count + across - 1) / across * (high + NEXT) - NEXT;
            }
            if !self.shown.is_empty() {
                title(&mut titles, &mut y, "Zuletzt benutzt");
                rows(&mut cells, &mut y, &mut (0..self.shown.len()).map(What::Recent));
            }
            let word = NORMAL.width("A bis Z", SMALL_SIZE) + 2 * GAP;
            let line = Rect::sized(right + GAP - word, y + TITLE.0 - 4, word, TITLE.1 + 8);
            title(&mut titles, &mut y, "Alle Programme");
            self.tiles = groups::ALL.into_iter().filter_map(|group| {
                let mut first = self.sorted(|at| !self.entries[at].helper && self.group(at) == group);
                let count = first.len();
                first.truncate(4);
                (count > 0).then_some(Tile { group, first, count })
            }).collect();
            let wide = (right - left - GAP) / 2;
            for (i, tile) in (0..).zip(&self.tiles) {
                let x = if i % 2 == 0 { left } else { right - wide };
                cells.push(Cell { what: What::Group(tile.group), look: Look::Tile, area: Rect::sized(x, y + i / 2 * (TILE + GAP), wide, TILE) });
            }
            y += (self.tiles.len() as i32 + 1) / 2 * (TILE + GAP) - GAP;
            cells.push(Cell { what: What::All, look: Look::Word, area: line });
        }
        (self.cells, self.titles, self.height) = (cells, titles, y);
    }
    /// Was zuletzt benutzt wurde, ohne das, was schon angeheftet darüber steht
    fn recents(&self) -> Vec<Recent> {
        let now = SystemTime::now().local();
        self.recent.iter().filter(|(_, path)| !self.memory.is_pinned(path)).take(RECENT).map(|(time, path)| {
            let program = self.program(path);
            let name = program.map_or_else(|| path.rsplit('\\').next().unwrap_or(path).into(), |at| self.entries[at].name.clone());
            Recent { name, path: path.clone(), when: when(SystemTime(*time).local(), now, self.twelve), program }
        }).collect()
    }
}
/// Wie gut ein Name zur Suche passt, 0 am besten. `None`: gar nicht. `query` steht in Kleinbuchstaben.
pub fn rank(name: &str, query: &str) -> Option<u8> {
    let name = name.to_lowercase();
    let word = |at: usize| !name[..at].chars().next_back().is_some_and(char::is_alphanumeric);
    match name.find(query)? {
        0 => Some(0),
        _ if name.match_indices(query).any(|(at, _)| word(at)) => Some(1),
        _ => Some(2),
    }
}
/// „Heute, 11:20“, „Gestern, 09:05“ oder „3. Dezember“
fn when(time: SystemTime, now: SystemTime, twelve: bool) -> String {
    const DAY: u64 = 24 * 3600 * 10_000_000;
    let day = match (now.0 / DAY).checked_sub(time.0 / DAY) {
        Some(0) => "Heute",
        Some(1) => "Gestern",
        _ => {
            let [year, month, day, ..] = time.parts();
            let date = format!("{day}. {}", calendar::MONTHS[month as usize - 1]);
            return if year == now.parts()[0] { date } else { format!("{date} {year}") };
        }
    };
    format!("{day}, {}", bar::time_text(time, false, twelve))
}
/// Wohin es mit einer Pfeiltaste geht: zum Nächsten in dieser Richtung, davon zu dem, das am ehesten gerade darüber oder darunter anfängt.
fn next(places: &[(Rect, bool)], from: usize, (x, y): (i32, i32)) -> Option<usize> {
    let here = places[from].0;
    let middle = |area: &Rect| area.left + area.right;
    let cost = |(area, small): &(Rect, bool)| {
        if x != 0 {
            let level = area.top < here.bottom && here.top < area.bottom;
            let away = (middle(area) - middle(&here)) * x;
            return (level && away > 0).then_some((away, 0, 0));
        }
        let away = if y > 0 { area.top - here.bottom } else { here.top - area.bottom };
        // Neben einer Überschrift steht nur etwas, wenn man von genau darunter kommt.
        let hides = *small && (y > 0 || area.right <= here.left || here.right <= area.left);
        let gap = (area.left - here.right).max(here.left - area.right).max(0);
        (away > -8 && !hides).then_some((away, gap, (area.left - here.left).abs()))
    };
    places.iter().enumerate().filter(|(at, _)| *at != from).filter_map(|(at, place)| Some((cost(place)?, at))).min().map(|found| found.1)
}

impl Desktop {
    fn menu_size(&self) -> (i32, i32) {
        let ([left, right], height) = self.menu_parts();
        (left + right, height)
    }
    /// Breite links und rechts und die Höhe des Menüs auf dem Bildschirm, auf dem es aufgeht. Rechts ist nur beim Suchen etwas, und nur, wenn
    /// beides Platz hat.
    fn menu_parts(&self) -> ([i32; 2], i32) {
        let screen = self.area_on(self.dock.here);
        // So viel nimmt die Leiste weg, wenn sie neben dem Menü steht, und so viel, wenn sie darunter oder darüber ist.
        let (corner, side) = (self.menu_at((0, 0)), self.dock.look.side());
        let room = match side {
            BAR_BOTTOM => corner.top - screen.top - GAP,
            BAR_TOP => screen.bottom - corner.top - GAP,
            _ => screen.height() - 2 * BAR_BESIDE,
        };
        let across = match side {
            BAR_BOTTOM | BAR_TOP => screen.width() - 2 * BAR_BESIDE,
            nt::option::BAR_LEFT => screen.right - corner.left - GAP,
            _ => corner.left - screen.left - GAP,
        };
        let right = (BROAD.0.min(across) - BROAD.1).clamp(LEAST.1, BROAD.0 - BROAD.1);
        let left = BROAD.0.min(across) - right;
        (if self.start.broad && left >= LEAST.0 { [left, right] } else { [SIZE.0.min(across), 0] }, SIZE.1.min(room))
    }
    fn menu_at(&self, size: (i32, i32)) -> Rect {
        let screen = self.area_on(self.dock.here);
        // Am Anfang der Leiste, oder in ihrer Mitte, wenn dort auch der Knopf steht
        let middle = match self.dock.look.0 & BAR_ORDER {
            _ if self.has_dock() => self.start_middle(),
            BAR_MIDDLE => self.along(((screen.left + screen.right) / 2, (screen.top + screen.bottom) / 2)),
            _ => 0,
        };
        self.beside_bar(middle, size, 8)
    }
    /// Lage des offenen Menüs, sonst leer
    pub fn menu_area(&self) -> Rect {
        if self.start.open { self.menu_at(self.menu_size()) } else { Rect::default() }
    }
    /// Der linke Teil mit den Treffern, meistens das ganze Menü
    pub fn list_area(&self) -> Rect {
        let area = self.menu_area();
        Rect { right: area.right.min(area.left + self.menu_parts().0[0]), ..area }
    }
    pub fn damage_menu(&mut self) {
        let area = self.menu_area();
        if !area.is_empty() {
            self.damage(area.grown(SHADOW));
        }
        self.renew_motion(motion::MENU);
    }
    /// Der Teil, in dem der Inhalt rollt
    fn content_area(&self) -> Rect {
        let area = self.list_area();
        Rect { top: area.top + HEAD, bottom: area.bottom - FOOT, ..area }
    }
    /// So weit ist gerade gerollt.
    fn scrolled(&self) -> i32 {
        self.start.scroll.clamp(0, (self.start.height - self.content_area().height()).max(0))
    }
    #[cfg(feature = "selftest")]
    pub fn row_count(&self) -> usize {
        self.start.count()
    }
    #[cfg(feature = "selftest")]
    pub fn cell_of(&self, what: What) -> usize {
        self.start.cells.iter().position(|cell| cell.what == what).unwrap_or_else(|| panic!("{what:?} fehlt: {:?}", self.start.cells))
    }
    /// Stelle auf dem Bildschirm, auch wenn sie gerade hinausgerollt ist
    pub fn row(&self, at: usize) -> Rect {
        let area = self.list_area();
        let Some(cell) = self.start.cells.get(at) else {
            let button = at - self.start.count();
            if button >= FEET.len() {
                return self.door(button - FEET.len());
            }
            let middle = area.bottom - FOOT / 2 - 2;
            let left = |button: usize| area.right - PAD - (BUTTON + 20) / 2 - (FEET.len() - 1 - button) as i32 * STEP;
            let name = (NORMAL.width(&self.start.user, TEXT_SIZE) + 72).min(left(1) - GAP - area.left - OUT);
            let (left, width) = if button == 0 { (area.left + OUT, name) } else { (left(button), BUTTON) };
            return Rect::sized(left, middle - BUTTON / 2, width, BUTTON);
        };
        // Der Pfeil zurück steht oben fest.
        cell.area.moved(area.left, area.top + HEAD - if cell.what == What::Back { 0 } else { self.scrolled() })
    }
    pub fn hit_start(&self, x: i32, y: i32) -> Option<Hit> {
        if !self.menu_area().contains(x, y) {
            return None;
        }
        let (count, content) = (self.start.count(), self.content_area());
        let seen = |at: usize| content.contains(x, y) || self.start.cells.get(at).is_none_or(|cell| cell.what == What::Back);
        Some(Hit::Menu((0..count + FEET.len() + self.start.doors().len()).find(|&at| seen(at) && self.row(at).contains(x, y))))
    }
    /// Der Zeiger steht nach dem Öffnen oder Schließen über etwas anderem.
    pub fn look(&mut self) {
        let hit = self.hit(self.pointer.0, self.pointer.1);
        self.set_under(hit);
    }

    /// Druck auf den Knopf oder die Windows-Taste
    pub fn press_start(&mut self) {
        // Auf einem anderen Bildschirm gedrückt: Das Menü zieht dorthin um.
        if self.start.open && self.under == Hit::Start && self.screen_at(self.pointer) != Some(self.dock.here) {
            self.close_start();
        }
        if !self.start.open {
            self.come_here();
        }
        self.damage_ring();
        let single = self.is_calm() || self.start.ring.press(time::now(), self.logo());
        self.damage_ring();
        // Wer darauf herumtrommelt, will das Menü nicht flackern sehen.
        if single { self.toggle_start() } else { self.close_start() }
    }
    /// Bewegt das Zeichen im Knopf weiter. Liefert, wann das nächste Bild fällig ist.
    pub fn animate_start(&mut self) -> Option<u64> {
        let now = time::now();
        let before = self.ring_areas();
        let pose = self.start.ring.pose;
        let moving = self.start.ring.step(now, self.logo());
        if moving || pose != self.start.ring.pose {
            before.into_iter().for_each(|area| self.damage(area));
            self.damage_ring();
        }
        moving.then_some(now + SECOND / 60)
    }
    /// Seite des Zeichens im Startknopf
    pub fn logo(&self) -> i32 {
        self.dock.look.icon() + 4
    }
    pub fn ring_middle(&self, at: usize) -> (i32, i32) {
        let area = self.slots_on(at).0;
        ((area.left + area.right) / 2, (area.top + area.bottom) / 2)
    }
    /// Alle Knöpfe, und die Funken an dem, der gedrückt wurde
    fn ring_areas(&self) -> Vec<Rect> {
        let sparks = |at: usize| (at == self.dock.here).then(|| self.start.ring.area(self.ring_middle(at))).unwrap_or_default();
        (0..self.count_screens()).map(|at| self.slots_on(at).0.join(&sparks(at))).collect()
    }
    pub fn damage_ring(&mut self) {
        self.ring_areas().into_iter().for_each(|area| self.damage(area));
    }
    /// Ändert etwas am Inhalt.
    pub fn change_start(&mut self, work: impl FnOnce(&mut Start)) {
        self.damage_menu();
        self.start.change(work);
        self.turn_sight();
        self.damage_menu();
        if self.start.open {
            self.look();
        }
    }
    /// Ändert, was sich das Menü merkt. Gespeichert wird es danach nebenbei.
    pub fn change_memory(&mut self, work: impl FnOnce(&mut Memory)) {
        self.change_start(|start| {
            work(&mut start.memory);
            start.changed = true;
        });
        WANTED.signal();
    }
    /// Ein anderer Benutzer sitzt davor.
    pub fn forget_start(&mut self) {
        self.close_start();
        self.start.entries.truncate(1);
        (self.start.memory, self.start.owner, self.start.changed) = (Memory::default(), None, false);
        self.start.recent.clear();
        self.start.facts = Facts::default();
    }
    /// Die Konsole ist immer da, ihr Symbol zeichnet der Kernel selbst.
    pub fn ready_console_icon(&mut self) {
        if self.start.entries.is_empty() {
            self.start.set(Vec::new());
        }
        let sides = SIDES.map(|side| self.scale.size(side));
        if self.start.entries[0].icons[0].len() != (sides[0] as usize).pow(2) {
            self.start.entries[0].icons = sides.map(|side| dock::console_icon(side).into());
        }
    }
    pub fn toggle_start(&mut self) {
        self.close_popup();
        self.damage_menu();
        if !self.start.open {
            self.come_here();
        }
        if self.start.open {
            self.begin_motion(motion::MENU, false);
        } else {
            self.start.sight = Sight::default();
            self.start.user = crate::accounts::name_of(self.session).unwrap_or_default();
            self.ready_console_icon();
        }
        self.start.open = !self.start.open;
        (self.start.wide, self.start.twelve) = (self.menu_size().0, self.dock.look.has(BAR_TWELVE));
        (self.start.selected, self.start.view, self.start.aim) = (None, View::Home, self.pointer);
        self.start.query.clear();
        self.search();
        self.damage_menu();
        self.damage_taskbar();
        self.look();
        if self.start.open {
            self.begin_motion(motion::MENU, true);
            WANTED.signal(); // Vielleicht ist etwas dazugekommen.
        }
    }
    /// Der Text im Feld ist anders. Programme stehen gleich da, Dateien kommen nach.
    fn search(&mut self) {
        let query = self.start.query.with(|query| query.trim().to_lowercase());
        let broad = self.start.open && self.start.is_searching();
        if self.start.broad != broad {
            self.damage_menu();
            self.start.broad = broad;
            self.start.wide = self.menu_parts().0[0];
            self.move_motion(motion::MENU, self.menu_area());
        }
        let start = &mut self.start;
        // Was nicht mehr passt, soll nicht stehen bleiben, bis die neue Suche fertig ist.
        start.files.retain(|file| !query.is_empty() && rank(&file.name, &query).is_some());
        start.scroll = 0;
        start.lay();
        (start.selected, start.subject) = (start.best(), None);
        self.turn_sight();
        let start = &mut self.start;
        let mut wanted = SEARCH_FOR.lock();
        // Ein Leerzeichen dahinter ändert nichts, dann läuft auch keine neue.
        if wanted.1 != query {
            start.busy = !query.is_empty();
            let asks = start.busy && !core::mem::replace(&mut start.sight.asked, true);
            *wanted = (wanted.0.wrapping_add(1), query);
            drop(wanted);
            if asks {
                sight::ask_facts();
            }
            SEARCHING.signal();
        }
    }
    /// Zeigt eine Kategorie, alle Programme oder wieder den Anfang.
    fn show_view(&mut self, view: View, by_key: bool) {
        self.damage_menu();
        let old = core::mem::replace(&mut self.start.view, view);
        self.start.query.clear();
        self.search();
        // Zurück steht die Auswahl wieder dort, wo es hineinging.
        let from = match old {
            View::Group(group) => What::Group(group),
            _ => What::All,
        };
        let at = if view == View::Home { self.start.cells.iter().position(|cell| cell.what == from) } else { Some(0) };
        if let Some(at) = at.filter(|_| by_key) {
            self.reach(at);
        }
        self.damage_menu();
        self.look();
    }
    /// Eine Ebene zurück, vom Anfang aus ist das Menü zu.
    fn leave_view(&mut self, by_key: bool) {
        if self.start.is_searching() {
            self.damage_menu();
            self.start.query.clear();
            self.search();
            self.damage_menu();
            return self.look();
        }
        if self.start.view == View::Home { self.close_start() } else { self.show_view(View::Home, by_key) }
    }
    /// Das Menü mit „Ausschalten“ in der Hand, für die Ein/Aus-Taste am Gehäuse
    pub fn offer_power(&mut self) {
        if !self.start.open {
            self.toggle_start();
            // Darüber geht gleich ein kleines Menü auf, darunter soll sich dann nichts mehr bewegen.
            self.end_motions();
        }
        self.power_menu(true);
    }
    fn power_menu(&mut self, chosen: bool) {
        let at = self.start.count() + FEET.len() - 1;
        self.select(at);
        self.open_power(self.row(at), chosen);
    }
    pub fn close_start(&mut self) {
        if self.start.open {
            self.toggle_start();
        }
    }
    pub fn scroll_start(&mut self, by: i32) {
        self.close_popup();
        let now = self.scrolled();
        self.start.scroll = now + by.saturating_mul(ROW);
        self.start.scroll = self.scrolled();
        self.damage_menu();
        self.look();
        if let Hit::Menu(Some(at)) = self.under {
            self.select(at);
        }
    }
    /// Nur was sich dabei ändert, wird neu gezeichnet. Unter Glas ist das ganze Menü teuer, und die Maus fährt oft darüber.
    pub fn select(&mut self, at: usize) {
        let old = self.start.selected.replace(at);
        let (menu, feet) = (self.list_area(), self.start.count()..self.start.count() + FEET.len());
        for at in old.into_iter().chain([at]) {
            // Über den Knöpfen unten steht noch ihr Name, mit Schatten.
            let area = if feet.contains(&at) { Rect { top: menu.bottom - 2 * FOOT, ..menu } } else { self.row(at) };
            self.damage(area.grown(if feet.contains(&at) { SHADOW } else { GAP }));
        }
        self.turn_sight();
        self.renew_motion(motion::MENU);
    }
    /// Der Zeiger ist im Menü gefahren und steht über `at`. Wer schräg zu den Knöpfen der Vorschau will, streift dabei andere Treffer und
    /// meint sie nicht.
    pub fn point_start(&mut self, at: usize) {
        let (from, now) = (self.start.aim, self.pointer);
        let far = (now.0 - from.0).abs().max((now.1 - from.1).abs());
        let count = self.start.count();
        if self.start.selected == Some(at) || at >= count || self.start.subject.is_none() || far >= AIMS.end {
            if far >= AIMS.start {
                self.start.aim = now;
            }
            return if self.start.selected != Some(at) { self.select(at) };
        }
        if far < AIMS.start {
            return;
        }
        self.start.aim = now;
        let doors = (0..self.start.doors().len()).fold(Rect::default(), |all, at| all.join(&self.door(at)));
        if doors.is_empty() || !doors.is_toward(from, now) {
            self.select(at);
        }
    }
    /// Wählt etwas mit der Tastatur und rollt dorthin.
    fn reach(&mut self, at: usize) {
        if let Some(cell) = self.start.cells.get(at).filter(|cell| cell.what != What::Back) {
            let (room, now) = (self.content_area().height(), self.scrolled());
            // Ganz oben gehört die Überschrift dazu.
            let top = if cell.area.top <= TITLE.0 + TITLE.1 + TITLE.2 { 0 } else { cell.area.top - GAP };
            let to = now.max(cell.area.bottom + GAP - room).min(top);
            if to != now {
                self.start.scroll = to;
                self.damage_menu();
            }
        }
        self.select(at);
        self.look();
    }
    pub fn show_console(&mut self) {
        if let Some(terminal) = self.console.front() {
            // Dann startet auch die Eingabezeile, siehe `input`.
            terminal.tab.open();
            self.restore(self.console.window);
        }
    }
    pub fn choose(&mut self, at: usize) {
        self.press_cell(at, false);
    }
    fn press_cell(&mut self, at: usize, by_key: bool) {
        let Some(what) = self.start.cells.get(at).map(|cell| cell.what) else {
            let foot = at - self.start.count();
            if foot >= FEET.len() {
                return self.press_door(foot - FEET.len());
            }
            match FEET[foot].2 {
                Foot::Account => {
                    self.close_start();
                    choose_path("ms-settings:yourinfo".into());
                }
                Foot::Lock => {
                    self.close_start();
                    self.lock(true);
                }
                Foot::Power => self.power_menu(by_key),
            }
            return;
        };
        match what {
            What::Group(group) => return self.show_view(View::Group(group), by_key),
            What::All => return self.show_view(View::All, by_key),
            What::Back => return self.leave_view(by_key),
            _ => {}
        }
        let path = match what {
            What::Setting(at) => self.start.facts.topics[at].address(),
            What::Web => self.start.web_address(),
            _ => self.start.text_of(what).into(),
        };
        self.close_start();
        self.open_program(path);
    }
    fn open_program(&mut self, path: String) {
        if !path.is_empty() {
            return choose_path(path);
        }
        let now = SystemTime::now().0;
        self.change_memory(|memory| memory.using(now, ""));
        self.show_console();
    }
    /// Zu welchem Programm die Stelle gehört: Pfad, angeheftet und Kategorie. Dateien haben kein Menü.
    pub fn program_at(&self, at: usize) -> Option<(String, bool, Group)> {
        let at = match self.start.cells.get(at)?.what {
            What::Program(at) => at,
            What::Recent(at) => self.start.shown[at].program?,
            _ => return None,
        };
        let path = &self.start.entries[at].path;
        Some((path.clone(), self.start.memory.is_pinned(path), self.start.group(at)))
    }
    /// Solange das Menü offen ist, gehören ihm die Tasten. `repeated`: Sie wird nur noch gehalten.
    pub fn menu_key(&mut self, key: &Key, keyboard: &Keyboard, repeated: bool) {
        let (count, empty) = (self.start.count(), self.start.query.is_empty());
        let all = count + FEET.len();
        let shift = keyboard.shift != [false; 2];
        let way = match key.code {
            // Sonst ginge es mit einem Druck gleich mehrere Ebenen weit.
            0x1b | 0x0d if repeated => return,
            0x1b => return self.leave_view(true),
            0x0d => return self.start.selected.into_iter().for_each(|at| self.press_cell(at, true)),
            0x09 => return self.walk_doors(if shift { -1 } else { 1 }),
            0x25..=0x28 if self.start.selected.is_some_and(|at| at >= all) => return self.walk_doors(if key.code < 0x27 { -1 } else { 1 }),
            0x5d => return self.menu_by_key(),
            0x79 if shift => return self.menu_by_key(),
            0x28 => (0, 1),
            0x26 => (0, -1),
            // Mit Text im Feld gehören Pos1, Ende und die Pfeile zur Seite dem Feld, außer unten bei den Knöpfen.
            0x25 if empty || self.start.selected.is_some_and(|at| at >= count) => (-1, 0),
            0x27 if empty || self.start.selected.is_some_and(|at| at >= count) => (1, 0),
            0x24 if empty => return self.reach(0),
            0x23 if empty => {
                let last = self.start.cells.iter().rposition(|cell| cell.look != Look::Word).unwrap_or(0);
                return self.reach(last);
            }
            // Alles andere gehört zur Suche.
            _ => {
                match self.start.query.key(key, keyboard, Clip::User) {
                    Did::Nothing => return,
                    Did::Moved => return self.damage_menu(),
                    Did::Changed => self.search(),
                }
                self.damage_menu();
                return self.look();
            }
        };
        let Some(from) = self.start.selected else {
            return if way.1 < 0 { self.reach(all - 1) } else { self.reach(0) };
        };
        // Hinausgerolltes zählt dort, wo es stünde, und die Knöpfe unter allem.
        let below = (self.start.height - self.content_area().height()).max(0);
        let places: Vec<(Rect, bool)> = (0..all).map(|at| match self.start.cells.get(at) {
            Some(cell) => (cell.area, cell.look == Look::Word),
            None => (self.row(at).moved(-self.list_area().left, below - self.content_area().top), false),
        }).collect();
        let to = next(&places, from, way).or(match way {
            (0, 1) => Some(0),
            (0, _) => Some(all - 1),
            _ => None,
        });
        if let Some(to) = to {
            self.reach(to);
        }
    }
    fn menu_by_key(&mut self) {
        if let Some(at) = self.start.selected {
            let area = self.row(at);
            self.program_menu(at, (area.left + 40, (area.top + area.bottom) / 2), true);
        }
    }

    fn search_area(&self) -> Rect {
        let area = self.list_area();
        Rect::new(area.left + PAD, area.top + TOP, area.right - PAD, area.top + HEAD)
    }
    fn search_place(&self) -> Place {
        let area = self.search_area();
        Place { room: Rect::new(area.left + 14, area.top, area.right - 14, area.bottom), size: TEXT_SIZE, dots: None, font: &NORMAL }
    }
    /// Steht oben das Feld oder der Name einer Kategorie?
    fn has_field(&self) -> bool {
        self.start.view == View::Home || self.start.is_searching()
    }
    pub fn press_search(&mut self) {
        let ((x, y), place, shift) = (self.pointer, self.search_place(), self.has_shift());
        if self.has_field() && self.search_area().contains(x, y) {
            self.start.query.press(x, &place, shift);
            self.damage_menu();
        }
    }
    /// Der Zeiger bewegt sich, vielleicht mit gedrückter Taste.
    pub fn drag_search(&mut self) {
        let place = self.search_place();
        if self.start.query.drag(self.pointer.0, &place) {
            self.damage_menu();
        }
    }
}
