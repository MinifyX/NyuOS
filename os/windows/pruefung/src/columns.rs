// SPDX-License-Identifier: GPL-2.0-or-later
//! Kopfzeile (SysHeader32), allein und über einer Liste
use crate::api::{notice, GetMessageW, DispatchMessageW, HEAD};
use crate::{wide, LoadLibraryA};
use alloc::{vec, vec::Vec};
use client::Mutex;
use core::sync::atomic::{AtomicBool, Ordering::Relaxed};
use grafik::Rect;
use gui::*;

#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn GetClassNameW(window: u64, buffer: *mut u16, size: i32) -> i32;
    fn GetUpdateRect(window: u64, rect: *mut Rect, erase: i32) -> i32;
    fn UpdateWindow(window: u64) -> i32;
}

/// HDITEM
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Item {
    mask: u32,
    width: i32,
    text: nt::Word,
    bitmap: nt::Word,
    size: i32,
    format: i32,
    data: nt::SignedWord,
    image: i32,
    order: i32,
    kind: u32,
    filter: nt::Word,
    state: u32,
}
/// LVCOLUMN
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Column {
    mask: u32,
    format: i32,
    width: i32,
    text: nt::Word,
    size: i32,
    sub: i32,
    image: i32,
    order: i32,
    more: [i32; 3],
}
/// LVITEM
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Entry {
    mask: u32,
    row: i32,
    column: i32,
    state: [u32; 2],
    text: nt::Word,
    size: i32,
    image: i32,
    data: nt::SignedWord,
    more: [u64; 4],
}

/// Meldungen: Absender, Art und Spalte
static SEEN: Mutex<Vec<(u64, i32, i32)>> = Mutex::new(Vec::new());
/// Verbietet jede Änderung.
static REFUSE: AtomicBool = AtomicBool::new(false);

#[bridge::callback]
unsafe extern "system" fn outer(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    if message != 0x4e {
        return DefWindowProcW(handle, message, first, second);
    }
    let (from, code) = notice(second);
    let number = |at: usize| (second as *const i32).add(HEAD / 4 + at).read();
    if (-330..=-300).contains(&code) {
        SEEN.lock().push((from, code, number(0)));
        return (code == -320 && REFUSE.load(Relaxed)).into();
    }
    // LVN_COLUMNCLICK: Die Spalte steht hinter der Zeile.
    if code == -108 {
        SEEN.lock().push((from, code, number(1)));
    }
    0
}
fn seen() -> Vec<(u64, i32, i32)> {
    core::mem::take(&mut SEEN.lock())
}
unsafe fn window(width: i32, height: i32) -> u64 {
    assert!(LoadLibraryA(c"comctl32.dll".as_ptr().cast()) != 0);
    let name = wide("PruefungSpalten");
    RegisterClassExW(&Class { size: size_of::<Class>() as u32, style: 0, proc: outer, class_extra: 0, window_extra: 0, instance: 0, icon: 0,
        cursor: LoadCursorW(0, 32512 as *const u16) as nt::Word, background: 6, menu: core::ptr::null(), name: name.as_ptr(), small_icon: 0 });
    CreateWindowExW(0, name.as_ptr(), wide("Spalten").as_ptr(), 0x00cf_0000, 60, 60, width, height, 0, 0, 0, 0)
}
unsafe fn drag(window: u64, from: i32, to: i32) {
    let place = |x: i32| 10i64 << 16 | i64::from(x as u16);
    SendMessageW(window, 0x201, 1, place(from));
    if from != to {
        SendMessageW(window, 0x200, 1, place((from + to) / 2));
        SendMessageW(window, 0x200, 1, place(to));
    }
    SendMessageW(window, 0x202, 0, place(to));
}
unsafe fn order(header: u64, count: usize) -> Vec<i32> {
    let mut order = vec![-1i32; count];
    assert!(SendMessageW(header, 0x1211, count as u64, order.as_mut_ptr() as i64) == 1);
    order
}
unsafe fn add_column(list: u64, at: u64, title: &str, width: i32, format: i32) {
    let title = wide(title);
    let column = Column { mask: 15, format, width, text: (title.as_ptr() as u64) as nt::Word, sub: at as i32, ..Column::default() };
    assert!(SendMessageW(list, 0x1061, at, &column as *const _ as i64) == at as i64);
}
unsafe fn set_cell(list: u64, row: i32, column: i32, text: &str) {
    let text = wide(text);
    let entry = Entry { mask: 1, row, column, text: (text.as_ptr() as u64) as nt::Word, ..Entry::default() };
    SendMessageW(list, if column == 0 { 0x104d } else { 0x104c }, 0, &entry as *const _ as i64);
}

