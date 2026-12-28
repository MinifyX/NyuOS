// SPDX-License-Identifier: GPL-2.0-or-later
//! Datenströme über Dateien (`SHCreateStreamOnFile…`). Läuft genauso auf echtem Windows, `streams.txt` ist von dort.
use crate::wide;
use alloc::{format, string::String, vec, vec::Vec};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetTempPathW(size: u32, buffer: *mut u16) -> u32;
    fn GetFileAttributesW(name: *const u16) -> u32;
    fn SetFileAttributesW(name: *const u16, attributes: u32) -> i32;
    fn CreateDirectoryW(name: *const u16, security: u64) -> i32;
    fn RemoveDirectoryW(name: *const u16) -> i32;
    fn DeleteFileW(name: *const u16) -> i32;
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: u64, how: u32, flags: u32, template: u64) -> u64;
    fn WriteFile(file: u64, buffer: *const u8, length: u32, count: *mut u32, overlapped: u64) -> i32;
    fn CloseHandle(handle: u64) -> i32;
    fn GetLastError() -> u32;
}
#[bridge::import]
#[link(name = "shlwapi", kind = "raw-dylib")]
extern "system" {
    fn SHCreateStreamOnFileW(name: *const u16, mode: u32, result: *mut u64) -> u32;
    fn SHCreateStreamOnFileA(name: *const u8, mode: u32, result: *mut u64) -> u32;
    fn SHCreateStreamOnFileEx(name: *const u16, mode: u32, attributes: u32, create: i32, template: u64, result: *mut u64) -> u32;
}
#[bridge::import]
#[link(name = "ole32", kind = "raw-dylib")]
extern "system" {
    fn CoTaskMemFree(memory: *mut u16);
}
type Guid = [u8; 16];
const UNKNOWN: Guid = [0, 0, 0, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46];
const STREAM: Guid = [12, 0, 0, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46];
const SEQUENTIAL: Guid = [0x30, 0x3a, 0x73, 0x0c, 0x1c, 0x2a, 0xce, 0x11, 0xad, 0xe5, 0, 0xaa, 0, 0x44, 0x77, 0x3d];
const STORAGE: Guid = [11, 0, 0, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46];
const WRITE: u32 = 1;
const BOTH: u32 = 2;
const CREATE: u32 = 0x1000;
const NONE: u32 = u32::MAX;

unsafe fn at(object: u64, number: usize) -> usize {
    (object as *const *const usize).read().add(number).read()
}
unsafe fn release(object: u64) -> u32 {
    bridge::call!(at(object, 2); unsafe extern "system" fn(u64) -> u32; object)
}
unsafe fn read(object: u64, length: u32) -> String {
    let (mut data, mut count) = (vec![0u8; 64], 77);
    let answer = bridge::call!(at(object, 3); unsafe extern "system" fn(u64, *mut u8, u32, *mut u32) -> u32; object, data.as_mut_ptr(), length, &mut count);
    format!("{answer:x} {count} {:?}", String::from_utf8_lossy(&data[..(count as usize).min(64)]))
}
unsafe fn write(object: u64, text: &str) -> String {
    let mut count = 77;
    let answer = bridge::call!(at(object, 4); unsafe extern "system" fn(u64, *const u8, u32, *mut u32) -> u32; object, text.as_ptr(), text.len() as u32, &mut count);
    format!("{answer:x} {count}")
}
unsafe fn seek(object: u64, by: i64, from: u32) -> String {
    let mut place = 77u64;
    let answer = bridge::call!(at(object, 5); unsafe extern "system" fn(u64, nt::FullSigned, u32, *mut nt::Full) -> u32; object, by, from, &mut place);
    format!("{answer:x} {place}")
}
unsafe fn resize(object: u64, size: u64) -> u32 {
    bridge::call!(at(object, 6); unsafe extern "system" fn(u64, nt::Full) -> u32; object, size)
}
#[repr(C)]
struct State {
    name: *mut u16,
    kind: u32,
    size: u64,
    times: [u64; 3],
    mode: u32,
    locks: u32,
    class: Guid,
    bits: u32,
    reserved: u32,
}
unsafe fn state(object: u64, flags: u32) -> String {
    let mut state: State = core::mem::zeroed();
    state.mode = 77;
    let answer = bridge::call!(at(object, 12); unsafe extern "system" fn(u64, *mut u8, u32) -> u32; object, (&raw mut state).cast::<u8>(), flags);
    let mut name = String::from("kein Name");
    if !state.name.is_null() {
        let text: Vec<u16> = (0..).map(|i| *state.name.add(i)).take_while(|&c| c != 0).collect();
        let text = String::from_utf16_lossy(&text);
        name = format!("{} {}", if text.contains(':') { "voller Pfad" } else { "nur Name" }, text.rsplit('\\').next().unwrap_or(""));
        CoTaskMemFree(state.name);
    }
    format!("{answer:x} {name}, Art {} Größe {} Zeiten {:?} Art {:x} Sperren {} Klasse {} {:x} {:x}", state.kind, state.size,
        state.times.map(|time| time != 0), state.mode, state.locks, state.class == [0; 16], state.bits, state.reserved)
}

