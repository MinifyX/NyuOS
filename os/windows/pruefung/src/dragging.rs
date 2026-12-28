// SPDX-License-Identifier: GPL-2.0-or-later
//! Ziehen aus Baum und Liste, mit der Karte unter der Maus
use crate::api::{notice, word_at, GetMessageW, DispatchMessageW, HEAD};
use crate::{wide, LoadLibraryA};
use alloc::{format, vec::Vec};
use client::Mutex;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use grafik::{Point, Rect};
use gui::*;

#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn WindowFromPoint(place: Point) -> u64;
    fn EnumThreadWindows(thread: u32, work: unsafe extern "system" fn(nt::Word, nt::SignedWord) -> i32, more: i64) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetCurrentThreadId() -> u32;
}
#[bridge::import]
#[link(name = "comctl32", kind = "raw-dylib")]
extern "system" {
    fn ImageList_Create(width: i32, height: i32, flags: u32, count: i32, grow: i32) -> u64;
    fn ImageList_Destroy(list: u64) -> i32;
    fn ImageList_Add(list: u64, bitmap: u64, mask: u64) -> i32;
    fn ImageList_GetImageCount(list: u64) -> i32;
    fn ImageList_GetIconSize(list: u64, width: *mut i32, height: *mut i32) -> i32;
    fn ImageList_BeginDrag(list: u64, index: i32, x: i32, y: i32) -> i32;
    fn ImageList_DragEnter(window: u64, x: i32, y: i32) -> i32;
    fn ImageList_DragMove(x: i32, y: i32) -> i32;
    fn ImageList_DragLeave(window: u64) -> i32;
    fn ImageList_DragShowNolock(show: i32) -> i32;
    fn ImageList_EndDrag();
}

/// TVINSERTSTRUCT
#[repr(C)]
#[derive(Default)]
struct Node {
    parent: nt::Word,
    after: nt::SignedWord,
    mask: u32,
    handle: nt::Word,
    state: [u32; 2],
    text: nt::Word,
    size: i32,
    images: [i32; 2],
    children: i32,
    data: nt::SignedWord,
}
/// LVITEM
#[repr(C)]
#[derive(Default)]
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

/// Meldungen vom Ziehen: Absender, Art, Eintrag oder Zeile, Stelle
static SEEN: Mutex<Vec<(u64, i32, u64, (i32, i32))>> = Mutex::new(Vec::new());
/// Zieht wirklich, statt es nur zu merken.
static LIVE: AtomicBool = AtomicBool::new(false);
/// Lässt die Karte nach dem Loslassen stehen, zum Ansehen.
static HOLD: AtomicBool = AtomicBool::new(false);
static FROM: AtomicU64 = AtomicU64::new(0);

