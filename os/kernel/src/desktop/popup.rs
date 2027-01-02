// SPDX-License-Identifier: GPL-2.0-or-later
//! Was das System über den Fenstern aufklappt: Menüs nach einem Rechtsklick auf Schreibtisch und Leiste, der Kalender hinter der Uhr
//! samt den Mitteilungen darüber (`news`) und mit Windows+V der Verlauf der Zwischenablage.
//!
//! Es ist immer höchstens eines offen, und es ist kein Fenster: Das Programm davor bleibt vorn und merkt nichts davon. Solange es
//! offen ist, gehören ihm die Tasten. Ein Klick daneben schließt es und zählt dort trotzdem.
use super::{bar::Look, calendar::{self, Page}, control::{self, Control}, news::{self, View}, paint::{self, TITLE_SIZE}, run::{self, Run}, start::groups::{self, Group}, *};
use crate::clipboard::{self, Kind, Shown};
use alloc::{format, vec};
use grafik::{motion::WHOLE, pane::Inks, sign::{self, sign, Stroke}, Canvas, BOLD, NORMAL};
use nt::option::*;

/// Maße der Menüs, dieselben wie bei Programmen (`user32`)
const EDGE: i32 = 5;
const ROUND: i32 = 10;
const ROW: i32 = 28;
const LINE: i32 = 9;
const BESIDE: i32 = 16;
/// Platz für ein Häkchen links und den Pfeil eines Untermenüs rechts
const MARK: i32 = 20;
const ARROW: i32 = 24;
/// Verwaltung: Breite des Menüs und seines Untermenüs
const MANAGE: (i32, i32) = (300, 210);
/// Darunter zählt noch keine Richtung, in die sich die Maus bewegt.
const SURE: i32 = 4;
/// So weit bleibt es vom Rand des Bildschirms und von der Leiste weg.
const AWAY: i32 = 8;
/// Menu of a program in the taskbar: icons in front, and more air. A list of what it can open will fit above.
const APP_EDGE: i32 = 8;
const APP_ROUND: i32 = 20;
const APP_WIDTH: i32 = 336;
const APP_ICON: i32 = 25;
const APP_TEXT: i32 = 47;

/// Maße der Liste
const WIDTH: i32 = 360;
const HEAD: i32 = 48;
const PAD: i32 = 10;
const CARD: i32 = 64;
const GAP: i32 = 6;
/// So viele Einträge sind höchstens zu sehen, der Rest rollt.
const ROWS: usize = 6;
const EMPTY: i32 = 92;

