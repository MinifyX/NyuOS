// SPDX-License-Identifier: GPL-2.0-or-later
//! `IGlobalOptions`: Einstellungen von COM für das ganze Programm. Läuft genauso auf echtem Windows.
use alloc::{format, string::String};

type Guid = [u8; 16];
const fn system(number: u16) -> Guid {
    let number = number.to_le_bytes();
    [number[0], number[1], 0, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46]
}
#[bridge::import]
#[link(name = "ole32", kind = "raw-dylib")]
extern "system" {
    fn CoInitializeEx(reserved: u64, kind: u32) -> u32;
    fn CoUninitialize();
    fn CoCreateInstance(class: *const u8, outer: u64, context: u32, interface: *const u8, result: *mut u64) -> u32;
}
unsafe fn method<T: Copy>(object: u64, number: usize) -> T {
    core::mem::transmute_copy(&(object as usize as *const *const usize).read().add(number).read())
}

pub unsafe fn run() -> String {
    let (class, kind) = (system(0x34b), system(0x15b));
    let mut out = format!("ohne Anmeldung {:x}\n", CoCreateInstance(class.as_ptr(), 0, 1, kind.as_ptr(), &mut 0));
    CoInitializeEx(0, 0);
    let (mut object, mut other) = (0, 0);
    out += &format!("eigenes Programm {:x}\n", CoCreateInstance(class.as_ptr(), 0, 4, kind.as_ptr(), &mut object));
    out += &format!("erzeugen {:x}\n", CoCreateInstance(class.as_ptr(), 0, 23, kind.as_ptr(), &mut object));
    out += &format!("andere Schnittstelle {:x}\n", CoCreateInstance(class.as_ptr(), 0, 1, system(3).as_ptr(), &mut other));
    let this = object as usize;
    let set: unsafe extern "system" fn(usize, u32, usize) -> u32 = method(object, 3);
    let get: unsafe extern "system" fn(usize, u32, *mut usize) -> u32 = method(object, 4);
    let show = || [0, 1, 2, 4, 5, 6].into_iter().map(|what| {
        // Nummer 2 ist eine ganze Kennung.
        let mut value = [77; 6];
        let error = get(this, what, value.as_mut_ptr());
        format!("  {what}: {error:x} {}, {} Byte\n", value[0], value.iter().filter(|&&part| part != 77).count() * size_of::<usize>())
    }).collect::<String>();
    out += &show();
    for (what, value) in [(1, 3), (1, 1), (1, 0), (1, 2), (1, 1), (3, 0), (3, 1), (3, 2), (4, 1), (4, 16), (5, 0), (5, 3), (5, 1), (6, 0), (0, 0), (2, 0)] {
        out += &format!("setze {what} {value}: {:x}\n", set(this, what, value));
    }
    out += &show();
    method::<unsafe extern "system" fn(usize) -> u32>(object, 2)(this);
    CoUninitialize();
    out
}
