// SPDX-License-Identifier: GPL-2.0-or-later
//! Übersicht, Dienste und Benutzer, und was alle Seiten brauchen: Überschrift, Liste mit Einzelheiten daneben, Karte rechts
use crate::{accounts::Account, disk::Drive, events::{self, BAD, FAINT_DOT, GOOD, WARN}, service::Service, ui::*, Action, App, EVENTS, PAGES, SERVICES, USERS};
use alloc::{format, string::{String, ToString}, vec::Vec};
use crate::ui::LEFT;
use ereignisse::{kind::*, SECURITY};
use grafik::{theme::*, Rect};
use gui::{Height, CARD_RADIUS, MARK};
use nt::space::Room;

/// Was sich für sich bewegt: Liste und Karte rechts, je Platz und Höhe des Inhalts
#[derive(Default)]
pub struct Parts {
    pub list: Option<(Rect, i32)>,
    pub side: Option<(Rect, i32)>,
}
/// Breite der Karte rechts
const SIDE_CARD: i32 = 248;

pub fn title(ui: &mut Ui, app: &App, name: &str, back: bool) {
    let mut left = ui.left;
    if back {
        let area = Rect::sized(left, ui.y - HEAD + 21, 32, 32);
        ui.button(area, Action::Back, "‹", INK);
        left += 44;
    }
    if !app.narrow {
        ui.mark(left, ui.y - HEAD + 19, PAGES[app.page].1, crate::lines(app.page));
        left += MARK + 14;
    }
    ui.write(Font::Title, Rect::new(left, ui.y - HEAD + 16, ui.right, ui.y - 16), INK, name, LEFT);
}
pub fn empty(ui: &mut Ui, text: &str) {
    let lines = ui.wrapped(text, ui.width() - 2 * GAP);
    let area = Rect::sized(ui.left, ui.y, ui.width(), 51 + 21 * lines.len() as i32);
    ui.card(&area);
    for (i, line) in lines.iter().enumerate() {
        ui.write(Font::Normal, Rect::sized(area.left + GAP, area.top + 25 + 21 * i as i32, area.width() - 2 * GAP, 21), MUTED, line, CENTER);
    }
    ui.y = area.bottom;
}
/// Knopf, der ein Menü öffnet
pub fn menu_button(ui: &mut Ui, area: Rect, action: Action, text: &str) {
    ui.button(area, action, "", INK);
    ui.write(Font::Normal, Rect { left: area.left + 14, right: area.right - 28, ..area }, INK, text, LEFT);
    ui.arrow(area.right - 26, area.top + 8, if ui.hot(action) { ELEVATED } else { SURFACE }, true);
}
/// Links die Liste, rechts die Karte, beide bis unten. Im schmalen Fenster nur die Liste.
pub fn split(ui: &Ui, app: &App) -> (Rect, Option<Rect>) {
    let whole = Rect::new(ui.left, ui.y, ui.right, (ui.client.bottom - EDGE + 8).max(ui.y + 120));
    if app.narrow {
        return (whole, None);
    }
    let left = whole.right - SIDE_CARD;
    (Rect { right: left - 14, ..whole }, Some(Rect { left, ..whole }))
}
/// Der Rand einer Karte über einem Inhalt, der sich darunter bewegt
pub fn frame(ui: &Ui, area: &Rect) {
    for line in [Rect { bottom: area.top + 1, left: area.left + 10, right: area.right - 10, ..*area }, Rect { top: area.bottom - 1, left: area.left + 10, right: area.right - 10, ..*area },
        Rect { right: area.left + 1, top: area.top + 10, bottom: area.bottom - 10, ..*area }, Rect { left: area.right - 1, top: area.top + 10, bottom: area.bottom - 10, ..*area }] {
        ui.fill(line, BORDER);
    }
    ui.corners(area, WINDOW_RADIUS, CANVAS, BORDER);
}
/// Umbruch an Leerzeichen, und ein zu langes Wort an jeder Stelle. Nichts wird abgeschnitten.
pub fn lines(ui: &Ui, font: Font, text: &str, width: i32) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for part in text.lines() {
        let mut line = String::new();
        for word in part.split(' ') {
            let longer = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            if ui.measure(font, &longer) <= width {
                line = longer;
                continue;
            }
            if !line.is_empty() {
                all.push(core::mem::take(&mut line));
            }
            for sign in word.chars() {
                line.push(sign);
                if ui.measure(font, &line) > width && line.chars().count() > 1 {
                    line.pop();
                    all.push(core::mem::replace(&mut line, sign.to_string()));
                }
            }
        }
        all.push(line);
    }
    all
}

