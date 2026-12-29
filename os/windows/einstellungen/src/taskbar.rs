// SPDX-License-Identifier: GPL-2.0-or-later
//! Unterseite „Taskleiste und Dock“, die Seite „Darstellung“ und der Abschnitt „Kalender“ unter „Datum und Uhrzeit“. Alles steht in einem Wert, den der Kernel kennt.
//!
//! Am Schreibtisch lässt sich dasselbe per Rechtsklick umstellen. Dann startet der Kernel dieses Programm mit `/merken`.
use crate::{look::{REST, ROW, TITLE}, slider::Moving, wallpaper::NyuSetOption, *};
use nt::{option::*, Status};

#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn CreatePopupMenu() -> u64;
    fn AppendMenuW(menu: u64, flags: u32, number: u64, text: *const u16) -> i32;
    fn TrackPopupMenuEx(menu: u64, flags: u32, x: i32, y: i32, window: u64, beside: *const [i32; 5]) -> i32;
    fn DestroyMenu(menu: u64) -> i32;
    fn ClientToScreen(window: u64, place: *mut Point) -> i32;
}
const KEY: &str = r"Software\NyuOS\Taskleiste";
const VALUE: &str = "Aussehen";
const DOCK: &str = "Dock";
/// Schieberegler: Länge der Bahn und ihre Höhe zum Anfassen
const TRACK: i32 = 150;
const LONG_TRACK: i32 = 260;
const KNOB: i32 = 22;
#[derive(Clone, Copy, PartialEq)]
pub enum Do {
    /// Lage oder Anordnung: welche Bits, und ihr neuer Wert
    Choose(u32, u32),
    /// Ein Bit umschalten
    Toggle(u32),
    /// Ein Bit in den Einstellungen des Docks umschalten
    Dock(u32),
    /// Schieberegler für diese Bits
    Slide(u32),
    /// Zur Schreibweise der Uhrzeit, die steht auf einer anderen Seite.
    Format,
    /// Auswahl, womit die Woche beginnt
    Week,
}
#[derive(Default)]
pub struct Page {
    /// Regler, den die Maus gerade hält
    held: Option<u32>,
    moving: Moving<u32>,
}

/// Was gerade gilt
pub fn look() -> u32 {
    wallpaper::screen()[23] & BAR_ALL
}
pub fn is_twelve() -> bool {
    look() & BAR_TWELVE != 0
}
/// Kurz, wie die Uhr gerade aussieht
pub fn about_clock() -> String {
    let has = |bit: u32| look() & bit != 0;
    let date = if has(BAR_NO_DATE) { ", ohne Datum" } else { "" };
    format!("{}, {} Sekunden{date}", if is_twelve() { "AM und PM" } else { "24 Stunden" }, if has(BAR_SECONDS) { "mit" } else { "ohne" })
}
/// Uhrzeit in einer der beiden Schreibweisen
pub fn time(twelve: bool, hour: u16, minute: u16, second: Option<u16>) -> String {
    let mut text = if twelve { format!("{}:{minute:02}", (hour + 11) % 12 + 1) } else { format!("{hour:02}:{minute:02}") };
    if let Some(second) = second {
        text += &format!(":{second:02}");
    }
    if twelve { text + if hour < 12 { " AM" } else { " PM" } } else { text }
}
fn dock() -> u32 {
    store::number(KEY, DOCK).unwrap_or(DOCK_FIRST)
}
fn height() -> i32 {
    bar_height(look()).unwrap_or(BAR_USUAL)
}
/// Dicke der Leiste, senkrecht ist sie breiter
pub fn thick() -> i32 {
    if look() & BAR_SIDE >= BAR_LEFT { grafik::theme::BAR_WIDE } else { height() }
}
/// Stufe eines Reglers und seine höchste
fn step(bits: u32) -> (i32, i32) {
    if bits == BAR_HEIGHT {
        return (height() - BAR_LOW, BAR_HIGH - BAR_LOW);
    }
    let one = bits & bits.wrapping_neg();
    (((dock() & bits) / one) as i32, if bits == DOCK_SIZE { DOCK_SIZES } else { DOCK_ZOOM_MOST } as i32)
}
fn slide(bits: u32, to: i32) -> Result<(), &'static str> {
    let ((old, most), one) = (step(bits), bits & bits.wrapping_neg());
    let to = to.clamp(0, most);
    if to == old { Ok(()) } else if bits == BAR_HEIGHT { act(Do::Choose(bits, bar_height_bits(BAR_LOW + to))) } else { set(OPTION_DOCK, DOCK, dock() & !bits | to as u32 * one) }
}
fn set(option: u32, name: &str, value: u32) -> Result<(), &'static str> {
    if unsafe { NyuSetOption(option, value) } != Status::SUCCESS {
        return Err("Das lässt sich gerade nicht ändern.");
    }
    if store::set_number(KEY, name, value) { Ok(()) } else { Err("Das gilt jetzt, ließ sich aber nicht merken. Nach dem nächsten Anmelden ist es wieder wie vorher.") }
}
/// Beim Hochfahren und nach dem Anmelden
pub fn start() {
    if let Some(look) = store::number(KEY, VALUE) {
        // Gibt es nur die Höhe nicht, gilt wenigstens der Rest.
        if unsafe { NyuSetOption(OPTION_BAR, look) } != Status::SUCCESS {
            unsafe { NyuSetOption(OPTION_BAR, look & !BAR_HEIGHT) };
        }
    }
    if let Some(set) = store::number(KEY, DOCK) {
        unsafe { NyuSetOption(OPTION_DOCK, set) };
    }
}
/// Merkt sich, was am Schreibtisch umgestellt wurde.
pub fn remember() -> bool {
    store::set_number(KEY, VALUE, look())
}
pub fn act(what: Do) -> Result<(), &'static str> {
    match what {
        Do::Choose(bits, value) => set(OPTION_BAR, VALUE, look() & !bits | value),
        Do::Toggle(bit) => set(OPTION_BAR, VALUE, look() ^ bit),
        Do::Dock(bit) => set(OPTION_DOCK, DOCK, dock() ^ bit),
        Do::Format | Do::Slide(_) | Do::Week => Ok(()),
    }
}

