// SPDX-License-Identifier: GPL-2.0-or-later
//! Verknüpfungen als COM-Objekt: `IShellLinkW`, `IShellLinkA`, `IPersistFile`, `IPropertyStore` und `IShellLinkDataList` an einem Stück
//!
//! Den Inhalt der Datei kennt `ordner::link`. Das Ziel bleibt so, wie das Programm es genannt hat, auch mit `%windir%`.
use crate::{folder_path, places};
use alloc::{boxed::Box, vec::Vec};
use base::text::{from_ansi, from_utf16, slice, utf16, utf8};
use client::{kernel32::*, last_error, ntdll::*, Found, Mutex, NO_HANDLE};
use com::{give, guid, Guid, Table, FAILED, INVALID, NO, NOT_IMPLEMENTED, NO_INTERFACE, NO_MEMORY, NULL_POINTER, OK, UNKNOWN};
use core::{ptr::null_mut, sync::atomic::{AtomicU32, Ordering::SeqCst}};
use nt::Word;
use ordner::link::{length, read_any, write, Link, Property, ADMIN, CLASS, MOST, TEXT};

const SYSTEM: [u8; 8] = [0xc0, 0, 0, 0, 0, 0, 0, 0x46];
const STORE: Guid = guid(0x886d_8eeb, 0x8cf2, 0x4446, [0x8d, 0x02, 0xcd, 0xba, 0x1d, 0xbd, 0xcf, 0x99]);
/// Kennung einer Schnittstelle und die Stelle ihrer Tabelle im Objekt
const FACES: [(Guid, usize); 7] = [(UNKNOWN, 0), (guid(0x2_14f9, 0, 0, SYSTEM), 0), (guid(0x2_14ee, 0, 0, SYSTEM), 1),
    (guid(0x10c, 0, 0, SYSTEM), FILE), (guid(0x10b, 0, 0, SYSTEM), FILE), (STORE, PROPERTIES),
    (guid(0x45e2_b4ae, 0xb1c3, 0x11d0, [0xb9, 0x2f, 0x00, 0xa0, 0xc9, 0x03, 0x12, 0xe1]), DATA)];
const FILE: usize = 2;
const PROPERTIES: usize = 3;
const DATA: usize = 4;
const TOO_SMALL: u32 = 0x8007_007a;

#[repr(C)]
struct Shortcut {
    faces: [Face; 5],
    count: AtomicU32,
    state: Mutex<State>,
}
#[repr(transparent)]
struct Face(*const *const ());
#[derive(Default)]
struct State {
    link: Link,
    changed: bool,
    /// Mit welcher Datei es verbunden ist, ohne 0
    file: Vec<u16>,
    /// `Commit` schreibt gleich in die Datei.
    direct: bool,
}
unsafe fn own<'a, const AT: usize>(this: *mut Face) -> &'a Shortcut {
    &*this.sub(AT).cast::<Shortcut>()
}

unsafe extern "system" fn query<const AT: usize>(this: *mut Face, kind: *const Guid, result: *mut Word) -> u32 {
    if result.is_null() || kind.is_null() {
        return NULL_POINTER;
    }
    result.write(0);
    let Some(face) = FACES.iter().find(|face| face.0 == *kind) else { return NO_INTERFACE };
    hold::<AT>(this);
    result.write(this.sub(AT).add(face.1) as Word);
    OK
}
unsafe extern "system" fn hold<const AT: usize>(this: *mut Face) -> u32 {
    own::<AT>(this).count.fetch_add(1, SeqCst) + 1
}
unsafe extern "system" fn release<const AT: usize>(this: *mut Face) -> u32 {
    let left = com::drop_count(&own::<AT>(this).count);
    if left == 0 {
        drop(Box::from_raw(this.sub(AT).cast::<Shortcut>()));
    }
    left
}

