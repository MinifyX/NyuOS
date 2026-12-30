// SPDX-License-Identifier: GPL-2.0-or-later
//! Die eingebauten Aktionen. Die meisten stellen nur Schritte für den zweiten Durchgang auf.
use super::{execute::Step, folder_of, long_name, same, world::{Hive, Key, News, Service, Value, BINARY, EXPAND, MULTI, TEXT}, Flow, Session, Stop, Whose};
use crate::{code, record::number};
use alloc::{collections::BTreeSet, format, string::{String, ToString}, vec::Vec};
use ordner::link::{self, Link, Property};

const ENVIRONMENT: &str = r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment";
const FONTS: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Fonts";

fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}
/// `[~]` trennt die Texte einer Liste. Fehlt am Anfang oder Ende etwas, kommt sie zu einer vorhandenen dazu.
fn registry_value(text: &str) -> Option<Value> {
    let hex = |rest: &str| -> Option<Vec<u8>> {
        let digits: Vec<u8> = rest.bytes().filter(|byte| !byte.is_ascii_whitespace()).map(|byte| char::from(byte).to_digit(16).map(|digit| digit as u8)).collect::<Option<_>>()?;
        // Bei ungerader Zahl fehlt vorn eine 0.
        let start = digits.len() % 2;
        Some(digits[..start].iter().copied().chain(digits[start..].as_chunks::<2>().0.iter().map(|two| two[0] << 4 | two[1])).collect())
    };
    Some(match text.strip_prefix('#') {
        Some(rest) if rest.starts_with('#') => Value::text(rest),
        Some(rest) => match rest.chars().next() {
            Some('x' | 'X') => Value { kind: BINARY, data: hex(&rest[1..])? },
            Some('%') => Value::expand(&rest[1..]),
            _ => Value::number(number(rest.trim_start_matches('+'))? as u32),
        },
        None => Value::text(text),
    })
}
/// Der volle Name aus einer Schriftdatei, wie ihn die Liste der Schriften führt
fn font_title(data: &[u8]) -> Option<String> {
    let short = |at: usize| Some(usize::from(u16::from_be_bytes(data.get(at..at + 2)?.try_into().ok()?)));
    let long = |at: usize| Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?) as usize);
    // Eine Sammlung beginnt mit der ersten Schrift.
    let start = if data.get(..4)? == b"ttcf" { long(12)? } else { 0 };
    let table = (0..short(start + 4)?).map(|at| start + 12 + 16 * at).find(|&at| data.get(at..at + 4) == Some(b"name"))?;
    let names = long(table + 8)?;
    let texts = names + short(names + 4)?;
    let mut best = None;
    for at in (0..short(names + 2)?).map(|at| names + 6 + 12 * at) {
        // Windows, Unicode, voller Name, am liebsten auf Englisch
        if (short(at)?, short(at + 6)?) != (3, 4) {
            continue;
        }
        let text = data.get(texts + short(at + 10)?..)?.get(..short(at + 8)?)?;
        let text = String::from_utf16_lossy(&text.as_chunks().0.iter().map(|&two| u16::from_be_bytes(two)).collect::<Vec<_>>());
        if short(at + 4)? == 0x409 || best.is_none() {
            best = Some(text);
        }
    }
    best
}
impl Session {
    pub(super) fn standard(&mut self, name: &str) -> Flow {
        match name {
            "LaunchConditions" => self.launch_conditions(),
            "AppSearch" => self.app_search(),
            "CCPSearch" | "RMCCPSearch" => self.owned_search(),
            "FindRelatedProducts" => self.find_related(),
            "CostInitialize" | "FileCost" => Ok(()),
            "CostFinalize" => self.settle(),
            "MigrateFeatureStates" => self.migrate(),
            "InstallValidate" => self.validate(),
            "InstallInitialize" => {
                self.need_selection()?;
                self.in_script = true;
                Ok(())
            }
            "InstallExecute" | "InstallExecuteAgain" => self.run_steps(),
            "InstallFinalize" => {
                self.finish()?;
                // Ab hier bleibt es, auch wenn danach noch etwas scheitert.
                if !self.nested {
                    let job = self.job.clone();
                    job.borrow_mut().commit(self);
                }
                Ok(())
            }
            "RemoveExistingProducts" => self.remove_related(),
            "ExecuteAction" => {
                if let Some(done) = self.execute_talk() {
                    return done;
                }
                let table = if self.get("ACTION") == "ADMIN" { "AdminExecuteSequence" } else { "InstallExecuteSequence" };
                self.sequence(table)
            }
            "ForceReboot" | "ScheduleReboot" => {
                self.reboot = true;
                Ok(())
            }
            "ResolveSource" => {
                let root = self.source_root();
                self.set("SourceDir", &root);
                Ok(())
            }
            // Bis hier darf jede Aktion vor der Auswahl stehen.
            _ if self.need_selection().is_err() => Err(self.error(2762, &[name, "Es fehlt CostFinalize davor."])),
            _ => {
                self.step(Step::Begin(name.into()));
                self.planned(name)
            }
        }
    }
    fn planned(&mut self, name: &str) -> Flow {
        match name {
            "InstallFiles" | "InstallAdminFiles" => self.install_files(),
            "InstallAdminPackage" => self.copy_package(),
            "RemoveFiles" => self.remove_files(),
            "MoveFiles" => self.move_files(),
            "DuplicateFiles" => self.duplicate_files(true),
            "RemoveDuplicateFiles" => self.duplicate_files(false),
            "CreateFolders" => self.folders(true),
            "RemoveFolders" => self.folders(false),
            "WriteIniValues" => self.ini_values(true),
            "RemoveIniValues" => self.ini_values(false),
            "WriteRegistryValues" => self.registry(true),
            "RemoveRegistryValues" => self.registry(false),
            "WriteEnvironmentStrings" => self.variables(true),
            "RemoveEnvironmentStrings" => self.variables(false),
            "CreateShortcuts" => self.shortcuts(true),
            "RemoveShortcuts" => self.shortcuts(false),
            "InstallServices" => self.install_services(),
            "StopServices" => self.control_services(2, 0x20),
            "StartServices" => self.control_services(1, 0x10),
            "DeleteServices" => self.control_services(8, 0x80),
            "RegisterFonts" => self.fonts(true),
            "UnregisterFonts" => self.fonts(false),
            "SelfRegModules" => self.register(true),
            "SelfUnregModules" => self.register(false),
            "RegisterClassInfo" | "RegisterProgIdInfo" | "RegisterExtensionInfo" | "RegisterMIMEInfo" | "RegisterTypeLibraries" => self.classes(name, true),
            "UnregisterClassInfo" | "UnregisterProgIdInfo" | "UnregisterExtensionInfo" | "UnregisterMIMEInfo" | "UnregisterTypeLibraries" => self.classes(name, false),
            "ProcessComponents" => self.enroll_components(),
            "PublishProduct" => self.enroll_product(),
            "PublishFeatures" | "UnpublishFeatures" => self.enroll_features(),
            "RegisterProduct" => self.enroll_listing(),
            "RegisterUser" => self.enroll_user(),
            "UnregisterProduct" | "UnpublishProduct" => Ok(()),
            // Was NyuOS nicht hat, steht wenigstens im Protokoll.
            "InstallODBC" | "RemoveODBC" => self.skipped(name, &["ODBCDriver", "ODBCDataSource", "ODBCTranslator"]),
            "MsiPublishAssemblies" | "MsiUnpublishAssemblies" => self.skipped(name, &["MsiAssembly"]),
            "PublishComponents" | "UnpublishComponents" => self.skipped(name, &["PublishComponent"]),
            "RegisterComPlus" | "UnregisterComPlus" => self.skipped(name, &["Complus"]),
            "PatchFiles" => self.skipped(name, &["Patch"]),
            "MsiConfigureServices" => self.skipped(name, &["MsiServiceConfig", "MsiServiceConfigFailureActions"]),
            "BindImage" | "IsolateComponents" | "AllocateRegistrySpace" | "SetODBCFolders" | "InstallSFPCatalogFile" | "ValidateProductID" | "DisableRollback" | "UnpublishAssemblies" => Ok(()),
            _ => {
                // Eine Aktion, die es nirgends gibt. Windows meldet das und macht weiter.
                self.world.log(&format!("Die Aktion {name} gibt es nicht."));
                Ok(())
            }
        }
    }
    fn skipped(&self, name: &str, tables: &[&str]) -> Flow {
        for table in tables {
            let has_rows = self.database.borrow_mut().prepare(table) && self.database.borrow().table(table).is_some_and(|table| !table.rows.is_empty());
            if has_rows {
                self.world.log(&format!("{name}: Das kann NyuOS nicht, die Tabelle {table} bleibt ohne Wirkung."));
            }
        }
        Ok(())
    }
    fn launch_conditions(&mut self) -> Flow {
        for row in self.rows("SELECT `Condition`, `Description` FROM `LaunchCondition`", &[]) {
            if !self.check(&row.text(1)).allows() {
                let text = self.text(&row.text(2));
                self.world.log(&format!("Bedingung nicht erfüllt: {}", row.text(1)));
                let mut record = crate::Record::new(0);
                record.set(0, crate::Field::text(&text));
                self.world.message(super::ERROR, &record, &text);
                return Err(Stop::FAILED);
            }
        }
        Ok(())
    }
    fn validate(&mut self) -> Flow {
        self.need_selection()?;
        if self.whose == Whose::Everyone && !self.world.is_admin() && self.get("ACTION") != "ADMIN" {
            return Err(self.error(1925, &[]));
        }
        self.keep_present();
        // Ist danach nichts mehr übrig, wird das Produkt ganz entfernt.
        use super::products::state::{ABSENT, LOCAL};
        let gone = self.product.is_some() && self.features.iter().all(|one| one.installed != LOCAL || one.action == ABSENT) && self.features.iter().all(|one| one.action != LOCAL);
        if gone && self.is_set("REMOVE") {
            self.set("REMOVE", "ALL");
        }
        let missing = self.missing_space();
        if missing > 0 {
            return Err(self.error(1601, &[&missing.div_ceil(1 << 20).to_string()]));
        }
        Ok(())
    }

