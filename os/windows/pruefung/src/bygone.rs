// SPDX-License-Identifier: GPL-2.0-or-later
//! Alte Funktionen aus user32, nach denen Wines Tests fragen. Läuft genauso auf echtem Windows, `bygone.txt` ist von dort.
use alloc::{format, string::String, vec::Vec};

#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn CreateWindowExW(more: u32, class: *const u16, title: *const u16, style: u32, x: i32, y: i32, width: i32, height: i32,
        parent: u64, menu: u64, module: u64, value: u64) -> u64;
    fn DestroyWindow(window: u64) -> i32;
    fn RegisterClassExW(class: *const Class) -> u16;
    fn DefWindowProcW(window: u64, message: u32, first: u64, second: i64) -> i64;
    fn GetWindowWord(window: u64, index: i32) -> u16;
    fn SetWindowWord(window: u64, index: i32, value: u16) -> u16;
    fn SetClassWord(window: u64, index: i32, value: u16) -> u16;
    fn GetClassWord(window: u64, index: i32) -> u16;
    fn RealGetWindowClassW(window: u64, buffer: *mut u16, size: u32) -> u32;
    fn RealGetWindowClassA(window: u64, buffer: *mut u8, size: u32) -> u32;
    fn SubtractRect(target: *mut [i32; 4], from: *const [i32; 4], other: *const [i32; 4]) -> i32;
    fn PackDDElParam(message: u32, low: nt::Word, high: nt::Word) -> i64;
    fn UnpackDDElParam(message: u32, packed: i64, low: *mut nt::Word, high: *mut nt::Word) -> i32;
    fn FreeDDElParam(message: u32, packed: i64) -> i32;
    fn ReuseDDElParam(packed: i64, old: u32, new: u32, low: nt::Word, high: nt::Word) -> i64;
    fn CreateIcon(module: u64, width: i32, height: i32, planes: u8, bits: u8, mask: *const u8, color: *const u8) -> u64;
    fn CreateCursor(module: u64, x: i32, y: i32, width: i32, height: i32, mask: *const u8, color: *const u8) -> u64;
    fn GetIconInfo(icon: u64, info: *mut IconInfo) -> i32;
    fn DestroyIcon(icon: u64) -> i32;
    fn DrawIconEx(dc: u64, x: i32, y: i32, icon: u64, width: i32, height: i32, step: u32, brush: u64, flags: u32) -> i32;
    fn LookupIconIdFromDirectory(bytes: *const u8, icon: i32) -> i32;
    fn LookupIconIdFromDirectoryEx(bytes: *const u8, icon: i32, width: i32, height: i32, flags: u32) -> i32;
    fn CharToOemW(from: *const u16, to: *mut u8) -> i32;
    fn OemToCharW(from: *const u8, to: *mut u16) -> i32;
    fn CharToOemBuffW(from: *const u16, to: *mut u8, count: u32) -> i32;
    fn OemToCharBuffW(from: *const u8, to: *mut u16, count: u32) -> i32;
    fn CharToOemBuffA(from: *const u8, to: *mut u8, count: u32) -> i32;
    fn OemToCharBuffA(from: *const u8, to: *mut u8, count: u32) -> i32;
    fn CreateAcceleratorTableW(keys: *const [u16; 3], count: i32) -> u64;
    fn CopyAcceleratorTableA(table: u64, keys: *mut [u16; 3], count: i32) -> i32;
    fn DestroyAcceleratorTable(table: u64) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
}
#[repr(C)]
struct Class {
    size: u32,
    style: u32,
    proc: unsafe extern "system" fn(nt::Word, u32, nt::Word, nt::SignedWord) -> nt::SignedWord,
    extra: i32,
    own: i32,
    instance: nt::Word,
    icon: nt::Word,
    cursor: nt::Word,
    background: nt::Word,
    menu: nt::Word,
    name: *const u16,
    small: nt::Word,
}
#[repr(C)]
struct IconInfo {
    icon: i32,
    hot: [u32; 2],
    mask: nt::Word,
    color: nt::Word,
}
#[bridge::callback]
unsafe extern "system" fn proc(window: u64, message: u32, first: u64, second: i64) -> i64 {
    DefWindowProcW(window, message, first, second)
}
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
unsafe fn word(value: u16) -> String {
    let error = GetLastError();
    SetLastError(0);
    format!("{value:x}/{error}")
}

