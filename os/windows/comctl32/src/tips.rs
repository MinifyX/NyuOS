// SPDX-License-Identifier: GPL-2.0-or-later
//! Kleine Hinweise neben der Maus (tooltips_class32)
use crate::{common::*, subclass::{RemoveWindowSubclass, SetWindowSubclass, DefSubclassProc}};
use alloc::vec::Vec;
use grafik::{theme, Point, Rect};
use gui::*;
use gui::own_color as color;

const IS_WINDOW: u32 = 1;
const CENTER: u32 = 2;
const SUBCLASS: u32 = 0x10;
const TRACK: u32 = 0x20;
const ABSOLUTE: u32 = 0x80;
const SET_ITEM: u32 = 0x8000;
const NO_PREFIX: u32 = 2;
const PADDING: (i32, i32) = (9, 5);

/// TOOLINFO. Ältere Programme lassen das letzte Feld weg.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Info {
    size: u32,
    flags: u32,
    window: nt::Word,
    id: nt::Word,
    area: Rect,
    module: nt::Word,
    text: nt::Word,
    data: nt::SignedWord,
}
#[derive(Clone, PartialEq)]
enum Label {
    Text(Vec<u16>),
    /// Nummer in den Ressourcen dieses Moduls
    Number(u64, u32),
    /// Das Programm wird jedes Mal gefragt.
    Ask,
}
#[derive(Clone)]
struct Tool {
    flags: u32,
    window: u64,
    id: u64,
    area: Rect,
    label: Label,
    data: i64,
}
impl Tool {
    /// Fenster, über dem die Maus sein muss
    fn target(&self) -> u64 {
        if self.flags & IS_WINDOW != 0 { self.id } else { self.window }
    }
    unsafe fn covers(&self, window: u64, x: i32, y: i32) -> bool {
        let area = if self.flags & IS_WINDOW != 0 { size(window) } else { self.area };
        self.target() == window && self.flags & TRACK == 0 && area.contains(x, y)
    }
}
struct Tips {
    tools: Vec<Tool>,
    active: bool,
    /// Worüber die Maus gerade ist
    now: Option<(u64, u64)>,
    shown: bool,
    text: Vec<u16>,
    title: Vec<u16>,
    icon: u64,
    font: u64,
    /// Breite, ab der umgebrochen wird. Ohne sie steht alles in einer Zeile.
    width: i32,
    margin: Rect,
    /// Stelle für Hinweise, die das Programm selbst bewegt
    place: (i32, i32),
    /// Bis er kommt, bis er geht, bis der nächste kommt
    delays: [u32; 3],
    colors: [Option<u32>; 2],
}
static ALL: Store<Tips> = Store::new();
fn with<T>(handle: u64, work: impl FnOnce(&mut Tips) -> T) -> Option<T> {
    ALL.with(handle, work)
}
/// Zeitgeber: zeigen, verstecken, nachsehen, ob die Maus noch da ist
const SHOW: u64 = 1;
const HIDE: u64 = 2;
const WATCH: u64 = 3;
const DELAYS: [u32; 3] = [500, 5000, 100];

