// SPDX-License-Identifier: GPL-2.0-or-later
//! Dateien: einfache Nummern (`_open`) und gepufferte Ströme (`fopen`).
use crate::*;
use alloc::{boxed::Box, vec::Vec};
use base::text;
use client::{Guard, Mutex};
use core::{cell::UnsafeCell, ptr::null_mut};

const END: i32 = -1;
const TEXT: i32 = 0x4000;
const BINARY: i32 = 0x8000;
const APPEND: i32 = 0x8;
const CREATE: i32 = 0x100;
const TRUNCATE: i32 = 0x200;
const EXCLUSIVE: i32 = 0x400;
const DISK: u32 = 1;
const DEVICE: u32 = 2;
const PIPE: u32 = 3;

/// Offene Datei hinter einer Nummer
#[derive(Clone, Copy)]
struct Open {
    handle: u64,
    text: bool,
    append: bool,
    kind: u32,
}
static OPEN: Mutex<Vec<Option<Open>>> = Mutex::new(Vec::new());
pub const MOST_FILES: usize = 512;

fn open_file(number: i32) -> Option<Open> {
    let file = usize::try_from(number).ok().and_then(|i| OPEN.lock().get(i).copied().flatten());
    if file.is_none() {
        set_errno(code::EBADF);
    }
    file
}
fn add(file: Open) -> i32 {
    let mut all = OPEN.lock();
    let free = all.iter().skip(3).position(|place| place.is_none()).map_or(all.len(), |at| at + 3);
    if free >= MOST_FILES {
        set_errno(code::EMFILE);
        return -1;
    }
    if free == all.len() { all.push(Some(file)) } else { all[free] = Some(file) }
    free as i32
}

pub fn prepare() {
    let mut all = OPEN.lock();
    for i in 0..3 {
        let handle = unsafe { GetStdHandle((-10 - i) as u32) };
        let kind = if handle == 0 { 0 } else { unsafe { GetFileType(handle) } };
        all.push((kind != 0).then_some(Open { handle, text: true, append: false, kind }));
        let stream = Stream { file: i, reads: i == 0, writes: i != 0, ..Stream::new() };
        unsafe { __iob_func().add(i as usize).write(File::new(stream)) };
    }
}

unsafe fn write_all(file: Open, mut bytes: &[u8]) -> bool {
    if file.append {
        SetFilePointerEx(file.handle, 0, null_mut(), 2);
    }
    while !bytes.is_empty() {
        let mut used = 0;
        let part = bytes.len().min(1 << 20) as u32;
        if WriteFile(file.handle, bytes.as_ptr(), part, &mut used, 0) == 0 || used == 0 {
            set_system_error();
            return false;
        }
        bytes = &bytes[used as usize..];
    }
    true
}
/// Im Textmodus wird aus jedem Zeilenende das von Windows.
unsafe fn write(file: Open, bytes: &[u8]) -> bool {
    if !file.text || !bytes.contains(&b'\n') {
        return write_all(file, bytes);
    }
    let mut converted = Vec::with_capacity(bytes.len() + bytes.len() / 16);
    for &byte in bytes {
        if byte == b'\n' {
            converted.push(b'\r');
        }
        converted.push(byte);
    }
    write_all(file, &converted)
}
/// Liest und macht im Textmodus aus Zeilenenden von Windows einfache. `None` bei Fehler.
unsafe fn read(file: Open, buffer: &mut [u8]) -> Option<usize> {
    let raw = |buffer: &mut [u8]| {
        let mut used = 0;
        let length = buffer.len().min(1 << 30) as u32;
        if ReadFile(file.handle, buffer.as_mut_ptr(), length, &mut used, 0) == 0 {
            // Bei einer Pipe ist das kein Fehler, sondern das Ende.
            if GetLastError() == 109 {
                return Some(0);
            }
            set_system_error();
            return None;
        }
        Some(used as usize)
    };
    loop {
        let mut used = raw(buffer)?;
        if !file.text || used == 0 {
            return Some(used);
        }
        // Strg+Z beendet Textdateien, so war es schon bei DOS.
        if let Some(end) = buffer[..used].iter().position(|&b| b == 0x1a) {
            if file.kind == DISK {
                SetFilePointerEx(file.handle, end as i64 - used as i64, null_mut(), 1);
            }
            used = end;
        }
        let mut kept = 0;
        for i in 0..used {
            let byte = buffer[i];
            if byte == b'\r' {
                if i + 1 < used {
                    if buffer[i + 1] == b'\n' {
                        continue;
                    }
                } else {
                    // Das nächste Zeichen fehlt noch. Es kann auch keines mehr geben.
                    let mut next = [0];
                    if raw(&mut next)? == 1 {
                        if next[0] == b'\n' {
                            buffer[kept] = b'\n';
                            kept += 1;
                            continue;
                        }
                        if file.kind == DISK {
                            SetFilePointerEx(file.handle, -1, null_mut(), 1);
                        }
                    }
                }
            }
            buffer[kept] = byte;
            kept += 1;
        }
        if kept > 0 || used == 0 {
            return Some(kept);
        }
    }
}

