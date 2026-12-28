// SPDX-License-Identifier: GPL-2.0-or-later
//! Pfade zerlegen, Ordner durchsuchen und Dateifunktionen mit breiten Namen.
use crate::*;
use alloc::{boxed::Box, vec::Vec};
use base::text::{self, slice};
use core::ptr::null_mut;
use file::{describe, facts_by_name, with_end, worked, Facts};

fn narrow(units: &[u16]) -> Vec<u8> {
    text::utf8(text::from_utf16(units)).chain([0]).collect()
}
/// Ergebnis als breiter und als schmaler Text. Ohne Ziel legt es selbst Speicher an.
pub unsafe fn give<T: Copy + Default>(text: &[T], to: *mut T, room: usize) -> *mut T {
    if !to.is_null() && text.len() > room {
        set_errno(code::ERANGE);
        return null_mut();
    }
    let to = if to.is_null() { memory::malloc(size_of_val(text).max(room.min(1 << 16) * size_of::<T>())).cast() } else { to };
    if !to.is_null() {
        string::put(to, text, None);
    }
    to
}

unsafe fn current() -> Vec<u16> {
    let mut path = alloc::vec![0; 32768];
    let length = GetCurrentDirectoryW(path.len() as u32, path.as_mut_ptr()) as usize;
    path.truncate(length + 1);
    path
}
#[bridge::export]
pub unsafe extern "C" fn _wgetcwd(to: *mut u16, room: i32) -> *mut u16 {
    give(&current(), to, room.max(0) as usize)
}
#[bridge::export]
pub unsafe extern "C" fn _getcwd(to: *mut u8, room: i32) -> *mut u8 {
    let path = current();
    give(&narrow(&path[..path.len() - 1]), to, room.max(0) as usize)
}
#[bridge::export]
pub unsafe extern "C" fn _wchdir(name: *const u16) -> i32 {
    worked(SetCurrentDirectoryW(name))
}
#[bridge::export]
pub unsafe extern "C" fn _chdir(name: *const u8) -> i32 {
    _wchdir(with_end(name).as_ptr())
}
/// Laufwerk als Nummer, A = 1
#[bridge::export]
pub unsafe extern "C" fn _getdrive() -> i32 {
    match current()[..] {
        [letter, 58, ..] => i32::from(chars::towupper(letter)) - 64,
        _ => 0,
    }
}
unsafe fn full(name: &[u16]) -> Vec<u16> {
    if name.len() <= 1 {
        return current();
    }
    let mut path = alloc::vec![0; 32768];
    let length = GetFullPathNameW(name.as_ptr(), path.len() as u32, path.as_mut_ptr(), null_mut()) as usize;
    path.truncate(length.min(32767) + 1);
    path
}
#[bridge::export]
pub unsafe extern "C" fn _wfullpath(to: *mut u16, name: *const u16, room: usize) -> *mut u16 {
    let name: Vec<u16> = slice(name).iter().copied().chain([0]).collect();
    give(&full(&name), to, room)
}
#[bridge::export]
pub unsafe extern "C" fn _fullpath(to: *mut u8, name: *const u8, room: usize) -> *mut u8 {
    let path = full(&with_end(name));
    give(&narrow(&path[..path.len() - 1]), to, room)
}