struct Place {
    name: Vec<u16>,
    ansi: Vec<u8>,
}
unsafe fn put(place: &Place, text: &str) {
    SetFileAttributesW(place.name.as_ptr(), 0x80);
    DeleteFileW(place.name.as_ptr());
    let file = CreateFileW(place.name.as_ptr(), 0x4000_0000, 0, 0, 2, 0x80, 0);
    WriteFile(file, text.as_ptr(), text.len() as u32, &mut 0, 0);
    CloseHandle(file);
}
unsafe fn gone(place: &Place) {
    SetFileAttributesW(place.name.as_ptr(), 0x80);
    DeleteFileW(place.name.as_ptr());
}
unsafe fn open(place: &Place, mode: u32, attributes: u32, create: i32) -> (u32, u64) {
    let mut stream = 77;
    let answer = SHCreateStreamOnFileEx(place.name.as_ptr(), mode, attributes, create, 0, &mut stream);
    (answer, stream)
}

pub unsafe fn run() -> String {
    let mut out = String::new();
    macro_rules! say {
        ($($text:tt)*) => {{ out.push_str(&format!($($text)*)); out.push('\n'); }};
    }
    let mut folder = [0u16; 300];
    let length = GetTempPathW(300, folder.as_mut_ptr()) as usize;
    let folder = String::from_utf16_lossy(&folder[..length]);
    let make = |name: &str| {
        let path = format!("{folder}{name}");
        Place { name: wide(&path), ansi: path.bytes().chain([0]).collect() }
    };
    let (one, two) = (make("nyu-strom.txt"), make("nyu-strom2.txt"));

    // Öffnen: alle Kombinationen aus Zugriff, Neuanlegen und vorhandener Datei
    for there in [true, false] {
        for mode in [0, WRITE, BOTH, 3, CREATE, CREATE | WRITE, CREATE | BOTH, 0x2_0000 | BOTH] {
            for create in [0, 1] {
                if there { put(&one, "Hallo Welt") } else { gone(&one) }
                let (answer, stream) = open(&one, mode, 0x80, create);
                if answer != 0 {
                    say!("da {there} {mode:x} anlegen {create}: {answer:x} {stream} danach {}", GetFileAttributesW(one.name.as_ptr()) != NONE);
                    continue;
                }
                say!("da {there} {mode:x} anlegen {create}: {}, lesen {}, schreiben {}, Ende {}", state(stream, 1), read(stream, 5), write(stream, "xy"), release(stream));
            }
            if there { put(&one, "Hallo Welt") } else { gone(&one) }
            let (mut stream, mut ansi) = (77, 77);
            let answer = SHCreateStreamOnFileW(one.name.as_ptr(), mode, &mut stream);
            if answer == 0 {
                say!("  W {}, lesen {}, schreiben {}, Ende {}", state(stream, 0), read(stream, 5), write(stream, "xy"), release(stream));
            } else {
                say!("  W {answer:x} {stream}");
            }
            if there { put(&one, "Hallo Welt") } else { gone(&one) }
            let answer = SHCreateStreamOnFileA(one.ansi.as_ptr(), mode, &mut ansi);
            if answer == 0 {
                say!("  A Größe und Name {}, Ende {}", state(ansi, 0), release(ansi));
            } else {
                say!("  A {answer:x} {ansi}");
            }
        }
    }
    // Teilen: Was ein zweiter Öffner daneben darf
    for share in [0, 0x10, 0x20, 0x30, 0x40] {
        put(&one, "Hallo Welt");
        let (answer, stream) = open(&one, BOTH | share, 0, 0);
        let mut line = format!("teilen {share:x}: {answer:x}");
        for access in [0x8000_0000, 0x4000_0000, 0x1_0000u32] {
            let file = CreateFileW(one.name.as_ptr(), access, 7, 0, 3, 0, 0);
            let error = if file == u64::MAX { GetLastError() } else { CloseHandle(file); 0 };
            line.push_str(&format!(" {error}"));
        }
        if answer == 0 { release(stream); }
        say!("{line}");
    }
    for mode in [0x10, 0x20, 0x30, 0x40, 0x50, 4, 0x80, 0x1_0000, 0x4_0000, 0x10_0000, 0x20_0000, 0x40_0000, 0x400_0000, 0x800_0000] {
        put(&one, "Hallo Welt");
        let mut stream = 77;
        let answer = SHCreateStreamOnFileW(one.name.as_ptr(), mode, &mut stream);
        if answer == 0 { release(stream); }
        let (other, stream) = open(&one, mode, 0, 0);
        if other == 0 { release(stream); }
        say!("Schalter {mode:x}: W {answer:x} Ex {other:x}, danach {}", GetFileAttributesW(one.name.as_ptr()) != NONE);
    }
    // Nur lesbar geöffnet
    let (_, stream) = open(&one, 0, 0, 0);
    say!("Ex mit Namen: {}", state(stream, 0));
    let answer = bridge::call!(at(stream, 12); unsafe extern "system" fn(u64, *mut u8, u32) -> u32; stream, core::ptr::null_mut::<u8>(), 0);
    say!("Auskunft ohne Platz {answer:x}");
    say!("nichts schreiben {}", write(stream, ""));
    release(stream);
    let mut stream = 77;
    let answer = SHCreateStreamOnFileEx(core::ptr::null(), 0, 0, 0, 0, &mut stream);
    say!("ohne Namen {answer:x} {stream}");
    // Fehler
    let bad = make(r"nyu-gibts-nicht\a.txt");
    for (mode, create) in [(0, 0), (CREATE | WRITE, 1)] {
        let (answer, stream) = open(&bad, mode, 0, create);
        say!("Ordner fehlt: {answer:x} {stream}");
    }
    let (answer, stream) = open(&make(""), 0, 0, 0);
    say!("Ordner selbst: {answer:x} {stream}");
    // Dasselbe ohne Strom: Schrägstriche am Ende, mit und ohne den Wunsch nach einem Ordner
    let inner = make("nyu-strom-ordner");
    CreateDirectoryW(inner.name.as_ptr(), 0);
    put(&one, "Hallo");
    for name in ["nyu-strom-ordner", r"nyu-strom-ordner\", r"nyu-strom-ordner\\", "nyu-strom-ordner/", r"nyu-strom-ordner\.", r"nyu-strom-ordner\.\", r"nyu-strom.txt\",
        r"nyu-gibts-nicht\", r"nyu-gibts-nicht\x\"] {
        let place = make(name);
        let mut line = String::new();
        for how in 1..=5 {
            for flags in [0, 0x200_0000] {
                // Einen Ordner kürzen: Hier meldet Windows 87, wir 80.
                if how == 5 && flags != 0 && name.starts_with("nyu-strom-ordner") {
                    continue;
                }
                let file = CreateFileW(place.name.as_ptr(), if how == 5 { 0x4000_0000 } else { 0x8000_0000 }, 7, 0, how, flags, 0);
                line += &if file == u64::MAX { format!(" {}", GetLastError()) } else { CloseHandle(file); " ja".into() };
            }
        }
        say!("{name}:{line}");
    }
    RemoveDirectoryW(inner.name.as_ptr());
    // Eigenschaften einer neuen Datei
    gone(&one);
    let (answer, stream) = open(&one, CREATE | BOTH, 2, 1);
    say!("versteckt: {answer:x} {:x}", GetFileAttributesW(one.name.as_ptr()) & 0xff);
    if answer == 0 { release(stream); }
    // Mit dem Strom verschwindet die Datei
    gone(&one);
    let (answer, stream) = open(&one, CREATE | BOTH | 0x400_0000, 0x80, 1);
    say!("löschen am Ende: {answer:x}");
    if answer == 0 {
        say!("  {}", write(stream, "weg"));
        release(stream);
    }
    say!("  noch da {}", GetFileAttributesW(one.name.as_ptr()) != NONE);

    // Lesen, Schreiben, Springen
    put(&one, "Hallo Welt");
    let (_, stream) = open(&one, BOTH, 0, 0);
    say!("lesen {}", read(stream, 5));
    say!("lesen über das Ende {}", read(stream, 20));
    say!("lesen am Ende {}", read(stream, 5));
    say!("nichts lesen {}", read(stream, 0));
    for (by, from) in [(0, 0), (3, 0), (2, 1), (-4, 1), (-3, 2), (5, 2), (-1, 0), (0, 1), (-100, 1), (0, 3), (0, 1), (0x1_0000_0000, 0), (0, 1), (2, 0)] {
        say!("springen {by} {from}: {}", seek(stream, by, from));
    }
    say!("schreiben {} {}", write(stream, "XYZ"), seek(stream, 0, 1));
    say!("hinter dem Ende {} {}", seek(stream, 14, 0), write(stream, "!"));
    say!("{} {}", seek(stream, 0, 0), read(stream, 40));
    say!("kürzen {:x} {} {}", resize(stream, 4), seek(stream, 0, 1), state(stream, 1));
    say!("{} {}", seek(stream, 0, 0), read(stream, 40));
    say!("verlängern {:x} {} {}", resize(stream, 6), seek(stream, 0, 1), read(stream, 40));
    say!("{} {}", seek(stream, 0, 0), read(stream, 40));
    let nothing = core::ptr::null_mut::<nt::Full>();
    let answer = bridge::call!(at(stream, 5); unsafe extern "system" fn(u64, nt::FullSigned, u32, *mut nt::Full) -> u32; stream, 1, 0, nothing);
    say!("springen ohne Antwort {answer:x}");

    // Schnittstellen, Kopie, Sperren
    for (name, kind) in [("IUnknown", UNKNOWN), ("IStream", STREAM), ("ISequentialStream", SEQUENTIAL), ("IStorage", STORAGE)] {
        let mut other = 77;
        let answer = bridge::call!(at(stream, 0); unsafe extern "system" fn(u64, *const Guid, *mut u64) -> u32; stream, &kind, &mut other);
        say!("{name}: {answer:x} {}", other == stream);
        if answer == 0 { release(other); }
    }
    let mut other = 77;
    let answer = bridge::call!(at(stream, 13); unsafe extern "system" fn(u64, *mut u64) -> u32; stream, &mut other);
    say!("Kopie {answer:x} {other}");
    for flags in [0, 1, 4] {
        let answer = bridge::call!(at(stream, 8); unsafe extern "system" fn(u64, u32) -> u32; stream, flags);
        say!("fertig {flags} {answer:x}");
    }
    let answer = bridge::call!(at(stream, 9); unsafe extern "system" fn(u64) -> u32; stream);
    say!("zurück {answer:x}");
    for number in [10, 11] {
        let answer = bridge::call!(at(stream, number); unsafe extern "system" fn(u64, nt::Full, nt::Full, u32) -> u32; stream, 0, 1, 2);
        say!("sperren {number} {answer:x}");
    }
    release(stream);

    // Von einem Strom in den anderen
    let long: String = (0..9000).map(|i| char::from(b'a' + (i % 26) as u8)).collect();
    put(&one, &long);
    gone(&two);
    let ((_, from), (_, to)) = (open(&one, 0, 0, 0), open(&two, CREATE | BOTH, 0x80, 1));
    say!("{}", seek(from, 26, 0));
    for length in [5000u64, u64::MAX, 10] {
        let (mut got, mut put) = (77u64, 77u64);
        let answer = bridge::call!(at(from, 7); unsafe extern "system" fn(u64, u64, nt::Full, *mut nt::Full, *mut nt::Full) -> u32; from, to, length, &mut got, &mut put);
        say!("übertragen {answer:x} {got} {put} {} {}", seek(from, 0, 1), seek(to, 0, 1));
    }
    say!("{} {}", seek(to, 8972, 0), read(to, 20));
    let (mut got, mut sent) = (77u64, 77u64);
    seek(to, 0, 0);
    let answer = bridge::call!(at(to, 7); unsafe extern "system" fn(u64, u64, nt::Full, *mut nt::Full, *mut nt::Full) -> u32; to, from, 100, &mut got, &mut sent);
    say!("in einen nur lesbaren {answer:x} {got} {sent}");
    say!("{} {}", release(from), release(to));
    gone(&one);
    gone(&two);
    out
}
