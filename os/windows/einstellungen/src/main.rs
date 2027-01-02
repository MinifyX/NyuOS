// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Systemeinstellungen: links die Bereiche, rechts der Inhalt. Es gibt nur Bereiche, die auch etwas tun.
//!
//! `/start` holt beim Hochfahren zurück, was der Benutzer gewählt hat. `/setze NAME` wählt ein Hintergrundbild ohne Fenster,
//! `/groesse 125` die Größe der Darstellung, 0 die empfohlene,
//! `/suche` nennt dem Startmenü alle Einstellungen, siehe `web.rs`.
//! `/agent "PFAD"` öffnet ein Programm als KI-Agenten, siehe `agents.rs`,
//! `/editor anmelden` öffnet den Editor (`editor.rs`),
//! `/farbe 1f9d76` färbt alles ein, `/farbe aus` nicht mehr. `/merken` hält fest, wie die Taskleiste gerade aussieht,
//! mit einer Zahl dahinter auch die Fristen aus dem Kontrollzentrum.
#![allow(clashing_extern_declarations)] // CreateThread: `fetch.rs` läuft auch mit 32 Bit und gibt den Einsprung als Zahl an.
#![no_std]
#![no_main]
#![allow(clippy::missing_safety_doc)]
extern crate alloc;

mod about;
mod access;
mod adapter;
mod account;
mod accounts;
mod agents;
mod clips;
mod clock;
mod console;
mod defaults;
mod detect;
mod display;
mod editor;
mod energy;
mod face;
#[path = "../../dateien/src/fetch.rs"]
mod fetch;
mod gallery;
mod getting;
mod guess;
mod hearing;
mod guard;
mod hardware;
mod inches;
mod keymap;
mod template;
mod keys;
mod kinds;
mod load;
mod lock;
mod look;
mod models;
mod names;
mod naming;
mod network;
mod news;
mod parcel;
mod pick;
mod places;
mod preview;
mod rebind;
mod search;
mod setup;
mod shade;
mod shield;
mod signin;
mod slider;
mod sound;
mod stage;
mod storage;
#[path = "../../speicherplatz/src/disk.rs"]
#[allow(dead_code)] // Abbrechen kann nur das andere Programm.
mod disk;
mod store;
mod taskbar;
mod thumbs;
mod tones;
mod traffic;
mod voice;
mod wallpaper;
mod web;

use alloc::{boxed::Box, format, string::String, vec, vec::Vec};
use core::cell::RefCell;
use base::text::slice;
use client::kernel32::*;
use core::ptr::{null, null_mut};
use grafik::{theme::*, Canvas, Point, Rect, Surface};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use gui::*;
use nt::window::TINTED;

#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn GetDC(window: u64) -> u64;
    fn ReleaseDC(window: u64, dc: u64) -> i32;
    fn GetMessageW(message: *mut [u64; 6], window: u64, from: u32, to: u32) -> i32;
    fn TranslateMessage(message: *const [u64; 6]) -> i32;
    fn DispatchMessageW(message: *const [u64; 6]) -> i64;
    fn PostQuitMessage(code: i32);
    fn FindWindowW(class: *const u16, title: *const u16) -> u64;
    fn SetForegroundWindow(window: u64) -> i32;
}
#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn CreateCompatibleBitmap(dc: u64, width: i32, height: i32) -> u64;
    fn BitBlt(to: u64, x: i32, y: i32, width: i32, height: i32, from: u64, from_x: i32, from_y: i32, code: u32) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetCommandLineW() -> *const u16;
    fn GetStdHandle(which: u32) -> u64;
    fn GetDiskFreeSpaceExW(folder: *const u16, usable: *mut nt::Full, all: *mut nt::Full, free: *mut nt::Full) -> i32;
}
#[bridge::import]
#[link(name = "comdlg32", kind = "raw-dylib")]
extern "system" {
    fn GetOpenFileNameW(request: *mut Request) -> i32;
    fn ChooseColorW(request: *mut ColorRequest) -> i32;
}
/// CHOOSECOLORW
#[repr(C)]
struct ColorRequest {
    size: u32,
    owner: u64,
    instance: u64,
    color: u32,
    custom: *mut u32,
    flags: u32,
    rest: [u64; 3],
}
/// OPENFILENAMEW
#[repr(C)]
struct Request {
    size: u32,
    owner: u64,
    instance: u64,
    filter: *const u16,
    custom: u64,
    custom_size: u32,
    filter_index: u32,
    file: *mut u16,
    file_size: u32,
    title: [u64; 2],
    folder: *const u16,
    caption: *const u16,
    flags: u32,
    offsets: u32,
    rest: [u64; 6],
}
const _: () = assert!(size_of::<Request>() == 152);
impl Request {
    fn new(owner: u64, filter: &[u16], file: &mut [u16], folder: &[u16], caption: &[u16], flags: u32) -> Self {
        Request { size: size_of::<Request>() as u32, owner, instance: 0, filter: filter.as_ptr(), custom: 0, custom_size: 0, filter_index: 1, file: file.as_mut_ptr(),
            file_size: file.len() as u32, title: [0; 2], folder: folder.as_ptr(), caption: caption.as_ptr(), flags, offsets: 0, rest: [0; 6] }
    }
}

const CLASS: &str = "NyuEinstellungen";
const NAME: &str = "Einstellungen";
/// Das Fenster für einen neuen Agenten steht für sich.
const NEW_CLASS: &str = "NyuAgentNeu";
const NEW_NAME: &str = "Als KI-Agent öffnen";
const SIDE: i32 = 236;
/// Schmaler steht entweder die Liste der Bereiche da oder einer davon.
const NARROW: i32 = 640;
const EDGE: i32 = 28;
const HEAD: i32 = 74;
const TILE_GAP: i32 = 16;
/// Name, Farbe und Zeichen eines Bereichs
const PAGES: [(&str, u32); 13] = [("Aussehen", 0xe8628f), ("Bildschirm", 0x1597a5), ("Ton", 0x8a5ce6), ("Tastatur", 0xc2527f), ("Konto", 0x4f6bd8), ("Speicher", 0x2f8fe0), ("Netzwerk", 0x1f9d76), ("Datum und Uhrzeit", 0xe58a2b),
    ("Energie", 0x1f9d76), ("Bedienungshilfen", 0x8a5ce6), ("Standardprogramme", 0xd9534f), ("Datenschutz & Sicherheit", 0x55555e), ("Über dieses System", 0x8a5ce6)];
/// Eine Vorschau ist an der Reihe.
const NEXT: u32 = 0x8001;
/// Eine Regel wurde geändert, oder der Benutzer wollte doch nicht. Dabei steht der Fehler.
const CHANGED: u32 = 0x8002;
/// Zeitgeber, mit dem Netzwerk und Uhrzeit nachsehen, ob sich etwas getan hat
const REFRESH: u64 = 1;
const SPIN: u64 = 2;
/// Und der für bewegte Vorschauen
const PLAY: u64 = 3;
/// Zeitgeber, solange ein Regler sich bewegt
const SLIDE: u64 = 5;
/// Größe des Ladesymbols
const SPINNER: i32 = 28;
const RULE: i32 = 60;
const LOOK: usize = 0;
const SCREEN: usize = 1;
const SOUND: usize = 2;
const KEYS: usize = 3;
const ACCOUNT: usize = 4;
const STORAGE: usize = 5;
const NETWORK: usize = 6;
const CLOCK: usize = 7;
const ENERGY: usize = 8;
const ACCESS: usize = 9;
const KINDS: usize = 10;
const SAFETY: usize = 11;
const ABOUT: usize = 12;
/// Unterseiten und wozu sie gehören. Ihre Nummern fangen hier an, in der Liste links stehen sie nicht.
const SUB: usize = 100;
const SUBS: [(&str, usize); 54] = [("Hintergrundbild", LOOK), ("Sperrbild", LOOK), ("Taskleiste und Dock", LOOK), ("Startmenü und Bewegung", LOOK), ("Symbole und Farben", LOOK),
    ("Webbrowser", KINDS), ("E-Mail", KINDS), ("Bilder", KINDS), ("Text", KINDS), ("Musik und Video", KINDS), ("Nach Dateiart festlegen", KINDS),
    ("Zeitzone", CLOCK), ("Uhr stellen", CLOCK), ("Darstellung", CLOCK),
    ("Konsole", LOOK), ("Eigene Farben", LOOK), ("Alle Programme", NETWORK), ("Programm", NETWORK),
    ("Auflösung", SCREEN), ("Alle Auflösungen", SCREEN), ("Größe", SCREEN), ("Bildschirm 1", SCREEN), ("Standardorte", STORAGE), ("Ort", STORAGE), ("Mitteilungen", LOOK), ("Websuche", KINDS),
    ("Verlauf", NETWORK), ("Neu im Netz", NETWORK), ("Alle Programme", NETWORK), ("Alle Gegenstellen", NETWORK),
    ("Virenschutz", SAFETY), ("Geschützte Ordner", SAFETY), ("Quarantäne", SAFETY), ("Verlauf", SAFETY), ("Ausnahmen", SAFETY), ("Erlaubte Programme", SAFETY), ("Eintrag", SAFETY), ("Fund", SAFETY),
    ("Anmelden", ACCOUNT), ("Bestätigen", SAFETY),
    ("KI-Agenten", SAFETY), ("Agent", SAFETY), (NEW_NAME, SAFETY), ("Bildschirmgröße", SCREEN),
    ("Adapter", NETWORK), ("LAN", NETWORK), ("Layout", KEYS), ("Tastenkürzel", KEYS), ("Vorlage", KEYS), ("Klänge", SOUND), ("Klang", SOUND), ("Nach Uhrzeit", LOOK), ("Mikrofon", SOUND), ("Vorlagen unter „Neu“", STORAGE)];
const PICTURE: usize = SUB;
const LOCK: usize = SUB + 1;
const BAR: usize = SUB + 2;
const MOTION: usize = SUB + 3;
const TINTS: usize = SUB + 4;
const BROWSER: usize = SUB + 5;
const MAIL: usize = SUB + 6;
const PICTURES: usize = SUB + 7;
const TEXTS: usize = SUB + 8;
const MEDIA: usize = SUB + 9;
const ENDINGS: usize = SUB + 10;
const ZONES: usize = SUB + 11;
const SET: usize = SUB + 12;
const DISPLAY: usize = SUB + 13;
const CONSOLE: usize = SUB + 14;
const COLORS: usize = SUB + 15;
const PROGRAMS: usize = SUB + 16;
/// Ein einzelnes Programm, welches, steht in `network::Page`.
const PROGRAM: usize = SUB + 17;
const RESOLUTION: usize = SUB + 18;
const SIZES: usize = SUB + 19;
const SCALE: usize = SUB + 20;
/// Einer von mehreren Bildschirmen, welcher, steht in `display::Page`.
const ONE: usize = SUB + 21;
const PLACES: usize = SUB + 22;
/// Einer davon, welcher, steht in `places::Page`.
const PLACE: usize = SUB + 23;
const NEWS: usize = SUB + 24;
const WEB: usize = SUB + 25;
/// Netzwerkverlauf: Übersicht, wer zum ersten Mal wollte, alle Programme mit ihren Mengen, alle Gegenstellen eines Programms
const TRAFFIC: usize = SUB + 26;
const FRESH: usize = SUB + 27;
const EATERS: usize = SUB + 28;
const PEERS: usize = SUB + 29;
const SHIELD: usize = SUB + 30;
const GUARDED: usize = SUB + 31;
const KEPT: usize = SUB + 32;
const FINDS: usize = SUB + 33;
const SPARED: usize = SUB + 34;
const ALLOWED: usize = SUB + 35;
/// Ein geschützter Ordner, erlaubtes Programm oder eine Ausnahme, und ein Fund. Welcher, steht in `shield::Page`.
const ITEM: usize = SUB + 36;
const FIND: usize = SUB + 37;
/// Womit man sich ausweist, und was wie bestätigt wird, beides in `signin.rs`
const SIGNIN: usize = SUB + 38;
const PROVE: usize = SUB + 39;
/// Alle KI-Agenten, einer davon, welcher, steht in `agents::Page`, und das Fenster für einen neuen
const AGENTS: usize = SUB + 40;
const AGENT: usize = SUB + 41;
const NEW_AGENT: usize = SUB + 42;
/// Diagonale eines Bildschirms
const INCHES: usize = SUB + 43;
/// Alle Netzwerkkarten und eine davon
const ADAPTERS: usize = SUB + 44;
const ADAPTER: usize = SUB + 45;
/// Layout einer Tastatur, für welche, steht in `keys::Page`.
const LAYOUT: usize = SUB + 46;
const KEYMAP: usize = SUB + 47;
/// Kürzel wie bei Windows oder macOS
const TEMPLATE: usize = SUB + 48;
const TONES: usize = SUB + 49;
/// Ein einzelner Klang
const TONE: usize = SUB + 50;
/// Wann es hell und wann es dunkel ist
const DAY: usize = SUB + 51;
/// Welche Programme zuhören dürfen
const MICROPHONE: usize = SUB + 52;
/// Eigene Vorlagen im Rechtsklick von „Dateien“
const MODELS: usize = SUB + 53;
/// Platz der Zeilen „Virenschutz“ und „KI-Agenten“ über den Administratorrechten
const PROTECT: i32 = 2 * look::ROW + look::REST - 6;
/// Ab dieser Breite des Inhalts steht über einer Unterseite auch, wozu sie gehört.
const CRUMBS: i32 = 480;
/// Oberkante des Suchfelds und der Liste darunter
const FIELD: i32 = 16;
const LIST: i32 = FIELD + 32 + 14;
/// Nummer des Suchfelds und Kennung für „zeig diesen Bereich“ von einem zweiten Start
const SEARCH: u64 = 2;
/// Der Schreibstrich kommt ins Suchfeld oder verlässt es.
const FOUND: u64 = 0x100 << 16 | SEARCH;
const LEFT: u64 = 0x200 << 16 | SEARCH;
const SHOW_PAGE: u64 = 0x4e79_5345;

