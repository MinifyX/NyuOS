// SPDX-License-Identifier: GPL-2.0-or-later
//! Seltenes rund um Rechte, und was es an der Registry und den Ablaufprotokollen auch als „A“ nicht gibt
use crate::{security::Descriptor, *};
use core::ptr::null_mut;

const INVALID_PARAMETER: u32 = 87;

macro_rules! refused {
    ($($name:ident($words:literal))*) => { $(
        #[bridge::export]
        pub extern "system" fn $name(_: nt::Values<$words>) -> u32 {
            ERROR_NOT_SUPPORTED
        }
    )* };
}
// Ganze Teile der Registry aus einer Datei, in eine Datei oder von einem anderen Rechner
refused!(RegConnectRegistryA(3) RegLoadAppKeyA(5) RegLoadKeyA(3) RegSaveKeyA(3) RegUnLoadKeyA(2) StartTraceA(3) ControlTraceA(5));

#[bridge::export]
pub extern "system" fn LsaQueryInformationPolicy(_policy: u64, _class: u32, _result: *mut u64) -> Status {
    Status::INVALID_HANDLE // `LsaOpenPolicy` gibt nie eines heraus.
}

#[bridge::export]
pub unsafe extern "system" fn ConvertSecurityDescriptorToStringSecurityDescriptorA(descriptor: *const Descriptor, revision: u32, parts: u32,
    text: *mut *mut u8, size: *mut u32) -> i32 {
    if text.is_null() {
        return fail(INVALID_PARAMETER);
    }
    let mut found = null_mut();
    if lists::ConvertSecurityDescriptorToStringSecurityDescriptorW(descriptor, revision, parts, &mut found, null_mut()) == 0 {
        return 0;
    }
    // Kürzer wird der Text nur, er passt also an dieselbe Stelle.
    let line = narrow(slice(found));
    let target = found.cast::<u8>();
    core::ptr::copy_nonoverlapping(line.as_ptr(), target, line.len());
    target.add(line.len()).write(0);
    text.write(target);
    if !size.is_null() {
        size.write(line.len() as u32 + 1);
    }
    1
}
#[bridge::export]
pub unsafe extern "system" fn SetEntriesInAclA(count: u32, list: *const lists::Entry, old: *const u8, new: *mut *mut u8) -> u32 {
    let mut entries: Vec<lists::Entry> = (0..count as usize).map(|at| list.add(at).read()).collect();
    let names: Vec<Option<Vec<u16>>> = entries.iter().map(|entry| entry.name().map(|name| wide(name).into_iter().chain([0]).collect())).collect();
    for (entry, name) in entries.iter_mut().zip(&names) {
        if let Some(name) = name {
            entry.rename(name.as_ptr());
        }
    }
    lists::SetEntriesInAclW(count, entries.as_ptr(), old, new)
}
/// Nur die verlangten Teile einer Beschreibung, am Stück
#[bridge::export]
pub unsafe extern "system" fn GetPrivateObjectSecurity(object: *const Descriptor, parts: u32, result: *mut u8, room: u32, needed: *mut u32) -> i32 {
    if object.is_null() || needed.is_null() {
        return fail(INVALID_PARAMETER);
    }
    let data = lists::chosen(object, parts);
    needed.write(data.len() as u32);
    if (room as usize) < data.len() || result.is_null() {
        return fail(122); // ERROR_INSUFFICIENT_BUFFER
    }
    core::ptr::copy_nonoverlapping(data.as_ptr(), result, data.len());
    1
}
/// PRIVILEGE_SET: Anzahl, ob alle nötig sind, dann je Nummer (LUID) und Merkmale. Wer eines hat, das eingeschaltet ist,
/// bekommt es als benutzt vermerkt.
#[bridge::export]
pub unsafe extern "system" fn PrivilegeCheck(token: u64, wanted: *mut u32, result: *mut i32) -> i32 {
    const ENABLED: u32 = 2;
    const USED: u32 = 0x8000_0000;
    const TOKEN_PRIVILEGES: u32 = 3;
    if wanted.is_null() || result.is_null() {
        return fail(INVALID_PARAMETER);
    }
    let mut own = [0u32; 256];
    let mut length = 0;
    if token::GetTokenInformation(token, TOKEN_PRIVILEGES, own.as_mut_ptr().cast(), size_of_val(&own) as u32, &mut length) == 0 {
        return 0;
    }
    let own = own[1..].chunks_exact(3).take(own[0] as usize).filter(|own| own[2] & ENABLED != 0);
    let (count, all) = (wanted.read() as usize, wanted.add(1).read() & 1 != 0);
    let mut found = 0;
    for at in 0..count {
        let entry = wanted.add(2 + 3 * at).cast::<[u32; 3]>();
        let [low, high, flags] = entry.read_unaligned();
        if own.clone().any(|own| own[..2] == [low, high]) {
            entry.write_unaligned([low, high, flags | USED]);
            found += 1;
        }
    }
    result.write((if all { found == count } else { found > 0 }).into());
    1
}
/// Zugriffe festhalten: 0x40 gelungene, 0x80 gescheiterte
#[bridge::export]
pub unsafe extern "system" fn AddAuditAccessAceEx(list: *mut u8, revision: u32, flags: u32, mask: u32, sid: *const u8, good: i32, bad: i32) -> i32 {
    lists::add_audit(list, revision, flags | if good != 0 { 0x40 } else { 0 } | if bad != 0 { 0x80 } else { 0 }, mask, sid)
}
#[bridge::export]
pub unsafe extern "system" fn AddAuditAccessAce(list: *mut u8, revision: u32, mask: u32, sid: *const u8, good: i32, bad: i32) -> i32 {
    AddAuditAccessAceEx(list, revision, 0, mask, sid, good, bad)
}

