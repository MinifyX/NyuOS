// SPDX-License-Identifier: GPL-2.0-or-later
//! Der zweite Durchgang: Schritte ausführen und merken, wie jeder rückgängig wird.
use super::{custom::Call, files::Copy, folder_of, is_safe, same, world::{Done, Key, News, Service, Value, World}, Flow, Session, Stop, PROGRESS};
use crate::{Field, Record};
use alloc::{format, string::{String, ToString}, vec::Vec};

/// Ein Schritt. Alle Pfade stehen schon fest.
#[derive(Clone, Debug)]
pub enum Step {
    /// Für die Oberfläche: welche Aktion jetzt läuft
    Begin(String),
    Folder(String),
    /// Nur, wenn er leer ist
    DropFolder(String),
    /// Dateien aus einem Archiv oder aus einem Ordner
    Copy(Copy),
    Write { path: String, data: Vec<u8> },
    /// Liest eine Textdatei und ändert eine Zeile
    Ini { path: String, section: String, key: String, value: String, how: i32 },
    CopyFile { from: String, to: String, moves: bool },
    Delete(String),
    Secure { path: Option<String>, key: Option<Key>, rights: String },
    Set { key: Key, name: String, value: Value },
    /// Teile einer Liste in einem Wert: `new` kommt vorn oder hinten dazu, oder verschwindet
    Join { key: Key, name: String, new: Vec<String>, front: bool, remove: bool, separator: String, kind: u32 },
    Unset { key: Key, name: String },
    /// Zählt in `SharedDLLs`
    Count { key: Key, path: String, up: bool },
    MakeKey(Key),
    /// Mit allem darin
    DropKey(Key),
    /// Von unten nach oben, solange nichts mehr darin steht
    DropEmpty(Key),
    AddService(Service, bool),
    DropService(String),
    StartService(String, Vec<String>, bool),
    StopService(String, bool),
    /// Trägt eine Schrift ein oder aus. Ohne Namen steht er in der Datei.
    Font { path: String, title: String, key: Key, value: String, on: bool },
    /// Meldet eine Bibliothek an oder ab
    Register { path: String, on: bool, is_wide: bool },
    Call(Call),
    /// Nur beim Zurückrollen
    CallBack(Call),
    /// Erst, wenn alles gelungen ist
    CallLater(Call),
    News(News),
}
enum Undo {
    Delete(String),
    Rename(String, String),
    DropFolder(String),
    Folder(String),
    Set(Key, String, Value),
    Unset(Key, String),
    DropKey(Key),
    MakeKey(Key),
    Secure(Option<String>, Option<Key>, String),
    DropService(String),
    AddService(Service),
    ChangeService(Service),
    Start(String),
    Stop(String),
    Register { path: String, on: bool, is_wide: bool },
    Call(Call),
    News(News),
}
/// Alles, was eine Installation bisher verändert hat
#[derive(Default)]
pub struct Job {
    undo: Vec<Undo>,
    later: Vec<Call>,
    /// Alte Stände, die am Ende wegkönnen
    old: Vec<String>,
    folders: Vec<String>,
    scratch: Vec<String>,
    count: usize,
    /// Der Schlüssel, in den zuletzt etwas kam. Oft folgen Tausende Werte im selben.
    present: Option<Key>,
}
/// Diese Schlüssel gehören niemandem allein.
const SHARED: [&str; 14] = [r"SOFTWARE", r"SOFTWARE\Classes", r"SOFTWARE\Classes\CLSID", r"SOFTWARE\Classes\Interface", r"SOFTWARE\Classes\TypeLib", r"SOFTWARE\Classes\AppID", r"SOFTWARE\Microsoft", r"SOFTWARE\Microsoft\Windows",
    r"SOFTWARE\Microsoft\Windows\CurrentVersion", r"SOFTWARE\Microsoft\Windows NT", r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", r"SYSTEM\CurrentControlSet", r"SYSTEM\CurrentControlSet\Services", r"SOFTWARE\Policies"];
fn is_shared(key: &Key) -> bool {
    !key.path.contains('\\') || SHARED.iter().any(|path| same(path, &key.path)) || same(folder_of(&key.path), r"SOFTWARE\Microsoft\Windows\CurrentVersion\")
}
impl Job {
    /// Name für einen alten Stand, im selben Ordner. So bleibt es ein einfaches Umbenennen, und Fremde kommen nicht heran.
    fn aside(&mut self, path: &str) -> String {
        self.count += 1;
        format!("{}~nyu{:04}.alt", folder_of(path), self.count)
    }
    /// Eine Nummer für eine Datei, die nur diese Installation braucht, und nach ihr verschwindet
    pub fn scratch(&mut self) -> usize {
        self.count += 1;
        self.count
    }
    pub fn discard(&mut self, path: &str) {
        self.scratch.push(path.into());
    }
    fn clean(&mut self, world: &dyn World) {
        for path in core::mem::take(&mut self.scratch) {
            let _ = world.delete(&path);
        }
    }
    /// Alles mit `\` am Ende
    pub fn folder(&mut self, world: &dyn World, path: &str) -> Done {
        let path = path.trim_end_matches('\\');
        if path.len() <= 2 || world.look(path).is_some_and(|look| look.is_folder) {
            return Ok(());
        }
        self.folder(world, folder_of(path))?;
        world.make_folder(path)?;
        self.undo.push(Undo::DropFolder(path.into()));
        Ok(())
    }
    /// Räumt eine Datei zur Seite. Gibt es sie nicht, ist nichts zu tun.
    pub fn clear(&mut self, world: &dyn World, path: &str) -> Done {
        // Ohne Namen ist es keine Datei.
        if path.ends_with('\\') {
            return Err(123);
        }
        let Some(look) = world.look(path) else { return Ok(()) };
        if look.is_folder {
            return Err(5);
        }
        let aside = loop {
            let aside = self.aside(path);
            if world.look(&aside).is_none() {
                break aside;
            }
        };
        world.rename(path, &aside)?;
        self.undo.push(Undo::Rename(aside.clone(), path.into()));
        self.old.push(aside);
        Ok(())
    }
    /// Eine neue Datei an die Stelle der alten. Wer sie füllt, bekommt sie leer.
    pub fn create(&mut self, world: &dyn World, path: &str) -> Done<alloc::sync::Arc<dyn verbund::Source>> {
        self.folder(world, folder_of(path))?;
        self.clear(world, path)?;
        let file = world.create(path)?;
        self.undo.push(Undo::Delete(path.into()));
        Ok(file)
    }
    pub fn write(&mut self, world: &dyn World, path: &str, data: &[u8]) -> Done {
        self.create(world, path)?.write(0, data).map_err(|_| 112u32)
    }
    fn make_key(&mut self, world: &dyn World, key: &Key) -> Done {
        if self.present.as_ref() == Some(key) {
            return Ok(());
        }
        if world.keys(key).is_some() {
            self.present = Some(key.clone());
            return Ok(());
        }
        if let Some(parent) = key.parent() {
            self.make_key(world, &parent)?;
        }
        world.make_key(key)?;
        self.undo.push(Undo::DropKey(key.clone()));
        Ok(())
    }
    fn set(&mut self, world: &dyn World, key: &Key, name: &str, value: &Value) -> Done {
        self.make_key(world, key)?;
        let old = world.value(key, name);
        world.set(key, name, value)?;
        self.undo.push(match old {
            Some(old) => Undo::Set(key.clone(), name.into(), old),
            None => Undo::Unset(key.clone(), name.into()),
        });
        Ok(())
    }
    fn unset(&mut self, world: &dyn World, key: &Key, name: &str) -> Done {
        let Some(old) = world.value(key, name) else { return Ok(()) };
        world.unset(key, name)?;
        self.undo.push(Undo::Set(key.clone(), name.into(), old));
        Ok(())
    }
    fn drop_key(&mut self, world: &dyn World, key: &Key, depth: usize) -> Done {
        self.present = None;
        let Some(children) = world.keys(key).filter(|_| depth < 200) else { return Ok(()) };
        for child in children {
            self.drop_key(world, &key.child(&child), depth + 1)?;
        }
        for (name, _) in world.values(key) {
            self.unset(world, key, &name)?;
        }
        world.remove_key(key)?;
        self.undo.push(Undo::MakeKey(key.clone()));
        Ok(())
    }

    pub fn commit(&mut self, session: &mut Session) {
        // Was gelungen ist, bleibt auch dann, wenn der Abschluss einer eigenen Aktion scheitert.
        for call in core::mem::take(&mut self.later) {
            let _ = session.perform(&call, 18);
        }
        for path in core::mem::take(&mut self.old) {
            if session.world.delete(&path).is_err() {
                session.world.log(&format!("{path} bleibt liegen, die Datei ist in Benutzung."));
            }
        }
        for folder in core::mem::take(&mut self.folders) {
            let _ = session.world.remove_folder(folder.trim_end_matches('\\'));
        }
        self.undo.clear();
        self.clean(&*session.world.clone());
    }
    pub fn roll_back(&mut self, session: &mut Session) {
        let world = session.world.clone();
        self.later.clear();
        while let Some(undo) = self.undo.pop() {
            let about = match &undo {
                Undo::Delete(path) | Undo::Rename(_, path) | Undo::DropFolder(path) | Undo::Folder(path) | Undo::Register { path, .. } => path.clone(),
                Undo::Set(key, name, _) | Undo::Unset(key, name) => format!("{}\\{name}", key.path),
                Undo::DropKey(key) | Undo::MakeKey(key) => key.path.clone(),
                Undo::DropService(name) | Undo::Start(name) | Undo::Stop(name) => name.clone(),
                Undo::AddService(service) | Undo::ChangeService(service) => service.name.clone(),
                Undo::Call(call) => call.name.clone(),
                Undo::Secure(..) | Undo::News(_) => String::new(),
            };
            let done = match undo {
                Undo::Delete(path) => world.delete(&path),
                Undo::Rename(from, to) => world.rename(&from, &to),
                Undo::DropFolder(path) => world.remove_folder(&path),
                Undo::Folder(path) => world.make_folder(&path),
                Undo::Set(key, name, value) => world.set(&key, &name, &value),
                Undo::Unset(key, name) => world.unset(&key, &name),
                Undo::DropKey(key) => world.remove_key(&key),
                Undo::MakeKey(key) => world.make_key(&key),
                Undo::Secure(path, key, rights) => secure(&*world, path.as_deref(), key.as_ref(), &rights).map(drop),
                Undo::DropService(name) => world.remove_service(&name),
                Undo::AddService(service) => world.add_service(&service),
                Undo::ChangeService(service) => world.change_service(&service),
                Undo::Start(name) => world.start_service(&name, &[], true),
                Undo::Stop(name) => world.stop_service(&name, true),
                Undo::Register { path, on, is_wide } => register(session, &path, on, is_wide).map(drop),
                Undo::Call(call) => {
                    let _ = session.perform(&call, 17);
                    Ok(())
                }
                Undo::News(news) => {
                    world.news(news);
                    Ok(())
                }
            };
            if let Err(error) = done {
                world.log(&format!("Zurücknehmen ging nicht: {about} ({error})"));
            }
        }
        self.old.clear();
        self.clean(&*world);
    }
}
fn secure(world: &dyn World, path: Option<&str>, key: Option<&Key>, rights: &str) -> Done<String> {
    match (path, key) {
        (Some(path), _) => world.secure(Ok(path), rights),
        (_, Some(key)) => world.secure(Err(key), rights),
        _ => Ok(String::new()),
    }
}
/// Das macht `regsvr32`, in einem eigenen Prozess.
fn register(session: &Session, path: &str, on: bool, is_wide: bool) -> Done<u32> {
    let folder = session.get(if is_wide && session.is_set("System64Folder") { "System64Folder" } else { "SystemFolder" });
    session.world.run(&format!("\"{folder}regsvr32.exe\" /s {}\"{path}\"", if on { "" } else { "/u " }), folder_of(path), true)
}

impl Session {
    /// Ein Schritt für den zweiten Durchgang. Außerhalb davon geschieht er sofort.
    pub(super) fn step(&mut self, step: Step) {
        self.steps.push(step);
    }
    /// Führt aus, was bisher zusammenkam.
    pub(super) fn run_steps(&mut self) -> Flow {
        let steps = core::mem::take(&mut self.steps);
        let total = steps.len() as i32;
        let progress = |parts: &[i32]| Record::of(parts.iter().map(|&part| Field::Int(part)).collect());
        self.world.message(PROGRESS, &progress(&[0, total, 0, 0]), "");
        for step in steps {
            self.one(step)?;
            if self.world.message(PROGRESS, &progress(&[2, 1, 0, 0]), "") == super::CANCEL {
                return Err(Stop::CANCELED);
            }
        }
        Ok(())
    }
    pub(super) fn finish(&mut self) -> Flow {
        // Rechte erst, wenn alle Dateien da sind
        let lasting = core::mem::take(&mut self.lasting);
        self.steps.extend(lasting);
        let done = self.run_steps();
        self.in_script = false;
        done
    }
    fn one(&mut self, step: Step) -> Flow {
        let world = self.world.clone();
        let job = self.job.clone();
        // Eigene Aktionen fragen zurück und dürfen den Auftrag nicht gesperrt finden.
        if let Step::Call(call) = step {
            job.borrow_mut().present = None;
            return self.perform(&call, 16);
        }
        let mut job = job.borrow_mut();
        let failed = |number: u32, what: &str, error: u32| self.error(number, &[what, &error.to_string()]);
        match step {
            Step::Begin(name) => {
                let record = Record::of([&*name, &self.about(&name).0, ""].into_iter().map(Field::text).collect());
                world.message(super::ACTION_START, &record, &name);
            }
            Step::Folder(path) => job.folder(&*world, &path).map_err(|error| failed(1303, &path, error))?,
            Step::DropFolder(path) => {
                let path = path.trim_end_matches('\\');
                if world.look(path).is_some_and(|look| look.is_folder) {
                    if world.list(path).is_empty() {
                        world.remove_folder(path).map_err(|error| failed(1303, path, error))?;
                        job.undo.push(Undo::Folder(path.into()));
                    } else {
                        // Vielleicht liegt nur noch ein alter Stand darin.
                        job.folders.push(path.into());
                    }
                }
            }
            Step::Copy(copy) => self.copy(&mut job, copy)?,
            Step::Write { path, data } => job.write(&*world, &path, &data).map_err(|error| failed(1304, &path, error))?,
            Step::Ini { path, section, key, value, how } => {
                let old = world.open(&path).ok().and_then(|file| super::files::whole(&*file, 1 << 24)).unwrap_or_default();
                if let Some(new) = super::files::ini(&old, &section, &key, &value, how) {
                    // Steht nichts mehr darin, geht auch die Datei.
                    let done = if new.is_empty() { job.clear(&*world, &path) } else { job.write(&*world, &path, &new) };
                    done.map_err(|error| failed(1304, &path, error))?;
                }
            }
            Step::CopyFile { from, to, moves } => {
                if let Ok(file) = world.open(&from) {
                    let new = job.create(&*world, &to).map_err(|error| failed(1310, &to, error))?;
                    super::files::pour(&*file, &*new).map_err(|error| failed(1304, &to, error))?;
                    drop(file);
                    if moves {
                        job.clear(&*world, &from).map_err(|error| failed(1306, &from, error))?;
                    }
                }
            }
            Step::Delete(path) => {
                if is_safe(&path) {
                    job.clear(&*world, &path).map_err(|error| failed(1306, &path, error))?;
                }
            }
            Step::Secure { path, key, rights } => {
                let old = secure(&*world, path.as_deref(), key.as_ref(), &rights).map_err(|error| failed(1402, path.as_deref().unwrap_or("Rechte"), error))?;
                job.undo.push(Undo::Secure(path, key, old));
            }
            Step::Set { key, name, value } => job.set(&*world, &key, &name, &value).map_err(|error| self.error(1406, &[&name, &key.path, &error.to_string()]))?,
            Step::Join { key, name, new, front, remove, separator, kind } => {
                let old = world.value(&key, &name);
                let mut parts: Vec<String> = match &old {
                    Some(value) if value.kind == super::world::MULTI => value.to_texts(),
                    Some(value) => value.to_text().unwrap_or_default().split(&separator).filter(|part| !part.is_empty()).map(String::from).collect(),
                    None => Vec::new(),
                };
                // Was schon dasteht, steht danach nur einmal da.
                parts.retain(|part| !new.iter().any(|new| same(new, part)));
                if !remove {
                    let at = if front { 0 } else { parts.len() };
                    parts.splice(at..at, new);
                }
                let kind = old.as_ref().map_or(kind, |old| old.kind);
                let value = match kind {
                    super::world::MULTI => Value::multi(&parts),
                    kind => Value { kind, ..Value::text(&parts.join(&separator)) },
                };
                let done = if parts.is_empty() && remove { job.unset(&*world, &key, &name) } else if old.as_ref() == Some(&value) { Ok(()) } else { job.set(&*world, &key, &name, &value) };
                done.map_err(|error| self.error(1406, &[&name, &key.path, &error.to_string()]))?;
            }
            Step::Unset { key, name } => job.unset(&*world, &key, &name).map_err(|error| failed(1402, &key.path, error))?,
            Step::Count { key, path, up } => {
                let count = world.value(&key, &path).and_then(|value| value.to_number()).unwrap_or(0);
                let done = match if up { count.saturating_add(1) } else { count.saturating_sub(1) } {
                    0 => job.unset(&*world, &key, &path),
                    count => job.set(&*world, &key, &path, &Value::number(count)),
                };
                done.map_err(|error| failed(1402, &key.path, error))?;
            }
            Step::MakeKey(key) => job.make_key(&*world, &key).map_err(|error| failed(1402, &key.path, error))?,
            Step::DropKey(key) => {
                if is_shared(&key) {
                    world.log(&format!("{} bleibt, der Schlüssel gehört allen.", key.path));
                } else {
                    job.drop_key(&*world, &key, 0).map_err(|error| failed(1402, &key.path, error))?;
                }
            }
            Step::DropEmpty(key) => {
                job.present = None;
                let mut at = Some(key);
                while let Some(key) = at.filter(|key| !is_shared(key) && world.keys(key).is_some_and(|keys| keys.is_empty()) && world.values(key).is_empty()) {
                    world.remove_key(&key).map_err(|error| failed(1402, &key.path, error))?;
                    at = key.parent();
                    job.undo.push(Undo::MakeKey(key));
                }
            }
            Step::AddService(service, vital) => {
                let done = match world.service(&service.name) {
                    Some((old, _)) => world.change_service(&service).map(|()| job.undo.push(Undo::ChangeService(old))),
                    None => world.add_service(&service).map(|()| job.undo.push(Undo::DropService(service.name.clone()))),
                };
                if let Err(error) = done {
                    let stop = failed(1923, &service.name, error);
                    if vital {
                        return Err(stop);
                    }
                }
            }
            Step::DropService(name) => {
                if let Some((old, is_running)) = world.service(&name) {
                    if is_running {
                        world.stop_service(&name, true).map_err(|error| failed(1921, &name, error))?;
                        job.undo.push(Undo::Start(name.clone()));
                    }
                    world.remove_service(&name).map_err(|error| failed(1922, &name, error))?;
                    job.undo.push(Undo::AddService(old));
                }
            }
            Step::StartService(name, words, wait) => {
                if !world.service(&name).is_some_and(|service| service.1) {
                    match world.start_service(&name, &words, wait) {
                        Ok(()) => job.undo.push(Undo::Stop(name)),
                        // Ohne Warten ist es kein Fehler.
                        Err(error) if wait => return Err(failed(1920, &name, error)),
                        Err(error) => self.warn(1920, &[&name, &error.to_string()]),
                    }
                }
            }
            Step::StopService(name, wait) => {
                if world.service(&name).is_some_and(|service| service.1) {
                    match world.stop_service(&name, wait) {
                        Ok(()) => job.undo.push(Undo::Start(name)),
                        Err(error) if wait => return Err(failed(1921, &name, error)),
                        Err(error) => self.warn(1921, &[&name, &error.to_string()]),
                    }
                }
            }
            Step::Font { path, title, key, value, on } => {
                let title = if title.is_empty() { self.font_title(&path) } else { Some(title) };
                if on {
                    let Some(title) = title else { return Err(failed(1309, &path, 13)) };
                    job.set(&*world, &key, &title, &Value::text(&value)).map_err(|error| failed(1402, &key.path, error))?;
                } else {
                    for (name, _) in world.values(&key).into_iter().filter(|(_, old)| old.to_text().is_some_and(|old| same(&old, &value))) {
                        job.unset(&*world, &key, &name).map_err(|error| failed(1402, &key.path, error))?;
                    }
                }
            }
            Step::Register { path, on, is_wide } => {
                drop(job);
                match register(self, &path, on, is_wide) {
                    Ok(0) => self.job.borrow_mut().undo.push(Undo::Register { path, on: !on, is_wide }),
                    // Windows fragt hier nach, ohne Oberfläche geht es weiter.
                    Ok(error) | Err(error) => self.warn(1904, &[&path, &error.to_string()]),
                }
            }
            Step::Call(_) => {}
            Step::CallBack(call) => job.undo.push(Undo::Call(call)),
            Step::CallLater(call) => job.later.push(call),
            Step::News(news) => {
                world.news(news);
                job.undo.insert(0, Undo::News(news));
            }
        }
        Ok(())
    }
}
