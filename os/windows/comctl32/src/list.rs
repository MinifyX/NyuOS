// SPDX-License-Identifier: GPL-2.0-or-later
//! Liste mit Spalten (SysListView32)
//!
//! Die Kopfzeile ist ein eigenes Fenster (`header.rs`) und kennt die Spalten. Alle Ansichten außer
//! der mit Spalten sehen gleich aus: eine Zeile je Eintrag mit kleinem Bild.
use crate::{common::*, drag, drag::Press, header, images};
use alloc::vec::Vec;
use grafik::{theme, Point, Rect};
use gui::*;
use gui::own_color as color;

const REPORT: u32 = 1;
const SINGLE: u32 = 4;
const SHOW_ALWAYS: u32 = 8;
const EDITABLE: u32 = 0x200;
/// Das Programm behält alle Daten, die Liste kennt nur ihre Anzahl.
const VIRTUAL: u32 = 0x1000;
const NO_HEAD: u32 = 0x4000;
const NO_SORT: u32 = 0x8000;
/// Erweiterte Stile
const LINES: u32 = 1;
const CHECKS: u32 = 4;
const MOVABLE: u32 = 0x10;

const FOCUSED: u32 = 1;
const SELECTED: u32 = 2;
const STATE_IMAGE: u32 = 0xf000;

const TEXT: u32 = 1;
const IMAGE: u32 = 2;
const DATA: u32 = 4;
const STATE: u32 = 8;
const INDENT: u32 = 0x10;

const HEAD: i32 = header::HEIGHT;
const PADDING: i32 = 8;

/// LVITEM bis zum Einzug. Was dahinter kommt, bleibt unberührt.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Item {
    mask: u32,
    row: i32,
    column: i32,
    state: u32,
    state_mask: u32,
    text: nt::Word,
    size: i32,
    image: i32,
    data: nt::SignedWord,
    indent: i32,
}
/// LVCOLUMN bis zur Reihenfolge
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct ColumnInfo {
    mask: u32,
    format: i32,
    width: i32,
    text: nt::Word,
    size: i32,
    sub: i32,
    image: i32,
    order: i32,
}
/// NMLISTVIEW, bei Klicks NMITEMACTIVATE
#[repr(C)]
#[derive(Default)]
struct Changed {
    header: Header,
    row: i32,
    column: i32,
    new: u32,
    old: u32,
    changed: u32,
    place: Point,
    data: nt::SignedWord,
    keys: nt::Word,
}
/// NMLVDISPINFO
#[repr(C)]
struct Question {
    header: Header,
    item: Item,
    rest: [nt::Word; 5],
}
/// NMLVKEYDOWN
#[repr(C, packed)]
struct Key {
    header: Header,
    key: u16,
    flags: u32,
}

#[derive(Clone, Default)]
struct Row {
    /// `None` oder gar nicht da: Das Programm wird gefragt.
    cells: Vec<Option<Vec<u16>>>,
    state: u32,
    image: i32,
    indent: i32,
    data: i64,
}
struct Column {
    /// So, wie es zuletzt in der Kopfzeile stand
    head: header::Column,
    sub: i32,
}
struct List {
    rows: Vec<Row>,
    /// Fenster der Kopfzeile und seine Lage: links, Breite, Höhe
    head: u64,
    head_place: (i32, i32, i32),
    columns: Vec<Column>,
    /// Reihenfolge der Spalten auf dem Bildschirm
    order: Vec<usize>,
    top: usize,
    across: i32,
    anchor: usize,
    row: i32,
    font: u64,
    /// Hintergrund, Text, Hintergrund des Texts
    colors: [u32; 3],
    /// Groß, klein, Zustand
    images: [u64; 3],
    extended: u32,
    wide: bool,
    /// Feld zum Umbenennen und seine Zeile
    edit: (u64, usize),
    /// Seine ursprüngliche Funktion. GWLP_USERDATA dort gehört dem Programm.
    old: i64,
    typed: (Vec<u16>, u32),
    /// Hier ist die Taste gedrückt: Zeile, Spalte, und ob die Auswahl erst beim Loslassen auf sie zusammenfällt.
    /// Am Ende steht `true` für die rechte.
    press: Option<(Press<(i32, i32, bool)>, bool)>,
    /// Mit rechts wurde gezogen, das Loslassen ist kein Klick mehr.
    dragged: bool,
}
static LISTS: Store<List> = Store::new();
fn with<T>(handle: u64, work: impl FnOnce(&mut List) -> T) -> Option<T> {
    LISTS.with(handle, work)
}
fn is_report(style: u32) -> bool {
    style & 3 == REPORT
}
fn head(style: u32) -> i32 {
    if is_report(style) && style & NO_HEAD == 0 { HEAD } else { 0 }
}

impl List {
    fn page(&self, area: &Rect, style: u32) -> usize {
        ((area.height() - head(style)) / self.row).max(1) as usize
    }
    /// Spalten in ihrer Reihenfolge mit linker und rechter Kante
    fn places(&self) -> impl Iterator<Item = (usize, i32, i32)> + '_ {
        let mut left = -self.across;
        self.order.iter().map(move |&at| {
            let start = left;
            left += self.columns[at].head.width;
            (at, start, left)
        })
    }
    fn width(&self) -> i32 {
        self.columns.iter().map(|column| column.head.width).sum()
    }
    /// Von der linken Kante der Zeile bis zum Text
    fn before_text(&self, at: usize) -> i32 {
        let icon = if self.images[1] != 0 { 22 } else { 0 };
        PADDING + icon + self.rows.get(at).map_or(0, |row| row.indent) * 16 + if self.extended & CHECKS != 0 { 24 } else { 0 }
    }
    fn focused(&self) -> Option<usize> {
        self.rows.iter().position(|row| row.state & FOCUSED != 0)
    }
}
unsafe fn row_height(font: u64) -> i32 {
    measure(font, &[32])[1] + 8
}

/// Fragt nach Text oder Bild, wenn beides nicht hier steht.
unsafe fn ask(handle: u64, row: usize, column: i32, mask: u32) -> (Vec<u16>, i32) {
    let Some((data, wide)) = with(handle, |list| (list.rows.get(row).map_or(0, |row| row.data), list.wide)) else {
        return (Vec::new(), -1);
    };
    let mut buffer = [0u16; 520];
    let mut question = Question { header: Header::default(), rest: [0; 5],
        item: Item { mask, row: row as i32, column, text: (buffer.as_mut_ptr() as u64) as nt::Word, size: 520, image: -1, data: data as nt::SignedWord, ..Item::default() } };
    notify(handle, if wide { -177 } else { -150 }, &mut question);
    let text = if mask & TEXT != 0 { read_text(client::sign(question.item.text), wide) } else { Vec::new() };
    (text, question.item.image)
}
unsafe fn text(handle: u64, row: usize, column: i32) -> Vec<u16> {
    match with(handle, |list| list.rows.get(row).and_then(|row| row.cells.get(column as usize).cloned())).flatten() {
        Some(Some(text)) => text,
        _ => ask(handle, row, column, TEXT).0,
    }
}
unsafe fn image(handle: u64, row: usize) -> i32 {
    match with(handle, |list| list.rows.get(row).map_or(-2, |row| row.image)) {
        Some(-1) => ask(handle, row, 0, IMAGE).1, // I_IMAGECALLBACK
        image => image.unwrap_or(-2),
    }
}

