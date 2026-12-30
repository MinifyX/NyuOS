// SPDX-License-Identifier: GPL-2.0-or-later
//! Pakete installieren, reparieren und entfernen.
//!
//! Ein `Session` ist ein geöffnetes Paket mit seinen Eigenschaften, Merkmalen und Ordnern. Der Ablauf steht im Paket selbst, in der Tabelle
//! `InstallExecuteSequence`. Er hat zwei Durchgänge: Der erste stellt nur eine Liste von Schritten auf (`plan`, `standard`), der zweite führt
//! sie aus (`execute`) und merkt sich zu jedem, wie er rückgängig wird. Geht etwas schief, ist danach alles wie vorher.
//!
//! - `world`: was dafür vom Rechner gebraucht wird
//! - `plan`: Ordner, Merkmale und Komponenten: was kommt wohin, was bleibt, was geht
//! - `search`: Suche nach Dateien, Werten und älteren Fassungen
//! - `standard`: die eingebauten Aktionen, `files` die mit Dateien, `classes` die für COM und Dateiarten, `enroll` die Einträge über das Produkt
//! - `custom`: eigene Aktionen eines Pakets
//! - `dialog`: die Dialoge eines Pakets
//! - `order`: die Befehlszeile von `msiexec`
//! - `products`: was installiert ist
//! - `cabinet`: Archive
//!
//! Aus einem Paket kommt nur an, was `is_safe` erlaubt: volle Pfade auf einem Laufwerk, ohne `..`. Dateien im Ordner von Windows, die keine
//! Installation gebracht hat, ersetzt und löscht niemand.
mod cabinet;
mod classes;
mod custom;
pub mod dialog;
mod enroll;
mod execute;
mod files;
pub mod order;
mod plan;
pub mod products;
mod search;
mod standard;
#[cfg(test)]
mod test;
pub mod world;

use crate::{calls::{Answer, Ask, Op, Shared, Store}, code, condition::{self, Verdict}, format, record::number, summary::{self, Summary}, transform, Database, Field, Mode, Record, View};
use alloc::{collections::{BTreeMap, BTreeSet}, format as text, rc::Rc, string::{String, ToString}, vec::Vec};
use core::cell::RefCell;
use execute::{Job, Step};
use products::{Product, Whose};
use world::World;

pub const ERROR: u32 = 0x0100_0000;
pub const WARNING: u32 = 0x0200_0000;
pub const INFO: u32 = 0x0400_0000;
pub const ACTION_START: u32 = 0x0800_0000;
pub const PROGRESS: u32 = 0x0a00_0000;
const CANCEL: i32 = 2;

/// Warum es nicht weitergeht
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stop {
    Fail(u32),
    /// Eine eigene Aktion sagt, dass nichts mehr zu tun ist.
    Enough,
}
impl Stop {
    pub const FAILED: Stop = Stop::Fail(code::INSTALL_FAILURE);
    pub const CANCELED: Stop = Stop::Fail(code::USER_EXIT);
    /// Womit die Installation endet
    pub fn code(self) -> u32 {
        if let Stop::Fail(code) = self { code } else { code::SUCCESS }
    }
}
pub type Flow<T = ()> = core::result::Result<T, Stop>;

