// SPDX-License-Identifier: GPL-2.0-or-later
//! Aufrufe von Windows, die nur die Automationen brauchen
use alloc::{format, string::String, vec::Vec};
use base::text::slice;
use client::{kernel32::*, Found};
use core::ptr::null;
use gui::wide;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn LocalFree(memory: u64) -> u64;
    pub fn CreateThread(security: u64, stack: u64, entry: unsafe extern "system" fn(u64) -> u32, argument: u64, flags: u32, id: u64) -> u64;
    pub fn CreateEventW(security: u64, manual: i32, set: i32, name: *const u16) -> u64;
    pub fn SetEvent(event: u64) -> i32;
    pub fn ResetEvent(event: u64) -> i32;
    pub fn CreateMutexW(security: u64, owned: i32, name: *const u16) -> u64;
    pub fn OpenMutexW(access: u32, inherit: i32, name: *const u16) -> u64;
    pub fn ReleaseMutex(mutex: u64) -> i32;
    pub fn WaitForSingleObject(handle: u64, time: u32) -> u32;
    pub fn GetSystemTimeAsFileTime(time: *mut nt::Full);
    pub fn FileTimeToLocalFileTime(time: *const nt::Full, local: *mut nt::Full) -> i32;
    pub fn CreatePipe(read: *mut u64, write: *mut u64, security: *const [nt::Word; 3], size: u32) -> i32;
    pub fn PeekNamedPipe(pipe: u64, buffer: u64, size: u32, read: u64, there: *mut u32, left: u64) -> i32;
    pub fn SetHandleInformation(handle: u64, mask: u32, flags: u32) -> i32;
    pub fn TerminateProcess(process: u64, code: u32) -> i32;
    pub fn GetExitCodeProcess(process: u64, code: *mut u32) -> i32;
    pub fn MultiByteToWideChar(page: u32, flags: u32, from: *const u8, length: i32, to: *mut u16, room: i32) -> i32;
    pub fn GetLogicalDrives() -> u32;
    pub fn GetDriveTypeW(root: *const u16) -> u32;
    fn GetVolumeInformationW(root: *const u16, name: *mut u16, size: u32, serial: u64, longest: u64, flags: u64, system: u64, room: u32) -> i32;
    fn CreateToolhelp32Snapshot(flags: u32, id: u32) -> u64;
    fn Process32FirstW(list: u64, entry: *mut Running) -> i32;
    fn Process32NextW(list: u64, entry: *mut Running) -> i32;
    fn QueryFullProcessImageNameW(process: u64, flags: u32, name: *mut u16, size: *mut u32) -> i32;
    pub fn FindFirstChangeNotificationW(name: *const u16, tree: i32, filter: u32) -> u64;
    pub fn FindNextChangeNotification(watch: u64) -> i32;
    pub fn FindCloseChangeNotification(watch: u64) -> i32;
}
#[bridge::import]
#[link(name = "shell32", kind = "raw-dylib")]
extern "system" {
    pub fn ShellExecuteW(window: u64, verb: *const u16, file: *const u16, arguments: *const u16, folder: *const u16, show: i32) -> nt::SignedWord;
    fn SHBrowseForFolderW(request: *const [u64; 8]) -> *mut u8;
    fn SHGetPathFromIDListW(list: *const u8, path: *mut u16) -> i32;
    fn SHGetKnownFolderPath(id: *const [u32; 4], flags: u32, token: u64, path: *mut *mut u16) -> i32;
}
#[bridge::import]
#[link(name = "ole32", kind = "raw-dylib")]
extern "system" {
    fn CoTaskMemFree(place: *mut u8);
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn OpenProcessToken(process: u64, access: u32, token: *mut u64) -> i32;
    fn GetTokenInformation(token: u64, class: u32, buffer: *mut u8, length: u32, needed: *mut u32) -> i32;
    fn ConvertSidToStringSidW(sid: *const u8, text: *mut *mut u16) -> i32;
}
/// Kennung des eigenen Kontos, `S-1-5-…`
pub unsafe fn own_sid() -> Option<String> {
    let (mut token, mut data, mut needed, mut text) = (0, [0u64; 16], 0, core::ptr::null_mut());
    // TOKEN_QUERY, TokenUser
    if OpenProcessToken(u64::MAX, 8, &mut token) == 0 {
        return None;
    }
    let good = GetTokenInformation(token, 1, data.as_mut_ptr().cast(), 128, &mut needed) != 0 && ConvertSidToStringSidW(data[0] as *const u8, &mut text) != 0;
    CloseHandle(token);
    if !good {
        return None;
    }
    let sid = String::from_utf16(slice(text)).ok();
    LocalFree(text as u64);
    sid
}
/// PROCESSENTRY32W
#[repr(C)]
struct Running {
    size: u32,
    uses: u32,
    id: u32,
    heap: nt::Word,
    rest: [u32; 5],
    name: [u16; 260],
}
/// Von 1601 bis 1970, in Sekunden
const YEARS: i64 = 11_644_473_600;

