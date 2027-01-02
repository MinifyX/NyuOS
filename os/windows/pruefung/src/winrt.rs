// SPDX-License-Identifier: GPL-2.0-or-later
//! Der Kern der Windows Runtime: Texte, Klassen, Fehler, Werte in Kästchen und Arbeit im Hintergrund.
//! Dieselbe Quelle läuft auch unter Windows. Was sie dort ausgibt, steht in `winrt.txt`, und genau das muss hier herauskommen.
use alloc::{format, string::String, vec::Vec};
use core::{ptr::{null, null_mut}, sync::atomic::{AtomicU32, AtomicU64, Ordering::SeqCst}};

/// Alles, was der Test beobachtet hat. Es schreibt immer nur der Thread, der prüft.
static mut SEEN: String = String::new();
macro_rules! say {
    ($($text:tt)*) => {{
        let line = format!($($text)*);
        let seen = &mut *&raw mut SEEN;
        seen.push_str(&line);
        seen.push('\n');
    }};
}
#[repr(C)]
#[derive(Clone, Copy, PartialEq)]
struct Guid([u8; 16]);
#[bridge::import]
#[link(name = "api-ms-win-core-winrt-string-l1-1-0", kind = "raw-dylib")]
extern "system" {
    fn WindowsCreateString(text: *const u16, length: u32, result: *mut u64) -> u32;
    fn WindowsCreateStringReference(text: *const u16, length: u32, header: *mut [nt::Full; 3], result: *mut u64) -> u32;
    fn WindowsDeleteString(string: u64) -> u32;
    fn WindowsDuplicateString(string: u64, result: *mut u64) -> u32;
    fn WindowsGetStringRawBuffer(string: u64, length: *mut u32) -> *const u16;
    fn WindowsSubstring(string: u64, start: u32, result: *mut u64) -> u32;
    fn WindowsSubstringWithSpecifiedLength(string: u64, start: u32, length: u32, result: *mut u64) -> u32;
    fn WindowsConcatString(first: u64, second: u64, result: *mut u64) -> u32;
    fn WindowsReplaceString(string: u64, old: u64, new: u64, result: *mut u64) -> u32;
    fn WindowsTrimStringStart(string: u64, signs: u64, result: *mut u64) -> u32;
    fn WindowsTrimStringEnd(string: u64, signs: u64, result: *mut u64) -> u32;
    fn WindowsPreallocateStringBuffer(length: u32, text: *mut *mut u16, buffer: *mut u64) -> u32;
    fn WindowsPromoteStringBuffer(buffer: u64, result: *mut u64) -> u32;
    fn WindowsDeleteStringBuffer(buffer: u64) -> u32;
    fn WindowsCompareStringOrdinal(a: u64, b: u64, result: *mut i32) -> u32;
}
#[bridge::import]
#[link(name = "api-ms-win-core-winrt-l1-1-0", kind = "raw-dylib")]
extern "system" {
    fn RoInitialize(kind: u32) -> u32;
    fn RoUninitialize();
    fn RoActivateInstance(class: u64, result: *mut u64) -> u32;
    fn RoGetActivationFactory(class: u64, interface: *const Guid, result: *mut u64) -> u32;
    fn RoRegisterActivationFactories(classes: *const nt::Word, makers: *const Maker, count: u32, cookie: *mut u64) -> u32;
    fn RoRevokeActivationFactories(cookie: u64);
    fn RoGetApartmentIdentifier(result: *mut nt::Full) -> u32;
}
#[bridge::import]
#[link(name = "api-ms-win-core-winrt-error-l1-1-0", kind = "raw-dylib")]
extern "system" {
    fn RoOriginateError(error: u32, message: u64) -> i32;
    fn RoOriginateErrorW(error: u32, length: u32, message: *const u16) -> i32;
    fn RoTransformError(old: u32, new: u32, message: u64) -> i32;
    fn RoTransformErrorW(old: u32, new: u32, length: u32, message: *const u16) -> i32;
    fn RoCaptureErrorContext(error: u32) -> u32;
    fn GetRestrictedErrorInfo(result: *mut u64) -> u32;
    fn SetRestrictedErrorInfo(info: u64) -> u32;
    fn RoGetErrorReportingFlags(flags: *mut u32) -> u32;
    fn RoSetErrorReportingFlags(flags: u32) -> u32;
}
#[bridge::import]
#[link(name = "api-ms-win-core-winrt-error-l1-1-1", kind = "raw-dylib")]
extern "system" {
    fn RoOriginateLanguageException(error: u32, message: u64, exception: u64) -> i32;
    fn RoClearError();
    fn RoGetMatchingRestrictedErrorInfo(error: u32, result: *mut u64) -> u32;
    fn RoReportUnhandledError(info: u64) -> u32;
    fn IsErrorPropagationEnabled() -> i32;
}
#[bridge::import]
#[link(name = "oleaut32", kind = "raw-dylib")]
extern "system" {
    fn SysFreeString(text: *mut u16);
    fn SysStringLen(text: *const u16) -> u32;
    fn GetErrorInfo(reserved: u32, info: *mut u64) -> u32;
    fn SetErrorInfo(reserved: u32, info: u64) -> u32;
}
#[bridge::import]
#[link(name = "ole32", kind = "raw-dylib")]
extern "system" {
    fn CoTaskMemFree(memory: *mut u16);
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateEventW(security: u64, manual: i32, set: i32, name: *const u16) -> u64;
    fn SetEvent(event: u64) -> i32;
    fn WaitForSingleObject(handle: u64, time: u32) -> u32;
    fn CloseHandle(handle: u64) -> i32;
    fn GetCurrentThreadId() -> u32;
}

