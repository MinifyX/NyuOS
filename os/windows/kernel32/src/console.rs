// SPDX-License-Identifier: GPL-2.0-or-later
//! Konsole. Text ist überall UTF-8.
use crate::*;
use alloc::{format, string::String, vec};
use client::Mutex;
use core::{ptr::null_mut, sync::atomic::{AtomicBool, Ordering::Relaxed}};
use nt::{console::KEEP, offset::*, system::PROCESS_CONSOLE, FILE_DEVICE_CONSOLE};

pub const INPUT: u32 = -10i32 as u32;
pub const OUTPUT: u32 = -11i32 as u32;
const ERRORS: u32 = -12i32 as u32;

fn place(which: u32) -> Option<*mut Word> {
    Some(base::parameters(match which {
        INPUT => PARAMETERS_STDIN,
        OUTPUT => PARAMETERS_STDOUT,
        ERRORS => PARAMETERS_STDERR,
        _ => return None,
    }))
}
#[bridge::export]
pub unsafe extern "system" fn GetStdHandle(which: u32) -> u64 {
    match place(which) {
        Some(place) => client::sign(place.read()),
        None => {
            fail(6);
            INVALID_HANDLE
        }
    }
}
#[bridge::export]
pub unsafe extern "system" fn SetStdHandle(which: u32, handle: u64) -> i32 {
    match place(which) {
        Some(place) => {
            place.write(handle as Word);
            1
        }
        None => fail(6),
    }
}