/// Wer Ereignisse für Ablaufprotokolle anbietet. Solche Protokolle gibt es nicht, also hört nie jemand zu. Dann meldet auch Windows
/// jedes Ereignis als geschrieben und verwirft es. Gemerkt wird nur, welche Handles gelten.
static PROVIDERS: client::Mutex<(u64, Vec<u64>)> = client::Mutex::new((0, Vec::new()));

#[bridge::export]
pub unsafe extern "system" fn EventRegister(provider: *const u8, _enabled: u64, _context: u64, result: *mut nt::Full) -> u32 {
    if provider.is_null() || result.is_null() {
        return INVALID_PARAMETER;
    }
    let mut providers = PROVIDERS.lock();
    providers.0 += 1;
    let new = providers.0;
    providers.1.push(new);
    result.write_unaligned(new as nt::Full);
    0
}
fn event(provider: nt::Full, valid: bool) -> u32 {
    let provider = provider as u64;
    match () {
        _ if !PROVIDERS.lock().1.contains(&provider) => 6,
        _ if !valid => INVALID_PARAMETER,
        _ => 0,
    }
}
#[bridge::export]
pub extern "system" fn EventUnregister(provider: nt::Full) -> u32 {
    let result = event(provider, true);
    let provider = provider as u64;
    PROVIDERS.lock().1.retain(|&other| other != provider);
    result
}
/// Browser nennen hier den Namen ihres Anbieters. Vorn steht, wie lang die Angabe ist.
#[bridge::export]
pub unsafe extern "system" fn EventSetInformation(provider: nt::Full, class: u32, data: *const u8, length: u32) -> u32 {
    const TRAITS: u32 = 2;
    const BAD_LENGTH: u32 = 31;
    const NOT_SUPPORTED: u32 = 50;
    let known = (2..=3).contains(&class);
    match event(provider, !known || !data.is_null() && length > 0) {
        0 if class == TRAITS && (length < 2 || u32::from(data.cast::<u16>().read_unaligned()) != length) => BAD_LENGTH,
        0 if !known => NOT_SUPPORTED,
        status => status,
    }
}
#[bridge::export]
pub extern "system" fn EventWrite(provider: nt::Full, what: *const u8, _count: u32, _data: *const u8) -> u32 {
    event(provider, !what.is_null())
}
#[bridge::export]
pub extern "system" fn EventWriteTransfer(provider: nt::Full, what: *const u8, _activity: *const u8, _related: *const u8, _count: u32,
    _data: *const u8) -> u32 {
    event(provider, !what.is_null())
}
#[bridge::export]
pub extern "system" fn EventWriteString(provider: nt::Full, _level: u8, _keyword: nt::Full, text: *const u16) -> u32 {
    event(provider, !text.is_null())
}
