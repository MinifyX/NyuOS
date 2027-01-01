// SPDX-License-Identifier: GPL-2.0-or-later
//! Prüft das Schreiben an kleinen Abbildern im Speicher: gegen ein einfaches Modell, mit
//! Stromausfall nach jedem einzelnen Sektor und mit allen Rechten.
use super::*;
use crate::{println, security::{Descriptor, Sid, Token, LOW, MEDIUM}, selftest::Random};
use alloc::{collections::BTreeMap, format, string::{String, ToString}, sync::Arc};
use nt::{access::*, *};

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}
pub fn memory(image: &[u8]) -> Source {
    Source::Memory(Mutex::new((image.into(), usize::MAX)))
}
fn mount(image: &[u8]) -> Arc<Volume> {
    Arc::new(Volume::mount(memory(image), b'C').ok().expect("Abbild nicht lesbar"))
}
fn image(volume: &Volume) -> Vec<u8> {
    let Source::Memory(memory) = &volume.source else { panic!() };
    let image = memory.lock().0.clone();
    image
}
/// Ab jetzt kommen nur noch so viele Sektoren an.
fn limit(volume: &Volume, sectors: usize) {
    let Source::Memory(memory) = &volume.source else { panic!() };
    memory.lock().1 = sectors;
}
fn open(volume: &Arc<Volume>, path: &str, who: Option<&Token>, access: u32, disposition: u32, options: u32)
    -> Result<File, Status> {
    let request = Request { access, share: 7, disposition, options, attributes: 0, rights: None };
    volume.open(&wide(path), who, &request).map(|(file, _, _)| file)
}

/// Was `check` gefunden hat
#[derive(Default)]
struct Found {
    /// Pfad und Inhalt jeder Datei, Ordner mit `None`
    entries: BTreeMap<String, Option<Vec<u8>>>,
    /// Belegte Cluster, die zu keiner Datei gehören
    lost: usize,
    /// Dateien, die denselben Inhalt benutzen
    doubled: Vec<(String, String)>,
}

/// Liest alles und prüft dabei, dass jeder Cluster höchstens einmal benutzt wird.
fn check(volume: &Arc<Volume>) -> Found {
    let mut found = Found::default();
    let mut owner: Vec<Option<(String, u32)>> = vec![None; volume.end as usize];
    let mut waiting = vec![String::new()];
    let mut own = |found: &mut Found, path: &str, first: u32| -> u64 {
        let (mut at, mut count) = (Some(first).filter(|&first| first != 0), 0);
        while let Some(cluster) = at {
            if let Some((other, other_first)) = &owner[cluster as usize] {
                assert!(*other_first == first, "{path} und {other} teilen sich Cluster {cluster}");
                if count == 0 {
                    found.doubled.push((path.into(), other.clone()));
                }
            }
            owner[cluster as usize] = Some((path.into(), first));
            at = volume.next(cluster).unwrap_or_else(|_| panic!("{path}: Kette reißt bei {cluster} ab"));
            count += 1;
        }
        count
    };
    own(&mut found, "\\", volume.root);
    while let Some(path) = waiting.pop() {
        let folder = open(volume, if path.is_empty() { "\\" } else { &path }, None, FILE_READ_DATA, FILE_OPEN, 0)
            .unwrap_or_else(|error| panic!("{path}: {}", error.text()));
        let mut inside = Vec::new();
        folder.list(|name, entry| {
            inside.push((format!("{path}\\{}", String::from_utf16_lossy(name.text())), entry));
            false
        }).unwrap();
        for (path, entry) in inside {
            let clusters = own(&mut found, &path, entry.first());
            let content = if entry.directory() {
                waiting.push(path.clone());
                None
            } else {
                assert!(clusters * volume.cluster_bytes() >= entry.size().into(), "{path}: Inhalt fehlt");
                Some(open(volume, &path, None, FILE_READ_DATA, FILE_OPEN, 0).unwrap().load().unwrap())
            };
            let old = found.entries.insert(path.clone(), content);
            assert!(old.is_none() || !found.doubled.is_empty(), "{path} gibt es doppelt");
        }
    }
    found.lost = (2..volume.end).filter(|&cluster| owner[cluster as usize].is_none()
        && volume.entries(cluster / PER_SECTOR).unwrap()[(cluster % PER_SECTOR) as usize] & LAST != 0).count();
    // Beide Tabellen müssen gleich sein, das prüft nur der Aufrufer ohne Stromausfall.
    found
}

/// Die langen Namen lassen Ordner über einen Cluster hinauswachsen.
const PLACES: [&str; 12] = [r"\eins", r"\Ein ziemlich langer Name für eine Datei, damit der Platz im Ordner knapp wird.txt",
    r"\Noch so ein langer Name für eine andere Datei, damit der Ordner wirklich wachsen muss.txt",
    r"\A\zwei.dat", r"\A\Auch hier steht ein ziemlich langer Name, damit dieser Ordner einmal wachsen muss.txt",
    r"\A\Und noch ein weiterer langer Name, der in denselben Ordner geschrieben werden soll.txt",
    r"\A", r"\A\B", r"\A\B\vier.txt", r"\B", r"\B\fünf und sechs.html", r"\B\sieben"];

/// Schreibt hinter das Ende des Hauptverzeichnisses alte Einträge, wie andere Systeme sie
/// zurücklassen. Niemand darf sie je sehen.
fn with_leftovers(empty: &[u8]) -> Vec<u8> {
    let volume = mount(empty);
    let mut old = Entry { raw: [b'X'; ENTRY] };
    old.raw[11] = 0x20;
    old.set(5, 100);
    for index in 1..volume.cluster * PER_SECTOR / 8 {
        old.raw[7] = b'A' + index as u8;
        volume.store(volume.place(volume.root, index, None).unwrap(), &old.raw).unwrap();
    }
    image(&volume)
}

