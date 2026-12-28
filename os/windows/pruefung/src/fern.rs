// SPDX-License-Identifier: GPL-2.0-or-later
//! Eine COM-Klasse in einem eigenen Programm. Dieses hier ist beides: Es meldet sich als Server an, startet sich über COM noch einmal und ruft
//! dann das Objekt im anderen. Es läuft genauso auf echtem Windows, `fern.txt` ist von dort. Die eigenen Schlüssel in der Registry verschwinden am Ende.
use alloc::{format, string::String, vec::Vec};
use core::{ptr::{null, null_mut}, sync::atomic::{AtomicI32, AtomicU32, Ordering::SeqCst}};

#[bridge::import]
#[link(name = "ole32", kind = "raw-dylib")]
extern "system" {
    fn CoInitializeEx(reserved: u64, kind: u32) -> u32;
    fn CoUninitialize();
    fn CoCreateInstance(class: *const u8, outer: u64, context: u32, interface: *const u8, result: *mut u64) -> u32;
    fn CoGetClassObject(class: *const Guid, context: u32, server: u64, interface: *const Guid, result: *mut u64) -> u32;
    fn CoRegisterClassObject(class: *const Guid, object: u64, context: u32, flags: u32, cookie: *mut u32) -> u32;
    fn CoRevokeClassObject(cookie: u32) -> u32;
    fn CoResumeClassObjects() -> u32;
    fn CoAddRefServerProcess() -> u32;
    fn CoReleaseServerProcess() -> u32;
    fn CoImpersonateClient() -> u32;
    fn CoRevertToSelf() -> u32;
    fn CoGetCallContext(kind: *const Guid, result: *mut u64) -> u32;
}
#[bridge::import]
#[link(name = "oleaut32", kind = "raw-dylib")]
extern "system" {
    fn SysAllocString(text: *const u16) -> *mut u16;
    fn SysFreeString(text: *mut u16);
    fn SysStringLen(text: *const u16) -> u32;
    fn SafeArrayCreateVector(kind: u16, first: i32, count: u32) -> *mut u8;
    fn SafeArrayAccessData(array: *mut u8, data: *mut *mut u8) -> u32;
    fn SafeArrayUnaccessData(array: *mut u8) -> u32;
    fn SafeArrayDestroy(array: *mut u8) -> u32;
    fn SafeArrayGetUBound(array: *mut u8, dimension: u32, last: *mut i32) -> u32;
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn RegCreateKeyExW(key: u64, below: *const u16, reserved: u32, class: u64, options: u32, access: u32, security: u64, result: *mut u64, action: *mut u32) -> u32;
    fn RegSetValueExW(key: u64, name: *const u16, reserved: u32, kind: u32, data: *const u8, size: u32) -> u32;
    fn RegDeleteTreeW(key: u64, name: *const u16) -> u32;
    fn RegCloseKey(key: u64) -> u32;
    fn OpenThreadToken(thread: u64, access: u32, own: i32, token: *mut u64) -> i32;
    fn GetTokenInformation(token: u64, class: u32, data: *mut u8, size: u32, needed: *mut u32) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetCommandLineW() -> *const u16;
    fn GetModuleFileNameW(module: u64, name: *mut u16, size: u32) -> u32;
    fn GetTempPathW(size: u32, buffer: *mut u16) -> u32;
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: u64, disposition: u32, flags: u32, template: u64) -> u64;
    fn WriteFile(file: u64, buffer: *const u8, length: u32, count: *mut u32, overlapped: u64) -> i32;
    fn DeleteFileW(name: *const u16) -> i32;
    fn CloseHandle(handle: u64) -> i32;
    fn WinExec(line: *const u8, show: u32) -> u32;
    fn GetLastError() -> u32;
    fn CreateEventW(security: u64, manual: i32, set: i32, name: *const u16) -> u64;
    fn SetEvent(event: u64) -> i32;
    fn WaitForSingleObject(handle: u64, milliseconds: u32) -> u32;
    fn OpenProcess(access: u32, inherit: i32, id: u32) -> u64;
    fn CreateThread(security: u64, stack: u64, entry: unsafe extern "system" fn(nt::Word) -> u32, argument: u64, flags: u32, id: *mut u32) -> u64;
    fn GetCurrentThreadId() -> u32;
    fn GetCurrentProcessId() -> u32;
    fn Sleep(milliseconds: u32);
    fn ExitProcess(code: u32) -> !;
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn GetMessageA(message: *mut u8, window: u64, from: u32, to: u32) -> i32;
    fn DispatchMessageA(message: *const u8) -> i64;
    fn PostThreadMessageW(thread: u32, message: u32, first: u64, second: i64) -> i32;
}

type Guid = [u8; 16];
const fn own(last: u8) -> Guid {
    [0x10, 0x7a, 0x1f, 0x5d, 0x1e, 0x3c, 0x52, 0x4b, 0x9a, 0x01, 0x2f, 0x64, 0xc6, 0xa0, 0xb0, last]
}
const BASE: Guid = own(2);
const NEIGHBOUR: Guid = own(3);
const DOUBLE: Guid = own(4);
const THING: Guid = own(5);
/// Dieselbe Klasse, aber der Server gehört ganz einem Thread.
const SINGLE: Guid = own(7);
const NOWHERE: Guid = own(8);
const STRANGE: Guid = own(9);
const UNKNOWN: Guid = [0, 0, 0, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46];
const DISPATCH: Guid = [0, 4, 2, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46];
/// `IServerSecurity`
const SECURITY: Guid = [0x3e, 1, 0, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46];
const FACTORY: Guid = [1, 0, 0, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46];
const LOCAL: u32 = 4;
const NO_INTERFACE: u32 = 0x8000_4002;