macro_rules! splitting {
    ($split:ident $split_s:ident $make:ident $make_s:ident $copy:path, $kind:ty) => {
        #[bridge::export]
        pub unsafe extern "C" fn $split_s(path: *const $kind, drive: *mut $kind, drive_room: usize, folder: *mut $kind,
            folder_room: usize, name: *mut $kind, name_room: usize, extension: *mut $kind, extension_room: usize) -> i32 {
            let path = slice(path);
            let colon = if path.get(1) == Some(&(b':' as $kind)) { 2 } else { 0 };
            let cut = path.iter().rposition(|&c| c == b'\\' as $kind || c == b'/' as $kind).map_or(colon, |at| at + 1);
            let dot = path[cut..].iter().rposition(|&c| c == b'.' as $kind).map_or(path.len(), |at| cut + at);
            let parts = [(&path[..colon], drive, drive_room), (&path[colon..cut], folder, folder_room),
                (&path[cut..dot], name, name_room), (&path[dot..], extension, extension_room)];
            let mut result = 0;
            for (part, to, room) in parts {
                if !to.is_null() {
                    let part: Vec<$kind> = part.iter().copied().chain([0]).collect();
                    result = result.max($copy(to, room, part.as_ptr()));
                }
            }
            result
        }
        #[bridge::export]
        pub unsafe extern "C" fn $split(path: *const $kind, drive: *mut $kind, folder: *mut $kind, name: *mut $kind,
            extension: *mut $kind) {
            // Die Größen stehen in der Doku: 3 für das Laufwerk, 256 für alles andere.
            $split_s(path, drive, 3, folder, 256, name, 256, extension, 256);
        }
        #[bridge::export]
        pub unsafe extern "C" fn $make_s(to: *mut $kind, room: usize, drive: *const $kind, folder: *const $kind,
            name: *const $kind, extension: *const $kind) -> i32 {
            let mut path: Vec<$kind> = Vec::new();
            if let Some(&letter) = slice(drive).first() {
                path.extend([letter, b':' as $kind]);
            }
            path.extend(slice(folder));
            if slice(folder).last().is_some_and(|&c| c != b'\\' as $kind && c != b'/' as $kind) {
                path.push(b'\\' as $kind);
            }
            path.extend(slice(name));
            if slice(extension).first().is_some_and(|&c| c != b'.' as $kind) {
                path.push(b'.' as $kind);
            }
            path.extend(slice(extension));
            path.push(0);
            $copy(to, room, path.as_ptr())
        }
        #[bridge::export]
        pub unsafe extern "C" fn $make(to: *mut $kind, drive: *const $kind, folder: *const $kind, name: *const $kind,
            extension: *const $kind) {
            $make_s(to, 260, drive, folder, name, extension);
        }
    };
}
splitting!(_splitpath _splitpath_s _makepath _makepath_s wide::strcpy_s, u8);
splitting!(_wsplitpath _wsplitpath_s _wmakepath _wmakepath_s wide::wcscpy_s, u16);

// Suchen: Attribute, drei Zeiten, Größe, Name. Je nach Fassung hat die Größe 4 oder 8 Byte.

unsafe fn found(data: &[u32; 148], long: bool, wide: bool, to: *mut u8) {
    let time = |at: usize| u64::from(data[at + 1]) << 32 | u64::from(data[at]);
    let facts = describe(data[0], [time(1), time(3), time(5)], u64::from(data[7]) << 32 | u64::from(data[8]));
    to.cast::<u32>().write(data[0] & 0x37);
    let times = to.add(8).cast::<i64>();
    times.write(facts.created);
    times.add(1).write(facts.accessed);
    times.add(2).write(facts.modified);
    let name = if long {
        to.add(32).cast::<i64>().write(facts.size);
        to.add(40)
    } else {
        to.add(32).cast::<u32>().write(facts.size as u32);
        to.add(36)
    };
    let units = slice(data.as_ptr().add(11).cast::<u16>());
    if wide {
        string::put(name.cast(), &units[..units.len().min(259)], Some(0));
    } else {
        let bytes = narrow(units);
        let mut end = (bytes.len() - 1).min(259);
        while bytes[end] & 0xc0 == 0x80 {
            end -= 1;
        }
        string::put(name, &bytes[..end], Some(0));
    }
}
unsafe fn first(name: &[u16], long: bool, wide: bool, to: *mut u8) -> i64 {
    let mut data = [0; 148];
    let search = FindFirstFileW(name.as_ptr(), &mut data);
    if search == u64::MAX {
        set_system_error();
        return -1;
    }
    found(&data, long, wide, to);
    search as i64
}
unsafe fn next(search: i64, long: bool, wide: bool, to: *mut u8) -> i32 {
    let mut data = [0; 148];
    if FindNextFileW(search as u64, &mut data) == 0 {
        set_errno(code::ENOENT);
        return -1;
    }
    found(&data, long, wide, to);
    0
}
macro_rules! searches {
    ($($first:ident $next:ident $long:literal;)*) => { $(
        #[bridge::export]
        pub unsafe extern "C" fn $first(name: *const u8, to: *mut u8) -> i64 {
            first(&with_end(name), $long, false, to)
        }
        #[bridge::export]
        pub unsafe extern "C" fn $next(search: i64, to: *mut u8) -> i32 {
            next(search, $long, false, to)
        }
    )* };
}
macro_rules! wide_searches {
    ($($first:ident $next:ident $long:literal;)*) => { $(
        #[bridge::export]
        pub unsafe extern "C" fn $first(name: *const u16, to: *mut u8) -> i64 {
            let name: Vec<u16> = slice(name).iter().copied().chain([0]).collect();
            first(&name, $long, true, to)
        }
        #[bridge::export]
        pub unsafe extern "C" fn $next(search: i64, to: *mut u8) -> i32 {
            next(search, $long, true, to)
        }
    )* };
}
searches! { _findfirst64 _findnext64 true; _findfirst64i32 _findnext64i32 false; }
wide_searches! { _wfindfirst64 _wfindnext64 true; _wfindfirst64i32 _wfindnext64i32 false; }
#[bridge::export]
pub unsafe extern "C" fn _findclose(search: i64) -> i32 {
    worked(FindClose(search as u64))
}

