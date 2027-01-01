// SPDX-License-Identifier: GPL-2.0-or-later
//! Alles, was den Datenträger ändert: Anlegen, Löschen, Verschieben, Kopieren, Merkmale.
use crate::{file::{kernel_path, no_file, open, open_how, query, How}, process::variable, *};
use alloc::{format, vec};
use core::ptr::null;
use nt::{access::*, *};

const SHARE_ALL: u32 = 7;
/// Auch Ordner öffnen, und Verweise selbst statt ihres Ziels
const ANY: u32 = 0;

unsafe fn set(file: u64, class: u32, data: &[u64], length: u32) -> Status {
    NtSetInformationFile(file, &mut [0; 2], data.as_ptr(), length, class)
}
/// Öffnet eine Datei, führt `work` aus und schließt sie wieder.
unsafe fn with(name: &[u16], access: u32, options: u32, work: impl FnOnce(u64) -> Status) -> Status {
    match open(name, access, SHARE_ALL, FILE_OPEN, options) {
        Ok(file) => {
            let status = work(file);
            NtClose(file);
            status
        }
        Err(status) => status,
    }
}

unsafe fn delete(name: &[u16], options: u32) -> i32 {
    done(with(name, DELETE, options, |file| set(file, FILE_DISPOSITION_INFORMATION, &[1], 1)))
}
#[bridge::export]
pub unsafe extern "system" fn DeleteFileW(name: *const u16) -> i32 {
    delete_file(text::slice(name))
}
unsafe fn delete_file(name: &[u16]) -> i32 {
    match file::device_name(name) {
        // Die Schnittstellen gibt es hier nicht, die übrigen Geräte lassen sich nicht löschen.
        Some([.., number]) if (0x31..=0x39).contains(number) => fail(2),
        Some(_) => fail(5),
        None => delete(name, FILE_NON_DIRECTORY_FILE),
    }
}
#[bridge::export]
pub unsafe extern "system" fn DeleteFileA(name: *const u8) -> i32 {
    delete_file(&wide(name))
}
#[bridge::export]
pub unsafe extern "system" fn RemoveDirectoryW(name: *const u16) -> i32 {
    delete(text::slice(name), FILE_DIRECTORY_FILE)
}
#[bridge::export]
pub unsafe extern "system" fn RemoveDirectoryA(name: *const u8) -> i32 {
    delete(&wide(name), FILE_DIRECTORY_FILE)
}

unsafe fn create_directory(name: &[u16], security: u64) -> i32 {
    let how = How { access: FILE_READ_DATA, share: SHARE_ALL, disposition: FILE_CREATE, background: false,
        options: FILE_DIRECTORY_FILE, attributes: 0, security, quality: 0 };
    match open_how(name, &how) {
        Ok((folder, _)) => done(NtClose(folder)),
        // Den Ordner darüber gibt es nicht.
        Err(Status::OBJECT_NAME_NOT_FOUND) => done(Status::OBJECT_PATH_NOT_FOUND),
        Err(status) => done(status),
    }
}
#[bridge::export]
pub unsafe extern "system" fn CreateDirectoryW(name: *const u16, security: u64) -> i32 {
    create_directory(text::slice(name), security)
}
#[bridge::export]
pub unsafe extern "system" fn CreateDirectoryA(name: *const u8, security: u64) -> i32 {
    create_directory(&wide(name), security)
}

