// SPDX-License-Identifier: GPL-2.0-or-later
//! „Admin Center“: was ein Administrator über diesen PC wissen will, in einem Fenster. Links die Bereiche, rechts ihr Inhalt.
//! Ansehen darf jeder, was ihm der Kernel und die Dienstverwaltung zeigen. Für alles Weitere fragt NyuOS vorher nach.
#![no_std]
#![no_main]
#![allow(clippy::missing_safety_doc)]
extern crate alloc;

#[path = "../../monitor/src/accounts.rs"]
#[allow(dead_code)]
mod accounts;
#[path = "../../monitor/src/common.rs"]
mod common;
#[path = "../../speicherplatz/src/disk.rs"]
#[allow(dead_code)] // Gezählt wird nur in „Speicherplatz“.
mod disk;
mod devices;
mod events;
mod firewall;
mod flows;
mod names;
mod entries;
#[path = "../../werkzeuge/src/hive.rs"]
mod hive;
#[path = "../../einstellungen/src/hardware.rs"]
#[allow(dead_code)] // Den ganzen Bericht zeigt „Über dieses System“.
mod hardware;
mod pages;
#[path = "../../automationen/src/owner.rs"]
#[allow(dead_code)] // Eingeplant wird nur in „Automationen“.
mod owner;
#[path = "../../dienste/src/plan.rs"]
#[allow(dead_code)] // Ordner legt hier niemand an.
mod plan;
#[path = "../../monitor/src/service.rs"]
mod service;
#[path = "../../monitor/src/ui.rs"]
#[allow(dead_code)] // Kurven hat nur der Systemmonitor.
mod ui;
mod tasks;
#[path = "../../monitor/src/user.rs"]
#[allow(dead_code)]
mod user;
mod version;
#[path = "../../dienste/src/wire.rs"]
#[allow(dead_code)]
mod wire;

use accounts::Account;
use alloc::{boxed::Box, format, string::String, vec::Vec};
use client::kernel32::*;
use core::{ptr::null, sync::atomic::{AtomicU32, Ordering::Relaxed}};
use events::{Event, Row};
use grafik::{theme::*, Point, Rect};
use gui::*;
use pages::Parts;
use service::Service;
use ui::{Font, Ui, EDGE, HEAD, LEFT, SIDE};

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
    fn ClientToScreen(window: u64, point: *mut Point) -> i32;
}
#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn CreateCompatibleBitmap(dc: u64, width: i32, height: i32) -> u64;
    fn BitBlt(to: u64, x: i32, y: i32, width: i32, height: i32, from: u64, from_x: i32, from_y: i32, code: u32) -> i32;
}

const CLASS: &str = "NyuAdminCenter";
const NAME: &str = "Admin Center";
/// Name und Farbe der Bereiche
pub const PAGES: [(&str, u32); 11] = [("Übersicht", 0x2f8fe0), ("Dienste", 0x1597a5), ("Aufgabenplaner", aufgabenblatt::COLOR), ("Automationen", laufblatt::COLOR), ("Ereignisse", 0xe58a2b), ("Geräte-Manager", 0xe8628f), ("Benutzer", 0x4f6bd8), ("Firewall", regelblatt::COLOR), ("Variablen", umgebungsblatt::VARS), ("Hosts-Datei", umgebungsblatt::HOSTS), ("Registrierung", eintragsblatt::COLOR)];
/// So heißen sie auf der Befehlszeile.
const WORDS: [&str; 11] = ["übersicht", "dienste", "aufgaben", "automationen", "ereignisse", "geräte", "benutzer", "firewall", "variablen", "hosts", "registrierung"];
pub const OVERVIEW: usize = 0;
pub const SERVICES: usize = 1;
pub const TASKS: usize = 2;
pub const FLOWS: usize = 3;
pub const EVENTS: usize = 4;
pub const DEVICES: usize = 5;
pub const USERS: usize = 6;
pub const FIREWALL: usize = 7;
pub const VARIABLES: usize = 8;
pub const HOSTS: usize = 9;
pub const ENTRIES: usize = 10;
const TICK: u64 = 1;
const FIND: u64 = 2;
/// Dieselbe Datei noch einmal als Administrator: Sie erledigt nur etwas, oder sie zeigt ein eigenes Fenster.
pub const SERVICE: &str = "/dienst ";
const SIGN_OUT: &str = "/abmelden ";
const CLEAR: &str = "/leeren ";
const AGAIN: &str = "/neu ";
/// WM_COPYDATA: Diesen Bereich zeigen
const SHOW_PAGE: u64 = 0x4e79_4143;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    Page(usize),
    Back,
    /// Wichtiges, Alles, Sicherheit
    View(usize),
    Span,
    Source,
    /// Eine Zeile: Protokoll und Nummer
    Event(u32, u32),
    /// Dasselbe von einer anderen Seite aus
    Look(u32, u32),
    Raw,
    Copy,
    ToService,
    Service(u64),
    Show(u64),
    Order(service::Order),
    ServiceStart,
    ServiceFailure,
    ServiceEvents,
    Account(u32),
    Device(u64),
    /// Nach Anschluss statt nach Art
    Ports(bool),
    Search,
    /// Einschalten oder ausschalten
    Power(bool),
    /// Die Einstellungen der Netzwerkkarte
    Adapter,
    SignOut,
    Settings,
    Space,
    Elevate,
}
pub struct App {
    page: usize,
    pub admin: bool,
    pub events: Vec<Event>,
    pub rows: Vec<Row>,
    /// Die letzte Nummer, die jedes Protokoll geliefert hat
    pub last: [u32; 4],
    pub view: usize,
    pub span: usize,
    /// Leer = alle
    pub source: String,
    pub filter: String,
    pub event: Option<(u32, u32)>,
    /// Zeigt die technischen Angaben.
    pub raw: bool,
    day: u64,
    pub services: Option<Result<Vec<Service>, u32>>,
    pub service: u64,
    asked: u64,
    pub accounts: Vec<Account>,
    pub account: u32,
    pub drives: Vec<disk::Drive>,
    pub gear: Vec<devices::Gear>,
    pub device: u64,
    pub by_port: bool,
    /// Inhalt von `hardware::NAMES`
    pub names: String,
    /// Im schmalen Fenster steht nur eins da: die Bereiche, eine Liste oder etwas daraus.
    pub narrow: bool,
    sidebar: bool,
    pub detail: bool,
    scroll: i32,
    pub list_scroll: i32,
    pub side_scroll: i32,
    field: u64,
    /// Fenster mit der Seite „Firewall“, 0 = noch nie gebraucht
    firewall: u64,
    /// Ebenso der Aufgabenplaner und die Automationen
    tasks: u64,
    flows: u64,
    variables: u64,
    hosts: u64,
    entries: u64,
    pub fonts: [u64; 6],
    pub hot: Option<Action>,
    pub focus: Action,
    pub keys: bool,
    pressed: Option<Action>,
    busy: bool,
}
pub static TINT: AtomicU32 = AtomicU32::new(0);