fn whole(client: &Rect, top: i32, height: i32) -> Rect {
    Rect::sized(side(client) + EDGE, top, client.right - side(client) - 2 * EDGE, height)
}
/// Was in einer Zeile der ersten Karte steht. Bilder braucht es nicht, die echte Leiste ändert sich gleich mit.
#[derive(Clone, Copy, PartialEq)]
enum Line {
    /// Auswahl für diese Bits
    Pick(u32),
    /// Regler für die Höhe
    Exact,
    /// Eine Stelle in `DOCKS`
    Dock(usize),
    Hide,
}
struct Parts {
    bar: Vec<(Line, Rect)>,
    clock: Rect,
}
impl Parts {
    fn row(&self, line: Line) -> Option<Rect> {
        self.bar.iter().find(|one| one.0 == line).map(|one| one.1)
    }
    fn card(&self) -> Rect {
        Rect { bottom: self.bar[self.bar.len() - 1].1.bottom, ..self.bar[0].1 }
    }
}
fn parts(client: &Rect, scroll: i32) -> Parts {
    let docked = look() & BAR_DOCK != 0;
    let mut lines = vec![Line::Pick(BAR_DOCK), Line::Pick(BAR_SIDE)];
    if docked {
        // Das Dock hat seine eigene Größe, die Höhe gilt dort nur für die Uhr daneben.
        lines.extend((0..DOCKS.len()).map(Line::Dock));
        lines.push(Line::Pick(BAR_HEIGHT));
    } else {
        lines.extend([Line::Pick(BAR_ORDER), Line::Pick(BAR_HEIGHT), Line::Exact]);
    }
    lines.push(Line::Hide);
    if !docked {
        // Als Einziges davon gilt es auch ohne Dock.
        lines.extend(DOCKS.iter().position(|row| row.0 == DOCK_HOPS).map(Line::Dock));
    }
    let mut at = whole(client, HEAD - scroll, 0);
    let bar = lines.into_iter().map(|line| {
        let tall = match line {
            Line::Pick(bits) if is_low(at.width(), bits) => PICK + 38,
            Line::Dock(at) if !DOCKS[at].2.is_empty() => RULE,
            Line::Hide => RULE,
            _ => PICK,
        };
        at = Rect { top: at.bottom, bottom: at.bottom + tall, ..at };
        (line, at)
    }).collect();
    let clock = whole(client, at.bottom + REST + TITLE, 2 * PICK + RULE);
    Parts { bar, clock }
}
/// Höhe einer Zeile mit einer Auswahl, und der Platz, den ihr Name mindestens bekommt
pub const PICK: i32 = 52;
const NAME: i32 = 150;
fn name_of(bits: u32) -> &'static str {
    match bits {
        BAR_HEIGHT if look() & BAR_DOCK != 0 => "Höhe der Uhr",
        BAR_HEIGHT => "Höhe",
        BAR_DOCK => "Form",
        BAR_SIDE => "Lage am Bildschirm",
        BAR_ORDER => "Anordnung",
        BAR_PACE => "Tempo",
        _ => "Uhrzeit",
    }
}
/// Schalter rechts in der Mitte einer Zeile, egal wie hoch sie ist
fn middle(row: &Rect) -> Rect {
    knob(row).moved(0, (row.height() - RULE) / 2)
}
/// Zeilen der Karte für die Uhr: Sekunden, Datum, Schreibweise
fn clock_rows(card: &Rect) -> [Rect; 3] {
    let row = |at: i32| Rect::sized(card.left, card.top + at * PICK, card.width(), if at < 2 { PICK } else { RULE });
    [row(0), row(1), row(2)]
}
/// Was zur Auswahl steht, mit dem Wert dazu
fn picks(bits: u32) -> Vec<(&'static str, u32)> {
    match bits {
        BAR_HEIGHT => HEIGHTS.map(|(name, height)| (name, bar_height_bits(height))).to_vec(),
        BAR_DOCK => FORMS.to_vec(),
        BAR_SIDE => SIDES.to_vec(),
        BAR_ORDER => orders(look()).to_vec(),
        BAR_PACE => PACES.to_vec(),
        _ => FORMATS.to_vec(),
    }
}
fn widths(bits: u32) -> Vec<i32> {
    picks(bits).iter().map(|pick| (grafik::NORMAL.width(pick.0, 14) + 28).max(64)).collect()
}
/// Steht die Auswahl unter dem Namen, weil daneben kein Platz ist?
fn is_low(width: i32, bits: u32) -> bool {
    width - 2 * TILE_GAP - NAME < widths(bits).iter().sum::<i32>() + 6
}
/// Die Felder einer Auswahl in ihrer Zeile
pub fn pick_items(row: &Rect, bits: u32) -> Vec<(Rect, Action)> {
    let (widths, low) = (widths(bits), is_low(row.width(), bits));
    let (whole, room) = (widths.iter().sum::<i32>(), row.width() - 2 * TILE_GAP - 6);
    let left = if low { row.left + TILE_GAP + 3 } else { row.right - TILE_GAP - 3 - whole };
    // Reicht es selbst dort nicht, werden alle gleich viel schmaler.
    let edge = |at: usize| left + widths[..at].iter().sum::<i32>() * room.min(whole) / whole;
    let top = if low { row.bottom - 40 } else { row.top + (row.height() - 28) / 2 };
    picks(bits).iter().enumerate().map(|(at, pick)| (Rect::new(edge(at), top, edge(at + 1), top + 28), Action::Bar(Do::Choose(bits, pick.1)))).collect()
}
pub unsafe fn paint_pick(app: &App, dc: u64, row: &Rect, bits: u32) {
    let (items, low) = (pick_items(row, bits), is_low(row.width(), bits));
    label(dc, &Rect { bottom: row.top + if low { 46 } else { row.height() }, ..*row }, name_of(bits), "", if low { 0 } else { row.right - TILE_GAP - items[0].0.left + 8 });
    round(dc, &items[0].0.join(&items[items.len() - 1].0).grown(3), CONTROL_RADIUS, color(ELEVATED), color(ELEVATED));
    for ((area, action), (name, value)) in items.into_iter().zip(picks(bits)) {
        app.segment(dc, &area, action, look() & bits == value, name);
    }
}
pub fn bottom(client: &Rect, scroll: i32) -> i32 {
    parts(client, scroll).clock.bottom
}
pub fn knob(row: &Rect) -> Rect {
    Rect::sized(row.right - TILE_GAP - 44, row.top + 18, 44, 24)
}
const SIDES: [(&str, u32); 4] = [("Unten", BAR_BOTTOM), ("Oben", BAR_TOP), ("Links", BAR_LEFT), ("Rechts", BAR_RIGHT)];
fn orders(look: u32) -> [(&'static str, u32); 3] {
    let names = if look & BAR_SIDE >= BAR_LEFT { ["Start oben, Rest mittig", "Alles mittig", "Alles oben"] } else { ["Start links, Rest mittig", "Alles mittig", "Alles links"] };
    [(names[0], BAR_APART), (names[1], BAR_MIDDLE), (names[2], BAR_FIRST)]
}
const HEIGHTS: [(&str, i32); 3] = [("Klein", BAR_LOW), ("Normal", BAR_USUAL), ("Groß", BAR_HIGH)];
const PACES: [(&str, u32); 3] = [("Gemütlich", BAR_PACE_SLOW), ("Normal", 0), ("Flott", BAR_PACE_FAST)];
const FORMATS: [(&str, u32); 2] = [("24 Stunden", 0), ("AM und PM", BAR_TWELVE)];
const FORMS: [(&str, u32); 2] = [("Leiste", 0), ("Dock", BAR_DOCK)];
/// Zeilen für das Dock: was sie umschalten, Name und Erklärung. `DOCK_SIZE` lässt sich nur schieben.
const DOCKS: [(u32, &str, &str); 6] = [(DOCK_SIZE, "Größe", ""), (DOCK_ZOOMS, "Vergrößern unter der Maus", ""), (DOCK_HOPS, "Symbole hüpfen beim Öffnen", ""),
    (DOCK_INTO, "Fenster ins Programmsymbol verkleinern", "Sonst liegen sie neben dem Papierkorb"), (DOCK_RECENT, "Zuletzt benutzte Programme", "Bis zu drei, vor dem Papierkorb"),
    (DOCK_BIN, "Papierkorb am Ende", "")];
/// Kurz, was gerade gilt
pub fn about() -> String {
    let look = look();
    let side = SIDES[(look & BAR_SIDE) as usize].0;
    if look & BAR_DOCK != 0 {
        return format!("Dock, {}", side.to_lowercase());
    }
    let order = match look & BAR_ORDER {
        BAR_APART => "Programme in der Mitte",
        BAR_MIDDLE => "alles in der Mitte",
        _ if look & BAR_SIDE >= BAR_LEFT => "alles am oberen Ende",
        _ => "alles am linken Ende",
    };
    format!("{side}, {order}")
}
/// Bahn eines Reglers samt Platz für den Knopf
fn track(parts: &Parts, bits: u32) -> Option<Rect> {
    let (line, least, long) = match bits {
        BAR_HEIGHT => (Line::Exact, 130, LONG_TRACK),
        DOCK_SIZE => (Line::Dock(0), 60, TRACK),
        _ => (Line::Dock(1), 200, TRACK),
    };
    let row = parts.row(line)?;
    let right = row.right - TILE_GAP - match line { Line::Exact => 49, Line::Dock(0) => 0, _ => 56 };
    let left = (right - long).max(row.left + TILE_GAP + least);
    Some(Rect::sized(left, row.top + (row.height() - KNOB) / 2, right - left, KNOB))
}
pub fn items(client: &Rect, scroll: i32) -> Vec<(Rect, Action)> {
    let parts = parts(client, scroll);
    let mut items = Vec::new();
    for (line, row) in &parts.bar {
        let slider = |bits: u32| track(&parts, bits).map(|area| (area, Action::Bar(Do::Slide(bits))));
        match *line {
            Line::Pick(bits) => items.extend(pick_items(row, bits)),
            Line::Exact => items.extend(slider(BAR_HEIGHT)),
            Line::Dock(0) => items.extend(slider(DOCK_SIZE)),
            Line::Dock(at) => {
                if DOCKS[at].0 == DOCK_ZOOMS && dock() & DOCK_ZOOMS != 0 {
                    items.extend(slider(DOCK_ZOOM));
                }
                items.push((middle(row), Action::Bar(Do::Dock(DOCKS[at].0))));
            }
            Line::Hide => items.push((knob(row), Action::Bar(Do::Toggle(BAR_HIDES)))),
        }
    }
    let [seconds, date, format] = clock_rows(&parts.clock);
    items.extend([(middle(&seconds), Action::Bar(Do::Toggle(BAR_SECONDS))), (middle(&date), Action::Bar(Do::Toggle(BAR_NO_DATE))),
        (Rect::sized(format.right - TILE_GAP - 80, format.top + 14, 80, 32), Action::Bar(Do::Format))]);
    items
}
impl Page {
    pub fn is_held(&self) -> bool {
        self.held.is_some()
    }
    pub fn grab(&mut self, bits: u32, client: &Rect, scroll: i32, x: i32) {
        self.held = Some(bits);
        if let Some(track) = track(&parts(client, scroll), bits) {
            self.moving.grab(bits, x - track.left, track.width(), step(bits));
        }
    }
    pub fn let_go(&mut self) {
        if let Some(bits) = self.held.take() {
            self.moving.let_go(step(bits));
        }
    }
    /// Nächstes Bild des Reglers, der sich bewegt: ob es weitergeht, und was neu zu zeichnen ist
    pub fn advance(&mut self, client: &Rect, scroll: i32) -> (bool, Option<Rect>) {
        let Some(bits) = self.moving.what() else { return (false, None) };
        let changed = self.moving.advance(step(bits), look() & BAR_CALM != 0);
        (self.moving.what().is_some(), track(&parts(client, scroll), bits).filter(|_| changed).map(|area| slider::band(&area)))
    }
    /// Pfeiltasten auf einem Regler. `None`, wenn die Taste nichts damit zu tun hat
    pub fn slide_key(&mut self, client: &Rect, scroll: i32, what: Do, code: u32) -> Option<Result<(), &'static str>> {
        let Do::Slide(bits) = what else { return None };
        let (old, most) = step(bits);
        let result = slide(bits, match code {
            0x25 => old - 1,
            0x27 => old + 1,
            0x24 => 0,
            0x23 => most,
            _ => return None,
        });
        if let Some(track) = track(&parts(client, scroll), bits) {
            self.moving.step(bits, track.width(), old, step(bits));
        }
        Some(result)
    }
    /// Die Maus hält einen Regler und steht bei `x`.
    pub fn drag(&self, client: &Rect, scroll: i32, x: i32) -> Result<(), &'static str> {
        let Some(bits) = self.held else { return Ok(()) };
        let Some(track) = track(&parts(client, scroll), bits) else { return Ok(()) };
        slide(bits, self.moving.value(x - track.left, track.width(), step(bits).1))
    }
    pub unsafe fn paint(&self, app: &App, dc: u64, client: &Rect) {
        let (look, normal) = (look(), GetStockObject(17));
        let parts = parts(client, app.scroll);
        write(dc, app.fonts[1], Rect { top: parts.clock.top - TITLE, bottom: parts.clock.top - 6, ..parts.clock }, INK, "Uhr", LINE);
        card(dc, &parts.card());
        for (at, (kind, row)) in parts.bar.iter().enumerate() {
            if at > 0 {
                line(dc, row);
            }
            match *kind {
                Line::Pick(bits) => paint_pick(app, dc, row, bits),
                Line::Exact => {
                    label(dc, row, "Genau einstellen", "", LONG_TRACK + 65);
                    write(dc, normal, Rect { left: row.right - 60, right: row.right - TILE_GAP, ..*row }, INK, &format!("{}", height()), LINE | 2);
                }
                Line::Dock(at) => {
                    let (bits, name, about) = DOCKS[at];
                    let room = if bits == DOCK_SIZE { TRACK + 16 } else if bits == DOCK_ZOOMS && dock() & DOCK_ZOOMS != 0 { TRACK + 72 } else { 60 };
                    label(dc, row, name, about, room.min(row.width() - 232));
                }
                Line::Hide => label(dc, row, "Automatisch ausblenden", "Kommt zurück, wenn die Maus den Rand berührt", 60),
            }
        }
        card(dc, &parts.clock);
        let rows = [("Uhr mit Sekunden", "", 60), (if bar_is_flat(look) { "Datum neben der Uhr" } else { "Datum unter der Uhr" }, "", 60), ("24 Stunden oder AM und PM", "Gilt überall, steht bei „Datum und Uhrzeit“", 96)];
        for (at, (row, (name, about, room))) in clock_rows(&parts.clock).iter().zip(rows).enumerate() {
            if at > 0 {
                line(dc, row);
            }
            label(dc, row, name, about, room);
        }
        for (area, action) in items(client, app.scroll) {
            match action {
                Action::Bar(Do::Toggle(bit)) => app.switch(dc, &area, action, (look & bit != 0) != (bit == BAR_NO_DATE)),
                Action::Bar(Do::Dock(bit)) => app.switch(dc, &area, action, dock() & bit != 0),
                Action::Bar(Do::Slide(bits)) => {
                    let shown = self.moving.shown(bits, area.width(), step(bits));
                    let band = slider::band(&area);
                    if app.keys && app.focus == action {
                        round(dc, &band, CONTROL_RADIUS, color(SURFACE), color(INK));
                    }
                    // Der Rahmen um den gewählten bleibt stehen.
                    let inner = band.grown(-1);
                    face::drawing(dc, &inner, SURFACE, |canvas| slider::draw(canvas, &area.moved(-inner.left, -inner.top), &shown, SURFACE));
                }
                Action::Bar(Do::Format) => app.button(dc, &area, action, "Öffnen"),
                _ => {}
            }
        }
    }
}
pub unsafe fn line(dc: u64, row: &Rect) {
    fill(dc, &Rect::new(row.left + TILE_GAP, row.top, row.right - TILE_GAP, row.top + 1), color(HAIRLINE));
}

