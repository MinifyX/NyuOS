// SPDX-License-Identifier: GPL-2.0-or-later
//! Mitteilungen: alles, was sich gemeldet hat, je Benutzer eine Liste, und die Fläche dafür über dem Kalender.
//!
//! Wer sich meldet und wie er heißt, bestimmt immer das System, vom Programm kommen nur Überschrift und Text. „Nicht stören“ und
//! Stummschalten halten nur auf, was sonst unten rechts aufspringt. Fragen des Systems kommen nicht von hier und gehen immer durch.
//! Gelesen und geschrieben wird die Liste in `shell::memory`, denn solange `DESKTOP` gesperrt ist, fasst niemand Dateien an.
use super::{bar::time_text, calendar, notice, paint::{cross, field, plate, TITLE_SIZE}, popup::Spot, *};
use crate::{process::Process, scheduler::Mutex, services};
use alloc::{collections::BTreeMap, format};
use core::sync::atomic::{AtomicBool, Ordering::Relaxed};
use grafik::{motion::placed, pane::Inks, sign::{self, sign}, Canvas, Color, Font, BOLD, NORMAL};
use nt::option::{BAR_BOTTOM, BAR_TOP, BAR_TWELVE};

pub const WIDTH: i32 = calendar::SIZE.0;
/// Rand der Fläche, Höhe über der ersten Karte, Abstand der Karten
const PAD: i32 = 12;
const HEAD: i32 = 54;
const GAP: i32 = 6;
/// Knöpfe im Kopf
const BUTTON: i32 = 34;
const ROUND: i32 = 16;
/// Karte: Rand oben und unten, Symbol, linker Rand der Schrift, Zeile
const INNER: i32 = 10;
const ICON: i32 = 34;
const TEXT_LEFT: i32 = 57;
const LINE: i32 = 19;
/// Tage: die erste Zeile und jede weitere, und ohne Mitteilungen
const DAY: (i32, i32) = (26, 34);
const EMPTY: i32 = 68;
/// Niedriger zeigt sie nichts Brauchbares mehr.
const LEAST: i32 = HEAD + EMPTY + PAD;
const SMALL: i32 = 12;
/// So viele Zeilen Text hat eine Karte höchstens.
const MOST_LINES: usize = 3;

/// So viele bleiben je Benutzer stehen, und so viele davon höchstens von einem Programm.
const MOST: usize = 100;
const MOST_OWN: usize = 20;
const MOST_MUTED: usize = 64;
/// Zeichen, wie bei `NOTIFYICONDATAW`
const TITLE_LONG: usize = 63;
const TEXT_LONG: usize = 255;
/// Wer sich in dieser Zeit öfter meldet, springt nicht mehr auf. In der Liste steht es trotzdem.
const HURRY: (u64, usize) = (10 * TICKS, 5);
/// Eine Sekunde in Einheiten von `SystemTime`
const TICKS: u64 = 10_000_000;
const DAY_TICKS: u64 = 86_400 * TICKS;
pub const HOUR: u64 = 3600 * TICKS;
pub const ALWAYS: u64 = u64::MAX;
/// Bis dahin gilt „Nicht stören“.
const MORNING: u64 = 7 * HOUR;

/// Wem ein Klick darauf gemeldet wird, siehe `NOTIFYICONDATAW`
#[derive(Clone, Copy, PartialEq)]
pub struct Answer {
    window: u32,
    process: u32,
    message: u32,
    id: u32,
    /// Aufbau der Nachricht wie ab `NOTIFYICON_VERSION_4`
    modern: bool,
}
impl Answer {
    /// Dasselbe Symbol desselben Fensters
    pub fn is_same(&self, other: &Answer) -> bool {
        (self.window, self.process, self.id) == (other.window, other.process, other.id)
    }
}
/// Was dort steht, `NIN_BALLOON…`
#[derive(Clone, Copy, PartialEq)]
pub enum Event {
    Shown = 0x402,
    Hidden = 0x403,
    Late = 0x404,
    Clicked = 0x405,
}
#[derive(Clone)]
pub struct Entry {
    id: u32,
    /// Programm, von dem es kommt. Meldungen des Systems stehen unter dem Systemmonitor.
    path: String,
    title: String,
    text: String,
    /// `SystemTime`
    time: u64,
    new: bool,
    answer: Option<Answer>,
    /// Ein Klick zeigt, was auf diesem Laufwerk weg kann. Gilt bis zum Neustart.
    cleans: Option<u8>,
    /// Ein Klick öffnet „Tastatur erkennen“. Gilt bis zum Neustart.
    detects: bool,
}
/// Alles von einem Benutzer, das Neueste vorn
pub struct News {
    entries: Vec<Entry>,
    next: u32,
    /// Programm, und bis wann es stumm ist
    muted: Vec<(String, u64)>,
    /// Bis dahin springt nichts auf, 0 = es springt auf
    quiet: u64,
    /// Steht schon darin, was gespeichert war?
    loaded: bool,
    changed: bool,
    /// Wer sich zuletzt wann gemeldet hat
    recent: Vec<(String, u64)>,
}
static NOTHING: News = News::new();
fn same(one: &str, other: &str) -> bool {
    one.eq_ignore_ascii_case(other)
}
/// Text in einer Zeile ohne Zeichen, die etwas vortäuschen könnten, und nicht zu lang
pub(super) fn clean(text: &str, most: usize) -> String {
    let line: String = text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(most).collect();
    notice::plain(line.trim_end())
}
/// Beim Fokus läuft eine Runde, und solange stört nichts. Wer es vorher ausschaltet, hat bis zur nächsten Runde wieder alles.
static FOCUS: AtomicBool = AtomicBool::new(false);
impl News {
    const fn new() -> Self {
        News { entries: Vec::new(), next: 1, muted: Vec::new(), quiet: 0, loaded: false, changed: false, recent: Vec::new() }
    }
    fn add(&mut self, path: &str, title: &str, text: &str, time: u64, new: bool, answer: Option<Answer>) -> u32 {
        let (title, text) = (clean(title, TITLE_LONG), clean(text, TEXT_LONG));
        // Dasselbe noch einmal rückt nur nach vorn.
        self.entries.retain(|own| !(same(&own.path, path) && own.title == title && own.text == text));
        let id = self.next;
        self.next = self.next.checked_add(1).unwrap_or(1);
        let at = self.entries.iter().position(|own| own.time <= time).unwrap_or(self.entries.len());
        self.entries.insert(at, Entry { id, path: path.into(), title, text, time, new, answer, cleans: None, detects: false });
        let mut own = 0;
        self.entries.retain(|entry| {
            own += usize::from(same(&entry.path, path));
            !same(&entry.path, path) || own <= MOST_OWN
        });
        self.entries.truncate(MOST);
        id
    }
    /// Hat sich dieses Programm zuletzt zu oft gemeldet? Zählt gleich mit.
    fn is_hasty(&mut self, path: &str, now: u64) -> bool {
        self.recent.retain(|one| one.1 <= now && now - one.1 < HURRY.0);
        self.recent.truncate(MOST);
        self.recent.insert(0, (path.into(), now));
        self.recent.iter().filter(|one| same(&one.0, path)).count() > HURRY.1
    }
    fn is_muted(&self, path: &str, now: u64) -> bool {
        self.muted.iter().any(|own| same(&own.0, path) && own.1 > now)
    }
    fn is_quiet(&self, now: u64) -> bool {
        self.quiet > now || FOCUS.load(Relaxed)
    }
    fn mute(&mut self, path: &str, until: u64) {
        self.muted.retain(|own| !same(&own.0, path));
        if until > 0 {
            self.muted.insert(0, (path.into(), until));
            self.muted.truncate(MOST_MUTED);
        }
    }
    /// So viele hat der Benutzer noch nicht gesehen. Wer nicht gestört werden will, sieht auch keine Zahl.
    fn count(&self, now: u64) -> usize {
        if self.is_quiet(now) { 0 } else { self.entries.iter().filter(|entry| entry.new && !self.is_muted(&entry.path, now)).count() }
    }
    /// So steht es in der Registry: Mitteilungen, stumme Programme und „Nicht stören“. In keinem der Teile kann ein Tabulator vorkommen.
    pub fn lines(&self) -> [Vec<String>; 3] {
        [self.entries.iter().map(|own| format!("{}\t{}\t{}\t{}\t{}", own.time, u32::from(own.new), own.path, own.title, own.text)).collect(),
            self.muted.iter().map(|own| format!("{}\t{}", own.1, own.0)).collect(), if self.quiet == 0 { Vec::new() } else { [format!("{}", self.quiet)].into() }]
    }
    /// Umkehrung davon. Was von Hand verändert ist, gilt nur, soweit es passt.
    pub fn read([entries, muted, quiet]: [Vec<String>; 3], now: u64) -> Self {
        let mut news = News { loaded: true, ..News::new() };
        for line in entries.iter().rev().take(MOST) {
            let parts: Vec<&str> = line.splitn(5, '\t').collect();
            let [time, new, path, title, text] = parts[..] else { continue };
            if let Some(time) = time.parse().ok().filter(|_| !path.is_empty()) {
                // Eine Zeit in der Zukunft bliebe sonst ewig oben.
                news.add(&notice::plain(path), title, text, now.min(time), new == "1", None);
            }
        }
        for line in muted.iter().rev() {
            if let Some((Ok(until), path)) = line.split_once('\t').map(|(until, path)| (until.parse(), path)) {
                if until > now && !path.is_empty() {
                    news.mute(path, until);
                }
            }
        }
        // Länger als bis zum nächsten Morgen kann es hier niemand einstellen.
        news.quiet = quiet.first().and_then(|line| line.parse().ok()).filter(|&until| until > now && until - now <= DAY_TICKS + HOUR).unwrap_or(0);
        news
    }
}

