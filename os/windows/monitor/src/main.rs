// SPDX-License-Identifier: GPL-2.0-or-later
//! Systemmonitor: was läuft, was den PC auslastet, und was sich dagegen tun lässt. Gemessen und beendet wird mit denselben
//! Aufrufen, die jedes andere Programm auch hat. Was dieser Benutzer nicht darf, darf der Systemmonitor auch nicht.
#![no_std]
#![no_main]
#![allow(clippy::missing_safety_doc)]
extern crate alloc;

mod accounts;
#[allow(dead_code)] // Was nur einmal startet, liest nur oeffnen.exe.
mod autostart;
mod common;
mod connections;
mod control;
mod data;
mod pages;
mod past;
mod people;
mod service;
mod services;
#[path = "../../einstellungen/src/store.rs"]
#[allow(dead_code)] // Texte braucht nur das andere Programm.
mod store;
mod ui;
mod user;

use alloc::{boxed::Box, format, string::String, vec::Vec};
use client::kernel32::*;
use core::{ptr::null, sync::atomic::{AtomicU32, Ordering::Relaxed}};
use data::{Data, Kind};
use grafik::{theme::*, Rect};
use gui::*;
use nt::shortcut::{Act, IN_MONITOR};
use ui::{Ui, HEAD, SIDE};

#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn GetMessageW(message: *mut [u64; 6], window: u64, from: u32, to: u32) -> i32;
    fn TranslateMessage(message: *const [u64; 6]) -> i32;
    fn DispatchMessageW(message: *const [u64; 6]) -> i64;
    fn PostQuitMessage(code: i32);
    fn FindWindowW(class: *const u16, title: *const u16) -> u64;
    fn SetForegroundWindow(window: u64) -> i32;
    fn CreatePopupMenu() -> u64;
    fn AppendMenuW(menu: u64, flags: u32, number: u64, text: *const u16) -> i32;
    fn TrackPopupMenu(menu: u64, flags: u32, x: i32, y: i32, reserved: i32, window: u64, area: *const Rect) -> i32;
    fn DestroyMenu(menu: u64) -> i32;
    fn ClientToScreen(window: u64, point: *mut grafik::Point) -> i32;
}
#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn CreateCompatibleBitmap(dc: u64, width: i32, height: i32) -> u64;
    fn BitBlt(to: u64, x: i32, y: i32, width: i32, height: i32, from: u64, from_x: i32, from_y: i32, code: u32) -> i32;
}

const CLASS: &str = "NyuSystemmonitor";
const NAME: &str = "Systemmonitor";
const KEY: &str = r"Software\NyuOS\Systemmonitor";
/// Name und Farbe der Bereiche. Ab `PRO` nur im Pro-Modus, der letzte steht unten.
pub const PAGES: [(&str, u32); 10] = [("Übersicht", 0x2f8fe0), ("Apps", 0xe8628f), ("Benutzer", 0x4f6bd8), ("Dienste", 0x1597a5), ("Verlauf", 0xe58a2b), ("Autostart", 0x1f9d76), ("Blockierte Dateien", 0xd9534f),
    ("Prozesse", 0x5f5d66), ("Netzwerk", 0x5f5d66), ("Optionen", 0x5f5d66)];
const OVERVIEW: usize = 0;
const APPS: usize = 1;
const USERS: usize = 2;
const SERVICES: usize = 3;
const HISTORY: usize = 4;
const START: usize = 5;
const FILES: usize = 6;
const PRO: usize = 7;
const PROCESSES: usize = 7;
const NETWORK: usize = 8;
const OPTIONS: usize = 9;
/// Unter dieser Nummer merkt sich die Registry einen Bereich als Startseite. Die ersten acht sind älter als „Benutzer“ und „Dienste“.
const SAVED: [u32; 10] = [0, 1, 8, 9, 2, 3, 4, 5, 6, 7];
/// Alle so viele Millisekunden, 0 = gar nicht
pub const SPEEDS: [(&str, u32); 4] = [("Schnell", 500), ("Normal", 1000), ("Langsam", 4000), ("Pause", 0)];
const TICK: u64 = 1;
/// Befehlszeilen an sich selbst: ein zweites Fenster darf sein, und einen Eintrag im Autostart für alle umstellen
const AGAIN: &str = "/neu";
const SWITCH: &str = "/umstellen ";
/// Ebenso einen Dienst ändern und jemand anderen abmelden
const SERVICE: &str = "/dienst ";
const SIGN_OUT: &str = "/abmelden ";
/// Nummern der beiden Suchfelder: links in der Leiste, und für die Liste eines Bereichs
const SEARCH: u64 = 2;
const FILTER: u64 = 3;
const SMALL: (i32, i32) = (300, 402);

