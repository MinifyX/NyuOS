// SPDX-License-Identifier: GPL-2.0-or-later
//! Listen (ListBox), auch als Teil eines Auswahlfelds
use crate::{button::{begin, common, notify}, gdi::*, menu::{DrawItem, MeasureItem}, message::*, window::*, *};
use alloc::boxed::Box;
use grafik::theme::*;

const NOTIFY: u32 = 1;
const SORT: u32 = 2;
const MULTIPLE: u32 = 8;
pub const OWNER_DRAW: u32 = 0x30;
const VARIABLE: u32 = 0x20;
pub const HAS_STRINGS: u32 = 0x40;
const MULTI_COLUMN: u32 = 0x200;
const WANTS_KEYS: u32 = 0x400;
const EXTENDED: u32 = 0x800;
const KEEP_BAR: u32 = 0x1000;
const NO_SELECTION: u32 = 0x4000;

pub const ADD: u32 = 0x180;
const INSERT: u32 = 0x181;
const DELETE: u32 = 0x182;
const RESET: u32 = 0x184;
pub const SET_SELECTED: u32 = 0x186;
pub const SELECTED: u32 = 0x188;
pub const TEXT: u32 = 0x189;
pub const TEXT_LENGTH: u32 = 0x18a;
pub const COUNT: u32 = 0x18b;
pub const SET_HEIGHT: u32 = 0x1a0;
pub const HEIGHT: u32 = 0x1a1;
pub const ERROR: i64 = -1;

const SELCHANGE: u32 = 1;
const DOUBLE: u32 = 2;

const ROW: i32 = 26;

#[derive(Default)]
struct Item {
    text: Vec<u16>,
    data: u64,
    selected: bool,
    /// Nur wenn jede Zeile anders hoch sein darf
    height: i32,
}
pub struct List {
    items: Vec<Item>,
    /// Gewählter Eintrag, bei Mehrfachauswahl der mit dem Fokus
    current: Option<usize>,
    anchor: usize,
    top: usize,
    row: i32,
    column: i32,
    /// So breit ist der Inhalt, für die waagerechte Leiste
    extent: i32,
    across: i32,
    tabs: Vec<i32>,
    /// Auswahlfeld, zu dem die Liste gehört
    pub combo: u64,
    /// Suche durch Tippen: Anfang und Zeit des letzten Zeichens
    typed: (Vec<u16>, u64),
}
impl List {
    fn new() -> Self {
        List { items: Vec::new(), current: None, anchor: 0, top: 0, row: ROW, column: 200, extent: 0, across: 0,
            tabs: Vec::new(), combo: 0, typed: (Vec::new(), 0) }
    }
    fn height(&self, at: usize, style: u32) -> i32 {
        if style & VARIABLE != 0 { self.items.get(at).map_or(self.row, |item| item.height) } else { self.row }.max(1)
    }
    /// Fläche eines Eintrags im Inhalt
    fn area(&self, at: usize, style: u32, size: &Rect) -> Rect {
        if style & MULTI_COLUMN != 0 {
            let rows = (size.bottom / self.row.max(1)).max(1) as usize;
            let column = (at / rows) as i32 - (self.top / rows) as i32;
            return Rect::sized(column.saturating_mul(self.column), (at % rows) as i32 * self.row, self.column, self.row);
        }
        let sum = |range: core::ops::Range<usize>| -> i32 {
            if style & VARIABLE == 0 {
                return (range.len() as i32).saturating_mul(self.row.max(1));
            }
            range.fold(0, |sum: i32, at| sum.saturating_add(self.height(at, style)))
        };
        let y = if at >= self.top { sum(self.top..at) } else { -sum(at..self.top) };
        Rect::new(-self.across, y, (self.extent - self.across).max(size.right), y + self.height(at, style))
    }
    fn at_point(&self, x: i32, y: i32, style: u32, size: &Rect) -> Option<usize> {
        let start = self.top;
        (start..self.items.len()).take_while(|&at| style & MULTI_COLUMN != 0 || self.area(at, style, size).top < size.bottom)
            .find(|&at| self.area(at, style, size).contains(x, y))
    }
    /// So viele Einträge passen ab dem ersten sichtbaren ganz hinein.
    fn page(&self, style: u32, size: &Rect) -> usize {
        if style & MULTI_COLUMN != 0 {
            return ((size.bottom / self.row.max(1)).max(1) * (size.right / self.column.max(1)).max(1)) as usize;
        }
        if style & VARIABLE == 0 {
            return (size.bottom / self.row.max(1)).max(1) as usize;
        }
        (self.top..self.items.len()).take_while(|&at| self.area(at, style, size).bottom <= size.bottom).count().max(1)
    }
    fn last_top(&self, style: u32, size: &Rect) -> usize {
        if style & VARIABLE == 0 {
            return self.items.len().saturating_sub(self.page(style, size));
        }
        let mut room = size.bottom;
        let fits = (0..self.items.len()).rev().take_while(|&at| {
            room -= self.height(at, style);
            room >= 0
        }).count().max(1);
        self.items.len().saturating_sub(fits)
    }
    fn reveal(&mut self, at: usize, style: u32, size: &Rect) {
        if at < self.top {
            self.top = at;
        }
        while self.top < at && (self.area(at, style, size).bottom > size.bottom
            || style & MULTI_COLUMN != 0 && self.area(at, style, size).right > size.right) {
            self.top += 1;
        }
        if style & MULTI_COLUMN != 0 {
            let rows = (size.bottom / self.row.max(1)).max(1) as usize;
            self.top = self.top.next_multiple_of(rows).min(at / rows * rows);
        }
    }
    fn search(&self, text: &[u16], after: usize, whole: bool) -> Option<usize> {
        let text = lower(text);
        let count = self.items.len();
        (1..=count).map(|i| after.wrapping_add(i) % count).find(|&at| {
            let own = lower(&self.items[at].text);
            if whole { own == text } else { own.starts_with(&text) }
        })
    }
}
fn lower(text: &[u16]) -> Vec<u16> {
    utf16(from_utf16(text).flat_map(char::to_lowercase)).collect()
}