/// Die Listen aller, die seit dem Hochfahren hier waren, und die Symbole der Programme darin
#[derive(Default)]
pub struct Center {
    all: BTreeMap<u32, News>,
    /// `None` = noch nicht geholt oder keines da
    pub icons: BTreeMap<String, Option<Surface>>,
}

/// Symbole, die jemand vom Datenträger holen soll, siehe `dock::next_missing`
static MISSING: Mutex<Vec<String>> = Mutex::new(Vec::new());
pub fn next_missing() -> Option<String> {
    MISSING.lock().pop()
}
/// Von wem noch nicht geladen ist, was er gespeichert hat. `user` sitzt hier, die anderen haben schon etwas bekommen.
pub fn missing(user: u32) -> Vec<u32> {
    with(|desktop| {
        desktop.center.all.entry(user).or_insert_with(News::new);
        desktop.center.all.iter().filter(|(_, news)| !news.loaded).map(|(&user, _)| user).collect()
    }).unwrap_or_default()
}
/// Was sich vor dem Laden schon gemeldet hat, bleibt.
pub fn set(user: u32, lines: [Vec<String>; 3]) {
    let now = SystemTime::now().0;
    let mut loaded = News::read(lines, now);
    with(|desktop| {
        desktop.change_news(user, |news| {
            let changed = news.changed;
            for own in core::mem::take(&mut news.entries).into_iter().rev() {
                loaded.add(&own.path, &own.title, &own.text, own.time, own.new, own.answer);
            }
            *news = News { changed, ..loaded };
        });
    });
}
/// Wessen Liste gespeichert werden soll, und was darin steht
pub fn changed() -> Vec<(u32, [Vec<String>; 3])> {
    with(|desktop| desktop.center.all.iter_mut().filter(|(_, news)| news.loaded && news.changed).map(|(&user, news)| {
        news.changed = false;
        (user, news.lines())
    }).collect()).unwrap_or_default()
}
/// Das Speichern ging schief, beim nächsten Mal klappt es vielleicht.
pub fn save_again(user: u32) {
    with(|desktop| if let Some(news) = desktop.center.all.get_mut(&user) {
        news.changed = true;
    });
}
/// Eine Mitteilung eines Programms, siehe `NyuNotify`
pub struct Order<'a> {
    pub window: u32,
    pub message: u32,
    pub id: u32,
    pub modern: bool,
    /// Nur sofort oder gar nicht
    pub now: bool,
    /// Ohne Klang
    pub silent: bool,
    pub title: &'a str,
    pub text: &'a str,
}
pub fn notify(process: &Process, order: Order) -> Result<(), Status> {
    if order.text.trim().is_empty() {
        return Err(Status::INVALID_PARAMETER);
    }
    with(|desktop| desktop.take_order(process.id, process.program.seat, order)).unwrap_or(Err(Status::NOT_SUPPORTED))
}
impl Desktop {
    fn take_order(&mut self, process: u32, seat: u32, order: Order) -> Result<(), Status> {
        let desktop = self;
        let window = desktop.find(order.window).filter(|window| window.process() == Some(process)).ok_or(Status::INVALID_HANDLE)?;
        let path = dock::path_of(window);
        let hidden = window.owner.as_ref().is_none_or(|owner| desktop.hides(owner));
        let seat = if seat == services::SEAT { desktop.session } else { seat };
        let (now, name) = (SystemTime::now().0, desktop.start.name_of(&path));
        let title = if order.title.trim().is_empty() { &name } else { order.title };
        let answer = Answer { window: order.window, process, message: order.message, id: order.id, modern: order.modern };
        // Hängt dort schon etwas vom System oder sind die Mitteilungen ohnehin offen, kommt es nur in die Liste.
        let hidden = hidden || seat != desktop.session || !desktop.is_open() || desktop.has_calendar() || desktop.asks_or_tells();
        let news = desktop.center.all.entry(seat).or_insert_with(News::new);
        let still = news.is_hasty(&path, now) || news.is_muted(&path, now) || news.is_quiet(now) && !(news.quiet <= now && may_tell(&path)) || hidden;
        if order.now && (still || desktop.notices.len() > 0 || desktop.has_pills()) {
            return Ok(());
        }
        let mut notice = notice::Notice::of_program(0, [clean(title, TITLE_LONG), clean(order.text, TEXT_LONG), notice::plain(&name)], path.clone(), answer);
        // Zuerst, sonst wüsste die Pille nicht mehr, wie viel schon von ihm kam.
        let old = if still { None } else { desktop.take_pill(&notice) };
        desktop.withdraw(&answer, false);
        notice.entry = desktop.change_news(seat, |news| news.add(&path, title, order.text, now, true, Some(answer)));
        if !still {
            desktop.fetch_icon(&path);
            if !order.silent {
                crate::sound::events::play(seat, nt::sounds::number("Notification.Default"));
            }
            if desktop.takes_pill(&notice) { desktop.show_pill(notice, old) } else { desktop.show_notice(notice) }
        }
        Ok(())
    }
}
/// Darf dieses Programm auch in Fokuszeiten melden?
fn may_tell(path: &str) -> bool {
    crate::alarm::look(|clock, _| clock.care.allowed.iter().any(|own| own.path.eq_ignore_ascii_case(path)))
}
/// Das Programm nimmt seine Mitteilung zurück. Mit `forget` steht sie auch nicht mehr in der Liste.
pub fn take_back(process: &Process, window: u32, id: u32, forget: bool) {
    with(|desktop| desktop.withdraw(&Answer { window, process: process.id, message: 0, id, modern: false }, forget));
}
/// Stellt ein Programm stumm, `minutes` 0 hebt es auf, `u32::MAX` heißt für immer. So machen es auch die Einstellungen.
pub fn mute(process: u32, path: &str, minutes: u32) -> Result<(), Status> {
    if path.is_empty() || path.contains(char::is_control) {
        return Err(Status::INVALID_PARAMETER);
    }
    let until = match minutes {
        0 => 0,
        u32::MAX => ALWAYS,
        _ => SystemTime::now().0 + u64::from(minutes) * 60 * TICKS,
    };
    set_by(process, |desktop| desktop.mute_program(path, until))
}
/// Gilt gerade „Nicht stören“?
pub fn is_quiet() -> bool {
    with(|desktop| desktop.has_quiet()).unwrap_or(false)
}
pub fn set_quiet(process: u32, on: bool) -> Result<(), Status> {
    set_by(process, |desktop| desktop.keep_quiet(on))
}
fn set_by(process: u32, work: impl FnOnce(&mut Desktop)) -> Result<(), Status> {
    if !super::may_change(process) {
        return Err(Status::ACCESS_DENIED);
    }
    with(work).ok_or(Status::NOT_SUPPORTED)
}

