// SPDX-License-Identifier: GPL-2.0-or-later
//! Große Fragefenster (TaskDialog): Überschrift, Text, eigene Knöpfe, Auswahl, Fortschritt, aufklappbare Einzelheiten
use crate::common::*;
use alloc::{boxed::Box, vec::Vec};
use base::text::slice;
use client::kernel32::{GetModuleFileNameW, GetTickCount64};
use core::ptr::null;
use grafik::{theme, Rect};
use gui::{template::Template, *};
use gui::own_color as color;

#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn LoadIconW(module: u64, name: *const u16) -> u64;
    fn DrawIconEx(dc: u64, x: i32, y: i32, icon: u64, width: i32, height: i32, step: u32, brush: u64, flags: u32) -> i32;
}

/// TASKDIALOGCONFIG
#[repr(C, packed)]
#[derive(Clone, Copy)]
pub struct Config {
    size: u32,
    owner: nt::Word,
    instance: nt::Word,
    flags: u32,
    common: u32,
    title: nt::Word,
    icon: nt::Word,
    heading: nt::Word,
    content: nt::Word,
    button_count: u32,
    buttons: *const Choice,
    default: i32,
    radio_count: u32,
    radios: *const Choice,
    default_radio: i32,
    check: nt::Word,
    details: nt::Word,
    close_details: nt::Word,
    open_details: nt::Word,
    footer_icon: nt::Word,
    footer: nt::Word,
    callback: Option<Callback>,
    data: nt::SignedWord,
    width: u32,
}
/// TASKDIALOG_BUTTON
#[repr(C, packed)]
#[derive(Clone, Copy)]
pub struct Choice {
    number: i32,
    text: nt::Word,
}
type Callback = unsafe extern "system" fn(nt::Word, u32, nt::Word, nt::SignedWord, nt::SignedWord) -> u32;

const LINKS: u32 = 1;
const OWN_ICON: u32 = 2;
const OWN_FOOTER_ICON: u32 = 4;
const CANCELABLE: u32 = 8;
const COMMANDS: u32 = 0x30;
const DETAILS_BELOW: u32 = 0x40;
const OPEN: u32 = 0x80;
const CHECKED: u32 = 0x100;
const PROGRESS: u32 = 0x200;
const MARQUEE: u32 = 0x400;
const TIMER: u32 = 0x800;
const NO_RADIO: u32 = 0x4000;
/// Nummer bei `TaskDialog`, Nummer des Knopfs, Text. In dieser Reihenfolge stehen sie auch da.
const COMMON: [(u32, i32, &str); 6] = [(1, 1, "OK"), (2, 6, "&Ja"), (4, 7, "&Nein"), (0x10, 4, "&Wiederholen"),
    (8, 2, "Abbrechen"), (0x20, 8, "&Schließen")];
const CANCEL: i32 = 2;

// Unsere Nummern der Steuerelemente. Die des Programms sind oft größer, als in eine Meldung passt.
const FIRST_BUTTON: u64 = 0x100;
const FIRST_RADIO: u64 = 0x2000;
const CHECK: u64 = 0x50;
const EXPAND: u64 = 0x51;

const SHIELD: *const u16 = 32518 as *const u16;
const SIDE: i32 = 24;
const ICON: i32 = 32;
const BUTTON: i32 = 32;
const PART: u32 = 0x5000_0000; // WS_CHILD | WS_VISIBLE
const TAB: u32 = 0x1_0000;
const E_INVALIDARG: u32 = 0x8007_0057;

struct Item {
    number: i32,
    window: u64,
    text: Vec<u16>,
    /// Breiter Knopf mit Erklärung statt eines gewöhnlichen
    command: bool,
    /// Zeigt das Schildchen für Administratorrechte
    shield: bool,
}
/// Text, bei dem die Höhe von der Breite abhängt
#[derive(Default)]
struct Block {
    window: u64,
    text: Vec<u16>,
    font: u64,
    is_link: bool,
}
struct Page {
    config: Config,
    answer: *mut Answer,
    icon: u64,
    footer_icon: u64,
    /// Überschrift, Text, Einzelheiten, Fußzeile
    blocks: [Block; 4],
    buttons: Vec<Item>,
    radios: Vec<Item>,
    radio: i32,
    default: i32,
    progress: u64,
    check: u64,
    expand: u64,
    open: bool,
    began: u64,
    /// Ab hier ist der Grund grau, und wo die Fußzeile anfängt
    foot: i32,
    footer: i32,
    fonts: [u64; 2],
    brushes: [u64; 2],
}
const HEADING: usize = 0;
const CONTENT: usize = 1;
const DETAILS: usize = 2;
const FOOTER: usize = 3;
#[derive(Default)]
struct Answer {
    button: i32,
    radio: i32,
    checked: i32,
}

