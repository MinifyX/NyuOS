// SPDX-License-Identifier: GPL-2.0-or-later
//! Alte Funktionen aus der Zeit von 16 Bit und ihre Fassungen auf „A“. Viele Programme brauchen sie noch zum Starten.
use crate::{memory::region, profile::Wide, *};
use alloc::vec;
use core::ptr::{null, null_mut};
use nt::CURRENT_PROCESS;

// ---- Darf ich dort lesen oder schreiben? ----
const COMMITTED: u32 = 0x1000;
/// Rechte der Seite, dazu die Adresse dahinter. `None`: Dort liegt nichts.
unsafe fn page(at: u64) -> Option<(u32, u64)> {
    let about = region(CURRENT_PROCESS, at)?;
    let (state, protection) = (about[4] as u32, (about[4] >> 32) as u32);
    (state == COMMITTED).then_some((protection, about[0] + about[3]))
}
/// Steht ab `start` alles unter einem dieser Rechte?
unsafe fn all(start: u64, length: usize, allowed: u32) -> bool {
    const GUARD: u32 = 0x100;
    let Some(end) = start.checked_add(length as u64) else { return false };
    let mut at = start;
    while at < end {
        let Some((protection, next)) = page(at) else { return false };
        if protection & allowed == 0 || protection & GUARD != 0 {
            return false;
        }
        at = next;
    }
    true
}
const WRITABLE: u32 = 4 | 8 | 0x40 | 0x80;
const READABLE: u32 = WRITABLE | 2 | 0x20;
#[bridge::export]
pub unsafe extern "system" fn IsBadWritePtr(start: u64, length: usize) -> i32 {
    (length != 0 && !all(start, length, WRITABLE)).into()
}
#[bridge::export]
pub unsafe extern "system" fn IsBadCodePtr(start: u64) -> i32 {
    (!all(start, 1, READABLE)).into()
}
/// Bis zur 0 oder bis `most` Zeichen, je nachdem, was zuerst kommt
unsafe fn bad_text<T: Copy + Default + PartialEq>(text: *const T, most: usize) -> i32 {
    let mut checked = 0;
    for i in 0..most {
        let at = text.wrapping_add(i);
        if at as u64 + size_of::<T>() as u64 > checked {
            let Some((protection, next)) = page(at as u64) else { return 1 };
            if protection & READABLE == 0 || protection & 0x100 != 0 || at as usize % align_of::<T>() != 0 && next < at as u64 + size_of::<T>() as u64 {
                return 1;
            }
            checked = next;
        }
        if at.read_unaligned() == T::default() {
            return 0;
        }
    }
    0
}
#[bridge::export]
pub unsafe extern "system" fn IsBadStringPtrA(text: *const u8, most: usize) -> i32 {
    bad_text(text, most)
}
#[bridge::export]
pub unsafe extern "system" fn IsBadStringPtrW(text: *const u16, most: usize) -> i32 {
    bad_text(text, most)
}

