// SPDX-License-Identifier: GPL-2.0-or-later
//! Menüs: Leiste oben im Fenster, aufgeklappte Menüs und ihre Bedienung mit Maus und Tastatur
use crate::{class::Name, gdi::*, message::*, window::*, *};
use core::sync::atomic::Ordering::Relaxed;
use grafik::theme::*;

pub const BAR_HEIGHT: i32 = 30;
const ROW: i32 = 28;
const SEPARATOR: i32 = 9;
/// Abstand der Einträge zum Rand des Menüs
const EDGE: i32 = 5;
/// Platz links für Haken und Bilder
const MARK: i32 = 30;
const ROUND: i32 = 6;
/// Dasselbe für die luftigen Menüs unserer Programme, siehe `NyuSetMenuLook`
const AIRY_ROW: i32 = 32;
const AIRY_SEPARATOR: i32 = 11;
const AIRY_MARK: i32 = 38;
/// Höhe der Einträge, die oben nebeneinander stehen, und ihr Bild
const TILE: i32 = 50;
/// Farbige Felder unten nebeneinander: Platz je Feld, Höhe der Reihe und das Feld selbst
const SWATCH: (i32, i32) = (30, 36);
const SWATCH_SIGN: i32 = 24;
const TILE_SIGN: i32 = 18;
const TILE_TEXT: i32 = 12;

// Art eines Eintrags (MFT_…)
const BITMAP: u32 = 4;
const BAR_BREAK: u32 = 0x20;
const BREAK: u32 = 0x40;
const OWNER_DRAW: u32 = 0x100;
const RADIO: u32 = 0x200;
const SEPARATES: u32 = 0x800;
/// In der Leiste ab hier alles nach rechts. In alten Vorlagen heißt es MF_HELP.
const RIGHT_SIDE: u32 = 0x4000;
const KINDS: u32 = BITMAP | BAR_BREAK | BREAK | OWNER_DRAW | RADIO | SEPARATES | 0x6000;
// Zustand (MFS_…)
const DISABLED: u32 = 3;
const CHECKED: u32 = 8;
const LIT: u32 = 0x80;
const DEFAULT: u32 = 0x1000;
const STATES: u32 = DISABLED | CHECKED | LIT | DEFAULT;
const POPUP: u32 = 0x10;
const BY_POSITION: u32 = 0x400;

const WM_DRAWITEM: u32 = 0x2b;
const WM_MEASUREITEM: u32 = 0x2c;
const WM_INITMENU: u32 = 0x116;
const WM_INITMENUPOPUP: u32 = 0x117;
const WM_MENUSELECT: u32 = 0x11f;
const WM_UNINITMENUPOPUP: u32 = 0x125;
const WM_MENUCOMMAND: u32 = 0x126;
const WM_ENTERMENULOOP: u32 = 0x211;
const WM_EXITMENULOOP: u32 = 0x212;

#[derive(Clone, Default)]
pub struct Item {
    id: u32,
    kind: u32,
    state: u32,
    text: Vec<u16>,
    submenu: u64,
    data: u64,
    bitmap: u64,
    checks: [u64; 2],
    /// In der Leiste ab der Ecke des Fensters, sonst im Menü
    area: Rect,
}
impl Item {
    fn enabled(&self) -> bool {
        self.state & DISABLED == 0 && self.kind & SEPARATES == 0
    }
    /// Text und Tastenkürzel dahinter
    fn parts(&self) -> (&[u16], &[u16]) {
        match self.text.iter().position(|&c| c == 9 || c == 8) {
            Some(at) => (&self.text[..at], &self.text[at + 1..]),
            None => (&self.text, &[]),
        }
    }
    /// Buchstabe hinter "&", sonst der erste
    fn letter(&self) -> (Option<char>, bool) {
        let mut chars = from_utf16(&self.text);
        let mut rest = from_utf16(&self.text);
        while let Some(c) = chars.next() {
            if c == '&' {
                match chars.next() {
                    Some('&') => {}
                    c => return (c.map(lower), true),
                }
            }
        }
        (rest.next().map(lower), false)
    }
}
fn lower(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}
#[derive(Default)]
pub struct Menu {
    items: Vec<Item>,
    style: u32,
    data: u64,
    help: u32,
    background: u64,
    /// Luftiger, und so viele der ersten Einträge stehen nebeneinander.
    tiles: Option<usize>,
    /// So viele der letzten Einträge stehen als farbige Felder nebeneinander. Wie das unter der Maus heißt, steht in der Zeile darüber.
    row: usize,
    /// In der Leiste unter der Maus oder geöffnet
    hot: Option<usize>,
}

struct Level {
    menu: u64,
    /// 0 = Leiste
    window: u64,
    selected: Option<usize>,
    scroll: i32,
}
/// Was gerade offen ist, vom ersten bis zum innersten Menü
pub struct Track {
    owner: u64,
    levels: Vec<Level>,
    ended: bool,
    /// Von hier aus gilt der Weg der Maus zum offenen Untermenü.
    from: Option<(i32, i32)>,
}

/// Misst Text in der Schrift der Menüs.
unsafe fn measure(work: impl FnOnce(&dyn Fn(&[u16]) -> i32)) {
    let dc = CreateCompatibleDC(0);
    SelectObject(dc, GetStockObject(17));
    work(&|text| {
        let mut before = false;
        let shown: Vec<u16> = text.iter().copied().filter(|&c| {
            before = c == 38 && !before;
            !before
        }).collect();
        width(dc, &shown)
    });
    DeleteDC(dc);
}

impl State {
    fn add_menu(&mut self) -> u64 {
        if self.menus.len() >= 10_000 {
            return fail(1158) as u64;
        }
        self.next_menu += 1;
        let handle = 0x4000_0000 + 16 * self.next_menu;
        self.menus.insert(handle, Menu::default());
        handle
    }
    pub fn destroy_menu(&mut self, handle: u64) -> bool {
        let Some(menu) = self.menus.remove(&handle) else { return false };
        for item in menu.items {
            self.destroy_menu(item.submenu);
        }
        true
    }
    /// Verteilt die Einträge der Leiste und liefert ihre Höhe.
    pub fn menu_height(&mut self, handle: u64, wide: i32) -> i32 {
        let Some(menu) = self.menus.get_mut(&handle) else { return 0 };
        let (mut x, mut y) = (4, 2);
        unsafe {
            measure(|size| {
                for item in &mut menu.items {
                    let own = if item.text.is_empty() && item.bitmap != 0 { 16 } else { size(item.parts().0) } + 20;
                    if x + own > wide && x > 4 || item.kind & (BREAK | BAR_BREAK) != 0 {
                        (x, y) = (4, y + BAR_HEIGHT - 4);
                    }
                    item.area = Rect::sized(x, y, own, BAR_HEIGHT - 5);
                    x += own;
                }
                let first = menu.items.iter().position(|item| item.kind & RIGHT_SIDE != 0).unwrap_or(menu.items.len());
                for item in menu.items[first..].iter_mut().filter(|item| item.area.top == y) {
                    item.area = item.area.moved((wide - 4 - x).max(0), 0);
                }
            });
        }
        y + BAR_HEIGHT - 2
    }
    /// Die Schrift der Leiste ist im Hintergrund blasser, beim Wechsel muss sie neu gezeichnet werden.
    pub fn menu_faded(&mut self, window: u64) {
        if let Some(window) = self.windows.get_mut(&window).filter(|window| window.menu != 0) {
            window.frame_dirty = window.framed;
        }
    }
    /// Hebt einen Eintrag der Leiste hervor.
    pub fn menu_hot(&mut self, window: u64, hot: Option<usize>) {
        let Some(window) = self.windows.get_mut(&window).filter(|window| window.menu != 0 && !window.is_child()) else { return };
        if let Some(menu) = self.menus.get_mut(&window.menu).filter(|menu| menu.hot != hot) {
            menu.hot = hot;
            window.frame_dirty = window.framed;
        }
    }
    /// Menü und Stelle eines Eintrags. Nummern gelten auch in Untermenüs.
    fn find(&self, menu: u64, item: u32, by_position: bool) -> Option<(u64, usize)> {
        let items = &self.menus.get(&menu)?.items;
        if by_position {
            return ((item as usize) < items.len()).then_some((menu, item as usize));
        }
        // Der Reihe nach, Untermenüs an ihrer Stelle: Steht eine Nummer doppelt, gilt der erste Eintrag.
        items.iter().enumerate().find_map(|(at, entry)| match entry.submenu {
            0 => (entry.id == item && entry.kind & SEPARATES == 0).then_some((menu, at)),
            submenu => self.find(submenu, item, false),
        })
            .or_else(|| items.iter().position(|entry| entry.id == item).map(|at| (menu, at)))
    }
    fn item(&mut self, menu: u64, item: u32, by_position: bool) -> Option<&mut Item> {
        let (menu, at) = self.find(menu, item, by_position)?;
        self.menus.get_mut(&menu)?.items.get_mut(at)
    }
    /// Darf `inner` in `outer`? Ein Menü darf sich nicht selbst enthalten.
    fn fits(&self, outer: u64, inner: u64) -> bool {
        inner == 0 || inner != outer && self.menus.get(&inner)
            .is_none_or(|menu| menu.items.iter().all(|item| self.fits(outer, item.submenu)))
    }
    /// Hat eine Leiste sich geändert, muss sie neu gezeichnet werden.
    fn menu_changed(&mut self, handle: u64) {
        if let Some(window) = self.windows.values_mut().find(|window| window.menu == handle && !window.is_child()) {
            window.frame_dirty = window.framed;
        }
    }
}

