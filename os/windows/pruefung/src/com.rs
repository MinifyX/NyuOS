// SPDX-License-Identifier: GPL-2.0-or-later
//! COM in einem Programm: An- und Abmelden, Klassen aus der Registry und selbst angemeldete, Kennungen, Datenströme.
//! Dieselbe Quelle läuft auch unter Windows. Was sie dort ausgibt, steht in `com.txt`, und genau das muss hier herauskommen.
use crate::api::CreateProcessW;
use alloc::{format, string::String, vec, vec::Vec};
use core::{ptr::{null, null_mut}, sync::atomic::{AtomicU32, AtomicU64, Ordering::SeqCst}};

/// Alles, was der Test beobachtet hat. Es läuft immer nur ein Thread, die anderen warten.
static mut SEEN: String = String::new();
macro_rules! say {
    ($($text:tt)*) => {{
        let line = format!($($text)*);
        let seen = &mut *&raw mut SEEN;
        seen.push_str(&line);
        seen.push('\n');
    }};
}

type Guid = [u8; 16];
#[bridge::import]
#[link(name = "ole32", kind = "raw-dylib")]
extern "system" {
    fn CoInitialize(reserved: u64) -> u32;
    fn CoInitializeEx(reserved: u64, kind: u32) -> u32;
    fn CoUninitialize();
    fn CoGetApartmentType(kind: *mut i32, more: *mut i32) -> u32;
    fn CoCreateInstance(class: *const u8, outer: u64, context: u32, interface: *const u8, result: *mut u64) -> u32;
    fn CoCreateInstanceEx(class: *const Guid, outer: u64, context: u32, server: u64, count: u32, wanted: *mut Wanted) -> u32;
    fn CoGetClassObject(class: *const Guid, context: u32, server: u64, interface: *const Guid, result: *mut u64) -> u32;
    fn CoRegisterClassObject(class: *const Guid, object: u64, context: u32, flags: u32, cookie: *mut u32) -> u32;
    fn CoRevokeClassObject(cookie: u32) -> u32;
    fn CoResumeClassObjects() -> u32;
    fn CoSuspendClassObjects() -> u32;
    fn CoFreeUnusedLibraries();
    fn CoGetMalloc(context: u32, result: *mut u64) -> u32;
    fn CoTaskMemAlloc(size: usize) -> *mut u8;
    fn CoTaskMemFree(memory: *mut u16);
    fn CLSIDFromString(text: *const u16, result: *mut Guid) -> u32;
    fn IIDFromString(text: *const u16, result: *mut Guid) -> u32;
    fn StringFromCLSID(class: *const Guid, result: *mut *mut u16) -> u32;
    fn CLSIDFromProgID(name: *const u16, result: *mut Guid) -> u32;
    fn ProgIDFromCLSID(class: *const Guid, result: *mut *mut u16) -> u32;
    fn CreateStreamOnHGlobal(memory: u64, delete: i32, result: *mut u64) -> u32;
    fn GetHGlobalFromStream(stream: u64, result: *mut u64) -> u32;
    fn CoMarshalInterThreadInterfaceInStream(interface: *const Guid, object: u64, result: *mut u64) -> u32;
    fn CoGetInterfaceAndReleaseStream(stream: u64, interface: *const Guid, result: *mut u64) -> u32;
    fn CoCreateFreeThreadedMarshaler(outer: u64, result: *mut u64) -> u32;
    fn CoAddRefServerProcess() -> u32;
    fn CoReleaseServerProcess() -> u32;
    fn OleRun(object: u64) -> u32;
    fn CoLockObjectExternal(object: u64, lock: i32, last: i32) -> u32;
    fn CoDisconnectObject(object: u64, reserved: u32) -> u32;
    fn CoGetCurrentProcess() -> u32;
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn RegSetKeyValueW(key: u64, path: *const u16, name: *const u16, kind: u32, data: *const u8, size: u32) -> u32;
    fn RegGetValueW(key: u64, below: *const u16, name: *const u16, flags: u32, kind: *mut u32, data: *mut u8, size: *mut u32) -> u32;
    fn RegOpenKeyExW(key: u64, path: *const u16, options: u32, access: u32, result: *mut u64) -> u32;
    fn RegSetValueExW(key: u64, name: *const u16, reserved: u32, kind: u32, data: *const u8, size: u32) -> u32;
    fn RegCloseKey(key: u64) -> u32;
    fn RegQueryInfoKeyW(key: u64, class: *mut u16, class_size: *mut u32, reserved: u64, keys: *mut u32, longest: *mut u32, longest_class: *mut u32,
        values: *mut u32, longest_value: *mut u32, largest: *mut u32, security: *mut u32, written: u64) -> u32;
    fn RegDeleteTreeW(key: u64, path: *const u16) -> u32;
    fn RegDeleteKeyValueW(key: u64, path: *const u16, name: *const u16) -> u32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetModuleFileNameW(module: u64, path: *mut u16, size: u32) -> u32;
    fn CreateThread(security: u64, stack: u64, entry: unsafe extern "system" fn(nt::Word) -> u32, argument: u64, flags: u32, id: *mut u32) -> u64;
    fn WaitForSingleObject(handle: u64, time: u32) -> u32;
    fn CloseHandle(handle: u64) -> i32;
    fn GlobalSize(memory: u64) -> usize;
    fn GetExitCodeProcess(process: u64, code: *mut u32) -> i32;
    fn GetModuleHandleW(name: *const u16) -> u64;
    fn GlobalLock(memory: u64) -> *mut u8;
    fn GlobalUnlock(memory: u64) -> i32;
}
#[repr(C)]
struct Wanted {
    interface: *const Guid,
    object: nt::Word,
    result: u32,
}

