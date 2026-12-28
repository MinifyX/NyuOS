// SPDX-License-Identifier: GPL-2.0-or-later
//! Dateien übertragen mit SFTP, Version 3 (draft-ietf-secsh-filexfer-02), die sprechen alle Server.
use crate::wire::{Error, Put, Reader};
use alloc::{collections::{BTreeSet, VecDeque}, string::String, vec, vec::Vec};

/// Die Leitung zum Teil des Servers, der SFTP spricht. Beides wartet, bis es geht.
pub trait Link {
    type Error: From<Error>;
    fn send(&mut self, bytes: &[u8]) -> Result<(), Self::Error>;
    /// Das nächste Stück, leer am Ende
    fn receive(&mut self) -> Result<Vec<u8>, Self::Error>;
}
#[derive(Debug, PartialEq, Eq)]
pub enum Trouble<E> {
    /// Die Verbindung ist hinüber.
    Link(E),
    /// Der Server lehnt nur diese eine Sache ab: Nummer und seine Worte
    Refused(u32, String),
    /// Beim Lesen oder Schreiben auf unserer Seite, mit der Fehlernummer
    Local(u32),
}
impl<E> From<E> for Trouble<E> {
    fn from(error: E) -> Self {
        Trouble::Link(error)
    }
}
pub const NO_SUCH_FILE: u32 = 2;
const END: u32 = 1;
/// Für Menschen, ohne Punkt am Ende
pub fn reason(number: u32, text: &str) -> String {
    match number {
        NO_SUCH_FILE => "Das gibt es auf dem Server nicht".into(),
        3 => "Der Server erlaubt das nicht".into(),
        8 => "Das kann der Server nicht".into(),
        _ if text.trim().is_empty() => "Der Server lehnt ab".into(),
        _ => text.trim().trim_end_matches('.').into(),
    }
}

#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub struct Attributes {
    pub size: Option<u64>,
    pub mode: Option<u32>,
    /// Zuletzt gelesen und geändert, in Sekunden seit 1970
    pub times: Option<[u32; 2]>,
}
impl Attributes {
    fn read(from: &mut Reader) -> Result<Self, Error> {
        let (flags, mut out) = (from.number()?, Attributes::default());
        if flags & 1 != 0 {
            out.size = Some(from.long()?);
        }
        if flags & 2 != 0 {
            from.long()?; // Besitzer und Gruppe
        }
        if flags & 4 != 0 {
            out.mode = Some(from.number()?);
        }
        if flags & 8 != 0 {
            out.times = Some([from.number()?, from.number()?]);
        }
        if flags >> 31 != 0 {
            for _ in 0..from.number()? {
                from.string()?;
                from.string()?;
            }
        }
        Ok(out)
    }
    fn write(&self, out: &mut Vec<u8>) {
        out.number(u32::from(self.size.is_some()) | u32::from(self.mode.is_some()) << 2 | u32::from(self.times.is_some()) << 3);
        self.size.into_iter().for_each(|size| out.long(size));
        self.mode.into_iter().for_each(|mode| out.number(mode));
        self.times.into_iter().flatten().for_each(|time| out.number(time));
    }
    pub fn is_folder(&self) -> bool {
        self.mode.is_some_and(|mode| mode & 0o170000 == 0o040000)
    }
    /// Gewöhnliche Datei. Nennt der Server keine Art, gilt es als eine.
    pub fn is_file(&self) -> bool {
        self.mode.is_none_or(|mode| matches!(mode & 0o170000, 0 | 0o100000))
    }
}
pub struct Entry {
    /// So, wie der Server ihn nennt. Vor dem Speichern durch `safe_name`.
    pub name: Vec<u8>,
    pub attributes: Attributes,
}
/// Der Name als Datei bei uns. `None`, wenn er aus dem Ordner hinausführt oder hier etwas anderes bedeutet.
pub fn safe_name(name: &[u8]) -> Option<&str> {
    const DEVICES: [&str; 6] = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"];
    let name = core::str::from_utf8(name).ok()?;
    let stem = name.split('.').next()?.trim_end().to_uppercase();
    let numbered = |kind| stem.strip_prefix(kind).is_some_and(|rest: &str| rest.chars().count() == 1 && rest.contains(|c: char| c.is_ascii_digit() || "¹²³".contains(c)));
    let fine = !name.is_empty() && name.encode_utf16().count() <= 255 && !name.contains(|c: char| c.is_control() || "/\\:*?\"<>|".contains(c))
        && !name.ends_with(['.', ' ']) && !DEVICES.contains(&&stem[..]) && !numbered("COM") && !numbered("LPT");
    fine.then_some(name)
}