/// Nie über einen Aufruf hinweg festhalten, der Nachrichten schickt.
unsafe fn page<'a>(handle: u64) -> Option<&'a mut Page> {
    (GetWindowLongPtrW(handle, -21) as *mut Page).as_mut()
}
unsafe fn call(handle: u64, code: u32, first: u64, second: i64) -> u32 {
    let Some((Some(work), data)) = page(handle).map(|page| (page.config.callback, page.config.data)) else { return 0 };
    work(handle as nt::Word, code, first as nt::Word, second as nt::SignedWord, data)
}
/// Text oder Nummer eines Texts im Programm
unsafe fn text(instance: u64, text: u64) -> Vec<u16> {
    match text {
        0 => Vec::new(),
        number @ 1..=0xffff => {
            let mut buffer = alloc::vec![0u16; 4096];
            let length = LoadStringW(instance, number as u32, buffer.as_mut_ptr(), 4096);
            buffer.truncate(length.max(0) as usize);
            buffer
        }
        _ => slice(text as *const u16).to_vec(),
    }
}
unsafe fn child(parent: u64, class: &str, text: &[u16], style: u32, number: u64) -> u64 {
    let text: Vec<u16> = text.iter().copied().chain([0]).collect();
    CreateWindowExW(0, wide(class).as_ptr(), text.as_ptr(), PART | style, 0, 0, 10, 10, parent, number, 0, 0)
}
unsafe fn font(height: i32, weight: i32) -> u64 {
    let mut bytes = [0u8; 92];
    bytes[..4].copy_from_slice(&(-height).to_le_bytes());
    bytes[16..20].copy_from_slice(&weight.to_le_bytes());
    CreateFontIndirectW(bytes.as_ptr())
}
/// Breite und Höhe eines umbrochenen Texts
unsafe fn wrapped(font: u64, text: &[u16], width: i32) -> (i32, i32) {
    if text.is_empty() {
        return (0, 0);
    }
    let dc = CreateCompatibleDC(0);
    SelectObject(dc, font);
    let mut area = Rect::new(0, 0, width, 0);
    DrawTextW(dc, text.as_ptr(), text.len() as i32, &mut area, 0xc10);
    DeleteDC(dc);
    (area.width(), area.height())
}
impl Block {
    unsafe fn height(&self, width: i32) -> i32 {
        match self.is_link && self.window != 0 {
            true => SendMessageW(self.window, 0x701, width as u64, 0) as i32,
            false => wrapped(self.font, &self.text, width).1,
        }
    }
}
/// Knopftext ohne `&`
fn plain(text: &[u16]) -> Vec<u16> {
    text.iter().copied().filter(|&unit| unit != 0x26).collect()
}
/// Überschrift und Erklärung eines breiten Knopfs
fn halves(text: &[u16]) -> (&[u16], &[u16]) {
    match text.iter().position(|&unit| unit == 10) {
        Some(at) => (&text[..at], &text[at + 1..]),
        None => (text, &[]),
    }
}

