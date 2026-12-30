// SPDX-License-Identifier: GPL-2.0-or-later
//! Bibliotheken wieder entladen: wer mitzählt, wer Bescheid bekommt und dass danach alles frisch ist.
//! Auch das läuft unter Windows genauso und muss dort dasselbe ausgeben.
use alloc::{format, string::String, vec::Vec};
use core::ptr::{null, null_mut};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn LoadLibraryW(name: *const u16) -> u64;
    fn LoadLibraryExW(name: *const u16, file: u64, flags: u32) -> u64;
    fn FreeLibrary(module: u64) -> i32;
    fn GetProcAddress(module: u64, name: *const u8) -> u64;
    fn GetModuleHandleW(name: *const u16) -> u64;
    fn GetModuleHandleExW(flags: u32, name: *const u16, module: *mut u64) -> i32;
    fn GetLastError() -> u32;
    fn GetEnvironmentVariableW(name: *const u16, buffer: *mut u16, size: u32) -> u32;
    fn SetEnvironmentVariableW(name: *const u16, value: *const u16) -> i32;
    fn CreateThread(security: u64, stack: u64, entry: unsafe extern "system" fn(nt::Word) -> u32, argument: u64, flags: u32, id: *mut u32) -> u64;
    fn WaitForSingleObject(handle: u64, time: u32) -> u32;
    fn CloseHandle(handle: u64) -> i32;
    fn SetEvent(event: u64) -> i32;
    fn CreateEventW(security: u64, manual: i32, set: i32, name: *const u16) -> u64;
    fn CopyFileW(from: *const u16, to: *const u16, keep_existing: i32) -> i32;
    fn DeleteFileW(name: *const u16) -> i32;
    fn SetDllDirectoryW(folder: *const u16) -> i32;
    fn GetDllDirectoryW(size: u32, buffer: *mut u16) -> u32;
    fn AddDllDirectory(folder: *const u16) -> u64;
    fn RemoveDllDirectory(number: u64) -> i32;
    fn SetDefaultDllDirectories(places: u32) -> i32;
    fn SetLastError(error: u32);
    fn GetTempPathW(size: u32, buffer: *mut u16) -> u32;
}

#[bridge::import]
#[link(name = "ntdll", kind = "raw-dylib")]
extern "system" {
    fn RtlGetUnloadEventTraceEx(size: *mut nt::Word, count: *mut nt::Word, first: *mut nt::Word);
}

static mut SEEN: String = String::new();
macro_rules! say {
    ($($text:tt)*) => {{
        let line = format!($($text)*);
        let seen = &mut *&raw mut SEEN;
        seen.push_str(&line);
        seen.push('\n');
    }};
}
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
/// Was die Bibliothek seit dem letzten Mal erlebt hat
unsafe fn told() -> String {
    let (name, mut text) = (wide("PROBE"), [0u16; 200]);
    let length = GetEnvironmentVariableW(name.as_ptr(), text.as_mut_ptr(), 200) as usize;
    SetEnvironmentVariableW(name.as_ptr(), null());
    String::from_utf16_lossy(&text[..length])
}
unsafe fn count(module: u64) -> (u64, u32) {
    let (entry, mut shared) = (GetProcAddress(module, c"ProbeCount".as_ptr().cast()), 0);
    if entry == 0 {
        return (0, 0);
    }
    (client::sign(core::mem::transmute::<nt::Word, unsafe extern "system" fn(*mut u32) -> nt::Word>(entry as nt::Word)(&mut shared)), shared)
}
#[bridge::callback]
unsafe extern "system" fn work(orders: u64) -> u32 {
    let orders = &*(orders as *const [u64; 3]);
    say!("  Thread zählt {:?}", count(orders[0]));
    SetEvent(orders[1]);
    WaitForSingleObject(orders[2], 20_000);
    0
}

