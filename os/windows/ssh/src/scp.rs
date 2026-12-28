// SPDX-License-Identifier: GPL-2.0-or-later
//! `scp`: Dateien zum Server und zurück, über SFTP
use crate::{complain, console, fail, login, net::Session, options::{switches, Options, Target}, sys, Fail};
use alloc::{format, string::{String, ToString}, vec, vec::Vec};
use ssh::{known::fits_pattern, sftp::{reason, safe_name, Attributes, Link, Sftp, Trouble}, Event};

const USAGE: &str = "scp [-r] [-p] [-P PORT] [-i SCHLÜSSELDATEI] [-o NAME=WERT] [-q] QUELLE... ZIEL\r\n\
    Auf dem Server liegt, was so aussieht: NAME@SERVER:PFAD";
const WITH_VALUE: &str = "cDFiJloPSX";
/// Tiefer geht kein Ordner. Ein Server könnte sonst endlos immer neue nennen.
const DEEPEST: usize = 64;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn SetFileTime(file: u64, created: *const nt::Full, read: *const nt::Full, written: *const nt::Full) -> i32;
}

#[derive(Debug)]
enum Place {
    Here(String),
    There(Target, String),
}
impl Place {
    fn read(text: &str) -> Result<Place, Fail> {
        if let Some(rest) = text.strip_prefix("scp://") {
            let (target, path) = rest.split_once('/').unwrap_or((rest, ""));
            return Ok(Place::There(Target::read(target, true)?, path.into()));
        }
        // Der Doppelpunkt nach einer IPv6-Adresse kommt erst hinter der Klammer.
        let start = text.find('[').filter(|&at| at == 0 || text[..at].ends_with('@')).and_then(|at| text[at..].find(']').map(|end| at + end)).unwrap_or(0);
        let colon = text[start..].find(':').map(|at| start + at);
        match colon {
            // Ein einzelner Buchstabe ist ein Laufwerk.
            Some(at) if !(at == 1 && text.as_bytes()[0].is_ascii_alphabetic()) && !text[..at].contains(['/', '\\']) => {
                Ok(Place::There(Target::read(&text[..at], false)?, text[at + 1..].into()))
            }
            _ => Ok(Place::Here(text.replace('/', "\\"))),
        }
    }
}
/// Pfad so, wie ihn SFTP versteht: von selbst ab dem eigenen Ordner
fn far(path: &str) -> String {
    let path = path.strip_prefix("~/").unwrap_or(if path == "~" { "" } else { path });
    if path.is_empty() { ".".into() } else { path.into() }
}
fn far_join(folder: &str, name: &str) -> String {
    if folder == "." { name.into() } else { format!("{}/{name}", folder.trim_end_matches('/')) }
}

struct Wire {
    session: Session,
    /// Antworten, die beim Senden schon ankamen
    held: Vec<u8>,
}
impl Link for Wire {
    type Error = Fail;
    fn send(&mut self, mut bytes: &[u8]) -> Result<(), Fail> {
        loop {
            let sent = self.session.client.write(bytes);
            bytes = &bytes[sent..];
            if bytes.is_empty() {
                return Ok(());
            }
            if sent > 0 {
                continue;
            }
            // Das Fenster ist voll. Antworten bleiben solange liegen, mehr als ein Fenster voll kann es nicht werden.
            match self.session.client.next()? {
                Some(Event::Output(bytes)) => self.held.extend(bytes),
                Some(event) => self.other(event)?,
                None => self.session.step(None, None)?,
            }
        }
    }
    fn receive(&mut self) -> Result<Vec<u8>, Fail> {
        if !self.held.is_empty() {
            self.session.client.taken(self.held.len());
            return Ok(core::mem::take(&mut self.held));
        }
        loop {
            match self.session.event()? {
                Event::Output(bytes) => {
                    self.session.client.taken(bytes.len());
                    return Ok(bytes);
                }
                event => self.other(event)?,
            }
        }
    }
}
impl Wire {
    fn other(&mut self, event: Event) -> Result<(), Fail> {
        match event {
            Event::Errors(bytes) => {
                self.session.client.taken(bytes.len());
                sys::write(2, &ssh::wire::clean(&bytes), false);
            }
            Event::Closed | Event::End => return fail("Der Server hat die Übertragung beendet."),
            _ => {}
        }
        Ok(())
    }
}
type Files = Sftp<Wire>;