/// Liest den Auftrag und legt alle Steuerelemente an.
unsafe fn fill_page(handle: u64, config: Config) {
    let Some(page) = page(handle) else { return };
    let (instance, flags) = (config.instance, config.flags);
    let normal = GetStockObject(17);
    (page.config, page.icon, page.footer_icon) = (config, client::sign(config.icon), client::sign(config.footer_icon));
    page.open = flags & OPEN != 0;
    page.began = GetTickCount64();
    let texts = [config.heading, config.content, config.details, config.footer].map(|part| text(client::sign(instance), client::sign(part)));
    for (i, (block, text)) in page.blocks.iter_mut().zip(texts).enumerate() {
        let is_link = flags & LINKS != 0 && i != HEADING;
        let window = child(handle, if is_link { "SysLink" } else { "Static" }, &text, if is_link { TAB } else { 0x80 }, 0);
        *block = Block { window, text, font: if i == HEADING { page.fonts[0] } else { normal }, is_link };
        SendMessageW(window, 0x30, block.font, 0);
    }
    page.progress = if flags & (PROGRESS | MARQUEE) == 0 { 0 } else { child(handle, "msctls_progress32", &[], if flags & MARQUEE != 0 { 8 } else { 0 }, 0) };
    crate::small::set_ground(page.progress, page.brushes[0]);

    let list = |choices: *const Choice, count: u32| (0..if choices.is_null() { 0 } else { count.min(500) as usize })
        .map(move |i| choices.add(i).read_unaligned()).map(|choice| (choice.number, text(client::sign(instance), client::sign(choice.text))));
    page.radios = list(config.radios, config.radio_count).enumerate().map(|(i, (number, text))| {
        let first = if i == 0 { TAB | 0x2_0000 } else { 0 }; // WS_GROUP
        Item { number, window: child(handle, "Button", &text, 9 | first, FIRST_RADIO + i as u64), text, command: false, shield: false }
    }).collect();
    page.radio = 0;
    if flags & NO_RADIO == 0 {
        let wanted = config.default_radio;
        if let Some(item) = page.radios.iter().find(|item| item.number == wanted).or(page.radios.first()) {
            page.radio = item.number;
            SendMessageW(item.window, 0xf1, 1, 0);
        }
    }

    let own: Vec<(i32, Vec<u16>)> = list(config.buttons, config.button_count).collect();
    let mut common: Vec<(i32, Vec<u16>)> = COMMON.iter().filter(|&&(bit, ..)| config.common & bit != 0)
        .map(|&(_, number, text)| (number, text.encode_utf16().collect())).collect();
    if own.is_empty() && common.is_empty() {
        common.push((1, "OK".encode_utf16().collect()));
    }
    let commands = if flags & COMMANDS != 0 { own.len() } else { 0 };
    let all: Vec<(i32, Vec<u16>)> = own.into_iter().chain(common).collect();
    let wanted = config.default;
    page.default = all.iter().find(|button| button.0 == wanted).unwrap_or(&all[0]).0;
    page.buttons = all.into_iter().enumerate().map(|(i, (number, text))| {
        let command = i < commands;
        let kind = if command { 0xb } else { u32::from(number == page.default) };
        let group = if i == 0 { 0x2_0000 } else { 0 };
        Item { number, window: child(handle, "Button", &text, TAB | group | kind, FIRST_BUTTON + i as u64), text, command, shield: false }
    }).collect();
    let check = text(client::sign(instance), client::sign(config.check));
    page.check = if check.is_empty() { 0 } else { child(handle, "Button", &check, TAB | 0x2_0003, CHECK) };
    if flags & CHECKED != 0 {
        SendMessageW(page.check, 0xf1, 1, 0);
    }
    page.expand = if page.blocks[DETAILS].text.is_empty() { 0 } else { child(handle, "Button", &[], TAB | 0x2_0000, EXPAND) };
    let focus = page.buttons.iter().find(|item| item.number == page.default).map_or(0, |item| item.window);
    KillTimer(handle, 1);
    if flags & TIMER != 0 {
        SetTimer(handle, 1, 200, 0);
    }
    arrange(handle);
    SetFocus(focus);
}
/// Räumt weg, was `fill_page` angelegt hat.
unsafe fn empty_page(handle: u64) {
    loop {
        match GetWindow(handle, 5) {
            0 => return,
            child => DestroyWindow(child),
        };
    }
}