// ---- Dateien wie unter 16 Bit ----
const FAILED: i32 = -1;
/// Zugriff und Teilen aus den alten Schaltern. Unbekanntes Teilen gilt wie bei Windows als „jeder darf“.
fn modes(mode: u32) -> (u32, u32) {
    let access = match mode & 3 {
        1 => 1 << 30,
        2 | 3 => 3 << 30,
        _ => 1 << 31,
    };
    let share = match mode & 0x70 {
        0x10 => 0,
        0x20 => 1,
        0x30 => 2,
        _ => 3,
    };
    (access, share)
}
#[bridge::export]
pub unsafe extern "system" fn _lopen(name: *const u8, mode: i32) -> i32 {
    let (access, share) = modes(mode as u32);
    file::CreateFileA(name, access, share, 0, 3, 0, 0) as i32
}
#[bridge::export]
pub unsafe extern "system" fn _lcreat(name: *const u8, attributes: i32) -> i32 {
    // Nur schreibgeschützt, versteckt und System zählen.
    file::CreateFileA(name, 3 << 30, 3, 0, 2, attributes as u32 & 7, 0) as i32
}
#[bridge::export]
pub unsafe extern "system" fn _lclose(file: i32) -> i32 {
    if sync::CloseHandle(file as i64 as u64) == 0 { FAILED } else { 0 }
}
#[bridge::export]
pub unsafe extern "system" fn _llseek(file: i32, distance: i32, from: i32) -> i32 {
    file::SetFilePointer(file as i64 as u64, distance, null_mut(), from as u32) as i32
}
#[bridge::export]
pub unsafe extern "system" fn _hread(file: i32, buffer: *mut u8, length: i32) -> i32 {
    let mut count = 0;
    if file::ReadFile(file as i64 as u64, buffer, length as u32, &mut count, null_mut()) == 0 { FAILED } else { count as i32 }
}
#[bridge::export]
pub unsafe extern "system" fn _lread(file: i32, buffer: *mut u8, length: u32) -> u32 {
    _hread(file, buffer, length as i32) as u32
}
/// Ohne Länge endet die Datei an dieser Stelle.
#[bridge::export]
pub unsafe extern "system" fn _hwrite(file: i32, buffer: *const u8, length: i32) -> i32 {
    let file = file as i64 as u64;
    if length == 0 {
        return if file::SetEndOfFile(file) == 0 { FAILED } else { 0 };
    }
    let mut count = 0;
    if file::WriteFile(file, buffer, length as u32, &mut count, null_mut()) == 0 { FAILED } else { count as i32 }
}
#[bridge::export]
pub unsafe extern "system" fn _lwrite(file: i32, buffer: *const u8, length: u32) -> u32 {
    _hwrite(file, buffer, length as i32) as u32
}