unsafe fn open(name: &[u16], flags: i32, mode: i32) -> i32 {
    open_shared(name, flags, mode, 0x40)
}
/// `share` = `_SH_…`: 0x10 niemand, 0x20 niemand schreibt, 0x30 niemand liest, 0x40 alle dürfen
unsafe fn open_shared(name: &[u16], flags: i32, mode: i32, share: i32) -> i32 {
    let share = match share {
        0x10 => 0,
        0x20 => 1,
        0x30 => 2,
        _ => 3,
    };
    const TEMPORARY: i32 = 0x40;
    const READ: u32 = 0x8000_0000;
    const WRITE: u32 = 0x4000_0000;
    let access = match flags & 3 {
        0 => READ,
        1 => WRITE,
        _ => READ | WRITE,
    };
    let disposition = match flags & (CREATE | TRUNCATE | EXCLUSIVE) {
        both if both & CREATE == 0 => if both & TRUNCATE != 0 { 5 } else { 3 },
        both if both & EXCLUSIVE != 0 => 1,
        both if both & TRUNCATE != 0 => 2,
        _ => 4,
    };
    // Nur beim Anlegen zählt `mode`: ohne Schreibrecht wird die Datei schreibgeschützt.
    let mut attributes = if flags & CREATE != 0 && old::allowed(mode) & 0o200 == 0 { 1 } else { 0x80 };
    if flags & TEMPORARY != 0 {
        attributes |= 0x400_0000; // FILE_FLAG_DELETE_ON_CLOSE
    }
    let name: Vec<u16> = name.iter().copied().chain([0]).collect();
    let handle = CreateFileW(name.as_ptr(), access, share, 0, disposition, attributes, 0);
    if handle == u64::MAX {
        set_system_error();
        return -1;
    }
    let text = match flags & (TEXT | BINARY) {
        0 => start::_fmode & BINARY == 0,
        mode => mode & BINARY == 0,
    };
    let number = add(Open { handle, text, append: flags & APPEND != 0, kind: GetFileType(handle) });
    if number < 0 {
        CloseHandle(handle);
    }
    number
}
pub fn wide(name: *const u8) -> Vec<u16> {
    text::utf16(text::from_utf8(unsafe { text::slice(name) })).collect()
}
#[bridge::export]
pub unsafe extern "C" fn _open(name: *const u8, flags: i32, mode: i32) -> i32 {
    open(&wide(name), flags, mode)
}
#[bridge::export]
pub unsafe extern "C" fn _wopen(name: *const u16, flags: i32, mode: i32) -> i32 {
    open(text::slice(name), flags, mode)
}
#[bridge::export]
pub unsafe extern "C" fn _close(number: i32) -> i32 {
    let Some(file) = open_file(number) else { return -1 };
    OPEN.lock()[number as usize] = None;
    connect_standard(number, 0);
    if !let_go(number, file.handle) {
        set_system_error();
        return -1;
    }
    0
}
/// Output and errors often are one handle, whoever starts a program passes it on twice. It stays open until both are closed.
unsafe fn let_go(number: i32, handle: u64) -> bool {
    let shared = matches!(number, 1 | 2) && OPEN.lock()[3 - number as usize].is_some_and(|other| other.handle == handle);
    shared || CloseHandle(handle) != 0
}
#[bridge::export]
pub unsafe extern "C" fn _read(number: i32, buffer: *mut u8, length: u32) -> i32 {
    let Some(file) = open_file(number) else { return -1 };
    if length == 0 {
        return 0;
    }
    let buffer = core::slice::from_raw_parts_mut(buffer, length as usize);
    read(file, buffer).map_or(-1, |used| used as i32)
}
#[bridge::export]
pub unsafe extern "C" fn _write(number: i32, buffer: *const u8, length: u32) -> i32 {
    let Some(file) = open_file(number) else { return -1 };
    if length == 0 {
        return 0;
    }
    if write(file, core::slice::from_raw_parts(buffer, length as usize)) { length as i32 } else { -1 }
}
#[bridge::export]
pub unsafe extern "C" fn _lseeki64(number: i32, distance: nt::FullSigned, from: i32) -> nt::FullSigned {
    let Some(file) = open_file(number) else { return -1 };
    if file.kind == PIPE {
        set_errno(code::ESPIPE);
        return -1;
    }
    let mut new = 0;
    if SetFilePointerEx(file.handle, distance, &mut new, from as u32) == 0 {
        set_system_error();
        return -1;
    }
    new
}
#[bridge::export]
pub unsafe extern "C" fn _lseek(number: i32, distance: i32, from: i32) -> i32 {
    _lseeki64(number, distance.into(), from) as i32
}
#[bridge::export]
pub extern "C" fn _isatty(number: i32) -> i32 {
    open_file(number).is_some_and(|file| file.kind == DEVICE).into()
}
#[bridge::export]
pub extern "C" fn _get_osfhandle(number: i32) -> u64 {
    open_file(number).map_or(u64::MAX, |file| file.handle)
}
#[bridge::export]
pub unsafe extern "C" fn _open_osfhandle(handle: u64, flags: i32) -> i32 {
    add(Open { handle, text: flags & TEXT != 0, append: flags & APPEND != 0, kind: GetFileType(handle) })
}
/// Liefert die alte Einstellung.
#[bridge::export]
pub extern "C" fn _setmode(number: i32, mode: i32) -> i32 {
    if mode != TEXT && mode != BINARY {
        set_errno(code::EINVAL);
        return -1;
    }
    let mut all = OPEN.lock();
    match usize::try_from(number).ok().and_then(|i| all.get_mut(i)) {
        Some(Some(file)) => {
            let old = core::mem::replace(&mut file.text, mode == TEXT);
            if old { TEXT } else { BINARY }
        }
        _ => {
            set_errno(code::EBADF);
            -1
        }
    }
}
#[bridge::export]
pub unsafe extern "C" fn _filelengthi64(number: i32) -> nt::FullSigned {
    let mut data = [0; 13];
    match open_file(number) {
        Some(file) if GetFileInformationByHandle(file.handle, &mut data) != 0 => {
            i64::from(data[8]) << 32 | i64::from(data[9])
        }
        Some(_) => {
            set_system_error();
            -1
        }
        None => -1,
    }
}

