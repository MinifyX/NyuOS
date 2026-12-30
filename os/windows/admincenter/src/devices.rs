// SPDX-License-Identifier: GPL-2.0-or-later
//! Geräte-Manager: alle Geräte nach Art oder Anschluss. Was keinen Treiber hat oder ausgeschaltet ist, steht oben.
//! Namen und Angaben kommen aus derselben Quelle wie „Über dieses System“ in den Einstellungen.
use crate::{events::{BAD, FAINT_DOT, GOOD, WARN}, hardware::{self, Card}, pages::{empty, fact, frame, lines, split, title, Parts, Side}, ui::*, Action, App, DEVICES, PAGES};
use alloc::{boxed::Box, format, string::{String, ToString}, vec, vec::Vec};
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};
use grafik::{sign::{self, Stroke}, theme::*, Rect};
use gui::{wide, PostMessageW};
use nt::{device::*, system::*, Status};

nt::calls!(#[link(name = "ntdll", kind = "raw-dylib")]);
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateThread(security: u64, stack: u64, entry: unsafe extern "system" fn(u64) -> u32, argument: u64, flags: u32, id: u64) -> u64;
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: u64, how: u32, flags: u32, template: u64) -> u64;
    fn ReadFile(file: u64, target: *mut u8, length: u32, done: *mut u32, overlapped: u64) -> i32;
    fn CloseHandle(handle: u64) -> i32;
}

/// Ein Gerät ist umgeschaltet, oder es ging nicht. Im ersten Wert steht der Status.
pub const ANSWERED: u32 = 0x8003;
/// Unter dieser Kennung stehen die Bildschirme, der Kernel vergibt sie nicht.
const SCREENS: u64 = 0x7fff_ffff << 32;
const GROUPS: [&str; 7] = ["Grafik und Bildschirm", "Netzwerk", "Eingabe", "Laufwerke", "Ton", "USB", "Weitere Geräte"];
const BUSES: [&str; 5] = ["PCI", "USB", "PS/2", "Bildschirmanschluss", ""];
const URGENT: &str = "Braucht Aufmerksamkeit";
const HEADLINE: i32 = 34;
const LINE: i32 = 42;

pub struct Gear {
    pub key: u64,
    pub name: String,
    kind: &'static str,
    maker: String,
    port: String,
    /// Hersteller und Gerät, leer = unbekannt
    id: String,
    class: u32,
    group: usize,
    bus: usize,
    state: u32,
    switch: bool,
    flags: u32,
}
impl Gear {
    fn state(&self) -> (u32, &'static str) {
        match self.state {
            GEAR_WORKS | GEAR_PART | GEAR_FIRMWARE => (GOOD, "Funktioniert"),
            GEAR_OFF => (FAINT_DOT, "Ausgeschaltet"),
            GEAR_SILENT => (BAD, "Antwortet nicht"),
            GEAR_SPARE => (FAINT_DOT, "Nicht benutzt"),
            _ => (WARN, "Kein Treiber"),
        }
    }
    fn is_urgent(&self) -> bool {
        matches!(self.state, GEAR_UNKNOWN | GEAR_OFF | GEAR_SILENT)
    }
    fn driver(&self) -> &'static str {
        match self.state {
            GEAR_WORKS | GEAR_OFF | GEAR_SPARE => "NyuOS, eingebaut",
            GEAR_PART => "Braucht keinen",
            GEAR_FIRMWARE => "Bild der Firmware",
            _ => "Keiner",
        }
    }
    fn about(&self) -> &'static str {
        match self.state {
            GEAR_UNKNOWN => "NyuOS erkennt das Gerät, kann es aber noch nicht benutzen. Treiber kommen mit neuen Fassungen von NyuOS.",
            GEAR_SILENT => "Hier steckt etwas, aber es meldet sich nicht. Zieh es ab und steck es wieder an, oder nimm einen anderen Anschluss.",
            GEAR_SPARE => "NyuOS benutzt bisher nur eine Netzwerkkarte zugleich.",
            GEAR_FIRMWARE => "NyuOS zeigt das Bild so, wie die Firmware es eingerichtet hat. Andere Auflösungen gehen damit nicht.",
            GEAR_WORKS if self.flags & GEAR_KEYBOARD != 0 && !self.switch => "Die einzige Tastatur lässt sich nicht ausschalten.",
            _ => "",
        }
    }
    fn sign(&self) -> &'static [Stroke] {
        match self.group {
            0 => sign::SCREEN,
            1 => sign::NET,
            2 => sign::KEYBOARD,
            3 => sign::DRIVE,
            4 => sign::SOUND,
            _ => sign::CHIP,
        }
    }
    fn facts(&self) -> Vec<(&'static str, String)> {
        let mut all = vec![("Art", self.kind.into()), ("Hersteller", self.maker.clone()), ("Treiber", self.driver().into()), ("Anschluss", self.port.clone()), ("Kennung", self.id.clone())];
        all.retain(|one| !one.1.is_empty());
        all
    }
    fn fits(&self, wanted: &str) -> bool {
        [&self.name[..], self.kind, &self.maker, &self.id].iter().any(|text| text.to_lowercase().contains(wanted))
    }
}