unsafe fn app<'a>(window: u64) -> Option<&'a mut App> {
    (GetWindowLongPtrW(window, -21) as *mut App).as_mut()
}
unsafe fn font(height: i32, weight: i32, name: &str) -> u64 {
    let mut bytes = [0u8; 92];
    bytes[..4].copy_from_slice(&(-height).to_le_bytes());
    bytes[16..20].copy_from_slice(&weight.to_le_bytes());
    for (to, unit) in bytes[28..].chunks_exact_mut(2).zip(name.encode_utf16()) {
        to.copy_from_slice(&unit.to_le_bytes());
    }
    CreateFontIndirectW(bytes.as_ptr())
}
unsafe fn tell(window: u64, text: &str) {
    MessageBoxW(window, wide(text).as_ptr(), wide(NAME).as_ptr(), 0x30);
}
pub fn chosen_service(app: &App) -> Option<&Service> {
    app.services.as_ref()?.as_ref().ok()?.iter().find(|service| service.key == app.service)
}
pub fn has_service(app: &App, name: &str) -> bool {
    matches!(&app.services, Some(Ok(all)) if all.iter().any(|service| service.name.eq_ignore_ascii_case(name)))
}

/// Die Striche im Zeichen eines Bereichs
fn lines(page: usize) -> &'static [&'static [(i32, i32)]] {
    match page {
        OVERVIEW => &[&[(20, 90), (50, 90), (70, 40), (100, 130), (120, 90), (150, 90)]],
        SERVICES => &[&[(85, 64), (70, 70), (64, 85), (70, 100), (85, 106), (100, 100), (106, 85), (100, 70), (85, 64)], &[(85, 30), (85, 44)], &[(85, 126), (85, 140)],
            &[(30, 85), (44, 85)], &[(126, 85), (140, 85)], &[(46, 46), (56, 56)], &[(114, 114), (124, 124)], &[(124, 46), (114, 56)], &[(56, 114), (46, 124)]],
        EVENTS => &[&[(35, 45), (135, 45)], &[(35, 85), (135, 85)], &[(35, 125), (95, 125)]],
        DEVICES => &[&[(50, 50), (120, 50), (120, 120), (50, 120), (50, 50)], &[(70, 28), (70, 50)], &[(100, 28), (100, 50)], &[(70, 120), (70, 142)], &[(100, 120), (100, 142)],
            &[(28, 70), (50, 70)], &[(28, 100), (50, 100)], &[(120, 70), (142, 70)], &[(120, 100), (142, 100)]],
        TASKS => &[&[(85, 36), (119, 50), (134, 85), (119, 120), (85, 134), (51, 120), (36, 85), (51, 50), (85, 36)], &[(85, 60), (85, 88), (104, 98)]],
        VARIABLES => &[&[(124, 41), (46, 129)], &[(53, 38), (68, 53), (53, 68), (38, 53), (53, 38)], &[(117, 102), (132, 117), (117, 132), (102, 117), (117, 102)]],
        HOSTS => &[&[(32, 48), (138, 48)], &[(32, 85), (70, 85)], &[(88, 72), (101, 85), (88, 98)], &[(112, 85), (138, 85)], &[(32, 122), (138, 122)]],
        ENTRIES => &[&[(42, 38), (42, 132)], &[(42, 60), (80, 60)], &[(42, 110), (80, 110)], &[(100, 40), (114, 46), (120, 60), (114, 74), (100, 80), (86, 74), (80, 60), (86, 46), (100, 40)],
            &[(100, 90), (114, 96), (120, 110), (114, 124), (100, 130), (86, 124), (80, 110), (86, 96), (100, 90)]],
        FLOWS => &[&[(30, 122), (67, 85), (94, 112), (142, 58)]],
        FIREWALL => &[&[(63, 28), (107, 28), (107, 62), (63, 62), (63, 28)], &[(85, 62), (85, 106)], &[(45, 106), (45, 84), (125, 84), (125, 106)], &[(24, 106), (66, 106), (66, 140), (24, 140), (24, 106)],
            &[(104, 106), (146, 106), (146, 140), (104, 140), (104, 106)]],
        _ => &[&[(85, 45), (68, 52), (61, 68), (68, 84), (85, 91), (102, 84), (109, 68), (102, 52), (85, 45)],
            &[(46, 134), (52, 116), (66, 104), (85, 100), (104, 104), (118, 116), (124, 134)]],
    }
}