unsafe fn update(handle: u64) {
    let (area, style) = (size(handle), style(handle));
    let Some((count, page, top, width, across)) = with(handle, |list| {
        let page = list.page(&area, style);
        list.top = list.top.min(list.rows.len().saturating_sub(page));
        let width = if is_report(style) { list.width() } else { 0 };
        list.across = list.across.clamp(0, (width - area.width()).max(0));
        (list.rows.len(), page, list.top, width, list.across)
    }) else {
        return;
    };
    let bar = |max: i32, page: i32, position: i32| Scroll { size: 28, mask: 7, min: 0, max: max.max(1) - 1, page: page as u32,
        position, track: 0 };
    SetScrollInfo(handle, 1, &bar(count as i32, page as i32, top as i32), 1);
    SetScrollInfo(handle, 0, &bar(width, area.width(), across), 1);
    place_head(handle);
    repaint(handle);
}
/// Kopfzeile der Liste, notfalls eine neue
unsafe fn head_of(handle: u64) -> u64 {
    let Some((head, font)) = with(handle, |list| (list.head, list.font)) else { return 0 };
    if head != 0 {
        return head;
    }
    // WS_CHILD, dazu Knöpfe, wenn ein Klick etwas bewirken soll
    let style = 0x4000_0000 | if style(handle) & NO_SORT == 0 { header::BUTTONS } else { 0 };
    let head = CreateWindowExW(0, gui::wide("SysHeader32").as_ptr(), core::ptr::null(), style, 0, 0, 0, HEAD, handle, 0, 0, 0);
    with(handle, |list| list.head = head);
    SendMessageW(head, 0x30, font, 0);
    head
}
/// Die Kopfzeile steht oben und schiebt sich mit den Spalten zur Seite.
unsafe fn place_head(handle: u64) {
    let (area, height) = (size(handle), head(style(handle)));
    if height > 0 {
        head_of(handle);
    }
    let Some((window, old, new)) = with(handle, |list| {
        let new = (-list.across, area.width().max(list.width()) + list.across, height);
        (list.head, core::mem::replace(&mut list.head_place, new), new)
    }) else {
        return;
    };
    if window != 0 && old != new {
        // SWP_NOZORDER, SWP_NOACTIVATE, dazu zeigen oder verstecken
        SetWindowPos(window, 0, new.0, 0, new.1, HEAD, if height > 0 { 0x54 } else { 0x94 });
    }
}
/// In der Kopfzeile hat sich etwas geändert, egal durch wen.
pub unsafe fn head_changed(handle: u64, window: u64) {
    let Some((new, order)) = header::all(window) else { return };
    let mine = with(handle, |list| {
        // Fehlt noch eine Spalte, ist jemand gerade dabei, sie einzutragen.
        let mine = list.head == window && list.columns.len() == new.len();
        if mine {
            list.columns.iter_mut().zip(new).for_each(|(column, head)| column.head = head);
            list.order = order;
        }
        mine
    });
    if mine == Some(true) {
        update(handle);
    }
}
/// Eine Meldung der Kopfzeile. Das Programm bekommt sie auch, wie bei Windows vom Fenster der Kopfzeile.
unsafe fn from_head(handle: u64, number: u64, entry: *mut Header) -> i64 {
    let (_, code) = (*entry).about();
    // NMHEADER: dahinter die Nummer der Spalte
    let column = if code <= -300 { entry.add(1).cast::<i32>().read() } else { 0 };
    if matches!(code, -322 | -326) {
        finish_edit(handle, true);
    }
    if with(handle, |list| list.wide) == Some(false) && (-330..=-320).contains(&code) {
        (*entry).set_code(code + 20);
    }
    let result = SendMessageW(GetParent(handle), 0x4e, number, entry as i64);
    match code {
        -322 if style(handle) & NO_SORT == 0 => drop(notify(handle, -108, &mut Changed { row: -1, column, ..Changed::default() })),
        -325 => drop(set_width(handle, column as usize, -2)),
        _ => {}
    }
    result
}
/// Ändert den Zustand einer Zeile, wenn das Programm nichts dagegen hat.
unsafe fn set_state(handle: u64, at: usize, state: u32, mask: u32) -> bool {
    let entry = with(handle, |list| list.rows.get(at).map(|row| {
        let new = row.state & !mask | state & mask;
        Changed { row: at as i32, new, old: row.state, changed: STATE, data: row.data as nt::SignedWord, ..Changed::default() }
    })).flatten();
    let Some(mut entry) = entry else { return false };
    if entry.new == entry.old {
        return true;
    }
    if notify(handle, -100, &mut entry) != 0 {
        return false;
    }
    // Den Fokus hat immer nur eine Zeile, bei Einzelauswahl gilt das auch für sie.
    let alone = entry.new & !entry.old & (FOCUSED | if style(handle) & SINGLE != 0 { SELECTED } else { 0 });
    if alone != 0 {
        let others: Vec<usize> = with(handle, |list| {
            (0..list.rows.len()).filter(|&i| i != at && list.rows[i].state & alone != 0).collect()
        }).unwrap_or_default();
        for other in others {
            set_state(handle, other, 0, alone);
        }
    }
    let done = with(handle, |list| list.rows.get_mut(at).map(|row| row.state = entry.new)).flatten();
    if done.is_some() {
        notify(handle, -101, &mut entry);
    }
    done.is_some()
}
unsafe fn select_only(handle: u64, from: usize, to: usize) {
    let rows = with(handle, |list| list.rows.iter().map(|row| row.state & SELECTED != 0).collect::<Vec<_>>()).unwrap_or_default();
    for (at, selected) in rows.into_iter().enumerate() {
        let wanted = (from..=to).contains(&at);
        if wanted != selected {
            set_state(handle, at, if wanted { SELECTED } else { 0 }, SELECTED);
        }
    }
}
/// Geht zu einer Zeile wie mit Pfeil oder Klick.
unsafe fn go(handle: u64, at: usize, shift: bool, control: bool, toggle: bool) {
    let single = style(handle) & SINGLE != 0;
    let anchor = with(handle, |list| {
        if !shift || single {
            list.anchor = at;
        }
        (list.anchor.min(list.rows.len().saturating_sub(1)), list.rows.get(at).is_some_and(|row| row.state & SELECTED != 0))
    });
    let Some((anchor, selected)) = anchor else { return };
    if control && toggle {
        set_state(handle, at, if selected { 0 } else { SELECTED }, SELECTED);
    } else if !control {
        select_only(handle, anchor.min(at), anchor.max(at));
    }
    set_state(handle, at, FOCUSED, FOCUSED);
    show(handle, at);
}
unsafe fn show(handle: u64, at: usize) {
    let (area, style) = (size(handle), style(handle));
    with(handle, |list| {
        // Programme fragen auch nach Zeile -1.
        if at >= list.rows.len() {
            return;
        }
        let page = list.page(&area, style);
        list.top = list.top.clamp((at + 1).saturating_sub(page), at);
    });
    update(handle);
}
/// Zeile unter der Maus, Spalte und Teil: 1 nichts, 2 Bild, 4 Text, 8 darüber, 0x10 darunter
unsafe fn hit(handle: u64, x: i32, y: i32) -> (i32, i32, u32) {
    let (area, style) = (size(handle), style(handle));
    let side = if y < 0 { 8 } else if y >= area.bottom { 0x10 } else { 0 }
        | if x < 0 { 0x40 } else if x >= area.right { 0x20 } else { 0 };
    if side != 0 {
        return (-1, 0, side);
    }
    with(handle, |list| {
        let y = y - head(style);
        let at = list.top + (y.max(0) / list.row) as usize;
        if y < 0 || at >= list.rows.len() {
            return (-1, 0, 1);
        }
        if !is_report(style) {
            return (at as i32, 0, if x < list.before_text(at) { 2 } else { 4 });
        }
        match list.places().find(|place| (place.1..place.2).contains(&x)) {
            Some((0, left, _)) if x < left + list.before_text(at) => (at as i32, 0, 2),
            Some((column, ..)) => (at as i32, column as i32, 4),
            None => (-1, 0, 1),
        }
    }).unwrap_or((-1, 0, 1))
}
/// `part`: 0 ganze Zeile, 1 Bild, 2 Text
unsafe fn area(handle: u64, at: usize, column: usize, part: i32) -> Option<Rect> {
    let (all, style) = (size(handle), style(handle));
    with(handle, |list| {
        if at >= list.rows.len() {
            return None;
        }
        let top = head(style) + (at as i32 - list.top as i32) * list.row;
        let (left, right) = if is_report(style) {
            let place = list.places().find(|place| place.0 == column)?;
            (place.1, place.2)
        } else {
            (0, all.right)
        };
        let row = Rect { left, top, right, bottom: top + list.row };
        let text = left + if column == 0 { list.before_text(at) } else { 0 };
        Some(match part {
            1 => Rect { left: (text - 22).max(left), right: text, ..row },
            2 => Rect { left: text, ..row },
            _ if column == 0 && is_report(style) => Rect { left: -list.across, right: list.width() - list.across, ..row },
            _ => row,
        })
    }).flatten()
}

