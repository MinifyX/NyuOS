// SPDX-License-Identifier: GPL-2.0-or-later
//! Drucken und Seite einrichten: ein Fenster für alle Programme. Links steht, was sich einstellen lässt, rechts liegt das Blatt.
//!
//! Vorlagen und Rückrufe des Programms (PD_ENABLEPRINTHOOK, PD_ENABLEPRINTTEMPLATE) benutzt es nicht.
use crate::{view::{self, CENTER}, *};
use alloc::{format, string::String, vec::Vec};
use base::{printer::{Mode, DRIVER, NAME, PAPERS, PORT}, text::from_utf16};
use core::ptr::null;
use grafik::{theme::*, Rect};
use gui::{own_color as color, template::*, *};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    // Handle und Zeiger sind bei diesem Speicher dasselbe.
    fn GlobalAlloc(flags: u32, size: usize) -> *mut u8;
    fn GlobalFree(block: *mut u8) -> *mut u8;
    fn GlobalSize(block: *mut u8) -> usize;
}
#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn CreateDCW(driver: *const u16, device: *const u16, port: *const u16, mode: *const u8) -> u64;
}

const SELECTION: u32 = 1;
const RANGES: u32 = 2;
const NO_SELECTION: u32 = 4;
const NO_RANGES: u32 = 8;
const COLLATE: u32 = 0x10;
const TO_FILE: u32 = 0x20;
const RETURN_DC: u32 = 0x100;
const RETURN_IC: u32 = 0x200;
const DEFAULTS: u32 = 0x400;
const CURRENT: u32 = 0x40_0000;
const NO_CURRENT: u32 = 0x80_0000;

/// Welche Seiten? Eine Zeile je Möglichkeit, die das Programm anbietet
#[derive(Clone, Copy, PartialEq)]
enum Pages {
    All,
    Selection,
    Current,
    Ranges,
}
impl Pages {
    fn name(self) -> &'static str {
        match self {
            Pages::All => "Alle",
            Pages::Selection => "Auswahl",
            Pages::Current => "Diese Seite",
            Pages::Ranges => "Bereich",
        }
    }
    fn flag(self) -> u32 {
        match self {
            Pages::All => 0,
            Pages::Selection => SELECTION,
            Pages::Current => CURRENT,
            Pages::Ranges => RANGES,
        }
    }
}
struct Choice {
    mode: Mode,
    /// Leer beim Einrichten einer Seite
    offered: Vec<Pages>,
    pages: Pages,
    ranges: Vec<(u32, u32)>,
    /// So viele Bereiche nimmt das Programm.
    most: usize,
    limits: (u32, u32),
    /// Links, oben, rechts, unten in 1/10 mm
    margins: Option<[i32; 4]>,
    /// Kleiner darf keiner werden.
    least: [i32; 4],
    may_turn: bool,
    may_resize: bool,
    may_move: bool,
}
const PRINTER: i32 = 10;
const PAGES: i32 = 11;
const RANGE: i32 = 12;
const PAPER: i32 = 13;
const WAY: i32 = 14;
const LABELS: i32 = 20;
const MARGIN: i32 = 30;

/// Breite der linken Seite und Maße der Zeilen
const LEFT: i32 = 332;
const EDGE: i32 = 18;
const FIELD: i32 = 32;
const ROW: i32 = 46;
const SHEET: i32 = 10;