unsafe fn load(name: &[u16], flags: u32) -> (bool, u32) {
    SetLastError(7);
    let module = LoadLibraryExW(name.as_ptr(), 0, flags);
    let error = GetLastError();
    (module != 0 && FreeLibrary(module) == 1, if module != 0 { 0 } else { error })
}
/// Ordner, in denen ein Programm zusätzlich suchen lässt. `kopie-probe.dll` liegt nur in `folder`.
unsafe fn folders(folder: &str) {
    let name = wide("kopie-probe.dll");
    let get = |size: u32| {
        let mut buffer = [120u16; 40];
        let length = GetDllDirectoryW(size, buffer.as_mut_ptr());
        let end = buffer.iter().position(|&c| c == 0).unwrap_or(1);
        (length, String::from_utf16_lossy(&buffer[..end]))
    };
    for text in [r"C:\Windows", r"C:\Windows\", "", r"C:\gibtsnicht", "relativ", "a;b"] {
        SetLastError(7);
        say!("Ordner {text:?} {} {} {:?}", SetDllDirectoryW(wide(text).as_ptr()), GetLastError(), get(40));
    }
    say!("Platz {:?} {:?} {:?}", get(7), get(8), get(0));
    say!("ohne {} {:?} {:?} {:?}", SetDllDirectoryW(null()), get(1), get(0), load(&name, 0));
    let try_all = |what: &str| for flags in [0, 0x400, 0x1000, 0x800, 0x200, 0x100, 0x2000, 0x408, 8] {
        say!("{what} {flags:x} {:?}", load(&name, flags));
    };
    SetDllDirectoryW(wide(folder.trim_end_matches('\\')).as_ptr());
    try_all("einer");
    SetDllDirectoryW(null());
    for text in ["", r"C:\gibtsnicht", "relativ"] {
        SetLastError(7);
        say!("dazu {text:?} {} {}", AddDllDirectory(wide(text).as_ptr()), GetLastError());
    }
    let number = AddDllDirectory(wide(folder).as_ptr());
    say!("dazu {}", number != 0);
    try_all("dazu");
    for places in [0, 0x100, 0x4000, 0x2000, 0x800] {
        SetLastError(7);
        say!("ab Werk {places:x} {} {}", SetDefaultDllDirectories(places), GetLastError());
    }
    try_all("nur System");
    for text in ["kernel32.dll", r"C:\gibtsnicht.dll"] {
        say!("mit 8 {text} {:?}", load(&wide(text), 8));
    }
    say!("mit 8 und Ordner {:?}", load(&wide(&format!("{}kopie-probe.dll", folder)), 8));
    say!("ab Werk {}", SetDefaultDllDirectories(0x1000));
    try_all("überall");
    say!("wieder weg {} {:?}", RemoveDllDirectory(number), load(&name, 0));
    told();
}

/// Was Windows sich über Entladenes merkt: Größe, Plätze, und die letzten beiden Einträge ohne Adresse und Nummer
unsafe fn remembered(modules: &[(&[u16], u32)]) {
    let mut found = [0; 3];
    let [size, count, first] = &mut found;
    RtlGetUnloadEventTraceEx(size, count, first);
    let (size, count) = ((found[0] as *const u32).read() as usize, (found[1] as *const u32).read() as usize);
    say!("gemerkt {} {count}", size == 2 * size_of::<nt::Word>() + 84 + (size_of::<nt::Word>() - 4));
    let mut bases = Vec::new();
    for (name, flags) in modules {
        let module = LoadLibraryExW(name.as_ptr(), 0, *flags);
        bases.push(module);
        FreeLibrary(module);
    }
    let list = (found[2] as *const nt::Word).read() as usize;
    let entry = |i: usize| {
        let at = list + i * size;
        let words = at as *const nt::Word;
        let rest = (at + 2 * size_of::<nt::Word>()) as *const u32;
        let name = core::slice::from_raw_parts(rest.add(3).cast::<u16>(), 32);
        let end = name.iter().position(|&c| c == 0).unwrap_or(32);
        (rest.read(), u64::from(words.read()), words.add(1).read() != 0, rest.add(1).read() != 0, String::from_utf16_lossy(&name[..end]))
    };
    let mut all: Vec<_> = (0..count).map(entry).collect();
    all.sort();
    let last = &all[count - bases.len()..];
    for (i, (number, base, sized, dated, name)) in last.iter().enumerate() {
        say!("  {} {} {sized} {dated} {name:?}", number - last[0].0, *base == bases[i]);
    }
}

