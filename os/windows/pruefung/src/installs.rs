// SPDX-License-Identifier: GPL-2.0-or-later
//! Baut mit den Funktionen von `msi.dll` ein Paket und installiert es: für alle, für einen, mit eigenen Aktionen und mit Fehlern. Das läuft
//! nur in NyuOS, auf einem echten PC wird damit nichts installiert.
use crate::{api::CreateProcessW, say, wide};
use alloc::{format, string::String, vec, vec::Vec};
use core::{ptr::{null, null_mut}, sync::atomic::{AtomicU32, Ordering::Relaxed}};

#[bridge::import]
#[link(name = "msi", kind = "raw-dylib")]
extern "system" {
    fn MsiCloseHandle(handle: u32) -> u32;
    fn MsiCreateRecord(count: u32) -> u32;
    fn MsiRecordSetStreamW(record: u32, field: u32, path: *const u16) -> u32;
    fn MsiOpenDatabaseW(path: *const u16, mode: u64, database: *mut u32) -> u32;
    fn MsiDatabaseOpenViewW(database: u32, query: *const u16, view: *mut u32) -> u32;
    fn MsiViewExecute(view: u32, record: u32) -> u32;
    fn MsiDatabaseCommit(database: u32) -> u32;
    fn MsiGetSummaryInformationW(database: u32, path: *const u16, changes: u32, summary: *mut u32) -> u32;
    fn MsiSummaryInfoSetPropertyW(summary: u32, id: u32, kind: u32, number: i32, time: *const [u32; 2], text: *const u16) -> u32;
    fn MsiSummaryInfoPersist(summary: u32) -> u32;
    fn MsiSetInternalUI(level: u32, window: *mut u64) -> u32;
    fn MsiInstallProductW(path: *const u16, line: *const u16) -> u32;
    fn MsiInstallProductA(path: *const u8, line: *const u8) -> u32;
    fn MsiConfigureProductExW(product: *const u16, level: i32, state: i32, line: *const u16) -> u32;
    fn MsiConfigureFeatureW(product: *const u16, feature: *const u16, state: i32) -> u32;
    fn MsiReinstallProductW(product: *const u16, modes: u32) -> u32;
    fn MsiQueryProductStateW(product: *const u16) -> i32;
    fn MsiQueryFeatureStateW(product: *const u16, feature: *const u16) -> i32;
    fn MsiGetProductInfoW(product: *const u16, name: *const u16, buffer: *mut u16, size: *mut u32) -> u32;
    fn MsiEnumProductsW(index: u32, buffer: *mut u16) -> u32;
    fn MsiEnumRelatedProductsW(upgrade: *const u16, reserved: u32, index: u32, buffer: *mut u16) -> u32;
    fn MsiGetComponentPathW(product: *const u16, component: *const u16, buffer: *mut u16, size: *mut u32) -> i32;
    fn MsiProvideComponentW(product: *const u16, feature: *const u16, component: *const u16, mode: u32, buffer: *mut u16, size: *mut u32) -> u32;
    fn MsiOpenPackageW(path: *const u16, target: *mut u32) -> u32;
    fn MsiOpenProductW(product: *const u16, target: *mut u32) -> u32;
    fn MsiGetPropertyW(install: u32, name: *const u16, buffer: *mut u16, size: *mut u32) -> u32;
    fn MsiSetPropertyW(install: u32, name: *const u16, value: *const u16) -> u32;
    fn MsiGetTargetPathW(install: u32, folder: *const u16, buffer: *mut u16, size: *mut u32) -> u32;
    fn MsiDoActionW(install: u32, action: *const u16) -> u32;
    fn MsiEvaluateConditionW(install: u32, text: *const u16) -> u32;
    fn MsiGetActiveDatabase(install: u32) -> u32;
    fn MsiEnableLogW(modes: u32, path: *const u16, attributes: u32) -> u32;
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn FindWindowW(class: *const u16, title: *const u16) -> u64;
    fn FindWindowExW(parent: u64, after: u64, class: *const u16, title: *const u16) -> u64;
    fn SendMessageW(window: u64, message: u32, first: u64, second: i64) -> i64;
    fn IsWindowEnabled(window: u64) -> i32;
    fn GetWindowTextW(window: u64, text: *mut u16, room: i32) -> i32;
    fn EnumWindows(call: unsafe extern "system" fn(nt::Word, nt::Word) -> i32, value: u64) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetSystemTimeAsFileTime(time: *mut nt::Full);
    fn GetTempPathW(size: u32, buffer: *mut u16) -> u32;
    fn CreateDirectoryW(name: *const u16, security: u64) -> i32;
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: u64, how: u32, flags: u32, template: u64) -> u64;
    fn ReadFile(file: u64, buffer: *mut u8, length: u32, count: *mut u32, overlapped: u64) -> i32;
    fn WriteFile(file: u64, buffer: *const u8, length: u32, count: *mut u32, overlapped: u64) -> i32;
    fn CloseHandle(handle: u64) -> i32;
    fn DeleteFileW(name: *const u16) -> i32;
    fn CopyFileW(from: *const u16, to: *const u16, keep: i32) -> i32;
    fn WaitForSingleObject(handle: u64, milliseconds: u32) -> u32;
    fn GetExitCodeProcess(process: u64, code: *mut u32) -> i32;
    fn GetExitCodeThread(thread: u64, code: *mut u32) -> i32;
    fn CreateThread(security: u64, stack: u64, entry: unsafe extern "system" fn(nt::Word) -> u32, argument: u64, flags: u32, id: *mut u32) -> u64;
    fn LoadLibraryW(name: *const u16) -> u64;
    fn GetProcAddress(library: u64, name: *const u8) -> u64;
    fn ReleaseMutex(mutex: u64) -> i32;
    fn CreateMutexW(security: u64, owned: i32, name: *const u16) -> u64;
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn RegGetValueW(key: u64, below: *const u16, name: *const u16, flags: u32, kind: *mut u32, data: *mut u8, size: *mut u32) -> u32;
}
const USER: u64 = 0xffff_ffff_8000_0001;
const MACHINE: u64 = 0xffff_ffff_8000_0002;
/// Zwei Fassungen desselben Programms
const CODES: [&str; 2] = ["{6E797531-0000-4000-8000-000000000001}", "{6E797531-0000-4000-8000-000000000002}"];
const UPGRADE: &str = "{6E797531-0000-4000-8000-0000000000FF}";
const APP: &str = "{6E797531-0000-4000-8000-0000000000A1}";
const ABSENT: i32 = 2;
const LOCAL: i32 = 3;
const DEFAULT: i32 = 5;