pub unsafe fn run() {
    let outside = window(500, 300);
    alone(outside);
    over_list(outside);
    held_back(outside);
    DestroyWindow(outside);
}
unsafe fn alone(outside: u64) {
    let header = CreateWindowExW(0, wide("SysHeader32").as_ptr(), core::ptr::null(), 0x5000_0042, 0, 0, 400, 30, outside, 5, 0, 0);
    assert!(header != 0);
    for (at, (title, width)) in [("Name", 100), ("Größe", 60), ("Datum", 80)].into_iter().enumerate() {
        let title = wide(title);
        let item = Item { mask: 11, width, text: (title.as_ptr() as u64) as nt::Word, data: (40 + at as i64) as nt::SignedWord, ..Item::default() };
        assert!(SendMessageW(header, 0x120a, 99, &item as *const _ as i64) == at as i64);
    }
    assert!(SendMessageW(header, 0x1200, 0, 0) == 3);
    let mut buffer = [0u16; 4];
    let mut item = Item { mask: 0x8b, text: (buffer.as_mut_ptr() as u64) as nt::Word, size: 4, ..Item::default() };
    assert!(SendMessageW(header, 0x120b, 1, &raw mut item as i64) == 1 && SendMessageW(header, 0x120b, 3, &raw mut item as i64) == 0);
    assert!((item.width, item.data, item.order) == (60, 41, 1) && buffer == ['G' as u16, 'r' as u16, 'ö' as u16, 0]);
    let mut area = Rect::default();
    assert!(SendMessageW(header, 0x1207, 2, &raw mut area as i64) == 1 && (area.left, area.right) == (160, 240));
    // Spalte, Kante, nichts, daneben
    for (x, y, at, part) in [(50, 5, 0, 2), (101, 5, 0, 4), (300, 5, -1, 1), (50, -3, -1, 0x100), (-3, 5, -1, 0x800)] {
        let mut hit = [x, y, 0, 0];
        SendMessageW(header, 0x1206, 0, hit.as_mut_ptr() as i64);
        assert!(hit[2..] == [part, at], "{x},{y}: {hit:?}");
    }
    seen();
    // Klick, breiter ziehen, umsortieren
    drag(header, 50, 50);
    assert!(seen() == [(header, -322, 0)]);
    drag(header, 100, 130);
    let events = seen();
    assert!(events.first() == Some(&(header, -326, 0)) && events.last() == Some(&(header, -327, 0)) && events.contains(&(header, -321, 0)));
    SendMessageW(header, 0x1207, 0, &raw mut area as i64);
    assert!(area.right == 130);
    drag(header, 50, 260);
    assert!(order(header, 3) == [1, 2, 0] && seen() == [(header, -310, 0), (header, -311, 0)]);
    assert!(SendMessageW(header, 0x120f, 0, 0) == 1);
    // Das Programm darf Änderungen ablehnen.
    REFUSE.store(true, Relaxed);
    let item = Item { mask: 1, width: 10, ..Item::default() };
    assert!(SendMessageW(header, 0x120c, 0, &item as *const _ as i64) == 0);
    REFUSE.store(false, Relaxed);
    SendMessageW(header, 0x1207, 0, &raw mut area as i64);
    assert!(area.width() == 130);
    // Eine kaputte Reihenfolge gilt nicht.
    for wrong in [[0, 0, 1], [0, 1, 3], [-1, 0, 1]] {
        assert!(SendMessageW(header, 0x1212, 3, wrong.as_ptr() as i64) == 0 && order(header, 3) == [1, 2, 0]);
    }
    // HDM_LAYOUT nimmt sich oben seinen Platz.
    let (mut free, mut place) = (Rect { left: 5, top: 7, right: 205, bottom: 107 }, [0i32; 10]);
    let layout = [&raw mut free as nt::Word, place.as_mut_ptr() as nt::Word];
    assert!(SendMessageW(header, 0x1205, 0, layout.as_ptr() as i64) == 1);
    let place = &place[crate::api::WORD / 2..]; // hinter den beiden Fenstern
    assert!(place[..3] == [5, 7, 200] && place[3] > 10 && free.top == 7 + place[3]);
    assert!(SendMessageW(header, 0x1202, 1, 0) == 1 && order(header, 2) == [1, 0] && SendMessageW(header, 0x1202, 2, 0) == 0);
    DestroyWindow(header);
    seen();
}
unsafe fn over_list(outside: u64) {
    let list = CreateWindowExW(0, wide("SysListView32").as_ptr(), core::ptr::null(), 0x5000_0001, 0, 0, 200, 150, outside, 6, 0, 0);
    let header = SendMessageW(list, 0x101f, 0, 0) as u64;
    let mut name = [0u16; 20];
    let length = GetClassNameW(header, name.as_mut_ptr(), 20) as usize;
    assert!(name[..length + 1] == wide("SysHeader32") && GetParent(header) == list);
    for (at, title) in ["A", "B", "C"].into_iter().enumerate() {
        add_column(list, at as u64, title, 100, 0);
    }
    assert!(SendMessageW(header, 0x1200, 0, 0) == 3);
    for (column, text) in ["eins", "zwei", "drei"].into_iter().enumerate() {
        set_cell(list, 0, column as i32, text);
    }
    seen();
    // Was sich oben ändert, gilt auch unten, und umgekehrt.
    let item = Item { mask: 1, width: 70, ..Item::default() };
    SendMessageW(header, 0x120c, 0, &item as *const _ as i64);
    assert!(SendMessageW(list, 0x101d, 0, 0) == 70);
    SendMessageW(list, 0x101e, 1, 50);
    let mut area = Rect::default();
    SendMessageW(header, 0x1207, 1, &raw mut area as i64);
    assert!((area.left, area.right) == (70, 120));
    seen();
    // Ein Klick kommt als HDN_ITEMCLICK der Kopfzeile und als LVN_COLUMNCLICK der Liste an.
    drag(header, 90, 90);
    assert!(seen() == [(header, -322, 1), (list, -108, 1)]);
    // Umsortieren nur mit LVS_EX_HEADERDRAGDROP
    drag(header, 20, 200);
    assert!(order(header, 3) == [0, 1, 2]);
    SendMessageW(list, 0x1036, 0x10, 0x10);
    drag(header, 20, 210);
    let mut below = [-1i32; 3];
    SendMessageW(list, 0x103b, 3, below.as_mut_ptr() as i64);
    assert!(below == [1, 2, 0] && order(header, 3) == below);
    // Zur Seite geschoben steht die Kopfzeile weiter über ihren Spalten.
    let left = |window: u64| {
        let mut area = Rect::default();
        GetWindowRect(window, &mut area);
        area.left
    };
    let before = left(header);
    SendMessageW(list, 0x114, 1, 0);
    assert!(left(header) < before);
    // Ohne LVS_REPORT ist sie weg.
    let shown = || style(header) & 0x1000_0000 != 0;
    assert!(shown());
    SendMessageW(list, 0x108e, 3, 0);
    assert!(!shown());
    SendMessageW(list, 0x108e, 1, 0);
    assert!(shown());
    SetWindowLongPtrW(list, -16, i64::from(style(list) | 0x4000));
    assert!(!shown());
    assert!(SendMessageW(list, 0x101c, 0, 0) == 1 && SendMessageW(header, 0x1200, 0, 0) == 2);
    DestroyWindow(list);
    assert!(IsWindow(header) == 0);
}