unsafe fn check(handle: u64) -> bool {
    match file::device(handle) {
        Ok(FILE_DEVICE_CONSOLE) => true,
        _ => {
            fail(6);
            false
        }
    }
}
/// Einstellung, Spalten, Zeilen, Schreibstelle und ob sie zu sehen ist. Mit `mode` wird sie geändert, wenn es das hier gibt.
pub unsafe fn control(handle: u64, mode: u32) -> Option<[u32; 6]> {
    if !check(handle) {
        return None;
    }
    let mut state = [0; 6];
    // Eingabe erkennt man daran, dass man das Handle lesen darf.
    let status = match NyuControlConsole(handle, 0, mode, &mut state) {
        Status::ACCESS_DENIED => NyuControlConsole(handle, 1, mode, &mut state),
        status => status,
    };
    (done(status) != 0).then_some(state)
}
#[bridge::export]
pub unsafe extern "system" fn GetConsoleMode(handle: u64, mode: *mut u32) -> i32 {
    let Some(state) = control(handle, KEEP) else { return 0 };
    mode.write(state[0]);
    1
}
#[bridge::export]
pub unsafe extern "system" fn SetConsoleMode(handle: u64, mode: u32) -> i32 {
    if mode == KEEP {
        return fail(ERROR_INVALID_PARAMETER);
    }
    control(handle, mode).is_some().into()
}
#[bridge::export]
pub unsafe extern "system" fn WriteConsoleA(handle: u64, buffer: *const u8, length: u32, count: *mut u32,
    _reserved: u64) -> i32 {
    if !check(handle) {
        return 0;
    }
    file::WriteFile(handle, buffer, length, count, null_mut())
}
#[bridge::export]
pub unsafe extern "system" fn WriteConsoleW(handle: u64, buffer: *const u16, length: u32, count: *mut u32,
    _reserved: u64) -> i32 {
    if !check(handle) {
        return 0;
    }
    let text = if length == 0 { &[] } else { core::slice::from_raw_parts(buffer, length as usize) };
    let bytes = narrow(text);
    let written = file::WriteFile(handle, bytes.as_ptr(), bytes.len() as u32, null_mut(), null_mut());
    if !count.is_null() {
        count.write(if written != 0 { length } else { 0 });
    }
    written
}
/// The number of our console and everybody in there
unsafe fn company() -> Vec<u32> {
    let mut all = vec![0u32; 64];
    loop {
        let (length, mut needed) = (4 * all.len() as u32, 0);
        let status = NtQueryInformationProcess(u64::MAX, PROCESS_CONSOLE, all.as_mut_ptr().cast(), length, &mut needed);
        match status {
            Status::SUCCESS => {
                all.truncate(needed as usize / 4);
                return all;
            }
            // Somebody may join in between, so leave some room.
            Status::INFO_LENGTH_MISMATCH if needed > length => all.resize(needed as usize / 4 + 16, 0),
            _ => return Vec::new(),
        }
    }
}
/// A console is a tab here, so no window belongs to it alone. As in the Windows Terminal, programs still get a number: some tell
/// consoles apart by it, and without one they think there is none. Whoever wants to hide or move that window hears that it is not there.
#[bridge::export]
pub unsafe extern "system" fn GetConsoleWindow() -> u64 {
    const FIRST: u32 = 0x4e00_0000;
    match company().first() {
        Some(&number) if number != 0 => (FIRST | number & 0xff_ffff).into(),
        _ => 0,
    }
}
#[bridge::export]
pub unsafe extern "system" fn GetConsoleProcessList(list: *mut u32, length: u32) -> u32 {
    if list.is_null() || length == 0 {
        fail(ERROR_INVALID_PARAMETER);
        return 0;
    }
    let all = company();
    let Some((_, all)) = all.split_first().filter(|(&number, _)| number != 0) else {
        fail(6);
        return 0;
    };
    // If they do not fit, the caller only hears how many there are.
    if all.len() <= length as usize {
        list.copy_from_nonoverlapping(all.as_ptr(), all.len());
    }
    all.len() as u32
}
/// CONSOLE_READCONSOLE_CONTROL
#[repr(C)]
pub struct Control {
    size: u32,
    /// So viele Zeichen stehen schon in der Zeile.
    given: u32,
    /// Diese Steuerzeichen geben sie sofort zurück, je Zeichen ein Bit.
    wake: u32,
    /// Umschalttaste und Ähnliches dabei
    keys: u32,
}
pub const ABORTED: u32 = 995;
#[bridge::export]
pub unsafe extern "system" fn ReadConsoleW(handle: u64, buffer: *mut u16, length: u32, count: *mut u32,
    control: *mut Control) -> i32 {
    if !check(handle) {
        return 0;
    }
    // Was schon in der Zeile steht, hat das Programm selbst angezeigt.
    let (mut given, mut wake) = (Vec::new(), 0);
    if !control.is_null() {
        if (*control).size != 16 || (*control).given > length {
            return fail(ERROR_INVALID_PARAMETER);
        }
        given = narrow(core::slice::from_raw_parts(buffer, (*control).given as usize));
        wake = (*control).wake;
        if given.len() > length as usize {
            return fail(ERROR_INVALID_PARAMETER);
        }
    }
    // Ein Zeichen in UTF-8 wird nie zu mehr Einheiten in UTF-16, es passt also immer.
    let mut bytes = alloc::vec![0; length as usize];
    bytes[..given.len()].copy_from_slice(&given);
    let mut result = [0; 2];
    match NyuReadConsole(handle, &[given.len() as u32, wake], bytes.as_mut_ptr(), length, &mut result) {
        Status::SUCCESS => {}
        // Strg+C
        Status::CANCELLED => {
            count.write(0);
            set_last_error(ABORTED);
            return 1;
        }
        status => return done(status),
    }
    let [used, state] = result;
    if !control.is_null() {
        const SHIFT: u32 = 0x10;
        (*control).keys = if state & 2 != 0 { SHIFT } else { 0 };
    }
    let target = core::slice::from_raw_parts_mut(buffer, length as usize);
    count.write(match length {
        0 => 0,
        _ => text::put(text::utf16(text::from_utf8(&bytes[..used as usize])), target).unwrap_or(0) as u32,
    });
    // Vielleicht ein Kennwort. Der Puffer liegt danach frei im Heap.
    bytes.iter_mut().for_each(|byte| core::ptr::write_volatile(byte, 0));
    1
}
#[bridge::export]
pub unsafe extern "system" fn ReadConsoleA(handle: u64, buffer: *mut u8, length: u32, count: *mut u32,
    _control: u64) -> i32 {
    i32::from(check(handle) && file::ReadFile(handle, buffer, length, count, null_mut()) != 0)
}