unsafe fn write(path: &str, data: &[u8]) {
    let (file, mut count) = (CreateFileW(wide(path).as_ptr(), 0x4000_0000, 0, 0, 2, 0, 0), 0);
    assert!(file != u64::MAX && WriteFile(file, data.as_ptr(), data.len() as u32, &mut count, 0) != 0, "{path}");
    CloseHandle(file);
}
unsafe fn read(path: &str) -> Option<Vec<u8>> {
    let file = CreateFileW(wide(path).as_ptr(), 0x8000_0000, 7, 0, 3, 0, 0);
    if file == u64::MAX {
        return None;
    }
    let (mut data, mut count) = (vec![0; 1 << 20], 0);
    ReadFile(file, data.as_mut_ptr(), 1 << 20, &mut count, 0);
    CloseHandle(file);
    data.truncate(count as usize);
    Some(data)
}
unsafe fn registry(root: u64, key: &str, name: &str) -> Option<String> {
    let (mut buffer, mut size) = ([0u16; 400], 800);
    match RegGetValueW(root, wide(key).as_ptr(), wide(name).as_ptr(), 2, null_mut(), buffer.as_mut_ptr().cast(), &mut size) {
        0 => Some(String::from_utf16_lossy(&buffer[..size as usize / 2 - 1])),
        _ => None,
    }
}
/// Ruft etwas, das Text liefert.
/// Der neueste Eintrag unter „Zuletzt benutzt“
unsafe fn first_recent() -> Option<String> {
    let (mut text, mut size) = (vec![0u16; 8000], 16_000);
    let code = RegGetValueW(0x8000_0001, wide(r"Software\NyuOS\Startmenü").as_ptr(), wide("Dateien").as_ptr(), 0x20, null_mut(), text.as_mut_ptr().cast(), &mut size);
    (code == 0).then(|| String::from_utf16_lossy(text.split(|&c| c == 0).next().unwrap_or(&[])))
}
fn told(ask: impl FnOnce(*mut u16, *mut u32) -> u32) -> Result<String, u32> {
    let (mut buffer, mut size) = ([0u16; 400], 400);
    match ask(buffer.as_mut_ptr(), &mut size) {
        0 => Ok(String::from_utf16_lossy(&buffer[..size as usize])),
        code => Err(code),
    }
}
unsafe fn info(product: &str, name: &str) -> Result<String, u32> {
    told(|buffer, size| MsiGetProductInfoW(wide(product).as_ptr(), wide(name).as_ptr(), buffer, size))
}
unsafe fn state(product: &str) -> i32 {
    MsiQueryProductStateW(wide(product).as_ptr())
}
/// Startet ein Programm und liefert sein Ende.
unsafe fn start(line: &str) -> u32 {
    let (mut line, mut startup, mut made) = (wide(line), [0u64; 13], [0u64; 3]);
    startup[0] = 104;
    assert!(CreateProcessW(null(), line.as_mut_ptr(), 0, 0, 0, 0, 0, null(), &startup, &mut made) != 0);
    let mut code = 0;
    assert!(WaitForSingleObject(made[0], 60_000) == 0 && GetExitCodeProcess(made[0], &mut code) != 0);
    CloseHandle(made[0]);
    CloseHandle(made[1]);
    code
}

/// Ein Archiv ohne Verfahren
fn cabinet(files: &[(&str, &[u8])]) -> Vec<u8> {
    let data: Vec<u8> = files.iter().flat_map(|file| file.1.iter().copied()).collect();
    let (mut list, mut at) = (Vec::new(), 0u32);
    for (name, part) in files {
        list.extend((part.len() as u32).to_le_bytes());
        list.extend(at.to_le_bytes());
        list.extend([0; 8]);
        list.extend(name.bytes().chain([0]));
        at += part.len() as u32;
    }
    let blocks: Vec<&[u8]> = data.chunks(0x8000).collect();
    let total = 44 + list.len() + data.len() + 8 * blocks.len();
    let mut out = Vec::from(*b"MSCF\0\0\0\0");
    out.extend((total as u32).to_le_bytes());
    out.extend([0; 4]);
    out.extend(44u32.to_le_bytes());
    out.extend([0, 0, 0, 0, 3, 1, 1, 0]);
    out.extend((files.len() as u16).to_le_bytes());
    out.extend([0; 6]);
    out.extend((44 + list.len() as u32).to_le_bytes());
    out.extend((blocks.len() as u16).to_le_bytes());
    out.extend([0, 0]);
    out.extend(list);
    for block in blocks {
        out.extend([0; 4]);
        out.extend((block.len() as u16).to_le_bytes());
        out.extend((block.len() as u16).to_le_bytes());
        out.extend(block);
    }
    out
}
unsafe fn sql(database: u32, text: &str, stream: Option<&str>) {
    let (mut view, mut record) = (0, 0);
    if let Some(path) = stream {
        record = MsiCreateRecord(1);
        assert!(MsiRecordSetStreamW(record, 1, wide(path).as_ptr()) == 0, "{path}");
    }
    let code = MsiDatabaseOpenViewW(database, wide(text).as_ptr(), &mut view);
    assert!(code == 0, "{text}: {code}");
    let code = MsiViewExecute(view, record);
    assert!(code == 0, "{text}: {code}");
    MsiCloseHandle(view);
    MsiCloseHandle(record);
}
const TABLES: [&str; 15] = ["CREATE TABLE `AdminExecuteSequence` (`Action` CHAR(72) NOT NULL, `Condition` CHAR(255), `Sequence` SHORT PRIMARY KEY `Action`)",
    "CREATE TABLE `Property` (`Property` CHAR(72) NOT NULL, `Value` LONGCHAR NOT NULL PRIMARY KEY `Property`)",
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
    "CREATE TABLE `Environment` (`Environment` CHAR(72) NOT NULL, `Name` CHAR(255) NOT NULL, `Value` CHAR(255), `Component_` CHAR(72) NOT NULL PRIMARY KEY `Environment`)"];