/// Arbeitet mit der Liste eines Fensters. Mit `None` als Fenster passiert nichts.
fn with<R>(handle: u64, work: impl FnOnce(&mut List, u32, &Rect) -> R) -> Option<R> {
    let mut state = state();
    let window = state.windows.get_mut(&handle)?;
    let (style, size) = (window.style, window.size());
    window.list.as_mut().map(|list| work(list, style, &size))
}
/// Neu zeichnen und die Leisten anpassen
unsafe fn update(handle: u64) {
    let look = with(handle, |list, style, size| {
        list.top = list.top.min(list.last_top(style, size));
        (list.items.len(), list.page(style, size), list.top, style, list.extent, size.right, list.across)
    });
    let Some((count, page, top, style, extent, width, across)) = look else { return };
    let which = if style & MULTI_COLUMN != 0 { frame::HORIZONTAL } else { frame::VERTICAL };
    let wants = state().windows.get(&handle).is_some_and(|window| window.bars_wanted[which]);
    if wants {
        frame::set_bar(handle, which, count as i32 - 1, page as i32, top as i32, style & KEEP_BAR != 0);
    }
    if which == frame::VERTICAL && state().windows.get(&handle).is_some_and(|window| window.bars_wanted[0]) {
        frame::set_bar(handle, frame::HORIZONTAL, extent - 1, width, across, style & KEEP_BAR != 0);
    }
    paint::InvalidateRect(handle, core::ptr::null(), 1);
}
unsafe fn tell(handle: u64, code: u32) {
    let combo = with(handle, |list, _, _| list.combo).unwrap_or(0);
    if combo != 0 {
        return combo::list_changed(combo, code);
    }
    let wants = state().windows.get(&handle).is_some_and(|window| window.style & NOTIFY != 0);
    if wants {
        notify(handle, code);
    }
}