#[bridge::callback]
unsafe extern "system" fn outer(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    let from = FROM.load(Relaxed);
    match message {
        0x4e => {
            let (sender, code) = notice(second);
            let at = |bytes: usize| (second as *const u8).add(bytes);
            let event = match code {
                // NMTREEVIEW: der neue Eintrag ab 88 (mit 32 Bit ab 56), sein Griff dahinter, die Stelle am Ende
                -456 if HEAD == 24 => (word_at(second, 96), at(144).cast::<Point>().read()),
                -456 => (word_at(second, 60), at(96).cast::<Point>().read()),
                -109 => (at(HEAD).cast::<i32>().read() as u64, at(HEAD + 20).cast::<Point>().read()),
                _ => return 0,
            };
            SEEN.lock().push((sender, code, event.0, (event.1.x, event.1.y)));
            if LIVE.load(Relaxed) {
                let list = if code == -456 { SendMessageW(sender, 0x1112, 0, event.0 as i64) } else {
                    SendMessageW(sender, 0x1021, event.0, &mut Point::default() as *mut _ as i64)
                } as u64;
                assert!(ImageList_BeginDrag(list, 0, 0, 0) != 0);
                ImageList_Destroy(list);
                let (mut corner, mut place) = (Rect::default(), Point::default());
                GetWindowRect(handle, &mut corner);
                GetCursorPos(&mut place);
                assert!(ImageList_DragEnter(handle, place.x - corner.left, place.y - corner.top) != 0);
                FROM.store(sender, Relaxed);
                SetCapture(handle);
            }
            0
        }
        0x200 if from != 0 => {
            let (mut corner, mut place) = (Rect::default(), Point::default());
            GetWindowRect(handle, &mut corner);
            GetCursorPos(&mut place);
            ImageList_DragMove(place.x - corner.left, place.y - corner.top);
            // Das Ziel im Baum
            let mut hit = [place.x, place.y, 0, 0, 0, 0];
            ScreenToClient(from, hit.as_mut_ptr().cast());
            let item = SendMessageW(from, 0x1111, 0, hit.as_mut_ptr() as i64);
            SendMessageW(from, 0x110b, 8, item);
            0
        }
        0x202 if from != 0 => {
            if !HOLD.load(Relaxed) {
                ImageList_EndDrag();
                SendMessageW(from, 0x110b, 8, 0);
            }
            FROM.store(0, Relaxed);
            ReleaseCapture();
            0
        }
        _ => DefWindowProcW(handle, message, first, second),
    }
}
fn seen() -> Vec<(u64, i32, u64, (i32, i32))> {
    core::mem::take(&mut SEEN.lock())
}
unsafe fn window(width: i32, height: i32) -> u64 {
    assert!(LoadLibraryA(c"comctl32.dll".as_ptr().cast()) != 0);
    let name = wide("PruefungZiehen");
    RegisterClassExW(&Class { size: size_of::<Class>() as u32, style: 0, proc: outer, class_extra: 0, window_extra: 0, instance: 0, icon: 0,
        cursor: LoadCursorW(0, 32512 as *const u16) as nt::Word, background: 16, menu: core::ptr::null(), name: name.as_ptr(), small_icon: 0 });
    CreateWindowExW(0, name.as_ptr(), wide("Projekt").as_ptr(), 0x00cf_0000, 60, 60, width, height, 0, 0, 0, 0)
}
unsafe fn child(parent: u64, class: &str, style: u32, area: Rect) -> u64 {
    CreateWindowExW(0, wide(class).as_ptr(), core::ptr::null(), 0x5000_0000 | style, area.left, area.top, area.width(), area.height(), parent,
        1, 0, 0)
}
unsafe fn node(tree: u64, parent: u64, text: &str) -> u64 {
    let text = wide(text);
    let node = Node { parent: parent as nt::Word, after: -0xfffe, mask: 1, text: (text.as_ptr() as u64) as nt::Word, ..Node::default() };
    let made = SendMessageW(tree, 0x1132, 0, &node as *const _ as i64) as u64;
    assert!(made != 0);
    made
}
unsafe fn row(list: u64, text: &str, image: i32) {
    let text = wide(text);
    let entry = Entry { mask: 3, row: 99, text: (text.as_ptr() as u64) as nt::Word, image, ..Entry::default() };
    assert!(SendMessageW(list, 0x104d, 0, &entry as *const _ as i64) >= 0);
}
/// Ein Blatt mit umgeknickter Ecke, 16 mal 16
unsafe fn sheet() -> u64 {
    let mut pixels = [0u32; 256];
    for (at, pixel) in pixels.iter_mut().enumerate() {
        let (x, y) = (at % 16, at / 16);
        let inside = (3..13).contains(&x) && (1..15).contains(&y) && x <= y + 7;
        let edge = x == 3 || x == 12 || y == 1 || y == 14 || x == y + 7 || x == 8 && y <= 5 || y == 5 && x >= 8;
        *pixel = if !inside { 0 } else if edge { 0xff6b_6a72 } else { 0xffff_ffff };
    }
    let list = ImageList_Create(16, 16, 0x20, 1, 1);
    let bitmap = CreateBitmap(16, 16, 1, 32, pixels.as_ptr().cast());
    assert!(ImageList_Add(list, bitmap, 0) == 0);
    DeleteObject(bitmap);
    list
}
unsafe fn mouse(window: u64, message: u32, keys: u64, x: i32, y: i32) {
    SendMessageW(window, message, keys, i64::from(y) << 16 | i64::from(x as u16));
}
/// Fenster dieses Threads, die für Klicks durchsichtig sind, mit ihrer Stelle, wenn sie zu sehen sind
unsafe fn floating() -> Vec<(i32, i32)> {
    #[bridge::callback]
    unsafe extern "system" fn one(window: u64, found: i64) -> i32 {
        if GetWindowLongPtrW(window, -20) & 0x8_0020 == 0x8_0020 && style(window) & 0x1000_0000 != 0 {
            let mut area = Rect::default();
            GetWindowRect(window, &mut area);
            (*(found as *mut Vec<(i32, i32)>)).push((area.left, area.top));
        }
        1
    }
    let mut found = Vec::new();
    EnumThreadWindows(GetCurrentThreadId(), one, &raw mut found as i64);
    found
}