/// Was ein Eintrag im Menü tut
#[derive(Clone, PartialEq)]
enum Do {
    /// Adresse oder Programm
    Open(String),
    Console,
    /// Neuer Tab der Konsole: mit Administratorrechten, und was schon getippt ist
    Tab(bool, &'static str),
    HideAll,
    CopyTime,
    Front(u32),
    CloseAll(Vec<u32>),
    /// Dieses Fenster anheften oder lösen
    Stay(u32),
    /// Pin a program to the taskbar, or take it away.
    PinBar(String, bool),
    /// Stellt die Taskleiste um.
    Bar(u32),
    /// Drückt auf ein Symbol im Dock.
    Dock(u8),
    /// Klappt nur ein Untermenü auf.
    More,
    /// Im Startmenü: ein Programm anheften oder lösen, einsortieren und mit allen Rechten öffnen
    Pin(String, bool),
    /// Steht ein Programm aus dem Hintergrund in der Leiste?
    Tray(String, bool),
    Sort(String, Group),
    Admin(String),
    /// Fragt, ob ein Paket weg soll.
    Remove(String),
    /// Neustart, Ausschalten oder Abmelden, siehe `start::wish`
    Wish(usize),
    /// Mitteilungen eines Programms so lange stumm, 0 = nicht mehr
    Mute(String, u64),
    Lock,
    /// Startmenü und „Ausführen“
    Search,
    Run,
}
struct Item {
    text: String,
    /// Taste dafür, rechts daneben
    key: String,
    /// Darüber steht ein Strich.
    line: bool,
    /// Mit Häkchen, oder einer, der eins haben könnte
    mark: Option<bool>,
    sub: Vec<Item>,
    what: Do,
    /// Zeichen davor und die Taste, die allein schon reicht. Das gibt es nur in der Verwaltung.
    sign: &'static [Stroke],
    letter: char,
    /// Only in the menu of a program: path of the icon in front, and whether the text is bold
    icon: Option<(String, bool)>,
}
impl Item {
    fn new(text: impl Into<String>, what: Do) -> Self {
        Item { text: text.into(), key: String::new(), line: false, mark: None, sub: Vec::new(), what, sign: &[], letter: '\0', icon: None }
    }
}
/// So hoch ist eine Zeile und der Strich darüber, mit Zeichen ist mehr Luft.
fn heights(items: &[Item]) -> (i32, i32) {
    if is_app(items) { (42, 15) } else if has_signs(items) { (33, 11) } else { (ROW, LINE) }
}
fn has_signs(items: &[Item]) -> bool {
    !is_app(items) && items.iter().any(|item| !item.sign.is_empty())
}
/// The menu of a program in the taskbar
fn is_app(items: &[Item]) -> bool {
    items.iter().any(|item| item.icon.is_some())
}
fn edge(items: &[Item]) -> i32 {
    if is_app(items) { APP_EDGE } else { EDGE }
}
/// Breite und Höhe eines Menüs
fn size(items: &[Item]) -> (i32, i32) {
    let (row, line) = heights(items);
    let height = 2 * edge(items) + items.len() as i32 * row + items.iter().filter(|item| item.line).count() as i32 * line;
    if is_app(items) {
        let width = |item: &Item| if item.icon.as_ref().is_some_and(|icon| icon.1) { BOLD.width(&item.text, TEXT_SIZE) } else { NORMAL.width(&item.text, TEXT_SIZE) }
            + if item.key.is_empty() { 0 } else { NORMAL.width(&item.key, TITLE_SIZE) + 24 };
        return ((items.iter().map(width).max().unwrap_or(0) + APP_EDGE + APP_TEXT + 20).clamp(APP_WIDTH, 460), height);
    }
    if has_signs(items) {
        let longest = items.iter().map(|item| NORMAL.width(&item.text, TITLE_SIZE)).max().unwrap_or(0);
        return (if items.iter().any(|item| !item.sub.is_empty()) { MANAGE.0 } else { MANAGE.1 }.max(longest + 110), height);
    }
    let width = |item: &Item| NORMAL.width(&item.text, TITLE_SIZE) + match () {
        _ if !item.sub.is_empty() => ARROW,
        _ if item.key.is_empty() => 0,
        _ => NORMAL.width(&item.key, TITLE_SIZE) + 32,
    };
    let width = items.iter().map(width).max().unwrap_or(0) + 2 * BESIDE + indent(items);
    (width.clamp(200, 380), height)
}
fn indent(items: &[Item]) -> i32 {
    if items.iter().any(|item| item.mark.is_some()) { MARK } else { 0 }
}
fn row(area: &Rect, items: &[Item], at: usize) -> Rect {
    let (lines, (row, line), edge) = (items[..=at].iter().filter(|item| item.line).count() as i32, heights(items), edge(items));
    Rect::sized(area.left + edge, area.top + edge + at as i32 * row + lines * line, area.width() - 2 * edge, row)
}
enum Content {
    Menu(Vec<Item>),
    /// Verlauf, und welche verdeckten Einträge der Benutzer gerade sehen will
    Clips(Vec<Shown>, Vec<u32>),
    Calendar(Page),
    /// Hinter dem Zeichen neben der Uhr
    Control(Control),
    /// „Ausführen“
    Run(Run),
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Spot {
    Row(usize),
    /// Auge an einem verdeckten Eintrag
    Eye(usize),
    Forget(usize),
    /// Alles löschen, ist der Verlauf aus, zu den Einstellungen
    All,
    /// Zeile im offenen Untermenü
    Sub(usize),
    /// Im Kalender zurück oder weiter, zu heute, eine Ansicht höher und in einen Monat oder ein Jahr hinein
    Turn(bool),
    Today,
    Title,
    Cell(usize),
    /// Auf den Mitteilungen
    News(news::Part),
    /// Im Kontrollzentrum
    Control(control::Part),
    Run(run::Part),
}
pub struct Popup {
    pub area: Rect,
    content: Content,
    chosen: Option<Spot>,
    /// Erste sichtbare Zeile
    first: usize,
    /// Hier ging die Taste hinunter. Erst das Loslassen an derselben Stelle zählt.
    pressed: Option<(Option<Spot>, u8)>,
    /// Dieses Fenster war beim Öffnen vorn. Nur dort wird eingefügt.
    target: u32,
    /// Es gehört zur Leiste, solange bleibt sie da.
    at_bar: bool,
    /// Es liegt über dem offenen Startmenü.
    over: bool,
    /// Offenes Untermenü: zu welcher Zeile, und wo
    pub(super) sub: Option<(usize, Rect)>,
    /// Mitteilungen über dem Kalender
    news: Option<View>,
    /// Offenes Menü zu einer davon, es liegt dort, wo sonst ein Untermenü ist
    mute: Option<(u32, Vec<Item>)>,
    /// Von hier aus gilt der Weg der Maus dorthin.
    from: (i32, i32),
}
impl Popup {
    fn count(&self) -> usize {
        match &self.content {
            Content::Menu(items) => items.len(),
            Content::Clips(clips, _) => clips.len(),
            Content::Calendar(_) | Content::Control(_) | Content::Run(_) => 0,
        }
    }
    pub fn run(&self) -> Option<(&Run, Rect)> {
        if let Content::Run(run) = &self.content { Some((run, self.area)) } else { None }
    }
    pub fn run_mut(&mut self) -> Option<&mut Run> {
        if let Content::Run(run) = &mut self.content { Some(run) } else { None }
    }
    fn is_menu(&self) -> bool {
        matches!(self.content, Content::Menu(_))
    }
    /// Das Menü von Starttaste+X, nur dort haben die Zeilen Zeichen.
    pub fn is_manage(&self) -> bool {
        matches!(&self.content, Content::Menu(items) if has_signs(items))
    }
    fn is_clips(&self) -> bool {
        matches!(self.content, Content::Clips(..))
    }
    /// Einträge des offenen Untermenüs
    fn subs(&self) -> &[Item] {
        if let Some((_, items)) = &self.mute {
            return items;
        }
        match (&self.content, self.sub) {
            (Content::Menu(items), Some((at, _))) => &items[at].sub,
            _ => &[],
        }
    }
    fn has_sub(&self, at: usize) -> bool {
        matches!(&self.content, Content::Menu(items) if items.get(at).is_some_and(|item| !item.sub.is_empty()))
    }
    fn covers(&self, x: i32, y: i32) -> bool {
        self.area.contains(x, y) || self.sub.is_some_and(|sub| sub.1.contains(x, y)) || self.news.as_ref().is_some_and(|view| view.area.contains(x, y))
    }
    fn shown(&self) -> core::ops::Range<usize> {
        match self.is_menu() {
            true => 0..self.count(),
            false => self.first..(self.first + ROWS).min(self.count()),
        }
    }
    fn row(&self, at: usize) -> Rect {
        let (left, width) = (self.area.left, self.area.width());
        match &self.content {
            Content::Menu(items) => row(&self.area, items, at),
            Content::Calendar(_) | Content::Control(_) | Content::Run(_) => Rect::default(),
            Content::Clips(..) => Rect::sized(left + PAD, self.area.top + HEAD + (at as i32 - self.first as i32) * (CARD + GAP), width - 2 * PAD, CARD),
        }
    }
    fn forget_place(&self, at: usize) -> Rect {
        let row = self.row(at);
        Rect::sized(row.right - 34, row.top + 6, 28, 24)
    }
    fn eye_place(&self, at: usize) -> Option<Rect> {
        let Content::Clips(clips, _) = &self.content else { return None };
        let row = self.row(at);
        (clips.get(at)?.kind == Kind::Secret).then(|| Rect::sized(row.right - 34, row.bottom - 30, 28, 24))
    }
    fn all_place(&self) -> Rect {
        let width = NORMAL.width(self.all_text(), TITLE_SIZE) + 20;
        Rect::sized(self.area.right - PAD - width, self.area.top + 11, width, 26)
    }
    fn all_text(&self) -> &'static str {
        if self.count() == 0 { "Einstellen" } else { "Alle löschen" }
    }
    fn spot(&self, x: i32, y: i32) -> Option<Spot> {
        if let Some((_, area)) = self.sub.filter(|sub| sub.1.contains(x, y)) {
            let items = self.subs();
            return (0..items.len()).find(|&at| row(&area, items, at).contains(x, y)).map(Spot::Sub);
        }
        if let Some(view) = self.news.as_ref().filter(|view| view.area.contains(x, y)) {
            return view.spot(x, y).map(Spot::News);
        }
        if let Content::Calendar(page) = self.content {
            return calendar::spot(&self.area, page, x, y);
        }
        if let Content::Run(run) = &self.content {
            return run.spot(&self.area, x, y);
        }
        if !self.is_menu() && self.all_place().contains(x, y) {
            return Some(Spot::All);
        }
        let at = self.shown().find(|&at| self.row(at).contains(x, y))?;
        if self.is_menu() {
            return Some(Spot::Row(at));
        }
        if self.forget_place(at).contains(x, y) {
            return Some(Spot::Forget(at));
        }
        Some(if self.eye_place(at).is_some_and(|eye| eye.contains(x, y)) { Spot::Eye(at) } else { Spot::Row(at) })
    }
    /// Die Liste wird mit jedem gelöschten Eintrag kürzer, ihre Unterkante bleibt, wo sie ist.
    fn fit(&mut self) {
        let count = self.count();
        self.first = self.first.min(count.saturating_sub(ROWS));
        let rows = count.min(ROWS) as i32;
        let height = HEAD + if rows == 0 { EMPTY } else { rows * (CARD + GAP) - GAP + PAD };
        self.area.top = self.area.bottom - height;
    }
    /// Rollt so weit, dass diese Zeile zu sehen ist.
    fn reach(&mut self, at: usize) {
        if !self.is_menu() {
            self.first = self.first.clamp((at + 1).saturating_sub(ROWS), at);
        }
    }
}

/// Zwei Zeilen aus einem Text. Eigene Umbrüche zählen, sonst wird an einem Leerzeichen getrennt.
fn two_lines(text: &str, most: i32, width: impl Fn(&str) -> i32) -> (String, String) {
    let mut lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    let (Some(first), next) = (lines.next(), lines.next()) else { return Default::default() };
    if next.is_some() || width(first) <= most {
        return (first.into(), next.unwrap_or("").into());
    }
    let mut end = 0;
    for (at, c) in first.char_indices() {
        if width(&first[..at + c.len_utf8()]) > most {
            break;
        }
        end = at + c.len_utf8();
    }
    // Ein sehr langes Wort wird mitten darin getrennt, sonst bliebe die erste Zeile fast leer.
    let end = first[..end].rfind(' ').filter(|&at| at > end / 2).unwrap_or(end);
    (first[..end].trim_end().into(), first[end..].trim_start().into())
}

/// The menu of a program in the taskbar
fn app_menu_into(desktop: &Desktop, canvas: &mut Canvas, cache: &mut TextCache, area: &Rect, items: &[Item], chosen: Option<usize>) {
    desktop.face_shadow(canvas, area, *area, APP_ROUND, WHOLE);
    let inks = desktop.face_into(canvas, area, APP_ROUND);
    for (at, item) in items.iter().enumerate() {
        let row = row(area, items, at);
        if item.line {
            paint::plate(canvas, &Rect::sized(area.left + 20, row.top - 8, area.width() - 40, 1), 0, inks.hair);
        }
        if chosen == Some(at) {
            paint::plate(canvas, &row, 12, inks.hover);
        }
        let place = Rect::sized(row.left + 10, row.top + (row.height() - APP_ICON) / 2, APP_ICON, APP_ICON);
        let font = match &item.icon {
            Some((path, bold)) => {
                desktop.app_into(canvas, cache, path, None, [place.left, place.top, place.right, place.bottom].map(|edge| edge * 256));
                if *bold { &BOLD } else { &NORMAL }
            }
            None => {
                let strokes = if item.mark == Some(true) { sign::CHECK } else { item.sign };
                sign(canvas, strokes, place.left + 2, place.top + 2, APP_ICON - 4, inks.second);
                &NORMAL
            }
        };
        let (left, right) = (row.left + APP_TEXT, row.right - 12);
        let key = if item.key.is_empty() { 0 } else { NORMAL.width(&item.key, TITLE_SIZE) + 12 };
        canvas.text_within(cache, font, TEXT_SIZE, left, row.top + (row.height() - font.line(TEXT_SIZE)) / 2, right - key - left, &item.text, inks.ink);
        canvas.text(cache, &NORMAL, TITLE_SIZE, right - key + 12, row.top + (row.height() - NORMAL.line(TITLE_SIZE)) / 2, &item.key, inks.second);
    }
}
fn menu_into(desktop: &Desktop, canvas: &mut Canvas, cache: &mut TextCache, area: &Rect, items: &[Item], chosen: Option<usize>) {
    if is_app(items) {
        return app_menu_into(desktop, canvas, cache, area, items, chosen);
    }
    desktop.face_shadow(canvas, area, *area, ROUND, WHOLE);
    let inks = desktop.face_into(canvas, area, ROUND);
    let signs = has_signs(items);
    let left = area.left + BESIDE + if signs { 29 } else { indent(items) };
    for (at, item) in items.iter().enumerate() {
        let row = row(area, items, at);
        let middle = row.top + (row.height() - NORMAL.line(TITLE_SIZE)) / 2;
        if item.line {
            paint::plate(canvas, &Rect::sized(area.left + 12, row.top - heights(items).1 / 2 - 1, area.width() - 24, 1), 0, inks.hair);
        }
        if chosen == Some(at) {
            paint::plate(canvas, &row, 6, inks.hover);
        }
        if item.mark == Some(true) {
            sign(canvas, sign::CHECK, area.left + BESIDE - 3, row.top + 6, 16, inks.ink);
        }
        if signs {
            sign(canvas, item.sign, area.left + BESIDE, row.top + (row.height() - 18) / 2, 18, inks.ink);
            let (cap, mut letter) = (Rect::sized(row.right - 30, row.top + (row.height() - 21) / 2, 20, 21), [0; 4]);
            let letter = &*item.letter.encode_utf8(&mut letter);
            paint::plate(canvas, &cap, 5, inks.line);
            paint::plate(canvas, &cap.grown(-1), 4, if inks == Inks::MILK { inks.field } else { inks.plate });
            canvas.text(cache, &BOLD, 12, (cap.left + cap.right - BOLD.width(letter, 12)) / 2, cap.top + (cap.height() + 1 - BOLD.line(12)) / 2, letter, inks.second);
            let right = cap.left - if item.sub.is_empty() { 8 } else { 28 };
            canvas.text_within(cache, &NORMAL, TITLE_SIZE, left, middle, right - left, &item.text, inks.ink);
            if !item.sub.is_empty() {
                sign(canvas, sign::FORWARD, cap.left - 25, row.top + (row.height() - 16) / 2, 16, inks.second);
            }
            continue;
        }
        let key = if item.sub.is_empty() { NORMAL.width(&item.key, TITLE_SIZE) } else { ARROW };
        canvas.text_within(cache, &NORMAL, TITLE_SIZE, left, middle, area.right - BESIDE - key - left, &item.text, inks.ink);
        canvas.text(cache, &NORMAL, TITLE_SIZE, area.right - BESIDE - key, middle, &item.key, inks.second);
        if !item.sub.is_empty() {
            sign(canvas, sign::FORWARD, area.right - BESIDE - 13, row.top + 6, 16, inks.second);
        }
    }
}

impl Desktop {
    pub fn damage_popup(&mut self) {
        let areas = self.popup.as_ref().map(|popup| [Some(popup.area), popup.sub.map(|sub| sub.1), popup.news.as_ref().map(|view| view.area).filter(|area| !area.is_empty())]);
        areas.into_iter().flatten().flatten().for_each(|area| self.damage(area.grown(SHADOW)));
        self.renew_motion(motion::CALENDAR);
        self.renew_motion(motion::NEWS);
        self.renew_motion(motion::CONTROL);
    }
    /// Solange Kalender oder Kontrollzentrum offen sind, ist die Uhr oder das Zeichen hinterlegt, egal wo die Maus steht.
    fn damage_marked_clock(&mut self) {
        if self.has_calendar() || self.control().is_some() {
            self.damage_clocks();
        }
    }
    fn show_popup(&mut self, popup: Popup) {
        if !popup.over {
            self.close_start();
        }
        self.damage_popup();
        self.damage_marked_clock();
        self.leave_calendar();
        self.popup = Some(popup);
        self.damage_label();
        self.damage_popup();
        self.damage_marked_clock();
        if self.has_calendar() {
            self.begin_motion(motion::CALENDAR, true);
            self.begin_motion(motion::NEWS, true);
        }
        if self.control().is_some() {
            self.begin_motion(motion::CONTROL, true);
        }
        self.look();
    }
    fn leave_calendar(&mut self) {
        if self.has_calendar() {
            if self.view().is_some_and(|view| !view.area.is_empty()) {
                self.see_news();
            }
            self.begin_motion(motion::CALENDAR, false);
            self.begin_motion(motion::NEWS, false);
        }
        if self.control().is_some() {
            self.begin_motion(motion::CONTROL, false);
        }
    }
    pub fn close_popup(&mut self) {
        self.damage_popup();
        self.damage_marked_clock();
        self.leave_calendar();
        if self.popup.take().is_some() {
            self.damage_label();
            self.look();
        }
    }
    pub fn hit_popup(&self, x: i32, y: i32) -> Option<Hit> {
        let popup = self.popup.as_ref()?;
        popup.covers(x, y).then(|| Hit::Popup(match popup.content {
            Content::Control(control) => self.control_spot(&popup.area, control, x, y),
            _ => popup.spot(x, y),
        }))
    }
    pub fn point(&mut self, spot: Option<Spot>) {
        if let Some(Spot::Control(part)) = spot {
            self.see_tray(Some(part));
        }
        if let Some(popup) = self.popup.as_mut().filter(|popup| popup.chosen != spot) {
            popup.chosen = spot;
            self.damage_popup();
        }
    }
    /// Der Zeiger hat sich bewegt.
    pub fn move_popup(&mut self) {
        let Hit::Popup(spot) = self.under else { return };
        let at = self.pointer;
        let Some(popup) = &mut self.popup else { return };
        // Solange das Menü zu einer Mitteilung offen ist, geht es nur darum.
        if popup.mute.is_some() {
            return self.point(spot.filter(|spot| matches!(spot, Spot::Sub(_))));
        }
        if popup.news.as_mut().is_some_and(|view| core::mem::take(&mut view.keys)) {
            self.damage_popup();
            return self.point(spot);
        }
        if let Content::Control(control) = &mut popup.content {
            if core::mem::take(&mut control.keys) {
                self.damage_popup();
            }
            // Beim Schieben bleibt es bei diesem Regler, auch wenn der Zeiger abrutscht.
            if !self.is_sliding() {
                self.point(spot);
            }
            return;
        }
        let (Some((open, area)), Some(Spot::Row(row))) = (popup.sub, spot) else {
            popup.from = at;
            // Zwischen zwei Zeilen bleibt ein Untermenü, wie es ist.
            if popup.sub.is_none() || spot.is_some() {
                self.point(spot);
            }
            if let Some(Spot::Row(row)) = spot {
                self.open_sub(row);
            }
            return;
        };
        // Wer schräg zum Untermenü fährt, streift dabei andere Zeilen und meint sie nicht.
        let still = (at.0 - popup.from.0).abs().max((at.1 - popup.from.1).abs()) < SURE;
        if row != open && still {
            return;
        }
        let aims = area.is_toward(popup.from, at);
        popup.from = at;
        if row != open && !aims {
            self.close_sub();
            self.open_sub(row);
        }
        if row == open || !aims {
            self.point(spot);
        }
    }
    /// Klappt das Untermenü dieser Zeile auf, wenn sie eines hat.
    fn open_sub(&mut self, at: usize) {
        let Some(screen) = self.popup.as_ref().map(|popup| self.area_on(self.screen_of(&popup.area))) else { return };
        let Some(popup) = self.popup.as_mut().filter(|popup| popup.sub.is_none() && popup.has_sub(at)) else { return };
        let Content::Menu(items) = &popup.content else { return };
        let ((width, height), row) = (size(&items[at].sub), popup.row(at));
        let right = popup.area.right - 3;
        let left = if right + width > screen.right - AWAY { popup.area.left + 3 - width } else { right };
        // Bei der Verwaltung hört es mit dem Menü auf, sonst läge es auf der Leiste.
        let bottom = if popup.is_manage() { popup.area.bottom } else { screen.bottom - AWAY };
        let top = (row.top - EDGE).min(bottom - height).max(screen.top + AWAY);
        popup.sub = Some((at, Rect::sized(left.max(screen.left + AWAY), top, width, height)));
        self.damage_popup();
    }
    fn close_sub(&mut self) {
        self.damage_popup();
        let mute = self.popup.as_mut().and_then(|popup| popup.mute.take());
        if let Some((at, _)) = self.popup.as_mut().and_then(|popup| popup.sub.take()) {
            self.point(Some(mute.map_or(Spot::Row(at), |mute| Spot::News(news::Part::Card(mute.0)))));
            self.look();
        }
    }
    pub fn scroll_popup(&mut self, by: i32) {
        if self.has_calendar() {
            self.close_sub();
            if self.view().is_some_and(|view| view.area.contains(self.pointer.0, self.pointer.1)) {
                self.scroll_news(by);
                return self.move_popup();
            }
            return self.turn_calendar(|page| page.turned(by > 0));
        }
        if self.control().is_some() {
            return self.scroll_loud(by);
        }
        let Some(popup) = self.popup.as_mut().filter(|popup| popup.is_clips()) else { return };
        let most = popup.count().saturating_sub(ROWS);
        popup.first = popup.first.saturating_add_signed(by as isize).min(most);
        self.damage_popup();
        self.look();
        self.move_popup();
    }
    pub fn press_popup(&mut self, button: u8) {
        if let (Some(popup), Hit::Popup(spot)) = (&mut self.popup, self.under) {
            // Ein Klick neben das Menü einer Mitteilung schließt erst einmal nur dieses.
            let beside = popup.mute.is_some() && !matches!(spot, Some(Spot::Sub(_)));
            popup.pressed = Some((spot.filter(|_| !beside), button));
            if beside {
                self.close_sub();
            }
            if let (Some(Spot::Control(control::Part::Loud(at))), 1) = (spot, button) {
                return self.press_loud(at);
            }
            if let (Some(Spot::Control(part)), 1) = (spot, button) {
                self.press_voice(part);
                self.press_tile(part);
            }
            if (spot, button) == (Some(Spot::Run(run::Part::Field)), 1) {
                self.press_run();
            }
        }
    }
    /// Eine Maustaste ging hoch. `true`, wenn sie dem Aufgeklappten galt.
    pub fn release_popup(&mut self) -> bool {
        let dragged = self.drop_voice() | self.drop_tile();
        self.release_loud();
        let Some(pressed) = self.popup.as_mut().and_then(|popup| popup.pressed.take()) else { return false };
        match pressed {
            _ if dragged => {}
            (Some(spot), button) if self.under == Hit::Popup(Some(spot)) => match (spot, button) {
                (Spot::News(news::Part::Card(id) | news::Part::Close(id)), 2) => self.open_mute(id, false),
                // Ein Rechtsklick schaltet im Kontrollzentrum nichts um.
                (Spot::Control(part), 2) => self.control_menu(part),
                (Spot::News(_) | Spot::Run(_) | Spot::Control(_), 2 | 4) => {}
                _ => self.use_popup(spot),
            },
            _ => {}
        }
        // Unter dem Zeiger liegt jetzt vielleicht etwas anderes.
        if self.has_calendar() || self.control().is_some() {
            self.move_popup();
        }
        true
    }