/// Zeichen der beiden Fassungen von `IShellLink`
trait Unit: Copy + Default + PartialEq + 'static {
    /// Stelle der Tabelle im Objekt
    const AT: usize;
    fn wide(text: &[Self]) -> Vec<u16>;
    fn from(text: &[u16]) -> Vec<Self>;
}
impl Unit for u16 {
    const AT: usize = 0;
    fn wide(text: &[u16]) -> Vec<u16> {
        text.to_vec()
    }
    fn from(text: &[u16]) -> Vec<u16> {
        text.to_vec()
    }
}
impl Unit for u8 {
    const AT: usize = 1;
    fn wide(text: &[u8]) -> Vec<u16> {
        utf16(from_ansi(text)).collect()
    }
    fn from(text: &[u16]) -> Vec<u8> {
        utf8(from_utf16(text)).collect()
    }
}
unsafe fn face<'a, T: Unit>(this: *mut Face) -> &'a Shortcut {
    match T::AT {
        0 => own::<0>(this),
        _ => own::<1>(this),
    }
}
/// Schreibt, was in den Puffer passt. Fehlt etwas, sagt es das Ergebnis.
unsafe fn put<T: Unit>(text: &[u16], target: *mut T, size: i32) -> u32 {
    if target.is_null() || size <= 0 {
        return INVALID;
    }
    let text = T::from(text);
    let count = text.len().min(size as usize - 1);
    core::ptr::copy_nonoverlapping(text.as_ptr(), target, count);
    target.add(count).write(T::default());
    if count < text.len() { TOO_SMALL } else { OK }
}
/// Umgebungsvariablen einsetzen
unsafe fn expand(text: &[u16]) -> Vec<u16> {
    let name: Vec<u16> = text.iter().copied().chain([0]).collect();
    let mut full = alloc::vec![0u16; ExpandEnvironmentStringsW(name.as_ptr(), null_mut(), 0) as usize + 1];
    let length = ExpandEnvironmentStringsW(name.as_ptr(), full.as_mut_ptr(), full.len() as u32) as usize;
    full.truncate(length.clamp(1, full.len()) - 1);
    full
}
/// WIN32_FIND_DATA beginnt in beiden Fassungen mit denselben 44 Bytes, dann kommen 260 Zeichen Name und 14 für den kurzen.
unsafe extern "system" fn get_path<T: Unit>(this: *mut Face, target: *mut T, size: i32, found: *mut u8, flags: u32) -> u32 {
    const RAW: u32 = 4;
    let given = face::<T>(this).state.lock().link.target.clone();
    let path = expand(&given);
    if !found.is_null() {
        let mut data = Found::EMPTY;
        let name: Vec<u16> = path.iter().copied().chain([0]).collect();
        let search = if path.is_empty() { NO_HANDLE } else { FindFirstFileW(name.as_ptr(), &mut data) };
        if search != NO_HANDLE {
            FindClose(search);
        }
        core::ptr::write_bytes(found, 0, 44 + 274 * size_of::<T>());
        core::ptr::copy_nonoverlapping((&raw const data).cast::<u8>(), found, 44);
        put(data.name(), found.add(44).cast::<T>(), 260);
    }
    let answer = put(if flags & RAW != 0 { &given } else { &path }, target, size);
    if answer == OK && given.is_empty() { NO } else { answer }
}
/// Ein Pfad ohne Laufwerk gilt vom Schreibtisch aus, wie unter Windows.
unsafe extern "system" fn set_path<T: Unit>(this: *mut Face, path: *const T) -> u32 {
    if path.is_null() {
        return INVALID;
    }
    let mut path = T::wide(slice(path));
    if let Some(inner) = path.strip_prefix(&[34]) {
        path = inner.strip_suffix(&[34]).unwrap_or(inner).to_vec();
    }
    set_target(&mut face::<T>(this).state.lock(), path)
}
unsafe fn set_target(state: &mut State, mut path: Vec<u16>) -> u32 {
    let full = path.get(1) == Some(&58) || path.starts_with(&[92, 92]) || path.first() == Some(&37);
    if !path.is_empty() && !full {
        let Some(mut desktop) = folder_path(0x10) else { return FAILED };
        desktop.pop();
        path = ordner::names::join(&desktop, &path);
    }
    state.link.target = path;
    state.changed = true;
    OK
}
unsafe extern "system" fn get_list<T: Unit>(this: *mut Face, result: *mut *mut u8) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    let path = expand(&face::<T>(this).state.lock().link.target);
    result.write(if path.is_empty() { null_mut() } else { places::make(&path) });
    match (path.is_empty(), (*result).is_null()) {
        (true, _) => NO,
        (_, true) => NO_MEMORY,
        _ => OK,
    }
}
unsafe extern "system" fn set_list<T: Unit>(this: *mut Face, list: *const u8) -> u32 {
    let Some(path) = places::path(list) else { return INVALID };
    set_target(&mut face::<T>(this).state.lock(), path)
}
/// Welcher Text gemeint ist
type Which = fn(&mut Link) -> &mut Vec<u16>;
const TEXTS: [Which; 3] = [|link| &mut link.description, |link| &mut link.folder, |link| &mut link.arguments];
unsafe extern "system" fn get_text<T: Unit, const WHICH: usize>(this: *mut Face, target: *mut T, size: i32) -> u32 {
    let text = TEXTS[WHICH](&mut face::<T>(this).state.lock().link).clone();
    match put(&text, target, size) {
        TOO_SMALL => OK,
        answer => answer,
    }
}
unsafe extern "system" fn set_text<T: Unit, const WHICH: usize>(this: *mut Face, text: *const T) -> u32 {
    let mut state = face::<T>(this).state.lock();
    *TEXTS[WHICH](&mut state.link) = T::wide(slice(text));
    state.changed = true;
    OK
}
unsafe extern "system" fn get_keys<T: Unit>(this: *mut Face, result: *mut u16) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(face::<T>(this).state.lock().link.keys);
    OK
}
unsafe extern "system" fn set_keys<T: Unit>(this: *mut Face, keys: u32) -> u32 {
    let mut state = face::<T>(this).state.lock();
    (state.link.keys, state.changed) = (keys as u16, true);
    OK
}
unsafe extern "system" fn get_show<T: Unit>(this: *mut Face, result: *mut u32) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(face::<T>(this).state.lock().link.show);
    OK
}
unsafe extern "system" fn set_show<T: Unit>(this: *mut Face, show: u32) -> u32 {
    let mut state = face::<T>(this).state.lock();
    (state.link.show, state.changed) = (show, true);
    OK
}
unsafe extern "system" fn get_icon<T: Unit>(this: *mut Face, target: *mut T, size: i32, index: *mut i32) -> u32 {
    let (file, number) = face::<T>(this).state.lock().link.icon.clone().unwrap_or_default();
    if !index.is_null() {
        index.write(number);
    }
    match put(&file, target, size) {
        TOO_SMALL => OK,
        answer => answer,
    }
}
unsafe extern "system" fn set_icon<T: Unit>(this: *mut Face, file: *const T, index: i32) -> u32 {
    let file = T::wide(slice(file));
    let mut state = face::<T>(this).state.lock();
    state.link.icon = (!file.is_empty()).then_some((file, index));
    state.changed = true;
    OK
}
/// Ein verschobenes Ziel suchen wir nicht, wir sagen nur, ob es noch da ist.
unsafe extern "system" fn resolve<T: Unit>(this: *mut Face, _window: Word, _flags: u32) -> u32 {
    let path: Vec<u16> = expand(&face::<T>(this).state.lock().link.target).into_iter().chain([0]).collect();
    if path.len() == 1 || GetFileAttributesW(path.as_ptr()) != u32::MAX { OK } else { NO }
}
unsafe extern "system" fn class(_this: *mut Face, result: *mut Guid) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(CLASS);
    OK
}
unsafe extern "system" fn is_changed(this: *mut Face) -> u32 {
    if own::<FILE>(this).state.lock().changed { OK } else { NO }
}
/// Inhalt einer Datei, die auch andere offen haben dürfen. Der Fehler ist der von Windows.
pub unsafe fn load(path: &[u16]) -> Result<Vec<u8>, u32> {
    let name: Vec<u16> = path.iter().copied().chain([0]).collect();
    // GENERIC_READ, OPEN_EXISTING
    let file = CreateFileW(name.as_ptr(), 0x8000_0000, 7, 0, 3, 0, 0);
    if file == NO_HANDLE {
        return Err(last_error());
    }
    let (mut data, mut count) = (alloc::vec![0u8; MOST], 0);
    let good = ReadFile(file, data.as_mut_ptr(), data.len() as u32, &mut count, 0) != 0;
    let error = last_error();
    CloseHandle(file);
    data.truncate(count as usize);
    if good { Ok(data) } else { Err(error) }
}
/// Schreibt die Datei neu. Klappt es nicht ganz, bleibt keine halbe liegen.
unsafe fn store(path: &[u16], link: &Link) -> u32 {
    let full = expand(&link.target);
    let target: Vec<u16> = full.iter().copied().chain([0]).collect();
    let known = GetFileAttributesW(target.as_ptr());
    let Some(data) = write(link, &full, known != u32::MAX && known & 0x10 != 0) else { return INVALID };
    let name: Vec<u16> = path.iter().copied().chain([0]).collect();
    // GENERIC_WRITE, CREATE_ALWAYS
    let file = CreateFileW(name.as_ptr(), 0x4000_0000, 1, 0, 2, 0x80, 0);
    if file == NO_HANDLE {
        return 0x8007_0000 | last_error();
    }
    let mut count = 0;
    let good = WriteFile(file, data.as_ptr(), data.len() as u32, &mut count, 0) != 0 && count as usize == data.len();
    let error = last_error();
    CloseHandle(file);
    if !good {
        DeleteFileW(name.as_ptr());
        return if error == 0 { FAILED } else { 0x8007_0000 | error };
    }
    OK
}
unsafe fn load_into(state: &mut State, path: &[u16]) -> u32 {
    let data = match load(path) {
        Ok(data) => data,
        Err(error) => return 0x8007_0000 | error,
    };
    let Some(link) = read_any(&data, path) else { return FAILED };
    *state = State { link, file: path.to_vec(), direct: state.direct, changed: false };
    OK
}
unsafe extern "system" fn load_file(this: *mut Face, name: *const u16, _mode: u32) -> u32 {
    if name.is_null() {
        return INVALID;
    }
    load_into(&mut own::<FILE>(this).state.lock(), slice(name))
}
/// Ohne Namen geht es in die Datei von vorher. Gab es keine, ist nichts zu tun, das meldet auch Windows als Erfolg.
unsafe extern "system" fn save_file(this: *mut Face, name: *const u16, remember: i32) -> u32 {
    let mut state = own::<FILE>(this).state.lock();
    let path = if name.is_null() { state.file.clone() } else { slice(name).to_vec() };
    if path.is_empty() {
        return if name.is_null() { OK } else { INVALID };
    }
    let answer = store(&path, &state.link);
    if answer == OK {
        state.changed = false;
        if remember != 0 {
            state.file = path;
        }
    }
    answer
}
unsafe extern "system" fn saved(_this: *mut Face, _name: *const u16) -> u32 {
    OK
}
unsafe extern "system" fn current_file(this: *mut Face, result: *mut *mut u16) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(null_mut());
    let file = own::<FILE>(this).state.lock().file.clone();
    if file.is_empty() { NO } else { give(&file, result) }
}

