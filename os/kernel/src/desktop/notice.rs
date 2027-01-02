// SPDX-License-Identifier: GPL-2.0-or-later
//! Meldungen unten rechts, etwa über ein abgestürztes Programm. Was auch in der Liste steht, kommt sonst in die Pille, siehe `pill`.
//! Fragen, auf die jemand wartet, stehen in der Mitte, siehe `rights`.
//!
//! Es sind keine Fenster: Sie nehmen niemandem die Tastatur weg, und Programme können sie nicht bedienen. Was ein Programm selbst mitteilt, sieht anders aus als alles vom System: Dort stehen sein Symbol und sein
//! Name, es hat nie Knöpfe und geht von selbst wieder weg. Nachlesen lässt es sich in der Liste, siehe `news`.
use super::*;
use crate::{power::{self, Kind}, services, time};
use alloc::format;
use grafik::{mix, Canvas, Color, BOLD, NORMAL};
use uhrwerk::Ring;
use nt::{option::{BAR_BOTTOM, BAR_RIGHT}, sounds::number, space::Room, Status};

const WIDTH: i32 = 400;
const HEIGHT: i32 = 98;
/// Mit Knöpfen direkt unter dem Text
const THREAT_HEIGHT: i32 = 112;
const BUTTON: (i32, i32) = (92, 32);
/// Farbe eines Laufwerks, wie in „Dateien“
const DRIVE: Color = 0x2f8fe0;
/// Mehr warten nicht, sonst könnte ein Programm den Schreibtisch damit zuschütten.
const MOST: usize = 4;
const SMALL: i32 = 12;
const DETECT: &str = "Layout erkennen";
const FITS: &str = "Passt so";
const SHIELD: [grafik::sign::Stroke; 1] = [grafik::sign::Stroke::Line(&[(100, 30), (155, 50), (155, 100), (140, 140), (100, 170), (60, 140), (45, 100), (45, 50), (100, 30)])];

/// So lange ist zu sehen, was ein Programm mitteilt.
const LASTS: u64 = 7 * SECOND;
/// Höhe einer Zeile seines Texts, und so viele hat er höchstens.
const TEXT_LINE: i32 = 19;
const TEXT_LINES: usize = 3;

