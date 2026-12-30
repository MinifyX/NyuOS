// SPDX-License-Identifier: GPL-2.0-or-later
//! Dateien: welche kommen, welche bleiben, welche gehen, und woher sie kommen
use super::{cabinet, execute::{Job, Step}, folder_of, is_name, is_safe, long_name, products::COUNTS, same, world::{Hive, Key}, Component, Flow, Session, Stop};
use crate::{base::Memory, pages, Field, Record};
use alloc::{collections::{BTreeMap, BTreeSet}, format, string::{String, ToString}, sync::Arc, vec, vec::Vec};
use krypto::{hash::Hash, old::Md5};
use verbund::Source;

const PIECE: usize = 1 << 16;
/// Größer ist keine Datei, die hier ganz in den Speicher kommt.
const MOST: u64 = 1 << 30;
/// Nur lesbar, versteckt, vom System
const SHOWN_BITS: i32 = 7;
const ARCHIVE: u32 = 0x20;

/// Wohin eine Datei soll, und was von ihr bekannt ist
#[derive(Clone, Debug)]
pub struct Wanted {
    pub path: String,
    pub size: u64,
    pub attributes: u32,
}
#[derive(Clone, Debug)]
pub enum Copy {
    /// Ein Archiv: `#Name` steckt im Paket, sonst liegt es in `folder`. Dazu die Dateien nach ihrem Namen darin
    Cabinet { name: String, folder: String, files: BTreeMap<String, Wanted> },
    File { from: String, wanted: Wanted },
}
struct Row {
    key: String,
    component: String,
    name: String,
    size: u64,
    version: String,
    attributes: i32,
    sequence: i32,
}