/// Was vor der Seite „Prozesse“ zu sehen war
pub struct Came {
    page: usize,
    group: Option<u64>,
    person: Option<u32>,
    detail: bool,
    scroll: i32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    Page(usize),
    /// Treffer der Suche
    Found(usize),
    Pro,
    Back,
    Small,
    Resource(usize),
    /// CPU je Kern statt einer Kurve für alles
    Cores(bool),
    AllCores,
    /// Dort die mit der meisten Arbeit zuerst
    ByLoad(bool),
    More,
    Share,
    Copy,
    /// Eine App für sich ansehen, die Zahl steht für ihre Datei
    Group(u64),
    Sort(usize),
    /// Benutzer auf- oder zuklappen
    Person(u32),
    /// Alle seine Programme
    Programs(u32),
    /// Eins davon ansehen
    Of(u32, u64),
    Service(u64),
    /// Den gewählten Dienst für sich zeigen
    Detail,
    Order(service::Order),
    ServiceStart,
    ServiceFailure,
    ServiceProcess,
    Run,
    End,
    Restart,
    /// Den ganzen Systemmonitor als Administrator öffnen
    Elevate,
    /// Zeitpunkt im Verlauf, gewählt mit der Maus in einer Kurve
    Moment,
    /// Zurück zum neuesten
    Now,
    /// Ein Wert des Verlaufs groß
    Measure(usize),
    Start(usize),
    Pick,
    EndUser(u32),
    Tree(bool),
    Columns,
    Column(usize),
    Select(u32),
    Fold(u32),
    Tab(bool),
    Pause,
    Priority,
    EndProcess,
    EndTree,
    /// Diesen Prozess in der Liste zeigen
    Process(u32),
    Home,
    Speed(usize),
    Option(usize),
}
#[derive(Clone, Copy)]
pub enum Asking {
    Group(u64),
    Process(u32),
    Tree(u32),
}
/// Was die Suche links findet
struct Hit {
    name: String,
    about: &'static str,
    icon: u64,
    /// Zeichen eines Bereichs statt eines Symbols
    page: Option<usize>,
    action: Action,
    ends: bool,
}
pub struct Options {
    pub home: usize,
    pub speed: usize,
    pub tips: bool,
    pub hide: bool,
    pub ask: bool,
    pub cores: bool,
}
impl Options {
    fn read() -> Self {
        let number = |name: &str| store::number(KEY, name);
        let on = |name: &str| number(name) == Some(1);
        Options { home: number("Startseite").and_then(|home| SAVED.iter().position(|&saved| saved == home)).unwrap_or(OVERVIEW), speed: number("Tempo").map_or(1, |speed| speed as usize).min(SPEEDS.len() - 1),
            tips: on("Hinweise"), hide: on("Verstecken"), ask: on("Fragen"), cores: on("Je Kern") }
    }
    /// So oft wird gemessen, bei Pause steht die Zeit der normalen Stufe.
    pub fn every(&self) -> u32 {
        match SPEEDS[self.speed].1 {
            0 => 1000,
            time => time,
        }
    }
}
pub struct App {
    pub data: Data,
    pub options: Options,
    pub fonts: [u64; 3],
    pub page: usize,
    pub pro: bool,
    /// Einzelne App statt der Liste
    pub group: Option<u64>,
    /// Von hier führte ein Klick zu einem Prozess, und dorthin geht es zurück.
    pub came: Option<Came>,
    /// Alle Kerne statt der Übersicht, oder im Verlauf statt der CPU
    pub all_cores: bool,
    pub by_load: bool,
    pub small: bool,
    /// Größe vor der kleinen Ansicht
    before: Rect,
    pub narrow: bool,
    /// Im schmalen Fenster ist gerade die Liste der Bereiche zu sehen.
    list: bool,
    pub resource: usize,
    pub more: bool,
    pub share: bool,
    pub sort: usize,
    pub filter: String,
    /// Gewählter Zeitpunkt im Verlauf, sonst gilt der neueste
    pub moment: Option<u64>,
    /// Ein Wert groß statt des ganzen Verlaufs
    pub measure: Option<usize>,
    pub accounts: Vec<accounts::Account>,
    /// Aufgeklappte Benutzer, und einer für sich
    pub open: Vec<u32>,
    pub person: Option<u32>,
    /// Leer, bis die Dienstverwaltung zum ersten Mal geantwortet hat
    pub services: Option<Result<Vec<service::Service>, u32>>,
    pub service: u64,
    pub detail: bool,
    /// Wann zuletzt nach den Diensten gefragt wurde
    asked: u64,
    pub start: Vec<autostart::Entry>,
    pub start_icons: Vec<u64>,
    pub file: String,
    pub users: Vec<u32>,
    pub tree: bool,
    pub column: Option<usize>,
    pub columns: u32,
    pub folded: Vec<u32>,
    pub selected: u32,
    pub threads: bool,
    pub table_scroll: i32,
    pub connections: Vec<connections::Connection>,
    pub own: u32,
    found: Option<Vec<Hit>>,
    fields: [u64; 2],
    scroll: i32,
    pub hot: Option<Action>,
    pub focus: Action,
    pub keys: bool,
    /// Die Maus zieht im Verlauf, in dieser Kurve der Seite.
    dragging: Option<usize>,
    /// Knopf, auf dem die Maustaste gedrückt wurde
    pressed: Option<Action>,
    /// Ein Dialog ist offen, solange wird nichts umgestellt.
    busy: bool,
}
/// Wie bei `NyuSetTint`, gilt ab dem nächsten Zeichnen.
pub static TINT: AtomicU32 = AtomicU32::new(0);

unsafe fn app<'a>(window: u64) -> Option<&'a mut App> {
    (GetWindowLongPtrW(window, -21) as *mut App).as_mut()
}
unsafe fn font(height: i32, weight: i32) -> u64 {
    let mut bytes = [0u8; 92];
    bytes[..4].copy_from_slice(&(-height).to_le_bytes());
    bytes[16..20].copy_from_slice(&weight.to_le_bytes());
    CreateFontIndirectW(bytes.as_ptr())
}
unsafe fn tell(window: u64, text: &str) {
    MessageBoxW(window, wide(text).as_ptr(), wide(NAME).as_ptr(), 0x30);
}

