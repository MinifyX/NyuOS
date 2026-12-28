// SPDX-License-Identifier: GPL-2.0-or-later
//! Der Netzwerkverlauf unter „Netzwerk“: wie viel die Programme empfangen und senden, mit wem, und wann eins zum ersten Mal wollte.
//! Gezählt und gespeichert wird im Kernel, hier wird es nur gezeigt. Er gibt den Verlauf nur an die Einstellungen heraus.
use crate::{clock::MONTHS, look::{way, ROW}, network::{self, whole}, taskbar::{self, line}, *};
use client::ntdll::*;
use grafik::{mix, stroke, NORMAL, Path};
use netz::{as_v4, history::{History, Keep, DAY}};
use nt::{net::*, system::SYSTEM_NETWORK_HISTORY, Status};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetSystemTimeAsFileTime(time: *mut nt::Full);
    fn FileTimeToSystemTime(time: *const nt::Full, parts: *mut [u16; 8]) -> i32;
    fn SystemTimeToTzSpecificLocalTime(zone: u64, time: *const [u16; 8], local: *mut [u16; 8]) -> i32;
}

/// Suchfeld in den Unteransichten
pub const FIND: u64 = 8;
const RECEIVED: u32 = 0x2f7fd6;
const SENT: u32 = 0xd9772b;
/// So viele stehen auf der Seite selbst. Ist es nur einer mehr, steht er statt „Alle anzeigen“ da.
const FEW: usize = 3;
const FEW_PEERS: usize = 2;
/// Ab so vielen Einträgen hat eine Unteransicht ein Suchfeld.
const MANY: usize = 8;
/// So oft kommen neue Zahlen, in Sekunden. Öfter wäre nur unruhig.
const EVERY: u32 = 5;
const SPANS: [&str; 4] = ["Stunde", "Tag", "Woche", "Monat"];
const HOUR_SPAN: usize = 0;
const DAY_SPAN: usize = 1;
const WEEK_SPAN: usize = 2;
const KEEPS: [&str; 3] = ["Woche", "Monat", "Jahr"];
/// Von einer Karte bis zur nächsten Karte mit Überschrift
const NEXT_CARD: i32 = 51;
/// Kopf mit den Summen, und die Zeile mit den Zeiten samt Abstand
const KEYS: i32 = 43;
const AXIS: i32 = 32;
const TALL: i32 = 150;
const SMALL: i32 = 84;
const BAR_WIDTH: i32 = 84;
const SUM_WIDTH: i32 = 96;
/// Schmaler steht die Auswahl der Zeit unter dem Titel.
const BESIDE: i32 = 540;
const FAILED: &str = "Der Netzwerkverlauf ließ sich nicht ändern.";

#[derive(Clone, Copy, PartialEq)]
pub enum Do {
    Span(usize),
    /// Ein Programm dieser Seite
    Program(usize),
    Record,
    Keep(usize),
    Clear,
}
type Sums = Vec<(u16, [u64; 2])>;
/// Welche Zeit eine Seite zeigt: ab wann, wie lang ein Stück ist und wie viele es sind, in Minuten
#[derive(Clone, Copy, Default)]
struct Frame {
    from: u32,
    step: u32,
    count: usize,
}
pub struct Page {
    field: u64,
    history: Option<History>,
    span: usize,
    now: u32,
    /// Beginn des heutigen Tages
    midnight: u32,
    frame: Frame,
    /// Für die offene Seite: Verlauf in Stücken, Programme, Gegenstellen des gewählten Programms
    curve: Vec<[u64; 2]>,
    programs: Sums,
    peers: Sums,
    today: u64,
    /// Diese Zeilen davon stehen auf der Seite.
    shown: Vec<usize>,
    ticks: u32,
}

