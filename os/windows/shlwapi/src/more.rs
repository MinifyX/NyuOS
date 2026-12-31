// SPDX-License-Identifier: GPL-2.0-or-later
//! Was über Text hinausgeht: Registry, Ordner, Datenströme
use crate::*;
use client::{kernel32::*, ntdll::*};
use core::ptr::copy_nonoverlapping;

#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn RegQueryValueExW(key: u64, name: *const u16, reserved: u64, kind: *mut u32, data: *mut u8, size: *mut u32) -> u32;
    fn RegDeleteTreeW(key: u64, name: *const u16) -> u32;
    fn RegDeleteKeyW(key: u64, name: *const u16) -> u32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn LoadLibraryW(name: *const u16) -> u64;
    fn GetProcAddress(module: u64, name: *const u8) -> usize;
}

/// Unsere Registry liefert Texte immer mit der 0 am Ende, mehr verspricht diese Fassung nicht.
#[bridge::export]
pub unsafe extern "system" fn SHQueryValueExW(key: u64, name: *const u16, reserved: u64, kind: *mut u32, data: *mut u8, size: *mut u32) -> u32 {
    RegQueryValueExW(key, name, reserved, kind, data, size)
}
/// Ein Schlüssel mit allem, was darin liegt
#[bridge::export]
pub unsafe extern "system" fn SHDeleteKeyW(key: u64, name: *const u16) -> u32 {
    if name.is_null() {
        return 87;
    }
    // Bei einem leeren Namen lässt `RegDeleteTree` den Schlüssel selbst stehen.
    match RegDeleteTreeW(key, name) {
        0 if *name == 0 => RegDeleteKeyW(key, name),
        code => code,
    }
}
#[bridge::export]
pub unsafe extern "system" fn StrCmpIW(one: *const u16, two: *const u16) -> i32 {
    const USER: u32 = 0x400;
    const IGNORE_CASE: u32 = 1;
    match (one.is_null(), two.is_null()) {
        (true, true) => 0,
        (true, false) => -1,
        (false, true) => 1,
        _ => CompareStringW(USER, IGNORE_CASE, one, -1, two, -1) - 2,
    }
}
#[bridge::export]
pub unsafe extern "system" fn PathAppendA(path: *mut u8, more: *const u8) -> i32 {
    if path.is_null() || more.is_null() {
        return 0;
    }
    let wide = |text: *const u8| -> Vec<u16> { alloc::string::String::from_iter(base::text::from_ansi(core::ffi::CStr::from_ptr(text.cast()).to_bytes())).encode_utf16().chain([0]).collect() };
    let mut full = wide(path);
    full.resize(full.len().max(MAX_PATH), 0);
    if PathAppendW(full.as_mut_ptr(), wide(more).as_ptr()) == 0 {
        return 0;
    }
    let text: alloc::string::String = base::text::from_utf16(slice(full.as_ptr())).collect();
    if text.len() >= MAX_PATH {
        return 0;
    }
    copy_nonoverlapping(text.as_ptr(), path, text.len());
    path.add(text.len()).write(0);
    1
}
/// Ein Ordner, in dem nichts liegt. Was keiner ist, ist auch nicht leer.
#[bridge::export]
pub unsafe extern "system" fn PathIsDirectoryEmptyW(path: *const u16) -> i32 {
    if PathIsDirectoryW(path) == 0 {
        return 0;
    }
    let mut pattern = slice(path).to_vec();
    if pattern.last() != Some(&BACKSLASH) {
        pattern.push(BACKSLASH);
    }
    pattern.extend([u16::from(b'*'), 0]);
    let mut found = [0u32; 148];
    let search = FindFirstFileW(pattern.as_ptr(), found.as_mut_ptr().cast());
    if search == client::NO_HANDLE {
        return 0;
    }
    let mut empty = true;
    loop {
        let name = slice(found.as_ptr().cast::<u16>().add(22));
        empty &= matches!(name, [DOT] | [DOT, DOT]);
        if !empty || FindNextFileW(search, found.as_mut_ptr().cast()) == 0 {
            break;
        }
    }
    FindClose(search);
    empty.into()
}
/// Datenstrom im Arbeitsspeicher mit einer Kopie dieser Bytes, den jeder Thread benutzen darf. Den Strom selbst hat ole32, das laden die wenigsten sonst.
#[bridge::export]
pub unsafe extern "system" fn SHCreateMemStream(data: *const u8, length: u32) -> u64 {
    let name: Vec<u16> = "ole32.dll\0".encode_utf16().collect();
    let create = GetProcAddress(LoadLibraryW(name.as_ptr()), c"NyuCreateRoamingStream".as_ptr().cast());
    if create == 0 {
        return 0;
    }
    let length = if data.is_null() { 0 } else { length as usize };
    let memory = RtlAllocateHeap(client::heap(), 0, length);
    if memory.is_null() {
        return 0;
    }
    copy_nonoverlapping(data, memory, length);
    let mut stream = 0;
    let status = bridge::call!(create; unsafe extern "system" fn(u64, i32, *mut u64) -> u32; memory as u64, 1, &mut stream);
    if status != 0 {
        RtlFreeHeap(client::heap(), 0, memory);
        return 0;
    }
    stream
}
/// Der nächste Zugriff liest wieder von vorn.
#[bridge::export]
pub unsafe extern "system" fn IStream_Reset(stream: u64) -> u32 {
    com::method::<unsafe extern "system" fn(nt::Word, i64, u32, *mut u64) -> u32>(stream, 5)(stream as nt::Word, 0, 0, core::ptr::null_mut())
}
/// `QueryInterface` nach einer Tabelle: Kennung und wo im Objekt diese Schnittstelle liegt, am Ende eine Null.
/// Nach `IUnknown` gefragt, gibt es die erste.
#[bridge::export]
pub unsafe extern "system" fn QISearch(this: u64, table: *const nt::Word, kind: *const [u8; 16], result: *mut u64) -> u32 {
    if result.is_null() {
        return 0x8000_4003;
    }
    result.write(0);
    // Mit 64 Bit steht hinter der Zahl eine Lücke.
    let mut rows = (0..).map(|at| table.add(2 * at)).map(|row| (client::sign(row.read()) as *const [u8; 16], row.add(1).cast::<i32>().read())).take_while(|row| !row.0.is_null());
    let wanted = kind.read_unaligned();
    let unknown = wanted == com::UNKNOWN;
    let Some((_, offset)) = rows.find(|row| unknown || row.0.read_unaligned() == wanted) else { return com::NO_INTERFACE };
    let found = this.wrapping_add_signed(offset.into());
    com::hold(found);
    result.write(found);
    0
}

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetUserDefaultLocaleName(buffer: *mut u16, size: i32) -> i32;
}
/// Die Sprache für Anfragen ans Netz, etwa `de-DE`. `room` zählt vorher die 0 am Ende mit, danach nicht.
unsafe fn languages<T: Copy + From<u8>>(target: *mut T, room: *mut u32) -> u32 {
    if target.is_null() || room.is_null() {
        return com::INVALID;
    }
    let mut name = [0u16; 85];
    let length = GetUserDefaultLocaleName(name.as_mut_ptr(), 85).max(1) as usize - 1;
    let space = room.replace(0) as usize;
    let fits = length < space;
    // Was nicht ganz passt, kommt gekürzt an.
    for at in 0..length.min(space.saturating_sub(1)) {
        target.add(at).write(T::from(name[at] as u8));
    }
    if space > 0 {
        target.add(length.min(space - 1)).write(T::from(0));
    }
    if fits {
        room.write(length as u32);
        0
    } else {
        0x8007_010a // ERROR_CANNOT_COPY
    }
}
#[bridge::export]
pub unsafe extern "system" fn GetAcceptLanguagesW(target: *mut u16, room: *mut u32) -> u32 {
    languages(target, room)
}
#[bridge::export]
pub unsafe extern "system" fn GetAcceptLanguagesA(target: *mut u8, room: *mut u32) -> u32 {
    languages(target, room)
}
/// Das Fenster eines Objekts, wenn es eines hat (`IOleWindow`)
#[bridge::export]
pub unsafe extern "system" fn IUnknown_GetWindow(object: u64, window: *mut nt::Word) -> u32 {
    const OLE_WINDOW: com::Guid = com::guid(0x114, 0, 0, [0xc0, 0, 0, 0, 0, 0, 0, 0x46]);
    if window.is_null() {
        return com::INVALID;
    }
    window.write(0);
    let mut found = 0;
    if object == 0 {
        return com::FAILED;
    }
    match com::query(object, &OLE_WINDOW, &mut found) {
        0 => {
            let status = com::method::<unsafe extern "system" fn(nt::Word, *mut nt::Word) -> u32>(found, 3)(found as nt::Word, window);
            com::release(found);
            status
        }
        status => status,
    }
}
/// Meldet `target` für die Ereignisse eines Objekts an (`connect`) oder die Anmeldung `cookie` wieder ab.
#[bridge::export]
pub unsafe extern "system" fn ConnectToConnectionPoint(target: u64, events: *const com::Guid, connect: i32, object: u64, cookie: *mut u32, point: *mut nt::Word) -> u32 {
    const CONTAINER: com::Guid = com::guid(0xb196_b284, 0xbab4, 0x101a, [0xb6, 0x9c, 0, 0xaa, 0, 0x34, 0x1d, 0x07]);
    if !point.is_null() {
        point.write(0);
    }
    if object == 0 || cookie.is_null() || connect != 0 && target == 0 {
        return com::FAILED;
    }
    let (mut container, mut found) = (0, 0 as nt::Word);
    let status = com::query(object, &CONTAINER, &mut container);
    if status != 0 {
        return status;
    }
    let status = com::method::<unsafe extern "system" fn(nt::Word, *const com::Guid, *mut nt::Word) -> u32>(container, 4)(container as nt::Word, events, &mut found);
    com::release(container);
    if status != 0 {
        return status;
    }
    let status = if connect != 0 {
        com::method::<unsafe extern "system" fn(nt::Word, nt::Word, *mut u32) -> u32>(found as u64, 5)(found, target as nt::Word, cookie)
    } else {
        com::method::<unsafe extern "system" fn(nt::Word, u32) -> u32>(found as u64, 6)(found, cookie.replace(0))
    };
    if status == 0 && !point.is_null() {
        point.write(found);
    } else {
        com::release(found as u64);
    }
    status
}
/// Verknüpfungen von Endungen als Objekt. Die Klasse kommt als Wert, mit 32 Bit braucht sie vier Wörter.
#[bridge::export]
pub extern "system" fn AssocCreate(_: nt::Values<{ if size_of::<usize>() == 4 { 6 } else { 3 } }>) -> u32 {
    com::NOT_IMPLEMENTED
}
/// Nimmt die `&` heraus, die eine Taste nennen, und liefert die Taste, sonst das erste Zeichen. `&&` steht für ein echtes `&`.
/// Mit `brackets` verschwindet auch eine Taste in Klammern, wie sie japanische Menüs hinter den Text schreiben.
unsafe fn strip<T: Copy + PartialEq + From<u8>>(text: *mut T, brackets: bool) -> T {
    let end = T::from(0);
    let is = |at: *mut T, sign: u8| at.read() == T::from(sign);
    let mut key = text.read();
    let (mut from, mut to) = (text, text);
    while from.read() != end {
        // Ein `&` ganz am Ende bleibt stehen.
        if is(from, b'&') && from.add(1).read() != end {
            from = from.add(1);
            if !is(from, b'&') {
                key = from.read();
                if brackets && to > text && is(to.sub(1), b'(') && is(from.add(1), b')') {
                    to = to.sub(1);
                    if to > text && is(to.sub(1), b' ') {
                        to = to.sub(1);
                    }
                    from = from.add(2);
                    continue;
                }
            }
        }
        to.write(from.read());
        (from, to) = (from.add(1), to.add(1));
    }
    to.write(end);
    key
}
#[bridge::export]
pub unsafe extern "system" fn SHStripMneumonicW(text: *mut u16) -> u32 {
    strip(text, true).into()
}
#[bridge::export]
pub unsafe extern "system" fn SHStripMneumonicA(text: *mut u8) -> u32 {
    strip(text, false).into()
}