/// `_stat64`
#[repr(C)]
#[derive(Default)]
pub struct Facts {
    pub device: u32,
    pub number: u16,
    pub mode: u16,
    pub links: i16,
    pub owner: [i16; 2],
    pub same_device: u32,
    pub size: i64,
    pub accessed: i64,
    pub modified: i64,
    pub created: i64,
}
pub fn describe(attributes: u32, times: [u64; 3], size: u64) -> Facts {
    const DIRECTORY: u32 = 0x10;
    const READ_ONLY: u32 = 1;
    let kind = if attributes & DIRECTORY != 0 { 0x4000 | 0o111 } else { 0x8000 };
    let write = if attributes & READ_ONLY != 0 { 0 } else { 0o222 };
    // 0 heißt: Zeit unbekannt. Das wäre sonst das Jahr 1601.
    let [created, accessed, modified] = times.map(|time| match time {
        0 => 0,
        time => (time / 10_000_000) as i64 - time::EPOCH as i64,
    });
    Facts { device: 2, same_device: 2, links: 1, mode: kind | 0o444 | write, size: size as i64, created, accessed,
        modified, ..Facts::default() }
}
pub unsafe fn facts_by_name(name: &[u16], target: *mut Facts) -> i32 {
    let name: Vec<u16> = name.iter().copied().chain([0]).collect();
    let mut data = [0u32; 9];
    if GetFileAttributesExW(name.as_ptr(), 0, data.as_mut_ptr()) == 0 {
        set_system_error();
        return -1;
    }
    let long = |at: usize| u64::from(data[at + 1]) << 32 | u64::from(data[at]);
    target.write(describe(data[0], [long(1), long(3), long(5)], u64::from(data[7]) << 32 | u64::from(data[8])));
    0
}
#[bridge::export]
pub unsafe extern "C" fn _stat64(name: *const u8, target: *mut Facts) -> i32 {
    facts_by_name(&wide(name), target)
}
#[bridge::export]
pub unsafe extern "C" fn _wstat64(name: *const u16, target: *mut Facts) -> i32 {
    facts_by_name(text::slice(name), target)
}
#[bridge::export]
pub unsafe extern "C" fn _fstat64(number: i32, target: *mut Facts) -> i32 {
    let Some(file) = open_file(number) else { return -1 };
    if file.kind != DISK {
        let mode = if file.kind == PIPE { 0x1000 } else { 0x2000 | 0o666 };
        target.write(Facts { mode, links: 1, ..Facts::default() });
        return 0;
    }
    let mut data = [0; 13];
    if GetFileInformationByHandle(file.handle, &mut data) == 0 {
        set_system_error();
        return -1;
    }
    let long = |at: usize| u64::from(data[at + 1]) << 32 | u64::from(data[at]);
    target.write(describe(data[0], [long(1), long(3), long(5)], u64::from(data[8]) << 32 | u64::from(data[9])));
    0
}
pub unsafe fn worked(result: i32) -> i32 {
    if result != 0 {
        return 0;
    }
    set_system_error();
    -1
}
pub unsafe fn with_end(name: *const u8) -> Vec<u16> {
    let mut name = wide(name);
    name.push(0);
    name
}
#[bridge::export]
pub unsafe extern "C" fn remove(name: *const u8) -> i32 {
    worked(DeleteFileW(with_end(name).as_ptr()))
}
#[bridge::export]
pub unsafe extern "C" fn _unlink(name: *const u8) -> i32 {
    remove(name)
}
#[bridge::export]
pub unsafe extern "C" fn rename(from: *const u8, to: *const u8) -> i32 {
    worked(MoveFileW(with_end(from).as_ptr(), with_end(to).as_ptr()))
}
#[bridge::export]
pub unsafe extern "C" fn _mkdir(name: *const u8) -> i32 {
    worked(CreateDirectoryW(with_end(name).as_ptr(), 0))
}
#[bridge::export]
pub unsafe extern "C" fn _rmdir(name: *const u8) -> i32 {
    worked(RemoveDirectoryW(with_end(name).as_ptr()))
}
#[bridge::export]
pub unsafe extern "C" fn _chmod(name: *const u8, mode: i32) -> i32 {
    worked(SetFileAttributesW(with_end(name).as_ptr(), if mode & 0o200 == 0 { 1 } else { 0x80 }))
}
#[bridge::export]
pub unsafe extern "C" fn _access(name: *const u8, mode: i32) -> i32 {
    let mut facts = Facts::default();
    if _stat64(name, &mut facts) != 0 {
        return -1;
    }
    if mode & 2 != 0 && facts.mode & 0o200 == 0 {
        set_errno(code::EACCES);
        return -1;
    }
    0
}
/// Zeiten in Sekunden seit 1970: zuletzt gelesen, zuletzt geändert. Ohne Angabe: jetzt.
#[bridge::export]
pub unsafe extern "C" fn _utime64(name: *const u8, times: *const [i64; 2]) -> i32 {
    set_times(&with_end(name), (!times.is_null()).then(|| times.read()))
}
#[bridge::export]
pub unsafe extern "C" fn _futime64(number: i32, times: *const [i64; 2]) -> i32 {
    set_times_of(number, (!times.is_null()).then(|| times.read()))
}
pub unsafe fn set_times_of(number: i32, times: Option<[i64; 2]>) -> i32 {
    open_file(number).map_or(-1, |file| write_times(file.handle, times))
}
/// `name` endet mit 0.
pub unsafe fn set_times(name: &[u16], times: Option<[i64; 2]>) -> i32 {
    let file = CreateFileW(name.as_ptr(), 0x100, 7, 0, 3, 0x200_0000, 0);
    if file == u64::MAX {
        return worked(0);
    }
    let result = write_times(file, times);
    CloseHandle(file);
    result
}
unsafe fn write_times(file: u64, times: Option<[i64; 2]>) -> i32 {
    let to_system = |seconds: i64| (seconds.clamp(0, 1 << 38) as u64 + 11_644_473_600) * 10_000_000;
    let mut now = 0;
    GetSystemTimeAsFileTime(&mut now);
    let [read, written] = times.map_or([now; 2], |times| times.map(to_system));
    worked(SetFileTime(file, core::ptr::null(), &read, &written))
}