#[repr(C)]
#[derive(Clone, Copy)]
struct Variant {
    kind: u16,
    gap: [u16; 3],
    value: [usize; 2],
}
fn variant(kind: u16, value: usize) -> Variant {
    Variant { kind, gap: [0; 3], value: [value, 0] }
}
unsafe fn b(text: &str) -> *mut u16 {
    SysAllocString(crate::wide(text).as_ptr())
}
unsafe fn t(text: *const u16) -> String {
    if text.is_null() { "leer".into() } else { String::from_utf16_lossy(core::slice::from_raw_parts(text, SysStringLen(text) as usize)) }
}
unsafe fn show(value: &Variant) -> String {
    match value.kind {
        8 => format!("8:{}", t(value.value[0] as *const u16)),
        3 | 10 => format!("{}:{:x}", value.kind, value.value[0] as u32),
        kind => format!("{kind}"),
    }
}
unsafe fn method<T: Copy>(object: u64, number: usize) -> T {
    core::mem::transmute_copy(&(object as *const *const usize).read().add(number).read())
}
unsafe fn done(object: u64) -> u32 {
    if object == 0 { 0 } else { method::<unsafe extern "system" fn(usize) -> u32>(object, 2)(object as usize) }
}
unsafe fn query(object: u64, kind: &Guid) -> (u32, u64) {
    let mut result = 0usize;
    let error = method::<unsafe extern "system" fn(usize, *const Guid, *mut usize) -> u32>(object, 0)(object as usize, kind, &mut result);
    (error, result as u64)
}
unsafe fn same(a: u64, b: u64) -> bool {
    let (a, b) = (query(a, &UNKNOWN).1, query(b, &UNKNOWN).1);
    done(a);
    done(b);
    a == b
}

// Das Objekt. Der Server hat eins, und der Aufrufer nimmt dasselbe für Rückrufe.
#[repr(C)]
struct Thing {
    main: *const usize,
    double: *const usize,
    count: AtomicU32,
    value: AtomicI32,
    /// Darf es nur in diesem laufen? 0: in jedem
    thread: u32,
    /// Gehört es dem Server? Dann hält es ihn am Leben.
    served: bool,
}
static ALIVE: AtomicI32 = AtomicI32::new(0);
struct Log(core::cell::UnsafeCell<String>);
unsafe impl Sync for Log {}
/// Was zuletzt ankam. Es redet immer nur einer.
static LOG: Log = Log(core::cell::UnsafeCell::new(String::new()));
unsafe fn log(text: String) {
    *LOG.0.get() = text;
}

struct Table<const N: usize>([*const (); N]);
unsafe impl<const N: usize> Sync for Table<N> {}
static MAIN: Table<12> = Table([thing_query as *const (), thing_hold as *const (), thing_release as *const (), one as *const (), text as *const (), numbers as *const (),
    colours as *const (), object as *const (), anything as *const (), general as *const (), wider as *const (), without as *const ()]);
static DOUBLED: Table<11> = Table([double_query as *const (), double_hold as *const (), double_release as *const (), nothing::<2> as *const (), nothing::<4> as *const (),
    nothing::<6> as *const (), nothing::<9> as *const (), get as *const (), put as *const (), with as *const (), more as *const ()]);