pub const UTF8: u32 = 65001;
#[bridge::export]
pub extern "system" fn GetConsoleCP() -> u32 {
    UTF8
}
#[bridge::export]
pub extern "system" fn GetConsoleOutputCP() -> u32 {
    UTF8
}
#[bridge::export]
pub extern "system" fn SetConsoleCP(page: u32) -> i32 {
    if page == UTF8 { 1 } else { fail(ERROR_INVALID_PARAMETER) }
}
#[bridge::export]
pub extern "system" fn SetConsoleOutputCP(page: u32) -> i32 {
    SetConsoleCP(page)
}
type Handler = unsafe extern "system" fn(u32) -> i32;
/// Wer bei Strg+C gefragt werden will, der Letzte zuerst
static HANDLERS: Mutex<Vec<Handler>> = Mutex::new(Vec::new());
static IGNORED: AtomicBool = AtomicBool::new(false);
static WATCHED: AtomicBool = AtomicBool::new(false);

/// Fragt alle, bis sich einer darum gekümmert hat. Will keiner, endet das Programm.
unsafe fn interrupted(event: u32) {
    if event == 0 && IGNORED.load(Relaxed) {
        return;
    }
    let all: Vec<Handler> = HANDLERS.lock().iter().rev().copied().collect();
    if !all.into_iter().any(|handler| handler(event) != 0) {
        RtlExitUserProcess(Status::CONTROL_C_EXIT);
    }
}
unsafe extern "system" fn watch(mut seen: u32) -> u32 {
    loop {
        let before = seen;
        if NyuWaitBreak(&mut seen, u32::MAX) != Status::SUCCESS {
            return 0;
        }
        if seen != before {
            interrupted(0);
        }
    }
}
/// Meldet Strg+C an `handler`, auf einem eigenen Thread. Ohne `handler` geht es nur darum, es zu übergehen oder nicht.
#[bridge::export]
pub unsafe extern "system" fn SetConsoleCtrlHandler(handler: Option<Handler>, add: i32) -> i32 {
    match (handler, add != 0) {
        (None, on) => IGNORED.store(on, Relaxed),
        (Some(handler), true) => HANDLERS.lock().push(handler),
        (Some(handler), false) => {
            let mut all = HANDLERS.lock();
            let Some(at) = all.iter().rposition(|&other| other as usize == handler as usize) else {
                drop(all);
                return fail(ERROR_INVALID_PARAMETER);
            };
            all.remove(at);
        }
    }
    if add != 0 && !WATCHED.swap(true, Relaxed) {
        // Erst danach gilt: Der Kernel beendet uns dabei nicht mehr.
        let mut seen = 0;
        NyuWaitBreak(&mut seen, 0);
        let thread = process::CreateThread(0, 0, watch as *const () as u64, seen.into(), 0, null_mut());
        if thread == 0 {
            WATCHED.store(false, Relaxed);
            return 0;
        }
        NtClose(thread);
    }
    1
}
/// Löst Strg+C oder Strg+Untbr selbst aus. Das geht nur im eigenen Programm.
#[bridge::export]
pub unsafe extern "system" fn GenerateConsoleCtrlEvent(event: u32, _group: u32) -> i32 {
    if event > 1 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    unsafe extern "system" fn run(event: u32) -> u32 {
        interrupted(event);
        0
    }
    match process::CreateThread(0, 0, run as *const () as u64, event.into(), 0, null_mut()) {
        0 => 0,
        thread => {
            NtClose(thread);
            1
        }
    }
}
#[bridge::export]
pub unsafe extern "system" fn SetConsoleTitleW(title: *const u16) -> i32 {
    set_title(text::slice(title))
}
unsafe fn set_title(title: &[u16]) -> i32 {
    // Mehr passt ohnehin auf keinen Tab.
    if done(NyuSetConsoleTitle(&nt::Text::new(&title[..title.len().min(250)]))) == 0 {
        return 0;
    }
    *TITLE.lock() = Some(title.into());
    1
}
/// Wie dieses Programm die Konsole genannt hat
static TITLE: Mutex<Option<Vec<u16>>> = Mutex::new(None);
/// Vorher heißt sie wie das Programm selbst, so wie ein neues Fenster bei Windows.
unsafe fn title(own: bool) -> Vec<u16> {
    if let Some(title) = TITLE.lock().clone().filter(|_| !own) {
        return title;
    }
    let mut path = alloc::vec![0; 1024];
    let used = module::GetModuleFileNameW(0, path.as_mut_ptr(), path.len() as u32);
    path.truncate(used as usize);
    path
}
/// Kürzt, was nicht passt, und liefert die Länge ohne die Null am Ende.
unsafe fn give_title(own: bool, to: *mut u16, length: u32) -> u32 {
    let title = title(own);
    if length == 0 {
        return 0;
    }
    let used = title.len().min(length as usize - 1);
    core::ptr::copy_nonoverlapping(title.as_ptr(), to, used);
    to.add(used).write(0);
    set_last_error(0);
    used as u32
}
unsafe fn give_title_narrow(own: bool, to: *mut u8, length: u32) -> u32 {
    let title = narrow(&title(own));
    if length == 0 {
        return 0;
    }
    // Nie mitten in einem Zeichen aufhören
    let mut used = title.len().min(length as usize - 1);
    while used < title.len() && title[used] & 0xc0 == 0x80 {
        used -= 1;
    }
    core::ptr::copy_nonoverlapping(title.as_ptr(), to, used);
    to.add(used).write(0);
    set_last_error(0);
    used as u32
}
#[bridge::export]
pub unsafe extern "system" fn GetConsoleTitleW(title: *mut u16, length: u32) -> u32 {
    give_title(false, title, length)
}
#[bridge::export]
pub unsafe extern "system" fn GetConsoleTitleA(title: *mut u8, length: u32) -> u32 {
    give_title_narrow(false, title, length)
}
#[bridge::export]
pub unsafe extern "system" fn GetConsoleOriginalTitleW(title: *mut u16, length: u32) -> u32 {
    give_title(true, title, length)
}
#[bridge::export]
pub unsafe extern "system" fn GetConsoleOriginalTitleA(title: *mut u8, length: u32) -> u32 {
    give_title_narrow(true, title, length)
}