/// `_stat64i32`: wie `_stat64`, aber nur 4 Byte für die Größe
#[repr(C)]
pub struct Short {
    device: u32,
    number: u16,
    mode: u16,
    links: i16,
    owner: [i16; 2],
    same_device: u32,
    size: i32,
    times: [i64; 3],
}
unsafe fn shorten(result: i32, facts: Facts, to: *mut Short) -> i32 {
    if result == 0 {
        if facts.size > i32::MAX.into() {
            set_errno(132); // EOVERFLOW
            return -1;
        }
        to.write(Short { device: facts.device, number: 0, mode: facts.mode, links: facts.links, owner: [0; 2],
            same_device: facts.same_device, size: facts.size as i32,
            times: [facts.accessed, facts.modified, facts.created] });
    }
    result
}
#[bridge::export]
pub unsafe extern "C" fn _stat64i32(name: *const u8, to: *mut Short) -> i32 {
    let mut facts = Facts::default();
    let result = file::_stat64(name, &mut facts);
    shorten(result, facts, to)
}
#[bridge::export]
pub unsafe extern "C" fn _wstat64i32(name: *const u16, to: *mut Short) -> i32 {
    let mut facts = Facts::default();
    let result = facts_by_name(slice(name), &mut facts);
    shorten(result, facts, to)
}
#[bridge::export]
pub unsafe extern "C" fn _fstat64i32(number: i32, to: *mut Short) -> i32 {
    let mut facts = Facts::default();
    let result = file::_fstat64(number, &mut facts);
    shorten(result, facts, to)
}

#[bridge::export]
pub unsafe extern "C" fn _wremove(name: *const u16) -> i32 {
    worked(DeleteFileW(name))
}
#[bridge::export]
pub unsafe extern "C" fn _wunlink(name: *const u16) -> i32 {
    _wremove(name)
}
#[bridge::export]
pub unsafe extern "C" fn _wrename(from: *const u16, to: *const u16) -> i32 {
    worked(MoveFileW(from, to))
}
#[bridge::export]
pub unsafe extern "C" fn _wmkdir(name: *const u16) -> i32 {
    worked(CreateDirectoryW(name, 0))
}
#[bridge::export]
pub unsafe extern "C" fn _wrmdir(name: *const u16) -> i32 {
    worked(RemoveDirectoryW(name))
}
#[bridge::export]
pub unsafe extern "C" fn _wchmod(name: *const u16, mode: i32) -> i32 {
    file::_chmod(narrow(slice(name)).as_ptr(), mode)
}
#[bridge::export]
pub unsafe extern "C" fn _waccess(name: *const u16, mode: i32) -> i32 {
    file::_access(narrow(slice(name)).as_ptr(), mode)
}
#[bridge::export]
pub unsafe extern "C" fn _waccess_s(name: *const u16, mode: i32) -> i32 {
    if _waccess(name, mode) == 0 { 0 } else { own().errno }
}
#[bridge::export]
pub unsafe extern "C" fn _access_s(name: *const u8, mode: i32) -> i32 {
    if file::_access(name, mode) == 0 { 0 } else { own().errno }
}