// ---- Zeichnen ----

pub unsafe fn paint_bar(window: u64, menu: u64, dc: u64, area: Rect) {
    fill(dc, &area, SURFACE);
    fill(dc, &Rect { top: area.bottom - 1, ..area }, HAIRLINE);
    let (items, hot) = match state().menus.get(&menu) {
        Some(menu) => (menu.items.clone(), menu.hot),
        None => return,
    };
    SelectObject(dc, GetStockObject(17));
    SetBkMode(dc, 1);
    let active = GetActiveWindow() == window;
    for (at, item) in items.iter().enumerate() {
        if hot == Some(at) || item.state & LIT != 0 {
            field(dc, &item.area, ROUND, ELEVATED, ELEVATED);
        }
        SetTextColor(dc, color(if !item.enabled() { FAINT } else if active { INK } else { MUTED }));
        if item.kind & OWNER_DRAW != 0 {
            draw_owned(window, menu, dc, item, hot == Some(at));
        } else if item.text.is_empty() && item.bitmap != 0 {
            image::draw_bitmap(dc, item.bitmap, item.area.left + 10, item.area.top + 4, 16);
        } else {
            draw::draw(dc, item.parts().0, item.area, 0x25);
        }
    }
}
/// DRAWITEMSTRUCT
#[repr(C)]
pub struct DrawItem {
    pub kind: u32,
    pub control: u32,
    pub item: u32,
    pub action: u32,
    pub state: u32,
    pub window: nt::Word,
    pub dc: nt::Word,
    pub area: Rect,
    pub data: nt::Word,
}
/// MEASUREITEMSTRUCT
#[repr(C)]
pub struct MeasureItem {
    pub kind: u32,
    pub control: u32,
    pub item: u32,
    pub width: u32,
    pub height: u32,
    pub data: nt::Word,
}
unsafe fn draw_owned(owner: u64, menu: u64, dc: u64, item: &Item, selected: bool) {
    let state = u32::from(selected) | item.state & DISABLED << 1 | item.state & CHECKED;
    let entry = DrawItem { kind: 1, control: 0, item: item.id, action: 1, state, window: menu as nt::Word, dc: dc as nt::Word, area: item.area,
        data: item.data as nt::Word };
    SaveDC(dc);
    send(owner, WM_DRAWITEM, 0, &raw const entry as i64);
    RestoreDC(dc, -1);
}

unsafe fn paint_popup(handle: u64) {
    let (menu, items, tiles, row, selected, scroll, owner, size) = {
        let state = state();
        let Some(track) = &state.track else { return };
        let Some(level) = track.levels.iter().find(|level| level.window == handle) else { return };
        let (Some(menu), Some(window)) = (state.menus.get(&level.menu), state.windows.get(&handle)) else { return };
        (level.menu, menu.items.clone(), menu.tiles, menu.items.len() - menu.row.min(menu.items.len()), level.selected, level.scroll, track.owner, window.size())
    };
    let mut paint = paint::Paint::default();
    let dc = paint::BeginPaint(handle, &mut paint);
    fill(dc, &size, SURFACE);
    let mark = if tiles.is_some() { AIRY_MARK } else { MARK };
    SelectObject(dc, GetStockObject(17));
    SetBkMode(dc, 1);
    SaveDC(dc);
    IntersectClipRect(dc, 1, 1, size.right - 1, size.bottom - 1);
    let named = selected.filter(|&at| at >= row).and_then(|at| items.get(at)).map(|item| item.parts().0.to_vec());
    for (at, mut item) in items.into_iter().enumerate() {
        item.area = item.area.moved(0, -scroll);
        let area = item.area;
        if area.bottom < 0 || area.top > size.bottom {
            continue;
        }
        if item.kind & SEPARATES != 0 && item.kind & OWNER_DRAW == 0 {
            fill(dc, &Rect::sized(area.left + 8, area.top + area.height() / 2, area.width() - 16, 1), HAIRLINE);
            continue;
        }
        let lit = selected == Some(at);
        if lit {
            field(dc, &area, ROUND, ELEVATED, ELEVATED);
        }
        let ink = if item.enabled() { INK } else { FAINT };
        SetTextColor(dc, color(ink));
        if item.kind & OWNER_DRAW != 0 {
            draw_owned(owner, menu, dc, &item, lit);
            continue;
        }
        if tiles.is_some_and(|tiles| at < tiles) {
            paint_tile(dc, &item);
            continue;
        }
        if at >= row {
            draw_sign(dc, &item, &Rect::sized(area.left + (area.width() - SWATCH_SIGN) / 2, area.top + (area.height() - SWATCH_SIGN) / 2, SWATCH_SIGN, SWATCH_SIGN));
            continue;
        }
        let middle = area.top + area.height() / 2;
        if item.state & CHECKED != 0 {
            if item.kind & RADIO != 0 {
                field(dc, &Rect::sized(area.left + 11, middle - 3, 7, 7), 3, ink, ink);
            } else {
                line(dc, &[(area.left + 9, middle), (area.left + 13, middle + 4), (area.left + 20, middle - 4)], ink);
            }
        } else if item.bitmap != 0 {
            draw_sign(dc, &item, &Rect::sized(area.left + (mark - 16) / 2 - 1, middle - 8, 16, 16));
        }
        let (text, mut keys) = item.parts();
        if let Some(named) = named.as_ref().filter(|_| at + 1 == row) {
            keys = named;
        }
        let inner = Rect { left: area.left + mark, right: area.right - 14, ..area };
        let bold = item.state & DEFAULT != 0;
        let font = if bold { CreateFontW(-TEXT_SIZE, 0, 0, 0, 700, 0, 0, 0, 0, 0, 0, 0, 0, core::ptr::null()) } else { 0 };
        let old = if bold { SelectObject(dc, font) } else { 0 };
        draw::draw(dc, text, inner, 0x24);
        if bold {
            SelectObject(dc, old);
            DeleteObject(font);
        }
        if item.submenu != 0 {
            chevron(dc, area.right - 11, middle, &[(-2, -4), (2, 0), (-2, 4)], if item.enabled() { MUTED } else { FAINT });
        } else if !keys.is_empty() {
            SetTextColor(dc, color(if item.enabled() { MUTED } else { FAINT }));
            draw::draw(dc, keys, inner, 0x26);
        }
    }
    RestoreDC(dc, -1);
    // Die Ecken rundet der Kernel ab.
    draw::FrameRect(dc, &size, 11);
    paint::EndPaint(handle, &paint);
}
/// Bild mit einem kleinen Wort darunter
unsafe fn paint_tile(dc: u64, item: &Item) {
    let area = item.area;
    draw_sign(dc, item, &Rect::sized(area.left + (area.width() - TILE_SIGN) / 2, area.top + 7, TILE_SIGN, TILE_SIGN));
    let font = CreateFontW(-TILE_TEXT, 0, 0, 0, 400, 0, 0, 0, 0, 0, 0, 0, 0, core::ptr::null());
    let old = SelectObject(dc, font);
    draw::draw(dc, item.parts().0, Rect { top: area.top + 27, ..area }, 0x21);
    SelectObject(dc, old);
    DeleteObject(font);
}
/// Das Bild eines Eintrags. Ein feineres füllt den Platz genau, damit es auf jedem Bildschirm scharf bleibt.
unsafe fn draw_sign(dc: u64, item: &Item, place: &Rect) {
    match image::bitmap_size(item.bitmap) {
        Some((width, height)) if width == height && width > place.width() => NyuDrawBitmap(dc, place, item.bitmap),
        _ => image::draw_bitmap(dc, item.bitmap, place.left, place.top, place.width()),
    }
}
/// Glatter Winkel um eine Mitte herum, siehe `grafik::chevron`
pub unsafe fn chevron(dc: u64, x: i32, y: i32, points: &[(i32, i32)], ink: u32) {
    let (half, fine) = (grafik::CHEVRON / 2, grafik::CHEVRON_FINE);
    let area = Rect::sized(x - half, y - half, 2 * half, 2 * half);
    NyuDrawPixels(dc, &area, grafik::chevron(points, grafik::tone(ink)).as_ptr(), fine, fine);
}
/// Dünner Linienzug
unsafe fn line(dc: u64, points: &[(i32, i32)], ink: u32) {
    let pen = CreatePen(0, 2, color(ink));
    let old = SelectObject(dc, pen);
    MoveToEx(dc, points[0].0, points[0].1, core::ptr::null_mut());
    for point in &points[1..] {
        LineTo(dc, point.0, point.1);
    }
    SelectObject(dc, old);
    DeleteObject(pen);
}
#[bridge::callback]
pub unsafe extern "system" fn popup_proc(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    match message {
        WM_PAINT => {
            paint_popup(handle);
            0
        }
        WM_ERASEBKGND => 1,
        _ => DefWindowProcW(handle, message, first, second),
    }
}

// ---- Bedienung ----