unsafe fn paint(handle: u64) {
    struct Row {
        at: usize,
        area: Rect,
        text: Vec<u16>,
        data: u64,
        selected: bool,
    }
    let look = with(handle, |list, style, size| {
        let rows: Vec<Row> = (list.top..list.items.len()).map(|at| (at, list.area(at, style, size)))
            .take_while(|(_, area)| if style & MULTI_COLUMN != 0 { area.left < size.right } else { area.top < size.bottom })
            .map(|(at, area)| {
                let item = &list.items[at];
                let selected = if style & (MULTIPLE | EXTENDED) != 0 { item.selected } else { list.current == Some(at) };
                Row { at, area, text: item.text.clone(), data: item.data, selected }
            }).collect();
        (rows, list.current, list.tabs.clone(), list.combo, style)
    });
    let mut paint = paint::Paint::default();
    let Some((dc, _)) = begin(handle, &mut paint, WM_CTLCOLORLISTBOX) else { return };
    let Some((rows, current, tabs, combo, style)) = look else { return };
    let focus = input::GetFocus() == handle;
    let (parent, number) = owner(handle, combo);
    let enabled = style & WS_DISABLED == 0;
    let (free, kind) = (state().windows.get(&handle).map_or(Rect::default(), Window::size), if combo != 0 { 3 } else { 2 });
    let drawn = combo::owner_style(combo).unwrap_or(style);
    for row in rows {
        if drawn & OWNER_DRAW != 0 {
            let marked = current == Some(row.at) && focus;
            let flags = u32::from(row.selected) | u32::from(!enabled) << 2 | u32::from(marked) << 4;
            let item = DrawItem { kind, control: number, item: row.at as u32, action: 1, state: flags,
                window: if combo != 0 { combo as nt::Word } else { handle as nt::Word }, dc: dc as nt::Word, area: row.area, data: row.data as nt::Word };
            SaveDC(dc);
            // Diese Farben stellt auch Windows vorher ein.
            SetTextColor(dc, draw::GetSysColor(if row.selected { 14 } else { 8 }));
            SetBkColor(dc, draw::GetSysColor(if row.selected { 13 } else { 5 }));
            IntersectClipRect(dc, row.area.left, row.area.top, row.area.right, row.area.bottom);
            send(parent, 0x2b, number.into(), &raw const item as i64);
            RestoreDC(dc, -1);
            continue;
        }
        let inner = Rect { left: row.area.left + 2, right: row.area.right.min(free.right.max(row.area.right)) - 2, ..row.area };
        if row.selected {
            let back = if focus || combo != 0 { system::accent() } else { HAIRLINE };
            field(dc, &inner, 6, back, back);
        }
        SaveDC(dc);
        let ink = match (enabled, row.selected && (focus || combo != 0)) {
            (false, _) => FAINT,
            (_, true) => ON_ACCENT,
            _ => INK,
        };
        SetTextColor(dc, color(ink));
        SetBkMode(dc, 1);
        let mut text = Rect { left: inner.left + 6, ..inner };
        // Spalten hinter Tabulatoren
        for (i, part) in row.text.split(|&c| c == 9).enumerate() {
            if i > 0 {
                text.left = inner.left + 6 + tabs.get(i - 1).copied().unwrap_or(64 * i as i32);
            }
            draw::draw(dc, part, text, 0x824);
        }
        RestoreDC(dc, -1);
        if focus && current == Some(row.at) && style & (MULTIPLE | EXTENDED) != 0 {
            draw::DrawFocusRect(dc, &inner);
        }
    }
    paint::EndPaint(handle, &paint);
}
/// Wer gefragt wird, wenn das Programm selbst zeichnet
fn owner(handle: u64, combo: u64) -> (u64, u32) {
    let state = state();
    state.windows.get(if combo != 0 { &combo } else { &handle }).map_or((0, 0), |w| (w.parent, w.number as u32))
}

