// SPDX-License-Identifier: GPL-2.0-or-later
//! Rechte an Schlüsseln der Registry. Geprüft werden sie vom Dateisystem, denn ein Schlüssel ist ein Ordner und ein Wert eine Datei darin.
//! Hier wird nur übersetzt: Aus einem Eintrag für einen Schlüssel werden einer für den Ordner und einer, den nur die Dateien erben.
//! Die unteren sechs Rechte eines Schlüssels haben beim Ordner dieselben Nummern und fast dieselbe Bedeutung.
use crate::registry::{folder_of, named};
use crate::security::{part, Descriptor};
use crate::*;
use client::kernel32::CloseHandle;
use core::{ptr::null_mut, slice::from_raw_parts};

const NOT_SUPPORTED: u32 = 50;
const INVALID_PARAMETER: u32 = 87;
const INSUFFICIENT_BUFFER: u32 = 122;
const INVALID_ACL: u32 = 1336;

const QUERY: u32 = 1;
const SET: u32 = 2;
const CREATE: u32 = 4;
const KEY_READ: u32 = 0x2_0019;
const KEY_WRITE: u32 = 0x2_0006;
pub const KEY_ALL: u32 = 0xf_003f;
const FILE_ALL: u32 = 0x1f_01ff;
const FILE_READ: u32 = 0x12_0089;
const FILE_READ_EXECUTE: u32 = 0x12_00a9;
const FILE_WRITE: u32 = 0x12_0116;
const DELETE: u32 = 0x1_0000;
/// Warten und Merkmale lesen: Das gehört zu jedem Öffnen.
const ALWAYS: u32 = 0x10_0080;

const DENY: u8 = 1;
const TO_FILES: u8 = 1;
const TO_FOLDERS: u8 = 2;
const ONE_LEVEL: u8 = 4;
const ONLY_INHERIT: u8 = 8;
/// Nur von uns: An Dateien geht der Eintrag erst ab den Unterordnern (`LATER` im Kernel).
const LATER: u8 = 0x40;
const DACL: u32 = 4;
const SACL: u32 = 8;

/// Allgemeine Rechte durch die eines Schlüssels ersetzen
pub fn plain(mask: u32) -> u32 {
    [(0x8000_0000, KEY_READ), (0x4000_0000, KEY_WRITE), (0x2000_0000, KEY_READ), (0x1000_0000, KEY_ALL)].iter()
        .fold(mask & KEY_ALL, |all, &(general, own)| if mask & general != 0 { all | own } else { all })
}
/// Einträge einer Zugriffsliste: Art, Vererbung, Rechte, Kennung
unsafe fn entries<'a>(list: *const u8) -> Option<Vec<(u8, u8, u32, &'a [u8])>> {
    let head = from_raw_parts(list, 8);
    let list = from_raw_parts(list, u16::from_le_bytes([head[2], head[3]]).max(8).into());
    let mut at = 8;
    (0..u16::from_le_bytes([head[4], head[5]])).map(|_| {
        let ace = list.get(at..)?;
        let size = u16::from_le_bytes([*ace.get(2)?, *ace.get(3)?]);
        let ace = ace.get(..size.into()).filter(|ace| ace.len() >= 16)?;
        at += ace.len();
        Some((ace[0], ace[1], u32::from_le_bytes([ace[4], ace[5], ace[6], ace[7]]), &ace[8..]))
    }).collect()
}
fn put(list: &mut Vec<u8>, kind: u8, flags: u8, mask: u32, sid: &[u8]) {
    list.extend([kind, flags]);
    list.extend((8 + sid.len() as u16).to_le_bytes());
    list.extend(mask.to_le_bytes());
    list.extend(sid);
    let count = u16::from_le_bytes([list[4], list[5]]) + 1;
    list[4..6].copy_from_slice(&count.to_le_bytes());
}
fn finish(mut list: Vec<u8>) -> Result<Vec<u8>, u32> {
    let size = u16::try_from(list.len()).map_err(|_| INVALID_ACL)?;
    list[2..4].copy_from_slice(&size.to_le_bytes());
    Ok(list)
}
const EMPTY: [u8; 8] = [2, 0, 0, 0, 0, 0, 0, 0];