/// CONSOLE_CURSOR_INFO: Höhe in Prozent und ob sie zu sehen ist. Wie hoch sie wirklich ist, bestimmt der Benutzer, hier steht, was das
/// Programm wollte.
#[repr(C)]
pub struct Cursor {
    size: u32,
    visible: i32,
}
static CURSOR: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(25);
/// Dasselbe wie `control`, aber nur für die Ausgabe
unsafe fn output(handle: u64, mode: u32) -> Option<[u32; 6]> {
    if !check(handle) {
        return None;
    }
    let mut state = [0; 6];
    match NyuControlConsole(handle, 1, mode, &mut state) {
        Status::ACCESS_DENIED => {
            fail(6);
            None
        }
        status => (done(status) != 0).then_some(state),
    }
}
#[bridge::export]
pub unsafe extern "system" fn GetConsoleCursorInfo(handle: u64, info: *mut Cursor) -> i32 {
    let Some(state) = output(handle, KEEP) else { return 0 };
    info.write(Cursor { size: CURSOR.load(Relaxed), visible: (state[5] != 0).into() });
    1
}
#[bridge::export]
pub unsafe extern "system" fn SetConsoleCursorInfo(handle: u64, info: *const Cursor) -> i32 {
    use nt::console::{SEQUENCES, USUAL_OUTPUT};
    let Some(state) = output(handle, KEEP) else { return 0 };
    let Cursor { size, visible } = info.read();
    if !(1..=100).contains(&size) {
        return fail(ERROR_INVALID_PARAMETER);
    }
    CURSOR.store(size, Relaxed);
    if (state[5] != 0) == (visible != 0) {
        return 1;
    }
    // Wie bei den Farben: Ohne die Steuerfolgen wäre sie gleich wieder da.
    if state[0] & SEQUENCES == 0 && output(handle, state[0] | USUAL_OUTPUT | SEQUENCES).is_none() {
        return 0;
    }
    let text = if visible != 0 { "\u{1b}[?25h" } else { "\u{1b}[?25l" };
    file::WriteFile(handle, text.as_ptr(), text.len() as u32, null_mut(), null_mut())
}
/// Größer, als das Fenster gerade ist, versprechen wir nichts.
#[bridge::export]
pub unsafe extern "system" fn GetLargestConsoleWindowSize(handle: u64) -> u32 {
    output(handle, KEEP).map_or(0, |state| state[1] | state[2] << 16)
}

