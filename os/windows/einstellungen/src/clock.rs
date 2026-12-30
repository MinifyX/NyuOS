// SPDX-License-Identifier: GPL-2.0-or-later
//! Seite „Datum und Uhrzeit“ mit dem Kalender und dahinter Zeitzone, Uhr und Darstellung. Gestellt wird im Kernel, hier stehen nur Anzeige und Wünsche.
use crate::{color, look::{way, ROW}, name, taskbar, wide, write, Action, App, CLOCK, DISPLAY, EDGE, HEAD, LINE, SET, side, TILE_GAP, ZONES};
use alloc::{format, string::String, vec::Vec};
use client::ntdll::*;
use grafik::{theme::*, Rect, BOLD};
use gui::*;
use uhrwerk::towns;
use nt::{clock::*, zone::{Zone, PLACES}, Status};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn FileTimeToSystemTime(time: *const nt::Full, parts: *mut [u16; 8]) -> i32;
    fn SystemTimeToFileTime(parts: *const [u16; 8], time: *mut nt::Full) -> i32;
}
const SERVER: i32 = 46;
const OWN: i32 = 62;
const HAND: i32 = 128;
/// Karte der Zeitzone, geschlossen und der Kopf mit dem Eingabefeld
const ZONE: i32 = 62;
const HIT: i32 = 50;
/// Kennung des Eingabefelds für die Zeitzone
pub const FIELD: u64 = 3;
const DAYS: [&str; 7] = ["Sonntag", "Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag"];
pub const MONTHS: [&str; 12] = ["Januar", "Februar", "März", "April", "Mai", "Juni", "Juli", "August", "September", "Oktober", "November", "Dezember"];
/// Was sich von Hand stellen lässt: Name, Stelle in SYSTEMTIME, kleinster und größter Wert
const PARTS: [(&str, usize, u16, u16); 5] = [("Tag", 3, 1, 31), ("Monat", 1, 1, 12), ("Jahr", 0, 2026, 2099), ("Stunde", 4, 0, 23), ("Minute", 5, 0, 59)];

