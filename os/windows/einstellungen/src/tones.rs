// SPDX-License-Identifier: GPL-2.0-or-later
//! „Klänge“: Jeder Anlass lässt sich anhören, tauschen, leiser stellen und ausschalten. Was gilt, liest der Kernel beim nächsten Klang selbst
//! aus der Registry, wo es dort steht, beschreibt `nt::sounds`.
//!
//! Ein Schema ist ein Satz davon. „NyuOS“ hat nichts Eigenes. Wer darin etwas ändert, bekommt „Eigenes“, und jede weitere Änderung landet
//! gleich in dem Schema, das gerade gilt. So geht beim Wechseln nichts verloren.
use crate::{editor::ShellExecuteW, look::{way, ROW, TITLE}, slider::{self, Moving}, taskbar::{choose_from, knob, line, paint_choice}, *};
use client::{ntdll::NyuControlSound, Found, NO_HANDLE};
use grafik::sign::{self, Stroke};
use nt::{sound::{PLAY_ANYWAY, SOUND_PLAY}, sounds::{self, *}, Status};

#[bridge::import]
#[link(name = "winmm", kind = "raw-dylib")]
extern "system" {
    fn PlaySoundW(name: *const u16, module: u64, flags: u32) -> i32;
}
/// Macht aus einer Aufnahme einen Klang und meldet ihn mit `/klang` zurück.
const EDITOR: &str = r"C:\Programme\Klang bearbeiten.exe";
/// Ein eigener Klang ist dazugekommen, während das Fenster offen war.
pub const FRESH: u32 = 0x8018;
pub const FIND: u64 = 14;
const NAMING: u64 = 15;
/// Hier steht, welches Schema gilt, und darunter, welche es gibt.
const CHOSEN: &str = r"AppEvents\Schemes";
const NAMES: &str = r"AppEvents\Schemes\Names";
const PLAIN: &str = "NyuOS";
const MINE: &str = "Eigenes";
/// Länger soll der Name eines Schemas nicht sein.
const LONGEST: usize = 40;
const PERCENT: &str = "Prozent";
const STARTS: [(&str, &str); 4] = [("Perlen", "Systemstart Perlen"), ("Auftauchen", "Systemstart Auftauchen"), ("Zwei Töne", "Systemstart Zwei Töne"), ("Aus", "")];
const START: usize = number("SystemStart");
const FILTERS: [&str; 3] = ["Alle", "Geändert", "Aus"];
const FAILED: &str = "Das ließ sich nicht speichern.";
const PLAY: &[Stroke] = &[Stroke::Line(&[(70, 48), (150, 100), (70, 152), (70, 48)]), Stroke::Line(&[(82, 72), (128, 100), (82, 128), (82, 72)]), Stroke::Line(&[(94, 92), (106, 100), (94, 108)])];
const PAUSE: &[Stroke] = &[Stroke::Line(&[(68, 52), (68, 148)]), Stroke::Line(&[(76, 52), (76, 148)]), Stroke::Line(&[(124, 52), (124, 148)]), Stroke::Line(&[(132, 52), (132, 148)])];
const TRACK: i32 = 200;
/// Höhe einer Zeile beim Auswählen
const LOW: i32 = 46;
/// So viele stehen dort, bevor jemand alle sehen will.
const FEW: usize = 5;