const REPLACE_EXISTING: u32 = 1;
const COPY_ALLOWED: u32 = 2;
const WRITE_THROUGH: u32 = 8;
unsafe fn move_file(from: &[u16], to: &[u16], flags: u32, watcher: &mut Watcher) -> i32 {
    if flags & !(REPLACE_EXISTING | COPY_ALLOWED | WRITE_THROUGH) != 0 {
        return fail(ERROR_NOT_SUPPORTED); // etwa erst beim nächsten Start
    }
    let target = match kernel_path(to) {
        Ok(target) => target,
        Err(status) => return done(status),
    };
    let replace = flags & REPLACE_EXISTING != 0;
    match with(from, DELETE, ANY, |file| rename(file, &target, replace)) {
        // Auf ein anderes Laufwerk geht es nur als Kopie. Ganze Ordner kopiert Windows dabei nicht mit.
        Status::NOT_SAME_DEVICE if flags & COPY_ALLOWED != 0 => match copy(from, to, !replace, watcher) {
            Ok(()) => {
                // Lässt sich das Original nicht löschen, gilt es bei Windows trotzdem als gelungen.
                with(from, DELETE, FILE_NON_DIRECTORY_FILE, |file| set(file, FILE_DISPOSITION_INFORMATION, &[1], 1));
                1
            }
            Err(Failure::Stopped) => fail(1235),
            Err(Failure::Status(status)) => done(status),
        },
        status => done(status),
    }
}
unsafe fn rename(file: u64, target: &[u16], replace: bool) -> Status {
    // FILE_RENAME_INFORMATION: ersetzen, Ordner (keiner), Länge in Bytes, Name
    let mut data = vec![0u64; 3 + target.len().div_ceil(4)];
    let start = data.as_mut_ptr().cast::<u8>();
    start.write(replace.into());
    start.add(16).cast::<u32>().write(2 * target.len() as u32);
    core::ptr::copy_nonoverlapping(target.as_ptr().cast(), start.add(20), 2 * target.len());
    set(file, FILE_RENAME_INFORMATION, &data, (24 + 2 * target.len()) as u32)
}
#[bridge::export]
pub unsafe extern "system" fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32 {
    move_file(text::slice(from), text::slice(to), flags, &mut Watcher::none())
}
/// Zuzusehen gibt es nur etwas, wenn die Datei auf ein anderes Laufwerk kopiert wird.
#[bridge::export]
pub unsafe extern "system" fn MoveFileWithProgressW(from: *const u16, to: *const u16, routine: Option<Routine>, data: u64, flags: u32) -> i32 {
    move_file(text::slice(from), text::slice(to), flags, &mut Watcher { routine, data, cancel: null() })
}
#[bridge::export]
pub unsafe extern "system" fn MoveFileWithProgressA(from: *const u8, to: *const u8, routine: Option<Routine>, data: u64, flags: u32) -> i32 {
    move_file(&wide(from), &wide(to), flags, &mut Watcher { routine, data, cancel: null() })
}
#[bridge::export]
pub unsafe extern "system" fn MoveFileExA(from: *const u8, to: *const u8, flags: u32) -> i32 {
    move_file(&wide(from), &wide(to), flags, &mut Watcher::none())
}
#[bridge::export]
pub unsafe extern "system" fn MoveFileW(from: *const u16, to: *const u16) -> i32 {
    MoveFileExW(from, to, COPY_ALLOWED)
}
#[bridge::export]
pub unsafe extern "system" fn MoveFileA(from: *const u8, to: *const u8) -> i32 {
    MoveFileExA(from, to, COPY_ALLOWED)
}
/// Ersetzt eine Datei durch eine andere und hebt die alte auf Wunsch auf. Alter, Merkmale und Rechte der alten gehen auf die neue über.
/// Klappt etwas nicht, liegen beide wieder dort, wo sie waren.
#[bridge::export]
pub unsafe extern "system" fn ReplaceFileW(replaced: *const u16, new: *const u16, backup: *const u16, flags: u32,
    _exclude: u64, _reserved: u64) -> i32 {
    const FORGIVING: u32 = 2 | 4; // ohne Merkmale oder Rechte weitermachen
    const NOT_REMOVED: u32 = 1175;
    const NOT_MOVED: u32 = 1176;
    const ONLY_BACKUP: u32 = 1177;
    if flags & !(WRITE_THROUGH_REPLACE | FORGIVING) != 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let (replaced, new) = (text::slice(replaced), text::slice(new));
    let backup = if backup.is_null() { None } else { Some(text::slice(backup)) };
    let target = match kernel_path(replaced) {
        Ok(target) => target,
        Err(status) => return done(status),
    };
    // Wer eine von beiden offen hält und das nicht erlaubt, verhindert es, bevor sich etwas ändert.
    let mut kept = None;
    let status = with(replaced, GENERIC_READ | DELETE, FILE_NON_DIRECTORY_FILE, |file| match query::<5>(file, FILE_BASIC_INFORMATION) {
        Ok(facts) => {
            kept = Some((facts, rights(file)));
            Status::SUCCESS
        }
        Err(status) => status,
    });
    let Some((facts, old_rights)) = kept else { return done(status) };
    if facts[4] as u32 & FILE_ATTRIBUTE_READONLY != 0 {
        return fail(5);
    }
    let mut new_rights = None;
    let status = with(new, GENERIC_READ | GENERIC_WRITE | DELETE, FILE_NON_DIRECTORY_FILE, |file| {
        new_rights = rights(file);
        // Das Alter kommt von der alten, die letzte Änderung bleibt die der neuen.
        let status = set(file, FILE_BASIC_INFORMATION, &[facts[0], 0, 0, 0, facts[4]], 40);
        if flags & FORGIVING != 0 { Status::SUCCESS } else { status }
    });
    if status != Status::SUCCESS {
        return done(status);
    }
    // In demselben Ordner erben beide meistens dasselbe, dann gibt es nichts zu tun.
    let status = match &old_rights {
        Some(old) if new_rights != old_rights => with(new, WRITE_DAC, FILE_NON_DIRECTORY_FILE,
            |file| NtSetSecurityObject(file, DACL_SECURITY_INFORMATION, old.as_ptr().cast())),
        _ => Status::SUCCESS,
    };
    if status != Status::SUCCESS && flags & FORGIVING == 0 {
        return done(status);
    }
    let move_to = |from: &[u16], target: &[u16]| with(from, DELETE, FILE_NON_DIRECTORY_FILE, |file| rename(file, target, true));
    let Some(backup) = backup else {
        return if move_to(new, &target) == Status::SUCCESS { 1 } else { fail(NOT_REMOVED) };
    };
    match kernel_path(backup) {
        Ok(backup) if move_to(replaced, &backup) == Status::SUCCESS => {}
        _ => return fail(NOT_REMOVED),
    }
    if move_to(new, &target) == Status::SUCCESS {
        return 1;
    }
    fail(if move_to(backup, &target) == Status::SUCCESS { NOT_MOVED } else { ONLY_BACKUP })
}
/// REPLACEFILE_WRITE_THROUGH, laut Microsoft auch unter Windows ohne Wirkung
const WRITE_THROUGH_REPLACE: u32 = 1;
/// Wer was mit der Datei darf, als Beschreibung am Stück. Nicht jeder Datenträger kennt Rechte.
unsafe fn rights(file: u64) -> Option<Vec<u64>> {
    let mut needed = 0;
    NtQuerySecurityObject(file, DACL_SECURITY_INFORMATION, core::ptr::null_mut(), 0, &mut needed);
    let mut data = vec![0u64; (needed as usize).div_ceil(8)];
    let status = NtQuerySecurityObject(file, DACL_SECURITY_INFORMATION, data.as_mut_ptr().cast(), needed, &mut needed);
    (needed > 0 && status == Status::SUCCESS).then_some(data)
}

