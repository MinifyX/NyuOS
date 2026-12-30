// SPDX-License-Identifier: GPL-2.0-or-later
//! Feld für Datum oder Uhrzeit (SysDateTimePick32), mit Kalender zum Aufklappen oder Pfeilen
use crate::{calendar, common::*, field::*};
use alloc::{string::String, vec::Vec};
use grafik::{theme, Rect};
use gui::*;
use gui::own_color as color;

/// Stile: Pfeile statt Kalender, Häkchen für „kein Datum“, eigene Texte, Kalender rechts bündig
const ARROWS: u32 = 1;
const OPTIONAL: u32 = 2;
/// Mit F2 tippt man frei, das Programm versteht den Text.
const FREE: u32 = 0x10;
const RIGHT: u32 = 0x20;

const PADDING: i32 = 10;
/// Platz für den Winkel oder die Pfeile rechts
const BUTTON: i32 = 28;

/// NMDATETIMECHANGE
#[repr(C)]
struct Changed {
    header: Header,
    none: u32,
    time: Time,
}
/// NMDATETIMEFORMATW
#[repr(C)]
struct Format {
    header: Header,
    picture: *const u16,
    time: Time,
    shown: *const u16,
    buffer: [u16; 64],
}
/// NMDATETIMEWMKEYDOWNW
#[repr(C)]
struct Key {
    header: Header,
    key: i32,
    picture: *const u16,
    time: Time,
}

/// NMDATETIMESTRINGW
#[repr(C)]
struct Typed {
    header: Header,
    text: *const u16,
    time: Time,
    none: u32,
}

/// Ein Stück des Felds: ein Zeichen wie `d` und wie oft es steht, oder fester Text
#[derive(Clone, PartialEq)]
enum Piece {
    Value(u8, usize),
    /// Das zeigt und ändert das Programm (`X`).
    Own(usize),
    Text(String),
}
struct Picker {
    time: Time,
    none: bool,
    range: (Option<Time>, Option<Time>),
    pieces: Vec<Piece>,
    /// Gewähltes Stück, das Häkchen ist `None`.
    at: Option<usize>,
    /// Getippte Ziffern, die noch nicht gelten
    typed: String,
    font: u64,
    /// Aufgeklappt: Rahmen und Kalender darin
    open: (u64, u64),
    calendar_font: u64,
    calendar_style: u32,
    colors: [Option<u32>; 6],
    /// Gedrückter Pfeil
    pressed: i32,
    /// Textfeld zum freien Tippen und seine alte Funktion
    edit: (u64, i64),
}
static ALL: Store<Picker> = Store::new();
fn with<T>(handle: u64, work: impl FnOnce(&mut Picker) -> T) -> Option<T> {
    ALL.with(handle, work)
}

