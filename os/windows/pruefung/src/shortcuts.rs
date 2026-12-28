// SPDX-License-Identifier: GPL-2.0-or-later
//! Verknüpfungen über COM anlegen, speichern und wieder laden, so wie Installationsprogramme es tun.
//! Auch das läuft unter Windows genauso und muss dort dasselbe ausgeben.
use alloc::{format, string::String, vec, vec::Vec};

type Guid = [u8; 16];

#[bridge::import]
#[link(name = "ole32", kind = "raw-dylib")]
extern "system" {
    fn CoInitialize(reserved: u64) -> u32;
    fn CoUninitialize();
    fn CoCreateInstance(class: *const u8, outer: u64, context: u32, interface: *const u8, result: *mut u64) -> u32;
    fn CoTaskMemFree(memory: *mut u16);
}
#[bridge::import]
#[link(name = "shell32", kind = "raw-dylib")]
extern "system" {
    fn SHGetPropertyStoreFromParsingName(name: *const u16, context: u64, flags: u32, kind: *const Guid, result: *mut u64) -> u32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: u64, disposition: u32, flags: u32, template: u64) -> u64;
    fn WriteFile(file: u64, buffer: *const u8, length: u32, count: *mut u32, overlapped: u64) -> i32;
    fn CloseHandle(handle: u64) -> i32;
    fn DeleteFileW(name: *const u16) -> i32;
}

