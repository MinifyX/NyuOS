// SPDX-License-Identifier: GPL-2.0-or-later
//! Was die Schritte wirklich tun, und ein ganzer Lauf von Anfang bis Ende
use crate::{store::Store, sys::{self, Turn}};
use ablauf::{bag::Into, flow::{host, Trouble}, kind::{sort_of, Kind, AS_BEFORE, BY_MONTH, BY_SORT, NEWER, NUMBER, REPLACE, SKIP}, place::*, run::{fits, run, Begin, Event, Failure, Line, Mark, Report, World}, Bag, Flow, Node};
use alloc::{collections::BTreeMap, format, string::{String, ToString}, vec, vec::Vec};
use client::{kernel32::*, Started, Startup};
use core::sync::atomic::{AtomicBool, Ordering};
use gui::wide;
use rahmen::{files::{self, Place}, variable};

/// So viele Dateien nimmt kein Schritt auf einmal.
const FILES: usize = 100_000;
/// So viel Text wandert höchstens weiter.
const TEXT: usize = 64 << 10;
const ANSWER: usize = 8 << 20;

pub struct Real<'a> {
    pub stop: &'a AtomicBool,
    pub tell: &'a dyn Fn(Event),
    /// Für dieses Fenster erscheinen Mitteilungen, 0 = es entsteht eines.
    window: u64,
    title: String,
    /// Ordner, in denen „Für jede Datei“ gesucht hat
    roots: Vec<String>,
    /// Was dieser Lauf selbst irgendwo hingelegt hat
    pub made: Vec<String>,
    memory: BTreeMap<String, String>,
    learned: bool,
    /// Nummer der letzten Mitteilung
    notice: u32,
}
/// Warum etwas mit einer Datei nicht ging
fn why(code: u32, name: &str, verb: &str) -> String {
    match code {
        2 | 3 => format!("„{name}“ gibt es nicht mehr."),
        5 => format!("„{name}“ darf nicht {verb} werden."),
        32 | 33 => format!("„{name}“ ist noch geöffnet."),
        112 | 39 => "Am Ziel ist kein Platz mehr.".into(),
        19 => format!("„{name}“ ließ sich nicht {verb}: Der Datenträger ist schreibgeschützt."),
        21 | 53 | 67 => "Der Datenträger ist nicht erreichbar.".into(),
        _ => format!("„{name}“ ließ sich nicht {verb}. Fehler {code}"),
    }
}
fn cut(text: &str) -> String {
    let mut end = text.len().min(TEXT);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].trim_end().into()
}
/// Was andere Programme schreiben, ist UTF-8 oder die alte Zeichentabelle der Konsole.
unsafe fn decode(data: &[u8]) -> String {
    if let Ok(text) = core::str::from_utf8(data) {
        return text.into();
    }
    let mut out = vec![0u16; data.len() + 1];
    let count = sys::MultiByteToWideChar(1, 0, data.as_ptr(), data.len() as i32, out.as_mut_ptr(), out.len() as i32);
    String::from_utf16_lossy(&out[..count.max(0) as usize])
}
unsafe fn file(path: &str) -> Option<Bag> {
    let found = sys::info(path)?;
    Some(describe(path, sys::size(&found), sys::local(found.written()), sys::now()))
}
impl Real<'_> {
    fn note(&self, text: String) -> Bag {
        Bag::default().with("Probelauf", text)
    }
    /// Verschiebt oder kopiert und sagt, wo die Datei danach ist.
    unsafe fn bring(&mut self, node: &Node, bag: &Bag, dry: bool) -> Result<Bag, String> {
        let from = bag.get("Datei").ok_or("Davor gibt es keine Datei.")?;
        let (home, name) = split(from);
        let keeps = node.kind == Kind::Copy;
        let verb = if keeps { "kopiert" } else { "verschoben" };
        let found = sys::info(from).ok_or_else(|| why(2, name, verb))?;
        let target = bag.fill(node.get("Ziel"), Into::Text)?;
        let below_target = match node.get("Unterordner") {
            BY_SORT => sort_of(ending(name)).to_string(),
            BY_MONTH => month(sys::local(found.written())),
            AS_BEFORE => self.roots.iter().filter_map(|root| below(root, home)).min_by_key(|rest| rest.len()).unwrap_or("").to_string(),
            _ => String::new(),
        };
        let folder = join(&target, &below_target);
        if is_same(&folder, home) {
            return Ok(Bag::default());
        }
        let how = node.get("Gibt es schon");
        let mut name = name.to_string();
        if let Some(other) = sys::info(&join(&folder, &name)) {
            match how {
                SKIP => return Ok(Bag::default()),
                // Manche Datenträger merken sich die Zeit nur auf zwei Sekunden genau.
                NEWER if found.written() <= other.written() + 20_000_000 => return Ok(Bag::default()),
                NEWER | REPLACE => {}
                _ => name = self.free(&folder, &name)?,
            }
        }
        let to = join(&folder, &name);
        let new = Bag::default().with("Datei", &to).with("Name", &name).with("Ordner", &folder);
        if dry {
            return Ok(new.with("Probelauf", format!("Würde nach „{folder}“ {verb}")));
        }
        for (at, _) in to.match_indices('\\').skip(1) {
            CreateDirectoryW(wide(&to[..at]).as_ptr(), 0);
        }
        self.made.push(to.clone());
        let (a, b, keep) = (wide(from), wide(&to), how == NUMBER);
        // MOVEFILE_REPLACE_EXISTING, MOVEFILE_COPY_ALLOWED, MOVEFILE_WRITE_THROUGH
        let good = if keeps { CopyFileW(a.as_ptr(), b.as_ptr(), keep.into()) } else { MoveFileExW(a.as_ptr(), b.as_ptr(), 2 | 8 | u32::from(!keep)) } != 0;
        if good { Ok(new) } else { Err(why(client::last_error(), split(from).1, verb)) }
    }
    unsafe fn free(&self, folder: &str, name: &str) -> Result<String, String> {
        (2..10_000).map(|count| numbered(name, count)).find(|name| sys::info(&join(folder, name)).is_none()).ok_or_else(|| format!("Für „{name}“ ist dort kein Name mehr frei."))
    }
    unsafe fn rename(&mut self, node: &Node, bag: &Bag, dry: bool) -> Result<Bag, String> {
        let from = bag.get("Datei").ok_or("Davor gibt es keine Datei.")?;
        let (folder, old) = split(from);
        let mut name = renamed(&bag.fill(node.get("Neuer Name"), Into::Name)?, old);
        if name == old {
            return Ok(Bag::default());
        }
        // Nur anders groß geschrieben ist dieselbe Datei.
        if !is_same(&name, old) && sys::info(&join(folder, &name)).is_some() {
            name = self.free(folder, &name)?;
        }
        let to = join(folder, &name);
        let new = Bag::default().with("Datei", &to).with("Name", &name);
        if dry {
            return Ok(new.with("Probelauf", format!("Würde in „{name}“ umbenannt")));
        }
        self.made.push(to.clone());
        if MoveFileExW(wide(from).as_ptr(), wide(&to).as_ptr(), 0) == 0 { Err(why(client::last_error(), old, "umbenannt")) } else { Ok(new) }
    }
    /// Führt eine Befehlszeile aus, ohne Fenster, und liest mit, was sie schreibt.
    unsafe fn command(&mut self, line: &str) -> Result<Bag, String> {
        let shell = variable("ComSpec");
        let shell = if shell.is_empty() { String::from(r"C:\Windows\System32\cmd.exe") } else { shell };
        // SECURITY_ATTRIBUTES, vererbbar
        let inherit = [3 * size_of::<nt::Word>() as nt::Word, 0, 1];
        let (mut read, mut write) = (0, 0);
        if sys::CreatePipe(&mut read, &mut write, &inherit, 1 << 16) == 0 {
            return Err(format!("Der Befehl ließ sich nicht starten. Fehler {}", client::last_error()));
        }
        sys::SetHandleInformation(read, 1, 0);
        // STARTF_USESTDHANDLES
        let mut startup = Startup { standard: [0, write as nt::Word, write as nt::Word], ..Startup::EMPTY };
        startup.window[7] = 0x100;
        let (mut line, home, mut result) = (wide(&format!("\"{shell}\" /d /s /c \"{line}\"")), wide(&variable("USERPROFILE")), Started::default());
        // CREATE_NO_WINDOW
        let good = CreateProcessW(wide(&shell).as_ptr(), line.as_mut_ptr(), 0, 0, 1, 0x800_0000, 0, home.as_ptr(), &startup, &mut result) != 0;
        let error = client::last_error();
        CloseHandle(write);
        if !good {
            CloseHandle(read);
            return Err(format!("Der Befehl ließ sich nicht starten. Fehler {error}"));
        }
        let process = client::sign(result.process);
        CloseHandle(client::sign(result.thread));
        let mut out = Vec::new();
        loop {
            // Erst fragen, ob er fertig ist: Was er davor schrieb, ist dann ganz da.
            let ended = sys::WaitForSingleObject(process, if out.len() < 4 { 20 } else { 5 }) == 0;
            let mut there = 0;
            while sys::PeekNamedPipe(read, 0, 0, 0, &mut there, 0) != 0 && there > 0 {
                let (mut piece, mut count) = ([0u8; 4096], 0);
                if ReadFile(read, piece.as_mut_ptr(), 4096.min(there), &mut count, 0) == 0 || count == 0 {
                    break;
                }
                // Mehr wird gelesen, aber nicht behalten, sonst bliebe der Befehl hängen.
                if out.len() < TEXT {
                    out.extend_from_slice(&piece[..count as usize]);
                }
            }
            if ended {
                break;
            }
            if self.stop.load(Ordering::Relaxed) {
                sys::TerminateProcess(process, 1);
            }
        }
        let mut code = 0;
        sys::GetExitCodeProcess(process, &mut code);
        CloseHandle(process);
        CloseHandle(read);
        let text = cut(&decode(&out));
        if code == 0 {
            return Ok(Bag::default().with("Ausgabe", text));
        }
        let last = text.lines().rev().map(str::trim).find(|line| !line.is_empty()).unwrap_or("");
        Err(if last.is_empty() { format!("Der Befehl endete mit Fehler {code}.") } else { format!("{} (Fehler {code})", last.chars().take(160).collect::<String>()) })
    }
    unsafe fn web(&mut self, node: &Node, bag: &Bag, dry: bool) -> Result<Bag, String> {
        let address = bag.fill(node.get("Adresse"), Into::Web)?;
        let host = host(&address).ok_or("Das ist keine Adresse mit „https://“.")?;
        let path = &address["https://".len() + host.len()..];
        let path = path.split('#').next().unwrap_or("");
        let path = if path.starts_with('/') { path.to_string() } else { format!("/{path}") };
        let data = rahmen::web::get(host, &path, ANSWER).ok_or_else(|| format!("„{host}“ antwortet nicht richtig."))?;
        // FNV-1a reicht, um zu sehen, ob sich etwas geändert hat.
        let mark = format!("{:016x}", data.iter().fold(0xcbf2_9ce4_8422_2325u64, |all, &byte| (all ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3)));
        let key = format!("{} {address}", node.id);
        // Beim ersten Mal gibt es noch nichts zum Vergleichen.
        let changed = self.memory.get(&key).is_some_and(|old| *old != mark);
        if !dry {
            // Eine alte Adresse dieses Schritts braucht niemand mehr.
            let own = format!("{} ", node.id);
            self.memory.retain(|key, _| !key.starts_with(&own));
            self.memory.insert(key, mark);
            self.learned = true;
        }
        Ok(Bag::default().with("Antwort", cut(&String::from_utf8_lossy(&data))).with("Geändert", if changed { "Ja" } else { "Nein" }))
    }
    pub unsafe fn notify(&mut self, text: &str, silent: bool) -> Result<(), String> {
        use nt::notify::{NOTIFY_SHOW, NOTIFY_SILENT};
        type Notify = unsafe extern "system" fn(u32, u32, u32, u32, *const nt::Text, *const nt::Text) -> nt::Status;
        let notify = rahmen::optional::<Notify>("ntdll.dll", c"NyuNotify").ok_or("Mitteilungen gibt es nur unter NyuOS.")?;
        if self.window == 0 {
            // Ein Fenster, das niemand sieht: Ohne eines darf sich kein Programm melden.
            self.window = gui::CreateWindowExW(0, wide("Static").as_ptr(), wide(&self.title).as_ptr(), 0x8000_0000, 0, 0, 0, 0, 0, 0, 0, 0);
        }
        self.notice += 1;
        let (title, text): (Vec<u16>, Vec<u16>) = (self.title.encode_utf16().take(120).collect(), text.encode_utf16().take(800).collect());
        let answer = notify(NOTIFY_SHOW | if silent { NOTIFY_SILENT } else { 0 }, (self.window >> 4) as u32, 0, self.notice, &nt::Text::new(&title), &nt::Text::new(&text));
        if answer == nt::Status::SUCCESS { Ok(()) } else { Err("Die Mitteilung ließ sich nicht zeigen.".into()) }
    }
    unsafe fn slip(&self, text: &str) -> Result<(), String> {
        use ideenblatt::board::{read_inbox, write_inbox};
        let path = format!(r"{}\Ideen\Eingang.md", files::folder(Place::Documents));
        let old = match files::read(&path, 64 << 20) {
            Ok(data) => read_inbox(&String::from_utf8_lossy(&data)),
            Err(2 | 3) => Vec::new(),
            Err(code) => return Err(why(code, "Eingang.md", "gelesen")),
        };
        let all: Vec<String> = [text.to_string()].into_iter().chain(old).collect();
        files::write(&path, write_inbox(&all).as_bytes()).map_err(|code| why(code, "Eingang.md", "geschrieben"))
    }
}
impl World for Real<'_> {
    fn act(&mut self, node: &Node, bag: &Bag, dry: bool) -> Result<Bag, String> {
        unsafe {
            match node.kind {
                Kind::Move | Kind::Copy => self.bring(node, bag, dry),
                Kind::Rename => self.rename(node, bag, dry),
                Kind::Bin => {
                    let path = bag.get("Datei").ok_or("Davor gibt es keine Datei.")?;
                    let name = split(path).1;
                    if dry {
                        sys::info(path).ok_or_else(|| why(2, name, "gelöscht"))?;
                        return Ok(self.note("Würde in den Papierkorb gelegt".into()));
                    }
                    match papierkorb::throw(&path.encode_utf16().collect::<Vec<u16>>()) {
                        Ok(_) => Ok(Bag::default()),
                        Err(papierkorb::ALREADY_THERE) => Err(format!("Für „{name}“ gibt es dort keinen Papierkorb.")),
                        Err(code) => Err(why(code, name, "gelöscht")),
                    }
                }
                Kind::Open => {
                    let (what, arguments) = (node.get("Was"), bag.fill(node.get("Angaben"), Into::Command)?);
                    if dry {
                        return Ok(self.note(format!("Würde geöffnet {arguments}").trim().into()));
                    }
                    if sys::open(0, what, &arguments) { Ok(Bag::default()) } else { Err(format!("„{}“ ließ sich nicht öffnen.", split(what).1)) }
                }
                Kind::Command => {
                    let line = bag.fill(node.get("Befehl"), Into::Command)?;
                    if dry { Ok(self.note(format!("Würde ausgeführt: {line}")).with("Ausgabe", "")) } else { self.command(&line) }
                }
                Kind::Notify => {
                    let text = bag.fill(node.get("Text"), Into::Text)?;
                    if dry { Ok(self.note(format!("Würde gezeigt: {text}"))) } else { self.notify(&text, node.is_on("Ohne Ton")).map(|()| Bag::default()) }
                }
                Kind::Web => self.web(node, bag, dry),
                Kind::Note => {
                    let text = bag.fill(node.get("Text"), Into::Text)?;
                    if dry { Ok(self.note(format!("Würde abgelegt: {text}"))) } else { self.slip(&text).map(|()| Bag::default()) }
                }
                _ => Ok(Bag::default()),
            }
        }
    }
    fn files(&mut self, folder: &str, deep: bool) -> Result<Vec<Bag>, String> {
        let now = sys::now();
        let (mut all, mut open) = (Vec::new(), vec![folder.to_string()]);
        while let Some(place) = open.pop() {
            let list = match unsafe { sys::list(&place) } {
                Ok(list) => list,
                // Darunter darf etwas verschlossen sein, der Ordner selbst nicht.
                Err(_) if place != folder => continue,
                Err(2 | 3) => return Err(format!("Den Ordner „{folder}“ gibt es nicht.")),
                Err(code) => return Err(why(code, folder, "gelesen")),
            };
            for (name, found) in list {
                let path = join(&place, &name);
                if found.is_folder() {
                    if deep {
                        open.push(path);
                    }
                } else if ending(&name).eq_ignore_ascii_case("crdownload") || ending(&name).eq_ignore_ascii_case("part") {
                    // Lädt noch.
                } else if all.len() == FILES {
                    return Err(format!("In „{folder}“ liegen mehr als {FILES} Dateien."));
                } else {
                    all.push(describe(&path, sys::size(&found), sys::local(found.written()), now));
                }
            }
            if self.is_stopped() {
                break;
            }
        }
        self.roots.push(folder.into());
        Ok(all)
    }
    fn rest(&mut self, seconds: u32) -> bool {
        let end = unsafe { GetTickCount64() } + u64::from(seconds) * 1000;
        while unsafe { GetTickCount64() } < end {
            if self.is_stopped() {
                return false;
            }
            unsafe { Sleep(100) };
        }
        true
    }
    fn is_stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
    fn told(&mut self, event: Event) {
        (self.tell)(event);
    }
}
/// Womit ein Lauf von Hand beginnt: mit dem, was den Auslöser zuletzt ausgelöst hätte
pub unsafe fn start_values(flow: &Flow) -> Result<Bag, String> {
    let Some(start) = flow.start() else { return Ok(Bag::default()) };
    match start.kind {
        Kind::File => {
            let folder = start.get("Ordner");
            let list = sys::list(folder).map_err(|_| format!("Den Ordner „{folder}“ gibt es nicht."))?;
            let newest = list.iter().filter(|(name, found)| !found.is_folder() && fits(&Bag::default().with("Endung", ending(name)), start.get("Art"))).max_by_key(|one| one.1.written());
            let (name, _) = newest.ok_or("Zum Ausprobieren muss dort schon eine passende Datei liegen.")?;
            file(&join(folder, name)).ok_or_else(|| why(2, name, "gelesen"))
        }
        Kind::Drive => {
            let letter = sys::drives().into_iter().find(|letter| sys::is_removable(*letter)).ok_or("Steck zum Ausprobieren einen USB-Stick an.")?;
            Ok(drive(letter))
        }
        Kind::Program => Ok(Bag::default().with("Programm", start.get("Programm"))),
        _ => Ok(Bag::default()),
    }
}
pub unsafe fn drive(letter: char) -> Bag {
    Bag::default().with("Laufwerk", format!("{letter}:\\")).with("Name", sys::label(letter).unwrap_or_default())
}
pub unsafe fn found_file(path: &str) -> Option<Bag> {
    file(path)
}
pub struct Order<'a> {
    pub file: &'a str,
    pub flow: &'a Flow,
    /// `None`: von Hand, beim Auslöser
    pub begin: Option<Begin>,
    pub dry: bool,
    /// Fenster, in dem jemand zusieht. Ohne eines kommen Fehler als Mitteilung.
    pub window: u64,
}
pub struct Done {
    pub report: Report,
    pub line: Line,
    /// Was dabei irgendwo neu entstanden ist
    pub made: Vec<String>,
}
/// Führt eine Automation aus und hält fest, wie es lief.
pub unsafe fn carry_out(store: &Store, order: Order, stop: &AtomicBool, tell: &dyn Fn(Event)) -> Done {
    let _turn = (!order.dry).then(|| Turn::take(order.file));
    let (begin, clock) = (sys::now(), GetTickCount64());
    let mut world = Real { stop, tell, window: order.window, title: order.flow.name.clone(), roots: Vec::new(), made: Vec::new(), memory: store.memory(order.file), learned: false, notice: sys::now() as u32 & 0xffff };
    let always = |bag: Bag| {
        let mut all = moment(begin);
        all.add(bag);
        all
    };
    let how = match order.begin {
        Some(how) => Ok(how),
        None => start_values(order.flow).map(Begin::Start),
    };
    let report = match how {
        Ok(how) => {
            let how = match how {
                Begin::Start(bag) => Begin::Start(always(bag)),
                Begin::Again(all) => Begin::Again(all.into_iter().map(|(id, bag)| (id, always(bag))).collect()),
                Begin::Only(id, bag) => Begin::Only(id, always(bag)),
            };
            run(order.flow, how, order.dry, &mut world)
        }
        Err(text) => {
            let node = order.flow.start().map_or(0, |start| start.id);
            Report { marks: vec![Mark { node, good: 0, bad: 1 }], failures: vec![Failure { node, bag: Bag::default(), text }], failed: 1, ..Report::default() }
        }
    };
    let text = report.failures.first().map_or(String::new(), |failure| failure.text.clone());
    let line = Line { start: begin, took: GetTickCount64() - clock, failed: report.failed, stopped: report.stopped, file: order.file.into(), name: order.flow.name.clone(), text };
    if !order.dry {
        if world.learned {
            store.remember(order.file, &world.memory);
        }
        store.ran(&report, &line);
        if order.window == 0 && report.failed > 0 && order.flow.trouble != Trouble::Quiet {
            let more = if report.failed > 1 { format!("\nUnd {} weitere Fehler", report.failed - 1) } else { String::new() };
            _ = world.notify(&format!("{}{more}", line.text), false);
        }
    }
    Done { report, line, made: world.made }
}
/// Nur zum Melden
pub unsafe fn teller(title: &str) -> Real<'static> {
    static NEVER: AtomicBool = AtomicBool::new(false);
    Real { stop: &NEVER, tell: &|_| {}, window: 0, title: title.into(), roots: Vec::new(), made: Vec::new(), memory: BTreeMap::new(), learned: false, notice: sys::now() as u32 & 0xffff }
}
