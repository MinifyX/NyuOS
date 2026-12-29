// SPDX-License-Identifier: GPL-2.0-or-later
//! Verbunddateien für Programme: `IStorage`, `IStream` und was sie öffnet. Das Format und die Transaktionen stehen in der Kiste `verbund`,
//! hier sind die Objekte, die Schalter und die Dateien. Gemessen an echtem Windows, siehe `pruefung/src/compound.rs`.
use crate::{stream::Content, *};
use alloc::{boxed::Box, rc::Rc, string::String, sync::Arc, vec, vec::Vec};
use client::{Mutex, Overlapped};
use com::{drop_count, method, StreamState, Table, NO, NO_INTERFACE, OK, SEQUENTIAL, STREAM, UNKNOWN};
use core::sync::atomic::{AtomicU32, Ordering::SeqCst};
use verbund::{Access, Document, Fault, Handle, Kind, Name, Setup, Size, Source, ROOT};

type Result<T> = core::result::Result<T, Fault>;
const STORAGE: Guid = guid(11, 0, 0, SYSTEM);
const ROOT_STORAGE: Guid = guid(18, 0, 0, SYSTEM);
const LOCK_BYTES: Guid = guid(10, 0, 0, SYSTEM);
const ENUMERATION: Guid = guid(13, 0, 0, SYSTEM);

const BAD_POINTER: Fault = Fault(0x8003_0009);
const BAD_PARAMETER: Fault = Fault(0x8003_0057);
/// STG_S_CONVERTED
const CONVERTED: u32 = 0x3_0200;

// Schalter (STGM_…)
const WRITE: u32 = 1;
const BOTH: u32 = 2;
const ACCESS: u32 = 3;
const ALONE: u32 = 0x10;
const NO_WRITERS: u32 = 0x20;
const NO_READERS: u32 = 0x30;
const FREE: u32 = 0x40;
const SHARE: u32 = 0x70;
const CREATE: u32 = 0x1000;
const TRANSACTED: u32 = 0x1_0000;
const CONVERT: u32 = 0x2_0000;
const PRIORITY: u32 = 0x4_0000;
const NO_COPY: u32 = 0x20_0000;
const GONE_AT_END: u32 = 0x400_0000;
const SIMPLE: u32 = 0x800_0000;
/// Mehr Schalter für „Fertig“ gibt es nicht.
const COMMITS: u32 = 15;
const ONLY_CURRENT: u32 = 2;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLastError() -> u32;
    fn FlushFileBuffers(file: u64) -> i32;
    fn SetFilePointerEx(file: u64, distance: nt::FullSigned, new: *mut i64, from: u32) -> i32;
    fn SetEndOfFile(file: u64) -> i32;
    fn SetFileTime(file: u64, created: *const nt::Full, read: *const nt::Full, written: *const nt::Full) -> i32;
    fn LockFileEx(file: u64, flags: u32, reserved: u32, length: u32, length_high: u32, overlapped: *mut Overlapped) -> i32;
    fn UnlockFileEx(file: u64, reserved: u32, length: u32, length_high: u32, overlapped: *mut Overlapped) -> i32;
    fn GetTempPathW(size: u32, buffer: *mut u16) -> u32;
    fn GetTempFileNameW(folder: *const u16, prefix: *const u16, number: u32, result: *mut u16) -> u32;
    fn GetSystemTimeAsFileTime(time: *mut nt::Full);
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn RegisterClipboardFormatW(name: *const u16) -> u32;
    fn GetClipboardFormatNameW(format: u32, buffer: *mut u16, size: i32) -> i32;
}
fn now() -> u64 {
    let mut time = 0;
    unsafe { GetSystemTimeAsFileTime(&mut time) };
    time
}
fn code(done: Result<()>) -> u32 {
    done.err().map_or(OK, |fault| fault.0)
}
/// Fehler von Dateien heißen hier genauso, nur mit eigener Vorsilbe.
unsafe fn last() -> Fault {
    Fault(match GetLastError() {
        0 => com::FAILED,
        183 => Fault::EXISTS.0,
        38 => Fault::READ.0,
        112 => Fault::FULL.0,
        error => 0x8003_0000 | error & 0xffff,
    })
}

// Dateien
struct File(u64);
impl Drop for File {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}
fn at(place: u64) -> Overlapped {
    Overlapped { offset: [place as u32, (place >> 32) as u32], ..Default::default() }
}
/// Hier sperrt, wer in eine Datei schreibt, die auch andere offen haben. Inhalt steht dort nie.
const LOCK: u64 = 0x7fff_ffff;
/// Hier ist immer nur einer dran, der gerade öffnet.
const GATE: u64 = LOCK - 1;
/// Wer liest, hält das eine, und wer das anderen verbietet, das andere. Schreiben regelt schon die Datei selbst.
const READERS: u64 = LOCK - 2;
const NO_READING: u64 = LOCK - 3;
impl File {
    unsafe fn open(name: *const u16, access: u32, share: u32, how: u32, flags: u32) -> Result<Arc<File>> {
        match CreateFileW(name, access, share, 0, how, flags, 0) {
            u64::MAX => Err(last()),
            file => Ok(Arc::new(File(file))),
        }
    }
    /// Eine leere Datei auf Zeit, samt ihrem Namen
    unsafe fn temporary(keep: bool) -> Result<(Arc<File>, Vec<u16>)> {
        const DELETE_ON_CLOSE: u32 = 0x400_0000;
        const TEMPORARY: u32 = 0x100;
        let (mut folder, mut name) = ([0u16; 262], [0u16; 262]);
        let prefix = [b'v', b'b', b'd', 0].map(u16::from);
        if GetTempPathW(262, folder.as_mut_ptr()) == 0 || GetTempFileNameW(folder.as_ptr(), prefix.as_ptr(), 0, name.as_mut_ptr()) == 0 {
            return Err(last());
        }
        let file = File::open(name.as_ptr(), 0xc000_0000, 0, 3, TEMPORARY | if keep { 0 } else { DELETE_ON_CLOSE })?;
        Ok((file, base::text::slice(name.as_ptr()).to_vec()))
    }
    /// Zuletzt geändert, angelegt, zuletzt gelesen
    unsafe fn times(&self) -> [u64; 3] {
        let (mut created, mut read, mut written) = (0, 0, 0);
        GetFileTime(self.0, &mut created, &mut read, &mut written);
        [written, created, read]
    }
}
impl Source for File {
    fn size(&self) -> Result<u64> {
        let mut size = 0;
        unsafe { if GetFileSizeEx(self.0, &mut size) != 0 { Ok(size) } else { Err(last()) } }
    }
    fn read(&self, place: u64, target: &mut [u8]) -> Result<usize> {
        const END_OF_FILE: u32 = 38;
        let mut done = 0;
        while done < target.len() {
            let (mut where_to, mut count) = (at(place + done as u64), 0);
            let length = (target.len() - done).min(1 << 24) as u32;
            unsafe {
                if ReadFile(self.0, target[done..].as_mut_ptr(), length, &mut count, &raw mut where_to as u64) == 0 && GetLastError() != END_OF_FILE {
                    return Err(last());
                }
            }
            if count == 0 {
                break;
            }
            done += count as usize;
        }
        Ok(done)
    }
    fn write(&self, place: u64, data: &[u8]) -> Result<()> {
        let (mut where_to, mut count) = (at(place), 0);
        unsafe {
            if WriteFile(self.0, data.as_ptr(), data.len() as u32, &mut count, &raw mut where_to as u64) == 0 {
                return Err(last());
            }
        }
        if count as usize == data.len() { Ok(()) } else { Err(Fault::FULL) }
    }
    fn resize(&self, size: u64) -> Result<()> {
        unsafe { if SetFilePointerEx(self.0, size as i64, null_mut(), 0) != 0 && SetEndOfFile(self.0) != 0 { Ok(()) } else { Err(last()) } }
    }
    fn flush(&self) -> Result<()> {
        unsafe { if FlushFileBuffers(self.0) != 0 { Ok(()) } else { Err(last()) } }
    }
    fn lock(&self, on: bool) -> Result<()> {
        const EXCLUSIVE: u32 = 2;
        if on { self.hold(LOCK, EXCLUSIVE) } else { self.let_go(LOCK) }
    }
}
impl File {
    fn hold(&self, place: u64, flags: u32) -> Result<()> {
        unsafe { if LockFileEx(self.0, flags, 0, 1, 0, &mut at(place)) != 0 { Ok(()) } else { Err(last()) } }
    }
    fn let_go(&self, place: u64) -> Result<()> {
        unsafe { if UnlockFileEx(self.0, 0, 1, 0, &mut at(place)) != 0 { Ok(()) } else { Err(last()) } }
    }
    /// Meldet an, wie die Datei offen ist. Andere Programme dürfen sie immer lesen, nur als Verbunddatei öffnen vielleicht nicht. Die Sperren
    /// gelten, bis die Datei zu ist.
    fn claim(&self, mode: u32) -> Result<()> {
        const AT_ONCE: u32 = 1;
        const EXCLUSIVE: u32 = 2;
        let (reads, denies) = (access(mode).read, matches!(mode & SHARE, ALONE | NO_READERS));
        let free = |place| {
            self.hold(place, AT_ONCE | EXCLUSIVE).map_err(|_| Fault(0x8003_0021))?; // STG_E_LOCKVIOLATION
            self.let_go(place)
        };
        let work = || {
            if reads { free(NO_READING)? }
            if denies { free(READERS)? }
            if reads { self.hold(READERS, AT_ONCE)? }
            if denies { self.hold(NO_READING, AT_ONCE)? }
            Ok(())
        };
        self.hold(GATE, EXCLUSIVE)?;
        let done = work();
        self.let_go(GATE)?;
        done
    }
}

