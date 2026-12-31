// SPDX-License-Identifier: GPL-2.0-or-later
//! Fenster: Verweise im Text (SysLink), Menüs und Dialoge, die sich selbst verschieben
use crate::api::{GetLastError, GetMessageW, GetTickCount64, PeekMessageW, DispatchMessageW, Sleep, HEAD};
use crate::{say, wide, LoadLibraryA};
use alloc::{string::String, vec::Vec};
use core::sync::atomic::{AtomicI32, Ordering::Relaxed};
use grafik::Rect;
use gui::{template::Template, *};

#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn GetMenu(window: u64) -> u64;
    fn SetWindowDisplayAffinity(window: u64, how: u32) -> i32;
    fn GetWindowDisplayAffinity(window: u64, how: *mut u32) -> i32;
    fn SetLayeredWindowAttributes(window: u64, key: u32, alpha: u8, flags: u32) -> i32;
    fn GetLayeredWindowAttributes(window: u64, key: *mut u32, alpha: *mut u8, flags: *mut u32) -> i32;
    fn UpdateLayeredWindow(window: u64, screen: u64, place: *const [i32; 2], extent: *const [i32; 2], source: u64,
        start: *const [i32; 2], key: u32, blend: *const [u8; 4], flags: u32) -> i32;
    fn CreateMenu() -> u64;
    fn DestroyMenu(menu: u64) -> i32;
    fn AppendMenuW(menu: u64, flags: u32, item: u64, text: *const u16) -> i32;
    fn GetMenuStringW(menu: u64, item: u32, buffer: *mut u16, size: i32, flags: u32) -> i32;
}

#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn CreateDIBSection(dc: u64, info: *const u8, usage: u32, bits: *mut *mut u32, section: u64, offset: u32) -> u64;
}

/// LITEM
#[repr(C)]
struct Item {
    mask: u32,
    index: i32,
    state: u32,
    state_mask: u32,
    name: [u16; 48],
    address: [u16; 2084],
}
/// NMLINK, davor Fenster, Nummer und Meldung
#[repr(C)]
struct Click {
    window: nt::Word,
    number: nt::Word,
    code: i32,
    #[cfg(target_pointer_width = "64")]
    _gap: u32,
    item: Item,
}
fn text(units: &[u16]) -> String {
    String::from_utf16_lossy(&units.iter().copied().take_while(|&unit| unit != 0).collect::<Vec<_>>())
}
static CLICKED: AtomicI32 = AtomicI32::new(0);

#[bridge::callback]
unsafe extern "system" fn outer(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    if message == 0x4e {
        let click = &*(second as *const Click);
        if click.code == -2 {
            assert!(first == 77 && click.number == 77 && text(&click.item.address) == ["https://example.com/a?b", ""][click.item.index as usize]);
            assert!(text(&click.item.name) == ["", "zwei"][click.item.index as usize]);
            CLICKED.fetch_add(1 + 10 * click.item.index, Relaxed);
        }
        return 0;
    }
    // DRAWITEMSTRUCT eines Reiters: Nummer steht an 8, Zustand an 16, Fläche am Ende
    if message == 0x2b && first == 78 {
        let bytes = second as *const u8;
        let at = bytes.add(8).cast::<u32>().read() as usize;
        AREAS.with(at, bytes.add(if HEAD == 24 { 40 } else { 28 }).cast::<Rect>().read(), bytes.add(16).cast::<u32>().read() & 1);
        return 1;
    }
    DefWindowProcW(handle, message, first, second)
}
/// Was `tabs` zu zeichnen bekommt: vier Kanten, dann ob gewählt
struct Areas([[AtomicI32; 5]; 2]);
impl Areas {
    fn with(&self, at: usize, area: Rect, on: u32) {
        for (slot, value) in self.0[at].iter().zip([area.left, area.top, area.right, area.bottom, on as i32]) {
            slot.store(value, Relaxed);
        }
    }
}
static AREAS: Areas = Areas([const { [const { AtomicI32::new(-1) }; 5] }; 2]);
/// Reiter, die das Programm selbst zeichnet: Der gewählte bekommt ringsum zwei Punkte mehr, nach unten beginnt dort der Inhalt.
unsafe fn tabs(window: u64) {
    let tabs = CreateWindowExW(0, wide("SysTabControl32").as_ptr(), core::ptr::null(), 0x5000_2000, 0, 0, 390, 60, window, 78, 0, 0);
    assert!(tabs != 0);
    SendMessageW(tabs, 0x1329, 0, 22 << 16);
    let label = wide("Reiter");
    for at in 0..2 {
        // TCITEM mit Text
        let item = [1u64, 0, label.as_ptr() as u64, 0, 0];
        assert!(SendMessageW(tabs, 0x133e, at, item.as_ptr() as i64) == at as i64);
    }
    let place = |at: u64| {
        let mut area = Rect::default();
        assert!(SendMessageW(tabs, 0x130a, at, &raw mut area as i64) == 1);
        area
    };
    let (first, second) = (place(0), place(1));
    assert!((first.left, first.top, first.bottom) == (2, 2, 24) && second.left == first.right, "{first:?} {second:?}");
    for chosen in [1, 0] {
        SendMessageW(tabs, 0x130c, chosen, 0);
        SendMessageW(tabs, 0xf, 0, 0);
        for (at, area) in [first, second].into_iter().enumerate() {
            let want = if at as u64 == chosen { [area.left - 2, area.top - 2, area.right + 2, area.bottom + 2, 1] }
                else { [area.left + 2, area.top, area.right - 2, area.bottom - 2, 0] };
            let got = AREAS.0[at].each_ref().map(|slot| slot.load(Relaxed));
            assert!(got == want, "Reiter {at}: {got:?} statt {want:?}");
        }
    }
    let mut inside = Rect::new(0, 0, 390, 60);
    SendMessageW(tabs, 0x1328, 0, &raw mut inside as i64);
    assert!(inside.top == first.bottom + 2, "{inside:?}");
    DestroyWindow(tabs);
}