pub struct Notice {
    pub title: String,
    pub text: String,
    /// Klein darunter
    pub more: String,
    /// Was davon in der Pille steht, leer = Text und Kleines hintereinander
    pub short: String,
    kind: Purpose,
    /// Nummer in der Liste der Mitteilungen, 0 = steht dort nicht
    pub entry: u32,
    /// Nur bei einem Programm: sein Pfad, und wem ein Klick gemeldet wird
    pub path: String,
    pub answer: Option<news::Answer>,
    /// Das Programm weiß schon, dass es zu sehen war.
    pub shown: bool,
}
/// Dieselbe Meldung kommt nicht doppelt, egal unter welcher Nummer sie in der Liste steht.
impl PartialEq for Notice {
    fn eq(&self, other: &Self) -> bool {
        (&self.title, &self.text, &self.more, self.kind, &self.path) == (&other.title, &other.text, &other.more, other.kind, &other.path)
    }
}
impl Notice {
    /// Steht es in der Liste, und ist es keine Frage?
    pub fn is_noted(&self) -> bool {
        self.entry != 0 && matches!(self.kind, Purpose::Tell | Purpose::Inform | Purpose::Program | Purpose::Space(_) | Purpose::Cleaned | Purpose::Keyboard(_) | Purpose::Rings(_) | Purpose::Focus | Purpose::Care(_) | Purpose::Unpinned)
    }
    /// Ein Timer oder Wecker. Das bleibt groß da, bis jemand darauf antwortet.
    pub fn rings(&self) -> bool {
        matches!(self.kind, Purpose::Rings(_))
    }
    /// Ein Klick darauf öffnet dieses Programm.
    pub fn opens(&self) -> Option<&'static str> {
        match self.kind {
            Purpose::Focus => Some(start::CLOCK),
            Purpose::Care(_) => Some(start::CARE),
            _ => None,
        }
    }
    /// Gilt nur im Augenblick. Es steht nicht in der Liste und wird nicht erst klein.
    pub fn is_brief(&self) -> bool {
        matches!(self.kind, Purpose::Care(_) | Purpose::Unpinned)
    }
    /// A program is no longer pinned to the taskbar. That can be undone.
    pub fn unpins(&self) -> bool {
        self.kind == Purpose::Unpinned
    }
    pub fn mark(&self) -> Option<&'static [grafik::sign::Stroke]> {
        let Purpose::Care(mark) = self.kind else { return self.unpins().then_some(grafik::sign::NAIL_OFF) };
        Some(match mark {
            Mark::Hand => grafik::care::HEART,
            Mark::Clock => grafik::clocks::TIMER,
            Mark::Eye => grafik::sign::EYE,
            Mark::Walk => grafik::care::WALK,
            Mark::Drop => grafik::care::DROP,
        })
    }
    pub fn is_keyboard(&self) -> bool {
        matches!(self.kind, Purpose::Keyboard(_))
    }
    pub fn is_system(&self) -> bool {
        self.kind != Purpose::Program
    }
    /// Vom selben Absender
    pub fn is_from(&self, other: &Notice) -> bool {
        self.kind == other.kind && self.path.eq_ignore_ascii_case(&other.path)
    }
    fn system(title: String, text: String, more: String, kind: Purpose) -> Self {
        Notice { title, text, more, short: String::new(), kind, entry: 0, path: String::new(), answer: None, shown: false }
    }
    pub fn is_good(&self) -> bool {
        self.kind == Purpose::Inform
    }
    pub fn is_drive(&self) -> bool {
        matches!(self.kind, Purpose::Space(_) | Purpose::Cleaned)
    }
    /// Knöpfe in der Pille, der wichtigere zuerst. Ein Programm hat nie welche.
    pub fn choices(&self) -> Option<[(Part, &'static str); 2]> {
        match self.kind {
            Purpose::Space(_) => Some([(Part::Yes, "Aufräumen"), (Part::No, "Nicht mehr melden")]),
            Purpose::Cleaned => Some([(Part::Yes, "Ansehen"), (Part::No, "Nicht mehr von selbst")]),
            Purpose::Keyboard(_) => Some([(Part::Yes, DETECT), (Part::No, FITS)]),
            Purpose::Rings(Ring::Timer(_)) => Some([(Part::Yes, "Fertig"), (Part::No, "+1 Min.")]),
            Purpose::Rings(Ring::Alarm(_)) => Some([(Part::Yes, "Aus"), (Part::No, "Schlummern")]),
            Purpose::Unpinned => Some([(Part::Yes, "Rückgängig"), (Part::No, FITS)]),
            _ => None,
        }
    }
    /// Meldet weiter, was zu freiem Platz oder einer Tastatur gewählt wurde. `false`, wenn es darum nicht geht.
    pub fn answered(&self, part: Part) -> bool {
        if let Purpose::Keyboard(board) = self.kind {
            match part {
                Part::Close => return false,
                Part::No => layouts::want_keep(board),
                _ => layouts::want_detect(),
            }
            return true;
        }
        if let Purpose::Rings(ring) = self.kind {
            want_ring(match (ring, part) {
                (Ring::Timer(id), Part::No) => format!("länger\t{id}\t{}", uhrwerk::MINUTE),
                (Ring::Alarm(id), Part::No) => format!("schlummern\t{id}"),
                (Ring::Timer(id) | Ring::Alarm(id), _) => format!("fertig\t{id}"),
            });
            return true;
        }
        let order = match (self.kind, part) {
            (Purpose::Space(_) | Purpose::Cleaned, Part::Close) => return false,
            (Purpose::Space(letter), Part::No) => Space::Mute(letter),
            (Purpose::Space(letter), _) => Space::Clean(letter),
            (Purpose::Cleaned, Part::No) => Space::Stop,
            (Purpose::Cleaned, _) => Space::Clean(b'C'),
            _ => return false,
        };
        want_space(order);
        true
    }
    /// Überschrift, Text und der Name, den das System für dieses Programm kennt
    pub fn of_program(entry: u32, [title, text, name]: [String; 3], path: String, answer: news::Answer) -> Self {
        let lines = news::wrapped(&text, WIDTH - 74, TEXT_LINES, |text| NORMAL.width(text, TEXT_SIZE));
        Notice { entry, path, answer: Some(answer), ..Notice::system(title, lines.join("\n"), name, Purpose::Program) }
    }
}
#[derive(Clone, Copy, PartialEq)]
enum Purpose {
    /// Ein Klick zeigt das Protokoll.
    Tell,
    /// Etwas ist fertig oder läuft gerade, und nichts ging schief.
    Inform,
    /// Mitteilung eines Programms, ein Klick meldet sich bei ihm.
    Program,
    /// Fragt, ob es trotz offener Fenster ausgehen soll.
    Power,
    /// Der Virenschutz hat etwas gefunden. „Ansehen“ öffnet diese Seite der Einstellungen.
    Threat(&'static str),
    /// Auf diesem Laufwerk wird der Platz knapp.
    Space(u8),
    /// Es wurde von selbst aufgeräumt.
    Cleaned,
    /// Diese Tastatur hat noch niemand eingerichtet.
    Keyboard(u32),
    /// Ein Timer ist um, oder ein Wecker klingelt.
    Rings(Ring),
    /// Beim Fokus fängt eine Runde oder eine Pause an.
    Focus,
    /// Vom Wohlbefinden, mit diesem Zeichen
    Care(Mark),
    /// A program was unpinned from the taskbar.
    Unpinned,
}
/// Zeichen einer Meldung vom Wohlbefinden
#[derive(Clone, Copy, PartialEq)]
pub enum Mark {
    Hand,
    Clock,
    Eye,
    Walk,
    Drop,
}
/// Diese Nummer hat keine Meldung in der Liste.
const NOWHERE: u32 = u32::MAX;
/// Stelle einer Meldung
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Part {
    Body,
    Close,
    Yes,
    No,
}

#[cfg(feature = "selftest")]
impl Notice {
    pub fn new(title: &str) -> Self {
        Notice::system(title.into(), "Text".into(), "Mehr".into(), Purpose::Tell)
    }
    pub fn noted(entry: u32, title: &str, path: &str) -> Self {
        Notice { entry, path: path.into(), ..Notice::new(title) }
    }
    /// Auf diesem Laufwerk wird es eng.
    pub fn drive(entry: u32, letter: u8) -> Self {
        Notice { entry, kind: Purpose::Space(letter), short: "Noch 9 GB von 640 GB frei".into(), ..Notice::new("Daten (D:) ist fast voll") }
    }
    /// Fragt, ob es trotz eines offenen Fensters ausgehen soll.
    pub fn question(number: u32) -> Self {
        Notice { kind: Purpose::Power, more: format!("{number}"), ..Notice::new("Frage") }
    }
}

/// Antwortet dem Benutzer auf etwas, das er gerade gewählt hat. Das springt auch bei „Nicht stören“ auf.
pub fn show(title: String, text: String, more: String) {
    show_about(number("SystemNotification"), services::SEAT, title, text, more, true, false);
}
/// Dasselbe mit einem Text, der mehr als eine Zeile braucht
pub fn tell(title: String, text: &str) {
    show(title, news::wrapped(text, WIDTH - 74, TEXT_LINES, |text| NORMAL.width(text, TEXT_SIZE)).join("\n"), String::new());
}
/// Eine gute Nachricht des Systems
pub fn inform(title: String, text: &str) {
    with(|desktop| if let Some(entry) = desktop.note(services::SEAT, &title, text, true) {
        desktop.show_notice(Notice { entry, ..Notice::system(title, text.into(), String::new(), Purpose::Inform) });
    });
}
/// Meldung über etwas von `seat`. Wer gerade nicht hier sitzt, findet sie später in seiner Liste. Dieselbe kommt nicht doppelt.
fn show_about(sound: usize, seat: u32, title: String, text: String, more: String, asked: bool, seen: bool) {
    with(|desktop| if let Some(entry) = desktop.note(seat, &title, &text, asked).filter(|_| !seen) {
        crate::sound::events::play(desktop.session, sound);
        desktop.show_notice(Notice { entry, ..Notice::system(title, text, more, Purpose::Tell) });
    });
}
/// Der Virenschutz hat bei `seat` etwas getan. `page` ist die Adresse, die „Ansehen“ öffnet.
pub fn threat(seat: u32, title: &str, text: String, page: &'static str) {
    let text = news::wrapped(&text, WIDTH - 74, TEXT_LINES, |text| NORMAL.width(text, TEXT_SIZE)).join("\n");
    // Das ist wichtig genug, um auch bei „Nicht stören“ aufzuspringen.
    with(|desktop| if let Some(entry) = desktop.note(seat, title, &text, true) {
        crate::sound::events::play(desktop.session, number("Virus"));
        desktop.show_notice(Notice { entry, ..Notice::system(title.into(), text, String::new(), Purpose::Threat(page)) });
    });
}
/// Was der Benutzer zu einer Meldung über freien Platz gewählt hat
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Space {
    /// Zeigen, was auf diesem Laufwerk weg kann
    Clean(u8),
    /// Von diesem Laufwerk nichts mehr melden
    Mute(u8),
    /// Nicht mehr von selbst aufräumen
    Stop,
}
static SPACE: Mutex<Vec<Space>> = Mutex::new(Vec::new());
pub fn want_space(order: Space) {
    SPACE.lock().push(order);
    start::WANTED.signal();
}
pub fn next_space() -> Option<Space> {
    SPACE.lock().pop()
}
/// Was zu Timern und Weckern gewählt wurde. Ausgeführt wird es im Thread dafür: Hier ist der Schreibtisch gesperrt, und die Antwort nimmt dort die Meldung weg.
static RINGS: Mutex<Vec<String>> = Mutex::new(Vec::new());
pub fn want_ring(order: String) {
    RINGS.lock().push(order);
    crate::alarm::look_again();
}
pub fn next_ring() -> Option<String> {
    let mut rings = RINGS.lock();
    (!rings.is_empty()).then(|| rings.remove(0))
}
/// Es klingelt. Auch bei „Nicht stören“ ist es zu sehen, denn das hat der Benutzer selbst so gestellt.
pub fn rings(ring: Ring, title: String, text: String) {
    with(|desktop| if let Some(entry) = desktop.note(services::SEAT, &title, &text, true) {
        desktop.drop_notice(Purpose::Rings(ring));
        desktop.show_notice(Notice { entry, ..Notice::system(title, text, String::new(), Purpose::Rings(ring)) });
    });
}
/// Beim Fokus ist etwas um. Liefert, ob es zu sehen ist: Wer selbst „Nicht stören“ gewählt hat, liest es später.
pub fn turned(title: String, text: String) -> bool {
    with(|desktop| {
        let Some(entry) = desktop.note(services::SEAT, &title, &text, !desktop.keeps_quiet()) else { return false };
        desktop.drop_notice(Purpose::Focus);
        desktop.show_notice(Notice { entry, ..Notice::system(title, text, String::new(), Purpose::Focus) });
        true
    }).unwrap_or(false)
}
impl Desktop {
    /// Kurz etwas vom Wohlbefinden. Mit `path` steht das Symbol dieses Programms dabei. Ohne die Pille gibt es das nicht, eine Karte bliebe stehen.
    pub fn tell_care(&mut self, mark: Mark, title: String, text: String, path: String) {
        self.drop_pills(|notice| notice.is_brief(), news::Event::Late, false);
        if !path.is_empty() {
            self.fetch_icon(&path);
        }
        let notice = Notice { entry: NOWHERE, path, ..Notice::system(title, text, String::new(), Purpose::Care(mark)) };
        if self.takes_pill(&notice) {
            self.show_pill(notice, None);
        }
    }
    /// A program is no longer pinned to the taskbar. Like the above this needs the pill.
    pub fn tell_unpinned(&mut self, name: String, open: bool) {
        self.drop_pills(|notice| notice.is_brief(), news::Event::Late, false);
        let (title, text) = if open { ("Gelöst", "Bleibt, solange es offen ist".into()) } else { ("Von der Leiste gelöst", name) };
        let notice = Notice { entry: NOWHERE, ..Notice::system(title.into(), text, String::new(), Purpose::Unpinned) };
        if self.takes_pill(&notice) {
            self.show_pill(notice, None);
        }
    }
}
/// Die Leiste zeigt gleich etwas anderes.
pub fn timers_changed() {
    with(|desktop| desktop.animate_timer());
}
pub fn rings_no_more(ring: Ring) {
    with(|desktop| {
        let kind = Purpose::Rings(ring);
        let waiting = desktop.notices.iter().find(|notice| notice.kind == kind).map(|notice| notice.entry);
        let entry = waiting.or_else(|| desktop.pill_of(|notice| notice.kind == kind));
        desktop.drop_notice(kind);
        // Wer im Programm geantwortet hat, hat es auch gesehen.
        if let Some(entry) = entry {
            desktop.see_entry(entry);
        }
    });
}
/// Auf einem Laufwerk des Benutzers, der hier sitzt, wird der Platz knapp.
pub fn space(letter: u8, label: &str, room: Room, free: u64, all: u64) {
    let name = format!("{} ({}:)", if label.is_empty() { "Laufwerk" } else { label }, char::from(letter));
    let title = format!("{name} {}", if room == Room::Full { "ist fast voll" } else { "wird knapp" });
    let more = if letter == b'C' { " Updates und Programme brauchen bald mehr." } else { "" };
    let short = format!("Noch {} von {} frei", ordner::names::rounded(free, 1024), ordner::names::rounded(all, 1024));
    let text = format!("{short}.{more}");
    let text = news::wrapped(&text, WIDTH - 74, TEXT_LINES, |text| NORMAL.width(text, TEXT_SIZE)).join("\n");
    with(|desktop| if let Some(entry) = desktop.note(services::SEAT, &title, &text, false) {
        // Die Warnung davor stimmt nicht mehr.
        desktop.drop_notice(Purpose::Space(letter));
        desktop.entry_cleans(entry, letter);
        desktop.show_notice(Notice { entry, short, ..Notice::system(title, text, String::new(), Purpose::Space(letter)) });
    });
}
/// Von selbst aufgeräumt: Bytes, dann Dateien je Gruppe, siehe `nt::space::CLEANED`
pub fn cleaned(size: u64, [temp, bin, browsers]: [u32; 3], free: u64) {
    let mut what = Vec::new();
    if bin > 0 {
        what.push(if bin == 1 { "ein Eintrag aus dem Papierkorb".into() } else { format!("{bin} Einträge aus dem Papierkorb") });
    }
    if temp > 0 {
        what.push("alte temporäre Dateien".into());
    }
    if browsers > 0 {
        what.push("Zwischenspeicher der Browser".into());
    }
    let short = format!("Jetzt sind {} frei", ordner::names::rounded(free, 1024));
    let text = format!("Weg: {}. {short}.", what.join(", "));
    let title = format!("{} aufgeräumt", ordner::names::rounded(size, 1024));
    let text = news::wrapped(&text, WIDTH - 74, TEXT_LINES, |text| NORMAL.width(text, TEXT_SIZE)).join("\n");
    with(|desktop| if let Some(entry) = desktop.note(services::SEAT, &title, &text, false) {
        desktop.drop_notice(Purpose::Cleaned);
        desktop.entry_cleans(entry, b'C');
        desktop.show_notice(Notice { entry, short, ..Notice::system(title, text, String::new(), Purpose::Cleaned) });
    });
}
/// Auf einer neuen Tastatur wurde zum ersten Mal getippt. `said`: Das Layout hat sie selbst gemeldet.
pub fn keyboard(board: u32, layout: &str, said: bool) {
    let title = String::from("Neue Tastatur");
    let text = if said { format!("Sie meldet sich als {layout}.") } else { format!("Gerade gilt {layout}.") };
    with(|desktop| if let Some(entry) = desktop.note(services::SEAT, &title, &text, false) {
        desktop.entry_detects(entry);
        desktop.show_notice(Notice { entry, ..Notice::system(title, text, String::new(), Purpose::Keyboard(board)) });
    });
}
/// Wie `show`, nur steht es in keiner Liste: Gleich ist der PC aus.
pub fn show_last(title: String, text: String) {
    with(|desktop| desktop.show_notice(Notice::system(title, text, String::new(), Purpose::Tell)));
}
/// Fragt ganz vorn, ob es trotz dieses Fensters ausgehen soll. Die Antwort bekommt `power::answer`.
pub fn ask(window: &str, kind: Kind) {
    let (wait, now) = match kind {
        Kind::Off => ("Der PC geht aus, sobald es zu ist.", "Klicken schaltet sofort aus"),
        Kind::Restart => ("Der PC startet neu, sobald es zu ist.", "Klicken startet sofort neu"),
        Kind::SignOut => ("Du wirst abgemeldet, sobald es zu ist.", "Klicken meldet sofort ab"),
    };
    let notice = Notice::system(format!("Noch offen: {window}"), wait.into(), format!("{now}, Ungespeichertes ist dann weg."), Purpose::Power);
    with(|desktop| if !desktop.ask_on_lock(kind) && desktop.notices.front() != Some(&notice) {
        desktop.come_forward();
        desktop.notices.retain(|other| other.kind != Purpose::Power);
        desktop.insert_notice(0, notice);
        desktop.damage_notice();
        desktop.look();
    });
}
pub fn unask() {
    with(|desktop| {
        desktop.stop_asking_on_lock();
        desktop.drop_notice(Purpose::Power);
    });
}
/// Steuerzeichen, unsichtbare und solche, die die Schreibrichtung umdrehen
fn is_hidden(c: char) -> bool {
    c.is_control() || matches!(c, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
}
/// Was von einem Programm kommt, darf nicht unsichtbar anders heißen, als es aussieht.
pub fn plain(text: &str) -> String {
    text.chars().map(|c| if is_hidden(c) { '?' } else { c }).collect()
}
/// Lässt in der Mitte weg, was nicht in `most` Pixel passt. Anfang und Endung bleiben sichtbar.
pub fn shorten(text: &str, most: i32, width: impl Fn(&str) -> i32) -> String {
    let all: Vec<char> = text.chars().collect();
    let cut = |keep: usize| -> String { all[..keep.div_ceil(2)].iter().chain(&['…']).chain(&all[all.len() - keep / 2..]).collect() };
    if width(text) <= most {
        return text.into();
    }
    // Mehr Zeichen sind nie schmaler, deshalb reicht es, die Mitte immer weiter einzugrenzen.
    let (mut fits, mut over) = (None, all.len());
    let mut low = 0;
    while low < over {
        let keep = (low + over) / 2;
        let text = cut(keep);
        if width(&text) <= most {
            (fits, low) = (Some(text), keep + 1);
        } else {
            over = keep;
        }
    }
    fits.unwrap_or_default()
}
/// Ist ein Programm mit diesem Ergebnis abgestürzt, statt sich selbst zu beenden?
pub fn is_crash(status: Status) -> bool {
    // Fehler von Windows (0xc…), Haltepunkt und Ähnliches, unsere Bibliotheken, eine C++-Ausnahme
    // Whom the virus protection or NyuOS itself stopped did not crash, and the user knows already.
    (0xc000_0000..0xd000_0000).contains(&status.0) && !matches!(status, Status::CONTROL_C_EXIT | Status::VIRUS_INFECTED | Status::CANCELLED)
        || matches!(status, Status::BREAKPOINT | Status::SINGLE_STEP | Status::DATATYPE_MISALIGNMENT | Status(0xe000_0001 | 0xe06d_7363))
}
/// Ein Programm von `seat` ist zu Ende. Nur Abstürze werden gemeldet.
/// `seen`: Der Benutzer hat es gerade schon woanders gelesen, dann kommt es nur in die Liste.
pub fn ended(name: &str, status: Status, seat: u32, seen: bool) {
    if !is_crash(status) {
        return;
    }
    let name = name.rsplit(['\\', '/']).next().unwrap_or(name);
    #[cfg(feature = "selftest")]
    TOLD.lock().push(format!("{name} wurde beendet"));
    let reason = match status.0 {
        0xe000_0001 => "Fehler in einer Systembibliothek",
        0xe06d_7363 => "unbehandelter Fehler im Programm",
        _ => status.text(),
    };
    show_about(number("AppGPFault"), seat, format!("{name} wurde beendet"), format!("Grund: {reason}"), format!("Fehler 0x{:08x}. Klicken zeigt das Protokoll.", status.0), false, seen);
}
/// Ein Programm ist zu Ende, ohne dass der Benutzer es wollte: Entweder war nie etwas zu sehen, oder seine Fenster (`shown`) sind
/// plötzlich weg. Abstürze meldet schon `ended`.
pub fn unseen(name: &str, status: Status, seat: u32, shown: bool, seen: bool) {
    if is_crash(status) {
        return;
    }
    let (title, text) = match (shown, status) {
        (true, _) => ("wurde unerwartet beendet", "Das Programm hat sich selbst geschlossen."),
        (_, Status::SUCCESS) => ("hat sich sofort beendet", "Es hat kein Fenster geöffnet."),
        _ => ("ist nicht gestartet", "Es hat sich beendet, bevor ein Fenster kam."),
    };
    let name = name.rsplit(['\\', '/']).next().unwrap_or(name);
    #[cfg(feature = "selftest")]
    TOLD.lock().push(format!("{name} {title}"));
    let reason = match status {
        Status::SUCCESS => "Einen Grund hat es nicht genannt.".into(),
        Status(result) if result < 0x1_0000 => format!("Fehler {result}. Klicken zeigt das Protokoll."),
        Status(result) => format!("Fehler 0x{result:08x}. Klicken zeigt das Protokoll."),
    };
    show_about(number("SystemNotification"), seat, format!("{name} {title}"), text.into(), reason, true, seen);
}
/// Was `ended` und `unseen` gemeldet haben
#[cfg(feature = "selftest")]
pub static TOLD: Mutex<Vec<String>> = Mutex::new(Vec::new());
#[cfg(feature = "selftest")]
pub fn clear() {
    with(|desktop| {
        desktop.clear_pills();
        while !desktop.notices.is_empty() {
            desktop.close_notice();
        }
    });
}

impl Desktop {
    /// Was dem vorigen Benutzer galt, sieht der nächste nicht.
    pub fn drop_messages(&mut self) {
        self.damage_notice();
        self.clear_pills();
        self.notices.clear();
        self.new_front();
    }
    /// Vorn steht eine andere Karte.
    fn new_front(&mut self) {
        self.notice_since = time::now();
    }
    /// Gleich kommt eine Frage des Systems. Sie soll weder hinter den Mitteilungen liegen noch warten, bis Programme fertig sind.
    fn come_forward(&mut self) {
        if self.has_calendar() {
            self.close_popup();
        }
        self.drop_pills(|_| true, news::Event::Late, false);
        self.drop_cards(|notice| notice.kind == Purpose::Program, news::Event::Late);
        self.damage_notice();
    }
    /// Hängt hier schon etwas vom System?
    pub fn asks_or_tells(&self) -> bool {
        self.notices.iter().any(|notice| notice.kind != Purpose::Program)
    }
    /// Nimmt weg, was passt. Ein Programm, dessen Mitteilung schon zu sehen war, erfährt davon.
    fn drop_cards(&mut self, fits: impl Fn(&Notice) -> bool, event: news::Event) {
        self.drop_pills(&fits, event, true);
        if !self.notices.iter().any(&fits) {
            return;
        }
        self.damage_notice();
        let front = self.notices.front().is_some_and(&fits);
        let mut told = Vec::new();
        self.notices.retain(|notice| {
            let drops = fits(notice);
            told.extend(notice.answer.filter(|_| drops && notice.shown));
            !drops
        });
        if front {
            self.new_front();
        }
        self.damage_notice();
        self.look();
        for answer in &told {
            self.tell_program(answer, event);
        }
    }
    /// Alles, was auch in der Liste steht: Sie ist gerade offen, oder niemand soll gestört werden.
    pub fn drop_noted(&mut self) {
        self.drop_cards(|notice| notice.entry != 0, news::Event::Late);
    }
    /// Der Benutzer hat es aus der Liste gelöscht.
    pub fn drop_gone(&mut self) {
        let gone: Vec<u32> = self.notices.iter().map(|notice| notice.entry).chain(self.pill_entries()).filter(|&entry| entry != 0 && !self.has_entry(entry)).collect();
        self.drop_cards(|notice| gone.contains(&notice.entry), news::Event::Late);
    }
    /// Das Programm nimmt seine Mitteilung zurück.
    pub fn drop_answer(&mut self, answer: &news::Answer) {
        self.drop_cards(|notice| notice.answer.is_some_and(|own| own.is_same(answer)), news::Event::Hidden);
    }
    /// Mitteilungen von Programmen gehen von selbst wieder weg, aber nicht unter dem Zeiger. Liefert, wann die vorderste an der Reihe ist.
    pub fn animate_notice(&mut self) -> Option<u64> {
        self.animate_notice_at(time::now())
    }
    pub fn animate_notice_at(&mut self, now: u64) -> Option<u64> {
        let under = matches!(self.under, Hit::Notice(_));
        let notice = self.notices.front_mut().filter(|notice| notice.kind == Purpose::Program)?;
        if self.lock.is_some() || self.ask.is_some() {
            return None;
        }
        if !core::mem::replace(&mut notice.shown, true) {
            self.notice_since = now;
            let answer = notice.answer;
            if let Some(answer) = answer {
                self.tell_program(&answer, news::Event::Shown);
            }
        }
        if under {
            self.notice_since = now;
        }
        if now >= self.notice_since + LASTS {
            let entry = self.notices.front()?.entry;
            self.drop_cards(|notice| notice.entry == entry, news::Event::Late);
            return Some(now);
        }
        Some(self.notice_since + LASTS)
    }
    fn insert_notice(&mut self, at: usize, notice: Notice) {
        if at == 0 {
            self.new_front();
        }
        self.notices.insert(at, notice);
    }
    fn drop_notice(&mut self, kind: Purpose) {
        self.drop_pills(|notice| notice.kind == kind, news::Event::Late, false);
        let Some(at) = self.notices.iter().position(|notice| notice.kind == kind) else { return };
        self.damage_notice();
        self.notices.remove(at);
        if at == 0 {
            self.new_front();
        }
        self.damage_notice();
        self.look();
    }
    pub fn show_notice(&mut self, notice: Notice) {
        if self.takes_pill(&notice) {
            let old = self.take_pill(&notice);
            return self.show_pill(notice, old);
        }
        self.drop_pills(|_| true, news::Event::Late, false);
        if notice.kind != Purpose::Program {
            self.drop_cards(|notice| notice.kind == Purpose::Program, news::Event::Late);
        } else {
            // Von jedem Programm wartet nur das Neueste.
            self.drop_cards(|other| other.kind == Purpose::Program && other.path == notice.path, news::Event::Late);
        }
        if let Some(same) = self.notices.iter_mut().find(|other| **other == notice) {
            same.entry = notice.entry; // In der Liste steht sie auch nur einmal.
        } else if self.notices.len() < MOST {
            self.insert_notice(self.notices.len(), notice);
            self.damage_notice();
            self.look();
        }
    }
    /// Lage der ältesten Meldung, sonst leer
    pub fn notice_area(&self) -> Rect {
        let height = match self.notices.front() {
            Some(Notice { kind: Purpose::Threat(_) | Purpose::Space(_) | Purpose::Cleaned | Purpose::Keyboard(_) | Purpose::Rings(_), text, .. }) => THREAT_HEIGHT + TEXT_LINE * text.matches('\n').count() as i32,
            Some(notice) => HEIGHT + TEXT_LINE * notice.text.matches('\n').count() as i32,
            None => return Rect::default(),
        };
        // Unten rechts, neben der Leiste, falls sie dort liegt
        let (home, screen, side) = (self.home_on(0), self.bounds, self.dock.look.side());
        let right = if side == BAR_RIGHT { home.left - 10 } else { screen.right - BAR_BESIDE };
        let bottom = if side == BAR_BOTTOM { home.top - 10 } else { screen.bottom - BAR_BESIDE };
        if bottom < height {
            return Rect::default();
        }
        Rect::new((right - WIDTH).max(BAR_BESIDE), bottom - height, right, bottom)
    }
    fn is_threat(&self) -> bool {
        matches!(self.notices.front(), Some(Notice { kind: Purpose::Threat(_), .. }))
    }
    /// Knöpfe der vordersten Meldung, der wichtigere zuerst
    pub fn answer_buttons(&self) -> Option<[(Rect, Part, String); 2]> {
        let (area, (width, height)) = (self.notice_area(), BUTTON);
        let place = |left: i32, width: i32| Rect::sized(left, area.bottom - 14 - height, width, height);
        match self.notices.front()?.kind {
            Purpose::Threat(_) => Some([(place(area.left + 58, width), Part::Yes, "Ansehen".into()), (place(area.left + 66 + width, width), Part::No, "Schließen".into())]),
            Purpose::Rings(_) => {
                let [(_, yes), (_, no)] = self.notices.front()?.choices()?;
                let wide = |text: &str| BOLD.width(text, TEXT_SIZE) + 28;
                Some([(place(area.right - 16 - wide(yes), wide(yes)), Part::Yes, yes.into()), (place(area.left + 16, wide(no)), Part::No, no.into())])
            }
            kind @ (Purpose::Space(_) | Purpose::Cleaned | Purpose::Keyboard(_)) => {
                let (yes, no) = match kind {
                    Purpose::Space(letter) => ("Aufräumen", format!("Für {}: nicht mehr melden", char::from(letter))),
                    Purpose::Keyboard(_) => (DETECT, FITS.into()),
                    _ => ("Ansehen", "Nicht mehr von selbst".into()),
                };
                let wide = |text: &str| BOLD.width(text, TEXT_SIZE) + 28;
                Some([(place(area.right - 16 - wide(yes), wide(yes)), Part::Yes, yes.into()), (place(area.left + 16, wide(&no)), Part::No, no)])
            }
            _ => None,
        }
    }
    fn notice_button(&self) -> Rect {
        let area = self.notice_area();
        Rect::sized(area.right - 34, area.top + 8, 24, 24)
    }
    pub fn damage_notice(&mut self) {
        let area = self.notice_area();
        if !area.is_empty() {
            self.damage(area.grown(SHADOW));
        }
    }
    pub fn hit_notice(&self, x: i32, y: i32) -> Option<Hit> {
        if !self.notice_area().contains(x, y) {
            return None;
        }
        let button = self.answer_buttons().into_iter().flatten().find(|button| button.0.contains(x, y));
        Some(Hit::Notice(if self.notice_button().contains(x, y) { Part::Close } else { button.map_or(Part::Body, |button| button.1) }))
    }
    pub fn close_notice(&mut self) {
        self.damage_notice();
        self.notices.pop_front();
        self.new_front();
        self.damage_notice();
        self.look();
    }
    pub fn press_notice(&mut self, part: Part) {
        let Some((kind, entry, own)) = self.notices.front().map(|notice| (notice.kind, notice.entry, notice.answer)) else { return };
        if part == Part::Body && matches!(kind, Purpose::Rings(_)) {
            return start::choose_path(start::CLOCK.into());
        }
        let answered = self.notices.front().is_some_and(|notice| notice.answered(part));
        self.close_notice();
        if answered {
            return self.see_entry(entry);
        }
        match (kind, part) {
            (Purpose::Focus, Part::Body) => {
                self.see_entry(entry);
                start::choose_path(start::CLOCK.into());
            }
            (Purpose::Power, _) => power::answer(part != Part::Close),
            (Purpose::Threat(page), Part::Body | Part::Yes) => {
                self.see_entry(entry);
                start::choose_path(page.into());
            }
            (_, Part::Close | Part::No) => {
                // Wie bei Windows: Wer sie schließt, will sie gerade nicht.
                if let Some(answer) = own {
                    self.tell_program(&answer, news::Event::Late);
                }
                self.see_entry(entry);
            }
            _ if entry != 0 && self.has_entry(entry) => self.open_entry(entry),
            (Purpose::Program | Purpose::Inform, _) => {}
            _ => self.show_log(),
        }
    }
    /// Zeichen eines Laufwerks, in jeder Größe
    pub fn drive_into(&self, canvas: &mut Canvas, area: &Rect) {
        let blue = self.tint.map_or(DRIVE, grafik::readable);
        let sized = |length: i32| length * area.width() / 28;
        let mut part = |left: i32, top: i32, width: i32, height: i32, radius: i32, color: Color| {
            canvas.rounded(&Rect::sized(area.left + sized(left), area.top + sized(top), sized(width), sized(height).max(1)), sized(radius).max(1), color);
        };
        part(0, 6, 28, 16, 4, mix(blue, 0xffffff, 100));
        part(0, 10, 28, 12, 3, blue);
        part(4, 15, 10, 2, 1, 0xffffff);
        part(21, 14, 3, 3, 1, 0xffffff);
    }
    /// Ein Fenster in der Farbe des Benutzers, in jeder Größe
    pub fn good_into(&self, canvas: &mut Canvas, area: &Rect) {
        let size = area.width() * 4 / 7;
        canvas.rounded(area, area.width() * 3 / 10, grafik::accent(self.tint));
        grafik::sign::drawn(canvas, super::rights::WINDOW, area.left + (area.width() - size) / 2, area.top + (area.height() - size) / 2, size, grafik::on_accent(self.tint), 16);
    }
    /// Zeichen einer Tastatur, in jeder Größe
    pub fn keyboard_into(&self, canvas: &mut Canvas, area: &Rect) {
        self.sign_into(canvas, area, grafik::sign::KEYBOARD);
    }
    /// Ein Zeichen auf der Akzentfarbe
    pub fn sign_into(&self, canvas: &mut Canvas, area: &Rect, sign: &[grafik::sign::Stroke]) {
        let (size, back) = (area.width() * 5 / 7, grafik::accent(self.tint));
        canvas.rounded(area, area.width() * 3 / 10, back);
        grafik::sign::drawn(canvas, sign, area.left + (area.width() - size) / 2, area.top + (area.height() - size) / 2, size, grafik::on_accent(self.tint), 14);
    }
    pub fn notice_into(&self, canvas: &mut Canvas, cache: &mut TextCache) {
        let area = self.notice_area();
        let Some(notice) = self.notices.front().filter(|_| !area.meet(&canvas.visible().grown(SHADOW)).is_empty()) else { return };
        paint::shadow(canvas, area, WINDOW_RADIUS, 72);
        canvas.field(&area, WINDOW_RADIUS, tone(BORDER), tone(SURFACE));
        let (sign, accent) = (Rect::sized(area.left + 16, area.top + 18, 28, 28), grafik::accent(self.tint));
        if notice.kind == Purpose::Program {
            self.program_icon_into(canvas, cache, &notice.path, &sign);
        } else if self.is_threat() {
            canvas.rounded(&sign, CONTROL_RADIUS, DANGER);
            grafik::sign::drawn(canvas, &SHIELD, sign.left + 4, sign.top + 4, 20, WHITE, 16);
        } else if notice.is_drive() {
            self.drive_into(canvas, &sign);
        } else if notice.rings() {
            self.sign_into(canvas, &sign, grafik::sign::TIMER);
        } else if notice.is_keyboard() {
            self.keyboard_into(canvas, &sign);
        } else if notice.is_good() {
            self.good_into(canvas, &sign);
        } else {
            canvas.rounded(&sign, CONTROL_RADIUS, if notice.kind == Purpose::Tell { DANGER } else { accent });
            canvas.text(cache, &BOLD, 16, sign.left + (28 - BOLD.width("!", 16)) / 2, sign.top + (28 - BOLD.line(16)) / 2, "!", if notice.kind == Purpose::Tell { WHITE } else { grafik::on_accent(self.tint) });
        }
        let left = sign.right + 14;
        let width = area.right - 16 - left;
        canvas.text_within(cache, &BOLD, TEXT_SIZE, left, area.top + 14, width - 26, &notice.title, tone(INK));
        let mut top = area.top + 38;
        for (i, line) in notice.text.lines().enumerate() {
            top = area.top + 38 + TEXT_LINE * i as i32;
            canvas.text_within(cache, &NORMAL, TEXT_SIZE, left, top, width, line, tone(INK));
        }
        canvas.text_within(cache, &NORMAL, SMALL, left, top + 28, width, &notice.more, tone(MUTED));
        self.close_sign_into(canvas, &self.notice_button(), self.under == Hit::Notice(Part::Close));
        for (place, part, text) in self.answer_buttons().into_iter().flatten() {
            let ink = if part == Part::Yes { grafik::on_accent(self.tint) } else { tone(INK) };
            let under = self.under == Hit::Notice(part);
            match part {
                Part::Yes => canvas.rounded(&place, CONTROL_RADIUS, if under { mix(accent, INK, 96) } else { accent }),
                _ => canvas.field(&place, CONTROL_RADIUS, tone(BORDER), if under { tone(ELEVATED) } else { tone(SURFACE) }),
            }
            canvas.text(cache, &BOLD, TEXT_SIZE, place.left + (place.width() - BOLD.width(&text, TEXT_SIZE)) / 2,
                place.top + (place.height() - BOLD.line(TEXT_SIZE)) / 2, &text, ink);
        }
    }
}
