// SPDX-License-Identifier: GPL-2.0-or-later
//! Der Kalender hinter der Uhr: Uhrzeit, Datum und darunter ein Monat, zwölf Monate oder zwölf Jahre
use super::{bar::time_text, paint::{field, plate}, popup::Spot, *};
use grafik::{pane::Inks, sign::{self, sign}, Canvas, Color, Font, BOLD, NORMAL};
use nt::option::*;

pub const DAYS: [&str; 7] = ["Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag", "Sonntag"];
pub const MONTHS: [&str; 12] = ["Januar", "Februar", "März", "April", "Mai", "Juni", "Juli", "August", "September", "Oktober", "November", "Dezember"];
const SHORT: [&str; 12] = ["Jan", "Feb", "März", "Apr", "Mai", "Juni", "Juli", "Aug", "Sep", "Okt", "Nov", "Dez"];
pub const SIZE: (i32, i32) = (404, 400);
/// Höhe mit nur zwei Wochen, so geht er auf.
const SHORT_HEIGHT: i32 = 138;
/// Abstand zur Leiste und zu den Mitteilungen darüber
pub const AWAY: i32 = 10;
const PAD: i32 = 18;
/// Platz für alle Spalten zusammen
const INNER: i32 = SIZE.0 - 2 * PAD;
const ROW: i32 = 36;
/// Mitte der Zeile mit den Namen der Tage, darunter kommen die Wochen.
const NAMES: i32 = 149;
/// Oberkante, Höhe und Abstand der Felder für Monate und Jahre
const CELLS: (i32, i32, i32) = (133, 52, 8);
const TIME_SIZE: i32 = 26;
const HEAD_SIZE: i32 = 16;
const DAY: u64 = 864_000_000_000;
/// So viele Tage zeigt ein Monat immer, damit die Karte beim Blättern gleich groß bleibt.
const SHOWN: u64 = 42;
/// Erstes und letztes Jahr
const YEARS: (u32, u32) = (1700, 2999);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum View {
    Days,
    Months,
    Years,
}
/// Was der Kalender gerade zeigt. Monate zählen durch ab dem Jahr 0, Tage ab dem 1.1.1601.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Page {
    pub view: View,
    month: u32,
    /// Hier stehen die Tasten, im gezeigten Monat. Einen kürzeren überragt er höchstens.
    day: u32,
    /// Zu sehen ist das erst, wenn jemand Tasten benutzt.
    keys: bool,
    /// Nur zwei Wochen, ab der mit diesem Tag
    short: Option<u64>,
}
fn day_of(year: u32, month: u32, day: u32) -> u64 {
    SystemTime::from_parts([year, month, day, 0, 0, 0]).0 / DAY
}
fn date(day: u64) -> [u32; 3] {
    let [year, month, day, ..] = SystemTime(day * DAY).parts();
    [year, month, day]
}
impl Page {
    pub fn now() -> Self {
        Self::at(date(SystemTime::now().local().0 / DAY))
    }
    /// So geht er auf: diese Woche und die nächste.
    pub fn short() -> Self {
        let today = SystemTime::now().local().0 / DAY;
        Page { short: Some(today), ..Self::at(date(today)) }
    }
    pub fn is_short(self) -> bool {
        self.short.is_some()
    }
    pub fn height(self) -> i32 {
        if self.is_short() { SHORT_HEIGHT } else { SIZE.1 }
    }
    fn at([year, month, day]: [u32; 3]) -> Self {
        Page { view: View::Days, month: year * 12 + month - 1, day, keys: false, short: None }
    }
    fn first(self) -> u64 {
        day_of(self.month / 12, self.month % 12 + 1, 1)
    }
    fn length(self) -> u32 {
        (Page { month: self.month + 1, ..self }.first() - self.first()) as u32
    }
    /// Blättert um so viele Monate, bis an die Grenzen.
    fn moved(self, by: i32) -> Self {
        Page { month: self.month.saturating_add_signed(by).clamp(YEARS.0 * 12, YEARS.1 * 12 + 11), ..self }
    }
    /// Zurück oder weiter: ein Monat, ein Jahr oder zwölf Jahre
    pub fn turned(self, on: bool) -> Self {
        if let Some(day) = self.short {
            let day = if on { day + 14 } else { day - 14 }.clamp(day_of(YEARS.0, 1, 1), day_of(YEARS.1, 12, 1));
            return Page { short: Some(day), keys: self.keys, ..Self::at(date(day)) };
        }
        let by = match self.view {
            View::Days => 1,
            View::Months => 12,
            View::Years => 144,
        };
        self.moved(if on { by } else { -by })
    }
    /// Von den zwei Wochen zum ganzen Monat, vom Monat zum Jahr und von dort zu den Jahren
    pub fn risen(self) -> Self {
        if self.is_short() {
            return Page { short: None, ..self };
        }
        Page { view: if self.view == View::Days { View::Months } else { View::Years }, ..self }
    }
    fn sunk(self) -> Self {
        Page { view: if self.view == View::Years { View::Months } else { View::Days }, ..self }
    }
    /// Monat oder Jahr in einem Feld, wenn es das gibt
    fn cell(self, at: usize) -> Option<Self> {
        let year = self.month / 12;
        let month = match self.view {
            View::Days => return None,
            View::Months => year * 12 + at as u32,
            View::Years => (year / 12 * 12 + at as u32) * 12 + self.month % 12,
        };
        (at < 12 && (YEARS.0..=YEARS.1).contains(&(month / 12))).then_some(Page { month, ..self })
    }
    /// Ein Feld wurde gewählt.
    pub fn opened(self, at: usize) -> Self {
        self.cell(at).map_or(self, Self::sunk)
    }
    /// Feld, auf dem die Tasten stehen
    fn cursor(self) -> usize {
        (if self.view == View::Months { self.month } else { self.month / 12 }) as usize % 12
    }
    /// Der Benutzer ist mit Tasten unterwegs.
    pub fn by_keys(self) -> Self {
        Page { keys: true, ..self }
    }
    /// Tasten wie im Kalender von Windows: Pfeile gehen von Feld zu Feld, Bild auf und ab blättern, mit Strg gleich um ein Jahr, Pos1 und
    /// Ende gehen zum ersten und letzten Feld. Strg+Hoch und Strg+Runter wechseln die Ansicht. `None`: Diese Taste gibt es hier nicht.
    pub fn pressed(self, code: u8, control: bool) -> Option<Self> {
        // Tasten gehen durch den ganzen Monat.
        let page = Page { short: None, ..self.by_keys() };
        let days = self.view == View::Days;
        Some(match code {
            0x26 if control => page.risen(),
            0x28 if control => page.sunk(),
            0x0d | 0x20 if self.keys && !days => page.sunk(),
            0x21 | 0x22 if control && days => page.moved(if code == 0x22 { 12 } else { -12 }),
            0x21 | 0x22 => page.turned(code == 0x22),
            0x24 if days => Page { day: 1, ..page },
            0x23 if days => Page { day: 31, ..page },
            0x25..=0x28 if days => {
                let now = self.first() + u64::from(self.day.min(self.length())) - 1;
                let to = now.saturating_add_signed([-1, -7, 1, 7][usize::from(code) - 0x25]);
                Page { view: self.view, keys: true, ..Self::at(date(to.clamp(day_of(YEARS.0, 1, 1), day_of(YEARS.1, 12, 31)))) }
            }
            // Am Rand des Bereichs fehlen Felder.
            0x24 => (0..12).find_map(|at| page.cell(at))?,
            0x23 => (0..12).rev().find_map(|at| page.cell(at))?,
            0x25..=0x28 => page.moved([-1, -3, 1, 3][usize::from(code) - 0x25] * if self.view == View::Years { 12 } else { 1 }),
            _ => return None,
        })
    }
    fn title(self) -> String {
        let year = self.month / 12;
        match self.view {
            View::Days => alloc::format!("{} {year}", MONTHS[self.month as usize % 12]),
            View::Months => alloc::format!("{year}"),
            View::Years => alloc::format!("{} – {}", (year / 12 * 12).max(YEARS.0), (year / 12 * 12 + 11).min(YEARS.1)),
        }
    }
}
/// Beginn der Woche, in der dieser Tag liegt. `start` ist ihr erster Tag, Montag ist 0. Auch der 1.1.1601 war ein Montag.
fn week_start(day: u64, start: u32) -> u64 {
    day - (day + 7 - u64::from(start)) % 7
}
/// Kalenderwoche, die an diesem Tag beginnt. Sie gehört zu dem Jahr, in dem die meisten ihrer Tage liegen, also ihr vierter.
///
/// Beginnt sie am Montag, ist das ISO 8601. Auch Windows zählt so, egal womit die Woche beginnt: Dort bestimmt allein die Region die
/// erste Woche (`LOCALE_IFIRSTWEEKOFYEAR`), und in Deutschland ist es mit 2 die erste mit mindestens vier Tagen im neuen Jahr.
fn week(start: u64) -> u64 {
    let middle = start + 3;
    (middle - day_of(date(middle)[0], 1, 1)) / 7 + 1
}
/// Mit Montag vorn, wie in Deutschland üblich
pub fn week_of(now: SystemTime) -> u64 {
    week(week_start(now.0 / DAY, 0))
}
pub fn long_date(now: SystemTime) -> String {
    let [_, month, day, ..] = now.parts();
    alloc::format!("{}, {day}. {}", DAYS[(now.0 / DAY % 7) as usize], MONTHS[month as usize - 1])
}
/// Zurück und weiter
pub fn arrows(area: &Rect, page: Page) -> [Rect; 2] {
    if page.is_short() {
        return [60, 36].map(|from| Rect::sized(area.right - from, area.top + 9, 24, 28));
    }
    [62, 30].map(|from| Rect::sized(area.right - PAD - from, area.top + 98, 28, 28))
}
pub fn today(area: &Rect) -> Rect {
    let width = NORMAL.width(TODAY, TEXT_SIZE) + 22;
    Rect::sized(area.right - PAD - 62 - 4 - width, area.top + 98, width, 28)
}
const TODAY: &str = "Heute";
/// Überschrift, ein Klick führt eine Ansicht höher
pub fn title(area: &Rect, page: Page) -> Rect {
    if page.is_short() {
        return Rect::sized(area.left + 11, area.top + 9, BOLD.width(&page.title(), HEAD_SIZE) + 16, 28);
    }
    Rect::sized(area.left + PAD - 8, area.top + 98, BOLD.width(&page.title(), TEXT_SIZE) + 16, 28)
}
/// Feld für einen Monat oder ein Jahr
pub fn cell(area: &Rect, at: usize) -> Rect {
    let ((top, height, gap), at) = (CELLS, at as i32);
    let left = |column: i32| area.left + PAD + column * (INNER + gap) / 3;
    Rect { right: left(at % 3 + 1) - gap, ..Rect::sized(left(at % 3), area.top + top + at / 3 * (height + gap), 0, height) }
}
pub fn spot(area: &Rect, page: Page, x: i32, y: i32) -> Option<Spot> {
    if let Some(at) = arrows(area, page).iter().position(|arrow| arrow.contains(x, y)) {
        return Some(Spot::Turn(at == 1));
    }
    if page.is_short() {
        return title(area, page).contains(x, y).then_some(Spot::Title);
    }
    if today(area).contains(x, y) {
        return Some(Spot::Today);
    }
    if page.view != View::Years && title(area, page).contains(x, y) {
        return Some(Spot::Title);
    }
    (0..12).find(|&at| page.cell(at).is_some() && cell(area, at).contains(x, y)).map(Spot::Cell)
}
/// Hier stehen Uhrzeit und Datum.
pub fn time_area(area: &Rect) -> Rect {
    Rect::sized(area.left + 8, area.top + 8, area.width() - 16, 70)
}
/// Mit Tab kommt man auch zu den Knöpfen, danach zu den Mitteilungen (`more`) und wieder ins Raster (`None`).
pub fn next(page: Page, now: Option<Spot>, back: bool, more: &[Spot]) -> Option<Spot> {
    // Über den Jahren kommt nichts mehr, und bei zwei Wochen fehlt der Knopf für heute.
    let fits = |spot: &Option<Spot>| match spot {
        Some(Spot::Title) => page.view != View::Years,
        Some(Spot::Today) => !page.is_short(),
        _ => true,
    };
    let own = [None, Some(Spot::Title), Some(Spot::Today), Some(Spot::Turn(false)), Some(Spot::Turn(true))];
    let all: Vec<Option<Spot>> = own.into_iter().filter(fits).chain(more.iter().copied().map(Some)).collect();
    let at = all.iter().position(|spot| *spot == now).unwrap_or(0);
    all[(at + if back { all.len() - 1 } else { 1 }) % all.len()]
}
fn centered(canvas: &mut Canvas, cache: &mut TextCache, place: &Rect, font: &'static Font, size: i32, text: &str, color: Color) {
    canvas.text(cache, font, size, place.left + (place.width() - font.width(text, size)) / 2, place.top + (place.height() - font.line(size)) / 2, text, color);
}
/// Zwei Wochen und darüber nur der Monat
#[allow(clippy::too_many_arguments)]
fn short_into(desktop: &Desktop, canvas: &mut Canvas, cache: &mut TextCache, area: &Rect, page: Page, from: u64, chosen: Option<Spot>, inks: Inks) {
    let today = SystemTime(desktop.second * 10_000_000).local().0 / DAY;
    // Um den Knopf, auf dem die Tasten stehen, ist ein Ring, denn hier gibt es kein Feld, das ihn hätte.
    let button = |canvas: &mut Canvas, place: &Rect, spot: Spot| if chosen == Some(spot) {
        plate(canvas, place, 6, inks.hover);
        if page.keys {
            field(canvas, place, 6, 2, (inks.ink, 255), (inks.ink, 0));
        }
    };
    let head = title(area, page);
    button(canvas, &head, Spot::Title);
    canvas.text(cache, &BOLD, HEAD_SIZE, head.left + 8, head.top + (head.height() - BOLD.line(HEAD_SIZE)) / 2, &page.title(), inks.ink);
    for (on, arrow) in [false, true].into_iter().zip(arrows(area, page)) {
        button(canvas, &arrow, Spot::Turn(on));
        sign(canvas, if on { sign::FORWARD } else { sign::BACK }, arrow.left + 4, arrow.top + 6, 16, inks.ink);
    }
    let (accent, on_accent) = desktop.mark_inks(&inks);
    let first = week_start(from, first_day(desktop.dock.look.0));
    let place = |column: u64, middle: i32| Rect::sized(area.left + (SIZE.0 - 7 * 54) / 2 + column as i32 * 54, area.top + middle - 14, 54, 28);
    for at in 0..7 {
        centered(canvas, cache, &place(at, 55), &NORMAL, 12, &DAYS[((first + at) % 7) as usize][..2], inks.second);
    }
    for at in 0..14 {
        let (day, place) = (first + at, place(at % 7, 83 + 28 * (at / 7) as i32));
        let is_today = day == today;
        if is_today {
            canvas.pill(&place, accent);
        }
        let font = if is_today { &BOLD } else { &NORMAL };
        centered(canvas, cache, &place, font, TEXT_SIZE, &alloc::format!("{}", date(day)[2]), if is_today { on_accent } else { inks.ink });
    }
}
pub fn calendar_into(desktop: &Desktop, canvas: &mut Canvas, cache: &mut TextCache, area: &Rect, page: Page, chosen: Option<Spot>, inks: Inks) {
    if let Some(from) = page.short {
        return short_into(desktop, canvas, cache, area, page, from, chosen, inks);
    }
    let (now, look, left) = (SystemTime(desktop.second * 10_000_000).local(), desktop.dock.look, area.left + PAD);
    let today = now.0 / DAY;
    let [year, month, _] = date(today);
    canvas.steady_text(cache, &BOLD, TIME_SIZE, left, area.top + 35 - BOLD.line(TIME_SIZE) / 2, &time_text(now, true, look.has(BAR_TWELVE)), inks.ink);
    canvas.text(cache, &NORMAL, TEXT_SIZE, left, area.top + 61 - NORMAL.line(TEXT_SIZE) / 2, &alloc::format!("{} {year}", long_date(now)), inks.second);
    plate(canvas, &Rect::sized(left, area.top + 85, INNER, 1), 0, inks.hair);

    let head = title(area, page);
    if chosen == Some(Spot::Title) && page.view != View::Years {
        plate(canvas, &head, 6, inks.hover);
    }
    canvas.text(cache, &BOLD, TEXT_SIZE, head.left + 8, head.top + (head.height() - BOLD.line(TEXT_SIZE)) / 2, &page.title(), inks.ink);
    let button = self::today(area);
    field(canvas, &button, 6, 1, inks.edge, if chosen == Some(Spot::Today) { inks.hover } else { inks.field });
    canvas.text(cache, &NORMAL, TEXT_SIZE, button.left + 11, button.top + (button.height() - NORMAL.line(TEXT_SIZE)) / 2, TODAY, inks.ink);
    for (on, arrow) in [false, true].into_iter().zip(arrows(area, page)) {
        if chosen == Some(Spot::Turn(on)) {
            plate(canvas, &arrow, 6, inks.hover);
        }
        sign(canvas, if on { sign::FORWARD } else { sign::BACK }, arrow.left + 5, arrow.top + 5, 18, inks.ink);
    }
    let (accent, on_accent) = desktop.mark_inks(&inks);
    // Heute ist gefüllt. Wo die Tasten stehen, ist ein Ring: 2 stark, 2 Abstand.
    let mark = |canvas: &mut Canvas, cache: &mut TextCache, place: &Rect, radius: i32, text: &str, is_today: bool, hot: bool, ring: bool, color| {
        if ring {
            field(canvas, place, radius, 2, (inks.ink, 255), inks.field);
        }
        let (inner, radius) = if ring { (place.grown(-4), radius - 4) } else { (*place, radius) };
        if is_today || hot {
            plate(canvas, &inner, radius, if is_today { (accent, 255) } else { inks.hover });
        }
        centered(canvas, cache, place, if is_today { &BOLD } else { &NORMAL }, TEXT_SIZE, text, if is_today { on_accent } else { color });
    };
    // Ein Feld mit den Tasten gibt es nur, solange keiner der Knöpfe oben gewählt ist.
    let keys = page.keys && !matches!(chosen, Some(Spot::Title | Spot::Today | Spot::Turn(_)));
    if page.view != View::Days {
        let current = year * 12 + month - 1;
        for (at, one) in (0..12).filter_map(|at| Some((at, page.cell(at)?))) {
            let (text, is_today) = match page.view {
                View::Months => (SHORT[at].into(), one.month == current),
                _ => (alloc::format!("{}", one.month / 12), one.month / 12 == year),
            };
            mark(canvas, cache, &cell(area, at), 8, &text, is_today, chosen == Some(Spot::Cell(at)), keys && at == page.cursor(), inks.ink);
        }
        return;
    }
    let (start, weeks, beside) = (first_day(look.0), !look.has(BAR_NO_WEEKS), !look.has(BAR_NO_BESIDE));
    let columns = 7 + i32::from(weeks);
    let place = |column: i32, y: i32| {
        let edge = |column: i32| left + column * INNER / columns;
        let middle = (edge(column) + edge(column + 1)) / 2;
        Rect::sized(middle - 16, area.top + y - 16, 32, 32)
    };
    let (from, length) = (page.first(), u64::from(page.length()));
    let (first, inside) = (week_start(from, start), from..from + length);
    let mut small = |place: Rect, text: &str| centered(canvas, cache, &place, &NORMAL, 12, text, inks.second);
    let row = |day: u64| NAMES + ROW * (1 + (day - first) as i32 / 7);
    if weeks {
        small(place(0, NAMES), "KW");
        for monday in (first..first + SHOWN).step_by(7).filter(|&day| beside || day < inside.end) {
            small(place(0, row(monday)), &alloc::format!("{}", week(monday)));
        }
    }
    let column = |day: u64| columns - 7 + ((day - first) % 7) as i32;
    (first..first + 7).for_each(|day| small(place(column(day), NAMES), &DAYS[(day % 7) as usize][..2]));
    for day in (first..first + SHOWN).filter(|day| beside || inside.contains(day)) {
        let number = date(day)[2];
        let own = inside.contains(&day);
        let ring = keys && own && number == page.day.min(length as u32);
        mark(canvas, cache, &place(column(day), row(day)), 16, &alloc::format!("{number}"), day == today, false, ring, if own { inks.ink } else { inks.faint });
    }
}

