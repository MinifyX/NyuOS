// SPDX-License-Identifier: GPL-2.0-or-later
//! Bilder über DXGI und DirectComposition, gerechnet vom Prozessor. So zeichnen Browser ohne Grafikkarte: Ein Hilfsprozess legt ein eigenes
//! Unterfenster an, das Programm hängt es in seines, und der Hilfsprozess tauscht darin Bilder aus.
//! Auch das läuft unter Windows genauso und muss dort dasselbe ausgeben.
use crate::api::{DispatchMessageW, GetMessageW, PeekMessageW};
use alloc::{format, string::String, vec::Vec};
use com::{guid, Guid};
use nt::{SignedWord, Word};

type Proc = unsafe extern "system" fn(Word, u32, Word, SignedWord) -> SignedWord;
#[repr(C)]
struct Class {
    style: u32,
    proc: Proc,
    extra: [i32; 2],
    handles: [Word; 4],
    menu: *const u16,
    name: *const u16,
}
/// COPYDATASTRUCT
#[repr(C)]
struct Data {
    kind: Word,
    length: u32,
    start: *const u8,
}
/// D3D11_MAPPED_SUBRESOURCE
#[repr(C)]
#[derive(Clone, Copy)]
struct Mapped {
    start: *mut u32,
    row: u32,
    depth: u32,
}
/// DXGI_PRESENT_PARAMETERS
#[repr(C)]
struct Changes {
    count: u32,
    areas: *const [i32; 4],
    scrolled: *const [i32; 4],
    by: *const [i32; 2],
}

#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn RegisterClassW(class: *const Class) -> u16;
    fn CreateWindowExW(ex: u32, class: *const u16, title: *const u16, style: u32, x: i32, y: i32, width: i32, height: i32, parent: u64, menu: u64, instance: u64, parameter: u64) -> u64;
    fn DefWindowProcW(window: u64, message: u32, first: u64, second: i64) -> i64;
    fn SendMessageW(window: u64, message: u32, first: u64, second: i64) -> i64;
    fn PostQuitMessage(code: i32);
    fn DestroyWindow(window: u64) -> i32;
    fn ShowWindow(window: u64, command: i32) -> i32;
    fn SetWindowPos(window: u64, after: u64, x: i32, y: i32, width: i32, height: i32, flags: u32) -> i32;
    fn GetWindowLongW(window: u64, index: i32) -> i32;
    fn SetWindowLongW(window: u64, index: i32, value: i32) -> i32;
    fn SetParent(window: u64, parent: u64) -> u64;
    fn GetParent(window: u64) -> u64;
    fn GetAncestor(window: u64, kind: u32) -> u64;
    fn GetDesktopWindow() -> u64;
    fn IsChild(parent: u64, window: u64) -> i32;
    fn IsWindow(window: u64) -> i32;
    fn IsWindowVisible(window: u64) -> i32;
    fn GetWindowRect(window: u64, rect: *mut [i32; 4]) -> i32;
    fn MapWindowPoints(from: u64, to: u64, points: *mut [i32; 4], count: u32) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetModuleFileNameW(module: u64, name: *mut u16, size: u32) -> u32;
    fn GetLastError() -> u32;
    fn GetTickCount64() -> u64;
    fn Sleep(time: u32);
    fn WaitForSingleObject(handle: u64, time: u32) -> u32;
    fn CloseHandle(handle: u64) -> i32;
}
#[bridge::import]
#[link(name = "dxgi", kind = "raw-dylib")]
extern "system" {
    fn CreateDXGIFactory1(interface: *const Guid, result: *mut u64) -> u32;
}
#[bridge::import]
#[link(name = "d3d11", kind = "raw-dylib")]
extern "system" {
    fn D3D11CreateDevice(adapter: u64, kind: u32, software: u64, flags: u32, levels: *const u32, count: u32, version: u32, device: *mut u64, level: *mut u32, context: *mut u64) -> u32;
}
#[bridge::import]
#[link(name = "dcomp", kind = "raw-dylib")]
extern "system" {
    fn DCompositionCreateDevice(device: u64, interface: *const Guid, result: *mut u64) -> u32;
}

