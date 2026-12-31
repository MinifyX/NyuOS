// SPDX-License-Identifier: GPL-2.0-or-later
//! Karteireiter (SysTabControl32), immer oben und in einer Zeile
use crate::{common::*, images};
use alloc::vec::Vec;
use grafik::{theme, Rect};
use gui::*;
use gui::own_color as color;

const HEIGHT: i32 = 34;
const PADDING: i32 = 14;
/// So weit ragt der gewählte Reiter über die anderen hinaus, wenn das Programm selbst zeichnet.
const RAISED: i32 = 2;
const OWN_DRAWING: u32 = 0x2000;
const FIXED_WIDTH: u32 = 0x400;
/// DRAWITEMSTRUCT
#[repr(C)]
struct DrawItem {
    kind: u32,
    number: u32,
    item: u32,
    action: u32,
    state: u32,
    window: nt::Word,
    dc: nt::Word,
    area: Rect,
    data: nt::SignedWord,
}
/// TCITEM
#[repr(C)]
#[derive(Clone, Copy)]
struct Item {
    mask: u32,
    state: u32,
    state_mask: u32,
    text: nt::Word,
    size: i32,
    image: i32,
    data: nt::SignedWord,
}
#[derive(Clone)]
struct Tab {
    label: Vec<u16>,
    image: i32,
    data: i64,
    width: i32,
}
struct Tabs {
    tabs: Vec<Tab>,
    now: i32,
    font: u64,
    images: u64,
    hover: i32,
    /// Fenster für Hinweise, das Programm verwaltet sie selbst.
    tips: u64,
    /// Platz links und rechts vom Text
    padding: i32,
    /// Platz über und unter dem Text, `None` wie üblich
    above: Option<i32>,
    /// Feste Höhe, wenn das Programm eine will, sonst 0
    own_height: i32,
    height: i32,
    /// Feste Breite, wenn das Programm eine will
    fixed: i32,
    /// Abstand zum Rand des Fensters, nur wenn das Programm selbst zeichnet
    inset: i32,
}
fn own_inset(style: u32) -> i32 {
    if style & OWN_DRAWING != 0 { RAISED } else { 0 }
}
static ALL: Store<Tabs> = Store::new();
fn with<T>(handle: u64, work: impl FnOnce(&mut Tabs) -> T) -> Option<T> {
    ALL.with(handle, work)
}
impl Tabs {
    fn measure(&mut self) {
        let image = images::size_of(self.images).map_or(0, |size| size.1);
        let line = unsafe { measure(self.font, &[b'X'.into()]) }[1].max(image);
        self.height = match self.own_height {
            1.. => self.own_height.clamp(12, 200),
            _ => self.above.map_or(HEIGHT, |above| line + 2 * above + 6),
        };
        // Will ein Programm mehr Platz, etwa für ein Kreuz zum Schließen, gilt das auch neben dem Bild.
        let gap = if self.padding == PADDING { 6 } else { self.padding };
        let icon = images::size_of(self.images).map_or(0, |size| size.0 + gap);
        for tab in &mut self.tabs {
            tab.width = unsafe { measure(self.font, &tab.label) }[0] + 2 * self.padding + if tab.image >= 0 { icon } else { 0 };
            if self.fixed > 0 {
                tab.width = self.fixed;
            }
        }
    }
    fn place(&self, at: usize) -> Rect {
        let left = self.inset + self.tabs[..at].iter().map(|tab| tab.width).sum::<i32>();
        Rect::sized(left, self.inset, self.tabs[at].width, self.height)
    }
    fn at(&self, x: i32, y: i32) -> i32 {
        (0..self.tabs.len()).find(|&at| self.place(at).contains(x, y)).map_or(-1, |at| at as i32)
    }
}
/// Das Programm füllt die Reiter, den Rand zeichnen wir. Der gewählte kommt zuletzt und deckt die Linie darunter zu.
unsafe fn paint_own(handle: u64, dc: u64, all: Rect) {
    let look = with(handle, |tabs| {
        ((0..tabs.tabs.len()).map(|at| (tabs.tabs[at].data, tabs.place(at))).collect::<Vec<_>>(), tabs.now, tabs.font, tabs.height)
    });
    let Some((tabs, now, font, height)) = look else { return };
    let line = RAISED + height;
    fill(dc, &Rect { top: line, bottom: line + 1, ..all }, color(theme::BORDER));
    let (number, parent) = (number(handle), GetParent(handle));
    let chosen = usize::try_from(now).ok().filter(|&at| at < tabs.len());
    for at in (0..tabs.len()).filter(|&at| Some(at) != chosen).chain(chosen) {
        let on = Some(at) == chosen;
        let (data, place) = tabs[at];
        // Wie in Windows: Beim gewählten reicht die Fläche über den Rand hinaus, bei den anderen beginnt sie darin.
        let (area, frame) = if on {
            let area = Rect { left: place.left - RAISED, top: place.top - RAISED, right: place.right + RAISED, bottom: place.bottom + RAISED };
            (area, area)
        } else {
            (Rect { left: place.left + RAISED, right: place.right - RAISED, bottom: place.bottom - RAISED, ..place }, place)
        };
        let item = DrawItem { kind: 101, number, item: at as u32, action: 1, state: on.into(), window: handle as nt::Word, dc: dc as nt::Word, area, data: data as nt::SignedWord };
        SaveDC(dc);
        IntersectClipRect(dc, frame.left, frame.top, frame.right, frame.bottom);
        SelectObject(dc, font);
        SendMessageW(parent, 0x2b, number.into(), &raw const item as i64);
        RestoreDC(dc, -1);
        // Unten offen: Der Rahmen geht dort weiter, zu sehen ist er nur bis zur Linie.
        SaveDC(dc);
        IntersectClipRect(dc, frame.left, frame.top, frame.right, line + i32::from(on));
        SelectObject(dc, GetStockObject(5));
        let edge = |area: Rect, rgb: u32| {
            let pen = CreatePen(0, 1, color(rgb));
            let old = SelectObject(dc, pen);
            RoundRect(dc, area.left, area.top, area.right, area.bottom + 20, 8, 8);
            SelectObject(dc, old);
            DeleteObject(pen);
        };
        if on {
            edge(Rect { left: frame.left + 1, top: frame.top + 1, right: frame.right - 1, ..frame }, theme::SURFACE);
        }
        edge(frame, if on { theme::CONTROL } else { theme::BORDER });
        RestoreDC(dc, -1);
    }
}
unsafe fn paint(handle: u64) {
    let mut info = Paint::default();
    let dc = BeginPaint(handle, &mut info);
    let all = size(handle);
    fill(dc, &all, color(theme::CANVAS));
    if style(handle) & OWN_DRAWING != 0 {
        paint_own(handle, dc, all);
        EndPaint(handle, &info);
        return;
    }
    let height = with(handle, |tabs| tabs.height).unwrap_or(HEIGHT);
    fill(dc, &Rect { top: height - 1, bottom: height, ..all }, color(theme::HAIRLINE));
    SetBkMode(dc, 1);
    let look = with(handle, |tabs| {
        ((0..tabs.tabs.len()).map(|at| (tabs.tabs[at].clone(), tabs.place(at))).collect::<Vec<_>>(), tabs.now, tabs.hover, tabs.font, tabs.images, (tabs.padding, tabs.height))
    });
    if let Some((tabs, now, hover, font, icons, (padding, height))) = look {
        let old = SelectObject(dc, font);
        for (at, (tab, mut place)) in tabs.into_iter().enumerate() {
            let on = at as i32 == now;
            if on {
                fill(dc, &Rect { left: place.left + 10, right: place.right - 10, top: height - 3, bottom: height }, color(crate::accent()));
            }
            place.left += padding;
            if let Some(size) = images::size_of(icons).filter(|_| tab.image >= 0) {
                images::draw(dc, icons, tab.image, place.left, (height - size.1) / 2, false);
                place.left += size.0 + 6;
            }
            SetTextColor(dc, color(if on || at as i32 == hover { theme::INK } else { theme::MUTED }));
            DrawTextW(dc, tab.label.as_ptr(), tab.label.len() as i32, &mut place, 0x24);
        }
        SelectObject(dc, old);
    }
    EndPaint(handle, &info);
}
/// Wechsel durch den Benutzer, das Programm darf ihn verhindern.
unsafe fn choose(handle: u64, to: i32) {
    let Some((now, count)) = with(handle, |tabs| (tabs.now, tabs.tabs.len() as i32)) else { return };
    if to == now || !(0..count).contains(&to) || simple(handle, -552) != 0 {
        return;
    }
    with(handle, |tabs| tabs.now = to);
    repaint(handle);
    simple(handle, -551);
}
unsafe fn apply(handle: u64, tab: &mut Tab, item: &Item, wide: bool) {
    if item.mask & 1 != 0 {
        tab.label = read_text(client::sign(item.text), wide);
    }
    if item.mask & 2 != 0 {
        tab.image = item.image;
    }
    if item.mask & 8 != 0 {
        tab.data = i64::from((&raw const item.data).read());
    }
    let _ = handle;
}
/// Ohne TCIF_PARAM darf der Eintrag vor den Daten enden.
unsafe fn read(item: *const Item) -> Item {
    let data = if (*item).mask & 8 != 0 { (*item).data } else { 0 };
    Item { mask: (*item).mask, state: 0, state_mask: 0, text: (*item).text, size: (*item).size, image: (*item).image, data }
}
#[bridge::callback]
pub unsafe extern "system" fn proc(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    let index = first as usize;
    match message {
        0x81 => {
            ALL.add(handle, Tabs { tabs: Vec::new(), now: -1, font: GetStockObject(17), images: 0, hover: -1, tips: 0, padding: PADDING, above: None,
                own_height: 0, height: HEIGHT, fixed: 0, inset: own_inset(style(handle)) });
            return DefWindowProcW(handle, message, first, second);
        }
        0x82 => {
            ALL.remove(handle);
            return DefWindowProcW(handle, message, first, second);
        }
        0xf => paint(handle),
        // WM_STYLECHANGED, GWL_STYLE
        0x7d if first as i32 == -16 => {
            let new = *(second as *const u32).add(1);
            with(handle, |tabs| tabs.inset = own_inset(new));
            repaint(handle);
        }
        0x14 => return 1,
        5 | 7 | 8 => repaint(handle),
        0x30 => {
            with(handle, |tabs| {
                tabs.font = if first == 0 { tabs.font } else { first };
                tabs.measure();
            });
            repaint(handle);
        }
        0x31 => return with(handle, |tabs| tabs.font as i64).unwrap_or(0),
        0x87 => return 1, // Pfeiltasten
        0x100 if first == 0x25 || first == 0x27 => {
            let now = with(handle, |tabs| tabs.now).unwrap_or(0);
            choose(handle, if first == 0x25 { now - 1 } else { now + 1 });
        }
        0x200 => {
            let at = with(handle, |tabs| tabs.at(low(second), high(second))).unwrap_or(-1);
            if with(handle, |tabs| core::mem::replace(&mut tabs.hover, at) != at) == Some(true) {
                repaint(handle);
            }
            TrackMouseEvent(&Track { size: size_of::<Track>() as u32, flags: 2, window: handle as nt::Word, time: 0 });
        }
        0x2a3 => {
            with(handle, |tabs| tabs.hover = -1);
            repaint(handle);
        }
        0x201 => {
            let at = with(handle, |tabs| tabs.at(low(second), high(second))).unwrap_or(-1);
            SetFocus(handle);
            choose(handle, at);
        }
        // NM_CLICK und NM_RCLICK. Viele Programme zeigen darauf ihr Kontextmenü.
        0x202 => {
            simple(handle, -2);
        }
        0x205 => {
            if simple(handle, -5) == 0 {
                return DefWindowProcW(handle, message, first, second);
            }
        }
        0x1302 => return with(handle, |tabs| tabs.images as i64).unwrap_or(0),
        0x1303 => {
            let old = with(handle, |tabs| {
                let old = core::mem::replace(&mut tabs.images, second as u64);
                tabs.measure();
                old as i64
            });
            repaint(handle);
            return old.unwrap_or(0);
        }
        0x1304 => return with(handle, |tabs| tabs.tabs.len() as i64).unwrap_or(0),
        0x1305 | 0x133c => {
            let Some(tab) = with(handle, |tabs| tabs.tabs.get(index).cloned()).flatten() else { return 0 };
            let item = second as *mut Item;
            if (*item).mask & 1 != 0 {
                write_text(&tab.label, client::sign((*item).text), (*item).size.max(0) as usize, message == 0x133c);
            }
            if (*item).mask & 2 != 0 {
                (*item).image = tab.image;
            }
            if (*item).mask & 8 != 0 {
                (*item).data = tab.data as nt::SignedWord;
            }
            return 1;
        }
        // TCM_SETITEM, TCM_INSERTITEM
        0x1306 | 0x133d | 0x1307 | 0x133e => {
            let (new, item) = (message == 0x1307 || message == 0x133e, read(second as *const Item));
            let mut tab = if new { Some(Tab { label: Vec::new(), image: -1, data: 0, width: 0 }) } else {
                with(handle, |tabs| tabs.tabs.get(index).cloned()).flatten()
            };
            let Some(tab) = &mut tab else { return 0 };
            apply(handle, tab, &item, message >= 0x133c);
            let at = with(handle, |tabs| {
                let at = index.min(tabs.tabs.len());
                if new {
                    tabs.tabs.insert(at, tab.clone());
                    // Der erste ist sofort gewählt, sonst bleibt es bei dem, der es war.
                    tabs.now += i32::from(tabs.now < 0 || at as i32 <= tabs.now);
                } else {
                    tabs.tabs[at] = tab.clone();
                }
                tabs.measure();
                at as i64
            }).unwrap_or(-1);
            repaint(handle);
            return if new { at } else { 1 };
        }
        0x1308 => {
            let done = with(handle, |tabs| {
                let found = index < tabs.tabs.len();
                if found {
                    tabs.tabs.remove(index);
                    tabs.now = match tabs.now {
                        now if now == index as i32 => -1,
                        now => now - i32::from(now > index as i32),
                    };
                }
                found
            });
            repaint(handle);
            return (done == Some(true)).into();
        }
        0x1309 => {
            with(handle, |tabs| (tabs.tabs, tabs.now) = (Vec::new(), -1));
            repaint(handle);
            return 1;
        }
        0x130a => {
            let Some(place) = with(handle, |tabs| (index < tabs.tabs.len()).then(|| tabs.place(index))).flatten() else { return 0 };
            (second as *mut Rect).write(place);
            return 1;
        }
        0x130b | 0x132f => return with(handle, |tabs| tabs.now.into()).unwrap_or(-1),
        0x130c => {
            let old = with(handle, |tabs| {
                let new = first as i32;
                let valid = (-1..tabs.tabs.len() as i32).contains(&new);
                if valid { core::mem::replace(&mut tabs.now, new) } else { -1 }
            });
            repaint(handle);
            return old.unwrap_or(-1).into();
        }
        0x130d => {
            let place = second as *mut i32;
            let at = with(handle, |tabs| tabs.at(place.read(), place.add(1).read())).unwrap_or(-1);
            place.add(2).write(if at < 0 { 1 } else { 6 });
            return at.into();
        }
        // TCM_ADJUSTRECT: vom Inhalt zum Fenster oder umgekehrt
        0x1328 => {
            let place = &mut *(second as *mut Rect);
            let sign = if first != 0 { -1 } else { 1 };
            let height = with(handle, |tabs| tabs.height).unwrap_or(HEIGHT);
            *place = Rect { left: place.left + 4 * sign, top: place.top + (height + 4) * sign, right: place.right - 4 * sign,
                bottom: place.bottom - 4 * sign };
        }
        0x132c => return 1,
        // TCM_SETITEMSIZE
        0x1329 => {
            let wanted = if style(handle) & FIXED_WIDTH != 0 { low(second).max(0) } else { 0 };
            let old = with(handle, |tabs| {
                let old = tabs.fixed | tabs.height << 16;
                (tabs.fixed, tabs.own_height) = (wanted, high(second));
                tabs.measure();
                old
            });
            repaint(handle);
            return old.unwrap_or(0).into();
        }
        // TCM_SETPADDING
        0x132b => {
            with(handle, |tabs| {
                (tabs.padding, tabs.above) = (low(second).clamp(4, 200), Some(high(second).clamp(0, 50)));
                tabs.measure();
            });
            repaint(handle);
        }
        // Dieselbe Auswahl wie mit der Maus, das Programm erfährt davon.
        0x1330 => choose(handle, first as i32),
        0x132d => return with(handle, |tabs| tabs.tips as i64).unwrap_or(0),
        0x132e => {
            with(handle, |tabs| tabs.tips = first);
        }
        0x2005 | 0x2006 => return 1,
        _ => return DefWindowProcW(handle, message, first, second),
    }
    0
}
