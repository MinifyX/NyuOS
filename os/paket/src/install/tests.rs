// SPDX-License-Identifier: GPL-2.0-or-later
//! Installieren auf einer erfundenen Platte, die nach jeder beliebigen Zahl von Schritten ausfallen kann
use super::*;
use crate::tests::{roots, Memory, GOOD, LONG, MANY, NOW, PLAIN};
use crate::{Capability, Target};
use std::collections::BTreeMap;

const NEWER: &[u8] = include_bytes!("../../pruef/neu.msix");
const FRAME: &[u8] = include_bytes!("../../pruef/rahmen.msix");
const NAMED: &[u8] = include_bytes!("../../pruef/names.msix");
const OFF: u32 = 1117;
const VERSION: Version = Version([10, 0, 19045, 0]);

/// Pfad und Inhalt, bei Ordnern keiner. Groß und klein ist hier dasselbe wie überall.
#[derive(Clone, Default)]
struct Disk {
    all: BTreeMap<String, (String, Option<Vec<u8>>)>,
    /// Nach so vielen Änderungen geht nichts mehr.
    left: Option<usize>,
    /// Lässt sich nicht löschen, weil es gerade benutzt wird.
    busy: Option<String>,
}
impl Disk {
    fn step(&mut self) -> Result<(), u32> {
        match &mut self.left {
            Some(0) => Err(OFF),
            Some(left) => {
                *left -= 1;
                Ok(())
            }
            None => Ok(()),
        }
    }
    fn add(&mut self, path: &[u16], content: Option<Vec<u8>>) -> Result<String, u32> {
        self.step()?;
        let path = names::text(path);
        if let Some((folder, _)) = path.rsplit_once('\\') {
            assert!(self.all.get(&folder.to_lowercase()).is_some_and(|one| one.1.is_none()), "kein Ordner für {path}");
        }
        let key = path.to_lowercase();
        if self.all.contains_key(&key) {
            return Err(183);
        }
        self.all.insert(key.clone(), (path, content));
        Ok(key)
    }
    fn names(&self) -> Vec<&str> {
        self.all.values().map(|one| &*one.0).collect()
    }
}
impl Store for Disk {
    type File = String;
    fn list(&mut self, folder: &[u16]) -> Result<Vec<(Path, bool)>, u32> {
        let folder = names::text(folder);
        let own = |path: &str| match path.rsplit_once('\\') {
            Some((above, name)) => above.eq_ignore_ascii_case(&folder).then(|| names::units(name)),
            None => folder.is_empty().then(|| names::units(path)),
        };
        Ok(self.all.values().filter_map(|one| Some((own(&one.0)?, one.1.is_none()))).collect())
    }
    fn read(&mut self, file: &[u16]) -> Result<Vec<u8>, u32> {
        self.all.get(&names::text(file).to_lowercase()).and_then(|one| one.1.clone()).ok_or(2)
    }
    fn make_folder(&mut self, folder: &[u16]) -> Result<(), u32> {
        self.add(folder, None).map(drop)
    }
    fn create(&mut self, file: &[u16]) -> Result<String, u32> {
        self.add(file, Some(Vec::new()))
    }
    fn write(&mut self, file: &mut String, data: &[u8]) -> Result<(), u32> {
        self.step()?;
        self.all.get_mut(file).unwrap().1.as_mut().unwrap().extend_from_slice(data);
        Ok(())
    }
    fn close(&mut self, _: String) -> Result<(), u32> {
        self.step()
    }
    fn remove(&mut self, path: &[u16], is_folder: bool) -> Result<(), u32> {
        self.step()?;
        let key = names::text(path).to_lowercase();
        if self.busy.as_ref().is_some_and(|busy| key.ends_with(&**busy)) {
            return Err(32);
        }
        assert!(!is_folder || self.list(path)?.is_empty() || self.busy.is_some(), "{key} ist nicht leer");
        if is_folder && !self.list(path)?.is_empty() {
            return Err(145);
        }
        assert_eq!(self.all.get(&key).map(|one| one.1.is_none()), Some(is_folder), "{key}");
        self.all.remove(&key);
        Ok(())
    }
}
fn put(disk: &mut Disk, bytes: &[u8]) -> Result<String, Refusal> {
    install(disk, &mut Memory(bytes.to_vec()), None, System { roots: &roots(), now: NOW, version: VERSION, is_revoked: &mut |_| false })
}
fn with(all: &[&[u8]]) -> Disk {
    let mut disk = Disk::default();
    all.iter().for_each(|one| drop(put(&mut disk, one).unwrap()));
    disk
}
fn there(disk: &mut Disk) -> Vec<String> {
    installed(disk).unwrap().iter().map(|one| one.identity.full()).collect()
}
/// Welche Fassung ist da, und stimmt jede Datei?
fn state(disk: &mut Disk) -> BTreeMap<String, (String, Option<Vec<u8>>)> {
    disk.left = None;
    clean(disk).unwrap();
    disk.all.clone()
}

