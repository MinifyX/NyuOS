// SPDX-License-Identifier: GPL-2.0-or-later
//! Suchen: Dateien, Ordner und Werte (`AppSearch`) und andere Fassungen desselben Programms (`Upgrade`)
use super::{is_safe, long_name, products::Product, world::{Hive, Key, Value, BINARY, EXPAND, MULTI, NUMBER}, Flow, Session, Whose};
use crate::{transform::version, Record};
use alloc::{format, string::{String, ToString}, vec::Vec};
use core::fmt::Write;

/// Tiefer sucht niemand, und in einem Kreis aus Verweisen ist hier auch Schluss.
const DEEPEST: usize = 8;
/// So viele Ordner sieht eine Suche höchstens an.
const MOST: usize = 20_000;

/// So steht ein Wert in einer Eigenschaft: Zahlen mit `#` davor, Bytes mit `#x`.
fn shown(value: &Value) -> String {
    match value.kind {
        NUMBER => format!("#{}", value.to_number().unwrap_or(0) as i32),
        BINARY => value.data.iter().fold(String::from("#x"), |mut text, byte| {
            let _ = write!(text, "{byte:02X}");
            text
        }),
        EXPAND => format!("#%{}", value.to_text().unwrap_or_default()),
        MULTI => value.to_texts().iter().fold(String::from("[~]"), |text, part| text + part + "[~]"),
        _ => {
            let text = value.to_text().unwrap_or_default();
            if text.starts_with('#') { format!("#{text}") } else { text }
        }
    }
}
impl Session {
    pub(super) fn app_search(&mut self) -> Flow {
        for row in self.rows("SELECT `Property`, `Signature_` FROM `AppSearch`", &[]) {
            // Der erste Fund für eine Eigenschaft zählt.
            if let Some(found) = self.find(&row.text(2), 0).filter(|found| !found.is_empty()) {
                self.world.log(&format!("Gefunden: {} = {found}", row.text(1)));
                self.set(&row.text(1), &found);
            }
        }
        Ok(())
    }
    /// `CCPSearch`: Reicht eine Fassung zum Aufsteigen?
    pub(super) fn owned_search(&mut self) -> Flow {
        let found = self.rows("SELECT `Signature_` FROM `CCPSearch`", &[]).iter().any(|row| self.find(&row.text(1), 0).is_some());
        if found {
            self.set("CCP_Success", "1");
        }
        Ok(())
    }
    fn find(&self, name: &str, depth: usize) -> Option<String> {
        if depth > DEEPEST {
            return None;
        }
        // Steht dort eine Datei, wird sie gesucht, sonst ein Ordner.
        let file = self.rows("SELECT `FileName`, `MinVersion`, `MaxVersion`, `MinSize`, `MaxSize`, `Languages` FROM `Signature` WHERE `Signature`=?", &[name]).into_iter().next();
        if let Some(row) = self.rows("SELECT `ComponentId`, `Type` FROM `CompLocator` WHERE `Signature_`=?", &[name]).first() {
            let id = row.text(1);
            let found = Product::all(&*self.world).iter().find_map(|product| product.component(&*self.world, &id))?;
            return match row.get(2).to_int().unwrap_or(1) & 15 {
                0 => Some(super::folder_of(&found).into()),
                _ => self.fitting(&file, &found, false),
            };
        }
        if let Some(row) = self.rows("SELECT `Root`, `Key`, `Name`, `Type` FROM `RegLocator` WHERE `Signature_`=?", &[name]).first() {
            const WIDE: i32 = 16;
            let kind = row.get(4).to_int().unwrap_or(1);
            let hive = [Hive::Classes, Hive::User, Hive::Machine, Hive::Users].get(row.get(1).to_int()? as usize).copied()?;
            let key = Key::new(hive, &self.text(&row.text(2)), kind & WIDE != 0);
            let value = self.world.value(&key, &self.text(&row.text(3)))?;
            let text = value.to_text().map(|text| text.trim().trim_matches('"').to_string());
            return match kind & 15 {
                2 => Some(shown(&value)),
                0 => text.filter(|path| self.world.look(path.trim_end_matches('\\')).is_some_and(|look| look.is_folder)),
                _ => self.fitting(&file, &text?, true),
            };
        }
        if let Some(row) = self.rows("SELECT `FileName`, `Section`, `Key`, `Field`, `Type` FROM `IniLocator` WHERE `Signature_`=?", &[name]).first() {
            let path = format!("{}{}", self.windows, long_name(&row.text(1)));
            let data = super::files::whole(&*self.world.open(&path).ok()?, 1 << 24)?;
            let value = super::files::ini_value(&data, &self.text(&row.text(2)), &self.text(&row.text(3)))?;
            let value = match row.get(4).to_int().unwrap_or(0) {
                0 => value,
                at => value.split(',').nth(at as usize - 1)?.trim().into(),
            };
            return match row.get(5).to_int().unwrap_or(1) {
                2 => Some(value),
                0 => Some(value).filter(|path| self.world.look(path.trim_end_matches('\\')).is_some_and(|look| look.is_folder)),
                _ => self.fitting(&file, &value, true),
            };
        }
        for row in self.rows("SELECT `Parent`, `Path`, `Depth` FROM `DrLocator` WHERE `Signature_`=?", &[name]) {
            let path = self.text(&row.text(2));
            let start = match &*row.text(1) {
                "" if path.is_empty() => r"C:\".into(),
                "" => path,
                parent => {
                    let above = self.find(parent, depth + 1)?;
                    // War der Fund eine Datei, geht es in ihrem Ordner weiter.
                    let above = if self.world.look(above.trim_end_matches('\\')).is_some_and(|look| look.is_folder) { above } else { super::folder_of(&above).into() };
                    format!("{}\\{}", above.trim_end_matches('\\'), path.trim_matches('\\'))
                }
            };
            let start = start.trim_end_matches('\\').to_string() + "\\";
            if !is_safe(&start) {
                continue;
            }
            let found = match &file {
                None => self.world.look(start.trim_end_matches('\\')).filter(|look| look.is_folder).map(|_| start),
                Some(_) => self.search_below(&file, &start, row.get(3).to_int().unwrap_or(0).clamp(0, 64) as usize),
            };
            if found.is_some() {
                return found;
            }
        }
        None
    }
    fn search_below(&self, file: &Option<Record>, start: &str, depth: usize) -> Option<String> {
        let (mut now, mut seen) = (Vec::from([String::from(start)]), 0);
        for level in 0..=depth {
            let mut next = Vec::new();
            for folder in now {
                if let Some(found) = self.fitting(file, &folder, false) {
                    return Some(found);
                }
                seen += 1;
                if seen > MOST {
                    return None;
                }
                if level < depth {
                    let inner = self.world.list(folder.trim_end_matches('\\')).into_iter().map(|name| format!("{folder}{name}"));
                    next.extend(inner.filter(|path| self.world.look(path).is_some_and(|look| look.is_folder)).map(|path| path + "\\"));
                }
            }
            now = next;
        }
        None
    }
    /// Passt eine Datei an diesem Ort? `path` ist sie selbst oder ihr Ordner. `with_arguments`: Dahinter können noch Angaben stehen.
    fn fitting(&self, file: &Option<Record>, path: &str, with_arguments: bool) -> Option<String> {
        let mut path = path.to_string();
        let mut look = self.world.look(path.trim_end_matches('\\'));
        if look.is_none() && with_arguments {
            let end = path.to_lowercase().find(".exe").map(|at| at + 4)?;
            path = path.get(..end)?.into();
            look = self.world.look(&path);
        }
        let Some(row) = file else { return look.map(|_| path) };
        let row_name = row.text(1);
        let name = long_name(&row_name);
        if look?.is_folder {
            path = format!("{}\\{name}", path.trim_end_matches('\\'));
        } else if !super::same(path.rsplit('\\').next().unwrap_or(""), name) {
            path = format!("{}{name}", super::folder_of(&path));
        }
        let look = self.world.look(&path).filter(|look| !look.is_folder)?;
        let (least, most) = (row.text(2), row.text(3));
        if !least.is_empty() || !most.is_empty() {
            let own = self.world.version(&path)?.0;
            let read = |text: &str| -> [u16; 4] {
                let mut parts = text.split('.').map(|part| part.parse().unwrap_or(0));
                [(); 4].map(|()| parts.next().unwrap_or(0))
            };
            if !least.is_empty() && own < read(&least) || !most.is_empty() && own > read(&most) {
                return None;
            }
        }
        let size = i64::try_from(look.size).ok()?;
        let good = row.get(4).to_int().is_none_or(|least| size >= least.into()) && row.get(5).to_int().is_none_or(|most| size <= most.into());
        good.then_some(path)
    }