/// Legt alles an seinen Platz und passt die Höhe des Fensters an.
unsafe fn arrange(handle: u64) {
    let Some(page) = page(handle) else { return };
    let label = if page.open { (page.config.close_details, "Weniger anzeigen") } else { (page.config.open_details, "Mehr anzeigen") };
    if page.expand != 0 {
        let mut label = match text(client::sign(page.config.instance), client::sign(label.0)) {
            own if own.is_empty() => label.1.encode_utf16().collect(),
            own => own,
        };
        label.push(0);
        SetWindowTextW(page.expand, label.as_ptr());
    }
    let normal = GetStockObject(17);
    let wide = |window: u64| if window == 0 { 0 } else { measure(normal, &plain(&window_text(window)))[0] };
    let breadth = |item: &Item| wide(item.window).max(56) + 32 + if item.shield { 20 } else { 0 };
    let row: i32 = page.buttons.iter().filter(|item| !item.command).map(|item| breadth(item) + 8).sum();
    let (check, expand) = (wide(page.check), wide(page.expand));
    let aside = (if check > 0 { check + 40 } else { 0 }).max(if expand > 0 { expand + 40 } else { 0 });
    let start = SIDE + if page.icon != 0 { ICON + 16 } else { 0 };
    // So breit wie nötig, aber gut lesbar. Sehr viel Text bekommt mehr Platz.
    let (mut most, longest) = (440, page.blocks[CONTENT].text.len() + page.blocks[DETAILS].text.len());
    if longest > 1500 || page.buttons.iter().any(|item| item.command) {
        most = 560;
    }
    let texts = page.blocks[..3].iter().map(|block| wrapped(block.font, &block.text, most).0).max().unwrap_or(0);
    let mut width = (start + texts + SIDE).max(row + 2 * SIDE).max(aside + 2 * SIDE).clamp(360, 760);
    if page.config.width > 0 {
        width = (page.config.width as i32).saturating_mul(2).clamp(width, 900); // Dialogeinheiten
    }
    if page.buttons.iter().any(|item| item.command) || page.progress != 0 {
        width = width.max(460);
    }
    let inner = width - start - SIDE;
    let place = |window: u64, area: Rect| {
        SetWindowPos(window, 0, area.left, area.top, area.width(), area.height(), 0x14);
    };
    let show = |window: u64, on: bool| {
        ShowWindow(window, if on { 8 } else { 0 });
    };
    let mut y = SIDE;
    let below = page.config.flags & DETAILS_BELOW != 0;
    for i in [HEADING, CONTENT, DETAILS] {
        let block = &page.blocks[i];
        let there = !block.text.is_empty() && (i != DETAILS || page.open && !below);
        show(block.window, there);
        if there {
            let height = block.height(inner);
            // Ein Punkt mehr in der Breite, sonst bräche der Text beim Zeichnen anders um.
            place(block.window, Rect::sized(start, y, inner + 1, height));
            y += height + if i == HEADING { 10 } else { 14 };
        }
    }
    if page.icon != 0 {
        y = y.max(SIDE + ICON + 10);
    }
    if page.progress != 0 {
        place(page.progress, Rect::sized(start, y + 2, inner, 8));
        y += 24;
    }
    for item in &page.radios {
        place(item.window, Rect::sized(start, y, inner, 26));
        y += 28;
    }
    if !page.radios.is_empty() {
        y += 8;
    }
    for item in page.buttons.iter().filter(|item| item.command) {
        let height = command_height(page.fonts[1], &item.text, inner);
        place(item.window, Rect::sized(start, y, inner, height));
        y += height + 6;
    }
    page.foot = y + 8;
    y = page.foot + 14;
    // Kästchen und Aufklappen links, die Knöpfe rechts daneben oder darunter
    let mut left = y;
    for (window, wide) in [(page.expand, expand + 32), (page.check, check + 40)] {
        if window != 0 {
            place(window, Rect::sized(SIDE, left, wide, if window == page.check { 24 } else { BUTTON }));
            left += if window == page.check { 28 } else { BUTTON + 6 };
        }
    }
    let beside = aside + row + 2 * SIDE + 16 <= width;
    if row > 0 {
        let top = if beside { y } else { left.max(y) + if left > y { 6 } else { 0 } };
        let mut x = width - SIDE - row + 8;
        for item in page.buttons.iter().filter(|item| !item.command) {
            let wide = breadth(item);
            place(item.window, Rect::sized(x, top, wide, BUTTON));
            x += wide + 8;
        }
        left = left.max(top + BUTTON);
    }
    y = left + 14;
    if row == 0 && page.expand == 0 && page.check == 0 {
        y = page.foot;
    }
    page.footer = 0;
    for i in [FOOTER, DETAILS] {
        let block = &page.blocks[i];
        let there = !block.text.is_empty() && (i == FOOTER || page.open && below);
        if there {
            page.footer = if i == FOOTER { y } else { page.footer };
            let start = SIDE + if i == FOOTER && page.footer_icon != 0 { 26 } else { 0 };
            let height = block.height(width - start - SIDE).max(18);
            place(block.window, Rect::sized(start, y + 12, width - start - SIDE + 1, height));
            y += height + 24;
        }
        if i == FOOTER || below {
            show(block.window, there);
        }
    }
    let (mut outside, inside) = (Rect::default(), size(handle));
    GetWindowRect(handle, &mut outside);
    let (new_width, height) = (width + outside.width() - inside.right, y + outside.height() - inside.bottom);
    SetWindowPos(handle, 0, outside.left, outside.top, new_width, height, 0x14);
    repaint(handle);
}
/// Mitten über dem Besitzer oder dem Bildschirm
unsafe fn center(handle: u64, owner: u64) {
    let (mut own, mut around) = (Rect::default(), Rect::new(0, 0, GetSystemMetrics(0), GetSystemMetrics(1)));
    GetWindowRect(handle, &mut own);
    if owner != 0 {
        GetWindowRect(owner, &mut around);
    }
    let x = around.left + (around.width() - own.width()) / 2;
    let y = around.top + (around.height() - own.height()) / 2;
    SetWindowPos(handle, 0, x.max(0), y.max(0), 0, 0, 0x15);
}