/// Bild wie `dd.MM.yyyy` oder `HH' Uhr'`
fn pieces(picture: &str) -> Vec<Piece> {
    let mut all: Vec<Piece> = Vec::new();
    let mut quoted = false;
    let mut rest = picture.chars().peekable();
    while let Some(c) = rest.next() {
        if c == '\'' {
            // Zwei hintereinander sind im Text eines.
            if !(quoted && rest.peek() == Some(&'\'')) {
                quoted = !quoted;
                continue;
            }
            rest.next();
        } else if !quoted && "dMyhHmstX".contains(c) {
            match all.last_mut() {
                Some(Piece::Value(kind, count)) if *kind == c as u8 => *count += 1,
                Some(Piece::Own(count)) if c == 'X' => *count += 1,
                _ => all.push(if c == 'X' { Piece::Own(1) } else { Piece::Value(c as u8, 1) }),
            }
            continue;
        }
        match all.last_mut() {
            Some(Piece::Text(text)) => text.push(c),
            _ => all.push(Piece::Text(c.into())),
        }
    }
    all
}
/// LOCALE_ITIME als Zahl: 0 heißt zwölf Stunden
fn twelve() -> bool {
    let mut value = 1u32;
    unsafe { GetLocaleInfoW(0x400, 0x2000_0023, (&raw mut value).cast(), 2) };
    value == 0
}
fn usual(style: u32) -> &'static str {
    match style & 0xc {
        8 if twelve() => "h:mm:ss tt",
        8 => "HH:mm:ss",
        4 => "dddd, d. MMMM yyyy",
        _ => "dd.MM.yyyy",
    }
}
/// Wochentage zeigt das Feld nur an.
fn editable(piece: &Piece) -> bool {
    match piece {
        Piece::Value(kind, count) => *kind != b'd' || *count < 3,
        Piece::Own(_) => true,
        Piece::Text(_) => false,
    }
}
impl Picker {
    fn first(&self) -> Option<usize> {
        self.pieces.iter().position(editable)
    }
    /// Das nächste Stück in einer Richtung, am Rand geht es drüben weiter.
    fn next(&self, back: bool, optional: bool) -> Option<usize> {
        let mut stops: Vec<Option<usize>> = if optional { alloc::vec![None] } else { Vec::new() };
        if !self.none {
            stops.extend((0..self.pieces.len()).filter(|&at| editable(&self.pieces[at])).map(Some));
        }
        let count = stops.len();
        let now = stops.iter().position(|stop| *stop == self.at)?;
        stops[(now + if back { count - 1 } else { 1 }) % count]
    }
    /// Kleinster und größter Wert, und der jetzige
    fn value(&self, kind: u8) -> (i32, i32, i32) {
        let time = self.time.map(i32::from);
        match kind {
            b'd' => (1, month_length(time[0], time[1]), time[3]),
            b'M' => (1, 12, time[1]),
            b'y' => (1601, 9999, time[0]),
            b'h' => (1, 12, (time[4] + 11) % 12 + 1),
            b'H' => (0, 23, time[4]),
            b'm' => (0, 59, time[5]),
            b's' => (0, 59, time[6]),
            _ => (0, 1, time[4] / 12),
        }
    }
    fn with_value(&self, kind: u8, value: i32) -> Time {
        let mut time = self.time;
        let (mut year, mut month, mut date) = (i32::from(time[0]), i32::from(time[1]), i32::from(time[3]));
        match kind {
            b'd' => date = value,
            b'M' => month = value,
            b'y' => year = value,
            b'h' => time[4] = time[4] / 12 * 12 + value as u16 % 12,
            b'H' => time[4] = value as u16,
            b'm' => time[5] = value as u16,
            b's' => time[6] = value as u16,
            _ => time[4] = time[4] % 12 + 12 * value as u16,
        }
        // Am 31. den Monat zu wechseln geht zum letzten Tag, den er hat.
        put_day(&mut time, day(year, month, date.min(month_length(year, month))));
        time
    }
    fn inside(&self, time: Time) -> Time {
        match self.range {
            (Some(least), _) if order(&time) < order(&least) => least,
            (_, Some(most)) if order(&time) > order(&most) => most,
            _ => time,
        }
    }
}
/// Zum Vergleichen, ohne den Wochentag
fn order(time: &Time) -> [u16; 7] {
    [time[0], time[1], time[3], time[4], time[5], time[6], time[7]]
}
fn valid(time: &Time) -> bool {
    from_time(time).is_some() && time[4] < 24 && time[5] < 60 && time[6] < 60 && time[7] < 1000
}
unsafe fn read_time(from: i64) -> Option<Time> {
    if from == 0 {
        return None;
    }
    let mut time = Some((from as *const Time).read()).filter(valid)?;
    // Den Wochentag füllen viele Programme nicht aus.
    let day = from_time(&time)?;
    put_day(&mut time, day);
    Some(time)
}