/// Ein fremdes `ILockBytes`
struct Bytes(u64);
impl Bytes {
    unsafe fn new(object: u64) -> Arc<Bytes> {
        com::hold(object);
        Arc::new(Bytes(object))
    }
    /// Wer etwas nicht kann, lehnt es ab. Beim Spülen und Kürzen macht das nichts.
    unsafe fn state(&self, flags: u32) -> Result<StreamState> {
        let mut state = StreamState::default();
        let answer = method::<unsafe extern "system" fn(nt::Word, *mut StreamState, u32) -> u32>(self.0, 9)(self.0 as nt::Word, &mut state, flags);
        if answer == OK { Ok(state) } else { Err(Fault(answer)) }
    }
}
impl Drop for Bytes {
    fn drop(&mut self) {
        unsafe { com::release(self.0) };
    }
}
impl Source for Bytes {
    fn size(&self) -> Result<u64> {
        unsafe { self.state(1).map(|state| state.size) }
    }
    fn read(&self, place: u64, target: &mut [u8]) -> Result<usize> {
        let mut count = 0;
        let answer = unsafe { bridge::call!(com::address(self.0, 3); unsafe extern "system" fn(u64, nt::Full, *mut u8, u32, *mut u32) -> u32; self.0, place, target.as_mut_ptr(), target.len() as u32, &mut count) };
        if answer >> 31 == 0 { Ok((count as usize).min(target.len())) } else { Err(Fault(answer)) }
    }
    fn write(&self, place: u64, data: &[u8]) -> Result<()> {
        let mut count = 0;
        let answer = unsafe { bridge::call!(com::address(self.0, 4); unsafe extern "system" fn(u64, nt::Full, *const u8, u32, *mut u32) -> u32; self.0, place, data.as_ptr(), data.len() as u32, &mut count) };
        match answer {
            _ if answer >> 31 != 0 => Err(Fault(answer)),
            _ if count as usize != data.len() => Err(Fault::FULL),
            _ => Ok(()),
        }
    }
    fn resize(&self, size: u64) -> Result<()> {
        let answer = unsafe { bridge::call!(com::address(self.0, 6); unsafe extern "system" fn(u64, nt::Full) -> u32; self.0, size) };
        if answer >> 31 == 0 { Ok(()) } else { Err(Fault(answer)) }
    }
    fn flush(&self) -> Result<()> {
        let answer = unsafe { method::<unsafe extern "system" fn(nt::Word) -> u32>(self.0, 5)(self.0 as nt::Word) };
        if answer >> 31 == 0 { Ok(()) } else { Err(Fault(answer)) }
    }
}

/// Eine offene Verbunddatei. Sie gehört allen Objekten darin, zu ist sie aber, sobald der oberste Speicher losgelassen ist.
struct Shared {
    inner: Mutex<Option<Inner>>,
}
struct Inner {
    document: Document,
    /// Name und Zeiten des obersten Speichers kommen von der Datei.
    name: Option<Vec<u16>>,
    file: Option<Arc<File>>,
}
impl Shared {
    fn with<T>(&self, work: impl FnOnce(&mut Document) -> Result<T>) -> Result<T> {
        self.inner.lock().as_mut().map_or(Err(Fault::GONE), |inner| work(&mut inner.document))
    }
}

/// Prüft die Schalter für eine ganze Datei. Heraus kommt, was `Stat` später davon zeigt.
fn whole_mode(mode: u32, creating: bool) -> Result<u32> {
    let (access, share, transacted) = (mode & ACCESS, mode & SHARE, mode & TRANSACTED != 0);
    if access == 3 || share > FREE {
        return Err(Fault::FLAG);
    }
    let alone = share == ALONE;
    let bad = if creating {
        access == 0 || !transacted && !alone || mode & (CREATE | CONVERT) == CREATE | CONVERT || mode & SIMPLE != 0 && mode & CREATE == 0
    } else {
        mode & (CREATE | CONVERT) != 0 || !transacted && !alone && !(access == 0 && (share == NO_WRITERS || mode & PRIORITY != 0))
    };
    if bad {
        return Err(Fault::FLAG);
    }
    if !creating && mode & GONE_AT_END != 0 {
        return Err(Fault::FUNCTION);
    }
    Ok(mode & (ACCESS | SHARE | TRANSACTED | PRIORITY | SIMPLE) | if share == 0 { FREE } else { 0 })
}
fn access(mode: u32) -> Access {
    Access { read: mode & ACCESS != WRITE, write: mode & ACCESS != 0 }
}
fn setup(mode: u32) -> Setup {
    Setup { access: access(mode), transacted: mode & TRANSACTED != 0, now }
}
/// Was andere mit derselben Datei tun dürfen. Lesen geht immer, darum sieht etwa `StgIsStorageFile` auch in eine offene Datei.
fn sharing(mode: u32) -> u32 {
    if matches!(mode & SHARE, ALONE | NO_WRITERS) { 1 } else { 3 }
}
fn root(document: Document, name: Option<Vec<u16>>, file: Option<Arc<File>>, mode: u32) -> u64 {
    storage(Arc::new(Shared { inner: Mutex::new(Some(Inner { document, name, file })) }), ROOT, mode)
}
unsafe fn full_name(name: *const u16) -> Vec<u16> {
    let mut buffer = vec![0u16; 1024];
    let length = GetFullPathNameW(name, 1024, buffer.as_mut_ptr(), null_mut()) as usize;
    if length == 0 || length >= 1024 {
        return base::text::slice(name).to_vec();
    }
    buffer.truncate(length);
    buffer
}
/// Den alten Inhalt einer Datei, die keine Verbunddatei war, in einen Strom legen
fn convert(document: &mut Document, folder: Handle, old: &[u8]) -> Result<()> {
    let name = Name::new(&"CONTENTS".encode_utf16().collect::<Vec<_>>())?;
    let stream = document.create_child(folder, name, Kind::Stream, Access { read: true, write: true }, false)?;
    let done = document.write(stream, 0, old);
    document.close(stream);
    done
}
fn content(source: &dyn Source) -> Result<Vec<u8>> {
    let size = usize::try_from(source.size()?).map_err(|_| Fault::NO_MEMORY)?;
    let mut old = Vec::new();
    old.try_reserve(size).map_err(|_| Fault::NO_MEMORY)?;
    old.resize(size, 0);
    let count = source.read(0, &mut old)?;
    old.truncate(count);
    Ok(old)
}
unsafe fn create_file(name: *const u16, given: u32, size: Size) -> Result<(u32, u64)> {
    let mode = whole_mode(given, true)?;
    let flags = if given & GONE_AT_END != 0 { 0x400_0000 } else { 0 };
    let (file, title) = if name.is_null() {
        File::temporary(flags == 0)?
    } else {
        let how = match given {
            // Was schon darin steht, bleibt, bis feststeht, dass sie frei ist.
            _ if given & (CREATE | CONVERT) != 0 => 4,
            _ => 1,
        };
        let file = File::open(name, 0xc000_0000, sharing(mode), how, flags)?;
        file.claim(mode)?;
        (file, full_name(name))
    };
    let old = if given & CONVERT != 0 { content(&*file)? } else { Vec::new() };
    let mut document = Document::create(file.clone(), size, setup(mode));
    if !old.is_empty() {
        convert(&mut document, ROOT, &old)?;
    }
    // Wo auch andere schreiben dürfen, bleibt die Datei bis zum ersten „Fertig“ leer, sonst steht gleich eine leere Verbunddatei da.
    let shared = !matches!(mode & SHARE, ALONE | NO_WRITERS);
    if shared && given & CREATE != 0 {
        file.resize(0)?;
    }
    if mode & TRANSACTED == 0 || old.is_empty() && !shared {
        document.commit(ROOT, false)?;
    }
    if shared {
        document.share(file.clone());
    }
    Ok((if old.is_empty() { OK } else { CONVERTED }, root(document, Some(title), Some(file), mode)))
}
unsafe fn open_file(name: *const u16, given: u32) -> Result<(Size, u64)> {
    let mode = whole_mode(given, false)?;
    let write = mode & ACCESS != 0;
    // Wer nur liest und niemanden sonst lesen lässt, muss beim Öffnen wirklich allein sein.
    if !write && matches!(mode & SHARE, ALONE | NO_READERS) {
        File::open(name, 0x8000_0000, if mode & SHARE == ALONE { 0 } else { 2 }, 3, 0)?;
    }
    let file = File::open(name, if write { 0xc000_0000 } else { 0x8000_0000 }, sharing(mode), 3, 0)?;
    file.claim(mode)?;
    // Darf inzwischen jemand anders schreiben, lesen wir aus einer Kopie.
    let copied = mode & TRANSACTED != 0 && given & NO_COPY == 0 && !matches!(mode & SHARE, ALONE | NO_WRITERS);
    let mut document = if copied {
        let (copy, _) = File::temporary(false)?;
        let locked = write && file.lock(true).is_ok();
        let done = copy_all(&*file, &*copy);
        if locked {
            let _ = file.lock(false);
        }
        done?;
        Document::open(copy, setup(mode))?
    } else {
        Document::open(file.clone(), setup(mode))?
    };
    if write && !matches!(mode & SHARE, ALONE | NO_WRITERS) {
        document.share(file.clone());
    }
    Ok((document.size(), root(document, Some(full_name(name)), Some(file), mode)))
}
fn copy_all(from: &dyn Source, to: &dyn Source) -> Result<()> {
    let (mut place, mut buffer) = (0, vec![0; 1 << 18]);
    loop {
        match from.read(place, &mut buffer)? {
            0 => return Ok(()),
            count => to.write(place, &buffer[..count])?,
        }
        place += buffer.len() as u64;
    }
}
/// Ein Ergebnis ist ein Objekt oder 0 und ein Fehler.
unsafe fn give(made: Result<(u32, u64)>, result: *mut u64) -> u32 {
    let (answer, object) = made.unwrap_or_else(|fault| (fault.0, 0));
    result.write(object);
    answer
}

