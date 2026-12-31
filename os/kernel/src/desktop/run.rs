// SPDX-License-Identifier: GPL-2.0-or-later
//! „Ausführen“ (Starttaste+R): ein Feld für Programme, Ordner und Adressen. Darunter steht, was aufgeht, bevor man es öffnet.
//!
//! Was es unter bekannten Namen gibt, steht gleich da. Alles, wofür jemand auf den Datenträger sehen muss, holt `shell::run` in einem eigenen
//! Thread. Es ist ein Aufgeklapptes wie das Kontrollzentrum, siehe `popup`.
use super::{field::{Clip, Did, Place, Typed}, news, paint, popup::Spot, start::{FILES, MONITOR, SETTINGS}, *};
use crate::clipboard;
use alloc::{boxed::Box, format};
use core::sync::atomic::AtomicBool;
use dateiart::Kind;
use grafik::{pane::Inks, sign::{self, sign}, theme::DANGER, Canvas, Color, BOLD, CONSOLE, NORMAL};

const WIDTH: i32 = 500;
const PAD: i32 = 16;
/// Überschrift und Feld
const HEAD: i32 = 46;
const FIELD: i32 = 44;
/// Darunter: „Zuletzt“, eine Zeile davon, die Zeile mit dem, was aufgeht, und die Warnung
const TITLE: i32 = 42;
const ROW: i32 = 40;
const HIT: i32 = 54;
const WARN: i32 = 84;
const BUTTON: i32 = 34;
const ICON: i32 = 30;
const SIZE: i32 = 15;
const AWAY: i32 = 8;
/// So viel Zuletzt Geöffnetes steht da.
const SHOWN: usize = 4;
/// Erst ab hier ergänzt es Namen.
const SURE: usize = 2;

/// Was dabei passiert
#[derive(Clone, PartialEq, Debug)]
pub enum Go {
    /// Ordner, Datei oder Adresse
    Open(String),
    /// Programm mit Fenster und was dahinter stand
    Program(String, String),
    /// Diese Zeile läuft in der Konsole, leer öffnet sie nur.
    Console(String),
}
#[derive(Clone, PartialEq, Debug)]
pub enum Icon {
    /// Das Symbol dieses Programms, leer ist die Konsole.
    Program(String),
    Folder,
    File(String),
    Web,
}
#[derive(Clone, PartialEq, Debug)]
pub struct Found {
    pub icon: Icon,
    pub title: String,
    pub about: String,
    pub go: Go,
    /// Auch aus einem Browser eingefügt richtet es nichts an.
    pub harmless: bool,
}
/// Was zu dem Text im Feld bekannt ist
#[derive(Clone, PartialEq, Debug)]
pub enum Answer {
    /// Nichts getippt
    Empty,
    /// Jemand sieht noch nach.
    Busy,
    Found(Found),
    /// Gibt es nicht. Vielleicht war dieser Name gemeint, und so heißt er in der Frage.
    Missing(Option<(String, String)>),
    /// Mehr, als ins Feld passt. Abgeschnitten hieße es vielleicht etwas anderes.
    Long,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    Close,
    Field,
    Browse,
    /// Zeile unter „Zuletzt“
    Row(usize),
    Guess,
    Admin,
    /// „Öffnen“, bei einer Warnung „Verwerfen“
    Go,
    /// „Trotzdem öffnen“
    Anyway,
}
pub struct Run {
    pub text: Box<Typed>,
    answer: Answer,
    /// Etwas davon kam aus einem Browser, und der Benutzer wollte es trotzdem.
    web: bool,
    trusted: bool,
    /// Wo die Tasten gerade sind. Die Maus ändert daran nichts.
    focus: Part,
    /// Schon bestätigt, während noch jemand nachsah: öffnen, sobald es feststeht, `true` als Administrator
    go: Option<bool>,
    /// Was zuletzt geöffnet wurde: wie es heißt und was getippt war
    past: Vec<(String, String)>,
}
impl Run {
    fn warns(&self) -> bool {
        self.web && !self.trusted && match &self.answer {
            Answer::Found(found) => !found.harmless,
            Answer::Missing(_) | Answer::Long => true,
            _ => false,
        }
    }
    fn height(&self) -> i32 {
        let fixed = 2 * PAD + HEAD + FIELD;
        fixed + match &self.answer {
            Answer::Empty if self.past.is_empty() => 0,
            Answer::Empty => TITLE + ROW * self.past.len() as i32,
            _ if self.warns() => 12 + WARN + 14 + BUTTON,
            Answer::Missing(Some(_)) => 10 + HIT + 2 + ROW + 14 + BUTTON,
            _ => 10 + HIT + 14 + BUTTON,
        }
    }
    fn field(area: &Rect) -> Rect {
        Rect::sized(area.left + PAD, area.top + PAD + HEAD, area.width() - 2 * PAD, FIELD)
    }
    fn place(area: &Rect) -> Place {
        let field = Run::field(area);
        Place { room: Rect::new(field.left + 15, field.top, field.right - 48, field.bottom), size: SIZE, dots: None, font: &CONSOLE }
    }
    /// Alles, was sich drücken lässt, in der Reihenfolge der Tabulatortaste
    fn parts(&self, area: &Rect) -> Vec<(Part, Rect)> {
        let field = Run::field(area);
        let row = |top: i32| Rect::sized(field.left, top, field.width(), ROW);
        let mut parts = Vec::from([(Part::Field, Rect { right: field.right - 42, ..field }), (Part::Browse, Rect::sized(field.right - 40, field.top + 6, 32, 32))]);
        if self.answer == Answer::Empty {
            parts.extend((0..self.past.len()).map(|at| (Part::Row(at), row(field.bottom + TITLE + ROW * at as i32))));
        } else {
            if let (Answer::Missing(Some(_)), false) = (&self.answer, self.warns()) {
                parts.push((Part::Guess, row(field.bottom + 10 + HIT + 2)));
            }
            let (left, right) = if self.warns() { ((Part::Anyway, "Trotzdem öffnen"), "Verwerfen") } else { ((Part::Admin, "Als Administrator"), "Öffnen") };
            let width = |text: &str| NORMAL.width(text, TEXT_SIZE) + 28;
            let top = area.bottom - PAD - BUTTON;
            parts.push((left.0, Rect::sized(field.left, top, width(left.1), BUTTON)));
            parts.push((Part::Go, Rect::sized(field.right - width(right), top, width(right), BUTTON)));
        }
        parts.push((Part::Close, Rect::sized(field.right - 36, area.top + PAD, 32, 32)));
        parts
    }
    pub fn spot(&self, area: &Rect, x: i32, y: i32) -> Option<Spot> {
        self.parts(area).into_iter().find(|(part, place)| place.contains(x, y) && self.is_on(*part)).map(|(part, _)| Spot::Run(part))
    }
    /// Lässt sich das gerade drücken?
    fn is_on(&self, part: Part) -> bool {
        match part {
            Part::Go => self.warns() || matches!(self.answer, Answer::Found(_) | Answer::Busy),
            Part::Admin => matches!(&self.answer, Answer::Found(Found { go: Go::Program(..) | Go::Console(_), .. })),
            _ => true,
        }
    }
    /// Hier steht die Eingabetaste, wenn sich etwas geändert hat.
    fn rest(&self) -> Part {
        match &self.answer {
            Answer::Empty if !self.past.is_empty() => Part::Row(0),
            _ if self.warns() => Part::Go,
            Answer::Missing(Some(_)) => Part::Guess,
            _ => Part::Field,
        }
    }
}

