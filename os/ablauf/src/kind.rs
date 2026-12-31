// SPDX-License-Identifier: GPL-2.0-or-later
//! Alle Bausteine und was sich an ihnen einstellen lässt
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Clock,
    Logon,
    Idle,
    File,
    Drive,
    Program,
    Hand,
    Open,
    Command,
    Move,
    Copy,
    Rename,
    Bin,
    Notify,
    Web,
    Note,
    If,
    Each,
    Wait,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Start,
    Pc,
    Flow,
}
impl Group {
    pub fn title(self) -> &'static str {
        match self {
            Group::Start => "Auslöser",
            Group::Pc => "Auf dem PC",
            Group::Flow => "Ablauf",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort {
    Text,
    /// Text, in den man Werte aus früheren Schritten einsetzen kann
    Filled,
    Folder,
    Program,
    Choice(&'static [&'static str]),
    Time,
    /// Wochentage als Zahlen, 0 ist Sonntag
    Days,
    Number(u32, u32),
    /// „Ja“ oder nichts
    Switch,
}
#[derive(Clone, Copy, Debug)]
pub struct Param {
    pub name: &'static str,
    pub sort: Sort,
    pub normal: &'static str,
    /// Muss etwas darin stehen?
    pub needed: bool,
    /// Nur zu sehen, wenn eine andere Einstellung so lautet
    pub only: Option<(&'static str, &'static str)>,
}
pub const ALL: [Kind; 19] = [Kind::Clock, Kind::File, Kind::Logon, Kind::Drive, Kind::Program, Kind::Idle, Kind::Hand, Kind::Open, Kind::Command, Kind::Move, Kind::Copy, Kind::Rename, Kind::Bin,
    Kind::Notify, Kind::Web, Kind::Note, Kind::If, Kind::Each, Kind::Wait];

pub const DAILY: &str = "Täglich";
pub const WEEKLY: &str = "An Wochentagen";
pub const MONTHLY: &str = "Einmal im Monat";
pub const HOURLY: &str = "Jede Stunde";
pub const QUARTER: &str = "Alle 15 Minuten";
pub const ANY: &str = "Alle Dateien";
/// Arten von Dateien und woran man sie erkennt
pub const SORTS: [(&str, &[&str]); 6] = [
    ("Bilder", &["jpg", "jpeg", "png", "gif", "webp", "bmp", "tif", "tiff", "heic", "svg", "raw", "arw", "dng"]),
    ("Videos", &["mp4", "mkv", "mov", "avi", "webm", "m4v", "wmv", "mts"]),
    ("Musik", &["mp3", "flac", "wav", "ogg", "opus", "m4a", "aac", "wma"]),
    ("Dokumente", &["pdf", "doc", "docx", "odt", "txt", "md", "rtf", "xls", "xlsx", "ods", "csv", "ppt", "pptx", "odp"]),
    ("Archive", &["zip", "7z", "rar", "tar", "gz", "xz", "iso"]),
    ("Programme", &["exe", "msi", "msix", "appx", "bat", "cmd"]),
];
/// Was anderes ist, landet beim Sortieren hier.
pub const REST: &str = "Anderes";
const ENDINGS: &[&str] = &[ANY, "Bilder", "Videos", "Musik", "Dokumente", "Archive", "Programme"];
pub const NUMBER: &str = "Nummer anhängen";
pub const REPLACE: &str = "Ersetzen";
pub const SKIP: &str = "Überspringen";
pub const NEWER: &str = "Nur Neueres";
pub const BY_SORT: &str = "Nach Art";
pub const BY_MONTH: &str = "Nach Monat";
pub const AS_BEFORE: &str = "Wie vorher";
pub const YES: &str = "Ja";
pub const MORE: &str = "größer als";
pub const LESS: &str = "kleiner als";
pub const IS: &str = "ist";
pub const IS_NOT: &str = "ist nicht";
pub const HAS: &str = "enthält";
pub const STARTS: &str = "Startet";
pub const ENDS: &str = "Wird beendet";

const fn param(name: &'static str, sort: Sort, normal: &'static str) -> Param {
    Param { name, sort, normal, needed: true, only: None }
}
const fn free(name: &'static str, sort: Sort) -> Param {
    Param { name, sort, normal: "", needed: false, only: None }
}
const fn only(param: Param, name: &'static str, value: &'static str) -> Param {
    Param { only: Some((name, value)), ..param }
}
const TARGET: &[Param] = &[param("Ziel", Sort::Folder, ""), param("Unterordner", Sort::Choice(&["Keiner", BY_SORT, BY_MONTH, AS_BEFORE]), "Keiner"),
    param("Gibt es schon", Sort::Choice(&[NUMBER, REPLACE, SKIP, NEWER]), NUMBER)];

/// `file` bei einem Wert heißt: Dieser Schritt braucht eine Datei.
pub fn sort_of(ending: &str) -> &'static str {
    let ending = ending.to_lowercase();
    SORTS.iter().find(|sort| sort.1.contains(&&ending[..])).map_or(REST, |sort| sort.0)
}
impl Kind {
    /// So heißt er in der Liste und in der Datei.
    pub fn title(self) -> &'static str {
        match self {
            Kind::Clock => "Uhrzeit",
            Kind::Logon => "Anmelden",
            Kind::Idle => "Wenn nichts los ist",
            Kind::File => "Neue Datei",
            Kind::Drive => "Laufwerk angesteckt",
            Kind::Program => "Programm läuft",
            Kind::Hand => "Nur von Hand",
            Kind::Open => "Öffnen",
            Kind::Command => "Befehl ausführen",
            Kind::Move => "Datei verschieben",
            Kind::Copy => "Datei kopieren",
            Kind::Rename => "Umbenennen",
            Kind::Bin => "In den Papierkorb",
            Kind::Notify => "Mitteilung",
            Kind::Web => "Webseite abfragen",
            Kind::Note => "Zettel ablegen",
            Kind::If => "Wenn … sonst",
            Kind::Each => "Für jede Datei",
            Kind::Wait => "Warten",
        }
    }
    pub fn from_title(title: &str) -> Option<Kind> {
        ALL.into_iter().find(|kind| kind.title() == title)
    }
    pub fn group(self) -> Group {
        match self {
            Kind::Clock | Kind::Logon | Kind::Idle | Kind::File | Kind::Drive | Kind::Program | Kind::Hand => Group::Start,
            Kind::If | Kind::Each | Kind::Wait => Group::Flow,
            _ => Group::Pc,
        }
    }
    pub fn is_start(self) -> bool {
        self.group() == Group::Start
    }
    /// Wartet darauf ein eigenes Programm im Hintergrund? Den Rest startet die Aufgabenplanung.
    pub fn is_watched(self) -> bool {
        matches!(self, Kind::File | Kind::Drive | Kind::Program)
    }
    /// Namen der Ausgänge. Einer allein braucht keinen.
    pub fn ports(self) -> &'static [&'static str] {
        match self {
            Kind::If => &["Ja", "Nein"],
            Kind::Each => &["Jede", "Danach"],
            _ => &[""],
        }
    }
    pub fn needs_file(self) -> bool {
        matches!(self, Kind::Move | Kind::Copy | Kind::Rename | Kind::Bin)
    }
    pub fn params(self) -> &'static [Param] {
        const FILE: &[Param] = &[param("Ordner", Sort::Folder, ""), param("Art", Sort::Choice(ENDINGS), ANY)];
        const EACH: &[Param] = &[param("Ordner", Sort::Folder, ""), param("Art", Sort::Choice(ENDINGS), ANY), free("Mit Unterordnern", Sort::Switch)];
        const CLOCK: &[Param] = &[param("Wann", Sort::Choice(&[DAILY, WEEKLY, MONTHLY, HOURLY, QUARTER]), DAILY), only(param("Tage", Sort::Days, "12345"), "Wann", WEEKLY),
            only(param("Am Tag", Sort::Number(1, 31), "1"), "Wann", MONTHLY), param("Um", Sort::Time, "20:00")];
        const PROGRAM: &[Param] = &[param("Programm", Sort::Program, ""), param("Wann", Sort::Choice(&[STARTS, ENDS]), STARTS)];
        const OPEN: &[Param] = &[param("Was", Sort::Program, ""), free("Angaben", Sort::Filled)];
        const COMMAND: &[Param] = &[param("Befehl", Sort::Filled, "")];
        const RENAME: &[Param] = &[param("Neuer Name", Sort::Filled, "{Tag} {Name}")];
        const NOTIFY: &[Param] = &[param("Text", Sort::Filled, ""), free("Ohne Ton", Sort::Switch)];
        const WEB: &[Param] = &[param("Adresse", Sort::Filled, "https://")];
        const NOTE: &[Param] = &[param("Text", Sort::Filled, "")];
        const IF: &[Param] = &[param("Prüfen", Sort::Choice(&["Größe", "Alter", "Name", "Endung", "Art", "Geändert", "Antwort", "Ausgabe", "Anzahl"]), "Größe"),
            param("Vergleich", Sort::Choice(&[MORE, LESS, IS, IS_NOT, HAS]), MORE), param("Wert", Sort::Text, "1 GB")];
        const WAIT: &[Param] = &[param("Wie lange", Sort::Number(1, 999), "10"), param("Einheit", Sort::Choice(&["Sekunden", "Minuten", "Stunden"]), "Sekunden")];
        match self {
            Kind::Clock => CLOCK,
            Kind::File => FILE,
            Kind::Each => EACH,
            Kind::Program => PROGRAM,
            Kind::Open => OPEN,
            Kind::Command => COMMAND,
            Kind::Move | Kind::Copy => TARGET,
            Kind::Rename => RENAME,
            Kind::Notify => NOTIFY,
            Kind::Web => WEB,
            Kind::Note => NOTE,
            Kind::If => IF,
            Kind::Wait => WAIT,
            Kind::Logon | Kind::Idle | Kind::Drive | Kind::Hand | Kind::Bin => &[],
        }
    }
    /// Welche Werte danach neu da sind, je Ausgang
    pub fn gives(self, port: u8) -> &'static [&'static str] {
        const FILE: &[&str] = &["Datei", "Name", "Endung", "Ordner", "Größe", "Alter", "Art"];
        match self {
            Kind::File => FILE,
            Kind::Each if port == 0 => FILE,
            Kind::Each => &["Anzahl"],
            Kind::Drive => &["Laufwerk", "Name"],
            Kind::Program => &["Programm"],
            Kind::Command => &["Ausgabe"],
            Kind::Web => &["Antwort", "Geändert"],
            _ => &[],
        }
    }
}
/// Diese Werte gibt es immer.
pub const ALWAYS: [&str; 2] = ["Tag", "Zeit"];
