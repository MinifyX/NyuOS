// SPDX-License-Identifier: GPL-2.0-or-later
//! Der echte Rechner hinter einer Installation: Dateien, Registry, Dienste und Programme über die Funktionen von Windows
use crate::{files::{self, wide}, host, package, window::Progress};
use alloc::{format, string::{String, ToString}, sync::Arc, vec, vec::Vec};
use client::{kernel32::*, last_error, sign, Found, Started, Startup, NO_HANDLE};
use core::{cell::{Cell, RefCell}, ptr::{null, null_mut}};
use msikern::{calls::{Answer, Ask}, install::{is_name, order::Level, world::{Done, Key, Look, News, Service, Value, World}, ACTION_START, ERROR, INFO, PROGRESS, WARNING}, Record};
use nt::Word;
use verbund::Source;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetFileAttributesExW(name: *const u16, class: u32, data: *mut u32) -> i32;
    fn SetFileAttributesW(name: *const u16, attributes: u32) -> i32;
    fn SetFileTime(file: u64, created: *const nt::Full, read: *const nt::Full, written: *const nt::Full) -> i32;
    fn GetDiskFreeSpaceExW(folder: *const u16, usable: *mut nt::Full, all: *mut nt::Full, free: *mut nt::Full) -> i32;
    fn GetSystemTimeAsFileTime(time: *mut nt::Full);
    fn GetLocalTime(parts: *mut [u16; 8]);
    fn GetExitCodeProcess(process: u64, code: *mut u32) -> i32;
    fn WaitForSingleObject(handle: u64, milliseconds: u32) -> u32;
    fn GetTempPathW(size: u32, buffer: *mut u16) -> u32;
    fn GetComputerNameW(buffer: *mut u16, size: *mut u32) -> i32;
    fn GlobalMemoryStatusEx(status: *mut [nt::Full; 8]) -> i32;
    fn GetUserDefaultLangID() -> u16;
    fn GetSystemDefaultLangID() -> u16;
    fn LocalFree(block: *mut u8) -> *mut u8;
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn RegOpenKeyExW(parent: u64, name: *const u16, options: u32, access: u32, key: *mut u64) -> u32;
    fn RegCreateKeyExW(parent: u64, name: *const u16, reserved: u32, class: u64, options: u32, access: u32, security: u64, key: *mut u64, new: *mut u32) -> u32;
    fn RegCloseKey(key: u64) -> u32;
    fn RegEnumKeyExW(key: u64, index: u32, name: *mut u16, size: *mut u32, reserved: u64, class: u64, class_size: u64, time: u64) -> u32;
    fn RegEnumValueW(key: u64, index: u32, name: *mut u16, size: *mut u32, reserved: u64, kind: *mut u32, data: *mut u8, data_size: *mut u32) -> u32;
    fn RegQueryValueExW(key: u64, name: *const u16, reserved: u64, kind: *mut u32, data: *mut u8, size: *mut u32) -> u32;
    fn RegSetValueExW(key: u64, name: *const u16, reserved: u32, kind: u32, data: *const u8, size: u32) -> u32;
    fn RegDeleteValueW(key: u64, name: *const u16) -> u32;
    fn RegDeleteKeyExW(key: u64, name: *const u16, access: u32, reserved: u32) -> u32;
    fn RegGetKeySecurity(key: u64, parts: u32, descriptor: *mut u8, size: *mut u32) -> u32;
    fn RegSetKeySecurity(key: u64, parts: u32, descriptor: *const u8) -> u32;
    fn GetFileSecurityW(name: *const u16, parts: u32, descriptor: *mut u8, length: u32, needed: *mut u32) -> i32;
    fn SetFileSecurityW(name: *const u16, parts: u32, descriptor: *const u8) -> i32;
    fn ConvertStringSecurityDescriptorToSecurityDescriptorW(text: *const u16, revision: u32, descriptor: *mut *mut u8, size: *mut u32) -> i32;
    fn ConvertSecurityDescriptorToStringSecurityDescriptorW(descriptor: *const u8, revision: u32, parts: u32, text: *mut *mut u16, size: *mut u32) -> i32;
    fn OpenProcessToken(process: u64, access: u32, token: *mut u64) -> i32;
    fn GetTokenInformation(token: u64, class: u32, buffer: *mut u8, length: u32, needed: *mut u32) -> i32;
    fn CheckTokenMembership(token: u64, sid: *const u8, member: *mut i32) -> i32;
    fn ConvertSidToStringSidW(sid: *const u8, text: *mut *mut u16) -> i32;
    fn GetUserNameW(buffer: *mut u16, size: *mut u32) -> i32;
    fn OpenSCManagerW(machine: *const u16, database: *const u16, access: u32) -> u64;
    fn OpenServiceW(manager: u64, name: *const u16, access: u32) -> u64;
    fn CloseServiceHandle(service: u64) -> i32;
    fn CreateServiceW(manager: u64, name: *const u16, display: *const u16, access: u32, kind: u32, start: u32, error: u32, path: *const u16, group: *const u16, tag: *mut u32, needs: *const u16,
        account: *const u16, password: *const u16) -> u64;
    fn ChangeServiceConfigW(service: u64, kind: u32, start: u32, error: u32, path: *const u16, group: *const u16, tag: *mut u32, needs: *const u16, account: *const u16, password: *const u16,
        display: *const u16) -> i32;
    fn ChangeServiceConfig2W(service: u64, level: u32, info: *const Word) -> i32;
    fn QueryServiceConfigW(service: u64, buffer: *mut u8, room: u32, needed: *mut u32) -> i32;
    fn QueryServiceConfig2W(service: u64, level: u32, buffer: *mut u8, room: u32, needed: *mut u32) -> i32;
    fn QueryServiceStatusEx(service: u64, level: u32, buffer: *mut [u32; 9], room: u32, needed: *mut u32) -> i32;
    fn StartServiceW(service: u64, count: u32, words: *const *const u16) -> i32;
    fn ControlService(service: u64, code: u32, target: *mut [u32; 7]) -> i32;
    fn DeleteService(service: u64) -> i32;
}
#[bridge::import]
#[link(name = "shell32", kind = "raw-dylib")]
extern "system" {
    fn SHGetFolderPathW(owner: u64, number: i32, token: u64, flags: u32, path: *mut u16) -> i32;
    fn SHChangeNotify(event: i32, flags: u32, one: u64, other: u64);
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn SendMessageTimeoutW(window: u64, message: u32, word: u64, long: i64, flags: u32, time: u32, result: *mut u64) -> i64;
    fn GetSystemMetrics(index: i32) -> i32;
    pub fn MessageBoxW(owner: u64, text: *const u16, title: *const u16, kind: u32) -> i32;
}