pub fn whole(file: &dyn Source, most: u64) -> Option<Vec<u8>> {
    let size = file.size().ok().filter(|&size| size <= most)?;
    let mut data = vec![0; size as usize];
    (file.read(0, &mut data).ok()? == data.len()).then_some(data)
}
pub fn pour(from: &dyn Source, to: &dyn Source) -> super::world::Done<u64> {
    let (mut at, mut piece) = (0, vec![0; PIECE]);
    loop {
        match from.read(at, &mut piece).map_err(|_| 30u32)? {
            0 => return Ok(at),
            count => {
                to.write(at, &piece[..count]).map_err(|_| 112u32)?;
                at += count as u64;
            }
        }
    }
}
/// Vier Zahlen, fehlende sind 0
fn version(text: &str) -> Option<[u16; 4]> {
    let mut parts = text.split('.');
    let mut out = [0; 4];
    for place in &mut out {
        *place = match parts.next() {
            Some(part) => part.trim().parse().ok()?,
            None => 0,
        };
    }
    Some(out)
}
/// `*` und `?` wie in Dateinamen
fn fits(pattern: &[char], name: &[char]) -> bool {
    let (mut p, mut n, mut star) = (0, 0, None);
    while n < name.len() {
        if p < pattern.len() && pattern[p] == '*' {
            star = Some((p, n));
            p += 1;
        } else if p < pattern.len() && (pattern[p] == '?' || pattern[p] == name[n]) {
            (p, n) = (p + 1, n + 1);
        } else if let Some((at, from)) = star {
            (p, n) = (at + 1, from + 1);
            star = Some((at, from + 1));
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|&c| c == '*')
}
pub(super) fn matches(pattern: &str, name: &str) -> bool {
    let lower = |text: &str| text.to_lowercase().chars().collect::<Vec<_>>();
    pattern == "*.*" || fits(&lower(pattern), &lower(name))
}
/// Ändert eine Zeile einer INI-Datei. `None`, wenn alles schon so ist. `how`: 0 setzen, 1 nur neu anlegen, 2 entfernen, 3 zu einer Liste dazu, 4 daraus weg
pub fn ini(old: &[u8], section: &str, key: &str, value: &str, how: i32) -> Option<Vec<u8>> {
    let is_wide = old.starts_with(&[0xff, 0xfe]);
    let text = if is_wide { String::from_utf16_lossy(&old[2..].as_chunks().0.iter().map(|&two| u16::from_le_bytes(two)).collect::<Vec<_>>()) } else { pages::read(1252, old) };
    let mut lines: Vec<String> = text.lines().map(String::from).collect();
    let is_head = |line: &str| line.trim().strip_prefix('[').and_then(|rest| rest.strip_suffix(']')).is_some_and(|name| same(name.trim(), section));
    let start = lines.iter().position(|line| is_head(line));
    let end = start.map(|start| lines[start + 1..].iter().position(|line| line.trim_start().starts_with('[')).map_or(lines.len(), |at| start + 1 + at));
    let at = start.zip(end).and_then(|(start, end)| (start + 1..end).find(|&at| lines[at].split_once('=').is_some_and(|parts| same(parts.0.trim(), key))));
    let now = at.and_then(|at| lines[at].split_once('=')).map(|parts| parts.1.trim().to_string());
    let list: Vec<&str> = now.as_deref().unwrap_or("").split(',').map(str::trim).filter(|part| !part.is_empty()).collect();
    let new = match how {
        1 if now.is_some() => return None,
        2 => None,
        3 if list.iter().any(|part| same(part, value)) => return None,
        3 => Some(list.iter().copied().chain([value]).collect::<Vec<_>>().join(",")),
        4 => Some(list.iter().copied().filter(|part| !same(part, value)).collect::<Vec<_>>().join(",")).filter(|rest| !rest.is_empty()),
        _ => Some(value.to_string()),
    };
    if now == new {
        return None;
    }
    match (new, at, start.zip(end)) {
        (None, Some(at), Some((start, end))) => {
            lines.remove(at);
            // Ein leerer Abschnitt geht mit.
            if lines[start + 1..end - 1].iter().all(|line| line.trim().is_empty()) {
                lines.drain(start..end - 1);
            }
        }
        (None, ..) => return None,
        (Some(new), Some(at), _) => lines[at] = format!("{key}={new}"),
        (Some(new), None, Some((_, end))) => {
            let last = lines[..end].iter().rposition(|line| !line.trim().is_empty()).map_or(end, |at| at + 1);
            lines.insert(last, format!("{key}={new}"));
        }
        (Some(new), None, None) => lines.extend([format!("[{section}]"), format!("{key}={new}")]),
    }
    let text: String = lines.iter().flat_map(|line| [line, "\r\n"]).collect();
    // Zeichen, die dort nicht gehen, brauchen die breite Schreibweise.
    let narrow = pages::write(1252, &text);
    match !is_wide && pages::read(1252, &narrow) == text {
        true => Some(narrow),
        false => Some([0xff, 0xfe].into_iter().chain(text.encode_utf16().flat_map(u16::to_le_bytes)).collect()),
    }
}

pub(super) fn ini_value(data: &[u8], section: &str, key: &str) -> Option<String> {
    let text = if let Some(rest) = data.strip_prefix(&[0xff, 0xfe]) { String::from_utf16_lossy(&rest.as_chunks().0.iter().map(|&two| u16::from_le_bytes(two)).collect::<Vec<_>>()) } else { pages::read(1252, data) };
    let mut lines = text.lines().map(str::trim).skip_while(|line| !line.strip_prefix('[').and_then(|rest| rest.strip_suffix(']')).is_some_and(|name| same(name.trim(), section))).skip(1);
    lines.by_ref().take_while(|line| !line.starts_with('[')).filter_map(|line| line.split_once('=')).find(|parts| same(parts.0.trim(), key)).map(|parts| parts.1.trim().into())
}

/// Schreibt aus einem Archiv an die richtigen Stellen.
struct Target<'a> {
    session: &'a Session,
    job: &'a mut Job,
    files: BTreeMap<String, Wanted>,
    folder: String,
    now: Option<(Wanted, Arc<dyn Source>, u64)>,
    name: String,
    is_inside: bool,
}
impl cabinet::Sink for Target<'_> {
    type Error = Stop;
    fn begin(&mut self, name: &str, size: u64) -> Flow<bool> {
        let Some(wanted) = self.files.remove(name) else { return Ok(false) };
        if wanted.size != size {
            self.session.world.log(&format!("{name}: {size} Bytes statt {}", wanted.size));
            return Err(self.broken());
        }
        let file = self.job.create(&*self.session.world, &wanted.path).map_err(|error| self.session.error(1310, &[&wanted.path, &error.to_string()]))?;
        self.session.world.log(&format!("Datei: {}", wanted.path));
        // Große Archive dauern, und solange will jemand vielleicht abbrechen.
        if self.session.world.message(super::PROGRESS, &Record::of([2, 0, 0, 0].map(Field::Int).into()), "") == super::CANCEL {
            return Err(Stop::CANCELED);
        }
        self.now = Some((wanted, file, 0));
        Ok(true)
    }
    fn data(&mut self, part: &[u8]) -> Flow {
        let Some((wanted, file, at)) = &mut self.now else { return Ok(()) };
        file.write(*at, part).map_err(|_| self.session.error(1304, &[&wanted.path, "112"]))?;
        *at += part.len() as u64;
        Ok(())
    }
    fn end(&mut self) -> Flow {
        if let Some((wanted, file, _)) = self.now.take() {
            drop(file);
            self.session.dress(&wanted);
        }
        Ok(())
    }
    fn next(&mut self, name: &str) -> Flow<Arc<dyn Source>> {
        self.name = if self.is_inside { format!("#{name}") } else { name.into() };
        self.session.open_cabinet(&self.name, &self.folder)
    }
    fn wants_more(&self) -> bool {
        !self.files.is_empty()
    }
    fn broken(&self) -> Stop {
        self.session.error(1335, &[&self.name])
    }
}
impl Session {
    /// Merkmale und Zeit. Dieselbe Zeit wie beim Anlegen heißt: Seitdem hat sie niemand verändert.
    fn dress(&self, wanted: &Wanted) {
        let created = self.world.look(&wanted.path).map(|look| look.created);
        let _ = self.world.set_look(&wanted.path, wanted.attributes, created);
    }
    fn open_cabinet(&self, name: &str, folder: &str) -> Flow<Arc<dyn Source>> {
        if let Some(inside) = name.strip_prefix('#') {
            let data = self.database.borrow().stream(inside);
            let data = data.ok_or_else(|| self.error(1335, &[name]))?;
            return Ok(Arc::new(Memory(alloc::rc::Rc::unwrap_or_clone(data))));
        }
        let path = format!("{folder}{name}");
        // Ein Paket darf nur Archive nennen, die bei ihm liegen.
        if !name.split('\\').all(is_name) {
            return Err(self.error(1335, &[name]));
        }
        self.world.open(&path).map_err(|_| {
            self.error(1706, &[&path]);
            Stop::FAILED
        })
    }
    pub(super) fn copy(&self, job: &mut Job, copy: Copy) -> Flow {
        match copy {
            Copy::Cabinet { name, folder, files } => {
                let source = self.open_cabinet(&name, &folder)?;
                let mut target = Target { session: self, job, files, folder, now: None, is_inside: name.starts_with('#'), name };
                cabinet::unpack(source, &mut target)?;
                match target.files.keys().next() {
                    Some(missing) => {
                        self.world.log(&format!("{missing} fehlt im Archiv."));
                        Err(cabinet::Sink::broken(&target))
                    }
                    None => Ok(()),
                }
            }
            Copy::File { from, wanted } => {
                let source = self.world.open(&from).map_err(|_| self.error(1706, &[&from]))?;
                let file = job.create(&*self.world, &wanted.path).map_err(|error| self.error(1310, &[&wanted.path, &error.to_string()]))?;
                pour(&*source, &*file).map_err(|error| self.error(1304, &[&wanted.path, &error.to_string()]))?;
                drop(file);
                self.world.log(&format!("Datei: {}", wanted.path));
                self.dress(&wanted);
                Ok(())
            }
        }
    }
    fn files(&self) -> Vec<Row> {
        self.rows("SELECT `File`, `Component_`, `FileName`, `FileSize`, `Version`, `Attributes`, `Sequence` FROM `File` ORDER BY `Sequence`", &[]).iter().map(|row| Row {
            key: row.text(1),
            component: row.text(2),
            name: long_name(&row.text(3)).into(),
            size: row.get(4).to_int().unwrap_or(0).max(0) as u64,
            version: row.text(5),
            attributes: row.get(6).to_int().unwrap_or(0),
            sequence: row.get(7).to_int().unwrap_or(0),
        }).collect()
    }
    fn counts(&self, component: &Component) -> Key {
        Key::new(Hive::Machine, COUNTS, component.is_wide() || !self.is_set("System64Folder"))
    }
    fn is_in_windows(&self, path: &str) -> bool {
        path.get(..self.windows.len()).is_some_and(|start| same(start, &self.windows))
    }
    /// Eine Datei im Ordner von Windows, die keine Installation gebracht hat. Sie gehört NyuOS.
    pub(super) fn is_system(&self, path: &str) -> bool {
        self.is_in_windows(path) && self.world.look(path).is_some() && ![true, false].iter().any(|&wide| self.world.value(&Key::new(Hive::Machine, COUNTS, wide), path).is_some())
    }
    fn is_counted(&self, component: &Component, path: &str) -> bool {
        self.whose == super::Whose::Everyone && (component.has(Component::COUNTED) || self.is_in_windows(path) || self.world.value(&self.counts(component), path).is_some())
    }
    /// Kommt die Datei, oder bleibt, was schon da ist?
    fn comes_new(&self, row: &Row, path: &str, mode: &str) -> bool {
        let Some(old) = self.world.look(path) else { return true };
        let has = |letter: char| mode.contains(letter);
        if has('a') {
            return true;
        }
        let there = self.world.version(path).map(|about| about.0);
        let new = version(&row.version).filter(|_| !row.version.is_empty());
        match (new, there) {
            (Some(new), Some(there)) => has('d') && new != there || has('e') && new >= there || new > there && ['o', 'e', 'd', 'c'].into_iter().any(has),
            (Some(_), None) => true,
            (None, Some(_)) => has('c') && old.size != row.size,
            (None, None) => {
                let hash = self.rows("SELECT `HashPart1`, `HashPart2`, `HashPart3`, `HashPart4` FROM `MsiFileHash` WHERE `File_`=?", &[&row.key]);
                if let Some(wanted) = hash.first() {
                    let parts = [1, 2, 3, 4].map(|at| wanted.get(at).to_int().unwrap_or(0) as u32);
                    if old.size == row.size && self.hash(path) == Some(parts) {
                        return false;
                    }
                    if has('c') {
                        return true;
                    }
                }
                // Wer sie nach dem Anlegen verändert hat, will sie behalten.
                old.changed <= old.created
            }
        }
    }
    fn hash(&self, path: &str) -> Option<[u32; 4]> {
        let file = self.world.open(path).ok()?;
        let (mut sum, mut at, mut piece) = (Md5::default(), 0, vec![0; PIECE]);
        loop {
            match file.read(at, &mut piece).ok()? {
                0 => break,
                count => {
                    sum.add(&piece[..count]);
                    at += count as u64;
                }
            }
        }
        let sum = sum.finish();
        let sum: &[u8] = sum.as_ref();
        Some([0, 4, 8, 12].map(|at| u32::from_le_bytes([sum[at], sum[at + 1], sum[at + 2], sum[at + 3]])))
    }

