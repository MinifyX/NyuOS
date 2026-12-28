// SPDX-License-Identifier: GPL-2.0-or-later
//! Werte und Unterschlüssel der Registry. Schlüssel öffnet der Kernel, was darin steht, sind Dateien und Ordner (siehe `nt::registry`).
//! Gelesen und geschrieben wird mit den Rechten des Programms: Ein Handle von einem anderen, das mehr darf, hilft hier nicht weiter.
//! Antworten und Fehler sind auf echtem Windows gemessen.
use crate::*;
use alloc::{string::String, vec, vec::Vec};
use nt::{access::*, registry::{escape, unescape, ENUMERATE, FOLDER_INFORMATION, QUERY, SET}, Attributes, NativeText, Text, FILE_DIRECTORY_FILE,
    FILE_NON_DIRECTORY_FILE, FILE_SYNCHRONOUS_NONALERT};

const BACKSLASH: u16 = b'\\' as u16;
const EQUALS: u16 = b'=' as u16;

unsafe fn text<'a>(name: *const NativeText) -> &'a [u16] {
    match name.as_ref() {
        Some(name) if name.length >= 2 => core::slice::from_raw_parts(name.start, usize::from(name.length / 2)),
        _ => &[],
    }
}
/// Der Ordner hinter einem Schlüssel, wenn das Handle die Rechte dazu hat
unsafe fn folder(key: u64, right: u32) -> Result<Vec<u16>, Status> {
    let mut path = vec![0u16; 512];
    loop {
        let mut used = 0;
        match NtQueryObject(key, FOLDER_INFORMATION, path.as_mut_ptr().cast(), 2 * path.len() as u32, &mut used) {
            Status::SUCCESS => path.truncate(used as usize / 2),
            Status::INFO_LENGTH_MISMATCH if used as usize > 2 * path.len() => {
                path.resize(used as usize / 2, 0);
                continue;
            }
            status => return Err(status),
        }
        break;
    }
    let mut facts = [0u32; 14];
    match NtQueryObject(key, 0, facts.as_mut_ptr().cast(), 56, core::ptr::null_mut()) {
        Status::SUCCESS if facts[1] & right == right => Ok([&r"\??\".encode_utf16().collect::<Vec<_>>(), &path[..]].concat()),
        Status::SUCCESS => Err(Status::ACCESS_DENIED),
        status => Err(status),
    }
}
fn value_path(folder: &[u16], name: &[u16]) -> Vec<u16> {
    let mut path = [folder, &[BACKSLASH, EQUALS]].concat();
    escape(name, |c| path.push(c));
    path
}
struct Handle(u64);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { NtClose(self.0) };
    }
}
unsafe fn open(path: &[u16], access: u32, options: u32) -> Result<Handle, Status> {
    let (mut file, name) = (0, Text::new(path));
    match NtOpenFile(&mut file, access | SYNCHRONIZE, &Attributes::new(&name), &mut [0; 2], 7, options | FILE_SYNCHRONOUS_NONALERT) {
        Status::SUCCESS => Ok(Handle(file)),
        // Pfade, die zu lang sind, gibt es auch nicht.
        Status::OBJECT_PATH_NOT_FOUND | Status::NAME_TOO_LONG | Status::OBJECT_NAME_INVALID => Err(Status::OBJECT_NAME_NOT_FOUND),
        status => Err(status),
    }
}
/// Art und Inhalt eines Werts
unsafe fn read(folder: &[u16], name: &[u16]) -> Result<(u32, Vec<u8>), Status> {
    let file = open(&value_path(folder, name), GENERIC_READ, FILE_NON_DIRECTORY_FILE)?;
    let mut data = Vec::new();
    loop {
        let (start, mut result) = (data.len(), [0; 2]);
        data.resize(start + 4096, 0u8);
        let status = NtReadFile(file.0, 0, 0, 0, &mut result, data[start..].as_mut_ptr(), 4096, core::ptr::null(), 0);
        data.truncate(start + if status == Status::SUCCESS { result[1] as usize } else { 0 });
        match status {
            Status::SUCCESS if data.len() > start => {}
            Status::SUCCESS | Status::END_OF_FILE => break,
            status => return Err(status),
        }
    }
    let kind = *data.first_chunk().ok_or(Status::OBJECT_NAME_NOT_FOUND)?;
    data.drain(..4);
    Ok((u32::from_le_bytes(kind), data))
}
struct Entry {
    name: Vec<u16>,
    size: u32,
}
/// Unterschlüssel oder Werte. Schlüssel stehen wie bei Windows nach dem Alphabet, Werte so, wie sie kamen.
unsafe fn list(folder: &[u16], keys: bool) -> Result<Vec<Entry>, Status> {
    let directory = open(folder, FILE_READ_DATA, FILE_DIRECTORY_FILE)?;
    let (mut all, mut buffer) = (Vec::new(), vec![0u64; 512]);
    loop {
        let mut result = [0; 2];
        match NtQueryDirectoryFile(directory.0, 0, 0, 0, &mut result, buffer.as_mut_ptr().cast(), 4096, 1, 0, 0, 0) {
            Status::SUCCESS => {}
            Status::NO_MORE_FILES => break,
            status => return Err(status),
        }
        let mut at = 0;
        loop {
            // FILE_DIRECTORY_INFORMATION: Abstand zum nächsten, Zeiten ab 8, Größe bei 40, Merkmale bei 56, Bytes des Namens bei 60, Name
            let entry = buffer.as_ptr().cast::<u8>().add(at);
            let long = |at: usize| entry.add(at).cast::<u32>().read();
            let name = core::slice::from_raw_parts(entry.add(64).cast::<u16>(), long(60) as usize / 2);
            let wanted = if long(56) & nt::FILE_ATTRIBUTE_DIRECTORY != 0 { keys && name.iter().any(|&c| c != b'.'.into()) } else { !keys && name.first() == Some(&EQUALS) };
            if wanted {
                let mut plain = Vec::new();
                unescape(&name[usize::from(!keys)..], |c| plain.push(c));
                all.push(Entry { name: plain, size: long(40).saturating_sub(4) });
            }
            match long(0) {
                0 => break,
                next => at += next as usize,
            }
        }
    }
    if keys {
        all.sort_by_cached_key(|entry| String::from_utf16_lossy(&entry.name).to_uppercase());
    }
    Ok(all)
}
unsafe fn delete(path: &[u16], options: u32) -> Status {
    const DISPOSITION: u32 = 13;
    match open(path, DELETE, options) {
        Ok(file) => NtSetInformationFile(file.0, &mut [0; 2], &1, 1, DISPOSITION),
        Err(status) => status,
    }
}
/// Erst daneben, dann an seinen Platz: So sieht niemand einen halben Wert.
unsafe fn write(folder: &[u16], name: &[u16], kind: u32, data: &[u8]) -> Result<(), Status> {
    const RENAME: u32 = 10;
    let mut own = 0u64;
    NtQueryPerformanceCounter(&mut own, core::ptr::null_mut());
    let new: Vec<u16> = folder.iter().copied().chain(alloc::format!("\\~{:x}-{own:x}", base::thread_block(nt::offset::TEB_THREAD_ID)).encode_utf16()).collect();
    let (mut file, text) = (0, Text::new(&new));
    let status = NtCreateFile(&mut file, GENERIC_WRITE | DELETE | SYNCHRONIZE, &Attributes::new(&text), &mut [0; 2], 0, 0, 0, nt::FILE_CREATE,
        FILE_NON_DIRECTORY_FILE | FILE_SYNCHRONOUS_NONALERT, 0, 0);
    if status != Status::SUCCESS {
        return Err(status);
    }
    let file = Handle(file);
    let whole = [&kind.to_le_bytes(), data].concat();
    let mut status = NtWriteFile(file.0, 0, 0, 0, &mut [0; 2], whole.as_ptr(), whole.len() as u32, 0, 0);
    if status == Status::SUCCESS {
        // FILE_RENAME_INFORMATION: ersetzen, Ordner, Bytes des Namens, Name
        let target = value_path(folder, name);
        let mut order: Vec<u8> = [1u64, 0].iter().flat_map(|part| part.to_le_bytes()).collect();
        order.extend((2 * target.len() as u32).to_le_bytes());
        order.extend(target.iter().flat_map(|unit| unit.to_le_bytes()));
        let length = order.len() as u32;
        order.resize(order.len().next_multiple_of(8), 0);
        let order: Vec<u64> = order.as_chunks::<8>().0.iter().map(|&part| u64::from_le_bytes(part)).collect();
        // Liest gerade jemand den alten, dauert das nur einen Augenblick.
        for _ in 0..5_000 {
            status = NtSetInformationFile(file.0, &mut [0; 2], order.as_ptr(), length, RENAME);
            if !matches!(status, Status::ACCESS_DENIED | Status::SHARING_VIOLATION) {
                break;
            }
            NtDelayExecution(0, &-10_000);
        }
    }
    if status != Status::SUCCESS {
        NtSetInformationFile(file.0, &mut [0; 2], &1, 1, 13);
        return Err(status);
    }
    Ok(())
}
/// Schreibt so viel, wie passt. Ohne Platz für den festen Teil gar nichts.
/// `text`: Hinten steht ein Name. Vom letzten Zeichen, das nur halb passt, bleibt eine Null.
unsafe fn give(facts: &[u8], fixed: usize, text: bool, buffer: *mut u8, size: u32, needed: *mut u32) -> Status {
    needed.write_unaligned(facts.len() as u32);
    if (size as usize) < fixed {
        return Status::BUFFER_TOO_SMALL;
    }
    let given = facts.len().min(size as usize);
    core::ptr::copy_nonoverlapping(facts.as_ptr(), buffer, given);
    if text && given % 2 != 0 {
        buffer.add(given - 1).write(0);
    }
    if facts.len() > size as usize { Status::BUFFER_OVERFLOW } else { Status::SUCCESS }
}
fn words(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|word| word.to_le_bytes()).collect()
}
fn units(name: &[u16]) -> impl Iterator<Item = u8> + '_ {
    name.iter().flat_map(|unit| unit.to_le_bytes())
}
unsafe fn give_value(name: &[u16], (kind, data): (u32, Vec<u8>), class: u32, buffer: *mut u8, size: u32, needed: *mut u32) -> Status {
    let (bytes, length) = (2 * name.len() as u32, data.len() as u32);
    let (mut facts, fixed) = match class {
        0 => (words(&[0, kind, bytes]), 12),
        1 => (words(&[0, kind, if length == 0 { u32::MAX } else { (20 + bytes).next_multiple_of(8) }, length, bytes]), 20),
        2 => (words(&[0, kind, length]), 12),
        _ => return Status::INVALID_PARAMETER,
    };
    if class < 2 {
        facts.extend(units(name));
    }
    if class > 0 {
        if class == 1 && length > 0 {
            facts.resize(facts.len().next_multiple_of(8), 0);
        }
        facts.extend(data);
    }
    give(&facts, fixed, class == 0, buffer, size, needed)
}
unsafe fn give_key(path: &[u16], class: u32, buffer: *mut u8, size: u32, needed: *mut u32) -> Status {
    let mut facts = [0u64; 5];
    let text = Text::new(path);
    let status = NtQueryAttributesFile(&Attributes::new(&text), &mut facts);
    if status != Status::SUCCESS {
        return status;
    }
    let mut name = Vec::new();
    unescape(path.rsplit(|&c| c == BACKSLASH).next().unwrap_or(&[]), |c| name.push(c));
    let mut answer: Vec<u8> = facts[2].to_le_bytes().into();
    let bytes = 2 * name.len() as u32;
    let fixed = match class {
        0 => {
            answer.extend(words(&[0, bytes]));
            16
        }
        1 => {
            answer.extend(words(&[0, u32::MAX, 0, bytes]));
            24
        }
        2 => {
            let (keys, values) = match (list(path, true), list(path, false)) {
                (Ok(keys), Ok(values)) => (keys, values),
                (Err(status), _) | (_, Err(status)) => return status,
            };
            let longest = |all: &[Entry]| all.iter().map(|entry| 2 * entry.name.len() as u32).max().unwrap_or(0);
            answer.extend(words(&[0, u32::MAX, 0, keys.len() as u32, longest(&keys), 0, values.len() as u32, longest(&values),
                values.iter().map(|value| value.size).max().unwrap_or(0)]));
            44
        }
        _ => return Status::INVALID_PARAMETER,
    };
    if class < 2 {
        answer.extend(units(&name));
    }
    give(&answer, fixed, class < 2, buffer, size, needed)
}
/// Zum Schreiben mit `?`
fn status(result: Result<Status, Status>) -> Status {
    result.unwrap_or_else(|status| status)
}