/// Seite „Darstellung“: eine Karte mit der Schreibweise und den Schaltern
fn display_rows(area: &Rect) -> [Rect; 3] {
    let first = Rect { bottom: area.top + PICK + if is_low(area.width(), BAR_TWELVE) { 38 } else { 0 }, ..*area };
    let below = Rect { top: first.bottom, bottom: first.bottom + PICK, ..*area };
    [first, below, below.moved(0, PICK)]
}
pub fn display_height(width: i32) -> i32 {
    display_rows(&Rect::sized(0, 0, width, 0))[2].bottom
}
pub fn display_items(area: &Rect) -> Vec<(Rect, Action)> {
    let [first, seconds, date] = display_rows(area);
    let mut items = pick_items(&first, BAR_TWELVE);
    items.extend([(middle(&seconds), Action::Bar(Do::Toggle(BAR_SECONDS))), (middle(&date), Action::Bar(Do::Toggle(BAR_NO_DATE)))]);
    items
}
pub unsafe fn paint_display(app: &App, dc: u64, area: &Rect) {
    let (look, [first, seconds, date]) = (look(), display_rows(area));
    card(dc, &Rect { bottom: date.bottom, ..first });
    paint_pick(app, dc, &first, BAR_TWELVE);
    line(dc, &seconds);
    line(dc, &date);
    label(dc, &seconds, "Sekunden in der Taskleiste", "", 60);
    label(dc, &date, "Datum in der Taskleiste", "", 60);
    for (area, action) in display_items(area) {
        if let Action::Bar(Do::Toggle(bit)) = action {
            app.switch(dc, &area, action, (look & bit != 0) != (bit == BAR_NO_DATE));
        }
    }
}

