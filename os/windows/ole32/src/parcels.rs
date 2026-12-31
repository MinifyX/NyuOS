// SPDX-License-Identifier: GPL-2.0-or-later
//! `Windows.Management.Deployment.PackageManager`: Setups sehen damit nach, ob ein Paket installiert ist, meist um es wegzuräumen.
//!
//! Gesucht wird in dem Ordner, in den NyuOS Pakete installiert. Ist keins da, kommt eine leere Liste. Ein gefundenes Paket kann NyuOS noch
//! nicht als Objekt beschreiben, dann sagt die Suche das, statt es zu verschweigen. Installieren und Entfernen geht auf diesem Weg noch nicht.
use crate::{classes::elevated, object::{inspectable, keep, Class, Face, Head, SOURCE_TABLE, WEAK_SOURCE}, runtime::{text, Header}, *};
use alloc::{boxed::Box, string::String};
use client::Found;
use com::{refuse, Table, NOT_IMPLEMENTED, NULL_POINTER, OK};
use nt::Word;

const FACTORY: Guid = guid(0x35, 0, 0, SYSTEM);
const MANAGER: Guid = guid(0x9a7d_4b65, 0x5e8f, 0x4fc7, [0xa2, 0xe5, 0x7f, 0x69, 0x25, 0xcb, 0x8b, 0x53]);
const MANAGER_2: Guid = guid(0xf7aa_d08d, 0x0840, 0x46f2, [0xb5, 0xd8, 0xca, 0xd4, 0x76, 0x93, 0xa0, 0x95]);
const MANAGER_3: Guid = guid(0xdaad_9948, 0x36f1, 0x41a7, [0x91, 0x88, 0xbc, 0x26, 0x3e, 0x0d, 0xcb, 0x72]);
const MANAGER_5: Guid = guid(0x711f_3117, 0x1afd, 0x4313, [0x97, 0x8c, 0x9b, 0xb6, 0xe1, 0xb8, 0x64, 0xa7]);
const MANAGER_6: Guid = guid(0x0847_e909, 0x53cd, 0x4e4f, [0x83, 0x2e, 0x57, 0xd1, 0x80, 0xf6, 0xe4, 0x47]);
const MANAGER_8: Guid = guid(0xb857_5330, 0x1298, 0x4ee2, [0x80, 0xee, 0x7f, 0x65, 0x9c, 0x5d, 0x27, 0x82]);
const MANAGER_9: Guid = guid(0x1aa7_9035, 0xcc71, 0x4b2e, [0x80, 0xa6, 0xc7, 0x04, 0x1d, 0x85, 0x79, 0xa7]);
/// `IVector`, `IVectorView`, `IIterable` und `IIterator` für Pakete
const LIST: Guid = guid(0xd1bb_509e, 0x6989, 0x5c69, [0xb1, 0xff, 0xd1, 0x70, 0x2f, 0xe8, 0xac, 0xa3]);
const VIEW: Guid = guid(0x0263_c4d4, 0x195c, 0x5dc5, [0xa7, 0xca, 0x68, 0x06, 0xce, 0xca, 0x42, 0x0b]);
const ITEMS: Guid = guid(0x69ad_6aa7, 0x0c49, 0x5f27, [0xa5, 0xeb, 0xef, 0x4d, 0x59, 0x46, 0x7b, 0x6d]);
const EACH: Guid = guid(0x0217_f069, 0x025c, 0x5ee6, [0xa8, 0x7f, 0xe7, 0x82, 0xe3, 0xb6, 0x23, 0xae]);

const DENIED: u32 = 0x8007_0005;
const NO_USER: u32 = 0x8007_0539; // ERROR_INVALID_SID
const BOUNDS: u32 = 0x8000_000b; // E_BOUNDS
/// Dorthin installiert der Kernel, jedes Paket in einen Ordner mit seinem vollen Namen.
const FOLDER: &str = r"C:\Programme\WindowsApps";

static FACTORY_TABLE: Table<7> = inspectable!(activate);
static FACTORY_CLASS: Class = Class { name: "", kinds: &[(FACTORY, 0)], modern: true, free: keep };
static MAKER: Head = Head::new(&FACTORY_CLASS, [(&raw const FACTORY_TABLE).cast()]);
pub fn factory() -> u64 {
    MAKER.lend()
}

