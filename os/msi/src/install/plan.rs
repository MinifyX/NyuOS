// SPDX-License-Identifier: GPL-2.0-or-later
//! Was kommt wohin, was bleibt und was geht: Ordner, Merkmale und Komponenten.
use super::{is_name, is_safe, long_name, products::{read_key_path, state::*}, Component, Feature, Flow, Folder, Session, Stop};
use crate::record::number;
use alloc::{collections::BTreeMap, format, string::{String, ToString}, vec::Vec};

/// Tiefer verschachtelt niemand, und ein Kreis endet so auch.
const DEEPEST: usize = 64;
const FEATURE_FOLLOWS: i32 = 2;

pub(super) fn slashed(path: &str) -> String {
    let path = path.replace('/', "\\");
    if path.is_empty() || path.ends_with('\\') { path } else { path + "\\" }
}
impl Session {
    /// `CostFinalize`: Ordner auflösen und wählen, was geschieht
    pub(super) fn settle(&mut self) -> Flow {
        if self.get("ROOTDRIVE").is_empty() {
            let drive = self.get("WindowsVolume");
            self.set("ROOTDRIVE", if drive.is_empty() { r"C:\" } else { &drive });
        }
        if self.get("TARGETDIR").is_empty() {
            let root = self.get("ROOTDRIVE");
            self.set("TARGETDIR", &root);
        }
        self.folders.clear();
        self.fixed.clear();
        for row in self.rows("SELECT `Directory`, `Directory_Parent`, `DefaultDir` FROM `Directory`", &[]) {
            let (name, parent, both) = (row.text(1), row.text(2), row.text(3));
            let (target, source) = both.split_once(':').unwrap_or((&both, &both));
            let given = self.get(&name);
            if !given.is_empty() {
                self.fixed.insert(name.clone());
            }
            let parent = if parent == name { String::new() } else { parent };
            self.folders.insert(name, Folder { parent, target: long_name(target).into(), source: source.into(), path: slashed(&given) });
        }
        self.place_folders()?;
        self.read_features();
        self.read_components();
        self.follow_installed();
        self.selected = true;
        self.choose();
        Ok(())
    }
    /// Was schon installiert ist, liegt noch dort, wo es hinkam. Beim Ändern und Entfernen gilt das mehr als jede Angabe.
    fn follow_installed(&mut self) {
        let own = super::products::packed(&self.get("ProductCode")).unwrap_or_default();
        let mut places: Vec<(String, String)> = self.components.iter().filter(|one| one.own && !one.has(Component::REGISTRY_KEY)).filter_map(|one| {
            let id = super::products::packed(&one.id)?;
            let path = self.world.value(&self.whose.data("Components", &id), &own)?.to_text()?;
            let place = if one.key.is_empty() { slashed(&path) } else { super::folder_of(&path).to_string() };
            (is_safe(&place) && read_key_path(&path).is_none()).then(|| (one.folder.clone(), place))
        }).collect();
        // Von oben nach unten, sonst zöge der obere Ordner den unteren wieder mit.
        places.sort_by_key(|(_, place)| place.len());
        for (folder, place) in places {
            if !super::same(&self.path(&folder), &place) {
                self.set_path(&folder, &place);
            }
        }
    }
    /// Rechnet alle Ordner aus, die niemand festgelegt hat.
    fn place_folders(&mut self) -> Flow {
        let mut done: BTreeMap<String, String> = BTreeMap::new();
        let names: Vec<String> = self.folders.keys().cloned().collect();
        for name in &names {
            // Vom Ordner aufwärts, bis einer feststeht
            let (mut chain, mut at) = (Vec::new(), name.clone());
            let mut path = loop {
                if let Some(path) = done.get(&at) {
                    break path.clone();
                }
                let Some(folder) = self.folders.get(&at) else { return Err(self.error(2762, &[name, "Der Ordner darüber fehlt."])) };
                if self.fixed.contains(&at) {
                    break folder.path.clone();
                }
                if folder.parent.is_empty() {
                    break slashed(&self.get("TARGETDIR"));
                }
                if chain.len() > DEEPEST {
                    return Err(self.error(2762, &[name, "Die Ordner liegen im Kreis."]));
                }
                chain.push(at.clone());
                at = folder.parent.clone();
            };
            for inner in chain.iter().rev() {
                let target = &self.folders[inner].target;
                if target != "." {
                    if !is_name(target) {
                        return Err(self.error(1324, &[&format!("{path}{target}")]));
                    }
                    path = format!("{path}{target}\\");
                }
                done.insert(inner.clone(), path.clone());
            }
            if chain.is_empty() {
                done.insert(name.clone(), path);
            }
        }
        for (name, path) in done {
            if !is_safe(&path) {
                return Err(self.error(1324, &[&path]));
            }
            self.set(&name, &path);
            if let Some(folder) = self.folders.get_mut(&name) {
                folder.path = path;
            }
        }
        Ok(())
    }
    pub(super) fn path(&self, folder: &str) -> String {
        self.folders.get(folder).map_or_else(|| slashed(&self.get(folder)), |folder| folder.path.clone())
    }
    pub(super) fn set_path(&mut self, folder: &str, path: &str) -> bool {
        let path = slashed(path);
        if !is_safe(&path) || !self.folders.contains_key(folder) {
            return false;
        }
        self.fixed.insert(folder.into());
        if let Some(folder) = self.folders.get_mut(folder) {
            folder.path = path;
        }
        // Was darunter liegt, zieht mit um, auch wenn es vorher schon feststand.
        let below: Vec<String> = self.folders.keys().filter(|&name| self.is_below(name, folder)).cloned().collect();
        self.fixed.retain(|name| !below.contains(name));
        self.place_folders().is_ok()
    }
    fn is_below(&self, name: &str, folder: &str) -> bool {
        let mut at = name;
        for _ in 0..DEEPEST {
            let Some(parent) = self.folders.get(at).map(|one| &*one.parent) else { return false };
            if parent == folder {
                return true;
            }
            at = parent;
        }
        false
    }
    pub(super) fn source_root(&self) -> String {
        let given = self.get("SourceDir");
        if !given.is_empty() {
            return slashed(&given);
        }
        super::folder_of(&self.get("OriginalDatabase")).into()
    }
    /// Wo ein Ordner beim Paket liegt
    pub(super) fn source_path(&self, folder: &str) -> String {
        const SHORT: i32 = 1;
        const COMPRESSED: i32 = 2;
        let words = crate::summary::Summary::of(&self.database.borrow()).int(crate::summary::WORD_COUNT);
        let root = self.source_root();
        if words & COMPRESSED != 0 && !self.is_admin_copy {
            return root;
        }
        let (mut parts, mut at) = (Vec::new(), folder);
        while let Some(one) = self.folders.get(at).filter(|one| !one.parent.is_empty() && parts.len() < DEEPEST) {
            let name = if words & SHORT != 0 { one.source.split('|').next().unwrap_or("") } else { long_name(&one.source) };
            if name != "." && is_name(name) {
                parts.push(name);
            }
            at = &one.parent;
        }
        parts.iter().rev().fold(root, |path, name| path + name + "\\")
    }
    fn read_features(&mut self) {
        self.features = self.rows("SELECT `Feature`, `Feature_Parent`, `Level`, `Attributes` FROM `Feature`", &[]).iter().map(|row| {
            let name = row.text(1);
            let installed = self.product.as_ref().map_or(ABSENT, |product| product.feature(&*self.world, &name).unwrap_or(ABSENT));
            let parent = Some(row.text(2)).filter(|parent| *parent != name).unwrap_or_default();
            Feature { name, parent, level: row.get(3).to_int().unwrap_or(1), attributes: row.get(4).to_int().unwrap_or(0), installed, action: UNKNOWN }
        }).collect();
        // Eine Bedingung kann die Stufe ändern.
        for row in self.rows("SELECT `Feature_`, `Level`, `Condition` FROM `Condition`", &[]) {
            if self.check(&row.text(3)) == crate::condition::Verdict::True {
                let (name, level) = (row.text(1), row.get(2).to_int().unwrap_or(1));
                self.features.iter_mut().filter(|one| one.name == name).for_each(|one| one.level = level);
            }
        }
    }
    pub(super) fn read_components(&mut self) {
        let mut owners: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for row in self.rows("SELECT `Feature_`, `Component_` FROM `FeatureComponents`", &[]) {
            owners.entry(row.text(2)).or_default().push(row.text(1));
        }
        let own = super::products::packed(&self.get("ProductCode")).unwrap_or_default();
        self.components = self.rows("SELECT `Component`, `ComponentId`, `Directory_`, `Attributes`, `Condition`, `KeyPath` FROM `Component`", &[]).iter().map(|row| {
            let (name, id) = (row.text(1), row.text(2));
            let clients = super::products::packed(&id).map(|id| self.world.values(&self.whose.data("Components", &id))).unwrap_or_default();
            let is_own = clients.iter().any(|client| client.0.eq_ignore_ascii_case(&own));
            let others: Vec<_> = clients.iter().filter(|client| !client.0.eq_ignore_ascii_case(&own)).collect();
            let is_there = is_own || others.iter().any(|client| client.1.to_text().is_some_and(|path| self.exists(&path)));
            Component { features: owners.remove(&name).unwrap_or_default(), name, id, folder: row.text(3), attributes: row.get(4).to_int().unwrap_or(0), key: row.text(6), enabled: self.check(&row.text(5)).allows(),
                installed: if is_there { LOCAL } else { ABSENT }, action: UNKNOWN, own: is_own, others: others.len(), kept: false }
        }).collect();
    }
    /// Gibt es, was als Kennzeichen einer Komponente eingetragen ist?
    pub(super) fn exists(&self, key: &str) -> bool {
        match read_key_path(key) {
            Some((key, name)) if name.is_empty() => self.world.keys(&key).is_some(),
            Some((key, name)) => self.world.value(&key, &name).is_some(),
            None => self.world.look(key.trim_end_matches('\\')).is_some(),
        }
    }

    /// Wählt die Merkmale: was in `ADDLOCAL`, `REMOVE` und den anderen steht, sonst nach ihrer Stufe.
    pub(super) fn choose(&mut self) {
        let level = number(&self.get("INSTALLLEVEL")).unwrap_or(1);
        let is_new = self.product.is_none();
        self.features.iter_mut().for_each(|one| one.action = UNKNOWN);
        const LISTS: [&str; 7] = ["ADDLOCAL", "REMOVE", "ADDSOURCE", "ADDDEFAULT", "REINSTALL", "ADVERTISE", "COMPADDLOCAL"];
        let is_chosen = LISTS.iter().any(|list| self.is_set(list)) || self.is_set("FILEADDLOCAL");
        if is_new && !is_chosen {
            for at in 0..self.features.len() {
                if (1..=level).contains(&self.features[at].level) {
                    self.features[at].action = LOCAL;
                }
            }
        }
        for list in LISTS {
            let text = self.get(list);
            if text.is_empty() {
                continue;
            }
            let all = text.eq_ignore_ascii_case("ALL");
            let names: Vec<String> = match (all, list) {
                (true, _) => self.features.iter().map(|one| one.name.clone()).collect(),
                // Hier stehen Komponenten, ihr erstes Merkmal kommt dazu.
                (false, "COMPADDLOCAL") => text.split(',').filter_map(|id| self.components.iter().find(|one| one.id.eq_ignore_ascii_case(id.trim()))?.features.first().cloned()).collect(),
                (false, _) => text.split(',').map(|name| name.trim().to_string()).collect(),
            };
            for name in names {
                let Some(one) = self.features.iter_mut().find(|one| one.name == name) else {
                    self.world.log(&format!("Das Merkmal {name} aus {list} gibt es nicht."));
                    continue;
                };
                match list {
                    "REMOVE" => one.action = if one.installed == LOCAL || is_new { ABSENT } else { UNKNOWN },
                    "REINSTALL" if one.installed != LOCAL => {}
                    // Stufe 0 heißt: Dieses Merkmal gibt es hier nicht.
                    _ if one.level > 0 => one.action = LOCAL,
                    _ => {}
                }
            }
        }
        self.connect();
        self.apply();
    }
    /// Ein Merkmal braucht das darüber, und ohne das obere gibt es auch die unteren nicht.
    fn connect(&mut self) {
        let find = |features: &[Feature], name: &str| features.iter().position(|one| one.name == name);
        let is_chosen = ["ADDLOCAL", "ADDSOURCE", "ADDDEFAULT", "COMPADDLOCAL", "FILEADDLOCAL"].iter().any(|list| self.is_set(list));
        for _ in 0..DEEPEST {
            let mut changed = false;
            for at in 0..self.features.len() {
                let Some(above) = find(&self.features, &self.features[at].parent.clone()) else { continue };
                let (one, parent) = (self.features[at].clone(), self.features[above].clone());
                let stays = |one: &Feature| one.action == LOCAL || one.action == UNKNOWN && one.installed == LOCAL;
                if parent.action == ABSENT && one.action != ABSENT && stays(&one) {
                    self.features[at].action = ABSENT;
                    changed = true;
                } else if one.action == LOCAL && !stays(&parent) {
                    // Ausdrücklich gewählt zieht es das obere nach, nach Stufe gewählt fällt es mit ihm weg.
                    if is_chosen && parent.level > 0 {
                        self.features[above].action = LOCAL;
                    } else {
                        self.features[at].action = UNKNOWN;
                    }
                    changed = true;
                } else if one.attributes & FEATURE_FOLLOWS != 0 && parent.action == LOCAL && one.action == UNKNOWN && one.installed != LOCAL && one.level > 0 {
                    self.features[at].action = LOCAL;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        if self.product.is_none() {
            self.features.iter_mut().filter(|one| one.action == ABSENT).for_each(|one| one.action = UNKNOWN);
        }
    }
    pub(super) fn request(&mut self, name: &str, wanted: i32) -> bool {
        let names: Vec<String> = if name.eq_ignore_ascii_case("ALL") { self.features.iter().map(|one| one.name.clone()).collect() } else { [name.into()].into() };
        for name in names {
            let Some(at) = self.features.iter().position(|one| one.name == name) else { return false };
            let one = &mut self.features[at];
            one.action = match wanted {
                ABSENT if one.installed == LOCAL => ABSENT,
                LOCAL | SOURCE | DEFAULT | ADVERTISED if one.installed != LOCAL => LOCAL,
                _ => UNKNOWN,
            };
            let mut above = one.parent.clone();
            // Das obere kommt immer mit.
            for _ in 0..DEEPEST {
                let Some(parent) = self.features.iter_mut().find(|parent| wanted != ABSENT && parent.name == above) else { break };
                if parent.installed != LOCAL {
                    parent.action = LOCAL;
                }
                above = parent.parent.clone();
            }
        }
        self.connect();
        self.apply();
        true
    }
    /// Von den Merkmalen zu den Komponenten
    fn apply(&mut self) {
        let mut all = core::mem::take(&mut self.components);
        for one in &mut all {
            let owners: Vec<&Feature> = one.features.iter().filter_map(|name| self.feature(name)).collect();
            let comes = owners.iter().any(|owner| owner.action == LOCAL);
            let stays = owners.iter().any(|owner| owner.action == UNKNOWN && owner.installed == LOCAL);
            let goes = !comes && !stays && owners.iter().any(|owner| owner.action == ABSENT);
            // Einmal installiert, zählt die Bedingung nur noch, wenn die Komponente das will.
            let allowed = one.enabled || one.own && !one.has(Component::TRANSITIVE);
            one.action = match (comes, goes) {
                (true, _) if allowed => LOCAL,
                (true, _) if one.own => ABSENT,
                (_, true) if one.own => ABSENT,
                _ => UNKNOWN,
            };
        }
        self.components = all;
    }
    /// Wird etwas geändert?
    pub(super) fn has_work(&self) -> bool {
        self.features.iter().any(|one| one.action != UNKNOWN)
    }
    /// Diese Komponente wird gerade eingerichtet.
    pub(super) fn comes(&self, name: &str) -> bool {
        self.component(name).is_some_and(|one| one.action == LOCAL && !one.kept)
    }
    /// Diese Komponente geht, und niemand sonst braucht sie.
    pub(super) fn goes(&self, name: &str) -> bool {
        self.component(name).is_some_and(|one| one.action == ABSENT && one.own && one.others == 0 && !one.has(Component::PERMANENT))
    }
    pub(super) fn feature_size(&self, name: &str) -> u64 {
        let files = self.rows("SELECT `Component_`, `FileSize` FROM `File`", &[]);
        files.iter().filter(|row| self.component(&row.text(1)).is_some_and(|one| one.features.iter().any(|owner| owner == name))).map(|row| row.get(2).to_int().unwrap_or(0).max(0) as u64).sum()
    }
    /// Wie viele Bytes die gewählten Dateien brauchen
    pub(super) fn cost(&self) -> u64 {
        self.rows("SELECT `Component_`, `FileSize` FROM `File`", &[]).iter().filter(|row| self.comes(&row.text(1))).map(|row| row.get(2).to_int().unwrap_or(0).max(0) as u64).sum()
    }
    pub(super) fn has_space(&self) -> bool {
        self.missing_space() == 0
    }
    pub(super) fn missing_space(&self) -> u64 {
        // Solange etwas zurückgenommen werden kann, liegt Altes und Neues nebeneinander.
        let free = self.world.free(self.get("TARGETDIR").get(..3).unwrap_or(r"C:\"));
        self.cost().saturating_sub(free)
    }
    /// Was als Kennzeichen einer Komponente eingetragen wird. Leer, wenn es das nicht gibt
    pub(super) fn key_of(&self, one: &Component) -> String {
        if one.key.is_empty() {
            return self.path(&one.folder);
        }
        if one.has(Component::REGISTRY_KEY) {
            let rows = self.rows("SELECT `Root`, `Key`, `Name` FROM `Registry` WHERE `Registry`=?", &[&one.key]);
            return rows.first().and_then(|row| {
                let key = self.registry_key(row.get(1).to_int().unwrap_or(-1), &row.text(2), one.is_wide())?;
                Some(super::products::key_path(&key, Some(self.text(&row.text(3))).filter(|name| !matches!(&**name, "+" | "-" | "*")).as_deref().unwrap_or("")))
            }).unwrap_or_default();
        }
        self.file_path(&one.key).unwrap_or_default()
    }
    /// `[#Datei]`
    pub(super) fn file_path(&self, file: &str) -> Option<String> {
        let rows = self.rows("SELECT `Component_`, `FileName` FROM `File` WHERE `File`=?", &[file]);
        let row = rows.first()?;
        let folder = self.component(&row.text(1)).map(|one| self.path(&one.folder))?;
        Some(folder + long_name(&row.text(2)))
    }
    /// Komponenten, die nichts überschreiben wollen und deren Kennzeichen es schon gibt, bleiben, wie sie sind.
    pub(super) fn keep_present(&mut self) {
        let kept: Vec<String> = self.components.iter().filter(|one| one.has(Component::NEVER_OVERWRITE) && one.action == LOCAL && self.exists(&self.key_of(one))).map(|one| one.name.clone()).collect();
        self.components.iter_mut().filter(|one| kept.contains(&one.name)).for_each(|one| one.kept = true);
    }
    pub(super) fn unsafe_path(&self, path: &str) -> Flow {
        if is_safe(path) { Ok(()) } else { Err(self.error(1324, &[path])) }
    }
    pub(super) fn need_selection(&self) -> Flow {
        if self.selected { Ok(()) } else { Err(Stop::Fail(crate::code::INSTALL_FAILURE)) }
    }
}