/// Worauf ein Name von Windows hier führt
struct Known {
    names: &'static [&'static str],
    /// `None` öffnet das Programm selbst.
    page: Option<&'static str>,
    program: &'static str,
    title: &'static str,
    windows: &'static str,
    ask: &'static str,
}
const CENTER: &str = r"C:\Programme\Admin Center.exe";
const KNOWN: [Known; 18] = {
    const fn program(names: &'static [&'static str], program: &'static str, title: &'static str, windows: &'static str, ask: &'static str) -> Known {
        Known { names, page: None, program, title, windows, ask }
    }
    const fn page(names: &'static [&'static str], page: &'static str, program: &'static str, title: &'static str, windows: &'static str, ask: &'static str) -> Known {
        Known { names, page: Some(page), program, title, windows, ask }
    }
    [
        program(&["taskmgr"], MONITOR, "Systemmonitor", "Task-Manager", "den Systemmonitor"),
        program(&["resmon", "perfmon"], MONITOR, "Systemmonitor", "Ressourcenmonitor", "den Systemmonitor"),
        program(&["control"], SETTINGS, "Einstellungen", "Systemsteuerung", "die Einstellungen"),
        program(&["explorer"], FILES, "Dateien", "Explorer", "„Dateien“"),
        program(&["cleanmgr"], r"C:\Programme\Speicherplatz.exe", "Speicherplatz", "Datenträgerbereinigung", "„Speicherplatz“"),
        page(&["ncpa.cpl"], "ms-settings:network-ethernet", SETTINGS, "Einstellungen › Netzwerk", "Netzwerkverbindungen", "die Netzwerkadapter"),
        page(&["desk.cpl"], "ms-settings:display", SETTINGS, "Einstellungen › Bildschirm", "Anzeige", "die Bildschirmeinstellungen"),
        page(&["timedate.cpl"], "ms-settings:dateandtime", SETTINGS, "Einstellungen › Datum und Uhrzeit", "Datum und Uhrzeit", "Datum und Uhrzeit"),
        page(&["powercfg.cpl"], "ms-settings:powersleep", SETTINGS, "Einstellungen › Energie", "Energieoptionen", "die Energieeinstellungen"),
        page(&["devmgmt.msc"], r"C:\Windows\System32\devmgmt.msc", CENTER, "Admin Center › Geräte", "Geräte-Manager", "die Geräte"),
        page(&["services.msc"], r"C:\Windows\System32\services.msc", CENTER, "Admin Center › Dienste", "Dienste", "die Dienste"),
        page(&["eventvwr.msc", "eventvwr"], r"C:\Windows\System32\eventvwr.msc", CENTER, "Admin Center › Ereignisse", "Ereignisanzeige", "die Ereignisse"),
        page(&["lusrmgr.msc"], r"C:\Windows\System32\lusrmgr.msc", CENTER, "Admin Center › Benutzer", "Lokale Benutzer und Gruppen", "die Benutzer"),
        page(&["taskschd.msc"], r"C:\Windows\System32\taskschd.msc", CENTER, "Admin Center › Aufgabenplaner", "Aufgabenplanung", "den Aufgabenplaner"),
        page(&["systempropertiesadvanced", "sysdm.cpl"], "ms-settings:nyu-1007", CENTER, "Admin Center › Umgebungsvariablen", "Erweiterte Systemeigenschaften", "die Umgebungsvariablen"),
        page(&["hosts"], "ms-settings:nyu-1008", CENTER, "Admin Center › Hosts-Datei", "Hosts-Datei", "die Hosts-Datei"),
        page(&["regedit", "regedt32"], "ms-settings:nyu-1009", CENTER, "Admin Center › Registrierung", "Registrierungs-Editor", "die Registrierung"),
        page(&["wf.msc", "firewall.cpl"], r"C:\Windows\System32\wf.msc", CENTER, "Admin Center › Firewall", "Windows Defender Firewall", "die Firewall"),
    ]
};
impl Known {
    fn found(&self) -> Found {
        let last = self.title.rsplit(" › ").next().unwrap_or(self.title);
        let about = if last == self.windows { "Öffnet diesen Bereich".into() } else { format!("Heißt unter Windows {}", self.windows) };
        let go = self.page.map_or_else(|| Go::Program(self.program.into(), String::new()), |page| Go::Open(page.into()));
        Found { icon: Icon::Program(self.program.into()), title: self.title.into(), about, go, harmless: false }
    }
}
/// Das erste Wort und der Rest. Steht es in Anführungszeichen, dürfen darin Leerzeichen sein.
pub fn split(text: &str) -> (&str, &str) {
    let text = text.trim();
    if let Some(rest) = text.strip_prefix('"') {
        let (word, rest) = rest.split_once('"').unwrap_or((rest, ""));
        return (word, rest.trim());
    }
    text.split_once(char::is_whitespace).map_or((text, ""), |(word, rest)| (word, rest.trim()))
}
fn bare(name: &str) -> String {
    let name = name.to_lowercase();
    name.strip_suffix(".exe").map(String::from).unwrap_or(name)
}
/// `line` läuft in der Konsole, `shown` steht da.
pub fn console(line: String, shown: &str) -> Found {
    let about = if line.is_empty() { "Befehle eingeben".into() } else { format!("Führt aus: {shown}, danach bleibt sie offen") };
    Found { icon: Icon::Program(String::new()), title: "Konsole".into(), about, go: Go::Console(line), harmless: false }
}
/// `cmd` mit dem, was dahinter steht
fn shell(rest: &str) -> Found {
    let (first, line) = split(rest);
    match (&*first.to_lowercase(), line) {
        ("", _) => console(String::new(), ""),
        ("/k", line) if !line.is_empty() => console(line.into(), line),
        ("/c", line) if !line.is_empty() => Found { about: format!("Führt aus: {line}, danach geht sie zu"), ..console(format!("{line} & exit"), line) },
        _ => console(format!("cmd {rest}"), &format!("cmd {rest}")),
    }
}
/// Adresse mit Schema, `C:` ist keines.
fn address(text: &str, browser: Option<&str>) -> Option<Found> {
    let full = if text.get(..4).is_some_and(|start| start.eq_ignore_ascii_case("www.")) { format!("https://{text}") } else { text.into() };
    if !crate::shell::is_address(&full) {
        return None;
    }
    let (scheme, rest) = full.split_once(':')?;
    let (icon, title, about, harmless) = match &*scheme.to_ascii_lowercase() {
        "http" | "https" => {
            // Vor einem @ steht nur ein Name, wohin es geht, steht dahinter.
            let host = rest.trim_start_matches('/').split(['/', '\\', '?', '#']).next().unwrap_or("");
            let host = host.rsplit('@').next().unwrap_or(host);
            if host.is_empty() {
                return None;
            }
            (Icon::Web, host.into(), format!("Öffnet die Seite in {}", browser.unwrap_or("deinem Browser")), true)
        }
        "ms-settings" => (Icon::Program(SETTINGS.into()), "Einstellungen".into(), "Öffnet diesen Bereich".into(), true),
        scheme => (Icon::Web, format!("„{scheme}“-Adresse"), "Öffnet das Programm, das dafür zuständig ist".into(), false),
    };
    Some(Found { icon, title, about, go: Go::Open(full), harmless })
}
/// `\\nas` oder `\\nas\Fotos\Urlaub` öffnet „Dateien“. Ob es den Rechner gibt, zeigt sich erst dort, hier fragt niemand danach: Schon
/// die Frage würde einem fremden Rechner verraten, wer du bist.
fn network(text: &str) -> Option<Found> {
    let path = text.replace('/', "\\").replace('"', "");
    let mut parts = path.split('\\').filter(|part| !part.is_empty());
    let server = parts.next()?;
    let inside: Vec<&str> = parts.collect();
    let last = inside.last().copied().unwrap_or(server);
    // Hinter der Freigabe kann mit einem Punkt eine Datei stehen. Die zeigt „Dateien“ in ihrem Ordner.
    let file = inside.len() > 1 && last.contains('.');
    let path = [&["\\", server][..], &inside].concat().join("\\");
    Some(Found { icon: Icon::Folder, title: last.into(), about: if inside.is_empty() { "Zeigt die Ordner auf diesem Rechner".into() } else { format!("Im Netzwerk auf {server}") },
        go: Go::Program(FILES.into(), format!("{}\"{path}\"", if file { "/zeigen " } else { "" })), harmless: false })
}
/// Wie viele Buchstaben fehlen, zu viel, falsch oder vertauscht sind
fn distance(one: &str, other: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (one.chars().collect(), other.chars().collect());
    let mut rows = Vec::from([(0..=b.len()).collect::<Vec<_>>()]);
    for i in 1..=a.len() {
        let mut row = Vec::from([i]);
        for j in 1..=b.len() {
            let mut least = (rows[i - 1][j] + 1).min(row[j - 1] + 1).min(rows[i - 1][j - 1] + usize::from(a[i - 1] != b[j - 1]));
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                least = least.min(rows[i - 2][j - 2] + 1);
            }
            row.push(least);
        }
        rows.push(row);
    }
    rows[a.len()][b.len()]
}