/// INPUT_RECORD: erst die Art, bei Tasten dann gedrückt, wie oft, die Nummern, das Zeichen und was gehalten wird
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct InputRecord {
    kind: u16,
    gap: u16,
    words: [u16; 8],
}
const KEY_EVENT: u16 = 1;
impl InputRecord {
    fn new([kind, first, second, held]: nt::console::KeyRecord) -> Self {
        use nt::console::{RECORD_DOWN, RECORD_KEY};
        let words = match kind {
            RECORD_KEY => {
                let (held, down) = (held & !RECORD_DOWN, u16::from(held & RECORD_DOWN != 0));
                [down, 0, 1, first as u16, (first >> 16) as u16, second as u16, held as u16, (held >> 16) as u16]
            }
            _ => [first as u16, second as u16, 0, 0, 0, 0, 0, 0],
        };
        InputRecord { kind: kind as u16, gap: 0, words }
    }
    fn is_key(&self) -> bool {
        self.kind == KEY_EVENT
    }
    /// Für `ReadConsoleInputA`. Ein Byte fasst hier nur ASCII.
    fn narrow(mut self) -> Self {
        if self.is_key() && self.words[5] >= 0x80 {
            self.words[5] = b'?'.into();
        }
        self
    }
}
/// Holt oder zeigt Tasten, höchstens 256 auf einmal. Liefert, wie viele es sind und wie viele noch warten.
unsafe fn keys(handle: u64, action: u32, records: *mut InputRecord, count: u32, narrow: bool) -> Option<[u32; 2]> {
    if !check(handle) {
        return None;
    }
    let mut found = alloc::vec![[0u32; 4]; count.min(256) as usize];
    let mut result = [0; 2];
    match NyuConsoleKeys(handle, action, found.as_mut_ptr(), found.len() as u32, &mut result) {
        // So antwortet Windows auch bei einem Handle der Ausgabe.
        Status::ACCESS_DENIED => {
            fail(6);
            return None;
        }
        status => if done(status) == 0 {
            return None;
        },
    }
    for (i, &record) in found[..result[0] as usize].iter().enumerate() {
        let record = InputRecord::new(record);
        records.add(i).write(if narrow { record.narrow() } else { record });
    }
    Some(result)
}
#[bridge::export]
pub unsafe extern "system" fn GetNumberOfConsoleInputEvents(handle: u64, count: *mut u32) -> i32 {
    let Some([_, left]) = keys(handle, nt::console::KEYS_PEEK, null_mut(), 0, false) else { return 0 };
    count.write(left);
    1
}
#[bridge::export]
pub unsafe extern "system" fn FlushConsoleInputBuffer(handle: u64) -> i32 {
    keys(handle, nt::console::KEYS_FLUSH, null_mut(), 0, false).is_some().into()
}
unsafe fn read_keys(handle: u64, records: *mut InputRecord, length: u32, count: *mut u32, flags: u32, narrow: bool) -> i32 {
    const KEEP_THEM: u32 = 1;
    const NO_WAIT: u32 = 2;
    use nt::console::{KEYS_PEEK, KEYS_TAKE};
    if flags & !(KEEP_THEM | NO_WAIT) != 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    // Ohne zu warten: Was schon da ist, holt niemand anderes weg, denn die Eingabe gehört immer nur einem.
    let waits = flags & NO_WAIT == 0;
    if flags & KEEP_THEM == 0 && !waits {
        match keys(handle, KEYS_PEEK, null_mut(), 0, false) {
            None => return 0,
            Some([_, 0]) => {
                count.write(0);
                return 1;
            }
            _ => {}
        }
    }
    let Some([found, _]) = keys(handle, if flags & KEEP_THEM != 0 { KEYS_PEEK } else { KEYS_TAKE }, records, length, narrow) else { return 0 };
    count.write(found);
    1
}
#[bridge::export]
pub unsafe extern "system" fn ReadConsoleInputW(handle: u64, records: *mut InputRecord, length: u32, count: *mut u32) -> i32 {
    read_keys(handle, records, length, count, 0, false)
}
#[bridge::export]
pub unsafe extern "system" fn ReadConsoleInputA(handle: u64, records: *mut InputRecord, length: u32, count: *mut u32) -> i32 {
    read_keys(handle, records, length, count, 0, true)
}
#[bridge::export]
pub unsafe extern "system" fn PeekConsoleInputW(handle: u64, records: *mut InputRecord, length: u32, count: *mut u32) -> i32 {
    read_keys(handle, records, length, count, 1, false)
}
#[bridge::export]
pub unsafe extern "system" fn PeekConsoleInputA(handle: u64, records: *mut InputRecord, length: u32, count: *mut u32) -> i32 {
    read_keys(handle, records, length, count, 1, true)
}
#[bridge::export]
pub unsafe extern "system" fn ReadConsoleInputExW(handle: u64, records: *mut InputRecord, length: u32, count: *mut u32, flags: u16) -> i32 {
    read_keys(handle, records, length, count, flags.into(), false)
}
#[bridge::export]
pub unsafe extern "system" fn ReadConsoleInputExA(handle: u64, records: *mut InputRecord, length: u32, count: *mut u32, flags: u16) -> i32 {
    read_keys(handle, records, length, count, flags.into(), true)
}
/// Nur Tasten und nur für sich selbst: Ein anderes Programm bekommt sie nie zu lesen, auch keine Eingabezeile.
#[bridge::export]
pub unsafe extern "system" fn WriteConsoleInputW(handle: u64, records: *const InputRecord, length: u32, count: *mut u32) -> i32 {
    use nt::console::*;
    if !check(handle) {
        return 0;
    }
    let given = if length == 0 { &[] } else { core::slice::from_raw_parts(records, length as usize) };
    // Maus, Menü und Fokus meldet unsere Konsole nicht.
    if length > 256 || given.iter().any(|record| !record.is_key()) {
        return fail(ERROR_NOT_SUPPORTED);
    }
    let keys: Vec<KeyRecord> = given.iter().map(|record| {
        let [down, high, _, code, scan, unit, held, more] = record.words;
        [RECORD_KEY, u32::from(code) | u32::from(scan) << 16, unit.into(), (u32::from(held) | u32::from(more) << 16) & !RECORD_DOWN
            | if down | high != 0 { RECORD_DOWN } else { 0 }]
    }).collect();
    let mut result = [0; 2];
    if done(NyuConsoleKeys(handle, KEYS_PUT, keys.as_ptr().cast_mut(), keys.len() as u32, &mut result)) == 0 {
        return 0;
    }
    count.write(result[0]);
    1
}
#[bridge::export]
pub unsafe extern "system" fn SetConsoleTitleA(title: *const u8) -> i32 {
    set_title(&wide(title))
}