/// Texte aller Stücke, wie sie dastehen
unsafe fn labels(handle: u64) -> Vec<Vec<u16>> {
    let Some((pieces, time, at, typed)) = with(handle, |picker| (picker.pieces.clone(), picker.time, picker.at, picker.typed.clone()))
        else { return Vec::new() };
    let mut all = Vec::new();
    for (i, piece) in pieces.iter().enumerate() {
        all.push(match piece {
            Piece::Value(..) if at == Some(i) && !typed.is_empty() => typed.encode_utf16().collect(),
            // Hierzulande gibt es dafür keine Zeichen, ohne sie ist die Zeit aber nicht eindeutig.
            Piece::Value(b't', count) => if time[4] < 12 { "AM" } else { "PM" }.encode_utf16().take(*count).collect(),
            Piece::Value(kind, count) => {
                let picture: Vec<u16> = core::iter::repeat_n(u16::from(*kind), *count).chain([0]).collect();
                let mut buffer = [0u16; 80];
                let length = GetDateFormatW(0x400, 0, &time, picture.as_ptr(), buffer.as_mut_ptr(), 80);
                buffer[..(length - 1).max(0) as usize].to_vec()
            }
            Piece::Own(count) => {
                let picture: Vec<u16> = core::iter::repeat_n(u16::from(b'X'), *count).chain([0]).collect();
                let mut entry = Format { header: Header::default(), picture: picture.as_ptr(), time, shown: core::ptr::null(), buffer: [0; 64] };
                entry.shown = entry.buffer.as_ptr();
                notify(handle, -743, &mut entry);
                read_text(entry.shown as u64, true)
            }
            Piece::Text(text) => text.encode_utf16().collect(),
        });
    }
    all
}
unsafe fn button(handle: u64) -> Rect {
    let area = size(handle);
    Rect { left: area.right - BUTTON, ..area }
}
/// Wo der Text beginnt, hinter dem Häkchen
unsafe fn start(handle: u64) -> i32 {
    PADDING + if style(handle) & OPTIONAL != 0 { 24 } else { 0 }
}
unsafe fn tell(handle: u64) {
    if let Some((none, time)) = with(handle, |picker| (picker.none, picker.time)) {
        notify(handle, -759, &mut Changed { header: Header::default(), none: none.into(), time: if none { [0; 8] } else { time } });
    }
}
unsafe fn set(handle: u64, time: Time) {
    let changed = with(handle, |picker| {
        let new = picker.inside(time);
        picker.typed.clear();
        core::mem::replace(&mut picker.time, new) != new
    });
    repaint(handle);
    if changed == Some(true) {
        tell(handle);
    }
}
/// Übernimmt getippte Ziffern, wenn sie einen Wert ergeben.
unsafe fn take(handle: u64) {
    let new = with(handle, |picker| {
        let typed = core::mem::take(&mut picker.typed);
        let Some(Piece::Value(kind, _)) = picker.at.and_then(|at| picker.pieces.get(at)) else { return None };
        let mut value: i32 = typed.parse().ok()?;
        if *kind == b'y' && typed.len() < 3 {
            value += if value < 50 { 2000 } else { 1900 };
        }
        // Beim Tag zählt der Monat, der gerade dasteht.
        let (least, most, _) = picker.value(*kind);
        (least..=most).contains(&value).then(|| picker.with_value(*kind, value))
    }).flatten();
    repaint(handle);
    if let Some(time) = new {
        set(handle, time);
    }
}
unsafe fn go(handle: u64, to: Option<usize>) {
    take(handle);
    with(handle, |picker| picker.at = to);
    repaint(handle);
}
unsafe fn step(handle: u64, by: i32) {
    take(handle);
    let time = with(handle, |picker| {
        if picker.none {
            return None;
        }
        // Ohne gewähltes Stück zählt das erste.
        let at = picker.at.or(picker.first())?;
        picker.at = Some(at);
        let Piece::Value(kind, _) = picker.pieces[at] else { return None };
        let (least, most, now) = picker.value(kind);
        let next = if now + by > most { least } else if now + by < least { most } else { now + by };
        Some(picker.with_value(kind, next))
    }).flatten();
    if let Some(time) = time {
        set(handle, time);
    }
}
unsafe fn toggle(handle: u64) {
    with(handle, |picker| {
        picker.none = !picker.none;
        picker.typed.clear();
        picker.at = None;
    });
    repaint(handle);
    tell(handle);
}
unsafe fn typed(handle: u64, unit: u16) {
    let c = char::from_u32(unit.into()).unwrap_or(' ');
    let full = with(handle, |picker| {
        let at = picker.at?;
        let Some(Piece::Value(kind, _)) = picker.pieces.get(at) else { return None };
        if *kind == b't' {
            let late = match c.to_ascii_lowercase() { 'a' => 0, 'p' => 1, _ => return None };
            return Some((Some(picker.with_value(b't', late)), false));
        }
        if !c.is_ascii_digit() {
            // Ein Trennzeichen geht weiter, sobald etwas getippt ist.
            return Some((None, ".:/,- ".contains(c) && !picker.typed.is_empty()));
        }
        let most = if *kind == b'y' { 4 } else { 2 };
        if picker.typed.len() >= most {
            picker.typed.clear();
        }
        picker.typed.push(c);
        Some((None, false))
    }).flatten();
    match full {
        Some((Some(time), _)) => set(handle, time),
        Some((None, true)) => go(handle, with(handle, |picker| picker.next(false, false)).flatten()),
        _ => {}
    }
    // Voll ist es übernommen, das Stück bleibt gewählt.
    let done = with(handle, |picker| match picker.at.and_then(|at| picker.pieces.get(at)) {
        Some(Piece::Value(kind, _)) => picker.typed.len() == if *kind == b'y' { 4 } else { 2 },
        _ => false,
    });
    if done == Some(true) {
        take(handle);
    }
    repaint(handle);
}
unsafe fn key(handle: u64, key: u64) {
    let optional = style(handle) & OPTIONAL != 0;
    let Some((calendar, at)) = with(handle, |picker| (picker.open.1, picker.at)) else { return };
    let alt = GetKeyState(0x12) < 0;
    if key == 0x73 || alt && matches!(key, 0x26 | 0x28) {
        return if calendar != 0 { close(handle, false) } else { open(handle) };
    }
    if calendar != 0 {
        match key {
            // In der Ansicht der Monate oder Jahre wählt die Eingabetaste dort.
            13 if calendar::view(calendar) > 0 => drop(SendMessageW(calendar, 0x100, key, 0)),
            13 => close(handle, true),
            27 => close(handle, false),
            _ => drop(SendMessageW(calendar, 0x100, key, 0)),
        }
        return;
    }
    if key == 0x71 && style(handle) & FREE != 0 {
        return start_edit(handle);
    }
    // Eigene Stücke bekommt das Programm, es antwortet mit einer neuen Zeit.
    let own = with(handle, |picker| match at.and_then(|at| picker.pieces.get(at)) {
        Some(Piece::Own(count)) => Some((*count, picker.time)),
        _ => None,
    }).flatten();
    if let Some((count, time)) = own.filter(|_| !matches!(key, 0x25 | 0x27)) {
        let picture: Vec<u16> = core::iter::repeat_n(u16::from(b'X'), count).chain([0]).collect();
        let mut entry = Key { header: Header::default(), key: key as i32, picture: picture.as_ptr(), time };
        notify(handle, -744, &mut entry);
        if valid(&entry.time) {
            set(handle, entry.time);
        }
        return;
    }
    match key {
        0x25 | 0x27 => {
            let to = with(handle, |picker| {
                if picker.at.is_none() && !optional { picker.first() } else { picker.next(key == 0x25, optional) }
            }).flatten();
            go(handle, to);
        }
        0x26 | 0x6b => step(handle, 1),
        0x28 | 0x6d => step(handle, -1),
        0x24 | 0x23 => {
            take(handle);
            let time = with(handle, |picker| match at.and_then(|at| picker.pieces.get(at)) {
                Some(Piece::Value(kind, _)) if !picker.none => {
                    let (least, most, _) = picker.value(*kind);
                    Some(picker.with_value(*kind, if key == 0x24 { least } else { most }))
                }
                _ => None,
            }).flatten();
            if let Some(time) = time {
                set(handle, time);
            }
        }
        8 => {
            with(handle, |picker| picker.typed.pop());
            repaint(handle);
        }
        0x20 if at.is_none() && optional => toggle(handle),
        _ => {}
    }
}