/// Legt die Einträge eines Menüs an ihren Platz und liefert seine Größe.
unsafe fn arrange(owner: u64, handle: u64) -> (i32, i32) {
    let owned: Vec<(usize, u32, u64)> = state().menus.get(&handle).map_or(Vec::new(), |menu| menu.items.iter().enumerate()
        .filter(|(_, item)| item.kind & OWNER_DRAW != 0).map(|(i, item)| (i, item.id, item.data)).collect());
    let mut sizes = BTreeMap::new();
    for (i, item, data) in owned {
        let mut entry = MeasureItem { kind: 1, control: 0, item, width: 0, height: ROW as u32, data: data as nt::Word };
        send(owner, WM_MEASUREITEM, 0, &raw mut entry as i64);
        sizes.insert(i, (entry.width.min(4000) as i32 + 16, entry.height.min(4000) as i32));
    }
    let screen = system::work_area().height();
    let mut state = state();
    let Some(menu) = state.menus.get_mut(&handle) else { return (0, 0) };
    let (usual, separator, mark) = if menu.tiles.is_some() { (AIRY_ROW, AIRY_SEPARATOR, AIRY_MARK) } else { (ROW, SEPARATOR, MARK) };
    let tiles = menu.tiles.unwrap_or(0).min(menu.items.len());
    let row_at = menu.items.len() - menu.row.min(menu.items.len() - tiles);
    // Sehr lange Menüs rücken zusammen, damit sie auf den Bildschirm passen.
    let count = menu.items.iter().filter(|item| item.kind & SEPARATES == 0).count() as i32;
    let row = if count * usual > screen - 40 { (screen - 40) / count.max(1) } else { usual }.clamp(22, usual);
    let (mut x, mut y, mut wide, mut high, mut start) = (EDGE, EDGE, 0, 0, 0);
    let finish = |items: &mut [Item], x: i32, wide: i32| items.iter_mut().for_each(|item| {
        (item.area.left, item.area.right) = (x, x + wide);
    });
    measure(|size| {
        if tiles > 0 {
            wide = tiles as i32 * (menu.items[..tiles].iter().map(|item| size(item.parts().0)).max().unwrap_or(0) + 16);
            (y, high, start) = (y + TILE, y + TILE, tiles);
        }
        for i in tiles..row_at {
            let item = &menu.items[i];
            let (text, keys) = item.parts();
            let own = sizes.get(&i).copied().unwrap_or_else(|| match item.kind & SEPARATES {
                0 => (mark + size(text) + if keys.is_empty() { 0 } else { 28 + size(keys) } + 26, row),
                _ => (0, separator),
            });
            if item.kind & (BREAK | BAR_BREAK) != 0 && i > 0 {
                finish(&mut menu.items[start..i], x, wide);
                (x, y, wide, start) = (x + wide + 4, EDGE, 0, i);
            }
            wide = wide.max(own.0).max(100);
            menu.items[i].area = Rect::sized(0, y, 0, own.1);
            y += own.1;
            high = high.max(y);
        }
    });
    if row_at < menu.items.len() {
        wide = wide.max((menu.items.len() - row_at) as i32 * SWATCH.0 + 16);
        for (i, item) in menu.items[row_at..].iter_mut().enumerate() {
            item.area = Rect::sized(x + 8 + i as i32 * SWATCH.0, y, SWATCH.0, SWATCH.1);
        }
        high = high.max(y + SWATCH.1);
    }
    finish(&mut menu.items[start..row_at], x, wide);
    for (i, item) in menu.items[..tiles].iter_mut().enumerate() {
        let at = |i: usize| EDGE + wide * i as i32 / tiles as i32;
        item.area = Rect::new(at(i), EDGE, at(i + 1), EDGE + TILE);
    }
    (x + wide + EDGE, high + EDGE)
}

/// Wohin ein Menü klappt
struct Place {
    /// Daneben oder darunter, auf dem Bildschirm
    beside: Rect,
    /// Untermenüs klappen nach rechts, andere nach unten.
    aside: bool,
    align: u32,
}

/// Öffnet `menu` als neue innerste Stufe.
unsafe fn open(menu: u64, index: u32, system: bool, place: &Place) {
    let Some(owner) = state().track.as_ref().map(|track| track.owner) else { return };
    send(owner, WM_INITMENUPOPUP, menu, i64::from(index & 0xffff) | i64::from(system) << 16);
    let (width, height) = arrange(owner, menu);
    if width == 0 {
        return;
    }
    let mut b = place.beside;
    let work = system::work_near(&b);
    // Von einem Symbol in der Leiste aus geht es neben ihr auf, sie läge sonst darüber.
    if !place.aside {
        (b.left, b.right) = (b.left.clamp(work.left, work.right), b.right.clamp(work.left, work.right));
        (b.top, b.bottom) = (b.top.clamp(work.top, work.bottom), b.bottom.clamp(work.top, work.bottom));
    }
    let height = height.min(work.height());
    let (mut x, mut y) = if place.aside { (b.right, b.top) } else { (b.left, b.bottom) };
    x -= if place.align & 8 != 0 { width } else if place.align & 4 != 0 { width / 2 } else { 0 };
    y -= if place.align & 0x20 != 0 { height } else if place.align & 0x10 != 0 { height / 2 } else { 0 };
    if x + width > work.right {
        x = if place.aside { b.left - width } else { work.right - width };
    }
    if y + height > work.bottom {
        y = if place.aside || b.top - height < work.top { work.bottom - height } else { b.top - height };
    }
    let root = state().root(owner).map_or(0, |(root, _)| root);
    let window = create(New { ex_style: 0x0800_0088, class: Name::Atom(class::MENU), text: Vec::new(), style: WS_POPUP,
        place: [x.max(work.left), y.max(work.top), width, height], parent: root, menu: 0, instance: 0, parameter: 0 });
    if window == 0 {
        return;
    }
    if let Some(track) = &mut state().track {
        track.levels.push(Level { menu, window, selected: None, scroll: 0 });
    }
    ShowWindow(window, 8);
}
/// Schließt alles bis auf die ersten Stufen.
unsafe fn close(keep: usize) {
    loop {
        let (owner, level) = {
            let mut state = state();
            let Some(track) = state.track.as_mut().filter(|track| track.levels.len() > keep) else { return };
            (track.owner, track.levels.pop().unwrap())
        };
        if level.window != 0 {
            DestroyWindow(level.window);
            send(owner, WM_UNINITMENUPOPUP, level.menu, 0);
        }
    }
}
/// Markiert einen Eintrag und meldet das dem Fenster.
unsafe fn select(depth: usize, index: Option<usize>) {
    let told = {
        let mut state = state();
        let state = &mut *state;
        let Some(track) = &mut state.track else { return };
        let owner = track.owner;
        let Some(level) = track.levels.get_mut(depth).filter(|level| level.selected != index) else { return };
        level.selected = index;
        let (handle, window) = (level.menu, level.window);
        let Some(menu) = state.menus.get_mut(&handle) else { return };
        let told = index.and_then(|at| menu.items.get(at).map(|item| {
            let flags = item.kind | item.state | if item.submenu != 0 { POPUP } else { 0 };
            let id = if item.submenu != 0 { at as u32 } else { item.id };
            (u64::from(id & 0xffff) | u64::from(flags & 0xffff) << 16, handle)
        }));
        if window == 0 {
            menu.hot = index;
            if let Some(window) = state.windows.get_mut(&owner) {
                window.frame_dirty = window.framed;
            }
        } else if let Some(size) = state.windows.get(&window).map(Window::size) {
            // Mit der Tastatur kann der Eintrag außerhalb liegen.
            if let Some(area) = index.and_then(|at| menu.items.get(at)).map(|item| item.area) {
                level.scroll = level.scroll.max(area.bottom + EDGE - size.bottom).min(area.top - EDGE).max(0);
            }
            state.invalidate(window, &size, true);
        }
        told.map(|told| (owner, told))
    };
    if let Some((owner, (first, menu))) = told {
        send(owner, WM_MENUSELECT, first, menu as i64);
    }
}