    fn folders(&mut self, on: bool) -> Flow {
        let mut all = BTreeSet::new();
        for row in self.rows("SELECT `Directory_`, `Component_` FROM `CreateFolder`", &[]) {
            let folder = row.text(1);
            if on && self.comes(&row.text(2)) {
                let path = self.path(&folder);
                self.unsafe_path(&path)?;
                self.step(Step::Folder(path));
            } else if !on && self.goes(&row.text(2)) {
                all.insert(folder);
            }
        }
        self.drop_folders(all);
        if on {
            self.permissions()?;
        }
        Ok(())
    }
    /// Rechte an Ordnern, Dateien und Schlüsseln. Nur die neuere Tabelle, die ältere nennt Konten einzeln.
    fn permissions(&mut self) -> Flow {
        self.skipped("LockPermissions", &["LockPermissions"])?;
        for row in self.rows("SELECT `LockObject`, `Table`, `SDDLText`, `Condition` FROM `MsiLockPermissionsEx`", &[]) {
            if !self.check(&row.text(4)).allows() {
                continue;
            }
            let (object, rights) = (row.text(1), self.text(&row.text(3)));
            let (path, key) = match &*row.text(2) {
                "CreateFolder" => {
                    let used = self.rows("SELECT `Component_` FROM `CreateFolder` WHERE `Directory_`=?", &[&object]).iter().any(|row| self.comes(&row.text(1)));
                    (Some(self.path(&object)).filter(|_| used), None)
                }
                "File" => {
                    let used = self.rows("SELECT `Component_` FROM `File` WHERE `File`=?", &[&object]).iter().any(|row| self.comes(&row.text(1)));
                    (self.file_path(&object).filter(|path| used && !self.is_system(path)), None)
                }
                "Registry" => {
                    let rows = self.rows("SELECT `Root`, `Key`, `Component_` FROM `Registry` WHERE `Registry`=?", &[&object]);
                    let key = rows.first().filter(|row| self.comes(&row.text(3))).and_then(|row| self.registry_key(row.get(1).to_int().unwrap_or(-1), &row.text(2), self.component(&row.text(3))?.is_wide()));
                    (None, key)
                }
                _ => continue,
            };
            if path.is_some() || key.is_some() {
                self.lasting.push(Step::Secure { path: path.map(|path| path.trim_end_matches('\\').into()), key, rights });
            }
        }
        Ok(())
    }