// ---- Frei tippen ----

unsafe fn start_edit(handle: u64) {
    take(handle);
    let text: Vec<u16> = labels(handle).concat().into_iter().chain([0]).collect();
    let (area, left) = (size(handle), start(handle));
    let font = with(handle, |picker| picker.font).unwrap_or(0);
    let edit = CreateWindowExW(0, wide("Edit").as_ptr(), text.as_ptr(), 0x5000_0080, left, 3, (area.right - BUTTON - left).max(20),
        (area.height() - 6).max(1), handle, 1, 0, 0);
    if edit == 0 {
        return;
    }
    let old = SetWindowLongPtrW(edit, -4, edit_proc as *const () as i64);
    with(handle, |picker| picker.edit = (edit, old));
    SendMessageW(edit, 0x30, font, 0);
    // Sein eigener Rand geht ab, damit der Text nicht springt.
    let margin = SendMessageW(edit, 0xd4, 0, 0) as i32 & 0xffff;
    SetWindowPos(edit, 0, left - margin, 3, (area.right - BUTTON - left + margin).max(20), (area.height() - 6).max(1), 0x14);
    SetFocus(edit);
    SendMessageW(edit, 0xb1, 0, -1);
    repaint(handle);
}
/// Das Programm macht aus dem Text ein Datum. Versteht es ihn nicht, bleibt das alte.
unsafe fn finish_edit(handle: u64, keep: bool) {
    let Some((edit, time)) = with(handle, |picker| (core::mem::take(&mut picker.edit).0, picker.time)).filter(|open| open.0 != 0) else { return };
    let text: Vec<u16> = window_text(edit).into_iter().chain([0]).collect();
    DestroyWindow(edit);
    repaint(handle);
    if !keep {
        return;
    }
    let mut entry = Typed { header: Header::default(), text: text.as_ptr(), time, none: 0 };
    notify(handle, -745, &mut entry);
    if entry.none == 1 && style(handle) & OPTIONAL != 0 {
        if with(handle, |picker| core::mem::replace(&mut picker.none, true)) == Some(false) {
            tell(handle);
        }
    } else if let Some(time) = read_time(&entry.time as *const Time as i64) {
        let was_none = with(handle, |picker| core::mem::take(&mut picker.none)) == Some(true);
        let old = with(handle, |picker| picker.time);
        set(handle, time);
        if was_none && with(handle, |picker| picker.time) == old {
            tell(handle);
        }
    }
    repaint(handle);
}
#[bridge::callback]
unsafe extern "system" fn edit_proc(edit: u64, message: u32, first: u64, second: i64) -> i64 {
    let field = GetParent(edit);
    let Some(old) = with(field, |picker| picker.edit.1).filter(|&old| old != 0) else { return DefWindowProcW(edit, message, first, second) };
    match (message, first) {
        (0x87, _) => return 4 | CallWindowProcW(old, edit, message, first, second), // Eingabe und Esc gehören dem Feld
        (0x100, 13 | 27) => {
            finish_edit(field, first == 13);
            SetFocus(field);
            return 0;
        }
        (0x102, 13 | 27) => return 0,
        (8, _) => {
            let result = CallWindowProcW(old, edit, message, first, second);
            finish_edit(field, true);
            return result;
        }
        _ => {}
    }
    CallWindowProcW(old, edit, message, first, second)
}