/// LPPROGRESS_ROUTINE: ganze Größe, davon kopiert, dasselbe für den Datenstrom, seine Nummer, Anlass, beide Dateien, eigener Wert
type Routine = unsafe extern "system" fn(nt::Word, nt::Word, nt::Word, nt::Word, u32, u32, nt::Word, nt::Word, nt::Word) -> u32;
/// Wer beim Kopieren zusieht und es abbrechen darf
pub struct Watcher {
    routine: Option<Routine>,
    data: u64,
    cancel: *const i32,
}
impl Watcher {
    fn none() -> Self {
        Watcher { routine: None, data: 0, cancel: null() }
    }
    unsafe fn report(&mut self, size: u64, copied: u64, begins: bool, files: [u64; 2]) -> Result<(), Failure> {
        if !self.cancel.is_null() && self.cancel.read_volatile() != 0 {
            return Err(Failure::Stopped);
        }
        let Some(routine) = self.routine else { return Ok(()) };
        // CALLBACK_CHUNK_FINISHED = 0, CALLBACK_STREAM_SWITCH = 1
        match routine(size as nt::Word, copied as nt::Word, size as nt::Word, copied as nt::Word, 1, begins.into(), (files[0]) as nt::Word, (files[1]) as nt::Word, self.data as nt::Word) {
            1 | 2 => Err(Failure::Stopped), // PROGRESS_CANCEL, PROGRESS_STOP
            answer => {
                if answer == 3 {
                    self.routine = None; // PROGRESS_QUIET
                }
                Ok(())
            }
        }
    }
}
enum Failure {
    Status(Status),
    /// Der Zuschauer wollte nicht mehr.
    Stopped,
}
impl From<Status> for Failure {
    fn from(status: Status) -> Self {
        Failure::Status(status)
    }
}
unsafe fn copy(from: &[u16], to: &[u16], keep_existing: bool, watcher: &mut Watcher) -> Result<(), Failure> {
    // Darf solange niemand hineinschreiben, scheitert auch eine Kopie auf sich selbst, statt die Datei zu leeren.
    let read = |share| open(from, GENERIC_READ, share, FILE_OPEN, FILE_NON_DIRECTORY_FILE);
    let source = read(FILE_SHARE_READ | FILE_SHARE_DELETE).or_else(|status| match status {
        Status::SHARING_VIOLATION => read(SHARE_ALL),
        status => Err(status),
    }).map_err(|status| no_file(from, status))?;
    let result = (|| {
        let facts = query::<5>(source, FILE_BASIC_INFORMATION)?;
        let create = |access| open_how(to, &How { access, share: FILE_SHARE_READ | FILE_SHARE_WRITE, background: false,
            disposition: if keep_existing { FILE_CREATE } else { FILE_OVERWRITE_IF },
            options: FILE_NON_DIRECTORY_FILE, attributes: facts[4] as u32, security: 0, quality: 0 });
        // Hält jemand das Ziel offen und will nicht, dass es verschwindet, bleibt ein abgebrochener Rest liegen.
        let target = create(GENERIC_WRITE | DELETE).or_else(|status| match status {
            Status::SHARING_VIOLATION => create(GENERIC_WRITE),
            status => Err(status),
        }).map_err(|status| no_file(to, status))?.0;
        let result = (|| {
            let size = query::<3>(source, FILE_STANDARD_INFORMATION)?[1];
            let (mut copied, files) = (0, [source, target]);
            watcher.report(size, 0, true, files)?;
            // Reicht der Platz nicht, zeigt sich das vor dem ersten Byte.
            if size > 0 && free_space(target)? < size {
                return Err(Status::DISK_FULL.into());
            }
            let mut buffer = vec![0u8; if size > 4 << 20 { 1 << 20 } else { 128 * 1024 }];
            loop {
                let mut result = [0; 2];
                match NtReadFile(source, 0, 0, 0, &mut result, buffer.as_mut_ptr(), buffer.len() as u32, null(), 0) {
                    Status::SUCCESS => {}
                    Status::END_OF_FILE => break,
                    error => return Err(error.into()),
                }
                match NtWriteFile(target, 0, 0, 0, &mut [0; 2], buffer.as_ptr(), result[1] as u32, 0, 0) {
                    Status::SUCCESS => {}
                    error => return Err(error.into()),
                }
                copied += result[1];
                watcher.report(size, copied, false, files)?;
            }
            // Die Kopie ist so alt wie das Original.
            match set(target, FILE_BASIC_INFORMATION, &[0, 0, facts[2], 0, 0], 40) {
                Status::SUCCESS => Ok(()),
                error => Err(error.into()),
            }
        })();
        if result.is_err() {
            set(target, FILE_DISPOSITION_INFORMATION, &[1], 1); // keine halben Kopien
        }
        NtClose(target);
        result
    })();
    NtClose(source);
    result
}
unsafe fn copy_file(from: &[u16], to: &[u16], keep_existing: bool, watcher: &mut Watcher) -> i32 {
    match copy(from, to, keep_existing, watcher) {
        Ok(()) => {
            set_last_error(0);
            1
        }
        Err(Failure::Stopped) => fail(1235), // ERROR_REQUEST_ABORTED
        Err(Failure::Status(Status::OBJECT_NAME_COLLISION)) => fail(80),
        Err(Failure::Status(status)) => done(status),
    }
}
#[bridge::export]
pub unsafe extern "system" fn CopyFileW(from: *const u16, to: *const u16, keep_existing: i32) -> i32 {
    copy_file(text::slice(from), text::slice(to), keep_existing != 0, &mut Watcher::none())
}
#[bridge::export]
pub unsafe extern "system" fn CopyFileA(from: *const u8, to: *const u8, keep_existing: i32) -> i32 {
    copy_file(&wide(from), &wide(to), keep_existing != 0, &mut Watcher::none())
}
#[bridge::export]
pub unsafe extern "system" fn CopyFileExW(from: *const u16, to: *const u16, routine: Option<Routine>, data: u64,
    cancel: *const i32, flags: u32) -> i32 {
    copy_file(text::slice(from), text::slice(to), flags & 1 != 0, &mut Watcher { routine, data, cancel })
}
#[bridge::export]
pub unsafe extern "system" fn CopyFileExA(from: *const u8, to: *const u8, routine: Option<Routine>, data: u64,
    cancel: *const i32, flags: u32) -> i32 {
    copy_file(&wide(from), &wide(to), flags & 1 != 0, &mut Watcher { routine, data, cancel })
}

