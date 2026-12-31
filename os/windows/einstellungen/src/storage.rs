// SPDX-License-Identifier: GPL-2.0-or-later
//! „Speicher“: jedes Laufwerk, darunter, was darauf wie viel Platz braucht. Alle Ordner zeigt das Programm „Speicherplatz“.
use crate::{disk::{self, drives, Drive, MANAGER}, *};
use alloc::sync::Arc;
use client::Mutex;
use nt::space::{ALL, KEY, MUTED as QUIET};
use ordner::{clean::{Plan, When, BIN_DAYS, TEMP_DAYS}, names::{number, text, units}, usage::{Kind, Tree, ROOT}};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetSystemTimeAsFileTime(time: *mut u64);
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn CreatePopupMenu() -> u64;
    fn AppendMenuW(menu: u64, flags: u32, number: u64, text: *const u16) -> i32;
    fn TrackPopupMenu(menu: u64, flags: u32, x: i32, y: i32, reserved: i32, window: u64, area: u64) -> i32;
    fn DestroyMenu(menu: u64) -> i32;
    fn ClientToScreen(window: u64, place: *mut Point) -> i32;
}

const FOLDERS: &str = r"C:\Programme\Speicherplatz.exe";
/// Danach zählt die Seite beim Öffnen neu.
const FRESH: u64 = 300_000;
/// Pfeil schräg nach oben: Das öffnet ein anderes Programm.
const AWAY: &[&[(i32, i32)]] = &[&[(-4, 4), (4, -4)], &[(-2, -4), (4, -4), (4, 2)]];

/// Wann von selbst aufgeräumt wird, in der Reihenfolge von `When`
const WHENS: [&str; 3] = ["Aus", "Wenn voll", "Wöchentlich"];
const ROW: i32 = 44;
/// Über den Zeilen steht der Balken, der das ganze Laufwerk aufteilt, auch das Freie.
const SPLIT: i32 = 56;
const MORE: i32 = 60;
const GAP: i32 = 16;
const DRIVE: i32 = 113;
/// Schmaler ist keine Karte neben einer anderen.
const LEAST: i32 = 260;

#[derive(Clone, Copy, PartialEq)]
pub enum Do {
    /// Dieses Laufwerk zeigen
    Drive(usize),
    /// Alle Ordner des Laufwerks, in „Speicherplatz“
    Open,
    /// Standardorte
    Places,
    /// Vorlagen unter „Neu“
    Models,
    /// Vor wenig Platz warnen, überhaupt und auf diesem Laufwerk
    Warn,
    WarnOn(usize),
    /// Von selbst aufräumen: wann, was und nach wie vielen Tagen im Papierkorb
    When(usize),
    Temp,
    Bin,
    Days,
    Browsers,
}
struct Part {
    name: &'static str,
    color: u32,
    size: u64,
}
pub struct Page {
    drives: Vec<Drive>,
    chosen: usize,
    /// Buchstaben der Laufwerke, die nichts melden sollen, oder `ALL`
    muted: Vec<String>,
    plan: Plan,
    tree: Arc<Mutex<Tree>>,
    parts: Vec<Part>,
    pub counting: bool,
    /// Wann zuletzt fertig gezählt wurde
    when: Option<u64>,
}
struct Places {
    drives: Vec<Rect>,
    title: Rect,
    list: Rect,
    ways: Rect,
    models: Rect,
    open: Rect,
    foot: Rect,
    /// Überschrift der Warnung, der Schalter für alle und darunter die Laufwerke
    warn: Rect,
    warns: Vec<Rect>,
    /// Überschrift „Automatisch aufräumen“ und die Zeilen darunter
    clean: Rect,
    cleans: Vec<Rect>,
}

