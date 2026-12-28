// SPDX-License-Identifier: GPL-2.0-or-later
//! Dienste stehen wie bei Windows in der Registry, unter `SYSTEM\CurrentControlSet\Services`.
use crate::{wide, wire::Config, world::{Failure, Service}};
use alloc::{format, string::String, vec, vec::Vec};
use core::ptr::null_mut;

const MACHINE: u64 = 0xffff_ffff_8000_0002;
const PLACE: &str = r"SYSTEM\CurrentControlSet\Services";
const ALL: u32 = 0xf003f;
const READ: u32 = 0x20019;
const TEXT: u32 = 1;
const EXPANDED: u32 = 2;
const BINARY: u32 = 3;
const NUMBER: u32 = 4;
const TEXTS: u32 = 7;

#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn RegOpenKeyExW(parent: u64, name: *const u16, options: u32, access: u32, key: *mut u64) -> u32;
    fn RegCreateKeyExW(parent: u64, name: *const u16, reserved: u32, class: u64, options: u32, access: u32, security: u64, key: *mut u64,
        new: *mut u32) -> u32;
    fn RegCloseKey(key: u64) -> u32;
    fn RegEnumKeyExW(key: u64, index: u32, name: *mut u16, size: *mut u32, reserved: u64, class: u64, class_size: u64, time: u64) -> u32;
    fn RegQueryValueExW(key: u64, name: *const u16, reserved: u64, kind: *mut u32, data: *mut u8, size: *mut u32) -> u32;
    fn RegSetValueExW(key: u64, name: *const u16, reserved: u32, kind: u32, data: *const u8, size: u32) -> u32;
    fn RegDeleteValueW(key: u64, name: *const u16) -> u32;
    fn RegDeleteTreeW(key: u64, name: *const u16) -> u32;
}

struct Key(u64);
impl Drop for Key {
    fn drop(&mut self) {
        unsafe { RegCloseKey(self.0) };
    }
}
impl Key {
    fn open(name: &[u16], access: u32) -> Result<Self, u32> {
        let path: Vec<u16> = PLACE.encode_utf16().chain([92]).chain(name.iter().copied()).chain([0]).collect();
        let mut key = 0;
        match unsafe { RegOpenKeyExW(MACHINE, path.as_ptr(), 0, access, &mut key) } {
            0 => Ok(Key(key)),
            error => Err(error),
        }
    }
    fn raw(&self, name: &str) -> Option<(u32, Vec<u8>)> {
        let name = wide(name);
        let (mut kind, mut size) = (0, 0);
        unsafe {
            if RegQueryValueExW(self.0, name.as_ptr(), 0, &mut kind, null_mut(), &mut size) != 0 {
                return None;
            }
            let mut data = vec![0; size as usize + 2];
            if RegQueryValueExW(self.0, name.as_ptr(), 0, &mut kind, data.as_mut_ptr(), &mut size) != 0 {
                return None;
            }
            data.truncate(size as usize);
            Some((kind, data))
        }
    }
    fn number(&self, name: &str) -> Option<u32> {
        let (kind, data) = self.raw(name)?;
        data.first_chunk().filter(|_| kind == NUMBER).map(|&data| u32::from_le_bytes(data))
    }
    fn units(&self, name: &str) -> Option<Vec<u16>> {
        let (kind, data) = self.raw(name)?;
        [TEXT, EXPANDED, TEXTS].contains(&kind).then(|| data.as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)).collect())
    }
    fn text(&self, name: &str) -> Option<Vec<u16>> {
        self.units(name).map(|text| text.split(|&c| c == 0).next().unwrap_or(&[]).to_vec())
    }
    /// Jeder Text mit einer 0 dahinter, ohne die letzte
    fn texts(&self, name: &str) -> Option<Vec<u16>> {
        self.units(name).map(|text| text.split(|&c| c == 0).take_while(|part| !part.is_empty()).flat_map(|part| [part, &[0]].concat()).collect())
    }
    fn set(&self, name: &str, kind: u32, data: &[u8]) -> Result<(), u32> {
        match unsafe { RegSetValueExW(self.0, wide(name).as_ptr(), 0, kind, data.as_ptr(), data.len() as u32) } {
            0 => Ok(()),
            error => Err(error),
        }
    }
    fn set_number(&self, name: &str, value: u32) -> Result<(), u32> {
        self.set(name, NUMBER, &value.to_le_bytes())
    }
    /// Leeres kommt ganz weg.
    fn set_text(&self, name: &str, kind: u32, text: Option<&[u16]>) -> Result<(), u32> {
        let Some(text) = text.filter(|text| !text.is_empty()) else {
            unsafe { RegDeleteValueW(self.0, wide(name).as_ptr()) };
            return Ok(());
        };
        let bytes: Vec<u8> = text.iter().chain(&[0]).flat_map(|c| c.to_le_bytes()).collect();
        self.set(name, kind, &bytes)
    }
}