unsafe fn set_attributes(name: &[u16], attributes: u32) -> i32 {
    // 0 hieße für den Kernel: nichts ändern.
    let attributes = if attributes == 0 { FILE_ATTRIBUTE_NORMAL } else { attributes };
    done(with(name, FILE_WRITE_ATTRIBUTES, ANY, |file| {
        set(file, FILE_BASIC_INFORMATION, &[0, 0, 0, 0, attributes.into()], 40)
    }))
}
#[bridge::export]
pub unsafe extern "system" fn SetFileAttributesW(name: *const u16, attributes: u32) -> i32 {
    set_attributes(text::slice(name), attributes)
}
#[bridge::export]
pub unsafe extern "system" fn SetFileAttributesA(name: *const u8, attributes: u32) -> i32 {
    set_attributes(&wide(name), attributes)
}
#[bridge::export]
pub unsafe extern "system" fn SetFileTime(file: u64, created: *const nt::Full, read: *const nt::Full,
    written: *const nt::Full) -> i32 {
    let time = |time: *const u64| if time.is_null() { 0 } else { time.read_unaligned() };
    done(set(file, FILE_BASIC_INFORMATION, &[time(created), time(read), time(written), 0, 0], 40))
}
/// Nummern der Klassen wie bei `GetFileInformationByHandleEx`
#[bridge::export]
pub unsafe extern "system" fn SetFileInformationByHandle(file: u64, class: u32, data: *const nt::Full, length: u32) -> i32 {
    let class = match class {
        0 => FILE_BASIC_INFORMATION,
        4 => FILE_DISPOSITION_INFORMATION,
        5 => FILE_ALLOCATION_INFORMATION,
        6 => FILE_END_OF_FILE_INFORMATION,
        3 => {
            let size = data.cast::<u8>().add(16).cast::<u32>().read() as usize / 2;
            let name: Vec<u16> = (0..size).map(|i| data.cast::<u8>().add(20 + 2 * i).cast::<u16>().read()).collect();
            let replace = data.cast::<u8>().read() != 0;
            return match kernel_path(&name) {
                Ok(target) => done(rename(file, &target, replace)),
                Err(status) => done(status),
            };
        }
        _ => return fail(ERROR_INVALID_PARAMETER),
    };
    done(NtSetInformationFile(file, &mut [0; 2], data, length, class))
}
#[bridge::export]
pub unsafe extern "system" fn GetFileInformationByHandleEx(file: u64, class: u32, data: *mut nt::Full, length: u32) -> i32 {
    let class = match class {
        0 => FILE_BASIC_INFORMATION,
        1 => FILE_STANDARD_INFORMATION,
        2 => FILE_NAME_INFORMATION,
        // Merkmale und wofür ein Verweis steht. Verweise gibt es nicht.
        9 if length >= 8 => {
            let mut basic = [0u64; 5];
            let status = NtQueryInformationFile(file, &mut [0; 2], basic.as_mut_ptr().cast(), 40, FILE_BASIC_INFORMATION);
            if status == Status::SUCCESS {
                data.cast::<[u32; 2]>().write([basic[4] as u32, 0]);
            }
            return done(status);
        }
        // Seriennummer des Laufwerks und 16 Bytes für die Nummer der Datei
        18 if length >= 24 => {
            let mut number = [0; 1];
            let status = NtQueryInformationFile(file, &mut [0; 2], number.as_mut_ptr().cast(), 8, FILE_INTERNAL_INFORMATION);
            if status == Status::SUCCESS {
                data.cast::<[nt::Full; 3]>().write([serial_of(file).into(), number[0], 0]);
            }
            return done(status);
        }
        9 | 18 => return fail(24), // ERROR_BAD_LENGTH
        // Was im Ordner liegt, bei der höheren Nummer wieder von vorn
        10 | 11 | 14 | 15 => {
            let kind = if class < 12 { FILE_ID_BOTH_DIRECTORY_INFORMATION } else { FILE_FULL_DIRECTORY_INFORMATION };
            return done(NtQueryDirectoryFile(file, 0, 0, 0, &mut [0; 2], data.cast(), length, kind, 0, 0, (class & 1) as _));
        }
        _ => return fail(ERROR_INVALID_PARAMETER),
    };
    done(NtQueryInformationFile(file, &mut [0; 2], data, length, class))
}