pub struct Page {
    info: ClockInfo,
    now: [u16; 8],
    /// Von Hand gewählt, noch nicht gestellt
    wanted: [u16; 8],
    /// Eingabefeld für einen eigenen Zeitserver
    field: u64,
    /// Eingabefeld für die Zeitzone
    town: u64,
    /// Solange man eine Zeitzone sucht: Inhalt der Liste, Treffer und ob schon etwas dasteht
    search: Option<(String, Vec<towns::Hit>, bool)>,
}
fn zone(info: &ClockInfo) -> Zone {
    PLACES[(info.zone as usize).min(PLACES.len() - 1)].zone()
}
unsafe fn read() -> (ClockInfo, [u16; 8]) {
    let (mut info, mut time, mut parts) = (ClockInfo::default(), 0, [0; 8]);
    NyuQueryClock(&mut info);
    NtQuerySystemTime(&mut time);
    FileTimeToSystemTime(&zone(&info).to_local(time), &mut parts);
    (info, parts)
}
/// Welcher Ort aus `PLACES` gilt, und die Zeit jetzt
pub unsafe fn here() -> (usize, u64) {
    let (mut info, mut now) = (ClockInfo::default(), 0);
    NyuQueryClock(&mut info);
    NtQuerySystemTime(&mut now);
    ((info.zone as usize).min(PLACES.len() - 1), now)
}
/// Dieser Zeitpunkt nach der Uhr hier, und vor wie vielen Tagen das war
pub unsafe fn local(time: u64) -> ([u16; 8], u64) {
    const DAY: u64 = 864_000_000_000;
    let (mut info, mut now, mut parts) = (ClockInfo::default(), 0, [0; 8]);
    NyuQueryClock(&mut info);
    NtQuerySystemTime(&mut now);
    let [then, now] = [time, now].map(|time| zone(&info).to_local(time));
    FileTimeToSystemTime(&then, &mut parts);
    (parts, (now / DAY).saturating_sub(then / DAY))
}
impl Page {
    pub unsafe fn new(window: u64) -> Self {
        let (info, now) = read();
        // WS_CHILD, WS_CLIPSIBLINGS, WS_TABSTOP, ES_AUTOHSCROLL. Zu sehen ist es erst auf dieser Seite.
        let field = CreateWindowExW(0x200, wide("EDIT").as_ptr(), wide("").as_ptr(), 0x4401_0080, 0, 0, 10, 10, window, 1, 0, 0);
        SendMessageW(field, 0x30, GetStockObject(17), 0);
        SendMessageW(field, 0xc5, 250, 0);
        let town = CreateWindowExW(0x200, wide("EDIT").as_ptr(), wide("").as_ptr(), 0x4401_0080, 0, 0, 10, 10, window, FIELD, 0, 0);
        SendMessageW(town, 0x30, GetStockObject(17), 0);
        SendMessageW(town, 0xc5, 60, 0);
        SendMessageW(town, 0x1501, 1, wide("Stadt, Land oder Kürzel").as_ptr() as i64);
        let page = Page { info, now, wanted: now, field, town, search: None };
        if page.server().is_none() {
            SetWindowTextW(field, wide(page.servers()).as_ptr());
        }
        page
    }
    fn servers(&self) -> &str {
        core::str::from_utf8(&self.info.servers[..(self.info.length as usize).min(256)]).unwrap_or("")
    }
    /// Stelle in der Auswahl, `None` = ein eigener
    fn server(&self) -> Option<usize> {
        SERVERS.iter().position(|server| server.1 == self.servers())
    }
    /// Sieht nach. Hat sich etwas Sichtbares geändert?
    pub unsafe fn refresh(&mut self) -> bool {
        let (info, now) = read();
        let same = now[..7] == self.now[..7] && (info.zone, info.automatic, info.state, info.last) == (self.info.zone, self.info.automatic, self.info.state, self.info.last)
            && info.servers == self.info.servers;
        if info.automatic != self.info.automatic || info.zone != self.info.zone {
            self.wanted = now;
        }
        (self.info, self.now) = (info, now);
        !same
    }
    /// Öffnet oder schließt die Suche nach einer Zeitzone.
    unsafe fn set_search(&mut self, open: bool) {
        // Die Liste ist groß und wird nur jetzt gebraucht.
        let list = || crate::wallpaper::read_file(towns::FILE).and_then(|bytes| String::from_utf8(bytes).ok()).unwrap_or_default();
        self.search = open.then(|| (list(), Vec::new(), false));
        SetWindowTextW(self.town, wide("").as_ptr());
    }
    /// Im Feld steht etwas anderes.
    pub unsafe fn find(&mut self) {
        if let Some((list, hits, typed)) = &mut self.search {
            let text = String::from_utf16_lossy(&window_text(self.town));
            (*hits, *typed) = (towns::find(list, &text), !text.trim().is_empty());
        }
    }
    pub fn first_hit(&self) -> Option<Action> {
        self.search.as_ref().filter(|search| !search.1.is_empty()).map(|_| Action::Town(0))
    }
    pub fn is_town(&self, field: u64) -> bool {
        field == self.town
    }
    pub unsafe fn focus_town(&self) {
        if self.search.is_some() {
            SetFocus(self.town);
        }
    }
    /// Seitenwechsel: Wer zurückkommt, sieht die Seite wieder von vorn.
    pub unsafe fn leave(&mut self) {
        if self.search.is_some() {
            self.set_search(false);
        }
    }
    /// Die Karten einer Seite von oben nach unten, die zweite gibt es nur bei „Uhr stellen“ und auf der ersten Seite.
    pub fn places(&self, page: usize, client: &Rect, scroll: i32) -> [Rect; 2] {
        let (left, width) = (side(client) + EDGE, client.right - side(client) - 2 * EDGE);
        let (first, gap, second) = match page {
            SET => (144, 54, if self.info.automatic != 0 { SERVER * SERVERS.len() as i32 + OWN } else { HAND }),
            DISPLAY => (taskbar::display_height(width), 0, 0),
            ZONES => (match &self.search {
                Some((_, hits, _)) => ZONE + if hits.is_empty() { 46 } else { HIT * hits.len() as i32 + 8 },
                None => ZONE,
            }, 0, 0),
            _ => (3 * ROW, 54, taskbar::calendar_height(width)),
        };
        let first = Rect::sized(left, HEAD - scroll, width, first);
        [first, Rect::sized(left, first.bottom + gap, width, second)]
    }
    pub fn bottom(&self, page: usize, client: &Rect, scroll: i32) -> i32 {
        self.places(page, client, scroll)[1].bottom
    }
    pub fn items(&self, page: usize, client: &Rect, scroll: i32) -> Vec<(Rect, Action)> {
        let [first, second] = self.places(page, client, scroll);
        let right = first.right - TILE_GAP;
        let mut items = Vec::new();
        match page {
            SET => {
                items.push((Rect::sized(right - 120, first.top + 98, 120, 32), Action::Automatic));
                if self.info.automatic != 0 {
                    items.push((Rect::sized(right - 120 - 8 - 130, first.top + 98, 130, 32), Action::Sync));
                    items.extend((0..SERVERS.len()).map(|i| (Rect::sized(second.left, second.top + SERVER * i as i32, second.width(), SERVER), Action::Server(i))));
                    items.push((Rect::sized(right - 120, second.bottom - OWN + 15, 120, 32), Action::OwnServer));
                } else {
                    for i in 0..PARTS.len() {
                        let left = second.left + TILE_GAP + 78 * i as i32;
                        items.extend([(Rect::sized(left, second.top + 82, 30, 28), Action::Step(i, false)), (Rect::sized(left + 36, second.top + 82, 30, 28), Action::Step(i, true))]);
                    }
                    items.push((Rect::sized(right - 120, second.top + 80, 120, 32), Action::SetTime));
                }
            }
            DISPLAY => items = taskbar::display_items(&first),
            ZONES => {
                items.push((Rect::sized(right - 120, first.top + 15, 120, 32), Action::ChangeZone));
                if let Some((_, hits, _)) = &self.search {
                    items.extend((0..hits.len()).map(|i| (Rect::sized(first.left, first.top + ZONE + HIT * i as i32, first.width(), HIT), Action::Town(i))));
                }
            }
            _ => {
                items.extend((0..).zip([ZONES, SET, DISPLAY]).map(|(at, page)| (Rect::sized(first.left, first.top + ROW * at, first.width(), ROW), Action::Page(page))));
                items.extend(taskbar::calendar_items(&second));
            }
        }
        items
    }
    /// Schiebt das Eingabefeld an seinen Platz oder versteckt es.
    pub unsafe fn arrange(&self, page: usize, client: &Rect, scroll: i32, shown: bool) {
        let [zone, second] = [ZONES, SET].map(|page| self.places(page, client, scroll)[usize::from(page == SET)]);
        SetWindowPos(self.town, 0, zone.left + TILE_GAP, zone.top + 16, zone.width() - 2 * TILE_GAP - 130, 30, if shown && page == ZONES && self.search.is_some() { 0x54 } else { 0x94 });
        let shown = shown && page == SET && self.info.automatic != 0;
        // SWP_NOZORDER, SWP_NOACTIVATE und Zeigen oder Verstecken
        SetWindowPos(self.field, 0, second.left + 170, second.bottom - OWN + 16, second.width() - 170 - TILE_GAP - 130, 30, if shown { 0x54 } else { 0x94 });
    }
    /// Platz des Ladesymbols, solange die Zeitserver gefragt werden
    pub fn waiting(&self, client: &Rect, scroll: i32) -> Option<(i32, i32)> {
        let clock = self.places(SET, client, scroll)[0];
        let waits = self.info.automatic != 0 && matches!(self.info.state, SYNC_NEVER | SYNC_RUNNING);
        waits.then(|| (clock.right - TILE_GAP - 270 - crate::SPINNER, clock.top + 114 - crate::SPINNER / 2))
    }
    fn about(&self) -> String {
        if self.info.automatic == 0 {
            return "Aus. Die Uhr läuft weiter, wie du sie gestellt hast.".into();
        }
        match self.info.state {
            SYNC_DONE => {
                let mut parts = [0; 8];
                unsafe { FileTimeToSystemTime(&zone(&self.info).to_local(self.info.last), &mut parts) };
                let (late, millis) = (self.info.corrected >= 0, self.info.corrected.unsigned_abs() / 10_000);
                let size = if millis < 10_000 { format!("{millis} ms") } else { format!("{} s", millis / 1000) };
                let result = if millis == 0 { "Da stimmte die Uhr.".into() } else { format!("Da ging die Uhr {size} {}.", if late { "nach" } else { "vor" }) };
                format!("Zuletzt um {}. {result}", taskbar::time(taskbar::is_twelve(), parts[4], parts[5], None))
            }
            SYNC_FAILED => "Kein Zeitserver hat brauchbar geantwortet. Es geht bald von selbst weiter.".into(),
            SYNC_NO_NETWORK => "Wartet auf das Netzwerk.".into(),
            _ => "Fragt gerade die Zeitserver …".into(),
        }
    }
    pub unsafe fn act(&mut self, window: u64, action: Action) {
        let mut text = String::new();
        let (kind, value) = match action {
            Action::Automatic => (CLOCK_AUTOMATIC, u64::from(self.info.automatic == 0)),
            Action::Sync => (CLOCK_SYNC, 0),
            Action::Server(i) => {
                text = SERVERS[i].1.into();
                (CLOCK_SERVERS, 0)
            }
            Action::OwnServer => {
                text = String::from_utf16_lossy(&window_text(self.field)).split_whitespace().collect::<Vec<_>>().join(" ");
                (CLOCK_SERVERS, 0)
            }
            Action::ChangeZone => {
                let open = self.search.is_none();
                return self.set_search(open);
            }
            Action::Town(i) => {
                let Some(zone) = self.search.as_ref().and_then(|search| search.1.get(i)).map(|hit| hit.zone) else { return };
                self.set_search(false);
                (CLOCK_ZONE, zone as u64)
            }
            Action::Step(i, up) => {
                let (_, at, least, most) = PARTS[i];
                let value = &mut self.wanted[at];
                *value = match up {
                    true if *value >= most => least,
                    true => *value + 1,
                    false if *value <= least => most,
                    false => *value - 1,
                };
                self.wanted[3] = self.wanted[3].min(days(self.wanted[0], self.wanted[1]));
                return;
            }
            Action::SetTime => {
                let mut time = 0;
                (self.wanted[6], self.wanted[7]) = (0, 0);
                SystemTimeToFileTime(&self.wanted, &mut time);
                (CLOCK_TIME, zone(&self.info).to_utc(time))
            }
            _ => return,
        };
        let status = NyuChangeClock(kind, value, text.as_ptr(), text.len() as u64);
        self.refresh();
        if status != Status::SUCCESS {
            let message = if action == Action::OwnServer { "Das ist kein Name eines Zeitservers. Bis zu vier gehen, mit Leerzeichen getrennt." }
                else { "Die Einstellung ließ sich nicht speichern." };
            MessageBoxW(window, wide(message).as_ptr(), wide(crate::NAME).as_ptr(), 0x30);
        }
    }
    pub unsafe fn paint(&self, app: &App, dc: u64, client: &Rect) {
        let (normal, [large, section]) = (GetStockObject(17), app.fonts);
        let [clock, second] = self.places(app.page, client, app.scroll);
        let inner = |area: Rect| Rect { left: area.left + TILE_GAP, right: area.right - TILE_GAP, ..area };
        let head = |area: &Rect, text: &str| write(dc, section, Rect { top: area.top - 30, bottom: area.top - 4, ..*area }, INK, text, LINE);
        let line = |y: i32| fill(dc, &inner(Rect { top: y, bottom: y + 1, ..clock }), color(HAIRLINE));
        let now = &self.now;
        let mut time = 0;
        NtQuerySystemTime(&mut time);
        let here = zone(&self.info).minutes(time);
        let named = |zone: usize, named: bool| {
            let minutes = PLACES[zone].zone().minutes(time);
            let name = PLACES[zone].names[usize::from(PLACES[zone].zone().is_summer(time))];
            let name = if named { format!("{name}, ") } else { String::new() };
            format!("{name}UTC{}{}:{:02}", if minutes < 0 { '−' } else { '+' }, minutes.abs() / 60, minutes.abs() % 60)
        };
        if app.page == SET {
            crate::card(dc, &clock);
            // Gleich breite Ziffern, sonst wackelt die Uhr jede Sekunde.
            let mut place = inner(Rect { top: clock.top + 14, bottom: clock.top + 44, ..clock });
            for c in taskbar::time(taskbar::is_twelve(), now[4], now[5], Some(now[6])).chars() {
                let (inset, step) = BOLD.steady(c, 22);
                write(dc, large, Rect { left: place.left + inset, right: place.left + inset + 2 * step, ..place }, INK, c.encode_utf8(&mut [0; 4]), LINE);
                place.left += step;
            }
            write(dc, normal, inner(Rect { top: clock.top + 46, bottom: clock.top + 68, ..clock }), MUTED,
                &format!("{}, {}. {} {}", DAYS[usize::from(now[2]) % 7], now[3], MONTHS[(usize::from(now[1]) + 11) % 12], now[0]), LINE);
            line(clock.top + 84);
            let text = Rect { right: clock.right - TILE_GAP - if self.info.automatic != 0 { 270 } else { 130 }, ..inner(clock) };
            write(dc, normal, Rect { top: clock.top + 94, bottom: clock.top + 115, ..text }, INK, "Automatisch stellen", LINE);
            write(dc, normal, Rect { top: clock.top + 114, bottom: clock.top + 134, ..text }, MUTED, &self.about(), LINE);
            crate::card(dc, &second);
            if self.info.automatic != 0 {
                head(&second, "Zeitserver");
                line(second.bottom - OWN);
                write(dc, normal, inner(Rect { top: second.bottom - OWN, ..second }), INK, "Eigener", LINE);
            } else {
                head(&second, "Von Hand stellen");
                for (i, (name, at, ..)) in PARTS.iter().enumerate() {
                    let field = Rect::sized(second.left + TILE_GAP + 78 * i as i32, second.top + 14, 66, 22);
                    write(dc, normal, field, MUTED, name, LINE | 1);
                    write(dc, large, Rect { top: field.bottom + 4, bottom: field.bottom + 38, ..field }, INK, &format!("{:02}", self.wanted[*at]), LINE | 1);
                }
            }
        }
        if app.page == ZONES {
            crate::card(dc, &clock);
            let row = |top: i32| Rect { left: clock.left + TILE_GAP, right: clock.right - TILE_GAP - 130, top, bottom: top + 22 };
            match &self.search {
                None => {
                    let at = (self.info.zone as usize).min(PLACES.len() - 1);
                    write(dc, normal, row(clock.top + 10), INK, PLACES[at].cities, LINE);
                    write(dc, normal, row(clock.top + 30), MUTED, &named(at, true), LINE);
                }
                Some((_, hits, typed)) if hits.is_empty() => {
                    let text = if *typed { "Nichts gefunden." } else { "Zum Beispiel München, Japan, NYC oder MEZ" };
                    write(dc, normal, Rect { right: clock.right - TILE_GAP, ..row(clock.top + ZONE + 4) }, MUTED, text, LINE);
                }
                Some(_) => fill(dc, &Rect { left: clock.left + TILE_GAP, right: clock.right - TILE_GAP, top: clock.top + ZONE - 1, bottom: clock.top + ZONE }, color(HAIRLINE)),
            }
        }
        if app.page == DISPLAY {
            taskbar::paint_display(app, dc, &clock);
        }
        if app.page == CLOCK {
            crate::card(dc, &clock);
            head(&second, "Kalender");
            taskbar::paint_calendar(app, dc, &second);
        }
        for (area, action) in self.items(app.page, client, app.scroll).into_iter().filter(|(area, _)| area.bottom > 0 && area.top < client.bottom) {
            let (name, about, chosen) = match action {
                Action::Page(page) => {
                    way(app, dc, &area, action, page == ZONES);
                    let state = match page {
                        ZONES => {
                            let zone = (self.info.zone as usize).min(PLACES.len() - 1);
                            format!("{}, {}", PLACES[zone].cities.split(',').next().unwrap_or(""), named(zone, false))
                        }
                        SET if self.info.automatic == 0 => "Von Hand".into(),
                        SET => format!("Von selbst über {}", self.servers().split(' ').next().unwrap_or("")),
                        _ => taskbar::about_clock(),
                    };
                    crate::label(dc, &area, name(page), &state, 28);
                    continue;
                }
                Action::Server(i) => (SERVERS[i].0, String::from(SERVERS[i].1.split(' ').next().unwrap_or("")), self.server() == Some(i)),
                Action::ChangeZone => { app.button(dc, &area, action, if self.search.is_some() { "Abbrechen" } else { "Ändern" }); continue }
                Action::Town(i) => {
                    let Some(hit) = self.search.as_ref().and_then(|search| search.1.get(i)) else { continue };
                    if app.hot == Some(action) || app.keys && app.focus == action {
                        let area = Rect::new(area.left + 6, area.top + 4, area.right - 6, area.bottom);
                        round(dc, &area, CONTROL_RADIUS, color(ELEVATED), color(if app.keys && app.focus == action { CONTROL } else { ELEVATED }));
                    }
                    let there = PLACES[hit.zone].zone();
                    let mut parts = [0; 8];
                    FileTimeToSystemTime(&there.to_local(time), &mut parts);
                    let (name, place) = (Rect { top: area.top + 7, bottom: area.top + 28, ..inner(area) }, Rect { top: area.top + 26, bottom: area.top + 47, ..inner(area) });
                    write(dc, normal, Rect { right: name.right - 70, ..name }, INK, &hit.name, LINE);
                    write(dc, normal, Rect { left: name.right - 70, ..name }, INK, &taskbar::time(taskbar::is_twelve(), parts[4], parts[5], None), LINE | 2);
                    let day = if parts[3] == now[3] { "" } else if there.minutes(time) > here { "morgen, " } else { "gestern, " };
                    write(dc, normal, Rect { right: place.right - 190, ..place }, MUTED, &named(hit.zone, hit.named), LINE);
                    write(dc, normal, Rect { left: place.right - 180, ..place }, MUTED, &format!("{day}{}", towns::difference(there.minutes(time) - here)), LINE | 2);
                    continue;
                }
                Action::Automatic => { app.button(dc, &area, action, if self.info.automatic != 0 { "Ausschalten" } else { "Einschalten" }); continue }
                Action::Sync => { app.button(dc, &area, action, "Jetzt abgleichen"); continue }
                Action::OwnServer => { app.button(dc, &area, action, "Übernehmen"); continue }
                Action::SetTime => { app.button(dc, &area, action, "Uhr stellen"); continue }
                Action::Step(_, up) => { app.button(dc, &area, action, if up { "+" } else { "−" }); continue }
                _ => continue,
            };
            let focus = app.keys && app.focus == action;
            if focus || app.hot == Some(action) {
                let area = Rect::new(area.left + 6, area.top + 4, area.right - 6, area.bottom - 4);
                round(dc, &area, CONTROL_RADIUS, color(ELEVATED), color(if focus { CONTROL } else { ELEVATED }));
            }
            let text = Rect { left: area.left + TILE_GAP + 26, right: area.right - TILE_GAP, ..area };
            let ring = Rect::sized(area.left + TILE_GAP, area.top + (area.height() - 16) / 2, 16, 16);
            round(dc, &ring, 8, color(if chosen { INK } else { SURFACE }), color(if chosen { INK } else { CONTROL }));
            if chosen {
                round(dc, &ring.grown(-5), 3, color(SURFACE), color(SURFACE));
            }
            write(dc, normal, Rect { right: text.right - 190, ..text }, INK, name, LINE);
            write(dc, normal, Rect { left: text.right - 180, ..text }, MUTED, &about, LINE | 2);
        }
    }
}
fn days(year: u16, month: u16) -> u16 {
    match month {
        2 => 28 + u16::from(year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)),
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}