/// Neuer Name für eine Hilfsdatei. Angelegt wird sie noch nicht.
unsafe fn temporary() -> Vec<u16> {
    static NUMBER: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
    let mut path = alloc::vec![0u16; 300];
    let length = GetTempPathW(300, path.as_mut_ptr()) as usize;
    path.truncate(length.min(300));
    let number = NUMBER.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    let mut now = 0;
    GetSystemTimeAsFileTime(&mut now);
    path.extend(alloc::format!("s{:x}.{:x}{number:x}\0", GetCurrentProcessId(), now & 0xffff).encode_utf16());
    path
}
#[bridge::export]
pub unsafe extern "C" fn tmpnam(to: *mut u8) -> *mut u8 {
    let path = temporary();
    let name = narrow(&path[..path.len() - 1]);
    // Ohne Ziel gehört der Text der Bibliothek. Er bleibt bis zum Ende gültig.
    if to.is_null() { Box::leak(name.into_boxed_slice()).as_mut_ptr() } else { give(&name, to, 260) }
}
#[bridge::export]
pub unsafe extern "C" fn tmpfile() -> *mut file::File {
    let path = temporary();
    file::open_temporary(&path[..path.len() - 1])
}
#[bridge::export]
pub unsafe extern "C" fn tmpfile_s(to: *mut *mut file::File) -> i32 {
    to.write(tmpfile());
    if (*to).is_null() { own().errno } else { 0 }
}
#[bridge::export]
pub unsafe extern "C" fn tmpnam_s(to: *mut u8, room: usize) -> i32 {
    let path = temporary();
    wide::strcpy_s(to, room, narrow(&path[..path.len() - 1]).as_ptr())
}
#[bridge::export]
pub unsafe extern "C" fn _wtmpnam(to: *mut u16) -> *mut u16 {
    let path = temporary();
    if to.is_null() { Box::leak(path.into_boxed_slice()).as_mut_ptr() } else { give(&path, to, 260) }
}
#[bridge::export]
pub unsafe extern "C" fn _wtmpnam_s(to: *mut u16, room: usize) -> i32 {
    wide::wcscpy_s(to, room, temporary().as_ptr())
}
/// Freier Name mit diesem Anfang, im Ordner aus TMP, sonst in `folder`
unsafe fn named(folder: &[u16], start: &[u16]) -> Vec<u16> {
    let exists = |name: &[u16]| GetFileAttributesExW(name.as_ptr(), 0, [0u32; 9].as_mut_ptr()) != 0;
    let mut name = alloc::vec![0u16; 300];
    let length = GetTempPathW(300, name.as_mut_ptr()) as usize;
    name.truncate(length.min(300));
    name.push(0);
    if !exists(&name) && !folder.is_empty() {
        name = folder.iter().copied().chain([0]).collect();
    }
    name.pop();
    if !name.ends_with(&[92]) {
        name.push(92);
    }
    name.extend_from_slice(start);
    let length = name.len();
    for number in 2.. {
        name.truncate(length);
        name.extend(alloc::format!("{number}\0").encode_utf16());
        if !exists(&name) {
            break;
        }
    }
    name
}
#[bridge::export]
pub unsafe extern "C" fn _wtempnam(folder: *const u16, start: *const u16) -> *mut u16 {
    let text = |text: *const u16| if text.is_null() { &[][..] } else { slice(text) };
    give(&named(text(folder), text(start)), null_mut(), 0)
}
#[bridge::export]
pub unsafe extern "C" fn _tempnam(folder: *const u8, start: *const u8) -> *mut u8 {
    let text = |text: *const u8| if text.is_null() { Vec::new() } else { file::wide(text) };
    let name = named(&text(folder), &text(start));
    give(&narrow(&name[..name.len() - 1]), null_mut(), 0)
}