unsafe fn paint(handle: u64) {
    let (all, style) = (size(handle), style(handle));
    let mut info = Paint::default();
    let dc = BeginPaint(handle, &mut info);
    let look = with(handle, |list| {
        let rows = list.top..list.rows.len().min(list.top + list.page(&all, style) + 1);
        let places: Vec<_> = if is_report(style) { list.places().collect() } else { alloc::vec![(0, 0, all.right)] };
        let formats: Vec<_> = list.columns.iter().map(|column| column.head.format).collect();
        (rows, places, formats, list.row, list.font, list.colors, list.images, list.extended)
    });
    if let Some((rows, places, formats, height, font, colors, icons, extended)) = look {
        let default = |chosen: u32, normal: u32| if chosen >= 0xff00_0000 { color(normal) } else { chosen };
        let start = head(style);
        fill(dc, &Rect { top: start, ..all }, default(colors[0], theme::SURFACE));
        SetBkMode(dc, 1);
        let old = SelectObject(dc, font);
        let focus = GetFocus() == handle;
        let mut top = start;
        for at in rows {
            let Some((state, before)) = with(handle, |list| list.rows.get(at).map(|row| (row.state, list.before_text(at)))).flatten()
                else { break };
            let line = Rect { top, bottom: top + height, ..all };
            top += height;
            let marked = state & 8 != 0 || state & SELECTED != 0 && (focus || style & SHOW_ALWAYS != 0);
            let (strong, inner) = (marked && (focus || state & 8 != 0), Rect { left: 2, right: all.right - 2, top: line.top + 1, bottom: line.bottom - 1 });
            if marked {
                let mark = color(if strong { crate::accent() } else { theme::HAIRLINE });
                round(dc, &inner, 6, mark, mark);
            } else if state & FOCUSED != 0 && focus {
                round(dc, &inner, 6, default(colors[0], theme::SURFACE), color(theme::BORDER));
            } else if extended & LINES != 0 {
                fill(dc, &Rect { top: line.bottom - 1, ..line }, color(theme::HAIRLINE));
            }
            let ink = match strong {
                _ if IsWindowEnabled(handle) == 0 => color(theme::FAINT),
                true => color(theme::ON_ACCENT),
                false => default(colors[1], theme::INK),
            };
            SetTextColor(dc, ink);
            for &(column, left, right) in &places {
                if right <= 0 || left >= all.right {
                    continue;
                }
                let mut cell = Rect { left: left + PADDING, right: right - 4, ..line };
                if column == 0 {
                    SaveDC(dc);
                    IntersectClipRect(dc, left, line.top, right, line.bottom);
                    if extended & CHECKS != 0 {
                        check(dc, left + PADDING, line.top + (height - 16) / 2, state >> 12 & 15 == 2);
                    }
                    if icons[1] != 0 {
                        let icon = image(handle, at);
                        let side = images::size_of(icons[1]).unwrap_or((16, 16));
                        images::draw(dc, icons[1], icon, left + before - 22, line.top + (height - side.1) / 2, state & 4 != 0);
                    }
                    RestoreDC(dc, -1);
                    cell.left = left + before;
                }
                let label = text(handle, at, column as i32);
                let format = formats.get(column).copied().unwrap_or(0);
                if cell.left < cell.right {
                    DrawTextW(dc, label.as_ptr(), label.len() as i32, &mut cell, 0x8824 | align(format));
                }
            }
        }
        SelectObject(dc, old);
    }
    EndPaint(handle, &info);
}
/// LVCFMT: 1 rechts, 2 Mitte. Beim Zeichnen ist es umgekehrt.
pub fn align(format: i32) -> u32 {
    match format & 3 {
        1 => 2,
        2 => 1,
        _ => 0,
    }
}
pub unsafe fn check(dc: u64, x: i32, y: i32, on: bool) {
    let (back, border) = if on { (crate::accent(), crate::accent()) } else { (theme::SURFACE, theme::CONTROL) };
    round(dc, &Rect::sized(x, y, 16, 16), 4, color(back), color(border));
    if on {
        let pen = CreatePen(0, 2, color(theme::ON_ACCENT));
        let old = SelectObject(dc, pen);
        MoveToEx(dc, x + 4, y + 8, core::ptr::null_mut());
        LineTo(dc, x + 7, y + 11);
        LineTo(dc, x + 12, y + 5);
        SelectObject(dc, old);
        DeleteObject(pen);
    }
}

