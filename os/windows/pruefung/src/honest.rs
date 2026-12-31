// SPDX-License-Identifier: GPL-2.0-or-later
//! Funktionen, die früher Erfolg meldeten und nichts taten. Läuft genauso auf echtem Windows, `honest.txt` ist von dort.
use alloc::{format, string::String, vec, vec::Vec};
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
    fn CloseHandle(handle: nt::Word) -> i32;
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: nt::Word, action: u32, flags: u32, template: nt::Word) -> nt::Word;
    fn ReadFile(file: nt::Word, to: *mut u8, size: u32, read: *mut u32, overlapped: nt::Word) -> i32;
    fn WriteFile(file: nt::Word, from: *const u8, size: u32, written: *mut u32, overlapped: nt::Word) -> i32;
    fn GetFileTime(file: nt::Word, created: *mut nt::Full, read: *mut nt::Full, written: *mut nt::Full) -> i32;
    fn SetFileTime(file: nt::Word, created: *const nt::Full, read: *const nt::Full, written: *const nt::Full) -> i32;
    fn GetTempPathW(size: u32, to: *mut u16) -> u32;
    fn CreateDirectoryW(name: *const u16, security: nt::Word) -> i32;
    fn RemoveDirectoryW(name: *const u16) -> i32;
    fn DeleteFileW(name: *const u16) -> i32;
    fn GetFileAttributesW(name: *const u16) -> u32;
    fn SetFileAttributesW(name: *const u16, attributes: u32) -> i32;
    fn ReplaceFileW(replaced: *const u16, new: *const u16, backup: *const u16, flags: u32, exclude: nt::Word, reserved: nt::Word) -> i32;
    fn LoadLibraryA(name: *const u8) -> nt::Word;
    fn GetProcAddress(library: nt::Word, name: *const u8) -> nt::Word;
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn SystemParametersInfoW(action: u32, number: u32, target: *mut u32, change: u32) -> i32;
    fn TrackMouseEvent(track: *mut Track) -> i32;
}
#[bridge::import]
#[allow(clashing_extern_declarations)]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn MsgWaitForMultipleObjectsEx(count: u32, handles: *const nt::Word, time: u32, wake: u32, flags: u32) -> u32;
    fn GetQueueStatus(flags: u32) -> u32;
    fn PostThreadMessageW(thread: u32, message: u32, first: nt::Word, second: nt::SignedWord) -> i32;
    fn PeekMessageW(message: *mut [nt::Word; 8], window: nt::Word, from: u32, to: u32, remove: u32) -> i32;
    fn SetTimer(window: nt::Word, number: nt::Word, time: u32, work: nt::Word) -> nt::Word;
    fn KillTimer(window: nt::Word, number: nt::Word) -> i32;
    fn PostQuitMessage(code: i32);
    fn FlashWindow(window: nt::Word, invert: i32) -> i32;
    fn FlashWindowEx(info: *const Flash) -> i32;
}
#[bridge::import]
#[allow(clashing_extern_declarations)]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetCurrentThreadId() -> u32;
    fn GetCurrentThread() -> nt::Word;
    fn CreateEventW(security: nt::Word, manual: i32, set: i32, name: nt::Word) -> nt::Word;
    fn QueueUserAPC(work: unsafe extern "system" fn(nt::Word), thread: nt::Word, value: nt::Word) -> u32;
    fn Sleep(time: u32);
}
#[bridge::import]
#[allow(clashing_extern_declarations)]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn IsValidLocale(locale: u32, flags: u32) -> i32;
    fn SetThreadDescription(thread: nt::Word, name: *const u16) -> u32;
    fn GetThreadDescription(thread: nt::Word, name: *mut *mut u16) -> u32;
    fn LocalFree(memory: *mut u16) -> nt::Word;
    fn Beep(frequency: u32, time: u32) -> i32;
    fn GetTickCount64() -> nt::Full;
}
#[bridge::import]
#[allow(clashing_extern_declarations)]
#[link(name = "crypt32", kind = "raw-dylib")]
extern "system" {
    fn CertOpenStore(provider: nt::Word, encoding: u32, crypt: nt::Word, flags: u32, about: *const u16) -> nt::Word;
    fn CertControlStore(store: nt::Word, flags: u32, what: u32, about: *const nt::Word) -> i32;
    fn CertCloseStore(store: nt::Word, flags: u32) -> i32;
}
#[bridge::import]
#[allow(clashing_extern_declarations)]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLocaleInfoEx(name: *const u16, kind: u32, buffer: *mut u16, size: i32) -> i32;
    fn GetLocaleInfoW(locale: u32, kind: u32, buffer: *mut u16, size: i32) -> i32;
    fn GetDateFormatEx(name: *const u16, flags: u32, time: *const [u16; 8], format: *const u16, buffer: *mut u16, size: i32, calendar: *const u16) -> i32;
    fn GetTimeFormatEx(name: *const u16, flags: u32, time: *const [u16; 8], format: *const u16, buffer: *mut u16, size: i32) -> i32;
    fn GetNumberFormatEx(name: *const u16, flags: u32, value: *const u16, look: nt::Word, buffer: *mut u16, size: i32) -> i32;
    fn GetCurrencyFormatEx(name: *const u16, flags: u32, value: *const u16, look: nt::Word, buffer: *mut u16, size: i32) -> i32;
}
/// Datum, Uhrzeit, Zahlen und Geld, wie man sie anderswo schreibt
unsafe fn lands(out: &mut String) {
    let mut buffer = [0u16; 128];
    let to = buffer.as_mut_ptr();
    let text = |count: i32| if count == 0 { format!("Fehler {}", GetLastError()) } else {
        // Manche schreiben das Leerzeichen so, dass dort keine Zeile umbricht.
        String::from_utf16_lossy(core::slice::from_raw_parts(to, count as usize - 1)).replace(['\u{a0}', '\u{202f}'], " ")
    };
    // Dienstag, 4. März 2025, 15:06:07
    let time = [2025, 3, 2, 4, 15, 6, 7, 0];
    let (number, below) = (crate::wide("1234567.891"), crate::wide("-1234.5"));
    for name in ["", "en-US", "en-GB", "fr-FR", "it-IT", "sv-SE", "pl-PL", "ja-JP", "fr", "a"] {
        let place = crate::wide(name);
        let place = place.as_ptr();
        *out += &format!("Land „{name}“:");
        for kind in [3, 0x15, 0x5a, 0x67, 0xc, 0xd, 0xe, 0x1d, 0x1e, 0x21, 0x23, 0x25, 0x28, 0x2a, 0x38, 0x46, 0x100c, 0x100d, 0x1001, 0x1007, 0x2000_0001, 0x9999] {
            SetLastError(0);
            let count = GetLocaleInfoEx(place, kind | 0x8000_0000, to, 128);
            *out += &if kind == 0x2000_0001 && count != 0 { format!(" {:x}/{count}", to.cast::<u32>().read_unaligned()) } else { format!(" {}", text(count)) };
        }
        *out += "\n";
        let null = core::ptr::null();
        let own = crate::wide("ddd, d. MMM yy, dddd MMMM");
        for flags in [1, 2, 8] {
            *out += &format!("  {}", text(GetDateFormatEx(place, flags, &time, null, to, 128, null)));
        }
        *out += &format!("  {}", text(GetDateFormatEx(place, 0, &time, own.as_ptr(), to, 128, null)));
        for flags in [0, 1, 2, 4, 8] {
            *out += &format!("  {}", text(GetTimeFormatEx(place, flags, &time, null, to, 128)));
        }
        *out += "\n";
        for value in [&number, &below] {
            *out += &format!("  {}", text(GetNumberFormatEx(place, 0, value.as_ptr(), 0, to, 128)));
            *out += &format!("  {}", text(GetCurrencyFormatEx(place, 0, value.as_ptr(), 0, to, 128)));
        }
        *out += "\n";
    }
    // Gebeugt wird der Monat nur direkt neben dem Tag.
    let place = crate::wide("pl-PL");
    for picture in ["d yyyy MMMM", "MMMM dddd d", "MMMM 'x' d", "d 'x' MMMM", "d MMMM ddd", "d MMM MMMM", "MMMM, d", "MMMM dd", "MMMM d yyyy MMMM", "MMMM yyyy", "MMMM MMMM d", "d MMMM MMMM"] {
        let own = crate::wide(picture);
        *out += &format!("Muster „{picture}“: {}\n", text(GetDateFormatEx(place.as_ptr(), 0, &time, own.as_ptr(), to, 128, core::ptr::null())));
    }
    for name in ["bg-BG", "da-DK", "el-GR", "es-ES", "ru-RU", "th-TH", "uk-UA", "lt-LT", "vi-VN", "hi-IN", "zh-TW", "ko-KR"] {
        let place = crate::wide(name);
        *out += &format!("Namen „{name}“:");
        for kind in (0x2a..0x50).filter(|kind| kind % 3 == 0) {
            let count = GetLocaleInfoEx(place.as_ptr(), kind | 0x8000_0000, to, 128);
            *out += &format!(" {}", text(count));
        }
        *out += "\n";
    }
    for locale in [9, 0x409, 0x40c, 0x4ff, 0x12_3456] {
        SetLastError(0);
        *out += &format!("Nummer {locale:x}: {}\n", text(GetLocaleInfoW(locale, 0x5c, to, 128)));
    }
}
/// Sprachen, Namen von Threads, ein Ton und Speicher für Zertifikate
unsafe fn trifles(out: &mut String) {
    lands(out);
    for locale in [0, 0x400, 0x800, 0x407, 0x409, 7, 9, 0x7f, 0x4_0407, 0xffff, 0x4ff, 0x1400] {
        SetLastError(0);
        *out += &format!("Sprache {locale:x}: {} {} {}\n", IsValidLocale(locale, 1), IsValidLocale(locale, 3), GetLastError());
    }
    let own = GetCurrentThread();
    let name = |thread: nt::Word| {
        let mut name = core::ptr::null_mut();
        let answer = GetThreadDescription(thread, &mut name);
        let text = if name.is_null() { String::from("nichts") } else { String::from_utf16_lossy(core::slice::from_raw_parts(name, (0..).take_while(|&at| *name.add(at) != 0).count())) };
        LocalFree(name);
        format!("{answer:x} „{text}“")
    };
    let mut line = |what: &str, text: String| *out += &format!("Thread {what}: {text}\n");
    line("benennen", format!("{:x}", SetThreadDescription(own, crate::wide("Prüfer").as_ptr())));
    line("heißt", name(own));
    line("ohne Namen", format!("{:x}", SetThreadDescription(own, core::ptr::null())));
    line("hieß", name(own));
    line("falsch", format!("{:x} {}", SetThreadDescription(0x1_2344, crate::wide("x").as_ptr()), name(0x1_2344)));
    let start = GetTickCount64();
    let done = Beep(440, 60);
    let time = GetTickCount64() - start;
    *out += &format!("Ton: {done} {} {}\n", time >= 40, Beep(440, 0));
    let my = crate::wide("MY");
    // CERT_SYSTEM_STORE_CURRENT_USER und nur lesen
    for (what, store) in [("eigen", CertOpenStore(2, 0, 0, 0, core::ptr::null())), ("System", CertOpenStore(10, 0, 0, 0x1_8000, my.as_ptr()))] {
        let mut answers = Vec::new();
        for control in [0, 1, 3, 4, 6] {
            SetLastError(0);
            let done = CertControlStore(store, 0, control, core::ptr::null());
            answers.push(if done == 0 { GetLastError() } else { 0 });
        }
        *out += &format!("Zertifikate {what}: {answers:?}\n");
        CertCloseStore(store, 0);
    }
}
#[repr(C)]
struct Flash {
    size: u32,
    window: nt::Word,
    flags: u32,
    count: u32,
    time: u32,
}
#[repr(C)]
struct Track {
    size: u32,
    flags: u32,
    window: nt::Word,
    time: u32,
}
const READ: u32 = 0x8000_0000;
const WRITE: u32 = 0x4000_0000;
const NONE: nt::Word = nt::Word::MAX;