impl App {
    /// Beschreibt das ganze Fenster und zeichnet es, wenn `dc` nicht 0 ist. Dazu kommt, wie weit sich die Seite schieben lässt.
    fn view(&self, client: Rect, dc: u64) -> (Ui<'_>, Parts, i32) {
        let (mut ui, mut parts) = (Ui::new(self, dc, client), Parts::default());
        if self.narrow {
            ui.fill(client, CANVAS);
        } else {
            ui.sheet(SIDE);
        }
        if self.narrow && self.sidebar {
            self.draw_sidebar(&mut ui);
            return (ui, parts, 0);
        }
        let edge = if self.narrow { EDGE - 12 } else { EDGE };
        (ui.left, ui.right, ui.y) = (if self.narrow { edge } else { SIDE + edge }, client.right - edge, HEAD - self.scroll);
        match self.page {
            OVERVIEW => pages::overview(&mut ui, self),
            SERVICES => pages::services(&mut ui, self, &mut parts),
            EVENTS => events::page(&mut ui, self, &mut parts),
            DEVICES => devices::page(&mut ui, self, &mut parts),
            // Die malen ihr eigenes Fenster darüber.
            FIREWALL | TASKS | FLOWS | VARIABLES | HOSTS | ENTRIES => {}
            _ => pages::users(&mut ui, self, &mut parts),
        }
        // Listen enden etwas tiefer als eine Seite zum Schieben.
        let most = (ui.y + self.scroll + if parts.list.is_some() || parts.side.is_some() { 12 } else { EDGE } - client.bottom).max(0);
        if !self.narrow {
            ui.end_sheet(SIDE);
            self.draw_sidebar(&mut ui);
        }
        (ui, parts, most)
    }
    fn draw_sidebar(&self, ui: &mut Ui) {
        let width = if self.narrow { ui.client.right } else { SIDE };
        ui.fill(Rect::new(0, 0, width, ui.client.bottom), FRAME);
        ui.items.retain(|item| item.0.left >= width);
        ui.write(Font::Label, Rect::sized(22, 16, width - 40, 22), MUTED, "Dieses Gerät", LEFT);
        // In einem niedrigen Fenster rücken sie zusammen.
        let step = ((ui.client.bottom - 48) / PAGES.len() as i32).clamp(30, 42);
        for (page, (name, color)) in PAGES.into_iter().enumerate() {
            let area = Rect::sized(12, 44 + step * page as i32, width - 24, step - 4);
            let action = Action::Page(page);
            ui.item(area, action);
            let here = page == self.page && !self.narrow;
            ui.place(&area, action, here);
            ui.sign(area.left + 10, area.top + (area.height() - 24) / 2, color, lines(page));
            ui.label(&area, area.left + 44, area.right - 6, name, "");
        }
    }
    /// Die Zeilen der Liste dieser Seite, von oben nach unten
    fn lines(&self) -> Vec<Action> {
        match (self.page, &self.services) {
            (EVENTS, _) if self.view != events::SAFETY || self.admin => self.rows.iter().map(|row| Action::Event(row.key.0, row.key.1)).collect(),
            (SERVICES, Some(Ok(all))) => {
                let wanted = self.filter.trim().to_lowercase();
                all.iter().filter(|service| pages::fits(service, &wanted)).map(|service| Action::Service(service.key)).collect()
            }
            (DEVICES, _) => devices::rows(self),
            (USERS, _) => self.accounts.iter().map(|account| Action::Account(account.id)).collect(),
            _ => Vec::new(),
        }
    }
    fn chosen(&self) -> Option<Action> {
        match self.page {
            EVENTS => self.event.map(|(channel, number)| Action::Event(channel, number)),
            SERVICES => Some(Action::Service(self.service)),
            DEVICES => Some(Action::Device(self.device)),
            USERS => Some(Action::Account(self.account)),
            _ => None,
        }
    }
    /// Ist nichts mehr gewählt, was es noch gibt, gilt die erste Zeile.
    fn settle(&mut self) {
        let all = self.lines();
        if self.chosen().is_some_and(|chosen| !all.contains(&chosen)) {
            self.pick(all.first().copied());
        }
    }
    fn pick(&mut self, line: Option<Action>) {
        match line {
            Some(Action::Event(channel, number)) => (self.raw, self.event) = (self.raw && self.event == Some((channel, number)), Some((channel, number))),
            Some(Action::Service(key)) => self.service = key,
            Some(Action::Account(id)) => self.account = id,
            Some(Action::Device(key)) => (self.raw, self.device) = (self.raw && self.device == key, key),
            _ => {}
        }
        self.side_scroll = 0;
    }
    /// Schiebt die Liste so weit, dass die gewählte Zeile zu sehen ist.
    fn show_chosen(&mut self, client: Rect) {
        let Some(chosen) = self.chosen() else { return };
        // Ganz oben und ohne Rand liegt jede Zeile dort, wo sie ohne Schieben läge.
        let tall = Rect { bottom: 1_000_000, ..client };
        let old = core::mem::take(&mut self.list_scroll);
        let (top, bottom, start) = {
            let (ui, parts, _) = self.view(tall, 0);
            let Some((list, _)) = parts.list else { return };
            let Some(item) = ui.items.iter().find(|item| item.1 == chosen) else { return };
            (item.0.top - list.top, item.0.bottom - list.top, list.top)
        };
        let height = client.bottom - EDGE + 8 - start;
        // Die Überschrift des Tags darüber soll auch zu sehen sein.
        self.list_scroll = old.clamp((bottom - height).max(0), (top - events::DAYLINE).max(0).max(bottom - height));
    }
    unsafe fn set_page(&mut self, page: usize) {
        if self.page != page {
            SetWindowTextW(self.field, wide("").as_ptr());
            self.filter.clear();
        }
        (self.page, self.sidebar, self.detail, self.scroll, self.list_scroll, self.side_scroll) = (page, false, false, 0, 0, 0);
        match page {
            OVERVIEW => self.drives = disk::drives(),
            DEVICES => devices::load(self),
            USERS => self.accounts = accounts::accounts(),
            _ => {}
        }
        events::arrange(self);
        self.settle();
    }
    /// Zeigt einen Eintrag dort, wo er zu sehen ist.
    unsafe fn look(&mut self, channel: u32, number: u32) {
        let Some(event) = self.events.iter().find(|event| (event.channel, event.entry.number) == (channel, number)) else { return };
        let (important, age) = (event.is_important(), events::day(events::now()).saturating_sub(events::day(event.entry.time)));
        self.view = if channel == ereignisse::SECURITY { events::SAFETY } else if important { events::IMPORTANT } else { events::ALL };
        self.span = if age < 7 { 1 } else { events::SPANS.len() - 1 };
        self.source.clear();
        self.raw = false;
        self.set_page(EVENTS);
        self.event = Some((channel, number));
        events::arrange(self);
        self.detail = self.narrow;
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
/// Nach jeder Änderung: Grenzen prüfen, Suchfeld schieben, neu zeichnen
unsafe fn update(window: u64) {
    let client = size(window);
    let Some(app) = app(window) else { return };
    app.narrow = client.right < ui::NARROW;
    let (field, parts, most) = {
        let (ui, parts, most) = app.view(client, 0);
        (ui.field, parts, most)
    };
    let room = |part: Option<(Rect, i32)>| part.map_or(0, |(area, height)| (height - area.height()).max(0));
    let moved = app.scroll - app.scroll.clamp(0, most);
    app.scroll -= moved;
    app.list_scroll = app.list_scroll.clamp(0, room(parts.list));
    app.side_scroll = app.side_scroll.clamp(0, room(parts.side));
    if field.is_none() && GetFocus() == app.field {
        SetFocus(window); // Sonst blinkt der Strich weiter.
    }
    let area = field.unwrap_or_default();
    // SWP_NOZORDER, SWP_NOACTIVATE, dazu zeigen oder verstecken
    SetWindowPos(app.field, 0, area.left, area.top + moved, area.width(), area.height(), if field.is_some() { 0x54 } else { 0x97 });
    // Firewall, Aufgabenplaner und Automationen malen auch den Rand rechts und unten, damit das Gewählte neben der Fläche stehen kann.
    let is_seen = !(app.narrow && app.sidebar);
    let place = Rect { left: if app.narrow { 0 } else { SIDE }, ..client };
    let page = app.page;
    for (guest, own, open) in [(&mut app.firewall, FIREWALL, firewall::open as unsafe fn(u64, Rect) -> u64), (&mut app.tasks, TASKS, tasks::open), (&mut app.flows, FLOWS, flows::open),
        (&mut app.variables, VARIABLES, names::open_variables), (&mut app.hosts, HOSTS, names::open_hosts), (&mut app.entries, ENTRIES, entries::open)] {
        let shows = page == own && is_seen;
        if shows && *guest == 0 {
            *guest = open(window, place);
            SetFocus(*guest);
        }
        if *guest != 0 {
            SetWindowPos(*guest, 0, place.left, place.top, place.width(), place.height(), if shows { 0x54 } else { 0x97 });
        }
    }
    repaint(window);
}
/// Menü an dieser Stelle. Zurück kommt die gewählte Zeile, ein leerer Name ist ein Strich.
unsafe fn popup(window: u64, x: i32, y: i32, all: &[(&str, bool)]) -> Option<usize> {
    let menu = CreatePopupMenu();
    for (i, (text, on)) in all.iter().enumerate() {
        AppendMenuW(menu, if text.is_empty() { 0x800 } else if *on { 8 } else { 0 }, i as u64 + 1, wide(text).as_ptr());
    }
    let mut point = Point { x, y };
    ClientToScreen(window, &mut point);
    // TPM_RETURNCMD, TPM_NONOTIFY
    let chosen = TrackPopupMenu(menu, 0x180, point.x, point.y, 0, window, null());
    DestroyMenu(menu);
    (chosen > 0).then(|| chosen as usize - 1)
}
/// Menü unter dem Knopf, der es öffnet
unsafe fn choose(window: u64, action: Action, all: &[(&str, bool)]) -> Option<usize> {
    let place = {
        let app = app(window)?;
        app.view(size(window), 0).0.items.iter().find(|item| item.1 == action)?.0
    };
    popup(window, place.left, place.bottom + 4, all)
}
unsafe fn ask_services(window: u64, now: bool) {
    let Some(app) = app(window) else { return };
    let clock = GetTickCount64();
    let wanted = matches!(app.page, OVERVIEW | SERVICES) || app.services.is_none();
    if now || wanted && clock - app.asked >= 2000 {
        app.asked = clock;
        service::refresh(window);
    }
}
unsafe fn sure(window: u64, text: &str) -> bool {
    // MB_YESNO, MB_ICONWARNING, MB_DEFBUTTON2
    MessageBoxW(window, wide(text).as_ptr(), wide(NAME).as_ptr(), 0x134) == 6
}
/// Nur einmal zugleich: Solange eine Frage offen ist, kommt keine zweite.
unsafe fn alone(window: u64, work: impl FnOnce()) {
    if app(window).is_some_and(|app| !core::mem::replace(&mut app.busy, true)) {
        work();
        if let Some(app) = app(window) {
            app.busy = false;
        }
    }
}
unsafe fn clear(window: u64) {
    let Some(view) = app(window).map(|app| app.view) else { return };
    alone(window, || {
        if !sure(window, &events::question(view)) {
            return;
        }
        let done = if user::is_admin() { events::clear(view) } else { common::elevated(window, &format!("{CLEAR}{view}"), 5000).is_none_or(|code| code == 0) };
        if !done {
            tell(window, "Das Protokoll ließ sich nicht leeren.");
        }
    });
    tick(window);
}
unsafe fn sign_out(window: u64) {
    let Some((name, id, own)) = app(window).and_then(|app| app.accounts.iter().find(|one| one.id == app.account).map(|one| (one.name.clone(), one.id, one.here))) else { return };
    alone(window, || {
        if sure(window, &accounts::question(&name, own)) {
            let done = if own { accounts::sign_out(None) } else if user::is_admin() { accounts::sign_out(Some(id)) } else {
                common::as_admin(window, &format!("{SIGN_OUT}{name}"), true)
            };
            if !done {
                tell(window, "Das Abmelden ging nicht.");
            }
        }
    });
}
unsafe fn act(window: u64, action: Action) {
    let Some(app) = app(window) else { return };
    match action {
        Action::Page(page) => app.set_page(page),
        Action::Back if app.detail => app.detail = false,
        Action::Back => app.sidebar = true,
        Action::View(view) => {
            (app.view, app.source, app.list_scroll, app.raw) = (view, String::new(), 0, false);
            events::arrange(app);
        }
        Action::Span => {
            let all = events::SPANS.map(|span| (span.0, span.0 == events::SPANS[app.span].0));
            if let Some(span) = choose(window, action, &all) {
                (app.span, app.list_scroll) = (span, 0);
                events::arrange(app);
            }
        }
        Action::Source => {
            let all = events::sources(app);
            let shown: Vec<(&str, bool)> = [(events::EVERY, app.source.is_empty())].into_iter().chain(all.iter().map(|name| (&name[..], *name == app.source))).collect();
            if let Some(at) = choose(window, action, &shown) {
                (app.source, app.list_scroll) = (if at == 0 { String::new() } else { all[at - 1].clone() }, 0);
                events::arrange(app);
            }
        }
        Action::Event(..) | Action::Service(_) | Action::Account(_) | Action::Device(_) => {
            app.pick(Some(action));
            app.detail = app.narrow;
        }
        Action::Look(channel, number) => {
            app.look(channel, number);
            app.show_chosen(size(window));
        }
        Action::Raw => (app.raw, app.side_scroll) = (!app.raw, 0),
        Action::Copy => {
            let text = if app.page == DEVICES { devices::copied(app) } else { events::copied(app) };
            if text.is_none_or(|text| !common::copy(window, &text)) {
                tell(window, "Das Kopieren ging nicht.");
            }
        }
        Action::ToService => {
            let name = events::chosen(app).and_then(|row| app.events[row.events[0]].service.clone()).unwrap_or_default();
            let key = match &app.services {
                Some(Ok(all)) => all.iter().find(|service| service.name.eq_ignore_ascii_case(&name)).map(|service| service.key),
                _ => None,
            };
            key.into_iter().for_each(|key| act(window, Action::Show(key)));
        }
        Action::Show(key) => {
            app.set_page(SERVICES);
            (app.service, app.detail) = (key, app.narrow);
            app.show_chosen(size(window));
        }
        Action::Order(order) => {
            if let Some(service) = chosen_service(app) {
                service::change(window, &service.name, order);
            }
        }
        Action::ServiceStart | Action::ServiceFailure => {
            let start = action == Action::ServiceStart;
            let all: &[(&str, service::Order)] = if start { &service::KINDS } else { &service::FAILURES };
            let Some((name, now)) = chosen_service(app).map(|service| (service.name.clone(), if start { service.start() } else { service.failure() })) else { return };
            let shown: Vec<_> = all.iter().map(|one| (one.0, one.0 == now)).collect();
            if let Some(&(_, order)) = choose(window, action, &shown).and_then(|i| all.get(i)) {
                service::change(window, &name, order);
            }
        }
        Action::ServiceEvents => {
            let Some(name) = chosen_service(app).map(|service| service.display.clone()) else { return };
            (app.view, app.span, app.source) = (events::ALL, events::SPANS.len() - 1, name);
            app.set_page(EVENTS);
        }
        Action::Ports(by_port) => {
            (app.by_port, app.list_scroll) = (by_port, 0);
            app.show_chosen(size(window));
        }
        Action::Search | Action::Power(_) => {
            let (key, wish) = match action {
                Action::Power(on) => (app.device, if on { nt::device::GEAR_TURN_ON } else { nt::device::GEAR_TURN_OFF }),
                _ => (0, nt::device::GEAR_SEARCH),
            };
            // Bis zur Antwort kommt keine zweite Frage.
            if !core::mem::replace(&mut app.busy, true) && !devices::change(window, key, wish) {
                app.busy = false;
                tell(window, "Das ging gerade nicht. Versuch es gleich noch einmal.");
            }
        }
        Action::Adapter => drop(disk::open(r"C:\Programme\Einstellungen.exe", "ncpa.cpl")),
        Action::SignOut => return sign_out(window),
        Action::Settings => drop(disk::open(r"C:\Programme\Einstellungen.exe", "ms-settings:signinoptions")),
        Action::Space => drop(disk::open(r"C:\Programme\Speicherplatz.exe", "")),
        Action::Elevate => {
            let page = app.page;
            if common::as_admin(window, &format!("{AGAIN}/{}{}", WORDS[page], match page { EVENTS => " sicherheit".into(), ENTRIES => entries::argument(), _ => String::new() }), false) {
                DestroyWindow(window);
                return;
            }
        }
    }
    if matches!(action, Action::Page(_) | Action::Show(_)) {
        ask_services(window, true);
    }
    update(window);
}
/// Einmal in der Sekunde: Was ist dazugekommen?
unsafe fn tick(window: u64) {
    let Some(app) = app(window) else { return };
    // Ein offenes Menü gehört zu dem, was gerade zu sehen ist.
    let today = events::day(events::now());
    let new = events::refresh(app);
    if new || app.day != today {
        app.day = today;
        events::arrange(app);
        // Verkleinert gibt es nichts zu zeichnen.
        if GetWindowLongPtrW(window, -16) & 0x2000_0000 == 0 {
            update(window);
        }
    }
    ask_services(window, false);
}
unsafe fn context(window: u64, x: i32, y: i32) {
    if app(window).is_none_or(|app| app.page != EVENTS || app.rows.is_empty()) {
        return;
    }
    match popup(window, x, y, &[(&format!("Kopieren\t{}", client::shortcuts::fixed("Strg+C")), false), ("", false), ("Protokoll leeren …", false)]) {
        Some(0) => act(window, Action::Copy),
        Some(2) => clear(window),
        _ => {}
    }
}
unsafe fn key(window: u64, code: u32) {
    let client = size(window);
    let Some(app) = app(window) else { return };
    let control = GetKeyState(0x11) < 0;
    match code {
        0x46 if control => {
            SetFocus(app.field);
            SendMessageW(app.field, 0xb1, 0, -1); // EM_SETSEL
            return;
        }
        0x43 if control && matches!(app.page, EVENTS | DEVICES) => return act(window, Action::Copy),
        0x74 if app.page == DEVICES => return act(window, Action::Search),
        0x74 => {
            ask_services(window, true);
            return tick(window);
        }
        0x1b if app.narrow && !app.sidebar => return act(window, Action::Back),
        _ => {}
    }
    // In einer Liste wandern die Pfeile von Zeile zu Zeile.
    let lines = app.lines();
    if let (Some(at), 0x21..=0x24 | 0x26 | 0x28) = (lines.iter().position(|&line| line == app.focus), code) {
        let last = lines.len() - 1;
        let at = match code {
            0x21 => at.saturating_sub(8),
            0x22 => at + 8,
            0x23 => last,
            0x24 => 0,
            0x26 => at.saturating_sub(1),
            _ => at + 1,
        }.min(last);
        (app.keys, app.focus) = (true, lines[at]);
        app.pick(Some(lines[at]));
        app.show_chosen(client);
        return update(window);
    }
    let mut items = app.view(client, 0).0.items;
    let seen = items.iter().any(|item| item.1 == app.focus);
    // Von einer Liste reicht mit der Tabulatortaste eine Zeile, die übrigen kommen mit den Pfeilen.
    let chosen = app.chosen();
    items.retain(|item| !matches!(item.1, Action::Event(..) | Action::Service(_) | Action::Account(_) | Action::Device(_)) || Some(item.1) == chosen);
    if items.is_empty() {
        return;
    }
    let count = items.len() as i32;
    let at = items.iter().position(|item| item.1 == app.focus).unwrap_or(0) as i32;
    let next = match code {
        0x09 => (at + if GetKeyState(0x10) < 0 { -1 } else { 1 }).rem_euclid(count),
        0x25 | 0x26 => (at - 1).max(0),
        0x27 | 0x28 => (at + 1).min(count - 1),
        0x0d | 0x20 if seen => return act(window, app.focus),
        _ => return,
    };
    let (area, action) = items[if app.keys { next } else { at } as usize];
    (app.keys, app.focus) = (true, action);
    if app.page == OVERVIEW && area.left >= SIDE {
        app.scroll += if area.top < HEAD { area.top - HEAD } else { (area.bottom + 30 - client.bottom).max(0) };
    }
    update(window);
}
/// Tasten im Suchfeld, die dem Fenster gehören
unsafe fn field_key(window: u64, code: u64) -> bool {
    let Some(app) = app(window) else { return false };
    if !matches!(code, 0x1b | 0x09 | 0x0d | 0x28) {
        return false;
    }
    if code == 0x1b {
        SetWindowTextW(app.field, wide("").as_ptr());
    }
    (app.keys, app.focus) = (true, app.chosen().filter(|chosen| app.lines().contains(chosen)).unwrap_or(Action::Page(app.page)));
    SetFocus(window);
    update(window);
    true
}
unsafe fn create(window: u64) {
    // WS_CHILD, WS_CLIPSIBLINGS, WS_TABSTOP, ES_AUTOHSCROLL
    let field = CreateWindowExW(0x200, wide("EDIT").as_ptr(), null(), 0x4401_0080, 0, 0, 10, 10, window, FIND, 0, 0);
    SendMessageW(field, 0x30, GetStockObject(17), 0);
    SendMessageW(field, 0xc5, 60, 0);
    SendMessageW(field, 0x1501, 1, wide("Suchen").as_ptr() as i64);
    let new = App { page: OVERVIEW, admin: user::is_admin(), events: Vec::new(), rows: Vec::new(), last: [0; 4], view: events::IMPORTANT, span: 1, source: String::new(), filter: String::new(),
        event: None, raw: false, day: 0, services: None, service: 0, asked: 0, accounts: Vec::new(), account: 0, drives: Vec::new(), gear: Vec::new(), device: 0, by_port: false, names: String::new(), narrow: false, sidebar: false, detail: false, scroll: 0,
        list_scroll: 0, side_scroll: 0, field, firewall: 0, tasks: 0, flows: 0, variables: 0, hosts: 0, entries: 0, hot: None, focus: Action::Page(OVERVIEW), keys: false, pressed: None, busy: false,
        fonts: [font(15, 600, ""), font(20, 600, ""), font(22, 600, ""), font(13, 600, ""), font(12, 400, ""), font(13, 400, "Consolas")] };
    SetWindowLongPtrW(window, -21, Box::into_raw(Box::new(new)) as i64);
    if let Some(app) = app(window) {
        app.set_page(OVERVIEW);
    }
    service::refresh(window);
    tick(window);
    SetTimer(window, TICK, 1000, 0);
}
/// Zeigt, was auf der Befehlszeile steht: einen Bereich, bei den Ereignissen auch gleich die Auswahl.
unsafe fn open(window: u64, wanted: &str) {
    let mut words = wanted.split_whitespace();
    let Some(page) = words.next().and_then(|word| WORDS.iter().position(|one| *one == word)) else { return };
    act(window, Action::Page(page));
    let view = words.next().and_then(|word| events::VIEWS.iter().position(|view| view.to_lowercase() == word));
    if let (EVENTS, Some(view)) = (page, view) {
        act(window, Action::View(view));
    }
}
#[bridge::callback]
unsafe extern "system" fn proc(window: u64, message: u32, first: u64, second: i64) -> i64 {
    let (x, y) = (low(second), high(second));
    match message {
        0x1 => create(window),
        0x2 => PostQuitMessage(0),
        // WM_SIZE, 1 = verkleinert
        0x5 if first != 1 => update(window),
        0x1a | 0x7e => update(window),
        0xf => paint(window),
        0x14 => return 1,
        // WM_COMMAND: Im Suchfeld steht etwas anderes.
        0x111 if first >> 16 == 0x300 => {
            let Some(app) = app(window) else { return 0 };
            (app.filter, app.list_scroll) = (String::from_utf16_lossy(&window_text(app.field)), 0);
            events::arrange(app);
            app.settle();
            update(window);
        }
        // WM_COPYDATA: Ein zweiter Aufruf will hier etwas zeigen.
        0x4a => {
            let [kind, length, data] = (second as *const [u64; 3]).read();
            if kind != SHOW_PAGE || length as u32 != 4 {
                return 0;
            }
            let page = (data as *const u32).read_unaligned() as usize;
            if page < PAGES.len() {
                act(window, Action::Page(page));
            }
            return 1;
        }
        // WM_GETMINMAXINFO
        0x24 => {
            let limits = second as *mut [i32; 10];
            ((*limits)[6], (*limits)[7]) = (460, 420);
        }
        // WM_TIMER
        0x113 if first == TICK => tick(window),
        0x100 => key(window, first as u32),
        // WM_CONTEXTMENU, von der Tastatur kommt es ohne Ort.
        0x7b => {
            let client = size(window);
            let Some(app) = app(window) else { return 0 };
            let items = app.view(client, 0).0.items;
            let mut point = Point { x, y };
            ScreenToClient(window, &mut point);
            let hit = if second == -1 { items.into_iter().find(|item| Some(item.1) == app.chosen()).map(|item| (item.1, item.0.left + 40, item.0.bottom)) } else {
                items.into_iter().find(|item| item.0.contains(point.x, point.y)).map(|item| (item.1, point.x, point.y))
            };
            if let Some((line @ Action::Event(..), x, y)) = hit {
                app.pick(Some(line));
                update(window);
                context(window, x, y);
            }
        }
        service::ANSWERED => {
            let (Some(app), Some(new)) = (app(window), service::answered()) else { return 0 };
            app.services = Some(new);
            if app.page == SERVICES {
                app.settle();
            }
            if app.page != USERS {
                update(window);
            }
        }
        firewall::LEAVE => act(window, Action::Back),
        tasks::ELEVATE => act(window, Action::Elevate),
        devices::ANSWERED => {
            let Some(app) = app(window) else { return 0 };
            app.busy = false;
            devices::load(app);
            app.settle();
            update(window);
            if let Some(text) = devices::problem(first as u32) {
                tell(window, text);
            }
        }
        service::CHANGED => {
            ask_services(window, true);
            if let Some((text, code)) = service::problem() {
                gui::trouble(window, NAME, text, code);
            }
        }
        0x200 => {
            let client = size(window);
            let Some(app) = app(window) else { return 0 };
            let hot = app.view(client, 0).0.items.into_iter().find(|item| item.0.contains(x, y)).map(|item| item.1);
            if app.hot != hot {
                app.hot = hot;
                TrackMouseEvent(&Track { size: size_of::<Track>() as u32, flags: 2, window, time: 0 });
                repaint(window);
            }
            let hand = !matches!(hot, None | Some(Action::Event(..) | Action::Service(_) | Action::Account(_) | Action::Device(_)));
            SetCursor(LoadCursorW(0, if hand { 32649 } else { 32512 } as *const u16));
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
            let hit = app.view(client, 0).0.items.into_iter().find(|item| item.0.contains(x, y)).map(|item| item.1);
            match hit {
                // Auswählen geht sofort, ein Knopf gilt wie überall erst beim Loslassen.
                Some(action @ (Action::Page(_) | Action::View(_) | Action::Event(..) | Action::Service(_) | Action::Account(_) | Action::Device(_) | Action::Ports(_))) => {
                    app.focus = action;
                    act(window, action);
                }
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
            let pressed = app.pressed.take();
            let hit = pressed.filter(|&pressed| app.view(client, 0).0.items.into_iter().find(|item| item.0.contains(x, y)).is_some_and(|item| item.1 == pressed));
            ReleaseCapture();
            if let Some(action) = hit {
                app.focus = action;
                act(window, action);
            }
        }
        // WM_CAPTURECHANGED
        0x215 => {
            if let Some(app) = app(window) {
                app.pressed = None;
            }
        }
        0x20a => {
            let (client, mut point) = (size(window), Point { x, y });
            ScreenToClient(window, &mut point);
            let Some(app) = app(window) else { return 0 };
            let parts = app.view(client, 0).1;
            let by = -high(first as i64) / 2;
            let over = |part: Option<(Rect, i32)>| part.is_some_and(|(area, height)| area.contains(point.x, point.y) && height > area.height());
            if over(parts.list) { app.list_scroll += by } else if over(parts.side) { app.side_scroll += by } else { app.scroll += by }
            update(window);
        }
        _ => return DefWindowProcW(window, message, first, second),
    }
    0
}

#[bridge::export]
unsafe extern "system" fn start(_peb: u64) -> u32 {
    let (class, name) = (wide(CLASS), wide(NAME));
    let line = common::command_line();
    if let Some(order) = common::argument(&line, SERVICE) {
        return service::run(order);
    }
    if let Some(view) = common::argument(&line, CLEAR) {
        return u32::from(!view.trim().parse().is_ok_and(events::clear));
    }
    if let Some(name) = common::argument(&line, SIGN_OUT) {
        // Der Aufrufer erfährt nur, dass jemand Ja gesagt hat.
        let done = accounts::accounts().iter().find(|account| account.name == name).is_some_and(|account| accounts::sign_out(Some(account.id)));
        if !done {
            tell(0, "Das Abmelden ging nicht.");
        }
        return u32::from(!done);
    }
    let again = common::argument(&line, AGAIN);
    let plain = again.or(common::argument(&line, "")).unwrap_or("").trim();
    let mut path = [0u16; 1024];
    let length = GetModuleFileNameW(0, path.as_mut_ptr(), 1023) as usize;
    let own = String::from_utf16_lossy(&path[..length]).to_lowercase();
    if own.ends_with(r"\regedit.exe") {
        return match entries::regedit(plain) {
            Some((true, file)) if !file.is_empty() => entries::silent(file),
            // Das Fenster gehört dem Admin Center unter seinem eigenen Namen.
            Some((_, file)) => u32::from(!disk::open(r"C:\Programme\Admin Center.exe", &if file.is_empty() { format!("/{}", WORDS[ENTRIES]) } else { format!("/{} \"{}\"", WORDS[ENTRIES], rahmen::files::full(file)) })),
            None => {
                tell(0, "Diesen Schalter kennt regedit unter NyuOS nicht. Zum Sichern gibt es „reg export“.");
                1
            }
        };
    }
    // Eine Registrierungsdatei bekommt immer ein eigenes Fenster. So kann kein anderes Programm sie in einem austauschen, das schon offen ist.
    let file = plain.strip_prefix("/registrierung ").or(Some(plain).filter(|plain| plain.trim_matches('"').to_lowercase().ends_with(".reg"))).map(|file| file.trim().trim_matches('"')).filter(|file| !file.is_empty());
    let rest = if file.is_some() { format!("/{}", WORDS[ENTRIES]) } else { plain.trim_matches('"').to_lowercase() };
    entries::set_file(file.unwrap_or(""));
    let asked = rest.trim_start_matches('/').split(' ').next().is_some_and(|word| WORDS.contains(&word));
    // Unter dem Namen aus Windows geht es gleich zu den Ereignissen, wenn nichts anderes dabeisteht. Die übrigen heißen wie die Konsolen dort.
    let console = rest.rsplit('\\').next().unwrap_or("").trim_end_matches(".msc");
    let wanted = match console {
        _ if own.ends_with(r"\eventvwr.exe") && !asked => WORDS[EVENTS],
        "eventvwr" => WORDS[EVENTS],
        "services" => WORDS[SERVICES],
        "lusrmgr" => WORDS[USERS],
        "devmgmt" => WORDS[DEVICES],
        "taskschd" => WORDS[TASKS],
        "wf" | "firewall.cpl" => WORDS[FIREWALL],
        _ if rest.ends_with(".msc") => {
            tell(0, "Diese Konsole gibt es unter NyuOS nicht.");
            return 1;
        }
        _ => rest.trim_start_matches('/'),
    };
    let open = if again.is_some() || file.is_some() { 0 } else { FindWindowW(class.as_ptr(), null()) };
    if open != 0 {
        ShowWindow(open, 9);
        SetForegroundWindow(open);
        if let Some(page) = WORDS.iter().position(|word| wanted.split(' ').next() == Some(word)) {
            let number = page as u32;
            SendMessageW(open, 0x4a, 0, &[SHOW_PAGE, 4, &raw const number as u64] as *const _ as i64);
        }
        return 0;
    }
    let module = GetModuleHandleW(null());
    let icon = |side: i32| LoadImageW(module, 1 as *const u16, 1, side, side, 0);
    let new = Class { size: size_of::<Class>() as u32, style: 8, proc, class_extra: 0, window_extra: 0, instance: module, icon: icon(32),
        cursor: LoadCursorW(0, 32512 as *const u16), background: 0, menu: null(), name: class.as_ptr(), small_icon: icon(16) };
    RegisterClassExW(&new);
    let mut work = Rect::default();
    SystemParametersInfoW(0x30, 0, &mut work, 0);
    // Auf einem großen Bildschirm passt bei Firewall, Aufgabenplaner und Automationen das Gewählte neben die Liste.
    let size = if work.width() >= 1500 { (1240, 780) } else { (960, 680) };
    let (width, height) = (size.0.min(work.width() - 24), size.1.min(work.height() - 16));
    let (x, y) = (work.left + (work.width() - width) / 2, work.top + (work.height() - height) / 2);
    // WS_OVERLAPPEDWINDOW, WS_VISIBLE, WS_CLIPCHILDREN
    let window = CreateWindowExW(0, class.as_ptr(), name.as_ptr(), 0x12cf_0000, x, y, width, height, 0, 0, module, 0);
    if window == 0 {
        return 1;
    }
    self::open(window, wanted);
    let mut message = [0; 6];
    while GetMessageW(&mut message, 0, 0, 0) > 0 {
        if message[1] as u32 == 0x100 && app(window).is_some_and(|app| app.field == message[0]) && field_key(window, message[2]) {
            continue;
        }
        TranslateMessage(&message);
        DispatchMessageW(&message);
    }
    0
}
