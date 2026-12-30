// SPDX-License-Identifier: GPL-2.0-or-later
//! Dialog mit mehreren Seiten (PropertySheet), mit Reitern oder als Assistent. Mit PSH_MODELESS wartet das Programm
//! nicht darauf und schließt ihn selbst, sobald es keine jetzige Seite mehr gibt.
use crate::{common::*, field};
use alloc::{boxed::Box, vec::Vec};
use client::resource::{Id, Resources};
use grafik::{theme, Rect};
use gui::{template::*, *};
use gui::own_color as color;

/// PROPSHEETPAGEW bis zu den Texten im Kopf eines Assistenten. Ältere Programme hören früher auf.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Page {
    size: u32,
    flags: u32,
    instance: nt::Word,
    template: nt::Word,
    icon: nt::Word,
    title: nt::Word,
    proc: nt::Word,
    parameter: nt::SignedWord,
    callback: nt::Word,
    references: nt::Word,
    heading: nt::Word,
    note: nt::Word,
}
/// PROPSHEETHEADERW bis zur Funktion
#[repr(C)]
pub struct Head {
    size: u32,
    flags: u32,
    owner: nt::Word,
    instance: nt::Word,
    icon: nt::Word,
    title: nt::Word,
    count: u32,
    start: nt::Word,
    pages: nt::Word,
    callback: nt::Word,
}
const INDIRECT: u32 = 1;
const USE_TITLE: u32 = 8;
/// Seite ohne Kopf, und ob seine beiden Texte dastehen
const NO_HEAD: u32 = 0x800;
const HEADING: u32 = 0x1000;
const NOTE: u32 = 0x2000;
/// Arten von Assistenten. Die beiden aus Windows 97 und Vista haben einen Kopf.
const WIZARD: u32 = 0x20 | 0x40_0000 | WITH_HEAD;
const WITH_HEAD: u32 = 0x2000 | 0x4000 | 0x100_0000;
/// „Fertig“ steht immer neben „Weiter“.
const ALWAYS_FINISH: u32 = 0x10;
/// Das Programm wartet nicht.
const MODELESS: u32 = 0x400;
/// Fehler, wenn wir etwas nicht können
const NOT_SUPPORTED: u32 = 50;

struct One {
    page: Page,
    title: Vec<u16>,
    /// Titel und Erklärung im Kopf
    head: [Vec<u16>; 2],
    window: u64,
    changed: bool,
}
struct Sheet {
    pages: Vec<One>,
    now: usize,
    title: Vec<u16>,
    applied: bool,
    /// 0 bei Reitern, sonst die Schalter des Assistenten
    wizard: u32,
    /// Ob das Programm wartet, und das Ergebnis, sobald es feststeht
    modeless: bool,
    result: Option<i64>,
}
impl Sheet {
    fn has_head(&self, page: &One) -> bool {
        self.wizard & WITH_HEAD != 0 && page.page.flags & NO_HEAD == 0 && !page.head[0].is_empty()
    }
}
static SHEETS: Store<Sheet> = Store::new();
fn with<T>(handle: u64, work: impl FnOnce(&mut Sheet) -> T) -> Option<T> {
    SHEETS.with(handle, work)
}
const TABS: i32 = 0x3020;
const APPLY: i32 = 0x3021;
const BACK: i32 = 0x3023;
const NEXT: i32 = 0x3024;
const FINISH: i32 = 0x3025;
/// Maße des Assistenten: Rand, Kopf, Zeile mit den Knöpfen
const EDGE: i32 = 18;
const HEAD: i32 = 68;
const FOOT: i32 = 57;
/// PSHNOTIFY
#[repr(C)]
struct Entry {
    header: Header,
    parameter: nt::SignedWord,
}
unsafe fn tell(sheet: u64, page: u64, code: i32) -> i64 {
    let mut entry = Entry { header: Header::from(sheet, code), parameter: 0 };
    if page == 0 { 0 } else { SendMessageW(page, 0x4e, 0, &raw mut entry as i64) }
}