/// Aus einer Liste für einen Schlüssel die für seinen Ordner
unsafe fn to_folder(list: *const u8) -> Result<Vec<u8>, u32> {
    const CREATOR: [u8; 12] = [1, 1, 0, 0, 0, 0, 0, 3, 0, 0, 0, 0];
    let entries = entries(list).ok_or(INVALID_ACL)?;
    let mut new = Vec::from(EMPTY);
    // Dann genügt für alle Rechte ein Eintrag. Steht ein Verbot daneben, könnte „darf darin löschen“ es umgehen.
    let short = entries.iter().all(|entry| entry.0 != DENY);
    for (kind, flags, mask, sid) in entries {
        if kind > DENY {
            return Err(NOT_SUPPORTED);
        }
        let mask = plain(mask);
        let further = flags & TO_FOLDERS != 0;
        let here = flags & ONLY_INHERIT == 0;
        // „Nur weiter unten“ ginge sonst auch an die Werte in diesem Schlüssel. Beim Ersteller ist das egal, ihm gehören sie.
        let below = !here && further && sid != CREATOR;
        if below && flags & ONE_LEVEL != 0 {
            return Err(NOT_SUPPORTED);
        }
        if !here && !further {
            continue;
        }
        let flags = flags & (TO_FOLDERS | ONE_LEVEL | ONLY_INHERIT);
        if short && mask == KEY_ALL && further && flags & ONE_LEVEL == 0 {
            put(&mut new, kind, flags | TO_FILES | if below { LATER } else { 0 }, FILE_ALL, sid);
            continue;
        }
        let has = |right: u32, file: u32| if mask & right != 0 { file } else { 0 };
        let (folder, value) = if kind == DENY {
            (mask, has(QUERY, 1) | has(SET, 6 | DELETE))
        } else {
            (mask | ALWAYS | has(SET | CREATE, 0x100), has(QUERY, FILE_READ) | has(SET, FILE_WRITE | DELETE) | has(DELETE, DELETE))
        };
        put(&mut new, kind, flags, folder, sid);
        if value != 0 {
            let reach = match (below, further) {
                (true, _) => LATER,
                (_, true) => flags & ONE_LEVEL,
                _ => ONE_LEVEL,
            };
            put(&mut new, kind, TO_FILES | ONLY_INHERIT | reach, value, sid);
        }
    }
    finish(new)
}
/// Und zurück. Was nur für die Werte da ist, gehört nicht zum Schlüssel.
unsafe fn to_key(list: *const u8) -> Result<Vec<u8>, u32> {
    let mut new = Vec::from(EMPTY);
    for (kind, flags, mask, sid) in entries(list).ok_or(INVALID_ACL)? {
        if flags & (TO_FILES | TO_FOLDERS | ONLY_INHERIT) == TO_FILES | ONLY_INHERIT {
            continue;
        }
        let mask = if mask & KEY_ALL == FILE_READ_EXECUTE & KEY_ALL { KEY_READ } else { mask & KEY_ALL };
        put(&mut new, kind, flags & !(TO_FILES | LATER), mask, sid);
    }
    finish(new)
}