/// Schreibt die Karte rechts von oben nach unten.
pub struct Side {
    pub y: i32,
    left: i32,
    right: i32,
    top: i32,
}
impl Side {
    pub fn start(ui: &mut Ui, app: &App, area: Rect) -> Self {
        ui.card(&area);
        ui.clip(Some(area.grown(-1)));
        let top = area.top - app.side_scroll;
        Side { y: top + 14, left: area.left + GAP, right: area.right - GAP, top }
    }
    fn width(&self) -> i32 {
        self.right - self.left
    }
    fn write(&mut self, ui: &Ui, font: Font, ink: u32, text: &str, left: i32, line: i32) {
        for text in lines(ui, font, text, self.right - left) {
            ui.write(font, Rect::new(left, self.y, self.right + 6, self.y + line), ink, &text, LEFT);
            self.y += line;
        }
    }
    pub fn heading(&mut self, ui: &Ui, text: &str) {
        self.write(ui, Font::Section, INK, text, self.left, 22);
        self.y += 2;
    }
    /// Farbiger Punkt und ein Wort
    pub fn state(&mut self, ui: &Ui, color: u32, text: &str) {
        ui.round(&Rect::sized(self.left, self.y + 7, 8, 8), 4, color, color);
        self.write(ui, Font::Normal, MUTED, text, self.left + 16, 22);
    }
    pub fn text(&mut self, ui: &Ui, text: &str) {
        // Manche Programme schreiben ganze Seiten. Alles steht in der Zwischenablage, wenn man es kopiert.
        const MOST: usize = 2000;
        let short: String = text.chars().take(MOST).collect();
        self.write(ui, Font::Normal, MUTED, &short, self.left, 20);
        if short.len() < text.len() {
            self.write(ui, Font::Normal, MUTED, "… Kopieren nimmt den ganzen Text.", self.left, 20);
        }
    }
    /// Kasten in fester Breite
    pub fn raw(&mut self, ui: &Ui, all: &[(&str, String)]) {
        let widest = all.iter().map(|one| ui.measure(Font::Mono, one.0)).max().unwrap_or(0);
        let left = self.left + 12 + widest + 12;
        let texts: Vec<(&str, Vec<String>)> = all.iter().map(|one| (one.0, lines(ui, Font::Mono, &one.1, self.right - 10 - left))).collect();
        let count: usize = texts.iter().map(|one| one.1.len()).sum();
        let area = Rect::new(self.left, self.y, self.right, self.y + 20 + 21 * count as i32);
        ui.round(&area, 9, CANVAS, CANVAS);
        self.y += 10;
        for (name, texts) in texts {
            ui.write(Font::Mono, Rect::new(self.left + 12, self.y, left, self.y + 21), MUTED, name, LEFT);
            for text in texts {
                ui.write(Font::Mono, Rect::new(left, self.y, self.right, self.y + 21), INK, &text, LEFT);
                self.y += 21;
            }
        }
        self.y = area.bottom + 4;
    }
    pub fn button(&mut self, ui: &mut Ui, action: Action, text: &str) {
        ui.button(Rect::sized(self.left, self.y, self.width(), 32), action, text, INK);
        self.y += 40;
    }
    /// Der naheliegende nächste Schritt
    pub fn main_button(&mut self, ui: &mut Ui, action: Action, text: &str) {
        let area = Rect::sized(self.left, self.y, self.width(), 32);
        ui.item(area, action);
        if ui.focused(action) {
            ui.round(&area.grown(2), CONTROL_RADIUS + 2, SURFACE, INK);
        }
        let back = if ui.hot(action) { CONTROL } else { ACCENT };
        ui.round(&area, CONTROL_RADIUS, back, back);
        ui.write(Font::Normal, area, ON_ACCENT, text, CENTER);
        self.y += 40;
    }
    pub fn finish(self, ui: &mut Ui, app: &App, area: Rect, parts: &mut Parts) {
        ui.clip(None);
        if app.side_scroll > 0 || self.y - self.top + 8 > area.height() {
            frame(ui, &area);
        }
        parts.side = Some((area, self.y - self.top + 8));
        ui.y = area.bottom;
    }
}
/// Name und Wert, lange Werte gehen darunter weiter.
pub fn fact(ui: &Ui, side: &mut Side, name: &str, value: &str) {
    ui.write(Font::Normal, Rect::new(side.left, side.y, side.left + 76, side.y + 21), MUTED, name, LEFT);
    let left = side.left + 78;
    side.write(ui, Font::Normal, INK, value, left, 21);
    side.y += 4;
}
/// Ebenso, und ein Klick öffnet ein Menü mit anderen Werten.
fn choice(ui: &mut Ui, side: &mut Side, name: &str, value: &str, action: Action) {
    let texts = lines(ui, Font::Normal, value, side.right - side.left - 78 - 18);
    let area = Rect::new(side.left - 8, side.y - 3, side.right + 8, side.y + 21 * texts.len() as i32 + 3);
    ui.item(area, action);
    let mut back = SURFACE;
    if ui.hot(action) || ui.focused(action) {
        back = ELEVATED;
        ui.round(&area, CONTROL_RADIUS, back, if ui.focused(action) { CONTROL } else { back });
    }
    ui.write(Font::Normal, Rect::new(side.left, side.y, side.left + 76, side.y + 21), MUTED, name, LEFT);
    ui.arrow(side.right - 14, side.y + 3, back, true);
    for text in texts {
        ui.write(Font::Normal, Rect::new(side.left + 78, side.y, side.right - 14, side.y + 21), INK, &text, LEFT);
        side.y += 21;
    }
    side.y += 4;
}
/// Konten von Diensten stehen im Protokoll in Großbuchstaben.
pub fn account(name: &str) -> String {
    match name {
        "SYSTEM" => "System".into(),
        "LOKALER DIENST" => "Lokaler Dienst".into(),
        "NETZWERKDIENST" => "Netzwerkdienst".into(),
        name => name.into(),
    }
}