unsafe extern "system" fn nothing<const N: usize>(_: nt::Values<N>) -> u32 {
    0x8000_4001
}
unsafe fn thing(served: bool, single: bool) -> u64 {
    ALIVE.fetch_add(1, SeqCst);
    if served {
        CoAddRefServerProcess();
    }
    let new = Thing { main: MAIN.0.as_ptr().cast(), double: DOUBLED.0.as_ptr().cast(), count: AtomicU32::new(1), value: AtomicI32::new(GetCurrentProcessId() as i32),
        thread: if single { GetCurrentThreadId() } else { 0 }, served };
    alloc::boxed::Box::into_raw(alloc::boxed::Box::new(new)) as u64
}
unsafe extern "system" fn thing_query(this: *mut Thing, kind: *const Guid, result: *mut usize) -> u32 {
    let found = match *kind {
        UNKNOWN | BASE | NEIGHBOUR => this as usize,
        DOUBLE | DISPATCH => &raw const (*this).double as usize,
        _ => 0,
    };
    result.write(found);
    if found == 0 {
        return NO_INTERFACE;
    }
    thing_hold(this);
    0
}
unsafe extern "system" fn thing_hold(this: *mut Thing) -> u32 {
    (*this).count.fetch_add(1, SeqCst) + 1
}
unsafe extern "system" fn thing_release(this: *mut Thing) -> u32 {
    let left = (*this).count.fetch_sub(1, SeqCst) - 1;
    if left == 0 {
        let served = (*this).served;
        drop(alloc::boxed::Box::from_raw(this));
        ALIVE.fetch_sub(1, SeqCst);
        if served && CoReleaseServerProcess() == 0 {
            finish();
        }
    }
    left
}
unsafe fn whole(this: *mut usize) -> *mut Thing {
    this.sub(1).cast()
}
unsafe extern "system" fn double_query(this: *mut usize, kind: *const Guid, result: *mut usize) -> u32 {
    thing_query(whole(this), kind, result)
}
unsafe extern "system" fn double_hold(this: *mut usize) -> u32 {
    thing_hold(whole(this))
}
unsafe extern "system" fn double_release(this: *mut usize) -> u32 {
    thing_release(whole(this))
}
unsafe extern "system" fn one(this: *mut Thing, number: i32, twice: *mut i32) -> u32 {
    if number == 99 {
        ExitProcess(3);
    }
    twice.write(number.wrapping_mul(2));
    match number {
        -1 => 0x8004_0201,
        -2 => 5,
        // Läuft das im richtigen Thread?
        -3 => {
            twice.write((GetCurrentThreadId() == (*this).thread).into());
            0
        }
        // Wer ruft hier? Der Thread zeigt sich als er, aber nur bis zum Ende des Aufrufs.
        -4 | -6 | -7 => {
            let error = CoImpersonateClient();
            twice.write(acting());
            match number {
                -4 => _ = CoRevertToSelf(),
                -6 => twice.write(if CoRevertToSelf() == 0 { acting() } else { -1 }),
                _ => return CoImpersonateClient(),
            }
            error
        }
        -5 => CoRevertToSelf(),
        -8 => {
            twice.write(acting());
            0
        }
        -9 => {
            twice.write(WORDS.load(SeqCst) as i32);
            0
        }
        -10 => {
            log(security());
            0
        }
        _ => 0,
    }
}
/// Dasselbe über `IServerSecurity`, das ein Objekt während eines Aufrufs bekommt
unsafe fn security() -> String {
    let mut found = 0;
    let error = CoGetCallContext(&SECURITY, &mut found);
    if error != 0 {
        return format!("{error:x}");
    }
    let mut other = 0;
    let (unknown, no) = (CoGetCallContext(&UNKNOWN, &mut other), CoGetCallContext(&NEIGHBOUR, &mut 0));
    let one_object = other == found;
    done(other);
    type Ask = unsafe extern "system" fn(usize, *mut u32, *mut u32, *mut usize, *mut u32, *mut u32, *mut usize, *mut u32) -> u32;
    let ask = method::<Ask>(found, 3);
    let [mut login, mut rights, mut level, mut act, mut able] = [77u32; 5];
    let [mut name, mut who] = [77usize; 2];
    let all = ask(found as usize, &mut login, &mut rights, &mut name, &mut level, null_mut(), &mut who, &mut able);
    let most = ask(found as usize, null_mut(), null_mut(), null_mut(), null_mut(), &mut act, null_mut(), null_mut());
    let none = ask(found as usize, null_mut(), null_mut(), null_mut(), null_mut(), null_mut(), null_mut(), null_mut());
    let [act_as, back, is] = [4, 5, 6].map(|at| method::<unsafe extern "system" fn(usize) -> u32>(found, at));
    let this = found as usize;
    let mut out = format!("da, dasselbe {one_object} {unknown:x} {no:x}, Anmeldung {all:x} {login} {rights} {level} Name {} wer {} kann {able}, Stufe {most:x} {act}, nichts {none:x}, ",
        name > 77, who > 77);
    out += &format!("als {} {:x} {} {} {:x} {} {:x}", is(this), act_as(this), is(this), acting(), back(this), is(this), back(this));
    done(found);
    out
}
/// Bis zu welcher Stufe der Thread gerade jemanden vertritt, sonst 1000 und der Fehler
unsafe fn acting() -> i32 {
    let (mut token, mut level) = (0, 0);
    if OpenThreadToken(u64::MAX - 1, 8, 1, &mut token) == 0 {
        return 1000 + GetLastError() as i32;
    }
    GetTokenInformation(token, 9, (&raw mut level).cast(), 4, &mut 0);
    CloseHandle(token);
    level
}
unsafe extern "system" fn text(_this: *mut Thing, given: *mut u16, both: *mut *mut u16, result: *mut *mut u16) -> u32 {
    let new = b(&format!("{}+{}", t(both.read()), t(given)));
    SysFreeString(both.replace(new));
    result.write(b(&*LOG.0.get()));
    0
}
unsafe extern "system" fn numbers(_this: *mut Thing, a: u8, b: i16, c: u16, d: f32, e: f64, f: i64, g: u64, h: i16) -> u32 {
    log(format!("{a} {b} {c} {:x} {:x} {f} {g} {h}", d.to_bits(), e.to_bits()));
    0
}
unsafe extern "system" fn colours(_this: *mut Thing, colour: i32, number: i32, result: *mut i32) -> u32 {
    log(format!("{colour} {number}"));
    result.write(8 - colour);
    0
}
unsafe extern "system" fn object(this: *mut Thing, given: usize, result: *mut usize) -> u32 {
    if given == 0 {
        log("kein Objekt".into());
        result.write(0);
        return 1;
    }
    let mut twice = 0;
    let error = method::<unsafe extern "system" fn(usize, i32, *mut i32) -> u32>(given as u64, 3)(given, 21, &mut twice);
    let mut right = 0;
    method::<unsafe extern "system" fn(usize, i32, *mut i32) -> u32>(given as u64, 3)(given, -3, &mut right);
    log(format!("Rückruf {error:x} {twice}, Thread {right}, eigenes {}", given == this as usize));
    thing_hold(this);
    result.write(this as usize);
    0
}
unsafe fn list<T: Copy>(array: *mut u8, show: impl Fn(&T) -> String) -> String {
    if array.is_null() {
        return "keine".into();
    }
    let (mut last, mut data) = (0, null_mut());
    SafeArrayGetUBound(array, 1, &mut last);
    SafeArrayAccessData(array, &mut data);
    let all: Vec<String> = (0..=last as usize).map(|i| show(&*data.cast::<T>().add(i))).collect();
    SafeArrayUnaccessData(array);
    all.join(",")
}
unsafe extern "system" fn anything(_this: *mut Thing, what: Variant, both: *mut Variant, texts: *mut u8, pointer: *mut *mut u8) -> u32 {
    log(format!("{} | {} | {} | {}", show(&what), show(&*both), list(texts, |text: &*mut u16| t(*text)), list(*pointer, |value: &Variant| show(value))));
    if (*both).kind == 8 {
        SysFreeString((*both).value[0] as *mut u16);
    }
    both.write(variant(8, b("neu") as usize));
    0
}
unsafe extern "system" fn general(this: *mut Thing, a: usize, b: usize, c: *mut usize) -> u32 {
    let kinds = [a, b].map(|object| if object == 0 { "-".into() } else {
        let (error, base) = query(object as u64, &BASE);
        done(base);
        format!("{error:x}")
    });
    log(kinds.join(" "));
    thing_query(this, &UNKNOWN, c)
}
unsafe extern "system" fn wider(_this: *mut Thing, text: *const u16, money: i64, date: f64) -> u32 {
    let length = (0..).take_while(|&i| *text.add(i) != 0).count();
    log(format!("{} {money} {:x}", String::from_utf16_lossy(core::slice::from_raw_parts(text, length)), date.to_bits()));
    0
}
unsafe extern "system" fn without(_this: *mut Thing) -> i32 {
    -4711
}
unsafe extern "system" fn get(this: *mut usize, result: *mut i32) -> u32 {
    result.write((*whole(this)).value.load(SeqCst));
    0
}
unsafe extern "system" fn put(this: *mut usize, value: i32) -> u32 {
    (*whole(this)).value.store(value, SeqCst);
    0
}
unsafe extern "system" fn with(_this: *mut usize, maybe: Variant, other: i32) -> u32 {
    log(format!("{} {other}", show(&maybe)));
    0
}
unsafe extern "system" fn more(_this: *mut usize, number: i32) -> u32 {
    log(format!("{number}"));
    0
}

