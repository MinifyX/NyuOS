// SPDX-License-Identifier: GPL-2.0-or-later
//! Der echte Datenträger für `ordner::work`, dazu Ordner lesen und auf Änderungen achten
use crate::{archive, real};
pub use crate::real::read;
use alloc::{boxed::Box, format, string::String, vec::Vec};
use client::{kernel32::*, last_error, Found, NO_HANDLE};
use ordner::{names::*, work::*, Path};
use papierkorb::ended;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetSystemTimeAsFileTime(now: *mut nt::Full);
    fn SetFileTime(file: u64, made: *const nt::Full, read: *const nt::Full, written: *const nt::Full) -> i32;
    fn GetDiskFreeSpaceExW(folder: *const u16, usable: *mut nt::Full, all: *mut nt::Full, free: *mut nt::Full) -> i32;
    fn GetLogicalDrives() -> u32;
    fn GetDriveTypeW(root: *const u16) -> u32;
    fn GetVolumeInformationW(root: *const u16, name: *mut u16, name_size: u32, serial: u64, longest: u64, flags: u64, system: u64, system_size: u32) -> i32;
    pub fn CreateThread(security: u64, stack: u64, entry: unsafe extern "system" fn(u64) -> u32, argument: u64, flags: u32, id: u64) -> u64;
    pub fn FindFirstChangeNotificationW(name: *const u16, tree: i32, filter: u32) -> u64;
    pub fn FindNextChangeNotification(watch: u64) -> i32;
    pub fn FindCloseChangeNotification(watch: u64) -> i32;
    pub fn WaitForSingleObject(handle: u64, time: u32) -> u32;
    pub fn Sleep(time: u32);
}
#[bridge::import]
#[link(name = "mpr", kind = "raw-dylib")]
extern "system" {
    pub fn WNetRestoreConnectionW(window: u64, letter: *const u16) -> u32;
}
pub const FOLDER: u32 = 0x10;
pub const HIDDEN: u32 = 2;
pub const LINK: u32 = 0x400;

