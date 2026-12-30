// SPDX-License-Identifier: GPL-2.0-or-later
//! Kopfzeile mit Spalten (SysHeader32), allein oder über einer Liste
//!
//! Titel, Breiten und Reihenfolge stehen nur hier. Die Liste darunter holt sie sich nach jeder Änderung.
use crate::{common::*, field::chevron, images, list};
use alloc::vec::Vec;
use grafik::{theme, Point, Rect};
use gui::*;
use gui::own_color as color;

pub const HEIGHT: i32 = 30;
const PADDING: i32 = 8;

/// Stile: Spalten sind Knöpfe, unsichtbar, umsortieren mit der Maus, feste Breiten
pub const BUTTONS: u32 = 2;
const HIDDEN: u32 = 8;
pub const MOVABLE: u32 = 0x40;
const FIXED: u32 = 0x800;

pub const WIDTH: u32 = 1;
pub const TEXT: u32 = 2;
pub const FORMAT: u32 = 4;
const DATA: u32 = 8;
const IMAGE: u32 = 0x20;
pub const ORDER: u32 = 0x80;

const SORT_DOWN: i32 = 0x200;
const SORT_UP: i32 = 0x400;
const HAS_IMAGE: i32 = 0x800;

/// HDITEM bis zur Reihenfolge. Was dahinter kommt, bleibt unberührt.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Item {
    pub mask: u32,
    pub width: i32,
    pub text: nt::Word,
    pub bitmap: nt::Word,
    pub size: i32,
    pub format: i32,
    pub data: nt::SignedWord,
    pub image: i32,
    pub order: i32,
}
/// NMHEADER
#[repr(C)]
struct Event {
    header: Header,
    at: i32,
    button: i32,
    item: *mut Item,
}
#[derive(Clone, Default)]
pub struct Column {
    pub title: Vec<u16>,
    pub width: i32,
    pub format: i32,
    image: i32,
    data: i64,
}
#[derive(Clone, Copy)]
enum Pressed {
    /// Spalte und wo der Zeiger war
    Column(usize, i32),
    /// Breiter ziehen: Spalte, Stelle und Breite am Anfang
    Edge(usize, i32, i32),
    /// Umsortieren: Spalte und vor welchen Platz sie käme
    Move(usize, usize),
}
struct Head {
    columns: Vec<Column>,
    /// Welche Spalte an welchem Platz steht
    order: Vec<usize>,
    font: u64,
    images: u64,
    wide: bool,
    pressed: Option<Pressed>,
}
static HEADS: Store<Head> = Store::new();
fn with<T>(handle: u64, work: impl FnOnce(&mut Head) -> T) -> Option<T> {
    HEADS.with(handle, work)
}
impl Head {
    /// Spalten in ihrer Reihenfolge mit linker und rechter Kante
    fn places(&self) -> impl DoubleEndedIterator<Item = (usize, i32, i32)> {
        let mut left = 0;
        self.order.iter().map(|&at| {
            let start = left;
            left += self.columns[at].width;
            (at, start, left)
        }).collect::<Vec<_>>().into_iter()
    }
    /// Vor welchen Platz eine Spalte käme, die hier losgelassen wird
    fn gap(&self, x: i32) -> usize {
        self.places().filter(|&(_, left, right)| x > left + (right - left) / 2).count()
    }
}
/// Alle Spalten und ihre Reihenfolge, für die Liste
pub fn all(handle: u64) -> Option<(Vec<Column>, Vec<usize>)> {
    with(handle, |head| (head.columns.clone(), head.order.clone()))
}

