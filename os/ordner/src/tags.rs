// SPDX-License-Identifier: GPL-2.0-or-later
//! Tags für Dateien und Ordner: welche es gibt und was sie tragen. FAT32 hat keinen Platz dafür, deshalb stehen sie in einer eigenen Liste.
//! Sie ist eine Textdatei, eine Zeile je Tag (`t`) und je Datei (`f`), die Teile mit Tabulator getrennt.
use crate::{names, Path};
use alloc::{collections::BTreeMap, format, string::{String, ToString}, vec::Vec};

const HEAD: &str = "NyuOS-Tags 1";
/// Länger wird kein Name, sonst passt er in keine Spalte.
pub const LONGEST: usize = 40;
/// Neue Tags bekommen reihum eine davon.
pub const COLORS: [u32; 9] = [0xe0922f, 0x3f86dc, 0x8a5ce6, 0x2a9db4, 0x5aa869, 0xd94c55, 0x7c7a86, 0xd9683c, 0xa87a3e];
/// Damit geht es los, solange es noch keine eigene Liste gibt.
const FIRST: [&str; 5] = ["Wichtig", "Arbeit", "Zuhause", "Rechnung", "Archiv"];
const FIRST_COLORS: [usize; 5] = [5, 1, 4, 0, 6];

#[derive(Clone, Debug, PartialEq)]
pub struct Tag {
    pub name: String,
    pub color: u32,
}
#[derive(Clone, Debug, PartialEq)]
struct Item {
    path: String,
    tags: Vec<String>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Tags {
    pub all: Vec<Tag>,
    /// Schlüssel ist der Pfad klein geschrieben. So stehen die Dateien eines Ordners beieinander.
    items: BTreeMap<String, Item>,
}
impl Default for Tags {
    fn default() -> Self {
        let all = FIRST.into_iter().zip(FIRST_COLORS).map(|(name, color)| Tag { name: name.into(), color: COLORS[color] }).collect();
        Tags { all, items: BTreeMap::new() }
    }
}
fn folded(text: &str) -> String {
    text.chars().flat_map(char::to_lowercase).collect()
}
fn key(path: &str) -> String {
    folded(path.strip_suffix('\\').filter(|short| short.len() > 2).unwrap_or(path))
}
/// Im Papierkorb behält eine Datei ihre Tags, finden soll man sie darüber nicht mehr.
fn thrown(key: &str) -> bool {
    key.get(1..).is_some_and(|rest| rest.starts_with(":\\$recycle.bin\\"))
}
/// So, wie ein Name in der Liste stehen darf. Leerzeichen gehen, in der Suche schreibt man dafür einen Unterstrich.
pub fn cleaned(name: &str) -> Option<String> {
    let name: String = name.trim().trim_start_matches('#').chars().filter(|c| !c.is_control()).take(LONGEST).collect();
    let name = name.trim();
    (!name.is_empty()).then(|| name.into())
}

impl Tags {
    /// `None`: Das ist keine solche Liste. Dann darf sie auch niemand überschreiben.
    pub fn read(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        if lines.next()?.trim_start_matches('\u{feff}') != HEAD {
            return None;
        }
        let mut tags = Tags { all: Vec::new(), items: BTreeMap::new() };
        for line in lines {
            let mut parts = line.split('\t');
            match (parts.next(), parts.next()) {
                (Some("t"), Some(name)) => {
                    let color = parts.next().and_then(|color| u32::from_str_radix(color, 16).ok()).unwrap_or(COLORS[6]) & 0xff_ffff;
                    if let Some(name) = cleaned(name).filter(|name| tags.position(name).is_none()) {
                        tags.all.push(Tag { name, color });
                    }
                }
                (Some("f"), Some(path)) if !path.is_empty() => for name in parts {
                    if let Some(name) = cleaned(name) {
                        tags.give(path, &name);
                    }
                },
                _ => {}
            }
        }
        Some(tags)
    }
    pub fn write(&self) -> String {
        let mut out = format!("{HEAD}\n");
        for tag in &self.all {
            out += &format!("t\t{}\t{:06x}\n", tag.name, tag.color);
        }
        for item in self.items.values() {
            out += &format!("f\t{}\t{}\n", item.path, item.tags.join("\t"));
        }
        out
    }
    /// Dieselbe Suche, jeder Tag darin so geschrieben, wie er heißt
    pub fn spelled(&self, query: &str) -> String {
        let words = query.split_whitespace().map(|word| {
            let (sign, name) = word.split_at(word.find('#').filter(|&at| at < 2).map_or(0, |at| at + 1));
            let known = if matches!(sign, "#" | "-#") { self.position(&name.replace('_', " ")) } else { None };
            known.map_or(word.into(), |at| format!("{}{}", sign.trim_end_matches('#'), searched(&self.all[at].name)))
        });
        words.collect::<Vec<_>>().join(" ")
    }
    pub fn position(&self, name: &str) -> Option<usize> {
        let name = folded(name);
        self.all.iter().position(|tag| folded(&tag.name) == name)
    }
    pub fn is_unused(&self) -> bool {
        self.items.is_empty()
    }
    /// Die Tags einer Datei, in der Reihenfolge, in der sie dazukamen
    pub fn of(&self, path: &str) -> Vec<&Tag> {
        let item = self.items.get(&key(path));
        item.into_iter().flat_map(|item| &item.tags).filter_map(|name| self.position(name)).map(|at| &self.all[at]).collect()
    }
    pub fn has(&self, path: &str, name: &str) -> bool {
        let name = folded(name);
        self.items.get(&key(path)).is_some_and(|item| item.tags.iter().any(|tag| folded(tag) == name))
    }
    /// Legt einen Tag an und nennt ihn, wie er schon heißt, wenn es ihn gibt.
    pub fn add(&mut self, name: &str) -> Option<String> {
        let name = cleaned(name)?;
        if let Some(at) = self.position(&name) {
            return Some(self.all[at].name.clone());
        }
        // Die Farbe, die es bisher am seltensten gibt
        let color = COLORS.into_iter().min_by_key(|&color| self.all.iter().filter(|tag| tag.color == color).count()).unwrap_or(COLORS[0]);
        self.all.push(Tag { name: name.clone(), color });
        Some(name)
    }
    pub fn give(&mut self, path: &str, name: &str) {
        let Some(name) = self.add(name) else { return };
        if path.contains(['\t', '\n', '\r']) || self.has(path, &name) {
            return;
        }
        self.items.entry(key(path)).or_insert_with(|| Item { path: path.into(), tags: Vec::new() }).tags.push(name);
    }
    pub fn take(&mut self, path: &str, name: &str) {
        let (key, name) = (key(path), folded(name));
        if let Some(item) = self.items.get_mut(&key) {
            item.tags.retain(|tag| folded(tag) != name);
            if item.tags.is_empty() {
                self.items.remove(&key);
            }
        }
    }
    /// Bei vielen Dateien: Haben ihn alle, geht er überall weg, sonst bekommen ihn alle.
    pub fn switch(&mut self, paths: &[String], name: &str) {
        let all = paths.iter().all(|path| self.has(path, name));
        for path in paths {
            if all { self.take(path, name) } else { self.give(path, name) }
        }
    }
    /// Gibt es den neuen Namen schon, werden beide eins.
    pub fn rename(&mut self, old: &str, new: &str) {
        let (Some(at), Some(new)) = (self.position(old), cleaned(new)) else { return };
        let old = self.all[at].name.clone();
        let new = match self.position(&new).filter(|&other| other != at) {
            Some(other) => {
                let name = self.all[other].name.clone();
                self.all.remove(at);
                name
            }
            None => {
                self.all[at].name = new.clone();
                new
            }
        };
        for item in self.items.values_mut() {
            let Some(at) = item.tags.iter().position(|tag| folded(tag) == folded(&old)) else { continue };
            item.tags[at] = new.clone();
            let mut seen = false;
            item.tags.retain(|tag| folded(tag) != folded(&new) || !core::mem::replace(&mut seen, true));
        }
    }
    pub fn delete(&mut self, name: &str) {
        let Some(at) = self.position(name) else { return };
        self.all.remove(at);
        let name = folded(name);
        self.items.retain(|_, item| {
            item.tags.retain(|tag| folded(tag) != name);
            !item.tags.is_empty()
        });
    }
    pub fn count(&self, name: &str) -> usize {
        let name = folded(name);
        self.items.iter().filter(|(path, item)| !thrown(path) && item.tags.iter().any(|tag| folded(tag) == name)).count()
    }
    /// Alles in diesem Ordner und er selbst
    fn below(&self, folder: &str) -> Vec<String> {
        let folder = key(folder);
        let start = format!("{}\\", folder.trim_end_matches('\\'));
        let inner = self.items.range(start.clone()..).map(|one| one.0).take_while(|path| path.starts_with(&start));
        self.items.get_key_value(&folder).map(|one| one.0).into_iter().chain(inner).cloned().collect()
    }
    /// Eine Datei oder ein Ordner heißt jetzt anders oder liegt woanders.
    pub fn moved(&mut self, from: &str, to: &str) {
        self.bring(from, to, false);
    }
    pub fn copied(&mut self, from: &str, to: &str) {
        self.bring(from, to, true);
    }
    fn bring(&mut self, from: &str, to: &str, keeps: bool) {
        let found = self.below(from);
        let items: Vec<Item> = found.iter().filter_map(|key| if keeps { self.items.get(key).cloned() } else { self.items.remove(key) }).collect();
        let (long, to) = (from.trim_end_matches('\\').encode_utf16().count(), to.trim_end_matches('\\'));
        for item in items {
            // Klein geschrieben kann ein Name mehr oder weniger Zeichen haben, deshalb zählt der echte Pfad.
            let rest: Vec<u16> = item.path.encode_utf16().skip(long).collect();
            let path = format!("{to}{}", String::from_utf16_lossy(&rest));
            self.items.insert(key(&path), Item { path, tags: item.tags });
        }
    }
    /// Endgültig gelöscht
    pub fn gone(&mut self, path: &str) {
        for key in self.below(path) {
            self.items.remove(&key);
        }
    }
    /// Pfade, für die diese Suche passt
    pub fn matching(&self, query: &Query) -> Vec<Path> {
        self.items.iter().filter(|(path, item)| {
            let name = item.path.rsplit('\\').next().unwrap_or("");
            !thrown(path) && query.passes(name, item.tags.iter().map(String::as_str))
        }).map(|one| names::units(&one.1.path)).collect()
    }
    /// Tags, die zu einem angefangenen Namen passen: erst die, die so anfangen, dann die mit ihm darin
    pub fn suggested(&self, start: &str) -> Vec<&Tag> {
        let start = folded(start.trim().trim_start_matches('#')).replace('_', " ");
        let (mut first, mut later) = (Vec::new(), Vec::new());
        for tag in &self.all {
            let name = folded(&tag.name);
            if name.starts_with(&start) { first.push(tag) } else if name.contains(&start) { later.push(tag) }
        }
        first.extend(later);
        first
    }
}
/// `#rechnung router -#archiv`: Tags und Wörter im Namen. Alles muss passen.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Query {
    pub with: Vec<String>,
    pub without: Vec<String>,
    words: Vec<String>,
}
impl Query {
    /// `None`: Kein Tag dabei, dann ist es eine gewöhnliche Suche.
    pub fn read(text: &str) -> Option<Self> {
        let mut query = Query::default();
        for word in text.split_whitespace() {
            let name = |word: &str| folded(word).replace('_', " ");
            match (word.strip_prefix('#'), word.strip_prefix("-#")) {
                (Some(tag), _) if !tag.is_empty() => query.with.push(name(tag)),
                (_, Some(tag)) if !tag.is_empty() => query.without.push(name(tag)),
                (Some(_), _) | (_, Some(_)) => {}
                _ => query.words.push(folded(word)),
            }
        }
        (!query.with.is_empty() || !query.without.is_empty()).then_some(query)
    }
    /// Passt eine Datei mit diesem Namen und diesen Tags?
    pub fn passes<'a>(&self, name: &str, tags: impl Iterator<Item = &'a str>) -> bool {
        let tags: Vec<String> = tags.map(folded).collect();
        self.with.iter().all(|tag| tags.contains(tag)) && !self.without.iter().any(|tag| tags.contains(tag)) && self.fits(name)
    }
    pub fn fits(&self, name: &str) -> bool {
        let name = folded(name);
        self.words.iter().all(|word| name.contains(word.as_str()))
    }
}
/// Eine Suche zum Lesen: `Rechnung ohne Archiv router`
pub fn title(query: &str) -> String {
    let words = query.split_whitespace().map(|word| match (word.strip_prefix('#'), word.strip_prefix("-#")) {
        (Some(tag), _) => tag.replace('_', " "),
        (_, Some(tag)) => format!("ohne {}", tag.replace('_', " ")),
        _ => word.into(),
    });
    words.collect::<Vec<_>>().join(" ")
}
/// So schreibt man diesen Tag in die Suche.
pub fn searched(name: &str) -> String {
    format!("#{}", name.to_string().replace(' ', "_"))
}