// ---- Kalender ----

#[bridge::callback]
unsafe extern "system" fn popup_proc(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    let field = GetWindowLongPtrW(handle, -21) as u64;
    match message {
        0xf => {
            let mut info = Paint::default();
            let dc = BeginPaint(handle, &mut info);
            let area = size(handle);
            fill(dc, &area, color(theme::BORDER));
            fill(dc, &area.grown(-1), color(theme::SURFACE));
            EndPaint(handle, &info);
        }
        0x14 => return 1,
        0x4e => match (*(second as *const Header)).about().1 {
            -746 => {
                // Mit den Tasten blättert man erst, die Maus wählt gleich.
                if !KEYS.load(core::sync::atomic::Ordering::Relaxed) {
                    close(field, true);
                }
            }
            -16 => close(field, false),
            _ => {}
        },
        _ => return DefWindowProcW(handle, message, first, second),
    }
    0
}
unsafe fn open(handle: u64) {
    if style(handle) & ARROWS != 0 || with(handle, |picker| picker.open.0 != 0) != Some(false) {
        return;
    }
    take(handle);
    let Some((time, range, font, look, colors)) = with(handle, |picker| {
        (picker.time, picker.range, picker.calendar_font, picker.calendar_style, picker.colors)
    }) else {
        return;
    };
    let (mut place, look) = (Rect::default(), 0x5000_0000 | look & 0x1c);
    GetWindowRect(handle, &mut place);
    let (width, height) = calendar::best(look);
    let (width, height) = (width + 2, height + 2);
    let mut screen = Rect::sized(0, 0, GetSystemMetrics(0), GetSystemMetrics(1));
    SystemParametersInfoW(0x30, 0, &mut screen, 0); // ohne die Taskleiste
    let below = place.bottom + 4;
    let y = if below + height <= screen.bottom || place.top - 4 - height < screen.top { below } else { place.top - 4 - height };
    let x = if style(handle) & RIGHT != 0 { place.right - width } else { place.left }.min(screen.right - width).max(screen.left);
    // Dasselbe Fenster wie unter Menüs und Auswahlfeldern, dadurch hat es runde Ecken und einen Schatten.
    let popup = CreateWindowExW(0x0800_0088, wide("#32768").as_ptr(), core::ptr::null(), 0x8000_0000, x, y, width, height, handle, 0, 0, 0);
    if popup == 0 {
        return;
    }
    SetWindowLongPtrW(popup, -21, handle as i64);
    SetWindowLongPtrW(popup, -4, popup_proc as *const () as i64);
    let inside = CreateWindowExW(0, wide("SysMonthCal32").as_ptr(), core::ptr::null(), look, 1, 1, width - 2, height - 2, popup, 0, 0, 0);
    if inside == 0 {
        DestroyWindow(popup);
        return;
    }
    SendMessageW(inside, 0x30, font, 0);
    for (which, color) in colors.into_iter().enumerate() {
        if let Some(color) = color {
            SendMessageW(inside, 0x100a, which as u64, color.into());
        }
    }
    let limits = [range.0.unwrap_or_default(), range.1.unwrap_or_default()];
    SendMessageW(inside, 0x1012, u64::from(range.0.is_some()) | u64::from(range.1.is_some()) << 1, &limits as *const _ as i64);
    SendMessageW(inside, 0x1002, 0, &time as *const _ as i64);
    with(handle, |picker| picker.open = (popup, inside));
    simple(handle, -754);
    ShowWindow(popup, 8);
    calendar::open_below(inside);
    repaint(handle);
}
/// `keep`: Der gewählte Tag gilt.
unsafe fn close(handle: u64, keep: bool) {
    let Some((popup, inside)) = with(handle, |picker| core::mem::take(&mut picker.open)).filter(|open| open.0 != 0) else { return };
    let chosen = calendar::chosen(inside);
    if GetCapture() == inside {
        ReleaseCapture();
    }
    DestroyWindow(popup);
    if let Some(chosen) = chosen.filter(|_| keep) {
        let was_none = with(handle, |picker| core::mem::take(&mut picker.none)).unwrap_or(false);
        if let Some(mut time) = with(handle, |picker| picker.time) {
            let old = time;
            put_day(&mut time, chosen);
            set(handle, time);
            if was_none && old == time {
                tell(handle);
            }
        }
    }
    simple(handle, -753);
    repaint(handle);
}