/// Freier Platz in Bytes auf dem Datenträger dieser Datei
unsafe fn free_space(file: u64) -> Result<u64, Status> {
    let mut data = [0u64; 3];
    match NtQueryVolumeInformationFile(file, &mut [0; 2], data.as_mut_ptr().cast(), 24, FILE_FS_SIZE_INFORMATION) {
        Status::SUCCESS => Ok(data[1].saturating_mul(data[2] & 0xffff_ffff).saturating_mul(data[2] >> 32)),
        error => Err(error),
    }
}
/// Freier und ganzer Platz in Clustern, Sektoren pro Cluster, Bytes pro Sektor.
unsafe fn space(folder: &[u16]) -> Result<[u64; 4], Status> {
    let mut data = [0u64; 3];
    let status = with(folder, FILE_READ_ATTRIBUTES, FILE_DIRECTORY_FILE, |folder| {
        NtQueryVolumeInformationFile(folder, &mut [0; 2], data.as_mut_ptr().cast(), 24, FILE_FS_SIZE_INFORMATION)
    });
    match status {
        Status::SUCCESS => Ok([data[1], data[0], data[2] as u32 as u64, data[2] >> 32]),
        error => Err(error),
    }
}
/// Ohne Angabe ist das Laufwerk des aktuellen Ordners gemeint.
unsafe fn or_root(name: *const u16) -> Vec<u16> {
    if name.is_null() { crate::path::current_directory()[..3].into() } else { text::slice(name).into() }
}
#[bridge::export]
pub unsafe extern "system" fn GetDiskFreeSpaceExW(folder: *const u16, usable: *mut nt::Full, all: *mut nt::Full,
    free: *mut nt::Full) -> i32 {
    match space(&or_root(folder)) {
        Ok([left, total, sectors, bytes]) => {
            for (target, count) in [(usable, left), (all, total), (free, left)] {
                if !target.is_null() {
                    target.write(count * sectors * bytes);
                }
            }
            1
        }
        Err(status) => done(status),
    }
}
#[bridge::export]
pub unsafe extern "system" fn GetDiskFreeSpaceExA(folder: *const u8, usable: *mut nt::Full, all: *mut nt::Full,
    free: *mut nt::Full) -> i32 {
    let name = (!folder.is_null()).then(|| ended(wide(folder)));
    GetDiskFreeSpaceExW(name.as_ref().map_or(null(), |name| name.as_ptr()), usable, all, free)
}
#[bridge::export]
pub unsafe extern "system" fn GetDiskFreeSpaceW(root: *const u16, sectors: *mut u32, bytes: *mut u32,
    free: *mut u32, all: *mut u32) -> i32 {
    match space(&or_root(root)) {
        Ok([left, total, per_cluster, per_sector]) => {
            for (target, value) in [(sectors, per_cluster), (bytes, per_sector), (free, left), (all, total)] {
                if !target.is_null() {
                    target.write(value as u32);
                }
            }
            1
        }
        Err(status) => done(status),
    }
}
#[bridge::export]
pub unsafe extern "system" fn GetDiskFreeSpaceA(root: *const u8, sectors: *mut u32, bytes: *mut u32,
    free: *mut u32, all: *mut u32) -> i32 {
    let name = (!root.is_null()).then(|| ended(wide(root)));
    GetDiskFreeSpaceW(name.as_ref().map_or(null(), |name| name.as_ptr()), sectors, bytes, free, all)
}
/// Ist das der oberste Ordner eines Laufwerks, und so geschrieben, wie Windows es verlangt?
unsafe fn check_root(name: &[u16]) -> Result<(), u32> {
    let is_slash = |c: &u16| *c == u16::from(b'\\') || *c == u16::from(b'/');
    if let Some((_, rest)) = volume::split(name) {
        return if rest.len() == 1 { Ok(()) } else { Err(if rest.is_empty() { 123 } else { 144 }) };
    }
    let name = match name {
        [a, b, 0x2e | 0x3f, c, rest @ ..] if [a, b, c].into_iter().all(is_slash) => rest,
        _ => name,
    };
    let end = [name, &[0]].concat();
    if name.is_empty() || name.get(1) == Some(&0x3a) && crate::drive_of(end.as_ptr()).is_none() {
        return Err(3);
    }
    let full = path::full_path(name).ok_or(123u32)?;
    if path::is_share(&full) {
        let rest = full.len() - path::root_length(&full);
        return if rest == 1 { Ok(()) } else { Err(if rest == 0 { 123 } else { 144 }) };
    }
    match name {
        [_, 0x3a] if full.len() == 3 => Ok(()),
        [.., last] if !is_slash(last) => Err(123),
        _ if full.len() == 3 => Ok(()),
        // ERROR_DIR_NOT_ROOT, wenn es ihn gibt
        _ => match with(name, FILE_READ_ATTRIBUTES, FILE_DIRECTORY_FILE, |_| Status::SUCCESS) {
            Status::SUCCESS => Err(144),
            status => Err(RtlNtStatusToDosError(status)),
        },
    }
}
#[bridge::export]
pub unsafe extern "system" fn GetVolumeInformationW(root: *const u16, name: *mut u16, name_size: u32,
    serial: *mut u32, longest: *mut u32, flags: *mut u32, system: *mut u16, system_size: u32) -> i32 {
    let mut data = [0u32; 64];
    let place = or_root(root);
    if let Err(error) = check_root(&place) {
        return fail(error);
    }
    let status = with(&place, FILE_READ_ATTRIBUTES, FILE_DIRECTORY_FILE, |folder| {
        NtQueryVolumeInformationFile(folder, &mut [0; 2], data.as_mut_ptr(), 256, FILE_FS_VOLUME_INFORMATION)
    });
    if status != Status::SUCCESS {
        return done(status);
    }
    // Dahinter steht der Name, seine Länge in Bytes davor.
    let label: Vec<u16> = core::slice::from_raw_parts(data.as_ptr().cast::<u16>().add(9), (data[3] as usize / 2).min(100)).to_vec();
    for (target, value) in [(serial, data[2]), (longest, 255), (flags, 0xe)] {
        if !target.is_null() {
            target.write(value);
        }
    }
    let mut about = [0u32; 32];
    let status = with(&place, FILE_READ_ATTRIBUTES, FILE_DIRECTORY_FILE, |folder| {
        NtQueryVolumeInformationFile(folder, &mut [0; 2], about.as_mut_ptr(), 128, FILE_FS_ATTRIBUTE_INFORMATION)
    });
    let format = match status {
        Status::SUCCESS => core::slice::from_raw_parts(about.as_ptr().add(3).cast::<u16>(), (about[2] as usize / 2).min(32)).to_vec(),
        _ => "FAT32".encode_utf16().collect(),
    };
    for (target, size, value) in [(name, name_size, label), (system, system_size, format)] {
        if !target.is_null() && give(&value, target, size) > value.len() as u32 {
            return fail(234); // ERROR_MORE_DATA
        }
    }
    1
}