// Das Klassenobjekt
static FACTORY_TABLE: Table<5> = Table([factory_query as *const (), factory_count as *const (), factory_count as *const (), factory_create as *const (), factory_lock as *const ()]);
static CLASS: &Table<5> = &FACTORY_TABLE;
unsafe extern "system" fn factory_query(this: usize, kind: *const Guid, result: *mut usize) -> u32 {
    let known = [UNKNOWN, FACTORY].contains(&*kind);
    result.write(if known { this } else { 0 });
    if known { 0 } else { NO_INTERFACE }
}
unsafe extern "system" fn factory_count(_this: usize) -> u32 {
    1
}
unsafe extern "system" fn factory_create(_this: usize, outer: usize, kind: *const Guid, result: *mut usize) -> u32 {
    if outer != 0 {
        return 0x8004_0110;
    }
    let new = thing(true, SERVER_IS_SINGLE.load(SeqCst) != 0) as *mut Thing;
    let error = thing_query(new, kind, result);
    thing_release(new);
    error
}
unsafe extern "system" fn factory_lock(_this: usize, on: i32) -> u32 {
    if on != 0 {
        CoAddRefServerProcess();
    } else if CoReleaseServerProcess() == 0 {
        finish();
    }
    0
}
static SERVER_IS_SINGLE: AtomicU32 = AtomicU32::new(0);
static MAIN_THREAD: AtomicU32 = AtomicU32::new(0);
unsafe fn finish() {
    const QUIT: u32 = 0x12;
    PostThreadMessageW(MAIN_THREAD.load(SeqCst), QUIT, 0, 0);
}
/// Der Server, wie ihn COM startet
unsafe fn serve(single: bool) -> ! {
    CoInitializeEx(0, if single { 2 } else { 0 });
    SERVER_IS_SINGLE.store(single.into(), SeqCst);
    MAIN_THREAD.store(GetCurrentThreadId(), SeqCst);
    let (mut cookie, class) = (0, if single { SINGLE } else { THING });
    // Mehrfach (1), aber erst einmal angehalten (4)
    let error = CoRegisterClassObject(&class, &raw const CLASS as u64, LOCAL, 5, &mut cookie);
    if error != 0 || CoResumeClassObjects() != 0 {
        ExitProcess(4);
    }
    let mut message = [0u64; 8];
    while GetMessageA(message.as_mut_ptr().cast(), 0, 0, 0) > 0 {
        DispatchMessageA(message.as_ptr().cast());
    }
    CoRevokeClassObject(cookie);
    CoUninitialize();
    ExitProcess(0)
}