fn ask(class: u32) -> Vec<u8> {
    let (mut data, mut needed) = (vec![0u8; 4096], 0);
    loop {
        match unsafe { NtQuerySystemInformation(class, data.as_mut_ptr(), data.len() as u32, &mut needed) } {
            Status::SUCCESS => {
                data.truncate(needed as usize);
                return data;
            }
            Status::INFO_LENGTH_MISMATCH if needed as usize > data.len() => data.resize(needed as usize + 256, 0),
            _ => return Vec::new(),
        }
    }
}
/// Die Liste der Namen ist groß und ändert sich nie, einmal lesen reicht.
unsafe fn names() -> String {
    let file = CreateFileW(wide(hardware::NAMES).as_ptr(), 0x8000_0000, 1, 0, 3, 0, 0);
    if file == u64::MAX {
        return String::new();
    }
    let (mut all, mut part, mut done) = (Vec::new(), vec![0u8; 1 << 16], 0);
    while ReadFile(file, part.as_mut_ptr(), part.len() as u32, &mut done, 0) != 0 && done > 0 {
        all.extend_from_slice(&part[..done as usize]);
    }
    CloseHandle(file);
    String::from_utf8(all).unwrap_or_default()
}
pub fn load(app: &mut App) {
    if app.names.is_empty() {
        app.names = unsafe { names() };
    }
    let words: Vec<u32> = ask(SYSTEM_GEAR).chunks_exact(4).map(|part| u32::from_le_bytes([part[0], part[1], part[2], part[3]])).collect();
    let mut all: Vec<Gear> = words.chunks_exact(size_of::<GearRow>() / 4).map(|row| {
        gear(&GearRow { key: [row[0], row[1]], id: row[2], class: row[3], link: row[4], place: row[5], bus: row[6], state: row[7], flags: row[8] }, &app.names)
    }).collect();
    let screens = ask(SYSTEM_SCREEN);
    let known: Vec<(usize, String)> = screens.chunks_exact(128).enumerate().filter_map(|(at, edid)| Some((at, hardware::screen(edid)?.0))).collect();
    // Einen gibt es immer, sonst läse das hier niemand.
    let known = if known.is_empty() { vec![(0, "Bildschirm".to_string())] } else { known };
    all.extend(known.into_iter().map(|(at, name)| Gear { key: SCREENS | at as u64, name, kind: "Bildschirm", maker: String::new(), port: format!("Ausgang {}", at + 1), id: String::new(), class: 0, group: 0, bus: 3,
        state: GEAR_WORKS, switch: false, flags: 0 }));
    all.sort_by(|one, two| (one.group, one.bus, &one.name, one.key).cmp(&(two.group, two.bus, &two.name, two.key)));
    app.gear = all;
}
fn gear(row: &GearRow, names: &str) -> Gear {
    let key = u64::from(row.key[1]) << 32 | u64::from(row.key[0]);
    let known = row.id != 0;
    let id = if known { format!("{:04x}:{:04x}", row.id & 0xffff, row.id >> 16) } else { String::new() };
    let (name, kind, group, port, maker) = if row.bus == GEAR_PCI {
        let card = Card { id: row.id, class: row.class, link: row.link };
        let (kind, group) = kind(row.class);
        let bus = row.place >> 8;
        (card.name(names), kind, group, format!("{}, Bus {bus}", if row.link == 0 { "PCI" } else { "PCI Express" }), card.maker(names))
    } else {
        let (kind, group) = match (row.flags & (GEAR_KEYBOARD | GEAR_MOUSE), row.class >> 16) {
            (GEAR_KEYBOARD, _) => ("Tastatur", 2),
            (GEAR_MOUSE, _) => ("Maus", 2),
            (0, 1) => ("Tongerät", 4),
            (0, 3) => ("Eingabegerät", 2),
            (0, 8) => ("Speicher", 3),
            (0, 9) => ("Verteiler", 5),
            (0, 0xe0) => ("Funk", 1),
            (0, _) => ("Gerät", 5),
            _ => ("Tastatur und Maus", 2),
        };
        let old = row.bus == GEAR_PS2;
        let name = format!("{}{}", if old { "PS/2-" } else { "USB-" }, kind);
        (name, kind, group, if old { "PS/2".into() } else { format!("USB, Anschluss {}", row.place) }, String::new())
    };
    Gear { key, name, kind, maker, port, id, class: row.class, group, bus: row.bus as usize & 3, state: row.state, switch: row.flags & GEAR_SWITCH != 0, flags: row.flags }
}
/// Art und Gruppe eines Geräts am PCI-Bus
fn kind(class: u32) -> (&'static str, usize) {
    match (class >> 16, class >> 8 & 0xff) {
        (1, _) => ("Datenträger", 3),
        (2, 0x80) | (0x0d, _) => ("WLAN oder Funk", 1),
        (2, _) => ("Netzwerkkarte", 1),
        (3, _) => ("Grafikkarte", 0),
        (4, 0) => ("Videokarte", 4),
        (4, _) => ("Soundkarte", 4),
        (5, _) => ("Speicher", 6),
        (6, _) => ("Brücke", 6),
        (7, _) => ("Schnittstelle", 6),
        (8, 5) => ("Kartenleser", 3),
        (8, _) => ("Systembaustein", 6),
        (9, _) => ("Eingabegerät", 2),
        (0x0c, 3) => ("USB-Controller", 5),
        (0x0c, _) => ("Systembus", 6),
        (0x10, _) => ("Verschlüsselung", 6),
        _ => ("Gerät", 6),
    }
}