/// Wofür jemand nachsehen soll, mit der Nummer der Frage
static ASKED: Mutex<(u32, String)> = Mutex::new((0, String::new()));
pub static ASKING: Event = Event::new(false);
/// Der Benutzer hat schon bestätigt, dann hat auch ein Nein keine Zeit.
static HURRY: AtomicBool = AtomicBool::new(false);
pub fn asked() -> (u32, String) {
    ASKED.lock().clone()
}
pub fn is_asked(number: u32) -> bool {
    ASKED.lock().0 == number
}
pub fn hurries() -> bool {
    HURRY.load(Relaxed)
}
fn ask(text: String) {
    let mut asked = ASKED.lock();
    *asked = (asked.0.wrapping_add(1), text);
    HURRY.store(false, Relaxed);
    drop(asked);
    ASKING.signal();
}
/// Was `shell::run` herausgefunden hat
pub fn tell(number: u32, answer: Answer) {
    with(|desktop| if is_asked(number) {
        desktop.set_answer(answer);
    });
}
/// Was der Schreibtisch selbst schon weiß, für Text, in dem Variablen ersetzt sind
pub fn known(text: &str) -> Option<Answer> {
    with(|desktop| desktop.look_up(text)).flatten()
}
/// Womit ein vertippter Name am ehesten gemeint war
pub fn guess(text: &str) -> Option<(String, String)> {
    with(|desktop| desktop.guess(text)).flatten()
}
/// Gewählte Programme mit dem, was dahinter stand, und ob als Administrator
static ORDERS: Mutex<VecDeque<(String, String, bool)>> = Mutex::new(VecDeque::new());
pub fn next_order() -> Option<(String, String, bool)> {
    ORDERS.lock().pop_front()
}
/// Startet ein Programm von NyuOS mit diesen Angaben.
pub fn order(path: &str, arguments: &str) {
    let mut orders = ORDERS.lock();
    if orders.len() < 8 {
        super::launch::choose(Some(path));
        orders.push_back((path.into(), arguments.into(), false));
    }
    drop(orders);
    start::WANTED.signal();
}
/// Der Benutzer möchte eine Datei auswählen.
static BROWSE: AtomicBool = AtomicBool::new(false);
pub fn wants_browse() -> bool {
    BROWSE.swap(false, Relaxed)
}
/// Zeigt es wieder, mit der ausgewählten Datei.
pub fn show(user: u32, path: &str) {
    with(|desktop| if desktop.session == user && desktop.is_open() {
        desktop.show_run();
        desktop.fill_run(path);
    });
}