struct Place(String);
impl Place {
    fn of(&self, name: &str) -> Vec<u16> {
        format!("{}{name}", self.0).encode_utf16().chain([0]).collect()
    }
    unsafe fn write(&self, name: &str, text: &str) {
        let (path, mut done) = (self.of(name), 0);
        SetFileAttributesW(path.as_ptr(), 0x80);
        let file = CreateFileW(path.as_ptr(), WRITE, 0, 0, 2, 0x80, 0);
        assert!(file != NONE && WriteFile(file, text.as_ptr(), text.len() as u32, &mut done, 0) == 1);
        CloseHandle(file);
    }
    unsafe fn read(&self, name: &str) -> String {
        let file = CreateFileW(self.of(name).as_ptr(), READ, 7, 0, 3, 0, 0);
        if file == NONE {
            return String::from("-");
        }
        let (mut text, mut done) = (vec![0u8; 100], 0);
        assert!(ReadFile(file, text.as_mut_ptr(), 100, &mut done, 0) == 1);
        CloseHandle(file);
        String::from_utf8_lossy(&text[..done as usize]).into_owned()
    }
    /// Ersetzt `alt` durch `neu` und beschreibt, was danach da ist.
    unsafe fn replace(&self, backup: Option<&str>, flags: u32) -> String {
        let backup = backup.map(|name| self.of(name));
        SetLastError(0);
        let done = ReplaceFileW(self.of("alt").as_ptr(), self.of("neu").as_ptr(), backup.as_ref().map_or(core::ptr::null(), |name| name.as_ptr()), flags, 0, 0);
        let error = if done == 0 { GetLastError() } else { 0 };
        format!("{done} {error}, alt {}, neu {}, sicherung {}", self.read("alt"), self.read("neu"), self.read("sicherung"))
    }
    unsafe fn fresh(&self) {
        self.write("alt", "eins");
        self.write("neu", "zwei");
        SetFileAttributesW(self.of("sicherung").as_ptr(), 0x80);
        DeleteFileW(self.of("sicherung").as_ptr());
    }
}

