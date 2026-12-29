// SPDX-License-Identifier: GPL-2.0-or-later
//! Text mit Verweisen (SysLink): `Mehr dazu <a href="https://example.com">hier</a>`. Ein Klick meldet sich nur beim
//! Fenster darüber, geöffnet wird von hier aus nichts.
use crate::common::*;
use alloc::vec::Vec;
use grafik::{theme, Rect};
use gui::*;
use gui::own_color as color;

struct Link {
    address: Vec<u16>,
    name: Vec<u16>,
    /// LIS_-Werte ohne den Tastaturfokus
    state: u32,
}
/// Ein Wort oder die Lücke dahinter
struct Piece {
    text: Vec<u16>,
    link: Option<usize>,
    space: bool,
    line_end: bool,
}
#[derive(Default)]
struct Text {
    pieces: Vec<Piece>,
    links: Vec<Link>,
    font: u64,
    focus: usize,
    /// Bei welchem Verweis die Maustaste gedrückt wurde
    pressed: Option<usize>,
}
static TEXTS: Store<Text> = Store::new();

/// LITEM
#[repr(C)]
#[derive(Clone, Copy)]
struct Item {
    mask: u32,
    index: i32,
    state: u32,
    state_mask: u32,
    name: [u16; 48],
    address: [u16; 2084],
}
/// NMLINK
#[repr(C)]
struct Click {
    header: Header,
    item: Item,
}
const ENABLED: u32 = 2;
const VISITED: u32 = 4;

fn find(text: &[u16], what: &str) -> Option<usize> {
    let what: Vec<u16> = what.encode_utf16().collect();
    text.windows(what.len()).position(|part| part.iter().zip(&what).all(|(&a, &b)| u8::try_from(a).is_ok_and(|a| u16::from(a.to_ascii_lowercase()) == b)))
}
/// Wert von `name="…"` in einem Anfang wie `<a href="…">`, die Anführungszeichen dürfen fehlen.
fn attribute(tag: &[u16], name: &str) -> Vec<u16> {
    let Some(at) = find(tag, name) else { return Vec::new() };
    let rest = &tag[at + name.len()..];
    match rest.first() {
        Some(&quote @ (0x22 | 0x27)) => rest[1..].iter().copied().take_while(|&unit| unit != quote).collect(),
        _ => rest.iter().copied().take_while(|&unit| unit != 0x20).collect(),
    }
}
fn parse(mut text: &[u16]) -> (Vec<Piece>, Vec<Link>) {
    let (mut pieces, mut links) = (Vec::new(), Vec::new());
    let mut add = |text: &[u16], link: Option<usize>| {
        let mut rest = text;
        while let Some(&first) = rest.first() {
            let kind = |unit: u16| match unit {
                0xa => 2,
                0x20 | 0x9 | 0xd => 1,
                _ => 0,
            };
            let count = if first == 0xa { 1 } else { rest.iter().take_while(|&&unit| kind(unit) == kind(first)).count() };
            let (part, after) = rest.split_at(count);
            let part = part.iter().copied().filter(|unit| *unit != 0xd).collect();
            pieces.push(Piece { text: part, link, space: kind(first) == 1, line_end: kind(first) == 2 });
            rest = after;
        }
    };
    while let Some(start) = find(text, "<a").filter(|&at| matches!(text.get(at + 2), Some(0x20 | 0x3e))) {
        let Some(open) = text[start..].iter().position(|&unit| unit == 0x3e).map(|at| start + at) else { break };
        let Some(close) = find(&text[open..], "</a>").map(|at| open + at) else { break };
        add(&text[..start], None);
        let tag = &text[start..open];
        links.push(Link { address: attribute(tag, " href="), name: attribute(tag, " id="), state: ENABLED });
        add(&text[open + 1..close], Some(links.len() - 1));
        text = &text[close + 4..];
    }
    add(text, None);
    (pieces, links)
}