impl Desktop {
    fn run(&self) -> Option<(&Run, Rect)> {
        self.popup.as_ref().and_then(popup::Popup::run)
    }
    fn run_mut(&mut self) -> Option<&mut Run> {
        self.popup.as_mut().and_then(popup::Popup::run_mut)
    }
    pub fn has_run(&self) -> bool {
        self.run().is_some()
    }
    /// Starttaste+R
    pub fn toggle_run(&mut self) {
        if self.has_run() { self.close_popup() } else { self.show_run() }
    }
    /// Öffnet es mit diesem Text aus einem Browser. Gestartet wird er erst hier, nach der Warnung.
    pub fn offer_run(&mut self, text: &str) {
        self.show_run();
        if let Some(run) = self.run_mut() {
            run.web = true;
        }
        self.fill_run(text);
    }
    fn show_run(&mut self) {
        self.close_start();
        self.come_here();
        self.ready_console_icon();
        let past = self.start.memory.runs.iter().take(SHOWN).filter_map(|line| line.split_once('|')).map(|(title, text)| (title.into(), text.into())).collect();
        let mut run = Run { text: Typed::long(), answer: Answer::Empty, web: false, trusted: false, focus: Part::Field, go: None, past };
        run.focus = run.rest();
        let area = self.run_area(run.height());
        self.open_run(area, run);
        start::sight::ask_facts();
    }
    fn run_area(&self, height: i32) -> Rect {
        self.beside_bar(self.along(self.ring_middle(self.dock.here)), (WIDTH, height), AWAY)
    }
    /// Nach jeder Änderung: neu ansehen, was im Feld steht. `typed`: Es kam gerade ein Zeichen dazu.
    fn change_run(&mut self, typed: bool) {
        if typed {
            self.complete_run();
        }
        let Some(run) = self.run_mut() else { return };
        (run.go, run.trusted) = (None, run.trusted && !run.text.is_empty());
        let (text, long) = (run.text.with(|text| String::from(text.trim())), run.text.is_cut());
        if text.is_empty() {
            run.web = false;
        }
        let answer = if long { Some(Answer::Long) } else { self.look_up(&text) };
        let waits = answer.is_none();
        // Auch ohne Frage gilt eine alte Antwort jetzt nicht mehr.
        ask(if waits { text } else { String::new() });
        self.set_answer(answer.unwrap_or(Answer::Busy));
    }
    fn set_answer(&mut self, answer: Answer) {
        self.damage_popup();
        let Some(run) = self.run_mut() else { return };
        run.answer = answer;
        run.focus = run.rest();
        let (height, go) = (run.height(), if run.answer == Answer::Busy { None } else { run.go.take() });
        let area = self.run_area(height);
        if let Some(popup) = &mut self.popup {
            popup.area = area;
        }
        self.damage_popup();
        self.look();
        if let Some(admin) = go.filter(|_| self.run().is_some_and(|(run, _)| !run.warns())) {
            self.go_run(admin);
        }
    }
    fn fill_run(&mut self, text: &str) {
        let Some(run) = self.run_mut() else { return };
        run.text.fill(text);
        self.change_run(false);
    }
    /// Ergänzt den Namen, den es gibt. Der Rest ist markiert, wer weitertippt, überschreibt ihn.
    fn complete_run(&mut self) {
        let Some((run, _)) = self.run() else { return };
        let Some(text) = run.text.at_end().then(|| run.text.with(str::to_lowercase)).filter(|text| text.chars().count() >= SURE && !text.contains(char::is_whitespace)) else { return };
        let past = run.past.iter().map(|one| &*one.1);
        let names = KNOWN.iter().flat_map(|known| known.names).copied();
        let programs = self.start.programs().filter(|entry| !entry.helper).flat_map(|entry| [&*entry.file, &*entry.name]);
        // Umwandeln kann die Länge ändern, deshalb vergleicht es Zeichen für Zeichen.
        let rest = past.chain(names).chain(programs).filter(|name| name.to_lowercase().starts_with(&text)).map(|name| name.chars().skip(text.chars().count()).collect::<Vec<_>>()).next();
        if let (Some(rest), Some(run)) = (rest.filter(|rest| !rest.is_empty()), self.run_mut()) {
            run.text.complete(&rest);
        }
    }
    /// Alles, was ohne Datenträger feststeht
    fn look_up(&self, text: &str) -> Option<Answer> {
        if text.is_empty() {
            return Some(Answer::Empty);
        }
        if text.trim_start_matches('"').starts_with(r"\\") || text.starts_with("//") {
            return Some(network(text).map_or(Answer::Missing(None), Answer::Found));
        }
        // Darin stehen Namen, die erst jemand ersetzen muss.
        if text.matches('%').count() > 1 {
            return None;
        }
        let whole = text.trim_matches('"');
        let (word, rest) = split(text);
        if let Some(found) = address(whole, self.start.browser()) {
            return Some(Answer::Found(found));
        }
        let find = |name: &str| {
            let name = bare(name);
            if let Some(known) = KNOWN.iter().find(|known| known.names.contains(&&*name)) {
                return Some(known.found());
            }
            let entry = self.start.programs().filter(|entry| entry.file.to_lowercase() == name || entry.name.to_lowercase() == name).min_by_key(|entry| entry.helper)?;
            if entry.path.is_empty() {
                return Some(console(String::new(), ""));
            }
            let about = if entry.about.is_empty() { entry.path.clone() } else { entry.about.clone() };
            Some(Found { icon: Icon::Program(entry.path.clone()), title: entry.name.clone(), about, go: Go::Program(entry.path.clone(), String::new()), harmless: false })
        };
        if bare(word) == "cmd" {
            return Some(Answer::Found(shell(rest)));
        }
        // `explorer` mit einem Ordner dahinter meint den Ordner.
        if bare(word) == "explorer" && !rest.is_empty() && !rest.starts_with('/') {
            return self.look_up(rest);
        }
        if let Some(found) = find(whole) {
            return Some(Answer::Found(found));
        }
        let mut found = find(word)?;
        if let Go::Program(_, arguments) = &mut found.go {
            *arguments = rest.into();
            found.about = format!("Startet mit: {rest}");
        }
        Some(Answer::Found(found))
    }
    fn guess(&self, text: &str) -> Option<(String, String)> {
        let word = bare(split(text).0);
        let most = match word.chars().count() {
            0..3 => return None,
            3..5 => 1,
            _ => 2,
        };
        let known = KNOWN.iter().flat_map(|known| known.names.iter().map(|&name| (name, known.ask.into())));
        let programs = self.start.programs().filter(|entry| !entry.helper && !entry.path.is_empty()).map(|entry| (&*entry.file, format!("„{}“", entry.name)));
        let (_, name, what) = known.chain([("cmd", "die Konsole".into())]).chain(programs)
            .map(|(name, what)| (distance(&word, &name.to_lowercase()), name, what)).filter(|one| one.0 <= most).min_by_key(|one| one.0)?;
        Some((name.into(), format!("Meintest du {what}?")))
    }