const USER: u64 = 0xffff_ffff_8000_0001;
const MACHINE: u64 = 0xffff_ffff_8000_0002;
fn key(guid: &Guid) -> String {
    let g = guid;
    format!("{{{:02X}{:02X}{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}", g[3], g[2], g[1], g[0], g[5], g[4], g[7], g[6], g[8], g[9],
        g[10], g[11], g[12], g[13], g[14], g[15])
}
unsafe fn write(root: u64, path: &str, name: &str, text: &str) -> u32 {
    let mut key = 0;
    let error = RegCreateKeyExW(root, crate::wide(&format!(r"Software\Classes\{path}")).as_ptr(), 0, 0, 0, 0x2_001f, 0, &mut key, null_mut());
    if error == 0 {
        let text = crate::wide(text);
        RegSetValueExW(key, crate::wide(name).as_ptr(), 0, 1, text.as_ptr().cast(), 2 * text.len() as u32);
        RegCloseKey(key);
    }
    error
}
unsafe fn create(class: &Guid, context: u32, kind: &Guid) -> (u32, u64) {
    let mut object = 0;
    let mut error = CoCreateInstance(class.as_ptr(), 0, context, kind.as_ptr(), &mut object);
    if error == NOT_REGISTERED && context == LOCAL && by_hand(class) {
        error = CoCreateInstance(class.as_ptr(), 0, context, kind.as_ptr(), &mut object);
    }
    (error, object)
}
const NOT_REGISTERED: u32 = 0x8004_0154;
/// So oft musste das Prüfprogramm den Server selbst starten. In NyuOS darf das nie nötig sein. Auf Windows kommt es vor, wenn schon das
/// Prüfprogramm in einer Umgebung läuft, deren Registry COM nicht sieht.
pub static BY_HAND: AtomicU32 = AtomicU32::new(0);
unsafe fn by_hand(class: &Guid) -> bool {
    let more = match *class {
        THING => "",
        SINGLE => " einzeln",
        _ => return false,
    };
    BY_HAND.fetch_add(1, SeqCst);
    let mut path = [0u16; 512];
    let length = GetModuleFileNameW(0, path.as_mut_ptr(), 512) as usize;
    let line = format!("\"{}\" fern{more} -Embedding\0", String::from_utf16_lossy(&path[..length]));
    let good = WinExec(line.as_ptr(), 0) > 31;
    Sleep(1000);
    good
}
/// Was der Server zuletzt bekam
unsafe fn last(object: u64) -> String {
    let (given, mut both, mut result) = (b("ä\u{1f600}"), b("vorher"), null_mut());
    let error = method::<unsafe extern "system" fn(usize, *mut u16, *mut *mut u16, *mut *mut u16) -> u32>(object, 4)(object as usize, given, &mut both, &mut result);
    let text = format!("{error:x} [{}] {}", t(both), t(result));
    [given, both, result].into_iter().for_each(|text| SysFreeString(text));
    text
}
unsafe fn twice(object: u64, number: i32) -> String {
    let mut result = 7;
    let error = method::<unsafe extern "system" fn(usize, i32, *mut i32) -> u32>(object, 3)(object as usize, number, &mut result);
    format!("{error:x}/{result}")
}
unsafe fn give(object: u64, other: u64) -> (u32, u64) {
    let mut result = 1usize;
    let error = method::<unsafe extern "system" fn(usize, usize, *mut usize) -> u32>(object, 7)(object as usize, other as usize, &mut result);
    (error, result as u64)
}
/// Wartet, bis das andere Programm unsere Objekte los ist.
unsafe fn settled() -> i32 {
    for _ in 0..200 {
        if ALIVE.load(SeqCst) == 0 {
            break;
        }
        Sleep(20);
    }
    ALIVE.load(SeqCst)
}
/// Nummer des Programms, in dem das Objekt lebt
unsafe fn number_of(object: u64) -> u32 {
    let double = query(object, &DOUBLE).1;
    let mut number = 0;
    method::<unsafe extern "system" fn(usize, *mut i32) -> u32>(double, 7)(double as usize, &mut number);
    done(double);
    number as u32
}
unsafe fn process_of(object: u64) -> u64 {
    OpenProcess(0x10_0000, 0, number_of(object))
}
unsafe fn ended(process: u64) -> bool {
    let ended = WaitForSingleObject(process, 10_000) == 0;
    CloseHandle(process);
    ended
}