fn parts(minute: u32) -> [u16; 8] {
    let (mut all, mut local) = ([0; 8], [0; 8]);
    let time = nt::Full::from(u64::from(minute) * 600_000_000);
    unsafe {
        FileTimeToSystemTime(&time, &mut all);
        SystemTimeToTzSpecificLocalTime(0, &all, &mut local);
    }
    local
}
fn clock_text(minute: u32) -> String {
    let parts = parts(minute);
    taskbar::time(taskbar::is_twelve(), parts[4], parts[5], None)
}
/// Menge wie im Dateimanager auf einem Datenträger: 1 GB sind 1000 MB.
fn amount([received, sent]: [u64; 2]) -> String {
    ordner::names::rounded(received.saturating_add(sent), 1000)
}
/// Runde Grenze über dem höchsten Wert, damit die Kurve nicht bei jeder Messung ihre Höhe ändert
fn limit(most: u64) -> u64 {
    (4..19).flat_map(|zeros| [1, 2, 5].map(|digit| digit * 10u64.pow(zeros))).find(|&step| step >= most).unwrap_or(most)
}
/// Die Auswahl der Zeit gibt es auf jeder Seite mit Mengen.
fn has_spans(page: usize) -> bool {
    matches!(page, TRAFFIC | EATERS | PROGRAM | PEERS)
}
fn is_beside(client: &Rect) -> bool {
    client.right - side(client) - 2 * EDGE >= BESIDE
}
fn choice(right: i32, top: i32, names: &[&str]) -> Vec<Rect> {
    let mut left = right - 3 - names.iter().map(|name| NORMAL.width(name, 14) + 28).sum::<i32>();
    names.iter().map(|name| {
        let area = Rect::sized(left, top, NORMAL.width(name, 14) + 28, 28);
        left = area.right;
        area
    }).collect()
}
fn spans(client: &Rect, scroll: i32) -> Vec<Rect> {
    choice(client.right - EDGE, if is_beside(client) { 23 } else { HEAD } - scroll, &SPANS)
}
/// So viel Platz braucht die Auswahl neben dem Titel.
pub fn room(page: usize, client: &Rect) -> i32 {
    if has_spans(page) && is_beside(client) { client.right - EDGE - spans(client, 0)[0].left + 16 } else { 0 }
}
/// Hier beginnt der Inhalt.
pub fn top(page: usize, client: &Rect, scroll: i32) -> i32 {
    HEAD - scroll + if has_spans(page) && !is_beside(client) { 46 } else { 0 }
}
pub fn span_items(client: &Rect, scroll: i32) -> impl Iterator<Item = (Rect, Action)> {
    spans(client, scroll).into_iter().enumerate().map(|(at, area)| (area, Action::Traffic(Do::Span(at))))
}
unsafe fn paint_choice(app: &App, dc: u64, areas: Vec<Rect>, names: &[&str], chosen: usize, what: fn(usize) -> Do) {
    round(dc, &areas[0].join(&areas[areas.len() - 1]).grown(3), CONTROL_RADIUS, color(ELEVATED), color(ELEVATED));
    for (at, area) in areas.iter().enumerate() {
        app.segment(dc, area, Action::Traffic(what(at)), at == chosen, names[at]);
    }
}
fn read() -> Option<History> {
    let (mut buffer, mut needed) = (vec![0u8; 16 << 10], 0);
    // Zwischen zwei Versuchen kann etwas dazukommen.
    for _ in 0..4 {
        match unsafe { NtQuerySystemInformation(SYSTEM_NETWORK_HISTORY, buffer.as_mut_ptr(), buffer.len() as u32, &mut needed) } {
            Status::SUCCESS => return History::read(&buffer[..needed as usize]),
            Status::INFO_LENGTH_MISMATCH => buffer.resize(needed as usize + 4096, 0),
            _ => return None,
        }
    }
    None
}
impl Page {
    pub unsafe fn new(window: u64) -> Self {
        // WS_CHILD, WS_CLIPSIBLINGS, WS_TABSTOP, ES_AUTOHSCROLL. Zu sehen ist es erst in einer Unteransicht.
        let field = CreateWindowExW(0x200, wide("EDIT").as_ptr(), null(), 0x4401_0080, 0, 0, 10, 10, window, FIND, 0, 0);
        SendMessageW(field, 0x30, GetStockObject(17), 0);
        SendMessageW(field, 0xc5, 60, 0);
        SendMessageW(field, 0x1501, 1, wide("Suchen").as_ptr() as i64);
        Page { field, history: None, span: DAY_SPAN, now: 0, midnight: 0, frame: Frame::default(), curve: Vec::new(), programs: Vec::new(), peers: Vec::new(), today: 0, shown: Vec::new(), ticks: 0 }
    }
    pub fn is_field(&self, field: u64) -> bool {
        field == self.field
    }
    /// Eine Seite geht auf, die Suche fängt neu an.
    pub unsafe fn open(&mut self, page: usize) {
        if !matches!(page, EATERS | PEERS) || !window_text(self.field).is_empty() {
            SetWindowTextW(self.field, wide("").as_ptr());
        }
    }
    fn number(&self, path: &str) -> Option<u16> {
        self.history.as_ref()?.programs.iter().skip(1).position(|known| known == path).map(|at| at as u16 + 1)
    }
    pub fn knows(&self, path: &str) -> bool {
        self.number(path).is_some() || self.firsts().any(|first| first.path == path)
    }
    /// Neueste zuerst
    fn firsts(&self) -> impl Iterator<Item = &netz::history::First> {
        self.history.iter().flat_map(|history| history.firsts.iter().rev())
    }
    fn path(&self, program: u16) -> &str {
        self.history.as_ref().and_then(|history| history.programs.get(usize::from(program))).map_or("", |path| path)
    }
    /// Rechnet aus, was die Seite zeigt.
    fn sum_up(&mut self, page: usize, chosen: &str) {
        let mut time = nt::Full::default();
        unsafe { GetSystemTimeAsFileTime(&mut time) };
        self.now = (u64::from(time) / 600_000_000) as u32;
        let parts = parts(self.now);
        self.midnight = self.now - u32::from(parts[4]) * 60 - u32::from(parts[5]);
        let since = |from: u32, step: u32| Frame { from, step, count: ((self.now - from) / step) as usize + 1 };
        self.frame = match self.span {
            HOUR_SPAN => since(self.now - 59, 1),
            DAY_SPAN => since(self.midnight, 15),
            WEEK_SPAN => since(self.midnight - 6 * DAY, 180),
            _ => since(self.midnight - 29 * DAY, DAY),
        };
        let number = self.number(chosen);
        let Some(history) = &self.history else { return };
        let one = matches!(page, PROGRAM | PEERS);
        // Zu einem Programm ohne Verkehr gehört keine Nummer.
        let wanted = if one { Some(number.unwrap_or(u16::MAX)) } else { None };
        self.curve = history.curve(wanted, self.frame.from, self.frame.step, self.frame.count);
        self.programs = history.by_program(self.frame.from);
        self.peers = number.map_or_else(Vec::new, |number| history.by_peer(number, self.frame.from));
        self.today = history.by_program(self.midnight).iter().map(|one| one.1[0].saturating_add(one.1[1])).sum();
    }
    /// Von diesen Programmen braucht die Seite Namen und Symbol.
    fn wanted(&self, page: usize) -> Vec<String> {
        match page {
            NETWORK => self.firsts().take(1).map(|first| first.path.clone()).collect(),
            FRESH => self.firsts().map(|first| first.path.clone()).collect(),
            TRAFFIC | EATERS => self.programs.iter().take(if page == TRAFFIC { FEW + 1 } else { usize::MAX }).filter(|one| one.0 != 0).map(|one| self.path(one.0).into()).collect(),
            _ => Vec::new(),
        }
    }
    /// Die Zeile, aus der die Einzelseite kam
    pub fn opened(&self, page: usize, chosen: &str) -> Action {
        let at = if page == FRESH { self.firsts().position(|first| first.path == chosen) } else { self.programs.iter().position(|one| self.path(one.0) == chosen) };
        at.map_or(Action::Back, |at| Action::Traffic(Do::Program(at)))
    }