    /// Was sich mit einem Programm im Hintergrund machen lässt, hinter den drei Punkten auf der Karte
    pub fn tray_choices(&mut self) {
        let (Some((path, on)), Some(place)) = (self.tray_choice(), self.control_place(control::Part::TrayMore)) else { return };
        let mut items = vec![Item { mark: Some(on), ..Item::new("In der Leiste zeigen", Do::Tray(path.clone(), !on)) }];
        if path.to_ascii_lowercase().ends_with(".exe") {
            items.push(Item::new(format!("„{}“ öffnen", self.start.name_of(&path)), Do::Open(path)));
        }
        items.push(Item { line: true, ..Item::new("Im Systemmonitor zeigen", Do::Open(start::MONITOR.into())) });
        self.open_menu(items, (place.right, place.top), None, false);
    }
    fn control_menu(&mut self, part: control::Part) {
        if let control::Part::Tray(key) = part {
            return self.tray_menu(key);
        }
        if let Some((text, address)) = self.control_help(part) {
            self.open_menu(vec![Item::new(text, Do::Open(address.into()))], self.pointer, None, false);
        }
    }
    /// Menü an einer Stelle: nach unten rechts, und wo dafür kein Platz ist, zur anderen Seite. Über der Leiste steht es darüber.
    fn open_menu(&mut self, items: Vec<Item>, (x, y): (i32, i32), middle: Option<i32>, over: bool) {
        let (width, height) = size(&items);
        let room = self.work_on(self.screen_at((x, y)).unwrap_or(0));
        let area = match middle {
            Some(middle) => self.beside_bar(middle, (width, height), AWAY),
            None => {
                let left = if x + width > room.right - AWAY && x - width >= room.left + AWAY { x - width } else { x };
                let top = if y + height > room.bottom - AWAY { y - height } else { y };
                Rect::sized(left.min(room.right - AWAY - width).max(room.left + AWAY), top.max(room.top + AWAY), width, height)
            }
        };
        self.show_popup(Popup { area, content: Content::Menu(items), chosen: None, first: 0, pressed: None, target: 0, at_bar: middle.is_some(), over, sub: None, news: None, mute: None, from: self.pointer });
    }
    /// Rechtsklick auf Schreibtisch oder Leiste. `under` ist, was dort war, als die Taste hinunterging.
    pub fn context_menu(&mut self, under: Hit) {
        if let Hit::Menu(at) = under {
            return at.into_iter().for_each(|at| self.program_menu(at, self.pointer, false));
        }
        if let Hit::Tray(key @ 1..) = under {
            return self.tray_menu(key);
        }
        if under == Hit::Start {
            return self.show_manage(false);
        }
        if !matches!(under, Hit::Nothing) {
            self.close_start();
            self.come_here();
        }
        let item = |text: &str, what| Item::new(text, what);
        let open = |text: &str, address: &str| item(text, Do::Open(address.into()));
        let (look, here) = (self.dock.look, self.along(self.pointer));
        // Eine Möglichkeit von mehreren, und ein Schalter
        let one = |text: &str, group: u32, value: u32| Item { mark: Some(look.0 & group == value), ..item(text, Do::Bar(look.0 & !group | value)) };
        let switch = |text: &str, on: bool, flag: u32| Item { mark: Some(on), ..item(text, Do::Bar(look.0 ^ flag)) };
        let (items, middle) = match under {
            Hit::Taskbar(id) => {
                let Some(window) = self.find(id) else { return };
                let path = dock::path_of(window);
                let mut items = Vec::new();
                // Im Dock teilen sich alle Fenster eines Programms ein Symbol.
                let group = if self.has_dock() { self.group_of(id) } else { Vec::new() };
                for other in group.iter().filter(|_| group.len() > 1).take(10).filter_map(|&other| self.find(other)) {
                    let title = notice::plain(&other.title);
                    let title = notice::shorten(if title.is_empty() { "Fenster" } else { &title }, 380, |text| NORMAL.width(text, TEXT_SIZE));
                    items.push(Item { icon: Some((path.clone(), false)), ..item(&title, Do::Front(other.id)) });
                }
                // The program itself stands for a new window.
                items.push(self.program_row(&path, !items.is_empty()));
                items.push(Item { key: shortcuts::text(Act::Pin), mark: Some(window.pinned), ..item("Immer vorn", Do::Stay(id)) });
                items.push(self.pin_row(&path));
                let all: Vec<u32> = if !group.is_empty() { group } else { self.windows.iter()
                    .filter(|w| w.process() == window.process() && w.has(VISIBLE) && w.has(CAPTION) && w.parent == 0 && !w.away).map(|w| w.id).collect() };
                let text = if all.len() > 1 { "Alle Fenster schließen" } else { "Fenster schließen" };
                items.push(Item { sign: grafik::clocks::CROSS, ..item(text, Do::CloseAll(all)) });
                let place = self.slots().1.into_iter().find(|found| found.0 == id).map(|found| self.along(((found.1.left + found.1.right) / 2, (found.1.top + found.1.bottom) / 2)));
                (items, place.or(Some(here)))
            }
            Hit::Dock(_) if self.slot_program(under).is_some() => {
                let Some((path, _)) = self.slot_program(under) else { return };
                (vec![self.program_row(&path, false), self.pin_row(&path)], self.slot_middle(under).or(Some(here)))
            }
            Hit::Dock(i) => (vec![item("Öffnen", Do::Dock(i)), Item { line: true, ..open("Taskleiste einstellen", "ms-settings:taskbar") }], Some(here)),
            Hit::Clock => (vec![switch("Sekunden", look.has(BAR_SECONDS), BAR_SECONDS), switch("Datum", !look.has(BAR_NO_DATE), BAR_NO_DATE),
                Item { line: true, ..item("Uhrzeit kopieren", Do::CopyTime) }, open("Datum und Uhrzeit einstellen", "ms-settings:dateandtime")], Some(here)),
            Hit::Bar => {
                let back = !self.put_away.is_empty() && !self.windows.iter().any(Window::is_in_the_way);
                let text = if back { "Fenster wieder zeigen" } else { "Alle Fenster ausblenden" };
                let names = if look.is_upright() { ["Start oben", "Alles mittig", "Alles oben"] } else { ["Start links", "Alles mittig", "Alles links"] };
                let orders = names.into_iter().zip([BAR_APART, BAR_MIDDLE, BAR_FIRST]).map(|(text, order)| one(text, BAR_ORDER, order)).collect();
                let sides = [("Unten", BAR_BOTTOM), ("Oben", BAR_TOP), ("Links", BAR_LEFT), ("Rechts", BAR_RIGHT)].map(|(text, side)| one(text, BAR_SIDE, side));
                let mut items = vec![Item { sub: orders, ..item("Anordnung", Do::More) }, Item { sub: sides.into(), ..item("Lage am Bildschirm", Do::More) },
                    Item { key: shortcuts::text(Act::HideAll), line: true, ..item(text, Do::HideAll) }, Item { line: true, ..open("Systemmonitor", start::MONITOR) }, open("Taskleiste einstellen", "ms-settings:taskbar")];
                // Im Dock steht immer alles in der Mitte.
                items.drain(..usize::from(self.has_dock()));
                (items, Some(here))
            }
            Hit::Nothing => (vec![open("Hintergrundbild ändern", "ms-settings:personalization-background"), open("Aussehen einstellen", "ms-settings:display"),
                item("Konsole öffnen", Do::Console)], None),
            _ => return,
        };
        self.open_menu(items, self.pointer, middle, false);
    }
    /// The name of a program, which opens it, and whether it is pinned to the taskbar
    fn program_row(&self, path: &str, line: bool) -> Item {
        let what = if path.is_empty() { Do::Console } else { Do::Open(path.into()) };
        Item { line, icon: Some((path.into(), true)), ..Item::new(notice::shorten(&self.start.name_of(path), 380, |text| BOLD.width(text, TEXT_SIZE)), what) }
    }
    fn pin_row(&self, path: &str) -> Item {
        let on = self.is_pinned(path);
        Item { sign: if on { sign::NAIL_OFF } else { sign::NAIL }, ..Item::new(if on { "Von der Leiste lösen" } else { "An die Leiste anheften" }, Do::PinBar(path.into(), !on)) }
    }
    /// Rechtsklick auf ein Programm im Startmenü, das offen bleibt. `by_key`: Die erste Zeile ist gleich gewählt.
    pub fn program_menu(&mut self, at: usize, place: (i32, i32), by_key: bool) {
        let Some((path, pinned, group)) = self.program_at(at) else { return };
        let item = |text: &str, what| Item::new(text, what);
        let groups = groups::ALL.into_iter().map(|other| Item { mark: Some(other == group), ..item(other.name(), Do::Sort(path.clone(), other)) }).collect();
        let package = crate::packages::package_of(&path).map(String::from);
        let in_bar = self.is_pinned(&path);
        let mut items = vec![item(if pinned { "Von Start lösen" } else { "An Start anheften" }, Do::Pin(path.clone(), !pinned)),
            item(if in_bar { "Von der Leiste lösen" } else { "An die Leiste anheften" }, Do::PinBar(path.clone(), !in_bar)), Item { sub: groups, ..item("In andere Kategorie verschieben", Do::More) },
            Item { line: true, ..item("Als Administrator öffnen", Do::Admin(path)) }];
        items.extend(package.map(|package| item("Entfernen …", Do::Remove(package))));
        self.select(at);
        self.open_menu(items, place, None, true);
        if by_key {
            self.point(Some(Spot::Row(0)));
        }
    }
    /// Über dem Knopf im Startmenü. `chosen`: „Ausschalten“ ist gleich gewählt.
    pub fn open_power(&mut self, button: Rect, chosen: bool) {
        let item = |text: &str, wish| Item::new(text, Do::Wish(wish));
        let items = vec![item("Ausschalten", 1), item("Neustart", 0), Item { line: true, ..item("Abmelden", 2) }];
        let ((width, height), menu) = (size(&items), self.list_area());
        let area = Rect::sized(menu.right - AWAY - width, (button.top - 6 - height).max(menu.top + AWAY), width, height);
        self.show_popup(Popup { area, content: Content::Menu(items), chosen: chosen.then_some(Spot::Row(0)), first: 0, pressed: None, target: 0, at_bar: false, over: true, sub: None, news: None, mute: None, from: self.pointer });
    }
    /// Starttaste+X
    pub fn toggle_manage(&mut self) {
        if self.popup.as_ref().is_some_and(Popup::is_manage) {
            return self.close_popup();
        }
        self.show_manage(true);
    }
    /// Alles für die Verwaltung, über dem Startknopf. `by_key`: Die erste Zeile ist gleich gewählt.
    fn show_manage(&mut self, by_key: bool) {
        self.close_start();
        self.come_here();
        let item = |sign, text: &str, letter, what| Item { sign, letter, ..Item::new(text, what) };
        let open = |sign, text: &str, letter, path: &str| item(sign, text, letter, Do::Open(path.into()));
        let first = |item| Item { line: true, ..item };
        let ends = vec![item(sign::LOCK, "Sperren", 'S', Do::Lock), item(sign::SIGN_OUT, "Abmelden", 'A', Do::Wish(2)), item(sign::RESTART, "Neustart", 'N', Do::Wish(0)),
            item(sign::POWER, "Ausschalten", 'U', Do::Wish(1))];
        let items = vec![item(sign::LENS, "Suchen", 'S', Do::Search), item(sign::PLAY, "Ausführen", 'A', Do::Run), open(sign::DIRECTORY, "Dateien", 'D', start::FILES),
            open(sign::SLIDERS, "Einstellungen", 'E', start::SETTINGS), first(item(sign::CONSOLE, "Konsole", 'K', Do::Console)),
            item(sign::SHIELD, "Konsole als Administrator", 'O', Do::Admin(String::new())), first(open(sign::PULSE, "Systemmonitor", 'M', start::MONITOR)),
            open(sign::CHIP, "Geräte", 'G', r"C:\Windows\System32\devmgmt.msc"), open(sign::LIST, "Ereignisse", 'R', r"C:\Windows\System32\eventvwr.msc"),
            open(sign::DRIVE, "Speicherplatz", 'P', r"C:\Programme\Speicherplatz.exe"), open(sign::NET, "Netzwerk", 'N', "ms-settings:network"),
            first(item(sign::SCREEN, "Schreibtisch zeigen", 'T', Do::HideAll)), Item { sub: ends, ..item(sign::POWER, "Ausschalten oder abmelden", 'U', Do::More) }];
        let middle = self.along(self.ring_middle(self.dock.here));
        self.open_menu(items, self.pointer, Some(middle), false);
        if by_key {
            self.point(Some(Spot::Row(0)));
        }
    }
    /// Mitte einer Zeile im offenen Menü oder in seinem Untermenü
    #[cfg(feature = "selftest")]
    pub fn popup_place(&self, spot: Spot) -> (i32, i32) {
        let popup = self.popup.as_ref().unwrap();
        let area = match spot {
            Spot::Sub(at) => row(&popup.sub.unwrap().1, popup.subs(), at),
            Spot::Row(at) => popup.row(at),
            _ => popup.area,
        };
        ((area.left + area.right) / 2, (area.top + area.bottom) / 2)
    }
    pub fn popup_over_start(&self) -> bool {
        self.popup.as_ref().is_some_and(|popup| popup.over)
    }
    /// Neben dem Plus der Konsole. `below` ist der Knopf dafür.
    pub fn tab_menu(&mut self, below: Rect) {
        let item = |text: &str, key: &str, admin, typed| Item { key: key.into(), ..Item::new(text, Do::Tab(admin, typed)) };
        let items = vec![item("Eingabeaufforderung", &shortcuts::text(Act::NewTab), false, ""), item("Als Administrator …", "", true, ""), item("SSH-Verbindung …", "", false, "ssh "),
            Item { line: true, what: Do::Open("ms-settings:console".into()), ..item("Schrift und Farben", "", false, "") }];
        let ((width, height), room) = (size(&items), self.work_on(self.screen_of(&below)));
        let area = Rect::sized(below.left.min(room.right - AWAY - width).max(room.left + AWAY), (below.bottom + 4).min(room.bottom - AWAY - height).max(room.top + AWAY), width, height);
        self.show_popup(Popup { area, content: Content::Menu(items), chosen: None, first: 0, pressed: None, target: 0, at_bar: false, over: false, sub: None, news: None, mute: None, from: self.pointer });
    }
    /// Windows+V
    pub fn toggle_clips(&mut self) {
        if self.popup.as_ref().is_some_and(Popup::is_clips) {
            return self.close_popup();
        }
        let work = self.work_on(self.find(self.active).filter(|w| w.is_in_the_way()).map_or(0, |w| self.screen_of(&w.frame)));
        // Über dem Fenster, in das es gleich eingefügt wird, sonst unten rechts
        let (middle, bottom) = self.find(self.active).filter(|w| w.is_in_the_way())
            .map_or((work.right, work.bottom), |w| ((w.frame.left + w.frame.right) / 2, w.frame.bottom - 24));
        let left = (middle - WIDTH / 2).min(work.right - BAR_BESIDE - WIDTH).max(work.left + AWAY);
        let clips = clipboard::past();
        let chosen = (!clips.is_empty()).then_some(Spot::Row(0));
        let mut popup = Popup { area: Rect::sized(left, 0, WIDTH, 0), content: Content::Clips(clips, Vec::new()), chosen, first: 0, pressed: None,
            target: self.active, at_bar: false, over: false, sub: None, news: None, mute: None, from: self.pointer };
        popup.area.bottom = bottom;
        popup.fit();
        let height = popup.area.height();
        popup.area.bottom = bottom.max(work.top + AWAY + height).min(work.bottom);
        popup.fit();
        self.show_popup(popup);
    }