/// Womit gerade geschrieben wird, nach dem Ende ist alles wie vorher.
static COLORS: core::sync::atomic::AtomicU16 = core::sync::atomic::AtomicU16::new(7);
pub fn colors() -> i16 {
    COLORS.load(Relaxed) as i16
}
#[bridge::export]
pub unsafe extern "system" fn SetConsoleTextAttribute(handle: u64, colors: u16) -> i32 {
    use nt::console::SEQUENCES;
    const REVERSE: u16 = 0x4000;
    const UNDERLINED: u16 = 0x8000;
    let Some(state) = control(handle, KEEP) else { return 0 };
    // Bei Windows ist Bit 0 Blau, in den Steuerfolgen Rot.
    let color = |bits: u16| (bits & 1) << 2 | bits & 2 | bits >> 2 & 1;
    let mut text = String::from("\u{1b}[0");
    if colors & 15 != 7 {
        text += &format!(";{}", color(colors) + if colors & 8 != 0 { 90 } else { 30 });
    }
    if colors >> 4 & 15 != 0 {
        text += &format!(";{}", color(colors >> 4) + if colors & 0x80 != 0 { 100 } else { 40 });
    }
    text += if colors & UNDERLINED != 0 { ";4" } else { "" };
    text += if colors & REVERSE != 0 { ";7m" } else { "m" };
    // Ab hier gelten für dieses Programm die Steuerfolgen, sonst wäre die Farbe gleich wieder weg. Zeichen schreibt es weiter wie bisher.
    if state[0] & SEQUENCES == 0 && control(handle, state[0] | nt::console::USUAL_OUTPUT | SEQUENCES).is_none() {
        return 0;
    }
    COLORS.store(colors, Relaxed);
    file::WriteFile(handle, text.as_ptr(), text.len() as u32, null_mut(), null_mut())
}
/// Die Konsole ist immer ein Fenster, nie der ganze Bildschirm.
#[bridge::export]
pub unsafe extern "system" fn GetConsoleDisplayMode(mode: *mut u32) -> i32 {
    mode.write(0);
    1
}
/// COORD: Spalte in der unteren Hälfte, Zeile in der oberen, beide ab 0
#[bridge::export]
pub unsafe extern "system" fn SetConsoleCursorPosition(handle: u64, place: u32) -> i32 {
    use nt::console::SEQUENCES;
    let Some(state) = control(handle, KEEP) else { return 0 };
    let (column, row) = (place & 0xffff, place >> 16);
    if column >= state[1] || row >= state[2] {
        return fail(ERROR_INVALID_PARAMETER);
    }
    if state[0] & SEQUENCES == 0 && control(handle, state[0] | nt::console::USUAL_OUTPUT | SEQUENCES).is_none() {
        return 0;
    }
    let text = format!("\u{1b}[{};{}H", row + 1, column + 1);
    let done = file::WriteFile(handle, text.as_ptr(), text.len() as u32, null_mut(), null_mut());
    control(handle, state[0]);
    done
}