const OWN: u32 = 0x00b894;
const PROGRAMS: u32 = 0xf47230;
const LOADS: u32 = 0xf2a600;
const SYSTEM: u32 = 0x257de0;
const THROWN: u32 = 0xee7fac;
const OTHERS: u32 = 0xa0a0a8;
/// Freies ist so blass wie ein leerer Balken.
const FREE: u32 = BORDER;
fn amount(bytes: u64) -> String {
    ordner::names::rounded(bytes, 1024)
}
/// Eingefärbt bekommen die Arten Stufen derselben Farbe, sonst wären sie nicht zu unterscheiden.
fn shade(rgb: u32) -> u32 {
    let Some(own) = tint().map(grafik::readable) else { return rgb };
    let step = match rgb {
        OWN => 0,
        PROGRAMS => 22,
        LOADS => 38,
        SYSTEM => 52,
        THROWN => 64,
        _ => 76,
    };
    [16, 8, 0].iter().fold(0, |all, &shift| {
        let part = own >> shift & 0xff;
        all | (part + (255 - part) * step / 100) << shift
    })
}
impl Page {
    pub fn new() -> Self {
        Page { drives: Vec::new(), chosen: 0, muted: Vec::new(), plan: Plan::default(), tree: Arc::new(Mutex::new(Tree::new(&[], 0))), parts: Vec::new(), counting: false, when: None }
    }
    fn cleans(&self, places: &Places) -> Vec<(Rect, Do)> {
        let row = places.cleans[0];
        let widths = WHENS.map(|name| unsafe { measure(GetStockObject(17), &units(name)) }[0] + 24);
        let mut x = row.right - TILE_GAP - 3 - widths.iter().sum::<i32>();
        let mut all = Vec::new();
        for (at, width) in widths.into_iter().enumerate() {
            all.push((Rect::sized(x, row.bottom - (MORE + 28) / 2, width, 28), Do::When(at)));
            x += width;
        }
        let knob = |row: &Rect| Rect::sized(row.right - TILE_GAP - 44, row.top + (MORE - 24) / 2, 44, 24);
        for (row, what) in places.cleans[1..].iter().zip([Do::Temp, Do::Bin, Do::Browsers]) {
            if what == Do::Bin {
                all.push((Rect::sized(knob(row).left - 12 - 104, row.top + (MORE - 32) / 2, 104, 32), Do::Days));
            }
            all.push((knob(row), what));
        }
        all
    }
    fn is_muted(&self, name: &str) -> bool {
        self.muted.iter().any(|one| one == name)
    }
    /// Schaltet die Warnung um, `name` ist ein Buchstabe oder `ALL`.
    fn mute(&mut self, name: &str) -> bool {
        // Die Mitteilung kann es unterdessen geändert haben.
        let mut muted = store::lines(KEY, QUIET);
        if self.is_muted(name) {
            muted.retain(|one| one != name);
        } else if !muted.iter().any(|one| one == name) {
            muted.push(name.into());
        }
        let good = store::set_lines(KEY, QUIET, &muted);
        self.muted = store::lines(KEY, QUIET);
        good
    }
    fn drive(&self) -> Option<&Drive> {
        self.drives.get(self.chosen)
    }
    fn above(&self) -> i32 {
        if self.parts.is_empty() { 0 } else { SPLIT }
    }
    fn places(&self, client: &Rect, scroll: i32) -> Places {
        let (left, width) = (side(client) + EDGE, client.right - side(client) - 2 * EDGE);
        let columns = (self.drives.len() as i32).clamp(1, ((width + GAP) / (LEAST + GAP)).clamp(1, 3));
        let one = (width - GAP * (columns - 1)) / columns;
        let top = HEAD - scroll;
        let drives: Vec<Rect> = (0..self.drives.len() as i32).map(|at| Rect::sized(left + at % columns * (one + GAP), top + at / columns * (DRIVE + GAP), one, DRIVE)).collect();
        let ways = Rect::sized(left, drives.last().map_or(top, |last| last.bottom) + GAP, width, look::ROW);
        let models = Rect { top: ways.bottom, bottom: ways.bottom + look::ROW, ..ways };
        let below = models.bottom + 22;
        let list = Rect::sized(left, below + 34, width, self.above() + ROW * if self.parts.is_empty() { 1 } else { self.parts.len() as i32 + 1 });
        let open = Rect::sized(left, list.bottom + GAP, width, MORE);
        // Solange gezählt wird, steht dazwischen, wie weit es ist. Danach soll nichts springen.
        let warn = Rect::sized(left, open.bottom + 50, width, 24);
        let count = 1 + if self.is_muted(ALL) { 0 } else { self.drives.len() as i32 };
        let warns = (0..count).map(|at| Rect::sized(left, warn.bottom + 10 + MORE * at, width, MORE)).collect();
        let clean = Rect::sized(left, warn.bottom + 10 + MORE * count + 22, width, 24);
        let count = if self.plan.when == When::Never { 1 } else { 4 };
        // Wird es eng, steht die Auswahl unter ihrem Namen.
        let first = if width < 480 { MORE + 36 } else { MORE };
        let cleans = (0..count).map(|at| if at == 0 { Rect::sized(left, clean.bottom + 10, width, first) } else { Rect::sized(left, clean.bottom + 10 + first + MORE * (at - 1), width, MORE) }).collect();
        Places { drives, ways, models, warn, warns, clean, cleans, title: Rect::sized(left, below, width, 24), list, open, foot: Rect::sized(left, open.bottom + 10, width, 40) }
    }
    pub fn bottom(&self, client: &Rect, scroll: i32) -> i32 {
        let places = self.places(client, scroll);
        places.cleans.last().map_or(places.foot.bottom, |last| last.bottom)
    }
    pub fn items(&self, client: &Rect, scroll: i32) -> Vec<(Rect, Action)> {
        let places = self.places(client, scroll);
        // Bei nur einem gibt es nichts zu wählen.
        let drives = places.drives.iter().enumerate().filter(|_| self.drives.len() > 1).map(|(at, &area)| (area, Do::Drive(at)));
        let open = (!self.drives.is_empty()).then_some((places.open, Do::Open));
        let knob = |row: &Rect| Rect::sized(row.right - TILE_GAP - 44, row.top + (MORE - 24) / 2, 44, 24);
        let warns = places.warns.iter().enumerate().map(|(at, row)| (knob(row), at.checked_sub(1).map_or(Do::Warn, Do::WarnOn)));
        drives.chain([(places.ways, Do::Places), (places.models, Do::Models)]).chain(open).chain(warns).chain(self.cleans(&places)).map(|(area, what)| (area, Action::Storage(what))).collect()
    }
    /// Liegt hier die Zeile des Papierkorbs?
    fn is_bin(&self, client: &Rect, scroll: i32, place: Point) -> bool {
        let list = self.places(client, scroll).list;
        let at = usize::try_from((place.y - list.top - self.above()).div_euclid(ROW));
        list.contains(place.x, place.y) && at.is_ok_and(|at| self.parts.get(at).is_some_and(|part| part.color == THROWN))
    }
    /// Wo sich das Ladesymbol dreht, solange gezählt wird
    pub fn waiting(&self, client: &Rect, scroll: i32) -> Option<(i32, i32)> {
        if !self.counting {
            return None;
        }
        let foot = self.places(client, scroll).foot;
        Some((foot.right - SPINNER, foot.top + 6))
    }
    /// Die Seite geht auf.
    pub unsafe fn open(&mut self, window: u64) {
        let old = self.drive().map(|drive| drive.letter);
        self.drives = drives();
        self.muted = store::lines(KEY, QUIET);
        self.plan = Plan::read(&store::lines(KEY, Plan::NAME));
        let same = self.drives.iter().position(|drive| Some(drive.letter) == old);
        self.chosen = same.unwrap_or(0);
        if same.is_none() || !self.counting && self.when.is_none_or(|when| GetTickCount64() - when > FRESH) {
            self.start(window);
        }
    }
    unsafe fn start(&mut self, window: u64) {
        let Some(letter) = self.drive().map(|drive| drive.letter) else { return };
        (self.tree, self.counting) = disk::count(window, letter);
        self.refresh();
        SetTimer(window, SPIN, 16, 0);
    }
    pub unsafe fn counted(&mut self, turn: u64) {
        if disk::is_current(turn) {
            (self.counting, self.when) = (false, Some(GetTickCount64()));
            self.refresh();
        }
    }
    /// Der Baum ist gewachsen.
    pub fn refresh(&mut self) {
        let tree = self.tree.lock();
        let used = self.drives.get(self.chosen).map_or(0, |drive| drive.used);
        let known = tree.size(ROOT);
        self.parts = tree.kinds().into_iter().filter(|part| part.1 > 0).map(|(kind, size, _)| {
            let (name, color) = match kind {
                Kind::Own => ("Eigene Dateien", OWN),
                Kind::Programs => ("Programme", PROGRAMS),
                Kind::Loads => ("Downloads", LOADS),
                Kind::System => ("System", SYSTEM),
                Kind::Bin => ("Papierkorb", THROWN),
            };
            Part { name, color, size }
        }).collect();
        // Bei leerem Laufwerk ist der Rest nur Rundung.
        if !self.counting && used.saturating_sub(known) > used / 1000 {
            self.parts.push(Part { name: "Andere Benutzer und Verwaltung", color: OTHERS, size: used - known });
        }
        self.parts.sort_by_key(|part| core::cmp::Reverse(part.size));
    }
    pub unsafe fn paint(&self, app: &App, dc: u64, client: &Rect, section: u64) {
        let (normal, places) = (GetStockObject(17), self.places(client, app.scroll));
        for (at, (drive, area)) in self.drives.iter().zip(&places.drives).enumerate() {
            let action = Action::Storage(Do::Drive(at));
            let hot = app.hot == Some(action);
            raised(dc, area, CARD_RADIUS, hot, app.keys && app.focus == action, Height::Card);
            let line = |top: i32| Rect::new(area.left + TILE_GAP, area.top + top, area.right - TILE_GAP, area.top + top + 22);
            write(dc, section, line(14), INK, &drive.name(), LINE);
            write(dc, normal, line(34), MUTED, &format!("Dateisystem {}", drive.system), LINE);
            let ink = color(drive.alarm().unwrap_or(page_color(STORAGE)));
            bar(dc, &Rect { bottom: area.top + 74, top: area.top + 64, ..line(0) }, color(HAIRLINE), &[(drive.used, ink)], drive.all);
            let free = format!("{} frei", amount(drive.free()));
            write(dc, normal, line(80), INK, &free, LINE);
            write(dc, normal, Rect { left: area.left + TILE_GAP + measure(normal, &units(&free))[0] + 4, ..line(80) }, MUTED, &format!("von {}", amount(drive.all)), LINE);
        }
        card(dc, &places.ways.join(&places.models));
        look::way(app, dc, &places.ways, Action::Storage(Do::Places), true);
        label(dc, &places.ways, "Standardorte", "Wo Dokumente, Bilder und neue Programme liegen", 40);
        look::way(app, dc, &places.models, Action::Storage(Do::Models), false);
        label(dc, &places.models, "Vorlagen unter „Neu“", "Eigene Dateien und Ordner für den Rechtsklick in „Dateien“", 40);
        self.warning(app, dc, client, section);
        self.cleaning(app, dc, client, section);
        let Some(drive) = self.drive() else { return };
        let on = if self.drives.len() > 1 { format!(" auf {}:", char::from(drive.letter)) } else { String::new() };
        write(dc, section, places.title, INK, &format!("Was Platz braucht{on}"), LINE);
        card(dc, &places.list);
        if !self.parts.is_empty() {
            let whole = Rect::new(places.list.left + TILE_GAP, places.list.top + 18, places.list.right - TILE_GAP, places.list.top + 40);
            // Was noch nicht gezählt ist, darf nicht wie frei aussehen.
            let known = self.parts.iter().map(|part| part.size).sum();
            let rest = if self.counting { drive.used.saturating_sub(known) } else { 0 };
            let (sizes, colors): (Vec<u64>, Vec<u32>) = self.parts.iter().map(|part| (part.size, part.color)).chain([(rest, OTHERS), (drive.free(), FREE)]).unzip();
            let spans = grafik::spans(whole.width(), 8, &sizes, 0);
            let last = spans.iter().map(|span| span.1).max().unwrap_or(0);
            for (&(from, to), &rgb) in spans.iter().zip(&colors).filter(|(span, _)| span.1 > span.0) {
                let (place, ink) = (Rect { left: whole.left + from, right: whole.left + to, ..whole }, color_of(rgb));
                round(dc, &place, 2, ink, ink);
                // Nur die beiden Enden des ganzen Balkens sind stärker rund.
                for (end, inner) in [(from == 0, Rect { left: place.left + 8, ..place }), (to == last, Rect { right: place.right - 8, ..place })] {
                    if end && place.width() > 16 {
                        fill(dc, &place, color(SURFACE));
                        round(dc, &place, 7, ink, ink);
                        if from != 0 || to != last {
                            round(dc, &inner, 2, ink, ink);
                        }
                    }
                }
            }
        }
        let free = (!self.parts.is_empty()).then(|| Part { name: "Frei", color: FREE, size: drive.free() });
        for (at, part) in self.parts.iter().chain(&free).enumerate() {
            let area = Rect::sized(places.list.left, places.list.top + SPLIT + ROW * at as i32, places.list.width(), ROW);
            if area.bottom >= 0 && area.top <= client.bottom {
                self.part(dc, &area, at, part, drive.all);
            }
        }
        if self.parts.is_empty() {
            write(dc, normal, Rect { left: places.list.left + TILE_GAP, ..places.list }, MUTED, if self.counting { "Gleich steht hier, was am meisten Platz braucht." } else { "Hier liegt noch nichts." }, LINE);
        }
        let (open, action) = (places.open, Action::Storage(Do::Open));
        raised(dc, &open, CARD_RADIUS, app.hot == Some(action), app.keys && app.focus == action, Height::Card);
        let line = |top: i32| Rect::new(open.left + TILE_GAP, open.top + top, open.right - TILE_GAP - 32, open.top + top + 22);
        write(dc, normal, line(9), INK, "Alle Ordner ansehen", LINE);
        write(dc, normal, line(29), MUTED, "Öffnet das Programm „Speicherplatz“", LINE);
        gallery::icon(dc, open.right - TILE_GAP - 9, (open.top + open.bottom) / 2, 18, AWAY, MUTED);
        if self.counting {
            let (files, size) = { let tree = self.tree.lock(); (tree.files(ROOT), tree.size(ROOT)) };
            write(dc, normal, Rect { right: places.foot.right - 40, ..places.foot }, MUTED, &format!("Bisher {} mit {}", if files == 1 { "1 Datei".into() } else { format!("{} Dateien", number(files.into())) }, amount(size)), LINE);
        }
    }
    unsafe fn warning(&self, app: &App, dc: u64, client: &Rect, section: u64) {
        let places = self.places(client, app.scroll);
        write(dc, section, places.warn, INK, "Warnung bei wenig Platz", LINE);
        card(dc, &places.warns[0].join(&places.warns[places.warns.len() - 1]));
        label(dc, &places.warns[0], "Melden, wenn es eng wird", "Einmal bei „Wird knapp“, einmal bei „Fast voll“", 60);
        for (row, drive) in places.warns[1..].iter().zip(&self.drives) {
            fill(dc, &Rect::new(row.left + TILE_GAP, row.top, row.right - TILE_GAP, row.top + 1), color(HAIRLINE));
            label(dc, row, &drive.title(), &format!("{} frei", amount(drive.free())), 60);
        }
        for (area, action) in self.items(client, app.scroll) {
            let on = match action {
                Action::Storage(Do::Warn) => !self.is_muted(ALL),
                Action::Storage(Do::WarnOn(at)) => !self.drives.get(at).is_some_and(|drive| self.is_muted(&name(drive))),
                _ => continue,
            };
            app.switch(dc, &area, action, on);
        }
    }
    unsafe fn cleaning(&self, app: &App, dc: u64, client: &Rect, section: u64) {
        let places = self.places(client, app.scroll);
        write(dc, section, places.clean, INK, "Automatisch aufräumen", LINE);
        card(dc, &places.cleans[0].join(&places.cleans[places.cleans.len() - 1]));
        let first = Rect { bottom: places.cleans[0].top + MORE, ..places.cleans[0] };
        write(dc, GetStockObject(17), Rect { left: first.left + TILE_GAP, ..first }, INK, "Wann", LINE);
        let names = [("Temporäre Dateien", format!("Älter als {TEMP_DAYS} Tage")), ("Papierkorb", "Was länger darin liegt als".into()), ("Zwischenspeicher der Browser", "Nur wenn sie geschlossen sind".into())];
        for (row, (name, about)) in places.cleans[1..].iter().zip(names) {
            fill(dc, &Rect::new(row.left + TILE_GAP, row.top, row.right - TILE_GAP, row.top + 1), color(HAIRLINE));
            label(dc, row, name, &about, if name == "Papierkorb" { 176 } else { 60 });
        }
        let all = self.cleans(&places);
        let ground = all.iter().filter(|one| matches!(one.1, Do::When(_))).map(|one| one.0).reduce(|a, b| a.join(&b));
        ground.into_iter().for_each(|area| round(dc, &area.grown(3), 9, color(ELEVATED), color(ELEVATED)));
        for (area, what) in all {
            let action = Action::Storage(what);
            match what {
                Do::When(at) => app.segment(dc, &area, action, at == self.plan.when as usize, WHENS[at]),
                Do::Days => taskbar::paint_choice(app, dc, &area, action, &format!("{} Tage", self.plan.days)),
                _ => app.switch(dc, &area, action, match what {
                    Do::Temp => self.plan.temp,
                    Do::Bin => self.plan.bin,
                    _ => self.plan.browsers,
                }),
            }
        }
    }
    unsafe fn part(&self, dc: u64, area: &Rect, at: usize, part: &Part, all: u64) {
        let normal = GetStockObject(17);
        let line = Rect { left: area.left + TILE_GAP, right: area.right - TILE_GAP, ..*area };
        if at > 0 {
            fill(dc, &Rect { bottom: line.top + 1, ..line }, color(HAIRLINE));
        }
        let ink = color_of(part.color);
        round(dc, &Rect::sized(line.left, area.top + (ROW - 12) / 2, 12, 12), 3, ink, ink);
        let (percent, amounts) = (line.right - 44, line.right - 44 - 74);
        let width = if line.width() > 420 { 130 } else { 0 };
        let place = Rect::sized(amounts - 4 - width, area.top + (ROW - 8) / 2, width, 8);
        write(dc, normal, Rect { left: line.left + 24, right: place.left - 12, ..line }, INK, part.name, LINE);
        if width > 0 {
            bar(dc, &place, color(HAIRLINE), &[(part.size, ink)], all);
        }
        write(dc, normal, Rect { left: amounts, right: percent, ..line }, INK, &amount(part.size), LINE | 2);
        write(dc, normal, Rect { left: percent, ..line }, MUTED, &share(part.size, all), LINE | 2);
    }
}
/// So heißt ein Laufwerk in `QUIET`.
fn name(drive: &Drive) -> String {
    char::from(drive.letter).into()
}
/// Anteil in Prozent
fn share(part: u64, all: u64) -> String {
    match (u128::from(part) * 100 + u128::from(all / 2)) / u128::from(all.max(1)) {
        0 if part > 0 => "< 1 %".into(),
        share => format!("{share} %"),
    }
}
pub unsafe fn act(window: u64, what: Do) {
    let Some(app) = app(window) else { return };
    let page = &mut app.storage;
    match what {
        Do::Drive(at) if at != page.chosen => {
            page.chosen = at;
            page.start(window);
        }
        Do::Drive(_) => {}
        Do::Places => return crate::act(window, Action::Page(PLACES)),
        Do::Models => return crate::act(window, Action::Page(MODELS)),
        Do::When(_) | Do::Temp | Do::Bin | Do::Days | Do::Browsers => {
            let days = if what == Do::Days {
                let client = size(window);
                let place = page.items(&client, app.scroll).into_iter().find(|item| item.1 == Action::Storage(what)).map_or(Rect::default(), |item| item.0);
                let names = BIN_DAYS.map(|days| format!("{days} Tage"));
                taskbar::choose_from(window, &place, &names.each_ref().map(|name| &name[..]), BIN_DAYS.iter().position(|&days| days == page.plan.days)).map(|at| BIN_DAYS[at])
            } else {
                None
            };
            let Some(page) = crate::app(window).map(|app| &mut app.storage) else { return };
            // Die Mitteilung kann es unterdessen ausgeschaltet haben.
            let mut plan = Plan::read(&store::lines(KEY, Plan::NAME));
            match what {
                Do::When(at) => plan.when = [When::Never, When::Tight, When::Weekly][at],
                Do::Temp => plan.temp = !page.plan.temp,
                Do::Bin => plan.bin = !page.plan.bin,
                Do::Browsers => plan.browsers = !page.plan.browsers,
                _ => plan.days = days.unwrap_or(plan.days),
            }
            GetSystemTimeAsFileTime(&mut plan.changed);
            if !store::set_lines(KEY, Plan::NAME, &plan.lines()) {
                MessageBoxW(window, wide("Das ließ sich nicht speichern.").as_ptr(), wide(NAME).as_ptr(), 0x30);
            }
            page.plan = Plan::read(&store::lines(KEY, Plan::NAME));
        }
        Do::Warn | Do::WarnOn(_) => {
            let name = match what {
                Do::WarnOn(at) => page.drives.get(at).map(name),
                _ => Some(ALL.into()),
            };
            if name.is_some_and(|name| !page.mute(&name)) {
                MessageBoxW(window, wide("Das ließ sich nicht speichern.").as_ptr(), wide(NAME).as_ptr(), 0x30);
            }
        }
        Do::Open => {
            let mut path = text(&page.tree.lock().path(ROOT));
            if path.ends_with('\\') {
                path.pop(); // Vor einem Anführungszeichen hätte er eine eigene Bedeutung.
            }
            if !disk::open(FOLDERS, &format!("\"{path}\"")) {
                MessageBoxW(window, wide("„Speicherplatz“ ließ sich nicht öffnen.").as_ptr(), wide(NAME).as_ptr(), 0x30);
            }
        }
    }
    scroll(window, 0);
    repaint(window);
}
/// Zeigt einen Ordner in „Dateien“.
pub unsafe fn show(folder: &str) -> bool {
    disk::open(MANAGER, &format!("\"{folder}\""))
}
/// Rechtsklick auf den Papierkorb
pub unsafe fn menu(window: u64, mut place: Point) {
    if !app(window).is_some_and(|app| app.storage.is_bin(&size(window), app.scroll, place)) {
        return;
    }
    let menu = CreatePopupMenu();
    AppendMenuW(menu, 0, 1, wide("Papierkorb öffnen").as_ptr());
    ClientToScreen(window, &mut place);
    // TPM_RETURNCMD, TPM_NONOTIFY
    if TrackPopupMenu(menu, 0x180, place.x, place.y, 0, window, 0) == 1 {
        disk::open(MANAGER, "/papierkorb");
    }
    DestroyMenu(menu);
}
fn color_of(rgb: u32) -> u32 {
    if rgb == FREE { color(FREE) } else { gui::color(shade(rgb)) }
}