/// Stelle auf der Fläche. Mitteilungen haben Nummern, so meint ein Klick nie eine andere, die gerade nachgerückt ist.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    Card(u32),
    Close(u32),
    /// „Nicht stören“ an oder aus, und der Knopf auf seiner Karte
    Bell,
    End,
    Clear,
    Back,
}
enum Row {
    Day(String),
    Card {
        id: u32,
        lines: Vec<String>,
        /// Darunter liegen so viele weitere.
        more: usize,
    },
    Quiet,
    Empty,
}
/// Was von der Fläche gerade zu sehen ist
pub struct View {
    pub area: Rect,
    /// Programm, dessen Stapel offen ist
    open: Option<String>,
    scroll: i32,
    /// Oberkante, Höhe, Inhalt
    rows: Vec<(i32, i32, Row)>,
    /// Der Benutzer ist mit Tasten unterwegs.
    pub keys: bool,
    /// Name des offenen Stapels, sonst leer
    name: String,
}
const CLEAR: &str = "Alle löschen";
const END: &str = "Beenden";
const NAME: &str = "Mitteilungen";
fn wide(text: &str) -> i32 {
    NORMAL.width(text, TITLE_SIZE) + 28
}
impl View {
    pub fn new() -> Self {
        View { area: Rect::default(), open: None, scroll: 0, rows: Vec::new(), keys: false, name: String::new() }
    }
    fn has_cards(&self) -> bool {
        self.cards().next().is_some()
    }
    fn cards(&self) -> impl DoubleEndedIterator<Item = u32> + '_ {
        self.rows.iter().filter_map(|row| if let Row::Card { id, .. } = row.2 { Some(id) } else { None })
    }
    fn long(&self) -> i32 {
        self.rows.last().map_or(0, |row| row.0 + row.1)
    }
    fn content(&self) -> Rect {
        Rect { top: self.area.top + HEAD, bottom: self.area.bottom - PAD, ..self.area }
    }
    fn place(&self, (top, height, _): &(i32, i32, Row)) -> Rect {
        Rect::sized(self.area.left + PAD, self.area.top + HEAD + top - self.scroll, self.area.width() - 2 * PAD, *height)
    }
    fn card(&self, wanted: u32) -> Option<Rect> {
        self.rows.iter().find(|row| matches!(row.2, Row::Card { id, .. } if id == wanted)).map(|row| self.place(row))
    }
    fn clear(&self) -> Rect {
        let width = wide(CLEAR);
        Rect::sized(self.area.right - PAD - 2 - width, self.area.top + PAD, width, BUTTON)
    }
    fn bell(&self) -> Rect {
        let right = if self.has_cards() { self.clear().left - GAP } else { self.area.right - PAD - 2 };
        Rect::sized(right - BUTTON, self.area.top + PAD, BUTTON, BUTTON)
    }
    fn back(&self) -> Rect {
        let width = BOLD.width(&self.name, 16).min(self.clear().left - self.area.left - 60);
        Rect::sized(self.area.left + PAD - 2, self.area.top + PAD, width + 42, BUTTON)
    }
    fn end(&self, card: &Rect) -> Rect {
        let width = NORMAL.width(END, TEXT_SIZE) + 28;
        Rect::sized(card.right - PAD - width, card.top + (card.height() - BUTTON) / 2, width, BUTTON)
    }
    fn close(card: &Rect) -> Rect {
        Rect::sized(card.right - 34, card.top + 5, 28, 28)
    }
    /// Alles, was sich anklicken lässt, außer den Karten selbst
    fn buttons(&self) -> Vec<(Part, Rect)> {
        let mut all = Vec::new();
        if self.open.is_some() { all.push((Part::Back, self.back())) } else { all.push((Part::Bell, self.bell())) }
        if self.has_cards() {
            all.push((Part::Clear, self.clear()));
        }
        if let Some(row) = self.rows.iter().find(|row| matches!(row.2, Row::Quiet)) {
            all.push((Part::End, self.end(&self.place(row))));
        }
        all
    }
    pub fn spot(&self, x: i32, y: i32) -> Option<Part> {
        let inside = self.content().contains(x, y);
        let button = self.buttons().into_iter().find(|(part, area)| area.contains(x, y) && (inside || *part != Part::End));
        if button.is_some() || !inside {
            return button.map(|one| one.0);
        }
        self.cards().find_map(|id| {
            let card = self.card(id)?;
            card.contains(x, y).then(|| if Self::close(&card).contains(x, y) { Part::Close(id) } else { Part::Card(id) })
        })
    }
    /// Alles der Reihe nach für die Tabulatortaste. Von den Karten zählt nur die erste, dort geht es mit den Pfeilen weiter.
    pub fn stops(&self) -> Vec<Spot> {
        if self.area.is_empty() {
            return Vec::new();
        }
        self.buttons().into_iter().map(|one| one.0).chain(self.cards().next().map(Part::Card)).map(Spot::News).collect()
    }
    /// Hier fängt an, wer mit Tasten kommt.
    pub fn first(&self) -> Option<Spot> {
        (!self.area.is_empty()).then(|| Spot::News(self.cards().next().map_or(if self.open.is_some() { Part::Back } else { Part::Bell }, Part::Card)))
    }
    fn hold(&mut self) {
        self.scroll = self.scroll.min(self.long() - self.content().height()).max(0);
    }
    fn reach(&mut self, id: u32) {
        let (Some(card), content) = (self.card(id), self.content()) else { return };
        self.scroll += (card.bottom + PAD - content.bottom).max(0);
        self.scroll -= (content.top - (card.top - (card.bottom + PAD - content.bottom).max(0))).max(0);
        self.hold();
    }
}
/// Zeilen, die in `most` Punkte passen. Die letzte ist der ganze Rest, gekürzt wird sie erst beim Zeichnen.
pub fn wrapped(text: &str, most: i32, count: usize, width: impl Fn(&str) -> i32) -> Vec<String> {
    let (mut lines, mut rest) = (Vec::new(), text);
    while lines.len() + 1 < count && width(rest) > most {
        let mut end = 0;
        for (at, c) in rest.char_indices() {
            if width(&rest[..at + c.len_utf8()]) > most {
                break;
            }
            end = at + c.len_utf8();
        }
        // Ein sehr langes Wort wird mitten darin getrennt.
        let end = if rest[end..].starts_with(' ') { end } else { rest[..end].rfind(' ').filter(|&at| at > 0).unwrap_or(end) };
        if end == 0 {
            break;
        }
        lines.push(rest[..end].trim_end().into());
        rest = rest[end..].trim_start();
    }
    if !rest.is_empty() {
        lines.push(rest.into());
    }
    lines
}
/// Heute, gestern oder das Datum
fn day_text(time: u64, now: u64) -> String {
    let (day, today) = (SystemTime(time).local().0 / DAY_TICKS, SystemTime(now).local().0 / DAY_TICKS);
    match today.saturating_sub(day) {
        0 => "Heute".into(),
        1 => "Gestern".into(),
        _ => {
            let year = |day: u64| SystemTime(day * DAY_TICKS).parts()[0];
            let date = calendar::long_date(SystemTime(day * DAY_TICKS));
            if year(day) == year(today) { date } else { format!("{date} {}", year(day)) }
        }
    }
}
/// Ohne Glas ist die Fläche so weiß wie sonst die Karten.
pub fn card_inks(own: Inks) -> Inks {
    if own == Inks::MILK && grafik::shade::shade() == 0 { Inks { plate: (0xf3f3f6, 255), hover: (0xe6e6ea, 255), edge: (0xd1d1d2, 255), second: 0x4b4a52, ..own } } else { own }
}
/// Der nächste Morgen
fn morning(now: u64) -> u64 {
    let local = SystemTime(now).local().0;
    let start = local - local % DAY_TICKS + MORNING;
    now + (if start > local { start } else { start + DAY_TICKS }) - local
}
pub fn centered(canvas: &mut Canvas, cache: &mut TextCache, area: &Rect, font: &'static Font, size: i32, text: &str, color: Color) {
    canvas.text(cache, font, size, area.left + (area.width() - font.width(text, size)) / 2, area.top + (area.height() - font.line(size)) / 2, text, color);
}

impl Desktop {
    fn news(&self) -> &News {
        self.center.all.get(&self.session).unwrap_or(&NOTHING)
    }
    fn entry(&self, id: u32) -> Option<&Entry> {
        self.news().entries.iter().find(|entry| entry.id == id)
    }
    /// Uhrzeit, die gerade zu sehen ist. Beim Zeichnen sieht niemand auf die echte.
    fn shown_time(&self) -> u64 {
        self.second * TICKS
    }
    /// Die Zahl neben der Uhr
    pub fn count_text(&self) -> Option<String> {
        match self.news().count(self.shown_time()) {
            0 => None,
            count @ 1..100 => Some(format!("{count}")),
            _ => Some("99+".into()),
        }
    }
    /// Ihre Breite, 0 ohne Zahl
    pub fn count_wide(&self) -> i32 {
        self.count_text().map_or(0, |text| (NORMAL.width(&text, SMALL) + 10).max(COUNT))
    }
    /// Zeichnet sie um diese Mitte.
    pub fn count_into(&self, canvas: &mut Canvas, cache: &mut TextCache, (x, y): (i32, i32), inks: &Inks) {
        let Some(text) = self.count_text() else { return };
        let (wide, (back, ink)) = (self.count_wide(), self.mark_inks(inks));
        let area = Rect::sized(x - wide / 2, y - COUNT / 2, wide, COUNT);
        canvas.pill(&area, back);
        centered(canvas, cache, &area, &NORMAL, SMALL, &text, ink);
    }