#[derive(Clone, Copy, PartialEq)]
pub enum Do {
    All,
    Scheme,
    SaveAs,
    Save,
    Start(usize),
    Filter(usize),
    Play(usize),
    Choose(usize),
    Toggle(usize),
    /// Auf der Seite eines Klangs: der Regler und seine Taste daneben
    Loud,
    Hear,
    /// Einen aus der Liste anhören oder nehmen, `usize::MAX` ist „Kein Ton“
    Try(usize),
    Take(usize),
    More,
    Own,
    Apply,
    Reset,
}
#[derive(Clone, PartialEq)]
struct State {
    /// `None`: wie ab Werk, leer: still
    file: Option<String>,
    percent: u32,
}
impl State {
    fn is_on(&self, event: &Event) -> bool {
        !self.path(event).is_empty()
    }
    fn is_changed(&self) -> bool {
        self.file.is_some() || self.percent != LOUDEST
    }
    fn path(&self, event: &Event) -> String {
        self.file.clone().unwrap_or_else(|| if event.on { usual(event) } else { String::new() })
    }
    /// Was in der Übersicht daneben steht
    fn about(&self, event: &Event) -> String {
        let path = self.path(event);
        if path.is_empty() { "Kein Ton".into() } else if path == usual(event) { PLAIN.into() } else { stock(&path).map_or("Eigene Datei", |at| FILES[at].1).into() }
    }
}
fn place(file: &str) -> String {
    if file.is_empty() { String::new() } else { format!(r"{}\{file}.wav", sounds::MEDIA) }
}
fn usual(event: &Event) -> String {
    place(event.file)
}
/// Gehört diese Datei zu NyuOS?
fn stock(path: &str) -> Option<usize> {
    FILES.iter().position(|file| place(file.1).eq_ignore_ascii_case(path))
}
fn key(event: &Event) -> String {
    format!(r"{SCHEME}\{}\{}", event.app, event.key)
}
fn read(event: &Event) -> State {
    let percent = store::text(OWN, event.key).and_then(|text| text.parse().ok()).unwrap_or(LOUDEST);
    State { file: store::text(&format!(r"{}\.Current", key(event)), ""), percent: percent.min(LOUDEST) }
}
/// Schreibt einen Text oder nimmt ihn weg.
fn put(key: &str, name: &str, text: Option<&str>) -> bool {
    match text {
        Some(text) => store::set_text(key, name, text),
        None => {
            store::remove(key, name);
            true
        }
    }
}
fn percent(state: &State) -> Option<String> {
    (state.percent != LOUDEST).then(|| format!("{}", state.percent))
}
/// Was jetzt gilt
fn write_now(event: &Event, state: &State) -> bool {
    put(&format!(r"{}\.Current", key(event)), "", state.file.as_deref()) && put(OWN, event.key, percent(state).as_deref())
}
/// Dasselbe in einem Schema
fn write_scheme(scheme: &str, event: &Event, state: &State) -> bool {
    let key = format!(r"{}\{scheme}", key(event));
    put(&key, "", state.file.as_deref()) && put(&key, PERCENT, percent(state).as_deref())
}
fn read_scheme(scheme: &str, event: &Event) -> State {
    let key = format!(r"{}\{scheme}", key(event));
    State { file: store::text(&key, ""), percent: store::text(&key, PERCENT).and_then(|text| text.parse().ok()).unwrap_or(LOUDEST).min(LOUDEST) }
}
fn scheme() -> String {
    store::text(CHOSEN, "").filter(|name| !name.is_empty() && !name.starts_with('.')).unwrap_or_else(|| PLAIN.into())
}
fn schemes() -> Vec<String> {
    let mut all = vec![String::from(PLAIN)];
    all.extend(store::lines(NAMES, "Liste").into_iter().filter(|name| name != PLAIN));
    all
}
fn add_scheme(name: &str) -> bool {
    let mut all: Vec<String> = schemes().split_off(1);
    if !all.iter().any(|one| one == name) {
        all.push(name.into());
    }
    // Der eigene Name darunter ist für Programme, die hier wie unter Windows nachsehen.
    store::set_lines(NAMES, "Liste", &all) && store::set_text(&format!(r"{NAMES}\{name}"), "", name)
}
fn is_silent() -> bool {
    store::text(OWN, SILENT).as_deref() == Some("1")
}
/// Kurz, was gilt
pub fn about() -> String {
    if is_silent() { "Aus".into() } else { scheme() }
}
fn now() -> u64 {
    unsafe { GetTickCount64() as u64 }
}

pub struct Page {
    find: u64,
    name: u64,
    naming: bool,
    filter: usize,
    states: Vec<State>,
    /// Welche Dateien es gibt und wie viele Millisekunden sie dauern, in der Reihenfolge von `FILES`
    long: Vec<Option<u64>>,
    scheme: String,
    silent: bool,
    /// Der Klang, dessen Seite offen ist, und was dort gewählt, aber noch nicht übernommen ist
    open: usize,
    chosen: String,
    all: bool,
    held: bool,
    moving: Moving<usize>,
    /// Was gerade zu hören ist und bis wann
    heard: Option<(Do, u64)>,
}
struct Places {
    card: [Rect; 3],
    naming: Rect,
    head: Rect,
    filters: Rect,
    find: Rect,
    /// Überschrift und Zeilen je Gruppe
    groups: Vec<(usize, i32, Vec<(usize, Rect)>)>,
    bottom: i32,
}
struct Details {
    card: Rect,
    title: i32,
    rows: Vec<(usize, Rect)>,
    more: Option<Rect>,
    own: Rect,
    buttons: [Rect; 2],
}