/// „1-3, 5“. `None`, wenn es so nichts heißt
fn ranges(text: &str, (low, high): (u32, u32), most: usize) -> Option<Vec<(u32, u32)>> {
    let mut all = Vec::new();
    for part in text.split([',', ';']).map(str::trim).filter(|part| !part.is_empty()) {
        let (from, to) = part.split_once(['-', '–']).unwrap_or((part, part));
        let (from, to): (u32, u32) = (from.trim().parse().ok()?, to.trim().parse().ok()?);
        if from > to || from < low || to > high {
            return None;
        }
        all.push((from, to));
    }
    ((1..=most).contains(&all.len())).then_some(all)
}
fn shown(ranges: &[(u32, u32)]) -> String {
    ranges.iter().map(|&(from, to)| if from == to { format!("{from}") } else { format!("{from}-{to}") }).collect::<Vec<_>>().join(", ")
}
/// 1/10 mm als Zentimeter
fn length(value: i32) -> String {
    let (whole, rest) = (value / 100, value % 100);
    match rest {
        0 => format!("{whole}"),
        _ if rest % 10 == 0 => format!("{whole},{}", rest / 10),
        _ => format!("{whole},{rest:02}"),
    }
}
/// Und zurück. Punkt und Komma gelten beide.
fn measured(text: &str) -> Option<i32> {
    let (whole, rest) = text.trim().split_once([',', '.']).unwrap_or((text.trim(), ""));
    let digits = |text: &str| text.bytes().all(|c| c.is_ascii_digit());
    if whole.len() + rest.len() == 0 || whole.len() > 3 || rest.len() > 2 || !digits(whole) || !digits(rest) {
        return None;
    }
    Some(whole.parse().unwrap_or(0) * 100 + format!("{rest:0<2}").parse::<i32>().ok()?)
}
unsafe fn typed(dialog: u64, number: i32) -> String {
    from_utf16(&item_text(dialog, number)).collect()
}
impl Choice {
    fn new(mode: Mode) -> Self {
        Choice { mode, offered: Vec::new(), pages: Pages::All, ranges: Vec::new(), most: 1, limits: (1, 0xffff), margins: None, least: [0; 4],
            may_turn: true, may_resize: true, may_move: true }
    }
    /// Beschriftung und Kennung je Zeile, von oben
    fn rows(&self) -> Vec<(&'static str, i32)> {
        let mut all = Vec::new();
        if self.margins.is_none() {
            all.push(("&Drucker", PRINTER));
        }
        if self.offered.len() > 1 {
            all.push(("&Seiten", PAGES));
        }
        all.extend([("&Papier", PAPER), ("&Ausrichtung", WAY)]);
        if self.margins.is_some() {
            all.extend([("Rand &links, cm", MARGIN), ("Rand &oben, cm", MARGIN + 1), ("Rand &rechts, cm", MARGIN + 2), ("Rand &unten, cm", MARGIN + 3)]);
        }
        all
    }
    unsafe fn arrange(&self, dialog: u64) {
        let client = size(dialog);
        let put = |number: i32, area: Rect| {
            SetWindowPos(GetDlgItem(dialog, number), 0, area.left, area.top, area.width().max(0), area.height().max(0), 0x14);
        };
        let ranged = self.pages == Pages::Ranges;
        let mut top = EDGE;
        for (at, (_, number)) in self.rows().into_iter().enumerate() {
            let width = if number >= MARGIN { 80 } else { 176 };
            put(LABELS + at as i32, Rect::sized(EDGE, top + 7, LEFT - 2 * EDGE - width - 8, 20));
            put(number, Rect::sized(LEFT - EDGE - width, top, width, FIELD));
            top += ROW;
            if number == PAGES && ranged {
                put(RANGE, Rect::sized(LEFT - EDGE - 176, top - 6, 176, FIELD));
                top += ROW - 6;
            }
        }
        ShowWindow(GetDlgItem(dialog, RANGE), if ranged { 5 } else { 0 });
        let top = client.bottom - EDGE - FIELD;
        put(1, Rect::sized(LEFT - EDGE - 112, top, 112, FIELD));
        put(2, Rect::sized(LEFT - EDGE - 112 - 8 - 104, top, 104, FIELD));
    }
    /// Das Blatt, so groß es in die Fläche rechts passt. Zum Vergleich ist A4 hochkant immer gleich groß.
    unsafe fn draw(&self, dialog: u64) {
        view::paint(dialog, |dc, client| {
            fill(dc, &client, color(FRAME));
            let place = Rect::new(LEFT, 0, client.right - SHEET, client.bottom - SHEET);
            fill(dc, &place, color(CANVAS));
            let (width, height) = self.mode.page();
            let (room, tall) = (place.width() - 56, place.height() - 92);
            let by = (f64::from(room) / f64::from(width.max(1))).min(f64::from(tall) / f64::from(height.max(1))).min(f64::from(tall) / 2970.0);
            let to = |value: i32| (f64::from(value) * by) as i32;
            let sheet = Rect::sized(place.left + (place.width() - to(width)) / 2, 28 + (tall - to(height)) / 2, to(width), to(height));
            float(dc, &sheet, 3, 0xff_ffff, Height::Card);
            // Papier bleibt auch bei Dunkel weiß.
            let edges = self.margins.unwrap_or([200; 4]);
            let inner = Rect::new(sheet.left + to(edges[0]), sheet.top + to(edges[1]), sheet.right - to(edges[2]), sheet.bottom - to(edges[3]));
            if !inner.is_empty() {
                let gray = gui::color(0xe3e3e9);
                let mut top = inner.top;
                let mut line = 0;
                while top + 5 <= inner.bottom {
                    // Zeilen eines gedachten Texts, die letzte jedes Absatzes ist kürzer.
                    let share = [100, 97, 100, 62, 0][line % 5];
                    let right = inner.left + inner.width() * share / 100;
                    pill(dc, &Rect::new(inner.left, top, right, top + 5), gray);
                    (top, line) = (top + 13, line + 1);
                }
            }
            let name = PAPERS.iter().find(|paper| paper.number == self.mode.paper).map_or("Eigene Größe", |paper| paper.name);
            let text = format!("{name}, {} × {} cm", length(width), length(height));
            view::write(dc, view::normal(), &Rect { top: place.bottom - 40, bottom: place.bottom - 14, ..place }, MUTED, &text, CENTER);
            round_off(dc, &place, own(FRAME));
        });
    }
    /// Übernimmt, was eingetippt ist. Sonst die Meldung und welches Feld gemeint ist
    unsafe fn take(&mut self, dialog: u64) -> Result<(), (String, i32)> {
        if self.pages == Pages::Ranges {
            let found = ranges(&typed(dialog, RANGE), self.limits, self.most);
            let (low, high) = self.limits;
            self.ranges = found.ok_or_else(|| (format!("Welche Seiten? Zum Beispiel {}. Möglich ist {low} bis {high}.", if self.most > 1 { "1-3, 5" } else { "1-3" }), RANGE))?;
        }
        if let Some(mut margins) = self.margins {
            for (side, margin) in margins.iter_mut().enumerate() {
                let number = MARGIN + side as i32;
                *margin = measured(&typed(dialog, number)).ok_or_else(|| (String::from("Ein Rand braucht eine Zahl in Zentimetern, zum Beispiel 2,5."), number))?;
                if *margin < self.least[side] {
                    return Err((format!("Dieser Rand muss mindestens {} cm breit sein.", length(self.least[side])), number));
                }
            }
            let (width, height) = self.mode.page();
            if margins[0] + margins[2] >= width || margins[1] + margins[3] >= height {
                return Err((String::from("Bei diesen Rändern bleibt auf dem Blatt kein Platz."), MARGIN));
            }
            self.margins = Some(margins);
        }
        Ok(())
    }
    /// Zeigt das Fenster. 1: übernommen, 0: abgebrochen, sonst ein Fehler
    unsafe fn ask(&mut self, owner: u64) -> i64 {
        let title = if self.margins.is_some() { "Seite einrichten" } else { "Drucken" };
        let place = [0, 0, 60, 15];
        let mut template = Template::new(title, 340, if self.margins.is_some() { 250 } else { 230 });
        for (at, (text, number)) in self.rows().into_iter().enumerate() {
            template = template.add(STATIC, LABELS as u16 + at as u16, VISIBLE, place, text);
            template = if number >= MARGIN { template.add(EDIT, number as u16, TAB | 0x80_0080, place, "") } else { template.add(COMBO, number as u16, TAB | 0x20_0003, [0, 0, 60, 140], "") };
            if number == PAGES {
                template = template.add(EDIT, RANGE as u16, TAB | 0x80_0080, place, "");
            }
        }
        let ok = if self.margins.is_some() { "OK" } else { "Drucken" };
        template.add(BUTTON, 1, TAB | 1, place, ok).add(BUTTON, 2, TAB, place, "Abbrechen").show(owner, proc, self as *mut Choice as i64)
    }
}
#[bridge::callback]
unsafe extern "system" fn proc(dialog: u64, message: u32, first: u64, second: i64) -> i64 {
    let Some(choice) = data::<Choice>(dialog, message, second) else { return 0 };
    let (number, code) = (first as i32 & 0xffff, (first >> 16) as i32 & 0xffff);
    match (message, number, code) {
        (INIT, ..) => {
            let add = |number: i32, text: &str| SendDlgItemMessageW(dialog, number, 0x143, 0, wide(text).as_ptr() as i64);
            let pick = |number: i32, at: usize| SendDlgItemMessageW(dialog, number, 0x14e, at as u64, 0);
            add(PRINTER, NAME);
            pick(PRINTER, 0);
            (*choice).offered.iter().for_each(|pages| _ = add(PAGES, pages.name()));
            let pages = (*choice).pages;
            pick(PAGES, (*choice).offered.iter().position(|&one| one == pages).unwrap_or(0));
            PAPERS.iter().for_each(|paper| _ = add(PAPER, paper.name));
            let known = PAPERS.iter().position(|paper| paper.number == (*choice).mode.paper);
            if known.is_none() {
                add(PAPER, "Eigene Größe");
            }
            pick(PAPER, known.unwrap_or(PAPERS.len()));
            add(WAY, "Hochformat");
            add(WAY, "Querformat");
            pick(WAY, (*choice).mode.wide.into());
            SetDlgItemTextW(dialog, RANGE, wide(&shown(&(*choice).ranges)).as_ptr());
            for (side, margin) in (*choice).margins.into_iter().flatten().enumerate() {
                SetDlgItemTextW(dialog, MARGIN + side as i32, wide(&length(margin)).as_ptr());
                EnableWindow(GetDlgItem(dialog, MARGIN + side as i32), (*choice).may_move.into());
            }
            EnableWindow(GetDlgItem(dialog, PAPER), (*choice).may_resize.into());
            EnableWindow(GetDlgItem(dialog, WAY), (*choice).may_turn.into());
            (*choice).arrange(dialog);
        }
        (COMMAND, 1, _) => match (*choice).take(dialog) {
            Ok(()) => drop(EndDialog(dialog, 1)),
            Err((text, field)) => {
                let mut title = [0u16; 64];
                GetWindowTextW(dialog, title.as_mut_ptr(), 64);
                MessageBoxW(dialog, wide(&text).as_ptr(), title.as_ptr(), 0x30);
                SetFocus(GetDlgItem(dialog, field));
                SendDlgItemMessageW(dialog, field, 0xb1, 0, -1);
            }
        },
        (COMMAND, 2, _) => drop(EndDialog(dialog, 0)),
        (COMMAND, PAGES | PAPER | WAY, 1) => {
            let at = SendDlgItemMessageW(dialog, number, 0x147, 0, 0).max(0) as usize;
            let choice = &mut *choice;
            match number {
                PAGES => choice.pages = choice.offered.get(at).copied().unwrap_or(Pages::All),
                PAPER => if let Some(paper) = PAPERS.get(at) { choice.mode.choose(paper.number) },
                _ => choice.mode.wide = at == 1,
            }
            choice.arrange(dialog);
            if number == PAGES && choice.pages == Pages::Ranges {
                SetFocus(GetDlgItem(dialog, RANGE));
            }
            repaint(dialog);
        }
        // Das Blatt zeigt den Rand schon beim Tippen, EN_CHANGE.
        (COMMAND, MARGIN.., 0x300) if number < MARGIN + 4 => {
            if let (Some(margins), Some(value)) = (&mut (*choice).margins, measured(&typed(dialog, number))) {
                margins[(number - MARGIN) as usize] = value;
                repaint(dialog);
            }
        }
        // WM_PAINT, WM_ERASEBKGND
        (0xf, ..) => (*choice).draw(dialog),
        (0x14, ..) => _ = SetWindowLongPtrW(dialog, 0, 1),
        (0x135 | 0x136 | 0x138, ..) => return view::glass(first),
        _ => return 0,
    }
    1
}

