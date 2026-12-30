// SPDX-License-Identifier: GPL-2.0-or-later
//! Kalender (SysMonthCal32): so viele Monate, wie hineinpassen. Ein Klick auf den Titel geht zu den Monaten des Jahrs,
//! dann zu den Jahren und Jahrzehnten.
use crate::{common::*, field::*};
use alloc::vec::Vec;
use grafik::{theme, Point, Rect};
use gui::*;
use gui::own_color as color;

/// Stile: fette Tage, mehrere Tage wählen, Kalenderwochen, heute ohne Rahmen, unten kein „Heute“
const DAY_STATE: u32 = 1;
const MULTIPLE: u32 = 2;
const WEEKS: u32 = 4;
const NO_RING: u32 = 8;
const NO_TODAY: u32 = 0x10;
/// Keine Tage aus den Monaten daneben
const NO_TRAILING: u32 = 0x40;

const MARGIN: i32 = 11;
const HEAD: i32 = 28;
const CELL: (i32, i32) = (33, 28);
/// Spalte der Wochen
const WEEK: i32 = 36;
const FOOT: i32 = 33;

/// NMSELCHANGE
#[repr(C)]
struct Selected {
    header: Header,
    range: [Time; 2],
}
/// NMDAYSTATE
#[repr(C)]
struct States {
    header: Header,
    start: Time,
    count: i32,
    states: *mut u32,
}
/// MCHITTESTINFO. Stelle, Blatt, Zeile und Spalte gibt es erst seit Vista.
#[repr(C)]
struct Hit {
    size: u32,
    place: Point,
    part: u32,
    time: Time,
    area: Rect,
    at: [i32; 3],
}

/// NMVIEWCHANGE
#[repr(C)]
struct Changed {
    header: Header,
    old: u32,
    new: u32,
}
/// MCGRIDINFO
#[repr(C)]
struct Grid {
    size: u32,
    part: u32,
    wanted: u32,
    at: [i32; 3],
    selected: i32,
    from: Time,
    to: Time,
    area: Rect,
    name: *mut u16,
    room: usize,
}

/// Ansichten: Tage eines Monats, Monate eines Jahrs, Jahre eines Jahrzehnts, Jahrzehnte eines Jahrhunderts.
/// Jede hat ihre eigene Zählung, ein Kästchen ist ein Blatt der Ansicht darunter.
const MONTH: u32 = 0;
const CENTURY: u32 = 3;
/// Mehr Blätter zeigt er nie.
const MOST_PAGES: i32 = 12;
/// Zwischen zwei Blättern
const GAP: i32 = 20;

/// Nummer des Blatts, auf dem ein Tag steht
fn page_of(view: u32, number: i32) -> i32 {
    let (year, month, _) = parts(number);
    match view {
        MONTH => year * 12 + month - 1,
        1 => year,
        2 => year / 10,
        _ => year / 100,
    }
}
/// Erster Tag eines Blatts, soweit es ihn gibt
fn begin(view: u32, page: i32) -> i32 {
    match view {
        MONTH => day(page.div_euclid(12), page.rem_euclid(12) + 1, 1),
        1 => day(page, 1, 1),
        2 => day(page * 10, 1, 1),
        _ => day(page * 100, 1, 1),
    }
}
/// Blatt im Kästchen `at`. In Jahrzehnt und Jahrhundert gehören das erste und das letzte zu den Nachbarn.
fn cell_page(view: u32, page: i32, at: i32) -> i32 {
    if view == 1 { page * 12 + at } else { page * 10 + at - 1 }
}
fn is_beside(view: u32, at: i32) -> bool {
    view > 1 && (at == 0 || at == 11)
}

