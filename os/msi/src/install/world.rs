// SPDX-License-Identifier: GPL-2.0-or-later
//! Alles, was eine Installation vom Rechner braucht. In NyuOS steckt dahinter Windows, in den Tests ein Rechner, den es nur im Speicher gibt.
use crate::{calls::{Answer, Ask}, Record};
use alloc::{string::String, sync::Arc, vec::Vec};
use verbund::Source;

/// Der Fehler ist die Zahl, die Windows dafür hat.
pub type Done<T = ()> = core::result::Result<T, u32>;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Hive {
    Classes,
    User,
    Machine,
    Users,
}
/// Ein Schlüssel der Registry. `wide`: so, wie ihn Programme mit 64 Bit sehen
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Key {
    pub hive: Hive,
    pub path: String,
    pub wide: bool,
}
impl Key {
    pub fn new(hive: Hive, path: &str, wide: bool) -> Key {
        Key { hive, path: path.trim_matches('\\').into(), wide }
    }
    pub fn child(&self, name: &str) -> Key {
        Key { path: [&self.path, "\\", name].concat(), ..self.clone() }
    }
    pub fn parent(&self) -> Option<Key> {
        self.path.rsplit_once('\\').map(|(path, _)| Key { path: path.into(), ..self.clone() })
    }
}
pub const TEXT: u32 = 1;
pub const EXPAND: u32 = 2;
pub const BINARY: u32 = 3;
pub const NUMBER: u32 = 4;
pub const MULTI: u32 = 7;
/// Ein Wert, so wie er in der Registry steht
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Value {
    pub kind: u32,
    pub data: Vec<u8>,
}
fn wide(text: &str) -> impl Iterator<Item = u8> + '_ {
    text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes)
}
impl Value {
    pub fn text(text: &str) -> Value {
        Value { kind: TEXT, data: wide(text).collect() }
    }
    pub fn expand(text: &str) -> Value {
        Value { kind: EXPAND, ..Value::text(text) }
    }
    pub fn number(number: u32) -> Value {
        Value { kind: NUMBER, data: number.to_le_bytes().into() }
    }
    pub fn multi(texts: &[String]) -> Value {
        Value { kind: MULTI, data: texts.iter().filter(|text| !text.is_empty()).flat_map(|text| wide(text)).chain([0, 0]).collect() }
    }
    pub fn to_texts(&self) -> Vec<String> {
        let units: Vec<u16> = self.data.as_chunks().0.iter().map(|&two| u16::from_le_bytes(two)).collect();
        units.split(|&unit| unit == 0).map(String::from_utf16_lossy).filter(|text| !text.is_empty()).collect()
    }
    /// Nur bei Text
    pub fn to_text(&self) -> Option<String> {
        matches!(self.kind, TEXT | EXPAND).then(|| self.to_texts().into_iter().next().unwrap_or_default())
    }
    pub fn to_number(&self) -> Option<u32> {
        if self.kind == NUMBER { self.data.get(..4)?.try_into().ok().map(u32::from_le_bytes) } else { None }
    }
}
/// Was über eine Datei oder einen Ordner bekannt ist. Zeiten wie bei FILETIME
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Look {
    pub size: u64,
    pub is_folder: bool,
    pub attributes: u32,
    pub created: u64,
    pub changed: u64,
}
/// Ein Dienst, wie er in der Dienstverwaltung steht
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Service {
    pub name: String,
    pub display: String,
    pub kind: u32,
    pub start: u32,
    pub error: u32,
    pub command: String,
    pub group: String,
    pub needs: Vec<String>,
    pub account: String,
    pub password: String,
    pub description: String,
}
/// Worauf andere Programme achten
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum News {
    Environment,
    Fonts,
    Endings,
}
/// Alle Funktionen gehen mit `&self`, denn während eine eigene Aktion läuft, fragt sie zurück.
pub trait World {
    fn look(&self, path: &str) -> Option<Look>;
    /// Fassung und Sprachen einer Programmdatei
    fn version(&self, path: &str) -> Option<([u16; 4], Vec<u32>)>;
    fn list(&self, folder: &str) -> Vec<String>;
    fn open(&self, path: &str) -> Done<Arc<dyn Source>>;
    /// Eine neue Datei. Gibt es sie schon, ist das ein Fehler.
    fn create(&self, path: &str) -> Done<Arc<dyn Source>>;
    fn set_look(&self, path: &str, attributes: u32, changed: Option<u64>) -> Done;
    fn make_folder(&self, path: &str) -> Done;
    /// Nur leere
    fn remove_folder(&self, path: &str) -> Done;
    fn rename(&self, from: &str, to: &str) -> Done;
    fn delete(&self, path: &str) -> Done;
    /// Freier Platz auf einem Laufwerk
    fn free(&self, drive: &str) -> u64;
    /// Rechte an einem Ordner, einer Datei oder einem Schlüssel, geschrieben wie `D:(A;;GA;;;BA)`. Liefert die alten
    fn secure(&self, target: Result<&str, &Key>, rights: &str) -> Done<String>;

    /// `None`, wenn es den Schlüssel nicht gibt
    fn keys(&self, key: &Key) -> Option<Vec<String>>;
    fn values(&self, key: &Key) -> Vec<(String, Value)>;
    fn value(&self, key: &Key, name: &str) -> Option<Value>;
    /// Einen Schlüssel, dessen Eltern es gibt
    fn make_key(&self, key: &Key) -> Done;
    fn remove_key(&self, key: &Key) -> Done;
    fn set(&self, key: &Key, name: &str, value: &Value) -> Done;
    fn unset(&self, key: &Key, name: &str) -> Done;

    /// Dazu, ob er läuft
    fn service(&self, name: &str) -> Option<(Service, bool)>;
    fn add_service(&self, service: &Service) -> Done;
    fn change_service(&self, service: &Service) -> Done;
    fn remove_service(&self, name: &str) -> Done;
    fn start_service(&self, name: &str, arguments: &[String], wait: bool) -> Done;
    fn stop_service(&self, name: &str, wait: bool) -> Done;

    /// Startet ein Programm. Die Zahl ist sein Ende, ohne Warten 0.
    fn run(&self, line: &str, folder: &str, wait: bool) -> Done<u32>;
    /// Ruft eine Funktion einer Bibliothek in einem eigenen Prozess und beantwortet solange, was sie wissen will.
    fn call(&self, path: &str, function: &str, serve: &mut dyn FnMut(Ask) -> Answer) -> Done<u32>;

    /// Ordner und Angaben, die Eigenschaften werden: Name und Wert
    fn facts(&self) -> Vec<(String, String)>;
    fn environment(&self, name: &str) -> String;
    fn news(&self, what: News);
    /// Ein Ordner, in den nur schreibt, wer auch installieren darf. `None`: so einen gibt es hier nicht
    fn work_folder(&self) -> Option<String>;
    /// Kennung des Benutzers, `S-1-5-…`
    fn user(&self) -> String;
    fn is_admin(&self) -> bool;
    fn now(&self) -> u64;
    /// Das Datum als `JJJJMMTT`
    fn today(&self) -> String;
    fn message(&self, kind: u32, record: &Record, text: &str) -> i32;
    fn log(&self, line: &str);
}