/// Eine zufällige Änderung an Modell und Datenträger. Liefert die betroffenen Pfade und `false`
/// nach einem Fehler, den nur ein Stromausfall erklärt.
fn change(volume: &Arc<Volume>, model: &mut BTreeMap<String, Option<Vec<u8>>>, random: &mut Random)
    -> (Vec<String>, bool) {
    let place = PLACES[random.below(PLACES.len())].to_string();
    let parent_exists = |path: &str, model: &BTreeMap<String, Option<Vec<u8>>>| {
        let parent = &path[..path.rfind('\\').unwrap()];
        parent.is_empty() || model.get(parent) == Some(&None)
    };
    let below = |path: &str, model: &BTreeMap<String, Option<Vec<u8>>>| {
        model.keys().any(|other| other.starts_with(&format!("{path}\\")))
    };
    let failed = |status: Status| status == Status::IO_DEVICE_ERROR;
    let access = FILE_READ_DATA | FILE_WRITE_DATA | DELETE;
    match random.below(10) {
        // Anlegen oder weiterschreiben
        0..=4 => {
            let result = open(volume, &place, None, access, FILE_OPEN_IF, FILE_NON_DIRECTORY_FILE);
            let file = match result {
                Ok(file) => file,
                Err(status) if failed(status) => return (vec![place], false),
                Err(Status::DISK_FULL) => return (vec![], true),
                Err(status) => {
                    let right = match model.get(&place) {
                        Some(None) => Status::FILE_IS_A_DIRECTORY,
                        _ => Status::OBJECT_PATH_NOT_FOUND,
                    };
                    assert!(status == right && (model.get(&place) == Some(&None) || !parent_exists(&place, model)),
                        "{place}: {}", status.text());
                    return (vec![], true);
                }
            };
            let content = model.entry(place.clone()).or_insert_with(|| Some(Vec::new())).as_mut().unwrap();
            for _ in 0..1 + random.below(3) {
                let (start, length) = (random.below(content.len() + 1500), random.below(2500));
                if random.below(4) == 0 {
                    match file.set_size(start as u64) {
                        Ok(()) => content.resize(start, 0),
                        Err(status) if failed(status) => return (vec![place], false),
                        Err(status) => assert!(status == Status::DISK_FULL),
                    }
                    continue;
                }
                let mark = random.below(255) as u8 + 1;
                match file.write(Start::At(start as u64), length as u64, |bytes| {
                    bytes.fill(mark);
                    Ok(())
                }) {
                    Ok(written) => {
                        assert!(written == (start as u64, length as u64));
                        if length > 0 {
                            content.resize(content.len().max(start + length), 0);
                            content[start..start + length].fill(mark);
                        }
                    }
                    Err(status) if failed(status) => return (vec![place], false),
                    Err(status) => assert!(status == Status::DISK_FULL),
                }
                assert!(file.size() as usize == content.len());
            }
            let worked = file.flush().is_ok();
            (vec![place], worked)
        }
        5 => {
            let result = open(volume, &place, None, FILE_READ_DATA, FILE_CREATE, FILE_DIRECTORY_FILE);
            match result {
                Ok(_) => {
                    assert!(!model.contains_key(&place) && parent_exists(&place, model));
                    model.insert(place, None);
                }
                Err(status) if failed(status) => return (vec![place], false),
                Err(Status::OBJECT_NAME_COLLISION) => assert!(model.contains_key(&place)),
                Err(Status::OBJECT_PATH_NOT_FOUND) => assert!(!parent_exists(&place, model)),
                Err(status) => assert!(status == Status::DISK_FULL, "{place}: {}", status.text()),
            }
            (vec![], true)
        }
        6 | 7 => {
            let Ok(file) = open(volume, &place, None, DELETE, FILE_OPEN, 0) else {
                assert!(!model.contains_key(&place));
                return (vec![], true);
            };
            match file.set_delete(true) {
                Ok(()) => {
                    assert!(!below(&place, model));
                    model.remove(&place);
                }
                Err(status) => assert!(status == Status::DIRECTORY_NOT_EMPTY && below(&place, model)),
            }
            assert!(file.is_deleted() != open(volume, &place, None, DELETE, FILE_OPEN, 0).is_ok());
            drop(file);
            let Source::Memory(memory) = &volume.source else { panic!() };
            let worked = memory.lock().1 > 0;
            (vec![place], worked)
        }
        _ => {
            let target = PLACES[random.below(PLACES.len())].to_string();
            let Ok(file) = open(volume, &place, None, DELETE, FILE_OPEN, 0) else { return (vec![], true) };
            let replace = random.below(2) == 0;
            let result = file.rename(&wide(&target), replace, None);
            let inside = target.starts_with(&format!("{place}\\"));
            match result {
                Ok(()) if target != place => {
                    assert!(!inside && parent_exists(&target, model));
                    assert!(!model.contains_key(&target) || replace && model[&target].is_some());
                    let moved: Vec<_> = model.keys().filter(|path| **path == place
                        || path.starts_with(&format!("{place}\\"))).cloned().collect();
                    for path in moved {
                        let content = model.remove(&path).unwrap();
                        model.insert(format!("{target}{}", &path[place.len()..]), content);
                    }
                }
                Ok(()) => {}
                Err(status) if failed(status) => return (vec![place, target], false),
                Err(Status::OBJECT_PATH_NOT_FOUND) => assert!(!parent_exists(&target, model)),
                Err(Status::INVALID_PARAMETER) => assert!(inside),
                Err(Status::OBJECT_NAME_COLLISION) => assert!(!replace && model.contains_key(&target)),
                Err(Status::ACCESS_DENIED) => assert!(replace && model.contains_key(&target)
                    && (model[&place].is_none() || model[&target].is_none())),
                Err(status) => assert!(status == Status::DISK_FULL, "{place} nach {target}: {}", status.text()),
            }
            (vec![place, target], true)
        }
    }
}

