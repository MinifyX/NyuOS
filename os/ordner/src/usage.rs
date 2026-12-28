// SPDX-License-Identifier: GPL-2.0-or-later
//! Was auf einem Laufwerk wie viel Platz braucht: ein Baum, der beim Zählen wächst (`Tree`), und was davon gerade
//! aufgeklappt und gewählt ist (`View`). Beides ohne Fenster und ohne Datenträger, den liest der Aufrufer.
use crate::{names, Path};
use alloc::{collections::{BTreeMap, BTreeSet}, string::String, vec::Vec};
use core::cmp::Reverse;

/// Der Ordner ganz oben
pub const ROOT: u32 = 0;
/// So viele Einträge eines Ordners stehen einzeln da, die größten. Alles andere ist zusammen „Weitere“.
pub const SINGLE: usize = 7;
/// So viele zeigt die Suche, und so viele kommen, wenn man „Weitere“ aufklappt. Die größten zuerst.
pub const HITS: usize = 500;

const FOLDER: u8 = 1;
const LINK: u8 = 2;
/// Ließ sich nicht oder nicht ganz lesen
const CLOSED: u8 = 4;
const GONE: u8 = 8;
/// Versteckt oder vom System
const QUIET: u8 = 16;

/// Ein Eintrag, wie ihn der Datenträger nennt. `size` ist der belegte Platz.
#[derive(Clone, Copy, Default)]
pub struct Entry<'a> {
    pub name: &'a [u16],
    pub size: u64,
    pub folder: bool,
    pub link: bool,
    pub quiet: bool,
}
/// Was darin liegt, steht hintereinander ab `first`. So kostet eine Datei nur diese 32 Bytes und ihren Namen.
struct Node {
    size: u64,
    name: u32,
    up: u32,
    first: u32,
    count: u32,
    files: u32,
    length: u16,
    flags: u8,
}
/// Was in einem Ordner gemeint ist: er selbst oder etwas darin, das nur zusammen dasteht
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Part {
    One,
    /// Alle Dateien direkt darin, wenn es dort auch Ordner gibt
    Files,
    /// „Weitere“, alles hinter den größten Einträgen
    Small,
    /// Dasselbe, wenn nur Dateien dastehen
    SmallFiles,
    /// Was auch dann noch übrig ist, lässt sich nicht aufklappen.
    Rest,
}
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Id {
    pub node: u32,
    pub part: Part,
}
impl Id {
    pub const ROOT: Id = Id::one(ROOT);
    pub const fn one(node: u32) -> Id {
        Id { node, part: Part::One }
    }
}
/// Eine Zeile oder Kachel
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Item {
    pub id: Id,
    pub size: u64,
    /// So viele Einträge stehen dahinter, bei einem einzelnen 1.
    pub count: u32,
    pub files: u32,
}
/// Wozu etwas gehört, danach richten sich Farbe und Übersicht.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Own,
    Programs,
    Loads,
    System,
    Bin,
}
pub struct Tree {
    nodes: Vec<Node>,
    names: Vec<u16>,
    /// Bis hier sind alle Ordner gelesen.
    read: usize,
    /// Mehr Einträge merkt er sich nicht. Weitere Dateien zählen nur noch bei ihrem Ordner.
    most: usize,
    /// Ihre Zahl und Größe
    lost: BTreeMap<u32, (u32, u64)>,
    /// So viele Ordner ließen sich nicht lesen.
    pub closed: u32,
}
impl Tree {
    /// `root` ist der Pfad des Laufwerks, etwa `C:\`.
    pub fn new(root: &[u16], most: usize) -> Self {
        let node = Node { size: 0, name: 0, up: ROOT, first: 0, count: 0, files: 0, length: root.len() as u16, flags: FOLDER };
        Tree { nodes: [node].into(), names: root.to_vec(), read: 0, most, lost: BTreeMap::new(), closed: 0 }
    }
    /// Der nächste Ordner zum Lesen. Danach kommt jeder seiner Einträge mit `put`. Die oberen sind zuerst dran.
    pub fn next(&mut self) -> Option<(u32, Path)> {
        let at = self.read + self.nodes.get(self.read..)?.iter().position(|node| node.flags & (FOLDER | LINK | GONE) == FOLDER)?;
        self.read = at + 1;
        self.nodes[at].first = self.nodes.len() as u32;
        Some((at as u32, self.path(at as u32)))
    }
    pub fn put(&mut self, folder: u32, entry: Entry) {
        // Ein Verweis belegt hier nichts. Was dahinter liegt, zählt dort, so dreht sich auch nichts im Kreis.
        let size = if entry.link { 0 } else { entry.size };
        let files = u32::from(!entry.folder);
        if entry.folder || self.nodes.len() < self.most {
            let flags = [(entry.folder, FOLDER), (entry.link, LINK), (entry.quiet, QUIET)].iter().map(|&(on, flag)| if on { flag } else { 0 }).sum();
            let name = self.names.len() as u32;
            self.names.extend_from_slice(entry.name);
            self.nodes.push(Node { size, name, up: folder, first: 0, count: 0, files, length: entry.name.len() as u16, flags });
            self.nodes[folder as usize].count += 1;
        } else {
            let lost = self.lost.entry(folder).or_default();
            *lost = (lost.0 + files, lost.1 + size);
        }
        self.climb(folder, |node| {
            node.size = node.size.saturating_add(size);
            node.files += files;
        });
    }
    /// Der Ordner ließ sich nicht oder nicht ganz lesen.
    pub fn fail(&mut self, folder: u32) {
        self.nodes[folder as usize].flags |= CLOSED;
        self.closed += 1;
    }
    /// Gelöscht: Alles darüber wird kleiner.
    pub fn remove(&mut self, node: u32) {
        let (gone, files) = (self.size(node), self.files(node));
        if node == ROOT || self.is(node, GONE) {
            return;
        }
        self.nodes[node as usize].flags |= GONE;
        self.climb(self.up(node), |node| (node.size, node.files) = (node.size.saturating_sub(gone), node.files.saturating_sub(files)));
    }
    fn climb(&mut self, mut at: u32, work: impl Fn(&mut Node)) {
        loop {
            work(&mut self.nodes[at as usize]);
            if at == ROOT {
                return;
            }
            at = self.up(at);
        }
    }
    fn is(&self, node: u32, flag: u8) -> bool {
        self.nodes[node as usize].flags & flag != 0
    }
    pub fn up(&self, node: u32) -> u32 {
        self.nodes[node as usize].up
    }
    pub fn size(&self, node: u32) -> u64 {
        self.nodes[node as usize].size
    }
    pub fn files(&self, node: u32) -> u32 {
        self.nodes[node as usize].files
    }
    pub fn is_folder(&self, node: u32) -> bool {
        self.is(node, FOLDER)
    }
    pub fn is_link(&self, node: u32) -> bool {
        self.is(node, LINK)
    }
    pub fn is_closed(&self, node: u32) -> bool {
        self.is(node, CLOSED)
    }
    /// Merkt er sich nicht mehr jede Datei?
    pub fn is_full(&self) -> bool {
        !self.lost.is_empty()
    }
    pub fn name(&self, node: u32) -> &[u16] {
        let node = &self.nodes[node as usize];
        &self.names[node.name as usize..][..node.length.into()]
    }
    pub fn path(&self, mut node: u32) -> Path {
        let mut parts = Vec::new();
        while node != ROOT {
            parts.push(node);
            node = self.up(node);
        }
        parts.iter().rev().fold(self.name(ROOT).to_vec(), |path, &part| names::join(&path, self.name(part)))
    }
    pub fn find(&self, path: &[u16]) -> Option<u32> {
        let rest = path.strip_prefix(self.name(ROOT))?;
        rest.split(|&unit| unit == u16::from(b'\\')).filter(|part| !part.is_empty())
            .try_fold(ROOT, |folder, part| self.inside(folder).find(|&one| self.name(one) == part))
    }
    fn inside(&self, folder: u32) -> impl Iterator<Item = u32> + '_ {
        let node = &self.nodes[folder as usize];
        (node.first..node.first + node.count).filter(|&one| !self.is(one, GONE))
    }
    fn has_inside(&self, node: u32) -> bool {
        self.is(node, FOLDER) && (self.inside(node).next().is_some() || self.lost.contains_key(&node))
    }
    /// Ein Eintrag für sich
    pub fn item(&self, node: u32) -> Item {
        Item { id: Id::one(node), size: self.size(node), count: 1, files: self.files(node) }
    }
    /// Was darin steht, das Größte oben und „Weitere“ zuletzt. Neben Ordnern sind die Dateien eine einzige Zeile.
    pub fn contents(&self, id: Id) -> Vec<Item> {
        if id.part == Part::Rest || !self.is(id.node, FOLDER) {
            return Vec::new();
        }
        let more = matches!(id.part, Part::Small | Part::SmallFiles);
        let (folders, mut single): (Vec<u32>, Vec<u32>) = self.inside(id.node).partition(|&one| self.is(one, FOLDER));
        let (mut count, mut size) = self.lost.get(&id.node).copied().unwrap_or_default();
        let mut all: Vec<Item>;
        let only_files = matches!(id.part, Part::Files | Part::SmallFiles) || folders.is_empty();
        if only_files {
            all = single.into_iter().map(|one| self.item(one)).collect();
        } else {
            all = folders.into_iter().map(|one| self.item(one)).collect();
            if single.len() + count as usize > 1 {
                count += single.len() as u32;
                size += single.drain(..).map(|one| self.size(one)).sum::<u64>();
                all.push(Item { id: Id { node: id.node, part: Part::Files }, size, count, files: count });
            }
            all.extend(single.into_iter().map(|one| self.item(one)));
            (count, size) = (0, 0);
        }
        let mut files = count;
        // Sortiert wird nur, was zu sehen ist. Ein Ordner kann hunderttausend Dateien haben.
        let largest = |all: &mut Vec<Item>, most: usize| {
            let by = |a: &Item, b: &Item| (b.size, a.id).cmp(&(a.size, b.id));
            if all.len() > most {
                all.select_nth_unstable_by(most, by);
            }
            all.split_off(most.min(all.len()))
        };
        let mut rest = largest(&mut all, SINGLE);
        if more {
            all = rest;
            rest = largest(&mut all, HITS);
        } else if rest.len() == 1 && count == 0 {
            // Einer allein braucht keine Zusammenfassung.
            all.append(&mut rest);
        }
        all.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| names::order(self.name(a.id.node), self.name(b.id.node))).then(a.id.cmp(&b.id)));
        for one in &rest {
            (count, size, files) = (count + 1, size + one.size, files + one.files);
        }
        if count > 0 {
            let part = if more { Part::Rest } else if only_files { Part::SmallFiles } else { Part::Small };
            all.push(Item { id: Id { node: id.node, part }, size, count, files });
        }
        all
    }
    /// Lässt sich hineingehen?
    pub fn can_enter(&self, id: Id) -> bool {
        id.part == Part::Files || id.part == Part::One && self.has_inside(id.node)
    }
    /// Das Innerste, was `has` kennt und worin `id` steckt, am liebsten `id` selbst
    pub fn nearest(&self, id: Id, has: impl Fn(Id) -> bool) -> Option<Id> {
        let (mut folder, mut parts): (u32, &[Part]) = (id.node, match id.part {
            Part::One => &[Part::One],
            Part::Files => &[Part::Files, Part::Small, Part::One],
            Part::SmallFiles | Part::Rest => &[Part::SmallFiles, Part::Files, Part::Small, Part::One],
            Part::Small => &[Part::Small, Part::One],
        });
        loop {
            let hit = parts.iter().map(|&part| Id { node: folder, part }).find(|&id| has(id));
            if hit.is_some() || folder == ROOT {
                return hit;
            }
            parts = if self.is(folder, FOLDER) { &[Part::Small, Part::One] } else { &[Part::SmallFiles, Part::Files, Part::Small, Part::One] };
            folder = self.up(folder);
        }
    }
    /// Welche Einträge es gibt und welche davon unter `top` liegen. Was darin liegt, steht immer weiter hinten.
    fn under(&self, top: Id) -> Vec<bool> {
        let mut under: Vec<bool> = Vec::with_capacity(self.nodes.len());
        for (at, node) in self.nodes.iter().enumerate() {
            let inside = if at as u32 == top.node { true } else if top.part == Part::One { at > 0 && under[node.up as usize] } else { at > 0 && node.up == top.node && node.flags & FOLDER == 0 };
            under.push(inside && node.flags & GONE == 0);
        }
        under
    }
    /// Alle Dateien unter `top`
    fn files_under(&self, top: Id) -> impl Iterator<Item = u32> + '_ {
        self.under(top).into_iter().enumerate().filter(|one| one.1).map(|one| one.0 as u32).filter(|&one| !self.is(one, FOLDER))
    }
    /// Größe und Zahl der Dateien unter `top` nach Art. `kind` macht aus einem Namen ihre Stelle, die letzte ist für alles Übrige.
    pub fn sums<const N: usize>(&self, top: Id, kind: impl Fn(&[u16]) -> usize) -> [(u64, u32); N] {
        let mut all = [(0, 0); N];
        let mut add = |at: usize, size: u64, files: u32| all[at] = (all[at].0 + size, all[at].1 + files);
        for one in self.files_under(top) {
            add(kind(self.name(one)), self.size(one), 1);
        }
        let under = self.under(top);
        for (&folder, &(files, size)) in self.lost.iter().filter(|lost| under[*lost.0 as usize]) {
            if top.part == Part::One || folder == top.node {
                add(N - 1, size, files);
            }
        }
        all
    }
    /// Die größten Dateien unter `top`
    pub fn largest(&self, top: Id, most: usize) -> Vec<u32> {
        let mut all: Vec<u32> = self.files_under(top).collect();
        let by = |&a: &u32, &b: &u32| (self.size(b), a).cmp(&(self.size(a), b));
        if all.len() > most {
            all.select_nth_unstable_by(most, by);
            all.truncate(most);
        }
        all.sort_by(by);
        all
    }
    /// Wozu etwas gehört, entscheidet der Ordner ganz oben.
    pub fn kind(&self, mut node: u32) -> Kind {
        while node != ROOT && self.up(node) != ROOT {
            node = self.up(node);
        }
        match &names::text(self.name(node)).to_lowercase()[..] {
            "benutzer" | "users" => Kind::Own,
            "programme" | "programme (x86)" | "program files" | "program files (x86)" | "programdata" => Kind::Programs,
            "$recycle.bin" => Kind::Bin,
            "windows" => Kind::System,
            _ if node == ROOT || self.is(node, QUIET) => Kind::System,
            _ => Kind::Own,
        }
    }
    /// Wie viel jede Art belegt und in welchem Ordner am meisten davon liegt
    pub fn kinds(&self) -> [(Kind, u64, u32); 5] {
        let mut all = [Kind::Own, Kind::Programs, Kind::Loads, Kind::System, Kind::Bin].map(|kind| (kind, 0, ROOT));
        let mut largest = [0; 5];
        let mut add = |kind: Kind, size: u64, node: u32| {
            let at = kind as usize;
            all[at].1 += size;
            if size > largest[at] {
                (largest[at], all[at].2) = (size, node);
            }
        };
        for top in self.inside(ROOT) {
            let (kind, mut size) = (self.kind(top), self.size(top));
            if kind == Kind::Own && matches!(&names::text(self.name(top)).to_lowercase()[..], "benutzer" | "users") {
                for one in self.inside(top).flat_map(|user| self.inside(user)) {
                    let other = match &names::text(self.name(one)).to_lowercase()[..] {
                        "downloads" => Kind::Loads,
                        "appdata" => Kind::Programs,
                        "registry" => Kind::System,
                        _ => continue,
                    };
                    size -= self.size(one);
                    add(other, self.size(one), one);
                }
            }
            add(kind, size, top);
        }
        all
    }
}