/// Gepufferter Strom. Entweder liegen gelesene Bytes bereit oder ungeschriebene.
struct Stream {
    file: i32,
    reads: bool,
    writes: bool,
    ended: bool,
    failed: bool,
    /// Bei Ausgaben auf ein Gerät und bei `setvbuf` ohne Puffer
    direct: bool,
    unread: Vec<u8>,
    at: usize,
    unwritten: Vec<u8>,
    /// Zweite Hälfte eines breiten Zeichens: noch zu lesen, noch zu schreiben
    half: u16,
    half_written: u16,
}
const BUFFER: usize = 4096;
impl Stream {
    const fn new() -> Self {
        Stream { file: -1, reads: false, writes: false, ended: false, failed: false, direct: false,
            unread: Vec::new(), at: 0, unwritten: Vec::new(), half: 0, half_written: 0 }
    }
    fn flush(&mut self) -> bool {
        if self.unwritten.is_empty() {
            return true;
        }
        let bytes = core::mem::take(&mut self.unwritten);
        let worked = open_file(self.file).is_some_and(|file| unsafe { write(file, &bytes) });
        self.failed |= !worked;
        worked
    }
    fn put(&mut self, bytes: &[u8]) -> bool {
        if !self.writes {
            self.failed = true;
            set_errno(code::EBADF);
            return false;
        }
        self.forget_unread();
        self.unwritten.extend_from_slice(bytes);
        let device = open_file(self.file).is_none_or(|file| file.kind != DISK);
        if self.direct || device || self.unwritten.len() >= BUFFER { self.flush() } else { true }
    }
    /// Stellt die Datei dorthin, wo das Programm sie vermutet.
    fn forget_unread(&mut self) {
        let left = self.unread.len() - self.at;
        if left > 0 {
            // Im Textmodus steht in der Datei mehr, als im Puffer ankam.
            let ends = match open_file(self.file) {
                Some(file) if file.text => self.unread[self.at..].iter().filter(|&&b| b == b'\n').count(),
                _ => 0,
            };
            unsafe { _lseeki64(self.file, -((left + ends) as i64), 1) };
        }
        self.unread.clear();
        self.at = 0;
    }
    /// Sorgt dafür, dass etwas zum Lesen bereitliegt.
    fn fill(&mut self) -> bool {
        if self.at < self.unread.len() {
            return true;
        }
        if !self.reads || self.ended {
            self.failed |= !self.reads;
            return false;
        }
        self.flush();
        self.unread.resize(BUFFER, 0);
        self.at = 0;
        let used = open_file(self.file).and_then(|file| unsafe { read(file, &mut self.unread) });
        self.unread.truncate(used.unwrap_or(0));
        self.failed |= used.is_none();
        self.ended |= used == Some(0);
        !self.unread.is_empty()
    }
    fn get(&mut self) -> Option<u8> {
        if !self.fill() {
            return None;
        }
        self.at += 1;
        Some(self.unread[self.at - 1])
    }
    fn read(&mut self, target: &mut [u8]) -> usize {
        let mut done = 0;
        while done < target.len() {
            // Große Mengen direkt ans Ziel, ohne Umweg über den Puffer
            let rest = &mut target[done..];
            if self.at == self.unread.len() && rest.len() >= BUFFER && self.reads && !self.ended {
                self.flush();
                match open_file(self.file).and_then(|file| unsafe { read(file, rest) }) {
                    Some(0) => self.ended = true,
                    Some(used) => done += used,
                    None => self.failed = true,
                }
                if self.ended || self.failed {
                    break;
                }
                continue;
            }
            if !self.fill() {
                break;
            }
            let part = rest.len().min(self.unread.len() - self.at);
            rest[..part].copy_from_slice(&self.unread[self.at..self.at + part]);
            self.at += part;
            done += part;
        }
        done
    }
}

/// FILE. Programme rechnen bei den drei festen Strömen mit einem Abstand von 48 Byte, mit 32 Bit von 32. Bis Visual C++ 2013 war der Aufbau
/// öffentlich: `getc` und `putc` waren Makros darauf, und Dateiströme von C++ legen dort ihre Stelle ab.
#[repr(C)]
pub struct File {
    /// Stelle im Puffer, Anzahl und Puffer. Wir halten ihn immer leer, C++-Ströme fragen dann bei jedem Zeichen nach
    /// und legen hier zurückgegebene ab.
    outside: [nt::Word; 3],
    _rest: [i32; 4],
    stream: *mut Mutex<Stream>,
}
const NEXT: usize = 0;
const COUNT: usize = 1;
const BASE: usize = 2;
const _: () = assert!(size_of::<File>() == if cfg!(target_pointer_width = "64") { 48 } else { 32 });
impl File {
    fn new(stream: Stream) -> File {
        File { outside: [0; 3], _rest: [0; 4], stream: Box::into_raw(Box::new(Mutex::new(stream))) }
    }
}
/// Words in a CRITICAL_SECTION
const SECTION: usize = if cfg!(target_pointer_width = "64") { 5 } else { 6 };
/// What `fopen` gives out. Programs built with MinGW enter this lock themselves, they know its place from `_FILEX` of the old library.
#[repr(C)]
struct Opened {
    file: File,
    /// CRITICAL_SECTION
    section: [nt::Word; SECTION],
}
/// For the three fixed ones MinGW uses `_lock` with the numbers from here on.
const STANDARD_LOCKS: i32 = 16;
/// Alte Programme greifen unter dem Namen `_iob` direkt darauf zu.
#[repr(align(16))]
pub struct Standard(UnsafeCell<[u8; 3 * size_of::<File>()]>);
unsafe impl Sync for Standard {}
#[export_name = "_iob"]
pub static STANDARD: Standard = Standard(UnsafeCell::new([0; 3 * size_of::<File>()]));
/// Mit `fopen` geöffnete, damit am Ende alles geschrieben wird.
static STREAMS: Mutex<Vec<usize>> = Mutex::new(Vec::new());

unsafe fn lock<'a>(file: *mut File) -> Guard<'a, Stream> {
    (*(*file).stream).lock()
}
#[bridge::export]
pub extern "C" fn __iob_func() -> *mut File {
    STANDARD.0.get().cast()
}
pub fn output() -> *mut File {
    unsafe { __iob_func().add(1) }
}
pub fn error_output(bytes: &[u8]) {
    unsafe { put(__iob_func().add(2), bytes) };
}
pub unsafe fn put(file: *mut File, bytes: &[u8]) -> bool {
    lock(file).put(bytes)
}
pub fn flush_all() -> bool {
    let standard = __iob_func();
    let mut worked = unsafe { lock(standard.add(1)).flush() & lock(standard.add(2)).flush() };
    for &stream in STREAMS.lock().iter() {
        worked &= unsafe { lock(stream as *mut File).flush() };
    }
    worked
}

