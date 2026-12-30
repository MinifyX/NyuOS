// SPDX-License-Identifier: GPL-2.0-or-later
//! Installieren auf einem Rechner, den es nur im Speicher gibt. Dort kann jeder einzelne Schritt scheitern.
use super::{products::{packed, unpacked, Product}, world::*, *};
use crate::{base::Sheet, summary::Property};
use std::{cell::Cell, sync::Arc};
use verbund::Source;

const EIGHT: u64 = 1 << 32;
#[derive(Clone)]
struct Entry {
    path: String,
    data: Option<Arc<Sheet>>,
    attributes: u32,
    created: u64,
    changed: u64,
}
type Serve<'a> = &'a mut dyn FnMut(Ask) -> Answer;
struct Machine {
    files: RefCell<BTreeMap<String, Entry>>,
    keys: RefCell<BTreeMap<(Hive, bool, String), BTreeMap<String, (String, Value)>>>,
    services: RefCell<BTreeMap<String, (Service, bool)>>,
    /// So viele Änderungen gehen noch, dann scheitert eine.
    left: Cell<usize>,
    clock: Cell<u64>,
    lines: RefCell<Vec<String>>,
    functions: RefCell<Vec<String>>,
    admin: bool,
}
struct File(Arc<Sheet>, *const Machine);
impl Source for File {
    fn size(&self) -> verbund::Result<u64> {
        self.0.size()
    }
    fn read(&self, at: u64, target: &mut [u8]) -> verbund::Result<usize> {
        self.0.read(at, target)
    }
    fn write(&self, at: u64, data: &[u8]) -> verbund::Result<()> {
        // Der Rechner lebt in jedem Test länger als seine Dateien.
        unsafe { (*self.1).spend().map_err(|_| verbund::Fault::FULL)? };
        self.0.write(at, data)
    }
    fn resize(&self, size: u64) -> verbund::Result<()> {
        self.0.resize(size)
    }
    fn flush(&self) -> verbund::Result<()> {
        Ok(())
    }
}
const FOLDERS: [(&str, &str); 9] = [("WindowsFolder", r"C:\Windows\"), ("SystemFolder", r"C:\Windows\System32\"), ("System32Folder", r"C:\Windows\SysWOW64\"), ("ProgramFiles64Folder", r"C:\Program Files\"),
    ("ProgramFilesFolder", r"C:\Program Files (x86)\"), ("ProgramMenuFolder", r"C:\Nutzer\Menü\"), ("*ProgramMenuFolder", r"C:\Alle\Menü\"), ("AppDataFolder", r"C:\Nutzer\Daten\"), ("TempFolder", r"C:\Nutzer\Temp\")];
impl Machine {
    fn new() -> Rc<Machine> {
        let machine = Machine { files: Default::default(), keys: Default::default(), services: Default::default(), left: Cell::new(usize::MAX), clock: Cell::new(1000), lines: Default::default(), functions: Default::default(), admin: true };
        for (_, folder) in FOLDERS {
            machine.folders(folder);
        }
        machine.folders(r"C:\Windows\Installer\");
        machine.folders(r"C:\Quelle\");
        for hive in [Hive::User, Hive::Machine] {
            for wide in [false, true] {
                machine.keys.borrow_mut().insert((hive, wide, "software".into()), BTreeMap::new());
            }
        }
        Rc::new(machine)
    }
    fn folders(&self, path: &str) {
        for (at, _) in path.match_indices('\\').skip(1) {
            let path = &path[..at];
            self.files.borrow_mut().entry(path.to_lowercase()).or_insert(Entry { path: path.into(), data: None, attributes: 0x10, created: 0, changed: 0 });
        }
    }
    fn put(&self, path: &str, data: &[u8]) {
        let sheet = Arc::new(Sheet::default());
        sheet.write(0, data).unwrap();
        self.files.borrow_mut().insert(path.to_lowercase(), Entry { path: path.into(), data: Some(sheet), attributes: 0x20, created: 5, changed: 5 });
    }
    fn data(&self, path: &str) -> Option<Vec<u8>> {
        super::files::whole(&*self.files.borrow().get(&path.to_lowercase())?.data.clone()?, 1 << 30)
    }
    fn spend(&self) -> Done {
        let left = self.left.get();
        self.left.set(if left == 0 { usize::MAX } else { left - 1 });
        if left == 0 { Err(5) } else { Ok(()) }
    }
    fn shape(&self) -> Vec<String> {
        let mut all: Vec<String> = self.files.borrow().values().map(|one| text!("{} {:?}", one.path, one.data.as_ref().map(|data| super::files::whole(&**data, 1 << 30)))).collect();
        for ((hive, wide, path), values) in self.keys.borrow().iter() {
            all.push(text!("{hive:?} {wide} {path} {values:?}"));
        }
        all.extend(self.services.borrow().values().map(|service| text!("{service:?}")));
        all
    }
    fn key(&self, key: &Key) -> (Hive, bool, String) {
        (key.hive, key.wide, key.path.to_lowercase())
    }
    fn text(&self, hive: Hive, path: &str, name: &str) -> Option<String> {
        self.value(&Key::new(hive, path, true), name)?.to_text()
    }
}
impl World for Machine {
    fn look(&self, path: &str) -> Option<Look> {
        assert!(!path.ends_with('\\') || path.len() == 3, "{path}");
        if path.len() <= 3 {
            return Some(Look { is_folder: true, ..Look::default() });
        }
        let files = self.files.borrow();
        let one = files.get(&path.to_lowercase())?;
        Some(Look { size: one.data.as_ref().map_or(0, |data| data.size().unwrap()), is_folder: one.data.is_none(), attributes: one.attributes, created: one.created, changed: one.changed })
    }
    fn version(&self, path: &str) -> Option<([u16; 4], Vec<u32>)> {
        // Im Test beginnt eine Datei mit Fassung mit `V` und vier Ziffern.
        let data = self.data(path)?;
        (data.first() == Some(&b'V')).then(|| (core::array::from_fn(|at| u16::from(data[1 + at] - b'0')), Vec::new()))
    }
    fn list(&self, folder: &str) -> Vec<String> {
        let start = folder.to_lowercase() + "\\";
        self.files.borrow().iter().filter(|(path, _)| path.strip_prefix(&start).is_some_and(|rest| !rest.contains('\\'))).map(|(_, one)| one.path.rsplit('\\').next().unwrap().into()).collect()
    }
    fn open(&self, path: &str) -> Done<Arc<dyn Source>> {
        let data = self.files.borrow().get(&path.to_lowercase()).and_then(|one| one.data.clone()).ok_or(2u32)?;
        Ok(Arc::new(File(data, self)))
    }
    fn create(&self, path: &str) -> Done<Arc<dyn Source>> {
        self.spend()?;
        assert!(is_safe(path), "{path}");
        if self.look(path).is_some() {
            return Err(80);
        }
        if !self.look(folder_of(path).trim_end_matches('\\')).is_some_and(|look| look.is_folder) {
            return Err(3);
        }
        let (sheet, now) = (Arc::new(Sheet::default()), self.clock.get() + 1);
        self.clock.set(now);
        self.files.borrow_mut().insert(path.to_lowercase(), Entry { path: path.into(), data: Some(sheet.clone()), attributes: 0x20, created: now, changed: now });
        Ok(Arc::new(File(sheet, self)))
    }
    fn set_look(&self, path: &str, attributes: u32, changed: Option<u64>) -> Done {
        let mut files = self.files.borrow_mut();
        let one = files.get_mut(&path.to_lowercase()).ok_or(2u32)?;
        (one.attributes, one.changed) = (attributes, changed.unwrap_or(one.changed));
        Ok(())
    }
    fn make_folder(&self, path: &str) -> Done {
        self.spend()?;
        assert!(is_safe(path) && self.look(path).is_none(), "{path}");
        self.files.borrow_mut().insert(path.to_lowercase(), Entry { path: path.into(), data: None, attributes: 0x10, created: 1, changed: 1 });
        Ok(())
    }
    fn remove_folder(&self, path: &str) -> Done {
        if !self.list(path).is_empty() {
            return Err(145);
        }
        self.spend()?;
        self.files.borrow_mut().remove(&path.to_lowercase()).map(drop).ok_or(2)
    }
    fn rename(&self, from: &str, to: &str) -> Done {
        self.spend()?;
        if self.look(to).is_some() {
            return Err(80);
        }
        let one = self.files.borrow_mut().remove(&from.to_lowercase()).ok_or(2u32)?;
        self.files.borrow_mut().insert(to.to_lowercase(), Entry { path: to.into(), ..one });
        Ok(())
    }
    fn delete(&self, path: &str) -> Done {
        self.files.borrow_mut().remove(&path.to_lowercase()).map(drop).ok_or(2)
    }
    fn free(&self, _drive: &str) -> u64 {
        1 << 40
    }
    fn secure(&self, _target: Result<&str, &Key>, _rights: &str) -> Done<String> {
        Ok(String::new())
    }
    fn keys(&self, key: &Key) -> Option<Vec<String>> {
        let own = self.key(key);
        let keys = self.keys.borrow();
        keys.get(&own)?;
        let start = own.2.clone() + "\\";
        Some(keys.keys().filter(|one| (one.0, one.1) == (own.0, own.1)).filter_map(|one| one.2.strip_prefix(&start)).filter(|rest| !rest.contains('\\')).map(String::from).collect())
    }
    fn values(&self, key: &Key) -> Vec<(String, Value)> {
        self.keys.borrow().get(&self.key(key)).map(|values| values.values().cloned().collect()).unwrap_or_default()
    }
    fn value(&self, key: &Key, name: &str) -> Option<Value> {
        self.keys.borrow().get(&self.key(key))?.get(&name.to_lowercase()).map(|one| one.1.clone())
    }
    fn make_key(&self, key: &Key) -> Done {
        self.spend()?;
        if key.parent().is_some_and(|parent| self.keys(&parent).is_none()) {
            return Err(2);
        }
        assert!(self.keys.borrow_mut().insert(self.key(key), BTreeMap::new()).is_none());
        Ok(())
    }
    fn remove_key(&self, key: &Key) -> Done {
        self.spend()?;
        assert!(self.keys(key).is_some_and(|keys| keys.is_empty()), "{key:?}");
        self.keys.borrow_mut().remove(&self.key(key)).map(drop).ok_or(2)
    }
    fn set(&self, key: &Key, name: &str, value: &Value) -> Done {
        self.spend()?;
        self.keys.borrow_mut().get_mut(&self.key(key)).ok_or(2u32)?.insert(name.to_lowercase(), (name.into(), value.clone()));
        Ok(())
    }
    fn unset(&self, key: &Key, name: &str) -> Done {
        self.spend()?;
        self.keys.borrow_mut().get_mut(&self.key(key)).and_then(|values| values.remove(&name.to_lowercase())).map(drop).ok_or(2)
    }
    fn service(&self, name: &str) -> Option<(Service, bool)> {
        self.services.borrow().get(name).cloned()
    }
    fn add_service(&self, service: &Service) -> Done {
        self.spend()?;
        self.services.borrow_mut().insert(service.name.clone(), (service.clone(), false));
        Ok(())
    }
    fn change_service(&self, service: &Service) -> Done {
        self.spend()?;
        self.services.borrow_mut().get_mut(&service.name).unwrap().0 = service.clone();
        Ok(())
    }
    fn remove_service(&self, name: &str) -> Done {
        self.spend()?;
        self.services.borrow_mut().remove(name).map(drop).ok_or(1060)
    }
    fn start_service(&self, name: &str, _arguments: &[String], _wait: bool) -> Done {
        self.spend()?;
        self.services.borrow_mut().get_mut(name).map(|one| one.1 = true).ok_or(1060)
    }
    fn stop_service(&self, name: &str, _wait: bool) -> Done {
        self.spend()?;
        self.services.borrow_mut().get_mut(name).unwrap().1 = false;
        Ok(())
    }
    fn run(&self, line: &str, _folder: &str, _wait: bool) -> Done<u32> {
        self.functions.borrow_mut().push(line.into());
        Ok(u32::from(line.contains("schlecht")))
    }
    fn call(&self, path: &str, function: &str, serve: Serve) -> Done<u32> {
        assert!(self.look(path).is_some(), "{path}");
        let data = serve(Ask::new(Op::Property, 0, &[], &["CustomActionData"])).texts.concat();
        let name = serve(Ask::new(Op::Property, 0, &[], &["ProductName"])).texts.concat();
        let modes: Vec<i64> = (16..19).filter(|&mode| serve(Ask::new(Op::Mode, 0, &[mode], &[])).numbers == [1]).collect();
        self.functions.borrow_mut().push(text!("{function}({data}) {name} {modes:?}"));
        match function {
            "Setzen" => {
                serve(Ask::new(Op::SetProperty, 0, &[], &["VON_AUSSEN", "ja"]));
                let database = serve(Ask::new(Op::ActiveDatabase, 0, &[], &[])).handle;
                let view = serve(Ask::new(Op::OpenView, database, &[], &["SELECT `Value` FROM `Property` WHERE `Property`='ProductVersion'"])).handle;
                assert_eq!(serve(Ask::new(Op::Execute, view, &[], &[])).code, 0);
                assert!(serve(Ask::new(Op::Fetch, view, &[], &[])).record.unwrap().text(1).contains(".0"));
                Ok(0)
            }
            "Fehlt" => Err(127),
            "Schlecht" => Ok(1603),
            _ => Ok(0),
        }
    }
    fn facts(&self) -> Vec<(String, String)> {
        FOLDERS.iter().map(|&(name, value)| (name.into(), value.into())).chain([("VersionNT".into(), "603".into())]).collect()
    }
    fn environment(&self, name: &str) -> String {
        text!("<{name}>")
    }
    fn news(&self, _what: News) {}
    fn work_folder(&self) -> Option<String> {
        self.admin.then(|| r"C:\Windows\Installer\".into())
    }
    fn user(&self) -> String {
        "S-1-5-21-1".into()
    }
    fn is_admin(&self) -> bool {
        self.admin
    }
    fn now(&self) -> u64 {
        self.clock.get()
    }
    fn today(&self) -> String {
        "20260102".into()
    }
    fn message(&self, _kind: u32, _record: &Record, _text: &str) -> i32 {
        1
    }
    fn log(&self, line: &str) {
        self.lines.borrow_mut().push(line.into());
    }
}

/// Ein Archiv ohne Verfahren. `ends`: Name davor und danach, `folder`: Nummern der Ordner, `first`: Stelle der ersten Datei im Ordner
fn cabinet(files: &[(&str, u32, u32, u16)], blocks: &[(&[u8], u16)], ends: [&str; 2]) -> Vec<u8> {
    let flags = u16::from(!ends[0].is_empty()) | u16::from(!ends[1].is_empty()) << 1;
    let names: Vec<u8> = ends.iter().filter(|name| !name.is_empty()).flat_map(|name| name.bytes().chain([0, b'd', 0])).collect();
    let list: Vec<u8> = files.iter().flat_map(|&(name, at, size, folder)| {
        let mut one = [size.to_le_bytes(), at.to_le_bytes()].concat();
        one.extend(folder.to_le_bytes());
        one.extend([0; 6]);
        one.extend(name.bytes().chain([0]));
        one
    }).collect();
    let start = 36 + names.len() + 8;
    let mut out = Vec::from(*b"MSCF\0\0\0\0\0\0\0\0\0\0\0\0");
    out.extend((start as u32).to_le_bytes());
    out.extend([0, 0, 0, 0, 3, 1, 1, 0]);
    out.extend((files.len() as u16).to_le_bytes());
    out.extend(flags.to_le_bytes());
    out.extend([0; 4]);
    out.extend(names);
    out.extend(((start + list.len()) as u32).to_le_bytes());
    out.extend((blocks.len() as u16).to_le_bytes());
    out.extend([0, 0]);
    out.extend(list);
    for (data, size) in blocks {
        out.extend([0; 4]);
        out.extend((data.len() as u16).to_le_bytes());
        out.extend(size.to_le_bytes());
        out.extend(*data);
    }
    out
}
fn one_cabinet(files: &[(&str, &[u8])]) -> Vec<u8> {
    let (mut at, mut list, mut data) = (0, Vec::new(), Vec::new());
    for (name, part) in files {
        list.push((*name, at, part.len() as u32, 0));
        data.extend(*part);
        at += part.len() as u32;
    }
    let blocks: Vec<(&[u8], u16)> = data.chunks(0x8000).map(|part| (part, part.len() as u16)).collect();
    cabinet(&list, &blocks, ["", ""])
}

const CODES: [&str; 3] = ["{11111111-2222-3333-4444-555555555501}", "{11111111-2222-3333-4444-555555555502}", "{11111111-2222-3333-4444-555555555503}"];
const UPGRADE: &str = "{99999999-2222-3333-4444-555555555555}";
const SEQUENCE: &str = "LaunchConditions FindRelatedProducts AppSearch CostInitialize FileCost CostFinalize MigrateFeatureStates InstallValidate RemoveExistingProducts InstallInitialize ProcessComponents UnpublishFeatures StopServices \
    DeleteServices RemoveRegistryValues UnregisterClassInfo UnregisterExtensionInfo UnregisterProgIdInfo RemoveIniValues RemoveShortcuts RemoveEnvironmentStrings RemoveFiles RemoveFolders CreateFolders MoveFiles InstallFiles DuplicateFiles CreateShortcuts \
    RegisterClassInfo RegisterExtensionInfo RegisterProgIdInfo WriteRegistryValues WriteIniValues WriteEnvironmentStrings InstallServices StartServices RegisterUser RegisterProduct PublishFeatures PublishProduct InstallFinalize";
fn run(database: &mut Database, sql: &str) {
    View::all(database, sql, &[]).unwrap_or_else(|fault| panic!("{sql}: {fault:?}"));
}
/// Nummer 0 und 1 sind zwei Fassungen desselben Programms, 2 ist ein anderes mit einer gemeinsamen Komponente.
fn package(number: usize) -> Database {
    let mut new = Database::new("probe.msi", Mode::Transact);
    let db = &mut new;
    for sql in ["CREATE TABLE `Property` (`Property` CHAR(72) NOT NULL, `Value` LONGCHAR NOT NULL PRIMARY KEY `Property`)",
        "CREATE TABLE `Directory` (`Directory` CHAR(72) NOT NULL, `Directory_Parent` CHAR(72), `DefaultDir` CHAR(255) NOT NULL PRIMARY KEY `Directory`)",
        "CREATE TABLE `Feature` (`Feature` CHAR(38) NOT NULL, `Feature_Parent` CHAR(38), `Title` CHAR(64), `Description` CHAR(255), `Display` SHORT, `Level` SHORT NOT NULL, `Directory_` CHAR(72), `Attributes` SHORT NOT NULL PRIMARY KEY `Feature`)",
        "CREATE TABLE `Component` (`Component` CHAR(72) NOT NULL, `ComponentId` CHAR(38), `Directory_` CHAR(72) NOT NULL, `Attributes` SHORT NOT NULL, `Condition` CHAR(255), `KeyPath` CHAR(72) PRIMARY KEY `Component`)",
        "CREATE TABLE `FeatureComponents` (`Feature_` CHAR(38) NOT NULL, `Component_` CHAR(72) NOT NULL PRIMARY KEY `Feature_`, `Component_`)",
        "CREATE TABLE `File` (`File` CHAR(72) NOT NULL, `Component_` CHAR(72) NOT NULL, `FileName` CHAR(255) NOT NULL, `FileSize` LONG NOT NULL, `Version` CHAR(72), `Language` CHAR(20), `Attributes` SHORT, `Sequence` SHORT NOT NULL PRIMARY KEY `File`)",
        "CREATE TABLE `Media` (`DiskId` SHORT NOT NULL, `LastSequence` SHORT NOT NULL, `DiskPrompt` CHAR(64), `Cabinet` CHAR(255), `VolumeLabel` CHAR(32), `Source` CHAR(72) PRIMARY KEY `DiskId`)",
        "CREATE TABLE `InstallExecuteSequence` (`Action` CHAR(72) NOT NULL, `Condition` CHAR(255), `Sequence` SHORT PRIMARY KEY `Action`)",
        "CREATE TABLE `CustomAction` (`Action` CHAR(72) NOT NULL, `Type` SHORT NOT NULL, `Source` CHAR(72), `Target` CHAR(255) PRIMARY KEY `Action`)",
        "CREATE TABLE `Binary` (`Name` CHAR(72) NOT NULL, `Data` OBJECT NOT NULL PRIMARY KEY `Name`)",
        "CREATE TABLE `Registry` (`Registry` CHAR(72) NOT NULL, `Root` SHORT NOT NULL, `Key` CHAR(255) NOT NULL, `Name` CHAR(255), `Value` LONGCHAR, `Component_` CHAR(72) NOT NULL PRIMARY KEY `Registry`)",
        "CREATE TABLE `Shortcut` (`Shortcut` CHAR(72) NOT NULL, `Directory_` CHAR(72) NOT NULL, `Name` CHAR(128) NOT NULL, `Component_` CHAR(72) NOT NULL, `Target` CHAR(72) NOT NULL, `Arguments` CHAR(255), `Description` CHAR(255), `Hotkey` SHORT, `Icon_` CHAR(72), `IconIndex` SHORT, `ShowCmd` SHORT, `WkDir` CHAR(72) PRIMARY KEY `Shortcut`)",
        "CREATE TABLE `Upgrade` (`UpgradeCode` CHAR(38) NOT NULL, `VersionMin` CHAR(20), `VersionMax` CHAR(20), `Language` CHAR(255), `Attributes` LONG NOT NULL, `Remove` CHAR(255), `ActionProperty` CHAR(72) NOT NULL PRIMARY KEY `UpgradeCode`, `VersionMin`, `VersionMax`, `Language`, `Attributes`)",
        "CREATE TABLE `LaunchCondition` (`Condition` CHAR(255) NOT NULL, `Description` CHAR(255) NOT NULL PRIMARY KEY `Condition`)",
        "CREATE TABLE `Environment` (`Environment` CHAR(72) NOT NULL, `Name` CHAR(255) NOT NULL, `Value` CHAR(255), `Component_` CHAR(72) NOT NULL PRIMARY KEY `Environment`)",
        "CREATE TABLE `IniFile` (`IniFile` CHAR(72) NOT NULL, `FileName` CHAR(255) NOT NULL, `DirProperty` CHAR(72), `Section` CHAR(96) NOT NULL, `Key` CHAR(128) NOT NULL, `Value` CHAR(255) NOT NULL, `Action` SHORT NOT NULL, `Component_` CHAR(72) NOT NULL PRIMARY KEY `IniFile`)",
        "CREATE TABLE `ServiceInstall` (`ServiceInstall` CHAR(72) NOT NULL, `Name` CHAR(255) NOT NULL, `DisplayName` CHAR(255), `ServiceType` LONG NOT NULL, `StartType` LONG NOT NULL, `ErrorControl` LONG NOT NULL, `LoadOrderGroup` CHAR(255), `Dependencies` CHAR(255), `StartName` CHAR(255), `Password` CHAR(255), `Arguments` CHAR(255), `Component_` CHAR(72) NOT NULL, `Description` CHAR(255) PRIMARY KEY `ServiceInstall`)",
        "CREATE TABLE `ServiceControl` (`ServiceControl` CHAR(72) NOT NULL, `Name` CHAR(255) NOT NULL, `Event` SHORT NOT NULL, `Arguments` CHAR(255), `Wait` SHORT, `Component_` CHAR(72) NOT NULL PRIMARY KEY `ServiceControl`)",
        "CREATE TABLE `Icon` (`Name` CHAR(72) NOT NULL, `Data` OBJECT NOT NULL PRIMARY KEY `Name`)",
        "CREATE TABLE `CreateFolder` (`Directory_` CHAR(72) NOT NULL, `Component_` CHAR(72) NOT NULL PRIMARY KEY `Directory_`, `Component_`)",
        "CREATE TABLE `Extension` (`Extension` CHAR(255) NOT NULL, `Component_` CHAR(72) NOT NULL, `ProgId_` CHAR(255), `MIME_` CHAR(64), `Feature_` CHAR(38) NOT NULL PRIMARY KEY `Extension`, `Component_`)",
        "CREATE TABLE `ProgId` (`ProgId` CHAR(255) NOT NULL, `ProgId_Parent` CHAR(255), `Class_` CHAR(38), `Description` CHAR(255), `Icon_` CHAR(72), `IconIndex` SHORT PRIMARY KEY `ProgId`)",
        "CREATE TABLE `Verb` (`Extension_` CHAR(255) NOT NULL, `Verb` CHAR(32) NOT NULL, `Sequence` SHORT, `Command` CHAR(255), `Argument` CHAR(255) PRIMARY KEY `Extension_`, `Verb`)"] {
        run(db, sql);
    }
    let (product, version) = (["Probe", "Probe", "Anderes"][number], ["1.0.0", "2.0.0", "1.0.0"][number]);
    for (name, value) in [("ProductCode", CODES[number]), ("ProductName", product), ("ProductVersion", version), ("Manufacturer", "Nyu"), ("ProductLanguage", "1031"), ("UpgradeCode", if number < 2 { UPGRADE } else { "{99999999-2222-3333-4444-555555555556}" }), ("ALLUSERS", "1"), ("ARPPRODUCTICON", "bild.ico")] {
        run(db, &text!("INSERT INTO `Property` (`Property`, `Value`) VALUES ('{name}', '{value}')"));
    }
    for (name, parent, target) in [("TARGETDIR", "", "SourceDir"), ("ProgramFiles64Folder", "TARGETDIR", "."), ("Haupt", "ProgramFiles64Folder", "NYU~1|Nyu Probe"), ("Unter", "Haupt", "Unter"), ("CommonFiles", "ProgramFiles64Folder", "Gemeinsam"), ("ProgramMenuFolder", "TARGETDIR", "."),
        ("Menue", "ProgramMenuFolder", "Nyu"), ("SystemRoot", "TARGETDIR", "System:.")] {
        run(db, &text!("INSERT INTO `Directory` (`Directory`, `Directory_Parent`, `DefaultDir`) VALUES ('{name}', '{parent}', '{target}')"));
    }
    for (name, parent, level) in [("Alles", "", 1), ("Extra", "Alles", 1), ("Selten", "Alles", 100), ("Nie", "Alles", 0)] {
        run(db, &text!("INSERT INTO `Feature` (`Feature`, `Feature_Parent`, `Level`, `Attributes`) VALUES ('{name}', '{parent}', {level}, 0)"));
    }
    for (at, (name, folder, bits, condition, key, feature)) in [("Programm", "Haupt", 256, "", "app", "Alles"), ("Zusatz", "Unter", 256, "", "zusatz", "Extra"), ("Gemeinsam", "CommonFiles", 264, "", "teil", "Alles"), ("Rar", "Unter", 256, "", "rar", "Selten"),
        ("Falsch", "Unter", 256, "0", "falsch", "Alles"), ("Eigenes", "Haupt", 256 + 128, "", "eigen", "Alles")].into_iter().enumerate() {
        // Die gemeinsame hat überall dieselbe Kennung.
        let id = if name == "Gemeinsam" { "{77777777-2222-3333-4444-555555555555}".into() } else { text!("{{77777777-0000-0000-000{}-55555555550{at}}}", if number == 2 { 2 } else { 1 }) };
        run(db, &text!("INSERT INTO `Component` (`Component`, `ComponentId`, `Directory_`, `Attributes`, `Condition`, `KeyPath`) VALUES ('{name}', '{id}', '{folder}', {bits}, '{condition}', '{key}')"));
        run(db, &text!("INSERT INTO `FeatureComponents` (`Feature_`, `Component_`) VALUES ('{feature}', '{name}')"));
    }
    let app = if number == 1 { "V2000 neu" } else { "V1000 alt" };
    let big = vec![b'x'; 70_000];
    let files: [(&str, &str, &str, &[u8], &str); 6] = [("app", "Programm", "APP~1.EXE|Nyu App.exe", app.as_bytes(), if number == 1 { "2.0.0.0" } else { "1.0.0.0" }), ("zusatz", "Zusatz", "zusatz.txt", &big, ""), ("teil", "Gemeinsam", "teil.dll", b"V1000 teil", "1.0.0.0"), ("rar", "Rar", "rar.txt", b"rar", ""),
        ("falsch", "Falsch", "falsch.txt", b"falsch", ""), ("eigen", "Eigenes", "eigen.cfg", b"vorgabe", "")];
    for (at, (key, component, name, data, version)) in files.iter().enumerate() {
        run(db, &text!("INSERT INTO `File` (`File`, `Component_`, `FileName`, `FileSize`, `Version`, `Attributes`, `Sequence`) VALUES ('{key}', '{component}', '{name}', {}, '{version}', 512, {})", data.len(), at + 1));
    }
    run(db, "INSERT INTO `Media` (`DiskId`, `LastSequence`, `Cabinet`) VALUES (1, 6, '#alles.cab')");
    let archive = one_cabinet(&files.map(|file| (file.0, file.3)));
    db.set_stream("alles.cab", Some(Rc::new(archive))).unwrap();
    for (at, action) in SEQUENCE.split(' ').enumerate() {
        run(db, &text!("INSERT INTO `InstallExecuteSequence` (`Action`, `Sequence`) VALUES ('{action}', {})", 100 * (at + 1)));
    }
    let key = text!("Software\\Nyu\\{product}");
    for (at, (name, value)) in [("Ort", "[Haupt]"), ("Datei", "[#app]"), ("Zahl", "#17"), ("Liste", "a[~]b"), ("", "[ProductVersion]")].into_iter().enumerate() {
        run(db, &text!("INSERT INTO `Registry` (`Registry`, `Root`, `Key`, `Name`, `Value`, `Component_`) VALUES ('r{at}', 2, '{key}', '{name}', '{value}', 'Programm')"));
    }
    run(db, &text!("INSERT INTO `Shortcut` (`Shortcut`, `Directory_`, `Name`, `Component_`, `Target`, `Icon_`) VALUES ('s', 'Menue', '{product}', 'Programm', 'Alles', 'bild.ico')"));
    run(db, &text!("INSERT INTO `Upgrade` (`UpgradeCode`, `VersionMax`, `Attributes`, `ActionProperty`) VALUES ('{UPGRADE}', '{version}', 0, 'ALTES')"));
    run(db, &text!("INSERT INTO `Environment` (`Environment`, `Name`, `Value`, `Component_`) VALUES ('p', '=-NyuPfad', '[~];[Haupt]', 'Programm')"));
    run(db, "INSERT INTO `IniFile` (`IniFile`, `FileName`, `DirProperty`, `Section`, `Key`, `Value`, `Action`, `Component_`) VALUES ('i', 'nyu.ini', 'Haupt', 'Teil', 'Wort', '[ProductName]', 0, 'Programm')");
    run(db, &text!("INSERT INTO `ServiceInstall` (`ServiceInstall`, `Name`, `ServiceType`, `StartType`, `ErrorControl`, `Component_`) VALUES ('d', 'Nyu{product}', 16, 3, 32769, 'Programm')"));
    run(db, &text!("INSERT INTO `ServiceControl` (`ServiceControl`, `Name`, `Event`, `Wait`, `Component_`) VALUES ('c', 'Nyu{product}', {}, 1, 'Programm')", 1 | 0x20 | 0x80));
    View::all(db, "INSERT INTO `Icon` (`Name`, `Data`) VALUES ('bild.ico', ?)", &[Field::Data(Rc::new(b"Bild".to_vec()))]).unwrap();
    run(db, "INSERT INTO `CreateFolder` (`Directory_`, `Component_`) VALUES ('Unter', 'Programm')");
    run(db, &text!("INSERT INTO `Extension` (`Extension`, `Component_`, `ProgId_`, `Feature_`) VALUES ('nyu{number}', 'Programm', 'Nyu.{product}', 'Alles')"));
    run(db, &text!("INSERT INTO `ProgId` (`ProgId`, `Description`, `Icon_`) VALUES ('Nyu.{product}', 'Probe', 'bild.ico')"));
    run(db, &text!("INSERT INTO `Verb` (`Extension_`, `Verb`, `Argument`) VALUES ('nyu{number}', 'open', '\"%1\"')"));
    let mut about = Summary::default();
    about.set(summary::TEMPLATE, Some(Property::Text("x64;1031".into()))).unwrap();
    about.set(summary::PACKAGE_CODE, Some(Property::Text(text!("{{AAAAAAAA-0000-0000-0000-00000000000{number}}}")))).unwrap();
    about.set(summary::PAGE_COUNT, Some(Property::Int(500))).unwrap();
    about.set(summary::WORD_COUNT, Some(Property::Int(2))).unwrap();
    about.save(db).unwrap();
    new
}
fn action(database: &mut Database, name: &str, kind: i32, source: &str, target: &str, at: i32) {
    run(database, &text!("INSERT INTO `CustomAction` (`Action`, `Type`, `Source`, `Target`) VALUES ('{name}', {kind}, '{source}', '{target}')"));
    run(database, &text!("INSERT INTO `InstallExecuteSequence` (`Action`, `Sequence`) VALUES ('{name}', {at})"));
}
fn place(machine: &Machine, database: &mut Database, path: &str) {
    let sheet = Arc::new(Sheet::default());
    database.save_as(sheet.clone(), verbund::Size::Small).unwrap();
    machine.put(path, &sheet.take());
}
fn install(machine: &Rc<Machine>, path: &str, line: &[(&str, &str)]) -> u32 {
    machine.lines.borrow_mut().clear();
    let world: Rc<dyn World> = machine.clone();
    let line: Vec<_> = line.iter().map(|(name, value)| (name.to_string(), value.to_string())).collect();
    let mut database = Database::open(machine.open(path).unwrap(), path, Mode::Read).unwrap();
    let code = View::all(&mut database, "SELECT `Value` FROM `Property` WHERE `Property`='ProductCode'", &[]).unwrap()[0].text(1);
    let session = match Product::find(&*world, &code) {
        Some(product) => Session::installed(world, &product, &line),
        None => Session::new(world, database, path, path, &line),
    };
    session.map_or_else(|stop| stop.code(), |mut session| session.install())
}
fn log(machine: &Machine) -> String {
    machine.lines.borrow().join("\n")
}
const PLACE: &str = r"C:\Quelle\probe.msi";
fn ready(number: usize) -> Rc<Machine> {
    let machine = Machine::new();
    place(&machine, &mut package(number), PLACE);
    machine
}
#[test]
fn guids() {
    assert_eq!(packed("{01234567-89AB-CDEF-0123-456789ABCDEF}").unwrap(), "76543210BA98FEDC10325476" .to_string() + "98BADCFE");
    assert_eq!(unpacked(&packed(CODES[0]).unwrap()).unwrap(), CODES[0]);
    assert!(packed("{}").is_none() && packed(r"{0123456-89AB-CDEF-0123-456789ABCDEF}x").is_none());
}
#[test]
fn paths() {
    for good in [r"C:\", r"C:\Program Files\Nyu\", r"d:\a.b\c"] {
        assert!(is_safe(good), "{good}");
    }
    for bad in ["", "C:", r"C:x", r"\\server\x", r"C:\a\..\b", r"C:\a\.\b", r"C:\a\\b", r"C:\a:strom", r"C:\a \b", r"C:\NUL\x", r"C:\con.txt", r"\Windows", "C:\\a\u{1}", r"C:/a", r"\\?\C:\a", r"C:\lpt1"] {
        assert!(!is_safe(bad), "{bad}");
    }
    assert!(is_name("Konto.txt") && is_name("com10") && is_name("nullen"));
}
#[test]
fn comes_repairs_and_goes() {
    let machine = ready(0);
    let before = machine.shape();
    assert_eq!(install(&machine, PLACE, &[]), 0, "{}", log(&machine));
    assert_eq!(machine.data(r"C:\Program Files\Nyu Probe\Nyu App.exe").unwrap(), b"V1000 alt");
    assert_eq!(machine.data(r"C:\Program Files\Nyu Probe\Unter\zusatz.txt").unwrap().len(), 70_000);
    assert!(machine.data(r"C:\Program Files\Nyu Probe\Unter\rar.txt").is_none() && machine.data(r"C:\Program Files\Nyu Probe\Unter\falsch.txt").is_none());
    assert_eq!(machine.data(r"C:\Program Files\Nyu Probe\nyu.ini").unwrap(), b"[Teil]\r\nWort=Probe\r\n");
    assert_eq!(machine.text(Hive::Machine, r"Software\Nyu\Probe", "Datei").unwrap(), r"C:\Program Files\Nyu Probe\Nyu App.exe");
    assert_eq!(machine.value(&Key::new(Hive::Machine, r"Software\Nyu\Probe", true), "Liste"), Some(Value::multi(&["a".into(), "b".into()])));
    assert_eq!(machine.value(&Key::new(Hive::Machine, r"Software\Nyu\Probe", true), "Zahl"), Some(Value::number(17)));
    assert_eq!(machine.text(Hive::Machine, &text!("{}\\{}", products::UNINSTALL, CODES[0]), "DisplayName").unwrap(), "Probe");
    assert_eq!(machine.text(Hive::Machine, r"Software\Classes\Nyu.Probe\shell\open\command", "").unwrap(), "\"C:\\Program Files\\Nyu Probe\\Nyu App.exe\" \"%1\"");
    assert_eq!(machine.text(Hive::User, "Environment", "NyuPfad").unwrap(), r"C:\Program Files\Nyu Probe\");
    assert!(machine.service("NyuProbe").unwrap().1);
    let link = ordner::link::read(&machine.data(r"C:\Alle\Menü\Nyu\Probe.lnk").unwrap(), &[]).unwrap();
    assert_eq!(String::from_utf16_lossy(&link.target), r"C:\Program Files\Nyu Probe\Nyu App.exe");
    let product = Product::find(&*machine, CODES[0]).unwrap();
    assert_eq!(product.info(&*machine, "VersionString").unwrap(), "1.0.0");
    assert_eq!(product.info(&*machine, "PackageCode").unwrap(), "{AAAAAAAA-0000-0000-0000-000000000000}");
    let after = machine.shape();

    // Noch einmal ändert nichts, reparieren bringt Gelöschtes zurück, lässt aber Verändertes liegen.
    assert_eq!(install(&machine, PLACE, &[]), 0);
    assert_eq!(machine.shape(), after);
    machine.delete(r"C:\Program Files\Nyu Probe\Nyu App.exe").unwrap();
    machine.put(r"C:\Program Files\Nyu Probe\eigen.cfg", b"meins");
    assert_eq!(install(&machine, PLACE, &[("REINSTALL", "ALL"), ("REINSTALLMODE", "omus")]), 0, "{}", log(&machine));
    assert_eq!(machine.data(r"C:\Program Files\Nyu Probe\Nyu App.exe").unwrap(), b"V1000 alt");
    assert_eq!(machine.data(r"C:\Program Files\Nyu Probe\eigen.cfg").unwrap(), b"meins");

    // Ein Merkmal dazu und eins weg
    assert_eq!(install(&machine, PLACE, &[("ADDLOCAL", "Selten"), ("REMOVE", "Extra")]), 0, "{}", log(&machine));
    assert!(machine.data(r"C:\Program Files\Nyu Probe\Unter\rar.txt").is_some() && machine.data(r"C:\Program Files\Nyu Probe\Unter\zusatz.txt").is_none());
    assert_eq!([product.feature(&*machine, "Extra"), product.feature(&*machine, "Selten")], [Some(2), Some(3)]);

    assert_eq!(install(&machine, PLACE, &[("REMOVE", "ALL")]), 0, "{}", log(&machine));
    // Was unter `Software` entstand, ist wieder weg, bis auf Schlüssel, die allen gehören.
    let shared = |line: &String| !(line.starts_with("Machine") || line.starts_with("User")) || !line.ends_with(" {}");
    let left: Vec<_> = machine.shape().into_iter().filter(shared).collect();
    assert_eq!(left, before.into_iter().filter(shared).collect::<Vec<_>>());
}
/// Scheitert der n-te Schritt, ist danach alles wie vorher.
#[test]
fn every_failure_rolls_back() {
    let fails = |machine: &Rc<Machine>, path: &str, line: &[(&str, &str)]| {
        let before = machine.shape();
        let mut count = 0;
        for step in 0.. {
            machine.left.set(step);
            let code = install(machine, path, line);
            let was_hit = machine.left.replace(usize::MAX) > EIGHT as usize;
            if code == 0 && !was_hit {
                break;
            }
            if code != 0 {
                assert_eq!(machine.shape(), before, "Schritt {step}: {code}\n{}", log(machine));
                count += 1;
            } else {
                // Beim Aufräumen darf etwas scheitern, dann zurück auf Anfang mit einem neuen Rechner.
                return count;
            }
        }
        count
    };
    let machine = ready(0);
    assert!(fails(&machine, PLACE, &[]) > 80);
    place(&machine, &mut package(1), r"C:\Quelle\neu.msi");
    if Product::find(&*machine, CODES[0]).is_none() {
        assert_eq!(install(&machine, PLACE, &[]), 0);
    }
    assert!(fails(&machine, r"C:\Quelle\neu.msi", &[]) > 120);
    if Product::find(&*machine, CODES[1]).is_none() {
        assert_eq!(install(&machine, r"C:\Quelle\neu.msi", &[]), 0);
    }
    assert!(fails(&machine, r"C:\Quelle\neu.msi", &[("REMOVE", "ALL")]) > 50);
}
#[test]
fn upgrades() {
    let machine = ready(0);
    assert_eq!(install(&machine, PLACE, &[]), 0);
    machine.put(r"C:\Program Files\Nyu Probe\eigen.cfg", b"meins");
    place(&machine, &mut package(1), r"C:\Quelle\neu.msi");
    assert_eq!(install(&machine, r"C:\Quelle\neu.msi", &[]), 0, "{}", log(&machine));
    assert_eq!(machine.data(r"C:\Program Files\Nyu Probe\Nyu App.exe").unwrap(), b"V2000 neu");
    let all: Vec<String> = Product::all(&*machine).into_iter().map(|product| product.code).collect();
    assert_eq!(all, [CODES[1]]);
    // Zurück geht es nicht: Die alte findet nichts Älteres und landet daneben.
    assert_eq!(Product::related(&*machine, UPGRADE).len(), 1);
}
#[test]
fn shares_components() {
    let machine = ready(0);
    place(&machine, &mut package(2), r"C:\Quelle\anderes.msi");
    assert_eq!(install(&machine, PLACE, &[]), 0);
    assert_eq!(install(&machine, r"C:\Quelle\anderes.msi", &[]), 0, "{}", log(&machine));
    let shared = r"C:\Program Files\Gemeinsam\teil.dll";
    let count = || machine.value(&Key::new(Hive::Machine, products::COUNTS, true), shared).and_then(|value| value.to_number());
    assert_eq!(count(), Some(2));
    assert_eq!(install(&machine, PLACE, &[("REMOVE", "ALL")]), 0);
    assert!(machine.data(shared).is_some());
    assert_eq!(install(&machine, r"C:\Quelle\anderes.msi", &[("REMOVE", "ALL")]), 0, "{}", log(&machine));
    assert!(machine.data(shared).is_none() && count().is_none(), "{}", log(&machine));
}
#[test]
fn own_actions() {
    let make = |more: &dyn Fn(&mut Database)| {
        let (machine, mut database) = (Machine::new(), package(0));
        View::all(&mut database, "INSERT INTO `Binary` (`Name`, `Data`) VALUES ('hilfe', ?)", &[Field::Data(Rc::new(b"MZ".to_vec()))]).unwrap();
        more(&mut database);
        place(&machine, &mut database, PLACE);
        machine
    };
    let machine = make(&|database| {
        action(database, "Text", 51, "Spaeter", "Ort [Haupt] [VON_AUSSEN]", 1100);
        action(database, "Sofort", 1, "hilfe", "Setzen", 1050);
        action(database, "Zurueck", 1 | 0x500, "hilfe", "Zurueck", 2010);
        action(database, "Spaeter", 1 | 0x400, "hilfe", "Aufgeschoben", 3701);
        action(database, "Schluss", 1 | 0x600, "hilfe", "Abschluss", 3702);
        action(database, "Lauf", 34, "Haupt", "\"[#app]\" /los", 9000);
    });
    let before = machine.shape();
    assert_eq!(install(&machine, PLACE, &[]), 0, "{}", log(&machine));
    assert_eq!(*machine.functions.borrow(), ["Setzen() Probe []", r"Aufgeschoben(Ort C:\Program Files\Nyu Probe\ ja)  [16]", "Abschluss()  [18]", "\"C:\\Program Files\\Nyu Probe\\Nyu App.exe\" /los"]);
    assert!(machine.list(r"C:\Windows\Installer").iter().all(|name| !name.ends_with(".tmp")));

    // Scheitert danach etwas, läuft die Aktion zum Zurückrollen.
    let machine = make(&|database| {
        action(database, "Zurueck", 1 | 0x500, "hilfe", "Zurueck", 2010);
        action(database, "Schluss", 1 | 0x600, "hilfe", "Abschluss", 3702);
        action(database, "Bruch", 1 | 0x400, "hilfe", "Schlecht", 3890);
    });
    assert_eq!(install(&machine, PLACE, &[]), 1603);
    assert_eq!(*machine.functions.borrow(), ["Schlecht()  [16]", "Zurueck()  [17]"]);
    assert_eq!(machine.shape().len(), before.len());

    for (kind, target, code) in [(1, "Fehlt", 1603), (1 | 64, "Fehlt", 0), (38, "MsgBox 1", 1603), (38 | 64, "MsgBox 1", 0), (19, "Geht nicht", 1603), (7, "", 1603), (2, "schlecht", 1603), (2 | 64, "schlecht", 0), (2, "gut", 0)] {
        let machine = make(&|database| action(database, "Eine", kind, "hilfe", target, 1100));
        assert_eq!(install(&machine, PLACE, &[]), code, "{kind} {target}\n{}", log(&machine));
    }
}
#[test]
fn refuses() {
    let change = |sql: &[&str], line: &[(&str, &str)]| {
        let (machine, mut database) = (Machine::new(), package(0));
        sql.iter().for_each(|sql| run(&mut database, sql));
        place(&machine, &mut database, PLACE);
        let before = machine.shape();
        let code = install(&machine, PLACE, line);
        assert!(code != 0 && machine.shape() == before, "{sql:?} {code}\n{}", log(&machine));
        code
    };
    assert_eq!(change(&["INSERT INTO `LaunchCondition` (`Condition`, `Description`) VALUES ('VersionNT > 9999', 'Zu alt')"], &[]), 1603);
    assert_eq!(change(&["DELETE FROM `Property` WHERE `Property`='ProductCode'", "INSERT INTO `Property` (`Property`, `Value`) VALUES ('ProductCode', 'x')"], &[]), 1620);
    change(&["UPDATE `Directory` SET `DefaultDir`='..' WHERE `Directory`='Haupt'"], &[]);
    change(&["UPDATE `Directory` SET `DefaultDir`='a\\..\\..\\b' WHERE `Directory`='Haupt'"], &[]);
    change(&["UPDATE `Directory` SET `Directory_Parent`='Unter' WHERE `Directory`='Haupt'"], &[]);
    change(&["UPDATE `File` SET `FileName`='..\\..\\x.exe' WHERE `File`='app'"], &[]);
    change(&["UPDATE `File` SET `FileName`='x.exe:strom' WHERE `File`='app'"], &[]);
    change(&["UPDATE `File` SET `FileSize`=5 WHERE `File`='app'"], &[]);
    change(&[], &[("Haupt", r"C:\Program Files\..\Windows")]);
    change(&[], &[("Haupt", r"\\fremd\freigabe\")]);
}
/// Dateien von NyuOS ersetzt und löscht kein Paket.
#[test]
fn keeps_the_system() {
    let (machine, mut database) = (Machine::new(), package(0));
    run(&mut database, "UPDATE `Directory` SET `DefaultDir`='.' WHERE `Directory`='CommonFiles'");
    place(&machine, &mut database, PLACE);
    machine.put(r"C:\Windows\System32\teil.dll", b"V0000 eigen");
    assert_eq!(install(&machine, PLACE, &[("CommonFiles", r"C:\Windows\System32\")]), 0, "{}", log(&machine));
    assert_eq!(machine.data(r"C:\Windows\System32\teil.dll").unwrap(), b"V0000 eigen");
}
#[test]
fn only_for_one() {
    let (machine, mut database) = (Machine::new(), package(0));
    let mut machine = Rc::try_unwrap(machine).ok().unwrap();
    machine.admin = false;
    let machine = Rc::new(machine);
    place(&machine, &mut database, PLACE);
    // Für alle fehlen die Rechte.
    assert_eq!(install(&machine, PLACE, &[]), 1603);
    assert_eq!(install(&machine, PLACE, &[("ALLUSERS", ""), ("Haupt", r"C:\Nutzer\Daten\Probe\")]), 0, "{}", log(&machine));
    assert!(machine.keys.borrow().iter().all(|((hive, wide, path), values)| *hive != Hive::Machine || !path.contains("installer") || values.is_empty() || !wide), "Einträge für alle");
    assert!(machine.data(r"C:\Nutzer\Menü\Nyu\Probe.lnk").is_some());
    assert_eq!(Product::find(&*machine, CODES[0]).unwrap().whose, Whose::User("S-1-5-21-1".into()));
    // Wohin es kam, muss beim Entfernen niemand mehr sagen.
    assert_eq!(install(&machine, PLACE, &[("REMOVE", "ALL")]), 0, "{}", log(&machine));
    assert!(machine.look(r"C:\Nutzer\Daten\Probe").is_none() && machine.data(r"C:\Nutzer\Menü\Nyu\Probe.lnk").is_none() && Product::find(&*machine, CODES[0]).is_none());
}
/// Eine Datei beginnt in einem Archiv und endet im nächsten, sogar mitten in einem Block.
#[test]
fn split_cabinets() {
    let machine = Machine::new();
    let mut database = package(0);
    let app = b"V1000 alt";
    let whole: Vec<u8> = [&app[..], &vec![b'x'; 70_000], b"V1000 teil", b"rar", b"falsch", b"vorgabe"].concat();
    let blocks: Vec<&[u8]> = whole.chunks(0x8000).collect();
    let end = 9 + 70_000;
    let one = cabinet(&[("app", 0, 9, 0), ("zusatz", 9, 70_000, 0xfffe)], &[(blocks[0], 0x8000), (&blocks[1][..1000], 0)], ["", "b.cab"]);
    let two = cabinet(&[("zusatz", 9, 70_000, 0xfffd), ("teil", end, 10, 0), ("rar", end + 10, 3, 0), ("falsch", end + 13, 6, 0), ("eigen", end + 19, 7, 0)], &[(&blocks[1][1000..], 0x8000), (blocks[2], blocks[2].len() as u16)], ["a.cab", ""]);
    run(&mut database, "UPDATE `Media` SET `Cabinet`='a.cab', `LastSequence`=2");
    run(&mut database, "INSERT INTO `Media` (`DiskId`, `LastSequence`, `Cabinet`) VALUES (2, 6, 'b.cab')");
    place(&machine, &mut database, PLACE);
    machine.put(r"C:\Quelle\a.cab", &one);
    machine.put(r"C:\Quelle\b.cab", &two);
    assert_eq!(install(&machine, PLACE, &[]), 0, "{}", log(&machine));
    assert_eq!(machine.data(r"C:\Program Files\Nyu Probe\Unter\zusatz.txt").unwrap(), vec![b'x'; 70_000]);
    assert_eq!(machine.data(r"C:\Program Files\Gemeinsam\teil.dll").unwrap(), b"V1000 teil");
    // Nur aus dem zweiten: Dafür muss auch das erste her.
    machine.delete(r"C:\Program Files\Gemeinsam\teil.dll").unwrap();
    assert_eq!(install(&machine, PLACE, &[("REINSTALL", "ALL"), ("REINSTALLMODE", "pmus")]), 0, "{}", log(&machine));
    assert_eq!(machine.data(r"C:\Program Files\Gemeinsam\teil.dll").unwrap(), b"V1000 teil");
}
/// Zerstörte Pakete dürfen scheitern, aber nichts liegen lassen und nie abstürzen.
#[test]
fn broken_packages() {
    let machine = ready(0);
    let good = machine.data(PLACE).unwrap();
    let before = machine.shape().len();
    let mut chance = 9u32;
    let mut next = |most: usize| {
        chance = chance.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (chance >> 8) as usize % most
    };
    let mut fine = 0;
    for _ in 0..300 {
        let mut data = good.clone();
        for _ in 0..1 + next(6) {
            let at = next(data.len());
            data[at] = next(256) as u8;
        }
        let machine = Machine::new();
        machine.put(PLACE, &data);
        let world: Rc<dyn World> = machine.clone();
        let Ok(database) = Database::open(machine.open(PLACE).unwrap(), PLACE, Mode::Read) else { continue };
        let code = Session::new(world, database, PLACE, PLACE, &[]).map_or_else(|stop| stop.code(), |mut session| session.install());
        if code == 0 { fine += 1 } else { assert_eq!(machine.shape().len(), before, "{}", log(&machine)) }
    }
    assert!(fine > 50, "{fine}");
}
#[test]
fn ini_files() {
    let ini = |old: &str, key: &str, value: &str, how: i32| super::files::ini(old.as_bytes(), "S", key, value, how).map(|new| String::from_utf8(new).unwrap());
    assert_eq!(ini("", "a", "1", 0).unwrap(), "[S]\r\na=1\r\n");
    assert_eq!(ini("[S]\r\na=1\r\n\r\n[T]\r\n", "b", "2", 0).unwrap(), "[S]\r\na=1\r\nb=2\r\n\r\n[T]\r\n");
    assert_eq!(ini("[s]\na = 1\n", "A", "1", 0), None);
    assert_eq!(ini("[S]\na=1\n", "a", "2", 1), None);
    assert_eq!(ini("[S]\na=1\n[T]\nx=1\n", "a", "", 2).unwrap(), "[T]\r\nx=1\r\n");
    assert_eq!(ini("[S]\na=1,2\n", "a", "3", 3).unwrap(), "[S]\r\na=1,2,3\r\n");
    assert_eq!(ini("[S]\na=1,2,3\n", "a", "2", 4).unwrap(), "[S]\r\na=1,3\r\n");
}

/// Ein Bildschirm, auf dem schon vorher feststeht, was jemand drückt
struct Stage {
    inputs: RefCell<Vec<(&'static str, Act)>>,
    seen: RefCell<Vec<String>>,
    told: RefCell<Vec<String>>,
    machine: Rc<Machine>,
    pages: RefCell<BTreeMap<String, dialog::Page>>,
}
#[derive(Clone, Copy)]
enum Act {
    Press,
    Type(&'static str),
    Feature(&'static str, bool),
    Open,
    Close,
}
impl dialog::Screen for Stage {
    fn ask(&self, page: &dialog::Page) -> dialog::Input {
        self.pages.borrow_mut().insert(page.name.clone(), page.clone());
        if self.seen.borrow().last() != Some(&page.name) {
            self.seen.borrow_mut().push(page.name.clone());
        }
        assert!(!self.inputs.borrow().is_empty(), "{} wartet noch", page.name);
        let (name, act) = self.inputs.borrow_mut().remove(0);
        let at = page.items.iter().position(|one| one.name == name);
        let at = at.unwrap_or_else(|| if let Act::Close = act { 0 } else { panic!("{} hat kein {name}", page.name) });
        match act {
            Act::Press => dialog::Input::Press(at),
            Act::Type(text) => dialog::Input::Value(at, text.into()),
            Act::Feature(name, on) => dialog::Input::Feature(at, name.into(), Some(on)),
            Act::Open => dialog::Input::Open(at),
            Act::Close => dialog::Input::Close,
        }
    }
    fn close(&self, _name: &str) {}
    fn tell(&self, text: &str) {
        self.told.borrow_mut().push(text.into());
    }
    fn execute(&self, properties: &[(String, String)]) -> u32 {
        self.seen.borrow_mut().push(text!("{properties:?}"));
        let line: Vec<(&str, &str)> = properties.iter().map(|(name, value)| (&**name, &**value)).collect();
        install(&self.machine, PLACE, &line)
    }
}
fn with_dialogs(database: &mut Database) {
    for sql in ["CREATE TABLE `Dialog` (`Dialog` CHAR(72) NOT NULL, `HCentering` SHORT NOT NULL, `VCentering` SHORT NOT NULL, `Width` SHORT NOT NULL, `Height` SHORT NOT NULL, `Attributes` LONG, `Title` CHAR(128), `Control_First` CHAR(50) NOT NULL, `Control_Default` CHAR(50), `Control_Cancel` CHAR(50) PRIMARY KEY `Dialog`)",
        "CREATE TABLE `Control` (`Dialog_` CHAR(72) NOT NULL, `Control` CHAR(50) NOT NULL, `Type` CHAR(20) NOT NULL, `X` SHORT NOT NULL, `Y` SHORT NOT NULL, `Width` SHORT NOT NULL, `Height` SHORT NOT NULL, `Attributes` LONG, `Property` CHAR(50), `Text` LONGCHAR, `Control_Next` CHAR(50), `Help` CHAR(50) PRIMARY KEY `Dialog_`, `Control`)",
        "CREATE TABLE `ControlEvent` (`Dialog_` CHAR(72) NOT NULL, `Control_` CHAR(50) NOT NULL, `Event` CHAR(50) NOT NULL, `Argument` CHAR(255) NOT NULL, `Condition` CHAR(255), `Ordering` SHORT PRIMARY KEY `Dialog_`, `Control_`, `Event`, `Argument`, `Condition`)",
        "CREATE TABLE `ControlCondition` (`Dialog_` CHAR(72) NOT NULL, `Control_` CHAR(50) NOT NULL, `Action` CHAR(50) NOT NULL, `Condition` CHAR(255) NOT NULL PRIMARY KEY `Dialog_`, `Control_`, `Action`, `Condition`)",
        "CREATE TABLE `EventMapping` (`Dialog_` CHAR(72) NOT NULL, `Control_` CHAR(50) NOT NULL, `Event` CHAR(50) NOT NULL, `Attribute` CHAR(50) NOT NULL PRIMARY KEY `Dialog_`, `Control_`, `Event`)",
        "CREATE TABLE `TextStyle` (`TextStyle` CHAR(72) NOT NULL, `FaceName` CHAR(32) NOT NULL, `Size` SHORT NOT NULL, `Color` LONG, `StyleBits` SHORT PRIMARY KEY `TextStyle`)",
        "CREATE TABLE `InstallUISequence` (`Action` CHAR(72) NOT NULL, `Condition` CHAR(255), `Sequence` SHORT PRIMARY KEY `Action`)",
        "INSERT INTO `TextStyle` (`TextStyle`, `FaceName`, `Size`, `Color`, `StyleBits`) VALUES ('Titel', 'Tahoma', 12, 255, 1)",
        "INSERT INTO `Property` (`Property`, `Value`) VALUES ('_BrowseProperty', 'ZIEL')",
        // Nur ein Ordner mit großen Buchstaben kommt bei der Installation an.
        "INSERT INTO `Directory` (`Directory`, `Directory_Parent`, `DefaultDir`) VALUES ('ZIEL', 'ProgramFiles64Folder', 'NYU~1|Nyu Probe')", "UPDATE `Directory` SET `Directory_Parent` = 'ZIEL', `DefaultDir` = '.' WHERE `Directory` = 'Haupt'",
        "UPDATE `Feature` SET `Display` = 1, `Title` = 'Alles davon' WHERE `Feature` = 'Alles'", "UPDATE `Feature` SET `Display` = 2, `Description` = 'Mehr' WHERE `Feature` = 'Extra'", "UPDATE `Feature` SET `Display` = 0 WHERE `Feature` = 'Selten'"] {
        run(database, sql);
    }
    for (name, attributes, first) in [("Willkommen", 3, "Ja"), ("Wahl", 3, "Baum"), ("Ordner", 3, "Pfad"), ("Laeuft", 1, "Balken"), ("Fertig", 3, "Zu"), ("Abbruch", 3, "Zu"), ("Sicher", 3, "Nein")] {
        run(database, &text!("INSERT INTO `Dialog` (`Dialog`, `HCentering`, `VCentering`, `Width`, `Height`, `Attributes`, `Title`, `Control_First`, `Control_Cancel`) VALUES ('{name}', 50, 50, 370, 270, {attributes}, '[ProductName] einrichten', '{first}', 'Weg')"));
    }
    for (dialog, name, kind, attributes, property, words, next) in [("Willkommen", "Titel", "Text", 3, "", "{\\Titel}Hallo [ProductName]", ""), ("Willkommen", "Lizenz", "ScrollableText", 3, "", r"{\rtf1\ansi Die Lizenz [1]}", ""), ("Willkommen", "Ja", "CheckBox", 3, "OK", "Einverstanden", "Weiter"), ("Willkommen", "Weiter", "PushButton", 1, "", "Weiter", "Weg"),
        ("Willkommen", "Weg", "PushButton", 3, "", "Abbrechen", "Ja"), ("Wahl", "Baum", "SelectionTree", 3, "", "", "Weiter"), ("Wahl", "Weiter", "PushButton", 3, "", "Weiter", ""), ("Wahl", "Mehr", "Text", 3, "", "", ""), ("Wahl", "Suchen", "PushButton", 3, "", "Ordner", ""),
        ("Ordner", "Pfad", "PathEdit", 11, "_BrowseProperty", "{260}", ""), ("Ordner", "Liste", "DirectoryList", 11, "_BrowseProperty", "", ""), ("Ordner", "Hoch", "PushButton", 3, "", "Hoch", ""), ("Ordner", "Gut", "PushButton", 3, "", "Gut", ""),
        ("Fertig", "Zu", "PushButton", 3, "", "Fertig", ""), ("Abbruch", "Zu", "PushButton", 3, "", "Zu", ""), ("Sicher", "Ja", "PushButton", 3, "", "Ja", ""), ("Sicher", "Nein", "PushButton", 3, "", "Nein", "")] {
        run(database, &text!("INSERT INTO `Control` (`Dialog_`, `Control`, `Type`, `X`, `Y`, `Width`, `Height`, `Attributes`, `Property`, `Text`, `Control_Next`) VALUES ('{dialog}', '{name}', '{kind}', 10, 20, 80, 17, {attributes}, '{property}', '{words}', '{next}')"));
    }
    for (at, (dialog, name, event, argument, condition)) in [("Willkommen", "Weiter", "NewDialog", "Wahl", "OK = \"1\""), ("Willkommen", "Weiter", "[NAME]", "[ProductName]!", "1"), ("Willkommen", "Weg", "SpawnDialog", "Sicher", "1"), ("Sicher", "Ja", "EndDialog", "Exit", "1"), ("Sicher", "Nein", "EndDialog", "Return", ""),
        ("Wahl", "Weiter", "EndDialog", "Return", "1"), ("Wahl", "Suchen", "SpawnDialog", "Ordner", "1"), ("Ordner", "Hoch", "DirectoryListUp", "0", "1"), ("Ordner", "Gut", "SetTargetPath", "[_BrowseProperty]", "1"), ("Ordner", "Gut", "EndDialog", "Return", "1"), ("Fertig", "Zu", "EndDialog", "Return", "1"), ("Abbruch", "Zu", "EndDialog", "Exit", "1")].into_iter().enumerate() {
        run(database, &text!("INSERT INTO `ControlEvent` (`Dialog_`, `Control_`, `Event`, `Argument`, `Condition`, `Ordering`) VALUES ('{dialog}', '{name}', '{event}', '{argument}', '{condition}', {at})"));
    }
    for (action, condition) in [("Enable", "OK = \"1\""), ("Disable", "OK <> \"1\"")] {
        run(database, &text!("INSERT INTO `ControlCondition` (`Dialog_`, `Control_`, `Action`, `Condition`) VALUES ('Willkommen', 'Weiter', '{action}', '{condition}')"));
    }
    run(database, "INSERT INTO `EventMapping` (`Dialog_`, `Control_`, `Event`, `Attribute`) VALUES ('Wahl', 'Mehr', 'SelectionDescription', 'Text')");
    for (name, at) in [("CostInitialize", 1), ("CostFinalize", 2), ("Willkommen", 3), ("Laeuft", 4), ("ExecuteAction", 5), ("Fertig", -1), ("Abbruch", -2)] {
        run(database, &text!("INSERT INTO `InstallUISequence` (`Action`, `Sequence`) VALUES ('{name}', {at})"));
    }
}
fn talk(machine: &Rc<Machine>, inputs: &[(&'static str, Act)]) -> (u32, Rc<Stage>) {
    let world: Rc<dyn World> = machine.clone();
    let database = Database::open(machine.open(PLACE).unwrap(), PLACE, Mode::Read).unwrap();
    let mut session = Session::new(world, database, PLACE, PLACE, &[]).unwrap();
    assert!(session.has_dialogs());
    let stage = Rc::new(Stage { inputs: RefCell::new(inputs.into()), seen: Default::default(), told: Default::default(), machine: machine.clone(), pages: Default::default() });
    let code = session.talk(stage.clone());
    assert!(stage.inputs.borrow().is_empty(), "{:?}", stage.seen.borrow());
    (code, stage)
}
#[test]
fn dialogs() {
    let machine = Machine::new();
    let mut database = package(0);
    with_dialogs(&mut database);
    place(&machine, &mut database, PLACE);
    machine.folders(r"C:\Eigene\Programme\");
    let before = machine.shape();
    // Gesperrt tut der Knopf nichts. Beim Abbrechen erst Nein, dann Ja.
    let (code, stage) = talk(&machine, &[("Weiter", Act::Press), ("", Act::Close), ("Nein", Act::Press), ("Weg", Act::Press), ("Ja", Act::Press), ("Zu", Act::Press)]);
    assert_eq!((code, stage.seen.borrow().join(" ")), (1602, "Willkommen Sicher Willkommen Sicher Abbruch".into()));
    assert_eq!(machine.shape(), before);
    let pages = stage.pages.borrow();
    let first = &pages["Willkommen"];
    assert_eq!(first.items.iter().map(|one| &*one.name).collect::<Vec<_>>(), ["Ja", "Weiter", "Weg", "Titel", "Lizenz"]);
    assert_eq!(first.items[4].text, r"{\rtf1\ansi Die Lizenz [1]}");
    assert!(first.title.ends_with(" einrichten") && !first.items[1].enabled && first.items[3].text.starts_with("Hallo ") && first.items[3].style.as_ref().unwrap().size == 12);
    drop(pages);
    // Ein anderer Ordner und ein Merkmal weniger
    let (code, stage) = talk(&machine, &[("Ja", Act::Type("1")), ("Weiter", Act::Press), ("Baum", Act::Feature("Extra", false)), ("Suchen", Act::Press), ("Pfad", Act::Type(r"C:\Eigene\..\Windows")), ("Gut", Act::Press), ("Pfad", Act::Type(r"C:\Eigene\Programme")), ("Hoch", Act::Press),
        ("Liste", Act::Type("Programme")), ("Liste", Act::Open), ("Gut", Act::Press), ("Weiter", Act::Press), ("Zu", Act::Press)]);
    assert_eq!(code, 0, "{:?} {}", stage.seen.borrow(), log(&machine));
    assert_eq!(stage.told.borrow().len(), 1, "Der falsche Ordner bleibt nicht unbemerkt");
    let seen = stage.seen.borrow().join(" ");
    assert!(seen.contains(r#"("ADDLOCAL", "Alles")"#) && seen.contains(r#"("NAME", "#) && seen.contains(r#"("OK", "1")"#) && !seen.contains("ProgramFiles64Folder") && !seen.contains("TARGETDIR") && !seen.contains("Laeuft") && seen.ends_with("Fertig"), "{seen}");
    assert!(machine.data(r"C:\Eigene\Programme\Nyu App.exe").is_some() && machine.data(r"C:\Eigene\Programme\Unter\zusatz.txt").is_none(), "{seen} {}", log(&machine));
    let pages = stage.pages.borrow();
    let tree = &pages["Wahl"].items[0].branches;
    assert_eq!(tree.iter().map(|one| (&*one.title, one.depth, one.on)).collect::<Vec<_>>(), [("Alles davon", 0, true), ("Extra", 1, false)]);
    assert!(pages["Wahl"].items.iter().any(|one| one.text == "Mehr"));
}