/// Anzahl der Stufen, gewählter Eintrag und Menü der innersten
struct Look {
    depth: usize,
    menu: u64,
    selected: Option<usize>,
    bar: bool,
}
fn look() -> Option<Look> {
    let state = state();
    let track = state.track.as_ref()?;
    let level = track.levels.last()?;
    Some(Look { depth: track.levels.len() - 1, menu: level.menu, selected: level.selected, bar: track.levels[0].window == 0 })
}
fn item_at(menu: u64, at: Option<usize>) -> Option<Item> {
    state().menus.get(&menu)?.items.get(at?).cloned()
}
/// Stufe und Eintrag an einer Stelle des Bildschirms
fn under(x: i32, y: i32) -> Option<(usize, Option<usize>)> {
    let state = state();
    let track = state.track.as_ref()?;
    for (depth, level) in track.levels.iter().enumerate().rev() {
        let window = state.windows.get(if level.window == 0 { &track.owner } else { &level.window })?;
        let outer = window.outer();
        let area = if level.window != 0 { outer } else { Rect { bottom: window.client.top, ..outer } };
        if area.contains(x, y) {
            let (x, y) = (x - outer.left, y - outer.top + level.scroll);
            let items = &state.menus.get(&level.menu)?.items;
            return Some((depth, items.iter().position(|item| item.area.contains(x, y))));
        }
    }
    None
}
/// Klappt das Untermenü eines Eintrags auf. Mit `first` ist gleich der erste Eintrag gewählt.
unsafe fn enter(depth: usize, at: usize, first: bool) {
    close(depth + 1);
    let found = {
        let state = state();
        state.track.as_ref().and_then(|track| {
            let level = track.levels.get(depth)?;
            let item = state.menus.get(&level.menu)?.items.get(at).filter(|item| item.submenu != 0 && item.enabled())?;
            let window = state.windows.get(if level.window == 0 { &track.owner } else { &level.window })?;
            let outer = window.outer();
            Some((item.submenu, item.area.moved(outer.left, outer.top - level.scroll), level.window == 0))
        })
    };
    let Some((menu, area, bar)) = found else { return };
    let beside = if bar { area.moved(0, 2) } else { Rect { top: area.top - EDGE, right: area.right + 2, ..area } };
    open(menu, at as u32, false, &Place { beside, aside: !bar, align: 0 });
    if first {
        step(depth + 1, 1);
    }
}
/// Welche Einträge stehen mit dem gewählten nebeneinander?
fn beside(menu: u64, selected: Option<usize>) -> Option<core::ops::Range<usize>> {
    let state = state();
    let (menu, at) = (state.menus.get(&menu)?, selected?);
    let (tiles, row) = (menu.tiles.unwrap_or(0), menu.items.len() - menu.row.min(menu.items.len()));
    if at < tiles { Some(0..tiles) } else { (at >= row).then_some(row..menu.items.len()) }
}
/// Wählt den nächsten oder vorigen Eintrag.
unsafe fn step(depth: usize, by: isize) {
    let next = {
        let state = state();
        state.track.as_ref().and_then(|track| track.levels.get(depth)).and_then(|level| {
            let menu = state.menus.get(&level.menu)?;
            let (items, count, tiles) = (&menu.items, menu.items.len() as isize, menu.tiles.unwrap_or(0) as isize);
            let start = level.selected.map_or(if by > 0 { -1 } else { count }, |at| at as isize);
            // Was nebeneinander steht, gilt nach oben und unten als eine Zeile. Darin geht es nach links und rechts.
            let start = if level.selected.is_some() && start < tiles { if by > 0 { tiles - 1 } else { 0 } } else { start };
            let row = count - menu.row as isize;
            let start = if level.selected.is_some() && start >= row { if by > 0 { count - 1 } else { row } } else { start };
            (1..=count).map(|i| (start + by * i).rem_euclid(count) as usize).find(|&at| items[at].kind & SEPARATES == 0)
                .map(|at| if at as isize >= row { row as usize } else { at }) // Die Reihe fängt links an.
        })
    };
    if next.is_some() {
        select(depth, next);
    }
}

const TIMER: u64 = 0xffff_fff1;
/// So weit muss die Maus gehen, bis ihre Richtung zählt. Einzelne Schritte gehen immer gerade.
const SURE: i32 = 4;

/// Hält die Maus auf das Untermenü dieser Stufe zu, bleibt es offen. Die Fläche beginnt bei jeder Bewegung neu.
/// `None`: noch nicht zu erkennen
fn aims(depth: usize, at: (i32, i32)) -> Option<bool> {
    let mut state = state();
    let state = &mut *state;
    let track = state.track.as_mut()?;
    let area = track.levels.get(depth + 1).and_then(|level| state.windows.get(&level.window)).map(Window::outer);
    let (Some(area), Some(from)) = (area, track.from) else {
        track.from = Some(at);
        return Some(false);
    };
    let aims = area.is_toward(from, at);
    if !aims && (at.0 - from.0).abs().max((at.1 - from.1).abs()) < SURE {
        return None;
    }
    track.from = Some(at);
    Some(aims)
}

