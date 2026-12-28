// SPDX-License-Identifier: GPL-2.0-or-later
//! Symbole und Kästchen im Baum, Ziehen mit rechts, Blättern, Filme, verschiebbare Leisten, Symbole aus Programmen
use crate::api::{notice, GetMessageW, DispatchMessageW, HEAD};
use crate::{api, wide, LoadLibraryA, Random};
use alloc::{vec, vec::Vec};
use client::Mutex;
use core::sync::atomic::{AtomicBool, Ordering::Relaxed};
use grafik::{Point, Rect};
use gui::*;

#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn UpdateWindow(window: u64) -> i32;
    fn GetDC(window: u64) -> u64;
    fn ReleaseDC(window: u64, dc: u64) -> i32;
    fn DestroyIcon(icon: u64) -> i32;
}
#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn GetPixel(dc: u64, x: i32, y: i32) -> u32;
}
#[bridge::import]
#[link(name = "comctl32", kind = "raw-dylib")]
extern "system" {
    fn InitCommonControlsEx(wanted: *const [u32; 2]) -> i32;
    fn ImageList_Create(width: i32, height: i32, flags: u32, count: i32, grow: i32) -> u64;
    fn ImageList_Destroy(list: u64) -> i32;
    fn ImageList_Add(list: u64, bitmap: u64, mask: u64) -> i32;
}