/// 7-Zip trägt die Spalten ein, während WM_SETREDRAW das Zeichnen anhält. Mit WS_CLIPCHILDREN zeichnet die Liste ihre Kopfzeile nicht mit.
unsafe fn held_back(outside: u64) {
    ShowWindow(outside, 8);
    let list = CreateWindowExW(0, wide("SysListView32").as_ptr(), core::ptr::null(), 0x5200_0001, 0, 0, 400, 150, outside, 6, 0, 0);
    let header = SendMessageW(list, 0x101f, 0, 0) as u64;
    let waits = || GetUpdateRect(header, core::ptr::null_mut(), 0) != 0;
    add_column(list, 0, "Name", 100, 0);
    UpdateWindow(header);
    assert!(!waits());
    SendMessageW(list, 0xb, 0, 0);
    add_column(list, 1, "Größe", 100, 1);
    SendMessageW(list, 0xb, 1, 0);
    assert!(waits(), "Der neue Titel fehlt");
    DestroyWindow(list);
}

/// Eine Liste zum Ansehen und Ausprobieren
pub unsafe fn show(dragging: bool) {
    let outside = window(660, 320);
    let list = CreateWindowExW(0, wide("SysListView32").as_ptr(), core::ptr::null(), 0x5000_0009, 0, 0, 640, 270, outside, 6, 0, 0);
    SendMessageW(list, 0x1036, 0x11, 0x11);
    // Sortiert nach Name, die Größe rechts
    for (at, (title, width, format)) in [("Name", 240, 0x400), ("Größe", 100, 1), ("Geändert", 160, 0)].into_iter().enumerate() {
        add_column(list, at as u64, title, width, format);
    }
    for (row, cells) in [["brief.txt", "4 KB", "21.12.2026"], ["foto.png", "812 KB", "20.12.2026"], ["musik.flac", "31 MB", "18.12.2026"]]
        .into_iter().enumerate() {
        for (column, text) in cells.into_iter().enumerate() {
            set_cell(list, row as i32, column as i32, text);
        }
    }
    ShowWindow(outside, 5);
    if dragging {
        let header = SendMessageW(list, 0x101f, 0, 0) as u64;
        for (message, x) in [(0x201, 50), (0x200, 200), (0x200, 420)] {
            SendMessageW(header, message, 1, 10 << 16 | x);
        }
    }
    let mut message = [0; 6];
    while IsWindow(outside) != 0 && GetMessageW(&mut message, 0, 0, 0) > 0 {
        DispatchMessageW(&message);
    }
}