/// Womit die Woche beginnen kann, in der Reihenfolge von `BAR_WEEK`
const WEEKS: [&str; 8] = ["Nach Region (empfohlen)", "Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag", "Sonntag"];
/// Höhe des Abschnitts „Kalender“, im schmalen Fenster steht die Auswahl unter dem Text.
pub fn calendar_height(width: i32) -> i32 {
    3 * ROW + if width < 420 { 44 } else { 0 }
}
/// Zeilen für Beginn der Woche, Kalenderwochen und Nachbarmonate
fn calendar_rows(card: &Rect) -> [Rect; 3] {
    let last = Rect { top: card.bottom - ROW, ..*card };
    let weeks = last.moved(0, -ROW);
    [Rect { bottom: weeks.top, ..*card }, weeks, last]
}
fn week() -> &'static str {
    WEEKS[((look() & BAR_WEEK) / BAR_WEEK_ONE) as usize]
}
pub fn calendar_items(card: &Rect) -> Vec<(Rect, Action)> {
    let [start, weeks, beside] = calendar_rows(card);
    let width = grafik::NORMAL.width(week(), 14) + 44;
    let (left, top) = if start.height() == ROW { (start.right - TILE_GAP - width, start.top + 11) } else { (start.left + TILE_GAP, start.top + 53) };
    let small = |row: &Rect| knob(row).moved(0, (ROW - RULE) / 2);
    vec![(Rect::sized(left, top, width, 32), Action::Bar(Do::Week)), (small(&weeks), Action::Bar(Do::Toggle(BAR_NO_WEEKS))), (small(&beside), Action::Bar(Do::Toggle(BAR_NO_BESIDE)))]
}
pub unsafe fn paint_calendar(app: &App, dc: u64, area: &Rect) {
    let (look, rows) = (look(), calendar_rows(area));
    card(dc, area);
    rows[1..].iter().for_each(|row| line(dc, row));
    let about = if look & BAR_WEEK == 0 { format!("Hier ist das {}", WEEKS[1 + first_day(0) as usize]) } else { String::new() };
    label(dc, &Rect { bottom: rows[0].top + ROW, ..rows[0] }, "Woche beginnt am", &about, if rows[0].height() == ROW { 220 } else { 0 });
    label(dc, &rows[1], "Kalenderwochen anzeigen", "Links neben jeder Woche", 60);
    label(dc, &rows[2], "Tage der Nachbarmonate zeigen", "Blass am Anfang und Ende des Monats", 60);
    for (area, action) in calendar_items(area) {
        match action {
            Action::Bar(Do::Toggle(bit)) => app.switch(dc, &area, action, look & bit == 0),
            _ => paint_choice(app, dc, &area, action, week()),
        }
    }
}
/// Feld, das ein Menü öffnet, mit dem Pfeil nach unten
pub unsafe fn paint_choice(app: &App, dc: u64, area: &Rect, action: Action, text: &str) {
    app.button(dc, area, action, "");
    write(dc, GetStockObject(17), Rect { left: area.left + 12, right: area.right - 28, ..*area }, INK, text, LINE);
    let (half, fine) = (grafik::CHEVRON / 2, grafik::CHEVRON_FINE);
    let place = Rect::sized(area.right - 16 - half, area.top + 16 - half, 2 * half, 2 * half);
    NyuDrawPixels(dc, &place, grafik::chevron(&[(-4, -2), (0, 2), (4, -2)], grafik::washed(MUTED, tint())).as_ptr(), fine, fine);
}
/// Fragt mit einem Menü am Feld, womit die Woche beginnen soll.
pub unsafe fn ask_week(window: u64, area: &Rect) -> Option<Do> {
    choose_from(window, area, &WEEKS, Some(((look() & BAR_WEEK) / BAR_WEEK_ONE) as usize)).map(|at| Do::Choose(BAR_WEEK, at as u32 * BAR_WEEK_ONE))
}
/// Ein Menü an diesem Feld. `now` hat einen Haken. Liefert die Stelle des gewählten.
pub unsafe fn choose_from(window: u64, area: &Rect, names: &[&str], now: Option<usize>) -> Option<usize> {
    let menu = CreatePopupMenu();
    for (at, name) in names.iter().enumerate() {
        // MF_CHECKED
        AppendMenuW(menu, if Some(at) == now { 8 } else { 0 }, at as u64 + 1, wide(name).as_ptr());
    }
    let mut place = Point { x: area.left, y: area.top };
    ClientToScreen(window, &mut place);
    // Das Feld bleibt frei, sonst träfe das Loslassen der Maus gleich einen Eintrag.
    let beside = [20, place.x, place.y, place.x + area.width(), place.y + area.height()];
    // TPM_RETURNCMD, TPM_NONOTIFY
    let chosen = TrackPopupMenuEx(menu, 0x180, place.x, beside[4] + 1, window, &beside);
    DestroyMenu(menu);
    (chosen as usize).checked_sub(1).filter(|at| *at < names.len())
}