#[bridge::export]
pub unsafe extern "system" fn StgCreateDocfile(name: *const u16, mode: u32, reserved: u32, result: *mut u64) -> u32 {
    if result.is_null() {
        return BAD_POINTER.0;
    }
    give(if reserved == 0 { create_file(name, mode, Size::Small) } else { Err(BAD_PARAMETER) }, result)
}
#[bridge::export]
pub unsafe extern "system" fn StgOpenStorage(name: *const u16, priority: u64, mode: u32, exclude: u64, reserved: u32, result: *mut u64) -> u32 {
    if result.is_null() {
        return BAD_POINTER.0;
    }
    let made = match () {
        _ if name.is_null() && priority == 0 => Err(Fault::NAME),
        _ if reserved != 0 => Err(BAD_PARAMETER),
        // Eine Datei zweimal, erst mit Vorrang und dann richtig, braucht heute niemand mehr.
        _ if priority != 0 => Err(Fault::FUNCTION),
        _ => open_file(name, mode).map(|(_, object)| (OK, object)),
    };
    let answer = give(made, result);
    if answer == OK { empty(result.read(), exclude) }
    answer
}
/// Was in der Liste steht, ist nach dem Öffnen leer. `names` ist ein `SNB`, eine Liste von Texten mit einer 0 am Ende.
unsafe fn empty(object: u64, names: u64) {
    let this = &*(object as *const Storage);
    let _ = this.shared.with(|document| {
        for name in listed(names) {
            match document.kind(this.handle, &name)? {
                Some(kind) => {
                    let new = document.create_child(this.handle, name, kind, Access { read: true, write: true }, false)?;
                    document.close(new);
                }
                None => continue,
            }
        }
        Ok(())
    });
}
unsafe fn listed(names: u64) -> Vec<Name> {
    if names == 0 {
        return Vec::new();
    }
    base::text::slice(names as *const nt::Word).iter().filter_map(|&name| Name::new(base::text::slice(client::sign(name) as *const u16)).ok()).collect()
}
const DOCFILE: u32 = 5;
const ANY: u32 = 4;
/// STGOPTIONS: Fassung, vorbehalten, Größe der Sektoren
unsafe fn options(options: *const u16) -> Result<Size> {
    match options.as_ref() {
        None => Ok(Size::Small),
        Some(1..=2) => match options.add(2).cast::<u32>().read() {
            512 => Ok(Size::Small),
            4096 => Ok(Size::Large),
            _ => Err(BAD_PARAMETER),
        },
        Some(_) => Err(BAD_PARAMETER),
    }
}
/// Fragt das neue Objekt nach der gewünschten Schnittstelle.
unsafe fn as_kind(made: Result<(u32, u64)>, kind: *const Guid, result: *mut u64) -> u32 {
    match made {
        Err(fault) => fault.0,
        Ok((answer, object)) => {
            let found = com::query(object, kind, result);
            com::release(object);
            if found == OK { answer } else { found }
        }
    }
}
#[bridge::export]
pub unsafe extern "system" fn StgCreateStorageEx(name: *const u16, mode: u32, format: u32, attributes: u32, given: *const u16, _security: u64, kind: *const Guid, result: *mut u64) -> u32 {
    if result.is_null() || kind.is_null() {
        return INVALID_ARGUMENT;
    }
    result.write(0);
    let made = match format {
        3 => return NO_INTERFACE,
        _ if attributes != 0 => Err(BAD_PARAMETER),
        // Nur wer ausdrücklich eine Verbunddatei will, darf die Sektoren wählen.
        0 => options(given).and_then(|size| if size == Size::Small { create_file(name, mode, size) } else { Err(BAD_PARAMETER) }),
        DOCFILE => options(given).and_then(|size| create_file(name, mode, size)),
        _ => Err(BAD_PARAMETER),
    };
    as_kind(made, kind, result)
}
#[bridge::export]
pub unsafe extern "system" fn StgOpenStorageEx(name: *const u16, mode: u32, format: u32, attributes: u32, given: *mut u16, _security: u64, kind: *const Guid, result: *mut u64) -> u32 {
    if result.is_null() || kind.is_null() {
        return INVALID_ARGUMENT;
    }
    result.write(0);
    if !matches!(format, 0 | ANY | DOCFILE) || attributes != 0 || format == 0 && !given.is_null() {
        return if format == 3 { NO_INTERFACE } else { BAD_PARAMETER.0 };
    }
    if name.is_null() {
        return Fault::NAME.0;
    }
    let made = open_file(name, mode).map(|(size, object)| {
        if !given.is_null() {
            given.add(2).cast::<u32>().write(if size == Size::Small { 512 } else { 4096 });
        }
        (OK, object)
    });
    as_kind(made, kind, result)
}
unsafe fn recognize(source: &dyn Source) -> u32 {
    let mut head = [0; verbund::HEAD];
    match source.read(0, &mut head) {
        Ok(count) => if verbund::is_one(&head[..count]) { OK } else { NO },
        Err(fault) => fault.0,
    }
}
#[bridge::export]
pub unsafe extern "system" fn StgIsStorageFile(name: *const u16) -> u32 {
    if name.is_null() {
        return Fault::NAME.0;
    }
    match File::open(name, 0x8000_0000, 7, 3, 0) {
        Ok(file) => recognize(&*file),
        Err(fault) => fault.0,
    }
}
#[bridge::export]
pub unsafe extern "system" fn StgIsStorageILockBytes(bytes: u64) -> u32 {
    if bytes == 0 { BAD_POINTER.0 } else { recognize(&*Bytes::new(bytes)) }
}
/// Ein eigenes `ILockBytes` nennt vielleicht einen Namen.
unsafe fn name_of(bytes: &Bytes) -> Option<Vec<u16>> {
    let state = bytes.state(0).ok().filter(|state| state.name != 0)?;
    let text = client::sign(state.name) as *mut u16;
    let name = base::text::slice(text).to_vec();
    CoTaskMemFree(text.cast());
    Some(name)
}
#[bridge::export]
pub unsafe extern "system" fn StgCreateDocfileOnILockBytes(bytes: u64, given: u32, reserved: u32, result: *mut u64) -> u32 {
    if result.is_null() || bytes == 0 {
        return BAD_POINTER.0;
    }
    let make = || {
        if reserved != 0 {
            return Err(BAD_PARAMETER);
        }
        let mode = whole_mode(given, true)?;
        let bytes = Bytes::new(bytes);
        if given & (CREATE | CONVERT) == 0 {
            return Err(Fault::EXISTS);
        }
        let old = if given & CONVERT != 0 { content(&*bytes)? } else { Vec::new() };
        if given & CREATE != 0 {
            bytes.resize(0)?;
        }
        let mut document = Document::create(bytes.clone(), Size::Small, setup(mode));
        if !old.is_empty() {
            convert(&mut document, ROOT, &old)?;
        }
        if mode & TRANSACTED == 0 || old.is_empty() {
            document.commit(ROOT, false)?;
        }
        Ok((if old.is_empty() { OK } else { CONVERTED }, root(document, name_of(&bytes), None, mode)))
    };
    give(make(), result)
}
#[bridge::export]
pub unsafe extern "system" fn StgOpenStorageOnILockBytes(bytes: u64, priority: u64, given: u32, exclude: u64, reserved: u32, result: *mut u64) -> u32 {
    if result.is_null() || bytes == 0 {
        return BAD_POINTER.0;
    }
    let make = || {
        if reserved != 0 {
            return Err(BAD_PARAMETER);
        }
        if priority != 0 {
            return Err(Fault::FUNCTION);
        }
        let mode = whole_mode(given, false)?;
        let bytes = Bytes::new(bytes);
        let document = Document::open(bytes.clone(), setup(mode))?;
        Ok((OK, root(document, name_of(&bytes), None, mode)))
    };
    let answer = give(make(), result);
    if answer == OK { empty(result.read(), exclude) }
    answer
}
#[bridge::export]
pub unsafe extern "system" fn StgSetTimes(name: *const u16, created: *const nt::Full, read: *const nt::Full, written: *const nt::Full) -> u32 {
    if name.is_null() {
        return Fault::NAME.0;
    }
    const WRITE_ATTRIBUTES: u32 = 0x100;
    match File::open(name, WRITE_ATTRIBUTES, 7, 3, 0) {
        Ok(file) => if SetFileTime(file.0, created, read, written) != 0 { OK } else { last().0 },
        Err(fault) => fault.0,
    }
}