const fn guid(a: u32, b: u16, c: u16, d: [u8; 8]) -> Guid {
    let ([a0, a1, a2, a3], [b0, b1], [c0, c1]) = (a.to_le_bytes(), b.to_le_bytes(), c.to_le_bytes());
    Guid([a0, a1, a2, a3, b0, b1, c0, c1, d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]])
}
const fn system(number: u32) -> Guid {
    guid(number, 0, 0, [0xc0, 0, 0, 0, 0, 0, 0, 0x46])
}
const UNKNOWN: Guid = system(0);
const INSPECTABLE: Guid = guid(0xaf86_e2e0, 0xb12d, 0x4c6a, [0x9c, 0x5a, 0xd7, 0xaa, 0x65, 0x10, 0x1e, 0x90]);
const FACTORY: Guid = system(0x35);
const ASYNC_INFO: Guid = system(0x36);
const AGILE: Guid = guid(0x94ea_2b94, 0xe9cc, 0x49e0, [0xc0, 0xff, 0xee, 0x64, 0xca, 0x8f, 0x5b, 0x90]);
const MARSHAL: Guid = system(3);
const VALUE: Guid = guid(0x4bd6_82dd, 0x7554, 0x40e9, [0x9a, 0x9b, 0x82, 0x65, 0x4e, 0xde, 0x7e, 0x62]);
const VALUES: Guid = guid(0x629b_dbc8, 0xd932, 0x4ff4, [0x96, 0xb9, 0x8d, 0x96, 0xc5, 0xc1, 0xe8, 0x58]);
const POOL: Guid = guid(0xb6bf_67dd, 0x84bd, 0x44f8, [0xac, 0x1c, 0x93, 0xeb, 0xcb, 0x9d, 0xba, 0x91]);
const ACTION: Guid = guid(0x5a64_8006, 0x843a, 0x4da9, [0x86, 0x5b, 0x9d, 0x26, 0xe5, 0xdf, 0xad, 0x7b]);
const WORK: Guid = guid(0x1d1a_8b8b, 0xfa66, 0x414f, [0x9c, 0xbd, 0xb6, 0x5f, 0xc9, 0x9d, 0x17, 0xfa]);
const DONE: Guid = guid(0xa4ed_5c81, 0x76c9, 0x40bd, [0x8b, 0xe6, 0xb1, 0xd9, 0x0f, 0xb2, 0x0a, 0xe7]);
const ERROR_INFO: Guid = guid(0x1cf2_b120, 0x547d, 0x101b, [0x8e, 0x65, 8, 0, 0x2b, 0x2b, 0xd1, 0x19]);
const RESTRICTED: Guid = guid(0x82ba_7092, 0x4c88, 0x427d, [0xa7, 0xbc, 0x16, 0xdd, 0x93, 0xfe, 0xb6, 0x7e]);
const LANGUAGE: Guid = guid(0x04a2_dbf3, 0xdf83, 0x116c, [0x09, 0x46, 0x08, 0x12, 0xab, 0xf6, 0xe0, 0x7d]);
const LANGUAGE_2: Guid = guid(0x5746_e5c4, 0x5b97, 0x424c, [0xb6, 0x20, 0x28, 0x22, 0x91, 0x57, 0x34, 0xdd]);

type Maker = unsafe extern "system" fn(nt::Word, *mut nt::Word) -> u32;
macro_rules! call {
    ($object:expr, $number:expr; ($($kind:ty),*); $($value:expr),*) => {{
        let object: u64 = $object;
        bridge::call!((object as usize as *const *const usize).read().add($number).read(); unsafe extern "system" fn(u64, $($kind),*) -> u32; object, $($value),*)
    }};
}
mod json;
mod kept;
mod parcels;
mod pinned;

unsafe fn string(text: &str) -> u64 {
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut result = 7;
    assert!(WindowsCreateString(units.as_ptr(), units.len() as u32, &mut result) == 0);
    result
}
unsafe fn read(string: u64) -> String {
    let mut length = 7;
    let text = WindowsGetStringRawBuffer(string, &mut length);
    String::from_utf16_lossy(core::slice::from_raw_parts(text, length as usize))
}
/// Lesen und freigeben
unsafe fn take(string: u64) -> String {
    let text = read(string);
    WindowsDeleteString(string);
    text
}
unsafe fn bstr(text: *mut u16) -> String {
    if text.is_null() {
        return "keiner".into();
    }
    let found = format!("{:?}", String::from_utf16_lossy(core::slice::from_raw_parts(text, SysStringLen(text) as usize)));
    SysFreeString(text);
    found
}
unsafe fn query(object: u64, kind: &Guid) -> (u32, u64) {
    let mut result = 7;
    let status = call!(object, 0; (*const Guid, *mut u64); kind, &mut result);
    (status, result)
}
unsafe fn knows(object: u64, kind: &Guid) -> u32 {
    let (status, other) = query(object, kind);
    if other != 0 {
        release(other);
    }
    status
}
unsafe fn release(object: u64) -> u32 {
    bridge::call!((object as usize as *const *const usize).read().add(2).read(); unsafe extern "system" fn(u64) -> u32; object)
}
/// Was jedes Objekt der Windows Runtime über sich sagt
unsafe fn about(object: u64) -> String {
    let (mut count, mut kinds, mut name, mut trust) = (7, 0, 7, 7);
    let one = call!(object, 3; (*mut u32, *mut u64); &mut count, &mut kinds);
    let list = kinds as usize as *mut Guid;
    let all: Vec<String> = (0..count as usize).map(|at| format!("{:08x}", u32::from_le_bytes(list.add(at).read().0[..4].try_into().unwrap_or_default()))).collect();
    CoTaskMemFree(list.cast());
    let two = call!(object, 4; (*mut u64); &mut name);
    let name = if two == 0 { take(name) } else { String::new() };
    let three = call!(object, 5; (*mut u32); &mut trust);
    format!("{one:x} {all:?} {two:x} {name:?} {three:x} {trust}")
}

