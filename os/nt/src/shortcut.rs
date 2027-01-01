// SPDX-License-Identifier: GPL-2.0-or-later
//! Tastenkürzel des Systems. Wer eines braucht oder nennt, nimmt es von hier. Fest im Code steht keines, damit es sich umlegen lässt.
use crate::keyboard::{self, Layout, Shift};
use core::fmt;

/// Gehaltene Tasten
pub const START: u8 = 1;
pub const CONTROL: u8 = 2;
pub const SHIFT: u8 = 4;
pub const ALT: u8 = 8;
/// Gilt nur in „Dateien“, im Systemmonitor oder in den Einstellungen. Der Kernel selbst sucht nie danach, das machen diese Programme.
pub const IN_FILES: u8 = 0x10;
pub const IN_MONITOR: u8 = 0x20;
pub const IN_SETTINGS: u8 = 0x40;
pub const INSIDE: u8 = IN_FILES | IN_MONITOR | IN_SETTINGS;

/// Für `NyuHotKey`: Gehalten meldet sich die Taste nicht noch einmal.
pub const HOTKEY_ONCE: u32 = 0x1_0000;
/// Statt der Tasten: abmelden
pub const HOTKEY_GONE: u32 = u32::MAX;

/// Gehaltene Tasten und die Nummer der letzten (`VK_…`). Buchstaben zählen, wo sie auf der Tastatur stehen.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Keys {
    pub held: u8,
    pub code: u8,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Act {
    Lock,
    Files,
    Settings,
    Access,
    Search,
    News,
    Control,
    Tray,
    Clips,
    Layout,
    Monitor,
    HideAll,
    MinimizeAll,
    Left,
    Right,
    Up,
    Down,
    ScreenLeft,
    ScreenRight,
    Switch,
    Close,
    /// Das wievielte Fenster der Taskleiste, von 0 an
    Window(u8),
    NewTab,
    CloseTab,
    NextTab,
    LastTab,
    /// Schließt alle Fenster des Programms.
    Quit,
    Minimize,
    /// Verkleinert alle Fenster des Programms.
    Hide,
    // In „Dateien“
    FilePath,
    FileFolder,
    FileTab,
    FileClose,
    FileNext,
    FileLast,
    FileWindow,
    FileRename,
    FileSplit,
    FileCopy,
    FileMove,
    FileHidden,
    FileRefresh,
    FileAddress,
    FileList,
    FileSmall,
    FileMedium,
    FileLarge,
    FileStart,
    FileBack,
    FileUp,
    FileForward,
    FileFind,
    FileCommands,
    // Im Systemmonitor und in den Einstellungen
    MonitorFind,
    MonitorFilter,
    SettingsFind,
    /// „Ausführen“: ein Feld für Programme, Ordner und Adressen
    Run,
    /// Das Menü für die Verwaltung über dem Startknopf
    Manage,
    /// Bildschirmfoto: Bereich auswählen, gleich den ganzen Bildschirm oder das Fenster vorn
    Shot,
    ShotScreen,
    ShotWindow,
    /// Das kleine Feld von „Spark“ zum schnellen Festhalten
    Note,
    /// Das Fenster vorn bleibt über allen anderen, noch einmal gedrückt nicht mehr.
    Pin,
    /// Farbpipette für den ganzen Bildschirm
    Dropper,
    /// Karte mit fertigen Aufteilungen für das Fenster vorn
    Plans,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Group {
    System,
    Windows,
    Programs,
    /// Gilt nur in der Konsole.
    Console,
    /// „Dateien“
    Explorer,
    /// Systemmonitor
    Watch,
    /// Einstellungen
    Setup,
}
impl Group {
    /// Das Bit in `Keys::held`, 0 = gilt nicht nur in einem dieser Programme
    pub const fn inside(self) -> u8 {
        match self {
            Explorer => IN_FILES,
            Watch => IN_MONITOR,
            Setup => IN_SETTINGS,
            _ => 0,
        }
    }
}
pub struct Action {
    pub act: Act,
    pub name: &'static str,
    pub group: Group,
    /// Gehalten geht es weiter, etwa durch die Fenster.
    pub repeats: bool,
}
const fn one(act: Act, name: &'static str, group: Group) -> Action {
    Action { act, name, group, repeats: false }
}
const fn more(act: Act, name: &'static str, group: Group) -> Action {
    Action { act, name, group, repeats: true }
}
use Group::{Console, Explorer, Programs, Setup, System, Watch, Windows};
/// In Datei und Aufruf heißen die Aktionen nach ihrer Stelle hier. Neue kommen nach hinten, sonst täte ein umgelegtes Kürzel etwas anderes.
pub static ACTIONS: [Action; 73] = [
    one(Act::Lock, "Sperren", System),
    one(Act::Files, "Dateien", Programs),
    one(Act::Settings, "Einstellungen", Programs),
    one(Act::Access, "Bedienungshilfen", Programs),
    one(Act::Search, "Suchen", System),
    one(Act::News, "Mitteilungen", System),
    one(Act::Control, "Kontrollzentrum", System),
    one(Act::Clips, "Zwischenablage", System),
    one(Act::Layout, "Layout wechseln", System),
    one(Act::Monitor, "Systemmonitor", Programs),
    one(Act::HideAll, "Schreibtisch zeigen", Windows),
    one(Act::MinimizeAll, "Alle verkleinern", Windows),
    more(Act::Left, "Fenster links", Windows),
    more(Act::Right, "Fenster rechts", Windows),
    more(Act::Up, "Fenster groß", Windows),
    more(Act::Down, "Fenster klein", Windows),
    more(Act::ScreenLeft, "Auf den Bildschirm links", Windows),
    more(Act::ScreenRight, "Auf den Bildschirm rechts", Windows),
    more(Act::Switch, "Fenster wechseln", Windows),
    more(Act::Close, "Fenster schließen", Windows),
    one(Act::Window(0), "Fenster 1 der Leiste", Windows),
    one(Act::Window(1), "Fenster 2 der Leiste", Windows),
    one(Act::Window(2), "Fenster 3 der Leiste", Windows),
    one(Act::Window(3), "Fenster 4 der Leiste", Windows),
    one(Act::Window(4), "Fenster 5 der Leiste", Windows),
    one(Act::Window(5), "Fenster 6 der Leiste", Windows),
    one(Act::Window(6), "Fenster 7 der Leiste", Windows),
    one(Act::Window(7), "Fenster 8 der Leiste", Windows),
    one(Act::Window(8), "Fenster 9 der Leiste", Windows),
    one(Act::NewTab, "Neuer Tab", Console),
    one(Act::CloseTab, "Tab schließen", Console),
    more(Act::NextTab, "Nächster Tab", Console),
    more(Act::LastTab, "Voriger Tab", Console),
    one(Act::FilePath, "Pfad kopieren", Explorer),
    one(Act::FileFolder, "Neuer Ordner", Explorer),
    one(Act::FileTab, "Neuer Tab", Explorer),
    one(Act::FileClose, "Tab schließen", Explorer),
    one(Act::FileNext, "Nächster Tab", Explorer),
    one(Act::FileLast, "Voriger Tab", Explorer),
    one(Act::FileWindow, "Neues Fenster", Explorer),
    one(Act::FileRename, "Umbenennen", Explorer),
    one(Act::FileSplit, "Zwei Ordner nebeneinander", Explorer),
    one(Act::FileCopy, "Zur anderen Seite kopieren", Explorer),
    one(Act::FileMove, "Zur anderen Seite verschieben", Explorer),
    one(Act::FileHidden, "Versteckte Dateien zeigen", Explorer),
    one(Act::FileRefresh, "Neu laden", Explorer),
    one(Act::FileAddress, "Pfad eingeben", Explorer),
    one(Act::FileList, "Liste", Explorer),
    one(Act::FileSmall, "Kleine Kacheln", Explorer),
    one(Act::FileMedium, "Mittlere Kacheln", Explorer),
    one(Act::FileLarge, "Große Kacheln", Explorer),
    one(Act::FileStart, "Startseite öffnen", Explorer),
    one(Act::FileBack, "Zurück", Explorer),
    one(Act::FileUp, "Ordner darüber", Explorer),
    one(Act::FileForward, "Vorwärts", Explorer),
    one(Act::FileFind, "Im Ordner suchen", Explorer),
    one(Act::FileCommands, "Befehl suchen", Explorer),
    one(Act::MonitorFind, "Überall suchen", Watch),
    one(Act::MonitorFilter, "In der Liste suchen", Watch),
    one(Act::SettingsFind, "Einstellung suchen", Setup),
    one(Act::Quit, "Programm beenden", Windows),
    one(Act::Minimize, "Fenster verkleinern", Windows),
    one(Act::Hide, "Programm ausblenden", Windows),
    one(Act::Run, "Ausführen", System),
    one(Act::Manage, "Verwaltung", System),
    one(Act::Shot, "Bildschirmfoto", System),
    one(Act::ShotScreen, "Bildschirm aufnehmen", System),
    one(Act::ShotWindow, "Fenster aufnehmen", System),
    one(Act::Note, "Festhalten", System),
    one(Act::Pin, "Immer vorn", Windows),
    one(Act::Dropper, "Farbe aufnehmen", System),
    one(Act::Plans, "Fenster aufteilen", Windows),
    one(Act::Tray, "Im Hintergrund", System),
];

/// Was ab Werk wo liegt. Hat eine Aktion mehrere, nennen Menüs das erste.
type Table = [(Act, u8, u8)];
static WINDOWS: &Table = &[
    (Act::Lock, START, b'L'),
    (Act::News, START, b'N'),
    (Act::Control, START, b'A'),
    (Act::Tray, START, b'B'),
    (Act::Clips, START, b'V'),
    (Act::Layout, START | SHIFT, 0x20),
    (Act::Search, START, 0x20),
    (Act::Search, START, b'S'),
    (Act::Run, START, b'R'),
    (Act::Manage, START, b'X'),
    (Act::Shot, 0, 0x2c),
    (Act::Shot, START | SHIFT, b'S'),
    (Act::ShotScreen, START, 0x2c),
    (Act::ShotWindow, ALT, 0x2c),
    (Act::Note, START | SHIFT, b'N'),
    (Act::Pin, START | CONTROL, b'T'),
    (Act::Dropper, START | SHIFT, b'C'),
    (Act::Plans, START, b'Z'),
    (Act::Files, START, b'E'),
    (Act::Settings, START, b'I'),
    (Act::Access, START, b'U'),
    (Act::Monitor, CONTROL | SHIFT, 0x1b),
    (Act::HideAll, START, b'D'),
    (Act::MinimizeAll, START, b'M'),
    (Act::Left, START, 0x25),
    (Act::Up, START, 0x26),
    (Act::Right, START, 0x27),
    (Act::Down, START, 0x28),
    (Act::ScreenLeft, START | SHIFT, 0x25),
    (Act::ScreenRight, START | SHIFT, 0x27),
    (Act::Switch, ALT, 0x09),
    (Act::Switch, ALT | SHIFT, 0x09),
    (Act::Close, ALT, 0x73),
    (Act::Window(0), START, b'1'),
    (Act::Window(1), START, b'2'),
    (Act::Window(2), START, b'3'),
    (Act::Window(3), START, b'4'),
    (Act::Window(4), START, b'5'),
    (Act::Window(5), START, b'6'),
    (Act::Window(6), START, b'7'),
    (Act::Window(7), START, b'8'),
    (Act::Window(8), START, b'9'),
    (Act::NewTab, CONTROL | SHIFT, b'1'),
    (Act::NewTab, CONTROL | SHIFT, b'T'),
    (Act::CloseTab, CONTROL | SHIFT, b'W'),
    (Act::NextTab, CONTROL, 0x09),
    (Act::LastTab, CONTROL | SHIFT, 0x09),
];
/// `START` ist hier ⌘ und `ALT` ist ⌥. Was mit ⌘ nicht vorkommt, bekommt das Programm vorn als Strg mit derselben Taste.
static MAC: &Table = &[
    (Act::Lock, CONTROL | START, b'Q'),
    (Act::News, CONTROL | START, b'N'),
    (Act::Control, CONTROL | START, b'A'),
    (Act::Tray, CONTROL | START, b'B'),
    (Act::Clips, CONTROL | START, b'V'),
    (Act::Layout, CONTROL, 0x20),
    (Act::Search, START, 0x20),
    (Act::Run, CONTROL | START, b'R'),
    (Act::Manage, CONTROL | START, b'X'),
    (Act::Shot, START | SHIFT, b'4'),
    (Act::Shot, START | SHIFT, b'5'),
    (Act::Shot, 0, 0x2c),
    (Act::ShotScreen, START | SHIFT, b'3'),
    (Act::ShotWindow, ALT, 0x2c),
    (Act::Note, ALT | START, b'N'),
    (Act::Pin, CONTROL | START, b'T'),
    (Act::Dropper, CONTROL | START, b'C'),
    (Act::Plans, CONTROL | START, b'Z'),
    (Act::Files, ALT | START, 0x20),
    (Act::Access, ALT | START, 0x74),
    (Act::Monitor, ALT | START, 0x1b),
    (Act::HideAll, START, 0x72),
    (Act::MinimizeAll, ALT | START, b'M'),
    (Act::Left, CONTROL, 0x25),
    (Act::Up, CONTROL, 0x26),
    (Act::Right, CONTROL, 0x27),
    (Act::Down, CONTROL, 0x28),
    (Act::ScreenLeft, CONTROL | START, 0x25),
    (Act::ScreenRight, CONTROL | START, 0x27),
    (Act::Switch, START, 0x09),
    (Act::Switch, START | SHIFT, 0x09),
    (Act::Close, START, b'W'),
    (Act::Quit, START, b'Q'),
    (Act::Minimize, START, b'M'),
    (Act::Hide, START, b'H'),
    (Act::NewTab, START, b'T'),
    (Act::CloseTab, CONTROL | SHIFT, b'W'),
    (Act::NextTab, CONTROL, 0x09),
    (Act::LastTab, CONTROL | SHIFT, 0x09),
];
/// In den eigenen Programmen, bei jeder Vorlage gleich. Das Bit des Programms fehlt hier.
static INNER: &Table = &[
    (Act::FilePath, CONTROL | SHIFT, b'C'),
    (Act::FileFolder, CONTROL | SHIFT, b'N'),
    (Act::FileTab, CONTROL, b'T'),
    (Act::FileClose, CONTROL, b'W'),
    (Act::FileNext, CONTROL, 0x09),
    (Act::FileLast, CONTROL | SHIFT, 0x09),
    (Act::FileWindow, CONTROL, b'N'),
    (Act::FileRename, 0, 0x71),
    (Act::FileSplit, 0, 0x72),
    (Act::FileCopy, 0, 0x74),
    (Act::FileMove, 0, 0x75),
    (Act::FileHidden, CONTROL, b'H'),
    (Act::FileRefresh, CONTROL, b'R'),
    (Act::FileAddress, CONTROL, b'L'),
    (Act::FileList, CONTROL, b'1'),
    (Act::FileSmall, CONTROL, b'2'),
    (Act::FileMedium, CONTROL, b'3'),
    (Act::FileLarge, CONTROL, b'4'),
    (Act::FileStart, ALT, 0x24),
    (Act::FileBack, ALT, 0x25),
    (Act::FileUp, ALT, 0x26),
    (Act::FileForward, ALT, 0x27),
    (Act::FileFind, CONTROL, b'F'),
    (Act::FileCommands, CONTROL, b'K'),
    (Act::MonitorFind, CONTROL, b'K'),
    (Act::MonitorFilter, CONTROL, b'F'),
    (Act::SettingsFind, CONTROL, b'F'),
];

/// Vorlage: So liegen die Kürzel, bevor jemand etwas umlegt.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Template {
    #[default]
    Windows,
    /// `true`: ⌘ liegt auf Alt, denn das ist neben der Leertaste, und ⌥ auf der Starttaste. Bei Apple-Tastaturen zählt das nicht.
    Mac(bool),
}
impl Template {
    pub const fn number(self) -> u32 {
        match self {
            Template::Windows => 0,
            Template::Mac(true) => 1,
            Template::Mac(false) => 2,
        }
    }
    pub fn from_number(number: u32) -> Option<Self> {
        [Template::Windows, Template::Mac(true), Template::Mac(false)].into_iter().find(|one| one.number() == number)
    }
    pub fn is_mac(self) -> bool {
        self != Template::Windows
    }
    /// Alles ab Werk
    pub fn all(self) -> impl Iterator<Item = (Keys, Act)> {
        let inner = INNER.iter().map(|&(act, held, code)| (Keys { held: held | about(act).group.inside(), code }, act));
        self.global().chain(inner)
    }
    fn global(self) -> impl Iterator<Item = (Keys, Act)> {
        if self.is_mac() { MAC } else { WINDOWS }.iter().map(|&(act, held, code)| (Keys { held, code }, act))
    }
    /// Was ab Werk auf diesen Tasten liegt
    pub fn on(self, keys: Keys) -> Option<Act> {
        // Der Kernel fragt bei jeder Taste, und nach denen in Programmen nie.
        let found = if keys.held & INSIDE == 0 { self.global().find(|one| one.0 == keys) } else { self.all().find(|one| one.0 == keys) };
        found.map(|one| one.1)
    }
    pub fn of(self, act: Act) -> Option<Keys> {
        self.all().find(|one| one.1 == act).map(|one| one.0)
    }
    /// ⌘ mit A, C, V, X und Z bleibt beim Programm, sonst ginge nicht einmal mehr Kopieren.
    pub fn is_fixed(self, keys: Keys) -> bool {
        self.is_mac() && keys.held == START && matches!(keys.code, b'A' | b'C' | b'V' | b'X' | b'Z')
    }
    /// So heißen die gehaltenen Tasten, in der Reihenfolge, in der man sie nennt.
    pub fn held(self) -> &'static [(u8, &'static str); 4] {
        if self.is_mac() { &[(CONTROL, "^"), (ALT, "⌥"), (SHIFT, "⇧"), (START, "⌘")] } else { &[(START, "Starttaste"), (CONTROL, "Strg"), (ALT, "Alt"), (SHIFT, "Umschalt")] }
    }
}