/// Meldet etwas zu einer Spalte. Ungleich 0 heißt meist: lieber nicht.
unsafe fn tell(handle: u64, code: i32, at: usize, item: Option<&mut Item>) -> i64 {
    let wide = with(handle, |head| head.wide).unwrap_or(true);
    // HDN_BEGINDRAG und HDN_ENDDRAG gibt es nur einmal.
    let code = if wide && code > -310 { code - 20 } else { code };
    notify(handle, code, &mut Event { header: Header::default(), at: at as i32, button: 0, item: item.map_or(core::ptr::null_mut(), |item| item) })
}
unsafe fn set(handle: u64, at: usize, item: *const Item, wide: bool) -> bool {
    let mut item = item.read();
    if with(handle, |head| at < head.columns.len()) != Some(true) || tell(handle, -300, at, Some(&mut item)) != 0 {
        return false;
    }
    let title = (item.mask & TEXT != 0).then(|| read_text(client::sign(item.text), wide));
    let done = with(handle, |head| {
        let Some(column) = head.columns.get_mut(at) else { return false };
        fill_in(column, &item, title);
        if item.mask & ORDER != 0 {
            head.order.retain(|&other| other != at);
            head.order.insert((item.order.max(0) as usize).min(head.order.len()), at);
        }
        true
    }) == Some(true);
    if done {
        repaint(handle);
        list::head_changed(GetParent(handle), handle);
        tell(handle, -301, at, Some(&mut item));
    }
    done
}
fn fill_in(column: &mut Column, item: &Item, title: Option<Vec<u16>>) {
    if item.mask & WIDTH != 0 {
        column.width = item.width.clamp(0, 30_000);
    }
    if item.mask & FORMAT != 0 {
        column.format = item.format;
    }
    if item.mask & IMAGE != 0 {
        column.image = item.image;
    }
    if item.mask & DATA != 0 {
        column.data = i64::from(item.data);
    }
    if let Some(title) = title {
        column.title = title;
    }
}
unsafe fn insert(handle: u64, at: usize, item: *const Item, wide: bool) -> i64 {
    let item = item.read();
    let mut column = Column { image: -1, ..Column::default() };
    fill_in(&mut column, &item, (item.mask & TEXT != 0).then(|| read_text(client::sign(item.text), wide)));
    let at = with(handle, |head| {
        if head.columns.len() >= 1000 {
            return -1;
        }
        let at = at.min(head.columns.len());
        head.columns.insert(at, column);
        head.order.iter_mut().filter(|other| **other >= at).for_each(|other| *other += 1);
        let place = if item.mask & ORDER != 0 { item.order.max(0) as usize } else { at };
        head.order.insert(place.min(head.order.len()), at);
        at as i64
    });
    repaint(handle);
    at.unwrap_or(-1)
}
unsafe fn delete(handle: u64, at: usize) -> bool {
    let done = with(handle, |head| {
        if at >= head.columns.len() {
            return false;
        }
        head.columns.remove(at);
        head.order.retain(|&other| other != at);
        head.order.iter_mut().filter(|other| **other > at).for_each(|other| *other -= 1);
        head.pressed = None;
        true
    });
    repaint(handle);
    done == Some(true)
}
unsafe fn get(handle: u64, at: usize, item: *mut Item, wide: bool) -> bool {
    let item = &mut *item;
    let found = with(handle, |head| {
        head.columns.get(at).cloned().map(|column| (column, head.order.iter().position(|&other| other == at).unwrap_or(0)))
    }).flatten();
    let Some((column, place)) = found else { return false };
    for (bit, target, value) in [(WIDTH, &mut item.width, column.width), (FORMAT, &mut item.format, column.format),
        (IMAGE, &mut item.image, column.image), (ORDER, &mut item.order, place as i32)] {
        if item.mask & bit != 0 {
            *target = value;
        }
    }
    if item.mask & DATA != 0 {
        item.data = column.data as nt::SignedWord;
    }
    if item.mask & TEXT != 0 {
        write_text(&column.title, client::sign(item.text), item.size.max(0) as usize, wide);
    }
    true
}
unsafe fn set_order(handle: u64, wanted: Vec<usize>) -> bool {
    let done = with(handle, |head| {
        let mut check = wanted.clone();
        check.sort_unstable();
        let valid = check.into_iter().eq(0..head.columns.len());
        if valid {
            head.order = wanted;
        }
        valid
    });
    repaint(handle);
    list::head_changed(GetParent(handle), handle);
    done == Some(true)
}

