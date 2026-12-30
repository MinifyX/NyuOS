// SPDX-License-Identifier: GPL-2.0-or-later
//! Schreibt mit, was eine Installation anlegt und ändert, damit sich später alles wieder entfernen lässt.
//!
//! Auch die Registry besteht aus Dateien, deshalb genügt es, beim Dateisystem zuzusehen. Es zählt die ganze Kette: das
//! Installationsprogramm und alles, was es startet. Von Vorhandenem hebt der Kernel vorher den alten Stand auf.
//! Läuft das installierte Programm später, merkt er sich nur noch, wo es Neues anlegt, nie den Inhalt.
//!
//! Zu jeder Installation gehört ein Ordner, in den nur das System kommt. Darin steht `Spur.txt`, eine Zeile je Ereignis:
//!
//!     +  PFAD              neu angelegt
//!     ~  PFAD  NUMMER      gab es schon, der alte Stand liegt in Alt\NUMMER, 0 = ließ sich nicht sichern
//!     -  PFAD              gelöscht
//!     =  PFAD              doch nicht gelöscht
//!     >  PFAD  PFAD        umbenannt oder verschoben
//!
//! Sperren: Erst `Trace::state`, dann alles im Dateisystem. Wer eine Datei schon gesperrt hat, darf hier nicht herein.
use crate::{fat::{self, name::upper, File, Request, Start}, firewall, pe::Source, resource, scheduler::Mutex, security::Token, time::SystemTime};
use alloc::{collections::BTreeMap, format, string::String, sync::{Arc, Weak}, vec, vec::Vec};
use nt::{access::FILE_ALL, Status, FILE_DIRECTORY_FILE, FILE_OPEN, FILE_OPEN_IF};

pub const FOLDER: &str = r"C:\Windows\Installationen";
const LOG: &str = "Spur.txt";
/// So viel wird beim Aufheben auf einmal gelesen.
const PIECE: usize = 64 * 1024;
/// Mehr Einträge merkt sich niemand, sonst füllte ein Programm den Speicher des Kernels. Danach steht jedes Ereignis nur
/// noch in der Datei, und von Vorhandenem bleibt kein alter Stand mehr.
const MOST: usize = 100_000;

/// Was mit einem Pfad geschehen ist
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Created,
    /// Gab es schon vorher
    Changed,
    /// Gelöscht. War es selbst angelegt?
    Deleted(bool),
}
type Path = Vec<u16>;
fn key(path: &str) -> Path {
    path.encode_utf16().map(upper).collect()
}

/// Stand aus allen Zeilen. Beim Mitschreiben und beim Lesen entsteht er auf demselben Weg.
#[derive(Default)]
pub struct State {
    /// Unter dem Pfad in Großbuchstaben, dazu seine echte Schreibweise
    pub known: BTreeMap<Path, (Kind, String)>,
    /// Zuletzt vergebene Nummer in `Alt`
    saved: u32,
}
impl State {
    fn is_full(&self) -> bool {
        self.known.len() >= MOST
    }
    fn kind(&self, path: &str) -> Option<Kind> {
        self.known.get(&key(path)).map(|known| known.0)
    }
    /// Führt eine Zeile aus. Unverständliche gehören zu einem abgebrochenen Schreiben und zählen nicht.
    fn apply(&mut self, line: &str) {
        let mut cells = line.split('\t');
        let (Some(what), Some(path)) = (cells.next(), cells.next()) else { return };
        let old = self.kind(path);
        let new = match what {
            "+" => if matches!(old, Some(Kind::Changed | Kind::Deleted(false))) { Kind::Changed } else { Kind::Created },
            "~" => {
                self.saved = cells.next().and_then(|number| number.parse().ok()).unwrap_or(0).max(self.saved);
                Kind::Changed
            }
            "-" => Kind::Deleted(matches!(old, Some(Kind::Created | Kind::Deleted(true)))),
            "=" => if matches!(old, Some(Kind::Deleted(true))) { Kind::Created } else { Kind::Changed },
            ">" => return if let Some(to) = cells.next() { self.moved(path, to) },
            _ => return,
        };
        self.known.insert(key(path), (new, path.into()));
    }
    fn moved(&mut self, from: &str, to: &str) {
        let (old, mut below) = (key(from), key(from));
        below.push(b'\\'.into());
        let end = [&old[..], &[u16::from(b'\\') + 1]].concat();
        // Alles in einem Ordner zieht mit um.
        let inside: Vec<Path> = self.known.range(below..end).map(|entry| entry.0.clone()).collect();
        for path in inside {
            if let Some((kind, name)) = self.known.remove(&path) {
                let name = format!("{to}{}", String::from_utf16_lossy(&name.encode_utf16().skip(old.len()).collect::<Vec<_>>()));
                self.known.insert(key(&name), (kind, name));
            }
        }
        let own = self.known.remove(&old).map(|known| known.0);
        let created = matches!(own, Some(Kind::Created));
        if !created {
            self.known.insert(old, (Kind::Deleted(false), from.into()));
        }
        // Was am Ziel schon vorher lag, bleibt etwas Vorhandenes, auch mit neuem Inhalt.
        let existed = matches!(self.kind(to), Some(Kind::Changed | Kind::Deleted(false)));
        if created || existed {
            self.known.insert(key(to), (if existed { Kind::Changed } else { Kind::Created }, to.into()));
        }
    }
}