/// Dieselben zufälligen Änderungen an einem Modell und am Datenträger. Danach muss alles
/// gleich sein, auch nach neuem Einhängen, und kein Platz darf verloren gehen.
fn against_model(empty: &[u8], random: &mut Random) {
    let volume = mount(empty);
    let mut model = BTreeMap::new();
    for round in 0..400 {
        let (_, worked) = change(&volume, &mut model, random);
        assert!(worked);
        if round % 20 == 19 {
            for volume in [&volume, &mount(&image(&volume))] {
                let found = check(volume);
                assert!(found.lost == 0 && found.doubled.is_empty(), "{} Cluster verloren", found.lost);
                assert!(found.entries.keys().eq(model.keys()), "{:?} statt {:?}", found.entries.keys(), model.keys());
                for (path, content) in &model {
                    assert!(found.entries[path] == *content, "{path}: falscher Inhalt");
                }
            }
            let (_, free, _) = volume.space().unwrap();
            assert!(free == mount(&image(&volume)).space().unwrap().1, "Freier Platz falsch gezählt");
        }
    }
    let bytes = image(&volume);
    let size = u32_at(&bytes, 36) as usize * SECTOR;
    assert!(bytes[32 * SECTOR..][..size] == bytes[32 * SECTOR + size..][..size], "Dateitabellen verschieden");
}

/// Dieselbe Folge von Änderungen, aber nach immer mehr Sektoren fällt der Strom aus. Dateien,
/// die gerade nicht geändert wurden, müssen heil sein, und nichts darf doppelt vergeben sein.
fn power_failures(empty: &[u8], seed: u64) -> usize {
    for sectors in 0.. {
        let (volume, mut random) = (mount(empty), Random(seed));
        limit(&volume, sectors);
        let (mut model, mut touched) = (BTreeMap::new(), None);
        for _ in 0..40 {
            let before = model.clone();
            let (paths, worked) = change(&volume, &mut model, &mut random);
            if !worked {
                touched = Some((before, paths));
                break;
            }
        }
        let Source::Memory(memory) = &volume.source else { panic!() };
        if touched.is_none() && memory.lock().1 > 0 {
            return sectors; // Der Strom hat für alles gereicht.
        }
        let (before, paths) = touched.unwrap_or_else(|| (model.clone(), PLACES.map(String::from).into()));
        let after = mount(&image(&volume));
        let found = check(&after);
        // Not even in the middle of a rename: mounting finishes it.
        for (path, other) in &found.doubled {
            panic!("{path} und {other} teilen sich nach Sektor {sectors} einen Inhalt");
        }
        for (path, content) in &before {
            let changed = paths.iter().any(|p| path == p || path.starts_with(&format!("{p}\\")));
            assert!(changed || found.entries.get(path) == Some(content), "{path} beschädigt nach Sektor {sectors}");
        }
        for path in found.entries.keys().filter(|path| !before.contains_key(*path)) {
            let new = paths.iter().any(|p| path == p || path.starts_with(&format!("{p}\\")));
            assert!(new, "{path} taucht nach Sektor {sectors} aus dem Nichts auf");
        }
        // Es muss auch weitergehen, ohne dass es schlimmer wird.
        let file = open(&after, r"\danach", None, FILE_WRITE_DATA, FILE_CREATE, 0);
        if let Ok(file) = file {
            let _ = file.write(Start::End, 3000, |bytes| {
                bytes.fill(7);
                Ok(())
            });
            drop(file);
            check(&after);
        }
    }
    0
}

/// Ein Ordner wächst in Platz hinein, auf dem noch alte Daten liegen. Auch wenn dabei der
/// Strom ausfällt, dürfen sie nie als Dateien erscheinen.
fn growing(empty: &[u8]) {
    let volume = mount(empty);
    let file = open(&volume, r"\alt", None, FILE_WRITE_DATA | DELETE, FILE_CREATE, 0).unwrap();
    while file.write(Start::End, 512, |bytes| {
        bytes.fill(b'A');
        Ok(())
    }).is_ok() {}
    file.set_delete(true).unwrap();
    drop(file);
    // Acht Namen zu je zwei Einträgen füllen den ersten Cluster genau, ohne Endmarke.
    let names: Vec<_> = (0..9).map(|i| format!("\\datei{i}")).collect();
    for name in &names[..8] {
        open(&volume, name, None, FILE_WRITE_DATA, FILE_CREATE, 0).unwrap();
    }
    let old = image(&volume);
    for sectors in 0..30 {
        let volume = mount(&old);
        limit(&volume, sectors);
        let _ = open(&volume, &names[8], None, FILE_WRITE_DATA, FILE_CREATE, 0);
        for path in check(&mount(&image(&volume))).entries.keys() {
            assert!(names.contains(path), "{path} taucht nach Sektor {sectors} auf");
        }
    }
}

/// Wer mitten in einem Ordner weiterliest, bekommt dasselbe wie einer, der von vorn beginnt, auch mit langen Namen und Lücken.
fn resuming(empty: &[u8]) {
    let volume = mount(empty);
    for i in 0..60usize {
        let file = open(&volume, &format!("\\{}{i}", "n".repeat(1 + i * 37 % 250)), None, FILE_WRITE_DATA | DELETE, FILE_CREATE, 0).unwrap();
        file.set_delete(i % 5 == 0).unwrap();
    }
    let folder = open(&volume, "\\", None, FILE_READ_DATA, FILE_OPEN, 0).unwrap();
    let from = |from: u32| {
        let mut all = Vec::new();
        folder.list_from(from, |name, _, index| {
            all.push((index, name.text().to_vec()));
            false
        }).unwrap();
        all
    };
    let all = from(0);
    assert_eq!(all.len(), 48);
    for start in 0..all.last().unwrap().0 + 3 {
        assert!(from(start)[..] == all[all.partition_point(|one| one.0 < start)..], "ab {start}");
    }
}