const READ_KEY: u32 = 0x2_0019;
const CHANGE_KEY: u32 = 0x2_001f | 0x1_0000;
const DACL: u32 = 4;
/// Nur Administratoren und das System schreiben, alle lesen.
const LOCKED: &str = "D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1200a9;;;BU)";

pub fn read_text(buffer: &[u16]) -> String {
    String::from_utf16_lossy(buffer.split(|&unit| unit == 0).next().unwrap_or(&[]))
}
/// Holt sich Bytes, deren Zahl erst der Aufruf selbst nennt.
fn grown(mut ask: impl FnMut(*mut u8, u32, &mut u32) -> bool) -> Option<Vec<u8>> {
    let mut data = vec![0u8; 512];
    for _ in 0..8 {
        let mut needed = data.len() as u32;
        if ask(data.as_mut_ptr(), data.len() as u32, &mut needed) {
            return Some(data);
        }
        if needed as usize <= data.len() {
            return None;
        }
        data.resize(needed as usize, 0);
    }
    None
}
fn good(worked: i32) -> Done {
    if worked != 0 { Ok(()) } else { Err(last_error()) }
}
fn view(wide: bool) -> u32 {
    if wide { 0x100 } else { 0x200 }
}
struct Opened(u64);
impl Drop for Opened {
    fn drop(&mut self) {
        unsafe { RegCloseKey(self.0) };
    }
}
fn open(key: &Key, access: u32) -> Done<Opened> {
    let root = sign((0x8000_0000 + key.hive as u32) as Word);
    let mut opened = 0;
    match unsafe { RegOpenKeyExW(root, wide(&key.path).as_ptr(), 0, access | view(key.wide), &mut opened) } {
        0 => Ok(Opened(opened)),
        error => Err(error),
    }
}
fn checked(error: u32) -> Done {
    if error == 0 { Ok(()) } else { Err(error) }
}
/// Verbindung zur Dienstverwaltung oder zu einem Dienst
struct Link(u64);
impl Drop for Link {
    fn drop(&mut self) {
        unsafe { CloseServiceHandle(self.0) };
    }
}
fn link(handle: u64) -> Done<Link> {
    if handle == 0 { Err(last_error()) } else { Ok(Link(handle)) }
}
fn manager() -> Done<Link> {
    unsafe { link(OpenSCManagerW(null(), null(), 0xf_003f)).or_else(|_| link(OpenSCManagerW(null(), null(), 5))) }
}
fn service(name: &str, access: u32) -> Done<Link> {
    let manager = manager()?;
    unsafe { link(OpenServiceW(manager.0, wide(name).as_ptr(), access)) }
}
fn state(service: &Link) -> Option<u32> {
    let mut status = [0; 9];
    (unsafe { QueryServiceStatusEx(service.0, 0, &mut status, 36, &mut 0) } != 0).then_some(status[1])
}
/// Wartet, bis der Dienst so weit ist. Länger als eine halbe Minute braucht keiner.
fn settle(service: &Link, wanted: u32, passing: u32) -> Done {
    for _ in 0..600 {
        match state(service) {
            Some(now) if now == wanted => return Ok(()),
            Some(now) if now == passing => unsafe { Sleep(50) },
            _ => return Err(1053), // ERROR_SERVICE_REQUEST_TIMEOUT
        }
    }
    Err(1053)
}
/// Namen, jeder mit einer Null, am Ende noch eine
fn list(names: &[String]) -> Vec<u16> {
    names.iter().flat_map(|name| wide(name)).chain([0, 0]).collect()
}
/// QUERY_SERVICE_CONFIGW
#[repr(C)]
#[derive(Clone, Copy)]
struct Config {
    numbers: [u32; 3],
    command: Word,
    group: Word,
    tag: u32,
    needs: Word,
    account: Word,
    display: Word,
}
/// Texte hinter einem Zeiger in `data`
fn inside(data: &[u8], address: Word) -> String {
    let at = (address as usize).wrapping_sub(data.as_ptr() as usize);
    let units: Vec<u16> = data.get(at..).unwrap_or(&[]).as_chunks().0.iter().map(|&two| u16::from_le_bytes(two)).take_while(|&unit| unit != 0).collect();
    String::from_utf16_lossy(&units)
}