    pub fn use_run(&mut self, part: Part) {
        let Some(run) = self.run_mut() else { return };
        match part {
            Part::Close => self.close_popup(),
            Part::Field => {}
            Part::Browse => {
                self.close_popup();
                BROWSE.store(true, Relaxed);
                start::WANTED.signal();
            }
            Part::Row(at) => if let Some((_, text)) = run.past.get(at).cloned() {
                self.fill_run(&text);
                self.go_run(false);
            },
            // Erst steht es im Feld, geöffnet wird es damit noch nicht.
            Part::Guess => if let Answer::Missing(Some((name, _))) = &run.answer {
                let name = name.clone();
                self.fill_run(&name);
            },
            Part::Anyway => {
                run.trusted = true;
                self.go_run(false);
            }
            Part::Go if run.warns() => self.fill_run(""),
            Part::Go => self.go_run(false),
            Part::Admin => self.go_run(true),
        }
    }
    /// Öffnet, was im Feld steht. Steht noch nicht fest, was das ist, gleich danach.
    fn go_run(&mut self, admin: bool) {
        let Some(run) = self.run_mut() else { return };
        if run.answer == Answer::Busy {
            run.go = Some(admin);
            return HURRY.store(true, Relaxed);
        }
        let Answer::Found(found) = &run.answer else {
            // Nach „Trotzdem öffnen“ steht hier vielleicht, dass es das nicht gibt.
            run.focus = run.rest();
            let answer = run.answer.clone();
            return self.set_answer(answer);
        };
        if run.warns() || admin && !run.is_on(Part::Admin) {
            return;
        }
        let (found, text) = (found.clone(), run.text.with(|text| String::from(text.trim())));
        self.close_popup();
        // Ein Kennwort in der Zeile soll nirgends stehen bleiben.
        if !konten::geheim::is_secret(&text) {
            let title = found.title.rsplit(" › ").next().unwrap_or("").replace('|', " ");
            self.change_memory(|memory| memory.ran(&title, &text));
        }
        match found.go {
            Go::Open(path) => start::choose_path(path),
            Go::Program(path, arguments) => {
                launch::choose(Some(&path));
                ORDERS.lock().push_back((path, arguments, admin));
                start::WANTED.signal();
            }
            Go::Console(line) => self.run_line(admin, &line),
        }
    }

    pub fn run_key(&mut self, key: &Key, keyboard: &Keyboard) {
        let (shift, control) = (keyboard.shift != [false; 2], keyboard.control && !keyboard.alt_gr);
        let Some((run, area)) = self.run() else { return };
        let focus = run.focus;
        let buttons = !matches!(focus, Part::Field | Part::Row(_));
        let to = match key.code {
            0x1b => return self.close_popup(),
            0x0d if control && shift => return self.use_run(if run.warns() { Part::Go } else { Part::Admin }),
            0x0d if focus == Part::Field => return self.use_run(Part::Go),
            0x0d => return self.use_run(focus),
            0x20 if buttons && !run.text.with(|text| text.ends_with('"')) && focus != run.rest() => return self.use_run(focus),
            0x09 | 0x26 | 0x28 => {
                let all: Vec<Part> = run.parts(&area).into_iter().map(|one| one.0).filter(|&part| run.is_on(part) && (key.code == 0x09 || matches!(part, Part::Field | Part::Row(_) | Part::Guess))).collect();
                let at = all.iter().position(|&part| part == focus).unwrap_or(0);
                all[(at + if key.code == 0x26 || shift && key.code == 0x09 { all.len() - 1 } else { 1 }) % all.len()]
            }
            // Aus der Liste nehmen
            0x2e if matches!(focus, Part::Row(_)) => {
                let Part::Row(at) = focus else { return };
                let text = run.past[at].1.clone();
                self.change_memory(|memory| memory.runs.retain(|line| line.split_once('|').is_none_or(|one| one.1 != text)));
                self.damage_popup();
                if let Some(run) = self.run_mut() {
                    run.past.remove(at);
                }
                return self.set_answer(Answer::Empty);
            }
            _ => {
                let pastes = key.c == Some('\u{16}') || key.code == 0x2d && shift;
                let Some(run) = self.run_mut() else { return };
                let did = run.text.key(key, keyboard, Clip::User);
                if did == Did::Changed && pastes && clipboard::is_from_web() {
                    (run.web, run.trusted) = (true, false);
                }
                return match did {
                    Did::Nothing => {}
                    Did::Moved => self.damage_popup(),
                    Did::Changed => self.change_run(!pastes && !control && key.c.is_some_and(|c| !c.is_control())),
                };
            }
        };
        if let Some(run) = self.run_mut() {
            run.focus = to;
        }
        self.damage_popup();
    }
    /// Die Maustaste ging im Feld hinunter.
    pub fn press_run(&mut self) {
        let (x, shift) = (self.pointer.0, self.has_shift());
        let Some((_, area)) = self.run() else { return };
        if let Some(run) = self.run_mut() {
            run.focus = Part::Field;
            run.text.press(x, &Run::place(&area), shift);
        }
        self.damage_popup();
    }
    pub fn drag_run(&mut self) {
        let x = self.pointer.0;
        let Some((_, area)) = self.run() else { return };
        if self.run_mut().is_some_and(|run| run.text.drag(x, &Run::place(&area))) {
            self.damage_popup();
        }
    }
    pub fn release_run(&mut self) {
        if let Some(run) = self.run_mut() {
            run.text.release();
        }
    }