struct Calendar {
    /// Irgendein Tag auf dem ersten Blatt
    month: i32,
    view: u32,
    /// So viele Blätter sind zu sehen.
    pages: i32,
    /// Das gewählte Kästchen in den oberen Ansichten enthält diesen Tag.
    at: i32,
    /// Titel, Pfeil oder Kästchen unter der Maus
    hot: Part,
    /// Fester und beweglicher Rand der Auswahl
    chosen: (i32, i32),
    today: Option<i32>,
    range: (Option<i32>, Option<i32>),
    most: i32,
    /// Erster Wochentag, wenn das Programm einen will, und der übliche (LOCALE_IFIRSTDAYOFWEEK)
    first: Option<i32>,
    usual: i32,
    delta: i32,
    colors: [Option<u32>; 6],
    /// Fette Tage: der Monat davor, alle sichtbaren und der danach
    bold: Vec<u32>,
    font: u64,
    dragging: bool,
    /// Unter einem Datumsfeld: kein eigener Rahmen, ein Klick daneben schließt.
    popup: bool,
}
fn usual_day() -> i32 {
    let mut value = 0u32;
    unsafe { GetLocaleInfoW(0x400, 0x2000_100c, (&raw mut value).cast(), 2) };
    value as i32
}
static ALL: Store<Calendar> = Store::new();
fn with<T>(handle: u64, work: impl FnOnce(&mut Calendar) -> T) -> Option<T> {
    ALL.with(handle, work)
}
impl Calendar {
    /// Nummer eines sichtbaren Blatts
    fn page(&self, block: i32) -> i32 {
        page_of(self.view, self.month) + block
    }
    /// Tag oben links auf einem Monat
    fn start(&self, block: i32) -> i32 {
        let one = begin(MONTH, page_of(MONTH, self.month) + block);
        one - (one - self.first.unwrap_or(self.usual)).rem_euclid(7)
    }
    /// Blättert so, dass dieses Blatt das erste ist. Hinter 9999 kommt nichts.
    fn go(&mut self, page: i32) {
        let (least, most) = (page_of(self.view, FIRST), page_of(self.view, LAST));
        self.month = begin(self.view, page.min(most - self.pages + 1).max(least)).max(FIRST);
    }
    /// Blättert nur so weit, dass dieser Tag zu sehen ist.
    fn reveal(&mut self, number: i32) {
        let (page, first) = (page_of(self.view, number), self.page(0));
        if !(first..first + self.pages).contains(&page) {
            self.go(if page < first { page } else { page - self.pages + 1 });
        }
    }
    fn limits(&self) -> (i32, i32) {
        (self.range.0.unwrap_or(FIRST), self.range.1.unwrap_or(LAST))
    }
    /// Liegt in diesem Kästchen ein Tag, den man wählen darf?
    fn allows(&self, page: i32) -> bool {
        let (view, limits) = (self.view - 1, self.limits());
        (page_of(view, limits.0)..=page_of(view, limits.1)).contains(&page)
    }
    fn span(&self) -> (i32, i32) {
        (self.chosen.0.min(self.chosen.1), self.chosen.0.max(self.chosen.1))
    }
}
/// Gehört dieser Tag auf den Monat? Die Tage davor und danach stehen nur am ersten und am letzten Blatt.
fn has_day(style: u32, block: i32, pages: i32, distance: i32) -> bool {
    distance == 0 || style & NO_TRAILING == 0 && if distance < 0 { block == 0 } else { block == pages - 1 }
}
/// Wo alles liegt. Im zu kleinen Feld werden die Kästchen kleiner, im großen stehen mehrere Blätter.
struct Layout {
    left: i32,
    top: i32,
    week: i32,
    cell: (i32, i32),
    /// Blätter nebeneinander und untereinander
    count: (i32, i32),
}
impl Layout {
    fn new(area: &Rect, style: u32) -> Self {
        let week = if style & WEEKS != 0 { WEEK } else { 0 };
        let foot = if style & NO_TODAY != 0 { 0 } else { FOOT };
        let (across, down) = (area.width() - 2 * MARGIN, area.height() - 2 * MARGIN - foot);
        let full = page_size(style);
        let wide = ((across + GAP) / (full.0 + GAP)).clamp(1, MOST_PAGES);
        let high = ((down + GAP) / (full.1 + GAP)).clamp(1, MOST_PAGES / wide);
        let cell = (((across - week) / 7).clamp(16, CELL.0), ((down - HEAD - 4) / 7).clamp(12, CELL.1));
        let mut look = Layout { left: 0, top: 0, week, cell, count: (wide, high) };
        let (width, height) = look.whole();
        (look.left, look.top) = ((across - width).max(0) / 2 + MARGIN, (down - height).max(0) / 2 + MARGIN);
        look
    }
    fn pages(&self) -> i32 {
        self.count.0 * self.count.1
    }
    /// Alle Blätter zusammen
    fn whole(&self) -> (i32, i32) {
        let page = (self.week + 7 * self.cell.0, HEAD + 4 + 7 * self.cell.1);
        (self.count.0 * (page.0 + GAP) - GAP, self.count.1 * (page.1 + GAP) - GAP)
    }
    fn page(&self, block: i32) -> Rect {
        let (width, height) = (self.week + 7 * self.cell.0, HEAD + 4 + 7 * self.cell.1);
        Rect::sized(self.left + block % self.count.0 * (width + GAP), self.top + block / self.count.0 * (height + GAP), width, height)
    }
    fn back(&self) -> Rect {
        Rect::sized(self.left, self.top, HEAD, HEAD)
    }
    fn forward(&self) -> Rect {
        Rect::sized(self.left + self.whole().0 - HEAD, self.top, HEAD, HEAD)
    }
    fn title(&self, block: i32) -> Rect {
        let page = self.page(block);
        Rect { left: page.left + HEAD, right: page.right - HEAD, bottom: page.top + HEAD, ..page }
    }
    /// Zeile 0 sind die Wochentage.
    fn cell(&self, block: i32, column: i32, row: i32) -> Rect {
        let page = self.page(block);
        Rect::sized(page.left + self.week + column * self.cell.0, page.top + HEAD + 4 + row * self.cell.1, self.cell.0, self.cell.1)
    }
    /// Kästchen für Monate, Jahre oder Jahrzehnte, vier in jeder der drei Zeilen
    fn large(&self, block: i32, at: i32) -> Rect {
        let page = self.page(block);
        let (left, top, width, height) = (page.left, page.top + HEAD + 4, page.width(), 7 * self.cell.1);
        let (x, y) = (at % 4, at / 4);
        Rect { left: left + width * x / 4, right: left + width * (x + 1) / 4, top: top + height * y / 3, bottom: top + height * (y + 1) / 3 }
    }
    fn foot(&self) -> Rect {
        let (width, height) = self.whole();
        Rect::sized(self.left, self.top + height + 7, width, FOOT - 7)
    }
}
fn page_size(style: u32) -> (i32, i32) {
    (7 * CELL.0 + if style & WEEKS != 0 { WEEK } else { 0 }, HEAD + 4 + 7 * CELL.1)
}
/// Größe für so viele Blätter, in der nichts schrumpft
fn extent(style: u32, count: (i32, i32)) -> (i32, i32) {
    let page = page_size(style);
    (2 * MARGIN + count.0 * (page.0 + GAP) - GAP,
        2 * MARGIN + count.1 * (page.1 + GAP) - GAP + if style & NO_TODAY != 0 { 0 } else { FOOT })
}
pub fn best(style: u32) -> (i32, i32) {
    extent(style, (1, 1))
}
/// Macht ihn zum Aufklappfenster eines Datumsfelds.
pub unsafe fn open_below(handle: u64) {
    with(handle, |calendar| calendar.popup = true);
    SetCapture(handle);
}
pub fn chosen(handle: u64) -> Option<i32> {
    with(handle, |calendar| calendar.chosen.1)
}
pub fn view(handle: u64) -> u32 {
    with(handle, |calendar| calendar.view).unwrap_or(MONTH)
}