pub struct Machine {
    log: Option<files::File>,
    written: Cell<u64>,
    level: Level,
    asks: bool,
    /// Ist ein Fehler schon gezeigt worden? Einer reicht.
    pub told: Cell<bool>,
    pub title: String,
    pub progress: RefCell<Option<Progress>>,
}
impl Machine {
    pub fn new(level: Level, asks: bool) -> Machine {
        Machine { log: None, written: Cell::new(0), level, asks, told: Cell::new(false), title: "Installation".into(), progress: RefCell::new(None) }
    }
    /// Protokoll in UTF-16, wie es auch `msiexec` schreibt
    pub fn write_log(&mut self, path: &str, adds: bool) -> Done {
        // Mit Administratorrechten überschriebe es sonst auch eine Datei von NyuOS.
        let path = files::full(path);
        let windows = r"c:\windows\";
        if path.to_lowercase().starts_with(windows) || !msikern::install::is_safe(&path) {
            return Err(5);
        }
        const ALWAYS: u32 = 4;
        let file = files::File::open(&path, files::READ | files::WRITE, if adds { ALWAYS } else { files::CREATE })?;
        let end = file.size().unwrap_or(0);
        if end == 0 {
            let _ = file.write(0, &[0xff, 0xfe]);
        }
        self.written.set(end.max(2));
        self.log = Some(file);
        Ok(())
    }
    pub fn show(&self, text: &str, kind: u32) -> i32 {
        let owner = self.progress.borrow().as_ref().map_or(0, Progress::window);
        unsafe { MessageBoxW(owner, wide(text).as_ptr(), wide(&self.title).as_ptr(), kind) }
    }
}
pub fn is_admin() -> bool {
    const ADMINS: [u8; 16] = [1, 2, 0, 0, 0, 0, 0, 5, 32, 0, 0, 0, 0x20, 2, 0, 0];
    let mut member = 0;
    unsafe { CheckTokenMembership(0, ADMINS.as_ptr(), &mut member) != 0 && member != 0 }
}
pub fn user() -> String {
    unsafe {
        let mut token = 0;
        if OpenProcessToken(u64::MAX, 8, &mut token) == 0 {
            return String::new();
        }
        let data = grown(|buffer, room, needed| GetTokenInformation(token, 1, buffer, room, needed) != 0);
        CloseHandle(token);
        let mut text = null_mut();
        let Some(data) = data else { return String::new() };
        if ConvertSidToStringSidW(data.as_ptr().cast::<Word>().read_unaligned() as usize as *const u8, &mut text) == 0 {
            return String::new();
        }
        let sid = String::from_utf16_lossy(base::text::slice(text));
        LocalFree(text.cast());
        sid
    }
}
/// Wartet auf ein Programm und liefert sein Ende.
pub fn wait(process: u64) -> u32 {
    let mut code = 0;
    unsafe {
        WaitForSingleObject(process, u32::MAX);
        GetExitCodeProcess(process, &mut code);
        CloseHandle(process);
    }
    code
}
/// Startet ein Programm. `inherit`: Es bekommt die Handles, die sich vererben.
pub fn start(line: &str, folder: &str, inherit: bool) -> Done<u64> {
    let (mut line, folder, mut started) = (wide(line), wide(folder), Started::default());
    let folder = if folder.len() > 1 { folder.as_ptr() } else { null() };
    unsafe {
        if CreateProcessW(null(), line.as_mut_ptr(), 0, 0, inherit.into(), 0, 0, folder, &Startup::EMPTY, &mut started) == 0 {
            return Err(last_error());
        }
        CloseHandle(started.thread.into());
    }
    Ok(started.process.into())
}