/// Datei, die beim Schließen verschwindet
pub unsafe fn open_temporary(name: &[u16]) -> *mut File {
    let number = open(name, CREATE | EXCLUSIVE | BINARY | 0x40 | 2, 0o600);
    if number < 0 { null_mut() } else { stream_for(number, true, 2) }
}
unsafe fn open_stream(name: &[u16], mode: &[u8]) -> *mut File {
    open_stream_shared(name, mode, 0x40)
}
unsafe fn open_stream_shared(name: &[u16], mode: &[u8], share: i32) -> *mut File {
    match open_for(name, mode, share) {
        Some((number, plus, access)) => stream_for(number, plus, access),
        None => null_mut(),
    }
}
/// Öffnet nach einer Angabe wie `"r+b"`: Nummer, lesen und schreiben, Zugriff
unsafe fn open_for(name: &[u16], mode: &[u8], share: i32) -> Option<(i32, bool, i32)> {
    let plus = mode.contains(&b'+');
    let flags = match mode.first() {
        Some(b'r') => if plus { 2 } else { 0 },
        Some(b'w') => CREATE | TRUNCATE | if plus { 2 } else { 1 },
        Some(b'a') => CREATE | APPEND | if plus { 2 } else { 1 },
        _ => {
            set_errno(code::EINVAL);
            return None;
        }
    };
    // Seit C11: nur neu anlegen, nie überschreiben
    let flags = if mode[0] == b'w' && mode.contains(&b'x') { flags | EXCLUSIVE } else { flags };
    let kind = match () {
        _ if mode.contains(&b'b') => BINARY,
        _ if mode.contains(&b't') => TEXT,
        _ => 0,
    };
    let number = open_shared(name, flags | kind, 0o666, share);
    (number >= 0).then_some((number, plus, flags & 3))
}
fn stream_for(file: i32, plus: bool, access: i32) -> *mut File {
    let stream = Stream { file, reads: plus || access == 0, writes: plus || access == 1, ..Stream::new() };
    let opened = Box::into_raw(Box::new(Opened { file: File::new(stream), section: [0; SECTION] }));
    unsafe { ntdll::RtlInitializeCriticalSectionEx((&raw mut (*opened).section).cast(), 0, 0) };
    let file = opened.cast::<File>();
    STREAMS.lock().push(file as usize);
    file
}
#[bridge::export]
pub unsafe extern "C" fn _get_stream_buffer_pointers(file: *mut File, base: *mut *mut nt::Word, next: *mut *mut nt::Word,
    count: *mut *mut nt::Word) -> i32 {
    let place = (&raw mut (*file).outside).cast::<nt::Word>();
    for (at, out) in [(NEXT, next), (COUNT, count), (BASE, base)] {
        if !out.is_null() {
            out.write(place.add(at));
        }
    }
    0
}
#[bridge::export]
pub unsafe extern "C" fn fopen(name: *const u8, mode: *const u8) -> *mut File {
    open_stream(&wide(name), text::slice(mode))
}
#[bridge::export]
pub unsafe extern "C" fn _wfopen(name: *const u16, mode: *const u16) -> *mut File {
    let mode: Vec<u8> = text::slice(mode).iter().map(|&c| c as u8).collect();
    open_stream(text::slice(name), &mode)
}
#[bridge::export]
pub unsafe extern "C" fn _fdopen(number: i32, mode: *const u8) -> *mut File {
    if open_file(number).is_none() {
        return null_mut();
    }
    let mode = text::slice(mode);
    stream_for(number, mode.contains(&b'+'), i32::from(mode.first() != Some(&b'r')))
}
#[bridge::export]
pub unsafe extern "C" fn fclose(file: *mut File) -> i32 {
    let (worked, number) = {
        let mut stream = lock(file);
        (stream.flush(), stream.file)
    };
    let known = {
        let mut all = STREAMS.lock();
        let at = all.iter().position(|&s| s == file as usize);
        at.map(|at| all.swap_remove(at)).is_some()
    };
    if known {
        drop(Box::from_raw((*file).stream));
        let opened = file.cast::<Opened>();
        ntdll::RtlDeleteCriticalSection((&raw mut (*opened).section).cast());
        drop(Box::from_raw(opened));
    } else {
        // Einer der drei festen: bleibt stehen, ist aber zu.
        let mut stream = lock(file);
        (stream.file, stream.reads, stream.writes) = (-1, false, false);
    }
    if _close(number) == 0 && worked { 0 } else { END }
}
#[bridge::export]
pub unsafe extern "C" fn fflush(file: *mut File) -> i32 {
    let worked = if file.is_null() { flush_all() } else { lock(file).flush() };
    if worked { 0 } else { END }
}
#[bridge::export]
pub unsafe extern "C" fn _flushall() -> i32 {
    flush_all();
    STREAMS.lock().len() as i32 + 3
}
#[bridge::export]
pub unsafe extern "C" fn fread(target: *mut u8, size: usize, count: usize, file: *mut File) -> usize {
    match size.checked_mul(count) {
        Some(bytes) if bytes > 0 => {
            lock(file).read(core::slice::from_raw_parts_mut(target, bytes)) / size
        }
        _ => 0,
    }
}
#[bridge::export]
pub unsafe extern "C" fn fwrite(from: *const u8, size: usize, count: usize, file: *mut File) -> usize {
    match size.checked_mul(count) {
        Some(bytes) if bytes > 0 => {
            if put(file, core::slice::from_raw_parts(from, bytes)) { count } else { 0 }
        }
        _ => 0,
    }
}
#[bridge::export]
pub unsafe extern "C" fn fgetc(file: *mut File) -> i32 {
    lock(file).get().map_or(END, i32::from)
}
#[bridge::export]
pub unsafe extern "C" fn getc(file: *mut File) -> i32 {
    // Die Makros haben davor eins abgezogen.
    (*file).outside[COUNT] = 0;
    fgetc(file)
}
#[bridge::export]
pub unsafe extern "C" fn getchar() -> i32 {
    fgetc(__iob_func())
}
/// Dasselbe wie `fgetc`, alte Makros rufen es bei leerem Puffer auf.
#[bridge::export]
pub unsafe extern "C" fn _filbuf(file: *mut File) -> i32 {
    // Die Makros haben davor eins abgezogen.
    (*file).outside[COUNT] = 0;
    fgetc(file)
}
#[bridge::export]
pub unsafe extern "C" fn _flsbuf(c: i32, file: *mut File) -> i32 {
    (*file).outside[COUNT] = 0;
    fputc(c, file)
}
#[bridge::export]
pub unsafe extern "C" fn ungetc(c: i32, file: *mut File) -> i32 {
    let Ok(byte) = u8::try_from(c) else { return END };
    let mut stream = lock(file);
    stream.ended = false;
    if stream.at > 0 {
        stream.at -= 1;
        let at = stream.at;
        stream.unread[at] = byte;
    } else {
        stream.unread.insert(0, byte);
    }
    c
}
#[bridge::export]
pub unsafe extern "C" fn fgets(target: *mut u8, size: i32, file: *mut File) -> *mut u8 {
    if size <= 0 {
        return null_mut();
    }
    let mut stream = lock(file);
    let mut used = 0;
    while used < size as usize - 1 {
        let Some(byte) = stream.get() else { break };
        target.add(used).write(byte);
        used += 1;
        if byte == b'\n' {
            break;
        }
    }
    if used == 0 && size > 1 {
        return null_mut();
    }
    target.add(used).write(0);
    target
}
#[bridge::export]
pub unsafe extern "C" fn fputc(c: i32, file: *mut File) -> i32 {
    if put(file, &[c as u8]) { i32::from(c as u8) } else { END }
}
#[bridge::export]
pub unsafe extern "C" fn putc(c: i32, file: *mut File) -> i32 {
    (*file).outside[COUNT] = 0;
    fputc(c, file)
}
#[bridge::export]
pub unsafe extern "C" fn putchar(c: i32) -> i32 {
    fputc(c, output())
}
#[bridge::export]
pub unsafe extern "C" fn fputs(text: *const u8, file: *mut File) -> i32 {
    if put(file, text::slice(text)) { 0 } else { END }
}
#[bridge::export]
pub unsafe extern "C" fn puts(text: *const u8) -> i32 {
    // In einem Stück, sonst könnte ein anderer Thread dazwischenschreiben.
    let line = [text::slice(text), b"\n"].concat();
    if put(output(), &line) { 0 } else { END }
}
#[bridge::export]
pub unsafe extern "C" fn _fseeki64(file: *mut File, distance: nt::FullSigned, from: i32) -> i32 {
    let mut stream = lock(file);
    stream.flush();
    stream.forget_unread();
    stream.ended = false;
    if _lseeki64(stream.file, distance, from) < 0 { -1 } else { 0 }
}
#[bridge::export]
pub unsafe extern "C" fn fseek(file: *mut File, distance: i32, from: i32) -> i32 {
    _fseeki64(file, distance.into(), from)
}
#[bridge::export]
pub unsafe extern "C" fn _ftelli64(file: *mut File) -> nt::FullSigned {
    let mut stream = lock(file);
    stream.flush();
    // Vorausgelesenes zurückgeben, dann stimmt die Stelle auch im Textmodus.
    stream.forget_unread();
    _lseeki64(stream.file, 0, 1)
}
#[bridge::export]
pub unsafe extern "C" fn ftell(file: *mut File) -> i32 {
    let at = _ftelli64(file);
    i32::try_from(at).unwrap_or_else(|_| {
        set_errno(code::EINVAL);
        -1
    })
}
#[bridge::export]
pub unsafe extern "C" fn rewind(file: *mut File) {
    _fseeki64(file, 0, 0);
    lock(file).failed = false;
}
#[bridge::export]
pub unsafe extern "C" fn fgetpos(file: *mut File, position: *mut i64) -> i32 {
    let at = _ftelli64(file);
    if at < 0 {
        return -1;
    }
    position.write(at);
    0
}
#[bridge::export]
pub unsafe extern "C" fn fsetpos(file: *mut File, position: *const i64) -> i32 {
    _fseeki64(file, position.read(), 0)
}
#[bridge::export]
pub unsafe extern "C" fn feof(file: *mut File) -> i32 {
    let stream = lock(file);
    (stream.ended && stream.at == stream.unread.len()).into()
}
#[bridge::export]
pub unsafe extern "C" fn ferror(file: *mut File) -> i32 {
    lock(file).failed.into()
}
#[bridge::export]
pub unsafe extern "C" fn clearerr(file: *mut File) {
    let mut stream = lock(file);
    (stream.ended, stream.failed) = (false, false);
}
#[bridge::export]
pub unsafe extern "C" fn _fileno(file: *mut File) -> i32 {
    lock(file).file
}
#[bridge::export]
pub unsafe extern "C" fn setvbuf(file: *mut File, _buffer: *mut u8, mode: i32, _size: usize) -> i32 {
    lock(file).direct = mode == 4; // _IONBF
    0
}
#[bridge::export]
pub unsafe extern "C" fn setbuf(file: *mut File, buffer: *mut u8) {
    setvbuf(file, buffer, if buffer.is_null() { 4 } else { 0 }, 0);
}