    pub fn run_content(&self, canvas: &mut Canvas, cache: &mut TextCache, inks: Inks, under: Option<Part>) {
        let Some((run, area)) = self.run() else { return };
        let (field, parts, warns) = (Run::field(&area), run.parts(&area), run.warns());
        // Auf dunklem Glas heller, wie in den Fragen
        let danger = if inks.ink == 0xffffff { grafik::mix(DANGER, 0xffffff, 130) } else { DANGER };
        let lit = |part: Part| run.is_on(part) && (under == Some(part) || run.focus == part);
        let center = |place: &Rect, font: &grafik::Font, size: i32| place.top + (place.height() + 1 - font.line(size)) / 2;
        canvas.text(cache, &BOLD, 16, area.left + PAD + 6, area.top + PAD + (32 - BOLD.line(16)) / 2, "Ausführen", inks.ink);
        let bad = matches!(run.answer, Answer::Missing(_) | Answer::Long) && !warns;
        paint::field(canvas, &field, 11, 2, (if bad { danger } else { inks.ink }, 255), inks.field);
        let place = Run::place(&area);
        if run.text.is_empty() {
            canvas.text_within(cache, &CONSOLE, SIZE, place.room.left, center(&field, &CONSOLE, SIZE), place.room.width(), "Programm, Ordner oder Adresse", inks.faint);
        }
        let caret = run.text.draw(canvas, cache, &place, true, grafik::accent(self.tint), inks.ink);
        canvas.fill(&Rect::sized(caret, field.top + (FIELD - 19) / 2, 1, 19), inks.ink);
        // Neben dem Feld stehen Name und Erklärung untereinander.
        let two = |canvas: &mut Canvas, cache: &mut TextCache, left: i32, top: i32, title: &str, about: &str| {
            canvas.text_within(cache, &BOLD, TEXT_SIZE, left, top + (18 - BOLD.line(TEXT_SIZE)) / 2, field.right - 10 - left, title, inks.ink);
            canvas.text_within(cache, &NORMAL, SMALL_SIZE, left, top + 18 + (18 - NORMAL.line(SMALL_SIZE)) / 2, field.right - 10 - left, about, inks.second);
        };
        let top = field.bottom + 10 + (HIT - 36) / 2;
        let warning = |canvas: &mut Canvas, cache: &mut TextCache, title: &str, about: &str| {
            sign(canvas, sign::WARNING, field.left + 9, top + 6, 24, danger);
            two(canvas, cache, field.left + 45, top, title, about);
        };
        match &run.answer {
            _ if warns => {
                let card = Rect::sized(field.left, field.bottom + 12, field.width(), WARN);
                paint::plate(canvas, &card, 12, inks.hover);
                sign(canvas, sign::WARNING, card.left + 14, card.top + 12, 22, danger);
                let (left, right) = (card.left + 48, card.right - 14);
                canvas.text_within(cache, &BOLD, TEXT_SIZE, left, card.top + 13, right - left, "Das hast du aus dem Browser kopiert", inks.ink);
                const WHY: &str = "Eine echte Webseite verlangt nie, dass du hier etwas einfügst. Mit solchen Befehlen kommen Schadprogramme auf den Rechner.";
                for (line, text) in (0..).zip(news::wrapped(WHY, right - left, 2, |text| NORMAL.width(text, SMALL_SIZE))) {
                    canvas.text(cache, &NORMAL, SMALL_SIZE, left, card.top + 34 + 19 * line, &text, inks.ink);
                }
            }
            Answer::Empty => if !run.past.is_empty() {
                canvas.text(cache, &NORMAL, SMALL_SIZE, field.left + 10, field.bottom + 12, "Zuletzt", inks.second);
            },
            Answer::Busy => two(canvas, cache, field.left + 10, top, &run.text.with(|text| String::from(text.trim())), "Sieht nach …"),
            Answer::Found(found) => {
                self.run_icon(canvas, cache, &found.icon, (field.left + 10, top + 3), inks.ink);
                two(canvas, cache, field.left + 10 + ICON + 12, top, &found.title, &found.about);
            }
            Answer::Missing(_) => {
                let name = run.text.with(|text| String::from(split(text).0));
                warning(canvas, cache, &format!("„{}“ gibt es hier nicht", notice::shorten(&name, 260, |text| BOLD.width(text, TEXT_SIZE))), "Prüf die Schreibweise oder such im Startmenü.");
            }
            Answer::Long => warning(canvas, cache, "Das ist zu lang", "Hier passen höchstens 260 Zeichen hinein. In der Konsole geht mehr."),
        }
        for (part, place) in &parts {
            let lit = lit(*part);
            let mut pill = |text: &str, strong: bool| {
                let on = run.is_on(*part);
                let alpha = |(color, alpha): (Color, u32)| (color, if on { alpha } else { alpha * 45 / 100 });
                // Ohne Glas wäre die Fläche so weiß wie alles darunter.
                let marked = self.mark_inks(&inks);
                let (back, ink) = if strong { (alpha((marked.0, 255)), marked.1) } else { (alpha(if inks.plate.1 == 255 { inks.hover } else { inks.plate }), if on { inks.ink } else { inks.faint }) };
                if lit {
                    paint::plate(canvas, &place.grown(2), BUTTON / 2 + 2, inks.edge);
                }
                paint::plate(canvas, place, BUTTON / 2, back);
                canvas.text(cache, &NORMAL, TEXT_SIZE, place.left + 14, center(place, &NORMAL, TEXT_SIZE), text, ink);
            };
            match part {
                Part::Field => {}
                Part::Close | Part::Browse => {
                    if lit {
                        paint::plate(canvas, place, 8, inks.hover);
                    }
                    if *part == Part::Close { paint::cross(canvas, place, 9, inks.ink) } else { sign(canvas, sign::DIRECTORY, place.left + 7, place.top + 7, 18, inks.ink) }
                }
                Part::Row(_) | Part::Guess => {
                    let (text, right) = match (&run.answer, part) {
                        (Answer::Missing(Some((name, asks))), _) => (name, asks),
                        (_, Part::Row(at)) => (&run.past[*at].1, &run.past[*at].0),
                        _ => continue,
                    };
                    if lit {
                        paint::plate(canvas, place, 12, inks.hover);
                    }
                    let about = notice::shorten(right, 240, |text| NORMAL.width(text, SMALL_SIZE));
                    let left = place.right - 10 - NORMAL.width(&about, SMALL_SIZE);
                    canvas.text(cache, &NORMAL, SMALL_SIZE, left, center(place, &NORMAL, SMALL_SIZE), &about, inks.second);
                    canvas.text_within(cache, &CONSOLE, TEXT_SIZE, place.left + 10, center(place, &CONSOLE, TEXT_SIZE), left - 20 - place.left, text, inks.ink);
                }
                Part::Go => pill(if warns { "Verwerfen" } else { "Öffnen" }, true),
                Part::Admin => pill("Als Administrator", false),
                Part::Anyway => pill("Trotzdem öffnen", false),
            }
        }
    }
    fn run_icon(&self, canvas: &mut Canvas, _cache: &mut TextCache, icon: &Icon, at: (i32, i32), ink: Color) {
        match icon {
            Icon::Program(path) => match self.start.programs().find(|entry| entry.path.eq_ignore_ascii_case(path)) {
                Some(entry) => self.program_into(canvas, entry, 1, at),
                None => dateiart::draw(canvas, Kind::Program, at.0, at.1, ICON, self.tint),
            },
            Icon::Folder => self.file_into(canvas, "", true, at, 30),
            Icon::File(name) => self.file_into(canvas, name, false, at, 30),
            Icon::Web => sign(canvas, sign::GLOBE, at.0 + 3, at.1 + 3, 24, ink),
        }
    }
}