#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn GetMenuItemRect(window: u64, menu: u64, item: u32, area: *mut Rect) -> i32;
    fn SetMenu(window: u64, menu: u64) -> i32;
    fn SetWindowTextA(window: u64, text: *const u8) -> i32;
}
/// Kleinigkeiten, die man nur sieht: Menü rechts außen, Höhe der Auswahlfelder, © aus alten Programmen
unsafe fn looks(window: u64) {
    let menu = CreateMenu();
    for (at, kind) in [0, 0, 0x4000, 0].into_iter().enumerate() {
        assert!(AppendMenuW(menu, kind, 100 + at as u64, wide("Punkt").as_ptr()) == 1);
    }
    assert!(SetMenu(window, menu) == 1);
    let place = |at: u32| {
        let mut area = Rect::default();
        assert!(GetMenuItemRect(window, menu, at, &mut area) == 1);
        area
    };
    let [first, second, third, last] = [0, 1, 2, 3].map(place);
    assert!(second.left == first.right && third.left > second.right + 50 && last.left == third.right, "{second:?} {third:?} {last:?}");
    let mut frame = Rect::default();
    GetWindowRect(window, &mut frame);
    assert!(frame.right - last.right < 12, "{last:?} {frame:?}");
    assert!(SetMenu(window, 0) == 1 && DestroyMenu(menu) == 1);

    let combo = CreateWindowExW(0, wide("COMBOBOX").as_ptr(), core::ptr::null(), 0x5000_0003, 0, 0, 100, 200, window, 79, 0, 0);
    let mut heights = [0; 2];
    for (height, size) in heights.iter_mut().zip([14i32, 24]) {
        let mut font = [0u8; 92];
        font[..4].copy_from_slice(&(-size).to_le_bytes());
        let font = CreateFontIndirectW(font.as_ptr());
        SendMessageW(combo, 0x30, font, 1);
        let mut area = Rect::default();
        GetWindowRect(combo, &mut area);
        // Eine Zeile und je vier Punkte darüber und darunter, an Windows nachgemessen
        assert!(area.height() == measure(font, &[32])[1] + 8, "{area:?}");
        *height = area.height();
    }
    assert!(heights[1] > heights[0]);
    DestroyWindow(combo);
    let label = CreateWindowExW(0, wide("STATIC").as_ptr(), core::ptr::null(), 0x5000_0000, 0, 0, 100, 20, window, 80, 0, 0);
    for (bytes, want) in [(&b"\xa9 1997 \x80\0"[..], "© 1997 €"), ("© Grüße\0".as_bytes(), "© Grüße")] {
        assert!(SetWindowTextA(label, bytes.as_ptr()) != 0);
        let mut title = [0u16; 32];
        SendMessageW(label, 0xd, 32, title.as_mut_ptr() as i64);
        assert!(text(&title) == want, "{:?}", text(&title));
    }
    DestroyWindow(label);
}