const E_INVALIDARG: u32 = 0x8007_0057;
fn result_of(status: Status) -> u32 {
    if failed(status) { 0x8007_0000 | client::last_error() } else { 0 }
}
/// A console nobody sees. Another program shows it: it reads from `output` what the programs write, as text with control sequences, and
/// writes to `input` what was typed. `size` like a COORD. Those flags Windows does not explain change nothing here.
#[bridge::export]
pub unsafe extern "system" fn CreatePseudoConsole(size: u32, input: u64, output: u64, flags: u32, console: *mut Word) -> u32 {
    const INHERIT_CURSOR: u32 = 1;
    if console.is_null() {
        return E_INVALIDARG;
    }
    console.write(0);
    if size & 0xffff == 0 || size >> 16 == 0 {
        return E_INVALIDARG;
    }
    let mut state = [output as u32, (output >> 32) as u32, flags & INHERIT_CURSOR, 0, 0, 0];
    let status = NyuControlConsole(input, nt::console::PSEUDO_NEW, size, &mut state);
    let result = result_of(status);
    if result == 0 {
        console.write((u64::from(state[0]) | u64::from(state[1]) << 32) as Word);
    }
    result
}
#[bridge::export]
pub unsafe extern "system" fn ResizePseudoConsole(console: u64, size: u32) -> u32 {
    if console == 0 {
        return E_INVALIDARG;
    }
    if size & 0xffff == 0 || size >> 16 == 0 {
        return 0; // Windows says that as well and leaves the size alone.
    }
    result_of(NyuControlConsole(console, nt::console::PSEUDO_SIZE, size, &mut [0; 6]))
}
/// Whatever still runs inside ends. What it wrote can still be read.
#[bridge::export]
pub unsafe extern "system" fn ClosePseudoConsole(console: u64) {
    if console != 0 {
        NtClose(console);
    }
}
