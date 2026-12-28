// SPDX-License-Identifier: GPL-2.0-or-later
//! Etwas herunterladen: in eine Datei, in eine vorläufige oder als Datenstrom
use crate::*;
use alloc::{boxed::Box, vec, vec::Vec};
use client::kernel32::*;
use com::{address, drop_count, refuse as not_there, Guid, Table, NO_INTERFACE, UNKNOWN};
use core::{ptr::{null, null_mut}, sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst}};

#[bridge::import]
#[link(name = "wininet", kind = "raw-dylib")]
extern "system" {
    fn InternetOpenW(agent: *const u16, access: u32, proxy: *const u16, bypass: *const u16, flags: u32) -> u64;
    fn InternetOpenUrlW(session: u64, url: *const u16, headers: *const u16, length: u32, flags: u32, context: u64) -> u64;
    fn InternetReadFile(request: u64, buffer: *mut u8, length: u32, count: *mut u32) -> i32;
    fn InternetCloseHandle(handle: u64) -> i32;
    fn HttpQueryInfoW(request: u64, level: u32, buffer: *mut u8, length: *mut u32, index: *mut u32) -> i32;
}
#[bridge::import]
#[link(name = "ole32", kind = "raw-dylib")]
extern "system" {
    fn CreateStreamOnHGlobal(memory: u64, delete: i32, result: *mut u64) -> u32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetTempPathW(room: u32, path: *mut u16) -> u32;
    fn GetTempFileNameW(folder: *const u16, start: *const u16, number: u32, name: *mut u16) -> u32;
}
const ABORTED: u32 = 0x8000_4004;
const NOT_REACHED: u32 = 0x800c_0005;
const NOT_FOUND: u32 = 0x800c_0006;
const FAILED_LOAD: u32 = 0x800c_0008;
const TIMEOUT: u32 = 0x800c_000b;
const UNKNOWN_PROTOCOL: u32 = 0x800c_000d;
const BAD_CERTIFICATE: u32 = 0x800c_0019;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
struct Handle(u64);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { InternetCloseHandle(self.0) };
    }
}
/// Fehler von wininet in der Sprache von urlmon
fn told(error: u32) -> u32 {
    match error {
        12002 => TIMEOUT,
        12005 | 12006 => UNKNOWN_PROTOCOL,
        12017 => ABORTED,
        12037 | 12038 | 12044 | 12045 | 12157 | 12169 | 12175 => BAD_CERTIFICATE,
        12007 | 12029 | 12030 | 12031 | 12152 => NOT_REACHED,
        _ => 0x8007_0000 | error & 0xffff,
    }
}

/// Was das Programm währenddessen erfährt (`IBindStatusCallback`). Ohne Objekt passiert nichts.
struct Listener<'a> {
    object: u64,
    url: &'a [u16],
    binding: *mut Binding,
}
impl Listener<'_> {
    /// Sagt dem Programm, dass es losgeht, und fragt, was es will.
    unsafe fn start(&self) -> u32 {
        if self.object == 0 {
            return OK;
        }
        // BINDINFO. Uns gehen davon nur die Größe und die Art der Anfrage an.
        const VERB: usize = if cfg!(target_pointer_width = "64") { 44 } else { 24 };
        let (mut flags, mut about) = (0, [0u64; 16]);
        about[0] = if cfg!(target_pointer_width = "64") { 128 } else { 84 };
        bridge::call!(address(self.object, 8); unsafe extern "system" fn(u64, *mut u32, *mut u64) -> u32; self.object, &mut flags, about.as_mut_ptr());
        if (about.as_ptr() as *const u8).add(VERB).cast::<u32>().read() != 0 {
            return NOT_IMPLEMENTED; // nur Abrufen, kein Senden
        }
        let status = bridge::call!(address(self.object, 3); unsafe extern "system" fn(u64, u32, u64) -> u32; self.object, 0xff, self.binding as u64);
        if status == ABORTED || status == FAILED { status } else { OK }
    }
    /// `false`: Das Programm will nicht mehr.
    unsafe fn tell(&self, done: u32, most: u32, state: u32, text: *const u16) -> bool {
        if self.object == 0 {
            return true;
        }
        let status = bridge::call!(address(self.object, 6); unsafe extern "system" fn(u64, u32, u32, u32, *const u16) -> u32; self.object, done, most, state, text);
        status != ABORTED && !(*self.binding).stop.load(SeqCst)
    }
    unsafe fn stop(&self, status: u32) {
        if self.object != 0 {
            let status = if status == OK { NO } else { status };
            bridge::call!(address(self.object, 7); unsafe extern "system" fn(u64, u32, *const u16) -> u32; self.object, status, null());
        }
    }
}
impl Drop for Listener<'_> {
    fn drop(&mut self) {
        unsafe { binding_release(self.binding) };
    }
}
/// Damit kann das Programm von sich aus abbrechen (`IBinding`).
#[repr(C)]
struct Binding {
    table: &'static Table<9>,
    count: AtomicU32,
    stop: AtomicBool,
}
static BINDING: Table<9> = Table([binding_query as *const (), binding_hold as *const (), binding_release as *const (), binding_abort as *const (), not_there::<1> as *const (), not_there::<1> as *const (),
    not_there::<2> as *const (), not_there::<2> as *const (), not_there::<5> as *const ()]);