unsafe fn paint(handle: u64) {
    let mut info = Paint::default();
    let dc = BeginPaint(handle, &mut info);
    let (area, style, enabled) = (size(handle), style(handle), IsWindowEnabled(handle) != 0);
    let words = labels(handle);
    let state = with(handle, |picker| (picker.none, picker.at, picker.font, picker.open.0 != 0, picker.pressed, picker.edit.0));
    if let Some((none, at, font, opened, pressed, edit)) = state {
        let focus = GetFocus() == handle || opened || edit != 0;
        frame(dc, &area, 8.min(area.height() / 2), color(theme::SURFACE), focus && enabled);
        SetBkMode(dc, 1);
        let old = SelectObject(dc, font);
        let ink = color(if enabled && !none { theme::INK } else { theme::FAINT });
        let middle = area.height() / 2;
        if style & OPTIONAL != 0 {
            if focus && at.is_none() {
                let place = Rect::sized(PADDING, middle - 8, 16, 16);
                round(dc, &place.grown(4), 8, color(theme::INK), color(theme::INK));
                round(dc, &place.grown(2), 6, color(theme::SURFACE), color(theme::SURFACE));
            }
            crate::list::check(dc, PADDING, middle - 8, !none);
        }
        SaveDC(dc);
        IntersectClipRect(dc, 3, 2, area.right - BUTTON, area.bottom - 2);
        let mut left = start(handle);
        // Unter dem Textfeld steht nichts.
        for (i, label) in words.iter().enumerate().filter(|_| edit == 0) {
            let [width, height] = measure(font, label);
            let place = Rect::sized(left, (area.height() - height) / 2, width, height);
            let marked = focus && enabled && !none && at == Some(i);
            if marked {
                round(dc, &Rect { left: place.left - 2, ..place }, 4, color(crate::accent()), color(crate::accent()));
            }
            SetTextColor(dc, if marked { color(theme::ON_ACCENT) } else { ink });
            DrawTextW(dc, label.as_ptr(), label.len() as i32, &mut { place }, 0x924);
            left += width;
        }
        RestoreDC(dc, -1);
        let x = area.right - BUTTON / 2 - 2;
        let quiet = if enabled { theme::MUTED } else { theme::FAINT };
        if style & ARROWS != 0 {
            let dark = |on: bool| if on { theme::INK } else { quiet };
            chevron(dc, x, middle, &[(-3, -2), (0, -5), (3, -2)], dark(pressed > 0));
            chevron(dc, x, middle, &[(-3, 2), (0, 5), (3, 2)], dark(pressed < 0));
        } else {
            chevron(dc, x, middle, &[(-4, -2), (0, 2), (4, -2)], quiet);
        }
        SelectObject(dc, old);
    }
    EndPaint(handle, &info);
}
unsafe fn press(handle: u64, x: i32, y: i32) {
    let style = style(handle);
    SetFocus(handle);
    if button(handle).contains(x, y) {
        if style & ARROWS == 0 {
            return open(handle);
        }
        let by = if y < size(handle).height() / 2 { 1 } else { -1 };
        with(handle, |picker| picker.pressed = by);
        SetCapture(handle);
        SetTimer(handle, 1, 400, 0);
        return step(handle, by);
    }
    if style & OPTIONAL != 0 && x < start(handle) - 4 {
        return toggle(handle);
    }
    let (words, mut left) = (labels(handle), start(handle));
    let Some((font, none)) = with(handle, |picker| (picker.font, picker.none)) else { return };
    if none {
        return;
    }
    // Neben den Ziffern zählt das nächste Stück links davon.
    let mut found = with(handle, |picker| picker.first()).flatten();
    for (i, label) in words.iter().enumerate() {
        if left <= x && with(handle, |picker| picker.pieces.get(i).is_some_and(editable)) == Some(true) {
            found = Some(i);
        }
        left += measure(font, label)[0];
    }
    go(handle, found);
}