const FACTORY: Guid = guid(0x50c8_3a1c, 0xe072, 0x4c48, [0x87, 0xb0, 0x36, 0x30, 0xfa, 0x36, 0xa6, 0xd0]);
const TEXTURE: Guid = guid(0x6f15_aaf2, 0xd208, 0x4e89, [0x9a, 0xb4, 0x48, 0x95, 0x35, 0xd3, 0x4f, 0x9c]);
const COMPOSITION: Guid = guid(0xc37e_a93a, 0xe7aa, 0x450d, [0xb1, 0x6f, 0x97, 0x46, 0xcb, 0x04, 0x07, 0xf3]);
const BGRA: u32 = 87;

/// Ruft Methode `$number` auf und liefert ihr Ergebnis.
macro_rules! ask {
    ($object:expr, $number:literal; $($kind:ty = $value:expr),*) => {
        bridge::call!(com::address($object, $number); unsafe extern "system" fn(u64 $(, $kind)*) -> u32; $object $(, $value)*)
    };
}

const WM_COPYDATA: u32 = 0x4a;
const DRAW: u64 = 1;
const END: u64 = 2;
const HIDDEN_GONE: u64 = 3;
static mut HEARD: String = String::new();
static mut OTHER: u64 = 0;
/// Das Unterfenster des Hilfsprozesses, es meldet sich zuerst.
static mut FIRST: u64 = 0;
/// Beim Hilfsprozess: das versteckte Fenster, in dem sein Unterfenster zuerst liegt, und das Unterfenster
static mut HIDDEN: u64 = 0;
static mut PANE: u64 = 0;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
unsafe fn give(window: u64, from: u64, kind: u64, text: &str) -> i64 {
    let data = Data { kind: kind as Word, length: text.len() as u32, start: text.as_ptr() };
    SendMessageW(window, WM_COPYDATA, from, &raw const data as i64)
}
unsafe fn texture(device: u64, about: [u32; 11]) -> (u32, u64) {
    let mut made = 0;
    let status = ask!(device, 5; *const [u32; 11] = &about, u64 = 0, *mut u64 = &mut made);
    (status, made)
}
/// Breite, Höhe, Stufen, Anzahl, Format, Punkte je Punkt, Güte, Benutzung, Bindung, Zugriff, Sonstiges
fn staging(width: u32, height: u32) -> [u32; 11] {
    [width, height, 1, 1, BGRA, 1, 0, 3, 0, 0x3_0000, 0]
}
/// Bild 0 an den vier Ecken und in der Mitte
unsafe fn look(chain: u64, context: u64, copy: u64) -> String {
    let (mut buffer, mut mapped) = (0, Mapped { start: core::ptr::null_mut(), row: 0, depth: 0 });
    let mut text = format!("{:x} ", ask!(chain, 9; u32 = 0, *const Guid = &TEXTURE, *mut u64 = &mut buffer));
    ask!(context, 47; u64 = copy, u64 = buffer);
    com::release(buffer);
    text += &format!("{:x}", ask!(context, 14; u64 = copy, u32 = 0, u32 = 1, u32 = 0, *mut Mapped = &mut mapped));
    for (x, y) in [(0, 0), (99, 0), (50, 40), (0, 79), (99, 79)] {
        text += &format!(" {:08x}", mapped.start.byte_add(y * mapped.row as usize).add(x).read());
    }
    ask!(context, 15; u64 = copy, u32 = 0);
    text
}
unsafe fn draw(window: u64) -> String {
    let mut text = String::new();
    let (mut factory, mut device, mut context, mut composition) = (0, 0, 0, 0);
    text += &format!("Fabrik {:x} {:x} {}\n", CreateDXGIFactory1(&FACTORY, &mut factory), CreateDXGIFactory1(&TEXTURE, &mut composition), composition);
    text += &format!("Gerät {:x} {:x}\n", D3D11CreateDevice(0, 5, 0, 1, core::ptr::null(), 0, 7, &mut device, core::ptr::null_mut(), core::ptr::null_mut()),
        D3D11CreateDevice(0, 5, 0, 0, core::ptr::null(), 0, 7, core::ptr::null_mut(), core::ptr::null_mut(), core::ptr::null_mut()));
    text += &format!("falsche Fassung {:x}\n", D3D11CreateDevice(0, 5, 0, 0, core::ptr::null(), 0, 6, core::ptr::null_mut(), core::ptr::null_mut(), core::ptr::null_mut()));
    text += &format!("Zusammensetzen {:x}\n", DCompositionCreateDevice(0, &COMPOSITION, &mut composition));
    ask!(device, 40; *mut u64 = &mut context);
    text += &format!("Zustand {:x} Art {}\n", ask!(device, 39;), ask!(context, 112;));

    let (mut target, mut second, mut visual, mut chain) = (0, 0, 0, 0);
    text += &format!("Ziel {:x}", ask!(composition, 6; u64 = window, i32 = 1, *mut u64 = &mut target));
    text += &format!(" noch eins {:x}", ask!(composition, 6; u64 = window, i32 = 1, *mut u64 = &mut second));
    text += &format!(" keins {:x}", ask!(composition, 6; u64 = 0x7ffe_0000, i32 = 1, *mut u64 = &mut second));
    text += &format!(" fremdes {:x}\n", ask!(composition, 6; u64 = OTHER, i32 = 1, *mut u64 = &mut second));
    text += &format!("Ebene {:x}", ask!(composition, 7; *mut u64 = &mut visual));
    text += &format!(" {:x}\n", ask!(target, 3; u64 = visual));
    // Breite, Höhe, Format, Stereo, Punkte je Punkt, Güte, Benutzung, Anzahl, Skalieren, Tausch, Deckkraft, Sonstiges
    let about = [100u32, 80, BGRA, 0, 1, 0, 0, 2, 0, 3, 1, 0];
    let bad = |index: usize, value: u32| {
        let (mut about, mut made) = (about, 0);
        about[index] = value;
        let status = ask!(factory, 24; u64 = device, *const [u32; 12] = &about, u64 = 0, *mut u64 = &mut made);
        com::release(made);
        format!(" {status:x}")
    };
    text += "Kette, falsch";
    for (index, value) in [(0, 0), (2, 0), (4, 2), (7, 1), (7, 17), (8, 1), (9, 0), (10, 4)] {
        text += &bad(index, value);
    }
    text += &format!("\nKette {:x}\n", ask!(factory, 24; u64 = device, *const [u32; 12] = &about, u64 = 0, *mut u64 = &mut chain));
    let mut told = [9u32; 12];
    text += &format!("sagt {:x} {told:?}\n", ask!(chain, 18; *mut [u32; 12] = &mut told));
    text += &format!("sagt danach {told:?}\n");
    text += &format!("Inhalt {:x} falsch {:x}", ask!(visual, 15; u64 = chain), ask!(visual, 15; u64 = factory));
    text += &format!(" {:x}\n", ask!(composition, 3;));

    let (made, copy) = texture(device, staging(120, 90));
    text += &format!("Textur {made:x}");
    for (index, value) in [(0, 0), (0, 20_000), (4, 9999), (7, 9), (8, 8), (9, 0)] {
        let mut about = staging(120, 90);
        about[index] = value;
        text += &format!(" {:x}", texture(device, about).0);
    }
    let mut about = [0u32; 11];
    ask!(copy, 10; *mut [u32; 11] = &mut about);
    text += &format!("\n{about:?} Art {}\n", { let mut kind = 0; ask!(copy, 7; *mut u32 = &mut kind); kind });
    let mut buffer = 0;
    text += &format!("Bilder {:x}", ask!(chain, 9; u32 = 1, *const Guid = &TEXTURE, *mut u64 = &mut buffer));
    com::release(buffer);
    text += &format!(" {:x}", ask!(chain, 9; u32 = 2, *const Guid = &TEXTURE, *mut u64 = &mut buffer));
    text += &format!(" {:x}\n", ask!(chain, 9; u32 = 0, *const Guid = &FACTORY, *mut u64 = &mut buffer));

    // Jedes Mal nur ein Teil. Was vom Rest bleibt, muss stimmen, sonst flackert es.
    let (_, back) = texture(device, staging(100, 80));
    let mut mapped = Mapped { start: core::ptr::null_mut(), row: 0, depth: 0 };
    for (color, area) in [(0xff11_2233u32, [0, 0, 100, 80]), (0xff44_5566, [0, 0, 60, 50]), (0x8020_1030, [90, 70, 100, 80]), (0xff77_8899, [0, 70, 10, 80])] {
        let status = ask!(context, 14; u64 = copy, u32 = 0, u32 = 3, u32 = 0, *mut Mapped = &mut mapped);
        text += &format!("malen {status:x} {} ", mapped.row >= 480);
        for y in 0..90 {
            core::slice::from_raw_parts_mut(mapped.start.byte_add(y * mapped.row as usize), 120).fill(color);
        }
        ask!(context, 15; u64 = copy, u32 = 0);
        let mut buffer = 0;
        text += &format!("{:x} ", ask!(chain, 9; u32 = 0, *const Guid = &TEXTURE, *mut u64 = &mut buffer));
        let from = [area[0], area[1], 0, area[2], area[3], 1];
        ask!(context, 46; u64 = buffer, u32 = 0, u32 = area[0] as u32, u32 = area[1] as u32, u32 = 0, u64 = copy, u32 = 0, *const [i32; 6] = &from);
        com::release(buffer);
        let changes = Changes { count: 1, areas: &area, scrolled: core::ptr::null(), by: core::ptr::null() };
        text += &format!("zeigen {:x} danach {}\n", ask!(chain, 22; u32 = 0, u32 = 0, *const Changes = &changes), look(chain, context, back));
    }
    let mut count = 0;
    text += &format!("gezeigt {:x} {count}", ask!(chain, 17; *mut u32 = &mut count));
    text += &format!(" {count}\n");
    ask!(chain, 9; u32 = 0, *const Guid = &TEXTURE, *mut u64 = &mut buffer);
    text += &format!("neue Größe {:x}", ask!(chain, 13; u32 = 2, u32 = 50, u32 = 40, u32 = BGRA, u32 = 0));
    com::release(buffer);
    text += &format!(" {:x}", ask!(chain, 13; u32 = 2, u32 = 50, u32 = 40, u32 = BGRA, u32 = 0));
    text += &format!(" {:x}\n", ask!(chain, 18; *mut [u32; 12] = &mut told));
    text += &format!("{told:?}\n");
    // Ohne Ziel lässt sich wieder ein neues anlegen.
    text += &format!("ohne Wurzel {:x}", ask!(target, 3; u64 = 0));
    com::release(target);
    text += &format!(" {:x}", ask!(composition, 3;));
    text += &format!(" neues {:x}\n", ask!(composition, 6; u64 = window, i32 = 1, *mut u64 = &mut target));
    for object in [target, visual, chain, copy, back, context, device, composition, factory] {
        com::release(object);
    }
    text
}