/// Ein Zeitpunkt aus dem Dateisystem an der Wand, in Sekunden seit 1970
pub fn local(time: u64) -> i64 {
    let mut wall = 0;
    unsafe { FileTimeToLocalFileTime(&time, &mut wall) };
    (wall / 10_000_000) as i64 - YEARS
}
pub fn now() -> i64 {
    let mut time = 0;
    unsafe { GetSystemTimeAsFileTime(&mut time) };
    local(time)
}
pub fn size(found: &Found) -> u64 {
    u64::from(found.size_high) << 32 | u64::from(found.size_low)
}
/// Alles in einem Ordner, ohne `.`, Verstecktes und Teile des Systems. Verweise führten im Kreis.
pub unsafe fn list(folder: &str) -> Result<Vec<(String, Found)>, u32> {
    const SKIPPED: u32 = 2 | 4 | 0x400;
    let (mut found, mut all) = (Found::EMPTY, Vec::new());
    let search = FindFirstFileW(wide(&ablauf::place::join(folder, "*")).as_ptr(), &mut found);
    if search == u64::MAX {
        // Ein leeres Laufwerk hat nicht einmal `.`.
        return match client::last_error() { 2 | 18 => Ok(all), code => Err(code.max(1)) };
    }
    loop {
        let name = String::from_utf16_lossy(found.name());
        if found.attributes & SKIPPED == 0 && name != "." && name != ".." {
            all.push((name, found));
        }
        if FindNextFileW(search, &mut found) == 0 {
            break;
        }
    }
    FindClose(search);
    Ok(all)
}
pub unsafe fn info(path: &str) -> Option<Found> {
    let mut found = Found::EMPTY;
    let search = FindFirstFileW(wide(path).as_ptr(), &mut found);
    (search != u64::MAX).then(|| {
        FindClose(search);
        found
    })
}
/// Schreibt gerade niemand mehr daran?
pub unsafe fn is_free(path: &str) -> bool {
    let file = CreateFileW(wide(path).as_ptr(), 0x8000_0000, 1, 0, 3, 0, 0);
    if file != u64::MAX {
        CloseHandle(file);
    }
    file != u64::MAX
}
/// Buchstaben der Datenträger, die hier stecken. CDs und Laufwerke im Netz zählen nicht, ein Leser ohne Karte auch nicht.
pub unsafe fn drives() -> Vec<char> {
    let all = GetLogicalDrives();
    (0..26).filter(|at| all >> at & 1 != 0).map(|at| char::from(b'A' + at)).filter(|letter| matches!(GetDriveTypeW(wide(&format!("{letter}:\\")).as_ptr()), 2 | 3)).filter(|letter| !is_removable(*letter) || label(*letter).is_some()).collect()
}
pub unsafe fn is_removable(letter: char) -> bool {
    GetDriveTypeW(wide(&format!("{letter}:\\")).as_ptr()) == 2
}
/// Wie ein Datenträger heißt. `None`: Es steckt keiner darin.
pub unsafe fn label(letter: char) -> Option<String> {
    let mut name = [0u16; 261];
    if GetVolumeInformationW(wide(&format!("{letter}:\\")).as_ptr(), name.as_mut_ptr(), 260, 0, 0, 0, 0, 0) == 0 {
        return None;
    }
    let name = String::from_utf16_lossy(slice(name.as_ptr()));
    Some(if name.trim().is_empty() { format!("Laufwerk {letter}") } else { name })
}
/// Welche dieser Programme laufen gerade?
pub unsafe fn running(programs: &[String]) -> Vec<bool> {
    let mut found = alloc::vec![false; programs.len()];
    let list = CreateToolhelp32Snapshot(2, 0);
    if list == u64::MAX {
        return found;
    }
    let mut entry = Running { size: size_of::<Running>() as u32, uses: 0, id: 0, heap: 0, rest: [0; 5], name: [0; 260] };
    let mut more = Process32FirstW(list, &mut entry);
    while more != 0 {
        let name = String::from_utf16_lossy(slice(entry.name.as_ptr()));
        for (program, found) in programs.iter().zip(&mut found).filter(|one| ablauf::place::is_same(ablauf::place::split(one.0).1, &name)) {
            // Zwei Programme können gleich heißen. Wo eines liegt, verrät nicht jedes.
            *found |= path_of(entry.id).is_none_or(|path| ablauf::place::is_same(&path, program));
        }
        more = Process32NextW(list, &mut entry);
    }
    CloseHandle(list);
    found
}
unsafe fn path_of(id: u32) -> Option<String> {
    // PROCESS_QUERY_LIMITED_INFORMATION
    let process = OpenProcess(0x1000, 0, id);
    if process == 0 {
        return None;
    }
    let (mut name, mut size) = ([0u16; 1024], 1024);
    let good = QueryFullProcessImageNameW(process, 0, name.as_mut_ptr(), &mut size) != 0;
    CloseHandle(process);
    good.then(|| String::from_utf16_lossy(&name[..size as usize]))
}
pub unsafe fn own_path() -> String {
    let mut own = [0u16; 1024];
    GetModuleFileNameW(0, own.as_mut_ptr(), 1023);
    String::from_utf16_lossy(slice(own.as_ptr()))
}
pub unsafe fn ask_folder(window: u64) -> Option<String> {
    let title = wide("Welcher Ordner?");
    // BIF_RETURNONLYFSDIRS, BIF_NEWDIALOGSTYLE
    let list = SHBrowseForFolderW(&[window, 0, 0, title.as_ptr() as u64, 0x41, 0, 0, 0]);
    if list.is_null() {
        return None;
    }
    let mut path = [0u16; 264];
    let good = SHGetPathFromIDListW(list, path.as_mut_ptr()) != 0;
    CoTaskMemFree(list);
    good.then(|| String::from_utf16_lossy(slice(path.as_ptr()))).filter(|path| !path.is_empty())
}
pub unsafe fn downloads() -> String {
    // FOLDERID_Downloads
    const DOWNLOADS: [u32; 4] = [0x374d_e290, 0x4565_123f, 0xc439_6491, 0x7b46_5e92];
    let mut path = core::ptr::null_mut();
    if SHGetKnownFolderPath(&DOWNLOADS, 0, 0, &mut path) != 0 || path.is_null() {
        return format!(r"{}\Downloads", rahmen::variable("USERPROFILE"));
    }
    let text = String::from_utf16_lossy(slice(path));
    CoTaskMemFree(path.cast());
    text
}
/// Hält einen Namen besetzt, solange es das hier gibt. So läuft eine Automation nie zweimal zugleich, auch nicht aus zwei Programmen.
pub struct Turn(u64);
impl Turn {
    fn name(name: &str) -> Vec<u16> {
        wide(&format!("Local\\NyuAutomation {}", name.to_lowercase()))
    }
    /// Wartet, bis der Name frei ist.
    pub unsafe fn take(name: &str) -> Turn {
        let mutex = CreateMutexW(0, 0, Self::name(name).as_ptr());
        WaitForSingleObject(mutex, u32::MAX);
        Turn(mutex)
    }
    /// `None`: Den Namen hat schon jemand.
    pub unsafe fn try_take(name: &str) -> Option<Turn> {
        let mutex = CreateMutexW(0, 0, Self::name(name).as_ptr());
        // WAIT_ABANDONED: Der Letzte ist mittendrin beendet worden.
        if matches!(WaitForSingleObject(mutex, 0), 0 | 0x80) {
            return Some(Turn(mutex));
        }
        CloseHandle(mutex);
        None
    }
    pub unsafe fn is_taken(name: &str) -> bool {
        let mutex = OpenMutexW(0x10_0000, 0, Self::name(name).as_ptr());
        if mutex == 0 {
            return false;
        }
        let taken = !matches!(WaitForSingleObject(mutex, 0), 0 | 0x80);
        if !taken {
            ReleaseMutex(mutex);
        }
        CloseHandle(mutex);
        taken
    }
}
impl Drop for Turn {
    fn drop(&mut self) {
        unsafe {
            ReleaseMutex(self.0);
            CloseHandle(self.0);
        }
    }
}
pub unsafe fn open(window: u64, what: &str, arguments: &str) -> bool {
    let (folder, arguments) = (wide(ablauf::place::split(what).0), wide(arguments));
    let given = arguments.len() > 1;
    ShellExecuteW(window, null(), wide(what).as_ptr(), if given { arguments.as_ptr() } else { null() }, if folder.len() > 1 { folder.as_ptr() } else { null() }, 1) > 32
}