// `refuse` nennt die Anzahl der Werte samt Objekt, mit 32 Bit räumt die Methode sie weg.
static TABLE: Table<22> = inspectable!(refuse::<5>, refuse::<5>, refuse::<3>, refuse::<4>, refuse::<5>, all, all_of_user, by_name, by_name_of_user, refuse::<3>, refuse::<3>,
    by_full, refuse::<4>, by_family, by_family_of_user, by_full_of_user);
static TABLE_2: Table<16> = inspectable!(refuse::<4>, refuse::<5>, refuse::<5>, all_kinds, all_kinds_of_user, by_name_kinds, by_name_kinds_of_user, by_family_kinds, by_family_kinds_of_user,
    refuse::<3>);
static TABLE_3: Table<21> = inspectable!(refuse::<3>, refuse::<6>, refuse::<3>, refuse::<6>, refuse::<3>, refuse::<2>, refuse::<2>, refuse::<5>, refuse::<3>, refuse::<2>, refuse::<3>,
    refuse::<3>, refuse::<3>, refuse::<6>, refuse::<4>);
static TABLE_5: Table<10> = inspectable!(refuse::<8>, refuse::<8>, refuse::<7>, refuse::<2>);
static TABLE_6: Table<12> = inspectable!(refuse::<3>, refuse::<5>, refuse::<5>, refuse::<9>, refuse::<9>, refuse::<7>);
static TABLE_8: Table<7> = inspectable!(refuse::<3>);
static TABLE_9: Table<13> = inspectable!(provisioned, refuse::<4>, refuse::<4>, refuse::<4>, refuse::<4>, refuse::<3>, refuse::<3>);
static CLASS: Class = Class { name: "Windows.Management.Deployment.PackageManager",
    kinds: &[(MANAGER, 0), (WEAK_SOURCE, 1), (MANAGER_2, 2), (MANAGER_3, 3), (MANAGER_5, 4), (MANAGER_6, 5), (MANAGER_8, 6), (MANAGER_9, 7)], modern: true, free };

static LIST_TABLE: Table<18> = inspectable!(get_at, size, get_view, index_of, refuse::<3>, refuse::<3>, remove_at, refuse::<2>, remove_last, clear, get_many, refuse::<3>);
static VIEW_TABLE: Table<10> = inspectable!(get_at, size, index_of, get_many);
static ITEMS_TABLE: Table<7> = inspectable!(items);
static EACH_TABLE: Table<10> = inspectable!(current, has_current, has_current_after, next_many);
macro_rules! name {
    ($kind:literal) => { concat!("Windows.Foundation.Collections.", $kind, "`1<Windows.ApplicationModel.Package>") };
}
static LIST_CLASS: Class = Class { name: name!("IVector"), kinds: &[(LIST, 0), (ITEMS, 1), (WEAK_SOURCE, 2)], modern: true, free };
static VIEW_CLASS: Class = Class { name: name!("IVectorView"), kinds: &[(VIEW, 0), (ITEMS, 1), (WEAK_SOURCE, 2)], modern: true, free };
static EACH_CLASS: Class = Class { name: name!("IIterator"), kinds: &[(EACH, 0), (WEAK_SOURCE, 1)], modern: true, free };

unsafe fn free(head: *mut Head) {
    drop(Box::from_raw(head));
}
fn table<const N: usize>(table: &'static Table<N>) -> *const () {
    (&raw const *table).cast()
}
/// Legt ein Objekt an und gibt seine Schnittstelle `at` weiter.
unsafe fn give<const N: usize>(class: &'static Class, tables: [*const (); N], at: usize, result: *mut Word) -> u32 {
    result.write(Box::leak(Box::new(Head::new(class, tables))).face(at) as Word);
    OK
}
unsafe extern "system" fn activate(_this: *const Face, result: *mut Word) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    give(&CLASS, [table(&TABLE), table(&SOURCE_TABLE), table(&TABLE_2), table(&TABLE_3), table(&TABLE_5), table(&TABLE_6), table(&TABLE_8), table(&TABLE_9)], 0, result)
}
/// Leer ist jede Liste, die es hier gibt.
unsafe fn give_list(at: usize, result: *mut Word) -> u32 {
    give(&LIST_CLASS, [table(&LIST_TABLE), table(&ITEMS_TABLE), table(&SOURCE_TABLE)], at, result)
}

