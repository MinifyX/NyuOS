// SPDX-License-Identifier: GPL-2.0-or-later
//! Werkzeugleiste (ToolbarWindow32)
use crate::{common::*, field::chevron, images, tips};
use alloc::vec::Vec;
use grafik::{theme, Rect};
use gui::*;
use gui::own_color as color;

const CHECKED: u8 = 1;
const PRESSED: u8 = 2;
const ENABLED: u8 = 4;
const HIDDEN: u8 = 8;
const WRAP: u8 = 0x20;
/// Art eines Knopfs
const SEPARATOR: u8 = 1;
const CHECK: u8 = 2;
const GROUP: u8 = 4;
const DROPDOWN: u8 = 8;
const AUTOSIZE: u8 = 0x10;
const WHOLE: u8 = 0x80;
/// Stile der Leiste
const TOOLTIPS: u32 = 0x100;
const WRAPABLE: u32 = 0x200;
/// Text neben statt unter dem Bild
const LIST: u32 = 0x1000;
const NO_RESIZE: u32 = 4;
const NO_ALIGN: u32 = 8;

const ARROW: i32 = 16;
/// `HINST_COMMCTRL`: Bilder, die Windows mitbringt
const OWN_IMAGES: u64 = u64::MAX;
/// Bilder der Sorte „Ansicht“ und davon das einzige, das wir gezeichnet haben
const VIEW_SMALL: u64 = 4;
const PARENT_FOLDER: usize = 8;

/// TBBUTTON
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Info {
    image: i32,
    command: i32,
    state: u8,
    kind: u8,
    unused: [u8; size_of::<nt::Word>() - 2],
    data: nt::SignedWord,
    text: nt::Word,
}
/// TBBUTTONINFO
#[repr(C)]
struct Change {
    size: u32,
    mask: u32,
    command: i32,
    image: i32,
    state: u8,
    kind: u8,
    width: u16,
    data: nt::SignedWord,
    text: nt::Word,
    length: i32,
}
struct Button {
    info: Info,
    label: Vec<u16>,
    /// 0 = nach Inhalt
    width: i32,
    place: Rect,
}
#[derive(Clone, Copy)]
enum Image {
    /// Platz in der eigenen Bilderliste
    Own(i32),
    /// Pfeil nach oben in einem Ordner
    ParentFolder,
    None,
}
struct Bar {
    buttons: Vec<Button>,
    /// Texte, auf die Knöpfe mit einer Nummer zeigen
    strings: Vec<Vec<u16>>,
    /// Bilder, die mit TB_ADDBITMAP kamen, und ihre eigene Liste
    added: Vec<Image>,
    own: u64,
    /// Normal, unter der Maus, gesperrt
    lists: [u64; 3],
    bitmap: (i32, i32),
    size: (i32, i32),
    font: u64,
    parent: u64,
    extended: u32,
    wide: bool,
    hover: Option<usize>,
    pressed: Option<usize>,
    /// Fenster für Hinweise
    tips: u64,
}
static BARS: Store<Bar> = Store::new();
fn with<T>(handle: u64, work: impl FnOnce(&mut Bar) -> T) -> Option<T> {
    BARS.with(handle, work)
}

