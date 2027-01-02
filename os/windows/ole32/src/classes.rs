// SPDX-License-Identifier: GPL-2.0-or-later
//! Klassen in Bibliotheken und solche, die ein Programm selbst anmeldet.
//!
//! Stellvertreter gibt es nur für Objekte in anderen Programmen (`remote`), noch nicht für andere Threads. Darf eine Klasse aus einer Bibliothek
//! im Thread des Aufrufers nicht laufen, bekommt er deshalb einen Fehler statt eines Objekts, das irgendwann abstürzt.
use crate::*;
use alloc::{boxed::Box, format, string::String, vec, vec::Vec};
use client::Mutex;
use com::{drop_count, hold, method, release, Table, FAILED, NO, NO_INTERFACE, OK, UNKNOWN};
use core::sync::atomic::{AtomicU32, Ordering::SeqCst};

#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn RegGetValueW(key: u64, below: *const u16, name: *const u16, flags: u32, kind: *mut u32, data: *mut u8, size: *mut u32) -> u32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn FreeLibrary(module: u64) -> i32;
    fn LoadLibraryExW(name: *const u16, file: u64, flags: u32) -> u64;
}

pub const FACTORY: Guid = guid(1, 0, 0, SYSTEM);
pub const NOT_INITIALIZED: u32 = 0x8004_01f0;
const CHANGED_MODE: u32 = 0x8001_0106;
const BAD_LIBRARY: u32 = 0x8004_01f9;
const BAD_THREADING: u32 = 0x8004_0156;
const PARTLY: u32 = 0x0008_0012; // CO_S_NOTALLINTERFACES
const INSIDE: u32 = 1;
const LOCAL: u32 = 4;

/// So ist ein Thread angemeldet: allein für seine Objekte oder zusammen mit allen anderen freien.
#[derive(Clone, Copy, PartialEq)]
pub enum Home {
    Single(u32),
    Free,
}
/// Platz im TEB, den Windows für OLE vorsieht. Dort steht ein Zeiger auf `Joined`, solange der Thread angemeldet ist.
const TEB_OLE: u64 = if size_of::<usize>() == 8 { 0x1758 } else { 0xf80 };
const SINGLE_FLAG: u32 = 0x80;
const FREE_FLAGS: u32 = 0x140;
/// Allein und ohne den alten Datenaustausch (`COINIT_DISABLE_OLE1DDE`)
const NO_DDE_FLAG: u32 = 0x40;
/// So angemeldet ist ein Thread. Programme wie Chrome lesen `flags` hier selbst, die ersten vier Felder liegen deshalb wie bei Windows.
#[repr(C)]
struct Joined {
    base: usize,
    allocator: usize,
    apartment: u32,
    flags: u32,
    /// Zahl der Anmeldungen
    count: u32,
}
struct Process {
    /// Der erste Thread für sich allein. Bei ihm wohnen Klassen, die gar nichts von Threads wissen.
    main: Option<u32>,
    /// So viele Threads sind frei angemeldet und so viele überhaupt.
    free: u32,
    all: u32,
    /// Gibt es das gemeinsame Zuhause der freien Threads? Dann darf auch ein nicht angemeldeter Thread COM benutzen.
    lives: bool,
    /// Wer es mit `CoIncrementMTAUsage` offen hält
    keepers: Vec<usize>,
    next_keeper: usize,
}
static PROCESS: Mutex<Process> = Mutex::new(Process { main: None, free: 0, all: 0, lives: false, keepers: Vec::new(), next_keeper: 1 });

unsafe fn own() -> (*mut *mut Joined, Option<&'static mut Joined>) {
    let place = base::thread_field::<*mut Joined>(TEB_OLE);
    (place, place.read().as_mut())
}
/// Wo der laufende Thread zu Hause ist. Ein nicht angemeldeter zählt als freier, solange es deren Zuhause gibt.
pub unsafe fn home() -> Option<Home> {
    match own().1 {
        None => PROCESS.lock().lives.then_some(Home::Free),
        Some(joined) if joined.flags == FREE_FLAGS => Some(Home::Free),
        _ => Some(Home::Single(GetCurrentThreadId())),
    }
}