/// Zwei Dateien wachsen und schrumpfen durcheinander, jede ist zweimal offen. Wo ihre Cluster liegen, merkt sich der Kernel für alle
/// gemeinsam: Was der eine kürzt, darf der andere nie an der alten Stelle lesen, dort liegt vielleicht schon die zweite Datei.
fn scattered(empty: &[u8], random: &mut Random) {
    let volume = mount(empty);
    let access = FILE_READ_DATA | FILE_WRITE_DATA;
    let files = [r"\eins", r"\zwei"].map(|path| [FILE_CREATE, FILE_OPEN].map(|how| open(&volume, path, None, access, how, 0).unwrap()));
    let mut wanted = [Vec::new(), Vec::new()];
    let mut next = 0u8;
    for _ in 0..400 {
        let which = random.below(2);
        let (file, model) = (&files[which][random.below(2)], &mut wanted[which]);
        if random.below(5) == 0 {
            let size = random.below(model.len() + 1);
            file.set_size(size as u64).unwrap();
            model.truncate(size);
        } else if model.len() < 20_000 {
            let count = 1 + random.below(1500);
            next = next.wrapping_add(1);
            file.write(Start::End, count as u64, |bytes| {
                bytes.fill(next);
                Ok(())
            }).unwrap();
            model.resize(model.len() + count, next);
        }
        for (files, model) in files.iter().zip(&wanted) {
            let start = random.below(model.len() + 1);
            let mut found = Vec::new();
            files[random.below(2)].read(start as u64, u64::MAX / 2, |bytes| {
                found.extend_from_slice(bytes);
                Ok(())
            }).unwrap();
            assert!(found == model[start..], "Anderer Inhalt ab {start}");
        }
    }
    drop(files);
    let found = check(&volume);
    assert!(found.lost == 0 && found.doubled.is_empty());
}

/// Stück für Stück kopieren: Die Dateitabelle wird nicht für jedes Stück beschrieben, der Vorrat ist am Ende wieder frei, und wer
/// vorausliest, sieht trotzdem sofort, was ein anderer ändert.
fn in_pieces(empty: &[u8]) {
    const PIECE: usize = 512;
    let volume = mount(empty);
    let (_, free, cluster) = volume.space().unwrap();
    let access = FILE_READ_DATA | FILE_WRITE_DATA;
    let written = |volume: &Volume| {
        let Source::Memory(memory) = &volume.source else { panic!() };
        usize::MAX - memory.lock().1
    };
    let file = open(&volume, r"\stücke", None, access, FILE_CREATE, 0).unwrap();
    let (before, count) = (written(&volume), (free / 2 * cluster) as usize);
    for piece in 0..count {
        file.write(Start::End, PIECE as u64, |bytes| {
            bytes.fill(piece as u8);
            Ok(())
        }).unwrap();
    }
    // Ohne Vorrat wären es vier Sektoren mehr für jeden Cluster.
    let tables = written(&volume) - before - count;
    assert!(tables < free as usize / 2 * 3, "{tables} Sektoren für die Dateitabelle bei {} Clustern", free / 2);
    let other = open(&volume, r"\stücke", None, access, FILE_OPEN, 0).unwrap();
    let mut at = 0;
    for piece in 0..count {
        // Der Nächste steht schon im Vorrat, wenn ihn jemand anders überschreibt.
        let changed = piece % 7 == 3;
        if changed {
            other.write(Start::At(at), PIECE as u64, |bytes| {
                bytes.fill(!piece as u8);
                Ok(())
            }).unwrap();
        }
        let wanted = if changed { !piece as u8 } else { piece as u8 };
        at += file.read(at, PIECE as u64, |bytes| {
            assert!(bytes.iter().all(|&byte| byte == wanted), "Stück {piece} ist veraltet");
            Ok(())
        }).unwrap();
    }
    assert!(at == (count * PIECE) as u64 && file.read(at, 1, |_| panic!()).unwrap() == 0);
    drop((file, other));
    assert!(volume.space().unwrap().1 == free - (count as u32).div_ceil(cluster), "Der Vorrat ist nicht wieder frei");
    let found = check(&volume);
    assert!(found.lost == 0 && found.doubled.is_empty());
}

const HOME: &str = r"\Benutzer\Nutzer";
fn set_up(volume: &Arc<Volume>) {
    // Dort liegen die Rechte.
    open(volume, r"\Windows", None, FILE_READ_DATA, FILE_OPEN_IF, FILE_DIRECTORY_FILE).unwrap();
    volume.set_up();
    volume.make_home("Nutzer", &Sid::first_user()).unwrap();
}

/// Name des Datenträgers: setzen, ändern, wegnehmen, und danach ist noch alles da.
fn label(empty: &[u8]) {
    let volume = mount(empty);
    let is = |name: &str| volume.label().unwrap() == name.encode_utf16().collect::<Vec<_>>();
    let set = |name: &str| volume.set_label(&name.encode_utf16().collect::<Vec<_>>());
    drop(open(&volume, r"\davor", None, FILE_WRITE_DATA, FILE_CREATE, 0).unwrap());
    assert!(is("NyuOS") && set("").is_ok() && is("NyuOS"));
    assert!(set("Daten 1").is_ok() && is("DATEN 1") && set("ELFZEICHEN1").is_ok() && is("ELFZEICHEN1"));
    for bad in ["zwölf", "zu langer Name", "a:b", "a\"b", "a\0"] {
        assert!(set(bad) == Err(Status::INVALID_PARAMETER) && is("ELFZEICHEN1"), "{bad}");
    }
    // Der Name ist keine Datei.
    assert!(open(&volume, r"\ELFZEICH.EN1", None, FILE_READ_DATA, FILE_OPEN, 0).is_err());
    drop(open(&volume, r"\danach", None, FILE_WRITE_DATA, FILE_CREATE, 0).unwrap());
    assert!(set("").is_ok() && is("NyuOS"));
    for name in [r"\davor", r"\danach"] {
        assert!(open(&volume, name, None, FILE_READ_DATA, FILE_OPEN, 0).is_ok(), "{name}");
    }
}