    /// Die Mitteilungen, solange sie offen sind
    pub fn view(&self) -> Option<&View> {
        self.popup.as_ref()?.news.as_ref()
    }
    pub fn view_mut(&mut self) -> Option<&mut View> {
        self.popup.as_mut()?.news.as_mut()
    }
    pub fn chosen_news(&self) -> Option<news::Part> {
        if let Some(Spot::News(part)) = self.popup.as_ref()?.chosen { Some(part) } else { None }
    }
    /// Zu dieser Mitteilung ist gerade das Menü offen.
    pub fn muting(&self) -> Option<u32> {
        self.popup.as_ref()?.mute.as_ref().map(|mute| mute.0)
    }
    /// Ordnet Kalender und Mitteilungen neu an, wenn sich darin etwas geändert hat.
    pub fn fit_center(&mut self) {
        let Some(Popup { content: Content::Calendar(page), area, news, .. }) = &mut self.popup else { return };
        let (Some(mut view), high, old) = (news.take(), page.height(), *area) else { return };
        let before = view.area;
        let area = self.fit_view(&mut view, high);
        if (area, view.area) != (old, before) {
            self.end_center();
        }
        if let Some(popup) = &mut self.popup {
            (popup.area, popup.news) = (area, Some(view));
        }
        // Die Mitteilung zum Menü ist vielleicht weg oder woanders.
        let place = self.popup.as_ref().and_then(|popup| popup.mute.as_ref()).map(|(id, items)| self.mute_place(*id, size(items)));
        match place {
            Some(Some(place)) => if let Some(popup) = &mut self.popup {
                popup.sub = Some((0, place));
            },
            Some(None) => if let Some(popup) = &mut self.popup {
                (popup.sub, popup.mute, popup.chosen) = (None, None, None);
            },
            None => {}
        }
    }
    /// Menü zu einer Mitteilung: ihr Programm stumm stellen
    pub fn open_mute(&mut self, id: u32, by_key: bool) {
        let Some((path, name, muted)) = self.source_of(id) else { return };
        let item = |text: String, what| Item::new(text, what);
        let name = notice::shorten(&name, 200, |text| NORMAL.width(text, TITLE_SIZE));
        let mut items = vec![item("Eine Stunde stumm".into(), Do::Mute(path.clone(), news::HOUR)), item("Immer stumm".into(), Do::Mute(path.clone(), news::ALWAYS)),
            item(format!("Einstellungen für {name}"), Do::Open("ms-settings:notifications".into()))];
        if muted {
            items.insert(0, item("Wieder melden".into(), Do::Mute(path, 0)));
        }
        let Some(place) = self.mute_place(id, size(&items)) else { return };
        if let Some(popup) = &mut self.popup {
            (popup.sub, popup.mute) = (Some((0, place)), Some((id, items)));
        }
        self.damage_popup();
        self.point(by_key.then_some(Spot::Sub(0)));
        self.look();
    }
    /// Win+N: dasselbe wie ein Druck auf die Uhr, nur steht die Auswahl gleich auf der neuesten Mitteilung.
    pub fn toggle_news(&mut self) {
        self.toggle_calendar();
        let first = self.view_mut().and_then(|view| {
            view.keys = true;
            view.first()
        });
        if first.is_some() {
            self.choose_news(first);
        }
    }
    /// Druck auf die Uhr
    pub fn toggle_calendar(&mut self) {
        if self.has_calendar() {
            return self.close_popup();
        }
        self.close_start();
        self.come_here();
        // Am Ende der Leiste, dort steht die Uhr.
        let (page, mut view) = (Page::short(), View::new());
        let area = self.fit_view(&mut view, page.height());
        if !view.area.is_empty() {
            self.drop_noted();
        }
        self.show_popup(Popup { area, content: Content::Calendar(page), chosen: None, first: 0, pressed: None, target: 0, at_bar: true, over: false, sub: None, news: Some(view), mute: None, from: self.pointer });
    }
    pub fn control(&self) -> Option<Control> {
        if let Content::Control(control) = self.popup.as_ref()?.content { Some(control) } else { None }
    }
    pub fn chosen_control(&self) -> Option<control::Part> {
        if let Some(Spot::Control(part)) = self.popup.as_ref()?.chosen { Some(part) } else { None }
    }
    pub fn show_control(&mut self, area: Rect, control: Control, chosen: Option<Spot>) {
        self.show_popup(Popup { area, content: Content::Control(control), chosen, first: 0, pressed: None, target: 0, at_bar: true, over: false, sub: None, news: None, mute: None, from: self.pointer });
    }
    pub fn open_run(&mut self, area: Rect, run: Run) {
        self.show_popup(Popup { area, content: Content::Run(run), chosen: None, first: 0, pressed: None, target: 0, at_bar: true, over: false, sub: None, news: None, mute: None, from: self.pointer });
    }
    pub fn set_control(&mut self, place: Rect, control: Control, spot: Option<Spot>) {
        if let Some(Popup { area, content: Content::Control(own), chosen, .. }) = &mut self.popup {
            (*area, *own, *chosen) = (place, control, spot);
        }
    }
    /// Ab jetzt geht es mit den Tasten weiter.
    pub fn keep_keys(&mut self) {
        if let Some(Popup { content: Content::Control(control), .. }) = &mut self.popup {
            control.keys = true;
        }
    }
    pub fn has_calendar(&self) -> bool {
        self.popup.as_ref().is_some_and(|popup| matches!(popup.content, Content::Calendar(_)))
    }
    /// Kalender oder Menü der Leiste, sein Untermenü und die Mitteilungen
    pub fn areas_at_bar(&self) -> [Rect; 3] {
        self.popup.as_ref().filter(|popup| popup.at_bar).map_or([Rect::default(); 3], |popup| [popup.area, popup.sub.map_or(Rect::default(), |sub| sub.1),
            popup.news.as_ref().map_or(Rect::default(), |view| view.area)])
    }
    pub fn popup_at_bar(&self) -> bool {
        self.popup.as_ref().is_some_and(|popup| popup.at_bar)
    }
    pub fn damage_calendar_time(&mut self) {
        // In den zwei Wochen steht keine Uhrzeit.
        if let Some(area) = self.popup.as_ref().filter(|popup| matches!(popup.content, Content::Calendar(page) if !page.is_short())).map(|popup| calendar::time_area(&popup.area)) {
            self.damage(area);
            self.renew_motion(motion::CALENDAR);
        }
    }
    /// Zeigt im Kalender etwas anderes.
    fn turn_calendar(&mut self, turned: impl FnOnce(Page) -> Page) {
        self.damage_popup();
        if let Some(Popup { content: Content::Calendar(page), .. }) = &mut self.popup {
            *page = turned(*page);
        }
        self.fit_center();
        self.damage_popup();
        self.look();
    }