/// Lässt den Benutzer wählen. Die erste Stufe ist schon offen. Liefert Menü, Stelle und Nummer.
unsafe fn run(owner: u64, both_buttons: bool) -> Option<(u64, usize, u32)> {
    let mut chosen = None;
    // Gedrückt halten und auf dem Eintrag loslassen geht auch.
    let mut moved = false;
    modal(|message| {
        let ended = state().track.as_ref().is_none_or(|track| track.ended || track.levels.is_empty());
        if ended || input::GetCapture() != owner {
            return Next::End;
        }
        let place = (message.place.x, message.place.y);
        match message.message {
            WM_MOUSEMOVE => {
                let Some((depth, at)) = under(place.0, place.1) else { return Next::Taken };
                moved = true;
                let (open, before) = {
                    let state = state();
                    let levels = &state.track.as_ref().unwrap().levels;
                    // Zurück beim Eintrag, dessen Untermenü offen ist
                    (levels.len() > depth + 1, levels[depth].selected)
                };
                if at == before {
                    if let Some(track) = &mut state().track {
                        track.from = Some(place);
                    }
                    return Next::Taken;
                }
                if open {
                    match aims(depth, place) {
                        Some(true) => {
                            input::KillTimer(owner, TIMER);
                            return Next::Taken;
                        }
                        // Bleibt die Maus hier stehen, entscheidet der Zeitgeber.
                        None => {
                            input::SetTimer(owner, TIMER, 180, 0);
                            return Next::Taken;
                        }
                        Some(false) => {}
                    }
                }
                let bar = depth == 0 && look().is_some_and(|look| look.bar);
                match at {
                    Some(at) if bar && open => {
                        select(0, Some(at));
                        enter(0, at, false);
                    }
                    None if bar && open => {}
                    _ => {
                        close(depth + 1);
                        select(depth, at);
                        if let Some(track) = &mut state().track {
                            track.from = Some(place);
                        }
                        input::SetTimer(owner, TIMER, 180, 0);
                    }
                }
                Next::Taken
            }
            // Untermenüs öffnen mit etwas Abstand, sonst flackern sie beim Vorbeifahren.
            WM_TIMER if message.first == TIMER as nt::Word => {
                input::KillTimer(owner, TIMER);
                let mut now = Point::default();
                input::GetCursorPos(&mut now);
                if let Some((depth, at)) = under(now.x, now.y) {
                    let bar = depth == 0 && look().is_some_and(|look| look.bar);
                    match at {
                        // Schon offen
                        Some(at) if state().track.as_ref().is_some_and(|track| track.levels.len() > depth + 1 && track.levels[depth].selected == Some(at)) => {}
                        Some(at) if !bar || look().is_some_and(|look| look.depth > 0) => {
                            select(depth, Some(at));
                            enter(depth, at, false);
                        }
                        None if !bar => {
                            select(depth, None);
                            close(depth + 1);
                        }
                        _ => {}
                    }
                }
                Next::Taken
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_RBUTTONDOWN => match under(place.0, place.1) {
                None => {
                    // Der Klick daneben gilt noch dem Fenster.
                    input::ReleaseCapture();
                    again(owner, message);
                    Next::End
                }
                Some((depth, Some(at))) => {
                    let look = look();
                    let open = look.as_ref().is_some_and(|look| look.depth > depth);
                    if depth == 0 && look.is_some_and(|look| look.bar) && open {
                        return Next::End;
                    }
                    select(depth, Some(at));
                    enter(depth, at, false);
                    Next::Taken
                }
                _ => Next::Taken,
            },
            WM_LBUTTONUP | WM_RBUTTONUP => {
                if message.message == WM_RBUTTONUP && !(both_buttons && moved) {
                    return Next::Taken;
                }
                let Some((depth, Some(at))) = under(place.0, place.1) else { return Next::Taken };
                let menu = state().track.as_ref().map_or(0, |track| track.levels[depth].menu);
                match item_at(menu, Some(at)) {
                    Some(item) if item.enabled() && item.submenu == 0 => {
                        chosen = Some((menu, at, item.id));
                        Next::End
                    }
                    _ => Next::Taken,
                }
            }
            WM_MOUSEWHEEL => {
                let turn = i32::from((message.first >> 16) as i16);
                scroll(-turn * 3 * ROW / 120);
                Next::Taken
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let typed = state().queue().typed.1;
                key(client::sign(message.first), typed, &mut chosen)
            }
            WM_KEYUP | WM_SYSKEYUP | WM_CHAR | WM_SYSCHAR | WM_LBUTTONUP.. if message.message <= WM_MOUSEWHEEL => Next::Taken,
            _ => Next::Pass,
        }
    });
    input::KillTimer(owner, TIMER);
    chosen
}
/// Rollt das innerste Menü, wenn es nicht auf den Bildschirm passt.
unsafe fn scroll(by: i32) {
    let mut state = state();
    let state = &mut *state;
    let Some(level) = state.track.as_mut().and_then(|track| track.levels.last_mut()).filter(|level| level.window != 0) else { return };
    let (Some(menu), Some(size)) = (state.menus.get(&level.menu), state.windows.get(&level.window).map(Window::size)) else { return };
    let whole = menu.items.iter().map(|item| item.area.bottom).max().unwrap_or(0) + EDGE;
    level.scroll = (level.scroll + by).clamp(0, (whole - size.bottom).max(0));
    let window = level.window;
    state.invalidate(window, &size, true);
}
unsafe fn key(code: u64, typed: char, chosen: &mut Option<(u64, usize, u32)>) -> Next {
    let Some(Look { depth, menu, selected, bar }) = look() else { return Next::End };
    let in_bar = bar && depth == 0;
    let item = item_at(menu, selected);
    let leaves = item.as_ref().is_none_or(|item| item.submenu == 0 || !item.enabled());
    // Nebenan in der Leiste, offen bleibt offen
    let beside = |by: isize| {
        let open = depth > 0;
        close(1);
        step(0, by);
        let at = look().and_then(|look| look.selected);
        if let Some(at) = at.filter(|_| open) {
            enter(0, at, true);
        }
    };
    match code {
        0x1b if depth == 0 => return Next::End,
        0x1b if bar && depth == 1 => close(1),
        0x1b => close(depth),
        0x12 | 0x79 => return Next::End,
        0x25 | 0x27 if self::beside(menu, selected).is_some() => {
            let all = self::beside(menu, selected).unwrap_or(0..1);
            select(depth, selected.map(|at| all.start + (at - all.start + if code == 0x25 { all.len() - 1 } else { 1 }) % all.len()));
        }
        0x26 if !in_bar => step(depth, -1),
        0x28 if !in_bar => step(depth, 1),
        0x25 if in_bar => beside(-1),
        0x27 if in_bar => beside(1),
        0x25 if depth > usize::from(bar) => close(depth),
        0x25 if bar => beside(-1),
        0x27 if leaves => if bar { beside(1) },
        0x24 => {
            select(depth, None);
            step(depth, 1);
        }
        0x23 => {
            select(depth, None);
            step(depth, -1);
        }
        0x0d | 0x26 | 0x27 | 0x28 => {
            let (Some(item), Some(at)) = (item, selected) else { return Next::Taken };
            if item.submenu != 0 {
                enter(depth, at, true);
            } else if code == 0x0d && item.enabled() {
                *chosen = Some((menu, at, item.id));
                return Next::End;
            }
        }
        _ if typed != '\0' => {
            let wanted = lower(typed);
            let found: Vec<usize> = {
                let state = state();
                let items = state.menus.get(&menu).map_or(&[][..], |menu| &menu.items);
                let with = |marked: bool| items.iter().enumerate()
                    .filter(|(_, item)| item.kind & SEPARATES == 0 && item.letter() == (Some(wanted), marked)).map(|(i, _)| i).collect::<Vec<_>>();
                let marked = with(true);
                if marked.is_empty() { with(false) } else { marked }
            };
            let next = found.iter().copied().find(|&at| selected.is_some_and(|now| at > now)).or(found.first().copied());
            let Some(at) = next else { return Next::Taken };
            select(depth, Some(at));
            if found.len() == 1 {
                match item_at(menu, Some(at)) {
                    Some(item) if item.enabled() && item.submenu == 0 => {
                        *chosen = Some((menu, at, item.id));
                        return Next::End;
                    }
                    Some(_) => enter(depth, at, true),
                    None => {}
                }
            }
        }
        _ => {}
    }
    Next::Taken
}

/// Beginnt mit leeren Stufen, `None`, wenn schon ein Menü offen ist.
unsafe fn begin(owner: u64, popup: bool, menu: u64) -> Option<()> {
    {
        let mut state = state();
        if state.track.is_some() {
            fail(1446);
            return None;
        }
        state.track = Some(Track { owner, levels: Vec::new(), ended: false, from: None });
    }
    send(owner, WM_ENTERMENULOOP, popup.into(), 0);
    send(owner, WM_INITMENU, menu, 0);
    input::SetCapture(owner);
    input::SetCursor(input::cursor(nt::window::CURSOR_ARROW));
    Some(())
}
unsafe fn end(owner: u64, popup: bool) {
    close(0);
    {
        let mut state = state();
        state.track = None;
        state.menu_hot(owner, None);
    }
    if input::GetCapture() == owner {
        input::ReleaseCapture();
    }
    send(owner, WM_MENUSELECT, 0xffff_0000, 0);
    send(owner, WM_EXITMENULOOP, popup.into(), 0);
}
unsafe fn tell(owner: u64, chosen: Option<(u64, usize, u32)>, system: bool) {
    let Some((menu, at, id)) = chosen else { return };
    let by_position = state().menus.get(&menu).is_some_and(|menu| menu.style & 0x0800_0000 != 0);
    if system {
        post(owner, WM_SYSCOMMAND, id.into(), 0);
    } else if by_position {
        post(owner, WM_MENUCOMMAND, at as u64, menu as i64);
    } else {
        post(owner, WM_COMMAND, u64::from(id & 0xffff), 0);
    }
}

/// Bedient die Leiste: mit der Maus an einer Stelle, mit der Tastatur bei einem Buchstaben.
pub unsafe fn track_bar(handle: u64, place: Option<(i32, i32)>, letter: Option<char>) {
    let Some((window, menu)) = ({
        let state = state();
        state.root(handle).map(|(root, _)| (root, state.windows[&root].menu))
    }) else { return };
    if letter == Some(' ') {
        return track_system(window);
    }
    if state().menus.get(&menu).is_none_or(|menu| menu.items.is_empty()) {
        return;
    }
    if begin(window, false, menu).is_none() {
        return;
    }
    if let Some(track) = &mut state().track {
        track.levels.push(Level { menu, window: 0, selected: None, scroll: 0 });
    }
    let mut chosen = None;
    match place {
        Some((x, y)) => {
            if let Some((0, Some(at))) = under(x, y) {
                select(0, Some(at));
                enter(0, at, false);
            }
        }
        None => match letter {
            Some(letter) => {
                let known = state().menus.get(&menu).is_some_and(|m| m.items.iter().any(|i| i.letter().0 == Some(lower(letter))));
                if !known {
                    return end(window, false);
                }
                key(0, letter, &mut chosen);
            }
            None => step(0, 1),
        },
    }
    if chosen.is_none() {
        chosen = run(window, false);
    }
    end(window, false);
    tell(window, chosen, false);
}
unsafe fn track_system(window: u64) {
    let menu = GetSystemMenu(window, 0);
    let Some(corner) = state().windows.get(&window).map(|w| (w.surface.left, w.surface.top)) else { return };
    if menu == 0 || begin(window, false, menu).is_none() {
        return;
    }
    let beside = Rect::sized(corner.0 + 4, corner.1, 0, 0);
    open(menu, 0, true, &Place { beside, aside: false, align: 0 });
    step(0, 1);
    let chosen = run(window, false);
    end(window, false);
    tell(window, chosen, true);
}
/// Die Maus bewegt sich über den Rahmen.
pub fn hover_bar(handle: u64, hit: i64, (x, y): (i32, i32)) {
    if hit != frame::HIT_MENU {
        return;
    }
    let mut state = state();
    let Some(window) = state.windows.get(&handle) else { return };
    let (x, y) = (x - window.surface.left, y - window.surface.top);
    let hot = state.menus.get(&window.menu).and_then(|menu| menu.items.iter().position(|item| item.area.contains(x, y)));
    state.menu_hot(handle, hot);
}
/// Alt ist gedrückt, und seitdem kam keine andere Taste.
static ALONE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
/// Eine Taste wurde gedrückt. Das Fenster mit dem Fokus gibt sie oft nicht weiter, deshalb erfahren
/// wir es schon, wenn sie ankommt.
pub fn key_pressed(key: u64) {
    if key != 0x12 {
        ALONE.store(false, Relaxed);
    }
}
/// Alt allein und F10 wählen die Leiste, Alt mit Buchstabe öffnet ein Menü. AltGr (Bit 24) zählt nicht.
pub unsafe fn system_key(handle: u64, message: u32, first: u64, second: i64) {
    let Some(root) = state().root(handle).map(|(root, _)| root) else { return };
    match message {
        // Umschalt+F10 und die Kontextmenütaste, -1 heißt: nicht mit der Maus
        WM_SYSKEYDOWN | WM_KEYDOWN if first == 0x79 && input::GetKeyState(0x10) < 0 => {
            send(handle, 0x7b, handle, -1);
        }
        WM_KEYUP if first == 0x5d => {
            send(handle, 0x7b, handle, -1);
        }
        WM_SYSKEYDOWN | WM_KEYDOWN if first == 0x79 => {
            send(root, WM_SYSCOMMAND, 0xf100, 0);
        }
        WM_SYSKEYDOWN => ALONE.store(first == 0x12 && second & 1 << 24 == 0, Relaxed),
        WM_KEYDOWN => ALONE.store(false, Relaxed),
        WM_SYSKEYUP if first == 0x12 && ALONE.swap(false, Relaxed) => {
            send(root, WM_SYSCOMMAND, 0xf100, 0);
        }
        WM_SYSCHAR if first > 13 => {
            send(root, WM_SYSCOMMAND, 0xf100, first as i64);
        }
        _ => {}
    }
}

unsafe fn popup(menu: u64, flags: u32, x: i32, y: i32, owner: u64, beside: Rect) -> i32 {
    if !state().menus.contains_key(&menu) {
        return fail(1401);
    }
    if !state().windows.contains_key(&owner) {
        return fail(ERROR_INVALID_WINDOW);
    }
    if begin(owner, true, menu).is_none() {
        return 0;
    }
    let beside = if beside.is_empty() { Rect::sized(x, y, 0, 0) } else { beside };
    open(menu, 0, false, &Place { beside, aside: false, align: flags & 0x3c });
    system::play(nt::sounds::number("MenuPopup"));
    let chosen = run(owner, true);
    end(owner, true);
    // War nur ein verstecktes Fenster vorn, bekommt das davor die Tasten zurück. Das Programm darf danach trotzdem eines öffnen.
    let unseen = { let state = state(); state.root(owner).map(|(root, _)| &state.windows[&root]).filter(|own| !own.has(WS_VISIBLE)).map(|own| own.kernel) };
    if let Some(id) = unseen {
        NtUserSetWindowPos(id, &[0; 4], nt::window::SET_HIDDEN);
    }
    if chosen.is_some() {
        system::play(nt::sounds::number("MenuCommand"));
    }
    if flags & 0x100 != 0 {
        return chosen.map_or(0, |(_, _, id)| id as i32);
    }
    if flags & 0x80 == 0 {
        let system = state().windows.values().any(|window| window.system_menu == menu);
        tell(owner, chosen, system);
    }
    1
}
#[bridge::export]
pub unsafe extern "system" fn TrackPopupMenu(menu: u64, flags: u32, x: i32, y: i32, _reserved: i32, owner: u64,
    _rect: *const Rect) -> i32 {
    popup(menu, flags, x, y, owner, Rect::default())
}
#[bridge::export]
pub unsafe extern "system" fn TrackPopupMenuEx(menu: u64, flags: u32, x: i32, y: i32, owner: u64,
    parameters: *const (u32, Rect)) -> i32 {
    // Der Bereich, den es nicht verdecken soll. Unser Menü klappt dann darunter auf.
    let beside = if parameters.is_null() { Rect::default() } else { (*parameters).1 };
    popup(menu, flags, x, y, owner, if beside.contains(x, y) { Rect::default() } else { Rect { left: x, ..beside } })
}
/// Für Menüs unserer Programme: etwas luftiger, die ersten Einträge stehen als Zeichen nebeneinander (untere 16 Bit), die letzten als farbige
/// Felder (obere 16 Bit).
#[bridge::export]
pub extern "system" fn NyuSetMenuLook(menu: u64, tiles: u32) -> i32 {
    let mut state = state();
    let Some(menu) = state.menus.get_mut(&menu) else { return 0 };
    menu.tiles = Some((tiles & 0xffff) as usize);
    menu.row = (tiles >> 16) as usize;
    1
}
#[bridge::export]
pub extern "system" fn EndMenu() -> i32 {
    let owner = match &mut state().track {
        Some(track) => {
            track.ended = true;
            track.owner
        }
        None => return 0,
    };
    post(owner, 0, 0, 0)
}

// ---- Anlegen und Ändern ----

#[bridge::export]
pub extern "system" fn CreateMenu() -> u64 {
    state().add_menu()
}
#[bridge::export]
pub extern "system" fn CreatePopupMenu() -> u64 {
    state().add_menu()
}
#[bridge::export]
pub extern "system" fn DestroyMenu(menu: u64) -> i32 {
    if state().destroy_menu(menu) { 1 } else { fail(1401) }
}
#[bridge::export]
pub extern "system" fn IsMenu(menu: u64) -> i32 {
    state().menus.contains_key(&menu).into()
}
/// Bei Kindfenstern ihre Nummer. Zugesagt ist das nicht, aber die Tabelle in Notepad++ erkennt sich daran wieder.
#[bridge::export]
pub extern "system" fn GetMenu(window: u64) -> u64 {
    state().windows.get(&window).map_or(0, |window| if window.is_child() { window.number } else { window.menu })
}
#[bridge::export]
pub unsafe extern "system" fn SetMenu(handle: u64, menu: u64) -> i32 {
    {
        let mut state = state();
        if menu != 0 && !state.menus.contains_key(&menu) {
            return fail(1401);
        }
        let Some(window) = state.windows.get_mut(&handle).filter(|window| !window.is_child()) else { return fail(ERROR_INVALID_WINDOW) };
        window.menu = menu;
    }
    frame::rearrange(handle);
    1
}
#[bridge::export]
pub unsafe extern "system" fn DrawMenuBar(window: u64) -> i32 {
    frame::rearrange(window);
    frame::dirty(window);
    1
}
#[bridge::export]
pub extern "system" fn GetSubMenu(menu: u64, at: i32) -> u64 {
    state().item(menu, at as u32, true).map_or(0, |item| item.submenu)
}
#[bridge::export]
pub extern "system" fn GetMenuItemCount(menu: u64) -> i32 {
    match state().menus.get(&menu) {
        Some(menu) => menu.items.len() as i32,
        None => fail(1401) - 1,
    }
}
#[bridge::export]
pub extern "system" fn GetMenuItemID(menu: u64, at: i32) -> u32 {
    state().item(menu, at as u32, true).map_or(u32::MAX, |item| if item.submenu != 0 { u32::MAX } else { item.id })
}
/// Verschieben, Größe, Verkleinern, Vergrößern, Schließen
#[bridge::export]
pub unsafe extern "system" fn GetSystemMenu(handle: u64, revert: i32) -> u64 {
    let mut state = state();
    let Some((style, old)) = state.windows.get(&handle).map(|window| (window.style, window.system_menu)) else { return 0 };
    if revert != 0 && old != 0 {
        state.destroy_menu(old);
        state.windows.get_mut(&handle).unwrap().system_menu = 0;
        return 0;
    }
    // A window that gives up its buttons later keeps the menu. Electron looks there to find out whether it may close.
    if old != 0 {
        return old;
    }
    if style & WS_SYSMENU == 0 {
        return 0;
    }
    let menu = state.add_menu();
    let entries = [("&Wiederherstellen", 0xf120, 0), ("Mi&nimieren", 0xf020, 0x2_0000), ("Ma&ximieren", 0xf030, 0x1_0000),
        ("", 0, 0), ("&Schließen\tAlt+F4", 0xf060, 0)];
    let items = entries.iter().map(|&(text, id, needs)| Item { id, text: encode(text), kind: if id == 0 { SEPARATES } else { 0 },
        state: if style & needs == needs { 0 } else { 1 }, ..Item::default() }).collect();
    if let Some(menu) = state.menus.get_mut(&menu) {
        menu.items = items;
    }
    state.windows.get_mut(&handle).unwrap().system_menu = menu;
    menu
}

/// Eintrag aus den Angaben von `AppendMenu` und ihren Verwandten
unsafe fn describe(flags: u32, id: u64, text: u64, ansi: bool) -> Item {
    let mut item = Item { kind: flags & KINDS, state: flags & (DISABLED | CHECKED | LIT), ..Item::default() };
    if flags & POPUP != 0 {
        item.submenu = id;
    }
    item.id = id as u32;
    if flags & BITMAP != 0 {
        item.bitmap = text;
    } else if flags & OWNER_DRAW != 0 {
        item.data = text;
    } else if flags & SEPARATES == 0 && text != 0 {
        item.text = if ansi { wide(text as *const u8) } else { slice(text as *const u16).to_vec() };
    }
    if flags & (SEPARATES | POPUP | OWNER_DRAW | BITMAP) == 0 && text == 0 {
        item.kind |= SEPARATES;
    }
    item
}
fn insert(menu: u64, before: u32, by_position: bool, item: Item) -> i32 {
    let mut state = state();
    if !state.fits(menu, item.submenu) {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let (menu, at) = match state.find(menu, before, by_position) {
        Some((menu, at)) => (menu, Some(at)),
        None => (menu, None),
    };
    let Some(found) = state.menus.get_mut(&menu) else { return fail(1401) };
    if found.items.len() >= 5000 {
        return fail(8);
    }
    let at = at.unwrap_or(found.items.len());
    found.items.insert(at, item);
    state.menu_changed(menu);
    1
}
fn remove(menu: u64, item: u32, flags: u32, destroy: bool) -> i32 {
    let mut state = state();
    let Some((menu, at)) = state.find(menu, item, flags & BY_POSITION != 0) else { return fail(1456) };
    let item = state.menus.get_mut(&menu).unwrap().items.remove(at);
    if destroy {
        state.destroy_menu(item.submenu);
    }
    state.menu_changed(menu);
    1
}
#[bridge::export]
pub extern "system" fn DeleteMenu(menu: u64, item: u32, flags: u32) -> i32 {
    remove(menu, item, flags, true)
}
#[bridge::export]
pub extern "system" fn RemoveMenu(menu: u64, item: u32, flags: u32) -> i32 {
    remove(menu, item, flags, false)
}
unsafe fn modify(menu: u64, item: u32, flags: u32, new: Item) -> i32 {
    let mut state = state();
    if !state.fits(menu, new.submenu) {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let Some((menu, at)) = state.find(menu, item, flags & BY_POSITION != 0) else { return fail(1456) };
    let old = core::mem::replace(&mut state.menus.get_mut(&menu).unwrap().items[at], new);
    if state.menus[&menu].items[at].submenu != old.submenu {
        state.destroy_menu(old.submenu);
    }
    state.menu_changed(menu);
    1
}
/// MENUITEMINFO
#[repr(C)]
pub struct Info<T> {
    size: u32,
    mask: u32,
    kind: u32,
    state: u32,
    id: u32,
    submenu: nt::Word,
    checks: [nt::Word; 2],
    data: nt::Word,
    text: *mut T,
    count: u32,
    bitmap: nt::Word,
}
impl Item {
    unsafe fn take<T>(&mut self, info: &Info<T>, text: impl Fn(*mut T) -> Vec<u16>) {
        let mask = info.mask;
        if mask & 0x110 != 0 {
            self.kind = info.kind & KINDS;
        }
        if mask & 1 != 0 {
            self.state = info.state & STATES;
        }
        if mask & 2 != 0 {
            self.id = info.id;
        }
        if mask & 4 != 0 {
            self.submenu = client::sign(info.submenu);
        }
        if mask & 8 != 0 {
            self.checks = info.checks.map(client::sign);
        }
        if mask & 0x20 != 0 {
            self.data = client::sign(info.data);
        }
        if mask & 0x80 != 0 {
            self.bitmap = client::sign(info.bitmap);
        }
        if (mask & 0x40 != 0 || mask & 0x10 != 0 && info.kind & (BITMAP | SEPARATES | OWNER_DRAW) == 0) && !info.text.is_null() {
            self.text = text(info.text);
        }
        if mask & 0x10 != 0 && info.kind & BITMAP != 0 {
            self.bitmap = info.text as u64;
        }
    }
    unsafe fn give_info<T: Copy + Default>(&self, info: &mut Info<T>, text: Vec<T>) {
        let mask = info.mask;
        if mask & 0x110 != 0 {
            info.kind = self.kind;
        }
        if mask & 1 != 0 {
            info.state = self.state;
        }
        if mask & 2 != 0 {
            info.id = self.id;
        }
        if mask & 4 != 0 {
            info.submenu = self.submenu as nt::Word;
        }
        if mask & 8 != 0 {
            info.checks = self.checks.map(|check| check as nt::Word);
        }
        if mask & 0x20 != 0 {
            info.data = self.data as nt::Word;
        }
        if mask & 0x80 != 0 {
            info.bitmap = self.bitmap as nt::Word;
        }
        if mask & 0x50 != 0 {
            give(&text, info.text, info.count as usize);
            info.count = text.len() as u32;
        }
    }
}
fn check_state(menu: u64, item: u32, flags: u32, clear: u32, set: u32) -> Option<u32> {
    let mut state = state();
    let (menu, at) = state.find(menu, item, flags & BY_POSITION != 0)?;
    let entry = &mut state.menus.get_mut(&menu)?.items[at];
    let old = entry.state;
    entry.state = old & !clear | set;
    state.menu_changed(menu);
    Some(old)
}
#[bridge::export]
pub extern "system" fn CheckMenuItem(menu: u64, item: u32, flags: u32) -> u32 {
    check_state(menu, item, flags, CHECKED, flags & CHECKED).map_or(u32::MAX, |old| old & CHECKED)
}
#[bridge::export]
pub extern "system" fn EnableMenuItem(menu: u64, item: u32, flags: u32) -> i32 {
    check_state(menu, item, flags, DISABLED, flags & DISABLED).map_or(-1, |old| (old & DISABLED) as i32)
}
#[bridge::export]
pub extern "system" fn HiliteMenuItem(_window: u64, menu: u64, item: u32, flags: u32) -> i32 {
    check_state(menu, item, flags, LIT, flags & LIT).is_some().into()
}
#[bridge::export]
pub extern "system" fn SetMenuDefaultItem(menu: u64, item: u32, by_position: u32) -> i32 {
    let mut state = state();
    let Some(found) = state.menus.get_mut(&menu) else { return fail(1401) };
    for (at, entry) in found.items.iter_mut().enumerate() {
        let this = if by_position != 0 { at as u32 == item } else { entry.id == item };
        entry.state = entry.state & !DEFAULT | if this { DEFAULT } else { 0 };
    }
    1
}
#[bridge::export]
pub extern "system" fn GetMenuDefaultItem(menu: u64, by_position: u32, _flags: u32) -> u32 {
    let state = state();
    let items = state.menus.get(&menu).map_or(&[][..], |menu| &menu.items);
    let found = items.iter().enumerate().find(|(_, item)| item.state & DEFAULT != 0);
    found.map_or(u32::MAX, |(at, item)| if by_position != 0 { at as u32 } else { item.id })
}
#[bridge::export]
pub extern "system" fn CheckMenuRadioItem(menu: u64, first: u32, last: u32, chosen: u32, flags: u32) -> i32 {
    let mut state = state();
    let Some((menu, _)) = state.find(menu, first, flags & BY_POSITION != 0) else { return fail(1456) };
    for (at, item) in state.menus.get_mut(&menu).unwrap().items.iter_mut().enumerate() {
        let number = if flags & BY_POSITION != 0 { at as u32 } else { item.id };
        if (first..=last).contains(&number) && item.kind & SEPARATES == 0 {
            item.state = item.state & !CHECKED | if number == chosen { CHECKED } else { 0 };
            item.kind = if number == chosen { item.kind | RADIO } else { item.kind };
        }
    }
    1
}
#[bridge::export]
pub extern "system" fn GetMenuState(menu: u64, item: u32, flags: u32) -> u32 {
    let mut state = state();
    let Some(entry) = state.item(menu, item, flags & BY_POSITION != 0) else { return u32::MAX };
    let (result, submenu) = (entry.kind | entry.state, entry.submenu);
    match state.menus.get(&submenu) {
        Some(menu) => result & 0xff | POPUP | (menu.items.len() as u32) << 8,
        None => result,
    }
}
#[bridge::export]
pub extern "system" fn SetMenuItemBitmaps(menu: u64, item: u32, flags: u32, unchecked: u64, checked: u64) -> i32 {
    state().item(menu, item, flags & BY_POSITION != 0).map_or(0, |item| {
        item.checks = [checked, unchecked];
        1
    })
}
#[bridge::export]
pub unsafe extern "system" fn GetMenuItemRect(window: u64, menu: u64, item: u32, rect: *mut Rect) -> i32 {
    let state = state();
    let popup = state.track.as_ref().and_then(|track| track.levels.iter().find(|level| level.menu == menu && level.window != 0));
    let (Some(window), Some(item)) = (state.windows.get(&popup.map_or(window, |level| level.window)),
        state.menus.get(&menu).and_then(|menu| menu.items.get(item as usize))) else { return fail(1456) };
    let outer = window.outer();
    rect.write(item.area.moved(outer.left, outer.top - popup.map_or(0, |level| level.scroll)));
    1
}
/// MENUINFO
#[repr(C)]
pub struct Whole {
    size: u32,
    mask: u32,
    style: u32,
    max: u32,
    background: nt::Word,
    help: u32,
    data: nt::Word,
}
#[bridge::export]
pub unsafe extern "system" fn SetMenuInfo(menu: u64, info: *const Whole) -> i32 {
    let mut state = state();
    let Some(menu) = state.menus.get_mut(&menu) else { return fail(1401) };
    let info = &*info;
    if info.mask & 0x10 != 0 {
        menu.style = info.style;
    }
    if info.mask & 2 != 0 {
        menu.background = client::sign(info.background);
    }
    if info.mask & 4 != 0 {
        menu.help = info.help;
    }
    if info.mask & 8 != 0 {
        menu.data = client::sign(info.data);
    }
    1
}
#[bridge::export]
pub unsafe extern "system" fn GetMenuInfo(menu: u64, info: *mut Whole) -> i32 {
    let state = state();
    let Some(menu) = state.menus.get(&menu) else { return fail(1401) };
    ((*info).style, (*info).max, (*info).background, (*info).help, (*info).data) =
        (menu.style, 0, menu.background as nt::Word, menu.help, menu.data as nt::Word);
    1
}

macro_rules! both {
    ($($kind:ident: $append:ident $insert:ident $modify:ident $insert_item:ident $set_item:ident $get_item:ident
        $string:ident, $ansi:expr, |$text:ident| $wide:expr, |$back:ident| $narrow:expr;)*) => { $(
        #[bridge::export]
        pub unsafe extern "system" fn $append(menu: u64, flags: u32, id: u64, text: u64) -> i32 {
            insert(menu, u32::MAX, true, describe(flags, id, text, $ansi))
        }
        #[bridge::export]
        pub unsafe extern "system" fn $insert(menu: u64, before: u32, flags: u32, id: u64, text: u64) -> i32 {
            insert(menu, before, flags & BY_POSITION != 0, describe(flags & !BY_POSITION, id, text, $ansi))
        }
        #[bridge::export]
        pub unsafe extern "system" fn $modify(menu: u64, item: u32, flags: u32, id: u64, text: u64) -> i32 {
            modify(menu, item, flags, describe(flags & !BY_POSITION, id, text, $ansi))
        }
        #[bridge::export]
        pub unsafe extern "system" fn $insert_item(menu: u64, before: u32, by_position: i32, info: *const Info<$kind>) -> i32 {
            let mut item = Item::default();
            item.take(&*info, |$text| $wide);
            insert(menu, before, by_position != 0, item)
        }
        #[bridge::export]
        pub unsafe extern "system" fn $set_item(menu: u64, item: u32, by_position: i32, info: *const Info<$kind>) -> i32 {
            let Some(mut new) = state().item(menu, item, by_position != 0).cloned() else { return fail(1456) };
            new.take(&*info, |$text| $wide);
            modify(menu, item, if by_position != 0 { BY_POSITION } else { 0 }, new)
        }
        #[bridge::export]
        pub unsafe extern "system" fn $get_item(menu: u64, item: u32, by_position: i32, info: *mut Info<$kind>) -> i32 {
            let Some(item) = state().item(menu, item, by_position != 0).cloned() else { return fail(1456) };
            let $back = &item.text;
            item.give_info(&mut *info, $narrow);
            1
        }
        #[bridge::export]
        pub unsafe extern "system" fn $string(menu: u64, item: u32, buffer: *mut $kind, size: i32, flags: u32) -> i32 {
            let Some(item) = state().item(menu, item, flags & BY_POSITION != 0).cloned() else { return fail(1456) };
            let $back = &item.text;
            let text: Vec<$kind> = $narrow;
            if buffer.is_null() { text.len() as i32 } else { give(&text, buffer, size.max(0) as usize) as i32 }
        }
    )* };
}
both! {
    u16: AppendMenuW InsertMenuW ModifyMenuW InsertMenuItemW SetMenuItemInfoW GetMenuItemInfoW GetMenuStringW, false,
        |text| slice(text).to_vec(), |text| text.clone();
    u8: AppendMenuA InsertMenuA ModifyMenuA InsertMenuItemA SetMenuItemInfoA GetMenuItemInfoA GetMenuStringA, true,
        |text| wide(text), |text| narrow(text);
}

// ---- Aus den Ressourcen ----

/// Liest Menüs in beiden Fassungen, wie sie in Programmdateien stehen.
pub struct Reader<'a> {
    pub bytes: &'a [u8],
    pub at: usize,
}
impl Reader<'_> {
    pub fn word(&mut self) -> Option<u16> {
        let value = self.bytes.get(self.at..self.at + 2)?;
        self.at += 2;
        Some(u16::from_le_bytes(value.try_into().ok()?))
    }
    pub fn long(&mut self) -> Option<u32> {
        Some(u32::from(self.word()?) | u32::from(self.word()?) << 16)
    }
    pub fn text(&mut self) -> Option<Vec<u16>> {
        let mut text = Vec::new();
        loop {
            match self.word()? {
                0 => return Some(text),
                c => text.push(c),
            }
        }
    }
    /// Auf 4 Bytes ausrichten
    pub fn align(&mut self) {
        self.at = self.at.next_multiple_of(4);
    }
    fn items(&mut self, new: bool, depth: u32) -> Option<u64> {
        if depth > 16 {
            return None;
        }
        let mut items = Vec::new();
        loop {
            let (mut item, popup, last);
            if new {
                self.align();
                let (kind, state, id, flags) = (self.long()?, self.long()?, self.long()?, self.word()?);
                item = Item { id, kind: kind & KINDS, state: state & STATES, text: self.text()?, ..Item::default() };
                self.align();
                (popup, last) = (flags & 1 != 0, flags & 0x80 != 0);
                if popup {
                    self.long()?; // Nummer für die Hilfe
                }
            } else {
                let flags = u32::from(self.word()?);
                (popup, last) = (flags & POPUP != 0, flags & 0x80 != 0);
                let id = if popup { 0 } else { self.word()?.into() };
                item = Item { id, kind: flags & KINDS, state: flags & (DISABLED | CHECKED), text: self.text()?, ..Item::default() };
                if !popup && id == 0 && item.text.is_empty() {
                    item.kind |= SEPARATES;
                }
            }
            if popup {
                item.submenu = self.items(new, depth + 1)?;
            }
            items.push(item);
            if last || items.len() > 5000 {
                break;
            }
        }
        let mut state = state();
        let menu = state.add_menu();
        state.menus.get_mut(&menu)?.items = items;
        Some(menu)
    }
}
fn read(bytes: &[u8]) -> u64 {
    let mut reader = Reader { bytes, at: 0 };
    let version = reader.word();
    let skip = usize::from(reader.word().unwrap_or(0));
    let new = version == Some(1);
    reader.at = 4 + skip;
    reader.items(new, 0).unwrap_or(0)
}
/// Menü einer Klasse oder aus einer Programmdatei
pub fn load(module: u64, name: &Name) -> u64 {
    if matches!(name, Name::Atom(0)) {
        return 0;
    }
    unsafe { resource::find(module, resource::MENU, name) }.map_or(0, read)
}
#[bridge::export]
pub unsafe extern "system" fn LoadMenuW(module: u64, name: *const u16) -> u64 {
    load(module, &Name::wide(name))
}
#[bridge::export]
pub unsafe extern "system" fn LoadMenuA(module: u64, name: *const u8) -> u64 {
    load(module, &Name::ansi(name))
}
#[bridge::export]
pub unsafe extern "system" fn LoadMenuIndirectW(template: *const u8) -> u64 {
    // Wie lang die Vorlage ist, sagt niemand. Sie endet mit ihrem letzten Eintrag.
    read(core::slice::from_raw_parts(template, 0x1_0000))
}
#[bridge::export]
pub unsafe extern "system" fn LoadMenuIndirectA(template: *const u8) -> u64 {
    LoadMenuIndirectW(template)
}

// ---- Tastenkürzel ----

/// ACCEL
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Key {
    flags: u8,
    key: u16,
    command: u16,
}
static TABLES: Mutex<Vec<Option<Vec<Key>>>> = Mutex::new(Vec::new());
fn table(handle: u64) -> Option<usize> {
    (handle as usize).checked_sub(0x7000_0001)
}
#[bridge::export]
pub unsafe extern "system" fn CreateAcceleratorTableW(keys: *const Key, count: i32) -> u64 {
    if count < 1 {
        return fail(ERROR_INVALID_PARAMETER) as u64;
    }
    let mut tables = TABLES.lock();
    tables.push(Some(core::slice::from_raw_parts(keys, count as usize).to_vec()));
    0x7000_0000 + tables.len() as u64
}
#[bridge::export]
pub unsafe extern "system" fn CreateAcceleratorTableA(keys: *const Key, count: i32) -> u64 {
    CreateAcceleratorTableW(keys, count)
}
#[bridge::export]
pub extern "system" fn DestroyAcceleratorTable(handle: u64) -> i32 {
    let mut tables = TABLES.lock();
    table(handle).and_then(|at| tables.get_mut(at)?.take()).is_some().into()
}
#[bridge::export]
pub unsafe extern "system" fn CopyAcceleratorTableW(handle: u64, target: *mut Key, count: i32) -> i32 {
    let tables = TABLES.lock();
    let Some(keys) = table(handle).and_then(|at| tables.get(at)?.as_ref()) else { return 0 };
    if target.is_null() {
        return keys.len() as i32;
    }
    let count = keys.len().min(count.max(0) as usize);
    core::ptr::copy_nonoverlapping(keys.as_ptr(), target, count);
    count as i32
}
#[bridge::export]
pub unsafe extern "system" fn LoadAcceleratorsW(module: u64, name: *const u16) -> u64 {
    let Some(bytes) = resource::find(module, resource::ACCELERATOR, &Name::wide(name)) else { return 0 };
    let word = |entry: &[u8], at| u16::from_le_bytes([entry[at], entry[at + 1]]);
    let keys: Vec<Key> = bytes.chunks_exact(8)
        .map(|entry| Key { flags: entry[0] & 0x1f, key: word(entry, 2), command: word(entry, 4) }).collect();
    CreateAcceleratorTableW(keys.as_ptr(), keys.len() as i32)
}
#[bridge::export]
pub unsafe extern "system" fn LoadAcceleratorsA(module: u64, name: *const u8) -> u64 {
    if (name as u64) < 0x10000 {
        return LoadAcceleratorsW(module, name.cast());
    }
    LoadAcceleratorsW(module, zero(wide(name)).as_ptr())
}
#[bridge::export]
pub unsafe extern "system" fn TranslateAcceleratorW(window: u64, handle: u64, message: *const Message) -> i32 {
    let message = message.read();
    let down = matches!(message.message, WM_KEYDOWN | WM_SYSKEYDOWN);
    let written = matches!(message.message, WM_CHAR | WM_SYSCHAR);
    if !down && !written {
        return 0;
    }
    let held = |key| input::GetKeyState(key) < 0;
    let modifiers = u8::from(held(0x10)) << 2 | u8::from(held(0x11)) << 3 | u8::from(held(0x12)) << 4;
    let found = {
        let tables = TABLES.lock();
        let keys = table(handle).and_then(|at| tables.get(at)?.as_ref());
        keys.and_then(|keys| keys.iter().copied().find(|entry| u64::from(entry.key) == client::sign(message.first) && match entry.flags & 1 {
            1 => down && entry.flags & 0x1c == modifiers,
            _ => written && entry.flags & 0x10 == modifiers & 0x10,
        }))
    };
    let Some(entry) = found else { return 0 };
    let id = u32::from(entry.command);
    // Ist der Eintrag im Menü gesperrt, gilt auch die Taste nicht.
    let menu = GetMenu(window);
    if menu != 0 && IsWindowEnabled(window) != 0 {
        send(window, WM_INITMENU, menu, 0);
    }
    let disabled = IsWindowEnabled(window) == 0 || state().item(menu, id, false).is_some_and(|item| !item.enabled());
    if !disabled {
        send(window, WM_COMMAND, u64::from(id) | 1 << 16, 0);
    }
    1
}
#[bridge::export]
pub unsafe extern "system" fn TranslateAcceleratorA(window: u64, handle: u64, message: *const Message) -> i32 {
    TranslateAcceleratorW(window, handle, message)
}
#[bridge::export]
pub unsafe extern "system" fn TranslateAccelerator(window: u64, handle: u64, message: *const Message) -> i32 {
    TranslateAcceleratorW(window, handle, message)
}