impl Bar {
    fn find(&self, command: u64) -> Option<usize> {
        self.buttons.iter().position(|button| button.info.command == command as i32)
    }
    fn image_size(&self) -> (i32, i32) {
        images::size_of(self.lists[0]).unwrap_or(self.bitmap)
    }
    /// Legt alle Knöpfe von links nach rechts, bei Bedarf in mehreren Zeilen.
    fn arrange(&mut self, room: i32, style: u32) {
        let (image, beside) = (self.image_size(), style & LIST != 0);
        let font = self.font;
        let measured = |label: &[u16]| if label.is_empty() { [0; 2] } else { unsafe { measure(font, label) } };
        let mut cell = (self.size.0.max(image.0 + 12), self.size.1.max(image.1 + 12));
        for button in self.buttons.iter().filter(|button| button.info.kind & SEPARATOR == 0 && !button.label.is_empty()) {
            let text = measured(&button.label);
            if beside {
                cell.1 = cell.1.max(text[1] + 10);
            } else {
                cell = (cell.0.max(text[0] + 12), cell.1.max(image.1 + text[1] + 14));
            }
        }
        let (mut x, mut y) = (2, 2);
        for button in &mut self.buttons {
            if button.info.state & HIDDEN != 0 {
                button.place = Rect::default();
                continue;
            }
            let text = measured(&button.label)[0];
            let width = if button.info.kind & SEPARATOR != 0 {
                if button.info.image > 0 { button.info.image } else { 9 }
            } else {
                let arrow = if button.info.kind & DROPDOWN != 0 { ARROW } else { 0 };
                arrow + match button.width {
                    0 if beside => image.0 + 12 + if text > 0 { text + 6 } else { 0 },
                    0 if button.info.kind & AUTOSIZE != 0 => (image.0 + 12).max(text + 12),
                    0 => cell.0,
                    own => own,
                }
            };
            if style & WRAPABLE != 0 && x > 2 && x + width > room && button.info.kind & SEPARATOR == 0 {
                (x, y) = (2, y + cell.1);
            }
            button.place = Rect::sized(x, y, width, cell.1);
            x += width;
            if button.info.state & WRAP != 0 {
                (x, y) = (2, y + cell.1);
            }
        }
    }
    fn extent(&self) -> (i32, i32) {
        let edge = |part: fn(&Rect) -> i32| self.buttons.iter().map(|button| part(&button.place)).max().unwrap_or(0);
        let lowest = edge(|place| place.bottom);
        (edge(|place| place.right), if lowest == 0 { self.size.1.max(self.image_size().1 + 12) + 2 } else { lowest })
    }
    fn at(&self, x: i32, y: i32) -> Option<usize> {
        self.buttons.iter().position(|button| button.info.kind & SEPARATOR == 0 && button.place.contains(x, y))
    }
}

unsafe fn arrange(handle: u64) {
    let (room, style) = (size(handle).right, style(handle));
    let areas = with(handle, |bar| {
        bar.arrange(room, style);
        let visible = bar.buttons.iter().filter(|button| button.info.kind & SEPARATOR == 0 && button.info.state & HIDDEN == 0);
        (bar.tips, visible.map(|button| (button.info.command as u32 as u64, button.place)).collect::<Vec<_>>())
    });
    if let Some((tips, areas)) = areas {
        tips::set_areas(tips, handle, &areas);
    }
    repaint(handle);
}
/// So breit wie das Fenster darüber und so hoch wie nötig, wenn die Leiste sich selbst legen darf
unsafe fn fit(handle: u64) {
    let style = style(handle);
    arrange(handle);
    if style & NO_RESIZE != 0 {
        return;
    }
    let all = size(GetParent(handle));
    with(handle, |bar| bar.arrange(all.right, style));
    let Some((_, height)) = with(handle, |bar| bar.extent()) else { return };
    if style & NO_ALIGN != 0 {
        set_height(handle, height + 2, None); // Nur die Höhe gehört der Leiste.
        return arrange(handle);
    }
    let y = if style & 3 == 3 { all.bottom - height - 2 } else { 0 };
    set_height(handle, height + 2, Some((0, y, all.right)));
}

