// SPDX-License-Identifier: GPL-2.0-or-later
//! Seite „Bildschirm“: Auflösung, Größe und bei mehreren Bildschirmen ihre Anordnung. Eine neue Auflösung gilt erst einmal auf Probe.
//! Der Kernel nimmt sie zurück, sobald dieses Programm endet, und ohne Antwort tun wir es nach 15 Sekunden.
use crate::{look::{way, ROW}, taskbar::{self, line}, *};
use crate::inches::{self, Monitor};
use grafik::{arrange::Wish, inches::CARD, Scale};
use nt::window::*;

nt::calls!(#[link(name = "ntdll", kind = "raw-dylib")]);

/// So lange wartet die Rückfrage, in ms
const WAIT: u64 = 15_000;
/// Zeitgeber dafür
pub const TICK: u64 = 4;
/// Die üblichen stehen vorn, der Rest hinter „Alle anzeigen“.
const NAMED: [([u32; 2], &str); 5] = [([1920, 1080], "Full HD"), ([2560, 1440], "WQHD"), ([3840, 2160], "4K"), ([1600, 900], "HD+"), ([1280, 720], "HD")];
const SIDES: [&str; 4] = ["Rechts", "Links", "Darüber", "Darunter"];
/// Platz für die Bildschirme oben, ihr dunkler Rand und der Abstand zwischen ihnen. So nah an einer Ecke des Nachbarn rasten sie ein.
const STAGE: i32 = 152;
const BEZEL: i32 = 7;
const APART: i32 = 4;
const PULL: i32 = 5;
/// Eine Zeile unter den Bildschirmen
const CAPTION: i32 = 30;
const FRAME: u32 = 0x2b2a31;
/// Abstand zwischen zwei Karten
const GAP: i32 = 12;
/// Platz für die Überschrift über einer Karte
const TITLE: i32 = 32;
/// Eingabefeld für die Diagonale
pub const FIELD: u64 = 9;
/// So breit kann der Rahmen für die Bankkarte werden, in den Punkten der Programme.
const NARROWEST: i32 = 90;
const WIDEST: i32 = 420;
const KNOB: i32 = 20;

#[derive(Clone, Copy, PartialEq)]
pub enum Do {
    /// Unterseite eines von mehreren Bildschirmen
    One(usize),
    /// Seine Lage neben dem ersten, als Menü
    Side,
    Size([u32; 2]),
    Follow,
    Scale(i32),
    Keep,
    Undo,
    /// Ein Bild oben, zum Ziehen
    Screen(usize),
    /// Überall gleich groß
    Same,
    /// Regler für den Rahmen um die Bankkarte
    Measure,
    Cancel,
    Take,
}
#[derive(Clone, Copy, PartialEq)]
struct Screen {
    /// Ausgang der Karte
    output: usize,
    now: [u32; 2],
    best: [u32; 2],
    /// Lage in den Punkten der Programme
    area: Rect,
    /// Was dafür gemerkt ist, siehe `MODE_PLACE`
    place: u32,
    scale: Scale,
}
struct Trial {
    output: usize,
    new: [u32; 2],
    old: [u32; 2],
    until: u64,
}
#[derive(Default)]
pub struct Page {
    screens: Vec<Screen>,
    /// Lässt sich überhaupt etwas umstellen?
    free: bool,
    follows: bool,
    /// Um welchen es auf den Unterseiten geht
    at: usize,
    trial: Option<Trial>,
    /// Welcher, wo die Maus anfing und wo sie ist
    held: Option<(usize, Point, Point)>,
    /// Dieselben Bildschirme mit ihrer Diagonale
    monitors: Vec<Monitor>,
    same: bool,
    /// „Größe“ kam von „Größe insgesamt“ und nicht von einem einzelnen Bildschirm.
    overall: bool,
    window: u64,
    field: u64,
    /// Diagonale, die gerade eingestellt wird, in Zehntelzoll
    draft: Option<i32>,
    measuring: bool,
}
/// Zeile einer Karte: Name, Erklärung, Wert, wohin es geht
type Line = (String, String, String, Option<Action>);

fn show(size: [u32; 2]) -> String {
    format!("{} × {}", size[0], size[1])
}
fn called(size: [u32; 2]) -> &'static str {
    NAMED.iter().find(|one| one.0 == size).map_or("", |one| one.1)
}
fn whole(client: &Rect, top: i32, height: i32) -> Rect {
    Rect::sized(side(client) + EDGE, top, client.right - side(client) - 2 * EDGE, height)
}
fn rows(area: &Rect, count: usize) -> Vec<Rect> {
    (0..count as i32).map(|at| Rect::sized(area.left, area.top + ROW * at, area.width(), ROW)).collect()
}
/// Mitteilung, wenn der Kernel nicht wollte
fn result(status: nt::Status) -> Result<(), &'static str> {
    match status {
        nt::Status::SUCCESS => Ok(()),
        nt::Status::NO_MEMORY => Err("Dafür reicht der Speicher nicht."),
        nt::Status::NOT_SUPPORTED => Err("Ohne eigenen Grafiktreiber lässt sich daran nichts ändern."),
        _ => Err("Der Bildschirm lässt sich gerade nicht umstellen."),
    }
}