impl World for Machine {
    fn look(&self, path: &str) -> Option<Look> {
        // Merkmale, drei Zeiten, Größe
        let mut data = [0u32; 9];
        if unsafe { GetFileAttributesExW(wide(path).as_ptr(), 0, data.as_mut_ptr()) } == 0 {
            return None;
        }
        let long = |low: usize, high: usize| u64::from(data[high]) << 32 | u64::from(data[low]);
        Some(Look { size: long(8, 7), is_folder: data[0] & 0x10 != 0, attributes: data[0], created: long(1, 2), changed: long(5, 6) })
    }
    fn version(&self, path: &str) -> Option<([u16; 4], Vec<u32>)> {
        package::version(path).map(|(number, languages)| (number, languages.split(',').filter_map(|one| one.parse().ok()).collect()))
    }
    fn list(&self, folder: &str) -> Vec<String> {
        let (mut found, mut all) = (Found::EMPTY, Vec::new());
        unsafe {
            let search = FindFirstFileW(wide(&format!(r"{folder}\*")).as_ptr(), &mut found);
            if search == NO_HANDLE {
                return all;
            }
            loop {
                let name = String::from_utf16_lossy(found.name());
                if name != "." && name != ".." {
                    all.push(name);
                }
                if FindNextFileW(search, &mut found) == 0 {
                    break;
                }
            }
            FindClose(search);
        }
        all
    }
    fn open(&self, path: &str) -> Done<Arc<dyn Source>> {
        // Wer ein Produkt entfernt, hat dabei dessen Paket offen, und auch das verschwindet.
        const READ_AND_DELETE: u32 = 5;
        files::File::shared(path, files::READ, files::OPEN, READ_AND_DELETE).map(|file| Arc::new(file) as Arc<dyn Source>)
    }
    fn create(&self, path: &str) -> Done<Arc<dyn Source>> {
        const NEW: u32 = 1;
        files::source(path, files::READ | files::WRITE, NEW)
    }
    fn set_look(&self, path: &str, attributes: u32, changed: Option<u64>) -> Done {
        let name = wide(path);
        if let Some(time) = changed {
            // Zeiten ändern darf auch, wer sonst nichts hineinschreibt.
            const WRITE_ATTRIBUTES: u32 = 0x100;
            let file = files::File::open(path, WRITE_ATTRIBUTES, files::OPEN)?;
            let time = time as nt::Full;
            good(unsafe { SetFileTime(file.0, null(), null(), &time) })?;
        }
        good(unsafe { SetFileAttributesW(name.as_ptr(), attributes) })
    }
    fn make_folder(&self, path: &str) -> Done {
        good(unsafe { CreateDirectoryW(wide(path).as_ptr(), 0) })
    }
    fn remove_folder(&self, path: &str) -> Done {
        good(unsafe { RemoveDirectoryW(wide(path).as_ptr()) })
    }
    fn rename(&self, from: &str, to: &str) -> Done {
        good(unsafe { MoveFileExW(wide(from).as_ptr(), wide(to).as_ptr(), 0) })
    }
    fn delete(&self, path: &str) -> Done {
        const READ_ONLY: u32 = 1;
        let name = wide(path);
        unsafe {
            let attributes = GetFileAttributesW(name.as_ptr());
            if attributes != u32::MAX && attributes & READ_ONLY != 0 {
                SetFileAttributesW(name.as_ptr(), attributes & !READ_ONLY);
            }
            good(DeleteFileW(name.as_ptr()))
        }
    }
    fn free(&self, drive: &str) -> u64 {
        let mut usable = 0;
        unsafe { if GetDiskFreeSpaceExW(wide(drive).as_ptr(), &mut usable, null_mut(), null_mut()) != 0 { usable as u64 } else { 0 } }
    }
    fn secure(&self, target: Result<&str, &Key>, rights: &str) -> Done<String> {
        const CHANGE: u32 = 0x4_0000 | 0x2_0000;
        unsafe {
            let (mut new, mut size) = (null_mut(), 0);
            good(ConvertStringSecurityDescriptorToSecurityDescriptorW(wide(rights).as_ptr(), 1, &mut new, &mut size))?;
            let opened = target.err().map(|key| open(key, CHANGE)).transpose();
            let done = opened.and_then(|key| {
                let name = wide(target.unwrap_or(""));
                let old = match &key {
                    Some(key) => grown(|buffer, room, needed| {
                        *needed = room;
                        RegGetKeySecurity(key.0, DACL, buffer, needed) == 0
                    }),
                    None => grown(|buffer, room, needed| GetFileSecurityW(name.as_ptr(), DACL, buffer, room, needed) != 0),
                }.ok_or_else(last_error)?;
                match &key {
                    Some(key) => checked(RegSetKeySecurity(key.0, DACL, new))?,
                    None => good(SetFileSecurityW(name.as_ptr(), DACL, new))?,
                }
                let mut text = null_mut();
                good(ConvertSecurityDescriptorToStringSecurityDescriptorW(old.as_ptr(), 1, DACL, &mut text, null_mut()))?;
                let old = String::from_utf16_lossy(base::text::slice(text));
                LocalFree(text.cast());
                Ok(old)
            });
            LocalFree(new);
            done
        }
    }