#[derive(Clone, Copy, PartialEq)]
enum Action {
    Console(console::Do),
    Page(usize),
    /// Dasselbe, ohne dass „Zurück“ sich die Seite davor merkt
    Show(usize),
    /// Treffer der Suche
    Found(usize),
    /// Zu der Seite, die davor zu sehen war, im schmalen Fenster von einem Bereich zur Liste
    Back,
    Tile(usize),
    Gallery(gallery::Do),
    /// Alles eine Stufe größer oder kleiner
    Size(bool),
    /// Tropfen am Schreibstrich an oder aus
    Drops,
    Snap,
    Grab,
    /// Ein Helfer für die Maus
    Mouse(u32),
    /// Einfärben an oder aus, eine der Farben, eine eigene
    Tint(bool),
    Color(usize),
    OwnColor,
    /// Die Farbe kommt aus dem Hintergrundbild oder bleibt, wie sie ist.
    PictureColor,
    Network(network::Do),
    Adapter(adapter::Do),
    Keys(keys::Do),
    Map(keymap::Do),
    Template(template::Do),
    Traffic(traffic::Do),
    /// Zeitabgleich an oder aus
    Automatic,
    Sync,
    Server(usize),
    OwnServer,
    /// Ein Teil der Uhrzeit, vor oder zurück
    Step(usize, bool),
    SetTime,
    /// Suche nach einer Zeitzone öffnen oder schließen
    ChangeZone,
    /// Treffer dieser Suche
    Town(usize),
    /// Ein anderes Programm für eine Dateiart, oder wieder das übliche
    Program(usize),
    Usual(usize),
    Default(defaults::Do),
    Web(web::Do),
    Lock(lock::Do),
    Account(account::Do),
    SignIn(signin::Do),
    /// „Ja“ eintippen, wenn der Hersteller unbekannt ist
    Typing,
    Clips(clips::Do),
    News(news::Do),
    Shield(shield::Do),
    Agent(agents::Do),
    Energy(energy::Do),
    Sound(sound::Do),
    Tone(tones::Do),
    /// Mikrofon
    Hearing(hearing::Do),
    /// Opens the window for the sound of the microphone.
    Voice,
    About(about::Do),
    Naming(naming::Do),
    Storage(storage::Do),
    Place(places::Do),
    Model(models::Do),
    Display(display::Do),
    /// Taskleiste und Schreibweise der Uhrzeit
    Bar(taskbar::Do),
    /// Hell oder dunkel
    Shade(shade::Do),
}
struct Tile {
    choice: wallpaper::Choice,
    /// Punkte in dieser Größe, leer = nicht lesbar
    preview: Option<(i32, i32, Vec<u32>)>,
}
/// Eine Seite, die der Benutzer schon gesehen hat, und was darauf gerade zu sehen war
struct Step {
    page: usize,
    of_sun: bool,
    scroll: i32,
    /// Im schmalen Fenster war es die Liste der Bereiche.
    list: bool,
    program: String,
    shield: shield::Shown,
    agent: u32,
    place: usize,
    tone: usize,
    screen: (usize, bool),
    board: Option<usize>,
}
/// So viele Seiten merkt sich „Zurück“.
const STEPS: usize = 50;

struct App {
    page: usize,
    /// Die Liste der Orte kam von „Nach Uhrzeit“.
    of_sun: bool,
    /// Der Weg hierher, die letzte Seite steht hinten.
    steps: Vec<Step>,
    /// Im schmalen Fenster ist gerade die Liste zu sehen.
    list: bool,
    search: u64,
    /// Treffer, `None` = es wird nichts gesucht
    found: Option<Vec<usize>>,
    tiles: Vec<Tile>,
    /// Eine Vorschau wird gerade nebenher gerechnet.
    drawing: bool,
    chosen: String,
    gallery: gallery::Gallery,
    network: network::Page,
    adapter: adapter::Page,
    naming: naming::Page,
    keyboards: keys::Page,
    map: keymap::Page,
    template: template::Page,
    traffic: traffic::Page,
    kinds: Vec<assoc::Kind>,
    defaults: defaults::Page,
    web: web::Page,
    clock: clock::Page,
    bar: taskbar::Page,
    shade: shade::Page,
    tones: tones::Page,
    hearing: hearing::Page,
    lock: lock::Page,
    account: account::Page,
    signin: signin::Page,
    about: about::Page,
    storage: storage::Page,
    news: news::Page,
    shield: shield::Page,
    agents: agents::Page,
    places: places::Page,
    models: models::Page,
    display: display::Page,
    /// Die Frage des Systems ist noch offen.
    asking: bool,
    scroll: i32,
    hot: Option<Action>,
    /// Mit der Tastatur gewählt. Zu sehen ist es erst, wenn jemand Tasten benutzt.
    focus: Action,
    keys: bool,
    /// Überschrift, Abschnitt
    fonts: [u64; 2],
    /// Der Bereich vor dem Namen einer Unterseite
    thin: u64,
    /// Für kleine Knöpfe neben einer Überschrift
    small: u64,
    /// Buchstabe in einem kleinen und einem großen Feld
    letters: [u64; 2],
    grounds: RefCell<preview::Grounds>,
    /// Diese Auswahl führt gerade etwas vor, seit dieser Zeit.
    play: Option<(Action, u64)>,
}

/// Wie bei `NyuSetTint`, gilt ab dem nächsten Zeichnen.
static TINT: AtomicU32 = AtomicU32::new(0);
fn tint() -> Option<u32> {
    let tint = TINT.load(Relaxed);
    (tint & TINTED != 0).then_some(tint & 0xff_ffff)
}
/// Farbe aus dem Design als COLORREF. Flächen nehmen etwas von der Farbe des Benutzers an.
fn color(rgb: u32) -> u32 {
    gui::color(wash(rgb))
}
/// Dasselbe in der Schreibweise des Designs
fn wash(rgb: u32) -> u32 {
    grafik::washed(rgb, tint())
}
/// Zu welchem Bereich eine Seite gehört
fn owner(page: usize) -> usize {
    if page < SUB { page } else { SUBS[page - SUB].1 }
}
/// Wohin es von einer Seite zurückgeht, die jemand direkt geöffnet hat
fn parent(page: usize) -> usize {
    match page {
        COLORS => CONSOLE,
        PLACE => PLACES,
        TONE => TONES,
        EATERS => TRAFFIC,
        PEERS => PROGRAM,
        ITEM | FIND => SHIELD,
        ADAPTER => ADAPTERS,
        GUARDED..=SPARED => SHIELD,
        ALLOWED => GUARDED,
        AGENT | NEW_AGENT => AGENTS,
        page => owner(page),
    }
}
/// Der Verlauf und seine Unteransichten
fn is_traffic(page: usize) -> bool {
    (TRAFFIC..=PEERS).contains(&page)
}
/// Alles, was unter „Netzwerk“ liegt
fn is_network(page: usize) -> bool {
    owner(page) == NETWORK
}
fn name(page: usize) -> &'static str {
    if page < SUB { PAGES[page].0 } else { SUBS[page - SUB].0 }
}
/// Farbe eines Bereichs, eingefärbt haben alle dieselbe.
fn page_color(page: usize) -> u32 {
    tint().map_or(PAGES[page].1, grafik::readable)
}

unsafe fn app<'a>(window: u64) -> Option<&'a mut App> {
    (GetWindowLongPtrW(window, -21) as *mut App).as_mut()
}
unsafe fn font(height: i32, weight: i32) -> u64 {
    let mut bytes = [0u8; 92];
    bytes[..4].copy_from_slice(&(-height).to_le_bytes());
    bytes[16..20].copy_from_slice(&weight.to_le_bytes());
    CreateFontIndirectW(bytes.as_ptr())
}
unsafe fn write(dc: u64, font: u64, area: Rect, ink: u32, text: &str, format: u32) {
    SelectObject(dc, font);
    SetTextColor(dc, color(ink));
    let text: Vec<u16> = text.encode_utf16().collect();
    // DT_NOPREFIX, DT_END_ELLIPSIS
    DrawTextW(dc, text.as_ptr(), text.len() as i32, &mut { area }, format | 0x8800);
}
/// Dieses Fenster zeigt nur eine Seite, ohne die Liste der Bereiche.
static ALONE: AtomicBool = AtomicBool::new(false);
/// Breite der Spalte links vom Inhalt
fn side(client: &Rect) -> i32 {
    if client.right < NARROW || ALONE.load(Relaxed) { 0 } else { SIDE }
}
const LINE: u32 = 0x24; // senkrecht in der Mitte, eine Zeile