struct Writing {
    log: File,
    state: State,
}
pub struct Trace {
    number: u32,
    writing: Mutex<Writing>,
}
/// Wie ein Prozess mit einer Installation zusammenhängt
#[derive(Clone)]
pub struct Link {
    trace: Arc<Trace>,
    /// Installiert er gerade, oder ist er selbst nur installiert?
    installing: bool,
}

/// An welchen Installationen gerade jemand schreibt
static OPEN: Mutex<Vec<(u32, Weak<Trace>)>> = Mutex::new(Vec::new());
/// Installierte Programme und zu welcher Installation sie gehören. `None`, bis jemand danach fragt
static PROGRAMS: Mutex<Option<BTreeMap<Path, u32>>> = Mutex::new(None);

fn open(path: &str, disposition: u32, options: u32) -> Result<File, Status> {
    let path: Vec<u16> = path.encode_utf16().collect();
    fat::open_as(&path, None, &Request { access: FILE_ALL, disposition, options, ..Request::reading() }).map(|opened| opened.0)
}
fn append(file: &File, mut bytes: &[u8]) -> Result<(), Status> {
    file.write(Start::End, bytes.len() as u64, |place| {
        let (now, later) = bytes.split_at(place.len());
        place.copy_from_slice(now);
        bytes = later;
        Ok(())
    }).map(drop)
}
fn numbers() -> Vec<u32> {
    let mut all = Vec::new();
    if let Ok(folder) = open(FOLDER, FILE_OPEN, FILE_DIRECTORY_FILE) {
        let _ = folder.list(|name, _| {
            all.extend(String::from_utf16_lossy(name.text()).parse::<u32>().ok());
            false // weiter
        });
    }
    all
}
/// Jede Installation im Ordner zählt, sonst bekäme eine neue die Nummer einer alten.
#[cfg(feature = "selftest")]
pub fn test_numbers() {
    let is = |line: &str| is_package(r"\WINDOWS\SYSTEM32\MSIEXEC.EXE", line);
    assert!(is(r"msiexec /i C:\a.msi") && is(r"msiexec.exe /qn /I{1} X=1") && is("msiexec -package a.msi") && !is(r"msiexec /x C:\a.msi") && !is("msiexec /nyu-aktion 1 2"));
    assert!(!is_package(r"\BENUTZER\MSIEXEC.EXE", "msiexec /i a.msi"));
    let made = [9001, 9002].map(|number| format!(r"{FOLDER}\{number}"));
    made.iter().for_each(|folder| drop(open(folder, FILE_OPEN_IF, FILE_DIRECTORY_FILE).unwrap()));
    let found = numbers();
    assert!([1, 9001, 9002].iter().all(|number| found.contains(number)), "Installationen: {found:?}");
    made.iter().for_each(|folder| fat::discard(folder).unwrap());
}
/// Liest eine Spur stückweise, sie kann lang sein.
pub fn read(number: u32) -> Result<State, Status> {
    let file = open(&format!(r"{FOLDER}\{number:04}\{LOG}"), FILE_OPEN, 0)?;
    let (mut state, mut rest, mut at) = (State::default(), Vec::new(), 0);
    while at < u64::from(file.size()) {
        let count = file.read(at, PIECE as u64, |bytes| {
            rest.extend_from_slice(bytes);
            Ok(())
        })?;
        if count == 0 {
            break;
        }
        at += count;
        let Some(end) = rest.iter().rposition(|&byte| byte == b'\n') else { continue };
        String::from_utf8_lossy(&rest[..end]).lines().for_each(|line| state.apply(line));
        rest.drain(..=end);
    }
    Ok(state)
}
fn is_program(path: &[u16]) -> bool {
    path.ends_with(&[b'.', b'E', b'X', b'E'].map(u16::from))
}

