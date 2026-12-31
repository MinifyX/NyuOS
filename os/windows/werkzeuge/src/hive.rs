// SPDX-License-Identifier: GPL-2.0-or-later
//! Die echte Registry für `regwerk`: für `reg import` und `reg export` und die Seite „Registrierung“ im Admin Center. Was erlaubt ist, entscheidet der Kernel.
use alloc::{string::String, vec, vec::Vec};
use core::ptr::null_mut;
use regwerk::{split, Change, Data, Store, What};

#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn RegOpenKeyExW(key: u64, name: *const u16, options: u32, access: u32, result: *mut u64) -> u32;
    fn RegCreateKeyExW(key: u64, name: *const u16, reserved: u32, class: u64, options: u32, access: u32, security: u64, result: *mut u64, state: *mut u32) -> u32;
    fn RegCloseKey(key: u64) -> u32;
    fn RegEnumKeyExW(key: u64, index: u32, name: *mut u16, size: *mut u32, reserved: u64, class: u64, class_size: u64, written: u64) -> u32;
    fn RegEnumValueW(key: u64, index: u32, name: *mut u16, size: *mut u32, reserved: u64, kind: *mut u32, data: *mut u8, length: *mut u32) -> u32;
    fn RegQueryValueExW(key: u64, name: *const u16, reserved: u64, kind: *mut u32, data: *mut u8, length: *mut u32) -> u32;
    fn RegSetValueExW(key: u64, name: *const u16, reserved: u32, kind: u32, data: *const u8, length: u32) -> u32;
    fn RegDeleteValueW(key: u64, name: *const u16) -> u32;
    fn RegDeleteTreeW(key: u64, name: *const u16) -> u32;
}
const READ: u32 = 0x2_0019;
const WRITE: u32 = 0x2_0006;
const MORE: u32 = 234;
const NO_MORE: u32 = 259;
const INVALID_NAME: u32 = 123;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
fn place(key: &str) -> Result<(u64, Vec<u16>), u32> {
    let (root, rest) = split(key).filter(|_| !key.contains('\0')).ok_or(INVALID_NAME)?;
    Ok((0xffff_ffff_8000_0000 | u64::from(root), wide(rest)))
}
fn checked(code: u32) -> Result<(), u32> {
    if code == 0 { Ok(()) } else { Err(code) }
}
/// Schlüssel oder Wert fehlt, das ist hier kein Fehler.
fn is_missing(code: u32) -> bool {
    matches!(code, 2 | 3)
}

struct Key(u64);
impl Drop for Key {
    fn drop(&mut self) {
        unsafe { RegCloseKey(self.0) };
    }
}
impl Key {
    /// `None`: Es gibt ihn nicht.
    fn open(key: &str, access: u32) -> Result<Option<Key>, u32> {
        let (root, path) = place(key)?;
        let mut found = 0;
        match unsafe { RegOpenKeyExW(root, path.as_ptr(), 0, access, &mut found) } {
            0 => Ok(Some(Key(found))),
            code if is_missing(code) => Ok(None),
            code => Err(code),
        }
    }
    fn names(&self, values: bool) -> Result<Vec<String>, u32> {
        let (mut all, mut buffer) = (Vec::new(), vec![0u16; 16384]);
        loop {
            let mut size = buffer.len() as u32;
            let code = unsafe {
                if values {
                    RegEnumValueW(self.0, all.len() as u32, buffer.as_mut_ptr(), &mut size, 0, null_mut(), null_mut(), null_mut())
                } else {
                    RegEnumKeyExW(self.0, all.len() as u32, buffer.as_mut_ptr(), &mut size, 0, 0, 0, 0)
                }
            };
            match code {
                0 => all.push(String::from_utf16_lossy(&buffer[..size as usize])),
                NO_MORE => return Ok(all),
                code => return Err(code),
            }
        }
    }
    fn value(&self, name: &str) -> Result<Option<Data>, u32> {
        let (name, mut kind, mut data) = (wide(name), 0, vec![0u8; 512]);
        loop {
            let mut length = data.len() as u32;
            match unsafe { RegQueryValueExW(self.0, name.as_ptr(), 0, &mut kind, data.as_mut_ptr(), &mut length) } {
                0 => {
                    data.truncate(length as usize);
                    return Ok(Some((kind, data)));
                }
                // Er kann dazwischen noch einmal gewachsen sein.
                MORE => data.resize((length as usize).max(2 * data.len()), 0),
                code if is_missing(code) => return Ok(None),
                code => return Err(code),
            }
        }
    }
}
pub struct Hive;
impl Store for Hive {
    fn has(&self, key: &str) -> Result<bool, u32> {
        Ok(Key::open(key, READ)?.is_some())
    }
    fn value(&self, key: &str, name: &str) -> Result<Option<Data>, u32> {
        Key::open(key, READ)?.map_or(Ok(None), |key| key.value(name))
    }
    fn values(&self, key: &str) -> Result<Vec<(String, Data)>, u32> {
        let Some(key) = Key::open(key, READ)? else { return Ok(vec![]) };
        let mut all = Vec::new();
        for name in key.names(true)? {
            if let Some(data) = key.value(&name)? {
                all.push((name, data));
            }
        }
        Ok(all)
    }
    fn keys(&self, key: &str) -> Result<Vec<String>, u32> {
        Key::open(key, READ)?.map_or(Ok(vec![]), |key| key.names(false))
    }
    fn change(&mut self, change: &Change) -> Result<(), u32> {
        let (root, path) = place(&change.key)?;
        match &change.what {
            // Eine ganze Wurzel nie
            What::DropKey if path.len() == 1 => Err(5),
            What::DropKey => checked(match unsafe { RegDeleteTreeW(root, path.as_ptr()) } { code if is_missing(code) => 0, code => code }),
            What::DropValue { name } => match Key::open(&change.key, WRITE)? {
                Some(key) => checked(match unsafe { RegDeleteValueW(key.0, wide(name).as_ptr()) } { code if is_missing(code) => 0, code => code }),
                None => Ok(()),
            },
            What::Key | What::Value { .. } => {
                let mut key = 0;
                checked(unsafe { RegCreateKeyExW(root, path.as_ptr(), 0, 0, 0, WRITE, 0, &mut key, null_mut()) })?;
                let key = Key(key);
                let What::Value { name, kind, data } = &change.what else { return Ok(()) };
                checked(unsafe { RegSetValueExW(key.0, wide(name).as_ptr(), 0, *kind, data.as_ptr(), data.len() as u32) })
            }
        }
    }
}
