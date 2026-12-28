// SPDX-License-Identifier: GPL-2.0-or-later
//! Fassungen auf „A“ für Konten und Rechte, dazu die alten Registry-Funktionen für den Wert ohne Namen
use crate::{registry::*, *};
use core::ptr::{null, null_mut};

const INVALID_PARAMETER: u32 = 87;
const INSUFFICIENT_BUFFER: u32 = 122;

/// Text mit 0 am Ende oder kein Text
struct Wide(Option<Vec<u16>>);
impl Wide {
    unsafe fn new(text: *const u8) -> Self {
        Wide((!text.is_null()).then(|| wide(text).into_iter().chain([0]).collect()))
    }
    fn at(&self) -> *const u16 {
        self.0.as_ref().map_or(null(), |text| text.as_ptr())
    }
}
/// Schreibt den Text, wenn er passt. Danach steht in `size` seine Länge, sonst der nötige Platz mit der 0.
unsafe fn put(text: &[u16], target: *mut u8, size: *mut u32) -> bool {
    let bytes = narrow(text);
    let fits = !target.is_null() && size.read() as usize > bytes.len();
    size.write(bytes.len() as u32 + u32::from(!fits));
    if fits {
        core::ptr::copy_nonoverlapping(bytes.as_ptr(), target, bytes.len());
        target.add(bytes.len()).write(0);
    }
    fits
}
const ROOM: usize = 300;

#[bridge::export]
pub unsafe extern "system" fn LookupAccountSidA(_system: *const u8, wanted: *const u8, name: *mut u8, name_size: *mut u32, domain: *mut u8,
    domain_size: *mut u32, kind: *mut u32) -> i32 {
    let (mut names, mut sizes) = ([[0u16; ROOM]; 2], [ROOM as u32; 2]);
    let [first, second] = &mut names;
    let [length, room] = &mut sizes;
    let mut found = 0;
    if account::LookupAccountSidW(null(), wanted, first.as_mut_ptr(), length, second.as_mut_ptr(), room, &mut found) == 0 {
        return 0;
    }
    let fits = [put(slice(names[0].as_ptr()), name, name_size), put(slice(names[1].as_ptr()), domain, domain_size)];
    if fits == [true; 2] {
        kind.write(found);
        return 1;
    }
    // Fehlt irgendwo Platz, nennt Windows beide Längen mit der 0.
    name_size.write(narrow(slice(names[0].as_ptr())).len() as u32 + 1);
    domain_size.write(narrow(slice(names[1].as_ptr())).len() as u32 + 1);
    fail(INSUFFICIENT_BUFFER)
}
#[bridge::export]
pub unsafe extern "system" fn LookupAccountNameA(_system: *const u8, name: *const u8, result: *mut u8, size: *mut u32, domain: *mut u8,
    domain_size: *mut u32, kind: *mut u32) -> i32 {
    let (name, mut place, mut room) = (Wide::new(name), [0u16; ROOM], ROOM as u32);
    if name.0.is_none() {
        return fail(INVALID_PARAMETER);
    }
    let found = account::LookupAccountNameW(null(), name.at(), result, size, place.as_mut_ptr(), &mut room, kind);
    let short = found == 0;
    if short && client::last_error() != INSUFFICIENT_BUFFER {
        return 0;
    }
    if put(slice(place.as_ptr()), domain, domain_size) && !short { 1 } else { fail(INSUFFICIENT_BUFFER) }
}
#[bridge::export]
pub unsafe extern "system" fn LookupPrivilegeNameW(_system: *const u16, number: *const nt::Full, name: *mut u16, size: *mut u32) -> i32 {
    let Some(text) = account::privilege_name(number.cast::<u64>().read_unaligned()) else { return fail(1313) };
    let text = encode(&text);
    let fits = !name.is_null() && size.read() as usize > text.len();
    size.write(text.len() as u32 + u32::from(!fits));
    if !fits {
        return fail(INSUFFICIENT_BUFFER);
    }
    core::ptr::copy_nonoverlapping(text.as_ptr(), name, text.len());
    name.add(text.len()).write(0);
    1
}
#[bridge::export]
pub unsafe extern "system" fn LookupPrivilegeNameA(_system: *const u8, number: *const nt::Full, name: *mut u8, size: *mut u32) -> i32 {
    let Some(text) = account::privilege_name(number.cast::<u64>().read_unaligned()) else { return fail(1313) };
    if put(&encode(&text), name, size) { 1 } else { fail(INSUFFICIENT_BUFFER) }
}
#[bridge::export]
pub unsafe extern "system" fn GetFileSecurityA(name: *const u8, parts: u32, descriptor: *mut u8, length: u32, needed: *mut u32) -> i32 {
    security::GetFileSecurityW(Wide::new(name).at(), parts, descriptor, length, needed)
}
#[bridge::export]
pub unsafe extern "system" fn SetFileSecurityA(name: *const u8, parts: u32, descriptor: *const u8) -> i32 {
    security::SetFileSecurityW(Wide::new(name).at(), parts, descriptor)
}
#[bridge::export]
pub unsafe extern "system" fn GetNamedSecurityInfoA(name: *const u8, kind: u32, parts: u32, owner: *mut *const u8, group: *mut *const u8,
    access: *mut *const u8, system: *mut *const u8, whole: *mut *mut u8) -> u32 {
    if name.is_null() {
        return INVALID_PARAMETER;
    }
    lists::GetNamedSecurityInfoW(Wide::new(name).at(), kind, parts, owner, group, access, system, whole)
}
#[bridge::export]
pub unsafe extern "system" fn SetNamedSecurityInfoA(name: *const u8, kind: u32, parts: u32, owner: *const u8, group: *const u8, access: *const u8,
    system: *const u8) -> u32 {
    if name.is_null() {
        return INVALID_PARAMETER;
    }
    lists::SetNamedSecurityInfoW(Wide::new(name).at(), kind, parts, owner, group, access, system)
}
/// Bereich, zu dem ein Konto gehört: seine Kennung ohne die letzte Zahl. Fest eingebaute Konten haben keinen.
unsafe fn domain(sid: *const u8) -> Option<Vec<u8>> {
    let sid = security::bytes(sid);
    // Kennungen der Art S-1-5-21-a-b-c und dahinter höchstens eine Zahl
    (sid.len() >= 24 && sid[2..8] == [0, 0, 0, 0, 0, 5] && sid[8..12] == [21, 0, 0, 0]).then(|| {
        let mut domain = sid[..24].to_vec();
        domain[1] = 4;
        domain
    })
}
const NON_ACCOUNT_SID: u32 = 1257;
const NON_DOMAIN_SID: u32 = 1258;
#[bridge::export]
pub unsafe extern "system" fn GetWindowsAccountDomainSid(sid: *const u8, target: *mut u8, size: *mut u32) -> i32 {
    let Some(domain) = domain(sid) else { return fail(NON_ACCOUNT_SID) };
    let room = size.replace(domain.len() as u32) as usize;
    if target.is_null() || room < domain.len() {
        return fail(INSUFFICIENT_BUFFER);
    }
    core::ptr::copy_nonoverlapping(domain.as_ptr(), target, domain.len());
    1
}
#[bridge::export]
pub unsafe extern "system" fn EqualDomainSid(first: *const u8, second: *const u8, equal: *mut i32) -> i32 {
    // Auch die fest eingebauten Gruppen (S-1-5-32-x) gelten hier als Bereich.
    let place = |sid: *const u8| domain(sid).or_else(|| {
        let sid = security::bytes(sid);
        (sid.len() >= 12 && sid[2..12] == [0, 0, 0, 0, 0, 5, 32, 0, 0, 0]).then(|| sid[..12].to_vec())
    });
    match (place(first), place(second)) {
        (Some(first), Some(second)) => {
            equal.write((first == second).into());
            1
        }
        _ => fail(NON_DOMAIN_SID),
    }
}