/// Eine sichtbare Zeile
#[derive(Clone, Copy)]
pub struct Row {
    pub item: Item,
    pub depth: u32,
    /// Unter dem wievielten Eintrag der obersten Ebene sie steht, danach richtet sich die Farbe.
    pub group: usize,
}
/// Tasten wie in der Baumansicht von Windows
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Key {
    Up,
    Down,
    /// Zuklappen, sonst zum Ordner darüber
    Left,
    /// Aufklappen, sonst zum ersten Eintrag darin
    Right,
    First,
    Last,
    PageUp,
    PageDown,
    Open,
    Close,
    /// Alles darunter aufklappen
    OpenAll,
}
#[derive(Default)]
pub struct View {
    pub rows: Vec<Row>,
    /// Was in dem Ordner steht, um den es gerade geht. Eine Farbe je Eintrag
    pub tops: Vec<Item>,
    /// Der Ordner, in den jemand hineingegangen ist, und die davor. Leer ist das ganze Laufwerk.
    way: Vec<(Path, Part)>,
    open: BTreeSet<Id>,
    pub selected: Option<Id>,
    /// Nach dem erneuten Zählen: was vorher offen und gewählt war
    before: BTreeSet<(Path, Part)>,
    wanted: Option<(Path, Part)>,
    /// Es kommt nichts mehr dazu.
    whole: bool,
    words: Vec<String>,
}
impl View {
    /// Der Ordner, um den es gerade geht
    pub fn top(&self, tree: &Tree) -> Id {
        self.way.last().and_then(|(path, part)| Some(Id { node: tree.find(path)?, part: *part })).unwrap_or(Id::ROOT)
    }
    /// Stellt die Zeilen neu auf, nach jeder Änderung am Baum oder hier.
    pub fn refresh(&mut self, tree: &Tree) {
        while self.whole && self.way.last().is_some_and(|(path, _)| tree.find(path).is_none()) {
            self.way.pop();
        }
        let open = &mut self.open;
        self.before.retain(|(path, part)| match tree.find(path) {
            Some(node) => !open.insert(Id { node, part: *part }),
            None => true,
        });
        if let Some(node) = self.wanted.as_ref().and_then(|wanted| tree.find(&wanted.0)) {
            self.selected = self.wanted.take().map(|(_, part)| Id { node, part });
        }
        let top = self.top(tree);
        self.tops = tree.contents(top);
        self.rows.clear();
        if self.words.is_empty() {
            let mut waiting: Vec<Row> = self.tops.iter().enumerate().rev().map(|(group, &item)| Row { item, depth: 0, group }).collect();
            while let Some(row) = waiting.pop() {
                self.rows.push(row);
                if self.open.contains(&row.item.id) {
                    waiting.extend(tree.contents(row.item.id).into_iter().rev().map(|item| Row { item, depth: row.depth + 1, group: row.group }));
                }
            }
        } else {
            let mut name = String::new();
            let mut hits: Vec<u32> = tree.under(top).into_iter().enumerate().filter(|one| one.1).map(|one| one.0 as u32).filter(|&node| {
                name.clear();
                name.extend(char::decode_utf16(tree.name(node).iter().copied()).flat_map(|c| c.unwrap_or('\u{fffd}').to_lowercase()));
                node != top.node && self.words.iter().all(|word| name.contains(&word[..]))
            }).collect();
            hits.sort_by_key(|&node| Reverse(tree.size(node)));
            let group = |id: Id| tree.nearest(id, |id| self.tops.iter().any(|item| item.id == id)).and_then(|id| self.tops.iter().position(|item| item.id == id));
            self.rows.extend(hits.into_iter().take(HITS).map(|node| Row { item: tree.item(node), depth: 0, group: group(Id::one(node)).unwrap_or(SINGLE) }));
        }
        // Was gelöscht ist oder woanders liegt, kann nicht gewählt sein. Dann ist es der Ordner, in dem es lag.
        while let Some(id) = self.selected {
            let gone = (id.node != ROOT).then(|| self.lies_in_gone(tree, id.node)).flatten();
            let inside = tree.nearest(id, |one| one == top).is_some() && id != top;
            match gone {
                Some(folder) => self.selected = Some(Id::one(folder)),
                None if inside => return,
                None => self.selected = None,
            }
        }
    }
    /// Ist es oder ein Ordner darüber gelöscht, kommt der erste, den es noch gibt.
    fn lies_in_gone(&self, tree: &Tree, node: u32) -> Option<u32> {
        let (mut at, mut found) = (node, None);
        while at != ROOT {
            if tree.is(at, GONE) {
                found = Some(tree.up(at));
            }
            at = tree.up(at);
        }
        found
    }
    /// Gleich wird neu gezählt: Merkt sich Offenes und Gewähltes über den Pfad.
    pub fn restart(&mut self, old: &Tree) {
        self.before.extend(self.open.iter().map(|id| (old.path(id.node), id.part)));
        if let Some(id) = self.selected {
            self.wanted = Some((old.path(id.node), id.part));
        }
        self.open.clear();
        (self.selected, self.whole) = (None, false);
    }
    /// Wählt diesen Pfad, sobald er gezählt ist, und klappt ihn auf.
    pub fn expect(&mut self, path: &[u16]) {
        self.wanted = Some((path.to_vec(), Part::One));
        let mut at = Some(path.to_vec());
        while let Some(path) = at {
            at = names::parent(&path);
            self.before.insert((path, Part::One));
        }
    }
    /// Fertig gezählt: Was bis jetzt nicht wieder da ist, kommt nicht mehr.
    pub fn settle(&mut self) {
        self.before.clear();
        (self.wanted, self.whole) = (None, true);
    }
    /// Zeigt nur noch, was alle diese Wörter im Namen hat, oder ohne Wörter wieder den Baum.
    pub fn search(&mut self, tree: &Tree, text: &str) {
        self.words = text.to_lowercase().split_whitespace().map(String::from).collect();
        match self.selected {
            Some(id) if self.words.is_empty() => self.reveal(tree, id),
            _ => {
                // Gewählt bliebe sonst etwas, das nicht mehr dasteht, und Löschen träfe es.
                self.selected = None;
                self.refresh(tree);
            }
        }
    }
    /// Geht hinein. `false`, wenn darin nichts ist
    pub fn enter(&mut self, tree: &Tree, id: Id) -> bool {
        let can = tree.can_enter(id);
        if can {
            self.words.clear();
            self.way.push((tree.path(id.node), id.part));
            self.selected = None;
            self.refresh(tree);
        }
        can
    }
    pub fn can_go_back(&self) -> bool {
        !self.way.is_empty()
    }
    /// Zurück dorthin, wo jemand herkam. Gewählt ist dann, worin er war.
    pub fn back(&mut self, tree: &Tree) {
        let old = self.top(tree);
        self.way.pop();
        self.words.clear();
        self.reveal(tree, old);
    }
    /// Zu einem Ordner darüber
    pub fn climb(&mut self, tree: &Tree, to: u32) {
        let (old, path) = (self.top(tree), tree.path(to));
        while self.way.last().is_some_and(|last| last.1 != Part::One || last.0 != path && names::inside(&path, &last.0)) {
            self.way.pop();
        }
        if to != ROOT && self.way.last().is_none_or(|last| last.0 != path) {
            self.way.push((path, Part::One));
        }
        self.words.clear();
        self.reveal(tree, old);
    }
    pub fn is_searching(&self) -> bool {
        !self.words.is_empty()
    }
    /// Die gewählte Zeile, oder die, in der das Gewählte steckt
    pub fn at(&self, tree: &Tree) -> Option<usize> {
        let id = tree.nearest(self.selected?, |id| self.rows.iter().any(|row| row.item.id == id))?;
        self.rows.iter().position(|row| row.item.id == id)
    }
    pub fn select(&mut self, at: usize) {
        if let Some(row) = self.rows.get(at) {
            (self.selected, self.wanted) = (Some(row.item.id), None);
        }
    }
    /// Wählt etwas aus und klappt alles darüber auf.
    pub fn reveal(&mut self, tree: &Tree, id: Id) {
        self.wanted = None;
        let top = self.top(tree);
        let mut up = if id.part == Part::One && id.node != ROOT { tree.up(id.node) } else { id.node };
        while up != ROOT && Id::one(up) != top {
            self.open.insert(Id::one(up));
            up = tree.up(up);
        }
        self.selected = Some(id);
        self.refresh(tree);
    }
    pub fn can_open(&self, tree: &Tree, row: &Row) -> bool {
        let id = row.item.id;
        !self.is_searching() && match id.part {
            Part::One => tree.has_inside(id.node),
            part => matches!(part, Part::Small | Part::SmallFiles),
        }
    }
    pub fn is_open(&self, row: &Row) -> bool {
        self.open.contains(&row.item.id)
    }
    /// Klappt auf oder zu. `false`, wenn es da nichts zu klappen gibt
    pub fn unfold(&mut self, tree: &Tree, at: usize, open: bool) -> bool {
        let Some(row) = self.rows.get(at).copied().filter(|row| self.can_open(tree, row)) else { return false };
        if open == self.is_open(&row) {
            return false;
        }
        if open {
            self.open.insert(row.item.id);
        } else {
            // Steckt die Auswahl darin, wandert sie hierher.
            if self.at(tree).is_some_and(|chosen| self.rows[at + 1..].iter().take_while(|one| one.depth > row.depth).count() + at >= chosen && chosen > at) {
                self.selected = Some(row.item.id);
            }
            self.open.remove(&row.item.id);
        }
        self.refresh(tree);
        true
    }
    /// `page` ist, wie viele Zeilen zu sehen sind.
    pub fn key(&mut self, tree: &Tree, key: Key, page: usize) {
        let Some(last) = self.rows.len().checked_sub(1) else { return };
        let Some(at) = self.at(tree) else { return self.select(if key == Key::Last { last } else { 0 }) };
        let row = self.rows[at];
        let outer = || self.rows[..at].iter().rposition(|one| one.depth < row.depth).unwrap_or(at);
        let step = page.saturating_sub(1).max(1);
        let to = match key {
            Key::Up => at.saturating_sub(1),
            Key::Down => at + 1,
            Key::First => 0,
            Key::Last => last,
            Key::PageUp => at.saturating_sub(step),
            Key::PageDown => at + step,
            Key::Left => {
                let to = outer();
                if self.unfold(tree, at, false) { at } else { to }
            }
            Key::Right if self.unfold(tree, at, true) => at,
            Key::Right => if self.can_open(tree, &row) { at + 1 } else { at },
            Key::Open | Key::Close => {
                self.unfold(tree, at, key == Key::Open);
                at
            }
            Key::OpenAll => {
                if self.can_open(tree, &row) {
                    self.open.insert(row.item.id);
                    let mut waiting: Vec<u32> = if row.item.id.part == Part::One { [row.item.id.node].into() } else { Vec::new() };
                    while let Some(node) = waiting.pop() {
                        self.open.insert(Id::one(node));
                        waiting.extend(tree.inside(node).filter(|&one| tree.has_inside(one)));
                    }
                    self.refresh(tree);
                }
                at
            }
        };
        self.select(to.min(self.rows.len() - 1));
    }
    /// Getippter Anfang eines Namens: Ein Buchstabe geht zum nächsten Eintrag, der so anfängt, mehrere bleiben, solange es passt.
    pub fn typed(&mut self, tree: &Tree, text: &str) {
        let wanted = names::folded(&names::units(text));
        let from = self.at(tree).map_or(0, |at| at + usize::from(wanted.len() == 1));
        let hit = (0..self.rows.len()).map(|i| (from + i) % self.rows.len())
            .find(|&at| self.rows[at].item.id.part == Part::One && names::folded(tree.name(self.rows[at].item.id.node)).starts_with(&wanted));
        if let Some(hit) = hit {
            self.select(hit);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::names::{text, units};
    use std::collections::BTreeMap;

    /// Pfad ab der Wurzel, Größe. Ordner enden mit `\`, Verweise mit `>`, gesperrte Ordner mit `!`.
    fn disk(all: &[(&str, u64)]) -> BTreeMap<String, Vec<(String, u64)>> {
        let mut folders: BTreeMap<String, Vec<(String, u64)>> = BTreeMap::new();
        for &(path, size) in all {
            let bare = path.strip_suffix('\\').unwrap_or(path);
            let (folder, name) = bare.rsplit_once('\\').unwrap_or(("", bare));
            folders.entry(folder.into()).or_default().push((path[path.len() - name.len() - usize::from(bare != path)..].into(), size));
        }
        folders
    }
    /// Liest den nächsten Ordner ein.
    fn step(tree: &mut Tree, disk: &BTreeMap<String, Vec<(String, u64)>>) -> bool {
        let Some((folder, path)) = tree.next() else { return false };
        let path = text(&path)[3..].to_string();
        if path.ends_with('!') {
            tree.fail(folder);
        }
        for (name, size) in disk.get(&path).into_iter().flatten() {
            let bare = units(name.trim_end_matches(['\\', '>']));
            tree.put(folder, Entry { name: &bare, size: *size, folder: name.ends_with(['\\', '>']), link: name.ends_with('>'), quiet: false });
        }
        true
    }
    fn read(all: &[(&str, u64)]) -> Tree {
        let (disk, mut tree) = (disk(all), Tree::new(&units(r"C:\"), 1000));
        while step(&mut tree, &disk) {}
        tree
    }
    fn called(tree: &Tree, item: &Item) -> String {
        match item.id.part {
            Part::One => text(tree.name(item.id.node)),
            Part::Files => format!("[{} Dateien]", item.count),
            Part::Rest => format!("[Rest {}]", item.count),
            _ => format!("[Weitere {}]", item.count),
        }
    }
    /// Die sichtbaren Zeilen, eingerückt, die gewählte mit `*`
    fn shown(tree: &Tree, view: &View) -> Vec<String> {
        view.rows.iter().enumerate().map(|(at, row)| {
            format!("{}{}{} {}", ".".repeat(row.depth as usize), if view.at(tree) == Some(at) { "*" } else { "" }, called(tree, &row.item), row.item.size)
        }).collect()
    }
    const DISK: &[(&str, u64)] = &[(r"Programme\", 0), (r"Programme\Firefox\", 0), (r"Programme\Firefox\xul.dll", 152), (r"Programme\Firefox\browser\", 0), (r"Programme\Firefox\browser\a.ja", 47),
        (r"Programme\Firefox\a.dll", 10), (r"Programme\Firefox\b.dll", 9), (r"Programme\Firefox\c.dll", 8), (r"Programme\7-Zip\", 0), (r"Programme\7-Zip\7z.exe", 6),
        (r"Benutzer\", 0), (r"Benutzer\Mia\", 0), (r"Benutzer\Mia\Downloads\", 0), (r"Benutzer\Mia\Downloads\groß.iso", 70), (r"Benutzer\Mia\AppData\", 0), (r"Benutzer\Mia\AppData\x", 5),
        (r"Benutzer\Mia\brief.txt", 3), (r"Benutzer\Lena!\", 1), (r"Windows\", 0), (r"Windows\kreis>", 999), (r"$Recycle.Bin\", 0)];

    #[test]
    fn sizes_grow_with_every_folder() {
        let (disk, mut tree) = (disk(DISK), Tree::new(&units(r"C:\"), 1000));
        let mut last = (0, 0);
        while step(&mut tree, &disk) {
            let now = (tree.size(ROOT), tree.files(ROOT));
            assert!(now.0 >= last.0 && now.1 >= last.1);
            last = now;
        }
        assert_eq!((last, tree.closed), ((311, 9), 1));
        // Der Verweis belegt nichts und wird nicht gelesen.
        let link = (0..tree.nodes.len() as u32).find(|&node| tree.is_link(node)).unwrap();
        assert!(tree.size(link) == 0 && text(&tree.path(link)) == r"C:\Windows\kreis" && !tree.has_inside(link));
        assert_eq!(tree.kinds().map(|kind| kind.1), [4, 237, 70, 0, 0]);
        let [_, programs, loads, ..] = tree.kinds();
        assert_eq!([programs.2, loads.2].map(|node| text(&tree.path(node))), [r"C:\Programme", r"C:\Benutzer\Mia\Downloads"]);
    }
    #[test]
    fn the_largest_is_on_top_and_the_small_ones_are_one_row() {
        let (tree, mut view) = (read(DISK), View::default());
        view.refresh(&tree);
        assert_eq!(shown(&tree, &view), ["Programme 232", "Benutzer 79", "$Recycle.Bin 0", "Windows 0"]);
        view.unfold(&tree, 0, true);
        view.unfold(&tree, 1, true);
        // Neben einem Ordner stehen Dateien nur zusammen da, eine einzelne mit Namen.
        assert_eq!(shown(&tree, &view)[..5], ["Programme 232", ".Firefox 226", "..[4 Dateien] 179", "..browser 47", ".7-Zip 6"]);
        assert_eq!(view.rows.iter().map(|row| row.group).collect::<Vec<_>>(), [0, 0, 0, 0, 0, 1, 2, 3]);
        assert!(!view.can_open(&tree, &view.rows[2]) && tree.can_enter(view.rows[2].item.id));

        // Acht passen noch, beim neunten steht der Rest zusammen da und lässt sich aufklappen.
        let names: Vec<String> = (1..=9).map(|i| format!("d{i}")).collect();
        let files: Vec<(&str, u64)> = names.iter().enumerate().map(|(at, name)| (&name[..], 10 * (at as u64 + 1))).collect();
        let mut view = View::default();
        view.refresh(&read(&files[..8]));
        assert_eq!(view.rows.len(), 8);
        let tree = read(&files);
        view.refresh(&tree);
        assert_eq!(shown(&tree, &view)[5..], ["d4 40", "d3 30", "[Weitere 2] 30"]);
        view.unfold(&tree, 7, true);
        assert_eq!(shown(&tree, &view)[7..], ["[Weitere 2] 30", ".d2 20", ".d1 10"]);
        // Wer dort etwas wählt und zuklappt, hat danach „Weitere“ gewählt.
        view.select(9);
        view.unfold(&tree, 7, false);
        assert_eq!(shown(&tree, &view)[7..], ["*[Weitere 2] 30"]);
    }
    /// Was zusammen dasteht, hat zusammen auch die ganze Größe.
    #[test]
    fn nothing_gets_lost_between_rows() {
        let tree = read(DISK);
        for node in (0..tree.nodes.len() as u32).filter(|&node| tree.is_folder(node)) {
            let own = tree.size(node) - tree.inside(node).map(|one| tree.size(one)).sum::<u64>();
            let all = tree.contents(Id::one(node));
            assert_eq!(all.iter().map(|item| item.size).sum::<u64>() + own, tree.size(node));
            assert_eq!(all.iter().map(|item| item.files).sum::<u32>(), tree.files(node));
        }
    }
    #[test]
    fn keys_work_like_in_windows() {
        let (tree, mut view) = (read(DISK), View::default());
        view.refresh(&tree);
        let mut press = |key: Key| {
            view.key(&tree, key, 4);
            let at = view.at(&tree).unwrap();
            (at, view.rows.len(), called(&tree, &view.rows[at].item))
        };
        let at = |at: usize, rows: usize, name: &str| (at, rows, String::from(name));
        assert_eq!(press(Key::Down), at(0, 4, "Programme"));
        assert_eq!(press(Key::Up), at(0, 4, "Programme"));
        assert_eq!(press(Key::Left), at(0, 4, "Programme"));
        assert_eq!(press(Key::Right), at(0, 6, "Programme"));
        assert_eq!(press(Key::Right), at(1, 6, "Firefox"));
        assert_eq!(press(Key::Open), at(1, 8, "Firefox"));
        assert_eq!(press(Key::Down), at(2, 8, "[4 Dateien]"));
        assert_eq!(press(Key::Right), at(2, 8, "[4 Dateien]")); // Hier geht man hinein.
        assert_eq!(press(Key::Left), at(1, 8, "Firefox"));
        assert_eq!(press(Key::Left), at(1, 6, "Firefox"));
        assert_eq!(press(Key::Left), at(0, 6, "Programme"));
        assert_eq!(press(Key::Last), at(5, 6, "Windows"));
        assert_eq!(press(Key::PageUp), at(2, 6, "7-Zip"));
        assert_eq!(press(Key::PageDown), at(5, 6, "Windows"));
        assert_eq!(press(Key::Down), at(5, 6, "Windows"));
        assert_eq!(press(Key::OpenAll), at(5, 7, "Windows"));
        assert_eq!(press(Key::Last), at(6, 7, "kreis"));
        assert_eq!(press(Key::First), at(0, 7, "Programme"));
        assert_eq!(press(Key::Close), at(0, 5, "Programme"));
    }
    #[test]
    fn typing_finds_and_searching_filters() {
        let (tree, mut view) = (read(DISK), View::default());
        view.refresh(&tree);
        let name = |view: &View| called(&tree, &view.rows[view.at(&tree).unwrap()].item);
        view.typed(&tree, "w");
        assert_eq!(name(&view), "Windows");
        view.typed(&tree, "pro");
        assert_eq!(name(&view), "Programme");
        view.typed(&tree, "x");
        assert_eq!(name(&view), "Programme");
        view.search(&tree, "DLL a");
        assert_eq!(shown(&tree, &view), ["a.dll 10"]);
        assert_eq!(view.rows[0].group, 0);
        view.select(0);
        // Ohne Suche ist der Baum dort offen, wo der Treffer liegt.
        view.search(&tree, "7z");
        view.select(0);
        view.search(&tree, " ");
        assert_eq!(name(&view), "7z.exe");
        view.search(&tree, "gibt es nicht");
        assert!(view.rows.is_empty() && view.at(&tree).is_none());
        view.key(&tree, Key::Down, 4);
        // In einem Ordner sucht sie nur dort.
        view.search(&tree, "");
        assert!(view.enter(&tree, view.rows.iter().find(|row| row.group == 1).unwrap().item.id));
        view.search(&tree, "dll");
        assert!(view.rows.is_empty());
    }
    /// Hinein, wieder zurück, und quer über den Weg im Kopf
    #[test]
    fn going_in_and_back() {
        let (tree, mut view) = (read(DISK), View::default());
        view.refresh(&tree);
        view.settle();
        let id = |path: &str| Id::one(tree.find(&units(path)).unwrap());
        let firefox = id(r"C:\Programme\Firefox");
        assert!(view.enter(&tree, firefox) && view.top(&tree) == firefox && view.selected.is_none());
        assert_eq!(shown(&tree, &view), ["[4 Dateien] 179", "browser 47"]);
        assert!(view.enter(&tree, view.rows[0].item.id));
        assert_eq!(shown(&tree, &view), ["xul.dll 152", "a.dll 10", "b.dll 9", "c.dll 8"]);
        assert!(!view.enter(&tree, view.rows[0].item.id));
        // Zurück ist gewählt, woher man kommt.
        view.back(&tree);
        assert_eq!(shown(&tree, &view), ["*[4 Dateien] 179", "browser 47"]);
        view.back(&tree);
        assert_eq!(shown(&tree, &view)[..3], ["Programme 232", ".*Firefox 226", ".7-Zip 6"]);
        assert!(!view.can_go_back());
        view.enter(&tree, firefox);
        view.climb(&tree, id(r"C:\Programme").node);
        assert_eq!(shown(&tree, &view), ["*Firefox 226", "7-Zip 6"]);
        view.climb(&tree, ROOT);
        assert!(!view.can_go_back() && shown(&tree, &view)[0] == "*Programme 232");
        // Eine Datei, die nicht einzeln dasteht, markiert, worin sie steckt.
        view.selected = Some(id(r"C:\Programme\Firefox\xul.dll"));
        view.refresh(&tree);
        assert_eq!(view.at(&tree), Some(1));
    }
    #[test]
    fn kinds_and_largest_files() {
        let tree = read(DISK);
        let ending = |name: &[u16]| usize::from(!text(name).ends_with(".dll"));
        assert_eq!(tree.sums::<2>(Id::ROOT, ending), [(179, 4), (131, 5)]);
        let users = Id::one(tree.find(&units(r"C:\Benutzer")).unwrap());
        assert_eq!(tree.sums::<2>(users, ending), [(0, 0), (78, 3)]);
        let names = |top: Id, most: usize| tree.largest(top, most).iter().map(|&node| text(tree.name(node))).collect::<Vec<_>>();
        assert_eq!(names(Id::ROOT, 3), ["xul.dll", "groß.iso", "a.ja"]);
        assert_eq!(names(users, 9), ["groß.iso", "x", "brief.txt"]);
        let firefox = Id { node: tree.find(&units(r"C:\Programme\Firefox")).unwrap(), part: Part::Files };
        assert_eq!(names(firefox, 9), ["xul.dll", "a.dll", "b.dll", "c.dll"]);
    }
    /// Beim Löschen wird alles darüber kleiner, beim erneuten Zählen bleibt offen, was offen war.
    #[test]
    fn deleting_and_counting_again() {
        let (mut tree, mut view) = (read(DISK), View::default());
        view.refresh(&tree);
        view.settle();
        let loads = tree.kinds()[Kind::Loads as usize].2;
        view.reveal(&tree, Id::one(loads));
        assert_eq!(shown(&tree, &view)[1..4], ["Benutzer 79", ".Mia 78", "..*Downloads 70"]);
        assert_eq!([tree.find(&tree.path(loads)), tree.find(&units(r"C:\")), tree.find(&units(r"C:\fehlt")), tree.find(&units(r"D:\"))], [Some(loads), Some(ROOT), None, None]);
        view.enter(&tree, Id::one(loads));
        view.selected = tree.contents(Id::one(loads)).first().map(|item| item.id);
        tree.remove(loads);
        tree.remove(loads);
        assert_eq!(tree.find(&tree.path(loads)), None);
        // Der Ordner, in dem jemand war, ist weg: Er steht wieder darüber.
        view.refresh(&tree);
        assert_eq!((tree.size(ROOT), tree.files(ROOT), &shown(&tree, &view)[2][..]), (241, 8, ".*Mia 8"));
        view.search(&tree, "iso");
        assert!(view.rows.is_empty());
        view.search(&tree, "");
        let users = view.rows[1].item.id;
        view.enter(&tree, users);
        view.selected = Some(view.rows[0].item.id);

        view.restart(&tree);
        let (disk, mut new) = (disk(DISK), Tree::new(&units(r"C:\"), 1000));
        while step(&mut new, &disk) {
            view.refresh(&new);
        }
        view.settle();
        assert_eq!(view.top(&new), Id::one(new.find(&units(r"C:\Benutzer")).unwrap()));
        assert!(shown(&new, &view).contains(&"*Mia 78".into()) && shown(&new, &view).contains(&".Downloads 70".into()));
    }
    /// Ein Pfad von außen ist gewählt und offen, sobald er gezählt ist.
    #[test]
    fn a_wanted_folder_opens_when_it_is_counted() {
        let (disk, mut tree, mut view) = (disk(DISK), Tree::new(&units(r"C:\"), 1000), View::default());
        view.expect(&units(r"C:\Benutzer\Mia"));
        while step(&mut tree, &disk) {
            view.refresh(&tree);
        }
        view.settle();
        assert_eq!(shown(&tree, &view)[1..4], ["Benutzer 79", ".*Mia 78", "..Downloads 70"]);
    }
    /// Der Speicher hat eine Grenze, gezählt wird trotzdem alles.
    #[test]
    fn a_hundred_thousand_files_stay_small() {
        let mut tree = Tree::new(&units(r"C:\"), 60_000);
        let (folder, _) = tree.next().unwrap();
        for i in 0..100_000u32 {
            tree.put(folder, Entry { name: &units(&format!("Datei {i}.txt")), size: 1, ..Entry::default() });
        }
        tree.put(folder, Entry { name: &units("Ordner"), folder: true, ..Entry::default() });
        assert!(size_of::<Node>() <= 32 && tree.nodes.len() == 60_001 && tree.is_full());
        assert_eq!((tree.files(ROOT), tree.size(ROOT)), (100_000, 100_000));
        let mut view = View::default();
        view.refresh(&tree);
        assert_eq!(shown(&tree, &view), ["[100000 Dateien] 100000", "Ordner 0"]);
        assert!(view.enter(&tree, view.rows[0].item.id));
        assert_eq!(shown(&tree, &view)[7], "[Weitere 99993] 99993");
        view.unfold(&tree, 7, true);
        assert_eq!((view.rows.len(), &shown(&tree, &view)[508][..]), (509, ".[Rest 99493] 99493"));
        view.back(&tree);
        assert_eq!(tree.sums::<2>(Id::ROOT, |_| 0), [(59_999, 59_999), (40_001, 40_001)]);
        view.search(&tree, "datei");
        assert_eq!(view.rows.len(), HITS);
    }
    /// Sehr tief verschachtelt, das braucht keinen Stapel.
    #[test]
    fn very_deep_folders() {
        let mut tree = Tree::new(&units(r"C:\"), 60_000);
        for _ in 0..5_000 {
            let (folder, _) = tree.next().unwrap();
            tree.put(folder, Entry { name: &units("t"), size: 1, folder: true, ..Entry::default() });
        }
        let mut view = View::default();
        view.refresh(&tree);
        view.select(0);
        view.key(&tree, Key::OpenAll, 10);
        assert_eq!((view.rows.len(), tree.size(ROOT)), (5_000, 5_000));
    }
}
