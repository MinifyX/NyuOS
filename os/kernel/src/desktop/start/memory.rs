// SPDX-License-Identifier: GPL-2.0-or-later
//! Was sich das Startmenü für einen Benutzer merkt. Es steht in seiner Registry, gelesen und geschrieben wird es in `shell::memory`.
use super::groups::Group;
use alloc::{format, string::String, vec::Vec};

/// Unter diesen Namen steht es dort, jedes als Liste von Texten.
pub const VALUES: [&str; 9] = ["Angeheftet", "Kategorien", "Programme", "Bekannt", "Ausgeführt", "Kacheln", "Infobereich", "Leiste", "Nie an die Leiste"];
/// Die Konsole hat keine Datei. Hier heißt sie so, im Menü ist ihr Pfad leer.
const CONSOLE: &str = "Konsole";
/// So viele zuletzt benutzte Programme und so viele bekannte bleiben höchstens stehen.
const MOST_USED: usize = 20;
const MOST_KNOWN: usize = 1000;
const MOST_RUNS: usize = 20;
const MOST_TRAY: usize = 100;
/// More do not fit into any taskbar, and a position there has to fit into a byte.
pub const MOST_PINS: usize = 60;
const MOST_NEVER: usize = 200;
/// In front of the path of a program that is pinned only as long as the taskbar is a dock. `|` is not allowed in paths.
const DOCKED: &str = "Dock|";
/// Steht vor den Programmen im Infobereich, wenn sie dort untereinander stehen sollen.
const LISTED: &str = "Liste";
/// Steht dort statt der Kacheln, denn eine leere Liste heißt, dass keine da ist.
const FACTORY: &str = "Ab Werk";