/// Wählt mit Maus oder Tastatur und meldet es.
unsafe fn choose(handle: u64, at: usize, shift: bool, control: bool, by_key: bool) {
    let changed = with(handle, |list, style, size| {
        if at >= list.items.len() || style & NO_SELECTION != 0 {
            return false;
        }
        let before = list.current;
        list.current = Some(at);
        list.reveal(at, style, size);
        if style & EXTENDED != 0 {
            if shift {
                let range = list.anchor.min(at)..=list.anchor.max(at);
                list.items.iter_mut().enumerate().for_each(|(i, item)| {
                    item.selected = range.contains(&i) || control && item.selected;
                });
            } else if control {
                list.items[at].selected ^= !by_key;
                list.anchor = at;
            } else {
                list.items.iter_mut().enumerate().for_each(|(i, item)| item.selected = i == at);
                list.anchor = at;
            }
            true
        } else if style & MULTIPLE != 0 {
            list.items[at].selected ^= !by_key;
            !by_key
        } else {
            before != Some(at)
        }
    });
    if let Some(changed) = changed {
        update(handle);
        if changed || !by_key {
            tell(handle, SELCHANGE);
        }
    }
}
unsafe fn key(handle: u64, code: u64) {
    let style = state().windows.get(&handle).map_or(0, |window| window.style);
    if style & WANTS_KEYS != 0 {
        let at = with(handle, |list, _, _| list.current.map_or(-1, |at| at as i64)).unwrap_or(-1);
        let answer = send(GetAncestor(handle, 1), 0x2e, code | (at as u64 & 0xffff) << 16, handle as i64) as i32;
        match answer {
            -1 => {}
            -2 => return,
            at => return choose(handle, at.max(0) as usize, false, false, true),
        }
    }
    let to = with(handle, |list, style, size| {
        let last = list.items.len().checked_sub(1)?;
        let (now, page) = (list.current, list.page(style, size));
        let rows = if style & MULTI_COLUMN != 0 { (size.bottom / list.row.max(1)).max(1) as usize } else { 1 };
        let step = |by: usize, down: bool| match now {
            None => 0,
            Some(now) => if down { (now + by).min(last) } else { now.saturating_sub(by) },
        };
        Some(match code {
            0x26 => step(1, false),
            0x28 => step(1, true),
            0x25 => step(rows, false),
            0x27 => step(rows, true),
            0x21 => step(page.saturating_sub(1).max(1), false),
            0x22 => step(page.saturating_sub(1).max(1), true),
            0x24 => 0,
            0x23 => last,
            0x20 if style & MULTIPLE != 0 => now?,
            _ => return None,
        })
    });
    if let Some(Some(at)) = to {
        let held = |key| input::GetKeyState(key) < 0;
        choose(handle, at, held(0x10), held(0x11), code != 0x20);
    }
}
/// Springt zum Eintrag, der so anfängt, wie getippt wurde.
unsafe fn typed(handle: u64, c: u16) {
    if c < 32 || c == 32 && with(handle, |_, style, _| style & MULTIPLE != 0).unwrap_or(false) {
        return;
    }
    let found = with(handle, |list, _, _| {
        let time = now();
        if time - core::mem::replace(&mut list.typed.1, time) > 1000 {
            list.typed.0.clear();
        }
        list.typed.0.push(c);
        let start = list.current.unwrap_or(usize::MAX);
        // Derselbe Buchstabe noch einmal springt weiter.
        let text = if list.typed.0.iter().all(|&other| other == c) { &list.typed.0[..1] } else { &list.typed.0[..] };
        let after = if text.len() > 1 { start.wrapping_sub(1) } else { start };
        list.search(text, after, false)
    }).flatten();
    if let Some(at) = found {
        choose(handle, at, false, false, true);
    }
}