#[bridge::callback]
unsafe extern "system" fn helper(window: u64, message: u32, first: u64, second: i64) -> i64 {
    match message {
        WM_COPYDATA => {
            match (*(second as *const Data)).kind as u64 {
                DRAW => {
                    let text = draw(PANE);
                    give(OTHER, PANE, 0, &text);
                }
                HIDDEN_GONE => _ = DestroyWindow(HIDDEN),
                _ => PostQuitMessage(0),
            }
            return 5;
        }
        2 if window == PANE => _ = give(OTHER, PANE, 0, "Unterfenster geht\n"),
        _ => {}
    }
    DefWindowProcW(window, message, first, second)
}
#[bridge::callback]
unsafe extern "system" fn host(window: u64, message: u32, first: u64, second: i64) -> i64 {
    if message == WM_COPYDATA {
        let data = &*(second as *const Data);
        let text = core::slice::from_raw_parts(data.start, data.length as usize);
        *(&raw mut HEARD) += &String::from_utf8_lossy(text);
        OTHER = first;
        if FIRST == 0 {
            FIRST = first;
        }
        return 1;
    }
    DefWindowProcW(window, message, first, second)
}
unsafe fn make(proc: Proc, name: &str, ex: u32, style: u32, area: [i32; 4], parent: u64) -> u64 {
    let name = wide(name);
    let class = Class { style: 0, proc, extra: [0; 2], handles: [0; 4], menu: core::ptr::null(), name: name.as_ptr() };
    RegisterClassW(&class);
    CreateWindowExW(ex, name.as_ptr(), name.as_ptr(), style, area[0], area[1], area[2], area[3], parent, 0, 0, 0)
}