/// Setzt diese Tasten. Der Text ist wie bei `What`.
pub const SHORTCUT_SET: u32 = 0;
/// Vertauscht, was auf den beiden Kombinationen liegt.
pub const SHORTCUT_SWAP: u32 = 1;
/// Alles wieder wie ab Werk
pub const SHORTCUT_RESET: u32 = 2;
/// Meldet dem Fenster in `keys` (Nummer im Kernel, also das Handle >> 4) mit `WM_SHORTCUT`, was gedrückt wird, solange es vorn ist: `other` 0 = nicht mehr, 1 = nur gehaltene Tasten,
/// 2 = auch Kombinationen, und die tun dann nichts.
pub const SHORTCUT_LISTEN: u32 = 3;
/// Stellt auf die Vorlage mit dieser Nummer um. `other` 1: Eigene Kürzel, die dort im Weg sind, fallen weg.
pub const SHORTCUT_TEMPLATE: u32 = 4;
/// Eigene Meldung dafür. Der erste Parameter ist `Keys::number`, unten 0, solange nur etwas gehalten wird.
pub const WM_SHORTCUT: u32 = 0x8e01;
/// Mehr Änderungen merkt sich NyuOS je Benutzer nicht.
pub const SHORTCUTS_MOST: usize = 128;

/// Was auf einer Kombination liegt, als Text `-`, die Stelle in `ACTIONS` oder `>C:\Pfad`
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum What<'a> {
    Nothing,
    Act(Act),
    Program(&'a str),
}
impl<'a> What<'a> {
    pub fn read(text: &'a str) -> Option<Self> {
        if text == "-" {
            return Some(What::Nothing);
        }
        if let Some(path) = text.strip_prefix('>') {
            let start = path.as_bytes();
            let whole = start.len() > 3 && start[0].is_ascii_alphabetic() && &start[1..3] == b":\\";
            return (whole && path.chars().count() < 260 && !path.chars().any(|c| c.is_control() || c == '"')).then_some(What::Program(path));
        }
        Some(What::Act(ACTIONS.get(text.parse::<usize>().ok()?)?.act))
    }
}
impl fmt::Display for What<'_> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            What::Nothing => f.write_str("-"),
            What::Act(act) => write!(f, "{}", ACTIONS.iter().position(|one| one.act == *act).unwrap_or(ACTIONS.len())),
            What::Program(path) => write!(f, ">{path}"),
        }
    }
}

