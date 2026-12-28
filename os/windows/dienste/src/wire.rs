// SPDX-License-Identifier: GPL-2.0-or-later
//! So reden `advapi32` und die Dienstverwaltung miteinander: eine Nachricht hin, eine zurück. Jeder offene Dienst ist eine
//! eigene Verbindung. Endet das Programm, ist sie zu, und die Verwaltung vergisst ihn von selbst.
use alloc::vec::Vec;
use client::kernel32::{ReadFile, WriteFile};

/// Diesen Namen darf nur das System selbst anbieten, sonst könnte sich ein Programm als Verwaltung ausgeben.
pub const PIPE: &str = r"\\.\pipe\nyu\dienste";
/// Länger ist keine Nachricht.
pub const LONGEST: usize = 256 * 1024;

/// Schickt eine Nachricht, davor ihre Länge.
pub fn send(pipe: u64, message: &[u8]) -> bool {
    let all: Vec<u8> = (message.len() as u32).to_le_bytes().iter().chain(message).copied().collect();
    let mut count = 0;
    unsafe { WriteFile(pipe, all.as_ptr(), all.len() as u32, &mut count, 0) != 0 && count as usize == all.len() }
}
/// `None`: Die andere Seite ist weg oder hält sich nicht an die Regeln.
pub fn receive(pipe: u64) -> Option<Vec<u8>> {
    receive_up_to(pipe, LONGEST)
}
pub fn receive_up_to(pipe: u64, longest: usize) -> Option<Vec<u8>> {
    let read = |target: &mut [u8]| {
        let mut done = 0;
        while done < target.len() {
            let (rest, mut count) = (&mut target[done..], 0);
            if unsafe { ReadFile(pipe, rest.as_mut_ptr(), rest.len() as u32, &mut count, 0) } == 0 || count == 0 {
                return None;
            }
            done += count as usize;
        }
        Some(())
    };
    let mut head = [0; 4];
    read(&mut head)?;
    let length = u32::from_le_bytes(head) as usize;
    (length <= longest).then_some(())?;
    let mut message = Vec::new();
    // Speicher gibt es erst für das, was wirklich kommt.
    while message.len() < length {
        let mut piece = [0; 2048];
        let piece = &mut piece[..(length - message.len()).min(2048)];
        read(piece)?;
        message.extend_from_slice(piece);
    }
    Some(message)
}

/// Aufträge. Eine Antwort beginnt mit dem Fehler, 0 heißt gut.
pub const MANAGER: u32 = 1; // Rechte
pub const OPEN: u32 = 2; // Name, Rechte
pub const CREATE: u32 = 3; // Rechte, Name, `Config`
pub const CONFIG: u32 = 4;
pub const CHANGE: u32 = 5; // `Config`
pub const EXTRA: u32 = 6; // Stufe
pub const CHANGE_EXTRA: u32 = 7; // Stufe, Inhalt
pub const STATUS: u32 = 8;
pub const START: u32 = 9; // Wörter
pub const CONTROL: u32 = 10; // Auftrag
pub const DELETE: u32 = 11;
pub const LIST: u32 = 12; // Art, Zustand, Gruppe
pub const DEPENDENTS: u32 = 13; // Zustand
pub const KEY_NAME: u32 = 14; // Anzeigename
pub const DISPLAY_NAME: u32 = 15; // Name
/// Fertig mit diesem Dienst. Erst nach der Antwort ist ein gelöschter wirklich weg.
pub const CLOSE: u32 = 16;
/// Vom Programm eines Diensts: Hier bin ich.
pub const SERVE: u32 = 20;
/// Mein letzter Auftrag endete mit dieser Zahl, was kommt als Nächstes? Die Antwort kann dauern.
pub const NEXT: u32 = 21;
/// Name, sieben Zahlen wie in SERVICE_STATUS
pub const SET_STATUS: u32 = 22;