    /// `InstallFiles`
    pub(super) fn install_files(&mut self) -> Flow {
        const NOT_PACKED: i32 = 0x2000;
        const PACKED: i32 = 0x4000;
        let is_copy = self.get("ACTION") == "ADMIN";
        let words = crate::summary::Summary::of(&self.database.borrow()).int(crate::summary::WORD_COUNT);
        let mut mode = self.get("REINSTALLMODE").to_lowercase();
        if mode.is_empty() {
            mode = "omus".into();
        }
        let mut media: Vec<(i32, String, String)> = self.rows("SELECT `LastSequence`, `Cabinet`, `Source` FROM `Media`", &[]).iter().map(|row| (row.get(1).to_int().unwrap_or(0), row.text(2), row.text(3))).collect();
        if media.is_empty() {
            media = self.rows("SELECT `LastSequence`, `Cabinet` FROM `Media`", &[]).iter().map(|row| (row.get(1).to_int().unwrap_or(0), row.text(2), String::new())).collect();
        }
        media.sort();
        let root = self.source_root();
        let rows = self.files();
        let mut decided: BTreeMap<String, bool> = BTreeMap::new();
        let mut packed: BTreeMap<usize, BTreeMap<String, Wanted>> = BTreeMap::new();
        let mut steps = Vec::new();
        let mut taken: BTreeSet<String> = BTreeSet::new();
        // Eine Datei kann sich nach einer anderen richten, dann steht deren Name bei der Fassung.
        let is_companion = |row: &Row| !row.version.is_empty() && version(&row.version).is_none();
        for row in rows.iter().filter(|row| !is_companion(row)).chain(rows.iter().filter(|row| is_companion(row))) {
            let Some(component) = self.component(&row.component).cloned() else { return Err(self.error(2762, &[&row.key, "Die Komponente fehlt."])) };
            if !is_copy && !self.comes(&component.name) {
                continue;
            }
            let folder = if is_copy { self.copy_path(&component.folder) } else { self.path(&component.folder) };
            let path = folder + &row.name;
            self.unsafe_path(&path)?;
            if !is_name(&row.name) {
                return Err(self.error(1324, &[&path]));
            }
            // Beim Reparieren zählt nichts noch einmal.
            let counted = !is_copy && self.is_counted(&component, &path) && !component.own;
            let new = is_copy || if self.is_system(&path) {
                self.world.log(&format!("Bleibt, gehört zum System: {path}"));
                false
            } else if is_companion(row) {
                decided.get(&row.version).copied().unwrap_or(true) || self.world.look(&path).is_none()
            } else {
                self.comes_new(row, &path, &mode)
            };
            decided.insert(row.key.clone(), new);
            if counted {
                steps.push(Step::Count { key: self.counts(&component), path: path.clone(), up: true });
            }
            // Zwei Komponenten können dieselbe Datei meinen, dann zählt die erste.
            if !new || !taken.insert(path.to_lowercase()) {
                if !new {
                    self.world.log(&format!("Bleibt: {path}"));
                }
                continue;
            }
            let wanted = Wanted { path, size: row.size, attributes: (row.attributes & SHOWN_BITS) as u32 | ARCHIVE };
            let is_packed = row.attributes & PACKED != 0 || row.attributes & NOT_PACKED == 0 && words & 2 != 0 && !self.is_admin_copy;
            let place = media.iter().position(|one| row.sequence <= one.0);
            match place.filter(|&at| is_packed && !media[at].1.is_empty()) {
                Some(at) => drop(packed.entry(at).or_default().insert(row.key.clone(), wanted)),
                None if is_packed => return Err(self.error(1335, &[&row.key])),
                None => {
                    let from = self.source_path(&component.folder);
                    let short = self.rows("SELECT `FileName` FROM `File` WHERE `File`=?", &[&row.key]).first().map(|name| name.text(1)).unwrap_or_default();
                    let name = if words & 1 != 0 { short.split('|').next().unwrap_or("").to_string() } else { row.name.clone() };
                    steps.push(Step::Copy(Copy::File { from: from + &name, wanted }));
                }
            }
        }
        for step in steps {
            self.step(step);
        }
        // Archive in ihrer Reihenfolge, denn eins kann im nächsten weitergehen. Dann gehören die Dateien beider zusammen.
        let mut runs: Vec<(usize, usize, BTreeMap<String, Wanted>)> = Vec::new();
        for (at, files) in packed {
            match runs.last_mut() {
                Some((_, last, all)) if (*last..at).all(|at| self.continues(&media[at].1, &media[at + 1].1, &root)) => {
                    all.extend(files);
                    *last = at;
                }
                _ => runs.push((at, at, files)),
            }
        }
        for (first, _, files) in runs {
            self.step(Step::Copy(Copy::Cabinet { name: media[first].1.clone(), folder: root.clone(), files }));
        }
        Ok(())
    }
    /// Geht das Archiv `from` in `to` weiter?
    fn continues(&self, from: &str, to: &str, folder: &str) -> bool {
        let Ok(source) = self.open_cabinet(from, folder) else { return false };
        cabinet::next(source).is_some_and(|next| same(&next, to.trim_start_matches('#')))
    }
    /// Für eine Kopie zum Verteilen liegen die Dateien wie beim Hersteller.
    fn copy_path(&self, folder: &str) -> String {
        let (mut parts, mut at) = (Vec::new(), folder);
        while let Some(one) = self.folders.get(at).filter(|one| !one.parent.is_empty() && parts.len() < 64) {
            let name = long_name(&one.source);
            if name != "." {
                parts.push(name);
            }
            at = &one.parent;
        }
        let root = self.path("TARGETDIR");
        parts.iter().rev().fold(root, |path, name| path + name + "\\")
    }
    /// `RemoveFiles`
    pub(super) fn remove_files(&mut self) -> Flow {
        let mut steps = Vec::new();
        let mut folders = BTreeSet::new();
        for row in self.files() {
            let Some(component) = self.component(&row.component).filter(|one| one.action == super::products::state::ABSENT && one.own).cloned() else { continue };
            let path = self.path(&component.folder) + &row.name;
            if !self.goes(&component.name) {
                // Andere brauchen sie noch, wir zählen nur nicht mehr mit.
                if self.is_counted(&component, &path) {
                    steps.push(Step::Count { key: self.counts(&component), path, up: false });
                }
                continue;
            }
            folders.insert(component.folder.clone());
            if self.is_counted(&component, &path) {
                let key = self.counts(&component);
                let count = self.world.value(&key, &path).and_then(|value| value.to_number()).unwrap_or(0);
                let is_system = self.is_system(&path);
                steps.push(Step::Count { key, path: path.clone(), up: false });
                if count > 1 || is_system {
                    self.world.log(&format!("Bleibt, wird noch gebraucht: {path}"));
                    continue;
                }
            }
            steps.push(Step::Delete(path));
        }
        for row in self.rows("SELECT `Component_`, `FileName`, `DirProperty`, `InstallMode` FROM `RemoveFile`", &[]) {
            let mode = row.get(4).to_int().unwrap_or(0);
            let name = row.text(1);
            if !(mode & 1 != 0 && self.comes(&name) || mode & 2 != 0 && self.goes(&name)) {
                continue;
            }
            let (pattern, folder) = (row.text(2), self.path(&row.text(3)));
            if folder.is_empty() {
                continue;
            }
            self.unsafe_path(&folder)?;
            if !pattern.is_empty() {
                let pattern = long_name(&pattern);
                // Mit Platzhalter nie in einem Ordner, der allen gehört
                if pattern.contains(['*', '?']) && (self.is_shared_folder(&folder) || self.is_in_windows(&folder)) {
                    self.world.log(&format!("{pattern} in {folder} löscht hier niemand."));
                    continue;
                }
                for name in self.world.list(folder.trim_end_matches('\\')).into_iter().filter(|name| matches(pattern, name)) {
                    let path = format!("{folder}{name}");
                    if self.world.look(&path).is_some_and(|look| !look.is_folder) && !self.is_system(&path) {
                        steps.push(Step::Delete(path));
                    }
                }
            }
            if !self.is_shared_folder(&folder) {
                steps.push(Step::DropFolder(folder));
            }
        }
        for step in steps {
            self.step(step);
        }
        self.drop_folders(folders);
        Ok(())
    }
    /// Einer der Ordner, die es ohne das Paket schon gab
    pub(super) fn is_shared_folder(&self, path: &str) -> bool {
        path.len() <= 3 || self.known.contains(&path.trim_end_matches('\\').to_lowercase())
    }
    /// Räumt leere Ordner auf, von innen nach außen.
    pub(super) fn drop_folders(&mut self, folders: BTreeSet<String>) {
        let mut all: BTreeSet<String> = BTreeSet::new();
        for folder in folders {
            let mut at = folder;
            for _ in 0..64 {
                let path = self.path(&at);
                let Some(one) = self.folders.get(&at).filter(|one| !one.parent.is_empty() && !self.is_shared_folder(&path)) else { break };
                all.insert(path.clone());
                at = one.parent.clone();
            }
            // Die eigene Wurzel, wenn sie nicht allen gehört
            let path = self.path(&at);
            if is_safe(&path) && !self.is_shared_folder(&path) {
                all.insert(path);
            }
        }
        let mut all: Vec<String> = all.into_iter().collect();
        all.sort_by_key(|path| core::cmp::Reverse(path.len()));
        for path in all {
            self.step(Step::DropFolder(path));
        }
    }
    /// `MoveFiles`
    pub(super) fn move_files(&mut self) -> Flow {
        for row in self.rows("SELECT `Component_`, `SourceName`, `DestName`, `SourceFolder`, `DestFolder`, `Options` FROM `MoveFile`", &[]) {
            if !self.comes(&row.text(1)) {
                continue;
            }
            let (pattern, name, from, to, moves) = (row.text(2), row.text(3), self.get(&row.text(4)), self.path(&row.text(5)), row.get(6).to_int() == Some(1));
            if from.is_empty() || to.is_empty() {
                continue;
            }
            // Ohne Namen nennt der Ordner schon die Datei.
            let found: Vec<String> = if pattern.is_empty() { [from].into() } else {
                let folder = if from.ends_with('\\') { from } else { from + "\\" };
                self.world.list(folder.trim_end_matches('\\')).into_iter().filter(|name| matches(&pattern, name)).map(|name| format!("{folder}{name}")).collect()
            };
            for path in found {
                let own = path.rsplit('\\').next().unwrap_or("");
                let target = to.clone() + if name.is_empty() { own } else { long_name(&name) };
                self.unsafe_path(&target)?;
                self.unsafe_path(&path)?;
                if self.is_system(&target) || moves && self.is_system(&path) {
                    continue;
                }
                self.step(Step::CopyFile { from: path, to: target, moves });
            }
        }
        Ok(())
    }
    /// `DuplicateFiles` und `RemoveDuplicateFiles`
    pub(super) fn duplicate_files(&mut self, on: bool) -> Flow {
        for row in self.rows("SELECT `Component_`, `File_`, `DestName`, `DestFolder` FROM `DuplicateFile`", &[]) {
            let component = row.text(1);
            if !(if on { self.comes(&component) } else { self.goes(&component) }) {
                continue;
            }
            let Some(from) = self.file_path(&row.text(2)) else { continue };
            let folder = if row.text(4).is_empty() { folder_of(&from).to_string() } else { self.path(&row.text(4)) };
            let name = if row.text(3).is_empty() { from.rsplit('\\').next().unwrap_or("").to_string() } else { long_name(&row.text(3)).to_string() };
            let to = folder + &name;
            self.unsafe_path(&to)?;
            if !self.is_system(&to) {
                self.step(if on { Step::CopyFile { from, to, moves: false } } else { Step::Delete(to) });
            }
        }
        Ok(())
    }
    /// `WriteIniValues` und `RemoveIniValues`
    pub(super) fn ini_values(&mut self, on: bool) -> Flow {
        let mut all = Vec::new();
        for row in self.rows("SELECT `Component_`, `FileName`, `DirProperty`, `Section`, `Key`, `Value`, `Action` FROM `IniFile`", &[]) {
            let how = row.get(7).to_int().unwrap_or(0);
            let used = if on { self.comes(&row.text(1)) } else { self.goes(&row.text(1)) };
            all.push((used, row, if on { how } else if how == 3 { 4 } else { 2 }));
        }
        if !on {
            for row in self.rows("SELECT `Component_`, `FileName`, `DirProperty`, `Section`, `Key`, `Value`, `Action` FROM `RemoveIniFile`", &[]) {
                let how = row.get(7).to_int().unwrap_or(2);
                all.push((self.comes(&row.text(1)), row, how));
            }
        }
        for (_, row, how) in all.into_iter().filter(|one| one.0) {
            let folder = if row.text(3).is_empty() { self.windows.clone() } else { self.path(&row.text(3)) };
            let path = folder + long_name(&row.text(2));
            self.unsafe_path(&path)?;
            let [section, key, value] = [4, 5, 6].map(|at| self.text(&row.text(at)));
            if section.contains(['\r', '\n', ']']) || key.contains(['\r', '\n', '=']) || value.contains(['\r', '\n', '\0']) {
                return Err(self.error(2762, &[&path, "Die INI-Zeile ist ungültig."]));
            }
            self.step(Step::Ini { path, section, key, value, how });
        }
        Ok(())
    }
    /// `InstallAdminPackage`: das Paket ohne seine Archive neben die ausgepackten Dateien
    pub(super) fn copy_package(&mut self) -> Flow {
        let name = self.get("OriginalDatabase").rsplit('\\').next().unwrap_or("Paket.msi").to_string();
        let source = self.world.open(&self.copy).map_err(|_| self.error(1706, &[&self.copy]))?;
        let data = whole(&*source, MOST).ok_or_else(|| self.error(1309, &[&self.copy, "30"]))?;
        let failed = |_: crate::Fault| self.error(1309, &[&self.copy, "13"]);
        let mut package = crate::Database::open(Arc::new(Memory(data)), &name, crate::Mode::Direct).map_err(failed)?;
        let inside: Vec<String> = self.rows("SELECT `Cabinet` FROM `Media`", &[]).iter().filter_map(|row| row.text(1).strip_prefix('#').map(String::from)).collect();
        for cabinet in inside {
            package.set_stream(&cabinet, None).map_err(failed)?;
        }
        let mut about = crate::summary::Summary::of(&package);
        let words = about.int(crate::summary::WORD_COUNT) & !2 | 4;
        about.set(crate::summary::WORD_COUNT, Some(crate::summary::Property::Int(words))).map_err(failed)?;
        about.save(&mut package).map_err(failed)?;
        let store = Arc::new(crate::base::Sheet::default());
        package.save_as(store.clone(), verbund::Size::Small).map_err(failed)?;
        let path = self.path("TARGETDIR") + &name;
        self.unsafe_path(&path)?;
        self.step(Step::Write { path, data: store.take() });
        Ok(())
    }
}
