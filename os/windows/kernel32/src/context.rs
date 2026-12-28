// SPDX-License-Identifier: GPL-2.0-or-later
//! Aktivierungskontexte. Darin nennt ein Programm in einem Manifest, welche Fassungen von Bibliotheken es will. NyuOS hat jede nur einmal und
//! schon in der neuen Fassung, umzuleiten gibt es deshalb nichts. Anlegen, Einschalten und Ausschalten verhalten sich trotzdem wie bei Windows.
use crate::*;
use client::Mutex;
use core::ptr::null;

const BAD_MANIFEST: u32 = 14001; // ERROR_SXS_CANT_GEN_ACTCTX
const KEY_NOT_FOUND: u32 = 14007;
const NO_RESOURCE: u32 = 1814;
const RESOURCE: u32 = 8;
const MODULE: u32 = 0x80;
const MOST: u64 = 16 << 20;

/// ACTCTXW
#[repr(C)]
pub struct Wanted<T> {
    size: u32,
    flags: u32,
    source: *const T,
    processor: u16,
    language: u16,
    folder: *const T,
    resource: *const T,
    name: *const T,
    module: Word,
}
struct Contexts {
    /// So oft wird jeder noch gebraucht.
    users: Vec<u32>,
    /// Was eingeschaltet ist, der Reihe nach: Thread, Kontext und Kennung zum Ausschalten
    active: Vec<(u32, u64, u64)>,
    next: u64,
}
static ALL: Mutex<Contexts> = Mutex::new(Contexts { users: Vec::new(), active: Vec::new(), next: 1 });
fn place(handle: u64) -> usize {
    if handle % 16 == 0 { (handle / 16).wrapping_sub(1) as usize } else { usize::MAX }
}
fn change(handle: u64, by: impl FnOnce(&mut u32)) -> bool {
    ALL.lock().users.get_mut(place(handle)).filter(|users| **users > 0).map(by).is_some()
}
/// Ein Manifest ist XML, und ganz außen steht `assembly`.
fn is_manifest(text: &[u8]) -> bool {
    let plain: Vec<u8> = match text {
        [0xff, 0xfe, rest @ ..] => rest.iter().step_by(2).copied().collect(),
        [0xef, 0xbb, 0xbf, rest @ ..] => rest.to_vec(),
        _ => text.to_vec(),
    };
    let start = plain.iter().position(|c| !c.is_ascii_whitespace());
    start.is_some_and(|at| plain[at] == b'<') && plain.windows(9).any(|part| part == b"assembly ") && plain.windows(9).any(|part| part == b"assembly>")
}
unsafe fn read(path: *const u16) -> Result<Vec<u8>, u32> {
    let file = file::CreateFileW(path, 0x8000_0000, 5, 0, 3, 0, 0);
    if file == INVALID_HANDLE {
        return Err(client::last_error());
    }
    let mut size = 0;
    let mut count = 0;
    let known = file::GetFileSizeEx(file, &mut size) != 0 && size <= MOST;
    let mut bytes = alloc::vec![0; if known { size as usize } else { 0 }];
    let fine = known && (size == 0 || file::ReadFile(file, bytes.as_mut_ptr(), size as u32, &mut count, core::ptr::null_mut()) != 0);
    sync::CloseHandle(file);
    bytes.truncate(count as usize);
    if fine { Ok(bytes) } else { Err(BAD_MANIFEST) }
}
/// Das Manifest in einem Programm oder einer Bibliothek
unsafe fn embedded(module: u64, name: *const u16) -> Result<Vec<u8>, u32> {
    const MANIFEST: *const u16 = 24 as *const u16;
    let found = resource::FindResourceW(module, name, MANIFEST);
    if found.is_null() {
        return Err(NO_RESOURCE);
    }
    let (data, size) = (resource::LockResource(resource::LoadResource(module, found.cast())), resource::SizeofResource(module, found.cast()));
    if data.is_null() { Err(NO_RESOURCE) } else { Ok(core::slice::from_raw_parts(data.cast(), size as usize).to_vec()) }
}
unsafe fn create(flags: u32, source: *const u16, name: *const u16, module: u64) -> Result<u64, u32> {
    const DATA_ONLY: u32 = 2;
    let text = if flags & MODULE != 0 {
        embedded(module, name)?
    } else if source.is_null() {
        return Err(ERROR_INVALID_PARAMETER);
    } else if flags & RESOURCE != 0 {
        let module = module::LoadLibraryExW(source, 0, DATA_ONLY);
        if module == 0 {
            return Err(client::last_error());
        }
        let text = embedded(module, name);
        module::FreeLibrary(module);
        text?
    } else {
        read(source)?
    };
    if !is_manifest(&text) {
        return Err(BAD_MANIFEST);
    }
    let mut all = ALL.lock();
    let at = all.users.iter().position(|&users| users == 0).unwrap_or(all.users.len());
    if at == all.users.len() {
        all.users.push(0);
    }
    all.users[at] = 1;
    Ok(16 * (at as u64 + 1))
}
unsafe fn start<T>(wanted: *const Wanted<T>, text: impl Fn(*const T) -> Option<Vec<u16>>) -> u64 {
    // Bis zu den Flaggen muss es reichen, unbekannte gibt es nicht.
    if wanted.is_null() || ((*wanted).size as usize) < core::mem::offset_of!(Wanted<T>, processor) || (*wanted).flags & !0xff != 0 {
        fail(ERROR_INVALID_PARAMETER);
        return INVALID_HANDLE;
    }
    let has = |end: usize| (*wanted).size as usize >= end;
    let flags = (*wanted).flags;
    let source = text((*wanted).source);
    let name = if flags & RESOURCE != 0 && has(core::mem::offset_of!(Wanted<T>, name)) { (*wanted).resource } else { null() };
    let own = if name as usize >> 16 == 0 { None } else { text(name) };
    let name = own.as_ref().map_or(name.cast(), |name| name.as_ptr());
    let module = if flags & MODULE != 0 && has(size_of::<Wanted<T>>()) { (*wanted).module as u64 } else { 0 };
    create(flags, source.as_ref().map_or(null(), |source| source.as_ptr()), name, module).unwrap_or_else(|error| {
        fail(error);
        INVALID_HANDLE
    })
}
#[bridge::export]
pub unsafe extern "system" fn CreateActCtxW(wanted: *const Wanted<u16>) -> u64 {
    start(wanted, |text| (!text.is_null()).then(|| text::slice(text).iter().copied().chain([0]).collect()))
}
#[bridge::export]
pub unsafe extern "system" fn CreateActCtxA(wanted: *const Wanted<u8>) -> u64 {
    start(wanted, |text| (!text.is_null()).then(|| wide(text).into_iter().chain([0]).collect()))
}
#[bridge::export]
pub extern "system" fn AddRefActCtx(handle: u64) {
    change(handle, |users| *users += 1);
}
#[bridge::export]
pub extern "system" fn ReleaseActCtx(handle: u64) {
    change(handle, |users| *users -= 1);
}
/// `NULL` schaltet den des Programms ein.
#[bridge::export]
pub unsafe extern "system" fn ActivateActCtx(handle: u64, cookie: *mut u64) -> i32 {
    if cookie.is_null() || handle != 0 && !change(handle, |users| *users += 1) {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let mut all = ALL.lock();
    let own = all.next;
    all.next += 1;
    all.active.push((process::GetCurrentThreadId(), handle, own));
    cookie.write(own);
    1
}
/// Schaltet alles aus, was seit `cookie` dazukam. Ein Fremder darf hier nicht aufräumen.
#[bridge::export]
pub extern "system" fn DeactivateActCtx(_flags: u32, cookie: u64) -> i32 {
    let mut all = ALL.lock();
    let own = process::GetCurrentThreadId();
    if !all.active.iter().any(|active| active.0 == own && active.2 == cookie) {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let Contexts { users, active, .. } = &mut *all;
    active.retain(|&(thread, handle, at)| {
        let stays = thread != own || at < cookie;
        if let Some(users) = users.get_mut(place(handle)).filter(|users| !stays && **users > 0) {
            *users -= 1;
        }
        stays
    });
    1
}
#[bridge::export]
pub unsafe extern "system" fn GetCurrentActCtx(handle: *mut u64) -> i32 {
    if handle.is_null() {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let own = process::GetCurrentThreadId();
    let found = ALL.lock().active.iter().rev().find(|active| active.0 == own).map_or(0, |active| active.1);
    AddRefActCtx(found);
    handle.write(found);
    1
}
/// Umgeleitet ist nichts.
#[bridge::export]
pub extern "system" fn FindActCtxSectionStringW(_: nt::Values<5>) -> i32 {
    fail(KEY_NOT_FOUND)
}
#[bridge::export]
pub extern "system" fn FindActCtxSectionGuid(_: nt::Values<5>) -> i32 {
    fail(KEY_NOT_FOUND)
}
