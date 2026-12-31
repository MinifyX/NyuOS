// SPDX-License-Identifier: GPL-2.0-or-later
//! Ein Programm hängt das Fenster eines Prozesses, den es selbst gestartet hat, als Kind in sein eigenes. So kommt bei WebView2 die Seite
//! des Browsers in das Programm. Beide Seiten müssen danach dasselbe sehen.
//! Auch das läuft unter Windows genauso und muss dort dasselbe ausgeben.
use alloc::{format, string::String, vec::Vec};
use crate::api::{DispatchMessageW, GetMessageW, PeekMessageW};
use nt::{SignedWord, Word};

type Proc = unsafe extern "system" fn(Word, u32, Word, SignedWord) -> SignedWord;
type Rect = [i32; 4];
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
#[repr(C)]
struct Place {
    window: Word,
    after: Word,
    area: [i32; 4],
    flags: u32,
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
    fn GetWindow(window: u64, kind: u32) -> u64;
    fn GetDesktopWindow() -> u64;
    fn IsChild(parent: u64, window: u64) -> i32;
    fn IsWindow(window: u64) -> i32;
    fn IsWindowVisible(window: u64) -> i32;
    fn GetWindowRect(window: u64, rect: *mut Rect) -> i32;
    fn GetClientRect(window: u64, rect: *mut Rect) -> i32;
    fn MapWindowPoints(from: u64, to: u64, points: *mut Rect, count: u32) -> i32;
    fn EnumChildWindows(parent: u64, work: unsafe extern "system" fn(Word, SignedWord) -> i32, value: i64) -> i32;
    fn GetWindowThreadProcessId(window: u64, process: *mut u32) -> u32;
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

const WM_COPYDATA: u32 = 0x4a;
/// Was der Gast tun soll
const TELL: u64 = 1;
const MOVE: u64 = 2;
const HIDE: u64 = 3;
const SHOW: u64 = 4;
const LISTEN: u64 = 5;

/// Meldet der Gast auch seine Lage? Beim Umstellen der Stile sagt Windows dazu mehr als wir.
static mut LISTENS: bool = false;
static mut HEARD: String = String::new();
/// Beim Gastgeber der Gast, beim Gast der Gastgeber
static mut OTHER: u64 = 0;
/// Beim Gast sein eigenes Fenster
static mut OWN: u64 = 0;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
unsafe fn give(window: u64, from: u64, kind: u64, text: &str) -> i64 {
    let data = Data { kind: kind as Word, length: text.len() as u32, start: text.as_ptr() };
    SendMessageW(window, WM_COPYDATA, from, &raw const data as i64)
}
/// Was man von außen über ein Fenster erfährt, von `corner` aus gezählt
unsafe fn seen(window: u64) -> String {
    let (mut frame, mut client) = ([0; 4], [0; 4]);
    let known = [GetWindowRect(window, &mut frame), GetClientRect(window, &mut client)];
    let root = GetAncestor(window, 2);
    // Vom Inhalt des äußersten Fensters aus, dann ist es gleich, wo das liegt und wie dick sein Rahmen ist.
    MapWindowPoints(0, root, &mut frame, 2);
    format!("{known:?} {frame:?} {client:?} zu sehen {} Stil {:x} {:x}", IsWindowVisible(window), GetWindowLongW(window, -16), GetWindowLongW(window, -20))
}

#[bridge::callback]
unsafe extern "system" fn guest(window: u64, message: u32, first: u64, second: i64) -> i64 {
    let heard = &mut *(&raw mut HEARD);
    match message {
        0x7c | 0x7d => {
            let [old, new] = *(second as *const [u32; 2]);
            *heard += &format!("    {} {} {old:x} {new:x}\n", if message == 0x7c { "Stil gleich" } else { "Stil jetzt" }, first as i32);
        }
        0x46 | 0x47 if LISTENS => {
            let place = &*(second as *const Place);
            // Breite und Lage zählen nur, wenn sie sich ändern. SWP_NOREDRAW setzt Windows bei versteckten von selbst dazu.
            let area = [if place.flags & 2 == 0 { Some([place.area[0], place.area[1]]) } else { None }, if place.flags & 1 == 0 { Some([place.area[2], place.area[3]]) } else { None }];
            *heard += &format!("    {} {:x} {area:?}\n", if message == 0x46 { "Lage gleich" } else { "Lage jetzt" }, place.flags & !8);
        }
        3 if LISTENS => *heard += &format!("    WM_MOVE {} {}\n", second as i16, (second >> 16) as i16),
        5 if LISTENS => *heard += &format!("    WM_SIZE {first} {} {}\n", second as i16, (second >> 16) as i16),
        0x18 => *heard += &format!("    WM_SHOWWINDOW {first} {second}\n"),
        WM_COPYDATA => {
            let host = OTHER;
            match (*(second as *const Data)).kind as u64 {
                TELL => {
                    let text = format!("{}    beim Gast: Eltern {} {} außen {} Kind {} {}\n", core::mem::take(heard), GetParent(window) == first, GetAncestor(window, 1) == first,
                        GetAncestor(window, 2) == host, IsChild(host, window), seen(window));
                    give(host, window, 0, &text);
                }
                MOVE => _ = SetWindowPos(window, 0, 7, 9, 120, 80, 0x14),
                HIDE => _ = ShowWindow(window, 0),
                SHOW => _ = ShowWindow(window, 4),
                _ => LISTENS = true,
            }
            return 5;
        }
        2 => {
            give(OTHER, window, 0, "    der Gast geht\n");
            PostQuitMessage(0);
        }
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
        return 1;
    }
    DefWindowProcW(window, message, first, second)
}
unsafe fn make(proc: Proc, name: &str, style: u32, area: Rect, parent: u64) -> u64 {
    let name = wide(name);
    let class = Class { style: 0, proc, extra: [0; 2], handles: [0; 4], menu: core::ptr::null(), name: name.as_ptr() };
    RegisterClassW(&class);
    CreateWindowExW(0, name.as_ptr(), name.as_ptr(), style, area[0], area[1], area[2], area[3], parent, 0, 0, 0)
}

pub unsafe fn child(rest: &str) -> u32 {
    OTHER = rest.parse().unwrap_or(0);
    OWN = make(guest, "NyuGast", 0xcf_0000, [50, 60, 220, 180], 0);
    (*(&raw mut HEARD)).clear();
    give(OTHER, OWN, 0, "bereit\n");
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
static mut COUNT: (u32, bool) = (0, false);
#[bridge::callback]
unsafe extern "system" fn count(window: u64, _: i64) -> i32 {
    COUNT = (COUNT.0 + 1, COUNT.1 || window == OTHER);
    1
}

pub unsafe fn run() -> String {
    let mut text = String::new();
    let main = make(host, "NyuGastgeber", 0xcf_0000, [120, 110, 420, 320], 0);
    let place = make(host, "NyuPlatz", 0x5000_0000, [10, 20, 200, 150], main);
    ShowWindow(main, 4);
    let (mut own, mut made, mut startup) = ([0u16; 300], [0u64; 3], [0u64; 13]);
    let length = GetModuleFileNameW(0, own.as_mut_ptr(), 300) as usize;
    let mut line = wide(&format!("\"{}\" gast {main}", String::from_utf16_lossy(&own[..length])));
    startup[0] = 104;
    let done = crate::api::CreateProcessW(core::ptr::null(), line.as_mut_ptr(), 0, 0, 0, 0, 0, core::ptr::null(), &startup, &mut made);
    assert!(done != 0 && pump(|| OTHER != 0), "der Gast meldet sich nicht: {}", GetLastError());
    let window = OTHER;
    let take = || core::mem::take(&mut *(&raw mut HEARD));
    take();
    let ask = |what: u64| give(window, place, what, "");
    let tell = |title: &str| {
        ask(TELL);
        format!("{title}\n    beim Gastgeber: {}\n{}", seen(window), take())
    };
    let mut process = 0;
    text += &format!("fremd {} {}\n", GetWindowThreadProcessId(window, &mut process) != 0, IsWindow(window));
    text += &format!("vorher: Stil {:x} Eltern {} {}\n", GetWindowLongW(window, -16), GetParent(window), GetAncestor(window, 1) == GetDesktopWindow());
    text += &format!("Stil {:x}", SetWindowLongW(window, -16, 0x4000_0000));
    text += &format!(" {:x}\n", SetWindowLongW(window, -20, 0));
    text += &format!("Lage {}\n", SetWindowPos(window, 1, 0, 0, 0, 0, 0x13));
    text += &format!("eingehängt {}\n", SetParent(window, place) == GetDesktopWindow());
    text += &format!("Eltern {} {} außen {} {} Kind {} {} {}\n", GetParent(window) == place, GetAncestor(window, 1) == place, GetAncestor(window, 2) == main, GetAncestor(window, 3) == main,
        IsChild(place, window), IsChild(main, window), IsChild(window, place));
    EnumChildWindows(main, count, 0);
    text += &format!("aufgezählt {:?} erstes {}\n", *(&raw const COUNT), GetWindow(place, 5) == window);
    text += &tell("danach");
    ask(LISTEN);
    text += &format!("legen {}\n", SetWindowPos(window, 0, 0, 0, 200, 150, 0x14));
    text += &tell("gelegt");
    text += &format!("zeigen {}\n", ShowWindow(window, 5));
    text += &tell("gezeigt");
    ask(MOVE);
    text += &tell("vom Gast gelegt");
    SetWindowPos(main, 0, 150, 130, 0, 0, 0x15);
    text += &tell("Gastgeber bewegt");
    SetWindowPos(place, 0, 30, 40, 60, 50, 0x14);
    text += &tell("Platz bewegt");
    ShowWindow(place, 0);
    text += &tell("Platz versteckt");
    ShowWindow(place, 5);
    ask(HIDE);
    text += &tell("Gast versteckt sich");
    ask(SHOW);
    text += &tell("Gast zeigt sich");
    text += &format!("im Kreis {} {}\n", SetParent(place, window), GetLastError());
    text += &format!("fremdes zerstören {} {}\n", DestroyWindow(window), GetLastError());
    text += &format!("los {}\n", SetParent(window, 0) == place);
    text += &format!("Eltern {} {} außen {}\n", GetParent(window) == GetDesktopWindow(), GetAncestor(window, 1) == GetDesktopWindow(), GetAncestor(window, 2) == window);
    text += &format!("wieder {}\n", SetParent(window, place) == GetDesktopWindow());
    take();
    DestroyWindow(place);
    // Der Gast geht von selbst mit, aber erst, wenn sein Prozess dazu kommt.
    let gone = pump(|| IsWindow(window) == 0 && WaitForSingleObject(made[0], 0) == 0);
    text += &format!("Platz weg: {} {gone}\n{}", IsWindow(place), take());
    CloseHandle(made[1]);
    CloseHandle(made[0]);
    // Dasselbe mit einem äußeren Fenster im eigenen Prozess
    let place = make(host, "NyuPlatz", 0x5000_0000, [10, 20, 200, 150], main);
    let inner = make(host, "NyuGastgeber", 0x8000_0000, [30, 40, 90, 70], 0);
    SetWindowLongW(inner, -16, 0x4000_0000);
    text += &format!("eigenes {} {} {}\n", SetParent(inner, place) == GetDesktopWindow(), GetParent(inner) == place, GetAncestor(inner, 2) == main);
    ShowWindow(inner, 5);
    text += &format!("    {}\n", seen(inner));
    DestroyWindow(main);
    text += &format!("mit weg {} {}\n", IsWindow(place), pump(|| IsWindow(inner) == 0));
    text
}