unsafe fn paint(handle: u64) {
    let mut info = Paint::default();
    let dc = BeginPaint(handle, &mut info);
    let (all, style) = (size(handle), style(handle));
    fill(dc, &all, color(theme::CANVAS));
    SetBkMode(dc, 1);
    let look = with(handle, |bar| {
        let list: Vec<_> = bar.buttons.iter().enumerate().filter(|(_, button)| button.info.state & HIDDEN == 0).map(|(at, button)| {
            let image = match usize::try_from(button.info.image) {
                _ if bar.lists[0] != 0 => Image::Own(button.info.image),
                Ok(at) => bar.added.get(at).copied().unwrap_or(Image::None),
                Err(_) => Image::None,
            };
            (button.info, button.label.clone(), button.place, image, bar.hover == Some(at), bar.pressed == Some(at))
        }).collect();
        (list, bar.font, bar.lists, bar.own, bar.image_size())
    });
    if let Some((buttons, font, lists, own, side)) = look {
        let old = SelectObject(dc, font);
        for (button, label, place, image, hover, down) in buttons {
            if button.kind & SEPARATOR != 0 {
                let middle = (place.left + place.right) / 2;
                fill(dc, &Rect { left: middle, right: middle + 1, top: place.top + 4, bottom: place.bottom - 4 }, color(theme::BORDER));
                continue;
            }
            let enabled = button.state & ENABLED != 0 && IsWindowEnabled(handle) != 0;
            let inner = Rect { left: place.left + 1, top: place.top + 1, right: place.right - 1, bottom: place.bottom - 1 };
            let on = button.state & (CHECKED | PRESSED) != 0 || down && hover;
            if enabled && (on || hover) {
                let back = if on { theme::HAIRLINE } else { theme::ELEVATED };
                round(dc, &inner, 6, color(back), color(theme::BORDER));
            }
            let arrow = if button.kind & DROPDOWN != 0 { ARROW } else { 0 };
            let center = |width: i32| (inner.left + inner.right - arrow - width) / 2;
            let beside = style & LIST != 0;
            let x = if beside && !label.is_empty() { inner.left + 5 } else { center(side.0) };
            let y = if beside || label.is_empty() { (inner.top + inner.bottom - side.1) / 2 } else { inner.top + 4 };
            let list = match (lists[2], lists[1]) {
                (0, _) if !enabled => 0,
                (list, _) if !enabled => list,
                (_, hot) if hover && hot != 0 => hot,
                _ => lists[0],
            };
            match image {
                Image::Own(at) if lists[0] == 0 => drop(images::draw(dc, own, at, x, y, !enabled)),
                Image::Own(at) if list == 0 => drop(images::draw(dc, lists[0], at, x, y, true)),
                Image::Own(at) => drop(images::draw(dc, list, at, x, y, false)),
                Image::ParentFolder => parent_folder(dc, x + (side.0 - 16) / 2, y + (side.1 - 16) / 2, enabled),
                Image::None => {}
            }
            SetTextColor(dc, color(if enabled { theme::INK } else { theme::FAINT }));
            let mut text = if beside { Rect { left: x + side.0 + 4, ..inner } } else {
                Rect { top: y + side.1 + 2, right: inner.right - arrow, ..inner }
            };
            if !label.is_empty() {
                DrawTextW(dc, label.as_ptr(), label.len() as i32, &mut text, if beside { 0x24 } else { 0x21 });
            }
            if arrow != 0 {
                let (x, y) = (inner.right - 7, (inner.top + inner.bottom) / 2 + 1);
                chevron(dc, x, y, &[(-4, -2), (0, 2), (4, -2)], if enabled { theme::MUTED } else { theme::FAINT });
            }
        }
        SelectObject(dc, old);
    }
    EndPaint(handle, &info);
}
unsafe fn line(dc: u64, points: &[(i32, i32)], rgb: u32) {
    let pen = CreatePen(0, 1, color(rgb));
    let old = SelectObject(dc, pen);
    MoveToEx(dc, points[0].0, points[0].1, core::ptr::null_mut());
    for point in &points[1..] {
        LineTo(dc, point.0, point.1);
    }
    SelectObject(dc, old);
    DeleteObject(pen);
}
unsafe fn parent_folder(dc: u64, x: i32, y: i32, enabled: bool) {
    let ink = if enabled { theme::INK } else { theme::FAINT };
    let at = |points: &[(i32, i32)]| points.iter().map(|point| (x + point.0, y + point.1)).collect::<Vec<_>>();
    line(dc, &at(&[(1, 13), (1, 2), (6, 2), (8, 4), (14, 4), (14, 13), (1, 13)]), ink);
    line(dc, &at(&[(8, 11), (8, 6)]), ink);
    line(dc, &at(&[(5, 9), (8, 6), (12, 10)]), ink);
}