impl App {
    /// Steht statt des Bereichs etwas aus ihm für sich da?
    fn deeper(&self) -> bool {
        self.group.is_some() || self.all_cores || self.measure.is_some() || self.person.is_some() || self.detail || self.came.is_some()
    }
    fn sidebar(&self) -> bool {
        !self.small && (!self.narrow || self.list)
    }
    /// Beschreibt das ganze Fenster und zeichnet es, wenn `dc` nicht 0 ist.
    fn view(&self, client: Rect, dc: u64) -> (Ui<'_>, i32) {
        let mut ui = Ui::new(self, dc, client);
        // Neben der Seitenleiste liegt der Inhalt als eigene Fläche.
        let beside = !self.small && !self.narrow;
        if beside {
            ui.sheet(SIDE);
        } else {
            ui.fill(client, CANVAS);
        }
        if self.small {
            pages::small(&mut ui, self);
            return (ui, 0);
        }
        if !self.sidebar() || !self.narrow {
            ui.left = if self.narrow { ui::EDGE - 12 } else { SIDE + ui::EDGE };
            ui.right = client.right - if self.narrow { ui::EDGE - 12 } else { ui::EDGE };
            ui.y = HEAD - self.scroll;
            match (self.group, self.page) {
                (Some(key), _) => pages::group(&mut ui, self, key),
                (None, OVERVIEW | HISTORY) if self.all_cores => pages::cores(&mut ui, self),
                (None, OVERVIEW) => pages::overview(&mut ui, self),
                (None, APPS) => pages::apps(&mut ui, self),
                (None, USERS) => people::page(&mut ui, self),
                (None, SERVICES) => services::page(&mut ui, self),
                (None, HISTORY) => pages::history(&mut ui, self),
                (None, START) => pages::start(&mut ui, self),
                (None, FILES) => pages::files(&mut ui, self),
                (None, PROCESSES) => pages::processes(&mut ui, self),
                (None, NETWORK) => pages::network(&mut ui, self),
                _ => pages::options(&mut ui, self),
            }
            if self.narrow && !self.deeper() {
                ui.button(Rect::sized(ui.left - 12, 21 - self.scroll, 32, 32), Action::Back, "‹", INK);
            }
        }
        if beside {
            ui.end_sheet(SIDE);
        }
        let most = (ui.y + self.scroll + ui::EDGE - client.bottom).max(0);
        if self.sidebar() {
            self.draw_sidebar(&mut ui);
        }
        (ui, most)
    }
    fn draw_sidebar(&self, ui: &mut Ui) {
        let width = if self.narrow { ui.client.right } else { SIDE };
        let height = ui.client.bottom;
        ui.fill(Rect::new(0, 0, width, height), FRAME);
        // Was von der Seite darunter liegt, lässt sich hier nicht anklicken.
        ui.items.retain(|item| item.0.left >= width);
        let mut y = 62;
        if let Some(found) = &self.found {
            if found.is_empty() {
                ui.text(Rect::sized(24, y, width - 32, 24), MUTED, "Nichts gefunden");
            }
            for (i, hit) in found.iter().enumerate() {
                let area = Rect::sized(12, y, width - 24, 46);
                self.entry(ui, area, Action::Found(i), hit.page, hit.icon, &hit.name, hit.about);
                y += 50;
            }
            return;
        }
        for page in 0..OPTIONS {
            if page == PRO {
                if !self.pro {
                    break;
                }
                ui.text(Rect::sized(22, y + 8, width - 40, 22), MUTED, "Pro");
                y += 34;
            }
            self.entry(ui, Rect::sized(12, y, width - 24, 38), Action::Page(page), Some(page), 0, PAGES[page].0, "");
            y += 42;
        }
        let bottom = (height - 112).max(y + 8);
        self.entry(ui, Rect::sized(12, bottom, width - 24, 38), Action::Page(OPTIONS), Some(OPTIONS), 0, PAGES[OPTIONS].0, "");
        let area = Rect::sized(12, bottom + 46, width - 24 + 8, 50);
        ui.label(&area, 22, area.right - 68, "Pro-Modus", "Zeigt mehr Details");
        ui.switch(area, Action::Pro, self.pro);
    }
    fn entry(&self, ui: &mut Ui, area: Rect, action: Action, page: Option<usize>, icon: u64, name: &str, about: &str) {
        ui.item(area, action);
        let here = page == Some(self.page) && about.is_empty() && !self.narrow;
        ui.place(&area, action, here);
        let (x, y) = (area.left + 10, area.top + (area.height() - 24) / 2);
        match page {
            Some(page) => ui.sign(x, y, PAGES[page].1, lines(page)),
            None => ui.icon(icon, x, y, 24),
        }
        ui.label(&area, x + 34, area.right - 6, name, about);
    }
    fn search(&self, text: &str) -> Option<Vec<Hit>> {
        let wanted = text.trim().to_lowercase();
        if wanted.is_empty() {
            return None;
        }
        let mut found = Vec::new();
        for (page, (name, _)) in PAGES.iter().enumerate() {
            found.push(Hit { name: (*name).into(), about: "Bereich", icon: 0, page: Some(page), action: Action::Page(page), ends: false });
        }
        found.push(Hit { name: "Programm starten".into(), about: "Befehl", icon: 0, page: Some(START), action: Action::Run, ends: false });
        for group in &self.data.groups {
            found.push(Hit { name: group.name.clone(), about: "App", icon: group.icon, page: None, action: Action::Group(group.key), ends: false });
        }
        for group in self.data.groups.iter().filter(|group| group.ours && group.kind != Kind::System && !group.members.contains(&self.own)) {
            found.push(Hit { name: format!("{} beenden", group.name), about: "Befehl", icon: group.icon, page: None, action: Action::Group(group.key), ends: true });
        }
        found.retain(|hit| hit.name.to_lowercase().contains(&wanted));
        found.truncate(10);
        Some(found)
    }
    /// Schiebt die Suchfelder an ihren Platz oder versteckt sie.
    unsafe fn arrange(&self, client: Rect) {
        let (ui, _) = self.view(client, 0);
        let left = self.sidebar().then(|| Rect::sized(12, 16, if self.narrow { client.right - 24 } else { SIDE - 24 }, 32));
        for (field, place) in self.fields.into_iter().zip([left, ui.field.filter(|_| !(self.narrow && self.list))]) {
            let area = place.unwrap_or_default();
            if place.is_none() && GetFocus() == field {
                SetFocus(GetParent(field)); // Sonst blinkt der Strich weiter.
            }
            // SWP_NOZORDER, SWP_NOACTIVATE, dazu zeigen oder verstecken
            SetWindowPos(field, 0, area.left, area.top, area.width(), area.height(), if place.is_some() { 0x54 } else { 0x97 });
        }
    }
    fn refresh(&mut self) {
        self.data.refresh();
        if self.page == NETWORK {
            self.connections = connections::all();
        }
        if self.page == USERS {
            self.accounts = accounts::accounts();
        }
        if self.page == FILES && !self.file.is_empty() {
            self.users = control::users(&self.file);
        }
    }
}
/// Weißes Zeichen im farbigen Feld
fn lines(page: usize) -> &'static [&'static [(i32, i32)]] {
    match page {
        OVERVIEW => &[&[(20, 90), (50, 90), (70, 40), (100, 130), (120, 90), (150, 90)]],
        APPS => &[&[(30, 30), (70, 30), (70, 70), (30, 70), (30, 30)], &[(100, 30), (140, 30), (140, 70), (100, 70), (100, 30)],
            &[(30, 100), (70, 100), (70, 140), (30, 140), (30, 100)], &[(100, 100), (140, 100), (140, 140), (100, 140), (100, 100)]],
        USERS => &[&[(85, 45), (68, 52), (61, 68), (68, 84), (85, 91), (102, 84), (109, 68), (102, 52), (85, 45)],
            &[(46, 134), (52, 116), (66, 104), (85, 100), (104, 104), (118, 116), (124, 134)]],
        SERVICES => &[&[(85, 64), (70, 70), (64, 85), (70, 100), (85, 106), (100, 100), (106, 85), (100, 70), (85, 64)], &[(85, 30), (85, 44)], &[(85, 126), (85, 140)],
            &[(30, 85), (44, 85)], &[(126, 85), (140, 85)], &[(46, 46), (56, 56)], &[(114, 114), (124, 124)], &[(124, 46), (114, 56)], &[(56, 114), (46, 124)]],
        HISTORY => &[&[(85, 25), (55, 32), (32, 55), (25, 85), (32, 115), (55, 138), (85, 145), (115, 138), (138, 115), (145, 85)], &[(85, 50), (85, 90), (115, 105)]],
        START => &[&[(50, 30), (140, 85), (50, 140), (50, 30)]],
        FILES => &[&[(40, 80), (130, 80), (130, 140), (40, 140), (40, 80)], &[(60, 80), (60, 50), (72, 34), (85, 30), (98, 34), (110, 50), (110, 80)]],
        PROCESSES => &[&[(30, 30), (80, 30), (80, 60), (30, 60), (30, 30)], &[(90, 90), (140, 90), (140, 120), (90, 120), (90, 90)], &[(50, 60), (50, 105), (90, 105)]],
        NETWORK => &[&[(85, 25), (55, 32), (32, 55), (25, 85), (32, 115), (55, 138), (85, 145), (115, 138), (138, 115), (145, 85), (138, 55), (115, 32), (85, 25)],
            &[(25, 85), (145, 85)], &[(85, 25), (60, 55), (60, 115), (85, 145), (110, 115), (110, 55), (85, 25)]],
        _ => &[&[(30, 50), (140, 50)], &[(30, 120), (140, 120)], &[(60, 30), (60, 70)], &[(110, 100), (110, 140)]],
    }
}