/// Symbol: eines der vier eingebauten oder ein eigenes des Programms
unsafe fn icon_into(dc: u64, instance: u64, icon: u64, own: bool, area: Rect) {
    if own {
        DrawIconEx(dc, area.left, area.top, icon, area.width(), area.height(), 0, 0, 3);
        return;
    }
    let (sign, back) = match icon {
        0xfffe => ("×", theme::DANGER),
        0xffff => ("!", crate::accent()),
        0xfffd => ("i", crate::accent()),
        0xfffc => {
            DrawIconEx(dc, area.left, area.top, LoadIconW(0, SHIELD), area.width(), area.height(), 0, 0, 3);
            return;
        }
        _ => {
            let loaded = LoadImageW(instance, icon as *const u16, 1, area.width(), area.height(), 0);
            if loaded != 0 {
                DrawIconEx(dc, area.left, area.top, loaded, area.width(), area.height(), 0, 0, 3);
            }
            return;
        }
    };
    round(dc, &area, area.width() / 2, color(back), color(back));
    let level = SaveDC(dc);
    let font = font(area.width() * 9 / 16, 700);
    SelectObject(dc, font);
    SetBkMode(dc, 1);
    SetTextColor(dc, color(theme::ON_ACCENT));
    DrawTextW(dc, wide(sign).as_ptr(), 1, &mut { area }, 0x25);
    RestoreDC(dc, level);
    DeleteObject(font);
}
unsafe fn paint(handle: u64) {
    let mut info = Paint::default();
    let dc = BeginPaint(handle, &mut info);
    if let Some(page) = page(handle) {
        let area = size(handle);
        fill(dc, &Rect { bottom: page.foot, ..area }, color(theme::SURFACE));
        fill(dc, &Rect { top: page.foot, ..area }, color(theme::CANVAS));
        fill(dc, &Rect { top: page.foot, bottom: page.foot + 1, ..area }, color(theme::HAIRLINE));
        let (instance, flags) = (page.config.instance, page.config.flags);
        if page.icon != 0 {
            icon_into(dc, client::sign(instance), page.icon, flags & OWN_ICON != 0, Rect::sized(SIDE, SIDE, ICON, ICON));
        }
        if page.footer > 0 {
            fill(dc, &Rect { top: page.footer, bottom: page.footer + 1, ..area }, color(theme::HAIRLINE));
            if page.footer_icon != 0 {
                icon_into(dc, client::sign(instance), page.footer_icon, flags & OWN_FOOTER_ICON != 0, Rect::sized(SIDE, page.footer + 13, 16, 16));
            }
        }
    }
    EndPaint(handle, &info);
}