/// Fenster mit selbst gezeichneter Titelleiste. Wie die meisten Programme fragt es zuerst die übliche Antwort ab.
#[bridge::callback]
unsafe extern "system" fn bare(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    const TITLE: i32 = 40;
    let mut area = Rect::default();
    GetWindowRect(handle, &mut area);
    match message {
        0x83 if first == 1 => {
            let size = second as *mut Rect;
            let top = (*size).top;
            let usual = DefWindowProcW(handle, message, first, second);
            assert!(usual == 0 && (*size).top > top, "Die übliche Antwort lässt Platz für die Titelleiste");
            (*size).top = top;
            0
        }
        0x84 => {
            let (x, y) = (second as i16 as i32 - area.left, (second >> 16) as i16 as i32 - area.top);
            let button = (area.width() - x) / TITLE;
            match (x > area.width() - 12 && y > area.height() - 12, y < TITLE, button) {
                (true, ..) => 17,
                (_, true, 0) => 20,
                (_, true, 1) => 9,
                (_, true, 2) => 8,
                (_, true, _) => 2,
                _ => 1,
            }
        }
        0xf => {
            let mut paint = Paint::default();
            let dc = BeginPaint(handle, &mut paint);
            let (width, height) = (area.width(), area.height());
            fill(dc, &Rect::new(0, 0, width, height), color(0xffffff));
            fill(dc, &Rect::new(0, 0, width, TITLE), color(0x4a3f8f));
            for (i, tone) in [0xf25c7a, 0x4fc77a, 0xf5d547].into_iter().enumerate() {
                let left = width - TITLE * (i as i32 + 1);
                fill(dc, &Rect::sized(left + 12, 12, 16, 16), color(tone));
            }
            EndPaint(handle, &paint);
            0
        }
        _ => DefWindowProcW(handle, message, first, second),
    }
}
unsafe fn bare_window(x: i32, y: i32) -> u64 {
    let name = wide("Rahmen");
    let class = Class { size: size_of::<Class>() as u32, style: 0, proc: bare, class_extra: 0, window_extra: 0, instance: 0, icon: 0, cursor: 0, background: 0,
        menu: core::ptr::null(), name: name.as_ptr(), small_icon: 0 };
    RegisterClassExW(&class);
    let window = CreateWindowExW(0, name.as_ptr(), wide("Eigener Rahmen").as_ptr(), 0x00cf_0000, x, y, 420, 260, 0, 0, 0, 0);
    assert!(window != 0);
    let inside = || {
        let mut area = Rect::default();
        GetClientRect(window, &mut area);
        (area.right, area.bottom)
    };
    // Beim Anlegen will es noch nichts Eigenes, erst mit SWP_FRAMECHANGED.
    assert!(inside().1 < 240, "{:?}", inside());
    assert!(SetWindowPos(window, 0, 0, 0, 0, 0, 0x37) != 0 && inside() == (420, 260), "{:?}", inside());
    window
}
unsafe fn frames() {
    let window = bare_window(40, 40);
    // Ohne gedrückte Taste zieht nichts, und nichts hängt.
    SendMessageW(window, 0x112, 0xf012, 0);
    SendMessageW(window, 0xa1, 17, 0);
    // Loslassen zählt nur auf dem Knopf, auf dem gedrückt wurde.
    SendMessageW(window, 0xa1, 8, 0);
    SendMessageW(window, 0xa2, 20, 0);
    SendMessageW(window, 0xa2, 20, 0);
    assert!(IsWindow(window) != 0);
    // Mit gedrückter Taste wartet schon das Drücken. Ein Loslassen danach darf nicht noch einmal vergrößern, und daneben zählt nicht.
    #[bridge::import]
    #[link(name = "user32", kind = "raw-dylib")]
    extern "system" {
        fn SetKeyboardState(keys: *const u8) -> i32;
    }
    let mut keys = [0u8; 256];
    let large = || GetWindowLongPtrW(window, -16) & 0x0100_0000 != 0;
    for (x, wanted) in [(200, false), (350, true)] {
        keys[1] = 0x80;
        SetKeyboardState(keys.as_ptr());
        PostMessageW(window, 0x202, 0, 10 << 16 | x);
        SendMessageW(window, 0xa1, 9, 0);
        assert!(large() == wanted, "Klick bei {x}");
        SendMessageW(window, 0xa2, 9, 0);
        assert!(large() == wanted, "Loslassen bei {x}");
    }
    keys[1] = 0;
    SetKeyboardState(keys.as_ptr());
    ShowWindow(window, 0);
    // Ohne WS_CAPTION ist auch bei gewöhnlichen Programmen kein Rahmen mehr da, und danach kommt er wieder.
    let name = wide("Pruefung");
    let plain = CreateWindowExW(0, name.as_ptr(), name.as_ptr(), 0x00cf_0000, 40, 40, 300, 200, 0, 0, 0, 0);
    let style = GetWindowLongPtrW(plain, -16);
    for (style, whole) in [(style & !0x00cf_0000, true), (style, false)] {
        SetWindowLongPtrW(plain, -16, style);
        SetWindowPos(plain, 0, 0, 0, 0, 0, 0x37);
        let mut area = Rect::default();
        GetClientRect(plain, &mut area);
        assert!((area.bottom == 200) == whole, "{area:?}");
    }
    DestroyWindow(plain);
    SendMessageW(window, 0xa1, 20, 0);
    SendMessageW(window, 0xa2, 20, 0);
    assert!(IsWindow(window) == 0, "Schließen auf dem eigenen Knopf");
}
/// Nur zum Ansehen
pub unsafe fn show_frame() {
    let window = bare_window(500, 250);
    ShowWindow(window, 5);
    let mut message = [0; 6];
    while IsWindow(window) != 0 && GetMessageW(&mut message, 0, 0, 0) > 0 {
        DispatchMessageW(&message);
    }
}