    pub(super) fn use_popup(&mut self, spot: Spot) {
        let Some(popup) = &mut self.popup else { return };
        match spot {
            Spot::Turn(on) => return self.turn_calendar(|page| page.turned(on)),
            Spot::Today => return self.turn_calendar(|_| Page::now()),
            Spot::Title => return self.turn_calendar(Page::risen),
            Spot::Cell(at) => return self.turn_calendar(|page| page.opened(at)),
            Spot::News(part) => return self.use_news(part),
            Spot::Control(part) => return self.use_control(part),
            Spot::Run(part) => return self.use_run(part),
            Spot::Row(at) if popup.has_sub(at) => {
                self.open_sub(at);
                return self.point(Some(Spot::Sub(0)));
            }
            _ => {}
        }
        if let (Some((_, items)), Spot::Sub(at)) = (&popup.mute, spot) {
            let what = items.get(at).map(|item| item.what.clone());
            self.close_sub();
            match what {
                Some(Do::Mute(path, long)) => self.mute_for(&path, long),
                Some(Do::Open(path)) => {
                    self.close_popup();
                    start::choose_path(path);
                }
                _ => {}
            }
            return;
        }
        let sub = popup.sub.map(|sub| sub.0);
        match (&mut popup.content, spot) {
            (Content::Menu(items), Spot::Row(at) | Spot::Sub(at)) => {
                let chosen = match (spot, sub) {
                    (Spot::Sub(_), Some(row)) => items[row].sub.get(at),
                    _ => items.get(at),
                };
                let Some(what) = chosen.map(|item| item.what.clone()) else { return };
                self.close_popup();
                match what {
                    Do::Open(path) => start::choose_path(path),
                    Do::Console => self.show_console(),
                    Do::Tab(admin, typed) => self.new_tab(admin, typed),
                    Do::HideAll => self.toggle_windows(),
                    Do::CopyTime => clipboard::set_text(&bar::time_text(SystemTime::now().local(), false, self.dock.look.has(BAR_TWELVE))),
                    Do::Front(id) => self.restore(id),
                    Do::Stay(id) => self.turn_pin(id),
                    Do::CloseAll(all) => all.into_iter().for_each(|id| self.close(id)),
                    Do::Bar(look) => {
                        self.set_bar(Look(look));
                        start::remember();
                    }
                    Do::Dock(i) => self.press_dock(i),
                    Do::PinBar(path, on) => self.pin_bar(&path, on),
                    Do::More | Do::Mute(..) => {}
                    Do::Tray(path, on) => self.pin_tray(&path, on),
                    Do::Pin(path, on) => self.change_memory(|memory| memory.pin(&path, on)),
                    Do::Sort(path, group) => self.change_memory(|memory| memory.sort(&path, group)),
                    Do::Admin(path) => {
                        self.close_start();
                        if path.is_empty() {
                            self.show_console();
                            self.new_tab(true, "");
                        } else {
                            start::choose_admin(path);
                        }
                    }
                    Do::Remove(package) => {
                        self.close_start();
                        start::choose_remove(package);
                    }
                    Do::Wish(at) => {
                        self.close_start();
                        start::wish(at);
                    }
                    Do::Lock => self.lock(true),
                    Do::Search => self.toggle_spot(),
                    Do::Run => self.toggle_run(),
                }
            }
            (Content::Clips(clips, _), Spot::Row(at)) => {
                let Some(id) = clips.get(at).map(|clip| clip.id) else { return };
                // Kam inzwischen ein anderes Programm nach vorn, geht es das nichts an.
                let same = popup.target == self.active;
                self.close_popup();
                if clipboard::take(id) && same {
                    self.paste();
                }
            }
            (Content::Clips(clips, open), Spot::Eye(at)) => {
                let Some(id) = clips.get(at).map(|clip| clip.id) else { return };
                match open.iter().position(|&other| other == id) {
                    Some(at) => drop(open.remove(at)),
                    None => open.push(id),
                }
                self.damage_popup();
            }
            (Content::Clips(clips, _), Spot::Forget(at)) => {
                if at >= clips.len() {
                    return;
                }
                self.damage_popup();
                let Some(popup) = &mut self.popup else { return };
                let Content::Clips(clips, _) = &mut popup.content else { return };
                clipboard::forget(clips.remove(at).id);
                let left = clips.len();
                popup.chosen = left.checked_sub(1).map(|last| Spot::Row(at.min(last)));
                popup.fit();
                self.damage_popup();
                self.look();
            }
            (Content::Clips(clips, _), Spot::All) => {
                if clips.is_empty() {
                    self.close_popup();
                    return start::choose_path("ms-settings:clipboard".into());
                }
                clipboard::forget_all();
                self.close_popup();
            }
            _ => {}
        }
    }
    /// Fügt ein, als hätte der Benutzer Strg+V gedrückt.
    fn paste(&mut self) {
        // Die Windows-Taste kann noch unten sein, dann hieße es wieder Windows+V.
        let windows_key = self.windows_key.take();
        let mut keyboard = Keyboard::default();
        keyboard.control = true;
        let control = Key { code: 0x11, scan: 0x1d, extended: false, down: true, c: None, dead: None };
        let letter = Key { code: 0x56, scan: 0x2f, extended: false, down: true, c: Some('\u{16}'), dead: None };
        for key in [control, letter, Key { down: false, c: None, ..letter }, Key { down: false, ..control }] {
            let (word, bit) = (usize::from(key.code) / 64, 1u64 << (key.code % 64));
            self.held[word] &= !bit;
            if key.down {
                self.keys[word] &= !bit;
            }
            self.key(key, &keyboard);
        }
        self.windows_key = windows_key;
    }
    /// Windows+D: alle Fenster weg, und beim zweiten Mal wieder da. Kam inzwischen eines dazu, geht es von vorn los.
    pub fn toggle_windows(&mut self) {
        let shown: Vec<u32> = self.windows.iter().filter(|w| w.is_in_the_way()).map(|w| w.id).collect();
        let away = core::mem::take(&mut self.put_away);
        if shown.is_empty() {
            for id in away {
                if self.find(id).is_some_and(|w| w.has(VISIBLE) && w.has(MINIMIZED)) && self.set_style(id, MINIMIZED, 0).is_ok() {
                    self.activate(id);
                }
            }
            return;
        }
        // Von hinten nach vorn, sonst bekäme jedes dahinter noch kurz die Tastatur.
        shown.iter().for_each(|&id| self.hide(id, 0, MINIMIZED));
        self.left = None;
        self.put_away = shown;
    }