pub unsafe fn run() {
    let outside = window(500, 300);
    ShowWindow(outside, 5);
    tree(outside);
    list(outside);
    own_picture(outside);
    DestroyWindow(outside);
}
unsafe fn tree(outside: u64) {
    let tree = child(outside, "SysTreeView32", 5, Rect::sized(0, 0, 200, 200));
    let top = node(tree, 0, "Texte");
    let inside = node(tree, top, "liesmich.txt");
    SendMessageW(tree, 0x1102, 2, top as i64);
    let mut place = Rect::default();
    (&raw mut place).cast::<nt::Word>().write(inside as nt::Word);
    assert!(SendMessageW(tree, 0x1104, 1, &raw mut place as i64) == 1);
    let (x, y) = (place.left + 5, (place.top + place.bottom) / 2);
    seen();
    // Ein Klick, auch mit zittriger Hand, ist kein Ziehen.
    mouse(tree, 0x201, 1, x, y);
    assert!(GetCapture() == tree);
    mouse(tree, 0x200, 1, x + 3, y - 3);
    mouse(tree, 0x202, 0, x + 3, y - 3);
    assert!(seen().is_empty() && GetCapture() == 0);
    mouse(tree, 0x200, 0, x + 50, y);
    mouse(tree, 0x201, 1, x, y);
    mouse(tree, 0x200, 1, x + 4, y);
    mouse(tree, 0x200, 1, x + 9, y);
    assert!(seen() == [(tree, -456, inside, (x, y))] && GetCapture() == 0);
    // Wer nicht ziehen lassen will (TVS_DISABLEDRAGDROP), hört nichts.
    SetWindowLongPtrW(tree, -16, i64::from(style(tree) | 0x10));
    mouse(tree, 0x201, 1, x, y);
    mouse(tree, 0x200, 1, x + 30, y);
    mouse(tree, 0x202, 0, x + 30, y);
    assert!(seen().is_empty() && GetCapture() == 0);

    // Die Karte: Mit einem längeren Namen ist sie breiter.
    assert!(SendMessageW(tree, 0x1112, 0, 0) == 0 && SendMessageW(tree, 0x1112, 0, 0x7777) == 0);
    let [short, long] = [top, inside].map(|item| {
        let (list, mut size) = (SendMessageW(tree, 0x1112, 0, item as i64) as u64, (0, 0));
        assert!(ImageList_GetImageCount(list) == 1 && ImageList_GetIconSize(list, &mut size.0, &mut size.1) == 1);
        (list, size)
    });
    assert!(long.1.0 > short.1.0 && long.1.1 == short.1.1);
    let mut corner = Rect::default();
    GetWindowRect(outside, &mut corner);
    // Nichts geht, bevor es beginnt, und zweimal gleichzeitig auch nicht.
    assert!(ImageList_DragMove(1, 1) == 0 && ImageList_DragEnter(outside, 1, 1) == 0 && ImageList_DragLeave(outside) == 0);
    assert!(ImageList_BeginDrag(long.0, 1, 0, 0) == 0 && ImageList_BeginDrag(long.0, 0, 9, 9) == 1 && ImageList_BeginDrag(short.0, 0, 0, 0) == 0);
    ImageList_Destroy(long.0);
    ImageList_Destroy(short.0);
    let active = GetFocus();
    assert!(floating().is_empty() && ImageList_DragEnter(outside, 50, 60) == 1);
    let first = floating();
    assert!(first.len() == 1 && GetFocus() == active);
    assert!(ImageList_DragMove(90, 45) == 1 && floating() == [(first[0].0 + 40, first[0].1 - 15)]);
    // Unter der Maus liegt weiter der Baum, nicht die Karte.
    assert!(WindowFromPoint(Point { x: corner.left + 90 + 40, y: corner.top + 45 + 25 }) == tree);
    assert!(ImageList_DragShowNolock(0) == 1 && floating().is_empty() && ImageList_DragShowNolock(1) == 1 && floating().len() == 1);
    assert!(ImageList_DragLeave(outside) == 1 && floating().is_empty() && ImageList_DragEnter(0, 300, 200) == 1);
    // Ohne Fenster zählt die Stelle vom Rand des Bildschirms.
    assert!(floating() == [(first[0].0 - corner.left - 50 + 300, first[0].1 - corner.top - 60 + 200)]);
    ImageList_EndDrag();
    assert!(floating().is_empty() && ImageList_DragMove(1, 1) == 0);
    DestroyWindow(tree);
}
unsafe fn list(outside: u64) {
    let list = child(outside, "SysListView32", 3, Rect::sized(0, 0, 200, 200));
    let icons = sheet();
    SendMessageW(list, 0x1003, 1, icons as i64);
    for (at, name) in ["brief.txt", "foto.png", "musik.flac"].into_iter().enumerate() {
        row(list, name, if at == 2 { -1 } else { 0 });
    }
    let selected = || SendMessageW(list, 0x1032, 0, 0);
    let line = |at: i32| {
        let mut area = Rect::default();
        assert!(SendMessageW(list, 0x100e, at as u64, &raw mut area as i64) == 1);
        (area.top + area.bottom) / 2
    };
    let (first, second) = (line(0), line(1));
    seen();
    mouse(list, 0x201, 1, 50, first);
    mouse(list, 0x202, 0, 50, first);
    mouse(list, 0x201, 1 | 4, 50, second);
    mouse(list, 0x202, 4, 50, second);
    assert!(selected() == 2 && seen().is_empty());
    // Beide zusammen ziehen: Die Auswahl bleibt. Erst ein Klick ohne Ziehen wählt nur noch diese Zeile.
    mouse(list, 0x201, 1, 50, second);
    mouse(list, 0x200, 1, 50, second + 20);
    assert!(selected() == 2 && seen() == [(list, -109, 1, (50, second))] && GetCapture() == 0);
    mouse(list, 0x202, 0, 50, second + 20);
    assert!(selected() == 2);
    mouse(list, 0x201, 1, 50, second);
    mouse(list, 0x202, 0, 50, second);
    assert!(selected() == 1 && seen().is_empty());
    let mut place = Point { x: -1, y: -1 };
    let card = SendMessageW(list, 0x1021, 1, &raw mut place as i64) as u64;
    assert!(ImageList_GetImageCount(card) == 1 && place.y >= 0 && place.y < second);
    ImageList_Destroy(card);
    assert!(SendMessageW(list, 0x1021, 5, &raw mut place as i64) == 0);
    DestroyWindow(list);
    ImageList_Destroy(icons);
}
/// Ein Bild vom Programm hängt da, wo es das will.
unsafe fn own_picture(outside: u64) {
    let icons = sheet();
    let mut corner = Rect::default();
    GetWindowRect(outside, &mut corner);
    assert!(ImageList_BeginDrag(icons, 0, 5, 7) == 1 && ImageList_DragEnter(outside, 40, 50) == 1);
    assert!(floating() == [(corner.left + 35, corner.top + 43)]);
    // Riesige Zahlen bringen nichts durcheinander.
    assert!(ImageList_DragMove(i32::MAX, i32::MIN) == 1);
    ImageList_EndDrag();
    ImageList_Destroy(icons);
}

