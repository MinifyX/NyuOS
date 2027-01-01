// SPDX-License-Identifier: GPL-2.0-or-later
//! Dateien und Ordner.
use crate::{console, pipe, *};
use alloc::{boxed::Box, vec};
use core::ptr::{null, null_mut};
use nt::{access::*, net::{REQUEST_RECEIVE, REQUEST_SEND}, offset::*, *};

pub use crate::path::{current_directory, full_path, same};
use crate::path::BACKSLASH;

/// Vollständiger Name für den Kernel, `\??\C:\...`
/// 32-Bit-Programme bekommen statt `System32` den Ordner mit ihren eigenen Bibliotheken. Den echten erreichen sie als `Sysnative`.
#[cfg(target_pointer_width = "32")]
fn redirect(full: Vec<u16>) -> Vec<u16> {
    const WINDOWS: &str = r"C:\Windows\";
    /// Die gibt es nur einmal.
    const SHARED: [&str; 6] = ["catroot", "catroot2", "driverstore", r"drivers\etc", "logfiles", "spool"];
    let after = |path: &[u16], start: &str| {
        let length = start.len();
        (path.len() >= length && same(&path[..length], start) && (start.ends_with('\\') || matches!(path.get(length), None | Some(&BACKSLASH)))).then_some(length)
    };
    let Some(at) = after(&full, WINDOWS) else { return full };
    let (folder, length) = match (after(&full[at..], "System32"), after(&full[at..], "Sysnative")) {
        (Some(length), _) if !crate::system::sees_everything() && !full.get(at + length + 1..).is_some_and(|rest| SHARED.iter().any(|name| after(rest, name).is_some())) =>
            ("SysWOW64", length),
        (_, Some(length)) => ("System32", length),
        _ => return full,
    };
    [&full[..at], &folder.encode_utf16().collect::<Vec<_>>(), &full[at + length..]].concat()
}
#[cfg(target_pointer_width = "64")]
fn redirect(full: Vec<u16>) -> Vec<u16> {
    full
}