pub fn chosen(app: &App) -> Option<&Gear> {
    app.gear.iter().find(|gear| gear.key == app.device)
}
/// Die Geräte in Gruppen, so wie sie dastehen
fn grouped(app: &App) -> Vec<(&'static str, Vec<&Gear>)> {
    let wanted = app.filter.trim().to_lowercase();
    let fits = |gear: &&Gear| gear.fits(&wanted);
    let names: &[&'static str] = if app.by_port { &BUSES } else { &GROUPS };
    let mut all = vec![(URGENT, app.gear.iter().filter(fits).filter(|gear| gear.is_urgent()).collect::<Vec<_>>())];
    all.extend(names.iter().enumerate().map(|(at, name)| {
        (*name, app.gear.iter().filter(fits).filter(|gear| !gear.is_urgent() && at == if app.by_port { gear.bus } else { gear.group }).collect())
    }));
    all.retain(|group| !group.1.is_empty());
    all
}
pub fn rows(app: &App) -> Vec<Action> {
    grouped(app).into_iter().flat_map(|group| group.1).map(|gear| Action::Device(gear.key)).collect()
}
/// Alles über das gewählte Gerät als Text
pub fn copied(app: &App) -> Option<String> {
    let gear = chosen(app)?;
    let mut text = format!("{}\r\nZustand: {}\r\n", gear.name, gear.state().1);
    for (name, value) in gear.facts() {
        text += &format!("{name}: {value}\r\n");
    }
    if gear.class != 0 {
        text += &format!("Klasse: {:06x}\r\n", gear.class);
    }
    Some(text)
}

struct Wish {
    window: u64,
    key: u64,
    action: u32,
}
/// Solange die Karte des Kernels offen ist, darf das Fenster nicht stehen bleiben.
unsafe extern "system" fn work(wish: u64) -> u32 {
    let wish = Box::from_raw(wish as *mut Wish);
    let status = NyuChangeDevice(wish.key, wish.action);
    LAST.store(wish.action, Relaxed);
    PostMessageW(wish.window, ANSWERED, status.0.into(), 0);
    0
}
static LAST: AtomicU32 = AtomicU32::new(0);
/// `false`: Es ließ sich nicht einmal anfangen.
pub unsafe fn change(window: u64, key: u64, action: u32) -> bool {
    let wish = Box::into_raw(Box::new(Wish { window, key, action }));
    let thread = CreateThread(0, 0, work, wish as u64, 0, 0);
    if thread == 0 {
        drop(Box::from_raw(wish));
        return false;
    }
    CloseHandle(thread);
    true
}
/// Was dem Benutzer zu sagen ist, wenn es nicht ging. Ein Nein auf der Karte braucht keine Meldung.
pub fn problem(status: u32) -> Option<&'static str> {
    match Status(status) {
        Status::SUCCESS | Status::CANCELLED => None,
        Status::INVALID_DEVICE_REQUEST => Some("Dieses Gerät lässt sich nicht ausschalten. Eine Tastatur muss immer übrig bleiben."),
        Status::NO_SUCH_DEVICE => Some("Das Gerät ist nicht mehr da."),
        _ if LAST.load(Relaxed) == GEAR_SEARCH => Some("Die Suche ging nicht."),
        _ => Some("Das ließ sich gerade nicht ändern."),
    }
}

