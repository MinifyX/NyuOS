// SPDX-License-Identifier: GPL-2.0-or-later
//! Klassen (COM), Dateiarten und Typbibliotheken aus den eigenen Tabellen eines Pakets
use super::{execute::Step, products::is_guid, world::{Key, News, Value}, Flow, Session};
use crate::Record;
use alloc::{format, string::{String, ToString}, vec::Vec};

/// Ein Wert unter `HKEY_CLASSES_ROOT`
struct Entry {
    path: String,
    name: String,
    value: String,
}
impl Session {
    fn feature_comes(&self, name: &str) -> bool {
        self.feature(name).is_some_and(|one| one.action == super::products::state::LOCAL)
    }
    /// `name` ist die Aktion. Jede kümmert sich um ihre Tabelle.
    pub(super) fn classes(&mut self, name: &str, on: bool) -> Flow {
        let name = name.trim_start_matches("Un").trim_start_matches(['R', 'r']).trim_start_matches("egister");
        let used = |session: &Session, component: &str| if on { session.comes(component) } else { session.goes(component) };
        // Einträge, und was beim Entfernen im Ganzen verschwindet
        let (mut all, mut trees): (Vec<(bool, Entry)>, Vec<(bool, String)>) = Default::default();
        let put = |all: &mut Vec<(bool, Entry)>, wide: bool, path: String, name: &str, value: &str| all.push((wide, Entry { path, name: name.into(), value: value.into() }));
        match name {
            "ClassInfo" => {
                for row in self.rows("SELECT `CLSID`, `Context`, `Component_`, `ProgId_Default`, `Description`, `AppId_`, `FileTypeMask`, `Icon_`, `IconIndex`, `DefInprocHandler`, `Argument` FROM `Class`", &[]) {
                    let (class, component) = (row.text(1), row.text(3));
                    if !used(self, &component) || !is_guid(&class) {
                        continue;
                    }
                    let Some(one) = self.component(&component).cloned() else { continue };
                    let (wide, server) = (one.is_wide(), self.key_of(&one));
                    let (path, context) = (format!(r"CLSID\{class}"), row.text(2));
                    if !matches!(&*context, "LocalServer" | "LocalServer32" | "InprocServer" | "InprocServer32") {
                        continue;
                    }
                    trees.push((wide, path.clone()));
                    put(&mut all, wide, path.clone(), "", &row.text(5));
                    let words = self.text(&row.text(11));
                    let server = if context.starts_with("Local") && server.contains(' ') { format!("\"{server}\"") } else { server };
                    put(&mut all, wide, format!(r"{path}\{context}"), "", if words.is_empty() { server } else { format!("{server} {words}") }.as_str());
                    if !row.text(4).is_empty() {
                        put(&mut all, wide, format!(r"{path}\ProgID"), "", &row.text(4));
                        for other in self.rows("SELECT `ProgId` FROM `ProgId` WHERE `ProgId_Parent`=?", &[&row.text(4)]) {
                            put(&mut all, wide, format!(r"{path}\VersionIndependentProgID"), "", &other.text(1));
                        }
                    }
                    if !row.text(6).is_empty() {
                        put(&mut all, wide, path.clone(), "AppID", &row.text(6));
                    }
                    if let Some(icon) = self.icon_text(&row, 8, 9) {
                        put(&mut all, wide, format!(r"{path}\DefaultIcon"), "", &icon);
                    }
                    let handler = match &*row.text(10) {
                        "" => String::new(),
                        "1" | "2" | "3" => "ole32.dll".into(),
                        other => other.to_string(),
                    };
                    if !handler.is_empty() {
                        put(&mut all, wide, format!(r"{path}\InprocHandler32"), "", &handler);
                    }
                    for (at, mask) in row.text(7).split(';').filter(|mask| !mask.is_empty()).enumerate() {
                        put(&mut all, wide, format!(r"FileType\{class}\{at}"), "", mask);
                        trees.push((wide, format!(r"FileType\{class}")));
                    }
                }
                for row in self.rows("SELECT `AppId`, `RemoteServerName`, `LocalService`, `ServiceParameters`, `DllSurrogate`, `ActivateAtStorage`, `RunAsInteractiveUser` FROM `AppId`", &[]) {
                    // Eine Nummer gehört zu den Klassen, die sie nennen.
                    let id = row.text(1);
                    let owner = self.rows("SELECT `Component_` FROM `Class` WHERE `AppId_`=?", &[&id]).iter().map(|row| row.text(1)).find(|component| used(self, component));
                    let Some(wide) = owner.and_then(|owner| self.component(&owner).map(|one| one.is_wide())).filter(|_| is_guid(&id)) else { continue };
                    let path = format!(r"AppID\{id}");
                    trees.push((wide, path.clone()));
                    put(&mut all, wide, path.clone(), "", "");
                    for (at, name) in [(2, "RemoteServerName"), (3, "LocalService"), (4, "ServiceParameters"), (5, "DllSurrogate")] {
                        let value = self.text(&row.text(at));
                        if !value.is_empty() {
                            put(&mut all, wide, path.clone(), name, &value);
                        }
                    }
                    for (at, name, value) in [(6, "ActivateAtStorage", "Y"), (7, "RunAs", "Interactive User")] {
                        if row.get(at).to_int() == Some(1) {
                            put(&mut all, wide, path.clone(), name, value);
                        }
                    }
                }
            }
            "ProgIdInfo" => {
                for row in self.rows("SELECT `ProgId`, `ProgId_Parent`, `Class_`, `Description`, `Icon_`, `IconIndex` FROM `ProgId`", &[]) {
                    let (id, parent) = (row.text(1), row.text(2));
                    // Der ohne Fassung hat selbst keine Klasse, sie steht beim anderen.
                    let class = Some(row.text(3)).filter(|class| !class.is_empty()).or_else(|| self.rows("SELECT `Class_` FROM `ProgId` WHERE `ProgId`=?", &[&parent]).first().map(|row| row.text(1))).unwrap_or_default();
                    let by_class = self.rows("SELECT `Component_` FROM `Class` WHERE `CLSID`=?", &[&class]);
                    let by_ending = self.rows("SELECT `Component_` FROM `Extension` WHERE `ProgId_`=?", &[&id]);
                    let owner = by_class.iter().chain(&by_ending).map(|row| row.text(1)).find(|component| used(self, component));
                    let Some(wide) = owner.and_then(|owner| self.component(&owner).map(|one| one.is_wide())).filter(|_| is_plain(&id)) else { continue };
                    trees.push((wide, id.clone()));
                    put(&mut all, wide, id.clone(), "", &row.text(4));
                    if !class.is_empty() {
                        put(&mut all, wide, format!(r"{id}\CLSID"), "", &class);
                    }
                    if !parent.is_empty() {
                        put(&mut all, wide, format!(r"{id}\CurVer"), "", &parent);
                    }
                    if let Some(icon) = self.icon_text(&row, 5, 6) {
                        put(&mut all, wide, format!(r"{id}\DefaultIcon"), "", &icon);
                    }
                }
            }
            "ExtensionInfo" => {
                for row in self.rows("SELECT `Extension`, `Component_`, `ProgId_`, `MIME_`, `Feature_` FROM `Extension`", &[]) {
                    let (ending, component, id) = (row.text(1), row.text(2), row.text(3));
                    let wanted = used(self, &component) && (!on || self.feature_comes(&row.text(5)) || self.product.is_some());
                    let Some(one) = self.component(&component).cloned().filter(|_| wanted && is_plain(&ending)) else { continue };
                    let (wide, program) = (one.is_wide(), self.key_of(&one));
                    let path = format!(".{ending}");
                    put(&mut all, wide, path.clone(), "", &id);
                    if !row.text(4).is_empty() {
                        put(&mut all, wide, path, "Content Type", &row.text(4));
                    }
                    if id.is_empty() || !is_plain(&id) {
                        continue;
                    }
                    for verb in self.rows("SELECT `Verb`, `Command`, `Argument` FROM `Verb` WHERE `Extension_`=? ORDER BY `Sequence`", &[&ending]) {
                        if !is_plain(&verb.text(1)) {
                            continue;
                        }
                        let path = format!(r"{id}\shell\{}", verb.text(1));
                        trees.push((wide, path.clone()));
                        if !verb.text(2).is_empty() {
                            put(&mut all, wide, path.clone(), "", &self.text(&verb.text(2)));
                        }
                        put(&mut all, wide, format!(r"{path}\command"), "", format!("\"{program}\" {}", self.text(&verb.text(3))).trim_end());
                    }
                }
                self.step(Step::News(News::Endings));
            }
            "MIMEInfo" => {
                for row in self.rows("SELECT `ContentType`, `Extension_`, `CLSID` FROM `MIME`", &[]) {
                    let owner = self.rows("SELECT `Component_` FROM `Extension` WHERE `Extension`=?", &[&row.text(2)]).iter().map(|row| row.text(1)).find(|component| used(self, component));
                    let Some(wide) = owner.and_then(|owner| self.component(&owner).map(|one| one.is_wide())).filter(|_| is_plain(&row.text(1))) else { continue };
                    let path = format!(r"MIME\Database\Content Type\{}", row.text(1));
                    put(&mut all, wide, path.clone(), "Extension", &format!(".{}", row.text(2)));
                    if !row.text(3).is_empty() {
                        put(&mut all, wide, path, "CLSID", &row.text(3));
                    }
                }
            }
            _ => {
                for row in self.rows("SELECT `LibID`, `Language`, `Component_`, `Version`, `Description`, `Directory_` FROM `TypeLib`", &[]) {
                    let component = row.text(3);
                    let Some(one) = self.component(&component).cloned().filter(|_| used(self, &component) && is_guid(&row.text(1))) else { continue };
                    let (wide, file, number) = (one.is_wide(), self.key_of(&one), row.get(4).to_int().unwrap_or(0) as u32);
                    let path = format!(r"TypeLib\{}\{:x}.{:x}", row.text(1), number >> 8 & 0xffff, number & 0xff);
                    trees.push((wide, path.clone()));
                    put(&mut all, wide, path.clone(), "", &row.text(5));
                    put(&mut all, wide, format!(r"{path}\{:x}\{}", row.get(2).to_int().unwrap_or(0), if wide { "win64" } else { "win32" }), "", &file);
                    put(&mut all, wide, format!(r"{path}\FLAGS"), "", "0");
                    let folder = if row.text(6).is_empty() { super::folder_of(&file).to_string() } else { self.path(&row.text(6)) };
                    put(&mut all, wide, format!(r"{path}\HELPDIR"), "", folder.trim_end_matches('\\'));
                }
            }
        }
        let root = |wide: bool, path: &str| -> Key { self.whose.classes(wide).child(path) };
        let mut steps = Vec::new();
        if on {
            for (wide, entry) in all {
                let key = root(wide, &entry.path);
                // Ein leerer Standardwert ist nur der Schlüssel.
                steps.push(if entry.name.is_empty() && entry.value.is_empty() { Step::MakeKey(key) } else { Step::Set { key, name: entry.name, value: Value::text(&entry.value) } });
            }
        } else {
            for (wide, tree) in trees {
                let key = root(wide, &tree);
                let above = key.parent();
                steps.push(Step::DropKey(key));
                steps.extend(above.map(Step::DropEmpty));
            }
            for (wide, entry) in all {
                let key = root(wide, &entry.path);
                // Hat inzwischen ein anderes Programm die Dateiart übernommen, bleibt sie dort.
                if self.world.value(&key, &entry.name).and_then(|value| value.to_text()).as_deref() == Some(&*entry.value) {
                    steps.push(Step::Unset { key: key.clone(), name: entry.name });
                    steps.push(Step::DropEmpty(key));
                }
            }
        }
        steps.into_iter().for_each(|step| self.step(step));
        Ok(())
    }
    fn icon_text(&self, row: &Record, icon: usize, number: usize) -> Option<String> {
        let name = row.text(icon);
        if name.is_empty() { None } else { self.icon(&name).map(|path| format!("{path},{}", row.get(number).to_int().unwrap_or(0))) }
    }
}
/// Taugt der Text als Name eines einzelnen Schlüssels?
fn is_plain(name: &str) -> bool {
    !name.is_empty() && !name.contains(['\\', '\0']) && name.len() < 200
}