// IStorage
#[repr(C)]
struct Storage {
    table: &'static Table<18>,
    /// `IRootStorage`, das gibt es nur ganz oben.
    switch: &'static Table<4>,
    count: AtomicU32,
    shared: Arc<Shared>,
    handle: Handle,
    mode: u32,
}
static STORAGE_TABLE: Table<18> = Table([storage_query as *const (), storage_hold as *const (), storage_release as *const (), storage_create_stream as *const (),
    storage_open_stream as *const (), storage_create_storage as *const (), storage_open_storage as *const (), storage_copy as *const (), storage_move as *const (),
    storage_commit as *const (), storage_revert as *const (), storage_list as *const (), storage_destroy as *const (), storage_rename as *const (),
    storage_times as *const (), storage_class as *const (), storage_bits as *const (), storage_state as *const ()]);
static SWITCH_TABLE: Table<4> = Table([switch_query as *const (), switch_hold as *const (), switch_release as *const (), switch_to as *const ()]);
fn storage(shared: Arc<Shared>, handle: Handle, mode: u32) -> u64 {
    Box::into_raw(Box::new(Storage { table: &STORAGE_TABLE, switch: &SWITCH_TABLE, count: AtomicU32::new(1), shared, handle, mode })) as u64
}
impl Storage {
    fn with<T>(&self, work: impl FnOnce(&mut Document, Handle) -> Result<T>) -> Result<T> {
        self.shared.with(|document| if document.is_there(self.handle) { work(document, self.handle) } else { Err(Fault::GONE) })
    }
}
#[bridge::callback]
unsafe extern "system" fn storage_query(this: *mut Storage, kind: *const Guid, result: *mut u64) -> u32 {
    if result.is_null() || kind.is_null() {
        return BAD_POINTER.0;
    }
    result.write(match *kind {
        UNKNOWN | STORAGE => this as u64,
        ROOT_STORAGE if (*this).handle == ROOT => &raw mut (*this).switch as u64,
        _ => {
            result.write(0);
            return NO_INTERFACE;
        }
    });
    storage_hold(this);
    OK
}
unsafe extern "system" fn storage_hold(this: *mut Storage) -> u32 {
    (*this).count.fetch_add(1, SeqCst) + 1
}
unsafe extern "system" fn storage_release(this: *mut Storage) -> u32 {
    let left = drop_count(&(*this).count);
    if left == 0 {
        let this = Box::from_raw(this);
        if this.handle == ROOT {
            // Die Datei geht zu, auch wenn darin noch etwas offen ist.
            let inner = this.shared.inner.lock().take();
            if let Some(mut inner) = inner {
                let _ = inner.document.finish();
            }
        } else {
            let _ = this.with(|document, handle| {
                document.close(handle);
                Ok(())
            });
        }
    }
    left
}
fn may_change(mode: u32) -> bool {
    mode & (WRITE | BOTH | TRANSACTED) != 0
}
/// Prüft die Schalter für etwas in einem Speicher.
fn inner_mode(mode: u32, kind: Kind, creating: bool) -> Result<()> {
    let (access, share) = (mode & ACCESS, mode & SHARE);
    let makes = mode & (CREATE | CONVERT);
    // Erst, was es auch bei einer ganzen Datei nicht gibt, dann, was nur hier nicht geht
    if access == 3 || share > FREE || makes == CREATE | CONVERT || !creating && makes != 0 || mode & TRANSACTED == 0 && share != ALONE && !(access == 0 && share == NO_WRITERS) {
        return Err(Fault::FLAG);
    }
    if share != ALONE || mode & GONE_AT_END != 0 || kind == Kind::Stream && mode & (TRANSACTED | CONVERT) != 0 {
        return Err(Fault::FUNCTION);
    }
    Ok(())
}
/// Mehr als sein Speicher darf ein Kind nicht. Mit einer Transaktion darf der alles ändern, er wird es nur nicht los.
fn within(parent: u32, mode: u32) -> Result<()> {
    let (outer, inner) = (access(parent), access(mode));
    if inner.read && !outer.read || inner.write && !may_change(parent) { Err(Fault::FLAG) } else { Ok(()) }
}
unsafe fn name_at(name: *const u16) -> Result<Name> {
    if name.is_null() { Err(Fault::NAME) } else { Name::new(base::text::slice(name)) }
}
unsafe fn create(this: *mut Storage, name: *const u16, mode: u32, reserved: [u32; 2], result: *mut u64, kind: Kind) -> u32 {
    if result.is_null() {
        return BAD_POINTER.0;
    }
    let make = || {
        if reserved != [0; 2] {
            return Err(BAD_PARAMETER);
        }
        let name = name_at(name)?;
        inner_mode(mode, kind, true)?;
        let (converted, handle) = (*this).with(|document, folder| {
            if !may_change((*this).mode) {
                return Err(Fault::DENIED);
            }
            within((*this).mode, mode)?;
            let old = document.kind(folder, &name)?;
            let mut content = None;
            // Ersetzt wird nur, was von derselben Art ist.
            if old.is_some() && !(mode & CREATE != 0 && old == Some(kind)) {
                if mode & CONVERT == 0 || old != Some(Kind::Stream) {
                    return Err(Fault::EXISTS);
                }
                let stream = document.open_child(folder, &name, Kind::Stream, Access { read: true, write: false }, false)?;
                let mut data = vec![0; usize::try_from(document.state(stream)?.size).map_err(|_| Fault::NO_MEMORY)?];
                let read = document.read(stream, 0, &mut data);
                document.close(stream);
                read?;
                content = Some(data);
            }
            let new = document.create_child(folder, name, kind, access(mode), mode & TRANSACTED != 0)?;
            if let Some(old) = &content {
                convert(document, new, old)?;
            }
            Ok((content.is_some(), new))
        })?;
        Ok((if converted { CONVERTED } else { OK }, object(this, handle, mode, kind)))
    };
    give(make(), result)
}
unsafe fn object(parent: *mut Storage, handle: Handle, mode: u32, kind: Kind) -> u64 {
    let (shared, mode) = ((*parent).shared.clone(), mode & (ACCESS | SHARE | TRANSACTED));
    match kind {
        Kind::Folder => storage(shared, handle, mode),
        Kind::Stream => stream(Rc::new(Opened { shared, handle }), 0, mode),
    }
}
unsafe fn open(this: *mut Storage, name: *const u16, mode: u32, reserved: u32, result: *mut u64, kind: Kind) -> u32 {
    if result.is_null() {
        return BAD_POINTER.0;
    }
    let make = || {
        if reserved != 0 {
            return Err(BAD_PARAMETER);
        }
        let name = name_at(name)?;
        inner_mode(mode, kind, false)?;
        let handle = (*this).with(|document, folder| {
            if !access((*this).mode).read {
                return Err(Fault::DENIED);
            }
            within((*this).mode, mode)?;
            document.open_child(folder, &name, kind, access(mode), mode & TRANSACTED != 0)
        })?;
        Ok((OK, object(this, handle, mode, kind)))
    };
    give(make(), result)
}
#[bridge::callback]
unsafe extern "system" fn storage_create_stream(this: *mut Storage, name: *const u16, mode: u32, first: u32, second: u32, result: *mut u64) -> u32 {
    create(this, name, mode, [first, second], result, Kind::Stream)
}
#[bridge::callback]
unsafe extern "system" fn storage_open_stream(this: *mut Storage, name: *const u16, _reserved: u64, mode: u32, second: u32, result: *mut u64) -> u32 {
    open(this, name, mode, second, result, Kind::Stream)
}
#[bridge::callback]
unsafe extern "system" fn storage_create_storage(this: *mut Storage, name: *const u16, mode: u32, first: u32, second: u32, result: *mut u64) -> u32 {
    create(this, name, mode, [first, second], result, Kind::Folder)
}
#[bridge::callback]
unsafe extern "system" fn storage_open_storage(this: *mut Storage, name: *const u16, _priority: u64, mode: u32, exclude: u64, reserved: u32, result: *mut u64) -> u32 {
    let answer = open(this, name, mode, reserved, result, Kind::Folder);
    if answer == OK { empty(result.read(), exclude) }
    answer
}