impl App {
    /// Wohin der Fokus geht, wenn es seinen Platz nicht mehr gibt
    fn home(&self) -> Action {
        match self.page {
            NEW_AGENT => Action::Agent(agents::Do::Next),
            page if page < SUB => Action::Page(page),
            _ => Action::Back,
        }
    }
    /// Wohin es von der Seite zurückgeht, die gerade offen ist: immer zu der, die der Benutzer davor gesehen hat
    fn behind(&self) -> usize {
        self.steps.last().map_or_else(|| self.parent(), |step| step.page)
    }
    /// Merkt sich die offene Seite, bevor eine andere kommt.
    fn remember(&mut self, client: &Rect, next: usize) {
        let list = self.list && side(client) == 0;
        // Das Fenster für einen neuen Agenten hat kein Zurück.
        if self.page == NEW_AGENT || self.page == next && !list {
            return;
        }
        if self.steps.len() == STEPS {
            self.steps.remove(0);
        }
        self.steps.push(Step { page: self.page, of_sun: self.of_sun, scroll: self.scroll, list, program: self.network.chosen().into(), shield: self.shield.shown(), agent: self.agents.shown(),
            place: self.places.shown(), tone: self.tones.at(), screen: self.display.shown(), board: self.keyboards.shown() });
    }
    /// Holt die letzte Seite, die es noch gibt. Ein entferntes Programm überspringt „Zurück“.
    fn last_step(&mut self) -> Option<Step> {
        while let Some(step) = self.steps.pop() {
            self.network.choose(step.program.clone());
            self.shield.show(step.shield.clone());
            self.agents.show(step.agent);
            self.places.show(step.place);
            self.tones.show(step.tone);
            self.display.show(step.screen);
            self.keyboards.show(step.board);
            self.of_sun = step.of_sun;
            let there = match step.page {
                PROGRAM | PEERS => self.has_program(),
                page if agents::is_page(page) => self.agents.has(page),
                page => self.display.has(page) && self.shield.has(page),
            };
            if there || step.list {
                return Some(step);
            }
        }
        None
    }
    fn parent(&self) -> usize {
        match self.page {
            SIZES => RESOLUTION,
            SCALE if self.display.is_overall() => SCREEN,
            RESOLUTION | SCALE | INCHES if self.display.has_many() => ONE,
            ZONES if self.of_sun => DAY,
            page => parent(page),
        }
    }
    /// Der Bereich, in dem jemand gerade ist. Der Ort für den Sonnenstand gehört zu „Aussehen“, auch wenn es dieselbe Liste ist wie bei der Uhr.
    fn area(&self) -> usize {
        if self.page == ZONES && self.of_sun { LOOK } else { owner(self.page) }
    }
    /// Ein Programm hat seinen eigenen Namen.
    fn title(&self) -> &str {
        match self.page {
            ITEM | FIND => self.shield.title(self.page),
            AGENT => self.agents.title(),
            page => self.name(page),
        }
    }
    fn name(&self, page: usize) -> &str {
        match page {
            PROGRAM => self.network.title(),
            ONE => self.display.title(),
            PLACE => self.places.title(),
            TONE => self.tones.title(),
            ZONES if self.of_sun => "Dein Ort",
            page => name(page),
        }
    }
    /// Weiß die Firewall oder der Verlauf etwas über das gewählte Programm?
    fn has_program(&self) -> bool {
        self.network.has_chosen() || self.traffic.knows(self.network.chosen())
    }
    /// Steht über der Unterseite auch der Bereich?
    fn has_crumbs(&self, client: &Rect) -> bool {
        self.page >= SUB && client.right - side(client) - 2 * EDGE >= CRUMBS
    }
    /// So weit lässt sich der Inhalt schieben.
    fn most(&self, client: &Rect) -> i32 {
        if let Some(bottom) = self.gallery_bottom(client) {
            return (bottom + self.scroll + EDGE - client.bottom).max(0);
        }
        match self.page {
            CONSOLE | COLORS => (console::bottom(self.page, client, self.scroll) + self.scroll + EDGE - client.bottom).max(0),
            LOOK | MOTION | TINTS | DAY => (look::bottom(self.page, client, self.scroll) + self.scroll + EDGE - client.bottom).max(0),
            PICTURE => (self.grid_bottom(client) + self.scroll + EDGE - client.bottom).max(0),
            BAR => (taskbar::bottom(client, self.scroll) + self.scroll + EDGE - client.bottom).max(0),
            ACCESS => (access::bottom(client, self.scroll) + self.scroll + EDGE - client.bottom).max(0),
            SOUND => (sound::bottom(client, self.scroll) + self.scroll + EDGE - client.bottom).max(0),
            MICROPHONE => (self.hearing.bottom(client, self.scroll) + self.scroll + EDGE - client.bottom).max(0),
            TONES | TONE => (self.tones.bottom(self.page, client, self.scroll) + self.scroll + EDGE - client.bottom).max(0),
            ENERGY => (energy::bottom(client, self.scroll) + self.scroll + EDGE - client.bottom).max(0),
            SAFETY => (clips::bottom(client, self.scroll) + self.scroll + EDGE - client.bottom).max(0),
            LOCK => (self.lock.bottom(client, self.scroll) + self.scroll + EDGE - client.bottom).max(0),
            ACCOUNT => (self.account.bottom(client, self.scroll) + self.scroll + EDGE - client.bottom).max(0),
            TRAFFIC..=PEERS => (self.traffic.bottom(self.page, client, self.scroll) + self.scroll + EDGE - client.bottom).max(0),
            NETWORK | PROGRAMS | PROGRAM => (self.network.bottom(self.page, client, self.scroll, &self.traffic) + self.scroll + EDGE - client.bottom).max(0),
            ADAPTERS | ADAPTER => (self.adapter.bottom(self.page, client, self.scroll) + self.scroll + EDGE - client.bottom).max(0),
            KEYS | LAYOUT => (self.keyboards.bottom(self.page, client, self.scroll) + self.scroll + EDGE - client.bottom).max(0),
            KEYMAP => (self.map.bottom(client, self.scroll) + self.scroll + EDGE - client.bottom).max(0),
            TEMPLATE => (self.template.bottom(client, self.scroll) + self.scroll + EDGE - client.bottom).max(0),
            NEWS => (self.news.bottom(client, self.scroll) + self.scroll + EDGE - client.bottom).max(0),
            SCREEN | RESOLUTION..=ONE | INCHES => (self.display.bottom(self.page, client, self.scroll) + self.scroll + EDGE - client.bottom).max(0),
            STORAGE => (self.storage.bottom(client, self.scroll) + self.scroll + EDGE - client.bottom).max(0),
            PLACES | PLACE => (self.places.bottom(self.page, client, self.scroll) + self.scroll + EDGE - client.bottom).max(0),
            MODELS => (self.models.bottom(client, self.scroll) + self.scroll + EDGE - client.bottom).max(0),
            ABOUT => (self.about.bottom(client, self.scroll, &self.naming) + self.scroll + EDGE - client.bottom).max(0),
            KINDS | BROWSER..=MEDIA => (self.defaults.bottom(self.page, client, self.scroll) + self.scroll + EDGE - client.bottom).max(0),
            SHIELD..=FIND => (self.shield.bottom(self.page, client, self.scroll) + self.scroll + EDGE - client.bottom).max(0),
            AGENTS..=NEW_AGENT => (self.agents.bottom(self.page, client, self.scroll) + self.scroll + if self.page == NEW_AGENT { agents::TOP } else { EDGE } - client.bottom).max(0),
            SIGNIN | PROVE => (signin::Page::bottom(self.page, client, self.scroll) + self.scroll + EDGE - client.bottom).max(0),
            WEB => (self.web.bottom(client, self.scroll) + self.scroll + EDGE - client.bottom).max(0),
            ENDINGS => (self.kind(self.kinds.len(), client).top + self.scroll + EDGE - client.bottom).max(0),
            CLOCK | ZONES..=DISPLAY => (self.clock.bottom(self.page, client, self.scroll) + self.scroll + EDGE - client.bottom).max(0),
            _ => 0,
        }
    }
    /// Führen zum Virenschutz und zu den KI-Agenten.
    fn safety_rows(&self, client: &Rect) -> [Rect; 2] {
        [0, 1].map(|at| Rect::sized(side(client) + EDGE, HEAD + look::ROW * at - self.scroll, client.right - side(client) - 2 * EDGE, look::ROW))
    }
    fn typing_row(&self, client: &Rect) -> Rect {
        Rect::sized(side(client) + EDGE, HEAD + PROTECT + 32 - self.scroll, client.right - side(client) - 2 * EDGE, RULE)
    }
    /// Zeile mit einer Dateiart
    fn kind(&self, at: usize, client: &Rect) -> Rect {
        Rect::sized(side(client) + EDGE, HEAD + 34 + RULE * at as i32 - self.scroll, client.right - side(client) - 2 * EDGE, RULE)
    }
    /// Breite der Bereichsliste, falls sie zu sehen ist
    fn sidebar(&self, client: &Rect) -> Option<i32> {
        match side(client) {
            0 => self.list.then_some(client.right),
            side => Some(side),
        }
    }
    /// Schiebt das Suchfeld an seinen Platz oder versteckt es.
    unsafe fn arrange(&mut self, window: u64, client: &Rect) {
        let width = self.sidebar(client);
        // Das Feld selbst hat keinen Rand, es liegt in der schwebenden Fläche aus `sidebar`.
        SetWindowPos(self.search, 0, 12 + 34, FIELD + 6, width.unwrap_or(SIDE) - 24 - 44, 20, if width.is_some() && !self.display.is_trying() { 0x54 } else { 0x94 });
        let shown = side(client) > 0 || !self.list;
        self.clock.arrange(self.page, client, self.scroll, shown);
        self.display.arrange(self.page, client, self.scroll, shown);
        self.adapter.arrange(self.page, client, self.scroll, shown);
        self.naming.arrange(client, about::below(client, self.scroll), shown && self.page == ABOUT);
        self.models.arrange(client, self.scroll, shown && self.page == MODELS);
        self.keyboards.arrange(self.page, client, self.scroll, shown);
        self.tones.arrange(self.page, client, self.scroll, shown);
        self.map.arrange(client, self.scroll, shown && self.page == KEYMAP);
        self.web.arrange(client, self.scroll, shown && self.page == WEB);
        self.traffic.arrange(self.page, client, self.scroll, shown);
        self.agents.arrange(self.page, client, self.scroll, shown);
        self.arrange_gallery(window, client, shown);
    }
    /// Alles, was man anklicken kann, in der Reihenfolge der Tabulatortaste
    fn items(&self, client: &Rect) -> Vec<(Rect, Action)> {
        let mut items = Vec::new();
        // Die Rückfrage geht vor.
        if self.display.is_trying() {
            return self.display.items(self.page, client, self.scroll);
        }
        self.sidebar_items(client, &mut items);
        if side(client) == 0 && self.list {
            return items;
        }
        self.content_items(client, items)
    }
    fn sidebar_items(&self, client: &Rect, items: &mut Vec<(Rect, Action)>) {
        if let Some(width) = self.sidebar(client) {
            let place = |i: usize, height: i32| Rect::sized(12, LIST + (height + 4) * i as i32, width - 24, height);
            match &self.found {
                Some(found) => items.extend(found.iter().enumerate().map(|(i, &topic)| (place(i, 46), Action::Found(topic)))),
                None => items.extend((0..PAGES.len()).map(|i| (place(i, 38), Action::Page(i)))),
            }
        }
    }
    fn content_items(&self, client: &Rect, mut items: Vec<(Rect, Action)>) -> Vec<(Rect, Action)> {
        if (side(client) == 0 || self.page >= SUB || !self.steps.is_empty()) && self.page != NEW_AGENT && self.gallery_bottom(client).is_none() {
            let left = side(client) + EDGE - 12;
            let width = if self.has_crumbs(client) { 38 + unsafe { measure(self.thin, &self.name(self.behind()).encode_utf16().collect::<Vec<_>>()) }[0] } else { 32 };
            items.push((Rect::sized(left, 21 - self.scroll, width, 32), Action::Back));
        }
        if matches!(self.page, CONSOLE | COLORS) {
            items.extend(console::items(self.page, client, self.scroll));
        }
        if matches!(self.page, LOOK | MOTION | TINTS | DAY) {
            items.extend(look::items(self.page, client, self.scroll));
        }
        if self.page == PICTURE {
            if self.gallery_items(client, &mut items) {
                return items;
            }
        }
        if matches!(self.page, NETWORK | PROGRAMS | PROGRAM) {
            items.extend(self.network.items(self.page, client, self.scroll, self.asking, &self.traffic));
        }
        if matches!(self.page, ADAPTERS | ADAPTER) {
            items.extend(self.adapter.items(self.page, client, self.scroll));
        }
        if matches!(self.page, KEYS | LAYOUT) {
            items.extend(self.keyboards.items(self.page, client, self.scroll));
        }
        if self.page == KEYMAP {
            items.extend(self.map.items(client, self.scroll));
        }
        if self.page == TEMPLATE {
            items.extend(self.template.items(client, self.scroll));
        }
        if matches!(self.page, TRAFFIC..=PEERS) {
            items.extend(self.traffic.items(self.page, client, self.scroll));
        }
        if matches!(self.page, KINDS | BROWSER..=MEDIA) {
            items.extend(self.defaults.items(self.page, client, self.scroll));
        }
        if self.page == WEB {
            items.extend(self.web.items(client, self.scroll));
        }
        if self.page == ENDINGS {
            for (i, kind) in self.kinds.iter().enumerate() {
                let row = self.kind(i, client);
                let button = |right: i32| Rect::sized(row.right - TILE_GAP - right - 120, row.top + 14, 120, 32);
                if kind.own {
                    items.push((button(128), Action::Usual(i)));
                }
                items.push((button(0), Action::Program(i)));
            }
        }
        if matches!(self.page, CLOCK | ZONES..=DISPLAY) {
            items.extend(self.clock.items(self.page, client, self.scroll));
        }
        if self.page == SOUND {
            items.extend(sound::items(client, self.scroll));
        }
        if self.page == MICROPHONE {
            items.extend(self.hearing.items(client, self.scroll));
        }
        if matches!(self.page, TONES | TONE) {
            items.extend(self.tones.items(self.page, client, self.scroll));
        }
        if self.page == ENERGY {
            items.extend(energy::items(client, self.scroll));
        }
        if self.page == ACCESS {
            items.extend(access::items(client, self.scroll));
        }
        if self.page == BAR {
            items.extend(taskbar::items(client, self.scroll));
        }
        if self.page == LOCK {
            items.extend(self.lock.items(client, self.scroll));
        }
        if self.page == SAFETY {
            let row = self.typing_row(client);
            items.extend(self.safety_rows(client).into_iter().zip([Action::Page(SHIELD), Action::Page(AGENTS)]));
            items.push((Rect::sized(row.right - TILE_GAP - 44, row.top + 18, 44, 24), Action::Typing));
            items.push((row.moved(0, RULE), Action::Page(PROVE)));
            items.extend(clips::items(client, self.scroll));
        }
        if shield::is_page(self.page) {
            items.extend(self.shield.items(self.page, client, self.scroll, self.asking));
        }
        if agents::is_page(self.page) {
            items.extend(self.agents.items(self.page, client, self.scroll, self.asking));
        }
        if self.page == ABOUT {
            items.extend(about::items(client, self.scroll));
            items.extend(self.naming.items(client, about::below(client, self.scroll)));
        }
        if self.page == NEWS {
            items.extend(self.news.items(client, self.scroll));
        }
        if matches!(self.page, SCREEN | RESOLUTION..=ONE | INCHES) {
            items.extend(self.display.items(self.page, client, self.scroll));
        }
        if self.page == STORAGE {
            items.extend(self.storage.items(client, self.scroll));
        }
        if matches!(self.page, PLACES | PLACE) {
            items.extend(self.places.items(self.page, client, self.scroll));
        }
        if self.page == MODELS {
            items.extend(self.models.items(client, self.scroll));
        }
        if self.page == ACCOUNT {
            items.extend(self.account.items(client, self.scroll));
        }
        if matches!(self.page, SIGNIN | PROVE) {
            items.extend(self.signin.items(self.page, client, self.scroll));
        }
        items
    }
    unsafe fn button(&self, dc: u64, area: &Rect, action: Action, text: &str) {
        let (hot, focus) = (self.hot == Some(action), self.keys && self.focus == action);
        raised(dc, area, BUTTON_RADIUS, hot, focus, Height::Button);
        write(dc, GetStockObject(17), *area, INK, text, LINE | 1);
    }
    unsafe fn switch(&self, dc: u64, area: &Rect, action: Action, on: bool) {
        let focus = self.keys && self.focus == action;
        if focus {
            round(dc, &area.grown(3), 15, color(SURFACE), color(INK));
        }
        toggle(dc, area, on, gui::color(grafik::readable(page_color(self.area()))), color(CONTROL), color(SURFACE));
    }
    /// Feld in einer Auswahl aus mehreren nebeneinander
    unsafe fn segment(&self, dc: u64, area: &Rect, action: Action, on: bool, text: &str) {
        let (hot, focus) = (self.hot == Some(action), self.keys && self.focus == action);
        if on || focus || hot {
            let back = if on { grafik::readable(page_color(self.area())) } else { wash(BORDER) };
            round(dc, area, 6, gui::color(back), if focus { color(INK) } else { gui::color(back) });
        }
        write(dc, GetStockObject(17), *area, if on { WHITE } else { INK }, text, LINE | 1);
    }
    /// Kreis rechts in einer Zeile, eine von mehreren
    unsafe fn radio(&self, dc: u64, area: &Rect, action: Action, on: bool) {
        let (hot, focus) = (self.hot == Some(action), self.keys && self.focus == action);
        let ring = Rect::sized(area.right - TILE_GAP - 20, area.top + (area.height() - 20) / 2, 20, 20);
        if focus {
            round(dc, &ring.grown(3), 13, color(SURFACE), color(INK));
        }
        let edge = color(if on { ACCENT } else if hot { INK } else { CONTROL });
        round(dc, &ring, 10, if on { edge } else { color(SURFACE) }, edge);
        if on {
            round(dc, &ring.grown(-6), 4, color(SURFACE), color(SURFACE));
        }
    }
    /// Runde Farbe zum Anklicken, mit einem Ring um die gewählte. Ohne Farbe ein Plus für eine eigene
    unsafe fn swatch(&self, dc: u64, area: &Rect, action: Action, own: Option<u32>) {
        let (hot, focus) = (self.hot == Some(action), self.keys && self.focus == action);
        let chosen = own.is_some() && own == tint();
        let ring = color(if chosen { INK } else if focus || hot { CONTROL } else { SURFACE });
        round(dc, area, 15, color(SURFACE), ring);
        if chosen || focus {
            round(dc, &area.grown(-1), 14, color(SURFACE), ring);
        }
        let inner = area.grown(-4);
        match own {
            Some(own) => round(dc, &inner, 11, gui::color(own), gui::color(own)),
            None => {
                round(dc, &inner, 11, color(ELEVATED), color(BORDER));
                write(dc, GetStockObject(17), Rect { top: inner.top - 1, ..inner }, INK, "+", LINE | 1);
            }
        }
    }
}
/// Name und Erklärung einer Zeile. `room` gehört dem, was rechts steht.
unsafe fn label(dc: u64, area: &Rect, name: &str, about: &str, room: i32) {
    let (font, text) = (GetStockObject(17), Rect { left: area.left + TILE_GAP, right: area.right - TILE_GAP - room, ..*area });
    if about.is_empty() {
        return write(dc, font, text, INK, name, LINE);
    }
    let top = (area.top + area.bottom) / 2 - 20;
    write(dc, font, Rect { top, bottom: top + 21, ..text }, INK, name, LINE);
    write(dc, font, Rect { top: top + 20, bottom: top + 40, ..text }, MUTED, about, LINE);
}
unsafe fn hit(window: u64, x: i32, y: i32) -> Option<Action> {
    app(window)?.items(&size(window)).into_iter().find(|item| item.0.contains(x, y)).map(|item| item.1)
}

