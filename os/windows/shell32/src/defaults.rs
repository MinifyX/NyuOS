// SPDX-License-Identifier: GPL-2.0-or-later
//! `IApplicationAssociationRegistration`: Womit fragt ein Browser, ob er schon der Standard ist? Ändern darf das nur der Benutzer in den
//! Einstellungen, genau wie bei Windows seit Fassung 8.
use alloc::vec::Vec;
use assoc::Target;
use base::text::slice;
use com::{give, guid, Guid, Table, INVALID, NO_INTERFACE, NULL_POINTER, OK, UNKNOWN};
use nt::Word;

const REGISTRATION: Guid = guid(0x4e53_0b0a, 0xe611, 0x4c77, [0xa3, 0xac, 0x90, 0x31, 0xd0, 0x22, 0x28, 0x1b]);
/// ERROR_NO_ASSOCIATION
const NOTHING: u32 = 0x8007_0483;
const NOT_FOUND: u32 = 0x8007_0002;
const DENIED: u32 = 0x8007_0005;
/// Es merkt sich nichts, also genügt eines für alle.
struct Registration(#[allow(dead_code)] &'static Table<9>);
static ONLY: Registration = Registration(&TABLE);
static TABLE: Table<9> = Table([query as *const (), count as *const (), count as *const (), current as *const (), is_default as *const (),
    is_default_all as *const (), set as *const (), set_all as *const (), clear as *const ()]);

#[bridge::callback]
unsafe extern "system" fn query(this: Word, kind: *const Guid, result: *mut Word) -> u32 {
    if result.is_null() || kind.is_null() {
        return NULL_POINTER;
    }
    let known = [UNKNOWN, REGISTRATION].contains(&*kind);
    result.write(if known { this } else { 0 });
    if known { OK } else { NO_INTERFACE }
}
#[bridge::callback]
extern "system" fn count(_this: Word) -> u32 {
    1
}
/// 0 Dateiendung, 1 Art der Adresse. Startmenü und MIME-Typen kennen wir nicht.
fn target(kind: u32, name: &[u16]) -> Option<Target<'_>> {
    match kind {
        0 => Some(Target::File(name)),
        1 => Some(Target::Scheme(name)),
        _ => None,
    }
}
#[bridge::callback]
unsafe extern "system" fn current(_this: Word, name: *const u16, kind: u32, _level: u32, result: *mut *mut u16) -> u32 {
    if name.is_null() || result.is_null() {
        return INVALID;
    }
    result.write(core::ptr::null_mut());
    match target(kind, slice(name)).and_then(|target| assoc::current_class(target)) {
        Some(class) => give(&class, result),
        None => NOTHING,
    }
}
#[bridge::callback]
unsafe extern "system" fn is_default(_this: Word, name: *const u16, kind: u32, _level: u32, application: *const u16, result: *mut i32) -> u32 {
    if name.is_null() || application.is_null() || result.is_null() {
        return INVALID;
    }
    result.write(0);
    let name = slice(name);
    let Some(all) = assoc::capabilities(slice(application)) else { return NOT_FOUND };
    let Some((_, own)) = all.iter().find(|one| assoc::same(&one.0, name)) else { return NOTHING };
    let now = target(kind, name).and_then(|target| assoc::current_class(target));
    result.write(now.is_some_and(|now| assoc::same(&now, own)).into());
    OK
}
#[bridge::callback]
unsafe extern "system" fn is_default_all(_this: Word, _level: u32, application: *const u16, result: *mut i32) -> u32 {
    if application.is_null() || result.is_null() {
        return INVALID;
    }
    result.write(0);
    let Some(all) = assoc::capabilities(slice(application)) else { return NOT_FOUND };
    let holds = |(name, own): &(Vec<u16>, Vec<u16>)| {
        let target = if name.first() == Some(&b'.'.into()) { Target::File(name) } else { Target::Scheme(name) };
        assoc::current_class(target).is_some_and(|now| assoc::same(&now, own))
    };
    result.write((!all.is_empty() && all.iter().all(holds)).into());
    OK
}
#[bridge::callback]
extern "system" fn set(_this: Word, _application: Word, _name: Word, _kind: u32) -> u32 {
    DENIED
}
#[bridge::callback]
extern "system" fn set_all(_this: Word, _application: Word) -> u32 {
    DENIED
}
#[bridge::callback]
extern "system" fn clear(_this: Word) -> u32 {
    DENIED
}
/// Auch für `CoCreateInstance` in ole32
#[bridge::export]
pub unsafe extern "system" fn SHCreateAssociationRegistration(kind: *const Guid, result: *mut Word) -> u32 {
    query(&raw const ONLY as Word, kind, result)
}
