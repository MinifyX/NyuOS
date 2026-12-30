// SPDX-License-Identifier: GPL-2.0-or-later
//! Auswahlfeld mit Bildern (ComboBoxEx32): ein gewöhnliches Auswahlfeld, dessen Einträge wir zeichnen
use crate::{common::*, images};
use alloc::vec::Vec;
use grafik::{theme, Rect};
use gui::*;
use gui::own_color as color;

/// COMBOBOXEXITEM
#[repr(C)]
#[derive(Clone, Copy)]
struct Item {
    mask: u32,
    row: nt::SignedWord,
    text: nt::Word,
    size: i32,
    image: i32,
    selected: i32,
    overlay: i32,
    indent: i32,
    data: nt::SignedWord,
}
#[derive(Clone, Default)]
struct Entry {
    text: Vec<u16>,
    image: i32,
    selected: i32,
    indent: i32,
    data: i64,
}
#[derive(Default)]
struct Combo {
    entries: Vec<Entry>,
    combo: u64,
    images: u64,
    extended: u32,
    /// Ursprüngliche Funktion des Eingabefelds. GWLP_USERDATA dort gehört dem Programm.
    old: i64,
}
/// DRAWITEMSTRUCT
#[repr(C)]
struct Draw {
    kind: u32,
    number: u32,
    row: u32,
    action: u32,
    state: u32,
    window: nt::Word,
    dc: nt::Word,
    place: Rect,
    data: nt::Word,
}
/// NMCBEENDEDITW
#[repr(C)]
struct EndEdit {
    header: Header,
    changed: i32,
    selection: i32,
    text: [u16; 260],
    why: i32,
}
static COMBOS: Store<Combo> = Store::new();
fn with<T>(handle: u64, work: impl FnOnce(&mut Combo) -> T) -> Option<T> {
    COMBOS.with(handle, work)
}
unsafe fn edit(combo: u64) -> u64 {
    GetDlgItem(combo, 1001)
}
unsafe fn create(handle: u64) {
    // Den Rahmen hat schon das Feld.
    SetWindowLongPtrW(handle, -16, i64::from(style(handle) & !0x80_0000));
    let all = size(handle);
    // Eigene Zeichnung, aber die Texte bleiben im Auswahlfeld.
    let look = style(handle) & 0x3 | style(handle) & 0x40 | 0x5021_0210;
    let combo = CreateWindowExW(0, wide("ComboBox").as_ptr(), core::ptr::null(), look, 0, 0, all.right, all.bottom, handle,
        number(handle).into(), 0, 0);
    with(handle, |own| own.combo = combo);
    let edit = edit(combo);
    if edit != 0 {
        let old = SetWindowLongPtrW(edit, -4, edit_proc as *const () as i64);
        with(handle, |own| own.old = old);
    }
}
/// Sagt dem Programm, dass die Eingabe im Feld fertig ist. `why`: 1 verlassen, 2 Eingabe, 3 Esc
unsafe fn finish(handle: u64, edit: u64, why: i32) -> bool {
    let combo = with(handle, |own| own.combo).unwrap_or(0);
    let mut entry = EndEdit { header: Header::default(), changed: 1, selection: SendMessageW(combo, 0x147, 0, 0) as i32,
        text: [0; 260], why };
    let text = window_text(edit);
    let count = text.len().min(259);
    entry.text[..count].copy_from_slice(&text[..count]);
    notify(handle, -806, &mut entry) != 0
}
#[bridge::callback]
unsafe extern "system" fn edit_proc(edit: u64, message: u32, first: u64, second: i64) -> i64 {
    let handle = GetParent(GetParent(edit));
    let Some(old) = with(handle, |own| own.old) else { return DefWindowProcW(edit, message, first, second) };
    match (message, first) {
        (0x100, 13 | 27) => {
            finish(handle, edit, if first == 13 { 2 } else { 3 });
            return 0;
        }
        (0x102, 13 | 27) => return 0,
        (7, _) => drop(simple(handle, -804)), // CBEN_BEGINEDIT
        (8, _) => drop(finish(handle, edit, 1)),
        _ => {}
    }
    CallWindowProcW(old, edit, message, first, second)
}
unsafe fn draw(handle: u64, draw: &Draw) {
    let Some((entry, list)) = with(handle, |own| (own.entries.get(draw.row as usize).cloned(), own.images)) else { return };
    let marked = draw.state & 1 != 0 && draw.state & 0x1000 == 0;
    fill(client::sign(draw.dc), &draw.place, color(if marked { crate::accent() } else { theme::SURFACE }));
    let Some(entry) = entry else { return };
    let mut place = draw.place;
    place.left += 6 + entry.indent.clamp(0, 30) * 10;
    if let Some(size) = images::size_of(list) {
        images::draw(client::sign(draw.dc), list, if marked { entry.selected } else { entry.image }, place.left,
            (place.top + place.bottom - size.1) / 2, false);
        place.left += size.0 + 6;
    }
    SetBkMode(client::sign(draw.dc), 1);
    SetTextColor(client::sign(draw.dc), color(if marked { theme::ON_ACCENT } else { theme::INK }));
    DrawTextW(client::sign(draw.dc), entry.text.as_ptr(), entry.text.len() as i32, &mut place, 0x8824);
}
unsafe fn apply(entry: &mut Entry, item: &Item, wide: bool) {
    if item.mask & 1 != 0 {
        entry.text = read_text(client::sign(item.text), wide);
    }
    if item.mask & 2 != 0 {
        entry.image = item.image;
    }
    if item.mask & 4 != 0 {
        entry.selected = item.selected;
    }
    if item.mask & 0x10 != 0 {
        entry.indent = item.indent;
    }
    if item.mask & 0x20 != 0 {
        entry.data = i64::from(item.data);
    }
}
unsafe fn insert(handle: u64, item: *const Item, wide: bool) -> i64 {
    let item = item.read();
    let mut entry = Entry { image: -1, selected: -1, ..Entry::default() };
    apply(&mut entry, &item, wide);
    let text: Vec<u16> = entry.text.iter().copied().chain([0]).collect();
    let Some((combo, at)) = with(handle, |own| {
        let at = usize::try_from(item.row).map_or(own.entries.len(), |at| at.min(own.entries.len()));
        own.entries.insert(at, entry);
        (own.combo, at)
    }) else {
        return -1;
    };
    SendMessageW(combo, 0x14a, at as u64, text.as_ptr() as i64)
}
unsafe fn read(handle: u64, item: *mut Item, wide: bool) -> i64 {
    let item = &mut *item;
    let Some((entry, combo)) = with(handle, |own| (own.entries.get(item.row as usize).cloned(), own.combo)) else { return 0 };
    // -1 meint das Eingabefeld.
    let entry = match entry {
        Some(entry) => entry,
        None if item.row == -1 => Entry { text: window_text(combo), image: -1, selected: -1, ..Entry::default() },
        None => return 0,
    };
    if item.mask & 1 != 0 {
        write_text(&entry.text, client::sign(item.text), item.size.max(0) as usize, wide);
    }
    (item.image, item.selected, item.indent, item.data) = (entry.image, entry.selected, entry.indent, entry.data as nt::SignedWord);
    1
}
#[bridge::callback]
pub unsafe extern "system" fn proc(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    let combo = with(handle, |own| own.combo).unwrap_or(0);
    match message {
        0x81 => {
            COMBOS.add(handle, Combo::default());
            return DefWindowProcW(handle, message, first, second);
        }
        1 => create(handle),
        0x82 => {
            COMBOS.remove(handle);
            return DefWindowProcW(handle, message, first, second);
        }
        5 => {
            // Unser Fenster ist nur so hoch wie das Feld, die Liste behält ihre Höhe.
            let (all, mut field) = (size(handle), Rect::default());
            SetWindowPos(combo, 0, 0, 0, all.right, all.bottom.max(200), 0x16);
            GetWindowRect(combo, &mut field);
            if field.height() > 0 {
                set_height(handle, field.height(), None);
            }
        }
        7 => drop(SetFocus(combo)),
        0x14 => return 1,
        0x2b => {
            draw(handle, &*(second as *const Draw));
            return 1;
        }
        // WM_MEASUREITEM: Die Höhe steht an der fünften Stelle.
        0x2c => {
            let icon = with(handle, |own| images::size_of(own.images)).flatten().map_or(16, |size| size.1);
            (second as *mut u32).add(4).write((icon + 6).max(24) as u32);
            return 1;
        }
        0x111 if second as u64 == combo && combo != 0 => {
            return SendMessageW(GetParent(handle), 0x111, first & 0xffff_0000 | u64::from(number(handle) & 0xffff), handle as i64);
        }
        // Farben für das Feld kommen vom Fenster darüber.
        0x132..=0x138 => return SendMessageW(GetParent(handle), message, first, second),
        // WM_SETTEXT, WM_GETTEXT, WM_GETTEXTLENGTH, Schrift
        0xc | 0xd | 0xe | 0x30 | 0x31 => return SendMessageW(combo, message, first, second),
        0xa => {
            EnableWindow(combo, first as i32);
        }
        0x401 | 0x40b => return insert(handle, second as *const Item, message == 0x40b),
        0x402 => {
            let old = with(handle, |own| core::mem::replace(&mut own.images, second as u64));
            repaint(combo);
            return old.unwrap_or(0) as i64;
        }
        0x403 => return with(handle, |own| own.images as i64).unwrap_or(0),
        0x404 | 0x40d => return read(handle, second as *mut Item, message == 0x40d),
        0x405 | 0x40c => {
            let item = (second as *const Item).read();
            let wide = message == 0x40c;
            if item.row == -1 {
                if item.mask & 1 != 0 {
                    let text: Vec<u16> = read_text(client::sign(item.text), wide).into_iter().chain([0]).collect();
                    SetWindowTextW(combo, text.as_ptr());
                }
                return 1;
            }
            let Some(mut entry) = with(handle, |own| own.entries.get(item.row as usize).cloned()).flatten() else { return 0 };
            apply(&mut entry, &item, wide);
            with(handle, |own| if let Some(place) = own.entries.get_mut(item.row as usize) {
                *place = entry;
            });
            repaint(combo);
            return 1;
        }
        0x406 => return combo as i64,
        0x407 => return edit(combo) as i64,
        0x408 | 0x40e => return with(handle, |own| {
            let mask = if message == 0x408 || first == 0 { !0 } else { first as u32 };
            let new = if message == 0x408 { first as u32 } else { second as u32 };
            replace_bits(&mut own.extended, new, mask).into()
        }).unwrap_or(0),
        0x409 => return with(handle, |own| own.extended.into()).unwrap_or(0),
        // CB_DELETESTRING ist auch CBEM_DELETEITEM.
        0x144 => {
            with(handle, |own| if (first as usize) < own.entries.len() {
                own.entries.remove(first as usize);
            });
            return SendMessageW(combo, message, first, second);
        }
        0x14b => {
            with(handle, |own| own.entries.clear());
            return SendMessageW(combo, message, first, second);
        }
        0x150 => return with(handle, |own| own.entries.get(first as usize).map_or(-1, |entry| entry.data)).unwrap_or(-1),
        0x151 => return with(handle, |own| own.entries.get_mut(first as usize).map_or(-1, |entry| {
            entry.data = second;
            0
        })).unwrap_or(-1),
        0x143 | 0x145 | 0x14a => return -1, // Einträge kommen nur über CBEM_INSERTITEM.
        0x140..=0x164 => return SendMessageW(combo, message, first, second),
        0x2005 | 0x2006 => return 1,
        _ => return DefWindowProcW(handle, message, first, second),
    }
    0
}