unsafe fn paint(window: u64) {
    let mut info = Paint::default();
    let screen = BeginPaint(window, &mut info);
    let client = size(window);
    let look = wallpaper::screen();
    gui::use_shade(look[26]);
    TINT.store(look[19], Relaxed);
    // Erst im Speicher, sonst flackert es.
    let dc = CreateCompatibleDC(screen);
    let bitmap = CreateCompatibleBitmap(screen, client.right.max(1), client.bottom.max(1));
    let old = SelectObject(dc, bitmap);
    SetBkMode(dc, 1);
    if let Some(app) = app(window) {
        app.grounds.get_mut().begin();
        if side(&client) > 0 || !app.list {
            content(app, dc, &client);
        }
        if let Some(width) = app.sidebar(&client) {
            sidebar(app, dc, &client, width);
        }
        app.display.paint_question(app, dc, &client);
    }
    // Der Zeitgeber läuft nur, solange es etwas zu drehen gibt.
    if app(window).is_some_and(|app| spinner(app, dc, &client)) {
        SetTimer(window, SPIN, 33, 0);
    } else {
        KillTimer(window, SPIN);
    }
    if app(window).is_some_and(|app| app.grounds.get_mut().is_missing()) {
        PostMessageW(window, NEXT, 0, 0);
    }
    BitBlt(screen, 0, 0, client.right, client.bottom, dc, 0, 0, 0x00cc_0020);
    SelectObject(dc, old);
    DeleteDC(dc);
    DeleteObject(bitmap);
    EndPaint(window, &info);
}
/// Zeichnet das Ladesymbol, wenn die gezeigte Seite auf etwas wartet.
unsafe fn spinner(app: &App, dc: u64, client: &Rect) -> bool {
    let shown = side(client) > 0 || !app.list;
    let place = match app.page {
        NETWORK if shown && app.network.state.waits => (client.right - EDGE - TILE_GAP - SPINNER, HEAD - app.scroll + (60 - SPINNER) / 2),
        SET if shown => match app.clock.waiting(client, app.scroll) {
            Some(place) => place,
            None => return false,
        },
        STORAGE if shown => match app.storage.waiting(client, app.scroll) {
            Some(place) => place,
            None => return false,
        },
        _ => return false,
    };
    // Bei „Speicher“ steht es nicht auf einer Karte.
    let back = if app.page == STORAGE { CANVAS } else { SURFACE };
    picture_on(dc, place, SPINNER, back, |canvas| grafik::loading(canvas, 0, 0, SPINNER, INK, GetTickCount64()));
    true
}
/// Nächstes Bild des Ladesymbols, ohne den Rest neu zu zeichnen
unsafe fn spin(app: &App, window: u64) {
    let dc = GetDC(window);
    if !spinner(app, dc, &size(window)) {
        KillTimer(window, SPIN);
    }
    ReleaseDC(window, dc);
}
unsafe fn sidebar(app: &App, dc: u64, client: &Rect, width: i32) {
    fill(dc, &Rect { right: width, ..*client }, color(FRAME));
    let field = Rect::sized(12, FIELD, width - 24, 32);
    float(dc, &field, BUTTON_RADIUS, wash(SURFACE), Height::Button);
    if GetFocus() == app.search {
        let tone = grafik::readable(page_color(app.area()));
        round(dc, &field, BUTTON_RADIUS, color(SURFACE), gui::color(tone));
    }
    face::icon(dc, &Rect::sized(field.left + 10, field.top + 8, 16, 16), grafik::sign::LENS, MUTED, SURFACE);
    if app.found.as_ref().is_some_and(Vec::is_empty) {
        write(dc, GetStockObject(17), Rect::sized(24, LIST, width - 32, 24), MUTED, "Nichts gefunden", LINE);
    }
    let mut items = Vec::new();
    app.sidebar_items(client, &mut items);
    for (area, action) in items {
        let (i, name, below) = match action {
            Action::Page(i) if i < SUB => (i, PAGES[i].0, ""),
            Action::Found(topic) => {
                let (topic, _, page) = search::TOPICS[topic];
                (owner(page), topic, if name(page) == topic { PAGES[owner(page)].0 } else { name(page) })
            }
            _ => continue,
        };
        let here = app.area() == i && below.is_empty() && side(client) > 0;
        let focus = app.keys && app.focus == action;
        if here || app.hot == Some(action) || focus {
            if here {
                float(dc, &area, BUTTON_RADIUS, wash(SURFACE), Height::Button);
            }
            if focus || !here {
                let back = if here { SURFACE } else { CANVAS };
                round(dc, &area, BUTTON_RADIUS, color(back), color(if focus { CONTROL } else { back }));
            }
        }
        let badge = Rect::sized(area.left + 10, area.top + (area.height() - 24) / 2, 24, 24);
        sign(dc, i, (badge.left, badge.top), if here { SURFACE } else if app.hot == Some(action) || focus { CANVAS } else { FRAME });
        let text = Rect { left: badge.right + 10, right: area.right - 6, ..area };
        if below.is_empty() {
            write(dc, GetStockObject(17), text, INK, name, LINE);
        } else {
            write(dc, GetStockObject(17), Rect { top: area.top + 4, bottom: area.top + 24, ..text }, INK, name, LINE);
            write(dc, GetStockObject(17), Rect { top: area.top + 22, bottom: area.top + 42, ..text }, MUTED, below, LINE);
        }
    }
}
/// Farbiges Feld mit dem Zeichen eines Bereichs. `under` ist die Farbe, auf der es liegt.
unsafe fn sign(dc: u64, page: usize, (x, y): (i32, i32), under: grafik::Color) {
    const SIDE: i32 = 24;
    let Some(mut image) = Surface::scaled(SIDE, SIDE, wallpaper::scale(), wash(under)) else { return };
    let side = image.bounds().right;
    grafik::badge::badge(&mut Canvas::new(&mut image), page, 0, 0, SIDE, page_color(page));
    let pixels: Vec<u32> = (0..side).flat_map(|y| image.read(y)).map(|&pixel| pixel | 0xff00_0000).collect();
    NyuDrawPixels(dc, &Rect::sized(x, y, SIDE, SIDE), pixels.as_ptr(), side, side);
}
/// Farbiges Feld mit einem Zeichen am Anfang einer Zeile
unsafe fn mark(dc: u64, strokes: &[grafik::sign::Stroke], area: &Rect, tone: u32, under: grafik::Color) {
    let Some(mut image) = Surface::scaled(area.width(), area.height(), wallpaper::scale(), wash(under)) else { return };
    // Das Zeichen ist kleiner als sein Feld, sonst wirkte es gedrängt.
    let (width, side) = (image.bounds().right, area.width());
    let mut canvas = Canvas::new(&mut image);
    grafik::badge::plate(&mut canvas, &[], (0, 0), side, tone, 0);
    grafik::sign::drawn(&mut canvas, strokes, side / 6, side / 6, side - side / 6 * 2, 0xffffff, 18);
    let pixels: Vec<u32> = (0..image.bounds().bottom).flat_map(|y| image.read(y)).map(|&pixel| pixel | 0xff00_0000).collect();
    NyuDrawPixels(dc, area, pixels.as_ptr(), width, image.bounds().bottom);
}
/// Der wichtigste Knopf einer Karte, in ihrer Farbe
unsafe fn strong(dc: u64, area: &Rect, tone: u32, lit: bool, text: &str) {
    let tone = grafik::readable(tone);
    float(dc, area, BUTTON_RADIUS, if lit { grafik::mix(tone, 0, 32) } else { tone }, Height::Button);
    write(dc, GetStockObject(17), *area, WHITE, text, LINE | 1);
}
/// Fragt nach einer Farbe, `now` ist schon gewählt.
unsafe fn pick_color(window: u64, now: u32) -> Option<u32> {
    let mut custom = [0xff_ffff; 16];
    // CC_RGBINIT, CC_FULLOPEN
    let mut request = ColorRequest { size: size_of::<ColorRequest>() as u32, owner: window, instance: 0, color: gui::color(now),
        custom: custom.as_mut_ptr(), flags: 3, rest: [0; 3] };
    (ChooseColorW(&mut request) != 0).then(|| gui::color(request.color))
}
unsafe fn card(dc: u64, area: &Rect) {
    float(dc, area, CARD_RADIUS, wash(SURFACE), Height::Card);
}
/// Karte oder Knopf zum Anklicken: unter der Maus etwas dunkler, mit der Tastatur gewählt ein Rahmen
unsafe fn raised(dc: u64, area: &Rect, radius: i32, hot: bool, focus: bool, height: Height) {
    let back = gui::back(hot, height);
    float(dc, area, radius, wash(back), height);
    if focus {
        round(dc, area, radius, color(back), color(CONTROL));
    }
}
/// Der Inhalt liegt als eigene Fläche mit runden Ecken neben der Seitenleiste. Ist das Fenster schmal, füllt er es ganz.
unsafe fn content(app: &App, dc: u64, client: &Rect) {
    let left = side(client);
    if left == 0 {
        fill(dc, client, color(CANVAS));
        return page(app, dc, client);
    }
    sheet(dc, client, left, [wash(FRAME), wash(CANVAS)]);
    page(app, dc, client);
    end_sheet(dc, client, left, wash(FRAME));
}
/// Das Symbol des Bereichs mit seinem Schein, und wo daneben der Titel beginnt. Im schmalen Fenster fehlt beides.
unsafe fn head(dc: u64, app: &App, client: &Rect, left: i32, scroll: i32) -> i32 {
    if side(client) == 0 {
        return left;
    }
    let (page, place) = (app.area(), Rect::sized(left, 19 - scroll, gui::MARK, gui::MARK));
    shine(dc, (place.left + gui::MARK / 2, place.top + gui::MARK / 2), wash(CANVAS), page_color(page));
    let Some(mut image) = Surface::scaled(gui::MARK, gui::MARK, wallpaper::scale(), page_color(page)) else { return left };
    let side = image.bounds().right;
    grafik::badge::badge(&mut Canvas::new(&mut image), page, 0, 0, gui::MARK, page_color(page));
    let mut pixels: Vec<u32> = (0..side).flat_map(|y| image.read(y)).copied().collect();
    // Darunter liegt der Schein, also bleiben die Ecken durchsichtig.
    grafik::depth::cut(&mut pixels, side, side * 7 / 24);
    NyuDrawPixels(dc, &place, pixels.as_ptr(), side, side);
    place.right + 14
}
unsafe fn page(app: &App, dc: u64, client: &Rect) {
    let (normal, [large, section]) = (GetStockObject(17), app.fonts);
    let (left, right) = (side(client) + EDGE, client.right - EDGE);
    let narrow = side(client) == 0;
    let back = app.content_items(client, Vec::new()).into_iter().find(|item| item.1 == Action::Back);
    let start = back.map_or(left, |(area, _)| if app.has_crumbs(client) { area.right + 26 } else { area.right + 12 });
    // Erst der Schein, dann alles, was darauf liegt.
    let title = |scroll: i32| {
        let from = head(dc, app, client, start, scroll);
        if let Some((area, action)) = back {
            if narrow && app.page < SUB {
                app.button(dc, &area, action, "‹");
            } else {
                let focus = app.keys && app.focus == action;
                if focus || app.hot == Some(action) {
                    round(dc, &area, CONTROL_RADIUS, color(ELEVATED), color(if focus { CONTROL } else { ELEVATED }));
                }
                gallery::icon(dc, area.left + 14, area.top + 16, 16, &[&[(2, -4), (-2, 0), (2, 4)]], INK);
                if app.has_crumbs(client) {
                    write(dc, app.thin, Rect { left: area.left + 30, right: area.right + 8, ..area }, MUTED, app.name(app.behind()), LINE);
                    gallery::icon(dc, area.right + 12, area.top + 17, 16, &[&[(-2, -4), (2, 0), (-2, 4)]], FAINT);
                }
            }
        }
        write(dc, large, Rect::new(from, 16 - scroll, right - if app.page == AGENT { 104 } else { traffic::room(app.page, client) }, HEAD - 16 - scroll), INK, app.title(), LINE);
    };
    if app.gallery_bottom(client).is_some() {
        return app.paint_all(dc, client);
    }
    match app.page {
        CONSOLE | COLORS => {
            title(app.scroll);
            console::paint(app, dc, client, section);
        }
        LOOK | MOTION | TINTS | DAY => {
            title(app.scroll);
            look::paint(app, dc, client);
        }
        PICTURE => {
            title(app.scroll);
            let top = HEAD - app.scroll;
            card(dc, &Rect::new(left, top, right, app.grid_bottom(client)));
            write(dc, normal, Rect::new(left + TILE_GAP, top + 10, right - 8, top + 32), MUTED, "Gilt sofort. Ein Rechtsklick auf den Schreibtisch führt auch hierher.", LINE);
            app.paint_some(dc, client);
        }
        SCREEN | RESOLUTION..=ONE | INCHES => {
            title(app.scroll);
            app.display.paint(app, dc, client);
        }
        STORAGE => {
            title(app.scroll);
            app.storage.paint(app, dc, client, section);
        }
        PLACES | PLACE => {
            title(app.scroll);
            app.places.paint(app, dc, client);
        }
        MODELS => {
            title(app.scroll);
            app.models.paint(app, dc, client, section);
        }
        NETWORK => {
            title(app.scroll);
            app.network.paint(app, dc, client, section);
        }
        PROGRAMS | PROGRAM => {
            title(app.scroll);
            app.network.paint(app, dc, client, section);
        }
        ADAPTERS | ADAPTER => {
            title(app.scroll);
            app.adapter.paint(app, dc, client);
        }
        TRAFFIC..=PEERS => {
            title(app.scroll);
            app.traffic.paint(app, dc, client, section);
        }
        CLOCK | ZONES..=DISPLAY => {
            title(app.scroll);
            app.clock.paint(app, dc, client);
        }
        BAR => {
            title(app.scroll);
            app.bar.paint(app, dc, client);
        }
        LOCK => {
            title(app.scroll);
            app.lock.paint(app, dc, client);
        }
        ACCOUNT => {
            title(app.scroll);
            app.account.paint(app, dc, client);
        }
        SIGNIN | PROVE => {
            title(app.scroll);
            app.signin.paint(app, dc, client, section);
        }
        SAFETY => {
            title(app.scroll);
            let rows = app.safety_rows(client);
            card(dc, &rows[0].join(&rows[1]));
            for (row, page, stand) in [(&rows[0], SHIELD, app.shield.stand()), (&rows[1], AGENTS, &app.agents.stand())] {
                look::way(app, dc, row, Action::Page(page), page == SHIELD);
                write(dc, normal, Rect { right: row.right - TILE_GAP - 28, ..*row }, MUTED, stand, LINE | 2);
                label(dc, row, name(page), "", 180);
            }
            let row = app.typing_row(client);
            write(dc, section, Rect { top: row.top - 32, bottom: row.top - 6, ..row }, INK, "Administratorrechte", LINE);
            let (more, accounts::Accounts { typing: on, proving, .. }) = (row.moved(0, RULE), accounts::Accounts::read());
            card(dc, &row.join(&more));
            face::row(app, dc, &more, Action::Page(PROVE), grafik::sign::PIN, "Bestätigen", if proving { "Mit PIN oder Kennwort" } else { "Mit einem Klick" });
            fill(dc, &Rect::new(more.left + TILE_GAP, more.top, more.right - TILE_GAP, more.top + 1), color(HAIRLINE));
            label(dc, &row, "„Ja“ eintippen, wenn der Hersteller unbekannt ist",
                if on { "Schützt davor, aus Versehen auf „Erlauben“ zu klicken" } else { "Aus: Ein Klick auf „Erlauben“ reicht. Die Warnung bleibt." }, 60);
            app.switch(dc, &Rect::sized(row.right - TILE_GAP - 44, row.top + 18, 44, 24), Action::Typing, on);
            clips::paint(app, dc, client, section);
        }
        SHIELD..=FIND => {
            title(app.scroll);
            app.shield.paint(app, dc, client);
        }
        AGENTS | AGENT => {
            title(app.scroll);
            app.agents.paint(app, dc, client);
        }
        NEW_AGENT => app.agents.paint(app, dc, client),
        NEWS => {
            title(app.scroll);
            app.news.paint(app, dc, client, section);
        }
        KEYS | LAYOUT => {
            title(app.scroll);
            app.keyboards.paint(app, dc, client, section);
        }
        KEYMAP => {
            title(app.scroll);
            app.map.paint(app, dc, client, section);
        }
        TEMPLATE => {
            title(app.scroll);
            app.template.paint(app, dc, client, section);
        }
        SOUND => {
            title(app.scroll);
            sound::paint(app, dc, client, section);
        }
        MICROPHONE => {
            title(app.scroll);
            app.hearing.paint(app, dc, client);
        }
        TONES | TONE => {
            title(app.scroll);
            app.tones.paint(app, dc, client, section);
        }
        ENERGY => {
            title(app.scroll);
            energy::paint(app, dc, client, section);
        }
        ACCESS => {
            title(app.scroll);
            access::paint(app, dc, client, section);
        }
        KINDS | BROWSER..=MEDIA => {
            title(app.scroll);
            app.defaults.paint(app, dc, client);
        }
        WEB => {
            title(app.scroll);
            app.web.paint(app, dc, client, section);
        }
        ENDINGS => {
            title(app.scroll);
            write(dc, normal, Rect::sized(left, HEAD - 6 - app.scroll, right - left, 24), MUTED, "Welches Programm eine Datei öffnet. Andere Arten fragen beim ersten Öffnen.", LINE);
            if app.kinds.is_empty() {
                card(dc, &app.kind(0, client));
                write(dc, normal, Rect { left: left + TILE_GAP, ..app.kind(0, client) }, MUTED, "Noch ist nichts zugeordnet.", LINE);
                return;
            }
            card(dc, &Rect { bottom: app.kind(app.kinds.len() - 1, client).bottom, ..app.kind(0, client) });
            let visible = |area: &Rect| area.bottom > 0 && area.top < client.bottom;
            for (i, kind) in app.kinds.iter().enumerate() {
                let area = app.kind(i, client);
                if !visible(&area) {
                    continue;
                }
                if i > 0 {
                    fill(dc, &Rect::new(left + TILE_GAP, area.top, right - TILE_GAP, area.top + 1), color(HAIRLINE));
                }
                let line = Rect::new(left + TILE_GAP, area.top + 10, area.right - TILE_GAP - if kind.own { 256 } else { 128 }, area.top + 31);
                write(dc, normal, line, INK, &String::from_utf16_lossy(&kind.ending), LINE);
                write(dc, normal, Rect { top: area.top + 30, bottom: area.top + 50, ..line }, MUTED, &String::from_utf16_lossy(&kind.program), LINE);
            }
            for (area, action) in app.items(client).into_iter().filter(|item| visible(&item.0)) {
                match action {
                    Action::Program(_) => app.button(dc, &area, action, "Ändern …"),
                    Action::Usual(_) => app.button(dc, &area, action, "Zurücksetzen"),
                    _ => {}
                }
            }
        }
        _ => {
            title(app.scroll);
            app.about.paint(app, dc, client, (large, section));
        }
    }
}
unsafe fn logo(dc: u64, x: i32, y: i32) {
    picture(dc, (x, y), 48, |canvas| grafik::logo(canvas, 0, 0, 48, grafik::washed(INK, tint())));
}
/// Selbst gezeichnetes Quadrat auf einer Karte
unsafe fn picture(dc: u64, place: (i32, i32), size: i32, work: impl FnOnce(&mut Canvas)) {
    picture_on(dc, place, size, SURFACE, work);
}
/// Dasselbe auf einem anderen Grund
unsafe fn picture_on(dc: u64, (x, y): (i32, i32), size: i32, back: u32, work: impl FnOnce(&mut Canvas)) {
    let scale = wallpaper::scale();
    let Some(mut image) = Surface::scaled(size, size, scale, grafik::washed(back, tint())) else { return };
    work(&mut Canvas::new(&mut image));
    let side = image.bounds().right;
    let pixels: Vec<u32> = (0..side).flat_map(|y| image.read(y)).map(|&pixel| pixel | 0xff00_0000).collect();
    NyuDrawPixels(dc, &Rect::sized(x, y, size, size), pixels.as_ptr(), side, side);
}
/// Rechnet die nächste fehlende Vorschau. Eine nach der anderen, damit das Fenster gleich da ist.
unsafe fn next_preview(window: u64) {
    let client = size(window);
    let Some(app) = app(window) else { return };
    if app.grounds.get_mut().prepare() {
        repaint(window);
    }
    if app.page == LOCK && app.lock.prepare(&client) {
        repaint(window);
    }
    let Some((at, (width, height))) = app.missing(&client).filter(|_| !app.drawing) else { return };
    let choice = &app.tiles[at].choice;
    if grafik::RINGS.iter().any(|ring| ring.key == choice.key) {
        let pixels = wallpaper::picture(&choice.key, width, height).unwrap_or_default();
        set_preview(window, at, (width, height), pixels);
    } else {
        app.drawing = wallpaper::ask_small(window, &choice.key, choice.stamp, (width, height));
    }
}
/// Zeigt eine fertige Vorschau und kümmert sich um die nächste.
unsafe fn set_preview(window: u64, at: usize, (width, height): (i32, i32), mut pixels: Vec<u32>) {
    let scale = wallpaper::scale();
    for (i, pixel) in pixels.iter_mut().enumerate() {
        *pixel = *pixel & 0xff_ffff | corner(i as i32 % width, i as i32 / width, width, height, scale.size(CONTROL_RADIUS)) << 24;
    }
    if let Some(tile) = app(window).and_then(|app| app.tiles.get_mut(at)) {
        tile.preview = Some((width, height, pixels));
    }
    repaint(window);
    PostMessageW(window, NEXT, 0, 0);
}
/// Sieht nach, welche Bilder es gerade gibt. Vorschauen bleiben, solange sich an der Datei nichts geändert hat. Was sich nicht lesen
/// ließ, bekommt noch eine Chance: Vielleicht wurde es da gerade erst geschrieben.
unsafe fn reread(window: u64) {
    let Some(app) = app(window) else { return };
    let mut old = core::mem::take(&mut app.tiles);
    let focus = if let Action::Tile(at) = app.focus { old.get(at).map(|tile| tile.choice.key.clone()) } else { None };
    app.tiles = wallpaper::all(&[&app.chosen, app.lock.picture().unwrap_or("")]).into_iter().map(|choice| {
        let same = old.iter_mut().find(|tile| tile.choice.key == choice.key && tile.choice.stamp == choice.stamp);
        Tile { preview: same.and_then(|tile| tile.preview.take()).filter(|preview| !preview.2.is_empty()), choice }
    }).collect();
    app.hot = None;
    if app.tiles.iter().all(|tile| !app.gallery.is_renamed(&tile.choice.key)) {
        gallery::stop(window);
    }
    let Some(app) = self::app(window) else { return };
    if let Some(key) = focus {
        app.focus = app.tiles.iter().position(|tile| tile.choice.key == key).map_or(app.home(), Action::Tile);
    }
    scroll(window, 0);
    repaint(window);
    PostMessageW(window, NEXT, 0, 0);
}
/// Deckung an runden Ecken
fn corner(x: i32, y: i32, width: i32, height: i32, radius: i32) -> u32 {
    let beyond = |at: i32, whole: i32| (2 * radius - (2 * at + 1)).max(2 * at + 1 - 2 * (whole - radius)).max(0);
    let (across, down) = (beyond(x, width), beyond(y, height));
    if across == 0 || down == 0 {
        return 255;
    }
    // In halben Punkten, mit acht Bits dahinter
    let far = i64::from((across * across + down * down) * 256 * 256).isqrt();
    (128 + (i64::from(2 * radius * 256) - far) / 2).clamp(0, 255) as u32
}