// Dasselbe mit Fehlernummer als Ergebnis, mit Angabe zum Teilen und für breite Zeichen

unsafe fn small(mode: *const u16) -> Vec<u8> {
    text::slice(mode).iter().map(|&c| c as u8).collect()
}
unsafe fn hand_over(to: *mut *mut File, file: *mut File) -> i32 {
    to.write(file);
    if file.is_null() { own().errno } else { 0 }
}
#[bridge::export]
pub unsafe extern "C" fn fopen_s(to: *mut *mut File, name: *const u8, mode: *const u8) -> i32 {
    hand_over(to, fopen(name, mode))
}
#[bridge::export]
pub unsafe extern "C" fn _wfopen_s(to: *mut *mut File, name: *const u16, mode: *const u16) -> i32 {
    hand_over(to, _wfopen(name, mode))
}
#[bridge::export]
pub unsafe extern "C" fn _fsopen(name: *const u8, mode: *const u8, share: i32) -> *mut File {
    open_stream_shared(&wide(name), text::slice(mode), share)
}
#[bridge::export]
pub unsafe extern "C" fn _wfsopen(name: *const u16, mode: *const u16, share: i32) -> *mut File {
    open_stream_shared(text::slice(name), &small(mode), share)
}
unsafe fn reopen(name: &[u16], mode: &[u8], file: *mut File) -> *mut File {
    let old = {
        let mut stream = lock(file);
        stream.flush();
        stream.file
    };
    if open_file(old).is_some() {
        _close(old);
    }
    let Some((number, plus, access)) = open_for(name, mode, 0x40) else { return null_mut() };
    let mut stream = lock(file);
    // Die drei festen Ströme behalten ihre Nummer, darauf verlassen sich Programme.
    let number = if (0..3).contains(&old) && number != old { move_to(number, old) } else { number };
    *stream = Stream { file: number, reads: plus || access == 0, writes: plus || access == 1, ..Stream::new() };
    file
}
fn move_to(from: i32, to: i32) -> i32 {
    let mut all = OPEN.lock();
    all[to as usize] = all[from as usize].take();
    to
}
#[bridge::export]
pub unsafe extern "C" fn freopen(name: *const u8, mode: *const u8, file: *mut File) -> *mut File {
    reopen(&wide(name), text::slice(mode), file)
}
#[bridge::export]
pub unsafe extern "C" fn _wfreopen(name: *const u16, mode: *const u16, file: *mut File) -> *mut File {
    reopen(text::slice(name), &small(mode), file)
}
#[bridge::export]
pub unsafe extern "C" fn freopen_s(to: *mut *mut File, name: *const u8, mode: *const u8, file: *mut File) -> i32 {
    hand_over(to, freopen(name, mode, file))
}
#[bridge::export]
pub unsafe extern "C" fn _wfreopen_s(to: *mut *mut File, name: *const u16, mode: *const u16, file: *mut File) -> i32 {
    hand_over(to, _wfreopen(name, mode, file))
}
#[bridge::export]
pub unsafe extern "C" fn _wfdopen(number: i32, mode: *const u16) -> *mut File {
    let mut mode = small(mode);
    mode.push(0);
    _fdopen(number, mode.as_ptr())
}
unsafe fn numbered(to: *mut i32, number: i32) -> i32 {
    to.write(number);
    if number < 0 { own().errno } else { 0 }
}
#[bridge::export]
pub unsafe extern "C" fn _sopen_s(to: *mut i32, name: *const u8, flags: i32, share: i32, mode: i32) -> i32 {
    numbered(to, open_shared(&wide(name), flags, mode, share))
}
#[bridge::export]
pub unsafe extern "C" fn _wsopen_s(to: *mut i32, name: *const u16, flags: i32, share: i32, mode: i32) -> i32 {
    numbered(to, open_shared(text::slice(name), flags, mode, share))
}
#[bridge::export]
pub unsafe extern "C" fn _sopen_dispatch(name: *const u8, flags: i32, share: i32, mode: i32, to: *mut i32, _safe: i32)
    -> i32 {
    _sopen_s(to, name, flags, share, mode)
}
#[bridge::export]
pub unsafe extern "C" fn _wsopen_dispatch(name: *const u16, flags: i32, share: i32, mode: i32, to: *mut i32,
    _safe: i32) -> i32 {
    _wsopen_s(to, name, flags, share, mode)
}
#[bridge::export]
pub unsafe extern "C" fn _sopen(name: *const u8, flags: i32, share: i32, mode: i32) -> i32 {
    open_shared(&wide(name), flags, mode, share)
}
#[bridge::export]
pub unsafe extern "C" fn _wsopen(name: *const u16, flags: i32, share: i32, mode: i32) -> i32 {
    open_shared(text::slice(name), flags, mode, share)
}
unsafe fn duplicate(number: i32) -> Option<Open> {
    let file = open_file(number)?;
    let mut handle = 0;
    if DuplicateHandle(nt::CURRENT_PROCESS, file.handle, nt::CURRENT_PROCESS, &mut handle, 0, 1, 2) == 0 {
        set_system_error();
        return None;
    }
    Some(Open { handle, ..file })
}
#[bridge::export]
pub unsafe extern "C" fn _dup(number: i32) -> i32 {
    duplicate(number).map_or(-1, |file| add(file))
}
#[bridge::export]
pub unsafe extern "C" fn _dup2(from: i32, to: i32) -> i32 {
    if !(0..MOST_FILES as i32).contains(&to) {
        set_errno(code::EBADF);
        return -1;
    }
    if from == to {
        return if open_file(from).is_some() { 0 } else { -1 };
    }
    let Some(file) = duplicate(from) else { return -1 };
    connect_standard(to, file.handle);
    let old = {
        let mut all = OPEN.lock();
        let length = all.len().max(to as usize + 1);
        all.resize(length, None);
        all[to as usize].replace(file)
    };
    if let Some(old) = old {
        let_go(to, old.handle);
    }
    0
}
#[bridge::export]
pub unsafe extern "C" fn _pipe(ends: *mut [i32; 2], size: u32, mode: i32) -> i32 {
    const NO_INHERIT: i32 = 0x80;
    ends.write([-1; 2]);
    // SECURITY_ATTRIBUTES: Größe, ohne Rechte, vererbbar
    let security = [3 * size_of::<nt::Word>() as nt::Word, 0, nt::Word::from(mode & NO_INHERIT == 0)];
    let (mut read, mut write) = (0, 0);
    if CreatePipe(&mut read, &mut write, security.as_ptr() as u64, size) == 0 {
        set_system_error();
        return -1;
    }
    let numbers = [read, write].map(|handle| {
        let number = add(Open { handle, text: mode & BINARY == 0, append: false, kind: PIPE });
        if number < 0 {
            CloseHandle(handle);
        }
        number
    });
    if numbers.contains(&-1) {
        numbers.into_iter().filter(|&number| number >= 0).for_each(|number| {
            _close(number);
        });
        set_errno(code::EMFILE);
        return -1;
    }
    ends.write(numbers);
    0
}
/// Die ersten drei Nummern sind auch die Ein- und Ausgabe von Windows. Gestartete Programme erben sie so.
unsafe fn connect_standard(number: i32, handle: u64) {
    if (0..3).contains(&number) {
        SetStdHandle((-10 - number) as u32, handle);
    }
}
#[bridge::export]
pub unsafe extern "C" fn _commit(number: i32) -> i32 {
    open_file(number).map_or(-1, |file| worked(FlushFileBuffers(file.handle)))
}
/// Kürzt oder verlängert. Die Stelle bleibt, wo sie war.
#[bridge::export]
pub unsafe extern "C" fn _chsize_s(number: i32, size: nt::FullSigned) -> i32 {
    let Some(file) = open_file(number) else { return code::EBADF };
    let mut old = 0;
    let done = SetFilePointerEx(file.handle, 0, &mut old, 1) != 0
        && SetFilePointerEx(file.handle, size, null_mut(), 0) != 0 && SetEndOfFile(file.handle) != 0;
    if !done {
        set_system_error();
    }
    SetFilePointerEx(file.handle, old, null_mut(), 0);
    if done { 0 } else { own().errno }
}
#[bridge::export]
pub unsafe extern "C" fn _chsize(number: i32, size: i32) -> i32 {
    if _chsize_s(number, size.into()) == 0 { 0 } else { -1 }
}
#[bridge::export]
pub unsafe extern "C" fn _telli64(number: i32) -> nt::FullSigned {
    _lseeki64(number, 0, 1)
}
#[bridge::export]
pub unsafe extern "C" fn _tell(number: i32) -> i32 {
    _telli64(number) as i32
}
#[bridge::export]
pub unsafe extern "C" fn _eof(number: i32) -> i32 {
    let (at, end) = (_telli64(number), _filelengthi64(number));
    if at < 0 || end < 0 { -1 } else { (at >= end).into() }
}
#[bridge::export]
pub unsafe extern "C" fn _filelength(number: i32) -> i32 {
    _filelengthi64(number) as i32
}
#[bridge::export]
pub unsafe extern "C" fn _fcloseall() -> i32 {
    let all = STREAMS.lock().clone();
    all.iter().map(|&file| fclose(file as *mut File)).filter(|&result| result == 0).count() as i32
}
#[bridge::export]
pub unsafe extern "C" fn fread_s(to: *mut u8, room: usize, size: usize, count: usize, file: *mut File) -> usize {
    if size.checked_mul(count).is_none_or(|bytes| bytes > room) {
        set_errno(code::ERANGE);
        return 0;
    }
    fread(to, size, count, file)
}