    /// Solange es offen ist, gehören ihm die Tasten.
    pub fn popup_key(&mut self, key: &Key, keyboard: &Keyboard) {
        let Some(popup) = &self.popup else { return };
        let on_menu = popup.mute.is_some();
        // Mit der Maus geöffnet ist darin noch nichts gewählt.
        if on_menu && !matches!(popup.chosen, Some(Spot::Sub(_))) {
            return match key.code {
                0x1b | 0x25 => self.close_sub(),
                0x28 | 0x26 | 0x24 | 0x23 => self.point(Some(Spot::Sub(if matches!(key.code, 0x28 | 0x24) { 0 } else { popup.subs().len() - 1 }))),
                _ => {}
            };
        }
        if let (Some(Spot::News(part)), false) = (popup.chosen, on_menu) {
            let mut used = false;
            self.swallow(key, |desktop| used = desktop.news_key(part, key.code, keyboard.shift != [false; 2]));
            // Alles andere gälte dem Kalender, nur zu und zum nächsten Knopf geht es von hier genauso.
            if used || !matches!(key.code, 0x1b | 0x09) {
                return;
            }
        }
        if self.has_run() {
            return self.swallow(key, |desktop| desktop.run_key(key, keyboard));
        }
        if self.control().is_some() {
            return self.swallow(key, |desktop| if !desktop.control_key(key.code, keyboard.shift != [false; 2]) {
                desktop.close_popup();
            });
        }
        let Some(popup) = &self.popup else { return };
        if let (Content::Calendar(page), false) = (&popup.content, on_menu) {
            let page = *page;
            return match (key.code, page.pressed(key.code, keyboard.control), popup.chosen) {
                (0x1b, ..) => self.swallow(key, Self::close_popup),
                (0x09, _, chosen) => {
                    let more = popup.news.as_ref().map_or(Vec::new(), View::stops);
                    self.turn_calendar(Page::by_keys);
                    if let Some(view) = self.view_mut() {
                        view.keys = true;
                    }
                    self.choose_news(calendar::next(page, chosen, keyboard.shift != [false; 2], &more));
                }
                // Mit Tab oder der Maus gewählt
                (0x0d | 0x20, _, Some(spot)) => self.use_popup(spot),
                (_, Some(page), _) => {
                    self.turn_calendar(|_| page);
                    self.point(None);
                }
                _ => {}
            };
        }
        // In der Verwaltung reicht der Buchstabe, der neben der Zeile steht.
        if let (Content::Menu(items), b'A'..=b'Z', false) = (&popup.content, key.code, keyboard.control) {
            let inside = matches!(popup.chosen, Some(Spot::Sub(_)));
            let shown = if inside { popup.subs() } else { items };
            if let Some(at) = shown.iter().position(|item| item.letter == char::from(key.code)) {
                return self.swallow(key, |desktop| desktop.use_popup(if inside { Spot::Sub(at) } else { Spot::Row(at) }));
            }
        }
        // Im Untermenü geht es genauso, nur kürzer.
        if let Some(Spot::Sub(at)) = popup.chosen {
            let count = popup.subs().len().max(1);
            let next = match key.code {
                0x1b | 0x25 => return self.close_sub(),
                0x0d | 0x20 => return self.swallow(key, |desktop| desktop.use_popup(Spot::Sub(at))),
                0x28 => (at + 1) % count,
                0x26 => (at + count - 1) % count,
                0x24 => 0,
                0x23 => count - 1,
                _ => return,
            };
            return self.point(Some(Spot::Sub(next)));
        }
        let count = popup.count();
        let at = match popup.chosen {
            Some(Spot::Row(at) | Spot::Eye(at) | Spot::Forget(at)) => Some(at),
            _ => None,
        };
        let next = match key.code {
            0x1b => return self.swallow(key, Self::close_popup),
            0x0d | 0x20 | 0x27 if matches!(popup.chosen, Some(Spot::Row(at)) if popup.has_sub(at)) => return self.use_popup(Spot::Row(at.unwrap_or(0))),
            0x0d | 0x20 => {
                let Some(spot) = popup.chosen else { return };
                return self.swallow(key, |desktop| desktop.use_popup(spot));
            }
            0x2e if !popup.is_menu() => {
                let Some(at) = at else { return };
                return self.use_popup(Spot::Forget(at));
            }
            _ if count == 0 => return,
            0x28 => at.map_or(0, |at| (at + 1) % count),
            0x26 => at.map_or(count - 1, |at| (at + count - 1) % count),
            0x24 => 0,
            0x23 => count - 1,
            // Nach rechts zum Auge, falls es eines gibt
            0x27 | 0x25 if !popup.is_menu() => {
                let Some(at) = at else { return };
                let eye = key.code == 0x27 && popup.eye_place(at).is_some();
                return self.point(Some(if eye { Spot::Eye(at) } else { Spot::Row(at) }));
            }
            _ => return,
        };
        self.close_sub();
        self.damage_popup();
        if let Some(popup) = &mut self.popup {
            popup.reach(next);
        }
        self.look();
        self.point(Some(Spot::Row(next)));
    }
    /// Danach ist es zu. Weder das Wiederholen noch das Loslassen der Taste geht das Programm dahinter etwas an.
    fn swallow(&mut self, key: &Key, work: impl FnOnce(&mut Self)) {
        work(self);
        if self.popup.is_none() {
            self.held[usize::from(key.code) / 64] |= 1 << (key.code % 64);
            self.keys[usize::from(key.code) / 64] &= !(1 << (key.code % 64));
        }
    }