unsafe fn replacing(out: &mut String) {
    let mut buffer = [0u16; 300];
    let length = GetTempPathW(300, buffer.as_mut_ptr()) as usize;
    let place = Place(format!("{}ehrlich\\", String::from_utf16_lossy(&buffer[..length])));
    CreateDirectoryW(place.of("").as_ptr(), 0);
    let mut line = |what: &str, text: String| *out += &format!("{what}: {text}\n");

    place.fresh();
    line("ohne Sicherung", place.replace(None, 0));
    place.fresh();
    line("mit Sicherung", place.replace(Some("sicherung"), 0));
    place.fresh();
    place.write("sicherung", "null");
    line("Sicherung gibt es schon", place.replace(Some("sicherung"), 0));
    place.fresh();
    DeleteFileW(place.of("alt").as_ptr());
    line("alt fehlt", place.replace(None, 0));
    line("alt fehlt, mit Sicherung", place.replace(Some("sicherung"), 0));
    place.fresh();
    DeleteFileW(place.of("neu").as_ptr());
    line("neu fehlt", place.replace(None, 0));
    line("neu fehlt, mit Sicherung", place.replace(Some("sicherung"), 0));
    for flags in [1, 2, 4, 7, 8] {
        place.fresh();
        line(&format!("Schalter {flags}"), place.replace(None, flags));
    }
    place.fresh();
    SetFileAttributesW(place.of("alt").as_ptr(), 1);
    line("alt ist schreibgeschützt", place.replace(None, 0));
    place.fresh();
    SetFileAttributesW(place.of("neu").as_ptr(), 1);
    line("neu ist schreibgeschützt", place.replace(None, 0));
    place.fresh();
    line("Sicherung im fehlenden Ordner", place.replace(Some("gibtesnicht\\sicherung"), 0));
    // Merkmale und Alter gehören danach zur alten Datei, das Datum der letzten Änderung zur neuen.
    place.fresh();
    let times = |name: &str, set: Option<(u64, u64)>| {
        let file = CreateFileW(place.of(name).as_ptr(), READ | WRITE, 7, 0, 3, 0, 0);
        let (mut created, mut written) = set.unwrap_or_default();
        if set.is_some() {
            assert!(SetFileTime(file, &created, core::ptr::null(), &written) == 1);
        } else {
            assert!(GetFileTime(file, &mut created, core::ptr::null_mut(), &mut written) == 1);
        }
        CloseHandle(file);
        (created / 864_000_000_000, written / 864_000_000_000)
    };
    let day = |day: u64| day * 864_000_000_000 + 432_000_000_000;
    times("alt", Some((day(150_000), day(150_001))));
    times("neu", Some((day(150_002), day(150_003))));
    SetFileAttributesW(place.of("alt").as_ptr(), 2);
    line("versteckt", place.replace(Some("sicherung"), 0));
    line("Merkmale", format!("alt {:x}, Sicherung {:x}", GetFileAttributesW(place.of("alt").as_ptr()) & !0x20, GetFileAttributesW(place.of("sicherung").as_ptr()) & !0x20));
    SetFileAttributesW(place.of("alt").as_ptr(), 0x80);
    line("Tage", format!("alt {:?}", times("alt", None)));
    // Jemand hält eine davon offen.
    for (name, share) in [("alt", 0), ("alt", 3), ("neu", 0), ("neu", 3)] {
        for backup in [None, Some("sicherung")] {
            place.fresh();
            let file = CreateFileW(place.of(name).as_ptr(), READ, share, 0, 3, 0, 0);
            let backup = backup.map(|name| place.of(name));
            let done = ReplaceFileW(place.of("alt").as_ptr(), place.of("neu").as_ptr(), backup.as_ref().map_or(core::ptr::null(), |name| name.as_ptr()), 0, 0, 0);
            let error = if done == 0 { GetLastError() } else { 0 };
            CloseHandle(file);
            line(&format!("{name} offen {share} {}", backup.is_some()), format!("{done} {error}, alt {}, neu {}", place.read("alt"), place.read("neu")));
        }
    }
    for name in ["alt", "neu", "sicherung"] {
        SetFileAttributesW(place.of(name).as_ptr(), 0x80);
        DeleteFileW(place.of(name).as_ptr());
    }
    RemoveDirectoryW(place.of("").as_ptr());
}