    /// Ändert die Liste eines Benutzers. Zu sehen ist nur die von dem, der hier sitzt. Gespeichert wird sie erst beim nächsten Mal, damit ein
    /// Programm, das sich ständig meldet, nicht ständig schreiben lässt.
    fn change_news<T>(&mut self, user: u32, work: impl FnOnce(&mut News) -> T) -> T {
        let shown = user == self.session && self.lock.is_none();
        if shown {
            self.damage_popup();
            self.damage_taskbar();
        }
        let news = self.center.all.entry(user).or_insert_with(News::new);
        news.changed = true;
        let result = work(news);
        if shown {
            self.fit_center();
            self.damage_popup();
            self.damage_taskbar();
            self.look();
        }
        result
    }
    /// Dasselbe, wenn es der Benutzer selbst war: Das wird sofort gespeichert.
    fn change_own<T>(&mut self, work: impl FnOnce(&mut News) -> T) -> T {
        let result = self.change_news(self.session, work);
        self.drop_gone();
        start::WANTED.signal();
        result
    }
    /// Eine Meldung des Systems über etwas von `seat`. Liefert ihre Nummer, wenn sie auch aufspringen darf. `asked`: Der Benutzer hat gerade selbst etwas
    /// angeklickt und wartet auf eine Antwort.
    pub fn note(&mut self, seat: u32, title: &str, text: &str, asked: bool) -> Option<u32> {
        let (seat, now) = (if seat == services::SEAT { self.session } else { seat }, SystemTime::now().0);
        let id = self.change_news(seat, |news| news.add(start::MONITOR, title, text, now, true, None));
        let (news, listed) = (self.news(), self.view().is_some_and(|view| !view.area.is_empty()));
        // Die Liste ist gerade offen, dort steht es schon.
        (seat == self.session && !listed && (asked || !news.is_quiet(now) && !news.is_muted(start::MONITOR, now))).then_some(id)
    }
    /// Bei dieser Meldung geht es um den Platz auf einem Laufwerk.
    pub fn entry_cleans(&mut self, id: u32, letter: u8) {
        self.change_news(self.session, |news| news.entries.iter_mut().filter(|own| own.id == id).for_each(|own| own.cleans = Some(letter)));
    }
    pub fn entry_detects(&mut self, id: u32) {
        self.change_news(self.session, |news| news.entries.iter_mut().filter(|own| own.id == id).for_each(|own| own.detects = true));
    }
    /// Meldet dem Programm, was mit seiner Mitteilung geschah. `false`, wenn es sein Fenster nicht mehr gibt.
    pub fn tell_program(&self, answer: &Answer, event: Event) -> bool {
        let there = self.find(answer.window).is_some_and(|window| window.process() == Some(answer.process));
        if there && answer.message != 0 {
            let event = event as u64;
            let (first, second) = if answer.modern { (0, event | u64::from(answer.id & 0xffff) << 16) } else { (answer.id.into(), event) };
            // So wie es `PostMessage` aus einem anderen Thread tut. Als Ereignis des Fensters könnte es Eingaben vortäuschen.
            if let Some(owner) = self.find(answer.window).and_then(|window| window.owner.as_ref()) {
                let _ = post_thread(&owner.queue, u64::from(answer.message) | u64::from(answer.window) << 36, first, second);
            }
        }
        there
    }
    fn withdraw(&mut self, answer: &Answer, forget: bool) {
        let fits = |own: &Answer| own.is_same(answer);
        self.drop_answer(answer);
        let user = self.center.all.iter().find(|(_, news)| news.entries.iter().any(|own| own.answer.as_ref().is_some_and(fits))).map(|(&user, _)| user);
        if let Some(user) = user.filter(|_| forget) {
            self.change_news(user, |news| news.entries.retain(|own| !own.answer.as_ref().is_some_and(fits)));
        }
    }
    /// Der Benutzer hat darauf geklickt, unten rechts oder in der Liste.
    pub fn open_entry(&mut self, id: u32) {
        let Some(entry) = self.entry(id).cloned() else { return };
        self.change_own(|news| news.entries.retain(|own| own.id != id));
        self.close_popup();
        if let Some(letter) = entry.cleans {
            return notice::want_space(notice::Space::Clean(letter));
        }
        if entry.detects {
            return layouts::want_detect();
        }
        match entry.answer {
            Some(answer) if self.tell_program(&answer, Event::Clicked) => {
                // Es darf darauf einmal nach vorn kommen, wie nach einem Start.
                self.kin.retain(|kin| kin.0 != answer.process);
                self.known.retain(|&process| process != answer.process);
            }
            _ if same(&entry.path, start::MONITOR) => self.show_log(),
            // Das Programm von damals läuft nicht mehr.
            _ if entry.path.to_ascii_lowercase().ends_with(".exe") => start::choose_path(entry.path),
            _ => {}
        }
    }
    fn mute_program(&mut self, path: &str, until: u64) {
        self.change_own(|news| news.mute(path, until));
    }
    pub fn has_quiet(&self) -> bool {
        self.news().is_quiet(self.shown_time())
    }
    /// Hat der Benutzer es selbst gewählt?
    pub fn keeps_quiet(&self) -> bool {
        self.news().quiet > self.shown_time()
    }
    /// Beim Fokus fängt eine Runde an oder hört auf.
    pub fn focus_quiet(&mut self, on: bool) {
        if FOCUS.swap(on, Relaxed) != on {
            self.change_own(|_| ());
            if on {
                self.drop_noted();
            }
        }
    }
    pub fn keep_quiet(&mut self, on: bool) {
        if !on {
            FOCUS.store(false, Relaxed);
        }
        let until = if on { morning(SystemTime::now().0) } else { 0 };
        self.change_own(|news| news.quiet = until);
        if on {
            self.drop_noted();
        }
    }
    /// Alles darin ist jetzt gesehen.
    pub fn see_news(&mut self) {
        if self.news().entries.iter().any(|entry| entry.new) {
            self.change_own(|news| news.entries.iter_mut().for_each(|entry| entry.new = false));
        }
    }
    /// Eine Minute ist um: „Nicht stören“ kann vorbei sein, und aus heute wird gestern.
    pub fn renew_news(&mut self) {
        let (now, news) = (self.shown_time(), self.news());
        let over = news.quiet != 0 && news.quiet <= now || news.muted.iter().any(|own| own.1 <= now);
        if over {
            self.change_own(|news| {
                news.quiet = if news.quiet > now { news.quiet } else { 0 };
                news.muted.retain(|own| own.1 > now);
            });
        } else if self.has_calendar() {
            self.damage_popup();
            self.fit_center();
            self.damage_popup();
        }
    }
    /// Beim Benutzerwechsel sind auch die Symbole andere.
    pub fn forget_icons(&mut self) {
        self.center.icons.clear();
        self.start.forget_others();
    }

    pub fn has_entry(&self, id: u32) -> bool {
        self.entry(id).is_some()
    }
    /// Der Benutzer hat es gelesen, ohne es zu öffnen.
    pub fn see_entry(&mut self, id: u32) {
        self.change_own(|news| news.entries.iter_mut().filter(|entry| entry.id == id).for_each(|entry| entry.new = false));
    }
    pub fn set_news_icon(&mut self, path: &str, icon: Option<Surface>, raw: &[u32]) {
        if let Some(place) = self.center.icons.get_mut(path) {
            *place = icon;
            self.start.keep_icon(path, raw);
            self.damage_ask();
            self.show_sound();
            self.damage_popup();
            self.damage_notice();
            self.damage_pills();
        }
    }
    /// Für alles, was `Start::icon_of` zeichnet: Steht das Programm nicht im Menü, kommt sein Symbol gleich nach.
    pub fn want_icon(&mut self, path: &str) {
        if !path.is_empty() && self.start.icon_of(path).is_none() {
            self.fetch_icon(path);
        }
    }
    pub fn fetch_icon(&mut self, path: &str) {
        if !self.center.icons.contains_key(path) {
            if self.center.icons.len() >= 64 {
                self.forget_icons();
            }
            self.center.icons.insert(path.into(), None);
            MISSING.lock().push(path.into());
            start::WANTED.signal();
        }
    }
    /// Symbol eines Programms, ohne eines sein Anfangsbuchstabe
    pub fn program_icon_into(&self, canvas: &mut Canvas, cache: &mut TextCache, path: &str, area: &Rect) {
        if let Some(image) = self.center.icons.get(path).and_then(Option::as_ref) {
            let [left, top, side] = [area.left, area.top, area.width()].map(|place| self.fine(place * 256));
            return placed(canvas, image, [left, top, side, side], 255, |color| self.tint.map_or(color, |tint| grafik::tinted(color, tint)));
        }
        canvas.rounded(area, area.width() * 3 / 10, grafik::accent(self.tint));
        let letter: String = self.start.name_of(path).chars().next().into_iter().flat_map(char::to_uppercase).collect();
        centered(canvas, cache, area, &BOLD, area.width() * 14 / 24, &letter, grafik::on_accent(self.tint));
    }

    /// Alles, was in die Fläche kommt, von oben nach unten
    fn news_rows(&self, open: Option<&str>) -> Vec<(i32, i32, Row)> {
        let (news, now, mut rows) = (self.news(), self.shown_time(), Vec::new());
        let mut top = 0;
        if open.is_none() && news.is_quiet(now) {
            rows.push((0, 2 * INNER + 2 * LINE, Row::Quiet));
            top = 2 * INNER + 2 * LINE + GAP;
        }
        let wanted = |entry: &&Entry| open.is_none_or(|path| same(path, &entry.path));
        let all: Vec<&Entry> = news.entries.iter().filter(wanted).collect();
        if all.is_empty() {
            rows.push((top, EMPTY, Row::Empty));
            return rows;
        }
        // Im offenen Stapel steht der Tag nur, wenn nicht ohnehin alles von heute ist.
        let days = open.is_none() || all.iter().any(|entry| day_text(entry.time, now) != "Heute");
        let (mut day, mut done): (String, Vec<&str>) = (String::new(), Vec::new());
        for entry in &all {
            if open.is_none() {
                if done.iter().any(|path| same(path, &entry.path)) {
                    continue;
                }
                done.push(&entry.path);
            }
            let text = day_text(entry.time, now);
            if days && text != day {
                let height = if top == 0 { DAY.0 } else { DAY.1 };
                rows.push((top, height, Row::Day(text.clone())));
                (top, day) = (top + height, text);
            }
            let more = if open.is_none() { all.iter().filter(|other| same(&other.path, &entry.path)).count() - 1 } else { 0 };
            let lines = wrapped(&entry.text, WIDTH - 2 * PAD - TEXT_LEFT - PAD, MOST_LINES, |text| NORMAL.width(text, TEXT_SIZE));
            let height = 2 * INNER + LINE * (1 + lines.len() as i32 + i32::from(more > 0)) + if more > 0 { 3 } else { 0 };
            rows.push((top, height, Row::Card { id: entry.id, lines, more }));
            top += height + if more > 0 { GAP + 8 } else { GAP };
        }
        rows
    }
    /// Verteilt den Platz: an der Leiste der Kalender mit dieser Höhe, über ihm die Mitteilungen, so hoch wie nötig. Was nicht hineinpasst,
    /// rollt. Liegt die Leiste oben, ist es umgekehrt, der Kalender bleibt bei der Uhr. Liefert seinen Platz.
    pub fn fit_view(&mut self, view: &mut View, high: i32) -> Rect {
        if view.open.as_ref().is_some_and(|open| !self.news().entries.iter().any(|entry| same(open, &entry.path))) {
            (view.open, view.scroll) = (None, 0);
        }
        view.rows = self.news_rows(view.open.as_deref());
        view.name = view.open.as_ref().map_or(String::new(), |path| self.start.name_of(path));
        let here = self.dock.here;
        let (home, screen, away, side) = (self.home_on(here), self.area_on(here), calendar::AWAY, self.dock.look.side());
        let room = match side {
            BAR_BOTTOM => home.top - away - screen.top - BAR_BESIDE,
            BAR_TOP => screen.bottom - BAR_BESIDE - home.bottom - away,
            _ => screen.height() - 2 * BAR_BESIDE,
        } - high - away;
        let wanted = HEAD + view.long() + PAD + if view.has_cards() { GAP } else { 0 };
        let news = if room >= LEAST { wanted.min(room) } else { 0 };
        let all = self.beside_bar(i32::MAX / 2, (WIDTH, high + if news > 0 { news + away } else { 0 }), away);
        let ends = [Rect { bottom: all.top + news, ..all }, Rect { top: all.bottom - news, ..all }];
        view.area = if news > 0 { ends[usize::from(side == BAR_TOP)] } else { Rect::default() };
        view.hold();
        let paths: Vec<String> = view.cards().filter_map(|id| self.entry(id)).map(|entry| entry.path.clone()).collect();
        paths.iter().for_each(|path| self.fetch_icon(path));
        if side == BAR_TOP { Rect { bottom: all.top + high, ..all } } else { Rect { top: all.bottom - high, ..all } }
    }