#[test]
fn whole_way() {
    let mut disk = with(&[GOOD]);
    let old = there(&mut disk).remove(0);
    assert!(old.starts_with("NyuOS.Pruefung_1.2.3.4_x64__"));
    assert_eq!(disk.read(&names::units(&format!("{old}\\programm.EXE"))).unwrap(), b"kein Programm, nur Text. ".repeat(8000));
    assert_eq!(disk.names().len(), 9, "{:?}", disk.names());
    assert_eq!(disk.read(&names::units(&format!("{old}\\{PROGRAMS}"))).unwrap(), "Programm.exe\tPrüfung\n".as_bytes());
    assert_eq!(put(&mut disk, GOOD), Err(Refusal::Present));
    // Die neue Fassung braucht erst ihre Laufzeit.
    assert_eq!(put(&mut disk, NEWER), Err(Refusal::Needs("NyuOS.Rahmen".into())));
    assert_eq!(there(&mut disk), [&*old]);
    let frame = put(&mut disk, FRAME).unwrap();
    let new = put(&mut disk, NEWER).unwrap();
    assert!(new.contains("_1.3.0.0_") && there(&mut disk) == [&*new, &*frame] && !disk.names().iter().any(|name| name.starts_with(&*old)));
    assert_eq!(put(&mut disk, GOOD), Err(Refusal::Newer(Version([1, 3, 0, 0]))));
    assert_eq!(remove(&mut disk, &frame), Err(Refusal::NeededBy(new.clone())));
    assert_eq!(remove(&mut disk, &old), Err(Refusal::Absent));
    remove(&mut disk, &new.to_uppercase()).unwrap();
    remove(&mut disk, &frame).unwrap();
    assert!(disk.all.is_empty(), "{:?}", disk.names());
    assert_eq!(remove(&mut disk, r"..\Windows"), Err(Refusal::Absent));
}
#[test]
fn in_the_start_menu() {
    let good = crate::Package::open(&mut Memory(GOOD.to_vec()), &roots(), NOW).unwrap().manifest;
    let test = |change: &dyn Fn(&mut crate::Application)| {
        let mut new = good.clone();
        change(&mut new.applications[0]);
        programs(&new)
    };
    assert_eq!(test(&|one| one.title = "Zwei\nZeilen\tund mehr ".into()), "Programm.exe\tZwei Zeilen und mehr\n");
    assert_eq!(test(&|one| one.title = "ms-resource:Titel".into()), "Programm.exe\t\n");
    assert_eq!(test(&|one| one.is_hidden = true), "");
    assert_eq!(test(&|one| one.is_classic = false), "");
}
/// By these names programs in packages start in the console.
#[test]
fn names_in_the_console() {
    let mut disk = with(&[GOOD]);
    let before = disk.all.clone();
    let own = put(&mut disk, NAMED).unwrap();
    let target = |disk: &mut Disk, name: &str| disk.read(&names::units(&format!("{ALIASES}\\{name}"))).map(|text| String::from_utf8(text).unwrap());
    for name in ["nyuseven.exe", "CMD.exe"] {
        assert_eq!(target(&mut disk, name), Ok(format!("{own}\\Programm.exe")));
    }
    // Another package wants one of them too, and one more. It only gets what is free.
    let good = there(&mut disk).into_iter().find(|name| name.contains("Pruefung")).unwrap();
    let manifest = disk.all.get_mut(&format!("{good}\\{MANIFEST}").to_lowercase()).unwrap().1.as_mut().unwrap();
    let more = "<Extensions><ExecutionAlias Alias=\"nyuSeven.exe\"/><ExecutionAlias Alias=\"frei.exe\"/><ExecutionAlias Alias=\"..\\x.exe\"/></Extensions></Application>";
    *manifest = String::from_utf8(manifest.clone()).unwrap().replace("</Application>", more).into_bytes();
    clean(&mut disk).unwrap();
    assert_eq!([target(&mut disk, "nyuseven.exe"), target(&mut disk, "frei.exe")], [Ok(format!("{own}\\Programm.exe")), Ok(format!("{good}\\Programm.exe"))]);
    assert_eq!(disk.list(&names::units(ALIASES)).unwrap().len(), 3);
    // Left behind by the version before, cut short, and from nobody
    for (name, text) in [("nyuseven.exe", own.replace("1.2.3.4", "1.0.0.0") + "\\Alt.exe"), ("cmd.exe", own[..9].into()), ("fremd.exe", "Weg_1.0.0.0_x64__0\\a.exe".into())] {
        disk.all.insert(format!("{ALIASES}\\{name}").to_lowercase(), (format!("{ALIASES}\\{name}"), Some(text.into_bytes())));
    }
    clean(&mut disk).unwrap();
    assert_eq!([target(&mut disk, "nyuseven.exe"), target(&mut disk, "cmd.exe")], [Ok(format!("{own}\\Programm.exe")), Ok(format!("{own}\\Programm.exe"))]);
    assert_eq!(target(&mut disk, "fremd.exe"), Err(2));
    remove(&mut disk, &own).unwrap();
    assert_eq!(target(&mut disk, "nyuseven.exe"), Ok(format!("{good}\\Programm.exe")));
    remove(&mut disk, &good).unwrap();
    assert!(disk.all.is_empty() && !before.is_empty(), "{:?}", disk.names());
}
#[test]
fn from_a_bundle() {
    let mut disk = with(&[MANY]);
    assert!(there(&mut disk)[0].contains("_x64_"));
}
/// Nach einem Ausfall an jeder Stelle ist alles wie vorher oder ganz fertig, nie etwas dazwischen.
#[test]
fn power_cut() {
    type Work = fn(&mut Disk) -> Result<(), Refusal>;
    let cases: [(&[&[u8]], Work); 6] = [
        (&[GOOD], |disk| put(disk, NAMED).map(drop)),
        (&[GOOD, NAMED], |disk| {
            let full = there(disk).into_iter().find(|name| name.contains("Names")).unwrap();
            remove(disk, &full)
        }),
        (&[], |disk| put(disk, GOOD).map(drop)),
        (&[FRAME], |disk| put(disk, LONG).map(drop)),
        (&[GOOD, FRAME], |disk| put(disk, NEWER).map(drop)),
        (&[FRAME, NEWER], |disk| {
            let full = there(disk).into_iter().find(|name| name.contains("Pruefung")).unwrap();
            remove(disk, &full)
        }),
    ];
    for (at, (first, work)) in cases.into_iter().enumerate() {
        let before = with(first);
        let mut after = before.clone();
        work(&mut after).unwrap();
        assert!(before.all != after.all);
        let (mut old, mut new) = (0, 0);
        for steps in 0.. {
            let mut disk = Disk { left: Some(steps), ..before.clone() };
            let done = work(&mut disk);
            let is_finished = disk.left != Some(0);
            // Schon vor dem Aufräumen gilt nur, was ganz da ist.
            disk.left = None;
            let early = there(&mut disk);
            let found = state(&mut disk);
            assert_eq!(early, there(&mut disk), "Fall {at}, Schritt {steps}");
            if found == after.all { new += 1 } else { old += 1 }
            assert!(found == after.all || found == before.all, "Fall {at}, Schritt {steps}: {:?}", disk.names());
            assert!(done.is_err() || found == after.all, "Fall {at}, Schritt {steps}");
            if is_finished {
                break;
            }
        }
        assert!(old > 0 && new > 0, "Fall {at}: {old} {new}");
    }
}
/// Ein Programm der alten Fassung läuft noch. Die neue gilt trotzdem, der Rest verschwindet später.
#[test]
fn still_in_use() {
    let mut disk = with(&[GOOD, FRAME]);
    disk.busy = Some("_1.2.3.4_x64__".to_string() + &crate::name::publisher_id(&installed(&mut disk).unwrap()[0].identity.publisher) + r"\programm.exe");
    let new = put(&mut disk, NEWER).unwrap();
    assert!(there(&mut disk).contains(&new) && there(&mut disk).len() == 2);
    let left = disk.names().iter().filter(|name| name.contains("1.2.3.4")).count();
    assert_eq!(left, 2, "{:?}", disk.names());
    disk.busy = None;
    clean(&mut disk).unwrap();
    assert!(disk.names().iter().all(|name| !name.contains("1.2.3.4")));
}
fn see(disk: &mut Disk, bytes: &[u8]) -> Result<Preview, Refusal> {
    look_at(disk, &mut Memory(bytes.to_vec()), System { roots: &roots(), now: NOW, version: VERSION, is_revoked: &mut |_| false })
}
#[test]
fn looked_at() {
    let mut disk = Disk::default();
    let found = see(&mut disk, GOOD).unwrap();
    assert_eq!((&*found.title, found.version, &*found.company, &*found.issuer, &*found.rights), ("Prüfung", Version([1, 2, 3, 4]), "NyuOS, Pruefung", "NyuOS, Pruefung", "a"));
    assert!(found.size > 200_000 && found.pictures.len() == 2 && found.pictures.iter().all(|one| one.len() == 500) && disk.all.is_empty());
    assert_eq!(see(&mut disk, FRAME).unwrap().rights, "t");
    assert_eq!(see(&mut disk, NEWER).err(), Some(Refusal::Needs("NyuOS.Rahmen".into())));
    // Es zählt nur genau das Paket, das zu sehen war, auch wenn das andere genauso heißt.
    let mut put = |bytes: &[u8], seal| install(&mut disk, &mut Memory(bytes.to_vec()), Some(seal), System { roots: &roots(), now: NOW, version: VERSION, is_revoked: &mut |_| false });
    assert_eq!(put(LONG, found.seal), Err(Refusal::Swapped));
    assert_eq!(put(MANY, found.seal), Err(Refusal::Swapped));
    put(GOOD, found.seal).unwrap();
    assert_eq!(see(&mut disk, GOOD).err(), Some(Refusal::Present));
    let (mut empty, seal) = (Disk::default(), see(&mut Disk::default(), MANY).unwrap().seal);
    install(&mut empty, &mut Memory(MANY.to_vec()), Some(seal), System { roots: &roots(), now: NOW, version: VERSION, is_revoked: &mut |_| false }).unwrap();
}
#[test]
fn what_it_may() {
    let mut one = crate::Package::open(&mut Memory(GOOD.to_vec()), &roots(), NOW).unwrap().manifest;
    one.capabilities.clear();
    assert_eq!(rights(&one), (String::new(), Vec::new()));
    for (name, kind) in [("internetClientServer", CapabilityKind::Usual), ("location", CapabilityKind::Device), ("internetClient", CapabilityKind::Usual), ("webcam", CapabilityKind::Device), ("neuartig", CapabilityKind::Custom)] {
        one.capabilities.push(Capability { name: name.into(), kind });
    }
    assert_eq!(rights(&one), ("koi".into(), vec!["neuartig".to_string()]));
}
#[test]
fn refused() {
    let mut disk = Disk::default();
    assert_eq!(put(&mut disk, PLAIN), Err(Refusal::Package(Fault::Unsigned)));
    let mut changed = GOOD.to_vec();
    changed[100] ^= 1;
    assert!(matches!(put(&mut disk, &changed), Err(Refusal::Package(_))));
    let revoked = install(&mut disk, &mut Memory(GOOD.to_vec()), None, System { roots: &roots(), now: NOW, version: VERSION, is_revoked: &mut |_| true });
    assert_eq!(revoked, Err(Refusal::Revoked));
    let ancient = install(&mut disk, &mut Memory(GOOD.to_vec()), None, System { roots: &roots(), now: NOW, version: Version([6, 1, 7601, 0]), is_revoked: &mut |_| false });
    assert_eq!(ancient, Err(Refusal::Target));
    assert!(disk.all.is_empty());

    let good = Package::open(&mut Memory(GOOD.to_vec()), &roots(), NOW).unwrap().manifest;
    let test = |change: &dyn Fn(&mut Manifest)| {
        let mut new = good.clone();
        change(&mut new);
        check(&new, VERSION, &[])
    };
    assert_eq!(test(&|_| {}), Ok(()));
    assert_eq!(test(&|new| new.is_resource = true), Err(Refusal::Part));
    assert_eq!(test(&|new| new.identity.architecture = Architecture::Arm64), Err(Refusal::Architecture));
    assert_eq!(test(&|new| new.targets = vec![Target { name: "Windows.Xbox".into(), least: Version::default(), tested: Version::default() }]), Err(Refusal::Target));
    let restricted = |name: &str| Capability { name: name.into(), kind: CapabilityKind::Restricted };
    assert_eq!(test(&|new| new.capabilities.push(restricted("broadFileSystemAccess"))), Ok(()));
    assert_eq!(test(&|new| new.capabilities = vec![restricted("broadFileSystemAccess")]), Err(Refusal::Capability("broadFileSystemAccess".into())));
}
/// Ein fremder Herausgeber mit demselben Namen löst nichts ab, und für eine Laufzeit zählt er nicht.
#[test]
fn other_publisher() {
    let open = |bytes: &[u8]| Package::open(&mut Memory(bytes.to_vec()), &roots(), NOW).unwrap().manifest;
    let (good, newer, mut frame) = (open(GOOD), open(NEWER), open(FRAME));
    let mut stranger = newer.clone();
    stranger.identity.publisher = "CN=Fremd".into();
    assert!(is_same_line(&good, &newer) && !is_same_line(&good, &stranger));
    assert_eq!(check(&newer, VERSION, &[frame.clone()]), Ok(()));
    frame.identity.publisher = "CN=Fremd".into();
    assert_eq!(check(&newer, VERSION, &[frame]), Err(Refusal::Needs("NyuOS.Rahmen".into())));
}