    fn keys(&self, key: &Key) -> Option<Vec<String>> {
        let key = open(key, READ_KEY).ok()?;
        let mut all = Vec::new();
        loop {
            let (mut name, mut size) = ([0u16; 260], 260);
            if unsafe { RegEnumKeyExW(key.0, all.len() as u32, name.as_mut_ptr(), &mut size, 0, 0, 0, 0) } != 0 {
                return Some(all);
            }
            all.push(read_text(&name));
        }
    }
    fn values(&self, key: &Key) -> Vec<(String, Value)> {
        let Ok(opened) = open(key, READ_KEY) else { return Vec::new() };
        let (mut all, mut index, mut name) = (Vec::new(), 0, vec![0u16; 16_384]);
        loop {
            let mut size = name.len() as u32;
            if unsafe { RegEnumValueW(opened.0, index, name.as_mut_ptr(), &mut size, 0, null_mut(), null_mut(), null_mut()) } != 0 {
                return all;
            }
            index += 1;
            let name = String::from_utf16_lossy(&name[..size as usize]);
            all.extend(read(&opened, &name).map(|value| (name, value)));
        }
    }
    fn value(&self, key: &Key, name: &str) -> Option<Value> {
        read(&open(key, READ_KEY).ok()?, name)
    }
    fn make_key(&self, key: &Key) -> Done {
        let root = sign((0x8000_0000 + key.hive as u32) as Word);
        let mut opened = 0;
        checked(unsafe { RegCreateKeyExW(root, wide(&key.path).as_ptr(), 0, 0, 0, READ_KEY | view(key.wide), 0, &mut opened, null_mut()) })?;
        drop(Opened(opened));
        Ok(())
    }
    fn remove_key(&self, key: &Key) -> Done {
        let root = sign((0x8000_0000 + key.hive as u32) as Word);
        checked(unsafe { RegDeleteKeyExW(root, wide(&key.path).as_ptr(), view(key.wide), 0) })
    }
    fn set(&self, key: &Key, name: &str, value: &Value) -> Done {
        let key = open(key, CHANGE_KEY & !0x1_0000)?;
        checked(unsafe { RegSetValueExW(key.0, wide(name).as_ptr(), 0, value.kind, value.data.as_ptr(), value.data.len() as u32) })
    }
    fn unset(&self, key: &Key, name: &str) -> Done {
        let key = open(key, CHANGE_KEY & !0x1_0000)?;
        checked(unsafe { RegDeleteValueW(key.0, wide(name).as_ptr()) })
    }