    // Aufteilung

    /// Was in einer Unteransicht nach der Suche übrig bleibt, auf den Seiten die ersten
    fn find(&self, page: usize, network: &network::Page) -> Vec<usize> {
        let few = |count: usize, few: usize| (0..if count > few + 1 { few } else { count }).collect();
        let wanted = unsafe { String::from_utf16_lossy(&window_text(self.field)) }.to_lowercase();
        let wanted = wanted.trim();
        match page {
            TRAFFIC => few(self.programs.len(), FEW),
            PROGRAM => few(self.peers.len(), FEW_PEERS),
            FRESH => (0..self.firsts().count()).collect(),
            EATERS => (0..self.programs.len()).filter(|&at| wanted.is_empty() || {
                let path = self.path(self.programs[at].0);
                path.to_lowercase().contains(wanted) || network.name(path).to_lowercase().contains(wanted)
            }).collect(),
            _ => (0..self.peers.len()).filter(|&at| wanted.is_empty() || {
                let (name, below) = self.peer(self.peers[at].0);
                name.to_lowercase().contains(wanted) || below.contains(wanted)
            }).collect(),
        }
    }
    fn count(&self, page: usize) -> usize {
        match page {
            TRAFFIC | EATERS => self.programs.len(),
            PROGRAM | PEERS => self.peers.len(),
            _ => self.firsts().count(),
        }
    }
    fn has_field(&self, page: usize) -> bool {
        matches!(page, EATERS | PEERS) && self.count(page) > MANY
    }
    /// Karte mit der Kurve
    fn chart_card(&self, page: usize, client: &Rect, scroll: i32) -> Rect {
        match page {
            TRAFFIC => whole(client, top(page, client, scroll), KEYS + TALL + AXIS),
            _ => whole(client, top(page, client, scroll) + network::ABOVE + 14, KEYS + SMALL + AXIS),
        }
    }
    /// Oberkante der Liste
    fn list_top(&self, page: usize, client: &Rect, scroll: i32) -> i32 {
        match page {
            TRAFFIC | PROGRAM => self.chart_card(page, client, scroll).bottom + NEXT_CARD,
            _ => top(page, client, scroll) + if self.has_field(page) { 46 } else { 0 },
        }
    }
    pub fn bottom(&self, page: usize, client: &Rect, scroll: i32) -> i32 {
        let shown = self.shown.len();
        let more = matches!(page, TRAFFIC | PROGRAM) && shown < self.count(page);
        self.list_top(page, client, scroll) + ROW * (shown.max(1) + usize::from(more)) as i32
    }
    pub unsafe fn arrange(&self, page: usize, client: &Rect, scroll: i32, shown: bool) {
        let area = whole(client, top(page, client, scroll), 32);
        SetWindowPos(self.field, 0, area.left, area.top, area.width().min(320), 32, if shown && self.has_field(page) { 0x54 } else { 0x94 });
    }
    pub fn items(&self, page: usize, client: &Rect, scroll: i32) -> Vec<(Rect, Action)> {
        let mut items = Vec::new();
        if has_spans(page) {
            items.extend(span_items(client, scroll));
        }
        let (first, shown) = (self.list_top(page, client, scroll), &self.shown);
        let row = |at: usize| whole(client, first + ROW * at as i32, ROW);
        if matches!(page, TRAFFIC | EATERS | FRESH) {
            // Die Sammelzeile für alle ohne eigenen Platz führt nirgends hin.
            let leads = |at: usize| page == FRESH || self.programs[at].0 != 0;
            items.extend(shown.iter().enumerate().filter(|one| leads(*one.1)).map(|(place, &at)| (row(place), Action::Traffic(Do::Program(at)))));
        }
        if matches!(page, TRAFFIC | PROGRAM) && shown.len() < self.count(page) {
            items.push((row(shown.len()), Action::Page(if page == TRAFFIC { EATERS } else { PEERS })));
        }
        items
    }