/// `Neustart`, `Setzen` und die anderen fremden Namen sind eigene Aktionen oder laufen nur unter einer Bedingung.
const SEQUENCE: [(&str, &str); 26] = [("FindRelatedProducts", ""), ("CostInitialize", ""), ("FileCost", ""), ("CostFinalize", ""), ("MigrateFeatureStates", ""), ("InstallValidate", ""), ("Merken", ""), ("RemoveExistingProducts", ""), ("Setzen", "NOT REMOVE"),
    ("InstallInitialize", ""), ("ProcessComponents", ""), ("UnpublishFeatures", ""), ("RemoveRegistryValues", ""), ("RemoveShortcuts", ""), ("RemoveEnvironmentStrings", ""), ("RemoveFiles", ""), ("InstallFiles", ""), ("CreateShortcuts", ""),
    ("WriteRegistryValues", ""), ("WriteEnvironmentStrings", ""), ("Spaeter", "NOT REMOVE"), ("Schlecht", "SCHLECHT"), ("RegisterProduct", ""), ("PublishFeatures", ""), ("PublishProduct", ""), ("InstallFinalize", "")];
/// Baut Fassung 0 oder 1. Eine Datei liegt im Archiv im Paket, die andere daneben.
unsafe fn package(folder: &str, number: usize) -> String {
    let (path, text, narrow) = (format!("{folder}\\probe{number}.msi"), [&b"erste Fassung"[..], b"zweite Fassung"][number], size_of::<nt::Word>() == 4);
    let mut db = 0;
    assert!(MsiOpenDatabaseW(wide(&path).as_ptr(), 3, &mut db) == 0);
    TABLES.iter().for_each(|table| sql(db, table, None));
    let version = ["1.0.0", "2.0.0"][number];
    for (name, value) in [("ProductCode", CODES[number]), ("ProductName", "Nyu Einbau"), ("ProductVersion", version), ("Manufacturer", "NyuOS"), ("ProductLanguage", "1031"), ("UpgradeCode", UPGRADE), ("ALLUSERS", "1"), ("SecureCustomProperties", "ALTES")] {
        sql(db, &format!("INSERT INTO `Property` (`Property`, `Value`) VALUES ('{name}', '{value}')"), None);
    }
    let programs = if narrow { "ProgramFilesFolder" } else { "ProgramFiles64Folder" };
    for (name, parent, target) in [("TARGETDIR", "", "SourceDir"), (programs, "TARGETDIR", "."), ("ORT", programs, "NyuEinbau:."), ("ProgramMenuFolder", "TARGETDIR", ".:.")] {
        sql(db, &format!("INSERT INTO `Directory` (`Directory`, `Directory_Parent`, `DefaultDir`) VALUES ('{name}', '{parent}', '{target}')"), None);
    }
    sql(db, "INSERT INTO `Feature` (`Feature`, `Level`, `Attributes`) VALUES ('Alles', 1, 0)", None);
    sql(db, "INSERT INTO `Feature` (`Feature`, `Feature_Parent`, `Level`, `Attributes`) VALUES ('Extra', 'Alles', 200, 0)", None);
    let bits = if narrow { 0 } else { 256 };
    for (name, id, key, feature) in [("App", APP, "app", "Alles"), ("Extra", "{6E797531-0000-4000-8000-0000000000A2}", "extra", "Extra")] {
        sql(db, &format!("INSERT INTO `Component` (`Component`, `ComponentId`, `Directory_`, `Attributes`, `KeyPath`) VALUES ('{name}', '{id}', 'ORT', {bits}, '{key}')"), None);
        sql(db, &format!("INSERT INTO `FeatureComponents` (`Feature_`, `Component_`) VALUES ('{feature}', '{name}')"), None);
    }
    sql(db, &format!("INSERT INTO `File` (`File`, `Component_`, `FileName`, `FileSize`, `Attributes`, `Sequence`) VALUES ('app', 'App', 'app.txt', {}, 16384, 1)", text.len()), None);
    sql(db, "INSERT INTO `File` (`File`, `Component_`, `FileName`, `FileSize`, `Attributes`, `Sequence`) VALUES ('extra', 'Extra', 'EXTRA~1.TXT|Extra Datei.txt', 5, 8192, 2)", None);
    let archive = format!("{folder}\\archiv");
    write(&archive, &cabinet(&[("app", text)]));
    write(&format!("{folder}\\Extra Datei.txt"), b"extra");
    sql(db, "INSERT INTO `_Streams` (`Name`, `Data`) VALUES ('app.cab', ?)", Some(&archive));
    sql(db, "INSERT INTO `Media` (`DiskId`, `LastSequence`, `Cabinet`) VALUES (1, 1, '#app.cab')", None);
    sql(db, "INSERT INTO `Media` (`DiskId`, `LastSequence`) VALUES (2, 2)", None);
    for (at, (action, condition)) in SEQUENCE.iter().enumerate() {
        sql(db, &format!("INSERT INTO `InstallExecuteSequence` (`Action`, `Condition`, `Sequence`) VALUES ('{action}', '{condition}', {})", 100 * (at + 1)), None);
    }
    for (at, action) in ["CostInitialize", "FileCost", "CostFinalize", "InstallValidate", "InstallInitialize", "InstallAdminPackage", "InstallFiles", "InstallFinalize"].iter().enumerate() {
        sql(db, &format!("INSERT INTO `AdminExecuteSequence` (`Action`, `Sequence`) VALUES ('{action}', {})", 100 * (at + 1)), None);
    }
    sql(db, "INSERT INTO `InstallExecuteSequence` (`Action`, `Condition`, `Sequence`) VALUES ('ScheduleReboot', 'NEUSTART', 2550)", None);
    sql(db, "INSERT INTO `Binary` (`Name`, `Data`) VALUES ('hilfe', ?)", Some(r"C:\Test\probe.dll"));
    for (name, kind, source, target) in [("Merken", 51, "Spaeter", "Wort=[ProductName]"), ("Setzen", 1, "hilfe", "MsiSetzen"), ("Spaeter", 0x401 | 0x800, "hilfe", "MsiSpaeter"), ("Schlecht", 0x401, "hilfe", "MsiSchlecht")] {
        sql(db, &format!("INSERT INTO `CustomAction` (`Action`, `Type`, `Source`, `Target`) VALUES ('{name}', {kind}, '{source}', '{target}')"), None);
    }
    for (at, (name, value)) in [("Ort", "[ORT]"), ("Datei", "[#app]"), ("Aktion", "[VON_AUSSEN]"), ("Fassung", "[ProductVersion]")].iter().enumerate() {
        sql(db, &format!("INSERT INTO `Registry` (`Registry`, `Root`, `Key`, `Name`, `Value`, `Component_`) VALUES ('r{at}', -1, 'Software\\Nyu Einbau', '{name}', '{value}', 'App')"), None);
    }
    sql(db, "INSERT INTO `Shortcut` (`Shortcut`, `Directory_`, `Name`, `Component_`, `Target`) VALUES ('s', 'ProgramMenuFolder', 'Nyu Einbau', 'App', '[#app]')", None);
    sql(db, &format!("INSERT INTO `Upgrade` (`UpgradeCode`, `VersionMax`, `Attributes`, `ActionProperty`) VALUES ('{UPGRADE}', '{version}', 0, 'ALTES')"), None);
    sql(db, "INSERT INTO `Environment` (`Environment`, `Name`, `Value`, `Component_`) VALUES ('e', '=-NYU_EINBAU', '[ORT]', 'App')", None);
    let mut about = 0;
    assert!(MsiGetSummaryInformationW(db, null(), 10, &mut about) == 0);
    for (id, text) in [(7, if narrow { "Intel;1031".into() } else { "x64;1031".into() }), (9, format!("{{6E797531-0000-4000-8000-00000000010{number}}}"))] {
        assert!(MsiSummaryInfoSetPropertyW(about, id, 30, 0, null(), wide(&text).as_ptr()) == 0);
    }
    // Die erste Fassung verspricht, dass sie ohne Administratorrechte auskommt, wenn sie nur für einen ist.
    for (id, number) in [(14, 200), (15, if number == 0 { 8 } else { 0 })] {
        assert!(MsiSummaryInfoSetPropertyW(about, id, 3, number, null(), null()) == 0);
    }
    assert!(MsiSummaryInfoPersist(about) == 0 && MsiCloseHandle(about) == 0 && MsiDatabaseCommit(db) == 0 && MsiCloseHandle(db) == 0);
    path
}
unsafe fn folder() -> String {
    let mut buffer = [0u16; 300];
    let length = GetTempPathW(300, buffer.as_mut_ptr()) as usize;
    let folder = format!("{}Einbau", String::from_utf16_lossy(&buffer[..length]));
    CreateDirectoryW(wide(&folder).as_ptr(), 0);
    folder
}
/// So viel stimmte nicht. Ein Lauf zeigt damit alles auf einmal.
static WRONG: AtomicU32 = AtomicU32::new(0);
macro_rules! check {
    ($right:expr $(, $($about:tt)*)?) => {
        if !$right {
            WRONG.fetch_add(1, Relaxed);
            say!("Falsch, Zeile {}: {} {}", line!(), stringify!($right), String::new() $(+ &format!($($about)*))?);
        }
    };
}
fn all_right() {
    assert!(WRONG.load(Relaxed) == 0);
}
const APP_FILE: &str = r"C:\Programme\NyuEinbau\app.txt";
const EXTRA_FILE: &str = r"C:\Programme\NyuEinbau\Extra Datei.txt";
const LINK: &str = r"C:\ProgramData\Startmenü\Nyu Einbau.lnk";
const KEY: &str = r"Software\Nyu Einbau";
unsafe fn is_gone() {
    check!(read(APP_FILE).is_none() && read(EXTRA_FILE).is_none() && read(LINK).is_none() && registry(MACHINE, KEY, "Ort").is_none());
    check!(CODES.iter().all(|code| state(code) == -1), "noch eingetragen");
}
unsafe fn install(path: &str, line: &str, wanted: u32) {
    let code = MsiInstallProductW(wide(path).as_ptr(), wide(line).as_ptr());
    if code != wanted {
        let log = read(&format!("{}\\protokoll.txt", folder())).unwrap_or_default();
        let log = String::from_utf16_lossy(&log.chunks_exact(2).map(|two| u16::from_le_bytes([two[0], two[1]])).collect::<Vec<_>>());
        log.lines().rev().take(25).collect::<Vec<_>>().iter().rev().for_each(|line| say!("  {line}"));
    }
    check!(code == wanted, "{path} {line}: {code} statt {wanted}");
}