#[bridge::export]
pub unsafe extern "system" fn GetVolumeInformationA(root: *const u8, name: *mut u8, name_size: u32,
    serial: *mut u32, longest: *mut u32, flags: *mut u32, system: *mut u8, system_size: u32) -> i32 {
    let root = (!root.is_null()).then(|| ended(wide(root)));
    let root = root.as_ref().map_or(core::ptr::null(), |root| root.as_ptr());
    let (mut long_name, mut long_system) = ([0u16; 101], [0u16; 16]);
    if GetVolumeInformationW(root, long_name.as_mut_ptr(), 101, serial, longest, flags, long_system.as_mut_ptr(), 16) == 0 {
        return 0;
    }
    for (target, size, value) in [(name, name_size, &long_name[..]), (system, system_size, &long_system)] {
        let value = narrow(&value[..value.iter().position(|&unit| unit == 0).unwrap_or(value.len())]);
        if !target.is_null() && give(&value, target, size) > value.len() as u32 {
            return fail(234);
        }
    }
    1
}

/// Ohne Namen verschwindet der alte.
#[bridge::export]
pub unsafe extern "system" fn SetVolumeLabelW(root: *const u16, name: *const u16) -> i32 {
    let name = if name.is_null() { &[] } else { text::slice(name) };
    if name.len() > 32 {
        return fail(154); // ERROR_LABEL_TOO_LONG
    }
    let mut data = [0u32; 17];
    data[0] = 2 * name.len() as u32;
    core::ptr::copy_nonoverlapping(name.as_ptr(), data.as_mut_ptr().add(1).cast(), name.len());
    done(with(&or_root(root), FILE_READ_ATTRIBUTES, FILE_DIRECTORY_FILE, |folder| {
        NtSetVolumeInformationFile(folder, &mut [0; 2], data.as_ptr(), 4 + data[0], FILE_FS_LABEL_INFORMATION)
    }))
}
/// Nummer des Laufwerks, auf dem diese Datei liegt
pub unsafe fn serial_of(file: u64) -> u32 {
    let mut data = [0u32; 64];
    match NtQueryVolumeInformationFile(file, &mut [0; 2], data.as_mut_ptr(), 256, FILE_FS_VOLUME_INFORMATION) {
        Status::SUCCESS => data[2],
        _ => 0,
    }
}
fn ended(mut name: Vec<u16>) -> Vec<u16> {
    name.push(0);
    name
}
fn temp_path() -> Vec<u16> {
    let name = |name: &str| variable(&name.encode_utf16().collect::<Vec<_>>());
    let mut path = name("TMP").or_else(|| name("TEMP")).or_else(|| name("USERPROFILE"))
        .unwrap_or_else(|| r"C:\".encode_utf16().collect());
    // Auch „C:“ ist erlaubt und meint den Arbeitsordner.
    path = file::full_path(&path).unwrap_or(path);
    if path.last() != Some(&(b'\\'.into())) {
        path.push(b'\\'.into());
    }
    path
}
#[bridge::export]
pub unsafe extern "system" fn GetTempPathW(size: u32, buffer: *mut u16) -> u32 {
    let path = temp_path();
    if !buffer.is_null() {
        // Passt er, folgen Nullen bis zum Ende des Puffers. Sonst werden es nur so viele, wie der Aufrufer Platz nennt.
        core::ptr::write_bytes(buffer, 0, size.min(0x7fff) as usize);
    }
    give(&path, buffer, size)
}
/// Für Dienste nennt Windows hier einen eigenen Ordner, für alle anderen denselben.
#[bridge::export]
pub unsafe extern "system" fn GetTempPath2W(size: u32, buffer: *mut u16) -> u32 {
    GetTempPathW(size, buffer)
}
#[bridge::export]
pub unsafe extern "system" fn GetTempPath2A(size: u32, buffer: *mut u8) -> u32 {
    GetTempPathA(size, buffer)
}
#[bridge::export]
pub unsafe extern "system" fn GetTempPathA(size: u32, buffer: *mut u8) -> u32 {
    give(&narrow(&temp_path()), buffer, size)
}
/// `<Ordner>\<bis zu drei Buchstaben><Zahl>.tmp`. Ohne Zahl wird eine freie gesucht und die
/// Datei gleich angelegt.
unsafe fn temp_name(folder: &[u16], prefix: &[u16], number: u32) -> Result<(Vec<u16>, u32), Status> {
    let name = |number: u32| {
        let mut path = folder.to_vec();
        if path.last() != Some(&(b'\\'.into())) {
            path.push(b'\\'.into());
        }
        path.extend(prefix.iter().take(3));
        path.extend(format!("{number:X}.tmp").encode_utf16());
        path
    };
    let place: Vec<u16> = folder.iter().copied().chain([0]).collect();
    let found = file::GetFileAttributesW(place.as_ptr());
    if found == u32::MAX || found & 0x10 == 0 {
        return Err(Status::NOT_A_DIRECTORY);
    }
    if number & 0xffff != 0 {
        return Ok((name(number & 0xffff), number & 0xffff));
    }
    let mut time = 0;
    NtQuerySystemTime(&mut time);
    for i in 0..0xffff {
        let number = ((time / 10_000) as u32).wrapping_add(i) & 0xffff;
        let path = name(number);
        match open(&path, GENERIC_WRITE, 0, FILE_CREATE, FILE_NON_DIRECTORY_FILE) {
            _ if number == 0 => {}
            Ok(file) => {
                NtClose(file);
                return Ok((path, number));
            }
            Err(Status::OBJECT_NAME_COLLISION | Status::DELETE_PENDING | Status::FILE_IS_A_DIRECTORY) => {}
            Err(Status::OBJECT_PATH_NOT_FOUND | Status::OBJECT_NAME_NOT_FOUND) => return Err(Status::NOT_A_DIRECTORY),
            Err(status) => return Err(status),
        }
    }
    Err(Status::OBJECT_NAME_COLLISION)
}
#[bridge::export]
pub unsafe extern "system" fn GetTempFileNameW(folder: *const u16, prefix: *const u16, number: u32,
    buffer: *mut u16) -> u32 {
    match temp_name(text::slice(folder), text::slice(prefix), number) {
        Ok((name, number)) => {
            give(&name, buffer, 260);
            number
        }
        Err(status) => done(status) as u32,
    }
}
#[bridge::export]
pub unsafe extern "system" fn GetTempFileNameA(folder: *const u8, prefix: *const u8, number: u32,
    buffer: *mut u8) -> u32 {
    match temp_name(&wide(folder), &wide(prefix), number) {
        Ok((name, number)) => {
            give(&narrow(&name), buffer, 260);
            number
        }
        Err(status) => done(status) as u32,
    }
}

#[bridge::export]
pub unsafe extern "system" fn ReplaceFileA(replaced: *const u8, new: *const u8, backup: *const u8, flags: u32, exclude: u64, reserved: u64) -> i32 {
    let [replaced, new, backup] = [replaced, new, backup].map(|name| (!name.is_null()).then(|| wide(name).into_iter().chain([0]).collect::<Vec<u16>>()));
    let place = |name: &Option<Vec<u16>>| name.as_ref().map_or(core::ptr::null(), |name| name.as_ptr());
    ReplaceFileW(place(&replaced), place(&new), place(&backup), flags, exclude, reserved)
}
/// Pfad einer offenen Datei. Mit `flags` = 0 steht `\\?\` davor.
#[bridge::export]
pub unsafe extern "system" fn GetFinalPathNameByHandleW(file: u64, buffer: *mut u16, size: u32, flags: u32) -> u32 {
    let mut data = vec![0u64; 8200];
    let status = NtQueryInformationFile(file, &mut [0; 2], data.as_mut_ptr(), 65_600, FILE_NAME_INFORMATION);
    if failed(status) {
        return 0;
    }
    let start = data.as_ptr().cast::<u32>();
    let name = core::slice::from_raw_parts(start.add(1).cast::<u16>(), start.read() as usize / 2);
    let mut full = Vec::new();
    match flags & 7 {
        0 => {
            // Länge in Bytes, dann `\??\C:`
            let mut volume = [0u64; 8];
            let status = NtQueryInformationFile(file, &mut [0; 2], volume.as_mut_ptr(), 64, FILE_VOLUME_NAME_INFORMATION);
            if failed(status) {
                return 0;
            }
            let start = volume.as_ptr().cast::<u16>();
            match start.read() / 2 {
                6 => full.extend([92, 92, 63, 92, start.add(6).read(), 58]),
                _ => full.extend(r"\\?\UNC".encode_utf16()), // auf einer Freigabe
            }
        }
        2 => {
            // VOLUME_NAME_NT, dort steht der Pfad gleich mit dabei.
            let status = NtQueryObject(file, nt::OBJECT_NAME_INFORMATION, data.as_mut_ptr().cast(), 65_600, core::ptr::null_mut());
            if failed(status) {
                return 0;
            }
            let bytes = data.as_ptr().cast::<u16>().read();
            let text = data.as_ptr().cast::<u8>().add(2 * size_of::<usize>()).cast::<u16>();
            return give(core::slice::from_raw_parts(text, usize::from(bytes) / 2), buffer, size);
        }
        4 => {} // VOLUME_NAME_NONE
        _ => return fail(ERROR_NOT_SUPPORTED) as u32,
    }
    full.extend(name);
    give(&full, buffer, size)
}
/// Alte Kurznamen gibt es nur beim Öffnen, beide Funktionen liefern den Namen unverändert.
#[bridge::export]
pub unsafe extern "system" fn GetLongPathNameW(name: *const u16, buffer: *mut u16, size: u32) -> u32 {
    if name.is_null() {
        return fail(ERROR_INVALID_PARAMETER) as u32;
    }
    if file::GetFileAttributesW(name) == u32::MAX {
        return 0;
    }
    give(&as_stored(text::slice(name)), buffer, size)
}
/// Derselbe Pfad mit den Namen, wie sie auf dem Datenträger stehen. Trennzeichen, `.` und `..` bleiben, wie sie sind.
unsafe fn as_stored(path: &[u16]) -> Vec<u16> {
    let is_end = |&unit: &u16| unit == u16::from(b'\\') || unit == u16::from(b'/');
    let mut full: Vec<u16> = Vec::new();
    for part in path.split_inclusive(is_end) {
        let name = part.strip_suffix(&[part[part.len() - 1]]).filter(|_| is_end(&part[part.len() - 1])).unwrap_or(part);
        let from = full.len();
        full.extend_from_slice(name);
        if name.iter().any(|unit| ![b'.', b':', b'?', b'*'].map(u16::from).contains(unit)) && !name.contains(&b':'.into()) {
            full.push(0);
            let mut found = [0u32; 148];
            let search = file::FindFirstFileW(full.as_ptr(), found.as_mut_ptr().cast());
            full.pop();
            if search != INVALID_HANDLE {
                file::FindClose(search as *mut _);
                full.truncate(from);
                full.extend_from_slice(text::slice(found.as_ptr().add(11).cast()));
            }
        }
        full.extend_from_slice(&part[name.len()..]);
    }
    full
}
#[bridge::export]
pub unsafe extern "system" fn GetShortPathNameW(name: *const u16, buffer: *mut u16, size: u32) -> u32 {
    GetLongPathNameW(name, buffer, size)
}
/// COPYFILE2_EXTENDED_PARAMETERS: Größe, Merkmale, Abbruch, Zuschauer, sein Wert
#[repr(C)]
pub struct CopyParameters {
    size: u32,
    flags: u32,
    cancel: Word,
    routine: Word,
    data: Word,
}
/// Wie `CopyFileEx`, liefert den Fehler aber als HRESULT. Sein Zuschauer bekäme ganz andere Angaben, die gibt es noch nicht.
#[bridge::export]
pub unsafe extern "system" fn CopyFile2(from: *const u16, to: *const u16, parameters: *const CopyParameters) -> u32 {
    let as_result = |error: u32| 0x8007_0000 | error;
    let (mut flags, mut cancel) = (0, 0);
    if !parameters.is_null() {
        if (*parameters).size as usize != size_of::<CopyParameters>() {
            return 0x8007_0057; // E_INVALIDARG
        }
        if (*parameters).routine != 0 {
            fail(ERROR_NOT_SUPPORTED);
            return as_result(ERROR_NOT_SUPPORTED);
        }
        (flags, cancel) = ((*parameters).flags, (*parameters).cancel);
    }
    let mut watcher = Watcher { routine: None, data: 0, cancel: cancel as *const i32 };
    if copy_file(text::slice(from), text::slice(to), flags & 1 != 0, &mut watcher) != 0 { 0 } else { as_result(client::last_error()) }
}
#[bridge::export]
pub unsafe extern "system" fn GetFinalPathNameByHandleA(file: u64, buffer: *mut u8, size: u32, flags: u32) -> u32 {
    let mut full = vec![0u16; 0x8000];
    match GetFinalPathNameByHandleW(file, full.as_mut_ptr(), 0x8000, flags) as usize {
        0 => 0,
        length => give(&narrow(&full[..length]), buffer, size),
    }
}
/// Zeigt, was in einer Datei noch von früher steht. Das Recht dazu hat kein Programm.
#[bridge::export]
pub unsafe extern "system" fn SetFileValidData(file: u64, _length: nt::Full) -> i32 {
    const WRITE_DATA: u32 = 2;
    let mut facts = [0u32; 14];
    if failed(NtQueryObject(file, 0, facts.as_mut_ptr().cast(), 56, core::ptr::null_mut())) || file::GetFileType(file) == 0 {
        return fail(6);
    }
    fail(if facts[1] & WRITE_DATA == 0 { 5 } else { 1314 }) // ERROR_PRIVILEGE_NOT_HELD
}
/// Dateien nach ihrer Nummer findet unser Dateisystem nicht.
#[bridge::export]
pub unsafe extern "system" fn OpenFileById(_near: u64, id: *const u32, _access: u32, _share: u32, _security: u64, _flags: u32) -> u64 {
    fail(if id.is_null() { ERROR_INVALID_PARAMETER } else { ERROR_NOT_SUPPORTED });
    INVALID_HANDLE
}