/// Spalte, deren rechte Kante hier liegt. Von rechts, damit sich eine ohne Breite wieder aufziehen lässt.
unsafe fn edge(handle: u64, x: i32) -> Option<(usize, i32)> {
    if style(handle) & FIXED != 0 {
        return None;
    }
    with(handle, |head| head.places().rev().find(|place| (x - place.2).abs() <= 4).map(|place| (place.0, place.2 - place.1))).flatten()
}
fn column_at(handle: u64, x: i32) -> Option<usize> {
    with(handle, |head| head.places().find(|place| (place.1..place.2).contains(&x)).map(|place| place.0)).flatten()
}
/// HDM_HITTEST: Spalte und Teil: 1 nichts, 2 Spalte, 4 Kante, 0x100 darüber, 0x200 darunter, 0x400 rechts, 0x800 links
unsafe fn hit(handle: u64, x: i32, y: i32) -> (i32, u32) {
    let area = size(handle);
    let outside = if y < 0 { 0x100 } else if y >= area.bottom { 0x200 } else { 0 } | if x < 0 { 0x800 } else if x >= area.right { 0x400 } else { 0 };
    match (outside, edge(handle, x), column_at(handle, x)) {
        (0, Some((at, _)), _) => (at as i32, 4),
        (0, None, Some(at)) => (at as i32, 2),
        (0, None, None) => (-1, 1),
        _ => (-1, outside),
    }
}

unsafe fn paint(handle: u64) {
    let all = size(handle);
    let mut info = Paint::default();
    let dc = BeginPaint(handle, &mut info);
    let look = with(handle, |head| {
        let mark = if let Some(Pressed::Move(_, gap)) = head.pressed {
            let places: Vec<_> = head.places().collect();
            places.get(gap).map(|place| place.1).or(places.last().map(|place| place.2))
        } else {
            None
        };
        (head.places().map(|(at, left, right)| (head.columns[at].clone(), left, right)).collect::<Vec<_>>(), head.font, head.images, mark)
    });
    if let Some((columns, font, icons, mark)) = look {
        fill(dc, &all, color(theme::SURFACE));
        fill(dc, &Rect { top: all.bottom - 1, ..all }, color(theme::HAIRLINE));
        SetBkMode(dc, 1);
        let old = SelectObject(dc, font);
        SetTextColor(dc, color(theme::MUTED));
        for (column, left, right) in columns {
            fill(dc, &Rect { left: right - 1, right, top: 8, bottom: all.bottom - 8 }, color(theme::BORDER));
            let mut place = Rect { left: left + PADDING, right: right - 4, top: 0, bottom: all.bottom - 1 };
            if column.format & HAS_IMAGE != 0 && icons != 0 && place.width() > 20 {
                let side = images::size_of(icons).unwrap_or((16, 16));
                images::draw(dc, icons, column.image, place.left, (all.bottom - side.1) / 2, false);
                place.left += side.0 + 6;
            }
            if column.format & (SORT_UP | SORT_DOWN) != 0 && place.width() > 20 {
                place.right -= 16;
                arrow(dc, place.right + 8, all.bottom / 2, column.format & SORT_UP != 0);
            }
            if place.left < place.right {
                DrawTextW(dc, column.title.as_ptr(), column.title.len() as i32, &mut place, 0x8824 | list::align(column.format));
            }
        }
        if let Some(x) = mark {
            let x = x.clamp(1, all.right - 1);
            fill(dc, &Rect { left: x - 1, right: x + 1, top: 4, bottom: all.bottom - 4 }, color(crate::accent()));
        }
        SelectObject(dc, old);
    }
    EndPaint(handle, &info);
}
/// Winkel für die Richtung, in der sortiert ist
unsafe fn arrow(dc: u64, x: i32, y: i32, up: bool) {
    let way = if up { -1 } else { 1 };
    chevron(dc, x, y, &[(-4, -2 * way), (0, 2 * way), (4, -2 * way)], theme::MUTED);
}