/// Text eines neuen Knopfs: Nummer eines früher gegebenen Texts oder Zeiger
unsafe fn label(handle: u64, text: u64, wide: bool) -> Vec<u16> {
    match text {
        ASK => Vec::new(),
        0..=0xffff => with(handle, |bar| bar.strings.get(text as usize).cloned()).flatten().unwrap_or_default(),
        _ => read_text(text, wide),
    }
}
unsafe fn insert(handle: u64, at: usize, info: *const Info, wide: bool) {
    let info = info.read();
    let label = label(handle, client::sign(info.text), wide);
    with(handle, |bar| {
        let at = at.min(bar.buttons.len());
        bar.buttons.insert(at, Button { info, label, width: 0, place: Rect::default() });
        (bar.hover, bar.pressed) = (None, None);
    });
}
/// Mehrere Texte hintereinander, am Ende eine leere Zeichenkette. Aus Ressourcen geht es nicht.
unsafe fn add_strings(handle: u64, module: u64, mut text: u64, wide: bool) -> i64 {
    if module != 0 || text <= 0xffff {
        return -1;
    }
    let mut new = Vec::new();
    loop {
        let one = read_text(text, wide);
        if one.is_empty() {
            break;
        }
        text += (text_length(&one, wide) as u64 + 1) * if wide { 2 } else { 1 };
        new.push(one);
    }
    with(handle, |bar| {
        bar.strings.extend(new.iter().cloned());
        (bar.strings.len() - new.len()) as i64
    }).unwrap_or(-1)
}
/// TBADDBITMAP
unsafe fn add_bitmap(handle: u64, count: usize, module: u64, number: u64) -> i64 {
    let count = count.min(1000);
    let Some((first, own, side)) = with(handle, |bar| (bar.added.len(), bar.own, bar.bitmap)) else { return -1 };
    let new: Vec<Image> = if module == OWN_IMAGES {
        let view = number & !1 == VIEW_SMALL;
        // So viele Bilder hat jede Sorte. Was wir nicht gezeichnet haben, bleibt leer.
        let count = if view { 12 } else { 15 };
        (0..count).map(|at| if view && at == PARENT_FOLDER { Image::ParentFolder } else { Image::None }).collect()
    } else {
        let bitmap = if module == 0 { number } else { LoadImageW(module, number as *const u16, 0, 0, 0, 0x2000) };
        let own = if own != 0 { own } else { images::ImageList_Create(side.0, side.1, 0, 0, 0) };
        with(handle, |bar| bar.own = own);
        let start = images::ImageList_AddMasked(own, bitmap, 0xc0_c0c0); // Hellgrau ist durchsichtig.
        if module != 0 {
            DeleteObject(bitmap);
        }
        if start < 0 {
            return -1;
        }
        (0..count as i32).map(|at| Image::Own(start + at)).collect()
    };
    with(handle, |bar| bar.added.extend(new));
    first as i64
}
unsafe fn set_state(handle: u64, command: u64, on: u8, off: u8) -> i64 {
    let done = with(handle, |bar| {
        let state = &mut bar.buttons.iter_mut().find(|button| button.info.command == command as i32)?.info.state;
        let old = core::mem::replace(state, *state & !off | on);
        Some(old ^ *state)
    }).flatten();
    match done {
        Some(change) if change & (HIDDEN | WRAP) != 0 => arrange(handle),
        Some(change) if change != 0 => repaint(handle),
        _ => {}
    }
    done.is_some().into()
}
fn state(handle: u64, command: u64) -> Option<u8> {
    with(handle, |bar| bar.find(command).map(|at| bar.buttons[at].info.state)).flatten()
}
/// NMTOOLBAR bis zum Text
#[repr(C)]
#[derive(Default)]
struct Entry {
    header: Header,
    command: i32,
    button: [nt::Word; 4],
    length: i32,
    text: nt::Word,
    place: Rect,
}
unsafe fn click(handle: u64, at: usize) {
    let Some(command) = with(handle, |bar| {
        let info = bar.buttons.get(at)?.info;
        if info.kind & CHECK != 0 {
            if info.kind & GROUP != 0 {
                // In einer Gruppe ist immer genau einer gedrückt.
                let grouped = |button: &Button| button.info.kind & (GROUP | SEPARATOR) == GROUP;
                let start = bar.buttons[..at].iter().rposition(|button| !grouped(button)).map_or(0, |i| i + 1);
                let end = bar.buttons[at..].iter().position(|button| !grouped(button)).map_or(bar.buttons.len(), |i| at + i);
                bar.buttons[start..end].iter_mut().for_each(|button| button.info.state &= !CHECKED);
                bar.buttons[at].info.state |= CHECKED;
            } else {
                bar.buttons[at].info.state ^= CHECKED;
            }
        }
        Some(info.command)
    }).flatten() else {
        return;
    };
    repaint(handle);
    let parent = with(handle, |bar| bar.parent).unwrap_or(0);
    SendMessageW(parent, 0x111, u64::from(command as u32 & 0xffff), handle as i64);
}
unsafe fn mouse(handle: u64, message: u32, x: i32, y: i32) {
    let found = with(handle, |bar| {
        let at = bar.at(x, y).filter(|&at| bar.buttons[at].info.state & ENABLED != 0);
        (at, core::mem::replace(&mut bar.hover, at) != at)
    });
    let Some((at, changed)) = found else { return };
    match message {
        0x200 => {
            if changed {
                repaint(handle);
            }
            if at.is_some() {
                TrackMouseEvent(&Track { size: size_of::<Track>() as u32, flags: 2, window: handle as nt::Word, time: 0 });
            }
        }
        0x201 | 0x203 => {
            let Some(at) = at else { return };
            let Some((info, place)) = with(handle, |bar| (bar.buttons[at].info, bar.buttons[at].place)) else { return };
            if info.kind & WHOLE != 0 || info.kind & DROPDOWN != 0 && x >= place.right - ARROW - 1 {
                let mut entry = Entry { command: info.command, place, ..Entry::default() };
                notify(handle, -710, &mut entry); // TBN_DROPDOWN
                with(handle, |bar| bar.hover = None);
                return repaint(handle);
            }
            with(handle, |bar| bar.pressed = Some(at));
            SetCapture(handle);
            repaint(handle);
        }
        _ => {
            let pressed = with(handle, |bar| bar.pressed.take()).flatten();
            if pressed.is_none() {
                return;
            }
            ReleaseCapture();
            repaint(handle);
            if pressed == at {
                click(handle, at.unwrap());
            }
        }
    }
}
unsafe fn change(handle: u64, command: u64, given: *const Change, wide: bool) -> bool {
    let given = &*given;
    let text = (given.mask & 2 != 0).then(|| label(handle, client::sign(given.text), wide));
    let done = with(handle, |bar| {
        // TBIF_BYINDEX
        let at = if given.mask & 0x8000_0000 != 0 { Some(command as usize) } else { bar.find(command) };
        let button = at.and_then(|at| bar.buttons.get_mut(at))?;
        let info = &mut button.info;
        if given.mask & 1 != 0 {
            info.image = given.image;
        }
        if given.mask & 4 != 0 {
            info.state = given.state;
        }
        if given.mask & 8 != 0 {
            info.kind = given.kind;
        }
        if given.mask & 0x10 != 0 {
            info.data = given.data;
        }
        if given.mask & 0x20 != 0 {
            info.command = given.command;
        }
        if given.mask & 0x40 != 0 {
            button.width = given.width.into();
        }
        if let Some(text) = text {
            button.label = text;
        }
        Some(())
    }).flatten().is_some();
    arrange(handle);
    done
}
unsafe fn read(handle: u64, command: u64, target: *mut Change, wide: bool) -> i64 {
    let target = &mut *target;
    with(handle, |bar| {
        let at = if target.mask & 0x8000_0000 != 0 { command as usize } else { bar.find(command)? };
        let button = bar.buttons.get(at)?;
        (target.command, target.image, target.state, target.kind, target.data, target.width) = (button.info.command, button.info.image,
            button.info.state, button.info.kind, button.info.data, button.place.width() as u16);
        if target.mask & 2 != 0 {
            write_text(&button.label, client::sign(target.text), target.length.max(0) as usize, wide);
        }
        Some(at as i64)
    }).flatten().unwrap_or(-1)
}

