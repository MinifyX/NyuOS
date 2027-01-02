// SPDX-License-Identifier: GPL-2.0-or-later
//! Kopieren, Verschieben, Löschen und Rückgängig.
//!
//! Kein Datenverlust: Eine Kopie entsteht unter einem vorläufigen Namen und bekommt ihren richtigen erst, wenn sie
//! vollständig ist. Was sie ersetzt, kommt vorher in den Papierkorb. Beim Verschieben auf einen anderen Datenträger
//! verschwindet jede Datei am alten Ort erst, wenn sie am neuen Ort fertig und gleich groß ist. Ein Fehler hält nur die
//! eine Datei auf, und am Ende steht, was nicht ging.
use crate::{names::*, Path};
use alloc::{vec, vec::Vec};
use krypto::Secret;

/// Fehlernummern wie bei Windows
pub const NOT_FOUND: u32 = 2;
pub const OTHER_DISK: u32 = 17;
pub const EXISTS: u32 = 80;
pub const CHANGED: u32 = 1006; // ERROR_FILE_INVALID
pub const STOPPED: u32 = 1235;
/// Nur hier: Der Ordner sollte in sich selbst, oder es gibt keinen Platz im Papierkorb.
pub const INTO_ITSELF: u32 = 0x7d;
pub const NO_BIN: u32 = 50;
/// An archive needs a password: for the content, or already for the names
pub const LOCKED: u32 = 0x2000_0010;
pub const LOCKED_NAMES: u32 = 0x2000_0011;
/// The password does not fit.
pub const WRONG: u32 = 86; // ERROR_INVALID_PASSWORD
/// So fängt der vorläufige Name einer Kopie an.
pub const PARTIAL: &str = "~nyu-kopie-";

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Info {
    pub folder: bool,
    /// Verweis auf etwas anderes. Hinein geht es nie.
    pub link: bool,
    pub size: u64,
    pub written: u64,
}
/// Was im Papierkorb liegt und woher es kam
#[derive(Clone, PartialEq, Debug)]
pub struct Thrown {
    pub now: Path,
    pub from: Path,
}
pub trait Disk {
    fn info(&mut self, path: &[u16]) -> Result<Info, u32>;
    fn list(&mut self, path: &[u16]) -> Result<Vec<(Path, Info)>, u32>;
    fn make_folder(&mut self, path: &[u16]) -> Result<(), u32>;
    /// Kopiert eine Datei, die es dort noch nicht gibt. `go` hört, wie viel schon da ist, und kann abbrechen. Dann und nach
    /// einem Fehler bleibt nichts liegen.
    fn copy(&mut self, from: &[u16], to: &[u16], go: &mut dyn FnMut(u64) -> bool) -> Result<(), u32>;
    /// Verschiebt auf demselben Datenträger und ersetzt nie etwas. Sonst `OTHER_DISK`.
    fn rename(&mut self, from: &[u16], to: &[u16]) -> Result<(), u32>;
    /// Löscht eine Datei, einen leeren Ordner oder einen Verweis für immer.
    fn remove(&mut self, path: &[u16], folder: bool) -> Result<(), u32>;
    /// `NO_BIN`, wenn es dafür keinen Papierkorb gibt
    fn throw(&mut self, path: &[u16]) -> Result<Thrown, u32>;
    /// Legt etwas aus dem Papierkorb an diese Stelle zurück und ersetzt dabei nichts.
    fn restore(&mut self, thrown: &Thrown, to: &[u16]) -> Result<(), u32>;
    /// Diese Datei gilt ab jetzt als neu. Geht es nicht, behält sie ihr altes Datum, das ist kein Fehler.
    fn renew(&mut self, _path: &[u16]) {}
    /// Schreibt ein neues Archiv. Zurück kommt, was sich nicht lesen ließ und deshalb fehlt.
    fn pack(&mut self, _all: &[Packed], _to: &[u16], _seven: bool, _lock: Option<&Lock>, _go: Go) -> Result<Vec<(Path, u32)>, u32> {
        Err(NO_BIN)
    }
    /// Entpackt in einen neuen, leeren Ordner und nie daneben. Zurück kommen die Namen, mit denen es nicht ging.
    /// `LOCKED`, `LOCKED_NAMES` or `WRONG` if it needs another password.
    fn unpack(&mut self, _from: &[u16], _to: &[u16], _password: Option<&[u8]>, _go: Go) -> Result<Vec<(Path, u32)>, u32> {
        Err(NO_BIN)
    }
}
/// Hört, was gerade dran ist und wie weit alles ist. `false` bricht ab.
pub type Go<'a> = &'a mut dyn FnMut(&[u16], &Progress) -> bool;
/// Etwas für ein Archiv: wo es liegt und wie es darin heißt
#[derive(Clone, PartialEq, Debug)]
pub struct Packed {
    pub path: Path,
    pub name: Path,
    pub info: Info,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Choice {
    Replace,
    Both,
    Skip,
    Stop,
}
/// Am Ziel gibt es den Namen schon.
pub struct Clash<'a> {
    pub from: &'a [u16],
    pub to: &'a [u16],
    pub new: Info,
    pub old: Info,
}
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Progress {
    pub files: u64,
    pub all_files: u64,
    pub bytes: u64,
    pub all_bytes: u64,
    /// Es wird noch gezählt, wie viel es ist.
    pub counting: bool,
}
pub trait Control {
    /// Kommt vor jeder Datei und während des Kopierens. `false` bricht ab. Zum Anhalten einfach nicht zurückkommen.
    fn go(&mut self, now: &[u16], progress: &Progress) -> bool;
    fn ask(&mut self, clash: &Clash) -> Choice;
    /// Asks for the password of an archive, `error` says why. Whoever cannot ask gives the error back, and `STOPPED` ends it.
    fn password(&mut self, _archive: &[u16], error: u32) -> Result<Secret, u32> {
        Err(error)
    }
}
/// Password for a new archive, and whether even the names in it are hidden
#[derive(Clone, Debug)]
pub struct Lock {
    pub password: Secret,
    pub names: bool,
}
impl PartialEq for Lock {
    fn eq(&self, other: &Self) -> bool {
        self.names == other.names && krypto::same(&self.password, &other.password)
    }
}
#[derive(Clone, PartialEq, Debug)]
pub enum Task {
    Copy { from: Vec<Path>, to: Path },
    Move { from: Vec<Path>, to: Path },
    /// Umbenennen, voller alter und neuer Pfad
    Rename(Vec<(Path, Path)>),
    /// In den Papierkorb
    Throw(Vec<Path>),
    /// Für immer
    Delete(Vec<Path>),
    /// Aus dem Papierkorb zurück
    Restore(Vec<Thrown>),
    /// Packt alles in ein Archiv mit diesem Pfad, oder einem ähnlichen, wenn es den schon gibt.
    /// Its ending says which kind.
    Pack { from: Vec<Path>, to: Path, lock: Option<Lock> },
    /// Entpackt in einen neuen Ordner neben dem Archiv.
    Unpack(Path),
    /// Neu nach einer Vorlage: kopiert sie an genau diese Stelle, oder unter einem ähnlichen Namen, wenn es den schon gibt.
    Fresh { from: Path, to: Path },
    Undo(Vec<Step>),
}
/// Was geschehen ist, zum Zurücknehmen in umgekehrter Reihenfolge
#[derive(Clone, PartialEq, Debug)]
pub enum Step {
    Moved { from: Path, to: Path },
    Copied { to: Path, info: Info },
    MadeFolder(Path),
    /// Dieser Ordner war beim Verschieben leer und ist weg.
    GoneFolder(Path),
    Thrown(Thrown),
}
#[derive(Default, Debug)]
pub struct Outcome {
    pub steps: Vec<Step>,
    pub failed: Vec<(Path, u32)>,
    pub stopped: bool,
    /// Was am Ziel neu ist, zum Auswählen
    pub made: Vec<Path>,
}

