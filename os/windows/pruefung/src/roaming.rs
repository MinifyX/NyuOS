// SPDX-License-Identifier: GPL-2.0-or-later
//! Datenströme im Arbeitsspeicher darf jeder Thread benutzen. WebView2 nimmt so die Seiten entgegen, die ein Programm selbst liefert: Der Strom
//! entsteht im Thread des Fensters, gelesen wird er in einem anderen.
//! Auch das läuft unter Windows genauso und muss dort dasselbe ausgeben.
use crate::api::{DispatchMessageW, PeekMessageW};
use alloc::{format, string::String};
use nt::Word;

type Guid = [u8; 16];
const fn known(first: u32) -> Guid {
    let first = first.to_le_bytes();
    [first[0], first[1], first[2], first[3], 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46]
}
const UNKNOWN: Guid = known(0);
const STREAM: Guid = known(0xc);
const MARSHAL: Guid = known(3);
const AGILE: Guid = [0x94, 0x2b, 0xea, 0x94, 0xcc, 0xe9, 0xe0, 0x49, 0xc0, 0xff, 0xee, 0x64, 0xca, 0x8f, 0x5b, 0x90];

#[bridge::import]
#[link(name = "ole32", kind = "raw-dylib")]
extern "system" {
    fn CoInitializeEx(reserved: u64, kind: u32) -> u32;
    fn CoUninitialize();
    fn CreateStreamOnHGlobal(memory: u64, delete: i32, result: *mut u64) -> u32;
}
#[bridge::import]
#[link(name = "shlwapi", kind = "raw-dylib")]
extern "system" {
    #[link_ordinal(12)]
    fn SHCreateMemStream(data: *const u8, length: u32) -> u64;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateThread(security: u64, stack: u64, entry: unsafe extern "system" fn(Word) -> u32, argument: u64, flags: u32, id: *mut u32) -> u64;
    fn WaitForSingleObject(handle: u64, time: u32) -> u32;
    fn CloseHandle(handle: u64) -> i32;
    fn LoadLibraryW(name: *const u16) -> u64;
    fn GetProcAddress(library: u64, name: *const u8) -> u64;
}

unsafe fn method(object: u64, at: usize) -> *const () {
    (*(object as *const *const *const ())).add(at).read()
}
unsafe fn ask(object: u64, kind: &Guid) -> (u32, u64) {
    let mut found: Word = 0;
    let ask: unsafe extern "system" fn(Word, *const Guid, *mut Word) -> u32 = core::mem::transmute(method(object, 0));
    let status = ask(object as Word, kind, &mut found);
    (status, found as u64)
}
unsafe fn release(object: u64) {
    let release: unsafe extern "system" fn(Word) -> u32 = core::mem::transmute(method(object, 2));
    release(object as Word);
}

/// Der Verweis, was dabei herauskam, und der Strom selbst
static mut SHARED: (u64, String, u64) = (0, String::new(), 0);
#[bridge::callback]
unsafe extern "system" fn elsewhere(_: u64) -> u32 {
    let shared = &mut *(&raw mut SHARED);
    CoInitializeEx(0, 0);
    let resolve: unsafe extern "system" fn(Word, *const Guid, *mut Word) -> u32 = core::mem::transmute(method(shared.0, 3));
    let mut found: Word = 0;
    shared.1 = format!("  woanders: {:x}", resolve(shared.0 as Word, &STREAM, &mut found));
    if found != 0 {
        let read: unsafe extern "system" fn(Word, *mut u8, u32, *mut u32) -> u32 = core::mem::transmute(method(found as u64, 3));
        let (mut bytes, mut count) = ([0u8; 8], 0);
        let status = read(found, bytes.as_mut_ptr(), 8, &mut count);
        shared.1 += &format!(" derselbe {} gelesen {status:x} {count} {:?}", found as u64 == shared.2, &bytes[..count as usize]);
        release(found as u64);
    }
    CoUninitialize();
    0
}
unsafe fn look(name: &str, stream: u64, roams: bool) -> String {
    let mut text = format!("{name}\n");
    for (what, kind) in [("überall benutzbar", &AGILE), ("eigenes Verpacken", &MARSHAL)] {
        let (status, found) = ask(stream, kind);
        text += &format!("  {what}: {status:x}\n");
        if found == 0 {
            continue;
        }
        if kind == &MARSHAL {
            let class: unsafe extern "system" fn(Word, *const Guid, Word, u32, Word, u32, *mut Guid) -> u32 = core::mem::transmute(method(found, 3));
            for target in [3, 4] {
                let mut id = [0u8; 16];
                let status = class(found as Word, &STREAM, stream as Word, target, 0, 0, &mut id);
                text += &format!("    für {target}: {status:x} {:x}\n", u32::from_le_bytes([id[0], id[1], id[2], id[3]]));
            }
        }
        // Von dort muss es zurück zum selben Objekt gehen.
        let (one, other) = (ask(found, &UNKNOWN), ask(stream, &UNKNOWN));
        text += &format!("    dasselbe Objekt {}\n", one == other);
        release(one.1);
        release(other.1);
        release(found);
    }
    // Der andere gehört seinem Thread. Unter Windows reicht ein Stellvertreter die Aufrufe dorthin weiter, den gibt es in NyuOS noch nicht.
    if !roams {
        release(stream);
        return text;
    }
    let library = LoadLibraryW(crate::wide("combase.dll").as_ptr());
    let refer = GetProcAddress(library, c"RoGetAgileReference".as_ptr().cast());
    let refer: unsafe extern "system" fn(u32, *const Guid, Word, *mut Word) -> u32 = core::mem::transmute(refer as usize);
    for options in [0, 1] {
        let mut reference: Word = 0;
        let status = refer(options, &STREAM, stream as Word, &mut reference);
        text += &format!("  Verweis {options}: {status:x}\n");
        if reference == 0 {
            continue;
        }
        SHARED = (reference as u64, String::new(), stream);
        let thread = CreateThread(0, 0, elsewhere, 0, 0, core::ptr::null_mut());
        // Unter Windows kommt mancher Aufruf als Nachricht hierher zurück.
        let (mut message, mut rounds) = ([0u64; 6], 0);
        while WaitForSingleObject(thread, 1) != 0 {
            while PeekMessageW(&mut message, 0, 0, 0, 1) != 0 {
                DispatchMessageW(&message);
            }
            rounds += 1;
            assert!(rounds < 5000, "der andere Thread wartet noch");
        }
        CloseHandle(thread);
        text += &format!("{}\n", core::mem::take(&mut *(&raw mut SHARED.1)));
        release(reference as u64);
    }
    release(stream);
    text
}

pub unsafe fn run() -> String {
    let started = CoInitializeEx(0, 2);
    let mut text = format!("angefangen {}\n", started < 2);
    let bytes = *b"Seite aus dem Programm";
    text += &look("SHCreateMemStream", SHCreateMemStream(bytes.as_ptr(), bytes.len() as u32), true);
    let mut stream = 0;
    CreateStreamOnHGlobal(0, 1, &mut stream);
    text += &look("CreateStreamOnHGlobal", stream, false);
    CoUninitialize();
    text
}