/// Baum und Liste zum Ausprobieren. `hold`: Die Karte bleibt nach dem Loslassen stehen.
pub unsafe fn show(hold: bool) {
    LIVE.store(true, Relaxed);
    HOLD.store(hold, Relaxed);
    let outside = window(660, 300);
    let tree = child(outside, "SysTreeView32", 0x1025, Rect::sized(0, 0, 320, 268));
    let top = node(tree, 0, "NyuOS");
    let folders = ["Bilder", "Texte", "Töne"].map(|name| node(tree, top, name));
    for (folder, name) in [(0, "foto.png"), (1, "liesmich.txt"), (1, "plan.md"), (2, "musik.flac")] {
        node(tree, folders[folder], name);
    }
    for open in [top, folders[1]] {
        SendMessageW(tree, 0x1102, 2, open as i64);
    }
    let list = child(outside, "SysListView32", 3, Rect::sized(330, 0, 330, 268));
    SendMessageW(list, 0x1003, 1, sheet() as i64);
    for number in 1..6 {
        row(list, &format!("brief {number}.txt"), 0);
    }
    ShowWindow(outside, 5);
    let mut message = [0; 6];
    while IsWindow(outside) != 0 && GetMessageW(&mut message, 0, 0, 0) > 0 {
        DispatchMessageW(&message);
    }
}