type Make = unsafe extern "system" fn(nt::Word, *const u16, u32, u32, u32, *mut nt::Word) -> u32;
/// Legt im Ziel etwas an. Es kann ein fremder Speicher sein, darum geht alles über seine Methoden.
unsafe fn make_in(target: u64, number: usize, name: &Name, mode: u32) -> Result<u64> {
    let text: Vec<u16> = name.text().iter().copied().chain([0]).collect();
    let mut result = 0;
    match method::<Make>(target, number)(target as nt::Word, text.as_ptr(), mode, 0, 0, &mut result) {
        answer if answer >> 31 == 0 => Ok(client::sign(result)),
        answer => Err(Fault(answer)),
    }
}
unsafe fn copy_stream(shared: &Shared, folder: Handle, name: &Name, target: u64, new: &Name, mode: u32) -> Result<()> {
    let stream = make_in(target, 3, new, mode)?;
    let (mut place, mut buffer, mut done) = (0, vec![0; 1 << 16], Ok(()));
    while done.is_ok() {
        // Ohne Sperre schreiben, das Ziel kann in derselben Datei liegen.
        let count = match shared.with(|document| document.peek(folder, name, place, &mut buffer)) {
            Ok(0) => break,
            Ok(count) => count,
            Err(fault) => {
                done = Err(fault);
                break;
            }
        };
        let mut written = 0;
        let answer = method::<unsafe extern "system" fn(nt::Word, *const u8, u32, *mut u32) -> u32>(stream, 4)(stream as nt::Word, buffer.as_ptr(), count as u32, &mut written);
        if answer >> 31 != 0 {
            done = Err(Fault(answer));
        }
        place += count as u64;
    }
    com::release(stream);
    done
}
/// Was `CopyTo` auslässt
struct Without {
    streams: bool,
    folders: bool,
}
unsafe fn copy_folder(shared: &Arc<Shared>, folder: Handle, target: u64, without: &Without, names: &[Name]) -> Result<()> {
    let state = shared.with(|document| document.state(folder))?;
    method::<unsafe extern "system" fn(nt::Word, *const Guid) -> u32>(target, 15)(target as nt::Word, &state.class);
    method::<unsafe extern "system" fn(nt::Word, u32, u32) -> u32>(target, 16)(target as nt::Word, state.bits, u32::MAX);
    if let Some(own) = as_own(target) {
        if Arc::ptr_eq(&own.shared, shared) && shared.with(|document| Ok(document.is_inside(own.handle, folder)))? {
            return Err(Fault::DENIED);
        }
    }
    let mut last = None;
    while let Some((name, state)) = shared.with(|document| document.next(folder, last.as_ref()))? {
        last = Some(name.clone());
        match state.kind {
            _ if names.contains(&name) => {}
            Kind::Stream if !without.streams => copy_stream(shared, folder, &name, target, &name, CREATE | WRITE | ALONE)?,
            Kind::Folder if !without.folders => copy_inner(shared, folder, &name, target, &name, without, true)?,
            _ => {}
        }
    }
    Ok(())
}
/// Einen Ordner samt Inhalt. Gibt es ihn im Ziel schon, kommt alles dazu.
unsafe fn copy_inner(shared: &Arc<Shared>, folder: Handle, name: &Name, target: u64, new: &Name, without: &Without, merge: bool) -> Result<()> {
    let inner = match make_in(target, 5, new, BOTH | ALONE) {
        Err(Fault::EXISTS) if merge => {
            let text: Vec<u16> = new.text().iter().copied().chain([0]).collect();
            let mut result = 0;
            let answer = method::<unsafe extern "system" fn(nt::Word, *const u16, nt::Word, u32, nt::Word, u32, *mut nt::Word) -> u32>(target, 6)(target as nt::Word, text.as_ptr(), 0, BOTH | ALONE, 0, 0, &mut result);
            if answer != OK {
                return Err(Fault(answer));
            }
            client::sign(result)
        }
        made => made?,
    };
    let done = match shared.with(|document| document.look(folder, name)) {
        Ok(from) => {
            let done = copy_folder(shared, from, inner, without, &[]);
            let _ = shared.with(|document| {
                document.close(from);
                Ok(())
            });
            done
        }
        Err(fault) => Err(fault),
    };
    com::release(inner);
    done
}
/// Ist das ein Speicher von hier?
unsafe fn as_own<'a>(object: u64) -> Option<&'a Storage> {
    ((object as *const *const Table<18>).read() == &raw const STORAGE_TABLE).then(|| &*(object as *const Storage))
}
#[bridge::callback]
unsafe extern "system" fn storage_copy(this: *mut Storage, count: u32, kinds: *const Guid, names: u64, target: u64) -> u32 {
    if target == 0 {
        return BAD_POINTER.0;
    }
    let kinds = if kinds.is_null() { &[][..] } else { core::slice::from_raw_parts(kinds, count as usize) };
    let without = Without { streams: kinds.contains(&STREAM), folders: kinds.contains(&STORAGE) };
    code((*this).with(|_, _| if access((*this).mode).read { Ok(()) } else { Err(Fault::DENIED) }).and_then(|()| copy_folder(&(*this).shared, (*this).handle, target, &without, &listed(names))))
}
#[bridge::callback]
unsafe extern "system" fn storage_move(this: *mut Storage, name: *const u16, target: u64, new: *const u16, flags: u32) -> u32 {
    let work = || {
        if target == 0 {
            return Err(BAD_POINTER);
        }
        if flags > 1 {
            return Err(Fault::FLAG);
        }
        let (name, new, handle, shared) = (name_at(name)?, name_at(new)?, (*this).handle, &(*this).shared);
        let kind = (*this).with(|document, folder| match document.kind(folder, &name)? {
            None => Err(Fault::MISSING),
            Some(_) if document.is_open(folder, &name) => Err(Fault::DENIED),
            Some(kind) => Ok(kind),
        })?;
        if as_own(target).is_some_and(|own| Arc::ptr_eq(&own.shared, shared) && own.handle == handle && name == new) {
            return Err(Fault::DENIED);
        }
        // Beim Kopieren kommt es zu dem dazu, was schon so heißt, beim Verschieben nicht.
        let copies = flags != 0;
        match kind {
            Kind::Stream => copy_stream(shared, handle, &name, target, &new, if copies { CREATE } else { 0 } | WRITE | ALONE).map_err(|fault| if copies && fault == Fault::EXISTS { Fault::MISSING } else { fault })?,
            Kind::Folder => copy_inner(shared, handle, &name, target, &new, &Without { streams: false, folders: false }, copies)?,
        }
        if flags == 0 { (*this).with(|document, folder| document.destroy(folder, &name)) } else { Ok(()) }
    };
    code(work())
}
unsafe extern "system" fn storage_commit(this: *mut Storage, flags: u32) -> u32 {
    if flags & !COMMITS != 0 {
        return Fault::FLAG.0;
    }
    code((*this).with(|document, handle| document.commit(handle, flags & ONLY_CURRENT != 0)))
}
unsafe extern "system" fn storage_revert(this: *mut Storage) -> u32 {
    code((*this).with(|document, handle| document.revert(handle)))
}
#[bridge::callback]
unsafe extern "system" fn storage_list(this: *mut Storage, first: u32, _second: u64, third: u32, result: *mut u64) -> u32 {
    if result.is_null() {
        return BAD_POINTER.0;
    }
    let make = || {
        if first != 0 || third != 0 {
            return Err(BAD_PARAMETER);
        }
        if !access((*this).mode).read {
            return Err(Fault::DENIED);
        }
        let above = (*this).with(|document, folder| document.above(folder))?;
        Ok((OK, entries((*this).shared.clone(), (*this).handle, above, None)))
    };
    give(make(), result)
}
unsafe extern "system" fn storage_destroy(this: *mut Storage, name: *const u16) -> u32 {
    code(name_at(name).and_then(|name| (*this).with(|document, folder| document.destroy(folder, &name))))
}
unsafe extern "system" fn storage_rename(this: *mut Storage, old: *const u16, new: *const u16) -> u32 {
    let work = || {
        let (old, new) = (name_at(old)?, name_at(new)?);
        (*this).with(|document, folder| document.rename(folder, &old, new))
    };
    code(work())
}
#[bridge::callback]
unsafe extern "system" fn storage_times(this: *mut Storage, name: *const u16, created: *const nt::Full, _read: *const nt::Full, changed: *const nt::Full) -> u32 {
    let time = |place: *const nt::Full| (!place.is_null()).then(|| place.read_unaligned());
    let work = || {
        let name = if name.is_null() { None } else { Some(name_at(name)?) };
        (*this).with(|document, folder| document.set_times(folder, name.as_ref(), time(created), time(changed)))
    };
    code(work())
}
unsafe extern "system" fn storage_class(this: *mut Storage, class: *const Guid) -> u32 {
    if class.is_null() {
        return BAD_POINTER.0;
    }
    code((*this).with(|document, handle| document.set_class(handle, *class)))
}
unsafe extern "system" fn storage_bits(this: *mut Storage, bits: u32, mask: u32) -> u32 {
    code((*this).with(|document, handle| document.set_bits(handle, bits, mask)))
}
/// Ein Name, den der Aufrufer freigibt, oder keiner
unsafe fn text_for(name: Option<&[u16]>, flags: u32) -> Result<nt::Word> {
    let mut text = null_mut();
    match name {
        Some(name) if flags == 0 => match com::give(name, &mut text) {
            OK => Ok(text as usize as nt::Word),
            _ => Err(Fault::NO_MEMORY),
        },
        _ => Ok(0),
    }
}
unsafe extern "system" fn storage_state(this: *mut Storage, result: *mut StreamState, flags: u32) -> u32 {
    if result.is_null() {
        return BAD_POINTER.0;
    }
    if flags > 1 {
        return Fault::FLAG.0;
    }
    if (*this).mode & SIMPLE != 0 {
        return Fault::FUNCTION.0;
    }
    let work = || {
        let shared = &(*this).shared;
        let inner = shared.inner.lock();
        let inner = inner.as_ref().ok_or(Fault::GONE)?;
        let state = inner.document.state((*this).handle)?;
        let (name, times) = if (*this).handle == ROOT {
            (text_for(inner.name.as_deref(), flags)?, inner.file.as_ref().map_or([0; 3], |file| file.times()))
        } else {
            (text_for(Some(inner.document.name((*this).handle)?.text()), flags)?, [state.changed, state.created, 0])
        };
        result.write(StreamState { name, kind: 1, times, mode: (*this).mode, class: state.class, bits: state.bits, ..Default::default() });
        Ok(())
    };
    code(work())
}

