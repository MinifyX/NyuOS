// SPDX-License-Identifier: GPL-2.0-or-later
//! Das Ereignisprotokoll: was in einem Eintrag steht, wie viele bleiben und die Datei, in der sie liegen.
//!
//! Kennt weder Kernel noch Uhr, so laufen die Tests auf jedem Rechner. Kernel, Admin Center und `advapi32` lesen dasselbe Format:
//! je Eintrag eine Zeile UTF-8, die Felder mit Tabulator getrennt. Sätze stehen nicht darin, nur Nummern und Angaben. Was sie
//! bedeuten, sagt `kind`.
#![cfg_attr(not(test), no_std)]
extern crate alloc;

#[cfg(test)]
mod tests;

use alloc::{collections::VecDeque, format, string::String, sync::Arc, vec::Vec};

/// Was der Kernel und die Dienstverwaltung melden
pub const SYSTEM: u32 = 0;
/// Anmeldungen, Konten, vergebene Rechte. Das sehen nur Administratoren.
pub const SECURITY: u32 = 1;
/// Was Programme mit `ReportEvent` schreiben
pub const PROGRAMS: u32 = 2;
/// Welche Programme jemand gestartet hat. Eigener Platz, sonst verdrängte es die Fehler.
pub const RUNS: u32 = 3;
pub const CHANNELS: usize = 4;

/// Dieselben Zahlen wie `EVENTLOG_ERROR_TYPE` und die übrigen
pub const ERROR: u32 = 1;
pub const WARNING: u32 = 2;
pub const INFORMATION: u32 = 4;
pub const AUDIT_SUCCESS: u32 = 8;
pub const AUDIT_FAILURE: u32 = 16;

/// Nummern der Einträge, die NyuOS selbst schreibt, und welche Texte dazugehören
pub mod kind {
    /// ohne Texte
    pub const STARTED: u32 = 1;
    /// „aus“ oder „neu“
    pub const ENDED: u32 = 2;
    /// Beim letzten Mal ging der PC aus, ohne herunterzufahren.
    pub const UNEXPECTED: u32 = 3;
    /// Name, Fehler, Stelle, Adresse (oder leer), Bit, Prozessnummer
    pub const CRASHED: u32 = 10;
    /// Name, Prozessnummer
    pub const RUN: u32 = 11;
    /// Name, Prozessnummer, Ergebnis
    pub const LEFT: u32 = 12;
    /// Konto
    pub const SIGNED_IN: u32 = 20;
    pub const WRONG_PASSWORD: u32 = 21;
    /// Zu viele falsche Kennwörter, jetzt heißt es warten.
    pub const LOCKED_OUT: u32 = 22;
    /// Ohne Texte. Der Name könnte ein Kennwort im falschen Feld sein.
    pub const UNKNOWN_NAME: u32 = 23;
    pub const SIGNED_OUT: u32 = 24;
    pub const UNLOCKED: u32 = 25;
    /// Name auf der Karte, wer es bestätigt hat
    pub const GRANTED: u32 = 26;
    /// Name auf der Karte
    pub const REFUSED: u32 = 27;
    /// Welches Protokoll
    pub const CLEARED: u32 = 28;
    /// Konto
    pub const ACCOUNT_ADDED: u32 = 30;
    /// Alter und neuer Name
    pub const ACCOUNT_RENAMED: u32 = 31;
    pub const ACCOUNT_ADMIN: u32 = 32;
    pub const ACCOUNT_USER: u32 = 33;
    pub const ACCOUNT_PASSWORD: u32 = 34;
    pub const ACCOUNT_REMOVED: u32 = 35;
    /// Neu, geändert oder entfernt
    pub const ACCOUNT_PIN: u32 = 36;
    /// Von Hand gestellt, um so viele Millisekunden
    pub const CLOCK_SET: u32 = 40;
    /// Abgeglichen, um so viele Millisekunden
    pub const CLOCK_SYNCED: u32 = 41;
    pub const CLOCK_FAILED: u32 = 42;
    /// Fehler
    pub const DISK_UNREADABLE: u32 = 50;
    pub const DISK_UNSAVED: u32 = 51;
    /// Dienste: Name, angezeigter Name
    pub const SERVICE_RUNNING: u32 = 60;
    pub const SERVICE_STOPPED: u32 = 61;
    /// dazu die Fehlernummer
    pub const SERVICE_CRASHED: u32 = 62;
    pub const SERVICE_FAILED: u32 = 63;
    pub const SERVICE_ADDED: u32 = 64;
    pub const SERVICE_REMOVED: u32 = 65;
    /// dazu die neue Startart als Zahl
    pub const SERVICE_START: u32 = 66;
    /// Nach einem Absturz neu gestartet
    pub const SERVICE_AGAIN: u32 = 67;
    /// Die Dienstverwaltung selbst
    pub const MANAGER_CRASHED: u32 = 68;
    /// Virenschutz: ein- und ausgeschaltet, startet nicht (Fehler), abgestürzt
    pub const SHIELD_ON: u32 = 70;
    pub const SHIELD_OFF: u32 = 71;
    pub const SHIELD_FAILED: u32 = 72;
    pub const SHIELD_CRASHED: u32 = 73;
    /// Datei, an der er scheitert
    pub const SHIELD_SKIPPED: u32 = 74;
    /// Name des Funds, Datei, wobei und was geschah, siehe `nt::shield`
    pub const THREAT: u32 = 75;
    /// Name des Funds, Datei
    pub const THREAT_RESTORED: u32 = 76;
    pub const THREAT_DELETED: u32 = 77;
    /// Programm und Datei: Es durfte in einem geschützten Ordner nichts ändern.
    pub const FOLDER_GUARDED: u32 = 78;
    /// Der PC heißt anders: alter und neuer Name
    pub const RENAMED: u32 = 80;
    /// Anzeichen fürs Mithören. Zwei Router: Adresse, beide Karten
    pub const TWO_ROUTERS: u32 = 81;
    /// Adresse, alte und neue Karte
    pub const OTHER_ROUTER: u32 = 82;
    /// Zwei Server, die Adressen verteilen
    pub const TWO_SERVERS: u32 = 83;
    /// Neuer Nameserver, vorherige
    pub const OTHER_NAMES: u32 = 84;
    /// Vermittler für Webseiten, und wer ihn verlangt: `netz` oder `pc`
    pub const PROXY: u32 = 85;
    /// Name des Stammzertifikats
    pub const NEW_ROOT: u32 = 86;
}