    fn service(&self, name: &str) -> Option<(Service, bool)> {
        let one = service(name, 1 | 4).ok()?;
        let data = grown(|buffer, room, needed| unsafe { QueryServiceConfigW(one.0, buffer, room, needed) != 0 })?;
        let config = unsafe { data.as_ptr().cast::<Config>().read_unaligned() };
        let about = grown(|buffer, room, needed| unsafe { QueryServiceConfig2W(one.0, 1, buffer, room, needed) != 0 });
        let description = about.map(|data| inside(&data, unsafe { data.as_ptr().cast::<Word>().read_unaligned() })).unwrap_or_default();
        let (mut needs, mut at) = (Vec::new(), config.needs);
        while needs.len() < 100 {
            let name = inside(&data, at);
            if name.is_empty() {
                break;
            }
            at += 2 * (name.encode_utf16().count() as Word + 1);
            needs.push(name);
        }
        let [kind, start, error] = config.numbers;
        let service = Service { name: name.into(), display: inside(&data, config.display), kind, start, error, command: inside(&data, config.command), group: inside(&data, config.group), needs,
            account: inside(&data, config.account), password: String::new(), description };
        const STOPPED: u32 = 1;
        Some((service, state(&one).is_some_and(|now| now != STOPPED)))
    }
    fn add_service(&self, one: &Service) -> Done {
        let manager = manager()?;
        let or_none = |text: &str| (!text.is_empty()).then(|| wide(text));
        let (group, account, password) = (or_none(&one.group), or_none(&one.account), or_none(&one.password));
        let at = |text: &Option<Vec<u16>>| text.as_ref().map_or(null(), |text| text.as_ptr());
        let new = unsafe {
            link(CreateServiceW(manager.0, wide(&one.name).as_ptr(), wide(&one.display).as_ptr(), 0xf_01ff, one.kind, one.start, one.error, wide(&one.command).as_ptr(), at(&group), null_mut(), list(&one.needs).as_ptr(),
                at(&account), at(&password)))?
        };
        describe(&new, &one.description)
    }
    fn change_service(&self, one: &Service) -> Done {
        let old = service(&one.name, 2)?;
        let account = (!one.account.is_empty()).then(|| wide(&one.account));
        unsafe {
            good(ChangeServiceConfigW(old.0, one.kind, one.start, one.error, wide(&one.command).as_ptr(), wide(&one.group).as_ptr(), null_mut(), list(&one.needs).as_ptr(),
                account.as_ref().map_or(null(), |text| text.as_ptr()), null(), wide(&one.display).as_ptr()))?;
        }
        describe(&old, &one.description)
    }
    fn remove_service(&self, name: &str) -> Done {
        let one = service(name, 0x1_0000)?;
        good(unsafe { DeleteService(one.0) })
    }
    fn start_service(&self, name: &str, arguments: &[String], wait: bool) -> Done {
        const ALREADY: u32 = 1056;
        let one = service(name, 0x10 | 4)?;
        let words: Vec<Vec<u16>> = arguments.iter().map(|word| wide(word)).collect();
        let places: Vec<*const u16> = words.iter().map(|word| word.as_ptr()).collect();
        match good(unsafe { StartServiceW(one.0, places.len() as u32, places.as_ptr()) }) {
            Err(error) if error != ALREADY => Err(error),
            _ if wait => settle(&one, 4, 2),
            _ => Ok(()),
        }
    }
    fn stop_service(&self, name: &str, wait: bool) -> Done {
        const NOT_ACTIVE: u32 = 1062;
        let one = service(name, 0x20 | 4)?;
        match good(unsafe { ControlService(one.0, 1, &mut [0; 7]) }) {
            Err(NOT_ACTIVE) => Ok(()),
            Err(error) => Err(error),
            _ if wait => settle(&one, 1, 3),
            _ => Ok(()),
        }
    }

    fn run(&self, line: &str, folder: &str, waits: bool) -> Done<u32> {
        let process = start(line, folder, false)?;
        if waits {
            return Ok(wait(process));
        }
        unsafe { CloseHandle(process) };
        Ok(0)
    }
    fn call(&self, path: &str, function: &str, serve: &mut dyn FnMut(Ask) -> Answer) -> Done<u32> {
        host::call(path, function, serve)
    }