// ---- Umbenennen ----

unsafe fn start_edit(handle: u64, at: usize) -> u64 {
    finish_edit(handle, true);
    let Some(place) = area(handle, at, 0, 2) else { return 0 };
    let (wide, data) = with(handle, |list| (list.wide, list.rows[at].data)).unwrap_or((true, 0));
    let mut question = Question { header: Header::default(), rest: [0; 5],
        item: Item { mask: DATA, row: at as i32, data: data as nt::SignedWord, ..Item::default() } };
    if style(handle) & EDITABLE == 0 || notify(handle, if wide { -175 } else { -105 }, &mut question) != 0 {
        return 0;
    }
    SetFocus(handle);
    show(handle, at);
    let place = area(handle, at, 0, 2).unwrap_or(place);
    let label: Vec<u16> = text(handle, at, 0).into_iter().chain([0]).collect();
    let all = size(handle);
    let width = (measure(GetStockObject(17), &label)[0] + 60).min(all.right - place.left).max(80);
    let edit = CreateWindowExW(0, gui::wide("Edit").as_ptr(), label.as_ptr(), 0x5080_0080, place.left - 8, place.top - 2, width,
        place.height() + 4, handle, 1, 0, 0);
    if edit != 0 {
        with(handle, |list| list.edit = (edit, at));
        SendMessageW(edit, 0x30, with(handle, |list| list.font).unwrap_or(0), 0);
        let old = SetWindowLongPtrW(edit, -4, edit_proc as *const () as i64);
        with(handle, |list| list.old = old);
        SetFocus(edit);
        SendMessageW(edit, 0xb1, 0, -1);
    }
    edit
}
/// Das Programm entscheidet, ob der neue Name gilt.
unsafe fn finish_edit(handle: u64, keep: bool) {
    let Some(((edit, at), wide)) = with(handle, |list| (core::mem::take(&mut list.edit), list.wide)) else { return };
    if edit == 0 {
        return;
    }
    let new = window_text(edit);
    DestroyWindow(edit);
    let mut buffer = alloc::vec![0u8; 3 * new.len() + 2];
    write_text(&new, buffer.as_mut_ptr() as u64, if wide { new.len() + 1 } else { buffer.len() }, wide);
    let data = with(handle, |list| list.rows.get(at).map_or(0, |row| row.data)).unwrap_or(0);
    let mut question = Question { header: Header::default(), rest: [0; 5], item: Item { mask: TEXT | DATA, row: at as i32, data: data as nt::SignedWord,
        text: if keep { (buffer.as_ptr() as u64) as nt::Word } else { 0 }, size: new.len() as i32 + 1, ..Item::default() } };
    if notify(handle, if wide { -176 } else { -106 }, &mut question) != 0 && keep {
        with(handle, |list| if let Some(cell) = list.rows.get_mut(at).and_then(|row| row.cells.first_mut()) {
            if cell.is_some() {
                *cell = Some(new);
            }
        });
    }
    repaint(handle);
}
#[bridge::callback]
unsafe extern "system" fn edit_proc(edit: u64, message: u32, first: u64, second: i64) -> i64 {
    let list = GetParent(edit);
    let Some(old) = with(list, |list| list.old) else { return DefWindowProcW(edit, message, first, second) };
    match (message, first) {
        (0x87, _) => return 4 | CallWindowProcW(old, edit, message, first, second), // Eingabe und Esc gehören dem Feld
        (0x100, 13 | 27) => {
            // Erst fertig werden: Der Fokus würde den Text sonst auch bei Esc übernehmen.
            finish_edit(list, first == 13);
            SetFocus(list);
            return 0;
        }
        (0x102, 13 | 27) => return 0,
        (8, _) => {
            let result = CallWindowProcW(old, edit, message, first, second);
            finish_edit(list, true);
            return result;
        }
        _ => {}
    }
    CallWindowProcW(old, edit, message, first, second)
}

// ---- Einträge und Spalten ----