#[cfg(feature = "selftest")]
pub fn test() {
    let day = |(year, month, day)| day_of(year, month, day);
    let numbered = |at, start| week(week_start(day(at), start));
    // Grenzfälle aus der Norm
    for (at, wanted) in [((2026, 12, 24), 52), ((2026, 12, 31), 53), ((2027, 1, 1), 53), ((2027, 1, 4), 1), ((2024, 12, 30), 1), ((2021, 1, 3), 53), ((2023, 1, 1), 52),
        ((2020, 12, 31), 53), ((2024, 2, 29), 9), ((2000, 2, 29), 9), ((1900, 2, 28), 9), ((1900, 3, 1), 9)] {
        assert!(numbered(at, 0) == wanted, "{at:?}: {}", numbered(at, 0));
    }
    // Mit anderem Beginn, abgelesen am Kalender von Windows 11 und aus der Doku zu `CalendarWeekRule.FirstFourDayWeek`
    for (at, start, wanted) in [((2013, 1, 5), 6, 1), ((2013, 1, 6), 6, 2), ((2012, 12, 30), 6, 1), ((2010, 1, 2), 6, 52), ((2010, 1, 3), 6, 1),
        ((2026, 12, 27), 6, 52), ((2027, 1, 2), 6, 52), ((2027, 1, 3), 6, 1), ((2027, 1, 1), 5, 52), ((2027, 1, 2), 5, 1),
        ((2025, 12, 31), 6, 53), ((2026, 1, 4), 6, 1), ((2024, 12, 31), 2, 52), ((2025, 1, 1), 2, 1)] {
        assert!(numbered(at, start) == wanted, "{at:?} ab {start}: {}", numbered(at, start));
    }
    // Mit jedem Beginn folgt eine Woche auf die andere, vier Tage davon entscheiden, und nach 52 oder 53 kommt die 1.
    for start in 0..7 {
        let mut last = 0;
        for at in (week_start(day((1999, 12, 20)), start)..day((2101, 1, 1))).step_by(7) {
            let (number, years) = (week(at), [0, 3, 6].map(|more| date(at + more)[0]));
            assert!(at % 7 == u64::from(start) && (last == 0 || number == last + 1 || number == 1 && last >= 52) && number <= 53, "{at} ab {start}: {last}, {number}");
            assert!((number == 1) == (years[1] != date(at - 4)[0]), "{at} ab {start}: {number}");
            last = number;
        }
    }
    let at = |year, month, day| Page::at([year, month, day]);
    let month = at(2026, 12, 24);
    assert!(date(week_start(month.first(), 0)) == [2026, 11, 30] && date(week_start(month.first(), 6)) == [2026, 11, 29] && date(week_start(month.first(), 1)) == [2026, 12, 1]);
    assert!(month.turned(true) == at(2027, 1, 24) && month.turned(true).turned(false) == month);
    // Schaltjahre, auch die vollen Jahrhunderte
    for (year, days) in [(2024, 29), (2025, 28), (2000, 29), (1900, 28), (2100, 28)] {
        assert!(at(year, 2, 1).length() == days && at(year, 12, 1).length() == 31, "{year}");
    }
    // Ansichten hinauf und hinunter
    let (months, years) = (month.risen(), month.risen().risen());
    assert!(months.title() == "2026" && years.title() == "2016 – 2027" && years.risen() == years && month.title() == "Dezember 2026");
    assert!(months.turned(true).title() == "2027" && years.turned(false).title() == "2004 – 2015");
    assert!(years.opened(0).title() == "2016" && years.opened(0).opened(1).title() == "Februar 2016" && month.opened(3) == month);
    // Am Rand des Bereichs geht es nicht weiter, und Felder dahinter gibt es nicht.
    let (first, last) = (at(1700, 1, 1), at(2999, 12, 31));
    assert!(first.turned(false) == first && last.turned(true) == last && last.risen().turned(true) == last.risen());
    let first_years = first.risen().risen();
    assert!(first_years.title() == "1700 – 1703" && first_years.cell(7).is_none() && first_years.cell(8).is_some() && first_years.opened(0) == first_years);
    assert!(last.risen().risen().title() == "2988 – 2999" && last.risen().risen().cell(11).is_some());
    let press = |page: Page, codes: &[u8], control| codes.iter().fold(page, |page, &code| page.pressed(code, control).unwrap_or(page));
    assert!(press(first, &[0x25, 0x26], false) == Page { keys: true, ..first } && press(last, &[0x27, 0x28], false) == Page { keys: true, ..last });
    // Tasten, je Ansicht
    let named = |page: Page| (page.month / 12, page.month % 12 + 1, page.day.min(page.length()));
    assert!(named(press(month, &[0x28], false)) == (2026, 12, 31) && named(press(month, &[0x28, 0x27], false)) == (2027, 1, 1) && named(press(month, &[0x24], false)) == (2026, 12, 1));
    assert!(named(press(at(2024, 1, 31), &[0x22], false)) == (2024, 2, 29) && named(press(at(2024, 2, 1), &[0x23], false)) == (2024, 2, 29));
    assert!(named(press(at(2024, 2, 29), &[0x22], true)) == (2025, 2, 28) && named(press(at(2024, 3, 1), &[0x25], false)) == (2024, 2, 29));
    assert!(press(month, &[0x26], true).view == View::Months && press(month, &[0x26, 0x26, 0x26, 0x28], true).view == View::Months && month.pressed(0x0d, false).is_none());
    assert!(named(press(months, &[0x24, 0x28, 0x27, 0x0d], false)) == (2026, 5, 24) && named(press(months, &[0x27, 0x23], false)) == (2027, 12, 24));
    assert!(named(press(years, &[0x26, 0x0d], false)) == (2023, 12, 24) && named(press(first_years, &[0x23, 0x24], false)).0 == 1700);
    let around = (0..5).scan(None, |now, _| { *now = next(month, *now, false, &[]); Some(*now) }).collect::<Vec<_>>();
    assert!(around[0] == Some(Spot::Title) && around[4].is_none() && next(years, None, false, &[]) == Some(Spot::Today) && next(years, Some(Spot::Today), true, &[]).is_none());
    // Zwei Wochen: Blättern geht um beide weiter, die Überschrift führt zum ganzen Monat, danach kommen die Mitteilungen.
    let short = Page { short: Some(day((2026, 12, 24))), ..month };
    assert!(short.turned(true).title() == "Januar 2027" && short.turned(true).turned(false) == short && short.risen() == month && short.height() < month.height());
    assert!(short.pressed(0x22, false) == Some(month.turned(true).by_keys()) && next(short, Some(Spot::Title), false, &[]) == Some(Spot::Turn(false)));
    assert!(next(short, Some(Spot::Turn(true)), false, &[Spot::Eye(1)]) == Some(Spot::Eye(1)) && next(short, Some(Spot::Eye(1)), false, &[Spot::Eye(1)]).is_none()
        && next(short, None, true, &[Spot::Eye(1)]) == Some(Spot::Eye(1)));
    assert!([Page { short: Some(day((1700, 1, 1))), ..month }.turned(false), Page { short: Some(day((2999, 12, 1))), ..month }.turned(true)].iter().all(|page| page.is_short()));
    // Jeder Knopf und jedes Feld ist genau dort zu treffen, wo er steht.
    let area = Rect::sized(10, 20, SIZE.0, SIZE.1);
    let hit = |page, place: Rect| spot(&area, page, (place.left + place.right) / 2, (place.top + place.bottom) / 2);
    assert!(hit(month, title(&area, month)) == Some(Spot::Title) && hit(years, title(&area, years)).is_none() && hit(years, today(&area)) == Some(Spot::Today));
    assert!((0..12).all(|at| hit(years, cell(&area, at)) == Some(Spot::Cell(at)) && hit(month, cell(&area, at)).is_none() && cell(&area, at).meet(&area) == cell(&area, at)));
    let small = Rect::sized(10, 20, SIZE.0, SHORT_HEIGHT);
    let hit_short = |place: Rect| spot(&small, short, (place.left + place.right) / 2, (place.top + place.bottom) / 2);
    assert!(hit_short(title(&small, short)) == Some(Spot::Title) && [0, 1].iter().all(|&at| hit_short(arrows(&small, short)[at]) == Some(Spot::Turn(at == 1))));
    assert!((0..12).filter(|&at| hit(first_years, cell(&area, at)).is_some()).count() == 4);
    assert!((0..8).all(|week| first_day(week << 10) == week.saturating_sub(1)));
    assert!(long_date(SystemTime::from_parts([2026, 12, 24, 5, 0, 0])) == "Donnerstag, 24. Dezember");
}