#[bridge::export]
pub unsafe extern "system" fn CoInitialize(reserved: u64) -> u32 {
    CoInitializeEx(reserved, 2)
}
#[bridge::export]
pub unsafe extern "system" fn CoInitializeEx(reserved: u64, kind: u32) -> u32 {
    if reserved != 0 || kind & !0xe != 0 {
        return INVALID_ARGUMENT;
    }
    let (place, state) = own();
    let free = kind & 2 == 0;
    let flags = if free { FREE_FLAGS } else if kind & 4 != 0 { SINGLE_FLAG | NO_DDE_FLAG } else { SINGLE_FLAG };
    if let Some(joined) = state {
        if (joined.flags == FREE_FLAGS) != free {
            return CHANGED_MODE;
        }
        joined.count += 1;
        return NO;
    }
    place.write(Box::into_raw(Box::new(Joined { base: 0, allocator: 0, apartment: 0, flags, count: 1 })));
    let mut process = PROCESS.lock();
    process.all += 1;
    if free {
        process.free += 1;
        process.lives = true;
    } else if process.main.is_none() {
        process.main = Some(GetCurrentThreadId());
    }
    OK
}
#[bridge::export]
pub unsafe extern "system" fn CoUninitialize() {
    let (place, state) = own();
    let Some(joined) = state else { return };
    if joined.count > 1 {
        joined.count -= 1;
        return;
    }
    let free = joined.flags == FREE_FLAGS;
    // Was der Thread noch angemeldet hat, geht mit ihm. Dabei läuft fremder Code, also noch vor dem Abmelden.
    let last_free = free && {
        let process = PROCESS.lock();
        process.free == 1 && process.keepers.is_empty()
    };
    let gone = match free {
        true => last_free.then_some(Home::Free),
        false => Some(Home::Single(GetCurrentThreadId())),
    };
    if let Some(gone) = gone {
        let old: Vec<Offer> = OFFERS.lock().list.extract_if(.., |offer| offer.home == gone).collect();
        old.iter().filter(|offer| offer.is_outside()).for_each(|offer| remote::withdraw(&offer.class));
        remote::leave(gone);
        old.iter().for_each(|offer| release(offer.object));
    }
    drop(Box::from_raw(place.replace(core::ptr::null_mut())));
    let last = {
        let mut process = PROCESS.lock();
        process.all -= 1;
        if free {
            process.free -= 1;
            process.lives = process.free > 0 || !process.keepers.is_empty();
        } else if process.main == Some(GetCurrentThreadId()) {
            process.main = None;
        }
        process.all == 0 && !process.lives
    };
    if last {
        remote::finish();
        let modules = core::mem::take(&mut *MODULES.lock());
        modules.iter().for_each(|module| { FreeLibrary(module.base); });
    }
}
/// Macht COM benutzbar, ohne dass sich ein Thread anmeldet. C++/WinRT ruft es von selbst.
#[bridge::export]
pub unsafe extern "system" fn CoIncrementMTAUsage(cookie: *mut usize) -> u32 {
    if cookie.is_null() {
        return INVALID_ARGUMENT;
    }
    let mut process = PROCESS.lock();
    let number = process.next_keeper;
    process.next_keeper += 1;
    process.keepers.push(number);
    process.lives = true;
    cookie.write(number);
    OK
}
/// Wie bei Windows ist danach noch nicht Schluss, sondern erst, wenn sich der letzte freie Thread abmeldet.
#[bridge::export]
pub extern "system" fn CoDecrementMTAUsage(cookie: usize) -> u32 {
    let mut process = PROCESS.lock();
    let Some(at) = process.keepers.iter().position(|&number| number == cookie) else { return INVALID_ARGUMENT };
    process.keepers.swap_remove(at);
    OK
}
#[bridge::export]
pub unsafe extern "system" fn OleInitialize(reserved: u64) -> u32 {
    CoInitializeEx(reserved, 2)
}
#[bridge::export]
pub unsafe extern "system" fn OleUninitialize() {
    CoUninitialize();
}
#[bridge::export]
pub unsafe extern "system" fn CoGetApartmentType(kind: *mut i32, more: *mut i32) -> u32 {
    if kind.is_null() || more.is_null() {
        return INVALID_ARGUMENT;
    }
    more.write(0);
    kind.write(match home() {
        None => -1,
        Some(Home::Free) => {
            more.write(own().1.is_none().into());
            1
        }
        Some(Home::Single(thread)) => if PROCESS.lock().main == Some(thread) { 3 } else { 0 },
    });
    if kind.read() == -1 { NOT_INITIALIZED } else { OK }
}

/// Eine Klasse, die das Programm selbst anbietet
#[derive(Clone, Copy)]
struct Offer {
    class: Guid,
    object: u64,
    context: u32,
    flags: u32,
    cookie: u32,
    home: Home,
    /// Angehalten oder für ein einziges Mal gedacht und schon vergeben
    closed: bool,
}
impl Offer {
    /// Können andere Programme sie gerade bekommen?
    fn is_outside(&self) -> bool {
        self.context & LOCAL != 0 && !self.closed
    }
}
struct Offers {
    list: Vec<Offer>,
    next: u32,
}
static OFFERS: Mutex<Offers> = Mutex::new(Offers { list: Vec::new(), next: 1 });
const MANY: u32 = 1;
const SEPARATE: u32 = 2;
const SUSPENDED: u32 = 4;

#[bridge::export]
pub unsafe extern "system" fn CoRegisterClassObject(class: *const Guid, object: u64, context: u32, flags: u32, cookie: *mut u32) -> u32 {
    if class.is_null() || object == 0 || cookie.is_null() {
        return INVALID_ARGUMENT;
    }
    let Some(home) = home() else { return NOT_INITIALIZED };
    hold(object);
    let offer = {
        let mut offers = OFFERS.lock();
        let number = offers.next;
        offers.next = offers.next.checked_add(1).unwrap_or(1);
        let offer = Offer { class: class.read(), object, context, flags, cookie: number, home, closed: flags & SUSPENDED != 0 };
        offers.list.push(offer);
        offer
    };
    // Hier ist es sein eigener Thread, später beim Freigeben vielleicht nicht mehr.
    if context & LOCAL != 0 {
        remote::settle(Some(home));
    }
    if offer.is_outside() {
        if let Err(error) = remote::announce(&offer.class) {
            let mine = OFFERS.lock().list.extract_if(.., |other| other.cookie == offer.cookie).next();
            release(mine.map_or(0, |offer| offer.object));
            return error;
        }
    }
    cookie.write(offer.cookie);
    OK
}
#[bridge::export]
pub unsafe extern "system" fn CoRevokeClassObject(cookie: u32) -> u32 {
    let old = {
        let mut offers = OFFERS.lock();
        let at = offers.list.iter().position(|offer| offer.cookie == cookie);
        at.map(|at| offers.list.remove(at))
    };
    if let Some(old) = old {
        if old.is_outside() {
            remote::withdraw(&old.class);
        }
        release(old.object);
    }
    OK
}
#[bridge::export]
pub unsafe extern "system" fn CoResumeClassObjects() -> u32 {
    let classes: Vec<Guid> = OFFERS.lock().list.iter_mut().filter(|offer| offer.flags & SUSPENDED != 0).filter_map(|offer| {
        offer.flags &= !SUSPENDED;
        offer.closed = false;
        offer.is_outside().then_some(offer.class)
    }).collect();
    classes.iter().find_map(|class| remote::announce(class).err()).unwrap_or(OK)
}
#[bridge::export]
pub unsafe extern "system" fn CoSuspendClassObjects() -> u32 {
    let classes: Vec<Guid> = OFFERS.lock().list.iter_mut().filter(|offer| offer.is_outside()).map(|offer| {
        offer.flags |= SUSPENDED;
        offer.closed = true;
        offer.class
    }).collect();
    classes.iter().for_each(|class| remote::withdraw(class));
    OK
}
/// Ein anderes Programm möchte diese Klasse. Das Objekt gehört danach auch dem Aufrufer, benutzen darf er es nur dort, wo es zu Hause ist.
pub unsafe fn outside(class: &Guid) -> Option<(u64, Home)> {
    let (object, home, once) = {
        let mut offers = OFFERS.lock();
        let offer = offers.list.iter_mut().find(|offer| offer.class == *class && offer.is_outside())?;
        let once = offer.flags & (MANY | SEPARATE) == 0;
        offer.closed = once;
        hold(offer.object);
        (offer.object, offer.home, once)
    };
    if once {
        remote::withdraw(class);
    }
    Some((object, home))
}
/// Sucht eine angemeldete Klasse. Das Objekt gehört dann auch dem Aufrufer.
unsafe fn offered(class: &Guid, context: u32, home: Home) -> Option<u64> {
    let (object, once, was_outside) = {
        let mut offers = OFFERS.lock();
        let offer = offers.list.iter_mut().find(|offer| {
            // Wer sich für andere Programme mehrfach anbietet, gilt auch im eigenen als angemeldet.
            let inside = offer.context & INSIDE != 0 || offer.flags & (MANY | SEPARATE) == MANY;
            offer.class == *class && offer.home == home && !offer.closed && (context & INSIDE != 0 && inside
                || context & LOCAL != 0 && offer.context & LOCAL != 0)
        })?;
        let was_outside = offer.is_outside();
        offer.closed = offer.flags & (MANY | SEPARATE) == 0;
        // Zählen ist harmlos, ein Klassenobjekt ruft dabei nichts anderes auf.
        hold(offer.object);
        (offer.object, offer.closed, was_outside)
    };
    if once && was_outside {
        remote::withdraw(class);
    }
    Some(object)
}