/// Worum man sich kümmern sollte: Farbe, Satz, Erklärung und wohin der Knopf führt
pub fn worries(app: &App) -> Vec<(u32, String, String, Action)> {
    let mut all = Vec::new();
    for drive in app.drives.iter().filter(|drive| drive.room() != Room::Enough) {
        let (color, state) = if drive.room() == Room::Full { (BAD, "ist fast voll") } else { (WARN, "wird knapp") };
        all.push((color, format!("{} {state}", drive.name()), format!("Noch {} frei.", amount(drive.free())), Action::Space));
    }
    if let Some(Ok(services)) = &app.services {
        for service in services.iter().filter(|service| service.is_missing()) {
            all.push((BAD, format!("{} läuft nicht", service.display), "Der Dienst sollte automatisch laufen.".into(), Action::Show(service.key)));
        }
    }
    let today = events::day(events::now());
    let mut seen: Vec<(&events::Event, usize)> = Vec::new();
    for event in app.events.iter().filter(|event| event.is_important()).take_while(|event| events::day(event.entry.time) + 1 >= today) {
        match seen.iter_mut().find(|old| old.0.name == event.name) {
            Some(old) => old.1 += 1,
            None => seen.push((event, 1)),
        }
    }
    for (event, count) in seen {
        let when = events::day_name(event.entry.time, today);
        let parts = events::local(event.entry.time);
        let about = format!("{when} um {:02}:{:02}{}", parts[4], parts[5], if count > 1 { format!(", seit gestern {count}-mal") } else { String::new() });
        all.push((event.color, event.name.clone(), about, Action::Look(event.channel, event.entry.number)));
    }
    all
}
pub fn amount(bytes: u64) -> String {
    ordner::names::size(bytes)
}
/// So viele Zeilen zeigt die Übersicht, alles Weitere steht unter „Ereignisse“.
const FEW: usize = 5;
pub fn overview(ui: &mut Ui, app: &App) {
    title(ui, app, PAGES[0].0, app.narrow);
    let services = app.services.as_ref().and_then(|all| all.as_ref().ok());
    let running = services.map_or("–".into(), |all| format!("{} von {}", all.iter().filter(|service| service.runs()).count(), all.len()));
    let today = events::day(events::now());
    let errors = app.events.iter().filter(|event| event.color == BAD && events::day(event.entry.time) + 1 >= today).count();
    let (used, all) = app.drives.iter().fold((0, 0), |sum, drive: &Drive| (sum.0 + drive.used, sum.1 + drive.all));
    let space = if all == 0 { "–".into() } else { format!("{} %", (used * 100 + all / 2) / all) };
    let tiles = [("Dienste laufen", running, Action::Page(SERVICES)), ("Fehler seit gestern", errors.to_string(), Action::Page(EVENTS)), ("Speicher belegt", space, Action::Space)];
    let width = (ui.width() - 2 * 12) / 3;
    for (i, (name, value, action)) in tiles.into_iter().enumerate() {
        let left = ui.left + i as i32 * (width + 12);
        let area = Rect::new(left, ui.y, if i == 2 { ui.right } else { left + width }, ui.y + 84);
        ui.item(area, action);
        ui.raised(&area, CARD_RADIUS, action, Height::Card);
        let text = Rect { left: area.left + 14, right: area.right - 8, ..area };
        ui.write(Font::Number, Rect { top: area.top + 12, bottom: area.top + 44, ..text }, INK, &value, LEFT);
        // Im schmalen Fenster passt der Name in kleiner Schrift.
        let font = if ui.measure(Font::Normal, name) > text.width() { Font::Small } else { Font::Normal };
        ui.write(font, Rect { top: area.top + 46, bottom: area.top + 70, ..text }, MUTED, name, LEFT);
    }
    ui.y += 84;
    let worries = worries(app);
    ui.section("Darum solltest du dich kümmern");
    if worries.is_empty() {
        let area = Rect::sized(ui.left, ui.y, ui.width(), 52);
        ui.card(&area);
        dot(ui, &area, GOOD);
        ui.text(Rect { left: area.left + 36, ..area }, INK, "Alles in Ordnung.");
        ui.y = area.bottom;
    } else {
        let count = worries.len();
        let shown: Vec<_> = worries.into_iter().take(FEW).collect();
        ui.card(&Rect::sized(ui.left, ui.y, ui.width(), TALL * shown.len() as i32));
        for (i, (color, name, about, action)) in shown.into_iter().enumerate() {
            let area = Rect::sized(ui.left, ui.y, ui.width(), TALL);
            if i > 0 {
                ui.line(area.top);
            }
            dot(ui, &area, color);
            let right = ui.buttons(area.right - 14, area.top + 14, &[("Ansehen", action, false)]);
            ui.label(&area, area.left + 36, right - 10, &name, &about);
            ui.y = area.bottom;
        }
        if count > FEW {
            ui.y += 8;
            ui.link(ui.left, ui.y, Action::Page(EVENTS), &format!("{} weitere unter Ereignisse", count - FEW));
            ui.y += 28;
        }
    }
    let changed: Vec<&events::Event> = app.events.iter().filter(|event| [SERVICE_ADDED, SERVICE_REMOVED, SERVICE_START, CLOCK_SET, CLEARED].contains(&event.entry.id) && event.entry.source == "NyuOS"
        || event.channel == SECURITY && (ACCOUNT_ADDED..=ACCOUNT_REMOVED).contains(&event.entry.id)).take(FEW).collect();
    if changed.is_empty() {
        return;
    }
    ui.section("Zuletzt geändert");
    ui.card(&Rect::sized(ui.left, ui.y, ui.width(), ROW * changed.len() as i32));
    for (i, event) in changed.into_iter().enumerate() {
        let area = Rect::sized(ui.left, ui.y, ui.width(), ROW);
        let action = Action::Look(event.channel, event.entry.number);
        ui.item(area, action);
        if ui.hot(action) || ui.focused(action) {
            ui.round(&area.grown(-3), CONTROL_RADIUS, CANVAS, if ui.focused(action) { CONTROL } else { CANVAS });
        }
        if i > 0 {
            ui.line(area.top);
        }
        let parts = events::local(event.entry.time);
        let when = format!("{}, {:02}:{:02}", events::day_name(event.entry.time, today), parts[4], parts[5]);
        let width = ui.measure(Font::Normal, &when) + 4;
        ui.write(Font::Normal, Rect { left: area.right - 14 - width, right: area.right - 14, ..area }, MUTED, &when, RIGHT);
        ui.text(Rect { left: area.left + 14, right: area.right - width - 26, ..area }, INK, &event.name);
        ui.y = area.bottom;
    }
}
fn dot(ui: &Ui, area: &Rect, color: u32) {
    ui.round(&Rect::sized(area.left + 16, (area.top + area.bottom) / 2 - 4, 8, 8), 4, color, color);
}