unsafe fn today_of(handle: u64) -> i32 {
    match with(handle, |calendar| calendar.today).flatten() {
        Some(day) => day,
        None => today(),
    }
}
unsafe fn tell(handle: u64, code: i32) {
    let Some((from, to)) = with(handle, |calendar| calendar.span()) else { return };
    notify(handle, code, &mut Selected { header: Header::default(), range: [as_time(from), as_time(to)] });
}
/// Fragt nach fetten Tagen.
unsafe fn ask_states(handle: u64) {
    if style(handle) & DAY_STATE == 0 {
        return;
    }
    let Some((month, count)) = with(handle, |calendar| (begin(MONTH, page_of(MONTH, calendar.month)), calendar.pages + 2)) else { return };
    let mut states = alloc::vec![0u32; count as usize];
    let mut entry = States { header: Header::default(), start: as_time(months_later(month, -1)), count, states: states.as_mut_ptr() };
    notify(handle, -747, &mut entry);
    if !entry.states.is_null() {
        let states = core::slice::from_raw_parts(entry.states, count as usize).to_vec();
        with(handle, |calendar| calendar.bold = states);
    }
}
/// Passt die Zahl der Blätter an die Größe an.
unsafe fn fit(handle: u64) {
    let pages = Layout::new(&size(handle), style(handle)).pages();
    if with(handle, |calendar| {
        let old = core::mem::replace(&mut calendar.pages, pages);
        calendar.go(calendar.page(0));
        old != pages
    }) == Some(true) {
        ask_states(handle);
    }
    repaint(handle);
}
unsafe fn turn(handle: u64, pages: i32) {
    let changed = with(handle, |calendar| {
        let (least, most) = calendar.limits();
        let to = calendar.page(0).saturating_add(pages);
        // Mindestens ein wählbarer Tag muss darin liegen.
        let fits = to + calendar.pages > page_of(calendar.view, least) && to <= page_of(calendar.view, most);
        if fits {
            calendar.go(to);
        }
        fits
    });
    if changed == Some(true) {
        ask_states(handle);
        repaint(handle);
    }
}
/// Blättert mit einem Pfeil: um alles, was zu sehen ist, oder wie es das Programm will.
unsafe fn flip(handle: u64, back: bool) {
    let Some(by) = with(handle, |calendar| if calendar.view == MONTH && calendar.delta > 0 { calendar.delta } else { calendar.pages }) else { return };
    turn(handle, if back { -by } else { by });
}
/// Wechselt die Ansicht. `page` ist das Blatt, das dann zu sehen sein soll.
unsafe fn change_view(handle: u64, to: u32, page: i32) {
    let old = with(handle, |calendar| {
        let old = core::mem::replace(&mut calendar.view, to);
        calendar.go(page);
        // Liegt die Auswahl auf dem Blatt, ist auch ihr Kästchen gewählt.
        let (least, most) = calendar.limits();
        calendar.at = if page_of(to, calendar.chosen.1) == page { calendar.chosen.1 } else { begin(to, page).clamp(least, most) };
        calendar.hot = Part::Outside;
        old
    });
    ask_states(handle);
    repaint(handle);
    if let Some(old) = old.filter(|&old| old != to) {
        notify(handle, -750, &mut Changed { header: Header::default(), old, new: to });
    }
}
/// Eine Ansicht höher, von einem Tag auf dem Blatt aus
unsafe fn rise(handle: u64, from: i32) {
    let to = view(handle) + 1;
    if to <= CENTURY {
        change_view(handle, to, page_of(to, from));
    }
}
/// Öffnet ein Kästchen.
unsafe fn sink(handle: u64, page: i32) {
    if let Some((view, true)) = with(handle, |calendar| (calendar.view, calendar.view > MONTH && calendar.allows(page))) {
        change_view(handle, view - 1, page);
    }
}
/// Wählt einen Tag. `extend` lässt den festen Rand, wo er ist.
unsafe fn choose(handle: u64, to: i32, extend: bool) {
    let multiple = style(handle) & MULTIPLE != 0;
    let Some((moved, changed)) = with(handle, |calendar| {
        let (least, most) = calendar.limits();
        let mut to = to.clamp(least, most);
        let old = calendar.chosen;
        if extend && multiple {
            to = to.clamp(old.0 - calendar.most + 1, old.0 + calendar.most - 1).clamp(least, most);
            calendar.chosen.1 = to;
        } else {
            calendar.chosen = (to, to);
        }
        let first = calendar.page(0);
        calendar.reveal(to);
        (calendar.page(0) != first, calendar.chosen != old)
    }) else {
        return;
    };
    if moved {
        ask_states(handle);
    }
    repaint(handle);
    if changed {
        tell(handle, -749);
    }
}

#[derive(PartialEq, Clone, Copy)]
enum Part {
    Outside,
    Back,
    /// Titel eines Blatts
    Title(i32),
    Back1,
    Forward,
    /// Tag, Blatt und Kästchen darauf
    Day(i32, i32, i32),
    Name(i32, i32),
    Week(i32, i32),
    /// Monat, Jahr oder Jahrzehnt, Blatt und Kästchen darauf
    Large(i32, i32, i32),
    Today,
}
unsafe fn part_at(handle: u64, x: i32, y: i32) -> Part {
    let (area, style) = (size(handle), style(handle));
    if !area.contains(x, y) {
        return Part::Outside;
    }
    let look = Layout::new(&area, style);
    if look.back().contains(x, y) {
        return Part::Back1;
    }
    if look.forward().contains(x, y) {
        return Part::Forward;
    }
    if style & NO_TODAY == 0 && look.foot().contains(x, y) {
        return Part::Today;
    }
    let Some(block) = (0..look.pages()).find(|&block| look.page(block).contains(x, y)) else { return Part::Back };
    if y < look.page(block).top + HEAD {
        return Part::Title(block);
    }
    let Some((view, page, start)) = with(handle, |calendar| (calendar.view, calendar.page(block), calendar.start(block))) else { return Part::Back };
    if view != MONTH {
        let at = (0..12).find(|&at| look.large(block, at).contains(x, y));
        return at.map_or(Part::Back, |at| Part::Large(cell_page(view, page, at), block, at));
    }
    let grid = look.cell(block, 0, 0);
    let (column, row) = ((x - grid.left).div_euclid(look.cell.0), (y - grid.top).div_euclid(look.cell.1));
    match (column, row) {
        (0..=6, 0) => Part::Name(start + column, block),
        (0..=6, 1..=6) => {
            let at = 7 * (row - 1) + column;
            let there = has_day(style, block, look.pages(), page_of(MONTH, start + at) - page);
            if there { Part::Day(start + at, block, at) } else { Part::Back }
        }
        (_, 1..=6) if x < grid.left => Part::Week(start + 7 * (row - 1), block),
        _ => Part::Back,
    }
}