    /// `root` wie in der Tabelle `Registry`: -1 je nachdem, für wen installiert wird
    pub(super) fn registry_key(&self, root: i32, path: &str, wide: bool) -> Option<Key> {
        let path = self.text(path);
        let path = path.trim_matches('\\');
        if path.is_empty() || path.contains('\0') {
            return None;
        }
        let own = if self.whose == Whose::Everyone { Hive::Machine } else { Hive::User };
        Some(match root {
            -1 => Key::new(own, path, wide),
            0 => Key::new(own, &format!(r"SOFTWARE\Classes\{path}"), wide),
            1 => Key::new(Hive::User, path, wide),
            2 => Key::new(Hive::Machine, path, wide),
            3 => Key::new(Hive::Users, path, wide),
            _ => return None,
        })
    }
    fn registry(&mut self, on: bool) -> Flow {
        for row in self.rows("SELECT `Root`, `Key`, `Name`, `Value`, `Component_` FROM `Registry`", &[]) {
            let component = row.text(5);
            if !(if on { self.comes(&component) } else { self.goes(&component) }) {
                continue;
            }
            let wide = self.component(&component).is_some_and(super::Component::is_wide);
            let Some(key) = self.registry_key(row.get(1).to_int().unwrap_or(-1), &row.text(2), wide) else { return Err(self.error(1402, &[&row.text(2), "161"])) };
            let (name, value) = (self.text(&row.text(3)), self.text(&row.text(4)));
            let is_mark = row.text(4).is_empty() && matches!(&*name, "+" | "-" | "*");
            match (on, is_mark) {
                (true, true) => if name != "-" { self.step(Step::MakeKey(key)) },
                (false, true) => self.step(if name == "+" { Step::DropEmpty(key) } else { Step::DropKey(key) }),
                (true, false) if value.contains('\0') => {
                    let (front, back) = (value.starts_with('\0'), value.ends_with('\0'));
                    let new: Vec<String> = value.split('\0').filter(|part| !part.is_empty()).map(String::from).collect();
                    // Vorn offen heißt: hinten anhängen. Offen an beiden Seiten ist eine ganze Liste.
                    self.step(match front != back {
                        true => Step::Join { key, name, new, front: back, remove: false, separator: "\0".into(), kind: MULTI },
                        false => Step::Set { key, name, value: Value::multi(&new) },
                    });
                }
                (true, false) => {
                    let Some(value) = registry_value(&value) else { return Err(self.error(1406, &[&name, &key.path, "13"])) };
                    self.step(Step::Set { key, name, value });
                }
                (false, false) => {
                    let (front, back) = (value.starts_with('\0'), value.ends_with('\0'));
                    if value.contains('\0') && front != back {
                        let new = value.split('\0').filter(|part| !part.is_empty()).map(String::from).collect();
                        self.step(Step::Join { key: key.clone(), name, new, front, remove: true, separator: "\0".into(), kind: MULTI });
                    } else {
                        self.step(Step::Unset { key: key.clone(), name });
                    }
                    self.step(Step::DropEmpty(key));
                }
            }
        }
        if !on {
            // Was eine neue Komponente aufräumen will
            for row in self.rows("SELECT `Root`, `Key`, `Name`, `Component_` FROM `RemoveRegistry`", &[]) {
                if !self.comes(&row.text(4)) {
                    continue;
                }
                let wide = self.component(&row.text(4)).is_some_and(super::Component::is_wide);
                let Some(key) = self.registry_key(row.get(1).to_int().unwrap_or(-1), &row.text(2), wide) else { continue };
                let name = self.text(&row.text(3));
                self.step(if name == "-" { Step::DropKey(key) } else { Step::Unset { key, name } });
            }
        }
        Ok(())
    }
    fn variables(&mut self, on: bool) -> Flow {
        let mut changed = false;
        for row in self.rows("SELECT `Name`, `Value`, `Component_` FROM `Environment`", &[]) {
            let raw = row.text(1);
            let name = raw.trim_start_matches(['=', '+', '-', '!', '*']);
            let marks = &raw[..raw.len() - name.len()];
            let has = |mark: char| marks.contains(mark);
            let (comes, goes) = (on && self.comes(&row.text(3)), !on && self.goes(&row.text(3)));
            if !comes && !goes || name.is_empty() || name.contains(['=', '\0']) {
                continue;
            }
            let key = if has('*') { Key::new(Hive::Machine, ENVIRONMENT, true) } else { Key::new(Hive::User, "Environment", true) };
            let (name, value) = (name.to_string(), self.text(&row.text(2)));
            // `[~];neu` hängt an, `neu;[~]` stellt voran.
            let (front, back) = (value.starts_with('\0'), value.ends_with('\0'));
            let inner = value.trim_matches('\0');
            let separator = if front { inner.chars().next() } else { inner.chars().last() }.filter(|c| !c.is_alphanumeric()).map_or(";".into(), String::from);
            let parts: Vec<String> = inner.split(&*separator).filter(|part| !part.is_empty()).map(String::from).collect();
            let kind = if value.contains('%') { EXPAND } else { TEXT };
            let remove = goes && has('-') || comes && has('!');
            if goes && !remove || comes && !remove && has('+') && !has('=') && self.world.value(&key, &name).is_some() {
                continue;
            }
            self.step(match (front || back, remove) {
                (true, _) => Step::Join { key, name, new: parts, front: back, remove, separator, kind },
                // Beim Entfernen zählt, ob noch dasteht, was von hier kam.
                (false, true) => if value.is_empty() || comes || self.world.value(&key, &name).and_then(|old| old.to_text()).as_deref() == Some(inner) { Step::Unset { key, name } } else { continue },
                (false, false) if inner.is_empty() => Step::Unset { key, name },
                (false, false) => Step::Set { key, name, value: Value { kind, ..Value::text(inner) } },
            });
            changed = true;
        }
        if changed {
            self.step(Step::News(News::Environment));
        }
        Ok(())
    }