// ---- Der Wert ohne Namen, wie ihn schon Windows 3.1 kannte ----
const TEXT: u32 = 1;
const QUERY: u32 = 1;
const SET: u32 = 2;
/// `below` ist ein Schlüssel darunter oder nichts.
unsafe fn with_key(parent: u64, below: &Wide, access: u32, create: bool, act: impl FnOnce(u64) -> u32) -> u32 {
    if below.0.as_deref().is_none_or(|text| text[0] == 0) {
        return act(parent);
    }
    let mut key = 0;
    let error = if create {
        RegCreateKeyExW(parent, below.at(), 0, 0, 0, access, 0, &mut key, null_mut())
    } else {
        RegOpenKeyExW(parent, below.at(), 0, access, &mut key)
    };
    if error != 0 {
        return error;
    }
    let error = act(key);
    RegCloseKey(key);
    error
}
#[bridge::export]
pub unsafe extern "system" fn RegSetValueW(parent: u64, below: *const u16, kind: u32, data: *const u16, _size: u32) -> u32 {
    if kind != TEXT || data.is_null() {
        return INVALID_PARAMETER;
    }
    let below = Wide((!below.is_null()).then(|| slice(below).iter().copied().chain([0]).collect()));
    // Die Länge zählt nicht, der Text endet an seiner 0.
    let size = 2 * (slice(data).len() as u32 + 1);
    with_key(parent, &below, SET, true, |key| RegSetValueExW(key, null(), 0, TEXT, data.cast(), size))
}
#[bridge::export]
pub unsafe extern "system" fn RegSetValueA(parent: u64, below: *const u8, kind: u32, data: *const u8, size: u32) -> u32 {
    let (below, data) = (Wide::new(below), Wide::new(data));
    RegSetValueW(parent, below.at(), kind, data.at(), size)
}
/// Gibt es keinen, ist es bei Windows ein leerer Text und kein Fehler.
unsafe fn unnamed(parent: u64, below: &Wide, one: u32, data: *mut u8, size: *mut u32, ask: impl FnOnce(u64) -> u32) -> u32 {
    const NOT_FOUND: u32 = 2;
    let mut missing = false;
    let error = with_key(parent, below, QUERY, false, |key| {
        let error = ask(key);
        missing = error == NOT_FOUND;
        if missing { 0 } else { error }
    });
    if !missing || error != 0 {
        return error;
    }
    let room = if size.is_null() { one } else { size.replace(one) };
    // Ein Fehler ist zu wenig Platz hier nicht, geschrieben wird dann aber nichts.
    if !data.is_null() && room >= one {
        core::ptr::write_bytes(data, 0, one as usize);
    }
    0
}
#[bridge::export]
pub unsafe extern "system" fn RegQueryValueW(parent: u64, below: *const u16, data: *mut u16, size: *mut u32) -> u32 {
    let below = Wide((!below.is_null()).then(|| slice(below).iter().copied().chain([0]).collect()));
    unnamed(parent, &below, 2, data.cast(), size, |key| RegQueryValueExW(key, null(), 0, null_mut(), data.cast(), size))
}
#[bridge::export]
pub unsafe extern "system" fn RegQueryValueA(parent: u64, below: *const u8, data: *mut u8, size: *mut u32) -> u32 {
    unnamed(parent, &Wide::new(below), 1, data, size, |key| RegQueryValueExA(key, null(), 0, null_mut(), data, size))
}
