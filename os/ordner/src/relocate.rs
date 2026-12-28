// SPDX-License-Identifier: GPL-2.0-or-later
//! Zieht einen eigenen Ordner wie „Dokumente“ um. Erst entsteht alles am neuen Ort und wird Byte für Byte verglichen, dann gilt der neue Ort,
//! und erst ganz am Ende verschwindet das Alte. Bis dahin lässt sich alles zurücknehmen, und geht etwas schief, bleibt es beim alten Ort.
use crate::{names::*, work::*, Path};
use alloc::vec::Vec;

/// Ein Datenträger, der auch vergleichen kann
pub trait Exact: Disk {
    /// Steht in beiden Dateien dasselbe? `go` hört, wie viel schon verglichen ist, und kann abbrechen (`STOPPED`).
    fn same(&mut self, a: &[u16], b: &[u16], go: &mut dyn FnMut(u64) -> bool) -> Result<bool, u32>;
}
/// Warum nichts umgezogen ist. Am alten Ort fehlt dann nichts.
#[derive(Clone, PartialEq, Debug)]
pub struct Trouble {
    pub path: Path,
    pub error: u32,
}
/// Umgezogen ist es, aber das hier liegt noch am alten Ort, weil es offen ist oder sich unterdessen geändert hat.
pub type Left = Vec<Path>;