// IRootStorage: dasselbe Objekt, nur eine andere Tabelle
unsafe fn from_switch(this: u64) -> *mut Storage {
    (this - core::mem::offset_of!(Storage, switch) as u64) as *mut Storage
}
#[bridge::callback]
unsafe extern "system" fn switch_query(this: u64, kind: *const Guid, result: *mut u64) -> u32 {
    com::query(from_switch(this) as u64, kind, result)
}
#[bridge::callback]
unsafe extern "system" fn switch_hold(this: u64) -> u32 {
    storage_hold(from_switch(this))
}
#[bridge::callback]
unsafe extern "system" fn switch_release(this: u64) -> u32 {
    storage_release(from_switch(this))
}
#[bridge::callback]
unsafe extern "system" fn switch_to(this: u64, name: *const u16) -> u32 {
    let work = || {
        if name.is_null() {
            return Err(Fault::NAME);
        }
        let this = from_switch(this);
        let shared = &(*this).shared;
        let mut inner = shared.inner.lock();
        let inner = inner.as_mut().ok_or(Fault::GONE)?;
        let file = File::open(name, 0xc000_0000, sharing((*this).mode), 2, 0)?;
        inner.document.switch(file.clone())?;
        inner.name = Some(full_name(name));
        inner.file = Some(file);
        Ok(())
    };
    code(work())
}

// IStream
/// Kopien eines Stroms teilen ihn sich. Zu ist er mit der letzten.
struct Opened {
    shared: Arc<Shared>,
    handle: Handle,
}
impl Drop for Opened {
    fn drop(&mut self) {
        let _ = self.shared.with(|document| {
            document.close(self.handle);
            Ok(())
        });
    }
}
#[repr(C)]
struct Stream {
    table: &'static Table<14>,
    count: AtomicU32,
    opened: Rc<Opened>,
    place: Mutex<u64>,
    mode: u32,
}
static STREAM_TABLE: Table<14> = Table([stream_query as *const (), stream_hold as *const (), stream_release as *const (), stream_read as *const (),
    stream_write as *const (), stream_seek as *const (), stream_resize as *const (), stream_copy as *const (), stream_commit as *const (),
    stream_revert as *const (), stream_lock as *const (), stream_lock as *const (), stream_state as *const (), stream_clone as *const ()]);
fn stream(opened: Rc<Opened>, place: u64, mode: u32) -> u64 {
    Box::into_raw(Box::new(Stream { table: &STREAM_TABLE, count: AtomicU32::new(1), opened, place: Mutex::new(place), mode })) as u64
}
impl Stream {
    fn with<T>(&self, work: impl FnOnce(&mut Document, Handle) -> Result<T>) -> Result<T> {
        self.opened.shared.with(|document| if document.is_there(self.opened.handle) { work(document, self.opened.handle) } else { Err(Fault::GONE) })
    }
}
#[bridge::callback]
unsafe extern "system" fn stream_query(this: *mut Stream, kind: *const Guid, result: *mut u64) -> u32 {
    if result.is_null() || kind.is_null() {
        return BAD_POINTER.0;
    }
    let known = [UNKNOWN, SEQUENTIAL, STREAM].contains(&*kind);
    result.write(if known { this as u64 } else { 0 });
    if !known {
        return NO_INTERFACE;
    }
    stream_hold(this);
    OK
}
unsafe extern "system" fn stream_hold(this: *mut Stream) -> u32 {
    (*this).count.fetch_add(1, SeqCst) + 1
}
unsafe extern "system" fn stream_release(this: *mut Stream) -> u32 {
    let left = drop_count(&(*this).count);
    if left == 0 {
        drop(Box::from_raw(this));
    }
    left
}
/// Gibt an, wie viele Bytes es wurden, und sonst 0 und den Fehler.
unsafe fn counted(done: Result<usize>, count: *mut u32) -> u32 {
    if !count.is_null() {
        count.write(done.unwrap_or(0) as u32);
    }
    code(done.map(|_| ()))
}
unsafe extern "system" fn stream_read(this: *mut Stream, target: *mut u8, length: u32, count: *mut u32) -> u32 {
    let work = || {
        if target.is_null() {
            return Err(BAD_POINTER);
        }
        let mut place = (*this).place.lock();
        let got = (*this).with(|document, handle| document.read(handle, *place, core::slice::from_raw_parts_mut(target, length as usize)))?;
        *place += got as u64;
        Ok(got)
    };
    counted(work(), count)
}
unsafe extern "system" fn stream_write(this: *mut Stream, source: *const u8, length: u32, count: *mut u32) -> u32 {
    let work = || {
        if source.is_null() {
            return Err(BAD_POINTER);
        }
        let mut place = (*this).place.lock();
        (*this).with(|document, handle| document.write(handle, *place, core::slice::from_raw_parts(source, length as usize)))?;
        *place += u64::from(length);
        Ok(length as usize)
    };
    counted(work(), count)
}
#[bridge::callback]
unsafe extern "system" fn stream_seek(this: *mut Stream, by: nt::FullSigned, from: u32, result: *mut nt::Full) -> u32 {
    let work = || {
        let mut place = (*this).place.lock();
        let start = (*this).with(|document, handle| match from {
            0 => Ok(0),
            1 => Ok(*place),
            2 => Ok(document.state(handle)?.size),
            _ => Err(Fault::FUNCTION),
        })?;
        // Vom Anfang aus zählt Windows ohne Vorzeichen, aber so weit hinaus kommt niemand.
        *place = i64::try_from(start).ok().and_then(|start| start.checked_add(by)).and_then(|new| u64::try_from(new).ok()).ok_or(Fault::FUNCTION)?;
        Ok(*place)
    };
    let done = work();
    if !result.is_null() {
        result.write_unaligned(done.unwrap_or(0));
    }
    code(done.map(|_| ()))
}
#[bridge::callback]
unsafe extern "system" fn stream_resize(this: *mut Stream, size: nt::Full) -> u32 {
    code((*this).with(|document, handle| document.resize(handle, size)))
}
#[bridge::callback]
unsafe extern "system" fn stream_copy(this: *mut Stream, target: u64, length: nt::Full, got: *mut nt::Full, put: *mut nt::Full) -> u32 {
    for place in [got, put] {
        if !place.is_null() {
            place.write_unaligned(0);
        }
    }
    com::pour(this as u64, target, length, got, put)
}
unsafe extern "system" fn stream_commit(this: *mut Stream, flags: u32) -> u32 {
    if flags & !COMMITS != 0 {
        return Fault::FLAG.0;
    }
    // Ein Strom schreibt immer direkt in seinen Speicher.
    code((*this).with(|_, _| Ok(())))
}
unsafe extern "system" fn stream_revert(this: *mut Stream) -> u32 {
    code((*this).with(|_, _| Ok(())))
}
#[bridge::callback]
unsafe extern "system" fn stream_lock(_this: u64, _start: nt::Full, _length: nt::Full, _kind: u32) -> u32 {
    Fault::FUNCTION.0
}
unsafe extern "system" fn stream_state(this: *mut Stream, result: *mut StreamState, flags: u32) -> u32 {
    if result.is_null() {
        return BAD_POINTER.0;
    }
    if flags > 1 {
        return Fault::FLAG.0;
    }
    code((*this).with(|document, handle| {
        let name = text_for(Some(document.name(handle)?.text()), flags)?;
        result.write(StreamState { name, kind: 2, size: document.state(handle)?.size, mode: (*this).mode, ..Default::default() });
        Ok(())
    }))
}
#[bridge::callback]
unsafe extern "system" fn stream_clone(this: *mut Stream, result: *mut u64) -> u32 {
    if result.is_null() {
        return BAD_POINTER.0;
    }
    let place = *(*this).place.lock();
    give((*this).with(|_, _| Ok(())).map(|()| (OK, stream((*this).opened.clone(), place, (*this).mode))), result)
}