/// PROPERTYKEY
#[repr(C)]
struct Key {
    set: Guid,
    number: u32,
}
/// PROPVARIANT. Der Wert ist so groß wie zwei Zeiger.
#[repr(C)]
struct Value {
    kind: u16,
    reserved: [u16; 3],
    value: [Word; 2],
}
/// Anders als Windows zählen wir nur die gespeicherten Eigenschaften, nicht auch die ausgerechneten wie das Ziel.
unsafe extern "system" fn count(this: *mut Face, result: *mut u32) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(own::<PROPERTIES>(this).state.lock().link.properties.len() as u32);
    OK
}
unsafe extern "system" fn key_at(this: *mut Face, at: u32, result: *mut Key) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    let state = own::<PROPERTIES>(this).state.lock();
    let Some(one) = state.link.properties.get(at as usize) else { return INVALID };
    result.write(Key { set: one.set, number: one.number });
    OK
}
unsafe extern "system" fn get_value(this: *mut Face, key: *const Key, result: *mut Value) -> u32 {
    if key.is_null() || result.is_null() {
        return NULL_POINTER;
    }
    result.write(Value { kind: 0, reserved: [0; 3], value: [0; 2] });
    let state = own::<PROPERTIES>(this).state.lock();
    // Was es nicht gibt, ist VT_EMPTY und kein Fehler.
    let Some(one) = state.link.properties.iter().find(|one| one.set == (*key).set && one.number == (*key).number) else { return OK };
    let target = (&raw mut (*result).value).cast::<u8>();
    match one.kind {
        TEXT => {
            let text: Vec<u16> = one.value.chunks_exact(2).map(|two| u16::from_le_bytes([two[0], two[1]])).collect();
            let answer = give(&text, target.cast());
            if answer != OK {
                return answer;
            }
        }
        72 => {
            let copy = RtlAllocateHeap(client::heap(), 0, one.value.len());
            if copy.is_null() {
                return NO_MEMORY;
            }
            core::ptr::copy_nonoverlapping(one.value.as_ptr(), copy, one.value.len());
            target.cast::<*mut u8>().write(copy);
        }
        _ => core::ptr::copy_nonoverlapping(one.value.as_ptr(), target, one.value.len()),
    }
    (*result).kind = one.kind;
    OK
}
/// VT_EMPTY nimmt die Eigenschaft weg. Arten, die wir nicht speichern können, lehnen wir ab.
unsafe extern "system" fn set_value(this: *mut Face, key: *const Key, value: *const Value) -> u32 {
    if key.is_null() || value.is_null() {
        return NULL_POINTER;
    }
    let (kind, place) = ((*value).kind, (&raw const (*value).value).cast::<u8>());
    let new = match length(kind) {
        _ if kind == 0 => None,
        None if kind != TEXT => return NOT_IMPLEMENTED,
        Some(16) | None if (*value).value[0] == 0 => return INVALID,
        None => Some(slice(place.cast::<*const u16>().read()).iter().flat_map(|unit| unit.to_le_bytes()).collect()),
        Some(16) => Some(core::slice::from_raw_parts(place.cast::<*const u8>().read(), 16).to_vec()),
        Some(length) => Some(core::slice::from_raw_parts(place, length).to_vec()),
    };
    let mut state = own::<PROPERTIES>(this).state.lock();
    let Key { set, number } = key.read();
    let all = &mut state.link.properties;
    let at = all.iter().position(|one| one.set == set && one.number == number);
    match (at, new) {
        (Some(at), Some(value)) => all[at] = Property { set, number, kind, value },
        (None, Some(value)) => all.push(Property { set, number, kind, value }),
        (Some(at), None) => drop(all.remove(at)),
        (None, None) => {}
    }
    state.changed = true;
    OK
}
unsafe extern "system" fn commit(this: *mut Face) -> u32 {
    let mut state = own::<PROPERTIES>(this).state.lock();
    if !state.direct {
        return OK;
    }
    let answer = store(&state.file, &state.link);
    state.changed &= answer != OK;
    answer
}

