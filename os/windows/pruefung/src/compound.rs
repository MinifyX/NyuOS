// SPDX-License-Identifier: GPL-2.0-or-later
//! Verbunddateien (`IStorage`), das Format alter Office-Dateien und von MSI-Paketen. Läuft genauso auf echtem Windows, `compound.txt` ist von dort.
use crate::wide;
use alloc::{format, string::String, vec, vec::Vec};
use core::ptr::{null, null_mut};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetTempPathW(size: u32, buffer: *mut u16) -> u32;
    fn DeleteFileW(name: *const u16) -> i32;
    fn GetFileAttributesW(name: *const u16) -> u32;
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: u64, how: u32, flags: u32, template: u64) -> u64;
    fn ReadFile(file: u64, buffer: *mut u8, length: u32, count: *mut u32, overlapped: u64) -> i32;
    fn WriteFile(file: u64, buffer: *const u8, length: u32, count: *mut u32, overlapped: u64) -> i32;
    fn CloseHandle(handle: u64) -> i32;
    fn GlobalSize(memory: u64) -> usize;
}
#[bridge::import]
#[link(name = "ole32", kind = "raw-dylib")]
extern "system" {
    fn CoTaskMemFree(memory: *mut u16);
    fn StgCreateDocfile(name: *const u16, mode: u32, reserved: u32, result: *mut u64) -> u32;
    fn StgOpenStorage(name: *const u16, priority: u64, mode: u32, exclude: u64, reserved: u32, result: *mut u64) -> u32;
    fn StgCreateStorageEx(name: *const u16, mode: u32, format: u32, attributes: u32, options: *const u32, security: u64, kind: *const Guid, result: *mut u64) -> u32;
    fn StgOpenStorageEx(name: *const u16, mode: u32, format: u32, attributes: u32, options: *mut u32, security: u64, kind: *const Guid, result: *mut u64) -> u32;
    fn StgIsStorageFile(name: *const u16) -> u32;
    fn StgIsStorageILockBytes(bytes: u64) -> u32;
    fn CreateILockBytesOnHGlobal(memory: u64, delete: i32, result: *mut u64) -> u32;
    fn GetHGlobalFromILockBytes(bytes: u64, result: *mut u64) -> u32;
    fn StgCreateDocfileOnILockBytes(bytes: u64, mode: u32, reserved: u32, result: *mut u64) -> u32;
    fn StgOpenStorageOnILockBytes(bytes: u64, priority: u64, mode: u32, exclude: u64, reserved: u32, result: *mut u64) -> u32;
    fn WriteClassStg(storage: u64, class: *const Guid) -> u32;
    fn ReadClassStg(storage: u64, class: *mut Guid) -> u32;
    fn GetClassFile(name: *const u16, class: *mut Guid) -> u32;
}
type Guid = [u8; 16];
const fn own(number: u8) -> Guid {
    [number, 0, 0, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46]
}
const CLASS: Guid = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];
const READ: u32 = 0;
const WRITE: u32 = 1;
const BOTH: u32 = 2;
const ALONE: u32 = 0x10;
const NO_WRITERS: u32 = 0x20;
const FREE: u32 = 0x40;
const CREATE: u32 = 0x1000;
const TRANSACTED: u32 = 0x1_0000;
const GONE: u32 = 0x400_0000;