// IEnumSTATSTG
#[repr(C)]
struct Entries {
    table: &'static Table<7>,
    count: AtomicU32,
    shared: Arc<Shared>,
    folder: Handle,
    /// Ordner darüber und eigener Name. Auch wenn der Speicher schon zu ist, geht die Aufzählung weiter.
    above: Option<(Handle, Name)>,
    /// Der zuletzt genannte. Kommt dahinter etwas Neues dazu, wird es noch genannt.
    last: Mutex<Option<Name>>,
}
static ENTRIES_TABLE: Table<7> = Table([entries_query as *const (), entries_hold as *const (), entries_release as *const (), entries_next as *const (),
    entries_skip as *const (), entries_reset as *const (), entries_clone as *const ()]);
fn entries(shared: Arc<Shared>, folder: Handle, above: Option<(Handle, Name)>, last: Option<Name>) -> u64 {
    Box::into_raw(Box::new(Entries { table: &ENTRIES_TABLE, count: AtomicU32::new(1), shared, folder, above, last: Mutex::new(last) })) as u64
}
#[bridge::callback]
unsafe extern "system" fn entries_query(this: *mut Entries, kind: *const Guid, result: *mut u64) -> u32 {
    if result.is_null() || kind.is_null() {
        return BAD_POINTER.0;
    }
    let known = [UNKNOWN, ENUMERATION].contains(&*kind);
    result.write(if known { this as u64 } else { 0 });
    if !known {
        return NO_INTERFACE;
    }
    entries_hold(this);
    OK
}
unsafe extern "system" fn entries_hold(this: *mut Entries) -> u32 {
    (*this).count.fetch_add(1, SeqCst) + 1
}
unsafe extern "system" fn entries_release(this: *mut Entries) -> u32 {
    let left = drop_count(&(*this).count);
    if left == 0 {
        drop(Box::from_raw(this));
    }
    left
}
/// Geht einen Eintrag weiter.
unsafe fn step(this: *mut Entries) -> Result<Option<(Name, verbund::State)>> {
    let mut last = (*this).last.lock();
    let next = (*this).shared.with(|document| match &(*this).above {
        Some((above, name)) if !document.is_there((*this).folder) => {
            let folder = document.look(*above, name).map_err(|_| Fault::GONE)?;
            let next = document.next(folder, last.as_ref());
            document.close(folder);
            next
        }
        _ => document.next((*this).folder, last.as_ref()),
    })?;
    if let Some((name, _)) = &next {
        *last = Some(name.clone());
    }
    Ok(next)
}
unsafe extern "system" fn entries_next(this: *mut Entries, wanted: u32, target: *mut StreamState, got: *mut u32) -> u32 {
    if target.is_null() {
        return BAD_POINTER.0;
    }
    if got.is_null() && wanted != 1 {
        return BAD_PARAMETER.0;
    }
    let mut count = 0;
    let mut answer = OK;
    while count < wanted {
        match step(this) {
            Ok(Some((name, state))) => {
                let text = text_for(Some(name.text()), 0).unwrap_or(0);
                let kind = if state.kind == Kind::Folder { 1 } else { 2 };
                // Wann zuletzt gelesen wurde, steht nicht in der Datei.
                target.add(count as usize).write(StreamState { name: text, kind, size: state.size, times: [state.changed, state.created, state.changed], class: state.class, bits: state.bits, ..Default::default() });
                count += 1;
            }
            Ok(None) => {
                answer = NO;
                break;
            }
            Err(fault) => {
                answer = fault.0;
                break;
            }
        }
    }
    if !got.is_null() {
        got.write(count);
    }
    answer
}
unsafe extern "system" fn entries_skip(this: *mut Entries, count: u32) -> u32 {
    for _ in 0..count {
        match step(this) {
            Ok(Some(_)) => {}
            Ok(None) => return NO,
            Err(fault) => return fault.0,
        }
    }
    OK
}
unsafe extern "system" fn entries_reset(this: *mut Entries) -> u32 {
    *(*this).last.lock() = None;
    OK
}
#[bridge::callback]
unsafe extern "system" fn entries_clone(this: *mut Entries, result: *mut u64) -> u32 {
    if result.is_null() {
        return BAD_POINTER.0;
    }
    let last = (*this).last.lock().clone();
    result.write(entries((*this).shared.clone(), (*this).folder, (*this).above.clone(), last));
    OK
}

// ILockBytes im Arbeitsspeicher
#[repr(C)]
struct Block {
    table: &'static Table<10>,
    count: AtomicU32,
    content: Mutex<Content>,
}
static BLOCK_TABLE: Table<10> = Table([block_query as *const (), block_hold as *const (), block_release as *const (), block_read as *const (),
    block_write as *const (), block_flush as *const (), block_resize as *const (), block_lock as *const (), block_lock as *const (), block_state as *const ()]);