/// Schließt den Dialog. Wartet niemand auf ihn, bleibt er stehen, bis das Programm ihn wegräumt.
unsafe fn end(sheet: u64, result: i64) {
    let waits = with(sheet, |sheet| {
        sheet.result = sheet.result.or(Some(result));
        !sheet.modeless
    });
    if waits == Some(true) {
        EndDialog(sheet, result);
    }
}

/// Vorlage einer Seite mit den Stilen eines Kindfensters und ihrem Titel
unsafe fn template(page: &Page) -> Option<(Vec<u32>, Vec<u16>)> {
    let mut bytes = if page.flags & INDIRECT != 0 {
        core::slice::from_raw_parts(page.template as *const u8, 0x1000).to_vec()
    } else {
        let all = Resources::of(client::sign(page.instance))?;
        all.bytes(all.find(&Id::Number(5), &Id::from(page.template as *const u16), 0)?).to_vec()
    };
    bytes.resize(0x1_0000, 0);
    let mut words: Vec<u32> = bytes.chunks_exact(4).map(|part| u32::from_le_bytes([part[0], part[1], part[2], part[3]])).collect();
    let extended = words[0] == 0xffff_0001;
    let look = &mut words[if extended { 3 } else { 0 }];
    *look = *look & 0x48 | 0x4000_0400; // WS_CHILD | DS_CONTROL, Schrift bleibt
    words[if extended { 2 } else { 1 }] |= 0x1_0000; // WS_EX_CONTROLPARENT
    // Hinter den Maßen stehen Menü und Klasse, dann der Titel.
    let word = |at: usize| (words[at / 2] >> (at % 2 * 16)) as u16;
    let mut at = if extended { 13 } else { 9 };
    for _ in 0..2 {
        if word(at) == 0xffff {
            at += 2;
            continue;
        }
        while word(at) != 0 {
            at += 1;
        }
        at += 1;
    }
    let title = (at..0x7fff).map(word).take_while(|&unit| unit != 0).collect();
    Some((words, title))
}
unsafe fn create(sheet: u64, at: usize) -> u64 {
    let Some((page, window)) = with(sheet, |sheet| (sheet.pages[at].page, sheet.pages[at].window)) else { return 0 };
    if window != 0 {
        return window;
    }
    let Some((words, _)) = template(&page) else { return 0 };
    // Die Seite bekommt ihre eigene Beschreibung mit. Sie lebt, bis das Blatt zu ist.
    let given = with(sheet, |sheet| &raw const sheet.pages[at].page as i64).unwrap_or(0);
    let window = CreateDialogIndirectParamW(client::sign(page.instance), words.as_ptr().cast(), sheet, client::sign(page.proc), given);
    with(sheet, |sheet| sheet.pages[at].window = window);
    window
}
/// Zeigt eine Seite, wenn die alte sie lässt.
unsafe fn show(sheet: u64, to: usize) -> bool {
    let Some((now, old, count)) = with(sheet, |sheet| (sheet.now, sheet.pages[sheet.now].window, sheet.pages.len())) else { return false };
    if to >= count {
        return false;
    }
    if with(sheet, |sheet| sheet.wizard != 0) == Some(true) {
        return show_step(sheet, now, to);
    }
    let tabs = GetDlgItem(sheet, TABS);
    if to != now && tell(sheet, old, -201) != 0 {
        SendMessageW(tabs, 0x130c, now as u64, 0);
        return false;
    }
    let page = create(sheet, to);
    if page == 0 {
        SendMessageW(tabs, 0x130c, now as u64, 0);
        return false;
    }
    with(sheet, |sheet| sheet.now = to);
    SendMessageW(tabs, 0x130c, to as u64, 0);
    place(sheet, page);
    tell(sheet, page, -200);
    if to != now {
        ShowWindow(old, 0);
    }
    ShowWindow(page, 5);
    true
}
/// Zeigt eine Seite des Assistenten. Will sie nicht, sagt sie, welche stattdessen kommt.
unsafe fn show_step(sheet: u64, now: usize, mut to: usize) -> bool {
    let window = |at: usize| with(sheet, |sheet| sheet.pages.get(at).map_or(0, |one| one.window)).unwrap_or(0);
    let (old, count) = (window(now), with(sheet, |sheet| sheet.pages.len()).unwrap_or(0));
    if to != now && tell(sheet, old, -201) != 0 {
        return false;
    }
    let forward = to >= now;
    // Seiten, die sich gegenseitig vorschicken, beenden das irgendwann.
    for _ in 0..2 * count {
        let page = create(sheet, to);
        if page == 0 {
            return false;
        }
        with(sheet, |sheet| sheet.now = to);
        place(sheet, page);
        let next = match tell(sheet, page, -200) {
            0 => {
                if page != old {
                    ShowWindow(old, 0);
                }
                let title = with(sheet, |sheet| {
                    let own = &sheet.pages[to].title;
                    // Mit Kopf gehört die Titelleiste dem ganzen Assistenten.
                    let whole = own.is_empty() || sheet.wizard & WITH_HEAD != 0 && !sheet.title.is_empty();
                    (if whole { &sheet.title } else { own }).iter().copied().chain([0]).collect::<Vec<_>>()
                }).unwrap_or_default();
                SetWindowTextW(sheet, title.as_ptr());
                ShowWindow(page, 5);
                repaint(sheet);
                return true;
            }
            -1 if forward => Some(to + 1),
            -1 => to.checked_sub(1),
            number => numbered(sheet, number),
        };
        ShowWindow(page, 0);
        match next.filter(|next| *next < count) {
            Some(next) => to = next,
            None => break,
        }
    }
    // Keine wollte, also bleibt die alte.
    with(sheet, |sheet| sheet.now = now);
    ShowWindow(old, 5);
    false
}
/// Seite mit dieser Nummer in den Ressourcen
fn numbered(sheet: u64, number: i64) -> Option<usize> {
    with(sheet, |sheet| sheet.pages.iter().position(|one| one.page.flags & INDIRECT == 0 && one.page.template == (number as u64) as nt::Word)).flatten()
}
unsafe fn step(sheet: u64, forward: bool) {
    let Some((now, page)) = with(sheet, |sheet| (sheet.now, sheet.pages[sheet.now].window)) else { return };
    let to = match tell(sheet, page, if forward { -207 } else { -206 }) {
        0 if forward => Some(now + 1),
        0 => now.checked_sub(1),
        -1 => None,
        number => numbered(sheet, number),
    };
    // Die Seite darf inzwischen selbst weitergeschaltet haben.
    if let Some(to) = to.filter(|_| with(sheet, |sheet| sheet.now) == Some(now)) {
        show(sheet, to);
    }
}
unsafe fn finish(sheet: u64) {
    let page = with(sheet, |sheet| sheet.pages[sheet.now].window).unwrap_or(0);
    if tell(sheet, page, -208) == 0 {
        end(sheet, 1);
    }
}
/// PSM_SETWIZBUTTONS: 1 Zurück, 2 Weiter, 4 Fertig, 8 Fertig, aber noch gesperrt
unsafe fn set_buttons(sheet: u64, on: u32) {
    let always = with(sheet, |sheet| sheet.wizard & ALWAYS_FINISH != 0) == Some(true);
    let last = on & 12 != 0;
    let [back, next, end] = [BACK, NEXT, FINISH].map(|number| GetDlgItem(sheet, number));
    let focus = GetFocus();
    EnableWindow(back, (on & 1 != 0).into());
    EnableWindow(next, (on & 2 != 0).into());
    EnableWindow(end, (on & 4 != 0 || always && on & 8 == 0).into());
    ShowWindow(back, 5);
    ShowWindow(next, if last && !always { 0 } else { 5 });
    ShowWindow(end, if last || always { 5 } else { 0 });
    let main = if last { FINISH } else { NEXT };
    SendMessageW(sheet, 0x401, main as u64, 0); // DM_SETDEFID
    // Der Fokus darf nicht auf einem Knopf bleiben, der weg oder gesperrt ist.
    if [back, next, end].contains(&focus) && (IsWindowEnabled(focus) == 0 || style(focus) & 0x1000_0000 == 0) {
        let main = GetDlgItem(sheet, main);
        SetFocus(if IsWindowEnabled(main) != 0 { main } else { GetDlgItem(sheet, 2) });
    }
}
unsafe fn paint_wizard(sheet: u64) {
    let mut info = Paint::default();
    let dc = BeginPaint(sheet, &mut info);
    let all = size(sheet);
    fill(dc, &all, color(theme::CANVAS));
    fill(dc, &Rect { top: all.bottom - FOOT, bottom: all.bottom - FOOT + 1, ..all }, color(theme::HAIRLINE));
    let head = with(sheet, |sheet| {
        let one = &sheet.pages[sheet.now];
        sheet.has_head(one).then(|| one.head.clone())
    }).flatten();
    if let Some([heading, note]) = head {
        fill(dc, &Rect { bottom: HEAD, ..all }, color(theme::SURFACE));
        fill(dc, &Rect { top: HEAD - 1, bottom: HEAD, ..all }, color(theme::HAIRLINE));
        SetBkMode(dc, 1);
        let font = SendMessageW(sheet, 0x31, 0, 0) as u64;
        let large = field::bold(font, 2);
        let old = SelectObject(dc, large);
        let line = Rect { left: EDGE, right: all.right - EDGE, top: 13, bottom: 34 };
        SetTextColor(dc, color(theme::INK));
        DrawTextW(dc, heading.as_ptr(), heading.len() as i32, &mut { line }, 0x8824);
        SelectObject(dc, font);
        SetTextColor(dc, color(theme::MUTED));
        DrawTextW(dc, note.as_ptr(), note.len() as i32, &mut Rect { top: 35, bottom: 54, ..line }, 0x8824);
        SelectObject(dc, old);
        DeleteObject(large);
    }
    EndPaint(sheet, &info);
}
/// Platz der jetzigen Seite im Assistenten
unsafe fn step_room(sheet: u64) -> Rect {
    let all = size(sheet);
    let (head, whole) = with(sheet, |sheet| {
        let one = &sheet.pages[sheet.now];
        (sheet.has_head(one), one.page.flags & NO_HEAD != 0)
    }).unwrap_or((false, false));
    let edge = if whole { 0 } else { EDGE };
    Rect { left: edge, top: if head { HEAD } else { 0 } + edge, right: all.right - edge, bottom: all.bottom - FOOT - edge }
}
/// Fläche der Seite unter den Reitern
unsafe fn room(sheet: u64) -> Rect {
    let tabs = GetDlgItem(sheet, TABS);
    let (mut area, mut start) = (Rect::default(), grafik::Point::default());
    GetWindowRect(tabs, &mut area);
    (start.x, start.y) = (area.left, area.top);
    ScreenToClient(sheet, &mut start);
    let mut area = Rect::sized(start.x, start.y, area.width(), area.height());
    SendMessageW(tabs, 0x1328, 0, &raw mut area as i64);
    area
}
unsafe fn place(sheet: u64, page: u64) {
    let area = if with(sheet, |sheet| sheet.wizard != 0) == Some(true) { step_room(sheet) } else { room(sheet) };
    SetWindowPos(page, 0, area.left, area.top, area.width(), area.height(), 0);
}
/// Macht das Blatt so groß, dass die größte Seite hineinpasst.
unsafe fn arrange(sheet: u64) {
    let Some(pages) = with(sheet, |sheet| sheet.pages.iter().map(|one| one.page).collect::<Vec<_>>()) else { return };
    let first = with(sheet, |sheet| sheet.pages.iter().map(|one| one.window).find(|&window| window != 0)).flatten().unwrap_or(sheet);
    let mut largest = (200, 100);
    for page in pages {
        let Some((words, _)) = template(&page) else { continue };
        let bytes: Vec<i32> = words[..7].iter().flat_map(|word| [i32::from(*word as i16), (*word as i32) >> 16]).collect();
        let at = if words[0] == 0xffff_0001 { 11 } else { 7 };
        let mut area = Rect { left: 0, top: 0, right: bytes[at], bottom: bytes[at + 1] };
        MapDialogRect(first, &mut area);
        largest = (largest.0.max(area.right), largest.1.max(area.bottom));
    }
    if with(sheet, |sheet| sheet.wizard != 0) == Some(true) {
        return arrange_wizard(sheet, largest);
    }
    let tabs = GetDlgItem(sheet, TABS);
    let mut frame = Rect { left: 0, top: 0, right: largest.0, bottom: largest.1 };
    SendMessageW(tabs, 0x1328, 1, &raw mut frame as i64);
    let (margin, row) = (10, 32);
    // Auf kleinen Bildschirmen fehlt lieber der untere Rand der Seite als die Knöpfe.
    let most = GetSystemMetrics(17) - row - 3 * margin;
    let (width, height) = (frame.width().max(3 * 116), frame.height().min(most.max(200)));
    SetWindowPos(tabs, 0, margin, margin, width, height, 0x14);
    let (y, whole) = (2 * margin + height, (width + 2 * margin, height + row + 3 * margin));
    for (i, number) in [APPLY, 2, 1].into_iter().enumerate() {
        let x = whole.0 - margin - 110 - 118 * i as i32;
        SetWindowPos(GetDlgItem(sheet, number), 0, x, y, 110, row, 0x14);
    }
    grow(sheet, whole);
}
unsafe fn arrange_wizard(sheet: u64, page: (i32, i32)) {
    let (width, height) = ((page.0 + 2 * EDGE).max(420), (page.1 + 2 * EDGE + HEAD + FOOT).min(GetSystemMetrics(17)));
    let (y, mut right) = (height - FOOT + 13, width - EDGE);
    let always = with(sheet, |sheet| sheet.wizard & ALWAYS_FINISH != 0) == Some(true);
    for number in [2, FINISH, NEXT, BACK] {
        SetWindowPos(GetDlgItem(sheet, number), 0, right - 96, y, 96, 32, 0x14);
        right -= match number {
            2 => 96 + 20,
            // Sonst steht „Fertig“ da, wo vorher „Weiter“ war.
            FINISH if !always => 0,
            _ => 96 + 8,
        };
    }
    grow(sheet, (width, height));
}
/// Gibt dem Inhalt diese Größe, die Mitte bleibt.
unsafe fn grow(sheet: u64, whole: (i32, i32)) {
    let (mut outside, inside) = (Rect::default(), size(sheet));
    GetWindowRect(sheet, &mut outside);
    let (all_width, all_height) = (whole.0 + outside.width() - inside.right, whole.1 + outside.height() - inside.bottom);
    let middle = ((outside.left + outside.right) / 2, (outside.top + outside.bottom) / 2);
    SetWindowPos(sheet, 0, (middle.0 - all_width / 2).max(0), (middle.1 - all_height / 2).max(0), all_width, all_height, 0x14);
}
/// Fragt erst die sichtbare Seite, dann übernehmen alle, die es schon gibt.
unsafe fn apply(sheet: u64) -> bool {
    let Some((now, pages)) = with(sheet, |sheet| (sheet.now, sheet.pages.iter().map(|one| one.window).collect::<Vec<_>>())) else { return false };
    if tell(sheet, pages[now], -201) != 0 {
        return false;
    }
    for (at, &page) in pages.iter().enumerate().filter(|page| *page.1 != 0) {
        // 1 und 2 heißen: Hier stimmt noch etwas nicht.
        if matches!(tell(sheet, page, -202), 1 | 2) {
            show(sheet, at);
            return false;
        }
    }
    with(sheet, |sheet| {
        sheet.applied = true;
        sheet.pages.iter_mut().for_each(|one| one.changed = false);
    });
    EnableWindow(GetDlgItem(sheet, APPLY), 0);
    true
}
unsafe fn cancel(sheet: u64) {
    let Some((now, pages)) = with(sheet, |sheet| (sheet.now, sheet.pages.iter().map(|one| one.window).collect::<Vec<_>>())) else { return };
    if tell(sheet, pages[now], -209) != 0 {
        return;
    }
    for page in pages {
        tell(sheet, page, -203);
    }
    let applied = with(sheet, |sheet| sheet.applied).unwrap_or(false);
    end(sheet, applied.into());
}
unsafe fn changed(sheet: u64, page: u64, on: bool) {
    let any = with(sheet, |sheet| {
        sheet.pages.iter_mut().filter(|one| one.window == page).for_each(|one| one.changed = on);
        sheet.pages.iter().any(|one| one.changed)
    });
    EnableWindow(GetDlgItem(sheet, APPLY), any.unwrap_or(false).into());
}
#[bridge::callback]
unsafe extern "system" fn proc(sheet: u64, message: u32, first: u64, second: i64) -> i64 {
    match message {
        0x110 => {
            let given = *Box::from_raw(second as *mut Sheet);
            let start = given.now;
            let titles: Vec<Vec<u16>> = given.pages.iter().map(|one| one.title.iter().copied().chain([0]).collect()).collect();
            SetWindowTextW(sheet, given.title.iter().copied().chain([0]).collect::<Vec<_>>().as_ptr());
            SHEETS.add(sheet, given);
            let all = size(sheet);
            let tabs = CreateWindowExW(0, wide("SysTabControl32").as_ptr(), core::ptr::null(), TAB, 0, 0, all.right, all.bottom - 60, sheet,
                TABS as u64, 0, 0);
            SendMessageW(tabs, 0x30, SendMessageW(sheet, 0x31, 0, 0) as u64, 0);
            for (at, title) in titles.iter().enumerate() {
                // TCITEM mit Text
                let item = [1u64, 0, title.as_ptr() as u64, 0xffff_ffff_0000_0000, 0];
                SendMessageW(tabs, 0x133e, at as u64, item.as_ptr() as i64);
            }
            EnableWindow(GetDlgItem(sheet, APPLY), 0);
            with(sheet, |own| own.now = start);
            if with(sheet, |own| own.wizard != 0) == Some(true) {
                ShowWindow(tabs, 0);
                set_buttons(sheet, if start == 0 { 2 } else { 3 });
            }
            create(sheet, start);
            arrange(sheet);
            if !show(sheet, start) {
                end(sheet, -1);
            }
            return 1;
        }
        0xf if with(sheet, |sheet| sheet.wizard != 0) == Some(true) => {
            paint_wizard(sheet);
            return 1;
        }
        0x4e => {
            let (from, code) = (*(second as *const Header)).about();
            if from == GetDlgItem(sheet, TABS) && code == -551 {
                show(sheet, SendMessageW(from, 0x130b, 0, 0) as usize);
                return 1;
            }
        }
        // Fertig ist fertig, auch wenn das Fenster noch da ist.
        0x10 | 0x111 if with(sheet, |sheet| sheet.result.is_some()) == Some(true) => return 1,
        0x111 => {
            match first as u16 as i32 {
                BACK => step(sheet, false),
                NEXT => step(sheet, true),
                FINISH => finish(sheet),
                1 => {
                    if apply(sheet) {
                        end(sheet, 1);
                    }
                }
                2 => cancel(sheet),
                APPLY => drop(apply(sheet)),
                _ => return 0,
            }
            return 1;
        }
        0x10 => {
            cancel(sheet);
            return 1;
        }
        2 => {
            // Erst die Seiten, dann ihre Beschreibungen. Sie zeigen noch darauf.
            for page in with(sheet, |sheet| sheet.pages.iter().map(|one| one.window).collect::<Vec<_>>()).unwrap_or_default() {
                DestroyWindow(page);
            }
            SHEETS.remove(sheet);
        }
        // PSM_…
        0x465 => answer(sheet, show(sheet, if second != 0 { usize::MAX } else { first as usize }).into()),
        0x468 | 0x46d => changed(sheet, first, message == 0x468),
        0x46b => {
            with(sheet, |sheet| sheet.applied = true);
            SetDlgItemTextW(sheet, 2, wide("Schließen").as_ptr());
        }
        0x46c => {
            for page in with(sheet, |sheet| sheet.pages.iter().map(|one| one.window).collect::<Vec<_>>()).unwrap_or_default() {
                let result = if page == 0 { 0 } else { SendMessageW(page, 0x46c, first, second) };
                if result != 0 {
                    answer(sheet, result);
                    break;
                }
            }
        }
        // PSM_SETWIZBUTTONS, PSM_SETFINISHTEXT in beiden Zeichenarten
        0x470 => set_buttons(sheet, second as u32),
        0x473 | 0x479 => {
            let text: Vec<u16> = read_text(second as u64, message == 0x479).into_iter().chain([0]).collect();
            SetDlgItemTextW(sheet, FINISH, text.as_ptr());
            set_buttons(sheet, 4);
            ShowWindow(GetDlgItem(sheet, BACK), 0);
        }
        0x472 => {
            let done = numbered(sheet, second).is_some_and(|to| show(sheet, to));
            answer(sheet, done.into());
        }
        // PSM_SETHEADERTITLE, PSM_SETHEADERSUBTITLE
        0x47e | 0x480 => {
            let text = read_text(second as u64, true);
            with(sheet, |sheet| sheet.pages.get_mut(first as usize).map(|one| one.head[usize::from(message == 0x480)] = text));
            repaint(sheet);
        }
        0x46e => answer(sheet, apply(sheet).into()),
        0x474 => answer(sheet, GetDlgItem(sheet, TABS) as i64),
        // PSM_ISDIALOGMESSAGE für die Schleife des Programms
        0x475 => answer(sheet, IsDialogMessageW(sheet, second as *const u8).into()),
        // PSM_GETCURRENTPAGEHWND: Keine Seite mehr heißt, das Programm soll das Fenster schließen.
        0x476 => answer(sheet, with(sheet, |sheet| if sheet.result.is_some() { 0 } else { sheet.pages[sheet.now].window }).unwrap_or(0) as i64),
        0x487 => answer(sheet, with(sheet, |sheet| sheet.result).flatten().unwrap_or(0)),
        0x478 => drop(SetWindowTextW(sheet, second as *const u16)),
        // PSM_PRESSBUTTON: 0 Zurück, 1 Weiter, 2 Fertig, 3 OK, 4 Übernehmen, 5 Abbrechen
        0x471 => match first {
            0..=2 => drop(PostMessageW(sheet, 0x111, [BACK, NEXT, FINISH][first as usize] as u64, 0)),
            3 => drop(PostMessageW(sheet, 0x111, 1, 0)),
            4 => drop(PostMessageW(sheet, 0x111, APPLY as u64, 0)),
            5 => drop(PostMessageW(sheet, 0x111, 2, 0)),
            _ => {}
        },
        _ => return 0,
    }
    i64::from(message > 0x400)
}
/// Antwort des Dialogs auf die letzte Nachricht
unsafe fn answer(sheet: u64, result: i64) {
    SetWindowLongPtrW(sheet, 0, result);
}
#[bridge::export]
pub unsafe extern "system" fn CreatePropertySheetPageW(page: *const Page) -> u64 {
    Box::into_raw(Box::new(read_page(page))) as u64
}
/// So viel davon, wie das Programm hat
unsafe fn read_page(page: *const Page) -> Page {
    let mut own = Page::default();
    let size = ((*page).size as usize).min(size_of::<Page>());
    core::ptr::copy_nonoverlapping(page.cast::<u8>(), (&raw mut own).cast(), size);
    own
}
#[bridge::export]
pub unsafe extern "system" fn DestroyPropertySheetPage(page: u64) -> i32 {
    if page != 0 {
        drop(Box::from_raw(page as *mut Page));
    }
    1
}
#[bridge::export]
pub unsafe extern "system" fn PropertySheetW(head: *const Head) -> i64 {
    let head = &*head;
    if head.count == 0 || head.count > 100 {
        client::set_last_error(NOT_SUPPORTED);
        return -1;
    }
    let (mut pages, mut from) = (Vec::new(), head.pages);
    for at in 0..head.count as usize {
        let page = if head.flags & 8 != 0 {
            let page = from as *const Page;
            from += (u64::from((*page).size)) as nt::Word;
            read_page(page)
        } else {
            *Box::from_raw((head.pages as *const nt::Word).add(at).read() as *mut Page)
        };
        let Some((_, own)) = template(&page) else { return -1 };
        let title = if page.flags & USE_TITLE != 0 { text_or_resource(client::sign(page.instance), client::sign(page.title)) } else { own };
        let text = |flag: u32, text: u64| if page.flags & flag != 0 { text_or_resource(client::sign(page.instance), text) } else { Vec::new() };
        let head = [text(HEADING, client::sign(page.heading)), text(NOTE, client::sign(page.note))];
        pages.push(One { page, title, head, window: 0, changed: false });
    }
    // Mit PSH_USEPSTARTPAGE steht dort ein Name statt einer Nummer.
    let now = if head.flags & 0x40 != 0 { 0 } else { (head.start as u32 as usize).min(pages.len() - 1) };
    let mut title = text_or_resource(client::sign(head.instance), client::sign(head.title));
    if head.flags & 1 != 0 {
        title.splice(0..0, "Eigenschaften von ".encode_utf16());
    }
    let wizard = if head.flags & WIZARD != 0 { head.flags & (WIZARD | ALWAYS_FINISH) } else { 0 };
    let sheet = Box::into_raw(Box::new(Sheet { pages, now, title, applied: false, wizard, modeless: head.flags & MODELESS != 0, result: None }));
    let place = [0, 0, 50, 14];
    let template = Template::new("", 250, 200);
    let template = if wizard != 0 {
        template.add(BUTTON, BACK as u16, TAB, place, "Zurück").add(BUTTON, NEXT as u16, TAB | 1, place, "Weiter")
            .add(BUTTON, FINISH as u16, TAB | 1, place, "Fertig").add(BUTTON, 2, TAB, place, "Abbrechen")
    } else {
        template.add(BUTTON, 1, TAB | 1, place, "OK").add(BUTTON, 2, TAB, place, "Abbrechen")
            .add(BUTTON, APPLY as u16, TAB, place, "Übernehmen")
    };
    if head.flags & MODELESS != 0 {
        let window = CreateDialogIndirectParamW(0, template.finish().as_ptr().cast(), client::sign(head.owner), proc as *const () as u64, sheet as i64);
        // Ein Ergebnis hat es jetzt nur, wenn schon die erste Seite nicht ging.
        if window == 0 || with(window, |sheet| sheet.result.is_none()) != Some(true) {
            DestroyWindow(window);
            return -1;
        }
        ShowWindow(window, 5);
        return window as i64;
    }
    let result = template.show(client::sign(head.owner), proc, sheet as i64);
    if result < 0 { -1 } else { result }
}
unsafe fn text_or_resource(module: u64, text: u64) -> Vec<u16> {
    if text > 0xffff {
        return read_text(text, true);
    }
    let mut buffer = alloc::vec![0u16; 256];
    let length = LoadStringW(module, text as u32, buffer.as_mut_ptr(), 256);
    buffer.truncate(length.max(0) as usize);
    buffer
}