#[bridge::export]
pub unsafe extern "system" fn NtQueryValueKey(key: u64, name: *const NativeText, class: u32, buffer: *mut u8, size: u32, needed: *mut u32) -> Status {
    let ask = || {
        let (folder, name) = (folder(key, QUERY)?, text(name));
        if class > 2 {
            return Err(Status::INVALID_PARAMETER);
        }
        Ok(give_value(name, read(&folder, name)?, class, buffer, size, needed))
    };
    status(ask())
}
#[bridge::export]
pub unsafe extern "system" fn NtEnumerateValueKey(key: u64, index: u32, class: u32, buffer: *mut u8, size: u32, needed: *mut u32) -> Status {
    let ask = || {
        let folder = folder(key, QUERY)?;
        let entry = list(&folder, false)?.into_iter().nth(index as usize).ok_or(Status::NO_MORE_ENTRIES)?;
        Ok(give_value(&entry.name, read(&folder, &entry.name)?, class, buffer, size, needed))
    };
    status(ask())
}
#[bridge::export]
pub unsafe extern "system" fn NtQueryKey(key: u64, class: u32, buffer: *mut u8, size: u32, needed: *mut u32) -> Status {
    const NAME: u32 = 3;
    let ask = || {
        // Den Namen erfährt man auch ohne Rechte.
        let folder = folder(key, if class == NAME { 0 } else { QUERY })?;
        if class != NAME {
            return Ok(give_key(&folder, class, buffer, size, needed));
        }
        let mut data = vec![0u64; 8192];
        match NtQueryObject(key, nt::OBJECT_NAME_INFORMATION, data.as_mut_ptr().cast(), 65_536, core::ptr::null_mut()) {
            Status::SUCCESS => {}
            status => return Err(status),
        }
        // Vom Kernel kommt der Text auch bei 32 Bit in der Form für 64: Länge in Bytes, dahinter der Zeiger
        let (length, start) = (data[0] as u16, data[1] as usize as *const u16);
        let mut facts = words(&[length.into()]);
        if length > 0 {
            facts.extend(units(core::slice::from_raw_parts(start, usize::from(length / 2))));
        }
        Ok(give(&facts, 4, true, buffer, size, needed))
    };
    status(ask())
}
#[bridge::export]
pub unsafe extern "system" fn NtEnumerateKey(key: u64, index: u32, class: u32, buffer: *mut u8, size: u32, needed: *mut u32) -> Status {
    let ask = || {
        let mut folder = folder(key, ENUMERATE)?;
        let entry = list(&folder, true)?.into_iter().nth(index as usize).ok_or(Status::NO_MORE_ENTRIES)?;
        folder.push(BACKSLASH);
        escape(&entry.name, |c| folder.push(c));
        Ok(give_key(&folder, class, buffer, size, needed))
    };
    status(ask())
}
#[bridge::export]
pub unsafe extern "system" fn NtSetValueKey(key: u64, name: *const NativeText, _title: u32, kind: u32, data: *const u8, size: u32) -> Status {
    let ask = || {
        let folder = folder(key, SET)?;
        let data = if size == 0 { &[] } else { core::slice::from_raw_parts(data, size as usize) };
        write(&folder, text(name), kind, data).map(|()| Status::SUCCESS)
    };
    status(ask())
}
#[bridge::export]
pub unsafe extern "system" fn NtDeleteValueKey(key: u64, name: *const NativeText) -> Status {
    status(folder(key, SET).map(|folder| delete(&value_path(&folder, text(name)), FILE_NON_DIRECTORY_FILE)))
}
#[bridge::export]
pub unsafe extern "system" fn NtDeleteKey(key: u64) -> Status {
    let ask = || {
        let folder = match folder(key, DELETE) {
            // Weg ist weg.
            Err(Status::KEY_DELETED) => return Ok(Status::SUCCESS),
            folder => folder?,
        };
        if !list(&folder, true)?.is_empty() {
            return Err(Status::CANNOT_DELETE);
        }
        for value in list(&folder, false)? {
            match delete(&value_path(&folder, &value.name), FILE_NON_DIRECTORY_FILE) {
                Status::SUCCESS | Status::OBJECT_NAME_NOT_FOUND => {}
                status => return Err(status),
            }
        }
        Ok(delete(&folder, FILE_DIRECTORY_FILE))
    };
    status(ask())
}
/// Geschrieben ist immer schon alles.
#[bridge::export]
pub unsafe extern "system" fn NtFlushKey(key: u64) -> Status {
    status(folder(key, 0).map(|_| Status::SUCCESS))
}
/// `\REGISTRY\USER\` und die eigene Kennung. Den Text gibt der Aufrufer mit `RtlFreeUnicodeString` frei.
#[bridge::export]
pub unsafe extern "system" fn RtlFormatCurrentUserKeyPath(target: *mut strings::Counted<u16>) -> Status {
    const TOKEN_QUERY: u32 = 8;
    let (mut token, mut user, mut needed) = (0, [0u64; 16], 0);
    let status = NtOpenProcessToken(u64::MAX, TOKEN_QUERY, &mut token);
    if status != Status::SUCCESS {
        return status;
    }
    let token = Handle(token);
    let status = NtQueryInformationToken(token.0, nt::TOKEN_USER, user.as_mut_ptr().cast(), 128, &mut needed);
    if status != Status::SUCCESS {
        return status;
    }
    // Vorn stehen Zeiger und Merkmale, dahinter die Kennung: Fassung, Anzahl der Teile, sechs Bytes Herausgeber, Teile
    let sid = (user[0] as usize as *const u8).cast::<[u8; 8]>().read_unaligned();
    let parts = (user[0] as usize as *const u8).add(8).cast::<u32>();
    let start = alloc::format!(r"\REGISTRY\USER\S-1-{}", sid[7]);
    let name = (0..usize::from(sid[1]).min(15)).fold(start, |text, index| text + &alloc::format!("-{}", parts.add(index).read_unaligned()));
    let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
    if basics::RtlCreateUnicodeString(target, name.as_ptr()) != 0 { Status::SUCCESS } else { Status::NO_MEMORY }
}
