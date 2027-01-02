// SPDX-License-Identifier: GPL-2.0-or-later
//! Signs of life on connections, as Node.js orders them before it connects, and the system menu of a window that gives up its buttons later,
//! as Electron does. Runs the same on real Windows, `alive.txt` is from there.
use alloc::{format, string::String};
use nt::Word;

#[bridge::import]
#[allow(clashing_extern_declarations)]
#[link(name = "ws2_32", kind = "raw-dylib")]
extern "system" {
    fn WSAStartup(version: u16, data: *mut u8) -> i32;
    fn WSACleanup() -> i32;
    fn WSAGetLastError() -> i32;
    fn socket(family: i32, kind: i32, protocol: i32) -> Word;
    fn closesocket(s: Word) -> i32;
    fn setsockopt(s: Word, level: i32, name: i32, value: *const u8, length: i32) -> i32;
    fn getsockopt(s: Word, level: i32, name: i32, value: *mut u8, length: *mut i32) -> i32;
    fn WSAIoctl(s: Word, code: u32, input: *const u32, input_length: u32, output: *mut u32, output_length: u32, returned: *mut u32, overlapped: Word, routine: Word) -> i32;
}
#[bridge::import]
#[allow(clashing_extern_declarations)]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn CreateWindowExW(extra: u32, class: *const u16, title: *const u16, style: u32, x: i32, y: i32, width: i32, height: i32, parent: Word, menu: Word, module: Word, data: Word) -> Word;
    fn DestroyWindow(window: Word) -> i32;
    fn SetWindowLongW(window: Word, index: i32, value: i32) -> i32;
    fn GetSystemMenu(window: Word, revert: i32) -> Word;
    fn GetMenuState(menu: Word, item: u32, flags: u32) -> u32;
    fn EnableMenuItem(menu: Word, item: u32, flags: u32) -> i32;
}
const SOCKETS: i32 = 0xffff;
const TCP: i32 = 6;

unsafe fn said(result: i32) -> String {
    if result == 0 { "0".into() } else { format!("!{}", WSAGetLastError()) }
}
unsafe fn set(s: Word, level: i32, name: i32, value: u32, length: i32) -> String {
    said(setsockopt(s, level, name, (&raw const value).cast(), length))
}
unsafe fn all(s: Word) -> String {
    [(SOCKETS, 8), (TCP, 3), (TCP, 16), (TCP, 17)].into_iter().map(|(level, name)| {
        let (mut value, mut length) = (0u32, 4);
        match getsockopt(s, level, name, (&raw mut value).cast(), &mut length) {
            0 => format!(" {value}/{length}"),
            _ => format!(" !{}", WSAGetLastError()),
        }
    }).collect()
}
unsafe fn sockets() -> String {
    let mut out = String::new();
    let (stream, packets) = (socket(2, 1, 0), socket(2, 2, 0));
    out += &format!("Lebenszeichen:{}, UDP:{}\n", all(stream), all(packets));
    for (value, length) in [(1, 4), (0, 4), (2, 4), (1, 1)] {
        out += &format!("an {value}/{length}: {}{}\n", set(stream, SOCKETS, 8, value, length), all(stream));
    }
    for name in [3, 16, 17] {
        for value in [60, 1, 0, u32::MAX, 300, 255, 256] {
            out += &format!("{name} {value}: {}{}\n", set(stream, TCP, name, value, 4), all(stream));
        }
    }
    out += &format!("UDP: {} {} {}\n", set(packets, SOCKETS, 8, 1, 4), set(packets, SOCKETS, 8, 0, 4), set(packets, TCP, 3, 60, 4));
    closesocket(stream);
    let stream = socket(2, 1, 0);
    for (values, length) in [([1, 45_000, 500], 12), ([0, 1, 1], 12), ([1, 1, 1], 8), ([1, 1500, 1500], 12)] {
        let mut returned = 77;
        let result = said(WSAIoctl(stream, 0x9800_0004, values.as_ptr(), length, core::ptr::null_mut(), 0, &mut returned, 0, 0));
        out += &format!("auf einmal {values:?}: {result}{}\n", all(stream));
    }
    out += &format!("UDP: {}\n", said(WSAIoctl(packets, 0x9800_0004, [1, 1, 1].as_ptr(), 12, core::ptr::null_mut(), 0, &mut 0, 0, 0)));
    closesocket(stream);
    closesocket(packets);
    out
}
unsafe fn menus() -> String {
    const WHOLE: u32 = 0xcf_0000;
    const WITHOUT: u32 = 0xc7_0000;
    const STYLE: i32 = -16;
    let class: [u16; 7] = [83, 84, 65, 84, 73, 67, 0]; // STATIC
    let window = |style| CreateWindowExW(0, class.as_ptr(), class.as_ptr(), style, 0, 0, 200, 200, 0, 0, 0, 0);
    // Is there a menu, and can "Close" in it be chosen?
    let closes = |window| match GetSystemMenu(window, 0) {
        0 => "keins",
        menu if GetMenuState(menu, 0xf060, 0) & 3 == 0 => "schließt",
        _ => "gesperrt",
    };
    let (kept, never, late) = (window(WHOLE), window(WHOLE), window(WITHOUT));
    let mut out = format!("Systemmenü: {} {}", closes(kept), closes(late));
    SetWindowLongW(kept, STYLE, WITHOUT as i32);
    SetWindowLongW(never, STYLE, WITHOUT as i32);
    out += &format!(", ohne Knöpfe: {} {}", closes(kept), closes(never));
    EnableMenuItem(GetSystemMenu(kept, 0), 0xf060, 1);
    out += &format!(", ausgeschaltet: {}", closes(kept));
    EnableMenuItem(GetSystemMenu(kept, 0), 0xf060, 0);
    out += &format!(" {}", closes(kept));
    out += &format!(", zurück: {} {}", GetSystemMenu(kept, 1), closes(kept));
    SetWindowLongW(late, STYLE, WHOLE as i32);
    out += &format!(", später: {}\n", closes(late));
    for window in [kept, never, late] {
        DestroyWindow(window);
    }
    out
}
pub fn run() -> String {
    unsafe {
        WSAStartup(0x202, [0u8; 512].as_mut_ptr());
        let out = sockets() + &menus();
        WSACleanup();
        out
    }
}