/// Jeder Aufruf sperrt für sich. Wer mehrere zusammenfassen will, hält zusätzlich diese Sperre.
#[bridge::export]
pub unsafe extern "C" fn _lock_file(file: *mut File) {
    match standard_number(file) {
        Some(number) => start::_lock(STANDARD_LOCKS + number),
        None => _ = ntdll::RtlEnterCriticalSection((&raw mut (*file.cast::<Opened>()).section).cast()),
    }
}
#[bridge::export]
pub unsafe extern "C" fn _unlock_file(file: *mut File) {
    match standard_number(file) {
        Some(number) => start::_unlock(STANDARD_LOCKS + number),
        None => _ = ntdll::RtlLeaveCriticalSection((&raw mut (*file.cast::<Opened>()).section).cast()),
    }
}
fn standard_number(file: *mut File) -> Option<i32> {
    let first = __iob_func();
    (0..3).find(|&number| first.wrapping_add(number as usize) == file)
}
macro_rules! same {
    ($($name:ident = $target:ident ($($value:ident: $kind:ty),*) -> $result:ty;)*) => { $(
        #[bridge::export]
        pub unsafe extern "C" fn $name($($value: $kind),*) -> $result {
            $target($($value),*)
        }
    )* };
}
same! {
    _fread_nolock = fread(to: *mut u8, size: usize, count: usize, file: *mut File) -> usize;
    _fwrite_nolock = fwrite(from: *const u8, size: usize, count: usize, file: *mut File) -> usize;
    _fgetc_nolock = fgetc(file: *mut File) -> i32;
    _getc_nolock = fgetc(file: *mut File) -> i32;
    _fputc_nolock = fputc(c: i32, file: *mut File) -> i32;
    _putc_nolock = fputc(c: i32, file: *mut File) -> i32;
    _ungetc_nolock = ungetc(c: i32, file: *mut File) -> i32;
    _fflush_nolock = fflush(file: *mut File) -> i32;
    _fclose_nolock = fclose(file: *mut File) -> i32;
    _fseeki64_nolock = _fseeki64(file: *mut File, distance: nt::FullSigned, from: i32) -> i32;
    _ftelli64_nolock = _ftelli64(file: *mut File) -> nt::FullSigned;
    getwc = fgetwc(file: *mut File) -> u16;
    putwc = fputwc(c: u16, file: *mut File) -> u16;
}

