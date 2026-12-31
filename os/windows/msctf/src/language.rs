// SPDX-License-Identifier: GPL-2.0-or-later
//! Sprachen und Tastaturen (`ITfInputProcessorProfiles`), dazu Nummern für GUIDs und das Aussehen von Text beim Zusammensetzen.
//! Eingabehilfen gibt es keine. Aktiv ist immer die Tastatur, die im Schnellzugriff eingestellt ist, und umstellen darf sie kein Programm.
use crate::{faces::{Many, This, FACES}, list::List, manager::Watch, table, CANNOT_CONNECT, SOURCE};
use alloc::vec::Vec;
use client::Mutex;
use com::{guid, object::This as One, refuse, Guid, FAILED, INVALID, NO_MEMORY, OK};
use core::ptr::{null, null_mut};
use nt::{SignedWord, Word};

const PROFILES: Guid = guid(0x1f02_b6c5, 0x7842, 0x4ee6, [0x8a, 0x0b, 0x9a, 0x24, 0x18, 0x3a, 0x95, 0xca]);
const MANAGER: Guid = guid(0x71c6_e74c, 0x0f28, 0x11d8, [0xa8, 0x2a, 0, 6, 0x5b, 0x84, 0x43, 0x5c]);
const LANGUAGE_SINK: Guid = guid(0x43c9_fe15, 0xf494, 0x4c17, [0x9d, 0xe2, 0xb8, 0xa4, 0xac, 0x35, 0x0a, 0xa8]);
const LANGUAGE_LIST: Guid = guid(0x3d61_bf11, 0xac5f, 0x42c8, [0xa4, 0xcb, 0x93, 0x1b, 0xcc, 0x28, 0xc7, 0x44]);
const PROFILE_LIST: Guid = guid(0x71c6_e74d, 0x0f28, 0x11d8, [0xa8, 0x2a, 0, 6, 0x5b, 0x84, 0x43, 0x5c]);
const KEYBOARDS: Guid = guid(0x3474_5c63, 0xb2f0, 0x4784, [0x8b, 0x67, 0x5e, 0x12, 0xc8, 0x70, 0x1a, 0x31]);
const CATEGORY: Guid = guid(0xc3ac_efb5, 0xf69d, 0x4905, [0x93, 0x8f, 0xfc, 0xad, 0xcf, 0x4b, 0xe8, 0x30]);
const LOOK: Guid = guid(0x8ded_7393, 0x5db1, 0x475c, [0x9e, 0x71, 0xa3, 0x91, 0x11, 0xb0, 0xff, 0x67]);
const LOOK_LIST: Guid = guid(0x7cef_04d7, 0xcb75, 0x4e80, [0xa7, 0xab, 0x5f, 0x5b, 0xc7, 0xd3, 0x32, 0xde]);
const WM_INPUTLANGCHANGE: u32 = 0x51;

#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn GetKeyboardLayout(thread: u32) -> u64;
    fn CallNextHookEx(hook: u64, code: i32, first: u64, second: i64) -> i64;
}
#[bridge::import]
#[link(name = "ole32", kind = "raw-dylib")]
extern "system" {
    fn CoTaskMemAlloc(size: u64) -> *mut u16;
}
fn layout() -> u32 {
    unsafe { GetKeyboardLayout(0) as u32 }
}
fn language() -> u16 {
    layout() as u16
}

/// TF_INPUTPROCESSORPROFILE
#[repr(C)]
#[derive(Clone, Copy)]
struct Profile {
    /// 2 für eine gewöhnliche Tastatur
    kind: u32,
    language: u16,
    class: Guid,
    profile: [u32; 4],
    group: Guid,
    substitute: Word,
    abilities: u32,
    layout: Word,
    flags: u32,
}
const _: () = assert!(size_of::<Profile>() == if size_of::<Word>() == 8 { 88 } else { 72 });
fn active() -> Profile {
    const ACTIVE_AND_ENABLED: u32 = 3;
    Profile { kind: 2, language: language(), class: [0; 16], profile: [0; 4], group: KEYBOARDS, substitute: 0, abilities: 0, layout: layout() as Word, flags: ACTIVE_AND_ENABLED }
}

static CHANGES: Watch = Watch::new(3, read, LANGUAGE_SINK);
/// WH_GETMESSAGE: Der Kernel sagt dem aktiven Fenster, wenn der Benutzer die Tastatur umstellt.
unsafe extern "system" fn read(code: i32, first: Word, second: SignedWord) -> SignedWord {
    // MSG beginnt mit Fenster und Nachricht.
    let message = (second as *const u8).add(size_of::<Word>()).cast::<u32>();
    if code == 0 && first == 1 && message.read() == WM_INPUTLANGCHANGE {
        for sink in CHANGES.here() {
            sink.method::<unsafe extern "system" fn(*mut ()) -> u32>(4)(sink.raw());
        }
    }
    CallNextHookEx(0, code, first as u64, second as i64) as SignedWord
}