/// Von der Taste bis zu dem, was starten soll
#[cfg(feature = "selftest")]
pub fn test() {
    assert!(distance("taskmrg", "taskmgr") == 1 && distance("", "ab") == 2 && distance("abc", "abc") == 0 && distance("kitten", "sitting") == 3);
    assert!(split(" a  b c ") == ("a", "b c") && split("\"a b\" c") == ("a b", "c") && split("\"a") == ("a", "") && split("") == ("", ""));
    for (text, host) in [("https://nyuos.de/a?b", Some("nyuos.de")), ("www.nyuos.de", Some("www.nyuos.de")), ("http://bank.de@boese.example/", Some("boese.example")), ("https://", None), ("C:\\a", None), ("a b:c", None)] {
        assert!(address(text, None).map(|found| found.title).as_deref() == host, "{text}");
    }
    assert!(!address("search-ms:x", None).unwrap().harmless && address("ms-settings:about", None).unwrap().harmless);
    assert!(shell("").go == Go::Console("".into()) && shell("/k dir /b").go == Go::Console("dir /b".into()) && shell("/C dir").go == Go::Console("dir & exit".into()));

    let press = |d: &mut Desktop, held: &[u8], code: u8, c: Option<char>| {
        let mut keyboard = Keyboard::default();
        (keyboard.shift[0], keyboard.control) = (held.contains(&0x10), held.contains(&0x11));
        for down in [true, false] {
            d.key(Key { code, scan: 1, extended: false, down, c, dead: None }, &keyboard);
        }
    };
    let with_start = |d: &mut Desktop, code: u8| for (code, down) in [(0x5b, true), (code, true), (code, false), (0x5b, false)] {
        d.key(Key { code, scan: 1, extended: false, down, c: None, dead: None }, &Keyboard::default());
    };
    let write = |d: &mut Desktop, text: &str| text.chars().for_each(|c| press(d, &[], 0xff, Some(c)));
    let now = |d: &Desktop| d.run().map(|(run, _)| run.text.with(|text| String::from(text))).unwrap_or_default();
    let answer = |d: &Desktop| d.run().unwrap().0.answer.clone();
    clipboard::clear();
    while next_order().is_some() || start::next_chosen().is_some() {}
    let before = with(|d| {
        d.show_console();
        let before = core::mem::take(&mut d.start.memory.runs);
        with_start(d, b'R');
        assert!(d.has_run() && answer(d) == Answer::Empty);
        with_start(d, b'R');
        assert!(!d.has_run());
        // Ergänzt, und was schon da steht, lässt sich gleich öffnen.
        with_start(d, b'R');
        write(d, "task");
        d.paint();
        assert!(now(d) == "taskmgr" && matches!(answer(d), Answer::Found(found) if found.title == "Systemmonitor"));
        write(d, "X");
        assert!(now(d) == "taskX" && answer(d) == Answer::Busy);
        press(d, &[], 8, Some('\u{8}'));
        assert!(now(d) == "task", "Rücktaste ergänzt nichts");
        write(d, "m");
        press(d, &[], 0x0d, None);
        assert!(!d.has_run() && d.start.memory.runs == ["Systemmonitor|taskmgr"]);
        before
    }).unwrap();
    assert!(next_order() == Some((MONITOR.into(), String::new(), false)));
    with(|d| {
        // Als Administrator, und danach steht es unter „Zuletzt“.
        with_start(d, b'R');
        write(d, "control.exe");
        press(d, &[0x10, 0x11], 0x0d, None);
        assert!(!d.has_run());
        with_start(d, b'R');
        assert!(d.run().unwrap().0.past.len() == 2 && d.run().unwrap().0.focus == Part::Row(0));
        d.paint();
        press(d, &[], 0x28, None);
        press(d, &[], 0x0d, None);
    }).unwrap();
    assert!(next_order() == Some((SETTINGS.into(), String::new(), true)) && next_order() == Some((MONITOR.into(), String::new(), false)));
    with(|d| {
        // Vertippt: Es bleibt offen, und der Vorschlag kommt erst ins Feld.
        with_start(d, b'R');
        write(d, "taskmrg");
        assert!(answer(d) == Answer::Busy);
        press(d, &[], 0x0d, None);
        let guess = d.guess("taskmrg");
        assert!(guess == Some(("taskmgr".into(), "Meintest du den Systemmonitor?".into())));
        d.set_answer(Answer::Missing(guess));
        d.paint();
        assert!(now(d) == "taskmrg" && d.run().unwrap().0.focus == Part::Guess);
        press(d, &[], 0x0d, None);
        assert!(d.has_run() && now(d) == "taskmgr" && matches!(answer(d), Answer::Found(_)));
        // Im Netzwerk
        for (text, title, line) in [(r"\\nas", "nas", r#""\\nas""#), (r"//nas/Fotos/", "Fotos", r#""\\nas\Fotos""#), (r#""\\nas\Fotos\Mein Urlaub""#, "Mein Urlaub", r#""\\nas\Fotos\Mein Urlaub""#),
            (r"\\nas\Fotos\a.jpg", "a.jpg", r#"/zeigen "\\nas\Fotos\a.jpg""#)] {
            d.fill_run(text);
            d.paint();
            assert!(matches!(answer(d), Answer::Found(found) if found.title == title && !found.harmless && found.go == Go::Program(FILES.into(), line.into())));
        }
        // Kein Rechner und zu lang
        for (text, wanted) in [("\\\\".into(), Answer::Missing(None)), ("a".repeat(300), Answer::Long)] {
            d.fill_run(&text);
            d.paint();
            assert!(answer(d) == wanted);
            press(d, &[], 0x0d, None);
            assert!(d.has_run());
        }
        press(d, &[], 0x1b, None);
        assert!(!d.has_run());
    }).unwrap();
    // Aus dem Browser: Die Eingabetaste verwirft, nur eine Webseite geht ohne Warnung auf.
    let paste = |d: &mut Desktop| press(d, &[0x11], b'V', Some('\u{16}'));
    clipboard::set_text("cmd /k del wichtig.txt");
    clipboard::pretend_web();
    with(|d| {
        with_start(d, b'R');
        paste(d);
        d.paint();
        assert!(d.run().unwrap().0.warns() && d.run().unwrap().0.focus == Part::Go);
        press(d, &[0x10, 0x11], 0x0d, None);
        assert!(d.has_run() && now(d).is_empty());
        paste(d);
        write(d, " ");
        assert!(d.run().unwrap().0.warns(), "Weitertippen hebt die Warnung auf");
        press(d, &[], 0x0d, None);
        assert!(now(d).is_empty() && !d.run().unwrap().0.warns());
        // Mit der Maus auf „Trotzdem öffnen“
        paste(d);
        let (run, area) = d.run().unwrap();
        let place = run.parts(&area).into_iter().find(|one| one.0 == Part::Anyway).unwrap().1;
        assert!(run.spot(&area, place.left + 9, place.top + 9) == Some(Spot::Run(Part::Anyway)));
        d.close_popup();
    }).unwrap();
    clipboard::set_text("https://nyuos.de");
    clipboard::pretend_web();
    with(|d| {
        with_start(d, b'R');
        paste(d);
        assert!(!d.run().unwrap().0.warns());
        press(d, &[], 0x0d, None);
        // In der Verwaltung reicht ein Buchstabe, auch im Untermenü.
        with_start(d, b'X');
        d.paint();
        assert!(d.popup.is_some() && !d.has_run());
        press(d, &[], b'A', Some('a'));
        assert!(d.has_run(), "A öffnet „Ausführen“");
        with_start(d, b'X');
        press(d, &[], b'M', Some('m'));
        assert!(d.popup.is_none());
        with_start(d, b'X');
        press(d, &[], b'U', Some('u'));
        d.paint();
        press(d, &[], b'S', Some('s'));
        assert!(d.popup.is_none() && d.lock.is_some(), "U und S sperren");
        d.lock = None;
        d.held = [0; 4];
        d.damage(d.bounds);
        // Rechtsklick auf den Startknopf, in jeder Lage der Leiste ganz zu sehen
        let look = d.dock.look;
        for side in [nt::option::BAR_TOP, nt::option::BAR_LEFT, nt::option::BAR_RIGHT, look.0] {
            d.set_bar(bar::Look(side));
            let (at, all) = (d.ring_middle(0), d.bounds);
            for buttons in [0, 2, 0] {
                d.mouse(mouse::Event { motion: Motion::By(at.0 - d.pointer.0, at.1 - d.pointer.1), buttons, wheel: 0 });
            }
            let area = d.popup.as_ref().unwrap().area;
            assert!(area.meet(&all) == area && !d.start.open, "{area:?}");
            d.paint();
            d.toggle_run();
            let area = d.run().unwrap().1;
            assert!(area.meet(&all) == area, "{area:?}");
            d.paint();
            d.close_popup();
        }
        d.start.memory.runs = before;
        d.to(d.bounds.right / 2, d.bounds.bottom / 2);
    }).unwrap();
    assert!(start::next_chosen().as_deref() == Some("https://nyuos.de") && start::next_chosen().as_deref() == Some(MONITOR));
    clipboard::clear();
    crate::input::front().take_typed();
    crate::println!("Test Ausführen: OK");
}