const SYSTEM: [u8; 8] = [0xc0, 0, 0, 0, 0, 0, 0, 0x46];
const CLASS: Guid = guid(0x2_1401, 0, 0, SYSTEM);
const LINK: Guid = guid(0x2_14f9, 0, 0, SYSTEM);
const NARROW: Guid = guid(0x2_14ee, 0, 0, SYSTEM);
const FILE: Guid = guid(0x10b, 0, 0, SYSTEM);
const STORE: Guid = guid(0x886d_8eeb, 0x8cf2, 0x4446, [0x8d, 0x02, 0xcd, 0xba, 0x1d, 0xbd, 0xcf, 0x99]);
const fn guid(a: u32, b: u16, c: u16, d: [u8; 8]) -> Guid {
    let ([a0, a1, a2, a3], [b0, b1], [c0, c1]) = (a.to_le_bytes(), b.to_le_bytes(), c.to_le_bytes());
    [a0, a1, a2, a3, b0, b1, c0, c1, d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]]
}
/// IShellLinkDataList: Schalter der Datei und Blöcke dahinter
const DATA: Guid = guid(0x45e2_b4ae, 0xb1c3, 0x11d0, [0xb9, 0x2f, 0x00, 0xa0, 0xc9, 0x03, 0x12, 0xe1]);
/// PROPERTYKEY der Kennung für die Taskleiste, und eine ausgedachte
#[repr(C)]
struct Key(Guid, u32);
static APP: Key = Key(guid(0x9f4c_2855, 0x9f79, 0x4b39, [0xa8, 0xd0, 0xe1, 0xd4, 0x2d, 0xe1, 0xd5, 0xf3]), 5);
static NO_PIN: Key = Key(guid(0x9f4c_2855, 0x9f79, 0x4b39, [0xa8, 0xd0, 0xe1, 0xd4, 0x2d, 0xe1, 0xd5, 0xf3]), 9);
/// PROPVARIANT
#[repr(C)]
struct Value(u16, [u16; 3], [nt::Word; 2]);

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
fn text(units: &[u16]) -> String {
    String::from_utf16_lossy(units.split(|&unit| unit == 0).next().unwrap_or(&[]))
}
/// Methode mit Texten und Zahlen, jeder Wert so breit wie ein Zeiger. Fehlt das Objekt, zeigt das der Vergleich.
unsafe fn call<const N: usize>(object: u64, number: usize, values: [u64; N]) -> u32 {
    if object == 0 {
        return u32::MAX;
    }
    let [a, b, c, d] = core::array::from_fn(|at| values.get(at).copied().unwrap_or(0) as nt::Word);
    let (place, object) = ((object as *const *const usize).read().add(number).read(), object as nt::Word);
    type One = nt::Word;
    match N {
        0 => core::mem::transmute::<usize, unsafe extern "system" fn(One) -> u32>(place)(object),
        1 => core::mem::transmute::<usize, unsafe extern "system" fn(One, One) -> u32>(place)(object, a),
        2 => core::mem::transmute::<usize, unsafe extern "system" fn(One, One, One) -> u32>(place)(object, a, b),
        3 => core::mem::transmute::<usize, unsafe extern "system" fn(One, One, One, One) -> u32>(place)(object, a, b, c),
        _ => core::mem::transmute::<usize, unsafe extern "system" fn(One, One, One, One, One) -> u32>(place)(object, a, b, c, d),
    }
}
unsafe fn query(object: u64, kind: &Guid, result: &mut u64) -> u32 {
    let mut face: nt::Word = 0;
    let answer = call(object, 0, [kind.as_ptr() as u64, &raw mut face as u64]);
    *result = face as u64;
    answer
}
unsafe fn release(object: u64) {
    if object != 0 {
        call(object, 2, []);
    }
}
struct Shortcut {
    link: u64,
    narrow: u64,
    file: u64,
    store: u64,
}
impl Shortcut {
    unsafe fn new() -> Self {
        let mut link = 0;
        let made = CoCreateInstance((&CLASS as *const Guid).cast(), 0, 1, (&LINK as *const Guid).cast(), &mut link);
        let [narrow, file, store] = [NARROW, FILE, STORE].map(|kind| {
            let mut face = 0;
            say!("  Schnittstelle {:x}", query(link, &kind, &mut face));
            face
        });
        say!("  angelegt {made:x}");
        Shortcut { link, narrow, file, store }
    }
    unsafe fn set(&self, number: usize, value: &str) -> u32 {
        call(self.link, number, [wide(value).as_ptr() as u64])
    }
    unsafe fn path(&self, flags: u64) -> (u32, String) {
        let mut buffer = [7u16; 600];
        (call(self.link, 3, [buffer.as_mut_ptr() as u64, 600, 0, flags]), text(&buffer).replace("WINDOWS", "Windows"))
    }
    unsafe fn read(&self, number: usize) -> (u32, String) {
        let mut buffer = [7u16; 600];
        (call(self.link, number, [buffer.as_mut_ptr() as u64, 600]), text(&buffer))
    }
    unsafe fn all(&self) {
        let (mut icon, mut index, mut keys, mut show) = ([7u16; 600], 9i32, 9u16, 9i32);
        say!("  Ziel {:x?} roh {:x?}", self.path(0), self.path(4));
        say!("  Text {:x?} Ordner {:x?} Schalter {:x?}", self.read(6), self.read(8), self.read(10));
        say!("  Kürzel {:x} Fenster {:x} Symbol {:x}", call(self.link, 12, [&raw mut keys as u64]), call(self.link, 14, [&raw mut show as u64]),
            call(self.link, 16, [icon.as_mut_ptr() as u64, 600, &raw mut index as u64]));
        say!("  {keys:x} {show} {:?} {index}, geändert {:x}", text(&icon), call(self.file, 4, []));
    }
    unsafe fn save(&self, path: &str, remember: u64) -> u32 {
        call(self.file, 6, [wide(path).as_ptr() as u64, remember])
    }
    unsafe fn load(&self, path: &str) -> u32 {
        call(self.file, 5, [wide(path).as_ptr() as u64, 0])
    }
    unsafe fn current(&self, home: &str) -> (u32, String) {
        let mut name: nt::Word = 0;
        let answer = call(self.file, 8, [&raw mut name as u64]);
        if name == 0 {
            return (answer, "nichts".into());
        }
        let found = String::from_utf16_lossy(base::text::slice::<u16>(name as *const u16)).replace(home, "<O>");
        CoTaskMemFree(name as *mut u16);
        (answer, found)
    }
    unsafe fn close(self) {
        for face in [self.narrow, self.file, self.store, self.link] {
            release(face);
        }
    }
}
unsafe fn property(store: u64, key: &Key) -> String {
    let mut value = Value(9, [0; 3], [0; 2]);
    let answer = call(store, 5, [&raw const *key as u64, &raw mut value as u64]);
    let shown = match value.0 {
        31 => {
            let found = String::from_utf16_lossy(base::text::slice::<u16>(value.2[0] as *const u16));
            CoTaskMemFree(value.2[0] as *mut u16);
            found
        }
        11 => format!("{}", value.2[0] as u16 as i16),
        _ => String::new(),
    };
    format!("{answer:x} Art {} {shown:?}", value.0)
}
unsafe fn write(path: &str, content: &[u8]) {
    let file = CreateFileW(wide(path).as_ptr(), 0x4000_0000, 0, 0, 2, 0x80, 0);
    let mut count = 0;
    WriteFile(file, content.as_ptr(), content.len() as u32, &mut count, 0);
    CloseHandle(file);
}