unsafe fn talk(class: &Guid) -> String {
    let mut out = String::new();
    let (error, object) = create(class, LOCAL, &NEIGHBOUR);
    out += &format!("erzeugen {error:x}\n");
    if error != 0 {
        return out;
    }
    let process = process_of(object);
    out += &format!("Eins {} {} {} {}\n", twice(object, 21), twice(object, i32::MIN), twice(object, -1), twice(object, -2));
    out += &format!("Thread {}\n", twice(object, -3));
    out += &format!("Aufrufer {} {} {} {} {}, hier {:x} {:x}\n", twice(object, -4), twice(object, -5), twice(object, -6), twice(object, -7), twice(object, -8),
        CoImpersonateClient(), CoRevertToSelf());
    out += &format!("Sicherheit {} {}, hier {}\n", twice(object, -10), last(object), security());
    type Numbers = unsafe extern "system" fn(usize, u8, i16, u16, f32, f64, i64, u64, i16) -> u32;
    let numbers = method::<Numbers>(object, 5);
    out += &format!("Zahlen {:x} {}\n", numbers(object as usize, 200, -5, 65535, 1.5, -2.25, i64::MIN, u64::MAX, -1), last(object));
    out += &format!("Zahlen {:x} {}\n", numbers(object as usize, 0, i16::MIN, 1, f32::NEG_INFINITY, f64::MIN_POSITIVE, 1 << 40, 7, 0), last(object));
    let mut colour = 0;
    let error = method::<unsafe extern "system" fn(usize, i32, i32, *mut i32) -> u32>(object, 6)(object as usize, 7, -9, &mut colour);
    out += &format!("Farben {error:x} {colour} {}\n", last(object));

    let (error, none) = give(object, 0);
    out += &format!("Objekt keins {error:x} {none:x} {}\n", last(object));
    let mine = thing(false, false);
    let (error, back) = give(object, mine);
    out += &format!("Objekt {error:x} dasselbe {} {}\n", same(object, back), last(object));
    done(back);
    let (error, back) = give(object, object);
    out += &format!("Objekt zurück {error:x} dasselbe {} {}\n", same(object, back), last(object));
    done(back);
    let mut other = 0usize;
    type General = unsafe extern "system" fn(usize, usize, usize, *mut usize) -> u32;
    let error = method::<General>(object, 9)(object as usize, mine as usize, 0, &mut other);
    out += &format!("Allgemein {error:x} dasselbe {} {}\n", same(object, other as u64), last(object));
    done(other as u64);
    let dispatch = query(mine, &DISPATCH).1;
    let error = method::<General>(object, 9)(object as usize, 0, dispatch as usize, &mut other);
    out += &format!("Allgemein {error:x} {}\n", last(object));
    done(other as u64);
    done(dispatch);
    out += &format!("eigenes los {}, übrig {}\n", done(mine) > 0, settled());

    type Anything = unsafe extern "system" fn(usize, Variant, *mut Variant, *mut u8, *mut *mut u8) -> u32;
    let (texts, mut values, mut data) = (SafeArrayCreateVector(8, 0, 3), SafeArrayCreateVector(12, 0, 2), null_mut());
    SafeArrayAccessData(texts, &mut data);
    for (i, text) in ["eins", "", "drei"].iter().enumerate() {
        data.cast::<*mut u16>().add(i).write(b(text));
    }
    SafeArrayUnaccessData(texts);
    SafeArrayAccessData(values, &mut data);
    data.cast::<Variant>().write(variant(3, 5));
    data.cast::<Variant>().add(1).write(variant(8, b("in der Liste") as usize));
    SafeArrayUnaccessData(values);
    let mut both = variant(3, 77);
    let given = variant(8, b("hinein") as usize);
    let error = method::<Anything>(object, 8)(object as usize, given, &mut both, texts, &mut values);
    out += &format!("Beliebig {error:x} {} {}\n", show(&both), last(object));
    let error = method::<Anything>(object, 8)(object as usize, variant(0, 0), &mut both, null_mut(), &mut values);
    out += &format!("Beliebig {error:x} {} {}\n", show(&both), last(object));
    SafeArrayDestroy(texts);
    SafeArrayDestroy(values);

    let error = method::<unsafe extern "system" fn(usize, *const u16, i64, f64) -> u32>(object, 10)(object as usize, crate::wide("Weiter Text").as_ptr(), -12345, 40000.5);
    out += &format!("Weites {error:x} {}\n", last(object));
    out += &format!("Ohne {}\n", method::<unsafe extern "system" fn(usize) -> i32>(object, 11)(object as usize));

    let (error, double) = query(object, &DOUBLE);
    let mut value = 0;
    let set = method::<unsafe extern "system" fn(usize, i32) -> u32>(double, 8)(double as usize, 42);
    let read = method::<unsafe extern "system" fn(usize, *mut i32) -> u32>(double, 7)(double as usize, &mut value);
    let with = method::<unsafe extern "system" fn(usize, Variant, i32) -> u32>(double, 9)(double as usize, variant(10, 0x8002_0004), 5);
    out += &format!("doppelt {error:x} {set:x} {read:x} {value} {with:x} {} dasselbe {}\n", last(object), same(object, double));
    out += &format!("nochmal {} fremd {:x}\n", query(object, &DOUBLE).1 == double && done(double) > 0, query(object, &STRANGE).0);
    done(double);

    out += &format!("los {}, Server beendet {}\n", done(object), ended(process));
    out
}
static SUM: AtomicI32 = AtomicI32::new(0);
static SHARED: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
unsafe extern "system" fn many(number: nt::Word) -> u32 {
    CoInitializeEx(0, 0);
    let object = SHARED.load(SeqCst) as u64;
    for i in 0..100 {
        let number = number as i32 * 1000 + i;
        SUM.fetch_add(i32::from(twice(object, number) == format!("0/{}", 2 * number)), SeqCst);
    }
    CoUninitialize();
    0
}
unsafe extern "system" fn alone(event: nt::Word) -> u32 {
    CoInitializeEx(0, 2);
    let (error, object) = create(&THING, LOCAL, &NEIGHBOUR);
    if error != 0 {
        log(format!("{error:x}"));
        SetEvent(event as u64);
        return 0;
    }
    let mine = thing(false, true);
    let (_, back) = give(object, mine);
    log(last(object));
    [back, object, mine].into_iter().for_each(|object| _ = done(object));
    CoUninitialize();
    SetEvent(event as u64);
    0
}