/// A program that stays in the taskbar without a window
#[derive(Clone, PartialEq, Debug)]
pub struct Pin {
    /// Empty is the console
    pub path: String,
    /// The dock has always shown some programs the plain bar does not. Once the user pins one there as well, this is gone.
    pub docked: bool,
}
#[derive(Clone, PartialEq, Debug)]
pub struct Memory {
    /// Pfade in der Reihenfolge, in der sie dort stehen
    pub pinned: Vec<String>,
    /// Was der Benutzer selbst einsortiert hat
    pub groups: Vec<(String, Group)>,
    /// Wann er welches Programm zuletzt geöffnet hat, das neueste vorn
    pub used: Vec<(u64, String)>,
    /// Alles, was nicht mehr neu ist. Beim ersten Mal steht das noch nicht fest.
    pub known: Option<Vec<String>>,
    /// Was er unter „Ausführen“ geöffnet hat, das neueste vorn: wie es heißt, `|` und was getippt war
    pub runs: Vec<String>,
    /// Kacheln im Kontrollzentrum mit ihren Namen, wenn sie nicht mehr so liegen wie ab Werk
    pub tiles: Option<Vec<String>>,
    /// Programme, deren Symbole in der Leiste stehen statt hinter dem Pfeil, und ob die anderen dort untereinander stehen
    pub tray: Vec<String>,
    pub listed: bool,
    /// Programs in the taskbar, in this order
    pub bar: Vec<Pin>,
    /// Programs that asked to be pinned there and got a no
    pub never: Vec<String>,
}
impl Default for Memory {
    fn default() -> Self {
        let pinned = ["", super::FILES, super::SETTINGS, super::MONITOR].map(String::from);
        let bar = [super::FILES, "", super::SETTINGS, super::MONITOR].map(|path| Pin { path: path.into(), docked: true });
        Memory { bar: bar.into(), never: Vec::new(), pinned: pinned.into(), groups: Vec::new(), used: Vec::new(), known: None, runs: Vec::new(), tiles: None, tray: Vec::new(), listed: false }
    }
}
fn outside(path: &str) -> String {
    if path.is_empty() { CONSOLE.into() } else { path.into() }
}
fn inside(path: &str) -> String {
    if path == CONSOLE { String::new() } else { path.into() }
}
/// Zeitpunkt und Pfad aus einer Zeile. So schreibt es auch `shell32` für geöffnete Dateien.
pub fn read_used(line: &str) -> Option<(u64, String)> {
    let (time, path) = line.split_once('|')?;
    Some((time.parse().ok()?, inside(path)))
}
impl Memory {
    pub fn read(values: [Option<Vec<String>>; 9]) -> Self {
        let [pinned, groups, used, known, runs, tiles, tray, bar, never] = values;
        let bar = bar.map_or(Memory::default().bar, |lines| {
            let mut bar: Vec<Pin> = Vec::new();
            for line in lines.iter().take(MOST_PINS) {
                let (docked, path) = line.strip_prefix(DOCKED).map_or((false, line.as_str()), |path| (true, path));
                let path = inside(path);
                if !bar.iter().any(|pin| pin.path.eq_ignore_ascii_case(&path)) {
                    bar.push(Pin { path, docked });
                }
            }
            bar
        });
        let mut never = never.unwrap_or_default();
        never.truncate(MOST_NEVER);
        // Vorn steht, wie es hinter dem Pfeil aussieht.
        let mut tray = tray.unwrap_or_default();
        let listed = !tray.is_empty() && tray.remove(0) == LISTED;
        tray.truncate(MOST_TRAY);
        let mut runs = runs.unwrap_or_default();
        runs.truncate(MOST_RUNS);
        let list = |lines: Vec<String>| lines.iter().map(|line| inside(line)).collect::<Vec<_>>();
        let mut used: Vec<_> = used.unwrap_or_default().iter().filter_map(|line| read_used(line)).collect();
        used.sort_by(|a, b| b.0.cmp(&a.0));
        used.truncate(MOST_USED);
        let groups = groups.unwrap_or_default().into_iter().filter_map(|line| {
            let (group, path) = line.split_once('|')?;
            Some((inside(path), Group::of(group)?))
        });
        Memory { pinned: pinned.map_or(Memory::default().pinned, list), groups: groups.collect(), used, known: known.map(list), runs, tiles: tiles.filter(|tiles| tiles.first().is_none_or(|first| first != FACTORY)), tray, listed, bar, never }
    }
    /// Umkehrung von `read`
    pub fn lines(&self) -> [Option<Vec<String>>; 9] {
        let list = |paths: &Vec<String>| paths.iter().map(|path| outside(path)).collect();
        [Some(list(&self.pinned)), Some(self.groups.iter().map(|(path, group)| format!("{}|{}", group.name(), outside(path))).collect()),
            Some(self.used.iter().map(|(time, path)| format!("{time}|{}", outside(path))).collect()), self.known.as_ref().map(list), Some(self.runs.clone()),
            Some(self.tiles.clone().unwrap_or_else(|| [FACTORY.into()].into())),
            Some(core::iter::once(if self.listed { LISTED } else { "Kacheln" }.into()).chain(self.tray.iter().cloned()).collect()),
            Some(self.bar.iter().map(|pin| format!("{}{}", if pin.docked { DOCKED } else { "" }, outside(&pin.path))).collect()), Some(self.never.clone())]
    }
    pub fn is_pinned(&self, path: &str) -> bool {
        self.pinned.iter().any(|own| own.eq_ignore_ascii_case(path))
    }
    pub fn is_new(&self, path: &str) -> bool {
        !path.is_empty() && self.known.as_ref().is_some_and(|known| !known.iter().any(|own| own.eq_ignore_ascii_case(path)))
    }
    pub fn group(&self, path: &str) -> Option<Group> {
        self.groups.iter().find(|own| own.0.eq_ignore_ascii_case(path)).map(|own| own.1)
    }
    pub fn pin(&mut self, path: &str, on: bool) {
        self.pinned.retain(|own| !own.eq_ignore_ascii_case(path));
        if on {
            self.pinned.push(path.into());
        }
    }
    /// Pins a program to the taskbar, behind the others, or takes it away. Whoever pins it by hand no longer means an earlier no.
    pub fn pin_bar(&mut self, path: &str, on: bool) {
        let at = self.bar.iter().position(|pin| pin.path.eq_ignore_ascii_case(path));
        match at {
            // So far the plain bar did not show it, so it is new there.
            Some(at) if on && self.bar[at].docked => {
                let pin = self.bar.remove(at);
                self.bar.push(Pin { docked: false, ..pin });
            }
            Some(at) if !on => drop(self.bar.remove(at)),
            Some(_) => {}
            None if on && self.bar.len() < MOST_PINS => self.bar.push(Pin { path: path.into(), docked: false }),
            None => {}
        }
        if on {
            self.never.retain(|own| !own.eq_ignore_ascii_case(path));
        }
    }
    /// Puts one pinned program where the other one is. Everything between them moves up.
    pub fn move_pin(&mut self, path: &str, to: &str) {
        let find = |wanted: &str| self.bar.iter().position(|pin| pin.path.eq_ignore_ascii_case(wanted));
        if let (Some(from), Some(to)) = (find(path), find(to)) {
            let pin = self.bar.remove(from);
            self.bar.insert(to, pin);
        }
    }
    pub fn refuse(&mut self, path: &str) {
        if !self.never.iter().any(|own| own.eq_ignore_ascii_case(path)) {
            self.never.insert(0, path.into());
            self.never.truncate(MOST_NEVER);
        }
    }
    pub fn sort(&mut self, path: &str, group: Group) {
        self.groups.retain(|own| !own.0.eq_ignore_ascii_case(path));
        self.groups.push((path.into(), group));
    }
    pub fn know(&mut self, path: &str) {
        if self.is_new(path) {
            let known = self.known.get_or_insert_default();
            known.push(path.into());
            let more = known.len().saturating_sub(MOST_KNOWN);
            known.drain(..more);
        }
    }
    /// Der Benutzer hat es geöffnet, neu ist es damit nicht mehr.
    pub fn using(&mut self, time: u64, path: &str) {
        self.know(path);
        self.used.retain(|own| !own.1.eq_ignore_ascii_case(path));
        self.used.insert(0, (time, path.into()));
        self.used.truncate(MOST_USED);
    }
    pub fn ran(&mut self, title: &str, text: &str) {
        self.runs.retain(|line| line.split_once('|').is_some_and(|one| !one.1.eq_ignore_ascii_case(text)));
        self.runs.insert(0, format!("{title}|{text}"));
        self.runs.truncate(MOST_RUNS);
    }
}