#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn CreateCompatibleDC(dc: u64) -> u64;
    fn DeleteDC(dc: u64) -> i32;
    fn CreateDIBSection(dc: u64, info: *const u8, usage: u32, bits: *mut *mut u32, section: u64, offset: u32) -> u64;
    fn SelectObject(dc: u64, object: u64) -> u64;
    fn DeleteObject(object: u64) -> i32;
}
/// Ein Symbol aus 32 Bit je Punkt auf Weiß: rot, halb rot und gar nicht. `tauri` und `winit` reichen dazu eine Maske, die keine ist.
unsafe fn colored() -> String {
    let (dc, mut place) = (CreateCompatibleDC(0), core::ptr::null_mut());
    let bitmap = CreateDIBSection(dc, [40, 16, -16i32 as u32, 1 | 32 << 16, 0, 0, 0, 0, 0, 0, 0].as_ptr().cast(), 0, &mut place, 0, 0);
    let old = SelectObject(dc, bitmap);
    let mut out = String::new();
    for (name, alphas, mask) in [("mit eigener", [0xffu32, 0x80, 0], 0x5au8), ("ohne eigene", [0; 3], 0), ("ganz durchsichtig", [0; 3], 0xff)] {
        let color = if mask == 0xff { 0 } else { 0xff_0000 };
        let pixels: Vec<u32> = (0..256).map(|at| match at % 16 { 0..=4 => alphas[0] << 24 | color, 5..=9 => alphas[1] << 24 | color, _ => alphas[2] << 24 | color }).collect();
        let icon = CreateIcon(0, 16, 16, 1, 32, [mask; 256].as_ptr(), pixels.as_ptr().cast());
        place.cast::<[u32; 256]>().write([0xff_ffff; 256]);
        out += &format!("Durchsichtigkeit {name}: {}", DrawIconEx(dc, 0, 0, icon, 16, 16, 0, 0, 3));
        // Beim Mischen darf sich die letzte Stelle unterscheiden.
        for at in [2, 7, 12, 242, 247, 252] {
            out += &format!(" {:06x}", place.add(at).read() & 0xf0_f0f0);
        }
        out += "\n";
        DestroyIcon(icon);
    }
    SelectObject(dc, old);
    DeleteObject(bitmap);
    DeleteDC(dc);
    out
}
pub unsafe fn run() -> String {
    let (mut out, name) = (String::new(), wide("nyu_wort"));
    let class = Class { size: size_of::<Class>() as u32, style: 0, proc, extra: 6, own: 10, instance: 0, icon: 0, cursor: 0, background: 0,
        menu: 0, name: name.as_ptr(), small: 0 };
    RegisterClassExW(&class);
    let window = CreateWindowExW(0, name.as_ptr(), name.as_ptr(), 0, 0, 0, 90, 90, 0, 0, 0, 0);
    SetLastError(0);
    out += "Wörter:";
    for (index, value) in [(0, 0x1234), (4, 0x5678), (5, 9), (6, 7), (-1, 1), (-16, 1), (-12, 2), (-4, 3), (-8, 0), (-6, 0), (-21, 5)] {
        out += &format!(" {index}: {}", word(SetWindowWord(window, index, value)));
        out += &format!(" {}", word(GetWindowWord(window, index)));
    }
    out += &format!(" ohne: {} {}\nKlasse:", word(GetWindowWord(0x7770, 0)), word(SetWindowWord(0x7770, 0, 1)));
    for (index, value) in [(0, 0x1234), (8, 0x5678), (9, 1), (10, 7), (-32, 1), (-26, 1), (-1, 1)] {
        out += &format!(" {index}: {}", word(SetClassWord(window, index, value)));
        // Die Nummer der Klasse ist jedes Mal eine andere.
        let now = GetClassWord(window, index);
        out += &format!(" {}", word(if index == -32 { (now >= 0xc000).into() } else { now }));
    }
    let (mut text, mut bytes) = ([7u16; 12], [7u8; 12]);
    out += &format!("\nName: {} {text:?}", RealGetWindowClassW(window, text.as_mut_ptr(), 12));
    out += &format!(" {} {text:?}", RealGetWindowClassW(window, text.as_mut_ptr(), 4));
    out += &format!(" {} {bytes:?}", RealGetWindowClassA(window, bytes.as_mut_ptr(), 4));
    SetLastError(0);
    out += &format!(" ohne: {} {}\n", RealGetWindowClassW(0x7770, text.as_mut_ptr(), 12), GetLastError());
    DestroyWindow(window);

    out += "Ohne Teil:";
    let whole = [10, 10, 50, 50];
    for other in [[0, 0, 20, 60], [30, 0, 60, 60], [0, 0, 60, 20], [0, 30, 60, 60], [20, 20, 30, 30], [0, 0, 60, 60], [60, 60, 70, 70],
        [20, 0, 30, 60], [30, 30, 30, 30], [0, 0, 20, 40]] {
        let mut left = [1; 4];
        out += &format!(" {} {left:?}", SubtractRect(&mut left, &whole, &other));
    }
    let mut left = [1; 4];
    out += &format!(" leer {} {left:?}\n", SubtractRect(&mut left, &[5, 5, 5, 9], &whole));

    out += "DDE:";
    for message in [0x3e0, 0x3e1, 0x3e2, 0x3e3, 0x3e4, 0x3e5, 0x3e6, 0x3e7, 0x3e8, 0x400] {
        let packed = PackDDElParam(message, 0x1_2345u32 as nt::Word, 0x6_789au32 as nt::Word);
        let (mut low, mut high) = (0x77, 0x88);
        let answer = UnpackDDElParam(message, packed, &mut low, &mut high);
        let small = if (0..=0xffff_ffff).contains(&packed) && !matches!(message, 0x3e2 | 0x3e4 | 0x3e5 | 0x3e7) { packed } else { -1 };
        out += &format!(" {message:x}: {small:x} {answer} {low:x} {high:x} {}", FreeDDElParam(message, packed));
    }
    let packed = PackDDElParam(0x3e7, 1, 2);
    let again = ReuseDDElParam(packed, 0x3e7, 0x3e4, 3, 0x1_0004u32 as nt::Word);
    let (mut low, mut high) = (0, 0);
    UnpackDDElParam(0x3e4, again, &mut low, &mut high);
    out += &format!(" gleich {} {low:x} {high:x}", packed == again);
    out += &format!(" zu {:x} von {}\n", ReuseDDElParam(again, 0x3e4, 0x3e3, 5, 6), ReuseDDElParam(0x8_0007, 0x3e1, 0x3e7, 1, 2) != 0);

    let bits = [0xa5u8; 128];
    for icon in [CreateIcon(0, 16, 16, 1, 1, bits.as_ptr(), bits.as_ptr()), CreateCursor(0, 3, 5, 32, 32, bits.as_ptr(), bits.as_ptr())] {
        let mut info = IconInfo { icon: 7, hot: [9; 2], mask: 0, color: 0 };
        let answer = GetIconInfo(icon, &mut info);
        out += &format!("Symbol {answer} {} {:?} {}; ", info.icon, info.hot, info.mask != 0);
        DestroyIcon(icon);
    }
    // Verzeichnis mit drei Größen: Breite, Höhe, Farben, 0, Ebenen, Bits, Größe, Nummer
    let mut place = alloc::vec![0u8, 0, 1, 0, 4, 0];
    for (side, bits, number) in [(16u8, 32u8, 1u8), (32, 8, 2), (32, 32, 3), (48, 32, 4)] {
        place.extend([side, side, 0, 0, 1, 0, bits, 0, 100, 0, 0, 0, number, 0]);
    }
    out += &format!("Auswahl {}", LookupIconIdFromDirectory(place.as_ptr(), 1));
    for side in [0, 16, 20, 24, 30, 32, 40, 48, 64, 256] {
        out += &format!(" {side}: {} {}", LookupIconIdFromDirectoryEx(place.as_ptr(), 1, side, side, 0),
            LookupIconIdFromDirectoryEx(place.as_ptr(), 1, side, side, 0x40));
    }
    out += &format!(" falsch {}\n", LookupIconIdFromDirectory(place.as_ptr(), 0));

    let (mut bytes, mut text) = ([7u8; 6], [7u16; 6]);
    out += &format!("Zeichen {} {bytes:?}", CharToOemW(wide("abc").as_ptr(), bytes.as_mut_ptr()));
    out += &format!(" {} {text:?}", OemToCharW(b"xyz\0".as_ptr(), text.as_mut_ptr()));
    out += &format!(" {} {bytes:?}", CharToOemBuffW(wide("defgh").as_ptr(), bytes.as_mut_ptr(), 2));
    out += &format!(" {} {text:?}", OemToCharBuffW(b"uvw\0".as_ptr(), text.as_mut_ptr(), 2));
    out += &format!(" {} {bytes:?}", CharToOemBuffA(b"ijk".as_ptr(), bytes.as_mut_ptr(), 3));
    out += &format!(" {} {bytes:?}\n", OemToCharBuffA(b"lm".as_ptr(), bytes.as_mut_ptr(), 1));

    let table = CreateAcceleratorTableW([[1, 0x41, 7], [0, 0x62, 8]].as_ptr(), 2);
    let mut keys = [[9; 3]; 3];
    out += &format!("Tasten {}", CopyAcceleratorTableA(table, core::ptr::null_mut(), 0));
    out += &format!(" {} {keys:?}\n", CopyAcceleratorTableA(table, keys.as_mut_ptr(), 3));
    DestroyAcceleratorTable(table);
    out + &colored()
}