unsafe fn links(window: u64) {
    assert!(LoadLibraryA(c"comctl32.dll".as_ptr().cast()) != 0);
    let words = wide("Mehr <a href=\"https://example.com/a?b\">hier</a> und <A ID='zwei'>dort</A>, 1 <a 2");
    let link = CreateWindowExW(0, wide("SysLink").as_ptr(), words.as_ptr(), 0x5000_0000, 0, 0, 390, 60, window, 77, 0, 0);
    assert!(link != 0 && GetMenu(link) == 77);
    let mut size = [0i32; 2];
    let line = SendMessageW(link, 0x701, 1000, &raw mut size as i64);
    let narrow = SendMessageW(link, 0x701, 60, 0);
    assert!(line > 8 && size[0] > 100 && size[0] < 390 && narrow >= 3 * line, "{line} {size:?} {narrow}");
    // Wo die Verweise liegen, verrät LM_HITTEST.
    let mut hit = (0i32, 0i32, Item { mask: 0, index: 0, state: 0, state_mask: 0, name: [0; 48], address: [0; 2084] });
    let mut found = [Vec::new(), Vec::new()];
    for x in 0..390 {
        (hit.0, hit.1) = (x, line as i32 / 2);
        if SendMessageW(link, 0x700, 0, &raw mut hit as i64) != 0 {
            found[hit.2.index as usize].push(x);
        }
    }
    assert!(found.iter().all(|part| part.len() > 10) && found[0][0] > 10 && found[0].last() < found[1].first());
    let click = |x: i32| {
        let place = i64::from(line as i32 / 2) << 16 | i64::from(x);
        SendMessageW(link, 0x201, 1, place);
        SendMessageW(link, 0x202, 0, place);
        CLICKED.swap(0, Relaxed)
    };
    assert!([click(found[0][5]), click(2), click(found[1][5])] == [1, 0, 11]);
    // Gesperrte Verweise sind nur noch Text.
    let mut item = Item { mask: 3, index: 1, state: 0, state_mask: 2, name: [0; 48], address: [0; 2084] };
    assert!(SendMessageW(link, 0x702, 0, &raw mut item as i64) == 1 && click(found[1][5]) == 0);
    (item.mask, item.index) = (9, 0);
    assert!(SendMessageW(link, 0x703, 0, &raw mut item as i64) == 1 && text(&item.address) == "https://example.com/a?b");
    item.index = 2;
    assert!(SendMessageW(link, 0x703, 0, &raw mut item as i64) == 0 && SendMessageW(link, 0x702, 0, &raw mut item as i64) == 0);
    // Kaputte Auszeichnung bleibt Text und stört nicht.
    for broken in ["<a", "<a href=\"", "<a href=>x</a>", "</a><a>", "<a></a>", ""] {
        assert!(SetWindowTextW(link, wide(broken).as_ptr()) != 0 && SendMessageW(link, 0x701, 0, 0) >= line, "{broken}");
    }
    assert!(DestroyWindow(link) != 0);
}
unsafe fn menus() {
    // Steht eine Nummer doppelt, gilt der erste Eintrag von vorn, auch in einem Untermenü.
    let (bar, sub) = (CreateMenu(), CreateMenu());
    assert!(AppendMenuW(sub, 0, 5, wide("Neu").as_ptr()) != 0 && AppendMenuW(bar, 0x10, sub, wide("Datei").as_ptr()) != 0);
    assert!(AppendMenuW(bar, 0, 5, wide("+").as_ptr()) != 0);
    let mut name = [0; 20];
    assert!(GetMenuStringW(bar, 5, name.as_mut_ptr(), 20, 0) == 3 && text(&name) == "Neu");
    assert!(DestroyMenu(bar) != 0);
}
#[bridge::callback]
unsafe extern "system" fn dialog(handle: u64, message: u32, _first: u64, _second: i64) -> i64 {
    if message != 0x110 {
        return 0;
    }
    let mut area = Rect::default();
    let mut moved = |x, y| {
        SetWindowPos(handle, 0, x, y, 0, 0, 0x15);
        GetWindowRect(handle, &mut area);
        (area.left, area.top)
    };
    let places = [moved(-95, 50), moved(60, 5000), moved(-32000, -32000), moved(70, 40)];
    EndDialog(handle, i64::from(places == [(0, 50), (60, 5000), (-32000, -32000), (70, 40)]) + 1);
    1
}
/// Immer vorn und nicht auf Aufnahmen. Gemessen am selben Ablauf unter Windows.
unsafe fn marks(window: u64) {
    let set = |handle, how| (SetWindowDisplayAffinity(handle, how) == 1).then_some(0).unwrap_or_else(|| GetLastError());
    let get = |handle| {
        let mut how = 77;
        if GetWindowDisplayAffinity(handle, &mut how) == 1 { Ok(how) } else { Err(GetLastError()) }
    };
    let seen = [0, 1, 0x10, 0x11, 0].map(|how| (set(window, how), get(window)));
    assert!(seen == [(0, Ok(0)), (0, Ok(1)), (0, Ok(0x10)), (0, Ok(0x11)), (0, Ok(0))], "{seen:?}");
    let make = |style: u32, parent: u64| CreateWindowExW(0, wide("STATIC").as_ptr(), wide("").as_ptr(), style, 0, 0, 50, 50, parent, 0, 0, 0);
    let (child, owned) = (make(0x4000_0000, window), make(0x8000_0000, window));
    let wrong = (set(window, 2), set(child, 1), get(child), set(0, 1), get(0), set(0x1234, 1));
    assert!(wrong == (87, 87, Err(87), 1400, Err(1400), 1400) && GetWindowDisplayAffinity(window, core::ptr::null_mut()) == 0 && GetLastError() == 998, "{wrong:?}");
    let front = || [window, owned].map(|handle| GetWindowLongPtrW(handle, -20) & 8 != 0);
    let put = |handle, after: i64, flags: u32| {
        SetWindowPos(handle, after as u64, 0, 0, 0, 0, 3 | flags);
        front()
    };
    let seen = [front(), put(window, -1, 0x10), put(window, 0, 0), put(window, -2, 4), put(window, 1, 0x10), put(owned, -1, 0x10), put(window, -1, 0x10), put(window, -2, 0x10)];
    assert!(seen == [[false; 2], [true; 2], [true; 2], [true; 2], [false; 2], [false, true], [true; 2], [false; 2]], "{seen:?}");
    SetWindowLongPtrW(window, -20, GetWindowLongPtrW(window, -20) | 8);
    assert!(front() == [false; 2], "Vorn geht nur mit SetWindowPos");
    DestroyWindow(child);
    DestroyWindow(owned);
}
unsafe fn layers(window: u64) {
    const LAYERED: i64 = 0x8_0000;
    let get = || {
        let (mut key, mut alpha, mut flags) = (0, 0, 0);
        (GetLayeredWindowAttributes(window, &mut key, &mut alpha, &mut flags) == 1).then_some((key, alpha, flags))
    };
    let style = GetWindowLongPtrW(window, -20);
    assert!(SetLayeredWindowAttributes(window, 0, 128, 2) == 0 && get().is_none(), "Ohne WS_EX_LAYERED");
    SetWindowLongPtrW(window, -20, style | LAYERED);
    assert!(get().is_none() && SetLayeredWindowAttributes(window, 0, 128, 4) == 0);
    assert!(SetLayeredWindowAttributes(window, 0x112233, 128, 3) == 1 && get() == Some((0x112233, 128, 3)));
    SetWindowLongPtrW(window, -20, style);
    assert!(get().is_none());
    SetWindowLongPtrW(window, -20, style | LAYERED);
    assert!(get().is_none(), "Danach beginnt es von vorn");
    SetWindowLongPtrW(window, -20, style);
}