/// Datum in einem Bild wie „MMMM yyyy“
unsafe fn named(number: i32, picture: &str) -> Vec<u16> {
    let mut buffer = [0u16; 80];
    let length = GetDateFormatW(0x400, 0, &as_time(number), wide(picture).as_ptr(), buffer.as_mut_ptr(), 80);
    buffer[..(length - 1).max(0) as usize].to_vec()
}
fn text(words: &str) -> Vec<u16> {
    words.encode_utf16().collect()
}
/// Titel eines Blatts
unsafe fn title(view: u32, page: i32) -> Vec<u16> {
    match view {
        MONTH => named(begin(MONTH, page), "MMMM yyyy"),
        1 => text(&alloc::format!("{page}")),
        _ => {
            let (from, count) = if view == 2 { (page * 10, 10) } else { (page * 100, 100) };
            text(&alloc::format!("{from}–{}", from + count - 1))
        }
    }
}
/// Was im Kästchen einer oberen Ansicht steht
unsafe fn label(view: u32, page: i32) -> Vec<u16> {
    match view {
        1 => named(begin(MONTH, page), "MMM"),
        2 => text(&alloc::format!("{page}")),
        _ => text(&alloc::format!("{}–\n{}", page * 10, page * 10 + 9)),
    }
}

/// Farben und Schrift beim Zeichnen
struct Brush {
    dc: u64,
    /// Fläche, gewöhnlicher Text, leiser Text und Tage der Nachbarmonate
    back: u32,
    ink: u32,
    quiet: u32,
    beside: u32,
    enabled: bool,
}
impl Brush {
    unsafe fn write(&self, place: Rect, words: &[u16], ink: u32) {
        SetTextColor(self.dc, ink);
        if words.contains(&10) {
            // Mehrere Zeilen stehen zusammen in der Mitte.
            let mut size = Rect { bottom: place.top, ..place };
            DrawTextW(self.dc, words.as_ptr(), words.len() as i32, &mut size, 0xc01);
            let top = place.top + (place.height() - size.height()) / 2;
            DrawTextW(self.dc, words.as_ptr(), words.len() as i32, &mut Rect { top, ..place }, 0x801);
        } else {
            DrawTextW(self.dc, words.as_ptr(), words.len() as i32, &mut { place }, 0x825);
        }
    }
    /// Kästchen: gewählt gefüllt, heute umrandet, unter der Maus leicht grau. Liefert die Farbe für den Text.
    unsafe fn mark(&self, place: &Rect, chosen: bool, now: bool, hot: bool, ink: u32) -> u32 {
        let radius = 8.min(place.height() / 2);
        if chosen && self.enabled {
            round(self.dc, place, radius, color(crate::accent()), color(crate::accent()));
            return color(theme::ON_ACCENT);
        }
        if now || hot {
            let back = if hot { color(theme::HAIRLINE) } else { self.back };
            round(self.dc, place, radius, back, if now { color(theme::CONTROL) } else { back });
        }
        ink
    }
}
unsafe fn paint(handle: u64) {
    let mut info = Paint::default();
    let dc = BeginPaint(handle, &mut info);
    let (area, style, now, enabled) = (size(handle), style(handle), today_of(handle), IsWindowEnabled(handle) != 0);
    let state = with(handle, |calendar| (calendar.colors, calendar.font, calendar.popup, calendar.hot, calendar.view));
    if let Some((colors, font, popup, hot, view)) = state {
        let look = Layout::new(&area, style);
        let back = colors[4].unwrap_or(color(theme::SURFACE));
        if popup {
            fill(dc, &area, back);
        } else {
            let focus = GetFocus() == handle;
            fill(dc, &area, colors[0].unwrap_or(color(theme::CANVAS)));
            if focus {
                round(dc, &area, 12, color(crate::accent()), color(crate::accent()));
                round(dc, &area.grown(-2), 10, back, back);
            } else {
                round(dc, &area, 12, back, color(theme::BORDER));
            }
        }
        SetBkMode(dc, 1);
        let old = SelectObject(dc, font);
        let ink = |wanted: u32| if enabled { wanted } else { color(theme::FAINT) };
        let brush = Brush { dc, back, ink: ink(colors[1].unwrap_or(color(theme::INK))), quiet: ink(color(theme::MUTED)),
            beside: ink(colors[5].unwrap_or(color(theme::MUTED))), enabled };
        // Köpfe
        let strong = crate::field::bold(font, 0);
        for block in 0..look.pages() {
            let words = title(view, with(handle, |calendar| calendar.page(block)).unwrap_or(0));
            let place = look.title(block);
            SelectObject(dc, strong);
            if hot == Part::Title(block) && view < CENTURY {
                let half = measure(strong, &words)[0] / 2 + 10;
                let middle = (place.left + place.right) / 2;
                brush.mark(&Rect { left: middle - half, right: middle + half, ..place }, false, false, true, 0);
            }
            brush.write(place, &words, brush.ink);
        }
        SelectObject(dc, font);
        DeleteObject(strong);
        for (place, part, points) in [(look.back(), Part::Back1, [(2, -4), (-2, 0), (2, 4)]), (look.forward(), Part::Forward, [(-2, -4), (2, 0), (-2, 4)])] {
            brush.mark(&place, false, false, hot == part && enabled, 0);
            let arrow = if enabled { theme::MUTED } else { theme::FAINT };
            chevron(dc, place.left + HEAD / 2, place.top + HEAD / 2, &points, arrow);
        }
        for block in 0..look.pages() {
            if view == MONTH { paint_days(handle, &brush, &look, block, style, now) } else { paint_large(handle, &brush, &look, block, now) }
        }
        if style & NO_TODAY == 0 {
            let foot = look.foot();
            fill(dc, &Rect { top: foot.top - 1, bottom: foot.top, ..foot }, color(theme::HAIRLINE));
            brush.write(Rect { top: foot.top + 6, ..foot }, &named(now, "'Heute, 'd. MMMM"), brush.quiet);
        }
        SelectObject(dc, old);
    }
    EndPaint(handle, &info);
}
/// Wochentage, Wochen und Tage eines Monats
unsafe fn paint_days(handle: u64, brush: &Brush, look: &Layout, block: i32, style: u32, now: i32) {
    let Some((start, page, span, limits, bold)) = with(handle, |calendar| {
        (calendar.start(block), calendar.page(block), calendar.span(), calendar.limits(), calendar.bold.clone())
    }) else {
        return;
    };
    for column in 0..7 {
        let name = named(start + column, "ddd");
        brush.write(look.cell(block, column, 0), &name[..name.len().min(2)], brush.quiet);
    }
    let there = |number: i32| has_day(style, block, look.pages(), page_of(MONTH, number) - page);
    if look.week > 0 {
        let grid = look.cell(block, 0, 0);
        fill(brush.dc, &Rect { left: grid.left - 1, right: grid.left, top: grid.top, bottom: look.cell(block, 0, 7).top }, color(theme::HAIRLINE));
        // Eine Zeile ohne Tage hat auch keine Woche.
        for row in (0..6).filter(|row| there(start + 7 * row) || there(start + 7 * row + 6)) {
            let place = Rect { left: look.page(block).left, right: grid.left - 1, ..look.cell(block, 0, row + 1) };
            brush.write(place, &text(&alloc::format!("{}", week(start + 7 * row + 3))), brush.quiet);
        }
    }
    for at in (0..42).filter(|at| there(start + at)) {
        let number = start + at;
        let date = parts(number).2;
        let distance = page_of(MONTH, number) - page;
        let place = look.cell(block, at % 7, at / 7 + 1);
        let ink = match distance {
            _ if !(limits.0..=limits.1).contains(&number) => color(theme::FAINT),
            0 => brush.ink,
            _ => brush.beside,
        };
        let ink = brush.mark(&place, (span.0..=span.1).contains(&number), number == now && style & NO_RING == 0, false, ink);
        let words = text(&alloc::format!("{date}"));
        brush.write(place, &words, ink);
        let state = usize::try_from(block + 1 + distance).ok().and_then(|at| bold.get(at)).copied().unwrap_or(0);
        if state >> (date - 1) & 1 != 0 {
            brush.write(Rect { left: place.left + 1, right: place.right + 1, ..place }, &words, ink);
        }
    }
}
/// Monate, Jahre oder Jahrzehnte
unsafe fn paint_large(handle: u64, brush: &Brush, look: &Layout, block: i32, now: i32) {
    let Some((view, first, at, hot)) = with(handle, |calendar| (calendar.view, calendar.page(block), calendar.at, calendar.hot)) else { return };
    for i in (0..12).filter(|&i| !is_beside(view, i) || block == if i == 0 { 0 } else { look.pages() - 1 }) {
        let page = cell_page(view, first, i);
        if !(page_of(view - 1, FIRST)..=page_of(view - 1, LAST)).contains(&page) {
            continue;
        }
        let allowed = with(handle, |calendar| calendar.allows(page)) == Some(true);
        let ink = if !allowed { color(theme::FAINT) } else if is_beside(view, i) { brush.beside } else { brush.ink };
        let is = |day: i32| page_of(view - 1, day) == page;
        // Die Fläche für die Maus ist größer als das, was gefüllt wird.
        let place = look.large(block, i).grown(-2);
        let spare = (place.height() - 44).max(0) / 2;
        let place = Rect { top: place.top + spare, bottom: place.bottom - spare, ..place };
        // Steht ein Jahr zweimal da, ist es nur auf seinem eigenen Blatt gewählt.
        let chosen = is(at) && !is_beside(view, i);
        let ink = brush.mark(&place, chosen, is(now), hot == Part::Large(page, block, i) && allowed, ink);
        brush.write(place, &label(view, page), ink);
    }
}

