// SPDX-License-Identifier: GPL-2.0-or-later
//! Cabinet-Dateien entpacken: welche Rückrufe in welcher Reihenfolge kommen und was bei Fehlern gemeldet wird. Gelesen und geschrieben wird
//! nur im Speicher. Läuft genauso auf echtem Windows, die Zeilen sind dort dieselben.
use alloc::{format, string::String, vec::Vec};
use core::ffi::{c_char, CStr};

type Notify = unsafe extern "C" fn(u32, *mut Notice) -> isize;
#[repr(C)]
struct Notice {
    size: i32,
    names: [*const c_char; 3],
    user: *mut u8,
    file: isize,
    date: u16,
    time: u16,
    flags: u16,
    set: u16,
    cabinet: u16,
    folder: u16,
    error: i32,
}
#[link(name = "cabinet", kind = "raw-dylib")]
extern "C" {
    fn FDICreate(reserve: unsafe extern "C" fn(u32) -> *mut u8, free: unsafe extern "C" fn(*mut u8), open: unsafe extern "C" fn(*const c_char, i32, i32) -> isize,
        read: unsafe extern "C" fn(isize, *mut u8, u32) -> u32, write: unsafe extern "C" fn(isize, *const u8, u32) -> u32, close: unsafe extern "C" fn(isize) -> i32,
        seek: unsafe extern "C" fn(isize, i32, i32) -> i32, cpu: i32, error: *mut [i32; 3]) -> *mut u8;
    fn FDIIsCabinet(context: *mut u8, file: isize, about: *mut About) -> i32;
    fn FDICopy(context: *mut u8, name: *const c_char, path: *const c_char, flags: i32, notify: Notify, decrypt: usize, user: *mut u8) -> i32;
    fn FDIDestroy(context: *mut u8) -> i32;
}
#[repr(C)]
#[derive(Default)]
struct About {
    size: i32,
    folders: u16,
    files: u16,
    set: u16,
    number: u16,
    flags: [i32; 3],
}
/// Was die Rückrufe wissen müssen. Ohne eigenen Wert erreichen sie es nur über eine feste Stelle.
#[derive(Default)]
struct State {
    data: Vec<u8>,
    places: Vec<usize>,
    out: String,
    /// Geschrieben seit dem letzten Beginn: Bytes, Prüfsumme und das größte Stück
    written: (u32, u32, u32),
    /// Antworten statt der üblichen: Art der Nachricht, wievielte davon, Antwort
    answers: Vec<(u32, u32, isize)>,
    seen: [u32; 8],
    fails_writing: bool,
    is_missing: bool,
}
static mut STATE: Option<State> = None;
unsafe fn state() -> &'static mut State {
    (*(&raw mut STATE)).as_mut().unwrap()
}
const TARGET: isize = 1000;

unsafe extern "C" fn reserve(size: u32) -> *mut u8 {
    // Vorn steht die Größe.
    let size = size as usize + 16;
    let block = alloc::alloc::alloc(core::alloc::Layout::from_size_align_unchecked(size, 16));
    block.cast::<usize>().write(size);
    block.add(16)
}
unsafe extern "C" fn free(block: *mut u8) {
    if !block.is_null() {
        let block = block.sub(16);
        alloc::alloc::dealloc(block, core::alloc::Layout::from_size_align_unchecked(block.cast::<usize>().read(), 16));
    }
}
unsafe extern "C" fn open(name: *const c_char, flags: i32, mode: i32) -> isize {
    let state = state();
    state.out += &format!("  Öffnen {:?} {flags:x} {mode:x}\n", CStr::from_ptr(name));
    if state.is_missing {
        return -1;
    }
    state.places.push(0);
    state.places.len() as isize
}
unsafe extern "C" fn read(file: isize, target: *mut u8, size: u32) -> u32 {
    let state = state();
    let place = &mut state.places[file as usize - 1];
    let part = &state.data[(*place).min(state.data.len())..];
    let part = &part[..part.len().min(size as usize)];
    core::ptr::copy_nonoverlapping(part.as_ptr(), target, part.len());
    *place += part.len();
    part.len() as u32
}
unsafe extern "C" fn write(file: isize, data: *const u8, size: u32) -> u32 {
    let state = state();
    if state.fails_writing {
        return u32::MAX;
    }
    assert!(file >= TARGET);
    let (all, sum, most) = state.written;
    let sum = core::slice::from_raw_parts(data, size as usize).iter().fold(sum, |sum, &byte| (sum ^ u32::from(byte)).wrapping_mul(0x0100_0193));
    state.written = (all + size, sum, most.max(size));
    size
}
unsafe extern "C" fn close(file: isize) -> i32 {
    let state = state();
    if file >= TARGET {
        state.out += &format!("  Schließen Ziel {}\n", file - TARGET);
    } else {
        state.out += "  Schließen Archiv\n";
    }
    0
}
unsafe extern "C" fn seek(file: isize, by: i32, from: i32) -> i32 {
    let state = state();
    let length = state.data.len() as i32;
    let place = &mut state.places[file as usize - 1];
    *place = (by + match from { 0 => 0, 1 => *place as i32, _ => length }) as usize;
    *place as i32
}
unsafe extern "C" fn notify(kind: u32, notice: *mut Notice) -> isize {
    let notice = &mut *notice;
    let state = &mut *notice.user.cast::<State>();
    let text = |at: usize| if notice.names[at].is_null() { String::from("-") } else { format!("{:?}", CStr::from_ptr(notice.names[at])) };
    let Notice { size, date, time, flags, set, cabinet, folder, error, .. } = *notice;
    state.seen[kind as usize] += 1;
    let count = state.seen[kind as usize];
    let mut answer = 1;
    match kind {
        0 => state.out += &format!("  Archiv {} {} {} Satz {set} Nummer {cabinet}\n", text(0), text(1), text(2)),
        1 => state.out += &format!("  Rest von {} {} {}\n", text(0), text(1), text(2)),
        2 => {
            state.out += &format!("  Datei {} {size} Bytes {flags:x} Ordner {folder} Zeit {}\n", text(0), date != 0 && time < 0xc000);
            state.written = (0, 0x811c_9dc5, 0);
            answer = TARGET + count as isize;
        }
        3 => {
            state.out += &format!("  Fertig {} Ziel {} Starten {size} {flags:x} Ordner {folder}, geschrieben {:?}\n", text(0), notice.file - TARGET, state.written);
        }
        4 => {
            state.out += &format!("  Nächstes {} {} {} Fehler {error}\n", text(0), text(1), text(2));
            answer = -1;
        }
        _ => {
            state.out += &format!("  Zählen {size} Satz {set} Ordner {folder}\n");
            answer = 0;
        }
    }
    state.answers.iter().find(|one| one.0 == kind && one.1 == count).map_or(answer, |one| one.2)
}