    // Abschnitt auf der Seite „Netzwerk“

    fn section(client: &Rect, above: i32) -> Rect {
        whole(client, above + NEXT_CARD, 5 * ROW)
    }
    pub fn section_bottom(&self, client: &Rect, above: i32) -> i32 {
        if self.history.is_some() { Self::section(client, above).bottom } else { above }
    }
    pub fn section_items(&self, client: &Rect, above: i32) -> Vec<(Rect, Action)> {
        if self.history.is_none() {
            return Vec::new();
        }
        let card = Self::section(client, above);
        let row = |at: i32| Rect { top: card.top + ROW * at, bottom: card.top + ROW * (at + 1), ..card };
        let right = card.right - TILE_GAP;
        let mut items = vec![(row(0), Action::Page(TRAFFIC)), (row(1), Action::Page(FRESH)), (Rect::sized(right - 44, row(2).top + 15, 44, 24), Action::Traffic(Do::Record))];
        items.extend(choice(right, row(3).top + 13, &KEEPS).into_iter().enumerate().map(|(at, area)| (area, Action::Traffic(Do::Keep(at)))));
        items.push((Rect::sized(right - 96, row(4).top + 11, 96, 32), Action::Traffic(Do::Clear)));
        items
    }
    pub unsafe fn paint_section(&self, app: &App, dc: u64, client: &Rect, above: i32, section: u64) {
        let Some(history) = &self.history else { return };
        let card = Self::section(client, above);
        write(dc, section, Rect { top: card.top - 35, bottom: card.top - 9, ..card }, INK, "Verlauf", LINE);
        crate::card(dc, &card);
        let row = |at: i32| Rect { top: card.top + ROW * at, bottom: card.top + ROW * (at + 1), ..card };
        let today = if self.today == 0 { "Heute noch nichts".into() } else { format!("Heute {}", amount([self.today, 0])) };
        let newest = self.firsts().next().map_or("Noch keins".into(), |first| {
            let day = self.day(first.time);
            format!("{}, {}", app.network.name(&first.path), if first.time + DAY >= self.midnight { day.to_lowercase() } else { day })
        });
        for (at, name, value, page) in [(0, "Verlauf ansehen", today, TRAFFIC), (1, "Neu im Netz", newest, FRESH)] {
            let area = row(at);
            way(app, dc, &area, Action::Page(page), at == 0);
            let room = state(dc, &area, &value, NORMAL.width(name, 14) + 40);
            label(dc, &area, name, "", room);
        }
        (2..5).for_each(|at| line(dc, &row(at)));
        label(dc, &row(2), "Verlauf aufzeichnen", "Nur Mengen und Gegenstellen, nie Inhalte. Bleibt auf diesem Rechner.", 60);
        label(dc, &row(3), "Aufbewahren", "", 220);
        label(dc, &row(4), "Bisherigen Verlauf löschen", "", 112);
        paint_choice(app, dc, choice(card.right - TILE_GAP, row(3).top + 13, &KEEPS), &KEEPS, history.keep as usize, Do::Keep);
        for (area, action) in self.section_items(client, above) {
            match action {
                Action::Traffic(Do::Record) => app.switch(dc, &area, action, history.on),
                Action::Traffic(Do::Clear) => app.button(dc, &area, action, "Löschen …"),
                _ => {}
            }
        }
    }