unsafe fn press(handle: u64, first: u64, x: i32, y: i32) {
    let popup = with(handle, |calendar| calendar.popup).unwrap_or(false);
    if !popup {
        SetFocus(handle);
    }
    match part_at(handle, x, y) {
        Part::Outside if popup => drop(ReleaseCapture()),
        Part::Back1 => flip(handle, true),
        Part::Forward => flip(handle, false),
        Part::Title(block) => {
            if let Some(from) = with(handle, |calendar| begin(calendar.view, calendar.page(block)).max(FIRST)) {
                rise(handle, from);
            }
        }
        Part::Large(page, ..) => sink(handle, page),
        Part::Today => {
            let now = today_of(handle);
            if view(handle) != MONTH {
                change_view(handle, MONTH, page_of(MONTH, now));
            }
            choose(handle, now, false);
            tell(handle, -746);
        }
        Part::Day(number, ..) => {
            if with(handle, |calendar| !(calendar.limits().0..=calendar.limits().1).contains(&number)) == Some(true) {
                return;
            }
            with(handle, |calendar| calendar.dragging = true);
            if !popup {
                SetCapture(handle);
            }
            choose(handle, number, first & 4 != 0);
        }
        _ => {}
    }
}
unsafe fn key(handle: u64, key: u64) {
    let (shift, control) = (GetKeyState(0x10) < 0, GetKeyState(0x11) < 0);
    let Some((now, at, view)) = with(handle, |calendar| (calendar.chosen.1, calendar.at, calendar.view)) else { return };
    // Strg+Hoch und Strg+Runter wechseln die Ansicht.
    if control && key == 0x26 {
        return rise(handle, if view == MONTH { now } else { at });
    }
    if view != MONTH {
        return if key == 13 || control && key == 0x28 { sink(handle, page_of(view - 1, at)) } else { large_key(handle, key) };
    }
    let (year, month, date) = parts(now);
    let to = match key {
        0x25 => now - 1,
        0x27 => now + 1,
        0x26 => now - 7,
        0x28 => now + 7,
        0x21 => months_later(now, if control { -12 } else { -1 }),
        0x22 => months_later(now, if control { 12 } else { 1 }),
        0x24 => now - date + 1,
        0x23 => now - date + month_length(year, month),
        _ => return,
    };
    choose(handle, to, shift);
    tell(handle, -746);
}
/// Pfeile in den oberen Ansichten: Sie bewegen nur das Kästchen, die Auswahl bleibt.
unsafe fn large_key(handle: u64, key: u64) {
    let first = with(handle, |calendar| calendar.page(0));
    with(handle, |calendar| {
        let view = calendar.view;
        let (now, page) = (page_of(view - 1, calendar.at), page_of(view, calendar.at));
        let count = if view == 1 { 12 } else { 10 };
        let to = match key {
            0x25 => now - 1,
            0x27 => now + 1,
            0x26 => now - 4,
            0x28 => now + 4,
            0x21 => now - count,
            0x22 => now + count,
            0x24 => page * count,
            0x23 => page * count + count - 1,
            _ => return,
        };
        let (least, most) = calendar.limits();
        let to = to.clamp(page_of(view - 1, least), page_of(view - 1, most));
        calendar.at = begin(view - 1, to).clamp(least, most);
        calendar.reveal(calendar.at);
    });
    if with(handle, |calendar| calendar.page(0)) != first {
        ask_states(handle);
    }
    repaint(handle);
}
/// Titel, Pfeile und Kästchen zeigen, dass man sie anklicken kann.
unsafe fn hover(handle: u64, part: Part) {
    let hot = if matches!(part, Part::Title(_) | Part::Back1 | Part::Forward | Part::Large(..)) { part } else { Part::Outside };
    if with(handle, |calendar| core::mem::replace(&mut calendar.hot, hot) != hot) == Some(true) {
        repaint(handle);
        if hot != Part::Outside {
            TrackMouseEvent(&Track { size: size_of::<Track>() as u32, flags: 2, window: handle as nt::Word, time: 0 });
        }
    }
}