struct File {
    from: Path,
    to: Path,
    info: Info,
}
struct Move<'a> {
    disk: &'a mut dyn Exact,
    control: &'a mut dyn Control,
    progress: Progress,
    files: Vec<File>,
    /// Ordner am alten Ort, die äußeren zuerst
    folders: Vec<Path>,
    /// Was wir am neuen Ort angelegt haben, in dieser Reihenfolge
    made: Vec<(Path, Info)>,
    serial: u32,
}
/// `switch` trägt den neuen Ort ein. Vorher ist alles drüben, danach wird aufgeräumt. Beide Ordner gibt es schon.
pub fn relocate(disk: &mut dyn Exact, control: &mut dyn Control, from: &[u16], to: &[u16], switch: &mut dyn FnMut() -> Result<(), u32>) -> Result<Left, Trouble> {
    if inside(from, to) || inside(to, from) {
        return Err(Trouble { path: to.to_vec(), error: INTO_ITSELF });
    }
    let mut work = Move { disk, control, progress: Progress::default(), files: Vec::new(), folders: Vec::new(), made: Vec::new(), serial: 0 };
    let done = work.collect(from, to).and_then(|all| work.copy(all)).and_then(|()| switch().map_err(|error| Trouble { path: to.to_vec(), error }));
    if let Err(trouble) = done {
        work.back_out();
        return Err(trouble);
    }
    Ok(work.clear(from))
}
/// Ein Ordner oder eine Datei auf dem Weg
struct Part {
    from: Path,
    to: Path,
    info: Info,
}
impl Move<'_> {
    fn go(&mut self, now: &[u16]) -> Result<(), Trouble> {
        if self.control.go(now, &self.progress) { Ok(()) } else { Err(Trouble { path: now.to_vec(), error: STOPPED }) }
    }
    /// Was alles umzieht, jeder Ordner vor seinem Inhalt. Lässt sich etwas nicht lesen, zieht gar nichts um.
    fn collect(&mut self, from: &[u16], to: &[u16]) -> Result<Vec<Part>, Trouble> {
        let (mut all, mut at) = (Vec::from([Part { from: from.to_vec(), to: to.to_vec(), info: Info { folder: true, ..Info::default() } }]), 0);
        while at < all.len() {
            let (folder, target) = (all[at].from.clone(), all[at].to.clone());
            if all[at].info.folder {
                self.go(&folder)?;
                let inner = self.disk.list(&folder).map_err(|error| Trouble { path: folder.clone(), error })?;
                for (name, info) in inner {
                    let from = join(&folder, &name);
                    // Ein Verweis führt woandershin und lässt sich nicht kopieren.
                    if info.link {
                        return Err(Trouble { path: from, error: NO_BIN });
                    }
                    if !info.folder {
                        self.progress.all_files += 1;
                        self.progress.all_bytes += info.size;
                    }
                    all.push(Part { from, to: join(&target, &name), info });
                }
            }
            at += 1;
        }
        Ok(all)
    }
    fn copy(&mut self, all: Vec<Part>) -> Result<(), Trouble> {
        // Der äußerste Ordner ist an beiden Orten schon da.
        self.folders.extend(all.first().map(|part| part.from.clone()));
        for Part { from, to, info } in all.into_iter().skip(1) {
            self.go(&from)?;
            let trouble = |error: u32| Trouble { path: from.clone(), error };
            let old = self.disk.info(&to);
            if info.folder {
                match old {
                    Ok(old) if old.folder => {}
                    Ok(_) => return Err(trouble(EXISTS)),
                    Err(_) => {
                        self.disk.make_folder(&to).map_err(trouble)?;
                        self.made.push((to, info));
                    }
                }
                self.folders.push(from);
                continue;
            }
            let start = self.progress;
            // Liegt dort etwas anderes mit diesem Namen, bleibt beides, und unseres bekommt eine Nummer.
            let (new, taken) = if old.is_ok() { self.free_name(&to).map_err(trouble)? } else { (to, Vec::new()) };
            // Vielleicht ist es schon da, etwa nach einem Stromausfall mitten im Umzug.
            let mut there = None;
            for path in taken {
                let fits = self.disk.info(&path).is_ok_and(|old| !old.folder && old.size == info.size);
                if fits && self.compare(&from, &path, info, start)? {
                    there = Some(path);
                    break;
                }
            }
            let to = match there {
                Some(there) => there,
                None => {
                    self.one(&from, &new, info, start)?;
                    new
                }
            };
            self.files.push(File { from, to, info });
            self.progress = Progress { files: start.files + 1, bytes: start.bytes + info.size, ..start };
        }
        self.go(&[])
    }
    /// Kopiert eine Datei erst unter vorläufigem Namen. Den richtigen bekommt sie, wenn sie stimmt.
    fn one(&mut self, from: &Path, to: &Path, info: Info, start: Progress) -> Result<(), Trouble> {
        let trouble = |error: u32| Trouble { path: from.clone(), error };
        let folder = parent(to).ok_or(trouble(NOT_FOUND))?;
        let partial = loop {
            self.serial += 1;
            let path = join(&folder, &units(&alloc::format!("{PARTIAL}{}", self.serial)));
            if self.disk.info(&path).is_err() {
                break path;
            }
        };
        let control = &mut *self.control;
        // Kopieren und Vergleichen zählen je zur Hälfte.
        let copied = self.disk.copy(from, &partial, &mut |bytes| control.go(from, &Progress { bytes: start.bytes + bytes.min(info.size) / 2, ..start }));
        let done = copied.map_err(trouble).and_then(|()| {
            if !self.compare(from, &partial, info, start)? {
                return Err(trouble(CHANGED));
            }
            self.disk.rename(&partial, to).map_err(trouble)
        });
        if done.is_err() {
            let _ = self.disk.remove(&partial, false);
        }
        done?;
        let now = self.disk.info(to).map_err(trouble)?;
        self.made.push((to.clone(), now));
        Ok(())
    }
    fn compare(&mut self, from: &[u16], to: &[u16], info: Info, start: Progress) -> Result<bool, Trouble> {
        let control = &mut *self.control;
        let same = self.disk.same(from, to, &mut |bytes| control.go(from, &Progress { bytes: start.bytes + info.size / 2 + bytes.min(info.size) / 2, ..start }));
        let same = same.map_err(|error| Trouble { path: from.to_vec(), error })?;
        Ok(same && self.disk.info(from) == Ok(info))
    }
    /// Ein freier Name daneben, und welche davor schon vergeben sind
    fn free_name(&mut self, to: &[u16]) -> Result<(Path, Vec<Path>), u32> {
        let (folder, mut taken) = (parent(to).ok_or(NOT_FOUND)?, Vec::from([to.to_vec()]));
        let free = free(name(to), false, false, |name| {
            let path = join(&folder, name);
            let there = self.disk.info(&path).is_ok();
            if there && !taken.contains(&path) {
                taken.push(path);
            }
            there
        });
        free.map(|name| (join(&folder, &name), taken)).ok_or(EXISTS)
    }
    /// Nimmt am neuen Ort wieder weg, was von uns ist. Hat jemand schon daran gearbeitet, bleibt es.
    fn back_out(&mut self) {
        for (path, info) in core::mem::take(&mut self.made).into_iter().rev() {
            if info.folder || self.disk.info(&path) == Ok(info) {
                let _ = self.disk.remove(&path, info.folder); // Ist im Ordner noch etwas, geht es nicht.
            }
        }
    }
    /// Löscht am alten Ort, was drüben ist. Abbrechen geht hier nicht mehr.
    fn clear(&mut self, from: &[u16]) -> Left {
        for File { from, to, info } in core::mem::take(&mut self.files) {
            self.control.go(&from, &self.progress);
            let there = self.disk.info(&to).is_ok_and(|now| !now.folder && now.size == info.size);
            if there && self.disk.info(&from) == Ok(info) {
                let _ = self.disk.remove(&from, false);
            }
        }
        for folder in core::mem::take(&mut self.folders).into_iter().rev() {
            let _ = self.disk.remove(&folder, true); // Ist etwas übrig, bleibt er.
        }
        let (mut left, mut open) = (Vec::new(), Vec::from([from.to_vec()]));
        while let Some(folder) = open.pop() {
            for (name, info) in self.disk.list(&folder).unwrap_or_default() {
                let path = join(&folder, &name);
                if info.folder && !info.link { open.push(path) } else { left.push(path) }
            }
        }
        left
    }
}