// Breite Zeichen gehen als UTF-8 in die Datei, wie bei schmalem Text.
const NO_CHARACTER: u16 = 0xffff;
#[bridge::export]
pub unsafe extern "C" fn fgetwc(file: *mut File) -> u16 {
    let mut stream = lock(file);
    if stream.half != 0 {
        return core::mem::take(&mut stream.half);
    }
    let Some(first) = stream.get() else { return NO_CHARACTER };
    let length = match first {
        0..0x80 => 1,
        0xc0..0xe0 => 2,
        0xe0..0xf0 => 3,
        0xf0.. => 4,
        _ => 1,
    };
    let mut bytes = [first, 0, 0, 0];
    for byte in &mut bytes[1..length] {
        match stream.get() {
            Some(next) if next & 0xc0 == 0x80 => *byte = next,
            Some(_) => {
                stream.at -= 1;
                break;
            }
            None => break,
        }
    }
    let mut units = text::utf16(text::from_utf8(&bytes[..length]));
    let first = units.next().unwrap_or(0xfffd);
    if (0xd800..0xdc00).contains(&first) {
        stream.half = units.next().unwrap_or(0);
    }
    first
}
#[bridge::export]
pub unsafe extern "C" fn fputwc(c: u16, file: *mut File) -> u16 {
    let before = core::mem::take(&mut lock(file).half_written);
    if (0xd800..0xdc00).contains(&c) {
        lock(file).half_written = c;
        return c;
    }
    let units = [before, c];
    let bytes: Vec<u8> = text::utf8(text::from_utf16(&units[usize::from(before == 0)..])).collect();
    if put(file, &bytes) { c } else { NO_CHARACTER }
}
#[bridge::export]
pub unsafe extern "C" fn putwchar(c: u16) -> u16 {
    fputwc(c, output())
}
#[bridge::export]
pub unsafe extern "C" fn getwchar() -> u16 {
    fgetwc(__iob_func())
}
#[bridge::export]
pub unsafe extern "C" fn ungetwc(c: u16, file: *mut File) -> u16 {
    if c == NO_CHARACTER {
        return c;
    }
    let bytes: Vec<u8> = text::utf8(text::from_utf16(&[c])).collect();
    for &byte in bytes.iter().rev() {
        ungetc(byte.into(), file);
    }
    c
}
#[bridge::export]
pub unsafe extern "C" fn fputws(text: *const u16, file: *mut File) -> i32 {
    let bytes: Vec<u8> = text::utf8(text::from_utf16(text::slice(text))).collect();
    if put(file, &bytes) { 0 } else { END }
}
#[bridge::export]
pub unsafe extern "C" fn _putws(text: *const u16) -> i32 {
    let bytes: Vec<u8> = text::utf8(text::from_utf16(text::slice(text))).chain([b'\n']).collect();
    if put(output(), &bytes) { 0 } else { END }
}
#[bridge::export]
pub unsafe extern "C" fn fgetws(target: *mut u16, size: i32, file: *mut File) -> *mut u16 {
    if size <= 0 {
        return null_mut();
    }
    let mut used = 0;
    while used < size as usize - 1 {
        let c = fgetwc(file);
        if c == NO_CHARACTER {
            break;
        }
        target.add(used).write(c);
        used += 1;
        if c == u16::from(b'\n') {
            break;
        }
    }
    if used == 0 && size > 1 {
        return null_mut();
    }
    target.add(used).write(0);
    target
}