/// Passt er zu dem, was klein geschrieben im Suchfeld steht?
pub fn fits(service: &Service, wanted: &str) -> bool {
    [&service.name, &service.display].iter().any(|name| name.to_lowercase().contains(wanted))
}
pub fn services(ui: &mut Ui, app: &App, parts: &mut Parts) {
    let chosen = crate::chosen_service(app);
    if app.narrow && app.detail {
        title(ui, app, "Dienst", true);
        let area = Rect::new(ui.left, ui.y, ui.right, ui.client.bottom - EDGE + 12);
        match chosen {
            Some(service) => service_card(ui, app, service, area, parts),
            None => empty(ui, "Diesen Dienst gibt es nicht mehr."),
        }
        return;
    }
    title(ui, app, PAGES[SERVICES].0, app.narrow);
    if !app.narrow {
        ui.field = Some(Rect::sized(ui.right - 200, ui.y - HEAD + 21, 200, 32));
    }
    let all = match &app.services {
        None => return empty(ui, "Einen Moment, die Dienste werden abgefragt."),
        Some(Err(_)) => return empty(ui, "Die Dienstverwaltung antwortet gerade nicht."),
        Some(Ok(all)) if all.is_empty() => return empty(ui, "Hier ist noch kein Dienst eingerichtet. Manche Programme bringen einen mit."),
        Some(Ok(all)) => all,
    };
    let wanted = app.filter.trim().to_lowercase();
    let shown: Vec<&Service> = all.iter().filter(|service| fits(service, &wanted)).collect();
    if shown.is_empty() {
        return empty(ui, "Kein Dienst gefunden.");
    }
    let (list, detail) = split(ui, app);
    // Zustand und Start sind so breit wie ihr längster Text.
    let widest = |of: fn(&Service) -> &'static str, name: &str| shown.iter().map(|service| ui.measure(Font::Normal, of(service))).max().unwrap_or(0).max(ui.measure(Font::Label, name)) + 16;
    let state = widest(Service::state, "Zustand") + 14;
    let start = if list.width() < 420 { 0 } else { widest(Service::start, "Start") };
    let names: Vec<Vec<String>> = shown.iter().map(|service| lines(ui, Font::Normal, &service.display, list.width() - 14 - state - start - 14)).collect();
    let high = |count: usize| 23 + 21 * count as i32;
    let height = DAYHEAD + names.iter().map(|name| high(name.len())).sum::<i32>();
    let seen = Rect { bottom: list.bottom.min(list.top + height), ..list };
    ui.card(&seen);
    parts.list = Some((seen, height));
    ui.clip(Some(seen.grown(-1)));
    let mut y = seen.top - app.list_scroll;
    let head = Rect::sized(seen.left + 1, y, seen.width() - 2, DAYHEAD);
    ui.fill(head, CANVAS);
    let first = seen.right - state - start;
    for (left, name) in [(seen.left + 14, "Name"), (first, "Zustand"), (first + state, "Start")].into_iter().take(if start > 0 { 3 } else { 2 }) {
        ui.write(Font::Label, Rect { left, ..head }, MUTED, name, LEFT);
    }
    y += DAYHEAD;
    for (service, name) in shown.iter().zip(&names) {
        let area = Rect::sized(seen.left + 1, y, seen.width() - 2, high(name.len()));
        y = area.bottom;
        let action = Action::Service(service.key);
        ui.item(area, action);
        let here = service.key == app.service && !app.narrow;
        if here || ui.hot(action) {
            ui.fill(area, if here { ELEVATED } else { CANVAS });
        }
        if ui.focused(action) {
            ui.round(&area.grown(-3), CONTROL_RADIUS, if here { ELEVATED } else { SURFACE }, CONTROL);
        }
        ui.fill(Rect::sized(area.left, area.top, area.width(), 1), HAIRLINE);
        for (i, line) in name.iter().enumerate() {
            ui.write(Font::Normal, Rect::new(area.left + 13, area.top + 11 + 21 * i as i32, first - 4, area.top + 33 + 21 * i as i32), INK, line, LEFT);
        }
        let color = if service.runs() { GOOD } else if service.is_missing() { BAD } else { FAINT_DOT };
        ui.round(&Rect::sized(first, (area.top + area.bottom) / 2 - 4, 8, 8), 4, color, color);
        ui.text(Rect { left: first + 14, right: first + state, ..area }, MUTED, service.state());
        if start > 0 {
            ui.text(Rect { left: first + state, ..area }, MUTED, service.start());
        }
    }
    ui.clip(None);
    frame(ui, &seen);
    ui.y = seen.bottom;
    if let (Some(area), Some(service)) = (detail, chosen) {
        service_card(ui, app, service, area, parts);
    }
}
const DAYHEAD: i32 = 32;
fn service_card(ui: &mut Ui, app: &App, service: &Service, area: Rect, parts: &mut Parts) {
    let mut side = Side::start(ui, app, area);
    side.heading(ui, &service.display);
    if !service.about.is_empty() {
        side.text(ui, &service.about);
    }
    if service.vital {
        side.y += 4;
        side.text(ui, "Gehört zum System und lässt sich hier nicht ändern.");
    }
    side.y += 8;
    fact(ui, &mut side, "Zustand", service.state());
    if service.vital {
        fact(ui, &mut side, "Start", service.start());
        fact(ui, &mut side, "Absturz", service.failure());
    } else {
        choice(ui, &mut side, "Start", service.start(), Action::ServiceStart);
        choice(ui, &mut side, "Absturz", service.failure(), Action::ServiceFailure);
    }
    fact(ui, &mut side, "Konto", service.account());
    fact(ui, &mut side, "Datei", service.file());
    let others = app.services.as_ref().and_then(|all| all.as_ref().ok());
    let needs: Vec<&str> = service.needs.iter().map(|need| {
        others.and_then(|all| all.iter().find(|other| other.name.eq_ignore_ascii_case(need))).map_or(need.trim_start_matches('+'), |other| &other.display)
    }).collect();
    if !needs.is_empty() {
        fact(ui, &mut side, "Braucht", &needs.join(", "));
    }
    side.y += 6;
    for (i, (text, order)) in service.orders().into_iter().enumerate() {
        // Ein stehender Dienst soll meist wieder laufen. Anhalten ist nie der naheliegende Schritt.
        if i == 0 && !service.runs() { side.main_button(ui, Action::Order(order), text) } else { side.button(ui, Action::Order(order), text) }
    }
    if app.events.iter().any(|event| event.service.as_ref() == Some(&service.name)) {
        side.button(ui, Action::ServiceEvents, "Ereignisse ansehen");
    }
    side.finish(ui, app, area, parts);
}