/// Bibliotheken mit Klassen. Jede ist nur einmal dabei, egal wie oft sie gebraucht wurde.
#[derive(Clone, Copy)]
struct Module {
    base: u64,
    /// Seit wann sie nach eigener Aussage weg darf
    idle: Option<u64>,
}
static MODULES: Mutex<Vec<Module>> = Mutex::new(Vec::new());
/// So lange wartet auch Windows. Ein anderer Thread könnte gerade noch auf dem Weg hinaus sein.
const PATIENCE: u64 = 10 * 60 * 1000;

#[bridge::export]
pub unsafe extern "system" fn CoFreeUnusedLibraries() {
    let modules = MODULES.lock().clone();
    for module in modules {
        let ask = GetProcAddress(module.base, c"DllCanUnloadNow".as_ptr().cast());
        let done = ask != 0 && core::mem::transmute::<nt::Word, unsafe extern "system" fn() -> u32>(ask as nt::Word)() == OK;
        let now = GetTickCount64();
        let mut all = MODULES.lock();
        let Some(at) = all.iter().position(|other| other.base == module.base) else { continue };
        if !done {
            all[at].idle = None;
        } else if now - *all[at].idle.get_or_insert(now) >= PATIENCE {
            all.remove(at);
            drop(all);
            FreeLibrary(module.base);
        }
    }
}
#[bridge::export]
pub unsafe extern "system" fn CoFreeUnusedLibrariesEx(_delay: u32, _reserved: u32) {
    CoFreeUnusedLibraries();
}