/// Lage aller Teile bei dieser Breite und die Höhe zusammen
unsafe fn arrange(handle: u64, width: i32) -> (Vec<Rect>, i32) {
    // Messen schickt keine Nachrichten, die Daten dürfen dabei gesperrt sein.
    TEXTS.with(handle, |text| {
        let line = measure(text.font, &[0x58])[1].max(1);
        let (mut x, mut y) = (0, 0);
        let places = text.pieces.iter().map(|piece| {
            if piece.line_end {
                (x, y) = (0, y + line);
                return Rect::default();
            }
            let wide = measure(text.font, &piece.text)[0];
            // Eine Lücke bricht nie um und verschwindet am Anfang einer Zeile.
            if !piece.space && x > 0 && x + wide > width {
                (x, y) = (0, y + line);
            }
            let place = Rect::sized(x, y, if piece.space && x == 0 && y > 0 { 0 } else { wide }, line);
            x = place.right;
            place
        }).collect();
        (places, y + line)
    }).unwrap_or_default()
}
unsafe fn paint(handle: u64) {
    let (places, _) = arrange(handle, size(handle).right);
    let has_focus = GetFocus() == handle;
    let enabled = IsWindowEnabled(handle) != 0;
    let mut info = Paint::default();
    let dc = BeginPaint(handle, &mut info);
    SetTextColor(dc, color(if enabled { theme::INK } else { theme::FAINT }));
    let brush = SendMessageW(GetParent(handle), 0x138, dc, handle as i64) as u64; // WM_CTLCOLORSTATIC
    if brush != 0 {
        FillRect(dc, &size(handle), brush);
    } else {
        fill(dc, &size(handle), color(theme::CANVAS));
    }
    let level = SaveDC(dc);
    SetBkMode(dc, 1);
    TEXTS.with(handle, |text| {
        SelectObject(dc, text.font);
        for (piece, place) in text.pieces.iter().zip(&places).filter(|(_, place)| !place.is_empty()) {
            let link = piece.link.and_then(|at| text.links.get(at)).filter(|link| link.state & ENABLED != 0);
            if let Some(link) = link.filter(|_| enabled) {
                let ink = color(if link.state & VISITED != 0 { theme::MUTED } else { crate::accent() });
                SetTextColor(dc, ink);
                // Mit der Tastatur gewählt: der Strich ist dicker.
                let thick = if has_focus && piece.link == Some(text.focus) { 2 } else { 1 };
                fill(dc, &Rect { top: place.bottom - 1 - thick, bottom: place.bottom - 1, ..*place }, ink);
            } else {
                SetTextColor(dc, color(if enabled { theme::INK } else { theme::FAINT }));
            }
            let mut place = *place;
            DrawTextW(dc, piece.text.as_ptr(), piece.text.len() as i32, &mut place, 0x920); // einzeilig, kein &, nicht abschneiden
        }
    });
    RestoreDC(dc, level);
    EndPaint(handle, &info);
}
unsafe fn link_at(handle: u64, place: i64) -> Option<usize> {
    let (places, _) = arrange(handle, size(handle).right);
    TEXTS.with(handle, |text| {
        let hit = text.pieces.iter().zip(&places).find(|(_, area)| area.contains(low(place), high(place)))?.0.link?;
        (text.links[hit].state & ENABLED != 0).then_some(hit)
    }).flatten()
}
unsafe fn describe(handle: u64, at: usize) -> Option<Item> {
    let focused = GetFocus() == handle;
    TEXTS.with(handle, |text| {
        let link = text.links.get(at)?;
        let state = link.state | u32::from(focused && text.focus == at);
        let mut item = Item { mask: 0xf, index: at as i32, state, state_mask: 0xf, name: [0; 48], address: [0; 2084] };
        for (from, to) in [(&link.name, &mut item.name[..]), (&link.address, &mut item.address[..])] {
            let count = from.len().min(to.len() - 1);
            to[..count].copy_from_slice(&from[..count]);
        }
        Some(item)
    }).flatten()
}
unsafe fn tell(handle: u64, at: usize, code: i32) {
    if let Some(item) = describe(handle, at) {
        notify(handle, code, &mut Click { header: Header::default(), item });
    }
}

