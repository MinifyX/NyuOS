// SPDX-License-Identifier: GPL-2.0-or-later
//! Was sich das Startmenü für einen Benutzer merkt. Es steht in seiner Registry, gelesen und geschrieben wird es in `shell::memory`.
use super::groups::Group;
use alloc::{format, string::String, vec::Vec};

/// Unter diesen Namen steht es dort, jedes als Liste von Texten.
pub const VALUES: [&str; 7] = ["Angeheftet", "Kategorien", "Programme", "Bekannt", "Ausgeführt", "Kacheln", "Infobereich"];
/// Die Konsole hat keine Datei. Hier heißt sie so, im Menü ist ihr Pfad leer.
const CONSOLE: &str = "Konsole";
/// So viele zuletzt benutzte Programme und so viele bekannte bleiben höchstens stehen.
const MOST_USED: usize = 20;
const MOST_KNOWN: usize = 1000;
const MOST_RUNS: usize = 20;
const MOST_TRAY: usize = 100;
/// Steht vor den Programmen im Infobereich, wenn sie dort untereinander stehen sollen.
const LISTED: &str = "Liste";
/// Steht dort statt der Kacheln, denn eine leere Liste heißt, dass keine da ist.
const FACTORY: &str = "Ab Werk";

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
}
impl Default for Memory {
    fn default() -> Self {
        let pinned = ["", super::FILES, super::SETTINGS, super::MONITOR].map(String::from);
        Memory { pinned: pinned.into(), groups: Vec::new(), used: Vec::new(), known: None, runs: Vec::new(), tiles: None, tray: Vec::new(), listed: false }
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
    pub fn read(values: [Option<Vec<String>>; 7]) -> Self {
        let [pinned, groups, used, known, runs, tiles, tray] = values;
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
        Memory { pinned: pinned.map_or(Memory::default().pinned, list), groups: groups.collect(), used, known: known.map(list), runs, tiles: tiles.filter(|tiles| tiles.first().is_none_or(|first| first != FACTORY)), tray, listed }
    }
    /// Umkehrung von `read`
    pub fn lines(&self) -> [Option<Vec<String>>; 7] {
        let list = |paths: &Vec<String>| paths.iter().map(|path| outside(path)).collect();
        [Some(list(&self.pinned)), Some(self.groups.iter().map(|(path, group)| format!("{}|{}", group.name(), outside(path))).collect()),
            Some(self.used.iter().map(|(time, path)| format!("{time}|{}", outside(path))).collect()), self.known.as_ref().map(list), Some(self.runs.clone()),
            Some(self.tiles.clone().unwrap_or_else(|| [FACTORY.into()].into())),
            Some(core::iter::once(if self.listed { LISTED } else { "Kacheln" }.into()).chain(self.tray.iter().cloned()).collect())]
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
    let first = Memory::read([None, None, None, None, None, None, None]);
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
    let odd = Memory::read([Some(Vec::new()), Some(["Spiele|x".into(), "Büro".into()].into()), Some(["|x".into(), "x|y".into(), "3".into(), "3|".into()].into()), None, None, None, None]);
    assert!(odd.groups.is_empty() && odd.used == [(3, "".into())]);
}