/// Hat das Programm Administratorrechte? Im Zweifel ja.
pub unsafe fn elevated() -> bool {
    let (mut token, mut answer, mut size) = (0, 1u32, 0);
    if NtOpenProcessToken(nt::CURRENT_PROCESS, 8, &mut token) == nt::Status::SUCCESS {
        NtQueryInformationToken(token, nt::TOKEN_ELEVATION, (&raw mut answer).cast(), 4, &mut size);
        NtClose(token);
    }
    answer != 0
}
pub fn zero(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
/// Text unter `Software\Classes`, erst beim Benutzer, dann für alle. Ein Programm mit Administratorrechten liest nur, was für
/// alle gilt: Den Zweig des Benutzers kann jedes Programm ändern und bekäme so seine Bibliothek in ein mächtigeres hinein.
pub unsafe fn setting(path: &str, name: &str) -> Option<Vec<u16>> {
    const USER: u64 = 0x8000_0001;
    const MACHINE: u64 = 0x8000_0002;
    let path = format!(r"Software\Classes\{path}");
    let roots = if elevated() { &[MACHINE][..] } else { &[USER, MACHINE] };
    roots.iter().find_map(|&root| value(root, &path, name))
}
/// Ein Text aus der Registry
pub unsafe fn value(root: u64, path: &str, name: &str) -> Option<Vec<u16>> {
    let (path, name, mut size) = (zero(path), zero(name), 0);
    // Nur Text, Umgebungsvariablen darin eingesetzt
    if RegGetValueW(root, path.as_ptr(), name.as_ptr(), 2, null_mut(), null_mut(), &mut size) != 0 {
        return None;
    }
    // Zwischen Fragen und Holen könnte er sich ändern, dann gilt er eben nicht.
    let mut text = vec![0u16; (size as usize).div_ceil(2) + 1];
    let mut size = 2 * text.len() as u32;
    let read = RegGetValueW(root, path.as_ptr(), name.as_ptr(), 2, null_mut(), text.as_mut_ptr().cast(), &mut size);
    text.truncate(text.iter().position(|&c| c == 0).unwrap_or(text.len()));
    (read == 0).then_some(text)
}
/// Eine Zahl aus der Registry
pub unsafe fn number(root: u64, path: &str, name: &str) -> Option<u32> {
    let (path, name, mut number, mut size) = (zero(path), zero(name), 0u32, 4);
    let read = RegGetValueW(root, path.as_ptr(), name.as_ptr(), 0x10, null_mut(), (&raw mut number).cast(), &mut size);
    (read == 0).then_some(number)
}

type GetClass = unsafe extern "system" fn(*const Guid, *const Guid, *mut nt::Word) -> u32;
/// Lädt die Bibliothek einer Klasse und liefert ihren Einstieg.
unsafe fn library(class: &Guid, home: Home) -> Result<GetClass, u32> {
    let key = format!(r"CLSID\{}\InprocServer32", text(class));
    let file = setting(&key, "").filter(|file| !file.is_empty()).ok_or(CLASS_NOT_REGISTERED)?;
    let model = String::from_utf16_lossy(&setting(&key, "ThreadingModel").unwrap_or_default()).to_ascii_lowercase();
    let fits = match (&model[..], home) {
        ("both" | "neutral", _) | ("free", Home::Free) | ("apartment", Home::Single(_)) => true,
        ("free" | "apartment", _) => false,
        ("", Home::Single(thread)) => PROCESS.lock().main == Some(thread),
        ("", Home::Free) => false,
        _ => return Err(BAD_THREADING),
    };
    if !fits {
        return Err(NO_INTERFACE);
    }
    entry(file, c"DllGetClassObject").map(|entry| core::mem::transmute::<usize, GetClass>(entry as usize))
}
/// Lädt eine Bibliothek mit Klassen und sucht darin den Einstieg `name`.
pub unsafe fn entry(file: Vec<u16>, name: &core::ffi::CStr) -> Result<u64, u32> {
    let mut file: Vec<u16> = file.into_iter().filter(|&c| c != u16::from(b'"')).collect();
    file.push(0);
    // Was sie selbst braucht, liegt oft neben ihr.
    let base = LoadLibraryExW(file.as_ptr(), 0, 8);
    if base == 0 {
        return Err(0x8007_0000 | client::last_error() & 0xffff);
    }
    let entry = GetProcAddress(base, name.as_ptr().cast());
    let known = {
        let mut modules = MODULES.lock();
        let known = modules.iter_mut().find(|module| module.base == base).map(|module| module.idle = None).is_some();
        if !known && entry != 0 {
            modules.push(Module { base, idle: None });
        }
        known
    };
    if known || entry == 0 {
        FreeLibrary(base);
    }
    if entry == 0 { Err(BAD_LIBRARY) } else { Ok(entry) }
}

/// Eine Klasse kann eine andere an ihre Stelle setzen.
unsafe fn replaced(class: &Guid) -> Guid {
    let mut class = *class;
    for _ in 0..8 {
        let next = setting(&format!(r"CLSID\{}\TreatAs", text(&class)), "").and_then(|text| parse(&text).ok());
        match next {
            Some(next) if next != class => class = next,
            _ => break,
        }
    }
    class
}
#[bridge::export]
pub unsafe extern "system" fn CoGetTreatAsClass(class: *const Guid, result: *mut Guid) -> u32 {
    if class.is_null() || result.is_null() {
        return INVALID_ARGUMENT;
    }
    result.write(replaced(&*class));
    if *result == *class { NO } else { OK }
}

#[bridge::export]
pub unsafe extern "system" fn CoGetClassObject(class: *const Guid, context: u32, server: u64, interface: *const Guid, result: *mut u64) -> u32 {
    if result.is_null() {
        return INVALID_ARGUMENT;
    }
    result.write(0);
    if class.is_null() || interface.is_null() {
        return INVALID_ARGUMENT;
    }
    if server != 0 {
        return CLASS_NOT_REGISTERED; // auf einem anderen Rechner
    }
    let Some(home) = home() else { return NOT_INITIALIZED };
    if context & INSIDE != 0 {
        if let Some(make) = built_in(&*class) {
            let factory = Box::into_raw(Box::new(Factory { table: &FACTORY_TABLE, count: AtomicU32::new(1), make })) as u64;
            let answer = com::query(factory, interface, result);
            release(factory);
            return answer;
        }
    }
    let class = replaced(&*class);
    if let Some(object) = offered(&class, context, home) {
        let answer = com::query(object, interface, result);
        release(object);
        return answer;
    }
    let mut error = CLASS_NOT_REGISTERED;
    if context & INSIDE != 0 {
        match library(&class, home) {
            Ok(get) => return bridge::call!(get; unsafe extern "system" fn(*const Guid, *const Guid, *mut u64) -> u32; &raw const class, interface, result),
            Err(code) => error = code,
        }
    }
    if context & LOCAL != 0 {
        match remote::class(&class, &*interface, result) {
            // Dann sagt der erste Fehler mehr.
            CLASS_NOT_REGISTERED => {}
            answer => return answer,
        }
    }
    error
}
#[bridge::export]
pub unsafe extern "system" fn CoCreateInstance(class: *const Guid, outer: u64, context: u32, interface: *const Guid, result: *mut u64) -> u32 {
    if result.is_null() {
        return INVALID_ARGUMENT;
    }
    result.write(0);
    if class.is_null() || interface.is_null() {
        return INVALID_ARGUMENT;
    }
    let mut factory = 0;
    let answer = CoGetClassObject(class, context, 0, &FACTORY, &mut factory);
    if answer as i32 >= 0 && factory == 0 {
        return FAILED;
    }
    if answer as i32 >= 0 {
        let answer = bridge::call!(com::address(factory, 3); unsafe extern "system" fn(u64, u64, *const Guid, *mut u64) -> u32; factory, outer, interface, result);
        release(factory);
        return answer;
    }
    answer
}

/// MULTI_QI
#[repr(C)]
pub struct Wanted {
    interface: *const Guid,
    object: nt::Word,
    result: u32,
}
#[bridge::export]
pub unsafe extern "system" fn CoCreateInstanceEx(class: *const Guid, outer: u64, context: u32, server: u64, count: u32, wanted: *mut Wanted) -> u32 {
    if count == 0 || wanted.is_null() {
        return INVALID_ARGUMENT;
    }
    let wanted = core::slice::from_raw_parts_mut(wanted, count as usize);
    if wanted.iter().any(|one| one.interface.is_null() || one.object != 0) {
        return INVALID_ARGUMENT;
    }
    let mut object = 0;
    // Eingebettet in ein anderes Objekt geht nur IUnknown, sonst nimmt auch eine einzelne Schnittstelle diesen Weg.
    let answer = match server {
        0 => CoCreateInstance(class, outer, context, &UNKNOWN, &mut object),
        _ => CLASS_NOT_REGISTERED,
    };
    if answer as i32 >= 0 {
        for one in wanted.iter_mut() {
            let mut found = 0;
            one.result = com::query(object, one.interface, &mut found);
            one.object = found as nt::Word;
        }
        release(object);
    } else {
        wanted.iter_mut().for_each(|one| one.result = answer);
    }
    let good = wanted.iter().filter(|one| one.result as i32 >= 0).count();
    match good {
        0 if answer as i32 >= 0 => NO_INTERFACE,
        0 => answer,
        _ if good < wanted.len() => PARTLY,
        _ => OK,
    }
}

/// Klassenobjekt für das, was NyuOS selbst mitbringt
#[repr(C)]
struct Factory {
    table: &'static Table<5>,
    count: AtomicU32,
    make: Make,
}
type Make = unsafe fn(*const Guid, *mut u64) -> u32;
static FACTORY_TABLE: Table<5> = Table([factory_query as *const (), factory_hold as *const (), factory_release as *const (),
    factory_create as *const (), factory_lock as *const ()]);
fn built_in(class: &Guid) -> Option<Make> {
    const OPEN_DIALOG: Guid = guid(0xdc1c_5a9c, 0xe88a, 0x4dde, [0xa5, 0xa1, 0x60, 0xf8, 0x2a, 0x20, 0xae, 0xf7]);
    const SAVE_DIALOG: Guid = guid(0xc0b4_e2f3, 0xba21, 0x4773, [0x8d, 0xba, 0x33, 0x5e, 0xc9, 0x46, 0xeb, 0x8b]);
    const GLOBAL_OPTIONS: Guid = guid(0x34b, 0, 0, SYSTEM);
    const AUTOMATION: Guid = guid(0xff48_dba4, 0x60ef, 0x4201, [0xaa, 0x87, 0x54, 0x10, 0x3e, 0xef, 0x59, 0x4e]);
    const TABLE_FOR_ALL: Guid = guid(0x323, 0, 0, SYSTEM);
    const TASKS: Guid = guid(0x0f87_369f, 0xa4e5, 0x4cfc, [0xbd, 0x3e, 0x73, 0xe6, 0x15, 0x45, 0x72, 0xdd]);
    const SHELL_LINK: Guid = guid(0x2_1401, 0, 0, SYSTEM);
    const DEFAULTS: Guid = guid(0x5912_09c7, 0x767b, 0x42b2, [0x9f, 0xba, 0x44, 0xee, 0x46, 0x15, 0xf2, 0xc7]);
    const SOUND_DEVICES: Guid = guid(0xbcde_0395, 0xe52f, 0x467c, [0x8e, 0x3d, 0xc4, 0x57, 0x92, 0x91, 0x69, 0x2e]);
    const DIRECT_SOUND: Guid = guid(0x47d4_d946, 0x62e8, 0x11cf, [0x93, 0xbc, 0x44, 0x45, 0x53, 0x54, 0, 0]);
    const DIRECT_SOUND_8: Guid = guid(0x3901_cc3f, 0x84b5, 0x4fa4, [0xba, 0x35, 0xaa, 0x81, 0x72, 0xb8, 0xa0, 0x9b]);
    // Textdienste: Verwalter, Sprachen, Gruppen und Aussehen
    const TEXT_THREADS: Guid = guid(0x529a_9e6b, 0x6587, 0x4f23, [0xab, 0x9e, 0x9c, 0x7d, 0x68, 0x3e, 0x3c, 0x50]);
    const TEXT_PROFILES: Guid = guid(0x33c5_3a50, 0xf456, 0x4884, [0xb0, 0x49, 0x85, 0xfd, 0x64, 0x3e, 0xcf, 0xed]);
    const TEXT_CATEGORIES: Guid = guid(0xa4b5_44a1, 0x438d, 0x4b41, [0x93, 0x25, 0x86, 0x95, 0x23, 0xe2, 0xd6, 0xc7]);
    const TEXT_LOOKS: Guid = guid(0x3ce7_4de4, 0x53d3, 0x4d74, [0x8b, 0x83, 0x43, 0x1b, 0x38, 0x28, 0xba, 0x53]);
    const IMAGING: Guid = guid(0xcaca_f262, 0x9370, 0x4615, [0xa1, 0x3b, 0x9f, 0x55, 0x39, 0xda, 0x4c, 0x0a]);
    const IMAGING_2: Guid = guid(0x317d_06e8, 0x5f24, 0x433d, [0xbd, 0xf7, 0x79, 0xce, 0x68, 0xd8, 0xab, 0xc2]);
    if let Some(new) = xml_version(class) {
        return Some(if new { |interface, result| unsafe { xml(6, interface, result) } } else { |interface, result| unsafe { xml(3, interface, result) } });
    }
    match *class {
        SHELL_LINK => Some(|interface, result| unsafe { shell(c"NyuShellLink", interface, result) }),
        DEFAULTS => Some(|interface, result| unsafe { shell(c"SHCreateAssociationRegistration", interface, result) }),
        SOUND_DEVICES => Some(|interface, result| unsafe { sound(interface, result) }),
        DIRECT_SOUND => Some(|interface, result| unsafe { direct_sound(0, interface, result) }),
        DIRECT_SOUND_8 => Some(|interface, result| unsafe { direct_sound(1, interface, result) }),
        IMAGING | IMAGING_2 => Some(|interface, result| unsafe { imaging(interface, result) }),
        TASKS => Some(|interface, result| unsafe { task_service(interface, result) }),
        OPEN_DIALOG => Some(|interface, result| unsafe { dialog(0, interface, result) }),
        SAVE_DIALOG => Some(|interface, result| unsafe { dialog(1, interface, result) }),
        GLOBAL_OPTIONS => Some(|interface, result| unsafe { options::object(interface, result) }),
        AUTOMATION => Some(|interface, result| unsafe { automation::object(interface, result) }),
        TEXT_THREADS => Some(|interface, result| unsafe { typing(&TEXT_THREADS, interface, result) }),
        TEXT_PROFILES => Some(|interface, result| unsafe { typing(&TEXT_PROFILES, interface, result) }),
        TEXT_CATEGORIES => Some(|interface, result| unsafe { typing(&TEXT_CATEGORIES, interface, result) }),
        TEXT_LOOKS => Some(|interface, result| unsafe { typing(&TEXT_LOOKS, interface, result) }),
        TABLE_FOR_ALL => Some(|interface, result| unsafe { passing::shared_table(interface, result) }),
        _ => None,
    }
}
/// Klassen für XML-Dokumente. Einige gibt es doppelt, die zweite war für mehrere Threads gedacht. `true`: MSXML 6
fn xml_version(class: &Guid) -> Option<bool> {
    const PLAIN: [u8; 8] = [0xb2, 0x0e, 0, 0xc0, 0x4f, 0x98, 0x3e, 0x60];
    const THIRD: [u8; 8] = [0xb3, 0x2e, 0, 0xc0, 0x4f, 0x99, 0x0b, 0xb4];
    const SECOND: [u8; 8] = [0x89, 0xb9, 0, 0, 0xf8, 0x1f, 0xe2, 0x21];
    const SIXTH: [u8; 8] = [0xa6, 0x5f, 0, 0x40, 0x96, 0x32, 0x51, 0xe5];
    let old = [guid(0x2933_bf90, 0x7b36, 0x11d2, PLAIN), guid(0x2933_bf91, 0x7b36, 0x11d2, PLAIN), guid(0xf6d9_0f11, 0x9c73, 0x11d3, THIRD), guid(0xf6d9_0f12, 0x9c73, 0x11d3, THIRD),
        guid(0xf507_8f1b, 0xc551, 0x11d3, SECOND), guid(0xf507_8f1c, 0xc551, 0x11d3, SECOND), guid(0xf507_8f32, 0xc551, 0x11d3, SECOND), guid(0xf507_8f33, 0xc551, 0x11d3, SECOND)];
    let new = [guid(0x88d9_6a05, 0xf192, 0x11d4, SIXTH), guid(0x88d9_6a06, 0xf192, 0x11d4, SIXTH)];
    if old.contains(class) { Some(false) } else { new.contains(class).then_some(true) }
}
/// Namen der eingebauten Klassen, sonst steht alles in der Registry.
pub fn built_in_name(name: &str) -> Option<Guid> {
    const PLAIN: [u8; 8] = [0xb2, 0x0e, 0, 0xc0, 0x4f, 0x98, 0x3e, 0x60];
    const SECOND: [u8; 8] = [0x89, 0xb9, 0, 0, 0xf8, 0x1f, 0xe2, 0x21];
    const SIXTH: [u8; 8] = [0xa6, 0x5f, 0, 0x40, 0x96, 0x32, 0x51, 0xe5];
    let name = name.to_ascii_lowercase();
    Some(match &*name {
        "microsoft.xmldom" | "microsoft.xmldom.1.0" => guid(0x2933_bf90, 0x7b36, 0x11d2, PLAIN),
        "microsoft.freethreadedxmldom" | "microsoft.freethreadedxmldom.1.0" => guid(0x2933_bf91, 0x7b36, 0x11d2, PLAIN),
        "msxml2.domdocument" => guid(0xf6d9_0f11, 0x9c73, 0x11d3, [0xb3, 0x2e, 0, 0xc0, 0x4f, 0x99, 0x0b, 0xb4]),
        "msxml2.freethreadeddomdocument" => guid(0xf6d9_0f12, 0x9c73, 0x11d3, [0xb3, 0x2e, 0, 0xc0, 0x4f, 0x99, 0x0b, 0xb4]),
        "msxml2.domdocument.3.0" => guid(0xf507_8f32, 0xc551, 0x11d3, SECOND),
        "msxml2.freethreadeddomdocument.3.0" => guid(0xf507_8f33, 0xc551, 0x11d3, SECOND),
        "msxml2.domdocument.6.0" => guid(0x88d9_6a05, 0xf192, 0x11d4, SIXTH),
        "msxml2.freethreadeddomdocument.6.0" => guid(0x88d9_6a06, 0xf192, 0x11d4, SIXTH),
        _ => return None,
    })
}
unsafe fn xml(version: u32, interface: *const Guid, result: *mut u64) -> u32 {
    let make = GetProcAddress(LoadLibraryW(zero("msxml3.dll").as_ptr()), c"NyuXmlDocument".as_ptr().cast());
    if make == 0 {
        return CLASS_NOT_REGISTERED;
    }
    bridge::call!(make; unsafe extern "system" fn(u32, *const Guid, *mut u64) -> u32; version, interface, result)
}
unsafe fn imaging(interface: *const Guid, result: *mut u64) -> u32 {
    let make = GetProcAddress(LoadLibraryW(zero("windowscodecs.dll").as_ptr()), c"NyuImagingFactory".as_ptr().cast());
    if make == 0 {
        return CLASS_NOT_REGISTERED;
    }
    bridge::call!(make; unsafe extern "system" fn(*const Guid, *mut u64) -> u32; interface, result)
}
unsafe fn shell(name: &core::ffi::CStr, interface: *const Guid, result: *mut u64) -> u32 {
    let make = GetProcAddress(LoadLibraryW(zero("shell32.dll").as_ptr()), name.as_ptr().cast());
    if make == 0 {
        return CLASS_NOT_REGISTERED;
    }
    bridge::call!(make; unsafe extern "system" fn(*const Guid, *mut u64) -> u32; interface, result)
}
unsafe fn task_service(interface: *const Guid, result: *mut u64) -> u32 {
    let make = GetProcAddress(LoadLibraryW(zero("taskschd.dll").as_ptr()), c"NyuTaskService".as_ptr().cast());
    if make == 0 {
        return CLASS_NOT_REGISTERED;
    }
    bridge::call!(make; unsafe extern "system" fn(*const Guid, *mut u64) -> u32; interface, result)
}
unsafe fn typing(class: &Guid, interface: *const Guid, result: *mut u64) -> u32 {
    let make = GetProcAddress(LoadLibraryW(zero("msctf.dll").as_ptr()), c"NyuTextServices".as_ptr().cast());
    if make == 0 {
        return CLASS_NOT_REGISTERED;
    }
    bridge::call!(make; unsafe extern "system" fn(*const Guid, *const Guid, *mut u64) -> u32; class, interface, result)
}
unsafe fn sound(interface: *const Guid, result: *mut u64) -> u32 {
    let make = GetProcAddress(LoadLibraryW(zero("mmdevapi.dll").as_ptr()), c"NyuSoundDevices".as_ptr().cast());
    if make == 0 {
        return CLASS_NOT_REGISTERED;
    }
    bridge::call!(make; unsafe extern "system" fn(*const Guid, *mut u64) -> u32; interface, result)
}
unsafe fn direct_sound(newer: i32, interface: *const Guid, result: *mut u64) -> u32 {
    let make = GetProcAddress(LoadLibraryW(zero("dsound.dll").as_ptr()), c"NyuDirectSound".as_ptr().cast());
    if make == 0 {
        return CLASS_NOT_REGISTERED;
    }
    bridge::call!(make; unsafe extern "system" fn(i32, *const Guid, *mut u64) -> u32; newer, interface, result)
}
unsafe fn dialog(save: i32, interface: *const Guid, result: *mut u64) -> u32 {
    let make = GetProcAddress(LoadLibraryW(zero("comdlg32.dll").as_ptr()), c"NyuFileDialog".as_ptr().cast());
    if make == 0 {
        return CLASS_NOT_REGISTERED;
    }
    bridge::call!(make; unsafe extern "system" fn(i32, *const Guid, *mut u64) -> u32; save, interface, result)
}
#[bridge::callback]
unsafe extern "system" fn factory_query(this: *mut Factory, kind: *const Guid, result: *mut u64) -> u32 {
    if result.is_null() {
        return com::NULL_POINTER;
    }
    let known = [UNKNOWN, FACTORY].contains(&*kind);
    result.write(if known { this as u64 } else { 0 });
    if !known {
        return NO_INTERFACE;
    }
    factory_hold(this);
    OK
}
unsafe extern "system" fn factory_hold(this: *mut Factory) -> u32 {
    (*this).count.fetch_add(1, SeqCst) + 1
}
unsafe extern "system" fn factory_release(this: *mut Factory) -> u32 {
    let left = drop_count(&(*this).count);
    if left == 0 {
        drop(Box::from_raw(this));
    }
    left
}
#[bridge::callback]
unsafe extern "system" fn factory_create(this: *mut Factory, outer: u64, kind: *const Guid, result: *mut u64) -> u32 {
    if result.is_null() {
        return com::NULL_POINTER;
    }
    result.write(0);
    if outer != 0 { NO_AGGREGATION } else { ((*this).make)(kind, result) }
}
unsafe extern "system" fn factory_lock(_this: *mut Factory, _on: i32) -> u32 {
    OK // ole32 bleibt ohnehin geladen
}

/// So viele Gründe hat ein Programm, für andere weiterzulaufen.
static REASONS: AtomicU32 = AtomicU32::new(0);
#[bridge::export]
pub extern "system" fn CoAddRefServerProcess() -> u32 {
    REASONS.fetch_add(1, SeqCst) + 1
}
#[bridge::export]
pub unsafe extern "system" fn CoReleaseServerProcess() -> u32 {
    let left = REASONS.fetch_sub(1, SeqCst) - 1;
    if left == 0 {
        CoSuspendClassObjects();
    }
    left
}

/// Der Speicher von COM als Objekt (`IMalloc`)
#[repr(transparent)]
struct Memory(&'static Table<9>);
static MEMORY: Memory = Memory(&MEMORY_TABLE);
static MEMORY_TABLE: Table<9> = Table([memory_query as *const (), memory_count as *const (), memory_count as *const (),
    memory_get as *const (), memory_change as *const (), memory_free as *const (), memory_size as *const (), memory_own as *const (),
    memory_tidy as *const ()]);
#[bridge::export]
pub unsafe extern "system" fn CoGetMalloc(context: u32, result: *mut u64) -> u32 {
    if result.is_null() {
        return INVALID_ARGUMENT;
    }
    result.write(if context == 1 { &raw const MEMORY as u64 } else { 0 });
    if context == 1 { OK } else { INVALID_ARGUMENT }
}
#[bridge::callback]
unsafe extern "system" fn memory_query(this: u64, kind: *const Guid, result: *mut u64) -> u32 {
    let known = [UNKNOWN, guid(2, 0, 0, SYSTEM)].contains(&*kind);
    result.write(if known { this } else { 0 });
    if known { OK } else { NO_INTERFACE }
}
#[bridge::callback]
extern "system" fn memory_count(_this: u64) -> u32 {
    1
}
#[bridge::callback]
unsafe extern "system" fn memory_get(_this: u64, size: usize) -> *mut u8 {
    CoTaskMemAlloc(size)
}
#[bridge::callback]
unsafe extern "system" fn memory_change(_this: u64, block: *mut u8, size: usize) -> *mut u8 {
    CoTaskMemRealloc(block, size)
}
#[bridge::callback]
unsafe extern "system" fn memory_free(_this: u64, block: *mut u8) {
    CoTaskMemFree(block);
}
#[bridge::callback]
unsafe extern "system" fn memory_size(_this: u64, block: *mut u8) -> usize {
    if block.is_null() { usize::MAX } else { RtlSizeHeap(client::heap(), 0, block) }
}
#[bridge::callback]
extern "system" fn memory_own(_this: u64, block: *mut u8) -> i32 {
    if block.is_null() { -1 } else { 1 }
}
#[bridge::callback]
extern "system" fn memory_tidy(_this: u64) {}

/// Sagt einem Objekt, ob es in einem anderen steckt (`IRunnableObject`). Wer davon nichts weiß, dem ist es gleich.
#[bridge::export]
pub unsafe extern "system" fn OleSetContainedObject(object: u64, contained: i32) -> u32 {
    if object == 0 {
        return INVALID_ARGUMENT;
    }
    let mut runner = 0;
    if com::query(object, &guid(0x126, 0, 0, SYSTEM), &mut runner) as i32 >= 0 && runner != 0 {
        let status = method::<unsafe extern "system" fn(nt::Word, i32) -> u32>(runner, 7)(runner as nt::Word, contained);
        release(runner);
        return status;
    }
    OK
}
/// Startet ein eingebettetes Objekt, wenn es das überhaupt braucht (`IRunnableObject`).
#[bridge::export]
pub unsafe extern "system" fn OleRun(object: u64) -> u32 {
    if object == 0 {
        return INVALID_ARGUMENT;
    }
    let mut runner = 0;
    if com::query(object, &guid(0x126, 0, 0, SYSTEM), &mut runner) as i32 >= 0 && runner != 0 {
        let answer = method::<unsafe extern "system" fn(nt::Word, nt::Word) -> u32>(runner, 4)(runner as nt::Word, 0);
        release(runner);
        return answer;
    }
    OK
}
#[bridge::export]
pub unsafe extern "system" fn CoLockObjectExternal(object: u64, lock: i32, _last: i32) -> u32 {
    if object == 0 {
        return INVALID_ARGUMENT;
    }
    if lock != 0 { hold(object) } else { release(object) }
    OK
}
#[bridge::export]
pub unsafe extern "system" fn CoDisconnectObject(object: u64, _reserved: u32) -> u32 {
    if object == 0 {
        return INVALID_ARGUMENT;
    }
    remote::disconnect(object);
    OK
}
#[bridge::export]
pub unsafe extern "system" fn CoGetCurrentProcess() -> u32 {
    GetCurrentProcessId()
}
/// Herein kommt ohnehin nur dasselbe Konto mit denselben Rechten, dazu Administratoren und Dienste untereinander. Strenger geht es nicht, und lockerer lassen wir niemanden einstellen.
#[bridge::export]
pub unsafe extern "system" fn CoInitializeSecurity(_descriptor: u64, _count: i32, _services: u64, _reserved: u64, _level: u32, _acting: u32,
    _list: u64, _more: u32, _reserved2: u64) -> u32 {
    if home().is_some() { OK } else { NOT_INITIALIZED }
}
/// Während eines Aufrufs gäbe es hier ein Objekt mit Auskünften über den Aufrufer. Das haben wir nicht, `CoImpersonateClient` sagt dasselbe.
#[bridge::export]
pub unsafe extern "system" fn CoGetCallContext(kind: *const Guid, result: *mut u64) -> u32 {
    const NO_CALL: u32 = 0x8001_0117;
    if result.is_null() {
        return INVALID_ARGUMENT;
    }
    result.cast::<nt::Word>().write(0);
    if remote::is_called() { remote::context(kind, result) } else { NO_CALL }
}
/// Leitungen bleiben auf diesem Rechner, und der Kernel sagt beiden Seiten, mit wem sie reden. Mehr Sicherheit kann niemand bestellen.
#[bridge::export]
pub unsafe extern "system" fn CoSetProxyBlanket(proxy: u64, _login: u32, _rights: u32, _name: *const u16, _level: u32, _acting: u32, _who: u64, _more: u32) -> u32 {
    const NO_INTERFACE: u32 = 0x8000_4002;
    match proxy {
        0 => INVALID_ARGUMENT,
        _ if remote::is_proxy(proxy) => OK,
        _ => NO_INTERFACE,
    }
}
/// Beim Anmelden und Abmelden zusehen lassen wir niemanden.
#[bridge::export]
pub unsafe extern "system" fn CoRegisterInitializeSpy(_spy: u64, cookie: *mut [u32; 2]) -> u32 {
    if !cookie.is_null() {
        cookie.write_unaligned([0; 2]);
    }
    com::NOT_IMPLEMENTED
}
#[bridge::export]
pub extern "system" fn CoRevokeInitializeSpy(_cookie: nt::Values<2>) -> u32 {
    INVALID_ARGUMENT
}
/// Nur während eines Aufrufs aus einem anderen Programm: Der Thread zeigt sich als der Aufrufer.
#[bridge::export]
pub unsafe extern "system" fn CoImpersonateClient(_: nt::Values<0>) -> u32 {
    remote::impersonate()
}
#[bridge::export]
pub unsafe extern "system" fn CoRevertToSelf(_: nt::Values<0>) -> u32 {
    remote::revert()
}
#[bridge::export]
pub extern "system" fn CoRegisterPSClsid(_: nt::Values<2>) -> u32 {
    com::NOT_IMPLEMENTED
}
#[bridge::export]
pub extern "system" fn OleLockRunning(_: nt::Values<3>) -> u32 {
    com::NOT_IMPLEMENTED
}
/// Namen wie `Elevation:Administrator!new:…` versteht noch niemand.
#[bridge::export]
pub unsafe extern "system" fn CoGetObject(_name: *const u16, _options: u64, _kind: *const Guid, result: *mut u64) -> u32 {
    if result.is_null() {
        return INVALID_ARGUMENT;
    }
    result.cast::<nt::Word>().write(0);
    com::NOT_IMPLEMENTED
}
/// Womit sich später in diesem Thread etwas aufrufen ließe. Das gibt es noch nicht.
#[bridge::export]
pub unsafe extern "system" fn CoGetObjectContext(_kind: *const Guid, result: *mut nt::Word) -> u32 {
    if result.is_null() {
        return INVALID_ARGUMENT;
    }
    result.write(0);
    if home().is_none() { NOT_INITIALIZED } else { com::NO_INTERFACE }
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn RaiseFailFastException(record: *const u32, context: u64, flags: u32);
}
/// Beendet das Programm mit diesem Fehler.
#[bridge::export]
pub unsafe extern "system" fn RoFailFastWithErrorContext(error: u32) {
    RaiseFailFastException(&error, 0, 0);
}
type Move = unsafe extern "system" fn(nt::Word, *mut Guid, u32, *mut u32) -> u32;
unsafe fn class_through(stream: u64, class: *mut Guid, method: usize, short: u32) -> u32 {
    if stream == 0 || class.is_null() {
        return INVALID_ARGUMENT;
    }
    let mut done = 0;
    match com::method::<Move>(stream, method)(stream as nt::Word, class, 16, &mut done) {
        error if error >> 31 != 0 => error,
        _ if done != 16 => short,
        _ => OK,
    }
}
#[bridge::export]
pub unsafe extern "system" fn ReadClassStm(stream: u64, class: *mut Guid) -> u32 {
    class_through(stream, class, 3, 0x8003_001e) // STG_E_READFAULT
}
#[bridge::export]
pub unsafe extern "system" fn WriteClassStm(stream: u64, class: *const Guid) -> u32 {
    class_through(stream, class.cast_mut(), 4, 0x8003_001d) // STG_E_WRITEFAULT
}
/// Erst die Klasse, dann was das Objekt selbst schreibt
#[bridge::export]
pub unsafe extern "system" fn OleSaveToStream(object: u64, stream: u64) -> u32 {
    if object == 0 || stream == 0 {
        return INVALID_ARGUMENT;
    }
    let mut class = guid(0, 0, 0, [0; 8]);
    let status = com::method::<unsafe extern "system" fn(nt::Word, *mut Guid) -> u32>(object, 3)(object as nt::Word, &mut class);
    if status >> 31 != 0 {
        return status;
    }
    match WriteClassStm(stream, &class) {
        OK => com::method::<unsafe extern "system" fn(nt::Word, nt::Word, i32) -> u32>(object, 6)(object as nt::Word, stream as nt::Word, 1),
        error => error,
    }
}