fn load(name: Vec<u16>) -> Option<Service> {
    let key = Key::open(&name, READ).ok()?;
    if key.number("DeleteFlag") == Some(1) {
        drop(key);
        remove(&name);
        return None;
    }
    let kind = key.number("Type").filter(|kind| kind & 0x30 != 0)?;
    let config = Config { kind, start: key.number("Start")?, error: key.number("ErrorControl").unwrap_or(1), path: Some(key.text("ImagePath")?),
        group: key.text("Group"), needs: Some([key.texts("DependOnService").unwrap_or_default(),
            key.texts("DependOnGroup").unwrap_or_default().split_inclusive(|&c| c == 0).flat_map(|name| [&[43], name].concat()).collect()].concat()),
        account: key.text("ObjectName"), display: Some(key.text("DisplayName").unwrap_or_else(|| name.clone())) };
    let mut service = Service::new(name, config);
    service.about = key.text("Description");
    service.delayed = key.number("DelayedAutostart").unwrap_or(0);
    service.flag = key.number("FailureActionsOnNonCrashFailures").unwrap_or(0);
    service.sid = key.number("ServiceSidType").unwrap_or(0);
    service.privileges = key.texts("RequiredPrivileges");
    service.patience = key.number("PreshutdownTimeout").unwrap_or(service.patience);
    let mut failure = Failure { message: key.text("RebootMessage"), command: key.text("FailureCommand"), ..Failure::default() };
    // SERVICE_FAILURE_ACTIONS mit 32-Bit-Zeigern: Frist, zwei Zeiger, Anzahl, wo die Schritte stehen
    if let Some((_, data)) = key.raw("FailureActions") {
        let numbers: Vec<u32> = data.as_chunks::<4>().0.iter().map(|&number| u32::from_le_bytes(number)).collect();
        if let [reset, _, _, count, at, ..] = numbers[..] {
            failure.reset = reset;
            failure.steps = numbers.get(at as usize / 4..).unwrap_or(&[]).as_chunks::<2>().0.iter().copied().take(count.min(64) as usize).collect();
        }
    }
    service.failure = failure;
    Some(service)
}
pub fn load_all() -> Vec<Service> {
    let mut names = Vec::new();
    if let Ok(key) = Key::open(&[], READ) {
        for index in 0.. {
            let (mut name, mut size) = ([0; 260], 260);
            if unsafe { RegEnumKeyExW(key.0, index, name.as_mut_ptr(), &mut size, 0, 0, 0, 0) } != 0 {
                break;
            }
            names.push(name[..size as usize].to_vec());
        }
    }
    names.into_iter().filter_map(load).collect()
}
pub fn save(service: &Service, new: bool) -> Result<(), u32> {
    if new {
        let path = wide(&format!("{PLACE}\\{}", String::from_utf16_lossy(&service.name)));
        let (mut key, mut fresh) = (0, 0);
        match unsafe { RegCreateKeyExW(MACHINE, path.as_ptr(), 0, 0, 0, ALL, 0, &mut key, &mut fresh) } {
            0 => drop(Key(key)),
            error => return Err(error),
        }
    }
    let key = Key::open(&service.name, ALL)?;
    let config = &service.config;
    let [mut services, mut groups] = [Vec::new(), Vec::new()];
    for name in config.needs.as_deref().unwrap_or(&[]).split_inclusive(|&c| c == 0) {
        match name.strip_prefix(&[43]) {
            Some(group) => groups.extend_from_slice(group),
            None => services.extend_from_slice(name),
        }
    }
    key.set_number("Type", config.kind)?;
    key.set_number("Start", config.start)?;
    key.set_number("ErrorControl", config.error)?;
    key.set_text("ImagePath", EXPANDED, config.path.as_deref())?;
    key.set_text("DisplayName", TEXT, config.display.as_deref())?;
    key.set_text("ObjectName", TEXT, config.account.as_deref())?;
    key.set_text("Group", TEXT, config.group.as_deref())?;
    key.set_text("DependOnService", TEXTS, Some(&services))?;
    key.set_text("DependOnGroup", TEXTS, Some(&groups))?;
    key.set_text("Description", TEXT, service.about.as_deref())?;
    key.set_text("RequiredPrivileges", TEXTS, service.privileges.as_deref())?;
    for (name, value, usual) in [("DelayedAutostart", service.delayed, 0), ("FailureActionsOnNonCrashFailures", service.flag, 0),
        ("ServiceSidType", service.sid, 0), ("PreshutdownTimeout", service.patience, Service::PATIENCE)] {
        if value != usual || key.number(name).is_some() {
            key.set_number(name, value)?;
        }
    }
    let failure = &service.failure;
    key.set_text("RebootMessage", TEXT, failure.message.as_deref())?;
    key.set_text("FailureCommand", TEXT, failure.command.as_deref())?;
    if failure.steps.is_empty() && failure.reset == 0 {
        unsafe { RegDeleteValueW(key.0, wide("FailureActions").as_ptr()) };
    } else {
        let head = [failure.reset, failure.message.is_some().into(), failure.command.is_some().into(), failure.steps.len() as u32, 20];
        let data: Vec<u8> = head.iter().chain(failure.steps.as_flattened()).flat_map(|number| number.to_le_bytes()).collect();
        key.set("FailureActions", BINARY, &data)?;
    }
    Ok(())
}
/// Bis der letzte Handle zu ist, bleibt er stehen. Geht der PC vorher aus, verschwindet er beim nächsten Start.
pub fn mark_deleted(name: &[u16]) {
    if let Ok(key) = Key::open(name, ALL) {
        let _ = key.set_number("DeleteFlag", 1);
    }
}
pub fn remove(name: &[u16]) {
    let name: Vec<u16> = name.iter().copied().chain([0]).collect();
    if let Ok(key) = Key::open(&[], ALL) {
        unsafe { RegDeleteTreeW(key.0, name.as_ptr()) };
    }
}
/// Gibt es das Fach noch nicht, etwa beim ersten Start
pub fn prepare() {
    let (mut key, mut fresh) = (0, 0);
    if unsafe { RegCreateKeyExW(MACHINE, wide(PLACE).as_ptr(), 0, 0, 0, ALL, 0, &mut key, &mut fresh) } == 0 {
        drop(Key(key));
    }
}