unsafe fn paint(window: u64) {
    let mut info = Paint::default();
    let screen = BeginPaint(window, &mut info);
    let client = size(window);
    let look = ui::screen();
    gui::use_shade(look[26]);
    TINT.store(look[19], Relaxed);
    // Erst im Speicher, sonst flackert es.
    let dc = CreateCompatibleDC(screen);
    let bitmap = CreateCompatibleBitmap(screen, client.right.max(1), client.bottom.max(1));
    let old = SelectObject(dc, bitmap);
    SetBkMode(dc, 1);
    if let Some(app) = app(window) {
        app.view(client, dc);
    }
    BitBlt(screen, 0, 0, client.right, client.bottom, dc, 0, 0, 0x00cc_0020);
    SelectObject(dc, old);
    DeleteDC(dc);
    DeleteObject(bitmap);
    EndPaint(window, &info);
}
/// Nach jeder Änderung: Grenzen prüfen, Felder schieben, neu zeichnen
unsafe fn update(window: u64) {
    let client = size(window);
    let Some(app) = app(window) else { return };
    app.narrow = client.right < ui::NARROW;
    let (ui, most) = app.view(client, 0);
    let table = ui.table.map_or(0, |(area, height)| (height - area.height()).max(0));
    app.scroll = app.scroll.clamp(0, most);
    app.table_scroll = app.table_scroll.clamp(0, table);
    app.arrange(client);
    repaint(window);
}
/// Menü unter dem Knopf, der es öffnet. Zurück kommt die gewählte Zeile.
unsafe fn choose(window: u64, action: Action, all: &[(&str, bool)]) -> Option<usize> {
    let place = {
        let app = app(window)?;
        app.view(size(window), 0).0.items.iter().find(|item| item.1 == action)?.0
    };
    popup(window, place.left, place.bottom + 4, all)
}
unsafe fn popup(window: u64, x: i32, y: i32, all: &[(&str, bool)]) -> Option<usize> {
    let menu = CreatePopupMenu();
    for (i, (text, on)) in all.iter().enumerate() {
        AppendMenuW(menu, if *on { 8 } else { 0 }, i as u64 + 1, wide(text).as_ptr());
    }
    let mut point = grafik::Point { x, y };
    ClientToScreen(window, &mut point);
    // TPM_RETURNCMD, TPM_NONOTIFY
    let chosen = TrackPopupMenu(menu, 0x180, point.x, point.y, 0, window, null());
    DestroyMenu(menu);
    (chosen > 0).then(|| chosen as usize - 1)
}
/// Fragt nebenher nach den Diensten, höchstens alle zwei Sekunden.
unsafe fn ask_services(window: u64, now: bool) {
    let Some(app) = app(window) else { return };
    let clock = GetTickCount64();
    if app.page == SERVICES && (now || clock - app.asked >= 2000) {
        app.asked = clock;
        service::refresh(window);
    }
}
/// Menü zu einem Benutzer. Wer nicht selbst am PC sitzt, lässt sich nur mit Administratorrechten abmelden.
unsafe fn person_menu(window: u64, id: u32, x: i32, y: i32) {
    let Some(app) = app(window) else { return };
    let Some(person) = app.accounts.iter().find(|account| account.id == id) else { return };
    if app.busy {
        return;
    }
    let (name, own) = (person.name.clone(), person.here);
    app.busy = true;
    // MB_YESNO, MB_ICONWARNING, MB_DEFBUTTON2
    if popup(window, x, y, &[("Abmelden", false)]).is_some() && MessageBoxW(window, wide(&accounts::question(&name, own)).as_ptr(), wide(NAME).as_ptr(), 0x134) == 6 {
        let done = if own { accounts::sign_out(None) } else if user::is_admin() { accounts::sign_out(Some(id)) } else {
            common::as_admin(window, &format!("{SIGN_OUT}{name}"), true)
        };
        if !done {
            tell(window, "Das Abmelden ging nicht.");
        }
    }
    if let Some(app) = self::app(window) {
        app.busy = false;
        app.refresh();
        update(window);
    }
}
/// Wer benutzt diese Datei?
unsafe fn ask_about(window: u64, file: String) {
    let Some(app) = self::app(window) else { return };
    app.users = control::users(&file);
    app.file = file;
}
unsafe fn set_page(window: u64, page: usize) {
    let Some(app) = app(window) else { return };
    if page >= PRO && page != OPTIONS && !app.pro {
        app.pro = true;
        store::set_number(KEY, "Pro", 1);
    }
    (app.page, app.group, app.all_cores, app.scroll, app.list, app.moment, app.measure) = (page, None, false, 0, false, None, None);
    (app.person, app.detail, app.came) = (None, false, None);
    if app.small {
        set_small(window, false);
    }
    let Some(app) = self::app(window) else { return };
    app.filter.clear();
    SetWindowTextW(app.fields[1], wide("").as_ptr());
    SendMessageW(app.fields[1], 0x1501, 1, wide(match page {
        APPS | SERVICES => "Name oder PID",
        PROCESSES => "Name, PID, Benutzer",
        _ => "Programm, Ziel oder Port",
    }).as_ptr() as i64);
    if page == START {
        app.start = autostart::entries();
        app.start_icons = app.start.iter().map(|entry| control::icon(entry.path())).collect();
    }
    if page == NETWORK {
        app.connections = connections::all();
    }
    if page == USERS {
        app.accounts = accounts::accounts();
    }
    ask_services(window, true);
    control::accept(window, page == FILES);
    update(window);
}
unsafe fn set_small(window: u64, small: bool) {
    let Some(app) = app(window) else { return };
    if app.small == small {
        return;
    }
    app.small = small;
    app.scroll = 0;
    let mut area = Rect::default();
    GetWindowRect(window, &mut area);
    if small {
        app.before = area;
        // Größe des Inhalts, der Rahmen kommt dazu.
        let (inner, scale) = (size(window), (area.width(), area.height()));
        let (width, height) = (SMALL.0 + scale.0 - inner.right, SMALL.1 + if app.data.has_card() { 84 } else { 0 } + scale.1 - inner.bottom);
        SetWindowPos(window, 0, area.right - width, area.top, width, height, 0x14);
    } else {
        let before = app.before;
        SetWindowPos(window, 0, before.left, before.top, before.width(), before.height(), 0x14);
    }
}
/// Fragt, wenn etwas verloren gehen kann, und beendet dann.
unsafe fn end(window: u64, asking: Asking, again: bool) {
    let Some(app) = app(window) else { return };
    if let Some(text) = pages::question(app, asking) {
        // MB_YESNO, MB_ICONWARNING, MB_DEFBUTTON2
        if MessageBoxW(window, wide(&text).as_ptr(), wide(NAME).as_ptr(), 0x134) != 6 {
            return;
        }
    }
    let Some(app) = self::app(window) else { return };
    let data = &app.data;
    let ids: Vec<(u32, u64)> = match asking {
        Asking::Group(key) => data.group(key).map(|group| group.members.clone()).unwrap_or_default(),
        Asking::Process(id) => Vec::from([id]),
        Asking::Tree(id) => control::tree(data, id),
    }.into_iter().filter_map(|id| data.process(id)).map(|process| (process.id, process.started)).collect();
    if ids.iter().any(|one| one.0 == app.own) {
        DestroyWindow(window);
        return;
    }
    let restart = data.process(ids.first().map_or(0, |one| one.0)).map(|process| (process.path.clone(), process.command.clone())).filter(|_| again);
    let mut failed = ids.is_empty();
    for (id, started) in ids {
        failed |= !control::end(id, started);
    }
    if failed {
        tell(window, "Das ließ sich nicht beenden.");
    } else if let Some((path, command)) = restart {
        if !control::start(&path, &command) {
            tell(window, "Das Programm ist beendet, ließ sich aber nicht wieder starten.");
        }
    }
    if let Some(app) = self::app(window) {
        app.refresh();
    }
}
unsafe fn act(window: u64, action: Action) {
    let Some(app) = app(window) else { return };
    if app.busy {
        return;
    }
    app.focus = action;
    app.busy = true;
    perform(window, action);
    if let Some(app) = self::app(window) {
        app.busy = false;
        // Was es nicht mehr gibt, kann auch nicht ausgewählt sein.
        if !app.view(size(window), 0).0.items.iter().any(|item| item.1 == app.focus) {
            app.focus = Action::Page(app.page);
        }
        update(window);
    }
}
unsafe fn perform(window: u64, action: Action) {
    let Some(app) = app(window) else { return };
    let selected = app.selected;
    let started = app.data.process(selected).map_or(0, |process| process.started);
    match action {
        Action::Page(page) => set_page(window, page),
        Action::Found(i) => {
            let Some((action, ends)) = app.found.as_ref().and_then(|found| found.get(i)).map(|hit| (hit.action, hit.ends)) else { return };
            SetWindowTextW(app.fields[0], wide("").as_ptr()); // meldet sich und leert die Treffer
            perform(window, action);
            if ends {
                perform(window, Action::End);
            }
        }
        Action::Pro => {
            app.pro = !app.pro;
            store::set_number(KEY, "Pro", app.pro.into());
            if !app.pro && (PRO..OPTIONS).contains(&app.page) {
                set_page(window, OVERVIEW);
            }
        }
        Action::Back if app.came.is_some() => {
            let Some(came) = app.came.take() else { return };
            set_page(window, came.page);
            let Some(app) = self::app(window) else { return };
            (app.group, app.person, app.detail, app.scroll) = (came.group, came.person, came.detail, came.scroll);
            app.focus = Action::Page(came.page);
        }
        Action::Back if app.group.is_some() => (app.group, app.scroll) = (None, 0),
        Action::Back if app.all_cores => (app.all_cores, app.scroll) = (false, 0),
        Action::Back if app.measure.is_some() => {
            app.focus = Action::Measure(app.measure.take().unwrap_or(0));
            app.scroll = 0;
        }
        Action::Back if app.person.is_some() => {
            app.focus = Action::Programs(app.person.take().unwrap_or(0));
            app.scroll = 0;
        }
        Action::Back if app.detail => (app.detail, app.scroll, app.focus) = (false, 0, Action::Service(app.service)),
        Action::Back => (app.list, app.scroll) = (true, 0),
        Action::Small => {
            let small = !app.small;
            set_small(window, small);
        }
        Action::Resource(i) => {
            app.resource = i;
            if app.small {
                set_small(window, false);
            }
        }
        Action::Cores(each) => {
            app.options.cores = each;
            store::set_number(KEY, "Je Kern", each.into());
        }
        Action::AllCores => (app.all_cores, app.scroll) = (true, 0),
        Action::ByLoad(by) => app.by_load = by,
        Action::More => app.more = !app.more,
        Action::Share => app.share = !app.share,
        Action::Copy => {
            if !common::copy(window, &pages::copied(app)) {
                tell(window, "Die Zwischenablage ist gerade besetzt.");
            }
        }
        Action::Group(key) => (app.group, app.all_cores, app.scroll, app.list) = (Some(key), false, 0, false),
        Action::Sort(i) => app.sort = i,
        Action::Person(id) => match app.open.iter().position(|&open| open == id) {
            Some(at) => drop(app.open.remove(at)),
            None => app.open.push(id),
        },
        Action::Programs(id) => (app.person, app.scroll, app.focus) = (Some(id), 0, Action::Back),
        Action::Of(_, key) => (app.group, app.scroll) = (Some(key), 0),
        Action::Service(key) => app.service = key,
        Action::Detail => (app.detail, app.scroll, app.focus) = (true, 0, Action::Back),
        Action::Order(order) => {
            if let Some(service) = services::chosen(app) {
                service::change(window, &service.name, order);
            }
        }
        Action::ServiceStart | Action::ServiceFailure => {
            let all: &[(&str, service::Order)] = if action == Action::ServiceStart { &service::KINDS } else { &service::FAILURES };
            let Some((name, now)) = services::chosen(app).map(|service| (service.name.clone(), if action == Action::ServiceStart { service.start() } else { service.failure() })) else { return };
            let shown: Vec<_> = all.iter().map(|one| (one.0, one.0 == now)).collect();
            if let Some(&(_, order)) = choose(window, action, &shown).and_then(|i| all.get(i)) {
                service::change(window, &name, order);
            }
        }
        Action::ServiceProcess => {
            let Some((id, group)) = services::chosen(app).and_then(|service| services::process(app, service)).map(|process| (process.id, process.group)) else { return };
            // Die Prozessliste gibt es nur im Pro-Modus.
            if app.pro { perform(window, Action::Process(id)) } else { (app.group, app.scroll) = (Some(group), 0) }
        }
        Action::Run => control::run(window),
        Action::End | Action::Restart => {
            if let Some(key) = app.group {
                end(window, Asking::Group(key), action == Action::Restart);
            }
        }
        Action::Elevate => {
            if common::as_admin(window, &format!("{AGAIN} /{}", PAGES[app.page].0), false) {
                DestroyWindow(window);
            }
        }
        Action::Moment => {}
        Action::Now => app.moment = None,
        Action::Measure(i) => (app.measure, app.scroll, app.focus) = (Some(i), 0, Action::Back),
        Action::Start(i) => {
            let Some(entry) = app.start.get(i) else { return };
            match autostart::switch(entry) {
                Err(5) if entry.everyone => drop(common::as_admin(window, &format!("{SWITCH}{}", entry.name), true)),
                Err(code) => gui::trouble(window, NAME, "Das ließ sich nicht speichern.", code),
                Ok(()) => {}
            }
            if let Some(app) = self::app(window) {
                app.start = autostart::entries();
            }
        }
        Action::Pick => {
            if let Some(file) = control::pick(window) {
                ask_about(window, file);
            }
        }
        Action::EndUser(id) => {
            end(window, Asking::Process(id), false);
        }
        Action::Tree(tree) => (app.tree, app.table_scroll) = (tree, 0),
        Action::Columns => {
            let all: Vec<_> = pages::COLUMNS.iter().enumerate().map(|(i, one)| (one.0, app.columns & 1 << i != 0)).collect();
            if let Some(i) = choose(window, action, &all) {
                let Some(app) = self::app(window) else { return };
                app.columns ^= 1 << i;
                store::set_number(KEY, "Spalten", app.columns);
            }
        }
        Action::Column(i) => (app.tree, app.column, app.table_scroll) = (false, (i != usize::MAX).then_some(i), 0),
        Action::Select(id) => app.selected = id,
        Action::Fold(id) => match app.folded.iter().position(|&folded| folded == id) {
            Some(at) => drop(app.folded.remove(at)),
            None => app.folded.push(id),
        },
        Action::Tab(threads) => app.threads = threads,
        Action::Pause => {
            let paused = app.data.process(selected).is_some_and(|process| process.paused);
            if !control::pause(selected, started, !paused) {
                tell(window, "Das ging bei diesem Prozess nicht.");
            }
            if let Some(app) = self::app(window) {
                app.refresh();
            }
        }
        Action::Priority => {
            let base = app.data.process(selected).map_or(0, |process| process.base);
            let all = pages::PRIORITIES.map(|one| (one.0, one.1 == base));
            if let Some(i) = choose(window, action, &all) {
                // Ohne Administratorrechte wird aus Echtzeit „Hoch“, wie bei Windows.
                if !control::prioritize(selected, started, pages::PRIORITIES[i].2) {
                    tell(window, "Die Priorität ließ sich nicht ändern.");
                }
                if let Some(app) = self::app(window) {
                    app.refresh();
                }
            }
        }
        Action::EndProcess => end(window, Asking::Process(selected), false),
        Action::EndTree => end(window, Asking::Tree(selected), false),
        Action::Process(id) => {
            let came = (app.page != PROCESSES).then(|| Came { page: app.page, group: app.group, person: app.person, detail: app.detail, scroll: app.scroll });
            set_page(window, PROCESSES);
            let client = size(window);
            let Some(app) = self::app(window) else { return };
            (app.selected, app.came) = (id, came);
            app.folded.clear();
            let at = pages::rows(app).iter().position(|row| row.0.id == id).unwrap_or(0) as i32;
            let height = app.view(client, 0).0.table.map_or(0, |table| table.0.height());
            app.table_scroll = (at * pages::LINE - height / 2).max(0);
        }
        Action::Home => {
            let all = PAGES.map(|page| (page.0, false));
            if let Some(i) = choose(window, action, &all) {
                let Some(app) = self::app(window) else { return };
                app.options.home = i;
                store::set_number(KEY, "Startseite", SAVED[i]);
            }
        }
        Action::Speed(i) => {
            app.options.speed = i;
            store::set_number(KEY, "Tempo", i as u32);
            tick(window);
        }
        Action::Option(i) => {
            let options = &mut app.options;
            let (name, value) = match i {
                0 => ("Hinweise", &mut options.tips),
                1 => ("Verstecken", &mut options.hide),
                _ => ("Fragen", &mut options.ask),
            };
            *value = !*value;
            store::set_number(KEY, name, (*value).into());
        }
    }
}
/// Stellt den Zeitgeber so ein, wie der Benutzer es gewählt hat.
unsafe fn tick(window: u64) {
    match app(window).map_or(0, |app| SPEEDS[app.options.speed].1) {
        0 => KillTimer(window, TICK),
        time => SetTimer(window, TICK, time, 0) as i32,
    };
}
/// Alle Kurven der Seite, in denen sich ein Zeitpunkt wählen lässt
fn curves(app: &App, client: Rect) -> impl Iterator<Item = Rect> {
    app.view(client, 0).0.items.into_iter().filter(|item| item.1 == Action::Moment).map(|item| item.0)
}
/// Wählt den Zeitpunkt unter der Maus. Sie zieht in einer Kurve, auch wenn sie daneben gerät.
unsafe fn move_moment(window: u64, x: i32) {
    let client = size(window);
    let Some(app) = app(window) else { return };
    let Some(area) = app.dragging.and_then(|at| curves(app, client).nth(at)) else { return };
    let width = (area.width() - 1).max(1);
    let from_end = ((area.right - 1 - x).clamp(0, width) * (past::PAST as i32 - 1) + width / 2) / width;
    app.moment = app.data.past.pick(from_end as usize);
    update(window);
}
unsafe fn wheel(window: u64, by: i32) {
    let client = size(window);
    let mut point = grafik::Point::default();
    GetCursorPos(&mut point);
    ScreenToClient(window, &mut point);
    let Some(app) = app(window) else { return };
    match app.view(client, 0).0.table {
        Some((area, height)) if area.contains(point.x, point.y) && height > area.height() => app.table_scroll += by,
        _ => app.scroll += by,
    }
    update(window);
}
unsafe fn key(window: u64, code: u32) {
    let client = size(window);
    let Some(app) = app(window) else { return };
    // Eines sucht überall, das andere in der Liste, wenn es eine gibt.
    if let Some(act @ (Act::MonitorFind | Act::MonitorFilter)) = pressed(IN_MONITOR, code) {
        let filter = act == Act::MonitorFilter && app.view(client, 0).0.field.is_some();
        if app.small {
            set_small(window, false);
        }
        let Some(app) = self::app(window) else { return };
        if !filter && app.narrow {
            app.list = true;
        }
        let field = app.fields[usize::from(filter)];
        update(window);
        SetFocus(field);
        SendMessageW(field, 0xb1, 0, -1); // EM_SETSEL
        return;
    }
    // Pfeile gehen im Verlauf durch die Zeit, Pos1 und Ende an ihren Anfang und zurück zum Neuesten.
    if app.page == HISTORY && app.group.is_none() && matches!(code, 0x23 | 0x24 | 0x25 | 0x27) {
        app.moment = match code {
            0x23 => None,
            0x24 => app.data.past.pick(past::PAST),
            _ => app.data.past.step(app.moment, code == 0x27),
        };
        return update(window);
    }
    if app.page == PROCESSES && app.group.is_none() {
        if code == 0x2e {
            return act(window, Action::EndProcess);
        }
        if let (0x26 | 0x28, Action::Select(id)) = (code, app.focus) {
            let rows = pages::rows(app);
            let at = rows.iter().position(|row| row.0.id == id).unwrap_or(0);
            let at = if code == 0x26 { at.saturating_sub(1) } else { (at + 1).min(rows.len().saturating_sub(1)) };
            let Some(id) = rows.get(at).map(|row| row.0.id) else { return };
            (app.selected, app.focus) = (id, Action::Select(id));
            let height = app.view(client, 0).0.table.map_or(0, |table| table.0.height());
            let top = at as i32 * pages::LINE;
            app.table_scroll = app.table_scroll.clamp(top + pages::LINE - height, top);
            return update(window);
        }
    }
    if code == 0x1b && app.deeper() {
        return act(window, Action::Back);
    }
    let mut items: Vec<_> = app.view(client, 0).0.items;
    let seen = items.iter().any(|item| item.1 == app.focus);
    // Von der Prozessliste reicht mit der Tabulatortaste eine Zeile, die übrigen kommen mit den Pfeilen.
    let selected = app.selected;
    items.retain(|item| !matches!(item.1, Action::Fold(_) | Action::Moment) && !matches!(item.1, Action::Select(id) if id != selected));
    if items.is_empty() {
        return;
    }
    let count = items.len() as i32;
    let at = items.iter().position(|item| item.1 == app.focus).unwrap_or(0) as i32;
    let next = match code {
        0x09 => (at + if GetKeyState(0x10) < 0 { -1 } else { 1 }).rem_euclid(count),
        0x26 => (at - 1).max(0),
        0x28 => (at + 1).min(count - 1),
        0x0d | 0x20 => {
            // Ein Knopf kann inzwischen weg sein, etwa „Anhalten", sobald der Dienst steht.
            if !seen {
                return;
            }
            let action = app.focus;
            act(window, action);
            // Die Eingabetaste öffnet einen Dienst wie ein Doppelklick.
            if code == 0x0d && matches!(action, Action::Service(_)) {
                act(window, Action::Detail);
            }
            return;
        }
        _ => return,
    };
    let (area, action) = items[if app.keys { next } else { at } as usize];
    (app.keys, app.focus) = (true, action);
    if area.left >= SIDE || app.narrow {
        app.scroll += if area.top < HEAD { area.top - HEAD } else { (area.bottom + 30 - client.bottom).max(0) };
    }
    update(window);
}
/// Tasten in einem Suchfeld, die dem Fenster gehören
unsafe fn field_key(window: u64, field: u64, code: u64) -> bool {
    let Some(app) = app(window) else { return false };
    let global = field == app.fields[0];
    let any = app.found.as_ref().is_some_and(|found| !found.is_empty());
    match code {
        0x0d if global && any => {
            SetFocus(window);
            act(window, Action::Found(0));
        }
        0x1b => {
            SetWindowTextW(field, wide("").as_ptr());
            SetFocus(window);
        }
        0x09 | 0x28 => {
            (app.keys, app.focus) = (true, if global && any { Action::Found(0) } else { Action::Page(app.page) });
            SetFocus(window);
            repaint(window);
        }
        _ if pressed(IN_MONITOR, code as u32).is_some() => key(window, code as u32),
        _ => return false,
    }
    true
}
unsafe fn create(window: u64) {
    // WS_CHILD, WS_CLIPSIBLINGS, WS_TABSTOP, ES_AUTOHSCROLL
    let field = |number: u64| {
        let field = CreateWindowExW(0x200, wide("EDIT").as_ptr(), null(), 0x4401_0080, 0, 0, 10, 10, window, number, 0, 0);
        SendMessageW(field, 0x30, GetStockObject(17), 0);
        SendMessageW(field, 0xc5, 60, 0);
        field
    };
    let fields = [field(SEARCH), field(FILTER)];
    SendMessageW(fields[0], 0x1501, 1, wide("Suchen").as_ptr() as i64);
    let new = App { data: Data::new(), options: Options::read(), fonts: [font(15, 600), font(20, 600), font(22, 600)], page: 0, pro: store::number(KEY, "Pro") == Some(1),
        group: None, came: None, all_cores: false, by_load: false, small: false, before: Rect::default(), narrow: false, list: false, resource: 0, more: false, share: false, sort: 1, filter: String::new(),
        moment: None, measure: None, accounts: Vec::new(), open: Vec::new(), person: None, services: None, service: 0, detail: false, asked: 0, start: Vec::new(), start_icons: Vec::new(), file: String::new(), users: Vec::new(), tree: true, column: None,
        // PID, CPU, Speicher, Benutzer, dazu Datenträger und Netzwerk
        columns: store::number(KEY, "Spalten").unwrap_or(0b01_0011_1101), folded: Vec::new(), selected: 0, threads: false, table_scroll: 0, connections: Vec::new(),
        own: GetCurrentProcessId(), found: None, fields, scroll: 0, hot: None, focus: Action::Page(0), keys: false, dragging: None, pressed: None, busy: false };
    let home = new.options.home;
    SetWindowLongPtrW(window, -21, Box::into_raw(Box::new(new)) as i64);
    tick(window);
    // Pro-Bereiche als Startseite zählen nur im Pro-Modus.
    let pro = app(window).is_some_and(|app| app.pro);
    set_page(window, if (PRO..OPTIONS).contains(&home) && !pro { OVERVIEW } else { home });
}
#[bridge::callback]
unsafe extern "system" fn proc(window: u64, message: u32, first: u64, second: i64) -> i64 {
    match message {
        0x1 => create(window),
        0x2 => PostQuitMessage(0),
        // WM_SIZE, 1 = verkleinert
        0x5 => {
            if first == 1 {
                if app(window).is_some_and(|app| app.options.hide) {
                    ShowWindow(window, 0);
                }
            } else {
                update(window);
            }
        }
        0x1a | 0x7e => update(window),
        0xf => paint(window),
        0x14 => return 1,
        // WM_COMMAND: In einem Suchfeld steht etwas anderes.
        0x111 if first >> 16 == 0x300 => {
            let Some(app) = app(window) else { return 0 };
            let text = |field: u64| String::from_utf16_lossy(&window_text(field));
            if first & 0xffff == SEARCH {
                app.found = app.search(&text(app.fields[0]));
            } else {
                (app.filter, app.table_scroll) = (text(app.fields[1]), 0);
            }
            update(window);
        }
        // WM_GETMINMAXINFO
        0x24 => {
            let limits = second as *mut [i32; 10];
            ((*limits)[6], (*limits)[7]) = if app(window).is_some_and(|app| app.small) { (240, 200) } else { (460, 420) };
        }
        // WM_TIMER
        0x113 if first == TICK => {
            let Some(app) = app(window) else { return 0 };
            app.refresh();
            ask_services(window, false);
            // Verkleinert wird weiter gemessen, aber nichts gezeichnet.
            if style(window) & 0x2000_0000 == 0 {
                update(window);
            }
        }
        0x100 => key(window, first as u32),
        // WM_SYSKEYDOWN
        0x104 if pressed(IN_MONITOR, first as u32).is_some() => key(window, first as u32),
        // WM_CONTEXTMENU, von der Tastatur kommt es ohne Ort.
        0x7b => {
            let client = size(window);
            let Some(app) = app(window) else { return 0 };
            let items = app.view(client, 0).0.items;
            let mut point = grafik::Point { x: low(second), y: high(second) };
            ScreenToClient(window, &mut point);
            let hit = if second == -1 { items.into_iter().find(|item| item.1 == app.focus).map(|item| (item.1, item.0.left + ui::GAP, item.0.bottom)) } else {
                items.into_iter().find(|item| item.0.contains(point.x, point.y)).map(|item| (item.1, point.x, point.y))
            };
            if let Some((Action::Person(id), x, y)) = hit {
                person_menu(window, id, x, y);
            }
        }
        service::ANSWERED => {
            let (Some(app), Some(new)) = (app(window), service::answered()) else { return 0 };
            app.services = Some(new);
            if app.page == SERVICES {
                update(window);
            }
        }
        service::CHANGED => {
            ask_services(window, true);
            if let Some((text, code)) = service::problem() {
                gui::trouble(window, NAME, text, code);
            }
        }
        0x200 => {
            if app(window).is_some_and(|app| app.dragging.is_some()) {
                move_moment(window, low(second));
                return 0;
            }
            let client = size(window);
            let Some(app) = app(window) else { return 0 };
            let hot = app.view(client, 0).0.items.into_iter().find(|item| item.0.contains(low(second), high(second))).map(|item| item.1);
            if app.hot != hot {
                app.hot = hot;
                TrackMouseEvent(&Track { size: size_of::<Track>() as u32, flags: 2, window, time: 0 });
                repaint(window);
            }
            let cursor = match hot {
                None | Some(Action::Select(_) | Action::Service(_)) => 32512,
                // Kreuz: Hier wählt ein Klick eine Stelle.
                Some(Action::Moment) => 32515,
                Some(_) => 32649,
            };
            SetCursor(LoadCursorW(0, cursor as *const u16));
        }
        0x2a3 => {
            if let Some(app) = app(window) {
                app.hot = None;
            }
            repaint(window);
        }
        // Auch der zweite Klick eines Doppelklicks ist einer.
        0x201 | 0x203 => {
            SetFocus(window);
            let client = size(window);
            let Some(app) = app(window) else { return 0 };
            app.keys = false;
            let hit = app.view(client, 0).0.items.into_iter().find(|item| item.0.contains(low(second), high(second))).map(|item| item.1);
            match hit {
                Some(Action::Moment) => {
                    app.dragging = curves(app, client).position(|area| area.contains(low(second), high(second)));
                    SetCapture(window);
                    move_moment(window, low(second));
                }
                // Auswählen geht sofort, ein Knopf gilt wie überall erst beim Loslassen.
                Some(Action::Service(_)) if message == 0x203 => act(window, Action::Detail),
                Some(action @ (Action::Page(_) | Action::Select(_) | Action::Fold(_) | Action::Resource(_) | Action::Service(_))) => act(window, action),
                Some(action) => {
                    app.pressed = Some(action);
                    SetCapture(window);
                }
                None => {}
            }
        }
        // WM_LBUTTONUP
        0x202 => {
            let client = size(window);
            let Some(app) = app(window) else { return 0 };
            app.dragging = None;
            let pressed = app.pressed.take();
            let hit = pressed.filter(|&pressed| app.view(client, 0).0.items.into_iter().find(|item| item.0.contains(low(second), high(second))).is_some_and(|item| item.1 == pressed));
            ReleaseCapture();
            if let Some(action) = hit {
                act(window, action);
            }
        }
        // WM_CAPTURECHANGED
        0x215 => {
            if let Some(app) = app(window) {
                (app.dragging, app.pressed) = (None, None);
            }
        }
        // WM_DROPFILES
        0x233 => {
            if let Some(file) = control::dropped(first) {
                ask_about(window, file);
                set_page(window, FILES);
            }
        }
        0x20a => wheel(window, -high(first as i64) / 2),
        _ => return DefWindowProcW(window, message, first, second),
    }
    0
}