// ---- Fassungen auf „A“ ----
/// Holt den Text auf „W“ mit reichlich Platz und gibt ihn als Bytes weiter. 0 heißt Fehler.
unsafe fn as_bytes(buffer: *mut u8, size: u32, ask: impl FnOnce(*mut u16, u32) -> u32) -> u32 {
    let mut found = vec![0u16; 0x8000];
    match ask(found.as_mut_ptr(), 0x8000) {
        0 => 0,
        length => give(&narrow(&found[..length as usize]), buffer, size),
    }
}
#[bridge::export]
pub unsafe extern "system" fn GetLongPathNameA(name: *const u8, buffer: *mut u8, size: u32) -> u32 {
    if name.is_null() {
        return fail(ERROR_INVALID_PARAMETER) as u32;
    }
    let name = Wide::new(name);
    as_bytes(buffer, size, |to, room| change::GetLongPathNameW(name.at(), to, room))
}
#[bridge::export]
pub unsafe extern "system" fn GetShortPathNameA(name: *const u8, buffer: *mut u8, size: u32) -> u32 {
    if name.is_null() {
        return fail(ERROR_INVALID_PARAMETER) as u32;
    }
    let name = Wide::new(name);
    as_bytes(buffer, size, |to, room| change::GetShortPathNameW(name.at(), to, room))
}
#[bridge::export]
pub unsafe extern "system" fn GetVolumePathNameA(name: *const u8, buffer: *mut u8, size: u32) -> i32 {
    if name.is_null() || buffer.is_null() || size == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let name = Wide::new(name);
    let mut found = [0u16; 0x100];
    if details::GetVolumePathNameW(name.at(), found.as_mut_ptr(), 0x100) == 0 {
        return 0;
    }
    let text = narrow(text::slice(found.as_ptr()));
    // Was nicht passt, fällt wie bei Windows stillschweigend weg.
    let count = text.len().min(size as usize - 1);
    core::ptr::copy_nonoverlapping(text.as_ptr(), buffer, count);
    buffer.add(count).write(0);
    1
}
/// Eine oder mehrere Zeichenketten, dahinter noch eine 0
#[bridge::export]
pub unsafe extern "system" fn QueryDosDeviceA(name: *const u8, buffer: *mut u8, size: u32) -> u32 {
    let name = Wide::new(name);
    let mut found = vec![0u16; 0x8000];
    let length = details::QueryDosDeviceW(name.at(), found.as_mut_ptr(), 0x8000) as usize;
    let text = narrow(&found[..length]);
    if length == 0 {
        return 0;
    }
    if buffer.is_null() || text.len() > size as usize {
        return fail(ERROR_INSUFFICIENT_BUFFER) as u32;
    }
    core::ptr::copy_nonoverlapping(text.as_ptr(), buffer, text.len());
    text.len() as u32
}
/// Liste aus einer INI-Datei. Passt sie nicht, bleibt der Anfang stehen, mit zwei Nullen am Ende.
unsafe fn list(buffer: *mut u8, size: u32, ask: impl FnOnce(*mut u16, u32) -> u32) -> u32 {
    if buffer.is_null() || size == 0 {
        return 0;
    }
    let mut found = vec![0u16; 0x1_0000];
    let count = ask(found.as_mut_ptr(), 0x1_0000) as usize;
    let (text, room) = (narrow(&found[..count]), size as usize);
    let keep = text.len().min(room.saturating_sub(2));
    core::ptr::copy_nonoverlapping(text.as_ptr(), buffer, keep);
    buffer.add(keep).write(0);
    if keep + 2 == room {
        buffer.add(keep + 1).write(0);
    }
    keep as u32
}
#[bridge::export]
pub unsafe extern "system" fn GetPrivateProfileSectionNamesA(buffer: *mut u8, size: u32, file: *const u8) -> u32 {
    let file = Wide::new(file);
    list(buffer, size, |to, room| profile::GetPrivateProfileSectionNamesW(to, room, file.at()))
}
#[bridge::export]
pub unsafe extern "system" fn GetPrivateProfileSectionA(name: *const u8, buffer: *mut u8, size: u32, file: *const u8) -> u32 {
    let (name, file) = (Wide::new(name), Wide::new(file));
    list(buffer, size, |to, room| profile::GetPrivateProfileSectionW(name.at(), to, room, file.at()))
}
/// Ersetzt den ganzen Abschnitt durch die Zeilen aus `lines`, am Ende steht eine doppelte 0.
#[bridge::export]
pub unsafe extern "system" fn WritePrivateProfileSectionA(name: *const u8, lines: *const u8, file: *const u8) -> i32 {
    let (section, path) = (Wide::new(name), Wide::new(file));
    let (mut new, mut at) = (Vec::new(), lines);
    while !at.is_null() && at.read() != 0 {
        let line = text::slice(at);
        new.push(text::from_utf8(line).collect());
        at = at.add(line.len() + 1);
    }
    profile::replace(section.at(), (!lines.is_null()).then_some(new), path.at())
}
/// Bytes als Text in Hexzahlen, dahinter eine Prüfsumme
#[bridge::export]
pub unsafe extern "system" fn WritePrivateProfileStructA(name: *const u8, key: *const u8, data: *const u8, size: u32, file: *const u8) -> i32 {
    if name.is_null() && key.is_null() && data.is_null() {
        return profile::WritePrivateProfileStringA(null(), null(), null(), file);
    }
    if data.is_null() {
        return profile::WritePrivateProfileStringA(name, key, null(), file);
    }
    let data = core::slice::from_raw_parts(data, size as usize);
    let sum = data.iter().fold(0u8, |sum, &byte| sum.wrapping_add(byte));
    let digit = |value: u8| b"0123456789ABCDEF"[usize::from(value)];
    let value: Vec<u8> = data.iter().chain([&sum]).flat_map(|&byte| [digit(byte >> 4), digit(byte & 15)]).chain([0]).collect();
    profile::WritePrivateProfileStringA(name, key, value.as_ptr(), file)
}
#[bridge::export]
pub unsafe extern "system" fn GetPrivateProfileStructA(name: *const u8, key: *const u8, data: *mut u8, size: u32, file: *const u8) -> i32 {
    const BAD_LENGTH: u32 = 24;
    const BAD_DATA: u32 = 13;
    let mut found = vec![0u8; 0x1_0000];
    let count = profile::GetPrivateProfileStringA(name, key, null(), found.as_mut_ptr(), 0x1_0000, file) as usize;
    if count != 2 * (size as usize + 1) {
        return fail(BAD_LENGTH);
    }
    let Some(digits) = found[..count].iter().map(|&c| char::from(c).to_digit(16)).collect::<Option<Vec<u32>>>() else { return fail(BAD_DATA) };
    let bytes: Vec<u8> = digits.chunks_exact(2).map(|pair| (pair[0] << 4 | pair[1]) as u8).collect();
    let (bytes, sum) = bytes.split_at(size as usize);
    if bytes.iter().fold(0u8, |sum, &byte| sum.wrapping_add(byte)) != sum[0] {
        return fail(BAD_DATA);
    }
    core::ptr::copy_nonoverlapping(bytes.as_ptr(), data, bytes.len());
    1
}