/// Block für `hDevMode` und `hDevNames`. Der alte wird benutzt, wenn er reicht.
unsafe fn give(old: nt::Word, size: usize) -> *mut u8 {
    let block = old as usize as *mut u8;
    if !block.is_null() && GlobalSize(block) >= size {
        return block;
    }
    if !block.is_null() {
        GlobalFree(block);
    }
    GlobalAlloc(0x40, size)
}
/// DEVMODE und DEVNAMES für den gewählten Drucker
unsafe fn describe(mode: &Mode, narrow: bool, [modes, names]: [nt::Word; 2]) -> [nt::Word; 2] {
    let (unit, modes) = (if narrow { 1 } else { 2 }, give(modes, Mode::length(narrow)));
    if !modes.is_null() {
        mode.write(modes, narrow);
    }
    let texts = [DRIVER, NAME, PORT];
    let names = give(names, 8 + texts.iter().map(|text| (text.len() + 1) * unit).sum::<usize>());
    if !names.is_null() {
        // Die Stellen zählen in Zeichen ab dem Anfang, davor stehen vier Zahlen.
        let mut at = 8 / unit;
        for (i, text) in texts.iter().enumerate() {
            names.cast::<u16>().add(i).write_unaligned(at as u16);
            for c in text.bytes().chain([0]) {
                if narrow { names.add(at).write(c) } else { names.cast::<u16>().add(at).write_unaligned(c.into()) }
                at += 1;
            }
        }
        names.cast::<u16>().add(3).write_unaligned(1); // DN_DEFAULTPRN
    }
    [modes, names].map(|block| block as usize as nt::Word)
}
unsafe fn open(mode: &Mode, flags: u32) -> nt::Word {
    if flags & (RETURN_DC | RETURN_IC) == 0 {
        return 0;
    }
    let mut block = [0u32; Mode::length(false).div_ceil(4)];
    mode.write(block.as_mut_ptr().cast(), false);
    CreateDCW(wide(DRIVER).as_ptr(), wide(NAME).as_ptr(), null(), block.as_ptr().cast()) as nt::Word
}
/// Was das Programm anbietet: `flags` wie bei PRINTDLG
fn offered(flags: u32) -> Vec<Pages> {
    let mut all = alloc::vec![Pages::All];
    let more = [(Pages::Selection, flags & NO_SELECTION == 0), (Pages::Current, flags & NO_CURRENT == 0), (Pages::Ranges, flags & NO_RANGES == 0)];
    all.extend(more.into_iter().filter(|one| one.1).map(|one| one.0));
    all
}