unsafe fn load(module: u64, number: u32) -> Vec<u16> {
    let mut buffer = alloc::vec![0u16; 1024];
    let length = LoadStringW(module, number, buffer.as_mut_ptr(), 1024);
    buffer.truncate(length.max(0) as usize);
    buffer
}
unsafe fn label(module: u64, text: u64, wide: bool) -> Label {
    match text {
        ASK => Label::Ask,
        1..=0xffff => Label::Number(module, text as u32),
        _ => Label::Text(read_text(text, wide)),
    }
}
/// NMTTDISPINFO, `N` ist der Platz für den Text in Bytes
#[repr(C)]
struct Question<const N: usize> {
    header: Header,
    text: nt::Word,
    own: [u8; N],
    module: nt::Word,
    flags: u32,
    data: nt::SignedWord,
}
unsafe fn tell<T>(handle: u64, tool: &Tool, code: i32, entry: &mut T) -> i64 {
    (entry as *mut T).cast::<Header>().write(Header::about_part(handle, tool.id, code));
    SendMessageW(tool.window, 0x4e, tool.id, entry as *mut T as i64)
}
unsafe fn ask<const N: usize>(handle: u64, tool: &Tool, wide: bool) -> (Label, bool) {
    let mut entry = Question { header: Header::default(), text: 0, own: [0u8; N], module: 0, flags: tool.flags, data: tool.data as nt::SignedWord };
    entry.text = (entry.own.as_ptr() as u64) as nt::Word;
    tell(handle, tool, if wide { -530 } else { -520 }, &mut entry);
    // Der Platz ist vielleicht bis zum Rand voll.
    if entry.text == (entry.own.as_ptr() as u64) as nt::Word {
        entry.own[N - 2..].fill(0);
    }
    (label(client::sign(entry.module), client::sign(entry.text), wide), entry.flags & SET_ITEM != 0)
}
unsafe fn resolve(handle: u64, tool: &Tool) -> Vec<u16> {
    let label = if tool.label == Label::Ask {
        let wide = IsWindowUnicode(tool.window) != 0;
        let (label, keep) = if wide { ask::<160>(handle, tool, true) } else { ask::<80>(handle, tool, false) };
        if keep {
            with(handle, |tips| if let Some(tool) = tips.tools.iter_mut().find(|other| (other.window, other.id) == (tool.window, tool.id)) {
                tool.label = label.clone();
            });
        }
        label
    } else {
        tool.label.clone()
    };
    match label {
        Label::Text(text) => text,
        Label::Number(module, number) => load(module, number),
        Label::Ask => Vec::new(),
    }
}
/// Größe des ganzen Hinweises und Höhe der Überschrift
unsafe fn extent(handle: u64) -> Option<(i32, i32, i32)> {
    let (text, title, font, width, margin) = with(handle, |tips| {
        (tips.text.clone(), tips.title.clone(), tips.font, tips.width, tips.margin)
    })?;
    let dc = CreateCompatibleDC(0);
    SelectObject(dc, font);
    let mut area = Rect::sized(0, 0, if width > 0 { width } else { 0 }, 0);
    DrawTextW(dc, text.as_ptr(), text.len() as i32, &mut area, format(width) | 0x400);
    DeleteDC(dc);
    let head = if title.is_empty() { [0, 0] } else { measure(font, &title) };
    let head_height = if title.is_empty() { 0 } else { head[1] + 4 };
    Some((area.width().max(head[0]) + 2 * PADDING.0 + margin.left + margin.right,
        area.height() + head_height + 2 * PADDING.1 + margin.top + margin.bottom, head_height))
}
/// Umbrechen, Tabulatoren, `&` bleibt stehen
fn format(width: i32) -> u32 {
    if width > 0 { 0x10 | 0x40 | 0x800 } else { 0x20 | 0x800 }
}
unsafe fn show(handle: u64, tool: &Tool) {
    let text = resolve(handle, tool);
    let title = with(handle, |tips| {
        tips.text = text.clone();
        !tips.title.is_empty()
    });
    if text.is_empty() || IsWindow(handle) == 0 || title.is_none() {
        return hide(handle);
    }
    let Some((width, height, _)) = extent(handle) else { return };
    let screen = Rect::sized(0, 0, GetSystemMetrics(0), GetSystemMetrics(1));
    let (mut x, mut y);
    if tool.flags & TRACK != 0 {
        (x, y) = with(handle, |tips| tips.place).unwrap_or((0, 0));
        if tool.flags & ABSOLUTE == 0 {
            y += 20;
        }
    } else {
        let mut mouse = Point::default();
        GetCursorPos(&mut mouse);
        (x, y) = (mouse.x, mouse.y + 20);
        if y + height > screen.bottom {
            y = mouse.y - height - 4;
        }
        if tool.flags & CENTER != 0 {
            let mut area = Rect::default();
            GetWindowRect(tool.target(), &mut area);
            x = (area.left + area.right - width) / 2;
            y = area.bottom + 2;
        }
    }
    x = x.min(screen.right - width).max(0);
    y = y.min(screen.bottom - height).max(0);
    SetWindowPos(handle, 0, x, y, width, height, 0x14);
    with(handle, |tips| tips.shown = true);
    repaint(handle);
    // Das Programm darf ihn vorher selbst an seinen Platz setzen.
    tell(handle, tool, -521, &mut Header::default());
    ShowWindow(handle, 8);
}
unsafe fn hide(handle: u64) {
    for timer in [SHOW, HIDE, WATCH] {
        KillTimer(handle, timer);
    }
    let Some((shown, tool)) = with(handle, |tips| {
        let now = tips.now;
        (core::mem::take(&mut tips.shown), tips.tools.iter().find(|tool| Some((tool.window, tool.id)) == now).cloned())
    }) else { return };
    if shown {
        ShowWindow(handle, 0);
        if let Some(tool) = tool {
            tell(handle, &tool, -522, &mut Header::default());
        }
    }
}
fn find(handle: u64, window: u64, id: u64) -> Option<Tool> {
    with(handle, |tips| tips.tools.iter().find(|tool| (tool.window, tool.id) == (window, id)).cloned()).flatten()
}
fn current(handle: u64) -> Option<Tool> {
    let (window, id) = with(handle, |tips| tips.now)??;
    find(handle, window, id)
}
/// Ein Fenster hat diese Nachricht bekommen.
pub unsafe fn relay(handle: u64, window: u64, message: u32, second: i64) {
    match message {
        0x200 | 0xa0 => {
            let Some((active, tools, before, shown, delays)) = with(handle, |tips| {
                (tips.active, tips.tools.clone(), tips.now, tips.shown, tips.delays)
            }) else { return };
            let tool = tools.iter().find(|tool| tool.covers(window, low(second), high(second))).filter(|_| active);
            let now = tool.map(|tool| (tool.window, tool.id));
            if now == before {
                return;
            }
            hide(handle);
            with(handle, |tips| tips.now = now);
            if now.is_some() {
                SetTimer(handle, SHOW, if shown { delays[2] } else { delays[0] }, 0);
                SetTimer(handle, WATCH, 200, 0);
            }
        }
        // Wer klickt oder tippt, braucht keinen Hinweis mehr. `now` bleibt, sonst käme er gleich wieder.
        0x100 | 0x104 | 0x201 | 0x204 | 0x207 | 0x20a => hide(handle),
        _ => {}
    }
}
#[bridge::callback]
unsafe extern "system" fn listen(window: u64, message: u32, first: u64, second: i64, tip: u64, _data: u64) -> i64 {
    relay(tip, window, message, second);
    if message == 0x82 {
        RemoveWindowSubclass(window, Some(listen), tip);
    }
    DefSubclassProc(window, message, first, second)
}
unsafe fn timer(handle: u64, number: u64) {
    let Some(tool) = current(handle) else { return hide(handle) };
    match number {
        SHOW => {
            KillTimer(handle, SHOW);
            show(handle, &tool);
            if let Some(delay) = with(handle, |tips| tips.delays[1]).filter(|_| tool.flags & TRACK == 0) {
                SetTimer(handle, HIDE, delay, 0);
            }
        }
        HIDE => {
            hide(handle);
            // Damit er wiederkommt, wenn die Maus weg war
            SetTimer(handle, WATCH, 200, 0);
        }
        _ => {
            let (mut mouse, window) = (Point::default(), tool.target());
            GetCursorPos(&mut mouse);
            ScreenToClient(window, &mut mouse);
            if IsWindow(window) == 0 || !tool.covers(window, mouse.x, mouse.y) {
                hide(handle);
                with(handle, |tips| tips.now = None);
            }
        }
    }
}
unsafe fn paint(handle: u64) {
    let mut info = Paint::default();
    let dc = BeginPaint(handle, &mut info);
    let all = size(handle);
    let head = extent(handle).map_or(0, |extent| extent.2);
    if let Some((text, title, font, width, margin, [back, ink])) = with(handle, |tips| {
        (tips.text.clone(), tips.title.clone(), tips.font, tips.width, tips.margin, tips.colors)
    }) {
        fill(dc, &all, color(theme::BORDER));
        fill(dc, &all.grown(-1), back.unwrap_or(color(theme::SURFACE)));
        SetBkMode(dc, 1);
        SelectObject(dc, font);
        SetTextColor(dc, ink.unwrap_or(color(theme::INK)));
        let mut area = Rect { left: PADDING.0 + margin.left, top: PADDING.1 + margin.top, right: all.right, bottom: all.bottom };
        if head != 0 {
            DrawTextW(dc, title.as_ptr(), title.len() as i32, &mut area.clone(), 0x820);
            area.top += head;
            SetTextColor(dc, ink.unwrap_or(color(theme::MUTED)));
        }
        area.right -= PADDING.0 + margin.right;
        DrawTextW(dc, text.as_ptr(), text.len() as i32, &mut area, format(width));
    }
    EndPaint(handle, &info);
}
/// Seit Windows XP gibt es `data`, davor war die Struktur kürzer.
const WITH_DATA: usize = core::mem::offset_of!(Info, data) + size_of::<nt::SignedWord>();
unsafe fn read(info: *const Info, wide: bool) -> Tool {
    let head = &raw const *info;
    let data = if (*head).size as usize >= WITH_DATA { (*head).data } else { 0 };
    Tool { flags: (*head).flags, window: client::sign((*head).window), id: client::sign((*head).id), area: (*head).area,
        label: label(client::sign((*head).module), client::sign((*head).text), wide), data: i64::from(data) }
}
unsafe fn write(tool: &Tool, info: *mut Info, wide: bool) {
    let target = (*info).text;
    if let Label::Text(text) = &tool.label {
        // So viel muss laut Doku Platz sein.
        write_text(text, client::sign(target), 80, wide);
    }
    ((*info).flags, (*info).window, (*info).id, (*info).area) = (tool.flags, tool.window as nt::Word, tool.id as nt::Word, tool.area);
    if (*info).size as usize >= WITH_DATA {
        (*info).data = tool.data as nt::SignedWord;
    }
}
/// Bereiche eines Steuerelements, das seine Hinweise selbst verwaltet. Nach dem Text fragt es das Programm.
pub unsafe fn set_areas(handle: u64, window: u64, areas: &[(u64, Rect)]) {
    with(handle, |tips| {
        tips.tools.retain(|tool| tool.window != window);
        tips.tools.extend(areas.iter().map(|&(id, area)| Tool { flags: 0, window, id, area, label: Label::Ask, data: 0 }));
    });
}
/// Hinweise für ein Steuerelement
pub unsafe fn create(owner: u64) -> u64 {
    CreateWindowExW(0, wide("tooltips_class32").as_ptr(), core::ptr::null(), 0x8000_0003 | NO_PREFIX, 0, 0, 0, 0, owner, 0, 0, 0)
}
#[bridge::callback]
pub unsafe extern "system" fn proc(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    let info = second as *mut Info;
    // Ab hier gibt es die Nachrichten mit Text ein zweites Mal, dann in UTF-16.
    let is_wide = (0x432..=0x43b).contains(&message);
    match message {
        0x81 => {
            ALL.add(handle, Tips { tools: Vec::new(), active: true, now: None, shown: false, text: Vec::new(), title: Vec::new(), icon: 0,
                font: GetStockObject(17), width: -1, margin: Rect::default(), place: (0, 0), delays: DELAYS, colors: [None; 2] });
            return DefWindowProcW(handle, message, first, second);
        }
        0x82 => {
            let tools = ALL.remove(handle).map_or(Vec::new(), |tips| tips.tools);
            for tool in tools.iter().filter(|tool| tool.flags & SUBCLASS != 0) {
                RemoveWindowSubclass(tool.target(), Some(listen), handle);
            }
            return DefWindowProcW(handle, message, first, second);
        }
        0xf => paint(handle),
        0x14 => return 1,
        0x84 => return -1, // Klicks gehen durch
        0x21 => return 3,
        0x113 => timer(handle, first),
        0x30 => {
            with(handle, |tips| tips.font = if first == 0 { tips.font } else { first });
        }
        0x31 => return with(handle, |tips| tips.font as i64).unwrap_or(0),
        0x401 => {
            with(handle, |tips| tips.active = first != 0);
            if first == 0 {
                hide(handle);
            }
        }
        0x403 => {
            let time = low(second);
            with(handle, |tips| match (first, u32::try_from(time)) {
                (0, Ok(time)) => tips.delays = [time, 10 * time, time / 5],
                (1, Ok(time)) => tips.delays[2] = time,
                (2, Ok(time)) => tips.delays[1] = time,
                (3, Ok(time)) => tips.delays[0] = time,
                (0..=3, Err(_)) => tips.delays = DELAYS,
                _ => {}
            });
        }
        0x415 => return with(handle, |tips| match first {
            1 => tips.delays[2],
            2 => tips.delays[1],
            _ => tips.delays[0],
        }.into()).unwrap_or(0),
        // TTM_ADDTOOL
        0x404 | 0x432 => {
            if info.is_null() {
                return 0;
            }
            let tool = read(info, is_wide);
            if tool.flags & SUBCLASS != 0 {
                SetWindowSubclass(tool.target(), Some(listen), handle, 0);
            }
            with(handle, |tips| {
                tips.tools.retain(|other| (other.window, other.id) != (tool.window, tool.id));
                tips.tools.push(tool);
            });
            return 1;
        }
        // TTM_DELTOOL
        0x405 | 0x433 => {
            let key = Some((client::sign((*info).window), client::sign((*info).id)));
            if with(handle, |tips| tips.now) == Some(key) {
                hide(handle);
                with(handle, |tips| tips.now = None);
            }
            let gone = with(handle, |tips| {
                let at = tips.tools.iter().position(|tool| Some((tool.window, tool.id)) == key)?;
                let tool = tips.tools.remove(at);
                let last = !tips.tools.iter().any(|other| other.flags & SUBCLASS != 0 && other.target() == tool.target());
                (tool.flags & SUBCLASS != 0 && last).then_some(tool.target())
            }).flatten();
            if let Some(window) = gone {
                RemoveWindowSubclass(window, Some(listen), handle);
            }
        }
        // TTM_NEWTOOLRECT
        0x406 | 0x434 => {
            let new = ((*info).window, (*info).id, (*info).area);
            with(handle, |tips| if let Some(tool) = tips.tools.iter_mut().find(|tool| (tool.window, tool.id) == (client::sign(new.0), client::sign(new.1))) {
                tool.area = new.2;
            });
        }
        // TTM_RELAYEVENT mit einer ganzen MSG
        0x407 => {
            let message = second as *const nt::Word;
            relay(handle, client::sign(message.read()), message.add(1).read() as u32, client::sign(message.add(3).read()) as i64);
        }
        // TTM_GETTOOLINFO, TTM_GETTEXT
        0x408 | 0x435 | 0x40b | 0x438 => {
            let Some(tool) = find(handle, client::sign((*info).window), client::sign((*info).id)) else { return 0 };
            if matches!(message, 0x40b | 0x438) {
                let size = if first == 0 { 80 } else { first as usize };
                return write_text(&resolve(handle, &tool), client::sign((*info).text), size, is_wide) as i64;
            }
            write(&tool, info, is_wide);
            return 1;
        }
        // TTM_SETTOOLINFO, TTM_UPDATETIPTEXT
        0x409 | 0x436 | 0x40c | 0x439 => {
            let new = read(info, is_wide);
            let key = (new.window, new.id);
            let shown = with(handle, |tips| {
                let tool = tips.tools.iter_mut().find(|tool| (tool.window, tool.id) == key)?;
                if matches!(message, 0x409 | 0x436) { *tool = new } else { tool.label = new.label }
                (tips.shown && tips.now == Some(key)).then(|| tool.clone())
            }).flatten();
            if let Some(tool) = shown {
                show(handle, &tool);
            }
        }
        // TTM_HITTEST: Fenster und Stelle, dahinter ein TOOLINFO
        0x40a | 0x437 => {
            let place = (second as *const nt::Word).add(1).cast::<i32>();
            let (window, x, y) = (client::sign((second as *const nt::Word).read()), place.read(), place.add(1).read());
            let tools = with(handle, |tips| tips.tools.clone()).unwrap_or_default();
            let Some(tool) = tools.iter().find(|tool| tool.covers(window, x, y)) else { return 0 };
            write(tool, place.add(2) as *mut Info, is_wide);
            return 1;
        }
        0x40d => return with(handle, |tips| tips.tools.len() as i64).unwrap_or(0),
        // TTM_ENUMTOOLS, TTM_GETCURRENTTOOL
        0x40e | 0x43a | 0x40f | 0x43b => {
            let tool = if matches!(message, 0x40e | 0x43a) {
                with(handle, |tips| tips.tools.get(first as usize).cloned()).flatten()
            } else {
                current(handle).filter(|_| with(handle, |tips| tips.shown) == Some(true))
            };
            if let Some(tool) = tool.as_ref().filter(|_| second != 0) {
                write(tool, info, is_wide);
            }
            return tool.is_some().into();
        }
        // TTM_TRACKACTIVATE
        0x411 => {
            hide(handle);
            let tool = if first != 0 && second != 0 { find(handle, client::sign((*info).window), client::sign((*info).id)) } else { None };
            with(handle, |tips| tips.now = tool.as_ref().map(|tool| (tool.window, tool.id)));
            if let Some(tool) = tool {
                show(handle, &tool);
            }
        }
        0x412 => {
            let shown = with(handle, |tips| {
                tips.place = (low(second), high(second));
                tips.shown
            });
            if let Some(tool) = current(handle).filter(|tool| shown == Some(true) && tool.flags & TRACK != 0) {
                show(handle, &tool);
            }
        }
        0x413 | 0x414 => {
            with(handle, |tips| tips.colors[message as usize - 0x413] = Some(first as u32));
            repaint(handle);
        }
        0x416 => return with(handle, |tips| tips.colors[0]).flatten().unwrap_or(color(theme::SURFACE)).into(),
        0x417 => return with(handle, |tips| tips.colors[1]).flatten().unwrap_or(color(theme::INK)).into(),
        0x418 => return with(handle, |tips| core::mem::replace(&mut tips.width, second as i32)).unwrap_or(-1).into(),
        0x419 => return with(handle, |tips| tips.width).unwrap_or(-1).into(),
        0x41a => {
            let new = (second as *const Rect).read();
            with(handle, |tips| tips.margin = new);
        }
        0x41b => (second as *mut Rect).write(with(handle, |tips| tips.margin).unwrap_or_default()),
        0x41c => hide(handle),
        // TTM_UPDATE, TTM_POPUP
        0x41d | 0x422 => {
            let shown = with(handle, |tips| tips.shown) == Some(true);
            if let Some(tool) = current(handle).filter(|_| shown || message == 0x422) {
                show(handle, &tool);
            }
        }
        0x41e => {
            let Some(tool) = find(handle, client::sign((*info).window), client::sign((*info).id)) else { return 0 };
            let text = resolve(handle, &tool);
            with(handle, |tips| tips.text = text);
            return extent(handle).map_or(0, |(width, height, _)| i64::from(width & 0xffff | height << 16));
        }
        // TTM_ADJUSTRECT: vom Text zum Fenster oder umgekehrt
        0x41f => {
            let place = &mut *(second as *mut Rect);
            let sign = if first != 0 { 1 } else { -1 };
            *place = Rect { left: place.left - PADDING.0 * sign, top: place.top - PADDING.1 * sign, right: place.right + PADDING.0 * sign,
                bottom: place.bottom + PADDING.1 * sign };
            return 1;
        }
        0x420 | 0x421 => {
            let title = read_text(second as u64, message == 0x421);
            with(handle, |tips| (tips.title, tips.icon) = (title, first));
            return 1;
        }
        _ => return DefWindowProcW(handle, message, first, second),
    }
    0
}