#[bridge::export]
pub unsafe extern "system" fn CreateILockBytesOnHGlobal(memory: u64, delete: i32, result: *mut u64) -> u32 {
    if result.is_null() {
        return INVALID_ARGUMENT;
    }
    result.write(0);
    let Some(content) = Content::new(memory, delete != 0) else { return com::NO_MEMORY };
    result.write(Box::into_raw(Box::new(Block { table: &BLOCK_TABLE, count: AtomicU32::new(1), content: Mutex::new(content) })) as u64);
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GetHGlobalFromILockBytes(bytes: u64, result: *mut u64) -> u32 {
    if bytes == 0 || result.is_null() || (bytes as *const *const Table<10>).read() != &raw const BLOCK_TABLE {
        return INVALID_ARGUMENT;
    }
    result.write((*(bytes as *const Block)).content.lock().memory);
    OK
}
#[bridge::callback]
unsafe extern "system" fn block_query(this: *mut Block, kind: *const Guid, result: *mut u64) -> u32 {
    if result.is_null() || kind.is_null() {
        return BAD_POINTER.0;
    }
    let known = [UNKNOWN, LOCK_BYTES].contains(&*kind);
    result.write(if known { this as u64 } else { 0 });
    if !known {
        return NO_INTERFACE;
    }
    block_hold(this);
    OK
}
unsafe extern "system" fn block_hold(this: *mut Block) -> u32 {
    (*this).count.fetch_add(1, SeqCst) + 1
}
unsafe extern "system" fn block_release(this: *mut Block) -> u32 {
    let left = drop_count(&(*this).count);
    if left == 0 {
        drop(Box::from_raw(this));
    }
    left
}
#[bridge::callback]
unsafe extern "system" fn block_read(this: *mut Block, place: nt::Full, target: *mut u8, length: u32, count: *mut u32) -> u32 {
    if target.is_null() {
        return BAD_POINTER.0;
    }
    let content = (*this).content.lock();
    let start = place.min(content.size as u64) as usize;
    let length = (content.size - start).min(length as usize);
    core::ptr::copy((content.memory as *const u8).add(start), target, length);
    counted(Ok(length), count)
}
#[bridge::callback]
unsafe extern "system" fn block_write(this: *mut Block, place: nt::Full, source: *const u8, length: u32, count: *mut u32) -> u32 {
    if source.is_null() {
        return BAD_POINTER.0;
    }
    let mut content = (*this).content.lock();
    let end = place.checked_add(length.into()).filter(|&end| end <= u32::MAX.into()).map(|end| end as usize);
    let done = match end {
        Some(end) if end <= content.size || content.resize(end) => {
            core::ptr::copy(source, (content.memory as *mut u8).add(place as usize), length as usize);
            Ok(length as usize)
        }
        _ => Err(Fault::FULL),
    };
    counted(done, count)
}
/// Es benutzt ihn nur dieses Programm, da gibt es nichts zu sperren.
#[bridge::callback]
extern "system" fn block_lock(_this: u64, _start: nt::Full, _length: nt::Full, _kind: u32) -> u32 {
    OK
}
extern "system" fn block_flush(_this: *mut Block) -> u32 {
    OK
}
#[bridge::callback]
unsafe extern "system" fn block_resize(this: *mut Block, size: nt::Full) -> u32 {
    if size <= u32::MAX.into() && (*this).content.lock().resize(size as usize) { OK } else { Fault::FULL.0 }
}
unsafe extern "system" fn block_state(this: *mut Block, result: *mut StreamState, _flags: u32) -> u32 {
    if result.is_null() {
        return BAD_POINTER.0;
    }
    result.write(StreamState { kind: 3, size: (*this).content.lock().size as u64, ..Default::default() });
    OK
}

// Klasse und Art eines Speichers
#[bridge::export]
pub unsafe extern "system" fn WriteClassStg(storage: u64, class: *const Guid) -> u32 {
    if storage == 0 {
        return INVALID_ARGUMENT;
    }
    method::<unsafe extern "system" fn(nt::Word, *const Guid) -> u32>(storage, 15)(storage as nt::Word, class)
}
#[bridge::export]
pub unsafe extern "system" fn ReadClassStg(storage: u64, class: *mut Guid) -> u32 {
    if storage == 0 || class.is_null() {
        return INVALID_ARGUMENT;
    }
    let mut state = StreamState::default();
    let answer = method::<unsafe extern "system" fn(nt::Word, *mut StreamState, u32) -> u32>(storage, 17)(storage as nt::Word, &mut state, 1);
    if answer == OK { class.write(state.class) }
    answer
}
#[bridge::export]
pub unsafe extern "system" fn GetClassFile(name: *const u16, class: *mut Guid) -> u32 {
    if name.is_null() || class.is_null() {
        return INVALID_ARGUMENT;
    }
    class.write([0; 16]);
    match open_file(name, NO_WRITERS) {
        Ok((_, object)) => {
            let answer = ReadClassStg(object, class);
            com::release(object);
            answer
        }
        Err(Fault::EXISTS) => class_by_ending(name, class),
        Err(_) => 0x8004_01ea, // MK_E_CANTOPENFILE
    }
}
/// Was keine Verbunddatei ist, öffnet das Programm für diese Endung.
unsafe fn class_by_ending(name: *const u16, class: *mut Guid) -> u32 {
    const BAD_ENDING: u32 = 0x8004_01e6;
    let name = String::from_utf16_lossy(base::text::slice(name));
    let last = name.rsplit(['\\', '/']).next().unwrap_or("");
    let Some(at) = last.rfind('.') else { return BAD_ENDING };
    let Some(program) = classes::setting(&last[at..], "") else { return BAD_ENDING };
    match class_of(&program) {
        Some(Ok(found)) => {
            class.write(found);
            OK
        }
        _ => BAD_ENDING,
    }
}

/// Dieser Strom sagt in Worten, was in einem Speicher steckt (MS-OLEDS, 2.3.8).
const ABOUT: [u16; 8] = [1, b'C' as u16, b'o' as u16, b'm' as u16, b'p' as u16, b'O' as u16, b'b' as u16, b'j' as u16];
const UNICODE_MARK: u32 = 0x71b2_39f4;
/// In der westeuropäischen Tabelle 1252 mit einer 0 am Ende, leer bleibt leer. `None`, wenn ein Zeichen darin fehlt.
fn western(text: &[u16]) -> Option<Vec<u8>> {
    let end = (!text.is_empty()).then_some(Some(0));
    base::text::from_utf16(text).map(|c| (0..=255u8).find(|&byte| base::text::from_1252(byte) == c)).chain(end).collect()
}
#[bridge::export]
pub unsafe extern "system" fn WriteFmtUserTypeStg(storage: u64, format: u32, kind: *const u16) -> u32 {
    if storage == 0 {
        return INVALID_ARGUMENT;
    }
    let mut class = [0; 16];
    let answer = ReadClassStg(storage, &mut class);
    if answer != OK {
        return answer;
    }
    let (wide, mut buffer) = (base::text::slice(kind), [0u16; 256]);
    let length = if format >= 0xc000 { GetClipboardFormatNameW(format, buffer.as_mut_ptr(), 256).max(0) as usize } else { 0 };
    let mut data: Vec<u8> = [0xfffe_0001u32, 0x0a03, u32::MAX].into_iter().flat_map(u32::to_le_bytes).chain(class).collect();
    let put = |data: &mut Vec<u8>, text: &[u8]| {
        data.extend((text.len() as u32).to_le_bytes());
        data.extend(text);
    };
    let western = western(wide);
    // Was nicht in die alte Tabelle passt, steht nur hinten in Unicode.
    put(&mut data, western.as_deref().unwrap_or(&[]));
    match (format, self::western(&buffer[..length])) {
        (0, _) => put(&mut data, &[]),
        (_, Some(name)) if !name.is_empty() => put(&mut data, &name),
        _ => data.extend([u32::MAX, format].into_iter().flat_map(u32::to_le_bytes)),
    }
    put(&mut data, &[]);
    data.extend(UNICODE_MARK.to_le_bytes());
    let units: Vec<u8> = if western.is_some() { Vec::new() } else { wide.iter().chain(&[0]).flat_map(|unit| unit.to_le_bytes()).collect() };
    put(&mut data, &units);
    data.extend([0; 8]);
    let made = Name::new(&ABOUT).and_then(|name| make_in(storage, 3, &name, CREATE | WRITE | ALONE));
    let stream = match made {
        Ok(stream) => stream,
        Err(fault) => return fault.0,
    };
    let mut count = 0;
    let answer = method::<unsafe extern "system" fn(nt::Word, *const u8, u32, *mut u32) -> u32>(stream, 4)(stream as nt::Word, data.as_ptr(), data.len() as u32, &mut count);
    com::release(stream);
    answer
}
/// Art und Format aus dem Strom. Den Teil in Unicode liest auch Windows nicht.
fn about(data: &[u8]) -> Option<(Vec<u16>, About)> {
    fn number(data: &mut &[u8]) -> Option<u32> {
        let (first, rest) = data.split_first_chunk()?;
        *data = rest;
        Some(u32::from_le_bytes(*first))
    }
    fn text(data: &mut &[u8], length: u32) -> Option<Vec<u16>> {
        let (first, rest) = data.split_at_checked(length as usize)?;
        *data = rest;
        Some(first.iter().take_while(|&&byte| byte != 0).map(|&byte| base::text::from_1252(byte) as u16).collect())
    }
    let mut data = data.get(28..)?;
    let length = number(&mut data)?;
    let kind = text(&mut data, length)?;
    let format = match number(&mut data)? {
        0 => About::Number(0),
        u32::MAX | 0xffff_fffe => About::Number(number(&mut data)?),
        length => About::Name(text(&mut data, length)?),
    };
    Some((kind, format))
}
enum About {
    Number(u32),
    Name(Vec<u16>),
}
#[bridge::export]
pub unsafe extern "system" fn ReadFmtUserTypeStg(storage: u64, format: *mut u32, kind: *mut *mut u16) -> u32 {
    if storage == 0 {
        return INVALID_ARGUMENT;
    }
    let name: Vec<u16> = ABOUT.into_iter().chain([0]).collect();
    let mut stream = 0;
    let answer = method::<unsafe extern "system" fn(nt::Word, *const u16, nt::Word, u32, u32, *mut nt::Word) -> u32>(storage, 4)(storage as nt::Word, name.as_ptr(), 0, ALONE, 0, &mut stream);
    if answer != OK {
        return answer;
    }
    let stream = client::sign(stream);
    let (mut data, mut count) = (vec![0u8; 4096], 0);
    let answer = method::<unsafe extern "system" fn(nt::Word, *mut u8, u32, *mut u32) -> u32>(stream, 3)(stream as nt::Word, data.as_mut_ptr(), 4096, &mut count);
    com::release(stream);
    if answer >> 31 != 0 {
        return answer;
    }
    data.truncate(count as usize);
    let Some((text, found)) = about(&data) else { return Fault::READ.0 };
    if !format.is_null() {
        format.write(match found {
            About::Number(number) => number,
            About::Name(mut name) => {
                name.push(0);
                RegisterClipboardFormatW(name.as_ptr())
            }
        });
    }
    if !kind.is_null() {
        kind.write(null_mut());
        if !text.is_empty() {
            return com::give(&text, kind);
        }
    }
    OK
}