unsafe fn apply(row: &mut Row, item: &Item, given: Option<Vec<u16>>) {
    let column = item.column.clamp(0, 1000) as usize;
    if item.mask & TEXT != 0 {
        if row.cells.len() <= column {
            row.cells.resize(column + 1, None);
        }
        row.cells[column] = given;
    }
    if column != 0 {
        return;
    }
    if item.mask & IMAGE != 0 {
        row.image = item.image;
    }
    if item.mask & DATA != 0 {
        row.data = i64::from(item.data);
    }
    if item.mask & INDENT != 0 {
        row.indent = item.indent.clamp(0, 100);
    }
}
unsafe fn given(item: &Item, wide: bool) -> Option<Vec<u16>> {
    (item.mask & TEXT != 0 && item.text != ASK as nt::Word).then(|| read_text(client::sign(item.text), wide))
}
unsafe fn insert(handle: u64, item: *const Item, wide: bool) -> i64 {
    let item = item.read();
    let mut row = Row { image: -2, ..Row::default() };
    apply(&mut row, &item, given(&item, wide));
    row.cells.is_empty().then(|| row.cells.push(Some(Vec::new())));
    // Eine sortierte Liste sucht die Stelle selbst.
    let order = style(handle) & 0x30;
    let key = |row: &Row| -> Vec<u16> { row.cells[0].iter().flatten().flat_map(|&c| lower(c)).collect() };
    let at = with(handle, |list| {
        let place = match order {
            0x10 => list.rows.iter().position(|other| key(other) > key(&row)),
            0x20 => list.rows.iter().position(|other| key(other) < key(&row)),
            _ => usize::try_from(item.row).ok(),
        };
        let at = place.unwrap_or(list.rows.len()).min(list.rows.len());
        let data = row.data;
        list.rows.insert(at, row);
        (at, data)
    });
    let Some((at, data)) = at else { return -1 };
    notify(handle, -102, &mut Changed { row: at as i32, data: data as nt::SignedWord, ..Changed::default() });
    if item.mask & STATE != 0 {
        set_state(handle, at, item.state, item.state_mask);
    }
    update(handle);
    at as i64
}
unsafe fn delete(handle: u64, at: usize) -> bool {
    let Some(data) = with(handle, |list| list.rows.get(at).map(|row| row.data)).flatten() else { return false };
    notify(handle, -103, &mut Changed { row: at as i32, data: data as nt::SignedWord, ..Changed::default() });
    with(handle, |list| if at < list.rows.len() {
        list.rows.remove(at);
    });
    update(handle);
    true
}
unsafe fn clear(handle: u64) {
    finish_edit(handle, false);
    // Mit TRUE will das Programm nicht von jeder Zeile einzeln hören.
    if notify(handle, -104, &mut Changed { row: -1, ..Changed::default() }) == 0 {
        for at in (0..with(handle, |list| list.rows.len()).unwrap_or(0)).rev() {
            let data = with(handle, |list| list.rows.get(at).map_or(0, |row| row.data)).unwrap_or(0);
            notify(handle, -103, &mut Changed { row: at as i32, data: data as nt::SignedWord, ..Changed::default() });
        }
    }
    with(handle, |list| (list.rows, list.top, list.anchor) = (Vec::new(), 0, 0));
    update(handle);
}
unsafe fn get(handle: u64, item: *mut Item, wide: bool) -> bool {
    let item = &mut *item;
    let at = item.row as usize;
    let Some(row) = with(handle, |list| list.rows.get(at).map(|row| (row.state, row.data, row.indent))).flatten() else { return false };
    if item.mask & TEXT != 0 && item.size > 0 {
        write_text(&text(handle, at, item.column), client::sign(item.text), item.size as usize, wide);
    }
    if item.mask & IMAGE != 0 {
        item.image = image(handle, at);
    }
    if item.mask & STATE != 0 {
        item.state = row.0 & item.state_mask;
    }
    if item.mask & DATA != 0 {
        item.data = row.1 as nt::SignedWord;
    }
    if item.mask & INDENT != 0 {
        item.indent = row.2;
    }
    true
}
unsafe fn set(handle: u64, item: *const Item, wide: bool) -> bool {
    let item = item.read();
    let (at, given) = (item.row as usize, given(&item, wide));
    let done = with(handle, |list| list.rows.get_mut(at).map(|row| apply(row, &item, given))).flatten().is_some();
    if done && item.mask & STATE != 0 {
        set_state(handle, at, item.state, item.state_mask);
    }
    repaint(handle);
    done
}
/// Sortiert stabil. Die Funktion des Programms darf dabei antworten, was sie will.
fn sorted(rows: Vec<usize>, before: &mut impl FnMut(usize, usize) -> bool) -> Vec<usize> {
    if rows.len() < 2 {
        return rows;
    }
    let mut left = rows;
    let right = left.split_off(left.len() / 2);
    let (left, right) = (sorted(left, before), sorted(right, before));
    let mut all = Vec::with_capacity(left.len() + right.len());
    let (mut l, mut r) = (0, 0);
    while l < left.len() && r < right.len() {
        if before(right[r], left[l]) {
            all.push(right[r]);
            r += 1;
        } else {
            all.push(left[l]);
            l += 1;
        }
    }
    all.extend(&left[l..]);
    all.extend(&right[r..]);
    all
}
unsafe fn sort(handle: u64, work: u64, parameter: i64, by_row: bool) -> bool {
    if work == 0 {
        return false;
    }
    let work = core::mem::transmute::<nt::Word, unsafe extern "system" fn(nt::SignedWord, nt::SignedWord, nt::SignedWord) -> i32>(work as nt::Word);
    let Some(data) = with(handle, |list| list.rows.iter().map(|row| row.data).collect::<Vec<_>>()) else { return false };
    let value = |at: usize| if by_row { at as i64 } else { data[at] };
    let order = sorted((0..data.len()).collect(), &mut |a, b| unsafe { work(value(a) as nt::SignedWord, value(b) as nt::SignedWord, parameter as nt::SignedWord) } < 0);
    with(handle, |list| if list.rows.len() == order.len() {
        list.rows = order.iter().map(|&at| core::mem::take(&mut list.rows[at])).collect();
    });
    update(handle);
    true
}
/// LVM_GETNEXTITEM: die nächste Zeile hinter `start`, die alles in `flags` ist
unsafe fn next(handle: u64, start: i32, flags: u32) -> i64 {
    with(handle, |list| {
        let fits = |at: &usize| flags & 15 & !list.rows[*at].state == 0;
        let after = (start + 1).max(0) as usize;
        let found = if flags & 0x100 != 0 { (0..start.clamp(0, list.rows.len() as i32) as usize).rev().find(fits) } else {
            (after.min(list.rows.len())..list.rows.len()).find(fits)
        };
        found.map_or(-1, |at| at as i64)
    }).unwrap_or(-1)
}
unsafe fn insert_column(handle: u64, at: usize, info: *const ColumnInfo, wide: bool) -> i64 {
    let info = info.read();
    let window = head_of(handle);
    let item = header_item(&info);
    let item = header::Item { mask: item.mask | header::WIDTH, width: if info.mask & 2 != 0 { info.width } else { 80 }, ..item };
    let at = SendMessageW(window, if wide { 0x120a } else { 0x1201 }, at.min(1000) as u64, &item as *const _ as i64);
    if at < 0 {
        return -1;
    }
    let place = at as usize;
    with(handle, |list| {
        let place = place.min(list.columns.len());
        list.columns.insert(place, Column { head: header::Column::default(), sub: if info.mask & 8 != 0 { info.sub } else { place as i32 } });
        // Die Zellen gehören zur Nummer der Spalte, sie rücken mit.
        list.rows.iter_mut().filter(|row| place > 0 && row.cells.len() > place).for_each(|row| row.cells.insert(place, None));
    });
    head_changed(handle, window);
    at
}
unsafe fn delete_column(handle: u64, at: usize) -> bool {
    let window = head_of(handle);
    let done = with(handle, |list| {
        if at >= list.columns.len() {
            return false;
        }
        list.columns.remove(at);
        // Die alte Reihenfolge nennt sie noch, die neue kommt gleich aus der Kopfzeile.
        list.order.clear();
        list.rows.iter_mut().filter(|row| row.cells.len() > at.max(1)).for_each(|row| drop(row.cells.remove(at)));
        true
    });
    done == Some(true) && SendMessageW(window, 0x1202, at as u64, 0) != 0
}
/// Was davon in der Kopfzeile steht
fn header_item(info: &ColumnInfo) -> header::Item {
    let bits = [(1, header::FORMAT), (2, header::WIDTH), (4, header::TEXT), (0x20, header::ORDER)];
    header::Item { mask: bits.iter().filter(|bit| info.mask & bit.0 != 0).map(|bit| bit.1).sum(), width: info.width, text: info.text,
        format: info.format, order: info.order, ..header::Item::default() }
}
unsafe fn get_column(handle: u64, at: usize, info: *mut ColumnInfo, wide: bool) -> bool {
    let info = &mut *info;
    with(handle, |list| {
        let Some(column) = list.columns.get(at) else { return false };
        if info.mask & 1 != 0 {
            info.format = column.head.format;
        }
        if info.mask & 2 != 0 {
            info.width = column.head.width;
        }
        if info.mask & 4 != 0 {
            write_text(&column.head.title, client::sign(info.text), info.size.max(0) as usize, wide);
        }
        if info.mask & 8 != 0 {
            info.sub = column.sub;
        }
        if info.mask & 0x20 != 0 {
            info.order = list.order.iter().position(|&other| other == at).unwrap_or(0) as i32;
        }
        true
    }).unwrap_or(false)
}
unsafe fn set_column(handle: u64, at: usize, info: *const ColumnInfo, wide: bool) -> bool {
    let info = info.read();
    if info.mask & 8 != 0 {
        with(handle, |list| list.columns.get_mut(at).map(|column| column.sub = info.sub));
    }
    SendMessageW(head_of(handle), if wide { 0x120c } else { 0x1204 }, at as u64, &header_item(&info) as *const _ as i64) != 0
}
/// -1: so breit wie der Inhalt, -2: auch wie der Titel
unsafe fn set_width(handle: u64, at: usize, width: i32) -> bool {
    let width = if width >= 0 { width.min(30_000) } else {
        let Some((count, font, title)) = with(handle, |list| {
            (list.rows.len(), list.font, list.columns.get(at).map(|column| column.head.title.clone()).unwrap_or_default())
        }) else {
            return false;
        };
        let head = if width == -2 { measure(font, &title)[0] + 2 * PADDING } else { 0 };
        // Bei sehr vielen Zeilen reichen die ersten.
        (0..count.min(2000)).map(|row| {
            let before = if at == 0 { with(handle, |list| list.before_text(row)).unwrap_or(0) } else { PADDING };
            measure(font, &text(handle, row, at as i32))[0] + before + 8
        }).max().unwrap_or(0).max(head).max(20)
    };
    SendMessageW(head_of(handle), 0x120c, at as u64, &header::Item { mask: header::WIDTH, width, ..header::Item::default() } as *const _ as i64) != 0
}