/// Rechte: Vererbung, eigene Listen, Umbenennen, neues Einhängen.
fn rights(empty: &[u8]) {
    let volume = mount(empty);
    let (user, admin) = (&Token::user(), &Token::admin());
    let other = &Token::of(Sid::new(5, &[21, 0, 0, 0, 1001]));
    let denied = Some(Status::ACCESS_DENIED);
    // Ohne geladene Rechte darf ein Programm nichts.
    assert!(open(&volume, r"\", Some(admin), FILE_READ_DATA, FILE_OPEN, 0).err() == denied);
    open(&volume, r"\Windows", None, FILE_READ_DATA, FILE_CREATE, FILE_DIRECTORY_FILE).unwrap();
    drop(open(&volume, r"\Windows\kern.dll", None, FILE_READ_DATA, FILE_CREATE, 0).unwrap());
    set_up(&volume);

    let try_open = |path: &str, who: &Token, access| open(&volume, path, Some(who), access, FILE_OPEN, 0).err();
    let make = |path: &str, who: &Token, options| open(&volume, path, Some(who), FILE_WRITE_DATA, FILE_CREATE,
        options).err();
    for access in [FILE_WRITE_DATA, FILE_APPEND_DATA, DELETE, WRITE_DAC, WRITE_OWNER, FILE_WRITE_ATTRIBUTES, GENERIC_ALL] {
        assert!(try_open(r"\Windows\kern.dll", user, access) == denied, "{access:x}");
        assert!(try_open(r"\Windows\kern.dll", admin, access).is_none(), "{access:x}");
    }
    assert!(try_open(r"\WINDOWS\KERN~1.DLL", user, FILE_WRITE_DATA) == denied);
    assert!(try_open(r"\Windows\kern.dll", user, GENERIC_READ | GENERIC_EXECUTE).is_none());
    assert!(try_open(r"\Windows", admin, DELETE) == denied, "Ordner mit den Rechten");
    for path in [r"\neu", r"\Windows\neu.dll", r"\Benutzer\neu"] {
        assert!(make(path, user, 0) == denied && make(path, user, FILE_DIRECTORY_FILE) == denied, "{path}");
    }
    // In `ProgramData` legt jeder etwas an, und nur er selbst ändert es wieder. Schlüssel liest dort kein anderer.
    let (shared, keys) = (r"\ProgramData\Firma", r"\ProgramData\Microsoft\Crypto\Keys");
    assert!(make(shared, user, FILE_DIRECTORY_FILE).is_none() && make(r"\ProgramData\Firma\Lizenz", user, 0).is_none());
    assert!(try_open(r"\ProgramData\Firma\Lizenz", other, FILE_READ_DATA).is_none() && try_open(r"\ProgramData\Firma\Lizenz", user, GENERIC_ALL).is_none());
    assert_eq!([FILE_WRITE_DATA, DELETE, WRITE_DAC].map(|access| try_open(r"\ProgramData\Firma\Lizenz", other, access)), [denied; 3]);
    // Darunter gilt dasselbe für jeden neu, auch für Verschobenes, und noch nach dem Neustart.
    assert!(make(r"\ProgramData\Firma\fremd", other, 0).is_none() && make(r"\Benutzer\Nutzer\bringt", user, 0).is_none());
    open(&volume, r"\Benutzer\Nutzer\bringt", Some(user), DELETE, FILE_OPEN, 0).unwrap().rename(&wide(r"\ProgramData\gebracht"), false, Some(user)).unwrap();
    let again = mount(&image(&volume));
    again.set_up();
    for volume in [&volume, &again] {
        let try_open = |path: &str, who: &Token| open(volume, path, Some(who), FILE_WRITE_DATA | DELETE, FILE_OPEN, 0).err();
        assert!(try_open(r"\ProgramData\Firma\fremd", other).is_none() && try_open(r"\ProgramData\gebracht", user).is_none());
        assert_eq!([(r"\ProgramData\Firma\fremd", user), (r"\ProgramData\gebracht", other)].map(|(path, who)| try_open(path, who)), [denied; 2]);
    }
    assert!(make(r"\ProgramData\Microsoft\neu", user, 0) == denied && make(&format!("{keys}\\eins"), user, 0).is_none());
    for path in [r"\ProgramData\Startmenü\neu", r"\ProgramData\Startmenü\Startup\neu", r"\ProgramData\Desktop\neu"] {
        assert!(make(path, user, 0) == denied && make(path, admin, 0).is_none() && try_open(path, user, FILE_READ_DATA).is_none(), "{path}");
    }
    for path in [r"\ProgramData", r"\ProgramData\Microsoft", r"\ProgramData\Startmenü", keys] {
        assert_eq!([DELETE, WRITE_DAC, WRITE_OWNER].map(|access| try_open(path, user, access)), [denied; 3], "{path}");
    }
    assert_eq!([FILE_READ_DATA, DELETE].map(|access| try_open(&format!("{keys}\\eins"), other, access)), [denied; 2]);
    let home = HOME;
    let file = |name: &str| format!("{home}\\{name}");
    assert!(make(&file("geheim"), user, 0).is_none() && try_open(&file("geheim"), user, GENERIC_ALL).is_none());
    assert!(try_open(&file("geheim"), other, FILE_READ_DATA) == denied && try_open(home, other, FILE_READ_DATA) == denied);
    assert!(make(&file("fremd"), other, 0) == denied);
    // Was im Ordner eines Benutzers fehlt, kommt beim nächsten Hochfahren dazu, und was schon da ist, bleibt.
    let own = file("Wallpaper");
    drop(open(&volume, &own, Some(user), DELETE, FILE_OPEN, FILE_DIRECTORY_FILE | FILE_DELETE_ON_CLOSE).unwrap());
    assert!(try_open(&own, user, FILE_READ_DATA).is_some());
    for _ in 0..2 {
        volume.make_home("Nutzer", &Sid::first_user()).unwrap();
        assert_eq!([make(&file(r"Wallpaper\fremd"), other, 0), try_open(&own, other, FILE_READ_DATA)], [denied; 2]);
        drop(open(&volume, &file(r"Wallpaper\Bild.png"), Some(user), FILE_WRITE_DATA, FILE_OPEN_IF, 0).unwrap());
    }

    // Eigene Liste: Nur lesen, auch für den Besitzer. Er darf es aber wieder ändern.
    let open_rights = |path: &str, who: &Token, access| open(&volume, path, Some(who), access, FILE_OPEN, 0);
    let only = |entries: &[(Sid, u32)]| security_bytes(&Descriptor::folder(Sid::first_user(), entries));
    let set = |path: &str, who: &Token, entries: &[(Sid, u32)]| {
        open_rights(path, who, WRITE_DAC)?.set_rights(4, only(entries), who)
    };
    assert!(make(&file("Ordner"), user, FILE_DIRECTORY_FILE).is_none() && make(&file(r"Ordner\a"), user, 0).is_none());
    set(&file("Ordner"), user, &[(Sid::everyone(), FILE_READ_EXECUTE)]).unwrap();
    assert!(try_open(&file(r"Ordner\a"), user, FILE_WRITE_DATA) == denied);
    assert!(try_open(&file(r"Ordner\a"), other, FILE_READ_DATA).is_none());
    assert!(make(&file(r"Ordner\b"), user, 0) == denied);
    assert!(set(&file("Ordner"), other, &[(Sid::everyone(), FILE_ALL)]).err() == denied);
    // Besitzer kann man nicht für andere eintragen.
    let foreign = security_bytes(&Descriptor::folder(Sid::system(), &[]));
    let handle = open_rights(&file("geheim"), user, WRITE_OWNER).unwrap();
    assert!(handle.set_rights(1, foreign, user) == Err(Status::INVALID_OWNER));
    drop(handle);

    // Die Rechte ziehen beim Umbenennen mit, und am alten Pfad bleibt nichts zurück.
    let handle = open_rights(&file("Ordner"), user, DELETE).unwrap();
    assert!(handle.rename(&wide(r"\Benutzer\weg"), false, Some(user)).err() == denied);
    handle.rename(&wide(&file("Neuer Name")), false, Some(user)).unwrap();
    drop(handle);
    assert!(try_open(&file(r"Neuer Name\a"), user, FILE_WRITE_DATA) == denied);
    assert!(make(&file("Ordner"), user, FILE_DIRECTORY_FILE).is_none() && make(&file(r"Ordner\b"), user, 0).is_none());
    assert!(try_open(&file(r"Ordner\b"), other, FILE_READ_DATA) == denied);

    // Schutzstufe: Wer tiefer steht, schreibt nur dort, wo es auch so ist. Was er anlegt, bleibt unten, auch nach dem Verschieben.
    let low = &Token::user();
    low.lower(LOW).unwrap();
    let level = |path: &str| open_rights(path, admin, READ_CONTROL).unwrap().rights().unwrap().level();
    let sink = |path: &str, flags| {
        let label = Descriptor::folder(Sid::first_user(), &[]).labelled(LOW, flags);
        open_rights(path, user, WRITE_OWNER)?.set_rights(LABEL_SECURITY_INFORMATION, security_bytes(&label), user)
    };
    assert!(make(&file("tief"), user, FILE_DIRECTORY_FILE).is_none() && make(&file("flach"), user, FILE_DIRECTORY_FILE).is_none());
    assert!(make(&file(r"tief\a"), low, 0) == denied && sink(&file("tief"), 3) == Ok(()) && sink(&file("flach"), 0) == Ok(()));
    for name in [r"tief\a", r"tief\b", r"flach\a", r"flach\b"] {
        assert!(make(&file(name), low, 0).is_none() && level(&file(name)) == LOW, "{name}");
    }
    assert!(make(&file(r"flach\mein"), user, 0).is_none() && level(&file(r"flach\mein")) == MEDIUM && try_open(&file(r"flach\mein"), low, FILE_WRITE_DATA) == denied);
    assert!(try_open(&file("geheim"), low, FILE_READ_DATA).is_none() && try_open(&file("geheim"), low, FILE_WRITE_DATA) == denied);
    assert!(make(&file(r"tief\Ordner"), low, FILE_DIRECTORY_FILE).is_none() && make(&file(r"tief\Ordner\a"), low, 0).is_none());
    for (old, new, wanted) in [(r"tief\a", "oben1", LOW), (r"flach\a", "oben2", LOW), (r"tief\Ordner", "oben3", LOW), (r"flach\mein", r"tief\mein", MEDIUM)] {
        open_rights(&file(old), user, DELETE).unwrap().rename(&wide(&file(new)), false, Some(user)).unwrap();
        assert!(level(&file(new)) == wanted, "{new}");
    }
    assert!(level(&file(r"oben3\a")) == LOW && try_open(&file(r"tief\mein"), low, FILE_WRITE_DATA) == denied);

    // An die Datei mit den Rechten kommt niemand heran.
    for name in [r"\Windows\Rechte.1", r"\Windows\RECHTE.2", r"\Windows\RECHTE~1.1"] {
        for access in [FILE_READ_DATA, FILE_WRITE_DATA, DELETE, FILE_READ_ATTRIBUTES] {
            let error = open(&volume, name, Some(admin), access, FILE_OPEN_IF, 0).err();
            assert!(error == denied || name.contains('~'), "{name} geöffnet");
        }
    }
    let handle = open_rights(r"\Windows\kern.dll", admin, DELETE).unwrap();
    assert!(handle.rename(&wide(r"\Windows\Rechte.1"), true, Some(admin)).err() == denied);
    drop(handle);

    // Nach neuem Einhängen gilt alles noch. Ist die neuere Fassung kaputt, gilt die ältere.
    let again = mount(&image(&volume));
    again.set_up();
    let locked = file(r"Neuer Name\a");
    assert!(open(&again, &file("oben1"), Some(low), FILE_WRITE_DATA, FILE_OPEN, 0).is_ok() && open(&again, &file("geheim"), Some(low), FILE_WRITE_DATA, FILE_OPEN, 0).err() == denied);
    assert!(open(&again, &locked, Some(user), FILE_WRITE_DATA, FILE_OPEN, 0).err() == denied);
    let generation = again.tree.lock().generation;
    set(&file("geheim"), user, &[]).unwrap();
    assert!(try_open(&file("geheim"), user, FILE_READ_DATA) == denied);
    let newer = format!(r"\Windows\Rechte.{}", if (generation + 1) % 2 == 0 { 1 } else { 2 });
    let store = open(&volume, &newer, None, FILE_WRITE_DATA, FILE_OPEN, 0).unwrap();
    // Das letzte Byte ist Teil einer Kennung, nur die Prüfsumme kann das bemerken.
    store.write(Start::At(u64::from(store.size()) - 1), 1, |bytes| {
        bytes[0] ^= 1;
        Ok(())
    }).unwrap();
    drop(store);
    let again = mount(&image(&volume));
    again.set_up();
    assert!(again.tree.lock().generation == generation, "Kaputte Fassung benutzt");
    assert!(open(&again, &locked, Some(user), FILE_WRITE_DATA, FILE_OPEN, 0).err() == denied);

    // Gelöscht und neu angelegt: Die alten Rechte gelten nicht mehr.
    let handle = open_rights(&file("geheim"), user, WRITE_DAC).unwrap();
    drop(handle);
    set(&file("geheim"), user, &[(Sid::everyone(), FILE_ALL)]).unwrap();
    open_rights(&file("geheim"), user, DELETE).unwrap().set_delete(true).unwrap();
    assert!(make(&file("geheim"), user, 0).is_none() && try_open(&file("geheim"), other, FILE_READ_DATA) == denied);
    // Reste, etwa nach einem Stromausfall mitten im Löschen
    let ghost = wide(&file("geist")).into_iter().map(super::name::upper).collect();
    let everything = Arc::new(Descriptor::folder(Sid::first_user(), &[(Sid::everyone(), FILE_ALL)]));
    volume.tree.lock().rights.insert(ghost, everything);
    assert!(make(&file("geist"), user, 0).is_none() && try_open(&file("geist"), other, FILE_READ_DATA) == denied);

    // In einem Ordner, in dem jeder nur anlegen darf, ersetzt man nichts Fremdes.
    assert!(make(r"\Ablage", admin, FILE_DIRECTORY_FILE).is_none() && make(r"\Ablage\fremd", admin, 0).is_none());
    let drop_box = only(&[(Sid::admins(), FILE_ALL), (Sid::users(), FILE_READ_EXECUTE | FILE_ADD_FILE)]);
    // Der Besitzer wird dabei der Administrator selbst, für den Test zählt nur die Liste.
    open_rights(r"\Ablage", admin, WRITE_DAC).unwrap().set_rights(4, drop_box, admin).unwrap();
    let mine = open(&volume, r"\Ablage\meins", Some(user), DELETE, FILE_CREATE, 0).unwrap();
    assert!(mine.rename(&wide(r"\Ablage\fremd"), true, Some(user)) == Err(Status::ACCESS_DENIED));
    drop(mine);

    // Beim Erben wachsen Einträge für den Ersteller. Eine zu große Liste wäre nach dem Neustart unlesbar.
    let mut creators = vec![(Sid::creator(), FILE_ALL); 201];
    creators.push((Sid::first_user(), FILE_ALL)); // für den Ordner selbst
    assert!(make(&file("Erbe"), user, FILE_DIRECTORY_FILE).is_none());
    set(&file("Erbe"), user, &creators).unwrap();
    let heir = open(&volume, &file(r"Erbe\a"), Some(user), WRITE_OWNER, FILE_CREATE, 0).unwrap();
    let owner = security_bytes(&Descriptor::folder(Sid::first_user(), &[]));
    assert!(heir.set_rights(1, owner, user) == Err(Status::INVALID_ACL));
    drop(heir);
    // Ein kaputter Eintrag sperrt nur seinen eigenen Pfad.
    let too_big = Descriptor::folder(Sid::first_user(), &vec![(Sid::first_user(), FILE_ALL); 204]);
    volume.tree.lock().rights.insert(wide(&file("Erbe")).into_iter().map(super::name::upper).collect(), Arc::new(too_big));
    for _ in 0..2 {
        set(&file("geheim"), user, &[(Sid::everyone(), FILE_ALL)]).unwrap();
    }
    let again = mount(&image(&volume));
    again.set_up();
    assert!(open(&again, &file("Erbe"), Some(user), FILE_READ_DATA, FILE_OPEN, 0).err() == denied);
    assert!(open(&again, &file("geheim"), Some(other), FILE_READ_DATA, FILE_OPEN, 0).is_ok());
    assert!(open(&again, &locked, Some(user), FILE_WRITE_DATA, FILE_OPEN, 0).err() == denied);
    assert!(check(&volume).lost == 0);
}
/// Verschachteltes Umbenennen: Pfade und gespeicherte Rechte wachsen nur bis zu ihrer Grenze.
pub fn deep(empty: &[u8]) {
    let user = &Token::user();
    let volume = mount(empty);
    open(&volume, r"\Windows", None, FILE_READ_DATA, FILE_CREATE, FILE_DIRECTORY_FILE).unwrap();
    set_up(&volume);
    let home = HOME;
    let make = |path: &str, options| open(&volume, path, Some(user), FILE_READ_DATA | DELETE | WRITE_DAC, FILE_CREATE,
        options).unwrap();
    let part = "x".repeat(200);
    let mut inner = make(&format!("{home}\\o0"), FILE_DIRECTORY_FILE);
    let own = security_bytes(&Descriptor::folder(Sid::first_user(), &[(Sid::first_user(), FILE_ALL)]));
    let files: Vec<_> = (0..2).map(|i| make(&format!("{home}\\o0\\{i}"), 0)).collect();
    files[1].set_rights(4, own, user).unwrap();
    let mut result = Ok(());
    for round in 1..200 {
        // Ein neuer Ordner mit vier langen Ebenen nimmt den bisherigen auf.
        let top = format!("{home}\\o{round}");
        let outer = make(&top, FILE_DIRECTORY_FILE);
        let mut path = top;
        for _ in 0..4 {
            path = format!("{path}\\{part}");
            drop(make(&path, FILE_DIRECTORY_FILE));
        }
        result = inner.rename(&wide(&format!("{path}\\i")), false, Some(user));
        if result.is_err() {
            break;
        }
        inner = outer;
    }
    assert!(result == Err(Status::NAME_TOO_LONG), "{result:?}");
    let length = files[0].path().len();
    assert!((31_000..=32_767).contains(&length), "{length}");
    drop((files, inner));

    // Viele eigene Rechte an einen langen Pfad: Das wären über 2 MiB, die der Kernel nicht am Stück hat.
    let folder = make(&format!("{home}\\r"), FILE_DIRECTORY_FILE);
    let rights = Arc::new(Descriptor::folder(Sid::first_user(), &[]));
    for i in 0..4000 {
        let path = wide(&format!("{home}\\r\\{i}")).into_iter().map(super::name::upper).collect();
        volume.tree.lock().rights.insert(path, rights.clone());
    }
    let mut path = format!("{home}\\s");
    drop(make(&path, FILE_DIRECTORY_FILE));
    for _ in 0..4 {
        path = format!("{path}\\{part}");
        drop(make(&path, FILE_DIRECTORY_FILE));
    }
    let result = folder.rename(&wide(&format!("{path}\\r")), false, Some(user));
    assert!(result == Err(Status::INSUFFICIENT_RESOURCES), "{result:?}");
}
fn security_bytes(rights: &Descriptor) -> crate::security::Partial {
    crate::security::Partial::from(rights)
}

/// Gemeinsames Öffnen und Löschen, solange jemand die Datei offen hat.
fn sharing(empty: &[u8]) {
    let volume = mount(empty);
    set_up(&volume);
    let user = &Token::user();
    let path = format!("{}\\x", HOME);
    let open = |access, share, disposition| {
        let request = Request { access, share, disposition, options: 0, attributes: 0, rights: None };
        volume.open(&wide(&path), Some(user), &request).map(|(file, _, _)| file)
    };
    let busy = Some(Status::SHARING_VIOLATION);
    let first = open(FILE_READ_DATA, FILE_SHARE_READ, FILE_CREATE).unwrap();
    assert!(open(FILE_WRITE_DATA, 7, FILE_OPEN).err() == busy && open(DELETE, 7, FILE_OPEN).err() == busy);
    assert!(open(FILE_READ_DATA, 0, FILE_OPEN).err() == busy && open(FILE_READ_DATA, 1, FILE_OPEN).is_ok());
    assert!(open(FILE_READ_ATTRIBUTES, 0, FILE_OPEN).is_ok());
    drop(first);
    let first = open(FILE_WRITE_DATA, 7, FILE_OPEN).unwrap();
    assert!(open(FILE_READ_DATA, FILE_SHARE_READ, FILE_OPEN).err() == busy);
    first.write(Start::End, 5000, |bytes| {
        bytes.fill(1);
        Ok(())
    }).unwrap();
    // Verkürzen, während ein anderer seine Stelle in der Kette kennt.
    let second = open(FILE_READ_DATA, 7, FILE_OPEN).unwrap();
    assert!(second.read(4500, 100, |_| Ok(())) == Ok(100));
    first.set_size(600).unwrap();
    // Den alten Platz bekommt inzwischen eine andere Datei.
    let request = Request { access: FILE_WRITE_DATA, disposition: FILE_CREATE, ..Request::reading() };
    let thief = volume.open(&wide(&format!("{}\\y", HOME)), Some(user), &request).unwrap().0;
    thief.write(Start::End, 5000, |bytes| {
        bytes.fill(9);
        Ok(())
    }).unwrap();
    first.set_size(5000).unwrap();
    assert!(second.read(4500, 100, |bytes| {
        assert!(bytes.iter().all(|&b| b == 0), "Alter Inhalt taucht wieder auf");
        Ok(())
    }) == Ok(100));
    // Eine offene Datei ersetzt niemand.
    drop(thief);
    let request = Request { access: DELETE, ..Request::reading() };
    let other = volume.open(&wide(&format!("{}\\y", HOME)), Some(user), &request).unwrap().0;
    assert!(other.rename(&wide(&path), true, Some(user)) == Err(Status::ACCESS_DENIED));
    drop(other);
    // Löschen wartet auf den Letzten.
    let doomed = open(DELETE, 7, FILE_OPEN).unwrap();
    doomed.set_delete(true).unwrap();
    drop(doomed);
    assert!(open(FILE_READ_DATA, 7, FILE_OPEN).err() == Some(Status::DELETE_PENDING));
    assert!(second.read(0, 10, |_| Ok(())) == Ok(10));
    drop((first, second));
    assert!(open(FILE_READ_DATA, 7, FILE_OPEN).err() == Some(Status::OBJECT_NAME_NOT_FOUND));
    let found = check(&volume);
    assert!(found.lost == 0 && volume.tree.lock().nodes_alive() <= 1, "Etwas bleibt zurück");
}

/// Der Zwischenspeicher wächst bis zu seiner Grenze und liefert dabei immer, was auf dem Datenträger steht.
fn cached(random: &mut Random) {
    const MOST: usize = 64;
    let count = MOST + 40;
    let source = Source::Memory(Mutex::new((vec![0; count * BLOCK], usize::MAX)));
    let mut cache = Cache::new(MOST);
    let mut model = vec![0u8; count];
    for round in 0..6000 {
        let number = random.below(count);
        if round % 3 == 0 {
            model[number] = round as u8;
            source.write((number * BLOCK / SECTOR) as u64, BLOCK / SECTOR, |target| (target.fill(round as u8), Ok(())).1).unwrap();
            if let Some(&index) = cache.places.get(&(number as u64)) {
                cache.forget(index);
            }
        }
        let index = cache.load(&source, number as u64).unwrap();
        assert!(cache.data[index].iter().all(|&byte| byte == model[number]), "Block {number} ist veraltet");
    }
    assert!(cache.blocks.len() == MOST && cache.places.len() == MOST);
}
/// `empty`: kleines Abbild ohne Dateien
pub fn run(empty: &[u8], seed: u64) {
    crate::security::test();
    let mut random = Random(seed);
    let empty = &with_leftovers(empty)[..];
    for _ in 0..6 {
        against_model(empty, &mut random);
    }
    scattered(empty, &mut random);
    in_pieces(empty);
    cached(&mut random);
    growing(empty);
    resuming(empty);
    println!("Test Schreiben: OK");
    // Manche Folge schreibt zufällig zu wenig. Dann kommt eine weitere dran, geprüft wird jede.
    let sectors = [3, seed].map(|seed| {
        (0..5).map(|more| power_failures(empty, seed.wrapping_add(more))).find(|&count| count > 50).unwrap_or(0)
    });
    assert!(sectors.iter().all(|&count| count > 50), "Zu wenig geprüft: {sectors:?}");
    println!("Test Stromausfall: OK (nach jedem von {} und {} Sektoren)", sectors[0], sectors[1]);
    sharing(empty);
    rights(empty);
    label(empty);
    println!("Test Rechte: OK");
}