/// Von den Schaltern der Datei merken wir uns einen: mit Administratorrechten starten. Die übrigen ergeben sich aus dem Inhalt.
unsafe extern "system" fn get_flags(this: *mut Face, result: *mut u32) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    let state = own::<DATA>(this).state.lock();
    result.write(0x80 | if state.link.admin { ADMIN } else { 0 });
    OK
}
unsafe extern "system" fn set_flags(this: *mut Face, flags: u32) -> u32 {
    let mut state = own::<DATA>(this).state.lock();
    (state.link.admin, state.changed) = (flags & ADMIN != 0, true);
    OK
}
/// Eigene Blöcke fremder Programme bewahren wir nicht auf.
unsafe extern "system" fn copy_block(_this: *mut Face, _kind: u32, result: *mut Word) -> u32 {
    if !result.is_null() {
        result.write(0);
    }
    FAILED
}
unsafe extern "system" fn remove_block(_this: *mut Face, _kind: u32) -> u32 {
    OK
}

const fn table<T: Unit, const AT: usize>() -> Table<21> {
    Table([query::<AT> as *const (), hold::<AT> as *const (), release::<AT> as *const (), get_path::<T> as *const (), get_list::<T> as *const (),
        set_list::<T> as *const (), get_text::<T, 0> as *const (), set_text::<T, 0> as *const (), get_text::<T, 1> as *const (), set_text::<T, 1> as *const (),
        get_text::<T, 2> as *const (), set_text::<T, 2> as *const (), get_keys::<T> as *const (), set_keys::<T> as *const (), get_show::<T> as *const (),
        set_show::<T> as *const (), get_icon::<T> as *const (), set_icon::<T> as *const (), com::refuse::<3> as *const (), resolve::<T> as *const (),
        set_path::<T> as *const ()])
}
static WIDE: Table<21> = table::<u16, 0>();
static NARROW: Table<21> = table::<u8, 1>();
static FILES: Table<9> = Table([query::<FILE> as *const (), hold::<FILE> as *const (), release::<FILE> as *const (), class as *const (),
    is_changed as *const (), load_file as *const (), save_file as *const (), saved as *const (), current_file as *const ()]);