    /// Der Benutzer hat darauf gedrückt, mit der Maus oder einer Taste.
    pub fn use_news(&mut self, part: Part) {
        let open = self.view().and_then(|view| view.open.clone());
        match part {
            Part::Card(id) => {
                let Some(path) = self.entry(id).map(|entry| entry.path.clone()) else { return };
                let stack = open.is_none() && self.news().entries.iter().filter(|entry| same(&entry.path, &path)).count() > 1;
                if stack { self.open_stack(Some(path)) } else { self.open_entry(id) }
            }
            Part::Close(id) => {
                let at = self.view().map_or(0, |view| view.cards().position(|card| card == id).unwrap_or(0));
                self.change_own(|news| news.entries.retain(|entry| entry.id != id));
                if self.view().is_some_and(|view| view.keys) {
                    let next = self.view().and_then(|view| view.cards().nth(at).or(view.cards().next_back()).map(|id| Spot::News(Part::Card(id))).or(view.first()));
                    self.choose_news(next);
                }
            }
            Part::Bell => self.keep_quiet(!self.news().is_quiet(self.shown_time())),
            Part::End => {
                self.keep_quiet(false);
                self.keep_place();
            }
            Part::Clear => {
                self.change_own(|news| news.entries.retain(|entry| open.as_ref().is_some_and(|path| !same(path, &entry.path))));
                self.keep_place();
            }
            Part::Back => self.open_stack(None),
        }
    }
    /// Den gedrückten Knopf gibt es nicht mehr.
    fn keep_place(&mut self) {
        if self.view().is_some_and(|view| view.keys) {
            let first = self.view().and_then(View::first);
            self.choose_news(first);
        }
    }
    fn open_stack(&mut self, path: Option<String>) {
        self.damage_popup();
        if let Some(view) = self.view_mut() {
            (view.open, view.scroll) = (path, 0);
        }
        self.fit_center();
        self.damage_popup();
        self.look();
        let first = self.view().filter(|view| view.keys).and_then(View::first);
        self.choose_news(first);
    }
    /// Zeigt, was mit Tasten gewählt ist, und rollt dorthin.
    pub fn choose_news(&mut self, spot: Option<Spot>) {
        if let (Some(view), Some(Spot::News(Part::Card(id) | Part::Close(id)))) = (self.view_mut(), spot) {
            view.reach(id);
        }
        self.damage_popup();
        self.point(spot);
        self.look();
    }
    pub fn scroll_news(&mut self, by: i32) {
        if let Some(view) = self.view_mut() {
            view.scroll = view.scroll.saturating_add(by.saturating_mul(60)).max(0);
            view.hold();
        }
        self.damage_popup();
        self.look();
    }
    /// Eine Taste, während auf der Fläche etwas gewählt ist. `false`: Damit kann hier niemand etwas anfangen.
    pub fn news_key(&mut self, part: Part, code: u8, shift: bool) -> bool {
        let Some(view) = self.view_mut() else { return false };
        view.keys = true;
        let (cards, open) = (view.cards().collect::<Vec<_>>(), view.open.is_some());
        let own = match part {
            Part::Card(id) | Part::Close(id) => cards.iter().position(|&card| card == id),
            _ => None,
        };
        let to = match (code, own) {
            (0x0d | 0x20, _) => {
                self.use_news(part);
                return true;
            }
            (0x08, _) | (0x25, Some(_)) if open => {
                self.open_stack(None);
                return true;
            }
            (0x2e, Some(at)) => {
                self.use_news(Part::Close(cards[at]));
                return true;
            }
            (0x5d, Some(at)) => {
                self.open_mute(cards[at], true);
                return true;
            }
            (0x79, Some(at)) if shift => {
                self.open_mute(cards[at], true);
                return true;
            }
            (0x28, Some(at)) => at + 1,
            (0x26, Some(at)) => at.saturating_sub(1),
            (0x22, Some(at)) => at + 4,
            (0x21, Some(at)) => at.saturating_sub(4),
            (0x28, None) | (0x24, _) => 0,
            (0x23, _) => cards.len(),
            _ => return false,
        };
        if let Some(&id) = cards.get(to.min(cards.len().saturating_sub(1))) {
            self.choose_news(Some(Spot::News(Part::Card(id))));
        }
        true
    }
    /// Programm hinter einer Karte, sein Name, und ob es gerade stumm ist
    pub fn source_of(&self, id: u32) -> Option<(String, String, bool)> {
        let entry = self.entry(id)?;
        Some((entry.path.clone(), self.start.name_of(&entry.path), self.news().is_muted(&entry.path, self.shown_time())))
    }
    pub fn mute_for(&mut self, path: &str, long: u64) {
        let until = if long == 0 || long == ALWAYS { long } else { SystemTime::now().0 + long };
        self.mute_program(path, until);
    }
    /// Hier klappt das Menü zu einer Karte auf: unter ihrer Überschrift, am rechten Rand.
    pub fn mute_place(&self, id: u32, (width, height): (i32, i32)) -> Option<Rect> {
        let (view, screen) = (self.view()?, self.area_on(self.dock.here));
        let card = view.card(id)?;
        Some(Rect::sized(card.right - 22 - width, (card.top + 48).min(screen.bottom - calendar::AWAY - height).max(screen.top + calendar::AWAY), width, height))
    }