fn connect(target: &Target, options: &Options) -> Result<Files, Fail> {
    let mut session = login::enter(target, options)?;
    session.client.open();
    loop {
        match session.event()? {
            Event::Opened => session.client.subsystem("sftp"),
            Event::NotOpened(why) => return fail(format!("Der Server nimmt keine Übertragung an. {why}")),
            Event::Answer(true) => break,
            Event::Answer(false) => return fail("Dieser Server kann kein SFTP."),
            _ => {}
        }
    }
    Sftp::start(Wire { session, held: Vec::new() }).map_err(|trouble| match trouble {
        Trouble::Link(error) => error,
        _ => Fail("Der Server spricht kein SFTP.".into()),
    })
}

/// Fortschritt einer Datei, alles in einer Zeile
struct Progress {
    name: String,
    whole: u64,
    done: u64,
    start: u64,
    shown: u64,
    on: bool,
}
impl Progress {
    fn new(name: &str, whole: u64, on: bool) -> Self {
        let now = sys::ticks();
        let mut new = Progress { name: name.into(), whole, done: 0, start: now, shown: now, on };
        new.show(false);
        new
    }
    fn add(&mut self, count: usize) {
        self.done += count as u64;
        if sys::ticks() - self.shown >= 250 {
            self.show(false);
        }
    }
    fn show(&mut self, last: bool) {
        if !self.on {
            return;
        }
        self.shown = sys::ticks();
        let time = self.shown - self.start;
        let speed = u128::from(self.done) * 1000 / u128::from(time.max(1));
        let percent = if self.whole == 0 { if last { 100 } else { 0 } } else { (u128::from(self.done) * 100 / u128::from(self.whole)).min(100) };
        // Am Ende steht da, wie lange es gedauert hat, vorher, wie lange es noch dauert.
        let seconds = if last { u128::from(time / 1000) } else { u128::from(self.whole.saturating_sub(self.done)) / speed.max(1) };
        let clock = if !last && (time < 500 || speed == 0) { "--:--".into() } else if seconds >= 3600 { format!("{}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60) }
            else { format!("{:02}:{:02}", seconds / 60, seconds % 60) };
        let numbers = format!("{percent:>4} % {:>9} {:>11} {clock:>8}", amount(self.done), format!("{}/s", amount(speed.min(u64::MAX.into()) as u64)));
        // Eine Spalte bleibt frei, sonst bricht die Zeile um.
        let room = (console::size().map_or(80, |(width, _)| width as usize) - 1).saturating_sub(numbers.chars().count()).max(8);
        let mut name: String = self.name.chars().take(room).collect();
        if self.name.chars().count() > room {
            name.pop();
            name.push('…');
        }
        sys::write(1, &format!("\r{name:<room$}{numbers}{}", if last { "\r\n" } else { "" }), false);
    }
}
fn amount(bytes: u64) -> String {
    let (mut value, mut unit) = (bytes, 0);
    const UNITS: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    let mut tenth = 0;
    while value >= 1000 && unit < 5 {
        (tenth, value, unit) = (value % 1024 * 10 / 1024, value / 1024, unit + 1);
    }
    if unit == 0 { format!("{value} B") } else { format!("{value},{tenth} {}", UNITS[unit]) }
}

struct Job {
    recursive: bool,
    times: bool,
    progress: bool,
    /// Etwas hat nicht geklappt, der Rest geht weiter.
    failed: bool,
}
impl Job {
    /// Meldet, was nur diese eine Datei betrifft. Ist die Verbindung weg, ist Schluss.
    fn note<T>(&mut self, what: &str, result: Result<T, Trouble<Fail>>) -> Result<Option<T>, Fail> {
        let why = match result {
            Ok(value) => return Ok(Some(value)),
            Err(Trouble::Link(fail)) => return Err(fail),
            Err(Trouble::Refused(number, text)) => format!("{}.", reason(number, &text)),
            Err(Trouble::Local(error)) => sys::message(error),
        };
        self.miss(what, &why);
        Ok(None)
    }
    fn miss(&mut self, what: &str, why: &str) {
        self.failed = true;
        complain(&format!("{}: {why}", ssh::wire::clean(what.as_bytes())));
    }

    fn send_file(&mut self, files: &mut Files, from: &str, to: &str, entry: &sys::Entry) -> Result<(), Fail> {
        let source = match sys::open(from, sys::Open::Read) {
            Ok(source) => source,
            Err(error) => {
                self.miss(from, &sys::message(error));
                return Ok(());
            }
        };
        let created = files.create(to.as_bytes());
        if let Some(handle) = self.note(to, created)? {
            let mut progress = Progress::new(&entry.name, entry.size, self.progress);
            let result = files.upload(&handle, |buffer| {
                let count = sys::read(source, buffer);
                // Null heißt Ende oder Fehler, das unterscheidet die Größe.
                if count == 0 && progress.done < entry.size {
                    return Err(sys::last_error());
                }
                progress.add(count);
                Ok(count)
            });
            progress.show(true);
            let good = self.note(from, result)?.is_some();
            if self.times && good {
                let time = unix(entry.written);
                let result = files.set_times(&handle, [time, time]);
                self.note(to, result)?;
            }
            let closed = files.close(&handle);
            self.note(to, closed)?;
        }
        sys::close(source);
        Ok(())
    }
    fn send(&mut self, files: &mut Files, from: &str, to: &str, entry: &sys::Entry, depth: usize) -> Result<(), Fail> {
        if !entry.is_folder() {
            return self.send_file(files, from, to, entry);
        }
        if !self.recursive {
            self.miss(from, "Das ist ein Ordner. Mit -r wird er kopiert.");
            return Ok(());
        }
        if depth == DEEPEST {
            self.miss(from, "Der Ordner liegt zu tief.");
            return Ok(());
        }
        let there = files.attributes(to);
        match self.note(to, there)? {
            None => return Ok(()),
            Some(Some(there)) if there.is_folder() => {}
            Some(Some(_)) => {
                self.miss(to, "Dort liegt schon eine Datei.");
                return Ok(());
            }
            Some(None) => {
                let made = files.make_folder(to.as_bytes());
                if self.note(to, made)?.is_none() {
                    return Ok(());
                }
            }
        }
        for entry in sys::find(&sys::join(from, "*")).iter().filter(|entry| entry.name != "." && entry.name != "..") {
            self.send(files, &sys::join(from, &entry.name), &far_join(to, &entry.name), entry, depth + 1)?;
        }
        Ok(())
    }

    fn fetch_file(&mut self, files: &mut Files, from: &str, to: &str, found: &Attributes) -> Result<(), Fail> {
        let opened = files.open(from.as_bytes());
        let Some(handle) = self.note(from, opened)? else { return Ok(()) };
        match sys::open(to, sys::Open::Write) {
            Err(error) => self.miss(to, &sys::message(error)),
            Ok(target) => {
                let mut progress = Progress::new(to.rsplit('\\').next().unwrap_or(to), found.size.unwrap_or(0), self.progress);
                let result = files.download(&handle, |bytes| {
                    progress.add(bytes.len());
                    if sys::write_all(target, bytes) { Ok(()) } else { Err(sys::last_error()) }
                });
                progress.show(true);
                let good = result.is_ok();
                if !good {
                    complain(&format!("{to} ist nicht vollständig."));
                }
                if let (true, true, Some([_, written])) = (self.times, good, found.times) {
                    let time = (u64::from(written) + EPOCH) * 10_000_000;
                    unsafe { SetFileTime(target, core::ptr::null(), core::ptr::null(), &time) };
                }
                sys::close(target);
                self.note(from, result)?;
            }
        }
        let closed = files.close(&handle);
        self.note(from, closed).map(drop)
    }
    fn fetch(&mut self, files: &mut Files, from: &str, to: &str, found: &Attributes, depth: usize) -> Result<(), Fail> {
        if found.is_file() {
            return self.fetch_file(files, from, to, found);
        }
        if !found.is_folder() {
            self.miss(from, "Das ist weder Datei noch Ordner.");
            return Ok(());
        }
        if !self.recursive {
            self.miss(from, "Das ist ein Ordner. Mit -r wird er kopiert.");
            return Ok(());
        }
        if depth == DEEPEST {
            self.miss(from, "Der Ordner liegt zu tief.");
            return Ok(());
        }
        if !sys::is_folder(to) && !sys::make_folder(to) {
            self.miss(to, &sys::message(sys::last_error()));
            return Ok(());
        }
        let listed = files.list(from.as_bytes());
        for entry in self.note(from, listed)?.unwrap_or_default() {
            // Der Name kommt vom Server. Er darf nicht aus dem Ordner hinausführen.
            let Some(name) = safe_name(&entry.name) else {
                self.miss(&far_join(from, &String::from_utf8_lossy(&entry.name)), "Dieser Name geht hier nicht, die Datei fehlt.");
                continue;
            };
            let from = far_join(from, name);
            // Eine Verknüpfung zählt als das, worauf sie zeigt.
            let found = if entry.attributes.is_file() || entry.attributes.is_folder() { entry.attributes } else {
                let found = files.attributes(&from);
                match self.note(&from, found)? {
                    Some(Some(found)) => found,
                    Some(None) => {
                        self.miss(&from, "Die Verknüpfung zeigt ins Leere.");
                        continue;
                    }
                    None => continue,
                }
            };
            self.fetch(files, &from, &sys::join(to, name), &found, depth + 1)?;
        }
        Ok(())
    }
    /// Setzt `*` und `?` ein. Gibt es die Datei genau so, ist sie gemeint.
    fn expand(&mut self, files: &mut Files, path: &str) -> Result<Vec<(String, Attributes)>, Fail> {
        match files.attributes(path) {
            Ok(Some(found)) => return Ok(vec![(path.into(), found)]),
            // Ein Server unter Windows lehnt solche Namen ab, statt nichts zu finden.
            Ok(None) | Err(Trouble::Refused(..)) if path.contains(['*', '?']) => {}
            result => {
                if self.note(path, result)?.is_some() {
                    self.miss(path, "Das gibt es auf dem Server nicht.");
                }
                return Ok(Vec::new());
            }
        }
        let mut all = vec![if path.starts_with('/') { "/".to_string() } else { ".".to_string() }];
        for part in path.split('/').filter(|part| !part.is_empty()) {
            let mut next = Vec::new();
            for folder in &all {
                if !part.contains(['*', '?']) {
                    next.push(far_join(folder, part));
                    continue;
                }
                let listed = files.list(folder.as_bytes());
                // Was sich nicht öffnen lässt, passt eben nicht.
                let entries = match listed {
                    Err(Trouble::Link(fail)) => return Err(fail),
                    other => other.unwrap_or_default(),
                };
                // Versteckte nur, wenn der Punkt dasteht.
                let pattern: Vec<char> = part.chars().collect();
                next.extend(entries.iter().filter_map(|entry| safe_name(&entry.name)).filter(|name| part.starts_with('.') || !name.starts_with('.'))
                    .filter(|name| fits_pattern(&pattern, &name.chars().collect::<Vec<_>>())).map(|name| far_join(folder, name)));
            }
            next.sort();
            all = next;
        }
        let mut found = Vec::new();
        for path in all {
            let there = files.attributes(&path);
            found.extend(self.note(&path, there)?.flatten().map(|there| (path, there)));
        }
        if found.is_empty() {
            self.miss(path, "Das gibt es auf dem Server nicht.");
        }
        Ok(found)
    }
}
/// Sekunden von 1601 bis 1970
const EPOCH: u64 = 11_644_473_600;
fn unix(time: u64) -> u32 {
    (time / 10_000_000).saturating_sub(EPOCH).min(u32::MAX.into()) as u32
}

pub fn main(words: &[String]) -> Result<i32, Fail> {
    let mut options = Options::DEFAULT;
    let mut job = Job { recursive: false, times: false, progress: true, failed: false };
    let at = switches(words, WITH_VALUE, |c, value| {
        match c {
            'P' => options.set_port(value)?,
            'r' => job.recursive = true,
            'p' => job.times = true,
            'B' => options.batch = true,
            's' => {} // SFTP gibt es ohnehin nur.
            'O' => return fail("Das alte Verfahren (-O) gibt es hier nicht, nur SFTP."),
            'l' => return fail("Die Geschwindigkeit lässt sich nicht begrenzen."),
            _ if options.switch(c, value)? => {}
            _ => return fail(format!("-{c} gibt es hier nicht.\r\n{USAGE}")),
        }
        Ok(())
    })?;
    let (Some(target), sources) = (words[at..].last(), &words[at..words.len().saturating_sub(1).max(at)]) else { return fail(USAGE) };
    if sources.is_empty() {
        return fail(USAGE);
    }
    job.progress = !options.quiet && sys::is_console(sys::standard(1));
    let target = Place::read(target)?;
    let sources = sources.iter().map(|source| Place::read(source)).collect::<Result<Vec<_>, _>>()?;
    match target {
        Place::There(server, path) => {
            if sources.iter().any(|source| matches!(source, Place::There(..))) {
                return fail("Von Server zu Server geht nicht.");
            }
            upload(&mut job, &options, &server, &path, sources)?;
        }
        Place::Here(folder) => {
            if sources.iter().any(|source| matches!(source, Place::Here(_))) {
                return fail("Weder Quelle noch Ziel liegen auf einem Server. Hier kopiert copy.");
            }
            download(&mut job, &options, &folder, sources)?;
        }
    }
    Ok(job.failed.into())
}
fn upload(job: &mut Job, options: &Options, server: &Target, path: &str, sources: Vec<Place>) -> Result<(), Fail> {
    // Erst nachsehen, was da ist, sonst gäbe jemand umsonst sein Kennwort ein.
    let mut all = Vec::new();
    for source in sources {
        let Place::Here(source) = source else { continue };
        let plain = source.trim_end_matches('\\');
        if plain.is_empty() || plain.ends_with(':') {
            job.miss(&source, "Ein ganzes Laufwerk geht nicht.");
            continue;
        }
        let folder = &source[..source.trim_end_matches('\\').rfind(['\\', ':']).map_or(0, |at| at + 1)];
        let mut found = sys::find(plain);
        if matches!(plain.rsplit('\\').next(), Some("." | "..")) {
            // Der Ordner selbst, mit seinem richtigen Namen
            let full = sys::full(plain);
            found = sys::find(&full);
            all.extend(found.into_iter().map(|entry| (full.clone(), entry)));
            continue;
        }
        found.retain(|entry| entry.name != "." && entry.name != "..");
        if found.is_empty() {
            job.miss(&source, &sys::message(sys::FILE_NOT_FOUND));
        }
        // Mit Platzhalter bleiben Ordner nur mit -r dabei, gemeldet wird das unten.
        all.extend(found.into_iter().map(|entry| (format!("{folder}{}", entry.name), entry)));
    }
    if all.is_empty() {
        return Ok(());
    }
    let mut files = connect(server, options)?;
    let path = far(path);
    let there = files.attributes(&path);
    let Some(there) = job.note(&path, there)? else { return Ok(()) };
    let into = there.as_ref().is_some_and(Attributes::is_folder);
    if !into && (all.len() > 1 || path.ends_with('/')) {
        job.miss(&path, if there.is_some() { "Das ist kein Ordner." } else { "Diesen Ordner gibt es auf dem Server nicht." });
        return Ok(());
    }
    for (from, entry) in all {
        let to = if into { far_join(&path, &entry.name) } else { path.clone() };
        job.send(&mut files, &from, &to, &entry, 0)?;
    }
    files.link.session.close();
    Ok(())
}
fn download(job: &mut Job, options: &Options, folder: &str, sources: Vec<Place>) -> Result<(), Fail> {
    let mut open: Option<(Target, Files)> = None;
    let count = sources.len();
    for source in sources {
        let Place::There(server, path) = source else { continue };
        let mut files = match open.take() {
            Some((old, files)) if old == server => files,
            old => {
                if let Some((_, files)) = old {
                    files.link.session.close();
                }
                connect(&server, options)?
            }
        };
        let found = job.expand(&mut files, &far(&path))?;
        let into = sys::is_folder(folder);
        if !into && (count > 1 || found.len() > 1 || folder.ends_with('\\')) {
            return fail(format!("{folder}: Diesen Ordner gibt es nicht."));
        }
        for (from, attributes) in found {
            let name = from.trim_end_matches('/').rsplit('/').next().unwrap_or_default();
            let to = match name {
                // Der ganze Ordner, ohne eigenen Namen
                "" | "." | ".." => folder.to_string(),
                _ if !into => folder.to_string(),
                name => match safe_name(name.as_bytes()) {
                    Some(name) => sys::join(folder, name),
                    None => {
                        job.miss(&from, "Dieser Name geht hier nicht. Gib als Ziel einen anderen an.");
                        continue;
                    }
                },
            };
            job.fetch(&mut files, &from, &to, &attributes, 0)?;
        }
        open = Some((server, files));
    }
    if let Some((_, files)) = open {
        files.link.session.close();
    }
    Ok(())
}
