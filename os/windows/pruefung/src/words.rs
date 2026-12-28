// SPDX-License-Identifier: GPL-2.0-or-later
//! Texte und Adressen aus ntdll. Läuft genauso auf echtem Windows, `words.txt` ist von dort.
use alloc::{format, string::String, vec::Vec};
use core::ptr::null_mut;

#[bridge::import]
#[link(name = "ntdll", kind = "raw-dylib")]
extern "system" {
    fn RtlInitString(target: *mut Bytes, text: *const u8);
    fn RtlCompareString(one: *const Bytes, two: *const Bytes, fold: u8) -> i32;
    fn RtlEqualString(one: *const Bytes, two: *const Bytes, fold: u8) -> u8;
    fn RtlUpperString(target: *mut Bytes, from: *const Bytes);
    fn RtlUpcaseUnicodeChar(unit: u16) -> u16;
    fn RtlAnsiCharToUnicodeChar(text: *mut *const u8) -> u16;
    fn RtlMultiByteToUnicodeN(target: *mut u16, room: u32, written: *mut u32, from: *const u8, length: u32) -> u32;
    fn RtlUnicodeToMultiByteN(target: *mut u8, room: u32, written: *mut u32, from: *const u16, length: u32) -> u32;
    fn RtlMultiByteToUnicodeSize(size: *mut u32, from: *const u8, length: u32) -> u32;
    fn RtlUnicodeToMultiByteSize(size: *mut u32, from: *const u16, length: u32) -> u32;
    fn RtlIpv4AddressToStringA(address: *const [u8; 4], text: *mut u8) -> *mut u8;
    fn RtlIpv4AddressToStringW(address: *const [u8; 4], text: *mut u16) -> *mut u16;
    fn RtlIpv4AddressToStringExA(address: *const [u8; 4], port: u16, text: *mut u8, size: *mut u32) -> u32;
    fn RtlIpv4StringToAddressA(text: *const u8, strict: u8, end: *mut *const u8, address: *mut [u8; 4]) -> u32;
    fn RtlIpv4StringToAddressExA(text: *const u8, strict: u8, address: *mut [u8; 4], port: *mut u16) -> u32;
    fn RtlIpv6AddressToStringA(address: *const [u8; 16], text: *mut u8) -> *mut u8;
    fn RtlIpv6AddressToStringExA(address: *const [u8; 16], scope: u32, port: u16, text: *mut u8, size: *mut u32) -> u32;
    fn RtlIpv6StringToAddressA(text: *const u8, end: *mut *const u8, address: *mut [u8; 16]) -> u32;
    fn RtlIpv6StringToAddressExA(text: *const u8, address: *mut [u8; 16], scope: *mut u32, port: *mut u16) -> u32;
}
/// STRING
#[repr(C)]
struct Bytes {
    length: u16,
    room: u16,
    start: *const u8,
}
fn bytes(text: &[u8]) -> Bytes {
    Bytes { length: text.len() as u16, room: text.len() as u16, start: text.as_ptr() }
}
fn show(bytes: &[u8]) -> String {
    bytes.iter().take_while(|&&byte| byte != 0).map(|&byte| char::from(byte)).collect()
}