pub struct Profiles;
impl Profiles {
    pub fn new() -> Self {
        Profiles
    }
}
type Me = This<Profiles>;
impl Many for Profiles {
    const KINDS: &'static [(Guid, usize)] = &[(PROFILES, 0), (MANAGER, 1), (SOURCE, 2)];
    fn tables() -> [*const *const (); FACES] {
        [table!(Profiles, 21, [refuse::<2>, refuse::<2>, refuse::<8>, refuse::<4>, refuse::<2>, refuse::<5>, refuse::<4>, refuse::<4>, refuse::<4>, refuse::<5>, get, change, list, profiles,
            refuse::<5>, refuse::<5>, refuse::<5>, refuse::<5>]),
            table!(Profiles, 11, [refuse::<7>, refuse::<7>, refuse::<7>, keyboards, refuse::<3>, refuse::<12>, refuse::<5>, keyboard]),
            table!(Profiles, 5, [advise, unadvise]),
            null(), null(), null(), null(), null()]
    }
}
unsafe extern "system" fn get(_: Me, result: *mut u16) -> u32 {
    if result.is_null() {
        return INVALID;
    }
    result.write(language());
    OK
}
unsafe extern "system" fn change(_: Me, wanted: u16) -> u32 {
    if wanted == language() { OK } else { FAILED }
}
unsafe extern "system" fn list(_: Me, result: *mut *mut u16, count: *mut u32) -> u32 {
    if result.is_null() || count.is_null() {
        return INVALID;
    }
    let place = CoTaskMemAlloc(2);
    result.write(place);
    count.write((!place.is_null()).into());
    if place.is_null() {
        return NO_MEMORY;
    }
    place.write(language());
    OK
}
/// Eingabehilfen einer Sprache
unsafe extern "system" fn profiles(_: Me, _language: u16, result: *mut *mut ()) -> u32 {
    if result.is_null() { INVALID } else { List::empty(LANGUAGE_LIST).give(result) }
}
/// Auch Tastaturen. `0` meint alle Sprachen.
unsafe extern "system" fn keyboards(_: Me, wanted: u16, result: *mut *mut ()) -> u32 {
    if result.is_null() {
        return INVALID;
    }
    let (profile, size) = (active(), size_of::<Profile>());
    let mut data = Vec::new();
    if wanted == 0 || wanted == profile.language {
        // Zwischen den Feldern sind Lücken, sie sollen nichts verraten.
        let mut whole = core::mem::MaybeUninit::<Profile>::zeroed();
        let place = whole.as_mut_ptr();
        (*place).kind = profile.kind;
        (*place).language = profile.language;
        (*place).group = profile.group;
        (*place).layout = profile.layout;
        (*place).flags = profile.flags;
        data.extend_from_slice(core::slice::from_raw_parts(place.cast::<u8>(), size));
    }
    List::new(PROFILE_LIST, size, data).give(result)
}
unsafe extern "system" fn keyboard(_: Me, group: *const Guid, result: *mut Profile) -> u32 {
    if group.is_null() || result.is_null() {
        return INVALID;
    }
    if *group != KEYBOARDS {
        core::ptr::write_bytes(result, 0, 1);
        return INVALID;
    }
    result.write(active());
    OK
}
unsafe extern "system" fn advise(_: Me, kind: *const Guid, sink: *mut (), result: *mut u32) -> u32 {
    if kind.is_null() || sink.is_null() || result.is_null() {
        return INVALID;
    }
    if *kind != LANGUAGE_SINK {
        return CANNOT_CONNECT;
    }
    CHANGES.add(sink, result)
}
unsafe extern "system" fn unadvise(_: Me, place: u32) -> u32 {
    CHANGES.remove(place)
}

/// `ITfCategoryMgr`: Gruppen von Eingabehilfen und kurze Nummern für GUIDs. Die Nummern gelten nur im selben Programm.
pub struct Categories;
static ATOMS: Mutex<Vec<Guid>> = Mutex::new(Vec::new());
com::kind!(Categories, [CATEGORY], 17, [refuse::<4>, refuse::<4>, refuse::<3>, refuse::<3>, refuse::<5>, refuse::<5>, refuse::<3>, refuse::<3>, refuse::<4>, refuse::<3>, refuse::<3>, atom, name, same]);
unsafe extern "system" fn atom(_: One<Categories>, kind: *const Guid, result: *mut u32) -> u32 {
    if kind.is_null() || result.is_null() {
        return INVALID;
    }
    let mut atoms = ATOMS.lock();
    let at = atoms.iter().position(|known| *known == *kind).unwrap_or_else(|| {
        atoms.push(*kind);
        atoms.len() - 1
    });
    result.write(at as u32 + 1);
    OK
}
fn named(atom: u32) -> Option<Guid> {
    ATOMS.lock().get((atom as usize).checked_sub(1)?).copied()
}
unsafe extern "system" fn name(_: One<Categories>, atom: u32, result: *mut Guid) -> u32 {
    if result.is_null() {
        return INVALID;
    }
    let found = named(atom);
    result.write(found.unwrap_or_default());
    if found.is_some() { OK } else { FAILED }
}
unsafe extern "system" fn same(_: One<Categories>, atom: u32, kind: *const Guid, result: *mut i32) -> u32 {
    if kind.is_null() || result.is_null() {
        return INVALID;
    }
    result.write((named(atom) == Some(*kind)).into());
    OK
}

/// `ITfDisplayAttributeMgr`: Wie zusammengesetzter Text aussehen soll, sagen Eingabehilfen. Es gibt keine, also auch kein Aussehen.
pub struct Looks;
com::kind!(Looks, [LOOK], 6, [updated, looks, look]);
unsafe extern "system" fn updated(_: One<Looks>) -> u32 {
    OK
}
unsafe extern "system" fn looks(_: One<Looks>, result: *mut *mut ()) -> u32 {
    if result.is_null() { INVALID } else { List::empty(LOOK_LIST).give(result) }
}
unsafe extern "system" fn look(_: One<Looks>, kind: *const Guid, result: *mut *mut (), owner: *mut Guid) -> u32 {
    if kind.is_null() || result.is_null() {
        return INVALID;
    }
    result.write(null_mut());
    if !owner.is_null() {
        owner.write([0; 16]);
    }
    FAILED
}