fn is_drawn(style: u32) -> bool {
    style & OWNER_DRAW != 0
}
/// Stehen in der Liste Texte und keine Zahlen des Programms?
pub fn has_strings(style: u32) -> bool {
    !is_drawn(style) || style & HAS_STRINGS != 0
}
unsafe fn insert(handle: u64, at: Option<usize>, value: i64) -> i64 {
    let combo = with(handle, |list, _, _| list.combo).unwrap_or(0);
    let (parent, number) = owner(handle, combo);
    let style = state().windows.get(&handle).map_or(0, |window| window.style);
    let strings = has_strings(style);
    let item = if strings {
        let text = if value == 0 { Vec::new() } else { slice(value as *const u16).to_vec() };
        Item { text, height: ROW, ..Item::default() }
    } else {
        Item { data: value as u64, height: ROW, ..Item::default() }
    };
    let data = item.data;
    let mut at = at;
    if at.is_none() && style & SORT != 0 && !strings {
        // Die Reihenfolge kennt nur das Programm.
        let count = with(handle, |list, _, _| list.items.len()).unwrap_or(0);
        let mut place = 0;
        while place < count {
            let other = with(handle, |list, _, _| list.items.get(place).map_or(0, |item| item.data)).unwrap_or(0);
            // COMPAREITEMSTRUCT
            #[repr(C)]
            struct Compare(u32, u32, nt::Word, u32, nt::Word, u32, nt::Word, u32);
            let ask = Compare(if combo != 0 { 3 } else { 2 }, number, handle as nt::Word, place as u32, other as nt::Word, u32::MAX, data as nt::Word, 0);
            if send(parent, 0x39, number.into(), &raw const ask as i64) as i32 > 0 {
                break;
            }
            place += 1;
        }
        at = Some(place);
    }
    let place = with(handle, |list, style, _| {
        let at = at.unwrap_or_else(|| {
            let key = lower(&item.text);
            if style & SORT != 0 { list.items.partition_point(|other| lower(&other.text) <= key) } else { list.items.len() }
        });
        if at > list.items.len() || list.items.len() >= 1 << 20 {
            return None;
        }
        list.items.insert(at, item);
        if let Some(current) = list.current.filter(|&current| current >= at) {
            list.current = Some(current + 1);
        }
        Some(at)
    }).flatten();
    let Some(at) = place else { return ERROR };
    if style & VARIABLE != 0 {
        let mut entry = MeasureItem { kind: if combo != 0 { 3 } else { 2 }, control: number, item: at as u32, width: 0,
            height: ROW as u32, data: data as nt::Word };
        send(parent, 0x2c, number.into(), &raw mut entry as i64);
        with(handle, |list, _, _| if let Some(item) = list.items.get_mut(at) {
            item.height = entry.height.clamp(1, 2000) as i32;
        });
    }
    update(handle);
    at as i64
}
/// WM_DELETEITEM für Einträge, die das Programm selbst zeichnet oder mit Daten verbunden hat
unsafe fn deleted(handle: u64, removed: Vec<(usize, u64)>) {
    let combo = with(handle, |list, _, _| list.combo).unwrap_or(0);
    let (parent, number) = owner(handle, combo);
    let style = state().windows.get(&handle).map_or(0, |window| window.style);
    for (at, data) in removed.into_iter().filter(|(_, data)| *data != 0 || is_drawn(style)) {
        #[repr(C)]
        struct Deleted(u32, u32, u32, nt::Word, nt::Word);
        let entry = Deleted(if combo != 0 { 3 } else { 2 }, number, at as u32, if combo != 0 { combo as nt::Word } else { handle as nt::Word }, data as nt::Word);
        send(parent, 0x2d, number.into(), &raw const entry as i64);
    }
}