const fn guid(a: u32, b: u16, c: u16, d: [u8; 8]) -> Guid {
    let ([a0, a1, a2, a3], [b0, b1], [c0, c1]) = (a.to_le_bytes(), b.to_le_bytes(), c.to_le_bytes());
    [a0, a1, a2, a3, b0, b1, c0, c1, d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]]
}
const fn system(number: u32) -> Guid {
    guid(number, 0, 0, [0xc0, 0, 0, 0, 0, 0, 0, 0x46])
}
const UNKNOWN: Guid = system(0);
const FACTORY: Guid = system(1);
const MALLOC: Guid = system(2);
const MARSHAL: Guid = system(3);
const STREAM: Guid = system(12);
const SEQUENTIAL: Guid = guid(0x0c73_3a30, 0x2a1c, 0x11ce, [0xad, 0xe5, 0, 0xaa, 0, 0x44, 0x77, 0x3d]);
/// Nur für diesen Test: die Klassen und eine Schnittstelle, die niemand kennt
const fn class(number: u16) -> Guid {
    guid(0x6e79_756f, 0x7343, number, [0x9f, 0x4d, 0x54, 0x65, 0x73, 0x74, 0x4e, 0x79])
}
const OWN: Guid = class(0x4fff);
const CLASSES: u64 = 0xffff_ffff_8000_0001;

static MADE: AtomicU32 = AtomicU32::new(0);
static LIVING: AtomicU32 = AtomicU32::new(0);
static LOCKED: AtomicU32 = AtomicU32::new(0);
static ASKED: AtomicU32 = AtomicU32::new(0);
static UNLOAD: AtomicU32 = AtomicU32::new(0);

/// Klassenobjekt und Objekt zugleich. Es lebt für immer und zählt nur mit.
#[repr(C)]
struct Thing {
    table: &'static Table,
    count: AtomicU32,
}
#[repr(transparent)]
struct Table([*const (); 5]);
unsafe impl Sync for Table {}
static TABLE: Table = Table([query as *const (), hold as *const (), release as *const (), create as *const (), lock as *const ()]);
static MAKER: Thing = Thing { table: &TABLE, count: AtomicU32::new(0) };
static PRODUCT: Thing = Thing { table: &TABLE, count: AtomicU32::new(0) };