    /// `FindRelatedProducts`: ältere und neuere Fassungen nach der Tabelle `Upgrade`
    pub(super) fn find_related(&mut self) -> Flow {
        const ONLY_DETECT: i32 = 2;
        const MAY_FAIL: i32 = 4;
        const LEAST_INCLUDED: i32 = 0x100;
        const MOST_INCLUDED: i32 = 0x200;
        const OTHER_LANGUAGES: i32 = 0x400;
        self.related.clear();
        // Beim Ändern und Entfernen geht es um dieses Produkt allein.
        if self.product.is_some() {
            return Ok(());
        }
        for row in self.rows("SELECT `UpgradeCode`, `VersionMin`, `VersionMax`, `Language`, `Attributes`, `Remove`, `ActionProperty` FROM `Upgrade`", &[]) {
            let (least, most, languages, bits, name) = (row.text(2), row.text(3), row.text(4), row.get(5).to_int().unwrap_or(0), row.text(7));
            let mut found = Vec::new();
            for product in Product::related(&*self.world, &row.text(1)) {
                // Wer nur für sich installiert, entfernt nichts, was allen gehört.
                if product.whose != self.whose || product.code.eq_ignore_ascii_case(&self.get("ProductCode")) {
                    continue;
                }
                let own = version(&product.info(&*self.world, "VersionString").unwrap_or_default());
                let low = least.is_empty() || own > version(&least) || bits & LEAST_INCLUDED != 0 && own == version(&least);
                let high = most.is_empty() || own < version(&most) || bits & MOST_INCLUDED != 0 && own == version(&most);
                let language = product.info(&*self.world, "Language").unwrap_or_default();
                let listed = languages.split(',').any(|one| one.trim() == language);
                if low && high && (languages.is_empty() || listed != (bits & OTHER_LANGUAGES != 0)) {
                    found.push(product);
                }
            }
            if found.is_empty() {
                continue;
            }
            let codes: Vec<String> = found.iter().map(|product| product.code.clone()).collect();
            let old = self.get(&name);
            let all = if old.is_empty() { codes.join(";") } else { format!("{old};{}", codes.join(";")) };
            self.world.log(&format!("Andere Fassung: {name} = {all}"));
            self.set(&name, &all);
            if bits & ONLY_DETECT == 0 {
                self.related.extend(found.into_iter().map(|product| (product, bits & MAY_FAIL != 0)));
            }
        }
        Ok(())
    }
    /// Übernimmt, was von der älteren Fassung gewählt war.
    pub(super) fn migrate(&mut self) -> Flow {
        const MIGRATE: i32 = 1;
        let wanted = self.rows("SELECT `Attributes` FROM `Upgrade`", &[]).iter().any(|row| row.get(1).to_int().unwrap_or(0) & MIGRATE != 0);
        if !wanted || self.product.is_some() || ["ADDLOCAL", "ADDDEFAULT", "REMOVE"].iter().any(|list| self.is_set(list)) {
            return Ok(());
        }
        let Some((old, _)) = self.related.first().cloned() else { return Ok(()) };
        for name in self.features.iter().map(|one| one.name.clone()).collect::<Vec<_>>() {
            match old.feature(&*self.world, &name) {
                Some(super::products::state::ABSENT) => drop(self.request(&name, super::products::state::UNKNOWN)),
                Some(_) => drop(self.request(&name, super::products::state::LOCAL)),
                None => {}
            }
        }
        Ok(())
    }
    /// Entfernt eine andere Fassung als Teil dieses Auftrags. Scheitert später etwas, kommt auch sie zurück.
    pub(super) fn remove_other(&mut self, product: &Product) -> u32 {
        let line = [("REMOVE", "ALL"), ("UPGRADINGPRODUCTCODE", &*self.get("ProductCode"))].map(|(name, value)| (name.to_string(), value.to_string()));
        let mut session = match Session::installed(self.world.clone(), product, &line) {
            Ok(session) => session,
            Err(stop) => return stop.code(),
        };
        session.job = self.job.clone();
        session.nested = true;
        let code = session.install();
        self.reboot |= session.reboot;
        code
    }
    /// Öffnet ein installiertes Produkt aus der Kopie, die davon hier liegt.
    pub fn installed(world: alloc::rc::Rc<dyn super::World>, product: &Product, line: &[(String, String)]) -> Flow<Session> {
        use super::Stop;
        use crate::{code, Database, Mode};
        let gone = Stop::Fail(code::INSTALL_SOURCE_ABSENT);
        let path = product.info(&*world, "LocalPackage").filter(|path| is_safe(path)).ok_or(gone)?;
        let mut database = Database::open(world.open(&path).map_err(|_| gone)?, &path, Mode::Read).map_err(|_| Stop::Fail(code::INSTALL_PACKAGE_INVALID))?;
        let list = product.info(&*world, "Transforms").unwrap_or_default();
        let transforms = super::transform(&*world, &mut database, &list, &path)?;
        let source = product.info(&*world, "InstallSource").unwrap_or_default() + &product.info(&*world, "PackageName").unwrap_or_default();
        let mut session = Session::new(world, database, if source.is_empty() { &path } else { &source }, &path, line)?;
        if !session.get("ProductCode").eq_ignore_ascii_case(&product.code) {
            return Err(Stop::Fail(code::BAD_CONFIGURATION));
        }
        // Ein Produkt kann es für alle und für einen allein geben.
        if session.whose != product.whose {
            session.whose = product.whose.clone();
            session.product = Some(product.clone());
            session.set("ALLUSERS", if product.whose == Whose::Everyone { "1" } else { "" });
        }
        session.transforms = transforms;
        Ok(session)
    }
}