/// Vermittlung der Klassen, die ein Programm anderen anbietet: Rang und Konto des Fragenden
pub const CLASS_WHO: u32 = 200;
/// Kennung, Name seiner Leitung. Gilt, solange diese Verbindung steht.
pub const CLASS_OFFER: u32 = 201;
pub const CLASS_WITHDRAW: u32 = 202; // Kennung
/// Kennung. Die Antwort: Nummer des Programms, Name seiner Leitung
pub const CLASS_FIND: u32 = 203;
/// Kennung, Name eines Diensts: Nur dessen Angebot zählt. Fragen dürfen Administratoren und das System, die Antwort ist wie bei `CLASS_FIND`.
pub const CLASS_FIND_IN_SERVICE: u32 = 204;

/// Antworten auf `NEXT`
pub const DO_END: u32 = 0;
pub const DO_START: u32 = 1; // Name, teilt er sich das Programm mit anderen, Wörter
pub const DO_CONTROL: u32 = 2; // Name, Auftrag

pub const NO_CHANGE: u32 = u32::MAX;

#[derive(Default)]
pub struct Writer(pub Vec<u8>);
impl Writer {
    pub fn new(first: u32) -> Self {
        Writer::default().number(first)
    }
    pub fn number(mut self, value: u32) -> Self {
        self.0.extend(value.to_le_bytes());
        self
    }
    pub fn guid(mut self, guid: &[u8; 16]) -> Self {
        self.0.extend(guid);
        self
    }
    pub fn text(mut self, text: &[u16]) -> Self {
        self = self.number(text.len() as u32);
        self.0.extend(text.iter().flat_map(|c| c.to_le_bytes()));
        self
    }
    /// `None`: nicht angegeben
    pub fn maybe(self, text: Option<&[u16]>) -> Self {
        match text {
            Some(text) => self.number(1).text(text),
            None => self.number(0),
        }
    }
    pub fn texts<'a>(mut self, texts: impl ExactSizeIterator<Item = &'a [u16]>) -> Self {
        self = self.number(texts.len() as u32);
        texts.fold(self, Writer::text)
    }
}
pub struct Reader<'a>(pub &'a [u8]);
impl Reader<'_> {
    pub fn number(&mut self) -> Option<u32> {
        let (first, rest) = self.0.split_first_chunk()?;
        self.0 = rest;
        Some(u32::from_le_bytes(*first))
    }
    pub fn guid(&mut self) -> Option<[u8; 16]> {
        let (first, rest) = self.0.split_first_chunk()?;
        self.0 = rest;
        Some(*first)
    }
    pub fn text(&mut self) -> Option<Vec<u16>> {
        let length = (self.number()? as usize).checked_mul(2)?;
        let (text, rest) = self.0.split_at_checked(length)?;
        self.0 = rest;
        Some(text.as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)).collect())
    }
    pub fn maybe(&mut self) -> Option<Option<Vec<u16>>> {
        Some(if self.number()? != 0 { Some(self.text()?) } else { None })
    }
    pub fn texts(&mut self) -> Option<Vec<Vec<u16>>> {
        let count = self.number()? as usize;
        // Jeder Text kostet mindestens seine Länge.
        (count <= self.0.len() / 4).then_some(())?;
        (0..count).map(|_| self.text()).collect()
    }
}

/// Wie ein Dienst eingerichtet ist. Beim Ändern heißt `NO_CHANGE` oder `None`: so lassen.
#[derive(Clone, Default)]
pub struct Config {
    pub kind: u32,
    pub start: u32,
    pub error: u32,
    pub path: Option<Vec<u16>>,
    pub group: Option<Vec<u16>>,
    /// Namen mit je einer 0 dahinter, Gruppen mit einem + davor
    pub needs: Option<Vec<u16>>,
    pub account: Option<Vec<u16>>,
    pub display: Option<Vec<u16>>,
}
impl Config {
    pub fn write(&self, to: Writer) -> Writer {
        let to = to.number(self.kind).number(self.start).number(self.error);
        [&self.path, &self.group, &self.needs, &self.account, &self.display].into_iter().fold(to, |to, text| to.maybe(text.as_deref()))
    }
    pub fn read(from: &mut Reader) -> Option<Self> {
        Some(Config { kind: from.number()?, start: from.number()?, error: from.number()?, path: from.maybe()?, group: from.maybe()?,
            needs: from.maybe()?, account: from.maybe()?, display: from.maybe()? })
    }
}