pub unsafe fn child(rest: &str) -> u32 {
    OTHER = rest.parse().unwrap_or(0);
    // Dieses bekommt die Aufträge, das versteckte verschwindet unterwegs.
    let listener = make(helper, "NyuHelfer", 0, 0x8000_0000, [0, 0, 10, 10], 0);
    HIDDEN = make(helper, "NyuHelfer", 0, 0x8000_0000, [0, 0, 10, 10], 0);
    // WS_EX_NOPARENTNOTIFY, TRANSPARENT, NOREDIRECTIONBITMAP, dazu WS_CHILD, VISIBLE, DISABLED
    PANE = make(helper, "NyuHelfer", 0x20_0024, 0x5800_0000, [0, 0, 20, 30], HIDDEN);
    let text = format!("Unterfenster {} Eltern {} außen {} zu sehen {} Stil {:x} {:x}\n", PANE != 0, GetParent(PANE) == HIDDEN, GetAncestor(PANE, 2) == HIDDEN,
        IsWindowVisible(PANE), GetWindowLongW(PANE, -16), GetWindowLongW(PANE, -20));
    give(OTHER, PANE, 0, &text);
    give(OTHER, listener, 0, "");
    let mut message = [0u64; 6];
    while GetMessageW(&mut message, 0, 0, 0) > 0 {
        DispatchMessageW(&message);
    }
    0
}
unsafe fn pump(until: impl Fn() -> bool) -> bool {
    let (end, mut message) = (GetTickCount64() + 20_000, [0u64; 6]);
    while !until() && GetTickCount64() < end {
        while PeekMessageW(&mut message, 0, 0, 0, 1) != 0 {
            DispatchMessageW(&message);
        }
        Sleep(1);
    }
    until()
}