// ---- Maus und Tastatur ----

unsafe fn down(handle: u64, message: u32, first: u64, x: i32, y: i32) {
    finish_edit(handle, true);
    let left = message == 0x201 || message == 0x203;
    SetFocus(handle);
    let (row, column, part) = hit(handle, x, y);
    let (shift, control) = (first & 4 != 0, first & 8 != 0);
    let checks = with(handle, |list| list.extended & CHECKS != 0).unwrap_or(false);
    let mut press = None;
    if row >= 0 {
        let at = row as usize;
        let state = with(handle, |list| list.rows.get(at).map_or(0, |row| row.state)).unwrap_or(0);
        if left && checks && part == 2 && area(handle, at, 0, 0).is_some_and(|area| x < area.left + PADDING + 18) {
            toggle_check(handle, at);
        } else if left {
            // Mehrere ausgewählte lassen sich zusammen ziehen, deshalb bleibt die Auswahl beim Drücken noch stehen.
            let many = with(handle, |list| list.rows.iter().filter(|row| row.state & SELECTED != 0).nth(1).is_some());
            let late = message == 0x201 && state & SELECTED != 0 && !shift && !control && many == Some(true);
            if !late {
                go(handle, at, shift, control, true);
            }
            press = (message == 0x201).then_some(Press { item: (row, column, late), x, y });
        } else {
            if state & SELECTED == 0 {
                go(handle, at, false, false, false); // Rechts auf eine Auswahl behält sie.
            }
            press = Some(Press { item: (row, column, false), x, y });
        }
    } else if !shift && !control {
        select_only(handle, 1, 0);
    }
    let hold = |press: Option<Press<(i32, i32, bool)>>| if press.is_some() && GetCapture() == 0
        && with(handle, |list| list.press = press.map(|press| (press, !left))).is_some() {
        SetCapture(handle);
    };
    if !left {
        with(handle, |list| list.dragged = false);
        return hold(press);
    }
    let keys = u64::from(control) << 1 | u64::from(shift) << 2;
    let mut entry = Changed { row, column, place: Point { x, y }, keys: keys as nt::Word, ..Changed::default() };
    if message == 0x203 {
        notify(handle, -3, &mut entry);
        if row >= 0 {
            notify(handle, -114, &mut entry);
        }
    } else {
        notify(handle, -2, &mut entry);
        hold(press);
    }
}
/// Maus bewegt, losgelassen oder verloren: Wird aus dem Drücken ein Klick oder ein Ziehen?
unsafe fn after_press(handle: u64, message: u32, first: u64, x: i32, y: i32) {
    let held = |right: bool| message == 0x200 && first & if right { 2 } else { 1 } != 0;
    let press = with(handle, |list| list.press.take_if(|(press, right)| !held(*right) || press.is_far(x, y))).flatten();
    let Some((press, right)) = press.filter(|_| message != 0x215) else { return };
    let (row, column, late) = press.item;
    with(handle, |list| list.dragged = right && held(right));
    ReleaseCapture();
    if held(right) {
        // LVN_BEGINDRAG, LVN_BEGINRDRAG
        notify(handle, if right { -111 } else { -109 }, &mut Changed { row, column, place: Point { x: press.x, y: press.y }, ..Changed::default() });
    } else if late && message == 0x202 {
        go(handle, row as usize, false, false, false);
    }
}
unsafe fn toggle_check(handle: u64, at: usize) {
    let on = with(handle, |list| list.rows.get(at).is_some_and(|row| row.state & STATE_IMAGE == 0x2000)).unwrap_or(false);
    set_state(handle, at, if on { 0x1000 } else { 0x2000 }, STATE_IMAGE);
    repaint(handle);
}
unsafe fn key(handle: u64, key: u64) {
    notify(handle, -155, &mut Key { header: Header::default(), key: key as u16, flags: 0 });
    let (area, style) = (size(handle), style(handle));
    let Some((count, now, page)) = with(handle, |list| (list.rows.len(), list.focused(), list.page(&area, style))) else { return };
    let (shift, control) = (GetKeyState(0x10) < 0, GetKeyState(0x11) < 0);
    if key == 13 {
        simple(handle, -4);
        if let Some(at) = now {
            notify(handle, -114, &mut Changed { row: at as i32, ..Changed::default() });
        }
        return;
    }
    let Some(last) = count.checked_sub(1) else { return };
    let to = match key {
        0x26 => now.map_or(0, |at| at.saturating_sub(1)),
        0x28 => now.map_or(0, |at| at + 1),
        0x21 => now.map_or(0, |at| at.saturating_sub(page - 1)),
        0x22 => now.map_or(0, |at| at + (page - 1).max(1)),
        0x24 => 0,
        0x23 => last,
        0x20 => {
            let Some(at) = now else { return };
            if with(handle, |list| list.extended & CHECKS != 0) == Some(true) {
                toggle_check(handle, at);
            } else {
                go(handle, at, shift, control, true);
            }
            return;
        }
        0x25 | 0x27 => {
            with(handle, |list| list.across += if key == 0x25 { -40 } else { 40 });
            return update(handle);
        }
        _ => return,
    };
    go(handle, to.min(last), shift, control, false);
}
/// Getippter Anfang eines Namens. Nach einer Pause beginnt er neu.
unsafe fn typed(handle: u64, unit: u16, time: u32) {
    if unit < 32 || unit == 32 && with(handle, |list| list.typed.0.is_empty()) == Some(true) {
        return;
    }
    let Some((wanted, start, count)) = with(handle, |list| {
        if time.wrapping_sub(list.typed.1) > 1000 {
            list.typed.0.clear();
        }
        list.typed.1 = time;
        list.typed.0.extend(lower(unit));
        // Beim ersten Buchstaben geht es hinter der jetzigen Zeile weiter.
        let start = list.focused().map_or(0, |at| at + usize::from(list.typed.0.len() == 1));
        (list.typed.0.clone(), start, list.rows.len())
    }) else {
        return;
    };
    for i in 0..count.min(20_000) {
        let at = (start + i) % count;
        let label: Vec<u16> = text(handle, at, 0).iter().flat_map(|&c| lower(c)).collect();
        if label.starts_with(&wanted) {
            return go(handle, at, false, false, false);
        }
    }
}
unsafe fn scroll(handle: u64, message: u32, first: u64) {
    let (area, style) = (size(handle), style(handle));
    let down = message != 0x114;
    let mut bar = Scroll { size: 28, mask: 0x10, ..Scroll::default() };
    GetScrollInfo(handle, i32::from(down), &mut bar);
    with(handle, |list| {
        let page = if down { list.page(&area, style) as i32 } else { area.width() };
        let far = if down { list.rows.len() as i32 } else { list.width() } - page;
        let (now, step) = if down { (list.top as i32, 1) } else { (list.across, 30) };
        let to = match first & 0xffff {
            _ if message == 0x20a => now - high(first as i64) * 3 / 120,
            0 => now - step,
            1 => now + step,
            2 => now - page,
            3 => now + page,
            4 | 5 => bar.track,
            6 => 0,
            7 => far,
            _ => now,
        }.min(far).max(0);
        if down { list.top = to as usize } else { list.across = to }
    });
    update(handle);
}