/// Weicher Kreis in Regenbogenfarben mit eigener Deckkraft je Punkt
unsafe fn ring(side: i32) -> (u64, u64) {
    #[repr(C)]
    struct Info {
        size: u32,
        width: i32,
        height: i32,
        planes: [u16; 2],
        rest: [u32; 7],
    }
    let info = Info { size: 40, width: side, height: -side, planes: [1, 32], rest: [0; 7] };
    let mut bits = core::ptr::null_mut::<u32>();
    let dc = CreateCompatibleDC(0);
    let bitmap = CreateDIBSection(dc, (&raw const info).cast(), 0, &mut bits, 0, 0);
    assert!(bitmap != 0 && !bits.is_null());
    SelectObject(dc, bitmap);
    for y in 0..side {
        for x in 0..side {
            let far = (2 * x + 1 - side).pow(2) + (2 * y + 1 - side).pow(2);
            let (inner, outer) = ((side / 2).pow(2), (side - 2).pow(2));
            let edge = (outer - far).min(far - inner).clamp(0, 6 * side) * 255 / (6 * side);
            let color = [0xf25c7a, 0xf6a03d, 0xf5d547, 0x4fc77a, 0x4a9df0, 0x9a6cf0][(x * 6 / side) as usize];
            let part = |shift: i32| ((color >> shift & 255) * edge / 255) << shift;
            bits.add((y * side + x) as usize).write((edge << 24 | part(16) | part(8) | part(0)) as u32);
        }
    }
    (dc, bitmap)
}
unsafe fn pictures(name: *const u16) {
    let blend = [0u8, 0, 255, 1];
    let (dc, bitmap) = ring(200);
    let update = |window, place: Option<[i32; 2]>, size: [i32; 2], from: [i32; 2], flags| UpdateLayeredWindow(window, 0,
        place.as_ref().map_or(core::ptr::null(), |place| place), &size, dc, &from, 0, &blend, flags);
    let framed = CreateWindowExW(0x8_0000, name, name, 0x00cf_0000, 40, 40, 200, 200, 0, 0, 0, 0);
    assert!(update(framed, None, [200; 2], [0; 2], 2) == 0, "Mit Rahmen geht es nicht");
    DestroyWindow(framed);
    let window = CreateWindowExW(0x8_0000, name, name, 0x8000_0000, 40, 40, 10, 10, 0, 0, 0, 0);
    // Zu viel Bild verlangt, kein Verfahren, falsche Deckkraft
    assert!(update(window, None, [201, 200], [0; 2], 2) == 0 && update(window, None, [200; 2], [1, 0], 2) == 0);
    assert!(update(window, None, [200; 2], [0; 2], 0) == 0 && update(window, None, [0; 2], [0; 2], 2) == 0);
    assert!(UpdateLayeredWindow(window, 0, core::ptr::null(), core::ptr::null(), dc, core::ptr::null(), 0, core::ptr::null(), 2) == 0);
    let place = || {
        let mut area = Rect::default();
        GetWindowRect(window, &mut area);
        (area.left, area.top, area.width(), area.height())
    };
    // Erst das Bild, dann zeigen, wie es die meisten machen
    assert!(update(window, Some([700, 300]), [200; 2], [0; 2], 2) == 1 && place() == (700, 300, 200, 200));
    ShowWindow(window, 8);
    assert!(SetLayeredWindowAttributes(window, 0, 128, 2) == 1 && update(window, None, [200; 2], [0; 2], 2) == 0, "Nicht beides");
    let style = GetWindowLongPtrW(window, -20);
    SetWindowLongPtrW(window, -20, style & !0x8_0000);
    assert!(update(window, None, [200; 2], [0; 2], 2) == 0);
    SetWindowLongPtrW(window, -20, style);
    assert!(update(window, None, [200; 2], [0; 2], 2) == 1);
    // Nur verschieben und nur blasser
    assert!(UpdateLayeredWindow(window, 0, &[720, 310], core::ptr::null(), 0, core::ptr::null(), 0, core::ptr::null(), 0) == 1);
    assert!(place() == (720, 310, 200, 200));
    assert!(UpdateLayeredWindow(window, 0, core::ptr::null(), core::ptr::null(), 0, core::ptr::null(), 0, &[0, 0, 128, 1], 2) == 1);
    assert!(DestroyWindow(window) != 0);
    DeleteDC(dc);
    DeleteObject(bitmap);
}
/// Ein rund zugeschnittenes äußeres Fenster: Neben der Form ist es nicht da. Dazu, worauf selbst gezeichnete Knöpfe liegen.
unsafe fn shaped(name: *const u16) {
    #[bridge::import]
    #[link(name = "user32", kind = "raw-dylib")]
    extern "system" {
        fn SetWindowRgn(window: u64, region: u64, redraw: i32) -> i32;
        fn GetWindowRgn(window: u64, region: u64) -> i32;
        fn WindowFromPoint(place: grafik::Point) -> u64;
        fn GetSysColorBrush(index: i32) -> u64;
    }
    #[bridge::import]
    #[link(name = "gdi32", kind = "raw-dylib")]
    extern "system" {
        fn CreateRoundRectRgn(left: i32, top: i32, right: i32, bottom: i32, width: i32, height: i32) -> u64;
        fn CreateRectRgn(left: i32, top: i32, right: i32, bottom: i32) -> u64;
        fn PtInRegion(region: u64, x: i32, y: i32) -> i32;
    }
    // Ganz vorn und ohne Titelleiste
    let window = CreateWindowExW(8, name, name, 0x9000_0000, 300, 200, 100, 80, 0, 0, 0, 0);
    let hit = |x: i32, y: i32| WindowFromPoint(grafik::Point { x: 300 + x, y: 200 + y }) == window;
    assert!(hit(1, 1) && hit(50, 40) && GetWindowRgn(window, 0) == 0);
    assert!(SetWindowRgn(window, CreateRoundRectRgn(0, 0, 100, 80, 40, 40), 1) != 0);
    assert!(!hit(1, 1) && !hit(98, 78) && hit(50, 1) && hit(50, 40) && hit(1, 40), "Die Ecken gehören nicht dazu");
    let copy = CreateRectRgn(0, 0, 0, 0);
    assert!(GetWindowRgn(window, copy) == 3 && PtInRegion(copy, 50, 40) == 1 && PtInRegion(copy, 1, 1) == 0);
    DeleteObject(copy);
    assert!(SetWindowRgn(window, 0, 1) != 0 && hit(1, 1), "Wieder ganz");
    let button = CreateWindowExW(0, wide("BUTTON").as_ptr(), name, 0x5000_000b, 0, 0, 20, 20, window, 0, 0, 0);
    let dc = CreateCompatibleDC(0);
    assert!(DefWindowProcW(window, 0x135, dc, button as i64) as u64 == GetSysColorBrush(15));
    DeleteDC(dc);
    DestroyWindow(window);
}
/// Nur zum Ansehen: der Ring über dem, was offen ist
pub unsafe fn show_ring() {
    let name = wide("Ring");
    let class = Class { size: size_of::<Class>() as u32, style: 0, proc: outer, class_extra: 0, window_extra: 0, instance: 0, icon: 0, cursor: 0, background: 0,
        menu: core::ptr::null(), name: name.as_ptr(), small_icon: 0 };
    assert!(RegisterClassExW(&class) != 0);
    let (dc, _) = ring(300);
    let window = CreateWindowExW(0x8_0000, name.as_ptr(), name.as_ptr(), 0x8000_0000, 0, 0, 10, 10, 0, 0, 0, 0);
    assert!(UpdateLayeredWindow(window, 0, &[760, 160], &[300, 300], dc, &[0, 0], 0, &[0, 0, 255, 1], 2) == 1);
    ShowWindow(window, 5);
    let mut message = [0; 6];
    while GetMessageW(&mut message, 0, 0, 0) > 0 {
        DispatchMessageW(&message);
    }
}