/// Ein voller Pfad auf einem Laufwerk, in dem jeder Name gültig ist
pub fn is_safe(path: &str) -> bool {
    let mut chars = path.chars();
    let has_drive = chars.next().is_some_and(|letter| letter.is_ascii_alphabetic()) && chars.next() == Some(':') && chars.next() == Some('\\');
    has_drive && path.len() < 2000 && path[3..].trim_end_matches('\\').split('\\').all(|name| path.len() == 3 || is_name(name))
}
/// Ein einzelner Name. Geräte wie `CON` und Datenströme sind keine Dateien.
pub fn is_name(name: &str) -> bool {
    const DEVICES: [&str; 6] = ["CON", "PRN", "AUX", "NUL", "COM", "LPT"];
    let base = name.split('.').next().unwrap_or("").trim_end();
    let digits = base.get(3..).unwrap_or("");
    let is_device = base.get(..3).is_some_and(|start| DEVICES.iter().enumerate().any(|(at, device)| device.eq_ignore_ascii_case(start) && if at < 4 { digits.is_empty() } else { digits.len() == 1 && digits.as_bytes()[0].is_ascii_digit() }));
    !name.is_empty() && !name.ends_with(['.', ' ']) && !name.contains(|c: char| c < ' ' || r#"\/:*?"<>|"#.contains(c)) && !is_device
}
/// Von `KURZ~1|Langer Name` der lange
pub fn long_name(name: &str) -> &str {
    name.split_once('|').map_or(name, |names| names.1)
}
pub fn folder_of(path: &str) -> &str {
    path.rfind('\\').map_or("", |at| &path[..=at])
}
pub fn same(one: &str, other: &str) -> bool {
    one.to_lowercase() == other.to_lowercase()
}

pub struct Folder {
    parent: String,
    target: String,
    source: String,
    /// Mit `\` am Ende
    pub path: String,
}
#[derive(Clone, Debug)]
pub struct Feature {
    pub name: String,
    pub parent: String,
    pub level: i32,
    attributes: i32,
    pub installed: i32,
    /// Was geschehen soll, `state::UNKNOWN`: nichts
    pub action: i32,
}
#[derive(Clone, Debug)]
pub struct Component {
    pub name: String,
    pub id: String,
    pub folder: String,
    attributes: i32,
    key: String,
    /// Erfüllt sie ihre Bedingung?
    enabled: bool,
    features: Vec<String>,
    pub installed: i32,
    pub action: i32,
    /// Ist dieses Produkt eingetragen, und wer noch?
    own: bool,
    others: usize,
    /// Alles schon da, und es soll so bleiben
    kept: bool,
}
impl Component {
    const REGISTRY_KEY: i32 = 4;
    const COUNTED: i32 = 8;
    const PERMANENT: i32 = 0x10;
    const TRANSITIVE: i32 = 0x40;
    const NEVER_OVERWRITE: i32 = 0x80;
    const WIDE: i32 = 0x100;
    fn has(&self, bit: i32) -> bool {
        self.attributes & bit != 0
    }
    pub fn is_wide(&self) -> bool {
        self.has(Self::WIDE)
    }
}
/// Was eine aufgeschobene Aktion sieht: ihren eigenen Text, sonst fast nichts. Dazu, wann sie läuft: 16 Ablauf, 17 Zurückrollen, 18 Abschluss
struct Limited {
    data: String,
    mode: i64,
}
pub struct Session {
    pub world: Rc<dyn World>,
    pub database: Shared,
    pub store: Store,
    properties: BTreeMap<String, String>,
    /// Woher das Paket kam, und wo es jetzt liegt
    package: String,
    copy: String,
    /// Der Ordner von Windows, und alle Ordner, die es auch ohne Pakete gibt, klein geschrieben und ohne `\` am Ende
    windows: String,
    known: BTreeSet<String>,
    pub folders: BTreeMap<String, Folder>,
    /// Ordner, die jemand festgelegt hat
    fixed: BTreeSet<String>,
    pub features: Vec<Feature>,
    pub components: Vec<Component>,
    selected: bool,
    pub whose: Whose,
    /// Ist genau dieses Produkt schon installiert?
    pub product: Option<Product>,
    steps: Vec<Step>,
    in_script: bool,
    /// Schritte, die ganz am Ende kommen
    lasting: Vec<Step>,
    /// Ältere Fassungen, und ob ihr Entfernen scheitern darf
    related: Vec<(Product, bool)>,
    job: Rc<RefCell<Job>>,
    /// Verschachtelte Installationen gehören zum selben Auftrag.
    nested: bool,
    limited: Option<Limited>,
    ran: BTreeSet<String>,
    transforms: Vec<String>,
    is_admin_copy: bool,
    pub reboot: bool,
    depth: usize,
    /// Solange die Dialoge laufen
    talk: Option<dialog::Talk>,
}

impl condition::Values for Session {
    fn property(&self, name: &str) -> String {
        if let Some(name) = name.strip_prefix('%') { self.world.environment(name) } else { self.get(name) }
    }
    fn state(&self, sign: char, name: &str) -> Option<i32> {
        match sign {
            '&' | '!' => self.features.iter().find(|one| one.name == name).map(|one| if sign == '&' { one.action } else { one.installed }),
            _ => self.components.iter().find(|one| one.name == name).map(|one| if sign == '$' { one.action } else { one.installed }),
        }
    }
}
impl format::Values for Session {
    fn value(&self, name: &str) -> Option<String> {
        let mut chars = name.chars();
        let (sign, rest) = (chars.next(), chars.as_str());
        Some(match sign {
            Some('\\') => rest.chars().next().map(String::from).unwrap_or_default(),
            Some('~') if rest.is_empty() => "\0".into(),
            Some('%') => self.world.environment(rest),
            Some('#' | '!') => self.file_path(rest).unwrap_or_default(),
            Some('$') => self.component(rest).map(|one| self.path(&one.folder)).unwrap_or_default(),
            _ => self.get(name),
        })
    }
}

impl Session {
    /// `path`: woher das Paket kommt, `copy`: die Datei, die davon hierbleibt. `line` sind Eigenschaften mit Werten.
    pub fn new(world: Rc<dyn World>, database: Database, path: &str, copy: &str, line: &[(String, String)]) -> Flow<Session> {
        let mut session = Session { world, database: Rc::new(RefCell::new(database)), store: Store::new(), properties: BTreeMap::new(), package: path.into(), copy: copy.into(), windows: String::new(), known: BTreeSet::new(), folders: BTreeMap::new(),
            fixed: BTreeSet::new(), features: Vec::new(), components: Vec::new(), selected: false, whose: Whose::Everyone, product: None, steps: Vec::new(), in_script: false, lasting: Vec::new(), related: Vec::new(),
            job: Rc::new(RefCell::new(Job::default())), nested: false, limited: None, ran: BTreeSet::new(), transforms: Vec::new(), is_admin_copy: false, reboot: false, depth: 0, talk: None };
        session.prepare(line)?;
        Ok(session)
    }
    /// Was `transform` vorher angewandt hat
    pub fn set_transforms(&mut self, used: Vec<String>) {
        self.transforms = used;
    }
    pub fn get(&self, name: &str) -> String {
        if let Some(limited) = &self.limited {
            return match name {
                "CustomActionData" => limited.data.clone(),
                "ProductCode" | "UserSID" => self.properties.get(name).cloned().unwrap_or_default(),
                _ => String::new(),
            };
        }
        self.properties.get(name).cloned().unwrap_or_default()
    }
    fn is_set(&self, name: &str) -> bool {
        !self.get(name).is_empty()
    }
    /// Leer löscht sie.
    pub fn set(&mut self, name: &str, value: &str) {
        if value.is_empty() {
            self.properties.remove(name);
        } else {
            self.properties.insert(name.into(), value.into());
        }
    }
    pub fn text(&self, template: &str) -> String {
        format::text(template, None, self)
    }
    pub fn check(&self, text: &str) -> Verdict {
        condition::check(text, self)
    }
    /// Alle Zeilen einer Abfrage. Fehlt die Tabelle, gibt es keine.
    fn rows(&self, sql: &str, asked: &[&str]) -> Vec<Record> {
        let asked: Vec<Field> = asked.iter().map(|text| Field::text(text)).collect();
        View::all(&mut self.database.borrow_mut(), sql, &asked).unwrap_or_default()
    }
    fn component(&self, name: &str) -> Option<&Component> {
        self.components.iter().find(|one| one.name == name)
    }
    fn feature(&self, name: &str) -> Option<&Feature> {
        self.features.iter().find(|one| one.name == name)
    }
    fn is_removing_all(&self) -> bool {
        self.get("REMOVE") == "ALL"
    }
    /// Protokoll und Meldung an die Oberfläche. Der Fehler hält alles an.
    fn error(&self, number: u32, parts: &[&str]) -> Stop {
        self.tell(ERROR, number, parts);
        Stop::FAILED
    }
    fn warn(&self, number: u32, parts: &[&str]) {
        self.tell(INFO, number, parts);
    }
    fn tell(&self, kind: u32, number: u32, parts: &[&str]) -> i32 {
        let mut record = Record::of(core::iter::once(Field::Int(number as i32)).chain(parts.iter().map(|part| Field::text(part))).collect());
        let own = self.rows("SELECT `Message` FROM `Error` WHERE `Error`=?", &[&number.to_string()]).first().map(|row| row.text(1)).filter(|text| !text.is_empty());
        let template = own.unwrap_or_else(|| {
            // Die Angaben beginnen bei `[2]`.
            let known = MESSAGES.iter().find(|one| one.0 == number);
            known.map_or_else(|| parts.iter().enumerate().map(|(at, _)| text!("[{}] ", at + 2)).collect(), |one| one.1.into())
        });
        record.set(0, Field::text(&template));
        let line = format::record(&record, self);
        self.world.log(&text!("{} {number}. {line}", if kind == ERROR { "Fehler" } else { "Hinweis" }));
        self.world.message(kind, &record, &line)
    }

    fn prepare(&mut self, line: &[(String, String)]) -> Flow {
        let about = Summary::of(&self.database.borrow());
        let (template, words) = (about.text(summary::TEMPLATE).to_string(), about.int(summary::WORD_COUNT));
        let platform = template.split(';').next().unwrap_or("").to_lowercase();
        // Eine andere Reihe von Prozessoren
        if !platform.is_empty() && !platform.split(',').any(|one| matches!(one.trim(), "intel" | "x64" | "amd64")) {
            self.world.log(&text!("Das Paket ist für {platform}."));
            return Err(Stop::Fail(code::INSTALL_PLATFORM_UNSUPPORTED));
        }
        let is_wide = platform.contains("64");
        let facts = self.world.facts();
        for (name, value) in facts.iter().filter(|fact| !fact.0.starts_with('*')) {
            self.set(name, value);
        }
        self.windows = self.get("WindowsFolder");
        self.known = facts.iter().filter(|fact| is_safe(&fact.1)).map(|fact| fact.1.trim_end_matches('\\').to_lowercase()).collect();
        for row in self.rows("SELECT `Property`, `Value` FROM `Property`", &[]) {
            self.set(&row.text(1), &row.text(2));
        }
        for (name, value) in line {
            self.set(name, value);
        }
        let language = self.get("ProductLanguage");
        for (name, value) in [("Privileged", "1"), ("VersionDatabase", &about.int(summary::PAGE_COUNT).to_string()), ("Date", ""), ("DATABASE", &self.copy.clone()), ("OriginalDatabase", &self.package.clone()),
            ("PackageCode", about.text(summary::PACKAGE_CODE)), ("ProductLanguage", if language.is_empty() { "0" } else { &language })] {
            if !value.is_empty() {
                self.set(name, value);
            }
        }
        if !self.world.is_admin() {
            self.set("Privileged", "");
        }
        self.set("AdminUser", if self.world.is_admin() { "1" } else { "" });
        self.is_admin_copy = words & 4 != 0;
        if !is_wide {
            // Für ein Paket mit 32 Bit gibt es die anderen Ordner nicht.
            for name in ["ProgramFiles64Folder", "CommonFiles64Folder", "System64Folder"] {
                self.set(name, "");
            }
            let narrow = self.get("System32Folder");
            self.set("SystemFolder", &narrow);
        } else {
            let (narrow, wide) = (self.get("System32Folder"), self.get("SystemFolder"));
            self.set("System64Folder", &wide);
            self.set("SystemFolder", &narrow);
        }
        self.set("System32Folder", "");
        let code = self.get("ProductCode");
        if products::packed(&code).is_none() || self.get("ProductName").is_empty() || self.get("ProductVersion").is_empty() {
            self.world.log("ProductCode, ProductName oder ProductVersion fehlt.");
            return Err(Stop::Fail(code::INSTALL_PACKAGE_INVALID));
        }
        self.settle_owner(words);
        self.product = Product::find(&*self.world, &code);
        if let Some(product) = &self.product {
            // Was für alle da ist, bleibt für alle.
            self.whose = product.whose.clone();
        }
        if self.product.is_some() {
            self.set("Installed", "00:00:00");
        } else {
            for name in ["REINSTALL", "Installed"] {
                self.set(name, "");
            }
        }
        // Für alle gelten andere Ordner, etwa beim Startmenü. Was jemand selbst festgelegt hat, bleibt.
        let is_common = self.whose == Whose::Everyone;
        for (name, value) in facts.iter().filter_map(|fact| Some((fact.0.strip_prefix('*')?, &fact.1))).filter(|_| is_common) {
            if facts.iter().any(|fact| fact.0 == name && fact.1 == self.get(name)) {
                self.set(name, value);
            }
        }
        Ok(())
    }
    /// Für alle oder nur für diesen Benutzer?
    fn settle_owner(&mut self, words: i32) {
        const NO_ADMIN: i32 = 8;
        let all = match &*self.get("ALLUSERS") {
            "1" => true,
            "2" => !self.is_set("MSIINSTALLPERUSER") && (self.world.is_admin() || words & NO_ADMIN == 0),
            _ => false,
        };
        self.set("ALLUSERS", if all { "1" } else { "" });
        self.whose = if all { Whose::Everyone } else { Whose::User(self.world.user()) };
    }
    /// Gehen die Schritte nur mit Administratorrechten? Das fragt `msiexec`, bevor es anfängt. Ein Paket sagt selbst, wenn es ohne auskommt.
    pub fn needs_admin(&self) -> bool {
        const NO_ADMIN: i32 = 8;
        self.whose == Whose::Everyone || Summary::of(&self.database.borrow()).int(summary::WORD_COUNT) & NO_ADMIN == 0
    }
    pub fn job_code(&self) -> u32 {
        if self.reboot { code::SUCCESS_REBOOT_REQUIRED } else { code::SUCCESS }
    }

    /// Der ganze Ablauf. Danach ist entweder alles getan oder alles wie vorher.
    pub fn install(&mut self) -> u32 {
        let table = match &*self.get("ACTION") {
            "ADMIN" => "AdminExecuteSequence",
            _ => "InstallExecuteSequence",
        };
        self.set("EXECUTEACTION", "INSTALL");
        if self.get("ACTION").is_empty() {
            self.set("ACTION", "INSTALL");
        }
        let done = self.sequence(table);
        self.world.log(&match done {
            Ok(()) | Err(Stop::Enough) => text!("{}: fertig.", self.get("ProductName")),
            Err(stop) => text!("{}: abgebrochen mit {}.", self.get("ProductName"), stop.code()),
        });
        if self.nested {
            return done.map_or_else(Stop::code, |()| self.job_code());
        }
        let job = self.job.clone();
        match done {
            Ok(()) | Err(Stop::Enough) => {
                job.borrow_mut().commit(self);
                self.job_code()
            }
            Err(stop) => {
                self.world.log("Alles wird zurückgenommen.");
                job.borrow_mut().roll_back(self);
                stop.code()
            }
        }
    }
    pub fn sequence(&mut self, table: &str) -> Flow {
        let rows = self.rows(&text!("SELECT `Action`, `Condition` FROM `{table}` WHERE `Sequence` > 0 ORDER BY `Sequence`"), &[]);
        if rows.is_empty() {
            self.world.log(&text!("Die Tabelle {table} fehlt oder ist leer."));
        }
        for row in rows {
            let (name, condition) = (row.text(1), row.text(2));
            match self.check(&condition) {
                verdict if verdict.allows() => self.action(&name)?,
                Verdict::Error => return Err(self.error(2762, &[&name, &condition])),
                _ => self.world.log(&text!("Übersprungen: {name} ({condition})")),
            }
        }
        // Ohne `InstallFinalize` am Ende bleibt nichts liegen.
        if self.in_script { self.finish() } else { Ok(()) }
    }
    /// Was eine Aktion tut, in Worten, dazu die Vorlage für Einzelheiten
    fn about(&self, name: &str) -> (String, String) {
        let words = self.rows("SELECT `Description`, `Template` FROM `ActionText` WHERE `Action`=?", &[name]);
        let (own, template) = words.first().map_or_else(Default::default, |row| (row.text(1), row.text(2)));
        let known = ACTIONS.iter().find(|one| one.0 == name).map_or("", |one| one.1);
        (if own.is_empty() { known.into() } else { own }, template)
    }
    /// Eine Aktion beim Namen
    pub fn action(&mut self, name: &str) -> Flow {
        // Eine Aktion kann über eine eigene sich selbst rufen.
        if self.depth > 16 {
            return Err(self.error(2762, &[name]));
        }
        self.world.log(&text!("Aktion: {name}"));
        let (about, template) = self.about(name);
        let record = Record::of([name, &about, &template].into_iter().map(Field::text).collect());
        if self.world.message(ACTION_START, &record, &about) == CANCEL {
            return Err(Stop::CANCELED);
        }
        self.depth += 1;
        let done = match self.rows("SELECT `Type`, `Source`, `Target` FROM `CustomAction` WHERE `Action`=?", &[name]).first() {
            Some(row) => self.custom(name, row),
            None => match self.dialog(name) {
                Some(done) => done,
                None => self.standard(name),
            },
        };
        self.depth -= 1;
        done
    }

    /// Beantwortet, was eine eigene Aktion wissen will. Das Handle 0 ist die Installation selbst.
    pub fn answer(&mut self, ask: &Ask) -> Answer {
        if ask.handle != 0 {
            return self.store.run(ask);
        }
        // Aufgeschobene Aktionen sehen nur ihren Text.
        if self.limited.is_some() && !matches!(ask.op, Op::Property | Op::Mode | Op::Message | Op::Language | Op::Format | Op::Condition) {
            return Answer::code(code::INVALID_HANDLE_STATE);
        }
        let name = ask.text(0);
        let bad = |found: bool, other: u32| Answer::code(if found { code::SUCCESS } else { other });
        match ask.op {
            Op::ActiveDatabase => self.store.add_database(self.database.clone()),
            Op::Property => Answer::text(&self.get(name)),
            Op::SetProperty => {
                if name.is_empty() {
                    return Answer::code(code::FUNCTION_FAILED);
                }
                self.set(name, ask.text(1));
                Answer::default()
            }
            Op::Format => Answer::text(&format::record(&ask.record.clone().unwrap_or_default(), self)),
            Op::Condition => Answer::numbers(&[self.check(name) as i64]),
            Op::Language => Answer::numbers(&[self.language().into()]),
            Op::Mode => Answer::numbers(&[self.mode(ask.number(0)).into()]),
            Op::SetMode => match ask.number(0) {
                6 | 7 => {
                    self.reboot |= ask.number(1) != 0;
                    Answer::default()
                }
                _ => Answer::code(code::ACCESS_DENIED),
            },
            Op::SourcePath | Op::TargetPath if !self.folders.contains_key(name) => Answer::code(267), // ERROR_DIRECTORY
            Op::SourcePath => Answer::text(&self.source_path(name)),
            Op::TargetPath => Answer::text(&self.path(name)),
            Op::SetTargetPath => match self.folders.contains_key(name) {
                false => Answer::code(267),
                true => bad(self.set_path(name, ask.text(1)), code::INVALID_PARAMETER),
            },
            Op::FeatureState => self.feature(name).map_or(Answer::code(code::UNKNOWN_FEATURE), |one| Answer::numbers(&[one.installed.into(), one.action.into()])),
            Op::SetFeatureState => bad(self.request(name, ask.number(0) as i32), code::UNKNOWN_FEATURE),
            Op::SetFeatureAttributes => bad(self.features.iter_mut().find(|one| one.name == name).map(|one| one.attributes = ask.number(0) as i32).is_some(), code::UNKNOWN_FEATURE),
            Op::ComponentState => self.component(name).map_or(Answer::code(code::UNKNOWN_COMPONENT), |one| Answer::numbers(&[one.installed.into(), one.action.into()])),
            Op::SetComponentState => {
                let found = self.components.iter_mut().find(|one| one.name == name).map(|one| one.action = ask.number(0) as i32).is_some();
                bad(found, code::UNKNOWN_COMPONENT)
            }
            Op::FeatureCost => match self.feature(name).is_some() {
                true => Answer::numbers(&[(self.feature_size(name) / 512) as i64]),
                false => Answer::code(code::UNKNOWN_FEATURE),
            },
            Op::FeatureStates => bad(self.feature(name).is_some(), code::UNKNOWN_FEATURE).with_numbers(&[4 | 8]),
            Op::FeatureInfo => match (self.feature(name), self.rows("SELECT `Title`, `Description` FROM `Feature` WHERE `Feature`=?", &[name]).first()) {
                (Some(one), Some(row)) => Answer { numbers: [i64::from(one.attributes)].into(), texts: [row.text(1), row.text(2)].into(), ..Answer::default() },
                _ => Answer::code(code::UNKNOWN_FEATURE),
            },
            Op::InstallLevel => {
                self.set("INSTALLLEVEL", &ask.number(0).to_string());
                self.choose();
                Answer::default()
            }
            Op::CheckSpace => bad(self.has_space(), code::DISK_FULL),
            Op::Message => {
                let mut record = ask.record.clone().unwrap_or_default();
                if record.text(0).is_empty() && record.get(1).to_int().is_some() {
                    let own = self.rows("SELECT `Message` FROM `Error` WHERE `Error`=?", &[&record.text(1)]).first().map(|row| row.text(1));
                    own.map(|template| record.set(0, Field::text(&template)));
                }
                let line = format::record(&record, self);
                let kind = ask.number(0) as u32;
                if !matches!(kind & 0xff00_0000, PROGRESS | ACTION_START) {
                    self.world.log(&line);
                }
                Answer::numbers(&[self.world.message(kind, &record, &line).into()])
            }
            Op::Action => match self.action(name) {
                Ok(()) => Answer::default(),
                Err(Stop::Enough) => Answer::code(code::NO_MORE_ITEMS),
                Err(stop) => Answer::code(stop.code()),
            },
            Op::Sequence => match self.sequence(name) {
                Ok(()) => Answer::default(),
                Err(Stop::Enough) => Answer::code(code::NO_MORE_ITEMS),
                Err(stop) => Answer::code(stop.code()),
            },
            _ => Answer::code(code::INVALID_HANDLE),
        }
    }
    fn language(&self) -> u32 {
        number(self.get("ProductLanguage").split(',').next().unwrap_or("")).unwrap_or(0) as u32
    }
    fn mode(&self, what: i64) -> bool {
        match what {
            0 => self.get("ACTION") == "ADMIN",
            2 => self.product.is_some(),
            // Kann zurückrollen
            3 => true,
            6 => self.reboot,
            // Ordner für alle Benutzer, Uhrzeit 24 Stunden gibt es nicht mehr
            14 => false,
            16..=18 => self.limited.as_ref().is_some_and(|limited| limited.mode == what),
            _ => false,
        }
    }
}
impl Answer {
    fn with_numbers(self, numbers: &[i64]) -> Answer {
        Answer { numbers: numbers.into(), ..self }
    }
}
/// Wendet Transformationen an, getrennt durch `;`. Mit `:` davor steckt sie im Paket selbst.
pub fn transform(world: &dyn World, database: &mut Database, list: &str, beside: &str) -> Flow<Vec<String>> {
    let failed = Stop::Fail(code::INSTALL_TRANSFORM_FAILURE);
    let mut used = Vec::new();
    for name in list.trim_start_matches(['@', '|']).split(';').map(str::trim).filter(|name| !name.is_empty()) {
        let (other, name) = match name.strip_prefix(':') {
            Some(inside) => (database.open_storage(inside).map_err(|_| failed)?, name.to_string()),
            None => {
                let path = if is_safe(name) { name.to_string() } else { [folder_of(beside), name].concat() };
                (Database::open(world.open(&path).map_err(|_| failed)?, &path, Mode::Read).map_err(|_| failed)?, path)
            }
        };
        let ignore = transform::fits(database, &other).ok_or_else(|| {
            world.log(&text!("Die Transformation {name} passt nicht zu diesem Paket."));
            failed
        })?;
        transform::apply(database, &other, ignore).map_err(|_| failed)?;
        used.push(name);
    }
    Ok(used)
}
/// Was gerade geschieht, für Pakete ohne eigene Worte dafür
const ACTIONS: &[(&str, &str)] = &[("CostFinalize", "Der Platz wird berechnet"), ("AppSearch", "Vorhandene Programme werden gesucht"), ("InstallValidate", "Das Paket wird geprüft"), ("RemoveExistingProducts", "Die ältere Fassung wird entfernt"),
    ("RemoveFiles", "Dateien werden entfernt"), ("InstallFiles", "Dateien werden kopiert"), ("CreateShortcuts", "Verknüpfungen werden angelegt"), ("WriteRegistryValues", "Einstellungen werden eingetragen"),
    ("InstallServices", "Dienste werden eingerichtet"), ("StartServices", "Dienste werden gestartet"), ("RegisterProduct", "Das Programm wird eingetragen"), ("InstallFinalize", "Alles wird abgeschlossen")];
/// Meldungen für Pakete, die keine eigenen mitbringen. Die Angaben beginnen bei `[2]`.
const MESSAGES: &[(u32, &str)] = &[
    (1304, "In die Datei [2] ließ sich nicht schreiben ([3])."),
    (1309, "Die Datei [2] ließ sich nicht lesen ([3])."),
    (1310, "Die Datei [2] ließ sich nicht anlegen ([3])."),
    (1303, "Der Ordner [2] ließ sich nicht anlegen ([3])."),
    (1306, "Die Datei [2] ist in Benutzung oder gesperrt ([3])."),
    (1324, "Der Pfad [2] ist ungültig."),
    (1335, "Das Archiv [2] ist beschädigt."),
    (1402, "Der Schlüssel [2] ließ sich nicht öffnen ([3])."),
    (1406, "Der Wert [2] ließ sich nicht in den Schlüssel [3] schreiben ([4])."),
    (1601, "Auf dem Laufwerk ist zu wenig Platz: [2] MB fehlen."),
    (1706, "Die Dateien zum Installieren fehlen: [2]."),
    (1720, "Das Paket will ein Skript ausführen, [2]. Skripte (VBScript, JScript) führt NyuOS nicht aus."),
    (1721, "Die eigene Aktion [2] ließ sich nicht starten: [3] ([4])."),
    (1722, "Ein Programm des Pakets ist gescheitert: [2] endete mit [4]."),
    (1723, "Die eigene Aktion [2] ließ sich nicht starten: In der Bibliothek fehlt [3]."),
    (1904, "Die Bibliothek [2] ließ sich nicht anmelden ([3])."),
    (1920, "Der Dienst [2] ließ sich nicht starten ([3])."),
    (1921, "Der Dienst [2] ließ sich nicht beenden ([3])."),
    (1922, "Der Dienst [2] ließ sich nicht entfernen ([3])."),
    (1923, "Der Dienst [2] ließ sich nicht einrichten ([3])."),
    (1925, "Dafür fehlen Administratorrechte."),
    (2762, "Die Aktion [2] lässt sich so nicht ausführen: [3]"),
];