unsafe fn down(handle: u64, double: bool, x: i32) {
    let pressed = if let Some((at, width)) = edge(handle, x) {
        if double {
            tell(handle, -305, at, None);
            return;
        }
        let mut item = Item { mask: WIDTH, width, ..Item::default() };
        if tell(handle, -306, at, Some(&mut item)) != 0 {
            return;
        }
        Pressed::Edge(at, x, width)
    } else if let Some(at) = column_at(handle, x) {
        if double && style(handle) & BUTTONS != 0 {
            tell(handle, -303, at, None);
        }
        Pressed::Column(at, x)
    } else {
        return;
    };
    with(handle, |head| head.pressed = Some(pressed));
    SetCapture(handle);
}
unsafe fn moved(handle: u64, x: i32) {
    match with(handle, |head| head.pressed).flatten() {
        Some(Pressed::Edge(at, start, width)) => {
            set(handle, at, &Item { mask: WIDTH, width: (width + x - start).max(0), ..Item::default() }, true);
        }
        Some(Pressed::Column(at, start)) if style(handle) & MOVABLE != 0 && (x - start).abs() > 4 => {
            if tell(handle, -310, at, None) != 0 {
                with(handle, |head| head.pressed = None);
                ReleaseCapture();
                return;
            }
            with(handle, |head| head.pressed = Some(Pressed::Move(at, head.gap(x))));
            repaint(handle);
        }
        Some(Pressed::Move(at, gap)) => {
            let new = with(handle, |head| {
                let new = head.gap(x);
                head.pressed = Some(Pressed::Move(at, new));
                new
            });
            if new != Some(gap) {
                repaint(handle);
            }
        }
        _ => {}
    }
}
unsafe fn released(handle: u64, x: i32, y: i32) {
    // Vor dem Loslassen vergessen, sonst gälte es als abgebrochen.
    let Some(pressed) = with(handle, |head| head.pressed.take()).flatten() else { return };
    ReleaseCapture();
    match pressed {
        Pressed::Edge(at, _, _) => {
            let width = with(handle, |head| head.columns.get(at).map_or(0, |column| column.width)).unwrap_or(0);
            tell(handle, -307, at, Some(&mut Item { mask: WIDTH, width, ..Item::default() }));
        }
        Pressed::Column(at, _) => {
            if style(handle) & BUTTONS != 0 && column_at(handle, x) == Some(at) && (0..size(handle).bottom).contains(&y) {
                tell(handle, -302, at, None);
            }
        }
        Pressed::Move(at, gap) => {
            repaint(handle);
            let Some(now) = with(handle, |head| head.order.iter().position(|&other| other == at)).flatten() else { return };
            // Hinter der eigenen Stelle fehlt sie selbst.
            let to = if gap > now { gap - 1 } else { gap };
            if tell(handle, -311, at, Some(&mut Item { mask: ORDER, order: to as i32, ..Item::default() })) != 0 || to == now {
                return;
            }
            let Some(mut order) = with(handle, |head| head.order.clone()) else { return };
            order.retain(|&other| other != at);
            order.insert(to.min(order.len()), at);
            set_order(handle, order);
        }
    }
}