pub fn page(ui: &mut Ui, app: &App, parts: &mut Parts) {
    if app.narrow && app.detail {
        title(ui, app, "Gerät", true);
        let area = Rect::new(ui.left, ui.y, ui.right, ui.client.bottom - EDGE + 12);
        match chosen(app) {
            Some(gear) => side(ui, app, gear, area, parts),
            None => empty(ui, "Dieses Gerät ist nicht mehr da."),
        }
        return;
    }
    title(ui, app, PAGES[DEVICES].0, app.narrow);
    ui.buttons(ui.right, ui.y - HEAD + 21, &[("Neu suchen", Action::Search, false)]);
    let ways = [("Nach Art", Action::Ports(false), !app.by_port), ("Nach Anschluss", Action::Ports(true), app.by_port)];
    let width = ui.segments_width(&ways.map(|way| way.0));
    ui.segments(ui.left + width, ui.y - 8, &ways);
    if ui.width() - width >= 212 {
        ui.field = Some(Rect::sized(ui.right - 200, ui.y - 7, 200, 32));
    }
    ui.y += 40;
    let groups = grouped(app);
    if groups.is_empty() {
        return empty(ui, if app.gear.is_empty() { "Die Geräte lassen sich gerade nicht lesen." } else { "Kein Gerät gefunden." });
    }
    let (list, detail) = split(ui, app);
    let high = |count: usize| 21 * count as i32 + LINE - 21;
    let state = |gear: &Gear| if gear.is_urgent() || gear.state == GEAR_SPARE { ui.measure(Font::Normal, gear.state().1) + 28 } else { 0 };
    let texts: Vec<Vec<Vec<String>>> = groups.iter().map(|group| group.1.iter().map(|gear| lines(ui, Font::Normal, &gear.name, list.width() - 42 - 14 - state(gear))).collect()).collect();
    let height = texts.iter().map(|group| HEADLINE + group.iter().map(|text| high(text.len())).sum::<i32>()).sum::<i32>();
    let states: Vec<Vec<i32>> = groups.iter().map(|group| group.1.iter().map(|gear| state(gear)).collect()).collect();
    let seen = Rect { bottom: list.bottom.min(list.top + height), ..list };
    ui.card(&seen);
    parts.list = Some((seen, height));
    ui.clip(Some(seen.grown(-1)));
    let mut y = seen.top - app.list_scroll;
    for (((name, all), texts), states) in groups.iter().zip(&texts).zip(&states) {
        let head = Rect::sized(seen.left + 1, y, seen.width() - 2, HEADLINE);
        ui.fill(head, CANVAS);
        ui.write(Font::Label, Rect { left: head.left + 13, ..head }, MUTED, name, LEFT);
        y += HEADLINE;
        for ((gear, text), state) in all.iter().zip(texts).zip(states) {
            let area = Rect::sized(seen.left + 1, y, seen.width() - 2, high(text.len()));
            y = area.bottom;
            let action = Action::Device(gear.key);
            ui.item(area, action);
            let here = gear.key == app.device && !app.narrow;
            let back = if here { ELEVATED } else if ui.hot(action) { CANVAS } else { SURFACE };
            if back != SURFACE {
                ui.fill(area, back);
            }
            if ui.focused(action) {
                ui.round(&area.grown(-3), CONTROL_RADIUS, back, CONTROL);
            }
            ui.fill(Rect::sized(area.left, area.top, area.width(), 1), HAIRLINE);
            let ink = washed(MUTED);
            ui.picture(Rect::sized(area.left + 13, area.top + (LINE - 18) / 2, 18, 18), back, |canvas| sign::sign(canvas, gear.sign(), 0, 0, 18, ink));
            for (at, line) in text.iter().enumerate() {
                let top = area.top + (LINE - 21) / 2 + 21 * at as i32;
                ui.write(Font::Normal, Rect::new(area.left + 41, top, area.right - 8 - state, top + 21), INK, line, LEFT);
            }
            if *state > 0 {
                let (color, word) = gear.state();
                let left = area.right - state;
                ui.round(&Rect::sized(left, (area.top + area.bottom) / 2 - 4, 8, 8), 4, color, color);
                ui.text(Rect { left: left + 14, ..area }, MUTED, word);
            }
        }
    }
    ui.clip(None);
    frame(ui, &seen);
    ui.y = seen.bottom;
    if let (Some(area), Some(gear)) = (detail, chosen(app)) {
        side(ui, app, gear, area, parts);
    }
}
fn side(ui: &mut Ui, app: &App, gear: &Gear, area: Rect, parts: &mut Parts) {
    let mut side = Side::start(ui, app, area);
    side.heading(ui, &gear.name);
    let (color, state) = gear.state();
    side.state(ui, color, state);
    side.y += 8;
    for (name, value) in gear.facts() {
        fact(ui, &mut side, name, &value);
    }
    if !gear.about().is_empty() {
        side.y += 6;
        side.text(ui, gear.about());
    }
    side.y += 8;
    if gear.kind == "Netzwerkkarte" && gear.state == GEAR_WORKS {
        side.button(ui, Action::Adapter, "Adapter einstellen");
    }
    if gear.switch {
        // Was aus ist, soll meistens wieder an.
        if gear.state == GEAR_OFF { side.main_button(ui, Action::Power(true), "Einschalten") } else { side.button(ui, Action::Power(false), "Ausschalten") }
    }
    if gear.class != 0 {
        side.button(ui, Action::Raw, if app.raw { "Weniger Angaben" } else { "Alle Angaben" });
        if app.raw {
            side.raw(ui, &[("Klasse", format!("{:06x}", gear.class)), ("Stelle", format!("{:x}", gear.key >> 32))]);
            side.y += 8;
        }
    }
    side.button(ui, Action::Copy, "Angaben kopieren");
    side.finish(ui, app, area, parts);
}