/// So viel Text und so viele Bytes nimmt ein Eintrag höchstens auf.
pub const MOST_TEXT: usize = 32 << 10;
pub const MOST_DATA: usize = 1 << 10;
/// Aus so vielen Texten besteht er höchstens.
pub const MOST_TEXTS: usize = 256;
/// So viele Einträge und so viele Bytes bleiben je Protokoll.
pub const MOST_ENTRIES: usize = 1000;
pub const MOST_BYTES: usize = 384 << 10;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    pub number: u32,
    /// In 100 ns seit 1601
    pub time: u64,
    pub level: u32,
    pub id: u32,
    pub category: u32,
    /// Kennung dessen, für den es geschah, und wie er damals hieß
    pub user: String,
    pub account: String,
    pub source: String,
    /// Welches Programm es wirklich war. Das trägt der Kernel ein.
    pub program: String,
    pub data: Vec<u8>,
    pub texts: Vec<String>,
    /// Hat das Programm den Benutzer selbst genannt? Nur dann gibt ihn `ReadEventLog` heraus.
    pub named: bool,
}

fn escape(to: &mut String, text: &str) {
    for c in text.chars() {
        match c {
            '\\' => to.push_str("\\\\"),
            '\t' => to.push_str("\\t"),
            '\n' => to.push_str("\\n"),
            '\r' => to.push_str("\\r"),
            c => to.push(c),
        }
    }
}
fn plain(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut all = text.chars();
    while let Some(c) = all.next() {
        result.push(match c {
            '\\' => match all.next() {
                Some('t') => '\t',
                Some('n') => '\n',
                Some('r') => '\r',
                Some(other) => other,
                None => break,
            },
            c => c,
        });
    }
    result
}