impl Page {
    pub unsafe fn new(window: u64) -> Self {
        // WS_CHILD, WS_CLIPSIBLINGS, ES_AUTOHSCROLL
        let field = |border: u32, id: u64, longest: u64, hint: &str| {
            let field = CreateWindowExW(border, wide("EDIT").as_ptr(), null(), 0x4401_0080, 0, 0, 10, 10, window, id, 0, 0);
            SendMessageW(field, 0x30, GetStockObject(17), 0);
            SendMessageW(field, 0xc5, longest, 0);
            SendMessageW(field, 0x1501, 1, wide(hint).as_ptr() as i64);
            field
        };
        Page { find: field(0, FIND, 60, "Suchen"), name: field(0x200, NAMING, LONGEST as u64, "Name für dein Schema"), ..Page::bare() }
    }
    /// Ohne Eingabefelder, so reicht es, um etwas zu ändern.
    fn bare() -> Self {
        Page { find: 0, name: 0, naming: false, filter: 0, states: Vec::new(), long: Vec::new(),
            scheme: String::new(), silent: false, open: 0, chosen: String::new(), all: false, held: false, moving: Moving::default(), heard: None }
    }
    pub fn is_find(&self, field: u64) -> bool {
        field == self.find
    }
    pub fn is_name(&self, field: u64) -> bool {
        field == self.name
    }
    pub fn title(&self) -> &'static str {
        EVENTS[self.open].name
    }
    pub fn at(&self) -> usize {
        self.open
    }
    pub fn show(&mut self, at: usize) {
        self.open = at;
    }
    pub fn opened(&self) -> Action {
        Action::Tone(Do::Choose(self.open))
    }
    pub fn open(&mut self) {
        self.states = EVENTS.iter().map(read).collect();
        (self.scheme, self.silent, self.naming, self.all, self.held) = (scheme(), is_silent(), false, false, false);
        if self.long.is_empty() {
            self.long = unsafe { lengths() };
        }
        self.chosen = self.states[self.open].path(&EVENTS[self.open]);
    }
    pub fn leave(&mut self) {
        if self.heard.take().is_some() {
            unsafe { PlaySoundW(null(), 0, 0) };
        }
        self.held = false;
    }

    // ---- Wo alles liegt ----
    fn shown(&self) -> Vec<usize> {
        let wanted = String::from_utf16_lossy(&unsafe { window_text(self.find) }).trim().to_lowercase();
        (0..self.states.len()).filter(|&at| {
            let (event, state) = (&EVENTS[at], &self.states[at]);
            let fits = match self.filter {
                0 => true,
                1 => state.is_changed(),
                _ => !state.is_on(event),
            };
            // Der Startton steht schon oben.
            at != START && fits && wanted.split_whitespace().all(|word| format!("{} {} {}", event.name, event.about, GROUPS[event.group]).to_lowercase().contains(word))
        }).collect()
    }
    fn places(&self, client: &Rect, scroll: i32) -> Places {
        let (left, width) = (side(client) + EDGE, client.right - side(client) - 2 * EDGE);
        let first = Rect::sized(left, HEAD - scroll, width, RULE);
        let second = first.moved(0, RULE);
        let naming = Rect { top: second.bottom, bottom: second.bottom + if self.naming { 44 } else { 0 }, ..second };
        // Vier Wörter brauchen mehr Platz, als neben dem Namen frei ist, sobald das Fenster schmal wird.
        let third = Rect { top: naming.bottom, bottom: naming.bottom + if width < 520 { 92 } else { RULE }, ..second };
        let narrow = width < 480;
        let head = Rect::sized(left, third.bottom + 22, width, 32);
        let tools = if narrow { head.moved(0, 38) } else { head };
        let find = Rect { left: tools.right - if narrow { (width - 214).max(120) } else { 170 }, ..tools };
        let filters = if narrow { Rect { right: tools.left + 204, ..tools } } else { Rect { left: find.left - 238, right: find.left - 10, ..tools } };
        let (mut top, mut groups) = (tools.bottom + 14, Vec::new());
        let shown = self.shown();
        for group in 0..GROUPS.len() {
            let rows: Vec<usize> = shown.iter().copied().filter(|&at| EVENTS[at].group == group).collect();
            if rows.is_empty() {
                continue;
            }
            let title = top;
            top += TITLE;
            let rows: Vec<(usize, Rect)> = rows.into_iter().map(|at| {
                let row = Rect::sized(left, top, width, ROW);
                top += ROW;
                (at, row)
            }).collect();
            top += 18;
            groups.push((group, title, rows));
        }
        Places { card: [first, second, third], naming, head, filters, find, bottom: if groups.is_empty() { top + LOW } else { top - 18 }, groups }
    }
    /// Was zur Auswahl steht: der übliche und der gewählte, dann die der gleichen Gruppe, auf Wunsch alle kurzen
    fn offers(&self) -> Vec<usize> {
        let event = &EVENTS[self.open];
        let mut all: Vec<usize> = stock(&usual(event)).into_iter().chain(stock(&self.chosen)).collect();
        let near = EVENTS.iter().filter(|other| other.group == event.group && !other.file.is_empty()).filter_map(|other| stock(&usual(other)));
        // Wecker und Klingeltöne hören nicht von selbst auf.
        let rest = (0..FILES.len()).filter(|&at| !FILES[at].0.starts_with("Notification.Looping"));
        for at in near.chain(rest) {
            if !all.contains(&at) {
                all.push(at);
            }
        }
        all.dedup();
        all.retain(|&at| self.long.get(at).is_some_and(Option::is_some));
        if !self.all {
            all.truncate(FEW);
        }
        all
    }
    fn details(&self, client: &Rect, scroll: i32) -> Details {
        let (left, width) = (side(client) + EDGE, client.right - side(client) - 2 * EDGE);
        let card = Rect::sized(left, HEAD - scroll, width, RULE);
        let title = card.bottom + 20;
        let mut top = title + TITLE;
        let rows: Vec<_> = self.offers().into_iter().chain([usize::MAX]).map(|at| {
            let row = Rect::sized(left, top, width, LOW);
            top += LOW;
            (at, row)
        }).collect();
        let more = (!self.all).then(|| Rect::sized(left, top, width, LOW));
        top += if self.all { 0 } else { LOW };
        let own = Rect::sized(left, top + 16, width, RULE);
        let button = Rect::sized(left, own.bottom + 18, 124, 34);
        Details { card, title, rows, more, own, buttons: [button, Rect::sized(button.right + 10, button.top, 136, 34)] }
    }
    fn track(&self, card: &Rect) -> Rect {
        let long = TRACK.min(card.width() - 260).max(90);
        Rect::sized(card.right - TILE_GAP - 56 - long, card.top + 14, long, 32)
    }
    pub fn bottom(&self, page: usize, client: &Rect, scroll: i32) -> i32 {
        if page == TONE { self.details(client, scroll).buttons[0].bottom } else { self.places(client, scroll).bottom }
    }
    fn picks(area: &Rect, count: usize) -> Vec<Rect> {
        (0..count as i32).map(|at| Rect::new(area.left + 3 + (area.width() - 6) * at / count as i32, area.top + 2, area.left + 3 + (area.width() - 6) * (at + 1) / count as i32, area.bottom - 2)).collect()
    }
    fn starts(row: &Rect) -> Rect {
        if row.height() > RULE { Rect::sized(row.left + TILE_GAP, row.bottom - 42, row.width() - 2 * TILE_GAP, 32) } else { Rect::sized(row.right - TILE_GAP - 366, row.top + 14, 366, 32) }
    }
    pub fn items(&self, page: usize, client: &Rect, scroll: i32) -> Vec<(Rect, Action)> {
        let mut items = Vec::new();
        if page == TONE {
            let places = self.details(client, scroll);
            items.push((button(&places.card), Do::Hear));
            items.push((self.track(&places.card), Do::Loud));
            for (at, row) in &places.rows {
                if *at != usize::MAX {
                    items.push((button(row), Do::Try(*at)));
                }
                items.push((Rect { left: row.left + 54, ..*row }, Do::Take(*at)));
            }
            items.extend(places.more.map(|row| (row, Do::More)));
            items.push((Rect::sized(places.own.right - TILE_GAP - 120, places.own.top + 14, 120, 32), Do::Own));
            items.extend([(places.buttons[0], Do::Apply), (places.buttons[1], Do::Reset)]);
            return items.into_iter().map(|(area, what)| (area, Action::Tone(what))).collect();
        }
        let places = self.places(client, scroll);
        let [all, scheme, start] = &places.card;
        items.push((knob(all), Do::All));
        items.push((Rect::sized(scheme.right - TILE_GAP - 144 - 8 - 130, scheme.top + 14, 130, 32), Do::Scheme));
        items.push((Rect::sized(scheme.right - TILE_GAP - 144, scheme.top + 14, 144, 32), Do::SaveAs));
        if self.naming {
            items.push((Rect::sized(places.naming.right - TILE_GAP - 144, places.naming.top, 144, 32), Do::Save));
        }
        items.extend(Page::picks(&Page::starts(start), STARTS.len()).into_iter().enumerate().map(|(at, area)| (area, Do::Start(at))));
        items.extend(Page::picks(&places.filters, FILTERS.len()).into_iter().enumerate().map(|(at, area)| (area, Do::Filter(at))));
        for (at, row) in places.groups.iter().flat_map(|group| &group.2) {
            items.push((button(row), Do::Play(*at)));
            items.push((Rect::sized(row.right - TILE_GAP - 44 - 12 - 150, row.top + 11, 150, 32), Do::Choose(*at)));
            items.push((Rect::sized(row.right - TILE_GAP - 44, row.top + 15, 44, 24), Do::Toggle(*at)));
        }
        items.into_iter().map(|(area, what)| (area, Action::Tone(what))).collect()
    }
    /// Schiebt die Eingabefelder an ihren Platz oder versteckt sie.
    pub unsafe fn arrange(&self, page: usize, client: &Rect, scroll: i32, shown: bool) {
        let shown = shown && page == TONES;
        let places = self.places(client, scroll);
        let put = |field: u64, area: Rect, shown: bool| _ = SetWindowPos(field, 0, area.left, area.top, area.width(), area.height(), if shown && area.top >= 0 { 0x54 } else { 0x94 });
        put(self.find, Rect { left: places.find.left + 34, top: places.find.top + 6, right: places.find.right - 10, bottom: places.find.top + 26 }, shown);
        put(self.name, Rect { left: places.naming.left + TILE_GAP, right: places.naming.right - TILE_GAP - 154, bottom: places.naming.top + 32, ..places.naming }, shown && self.naming);
    }

    // ---- Zeichnen ----
    unsafe fn paint_play(&self, app: &App, dc: u64, area: &Rect, what: Do, strong: bool) {
        let action = Action::Tone(what);
        let (hot, focus) = (app.hot == Some(action), app.keys && app.focus == action);
        let tone = grafik::readable(page_color(SOUND));
        // Auf der Karte ist er grau, der für den ganzen Klang hat die Farbe des Bereichs.
        let back = if strong { tone } else if hot { wash(BORDER) } else { wash(ELEVATED) };
        let ink = if focus { color(INK) } else { gui::color(back) };
        round(dc, area, area.width() / 2, gui::color(back), ink);
        let strokes = if self.heard.is_some_and(|heard| heard.0 == what) { PAUSE } else { PLAY };
        let Some(mut image) = Surface::scaled(16, 16, wallpaper::scale(), back) else { return };
        sign::drawn(&mut Canvas::new(&mut image), strokes, 0, 0, 16, if strong { WHITE } else { wash(INK) }, 20);
        let side = image.bounds().right;
        let pixels: Vec<u32> = (0..side).flat_map(|y| image.read(y)).map(|&pixel| pixel | 0xff00_0000).collect();
        NyuDrawPixels(dc, &Rect::sized(area.left + 9, area.top + 9, 16, 16), pixels.as_ptr(), side, side);
    }
    pub unsafe fn paint(&self, app: &App, dc: u64, client: &Rect, section: u64) {
        if app.page == TONE {
            return self.paint_one(app, dc, client, section);
        }
        let places = self.places(client, app.scroll);
        let [all, scheme, start] = &places.card;
        card(dc, &all.join(start));
        line(dc, scheme);
        line(dc, start);
        label(dc, all, "Klänge des Systems", if self.silent { "NyuOS bleibt ganz still. Wecker klingeln trotzdem." } else { "Aus heißt: NyuOS bleibt ganz still. Wecker klingeln trotzdem." }, 60);
        label(dc, scheme, "Schema", "Änderungen kommen in ein eigenes", 300);
        let top = Rect { bottom: start.top + RULE, ..*start };
        label(dc, &top, STARTS_NAME, "Beim Einschalten", if start.height() > RULE { 0 } else { 378 });
        write(dc, section, places.head, INK, "Einzelne Töne", LINE);
        for area in [Page::starts(start), places.filters] {
            let back = if area == places.filters { BORDER } else { ELEVATED };
            round(dc, &area, CONTROL_RADIUS, color(back), color(back));
        }
        float(dc, &places.find, BUTTON_RADIUS, wash(SURFACE), Height::Button);
        if GetFocus() == self.find {
            round(dc, &places.find, BUTTON_RADIUS, color(SURFACE), gui::color(grafik::readable(page_color(SOUND))));
        }
        face::icon(dc, &Rect::sized(places.find.left + 10, places.find.top + 8, 16, 16), sign::LENS, MUTED, SURFACE);
        if places.groups.is_empty() {
            let area = Rect { top: places.bottom - LOW, bottom: places.bottom, ..places.head };
            write(dc, GetStockObject(17), area, MUTED, if self.filter == 1 { "Hier klingt alles wie ab Werk." } else { "Nichts gefunden" }, LINE);
        }
        let seen = |area: &Rect| area.bottom > 0 && area.top < client.bottom;
        for (group, title, rows) in &places.groups {
            write(dc, section, Rect { top: *title, bottom: title + TITLE - 6, ..places.head }, MUTED, GROUPS[*group], LINE);
            card(dc, &rows[0].1.join(&rows[rows.len() - 1].1));
            for (i, (at, row)) in rows.iter().enumerate().filter(|one| seen(&one.1.1)) {
                if i > 0 {
                    line(dc, row);
                }
                label(dc, &Rect { left: row.left + 46, ..*row }, EVENTS[*at].name, EVENTS[*at].about, 220);
            }
        }
        for (area, action) in self.items(TONES, client, app.scroll).into_iter().filter(|item| seen(&item.0)) {
            let Action::Tone(what) = action else { continue };
            match what {
                Do::All => app.switch(dc, &area, action, !self.silent),
                Do::Scheme => paint_choice(app, dc, &area, action, &self.scheme),
                Do::SaveAs => app.button(dc, &area, action, if self.naming { "Abbrechen" } else { "Speichern unter …" }),
                Do::Save => app.button(dc, &area, action, "Speichern"),
                Do::Start(at) => app.segment(dc, &area, action, self.states.get(START).is_some_and(|state| state.path(&EVENTS[START]) == place(STARTS[at].1)), STARTS[at].0),
                Do::Filter(at) => app.segment(dc, &area, action, self.filter == at, FILTERS[at]),
                Do::Play(_) => self.paint_play(app, dc, &area, what, false),
                Do::Choose(at) => paint_choice(app, dc, &area, action, &self.states[at].about(&EVENTS[at])),
                Do::Toggle(at) => app.switch(dc, &area, action, self.states[at].is_on(&EVENTS[at])),
                _ => {}
            }
        }
    }
    unsafe fn paint_one(&self, app: &App, dc: u64, client: &Rect, section: u64) {
        let places = self.details(client, app.scroll);
        let (normal, percent) = (GetStockObject(17), self.states[self.open].percent);
        card(dc, &places.card);
        let track = self.track(&places.card);
        label(dc, &Rect { left: places.card.left + 46, ..places.card }, "Lauter oder leiser", "Nur für diesen Ton", places.card.right - track.left);
        write(dc, normal, Rect { left: track.right + 8, right: places.card.right - TILE_GAP, ..places.card }, INK, &format!("{percent} %"), LINE | 2);
        write(dc, section, Rect { top: places.title, bottom: places.title + TITLE - 6, ..places.card }, INK, "Ton auswählen", LINE);
        let last = places.more.unwrap_or(places.rows[places.rows.len() - 1].1);
        card(dc, &places.rows[0].1.join(&last));
        let seen = |area: &Rect| area.bottom > 0 && area.top < client.bottom;
        let chosen = stock(&self.chosen);
        let own = !self.chosen.is_empty() && chosen.is_none();
        for (i, (at, row)) in places.rows.iter().enumerate().filter(|one| seen(&one.1.1)) {
            let action = Action::Tone(Do::Take(*at));
            let (hot, focus) = (app.hot == Some(action), app.keys && app.focus == action);
            if hot || focus {
                let area = Rect { left: row.left + 54, ..row.grown(-4) };
                round(dc, &area, CONTROL_RADIUS, color(ELEVATED), color(if focus { CONTROL } else { ELEVATED }));
            }
            if i > 0 && !hot && !focus {
                line(dc, row);
            }
            let name = match FILES.get(*at) {
                Some(file) if place(file.1) == usual(&EVENTS[self.open]) => format!("{} ({PLAIN})", file.1),
                Some(file) => file.1.into(),
                None => "Kein Ton".into(),
            };
            write(dc, normal, Rect { left: row.left + TILE_GAP + 46, right: row.right - 100, ..*row }, INK, &name, LINE);
            if let Some(long) = self.long.get(*at).copied().flatten() {
                write(dc, normal, Rect { right: row.right - TILE_GAP - 32, ..*row }, MUTED, &format!("{},{} s", long / 1000, long % 1000 / 100), LINE | 2);
            }
            if if *at == usize::MAX { self.chosen.is_empty() } else { chosen == Some(*at) } {
                let back = if hot || focus { ELEVATED } else { SURFACE };
                face::icon(dc, &Rect::sized(row.right - TILE_GAP - 20, row.top + 13, 20, 20), sign::CHECK, page_color(SOUND), back);
            }
        }
        if let Some(more) = &places.more {
            way(app, dc, more, Action::Tone(Do::More), false);
            write(dc, normal, Rect { left: more.left + TILE_GAP + 46, ..*more }, INK, "Alle Klänge zeigen", LINE);
        }
        card(dc, &places.own);
        mark(dc, sign::DIRECTORY, &Rect::sized(places.own.left + TILE_GAP - 2, places.own.top + 13, 34, 34), page_color(SOUND), SURFACE);
        let file = self.chosen.rsplit('\\').next().unwrap_or("");
        label(dc, &Rect { left: places.own.left + 46, ..places.own }, "Eigene Datei", if own { file } else { "Aus irgendeiner Aufnahme" }, 136);
        for (area, action) in self.items(TONE, client, app.scroll).into_iter().filter(|item| seen(&item.0)) {
            let Action::Tone(what) = action else { continue };
            match what {
                Do::Hear => self.paint_play(app, dc, &area, what, true),
                Do::Try(_) => self.paint_play(app, dc, &area, what, false),
                Do::Loud => {
                    let band = slider::band(&area);
                    if app.keys && app.focus == action {
                        round(dc, &band, CONTROL_RADIUS, color(SURFACE), color(INK));
                    }
                    let (inner, shown) = (band.grown(-1), self.moving.shown(self.open, area.width(), (percent as i32, LOUDEST as i32)));
                    face::drawing(dc, &inner, SURFACE, |canvas| slider::draw(canvas, &area.moved(-inner.left, -inner.top), &shown, SURFACE));
                }
                Do::Own => app.button(dc, &area, action, "Bearbeiten …"),
                Do::Apply => {
                    let new = self.chosen != self.states[self.open].path(&EVENTS[self.open]);
                    if new {
                        strong(dc, &area, page_color(SOUND), app.hot == Some(action) || app.keys && app.focus == action, "Übernehmen");
                    } else {
                        app.button(dc, &area, action, "Übernommen");
                    }
                }
                Do::Reset => app.button(dc, &area, action, "Wie ab Werk"),
                _ => {}
            }
        }
    }

    // ---- Der Regler ----
    pub fn is_held(&self) -> bool {
        self.held
    }
    fn value(&self) -> (i32, i32) {
        (self.states[self.open].percent as i32, LOUDEST as i32)
    }
    pub fn grab(&mut self, client: &Rect, scroll: i32, x: i32) {
        let track = self.track(&self.details(client, scroll).card);
        self.moving.grab(self.open, x - track.left, track.width(), self.value());
        self.held = true;
        self.drag(client, scroll, x);
    }
    pub fn drag(&mut self, client: &Rect, scroll: i32, x: i32) {
        let track = self.track(&self.details(client, scroll).card);
        self.states[self.open].percent = self.moving.value(x - track.left, track.width(), LOUDEST as i32) as u32;
    }
    /// Erst beim Loslassen wird gespeichert, und dann ist er gleich so laut zu hören.
    pub fn let_go(&mut self) -> Result<(), &'static str> {
        self.held = false;
        self.moving.let_go(self.value());
        self.keep_loud()
    }
    fn keep_loud(&mut self) -> Result<(), &'static str> {
        self.change(self.open, self.states[self.open].clone())?;
        self.play(Do::Hear);
        Ok(())
    }
    pub fn slide_key(&mut self, client: &Rect, scroll: i32, code: u32) -> Option<Result<(), &'static str>> {
        let (old, most) = self.value();
        let new = match code {
            0x25 => old - 5,
            0x27 => old + 5,
            0x24 => 0,
            0x23 => most,
            _ => return None,
        }.clamp(0, most);
        self.states[self.open].percent = new as u32;
        let track = self.track(&self.details(client, scroll).card);
        self.moving.step(self.open, track.width(), old, (new, most));
        Some(if new == old { Ok(()) } else { self.keep_loud() })
    }
    pub fn advance(&mut self, client: &Rect, scroll: i32) -> (bool, Option<Rect>) {
        if self.moving.what().is_none() {
            return (false, None);
        }
        let changed = self.moving.advance(self.value(), wallpaper::screen()[23] & nt::option::BAR_CALM != 0);
        let area = slider::band(&self.track(&self.details(client, scroll).card));
        (self.moving.what().is_some(), changed.then_some(area))
    }

    // ---- Abspielen ----
    fn long(&self, path: &str) -> u64 {
        // Bei einer eigenen Datei steht es nicht in der Liste, da reicht ungefähr.
        stock(path).and_then(|at| self.long.get(at).copied().flatten()).unwrap_or(2000)
    }
    /// Spielt, was zu dieser Taste gehört. Spielt es schon, hört es auf.
    fn play(&mut self, what: Do) {
        let path = match what {
            Do::Play(at) => {
                let path = self.states[at].path(&EVENTS[at]);
                // Auch was aus ist, will vorher jemand hören.
                if path.is_empty() { usual(&EVENTS[at]) } else { path }
            }
            Do::Try(at) => place(FILES[at].1),
            _ => self.chosen.clone(),
        };
        if path.is_empty() {
            return;
        }
        let event = if let Do::Play(at) = what { at } else { self.open };
        let kept = self.states[event].path(&EVENTS[event]);
        // Der Kernel spielt ihn so laut wie im Ernstfall. Was noch nicht gilt, kennt er nicht.
        let known = matches!(what, Do::Play(_) | Do::Hear) && (path == kept || kept.is_empty() && path == usual(&EVENTS[event]));
        unsafe {
            PlaySoundW(null(), 0, 0);
            if known {
                NyuControlSound(0, SOUND_PLAY, PLAY_ANYWAY | event as u64) == Status::SUCCESS
            } else {
                // SND_FILENAME, SND_ASYNC, SND_NODEFAULT
                PlaySoundW(wide(&path).as_ptr(), 0, 0x2_0003) != 0
            }
        };
        self.heard = Some((what, now() + self.long(&path)));
    }
    /// Ist einer zu Ende, wird aus dem Zeichen für Pause wieder der Pfeil.
    pub fn refresh(&mut self) -> bool {
        let over = self.heard.is_some_and(|heard| now() >= heard.1);
        if over {
            self.heard = None;
        }
        over
    }

    // ---- Ändern ----
    /// Gilt sofort. Wer von „NyuOS“ aus ändert, bekommt dafür ein eigenes Schema.
    fn change(&mut self, at: usize, new: State) -> Result<(), &'static str> {
        if self.scheme == PLAIN {
            let known = schemes();
            let name = (1..).map(|number| if number == 1 { String::from(MINE) } else { format!("{MINE} {number}") }).find(|name| !known.contains(name)).unwrap_or_default();
            self.save_as(&name)?;
        }
        if !write_now(&EVENTS[at], &new) || !write_scheme(&self.scheme, &EVENTS[at], &new) {
            return Err(FAILED);
        }
        self.states[at] = new;
        Ok(())
    }
    fn save_as(&mut self, name: &str) -> Result<(), &'static str> {
        let done = EVENTS.iter().zip(&self.states).all(|(event, state)| write_scheme(name, event, state)) && add_scheme(name) && store::set_text(CHOSEN, "", name);
        if !done {
            return Err(FAILED);
        }
        self.scheme = name.into();
        Ok(())
    }
    fn use_scheme(&mut self, name: &str) -> Result<(), &'static str> {
        for (event, state) in EVENTS.iter().zip(&mut self.states) {
            let new = if name == PLAIN { State { file: None, percent: LOUDEST } } else { read_scheme(name, event) };
            if new != *state && !write_now(event, &new) {
                return Err(FAILED);
            }
            *state = new;
        }
        self.scheme = name.into();
        if store::set_text(CHOSEN, "", name) { Ok(()) } else { Err(FAILED) }
    }
    /// Wohin ein Klang führt, wenn er wieder an sein soll
    fn turn(&mut self, at: usize) -> Result<bool, &'static str> {
        const BEFORE: &str = "Vorher ";
        let (event, state) = (&EVENTS[at], self.states[at].clone());
        let memory = format!("{BEFORE}{}", event.key);
        if state.is_on(event) {
            put(OWN, &memory, state.file.as_deref());
            let file = event.on.then(String::new);
            return self.change(at, State { file, ..state }).map(|()| true);
        }
        let file = store::text(OWN, &memory).filter(|path| !path.is_empty()).or_else(|| (!event.on).then(|| usual(event)));
        if file.as_ref().is_some_and(String::is_empty) || file.is_none() && event.file.is_empty() {
            return Ok(false);
        }
        self.change(at, State { file, ..state }).map(|()| true)
    }
}
const STARTS_NAME: &str = EVENTS[START].name;
/// Die runde Taste am Anfang einer Zeile
fn button(row: &Rect) -> Rect {
    Rect::sized(row.left + TILE_GAP - 2, row.top + (row.height() - 34) / 2, 34, 34)
}
/// Wie lange unsere Klänge dauern. Alle haben 48000 Hertz, zwei Kanäle und 16 Bit.
unsafe fn lengths() -> Vec<Option<u64>> {
    let mut long = vec![None; FILES.len()];
    let mut data = Found::EMPTY;
    let search = FindFirstFileW(wide(&format!(r"{}\*.wav", sounds::MEDIA)).as_ptr(), &mut data);
    if search == NO_HANDLE {
        return long;
    }
    loop {
        let name = String::from_utf16_lossy(data.name());
        if let Some(at) = name.strip_suffix(".wav").and_then(|name| FILES.iter().position(|file| file.1 == name)) {
            long[at] = Some(u64::from(data.size_low).saturating_sub(44) / 192);
        }
        if FindNextFileW(search, &mut data) == 0 {
            break;
        }
    }
    FindClose(search);
    long
}