unsafe fn strings() {
    let text = string("Straße und Straße");
    let mut result = 7;
    for start in [0, 7, 17, 18] {
        result = 7;
        let status = WindowsSubstring(text, start, &mut result);
        say!("ab {start}: {status:x} {:?} {}", if status == 0 { take(result) } else { String::new() }, result == 0);
    }
    for (start, length) in [(0, 6), (7, 3), (7, 11), (17, 0), (2, u32::MAX)] {
        result = 7;
        let status = WindowsSubstringWithSpecifiedLength(text, start, length, &mut result);
        say!("Teil {start} {length}: {status:x} {:?} {}", if status == 0 { take(result) } else { String::new() }, result == 0);
    }
    say!("ohne Platz: {:x} {:x}", WindowsSubstring(text, 0, null_mut()), WindowsConcatString(text, text, null_mut()));
    let (a, b, none) = (string("Straße"), string("Weg"), 0);
    for (old, new) in [(a, b), (a, none), (none, b), (b, a)] {
        result = 7;
        let status = WindowsReplaceString(text, old, new, &mut result);
        say!("ersetzt: {status:x} {:?}", if status == 0 { take(result) } else { String::new() });
    }
    for (one, two) in [(a, b), (a, none), (none, b), (none, none)] {
        let status = WindowsConcatString(one, two, &mut result);
        say!("zusammen: {status:x} {:?} {} {}", read(result), result == one, result == two);
        WindowsDeleteString(result);
    }
    let (spaced, signs) = (string("  .a b. "), string(" ."));
    for signs in [signs, none] {
        let status = WindowsTrimStringStart(spaced, signs, &mut result);
        say!("vorn: {status:x} {:?}", if status == 0 { take(result) } else { String::new() });
        let status = WindowsTrimStringEnd(spaced, signs, &mut result);
        say!("hinten: {status:x} {:?}", if status == 0 { take(result) } else { String::new() });
    }
    let (mut place, mut buffer) = (null_mut(), 7);
    let status = WindowsPreallocateStringBuffer(3, &mut place, &mut buffer);
    say!("Platz: {status:x} {} {}", buffer != 0, *place.add(3));
    for (at, unit) in "neu".encode_utf16().enumerate() {
        place.add(at).write(unit);
    }
    say!("fertig: {:x} {:?}", WindowsPromoteStringBuffer(buffer, &mut result), take(result));
    let status = WindowsPreallocateStringBuffer(0, &mut place, &mut buffer);
    say!("leer: {status:x} {} {}", buffer == 0, place.is_null());
    say!("fertig: {:x} {}", WindowsPromoteStringBuffer(buffer, &mut result), result);
    say!("weg: {:x} {:x}", WindowsDeleteStringBuffer(0), { WindowsPreallocateStringBuffer(9, &mut place, &mut buffer); WindowsDeleteStringBuffer(buffer) });
    WindowsPreallocateStringBuffer(2, &mut place, &mut buffer);
    place.add(2).write(65);
    say!("ohne Ende: {:x}", WindowsPromoteStringBuffer(buffer, &mut result));
    place.add(2).write(0);
    WindowsDeleteStringBuffer(buffer);
    say!("zu lang: {:x}", WindowsPreallocateStringBuffer(u32::MAX, &mut place, &mut buffer));
    let (units, mut header) = ("kurz\0".encode_utf16().collect::<Vec<_>>(), [0; 3]);
    let status = WindowsCreateStringReference(units.as_ptr(), 4, &mut header, &mut result);
    let mut copy = 7;
    say!("geliehen: {status:x} {:x} {} {:?}", WindowsDuplicateString(result, &mut copy), copy == result, take(copy));
    for (one, two) in [(a, b), (b, a), (a, a), (a, none), (none, none)] {
        let mut order = 7;
        say!("Reihenfolge: {:x} {order}", WindowsCompareStringOrdinal(one, two, &mut order));
        say!("  {order}");
    }
    [text, a, b, spaced, signs].into_iter().for_each(|string| { WindowsDeleteString(string); });
}