/// `home` ist ein leerer Ordner, in dem die Prüfung schreiben darf.
pub unsafe fn run(home: &str) -> String {
    let name = |file: &str| format!("{home}\\{file}");
    say!("beginnt {}", CoInitialize(0) <= 1);
    say!("Neu");
    let new = Shortcut::new();
    new.all();
    say!("  Datei {:x?}, speichern ohne Namen {:x}", new.current(home), call(new.file, 6, [0, 1]));
    say!("  leer speichern {:x}, dann {:x?}", new.save(&name("leer.lnk"), 1), new.current(home));
    say!("Fehler");
    write(&name("kaputt.lnk"), b"das ist keine Verknuepfung");
    say!("  fehlt {:x}, Ordner fehlt {:x}, kaputt {:x}", new.load(&name("nichts.lnk")), new.load(&name("fort\\x.lnk")), new.load(&name("kaputt.lnk")));
    say!("  dahin geht es nicht {:x}, Ziel ohne Zeiger {:x}", new.save(&name("fort\\x.lnk"), 1), call(new.link, 20, [0]));
    let mut other = 0;
    say!("  fremde Schnittstelle {:x} {other}", query(new.link, &CLASS, &mut other));
    say!("Ziele");
    write(&name("Ziel.exe"), b"hallo");
    for target in [r"C:\Windows", "\"C:\\Windows\"", r"C:\gibt es nicht\x.exe", r"%windir%\x.exe", r"\\example.test\a\b.exe", ""] {
        say!("  {target}: {:x} {:x?} roh {:x?} auflösen {:x}", new.set(20, target), new.path(0), new.path(4),
            if target.starts_with(r"C:\W") || target.is_empty() { call(new.link, 19, [0, 1]) } else { 99 });
    }
    new.set(20, "ohne Ordner.exe");
    say!("  auf dem Schreibtisch {}", new.path(0).1.ends_with("Desktop\\ohne Ordner.exe"));
    new.set(20, &name("Ziel.exe"));
    let (mut found, mut short) = (vec![7u16; 296], [7u16; 5]);
    say!("  Angaben {:x}, kurz {:x} {:?}", call(new.link, 3, [short.as_mut_ptr() as u64, 0, found.as_mut_ptr() as u64, 0]),
        call(new.link, 3, [short.as_mut_ptr() as u64, 5, 0, 0]), text(&short).len());
    say!("  {} Größe {}", text(&found[22..]), found[16]);
    say!("Voll");
    say!("  {:x} {:x} {:x}", new.set(7, "Ein Text mit ä"), new.set(9, "%windir%"), new.set(11, "-a \"b c\""));
    say!("  {:x} {:x} {:x}", call(new.link, 13, [0x641]), call(new.link, 15, [3]), call(new.link, 17, [wide(r"C:\Windows\a.dll").as_ptr() as u64, -4i64 as u64]));
    new.set(20, r"%windir%\x.exe");
    new.all();
    let app = wide("Test.App");
    let value = Value(31, [0; 3], [app.as_ptr() as nt::Word, 0]);
    say!("  Kennung {}", property(new.store, &APP));
    say!("  setzen {:x} {:x}", call(new.store, 6, [&raw const APP as u64, &raw const value as u64]), call(new.store, 7, []));
    let yes = Value(11, [0; 3], [0xffff, 0]);
    say!("  setzen {:x}", call(new.store, 6, [&raw const NO_PIN as u64, &raw const yes as u64]));
    say!("  Kennung {}, {}", property(new.store, &APP), property(new.store, &NO_PIN));
    say!("  als Kopie {:x}, geändert {:x}, {:x?}", new.save(&name("kopie.lnk"), 0), call(new.file, 4, []), new.current(home));
    say!("  speichern {:x}, geändert {:x}, {:x?}", new.save(&name("voll.lnk"), 1), call(new.file, 4, []), new.current(home));
    new.set(7, "nach dem Speichern");
    say!("  noch einmal {:x}, geändert {:x}", call(new.file, 6, [0, 1]), call(new.file, 4, []));
    say!("Als Administrator");
    let (mut data, mut flags, mut block) = (0, 7u32, 7);
    say!("  Schnittstelle {:x}", query(new.link, &DATA, &mut data));
    say!("  lesen {:x} {:x}", call(data, 6, [&raw mut flags as u64]), flags & 0x2000);
    say!("  setzen {:x}, geändert {:x}", call(data, 7, [u64::from(flags | 0x2000)]), call(new.file, 4, []));
    say!("  lesen {:x} {:x}", call(data, 6, [&raw mut flags as u64]), flags & 0x2000);
    say!("  Block fehlt {:x} {block}, entfernen {:x}", call(data, 4, [0xa000_0002, &raw mut block as u64]), call(data, 5, [0xa000_0002]));
    release(data);
    call(new.file, 6, [0, 1]);
    say!("Schmal");
    let mut buffer = [7u8; 300];
    let answer = call(new.narrow, 3, [buffer.as_mut_ptr() as u64, 300, 0, 0]);
    say!("  {answer:x} {}", format!("{:?}", core::ffi::CStr::from_bytes_until_nul(&buffer)).replace("WINDOWS", "Windows"));
    say!("  {:x} {:x?}", call(new.narrow, 7, [c"schmaler Text".as_ptr() as u64]), new.read(6));
    say!("  {:x} {:x?}", call(new.narrow, 20, [c"C:\\Windows".as_ptr() as u64]), new.path(0));
    new.close();
    for file in ["leer.lnk", "kopie.lnk", "voll.lnk"] {
        say!("Geladen {file}");
        let old = Shortcut::new();
        say!("  {:x} {:x?}", old.load(&name(file)), old.current(home));
        old.all();
        say!("  Kennung {}, {}", property(old.store, &APP), property(old.store, &NO_PIN));
        let (mut data, mut flags) = (0, 7u32);
        query(old.link, &DATA, &mut data);
        say!("  als Administrator {:x} {:x}", call(data, 6, [&raw mut flags as u64]), flags & 0x2000);
        release(data);
        old.close();
    }
    say!("Direkt in der Datei");
    let mut store = 0;
    say!("  fehlt {:x}", SHGetPropertyStoreFromParsingName(wide(&name("nichts.lnk")).as_ptr(), 0, 2, &STORE, &mut store));
    say!("  öffnen {:x}", SHGetPropertyStoreFromParsingName(wide(&name("voll.lnk")).as_ptr(), 0, 2, &STORE, &mut store));
    let app = wide("Andere.App");
    let value = Value(31, [0; 3], [app.as_ptr() as nt::Word, 0]);
    say!("  {} setzen {:x} {:x}", property(store, &APP), call(store, 6, [&raw const APP as u64, &raw const value as u64]), call(store, 7, []));
    release(store);
    let last = Shortcut::new();
    say!("  {:x} {} {:x?} {:x?}", last.load(&name("voll.lnk")), property(last.store, &APP), last.path(4), last.read(6));
    last.close();
    for file in ["leer.lnk", "kaputt.lnk", "Ziel.exe", "kopie.lnk", "voll.lnk"] {
        DeleteFileW(wide(&name(file)).as_ptr());
    }
    CoUninitialize();
    core::mem::take(&mut *&raw mut SEEN)
}