#[bridge::export]
unsafe extern "system" fn start(_peb: u64) -> u32 {
    let (class, name) = (wide(CLASS), wide(NAME));
    let line = common::command_line();
    let wanted = line.rsplit_once(" /").map_or("", |(_, wanted)| wanted.trim());
    let page = PAGES.iter().position(|page| page.0.eq_ignore_ascii_case(wanted));
    if let Some(order) = common::argument(&line, SERVICE) {
        return service::run(order);
    }
    if let Some(name) = common::argument(&line, SIGN_OUT) {
        // Der Aufrufer erfährt nur, dass jemand Ja gesagt hat.
        let done = accounts::accounts().iter().find(|account| account.name == name).is_some_and(|account| accounts::sign_out(Some(account.id)));
        if !done {
            tell(0, "Das Abmelden ging nicht.");
        }
        return u32::from(!done);
    }
    if let Some((_, name)) = line.split_once(SWITCH) {
        return match autostart::entries().iter().find(|entry| entry.everyone && entry.name == name) {
            Some(entry) => autostart::switch(entry).err().unwrap_or(0),
            None => 2,
        };
    }
    let open = if line.contains(AGAIN) { 0 } else { FindWindowW(class.as_ptr(), null()) };
    if open != 0 {
        ShowWindow(open, 9);
        SetForegroundWindow(open);
        return 0;
    }
    let module = GetModuleHandleW(null());
    let icon = |side: i32| LoadImageW(module, 1 as *const u16, 1, side, side, 0);
    let new = Class { size: size_of::<Class>() as u32, style: 8, proc, class_extra: 0, window_extra: 0, instance: module, icon: icon(32),
        cursor: LoadCursorW(0, 32512 as *const u16), background: 0, menu: null(), name: class.as_ptr(), small_icon: icon(16) };
    RegisterClassExW(&new);
    let mut work = Rect::default();
    SystemParametersInfoW(0x30, 0, &mut work, 0);
    let (width, height) = (1040.min(work.width() - 24), 740.min(work.height() - 16));
    let (x, y) = (work.left + (work.width() - width) / 2, work.top + (work.height() - height) / 2);
    // WS_OVERLAPPEDWINDOW, WS_VISIBLE, WS_CLIPCHILDREN
    let window = CreateWindowExW(0, class.as_ptr(), name.as_ptr(), 0x12cf_0000, x, y, width, height, 0, 0, module, 0);
    if window == 0 {
        return 1;
    }
    if let Some(page) = page {
        act(window, Action::Page(page));
    }
    if wanted == "Kerne" {
        act(window, Action::AllCores);
    }
    // „/Verlauf CPU“ öffnet einen Wert davon.
    if let Some(at) = wanted.strip_prefix("Verlauf ").and_then(|name| pages::RES.iter().position(|one| *one == name)) {
        act(window, Action::Page(HISTORY));
        act(window, Action::Measure(at));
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