static SEEN: AtomicU32 = AtomicU32::new(0);
#[bridge::callback]
unsafe extern "C" fn wrong(_what: nt::Word, _where: nt::Word, _file: nt::Word, _line: u32, _: nt::Word) {
    SEEN.fetch_add(1, Relaxed);
}
#[bridge::callback]
unsafe extern "C" fn no_memory(_size: nt::Word) -> i32 {
    SEEN.fetch_add(1, Relaxed);
    0
}
/// Wen die C-Bibliothek ruft, wenn etwas nicht stimmt
unsafe fn handlers(out: &mut String) {
    let library = LoadLibraryA(c"ucrtbase.dll".as_ptr().cast());
    let find = |name: &core::ffi::CStr| { let found = GetProcAddress(library, name.as_ptr().cast()); assert!(found != 0); found as usize };
    let set = |name: &core::ffi::CStr, value: usize| core::mem::transmute::<usize, unsafe extern "C" fn(usize) -> usize>(find(name))(value);
    let call = |name: &core::ffi::CStr| core::mem::transmute::<usize, unsafe extern "C" fn()>(find(name))();
    let count = || SEEN.swap(0, Relaxed);
    let wrong = wrong as *const () as usize;
    *out += &format!("Behandlung: vorher {}, ", set(c"_set_invalid_parameter_handler", wrong) != 0);
    call(c"_invalid_parameter_noinfo");
    *out += &format!("gerufen {}, ", count());
    set(c"_set_thread_local_invalid_parameter_handler", wrong);
    set(c"_set_invalid_parameter_handler", 0);
    call(c"_invalid_parameter_noinfo");
    *out += &format!("nur im Thread {}\n", count());
    set(c"_set_thread_local_invalid_parameter_handler", 0);

    let malloc = core::mem::transmute::<usize, unsafe extern "C" fn(usize) -> usize>(find(c"malloc"));
    let mode = core::mem::transmute::<usize, unsafe extern "C" fn(i32) -> i32>(find(c"_set_new_mode"));
    set(c"_set_new_handler", no_memory as *const () as usize);
    let huge = usize::MAX / 2 - 4096;
    let first = (malloc(huge), count());
    let modes = [mode(1), mode(1)];
    let second = (malloc(huge), count());
    *out += &format!("Kein Speicher: {first:?}, {modes:?} {second:?}, {}\n", mode(0));
    set(c"_set_new_handler", 0);
}