#[bridge::callback]
pub unsafe extern "system" fn proc(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    let index = first as usize;
    match message {
        0x81 => {
            let font = GetStockObject(17);
            LISTS.add(handle, List { rows: Vec::new(), head: 0, head_place: (0, 0, 0), columns: Vec::new(), order: Vec::new(), top: 0, across: 0, anchor: 0,
                row: row_height(font), font, colors: [u32::MAX; 3], images: [0; 3], extended: 0, wide: true, edit: (0, 0), old: 0,
                typed: (Vec::new(), 0), press: None, dragged: false });
            DefWindowProcW(handle, message, first, second)
        }
        1 => {
            let wide = wants_wide(handle);
            with(handle, |list| list.wide = wide);
            0
        }
        // Die Kopfzeile fragt, wie sie melden soll.
        0x55 if second == 3 => 2,
        0x4e if second != 0 && with(handle, |list| list.head) == Some((*(second as *const Header)).about().0) => from_head(handle, first, second as *mut Header),
        0x55 if second == 4 => {
            let wide = wants_wide(handle);
            with(handle, |list| list.wide = wide);
            if wide { 2 } else { 1 }
        }
        2 => {
            clear(handle);
            0
        }
        0x82 => {
            LISTS.remove(handle);
            DefWindowProcW(handle, message, first, second)
        }
        // Auch wenn ein anderer Stil die Kopfzeile bringt oder nimmt
        5 | 0xa | 0x7d => {
            update(handle);
            0
        }
        // WM_SETREDRAW: Danach zeigt sich alles auf einmal.
        0xb => {
            let result = DefWindowProcW(handle, message, first, second);
            if first != 0 {
                update(handle);
                // Was sich in der Kopfzeile unterdessen änderte, ging verloren. Mit WS_CLIPCHILDREN nimmt die Liste sie nicht mit.
                if let Some(head) = with(handle, |list| list.head).filter(|&head| head != 0) {
                    repaint(head);
                }
            }
            result
        }
        0xf => {
            paint(handle);
            0
        }
        0x14 => 1,
        0x30 => {
            let font = if first == 0 { GetStockObject(17) } else { first };
            let row = row_height(font);
            with(handle, |list| (list.font, list.row) = (font, row));
            SendMessageW(with(handle, |list| list.head).unwrap_or(0), 0x30, font, 0);
            update(handle);
            0
        }
        0x31 => with(handle, |list| list.font).unwrap_or(0) as i64,
        0x87 => 0x81,
        7 | 8 => {
            repaint(handle);
            simple(handle, if message == 7 { -7 } else { -8 });
            0
        }
        0x100 => {
            key(handle, first);
            0
        }
        0x102 => {
            typed(handle, first as u16, client::kernel32::GetTickCount64() as u32);
            0
        }
        0x201 | 0x203 | 0x204 => {
            down(handle, message, first, low(second), high(second));
            0
        }
        0x200 | 0x202 | 0x215 => {
            after_press(handle, message, first, low(second), high(second));
            DefWindowProcW(handle, message, first, second)
        }
        0x205 => {
            if with(handle, |list| list.press.take()).flatten().is_some() {
                ReleaseCapture();
            }
            if with(handle, |list| core::mem::take(&mut list.dragged)) == Some(true) {
                return 0;
            }
            let (row, column, _) = hit(handle, low(second), high(second));
            let mut entry = Changed { row, column, place: Point { x: low(second), y: high(second) }, ..Changed::default() };
            if notify(handle, -5, &mut entry) != 0 { 0 } else { DefWindowProcW(handle, message, first, second) }
        }
        0x114 | 0x115 | 0x20a => {
            scroll(handle, message, first);
            0
        }
        _ => command_of(handle, message, first, second, index),
    }
}
/// Nachrichten nur für diese Liste (LVM_…)
unsafe fn command_of(handle: u64, message: u32, first: u64, second: i64, index: usize) -> i64 {
    match message {
        // Farben: Hintergrund, Text, Hintergrund des Texts
        0x1000 => with(handle, |list| list.colors[0].into()).unwrap_or(0),
        0x1023 => with(handle, |list| list.colors[1].into()).unwrap_or(0),
        0x1025 => with(handle, |list| list.colors[2].into()).unwrap_or(0),
        0x1001 | 0x1024 | 0x1026 => {
            with(handle, |list| list.colors[match message { 0x1001 => 0, 0x1024 => 1, _ => 2 }] = second as u32);
            repaint(handle);
            1
        }
        // LVM_GETIMAGELIST, LVM_SETIMAGELIST
        0x1002 => with(handle, |list| list.images.get(index).copied().unwrap_or(0) as i64).unwrap_or(0),
        0x1003 => {
            let old = with(handle, |list| list.images.get_mut(index).map_or(0, |place| core::mem::replace(place, second as u64)));
            repaint(handle);
            old.unwrap_or(0) as i64
        }
        0x1004 => with(handle, |list| list.rows.len() as i64).unwrap_or(0),
        0x1005 | 0x104b => get(handle, second as *mut Item, message == 0x104b).into(),
        0x1006 | 0x104c => set(handle, second as *const Item, message == 0x104c).into(),
        0x1007 | 0x104d => insert(handle, second as *const Item, message == 0x104d),
        0x1008 => delete(handle, index).into(),
        0x1009 => {
            clear(handle);
            1
        }
        0x100c => next(handle, first as i32, second as u32),
        // LVM_GETITEMRECT: Welcher Teil gemeint ist, steht links.
        0x100e => {
            let place = second as *mut Rect;
            let Some(area) = area(handle, index, 0, (*place).left) else { return 0 };
            place.write(area);
            1
        }
        // LVM_GETSUBITEMRECT: Die Spalte steht oben.
        0x1038 => {
            let place = second as *mut Rect;
            let Some(area) = area(handle, index, (*place).top.max(0) as usize, (*place).left) else { return 0 };
            place.write(area);
            1
        }
        // LVM_HITTEST, LVM_SUBITEMHITTEST
        0x1012 | 0x1039 => {
            let place = second as *mut i32;
            let (row, column, part) = hit(handle, place.read(), place.add(1).read());
            place.add(2).write(part as i32);
            place.add(3).write(row);
            if message == 0x1039 {
                place.add(4).write(column);
            }
            row.into()
        }
        0x1013 => {
            show(handle, index);
            1
        }
        0x1014 => {
            let area = size(handle);
            with(handle, |list| {
                list.top = (list.top as i64 + second / i64::from(list.row)).clamp(0, list.rows.len() as i64) as usize;
                list.across += first as i32;
            });
            let _ = area;
            update(handle);
            1
        }
        0x1015 | 0x102a => {
            repaint(handle);
            1
        }
        0x1017 | 0x1076 => start_edit(handle, index) as i64,
        0x1018 => with(handle, |list| list.edit.0 as i64).unwrap_or(0),
        0x1019 | 0x105f => get_column(handle, index, second as *mut ColumnInfo, message == 0x105f).into(),
        0x101a | 0x1060 => set_column(handle, index, second as *const ColumnInfo, message == 0x1060).into(),
        0x101b | 0x1061 => insert_column(handle, index, second as *const ColumnInfo, message == 0x1061),
        0x101c => delete_column(handle, index).into(),
        0x101d => with(handle, |list| list.columns.get(index).map_or(0, |column| column.head.width.into())).unwrap_or(0),
        // LVM_GETHEADER
        0x101f => head_of(handle) as i64,
        // LVM_CREATEDRAGIMAGE
        0x1021 => {
            let Some(place) = area(handle, index, 0, 0) else { return 0 };
            if second != 0 {
                (second as *mut Point).write(Point { x: place.left, y: place.top });
            }
            let (label, icon) = (text(handle, index, 0), image(handle, index));
            let Some((font, icons)) = with(handle, |list| (list.font, list.images[1])) else { return 0 };
            drag::card(font, &label, (icons != 0).then_some((icons, icon))) as i64
        }
        0x101e => set_width(handle, index, i32::from(second as i16)).into(),
        0x1027 => with(handle, |list| list.top as i64).unwrap_or(0),
        0x1028 => {
            let (area, style) = (size(handle), style(handle));
            with(handle, |list| list.page(&area, style) as i64).unwrap_or(0)
        }
        // LVM_SETITEMSTATE, -1 meint alle
        0x102b => {
            let item = (second as *const Item).read();
            let all = if first as i32 == -1 { 0..with(handle, |list| list.rows.len()).unwrap_or(0) } else { index..index + 1 };
            let done = all.fold(true, |done, at| set_state(handle, at, item.state, item.state_mask) & done);
            repaint(handle);
            done.into()
        }
        0x102c => with(handle, |list| list.rows.get(index).map_or(0, |row| i64::from(row.state & second as u32))).unwrap_or(0),
        0x102d | 0x1073 => {
            let item = &mut *(second as *mut Item);
            write_text(&text(handle, index, item.column), client::sign(item.text), item.size.max(0) as usize, message == 0x1073) as i64
        }
        0x102e | 0x1074 => {
            let given = (second as *const Item).read();
            set(handle, &Item { mask: TEXT, row: first as i32, ..given }, message == 0x1074).into()
        }
        // LVM_SETITEMCOUNT
        0x102f => {
            if style(handle) & VIRTUAL != 0 {
                with(handle, |list| list.rows.resize(index.min(10_000_000), Row { image: -1, ..Row::default() }));
                update(handle);
            } else {
                with(handle, |list| list.rows.reserve(index.min(1_000_000).saturating_sub(list.rows.len())));
            }
            1
        }
        0x1030 | 0x1051 => sort(handle, second as u64, first as i64, message == 0x1051).into(),
        0x1032 => with(handle, |list| list.rows.iter().filter(|row| row.state & SELECTED != 0).count() as i64).unwrap_or(0),
        // LVM_SETEXTENDEDLISTVIEWSTYLE mit Maske, LVM_GETEXTENDEDLISTVIEWSTYLE
        0x1036 => {
            let mask = if first == 0 { !0 } else { first as u32 };
            let old = with(handle, |list| {
                let old = replace_bits(&mut list.extended, second as u32, mask);
                if list.extended & !old & CHECKS != 0 {
                    list.rows.iter_mut().for_each(|row| row.state = row.state & !STATE_IMAGE | 0x1000);
                }
                old
            });
            let movable = with(handle, |list| list.extended & MOVABLE != 0) == Some(true);
            let head = head_of(handle);
            SetWindowLongPtrW(head, -16, i64::from(gui::style(head) & !header::MOVABLE | if movable { header::MOVABLE } else { 0 }));
            repaint(handle);
            old.unwrap_or(0).into()
        }
        0x1037 => with(handle, |list| list.extended.into()).unwrap_or(0),
        // LVM_SETCOLUMNORDERARRAY, LVM_GETCOLUMNORDERARRAY
        0x103a => {
            SendMessageW(head_of(handle), 0x1212, first, second)
        }
        0x103b => with(handle, |list| {
            let fits = index <= list.order.len();
            list.order.iter().take(if fits { index } else { 0 }).enumerate().for_each(|(i, &at)| {
                (second as *mut i32).add(i).write(at as i32);
            });
            fits.into()
        }).unwrap_or(0),
        // LVM_GETSELECTIONMARK, LVM_SETSELECTIONMARK
        0x1042 => with(handle, |list| if list.rows.is_empty() { -1 } else { list.anchor as i64 }).unwrap_or(-1),
        0x1043 => with(handle, |list| core::mem::replace(&mut list.anchor, second.max(0) as usize) as i64).unwrap_or(-1),
        // Ansicht wechseln (LVM_SETVIEW, LVM_GETVIEW)
        0x108e => {
            SetWindowLongPtrW(handle, -16, i64::from(style(handle) & !3 | first as u32 & 3));
            update(handle);
            1
        }
        0x108f => i64::from(style(handle) & 3),
        0x2005 => with(handle, |list| core::mem::replace(&mut list.wide, first != 0).into()).unwrap_or(0),
        0x2006 => with(handle, |list| list.wide.into()).unwrap_or(0),
        _ => DefWindowProcW(handle, message, first, second),
    }
}