/// MCM_GETCALENDARGRIDINFO: Stelle, Zeitraum und Beschriftung eines Teils
unsafe fn grid_info(handle: u64, info: &mut Grid) -> bool {
    let (area, style) = (size(handle), style(handle));
    let look = Layout::new(&area, style);
    let [block, row, column] = info.at;
    let Some((view, page, start, chosen, at)) = with(handle, |calendar| {
        (calendar.view, calendar.page(block.clamp(0, 11)), calendar.start(block.clamp(0, 11)), calendar.span(), calendar.at)
    }) else {
        return false;
    };
    let (columns, rows) = if view == MONTH { (7, 6) } else { (4, 3) };
    let there = info.part < 4 || (0..look.pages()).contains(&block);
    let inside = match info.part {
        7 => (if view == MONTH { -1 } else { 0 }..rows).contains(&row),
        8 => (if view == MONTH { -1 } else { 0 }..rows).contains(&row) && (0..columns).contains(&column),
        part => part < 7,
    };
    if !there || !inside {
        return false;
    }
    let cell = |column: i32, row: i32| if view == MONTH { look.cell(block, column, row + 1) } else { look.large(block, 4 * row + column) };
    let days = |column: i32, row: i32| if view == MONTH {
        (start + 7 * row + column, start + 7 * row + column)
    } else {
        let page = cell_page(view, page, 4 * row + column);
        (begin(view - 1, page), begin(view - 1, page + 1) - 1)
    };
    let all = (begin(view, page), begin(view, page + 1) - 1);
    let join = |a: Rect, b: Rect| Rect { left: a.left, top: a.top, right: b.right, bottom: b.bottom };
    let (place, span, name) = match info.part {
        0 => (area, None, None),
        1 => (look.forward(), None, None),
        2 => (look.back(), None, None),
        3 => (look.foot(), None, None),
        4 => (look.page(block), Some(all), None),
        5 => (look.title(block), None, Some(title(view, page))),
        6 => (join(cell(0, if view == MONTH { -1 } else { 0 }), cell(columns - 1, rows - 1)), Some(all), None),
        7 => (join(cell(0, row), cell(columns - 1, row)), (row >= 0).then(|| (days(0, row).0, days(columns - 1, row).1)), None),
        // Über den Tagen stehen ihre Namen.
        _ if row < 0 => (cell(column, row), None, Some(named(start + column, "ddd").into_iter().take(2).collect())),
        _ if view == MONTH => (cell(column, row), Some(days(column, row)), Some(text(&alloc::format!("{}", parts(days(column, row).0).2)))),
        _ => (cell(column, row), Some(days(column, row)), Some(label(view, cell_page(view, page, 4 * row + column)))),
    };
    if info.wanted & 1 != 0 {
        let Some((from, to)) = span else { return false };
        (info.from, info.to) = (as_time(from.clamp(FIRST, LAST)), as_time(to.clamp(FIRST, LAST)));
    }
    if info.wanted & 2 != 0 {
        info.area = place;
    }
    if info.wanted & 4 != 0 {
        let Some(name) = name else { return false };
        write_text(&name, info.name as u64, info.room, true);
    }
    if info.part == 8 {
        let selected = span.is_some_and(|(from, to)| if view == MONTH { from >= chosen.0 && to <= chosen.1 } else { (from..=to).contains(&at) });
        info.selected = selected.into();
    }
    true
}