#[bridge::callback]
pub unsafe extern "system" fn proc(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    match message {
        0x81 => {
            let font = GetStockObject(17);
            let look = style(handle);
            ALL.add(handle, Picker { time: now(), none: false, range: (None, None), pieces: pieces(usual(look)), at: None, typed: String::new(),
                font, open: (0, 0), calendar_font: font, calendar_style: 0, colors: [None; 6], pressed: 0, edit: (0, 0) });
            drop_border(handle);
            return DefWindowProcW(handle, message, first, second);
        }
        2 => {
            close(handle, false);
            finish_edit(handle, false);
        }
        0x82 => {
            ALL.remove(handle);
            return DefWindowProcW(handle, message, first, second);
        }
        0xf => paint(handle),
        0x14 => return 1,
        5 | 0xa => repaint(handle),
        7 => {
            // Mit Tab geht es beim ersten Stück los.
            let optional = style(handle) & OPTIONAL != 0;
            with(handle, |picker| if picker.at.is_none() && !optional {
                picker.at = picker.first();
            });
            repaint(handle);
            simple(handle, -7);
        }
        8 => {
            close(handle, false);
            take(handle);
            simple(handle, -8);
        }
        0x30 => {
            with(handle, |picker| picker.font = if first == 0 { GetStockObject(17) } else { first });
            repaint(handle);
        }
        0x31 => return with(handle, |picker| picker.font as i64).unwrap_or(0),
        // Der Text des Fensters ist, was dasteht.
        0xd | 0xe => {
            let text = labels(handle).concat();
            return if message == 0xe { text.len() as i64 } else { write_text(&text, second as u64, first as usize, true) as i64 };
        }
        0xc => return 0,
        0x87 => return if with(handle, |picker| picker.open.0 != 0) == Some(true) { 4 } else { 0x81 },
        0x100 | 0x104 if message == 0x100 || matches!(first, 0x26 | 0x28) => {
            KEYS.store(true, core::sync::atomic::Ordering::Relaxed);
            key(handle, first);
            KEYS.store(false, core::sync::atomic::Ordering::Relaxed);
        }
        0x102 => typed(handle, first as u16),
        0x201 | 0x203 => press(handle, low(second), high(second)),
        0x113 => {
            let by = with(handle, |picker| picker.pressed).unwrap_or(0);
            if by != 0 {
                SetTimer(handle, 1, 60, 0);
                step(handle, by);
            }
        }
        0x202 | 0x215 => {
            KillTimer(handle, 1);
            if with(handle, |picker| core::mem::take(&mut picker.pressed)).unwrap_or(0) != 0 && message == 0x202 {
                ReleaseCapture();
            }
            repaint(handle);
        }
        0x20a => step(handle, if high(first as i64) > 0 { 1 } else { -1 }),
        _ => return command_of(handle, message, first, second),
    }
    0
}
/// Taste statt Maus: Der Kalender bleibt dann offen.
static KEYS: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Nachrichten nur für dieses Feld (DTM_…)
unsafe fn command_of(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    match message {
        // DTM_GETSYSTEMTIME: 1 heißt kein Datum, -1 Fehler
        0x1001 => {
            take(handle);
            let Some((none, time)) = with(handle, |picker| (picker.none, picker.time)) else { return -1 };
            if !none && second != 0 {
                (second as *mut Time).write(time);
            }
            none.into()
        }
        0x1002 => {
            let optional = style(handle) & OPTIONAL != 0;
            let time = if first == 1 { None } else { read_time(second) };
            if first == 1 && !optional || first != 1 && time.is_none() {
                return 0;
            }
            let done = with(handle, |picker| {
                if time.is_some_and(|time| picker.inside(time) != time) {
                    return false;
                }
                picker.typed.clear();
                picker.none = time.is_none();
                picker.time = time.unwrap_or(picker.time);
                true
            });
            repaint(handle);
            done.unwrap_or(false).into()
        }
        0x1003 => {
            let Some((least, most)) = with(handle, |picker| picker.range) else { return 0 };
            (second as *mut [Time; 2]).write([least.unwrap_or_default(), most.unwrap_or_default()]);
            i64::from(least.is_some()) | i64::from(most.is_some()) << 1
        }
        0x1004 => {
            let read = |bit: u64, at: i64| if first & bit != 0 { read_time(second + at).map(Some) } else { Some(None) };
            let (Some(least), Some(most)) = (read(1, 0), read(2, 16)) else { return 0 };
            if least.zip(most).is_some_and(|(least, most)| order(&least) > order(&most)) {
                return 0;
            }
            with(handle, |picker| {
                picker.range = (least, most);
                picker.time = picker.inside(picker.time);
            });
            repaint(handle);
            1
        }
        0x1005 | 0x1032 => {
            let given: String = char::decode_utf16(read_text(second as u64, message == 0x1032)).map(|c| c.unwrap_or('?')).collect();
            let new = pieces(if given.is_empty() { usual(style(handle)) } else { &given });
            with(handle, |picker| (picker.pieces, picker.at) = (new, None));
            repaint(handle);
            1
        }
        0x1006 | 0x1007 if first < 6 => {
            let old = with(handle, |picker| {
                let place = &mut picker.colors[first as usize];
                if message == 0x1006 { place.replace(second as u32) } else { *place }
            }).flatten();
            old.map_or(0xff00_0000, i64::from)
        }
        0x1008 => with(handle, |picker| picker.open.1 as i64).unwrap_or(0),
        0x1009 => {
            with(handle, |picker| picker.calendar_font = if first == 0 { GetStockObject(17) } else { first });
            0
        }
        0x100a => with(handle, |picker| picker.calendar_font as i64).unwrap_or(0),
        0x100b => with(handle, |picker| core::mem::replace(&mut picker.calendar_style, second as u32).into()).unwrap_or(0),
        0x100c => with(handle, |picker| picker.calendar_style.into()).unwrap_or(0),
        0x100d => {
            close(handle, false);
            0
        }
        // DTM_GETIDEALSIZE
        0x100f => {
            let font = with(handle, |picker| picker.font).unwrap_or(0);
            let [width, height] = measure(font, &labels(handle).concat());
            (second as *mut [i32; 2]).write([start(handle) + width + BUTTON + 6, (height + 12).max(32)]);
            1
        }
        0x1001..=0x1032 => 0,
        _ => DefWindowProcW(handle, message, first, second),
    }
}