mod code {
    pub const INIT: u8 = 1;
    pub const VERSION: u8 = 2;
    pub const OPEN: u8 = 3;
    pub const CLOSE: u8 = 4;
    pub const READ: u8 = 5;
    pub const WRITE: u8 = 6;
    pub const SET_ATTRIBUTES: u8 = 10;
    pub const OPEN_FOLDER: u8 = 11;
    pub const READ_FOLDER: u8 = 12;
    pub const MAKE_FOLDER: u8 = 14;
    pub const ATTRIBUTES_OF: u8 = 17;
    pub const STATUS: u8 = 101;
    pub const HANDLE: u8 = 102;
    pub const DATA: u8 = 103;
    pub const NAMES: u8 = 104;
    pub const ATTRIBUTES: u8 = 105;
}
/// Größer ist keine Antwort, wie bei OpenSSH.
const MOST: usize = 256 * 1024;
/// So viel auf einmal, das kann jeder Server.
const PIECE: usize = 32 * 1024;
/// So viele Stücke sind zugleich unterwegs. Sonst würde bei jedem erst die Antwort abgewartet.
const AHEAD: usize = 48;
const MOST_ENTRIES: usize = 200_000;

pub struct Sftp<L> {
    pub link: L,
    buffer: Vec<u8>,
    number: u32,
}
type Answer<T, L> = Result<T, Trouble<<L as Link>::Error>>;
fn broken<E: From<Error>>(what: &'static str) -> Trouble<E> {
    Trouble::Link(Error::Broken(what).into())
}
fn read<T, E: From<Error>>(result: Result<T, Error>) -> Result<T, Trouble<E>> {
    result.map_err(|error| Trouble::Link(error.into()))
}
impl<L: Link> Sftp<L> {
    pub fn start(link: L) -> Answer<Self, L> {
        let mut new = Sftp { link, buffer: Vec::new(), number: 0 };
        let mut out = vec![0, 0, 0, 5, code::INIT];
        out.number(3);
        new.link.send(&out)?;
        let answer = new.receive()?;
        match (answer[0], read::<_, L::Error>(Reader(&answer[1..]).number())?) {
            (code::VERSION, 3..) => Ok(new),
            _ => Err(broken("SFTP zu alt")),
        }
    }
    /// Wartet auf die nächste Antwort: Art, Nummer und Inhalt. Nie leer.
    fn receive(&mut self) -> Answer<Vec<u8>, L> {
        loop {
            if let Some(head) = self.buffer.first_chunk() {
                let length = u32::from_be_bytes(*head) as usize;
                if !(5..=MOST).contains(&length) {
                    return Err(broken("Antwort mit falscher Länge"));
                }
                if self.buffer.len() >= 4 + length {
                    let answer = self.buffer[4..4 + length].to_vec();
                    self.buffer.drain(..4 + length);
                    return Ok(answer);
                }
            }
            let more = self.link.receive()?;
            if more.is_empty() {
                return Err(broken("SFTP endet mittendrin"));
            }
            self.buffer.extend_from_slice(&more);
        }
    }
    fn send(&mut self, kind: u8, fill: impl FnOnce(&mut Vec<u8>)) -> Answer<u32, L> {
        self.number = self.number.wrapping_add(1);
        let mut out = vec![0, 0, 0, 0, kind];
        out.number(self.number);
        fill(&mut out);
        let length = out.len() as u32 - 4;
        out[..4].copy_from_slice(&length.to_be_bytes());
        self.link.send(&out)?;
        Ok(self.number)
    }
    /// Schickt eine Anfrage und wartet auf ihre Antwort. Lehnt der Server ab, ist das ein Fehler.
    fn ask(&mut self, kind: u8, wanted: u8, fill: impl FnOnce(&mut Vec<u8>)) -> Answer<Vec<u8>, L> {
        let number = self.send(kind, fill)?;
        let answer = self.receive()?;
        let mut from = Reader(&answer[1..]);
        if read::<_, L::Error>(from.number())? != number {
            return Err(broken("Antwort auf eine andere Frage"));
        }
        match answer[0] {
            code::STATUS => {
                let status = read::<_, L::Error>(from.number())?;
                if status == 0 && wanted == code::STATUS {
                    return Ok(Vec::new());
                }
                Err(Trouble::Refused(status, from.text().unwrap_or_default()))
            }
            kind if kind == wanted => Ok(from.0.to_vec()),
            _ => Err(broken("falsche Art von Antwort")),
        }
    }
    /// Folgt Verknüpfungen. `None`, wenn es das nicht gibt.
    pub fn attributes(&mut self, path: &str) -> Answer<Option<Attributes>, L> {
        match self.ask(code::ATTRIBUTES_OF, code::ATTRIBUTES, |out| out.string(path.as_bytes())) {
            Ok(answer) => read(Attributes::read(&mut Reader(&answer))).map(Some),
            Err(Trouble::Refused(NO_SUCH_FILE, _)) => Ok(None),
            Err(trouble) => Err(trouble),
        }
    }
    fn handle(&mut self, answer: Vec<u8>) -> Answer<Vec<u8>, L> {
        let mut from = Reader(&answer);
        read(from.string().and_then(|handle| if handle.len() <= 256 { Ok(handle.into()) } else { Err(Error::Broken("Handle zu lang")) }))
    }
    pub fn open(&mut self, path: &[u8]) -> Answer<Vec<u8>, L> {
        let answer = self.ask(code::OPEN, code::HANDLE, |out| {
            out.string(path);
            out.number(1); // lesen
            Attributes::default().write(out);
        })?;
        self.handle(answer)
    }
    /// Legt eine Datei an oder leert sie.
    pub fn create(&mut self, path: &[u8]) -> Answer<Vec<u8>, L> {
        let answer = self.ask(code::OPEN, code::HANDLE, |out| {
            out.string(path);
            out.number(2 | 8 | 16); // schreiben, anlegen, leeren
            Attributes { mode: Some(0o644), ..Attributes::default() }.write(out);
        })?;
        self.handle(answer)
    }
    pub fn close(&mut self, handle: &[u8]) -> Answer<(), L> {
        self.ask(code::CLOSE, code::STATUS, |out| out.string(handle)).map(drop)
    }
    pub fn make_folder(&mut self, path: &[u8]) -> Answer<(), L> {
        self.ask(code::MAKE_FOLDER, code::STATUS, |out| {
            out.string(path);
            Attributes { mode: Some(0o755), ..Attributes::default() }.write(out);
        }).map(drop)
    }
    pub fn set_times(&mut self, handle: &[u8], times: [u32; 2]) -> Answer<(), L> {
        self.ask(code::SET_ATTRIBUTES, code::STATUS, |out| {
            out.string(handle);
            Attributes { times: Some(times), ..Attributes::default() }.write(out);
        }).map(drop)
    }
    /// Alles in einem Ordner, ohne `.` und `..`
    pub fn list(&mut self, path: &[u8]) -> Answer<Vec<Entry>, L> {
        let answer = self.ask(code::OPEN_FOLDER, code::HANDLE, |out| out.string(path))?;
        let (handle, mut all, mut empty) = (self.handle(answer)?, Vec::new(), 0);
        loop {
            let answer = match self.ask(code::READ_FOLDER, code::NAMES, |out| out.string(&handle)) {
                Err(Trouble::Refused(END, _)) => break,
                answer => answer?,
            };
            let mut from = Reader(&answer);
            let count = read::<_, L::Error>(from.number())?;
            // Manche Server schicken für einen leeren Ordner eine leere Liste. Immer wieder darf das nicht sein.
            empty += u32::from(count == 0);
            if empty > 3 || all.len() >= MOST_ENTRIES {
                return Err(broken("Ordner ohne Ende"));
            }
            for _ in 0..count {
                let entry = (|| {
                    let name = from.string()?.to_vec();
                    from.string()?; // dasselbe für Menschen
                    Ok(Entry { name, attributes: Attributes::read(&mut from)? })
                })();
                let entry = read::<_, L::Error>(entry)?;
                if entry.name != b"." && entry.name != b".." {
                    all.push(entry);
                }
            }
        }
        self.close(&handle)?;
        Ok(all)
    }
    /// Holt eine Datei und reicht sie der Reihe nach weiter, bis zum Ende. `work` meldet Fehler beim Speichern mit einer Nummer.
    pub fn download(&mut self, handle: &[u8], mut work: impl FnMut(&[u8]) -> Result<(), u32>) -> Answer<(), L> {
        /// Ein Stück, das unterwegs ist: Stelle, Länge und was schon kam
        struct Part {
            number: u32,
            at: u64,
            bytes: Option<Vec<u8>>,
        }
        let (mut parts, mut next, mut over) = (VecDeque::<Part>::new(), 0u64, None);
        let mut piece = PIECE;
        loop {
            // Erst wenige, sonst würden für jede kleine Datei viele Anfragen umsonst verschickt.
            let ahead = (2 + (next / PIECE as u64) as usize).min(AHEAD);
            while over.is_none() && parts.len() < ahead {
                let number = self.request(handle, next, piece)?;
                parts.push_back(Part { number, at: next, bytes: None });
                next += piece as u64;
            }
            // Auch nach einem Fehler kommen noch Antworten. Die gehören niemandem sonst.
            if !parts.iter().any(|part| part.bytes.is_none()) {
                return over.unwrap_or(Ok(()));
            }
            let answer = self.receive()?;
            let mut from = Reader(&answer[1..]);
            let number = read::<_, L::Error>(from.number())?;
            let part = parts.iter_mut().find(|part| part.number == number && part.bytes.is_none()).ok_or_else(|| broken("Antwort ohne Frage"))?;
            match answer[0] {
                code::DATA => {
                    let bytes = read::<_, L::Error>(from.string())?;
                    if bytes.is_empty() || bytes.len() > piece {
                        return Err(broken("falsche Menge Daten"));
                    }
                    part.bytes = Some(bytes.into());
                }
                code::STATUS => {
                    let status = read::<_, L::Error>(from.number())?;
                    part.bytes = Some(Vec::new());
                    if status != END && !matches!(over, Some(Err(_))) {
                        over = Some(Err(Trouble::Refused(status, from.text().unwrap_or_default())));
                    }
                }
                _ => return Err(broken("falsche Art von Antwort")),
            }
            while let Some(Part { bytes: Some(_), .. }) = parts.front() {
                let Some(Part { at, bytes: Some(bytes), .. }) = parts.pop_front() else { break };
                if over.is_some() {
                    continue;
                }
                if bytes.is_empty() {
                    over = Some(Ok(()));
                } else if let Err(error) = work(&bytes) {
                    over = Some(Err(Trouble::Local(error)));
                } else if bytes.len() < piece {
                    // Weniger als verlangt: Was danach unterwegs ist, passt nicht mehr. Von hier an neu und in kleineren Stücken.
                    let from = at + bytes.len() as u64;
                    while parts.iter().any(|part| part.bytes.is_none()) {
                        let answer = self.receive()?;
                        let number = read::<_, L::Error>(Reader(&answer[1..]).number())?;
                        let part = parts.iter_mut().find(|part| part.number == number && part.bytes.is_none()).ok_or_else(|| broken("Antwort ohne Frage"))?;
                        part.bytes = Some(Vec::new());
                    }
                    parts.clear();
                    (next, piece) = (from, bytes.len().max(512));
                }
            }
        }
    }
    fn request(&mut self, handle: &[u8], at: u64, length: usize) -> Answer<u32, L> {
        self.send(code::READ, |out| {
            out.string(handle);
            out.long(at);
            out.number(length as u32);
        })
    }
    /// Schickt eine Datei. `source` füllt den Puffer und sagt, wie viel es war, 0 am Ende.
    pub fn upload(&mut self, handle: &[u8], mut source: impl FnMut(&mut [u8]) -> Result<usize, u32>) -> Answer<(), L> {
        let (mut open, mut at, mut buffer) = (BTreeSet::new(), 0u64, vec![0; PIECE]);
        let mut over = None;
        loop {
            while over.is_none() && open.len() < AHEAD {
                match source(&mut buffer) {
                    Ok(0) => over = Some(Ok(())),
                    Err(error) => over = Some(Err(Trouble::Local(error))),
                    Ok(count) => {
                        let number = self.send(code::WRITE, |out| {
                            out.string(handle);
                            out.long(at);
                            out.string(&buffer[..count]);
                        })?;
                        open.insert(number);
                        at += count as u64;
                    }
                }
            }
            if open.is_empty() {
                return over.unwrap_or(Ok(()));
            }
            let answer = self.receive()?;
            let mut from = Reader(&answer[1..]);
            if answer[0] != code::STATUS || !open.remove(&read::<_, L::Error>(from.number())?) {
                return Err(broken("Antwort ohne Frage"));
            }
            let status = read::<_, L::Error>(from.number())?;
            if status != 0 && !matches!(over, Some(Err(_))) {
                over = Some(Err(Trouble::Refused(status, from.text().unwrap_or_default())));
            }
        }
    }
}