    // Zeichnen

    /// „Heute“, „Gestern“, „24. Dezember“, aus einem anderen Jahr mit der Zahl
    fn day(&self, minute: u32) -> String {
        if minute >= self.midnight {
            return "Heute".into();
        }
        if minute + DAY >= self.midnight {
            return "Gestern".into();
        }
        let (then, now) = (parts(minute), parts(self.now));
        let year = if then[0] == now[0] { String::new() } else { format!(" {}", then[0]) };
        format!("{}. {}{year}", then[3], MONTHS[usize::from(then[1]).clamp(1, 12) - 1])
    }
    /// Name und Adresse, ohne Namen nur die Adresse
    fn peer(&self, at: u16) -> (String, String) {
        let Some(peer) = self.history.as_ref().and_then(|history| history.peers.get(usize::from(at))).filter(|_| at != 0) else {
            return ("Weitere Gegenstellen".into(), String::new());
        };
        let address = as_v4(peer.ip).map_or_else(|| format!("{}", core::net::Ipv6Addr::from(peer.ip)), |ip| format!("{}", core::net::Ipv4Addr::from(ip)));
        if peer.name.is_empty() { (address, String::new()) } else { (peer.name.clone(), address) }
    }
    pub unsafe fn paint(&self, app: &App, dc: u64, client: &Rect, section: u64) {
        let page = app.page;
        if has_spans(page) {
            self.paint_spans(app, dc, client);
        }
        if page == TRAFFIC {
            self.paint_chart(app, dc, client, section);
        }
        self.paint_list(app, dc, client, section);
    }
    pub unsafe fn paint_spans(&self, app: &App, dc: u64, client: &Rect) {
        paint_choice(app, dc, spans(client, app.scroll), &SPANS, self.span, Do::Span);
    }
    /// Programme oder Gegenstellen mit ihren Mengen, oder wer neu ist
    pub unsafe fn paint_list(&self, app: &App, dc: u64, client: &Rect, section: u64) {
        let (page, normal, bold) = (app.page, GetStockObject(17), app.letters[1]);
        let (first, shown) = (self.list_top(page, client, app.scroll), &self.shown);
        let more = matches!(page, TRAFFIC | PROGRAM) && shown.len() < self.count(page);
        let card = whole(client, first, ROW * (shown.len().max(1) + usize::from(more)) as i32);
        if matches!(page, TRAFFIC | PROGRAM) {
            write(dc, section, Rect { top: card.top - 35, bottom: card.top - 9, ..card }, INK, if page == TRAFFIC { "Programme" } else { "Gegenstellen" }, LINE);
        }
        crate::card(dc, &card);
        if shown.is_empty() {
            let text = match page {
                _ if self.count(page) > 0 => "Nichts gefunden",
                _ if self.history.is_none() => "Der Verlauf lässt sich gerade nicht lesen.",
                _ if self.history.as_ref().is_some_and(|history| !history.on) => "Das Aufzeichnen ist ausgeschaltet.",
                FRESH => "Noch wollte kein neues Programm ins Netz.",
                _ => "In dieser Zeit wurde nichts übertragen.",
            };
            write(dc, normal, Rect { left: card.left + TILE_GAP, ..card }, MUTED, text, LINE);
        }
        let most = self.programs.iter().map(|one| one.1[0].saturating_add(one.1[1])).max().unwrap_or(0);
        for (place, &at) in shown.iter().enumerate() {
            let area = whole(client, first + ROW * place as i32, ROW);
            if area.bottom < 0 || area.top > client.bottom {
                continue;
            }
            if matches!(page, PROGRAM | PEERS) {
                if place > 0 {
                    line(dc, &area);
                }
                let (number, moved) = self.peers[at];
                let (name, below) = self.peer(number);
                label(dc, &area, &name, &below, SUM_WIDTH + 8);
                write(dc, bold, Rect { left: area.right - TILE_GAP - SUM_WIDTH, right: area.right - TILE_GAP, ..area }, INK, &amount(moved), LINE | 2);
                continue;
            }
            let text = Rect { left: area.left + network::TILE + 14, ..area };
            if page == FRESH {
                let Some(first) = self.firsts().nth(at) else { continue };
                way(app, dc, &area, Action::Traffic(Do::Program(at)), place == 0);
                app.network.tile(dc, area.left + TILE_GAP, area.top + (ROW - network::TILE) / 2, &first.path);
                let room = state(dc, &area, app.network.state_of(&first.path).unwrap_or(if first.allowed { "Erlaubt" } else { "Blockiert" }), 0);
                label(dc, &text, &app.network.name(&first.path), &format!("{}, {}", self.day(first.time), clock_text(first.time)), room);
                continue;
            }
            let (number, moved) = self.programs[at];
            let path = self.path(number);
            if number == 0 {
                line(dc, &area);
            } else {
                way(app, dc, &area, Action::Traffic(Do::Program(at)), place == 0);
                app.network.tile(dc, area.left + TILE_GAP, area.top + (ROW - network::TILE) / 2, path);
            }
            let sum = Rect { left: area.right - TILE_GAP - 28 - SUM_WIDTH, right: area.right - TILE_GAP - 28, ..area };
            write(dc, bold, sum, INK, &amount(moved), LINE | 2);
            // Im schmalen Fenster ist der Name wichtiger.
            let mut room = SUM_WIDTH + 36;
            if area.width() >= 460 {
                let place = Rect::sized(sum.left - 14 - BAR_WIDTH, area.top + (ROW - 6) / 2, BAR_WIDTH, 6);
                bar(dc, &place, color(ELEVATED), &[(moved[0].saturating_add(moved[1]), color(tint().map_or(ACCENT, grafik::readable)))], most);
                room += 14 + BAR_WIDTH + 14;
            }
            if number == 0 {
                label(dc, &text, "Weitere Programme", "", room);
            } else {
                label(dc, &text, &app.network.name(path), &app.network.maker(path, false), room);
            }
        }
        if more {
            let area = whole(client, first + ROW * shown.len() as i32, ROW);
            let (target, name) = if page == TRAFFIC { (EATERS, "Alle Programme anzeigen") } else { (PEERS, "Alle Gegenstellen anzeigen") };
            way(app, dc, &area, Action::Page(target), false);
            let room = state(dc, &area, &format!("{}", self.count(page)), 0);
            label(dc, &area, name, "", room);
        }
    }
    /// Karte mit Summen, Kurve und Zeiten
    pub unsafe fn paint_chart(&self, app: &App, dc: u64, client: &Rect, section: u64) {
        let card = self.chart_card(app.page, client, app.scroll);
        crate::card(dc, &card);
        let normal = GetStockObject(17);
        let (mut left, inner) = (card.left + TILE_GAP, card.width() - 2 * TILE_GAP);
        for (way, (name, ink)) in [("Empfangen", RECEIVED), ("Gesendet", SENT)].into_iter().enumerate() {
            let sum = amount([self.curve.iter().fold(0u64, |sum, one| sum.saturating_add(one[way])), 0]);
            let area = Rect::sized(left, card.top + 13, card.right - TILE_GAP - left, 24);
            round(dc, &Rect::sized(left, area.top + 7, 10, 10), 5, gui::color(ink), gui::color(ink));
            let wide = NORMAL.width(name, 14);
            write(dc, normal, Rect { left: left + 18, ..area }, MUTED, name, LINE);
            write(dc, section, Rect { left: left + 18 + wide + 8, ..area }, INK, &sum, LINE);
            left += 18 + wide + 8 + measure(section, &sum.encode_utf16().collect::<Vec<_>>())[0] + 20;
        }
        let tall = card.height() - KEYS - AXIS;
        let area = Rect::sized(card.left + TILE_GAP, card.top + KEYS, inner, tall + 1);
        if area.bottom >= 0 && area.top <= client.bottom {
            self.paint_curve(dc, &area);
        }
        let axis = Rect::sized(area.left, area.bottom + 3, inner, 28);
        let now = "Jetzt";
        write(dc, normal, axis, MUTED, now, LINE | 2);
        let mut free = axis.left;
        let marks = self.marks();
        for (minute, text) in marks.iter().step_by(if app.page == TRAFFIC { 1 } else { 2 }) {
            let wide = NORMAL.width(text, 14);
            let whole = (self.frame.count.max(2) as i64 - 1) * i64::from(self.frame.step);
            let middle = axis.left + (i64::from(inner) * i64::from(minute - self.frame.from) / whole) as i32;
            let place = (middle - wide / 2).max(axis.left);
            // Was an seinen Nachbarn stieße, fällt weg.
            if place < free || place + wide + 16 > axis.right - NORMAL.width(now, 14) {
                continue;
            }
            free = place + wide + 16;
            write(dc, normal, Rect { left: place, right: place + wide + 4, ..axis }, MUTED, text, LINE);
        }
    }
    /// Zeiten unter der Kurve
    fn marks(&self) -> Vec<(u32, String)> {
        let from = self.frame.from;
        match self.span {
            HOUR_SPAN => [60u32, 45, 30, 15].iter().map(|&ago| (from + 60 - ago, if ago == 60 { "Vor 60 Minuten".into() } else { format!("{ago}") })).collect(),
            DAY_SPAN => {
                let hours = (self.now - from) / 60;
                let step = if hours >= 12 { 6 } else if hours >= 6 { 3 } else if hours >= 3 { 2 } else { 1 };
                (0..=hours).step_by(step).map(|hour| (from + 60 * hour, if hour == 0 { "0 Uhr".into() } else { format!("{hour}") })).collect()
            }
            WEEK_SPAN => (0..7).map(|day| from + day * DAY).map(|minute| {
                (minute, ["So", "Mo", "Di", "Mi", "Do", "Fr", "Sa"][usize::from(parts(minute + 180)[2]) % 7].into())
            }).collect(),
            _ => (0..30).step_by(7).map(|day| from + day * DAY).map(|minute| {
                let then = parts(minute + 180);
                (minute, format!("{}. {}", then[3], MONTHS[usize::from(then[1]).clamp(1, 12) - 1]))
            }).collect(),
        }
    }
    unsafe fn paint_curve(&self, dc: u64, area: &Rect) {
        let back = grafik::washed(SURFACE, tint());
        let Some(mut image) = Surface::scaled(area.width(), area.height(), wallpaper::scale(), back) else { return };
        let mut canvas = Canvas::new(&mut image);
        let (width, height) = (i64::from(area.width()) * 256, i64::from(area.height() - 3) * 256);
        let most = limit(self.curve.iter().flatten().copied().max().unwrap_or(0)).max(1);
        let last = self.curve.len().max(2) as i64 - 1;
        let points = |value: &dyn Fn([u64; 2]) -> u64| -> Vec<(i32, i32)> {
            let mut all: Vec<_> = self.curve.iter().enumerate().map(|(at, &one)| {
                ((width * at as i64 / last) as i32, (256 + height - (i128::from(height) * i128::from(value(one)) / i128::from(most)) as i64) as i32)
            }).collect();
            // Kurz nach Mitternacht gibt es erst ein Stück.
            if let [only] = all[..] {
                all.push((width as i32, only.1));
            }
            all
        };
        let [received, sent, both] = [points(&|one| one[0]), points(&|one| one[1]), points(&|one| one[0].min(one[1]))];
        let ground = ((area.height() - 1) * 256) as i32;
        let (under, over) = (mix(back, RECEIVED, 33), mix(back, SENT, 33));
        for (points, color) in [(&received, under), (&sent, over), (&both, mix(under, SENT, 33))] {
            let (Some(first), Some(end)) = (points.first(), points.last()) else { continue };
            let mut path = Path::default();
            path.polygon([(first.0, ground)].into_iter().chain(points.iter().copied()).chain([(end.0, ground)]));
            canvas.path(path, color);
        }
        for part in 0..3 {
            canvas.blend(&Rect::sized(0, (area.height() - 1) * part / 2, area.width(), 1), 0x55555f, 34);
        }
        // Ohne Verkehr stünde sonst nur ein Strich auf der Grundlinie.
        for (points, way, color) in [(&received, 0, RECEIVED), (&sent, 1, SENT)] {
            if self.curve.iter().any(|one| one[way] != 0) {
                stroke(&mut canvas, points, 256, color, false);
            }
        }
        let bounds = image.bounds();
        let pixels: Vec<u32> = (0..bounds.bottom).flat_map(|y| image.read(y)).map(|&pixel| pixel | 0xff00_0000).collect();
        NyuDrawPixels(dc, area, pixels.as_ptr(), bounds.right, bounds.bottom);
    }
}
/// Text rechts vor dem Pfeil. Liefert, wie viel Platz er braucht. `left` gehört dem Namen.
unsafe fn state(dc: u64, area: &Rect, text: &str, left: i32) -> i32 {
    let width = (NORMAL.width(text, 14) + 2).min(area.width() - 2 * TILE_GAP - 28 - left);
    write(dc, GetStockObject(17), Rect::sized(area.right - TILE_GAP - 28 - width, area.top, width, area.height()), MUTED, text, LINE | 2);
    width + 40
}