unsafe fn choose(window: u64, key: &str) {
    if let Err(message) = wallpaper::choose(key) {
        MessageBoxW(window, wide(message).as_ptr(), wide(NAME).as_ptr(), 0x30);
    }
    if let Some(app) = app(window) {
        app.chosen = wallpaper::chosen();
        app.grounds.get_mut().forget();
        reread(window);
    }
    if wallpaper::is_from_picture() {
        relook(window);
    }
}
unsafe fn recolor(window: u64, color: u32, on: bool) {
    if let Err(message) = wallpaper::set_tint(color, on) {
        MessageBoxW(window, wide(message).as_ptr(), wide(NAME).as_ptr(), 0x30);
    }
    relook(window);
}
/// Wer selbst eine Farbe wählt, will keine aus dem Bild mehr.
unsafe fn own_color(window: u64, color: u32) {
    let _ = wallpaper::from_picture(false);
    recolor(window, color, true);
}
unsafe fn relook(window: u64) {
    let look = wallpaper::screen();
    gui::use_shade(look[26]);
    TINT.store(look[19], Relaxed);
    repaint(window);
}
/// Lässt eine Bilddatei auswählen.
unsafe fn pick(window: u64) -> Option<String> {
    pick_as(window, "Hintergrund hinzufügen")
}
unsafe fn pick_as(window: u64, caption: &str) -> Option<String> {
    let mut folder = vec![0u16; 300];
    // Aus „Wallpaper“ selbst gibt es nichts zu holen.
    let pictures = wide(&places::pictures());
    if GetFileAttributesW(pictures.as_ptr()) != u32::MAX {
        folder = pictures;
    } else {
        GetEnvironmentVariableW(wide("USERPROFILE").as_ptr(), folder.as_mut_ptr(), 300);
    }
    open_file(window, caption, "Bilder (*.png, *.jpg)\0*.png;*.jpg;*.jpeg;*.jfif;*.jpe\0", &folder)
}
unsafe fn open_file(window: u64, caption: &str, filter: &str, folder: &[u16]) -> Option<String> {
    let (mut file, filter, caption) = ([0u16; 1024], wide(filter), wide(caption));
    // OFN_FILEMUSTEXIST, OFN_PATHMUSTEXIST, OFN_HIDEREADONLY
    let mut request = Request::new(window, &filter, &mut file, folder, &caption, 0x1804);
    (GetOpenFileNameW(&mut request) != 0).then(|| String::from_utf16_lossy(slice(file.as_ptr())))
}
/// Nach einer Änderung am Sperrbild: neu zeichnen und sagen, was nicht ging
unsafe fn tell(window: u64, result: Result<(), String>) {
    if let Some(app) = app(window) {
        app.lock.prepare(&size(window));
        if !app.items(&size(window)).iter().any(|item| item.1 == app.focus) {
            app.focus = app.home();
        }
    }
    scroll(window, 0);
    repaint(window);
    PostMessageW(window, NEXT, 0, 0);
    if let Some(message) = result.err().filter(|message| !message.is_empty()) {
        MessageBoxW(window, wide(&message).as_ptr(), wide(NAME).as_ptr(), 0x30);
    }
}
unsafe fn act(window: u64, action: Action) {
    let Some(app) = app(window) else { return };
    app.focus = action;
    match action {
        Action::Back if app.page >= SUB || !app.steps.is_empty() => {
            let from = app.page;
            let step = app.last_step();
            act(window, Action::Show(step.as_ref().map_or_else(|| app.parent(), |step| step.page)));
            if let Some(app) = self::app(window) {
                if let Some(step) = &step {
                    if step.page == SCALE {
                        app.display.show(step.screen);
                    }
                    if step.list && side(&size(window)) == 0 {
                        (app.list, app.focus) = (true, Action::Page(owner(from)));
                        app.arrange(window, &size(window));
                        return repaint(window);
                    }
                    scroll(window, step.scroll);
                }
            }
            if let Some(app) = self::app(window) {
                app.focus = match from {
                    PROGRAM if is_traffic(app.page) => app.traffic.opened(app.page, app.network.chosen()),
                    PROGRAM => app.network.opened(app.page),
                    ONE => Action::Display(app.display.opened()),
                    PLACE => Action::Place(app.places.opened()),
                    TONE => app.tones.opened(),
                    ITEM | FIND => app.shield.opened(from),
                    AGENT => app.agents.opened(),
                    from => Action::Page(from),
                };
                if !app.items(&size(window)).iter().any(|item| item.1 == app.focus) {
                    app.focus = app.home();
                }
            }
        }
        Action::Back => {
            (app.list, app.scroll, app.focus) = (true, 0, Action::Page(app.page));
            app.arrange(window, &size(window));
            repaint(window);
        }
        Action::Found(topic) => {
            let page = search::TOPICS[topic].2;
            SetWindowTextW(app.search, wide("").as_ptr()); // meldet sich und leert die Treffer
            act(window, Action::Page(page));
            let topic = search::TOPICS[topic].0;
            if topic == "Eigenes Bild" {
                return act(window, Action::Gallery(gallery::Do::All));
            }
            let client = size(window);
            let Some(app) = self::app(window) else { return };
            let down = match topic {
                "Kalender" => app.clock.places(CLOCK, &client, 0)[1].top - 30 - HEAD,
                "Fest, Milchglas oder Glas" | "Weniger Bewegung" | "Verlauf aufzeichnen" => app.most(&client),
                _ => 0,
            };
            scroll(window, down);
        }
        Action::Page(page) | Action::Show(page) => {
            if action == Action::Page(page) {
                app.remember(&size(window), page);
            }
            // Wer woanders hingeht, hat die neue Auflösung nicht bestätigt.
            let undone = app.display.answer(window, false);
            if matches!(page, SCREEN | RESOLUTION..=ONE | INCHES) {
                app.display.refresh();
                if page == SCREEN {
                    app.display.first();
                }
                app.display.enter(app.page, page);
                if !app.display.has(page) {
                    return act(window, Action::Show(SCREEN));
                }
            }
            if app.page == KEYMAP && page != KEYMAP {
                keymap::listen(window, 0);
            }
            app.of_sun = page == ZONES && (app.page == DAY || app.of_sun);
            (app.page, app.scroll, app.list, app.hot, app.play) = (page, 0, false, None, None);
            app.focus = app.home();
            gallery::stop(window);
            app.clock.leave();
            app.defaults.leave();
            app.agents.leave();
            app.tones.leave();
            if page == MICROPHONE {
                app.hearing.open();
                app.network.look_at(window, &app.hearing.paths());
                SetTimer(window, REFRESH, 1000, 0);
            } else if matches!(page, TONES | TONE) {
                app.tones.open();
                SetTimer(window, REFRESH, 100, 0);
            } else if matches!(page, ADAPTERS | ADAPTER) {
                app.adapter.open();
                SetTimer(window, REFRESH, 500, 0);
            } else if matches!(page, KEYS | LAYOUT) {
                app.keyboards.open(page);
                SetTimer(window, REFRESH, 1000, 0);
            } else if page == TEMPLATE {
                app.template.open();
                SetTimer(window, REFRESH, 1000, 0);
            } else if page == KEYMAP {
                app.map.open();
                keymap::listen(window, 1);
                SetTimer(window, REFRESH, 1000, 0);
            } else if is_network(page) {
                app.network.open(window);
                app.traffic.open(page);
                traffic::refresh(window);
                let Some(app) = self::app(window) else { return };
                if matches!(page, PROGRAM | PEERS) && !app.has_program() {
                    return act(window, Action::Show(NETWORK));
                }
                SetTimer(window, REFRESH, 1000, 0);
            } else if matches!(page, CLOCK | ZONES..=DISPLAY) {
                app.clock.refresh();
                SetTimer(window, REFRESH, 250, 0);
            } else if page == DAY {
                SetTimer(window, REFRESH, 2000, 0);
            } else if page == LOCK {
                app.lock.open();
                reread(window);
                SetTimer(window, REFRESH, 1000, 0);
                PostMessageW(window, NEXT, 0, 0);
            } else if page == ACCOUNT {
                app.account.refresh();
                SetTimer(window, REFRESH, 1000, 0);
            } else if matches!(page, SIGNIN | PROVE) {
                app.signin.refresh();
                SetTimer(window, REFRESH, 1000, 0);
            } else if page == SAFETY || shield::is_page(page) {
                app.shield.refresh();
                app.agents.refresh();
                if !app.shield.has(page) {
                    return act(window, Action::Show(SHIELD));
                }
                app.network.look_at(window, app.shield.programs());
                SetTimer(window, REFRESH, 1000, 0);
            } else if agents::is_page(page) {
                app.agents.refresh();
                if !app.agents.has(page) {
                    return act(window, Action::Show(AGENTS));
                }
                app.network.look_at(window, &app.agents.paths());
                app.shield.load_icon("\\");
                SetTimer(window, REFRESH, 1000, 0);
            } else if page == NEWS {
                app.news.refresh();
                SetTimer(window, REFRESH, 1000, 0);
            } else if page == STORAGE {
                app.storage.open(window);
                SetTimer(window, REFRESH, 250, 0);
            } else {
                KillTimer(window, REFRESH);
                if matches!(page, PLACES | PLACE) {
                    app.places.open(window, page);
                }
                if page == MODELS {
                    app.models.open();
                }
                if page == PICTURE {
                    app.gallery.enter(app.chosen.clone());
                    reread(window);
                }
                if page == ABOUT {
                    app.about.refresh();
                    app.naming.open();
                }
                if matches!(page, KINDS | BROWSER..=MEDIA) {
                    app.defaults.refresh(page);
                }
                if page == WEB {
                    app.web.open();
                }
                if page == ENDINGS {
                    app.kinds = assoc::kinds();
                }
            }
            app.arrange(window, &size(window));
            if page == INCHES {
                app.display.start_typing();
            } else if app.display.is_field(GetFocus()) {
                SetFocus(window); // Sonst blinkt der Strich des versteckten Felds weiter.
            }
            repaint(window);
            complain(window, undone);
        }
        Action::Tile(i) => {
            let Some(key) = app.tiles.get(i).map(|tile| tile.choice.key.clone()) else { return };
            if app.gallery.evening && app.page == PICTURE {
                complain(window, wallpaper::choose_evening(Some(&key)));
                return repaint(window);
            }
            choose(window, &key);
        }
        Action::Gallery(what) => gallery::act(window, what),
        Action::Lock(what) => {
            let result = app.lock.act(what);
            tell(window, result);
        }
        Action::Account(what) => {
            app.account.act(window, what);
            let Some(app) = self::app(window) else { return };
            app.account.refresh();
            settle_account(window);
        }
        Action::SignIn(what) => signin::act(window, what),
        Action::Shade(what) => {
            complain(window, shade::act(what));
            repaint(window);
        }
        Action::Drops => {
            complain(window, access::switch(access::DROPS));
            repaint(window);
        }
        Action::Snap => {
            complain(window, access::switch(access::SNAP));
            repaint(window);
        }
        Action::Grab => {
            complain(window, access::switch(access::GRAB));
            repaint(window);
        }
        Action::Mouse(which) => {
            complain(window, access::switch_mouse(which));
            repaint(window);
        }
        Action::Bar(taskbar::Do::Format) => act(window, Action::Page(DISPLAY)),
        Action::Bar(what) => {
            let what = match what {
                taskbar::Do::Week => {
                    let field = app.items(&size(window)).into_iter().find(|item| item.1 == action).map(|item| item.0);
                    let Some(what) = field.and_then(|field| taskbar::ask_week(window, &field)) else { return };
                    what
                }
                what => what,
            };
            complain(window, taskbar::act(what));
            scroll(window, 0); // Fürs Dock ist die Seite länger.
            repaint(window);
        }
        Action::Console(what) => {
            let Some(field) = app.items(&size(window)).into_iter().find(|item| item.1 == action).map(|item| item.0) else { return };
            complain(window, console::act(window, &field, what));
            scroll(window, 0); // Die Vorschau wächst mit der Schrift.
            repaint(window);
        }
        Action::Tone(what) => tones::act(window, what),
        Action::Hearing(what) => hearing::act(window, what),
        Action::Voice => complain(window, if voice::open() { Ok(()) } else { Err("Das Fenster ließ sich nicht öffnen.") }),
        Action::Sound(what) => {
            complain(window, sound::act(what));
            scroll(window, 0); // Mit Kanälen ist die Seite länger.
            repaint(window);
        }
        Action::Energy(what) => {
            let Some(field) = app.items(&size(window)).into_iter().find(|item| item.1 == action).map(|item| item.0) else { return };
            complain(window, energy::act(window, &field, what));
            repaint(window);
        }
        Action::News(what) => {
            if let Err(message) = app.news.act(what) {
                MessageBoxW(window, wide(message).as_ptr(), wide(NAME).as_ptr(), 0x30);
            }
            scroll(window, 0);
            repaint(window);
        }
        Action::Adapter(what) => adapter::act(window, what),
        Action::Naming(what) => naming::act(window, what),
        Action::Keys(what) => keys::act(window, what),
        Action::Map(what) => keymap::act(window, what),
        Action::Template(what) => template::act(window, what),
        Action::Shield(what) => shield::act(window, what),
        Action::Agent(what) => agents::act(window, what),
        Action::Clips(what) => {
            if let Err(message) = clips::act(what) {
                MessageBoxW(window, wide(message).as_ptr(), wide(NAME).as_ptr(), 0x30);
            }
            repaint(window);
        }
        Action::About(what) => {
            if let Err(message) = app.about.act(window, what) {
                MessageBoxW(window, wide(message).as_ptr(), wide(NAME).as_ptr(), 0x30);
            }
            repaint(window);
        }
        Action::Display(what) => display::act(window, what),
        Action::Storage(what) => {
            storage::act(window, what);
        }
        Action::Place(what) => places::act(window, what),
        Action::Model(what) => models::act(window, what),
        Action::Typing => {
            let on = accounts::Accounts::read().typing;
            if let Some(message) = accounts::change(nt::account::ACCOUNT_TYPING, u32::from(!on), "").err().filter(|message| !message.is_empty()) {
                MessageBoxW(window, wide(&message).as_ptr(), wide(NAME).as_ptr(), 0x30);
            }
            repaint(window);
        }
        Action::Size(up) => {
            if let Err(message) = wallpaper::resize(up) {
                MessageBoxW(window, wide(message).as_ptr(), wide(NAME).as_ptr(), 0x30);
            }
            let Some(app) = self::app(window) else { return };
            // Am Ende der Stufen fehlt der Knopf.
            if !app.items(&size(window)).iter().any(|item| item.1 == app.focus) {
                app.focus = Action::Size(!up);
            }
            repaint(window);
        }
        Action::Tint(on) => {
            recolor(window, wallpaper::tint().0, on);
            scroll(window, 0);
        }
        Action::Color(i) => own_color(window, wallpaper::SWATCHES[i]),
        Action::PictureColor => {
            if let Err(message) = wallpaper::from_picture(!wallpaper::is_from_picture()) {
                MessageBoxW(window, wide(message).as_ptr(), wide(NAME).as_ptr(), 0x30);
            }
            relook(window);
        }
        Action::OwnColor => {
            if let Some(color) = pick_color(window, wallpaper::tint().0) {
                own_color(window, color);
            }
        }
        Action::Network(what) => network::act(window, what),
        Action::Traffic(what) => traffic::act(window, what),
        Action::Default(what) => defaults::act(window, what),
        Action::Web(what) => {
            let result = app.web.act(what);
            scroll(window, 0); // Mit eigener Adresse ist die Seite länger.
            repaint(window);
            complain(window, result);
        }
        Action::Program(i) | Action::Usual(i) => {
            let Some(kind) = app.kinds.get(i) else { return };
            if let Err(message) = kinds::change(window, &kind.ending, action == Action::Usual(i)) {
                MessageBoxW(window, wide(message).as_ptr(), wide(NAME).as_ptr(), 0x30);
            }
            // Während der Dialog offen war, kann sich alles geändert haben.
            let Some(app) = self::app(window) else { return };
            app.kinds = assoc::kinds();
            if !app.items(&size(window)).iter().any(|item| item.1 == app.focus) {
                app.focus = app.home();
            }
            scroll(window, 0);
            repaint(window);
        }
        _ => {
            app.clock.act(window, action);
            app.hot = None;
            scroll(window, 0);
            app.arrange(window, &size(window));
            if action == Action::ChangeZone {
                app.clock.focus_town();
            }
            if matches!(action, Action::Town(_)) {
                app.focus = Action::ChangeZone;
            }
            repaint(window);
        }
    }
}
/// Auf der Seite „Konto“ hat sich etwas geändert: Was gewählt war, gibt es vielleicht nicht mehr.
unsafe fn settle_account(window: u64) {
    let Some(app) = app(window) else { return };
    if !app.items(&size(window)).iter().any(|item| item.1 == app.focus) {
        app.focus = if app.account.is_cropping() { Action::Account(account::Do::View) } else { Action::Page(ACCOUNT) };
    }
    scroll(window, 0);
    repaint(window);
}
unsafe fn complain(window: u64, result: Result<(), &str>) {
    if let Err(message) = result {
        MessageBoxW(window, wide(message).as_ptr(), wide(NAME).as_ptr(), 0x30);
    }
}
unsafe fn scroll(window: u64, by: i32) {
    let client = size(window);
    let Some(app) = app(window) else { return };
    let new = (app.scroll + by).clamp(0, app.most(&client));
    if new != app.scroll {
        app.scroll = new;
        repaint(window);
        if matches!(app.page, PICTURE | LOCK) {
            PostMessageW(window, NEXT, 0, 0);
        }
    }
    app.arrange(window, &client);
}
unsafe fn key(window: u64, code: u32) {
    let client = size(window);
    let Some(app) = app(window) else { return };
    // Im schmalen Fenster steht das Suchfeld bei der Liste.
    let find = pressed(nt::shortcut::IN_SETTINGS, code) == Some(nt::shortcut::Act::SettingsFind);
    if find && app.gallery_bottom(&client).is_some() {
        return app.gallery.search();
    }
    if find && !ALONE.load(Relaxed) {
        app.list = true;
        app.arrange(window, &client);
        repaint(window);
        SetFocus(app.search);
        return;
    }
    let items: Vec<_> = app.items(&client).into_iter().filter(|item| !matches!(item.1, Action::Account(account::Do::Portrait) | Action::Gallery(gallery::Do::Rename(_)) | Action::Display(display::Do::Screen(_)))).collect();
    if items.is_empty() {
        return;
    }
    if let (Action::Bar(what), true) = (app.focus, app.keys) {
        if let Some(result) = app.bar.slide_key(&size(window), app.scroll, what, code) {
            SetTimer(window, SLIDE, 15, 0);
            complain(window, result);
            return repaint(window);
        }
    }
    if let (Action::Shade(what), true) = (app.focus, app.keys) {
        if let Some(result) = shade::slide_key(what, code) {
            complain(window, result);
            return repaint(window);
        }
    }
    if let (Action::Tone(tones::Do::Loud), true) = (app.focus, app.keys) {
        if let Some(result) = app.tones.slide_key(&size(window), app.scroll, code) {
            SetTimer(window, SLIDE, 15, 0);
            complain(window, result);
            return repaint(window);
        }
    }
    if let (Action::Display(display::Do::Measure), true) = (app.focus, app.keys) {
        if app.display.slide_key(code) {
            return repaint(window);
        }
    }
    if app.page == ACCOUNT {
        let what = if let (Action::Account(what), true) = (app.focus, app.keys) { Some(what) } else { None };
        if app.account.key(what, code) {
            return settle_account(window);
        }
    }
    let find = |wanted: Action| items.iter().position(|item| item.1 == wanted);
    let at = find(app.focus).or_else(|| find(Action::Back)).unwrap_or(0) as i32;
    let on_tile = matches!(app.focus, Action::Tile(_));
    // Um so viele weiter liegt das Bild darüber oder darunter.
    let row = |down: bool| {
        let next = if let (Action::Tile(i), true) = (app.focus, app.keys) { app.beside(&client, i, down) } else { None };
        next.and_then(|next| items.iter().position(|item| item.1 == Action::Tile(next))).map_or(if down { 1 } else { -1 }, |next| next as i32 - at)
    };
    let by = match code {
        0x09 => if GetKeyState(0x10) < 0 { -1 } else { 1 },
        0x25 | 0x27 if on_tile => code as i32 - 0x26,
        0x26 => row(false),
        0x28 => row(true),
        // F2
        0x1b if app.display.is_trying() => return act(window, Action::Display(display::Do::Undo)),
        0x71 => {
            if let Action::Tile(i) = app.focus {
                gallery::act(window, gallery::Do::Rename(i));
            }
            return;
        }
        0x0d | 0x20 => {
            let action = app.focus;
            return act(window, action);
        }
        _ => return,
    };
    let count = items.len() as i32;
    let next = if app.keys { if code == 9 { (at + by).rem_euclid(count) } else { (at + by).clamp(0, count - 1) } } else { at };
    (app.keys, app.focus) = (true, items[next as usize].1);
    let area = items[next as usize].0;
    if !matches!(app.focus, Action::Page(..SUB) | Action::Found(_)) {
        let by = if area.top < HEAD { area.top - HEAD } else { (area.bottom + 40 - client.bottom).max(0) };
        scroll(window, by);
    }
    watch(window, None);
    repaint(window);
}
/// Lässt vorführen, was die Auswahl unter dem Zeiger tut, sonst die mit dem Fokus der Tastatur. Der Zeitgeber läuft nur so lange.
unsafe fn watch(window: u64, over: Option<Action>) {
    let Some(app) = app(window) else { return };
    let wanted = over.or(app.keys.then_some(app.focus)).filter(|&action| look::show_of(action).is_some());
    if wanted == app.play.map(|play| play.0) {
        return;
    }
    app.play = wanted.map(|action| (action, GetTickCount64()));
    if wanted.is_some() {
        SetTimer(window, PLAY, 15, 0);
    }
    repaint(window);
}
/// Nächstes Bild der bewegten Vorschau
unsafe fn play(app: &App, window: u64) {
    let still = app.play.and_then(|(action, _)| Some((action, look::show_of(action)?, app.playing(action)?)));
    if let Some((action, _, _)) = still {
        let dc = GetDC(window);
        SetBkMode(dc, 1);
        look::frame(app, dc, &size(window), action);
        ReleaseDC(window, dc);
    }
    // Danach steht es still, auch wenn der Zeiger bleibt.
    if still.is_none_or(|(_, show, gone)| gone > show.long()) {
        KillTimer(window, PLAY);
    }
}