/// Gibt es einen Ordner, dessen Name passt?
unsafe fn exists(fits: impl Fn(&str) -> bool) -> bool {
    let pattern = classes::zero(&alloc::format!(r"{FOLDER}\*"));
    let mut found = Found::EMPTY;
    let search = FindFirstFileW(pattern.as_ptr(), &mut found);
    if search == u64::MAX {
        return false;
    }
    let mut there = false;
    while !there {
        there = found.is_folder() && fits(&String::from_utf16_lossy(found.name()));
        if FindNextFileW(search, &mut found) == 0 {
            break;
        }
    }
    FindClose(search);
    there
}
/// `Name_1.2.3.4_x64_Zusatz_Herausgeber`: Name und Herausgeber
fn parts(full: &str) -> Option<(&str, &str)> {
    (full.matches('_').count() == 4).then(|| Some((full.split_once('_')?.0, full.rsplit_once('_')?.1)))?
}
unsafe fn search(result: *mut Word, fits: impl Fn(&str, &str) -> bool) -> u32 {
    if exists(|full| parts(full).is_some_and(|(name, publisher)| fits(name, publisher))) { NOT_IMPLEMENTED } else { give_list(1, result) }
}
/// Darf man nach den Paketen dieses Benutzers fragen? Ohne Angabe ist es der eigene, nach anderen fragt nur ein Administrator.
unsafe fn allowed(user: *const Header) -> u32 {
    let user = String::from_utf16_lossy(text(user));
    if user.is_empty() || elevated() && user.starts_with("S-1-") { OK } else if user.starts_with("S-1-") { DENIED } else { NO_USER }
}
/// Nach den Paketen aller fragt nur ein Administrator.
unsafe fn everyone() -> u32 {
    if elevated() { OK } else { DENIED }
}
unsafe fn find_all(may: u32, result: *mut Word) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    if may == OK { search(result, |_, _| true) } else { may }
}
unsafe fn find_family(may: u32, family: *const Header, result: *mut Word) -> u32 {
    let family = String::from_utf16_lossy(text(family));
    if result.is_null() {
        return NULL_POINTER;
    }
    if family.is_empty() {
        return INVALID_ARGUMENT;
    }
    if may != OK {
        return may;
    }
    search(result, |name, publisher| family.rsplit_once('_').is_some_and(|wanted| name.eq_ignore_ascii_case(wanted.0) && publisher.eq_ignore_ascii_case(wanted.1)))
}
/// Der Herausgeber steht hier wie im Zertifikat, im Ordner nur seine Prüfsumme. Schon der Name entscheidet, ob es etwas zu sagen gäbe.
unsafe fn find_name(may: u32, name: *const Header, publisher: *const Header, result: *mut Word) -> u32 {
    let wanted = String::from_utf16_lossy(text(name));
    if result.is_null() {
        return NULL_POINTER;
    }
    if wanted.is_empty() || text(publisher).is_empty() {
        return INVALID_ARGUMENT;
    }
    if may == OK { search(result, |name, _| name.eq_ignore_ascii_case(&wanted)) } else { may }
}
/// Ein einzelnes Paket. Gibt es das nicht, ist das kein Fehler.
unsafe fn find_full(may: u32, full: *const Header, result: *mut Word) -> u32 {
    let wanted = String::from_utf16_lossy(text(full));
    if result.is_null() {
        return NULL_POINTER;
    }
    if wanted.is_empty() {
        return INVALID_ARGUMENT;
    }
    if may != OK {
        return may;
    }
    if exists(|full| full.eq_ignore_ascii_case(&wanted)) {
        return NOT_IMPLEMENTED;
    }
    result.write(0);
    OK
}