/// TVITEM
#[repr(C)]
#[derive(Default)]
struct Item {
    mask: u32,
    handle: nt::Word,
    state: [u32; 2],
    text: nt::Word,
    size: i32,
    images: [i32; 2],
    children: i32,
    data: nt::SignedWord,
}
/// TVINSERTSTRUCT
#[repr(C)]
struct Node {
    parent: nt::Word,
    after: nt::SignedWord,
    item: Item,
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
/// REBARBANDINFO
#[repr(C)]
struct Band {
    size: u32,
    mask: u32,
    style: u32,
    colors: [u32; 2],
    text: nt::Word,
    length: u32,
    image: i32,
    child: nt::Word,
    least: [u32; 2],
    width: u32,
    back: nt::Word,
    number: u32,
    heights: [u32; 3],
    ideal: u32,
    data: nt::SignedWord,
    head: u32,
}

/// Länge des Inhalts, den der Pager zeigt
const LONG: i32 = 500;
/// Meldungen: Absender und Art, bei WM_COMMAND die Art aus dem oberen Teil
static SEEN: Mutex<Vec<(u64, i32)>> = Mutex::new(Vec::new());
/// Verschieben von Leisten ablehnen
static REFUSE: AtomicBool = AtomicBool::new(false);
#[bridge::callback]
unsafe extern "system" fn outer(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    match message {
        0x4e => {
            let (from, code) = notice(second);
            SEEN.lock().push((from, code));
            let at = |bytes: usize| (second as *mut u8).add(bytes);
            match code {
                // TVN_GETDISPINFO: Der Baum fragt nach dem Symbol.
                -452 => (*at(HEAD).cast::<Item>()).images = [1, 1],
                // PGN_CALCSIZE für die Breite, die Höhe bleibt.
                -902 if at(HEAD).cast::<u32>().read() == 1 => at(HEAD + 4).cast::<i32>().write(LONG),
                -835 => return REFUSE.load(Relaxed).into(),
                _ => {}
            }
            0
        }
        0x111 => {
            SEEN.lock().push((second as u64, (first >> 16) as i32));
            0
        }
        // WM_CONTEXTMENU
        0x7b => {
            SEEN.lock().push((first, 0x7b));
            0
        }
        _ => DefWindowProcW(handle, message, first, second),
    }
}
fn seen() -> Vec<(u64, i32)> {
    core::mem::take(&mut SEEN.lock())
}
/// Nur, was ein Fenster meldet, ohne Klicks und Zeichnen
fn codes(from: u64, wanted: &[i32]) -> Vec<i32> {
    seen().into_iter().filter(|event| event.0 == from && wanted.contains(&event.1)).map(|event| event.1).collect()
}
unsafe fn window(title: &str, width: i32, height: i32) -> u64 {
    assert!(LoadLibraryA(c"comctl32.dll".as_ptr().cast()) != 0 && InitCommonControlsEx(&[8, 0x14ff]) != 0);
    let name = wide("PruefungBausteine");
    RegisterClassExW(&Class { size: size_of::<Class>() as u32, style: 0, proc: outer, class_extra: 0, window_extra: 0, instance: 0, icon: 0,
        cursor: LoadCursorW(0, 32512 as *const u16) as nt::Word, background: 16, menu: core::ptr::null(), name: name.as_ptr(), small_icon: 0 });
    CreateWindowExW(0, name.as_ptr(), wide(title).as_ptr(), 0x00cf_0000, 60, 40, width, height, 0, 0, 0, 0)
}
unsafe fn child(parent: u64, class: &str, style: u32, [x, y, width, height]: [i32; 4]) -> u64 {
    let handle = CreateWindowExW(0, wide(class).as_ptr(), core::ptr::null(), 0x5000_0000 | style, x, y, width, height, parent, 7, 0, 0);
    assert!(handle != 0, "{class}");
    handle
}
unsafe fn mouse(window: u64, message: u32, keys: u64, x: i32, y: i32) {
    SendMessageW(window, message, keys, i64::from(y) << 16 | i64::from(x as u16));
}
unsafe fn click(window: u64, x: i32, y: i32) {
    mouse(window, 0x201, 1, x, y);
    mouse(window, 0x202, 0, x, y);
}
/// Bilderliste mit einem Quadrat je Farbe
unsafe fn squares(side: i32, colors: &[u32]) -> u64 {
    let list = ImageList_Create(side, side, 0x20, 1, 1);
    for &color in colors {
        let pixels = vec![0xff00_0000 | color; (side * side) as usize];
        let bitmap = CreateBitmap(side, side, 1, 32, pixels.as_ptr().cast());
        assert!(ImageList_Add(list, bitmap, 0) >= 0);
        DeleteObject(bitmap);
    }
    list
}
/// Farbe an einer Stelle als 0xRRGGBB
unsafe fn pixel(window: u64, x: i32, y: i32) -> u32 {
    UpdateWindow(window);
    let dc = GetDC(window);
    let color = GetPixel(dc, x, y);
    ReleaseDC(window, dc);
    color.swap_bytes() >> 8
}
/// Verteilt Meldungen, bis es so weit ist. Zeitgeber halten das am Laufen.
unsafe fn pump(done: impl Fn() -> bool) {
    let mut message = [0; 6];
    while !done() {
        assert!(GetMessageW(&mut message, 0, 0, 0) > 0);
        DispatchMessageW(&message);
    }
}

pub unsafe fn run() {
    let outside = window("Bausteine", 700, 500);
    ShowWindow(outside, 5);
    tree(outside);
    list(outside);
    pager(outside);
    film(outside);
    bars(outside);
    progress(outside);
    DestroyWindow(outside);
    icons();
}

/// Der Fortschritt hat zwei runde Enden, auch ganz am Anfang. Neben ihnen ist der Grund des Fensters zu sehen.
unsafe fn progress(outside: u64) {
    const INK: u32 = 0x1f9d76;
    for (style, turned) in [(0, false), (4, true)] {
        let bar = child(outside, "msctls_progress32", style, if turned { [650, 0, 10, 100] } else { [0, 400, 100, 10] });
        let at = |along: i32, across: i32| if turned { pixel(bar, across, 99 - along) } else { pixel(bar, along, across) };
        let ground = pixel(outside, 640, 390);
        let track = at(50, 5);
        assert!(at(5, 5) == track && track != ground && SendMessageW(bar, 0x409, 0, color(INK).into()) != INK.into());
        for (now, inside, outside) in [(1, 5, 14), (50, 45, 54), (100, 95, 200)] {
            SendMessageW(bar, 0x402, now, 0);
            assert!(at(inside, 5) == INK && at(5, 5) == INK, "{now}");
            assert!(outside > 99 || at(outside, 5) == track, "{now}");
            // Die Ecken gehören nicht zum Balken, weder am Anfang noch am Ende.
            assert!([(0, 0), (0, 9), (99, 0), (99, 9)].iter().all(|&(along, across)| at(along, across) == ground), "{now}");
        }
        SendMessageW(bar, 0x402, 0, 0);
        assert!(at(5, 5) == track);
        DestroyWindow(bar);
    }
}
unsafe fn node(tree: u64, parent: u64, text: &str, images: [i32; 2]) -> u64 {
    let text = wide(text);
    let item = Item { mask: 1 | 2 | 0x20, text: (text.as_ptr() as u64) as nt::Word, images, ..Item::default() };
    let made = SendMessageW(tree, 0x1132, 0, &Node { parent: parent as nt::Word, after: -0xfffe, item } as *const _ as i64) as u64;
    assert!(made != 0);
    made
}
/// Rechteck des Texts
unsafe fn text_of(tree: u64, item: u64) -> Rect {
    let mut place = Rect::default();
    (&raw mut place).cast::<nt::Word>().write(item as nt::Word);
    assert!(SendMessageW(tree, 0x1104, 1, &raw mut place as i64) == 1);
    place
}
unsafe fn tree(outside: u64) {
    let tree = child(outside, "SysTreeView32", 5, [0, 0, 300, 300]);
    let top = node(tree, 0, "Ordner", [0, 1]);
    let inside = node(tree, top, "liesmich.txt", [-1, 2]);
    SendMessageW(tree, 0x1102, 2, top as i64);
    let (before, height) = (text_of(tree, inside), SendMessageW(tree, 0x111c, 0, 0));
    const RED: u32 = 0xc03030;
    const GREEN: u32 = 0x30a050;
    const BLUE: u32 = 0x3060c0;
    let icons = squares(16, &[RED, GREEN, BLUE]);
    assert!(SendMessageW(tree, 0x1109, 0, icons as i64) == 0 && SendMessageW(tree, 0x1108, 0, 0) == icons as i64);
    assert!(SendMessageW(tree, 0x1109, 1, icons as i64) == 0 && SendMessageW(tree, 0x1108, 2, 0) == 0);
    let place = text_of(tree, inside);
    let middle = (place.top + place.bottom) / 2;
    assert!(place.left == before.left + 19 && SendMessageW(tree, 0x111c, 0, 0) == height);
    // Das normale Symbol, auf Nachfrage das vom Programm, und das für den gewählten Eintrag
    seen();
    let icon = |item: u64| {
        let place = text_of(tree, item);
        pixel(tree, place.left - 10, (place.top + place.bottom) / 2)
    };
    assert!(icon(top) == RED && icon(inside) == GREEN && seen().contains(&(tree, -452)));
    SendMessageW(tree, 0x110b, 9, inside as i64);
    assert!(icon(inside) == BLUE && icon(top) == RED);
    let hit = |x: i32| {
        let mut info = [x, middle, 0, 0, 0, 0];
        SendMessageW(tree, 0x1111, 0, info.as_mut_ptr() as i64);
        info[2]
    };
    assert!((hit(place.left + 5), hit(place.left - 10), hit(place.left - 25)) == (4, 2, 8), "{}", hit(place.left - 25));
    // Eigene Zustandsbilder stehen davor, aber nur an Einträgen, die einen Zustand haben.
    let states = squares(12, &[0, GREEN, BLUE]);
    SendMessageW(tree, 0x1109, 2, states as i64);
    let above = text_of(tree, top).left;
    assert!(text_of(tree, inside).left == place.left);
    let state = Item { mask: 8, handle: inside as nt::Word, state: [0x2000, 0xf000], ..Item::default() };
    assert!(SendMessageW(tree, 0x113f, 0, &state as *const _ as i64) == 1 && text_of(tree, inside).left == place.left + 12);
    assert!(pixel(tree, place.left - 10, middle) == BLUE && hit(place.left - 10) == 0x40 && text_of(tree, top).left == above);
    // Größere Symbole brauchen höhere Zeilen, außer das Programm legt die Höhe fest.
    let large = squares(32, &[RED]);
    assert!(SendMessageW(tree, 0x1109, 0, large as i64) == icons as i64 && SendMessageW(tree, 0x111c, 0, 0) == height.max(32));
    assert!(SendMessageW(tree, 0x111b, 40, 0) == height.max(32) && SendMessageW(tree, 0x1109, 0, 0) == large as i64 && SendMessageW(tree, 0x111c, 0, 0) == 40);
    SendMessageW(tree, 0x111b, -1i64 as u64, 0);
    assert!(SendMessageW(tree, 0x111c, 0, 0) == height);

    // Mit rechts: Ein Klick meldet sich erst beim Loslassen und öffnet dann das Menü, Ziehen tut beides nicht.
    let place = text_of(tree, inside);
    let (x, y) = (place.left + 5, (place.top + place.bottom) / 2);
    let wanted = [-5, -457, -456, 0x7b];
    seen();
    mouse(tree, 0x204, 2, x, y);
    assert!(codes(tree, &wanted).is_empty() && GetCapture() == tree);
    mouse(tree, 0x200, 2, x + 2, y);
    mouse(tree, 0x205, 0, x + 2, y);
    assert!(codes(tree, &wanted) == [-5, 0x7b] && GetCapture() == 0);
    mouse(tree, 0x204, 2, x, y);
    mouse(tree, 0x200, 2, x + 20, y);
    mouse(tree, 0x200, 2, x + 30, y);
    mouse(tree, 0x205, 0, x + 30, y);
    assert!(codes(tree, &wanted) == [-457] && GetCapture() == 0);
    mouse(tree, 0x204, 2, x, y);
    mouse(tree, 0x205, 0, x, y);
    assert!(codes(tree, &wanted) == [-5, 0x7b]);
    DestroyWindow(tree);

    // Kästchen: Klick und Leertaste schalten um, der Text wählt nur.
    let tree = child(outside, "SysTreeView32", 0x105, [0, 0, 300, 300]);
    let one = node(tree, 0, "Eins", [0, 0]);
    let state = || SendMessageW(tree, 0x1127, one, 0xf000);
    let place = text_of(tree, one);
    let y = (place.top + place.bottom) / 2;
    assert!(state() == 0x1000);
    click(tree, place.left - 10, y);
    assert!(state() == 0x2000);
    click(tree, place.left + 5, y);
    assert!(state() == 0x2000 && SendMessageW(tree, 0x110a, 9, 0) == one as i64);
    SendMessageW(tree, 0x102, 0x20, 0);
    assert!(state() == 0x2000);
    SendMessageW(tree, 0x100, 0x20, 0);
    assert!(state() == 0x1000);
    DestroyWindow(tree);
    [icons, states, large].into_iter().for_each(|list| assert!(ImageList_Destroy(list) != 0));
}
unsafe fn list(outside: u64) {
    let list = child(outside, "SysListView32", 3, [0, 0, 200, 200]);
    for name in ["eins", "zwei"] {
        let text = wide(name);
        let entry = Entry { mask: 1, row: 99, text: (text.as_ptr() as u64) as nt::Word, ..Entry::default() };
        assert!(SendMessageW(list, 0x104d, 0, &entry as *const _ as i64) >= 0);
    }
    let mut area = Rect::default();
    assert!(SendMessageW(list, 0x100e, 1, &raw mut area as i64) == 1);
    let y = (area.top + area.bottom) / 2;
    let wanted = [-5, -111, -109, 0x7b];
    seen();
    mouse(list, 0x204, 2, 30, y);
    mouse(list, 0x200, 2, 30, y + 10);
    mouse(list, 0x205, 0, 30, y + 10);
    assert!(codes(list, &wanted) == [-111] && GetCapture() == 0 && SendMessageW(list, 0x102c, 1, 2) == 2);
    mouse(list, 0x204, 2, 30, y);
    mouse(list, 0x205, 0, 30, y);
    assert!(codes(list, &wanted) == [-5, 0x7b]);
    DestroyWindow(list);
}

unsafe fn place_in(child: u64, parent: u64) -> Rect {
    let (mut area, mut corner) = (Rect::default(), Point::default());
    GetWindowRect(child, &mut area);
    ScreenToClient(parent, &mut corner);
    Rect { left: area.left + corner.x, right: area.right + corner.x, top: area.top + corner.y, bottom: area.bottom + corner.y }
}
unsafe fn pager(outside: u64) {
    let pager = child(outside, "SysPager", 1, [0, 0, 200, 30]);
    let inside = child(pager, "Button", 0, [0, 0, 10, 10]);
    SendMessageW(pager, 0x1401, 0, inside as i64);
    assert!(codes(pager, &[-902]) == [-902]);
    let state = || [0, 1].map(|which| SendMessageW(pager, 0x140c, 0, which));
    let left = || place_in(inside, pager).left;
    assert!(state() == [0, 1] && left() == 0 && place_in(inside, pager).width() == LONG && place_in(inside, pager).height() == 30);
    // Weiter mit dem Knopf am Ende: Der Inhalt rückt um das, was zu sehen war. Der Knopf vorn kommt dazu.
    let button = SendMessageW(pager, 0x140b, 0, 0) as i32;
    let buttons = [GetWindow(pager, 5), GetWindow(GetWindow(pager, 5), 2)];
    let forward = buttons.into_iter().find(|&button| style(button) & 0x1000_0000 != 0).unwrap();
    assert!(place_in(forward, pager).right == 200 && place_in(forward, pager).width() == button);
    mouse(forward, 0x201, 1, 5, 5);
    assert!(state() == [1, 4] && SendMessageW(pager, 0x1409, 0, 0) == i64::from(200 - button) && left() == button - (200 - button));
    mouse(forward, 0x202, 0, 5, 5);
    assert!(codes(pager, &[-901, -16]) == [-901, -16] && state() == [1, 1]);
    // Hinter dem Inhalt gibt es nichts, bis dahin geht es ans Ende. Dort ist der Knopf weg, das Ende des Inhalts liegt genau am Rand.
    let before = left();
    SendMessageW(pager, 0x1408, 0, i64::from(LONG) + 1);
    assert!(left() == before);
    SendMessageW(pager, 0x1408, 0, LONG.into());
    assert!(state() == [1, 0] && place_in(inside, pager).right == 200);
    // Größer als der Inhalt: keine Knöpfe
    SetWindowPos(pager, 0, 0, 0, 600, 30, 0x16);
    assert!(state() == [0, 0] && left() == 0 && place_in(inside, pager).width() == 600);
    SetWindowPos(pager, 0, 0, 0, 200, 30, 0x16);
    assert!(SendMessageW(pager, 0x1406, 0, 3) == 0 && place_in(inside, pager).top == 3 && SendMessageW(pager, 0x1407, 0, 0) == 3);
    assert!(SendMessageW(pager, 0x140a, 0, 20) == button.into() && SendMessageW(pager, 0x140a, 0, 1) == 20 && SendMessageW(pager, 0x140b, 0, 0) == 12);
    // Meldungen des Inhalts kommen beim Fenster darüber an.
    seen();
    SendMessageW(inside, 0xf5, 0, 0);
    assert!(seen().contains(&(inside, 0)));
    // Ein Kind, das es nicht mehr gibt, stört nicht.
    DestroyWindow(inside);
    SendMessageW(pager, 0x1408, 0, 50);
    DestroyWindow(pager);
}

// ---- Filme ----

fn chunk(name: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut all = [&name[..], &(data.len() as u32).to_le_bytes(), data].concat();
    all.resize(all.len().next_multiple_of(2), 0);
    all
}
fn long_list(name: &[u8; 4], parts: &[Vec<u8>]) -> Vec<u8> {
    chunk(b"LIST", &[&name[..], &parts.concat()].concat())
}
fn longs(numbers: &[u32]) -> Vec<u8> {
    numbers.iter().flat_map(|number| number.to_le_bytes()).collect()
}
/// Film, 40 mal 20 mit den Farben Rot, Grün und Blau, davor eine Tonspur
fn movie(packed: bool, frames: &[Vec<u8>], period: u32) -> Vec<u8> {
    let stream = |kind: &[u8; 4], format: Vec<u8>| {
        long_list(b"strl", &[chunk(b"strh", &[&kind[..], &[0; 52]].concat()), chunk(b"strf", &format)])
    };
    let format = longs(&[40, 40, 20, 1 | 8 << 16, u32::from(packed), 0, 0, 0, 3, 0, 0xc03030, 0x30a050, 0x3060c0]);
    let head = long_list(b"hdrl", &[chunk(b"avih", &longs(&[period * 1000; 14])), stream(b"auds", vec![0; 16]), stream(b"vids", format)]);
    let mut parts = vec![chunk(b"00wb", &[1, 2, 3])];
    parts.extend(frames.iter().map(|frame| chunk(if packed { b"01dc" } else { b"01db" }, frame)));
    // Eine davon steckt in einer Liste.
    let last = parts.pop().unwrap();
    parts.push(long_list(b"rec ", &[last]));
    chunk(b"RIFF", &[&b"AVI "[..], &head, &long_list(b"movi", &parts)].concat())
}
unsafe fn film(outside: u64) {
    let mut path = [0u8; 300];
    let length = api::GetTempPathA(260, path.as_mut_ptr()) as usize;
    path[length..length + 8].copy_from_slice(b"film.avi");
    let name: Vec<u16> = path[..length + 9].iter().map(|&byte| byte.into()).collect();
    let save = |bytes: &[u8]| {
        let (file, mut used) = (api::CreateFileA(path.as_ptr(), 0x4000_0000, 0, 0, 2, 0, 0), 0);
        assert!(api::WriteFile(file, bytes.as_ptr(), bytes.len() as u32, &mut used, 0) == 1);
        api::CloseHandle(file);
    };
    // Ganz rot, dann unten ein grünes Stück dazu, dann ein leeres Bild, dann rechts Blau, Punkt für Punkt
    let red: Vec<u8> = (0..20).flat_map(|_| [40, 0, 0, 0]).chain([0, 1]).collect();
    let green: Vec<u8> = [0, 2, 0, 2].into_iter().chain((0..5).flat_map(|_| [0, 2, 10, 0, 10, 1, 0, 0])).chain([0, 1]).collect();
    let blue: Vec<u8> = [0, 2, 0, 8].into_iter().chain((0..5).flat_map(|_| [0, 2, 30, 0, 0, 3, 2, 2, 2, 0, 0, 0])).chain([0, 1]).collect();
    let packed = movie(true, &[red.clone(), green.clone(), Vec::new(), blue], 20);
    save(&packed);
    let film = child(outside, "SysAnimate32", 0, [10, 10, 5, 5]);
    let open = || SendMessageW(film, 0x467, 0, name.as_ptr() as i64);
    assert!(SendMessageW(film, 0x465, 1, 0) == 0 && open() == 1 && (size(film).right, size(film).bottom) == (40, 20));
    let (red, green, blue) = (0xc03030, 0x30a050, 0x3060c0);
    assert!(pixel(film, 5, 5) == red && pixel(film, 15, 15) == red);
    let stopped = || SendMessageW(film, 0x468, 0, 0) == 0;
    // Nur das zweite Bild
    seen();
    assert!(SendMessageW(film, 0x465, 1, 1 << 16 | 1) == 1 && !stopped());
    pump(stopped);
    assert!(codes(film, &[1, 2]) == [1, 2] && pixel(film, 15, 15) == green && pixel(film, 5, 15) == red);
    assert!([10, 19].map(|y| pixel(film, 15, y)) == [red; 2]);
    // Zweimal alles: Am Ende bleibt das letzte stehen, mit allem davor.
    assert!(SendMessageW(film, 0x465, 2, 0xffff_0000) == 1);
    pump(stopped);
    assert!(pixel(film, 15, 15) == green && [27, 31, 35].map(|x| pixel(film, x, 9)) == [red, blue, red]);
    // Zurück zum Anfang fängt neu an.
    SendMessageW(film, 0x465, 1, 0);
    pump(stopped);
    assert!(pixel(film, 15, 15) == red);
    // Ohne Ende, bis jemand anhält
    SendMessageW(film, 0x465, -1i64 as u64, 0xffff_0000);
    assert!(!stopped() && SendMessageW(film, 0x466, 0, 0) == 1 && stopped());
    // Unverdichtet
    save(&movie(false, &[vec![2; 800], vec![1; 800]], 20));
    assert!(open() == 1 && pixel(film, 5, 5) == blue);
    SendMessageW(film, 0x465, 1, 1 << 16 | 1);
    pump(stopped);
    assert!(pixel(film, 5, 5) == green && SendMessageW(film, 0x467, 0, 0) == 1 && SendMessageW(film, 0x465, 1, 0) == 0);
    // Was kein Film ist, spielt nicht. Beschädigte dürfen alles, nur nicht stören.
    save(b"RIFF\xff\xff\xff\xffAVI LIST");
    assert!(open() == 0);
    let mut random = Random(0x1357_2468);
    for round in 0..150 {
        let mut broken = packed.clone();
        for _ in 0..3 {
            let at = random.below(broken.len() as u64) as usize;
            broken[at] = [0, 1, 0x7f, 0x80, 0xff, random.below(256) as u8][random.below(6) as usize];
        }
        broken.truncate(if round % 5 == 0 { random.below(broken.len() as u64) as usize } else { usize::MAX });
        save(&broken);
        if open() == 1 {
            SendMessageW(film, 0x465, 1, 0xffff_0003);
            UpdateWindow(film);
        }
    }
    DestroyWindow(film);
    assert!(api::DeleteFileA(path.as_ptr()) == 1);
}

// ---- Leisten ----

unsafe fn band(rebar: u64, number: u32, text: &str, style: u32, width: u32) -> u64 {
    let inside = child(rebar, "Edit", 0, [0, 0, 10, 10]);
    let text = wide(text);
    let info = Band { size: size_of::<Band>() as u32, mask: 0x371 | if text.len() > 1 { 4 } else { 0 }, style, colors: [0; 2],
        text: (text.as_ptr() as u64) as nt::Word, length: 0, image: 0, child: inside as nt::Word, least: [40, 26], width, back: 0, number, heights: [0; 3],
        ideal: 90, data: 0, head: 0 };
    assert!(SendMessageW(rebar, 0x40a, -1i64 as u64, &info as *const _ as i64) == 1);
    inside
}
unsafe fn bars(outside: u64) {
    let rebar = child(outside, "ReBarWindow32", 8, [0, 0, 400, 30]);
    let inside: Vec<u64> = (1..4).map(|number| band(rebar, number, "", 0, 120)).collect();
    let place = |number: u64| {
        let (mut place, at) = (Rect::default(), SendMessageW(rebar, 0x410, number, 0));
        assert!(SendMessageW(rebar, 0x409, at as u64, &raw mut place as i64) == 1);
        place
    };
    let order = || [1, 2, 3].map(|number| SendMessageW(rebar, 0x410, number, 0));
    let rows = || SendMessageW(rebar, 0x40c + 1, 0, 0);
    let hit = |x: i32, y: i32| {
        let mut info = [x, y, 0, 0];
        SendMessageW(rebar, 0x408, 0, info.as_mut_ptr() as i64);
        (info[2], info[3])
    };
    let lefts = || [1, 2, 3].map(|number| place(number).left);
    let drag = |number: u64, (x, y): (i32, i32)| {
        let from = place(number);
        let start = (from.left + 4, (from.top + from.bottom) / 2);
        mouse(rebar, 0x201, 1, start.0, start.1);
        for step in 1..=10 {
            mouse(rebar, 0x200, 1, start.0 + (x - start.0) * step / 10, start.1 + (y - start.1) * step / 10);
        }
        mouse(rebar, 0x202, 0, x, y);
    };
    assert!(lefts() == [0, 120, 240] && rows() == 1 && hit(124, 10) == (4, 1) && hit(150, 10) == (3, 1) && hit(5, 900) == (1, -1));
    // Der Inhalt beginnt hinter dem Griff.
    assert!(place_in(inside[1], rebar).left == 132);
    // Breite: Der linke Rand der zweiten geht mit, die dritte bleibt.
    seen();
    drag(2, (164, 15));
    assert!(lefts() == [0, 160, 240], "{:?}", lefts());
    let events = codes(rebar, &[-835, -836, -833]);
    assert!(events.first() == Some(&-835) && events.last() == Some(&-836) && events.contains(&-833));
    // Weiter nach rechts wird erst sie schmal, dann schiebt sie die dritte weg.
    drag(2, (224, 15));
    assert!(lefts() == [0, 220, 270] && place(3).right == 400, "{:?}", lefts());
    // Reihenfolge: Die dritte nach ganz vorn
    drag(3, (10, 15));
    assert!(order() == [1, 2, 0] && place(3).left == 0 && rows() == 1, "{:?}", order());
    // In eine eigene Zeile darunter und wieder zurück
    let height = SendMessageW(rebar, 0x41b, 0, 0) as i32;
    drag(3, (30, height + 20));
    assert!(rows() == 2 && order() == [0, 1, 2] && place(3).top == height && SendMessageW(rebar, 0x41b, 0, 0) == i64::from(2 * height));
    drag(3, (390, 10));
    assert!(rows() == 1 && order() == [0, 1, 2]);
    // Klick auf den Griff: klein und wieder so groß, wie der Inhalt es braucht
    let press = |number: u64| click(rebar, place(number).left + 4, 15);
    SendMessageW(rebar, 0x41f, 1, 0);
    assert!(place(2).width() == 300 && place(1).width() == 50);
    press(2);
    assert!(place(2).width() == 50);
    press(2);
    assert!(place(2).width() == 104, "{}", place(2).width());
    // Wer ablehnt, bei dem bleibt alles stehen.
    REFUSE.store(true, Relaxed);
    let before = lefts();
    drag(3, (10, 15));
    assert!(lefts() == before && GetCapture() == 0);
    REFUSE.store(false, Relaxed);
    // Feste Reihenfolge erlaubt nur andere Breiten.
    SetWindowLongPtrW(rebar, -16, i64::from(style(rebar) | 0x800));
    drag(3, (10, 15));
    assert!(order() == [0, 1, 2]);
    SetWindowLongPtrW(rebar, -16, i64::from(style(rebar) & !0x800));
    // Vom Programm aus
    assert!(SendMessageW(rebar, 0x427, 0, 2) == 1 && order() == [2, 0, 1] && SendMessageW(rebar, 0x427, 0, 3) == 0);
    SendMessageW(rebar, 0x418, 2, 15 << 16 | 300);
    SendMessageW(rebar, 0x41a, 0, 15 << 16 | 5);
    SendMessageW(rebar, 0x419, 0, 0);
    assert!(order() == [0, 1, 2]);
    // Eine versteckte bleibt hinter ihrer Nachbarin, und eine allein hat keinen Griff.
    SendMessageW(rebar, 0x423, 1, 0);
    drag(3, (3, 15));
    assert!(order() == [1, 2, 0]);
    SendMessageW(rebar, 0x423, 1, 0);
    assert!(hit(4, 10) == (3, 0));
    DestroyWindow(rebar);
}

/// Symbole aus Programmen: Zahl, einzeln, in beiden Größen
unsafe fn icons() {
    let shell = LoadLibraryA(c"shell32.dll".as_ptr().cast());
    let address = api::GetProcAddress(shell, c"ExtractIconExW".as_ptr().cast());
    assert!(address != 0);
    let extract: unsafe extern "system" fn(*const u16, i32, *mut nt::Word, *mut nt::Word, u32) -> u32 = core::mem::transmute(address as usize);
    let none = core::ptr::null_mut();
    let program = wide(r"C:\Programme\fenster.exe");
    let count = extract(program.as_ptr(), -1, none, none, 0);
    assert!(count >= 1, "{count}");
    let (mut large, mut small) = ([7 as nt::Word; 2], [7 as nt::Word; 2]);
    assert!(extract(program.as_ptr(), 0, large.as_mut_ptr(), small.as_mut_ptr(), 1) == 1 && large[0] > 7 && small[0] > 7 && large[1] == 7);
    for (icon, metric) in [(large[0], 11), (small[0], 49)] {
        let mut info = [0u32; 8];
        assert!(GetIconInfo(client::sign(icon), &mut info) == 1);
        assert!(info[1] == GetSystemMetrics(metric) as u32 / 2);
        for bitmap in if size_of::<nt::Word>() == 8 { [[4, 5], [6, 7]] } else { [[3, 5], [4, 5]] }.map(|[low, high]| u64::from(info[high]) << 32 | u64::from(info[low])) {
            DeleteObject(bitmap);
        }
        DestroyIcon(client::sign(icon));
    }
    assert!(extract(program.as_ptr(), 999, large.as_mut_ptr(), none, 1) == 0 && large[0] == 0);
    for wrong in [r"C:\Programme\fehlt.exe", r"C:\Test\muster.bin", r"C:\Test", ""] {
        assert!(extract(wide(wrong).as_ptr(), -1, none, none, 0) == 0, "{wrong}");
    }
}

// ---- Zum Ansehen ----

/// SHFILEINFO, das bis zur Stelle in der Bilderliste
type About = [nt::Word; 180];
/// Bilderliste des Systems und die Stelle für einen Namen
unsafe fn system_icon(name: &str, folder: bool) -> (u64, i32) {
    let shell = LoadLibraryA(c"shell32.dll".as_ptr().cast());
    let ask: unsafe extern "system" fn(*const u16, u32, *mut About, u32, u32) -> nt::Word =
        core::mem::transmute(api::GetProcAddress(shell, c"SHGetFileInfoW".as_ptr().cast()) as usize);
    let mut about: About = [0; 180];
    let list = ask(wide(name).as_ptr(), if folder { 0x10 } else { 0x80 }, &mut about, if size_of::<nt::Word>() == 8 { 696 } else { 692 }, 0x4011);
    (client::sign(list), about[1] as i32)
}
/// Links ein Baum mit Symbolen, daneben einer mit Kästchen, oben Leisten zum Verschieben und ein Pager
pub unsafe fn show() {
    let outside = window("Bausteine", 700, 480);
    let rebar = child(outside, "ReBarWindow32", 8, [0, 0, 684, 30]);
    for (number, name) in [(1, "Adresse"), (2, "Suche"), (3, "")] {
        let field = band(rebar, number, name, if number == 3 { 1 } else { 0 }, 380);
        SetWindowTextW(field, wide(["example.com", "Kalender", "Dritte Leiste in einer eigenen Zeile"][number as usize - 1]).as_ptr());
    }
    let pager = child(outside, "SysPager", 1, [16, 90, 300, 32]);
    let inside = child(pager, "Button", 0, [0, 0, 10, 10]);
    SetWindowTextW(inside, wide("Ein Knopf, der viel breiter ist als der Platz, den er hat").as_ptr());
    SendMessageW(pager, 0x1401, 0, inside as i64);
    SendMessageW(pager, 0x1408, 0, 60);
    let trees = [(0x25, 16), (0x125, 346)].map(|(style, x)| child(outside, "SysTreeView32", style, [x, 140, 314, 280]));
    for tree in trees {
        SendMessageW(tree, 0x1109, 0, system_icon("x", true).0 as i64);
        let add = |parent: u64, name: &str, folder: bool| {
            let icon = system_icon(name, folder).1;
            node(tree, parent, name, [icon; 2])
        };
        let top = add(0, "NyuOS", true);
        let [_, texts, _] = ["Bilder", "Texte", "Programme"].map(|name| {
            let made = add(top, name, true);
            let files: &[&str] = match name { "Bilder" => &["foto.png"], "Texte" => &["liesmich.txt", "plan.txt", "sicherung.zip"], _ => &["editor.exe"] };
            for name in files {
                add(made, name, false);
            }
            made
        });
        for open in [top, texts] {
            SendMessageW(tree, 0x1102, 2, open as i64);
        }
        SendMessageW(tree, 0x110b, 9, texts as i64);
        let state = Item { mask: 8, handle: texts as nt::Word, state: [0x2000, 0xf000], ..Item::default() };
        if style(tree) & 0x100 != 0 {
            SendMessageW(tree, 0x113f, 0, &state as *const _ as i64);
        }
    }
    ShowWindow(outside, 5);
    pump(|| IsWindow(outside) == 0);
}