impl Trace {
    fn begin(path: &str, command_line: &str, token: &Token) -> Result<Arc<Self>, Status> {
        fat::make_locked(FOLDER)?;
        let mut live = OPEN.lock();
        let number = numbers().into_iter().max().unwrap_or(0) + 1;
        let folder = format!(r"{FOLDER}\{number:04}");
        open(&folder, FILE_OPEN_IF, FILE_DIRECTORY_FILE)?;
        open(&format!(r"{folder}\Alt"), FILE_OPEN_IF, FILE_DIRECTORY_FILE)?;
        let log = open(&format!(r"{folder}\{LOG}"), FILE_OPEN_IF, 0)?.steady();
        // In einem Pfad kommen weder Tabulator noch Zeilenende vor, auf der Befehlszeile schon.
        let command: String = command_line.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
        append(&log, format!("Installation 1\nProgramm\t{path}\nBefehl\t{command}\nBenutzer\t{}\nBeginn\t{}\n", token.user, SystemTime::now().0).as_bytes())?;
        let trace = Arc::new(Trace { number, writing: Mutex::new(Writing { log, state: State::default() }) });
        live.retain(|one| one.1.strong_count() > 0);
        live.push((number, Arc::downgrade(&trace)));
        Ok(trace)
    }
    fn resume(number: u32) -> Result<Arc<Self>, Status> {
        let mut live = OPEN.lock();
        if let Some(trace) = live.iter().filter(|one| one.0 == number).find_map(|one| one.1.upgrade()) {
            return Ok(trace);
        }
        let state = read(number)?;
        let log = open(&format!(r"{FOLDER}\{number:04}\{LOG}"), FILE_OPEN, 0)?.steady();
        let trace = Arc::new(Trace { number, writing: Mutex::new(Writing { log, state }) });
        live.retain(|one| one.1.strong_count() > 0);
        live.push((number, Arc::downgrade(&trace)));
        Ok(trace)
    }
    fn note(&self, writing: &mut Writing, line: String) {
        if !writing.state.is_full() {
            writing.state.apply(&line);
        }
        // Ist der Datenträger voll, scheitert gleich auch die Installation.
        let _ = append(&writing.log, format!("{line}\n").as_bytes());
    }
    fn note_program(&self, path: &str) {
        let path = key(path);
        if is_program(&path) {
            PROGRAMS.lock().as_mut().map(|programs| programs.insert(path, self.number));
        }
    }
    /// Hebt den jetzigen Inhalt auf. Liefert die Nummer.
    fn save(&self, writing: &Writing, file: &File) -> Result<u32, Status> {
        let number = writing.state.saved + 1;
        let copy = open(&format!(r"{FOLDER}\{:04}\Alt\{number}", self.number), FILE_OPEN_IF, 0)?;
        copy.set_size(0)?;
        let (mut piece, mut at) = (vec![0u8; PIECE.min(file.size() as usize)], 0);
        while at < u64::from(file.size()) {
            // Erst lesen, dann schreiben. Beides zugleich hielte den Datenträger zweimal.
            let mut filled = 0;
            at += file.read(at, piece.len() as u64, |bytes| {
                piece[filled..filled + bytes.len()].copy_from_slice(bytes);
                filled += bytes.len();
                Ok(())
            })?;
            append(&copy, &piece[..filled])?;
        }
        Ok(number)
    }
    /// Schreibt auf, dass es die Datei schon gab, und hebt sie auf. Endet das Programm dabei, darf auch die Änderung
    /// selbst nicht mehr geschehen, sonst wäre der alte Stand verloren.
    fn keep(&self, writing: &mut Writing, file: &File, path: &str) -> Result<(), Status> {
        if writing.state.is_full() {
            return Ok(());
        }
        let number = match self.save(writing, file) {
            _ if file.is_directory() => 0,
            Err(Status::PROCESS_IS_TERMINATING) => return Err(Status::PROCESS_IS_TERMINATING),
            saved => saved.unwrap_or(0),
        };
        self.note(writing, format!("~\t{path}\t{number}"));
        Ok(())
    }
}
fn path_of(file: &File) -> String {
    String::from_utf16_lossy(&file.path())
}