pub struct Real;
impl Disk for Real {
    fn info(&mut self, path: &[u16]) -> Result<Info, u32> {
        real::info(path)
    }
    fn list(&mut self, path: &[u16]) -> Result<Vec<(Path, Info)>, u32> {
        real::list(path)
    }
    fn make_folder(&mut self, path: &[u16]) -> Result<(), u32> {
        real::make_folder(path)
    }
    fn copy(&mut self, from: &[u16], to: &[u16], go: &mut dyn FnMut(u64) -> bool) -> Result<(), u32> {
        real::copy(from, to, go)
    }
    fn renew(&mut self, path: &[u16]) {
        let mut now = nt::Full::default();
        unsafe {
            GetSystemTimeAsFileTime(&mut now);
            // FILE_WRITE_ATTRIBUTES geht auch bei schreibgeschützten Dateien.
            let file = CreateFileW(ended(path).as_ptr(), 0x100, 7, 0, 3, 0, 0);
            if file != NO_HANDLE {
                SetFileTime(file, core::ptr::null(), core::ptr::null(), &now);
                CloseHandle(file);
            }
        }
    }
    fn rename(&mut self, from: &[u16], to: &[u16]) -> Result<(), u32> {
        real::rename(from, to)
    }
    fn remove(&mut self, path: &[u16], folder: bool) -> Result<(), u32> {
        real::remove(path, folder)
    }
    fn throw(&mut self, path: &[u16]) -> Result<Thrown, u32> {
        unsafe { papierkorb::throw(path) }.map(|item| Thrown { now: item.now, from: item.from })
    }
    fn restore(&mut self, thrown: &Thrown, to: &[u16]) -> Result<(), u32> {
        unsafe { papierkorb::find(&thrown.now).ok_or(NOT_FOUND)?.restore(to) }
    }
    fn pack(&mut self, all: &[Packed], to: &[u16], seven: bool, lock: Option<&Lock>, go: Go) -> Result<Vec<(Path, u32)>, u32> {
        archive::pack(all, to, seven, lock, go)
    }
    fn unpack(&mut self, from: &[u16], to: &[u16], password: Option<&[u8]>, go: Go) -> Result<Vec<(Path, u32)>, u32> {
        archive::unpack(from, to, password, go)
    }
}
pub fn now() -> u64 {
    let mut now = 0;
    unsafe { GetSystemTimeAsFileTime(&mut now) };
    now
}
/// Passt etwas in diesem Ordner? Hört beim Ersten auf.
pub fn any(path: &[u16], fits: impl Fn(u32) -> bool) -> bool {
    unsafe {
        let mut found = Found::EMPTY;
        let search = FindFirstFileW(ended(&join(path, &[42])).as_ptr(), &mut found);
        if search == NO_HANDLE {
            return false;
        }
        let mut good = false;
        loop {
            good |= !matches!(found.name(), [46] | [46, 46]) && fits(found.attributes);
            if good || FindNextFileW(search, &mut found) == 0 {
                break;
            }
        }
        FindClose(search);
        good
    }
}
/// Liegt das auf einem anderen Rechner? Danach zu fragen kostet nichts.
pub fn is_far(path: &[u16]) -> bool {
    const REMOTE: u32 = 4;
    match path {
        [92, 92, first, ..] => *first != 63,
        [letter, 58, ..] => unsafe { GetDriveTypeW([*letter, 58, 92, 0].as_ptr()) == REMOTE },
        _ => false,
    }
}
/// Zu welcher Freigabe ein Laufwerk gehört, und ob der Server zuletzt geantwortet hat
fn share(letter: u16) -> Option<(String, bool)> {
    let (mut buffer, mut needed) = (alloc::vec![0u16; 16 << 10], 0);
    let status = unsafe { client::ntdll::NyuQueryShares(core::ptr::null(), 0, buffer.as_mut_ptr(), 2 * buffer.len() as u32, &mut needed) };
    if status != nt::Status::SUCCESS {
        return None;
    }
    text(&buffer[..needed as usize / 2]).lines().find_map(|line| {
        let mut parts = line.split('|');
        let (own, path) = (parts.next()?, parts.next()?);
        let ready = parts.nth(1)?.parse() == Ok(nt::share::SHARE_READY);
        (units(own) == [letter]).then(|| (path.into(), ready))
    })
}
/// Lohnt es sich zu warten? Liegt etwas auf einem Server, von dem gerade nichts kommt, reißt er sonst alles andere mit.
pub fn is_near(path: &[u16]) -> bool {
    !is_far(path) || path.get(1) == Some(&58) && share(path[0]).is_some_and(|(_, ready)| ready)
}
/// Für Kleinigkeiten, die das Fenster gleich selbst erledigt: Antwortet der Ort? Auf ein fernes Laufwerk wartet es höchstens eine Sekunde.
pub fn answers(path: &[u16]) -> bool {
    use core::sync::atomic::{AtomicU32, Ordering::Relaxed};
    if !is_far(path) {
        return true;
    }
    let (state, place) = (alloc::sync::Arc::new(AtomicU32::new(0)), path.to_vec());
    let told = state.clone();
    spawn(Box::new(move || {
        // Dass es etwas nicht gibt, ist auch eine Antwort.
        let good = !matches!(real::info(&place), Err(53 | 58 | 59 | 64 | 121));
        told.store(1 + u32::from(good), Relaxed);
    }));
    for _ in 0..100 {
        if state.load(Relaxed) != 0 {
            break;
        }
        unsafe { Sleep(10) };
    }
    state.load(Relaxed) == 2
}
/// Steht da, wenn `answers` Nein sagt.
pub const SILENT: &str = "Der andere Rechner antwortet gerade nicht.";
/// Ganzer und freier Platz
pub fn space(path: &[u16]) -> Option<(u64, u64)> {
    let (mut all, mut free) = (0, 0);
    (unsafe { GetDiskFreeSpaceExW(ended(path).as_ptr(), &mut free, &mut all, core::ptr::null_mut()) } != 0).then_some((all, free))
}
pub fn drives() -> Vec<Path> {
    let set = unsafe { GetLogicalDrives() };
    (0..26u16).filter(|bit| set & 1 << bit != 0).map(|bit| [b'A' as u16 + bit, 58, 92].to_vec()).collect()
}
/// Wie bei Windows, `Daten (D:)`
pub fn title(root: &[u16]) -> String {
    if is_far(root) {
        // Den Namen weiß schon der Kernel, dafür braucht es den Server nicht.
        let share = share(root[0]).map(|(path, _)| path).unwrap_or_default();
        let name = share.rsplit('\\').next().filter(|name| !name.is_empty()).unwrap_or("Netzlaufwerk");
        return format!("{name} ({})", text(&root[..2]));
    }
    let mut label = [0u16; 64];
    unsafe { GetVolumeInformationW(ended(root).as_ptr(), label.as_mut_ptr(), 64, 0, 0, 0, 0, 0) };
    let label = text(label.split(|&unit| unit == 0).next().unwrap_or(&[]));
    let label = if label.is_empty() { "Laufwerk" } else { &label };
    format!("{label} ({})", text(&root[..2.min(root.len())]))
}
/// Nummer des Datenträgers, auf dem das liegt. Bei Freigaben ohne Nummer steht der Name dafür.
pub fn serial(path: &[u16]) -> Option<u32> {
    let root: Path = match path {
        [letter, 58, ..] => alloc::vec![*letter, 58, 92],
        _ => path.split(|&unit| unit == 92).take(4).collect::<Vec<_>>().join(&92).into_iter().chain([92]).collect(),
    };
    let mut serial = 0u32;
    unsafe { GetVolumeInformationW(ended(&root).as_ptr(), core::ptr::null_mut(), 0, &mut serial as *mut u32 as u64, 0, 0, 0, 0) };
    // Der Name selbst wird nicht gemerkt.
    Some(serial).filter(|&serial| serial != 0).or_else(|| Some(root.iter().fold(0x811c_9dc5, |sum: u32, &unit| (sum ^ u32::from(unit)).wrapping_mul(0x0100_0193))))
}
/// Startet einen Thread, der `work` ausführt und dann endet.
pub fn spawn(work: Box<dyn FnOnce() + Send>) {
    unsafe extern "system" fn entry(argument: u64) -> u32 {
        Box::from_raw(argument as *mut Box<dyn FnOnce() + Send>)();
        0
    }
    unsafe {
        let work = Box::into_raw(Box::new(work)) as u64;
        let thread = CreateThread(0, 0, entry, work, 0, 0);
        if thread == 0 {
            entry(work); // Dann eben hier, das Fenster steht solange.
        } else {
            CloseHandle(thread);
        }
    }
}
/// Eine kleine Datei am Stück, höchstens `most` Bytes davon
pub fn load(path: &[u16], most: usize) -> Option<Vec<u8>> {
    unsafe {
        // GENERIC_READ, OPEN_EXISTING
        let file = CreateFileW(ended(path).as_ptr(), 0x8000_0000, 7, 0, 3, 0, 0);
        if file == NO_HANDLE {
            return None;
        }
        let (mut data, mut count) = (alloc::vec![0u8; most], 0);
        let good = ReadFile(file, data.as_mut_ptr(), most as u32, &mut count, 0) != 0;
        CloseHandle(file);
        data.truncate(count as usize);
        good.then_some(data)
    }
}
/// Setzt Umgebungsvariablen ein.
pub fn expanded(path: &[u16]) -> Path {
    let mut target = [0u16; 1024];
    let length = unsafe { ExpandEnvironmentStringsW(ended(path).as_ptr(), target.as_mut_ptr(), 1024) } as usize;
    if (1..=1024).contains(&length) { target[..length - 1].to_vec() } else { path.to_vec() }
}
/// Warum etwas nicht ging
pub fn reason(error: u32) -> &'static str {
    match error {
        2 | 3 => "gibt es nicht mehr",
        5 => "dafür fehlen die Rechte",
        19 => "der Datenträger lässt sich nur lesen",
        32 | 33 => "ist noch geöffnet",
        NO_BIN => "geht hier nicht",
        EXISTS | 183 => "den Namen gibt es schon",
        53 | 59 | 64 | 121 => "der andere Rechner antwortet nicht",
        67 => "diese Freigabe gibt es dort nicht",
        1326 => "dort stimmt der Benutzername oder das Kennwort nicht",
        111 | 206 => "der Pfad wird zu lang",
        112 => "der Datenträger ist voll",
        123 => "der Name geht nicht",
        INTO_ITSELF => "das Ziel liegt im Ordner selbst",
        145 => "darin ist noch etwas",
        223 => "ist zu groß für diesen Datenträger",
        archive::BROKEN => "das Archiv ist beschädigt",
        LOCKED | LOCKED_NAMES => "braucht ein Kennwort",
        WRONG => "das Kennwort stimmt nicht",
        archive::CIPHER => "diese Verschlüsselung kennen wir noch nicht",
        archive::METHOD => "so gepackt können wir es noch nicht lesen",
        archive::LINK => "ist eine Verknüpfung, die es hier nicht gibt",
        archive::MEMORY => "braucht zu viel Arbeitsspeicher",
        archive::PART_MISSING => "ein Teil des Archivs fehlt",
        CHANGED => "hat sich unterdessen geändert",
        _ => "ließ sich nicht lesen oder schreiben",
    }
}
/// Neue leere Datei
pub fn make_file(path: &[u16]) -> Result<(), u32> {
    // GENERIC_WRITE, CREATE_NEW
    let file = unsafe { CreateFileW(ended(path).as_ptr(), 0x4000_0000, 0, 0, 1, 0, 0) };
    if file == NO_HANDLE {
        return Err(last_error().max(1));
    }
    unsafe { CloseHandle(file) };
    Ok(())
}