#[bridge::callback]
pub unsafe extern "system" fn proc(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    let index = first as usize;
    let pair = |value: (i32, i32)| i64::from(value.0 as u32 & 0xffff | (value.1 as u32) << 16);
    match message {
        0x81 => {
            BARS.add(handle, Bar { buttons: Vec::new(), strings: Vec::new(), added: Vec::new(), own: 0, lists: [0; 3], bitmap: (16, 16),
                size: (24, 24), font: GetStockObject(17), parent: 0, extended: 0, wide: true, hover: None, pressed: None, tips: 0 });
            return DefWindowProcW(handle, message, first, second);
        }
        1 => {
            let (parent, wide) = (GetParent(handle), wants_wide(handle));
            let tips = if style(handle) & TOOLTIPS != 0 { tips::create(handle) } else { 0 };
            with(handle, |bar| (bar.parent, bar.wide, bar.tips) = (parent, wide, tips));
            return 0;
        }
        0x82 => {
            if let Some(bar) = BARS.remove(handle) {
                images::ImageList_Destroy(bar.own);
                DestroyWindow(bar.tips);
            }
            return DefWindowProcW(handle, message, first, second);
        }
        5 => arrange(handle),
        0xf => paint(handle),
        0x14 => return 1,
        0x30 => {
            with(handle, |bar| bar.font = if first == 0 { bar.font } else { first });
            arrange(handle);
        }
        0x31 => return with(handle, |bar| bar.font).unwrap_or(0) as i64,
        0x200..=0x203 => {
            tips::relay(with(handle, |bar| bar.tips).unwrap_or(0), handle, message, second);
            mouse(handle, message, low(second), high(second));
        }
        // Nach dem Text für einen Hinweis fragt das Hinweisfenster uns, die Antwort kennt das Programm.
        0x4e => return SendMessageW(with(handle, |bar| bar.parent).unwrap_or(0), message, first, second),
        0x423 => return with(handle, |bar| bar.tips as i64).unwrap_or(0),
        0x424 => {
            with(handle, |bar| bar.tips = first);
            arrange(handle);
        }
        0x2a3 => {
            with(handle, |bar| bar.hover = None);
            repaint(handle);
        }
        0x215 => {
            with(handle, |bar| bar.pressed = None);
            repaint(handle);
        }
        // Zustand eines Knopfs ändern und abfragen
        0x401..=0x406 => {
            let bit = [ENABLED, CHECKED, PRESSED, HIDDEN, 0x10, 0x80][message as usize - 0x401];
            return if second as u16 != 0 { set_state(handle, first, bit, 0) } else { set_state(handle, first, 0, bit) };
        }
        0x409..=0x40e => {
            let bit = [ENABLED, CHECKED, PRESSED, HIDDEN, 0x10, 0x80][message as usize - 0x409];
            return state(handle, first).map_or(-1, |state| (state & bit != 0).into());
        }
        0x411 => return set_state(handle, first, second as u8, !0),
        0x412 => return state(handle, first).map_or(-1, Into::into),
        0x413 => {
            let given = second as *const nt::Word;
            return add_bitmap(handle, index, client::sign(given.read()), client::sign(given.add(1).read()));
        }
        // TB_ADDBUTTONS, TB_INSERTBUTTON
        0x414 | 0x444 => {
            for i in 0..index.min(1000) {
                insert(handle, usize::MAX, (second as *const Info).add(i), message == 0x444);
            }
            arrange(handle);
            return 1;
        }
        0x415 | 0x443 => {
            insert(handle, index, second as *const Info, message == 0x443);
            arrange(handle);
            return 1;
        }
        0x416 => {
            let done = with(handle, |bar| {
                let found = index < bar.buttons.len();
                if found {
                    bar.buttons.remove(index);
                    (bar.hover, bar.pressed) = (None, None);
                }
                found
            });
            arrange(handle);
            return (done == Some(true)).into();
        }
        0x417 => {
            let Some(info) = with(handle, |bar| bar.buttons.get(index).map(|button| button.info)).flatten() else { return 0 };
            (second as *mut Info).write(info);
            return 1;
        }
        0x418 => return with(handle, |bar| bar.buttons.len() as i64).unwrap_or(0),
        0x419 => return with(handle, |bar| bar.find(first).map_or(-1, |at| at as i64)).unwrap_or(-1),
        0x41c | 0x44d => return add_strings(handle, first, second as u64, message == 0x44d),
        // TB_GETITEMRECT nach Platz, TB_GETRECT nach Befehl
        0x41d | 0x433 => {
            let place = with(handle, |bar| {
                let at = if message == 0x433 { bar.find(first)? } else { index };
                bar.buttons.get(at).filter(|button| button.info.state & HIDDEN == 0).map(|button| button.place)
            }).flatten();
            let Some(place) = place else { return 0 };
            (second as *mut Rect).write(place);
            return 1;
        }
        0x41e => {}
        0x41f | 0x420 => {
            let size = (low(second).clamp(0, 1000), high(second).clamp(0, 1000));
            with(handle, |bar| *if message == 0x41f { &mut bar.size } else { &mut bar.bitmap } = size);
            arrange(handle);
            return 1;
        }
        0x421 => fit(handle),
        0x425 => return with(handle, |bar| core::mem::replace(&mut bar.parent, first) as i64).unwrap_or(0),
        0x428 => return with(handle, |bar| {
            let mut tops: Vec<i32> = bar.buttons.iter().map(|button| button.place.top).collect();
            tops.dedup();
            tops.len() as i64
        }).unwrap_or(0),
        0x42a | 0x42b => {
            let done = with(handle, |bar| {
                let at = if message == 0x42a { Some(index).filter(|&at| at < bar.buttons.len()) } else { bar.find(first) };
                at.map(|at| {
                    let info = &mut bar.buttons[at].info;
                    *if message == 0x42a { &mut info.command } else { &mut info.image } = second as i32;
                })
            }).flatten();
            repaint(handle);
            return done.is_some().into();
        }
        0x42c => return with(handle, |bar| bar.find(first).map_or(0, |at| bar.buttons[at].info.image.into())).unwrap_or(0),
        0x42d | 0x44b => {
            let Some(text) = with(handle, |bar| bar.find(first).map(|at| bar.buttons[at].label.clone())).flatten() else { return -1 };
            let wide = message == 0x44b;
            write_text(&text, second as u64, text_length(&text, wide) + 1, wide);
            return text_length(&text, wide) as i64;
        }
        // Bilderlisten: normal, unter der Maus, gesperrt
        0x430 | 0x434 | 0x436 => {
            let old = with(handle, |bar| core::mem::replace(&mut bar.lists[(message as usize - 0x430) / 2 - usize::from(message != 0x430)],
                second as u64));
            arrange(handle);
            return old.unwrap_or(0) as i64;
        }
        0x431 => return with(handle, |bar| bar.lists[0]).unwrap_or(0) as i64,
        0x435 => return with(handle, |bar| bar.lists[1]).unwrap_or(0) as i64,
        0x437 => return with(handle, |bar| bar.lists[2]).unwrap_or(0) as i64,
        0x438 => {
            SetWindowLongPtrW(handle, -16, second);
            arrange(handle);
        }
        0x439 => return style(handle).into(),
        0x43a => return with(handle, |bar| {
            let button = bar.buttons.iter().find(|button| button.info.kind & SEPARATOR == 0 && !button.place.is_empty());
            pair(button.map_or(bar.size, |button| (button.place.width(), button.place.height())))
        }).unwrap_or(0),
        0x43f | 0x441 => return read(handle, first, second as *mut Change, message == 0x43f),
        0x440 | 0x442 => return change(handle, first, second as *const Change, message == 0x440).into(),
        0x445 => {
            let place = second as *const i32;
            return with(handle, |bar| bar.at(place.read(), place.add(1).read()).map_or(-1, |at| at as i64)).unwrap_or(-1);
        }
        0x447 => return with(handle, |bar| bar.hover.map_or(-1, |at| at as i64)).unwrap_or(-1),
        0x448 => {
            let old = with(handle, |bar| {
                let new = usize::try_from(first as i32).ok().filter(|&at| at < bar.buttons.len());
                core::mem::replace(&mut bar.hover, new).map_or(-1, |at| at as i64)
            });
            repaint(handle);
            return old.unwrap_or(-1);
        }
        0x453 => {
            let Some(extent) = with(handle, |bar| bar.extent()) else { return 0 };
            (second as *mut [i32; 2]).write([extent.0, extent.1]);
            return 1;
        }
        0x454 => return with(handle, |bar| {
            let mask = if first == 0 { !0 } else { first as u32 };
            replace_bits(&mut bar.extended, second as u32, mask).into()
        }).unwrap_or(0),
        0x455 => return with(handle, |bar| bar.extended.into()).unwrap_or(0),
        0x2005 => return with(handle, |bar| core::mem::replace(&mut bar.wide, first != 0).into()).unwrap_or(0),
        0x2006 => return with(handle, |bar| bar.wide.into()).unwrap_or(0),
        _ => return DefWindowProcW(handle, message, first, second),
    }
    0
}
#[bridge::export]
pub unsafe extern "system" fn CreateToolbarEx(parent: u64, style: u32, number: u32, bitmaps: i32, module: u64, bitmap: u64,
    buttons: *const Info, count: i32, width: i32, height: i32, image_width: i32, image_height: i32, _size: u32) -> u64 {
    let bar = CreateWindowExW(0, wide("ToolbarWindow32").as_ptr(), core::ptr::null(), style | 0x4000_0000, 0, 0, 100, 30, parent,
        number.into(), 0, 0);
    if bar == 0 {
        return 0;
    }
    if image_width > 0 && image_height > 0 {
        with(bar, |bar| bar.bitmap = (image_width, image_height));
    }
    if width > 0 && height > 0 {
        with(bar, |bar| bar.size = (width, height));
    }
    if bitmaps > 0 {
        add_bitmap(bar, bitmaps as usize, module, bitmap);
    }
    if count > 0 && !buttons.is_null() {
        SendMessageW(bar, 0x444, count as u64, buttons as i64);
    }
    fit(bar);
    bar
}