#[bridge::callback]
pub unsafe extern "system" fn proc(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    match message {
        0x81 => TEXTS.add(handle, Text { font: GetStockObject(17), ..Text::default() }),
        0x82 => drop(TEXTS.remove(handle)),
        // WM_CREATE und WM_SETTEXT
        0x1 | 0xc => {
            let result = DefWindowProcW(handle, message, first, second);
            let (pieces, links) = parse(&window_text(handle));
            TEXTS.with(handle, |text| (text.pieces, text.links, text.focus, text.pressed) = (pieces, links, 0, None));
            repaint(handle);
            return result;
        }
        0xf => {
            paint(handle);
            return 0;
        }
        0x14 => return 1,
        0x30 => {
            TEXTS.with(handle, |text| text.font = if first != 0 { first } else { GetStockObject(17) });
            repaint(handle);
            return 0;
        }
        0x31 => return TEXTS.with(handle, |text| text.font as i64).unwrap_or(0),
        // Größe, Fokus kommt und geht, gesperrt
        0x5 | 0x7 | 0x8 | 0xa => repaint(handle),
        0x20 => {
            let mut place = grafik::Point::default();
            GetCursorPos(&mut place);
            ScreenToClient(handle, &mut place);
            if link_at(handle, i64::from(place.x as u16) | i64::from(place.y as u16) << 16).is_some() {
                SetCursor(LoadCursorW(0, 32649 as *const u16));
                return 1;
            }
        }
        0x84 => {
            // Neben den Verweisen gehen Klicks an das Fenster darunter.
            let mut place = grafik::Point { x: low(second), y: high(second) };
            ScreenToClient(handle, &mut place);
            let hit = link_at(handle, i64::from(place.x as u16) | i64::from(place.y as u16) << 16);
            return if hit.is_some() { 1 } else { -1 };
        }
        0x201 => {
            let hit = link_at(handle, second);
            TEXTS.with(handle, |text| {
                text.pressed = hit;
                text.focus = hit.unwrap_or(text.focus);
            });
            if hit.is_some() {
                SetFocus(handle);
                repaint(handle);
            }
            return 0;
        }
        0x202 => {
            let pressed = TEXTS.with(handle, |text| text.pressed.take()).flatten();
            if let Some(at) = pressed.filter(|_| pressed == link_at(handle, second)) {
                tell(handle, at, -2); // NM_CLICK
            }
            return 0;
        }
        // Mit Tab von Verweis zu Verweis, am Ende geht es im Dialog weiter.
        0x87 => {
            let back = GetKeyState(0x10) < 0;
            let more = TEXTS.with(handle, |text| if back { text.focus > 0 } else { text.focus + 1 < text.links.len() });
            let key = if second != 0 { first } else { 0 };
            return if key == 0xd || key == 9 && more == Some(true) { 4 } else { 0x20 };
        }
        0x100 if first == 9 => {
            let back = GetKeyState(0x10) < 0;
            TEXTS.with(handle, |text| {
                let next = if back { text.focus.saturating_sub(1) } else { text.focus + 1 };
                text.focus = next.min(text.links.len().saturating_sub(1));
            });
            repaint(handle);
            return 0;
        }
        0x100 if first == 0xd => {
            let focus = TEXTS.with(handle, |text| text.focus).unwrap_or(0);
            tell(handle, focus, -4); // NM_RETURN
            return 0;
        }
        // LM_HITTEST: Punkt, dann LITEM
        0x700 => {
            let place = (second as *const grafik::Point).read();
            let hit = link_at(handle, i64::from(place.x as u16) | i64::from(place.y as u16) << 16);
            let Some(item) = hit.and_then(|at| describe(handle, at)) else { return 0 };
            (second as *mut u8).add(8).cast::<Item>().write_unaligned(item);
            return 1;
        }
        // LM_GETIDEALSIZE
        0x701 => {
            let width = if first == 0 { size(handle).right } else { first as i32 };
            let (places, height) = arrange(handle, width);
            if second != 0 {
                (second as *mut [i32; 2]).write([places.iter().map(|place| place.right).max().unwrap_or(0), height]);
            }
            return height.into();
        }
        // LM_SETITEM, LM_GETITEM
        0x702 | 0x703 => {
            let target = &mut *(second as *mut Item);
            let Some(item) = usize::try_from(target.index).ok().and_then(|at| describe(handle, at)) else { return 0 };
            if message == 0x703 {
                if target.mask & 2 != 0 {
                    target.state = item.state & target.state_mask;
                }
                if target.mask & 4 != 0 {
                    target.name = item.name;
                }
                if target.mask & 8 != 0 {
                    target.address = item.address;
                }
                return 1;
            }
            let new = *target;
            let until_end = |text: &[u16]| text.iter().copied().take_while(|&unit| unit != 0).collect::<Vec<u16>>();
            TEXTS.with(handle, |text| {
                if new.mask & 2 != 0 && new.state_mask & 1 != 0 && new.state & 1 != 0 {
                    text.focus = new.index as usize;
                }
                let link = &mut text.links[new.index as usize];
                if new.mask & 2 != 0 {
                    replace_bits(&mut link.state, new.state, new.state_mask & (ENABLED | VISITED));
                }
                if new.mask & 4 != 0 {
                    link.name = until_end(&new.name);
                }
                if new.mask & 8 != 0 {
                    link.address = until_end(&new.address);
                }
            });
            repaint(handle);
            return 1;
        }
        _ => {}
    }
    DefWindowProcW(handle, message, first, second)
}