/// Sucht `name` erst hier, dann in allen Ordnern der Variable. Liefert den ganzen Pfad mit Ende.
unsafe fn search_folders(name: &[u16], variable: &[u16]) -> Option<Vec<u16>> {
    let exists = |name: &[u16]| GetFileAttributesExW(name.as_ptr(), 0, [0u32; 9].as_mut_ptr()) != 0;
    if !name.is_empty() {
        let here: Vec<u16> = name.iter().copied().chain([0]).collect();
        if exists(&here) {
            return Some(full(&here));
        }
        let variable: Vec<u16> = variable.iter().copied().chain([0]).collect();
        let folders = start::_wgetenv(variable.as_ptr());
        let folders = if folders.is_null() { &[][..] } else { slice(folders) };
        for folder in folders.split(|&c| c == 59).filter(|folder| !folder.is_empty()) {
            let gap = if matches!(folder.last(), Some(92 | 47)) { &[][..] } else { &[92] };
            let path = [folder, gap, name, &[0]].concat();
            if exists(&path) {
                return Some(path);
            }
        }
    }
    set_errno(code::ENOENT);
    None
}
#[bridge::export]
pub unsafe extern "C" fn _wsearchenv_s(name: *const u16, variable: *const u16, to: *mut u16, room: usize) -> i32 {
    match search_folders(slice(name), slice(variable)) {
        Some(path) => wide::wcscpy_s(to, room, path.as_ptr()),
        None => {
            to.write(0);
            code::ENOENT
        }
    }
}
#[bridge::export]
pub unsafe extern "C" fn _searchenv_s(name: *const u8, variable: *const u8, to: *mut u8, room: usize) -> i32 {
    match search_folders(&file::wide(name), &file::wide(variable)) {
        Some(path) => wide::strcpy_s(to, room, narrow(&path[..path.len() - 1]).as_ptr()),
        None => {
            to.write(0);
            code::ENOENT
        }
    }
}
#[bridge::export]
pub unsafe extern "C" fn _wsearchenv(name: *const u16, variable: *const u16, to: *mut u16) {
    _wsearchenv_s(name, variable, to, 260);
}
#[bridge::export]
pub unsafe extern "C" fn _searchenv(name: *const u8, variable: *const u8, to: *mut u8) {
    _searchenv_s(name, variable, to, 260);
}

macro_rules! unique {
    ($($plain:ident $checked:ident $kind:ty: $widen:expr;)*) => { $(
        /// Ersetzt die sechs X am Ende durch einen Buchstaben und die Nummer des Prozesses.
        #[bridge::export]
        pub unsafe extern "C" fn $checked(name: *mut $kind, room: usize) -> i32 {
            let length = (0..room).find(|&i| name.add(i).read() == 0).unwrap_or(0);
            let whole = core::slice::from_raw_parts_mut(name, length);
            let widen: unsafe fn(*const $kind) -> Vec<u16> = $widen;
            if length < 6 || whole[length - 6..].iter().any(|&c| c != b'X'.into()) {
                if room > 0 {
                    name.write(0);
                }
                set_errno(code::EINVAL);
                return code::EINVAL;
            }
            let number = alloc::format!("{:05}", GetCurrentProcessId() % 100_000);
            whole[length - 5..].iter_mut().zip(number.bytes()).for_each(|(c, digit)| *c = digit.into());
            for letter in b'a'..=b'z' {
                name.add(length - 6).write(letter.into());
                if GetFileAttributesExW(widen(name).as_ptr(), 0, [0u32; 9].as_mut_ptr()) == 0 {
                    return 0;
                }
            }
            name.write(0);
            set_errno(code::EEXIST);
            code::EEXIST
        }
        #[bridge::export]
        pub unsafe extern "C" fn $plain(name: *mut $kind) -> *mut $kind {
            if $checked(name, slice(name).len() + 1) == 0 { name } else { null_mut() }
        }
    )* };
}
unique! {
    _mktemp _mktemp_s u8: |name| with_end(name);
    _wmktemp _wmktemp_s u16: |name| slice(name).iter().copied().chain([0]).collect();
}

// Dieselben Angaben mit Zeiten in 4 Byte