#[cfg(feature = "selftest")]
pub fn test() {
    let first = Memory::read([const { None }; 9]);
    assert!(first == Memory::default() && first.is_pinned("") && first.is_pinned(super::FILES) && !first.is_new("a"));
    let mut memory = Memory { known: Some(Vec::new()), ..Memory::default() };
    for path in [&first.pinned[..], &["b".into()]].concat() {
        memory.pin(&path, false);
    }
    // Wer alles löst, bekommt nicht beim nächsten Mal wieder alles.
    assert!(memory.pinned.is_empty() && Memory::read(memory.lines()) == memory);
    (memory.tray, memory.listed) = (["x".into()].into(), true);
    assert!(Memory::read(memory.lines()) == memory);
    memory.pin("b|c", true);
    memory.pin("", true);
    memory.sort("", Group::Coding);
    memory.sort("B|c", Group::Media);
    memory.sort("b|c", Group::Office);
    assert!(memory.is_new("a") && !memory.is_new(""));
    memory.using(5, "a");
    memory.using(7, "");
    memory.using(9, "A");
    assert!(!memory.is_new("a") && memory.used == [(9, "A".into()), (7, "".into())] && memory.groups.len() == 2 && memory.group("b|C") == Some(Group::Office));
    memory.tiles = Some(Vec::new());
    memory.ran("Konsole", "cmd");
    memory.ran("Ordner", "a|b");
    memory.ran("Konsole", "CMD");
    assert!(memory.runs == ["Konsole|CMD", "Ordner|a|b"]);
    assert!(Memory::read(memory.lines()) == memory, "{memory:?}");
    // Von Hand Verändertes stört nicht.
    let odd = Memory::read([Some(Vec::new()), Some(["Spiele|x".into(), "Büro".into()].into()), Some(["|x".into(), "x|y".into(), "3".into(), "3|".into()].into()), None, None, None, None,
        Some(["Dock|a".into(), "A".into(), "b".into(), "Konsole".into()].into()), None]);
    assert!(odd.groups.is_empty() && odd.used == [(3, "".into())]);
    // The taskbar: nothing twice, and the order is the one of the user.
    let mut bar = odd;
    let names = |memory: &Memory| memory.bar.iter().map(|pin| format!("{}{}", pin.path, if pin.docked { "*" } else { "" })).collect::<Vec<_>>().join(" ");
    assert!(names(&bar) == "a* b " && names(&first).matches('*').count() == 4, "{}", names(&bar));
    bar.refuse("c");
    bar.refuse("C");
    bar.pin_bar("A", true);
    bar.pin_bar("d", true);
    bar.move_pin("D", "a");
    assert!(names(&bar) == "b  d a" && bar.never == ["c"] && Memory::read(bar.lines()) == bar, "{}", names(&bar));
    bar.move_pin("d", "");
    bar.pin_bar("B", false);
    bar.pin_bar("c", true);
    assert!(names(&bar) == "d  a c" && bar.never.is_empty(), "{}", names(&bar));
    ["a", "", "d", "c"].iter().for_each(|path| bar.pin_bar(path, false));
    assert!(bar.bar.is_empty() && Memory::read(bar.lines()).bar.is_empty());
}