/// Öffnet „Klang bearbeiten“ für diesen Anlass. Was dort herauskommt, kommt über `adopt` zurück.
unsafe fn edit(event: &Event) -> Result<(), &'static str> {
    let done = ShellExecuteW(0, wide("open").as_ptr(), wide(EDITOR).as_ptr(), wide(event.key).as_ptr(), null(), 1);
    if done > 32 { Ok(()) } else { Err("„Klang bearbeiten“ lässt sich nicht öffnen.") }
}
/// „EmptyRecycleBin,MailBeep C:\…\Plopp.wav“: Diese Datei gilt ab jetzt für diese Anlässe.
pub unsafe fn adopt(order: &str) -> bool {
    let Some((keys, path)) = order.split_once(' ') else { return false };
    let (path, mut page) = (path.trim().trim_matches('"'), Page::bare());
    let events: Vec<usize> = keys.split(',').filter_map(|key| EVENTS.iter().position(|event| event.key == key)).collect();
    if events.is_empty() || !path.to_lowercase().ends_with(".wav") || GetFileAttributesW(wide(path).as_ptr()) == u32::MAX {
        return false;
    }
    page.open();
    let done = events.into_iter().all(|at| page.change(at, State { file: Some(path.into()), ..page.states[at].clone() }).is_ok());
    let open = FindWindowW(wide(CLASS).as_ptr(), null());
    if open != 0 {
        PostMessageW(open, FRESH, 0, 0);
    }
    done
}
/// Ein Menü an der Taste, mit der alles anfing
unsafe fn menu(window: u64, what: Do, names: &[&str], now: Option<usize>) -> Option<usize> {
    let client = size(window);
    let area = app(window)?.items(&client).into_iter().find(|item| item.1 == Action::Tone(what))?.0;
    choose_from(window, &area, names, now)
}
pub unsafe fn act(window: u64, what: Do) {
    let Some(app) = app(window) else { return };
    let tones = &mut app.tones;
    let result = match what {
        Do::All => {
            tones.silent = !tones.silent;
            if put(OWN, SILENT, tones.silent.then_some("1")) { Ok(()) } else { Err(FAILED) }
        }
        Do::Scheme => {
            let (names, now) = (schemes(), tones.scheme.clone());
            let shown: Vec<&str> = names.iter().map(|name| &**name).collect();
            let at = menu(window, what, &shown, names.iter().position(|name| *name == now));
            // Während das Menü offen war, kann sich alles geändert haben.
            let Some(app) = self::app(window) else { return };
            at.map_or(Ok(()), |at| app.tones.use_scheme(&names[at]))
        }
        Do::SaveAs => {
            tones.naming = !tones.naming;
            if tones.naming {
                SetWindowTextW(tones.name, wide("").as_ptr());
            }
            Ok(())
        }
        Do::Save => {
            let name = String::from_utf16_lossy(&window_text(tones.name));
            let name = name.trim();
            if name.is_empty() || name.starts_with('.') || name.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|', '=']) {
                Err("Das geht nicht als Name. Nimm Buchstaben, Ziffern und Leerzeichen.")
            } else if schemes().iter().any(|one| one.to_lowercase() == name.to_lowercase()) {
                Err("So heißt schon ein Schema.")
            } else {
                tones.naming = false;
                tones.save_as(name)
            }
        }
        Do::Start(at) => {
            let file = if at == 0 { None } else { Some(place(STARTS[at].1)) };
            let done = tones.change(START, State { file, ..tones.states[START].clone() });
            if at < 3 {
                tones.play(Do::Play(START));
            }
            done
        }
        Do::Filter(at) => {
            tones.filter = at;
            Ok(())
        }
        Do::Play(_) | Do::Hear | Do::Try(_) => {
            if tones.heard.is_some_and(|heard| heard.0 == what && now() < heard.1) {
                tones.heard = None;
                PlaySoundW(null(), 0, 0);
            } else {
                tones.play(what);
            }
            Ok(())
        }
        Do::Choose(at) => {
            let (event, state) = (&EVENTS[at], &tones.states[at]);
            let path = state.path(event);
            let now = if path.is_empty() { 1 } else if path == usual(event) { 0 } else { 2 };
            // Ohne eigenen Klang ab Werk bleibt nur die Auswahl.
            let chosen = menu(window, what, &["NyuOS", "Kein Ton", "Anderer Ton …", "Eigene Datei …"], Some(now));
            let Some(app) = self::app(window) else { return };
            let state = app.tones.states[at].clone();
            match chosen {
                Some(0) => app.tones.change(at, State { file: (!event.on).then(|| usual(event)), ..state }),
                Some(1) => app.tones.change(at, State { file: event.on.then(String::new), ..state }),
                Some(2) => {
                    app.tones.open = at;
                    return crate::act(window, Action::Page(TONE));
                }
                Some(_) => edit(event),
                None => Ok(()),
            }
        }
        Do::Toggle(at) => match tones.turn(at) {
            Ok(true) => Ok(()),
            // Ab Werk gehört hier kein Klang dazu, also erst einen aussuchen.
            Ok(false) => {
                tones.open = at;
                return crate::act(window, Action::Page(TONE));
            }
            Err(why) => Err(why),
        },
        Do::Loud => Ok(()),
        Do::Take(at) => {
            tones.chosen = FILES.get(at).map_or(String::new(), |file| place(file.1));
            if at != usize::MAX {
                tones.play(Do::Try(at));
            }
            Ok(())
        }
        Do::More => {
            tones.all = true;
            Ok(())
        }
        Do::Own => {
            tones.leave();
            edit(&EVENTS[tones.open])
        }
        Do::Apply => {
            let (at, event) = (tones.open, &EVENTS[tones.open]);
            let chosen = tones.chosen.clone();
            // Was ab Werk gilt, braucht keinen Eintrag.
            let same = chosen == State { file: None, percent: LOUDEST }.path(event);
            tones.change(at, State { file: (!same).then_some(chosen), ..tones.states[at].clone() })
        }
        Do::Reset => {
            let at = tones.open;
            let done = tones.change(at, State { file: None, percent: LOUDEST });
            tones.chosen = tones.states[at].path(&EVENTS[at]);
            done
        }
    };
    settle(window);
    if what == Do::SaveAs {
        if let Some(app) = self::app(window).filter(|app| app.tones.naming) {
            SetFocus(app.tones.name);
        }
    }
    complain(window, result);
}
/// Nach einer Änderung: neu anordnen und zeichnen
pub unsafe fn settle(window: u64) {
    let client = size(window);
    if let Some(app) = app(window) {
        app.hot = None;
        if !app.items(&client).iter().any(|item| item.1 == app.focus) {
            app.focus = app.home();
        }
        app.arrange(window, &client);
    }
    scroll(window, 0);
    repaint(window);
}