    fn facts(&self) -> Vec<(String, String)> {
        let folder = |number: i32| {
            let mut path = [0u16; 260];
            let found = unsafe { SHGetFolderPathW(0, number, 0, 0, path.as_mut_ptr()) } == 0;
            found.then(|| read_text(&path) + "\\")
        };
        let mut all: Vec<(String, String)> = Vec::new();
        for (name, own, common) in [("WindowsFolder", 0x24, 0), ("SystemFolder", 0x25, 0), ("ProgramFilesFolder", 0x2a, 0), ("ProgramFiles64Folder", 0x26, 0), ("CommonFilesFolder", 0x2c, 0), ("CommonFiles64Folder", 0x2b, 0),
            ("AppDataFolder", 0x1a, 0), ("LocalAppDataFolder", 0x1c, 0), ("CommonAppDataFolder", 0x23, 0), ("PersonalFolder", 5, 0), ("MyPicturesFolder", 0x27, 0), ("FontsFolder", 0x14, 0), ("SendToFolder", 9, 0),
            ("TemplateFolder", 0x15, 0), ("DesktopFolder", 0x10, 0x19), ("StartMenuFolder", 0x0b, 0x16), ("ProgramMenuFolder", 2, 0x17), ("StartupFolder", 7, 0x18)] {
            all.extend(folder(own).map(|path| (name.into(), path)));
            if common != 0 {
                all.extend(folder(common).map(|path| (format!("*{name}"), path)));
            }
        }
        let mut put = |name: &str, value: String| all.push((name.into(), value));
        // Ein Prozess mit 32 Bit sähe unter `System32` seinen eigenen Ordner, der Name bleibt trotzdem.
        put("System32Folder", r"C:\Windows\SysWOW64\".into());
        let windows = folder(0x24).unwrap_or_else(|| r"C:\Windows\".into());
        put("WindowsVolume", windows.get(..3).unwrap_or(r"C:\").into());
        let mut buffer = [0u16; 260];
        unsafe {
            if GetTempPathW(260, buffer.as_mut_ptr()) != 0 {
                put("TempFolder", read_text(&buffer));
            }
            let mut size = 260;
            if GetUserNameW(buffer.as_mut_ptr(), &mut size) != 0 {
                put("LogonUser", read_text(&buffer));
                put("USERNAME", read_text(&buffer));
            }
            size = 260;
            if GetComputerNameW(buffer.as_mut_ptr(), &mut size) != 0 {
                put("ComputerName", read_text(&buffer));
            }
            let mut memory = [0; 8];
            memory.as_mut_ptr().cast::<u32>().write(64);
            if GlobalMemoryStatusEx(&mut memory) != 0 {
                put("PhysicalMemory", (memory[1] as u64 >> 20).to_string());
                put("VirtualMemory", (memory[3] as u64 >> 20).to_string());
            }
            let mut time = [0u16; 8];
            GetLocalTime(&mut time);
            put("Date", format!("{:02}.{:02}.{}", time[3], time[1], time[0]));
            put("Time", format!("{:02}:{:02}:{:02}", time[4], time[5], time[6]));
            put("ScreenX", GetSystemMetrics(0).to_string());
            put("ScreenY", GetSystemMetrics(1).to_string());
            put("UserLanguageID", GetUserDefaultLangID().to_string());
            put("SystemLanguageID", GetSystemDefaultLangID().to_string());
        }
        // Auch neuere Fassungen von Windows melden sich hier als 6.3.
        for (name, value) in [("VersionNT", "603"), ("VersionNT64", "603"), ("WindowsBuild", "9600"), ("ServicePackLevel", "0"), ("ServicePackLevelMinor", "0"), ("MsiNTProductType", "1"), ("VersionMsi", "5.00"),
            ("Intel", "6"), ("Intel64", ""), ("Msix64", "6"), ("MsiAMD64", "6"), ("ShellAdvtSupport", "1"), ("OLEAdvtSupport", "1"), ("RedirectedDllSupport", "2"), ("TTCSupport", "1"), ("ColorBits", "32"),
            ("BorderTop", "1"), ("BorderSide", "1"), ("CaptionHeight", "19"), ("TextHeight", "16"), ("INSTALLLEVEL", "1"), ("ROOTDRIVE", r"C:\")] {
            put(name, value.into());
        }
        put("UserSID", self.user());
        all.retain(|fact| !fact.1.is_empty());
        all
    }
    fn environment(&self, name: &str) -> String {
        let mut buffer = vec![0u16; 32_768];
        let length = unsafe { GetEnvironmentVariableW(wide(name).as_ptr(), buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
        buffer.get(..length).map(String::from_utf16_lossy).unwrap_or_default()
    }
    fn news(&self, what: News) {
        const EVERYONE: u64 = 0xffff;
        const SETTING: u32 = 0x1a;
        const FONTS: u32 = 0x1d;
        // Wer hängt, hält niemanden auf.
        const SKIP_HUNG: u32 = 2;
        unsafe {
            match what {
                News::Environment => {
                    let name = wide("Environment");
                    SendMessageTimeoutW(EVERYONE, SETTING, 0, name.as_ptr() as i64, SKIP_HUNG, 1000, &mut 0);
                }
                News::Fonts => {
                    SendMessageTimeoutW(EVERYONE, FONTS, 0, 0, SKIP_HUNG, 1000, &mut 0);
                }
                News::Endings => SHChangeNotify(0x0800_0000, 0, 0, 0),
            }
        }
    }
    fn work_folder(&self) -> Option<String> {
        if !is_admin() {
            return None;
        }
        let path = r"C:\Windows\Installer";
        if self.look(path).is_none() {
            self.make_folder(path).ok()?;
            self.secure(Ok(path), LOCKED).ok()?;
        }
        Some(format!(r"{path}\"))
    }
    fn user(&self) -> String {
        user()
    }
    fn is_admin(&self) -> bool {
        is_admin()
    }
    fn now(&self) -> u64 {
        let mut time = 0;
        unsafe { GetSystemTimeAsFileTime(&mut time) };
        time as u64
    }
    fn today(&self) -> String {
        let mut time = [0u16; 8];
        unsafe { GetLocalTime(&mut time) };
        format!("{}{:02}{:02}", time[0], time[1], time[3])
    }
    fn message(&self, kind: u32, record: &Record, text: &str) -> i32 {
        const OK: i32 = 1;
        const CANCEL: i32 = 2;
        let class = kind & 0xff00_0000;
        if let (ACTION_START | PROGRESS, Some(progress)) = (kind & 0xff00_0000, &*self.progress.borrow()) {
            if class == ACTION_START {
                progress.name(&record.text(2));
            } else {
                let number = |at: usize| record.get(at).to_int().unwrap_or(0);
                progress.count(number(1), number(2));
            }
            return if progress.pump() { OK } else { CANCEL };
        }
        if self.level == Level::Silent || !self.asks || !matches!(class, ERROR | WARNING | INFO) || class == INFO && kind & 0xf == 0 {
            return if matches!(class, ERROR | WARNING | INFO) { 0 } else { OK };
        }
        if class == ERROR {
            self.told.set(true);
        }
        // Knöpfe und Zeichen stehen in der Nachricht wie bei einem Meldungsfenster.
        let sign = if kind & 0xf0 == 0 && class == ERROR { 0x10 } else { 0 };
        self.show(text, kind & 0xfff | sign)
    }
    fn log(&self, line: &str) {
        let Some(file) = &self.log else { return };
        let data: Vec<u8> = line.chars().filter(|&c| c != '\0').collect::<String>().encode_utf16().chain([13, 10]).flat_map(u16::to_le_bytes).collect();
        let at = self.written.get();
        if file.write(at, &data).is_ok() {
            self.written.set(at + data.len() as u64);
        }
    }
}
fn read(key: &Opened, name: &str) -> Option<Value> {
    let (name, mut kind) = (wide(name), 0);
    let mut length = 0;
    let data = grown(|buffer, room, needed| {
        *needed = room;
        let done = unsafe { RegQueryValueExW(key.0, name.as_ptr(), 0, &mut kind, buffer, needed) } == 0;
        length = *needed as usize;
        done
    })?;
    Some(Value { kind, data: data[..length].into() })
}
fn describe(service: &Link, text: &str) -> Done {
    if text.is_empty() {
        return Ok(());
    }
    let text = wide(text);
    good(unsafe { ChangeServiceConfig2W(service.0, 1, &(text.as_ptr() as Word)) })
}
/// Ein Name für eine Datei in `C:\Windows\Installer`, die es noch nicht gibt
pub fn fresh(folder: &str) -> String {
    let start = unsafe { GetTickCount64() } as u64;
    (0..).map(|at| format!("{folder}~{:x}.msi", start.wrapping_add(at) & 0xffff_ffff)).find(|path| is_name(path.rsplit('\\').next().unwrap_or("")) && unsafe { GetFileAttributesW(wide(path).as_ptr()) } == u32::MAX).unwrap_or_default()
}