static STORES: Table<8> = Table([query::<PROPERTIES> as *const (), hold::<PROPERTIES> as *const (), release::<PROPERTIES> as *const (),
    count as *const (), key_at as *const (), get_value as *const (), set_value as *const (), commit as *const ()]);
static BLOCKS: Table<8> = Table([query::<DATA> as *const (), hold::<DATA> as *const (), release::<DATA> as *const (), com::refuse::<2> as *const (),
    copy_block as *const (), remove_block as *const (), get_flags as *const (), set_flags as *const ()]);

unsafe fn new(state: State, kind: *const Guid, result: *mut Word) -> u32 {
    let faces = [Face(WIDE.0.as_ptr()), Face(NARROW.0.as_ptr()), Face(FILES.0.as_ptr()), Face(STORES.0.as_ptr()), Face(BLOCKS.0.as_ptr())];
    let object = Box::into_raw(Box::new(Shortcut { faces, count: AtomicU32::new(1), state: Mutex::new(state) })).cast::<Face>();
    let answer = query::<0>(object, kind, result);
    release::<0>(object);
    answer
}
/// Für `CoCreateInstance` in ole32: eine neue, leere Verknüpfung
#[bridge::export]
pub unsafe extern "system" fn NyuShellLink(kind: *const Guid, result: *mut nt::Word) -> u32 {
    new(State { link: Link { show: 1, ..Link::default() }, ..State::default() }, kind, result)
}
/// Eigenschaften einer Datei. Speichern können wir sie nur in Verknüpfungen, andere Dateien lehnen wir ab.
#[bridge::export]
pub unsafe extern "system" fn SHGetPropertyStoreFromParsingName(name: *const u16, _context: u64, flags: u32, kind: *const Guid, result: *mut nt::Word) -> u32 {
    const WRITE: u32 = 2;
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(0);
    if name.is_null() || kind.is_null() {
        return INVALID;
    }
    let (path, mut state) = (slice(name), State { direct: flags & WRITE != 0, ..State::default() });
    if GetFileAttributesW(name) == u32::MAX {
        return 0x8007_0000 | last_error();
    }
    if !ordner::link::is_link(path) {
        return NOT_IMPLEMENTED;
    }
    match load_into(&mut state, path) {
        OK => new(state, kind, result),
        error => error,
    }
}