/// Ein Objekt für alles: Fabrik, Ding und Funktion, die gerufen werden will. Es lebt für immer und zählt nur mit.
#[repr(C)]
struct Thing {
    table: &'static Table,
    kind: Guid,
    count: AtomicU32,
}
#[repr(transparent)]
struct Table([*const (); 7]);
unsafe impl Sync for Table {}
static MAKER_TABLE: Table = Table([find as *const (), hold as *const (), leave as *const (), kinds as *const (), name as *const (), trust as *const (), create as *const ()]);
static WORK_TABLE: Table = Table([find as *const (), hold as *const (), leave as *const (), work as *const (), null(), null(), null()]);
static DONE_TABLE: Table = Table([find as *const (), hold as *const (), leave as *const (), done as *const (), null(), null(), null()]);
static MAKER: Thing = Thing { table: &MAKER_TABLE, kind: FACTORY, count: AtomicU32::new(0) };
static WORKER: Thing = Thing { table: &WORK_TABLE, kind: WORK, count: AtomicU32::new(0) };
static FINISH: Thing = Thing { table: &DONE_TABLE, kind: DONE, count: AtomicU32::new(0) };
#[bridge::callback]
unsafe extern "system" fn find(this: *const Thing, kind: *const Guid, result: *mut u64) -> u32 {
    let known = [UNKNOWN, AGILE, (*this).kind].contains(&*kind) || core::ptr::eq(this, &MAKER) && *kind == INSPECTABLE;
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
unsafe extern "system" fn leave(this: *const Thing) -> u32 {
    (*this).count.fetch_sub(1, SeqCst) - 1
}
unsafe extern "system" fn kinds(_this: *const Thing, count: *mut u32, list: *mut nt::Word) -> u32 {
    count.write(0);
    list.write(0);
    0
}
#[bridge::callback]
unsafe extern "system" fn name(_this: u64, result: *mut u64) -> u32 {
    result.write(0);
    0
}
unsafe extern "system" fn trust(_this: *const Thing, result: *mut u32) -> u32 {
    result.write(0);
    0
}
#[bridge::callback]
unsafe extern "system" fn create(this: u64, result: *mut u64) -> u32 {
    hold(this as *const Thing);
    result.write(this);
    0
}
static ASKED: AtomicU32 = AtomicU32::new(0);
unsafe extern "system" fn make(_class: nt::Word, result: *mut nt::Word) -> u32 {
    ASKED.fetch_add(1, SeqCst);
    hold(&MAKER);
    result.write(&raw const MAKER as usize as nt::Word);
    0
}

unsafe fn classes() {
    let mut result = 7;
    let (missing, empty) = (string("Nyu.Gibt.Es.Nicht"), 0);
    for class in [missing, empty] {
        result = 7;
        let status = RoActivateInstance(class, &mut result);
        say!("anlegen: {status:x} {result}");
        result = 7;
        let status = RoGetActivationFactory(class, &FACTORY, &mut result);
        say!("Fabrik: {status:x} {result}");
    }
    RoClearError();
    let names = [string("Nyu.Eigene.Klasse") as nt::Word, string("Nyu.Andere.Klasse") as nt::Word];
    let mut cookie = 7;
    let status = RoRegisterActivationFactories(names.as_ptr(), [make as Maker; 2].as_ptr(), 2, &mut cookie);
    say!("angemeldet: {status:x} {}", cookie != 0);
    say!("  geholt: {:x} {}", RoGetActivationFactory(client::sign(names[0]), &FACTORY, &mut result), ASKED.load(SeqCst));
    if status == 0 {
        RoRevokeActivationFactories(cookie);
    }
    RoClearError();
    names.iter().for_each(|&name| { WindowsDeleteString(client::sign(name)); });
    WindowsDeleteString(missing);
}

unsafe fn show(what: &str) {
    let mut info = 7;
    let status = GetRestrictedErrorInfo(&mut info);
    say!("{what}: {status:x} {}", info != 0);
    if info != 0 {
        details(info);
        release(info);
    }
}
unsafe fn details(info: u64) {
    let (mut text, mut error, mut more, mut sid) = (null_mut(), 7, null_mut(), null_mut());
    let status = call!(info, 3; (*mut *mut u16, *mut u32, *mut *mut u16, *mut *mut u16); &mut text, &mut error, &mut more, &mut sid);
    // Den Text des Systems gibt es in jeder Sprache, hier zählt nur, ob er da ist.
    let system = if text.is_null() { 0 } else { SysStringLen(text) };
    let same = system > 0 && SysStringLen(more) == system && (0..system as usize).all(|at| *text.add(at) == *more.add(at));
    // Beide enden mit einem Zeilenumbruch.
    let ends = system > 1 && *text.add(system as usize - 2) == 13 && *text.add(system as usize - 1) == 10;
    SysFreeString(text);
    let more = bstr(more);
    say!("  {status:x} Text {} {ends} Fehler {error:x} eigener {} Kennung {}", system > 0, if same { "genauso" } else { &more }, bstr(sid));
    let mut place = null_mut();
    say!("  Verweis {:x}", call!(info, 4; (*mut *mut u16); &mut place));
    say!("  {}", place.is_null() || SysStringLen(place) == 0);
    SysFreeString(place);
}
unsafe fn errors() {
    let mut flags = 7;
    say!("Meldungen: {:x}", RoGetErrorReportingFlags(&mut flags));
    say!("  {flags:x} {}", IsErrorPropagationEnabled());
    say!("  stellen: {:x} {:x}", RoSetErrorReportingFlags(5), RoSetErrorReportingFlags(0x100));
    RoGetErrorReportingFlags(&mut flags);
    say!("  danach: {flags:x}");
    let text = string("Das ging schief.");
    // Aufgehoben wird ein Fehler nur mit dem Schalter 4. Der ist von Anfang an gesetzt.
    for flags in [0, 1, 8, 12, 4] {
        RoSetErrorReportingFlags(flags);
        RoClearError();
        say!("Schalter {flags}: {} {}", RoOriginateError(0x8000_4005, text), IsErrorPropagationEnabled());
        show("danach");
    }
    RoClearError();
    show("nichts");
    say!("Fehler: {} {}", RoOriginateError(0x8000_4005, text), RoOriginateError(0, text));
    show("danach");
    show("noch einmal");
    say!("ohne Text: {}", RoOriginateError(0x8007_0005, 0));
    show("danach");
    let long: Vec<u16> = "ab\0cd\0".encode_utf16().chain(core::iter::repeat_n(120, 600)).chain([0]).collect();
    for length in [0, 1, 2, 4] {
        say!("Länge {length}: {}", RoOriginateErrorW(0x8000_4005, length, long.as_ptr()));
        show("danach");
    }
    let mut info = 7;
    RoOriginateErrorW(0x8000_4005, 0, long.as_ptr().add(6));
    GetRestrictedErrorInfo(&mut info);
    let (mut text_1, mut error, mut more, mut sid) = (null_mut(), 7, null_mut(), null_mut());
    call!(info, 3; (*mut *mut u16, *mut u32, *mut *mut u16, *mut *mut u16); &mut text_1, &mut error, &mut more, &mut sid);
    say!("sehr lang: {}", SysStringLen(more));
    [text_1, more, sid].into_iter().for_each(|text| SysFreeString(text));
    for (name, kind) in [("IUnknown", UNKNOWN), ("IRestrictedErrorInfo", RESTRICTED), ("IErrorInfo", ERROR_INFO), ("ILanguageExceptionErrorInfo", LANGUAGE),
        ("ILanguageExceptionErrorInfo2", LANGUAGE_2), ("IAgileObject", AGILE), ("IMarshal", MARSHAL), ("IInspectable", INSPECTABLE)] {
        say!("  {name}: {:x}", knows(info, &kind));
    }
    // Setzen heißt auch wieder holen können, und die alte Art von Fehlern liegt am selben Platz.
    say!("gesetzt: {:x}", SetRestrictedErrorInfo(info));
    let mut other = 7;
    say!("alt geholt: {:x} {}", GetErrorInfo(0, &mut other), other != 0);
    if other != 0 {
        say!("  dasselbe: {:x}", knows(other, &RESTRICTED));
        release(other);
    }
    show("danach");
    let (status, old) = query(info, &ERROR_INFO);
    if status == 0 {
        say!("alt gesetzt: {:x}", SetErrorInfo(0, old));
        release(old);
        show("neu geholt");
    }
    for (one, two) in [(0x8000_4005, 0x8007_0005), (0x8000_4005, 0x8000_4005), (0, 0x8000_4005), (0x8000_4005, 0), (0x8000_4001, 0x8000_ffff)] {
        RoClearError();
        RoOriginateError(0x8000_4005, text);
        say!("umgewandelt {one:x} {two:x}: {}", RoTransformError(one, two, 0));
        show("danach");
    }
    RoClearError();
    say!("ohne Fehler davor: {}", RoTransformErrorW(0x8000_4005, 0x8007_0005, 2, long.as_ptr()));
    show("danach");
    RoClearError();
    RoOriginateError(0x8000_4005, text);
    for error in [0x8007_0005, 0x8000_4005] {
        let mut found = 7;
        let status = RoGetMatchingRestrictedErrorInfo(error, &mut found);
        say!("passend zu {error:x}: {status:x} {}", found != 0);
        if found != 0 {
            details(found);
            release(found);
        }
    }
    show("danach");
    say!("Ort merken: {:x} {:x}", RoCaptureErrorContext(0x8000_4005), RoCaptureErrorContext(0));
    show("danach");
    RoClearError();
    say!("melden: {:x} {:x}", RoReportUnhandledError(info), SetRestrictedErrorInfo(0));
    release(info);
    // Mit der Ausnahme einer Programmiersprache
    let before = MAKER.count.load(SeqCst);
    say!("Ausnahme: {}", RoOriginateLanguageException(0x8000_4005, text, &raw const MAKER as u64));
    let mut info = 7;
    say!("  geholt: {:x}", GetRestrictedErrorInfo(&mut info));
    let (status, language) = query(info, &LANGUAGE);
    say!("  Sprache: {status:x}");
    if status == 0 {
        let mut found = 7;
        say!("  dieselbe: {:x} {}", call!(language, 3; (*mut u64); &mut found), found == &raw const MAKER as u64);
        release(found);
        release(language);
    }
    say!("  übrig: {}", release(info));
    say!("  freigegeben: {}", MAKER.count.load(SeqCst) == before);
    WindowsDeleteString(text);
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Two([f32; 2]);
#[repr(C)]
#[derive(Clone, Copy)]
struct Four([f32; 4]);
/// Fragt ein Kästchen nach jeder einzelnen Art.
unsafe fn open(what: &str, value: u64) {
    if value == 0 {
        say!("{what}: nichts");
        return;
    }
    let (status, own) = query(value, &VALUE);
    if own == 0 {
        say!("{what}: kein Kästchen {status:x}, dasselbe Ding {}", value == &raw const MAKER as u64);
        return;
    }
    let (mut kind, mut number) = (7, 7u8);
    call!(own, 6; (*mut u32); &mut kind);
    call!(own, 7; (*mut u8); &mut number);
    say!("{what}: Art {kind} Zahl {number}");
    let mut line = String::new();
    for method in 8..=25 {
        let mut place = [0u8; 16];
        let status = call!(own, method; (*mut u8); place.as_mut_ptr());
        let used = match method { 8 | 18 => 1, 9 | 10 | 17 => 2, 11 | 12 | 15 => 4, 20 | 25 => 16, _ => 8 };
        if method == 19 {
            let mut text = 0;
            let status = call!(own, 19; (*mut u64); &mut text);
            line += &if status == 0 { format!(" Text {:?}", take(text)) } else { format!(" {status:x}") };
        } else {
            line += &if status == 0 { format!(" {:?}", &place[..used]) } else { format!(" {status:x}") };
        }
    }
    say!(" {line}");
    let mut line = String::new();
    for method in 26..=44 {
        let (mut count, mut list) = (7, 0);
        let status = call!(own, method; (*mut u32, *mut u64); &mut count, &mut list);
        line += &if status == 0 { format!(" {method}: {count} {}", list != 0) } else { format!(" {status:x}") };
        if status == 0 && !matches!(method, 37 | 38) {
            CoTaskMemFree(list as usize as *mut u16);
        }
    }
    say!(" {line}");
    release(own);
}
unsafe fn values() {
    let (class, mut maker) = (string("Windows.Foundation.PropertyValue"), 7);
    say!("Werte: {:x}", RoGetActivationFactory(class, &VALUES, &mut maker));
    say!("  {}", about(maker));
    say!("  Fabrik: {:x} frei: {:x}", knows(maker, &FACTORY), knows(maker, &AGILE));
    let mut value = 7;
    say!("  anlegen: {:x} {}", RoActivateInstance(class, &mut value), value);
    RoClearError();
    let mut made;
    let show_one = |what: &str, status: u32, made: u64| {
        say!("{what}: {status:x}");
        open(what, made);
        if made != 0 {
            release(made);
        }
    };
    macro_rules! one {
        ($name:expr, $number:expr, $kind:ty, $value:expr) => {{
            made = 7;
            let status = call!(maker, $number; ($kind, *mut u64); $value, &mut made);
            show_one($name, status, made);
        }};
    }
    made = 7;
    let status = call!(maker, 6; (*mut u64); &mut made);
    show_one("leer", status, made);
    one!("u8", 7, u8, 200);
    one!("i16", 8, i16, -2);
    one!("u16", 9, u16, 300);
    one!("i32", 10, i32, -1);
    one!("i32 klein", 10, i32, 65);
    one!("i32 groß", 10, i32, 1 << 24 | 1);
    one!("u32", 11, u32, 3_000_000_000);
    one!("i64", 12, nt::FullSigned, (-5i64).into());
    one!("u64", 13, nt::Full, u64::MAX.into());
    one!("f32", 14, f32, 2.5);
    one!("f32 negativ", 14, f32, -2.5);
    one!("f64", 15, f64, 3.5);
    one!("f64 riesig", 15, f64, 1e300);
    one!("f64 ganz", 15, f64, 200.0);
    one!("f64 krumm", 15, f64, 0.1);
    one!("f32 krumm", 14, f32, 0.1);
    one!("f64 minus null", 15, f64, -0.0);
    one!("f64 unendlich", 15, f64, f64::INFINITY);
    one!("f64 keine Zahl", 15, f64, f64::NAN);
    one!("f32 keine Zahl", 14, f32, f32::NAN);
    one!("f64 2^63", 15, f64, 9_223_372_036_854_775_808.0);
    one!("f64 2^64", 15, f64, 18_446_744_073_709_551_616.0);
    one!("i64 groß", 12, nt::FullSigned, (1i64 << 53 | 1).into());
    one!("Zeichen", 16, u16, 0xe4);
    one!("wahr", 17, u8, 1);
    for text in ["Text", "12", "-3", "true", "", "2.5", "{12345678-1234-1234-1234-123456789abc}", "12345678-1234-1234-1234-123456789ABC",
        "{12345678-1234-1234-1234-123456789abc", "12345678-1234-1234-1234-123456789abcd", "\0"] {
        let text_1 = string(text);
        one!(&format!("Text {text:?}"), 18, u64, text_1);
        WindowsDeleteString(text_1);
    }
    one!("Ding", 19, u64, &raw const MAKER as u64);
    one!("Kennung", 20, Guid, VALUE);
    one!("Zeitpunkt", 21, nt::FullSigned, 77.into());
    one!("Dauer", 22, nt::FullSigned, 78.into());
    one!("Punkt", 23, Two, Two([1.0, 2.0]));
    one!("Größe", 24, Two, Two([3.0, 4.0]));
    one!("Rechteck", 25, Four, Four([1.0, 2.0, 3.0, 4.0]));
    macro_rules! many {
        ($name:expr, $number:expr, $kind:ty, $values:expr) => {{
            let list = $values;
            made = 7;
            let status = call!(maker, $number; (u32, *const $kind, *mut u64); list.len() as u32, list.as_ptr(), &mut made);
            show_one($name, status, made);
        }};
    }
    many!("viele u8", 26, u8, [1u8, 2, 3]);
    many!("keine u8", 26, u8, [0u8; 0]);
    many!("viele i32", 29, i32, [1i32, -2]);
    many!("viele f64", 34, f64, [1.0f64]);
    let two = [string("eins") as nt::Word, 0];
    many!("viele Texte", 37, nt::Word, two);
    WindowsDeleteString(client::sign(two[0]));
    let two = [string("12345678-1234-1234-1234-123456789abc") as nt::Word];
    many!("viele Kennungen als Text", 37, nt::Word, two);
    WindowsDeleteString(client::sign(two[0]));
    many!("viele Kennungen", 39, Guid, [VALUE]);
    many!("viele f64 krumm", 34, f64, [1.0f64, 0.5]);
    many!("viele Zeitpunkte", 40, i64, [1i64, 2]);
    made = 7;
    let status = call!(maker, 29; (u32, *const i32, *mut u64); 2, null(), &mut made);
    say!("Liste ohne Werte: {status:x} {made}");
    RoClearError();
    // Kästchen kennen sich auch als Objekt.
    made = 7;
    call!(maker, 10; (i32, *mut u64); 5, &mut made);
    say!("Kästchen: {}", about(made));
    say!("  frei: {:x} IMarshal: {:x}", knows(made, &AGILE), knows(made, &MARSHAL));
    // Ein schwacher Verweis hält das Kästchen nicht fest.
    let (status, source) = query(made, &system(0x38));
    say!("  schwach: {status:x}");
    if source != 0 {
        let (mut weak, mut again) = (7, 7);
        say!("  Verweis: {:x}", call!(source, 3; (*mut u64); &mut weak));
        say!("  lebt: {:x} {}", call!(weak, 3; (*const Guid, *mut u64); &VALUE, &mut again), again != 0);
        release(again);
        say!("  falsche Art: {:x} {again}", call!(weak, 3; (*const Guid, *mut u64); &FACTORY, &mut again));
        release(source);
        say!("  übrig: {}", release(made));
        again = 7;
        say!("  danach: {:x} {again}", call!(weak, 3; (*const Guid, *mut u64); &VALUE, &mut again));
        say!("  übrig: {}", release(weak));
    }
    // Werte in einer Liste gehören dem, der sie holt.
    let numbers = [5i32, 6, 7];
    call!(maker, 29; (u32, *const i32, *mut u64); 3, numbers.as_ptr(), &mut made);
    let (_, own) = query(made, &VALUE);
    let (mut count, mut list) = (0, 0);
    call!(own, 29; (*mut u32, *mut u64); &mut count, &mut list);
    say!("Liste: {:?}", core::slice::from_raw_parts(list as usize as *const i32, count as usize));
    CoTaskMemFree(list as usize as *mut u16);
    release(own);
    release(made);
    release(maker);
    WindowsDeleteString(class);
}

static THREAD: AtomicU32 = AtomicU32::new(0);
static INSIDE: AtomicU32 = AtomicU32::new(0);
static ANSWER: AtomicU32 = AtomicU32::new(0);
static FINISHED: AtomicU32 = AtomicU32::new(0);
static GO: AtomicU64 = AtomicU64::new(0);
static END: AtomicU64 = AtomicU64::new(0);
#[bridge::callback]
unsafe extern "system" fn work(_this: u64, action: u64) -> u32 {
    THREAD.store(GetCurrentThreadId(), SeqCst);
    WaitForSingleObject(GO.load(SeqCst), 10_000);
    let (_, info) = query(action, &ASYNC_INFO);
    let mut state = 7;
    call!(info, 7; (*mut u32); &mut state);
    release(info);
    INSIDE.store(state, SeqCst);
    ANSWER.load(SeqCst)
}
#[bridge::callback]
unsafe extern "system" fn done(_this: u64, action: u64, state: u32) -> u32 {
    let (_, info) = query(action, &ASYNC_INFO);
    let mut inside = 7;
    call!(info, 7; (*mut u32); &mut inside);
    release(info);
    FINISHED.store(state * 10 + inside, SeqCst);
    SetEvent(END.load(SeqCst));
    0
}
unsafe fn later() {
    let (class, mut pool) = (string("Windows.System.Threading.ThreadPool"), 7);
    say!("Hintergrund: {:x}", RoGetActivationFactory(class, &POOL, &mut pool));
    let mut made = 7;
    say!("  anlegen: {:x} {made}", RoActivateInstance(class, &mut made));
    RoClearError();
    WindowsDeleteString(class);
    say!("  {}", about(pool));
    GO.store(CreateEventW(0, 0, 0, null()), SeqCst);
    END.store(CreateEventW(0, 0, 0, null()), SeqCst);
    let mut action = 7;
    say!("ohne Arbeit: {:x} {action}", call!(pool, 6; (u64, *mut u64); 0, &mut action));
    say!("seltsamer Vorrang: {:x}", call!(pool, 7; (u64, i32, *mut u64); &raw const WORKER as u64, 5, &mut action));
    RoClearError();
    // Einmal gut, einmal mit Fehler, einmal abgebrochen
    for (what, answer, cancel) in [("gut", 0, false), ("Fehler", 0x8007_0005u32, false), ("abgebrochen", 0, true)] {
        ANSWER.store(answer, SeqCst);
        let status = call!(pool, 6; (u64, *mut u64); &raw const WORKER as u64, &mut action);
        say!("{what}: {status:x}");
        if what == "gut" {
            say!("  {}", about(action));
            for (name, kind) in [("IAsyncAction", ACTION), ("IAsyncInfo", ASYNC_INFO), ("IAgileObject", AGILE), ("IMarshal", MARSHAL)] {
                say!("  {name}: {:x}", knows(action, &kind));
            }
        }
        let (_, info) = query(action, &ASYNC_INFO);
        let (mut state, mut error, mut id) = (7, 7, 0);
        call!(info, 6; (*mut u32); &mut id);
        call!(info, 7; (*mut u32); &mut state);
        call!(info, 8; (*mut u32); &mut error);
        say!("  läuft: {state} {error:x} Nummer {}", id != 0);
        say!("  zu früh: {:x} schließen {:x}", bridge::call!((action as usize as *const *const usize).read().add(8).read(); unsafe extern "system" fn(u64) -> u32; action),
            bridge::call!((info as usize as *const *const usize).read().add(10).read(); unsafe extern "system" fn(u64) -> u32; info));
        RoClearError();
        let mut handler = 7;
        say!("  niemand wartet: {:x} {handler}", call!(action, 7; (*mut u64); &mut handler));
        say!("  gesetzt: {:x}", call!(action, 6; (u64); &raw const FINISH as u64));
        say!("  zweimal: {:x}", call!(action, 6; (u64); &raw const FINISH as u64));
        RoClearError();
        call!(action, 7; (*mut u64); &mut handler);
        say!("  derselbe: {}", handler == &raw const FINISH as u64);
        if handler > 7 {
            release(handler);
        }
        // Erst wenn die Arbeit begonnen hat, ist klar, was ein Abbruch bewirkt.
        while THREAD.load(SeqCst) == 0 {
            crate::api::Sleep(1);
        }
        if cancel {
            say!("  abbrechen: {:x}", bridge::call!((info as usize as *const *const usize).read().add(9).read(); unsafe extern "system" fn(u64) -> u32; info));
            call!(info, 7; (*mut u32); &mut state);
            say!("  gleich danach: {state}");
        }
        SetEvent(GO.load(SeqCst));
        say!("  gerufen: {:x}", WaitForSingleObject(END.load(SeqCst), 10_000));
        call!(info, 7; (*mut u32); &mut state);
        call!(info, 8; (*mut u32); &mut error);
        say!("  am Ende: {state} {error:x} darin {} gemeldet {} anderer Thread {}", INSIDE.load(SeqCst), FINISHED.load(SeqCst), THREAD.swap(0, SeqCst) != GetCurrentThreadId());
        say!("  Ergebnis: {:x}", bridge::call!((action as usize as *const *const usize).read().add(8).read(); unsafe extern "system" fn(u64) -> u32; action));
        RoClearError();
        for _ in 0..2 {
            say!("  schließen: {:x}", bridge::call!((info as usize as *const *const usize).read().add(10).read(); unsafe extern "system" fn(u64) -> u32; info));
        }
        say!("  danach: {:x} {state}", call!(info, 7; (*mut u32); &mut state));
        RoClearError();
        release(info);
        release(action);
    }
    // Wer erst danach fragt, wird sofort gerufen.
    ANSWER.store(0, SeqCst);
    call!(pool, 8; (u64, i32, u32, *mut u64); &raw const WORKER as u64, 1, 1, &mut action);
    SetEvent(GO.load(SeqCst));
    let (_, info) = query(action, &ASYNC_INFO);
    let mut state = 0;
    while state == 0 {
        crate::api::Sleep(1);
        call!(info, 7; (*mut u32); &mut state);
    }
    say!("zu spät gesetzt: {:x} {:x}", call!(action, 6; (u64); &raw const FINISH as u64), WaitForSingleObject(END.load(SeqCst), 10_000));
    release(info);
    release(action);
    release(pool);
    [GO.load(SeqCst), END.load(SeqCst)].into_iter().for_each(|event| { CloseHandle(event); });
    // Der andere Thread ist vielleicht noch dabei loszulassen.
    for _ in 0..1000 {
        if WORKER.count.load(SeqCst) + FINISH.count.load(SeqCst) == 0 {
            break;
        }
        crate::api::Sleep(1);
    }
    say!("losgelassen: {} {}", WORKER.count.load(SeqCst), FINISH.count.load(SeqCst));
}

#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn RegSetKeyValueW(key: u64, path: *const u16, name: *const u16, kind: u32, data: *const u8, size: u32) -> u32;
    fn RegDeleteTreeW(key: u64, path: *const u16) -> u32;
}
#[bridge::import]
#[link(name = "api-ms-win-core-com-l1-1-1", kind = "raw-dylib")]
extern "system" {
    fn RoGetAgileReference(options: u32, interface: *const Guid, object: u64, result: *mut u64) -> u32;
}
const MACHINE: u64 = 0xffff_ffff_8000_0002;
const PLACE: &str = r"Software\Microsoft\WindowsRuntime\ActivatableClassId";
/// Name, Bibliothek, Art und in welchen Threads sie laufen darf
const LISTED: [(&str, &str, u32, u32); 6] = [("NyuOS.Probe.Klasse", r"C:\Test\probe.dll", 0, 0), ("NyuOS.Probe.Allein", r"C:\Test\probe.dll", 0, 1),
    ("NyuOS.Probe.Fremd", r"C:\Test\probe.dll", 0, 2), ("NyuOS.Probe.Weg", r"C:\Test\gibtesnicht.dll", 0, 0), ("NyuOS.Probe.Ohne", "kernel32.dll", 0, 0),
    ("NyuOS.Probe.Eigene", "", 1, 0)];
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
unsafe fn write(class: &str, name: &str, kind: u32, data: &[u8]) -> u32 {
    RegSetKeyValueW(MACHINE, wide(&format!(r"{PLACE}\{class}")).as_ptr(), wide(name).as_ptr(), kind, data.as_ptr(), data.len() as u32)
}
/// Meldet Klassen für alle an oder ab, das braucht Administratorrechte.
pub unsafe fn enroll(on: bool) {
    for (class, file, how, threads) in LISTED {
        if on {
            let file: Vec<u8> = wide(file).into_iter().flat_map(u16::to_le_bytes).collect();
            assert!(write(class, "DllPath", 1, &file) | write(class, "ActivationType", 4, &how.to_le_bytes()) | write(class, "Threading", 4, &threads.to_le_bytes()) == 0);
        } else {
            assert!(RegDeleteTreeW(MACHINE, wide(&format!(r"{PLACE}\{class}")).as_ptr()) == 0);
        }
    }
}
/// Klassen in einer richtigen Bibliothek. Läuft nur in NyuOS, weil unter Windows niemand sie dort anmeldet.
pub unsafe fn library() {
    assert!(write("NyuOS.Probe.Klasse", "DllPath", 1, &[0; 2]) == 5, "Das darf nur ein Administrator");
    for (kind, wanted) in [(1, [0, 0x8000_4002, 0x8004_0154]), (0, [0, 0x8004_0154, 0x8000_4002])] {
        assert!(RoInitialize(kind) == 0);
        // Die Bibliothek kennt nur den ersten Namen, bei den nächsten beiden zählt, ob sie überhaupt gefragt wird.
        for (class, wanted) in LISTED.iter().map(|entry| entry.0).zip(wanted.into_iter().chain([0x8007_007e, 0x8004_01f9, 0x8004_0154])) {
            let (name, mut object) = (string(class), 7);
            let status = RoActivateInstance(name, &mut object);
            assert!(status == wanted && (object != 0) == (status == 0), "{class} {kind}: {status:x}");
            if object != 0 {
                assert!(knows(object, &FACTORY) == 0 && knows(object, &VALUE) == 0x8000_4002);
                release(object);
            }
            WindowsDeleteString(name);
        }
        RoUninitialize();
    }
    assert!(RoInitialize(1) == 0);
    // Steht der Name in der Registry, darf das Programm die Fabrik selbst liefern.
    let (names, mut cookie, mut factory) = ([string("NyuOS.Probe.Eigene") as nt::Word], 0, 0);
    let before = MAKER.count.load(SeqCst);
    assert!(RoRegisterActivationFactories(names.as_ptr(), [make as Maker].as_ptr(), 1, &mut cookie) == 0 && cookie != 0);
    assert!(RoGetActivationFactory(client::sign(names[0]), &FACTORY, &mut factory) == 0 && factory == &raw const MAKER as u64);
    // Ein Verweis für alle Threads hält das Objekt fest, bis er selbst weg ist.
    let (mut reference, mut again) = (0, 0);
    assert!(RoGetAgileReference(0, &UNKNOWN, factory, &mut reference) == 0);
    release(factory);
    assert!(call!(reference, 3; (*const Guid, *mut u64); &FACTORY, &mut again) == 0 && again == factory);
    release(again);
    assert!(release(reference) == 0 && MAKER.count.load(SeqCst) == before);
    RoRevokeActivationFactories(cookie);
    assert!(RoGetActivationFactory(client::sign(names[0]), &FACTORY, &mut factory) == 0x8004_0154 && factory == 0);
    WindowsDeleteString(client::sign(names[0]));
    RoUninitialize();
}

pub unsafe fn run() -> String {
    strings();
    let mut result = 7;
    let class = string("Windows.Foundation.PropertyValue");
    let mut place = nt::Full::default();
    say!("nicht angemeldet: {:x} {:x}", RoGetActivationFactory(class, &VALUES, &mut result), RoGetApartmentIdentifier(&mut place));
    if result > 7 {
        release(result);
    }
    WindowsDeleteString(class);
    RoClearError();
    say!("anmelden: {:x} {:x} {:x}", RoInitialize(1), RoInitialize(1), RoInitialize(0));
    RoUninitialize();
    say!("Kennung: {:x} {}", RoGetApartmentIdentifier(&mut place), u64::from(place) != 0);
    classes();
    errors();
    values();
    later();
    RoUninitialize();
    core::mem::take(&mut *&raw mut SEEN)
}
/// `Windows.Data.Json`, was Windows sagt, steht in `json.txt`.
/// Hier meldet sich vorher niemand bei COM an.
pub unsafe fn kept() -> String {
    kept::run();
    core::mem::take(&mut *&raw mut SEEN)
}
pub unsafe fn json() -> String {
    assert!(RoInitialize(1) == 0);
    json::run();
    RoUninitialize();
    core::mem::take(&mut *&raw mut SEEN)
}
/// `PackageManager`, was Windows sagt, steht in `parcels.txt`.
pub unsafe fn parcels() -> String {
    assert!(RoInitialize(1) == 0);
    parcels::run();
    RoUninitialize();
    core::mem::take(&mut *&raw mut SEEN)
}
/// `TaskbarManager` and what belongs to it, what Windows says is in `pinned.txt`.
pub unsafe fn pinned() -> String {
    assert!(RoInitialize(1) == 0);
    pinned::run();
    RoUninitialize();
    core::mem::take(&mut *&raw mut SEEN)
}