impl Entry {
    /// So viel Platz braucht er ungefähr in der Datei.
    pub fn size(&self) -> usize {
        64 + self.user.len() + self.account.len() + self.source.len() + self.program.len() + 2 * self.data.len() + self.texts.iter().map(|text| text.len() + 1).sum::<usize>()
    }
    pub fn write(&self, to: &mut String) {
        *to += &format!("{}\t{}\t{}\t{}\t{}\t{}\t", self.number, self.time, self.level, self.id, self.category, u8::from(self.named));
        for text in [&self.user, &self.account, &self.source, &self.program] {
            escape(to, text);
            to.push('\t');
        }
        for byte in &self.data {
            for half in [byte >> 4, byte & 15] {
                to.push(char::from(b"0123456789abcdef"[usize::from(half)]));
            }
        }
        for text in &self.texts {
            to.push('\t');
            escape(to, text);
        }
        to.push('\n');
    }
    pub fn read(line: &str) -> Option<Self> {
        let mut parts = line.split('\t');
        let mut number = || parts.next()?.parse::<u64>().ok();
        let (own, time, level, id, category, named) = (number()?, number()?, number()?, number()?, number()?, number()?);
        let [user, account, source, program] = [parts.next()?, parts.next()?, parts.next()?, parts.next()?].map(plain);
        let half = |byte: u8| char::from(byte).to_digit(16).map(|value| value as u8);
        let hex = parts.next()?.as_bytes();
        let data = hex.chunks(2).map(|pair| Some(half(pair[0])? << 4 | half(*pair.get(1)?)?)).collect::<Option<Vec<u8>>>()?;
        let small = |value: u64| u32::try_from(value).ok();
        Some(Entry { number: small(own)?, time, level: small(level)?, id: small(id)?, category: small(category)?, named: named != 0, user, account, source, program, data,
            texts: parts.map(plain).collect() })
    }
}

/// Alle Einträge aus einem Text, älteste zuerst. Beschädigte Zeilen fehlen.
pub fn read_all(text: &str) -> Vec<Entry> {
    text.lines().filter_map(Entry::read).collect()
}

/// Ein Protokoll. Ist es voll, fällt das Älteste weg.
#[derive(Default)]
pub struct Log {
    entries: VecDeque<Arc<Entry>>,
    bytes: usize,
    last: u32,
}
impl Log {
    pub const fn new() -> Self {
        Log { entries: VecDeque::new(), bytes: 0, last: 0 }
    }
    pub fn read(text: &str) -> Self {
        let mut log = Log::new();
        for entry in read_all(text) {
            // Nur aufsteigend, sonst fände niemand sich darin zurecht.
            if entry.number > log.last {
                log.keep(entry);
            }
        }
        log
    }
    fn keep(&mut self, entry: Entry) {
        self.last = entry.number;
        self.bytes += entry.size();
        self.entries.push_back(Arc::new(entry));
        while self.entries.len() > MOST_ENTRIES || self.bytes > MOST_BYTES {
            self.drop_one();
        }
    }
    /// Füllt ein Programm mehr als die Hälfte, geht sein eigener ältester Eintrag. So verdrängt keins, was andere gemeldet haben.
    fn drop_one(&mut self) {
        let newest = self.entries.back().map(|entry| entry.clone());
        let loud = newest.filter(|new| {
            let own: usize = self.entries.iter().filter(|entry| entry.program == new.program).map(|entry| entry.size()).sum();
            !new.program.is_empty() && own > self.bytes / 2
        });
        let at = loud.and_then(|new| self.entries.iter().position(|entry| entry.program == new.program)).unwrap_or(0);
        if let Some(old) = self.entries.remove(at) {
            self.bytes -= old.size();
        }
    }
    /// Vergibt die Nummer.
    pub fn add(&mut self, mut entry: Entry) {
        // Nach vier Milliarden Einträgen fängt es von vorn an.
        if self.last == u32::MAX {
            self.clear();
            self.last = 0;
        }
        entry.number = self.last + 1;
        self.keep(entry);
    }
    /// Die Nummern laufen weiter, daran merkt ein Leser, dass etwas fehlt.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.bytes = 0;
    }
    pub fn all(&self) -> Vec<Arc<Entry>> {
        self.entries.iter().cloned().collect()
    }
    pub fn newest(&self) -> Option<&Entry> {
        self.entries.back().map(|entry| &**entry)
    }
}
pub fn write(entries: &[Arc<Entry>]) -> String {
    let mut text = String::with_capacity(entries.iter().map(|entry| entry.size()).sum());
    entries.iter().for_each(|entry| entry.write(&mut text));
    text
}