    /// Der Ordner für Symbole, die es sonst nirgends als Datei gibt
    pub(super) fn icon_folder(&self) -> String {
        match &self.whose {
            Whose::Everyone => format!("{}Installer\\{}\\", self.windows, self.get("ProductCode")),
            Whose::User(_) => format!("{}Microsoft\\Installer\\{}\\", self.get("AppDataFolder"), self.get("ProductCode")),
        }
    }
    pub(super) fn icon(&self, name: &str) -> Option<String> {
        // Der Name wird zu einer Datei.
        super::is_name(name).then(|| self.icon_folder() + name)
    }
    fn shortcuts(&mut self, on: bool) -> Flow {
        let mut folders = BTreeSet::new();
        for row in self.rows("SELECT `Directory_`, `Name`, `Component_`, `Target`, `Arguments`, `Description`, `Hotkey`, `Icon_`, `IconIndex`, `ShowCmd`, `WkDir`, `Shortcut` FROM `Shortcut`", &[]) {
            let component = row.text(3);
            if !(if on { self.comes(&component) } else { self.goes(&component) }) {
                continue;
            }
            let name = row.text(2);
            let name = long_name(&name);
            let name = if name.to_lowercase().ends_with(".lnk") || name.to_lowercase().ends_with(".url") { name.to_string() } else { format!("{name}.lnk") };
            let path = self.path(&row.text(1)) + &name;
            self.unsafe_path(&path)?;
            if !on {
                folders.insert(row.text(1));
                self.step(Step::Delete(path));
                continue;
            }
            // Statt eines Ziels kann ein Merkmal dastehen, dann ist es die Hauptdatei der Komponente.
            let target = row.text(4);
            let target = if self.feature(&target).is_some() { self.component(&component).map(|one| self.key_of(one)).unwrap_or_default() } else { self.text(&target) };
            let mut properties = Vec::new();
            for extra in self.rows("SELECT `PropertyKey`, `PropVariantValue` FROM `MsiShortcutProperty` WHERE `Shortcut_`=?", &[&row.text(12)]) {
                // Die Kennung für die Taskleiste
                const APP: ([u8; 16], u32) = ([0x55, 0x28, 0x4c, 0x9f, 0x79, 0x9f, 0x39, 0x4b, 0xa8, 0xd0, 0xe1, 0xd4, 0x2d, 0xe1, 0xd5, 0xf3], 5);
                if extra.text(1).eq_ignore_ascii_case("System.AppUserModel.ID") || extra.text(1).eq_ignore_ascii_case("{9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3}, 5") {
                    properties.push(Property { set: APP.0, number: APP.1, kind: link::TEXT, value: units(&self.text(&extra.text(2))).iter().flat_map(|unit| unit.to_le_bytes()).collect() });
                }
            }
            let icon = Some(row.text(8)).filter(|icon| !icon.is_empty()).and_then(|icon| self.icon(&icon)).map(|icon| (units(&icon), row.get(9).to_int().unwrap_or(0)));
            let folder = if row.text(11).is_empty() { folder_of(&target).trim_end_matches('\\').to_string() } else { self.path(&row.text(11)).trim_end_matches('\\').into() };
            let link = Link { target: units(&target), arguments: units(&self.text(&row.text(5))), folder: units(&folder), icon, description: units(&self.text(&row.text(6))), keys: row.get(7).to_int().unwrap_or(0) as u16,
                show: row.get(10).to_int().unwrap_or(1) as u32, properties, admin: false };
            let Some(data) = link::write(&link, &units(&target), target.ends_with('\\')) else { return Err(self.error(1304, &[&path, "13"])) };
            self.step(Step::Write { path, data });
        }
        self.drop_folders(folders);
        Ok(())
    }

