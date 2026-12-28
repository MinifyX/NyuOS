// SPDX-License-Identifier: GPL-2.0-or-later
//! `CUIAutomation`: Anfragen und Bedingungen anlegen. Läuft genauso auf echtem Windows, `automation.txt` ist von dort.
use alloc::{format, string::String};

#[bridge::import]
#[link(name = "ole32", kind = "raw-dylib")]
extern "system" {
    fn CoInitializeEx(reserved: u64, kind: u32) -> u32;
    fn CoUninitialize();
    fn CoCreateInstance(class: *const u8, outer: u64, context: u32, interface: *const u8, result: *mut u64) -> u32;
}
const CLASS: [u8; 16] = [0xa4, 0xdb, 0x48, 0xff, 0xef, 0x60, 0x01, 0x42, 0xaa, 0x87, 0x54, 0x10, 0x3e, 0xef, 0x59, 0x4e];
const KIND: [u8; 16] = [0x7d, 0xe5, 0xcb, 0x30, 0xd0, 0xd9, 0x2a, 0x45, 0xab, 0x13, 0x7a, 0xc5, 0xac, 0x48, 0x25, 0xee];
/// VARIANT
#[repr(C)]
struct Variant {
    kind: u16,
    gap: [u16; 3],
    value: [usize; 2],
}
type Get = unsafe extern "system" fn(usize, *mut usize) -> u32;
type Put = unsafe extern "system" fn(usize, i32) -> u32;
type Read = unsafe extern "system" fn(usize, *mut i32) -> u32;
type Join = unsafe extern "system" fn(usize, usize, usize, *mut usize) -> u32;
type Turn = unsafe extern "system" fn(usize, usize, *mut usize) -> u32;
type Property = unsafe extern "system" fn(usize, i32, Variant, *mut usize) -> u32;
unsafe fn method<T: Copy>(object: usize, number: usize) -> T {
    core::mem::transmute_copy(&(object as *const *const usize).read().add(number).read())
}
unsafe fn done(object: usize) {
    if object != 0 {
        method::<unsafe extern "system" fn(usize) -> u32>(object, 2)(object);
    }
}

pub unsafe fn run() -> String {
    CoInitializeEx(0, 0);
    let mut object = 0;
    let mut out = format!("erzeugen {:x}\n", CoCreateInstance(CLASS.as_ptr(), 0, 1, KIND.as_ptr(), &mut object));
    let it = object as usize;
    let mut request = 0;
    out += &format!("Anfrage {:x} {:x}\n", method::<Get>(it, 20)(it, core::ptr::null_mut()), method::<Get>(it, 20)(it, &mut request));
    for (name, number, values) in [("Eigenschaft", 3, [30_000, 30_011, 29_999, 0, -1]), ("Muster", 4, [10_000, 10_034, 10_040, 9_999, 0])] {
        for value in values {
            out += &format!("{name} {value}: {:x}\n", method::<Put>(request, number)(request, value));
        }
    }
    let read = |object: usize, number: usize| {
        let mut value = 77;
        let error = method::<Read>(object, number)(object, &mut value);
        format!("{error:x} {value}")
    };
    for (name, number, values) in [("Reichweite", 7, [0, 1, 4, 7, 8, 32]), ("Verbindung", 11, [0, 1, 2, -1, 5, 1])] {
        for value in values {
            out += &format!("{name} {value}: {:x} {}\n", method::<Put>(request, number)(request, value), read(request, number - 1));
        }
    }
    let mut copy = 0;
    out += &format!("Kopie {:x}", method::<Get>(request, 5)(request, &mut copy));
    out += &format!(" {} {}\n", read(copy, 6), read(copy, 10));
    let mut filter = 0;
    out += &format!("Filter {:x} {}", method::<Get>(request, 8)(request, &mut filter), filter != 0);
    out += &format!(" {:x} {:x}\n", method::<unsafe extern "system" fn(usize, usize) -> u32>(request, 9)(request, filter),
        method::<unsafe extern "system" fn(usize, usize) -> u32>(request, 9)(request, 0));
    let mut made = [0; 6];
    for (number, target) in [21, 22, 17].into_iter().zip(&mut made) {
        out += &format!("Bedingung {number}: {:x} {}\n", method::<Get>(it, number)(it, target), *target != 0);
    }
    let [one, two, ..] = made;
    out += &format!("und {:x} {:x}\n", method::<Join>(it, 25)(it, one, two, &mut made[3]), method::<Join>(it, 25)(it, one, 0, &mut made[4]));
    out += &format!("oder {:x} {:x}\n", method::<Join>(it, 28)(it, one, two, &mut made[4]), method::<Join>(it, 28)(it, 0, two, &mut made[5]));
    out += &format!("nicht {:x} {:x}\n", method::<Turn>(it, 31)(it, one, &mut made[5]), method::<Turn>(it, 31)(it, 0, &mut 0));
    for (number, kind, value) in [(30_003, 3, 50_000), (30_003, 0, 0), (30_011, 3, 1), (30_011, 0, 0), (99, 3, 1), (30_010, 11, 1), (30_010, 3, 1)] {
        let mut condition = 0;
        let error = method::<Property>(it, 23)(it, number, Variant { kind, gap: [0; 3], value: [value, 0] }, &mut condition);
        out += &format!("Eigenschaft {number} mit Art {kind}: {error:x} {}\n", condition != 0);
        done(condition);
    }
    for number in [14, 15, 16] {
        let mut walker = 0;
        out += &format!("Weg {number}: {:x} {}\n", method::<Get>(it, number)(it, &mut walker), walker != 0);
        done(walker);
    }
    let mut found = 5;
    out += &format!("kein Fenster {:x} {found}\n", method::<Turn>(it, 6)(it, 0x123_4567, &mut found));
    made.into_iter().chain([filter, copy, request, it]).for_each(|object| done(object));
    CoUninitialize();
    out
}