impl Page {
    pub unsafe fn new(window: u64) -> Self {
        // WS_CHILD, WS_CLIPSIBLINGS, ES_AUTOHSCROLL, ES_RIGHT
        let field = CreateWindowExW(0x200, wide("EDIT").as_ptr(), null(), 0x4401_0082, 0, 0, 10, 10, window, FIELD, 0, 0);
        SendMessageW(field, 0x30, GetStockObject(17), 0);
        SendMessageW(field, 0xc5, 6, 0);
        Page { window, field, ..Self::default() }
    }
    pub fn refresh(&mut self) {
        self.monitors = inches::monitors();
        self.same = inches::is_same(&self.monitors);
        let (mut state, mut list) = ([0; MODE_WORDS], [[0; SCREEN_WORDS]; MOST_SCREENS]);
        unsafe {
            NyuQueryMode(&mut state);
            NyuQueryScreens(&mut list);
        }
        self.free = state[4] != 0;
        self.follows = state[5..7] == [MODE_FOLLOW, MODE_FOLLOW];
        let mut outputs = (1..MOST_SCREENS).filter(|output| state[mode_other(*output)] != 0);
        self.screens = list.iter().enumerate().filter(|(_, one)| one[2] > one[0]).map(|(at, one)| {
            let output = if at == 0 { 0 } else { outputs.next().unwrap_or(at) };
            let other = mode_other(output.max(1));
            let (best, place) = if at == 0 { ([state[2], state[3]], 0) } else { ([state[other], state[other + 1]], state[other + 4]) };
            Screen { output, now: [one[8] as u32, one[9] as u32], best, area: Rect::new(one[0], one[1], one[2], one[3]), place, scale: Scale::new(one[10]) }
        }).collect();
        if self.at >= self.screens.len() {
            self.at = 0;
        }
    }
    /// Auf der ersten Seite geht es um den Hauptbildschirm, die Unterseiten suchen sich einen aus.
    pub fn first(&mut self) {
        self.at = 0;
    }
    pub fn has_many(&self) -> bool {
        self.screens.len() > 1
    }
    pub fn is_trying(&self) -> bool {
        self.trial.is_some()
    }
    /// Name der Unterseite eines Bildschirms
    pub fn title(&self) -> &'static str {
        ["Bildschirm 1", "Bildschirm 2", "Bildschirm 3", "Bildschirm 4"][self.at.min(3)]
    }
    /// Welcher Bildschirm, und ob „Größe“ für alle gilt
    pub fn shown(&self) -> (usize, bool) {
        (self.at, self.overall)
    }
    pub fn show(&mut self, shown: (usize, bool)) {
        (self.at, self.overall) = shown;
    }
    pub fn opened(&self) -> Do {
        Do::One(self.at)
    }
    /// Gibt es diese Seite gerade?
    pub fn has(&self, page: usize) -> bool {
        match page {
            RESOLUTION | SIZES => self.free,
            ONE | INCHES => self.has_many(),
            _ => true,
        }
    }
    pub fn is_overall(&self) -> bool {
        self.overall
    }
    /// Von welcher Seite es auf welche geht
    pub unsafe fn enter(&mut self, from: usize, to: usize) {
        if to == SCALE {
            self.overall = from == SCREEN && self.has_many();
        }
        if to == INCHES {
            let known = self.monitors.get(self.at).and_then(|one| one.shown().inches);
            // Bekannt ist noch nichts, irgendwo muss der Rahmen anfangen.
            self.draft = Some(known.unwrap_or(240));
            SetWindowTextW(self.field, wide(&known.map_or(String::new(), inches::text)).as_ptr());
        }
    }
    fn chosen(&self) -> Option<&Screen> {
        self.screens.get(self.at)
    }
    /// Die üblichen, dazu die empfohlene und die jetzige, oder alle
    fn sizes(&self, all: bool) -> Vec<[u32; 2]> {
        let Some(screen) = self.chosen() else { return Vec::new() };
        let mut sizes = if all { MODES.to_vec() } else { NAMED.map(|one| one.0).to_vec() };
        for more in [screen.now, screen.best] {
            if !sizes.contains(&more) {
                sizes.push(more);
            }
        }
        if all {
            sizes.sort_by(|a, b| b.cmp(a));
        } else {
            // Die empfohlene steht vorn.
            sizes.sort_by_key(|&size| size != screen.best);
        }
        sizes
    }
    /// Von welcher Seite des ersten aus gesehen, siehe `SIDES`
    fn side(&self, at: usize) -> usize {
        self.screens.first().zip(self.screens.get(at)).map_or(0, |(main, own)| nearest(&main.area, &own.area))
    }
    /// Kleinstes Rechteck um alle, dazu wie viele Punkte oben auf 65536 echte kommen
    fn share(&self, client: &Rect) -> (Rect, i64) {
        let all = self.screens.iter().fold(Rect::default(), |all, screen| all.join(&screen.area));
        let fit = |room: i32, size: i32| i64::from(room) * 65536 / i64::from(size.max(1));
        let share = fit(whole(client, 0, 0).width(), all.width()).min(fit(STAGE, all.height()));
        (all, if self.has_many() { share } else { share.min(fit(262, all.width())) }.max(1))
    }
    /// Platz der Bilder oben, maßstabsgetreu so, wie die Bildschirme liegen
    fn stage(&self, client: &Rect, scroll: i32) -> Vec<Rect> {
        let place = whole(client, HEAD + 12 - scroll, STAGE);
        let (all, share) = self.share(client);
        let size = |value: i32| (i64::from(value) * share / 65536) as i32;
        let (x, y) = (place.left + (place.width() - size(all.width())) / 2, place.bottom - size(all.height()) - if self.is_flat() { 0 } else { (STAGE - size(all.height())) / 2 });
        let gap = if self.has_many() { APART / 2 } else { 0 };
        self.screens.iter().map(|screen| {
            let area = screen.area.moved(-all.left, -all.top);
            Rect::new(size(area.left), size(area.top), size(area.right), size(area.bottom)).moved(x, y).grown(-gap)
        }).collect()
    }
    /// Stehen alle unten auf einer Höhe? Dann passt die Beschriftung darunter, sonst steht die Nummer im Bild.
    fn is_flat(&self) -> bool {
        self.screens.iter().all(|screen| screen.area.bottom == self.screens[0].area.bottom)
    }
    /// Zeigen die Bilder oben die echten Größen zueinander? Das stimmt, sobald alles überall gleich groß ist.
    fn is_real(&self) -> bool {
        self.same && (1..self.screens.len()).all(|at| inches::follows(&self.monitors, at))
    }
    /// Karte unter den Bildern
    fn card(&self, client: &Rect, scroll: i32, count: usize) -> Rect {
        whole(client, HEAD + 12 + STAGE + CAPTION * if self.has_many() { 2 } else { 1 } + 14 - scroll, ROW * count as i32)
    }
    /// Diagonale eines Bildschirms in Worten
    fn inches(&self, at: usize) -> Option<String> {
        self.monitors.get(at)?.shown().inches.map(|tenths| format!("{} Zoll", inches::text(tenths)))
    }
    /// Zeilen einer Seite. Auf der ersten Seite stehen die Bildschirme in einer eigenen Karte, siehe `split`.
    fn lines(&self, page: usize) -> Vec<Line> {
        let percent = |screen: &Screen| format!("{} %", screen.scale.percent());
        if page == SCREEN && self.has_many() {
            let missing = (0..self.screens.len()).find(|&at| self.inches(at).is_none()).filter(|_| self.same);
            let about = missing.map_or("Fenster und Schrift sind auf jedem Bildschirm gleich groß.".into(), |at| format!("Bei Bildschirm {} fehlt noch die Bildschirmgröße.", at + 1));
            let mut lines: Vec<Line> = vec![("Überall gleich groß".into(), about, String::new(), Some(Action::Display(Do::Same)))];
            if self.same {
                lines.push(("Größe insgesamt".into(), "Gilt für alle Bildschirme".into(), self.screens.first().map_or(String::new(), percent), Some(Action::Page(SCALE))));
            }
            lines.extend(self.screens.iter().enumerate().map(|(at, screen)| {
                let side = if at == 0 { "Hauptbildschirm" } else { SIDES[self.side(at)] };
                let about = self.inches(at).map_or(side.into(), |inches| format!("{side}, {inches}"));
                (format!("Bildschirm {}", at + 1), about, format!("{}, {}", show(screen.now), percent(screen)), Some(Action::Display(Do::One(at))))
            }));
            return lines;
        }
        let size = self.chosen().map_or(String::new(), |screen| show(screen.now));
        let about = if self.free { "Wie viele Bildpunkte er zeigt" } else { "Lässt sich ohne eigenen Grafiktreiber nicht ändern" };
        let mut lines: Vec<Line> = vec![("Auflösung".into(), about.into(), size, self.free.then_some(Action::Page(RESOLUTION)))];
        if self.at > 0 {
            lines.push(("Lage".into(), "Von Bildschirm 1 aus gesehen".into(), SIDES[self.side(self.at)].into(), Some(Action::Display(Do::Side))));
        }
        if let Some(one) = self.monitors.get(self.at).filter(|_| self.has_many()) {
            let about = if one.own.is_some() { "Selbst eingetragen" } else if one.told.is_some() { "Vom Bildschirm gemeldet" } else { "Er meldet sie nicht, hier lässt sie sich eintragen" };
            lines.push(("Bildschirmgröße".into(), about.into(), self.inches(self.at).unwrap_or("Unbekannt".into()), Some(Action::Page(INCHES))));
        }
        let follows = self.follows();
        let about = match () {
            _ if follows => "Automatisch, passend zu Bildschirm 1",
            _ if !self.has_many() => "Schrift, Knöpfe und Fenster",
            _ if self.same && self.at == 0 => "Gilt für alle Bildschirme",
            _ => "Schrift, Knöpfe und Fenster auf diesem Bildschirm",
        };
        lines.push(("Größe".into(), about.into(), self.chosen().map_or(String::new(), percent), (!follows).then_some(Action::Page(SCALE))));
        lines
    }
    /// Bekommt der gewählte seine Größe vom ersten?
    fn follows(&self) -> bool {
        inches::follows(&self.monitors, self.at)
    }
    /// So viele Zeilen stehen in der ersten Karte.
    fn split(&self, page: usize, count: usize) -> usize {
        if page == SCREEN && self.has_many() { count - self.screens.len() } else { count }
    }
    /// Die Karten einer Seite und ihre Zeilen
    fn cards(&self, page: usize, client: &Rect, scroll: i32, count: usize) -> (Vec<Rect>, Vec<Rect>) {
        let split = self.split(page, count);
        let first = if page == SCREEN { self.card(client, scroll, split) } else { whole(client, HEAD - scroll, ROW * split as i32) };
        let mut cards = vec![first];
        if split < count {
            cards.push(whole(client, first.bottom + GAP, ROW * (count - split) as i32));
        }
        let lines = cards.iter().flat_map(|card| rows(card, (card.height() / ROW) as usize)).collect();
        (cards, lines)
    }
    /// Steht unter den Zeilen noch ein Hinweis?
    fn hint(&self, page: usize) -> &'static str {
        if page == ONE && self.follows() { "Wer „Überall gleich groß“ ausschaltet, wählt die Größe hier für diesen Bildschirm selbst." } else { "" }
    }
    /// Stufen für „Größe“
    fn scales(&self) -> Vec<i32> {
        inches::steps(&self.monitors, self.at)
    }

    /// Liegt dieses Fenster auf dem Bildschirm, um den es geht?
    fn is_here(&self) -> bool {
        let mut area = Rect::default();
        unsafe { GetWindowRect(self.window, &mut area) };
        self.chosen().is_some_and(|screen| screen.area.contains((area.left + area.right) / 2, (area.top + area.bottom) / 2))
    }
    /// Seite „Bildschirmgröße“: Karte mit dem Feld, Karte zum Messen, Platz für den Rahmen darin, Regler, „Abbrechen“ und „Übernehmen“
    fn sheet(&self, client: &Rect, scroll: i32) -> [Rect; 6] {
        let field = whole(client, HEAD - scroll, ROW);
        let top = field.bottom + 16 + TITLE;
        let inner = Rect { left: field.left + TILE_GAP, right: field.right - TILE_GAP, top: top + 64, bottom: top + 64 };
        let here = self.is_here();
        let wide = WIDEST.min(inner.width());
        let frame = Rect::sized((inner.left + inner.right - wide) / 2, inner.top, wide, if here { wide * CARD.1 / CARD.0 } else { 0 });
        let track = Rect::sized(inner.left + 58, frame.bottom + 18, inner.width() - 116, if here { KNOB } else { 0 });
        let measure = Rect { top, bottom: if here { track.bottom + 18 } else { top + 62 }, ..field };
        let button = |right: i32, width: i32| Rect::sized(right - width, measure.bottom + 14, width, 32);
        let take = button(field.right, 110);
        [field, measure, frame, track, button(take.left - 8, 98), take]
    }
    /// Breite des Rahmens und die kleinste und größte
    fn width(&self, sheet: &[Rect; 6]) -> (i32, i32, i32) {
        let wide = self.monitors.get(self.at).zip(self.draft).and_then(|(one, inches)| grafik::inches::Shown { inches: Some(inches), ..one.shown() }.card(one.scale));
        let most = sheet[2].width().max(NARROWEST + 1);
        (wide.unwrap_or(0).clamp(NARROWEST, most), NARROWEST, most)
    }
    pub unsafe fn arrange(&self, page: usize, client: &Rect, scroll: i32, shown: bool) {
        let row = self.sheet(client, scroll)[0];
        let seen = shown && page == INCHES && row.top >= HEAD - 20;
        SetWindowPos(self.field, 0, row.right - TILE_GAP - 34 - 12 - 76, row.top + (ROW - 32) / 2, 76, 32, if seen { 0x54 } else { 0x94 });
    }
    /// Die Zahl im Feld ist markiert, wer tippt, ersetzt sie.
    pub unsafe fn start_typing(&self) {
        SetFocus(self.field);
        SendMessageW(self.field, 0xb1, 0, -1);
    }
    pub fn is_field(&self, field: u64) -> bool {
        field == self.field
    }
    unsafe fn read(&self) -> Option<i32> {
        inches::read(&String::from_utf16_lossy(&window_text(self.field)))
    }
    /// Stellt den Regler, das Feld zeigt es gleich mit.
    fn put(&mut self, inches: i32) {
        self.draft = Some(inches.clamp(grafik::inches::LEAST, grafik::inches::MOST));
        unsafe { SetWindowTextW(self.field, wide(&self.draft.map_or(String::new(), inches::text)).as_ptr()) };
    }
    pub fn is_measuring(&self) -> bool {
        self.measuring
    }
    pub fn start_measuring(&mut self, client: &Rect, scroll: i32, x: i32) {
        self.measuring = true;
        self.measure(client, scroll, x);
    }
    pub fn let_go(&mut self) {
        self.measuring = false;
    }
    /// Die Maus steht auf dem Regler bei `x`. Rechts ist der Rahmen groß, der Bildschirm also klein.
    pub fn measure(&mut self, client: &Rect, scroll: i32, x: i32) {
        let sheet = self.sheet(client, scroll);
        let (_, least, most) = self.width(&sheet);
        let (track, long) = (sheet[3], (sheet[3].width() - KNOB).max(1));
        let wide = least + ((x - track.left - KNOB / 2).clamp(0, long) * (most - least) + long / 2) / long;
        if let Some(inches) = self.monitors.get(self.at).map(|one| one.shown().measured(one.scale, wide)) {
            self.put(inches);
        }
    }
    /// Pfeiltasten auf dem Regler, ein Zehntelzoll je Druck
    pub fn slide_key(&mut self, code: u32) -> bool {
        let by = match code {
            0x25 => 1,
            0x27 => -1,
            _ => return false,
        };
        self.put(self.draft.unwrap_or(240) + by);
        true
    }
    unsafe fn paint_sheet(&self, app: &App, dc: u64, client: &Rect) {
        let normal = GetStockObject(17);
        let sheet = self.sheet(client, app.scroll);
        let [row, measure, frame, track, cancel, take] = sheet;
        card(dc, &row);
        label(dc, &row, "Diagonale", "Steht meist auf der Verpackung oder im Namen des Monitors.", 34 + 12 + 76 + 8);
        write(dc, normal, Rect { left: row.right - TILE_GAP - 34, right: row.right - 8, ..row }, INK, "Zoll", LINE);
        write(dc, app.fonts[1], Rect { top: measure.top - TITLE, bottom: measure.top - 6, ..measure }, INK, "Oder mit einer Karte messen", LINE);
        card(dc, &measure);
        let text = Rect { left: measure.left + TILE_GAP, right: measure.right - TILE_GAP, top: measure.top + 12, bottom: measure.top + 54 };
        let here = track.height() > 0;
        let about = if here { "Halte eine Bankkarte an den Bildschirm und zieh den Regler, bis der Rahmen genau so groß ist.".into() } else {
            format!("Zieh dieses Fenster auf Bildschirm {}, dann lässt sich dort mit einer Bankkarte messen.", self.at + 1)
        };
        // DT_WORDBREAK
        write(dc, normal, text, INK, &about, 0x10);
        if here {
            let (wide, least, most) = self.width(&sheet);
            let tall = (wide * CARD.1 + CARD.0 / 2) / CARD.0;
            dashed(dc, &Rect::sized((frame.left + frame.right - wide) / 2, (frame.top + frame.bottom - tall) / 2, wide, tall));
            write(dc, normal, frame, MUTED, if wide < 150 { "Karte" } else { "Karte hier anlegen" }, LINE | 1);
            write(dc, normal, Rect { left: track.left - 58, right: track.left, ..track }, MUTED, "Kleiner", LINE);
            write(dc, normal, Rect { left: track.right, right: track.right + 58, ..track }, MUTED, "Größer", LINE | 2);
            let action = Action::Display(Do::Measure);
            let bar = Rect { top: track.top + KNOB / 2 - 2, bottom: track.top + KNOB / 2 + 2, ..track };
            let knob = Rect::sized(track.left + (track.width() - KNOB) * (wide - least) / (most - least), track.top, KNOB, KNOB);
            pill(dc, &bar, color(BORDER));
            pill(dc, &Rect { right: knob.left + KNOB / 2, ..bar }, color(ACCENT));
            let focus = app.keys && app.focus == action;
            if focus {
                round(dc, &knob.grown(3), KNOB / 2 + 3, color(SURFACE), color(INK));
            }
            round(dc, &knob, KNOB / 2, color(SURFACE), color(if focus || self.measuring || app.hot == Some(action) { INK } else { CONTROL }));
        }
        app.button(dc, &cancel, Action::Display(Do::Cancel), "Abbrechen");
        if app.keys && app.focus == Action::Display(Do::Take) {
            round(dc, &take.grown(3), 10, color(SURFACE), color(INK));
        }
        round(dc, &take, CONTROL_RADIUS, color(ACCENT), color(ACCENT));
        write(dc, normal, take, ON_ACCENT, "Übernehmen", LINE | 1);
    }
    /// Unter der Liste: „Alle anzeigen“ und „Ans Fenster anpassen“
    fn second_card(&self, client: &Rect, scroll: i32) -> Rect {
        let list = whole(client, HEAD - scroll, ROW * self.sizes(false).len() as i32);
        whole(client, list.bottom + 14, ROW * if self.at == 0 { 2 } else { 1 })
    }
    pub fn bottom(&self, page: usize, client: &Rect, scroll: i32) -> i32 {
        match page {
            RESOLUTION => self.second_card(client, scroll).bottom,
            SIZES => whole(client, HEAD - scroll, ROW * self.sizes(true).len() as i32).bottom,
            SCALE => whole(client, HEAD - scroll, ROW * self.scales().len() as i32).bottom,
            INCHES => self.sheet(client, scroll)[5].bottom,
            _ => {
                let cards = self.cards(page, client, scroll, self.lines(page).len()).0;
                cards.last().map_or(0, |card| card.bottom) + if self.hint(page).is_empty() { 0 } else { 8 + 40 }
            }
        }
    }
    /// Die Rückfrage: Karte, „Behalten“ und „Zurück“
    fn question(client: &Rect) -> [Rect; 3] {
        let width = 428.min(client.right - 24);
        let card = Rect::sized((client.right - width) / 2, ((client.bottom - 182) / 2).max(8), width, 182);
        let button = |right: i32, width: i32| Rect::sized(right - width, card.bottom - 20 - 32, width, 32);
        let undo = button(card.right - 22, 74);
        [card, button(undo.left - 8, 84), undo]
    }
    pub fn items(&self, page: usize, client: &Rect, scroll: i32) -> Vec<(Rect, Action)> {
        let act = |area: Rect, what: Do| (area, Action::Display(what));
        if self.trial.is_some() {
            let [_, keep, undo] = Self::question(client);
            return vec![act(keep, Do::Keep), act(undo, Do::Undo)];
        }
        self.places(page, client, scroll)
    }
    fn places(&self, page: usize, client: &Rect, scroll: i32) -> Vec<(Rect, Action)> {
        let act = |area: Rect, what: Do| (area, Action::Display(what));
        match page {
            RESOLUTION | SIZES => {
                let sizes = self.sizes(page == SIZES);
                let places = rows(&whole(client, HEAD - scroll, 0), sizes.len());
                let mut items: Vec<_> = places.into_iter().zip(sizes).map(|(area, size)| act(area, Do::Size(size))).collect();
                if page == RESOLUTION {
                    let more = rows(&self.second_card(client, scroll), 2);
                    items.push((more[0], Action::Page(SIZES)));
                    if self.at == 0 {
                        items.push(act(knob(&more[1]), Do::Follow));
                    }
                }
                items
            }
            SCALE => rows(&whole(client, HEAD - scroll, 0), self.scales().len()).into_iter().zip(self.scales()).map(|(area, percent)| act(area, Do::Scale(percent))).collect(),
            INCHES => {
                let [_, _, _, track, cancel, take] = self.sheet(client, scroll);
                let mut items = vec![act(cancel, Do::Cancel), act(take, Do::Take)];
                if track.height() > 0 {
                    items.insert(0, act(track, Do::Measure));
                }
                items
            }
            _ => {
                let lines = self.lines(page);
                let places = self.cards(page, client, scroll, lines.len()).1;
                let mut items: Vec<_> = places.into_iter().zip(lines).filter_map(|(area, line)| {
                    let action = line.3?;
                    Some((if action == Action::Display(Do::Same) { knob(&area) } else { area }, action))
                }).collect();
                if page == SCREEN && self.has_many() {
                    items.extend(self.stage(client, scroll).into_iter().enumerate().map(|(at, area)| act(area, Do::Screen(at))));
                }
                items
            }
        }
    }

    unsafe fn paint_stage(&self, app: &App, dc: u64, client: &Rect) {
        let places = self.stage(client, app.scroll);
        let flat = self.is_flat();
        let order = (0..places.len()).filter(|&at| self.held.is_none_or(|held| held.0 != at)).chain(self.held.map(|held| held.0));
        for at in order {
            let (Some(mut place), Some(screen)) = (places.get(at).copied(), self.screens.get(at)) else { continue };
            if let Some((_, from, to)) = self.held.filter(|held| held.0 == at) {
                place = place.moved(to.x - from.x, to.y - from.y);
            }
            let hot = self.has_many() && (app.hot == Some(Action::Display(Do::Screen(at))) || self.held.is_some_and(|held| held.0 == at));
            if hot {
                round(dc, &place.grown(3), 13, color(CANVAS), color(CONTROL));
            }
            let frame = gui::color(FRAME);
            round(dc, &place, 10, frame, frame);
            let inner = place.grown(-BEZEL);
            let size = (inner.width(), inner.height());
            if size.0 > 8 && size.1 > 8 {
                if let Some(mut image) = preview::screen(app.grounds.borrow_mut(), &app.chosen, size, false) {
                    let area = Rect::new(0, 0, size.0, size.1).grown(-(size.1 / 26).max(2));
                    preview::bar(&mut Canvas::new(&mut image), &area, taskbar::look(), (size.1 / 10).clamp(7, 16), true);
                    preview::show(dc, &inner, &image, 5, FRAME, None);
                }
            }
            let number = format!("{}", at + 1);
            if !flat {
                let chip = Rect::sized((place.left + place.right) / 2 - 13, (place.top + place.bottom) / 2 - 13, 26, 26);
                round(dc, &chip, 13, color(SURFACE), color(BORDER));
                write(dc, app.fonts[1], chip, INK, &number, LINE | 1);
                continue;
            }
            // So breit wie der Text, auch wenn der Bildschirm schmaler ist
            let below = Rect { top: place.bottom + 8, bottom: place.bottom + CAPTION, left: place.left - 40, right: place.right + 40 };
            if !self.has_many() {
                write(dc, GetStockObject(17), below, MUTED, &show(screen.now), LINE | 1);
                continue;
            }
            let text = if at == 0 { "Hauptbildschirm" } else { SIDES[self.side(at)] };
            // Die Nummer steht fett davor, beides zusammen in der Mitte.
            let wide = measure(GetStockObject(17), &text.encode_utf16().collect::<Vec<_>>())[0];
            let left = (below.left + below.right - wide - 16) / 2;
            write(dc, app.fonts[1], Rect { left, right: left + 16, ..below }, INK, &number, LINE);
            write(dc, GetStockObject(17), Rect { left: left + 16, ..below }, MUTED, text, LINE);
        }
        if self.has_many() {
            let top = HEAD + 12 + STAGE + CAPTION - app.scroll;
            write(dc, GetStockObject(17), whole(client, top, CAPTION), MUTED, match (self.free, self.is_real()) {
                (true, true) => "So groß wie in echt. Zum Anordnen ziehen",
                (true, false) => "Zum Anordnen ziehen",
                _ => "",
            }, LINE | 1);
        }
    }
    pub unsafe fn paint(&self, app: &App, dc: u64, client: &Rect) {
        let (page, normal) = (app.page, GetStockObject(17));
        // Solange gefragt wird, liegen die Zeilen darunter, sind aber nicht zu treffen.
        let items = self.places(page, client, app.scroll);
        match page {
            RESOLUTION | SIZES | SCALE => {
                let count = items.iter().filter(|item| matches!(item.1, Action::Display(Do::Size(_) | Do::Scale(_)))).count();
                card(dc, &whole(client, HEAD - app.scroll, ROW * count as i32));
                if page == RESOLUTION {
                    let second = self.second_card(client, app.scroll);
                    card(dc, &second);
                }
                let trying = self.trial.as_ref().map(|trial| trial.new);
                for (at, (area, action)) in items.into_iter().enumerate() {
                    if area.bottom < 0 || area.top > client.bottom {
                        continue;
                    }
                    match action {
                        Action::Display(Do::Size(size)) => {
                            let now = trying.or(self.chosen().map(|screen| screen.now));
                            let on = now == Some(size) && !(self.at == 0 && self.follows);
                            let best = self.chosen().is_some_and(|screen| screen.best == size);
                            choice(app, dc, &area, action, on, at == 0, (&show(size), called(size)), best);
                        }
                        Action::Display(Do::Scale(percent)) => {
                            let info = wallpaper::screen();
                            let on = self.chosen().is_some_and(|screen| screen.scale.percent() == percent);
                            choice(app, dc, &area, action, on, at == 0, (&format!("{percent} %"), ""), self.at == 0 && info[18] as i32 == percent);
                        }
                        Action::Page(_) => {
                            way(app, dc, &area, action, true);
                            label(dc, &area, "Alle anzeigen", "", 70);
                            let value = Rect { right: area.right - 42, ..area };
                            write(dc, normal, value, MUTED, &format!("{}", self.sizes(true).len()), LINE | 2);
                        }
                        _ => {
                            let row = Rect { left: side(client) + EDGE, right: client.right - EDGE, top: area.top - 15, bottom: area.top - 15 + ROW };
                            line(dc, &row);
                            label(dc, &row, "Ans Fenster anpassen", "Nur in einer virtuellen Maschine. Die Auflösung folgt der Fenstergröße.", 60);
                            app.switch(dc, &area, action, self.follows);
                        }
                    }
                }
            }
            INCHES => self.paint_sheet(app, dc, client),
            _ => {
                if page == SCREEN {
                    self.paint_stage(app, dc, client);
                }
                let lines = self.lines(page);
                let (cards, places) = self.cards(page, client, app.scroll, lines.len());
                cards.iter().for_each(|area| card(dc, area));
                let hint = self.hint(page);
                if let (Some(last), false) = (cards.last(), hint.is_empty()) {
                    // DT_WORDBREAK
                    write(dc, normal, Rect { left: last.left + 2, top: last.bottom + 8, bottom: last.bottom + 48, ..*last }, MUTED, hint, 0x10);
                }
                for (area, (name, about, value, action)) in places.into_iter().zip(lines) {
                    let first = cards.iter().any(|card| card.top == area.top);
                    if action == Some(Action::Display(Do::Same)) {
                        label(dc, &area, &name, &about, 60);
                        app.switch(dc, &knob(&area), Action::Display(Do::Same), self.same);
                        continue;
                    }
                    let mut end = area.right - TILE_GAP;
                    match action {
                        Some(action) => {
                            way(app, dc, &area, action, first);
                            end -= 26;
                        }
                        None if !first => line(dc, &area),
                        None => {}
                    }
                    let wide = measure(normal, &value.encode_utf16().collect::<Vec<_>>())[0] + 8;
                    write(dc, normal, Rect { left: end - wide, right: end, ..area }, INK, &value, LINE | 2);
                    label(dc, &area, &name, &about, area.right - TILE_GAP - end + wide + 8);
                }
            }
        }
    }
    /// Die Rückfrage liegt über allem, auch über der Liste links.
    pub unsafe fn paint_question(&self, app: &App, dc: u64, client: &Rect) {
        let Some(trial) = &self.trial else { return };
        // Das echte Suchfeld ist so lange versteckt, sonst bliebe es hell.
        if let Some(width) = app.sidebar(client) {
            let field = Rect::sized(12, crate::FIELD, width - 24, 32);
            round(dc, &field, CONTROL_RADIUS, color(SURFACE), color(CONTROL));
            write(dc, GetStockObject(17), Rect { left: field.left + 8, ..field }, FAINT, "Suchen", LINE);
        }
        NyuDrawPixels(dc, client, &0x4d00_0000, 1, 1);
        let [card, keep, undo] = Self::question(client);
        shadow(dc, &card);
        crate::card(dc, &card);
        let text = Rect { left: card.left + 22, right: card.right - 22, ..card };
        write(dc, app.fonts[1], Rect { top: card.top + 18, bottom: card.top + 44, ..text }, INK, "Auflösung behalten?", LINE);
        let left = trial.until.saturating_sub(GetTickCount64());
        let seconds = left.div_ceil(1000);
        let about = format!("Der Bildschirm zeigt jetzt {}. Ohne Antwort gilt in {seconds} Sekunde{} wieder {}.", show(trial.new), if seconds == 1 { "" } else { "n" }, show(trial.old));
        // DT_WORDBREAK
        write(dc, GetStockObject(17), Rect { top: card.top + 50, bottom: card.top + 92, ..text }, MUTED, &about, 0x10);
        let bar = Rect { top: card.top + 105, bottom: card.top + 111, ..text };
        pill(dc, &bar, color(ELEVATED));
        let done = (i64::from(bar.width()) * left as i64 / WAIT as i64) as i32;
        if done >= bar.height() {
            pill(dc, &Rect { right: bar.left + done, ..bar }, gui::color(tint().map_or(0x2f8fe0, grafik::readable)));
        }
        app.button(dc, &keep, Action::Display(Do::Keep), "Behalten");
        let focus = app.keys && app.focus == Action::Display(Do::Undo);
        if focus {
            round(dc, &undo.grown(3), 10, color(SURFACE), color(INK));
        }
        round(dc, &undo, CONTROL_RADIUS, color(ACCENT), color(ACCENT));
        write(dc, GetStockObject(17), undo, ON_ACCENT, "Zurück", LINE | 1);
    }

    /// Hält einen Bildschirm fest.
    pub fn grab(&mut self, at: usize, x: i32, y: i32) -> bool {
        if !self.free || !self.has_many() {
            return false;
        }
        self.held = Some((at, Point { x, y }, Point { x, y }));
        true
    }
    pub fn dragging(&self) -> bool {
        self.held.is_some()
    }
    pub fn drag(&mut self, x: i32, y: i32) {
        if let Some(held) = &mut self.held {
            held.2 = Point { x, y };
        }
    }
    /// Losgelassen: Er bleibt, wo er ist, und rückt nur an den nächsten Nachbarn heran.
    pub fn drop(&mut self, client: &Rect) -> Result<(), &'static str> {
        let Some((at, from, to)) = self.held.take() else { return Ok(()) };
        // Ein Klick ist noch kein Ziehen.
        if (to.x - from.x).abs() + (to.y - from.y).abs() < 4 {
            return Ok(());
        }
        let share = self.share(client).1;
        let real = |value: i32| (i64::from(value) * 65536 / share) as i32;
        let mut areas: Vec<Rect> = self.screens.iter().map(|screen| screen.area).collect();
        let Some(area) = areas.get_mut(at) else { return Ok(()) };
        *area = area.moved(real(to.x - from.x), real(to.y - from.y));
        let scales: Vec<Scale> = self.screens.iter().map(|screen| screen.scale).collect();
        let wishes = grafik::arrange::wishes(&scales, &areas, at, real(PULL));
        // Dort zählen die Ausgänge der Karte, hier die Reihenfolge.
        let places: Vec<u32> = wishes.into_iter().map(|wish| Wish { at: self.screens[wish.at].output, ..wish }.pack()).collect();
        self.place(&places)
    }
    /// Legt alle weiteren dorthin, der erste Wert zählt nicht.
    fn place(&mut self, places: &[u32]) -> Result<(), &'static str> {
        let changed: Vec<_> = self.screens.iter().zip(places).skip(1).filter(|(screen, place)| screen.place != **place).map(|(screen, place)| (screen.output, *place)).collect();
        if changed.is_empty() {
            return Ok(());
        }
        let done = changed.into_iter().try_for_each(|(output, place)| result(unsafe { NyuSetMode(place, output as u32, MODE_PLACE) }));
        self.refresh();
        done?;
        kept()
    }

    /// Stellt probeweise um und fragt nach.
    unsafe fn try_size(&mut self, window: u64, size: [u32; 2]) -> Result<(), &'static str> {
        let Some(&screen) = self.chosen().filter(|_| self.free && self.trial.is_none()) else { return Ok(()) };
        if screen.now == size {
            // Sie gilt schon, nur vielleicht nicht fest.
            return if self.at == 0 && self.follows { self.keep(screen.output, size) } else { Ok(()) };
        }
        let output = (screen.output as u32) << MODE_OUTPUT;
        result(NyuSetMode(size[0], size[1], MODE_BRIEF | output))?;
        self.trial = Some(Trial { output: screen.output, new: size, old: screen.now, until: GetTickCount64() + WAIT });
        SetTimer(window, TICK, 100, 0);
        self.refresh();
        Ok(())
    }
    unsafe fn keep(&mut self, output: usize, size: [u32; 2]) -> Result<(), &'static str> {
        // Wer die empfohlene nimmt, braucht keinen Wunsch.
        let best = self.screens.iter().any(|screen| screen.output == output && screen.best == size);
        let size = if best { [0, 0] } else { size };
        let done = result(NyuSetMode(size[0], size[1], MODE_KEEP | (output as u32) << MODE_OUTPUT));
        self.refresh();
        done?;
        kept()
    }
    /// Die Antwort. Nach einem Nein oder ohne Antwort gilt wieder, was vorher galt.
    pub unsafe fn answer(&mut self, window: u64, keep: bool) -> Result<(), &'static str> {
        let Some(trial) = self.trial.take() else { return Ok(()) };
        KillTimer(window, TICK);
        if keep {
            return self.keep(trial.output, trial.new);
        }
        let done = result(NyuSetMode(0, 0, MODE_BRIEF | (trial.output as u32) << MODE_OUTPUT));
        self.refresh();
        done
    }
    /// Ist die Zeit um?
    pub fn is_late(&self) -> bool {
        self.trial.as_ref().is_some_and(|trial| unsafe { GetTickCount64() } >= trial.until)
    }
}
/// Merkt es sich fürs nächste Anmelden.
fn kept() -> Result<(), &'static str> {
    if wallpaper::remember_mode() { Ok(()) } else { Err("Das gilt jetzt, ließ sich aber nicht merken. Nach einem Neustart ist es wieder wie vorher.") }
}
/// Gestrichelter Rahmen, so groß wie eine Bankkarte
unsafe fn dashed(dc: u64, area: &Rect) {
    const EDGE: i32 = 2;
    const DASH: i32 = 6;
    const HOLE: i32 = 4;
    let radius = (area.width() / 27).max(4);
    round(dc, area, radius, color(CONTROL), color(CONTROL));
    round(dc, &area.grown(-EDGE), radius - 1, color(ELEVATED), color(ELEVATED));
    // Die Ecken bleiben ganz, dazwischen fehlt immer wieder ein Stück.
    let holes = |from: i32, to: i32| {
        let count = ((to - from - DASH) / (DASH + HOLE)).max(0);
        let start = from + (to - from - count * (DASH + HOLE) + DASH) / 2;
        (0..count).map(move |at| start + at * (DASH + HOLE))
    };
    for x in holes(area.left + radius, area.right - radius) {
        fill(dc, &Rect::sized(x, area.top, HOLE, EDGE), color(ELEVATED));
        fill(dc, &Rect::sized(x, area.bottom - EDGE, HOLE, EDGE), color(ELEVATED));
    }
    for y in holes(area.top + radius, area.bottom - radius) {
        fill(dc, &Rect::sized(area.left, y, EDGE, HOLE), color(ELEVATED));
        fill(dc, &Rect::sized(area.right - EDGE, y, EDGE, HOLE), color(ELEVATED));
    }
}
/// Schalter rechts in einer Zeile
fn knob(area: &Rect) -> Rect {
    Rect::sized(area.right - TILE_GAP - 44, area.top + 15, 44, 24)
}
/// An welcher Seite von `main` liegt `own`? Reihenfolge wie `SIDES`
fn nearest(main: &Rect, own: &Rect) -> usize {
    let (x, y) = (own.left + own.right - main.left - main.right, own.top + own.bottom - main.top - main.bottom);
    // Wie weit sie auseinander sind, gemessen an ihrer Größe
    if i64::from(x.abs()) * i64::from(main.height() + own.height()) >= i64::from(y.abs()) * i64::from(main.width() + own.width()) { usize::from(x < 0) } else if y < 0 { 2 } else { 3 }
}
/// Weicher Schatten unter einer Karte: Er folgt den runden Ecken und wird nach außen immer schwächer.
unsafe fn shadow(dc: u64, card: &Rect) {
    const REACH: i32 = 26;
    let area = card.moved(0, 8).grown(REACH);
    let (width, height) = (area.width(), area.height());
    let mut pixels = Vec::with_capacity((width * height).max(0) as usize);
    for y in 0..height {
        for x in 0..width {
            // Abstand zu einem Rechteck, das innen so weit zurückspringt wie es außen reicht. Beides in Quadraten, 0 bis `most`.
            let away = |at: i32, all: i32| (2 * REACH - at).max(at - (all - 1 - 2 * REACH)).max(0);
            let (dx, dy, most) = (away(x, width), away(y, height), 4 * REACH * REACH);
            let left = (most - dx * dx - dy * dy).max(0);
            pixels.push((i64::from(left) * i64::from(left) * 110 / (i64::from(most) * i64::from(most))) as u32 * 0x100_0000);
        }
    }
    NyuDrawPixels(dc, &area, pixels.as_ptr(), width, height);
}
/// Zeile einer Liste, in der eines gilt: Kreis vorn, Name, rechts „Empfohlen“
#[allow(clippy::too_many_arguments)]
unsafe fn choice(app: &App, dc: u64, area: &Rect, action: Action, on: bool, first: bool, (name, about): (&str, &str), best: bool) {
    if !first {
        line(dc, area);
    }
    // `radio` zeichnet rechts in seinem Feld.
    app.radio(dc, &Rect { right: area.left + 2 * TILE_GAP + 20, ..*area }, action, on);
    label(dc, &Rect { left: area.left + 32, ..*area }, name, about, 100);
    if best {
        write(dc, GetStockObject(17), Rect { right: area.right - TILE_GAP, ..*area }, MUTED, "Empfohlen", LINE | 2);
    }
}