#[bridge::callback]
unsafe extern "system" fn binding_query(this: *mut Binding, kind: *const Guid, result: *mut u64) -> u32 {
    const BINDING: Guid = com::guid(0x79ea_c9c0, 0xbaf9, 0x11ce, [0x8c, 0x82, 0, 0xaa, 0, 0x4b, 0xa9, 0x0b]);
    if result.is_null() {
        return NULL_POINTER;
    }
    let known = [UNKNOWN, BINDING].contains(&*kind);
    result.write(if known { this as u64 } else { 0 });
    if !known {
        return NO_INTERFACE;
    }
    binding_hold(this);
    OK
}
unsafe extern "system" fn binding_hold(this: *mut Binding) -> u32 {
    (*this).count.fetch_add(1, SeqCst) + 1
}
unsafe extern "system" fn binding_release(this: *mut Binding) -> u32 {
    let left = drop_count(&(*this).count);
    if left == 0 {
        drop(Box::from_raw(this));
    }
    left
}
unsafe extern "system" fn binding_abort(this: *mut Binding) -> u32 {
    (*this).stop.store(true, SeqCst);
    OK
}

/// Angabe aus der Antwort als Zahl
unsafe fn number(request: u64, which: u32) -> Option<u32> {
    const NUMBER: u32 = 0x2000_0000;
    let (mut value, mut length) = (0u32, 4);
    (HttpQueryInfoW(request, which | NUMBER, (&raw mut value).cast(), &mut length, null_mut()) != 0).then_some(value)
}
/// Holt alles und reicht es stückweise weiter. `named` ist die Datei, in der es landet.
unsafe fn fetch(url: &str, listener: &Listener, named: Option<&[u16]>, take: &mut dyn FnMut(&[u8]) -> bool) -> u32 {
    const RELOAD: u32 = 0x8000_0000;
    const NO_WINDOWS: u32 = 0x200;
    if !matches!(shell::part(url, 1).as_deref(), Ok("http" | "https")) {
        return UNKNOWN_PROTOCOL;
    }
    let session = Handle(InternetOpenW(wide(&agent()).as_ptr(), 0, null(), null(), 0));
    let request = Handle(InternetOpenUrlW(session.0, listener.url.as_ptr(), null(), 0, RELOAD | NO_WINDOWS, 0));
    if request.0 == 0 {
        return told(client::last_error());
    }
    match number(request.0, 19) {
        Some(200..=299) => {}
        Some(404 | 410) => return NOT_FOUND,
        _ => return FAILED_LOAD,
    }
    let most = number(request.0, 5).unwrap_or(0);
    let (mut kind, mut length) = ([0u16; 200], 400);
    let is_named = HttpQueryInfoW(request.0, 1, kind.as_mut_ptr().cast(), &mut length, null_mut()) != 0;
    // Nur die Art selbst, ohne `; charset=...`
    let end = kind.iter().position(|&c| c == b';'.into()).unwrap_or(199);
    kind[end] = 0;
    if !listener.tell(0, 0, 38, null()) {
        return ABORTED;
    }
    let (mut buffer, mut done, mut state) = (vec![0u8; 0x1_0000], 0u32, 4);
    loop {
        let mut count = 0;
        if InternetReadFile(request.0, buffer.as_mut_ptr(), buffer.len() as u32, &mut count) == 0 {
            return told(client::last_error());
        }
        if state == 4 {
            // Nennt der Server keine Art, entscheiden Anfang und Endung. Sagt auch das nichts, nimmt Windows eine Webseite an.
            let guess = || wide(&mime::find(&buffer[..count as usize], url, "", false).filter(|kind| kind != "text/plain").unwrap_or_else(|| "text/html".into()));
            if !listener.tell(0, 0, 13, if is_named { kind.to_vec() } else { guess() }.as_ptr()) {
                return ABORTED;
            }
        }
        if count == 0 {
            break;
        }
        done = done.saturating_add(count);
        if !take(&buffer[..count as usize]) {
            return 0x8007_0000 | client::last_error() & 0xffff;
        }
        if !listener.tell(done, most.max(done), state, listener.url.as_ptr()) {
            return ABORTED;
        }
        state = 5;
    }
    // wininet gilt eine abgerissene Verbindung als Ende. Eine halbe Datei ist aber keine.
    if done < most {
        return FAILED_LOAD;
    }
    if named.is_some_and(|name| !listener.tell(done, done, 14, name.as_ptr())) || !listener.tell(done, done, 6, listener.url.as_ptr()) {
        return ABORTED;
    }
    OK
}
unsafe fn with_listener(url: &str, callback: u64, work: impl FnOnce(&Listener) -> u32) -> u32 {
    let binding = Box::into_raw(Box::new(Binding { table: &BINDING, count: AtomicU32::new(1), stop: AtomicBool::new(false) }));
    let wide = wide(url);
    let listener = Listener { object: callback, url: &wide, binding };
    let mut status = listener.start();
    if status == OK {
        status = work(&listener);
    }
    listener.stop(status);
    status
}
/// Lädt in eine Datei. Klappt es nicht, bleibt keine halbe zurück.
unsafe fn to_file(url: &str, path: &[u16], callback: u64) -> u32 {
    const WRITE: u32 = 0x4000_0000;
    const ALWAYS_NEW: u32 = 2;
    with_listener(url, callback, |listener| {
        if let Some(from) = shell::to_path(url) {
            return if CopyFileW(wide(&from).as_ptr(), path.as_ptr(), 0) != 0 { OK } else { NOT_FOUND };
        }
        // Erst mit dem ersten Stück anlegen: Antwortet der Server nicht, bleibt eine alte Datei, wie sie war.
        let mut file = 0;
        let mut open = || {
            if file == 0 {
                file = CreateFileW(path.as_ptr(), WRITE, 0, 0, ALWAYS_NEW, 0x80, 0);
            }
            file
        };
        let mut status = fetch(url, listener, Some(path), &mut |bytes| {
            let (file, mut count) = (open(), 0);
            file != client::NO_HANDLE && WriteFile(file, bytes.as_ptr(), bytes.len() as u32, &mut count, 0) != 0 && count as usize == bytes.len()
        });
        if status == OK && open() == client::NO_HANDLE {
            status = 0x8007_0000 | client::last_error() & 0xffff;
        }
        if file != 0 && file != client::NO_HANDLE {
            CloseHandle(file);
            if status != OK {
                DeleteFileW(path.as_ptr());
            }
        }
        status
    })
}
unsafe fn download(letters: Letters, url: *const u8, path: *const u8, callback: u64) -> u32 {
    let Some((url, path)) = text(letters, url).zip(text(letters, path)) else { return INVALID };
    to_file(&url, &wide(&path), callback)
}
#[bridge::export]
pub unsafe extern "system" fn URLDownloadToFileA(_caller: u64, url: *const u8, path: *const u8, _reserved: u32, callback: u64) -> u32 {
    download(A, url, path, callback)
}
#[bridge::export]
pub unsafe extern "system" fn URLDownloadToFileW(_caller: u64, url: *const u16, path: *const u16, _reserved: u32, callback: u64) -> u32 {
    download(W, url.cast(), path.cast(), callback)
}
/// Einen Zwischenspeicher haben wir nicht, dafür gibt es den Ordner für Vorläufiges.
unsafe fn to_cache(letters: Letters, url: *const u8, name: *mut u8, room: u32, callback: u64) -> u32 {
    let Some(url) = text(letters, url).filter(|_| !name.is_null()) else { return INVALID };
    let (mut folder, mut path) = ([0u16; 300], [0u16; 300]);
    if GetTempPathW(300, folder.as_mut_ptr()) == 0 || GetTempFileNameW(folder.as_ptr(), wide("url").as_ptr(), 0, path.as_mut_ptr()) == 0 {
        return 0x8007_0000 | client::last_error() & 0xffff;
    }
    let Some(reserved) = W.read(path.as_ptr().cast(), None) else { return FAILED };
    // Die Endung bleibt, sonst weiß niemand, womit man es öffnet.
    let last = url.split(['?', '#']).next().and_then(|url| url.rsplit('/').next()).unwrap_or("");
    let ending = last.rsplit_once('.').map(|one| one.1).filter(|ending| (1..=8).contains(&ending.len()) && ending.bytes().all(|c| c.is_ascii_alphanumeric()));
    let target = ending.map_or(reserved.clone(), |ending| alloc::format!("{reserved}.{ending}"));
    let mut status = to_file(&url, &wide(&target), callback);
    if status == OK && !letters.write(&target, name, room as usize * letters.size()).1 {
        DeleteFileW(wide(&target).as_ptr());
        status = 0x8007_007a;
    }
    if status != OK || target != reserved {
        DeleteFileW(path.as_ptr());
    }
    status
}
#[bridge::export]
pub unsafe extern "system" fn URLDownloadToCacheFileA(_caller: u64, url: *const u8, name: *mut u8, room: u32, _reserved: u32, callback: u64) -> u32 {
    to_cache(A, url, name, room, callback)
}
#[bridge::export]
pub unsafe extern "system" fn URLDownloadToCacheFileW(_caller: u64, url: *const u16, name: *mut u16, room: u32, _reserved: u32, callback: u64) -> u32 {
    to_cache(W, url.cast(), name.cast(), room, callback)
}
unsafe fn to_stream(letters: Letters, url: *const u8, result: *mut u64, callback: u64) -> u32 {
    if result.is_null() {
        return INVALID;
    }
    result.write(0);
    let Some(url) = text(letters, url) else { return INVALID };
    let mut stream = 0;
    let status = CreateStreamOnHGlobal(0, 1, &mut stream);
    if status != OK {
        return status;
    }
    let status = with_listener(&url, callback, |listener| fetch(&url, listener, None, &mut |bytes| {
        bridge::call!(address(stream, 4); unsafe extern "system" fn(u64, *const u8, u32, *mut u32) -> u32; stream, bytes.as_ptr(), bytes.len() as u32, null_mut()) == OK
    }));
    if status != OK {
        com::release(stream);
        return status;
    }
    // Zurück an den Anfang, das Programm will lesen.
    let seek: unsafe extern "system" fn(nt::Word, i64, u32, *mut i64) -> u32 = com::method(stream, 5);
    seek(stream as nt::Word, 0, 0, null_mut());
    result.write(stream);
    OK
}
#[bridge::export]
pub unsafe extern "system" fn URLOpenBlockingStreamA(_caller: u64, url: *const u8, result: *mut u64, _reserved: u32, callback: u64) -> u32 {
    to_stream(A, url, result, callback)
}
#[bridge::export]
pub unsafe extern "system" fn URLOpenBlockingStreamW(_caller: u64, url: *const u16, result: *mut u64, _reserved: u32, callback: u64) -> u32 {
    to_stream(W, url.cast(), result, callback)
}