/// Holt die Zahlen neu.
pub unsafe fn refresh(window: u64) {
    let Some(app) = app(window) else { return };
    app.traffic.history = read();
    app.traffic.ticks = 0;
    settle(window);
}
/// Rechnet neu aus, was zu sehen ist.
unsafe fn settle(window: u64) {
    let Some(app) = app(window) else { return };
    app.traffic.sum_up(app.page, app.network.chosen());
    app.network.also(window, app.traffic.wanted(app.page));
    filter(window);
}
/// Sucht die Zeilen heraus und zeichnet neu, auch wenn ein Name bekannt oder etwas gesucht wird.
pub unsafe fn filter(window: u64) {
    let Some(app) = app(window) else { return };
    app.traffic.shown = app.traffic.find(app.page, &app.network);
    // Steht jetzt ein anderes Programm in der Zeile, soll die Tastatur nicht das falsche öffnen.
    if matches!(app.focus, Action::Traffic(Do::Program(_))) && !app.items(&size(window)).iter().any(|item| item.1 == app.focus) {
        app.focus = app.home();
    }
    scroll(window, 0);
    repaint(window);
}
/// Jede Sekunde, solange eine Seite unter „Netzwerk“ offen ist
pub unsafe fn tick(window: u64) {
    let Some(app) = app(window) else { return };
    app.traffic.ticks += 1;
    if app.traffic.ticks >= EVERY {
        refresh(window);
    }
}
unsafe fn sure(window: u64, text: &str) -> bool {
    // MB_YESNO, MB_ICONWARNING, MB_DEFBUTTON2: Ein Druck auf Enter soll nichts löschen. 6 = IDYES
    MessageBoxW(window, wide(text).as_ptr(), wide(NAME).as_ptr(), 0x134) == 6
}
pub unsafe fn act(window: u64, what: Do) {
    let Some(app) = app(window) else { return };
    let page = &mut app.traffic;
    let action = match what {
        Do::Span(at) => {
            page.span = at;
            return settle(window);
        }
        Do::Program(at) => {
            let path = if app.page == FRESH { page.firsts().nth(at).map(|first| first.path.clone()) } else { page.programs.get(at).map(|one| page.path(one.0).into()) };
            let Some(path) = path.filter(|path: &String| !path.is_empty()) else { return };
            app.network.choose(path, app.page);
            return crate::act(window, Action::Page(PROGRAM));
        }
        Do::Record => match &page.history {
            Some(history) if history.on => HISTORY_OFF,
            _ => HISTORY_ON,
        },
        Do::Keep(at) => {
            let Some(history) = &page.history else { return };
            // Kürzer heißt, dass Älteres sofort weg ist.
            if history.loses(Keep::ALL[at], page.now) && !sure(window, &format!("Nur noch {} aufbewahren?\n\nÄlteres wird sofort gelöscht. Das lässt sich nicht rückgängig machen.", ["eine Woche", "einen Monat", "ein Jahr"][at])) {
                return;
            }
            [HISTORY_WEEK, HISTORY_MONTH, HISTORY_YEAR][at]
        }
        Do::Clear => {
            if !sure(window, "Den bisherigen Netzwerkverlauf löschen?\n\nDas lässt sich nicht rückgängig machen. Was Programme dürfen, ändert sich dadurch nicht.") {
                return;
            }
            HISTORY_CLEAR
        }
    };
    let done = NyuChangeFirewall(null(), 0, action) == Status::SUCCESS;
    refresh(window);
    complain(window, if done { Ok(()) } else { Err(FAILED) });
}