/// Legt die Typbibliothek ab.
unsafe fn library() -> String {
    let mut path = [0u16; 512];
    let length = GetTempPathW(512, path.as_mut_ptr()) as usize;
    let library = format!("{}nyu-probe-{}.tlb", String::from_utf16_lossy(&path[..length]), 8 * size_of::<usize>());
    let data = if size_of::<usize>() == 8 { &include_bytes!("../../../typen/test/probe64.tlb")[..] } else { &include_bytes!("../../../typen/test/probe32.tlb")[..] };
    let file = CreateFileW(crate::wide(&library).as_ptr(), 0x4000_0000, 0, 0, 2, 0, 0);
    WriteFile(file, data.as_ptr(), data.len() as u32, &mut 0, 0);
    CloseHandle(file);
    library
}
/// Trägt ein, woher COM die Schnittstellen kennt, und wieder aus.
unsafe fn describe(root: u64, library: &str) {
    for kind in [BASE, NEIGHBOUR, DOUBLE] {
        write(root, &format!(r"Interface\{}\ProxyStubClsid32", key(&kind)), "", "{00020424-0000-0000-C000-000000000046}");
        write(root, &format!(r"Interface\{}\TypeLib", key(&kind)), "", &key(&own(1)));
        write(root, &format!(r"Interface\{}\TypeLib", key(&kind)), "Version", "1.2");
    }
    write(root, &format!(r"TypeLib\{}\1.2\0\win{}", key(&own(1)), 8 * size_of::<usize>()), "", library);
}
unsafe fn forget(root: u64, library: &str) {
    for kind in [BASE, NEIGHBOUR, DOUBLE] {
        RegDeleteTreeW(root, crate::wide(&format!(r"Software\Classes\Interface\{}", key(&kind))).as_ptr());
    }
    RegDeleteTreeW(root, crate::wide(&format!(r"Software\Classes\TypeLib\{}", key(&own(1)))).as_ptr());
    DeleteFileW(crate::wide(library).as_ptr());
}

// ---- Dieselbe Klasse in einem Dienst. Nur in NyuOS, denn auf dem Windows-Rechner legen wir keine Dienste an.

const SERVICE: Guid = own(30);
const APP: Guid = own(31);
pub const SERVICE_NAME: &str = "NyuFern";
/// So viele Wörter bekam er beim Start mit, sein Name zählt dazu.
pub static WORDS: AtomicU32 = AtomicU32::new(0);
/// Bietet im Dienst die Klasse an, bis `work` fertig ist.
pub unsafe fn offered(work: impl FnOnce()) {
    CoInitializeEx(0, 0);
    let mut cookie = 0;
    assert_eq!(CoRegisterClassObject(&SERVICE, &raw const CLASS as u64, LOCAL, 1, &mut cookie), 0);
    work();
    CoRevokeClassObject(cookie);
    CoUninitialize();
}
/// Als Administrator: Der Dienst startet erst, wenn jemand seine Klasse will. `running` nennt seinen Prozess.
pub unsafe fn service(running: impl FnOnce() -> u32) {
    let library = library();
    describe(MACHINE, &library);
    write(MACHINE, &format!(r"CLSID\{}", key(&SERVICE)), "AppID", &key(&APP));
    write(MACHINE, &format!(r"AppID\{}", key(&APP)), "LocalService", SERVICE_NAME);
    write(MACHINE, &format!(r"AppID\{}", key(&APP)), "ServiceParameters", "--com  zwei");
    CoInitializeEx(0, 0);
    let (error, object) = create(&SERVICE, LOCAL, &NEIGHBOUR);
    assert_eq!(error, 0, "Klasse im Dienst: {error:x}");
    assert_eq!(number_of(object), running(), "anderes Programm");
    // Name, zwei Wörter. Danach: Er sieht uns, darf aber nicht für uns handeln.
    let answers = [21, -9, -4, -8].map(|number| twice(object, number));
    assert_eq!(answers, ["0/42", "0/3", "0/1", "0/2008"]);
    // Der Dienst ruft zurück, also muss er auch herein dürfen.
    let mine = thing(false, false);
    let (error, back) = give(object, mine);
    assert!(error == 0 && same(object, back), "Rückruf {error:x}");
    [back, mine].into_iter().for_each(|object| _ = done(object));
    let (error, other) = create(&SERVICE, LOCAL, &NEIGHBOUR);
    assert!(error == 0 && twice(other, 1) == "0/2", "zweites: {error:x}");
    [other, object].into_iter().for_each(|object| _ = done(object));
    CoUninitialize();
    crate::say!("Klasse im Dienst: OK");
}
/// Als gewöhnlicher Benutzer: Der Dienst gehört dem System, also bleibt er zu, auch wenn er läuft.
pub unsafe fn service_stranger() {
    CoInitializeEx(0, 0);
    assert_eq!(create(&SERVICE, LOCAL, &NEIGHBOUR).0, 0x8007_0005);
    // Dasselbe, wenn sich der Benutzer die Klasse selbst einträgt
    write(USER, &format!(r"CLSID\{}", key(&STRANGE)), "AppID", &key(&APP));
    assert_eq!(create(&STRANGE, LOCAL, &NEIGHBOUR).0, 0x8007_0005);
    RegDeleteTreeW(USER, crate::wide(&format!(r"Software\Classes\CLSID\{}", key(&STRANGE))).as_ptr());
    CoUninitialize();
}
pub unsafe fn service_end() {
    RegDeleteTreeW(MACHINE, crate::wide(&format!(r"Software\Classes\CLSID\{}", key(&SERVICE))).as_ptr());
    RegDeleteTreeW(MACHINE, crate::wide(&format!(r"Software\Classes\AppID\{}", key(&APP))).as_ptr());
    forget(MACHINE, &library());
}