/// `_stat32`, `_stat32i64`: Größe und Zeiten in 4 oder 8 Byte
#[repr(C)]
pub struct Brief<T> {
    device: u32,
    number: u16,
    mode: u16,
    links: i16,
    owner: [i16; 2],
    same_device: u32,
    size: T,
    times: [i32; 3],
}
unsafe fn brief<T: TryFrom<i64>>(result: i32, facts: Facts, to: *mut Brief<T>) -> i32 {
    if result != 0 {
        return result;
    }
    let Ok(size) = T::try_from(facts.size) else {
        set_errno(132); // EOVERFLOW
        return -1;
    };
    to.write(Brief { device: facts.device, number: 0, mode: facts.mode, links: facts.links, owner: [0; 2],
        same_device: facts.same_device, size, times: [facts.accessed, facts.modified, facts.created].map(|time| time as i32) });
    0
}
macro_rules! briefs {
    ($($narrow:ident $wide:ident $open:ident $size:ty;)*) => { $(
        #[bridge::export]
        pub unsafe extern "C" fn $narrow(name: *const u8, to: *mut Brief<$size>) -> i32 {
            let mut facts = Facts::default();
            let result = file::_stat64(name, &mut facts);
            brief(result, facts, to)
        }
        #[bridge::export]
        pub unsafe extern "C" fn $wide(name: *const u16, to: *mut Brief<$size>) -> i32 {
            let mut facts = Facts::default();
            let result = facts_by_name(slice(name), &mut facts);
            brief(result, facts, to)
        }
        #[bridge::export]
        pub unsafe extern "C" fn $open(number: i32, to: *mut Brief<$size>) -> i32 {
            let mut facts = Facts::default();
            let result = file::_fstat64(number, &mut facts);
            brief(result, facts, to)
        }
    )* };
}
briefs! { _stat32 _wstat32 _fstat32 i32; _stat32i64 _wstat32i64 _fstat32i64 nt::FullSigned; }
/// Macht aus `__finddata64_t` ein `_finddata32_t` oder, mit 8 Byte für die Größe, ein `_finddata32i64_t`: Merkmale, Zeiten je 4 Byte,
/// Größe und dann der Name.
unsafe fn found32<T>(long: &[u8; 600], large: bool, to: *mut u8) {
    let word = |at: usize| u32::from_ne_bytes([long[at], long[at + 1], long[at + 2], long[at + 3]]);
    let name = match large {
        true => {
            to.cast::<[u32; 6]>().write([word(0), word(8), word(16), word(24), word(32), word(36)]);
            to.add(24)
        }
        false => {
            to.cast::<[u32; 5]>().write([word(0), word(8), word(16), word(24), word(32)]);
            to.add(20)
        }
    };
    name.copy_from_nonoverlapping(long.as_ptr().add(40), 260 * size_of::<T>());
}
macro_rules! searches32 {
    ($($first:ident $next:ident $of:ident $then:ident $kind:ty: $large:literal;)*) => { $(
        #[bridge::export]
        pub unsafe extern "C" fn $first(name: *const $kind, to: *mut u8) -> i64 {
            let mut long = Aligned([0; 600]);
            let search = $of(name, long.0.as_mut_ptr());
            if search != -1 {
                found32::<$kind>(&long.0, $large, to);
            }
            search
        }
        #[bridge::export]
        pub unsafe extern "C" fn $next(search: i64, to: *mut u8) -> i32 {
            let mut long = Aligned([0; 600]);
            let result = $then(search, long.0.as_mut_ptr());
            if result == 0 {
                found32::<$kind>(&long.0, $large, to);
            }
            result
        }
    )* };
}
#[repr(align(8))]
struct Aligned([u8; 600]);
searches32! {
    _findfirst32 _findnext32 _findfirst64 _findnext64 u8: false;
    _wfindfirst32 _wfindnext32 _wfindfirst64 _wfindnext64 u16: false;
    _findfirst32i64 _findnext32i64 _findfirst64 _findnext64 u8: true;
    _wfindfirst32i64 _wfindnext32i64 _wfindfirst64 _wfindnext64 u16: true;
}
unsafe fn long_times(times: *const [i32; 2]) -> Option<[i64; 2]> {
    (!times.is_null()).then(|| times.read().map(i64::from))
}
#[bridge::export]
pub unsafe extern "C" fn _utime32(name: *const u8, times: *const [i32; 2]) -> i32 {
    file::set_times(&with_end(name), long_times(times))
}
#[bridge::export]
pub unsafe extern "C" fn _futime32(number: i32, times: *const [i32; 2]) -> i32 {
    file::set_times_of(number, long_times(times))
}
#[bridge::export]
pub unsafe extern "C" fn _wutime32(name: *const u16, times: *const [i32; 2]) -> i32 {
    let name: Vec<u16> = slice(name).iter().copied().chain([0]).collect();
    file::set_times(&name, long_times(times))
}
#[bridge::export]
pub unsafe extern "C" fn _wutime64(name: *const u16, times: *const [i64; 2]) -> i32 {
    let name: Vec<u16> = slice(name).iter().copied().chain([0]).collect();
    file::set_times(&name, (!times.is_null()).then(|| times.read()))
}