unsafe fn copy(what: &str, data: &[u8], change: impl FnOnce(&mut State)) -> String {
    STATE = Some(State { data: data.into(), ..State::default() });
    change(state());
    let mut error = [0x77; 3];
    let context = FDICreate(reserve, free, open, read, write, close, seek, -1, &mut error);
    let mut out = format!("{what}: angelegt {} {error:?}\n", !context.is_null());
    state().places.push(0);
    let mut about = About::default();
    let known = FDIIsCabinet(context, 1, &mut about);
    let About { size, folders, files, set, number, flags } = about;
    out += &format!("  Ist eines: {known} {size} Bytes, {folders} Ordner, {files} Dateien, Satz {set} Nummer {number} {flags:?} {error:?}\n");
    error = [0; 3];
    let result = FDICopy(context, c"archiv.cab".as_ptr(), c"weg\\".as_ptr(), 0, notify, 0, (&raw mut *state()).cast());
    out += &state().out;
    // Welche Art von Fehler, sagt nur bei der Fassung etwas Festes.
    out += &format!("  Ergebnis {result} {error:?}, zu {}\n", FDIDestroy(context));
    out
}
pub unsafe fn run() -> String {
    const ZIP: &[u8] = include_bytes!("../../../ordner/test/zip.cab");
    const LZX: &[u8] = include_bytes!("../../../ordner/test/lzx.cab");
    const PLAIN: &[u8] = include_bytes!("../../../ordner/test/ohne.cab");
    let mut out = String::new();
    for (name, data) in [("MSZIP", ZIP), ("LZX", LZX), ("Ungepackt", PLAIN)] {
        out += &copy(name, data, |_| {});
        // Nur die vorletzte Datei, davor muss trotzdem alles durch den Entpacker.
        out += &copy(&format!("{name} auslassen"), data, |state| state.answers = [(2, 1, 0), (2, 3, 0), (2, 4, 0)].into());
    }
    let changed = |at: usize, value: u8| {
        let mut data = ZIP.to_vec();
        data[at] = value;
        data
    };
    out += &copy("Nach der ersten Datei abbrechen", ZIP, |state| state.answers = [(3, 1, 0)].into());
    out += &copy("Beim Schließen -1", ZIP, |state| state.answers = [(3, 1, -1)].into());
    out += &copy("Bei der zweiten abbrechen", ZIP, |state| state.answers = [(2, 2, -1)].into());
    out += &copy("Archiv ablehnen", ZIP, |state| state.answers = [(0, 1, -1)].into());
    out += &copy("Archiv mit 0", ZIP, |state| state.answers = [(0, 1, 0)].into());
    out += &copy("Schreiben geht nicht", ZIP, |state| state.fails_writing = true);
    out += &copy("Nicht da", ZIP, |state| state.is_missing = true);
    out += &copy("Leer", b"", |_| {});
    out += &copy("Kein Archiv", &changed(0, b'X'), |_| {});
    out += &copy("Fassung 1.4", &changed(24, 4), |_| {});
    out += &copy("Fassung 2.3", &changed(25, 2), |_| {});
    out += &copy("Quantum mit Fenster 0", &changed(42, 2), |_| {});
    out += &copy("Unbekannte Art", &changed(42, 5), |_| {});
    let blocks = usize::from(ZIP[36]) | usize::from(ZIP[37]) << 8;
    out += &copy("Prüfsumme falsch", &changed(blocks, !ZIP[blocks]), |_| {});
    let mut data = ZIP.to_vec();
    data[blocks..blocks + 4].fill(0); // keine Prüfsumme
    out += &copy("Ohne Prüfsumme", &data, |_| {});
    data[blocks + 8] = b'X';
    out += &copy("Kaputt ohne Prüfsumme", &data, |_| {});
    out += &copy("Ende fehlt", &ZIP[..ZIP.len() - 5000], |_| {});
    out += &copy("Nur der Anfang", &ZIP[..60], |_| {});
    out += &copy("Mehr dahinter", &[ZIP, &[1; 99]].concat(), |_| {});
    STATE = None;
    out
}