unsafe fn read_day(time: i64) -> Option<i32> {
    if time == 0 { None } else { from_time(&(time as *const Time).read()) }
}
unsafe fn write_days(target: i64, days: [i32; 2]) {
    (target as *mut [Time; 2]).write(days.map(as_time));
}
#[bridge::callback]
pub unsafe extern "system" fn proc(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    match message {
        0x81 => {
            let now = today();
            ALL.add(handle, Calendar { month: now, view: MONTH, pages: 1, at: now, hot: Part::Outside, chosen: (now, now), today: None, range: (None, None), most: 7, first: None, usual: usual_day(), delta: 0,
                colors: [None; 6], bold: Vec::new(), font: GetStockObject(17), dragging: false, popup: false });
            drop_border(handle);
            return DefWindowProcW(handle, message, first, second);
        }
        1 => {
            fit(handle);
            ask_states(handle);
        }
        0x82 => {
            ALL.remove(handle);
            return DefWindowProcW(handle, message, first, second);
        }
        0xf => paint(handle),
        0x14 => return 1,
        5 => fit(handle),
        7 | 8 | 0xa => {
            repaint(handle);
            if message == 7 || message == 8 {
                simple(handle, if message == 7 { -7 } else { -8 });
            }
        }
        0x7d => {
            fit(handle);
            ask_states(handle);
        }
        0x30 => {
            with(handle, |calendar| calendar.font = if first == 0 { GetStockObject(17) } else { first });
            repaint(handle);
        }
        0x31 => return with(handle, |calendar| calendar.font as i64).unwrap_or(0),
        // Die Eingabetaste öffnet in den oberen Ansichten ein Kästchen.
        0x87 => return if view(handle) == MONTH { 1 } else { 5 },
        0x100 => key(handle, first),
        0x201 | 0x203 => press(handle, first, low(second), high(second)),
        0x200 if with(handle, |calendar| calendar.dragging) == Some(true) => {
            if let Part::Day(number, ..) = part_at(handle, low(second), high(second)) {
                if style(handle) & MULTIPLE != 0 {
                    choose(handle, number, true);
                }
            }
        }
        0x200 => hover(handle, part_at(handle, low(second), high(second))),
        0x2a3 => hover(handle, Part::Outside),
        0x202 => {
            if with(handle, |calendar| core::mem::take(&mut calendar.dragging)) == Some(true) {
                if with(handle, |calendar| calendar.popup) == Some(false) {
                    ReleaseCapture();
                }
                tell(handle, -746);
            }
        }
        // Verliert ein aufgeklappter Kalender die Maus, ist er fertig.
        0x215 => {
            if with(handle, |calendar| {
                calendar.dragging = false;
                calendar.popup
            }) == Some(true) {
                simple(handle, -16); // NM_RELEASEDCAPTURE
            }
        }
        0x20a => turn(handle, if high(first as i64) > 0 { -1 } else { 1 }),
        _ => return command_of(handle, message, first, second),
    }
    0
}
/// Nachrichten nur für den Kalender (MCM_…)
unsafe fn command_of(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    let multiple = style(handle) & MULTIPLE != 0;
    let word = |low: i32, high: i32| i64::from(low as u32 & 0xffff | (high as u32) << 16);
    match message {
        0x1001 if !multiple => {
            let Some(chosen) = chosen(handle) else { return 0 };
            (second as *mut Time).write(as_time(chosen));
            1
        }
        0x1002 if !multiple => {
            let new = read_day(second);
            set_chosen(handle, new, new)
        }
        0x1003 => with(handle, |calendar| calendar.most.into()).unwrap_or(0),
        0x1004 if multiple && first as i32 > 0 => {
            with(handle, |calendar| calendar.most = (first as i32).min(LAST - FIRST));
            1
        }
        0x1005 if multiple => {
            let Some(span) = with(handle, |calendar| calendar.span()) else { return 0 };
            write_days(second, [span.0, span.1]);
            1
        }
        0x1006 if multiple => set_chosen(handle, read_day(second), read_day(second + 16)),
        // MCM_GETMONTHRANGE: nur die Monate oder alles, was zu sehen ist
        0x1007 => {
            let Some((page, pages, start, end)) = with(handle, |calendar| {
                (page_of(MONTH, calendar.month), calendar.pages, calendar.start(0), calendar.start(calendar.pages - 1) + 41)
            }) else {
                return 0;
            };
            if second != 0 {
                let whole = if first == 0 { [begin(MONTH, page), begin(MONTH, page + pages) - 1] } else { [start, end] };
                write_days(second, whole.map(|number| number.clamp(FIRST, LAST)));
            }
            (if first == 0 { pages } else { pages + 2 }).into()
        }
        0x1008 if style(handle) & DAY_STATE != 0 && Some(first as i32) == with(handle, |calendar| calendar.pages + 2) => {
            let states = core::slice::from_raw_parts(second as *const u32, first as usize).to_vec();
            with(handle, |calendar| calendar.bold = states);
            repaint(handle);
            1
        }
        // MCM_GETMINREQRECT für einen Monat, MCM_SIZERECTTOMIN für alle, die in das Rechteck passen
        0x1009 | 0x101d => {
            let place = &mut *(second as *mut Rect);
            let (corner, count) = if message == 0x1009 { ((0, 0), (1, 1)) } else {
                ((place.left, place.top), Layout::new(place, style(handle)).count)
            };
            let (width, height) = extent(style(handle), count);
            *place = Rect::sized(corner.0, corner.1, width, height);
            1
        }
        // Farben. Der Kopf hat keine eigene Fläche, seine beiden merken wir uns nur.
        0x100a => {
            let old = with(handle, |calendar| calendar.colors.get_mut(first as usize).map(|place| place.replace(second as u32)));
            repaint(handle);
            old.flatten().map_or(-1, |old| old.map_or_else(|| usual(first), i64::from))
        }
        0x100b => with(handle, |calendar| calendar.colors.get(first as usize).copied()).flatten()
            .map_or(-1, |own| own.map_or_else(|| usual(first), i64::from)),
        0x100c => {
            let new = read_day(second);
            with(handle, |calendar| calendar.today = new);
            repaint(handle);
            0
        }
        0x100d => {
            (second as *mut Time).write(as_time(today_of(handle)));
            1
        }
        0x100e => {
            // Ältere Programme geben eine kürzere Beschreibung.
            let hit = second as *mut Hit;
            let place = (*hit).place;
            let look = Layout::new(&size(handle), style(handle));
            let month = |block: i32| with(handle, |calendar| page_of(MONTH, calendar.month) + block).unwrap_or(0);
            let none = (Rect::default(), [0; 3]);
            let (part, time, (area, at)) = match part_at(handle, place.x, place.y) {
                Part::Outside => (0, None, none),
                Part::Back => (0x10_0000, None, none),
                Part::Title(block) => {
                    let from = with(handle, |calendar| begin(calendar.view, calendar.page(block)).max(FIRST));
                    (0x1_0001, from, (look.title(block), [block, 0, 0]))
                }
                Part::Back1 => (0x201_0003, None, (look.back(), [0; 3])),
                Part::Forward => (0x101_0003, None, (look.forward(), [0; 3])),
                Part::Today => (0x3_0000, Some(today_of(handle)), (look.foot(), [0; 3])),
                Part::Name(day, block) => (0x2_0002, Some(day), (Rect::default(), [block, -1, 0])),
                Part::Week(day, block) => (0x2_0003, Some(day), (Rect::default(), [block, 0, -1])),
                Part::Day(day, block, at) => {
                    let beside = page_of(MONTH, day) - month(block);
                    let part = if beside < 0 { 0x202_0001 } else if beside > 0 { 0x102_0001 } else { 0x2_0001 };
                    (part, Some(day), (look.cell(block, at % 7, at / 7 + 1), [block, at / 7, at % 7]))
                }
                Part::Large(page, block, at) => {
                    let from = begin(view(handle) - 1, page).clamp(FIRST, LAST);
                    (0x2_0001, Some(from), (look.large(block, at), [block, at / 4, at % 4]))
                }
            };
            (*hit).part = part;
            if let Some(day) = time {
                (*hit).time = as_time(day);
            }
            if (*hit).size as usize >= size_of::<Hit>() {
                ((*hit).area, (*hit).at) = (area, at);
            }
            part.into()
        }
        // Erster Tag der Woche, oben steht, ob er vom Programm kommt.
        0x100f | 0x1010 => {
            let old = with(handle, |calendar| {
                let old = (calendar.first.unwrap_or(calendar.usual), calendar.first.is_some());
                if message == 0x100f {
                    calendar.first = u8::try_from(second).ok().filter(|day| *day < 7).map(i32::from);
                }
                old
            }).unwrap_or_default();
            repaint(handle);
            word(old.0, old.1.into())
        }
        0x1011 => {
            let Some((least, most)) = with(handle, |calendar| calendar.range) else { return 0 };
            (second as *mut [Time; 2]).write([least, most].map(|day| day.map_or([0; 8], as_time)));
            i64::from(least.is_some()) | i64::from(most.is_some()) << 1
        }
        0x1012 => {
            let read = |bit: u64, at: i64| if first & bit != 0 { read_day(second + at).map(Some) } else { Some(None) };
            let (Some(least), Some(most)) = (read(1, 0), read(2, 16)) else { return 0 };
            if least.zip(most).is_some_and(|(least, most)| least > most) {
                return 0;
            }
            with(handle, |calendar| {
                calendar.range = (least, most);
                let limits = calendar.limits();
                let inside = |day: i32| day.clamp(limits.0, limits.1);
                calendar.chosen = (inside(calendar.chosen.0), inside(calendar.chosen.1));
                calendar.at = inside(calendar.at);
                let month = inside(calendar.month);
                calendar.reveal(month);
            });
            repaint(handle);
            1
        }
        0x1013 => with(handle, |calendar| calendar.delta.into()).unwrap_or(0),
        0x1014 => with(handle, |calendar| core::mem::replace(&mut calendar.delta, (first as i32).clamp(0, 1200)).into()).unwrap_or(0),
        0x1015 => (7 * CELL.0).into(),
        0x1016 => view(handle).into(),
        0x1017 => with(handle, |calendar| calendar.pages.into()).unwrap_or(1),
        0x1018 if second != 0 && *(second as *const u32) as usize >= size_of::<Grid>() => grid_info(handle, &mut *(second as *mut Grid)).into(),
        // Andere Kalender als den gregorianischen und eigene Ränder gibt es nicht.
        0x101b => 1,
        0x1020 if (0..=i64::from(CENTURY)).contains(&second) => {
            let to = second as u32;
            if let Some((old, from)) = with(handle, |calendar| (calendar.view, if calendar.view == MONTH { calendar.month } else { calendar.at })) {
                if old != to {
                    change_view(handle, to, page_of(to, from));
                }
            }
            1
        }
        0x2005 | 0x2006 => 1,
        0x1001..=0x1020 => 0,
        _ => DefWindowProcW(handle, message, first, second),
    }
}
fn usual(which: u64) -> i64 {
    color([theme::CANVAS, theme::INK, theme::SURFACE, theme::INK, theme::SURFACE, theme::MUTED][which as usize % 6]).into()
}
/// Setzt die Auswahl ohne Meldung an das Programm.
unsafe fn set_chosen(handle: u64, from: Option<i32>, to: Option<i32>) -> i64 {
    let (Some(from), Some(to)) = (from, to) else { return 0 };
    let done = with(handle, |calendar| {
        let (least, most) = calendar.limits();
        let fits = (least..=most).contains(&from) && (least..=most).contains(&to) && (to - from).abs() < calendar.most.max(1);
        if fits {
            calendar.chosen = (from.min(to), from.max(to));
            calendar.at = to;
            calendar.reveal(to);
        }
        fits
    }) == Some(true);
    ask_states(handle);
    repaint(handle);
    done.into()
}