#[bridge::callback]
unsafe extern "system" fn query(this: *const Thing, kind: *const Guid, result: *mut u64) -> u32 {
    let known = *kind == UNKNOWN || *kind == if core::ptr::eq(this, &MAKER) { FACTORY } else { OWN };
    result.write(if known { this as u64 } else { 0 });
    if !known {
        return 0x8000_4002;
    }
    hold(this);
    0
}
unsafe extern "system" fn hold(this: *const Thing) -> u32 {
    (*this).count.fetch_add(1, SeqCst) + 1
}
unsafe extern "system" fn release(this: *const Thing) -> u32 {
    (*this).count.fetch_sub(1, SeqCst) - 1
}
#[bridge::callback]
unsafe extern "system" fn create(_this: *const Thing, outer: u64, kind: *const Guid, result: *mut u64) -> u32 {
    MADE.fetch_add(1, SeqCst);
    result.write(0);
    if outer != 0 {
        return 0x8004_0110;
    }
    wide_query(&PRODUCT, kind, result)
}
unsafe extern "system" fn lock(_this: *const Thing, on: i32) -> u32 {
    LOCKED.fetch_add(if on != 0 { 1 } else { u32::MAX }, SeqCst);
    0
}
/// Als wäre dieses Programm eine Bibliothek mit Klassen: Die Registry verweist auf seine eigene Datei.
#[bridge::export]
unsafe extern "system" fn DllGetClassObject(wanted: *const Guid, kind: *const Guid, result: *mut u64) -> u32 {
    ASKED.fetch_add(1, SeqCst);
    result.write(0);
    if *wanted == class(0x4002) {
        return 0x8004_0111;
    }
    if *wanted == class(0x4003) {
        return 0x8000_4005;
    }
    wide_query(&MAKER, kind, result)
}
#[bridge::export]
unsafe extern "system" fn DllCanUnloadNow() -> u32 {
    UNLOAD.fetch_add(1, SeqCst);
    1
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
fn name(g: &Guid) -> String {
    format!("{:08X}-{:04X}-{:04X}-{}", u32::from_le_bytes([g[0], g[1], g[2], g[3]]), u16::from_le_bytes([g[4], g[5]]),
        u16::from_le_bytes([g[6], g[7]]), g[8..].iter().map(|b| format!("{b:02X}")).collect::<String>())
}
unsafe fn set(path: &str, value: &str, text: &str) {
    let text = wide(text);
    let name = wide(value);
    let name = if value.is_empty() { null() } else { name.as_ptr() };
    let done = RegSetKeyValueW(CLASSES, wide(&format!(r"Software\Classes\{path}")).as_ptr(), name, 1, text.as_ptr().cast(), 2 * text.len() as u32);
    assert!(done == 0, "Registry: {done}");
}
unsafe fn unset(path: &str) {
    RegDeleteTreeW(CLASSES, wide(&format!(r"Software\Classes\{path}")).as_ptr());
}
fn key(class: &Guid) -> String {
    let text = name(class);
    format!(r"CLSID\{{{}-{}}}", &text[..23], &text[23..].trim_start_matches('-'))
}
unsafe fn text_of(text: *mut u16) -> String {
    if text.is_null() {
        return "-".into();
    }
    let length = (0..).take_while(|&i| *text.add(i) != 0).count();
    let result = String::from_utf16_lossy(core::slice::from_raw_parts(text, length));
    CoTaskMemFree(text);
    result
}
unsafe fn method<T: Copy>(object: u64, number: usize) -> T {
    core::mem::transmute_copy(&(object as *const *const nt::Word).read().add(number).read())
}
unsafe fn free(object: u64) -> u32 {
    if object == 0 { 0 } else { method::<unsafe extern "system" fn(nt::Word) -> u32>(object, 2)(object as nt::Word) }
}
unsafe fn has(object: u64, kind: &Guid) -> u32 {
    let mut other = 0;
    let code = method::<unsafe extern "system" fn(nt::Word, *const Guid, *mut nt::Word) -> u32>(object, 0)(object as nt::Word, kind, &mut other);
    free(client::sign(other));
    code
}
/// Führt etwas in einem neuen Thread aus und wartet darauf.
unsafe fn beside(work: unsafe fn()) {
    #[bridge::callback]
    unsafe extern "system" fn start(work: u64) -> u32 {
        core::mem::transmute::<usize, unsafe fn()>(work as usize)();
        0
    }
    let thread = CreateThread(0, 0, start, work as usize as u64, 0, null_mut());
    assert!(thread != 0 && WaitForSingleObject(thread, 20_000) == 0);
    CloseHandle(thread);
}
unsafe fn make(what: &str, class: &Guid, context: u32, kind: &Guid) {
    let (made, asked) = (MADE.load(SeqCst), ASKED.load(SeqCst));
    let mut object = 7;
    let code = CoCreateInstance(class.as_ptr(), 0, context, kind.as_ptr(), &mut object);
    say!("{what}: {code:x}, Objekt {}, erzeugt {}, gefragt {}", if object == 0 { "keins" } else { "da" }, MADE.load(SeqCst) - made,
        ASKED.load(SeqCst) - asked);
    if code == 0 {
        free(object);
    }
}
unsafe fn apartment(what: &str) {
    let (mut kind, mut more) = (-9, -9);
    let code = CoGetApartmentType(&mut kind, &mut more);
    say!("{what}: {code:x} {kind} {more}");
}

unsafe fn joining() {
    apartment("vorher");
    make("nicht angemeldet", &class(0x4001), 1, &UNKNOWN);
    let mut object = 7;
    say!("Klasse unangemeldet: {:x} {object}", CoGetClassObject(&class(0x4001), 1, 0, &FACTORY, &mut object));
    say!("an {:x}", CoInitialize(0));
    apartment("erster Thread");
    say!("noch einmal {:x}, anders {:x}", CoInitializeEx(0, 2), CoInitializeEx(0, 0));
    say!("mit Merkmalen {:x}", CoInitializeEx(0, 0xe));
    beside(|| {
        apartment("zweiter Thread vorher");
        make("zweiter Thread", &class(0x4001), 1, &UNKNOWN);
        say!("zweiter an {:x}", CoInitializeEx(0, 2));
        apartment("zweiter Thread");
        CoUninitialize();
        say!("frei an {:x}", CoInitializeEx(0, 0));
        apartment("frei");
        say!("frei anders {:x}", CoInitialize(0));
        beside(|| {
            apartment("ohne Anmeldung neben freien");
            make("ohne Anmeldung", &class(0x4fee), 1, &UNKNOWN);
        });
        CoUninitialize();
        apartment("zweiter Thread nachher");
    });
    CoUninitialize();
    CoUninitialize();
    apartment("einmal übrig");
    CoUninitialize();
    apartment("nachher");
    CoUninitialize();
    say!("reserviert {:x}", CoInitializeEx(5, 0));
    say!("falsche Art {:x}", CoInitializeEx(0, 0x40));
    apartment("nach Fehlern");
    say!("frei {:x}", CoInitializeEx(0, 0));
    apartment("frei");
    CoUninitialize();
}

unsafe fn names() {
    for text in ["{00000000-0000-0000-C000-000000000046}", "{0000000c-0000-0000-c000-000000000046}", "00000000-0000-0000-C000-000000000046",
        "{00000000-0000-0000-C000-000000000046", "{00000000-0000-0000-C000-000000000046}x", "{0000000g-0000-0000-C000-000000000046}",
        "{00000000 0000-0000-C000-000000000046}", "", "gibt.es.nicht", " {00000000-0000-0000-C000-000000000046}"] {
        let (mut one, mut two) = ([0xaa; 16], [0xaa; 16]);
        let (a, b) = (CLSIDFromString(wide(text).as_ptr(), &mut one), IIDFromString(wide(text).as_ptr(), &mut two));
        say!("Kennung {text:?}: {a:x} {}, {b:x} {}", name(&one), name(&two));
    }
    let mut one = [0xaa; 16];
    say!("leer: {:x} {}", CLSIDFromString(null(), &mut one), name(&one));
    let mut one = [0xaa; 16];
    say!("leer: {:x} {}", IIDFromString(null(), &mut one), name(&one));
    let mut text = null_mut();
    say!("Text: {:x} {}", StringFromCLSID(&STREAM, &mut text), text_of(text));
    let mut one = [0xaa; 16];
    say!("Name fehlt: {:x} {}", CLSIDFromProgID(wide("NyuOS.Gibt.Es.Nicht").as_ptr(), &mut one), name(&one));
    let mut text = 5 as *mut u16;
    let code = ProgIDFromCLSID(&class(0x4fee), &mut text);
    say!("kein Name: {code:x} {}", text.is_null());
}

unsafe fn registry(me: &str) {
    for number in 0x4001..=0x4003 {
        set(&format!(r"{}\InprocServer32", key(&class(number))), "", me);
        set(&format!(r"{}\InprocServer32", key(&class(number))), "ThreadingModel", "Both");
    }
    set(&key(&class(0x4004)), "", "ohne Datei");
    set(&format!(r"{}\InprocServer32", key(&class(0x4005))), "", r"C:\gibt\es\nicht.dll");
    set(&format!(r"{}\InprocServer32", key(&class(0x4006))), "", "kernel32.dll");
    set(&format!(r"{}\InprocServer32", key(&class(0x4007))), "", &format!("\"{me}\""));
    set(&format!(r"{}\InprocServer32", key(&class(0x400d))), "ThreadingModel", "Both");
    for (number, model) in [(0x4008, "Apartment"), (0x4009, "Free"), (0x400a, "Neutral"), (0x400b, "Unsinn"), (0x400c, "both")] {
        set(&format!(r"{}\InprocServer32", key(&class(number))), "", me);
        set(&format!(r"{}\InprocServer32", key(&class(number))), "ThreadingModel", model);
    }
    set(r"NyuOS.Pruefung.1\CLSID", "", &key(&class(0x4001))[6..]);
    set(r"NyuOS.Pruefung\CurVer", "", "NyuOS.Pruefung.1");
    set(r"NyuOS.Kaputt\CLSID", "", "keine Kennung");
    set(&format!(r"{}\ProgID", key(&class(0x4001))), "", "NyuOS.Pruefung.1");
    set(&format!(r"{}\TreatAs", key(&class(0x4010))), "", &key(&class(0x4001))[6..]);

    say!("an {:x}", CoInitialize(0));
    make("Klasse", &class(0x4001), 1, &UNKNOWN);
    make("noch einmal", &class(0x4001), 1, &OWN);
    make("alle Arten", &class(0x4001), 23, &OWN);
    make("andere Schnittstelle", &class(0x4001), 1, &STREAM);
    make("nur Programme", &class(0x4001), 4, &OWN);
    make("Art 0", &class(0x4001), 0, &OWN);
    make("nur Helfer", &class(0x4001), 2, &OWN);
    make("kennt sie nicht", &class(0x4002), 1, &OWN);
    make("scheitert", &class(0x4003), 1, &OWN);
    make("ohne Datei", &class(0x4004), 1, &OWN);
    make("Datei fehlt", &class(0x4005), 1, &OWN);
    make("ohne Einstieg", &class(0x4006), 1, &OWN);
    make("in Anführungszeichen", &class(0x4007), 1, &OWN);
    make("nur Modell", &class(0x400d), 1, &OWN);
    make("unbekannt", &class(0x4fee), 1, &OWN);
    make("Ersatz", &class(0x4010), 1, &OWN);
    for (number, model) in [(0x4008, "Apartment"), (0x400b, "Unsinn"), (0x400c, "both")] {
        make(model, &class(number), 1, &OWN);
    }
    let mut object = 7;
    say!("umschlossen: {:x} {object}", CoCreateInstance(class(0x4001).as_ptr(), &raw const PRODUCT as u64, 1, UNKNOWN.as_ptr(), &mut object));
    say!("ohne Ziel: {:x}", CoCreateInstance(class(0x4001).as_ptr(), 0, 1, UNKNOWN.as_ptr(), null_mut()));
    let mut maker = 0;
    say!("Klassenobjekt: {:x} {}", CoGetClassObject(&class(0x4001), 1, 0, &FACTORY, &mut maker), maker == &raw const MAKER as u64);
    free(maker);
    say!("falsche Schnittstelle: {:x} {maker}", CoGetClassObject(&class(0x4001), 1, 0, &STREAM, &mut maker));
    let mut wanted = [UNKNOWN, STREAM, OWN].map(|kind| Wanted { interface: alloc::boxed::Box::leak(alloc::boxed::Box::new(kind)), object: 0, result: 7 });
    let code = CoCreateInstanceEx(&class(0x4001), 0, 1, 0, 3, wanted.as_mut_ptr());
    say!("mehrere: {code:x} {}", wanted.iter().map(|w| format!("[{} {:x}]", w.object != 0, w.result)).collect::<String>());
    wanted.iter().for_each(|one| { free(client::sign(one.object)); });
    wanted[1].object = 0;
    let code = CoCreateInstanceEx(&class(0x4001), 0, 1, 0, 1, &mut wanted[1]);
    say!("mehrere, keine passt: {code:x} {} {:x}", wanted[1].object, wanted[1].result);
    say!("mehrere, null: {:x}", CoCreateInstanceEx(&class(0x4001), 0, 1, 0, 0, wanted.as_mut_ptr()));

    for text in ["NyuOS.Pruefung.1", "nyuos.pruefung", "NyuOS.Kaputt"] {
        let (mut one, mut two) = ([0xaa; 16], [0xaa; 16]);
        let (a, b) = (CLSIDFromProgID(wide(text).as_ptr(), &mut one), CLSIDFromString(wide(text).as_ptr(), &mut two));
        say!("{text}: {a:x} {}, {b:x} {}", name(&one), name(&two));
    }
    let mut text = null_mut();
    let code = ProgIDFromCLSID(&class(0x4001), &mut text);
    say!("Name dazu: {code:x} {}", text_of(text));
    let before = UNLOAD.load(SeqCst);
    CoFreeUnusedLibraries();
    say!("darf weg? gefragt {}", UNLOAD.load(SeqCst) > before);
    CoUninitialize();

    beside(|| {
        say!("frei an {:x}", CoInitializeEx(0, 0));
        for (number, model) in [(0x4001, "Both"), (0x4009, "Free")] {
            make(model, &class(number), 1, &OWN);
        }
        CoUninitialize();
    });
    // Entfernt gilt sofort, auch wenn die Klasse eben noch ging.
    RegDeleteKeyValueW(CLASSES, wide(&format!(r"Software\Classes\{}\InprocServer32", key(&class(0x4001)))).as_ptr(), null());
    unset(&key(&class(0x4001)));
    say!("an {:x}", CoInitialize(0));
    make("entfernt", &class(0x4001), 1, &OWN);
    CoUninitialize();
}
unsafe fn cleanup() {
    (0x4001..=0x4010).for_each(|number| unset(&key(&class(number))));
    ["NyuOS.Pruefung.1", "NyuOS.Pruefung", "NyuOS.Kaputt"].iter().for_each(|name| unset(name));
}

unsafe fn own_classes() {
    let one = class(0x4020);
    let mut cookie = 7;
    say!("unangemeldet: {:x} {cookie}", CoRegisterClassObject(&one, &raw const MAKER as u64, 1, 1, &mut cookie));
    say!("an {:x}", CoInitialize(0));
    say!("ohne Objekt: {:x}", CoRegisterClassObject(&one, 0, 1, 1, &mut cookie));
    for (context, flags) in [(1, 0), (1, 1), (4, 0), (4, 1), (4, 2), (5, 2), (4, 5), (0, 1)] {
        let mut cookie = 0;
        let code = CoRegisterClassObject(&one, &raw const MAKER as u64, context, flags, &mut cookie);
        say!("Anmeldung {context} {flags}: {code:x} {}", cookie != 0);
        make("  eingebaut", &one, 1, &OWN);
        if context == 1 {
            make("  noch einmal", &one, 1, &OWN);
        }
        if flags & 4 != 0 {
            say!("  freigegeben {:x}", CoResumeClassObjects());
            make("  danach", &one, 1, &OWN);
        }
        if cookie != 0 {
            say!("  ab {:x}, wieder {:x}", CoRevokeClassObject(cookie), CoRevokeClassObject(cookie));
        }
        make("  abgemeldet", &one, 1, &OWN);
    }
    let (mut first, mut second) = (0, 0);
    say!("doppelt: {:x} {:x} {}", CoRegisterClassObject(&one, &raw const MAKER as u64, 1, 1, &mut first),
        CoRegisterClassObject(&one, &raw const MAKER as u64, 1, 1, &mut second), first != second);
    CoRevokeClassObject(first);
    make("  einer weg", &one, 1, &OWN);
    CoRevokeClassObject(second);
    say!("anhalten {:x}", CoSuspendClassObjects());
    CoResumeClassObjects();
    say!("Programm zählt: {} {} {} {}", CoAddRefServerProcess(), CoAddRefServerProcess(), CoReleaseServerProcess(), CoReleaseServerProcess());
    say!("starten: {:x}", OleRun(&raw const PRODUCT as u64));
    let before = PRODUCT.count.load(SeqCst);
    let code = CoLockObjectExternal(&raw const PRODUCT as u64, 1, 0);
    let held = PRODUCT.count.load(SeqCst) > before;
    let back = CoLockObjectExternal(&raw const PRODUCT as u64, 0, 1);
    say!("festhalten: {code:x} {held}, {back:x} {}", PRODUCT.count.load(SeqCst) == before);
    say!("trennen: {:x}", CoDisconnectObject(&raw const PRODUCT as u64, 0));
    say!("Nummer des Prozesses {}", CoGetCurrentProcess() != 0 && CoGetCurrentProcess() == CoGetCurrentProcess());
    CoUninitialize();
}

unsafe fn memory() {
    let mut heap = 0;
    say!("Speicher: {:x}", CoGetMalloc(1, &mut heap));
    say!("Speicher, falsch: {:x}", CoGetMalloc(2, &mut heap));
    CoGetMalloc(1, &mut heap);
    say!("  {:x} {:x} {:x}", has(heap, &UNKNOWN), has(heap, &MALLOC), has(heap, &STREAM));
    let block = method::<unsafe extern "system" fn(nt::Word, usize) -> nt::Word>(heap, 3)(heap as nt::Word, 100);
    let size = method::<unsafe extern "system" fn(nt::Word, nt::Word) -> usize>(heap, 6);
    let owned = method::<unsafe extern "system" fn(nt::Word, nt::Word) -> i32>(heap, 7);
    say!("  Größe {} {}, unseres {} {}", size(heap as nt::Word, block), size(heap as nt::Word, 0) as isize, owned(heap as nt::Word, block), owned(heap as nt::Word, 0));
    let block = method::<unsafe extern "system" fn(nt::Word, nt::Word, usize) -> nt::Word>(heap, 4)(heap as nt::Word, block, 300);
    say!("  Größe {}", size(heap as nt::Word, block));
    CoTaskMemFree(block as *mut u16);
    let other = CoTaskMemAlloc(0);
    say!("  leer {}", !other.is_null());
    CoTaskMemFree(other.cast());
    method::<unsafe extern "system" fn(nt::Word)>(heap, 8)(heap as nt::Word);
}

/// STATSTG
#[repr(C)]
#[derive(Default)]
struct State {
    name: nt::Word,
    kind: u32,
    size: nt::Full,
    times: [nt::Full; 3],
    mode: u32,
    locks: u32,
    class: Guid,
    bits: u32,
    reserved: u32,
}
unsafe fn stream() {
    let mut stream = 0;
    say!("Strom: {:x}", CreateStreamOnHGlobal(0, 1, &mut stream));
    say!("  {:x} {:x} {:x} {:x}", has(stream, &UNKNOWN), has(stream, &SEQUENTIAL), has(stream, &STREAM), has(stream, &MALLOC));
    let read = method::<unsafe extern "system" fn(nt::Word, *mut u8, u32, *mut u32) -> u32>(stream, 3);
    let write = method::<unsafe extern "system" fn(nt::Word, *const u8, u32, *mut u32) -> u32>(stream, 4);
    let seek = method::<unsafe extern "system" fn(nt::Word, nt::FullSigned, u32, *mut nt::Full) -> u32>(stream, 5);
    let resize = method::<unsafe extern "system" fn(nt::Word, nt::Full) -> u32>(stream, 6);
    let copy = method::<unsafe extern "system" fn(nt::Word, nt::Word, nt::Full, *mut nt::Full, *mut nt::Full) -> u32>(stream, 7);
    let state = method::<unsafe extern "system" fn(nt::Word, *mut State, u32) -> u32>(stream, 12);
    let clone = method::<unsafe extern "system" fn(nt::Word, *mut nt::Word) -> u32>(stream, 13);
    let (mut count, mut place, mut data) = (7, 7, [0xaa; 16]);
    say!("  lesen leer {:x} {count}", { let code = read(stream as nt::Word, data.as_mut_ptr(), 4, &mut count); code });
    say!("  schreiben {:x} {count}", { let code = write(stream as nt::Word, b"Hallo Welt".as_ptr(), 10, &mut count); code });
    for (by, from) in [(0, 0), (4, 0), (2, 1), (-3, 2), (-20, 0), (-20, 1), (100, 2), (0, 1), (0, 3), (-1, 0)] {
        let code = seek(stream as nt::Word, by, from, &mut place);
        say!("  springen {by} {from}: {code:x} {place}");
    }
    let code = read(stream as nt::Word, data.as_mut_ptr(), 4, &mut count);
    say!("  hinter dem Ende {code:x} {count}");
    seek(stream as nt::Word, 6, 0, null_mut());
    let code = read(stream as nt::Word, data.as_mut_ptr(), 16, &mut count);
    say!("  der Rest {code:x} {count} {:?}", String::from_utf8_lossy(&data[..4]));
    seek(stream as nt::Word, 20, 0, null_mut());
    let code = write(stream as nt::Word, b"x".as_ptr(), 1, null_mut());
    let mut about = State::default();
    say!("  dahinter {code:x}, {:x} Art {} Größe {} Modus {:x} Sperren {}", state(stream as nt::Word, &mut about, 1), about.kind, about.size, about.mode, about.locks);
    seek(stream as nt::Word, 8, 0, null_mut());
    read(stream as nt::Word, data.as_mut_ptr(), 13, null_mut());
    say!("  Lücke {:?} {:?}", &data[..2], data[12]);
    let mut other = 0;
    say!("  zweiter {:x}", clone(stream as nt::Word, &mut other));
    seek(stream as nt::Word, 0, 0, null_mut());
    seek(other, 0, 1, &mut place);
    say!("  eigene Stelle {place}");
    write(other, b"!".as_ptr(), 1, null_mut());
    seek(stream as nt::Word, 21, 0, null_mut());
    let code = read(stream as nt::Word, data.as_mut_ptr(), 4, &mut count);
    say!("  gemeinsamer Inhalt {code:x} {count} {}", data[0]);
    say!("  kürzen {:x}", resize(stream as nt::Word, 5));
    state(other, &mut about, 0);
    say!("  jetzt {} {}", about.size, about.name);
    let (mut target, mut got, mut put) = (0, 7, 7);
    CreateStreamOnHGlobal(0, 1, &mut target);
    seek(stream as nt::Word, 1, 0, null_mut());
    say!("  umfüllen {:x} {got} {put}", { let code = copy(stream as nt::Word, target as nt::Word, 100, &mut got, &mut put); code });
    let mut memory = 0;
    let code = GetHGlobalFromStream(target, &mut memory);
    let bytes = core::slice::from_raw_parts(GlobalLock(memory), 4).to_vec();
    GlobalUnlock(memory);
    say!("  Speicher {code:x} {:?} {}", String::from_utf8_lossy(&bytes), GlobalSize(memory) >= 4);
    say!("  kein Strom von hier {:x}", GetHGlobalFromStream(&raw const PRODUCT as u64, &mut memory));
    say!("  Reste {} {} {}", free(target), free(client::sign(other)), free(stream));
}

static PASSED: AtomicU64 = AtomicU64::new(0);
unsafe fn passing() {
    say!("an {:x}", CoInitializeEx(0, 0));
    let (mut helper, mut inner) = (0, 0);
    say!("frei beweglich {:x}", CoCreateFreeThreadedMarshaler(0, &mut helper));
    let code = method::<unsafe extern "system" fn(nt::Word, *const Guid, *mut nt::Word) -> u32>(helper, 0)(helper as nt::Word, &MARSHAL, &mut inner);
    say!("  {code:x} {}", inner != 0);
    free(client::sign(inner));
    free(helper);
    let mut parcel = 0;
    say!("einpacken {:x}", CoMarshalInterThreadInterfaceInStream(&UNKNOWN, &raw const PRODUCT as u64, &mut parcel));
    PASSED.store(parcel, SeqCst);
    beside(|| {
        CoInitializeEx(0, 0);
        let mut object = 0;
        let code = CoGetInterfaceAndReleaseStream(PASSED.load(SeqCst), &UNKNOWN, &mut object);
        say!("auspacken {code:x} {}", object == &raw const PRODUCT as u64);
        free(object);
        CoUninitialize();
    });
    CoUninitialize();
}

/// Mit Administratorrechten zählt nicht, was der Benutzer angemeldet hat. Sonst bekäme jedes Programm seinen Code hinein.
/// Unter Windows läuft das nicht mit, dort bräuchte es die Rechte wirklich.
#[allow(dead_code)]
pub unsafe fn elevated() {
    let mut path = vec![0u16; 1024];
    let length = GetModuleFileNameW(0, path.as_mut_ptr(), 1024) as usize;
    let wanted = class(0x4030);
    set(&format!(r"{}\InprocServer32", key(&wanted)), "", &String::from_utf16_lossy(&path[..length]));
    set(r"NyuOS.Pruefung.1\CLSID", "", &key(&wanted)[6..]);
    let (mut object, mut named) = (0, [0; 16]);
    CoInitialize(0);
    let code = CoCreateInstance(wanted.as_ptr(), 0, 1, UNKNOWN.as_ptr(), &mut object);
    let name = CLSIDFromProgID(wide("NyuOS.Pruefung.1").as_ptr(), &mut named);
    CoUninitialize();
    // Auch wer selbst in HKEY_CLASSES_ROOT nachsieht, findet es nicht.
    let mut size = 0;
    let seen = RegGetValueW(0xffff_ffff_8000_0000, wide(r"NyuOS.Pruefung.1\CLSID").as_ptr(), null(), 2, null_mut(), null_mut(), &mut size);
    assert!(seen == 2, "{seen}");
    unset(&key(&wanted));
    unset("NyuOS.Pruefung.1");
    assert!(code == 0x8004_0154 && object == 0 && ASKED.load(SeqCst) == 0 && name == 0x8004_01f3, "{code:x} {name:x}");
}

/// Klassen in einer richtigen Bibliothek, angemeldet mit `regsvr32`. `step`: `an` und `ab` laufen mit Administratorrechten.
#[allow(dead_code)]
pub unsafe fn library(step: &str) {
    let start = |line: &str| {
        let (mut startup, mut result, mut code) = ([0u64; 13], [0u64; 3], 7);
        startup[0] = 104;
        let made = CreateProcessW(null(), wide(line).as_mut_ptr(), 0, 0, 0, 0, 0, null(), &startup, &mut result);
        assert!(made != 0 && WaitForSingleObject(result[0], 20_000) == 0, "{line}");
        GetExitCodeProcess(result[0], &mut code);
        CloseHandle(result[0]);
        CloseHandle(result[1]);
        code
    };
    let root = 0xffff_ffff_8000_0000;
    let read = |path: &str, name: &str| {
        let (mut text, mut size) = ([0u16; 200], 400);
        let code = RegGetValueW(root, wide(path).as_ptr(), wide(name).as_ptr(), 2, null_mut(), text.as_mut_ptr().cast(), &mut size);
        let length = text.iter().position(|&c| c == 0).unwrap_or(200);
        if code == 0 { String::from_utf16_lossy(&text[..length]) } else { format!("Fehler {code}") }
    };
    if step == "an" {
        // Endzahlen wie unter Windows gemessen
        for (line, wanted) in [("/s", 1), ("/s gibtesnicht.dll", 3), ("/s kernel32.dll", 4), ("/s /n kernel32.dll", 1), ("/s /n /i kernel32.dll", 4),
            ("/s /x kernel32.dll", 1), ("/s kernel32.dll gibtesnicht.dll", 3), ("/s gibtesnicht.dll kernel32.dll", 3), ("-s kernel32.dll", 4),
            ("/s /u /i kernel32.dll", 4), (r#"/s /i:"zwei Worte" "C:\Test\probe.dll""#, 0)] {
            assert!(start(&format!("regsvr32 {line}")) == wanted, "{line}");
        }
        assert!(read("NyuOS.Probe", "Angaben") == "anzwei Worte", "{}", read("NyuOS.Probe", "Angaben"));
        assert!(start(r"rundll32 C:\Test\probe.dll,Probe  AB") == 65 + 66);
        crate::winrt::enroll(true);
        return;
    }
    if step == "ab" {
        crate::winrt::enroll(false);
        assert!(start(r"regsvr32 /u /s C:\Test\probe.dll") == 0 && read(r"NyuOS.Probe\CLSID", "") == "Fehler 2");
        return;
    }
    // Für alle anmelden darf sie nur ein Administrator, benutzen jeder.
    assert!(start(r"regsvr32 /s C:\Test\probe.dll") == 5);
    let (mut one, mut object) = ([0; 16], 0);
    CoInitialize(0);
    assert!(CLSIDFromProgID(wide("NyuOS.Probe").as_ptr(), &mut one) == 0);
    assert!(CoCreateInstance(one.as_ptr(), 0, 1, UNKNOWN.as_ptr(), &mut object) == 0 && object != 0);
    assert!(GetModuleHandleW(wide("probe.dll").as_ptr()) != 0);
    free(object);
    CoFreeUnusedLibraries();
    CoUninitialize();
    assert!(GetModuleHandleW(wide("probe.dll").as_ptr()) == 0, "bleibt geladen");
    crate::winrt::library();
    crate::print("WinRT-Bibliothek: OK\n".into());

    // HKEY_CLASSES_ROOT zeigt beide Zweige zusammen, der Benutzer gewinnt.
    let class = &key(&one)[6..];
    set("NyuOS.Probe", "Angaben", "eigene");
    set("NyuOS.Probe", "Dazu", "neu");
    assert!(read("NyuOS.Probe", "Angaben") == "eigene" && read("nyuos.probe", "Dazu") == "neu" && read(r"NyuOS.Probe\CLSID", "") == class);
    let mut opened = 0;
    let (mut keys, mut values) = (0, 0);
    assert!(RegOpenKeyExW(root, wide("NyuOS.Probe").as_ptr(), 0, 3, &mut opened) == 0);
    let none = null_mut();
    assert!(RegQueryInfoKeyW(opened, null_mut(), none, 0, &mut keys, none, none, &mut values, none, none, none, 0) == 0);
    assert!((keys, values) == (1, 2), "{keys} {values}");
    // Den Schlüssel gibt es beim Benutzer, also landet dort auch Neues.
    let text = wide("dort");
    assert!(RegSetValueExW(opened, wide("Drittes").as_ptr(), 0, 1, text.as_ptr().cast(), 10) == 0);
    RegCloseKey(opened);
    let mut size = 0;
    assert!(RegGetValueW(CLASSES, wide(r"Software\Classes\NyuOS.Probe").as_ptr(), wide("Drittes").as_ptr(), 2, none, null_mut(), &mut size) == 0);
    let denied = RegSetKeyValueW(root, wide(r"NyuOS.Probe\CLSID").as_ptr(), null(), 1, text.as_ptr().cast(), 10);
    assert!(denied == 5, "{denied}");
    // Weg ist nur die eigene Schicht, darunter gilt wieder die für alle.
    assert!(RegDeleteTreeW(root, wide("NyuOS.Probe").as_ptr()) == 0);
    assert!(read("NyuOS.Probe", "Angaben") == "anzwei Worte" && read("NyuOS.Probe", "Dazu") == "Fehler 2");
}

pub unsafe fn run() -> String {
    let mut path = vec![0u16; 1024];
    let length = GetModuleFileNameW(0, path.as_mut_ptr(), 1024) as usize;
    let me = String::from_utf16_lossy(&path[..length]);
    joining();
    names();
    cleanup();
    registry(&me);
    cleanup();
    own_classes();
    memory();
    stream();
    passing();
    say!("Übrig: {} {} {}", LIVING.load(SeqCst), LOCKED.load(SeqCst), PRODUCT.count.load(SeqCst));
    core::mem::take(&mut *&raw mut SEEN)
}