// `IPackageManager`
unsafe extern "system" fn all(_this: *const Face, result: *mut Word) -> u32 {
    find_all(everyone(), result)
}
unsafe extern "system" fn all_of_user(_this: *const Face, user: *const Header, result: *mut Word) -> u32 {
    find_all(allowed(user), result)
}
unsafe extern "system" fn by_name(_this: *const Face, name: *const Header, publisher: *const Header, result: *mut Word) -> u32 {
    find_name(everyone(), name, publisher, result)
}
unsafe extern "system" fn by_name_of_user(_this: *const Face, user: *const Header, name: *const Header, publisher: *const Header, result: *mut Word) -> u32 {
    find_name(allowed(user), name, publisher, result)
}
unsafe extern "system" fn by_full(_this: *const Face, full: *const Header, result: *mut Word) -> u32 {
    find_full(everyone(), full, result)
}
unsafe extern "system" fn by_full_of_user(_this: *const Face, user: *const Header, full: *const Header, result: *mut Word) -> u32 {
    find_full(allowed(user), full, result)
}
unsafe extern "system" fn by_family(_this: *const Face, family: *const Header, result: *mut Word) -> u32 {
    find_family(everyone(), family, result)
}
unsafe extern "system" fn by_family_of_user(_this: *const Face, user: *const Header, family: *const Header, result: *mut Word) -> u32 {
    find_family(allowed(user), family, result)
}
// `IPackageManager2`: dasselbe, nur bestimmte Arten. Passt eins zum Namen, bleibt offen, ob auch zur Art.
unsafe extern "system" fn all_kinds(_this: *const Face, _kinds: u32, result: *mut Word) -> u32 {
    find_all(everyone(), result)
}
unsafe extern "system" fn all_kinds_of_user(_this: *const Face, user: *const Header, _kinds: u32, result: *mut Word) -> u32 {
    find_all(allowed(user), result)
}
unsafe extern "system" fn by_name_kinds(_this: *const Face, name: *const Header, publisher: *const Header, _kinds: u32, result: *mut Word) -> u32 {
    find_name(everyone(), name, publisher, result)
}
unsafe extern "system" fn by_name_kinds_of_user(_this: *const Face, user: *const Header, name: *const Header, publisher: *const Header, _kinds: u32, result: *mut Word) -> u32 {
    find_name(allowed(user), name, publisher, result)
}
unsafe extern "system" fn by_family_kinds(_this: *const Face, family: *const Header, _kinds: u32, result: *mut Word) -> u32 {
    find_family(everyone(), family, result)
}
unsafe extern "system" fn by_family_kinds_of_user(_this: *const Face, user: *const Header, family: *const Header, _kinds: u32, result: *mut Word) -> u32 {
    find_family(allowed(user), family, result)
}
/// `IPackageManager9`: Pakete, die jeder neue Benutzer gleich mitbekommt. So etwas hat NyuOS nicht, also sind es wirklich keine.
unsafe extern "system" fn provisioned(_this: *const Face, result: *mut Word) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    if elevated() { give_list(0, result) } else { DENIED }
}

// Die leere Liste. Was bei einem Fehler im Ergebnis steht, ist gemessen.
unsafe extern "system" fn get_at(_this: *const Face, _at: u32, result: *mut Word) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(0);
    BOUNDS
}
unsafe extern "system" fn size(_this: *const Face, result: *mut u32) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(0);
    OK
}
unsafe extern "system" fn get_view(_this: *const Face, result: *mut Word) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    give(&VIEW_CLASS, [table(&VIEW_TABLE), table(&ITEMS_TABLE), table(&SOURCE_TABLE)], 0, result)
}
unsafe extern "system" fn index_of(_this: *const Face, _value: Word, at: *mut u32, found: *mut u8) -> u32 {
    if at.is_null() || found.is_null() {
        return NULL_POINTER;
    }
    at.write(0);
    found.write(0);
    OK
}
unsafe extern "system" fn remove_at(_this: *const Face, _at: u32) -> u32 {
    BOUNDS
}
unsafe extern "system" fn remove_last(_this: *const Face) -> u32 {
    BOUNDS
}
unsafe extern "system" fn clear(_this: *const Face) -> u32 {
    OK
}
unsafe extern "system" fn get_many(_this: *const Face, start: u32, _room: u32, _items: *mut Word, count: *mut u32) -> u32 {
    if count.is_null() {
        return NULL_POINTER;
    }
    count.write(0);
    if start == 0 { OK } else { BOUNDS }
}
unsafe extern "system" fn items(_this: *const Face, result: *mut Word) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    give(&EACH_CLASS, [table(&EACH_TABLE), table(&SOURCE_TABLE)], 0, result)
}
// `IIterator`
unsafe extern "system" fn current(this: *const Face, result: *mut Word) -> u32 {
    get_at(this, 0, result)
}
unsafe extern "system" fn has_current(_this: *const Face, result: *mut u8) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(0);
    OK
}
/// Weiter als bis zum Ende geht es nicht.
unsafe extern "system" fn has_current_after(this: *const Face, result: *mut u8) -> u32 {
    let answer = has_current(this, result);
    if answer == OK { BOUNDS } else { answer }
}
unsafe extern "system" fn next_many(this: *const Face, room: u32, items: *mut Word, count: *mut u32) -> u32 {
    get_many(this, 0, room, items, count)
}