/// Mit Administratorrechten, für alle
pub unsafe fn run() {
    let folder = folder();
    let [old, new] = [0, 1].map(|number| package(&folder, number));
    MsiSetInternalUI(2, null_mut());
    MsiEnableLogW(0x7fff, wide(&format!("{folder}\\protokoll.txt")).as_ptr(), 0);
    is_gone();

    // Was nicht geht, sagt die Zahl.
    write(&format!("{folder}\\kaputt.msi"), b"Das ist kein Paket.");
    install(&format!("{folder}\\fehlt.msi"), "", 1619);
    install(&format!("{folder}\\kaputt.msi"), "", 1620);
    install(&old, "Unsinn", 1639);
    install(&old, "REMOVE=ALL", 1605);
    check!(start(&format!("msiexec /x {} /qn", CODES[0])) == 1605);
    check!(MsiConfigureProductExW(wide(CODES[0]).as_ptr(), 0, ABSENT, null()) == 1605 && MsiReinstallProductW(wide("x").as_ptr(), 0) == 87);
    let turn = CreateMutexW(0, 1, wide(r"Global\_MSIExecute").as_ptr());
    install(&old, "", 1618);
    ReleaseMutex(turn);
    CloseHandle(turn);
    // Eine eigene Aktion scheitert, und nichts bleibt zurück.
    install(&old, "SCHLECHT=1", 1603);
    is_gone();

    install(&old, "", 0);
    check!(read(APP_FILE).unwrap_or_default() == b"erste Fassung" && read(EXTRA_FILE).is_none() && read(LINK).is_some());
    let value = |name: &str| registry(MACHINE, KEY, name).unwrap_or_default();
    check!(value("Ort") == r"C:\Programme\NyuEinbau\" && value("Datei") == APP_FILE && value("Fassung") == "1.0.0", "{} {}", value("Ort"), value("Datei"));
    // Die Bibliothek hat Eigenschaften gelesen und gesetzt und im Ablauf ihre Angaben bekommen.
    check!(value("Aktion") == "Nyu Einbau 1.0.0" && value("Spaeter") == "Wort=Nyu Einbau", "{} {}", value("Aktion"), value("Spaeter"));
    check!(registry(USER, "Environment", "NYU_EINBAU").as_deref() == Some(r"C:\Programme\NyuEinbau\"));
    let entry = format!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{}", CODES[0]);
    check!(registry(MACHINE, &entry, "DisplayName").as_deref() == Some("Nyu Einbau") && registry(MACHINE, &entry, "UninstallString").unwrap_or_default() == format!("MsiExec.exe /X{}", CODES[0]));
    check!(state(CODES[0]) == DEFAULT && info(CODES[0], "VersionString").unwrap_or_default() == "1.0.0" && info(CODES[0], "InstalledProductName").unwrap_or_default() == "Nyu Einbau");
    check!(info(CODES[1], "VersionString") == Err(1605) && info(CODES[0], "Unfug") == Err(1608));
    let mut code = [0u16; 39];
    check!(MsiEnumProductsW(0, code.as_mut_ptr()) == 0 && code[..38] == wide(CODES[0])[..38] && MsiEnumProductsW(1, code.as_mut_ptr()) == 259);
    check!(MsiEnumRelatedProductsW(wide(UPGRADE).as_ptr(), 0, 0, code.as_mut_ptr()) == 0 && code[..38] == wide(CODES[0])[..38]);
    let where_is = || told(|buffer, size| if MsiGetComponentPathW(wide(CODES[0]).as_ptr(), wide(APP).as_ptr(), buffer, size) == LOCAL { 0 } else { 1 });
    check!(where_is().unwrap_or_default() == APP_FILE);

    // Ein Merkmal dazu, seine Datei liegt neben dem Paket. Danach wieder weg.
    let feature = |name: &str| MsiQueryFeatureStateW(wide(CODES[0]).as_ptr(), wide(name).as_ptr());
    check!(feature("Alles") == LOCAL && feature("Extra") == ABSENT && feature("Nie") == -1);
    let set = |state: i32| MsiConfigureFeatureW(wide(CODES[0]).as_ptr(), wide("Extra").as_ptr(), state);
    check!(set(LOCAL) == 0 && feature("Extra") == LOCAL && read(EXTRA_FILE).unwrap_or_default() == b"extra");
    check!(set(ABSENT) == 0 && feature("Extra") == ABSENT && read(EXTRA_FILE).is_none());

    // Fehlt etwas, holt es das Reparieren zurück, auch wenn das Paket längst weg ist.
    let hidden = format!("{folder}\\woanders");
    check!(CopyFileW(wide(&old).as_ptr(), wide(&hidden).as_ptr(), 0) != 0 && DeleteFileW(wide(&old).as_ptr()) != 0);
    DeleteFileW(wide(APP_FILE).as_ptr());
    check!(where_is().is_err());
    check!(start(&format!("msiexec.exe /fomus {} /quiet", CODES[0])) == 0 && read(APP_FILE).unwrap_or_default() == b"erste Fassung");
    DeleteFileW(wide(APP_FILE).as_ptr());
    let path = told(|buffer, size| MsiProvideComponentW(wide(CODES[0]).as_ptr(), wide("Alles").as_ptr(), wide(APP).as_ptr(), 0, buffer, size));
    check!(path.as_deref() == Ok(APP_FILE) && read(APP_FILE).is_some(), "{path:?}");
    check!(CopyFileW(wide(&hidden).as_ptr(), wide(&old).as_ptr(), 0) != 0);

    // Scheitert die neue Fassung, bleibt die alte ganz da. Sonst ersetzt sie sie.
    install(&new, "SCHLECHT=1", 1603);
    check!(state(CODES[0]) == DEFAULT && state(CODES[1]) == -1 && read(APP_FILE).unwrap_or_default() == b"erste Fassung" && value("Fassung") == "1.0.0" && read(LINK).is_some());
    check!(MsiInstallProductA(format!("{new}\0").as_ptr(), c"NEUSTART=1 REBOOT=ReallySuppress".as_ptr().cast()) == 3010);
    check!(state(CODES[0]) == -1 && state(CODES[1]) == DEFAULT && read(APP_FILE).unwrap_or_default() == b"zweite Fassung" && value("Fassung") == "2.0.0");

    opened(&new);
    let log = format!("{folder}\\weg.txt");
    check!(start(&format!("msiexec /x \"{new}\" /qn /l*v \"{log}\"")) == 0 && read(&log).is_some_and(|log| log.len() > 500));
    is_gone();
    check!(registry(USER, "Environment", "NYU_EINBAU").is_none() && registry(MACHINE, &entry, "DisplayName").is_none());
    // Nur auspacken trägt nichts ein.
    check!(start(&format!("msiexec /a \"{new}\" /qn TARGETDIR=\"{folder}\\offen\"")) == 0);
    check!(read(&format!("{folder}\\offen\\NyuEinbau\\app.txt")).or(read(&format!("{folder}\\offen\\app.txt"))).unwrap_or_default() == b"zweite Fassung");
    is_gone();
    dialogs(&folder, &old);
    all_right();
}
/// Baut Dialoge in ein Paket.
unsafe fn with_dialogs(path: &str) {
    let mut db = 0;
    assert!(MsiOpenDatabaseW(wide(path).as_ptr(), 1, &mut db) == 0);
    for text in ["CREATE TABLE `Dialog` (`Dialog` CHAR(72) NOT NULL, `HCentering` SHORT NOT NULL, `VCentering` SHORT NOT NULL, `Width` SHORT NOT NULL, `Height` SHORT NOT NULL, `Attributes` LONG, `Title` CHAR(128), `Control_First` CHAR(50) NOT NULL, `Control_Default` CHAR(50), `Control_Cancel` CHAR(50) PRIMARY KEY `Dialog`)",
        "CREATE TABLE `Control` (`Dialog_` CHAR(72) NOT NULL, `Control` CHAR(50) NOT NULL, `Type` CHAR(20) NOT NULL, `X` SHORT NOT NULL, `Y` SHORT NOT NULL, `Width` SHORT NOT NULL, `Height` SHORT NOT NULL, `Attributes` LONG, `Property` CHAR(50), `Text` LONGCHAR, `Control_Next` CHAR(50), `Help` CHAR(50) PRIMARY KEY `Dialog_`, `Control`)",
        "CREATE TABLE `ControlEvent` (`Dialog_` CHAR(72) NOT NULL, `Control_` CHAR(50) NOT NULL, `Event` CHAR(50) NOT NULL, `Argument` CHAR(255) NOT NULL, `Condition` CHAR(255), `Ordering` SHORT PRIMARY KEY `Dialog_`, `Control_`, `Event`, `Argument`, `Condition`)",
        "CREATE TABLE `ControlCondition` (`Dialog_` CHAR(72) NOT NULL, `Control_` CHAR(50) NOT NULL, `Action` CHAR(50) NOT NULL, `Condition` CHAR(255) NOT NULL PRIMARY KEY `Dialog_`, `Control_`, `Action`, `Condition`)",
        "CREATE TABLE `RadioButton` (`Property` CHAR(72) NOT NULL, `Order` SHORT NOT NULL, `Value` CHAR(64) NOT NULL, `X` SHORT NOT NULL, `Y` SHORT NOT NULL, `Width` SHORT NOT NULL, `Height` SHORT NOT NULL, `Text` CHAR(64), `Help` CHAR(50) PRIMARY KEY `Property`, `Order`)",
        "CREATE TABLE `ComboBox` (`Property` CHAR(72) NOT NULL, `Order` SHORT NOT NULL, `Value` CHAR(64) NOT NULL, `Text` CHAR(64) PRIMARY KEY `Property`, `Order`)",
        "CREATE TABLE `TextStyle` (`TextStyle` CHAR(72) NOT NULL, `FaceName` CHAR(32) NOT NULL, `Size` SHORT NOT NULL, `Color` LONG, `StyleBits` SHORT PRIMARY KEY `TextStyle`)",
        "CREATE TABLE `InstallUISequence` (`Action` CHAR(72) NOT NULL, `Condition` CHAR(255), `Sequence` SHORT PRIMARY KEY `Action`)",
        "INSERT INTO `TextStyle` (`TextStyle`, `FaceName`, `Size`, `StyleBits`) VALUES ('Titel', 'Tahoma', 12, 1)",
        "INSERT INTO `Dialog` (`Dialog`, `HCentering`, `VCentering`, `Width`, `Height`, `Attributes`, `Title`, `Control_First`, `Control_Default`, `Control_Cancel`) VALUES ('Start', 50, 50, 370, 270, 3, '[ProductName] einrichten', 'Ja', 'Weiter', 'Weg')",
        "INSERT INTO `Dialog` (`Dialog`, `HCentering`, `VCentering`, `Width`, `Height`, `Attributes`, `Title`, `Control_First`, `Control_Default`, `Control_Cancel`) VALUES ('Ende', 50, 50, 370, 270, 3, '[ProductName] ist fertig', 'Zu', 'Zu', 'Zu')",
        "UPDATE `Feature` SET `Display` = 1, `Title` = 'Alles davon' WHERE `Feature` = 'Alles'", "UPDATE `Feature` SET `Display` = 2, `Title` = 'Mehr dazu' WHERE `Feature` = 'Extra'",
        "INSERT INTO `RadioButton` (`Property`, `Order`, `Value`, `X`, `Y`, `Width`, `Height`, `Text`) VALUES ('ART', 1, 'a', 0, 0, 80, 14, 'Art A')", "INSERT INTO `RadioButton` (`Property`, `Order`, `Value`, `X`, `Y`, `Width`, `Height`, `Text`) VALUES ('ART', 2, 'b', 90, 0, 80, 14, 'Art B')",
        "INSERT INTO `ComboBox` (`Property`, `Order`, `Value`, `Text`) VALUES ('FARBE', 1, 'r', 'Rot')", "INSERT INTO `ComboBox` (`Property`, `Order`, `Value`, `Text`) VALUES ('FARBE', 2, 'g', 'Grün')", "INSERT INTO `Property` (`Property`, `Value`) VALUES ('ART', 'a')"] {
        sql(db, text, None);
    }
    for (dialog, name, kind, area, attributes, property, text) in [("Start", "Titel", "Text", [20, 10, 330, 20], 0x1_0003, "", "{\\Titel}Willkommen bei [ProductName]"), ("Start", "Strich", "Line", [0, 34, 370, 0], 1, "", ""), ("Start", "Lizenz", "ScrollableText", [20, 42, 330, 50], 3, "", r"{\rtf1\ansi Die Lizenz ist {\b kurz}.}"),
        ("Start", "Ja", "CheckBox", [20, 98, 200, 16], 3, "OK", "Einverstanden"), ("Start", "Ort", "PathEdit", [20, 120, 330, 18], 3, "ORT", "{260}"), ("Start", "Art", "RadioButtonGroup", [20, 146, 200, 16], 3, "ART", ""), ("Start", "Farbe", "ComboBox", [240, 146, 110, 16], 3, "FARBE", ""),
        ("Start", "Baum", "SelectionTree", [20, 168, 330, 60], 3, "", ""), ("Start", "Weiter", "PushButton", [230, 243, 56, 17], 1, "", "Weiter"), ("Start", "Weg", "PushButton", [300, 243, 56, 17], 3, "", "Abbrechen"), ("Ende", "Zu", "PushButton", [300, 243, 56, 17], 3, "", "Fertig")] {
        let [x, y, width, height] = area;
        sql(db, &format!("INSERT INTO `Control` (`Dialog_`, `Control`, `Type`, `X`, `Y`, `Width`, `Height`, `Attributes`, `Property`, `Text`) VALUES ('{dialog}', '{name}', '{kind}', {x}, {y}, {width}, {height}, {attributes}, '{property}', '{text}')"), None);
    }
    for (at, (dialog, name, event, argument)) in [("Start", "Weiter", "SetTargetPath", "ORT"), ("Start", "Weiter", "EndDialog", "Return"), ("Start", "Weg", "EndDialog", "Exit"), ("Ende", "Zu", "EndDialog", "Return")].into_iter().enumerate() {
        sql(db, &format!("INSERT INTO `ControlEvent` (`Dialog_`, `Control_`, `Event`, `Argument`, `Condition`, `Ordering`) VALUES ('{dialog}', '{name}', '{event}', '{argument}', '1', {at})"), None);
    }
    for (action, condition) in [("Enable", "OK"), ("Disable", "NOT OK")] {
        sql(db, &format!("INSERT INTO `ControlCondition` (`Dialog_`, `Control_`, `Action`, `Condition`) VALUES ('Start', 'Weiter', '{action}', '{condition}')"), None);
    }
    for (name, at) in [("CostInitialize", 1), ("FileCost", 2), ("CostFinalize", 3), ("Start", 4), ("ExecuteAction", 5), ("Ende", -1)] {
        sql(db, &format!("INSERT INTO `InstallUISequence` (`Action`, `Sequence`) VALUES ('{name}', {at})"), None);
    }
    assert!(MsiDatabaseCommit(db) == 0 && MsiCloseHandle(db) == 0);
}
/// Der Einstieg von `msiexec.exe`, hier im eigenen Prozess
unsafe extern "system" fn installer(line: nt::Word) -> u32 {
    let entry = GetProcAddress(LoadLibraryW(wide("msi.dll").as_ptr()), c"NyuInstaller".as_ptr().cast());
    let entry: unsafe extern "system" fn(*const u16) -> u32 = core::mem::transmute(entry as usize);
    entry(line as usize as *const u16)
}
unsafe extern "system" fn tell_window(window: nt::Word, seen: nt::Word) -> i32 {
    let seen = &mut *(seen as usize as *mut String);
    let window = client::sign(window);
    let title = |window: u64| {
        let mut text = [0u16; 200];
        let length = GetWindowTextW(window, text.as_mut_ptr(), 200);
        String::from_utf16_lossy(&text[..length.max(0) as usize])
    };
    *seen += &format!("[{}]", title(window));
    let mut child = 0;
    loop {
        child = FindWindowExW(window, child, null(), null());
        if child == 0 {
            return 1;
        }
        *seen += &format!(" {},", title(child));
    }
}
/// Wartet auf ein Fenster oder etwas anderes, höchstens eine halbe Minute.
unsafe fn found(what: &str, ask: impl Fn() -> u64) -> u64 {
    for _ in 0..600 {
        let window = ask();
        if window != 0 {
            return window;
        }
        client::kernel32::Sleep(50);
    }
    // Was stattdessen da ist, sagt meist schon, woran es liegt.
    let mut seen = String::new();
    EnumWindows(tell_window, &raw mut seen as usize as u64);
    panic!("{what} kommt nicht. Es gibt: {seen}");
}
/// Bedient die Dialoge eines Pakets wie jemand am Bildschirm.
unsafe fn dialogs(folder: &str, old: &str) {
    let path = format!("{folder}\\dialoge.msi");
    assert!(CopyFileW(wide(old).as_ptr(), wide(&path).as_ptr(), 0) != 0);
    with_dialogs(&path);
    let window = |title: &str| found(title, || FindWindowW(null(), wide(title).as_ptr()));
    let part = |window: u64, class: &str, title: &str| {
        let (class, text) = (wide(class), wide(title));
        found(title, || FindWindowExW(window, 0, class.as_ptr(), if title.is_empty() { null() } else { text.as_ptr() }))
    };
    let click = |handle: u64| SendMessageW(handle, 0xf5, 0, 0);
    // Knöpfe sieht nur der eigene Prozess, und mit 32 Bit übernimmt einer mit 64 Bit. Den schließt der Kernel im Schritt `einbau-fenster`.
    if size_of::<usize>() == 4 {
        return;
    }

    let line = wide(&format!("/i \"{path}\""));
    let thread = CreateThread(0, 0, installer, line.as_ptr() as usize as u64, 0, null_mut());
    let start = window("Nyu Einbau einrichten");
    check!(IsWindowEnabled(part(start, "Button", "Weiter")) == 0);
    click(part(start, "Button", "Einverstanden"));
    let next = part(start, "Button", "Weiter");
    found("Weiter", || IsWindowEnabled(next) as u64);
    click(part(start, "Button", "Art B"));
    let place = format!("{folder}\\Gewählt");
    SendMessageW(part(start, "Edit", ""), 0xc, 0, wide(&place).as_ptr() as i64);
    // Der Text der Lizenz ist da, und im Baum stehen beide Merkmale.
    let license = SendMessageW(part(start, "RichEdit20W", ""), 0xe, 0, 0);
    let entries = SendMessageW(part(start, "SysTreeView32", ""), 0x1105, 0, 0);
    let colors = SendMessageW(part(start, "ComboBox", ""), 0x146, 0, 0);
    check!((20..40).contains(&license) && entries == 2 && colors == 2, "{license} {entries} {colors}");
    click(next);
    let end = window("Nyu Einbau ist fertig");
    check!(read(&format!("{place}\\app.txt")).unwrap_or_default() == b"erste Fassung" && read(APP_FILE).is_none() && state(CODES[0]) == DEFAULT);
    click(part(end, "Button", "Fertig"));
    let mut code = 0;
    assert!(WaitForSingleObject(thread, 60_000) == 0 && GetExitCodeThread(thread, &mut code) != 0);
    check!(code == 0, "{code}");
    let code = start_quiet_removal();
    check!(code == 0 && read(&format!("{place}\\app.txt")).is_none(), "{code}");
    is_gone();
}
unsafe fn start_quiet_removal() -> u32 {
    start(&format!("msiexec /x {} /qn", CODES[0]))
}
/// Ein Paket öffnen, ohne etwas zu installieren
unsafe fn opened(path: &str) {
    let mut install = 0;
    check!(MsiOpenPackageW(wide(path).as_ptr(), &mut install) == 0);
    let get = |name: &str| told(|buffer, size| MsiGetPropertyW(install, wide(name).as_ptr(), buffer, size));
    check!(get("ProductVersion").as_deref() == Ok("2.0.0") && get("Fehlt").as_deref() == Ok(""));
    check!(MsiSetPropertyW(install, wide("Eigen").as_ptr(), wide("7").as_ptr()) == 0);
    check!([("Eigen = 7", 1), ("Eigen > 7", 0), ("", 2), ("(", 3)].iter().all(|(text, wanted)| MsiEvaluateConditionW(install, wide(text).as_ptr()) == *wanted));
    for action in ["CostInitialize", "FileCost", "CostFinalize"] {
        check!(MsiDoActionW(install, wide(action).as_ptr()) == 0, "{action}");
    }
    let target = told(|buffer, size| MsiGetTargetPathW(install, wide("ORT").as_ptr(), buffer, size));
    check!(target.as_deref() == Ok(r"C:\Programme\NyuEinbau\"), "{target:?}");
    let database = MsiGetActiveDatabase(install);
    let mut view = 0;
    check!(MsiDatabaseOpenViewW(database, wide("SELECT * FROM `File`").as_ptr(), &mut view) == 0 && MsiCloseHandle(view) == 0 && MsiCloseHandle(database) == 0);
    check!(MsiCloseHandle(install) == 0 && MsiCloseHandle(install) == 6);
    check!(MsiOpenProductW(wide(CODES[0]).as_ptr(), &mut install) == 1605 && MsiOpenProductW(wide(CODES[1]).as_ptr(), &mut install) == 0);
    check!(told(|buffer, size| MsiGetPropertyW(install, wide("ProductName").as_ptr(), buffer, size)).as_deref() == Ok("Nyu Einbau") && MsiCloseHandle(install) == 0);
}
/// Ohne Administratorrechte: Für sich allein darf jeder, für alle nicht.
pub unsafe fn alone() {
    let folder = folder();
    let path = package(&folder, 0);
    MsiSetInternalUI(2, null_mut());
    MsiEnableLogW(0x7fff, wide(&format!("{folder}\\protokoll.txt")).as_ptr(), 0);
    install(&path, "", 1603);
    is_gone();
    install(&path, &format!("ALLUSERS=\"\" ORT=\"{folder}\\Mein\""), 0);
    check!(read(&format!("{folder}\\Mein\\app.txt")).unwrap_or_default() == b"erste Fassung" && registry(USER, KEY, "Fassung").as_deref() == Some("1.0.0") && registry(MACHINE, KEY, "Fassung").is_none());
    check!(state(CODES[0]) == DEFAULT && info(CODES[0], "AssignmentType").unwrap_or_default() == "0");
    // In den Ordner für alle Programme kommt damit niemand.
    check!(read(APP_FILE).is_none());
    let code = start(&format!("msiexec /x{} /qn", CODES[0]));
    check!(code == 0, "{code}");
    check!(state(CODES[0]) == -1 && read(&format!("{folder}\\Mein\\app.txt")).is_none() && registry(USER, KEY, "Fassung").is_none());
    install(&path, "ALLUSERS=\"\"", 1603);
    is_gone();
    all_right();
}
/// Der Benutzer antwortet auf die Karte. `mode` sagt, was herauskommen soll.
pub unsafe fn asked(mode: &str) {
    let path = package(&folder(), 0);
    match mode {
        "fenster" => {
            let dialogs = format!("{}\\dialoge.msi", folder());
            assert!(CopyFileW(wide(&path).as_ptr(), wide(&dialogs).as_ptr(), 0) != 0);
            with_dialogs(&dialogs);
            let code = start(&format!("msiexec /i \"{dialogs}\""));
            check!(code == 1602, "{code}");
            is_gone();
        }
        "nein" => {
            // So wie ein Doppelklick
            let code = crate::assoc::open("", &path, "", "");
            check!(code == Ok(1602), "{code:?}");
            is_gone();
            // Das Startmenü merkt sich das Paket mit der ganzen Zeit, auch bei 32 Bit.
            let mut now = 0;
            GetSystemTimeAsFileTime(&mut now);
            let when = first_recent().and_then(|line| line.split_once('|')?.0.parse::<u64>().ok());
            check!(when.is_some_and(|when| now.abs_diff(when) < 600_000_000 * 10), "{when:?} statt {now}");
        }
        "ja" => {
            let code = start(&format!("msiexec /i \"{path}\" /passive"));
            check!(code == 0 && read(APP_FILE).unwrap_or_default() == b"erste Fassung" && state(CODES[0]) == DEFAULT, "{code}");
        }
        _ => {
            let code = start(&format!("msiexec /x {} /passive", CODES[0]));
            check!(code == 0, "{code}");
            is_gone();
        }
    }
    all_right();
}