#[bridge::callback]
pub unsafe extern "system" fn proc(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    let index = first as usize;
    match message {
        0x81 => {
            HEADS.add(handle, Head { columns: Vec::new(), order: Vec::new(), font: GetStockObject(17), images: 0, wide: true, pressed: None });
            DefWindowProcW(handle, message, first, second)
        }
        1 => {
            let wide = wants_wide(handle);
            with(handle, |head| head.wide = wide);
            0
        }
        0x55 if second == 4 => {
            let wide = wants_wide(handle);
            with(handle, |head| head.wide = wide);
            if wide { 2 } else { 1 }
        }
        0x82 => {
            HEADS.remove(handle);
            DefWindowProcW(handle, message, first, second)
        }
        0xf => {
            paint(handle);
            0
        }
        0x14 => 1,
        5 | 0xa => {
            repaint(handle);
            0
        }
        0x30 => {
            let font = if first == 0 { GetStockObject(17) } else { first };
            with(handle, |head| head.font = font);
            repaint(handle);
            0
        }
        0x31 => with(handle, |head| head.font as i64).unwrap_or(0),
        // WM_SETCURSOR: Über einer Kante zeigt der Zeiger, dass man ziehen kann.
        0x20 if first == handle && second as u16 == 1 => {
            let mut place = Point::default();
            GetCursorPos(&mut place);
            ScreenToClient(handle, &mut place);
            if edge(handle, place.x).is_none() {
                return DefWindowProcW(handle, message, first, second);
            }
            SetCursor(LoadCursorW(0, 32644 as *const u16));
            1
        }
        0x201 | 0x203 => {
            down(handle, message == 0x203, low(second));
            0
        }
        0x200 => {
            moved(handle, low(second));
            0
        }
        0x202 => {
            released(handle, low(second), high(second));
            0
        }
        0x205 => if simple(handle, -5) != 0 { 0 } else { DefWindowProcW(handle, message, first, second) },
        // WM_CAPTURECHANGED
        0x215 => {
            if with(handle, |head| head.pressed.take()).flatten().is_some() {
                repaint(handle);
            }
            0
        }
        0x1200 => with(handle, |head| head.columns.len() as i64).unwrap_or(-1),
        0x1201 | 0x120a => insert(handle, index, second as *const Item, message == 0x120a),
        0x1202 => {
            let done = delete(handle, index);
            list::head_changed(GetParent(handle), handle);
            done.into()
        }
        0x1203 | 0x120b => get(handle, index, second as *mut Item, message == 0x120b).into(),
        0x1204 | 0x120c => set(handle, index, second as *const Item, message == 0x120c).into(),
        // HDM_LAYOUT: Platz oben im Rechteck, in WINDOWPOS die eigene Lage
        0x1205 => {
            let [area, place] = (second as *const [nt::Word; 2]).read();
            let area = &mut *(area as *mut Rect);
            let height = if style(handle) & HIDDEN != 0 { 0 } else { HEIGHT };
            (place as *mut nt::Word).write(handle as nt::Word);
            (place as *mut nt::Word).add(2).cast::<[i32; 5]>().write([area.left, area.top, area.width(), height, 0x14]);
            area.top += height;
            1
        }
        0x1206 => {
            let place = second as *mut i32;
            let (at, part) = hit(handle, place.read(), place.add(1).read());
            place.add(2).write(part as i32);
            place.add(3).write(at);
            at.into()
        }
        0x1207 => {
            let bottom = size(handle).bottom;
            let place = with(handle, |head| head.places().find(|place| place.0 == index)).flatten();
            let Some((_, left, right)) = place else { return 0 };
            (second as *mut Rect).write(Rect { left, top: 0, right, bottom });
            1
        }
        0x1208 => {
            let old = with(handle, |head| core::mem::replace(&mut head.images, second as u64)).unwrap_or(0);
            repaint(handle);
            old as i64
        }
        0x1209 => with(handle, |head| head.images as i64).unwrap_or(0),
        0x120f => with(handle, |head| head.order.get(index).map_or(first as i64, |&at| at as i64)).unwrap_or(0),
        0x1211 => with(handle, |head| {
            let fits = index >= head.order.len();
            head.order.iter().take(if fits { index } else { 0 }).enumerate().for_each(|(i, &at)| (second as *mut i32).add(i).write(at as i32));
            fits.into()
        }).unwrap_or(0),
        0x1212 => set_order(handle, (0..index.min(1000)).map(|i| (second as *const i32).add(i).read() as usize).collect()).into(),
        0x2005 => with(handle, |head| core::mem::replace(&mut head.wide, first != 0).into()).unwrap_or(0),
        0x2006 => with(handle, |head| head.wide.into()).unwrap_or(0),
        _ => DefWindowProcW(handle, message, first, second),
    }
}
