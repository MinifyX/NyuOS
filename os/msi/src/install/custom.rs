// SPDX-License-Identifier: GPL-2.0-or-later
//! Eigene Aktionen eines Pakets: Bibliotheken, Programme, Eigenschaften und Ordner. Eine Bibliothek läuft immer in einem eigenen Prozess. Der
//! hat dieselben Rechte wie die Installation, kann sie aber nicht mit in den Abgrund reißen.
//!
//! Skripte führt NyuOS nicht aus, und ein Paket im Paket installiert es auch nicht. Beides beendet die Installation mit einer Meldung, außer
//! das Paket kommt nach eigener Angabe ohne aus.
use super::{execute::Step, folder_of, Flow, Limited, Session, Stop, ERROR};
use crate::{code, Record};
use alloc::{format, string::{String, ToString}};

const GO_ON: i32 = 0x40;
const NO_WAIT: i32 = 0x80;
const ONCE: i32 = 0x100;
const LATER: i32 = 0x400;
const HIDDEN: i32 = 0x2000;

#[derive(Clone, Debug)]
pub enum What {
    /// Bibliothek und Funktion
    Function { path: String, name: String },
    /// Befehlszeile und Ordner
    Program { line: String, folder: String },
    Refused { number: u32 },
}
#[derive(Clone, Debug)]
pub struct Call {
    pub name: String,
    pub what: What,
    /// Nur für Aufgeschobenes: der Text, den sie sieht
    pub data: String,
    goes_on: bool,
    waits: bool,
    hidden: bool,
}
impl Session {
    pub(super) fn custom(&mut self, name: &str, row: &Record) -> Flow {
        let (kind, source, target) = (row.get(1).to_int().unwrap_or(0), row.text(2), row.text(3));
        // Einmal je Ablauf: In dem stehen wir immer nur einmal, aber eine andere Aktion kann sie schon gerufen haben.
        if kind & LATER == 0 && kind & ONCE != 0 && !self.ran.insert(name.into()) {
            return Ok(());
        }
        let base = kind & 0x3f;
        // Diese drei gehen sofort und ohne Prozess.
        match base {
            19 => {
                let own = target.parse::<u32>().ok().and_then(|number| self.rows("SELECT `Message` FROM `Error` WHERE `Error`=?", &[&number.to_string()]).first().map(|row| row.text(1)));
                let text = self.text(&own.unwrap_or(target));
                self.world.log(&format!("{name}: {text}"));
                let mut record = Record::new(0);
                record.set(0, crate::Field::text(&text));
                self.world.message(ERROR, &record, &text);
                return Err(Stop::FAILED);
            }
            35 => {
                let path = self.text(&target);
                return if self.set_path(&source, &path) { Ok(()) } else { Err(self.error(1324, &[&path])) };
            }
            51 => {
                let value = self.text(&target);
                self.set(&self.text(&source), &value);
                // Eine Eigenschaft kann ein Ordner sein.
                if self.selected && self.folders.contains_key(&source) && !value.is_empty() && !self.set_path(&source, &value) {
                    return Err(self.error(1324, &[&value]));
                }
                return Ok(());
            }
            _ => {}
        }
        let what = self.what(name, base, &source, &target)?;
        let call = Call { name: name.into(), what, data: if kind & LATER != 0 { self.get(name) } else { String::new() }, goes_on: kind & GO_ON != 0, waits: kind & NO_WAIT == 0, hidden: kind & HIDDEN != 0 };
        if kind & LATER == 0 {
            return self.perform(&call, 0);
        }
        if !self.in_script {
            return Err(self.error(2762, &[name, "Aufgeschoben geht nur zwischen InstallInitialize und InstallFinalize."]));
        }
        self.step(match kind & 0x300 {
            0x100 => Step::CallBack(call),
            0x200 => Step::CallLater(call),
            _ => Step::Call(call),
        });
        Ok(())
    }
    /// Legt eine Datei aus der Tabelle `Binary` in den Arbeitsordner.
    fn binary(&mut self, name: &str) -> Flow<String> {
        let data = self.database.borrow().stream(&format!("Binary.{name}"));
        let data = data.ok_or_else(|| self.error(2762, &[name, "Die Datei fehlt im Paket."]))?;
        // Für alle nur dort, wo kein gewöhnliches Programm die Datei noch austauschen kann
        let folder = match self.world.work_folder() {
            Some(folder) => folder,
            None if self.world.is_admin() => return Err(self.error(1303, &["Installer", "5"])),
            None => self.get("TempFolder"),
        };
        let number = self.job.borrow_mut().scratch();
        let path = format!("{folder}msi{number:04}{}", if data.starts_with(b"MZ") { ".tmp" } else { ".dat" });
        let world = self.world.clone();
        let _ = world.delete(&path);
        let failed = |error: u32| self.error(1310, &[&path, &error.to_string()]);
        let file = world.create(&path).map_err(failed)?;
        file.write(0, &data).map_err(|_| failed(112))?;
        self.job.borrow_mut().discard(&path);
        Ok(path)
    }
    fn what(&mut self, name: &str, base: i32, source: &str, target: &str) -> Flow<What> {
        let program = |path: String, words: String, folder: String| What::Program { line: format!("\"{}\" {words}", path.trim_matches('"')), folder };
        Ok(match base {
            1 => What::Function { path: self.binary(source)?, name: target.into() },
            2 => {
                let path = self.binary(source)?;
                let folder = folder_of(&path).to_string();
                program(path, self.text(target), folder)
            }
            17 | 18 => {
                let path = self.file_path(source).ok_or_else(|| self.error(2762, &[name, "Die Datei fehlt in der Tabelle File."]))?;
                match base {
                    17 => What::Function { path, name: target.into() },
                    _ => {
                        let folder = folder_of(&path).to_string();
                        program(path, self.text(target), folder)
                    }
                }
            }
            34 => What::Program { line: self.text(target), folder: if source.is_empty() { String::new() } else { self.path(source) } },
            50 => program(self.get(source), self.text(target), String::new()),
            5 | 6 | 21 | 22 | 37 | 38 | 53 | 54 => What::Refused { number: 1720 },
            _ => What::Refused { number: 2762 },
        })
    }
    /// Führt sie aus. `mode`: 0 sofort, sonst wie bei `MsiGetMode`
    pub(super) fn perform(&mut self, call: &Call, mode: i64) -> Flow {
        let world = self.world.clone();
        match &call.what {
            What::Refused { number } => {
                let words: &[&str] = if *number == 1720 { &[&call.name] } else { &[&call.name, "Pakete in Paketen gehen nicht."] };
                self.warn(*number, words);
            }
            What::Function { path, name } => {
                world.log(&format!("{}: {name} in {path}", call.name));
                let old = self.limited.take();
                if mode != 0 {
                    self.limited = Some(Limited { data: call.data.clone(), mode });
                }
                let done = world.call(path, name, &mut |ask| self.answer(&ask));
                self.limited = old;
                // Was sie offen gelassen hat
                self.store = crate::calls::Store::new();
                match done {
                    Ok(code::SUCCESS) => return Ok(()),
                    Ok(code::NO_MORE_ITEMS) => return Err(Stop::Enough),
                    Ok(code::USER_EXIT) => return Err(Stop::CANCELED),
                    Ok(code) => world.log(&format!("{} endete mit {code}.", call.name)),
                    Err(error) => self.warn(if error == 127 { 1723 } else { 1721 }, &[&call.name, name, &error.to_string()]),
                }
            }
            What::Program { line, folder } => {
                world.log(&format!("{}: {}", call.name, if call.hidden { "(verborgen)" } else { line }));
                match world.run(line, folder, call.waits) {
                    Ok(0) => return Ok(()),
                    Ok(code) => self.warn(1722, &[&call.name, if call.hidden { "" } else { line }, &code.to_string()]),
                    Err(error) => self.warn(1721, &[&call.name, if call.hidden { "" } else { line }, &error.to_string()]),
                }
            }
        }
        if call.goes_on {
            world.log(&format!("{}: Es geht trotzdem weiter.", call.name));
            return Ok(());
        }
        Err(Stop::FAILED)
    }
}