#[bridge::callback]
unsafe extern "system" fn asked(value: nt::Word) {
    SEEN.fetch_add(value as u32, Relaxed);
}
/// Warten auf Nachrichten einer bestimmten Art, auf Objekte und auf das, was andere für den Thread hinterlegen
unsafe fn waiting(out: &mut String) {
    const AVAILABLE: u32 = 4;
    let (mut message, [quiet, set]) = ([0; 8], [0, 1].map(|set| CreateEventW(0, 1, set, 0)));
    let clear = |message: &mut [nt::Word; 8]| while PeekMessageW(message, 0, 0, 0, 1) != 0 {};
    let wait = |handles: &[nt::Word], time: u32, wake: u32, flags: u32| {
        SetLastError(0);
        let answer = MsgWaitForMultipleObjectsEx(handles.len() as u32, handles.as_ptr(), time, wake, flags);
        format!(" {answer:x}{}", if answer == u32::MAX { format!("/{}", GetLastError()) } else { String::new() })
    };
    clear(&mut message);
    *out += &format!("Warten, nichts da:{}{}{} {:x}", wait(&[], 0, 0x4ff, AVAILABLE), wait(&[quiet], 0, 0x4ff, AVAILABLE), wait(&[quiet, set], 0, 0x4ff, AVAILABLE),
        GetQueueStatus(0x4ff) >> 16);
    PostThreadMessageW(GetCurrentThreadId(), 0x401, 1, 2);
    *out += &format!("\nGeschickt:{}{}{}{}{}{} {:x} {:x} {:x}", wait(&[quiet], 0, 0x4ff, AVAILABLE), wait(&[quiet], 0, 8, AVAILABLE), wait(&[quiet], 20, 0x37, AVAILABLE),
        wait(&[quiet], 0, 0x100, AVAILABLE), wait(&[quiet, set], 0, 8, AVAILABLE), wait(&[quiet], 0, 0, AVAILABLE), GetQueueStatus(0x4ff) >> 16, GetQueueStatus(0x10) >> 16,
        GetQueueStatus(8) >> 16);
    clear(&mut message);
    let timer = SetTimer(0, 0, 10, 0);
    Sleep(40);
    *out += &format!("\nTimer:{}{}{} {:x}", wait(&[], 0, 8, AVAILABLE), wait(&[], 5000, 0x10, AVAILABLE), wait(&[quiet], 30, 0x2f, AVAILABLE), GetQueueStatus(0x4ff) >> 16);
    KillTimer(0, timer);
    clear(&mut message);
    PostQuitMessage(3);
    *out += &format!("\nEnde:{}{}", wait(&[], 0, 0x4ff, AVAILABLE), wait(&[], 0, 0x10, AVAILABLE));
    clear(&mut message);
    SEEN.store(0, Relaxed);
    QueueUserAPC(asked, GetCurrentThread(), 5);
    *out += &format!("\nHinterlegt:{} {}", wait(&[quiet], 0, 0x4ff, AVAILABLE), SEEN.load(Relaxed));
    *out += &format!("{} {}", wait(&[quiet], 5000, 0x4ff, AVAILABLE | 2), SEEN.load(Relaxed));
    *out += &format!("{}", wait(&[quiet], 10, 0x4ff, AVAILABLE | 2));
    *out += &format!("\nFalsch:{}{}", wait(&[], 0, 0x4ff, 8), wait(&[1; 64], 0, 0x4ff, 0));
    SetLastError(0);
    *out += &format!(" {} {}\n", GetQueueStatus(0x8000), GetLastError());
    CloseHandle(quiet);
    CloseHandle(set);
}