/// Tasten in einem Eingabefeld, die dem Fenster gehören
unsafe fn field_key(window: u64, field: u64, code: u64) -> bool {
    let Some(app) = app(window) else { return false };
    let searching = field == app.search;
    let first = app.found.as_ref().and_then(|found| found.first()).map(|&topic| Action::Found(topic));
    match code {
        0x0d if searching => {
            if let Some(action) = first {
                SetFocus(window);
                act(window, action);
            }
        }
        0x1b if searching => {
            SetWindowTextW(field, wide("").as_ptr());
            SetFocus(window);
        }
        0x09 | 0x28 if searching => {
            (app.keys, app.focus) = (true, first.unwrap_or(Action::Page(app.page)));
            SetFocus(window);
            repaint(window);
        }
        0x0d if app.gallery.is_field(field) => gallery::finish(window, true),
        0x1b if app.gallery.is_field(field) => gallery::stop(window),
        0x1b if app.gallery.is_find(field) => {
            SetWindowTextW(field, wide("").as_ptr());
            SetFocus(window);
        }
        0x09 | 0x0d | 0x28 if app.gallery.is_find(field) => {
            let first = app.items(&size(window)).into_iter().map(|item| item.1).find(|action| matches!(action, Action::Tile(_)));
            (app.keys, app.focus) = (true, first.unwrap_or(Action::Gallery(gallery::Do::Leave)));
            SetFocus(window);
            repaint(window);
        }
        0x1b if app.keyboards.is_find(field) => {
            SetWindowTextW(field, wide("").as_ptr());
            SetFocus(window);
        }
        0x09 | 0x0d | 0x28 if app.keyboards.is_find(field) => keys::leave_find(window, code == 0x0d),
        0x0d if app.tones.is_name(field) => act(window, Action::Tone(tones::Do::Save)),
        0x1b if app.tones.is_name(field) => act(window, Action::Tone(tones::Do::SaveAs)),
        0x1b if app.tones.is_find(field) => {
            SetWindowTextW(field, wide("").as_ptr());
            SetFocus(window);
        }
        0x1b if field == app.map.find => {
            SetWindowTextW(field, wide("").as_ptr());
            SetFocus(window);
        }
        0x1b if app.traffic.is_field(field) => {
            SetWindowTextW(field, wide("").as_ptr());
            SetFocus(window);
        }
        0x0d if app.display.is_field(field) => act(window, Action::Display(display::Do::Take)),
        0x0d if app.agents.is_field(field) => act(window, Action::Agent(agents::Do::Take)),
        0x1b if app.agents.is_field(field) => act(window, Action::Agent(agents::Do::Leave)),
        0x0d if app.adapter.is_field(field) => act(window, Action::Adapter(adapter::Do::Take)),
        0x09 if app.adapter.is_field(field) => drop(SetFocus(app.adapter.beside(field, GetKeyState(0x10) < 0).unwrap_or(window))),
        0x0d if app.models.is_field(field) => act(window, Action::Model(models::Do::Take)),
        0x0d if app.naming.is_field(field) => act(window, Action::Naming(naming::Do::Take)),
        0x0d if app.web.is_field(field) => act(window, Action::Web(web::Do::Take)),
        0x0d if app.clock.is_town(field) => {
            if let Some(action) = app.clock.first_hit() {
                SetFocus(window);
                act(window, action);
            }
        }
        0x1b if app.clock.is_town(field) => {
            SetFocus(window);
            act(window, Action::ChangeZone);
        }
        0x28 if app.clock.is_town(field) => {
            if let Some(action) = app.clock.first_hit() {
                (app.keys, app.focus) = (true, action);
                SetFocus(window);
                repaint(window);
            }
        }
        0x09 => drop(SetFocus(window)),
        _ => return false,
    }
    true
}
unsafe extern "system" fn proc(window: u64, message: u32, first: u64, second: i64) -> i64 {
    match message {
        0x1 => {
            // WS_CHILD, WS_CLIPSIBLINGS, WS_TABSTOP, ES_AUTOHSCROLL
            let search = CreateWindowExW(0, wide("EDIT").as_ptr(), null(), 0x5401_0080, 0, 0, 10, 10, window, SEARCH, 0, 0);
            SendMessageW(search, 0x30, GetStockObject(17), 0);
            SendMessageW(search, 0xc5, 60, 0);
            SendMessageW(search, 0x1501, 1, wide("Suchen").as_ptr() as i64);
            let new = App { page: 0, steps: Vec::new(), of_sun: false, shade: Default::default(), list: true, search, found: None, tiles: Vec::new(), drawing: false, gallery: gallery::Gallery::new(window), chosen: wallpaper::chosen(), network: network::Page::default(), hearing: Default::default(), adapter: adapter::Page::new(window), naming: naming::Page::new(window), keyboards: keys::Page::new(window), map: keymap::Page::new(window), template: template::Page::new(), traffic: traffic::Page::new(window), kinds: Vec::new(), defaults: defaults::Page::default(), web: web::Page::new(window), clock: clock::Page::new(window), bar: taskbar::Page::default(), tones: tones::Page::new(window), lock: lock::Page::new(), account: account::Page::default(), signin: signin::Page::default(), about: about::Page::default(), storage: storage::Page::new(), news: news::Page::default(), shield: shield::Page::default(), agents: agents::Page::new(window), places: places::Page::new(), models: models::Page::new(window), display: display::Page::new(window), asking: false, scroll: 0, hot: None, focus: Action::Page(0), keys: false,
                fonts: [font(22, 600), font(15, 600)], thin: font(22, 400), small: font(13, 400), letters: [font(12, 600), font(14, 600)], grounds: Default::default(), play: None };
            SetWindowLongPtrW(window, -21, Box::into_raw(Box::new(new)) as i64);
            reread(window);
        }
        0x2 => PostQuitMessage(0),
        // WM_CLOSE: Mitten im Umzug wird erst aufgeräumt.
        0x10 if !places::may_close(window) => {}
        // WM_ACTIVATE: Inzwischen kann jemand Bilder in seinen Ordner gelegt haben.
        0x6 => {
            if first & 0xffff != 0 && app(window).is_some_and(|app| matches!(app.page, PICTURE | LOCK)) {
                // Oder der Editor war offen.
                if let Some(app) = app(window) {
                    app.chosen = wallpaper::chosen();
                    app.lock.open();
                    app.grounds.get_mut().forget();
                }
                reread(window);
            }
            // In der Konsole ändert auch das Mausrad die Größe.
            if app(window).is_some_and(|app| matches!(app.page, LOOK | CONSOLE | COLORS)) {
                repaint(window);
            }
            // Oder im anderen Fenster wurde etwas umgelegt.
            if let Some(app) = app(window).filter(|app| app.page == KEYMAP) {
                app.map.held(0);
                if first & 0xffff != 0 {
                    app.map.refresh();
                    keymap::listen(window, 1);
                }
                keymap::settle(window);
            }
            // Oder ein Programm wurde installiert.
            if let Some(app) = app(window).filter(|app| first & 0xffff != 0 && matches!(app.page, KINDS | BROWSER..=MEDIA)) {
                app.defaults.refresh(app.page);
                defaults::settle(window);
            }
            return DefWindowProcW(window, message, first, second);
        }
        wallpaper::READY => {
            let small = Box::from_raw(second as *mut wallpaper::Small);
            let Some(app) = app(window) else { return 0 };
            app.drawing = false;
            // Wurde die Datei inzwischen ersetzt, gehört das Ergebnis zu einer alten Fassung.
            match app.tiles.iter().position(|tile| tile.choice.key == small.key && tile.choice.stamp == small.stamp) {
                Some(at) => set_preview(window, at, small.size, small.pixels),
                None => drop(PostMessageW(window, NEXT, 0, 0)),
            }
        }
        0x5 => {
            scroll(window, 0);
            repaint(window);
            PostMessageW(window, NEXT, 0, 0);
        }
        // WM_MOVE: Mit der Karte lässt sich nur dort messen, wo das Fenster liegt.
        0x3 if app(window).is_some_and(|app| app.page == INCHES) => repaint(window),
        // WM_SETTINGCHANGE: Die Taskleiste lässt sich auch am Schreibtisch umstellen.
        0x1a => repaint(window),
        // WM_DISPLAYCHANGE: Die Vorschauen brauchen andere Punkte.
        0x7e => {
            if let Some(app) = app(window) {
                app.grounds.get_mut().forget();
                if matches!(app.page, SCREEN | RESOLUTION..=ONE | INCHES) {
                    display::settle(window);
                }
            }
            repaint(window);
            PostMessageW(window, NEXT, 0, 0);
        }
        0xf => paint(window),
        0x14 => return 1,
        // WM_COMMAND: im Suchfeld steht etwas anderes.
        0x111 if first == 0x300 << 16 | SEARCH => {
            let Some(app) = app(window) else { return 0 };
            app.found = search::find(&String::from_utf16_lossy(&window_text(app.search)));
            repaint(window);
        }
        0x111 if first == 0x300 << 16 | display::FIELD => display::typed(window),
        0x111 if first == 0x300 << 16 | traffic::FIND => traffic::filter(window),
        0x111 if first == 0x300 << 16 | keymap::FIND => keymap::settle(window),
        0x111 if first == 0x300 << 16 | tones::FIND => tones::settle(window),
        0x111 if first == 0x300 << 16 | keys::FIND => keys::found(window),
        0x111 if first == 0x300 << 16 | gallery::FIND => gallery::found(window),
        // EN_SETFOCUS, EN_KILLFOCUS
        0x111 if matches!(first, FOUND | LEFT) => repaint(window),
        0x111 if first == 0x300 << 16 | models::FIELD => repaint(window),
        0x111 if first == 0x300 << 16 | naming::FIELD => repaint(window),
        0x111 if first == 0x300 << 16 | gallery::RENAME => gallery::typed(window),
        // EN_KILLFOCUS: Wie im Dateimanager gilt der Name, sobald der Benutzer woanders hinklickt.
        0x111 if first == 0x200 << 16 | gallery::RENAME => gallery::finish(window, false),
        gallery::ADDED => gallery::added(window, first as u32),
        // WM_DROPFILES
        0x233 => gallery::dropped(window, first),
        // WM_SYSKEYDOWN: Alt+Links verlässt die Unteransicht.
        0x104 if first == 0x25 && app(window).is_some_and(|app| app.gallery_bottom(&size(window)).is_some()) => act(window, Action::Gallery(gallery::Do::Leave)),
        0x104 if first == 0x25 && app(window).is_some_and(|app| app.items(&size(window)).iter().any(|item| item.1 == Action::Back)) => act(window, Action::Back),
        // Dasselbe bei der Zeitzone
        0x111 if first == 0x300 << 16 | clock::FIELD => {
            let Some(app) = app(window) else { return 0 };
            app.clock.find();
            app.hot = None;
            scroll(window, 0);
            repaint(window);
        }
        // WM_COPYDATA von einem zweiten Start
        0x4a => {
            let [kind, length, data] = (second as *const [u64; 3]).read();
            if kind != SHOW_PAGE || length != 4 {
                return 0;
            }
            let page = (data as *const u32).read_unaligned() as usize;
            if page < PAGES.len() || (SUB..SUB + SUBS.len()).contains(&page) {
                act(window, Action::Page(page));
            }
            return 1;
        }
        // WM_GETMINMAXINFO: noch schmaler passen Text und Knöpfe nicht nebeneinander.
        0x24 => {
            let limits = second as *mut [i32; 10];
            ((*limits)[6], (*limits)[7]) = (420, 380);
        }
        NEXT => next_preview(window),
        tones::FRESH => {
            if let Some(app) = app(window).filter(|app| matches!(app.page, TONES | TONE)) {
                app.tones.open();
            }
            tones::settle(window);
        }
        nt::shortcut::WM_SHORTCUT => if let Some(app) = app(window).filter(|app| app.page == KEYMAP) {
            app.map.held((first >> 8) as u8);
            keymap::settle(window);
        },
        face::LOADED => {
            let loaded = Box::from_raw(second as *mut face::Loaded);
            let result = app(window).map_or(Ok(()), |app| app.account.loaded(*loaded));
            settle_account(window);
            if let Some(message) = result.err().filter(|message| !message.is_empty()) {
                complain(window, Err(&message));
            }
        }
        disk::COUNTED => {
            if let Some(app) = app(window) {
                app.storage.counted(first);
            }
            scroll(window, 0);
            repaint(window);
        }
        places::MOVED => places::moved(window, first != 0, second),
        places::SIZED => {
            if app(window).is_some_and(|app| matches!(app.page, PLACES | PLACE)) {
                scroll(window, 0);
                repaint(window);
            }
        }
        defaults::HEARD => {
            let result = app(window).map_or(Ok(()), |app| app.defaults.heard(app.page, first as u32, getting::News::from(second)));
            defaults::settle(window);
            SetTimer(window, SLIDE, 15, 0);
            if let Err(why) = result {
                gui::trouble(window, NAME, &why, app(window).map_or(0, |app| app.defaults.code()));
            }
        }
        network::KNOWN => network::learned(window, *Box::from_raw(second as *mut network::News)),
        agents::CHANGED => agents::changed(window, nt::Status(first as u32), second as u32),
        models::COPIED => models::copied(window, first as u32),
        naming::RENAMED => naming::answered(window, nt::Status(first as u32)),
        hearing::ANSWERED => hearing::answered(window, nt::Status(first as u32)),
        adapter::ANSWERED => adapter::answered(window, nt::Status(first as u32)),
        shield::CHANGED => shield::changed(window, nt::Status(first as u32)),
        CHANGED => {
            if let Some(app) = app(window) {
                app.asking = false;
            }
            network::renew(window);
            network::settle(window);
            // Ein Nein auf der Karte ist kein Fehler.
            if first != 0 && first as u32 != nt::Status::ACCESS_DENIED.0 {
                MessageBoxW(window, wide("Das ließ sich gerade nicht ändern.").as_ptr(), wide(NAME).as_ptr(), 0x30);
            }
        }
        // WM_TIMER
        0x113 => {
            let Some(app) = app(window) else { return 0 };
            if first == SPIN {
                spin(app, window);
                return 0;
            }
            if first == display::TICK {
                display::tick(window);
                return 0;
            }
            if first == PLAY {
                play(app, window);
                return 0;
            }
            if first == SLIDE {
                let (moves, area) = if app.page == TONE { app.tones.advance(&size(window), app.scroll) } else if app.page == BROWSER { app.defaults.advance(&size(window), app.scroll) } else { app.bar.advance(&size(window), app.scroll) };
                if let Some(area) = area {
                    InvalidateRect(window, &area, 0);
                }
                if !moves {
                    KillTimer(window, SLIDE);
                }
                return 0;
            }
            if matches!(app.page, CLOCK | ZONES..=DISPLAY) {
                if app.clock.refresh() {
                    repaint(window);
                }
                return 0;
            }
            if app.page == DAY {
                repaint(window);
                return 0;
            }
            if app.page == MICROPHONE {
                hearing::settle(window);
                return 0;
            }
            if matches!(app.page, TONES | TONE) {
                if app.tones.refresh() {
                    repaint(window);
                }
                return 0;
            }
            if app.page == TEMPLATE {
                if app.template.refresh() {
                    keymap::settle(window);
                }
                return 0;
            }
            if app.page == KEYMAP {
                if app.map.refresh() {
                    keymap::settle(window);
                }
                return 0;
            }
            // Beim Wählen bleibt die Liste stehen, sonst gälte es für eine andere Tastatur.
            if app.page == KEYS {
                if app.keyboards.refresh() {
                    app.arrange(window, &size(window));
                    scroll(window, 0);
                    repaint(window);
                }
                return 0;
            }
            if matches!(app.page, ADAPTERS | ADAPTER) {
                if app.adapter.refresh() {
                    scroll(window, 0);
                    repaint(window);
                }
                return 0;
            }
            if app.page == LOCK {
                if app.lock.tick() {
                    app.lock.prepare(&size(window));
                    repaint(window);
                }
                return 0;
            }
            if app.page == STORAGE {
                if app.storage.counting {
                    app.storage.refresh();
                    scroll(window, 0);
                    repaint(window);
                }
                return 0;
            }
            if agents::is_page(app.page) {
                if app.agents.refresh() {
                    agents::settle(window);
                }
                return 0;
            }
            if app.page == SAFETY || shield::is_page(app.page) {
                if app.shield.refresh() | (app.page == SAFETY && app.agents.refresh()) {
                    shield::settle(window);
                }
                return 0;
            }
            if app.page == NEWS {
                if app.news.refresh() {
                    scroll(window, 0);
                    repaint(window);
                }
                return 0;
            }
            if matches!(app.page, SIGNIN | PROVE) {
                if app.signin.refresh() {
                    repaint(window);
                }
                return 0;
            }
            if app.page == ACCOUNT {
                if app.account.refresh() {
                    scroll(window, 0);
                    repaint(window);
                }
                return 0;
            }
            network::renew(window);
            let Some(app) = self::app(window) else { return 0 };
            if !app.asking && app.network.is_old() {
                network::settle(window);
            }
            traffic::tick(window);
        }
        0x100 => key(window, first as u32),
        // Mit Alt, falls die Suche dort liegt
        0x104 if pressed(nt::shortcut::IN_SETTINGS, first as u32).is_some() => key(window, first as u32),
        0x200 if app(window).is_some_and(|app| app.bar.is_held()) => {
            let (client, Some(app)) = (size(window), app(window)) else { return 0 };
            let result = app.bar.drag(&client, app.scroll, low(second));
            if result.is_err() {
                app.bar.let_go();
                ReleaseCapture();
            }
            complain(window, result);
            repaint(window);
        }
        0x200 if app(window).is_some_and(|app| app.shade.is_held()) => {
            let (client, Some(app)) = (size(window), app(window)) else { return 0 };
            complain(window, app.shade.drag(&client, app.scroll, low(second)));
            repaint(window);
        }
        0x200 if app(window).is_some_and(|app| app.tones.is_held()) => {
            app(window).into_iter().for_each(|app| app.tones.drag(&size(window), app.scroll, low(second)));
            repaint(window);
        }
        0x200 if app(window).is_some_and(|app| app.display.dragging()) => {
            app(window).into_iter().for_each(|app| app.display.drag(low(second), high(second)));
            repaint(window);
        }
        0x200 if app(window).is_some_and(|app| app.display.is_measuring()) => {
            let (client, Some(app)) = (size(window), app(window)) else { return 0 };
            app.display.measure(&client, app.scroll, low(second));
            repaint(window);
        }
        0x200 if app(window).is_some_and(|app| app.account.dragging()) => {
            let (client, Some(app)) = (size(window), app(window)) else { return 0 };
            app.account.drag(&client, app.scroll, low(second), high(second));
            repaint(window);
        }
        // WM_LBUTTONUP, WM_CAPTURECHANGED
        0x202 | 0x215 => {
            if app(window).is_some_and(|app| app.account.dragging()) {
                app(window).into_iter().for_each(|app| app.account.let_go());
                ReleaseCapture();
            }
            if app(window).is_some_and(|app| app.bar.is_held()) {
                app(window).into_iter().for_each(|app| app.bar.let_go());
                SetTimer(window, SLIDE, 15, 0);
                ReleaseCapture();
                repaint(window);
            }
            if app(window).is_some_and(|app| app.shade.is_held()) {
                app(window).into_iter().for_each(|app| app.shade.let_go());
                ReleaseCapture();
                repaint(window);
            }
            if app(window).is_some_and(|app| app.tones.is_held()) {
                let done = app(window).map_or(Ok(()), |app| app.tones.let_go());
                SetTimer(window, SLIDE, 15, 0);
                ReleaseCapture();
                repaint(window);
                complain(window, done);
            }
            if app(window).is_some_and(|app| app.display.is_measuring()) {
                app(window).into_iter().for_each(|app| app.display.let_go());
                ReleaseCapture();
                repaint(window);
            }
            if app(window).is_some_and(|app| app.display.dragging()) {
                // Wo losgelassen wurde, steht hier genauer als in der letzten Bewegung.
                if message == 0x202 {
                    app(window).into_iter().for_each(|app| app.display.drag(low(second), high(second)));
                }
                let done = app(window).map_or(Ok(()), |app| app.display.drop(&size(window)));
                ReleaseCapture();
                display::settle(window);
                complain(window, done);
            }
        }
        0x200 => {
            let hot = hit(window, low(second), high(second));
            let Some(app) = app(window) else { return 0 };
            watch(window, hot);
            if app.hot != hot {
                app.hot = hot;
                TrackMouseEvent(&Track { size: size_of::<Track>() as u32, flags: 2, window, time: 0 });
                repaint(window);
            }
            SetCursor(LoadCursorW(0, if hot.is_some() { 32649 } else { 32512 } as *const u16));
        }
        0x2a3 => {
            if let Some(app) = app(window) {
                app.hot = None;
            }
            watch(window, None);
            repaint(window);
        }
        0x201 => {
            if let Some(app) = app(window) {
                app.keys = false;
            }
            SetFocus(window); // auch wenn gerade jemand ins Eingabefeld geschrieben hat
            // Die Fläche um das Suchfeld gehört dazu.
            if let Some(app) = app(window) {
                let width = app.sidebar(&size(window)).filter(|_| !app.display.is_trying());
                if width.is_some_and(|width| Rect::sized(12, FIELD, width - 24, 32).contains(low(second), high(second))) {
                    SetFocus(app.search);
                    return 0;
                }
            }
            if let Some(action) = hit(window, low(second), high(second)) {
                if let (Action::Account(what), Some(app)) = (action, app(window)) {
                    if app.account.grab(&size(window), app.scroll, what, low(second), high(second)) {
                        SetCapture(window);
                    }
                }
                if let (Action::Display(display::Do::Screen(at)), Some(app)) = (action, app(window)) {
                    if app.display.grab(at, low(second), high(second)) {
                        SetCapture(window);
                    }
                    return 0;
                }
                if let (Action::Display(display::Do::Measure), Some(app)) = (action, app(window)) {
                    app.focus = action;
                    app.display.start_measuring(&size(window), app.scroll, low(second));
                    SetCapture(window);
                    repaint(window);
                    return 0;
                }
                if let (Action::Tone(tones::Do::Loud), Some(app)) = (action, app(window)) {
                    app.focus = action;
                    app.tones.grab(&size(window), app.scroll, low(second));
                    SetCapture(window);
                    SetTimer(window, SLIDE, 15, 0);
                    repaint(window);
                    return 0;
                }
                if let (Action::Shade(shade::Do::Grip(at)), Some(app)) = (action, app(window)) {
                    app.focus = action;
                    app.shade.grab(at);
                    SetCapture(window);
                    repaint(window);
                    return 0;
                }
                if let (Action::Bar(taskbar::Do::Slide(bits)), Some(app)) = (action, app(window)) {
                    app.bar.grab(bits, &size(window), app.scroll, low(second));
                    SetCapture(window);
                    SetTimer(window, SLIDE, 15, 0);
                    let result = app.bar.drag(&size(window), app.scroll, low(second));
                    complain(window, result);
                }
                act(window, action);
            }
        }
        // WM_RBUTTONUP
        0x205 => {
            if app(window).is_some_and(|app| app.page == STORAGE && app.found.is_none()) {
                storage::menu(window, Point { x: low(second), y: high(second) });
            }
        }
        0x20a => scroll(window, -high(first as i64) / 2),
        _ => return DefWindowProcW(window, message, first, second),
    }
    0
}