    fn install_services(&mut self) -> Flow {
        const VITAL: i32 = 0x8000;
        for row in self.rows("SELECT `Name`, `DisplayName`, `ServiceType`, `StartType`, `ErrorControl`, `LoadOrderGroup`, `Dependencies`, `StartName`, `Password`, `Arguments`, `Component_`, `Description` FROM `ServiceInstall`", &[]) {
            let component = row.text(11);
            if !self.comes(&component) {
                continue;
            }
            let program = self.component(&component).map(|one| self.key_of(one)).unwrap_or_default();
            self.unsafe_path(&program)?;
            let [name, display, group, needs, account, password, words, description] = [1, 2, 6, 7, 8, 9, 10, 12].map(|at| self.text(&row.text(at)));
            let (kind, error) = (row.get(3).to_int().unwrap_or(0x10), row.get(5).to_int().unwrap_or(1));
            // Treiber lädt NyuOS nicht.
            if kind & 0x30 == 0 {
                return Err(self.error(1923, &[&name, "50"]));
            }
            let command = if words.is_empty() { format!("\"{program}\"") } else { format!("\"{program}\" {words}") };
            let service = Service { display: if display.is_empty() { name.clone() } else { display }, name, kind: kind as u32, start: row.get(4).to_int().unwrap_or(3) as u32, error: (error & 3) as u32, command, group,
                needs: needs.split('\0').filter(|name| !name.is_empty()).map(String::from).collect(), account, password, description };
            self.step(Step::AddService(service, error & VITAL != 0));
        }
        Ok(())
    }
    fn control_services(&mut self, coming: i32, going: i32) -> Flow {
        for row in self.rows("SELECT `Name`, `Event`, `Arguments`, `Wait`, `Component_` FROM `ServiceControl`", &[]) {
            let (component, event) = (row.text(5), row.get(2).to_int().unwrap_or(0));
            if !(event & coming != 0 && self.comes(&component) || event & going != 0 && self.goes(&component)) {
                continue;
            }
            // Ohne Angabe wird gewartet.
            let (name, wait) = (self.text(&row.text(1)), row.get(4).to_int().unwrap_or(1) != 0);
            let words = self.text(&row.text(3)).split('\0').filter(|word| !word.is_empty()).map(String::from).collect();
            self.step(match coming {
                1 => Step::StartService(name, words, wait),
                2 => Step::StopService(name, wait),
                _ => Step::DropService(name),
            });
        }
        Ok(())
    }
    fn fonts(&mut self, on: bool) -> Flow {
        let mut changed = false;
        for row in self.rows("SELECT `File_`, `FontTitle` FROM `Font`", &[]) {
            let file = row.text(1);
            let component = self.rows("SELECT `Component_` FROM `File` WHERE `File`=?", &[&file]).first().map(|row| row.text(1)).unwrap_or_default();
            if !(if on { self.comes(&component) } else { self.goes(&component) }) {
                continue;
            }
            let Some(path) = self.file_path(&file) else { continue };
            let is_central = same(folder_of(&path), &self.path("FontsFolder")) && self.whose == Whose::Everyone;
            let key = Key::new(if self.whose == Whose::Everyone { Hive::Machine } else { Hive::User }, FONTS, true);
            let value = if is_central { path.rsplit('\\').next().unwrap_or("").to_string() } else { path.clone() };
            // Der Name steht in der Datei, und die liegt erst im zweiten Durchgang da.
            self.step(Step::Font { path, title: row.text(2), key, value, on });
            changed = true;
        }
        if changed {
            self.step(Step::News(News::Fonts));
        }
        Ok(())
    }
    pub(super) fn font_title(&self, path: &str) -> Option<String> {
        let file = self.world.open(path).ok()?;
        let name = font_title(&super::files::whole(&*file, 1 << 28)?)?;
        Some(format!("{name} (TrueType)"))
    }
    fn register(&mut self, on: bool) -> Flow {
        for row in self.rows("SELECT `File_` FROM `SelfReg`", &[]) {
            let file = row.text(1);
            let component = self.rows("SELECT `Component_` FROM `File` WHERE `File`=?", &[&file]).first().map(|row| row.text(1)).unwrap_or_default();
            let used = if on { self.comes(&component) } else { self.goes(&component) };
            if let Some(path) = self.file_path(&file).filter(|_| used) {
                let is_wide = self.component(&component).is_some_and(super::Component::is_wide);
                self.step(Step::Register { path, on, is_wide });
            }
        }
        Ok(())
    }
    fn remove_related(&mut self) -> Flow {
        if self.product.is_some() {
            return Ok(());
        }
        // Was bisher vorgesehen ist, gehört davor.
        self.run_steps()?;
        for (product, may_fail) in core::mem::take(&mut self.related) {
            self.world.log(&format!("Entfernt wird die ältere Fassung {}.", product.code));
            let code = self.remove_other(&product);
            if code != code::SUCCESS && code != code::SUCCESS_REBOOT_REQUIRED && !may_fail {
                return Err(self.error(2762, &["RemoveExistingProducts", &format!("{} endete mit {code}.", product.code)]));
            }
        }
        // Die gemeinsamen Komponenten gehören jetzt uns allein.
        let old = core::mem::take(&mut self.components);
        self.read_components();
        for (one, old) in self.components.iter_mut().zip(old) {
            (one.action, one.enabled, one.kept) = (old.action, old.enabled, old.kept);
        }
        Ok(())
    }
}
#[cfg(test)]
mod test {
    use super::*;
    #[test]
    fn values() {
        assert_eq!(registry_value("#5"), Some(Value::number(5)));
        assert_eq!(registry_value("#-1"), Some(Value::number(u32::MAX)));
        assert_eq!(registry_value("#x0aFf1"), Some(Value { kind: BINARY, data: [0x0, 0xaf, 0xf1].into() }));
        assert_eq!(registry_value("#%%PATH%"), Some(Value::expand("%PATH%")));
        assert_eq!(registry_value("##5"), Some(Value::text("#5")));
        assert_eq!(registry_value("#wort"), None);
        assert_eq!(registry_value(""), Some(Value::text("")));
    }
}