/// Links steht ein Pfeil, darum die 44 Punkte.
unsafe fn command_height(font: u64, text: &[u16], width: i32) -> i32 {
    let (title, note) = halves(text);
    let inner = width - 44 - 12;
    let note = wrapped(GetStockObject(17), note, inner).1;
    wrapped(font, title, inner).1 + note + if note > 0 { 3 } else { 0 } + 20
}
/// DRAWITEMSTRUCT
#[repr(C)]
struct Draw {
    kind: u32,
    control: u32,
    item: u32,
    action: u32,
    state: u32,
    window: nt::Word,
    dc: nt::Word,
    area: Rect,
}
unsafe fn command_into(font: u64, text: &[u16], is_default: bool, shield: bool, draw: &Draw) {
    let (dc, area) = (draw.dc, draw.area);
    let (pressed, disabled, focus) = (draw.state & 1 != 0, draw.state & 4 != 0, draw.state & 0x10 != 0);
    let border = if focus || is_default { theme::CONTROL } else { theme::BORDER };
    round(client::sign(dc), &area, theme::CONTROL_RADIUS, color(if pressed { theme::HAIRLINE } else { theme::SURFACE }), color(border));
    let level = SaveDC(client::sign(dc));
    SetBkMode(client::sign(dc), 1);
    let ink = |rgb| color(if disabled { theme::FAINT } else { rgb });
    let (title, note) = halves(text);
    let mut place = Rect::new(area.left + 44, area.top + 10, area.right - 12, area.bottom);
    SelectObject(client::sign(dc), font);
    let high = wrapped(font, title, place.width()).1;
    // Der Pfeil liegt auf der Höhe der ersten Zeile.
    let pen = CreatePen(0, 2, ink(crate::accent()));
    let (x, middle) = (area.left + 16, area.top + 10 + measure(font, &[0x58])[1] / 2);
    SelectObject(client::sign(dc), pen);
    if shield {
        DrawIconEx(client::sign(dc), x - 1, middle - 8, LoadIconW(0, SHIELD), 16, 16, 0, 0, 3);
    }
    for (from, to) in [((0, 0), (14, 0)), ((9, -5), (14, 0)), ((9, 5), (14, 0))].into_iter().filter(|_| !shield) {
        MoveToEx(client::sign(dc), x + from.0, middle + from.1, core::ptr::null_mut());
        LineTo(client::sign(dc), x + to.0, middle + to.1);
    }
    SetTextColor(client::sign(dc), ink(theme::INK));
    DrawTextW(client::sign(dc), title.as_ptr(), title.len() as i32, &mut { place }, 0x10);
    place.top += high + 3;
    SelectObject(client::sign(dc), GetStockObject(17));
    SetTextColor(client::sign(dc), ink(theme::MUTED));
    DrawTextW(client::sign(dc), note.as_ptr(), note.len() as i32, &mut place, 0x810);
    RestoreDC(client::sign(dc), level);
    DeleteObject(pen);
}