/// Aufgerufen aus dem Dateisystem, bevor oder nachdem etwas geschieht
impl Link {
    pub fn created(&self, file: &File) {
        let mut writing = self.trace.writing.lock();
        let path = path_of(file);
        self.trace.note(&mut writing, format!("+\t{path}"));
        drop(writing);
        self.trace.note_program(&path);
    }
    /// Gleich ändert sich der Inhalt.
    pub fn changing(&self, file: &File) -> Result<(), Status> {
        if self.installing {
            let mut writing = self.trace.writing.lock();
            let path = path_of(file);
            if writing.state.kind(&path).is_none() {
                self.trace.keep(&mut writing, file, &path)?;
            }
        }
        Ok(())
    }
    /// Gleich wird sie gelöscht, oder doch nicht.
    pub fn deleting(&self, file: &File, delete: bool) -> Result<(), Status> {
        let mut writing = self.trace.writing.lock();
        let path = path_of(file);
        match (writing.state.kind(&path), delete) {
            (None, true) if self.installing => {
                self.trace.keep(&mut writing, file, &path)?;
                self.trace.note(&mut writing, format!("-\t{path}"));
            }
            (Some(Kind::Created | Kind::Changed), true) => self.trace.note(&mut writing, format!("-\t{path}")),
            (Some(Kind::Deleted(_)), false) => self.trace.note(&mut writing, format!("=\t{path}")),
            _ => {}
        }
        Ok(())
    }
    /// Gleich zieht eine andere Datei über diese.
    pub fn replacing(&self, target: &File) -> Result<(), Status> {
        let mut writing = self.trace.writing.lock();
        let path = path_of(target);
        if writing.state.kind(&path).is_none() {
            // Ohne laufende Installation nur, dass es sie gab. Sonst sähe ein gespeichertes Dokument danach wie ein neues aus.
            if self.installing {
                self.trace.keep(&mut writing, target, &path)?;
            } else {
                self.trace.note(&mut writing, format!("~\t{path}\t0"));
            }
        }
        Ok(())
    }
    pub fn renamed(&self, old: &[u16], file: &File) {
        let mut writing = self.trace.writing.lock();
        let (from, to) = (String::from_utf16_lossy(old), path_of(file));
        if self.installing || writing.state.kind(&from).is_some() {
            self.trace.note(&mut writing, format!(">\t{from}\t{to}"));
            // Mit einem Ordner ziehen auch die Programme darin um.
            let start = key(&to);
            let moved = writing.state.known.range(start.clone()..).take_while(|(path, _)| path.starts_with(&start));
            let programs: Vec<String> = moved.filter(|(_, known)| known.0 == Kind::Created).map(|(_, known)| known.1.clone()).collect();
            drop(writing);
            programs.iter().for_each(|path| self.trace.note_program(path));
        }
    }
}

/// Installiert `msiexec` gerade ein Paket? Beim Entfernen und Reparieren entsteht nichts Neues. `path` in Großbuchstaben
fn is_package(path: &str, command_line: &str) -> bool {
    let is_ours = path.strip_prefix("\\WINDOWS\\").is_some_and(|rest| ["SYSTEM32\\MSIEXEC.EXE", "SYSWOW64\\MSIEXEC.EXE"].contains(&rest));
    is_ours && command_line.split([' ', '\t']).filter_map(|word| word.strip_prefix(['/', '-'])).any(|word| {
        let word = word.to_lowercase();
        word.starts_with('i') || word == "package" || word == "a"
    })
}

/// Gehört ein Programm, das gleich startet, zu einer Installation? `parent` ist die Spur dessen, der es startet.
pub fn for_program(parent: Option<&Link>, file: &dyn Source, path: &[u16], command_line: &[u16], token: &Token) -> Option<Link> {
    // Der wirkliche Pfad. Was beim Start angegeben war, kann auch der kurze Name sein.
    let short: Path = file.path()?.iter().map(|&c| upper(c)).collect();
    let plain = String::from_utf16_lossy(&short);
    // Was zu NyuOS gehört, arbeitet für den Benutzer und nicht für den, der es geöffnet hat.
    if firewall::is_ours(&plain) {
        return None;
    }
    if let Some(parent) = parent.filter(|parent| parent.installing) {
        return Some(parent.clone());
    }
    let number = {
        let mut programs = PROGRAMS.lock();
        let programs = programs.get_or_insert_with(|| {
            let mut all = numbers();
            all.sort_unstable();
            let paths = |number: u32| read(number).unwrap_or_default().known.into_iter().filter(|(path, known)| known.0 == Kind::Created && is_program(path)).map(move |(path, _)| (path, number));
            all.into_iter().flat_map(paths).collect()
        });
        programs.get(&short).copied()
    };
    if let Some(number) = number {
        return Some(Link { trace: Trace::resume(number).ok()?, installing: false });
    }
    let starts_package = || is_package(&plain, &String::from_utf16_lossy(command_line));
    if !plain.starts_with("\\WINDOWS\\") && resource::is_installer(file, plain.rsplit('\\').next().unwrap_or("")) || starts_package() {
        let trace = Trace::begin(&String::from_utf16_lossy(path), &String::from_utf16_lossy(command_line), token).ok()?;
        return Some(Link { trace, installing: true });
    }
    parent.cloned()
}