    pub fn calendar_content(&self, canvas: &mut Canvas, cache: &mut TextCache, inks: Inks) {
        if let Some(Popup { area, content: Content::Calendar(month), chosen, .. }) = &self.popup {
            calendar::calendar_into(self, canvas, cache, area, *month, *chosen, inks);
        }
    }
    pub fn popup_into(&self, canvas: &mut Canvas, cache: &mut TextCache) {
        self.news_into(canvas, cache);
        if self.is_moving(motion::CALENDAR) || self.is_moving(motion::CONTROL) {
            return;
        }
        let Some(popup) = &self.popup else { return };
        let seen = |area: &Rect| !area.meet(&canvas.visible().grown(SHADOW)).is_empty();
        let sub = popup.sub.filter(|sub| seen(&sub.1));
        if !seen(&popup.area) && sub.is_none() {
            return;
        }
        if !popup.is_menu() {
            self.face_shadow(canvas, &popup.area, popup.area, WINDOW_RADIUS, WHOLE);
        }
        let middle = |area: &Rect, size: i32| area.top + (area.height() - NORMAL.line(size)) / 2;
        match &popup.content {
            Content::Menu(items) => {
                let chosen = match popup.chosen {
                    Some(Spot::Row(at)) => Some(at),
                    // Die Zeile bleibt hervorgehoben, solange ihr Untermenü offen ist.
                    _ => popup.sub.map(|sub| sub.0),
                };
                menu_into(self, canvas, cache, &popup.area, items, chosen);
                if let Some((at, area)) = sub {
                    menu_into(self, canvas, cache, &area, &items[at].sub, if let Some(Spot::Sub(at)) = popup.chosen { Some(at) } else { None });
                }
            }
            Content::Calendar(_) => {
                let inks = self.face_into(canvas, &popup.area, WINDOW_RADIUS);
                self.calendar_content(canvas, cache, inks);
                if let Some((_, area)) = sub {
                    menu_into(self, canvas, cache, &area, popup.subs(), if let Some(Spot::Sub(at)) = popup.chosen { Some(at) } else { None });
                }
            }
            Content::Control(_) => {
                let inks = self.face_into(canvas, &popup.area, WINDOW_RADIUS);
                self.control_content(canvas, cache, inks);
            }
            Content::Run(_) => {
                let inks = self.face_into(canvas, &popup.area, WINDOW_RADIUS);
                self.run_content(canvas, cache, inks, if let Some(Spot::Run(part)) = popup.chosen { Some(part) } else { None });
            }
            Content::Clips(clips, open) => {
                canvas.field(&popup.area, WINDOW_RADIUS, tone(BORDER), tone(SURFACE));
                canvas.text(cache, &BOLD, 16, popup.area.left + PAD + 6, popup.area.top + (HEAD - BOLD.line(16)) / 2, "Zwischenablage", tone(INK));
                let all = popup.all_place();
                if popup.chosen == Some(Spot::All) {
                    canvas.rounded(&all, 6, tone(ELEVATED));
                }
                canvas.text(cache, &NORMAL, TITLE_SIZE, all.left + 10, middle(&all, TITLE_SIZE), popup.all_text(), tone(MUTED));
                if clips.is_empty() {
                    let (on, lasts) = clipboard::options();
                    let lines = match (on, lasts) {
                        (false, _) => ("Der Verlauf ist aus.", "Einschalten kannst du ihn unter „Einstellen“.".into()),
                        (_, 0) => ("Hier ist noch nichts.", "Was du kopierst, steht hier bis zum Abmelden.".into()),
                        (_, 60) => ("Hier ist noch nichts.", "Was du kopierst, steht hier eine Minute lang.".into()),
                        (_, 3600) => ("Hier ist noch nichts.", "Was du kopierst, steht hier eine Stunde lang.".into()),
                        (_, lasts) => ("Hier ist noch nichts.", format!("Was du kopierst, steht hier {} Minuten lang.", lasts / 60)),
                    };
                    canvas.text(cache, &NORMAL, TEXT_SIZE, popup.area.left + PAD + 6, popup.area.top + HEAD + 14, lines.0, tone(INK));
                    canvas.text(cache, &NORMAL, TITLE_SIZE, popup.area.left + PAD + 6, popup.area.top + HEAD + 38, &lines.1, tone(MUTED));
                }
                for at in popup.shown() {
                    self.clip_into(canvas, cache, popup, at, &clips[at], open.contains(&clips[at].id));
                }
                if clips.len() > ROWS {
                    let (count, track) = (clips.len() as i32, ROWS as i32 * (CARD + GAP) - GAP);
                    let top = popup.area.top + HEAD + popup.first as i32 * track / count;
                    canvas.pill(&Rect::sized(popup.area.right - 6, top, 3, ROWS as i32 * track / count), tone(FAINT));
                }
            }
        }
    }
    fn clip_into(&self, canvas: &mut Canvas, cache: &mut TextCache, popup: &Popup, at: usize, clip: &Shown, open: bool) {
        let row = popup.row(at);
        let chosen = matches!(popup.chosen, Some(Spot::Row(i) | Spot::Eye(i) | Spot::Forget(i)) if i == at);
        canvas.field(&row, CONTROL_RADIUS, if chosen { grafik::accent(self.tint) } else { tone(BORDER) }, if chosen { tone(ELEVATED) } else { tone(SURFACE) });
        let mut left = row.left + 12;
        let (wide, pixels) = &*clip.small;
        if *wide > 0 {
            let high = pixels.len() as i32 / wide;
            let place = Rect::sized(left + (clipboard::SMALL.0 - wide) / 2, row.top + (CARD - high) / 2, *wide, high);
            let scale = canvas.scale();
            let real = scale.rect(&place);
            canvas.real().rows(&real, |y, first, line| {
                let from = ((y - real.top) * high / real.height()).min(high - 1) * wide;
                for (x, pixel) in (first..).zip(line) {
                    *pixel = pixels[(from + ((x - real.left) * wide / real.width()).min(wide - 1)) as usize];
                }
            });
            left += clipboard::SMALL.0 + 12;
        }
        let most = row.right - 44 - left;
        let width = |text: &str| NORMAL.width(text, TITLE_SIZE);
        let (first, second) = match clip.kind {
            Kind::Secret if !open => ("••••••••••••".into(), "Sieht nach einem Geheimnis aus".into()),
            Kind::Picture => ("Bild".into(), clip.text.clone()),
            Kind::Other => ("Anderer Inhalt".into(), "Passt nur in bestimmte Programme".into()),
            Kind::Files => {
                let mut names = clip.text.lines();
                (names.next().unwrap_or("").into(), names.next().map_or("Datei oder Ordner".into(), |_| clip.text.lines().skip(1).collect::<Vec<_>>().join(", ")))
            }
            _ => two_lines(&clip.text, most, width),
        };
        let quiet = clip.kind != Kind::Text && !(clip.kind == Kind::Secret && open);
        let line = NORMAL.line(TITLE_SIZE);
        let top = if second.is_empty() { row.top + (CARD - line) / 2 } else { row.top + (CARD - 2 * line - 2) / 2 };
        canvas.text_within(cache, &NORMAL, TITLE_SIZE, left, top, most, &first, tone(INK));
        canvas.text_within(cache, &NORMAL, TITLE_SIZE, left, top + line + 2, most, &second, if quiet { tone(MUTED) } else { tone(INK) });
        let mut button = |area: Rect, spot: Spot, eye: bool| {
            let lit = popup.chosen == Some(spot);
            if lit {
                canvas.rounded(&area, 6, tone(BORDER));
            }
            let color = if lit || eye && open { tone(INK) } else { tone(MUTED) };
            if eye { sign(canvas, sign::EYE, area.left + 5, area.top + 3, 18, color) } else { paint::cross(canvas, &area, 8, color) }
        };
        if chosen {
            button(popup.forget_place(at), Spot::Forget(at), false);
        }
        if let Some(area) = popup.eye_place(at) {
            button(area, Spot::Eye(at), true);
        }
    }
}

#[cfg(feature = "selftest")]
pub fn test() {
    use crate::println;
    use calendar::View;
    let width = |text: &str| 10 * text.chars().count() as i32;
    let two = |text: &str| two_lines(text, 100, width);
    assert!(two("kurz") == ("kurz".into(), "".into()) && two("\n eins \n\n zwei\ndrei") == ("eins".into(), "zwei".into()) && two("") == Default::default());
    assert!(two("eins zwei drei") == ("eins zwei".into(), "drei".into()) && two("äääääääääääää") == ("ääääääääää".into(), "äää".into()));

    let press = |d: &mut Desktop, code: u8| for down in [true, false] {
        d.key(Key { code, scan: 1, extended: false, down, c: None, dead: None }, &Keyboard::default());
    };
    let with_windows = |d: &mut Desktop, code: u8| {
        for (code, down) in [(0x5b, true), (code, true), (code, false), (0x5b, false)] {
            d.key(Key { code, scan: 1, extended: false, down, c: None, dead: None }, &Keyboard::default());
        }
    };
    let go = |d: &mut Desktop, (x, y): (i32, i32), buttons: u8| {
        d.mouse(mouse::Event { motion: Motion::By(x - d.pointer.0, y - d.pointer.1), buttons, wheel: 0 });
    };
    let click = |d: &mut Desktop, place: (i32, i32), button: u8| [0, button, 0].into_iter().for_each(|buttons| go(d, place, buttons));
    let middle = |area: Rect| ((area.left + area.right) / 2, (area.top + area.bottom) / 2);
    let shown = |d: &Desktop| match d.popup.as_ref().unwrap().content { Content::Calendar(page) => page, _ => panic!() };
    let spot = |d: &Desktop, spot: Spot| {
        let popup = d.popup.as_ref().unwrap();
        middle(match spot {
            Spot::Row(at) => popup.row(at),
            Spot::Eye(at) => popup.eye_place(at).unwrap(),
            Spot::Forget(at) => popup.forget_place(at),
            Spot::All => popup.all_place(),
            Spot::Sub(at) => row(&popup.sub.unwrap().1, popup.subs(), at),
            Spot::Turn(on) => calendar::arrows(&popup.area, shown(d))[usize::from(on)],
            Spot::Today => calendar::today(&popup.area),
            Spot::Title => calendar::title(&popup.area, shown(d)),
            Spot::Cell(at) => calendar::cell(&popup.area, at),
            Spot::News(_) | Spot::Control(_) | Spot::Run(_) => popup.area,
        })
    };
    let is_menu = |d: &Desktop| d.popup.as_ref().is_some_and(Popup::is_menu);
    clipboard::clear();
    (0..9).for_each(|i| clipboard::set_text(&format!("Eintrag {i}")));
    clipboard::set_text("Passwort: hunter2");
    input::front().take_typed();
    with(|d| {
        let place = d.pointer;
        // Die Konsole ist vorn und bekommt genau ein Strg+V, sonst nichts.
        d.show_console();
        with_windows(d, b'V');
        assert!(d.popup.as_ref().is_some_and(|popup| popup.count() == 10 && popup.chosen == Some(Spot::Row(0))) && !d.start.open);
        d.paint();
        let eye = spot(d, Spot::Eye(0));
        click(d, eye, 1);
        assert!(matches!(&d.popup.as_ref().unwrap().content, Content::Clips(_, open) if open.len() == 1));
        d.paint();
        (0..8).for_each(|_| press(d, 0x28));
        assert!(d.popup.as_ref().unwrap().first == 3);
        d.paint();
        press(d, 0x2e); // Eintrag 1
        assert!(d.popup.as_ref().unwrap().count() == 9 && d.popup.as_ref().unwrap().chosen == Some(Spot::Row(8)));
        press(d, 0x0d);
        assert!(d.popup.is_none() && d.windows_key.is_none(), "Bleibt offen");
        assert!(d.keys[1] >> (0x56 - 64) & 1 == 0 && d.keys[0] >> 0x11 & 1 == 0, "Tasten hängen");
        go(d, place, 0);
    }).unwrap();
    assert!(clipboard::first_line(99) == "Eintrag 0");
    assert!(input::front().take_typed().into_iter().eq(['\u{16}']), "Fügt nicht genau einmal ein");
    with(|d| {
        // Daneben klicken schließt, Alles löschen räumt auf.
        with_windows(d, b'V');
        with_windows(d, b'V');
        assert!(d.popup.is_none());
        with_windows(d, b'V');
        let all = spot(d, Spot::All);
        click(d, all, 1);
        assert!(d.popup.is_none());
        with_windows(d, b'V');
        assert!(d.popup.as_ref().unwrap().count() == 0);
        d.paint();
        press(d, 0x0d);
        press(d, 0x2e);
        press(d, 0x28);
        press(d, 0x1b);
        assert!(d.popup.is_none());
        // Alle Fenster weg, und wieder da
        let before: Vec<u32> = d.windows.iter().filter(|w| w.is_shown()).map(|w| w.id).collect();
        let active = d.active;
        with_windows(d, b'D');
        assert!(d.windows.iter().all(|w| !w.is_shown()) && d.active == 0 && !before.is_empty());
        // Rechtsklick auf den leeren Schreibtisch, in jeder Ecke ganz zu sehen
        let work = d.work_area();
        for at in [(5, 5), (work.right - 5, 5), (work.right - 5, work.bottom - 12), (5, work.bottom - 12)] {
            click(d, at, 2);
            let area = d.popup.as_ref().unwrap().area;
            assert!(is_menu(d) && area.meet(&work) == area, "{at:?}: {area:?}");
            d.paint();
            click(d, (work.right / 2, 300), 1);
            assert!(d.popup.is_none());
        }
        // Leiste, Uhr und Programm
        let bar = d.bar();
        let y = bar.top + 20;
        for (at, count) in [((bar.right - 20, y), 4), ((bar.right - bar::CLOCK - 90, y), 5), (middle(d.slots().1[0].1), 4)] {
            click(d, at, 2);
            assert!(is_menu(d) && d.popup.as_ref().unwrap().count() == count && d.popup.as_ref().unwrap().area.bottom <= bar.top, "{at:?}");
            d.paint();
            press(d, 0x26);
            press(d, 0x1b);
            assert!(d.popup.is_none());
        }
        // Untermenü mit der Maus: schräg dorthin bleibt es offen, woandershin wechselt es.
        let free = (bar.right - bar::CLOCK - 90, y);
        click(d, free, 2);
        let first = spot(d, Spot::Row(0));
        go(d, first, 0);
        assert!(matches!(d.popup.as_ref().unwrap().sub, Some((0, _))));
        d.paint();
        let sides = spot(d, Spot::Row(1));
        go(d, (sides.0, sides.1), 0);
        let popup = d.popup.as_ref().unwrap();
        let (open, area) = popup.sub.unwrap();
        assert!(open == 1 && popup.subs().len() == 4 && popup.subs()[0].mark == Some(true) && area.meet(&d.bounds) == area, "{open} {area:?}");
        let near = (if area.left > sides.0 { area.left - 12 } else { area.right + 12 }, sides.1 + 14);
        go(d, near, 0);
        assert!(matches!(d.popup.as_ref().unwrap().sub, Some((1, _))), "Klappt auf dem Weg zu");
        let left = spot(d, Spot::Sub(2));
        click(d, left, 1);
        assert!(d.popup.is_none() && d.dock.look == Look(BAR_LEFT) && start::remembers());
        // Dasselbe mit den Tasten, zurück nach unten
        let at = (d.bar().left + 20, d.bounds.bottom / 2 + 200);
        click(d, at, 2);
        for code in [0x28, 0x28, 0x27, 0x26, 0x25, 0x27, 0x24] {
            press(d, code);
        }
        assert!(d.popup.as_ref().unwrap().chosen == Some(Spot::Sub(0)));
        d.paint();
        press(d, 0x0d);
        assert!(d.popup.is_none() && d.dock.look == Look::default() && start::remembers());
        // Klick auf die Uhr öffnet den Kalender, noch einer schließt ihn.
        let clock = (bar.right - 20, y);
        click(d, clock, 1);
        assert!(d.has_calendar() && d.animate_clock().is_some());
        // Zuerst sind es nur zwei Wochen, blättern geht schon dort. Die Überschrift klappt den ganzen Monat auf.
        let week = shown(d);
        assert!(week.is_short() && d.popup.as_ref().unwrap().area.height() == week.height());
        for (at, wanted) in [(Spot::Turn(true), week.turned(true)), (Spot::Turn(false), week), (Spot::Title, week.risen())] {
            let place = spot(d, at);
            click(d, place, 1);
            assert!(shown(d) == wanted, "{at:?}");
            d.paint();
        }
        let area = d.popup.as_ref().unwrap().area;
        assert!(!shown(d).is_short() && area.height() == calendar::SIZE.1 && area.bottom == bar.top - calendar::AWAY);
        let (now, next) = (shown(d), spot(d, Spot::Turn(true)));
        d.paint();
        click(d, next, 1);
        assert!(shown(d) == now.turned(true));
        // Hinauf zu Monaten und Jahren, wieder hinunter, und von überall zu heute
        for (at, view) in [(Spot::Title, View::Months), (Spot::Title, View::Years), (Spot::Cell(2), View::Months), (Spot::Title, View::Years), (Spot::Today, View::Days),
            (Spot::Title, View::Months), (Spot::Turn(false), View::Months), (Spot::Cell(1), View::Days), (Spot::Today, View::Days)] {
            let place = spot(d, at);
            click(d, place, 1);
            assert!(shown(d).view == view, "{at:?}");
            d.paint();
        }
        assert!(shown(d) == now);
        // Tasten bewegen den Ring, Tab geht zu den Knöpfen.
        for (code, view) in [(0x22, View::Days), (0x09, View::Days), (0x0d, View::Months), (0x25, View::Months), (0x0d, View::Days), (0x09, View::Days), (0x09, View::Days), (0x20, View::Days)] {
            press(d, code);
            assert!(d.has_calendar() && shown(d).view == view, "{code:#x}");
            d.paint();
        }
        assert!(shown(d) == now);
        d.scroll_popup(1);
        assert!(shown(d) == now.turned(true));
        press(d, 0x1b);
        assert!(!d.has_calendar());
        // Was der Benutzer am Kalender einstellt, gilt gleich.
        for look in [BAR_NO_WEEKS, BAR_NO_BESIDE, 7 << 10, BAR_NO_WEEKS | BAR_NO_BESIDE | 3 << 10, 0] {
            d.set_bar(Look(look));
            d.toggle_calendar();
            d.paint();
            assert!(d.has_calendar() && d.dock.look == Look(look));
            d.close_popup();
        }
        click(d, clock, 1);
        click(d, clock, 1);
        assert!(!d.has_calendar());
        // Auch wenn die Maus woanders steht, muss die Uhr ihre Markierung bekommen und wieder verlieren.
        d.to(d.bounds.right / 2, 40);
        for open in [true, false] {
            d.paint();
            d.toggle_calendar();
            let clock = d.clock_area();
            assert!(d.has_calendar() == open && d.dirty.iter().any(|area| area.meet(&clock) == clock), "Uhr bleibt stehen: {open}");
        }
        click(d, clock, 2);
        (0..3).for_each(|_| press(d, 0x28));
        press(d, 0x0d);
        with_windows(d, b'D');
        let after: Vec<u32> = d.windows.iter().filter(|w| w.is_shown()).map(|w| w.id).collect();
        assert!(before == after && d.active == active && d.put_away.is_empty(), "{before:?} {after:?}");
        // M verkleinert nur, D holt alle zurück.
        for _ in 0..2 {
            with_windows(d, b'M');
            assert!(!d.windows.iter().any(Window::is_in_the_way) && !d.put_away.is_empty());
        }
        with_windows(d, b'D');
        assert!(d.active == active && d.put_away.is_empty());
        // Eine Ziffer holt das Fenster an dieser Stelle der Leiste und legt es beim zweiten Mal weg.
        if let Some(&(id, _)) = d.slots().1.first() {
            d.minimize(id);
            with_windows(d, b'1');
            assert!(d.active == id && d.find(id).unwrap().is_shown());
            with_windows(d, b'1');
            assert!(d.find(id).unwrap().has(MINIMIZED));
            d.restore(id);
            d.activate(active);
        }
        while start::next_chosen().is_some() {}
        with_windows(d, b'I');
        assert!(start::next_chosen().is_some_and(|path| path == start::SETTINGS) && !d.start.open);
        with_windows(d, b'S');
        assert!(d.start.open);
        press(d, 0x1b);
        assert!(!d.start.open);
        // Startmenü und Sperrbild räumen es weg.
        with_windows(d, b'V');
        press(d, 0x5b);
        assert!(d.popup.is_none() && d.start.open);
        with_windows(d, b'V');
        assert!(d.popup.is_some() && !d.start.open);
        with_windows(d, b'L');
        assert!(d.popup.is_none() && d.lock.is_some());
        d.lock = None;
        d.held = [0; 4];
        d.damage(d.bounds);
        go(d, place(d), 0);
    }).unwrap();
    assert!(clipboard::first_line(99).len() == 5, "Uhrzeit nicht kopiert");
    clipboard::clear();
    input::front().take_typed();
    println!("Test Aufklappmenüs: OK");
}
#[cfg(feature = "selftest")]
fn place(d: &Desktop) -> (i32, i32) {
    (d.bounds.right / 2, d.bounds.bottom / 2)
}