pub unsafe fn run() -> String {
    let mut out = String::from("Vergleich:");
    for (one, two) in [("abc", "abd"), ("abc", "ABC"), ("abc", "abcd"), ("", "a"), ("", ""), ("Z", "a"), ("_", "a")] {
        let (one, two) = (bytes(one.as_bytes()), bytes(two.as_bytes()));
        let [plain, fold] = [0, 1].map(|fold| (RtlCompareString(&one, &two, fold).signum(), RtlEqualString(&one, &two, fold)));
        out += &format!(" {plain:?} {fold:?}");
    }
    let mut text = Bytes { length: 9, room: 9, start: null_mut() };
    RtlInitString(&mut text, c"wort".as_ptr().cast());
    out += &format!("\nAnfang {} {}", text.length, text.room);
    RtlInitString(&mut text, null_mut());
    out += &format!(" leer {} {}", text.length, text.room);
    let mut place = [b'x'; 6];
    let mut target = Bytes { length: 1, room: 3, start: place.as_mut_ptr() };
    RtlUpperString(&mut target, &bytes(b"aBc-z"));
    out += &format!(" groß {} {:?}", target.length, show(&place));
    out += &format!(" {:?}", [0x61, 0x7b, 0xe4, 0xff, 0xdf, 0x3b1, 0x131].map(|unit| RtlUpcaseUnicodeChar(unit)));
    let start = c"ab".as_ptr().cast::<u8>();
    let mut at = start;
    out += &format!(" einzeln {}", RtlAnsiCharToUnicodeChar(&mut at));
    out += &format!(" {}\nUmrechnen:", at.offset_from(start));
    for room in [0u32, 1, 2, 3, 4, 6, 20] {
        let (mut wide, mut narrow, mut one, mut two) = ([7u16; 5], [7u8; 5], 99, 99);
        let status = [RtlMultiByteToUnicodeN(wide.as_mut_ptr(), room, &mut one, b"abc".as_ptr(), 3),
            RtlUnicodeToMultiByteN(narrow.as_mut_ptr(), room, &mut two, [97u16, 98, 99].as_ptr(), 6)];
        out += &format!(" {room}: {status:x?} {one} {two} {wide:?} {narrow:?}");
    }
    let mut sizes = [0; 2];
    RtlMultiByteToUnicodeSize(&mut sizes[0], b"abc".as_ptr(), 3);
    RtlUnicodeToMultiByteSize(&mut sizes[1], [97u16, 98, 99].as_ptr(), 6);
    out += &format!(" Größen {sizes:?}\n");

    let (mut place, mut wide) = ([b'x'; 70], [7u16; 16]);
    let mut size;
    let end = RtlIpv4AddressToStringA(&[192, 0, 2, 1], place.as_mut_ptr());
    out += &format!("IPv4 {} {}", show(&place), end.offset_from(place.as_ptr()));
    let end = RtlIpv4AddressToStringW(&[0, 10, 255, 9], wide.as_mut_ptr());
    out += &format!(" {} {}", String::from_utf16_lossy(&wide[..8]), end.offset_from(wide.as_ptr()));
    for (port, room) in [(0u16, 70), (80, 70), (80, 13), (80, 12)] {
        size = room;
        let status = RtlIpv4AddressToStringExA(&[192, 0, 2, 1], port.to_be(), place.as_mut_ptr(), &mut size);
        out += &format!(" {status:x} {size} {}", if status == 0 { show(&place) } else { String::new() });
    }
    out.push('\n');
    for text in ["192.0.2.1", "1.2.3", "1.2", "7", "1.2.3.4.5", "1.2.3.256", "0x10.010.1.2", "1.2.3.4 ", "1.2.3.4x", "1..2.3", "", "a", " 1.2.3.4", "1.2.3.", "4294967296",
        "192.0.2.1:80", "192.0.2.1:0", "192.0.2.1:99999", "192.0.2.1:", "192.0.2.1:0x50", "1.2.70000", "01.2.3.4", "1.2.3.00", ".1", "0x", "08.1.1.1", "1.2.3.4:010", "1.2.3.4:80x", "0", "0xg", "1.2.3.4:08"] {
        let start: Vec<u8> = text.bytes().chain([0]).collect();
        out += &format!("{text:?}:");
        for strict in [0, 1] {
            let (mut address, mut end, mut port) = ([9u8; 4], start.as_ptr(), 7);
            let status = RtlIpv4StringToAddressA(start.as_ptr(), strict, &mut end, &mut address);
            out += &format!(" {status:x} {} {:?}", end.offset_from(start.as_ptr()), if status == 0 { &address[..] } else { &[] });
            let status = RtlIpv4StringToAddressExA(start.as_ptr(), strict, &mut address, &mut port);
            out += &format!(" {status:x} {}", if status == 0 { u16::from_be(port) } else { 0 });
        }
        out.push('\n');
    }
    let parts = |parts: [u16; 8]| {
        let mut address = [0u8; 16];
        for (i, part) in parts.into_iter().enumerate() { address[2 * i..2 * i + 2].copy_from_slice(&part.to_be_bytes()) }
        address
    };
    for address in [[0; 8], [0, 0, 0, 0, 0, 0, 0, 1], [0x2001, 0xdb8, 0, 0, 1, 0, 0, 1], [0x2001, 0xdb8, 0, 1, 1, 1, 1, 1], [0x2001, 0xdb8, 0, 0, 0, 0, 0, 0],
        [0, 0, 0, 0, 0, 0xffff, 0xc000, 0x201], [0, 0, 0, 0, 0, 0, 0xc000, 0x201], [0, 0, 0, 0, 0, 0, 0, 0x201], [0, 0, 0, 0, 0xffff, 0, 0xc000, 0x201], [0xfe80, 0, 0, 0, 0, 0x5efe, 0xc000, 0x201],
        [0xfe80, 0, 0, 0, 0x200, 0x5efe, 0xc000, 0x201], [1, 2, 3, 4, 5, 6, 7, 0xabcd], [0, 2, 0, 4, 0, 6, 0, 8], [0, 0, 3, 0, 0, 0, 7, 8], [0, 0, 0, 0, 0, 1, 0xc000, 0x201]] {
        let address = parts(address);
        let end = RtlIpv6AddressToStringA(&address, place.as_mut_ptr());
        out += &format!("{} {}, ", show(&place), end.offset_from(place.as_ptr()));
    }
    out.push('\n');
    for (scope, port) in [(0, 0u16), (5, 0), (0, 443), (5, 443)] {
        size = 70;
        let status = RtlIpv6AddressToStringExA(&parts([0xfe80, 0, 0, 0, 0, 0, 0, 1]), scope, port.to_be(), place.as_mut_ptr(), &mut size);
        out += &format!("{status:x} {size} {}, ", show(&place));
    }
    size = 5;
    out += &format!("{:x} {size}\n", RtlIpv6AddressToStringExA(&parts([0xfe80, 0, 0, 0, 0, 0, 0, 1]), 0, 0, place.as_mut_ptr(), &mut size));
    for text in ["::", "::1", "2001:db8::1", "1:2:3:4:5:6:7:8", "1:2:3:4:5:6:7:8:9", "1::2::3", "::192.0.2.1", "::ffff:192.0.2.1", "1:2:3:4:5:6:7", "12345::", "::g", "", ":1", "1:",
        "::1 ", "[::1]", "[::1]:80", "fe80::1%5", "[fe80::1%5]:443", "1:2:3:4:5:6:7::", "::2:3:4:5:6:7:8", "0:0:0:0:0:0:192.0.2.1", "::1.2.3", "::ABCD", "[::1", "::1%", "[::1]:", "::12345", "::1:2:3:4:5:6:7:8", "1::3:4:5:6:7:8:9", "1::2:", "1:2:3:4:5:6:7:1.2.3.4", "::1:01.2.3.4", "1::1.2.3.4.5",
        "[::1]:0", "[::1]:0x50", "[::1]:99999", "::1%4294967296", "::1%0x5", "[::1]x", "::%3", "::001", "::00001", "1:::2"] {
        let start: Vec<u8> = text.bytes().chain([0]).collect();
        let (mut address, mut end, mut scope, mut port) = ([9u8; 16], start.as_ptr(), 7, 7);
        let status = RtlIpv6StringToAddressA(start.as_ptr(), &mut end, &mut address);
        let whole = |address: [u8; 16]| address.iter().map(|byte| format!("{byte:02x}")).collect::<String>();
        out += &format!("{text:?}: {status:x} {} {}", end.offset_from(start.as_ptr()), if status == 0 { whole(address) } else { String::new() });
        let status = RtlIpv6StringToAddressExA(start.as_ptr(), &mut address, &mut scope, &mut port);
        out += &format!(" {status:x} {}\n", if status == 0 { format!("{scope} {}", u16::from_be(port)) } else { String::new() });
    }
    out
}