pub fn users(ui: &mut Ui, app: &App, parts: &mut Parts) {
    let chosen = app.accounts.iter().find(|account| account.id == app.account);
    if app.narrow && app.detail {
        title(ui, app, "Benutzer", true);
        let area = Rect::new(ui.left, ui.y, ui.right, ui.client.bottom - EDGE + 12);
        match chosen {
            Some(account) => user_card(ui, app, account, area, parts),
            None => empty(ui, "Dieses Konto gibt es nicht mehr."),
        }
        return;
    }
    title(ui, app, PAGES[USERS].0, app.narrow);
    if app.accounts.is_empty() {
        return empty(ui, "Die Konten lassen sich gerade nicht lesen.");
    }
    let (list, detail) = split(ui, app);
    let height = TALL * app.accounts.len() as i32;
    let seen = Rect { bottom: list.bottom.min(list.top + height), ..list };
    ui.card(&seen);
    parts.list = Some((seen, height));
    ui.clip(Some(seen.grown(-1)));
    let mut y = seen.top - app.list_scroll;
    for account in &app.accounts {
        let area = Rect::sized(seen.left + 1, y, seen.width() - 2, TALL);
        y += TALL;
        let action = Action::Account(account.id);
        ui.item(area, action);
        let here = account.id == app.account && !app.narrow;
        if here || ui.hot(action) {
            ui.fill(area, if here { ELEVATED } else { CANVAS });
        }
        if ui.focused(action) {
            ui.round(&area.grown(-3), CONTROL_RADIUS, if here { ELEVATED } else { SURFACE }, CONTROL);
        }
        ui.fill(Rect::sized(area.left, area.bottom - 1, area.width(), 1), HAIRLINE);
        crate::accounts::face(ui, Rect::sized(area.left + 13, area.top + 12, 36, 36), account.id, &account.name);
        ui.label(&area, area.left + 62, area.right - 12, &account.name, &match (account.admin, account.here) {
            (true, true) => "Administrator, sitzt am PC",
            (true, false) => "Administrator",
            (false, true) => "Benutzer, sitzt am PC",
            (false, false) => "Benutzer",
        });
    }
    ui.clip(None);
    frame(ui, &seen);
    ui.y = seen.bottom;
    if let (Some(area), Some(account)) = (detail, chosen) {
        user_card(ui, app, account, area, parts);
    }
}
fn user_card(ui: &mut Ui, app: &App, account: &Account, area: Rect, parts: &mut Parts) {
    let mut side = Side::start(ui, app, area);
    side.heading(ui, &account.name);
    side.text(ui, if account.admin { "Darf alles am PC ändern. NyuOS fragt vorher nach." } else { "Darf eigene Programme und Dateien benutzen. Für Änderungen am PC braucht es einen Administrator." });
    side.y += 8;
    fact(ui, &mut side, "Rolle", if account.admin { "Administrator" } else { "Benutzer" });
    fact(ui, &mut side, "Am PC", if account.here { "Ja" } else { "Nein" });
    fact(ui, &mut side, "Nummer", &account.id.to_string());
    // Wann jemand kam, steht bei den Ereignissen, die nur Administratoren sehen.
    let last = app.events.iter().find(|event| event.channel == SECURITY && event.entry.id == SIGNED_IN && event.entry.account == account.name);
    if let Some(event) = last {
        let parts = events::local(event.entry.time);
        fact(ui, &mut side, "Zuletzt", &format!("{}, {:02}:{:02}", events::day_name(event.entry.time, events::day(events::now())), parts[4], parts[5]));
    }
    side.y += 6;
    side.button(ui, Action::Settings, "In den Einstellungen ändern");
    if account.here {
        side.button(ui, Action::SignOut, "Abmelden");
    }
    side.finish(ui, app, area, parts);
}