/// Beschreibung eines Schlüssels am Stück
unsafe fn describe(folder: u64, parts: u32) -> Result<Vec<u8>, u32> {
    let mut needed = 0;
    let status = NtQuerySecurityObject(folder, parts, null_mut(), 0, &mut needed);
    if needed == 0 {
        return Err(RtlNtStatusToDosError(status));
    }
    let mut old = alloc::vec![0u64; (needed as usize).div_ceil(8)];
    let status = NtQuerySecurityObject(folder, parts, old.as_mut_ptr().cast(), needed, &mut needed);
    if status != Status::SUCCESS {
        return Err(RtlNtStatusToDosError(status));
    }
    let old = old.as_ptr().cast::<Descriptor>();
    let mut new = from_raw_parts(old.cast::<u8>(), 20).to_vec();
    new[4..20].fill(0);
    for index in [0, 1, 3] {
        let found = part(old, index);
        if found.is_null() {
            continue;
        }
        let bytes = if index == 3 { to_key(found)? } else { crate::security::bytes(found).to_vec() };
        let start = new.len() as u32;
        new[4 + 4 * index..8 + 4 * index].copy_from_slice(&start.to_le_bytes());
        new.extend(bytes);
    }
    Ok(new)
}
unsafe fn change(folder: u64, parts: u32, owner: *const u8, group: *const u8, list: *const u8) -> Result<(), u32> {
    let list = if parts & DACL == 0 || list.is_null() { None } else { Some(to_folder(list)?) };
    let mut head = [0u64; 5];
    let descriptor = head.as_mut_ptr().cast::<Descriptor>();
    crate::security::InitializeSecurityDescriptor(descriptor, 1);
    crate::security::SetSecurityDescriptorOwner(descriptor, owner, 0);
    crate::security::SetSecurityDescriptorGroup(descriptor, group, 0);
    let place = list.as_ref().map_or(core::ptr::null(), |list| list.as_ptr());
    crate::security::SetSecurityDescriptorDacl(descriptor, i32::from(parts & DACL != 0), place, 0);
    match NtSetSecurityObject(folder, parts, client::for_kernel(descriptor as u64, &mut [0; 5]) as *const u8) {
        Status::SUCCESS => Ok(()),
        status => Err(RtlNtStatusToDosError(status)),
    }
}
fn needed(parts: u32) -> u32 {
    (if parts & 3 != 0 { 0x8_0000 } else { 0 }) | if parts & DACL != 0 { 0x4_0000 } else { 0 }
}
fn no_audits(parts: u32) -> Result<u32, u32> {
    // Dafür braucht man ein Privileg, das hier niemand hat.
    if parts & SACL != 0 { Err(1314) } else { Ok(parts & 7) }
}

/// Wen `GetSecurityInfo` und seine Verwandten meinen: ein Handle oder einen Namen, bei Namen auch die Sicht (32 oder 64 Bit)
pub enum Target {
    Handle(u64),
    Name(*const u16, u32),
}
unsafe fn with_folder<T>(target: &Target, access: u32, work: impl FnOnce(u64) -> Result<T, u32>) -> Result<T, u32> {
    let folder = match *target {
        Target::Handle(handle) => folder_of(handle, access)?,
        Target::Name(name, view) => named(name, view, access)?,
    };
    let result = work(folder);
    CloseHandle(folder);
    result
}
pub unsafe fn read(target: &Target, parts: u32) -> Result<Vec<u8>, u32> {
    let parts = no_audits(parts)?;
    with_folder(target, 0x2_0000, |folder| describe(folder, parts))
}
pub unsafe fn write(target: &Target, parts: u32, owner: *const u8, group: *const u8, list: *const u8) -> Result<(), u32> {
    let parts = no_audits(parts)?;
    with_folder(target, needed(parts), |folder| change(folder, parts, owner, group, list))
}

#[bridge::export]
pub unsafe extern "system" fn RegGetKeySecurity(key: u64, parts: u32, descriptor: *mut u8, size: *mut u32) -> u32 {
    if size.is_null() {
        return INVALID_PARAMETER;
    }
    match registry::may_handle(key, 0x2_0000).and_then(|()| read(&Target::Handle(key), parts)) {
        Ok(found) => {
            let room = size.read() as usize;
            if descriptor.is_null() || room < found.len() {
                size.write(found.len() as u32);
                return INSUFFICIENT_BUFFER;
            }
            descriptor.copy_from_nonoverlapping(found.as_ptr(), found.len());
            0
        }
        Err(error) => error,
    }
}
#[bridge::export]
pub unsafe extern "system" fn RegSetKeySecurity(key: u64, parts: u32, descriptor: *const u8) -> u32 {
    if descriptor.is_null() {
        return INVALID_PARAMETER;
    }
    let [owner, group, _, list] = [0, 1, 2, 3].map(|index| part(descriptor.cast(), index));
    registry::may_handle(key, needed(parts)).and_then(|()| write(&Target::Handle(key), parts, owner, group, list)).err().unwrap_or(0)
}