struct Job<'a> {
    disk: &'a mut dyn Disk,
    control: &'a mut dyn Control,
    progress: Progress,
    out: Outcome,
    serial: u32,
}
pub fn run(disk: &mut dyn Disk, control: &mut dyn Control, task: &Task) -> Outcome {
    let mut job = Job { disk, control, progress: Progress::default(), out: Outcome::default(), serial: 0 };
    match task {
        Task::Copy { from, to } => job.transfer(from, to, false),
        Task::Move { from, to } => job.transfer(from, to, true),
        Task::Rename(all) => job.each(all, |job, (from, to)| {
            job.disk.rename(from, to)?;
            job.made(to);
            job.out.steps.push(Step::Moved { from: from.clone(), to: to.clone() });
            Ok(())
        }, |pair| &pair.0),
        Task::Throw(all) => job.each(all, |job, path| {
            let thrown = job.disk.throw(path)?;
            job.out.steps.push(Step::Thrown(thrown));
            Ok(())
        }, |path| path),
        Task::Delete(all) => {
            for path in all {
                job.count(path);
            }
            for path in all {
                if !job.delete(path) && job.out.stopped {
                    break;
                }
            }
        }
        Task::Restore(all) => job.each(all, |job, thrown| job.restore(thrown), |thrown| &thrown.from),
        Task::Fresh { from, to } => {
            if let Err(error) = job.fresh(from, to) {
                job.fail(from, error);
            }
        }
        Task::Pack { from, to, lock } => {
            if let Err(error) = job.pack(from, to, lock.as_ref()) {
                job.fail(to, error);
            }
        }
        Task::Unpack(from) => {
            if let Err(error) = job.unpack(from) {
                job.fail(from, error);
            }
        }
        Task::Undo(steps) => job.undo(steps),
    }
    job.out
}
impl Job<'_> {
    fn each<T>(&mut self, all: &[T], mut work: impl FnMut(&mut Self, &T) -> Result<(), u32>, path: impl Fn(&T) -> &Path) {
        self.progress.all_files = all.len() as u64;
        for one in all {
            if !self.go(path(one)) {
                return;
            }
            if let Err(error) = work(self, one) {
                self.fail(path(one), error);
            }
            self.progress.files += 1;
        }
    }
    fn go(&mut self, now: &[u16]) -> bool {
        let go = !self.out.stopped && self.control.go(now, &self.progress);
        self.out.stopped |= !go;
        go
    }
    fn fail(&mut self, path: &[u16], error: u32) {
        if error == STOPPED {
            self.out.stopped = true;
        } else {
            self.out.failed.push((path.to_vec(), error));
        }
    }
    fn made(&mut self, path: &[u16]) {
        self.out.made.push(path.to_vec());
    }
    /// Zählt vorher, damit der Fortschritt stimmt. Was sich nicht lesen lässt, meldet sich später selbst.
    fn count(&mut self, path: &[u16]) {
        self.progress.counting = true;
        self.count_all(path);
        self.progress.counting = false;
    }
    fn count_all(&mut self, path: &[u16]) {
        let Ok(info) = self.disk.info(path) else { return };
        let mut folders = Vec::new();
        self.progress.all_files += 1;
        if info.folder && !info.link {
            folders.push(path.to_vec());
        } else {
            self.progress.all_bytes += info.size;
        }
        while let Some(folder) = folders.pop() {
            if !self.go(&folder) {
                return;
            }
            for (name, info) in self.disk.list(&folder).unwrap_or_default() {
                self.progress.all_files += 1;
                if info.folder && !info.link {
                    folders.push(join(&folder, &name));
                } else {
                    self.progress.all_bytes += info.size;
                }
            }
        }
    }
    fn exists(&mut self, path: &[u16]) -> bool {
        self.disk.info(path).is_ok()
    }
    fn free_name(&mut self, folder: &[u16], name: &[u16], is_folder: bool, copy: bool) -> Result<Path, u32> {
        let found = free(name, is_folder, copy, |name| self.disk.info(&join(folder, name)).is_ok());
        found.map(|name| join(folder, &name)).ok_or(EXISTS)
    }

    fn fresh(&mut self, from: &[u16], to: &[u16]) -> Result<(), u32> {
        self.count(from);
        if !self.go(from) {
            return Ok(());
        }
        let (info, folder) = (self.disk.info(from)?, parent(to).ok_or(NOT_FOUND)?);
        if info.folder && inside(from, &folder) {
            return Err(INTO_ITSELF);
        }
        let to = if self.exists(to) { self.free_name(&folder, name(to), info.folder, false)? } else { to.to_vec() };
        if let Some(made) = self.one(from, to, info, false) {
            self.made(&made);
            self.renew(&made, info);
        }
        Ok(())
    }
    /// Sonst stünde bei etwas Neuem, wann die Vorlage zuletzt geändert wurde.
    fn renew(&mut self, path: &[u16], info: Info) {
        let mut open = Vec::from([(path.to_vec(), info)]);
        while let Some((path, info)) = open.pop() {
            match (info.link, info.folder) {
                (true, _) => {}
                (_, true) => open.extend(self.disk.list(&path).unwrap_or_default().into_iter().map(|(name, info)| (join(&path, &name), info))),
                _ => self.disk.renew(&path),
            }
        }
    }
    fn transfer(&mut self, from: &[Path], to: &[u16], moving: bool) {
        // Auf demselben Datenträger ist Verschieben ein Schritt, dann gibt es nichts zu zählen.
        let mut counted = false;
        self.progress.all_files = if moving { from.len() as u64 } else { 0 };
        if !moving {
            from.iter().for_each(|path| self.count(path));
            counted = true;
        }
        for path in from {
            if !self.go(path) {
                return;
            }
            let info = match self.disk.info(path) {
                Ok(info) => info,
                Err(error) => {
                    self.fail(path, error);
                    continue;
                }
            };
            if info.folder && inside(path, to) {
                self.fail(path, INTO_ITSELF);
                continue;
            }
            let mut target = join(to, name(path));
            if same(path, &target) {
                if moving {
                    self.progress.files += 1;
                    continue; // Schon da
                }
                match self.free_name(to, name(path), info.folder, true) {
                    Ok(free) => target = free,
                    Err(error) => {
                        self.fail(path, error);
                        continue;
                    }
                }
            }
            if moving && !counted && !self.exists(&target) {
                match self.disk.rename(path, &target) {
                    Ok(()) => {
                        self.made(&target);
                        self.out.steps.push(Step::Moved { from: path.clone(), to: target });
                        self.progress.files += 1;
                        continue;
                    }
                    Err(OTHER_DISK) => {}
                    Err(error) => {
                        self.fail(path, error);
                        continue;
                    }
                }
            }
            if !counted {
                counted = true;
                self.progress.all_files = self.progress.files;
                from.iter().skip_while(|one| *one != path).for_each(|path| self.count(path));
            }
            if let Some(made) = self.one(path, target, info, moving) {
                self.made(&made);
            }
        }
    }
    /// Kopiert oder verschiebt etwas samt Inhalt. Zurück kommt, wo es jetzt steht, oder `None`, wenn nichts daraus wurde.
    fn one(&mut self, from: &[u16], to: Path, info: Info, moving: bool) -> Option<Path> {
        if !self.go(from) {
            return None;
        }
        if info.folder && !info.link {
            // Ein ganzer Ordner zieht in einem Schritt um, solange er auf seinem Datenträger bleibt.
            if moving && !self.exists(&to) && self.disk.rename(from, &to).is_ok() {
                self.progress.files += 1;
                self.out.steps.push(Step::Moved { from: from.to_vec(), to: to.clone() });
                return Some(to);
            }
            self.folder(from, to, moving)
        } else {
            let result = self.file(from, to, info, moving);
            self.progress.files += 1;
            result.unwrap_or_else(|error| {
                self.fail(from, error);
                None
            })
        }
    }
    fn folder(&mut self, from: &[u16], mut to: Path, moving: bool) -> Option<Path> {
        self.progress.files += 1;
        match self.disk.info(&to) {
            // Zwei Ordner wachsen zusammen.
            Ok(old) if old.folder => {}
            other => {
                if other.is_ok() {
                    // Eine Datei heißt schon so. Sie bleibt.
                    let folder = parent(&to)?;
                    match self.free_name(&folder, name(&to), true, false) {
                        Ok(free) => to = free,
                        Err(error) => {
                            self.fail(from, error);
                            return None;
                        }
                    }
                }
                if let Err(error) = self.disk.make_folder(&to) {
                    self.fail(from, error);
                    return None;
                }
                self.out.steps.push(Step::MadeFolder(to.clone()));
            }
        }
        let all = match self.disk.list(from) {
            Ok(all) => all,
            Err(error) => {
                self.fail(from, error);
                return Some(to);
            }
        };
        let mut whole = true;
        for (name, info) in all {
            let part = join(from, &name);
            let done = self.one(&part, join(&to, &name), info, moving).is_some();
            // Aus einem Unterordner kann trotzdem etwas zurückgeblieben sein.
            whole &= done && !(moving && self.exists(&part));
            if self.out.stopped {
                return Some(to);
            }
        }
        // Weg darf er erst, wenn alles drüben ist. Kam unterdessen etwas dazu, bleibt er auch.
        if moving && whole {
            match self.disk.remove(from, true) {
                Ok(()) => self.out.steps.push(Step::GoneFolder(from.to_vec())),
                Err(error) => self.fail(from, error),
            }
        }
        Some(to)
    }
    fn file(&mut self, from: &[u16], mut to: Path, info: Info, moving: bool) -> Result<Option<Path>, u32> {
        let mut replace = false;
        if let Ok(old) = self.disk.info(&to) {
            let choice = if old.folder { Choice::Both } else { self.control.ask(&Clash { from, to: &to, new: info, old }) };
            match choice {
                Choice::Replace => replace = true,
                Choice::Both => to = self.free_name(&parent(&to).ok_or(NOT_FOUND)?, name(&to), false, false)?,
                Choice::Skip => {
                    self.progress.bytes += info.size;
                    return Ok(None);
                }
                Choice::Stop => return Err(STOPPED),
            }
        }
        if moving {
            let result = self.put(&to, replace, |job| job.disk.rename(from, &to));
            match result {
                Ok(()) => {
                    self.progress.bytes += info.size;
                    self.out.steps.push(Step::Moved { from: from.to_vec(), to: to.clone() });
                    return Ok(Some(to));
                }
                Err(OTHER_DISK) => {}
                Err(error) => return Err(error),
            }
        }
        if info.link {
            return Err(NO_BIN); // Ein Verweis lässt sich nicht kopieren, und sein Ziel war nicht gemeint.
        }
        let partial = self.partial(&to)?;
        let start = self.progress;
        let (control, mut progress) = (&mut *self.control, start);
        let result = self.disk.copy(from, &partial, &mut |bytes| {
            progress.bytes = start.bytes + bytes.min(info.size);
            control.go(from, &progress)
        });
        self.progress.bytes = start.bytes + info.size;
        result?;
        let finish = (|| {
            // Ist wirklich alles da, und ist das Original noch dasselbe?
            let now = self.disk.info(from)?;
            if self.disk.info(&partial)?.size != now.size || now.written != info.written && moving {
                return Err(CHANGED);
            }
            self.put(&to, replace, |job| job.disk.rename(&partial, &to))
        })();
        if let Err(error) = finish {
            let _ = self.disk.remove(&partial, false);
            return Err(error);
        }
        let copy = self.disk.info(&to).unwrap_or(info);
        self.out.steps.push(Step::Copied { to: to.clone(), info: copy });
        if moving {
            // Bleibt das Original hier liegen, gibt es die Datei zweimal. Verloren ist nichts.
            self.disk.remove(from, false)?;
            let last = self.out.steps.last_mut().unwrap();
            *last = Step::Moved { from: from.to_vec(), to: to.clone() };
        }
        Ok(Some(to))
    }
    /// Stellt etwas an seinen Platz. Was dort steht, geht vorher in den Papierkorb und kommt zurück, wenn es nicht klappt.
    fn put(&mut self, to: &Path, replace: bool, place: impl FnOnce(&mut Self) -> Result<(), u32>) -> Result<(), u32> {
        let old = if replace { Some(self.disk.throw(to)?) } else { None };
        let result = place(self);
        if let Some(old) = old {
            if result.is_ok() || self.disk.restore(&old, to).is_err() {
                self.out.steps.push(Step::Thrown(old));
            }
        }
        result
    }
    /// Vorläufiger Name im Ordner des Ziels
    fn partial(&mut self, to: &[u16]) -> Result<Path, u32> {
        let folder = parent(to).ok_or(NOT_FOUND)?;
        for _ in 0..10_000 {
            self.serial += 1;
            let path = join(&folder, &units(&alloc::format!("{PARTIAL}{}", self.serial)));
            if !self.exists(&path) {
                return Ok(path);
            }
        }
        Err(EXISTS)
    }
    /// Alles in einem Archiv oder nichts: Erst wenn es fertig ist, bekommt es seinen Namen.
    fn pack(&mut self, from: &[Path], to: &[u16], lock: Option<&Lock>) -> Result<(), u32> {
        let (mut all, mut open) = (Vec::new(), Vec::new());
        for path in from {
            let info = self.disk.info(path)?;
            open.push(Packed { path: path.clone(), name: name(path).to_vec(), info });
        }
        while let Some(one) = open.pop() {
            if !self.go(&one.path) {
                return Err(STOPPED);
            }
            // Ein Verweis führt woandershin, das war nicht gemeint.
            if one.info.link {
                self.fail(&one.path, NO_BIN);
                continue;
            }
            if one.info.folder {
                match self.disk.list(&one.path) {
                    Ok(inner) => open.extend(inner.into_iter().map(|(name, info)| Packed { path: join(&one.path, &name), name: join(&one.name, &name), info })),
                    Err(error) => {
                        self.fail(&one.path, error);
                        continue;
                    }
                }
            }
            all.push(one);
        }
        let partial = self.partial(to)?;
        let control = &mut *self.control;
        let failed = self.disk.pack(&all, &partial, text(to).to_lowercase().ends_with(".7z"), lock, &mut |now, progress| control.go(now, progress));
        let done = failed.and_then(|failed| {
            // Kam gar nichts hinein, hilft auch das Archiv nicht.
            let whole = failed.len() < all.len() || all.is_empty();
            self.out.failed.extend(failed);
            if !whole || all.is_empty() {
                return Err(if self.out.failed.is_empty() { NOT_FOUND } else { STOPPED });
            }
            self.place(&partial, to, false)
        });
        let to = match done {
            Ok(to) => to,
            Err(error) => {
                let _ = self.disk.remove(&partial, false);
                return Err(error);
            }
        };
        let info = self.disk.info(&to)?;
        self.out.steps.push(Step::Copied { to: to.clone(), info });
        self.made(&to);
        Ok(())
    }
    fn unpack(&mut self, from: &[u16]) -> Result<(), u32> {
        let folder = parent(from).ok_or(NOT_FOUND)?;
        let to = join(&folder, crate::archive::stem(name(from)));
        let mut password = None::<Secret>;
        let (partial, done) = loop {
            let partial = self.partial(&to)?;
            self.disk.make_folder(&partial)?;
            let control = &mut *self.control;
            let done = self.disk.unpack(from, &partial, password.as_deref(), &mut |now, progress| control.go(now, progress));
            let Err(error @ (LOCKED | LOCKED_NAMES | WRONG)) = done else { break (partial, done) };
            // Nothing half stays behind while someone thinks about the password.
            self.clear(&partial);
            password = Some(self.control.password(from, error)?);
        };
        let done = done.and_then(|failed| {
            let nothing = !failed.is_empty() && self.disk.list(&partial)?.is_empty();
            self.out.failed.extend(failed);
            if nothing {
                return Err(STOPPED); // Warum, steht bei jedem Eintrag.
            }
            self.place(&partial, &to, true)
        });
        match done {
            Ok(to) => {
                self.record(&to);
                self.made(&to);
                Ok(())
            }
            Err(error) => {
                self.clear(&partial);
                Err(error)
            }
        }
    }
    /// Gibt dem Fertigen seinen Namen. Gibt es den schon, kommt eine Nummer dahinter.
    fn place(&mut self, partial: &[u16], to: &[u16], folder: bool) -> Result<Path, u32> {
        let to = if self.exists(to) { self.free_name(&parent(to).ok_or(NOT_FOUND)?, name(to), folder, false)? } else { to.to_vec() };
        self.disk.rename(partial, &to)?;
        Ok(to)
    }
    /// Merkt sich einen neuen Ordner samt Inhalt für Rückgängig.
    fn record(&mut self, folder: &[u16]) {
        self.out.steps.push(Step::MadeFolder(folder.to_vec()));
        for (name, info) in self.disk.list(folder).unwrap_or_default() {
            let path = join(folder, &name);
            if info.folder { self.record(&path) } else { self.out.steps.push(Step::Copied { to: path, info }) }
        }
    }
    /// Räumt etwas Halbes weg, auch wenn schon abgebrochen ist.
    fn clear(&mut self, folder: &[u16]) {
        for (name, info) in self.disk.list(folder).unwrap_or_default() {
            let path = join(folder, &name);
            if info.folder && !info.link { self.clear(&path) } else { let _ = self.disk.remove(&path, info.folder); }
        }
        let _ = self.disk.remove(folder, true);
    }
    /// Löscht für immer. `true`, wenn danach nichts mehr davon da ist
    fn delete(&mut self, path: &[u16]) -> bool {
        if !self.go(path) {
            return false;
        }
        let result = self.disk.info(path).and_then(|info| {
            if info.folder && !info.link {
                let mut whole = true;
                for (name, _) in self.disk.list(path)? {
                    whole &= self.delete(&join(path, &name));
                    if self.out.stopped {
                        return Ok(false);
                    }
                }
                if !whole {
                    return Ok(false); // Der Grund steht schon da.
                }
            }
            self.disk.remove(path, info.folder)?;
            self.progress.bytes += info.size;
            Ok(true)
        });
        self.progress.files += 1;
        result.unwrap_or_else(|error| {
            self.fail(path, error);
            false
        })
    }
    fn restore(&mut self, thrown: &Thrown) -> Result<(), u32> {
        let mut to = thrown.from.clone();
        if let Ok(old) = self.disk.info(&to) {
            let new = self.disk.info(&thrown.now)?;
            let clash = Clash { from: &thrown.now, to: &to, new, old };
            match if old.folder || new.folder { Choice::Both } else { self.control.ask(&clash) } {
                Choice::Replace => {
                    self.put(&to, true, |job| job.disk.restore(thrown, &thrown.from))?;
                    self.made(&to);
                    return Ok(());
                }
                Choice::Both => to = self.free_name(&parent(&to).ok_or(NOT_FOUND)?, name(&to), new.folder, false)?,
                Choice::Skip => return Ok(()),
                Choice::Stop => return Err(STOPPED),
            }
        }
        self.disk.restore(thrown, &to)?;
        self.made(&to);
        Ok(())
    }
    /// Nimmt alles zurück, das Letzte zuerst. Was sich unterdessen geändert hat, bleibt unangetastet.
    fn undo(&mut self, steps: &[Step]) {
        self.progress.all_files = steps.len() as u64;
        for step in steps.iter().rev() {
            let (Step::Moved { to: path, .. } | Step::Copied { to: path, .. } | Step::MadeFolder(path) | Step::GoneFolder(path)
                | Step::Thrown(Thrown { from: path, .. })) = step;
            if !self.go(path) {
                return;
            }
            let result = match step {
                Step::Moved { from, to } => self.back(from, to),
                Step::Copied { to, info } => match self.disk.info(to) {
                    Ok(now) if now == *info => self.disk.throw(to).map(drop),
                    Ok(_) => Err(CHANGED), // Daran hat jemand gearbeitet.
                    Err(_) => Ok(()),
                },
                // Nur, wenn nichts Neues darin liegt
                Step::MadeFolder(path) => match self.disk.list(path) {
                    Ok(all) if all.is_empty() => self.disk.remove(path, true),
                    _ => Ok(()),
                },
                Step::GoneFolder(path) if self.exists(path) => Ok(()),
                Step::GoneFolder(path) => self.disk.make_folder(path),
                Step::Thrown(thrown) if self.exists(&thrown.from) => Err(EXISTS),
                Step::Thrown(thrown) => self.disk.restore(thrown, &thrown.from),
            };
            match result {
                Ok(()) => {
                    if let Step::Moved { from: path, .. } | Step::Thrown(Thrown { from: path, .. }) = step {
                        self.made(path);
                    }
                }
                Err(error) => self.fail(path, error),
            }
            self.progress.files += 1;
        }
        // Rückgängig lässt sich nicht noch einmal zurücknehmen.
        self.out.steps.clear();
    }
    fn back(&mut self, from: &Path, to: &Path) -> Result<(), u32> {
        // Beim Umbenennen darf sich nur die Schreibweise unterscheiden.
        if !same(from, to) && self.exists(from) {
            return Err(EXISTS);
        }
        match self.disk.rename(to, from) {
            Err(OTHER_DISK) => {
                let info = self.disk.info(to)?;
                self.count(to);
                let steps = core::mem::take(&mut self.out.steps);
                let failed = self.out.failed.len();
                self.one(to, from.clone(), info, true);
                self.out.steps = steps;
                if self.out.failed.len() > failed { Err(self.out.failed.pop().unwrap().1) } else { Ok(()) }
            }
            other => other,
        }
    }
}
/// Reste vorläufiger Kopien in einem Ordner, etwa nach einem Stromausfall
pub fn leftovers(all: &[Path]) -> Vec<Path> {
    let start = units(PARTIAL);
    let mut found = vec![];
    found.extend(all.iter().filter(|name| name.starts_with(&start) && name.len() > start.len() && name[start.len()..].iter().all(|&unit| (48..58).contains(&unit))).cloned());
    found
}