// ---- Mehrere Prozessorgruppen und Speicherknoten hat kein PC ----
#[bridge::export]
pub extern "system" fn GetActiveProcessorGroupCount() -> u16 {
    1
}
#[bridge::export]
pub extern "system" fn GetMaximumProcessorGroupCount() -> u16 {
    1
}
#[bridge::export]
pub unsafe extern "system" fn GetNumaHighestNodeNumber(highest: *mut u32) -> i32 {
    highest.write(0);
    1
}
fn all_processors() -> u64 {
    u64::MAX >> (64 - unsafe { system::GetActiveProcessorCount(0) }.clamp(1, 64))
}
#[bridge::export]
pub unsafe extern "system" fn GetNumaNodeProcessorMask(node: u8, mask: *mut nt::Full) -> i32 {
    if node != 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    mask.cast::<u64>().write_unaligned(all_processors());
    1
}
/// GROUP_AFFINITY: Maske, Gruppe, Rest
#[bridge::export]
pub unsafe extern "system" fn GetNumaNodeProcessorMaskEx(node: u16, affinity: *mut Word) -> i32 {
    if node != 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    affinity.write(all_processors() as Word);
    affinity.add(1).cast::<[u16; 4]>().write([0; 4]);
    1
}
#[bridge::export]
pub unsafe extern "system" fn GetNumaProcessorNode(processor: u8, node: *mut u8) -> i32 {
    let known = u32::from(processor) < system::GetActiveProcessorCount(0);
    node.write(if known { 0 } else { 0xff });
    if known { 1 } else { fail(ERROR_INVALID_PARAMETER) }
}
/// PROCESSOR_NUMBER: Gruppe, Nummer darin, Rest
#[bridge::export]
pub unsafe extern "system" fn GetNumaProcessorNodeEx(processor: *const [u8; 4], node: *mut u16) -> i32 {
    let [group, _, number, _] = *processor;
    let known = group == 0 && u32::from(number) < system::GetActiveProcessorCount(0);
    node.write(if known { 0 } else { 0xffff });
    if known { 1 } else { fail(ERROR_INVALID_PARAMETER) }
}