#[bridge::export]
unsafe extern "system" fn start(_peb: u64) -> u32 {
    let line = String::from_utf16_lossy(slice(GetCommandLineW()));
    // Alles hinter dem Programm
    let rest = match line.strip_prefix('"') {
        Some(rest) => rest.split_once('"').map_or("", |parts| parts.1),
        None => line.split_once(' ').map_or("", |parts| parts.1),
    }.trim();
    if rest == "/start" {
        wallpaper::apply_mode();
        wallpaper::apply_scale();
        wallpaper::apply_tint();
        wallpaper::apply_card();
        let chosen = wallpaper::chosen();
        // Bilder zu lesen dauert, und der Kernel wartet nicht ewig. Deshalb kommt zuerst, was sofort geht.
        shade::start();
        taskbar::start();
        access::start();
        clips::start();
        energy::start();
        console::start();
        lock::start();
        // Das erste steht schon da, samt seiner Nachtfassung.
        let failed = (chosen != grafik::RINGS[0].key || wallpaper::evening().is_some()) && wallpaper::show(&chosen).is_err();
        return failed.into();
    }
    if rest == "/tageszeit" {
        return u32::from(!wallpaper::follow_sun());
    }
    if let Some(done) = shade::choose(rest.trim()) {
        return u32::from(!done);
    }
    if rest == "/suche" {
        return web::tell();
    }
    if let Some(plan) = rest.strip_prefix("/merken") {
        return u32::from(!(energy::remember(plan.trim()) & taskbar::remember() & shade::remember() & console::remember() & wallpaper::remember_mode()));
    }
    if let Some(order) = rest.strip_prefix("/klang ") {
        return u32::from(!tones::adopt(order.trim()));
    }
    if let Some(key) = rest.strip_prefix("/setze ") {
        return u32::from(wallpaper::choose(key.trim()).is_err());
    }
    if let Some(size) = rest.strip_prefix("/aufloesung ") {
        let size = size.trim().split_once('x').and_then(|(width, height)| Some([width.parse().ok()?, height.parse().ok()?]));
        return u32::from(!size.is_some_and(wallpaper::set_mode));
    }
    if let Some(line) = rest.strip_prefix("/ort ") {
        return places::set_place(line.trim());
    }
    if let Some(drive) = rest.strip_prefix("/programme ") {
        return places::set_programs(drive.trim());
    }
    if let Some(percent) = rest.strip_prefix("/groesse ") {
        return u32::from(!percent.trim().parse().is_ok_and(|percent| wallpaper::set_scale(percent).is_ok()));
    }
    if let Some(choice) = rest.strip_prefix("/farbe ").map(str::trim) {
        let done = match u32::from_str_radix(choice, 16) {
            Ok(color) if color <= 0xff_ffff => wallpaper::set_tint(color, true).is_ok() && wallpaper::from_picture(false).is_ok(),
            _ if choice == "bild" => wallpaper::from_picture(true).is_ok(),
            _ => choice == "aus" && wallpaper::set_tint(wallpaper::tint().0, false).is_ok(),
        };
        return u32::from(!done);
    }
    if let Some(order) = rest.strip_prefix("/kuerzel ") {
        return rebind::run(order.trim());
    }
    if let Some(order) = rest.strip_prefix("/oeffnenmit ") {
        return kinds::ask(order);
    }
    if rest == "/erkennen" {
        return detect::run();
    }
    if let Some(order) = rest.strip_prefix("/einrichten") {
        return setup::run(order.trim());
    }
    if let Some(order) = rest.strip_prefix("/mikrofonklang") {
        return voice::run(order.trim());
    }
    if let Some(tab) = rest.strip_prefix("/editor") {
        return editor::run(tab.trim(), None);
    }
    // A double click on a wallpaper file
    if let Some(file) = Some(rest.trim_matches('"')).filter(|file| parcel::is_parcel(file)) {
        return editor::run("", Some(file));
    }
    if let Some(page) = search::center(rest.trim_matches('"')) {
        return if disk::open(network::CENTER, page) { 0 } else { 1 };
    }
    let mut page = search::page(rest.trim_matches('"'));
    let path = |start: &str| rest.strip_prefix(start).map(|path| String::from(path.trim().trim_matches('"')));
    let mut fresh = path("/neueragent ");
    if let Some(program) = path("/agent ") {
        match agents::open(&program) {
            agents::Opened::Done => return 0,
            agents::Opened::Many => page = Some(AGENTS),
            agents::Opened::New => fresh = Some(program),
        }
    }
    ALONE.store(fresh.is_some(), Relaxed);
    let (class, name) = if fresh.is_some() { (wide(NEW_CLASS), wide(NEW_NAME)) } else { (wide(CLASS), wide(NAME)) };
    let open = if fresh.is_some() { 0 } else { FindWindowW(class.as_ptr(), null()) };
    if open != 0 {
        ShowWindow(open, 9);
        SetForegroundWindow(open);
        if let Some(page) = page {
            let number = page as u32;
            SendMessageW(open, 0x4a, 0, &[SHOW_PAGE, 4, &raw const number as u64] as *const _ as i64);
        }
        return 0;
    }
    let module = GetModuleHandleW(null());
    let icon = |side: i32| LoadImageW(module, 1 as *const u16, 1, side, side, 0);
    let new = Class { size: size_of::<Class>() as u32, style: 0, proc, class_extra: 0, window_extra: 0, instance: module, icon: icon(32),
        cursor: LoadCursorW(0, 32512 as *const u16), background: 0, menu: null(), name: class.as_ptr(), small_icon: icon(16) };
    RegisterClassExW(&new);
    let wanted = if fresh.is_some() { 600 } else { 920 };
    let (width, height) = (wanted.min(GetSystemMetrics(0) - 40), 700.min(GetSystemMetrics(1) - 100));
    let mut work = Rect::default();
    SystemParametersInfoW(0x30, 0, &mut work, 0);
    let (x, y) = (work.left + (work.width() - width) / 2, work.top + (work.height() - height) / 2);
    // WS_OVERLAPPEDWINDOW, WS_VISIBLE, WS_CLIPCHILDREN
    let window = CreateWindowExW(0, class.as_ptr(), name.as_ptr(), 0x12cf_0000, x, y.max(work.top), width, height, 0, 0, module, 0);
    if window == 0 {
        return 1;
    }
    if let Some(program) = fresh {
        agents::begin(window, program);
    } else if let Some(page) = page {
        // Davor war noch nichts zu sehen.
        act(window, Action::Show(page));
    }
    let mut message = [0; 6];
    while GetMessageW(&mut message, 0, 0, 0) > 0 {
        if message[1] as u32 == 0x100 && message[0] != window && field_key(window, message[0], message[2]) {
            continue;
        }
        TranslateMessage(&message);
        DispatchMessageW(&message);
    }
    0
}