// In 32 Bit liegen die Angaben hier ohne Lücken.
/// PRINTDLG
#[repr(C)]
#[cfg_attr(target_arch = "x86", repr(packed))]
#[derive(Clone, Copy)]
pub struct Print {
    size: u32,
    owner: nt::Word,
    blocks: [nt::Word; 2],
    dc: nt::Word,
    flags: u32,
    from: u16,
    to: u16,
    first: u16,
    last: u16,
    copies: u16,
    instance: nt::Word,
    data: nt::Word,
    hooks: [nt::Word; 2],
    templates: [nt::Word; 4],
}
unsafe fn print(request: *mut Print, narrow: bool) -> i32 {
    if request.is_null() {
        return finish(2);
    }
    let mut order = request.read_unaligned();
    if order.size as usize != size_of::<Print>() {
        return finish(1); // CDERR_STRUCTSIZE
    }
    let (flags, blocks) = (order.flags, order.blocks);
    if flags & DEFAULTS != 0 && blocks != [0; 2] {
        return finish(0x1003); // PDERR_RETDEFFAILURE
    }
    let mut mode = Mode::DEFAULT;
    mode.merge(blocks[0] as usize as *const u8, narrow);
    let mut choice = Choice::new(mode);
    if flags & DEFAULTS == 0 {
        // „Diese Seite“ kennt dieser Aufruf nicht. Beim bloßen Einrichten (PD_PRINTSETUP) geht es nur um Papier.
        choice.offered = offered(flags | NO_CURRENT | if flags & 0x40 != 0 { NO_SELECTION | NO_RANGES } else { 0 });
        choice.limits = (order.first.into(), if order.last < order.first { 0xffff } else { order.last.into() });
        choice.pages = choice.offered.iter().copied().find(|pages| pages.flag() & flags != 0).unwrap_or(Pages::All);
        if order.from != 0xffff && order.from != 0 {
            choice.ranges.push((order.from.into(), order.to.max(order.from).into()));
        }
        match choice.ask(client::sign(order.owner)) {
            1 => {}
            0 => return finish(0),
            _ => return finish(6),
        }
    }
    order.blocks = describe(&choice.mode, narrow, blocks);
    order.dc = open(&choice.mode, flags);
    order.flags = flags & !(SELECTION | RANGES | COLLATE | TO_FILE) | choice.pages.flag();
    if let (Pages::Ranges, Some(&(from, to))) = (choice.pages, choice.ranges.first()) {
        (order.from, order.to) = (from as u16, to as u16);
    }
    order.copies = 1;
    request.write_unaligned(order);
    finish(0);
    1
}
#[bridge::export]
pub unsafe extern "system" fn PrintDlgW(request: *mut Print) -> i32 {
    print(request, false)
}
#[bridge::export]
pub unsafe extern "system" fn PrintDlgA(request: *mut Print) -> i32 {
    print(request, true)
}
/// PRINTDLGEX
#[repr(C)]
#[derive(Clone, Copy)]
pub struct PrintMore {
    size: u32,
    owner: nt::Word,
    blocks: [nt::Word; 2],
    dc: nt::Word,
    flags: u32,
    flags2: u32,
    exclusion: u32,
    ranges: u32,
    most: u32,
    list: *mut (u32, u32),
    first: u32,
    last: u32,
    copies: u32,
    instance: nt::Word,
    template: nt::Word,
    callback: nt::Word,
    sheets: u32,
    pages: nt::Word,
    start: u32,
    action: u32,
}
unsafe fn print_more(request: *mut PrintMore, narrow: bool) -> u32 {
    const WRONG: u32 = 0x8007_0057;
    if request.is_null() {
        return WRONG;
    }
    let order = &mut *request;
    let flags = order.flags;
    if order.size as usize != size_of::<PrintMore>() || flags & DEFAULTS != 0 && order.blocks != [0; 2] || flags & NO_RANGES == 0 && order.list.is_null() && order.most > 0 {
        return WRONG;
    }
    let mut mode = Mode::DEFAULT;
    mode.merge(order.blocks[0] as usize as *const u8, narrow);
    let mut choice = Choice::new(mode);
    order.action = 0;
    if flags & DEFAULTS == 0 {
        choice.offered = offered(flags | if order.most == 0 { NO_RANGES } else { 0 });
        choice.limits = (order.first, if order.last < order.first { 0xffff } else { order.last });
        choice.most = order.most.min(1000) as usize;
        choice.pages = choice.offered.iter().copied().find(|pages| pages.flag() & flags != 0).unwrap_or(Pages::All);
        if !order.list.is_null() {
            choice.ranges = (0..order.ranges.min(order.most) as usize).map(|at| order.list.add(at).read_unaligned()).filter(|range| range.0 != 0 && range.0 != u32::MAX).collect();
        }
        match choice.ask(client::sign(order.owner)) {
            1 => order.action = 1, // PD_RESULT_PRINT
            0 => {
                finish(0);
                return 0;
            }
            _ => return 0x8000_4005,
        }
    }
    order.blocks = describe(&choice.mode, narrow, order.blocks);
    order.dc = open(&choice.mode, flags);
    order.flags = flags & !(SELECTION | RANGES | CURRENT | COLLATE | TO_FILE) | choice.pages.flag();
    if choice.pages == Pages::Ranges {
        order.ranges = choice.ranges.len() as u32;
        choice.ranges.iter().enumerate().for_each(|(at, range)| order.list.add(at).write_unaligned(*range));
    }
    order.copies = 1;
    finish(0);
    0
}
#[bridge::export]
pub unsafe extern "system" fn PrintDlgExW(request: *mut PrintMore) -> u32 {
    print_more(request, false)
}
#[bridge::export]
pub unsafe extern "system" fn PrintDlgExA(request: *mut PrintMore) -> u32 {
    print_more(request, true)
}
/// PAGESETUPDLG
#[repr(C)]
pub struct Setup {
    size: u32,
    owner: nt::Word,
    blocks: [nt::Word; 2],
    flags: u32,
    paper: [i32; 2],
    least: [i32; 4],
    margins: [i32; 4],
    instance: nt::Word,
    data: nt::Word,
    hooks: [nt::Word; 2],
    template: nt::Word,
    block: nt::Word,
}
unsafe fn set_up(request: *mut Setup, narrow: bool) -> i32 {
    const LEAST: u32 = 1;
    const MARGINS: u32 = 2;
    const INCHES: u32 = 4;
    const METRIC: u32 = 8;
    if request.is_null() {
        return finish(2);
    }
    let order = &mut *request;
    if order.size as usize != size_of::<Setup>() {
        return finish(1);
    }
    if order.flags & DEFAULTS != 0 && order.blocks != [0; 2] {
        return finish(0x1003);
    }
    // Ohne Wunsch zählt das Land, bei uns also Zentimeter.
    let inches = order.flags & INCHES != 0;
    if !inches {
        order.flags |= METRIC;
    }
    let from = |value: i32| if inches { (i64::from(value) * 254 + 500) as i32 / 1000 } else { value.saturating_add(5) / 10 };
    let to = |value: i32| if inches { (value * 1000 + 127) / 254 } else { value * 10 };
    let mut mode = Mode::DEFAULT;
    mode.merge(order.blocks[0] as usize as *const u8, narrow);
    let mut choice = Choice::new(mode);
    let valid = |value: i32| value.clamp(0, 100_000);
    choice.margins = Some(if order.flags & MARGINS != 0 { order.margins.map(|value| from(valid(value))) } else { [250; 4] });
    if order.flags & LEAST != 0 {
        choice.least = order.least.map(|value| from(valid(value)));
    }
    (choice.may_move, choice.may_turn, choice.may_resize) = (order.flags & 0x10 == 0, order.flags & 0x100 == 0, order.flags & 0x200 == 0);
    if order.flags & DEFAULTS == 0 {
        match choice.ask(client::sign(order.owner)) {
            1 => {}
            0 => return finish(0),
            _ => return finish(6),
        }
    }
    order.blocks = describe(&choice.mode, narrow, order.blocks);
    let (width, height) = choice.mode.page();
    order.paper = [to(width), to(height)];
    if order.flags & DEFAULTS == 0 {
        order.margins = choice.margins.unwrap_or_default().map(to);
    }
    finish(0);
    1
}
#[bridge::export]
pub unsafe extern "system" fn PageSetupDlgW(request: *mut Setup) -> i32 {
    set_up(request, false)
}
#[bridge::export]
pub unsafe extern "system" fn PageSetupDlgA(request: *mut Setup) -> i32 {
    set_up(request, true)
}