#[bridge::callback]
pub unsafe extern "system" fn list_proc(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    let index = first as usize;
    let number = |at: Option<usize>| at.map_or(ERROR, |at| at as i64);
    let multiple = |style: u32| style & (MULTIPLE | EXTENDED) != 0;
    match message {
        WM_NCCREATE => {
            let mut state = state();
            if let Some(window) = state.windows.get_mut(&handle) {
                window.list = Some(Box::new(List::new()));
                // Die Leisten kommen erst, wenn sie nötig sind.
                window.bars_wanted = [window.has(WS_HSCROLL), window.has(WS_VSCROLL)];
                if window.style & KEEP_BAR == 0 {
                    window.style &= !(WS_HSCROLL | WS_VSCROLL);
                }
            }
            state.arrange(handle);
            1
        }
        WM_CREATE => {
            let (parent, control, style) = {
                let state = state();
                state.windows.get(&handle).map_or((0, 0, 0), |w| (w.parent, w.number as u32, w.style))
            };
            if style & OWNER_DRAW == 0x10 {
                let mut entry = MeasureItem { kind: 2, control, item: 0, width: 0, height: ROW as u32, data: 0 };
                send(parent, 0x2c, control.into(), &raw mut entry as i64);
                with(handle, |list, _, _| list.row = entry.height.clamp(1, 2000) as i32);
            }
            0
        }
        WM_DESTROY => {
            let items = with(handle, |list, _, _| list.items.iter().enumerate().map(|(at, item)| (at, item.data)).collect());
            deleted(handle, items.unwrap_or_default());
            0
        }
        WM_PAINT => {
            paint(handle);
            0
        }
        WM_SIZE => {
            update(handle);
            0
        }
        WM_GETDLGCODE => 0x81,
        WM_SETFOCUS | WM_KILLFOCUS => {
            frame::dirty(handle);
            paint::InvalidateRect(handle, core::ptr::null(), 1);
            tell(handle, if message == WM_SETFOCUS { 4 } else { 5 });
            0
        }
        WM_KEYDOWN => {
            key(handle, first);
            0
        }
        WM_CHAR => {
            typed(handle, first as u16);
            0
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            let (x, y) = unpack(second);
            input::SetFocus(handle);
            let at = with(handle, |list, style, size| list.at_point(x, y, style, size)).flatten();
            if let Some(at) = at {
                input::SetCapture(handle);
                choose(handle, at, first & 4 != 0, first & 8 != 0, false);
                if message == WM_LBUTTONDBLCLK {
                    input::ReleaseCapture();
                    tell(handle, DOUBLE);
                }
            }
            0
        }
        WM_MOUSEMOVE if first & 1 != 0 && input::GetCapture() == handle => {
            // Mit gedrückter Taste wandert die Auswahl mit, auch über den Rand hinaus.
            let (_, y) = unpack(second);
            let at = with(handle, |list, style, size| {
                let last = list.items.len().checked_sub(1)?;
                if y < 0 {
                    return Some(list.top.saturating_sub(1));
                }
                if y >= size.bottom {
                    return Some((list.top + list.page(style, size)).min(last));
                }
                list.at_point(4.min(size.right - 1), y, style & !MULTI_COLUMN, size)
            }).flatten();
            let (now, style) = with(handle, |list, style, _| (list.current, style)).unwrap_or((None, 0));
            if let Some(at) = at.filter(|&at| Some(at) != now && style & MULTIPLE == 0) {
                choose(handle, at, style & EXTENDED != 0, false, true);
            }
            0
        }
        WM_LBUTTONUP => {
            if input::GetCapture() == handle {
                input::ReleaseCapture();
            }
            0
        }
        WM_MOUSEWHEEL => {
            let turn = i32::from((first >> 16) as i16);
            let moved = with(handle, |list, style, size| {
                let old = list.top;
                list.top = (list.top as i64 - i64::from(turn * 3 / 120)).clamp(0, list.last_top(style, size) as i64) as usize;
                old != list.top
            });
            if moved == Some(true) {
                update(handle);
            }
            0
        }
        WM_VSCROLL | WM_HSCROLL => {
            let track = i32::from((first >> 16) as u16);
            with(handle, |list, style, size| {
                let page = list.page(style, size) as i32;
                let down = message == WM_VSCROLL || style & MULTI_COLUMN != 0;
                let (now, far, page) = if down { (list.top as i32, list.last_top(style, size) as i32, page) } else {
                    (list.across, (list.extent - size.right).max(0), size.right) };
                let to = match first & 0xffff {
                    0 => now - 1,
                    1 => now + 1,
                    2 => now - page,
                    3 => now + page,
                    4 | 5 => track,
                    6 => 0,
                    7 => far,
                    _ => now,
                }.clamp(0, far);
                if down { list.top = to as usize } else { list.across = to }
            });
            update(handle);
            0
        }
        ADD => insert(handle, None, second),
        INSERT => insert(handle, if first as i32 == -1 { Some(with(handle, |l, _, _| l.items.len()).unwrap_or(0)) } else { Some(index) }, second),
        DELETE => {
            let removed = with(handle, |list, _, _| (index < list.items.len()).then(|| {
                let item = list.items.remove(index);
                list.current = match list.current {
                    Some(now) if now == index => None,
                    Some(now) if now > index => Some(now - 1),
                    now => now,
                };
                (item.data, list.items.len())
            })).flatten();
            let Some((data, left)) = removed else { return ERROR };
            deleted(handle, alloc::vec![(index, data)]);
            update(handle);
            left as i64
        }
        RESET => {
            let items = with(handle, |list, _, _| {
                (list.current, list.top, list.anchor, list.across) = (None, 0, 0, 0);
                core::mem::take(&mut list.items)
            }).unwrap_or_default();
            deleted(handle, items.iter().enumerate().map(|(at, item)| (at, item.data)).collect());
            update(handle);
            0
        }
        SET_SELECTED => {
            let result = with(handle, |list, style, size| {
                if first as i32 == -1 || index >= list.items.len() {
                    list.current = None;
                    return ERROR;
                }
                list.current = Some(index);
                list.reveal(index, style, size);
                index as i64
            });
            update(handle);
            result.unwrap_or(ERROR)
        }
        SELECTED => with(handle, |list, _, _| number(list.current)).unwrap_or(ERROR),
        // LB_SETSEL
        0x185 => {
            let result = with(handle, |list, style, size| {
                let at = second as i32;
                if at == -1 {
                    list.items.iter_mut().for_each(|item| item.selected = first != 0);
                    return 0;
                }
                let Some(item) = list.items.get_mut(at as usize) else { return ERROR };
                item.selected = first != 0;
                if first != 0 {
                    list.current = Some(at as usize);
                    list.reveal(at as usize, style, size);
                }
                0
            });
            update(handle);
            result.unwrap_or(ERROR)
        }
        // LB_SELITEMRANGE, LB_SELITEMRANGEEX
        0x19b | 0x183 => {
            let (on, from, to) = if message == 0x19b { (first != 0, second as u16 as usize, (second >> 16) as u16 as usize) } else {
                (index <= second as usize, index.min(second as usize), index.max(second as usize)) };
            with(handle, |list, _, _| list.items.iter_mut().enumerate().filter(|(at, _)| (from..=to).contains(at))
                .for_each(|(_, item)| item.selected = on));
            update(handle);
            0
        }
        // LB_GETSEL
        0x187 => with(handle, |list, style, _| list.items.get(index).map_or(ERROR, |item| {
            if multiple(style) { item.selected.into() } else { (list.current == Some(index)).into() }
        })).unwrap_or(ERROR),
        TEXT => {
            let strings = with(handle, |_, style, _| has_strings(style)).unwrap_or(false);
            let Some(Some((text, data))) = with(handle, |l, _, _| l.items.get(index).map(|item| (item.text.clone(), item.data))) else { return ERROR };
            if strings {
                return give(&text, second as *mut u16, text.len() + 1) as i64;
            }
            (second as *mut nt::Word).write_unaligned(data as nt::Word);
            size_of::<nt::Word>() as i64
        }
        TEXT_LENGTH => with(handle, |list, style, _| list.items.get(index)
            .map_or(ERROR, |item| if has_strings(style) { item.text.len() as i64 } else { size_of::<nt::Word>() as i64 })).unwrap_or(ERROR),
        COUNT => with(handle, |list, _, _| list.items.len() as i64).unwrap_or(ERROR),
        // LB_SELECTSTRING, LB_FINDSTRING, LB_FINDSTRINGEXACT
        0x18c | 0x18f | 0x1a2 => {
            let text = slice(second as *const u16).to_vec();
            let after = if first as i32 == -1 { usize::MAX } else { index };
            let found = with(handle, |list, style, _| if has_strings(style) { list.search(&text, after, message == 0x1a2) } else {
                list.items.iter().position(|item| item.data == second as u64) }).flatten();
            if let Some(at) = found.filter(|_| message == 0x18c) {
                list_proc(handle as nt::Word, SET_SELECTED, (at as u64) as nt::Word, 0);
            }
            number(found)
        }
        0x18e => with(handle, |list, _, _| list.top as i64).unwrap_or(0),
        0x197 => {
            with(handle, |list, style, size| list.top = index.min(list.last_top(style, size)));
            update(handle);
            0
        }
        // LB_GETSELCOUNT, LB_GETSELITEMS
        0x190 | 0x191 => {
            let selected = with(handle, |list, style, _| multiple(style).then(|| list.items.iter().enumerate()
                .filter(|(_, item)| item.selected).map(|(at, _)| at as u32).collect::<Vec<_>>())).flatten();
            let Some(selected) = selected else { return ERROR };
            if message == 0x190 {
                return selected.len() as i64;
            }
            let count = selected.len().min(index);
            core::ptr::copy_nonoverlapping(selected.as_ptr(), second as *mut u32, count);
            count as i64
        }
        // LB_SETTABSTOPS in Einheiten der Dialoge, viertel mittlere Zeichenbreite
        0x192 => {
            let tabs = if index == 0 { Vec::new() } else { core::slice::from_raw_parts(second as *const i32, index).to_vec() };
            let unit = dialog::base_units().0;
            with(handle, |list, _, _| list.tabs = tabs.iter().map(|tab| tab.saturating_mul(unit) / 4).collect());
            update(handle);
            1
        }
        0x193 => with(handle, |list, _, _| list.extent.into()).unwrap_or(0),
        0x194 => {
            with(handle, |list, _, _| (list.extent, list.across) = (first as i32, 0));
            update(handle);
            0
        }
        0x195 => {
            with(handle, |list, _, _| list.column = (first as i32).max(1));
            update(handle);
            0
        }
        // LB_GETITEMRECT
        0x198 => with(handle, |list, style, size| (index < list.items.len() || index == 0).then(|| list.area(index, style, size))).flatten()
            .map_or(ERROR, |area| {
                (second as *mut Rect).write(area);
                1
            }),
        0x199 => with(handle, |list, _, _| list.items.get(index).map_or(ERROR, |item| item.data as i64)).unwrap_or(ERROR),
        0x19a => with(handle, |list, _, _| list.items.get_mut(index).map_or(ERROR, |item| {
            item.data = second as u64;
            1
        })).unwrap_or(ERROR),
        0x19c => {
            with(handle, |list, _, _| list.anchor = index);
            0
        }
        0x19d => with(handle, |list, _, _| list.anchor as i64).unwrap_or(0),
        0x19e => {
            with(handle, |list, style, size| if index < list.items.len() {
                list.current = Some(index);
                list.reveal(index, style, size);
            });
            update(handle);
            0
        }
        0x19f => with(handle, |list, _, _| list.current.unwrap_or(0) as i64).unwrap_or(0),
        SET_HEIGHT => {
            let height = (second as i32 & 0xffff).clamp(1, 2000);
            with(handle, |list, style, _| match list.items.get_mut(index) {
                Some(item) if style & VARIABLE != 0 => item.height = height,
                _ => list.row = height,
            });
            update(handle);
            0
        }
        HEIGHT => with(handle, |list, style, _| list.height(index, style).into()).unwrap_or(ERROR),
        // LB_SETCOUNT
        0x1a7 => {
            with(handle, |list, _, _| {
                list.items.resize_with(index.min(1 << 20), Item::default);
                list.current = list.current.filter(|&at| at < index);
            });
            update(handle);
            0
        }
        0x1a8 => index as i64,
        // LB_ITEMFROMPOINT
        0x1a9 => {
            let (x, y) = unpack(second);
            with(handle, |list, style, size| match list.at_point(x, y, style, size) {
                Some(at) => at as i64,
                None => list.items.len().saturating_sub(1) as i64 & 0xffff | 1 << 16,
            }).unwrap_or(ERROR)
        }
        _ => common(handle, message, first, second).unwrap_or_else(|| DefWindowProcW(handle, message, first, second)),
    }
}
/// Eintrag an einer Stelle, für die aufgeklappte Liste
pub fn at_point(handle: u64, x: i32, y: i32) -> Option<usize> {
    with(handle, |list, style, size| if size.contains(x, y) { list.at_point(x, y, style, size) } else { None }).flatten()
}
/// Hebt einen Eintrag hervor, ohne es zu melden.
pub unsafe fn mark(handle: u64, at: usize) {
    if with(handle, |list, _, _| list.current) != Some(Some(at)) {
        list_proc(handle as nt::Word, SET_SELECTED, (at as u64) as nt::Word, 0);
    }
}
/// Höhe aller Einträge zusammen, aber höchstens von so vielen
pub fn whole_height(handle: u64, most: usize) -> i32 {
    with(handle, |list, style, _| (0..list.items.len().clamp(1, most)).map(|at| list.height(at, style)).sum()).unwrap_or(ROW)
}