/// Fragt das Programm. Nur wenn es nichts dagegen hat, schließt sich das Fenster.
unsafe fn click(handle: u64, number: i32) {
    if call(handle, 2, number as u64, 0) != 0 {
        return;
    }
    let Some(page) = page(handle) else { return };
    let checked = page.check != 0 && SendMessageW(page.check, 0xf0, 0, 0) == 1;
    *page.answer = Answer { button: number, radio: page.radio, checked: checked.into() };
    EndDialog(handle, 1);
}
fn may_cancel(config: &Config) -> bool {
    config.flags & CANCELABLE != 0 || config.common & 8 != 0
}
unsafe fn command(handle: u64, number: u64) {
    let Some(page) = page(handle) else { return };
    let focus = GetFocus();
    match number {
        // Eingabetaste ohne gewöhnlichen Knopf: der gewählte breite, sonst der vorgesehene
        1 => {
            let item = page.buttons.iter().find(|item| item.window == focus);
            let number = item.map_or(page.default, |item| item.number);
            if page.buttons.iter().any(|item| item.number == number && IsWindowEnabled(item.window) != 0) {
                click(handle, number);
            }
        }
        2 if may_cancel(&page.config) => click(handle, CANCEL),
        CHECK => {
            let on = SendMessageW(page.check, 0xf0, 0, 0);
            call(handle, 8, on as u64, 0);
        }
        EXPAND => {
            page.open = !page.open;
            let open = page.open;
            arrange(handle);
            call(handle, 10, open.into(), 0);
        }
        FIRST_RADIO.. => {
            if let Some(item) = page.radios.get((number - FIRST_RADIO) as usize) {
                page.radio = item.number;
                let number = item.number;
                call(handle, 6, number as u64, 0);
            }
        }
        FIRST_BUTTON.. => {
            if let Some(item) = page.buttons.get((number - FIRST_BUTTON) as usize) {
                let number = item.number;
                click(handle, number);
            }
        }
        _ => {}
    }
}
unsafe fn set_text(handle: u64, which: usize, new: u64, grow: bool) {
    let Some(page) = page(handle) else { return };
    let Some(block) = page.blocks.get_mut(which) else { return };
    block.text = text(client::sign(page.config.instance), new);
    let (window, text): (_, Vec<u16>) = (block.window, block.text.iter().copied().chain([0]).collect());
    SetWindowTextW(window, text.as_ptr());
    if grow {
        arrange(handle);
    }
}
/// Nachrichten, mit denen das Programm das offene Fenster ändert (TDM_…)
unsafe fn change(handle: u64, message: u32, first: u64, second: i64) -> Option<i64> {
    let page = page(handle)?;
    let find = |items: &[Item]| items.iter().find(|item| item.number == first as i32).map(|item| item.window);
    let (button, radio) = (find(&page.buttons), find(&page.radios));
    let progress = page.progress;
    match message - 0x400 {
        101 => {
            let new = (second as *const Config).read_unaligned();
            if new.size as usize != size_of::<Config>() {
                return Some(E_INVALIDARG.into());
            }
            empty_page(handle);
            fill_page(handle, new);
            call(handle, 1, 0, 0);
        }
        102 => click(handle, first as i32),
        103 => {
            SetWindowLongPtrW(progress, -16, (style(progress) & !8 | if first != 0 { 8 } else { 0 }).into());
            repaint(progress);
        }
        104 => return Some(SendMessageW(progress, 0x410, first, 0)),
        105 => return Some(SendMessageW(progress, 0x401, 0, second)),
        106 => return Some(SendMessageW(progress, 0x402, first, 0)),
        107 => return Some(SendMessageW(progress, 0x40a, first, second)),
        // In der Doku ist die Reihenfolge Text, Einzelheiten, Fußzeile, Überschrift.
        108 | 114 => set_text(handle, *[CONTENT, DETAILS, FOOTER, HEADING].get(first as usize)?, second as u64, message == 0x400 + 108),
        110 => {
            SendMessageW(radio?, 0xf5, 0, 0);
        }
        111 | 112 => {
            EnableWindow(if message == 0x400 + 111 { button } else { radio }?, second as i32);
        }
        113 => {
            SendMessageW(page.check, 0xf1, u64::from(first != 0), 0);
            if second != 0 {
                SetFocus(page.check);
            }
            call(handle, 8, u64::from(first != 0), 0);
        }
        115 => {
            let item = page.buttons.iter_mut().find(|item| item.number == first as i32)?;
            item.shield = second != 0;
            let window = item.window;
            // Ein breiter Knopf zeichnet es selbst.
            SendMessageW(window, 0x160c, 0, second);
            arrange(handle);
            repaint(window);
        }
        116 => {
            if first == 0 { page.icon = second as u64 } else { page.footer_icon = second as u64 }
            arrange(handle);
        }
        _ => return None,
    }
    Some(0)
}