pub fn kernel_path(name: &[u16]) -> Result<Vec<u16>, Status> {
    let mut full = exact_path(name)?;
    // `\??\C:\` bleibt, wie es ist.
    if full.len() > 7 && full.last() == Some(&BACKSLASH) {
        full.pop();
    }
    Ok(full)
}
/// Mit einem Schrägstrich am Ende, wenn einer da stand. Dann muss es wie bei Windows ein Ordner sein.
fn exact_path(name: &[u16]) -> Result<Vec<u16>, Status> {
    if let Some((letter, rest)) = volume::split(name) {
        return Ok(r"\??\".encode_utf16().chain([letter.into(), 58]).chain(rest.iter().copied()).collect());
    }
    let is_slash = |c: &u16| *c == BACKSLASH || *c == u16::from(b'/');
    // `\\.\` steht vor Geräten. Von denen gibt es hier nur NUL, sonst dürfen dahinter Laufwerk und Pfad stehen.
    let name = match name {
        [a, b, 0x2e, c, rest @ ..] if [a, b, c].into_iter().all(is_slash) && pipe::name_of(name).is_none() => match rest {
            [] => return Err(Status::OBJECT_NAME_INVALID),
            [_, 0x3a, c, ..] if is_slash(c) => rest,
            _ if same(rest, "NUL") => rest,
            _ => return Err(Status::OBJECT_NAME_NOT_FOUND),
        },
        _ => name,
    };
    // Geräte heißen überall gleich, egal in welchem Ordner.
    let full = if same(name, "NUL") {
        name.to_vec()
    } else if let Some(name) = pipe::name_of(name) {
        return Ok(r"\??\pipe\".encode_utf16().chain(name.iter().copied()).collect());
    } else {
        full_path(name).ok_or(Status::OBJECT_PATH_NOT_FOUND)?
    };
    let full: Vec<u16> = match crate::path::is_share(&full) {
        true => r"\??\UNC\".encode_utf16().chain(full[2..].iter().copied()).collect(),
        false => r"\??\".encode_utf16().chain(redirect(full)).collect(),
    };
    if full.len() > 32_767 {
        return Err(Status::NAME_TOO_LONG);
    }
    Ok(full)
}

/// Namen, die für Windows Geräte sind, auch wenn es sie nicht gibt. NUL gilt in jedem Ordner, die anderen nur ohne einen davor.
/// Leerzeichen, Punkte und Doppelpunkt am Ende zählen nicht mit.
pub fn device_name(name: &[u16]) -> Option<&[u16]> {
    let last = name.iter().rposition(|&c| c == BACKSLASH || c == u16::from(b'/')).map_or(0, |at| at + 1);
    let name = if name.get(1) == Some(&0x3a) { &name[last.max(2)..] } else { &name[last..] };
    let end = name.iter().rposition(|c| ![0x20, 0x2e, 0x3a].contains(c))? + 1;
    let name = &name[..end];
    let is_numbered = |name: &[u16]| {
        name.len() == 4 && (same(&name[..3], "COM") || same(&name[..3], "LPT")) && matches!(name[3], 0x31..=0x39 | 0xb9 | 0xb2 | 0xb3)
    };
    let found = same(name, "NUL") || last == 0 && (["CON", "PRN", "AUX", "CONIN$", "CONOUT$"].iter().any(|text| same(name, text))
        || is_numbered(name));
    found.then_some(name)
}

/// Wie eine Datei geöffnet oder angelegt werden soll.
pub struct How {
    pub access: u32,
    pub share: u32,
    pub disposition: u32,
    pub options: u32,
    /// Aufträge laufen im Hintergrund weiter.
    pub background: bool,
    pub attributes: u32,
    /// SECURITY_ATTRIBUTES oder 0
    pub security: u64,
    /// Wie weit einen der Server einer Pipe vertreten darf, siehe `VISIBLE`
    pub quality: u32,
}
/// Mit diesem Zeichen gelten die übrigen: Stufe ab Bit 16, folgen (0x40000), nur das Nötige (0x80000)
const VISIBLE: u32 = 0x10_0000;
/// Öffnet eine Datei oder einen Ordner nur, um Rechte zu lesen oder zu ändern. `CreateFileW` verlangt immer auch andere, und die hat der Besitzer
/// nicht mehr, wenn die Liste leer ist.
#[bridge::export]
pub unsafe extern "system" fn NyuOpenRights(name: *const u16, access: u32) -> u64 {
    const BACKUP: u32 = 0x4000;
    if name.is_null() {
        client::set_last_error(ERROR_INVALID_PARAMETER);
        return INVALID_HANDLE;
    }
    let mut file = 0;
    let status = match kernel_path(text::slice(name)) {
        Ok(full) => {
            let text = Text::new(&full);
            NtOpenFile(&mut file, access, &Attributes::new(&text), &mut [0; 2], 7, BACKUP)
        }
        Err(error) => error,
    };
    if failed(status) { INVALID_HANDLE } else { file }
}
/// Liefert das Handle und was geschehen ist.
pub unsafe fn open_how(name: &[u16], how: &How) -> Result<(u64, u64), Status> {
    let full = exact_path(name)?;
    let (mut file, text, mut result) = (0, Text::new(&full), [0; 2]);
    let (mut attributes, mut rights) = (Attributes::new(&text), [0; 5]);
    if how.security != 0 {
        attributes.security = client::for_kernel(client::descriptor(how.security), &mut rights);
        attributes.flags |= sync::inherit(how.security);
    }
    let quality = [12, how.quality >> 16 & 3, u32::from(how.quality & 0x4_0000 != 0) | u32::from(how.quality & 0x8_0000 != 0) << 8];
    if how.quality & VISIBLE != 0 {
        attributes.quality = quality.as_ptr() as u64;
    }
    let options = if how.background { how.options } else { how.options | FILE_SYNCHRONOUS_NONALERT };
    match NtCreateFile(&mut file, how.access | SYNCHRONIZE, &attributes, &mut result, 0, how.attributes, how.share,
        how.disposition, options, 0, 0) {
        Status::SUCCESS => Ok((file, result[1])),
        error => Err(error),
    }
}
pub unsafe fn open(name: &[u16], access: u32, share: u32, disposition: u32, options: u32) -> Result<u64, Status> {
    open_how(name, &How { access, share, disposition, options, background: false, attributes: 0, security: 0, quality: 0 }).map(|(file, _)| file)
}
fn handle(result: Result<u64, Status>) -> u64 {
    result.unwrap_or_else(|status| {
        done(status);
        INVALID_HANDLE
    })
}

/// Wer einen Schrägstrich anhängt, aber keinen Ordner öffnen will, meint für Windows einen Pfad ohne Datei.
pub fn no_file(name: &[u16], status: Status) -> Status {
    if status == Status::FILE_IS_A_DIRECTORY && name.last() == Some(&BACKSLASH) { Status::OBJECT_PATH_NOT_FOUND } else { status }
}
unsafe fn create(name: &[u16], access: u32, share: u32, security: u64, disposition: u32, flags: u32) -> u64 {
    const BACKUP_SEMANTICS: u32 = 0x200_0000;
    const DELETE_ON_CLOSE: u32 = 0x400_0000;
    let standard = match () {
        _ if same(name, "CONIN$") => console::INPUT,
        _ if same(name, "CONOUT$") => console::OUTPUT,
        _ if same(name, "CON") && access & GENERIC_WRITE == 0 => console::INPUT,
        _ if same(name, "CON") => console::OUTPUT,
        _ => 0,
    };
    if standard != 0 {
        // Auch wenn die Ausgabe in eine Datei geht, ist die Konsole gemeint. Im Hintergrund gibt es nur, was das Programm schon hat.
        let path: Vec<u16> = if standard == console::INPUT { "\\??\\CONIN$" } else { "\\??\\CONOUT$" }.encode_utf16().collect();
        let (text, mut file, mut result) = (Text::new(&path), 0, [0; 2]);
        let mut attributes = Attributes::new(&text);
        attributes.flags |= sync::inherit(security);
        if NtCreateFile(&mut file, GENERIC_READ | SYNCHRONIZE, &attributes, &mut result, 0, 0, 7, FILE_OPEN, FILE_SYNCHRONOUS_NONALERT, 0, 0) == Status::SUCCESS {
            return file;
        }
        let mut copy = 0;
        let status = NtDuplicateObject(CURRENT_PROCESS, console::GetStdHandle(standard), CURRENT_PROCESS,
            &mut copy, 0, sync::inherit(security), DUPLICATE_SAME_ACCESS);
        return handle(if status == Status::SUCCESS { Ok(copy) } else { Err(status) });
    }
    let disposition = match disposition {
        1 => FILE_CREATE,
        2 => FILE_OVERWRITE_IF,
        3 => FILE_OPEN,
        4 => FILE_OPEN_IF,
        5 if access & GENERIC_WRITE != 0 => FILE_OVERWRITE,
        _ => {
            fail(ERROR_INVALID_PARAMETER);
            return INVALID_HANDLE;
        }
    };
    // Ordner öffnet Win32 nur auf ausdrücklichen Wunsch.
    let mut options = if flags & BACKUP_SEMANTICS != 0 { 0 } else { FILE_NON_DIRECTORY_FILE };
    let mut access = access | FILE_READ_ATTRIBUTES;
    if flags & DELETE_ON_CLOSE != 0 {
        options |= FILE_DELETE_ON_CLOSE;
        access |= DELETE;
    }
    let background = flags & pipe::OVERLAPPED_FLAG != 0;
    let how = How { access, share, disposition, options, background, attributes: flags & 0xffff, security, quality: flags };
    match open_how(name, &how) {
        Ok((file, action)) => {
            // Bei diesen beiden erfährt das Programm so, dass es die Datei schon gab.
            let existed = matches!(disposition, FILE_OPEN_IF | FILE_OVERWRITE_IF) && action != FILE_CREATED;
            set_last_error(if existed { 183 } else { 0 });
            file
        }
        Err(Status::OBJECT_NAME_COLLISION) => {
            fail(80); // ERROR_FILE_EXISTS, nur bei Dateien
            INVALID_HANDLE
        }
        Err(status) => handle(Err(no_file(name, status))),
    }
}
#[bridge::export]
pub unsafe extern "system" fn CreateFileW(name: *const u16, access: u32, share: u32, security: u64,
    disposition: u32, flags: u32, _template: u64) -> u64 {
    create(text::slice(name), access, share, security, disposition, flags)
}
#[bridge::export]
pub unsafe extern "system" fn CreateFileA(name: *const u8, access: u32, share: u32, security: u64,
    disposition: u32, flags: u32, _template: u64) -> u64 {
    create(&wide(name), access, share, security, disposition, flags)
}

/// CREATEFILE2_EXTENDED_PARAMETERS
#[repr(C)]
pub struct More {
    size: u32,
    attributes: u32,
    flags: u32,
    quality: u32,
    security: Word,
    template: Word,
}
#[bridge::export]
pub unsafe extern "system" fn CreateFile2(name: *const u16, access: u32, share: u32, disposition: u32, more: *const More) -> u64 {
    if more.is_null() {
        return create(text::slice(name), access, share, 0, disposition, 0);
    }
    let more = &*more;
    if (more.size as usize) < size_of::<More>() {
        fail(ERROR_INVALID_PARAMETER);
        return INVALID_HANDLE;
    }
    // In den Merkmalen stehen hier nur Merkmale, der Rest zählt nicht.
    create(text::slice(name), access, share, more.security as u64, disposition, more.attributes & 0xf_ffff | more.flags | more.quality)
}

/// OVERLAPPED: Status, Bytes, Stelle, Ereignis. Hier landet, was sofort fertig ist.
pub use client::Overlapped;
pub unsafe fn finish(status: Status, result: [u64; 2], count: *mut u32, overlapped: *mut Overlapped) -> i32 {
    let used = if matches!(status, Status::SUCCESS | Status::BUFFER_OVERFLOW) { result[1] } else { 0 };
    if !count.is_null() {
        // Bei einem Teil einer Nachricht steht die Zahl nur im OVERLAPPED.
        count.write(if overlapped.is_null() || status == Status::SUCCESS { used as u32 } else { 0 });
    }
    // Was gar nicht erst anfing, bleibt dort für immer unterwegs.
    if !overlapped.is_null() && status.0 >= 0xc000_0000 && status != Status::END_OF_FILE {
        (*overlapped).status = Status::PENDING.0 as Word;
    } else if !overlapped.is_null() {
        (*overlapped).status = status.0 as Word;
        (*overlapped).count = used as Word;
        let event = client::sign((*overlapped).event & !1);
        if event != 0 {
            NtSetEvent(event, null_mut());
        }
    }
    done(status)
}
#[bridge::export]
pub unsafe extern "system" fn ReadFile(file: u64, buffer: *mut u8, length: u32, count: *mut u32,
    overlapped: *mut Overlapped) -> i32 {
    if !overlapped.is_null() {
        if let Some(result) = background::start(REQUEST_RECEIVE, file, buffer as u64, length, count, overlapped) {
            return result;
        }
    }
    let offset = if overlapped.is_null() { null() } else { (&raw const (*overlapped).offset).cast::<i64>() };
    let mut result = [0; 2];
    let mut status = NtReadFile(file, 0, 0, 0, &mut result, buffer, length, offset, 0);
    if status == Status::INVALID_PARAMETER && overlapped.is_null() {
        (status, result) = background::complete(REQUEST_RECEIVE, file, buffer as u64, length).unwrap_or((status, result));
    }
    if status == Status::END_OF_FILE && overlapped.is_null() {
        return finish(Status::SUCCESS, [0; 2], count, overlapped); // 0 Bytes heißt hier Ende
    }
    // Strg+C beim Lesen der Konsole gilt als gelungen, nur ohne Text.
    if status == Status::CANCELLED && overlapped.is_null() && device(file) == Ok(nt::FILE_DEVICE_CONSOLE) {
        let result = finish(Status::SUCCESS, [0; 2], count, overlapped);
        set_last_error(console::ABORTED);
        return result;
    }
    finish(status, result, count, overlapped)
}
#[bridge::export]
pub unsafe extern "system" fn WriteFile(file: u64, buffer: *const u8, length: u32, count: *mut u32,
    overlapped: *mut Overlapped) -> i32 {
    if !overlapped.is_null() {
        if let Some(result) = background::start(REQUEST_SEND, file, buffer as u64, length, count, overlapped) {
            return result;
        }
    }
    let offset = if overlapped.is_null() { 0 } else { &raw const (*overlapped).offset as u64 };
    let mut result = [0; 2];
    let mut status = NtWriteFile(file, 0, 0, 0, &mut result, buffer, length, offset, 0);
    if status == Status::INVALID_PARAMETER && overlapped.is_null() {
        (status, result) = background::complete(REQUEST_SEND, file, buffer as u64, length).unwrap_or((status, result));
    }
    finish(status, result, count, overlapped)
}
#[bridge::export]
pub unsafe extern "system" fn GetOverlappedResult(file: u64, overlapped: *const Overlapped, count: *mut u32,
    wait: i32) -> i32 {
    watch::result(file, overlapped, count, wait != 0)
}
#[bridge::export]
pub unsafe extern "system" fn GetOverlappedResultEx(file: u64, overlapped: *const Overlapped, count: *mut u32, milliseconds: u32, alertable: i32) -> i32 {
    if alertable == 0 && milliseconds == u32::MAX {
        return watch::result(file, overlapped, count, true);
    }
    let is_done = (*overlapped).status as u32 != Status::PENDING.0;
    let (given, event) = ((*overlapped).event != 0, client::sign((*overlapped).event & !1));
    // Gewartet wird auch auf einen fertigen, so nimmt es das Ereignis zurück. Nicht, wenn die Datei selbst es ablehnt (Bit 0).
    if milliseconds == 0 || is_done && file & 1 != 0 {
        return watch::result(file, overlapped, count, false);
    }
    match sync::WaitForSingleObjectEx(if given { event } else { file }, milliseconds, alertable) {
        0 => watch::report(overlapped, count),
        u32::MAX if is_done && !given && file != 0 => watch::report(overlapped, count), // etwa ein Ordner
        u32::MAX => 0,
        answer => fail(answer),
    }
}
#[bridge::export]
pub unsafe extern "system" fn FlushFileBuffers(file: u64) -> i32 {
    done(NtFlushBuffersFile(file, &mut [0; 2]))
}
/// `LockFileEx`: nicht warten, niemand sonst darf hinein
const AT_ONCE: u32 = 1;
const EXCLUSIVE: u32 = 2;
fn both(low: u32, high: u32) -> u64 {
    u64::from(high) << 32 | u64::from(low)
}
#[bridge::export]
pub unsafe extern "system" fn LockFile(file: u64, start: u32, start_high: u32, length: u32, length_high: u32) -> i32 {
    done(NtLockFile(file, 0, 0, 0, &mut [0; 2], &both(start, start_high), &both(length, length_high), 0, 1, 1))
}
#[bridge::export]
pub unsafe extern "system" fn UnlockFile(file: u64, start: u32, start_high: u32, length: u32, length_high: u32) -> i32 {
    done(NtUnlockFile(file, &mut [0; 2], &both(start, start_high), &both(length, length_high), 0))
}
/// Gewartet wird immer gleich hier, auch wenn die Datei überlappt geöffnet ist.
#[bridge::export]
pub unsafe extern "system" fn LockFileEx(file: u64, flags: u32, reserved: u32, length: u32, length_high: u32, overlapped: *mut Overlapped) -> i32 {
    if reserved != 0 || overlapped.is_null() {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let [start, start_high] = (*overlapped).offset;
    let status = NtLockFile(file, 0, 0, 0, &mut [0; 2], &both(start, start_high), &both(length, length_high), 0,
        (flags & AT_ONCE != 0).into(), (flags & EXCLUSIVE != 0).into());
    if status == Status::SUCCESS { finish(status, [0; 2], null_mut(), overlapped) } else { done(status) }
}
#[bridge::export]
pub unsafe extern "system" fn UnlockFileEx(file: u64, reserved: u32, length: u32, length_high: u32, overlapped: *mut Overlapped) -> i32 {
    if reserved != 0 || overlapped.is_null() {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let [start, start_high] = (*overlapped).offset;
    done(NtUnlockFile(file, &mut [0; 2], &both(start, start_high), &both(length, length_high), 0))
}
#[bridge::export]
pub unsafe extern "system" fn SetEndOfFile(file: u64) -> i32 {
    match query::<1>(file, FILE_POSITION_INFORMATION) {
        Ok([position]) => done(NtSetInformationFile(file, &mut [0; 2], &position, 8, FILE_END_OF_FILE_INFORMATION)),
        Err(status) => done(status),
    }
}
#[bridge::export]
pub extern "system" fn DeviceIoControl(_file: u64, _code: u32, _input: u64, _input_length: u32, _output: u64,
    _output_length: u32, _used: u64, _overlapped: u64) -> i32 {
    fail(1)
}

pub unsafe fn query<const N: usize>(file: u64, class: u32) -> Result<[u64; N], Status> {
    let mut buffer = [0; N];
    match NtQueryInformationFile(file, &mut [0; 2], buffer.as_mut_ptr(), 8 * N as u32, class) {
        Status::SUCCESS => Ok(buffer),
        error => Err(error),
    }
}
#[bridge::export]
pub unsafe extern "system" fn SetFilePointerEx(file: u64, distance: nt::FullSigned, new: *mut i64, from: u32) -> i32 {
    let start = match from {
        0 => Ok(0),
        1 => query::<1>(file, FILE_POSITION_INFORMATION).map(|p| p[0] as i64),
        2 => query::<3>(file, FILE_STANDARD_INFORMATION).map(|p| p[1] as i64),
        _ => return fail(ERROR_INVALID_PARAMETER),
    };
    let target = match start {
        Ok(start) => match start.checked_add(distance) {
            Some(target) if target >= 0 => target,
            _ => return fail(131), // ERROR_NEGATIVE_SEEK
        },
        Err(status) => return done(status),
    };
    let status = NtSetInformationFile(file, &mut [0; 2], &(target as u64), 8, FILE_POSITION_INFORMATION);
    if status == Status::SUCCESS && !new.is_null() {
        new.write(target);
    }
    done(status)
}
#[bridge::export]
pub unsafe extern "system" fn SetFilePointer(file: u64, distance: i32, high: *mut i32, from: u32) -> u32 {
    let distance = match high.is_null() {
        true => distance.into(),
        false => i64::from(high.read()) << 32 | i64::from(distance as u32),
    };
    let mut new = 0;
    if SetFilePointerEx(file, distance, &mut new, from) == 0 {
        return u32::MAX;
    }
    if !high.is_null() {
        high.write((new >> 32) as i32);
    }
    set_last_error(0);
    new as u32
}
pub unsafe fn is_folder(file: u64) -> bool {
    query::<3>(file, FILE_STANDARD_INFORMATION).is_ok_and(|parts| parts[2].to_le_bytes()[5] != 0)
}
#[bridge::export]
pub unsafe extern "system" fn GetFileSizeEx(file: u64, size: *mut nt::Full) -> i32 {
    match query::<3>(file, FILE_STANDARD_INFORMATION) {
        Ok(information) => {
            size.write(information[1]);
            1
        }
        Err(status) => done(status),
    }
}
#[bridge::export]
pub unsafe extern "system" fn GetFileSize(file: u64, high: *mut u32) -> u32 {
    let mut size = 0;
    if GetFileSizeEx(file, &mut size) == 0 {
        return u32::MAX;
    }
    if !high.is_null() {
        high.write((size >> 32) as u32);
    }
    set_last_error(0);
    size as u32
}
/// 1 = Datei, 2 = Konsole oder anderes Zeichengerät, 3 = Pipe, 0 = unbekannt
#[bridge::export]
pub unsafe extern "system" fn GetFileType(file: u64) -> u32 {
    match device(file) {
        Ok(FILE_DEVICE_DISK) => 1,
        Ok(FILE_DEVICE_CONSOLE | FILE_DEVICE_NULL) => 2,
        Ok(FILE_DEVICE_NAMED_PIPE) => 3,
        Ok(_) => 0,
        Err(status) => done(status) as u32,
    }
}
pub unsafe fn device(file: u64) -> Result<u32, Status> {
    let mut information = [0u32; 2];
    match NtQueryVolumeInformationFile(file, &mut [0; 2], information.as_mut_ptr(), 8, FILE_FS_DEVICE_INFORMATION) {
        Status::SUCCESS => Ok(information[0]),
        error => Err(error),
    }
}

/// Merkmale, drei Zeiten, Größe
struct Facts {
    attributes: u32,
    times: [u64; 3],
    size: u64,
}
unsafe fn facts(file: u64) -> Result<Facts, Status> {
    let [created, read, written, _changed, attributes] = query::<5>(file, FILE_BASIC_INFORMATION)?;
    let [_, size, _] = query::<3>(file, FILE_STANDARD_INFORMATION)?;
    Ok(Facts { attributes: attributes as u32, times: [created, read, written], size })
}
unsafe fn facts_by_name(name: &[u16]) -> Result<Facts, Status> {
    if device_name(name).is_some() && has_folder(name) {
        return Ok(Facts { attributes: nt::FILE_ATTRIBUTE_ARCHIVE, times: [0; 3], size: 0 });
    }
    let file = open(name, FILE_READ_ATTRIBUTES, 7, FILE_OPEN, 0)?;
    let facts = facts(file);
    NtClose(file);
    facts
}
unsafe fn file_attributes(name: &[u16]) -> u32 {
    facts_by_name(name).map(|facts| facts.attributes).unwrap_or_else(|status| {
        done(status);
        u32::MAX
    })
}
#[bridge::export]
pub unsafe extern "system" fn GetFileAttributesW(name: *const u16) -> u32 {
    file_attributes(text::slice(name))
}
#[bridge::export]
pub unsafe extern "system" fn GetFileAttributesA(name: *const u8) -> u32 {
    file_attributes(&wide(name))
}
unsafe fn attributes_ex(name: &[u16], class: u32, data: *mut u32) -> i32 {
    if class != 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    match facts_by_name(name) {
        Ok(facts) => {
            data.write(facts.attributes);
            for (i, time) in facts.times.into_iter().enumerate() {
                data.add(1 + 2 * i).cast::<u64>().write_unaligned(time);
            }
            data.add(7).write((facts.size >> 32) as u32);
            data.add(8).write(facts.size as u32);
            1
        }
        Err(status) => done(status),
    }
}
#[bridge::export]
pub unsafe extern "system" fn GetFileAttributesExW(name: *const u16, class: u32, data: *mut u32) -> i32 {
    attributes_ex(text::slice(name), class, data)
}
#[bridge::export]
pub unsafe extern "system" fn GetFileAttributesExA(name: *const u8, class: u32, data: *mut u32) -> i32 {
    attributes_ex(&wide(name), class, data)
}
#[bridge::export]
pub unsafe extern "system" fn GetFileInformationByHandle(file: u64, data: *mut [u32; 13]) -> i32 {
    match facts(file) {
        Ok(Facts { attributes, times: [a, b, c], size }) => {
            let (low, high) = (|time: u64| time as u32, |time: u64| (time >> 32) as u32);
            // Seriennummer, dann Größe, Verweise und Nummer der Datei
            let number = query::<1>(file, FILE_INTERNAL_INFORMATION).map_or(0, |number| number[0]);
            data.write([attributes, low(a), high(a), low(b), high(b), low(c), high(c), crate::change::serial_of(file), high(size),
                low(size), 1, high(number), low(number)]);
            1
        }
        Err(status) => done(status),
    }
}
#[bridge::export]
pub unsafe extern "system" fn GetFileTime(file: u64, created: *mut nt::Full, read: *mut nt::Full, written: *mut nt::Full) -> i32 {
    match facts(file) {
        Ok(facts) => {
            for (target, time) in [created, read, written].into_iter().zip(facts.times) {
                if !target.is_null() {
                    target.write_unaligned(time);
                }
            }
            1
        }
        Err(status) => done(status),
    }
}

/// Platz für geholte Einträge, in Stücken zu 8 Bytes
const READY: usize = 1024;
/// Laufende Suche. Der Zeiger darauf ist das Handle.
pub struct Search {
    directory: u64,
    pattern: Vec<u16>,
    /// So viele von `.` und `..` kommen noch. Der Kernel meldet sie nicht, Windows zeigt sie überall
    /// außer ganz oben.
    dots: usize,
    /// Schon geholte Einträge und wo der nächste davon beginnt. Einzeln geholt, kostete jeder einen Systemaufruf.
    ready: Vec<u64>,
    at: Option<usize>,
}
/// Passt der Name zum Muster? Die Regeln kennt `ntdll`.
unsafe fn matches(pattern: &[u16], name: &[u16]) -> bool {
    RtlIsNameInExpression(&nt::NativeText::new(pattern), &nt::NativeText::new(name), 1, 0) != 0
}
/// Die alten Regeln von DOS: Punkte und Leerzeichen am Ende zählen nicht, `*.` am Ende meint Namen ohne Endung, und ein Punkt vor `*` oder
/// `?` darf auch fehlen. `ntdll` hat dafür eigene Zeichen.
fn old_rules(pattern: &[u16]) -> Vec<u16> {
    let is = |unit: Option<&u16>, wanted: &[u8]| unit.is_some_and(|&unit| u8::try_from(unit).is_ok_and(|unit| wanted.contains(&unit)));
    let end = pattern.iter().rposition(|unit| !is(Some(unit), b". ")).map_or(pattern.len(), |last| last + 1);
    let mut new = pattern[..end].to_vec();
    for at in 0..end {
        new[at] = match new[at] {
            unit if unit == b'?'.into() => b'>'.into(),
            unit if unit == b'.'.into() && is(pattern[..end].get(at + 1), b"*?") => b'"'.into(),
            unit => unit,
        };
    }
    if is(pattern.last(), b".") && is(new.last(), b"*") {
        new[end - 1] = b'<'.into();
    }
    new
}
struct Found {
    attributes: u32,
    times: [u64; 3],
    size: u64,
    name: Vec<u16>,
}
impl Search {
    unsafe fn next(&mut self) -> Result<Found, Status> {
        if self.directory == 0 {
            return Err(Status::NO_MORE_FILES);
        }
        while self.dots > 0 {
            self.dots -= 1;
            let name = &[u16::from(b'.'); 2][self.dots..];
            if matches(&self.pattern, name) {
                // `..` hat hier dieselben Zeiten wie `.`.
                let facts = facts(self.directory)?;
                return Ok(Found { attributes: facts.attributes, times: facts.times, size: 0, name: name.into() });
            }
        }
        loop {
            let at = match self.at {
                Some(at) => at,
                None => {
                    self.ready.resize(READY, 0);
                    let status = NtQueryDirectoryFile(self.directory, 0, 0, 0, &mut [0; 2], self.ready.as_mut_ptr().cast(),
                        8 * READY as u32, FILE_DIRECTORY_INFORMATION, 0, 0, 0);
                    if status != Status::SUCCESS {
                        return Err(status);
                    }
                    0
                }
            };
            // Jeder Eintrag beginnt bei einem Vielfachen von 8 und nennt vorn den Abstand zum nächsten, der letzte 0.
            let entry = &self.ready[at..];
            let next = entry[0] as u32 as usize / 8;
            self.at = (next != 0).then_some(at + next);
            let length = ((entry[7] >> 32) as usize / 2).min(4 * (entry.len() - 8));
            let name = core::slice::from_raw_parts(entry.as_ptr().add(8).cast::<u16>(), length);
            if matches(&self.pattern, name) {
                return Ok(Found { attributes: entry[7] as u32, times: [entry[1], entry[2], entry[3]], size: entry[5], name: name.into() });
            }
        }
    }
}
impl Drop for Search {
    fn drop(&mut self) {
        if self.directory != 0 {
            unsafe { NtClose(self.directory) };
        }
    }
}
/// Gibt es den Ordner vor dem Namen? Ohne einen davor immer
unsafe fn has_folder(name: &[u16]) -> bool {
    let Some(last) = name.iter().rposition(|&c| c == BACKSLASH || c == u16::from(b'/')) else { return true };
    open(&name[..=last], 0, 7, FILE_OPEN, FILE_DIRECTORY_FILE).is_ok_and(|folder| {
        NtClose(folder);
        true
    })
}
/// WIN32_FIND_DATA: Merkmale, drei Zeiten, Größe, zwei freie Werte, Name, Kurzname
unsafe fn put<T: Copy + Default>(found: &Found, name: &[T], data: *mut u32) -> i32 {
    if name.len() >= 260 {
        return done(Status::NAME_TOO_LONG);
    }
    data.write_bytes(0, 11);
    data.write(found.attributes);
    data.add(1).cast::<[u64; 3]>().write_unaligned(found.times);
    data.add(7).write((found.size >> 32) as u32);
    data.add(8).write(found.size as u32);
    let text = data.add(11).cast::<T>();
    text.write_bytes(0, 260 + 14);
    core::ptr::copy_nonoverlapping(name.as_ptr(), text, name.len());
    1
}
unsafe fn find_first(name: &[u16], data: *mut u32, put_name: unsafe fn(&Found, *mut u32) -> i32) -> u64 {
    let last = name.iter().rposition(|&c| c == BACKSLASH || c == u16::from(b'/')).map_or(0, |at| at + 1);
    let (folder, pattern) = name.split_at(last);
    let folder = if folder.is_empty() { &[u16::from(b'.')][..] } else { folder };
    let pattern = old_rules(pattern);
    if let Some(device) = device_name(name).filter(|_| has_folder(name)) {
        // Ein Gerät ist der einzige Fund, danach kommt nichts mehr.
        let found = Found { attributes: nt::FILE_ATTRIBUTE_ARCHIVE, times: [0; 3], size: 0, name: device.into() };
        let search = Box::new(Search { directory: 0, pattern: Vec::new(), dots: 0, ready: Vec::new(), at: None });
        return if put_name(&found, data) != 0 { Box::into_raw(search) as u64 } else { INVALID_HANDLE };
    }
    let directory = match open(folder, GENERIC_READ, 7, FILE_OPEN, FILE_DIRECTORY_FILE) {
        Ok(directory) => directory,
        // Hier fehlt der Ordner, nicht die gesuchte Datei.
        Err(Status::OBJECT_NAME_NOT_FOUND) => return handle(Err(Status::OBJECT_PATH_NOT_FOUND)),
        Err(status) => return handle(Err(status)),
    };
    let folder: Vec<u16> = folder.iter().copied().chain([0]).collect();
    let top = GetFullPathNameW(folder.as_ptr(), 0, core::ptr::null_mut(), core::ptr::null_mut()) <= 4; // `C:\` und die 0
    let mut search = Box::new(Search { directory, pattern, dots: if top { 0 } else { 2 }, ready: Vec::new(), at: None });
    match search.next() {
        Ok(found) if put_name(&found, data) != 0 => Box::into_raw(search) as u64,
        Ok(_) => INVALID_HANDLE,
        Err(Status::NO_MORE_FILES) => {
            fail(2); // laut Doku: nichts passt zum Namen
            INVALID_HANDLE
        }
        Err(status) => handle(Err(status)),
    }
}
unsafe fn put_wide(found: &Found, data: *mut u32) -> i32 {
    put(found, &found.name, data)
}
unsafe fn put_narrow(found: &Found, data: *mut u32) -> i32 {
    put(found, &narrow(&found.name), data)
}
unsafe fn find_next(search: *mut Search, data: *mut u32, put_name: unsafe fn(&Found, *mut u32) -> i32) -> i32 {
    match (*search).next() {
        Ok(found) => put_name(&found, data),
        Err(status) => done_warning(status),
    }
}
/// "Keine weiteren" ist nur eine Warnung, soll hier aber die Suche beenden.
fn done_warning(status: Status) -> i32 {
    fail(unsafe { RtlNtStatusToDosError(status) })
}
#[bridge::export]
pub unsafe extern "system" fn FindFirstFileW(name: *const u16, data: *mut u32) -> u64 {
    find_first(text::slice(name), data, put_wide)
}
#[bridge::export]
pub unsafe extern "system" fn FindFirstFileA(name: *const u8, data: *mut u32) -> u64 {
    find_first(&wide(name), data, put_narrow)
}
#[bridge::export]
pub unsafe extern "system" fn FindFirstFileExW(name: *const u16, _level: u32, data: *mut u32, _kind: u32,
    _filter: u64, _flags: u32) -> u64 {
    FindFirstFileW(name, data)
}
#[bridge::export]
pub unsafe extern "system" fn FindFirstFileExA(name: *const u8, _level: u32, data: *mut u32, _kind: u32,
    _filter: u64, _flags: u32) -> u64 {
    FindFirstFileA(name, data)
}
#[bridge::export]
pub unsafe extern "system" fn FindNextFileW(search: *mut Search, data: *mut u32) -> i32 {
    find_next(search, data, put_wide)
}
#[bridge::export]
pub unsafe extern "system" fn FindNextFileA(search: *mut Search, data: *mut u32) -> i32 {
    find_next(search, data, put_narrow)
}
#[bridge::export]
pub unsafe extern "system" fn FindClose(search: *mut Search) -> i32 {
    if search.is_null() || search as u64 == INVALID_HANDLE {
        return fail(6);
    }
    drop(Box::from_raw(search));
    1
}

#[bridge::export]
pub unsafe extern "system" fn GetFullPathNameW(name: *const u16, size: u32, buffer: *mut u16,
    last: *mut *mut u16) -> u32 {
    full_name(text::slice(name), size, buffer, last, |path| path.into())
}
#[bridge::export]
pub unsafe extern "system" fn GetFullPathNameA(name: *const u8, size: u32, buffer: *mut u8,
    last: *mut *mut u8) -> u32 {
    full_name(&wide(name), size, buffer, last, narrow)
}
unsafe fn full_name<T: Copy + Default + PartialEq>(name: &[u16], size: u32, buffer: *mut T,
    last: *mut *mut T, convert: impl Fn(&[u16]) -> Vec<T>) -> u32 {
    let Some(path) = full_path(name) else { return fail(123) as u32 };
    let at = path.iter().rposition(|&c| c == BACKSLASH).map_or(0, |at| at + 1);
    let folder = convert(&path[..at]).len();
    let text = convert(&path);
    let used = give(&text, buffer, size);
    if !last.is_null() {
        let fits = used == text.len() as u32 && folder < text.len();
        last.write(if fits { buffer.add(folder) } else { null_mut() });
    }
    used
}
#[bridge::export]
pub unsafe extern "system" fn GetCurrentDirectoryW(size: u32, buffer: *mut u16) -> u32 {
    give(current_directory(), buffer, size)
}
#[bridge::export]
pub unsafe extern "system" fn GetCurrentDirectoryA(size: u32, buffer: *mut u8) -> u32 {
    give(&narrow(current_directory()), buffer, size)
}
#[bridge::export]
pub unsafe extern "system" fn SetCurrentDirectoryW(name: *const u16) -> i32 {
    let name = text::slice(name);
    // Das Handle bleibt offen, bis ein anderer Ordner gilt. So löscht ihn niemand.
    let folder = match open(name, FILE_EXECUTE, FILE_SHARE_READ | FILE_SHARE_WRITE, FILE_OPEN, FILE_DIRECTORY_FILE) {
        Ok(folder) => folder,
        Err(status) => return done(status),
    };
    let Some(mut path) = full_path(name) else {
        NtClose(folder);
        return fail(123);
    };
    if path.len() > 3 && path.last() == Some(&BACKSLASH) {
        path.pop();
    }
    // Der alte Text bleibt absichtlich stehen, ein anderer Thread könnte ihn noch lesen.
    let path = vec![path].leak()[0].as_slice();
    base::parameters::<nt::NativeText>(PARAMETERS_DIRECTORY).write(nt::NativeText::new(path));
    let place = base::parameters::<Word>(PARAMETERS_DIRECTORY + size_of::<nt::NativeText>() as u64);
    let old = core::sync::atomic::AtomicPtr::from_ptr(place.cast()).swap(folder as usize as *mut u8, core::sync::atomic::Ordering::AcqRel);
    if !old.is_null() {
        NtClose(old as u64);
    }
    1
}
#[bridge::export]
pub unsafe extern "system" fn SetCurrentDirectoryA(name: *const u8) -> i32 {
    let mut name = wide(name);
    name.push(0);
    SetCurrentDirectoryW(name.as_ptr())
}
#[bridge::export]
pub extern "system" fn SetHandleCount(count: u32) -> u32 {
    count // stammt aus Windows 3.1 und bewirkt auch dort nichts mehr
}
#[bridge::export]
pub extern "system" fn GetLogicalDrives() -> u32 {
    crate::drives()
}
#[bridge::export]
pub unsafe extern "system" fn GetDriveTypeW(root: *const u16) -> u32 {
    if root.is_null() {
        return 3;
    }
    let name = text::slice(root);
    // `C:` allein geht auch. Sonst muss am Ende ein Schrägstrich stehen, und den Ordner muss es geben.
    if name.len() == 2 && name[1] == 0x3a {
        return crate::drive_of(root).map_or(1, |letter| crate::drive_kind(letter as u8));
    }
    const REMOTE: u32 = 4;
    // Ein Laufwerk im Netz ist auch dann eins, wenn der Server gerade nicht antwortet. Danach fragt hier niemand.
    if let [letter, 0x3a, _] = name {
        if u8::try_from(*letter).is_ok_and(|letter| crate::drive_kind(letter) == REMOTE) {
            return REMOTE;
        }
    }
    let is_folder = name.last().is_some_and(|&c| c == BACKSLASH || c == u16::from(b'/')) && has_folder(name);
    match full_path(name) {
        Some(full) if is_folder && crate::path::is_share(&full) => REMOTE,
        _ if is_folder => 3,
        _ => 1,
    }
}
#[bridge::export]
pub unsafe extern "system" fn GetDriveTypeA(root: *const u8) -> u32 {
    let root = (!root.is_null()).then(|| wide(root).into_iter().chain([0]).collect::<Vec<u16>>());
    GetDriveTypeW(root.as_ref().map_or(null(), |root| root.as_ptr()))
}