/// Steht da, wo es gar kein Objekt gab.
extern "system" fn nothing() -> u32 {
    0xbad
}
unsafe fn at(object: u64, number: usize) -> usize {
    if object == 0 || object == 77 {
        return nothing as *const () as usize;
    }
    (object as *const *const usize).read().add(number).read()
}
unsafe fn hold(object: u64) -> u32 {
    bridge::call!(at(object, 1); unsafe extern "system" fn(u64) -> u32; object)
}
unsafe fn release(object: u64) -> u32 {
    if object == 0 || object == 77 {
        return 99;
    }
    bridge::call!(at(object, 2); unsafe extern "system" fn(u64) -> u32; object)
}
unsafe fn query(object: u64, kind: Guid) -> (u32, u64) {
    let mut other = 77;
    (bridge::call!(at(object, 0); unsafe extern "system" fn(u64, *const Guid, *mut u64) -> u32; object, &kind, &mut other), other)
}
// Ströme
unsafe fn read(object: u64, length: usize) -> String {
    let (mut data, mut count) = (vec![0u8; length + 1], 77);
    let answer = bridge::call!(at(object, 3); unsafe extern "system" fn(u64, *mut u8, u32, *mut u32) -> u32; object, data.as_mut_ptr(), length as u32, &mut count);
    let data = &data[..(count as usize).min(length)];
    let sum = data.iter().fold(7u32, |sum, &byte| sum.wrapping_mul(31).wrapping_add(byte.into()));
    if data.len() > 40 { format!("{answer:x} {count} Summe {sum:x}") } else { format!("{answer:x} {count} {:?}", String::from_utf8_lossy(data)) }
}
unsafe fn write(object: u64, data: &[u8]) -> String {
    let mut count = 77;
    let answer = bridge::call!(at(object, 4); unsafe extern "system" fn(u64, *const u8, u32, *mut u32) -> u32; object, data.as_ptr(), data.len() as u32, &mut count);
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
// Speicher
unsafe fn make(object: u64, number: usize, name: &str, mode: u32) -> (u32, u64) {
    let mut result = 77;
    (bridge::call!(at(object, number); unsafe extern "system" fn(u64, *const u16, u32, u32, u32, *mut u64) -> u32; object, wide(name).as_ptr(), mode, 0, 0, &mut result), result)
}
unsafe fn new_stream(object: u64, name: &str, mode: u32) -> (u32, u64) {
    make(object, 3, name, mode)
}
unsafe fn new_storage(object: u64, name: &str, mode: u32) -> (u32, u64) {
    make(object, 5, name, mode)
}
unsafe fn open_stream(object: u64, name: &str, mode: u32) -> (u32, u64) {
    let mut result = 77;
    (bridge::call!(at(object, 4); unsafe extern "system" fn(u64, *const u16, u64, u32, u32, *mut u64) -> u32; object, wide(name).as_ptr(), 0, mode, 0, &mut result), result)
}
unsafe fn open_storage(object: u64, name: &str, mode: u32) -> (u32, u64) {
    let mut result = 77;
    (bridge::call!(at(object, 6); unsafe extern "system" fn(u64, *const u16, u64, u32, u64, u32, *mut u64) -> u32; object, wide(name).as_ptr(), 0, mode, 0, 0, &mut result), result)
}
unsafe fn commit(object: u64, number: usize, flags: u32) -> u32 {
    bridge::call!(at(object, number); unsafe extern "system" fn(u64, u32) -> u32; object, flags)
}
unsafe fn revert(object: u64) -> u32 {
    bridge::call!(at(object, 10); unsafe extern "system" fn(u64) -> u32; object)
}
unsafe fn destroy(object: u64, name: &str) -> u32 {
    bridge::call!(at(object, 12); unsafe extern "system" fn(u64, *const u16) -> u32; object, wide(name).as_ptr())
}
unsafe fn rename(object: u64, old: &str, new: &str) -> u32 {
    bridge::call!(at(object, 13); unsafe extern "system" fn(u64, *const u16, *const u16) -> u32; object, wide(old).as_ptr(), wide(new).as_ptr())
}
unsafe fn move_to(object: u64, name: &str, target: u64, new: &str, flags: u32) -> u32 {
    bridge::call!(at(object, 8); unsafe extern "system" fn(u64, *const u16, u64, *const u16, u32) -> u32; object, wide(name).as_ptr(), target, wide(new).as_ptr(), flags)
}
unsafe fn copy_to(object: u64, without: &[Guid], target: u64) -> u32 {
    bridge::call!(at(object, 7); unsafe extern "system" fn(u64, u32, *const Guid, u64, u64) -> u32; object, without.len() as u32,
        if without.is_empty() { null() } else { without.as_ptr() }, 0, target)
}
unsafe fn set_class(object: u64, class: &Guid) -> u32 {
    bridge::call!(at(object, 15); unsafe extern "system" fn(u64, *const Guid) -> u32; object, class)
}
unsafe fn set_bits(object: u64, bits: u32, mask: u32) -> u32 {
    bridge::call!(at(object, 16); unsafe extern "system" fn(u64, u32, u32) -> u32; object, bits, mask)
}
unsafe fn set_times(object: u64, name: Option<&str>, times: [u64; 3]) -> u32 {
    let name = name.map(wide);
    bridge::call!(at(object, 14); unsafe extern "system" fn(u64, *const u16, *const u64, *const u64, *const u64) -> u32; object, name.as_ref().map_or(null(), |name| name.as_ptr()),
        &times[0], &times[1], &times[2])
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
unsafe fn told(state: &State) -> String {
    let mut name = String::from("ohne Namen");
    if !state.name.is_null() {
        let text: Vec<u16> = (0..).map(|i| *state.name.add(i)).take_while(|&c| c != 0).collect();
        name = format!("{:?}", String::from_utf16_lossy(&text).rsplit('\\').next().unwrap_or(""));
        CoTaskMemFree(state.name);
    }
    // Wann genau, ist jedes Mal anders. Selbst gesetzte Zeiten sind klein. Eine neue Datei erbt unter Windows die Zeit der gerade gelöschten.
    let times = state.times.map(|time| if time > 1 << 56 || time != 0 && state.mode != 0 { 1 } else { time });
    format!("{name} Art {} Größe {} Zeiten {times:?} Zugriff {:x} Sperren {} Klasse {} Bits {:x} {}", state.kind, state.size, state.mode, state.locks, state.class[0], state.bits, state.reserved)
}
unsafe fn state(object: u64, number: usize, flags: u32) -> String {
    let mut state: State = core::mem::zeroed();
    let answer = bridge::call!(at(object, number); unsafe extern "system" fn(u64, *mut u8, u32) -> u32; object, (&raw mut state).cast::<u8>(), flags);
    if answer == 0 { told(&state) } else { format!("{answer:x}") }
}
unsafe fn list(object: u64) -> Vec<String> {
    let mut all = 77;
    let answer = bridge::call!(at(object, 11); unsafe extern "system" fn(u64, u32, u64, u32, *mut u64) -> u32; object, 0, 0, 0, &mut all);
    if answer != 0 {
        return vec![format!("{answer:x} {all}")];
    }
    let mut lines = Vec::new();
    loop {
        let (mut state, mut count): (State, u32) = (core::mem::zeroed(), 77);
        let answer = bridge::call!(at(all, 3); unsafe extern "system" fn(u64, u32, *mut u8, *mut u32) -> u32; all, 1, (&raw mut state).cast::<u8>(), &mut count);
        if answer != 0 {
            if answer != 1 || count != 0 { lines.push(format!("Ende {answer:x} {count}")); }
            break;
        }
        lines.push(told(&state));
    }
    release(all);
    lines
}
/// Nur die Namen, in der Reihenfolge von Windows
unsafe fn names(object: u64) -> String {
    list(object).iter().map(|line| line.split(" Art").next().unwrap_or("")).collect::<Vec<_>>().join(" ")
}

fn sample(length: usize, seed: usize) -> Vec<u8> {
    (0..length).map(|i| (i * 7 + i / 251 + seed) as u8).collect()
}
struct Files {
    folder: String,
}
impl Files {
    fn path(&self, name: &str) -> Vec<u16> {
        wide(&format!("{}{name}", self.folder))
    }
    unsafe fn gone(&self, name: &str) {
        DeleteFileW(self.path(name).as_ptr());
    }
    unsafe fn put(&self, name: &str, data: &[u8]) {
        let file = CreateFileW(self.path(name).as_ptr(), 0x4000_0000, 0, 0, 2, 0x80, 0);
        WriteFile(file, data.as_ptr(), data.len() as u32, &mut 0, 0);
        CloseHandle(file);
    }
    unsafe fn get(&self, name: &str) -> Vec<u8> {
        let (file, mut data, mut count) = (CreateFileW(self.path(name).as_ptr(), 0x8000_0000, 7, 0, 3, 0, 0), vec![0u8; 1 << 20], 0);
        ReadFile(file, data.as_mut_ptr(), data.len() as u32, &mut count, 0);
        CloseHandle(file);
        data.truncate(count as usize);
        data
    }
    unsafe fn create(&self, name: &str, mode: u32) -> (u32, u64) {
        let mut result = 77;
        (StgCreateDocfile(self.path(name).as_ptr(), mode, 0, &mut result), result)
    }
    unsafe fn open(&self, name: &str, mode: u32) -> (u32, u64) {
        let mut result = 77;
        (StgOpenStorage(self.path(name).as_ptr(), 0, mode, 0, 0, &mut result), result)
    }
}

pub unsafe fn run() -> String {
    let mut out = String::new();
    macro_rules! say {
        ($($text:tt)*) => {{ out.push_str(&format!($($text)*)); out.push('\n'); }};
    }
    let mut folder = [0u16; 300];
    let length = GetTempPathW(300, folder.as_mut_ptr()) as usize;
    let files = Files { folder: String::from_utf16_lossy(&folder[..length]) };
    let (one, two) = ("nyu-verbund.ole", "nyu-verbund2.ole");
    let whole = BOTH | ALONE;

    // Anlegen: welche Schalter gehen
    for there in [false, true] {
        for mode in [READ | ALONE, WRITE | ALONE, whole, BOTH, BOTH | NO_WRITERS, BOTH | 0x30, BOTH | FREE, CREATE | whole, CREATE | READ | ALONE, CREATE | WRITE | ALONE, CREATE | BOTH | NO_WRITERS,
            TRANSACTED | whole, TRANSACTED | BOTH, TRANSACTED | BOTH | NO_WRITERS, TRANSACTED | BOTH | FREE, CREATE | TRANSACTED | BOTH, 0x2_0000 | whole, 0x40_0000 | whole, 0x800_0000 | whole, CREATE | 0x2_0000 | whole, GONE | CREATE | whole, 3 | ALONE] {
            files.gone(one);
            if there { files.put(one, b"alt") }
            let (answer, storage) = files.create(one, mode);
            let told = if answer == 0 { state(storage, 17, 0) } else { String::new() };
            let left = release(storage);
            say!("anlegen {there} {mode:x}: {answer:x} {} {told} | {left} {} {}", if answer == 0 { 0 } else { storage }, GetFileAttributesW(files.path(one).as_ptr()) != u32::MAX, files.get(one).len());
        }
    }
    // Ströme und Ordner anlegen
    files.gone(one);
    let (answer, root) = files.create(one, CREATE | whole);
    say!("{answer:x} {}", state(root, 17, 1));
    for (name, length) in [("klein", 10), ("leer", 0), ("genau", 4096), ("knapp", 4095), ("gross", 70_000), ("Klein2", 64), ("\u{1}Ole", 20), ("Ünter", 600)] {
        let (answer, stream) = new_stream(root, name, whole);
        say!("Strom {name:?}: {answer:x} {} {} | {}", write(stream, &sample(length, 3)), state(stream, 12, 0), release(stream));
    }
    for mode in [READ | ALONE, WRITE | ALONE, BOTH, BOTH | NO_WRITERS, BOTH | FREE, TRANSACTED | whole, CREATE | whole, 0x2_0000 | whole, GONE | whole, whole] {
        let (answer, stream) = new_stream(root, "neu", mode);
        let mut line = format!("Strom {mode:x}: {answer:x} {}", if answer == 0 { 0 } else { stream });
        if answer == 0 { line += &format!(" {} {} {}", state(stream, 12, 1), write(stream, b"ab"), seek(stream, 0, 0)); line += &read(stream, 2); }
        release(stream);
        let (answer, storage) = new_storage(root, "ordner", mode);
        line += &format!(" Ordner {answer:x} {}", if answer == 0 { state(storage, 17, 1) } else { format!("{storage}") });
        release(storage);
        say!("{line} | {:x} {:x}", destroy(root, "neu"), destroy(root, "ordner"));
    }
    for name in ["", "a/b", "a\\b", "a:b", "a!b", ".", "a.b", " ", "1234567890123456789012345678901", "12345678901234567890123456789012", "a*b?"] {
        let (answer, stream) = new_stream(root, name, whole);
        release(stream);
        say!("Name {name:?}: {answer:x}, öffnen {:x}, weg {:x}", { let (answer, stream) = open_stream(root, name, whole); release(stream); answer }, destroy(root, name));
    }
    let (_, inner) = new_storage(root, "Ordner", whole);
    let (_, stream) = new_stream(inner, "darin", whole);
    say!("darin {}", write(stream, &sample(5000, 1)));
    release(stream);
    let (_, deep) = new_storage(inner, "tief", whole);
    say!("Klasse {:x} Bits {:x} {:x} {}", set_class(deep, &CLASS), set_bits(deep, 0xff, 0x0f), set_bits(deep, 0x100, 0xf00), state(deep, 17, 1));
    say!("Klasse mit Hilfe {:x} {}", WriteClassStg(inner, &CLASS), { let mut class = [7; 16]; format!("{:x} {}", ReadClassStg(inner, &mut class), class[0]) });
    release(deep);
    release(inner);
    say!("Reihenfolge {}", names(root));
    for line in list(root) { say!("  {line}"); }
    // Zweimal offen, falsche Art, fehlt
    let (first, held) = open_stream(root, "klein", whole);
    let (second, other) = open_stream(root, "klein", whole);
    say!("zweimal {first:x} {second:x} {other}, löschen {:x}, umbenennen {:x}", destroy(root, "klein"), rename(root, "klein", "kleiner"));
    say!("weg, aber offen: {} {} {}", read(held, 4), write(held, b"zz"), state(held, 12, 0));
    release(held);
    for name in ["klein", "KLEIN", "kleiner", "Ordner", "gross", "fehlt"] {
        let ((one, stream), (two, storage)) = (open_stream(root, name, whole), open_storage(root, name, whole));
        say!("{name}: Strom {one:x} Ordner {two:x}");
        release(stream);
        release(storage);
    }
    for mode in [READ | ALONE, WRITE | ALONE, BOTH, BOTH | NO_WRITERS, READ, READ | NO_WRITERS, TRANSACTED | whole, CREATE | whole, GONE | whole] {
        let ((one, stream), (two, storage)) = (open_stream(root, "gross", mode), open_storage(root, "Ordner", mode));
        let (mut a, mut b) = (String::new(), String::new());
        if one == 0 { a = format!("{} {} {:x}", read(stream, 3), write(stream, b"abc"), resize(stream, 70_000)); }
        if two == 0 { b = format!("{} {:x}", state(storage, 17, 1), { let (answer, stream) = new_stream(storage, "x", whole); release(stream); answer }); destroy(storage, "x"); }
        say!("öffnen {mode:x}: {one:x} {a} Ordner {two:x} {b}");
        release(stream);
        release(storage);
    }
    say!("umbenennen {:x} {:x} {:x} {:x}", rename(root, "fehlt", "x"), rename(root, "genau", "knapp"), rename(root, "genau", "GENAU"), rename(root, "leer", "a/b"));
    say!("{}", names(root));
    // Ströme: springen, verlängern, kürzen, über die Grenze von 4096 und zurück
    let (_, stream) = new_stream(root, "wandel", CREATE | whole);
    say!("{} {} {}", write(stream, &sample(100, 5)), resize(stream, 5000), state(stream, 12, 1));
    say!("{} {} {}", seek(stream, 0, 0), read(stream, 4999), read(stream, 10));
    say!("{} {} {}", seek(stream, 9000, 0), write(stream, b"ende"), seek(stream, 0, 1));
    say!("{} {}", seek(stream, 4990, 0), read(stream, 4014));
    say!("{:x} {} {} {}", resize(stream, 50), seek(stream, 0, 1), seek(stream, 40, 0), read(stream, 40));
    for (by, from) in [(-1, 0), (5, 2), (0, 7), (-200, 1), (0x1_0000_0000, 0), (0, 0)] { say!("springen {by} {from}: {}", seek(stream, by, from)); }
    let (answer, copy) = { let mut copy = 77; (bridge::call!(at(stream, 13); unsafe extern "system" fn(u64, *mut u64) -> u32; stream, &mut copy), copy) };
    say!("Kopie {answer:x} {} {} {}", write(stream, b"Hallo"), read(copy, 5), seek(copy, 0, 1));
    release(copy);
    let mut sums = [77u64; 2];
    let (_, target) = new_stream(root, "abgelegt", CREATE | whole);
    let answer = bridge::call!(at(stream, 7); unsafe extern "system" fn(u64, u64, nt::Full, *mut nt::Full, *mut nt::Full) -> u32; stream, target, 1000, &mut sums[0], &mut sums[1]);
    say!("übertragen {answer:x} {sums:?} {}", state(target, 12, 0));
    say!("fertig {:x} zurück {:x}", commit(stream, 8, 0), bridge::call!(at(stream, 9); unsafe extern "system" fn(u64) -> u32; stream));
    say!("sperren {:x}", bridge::call!(at(stream, 10); unsafe extern "system" fn(u64, nt::Full, nt::Full, u32) -> u32; stream, 0, 1, 2));
    for (name, kind) in [("IUnknown", own(0)), ("IStorage", own(11)), ("IStream", own(12)), ("IRootStorage", own(18)), ("ILockBytes", own(10))] {
        let ((one, a), (two, b), (three, c)) = (query(stream, kind), query(root, kind), { let (_, inner) = open_storage(root, "Ordner", whole); let result = query(inner, kind); release(inner); result });
        say!("{name}: Strom {one:x} oben {two:x} Ordner {three:x}");
        [a, b, c].into_iter().for_each(|one| { release(one); });
    }
    release(stream);
    release(target);
    // Zeiten
    let some = [0x1_0000_0000u64, 0x2_0000_0000, 0x3_0000_0000];
    say!("Zeiten {:x} {:x} {:x} {:x}", set_times(root, Some("Ordner"), some), set_times(root, Some("klein"), some), set_times(root, Some("fehlt"), some), set_times(root, None, some));
    for line in list(root).iter().filter(|line| line.starts_with("\"Ordner") || line.starts_with("\"klein")) { say!("  {line}"); }
    say!("  {}", state(root, 17, 1));
    say!("oben fertig {:x} zurück {:x}, zweimal offen {:x}", commit(root, 9, 0), revert(root), { let (answer, other) = files.open(one, whole); release(other); answer });
    // Offenes umbenennen und verschieben, Ordner loslassen, solange darin etwas offen ist
    let (_, inner) = open_storage(root, "Ordner", whole);
    let ((_, stream), (again, _), (_, deep)) = (open_stream(inner, "darin", whole), open_storage(root, "Ordner", whole), open_storage(inner, "tief", whole));
    say!("offen {again:x} {:x} {:x} {:x}", rename(root, "Ordner", "Andrer"), rename(inner, "darin", "anders"), move_to(inner, "darin", root, "woanders", 1));
    say!("{} | {}", names(root), names(inner));
    say!("{} {}", read(stream, 3), state(stream, 12, 0));
    release(inner);
    say!("Ordner zu {} {} {:x}", read(stream, 3), names(deep), { let (answer, again) = open_storage(root, "Ordner", whole); release(again); answer });
    release(stream);
    release(deep);
    say!("{:x} {:x} {:x}", rename(root, "Andrer", "Ordner"), destroy(root, "woanders"), { let (_, inner) = open_storage(root, "Ordner", whole); let answer = rename(inner, "anders", "darin"); release(inner); answer });
    // Aufzählen: überspringen, von vorn, Kopie, dazwischen ändern
    let mut all = 77;
    bridge::call!(at(root, 11); unsafe extern "system" fn(u64, u32, u64, u32, *mut u64) -> u32; root, 0, 0, 0, &mut all);
    let next = |all: u64, count: u32| {
        let (mut states, mut got): ([State; 4], u32) = (core::mem::zeroed(), 77);
        let answer = bridge::call!(at(all, 3); unsafe extern "system" fn(u64, u32, *mut u8, *mut u32) -> u32; all, count, states.as_mut_ptr().cast::<u8>(), &mut got);
        let names: Vec<String> = states.iter().take(got as usize).map(|state| told(state)).map(|line| line.split(" Art").next().unwrap_or("").into()).collect();
        format!("{answer:x} {got} {}", names.join(" "))
    };
    let skip = |all: u64, count: u32| bridge::call!(at(all, 4); unsafe extern "system" fn(u64, u32) -> u32; all, count);
    say!("{} | {:x} {}", next(all, 2), skip(all, 1), next(all, 1));
    let mut twin = 77;
    say!("Kopie {:x} {}", bridge::call!(at(all, 6); unsafe extern "system" fn(u64, *mut u64) -> u32; all, &mut twin), next(twin, 1));
    let (_, stream) = new_stream(root, "zzzzzzzz", whole);
    release(stream);
    destroy(root, "gross2");
    say!("{} {} {:x} {}", next(all, 4), next(all, 4), skip(all, 1), next(all, 1));
    say!("von vorn {:x} {}", bridge::call!(at(all, 5); unsafe extern "system" fn(u64) -> u32; all), next(all, 1));
    say!("{:x} {}", skip(all, 50), next(all, 1));
    release(twin);
    release(all);
    destroy(root, "zzzzzzzz");
    // Kind überlebt den Vater
    let (_, stream) = open_stream(root, "gross", whole);
    hold(root);
    say!("loslassen {} {}", release(root), release(root));
    say!("Strom danach {} {} {} | {}", read(stream, 5), write(stream, b"x"), state(stream, 12, 1), release(stream));

    // Wieder öffnen
    say!("ist eine {:x} {:x} {:x}", StgIsStorageFile(files.path(one).as_ptr()), { files.put(two, b"nix"); StgIsStorageFile(files.path(two).as_ptr()) }, StgIsStorageFile(files.path("nyu-gibts-nicht").as_ptr()));
    for mode in [READ | ALONE, READ | NO_WRITERS, READ, READ | FREE, WRITE | ALONE, whole, BOTH, BOTH | NO_WRITERS, BOTH | FREE, TRANSACTED | READ, TRANSACTED | READ | NO_WRITERS, TRANSACTED | READ | FREE, TRANSACTED | BOTH, TRANSACTED | BOTH | NO_WRITERS,
        TRANSACTED | BOTH | FREE, TRANSACTED | whole, CREATE | whole, GONE | whole, 0x4_0000 | READ | FREE] {
        let (answer, root) = files.open(one, mode);
        say!("öffnen {mode:x}: {answer:x} {}", if answer == 0 { state(root, 17, 0) } else { format!("{root}") });
        release(root);
    }
    for (name, data) in [(two, &b"nix"[..]), (two, &[0u8; 600][..]), (two, &b""[..])] {
        files.put(name, data);
        let ((a, one), (b, other)) = (files.open(name, whole), files.open(name, READ | ALONE));
        say!("keine: {a:x} {one} {b:x} {other}");
        release(one);
        release(other);
    }
    say!("fehlt: {:x}", files.open("nyu-gibts-nicht", whole).0);
    let (_, root) = files.open(one, READ | NO_WRITERS);
    for line in list(root) { say!("  {line}"); }
    for name in ["klein", "knapp", "gross", "wandel", "GENAU"] {
        let (answer, stream) = open_stream(root, name, READ | ALONE);
        say!("{name} {answer:x} {} {}", read(stream, 80_000), write(stream, b"x"));
        release(stream);
    }
    say!("nur lesen: {:x} {:x} {:x} {:x} {:x} {:x}", new_stream(root, "x", whole).0, new_stream(root, "x", READ | ALONE).0, destroy(root, "klein"), rename(root, "klein", "x"), set_class(root, &CLASS), commit(root, 9, 0));
    let (answer, stream) = open_stream(root, "klein", whole);
    say!("schreibbar {answer:x}");
    release(stream);
    say!("noch einer {:x} {:x}", { let (answer, other) = files.open(one, READ | NO_WRITERS); release(other); answer }, { let (answer, other) = files.open(one, whole); release(other); answer });
    release(root);

    // Ganze Speicher kopieren und verschieben
    files.gone(two);
    let ((_, root), (_, target)) = (files.open(one, whole), files.create(two, CREATE | whole));
    say!("kopieren {:x} {}", copy_to(root, &[], target), names(target));
    let (_, small) = new_storage(target, "nur", whole);
    say!("ohne Ströme {:x} {} darin {}", copy_to(root, &[own(12)], small), names(small), { let (_, inner) = open_storage(small, "Ordner", whole); let all = names(inner); release(inner); all });
    destroy(small, "Ordner");
    say!("ohne Ordner {:x} {}", copy_to(root, &[own(11)], small), names(small));
    let (_, inside) = open_storage(target, "Ordner", whole);
    say!("in sich selbst {:x}, in das eigene Kind {:x}", copy_to(target, &[], target), copy_to(target, &[], inside));
    say!("verschieben {:x} {:x} {:x} {:x}", move_to(root, "klein", inside, "neu", 0), move_to(root, "gross", inside, "kopie", 1), move_to(root, "fehlt", inside, "x", 0), move_to(root, "Ordner", inside, "tiefer", 0));
    say!("{} | {}", names(root), names(inside));
    say!("Klassen {} {}", state(target, 17, 1), state(inside, 17, 1));
    [inside, small, target, root].into_iter().for_each(|one| { release(one); });

    // Transaktionen
    files.gone(two);
    let (_, root) = files.create(two, CREATE | TRANSACTED | whole);
    let (_, stream) = new_stream(root, "a", whole);
    write(stream, &sample(5000, 1));
    release(stream);
    say!("fertig {:x}", commit(root, 9, 0));
    let (_, stream) = open_stream(root, "a", whole);
    say!("{}", write(stream, b"NEU"));
    release(stream);
    let (_, inner) = new_storage(root, "b", TRANSACTED | whole);
    let (_, stream) = new_stream(inner, "c", whole);
    write(stream, b"drin");
    say!("darin fertig {:x} {:x}", commit(stream, 8, 0), commit(inner, 9, 0));
    write(stream, b" und mehr");
    say!("nochmal {}", names(root));
    say!("zurück {:x} {}", revert(inner), names(inner));
    say!("danach {} {} {}", read(stream, 4), write(stream, b"x"), state(stream, 12, 1));
    release(stream);
    let (answer, stream) = open_stream(inner, "c", whole);
    say!("{answer:x} {}", read(stream, 50));
    release(stream);
    say!("oben zurück {:x} {} innen {} {:x}", revert(root), names(root), names(inner), commit(inner, 9, 0));
    release(inner);
    let (_, stream) = open_stream(root, "a", whole);
    say!("{}", read(stream, 3).replace(['\u{1}', '\u{8}', '\u{f}'], "."));
    release(stream);
    destroy(root, "a");
    release(root);
    let (_, root) = files.open(two, READ | ALONE);
    say!("ohne Fertig bleibt {}", names(root));
    release(root);
    for flags in [0, 1, 2, 4, 8, 16] {
        let (_, root) = files.open(two, TRANSACTED | whole);
        say!("fertig mit {flags}: {:x}", commit(root, 9, flags));
        release(root);
    }
    // Unter einem Ordner ohne eigene Transaktion, mitten in einer
    let (_, root) = files.open(two, TRANSACTED | whole);
    let (_, inner) = new_storage(root, "d", whole);
    let (_, deep) = new_storage(inner, "e", TRANSACTED | whole);
    say!("ohne Fertig {}", { release(new_stream(deep, "f", whole).1); names(inner) });
    release(deep);
    let (answer, deep) = open_storage(inner, "e", READ | ALONE);
    say!("{answer:x} {} {:x}", names(deep), commit(inner, 9, 0));
    [deep, inner, root].into_iter().for_each(|one| { release(one); });
    // Zwei zugleich, einer liest den alten Stand
    let ((a, writer), (b, reader)) = (files.open(two, TRANSACTED | BOTH | FREE), files.open(two, TRANSACTED | READ | FREE));
    say!("zugleich {a:x} {b:x}");
    if a == 0 && b == 0 {
        let (_, stream) = new_stream(writer, "später", whole);
        write(stream, b"!");
        release(stream);
        say!("{:x} Schreiber {} Leser {}", commit(writer, 9, 0), names(writer), names(reader));
        say!("Leser neu {:x} {}", revert(reader), names(reader));
        let (_, again) = files.open(two, TRANSACTED | READ | FREE);
        say!("neuer Leser {}", names(again));
        release(again);
    }
    release(writer);
    release(reader);
    // Fertig in einem Ordner mit offenen Kindern, dann der Vater weg
    let (_, root) = files.open(two, TRANSACTED | whole);
    let (_, inner) = new_storage(root, "z", TRANSACTED | whole);
    release(root);
    say!("ohne Vater {:x} {} {}", commit(inner, 9, 0), names(inner), state(inner, 17, 1));
    release(inner);

    // Im Arbeitsspeicher
    let mut bytes = 77;
    say!("Speicher {:x} {:x}", CreateILockBytesOnHGlobal(0, 1, &mut bytes), StgIsStorageILockBytes(bytes));
    let mut root = 77;
    say!("{:x}", StgCreateDocfileOnILockBytes(bytes, CREATE | whole, 0, &mut root));
    say!("{}", state(root, 17, 0));
    let (_, stream) = new_stream(root, "im Speicher", whole);
    write(stream, &sample(9000, 2));
    release(stream);
    say!("{:x} {:x}", commit(root, 9, 0), StgIsStorageILockBytes(bytes));
    say!("Ende {}", release(root));
    say!("{:x} {}", StgOpenStorageOnILockBytes(bytes, 0, whole, 0, 0, &mut root), names(root));
    let (_, stream) = open_stream(root, "im Speicher", whole);
    say!("{}", read(stream, 9000));
    release(stream);
    release(root);
    let mut memory = 0;
    say!("Handle {:x} {} {}", GetHGlobalFromILockBytes(bytes, &mut memory), memory != 0, GlobalSize(memory) >= 9000);
    let (mut count, mut data) = (77, [0u8; 8]);
    say!("lesen {:x} {count} {data:x?}", bridge::call!(at(bytes, 3); unsafe extern "system" fn(u64, nt::Full, *mut u8, u32, *mut u32) -> u32; bytes, 0, data.as_mut_ptr(), 8, &mut count));
    say!("schreiben {:x} {count}", bridge::call!(at(bytes, 4); unsafe extern "system" fn(u64, nt::Full, *const u8, u32, *mut u32) -> u32; bytes, 100_000, data.as_ptr(), 8, &mut count));
    say!("{}", state(bytes, 9, 0));
    say!("kürzen {:x} {}", bridge::call!(at(bytes, 6); unsafe extern "system" fn(u64, nt::Full) -> u32; bytes, 10), state(bytes, 9, 1));
    say!("hinter dem Ende {:x} {count}", bridge::call!(at(bytes, 3); unsafe extern "system" fn(u64, nt::Full, *mut u8, u32, *mut u32) -> u32; bytes, 50, data.as_mut_ptr(), 8, &mut count));
    say!("Ende {}", release(bytes));

    // Die neuere Form mit Blöcken zu 4096
    for (format, size) in [(0, 0), (0, 512), (0, 4096), (5, 512), (5, 4096), (5, 1024), (3, 0), (4, 0)] {
        files.gone(one);
        let (options, mut root) = ([1u32, size, 0, 0], 77);
        let answer = StgCreateStorageEx(files.path(one).as_ptr(), CREATE | whole, format, 0, if size == 0 { null() } else { options.as_ptr() }, 0, &own(11), &mut root);
        if answer != 0 {
            say!("Ex {format} {size}: {answer:x} {root}");
            continue;
        }
        let (_, stream) = new_stream(root, "s", whole);
        write(stream, &sample(5000, 9));
        release(stream);
        release(root);
        let (data, mut back) = (files.get(one), [1u32, 0, 0, 0]);
        let answer = StgOpenStorageEx(files.path(one).as_ptr(), whole, format, 0, back.as_mut_ptr(), 0, &own(11), &mut root);
        say!("Ex {format} {size}: Fassung {} Block {} auf {answer:x} {} {}", data[26], data[30], back[1], if answer == 0 { names(root) } else { String::new() });
        release(root);
    }
    let mut root = 77;
    files.gone(two);
    release(files.create(two, whole).1);
    say!("Ex ohne Art {:x} {root}", StgOpenStorageEx(files.path(two).as_ptr(), whole, 0, 0, null_mut(), 0, &own(12), &mut root));
    let mut class = [7; 16];
    let (_, root) = files.create(two, CREATE | whole);
    set_class(root, &CLASS);
    release(root);
    say!("Klasse der Datei {:x} {}", GetClassFile(files.path(two).as_ptr(), &mut class), class[0]);

    // Viele Einträge und viel Inhalt, dann die Hälfte weg
    let (_, root) = files.create(two, CREATE | whole);
    for i in 0..200usize {
        let (_, stream) = new_stream(root, &format!("Nr{}", i * 37 % 200), whole);
        write(stream, &sample(i * 53 % 9000, i));
        release(stream);
    }
    for i in (0..200usize).step_by(2) { destroy(root, &format!("Nr{i}")); }
    release(root);
    let (_, root) = files.open(two, READ | ALONE);
    let all = list(root);
    say!("viele {} {} … {}", all.len(), all[0], all[all.len() - 1]);
    let mut line = String::new();
    for i in [1, 77, 199] {
        let (_, stream) = open_stream(root, &format!("Nr{i}"), READ | ALONE);
        line += &format!(" {}", read(stream, 9000));
        release(stream);
    }
    say!("{line}");
    release(root);
    // Ohne Namen: eine Datei auf Zeit
    let mut root = 77;
    say!("ohne Namen {:x} {}", StgCreateDocfile(null(), whole | GONE, 0, &mut root), { let line = state(root, 17, 1); release(root); line });
    files.gone(one);
    files.gone(two);
    out
}