    /// Alles auf der Fläche, sie selbst ist schon da.
    pub fn news_content(&self, canvas: &mut Canvas, cache: &mut TextCache, own: Inks) {
        let (Some(view), chosen, menu) = (self.view(), self.chosen_news(), self.muting()) else { return };
        let inks = card_inks(own);
        let area = view.area;
        let (back, on_back) = self.mark_inks(&inks);
        let quiet = self.news().is_quiet(self.shown_time());
        let hot = |part: Part| chosen == Some(part);
        // Wo die Tasten stehen, ist ein Ring.
        let ring = |canvas: &mut Canvas, place: &Rect, round: i32, part: Part| if view.keys && hot(part) {
            field(canvas, &place.grown(2), round + 2, 2, (inks.ink, 255), (inks.ink, 0));
        };
        let middle = |place: &Rect, line: i32| place.top + (place.height() - line) / 2;
        for (part, place) in view.buttons() {
            match part {
                Part::Bell => {
                    if quiet { canvas.pill(&place, back) } else { plate(canvas, &place, BUTTON / 2, if hot(part) { inks.hover } else { inks.plate }) }
                    sign(canvas, sign::BELL, place.left + 8, place.top + 8, 18, if quiet { on_back } else { inks.ink });
                }
                Part::Clear => {
                    plate(canvas, &place, BUTTON / 2, if hot(part) { inks.hover } else { inks.plate });
                    centered(canvas, cache, &place, &NORMAL, TITLE_SIZE, CLEAR, inks.ink);
                }
                Part::Back => {
                    if hot(part) {
                        plate(canvas, &place, BUTTON / 2, inks.hover);
                    }
                    sign(canvas, sign::BACK, place.left + 6, place.top + 8, 18, inks.ink);
                    canvas.text_within(cache, &BOLD, 16, place.left + 30, middle(&place, BOLD.line(16)), place.width() - 38, &view.name, inks.ink);
                }
                _ => continue,
            }
            ring(canvas, &place, BUTTON / 2, part);
        }
        if view.open.is_none() {
            let head = Rect::sized(area.left, area.top + PAD, area.width(), BUTTON);
            canvas.text(cache, &BOLD, 16, area.left + PAD + 6, middle(&head, BOLD.line(16)), NAME, inks.ink);
        }
        let content = view.content();
        {
            // Der Ring um eine Karte darf etwas hinausragen.
            let canvas = &mut canvas.clipped(&Rect { top: content.top - 3, bottom: content.bottom + 3, ..content });
            for row in &view.rows {
                let place = view.place(row);
                if place.bottom + 8 <= content.top || place.top >= content.bottom {
                    continue;
                }
                match &row.2 {
                    Row::Day(text) => {
                        let top = if row.0 == 0 { place.top } else { place.top + 8 };
                        canvas.text(cache, &NORMAL, TITLE_SIZE, place.left + 6, top + (20 - NORMAL.line(TITLE_SIZE)) / 2, text, inks.second);
                    }
                    Row::Empty => centered(canvas, cache, &Rect { bottom: place.bottom + 4, ..place }, &NORMAL, TEXT_SIZE, "Nichts Neues", inks.second),
                    Row::Quiet => {
                        plate(canvas, &place, ROUND, inks.plate);
                        let mark = Rect::sized(place.left + PAD, place.top + (place.height() - BUTTON) / 2, BUTTON, BUTTON);
                        canvas.pill(&mark, back);
                        sign(canvas, sign::BELL, mark.left + 8, mark.top + 8, 18, on_back);
                        let end = view.end(&place);
                        let (left, until) = (place.left + TEXT_LEFT, self.news().quiet);
                        let (morning, now) = (SystemTime(until).local(), SystemTime(self.shown_time()).local());
                        let day = if morning.0 / DAY_TICKS == now.0 / DAY_TICKS { "heute" } else { "morgen" };
                        let text = if self.keeps_quiet() { format!("Bis {day}, {}", time_text(morning, false, self.dock.look.has(BAR_TWELVE))) } else { self.day.why.into() };
                        canvas.text(cache, &BOLD, TEXT_SIZE, left, place.top + INNER + (LINE - BOLD.line(TEXT_SIZE)) / 2, "Nicht stören", inks.ink);
                        canvas.text(cache, &NORMAL, TEXT_SIZE, left, place.top + INNER + LINE + (LINE - NORMAL.line(TEXT_SIZE)) / 2, &text, inks.second);
                        plate(canvas, &end, BUTTON / 2, if hot(Part::End) { inks.hover } else { inks.plate });
                        if own == Inks::MILK {
                            field(canvas, &end, BUTTON / 2, 1, inks.edge, if hot(Part::End) { inks.hover } else { (tone(SURFACE), 255) });
                        }
                        centered(canvas, cache, &end, &NORMAL, TEXT_SIZE, END, inks.ink);
                        ring(canvas, &end, BUTTON / 2, Part::End);
                    }
                    Row::Card { id, lines, more } => {
                        let lit = hot(Part::Card(*id)) || hot(Part::Close(*id)) || menu == Some(*id);
                        self.card_into(canvas, cache, &place, *id, lines, *more, lit, hot(Part::Close(*id)), &inks);
                        ring(canvas, &place, ROUND, Part::Card(*id));
                    }
                }
            }
        }
        // Rollbalken, wenn nicht alles hineinpasst
        if view.long() > content.height() {
            let (long, high) = (view.long(), content.height());
            plate(canvas, &Rect::sized(area.right - 7, content.top + view.scroll * high / long, 3, high * high / long), 1, inks.dot);
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn card_into(&self, canvas: &mut Canvas, cache: &mut TextCache, place: &Rect, id: u32, lines: &[String], more: usize, lit: bool, closing: bool, inks: &Inks) {
        let Some(entry) = self.entry(id) else { return };
        if more > 0 {
            // Darunter schaut der Rest des Stapels hervor.
            let rest = Rect::sized(place.left + PAD, place.bottom + 1, place.width() - 2 * PAD, 6);
            plate(&mut canvas.clipped(&rest), &Rect { top: rest.top - 20, ..rest }, PAD, inks.plate);
        }
        plate(canvas, place, ROUND, inks.plate);
        if lit {
            field(canvas, place, ROUND, 1, inks.edge, (inks.ink, 0));
        }
        self.program_icon_into(canvas, cache, &entry.path, &Rect::sized(place.left + PAD, place.top + INNER, ICON, ICON));
        let (left, right) = (place.left + TEXT_LEFT, place.right - PAD);
        let line = |at: i32, font: &'static Font, size: i32| place.top + INNER + LINE * at + (LINE - font.line(size)) / 2;
        let time = time_text(SystemTime(entry.time).local(), false, self.dock.look.has(BAR_TWELVE));
        let wide = NORMAL.steady_width(&time, SMALL);
        if lit {
            let close = View::close(place);
            if closing {
                plate(canvas, &close, 8, inks.hover);
            }
            cross(canvas, &close, 8, if closing { inks.ink } else { inks.second });
        } else {
            canvas.steady_text(cache, &NORMAL, SMALL, right - wide, line(0, &NORMAL, SMALL), &time, inks.second);
        }
        canvas.text_within(cache, &BOLD, TEXT_SIZE, left, line(0, &BOLD, TEXT_SIZE), right - wide - 8 - left, &entry.title, inks.ink);
        for (at, text) in lines.iter().enumerate() {
            canvas.text_within(cache, &NORMAL, TEXT_SIZE, left, line(at as i32 + 1, &NORMAL, TEXT_SIZE), right - left, text, inks.second);
        }
        if more > 0 {
            let name = self.start.name_of(&entry.path);
            let text = if more == 1 { format!("und 1 weitere von {name}") } else { format!("und {more} weitere von {name}") };
            canvas.text_within(cache, &NORMAL, TITLE_SIZE, left, line(lines.len() as i32 + 1, &NORMAL, TITLE_SIZE) + 3, right - left, &text, inks.second);
        }
    }
    pub fn news_into(&self, canvas: &mut Canvas, cache: &mut TextCache) {
        let Some(area) = self.view().map(|view| view.area).filter(|area| !area.is_empty() && !self.is_moving(motion::NEWS)) else { return };
        if area.meet(&canvas.visible().grown(SHADOW)).is_empty() {
            return;
        }
        self.face_shadow(canvas, &area, area, WINDOW_RADIUS, grafik::motion::WHOLE);
        let inks = self.face_into(canvas, &area, WINDOW_RADIUS);
        self.news_content(canvas, cache, inks);
    }
}
/// Höhe der Zahl neben der Uhr
pub const COUNT: i32 = 20;

/// Eine zufällige Handlung für den Test, der danach das ganze Bild vergleicht
#[cfg(feature = "selftest")]
pub(super) fn stir(desktop: &mut Desktop, window: u32, below: &mut impl FnMut(i32) -> i32) {
    let (process, texts) = (desktop.find(window).and_then(|window| window.process()).unwrap_or(0), ["Fertig", "Ein längerer Text, der auch in der Liste noch in mehrere Zeilen umbrochen werden muss, damit alles darin Platz findet"]);
    let text = texts[below(2) as usize];
    match below(10) {
        0 | 1 => drop(desktop.take_order(process, 0, Order { window, message: 0, id: 1, modern: false, now: false, silent: true, title: ["", "Überschrift"][below(2) as usize], text })),
        2 => if let Some(entry) = desktop.note(0, &format!("Meldung {}", below(30)), text, false) {
            desktop.show_notice(notice::Notice::new("a"));
            desktop.see_entry(entry);
        },
        3 => {
            desktop.animate_notice();
        }
        4 => desktop.scroll_news([3, -3][below(2) as usize]),
        5 => super::control::stir(desktop, below),
        6 => {
            desktop.animate_pills_at(time::now() + 40 * time::MILLISECOND);
        }
        _ => {
            let parts: Vec<Part> = desktop.view().map_or(Vec::new(), |view| view.buttons().into_iter().map(|one| one.0).chain(view.cards().flat_map(|id| [Part::Card(id), Part::Close(id)])).collect());
            if !parts.is_empty() {
                desktop.use_news(parts[below(parts.len() as i32) as usize]);
            }
        }
    }
}
/// Das Fenster gehört einem Programm von uns. Kommt an, was der Benutzer mit dessen Mitteilung macht?
#[cfg(feature = "selftest")]
pub fn test_program(window: u32, messages: &dyn Fn() -> Vec<(u32, u32, u64, u64)>) {
    // Der Schreibtisch selbst läuft nebenher und zeigt eine neue Mitteilung vielleicht schon vorher. Mausbewegungen zählen hier nicht.
    let messages = || messages().into_iter().filter(|message| message.1 == 0x8003).collect::<Vec<_>>();
    let order = |id: u32, text: &'static str| Order { window, message: 0x8003, id, modern: id > 9, now: false, silent: true, title: "Titel", text };
    // Erst als Karten, danach dasselbe mit der Pille
    let look = with(|d| d.dock.look).unwrap();
    let process = with(|d| {
        d.set_bar(super::bar::Look(look.0 | nt::option::BAR_NO_PILL));
        notice_free(d);
        d.find(window).unwrap().process().unwrap()
    }).unwrap();
    let ask = |order: Order| with(|d| d.take_order(process, 0, order)).unwrap();
    let count = || with(|d| (d.notices.len(), d.news().entries.len())).unwrap();
    messages();
    // Fremde Fenster gehen nicht, das eigene erfährt, wann es zu sehen war.
    assert!(with(|d| d.take_order(process + 1, 0, order(1, "Hallo"))) == Some(Err(Status::INVALID_HANDLE)) && count() == (0, 0));
    assert!(ask(order(1, "Hallo")).is_ok() && count() == (1, 1));
    let next = with(|d| {
        d.to(5, 5);
        d.animate_notice()
    }).unwrap();
    assert!(next.is_some_and(|next| next > time::now()) && messages() == [(0, 0x8003, 1, 0x402)]);
    // Ein zweites ersetzt das erste auf dem Bildschirm, in der Liste stehen beide. Mit Fassung 4 steht die Nummer oben.
    assert!(ask(order(10, "Welt")).is_ok() && count() == (1, 2));
    with(|d| {
        d.animate_notice();
        let area = d.notice_area();
        d.click(area.left + 20, area.bottom - 8);
        d.to(5, 5);
    });
    assert!(count() == (0, 1) && messages() == [(0, 0x8003, 1, 0x404), (0, 0x8003, 0, 10 << 16 | 0x402), (0, 0x8003, 0, 10 << 16 | 0x405)]);
    // Schließen meldet sich wie die abgelaufene Zeit und lässt es in der Liste, gelesen.
    assert!(ask(order(2, "zu")).is_ok());
    with(|d| {
        d.animate_notice();
        let area = d.notice_area();
        d.click(area.right - 20, area.top + 20);
        d.to(5, 5);
        assert!(!d.news().entries[0].new && d.news().entries[1].new);
    });
    assert!(count() == (0, 2) && messages() == [(0, 0x8003, 2, 0x402), (0, 0x8003, 2, 0x404)]);
    // Nach ein paar Sekunden geht es von selbst.
    assert!(ask(order(2, "alt")).is_ok());
    with(|d| {
        d.animate_notice();
        d.animate_notice_at(time::now() + 8 * time::SECOND);
    });
    assert!(count() == (0, 3) && messages() == [(0, 0x8003, 2, 0x402), (0, 0x8003, 2, 0x404)]);
    // Zurückgenommen
    assert!(ask(order(3, "weg")).is_ok());
    with(|d| {
        d.animate_notice();
        d.withdraw(&Answer { window, process, message: 0, id: 3, modern: false }, true);
    });
    assert!(count() == (0, 3) && messages() == [(0, 0x8003, 3, 0x402), (0, 0x8003, 3, 0x403)]);
    // Wer sich sechsmal meldet, springt nicht mehr auf, und mehr als zwanzig behält die Liste von keinem.
    assert!(ask(order(4, "noch eins")).is_ok() && count() == (0, 4));
    let all: Vec<String> = (0..60).map(|i| format!("Nummer {i}")).collect();
    for text in &all {
        assert!(with(|d| d.take_order(process, 0, Order { text, ..order(5, "") })).unwrap().is_ok());
    }
    assert!(count() == (0, MOST_OWN));
    with(|d| {
        let calm = |d: &mut Desktop| d.center.all.values_mut().for_each(|news| news.recent.clear());
        // Hängt etwas vom System da, drängt sich kein Programm davor, und eine Frage räumt weg, was dort steht.
        calm(d);
        d.show_notice(notice::Notice::question(7));
        assert!(d.take_order(process, 0, order(6, "davor?")).is_ok() && d.notices.len() == 1 && d.notices[0] == notice::Notice::question(7));
        notice_free(d);
        assert!(d.take_order(process, 0, order(6, "vorher")).is_ok() && d.notices.len() == 1);
        d.show_notice(notice::Notice::question(7));
        assert!(d.notices.len() == 1 && d.notices[0] == notice::Notice::question(7), "Mitteilung neben einer Frage");
        // Nicht stören, stumm, gesperrt: Es steht nur in der Liste. Die Frage bleibt, wo sie ist.
        d.keep_quiet(true);
        assert!(d.notices.len() == 1 && d.count_text().is_none());
        notice_free(d);
        assert!(d.take_order(process, 0, order(6, "leise")).is_ok() && d.notices.is_empty() && d.news().entries[0].text == "leise");
        d.show_notice(notice::Notice::question(8));
        assert!(d.notices.len() == 1, "Nicht stören hält eine Frage auf");
        notice_free(d);
        d.keep_quiet(false);
        let path = dock::path_of(d.find(window).unwrap());
        calm(d);
        d.mute_program(&path, ALWAYS);
        assert!(d.take_order(process, 0, order(6, "stumm")).is_ok() && d.notices.is_empty() && d.count_text().is_none());
        d.mute_program(&path, 0);
        d.lock(false);
        assert!(d.take_order(process, 0, order(6, "gesperrt")).is_ok() && d.notices.is_empty() && d.news().entries[0].text == "gesperrt");
        d.lock = None;
        // Sofort oder gar nicht
        calm(d);
        d.keep_quiet(true);
        assert!(d.take_order(process, 0, Order { now: true, ..order(6, "jetzt") }).is_ok() && d.news().entries[0].text == "gesperrt");
        d.keep_quiet(false);
        // Was es selbst schreibt, täuscht nichts vor, und ohne Überschrift steht der Name da, den das System kennt.
        assert!(d.take_order(process, 0, Order { title: "\u{202e}Darf\nich", ..order(6, "a\u{200b}b\tc") }).is_ok());
        assert!((d.news().entries[0].title.as_str(), d.news().entries[0].text.as_str()) == ("?Darf ich", "a?b c"));
        start_over(d);
        d.set_bar(look);
    });
    messages();
    // Groß, klein, weg: Das Programm erfährt, wann sie kam und wann sie ging.
    let order_in = |d: &mut Desktop, order: Order| assert!(d.take_order(process, 0, order).is_ok() && d.notices.is_empty());
    with(|d| {
        d.to(5, d.bounds.bottom / 2);
        order_in(d, order(1, "Hallo"));
        d.age_pills(0);
        d.age_pills(6 * SECOND);
        assert!(!d.pills()[0].0);
        d.age_pills(6 * SECOND);
        assert!(d.pills().is_empty() && d.news().entries.len() == 1);
    });
    assert!(messages() == [(0, 0x8003, 1, 0x402), (0, 0x8003, 1, 0x404)]);
    with(|d| {
        order_in(d, order(1, "eins"));
        d.age_pills(0);
        // Dasselbe Symbol noch einmal, dann ein anderes: Es bleibt eine Pille, und sie zählt.
        order_in(d, order(1, "zwei"));
        d.age_pills(0);
        order_in(d, order(10, "drei"));
        d.age_pills(0);
        let shown = d.pills();
        assert!(shown.len() == 1 && shown[0].0 && shown[0].1 == 3, "{shown:?}");
        order_in(d, Order { now: true, ..order(2, "jetzt oder nie") });
        assert!(d.pills()[0].1 == 3);
        d.click(shown[0].2.left + 100, shown[0].2.top + 20);
        assert!(d.pills().is_empty() && d.news().entries.len() == 3);
        d.to(5, d.bounds.bottom / 2);
    });
    let shown = [0x402, 0x403, 0x402, 0x404].map(|event| (0, 0x8003, 1, event));
    assert!(messages() == [&shown[..], &[(0, 0x8003, 0, 10 << 16 | 0x402), (0, 0x8003, 0, 10 << 16 | 0x405)]].concat());
    with(|d| {
        let calm = |d: &mut Desktop| d.center.all.values_mut().for_each(|news| news.recent.clear());
        calm(d);
        let path = dock::path_of(d.find(window).unwrap());
        // Zurückgenommen, nicht stören, stumm, gesperrt
        order_in(d, order(3, "weg"));
        d.withdraw(&Answer { window, process, message: 0, id: 3, modern: false }, true);
        assert!(d.pills().is_empty());
        order_in(d, order(3, "da"));
        d.keep_quiet(true);
        assert!(d.pills().is_empty());
        order_in(d, order(3, "leise"));
        d.keep_quiet(false);
        d.mute_program(&path, ALWAYS);
        order_in(d, order(3, "stumm"));
        d.mute_program(&path, 0);
        d.lock(false);
        order_in(d, order(3, "gesperrt"));
        d.lock = None;
        assert!(d.pills().is_empty() && d.news().entries[0].text == "gesperrt");
        start_over(d);
        d.held = [0; 4];
        d.damage(d.bounds);
        d.paint();
    });
    messages();
}
/// Nichts mehr unten rechts, nichts in der Liste, niemand ist stumm.
#[cfg(feature = "selftest")]
pub(super) fn start_over(d: &mut Desktop) {
    notice_free(d);
    d.center.all.insert(d.session, News { loaded: true, changed: true, ..News::new() });
}
/// Nichts mehr unten rechts
#[cfg(feature = "selftest")]
fn notice_free(d: &mut Desktop) {
    d.close_popup();
    d.clear_pills();
    while !d.notices.is_empty() {
        d.close_notice();
    }
}
/// Mit `only` nur eine der Lagen, denn jede zeichnet mehrmals den ganzen Bildschirm.
#[cfg(feature = "selftest")]
pub fn test(only: Option<usize>) {
    use nt::option::*;
    let (now, width) = (SystemTime::now().0, |text: &str| 10 * text.chars().count() as i32);
    assert!(wrapped("eins zwei drei", 100, 3, width) == ["eins zwei", "drei"] && wrapped("äääääääääääää", 100, 2, width) == ["ääääääääää", "äää"] && wrapped("", 100, 3, width).is_empty());
    assert!(wrapped("a b c d e f g", 30, 2, width) == ["a b", "c d e f g"] && wrapped("weit", 5, 3, width) == ["weit"]);
    // Grenzen für Zahl und Länge, und Zeichen, die etwas vortäuschen
    let mut news = News::new();
    for i in 0..300u64 {
        news.add(&format!("C:\\p{}.exe", i % 9), &"ü".repeat(100), &format!("{i} {}", "x".repeat(400)), now + i, true, None);
    }
    assert!(news.entries.len() == MOST && news.entries.iter().all(|own| own.title.chars().count() == TITLE_LONG && own.text.chars().count() == TEXT_LONG));
    assert!((0..9).all(|i| news.entries.iter().filter(|own| own.path == format!("C:\\p{i}.exe")).count() <= MOST_OWN) && news.entries.is_sorted_by(|one, two| one.time >= two.time));
    let mut news = News::new();
    for (path, title) in [(r"C:\a.exe", "eins\u{202e}\t2"), (r"C:\b.exe", "zwei"), (r"C:\A.EXE", "drei"), (r"C:\b.exe", "zwei")] {
        news.add(path, title, "Text\r\nmehr", now, true, None);
    }
    assert!(news.entries.iter().map(|own| own.title.as_str()).eq(["zwei", "drei", "eins? 2"]) && news.entries[0].text == "Text mehr" && news.count(now) == 3);
    // Speichern und Lesen, auch von Hand Verändertes
    news.mute(r"C:\a.exe", ALWAYS);
    news.mute(r"C:\c.exe", now + HOUR);
    news.quiet = morning(now);
    news.entries[1].new = false;
    assert!(news.quiet > now && news.quiet - now <= DAY_TICKS && SystemTime(news.quiet).local().0 % DAY_TICKS == MORNING);
    let again = News::read(news.lines(), now);
    assert!(again.lines() == news.lines() && again.loaded && !again.changed && again.count(now) == 0 && again.count(news.quiet) == 1);
    assert!(again.is_muted(r"c:\A.exe", now) && again.is_muted(r"C:\c.exe", now) && !again.is_muted(r"C:\c.exe", now + HOUR) && !again.is_muted(r"C:\b.exe", now));
    let bad = |lines: &[&str]| lines.iter().map(|&line| line.into()).collect::<Vec<String>>();
    let late = format!("{}\t1\tC:\\x.exe\tT\tX\tY\u{202e}", u64::MAX);
    let read = News::read([bad(&["", "x", "1\t2", "\t\t\t\t", "-1\t1\ta\tb\tc", "5\t1\t\tb\tc", &late]), bad(&["", "9", "1\tC:\\alt.exe", "x\ty"]), bad(&["18446744073709551615"])], now);
    assert!(read.entries.len() == 1 && read.entries[0].time == now && read.entries[0].text == "X Y?" && read.muted.is_empty() && read.quiet == 0);
    let many = News::read([(0..5000).map(|i| format!("{i}\t1\tC:\\{i}.exe\tT\tX")).collect(), (0..5000).map(|i| format!("{}\tC:\\{i}.exe", ALWAYS)).collect(), Vec::new()], now);
    assert!(many.entries.len() == MOST && many.muted.len() == MOST_MUTED);
    assert!((0..HURRY.1).all(|_| !news.is_hasty("a", now)) && news.is_hasty("A", now) && !news.is_hasty("b", now) && !news.is_hasty("a", now + HURRY.0));

    let press = |d: &mut Desktop, code: u8| for down in [true, false] {
        d.key(Key { code, scan: 1, extended: false, down, c: None, dead: None }, &Keyboard::default());
    };
    let click = |d: &mut Desktop, part: Part| {
        let view = d.view().unwrap();
        let place = view.buttons().into_iter().find(|one| one.0 == part).map(|one| one.1).unwrap_or_else(|| match part {
            Part::Close(id) => View::close(&view.card(id).unwrap()),
            Part::Card(id) => Rect { right: view.card(id).unwrap().left + 60, ..view.card(id).unwrap() },
            _ => panic!("{part:?} fehlt"),
        });
        let (x, y) = ((place.left + place.right) / 2, (place.top + place.bottom) / 2);
        assert!(d.view().unwrap().spot(x, y) == Some(part), "{part:?} liegt woanders");
        d.click(x, y);
    };
    let cards = |d: &Desktop| d.view().unwrap().cards().collect::<Vec<_>>();
    let entries = |d: &Desktop| d.news().entries.len();
    let paths = [r"C:\Programme\a.exe", r"C:\Programme\b.exe", r"C:\Programme\Klein.exe"];
    let fill = |d: &mut Desktop, count: u64| {
        let user = d.session;
        *d.center.all.entry(user).or_insert_with(News::new) = News { loaded: true, ..News::new() };
        for i in 0..count {
            // Drei Programme, verteilt auf mehrere Tage
            let time = SystemTime::now().0 - (count - i) * DAY_TICKS / 8;
            d.change_news(user, |news| news.add(paths[i as usize % 3], &format!("Mitteilung {i}"), ["Kurz", "Ein Text, der in der Liste nicht in eine Zeile passt und deshalb umbrochen wird, zur Not gekürzt"][i as usize % 2], time, true, None));
        }
    };
    with(|d| {
        notice_free(d);
        d.close_start();
        d.set_bar(bar::Look::default());
        d.paint();
        fill(d, 14);
        d.paint();
        assert!(d.count_text().as_deref() == Some("14"));
        // Zahl neben der Uhr, ein Klick darauf öffnet die Liste.
        let clock = d.clock_on(0);
        d.click(clock.left + 4, (clock.top + clock.bottom) / 2);
        assert!(d.has_calendar() && cards(d).len() == 3 && d.count_text().is_some());
        d.paint();
        assert!(d.stale(&d.bounds.clone()).is_none(), "Beim Öffnen bleibt etwas stehen");
        // Stapel auf, einzelne schließen, zurück
        let first = cards(d)[0];
        click(d, Part::Card(first));
        assert!(d.view().unwrap().open.is_some() && cards(d).len() == 5 && entries(d) == 14);
        d.paint();
        let second = cards(d)[1];
        click(d, Part::Close(second));
        assert!(cards(d).len() == 4 && entries(d) == 13 && !d.has_entry(second));
        d.paint();
        click(d, Part::Back);
        assert!(cards(d).len() == 3 && d.view().unwrap().open.is_none());
        // Alle löschen in einem Stapel meint nur ihn.
        click(d, Part::Card(first));
        click(d, Part::Clear);
        assert!(cards(d).len() == 2 && entries(d) == 9 && d.view().unwrap().open.is_none());
        d.paint();
        // Rechtsklick: stumm schalten, und wieder zurück
        let card = d.view().unwrap().card(cards(d)[0]).unwrap();
        let path = d.entry(cards(d)[0]).unwrap().path.clone();
        for (row, muted) in [(1, true), (0, false)] {
            d.to(card.left + 80, card.top + 20);
            d.buttons(2);
            d.buttons(0);
            assert!(d.muting() == Some(cards(d)[0]), "Kein Menü");
            d.paint();
            assert!(d.stale(&d.bounds.clone()).is_none());
            let menu = d.areas_at_bar()[1];
            d.click(menu.left + 30, menu.top + 6 + 28 * row + 14);
            assert!(d.news().is_muted(&path, SystemTime::now().0) == muted && d.has_calendar(), "{row}");
        }
        // Nicht stören: Karte, keine Zahl, Beenden
        click(d, Part::Bell);
        assert!(d.news().is_quiet(SystemTime::now().0) && d.count_text().is_none());
        d.paint();
        click(d, Part::End);
        assert!(!d.news().is_quiet(SystemTime::now().0) && d.count_text().is_some());
        d.close_popup();
        assert!(d.count_text().is_none() && entries(d) == 9, "Gelesenes zählt noch");
        d.paint();
        // Nur mit Tasten: Win+N, durch die Karten, Entf, Eingabe, zurück, Menü, Esc
        let windows_n = |d: &mut Desktop| for (code, down) in [(0x5b, true), (b'N', true), (b'N', false), (0x5b, false)] {
            d.key(Key { code, scan: 1, extended: false, down, c: None, dead: None }, &Keyboard::default());
        };
        windows_n(d);
        assert!(d.has_calendar() && d.chosen_news() == Some(Part::Card(cards(d)[0])) && !d.start.open);
        d.paint();
        press(d, 0x28);
        assert!(d.chosen_news() == Some(Part::Card(cards(d)[1])));
        press(d, 0x0d);
        assert!(d.view().unwrap().open.is_some());
        let before = entries(d);
        press(d, 0x2e);
        assert!(entries(d) == before - 1 && d.chosen_news().is_some());
        press(d, 0x5d);
        assert!(d.muting().is_some());
        d.paint();
        press(d, 0x1b);
        assert!(d.muting().is_none() && d.has_calendar(), "Esc schließt zu viel");
        press(d, 0x08);
        assert!(d.view().unwrap().open.is_none());
        d.paint();
        assert!(d.stale(&d.bounds.clone()).is_none());
        for _ in 0..12 {
            press(d, 0x09);
            assert!(d.has_calendar());
            d.paint();
        }
        press(d, 0x1b);
        assert!(!d.has_calendar());
        // Eine Frage kommt nie hinter die offene Liste.
        d.toggle_news();
        d.paint();
        assert!(d.has_calendar());
    });
    notice::ask("Fenster", crate::power::Kind::Off);
    with(|d| assert!(!d.has_calendar() && d.notices.len() == 1, "Frage liegt hinter den Mitteilungen"));
    notice::unask();
    with(|d| {
        let (place, look) = (d.pointer, d.dock.look);
        // Auf allen Seiten, als Leiste und Dock, mit viel, wenig und nichts darin: Beide Flächen sind ganz zu sehen und überdecken sich nicht.
        for (at, count) in [0, 1, 60].into_iter().enumerate() {
            fill(d, count);
            for (at, side) in [BAR_BOTTOM, BAR_TOP, BAR_LEFT, BAR_RIGHT].into_iter().enumerate().map(|(i, side)| (3 * i + at, side)) {
                if only.is_some_and(|only| only % 12 != at) {
                    continue;
                }
                for more in [0, BAR_DOCK] {
                    if !bar::Look(side | more).is_fine() {
                        continue;
                    }
                    d.set_bar(bar::Look(side | more));
                    d.toggle_calendar();
                    let (work, [calendar, _, news]) = (d.work_on(0), d.areas_at_bar());
                    assert!(calendar.meet(&work) == calendar && news.meet(&work) == news && !news.is_empty() && calendar.meet(&news).is_empty(),
                        "{side} {more:#x} {count}: {calendar:?} {news:?} in {work:?}");
                    let long = d.view().unwrap().long() > d.view().unwrap().content().height();
                    d.scroll_news(1000);
                    let bottom = d.view().unwrap().scroll;
                    assert!((bottom > 0) == long, "{side} {more:#x} {count}: {bottom}");
                    d.scroll_news(-1000);
                    assert!(d.view().unwrap().scroll == 0);
                    d.paint();
                    // Mit dem ganzen Monat bleibt weniger Platz, die Mitteilungen rollen dann oder gehen weg.
                    let title = calendar::title(&calendar, calendar::Page::short());
                    d.click((title.left + title.right) / 2, (title.top + title.bottom) / 2);
                    let [calendar, _, news] = d.areas_at_bar();
                    assert!(calendar.height() == calendar::SIZE.1 && calendar.meet(&work) == calendar && news.meet(&work) == news && calendar.meet(&news).is_empty(), "{side} {more:#x} {count}");
                    d.paint();
                    d.close_popup();
                }
            }
        }
        d.set_bar(look);
        // Jeder sieht nur seine eigenen.
        fill(d, 3);
        let (user, other) = (d.session, 0x7fff_0001);
        d.change_news(other, |news| news.add(paths[0], "geheim", "für jemand anderen", now, true, None));
        assert!(entries(d) == 3 && d.note(other, "auch geheim", "Text", true).is_none() && entries(d) == 3);
        d.session = other;
        assert!(entries(d) == 2 && d.news().entries.iter().all(|own| own.title.contains("geheim")));
        d.session = user;
        d.center.all.remove(&other);
        // Gesperrt steht davon nichts auf dem Bildschirm.
        d.toggle_calendar();
        d.lock(false);
        assert!(!d.has_calendar() && d.notices.is_empty());
        d.lock = None;
        start_over(d);
        d.held = [0; 4];
        d.to(place.0, place.1);
        d.damage(d.bounds);
        d.paint();
    });
    crate::println!("Test Mitteilungen: OK");
}
