// SPDX-License-Identifier: GPL-2.0-or-later
use crate::{names::*, work::*, zip::{Source, Target, Writer}, Path};
use std::{cmp::Ordering, collections::BTreeMap};

/// Zwei Datenträger im Speicher. Ab der Änderung `fails_at` geht nichts mehr, wie bei einem abgezogenen Laufwerk, oder nur
/// diese eine nicht.
#[derive(Clone, Default)]
struct Memory {
    /// `None` = Ordner
    all: BTreeMap<String, Option<Vec<u8>>>,
    bin: BTreeMap<String, (String, Vec<(String, Option<Vec<u8>>)>)>,
    changes: u32,
    fails_at: Option<u32>,
    gone: bool,
    /// So viele Bytes passen noch auf D.
    room: Option<usize>,
    no_bin: bool,
    renewed: Vec<String>,
    /// All archives need this.
    password: Option<String>,
}
impl Memory {
    fn new(all: &[(&str, Option<&str>)]) -> Self {
        let mut disk = Memory::default();
        for (path, data) in all {
            disk.all.insert((*path).into(), data.map(|data| data.as_bytes().to_vec()));
        }
        disk
    }
    fn change(&mut self) -> Result<(), u32> {
        self.changes += 1;
        match self.fails_at {
            Some(at) if self.changes == at || self.gone && self.changes > at => Err(1117), // ERROR_IO_DEVICE
            _ => Ok(()),
        }
    }
    fn below(&self, path: &str) -> Vec<String> {
        let start = format!("{path}\\");
        self.all.keys().filter(|key| *key == path || key.starts_with(&start)).cloned().collect()
    }
    fn take(&mut self, path: &str) -> Vec<(String, Option<Vec<u8>>)> {
        self.below(path).into_iter().map(|key| (key[path.len()..].to_owned(), self.all.remove(&key).unwrap())).collect()
    }
    fn free(&self, path: &str) -> Result<(), u32> {
        let folder = path.rsplit_once('\\').unwrap().0;
        if self.all.contains_key(path) {
            Err(EXISTS)
        } else if folder.len() > 2 && self.all.get(folder) != Some(&None) {
            Err(3)
        } else {
            Ok(())
        }
    }
    /// Jeder Inhalt, wo auch immer er liegt
    fn contents(&self) -> Vec<Vec<u8>> {
        let bin = self.bin.values().flat_map(|one| one.1.iter().filter_map(|part| part.1.clone()));
        self.all.values().flatten().cloned().chain(bin).collect()
    }
}
impl Disk for Memory {
    fn renew(&mut self, path: &[u16]) {
        self.renewed.push(text(path));
    }
    fn info(&mut self, path: &[u16]) -> Result<Info, u32> {
        let path = text(path);
        let data = match self.all.get(&path) {
            Some(data) => data,
            None => &self.bin.get(&path).ok_or(NOT_FOUND)?.1[0].1,
        };
        Ok(Info { folder: data.is_none(), link: false, size: data.as_ref().map_or(0, Vec::len) as u64, written: 1 })
    }
    fn list(&mut self, path: &[u16]) -> Result<Vec<(Path, Info)>, u32> {
        let start = format!("{}\\", text(path));
        let names: Vec<String> = self.all.keys().filter_map(|key| key.strip_prefix(&start)).filter(|rest| !rest.contains('\\')).map(String::from).collect();
        names.into_iter().map(|name| Ok((units(&name), self.info(&units(&format!("{start}{name}")))?))).collect()
    }
    fn make_folder(&mut self, path: &[u16]) -> Result<(), u32> {
        let path = text(path);
        self.free(&path)?;
        self.change()?;
        self.all.insert(path, None);
        Ok(())
    }
    fn copy(&mut self, from: &[u16], to: &[u16], go: &mut dyn FnMut(u64) -> bool) -> Result<(), u32> {
        let (from, to) = (text(from), text(to));
        self.free(&to)?;
        let data = self.all.get(&from).cloned().flatten().ok_or(NOT_FOUND)?;
        for bytes in 0..=data.len() {
            if !go(bytes as u64) {
                return Err(STOPPED);
            }
        }
        if to.starts_with('D') {
            if let Some(room) = &mut self.room {
                *room = room.checked_sub(data.len()).ok_or(112u32)?;
            }
        }
        self.change()?;
        self.all.insert(to, Some(data));
        Ok(())
    }
    fn rename(&mut self, from: &[u16], to: &[u16]) -> Result<(), u32> {
        let (from, to) = (text(from), text(to));
        if from[..1] != to[..1] {
            return Err(OTHER_DISK);
        }
        if !self.all.contains_key(&from) {
            return Err(NOT_FOUND);
        }
        if !from.eq_ignore_ascii_case(&to) {
            self.free(&to)?;
        }
        self.change()?;
        for (rest, data) in self.take(&from) {
            self.all.insert(to.clone() + &rest, data);
        }
        Ok(())
    }
    fn remove(&mut self, path: &[u16], folder: bool) -> Result<(), u32> {
        let path = text(path);
        if self.below(&path).len() > 1 {
            return Err(145);
        }
        if self.all.get(&path).ok_or(NOT_FOUND)?.is_none() != folder {
            return Err(5);
        }
        self.change()?;
        self.all.remove(&path);
        Ok(())
    }
    fn throw(&mut self, path: &[u16]) -> Result<Thrown, u32> {
        if self.no_bin {
            return Err(NO_BIN);
        }
        let from = text(path);
        if !self.all.contains_key(&from) {
            return Err(NOT_FOUND);
        }
        self.change()?;
        let now = format!("Korb\\{}", self.changes);
        let all = self.take(&from);
        self.bin.insert(now.clone(), (from, all));
        Ok(Thrown { now: units(&now), from: path.to_vec() })
    }
    fn restore(&mut self, thrown: &Thrown, to: &[u16]) -> Result<(), u32> {
        let (now, to) = (text(&thrown.now), text(to));
        self.free(&to)?;
        self.change()?;
        for (rest, data) in self.bin.remove(&now).ok_or(NOT_FOUND)?.1 {
            self.all.insert(to.clone() + &rest, data);
        }
        Ok(())
    }
    fn pack(&mut self, all: &[Packed], to: &[u16], _: bool, _: Option<&Lock>, go: Go) -> Result<Vec<(Path, u32)>, u32> {
        self.change()?;
        let mut file = Bytes(Vec::new());
        let mut writer = Writer::new(&mut file);
        for one in all {
            if !go(&one.path, &Progress::default()) {
                self.all.insert(text(to), Some(b"halb".to_vec()));
                return Err(STOPPED);
            }
            let mut data = self.all[&text(&one.path)].clone();
            let folder = data.is_none();
            let mut read = |part: &mut Vec<u8>| { part.extend(data.take().unwrap_or_default()); Ok(()) };
            writer.add(&one.name, 0x5d98_7080, if folder { None } else { Some(&mut read) }).unwrap();
        }
        writer.finish().unwrap();
        self.all.insert(text(to), Some(file.0));
        Ok(Vec::new())
    }
    fn unpack(&mut self, from: &[u16], to: &[u16], password: Option<&[u8]>, go: Go) -> Result<Vec<(Path, u32)>, u32> {
        if let Some(right) = &self.password {
            if password != Some(right.as_bytes()) {
                // Like an archive where it only shows after the first file
                self.change()?;
                self.all.insert(format!(r"{}\halb.txt", text(to)), Some(Vec::new()));
                return Err(if password.is_some() { WRONG } else { LOCKED });
            }
        }
        let mut file = Bytes(self.all[&text(from)].clone().unwrap());
        for item in crate::zip::list(&mut file).map_err(|_| 1392u32)? {
            let path = join(to, &item.name);
            if !go(&path, &Progress::default()) {
                return Err(STOPPED);
            }
            let mut data = Vec::new();
            if !item.folder {
                crate::zip::unpack(&mut file, &item, &mut |part| { data.extend(part); Ok(()) }).unwrap();
            }
            self.change()?;
            self.all.insert(text(&path), (!item.folder).then_some(data));
        }
        Ok(Vec::new())
    }
}
struct Bytes(Vec<u8>);
impl Source for Bytes {
    fn size(&self) -> u64 {
        self.0.len() as u64
    }
    fn read(&mut self, at: u64, target: &mut [u8]) -> Result<(), u32> {
        target.copy_from_slice(&self.0[at as usize..][..target.len()]);
        Ok(())
    }
}
impl Target for Bytes {
    fn write(&mut self, at: u64, data: &[u8]) -> Result<(), u32> {
        let end = at as usize + data.len();
        self.0.resize(self.0.len().max(end), 0);
        self.0[at as usize..end].copy_from_slice(data);
        Ok(())
    }
}
/// Antwortet immer gleich und bricht auf Wunsch nach so vielen Meldungen ab.
struct Always {
    choice: Choice,
    left: Option<u32>,
    asked: u32,
    last: Progress,
}
impl Always {
    fn new(choice: Choice) -> Self {
        Always { choice, left: None, asked: 0, last: Progress::default() }
    }
}
impl Control for Always {
    fn go(&mut self, _now: &[u16], progress: &Progress) -> bool {
        assert!(progress.bytes <= progress.all_bytes, "{progress:?}");
        self.last = *progress;
        match &mut self.left {
            Some(0) => false,
            Some(left) => {
                *left -= 1;
                true
            }
            None => true,
        }
    }
    fn ask(&mut self, _clash: &Clash) -> Choice {
        self.asked += 1;
        self.choice
    }
}
fn paths(all: &[&str]) -> Vec<Path> {
    all.iter().map(|path| units(path)).collect()
}
fn start() -> Memory {
    Memory::new(&[(r"C:\a", None), (r"C:\a\eins.txt", Some("eins")), (r"C:\a\tief", None), (r"C:\a\tief\zwei.txt", Some("zwei!")), (r"C:\a\leer", None),
        (r"C:\drei.txt", Some("drei!!")), (r"C:\ziel", None), (r"C:\ziel\drei.txt", Some("alt")), (r"D:\ziel", None), (r"D:\ziel\drei.txt", Some("alt D")),
        (r"D:\ziel\a", None), (r"D:\ziel\a\eins.txt", Some("alt eins")), (r"D:\ziel\a\bleibt.txt", Some("bleibt"))])
}
fn get<'a>(disk: &'a Memory, path: &str) -> Option<&'a str> {
    disk.all.get(path)?.as_ref().map(|data| std::str::from_utf8(data).unwrap())
}