#[bridge::callback]
unsafe extern "system" fn proc(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    match message {
        0x110 => {
            let (config, answer) = (second as *const (Config, *mut Answer)).read();
            let fonts = [font(19, 600), font(15, 600)];
            let brushes = [theme::SURFACE, theme::CANVAS].map(|rgb| CreateSolidBrush(color(rgb)));
            let page = Page { config, answer, icon: 0, footer_icon: 0, blocks: Default::default(), buttons: Vec::new(),
                radios: Vec::new(), radio: 0, default: 0, progress: 0, check: 0, expand: 0, open: false, began: 0, foot: 0,
                footer: 0, fonts, brushes };
            SetWindowLongPtrW(handle, -21, Box::into_raw(Box::new(page)) as i64);
            SetWindowLongPtrW(handle, -16, (style(handle) | 0x0200_0000).into()); // WS_CLIPCHILDREN
            fill_page(handle, config);
            center(handle, client::sign(config.owner));
            call(handle, 7, 0, 0);
            call(handle, 0, 0, 0);
            return 0;
        }
        0x2 => {
            call(handle, 5, 0, 0);
            let page = SetWindowLongPtrW(handle, -21, 0) as *mut Page;
            if !page.is_null() {
                let page = Box::from_raw(page);
                page.fonts.iter().chain(&page.brushes).for_each(|&object| {
                    DeleteObject(object);
                });
            }
        }
        0xf => paint(handle),
        0x14 => {
            SetWindowLongPtrW(handle, 0, 1);
        }
        // Farben für Texte und Knöpfe, je nachdem, auf welchem Grund sie liegen
        0x135 | 0x138 => {
            let Some(page) = page(handle) else { return 0 };
            let (mut area, mut corner) = (Rect::default(), grafik::Point::default());
            GetWindowRect(second as u64, &mut area);
            ScreenToClient(handle, &mut corner);
            let low = area.top + corner.y >= page.foot;
            SetTextColor(first, color(if low && message == 0x138 && second as u64 != page.check { theme::MUTED } else { theme::INK }));
            SetBkMode(first, 1);
            return page.brushes[usize::from(low)] as i64;
        }
        0x2b => {
            let draw = &*(second as *const Draw);
            let Some(page) = page(handle) else { return 0 };
            let Some(item) = page.buttons.iter().find(|item| item.window == client::sign(draw.window)) else { return 0 };
            fill(client::sign(draw.dc), &draw.area, color(theme::SURFACE));
            command_into(page.fonts[1], &item.text, item.number == page.default, item.shield, draw);
        }
        0x111 if first >> 16 & 0xffff == 0 => command(handle, first & 0xffff),
        0x10 => command(handle, 2),
        0x4e => {
            let (from, code) = (*(second as *const Header)).about();
            let is_ours = page(handle).is_some_and(|page| page.blocks.iter().any(|block| block.is_link && block.window == from));
            if is_ours && matches!(code, -2 | -4) {
                // NMLINK: Kopf, vier Werte, 48 Zeichen Name, dann die Adresse
                call(handle, 3, 0, second + size_of::<Header>() as i64 + 16 + 96);
            }
        }
        0x113 => {
            let Some(began) = page(handle).map(|page| page.began) else { return 0 };
            if call(handle, 4, GetTickCount64() - began, 0) == 1 {
                if let Some(page) = page(handle) {
                    page.began = GetTickCount64();
                }
            }
        }
        0x465..=0x474 => match change(handle, message, first, second) {
            Some(result) => {
                SetWindowLongPtrW(handle, 0, result);
            }
            None => return 0,
        },
        _ => return 0,
    }
    1
}

#[bridge::export]
pub unsafe extern "system" fn TaskDialogIndirect(config: *const Config, button: *mut i32, radio: *mut i32, checked: *mut i32) -> u32 {
    if config.is_null() || (*config).size as usize != size_of::<Config>() {
        return E_INVALIDARG;
    }
    let config = config.read_unaligned();
    let mut title = text(client::sign(config.instance), client::sign(config.title));
    if title.is_empty() {
        // Ohne Titel steht dort der Name des Programms.
        let mut path = [0; 260];
        let length = GetModuleFileNameW(0, path.as_mut_ptr(), 260) as usize;
        title = path[..length.min(260)].rsplit(|&unit| unit == 0x5c).next().unwrap_or(&[]).to_vec();
    }
    let mut answer = Answer::default();
    let order = (config, &raw mut answer);
    let title = alloc::string::String::from_utf16_lossy(&title);
    let shown = Template::new(&title, 200, 100).closable(may_cancel(&config)).show(client::sign(config.owner), proc, &raw const order as i64);
    if shown != 1 {
        return 0x8000_4005; // E_FAIL
    }
    for (target, value) in [(button, answer.button), (radio, answer.radio), (checked, answer.checked)] {
        if !target.is_null() {
            target.write(value);
        }
    }
    0
}
#[bridge::export]
pub unsafe extern "system" fn TaskDialog(owner: u64, instance: u64, title: u64, heading: u64, content: u64, common: u32, icon: u64,
    button: *mut i32) -> u32 {
    let config = Config { size: size_of::<Config>() as u32, owner: owner as nt::Word, instance: instance as nt::Word, flags: 0, common, title: title as nt::Word, icon: icon as nt::Word, heading: heading as nt::Word, content: content as nt::Word,
        button_count: 0, buttons: null(), default: 0, radio_count: 0, radios: null(), default_radio: 0, check: 0, details: 0,
        close_details: 0, open_details: 0, footer_icon: 0, footer: 0, callback: None, data: 0, width: 0 };
    TaskDialogIndirect(&config, button, core::ptr::null_mut(), core::ptr::null_mut())
}
