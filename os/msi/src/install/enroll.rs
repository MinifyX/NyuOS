// SPDX-License-Identifier: GPL-2.0-or-later
//! Einträge über das Produkt selbst: was installiert ist, wem welche Komponente gehört und was in der Programmliste steht
use super::{execute::Step, products::{packed, state::*}, transform, world::{Key, Value}, Component, Flow, Session, Whose};
use alloc::{format, string::String, vec::Vec};

/// Wer eine Komponente für immer behält
const FOREVER: &str = "00000000000000000000000000000000";

impl Session {
    fn own(&self) -> String {
        packed(&self.get("ProductCode")).unwrap_or_default()
    }
    fn put(&mut self, key: &Key, name: &str, value: Value) {
        self.step(Step::Set { key: key.clone(), name: name.into(), value });
    }
    /// `ProcessComponents`
    pub(super) fn enroll_components(&mut self) -> Flow {
        let own = self.own();
        for one in self.components.clone() {
            let Some(id) = packed(&one.id) else { continue };
            let key = self.whose.data("Components", &id);
            if one.action == LOCAL {
                let path = self.key_of(&one);
                self.put(&key, &own, Value::text(&path));
                if one.has(Component::PERMANENT) {
                    self.put(&key, FOREVER, Value::text(&path));
                }
            } else if one.action == ABSENT && one.own {
                self.step(Step::Unset { key: key.clone(), name: own.clone() });
                self.step(Step::DropEmpty(key));
            }
        }
        Ok(())
    }
    /// Merkmale mit dem darüber. Ein Zeichen 6 davor heißt: nicht installiert.
    pub(super) fn enroll_features(&mut self) -> Flow {
        let own = self.own();
        let (public, data) = (self.whose.public("Features", &own), self.whose.data("Products", &own).child("Features"));
        if self.is_removing_all() {
            self.step(Step::DropKey(public));
            return Ok(());
        }
        if !self.has_work() && self.product.is_some() {
            return Ok(());
        }
        for one in self.features.clone() {
            let there = one.action == LOCAL || one.action == UNKNOWN && one.installed == LOCAL;
            let text = if there { one.parent.clone() } else { format!("\u{6}{}", one.parent) };
            self.put(&public, &one.name, Value::text(&text));
            self.put(&data, &one.name, Value::text(&one.parent));
        }
        Ok(())
    }
    /// Der Platz für das Paket, das zum Reparieren und Entfernen hierbleibt. Der Name kommt aus der Kennung, dann gibt es ihn nur einmal.
    fn kept_package(&self) -> String {
        let name = format!("{}.msi", self.own().to_lowercase());
        match &self.whose {
            Whose::Everyone => format!("{}Installer\\{name}", self.windows),
            Whose::User(_) => format!("{}Microsoft\\Installer\\{name}", self.get("AppDataFolder")),
        }
    }
    /// `PublishProduct`: die Kopie des Pakets, Symbole und die Einträge, nach denen andere suchen
    pub(super) fn enroll_product(&mut self) -> Flow {
        let own = self.own();
        let key = self.whose.public("Products", &own);
        let upgrade = packed(&self.get("UpgradeCode"));
        if self.is_removing_all() {
            self.step(Step::DropKey(key));
            if let Some(upgrade) = upgrade {
                let key = self.whose.public("UpgradeCodes", &upgrade);
                self.step(Step::Unset { key: key.clone(), name: own.clone() });
                self.step(Step::DropEmpty(key));
            }
            let folder = self.icon_folder();
            for name in self.world.list(folder.trim_end_matches('\\')) {
                self.step(Step::Delete(format!("{folder}{name}")));
            }
            self.step(Step::DropFolder(folder));
            let kept = self.kept_package();
            self.step(Step::Delete(kept));
            return Ok(());
        }
        let again = self.get("REINSTALLMODE").to_lowercase().contains('v');
        if self.product.is_some() && !again {
            return Ok(());
        }
        for row in self.rows("SELECT `Name`, `Data` FROM `Icon`", &[]) {
            if let (Some(path), crate::Field::Data(data)) = (self.icon(&row.text(1)), row.get(2)) {
                self.step(Step::Write { path, data: data.to_vec() });
            }
        }
        let kept = self.kept_package();
        if !super::same(&kept, &self.copy) {
            self.step(Step::CopyFile { from: self.copy.clone(), to: kept.clone(), moves: false });
        }
        // Auch die Transformationen, sonst passte beim Entfernen nichts mehr zusammen.
        let mut transforms = Vec::new();
        let folder = self.icon_folder();
        for (at, name) in self.transforms.clone().into_iter().enumerate() {
            if name.starts_with(':') {
                transforms.push(name);
                continue;
            }
            let to = format!("{folder}{at}.mst");
            if !super::same(&name, &to) {
                self.step(Step::CopyFile { from: name, to: to.clone(), moves: false });
            }
            transforms.push(to);
        }
        let version = transform::version(&self.get("ProductVersion"));
        let number = version[0] << 24 | (version[1] & 0xff) << 16 | version[2] & 0xffff;
        let texts = [("ProductName", self.get("ProductName")), ("PackageCode", packed(&self.get("PackageCode")).unwrap_or_default()), ("Clients", ":".into())];
        for (name, value) in texts {
            self.put(&key, name, Value::text(&value));
        }
        let numbers = [("Language", self.language()), ("Version", number), ("Assignment", u32::from(self.whose == Whose::Everyone)), ("AdvertiseFlags", 0x184), ("InstanceType", 0),
            ("AuthorizedLUAApp", 0), ("DeploymentFlags", 3)];
        for (name, value) in numbers {
            self.put(&key, name, Value::number(value));
        }
        if !transforms.is_empty() {
            self.put(&key, "Transforms", Value::expand(&transforms.join(";")));
        }
        if let Some(icon) = Some(self.get("ARPPRODUCTICON")).filter(|icon| !icon.is_empty()).and_then(|icon| self.icon(&icon)) {
            self.put(&key, "ProductIcon", Value::text(&icon));
        }
        let (package, root) = (self.get("OriginalDatabase"), self.source_root());
        let list = key.child("SourceList");
        self.put(&list, "PackageName", Value::text(package.rsplit('\\').next().unwrap_or("")));
        self.put(&list, "LastUsedSource", Value::expand(&format!("n;1;{root}")));
        self.put(&list.child("Net"), "1", Value::expand(&root));
        self.put(&list.child("Media"), "1", Value::text(";"));
        if let Some(upgrade) = upgrade {
            let key = self.whose.public("UpgradeCodes", &upgrade);
            self.put(&key, &own, Value::text(""));
        }
        Ok(())
    }
    /// `RegisterProduct`: die Programmliste und die Einzelheiten
    pub(super) fn enroll_listing(&mut self) -> Flow {
        let (code, own) = (self.get("ProductCode"), self.own());
        let wide = self.is_set("System64Folder");
        let (details, listed) = (self.whose.data("Products", &own), self.whose.listed(&code, wide));
        if self.is_removing_all() {
            self.step(Step::DropKey(details));
            self.step(Step::DropKey(listed));
            return Ok(());
        }
        if self.product.is_some() && !self.is_set("REINSTALL") {
            return Ok(());
        }
        let version = transform::version(&self.get("ProductVersion"));
        let size = self.rows("SELECT `Component_`, `FileSize` FROM `File`", &[]).iter().filter(|row| self.component(&row.text(1)).is_some_and(|one| one.action == LOCAL || one.action == UNKNOWN && one.own))
            .map(|row| row.get(2).to_int().unwrap_or(0).max(0) as u64).sum::<u64>();
        let mut texts: Vec<(&str, String)> = [("DisplayName", "ProductName"), ("DisplayVersion", "ProductVersion"), ("Publisher", "Manufacturer"), ("Contact", "ARPCONTACT"), ("Comments", "ARPCOMMENTS"), ("HelpLink", "ARPHELPLINK"),
            ("HelpTelephone", "ARPHELPTELEPHONE"), ("InstallLocation", "ARPINSTALLLOCATION"), ("Readme", "ARPREADME"), ("URLInfoAbout", "ARPURLINFOABOUT"), ("URLUpdateInfo", "ARPURLUPDATEINFO"), ("Size", "ARPSIZE"),
            ("AuthorizedCDFPrefix", "ARPAUTHORIZEDCDFPREFIX")].iter().map(|&(name, property)| (name, self.get(property))).collect();
        let root = self.source_root();
        texts.extend([("InstallSource", root), ("InstallDate", self.world.today())]);
        if let Some(icon) = Some(self.get("ARPPRODUCTICON")).filter(|icon| !icon.is_empty()).and_then(|icon| self.icon(&icon)) {
            texts.push(("DisplayIcon", icon));
        }
        // Zum Ändern bräuchte es die Dialoge des Pakets, deshalb führt beides zum Entfernen.
        let change = format!("MsiExec.exe /X{code}");
        let mut numbers = Vec::from([("WindowsInstaller", 1), ("Language", self.language()), ("Version", version[0] << 24 | (version[1] & 0xff) << 16 | version[2] & 0xffff),
            ("VersionMajor", version[0]), ("VersionMinor", version[1]), ("EstimatedSize", (size / 1024) as u32)]);
        for (name, property) in [("NoModify", "ARPNOMODIFY"), ("NoRemove", "ARPNOREMOVE"), ("NoRepair", "ARPNOREPAIR"), ("SystemComponent", "ARPSYSTEMCOMPONENT")] {
            if self.is_set(property) {
                numbers.push((name, 1));
            }
        }
        let kept = self.kept_package();
        let properties = details.child("InstallProperties");
        for key in [&properties, &listed] {
            for (name, value) in &texts {
                self.put(key, name, Value::text(value));
            }
            for (name, value) in &numbers {
                self.put(key, name, Value::number(*value));
            }
            self.put(key, "UninstallString", Value::expand(&change));
            self.put(key, "ModifyPath", Value::expand(&change));
        }
        self.put(&properties, "LocalPackage", Value::text(&kept));
        self.put(&properties, "PackageName", Value::text(self.get("OriginalDatabase").rsplit('\\').next().unwrap_or("")));
        for name in ["Usage", "Patches"] {
            self.step(Step::MakeKey(details.child(name)));
        }
        Ok(())
    }
    pub(super) fn enroll_user(&mut self) -> Flow {
        if self.is_removing_all() || self.product.is_some() {
            return Ok(());
        }
        let key = self.whose.data("Products", &self.own()).child("InstallProperties");
        for (name, property) in [("RegOwner", "USERNAME"), ("RegCompany", "COMPANYNAME"), ("ProductID", "ProductID")] {
            let value = self.get(property);
            self.put(&key, name, Value::text(if value.is_empty() && name == "ProductID" { "none" } else { &value }));
        }
        Ok(())
    }
}