pub unsafe fn run() -> String {
    let mut text = String::new();
    let main = make(host, "NyuFlaechen", 0, 0xcf_0000, [120, 110, 420, 320], 0);
    let place = make(host, "NyuFlaechen", 0, 0x5000_0000, [10, 20, 200, 150], main);
    // Dieses liegt selbst schon eingehängt darin.
    let inner = make(host, "NyuFlaechen", 0, 0x8000_0000, [5, 6, 120, 100], 0);
    SetWindowLongW(inner, -16, 0x4000_0000);
    SetParent(inner, place);
    ShowWindow(inner, 5);
    ShowWindow(main, 4);
    let (mut own, mut made, mut startup) = ([0u16; 300], [0u64; 3], [0u64; 13]);
    let length = GetModuleFileNameW(0, own.as_mut_ptr(), 300) as usize;
    let mut line = wide(&format!("\"{}\" flaeche {main}", String::from_utf16_lossy(&own[..length])));
    startup[0] = 104;
    let done = crate::api::CreateProcessW(core::ptr::null(), line.as_mut_ptr(), 0, 0, 0, 0, 0, core::ptr::null(), &startup, &mut made);
    assert!(done != 0 && pump(|| FIRST != 0 && OTHER != FIRST), "der Hilfsprozess meldet sich nicht: {}", GetLastError());
    let (window, listener) = (FIRST, OTHER);
    let take = || core::mem::take(&mut *(&raw mut HEARD));
    text += &take();
    let seen = || {
        let mut frame = [0; 4];
        GetWindowRect(window, &mut frame);
        MapWindowPoints(0, main, &mut frame, 2);
        format!("{frame:?} zu sehen {} Stil {:x}\n", IsWindowVisible(window), GetWindowLongW(window, -16))
    };
    text += &format!("einhängen {}\n", SetParent(window, inner) != 0);
    text += &format!("Eltern {} außen {} Kind {} {} {}\n", GetParent(window) == inner, GetAncestor(window, 2) == main, IsChild(inner, window), IsChild(main, window), IsChild(window, inner));
    text += &seen();
    text += &format!("größer {}\n", SetWindowPos(window, 0, 0, 0, 100, 80, 0x16));
    text += &seen();
    SetWindowPos(inner, 0, 15, 16, 0, 0, 0x15);
    text += &seen();
    ShowWindow(place, 0);
    text += &seen();
    ShowWindow(place, 5);
    text += &seen();
    // Das alte Elternfenster geht, das Unterfenster bleibt.
    give(listener, main, HIDDEN_GONE, "");
    text += &format!("bleibt {}\n{}", IsWindow(window), take());
    give(listener, main, DRAW, "");
    text += &take();
    DestroyWindow(inner);
    text += &format!("geht mit {}\n{}", pump(|| IsWindow(window) == 0), take());
    give(listener, main, END, "");
    text += &format!("Hilfsprozess zu Ende {}\n", pump(|| WaitForSingleObject(made[0], 0) == 0));
    CloseHandle(made[1]);
    CloseHandle(made[0]);
    DestroyWindow(main);
    pump(|| true);
    text += &format!("Schreibtisch {}\n", GetDesktopWindow() != 0);
    text
}