/// `folder` enthält `probe.dll`. Die Kopie kommt in den Ordner für Vorübergehendes, denn dorthin darf jeder schreiben.
pub unsafe fn run(folder: &str) -> String {
    let path = wide(&format!(r"{folder}\probe.dll"));
    let short = wide("probe.dll");
    let one = LoadLibraryW(path.as_ptr());
    say!("geladen {} {}", one != 0, told());
    say!("zählt {:?} {:?}", count(one), count(one));
    say!("noch einmal {} {:?}", LoadLibraryW(path.as_ptr()) == one, told());
    say!("mit anderem Weg {}", LoadLibraryW(wide(&format!(r"{folder}\.\PROBE.dll")).as_ptr()) == one);
    let mut held = 0;
    say!("gefunden {} {}", GetModuleHandleW(short.as_ptr()) == one, GetModuleHandleW(path.as_ptr()) == one);
    say!("festgehalten {} {}", GetModuleHandleExW(0, short.as_ptr(), &mut held), held == one);
    let mut seen = 0;
    say!("nur angesehen {} {}", GetModuleHandleExW(2, short.as_ptr(), &mut seen), seen == one);

    let (ready, go) = (CreateEventW(0, 0, 0, null()), CreateEventW(0, 0, 0, null()));
    let orders = [one, ready, go];
    let thread = CreateThread(0, 0, work, orders.as_ptr() as u64, 0, null_mut());
    WaitForSingleObject(ready, 20_000);
    say!("Thread läuft {:?}", told());
    SetEvent(go);
    WaitForSingleObject(thread, 20_000);
    CloseHandle(thread);
    say!("Thread zu Ende {:?}", told());

    for i in 1..=3 {
        say!("los {i}: {} {} {:?}", FreeLibrary(one), GetModuleHandleW(short.as_ptr()) == one, told());
    }
    say!("los 4: {} {} {:?}", FreeLibrary(one), GetModuleHandleW(short.as_ptr()) != 0, told());
    say!("danach {} {}", FreeLibrary(one), GetLastError());

    // Wieder geladen, fängt sie von vorn an, auch im threadeigenen Speicher.
    let one = LoadLibraryW(path.as_ptr());
    say!("frisch {} {:?} {:?}", one != 0, told(), count(one));
    // Eine Kopie anderswo ist eine andere Bibliothek, auch mit gleichem Namen.
    let mut place = [0u16; 261];
    let length = GetTempPathW(261, place.as_mut_ptr()) as usize;
    let other = wide(&format!("{}kopie-probe.dll", String::from_utf16_lossy(&place[..length])));
    say!("Kopie {}", CopyFileW(path.as_ptr(), other.as_ptr(), 0));
    let two = LoadLibraryExW(other.as_ptr(), 0, 8);
    say!("beide {} {} {:?} {:?} {:?}", two != 0, two != one, told(), count(two), count(one));
    say!("eine weg {} {:?} {:?}", FreeLibrary(two), told(), count(one));
    // Ein Thread, der schon lief, bevor sie kam, hat trotzdem seinen Speicher.
    SetEnvironmentVariableW(wide("PROBE_NEIN").as_ptr(), wide("1").as_ptr());
    say!("bleibt {} {:?}", FreeLibrary(one), told());
    let refused = LoadLibraryW(path.as_ptr());
    say!("abgelehnt {refused} {} {:?} {}", GetLastError(), told(), GetModuleHandleW(short.as_ptr()));
    SetEnvironmentVariableW(wide("PROBE_NEIN").as_ptr(), null());
    let mut good = 0;
    for _ in 0..300 {
        let module = LoadLibraryW(path.as_ptr());
        good += u32::from(module != 0 && count(module) == (41, 1) && FreeLibrary(module) == 1);
    }
    told();
    say!("oft {good}");
    remembered(&[(&path, 0), (&other, 8), (&path, 0)]);
    told();
    let one = LoadLibraryW(path.as_ptr());
    let mut pinned = 0;
    say!("angeheftet {} {}", GetModuleHandleExW(1, short.as_ptr(), &mut pinned), pinned == one);
    say!("los {} {}, {} {}", FreeLibrary(one), GetModuleHandleW(short.as_ptr()) == one, FreeLibrary(one), GetModuleHandleW(short.as_ptr()) == one);
    CloseHandle(ready);
    CloseHandle(go);
    // Am Ende, denn die Vorgabe lässt sich nicht mehr ganz zurücknehmen.
    folders(&String::from_utf16_lossy(&place[..length]));
    say!("Datei weg {}", DeleteFileW(other.as_ptr()));
    core::mem::take(&mut *&raw mut SEEN)
}