// ---- Zeichentabellen und Sprache ----
/// CPINFOEX: wie `GetCPInfo`, dazu das Ersatzzeichen, die Nummer und der Name
unsafe fn page_info(code: u32, info: *mut u8, named: impl FnOnce(&[u16])) -> i32 {
    if locale::GetCPInfo(code, info) == 0 {
        return 0;
    }
    let page = locale::page(code);
    info.add(20).cast::<u16>().write(if page == console::UTF8 { 0xfffd } else { b'?'.into() });
    info.add(24).cast::<u32>().write(page);
    let name = if page == console::UTF8 { alloc::string::String::from("65001 (UTF-8)") } else { alloc::format!("{page}") };
    named(&name.encode_utf16().chain([0]).collect::<Vec<_>>());
    1
}
#[bridge::export]
pub unsafe extern "system" fn GetCPInfoExW(code: u32, _flags: u32, info: *mut u8) -> i32 {
    page_info(code, info, |name| core::ptr::copy_nonoverlapping(name.as_ptr(), info.add(28).cast(), name.len()))
}
#[bridge::export]
pub unsafe extern "system" fn GetCPInfoExA(code: u32, _flags: u32, info: *mut u8) -> i32 {
    page_info(code, info, |name| (0..name.len()).for_each(|i| info.add(28 + i).write(name[i] as u8)))
}
/// OFSTRUCT
#[repr(C)]
pub struct Opened {
    size: u8,
    is_fixed: u8,
    error: u16,
    times: [u16; 2],
    path: [u8; 128],
}
/// Öffnet, legt an, sucht oder löscht eine Datei und merkt sich ihren vollen Pfad. Damit lässt sie sich später wieder öffnen.
#[bridge::export]
pub unsafe extern "system" fn OpenFile(name: *const u8, opened: *mut Opened, mode: u32) -> i32 {
    const PARSE: u32 = 0x100;
    const DELETE: u32 = 0x200;
    const VERIFY: u32 = 0x400;
    const CREATE: u32 = 0x1000;
    const EXIST: u32 = 0x4000;
    const REOPEN: u32 = 0x8000;
    const TOO_LONG: u32 = 206;
    if opened.is_null() {
        return FAILED;
    }
    let place = &raw mut (*opened).error;
    let refuse = |error: u32| {
        place.write(error as u16);
        fail(error);
        FAILED
    };
    let mut full = [0u8; 128];
    if mode & REOPEN != 0 {
        full = (*opened).path;
    } else {
        if name.is_null() {
            return refuse(ERROR_INVALID_PARAMETER);
        }
        // Was nicht da ist, sucht Windows auch in den Ordnern für Programme.
        let mut length = file::GetFullPathNameA(name, 128, full.as_mut_ptr(), null_mut());
        let is_plain = !text::slice(name).iter().any(|c| b"\\/:".contains(c));
        if is_plain && mode & (CREATE | PARSE) == 0 {
            length = match launch::SearchPathA(null(), name, null(), 128, full.as_mut_ptr(), null_mut()) {
                0 => length,
                found => found,
            };
        }
        match length {
            0 => return refuse(client::last_error()),
            128.. => return refuse(TOO_LONG),
            _ => {}
        }
    }
    let times = (*opened).times;
    let new = Opened { size: size_of::<Opened>() as u8, is_fixed: 1, error: 0, times: [0; 2], path: full };
    if mode & PARSE != 0 {
        opened.write(new);
        return 0;
    }
    if mode & DELETE != 0 {
        if change::DeleteFileA(full.as_ptr()) == 0 {
            return refuse(client::last_error());
        }
        opened.write(new);
        return 1;
    }
    let (access, share) = modes(mode);
    let (access, how) = if mode & CREATE != 0 { (3 << 30, 2) } else { (access, 3) };
    let handle = file::CreateFileA(full.as_ptr(), access, share, 0, how, 0x80, 0);
    if handle == INVALID_HANDLE {
        return refuse(client::last_error());
    }
    opened.write(new);
    let (mut written, mut parts) = (0, [0u16; 2]);
    if file::GetFileTime(handle, null_mut(), null_mut(), &mut written) != 0 {
        written = written.saturating_add_signed(time::shift_now());
        time::FileTimeToDosDateTime(&written, &mut parts[0], &mut parts[1]);
    }
    (*opened).times = parts;
    if mode & VERIFY != 0 && parts != times {
        NtClose(handle);
        return refuse(2);
    }
    if mode & EXIST != 0 {
        NtClose(handle);
        return 1;
    }
    handle as i32
}
/// Für welche Fassung von Windows ein Programm gebaut ist: oben die große, unten die kleine Nummer. `id` 0 = dieses
#[bridge::export]
pub unsafe extern "system" fn GetProcessVersion(id: u32) -> u32 {
    const QUERY: u32 = 0x400;
    const READ: u32 = 0x10;
    if id == 0 || id == process::GetCurrentProcessId() {
        let image = base::process_field::<Word>(nt::offset::PEB_IMAGE_BASE).read() as *const u8;
        let head = image.add(image.add(60).cast::<u32>().read() as usize);
        let [major, minor] = head.add(24 + 48).cast::<[u16; 2]>().read();
        return u32::from(major) << 16 | u32::from(minor);
    }
    let process = inspect::OpenProcess(QUERY | READ, 0, id);
    if process == 0 {
        return 0;
    }
    let read = |at: u64, target: *mut u8, length: u64| memory::ReadProcessMemory(process, at, target, length, null_mut()) != 0;
    let version = || {
        let mut basic = [0u64; 6];
        if failed(NtQueryInformationProcess(process, nt::PROCESS_BASIC_INFORMATION, basic.as_mut_ptr(), 48, null_mut())) {
            return None;
        }
        // Der PEB, den der Kernel nennt, ist immer der mit 64 Bit.
        let (mut image, mut head, mut version) = (0u64, 0u32, [0u16; 2]);
        let known = read(basic[1] + 0x10, (&raw mut image).cast(), 8) && read(image + 60, (&raw mut head).cast(), 4)
            && read(image + u64::from(head) + 24 + 48, version.as_mut_ptr().cast(), 4);
        known.then_some(u32::from(version[0]) << 16 | u32::from(version[1]))
    };
    let version = version();
    NtClose(process);
    version.unwrap_or(0)
}