pub unsafe fn run() -> String {
    let mut out = String::new();
    replacing(&mut out);
    // Animationen: im Fenster, von Menüs, beim Verkleinern (mit Größe davor), von Listen und Hinweisen. Dazu Zeit und Fläche für das Verweilen.
    for action in [0x1042, 0x1002, 0x1004, 0x1006, 0x1012, 0x1014, 0x1016, 0x1018, 0x103e, 0x62, 0x64, 0x66] {
        let mut value = 77;
        let done = SystemParametersInfoW(action, 0, &mut value, 0);
        out += &format!("Angabe {action:x}: {done} {value}\n");
    }
    let mut small = [8, 77];
    out += &format!("Verkleinern: {} {small:?}\n", SystemParametersInfoW(0x48, 8, small.as_mut_ptr(), 0));
    let ask = |size: u32, flags: u32, window: nt::Word| {
        let mut track = Track { size, flags, window, time: 5 };
        SetLastError(0);
        let done = TrackMouseEvent(&mut track);
        format!("{done} {} {:x} {} {}", if done == 0 { GetLastError() } else { 0 }, track.flags, track.window, track.time)
    };
    let size = core::mem::size_of::<Track>() as u32;
    for (size, flags, window) in [(size, 0x4000_0000, 0), (size - 4, 2, 0), (size, 1, 0), (size, 2, 0), (size, 0x20, 0)] {
        out += &format!("Maus verfolgen {flags:x}: {}\n", ask(size, flags, window));
    }
    handlers(&mut out);
    waiting(&mut out);
    // Auf sich aufmerksam machen. Mit einem richtigen Fenster prüft es der Kernel, dort ist die Leiste.
    let size = core::mem::size_of::<Flash>() as u32;
    for (size, flags) in [(size, 3), (size - 4, 3), (size, 0x10)] {
        SetLastError(0);
        let done = FlashWindowEx(&Flash { size, window: 1, flags, count: 1, time: 0 });
        out += &format!("Aufmerksam {flags:x}: {done} {}\n", GetLastError());
    }
    SetLastError(0);
    let done = FlashWindow(1, 1);
    out += &format!("Aufmerksam: {done} {}\n", GetLastError());
    trifles(&mut out);
    out
}