pub unsafe fn act(window: u64, what: Do) {
    let Some(app) = app(window) else { return };
    let done = match what {
        Do::One(at) => {
            app.display.at = at;
            return crate::act(window, Action::Page(ONE));
        }
        Do::Side => {
            let field = app.items(&size(window)).into_iter().find(|item| item.1 == Action::Display(what)).map(|item| item.0);
            let now = Some(app.display.side(app.display.at));
            let Some(side) = field.and_then(|field| taskbar::choose_from(window, &field, &SIDES, now)) else { return };
            let Some(app) = self::app(window) else { return };
            let mut places: Vec<u32> = app.display.screens.iter().map(|screen| screen.place).collect();
            if let Some(place) = places.get_mut(app.display.at) {
                *place = side as u32;
            }
            app.display.place(&places)
        }
        Do::Size(size) => app.display.try_size(window, size).and_then(|_| inches::apply()),
        Do::Follow => {
            let on = !app.display.follows;
            let size = if on { [MODE_FOLLOW; 2] } else { [0, 0] };
            let done = result(NyuSetMode(size[0], size[1], MODE_KEEP)).and_then(|_| kept());
            app.display.refresh();
            done
        }
        Do::Scale(percent) => match app.display.monitors.get(app.display.at).filter(|_| app.display.at > 0) {
            Some(one) => inches::set_percent(one, percent),
            None => wallpaper::set_scale(percent as u32),
        },
        Do::Keep | Do::Undo => app.display.answer(window, what == Do::Keep).and_then(|_| inches::apply()),
        Do::Same => inches::set_same(!app.display.same),
        Do::Cancel => return crate::act(window, Action::Back),
        Do::Take => {
            let empty = window_text(app.display.field).iter().all(|&unit| unit == 32);
            let (Some(one), inches) = (app.display.monitors.get(app.display.at), app.display.read()) else { return };
            // Ein leeres Feld heißt: nimm wieder, was er selbst meldet.
            if inches.is_none() && !(empty && one.told.is_some()) {
                return complain(window, Err("Trag die Diagonale in Zoll ein, zum Beispiel 27 oder 15,6."));
            }
            let done = inches::set_inches(one, inches);
            app.display.refresh();
            crate::act(window, Action::Back);
            return complain(window, done);
        }
        Do::Screen(_) | Do::Measure => return,
    };
    settle(window);
    complain(window, done);
}
/// Im Feld steht eine andere Diagonale, der Rahmen zeigt sie gleich.
pub unsafe fn typed(window: u64) {
    let Some(app) = app(window) else { return };
    if let (Some(inches), false) = (app.display.read(), app.display.measuring) {
        app.display.draft = Some(inches);
        repaint(window);
    }
}
/// Nach einer Änderung: Was gewählt war, gibt es vielleicht nicht mehr.
pub unsafe fn settle(window: u64) {
    let client = size(window);
    let Some(app) = app(window) else { return };
    app.display.refresh();
    if !app.display.has(app.page) {
        return crate::act(window, Action::Back);
    }
    if app.display.is_trying() {
        app.focus = Action::Display(Do::Undo);
    } else if !app.items(&client).iter().any(|item| item.1 == app.focus) {
        app.focus = app.home();
    }
    app.hot = None;
    scroll(window, 0);
    app.arrange(window, &client);
    repaint(window);
}
/// Alle 100 ms, solange gefragt wird
pub unsafe fn tick(window: u64) {
    let Some(app) = app(window) else { return };
    if app.display.is_late() {
        let done = app.display.answer(window, false);
        settle(window);
        return complain(window, done);
    }
    repaint(window);
}