#[test]
fn copying() {
    let task = |to: &str| Task::Copy { from: paths(&[r"C:\a", r"C:\drei.txt"]), to: units(to) };
    let mut disk = start();
    let mut control = Always::new(Choice::Replace);
    let out = run(&mut disk, &mut control, &task(r"D:\ziel"));
    assert!(out.failed.is_empty() && !out.stopped && control.asked == 2);
    assert_eq!(control.last.all_bytes, 15);
    assert_eq!(control.last.all_files, 6);
    assert_eq!((get(&disk, r"D:\ziel\a\eins.txt"), get(&disk, r"D:\ziel\a\bleibt.txt"), get(&disk, r"D:\ziel\a\tief\zwei.txt")), (Some("eins"), Some("bleibt"), Some("zwei!")));
    assert!(get(&disk, r"C:\a\eins.txt") == Some("eins") && disk.bin.len() == 2);
    assert_eq!(out.made, paths(&[r"D:\ziel\a", r"D:\ziel\drei.txt"]));
    let back = run(&mut disk, &mut Always::new(Choice::Stop), &Task::Undo(out.steps));
    assert!(back.failed.is_empty());
    assert_eq!(disk.all, start().all);

    // Beide behalten, überspringen, abbrechen
    let mut disk = start();
    run(&mut disk, &mut Always::new(Choice::Both), &task(r"D:\ziel"));
    assert!(get(&disk, r"D:\ziel\drei (2).txt") == Some("drei!!") && get(&disk, r"D:\ziel\drei.txt") == Some("alt D"));
    let mut disk = start();
    run(&mut disk, &mut Always::new(Choice::Skip), &task(r"C:\ziel"));
    assert_eq!(get(&disk, r"C:\ziel\drei.txt"), Some("alt"));
    let mut disk = start();
    assert!(run(&mut disk, &mut Always::new(Choice::Stop), &task(r"D:\ziel")).stopped);

    // In denselben Ordner, zweimal
    let mut disk = start();
    for _ in 0..2 {
        run(&mut disk, &mut Always::new(Choice::Stop), &task(r"C:\"));
    }
    assert!(get(&disk, r"C:\drei - Kopie.txt").is_some() && get(&disk, r"C:\drei - Kopie (2).txt").is_some() && get(&disk, r"C:\a - Kopie\tief\zwei.txt").is_some());
    // In sich selbst
    let out = run(&mut disk, &mut Always::new(Choice::Stop), &Task::Copy { from: paths(&[r"C:\a"]), to: units(r"C:\A\tief") });
    assert_eq!(out.failed, [(units(r"C:\a"), INTO_ITSELF)]);
}
#[test]
fn moving() {
    let task = |to: &str| Task::Move { from: paths(&[r"C:\a", r"C:\drei.txt"]), to: units(to) };
    for target in [r"C:\ziel", r"D:\ziel"] {
        let mut disk = start();
        let out = run(&mut disk, &mut Always::new(Choice::Replace), &task(target));
        assert!(out.failed.is_empty(), "{:?}", out.failed);
        assert!(disk.below(r"C:\a").is_empty() && get(&disk, r"C:\drei.txt").is_none());
        assert!(get(&disk, &format!(r"{target}\a\eins.txt")) == Some("eins") && disk.all.get(&format!(r"{target}\a\leer")) == Some(&None));
        let back = run(&mut disk, &mut Always::new(Choice::Stop), &Task::Undo(out.steps));
        assert!(back.failed.is_empty(), "{target}: {:?}", back.failed);
        assert_eq!(disk.all, start().all, "{target}");
    }
    // Bleibt etwas zurück, bleibt auch sein Ordner.
    let mut disk = start();
    run(&mut disk, &mut Always::new(Choice::Skip), &task(r"D:\ziel"));
    assert!(get(&disk, r"C:\a\eins.txt") == Some("eins") && get(&disk, r"D:\ziel\a\eins.txt") == Some("alt eins") && !disk.all.contains_key(r"C:\a\tief"));
    // Dorthin, wo es schon ist
    let mut disk = start();
    assert!(run(&mut disk, &mut Always::new(Choice::Stop), &task(r"C:\")).steps.is_empty());
    assert_eq!(disk.all, start().all);
}
/// Abbruch, ein einzelner Fehler und ein abgezogenes Laufwerk an jeder Stelle: Kein Inhalt geht verloren, und nichts Halbes bleibt.
#[test]
fn faults() {
    let tasks = [
        Task::Copy { from: paths(&[r"C:\a", r"C:\drei.txt"]), to: units(r"D:\ziel") }, Task::Move { from: paths(&[r"C:\a", r"C:\drei.txt"]), to: units(r"D:\ziel") },
        Task::Move { from: paths(&[r"C:\drei.txt", r"C:\a"]), to: units(r"C:\ziel") }, Task::Throw(paths(&[r"C:\a", r"C:\drei.txt"])),
    ];
    let before = start();
    for (number, task) in tasks.iter().enumerate() {
        for choice in [Choice::Replace, Choice::Both] {
            for at in 1..120 {
                for way in 0..3 {
                    let mut disk = Memory { fails_at: (way > 0).then_some(at), gone: way == 2, ..before.clone() };
                    let mut control = Always { left: (way == 0).then_some(at), ..Always::new(choice) };
                    let out = run(&mut disk, &mut control, task);
                    let left = disk.contents();
                    for data in before.all.values().flatten() {
                        assert!(left.contains(data), "Auftrag {number}, Art {way}, Stelle {at}: {:?} ist weg", String::from_utf8_lossy(data));
                    }
                    let partial = disk.all.keys().filter(|key| key.contains(PARTIAL)).count();
                    // Ist das Laufwerk weg, kann auch niemand mehr aufräumen.
                    assert!(way == 2 || partial <= usize::from(way == 1 && !out.failed.is_empty()) && (way == 1 || partial == 0), "{number} {way} {at}");
                    // Zurück geht alles, was wirklich geschehen ist.
                    (disk.fails_at, disk.gone) = (None, false);
                    let back = run(&mut disk, &mut Always::new(Choice::Stop), &Task::Undo(out.steps));
                    assert!(back.failed.is_empty(), "Auftrag {number}, Art {way}, Stelle {at}: {:?}", back.failed);
                    if way == 0 {
                        assert_eq!(disk.all, before.all, "Auftrag {number}, Stelle {at}");
                    }
                }
            }
        }
    }
}
#[test]
fn full_disk() {
    for room in 0..15 {
        let mut disk = Memory { room: Some(room), ..start() };
        let out = run(&mut disk, &mut Always::new(Choice::Replace), &Task::Move { from: paths(&[r"C:\a", r"C:\drei.txt"]), to: units(r"D:\ziel") });
        assert!(!out.failed.is_empty() && out.failed.iter().all(|one| one.1 == 112), "{room}: {:?}", out.failed);
        for (path, _) in &out.failed {
            assert!(get(&disk, &text(path)).is_some(), "{room}");
        }
        assert!(!disk.all.keys().any(|key| key.contains(PARTIAL)));
    }
}
#[test]
fn bin() {
    let mut disk = start();
    let out = run(&mut disk, &mut Always::new(Choice::Stop), &Task::Throw(paths(&[r"C:\a", r"C:\drei.txt", r"C:\fehlt"])));
    assert_eq!(out.failed, [(units(r"C:\fehlt"), NOT_FOUND)]);
    let thrown: Vec<Thrown> = out.steps.iter().map(|step| if let Step::Thrown(one) = step { one.clone() } else { panic!() }).collect();
    disk.all.insert(r"C:\drei.txt".into(), Some(b"neu".to_vec()));
    let out = run(&mut disk, &mut Always::new(Choice::Both), &Task::Restore(thrown));
    assert!(out.failed.is_empty() && get(&disk, r"C:\drei (2).txt") == Some("drei!!") && get(&disk, r"C:\a\eins.txt") == Some("eins") && disk.bin.is_empty());
    // Ohne Papierkorb verschwindet nichts von allein.
    let mut disk = Memory { no_bin: true, ..start() };
    assert_eq!(run(&mut disk, &mut Always::new(Choice::Stop), &Task::Throw(paths(&[r"C:\a"]))).failed, [(units(r"C:\a"), NO_BIN)]);
    let out = run(&mut disk, &mut Always::new(Choice::Stop), &Task::Delete(paths(&[r"C:\a"])));
    assert!(out.failed.is_empty() && disk.below(r"C:\a").is_empty());
}
/// Hat jemand an der Kopie gearbeitet, nimmt Rückgängig sie nicht weg.
#[test]
fn undo_is_careful() {
    let mut disk = start();
    let out = run(&mut disk, &mut Always::new(Choice::Stop), &Task::Copy { from: paths(&[r"C:\a"]), to: units(r"C:\ziel") });
    disk.all.insert(r"C:\ziel\a\eins.txt".into(), Some(b"viel mehr Arbeit".to_vec()));
    disk.all.insert(r"C:\ziel\a\neu.txt".into(), Some(b"neu".to_vec()));
    let back = run(&mut disk, &mut Always::new(Choice::Stop), &Task::Undo(out.steps));
    assert_eq!(back.failed, [(units(r"C:\ziel\a\eins.txt"), CHANGED)]);
    assert!(get(&disk, r"C:\ziel\a\eins.txt") == Some("viel mehr Arbeit") && get(&disk, r"C:\ziel\a\neu.txt").is_some() && get(&disk, r"C:\ziel\a\tief\zwei.txt").is_none());
    // Umbenennen, auch nur die Schreibweise
    let out = run(&mut disk, &mut Always::new(Choice::Stop), &Task::Rename(vec![(units(r"C:\drei.txt"), units(r"C:\Drei.TXT"))]));
    assert!(out.failed.is_empty() && get(&disk, r"C:\Drei.TXT").is_some());
    assert!(run(&mut disk, &mut Always::new(Choice::Stop), &Task::Undo(out.steps)).failed.is_empty() && get(&disk, r"C:\drei.txt").is_some());
}
#[test]
fn naming() {
    let mut all = paths(&["Bild 10", "bild 2", "Ärger", "Zug", "_neu", "Bild 1", "123", "Anton", "Bild 02", "äpfel", "straße", "strasse 2", "4"]);
    all.sort_by(|a, b| order(a, b));
    let all: Vec<String> = all.iter().map(|name| text(name)).collect();
    assert_eq!(all, ["_neu", "4", "123", "Anton", "äpfel", "Ärger", "Bild 1", "Bild 02", "bild 2", "Bild 10", "straße", "strasse 2", "Zug"]);
    // Jede Reihenfolge muss in sich stimmen, sonst bricht das Sortieren ab.
    let mut seed = 1u32;
    let mut random = |below: u32| { seed = seed.wrapping_mul(0x41c6_4e6d).wrapping_add(12345); (seed >> 16) % below };
    let words: Vec<Path> = (0..60).map(|_| (0..random(5)).map(|_| units("a0 1Ä2_")[random(7) as usize]).collect()).collect();
    for a in &words { for b in &words {
        assert_eq!(order(a, b), order(b, a).reverse());
        for c in &words {
            assert!(order(a, b) == Ordering::Greater || order(b, c) == Ordering::Greater || order(a, c) != Ordering::Greater, "{} {} {}", text(a), text(b), text(c));
        }
    } }
    for (bytes, wanted) in [(0, "0 Bytes"), (1, "1 Byte"), (999, "999 Bytes"), (1000, "0,97 KB"), (1024, "1,00 KB"), (1536, "1,50 KB"), (20_000, "19,5 KB"), (5 << 20, "5,00 MB"),
        (300 << 30, "300 GB"), (u64::MAX, "15,9 EB")] {
        assert_eq!(size(bytes), wanted);
    }
    assert_eq!([number(0), number(999), number(1000), number(1_234_567)], ["0", "999", "1.000", "1.234.567"]);
    assert_eq!((text(&parent(&units(r"C:\a\b")).unwrap()), text(&parent(&units(r"C:\a")).unwrap()), parent(&units(r"C:\"))), (r"C:\a".into(), r"C:\".into(), None));
    assert_eq!((text(&parent(&units(r"\\nas\Fotos")).unwrap()), parent(&units(r"\\nas"))), (r"\\nas".into(), None));
    assert_eq!((text(name(&units(r"C:\a\b.c"))), text(name(&units(r"C:\")))), ("b.c".into(), r"C:\".into()));
    assert!(inside(&units(r"C:\Ab"), &units(r"c:\aB\x")) && !inside(&units(r"C:\ab"), &units(r"C:\abc")) && inside(&units(r"C:\"), &units(r"C:\x")));
    for good in ["a", ".git", "a.b.c", "COM10", "Konto", "nul_", "ü ß"] {
        assert!(check(good).is_ok(), "{good}");
    }
    for bad in ["", "..", " ", "a/b", "a:b", "a?", "a.", "a ", "nul", "Con.txt", "com1.x", "LPT9", "a\tb"] {
        assert!(check(bad).is_err(), "{bad}");
    }
    let long: Path = units(&("x".repeat(250) + ".jpeg"));
    let free = free(&long, false, true, |_| false).unwrap();
    assert!(free.len() == 255 && text(&free).ends_with(" - Kopie.jpeg"));
    assert_eq!(leftovers(&paths(&["~nyu-kopie-12", "~nyu-kopie-", "~nyu-kopie-1x", "a"])).len(), 1);
}
#[test]
fn spots_on_the_desktop() {
    use crate::spots::*;
    let area = [0, 0, 1024, 720];
    // Ohne Wunsch von oben nach unten, dann die nächste Spalte
    let mut all: Vec<Spot> = Vec::new();
    for _ in 0..8 {
        all.push(place(area, None, &all));
    }
    assert_eq!(all[..2], [(14, 14), (14, 120)]);
    assert_eq!((all[5], all[6]), ((14, 544), (118, 14)));
    // Einrasten, frei liegen, am Rand bleiben, Belegtem ausweichen
    assert_eq!(place(area, Some((120, 230)), &[]), (118, 226));
    assert_eq!(place(area, Some((300, 300)), &[]), (300, 300));
    assert_eq!(place(area, Some((5000, -40)), &[]), (928, 14));
    assert_eq!(place(area, Some((20, 20)), &all), (222, 14));
    // Was schon liegt, rührt sich beim nächsten Mal nicht.
    for spot in (0..1100).step_by(7).flat_map(|x| (0..800).step_by(11).map(move |y| (x, y))) {
        let first = place(area, Some(spot), &[]);
        assert_eq!(place(area, Some(first), &[]), first);
        assert!(first.0 >= 0 && first.1 >= 0 && first.0 + CELL.0 <= 1024 && first.1 + CELL.1 <= 720);
    }
    // Voll und winzig
    let tiny = [0, 0, 50, 50];
    assert_eq!(place(tiny, None, &[(14, 14)]), (14, 14));
    // Pfeile: runter, hoch, rechts in die nächste Spalte, am Ende bleibt es stehen.
    assert_eq!([next(&all, 0, (0, 1)), next(&all, 1, (0, -1)), next(&all, 0, (1, 0)), next(&all, 5, (0, 1)), next(&all, 0, (-1, 0))], [1, 0, 6, 5, 0]);
    assert_eq!(unpack(pack(2, (1234, 777))), (2, (1234, 777)));
}
#[test]
fn links() {
    use crate::link::*;
    let wide = |text: &str| -> Vec<u8> { units(text).iter().flat_map(|unit| unit.to_le_bytes()).collect() };
    let string = |text: &str| -> Vec<u8> { (text.encode_utf16().count() as u16).to_le_bytes().into_iter().chain(wide(text)).collect() };
    let head = |flags: u32, icon: i32| -> Vec<u8> {
        let mut head = vec![0u8; 0x4c];
        head[0] = 0x4c;
        head[4..20].copy_from_slice(&[1, 0x14, 2, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46]);
        head[20..24].copy_from_slice(&flags.to_le_bytes());
        head[0x38..0x3c].copy_from_slice(&icon.to_le_bytes());
        head
    };
    let me = units(r"C:\Benutzer\Mia\Desktop\Spiel.lnk");
    // Kennungen, Pfad mit einem Byte je Zeichen, alle Texte
    let mut full = head(0x80 | 0x7f, -3);
    full.extend([3, 0, 9, 9, 9]);
    let base = b"C:\\Programme\\Spiel.exe\0\0";
    let numbers = [0x1c + base.len() as u32, 0x1c, 1, 0, 0x1c, 0, 0x1c + base.len() as u32 - 1];
    full.extend(numbers.iter().flat_map(|number| number.to_le_bytes()));
    full.extend(base);
    for part in ["Ein Spiel", r"..\..\egal.exe", r"C:\Programme", "-los \"a b\"", r"%SystemRoot%\bild.dll"] {
        full.extend(string(part));
    }
    let found = read(&full, &me).unwrap();
    assert_eq!((text(&found.target), text(&found.arguments), text(&found.folder)), (r"C:\Programme\Spiel.exe".into(), "-los \"a b\"".into(), r"C:\Programme".into()));
    assert_eq!(found.icon, Some((units(r"%SystemRoot%\bild.dll"), -3)));
    // Nur ein Pfad ab der Verknüpfung, und einer mit Umgebungsvariable
    let mut near = head(0x88, 0);
    near.extend(string(r"..\Bilder\.\a.png"));
    assert_eq!(text(&read(&near, &me).unwrap().target), r"C:\Benutzer\Mia\Bilder\a.png");
    let mut block = head(0x280, 0);
    block.extend(0x314u32.to_le_bytes().into_iter().chain(0xa000_0001u32.to_le_bytes()));
    block.extend(vec![0; 260]);
    block.extend(wide(r"%windir%\x.exe"));
    block.resize(0x4c + 0x314, 0);
    assert_eq!(text(&read(&block, &me).unwrap().target), r"%windir%\x.exe");
    // Abgeschnitten oder verdreht darf es alles sein, nur nicht abstürzen.
    assert!(read(&head(0x80, 0), &me).is_none() && read(&[], &me).is_none());
    for whole in [&full, &near, &block] {
        (0..whole.len()).for_each(|end| drop(read(&whole[..end], &me)));
        for at in 0..whole.len() {
            for value in [0, 1, 0x7f, 0xff] {
                let mut broken = whole.clone();
                broken[at] = value;
                drop(read(&broken, &me));
            }
        }
    }
    // Geschrieben und wieder gelesen kommt dasselbe heraus, auch mit einer Umgebungsvariable und mit Umlauten.
    let property = |number, kind, value: Vec<u8>| Property { set: [7; 16], number, kind, value };
    let mut link = Link { target: units(r"C:\Programme\Größe.exe"), arguments: units("-a \"b c\""), folder: units(r"%windir%"), icon: Some((units("x.dll"), -4)),
        description: units("Ein Text"), keys: 0x641, show: 3, admin: true, properties: vec![property(5, TEXT, wide("Test.App")), property(9, 11, vec![255, 255]),
            Property { set: [8; 16], number: 26, kind: 72, value: vec![3; 16] }, property(6, 19, vec![1, 2, 3, 4]), property(7, TEXT, vec![])] };
    for target in [r"C:\Programme\Größe.exe", r"%windir%\x.exe"] {
        link.target = units(target);
        let data = write(&link, &units(&target.replace("%windir%", r"C:\Windows")), false).unwrap();
        let mut back = read(&data, &me).unwrap();
        // In der Datei stehen die Eigenschaften nach Satz geordnet.
        back.properties.sort_by_key(|one| (one.set, one.number));
        link.properties.sort_by_key(|one| (one.set, one.number));
        assert_eq!(back, link);
        for at in 0..data.len() {
            for value in [0, 1, 0x7f, 0xff] {
                let mut broken = data.clone();
                broken[at] = value;
                drop(read(&broken, &me));
            }
            drop(read(&data[..at], &me));
        }
    }
    // Ohne alles sieht die Datei aus wie die von Windows, 80 Bytes. Zu lang für den Block mit der Variable lehnen wir ab.
    let empty = write(&Link { show: 1, ..Link::default() }, &[], false).unwrap();
    assert!(empty.len() == 80 && empty[20..24] == [0x80, 0, 0, 0] && empty[0x3c] == 1 && read(&empty, &me).is_none() && read_any(&empty, &me).is_some());
    assert!(write(&Link { target: units(&"%a%".repeat(100)), ..Link::default() }, &units(r"C:\a"), false).is_none());
    assert!(is_link(&units("a.LNK")) && !is_link(&units("lnk")) && !is_link(&units("a.lnk.txt")));
}

/// Hört nach so vielen Schritten auf.
struct Until(u32);
impl Control for Until {
    fn go(&mut self, _: &[u16], _: &Progress) -> bool {
        self.0 = self.0.saturating_sub(1);
        self.0 > 0
    }
    fn ask(&mut self, _: &Clash) -> Choice {
        Choice::Skip
    }
}
#[test]
fn archives() {
    let start = Memory::new(&[(r"C:\a", None), (r"C:\a\b", None), (r"C:\a\b\eins.txt", Some("eins")), (r"C:\a\leer", None), (r"C:\zwei.txt", Some("zwei"))]);
    let pack = Task::Pack { from: vec![units(r"C:\a"), units(r"C:\zwei.txt")], to: units(r"C:\a.zip"), lock: None };
    let mut disk = start.clone();
    let packed = run(&mut disk, &mut Until(u32::MAX), &pack);
    assert!(packed.failed.is_empty() && packed.made == [units(r"C:\a.zip")], "{packed:?}");
    // Den Ordner „a“ gibt es schon, also bekommt der neue eine Nummer.
    let full = disk.clone();
    let unpacked = run(&mut disk, &mut Until(u32::MAX), &Task::Unpack(units(r"C:\a.zip")));
    let new = text(&unpacked.made[0]);
    assert!(unpacked.failed.is_empty() && new != r"C:\a", "{unpacked:?}");
    for (path, data) in [("", None), (r"\a\b\eins.txt", Some(b"eins".to_vec())), (r"\a\leer", None), (r"\zwei.txt", Some(b"zwei".to_vec()))] {
        assert_eq!(disk.all.get(&format!("{new}{path}")), Some(&data), "{path}");
    }
    // Rückgängig nimmt beides ganz zurück.
    for steps in [unpacked.steps, packed.steps] {
        assert!(run(&mut disk, &mut Until(u32::MAX), &Task::Undo(steps)).failed.is_empty());
    }
    assert_eq!(disk.all, start.all);
    // Abgebrochen oder eine Änderung geht nicht: Es bleibt nie etwas Halbes liegen.
    for (before, task) in [(&start, pack), (&full, Task::Unpack(units(r"C:\a.zip")))] {
        for steps in 1..12 {
            let mut disk = before.clone();
            let outcome = run(&mut disk, &mut Until(steps), &task);
            assert!(!outcome.made.is_empty() || disk.all == before.all, "{steps}: {:?}", disk.all.keys());
        }
        for at in 1..9 {
            let mut disk = Memory { fails_at: Some(before.changes + at), ..before.clone() };
            let outcome = run(&mut disk, &mut Until(u32::MAX), &task);
            assert!(!outcome.made.is_empty() || disk.all == before.all && !outcome.failed.is_empty(), "{at}: {:?}", disk.all.keys());
        }
    }
}
#[test]
fn archives_with_password() {
    /// Tries these one after the other, then gives up.
    struct Tries(Vec<&'static str>, Vec<u32>);
    impl Control for Tries {
        fn go(&mut self, _: &[u16], _: &Progress) -> bool {
            true
        }
        fn ask(&mut self, _: &Clash) -> Choice {
            Choice::Skip
        }
        fn password(&mut self, _: &[u16], error: u32) -> Result<krypto::Secret, u32> {
            self.1.push(error);
            if self.0.is_empty() { Err(STOPPED) } else { Ok(krypto::Secret::new(self.0.remove(0).as_bytes())) }
        }
    }
    let mut disk = Memory::new(&[(r"C:\zwei.txt", Some("zwei"))]);
    run(&mut disk, &mut Until(u32::MAX), &Task::Pack { from: vec![units(r"C:\zwei.txt")], to: units(r"C:\a.zip"), lock: None });
    disk.password = Some("Seestern7".into());
    let (before, task) = (disk.clone(), Task::Unpack(units(r"C:\a.zip")));
    let mut tries = Tries(vec!["falsch", "Seestern7"], Vec::new());
    let good = run(&mut disk, &mut tries, &task);
    assert!(good.failed.is_empty() && !good.stopped && tries.1 == [LOCKED, WRONG] && get(&disk, r"C:\a\zwei.txt") == Some("zwei"), "{good:?}");
    assert_eq!(disk.all.len(), before.all.len() + 2);
    // Given up, or nobody there to ask: everything is as before.
    let mut disk = before.clone();
    let given_up = run(&mut disk, &mut Tries(vec!["falsch"], Vec::new()), &task);
    assert!(given_up.stopped && given_up.failed.is_empty() && disk.all == before.all);
    let alone = run(&mut disk, &mut Until(u32::MAX), &task);
    assert!(alone.failed == [(units(r"C:\a.zip"), LOCKED)] && disk.all == before.all);
}
#[test]
fn photos() {
    use crate::exif::taken;
    // Kleines TIFF: ein Verzeichnis mit Verweis auf das zweite, darin die Zeit
    let tiff = |big: bool, time: &[u8]| -> Vec<u8> {
        let word = |value: u16| if big { value.to_be_bytes() } else { value.to_le_bytes() };
        let long = |value: u32| if big { value.to_be_bytes() } else { value.to_le_bytes() };
        let mut all = if big { b"MM".to_vec() } else { b"II".to_vec() };
        all.extend(word(42));
        all.extend(long(8));
        for (next, tag, kind, count, value) in [(26u32, 0x8769u16, 4u16, 1u32, 26u32), (0, 0x9003, 2, 20, 44)] {
            all.extend(word(1));
            all.extend([word(tag), word(kind)].concat());
            all.extend([long(count), long(value)].concat());
            all.extend(long(next));
        }
        all.extend(time);
        all
    };
    let jpeg = |tiff: &[u8]| -> Vec<u8> {
        let mut all = vec![0xff, 0xd8, 0xff, 0xe0, 0, 4, 1, 2, 0xff, 0xe1];
        all.extend((tiff.len() as u16 + 8).to_be_bytes());
        [&all[..], b"Exif\0\0", tiff, &[0xff, 0xda, 0, 2]].concat()
    };
    for big in [false, true] {
        let good = tiff(big, b"2026:12:24 18:05:09\0");
        assert_eq!(taken(&good), Some([2026, 12, 24, 18, 5, 9]));
        assert_eq!(taken(&jpeg(&good)), taken(&good));
        // Abgeschnitten oder verdreht: nie ein Absturz
        let whole = jpeg(&good);
        for end in 0..whole.len() - 5 {
            assert_eq!(taken(&whole[..end]), None);
        }
        for at in 0..whole.len() {
            for value in [0, 1, 0x7f, 0x80, 0xff] {
                let mut bad = whole.clone();
                bad[at] = value;
                taken(&bad);
            }
        }
    }
    for bad in [&b"0000:00:00 00:00:00\0"[..], b"2026:13:24 18:05:09\0", b"    :  :     :  :  \0"] {
        assert_eq!(taken(&tiff(false, bad)), None);
    }
}
#[test]
fn groups() {
    use crate::group::*;
    // Donnerstag, 24.12.2026 ist Tag 155585.
    let now = (155_585, 2026, 12);
    assert_eq!(now.0 % 7, 3);
    let day = |back: u64, year, month| age(Some((now.0 - back, year, month)), now);
    assert_eq!([day(0, 2026, 12), day(1, 2026, 12), day(3, 2026, 12), day(4, 2026, 12), day(30, 2026, 11), day(400, 2025, 11)], [0, 1, 1, 2, 3, 4]);
    assert_eq!((age(None, now), age(Some((now.0 + 9, 2027, 1)), now)), (5, 0));
    assert_eq!([0, 1, 16 << 10, (16 << 10) + 1, 5 << 30].map(size), [0, 1, 1, 2, 6]);
    assert_eq!(["7zip", "Äpfel", "haus", "Ida", "zeit", "_x", "ßa", ""].map(|name| letter(&units(name))), [0, 1, 1, 2, 3, 4, 4, 4]);
}
impl crate::relocate::Exact for Memory {
    fn same(&mut self, a: &[u16], b: &[u16], go: &mut dyn FnMut(u64) -> bool) -> Result<bool, u32> {
        let [a, b] = [a, b].map(|path| self.all.get(&text(path)).cloned().flatten());
        let (a, b) = (a.ok_or(NOT_FOUND)?, b.ok_or(NOT_FOUND)?);
        for bytes in 0..=a.len() {
            if !go(bytes as u64) {
                return Err(STOPPED);
            }
        }
        Ok(a == b)
    }
}
/// Ein eigener Ordner zieht um. An jeder Stelle darf es abbrechen oder schiefgehen: Verloren geht nie etwas, und ohne Erfolg ist es wie vorher.
#[test]
fn moves_a_place() {
    use crate::relocate::relocate;
    let start = Memory::new(&[(r"C:\alt", None), (r"C:\alt\a.txt", Some("aaa")), (r"C:\alt\b", None), (r"C:\alt\b\c.txt", Some("cc")), (r"C:\alt\b\leer", None),
        (r"C:\alt\da.txt", Some("gleich")), (r"C:\alt\zwei.txt", Some("meins")), (r"D:\neu", None), (r"D:\neu\b", None), (r"D:\neu\da.txt", Some("gleich")),
        (r"D:\neu\fremd.txt", Some("fremd")), (r"D:\neu\zwei.txt", Some("deins"))]);
    let paths = |disk: &Memory, start: &str| disk.all.keys().filter(|key| key.starts_with(start)).cloned().collect::<Vec<_>>();
    let go = |disk: &mut Memory, control: &mut dyn Control, switched: &mut u32| relocate(disk, control, &units(r"C:\alt"), &units(r"D:\neu"), &mut || {
        *switched += 1;
        Ok(())
    });
    let (mut disk, mut switched) = (start.clone(), 0);
    assert_eq!((go(&mut disk, &mut Until(u32::MAX), &mut switched), switched), (Ok(vec![]), 1));
    assert_eq!(paths(&disk, "C:"), Vec::<String>::new());
    assert_eq!(paths(&disk, "D:"), [r"D:\neu", r"D:\neu\a.txt", r"D:\neu\b", r"D:\neu\b\c.txt", r"D:\neu\b\leer", r"D:\neu\da.txt", r"D:\neu\fremd.txt", r"D:\neu\zwei (2).txt",
        r"D:\neu\zwei.txt"]);
    assert_eq!(disk.all[r"D:\neu\zwei (2).txt"].as_deref(), Some(&b"meins"[..]));
    let mut wanted = start.contents();
    wanted.sort();
    wanted.dedup();
    let whole = |disk: &Memory| {
        let there = disk.contents();
        wanted.iter().all(|one| there.contains(one))
    };
    let mut stopped = 0;
    for steps in 1..300 {
        let (mut disk, mut switched) = (start.clone(), 0);
        let done = go(&mut disk, &mut Until(steps), &mut switched);
        assert!(whole(&disk) && done.is_ok() == (switched == 1), "{steps}");
        // Nach dem Umschalten hält ein Nein nichts mehr auf.
        assert!(if done.is_ok() { paths(&disk, "C:").is_empty() } else { disk.all == start.all }, "{steps}: {:?}", disk.all);
        stopped += u32::from(done.is_err());
    }
    assert!((20..290).contains(&stopped), "{stopped}");
    for (gone, at) in [false, true].into_iter().flat_map(|gone| (1..30).map(move |at| (gone, at))) {
        let (mut disk, mut switched) = (Memory { fails_at: Some(at), gone, ..start.clone() }, 0);
        let done = go(&mut disk, &mut Until(u32::MAX), &mut switched);
        assert!(whole(&disk) && done.is_ok() == (switched == 1), "{gone} {at}");
        // Solange der alte Ort gilt, fehlt dort nichts.
        assert!(done.is_ok() || paths(&disk, "C:") == paths(&start, "C:"), "{gone} {at}");
        assert!(gone || done.is_ok() || disk.all == start.all, "{at}");
        // Was nicht wegging, wird genannt.
        let left: Vec<Path> = paths(&disk, "C:").iter().filter(|path| disk.all[*path].is_some()).map(|path| units(path)).collect();
        assert!(done.is_err() || done.unwrap().len() == left.len(), "{gone} {at}");
        // Ein zweiter Versuch räumt auf und macht keine doppelt.
        disk.fails_at = None;
        if switched == 0 {
            disk.gone = false;
            assert_eq!(go(&mut disk, &mut Until(u32::MAX), &mut switched), Ok(vec![]), "{gone} {at}");
            assert!(whole(&disk) && paths(&disk, "D:").iter().filter(|path| !path.contains(PARTIAL)).count() == 9, "{gone} {at}: {:?}", paths(&disk, "D:"));
        }
    }
    // Zu wenig Platz, der neue Ort gilt nicht, ineinander
    let mut disk = Memory { room: Some(6), ..start.clone() };
    assert_eq!(go(&mut disk, &mut Until(u32::MAX), &mut 0).unwrap_err().error, 112);
    assert_eq!(disk.all, start.all);
    let mut disk = start.clone();
    assert_eq!(relocate(&mut disk, &mut Until(u32::MAX), &units(r"C:\alt"), &units(r"D:\neu"), &mut || Err(5)).unwrap_err().error, 5);
    assert_eq!(disk.all, start.all);
    for (from, to) in [(r"C:\alt", r"C:\alt\b"), (r"C:\alt\b", r"C:\alt"), (r"C:\alt", r"C:\ALT")] {
        assert_eq!(relocate(&mut disk, &mut Until(u32::MAX), &units(from), &units(to), &mut || panic!()).unwrap_err().error, INTO_ITSELF);
    }
}

#[test]
fn where_it_lies() {
    let homes: Vec<(Path, String)> = [(r"C:\", "NyuOS (C:)"), (r"C:\Benutzer\Nutzer", "Nutzer"), (r"C:\Benutzer\Nutzer\Dokumente", "Dokumente"), (r"D:\", "Daten (D:)")]
        .iter().map(|&(path, name)| (units(path), String::from(name))).collect();
    let origin = |path: &str| crate::names::origin(&units(path), &homes);
    assert_eq!(origin(r"C:\Benutzer\Nutzer\Dokumente"), "Dokumente");
    assert_eq!(origin(r"c:\benutzer\nutzer\dokumente\Büro\Mai"), "Dokumente › Büro › Mai");
    // Derselbe Anfang ist noch nicht derselbe Ordner.
    assert_eq!(origin(r"C:\Benutzer\Nutzer\Dokumente alt"), "Nutzer › Dokumente alt");
    assert_eq!(origin(r"D:\"), "Daten (D:)");
    assert_eq!(origin(r"D:\Fotos"), "Daten (D:) › Fotos");
    assert_eq!(origin(r"E:\Fotos"), r"E:\Fotos");
}
#[test]
fn follows_when_moved() {
    let moved = |path: &str, from: &str, to: &str| text(&crate::names::relocated(&units(path), &units(from), &units(to)));
    assert_eq!(moved(r"C:\a\b.txt", r"C:\a\b.txt", r"C:\a\neu.txt"), r"C:\a\neu.txt");
    assert_eq!(moved(r"C:\A\b\c.txt", r"C:\a", r"C:\d\a"), r"C:\d\a\b\c.txt");
    assert_eq!(moved(r"C:\ab\c.txt", r"C:\a", r"C:\d"), r"C:\ab\c.txt");
}

#[test]
fn tags() {
    use crate::tags::{cleaned, searched, title, Query, Tags};
    let mut tags = Tags::default();
    let first = tags.all.len();
    let found = |tags: &Tags, query: &str| -> Vec<String> { tags.matching(&Query::read(query).unwrap()).iter().map(|path| text(path)).collect() };
    tags.give(r"C:\Nutzer\Rechnung Router.pdf", "rechnung");
    tags.give(r"C:\Nutzer\Rechnung Router.pdf", "Zuhause");
    tags.give(r"c:\nutzer\RECHNUNG router.pdf", "Rechnung"); // dieselbe Datei
    tags.give(r"C:\Nutzer\Arbeit\Monitor.pdf", "Rechnung");
    tags.give(r"C:\Nutzer\Arbeit", "Sehr wichtig");
    tags.give(r"C:\Nutzer\Arbeitszimmer.png", "Zuhause");
    assert_eq!((tags.all.len(), tags.count("RECHNUNG")), (first + 1, 2));
    assert_eq!(tags.of(r"C:\Nutzer\rechnung router.pdf").iter().map(|tag| &*tag.name).collect::<Vec<_>>(), ["Rechnung", "Zuhause"]);
    assert_eq!(Tags::read(&tags.write()), Some(tags.clone()));
    assert_eq!(found(&tags, "#rechnung").len(), 2);
    assert_eq!(found(&tags, "#rechnung router"), [r"C:\Nutzer\Rechnung Router.pdf"]);
    assert_eq!(found(&tags, "#rechnung -#zuhause"), [r"C:\Nutzer\Arbeit\Monitor.pdf"]);
    assert_eq!(found(&tags, &searched("Sehr wichtig")), [r"C:\Nutzer\Arbeit"]);
    assert!(Query::read("router # -").is_none() && found(&tags, "#gibtesnicht").is_empty());
    // Der Ordner zieht um, sein Nachbar mit ähnlichem Namen bleibt.
    tags.moved(r"C:\Nutzer\Arbeit", r"D:\Älter\Arbeit");
    assert_eq!(found(&tags, "#rechnung monitor"), [r"D:\Älter\Arbeit\Monitor.pdf"]);
    assert!(tags.has(r"D:\Älter\Arbeit\", "sehr wichtig") && tags.has(r"C:\Nutzer\Arbeitszimmer.png", "Zuhause"));
    tags.copied(r"D:\Älter\Arbeit", r"C:\Kopie");
    assert_eq!(found(&tags, "#rechnung monitor"), [r"C:\Kopie\Monitor.pdf", r"D:\Älter\Arbeit\Monitor.pdf"]);
    tags.moved(r"C:\Kopie", r"C:\kopie");
    assert_eq!(found(&tags, "#sehr_wichtig"), [r"C:\kopie", r"D:\Älter\Arbeit"]);
    tags.gone(r"C:\Kopie");
    assert_eq!(tags.count("Rechnung"), 2);
    // Im Papierkorb bleibt der Tag dran, zählt und findet aber nicht mehr.
    tags.give(r"C:\Nutzer\weg.txt", "Rechnung");
    tags.moved(r"C:\Nutzer\weg.txt", r"C:\$Recycle.Bin\S-1\$R1.txt");
    assert_eq!((tags.count("Rechnung"), found(&tags, "#rechnung weg").len(), found(&tags, "#rechnung").len()), (2, 0, 2));
    tags.moved(r"C:\$Recycle.Bin\S-1\$R1.txt", r"C:\Nutzer\weg.txt");
    assert_eq!(found(&tags, "#rechnung weg").len(), 1);
    tags.gone(r"C:\Nutzer\weg.txt");
    assert_eq!(tags.spelled("#rechnung -#ARCHIV router c#x"), "#Rechnung -#Archiv router c#x");
    assert_eq!(title("#Sehr_wichtig -#Archiv router"), "Sehr wichtig ohne Archiv router");
    // Umbenennen auf einen vorhandenen Namen legt beide zusammen.
    tags.give(r"C:\Nutzer\Rechnung Router.pdf", "Rechnungen");
    tags.rename("Rechnungen", "Rechnung");
    assert_eq!(tags.of(r"C:\Nutzer\Rechnung Router.pdf").len(), 2);
    tags.rename("Rechnung", "Beleg");
    assert!(tags.count("Beleg") == 2 && tags.position("Rechnung").is_none());
    let both = [r"C:\Nutzer\Arbeitszimmer.png".to_string(), r"C:\Nutzer\Rechnung Router.pdf".to_string()];
    tags.switch(&both, "Beleg");
    assert!(both.iter().all(|path| tags.has(path, "Beleg")));
    tags.switch(&both, "Beleg");
    assert!(!both.iter().any(|path| tags.has(path, "Beleg")));
    tags.delete("Zuhause");
    assert!(tags.of(&both[0]).is_empty() && tags.position("Zuhause").is_none());
    assert_eq!(tags.suggested("wich").iter().map(|tag| &*tag.name).collect::<Vec<_>>(), ["Wichtig", "Sehr wichtig"]);
    assert_eq!((cleaned(" #\tNeu\n "), cleaned(" # ")), (Some("Neu".into()), None));
    assert!(Tags::read("irgendwas\nt\tA").is_none() && Tags::read("").is_none());
    assert!(Tags::read("NyuOS-Tags 1\nt\nf\t\nx\ty\nf\tC:\\a\tNeu").unwrap().has(r"C:\a", "neu"));
}
#[test]
fn fresh_from_template() {
    let make = |from: &str, to: &str| Task::Fresh { from: units(from), to: units(to) };
    // Ein ganzer Ordner unter neuem Namen, die Vorlage bleibt.
    let mut disk = start();
    let done = run(&mut disk, &mut Always::new(Choice::Skip), &make(r"C:\a", r"D:\Kunde 2026"));
    assert_eq!((done.failed.len(), done.made), (0, paths(&[r"D:\Kunde 2026"])));
    assert_eq!((get(&disk, r"D:\Kunde 2026\tief\zwei.txt"), get(&disk, r"C:\a\tief\zwei.txt")), (Some("zwei!"), Some("zwei!")));
    // Alles darin ist ab jetzt neu, die Vorlage behält ihr Datum.
    let files = disk.all.iter().filter(|(path, data)| path.starts_with(r"D:\Kunde 2026\") && data.is_some()).count();
    assert!(files > 1 && disk.renewed.len() == files && disk.renewed.iter().all(|path| path.starts_with(r"D:\Kunde 2026\")), "{:?}", disk.renewed);
    // Rückgängig nimmt alles wieder weg.
    run(&mut disk, &mut Always::new(Choice::Skip), &Task::Undo(done.steps));
    assert_eq!(disk.all, start().all);
    // Den Namen gibt es schon: Es fragt nicht und ersetzt nichts.
    let done = run(&mut disk, &mut Always::new(Choice::Replace), &make(r"C:\drei.txt", r"C:\ziel\drei.txt"));
    assert_eq!(done.made, paths(&[r"C:\ziel\drei (2).txt"]));
    assert_eq!((get(&disk, r"C:\ziel\drei.txt"), get(&disk, r"C:\ziel\drei (2).txt")), (Some("alt"), Some("drei!!")));
    // Nicht in sich selbst, und nicht, was es nicht gibt
    for (from, to) in [(r"C:\a", r"C:\a\neu"), (r"C:\a", r"C:\a\tief\neu"), (r"C:\fehlt", r"C:\neu")] {
        let before = disk.all.clone();
        assert_eq!(run(&mut disk, &mut Always::new(Choice::Skip), &make(from, to)).failed.len(), 1);
        assert_eq!(disk.all, before);
    }
}