/// Ein Fenster, das nach zwei Sekunden nicht mehr reagiert, zum Ausprobieren der Frage danach (`hung.rs` im Kernel)
pub unsafe fn hang() {
    let name = wide("Hängt gleich");
    let class = Class { size: size_of::<Class>() as u32, style: 0, proc: outer, class_extra: 0, window_extra: 0, instance: 0, icon: 0, cursor: 0, background: 6,
        menu: core::ptr::null(), name: name.as_ptr(), small_icon: 0 };
    assert!(RegisterClassExW(&class) != 0);
    let window = CreateWindowExW(0, name.as_ptr(), name.as_ptr(), 0xcf_0000, 340, 200, 600, 360, 0, 0, 0, 0);
    ShowWindow(window, 5);
    let (start, mut message) = (GetTickCount64(), [0; 6]);
    while GetTickCount64() - start < 2000 {
        while PeekMessageW(&mut message, 0, 0, 0, 1) != 0 {
            DispatchMessageW(&message);
        }
        Sleep(10);
    }
    Sleep(u32::MAX);
}

/// Umbruch von Text, gemessen an echtem Windows: Leerzeichen an der Bruchstelle gehören zu keiner Zeile.
unsafe fn wrapping() {
    #[bridge::import]
    #[link(name = "user32", kind = "raw-dylib")]
    extern "system" {
        fn DrawTextW(dc: u64, text: *const u16, count: i32, area: *mut [i32; 4], flags: u32) -> i32;
    }
    #[bridge::import]
    #[link(name = "gdi32", kind = "raw-dylib")]
    extern "system" {
        fn CreateCompatibleDC(dc: u64) -> u64;
        fn DeleteDC(dc: u64) -> i32;
        fn GetTextExtentPoint32W(dc: u64, text: *const u16, count: i32, size: *mut [i32; 2]) -> i32;
    }
    let dc = CreateCompatibleDC(0);
    let units = |text: &str| text.encode_utf16().collect::<alloc::vec::Vec<u16>>();
    let measure = |text: &str| {
        let (text, mut size) = (units(text), [0; 2]);
        GetTextExtentPoint32W(dc, text.as_ptr(), text.len() as i32, &mut size);
        size
    };
    let ([short, line], [long, _], [with_space, _]) = (measure("aaaa"), measure("bbbbbb"), measure("aaaa "));
    for text in ["aaaa bbbbbb", "aaaa   bbbbbb"] {
        for room in [long, long + 1, with_space.max(long) + 2] {
            let (text, mut area) = (units(text), [0, 0, room, 0]);
            // DT_WORDBREAK, DT_CALCRECT, DT_NOPREFIX
            let height = DrawTextW(dc, text.as_ptr(), text.len() as i32, &mut area, 0xc10);
            assert!(height == 2 * line && area == [0, 0, long, height], "{room}: {area:?}, {short} {long} {line}");
        }
    }
    let (text, mut area) = (units("aaaa bbbbbb aaaa"), [0, 0, long, 0]);
    assert!(DrawTextW(dc, text.as_ptr(), text.len() as i32, &mut area, 0xc10) == 3 * line && area[2] == long);
    DeleteDC(dc);
}
pub unsafe fn run() {
    wrapping();
    let name = wide("Pruefung");
    let class = Class { size: size_of::<Class>() as u32, style: 0, proc: outer, class_extra: 0, window_extra: 0, instance: 0, icon: 0, cursor: 0, background: 0,
        menu: core::ptr::null(), name: name.as_ptr(), small_icon: 0 };
    assert!(RegisterClassExW(&class) != 0);
    let window = CreateWindowExW(0, name.as_ptr(), name.as_ptr(), 0x10cf_0000, 40, 40, 420, 200, 0, 0, 0, 0);
    assert!(window != 0 && GetMenu(window) == 0);
    links(window);
    tabs(window);
    looks(window);
    layers(window);
    marks(window);
    pictures(name.as_ptr());
    shaped(name.as_ptr());
    frames();
    crate::task::run(window);
    menus();
    assert!(Template::new("Lage", 100, 50).show(window, dialog, 0) == 2, "Dialog liegt falsch");
    DestroyWindow(window);
    say!("Verweise, Menüs und Dialoglage geprüft");
}