pub unsafe fn run() -> String {
    let line = GetCommandLineW();
    let line = String::from_utf16_lossy(core::slice::from_raw_parts(line, (0..).take_while(|&i| *line.add(i) != 0).count()));
    if line.contains("-Embedding") {
        serve(line.contains("einzeln"));
    }
    let mut path = [0u16; 512];
    let length = GetModuleFileNameW(0, path.as_mut_ptr(), 512) as usize;
    let program = String::from_utf16_lossy(&path[..length]);
    let library = library();

    // Mit Administratorrechten zählt nur, was für alle gilt.
    let classes = [(THING, ""), (SINGLE, " einzeln"), (NOWHERE, "")];
    let first = format!(r"CLSID\{}\LocalServer32", key(&THING));
    let root = if write(MACHINE, &first, "", "") == 0 { MACHINE } else { USER };
    for (class, more) in &classes[..2] {
        write(root, &format!(r"CLSID\{}\LocalServer32", key(class)), "", &format!("\"{program}\" fern{more}"));
    }
    write(root, &format!(r"CLSID\{}\LocalServer32", key(&NOWHERE)), "", r"C:\GibtEsNicht\nirgends.exe");
    describe(root, &library);

    CoInitializeEx(0, 0);
    let mut out = String::from("freie Threads\n");
    out += &talk(&THING);
    out += "einzelner Thread im Server\n";
    out += &talk(&SINGLE);

    let mut class = 0;
    let mut error = CoGetClassObject(&THING, LOCAL, 0, &FACTORY, &mut class);
    if error == NOT_REGISTERED && by_hand(&THING) {
        error = CoGetClassObject(&THING, LOCAL, 0, &FACTORY, &mut class);
    }
    out += &format!("Klasse {error:x}\n");
    if error == 0 {
        type Create = unsafe extern "system" fn(usize, usize, *const Guid, *mut usize) -> u32;
        type Lock = unsafe extern "system" fn(usize, i32) -> u32;
        let mut object = 1usize;
        let lock = method::<Lock>(class, 4)(class as usize, 1);
        let error = method::<Create>(class, 3)(class as usize, 0, &STRANGE, &mut object);
        out += &format!("sperren {lock:x}, fremd {error:x} {object:x}\n");
        let mine = thing(false, false);
        let error = method::<Create>(class, 3)(class as usize, mine as usize, &UNKNOWN, &mut object);
        done(mine);
        out += &format!("eingebettet {error:x} {object:x}\n");
        let error = method::<Create>(class, 3)(class as usize, 0, &NEIGHBOUR, &mut object);
        out += &format!("erzeugen {error:x}\n");
        SHARED.store(object, SeqCst);
        let threads: Vec<u64> = (1..=4).map(|i| CreateThread(0, 0, many, i, 0, null_mut())).collect();
        for thread in threads {
            WaitForSingleObject(thread, 60_000);
            CloseHandle(thread);
        }
        out += &format!("gleichzeitig richtig {}\n", SUM.load(SeqCst));
        let process = process_of(object as u64);
        out += &format!("los {} entsperren {:x} {}\n", done(object as u64), method::<Lock>(class, 4)(class as usize, 0), done(class));
        out += &format!("Server beendet {}\n", ended(process));
    }
    let done_event = CreateEventW(0, 1, 0, null());
    let thread = CreateThread(0, 0, alone, done_event, 0, null_mut());
    out += &format!("aus einem einzelnen Thread {:x} {} übrig {}\n", WaitForSingleObject(done_event, 30_000), &*LOG.0.get(), settled());
    WaitForSingleObject(thread, 5_000);

    let (error, object) = create(&THING, LOCAL, &NEIGHBOUR);
    if error == 0 {
        out += &format!("Absturz {}, danach {} los {}\n", twice(object, 99), twice(object, 1), done(object));
    }
    crate::say!("Server, den es nicht gibt: {:x}", create(&NOWHERE, LOCAL, &UNKNOWN).0);
    out += &format!("unbekannt {:x} nur innen {:x}\n", create(&STRANGE, LOCAL, &UNKNOWN).0, create(&THING, 1, &UNKNOWN).0);
    CoUninitialize();

    for (class, _) in classes {
        RegDeleteTreeW(root, crate::wide(&format!(r"Software\Classes\CLSID\{}", key(&class))).as_ptr());
    }
    forget(root, &library);
    out
}