/// Liegt dort bei irgendeiner Vorlage etwas vom System?
fn factory(keys: Keys) -> Option<&'static Action> {
    [Template::Windows, Template::Mac(true)].into_iter().find_map(|one| one.on(keys)).map(about)
}
/// Name, Gruppe und was sonst zu einer Aktion gehört
pub fn about(act: Act) -> &'static Action {
    ACTIONS.iter().find(|one| one.act == act).unwrap_or(&ACTIONS[0])
}
impl Keys {
    pub const fn number(self) -> u32 {
        (self.held as u32) << 8 | self.code as u32
    }
    pub fn from_number(number: u32) -> Option<Self> {
        let keys = Keys { held: (number >> 8) as u8, code: number as u8 };
        (number >> 15 == 0 && (keys.held & INSIDE).count_ones() < 2 && is_key(keys.code)).then_some(keys)
    }
    /// Darf hier etwas liegen? Strg oder Alt mit einem Buchstaben wertet jedes Programm selbst aus, und ohne eine der beiden schriebe die Taste nichts mehr.
    pub fn is_usable(self, console: bool) -> bool {
        if self.held & INSIDE != 0 {
            return self.is_usable_inside();
        }
        let several = (self.held & (CONTROL | SHIFT | ALT)).count_ones() > 1;
        let start = self.held & START != 0;
        factory(self).is_some_and(|one| (one.group == Console) == console || !start) || start && !console || !start && several
            || self.held == ALT && matches!(self.code, 0x09 | 0x1b | 0x20 | 0x70..=0x7b)
    }
    /// Für ein Kürzel, das nur in einem Programm gilt. Strg mit Alt ist AltGr, damit schreibt man.
    fn is_usable_inside(self) -> bool {
        let held = self.held & !INSIDE;
        // Diese kommen dort nie an.
        if factory(Keys { held, code: self.code }).is_some_and(|one| one.group != Console) {
            return false;
        }
        match held & !SHIFT {
            0 => matches!(self.code, 0x70..=0x7b),
            // Damit bewegt man sich in Listen und Text.
            CONTROL if matches!(self.code, 0x20..=0x28) => false,
            CONTROL => held & SHIFT != 0 || !matches!(self.code, b'A' | b'C' | b'V' | b'X' | b'Z'),
            ALT => !matches!(self.code, 0x1b | 0x20),
            _ => false,
        }
    }
    /// Lässt sich das hierher legen? Jede Aktion bleibt in ihrem Programm.
    pub fn takes(self, what: What) -> bool {
        let group = match what {
            What::Nothing => return true,
            What::Act(act) => about(act).group,
            What::Program(_) => Programs,
        };
        self.held & INSIDE == group.inside() && self.is_usable(group == Console)
    }
    pub fn on(self, layout: &Layout, template: Template) -> Named<'_> {
        Named(self, layout, template)
    }
}
/// Tasten, auf die sich etwas legen lässt
pub fn is_key(code: u8) -> bool {
    matches!(code, 0x09 | 0x1b | 0x20..=0x28 | 0x2c..=0x2e | 0x30..=0x39 | 0x41..=0x5a | 0x70..=0x7b | 0xba..=0xc0 | 0xdb..=0xdf | 0xe2)
}
/// Wie ein Kürzel auf einer Tastatur mit diesem Layout heißt, etwa „Strg+Umschalt+1“
pub struct Named<'a>(pub Keys, pub &'a Layout, pub Template);
impl fmt::Display for Named<'_> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let mac = self.2.is_mac();
        for (bit, name) in self.2.held() {
            if self.0.held & bit != 0 {
                write!(f, "{name}{}", if mac { "" } else { "+" })?;
            }
        }
        // „⌘C“, aber „⌘ Leertaste“
        if mac && self.0.held & !INSIDE != 0 && matches!(self.0.code, 0x09..=0x2e) {
            f.write_str(" ")?;
        }
        Key(self.0.code, self.1).fmt(f)
    }
}
/// Nur die Taste
pub struct Key<'a>(pub u8, pub &'a Layout);
impl fmt::Display for Key<'_> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self.0 {
            0x09 => "Tab",
            0x1b => "Esc",
            0x20 => "Leertaste",
            0x21 => "Bild auf",
            0x22 => "Bild ab",
            0x23 => "Ende",
            0x24 => "Pos1",
            0x25 => "Links",
            0x26 => "Hoch",
            0x27 => "Rechts",
            0x28 => "Runter",
            0x2c => "Druck",
            0x2d => "Einfg",
            0x2e => "Entf",
            code @ 0x70..=0x7b => return write!(f, "F{}", code - 0x6f),
            code @ (0x30..=0x39 | 0x41..=0x5a) => return write!(f, "{}", char::from(code)),
            code => {
                let found = keyboard::scan(self.1, code).and_then(|(scan, extended)| keyboard::character(self.1, scan, extended, Shift::default()));
                let Some(c) = found else { return write!(f, "Taste {code}") };
                let c = keyboard::alone(c).unwrap_or(c);
                return if c == 'ß' { write!(f, "{c}") } else { write!(f, "{}", c.to_uppercase()) };
            }
        })
    }
}
