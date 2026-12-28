// SPDX-License-Identifier: GPL-2.0-or-later
//! Was beim Anmelden mitstartet. Es sind dieselben Stellen wie bei Windows, auch die für „ausgeschaltet“.
use alloc::{string::String, vec::Vec};
use core::ptr::null_mut;
use client::kernel32::ExpandEnvironmentStringsW;
use gui::wide;

#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn RegOpenKeyExW(key: u64, below: *const u16, options: u32, access: u32, result: *mut u64) -> u32;
    fn RegEnumValueW(key: u64, index: u32, name: *mut u16, units: *mut u32, reserved: u64, kind: *mut u32, data: *mut u8, size: *mut u32) -> u32;
    fn RegCloseKey(key: u64) -> u32;
    fn RegGetValueW(key: u64, below: *const u16, name: *const u16, flags: u32, kind: *mut u32, data: *mut u8, size: *mut u32) -> u32;
    fn RegDeleteValueW(key: u64, name: *const u16) -> u32;
    fn RegSetKeyValueW(key: u64, below: *const u16, name: *const u16, kind: u32, data: *const u8, size: u32) -> u32;
}
const USER: u64 = 0xffff_ffff_8000_0001;
const MACHINE: u64 = 0xffff_ffff_8000_0002;
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const ONCE: &str = r"Software\Microsoft\Windows\CurrentVersion\RunOnce";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

#[derive(Clone, PartialEq)]
pub struct Entry {
    pub name: String,
    pub command: String,
    pub on: bool,
    /// Für alle Benutzer dieses PCs
    pub everyone: bool,
}
impl Entry {
    fn root(&self) -> u64 {
        if self.everyone { MACHINE } else { USER }
    }
    /// Datei, die der Befehl startet
    pub fn path(&self) -> &str {
        let command = self.command.trim();
        match command.strip_prefix('"') {
            Some(rest) => rest.split('"').next().unwrap_or(rest),
            None => command.to_ascii_lowercase().find(".exe").map_or(command, |end| &command[..end + 4]),
        }
    }
}
/// Das erste Byte sagt es: gerade = an. Steht nichts da, ist es an.
unsafe fn approved(root: u64, name: &str) -> bool {
    let (mut data, mut size) = ([0u8; 32], 32);
    // RRF_RT_REG_BINARY
    let code = RegGetValueW(root, wide(APPROVED).as_ptr(), wide(name).as_ptr(), 8, null_mut(), data.as_mut_ptr(), &mut size);
    code != 0 || size == 0 || data[0] & 1 == 0
}
/// Name und Befehl von allem, was in diesem Schlüssel steht
unsafe fn commands(key: u64) -> Vec<(String, String)> {
    let mut all = Vec::new();
    for index in 0..200 {
        let (mut name, mut units, mut data, mut size, mut kind) = ([0u16; 256], 256, [0u16; 2048], 4096, 0);
        match RegEnumValueW(key, index, name.as_mut_ptr(), &mut units, 0, &mut kind, data.as_mut_ptr().cast(), &mut size) {
            0 => {}
            234 => continue, // viel zu lang
            _ => break,
        }
        // REG_SZ, REG_EXPAND_SZ
        if !matches!(kind, 1 | 2) || units == 0 {
            continue;
        }
        let end = data.iter().take(size as usize / 2).position(|&unit| unit == 0).unwrap_or(size as usize / 2).min(data.len() - 1);
        data[end] = 0;
        let mut command = String::from_utf16_lossy(&data[..end]);
        if kind == 2 {
            let mut full = [0u16; 2048];
            let count = ExpandEnvironmentStringsW(data.as_ptr(), full.as_mut_ptr(), full.len() as u32) as usize;
            if (1..=full.len()).contains(&count) {
                command = String::from_utf16_lossy(&full[..count - 1]);
            }
        }
        all.push((String::from_utf16_lossy(&name[..units as usize]), command));
    }
    all
}
pub fn entries() -> Vec<Entry> {
    let mut all = Vec::new();
    for (root, everyone) in [(USER, false), (MACHINE, true)] {
        unsafe {
            let mut key = 0;
            // KEY_READ
            if RegOpenKeyExW(root, wide(RUN).as_ptr(), 0, 0x2_0019, &mut key) != 0 {
                continue;
            }
            all.extend(commands(key).into_iter().map(|(name, command)| Entry { on: approved(root, &name), name, command, everyone }));
            RegCloseKey(key);
        }
    }
    all
}
/// Was nur einmal starten soll. Jeder Eintrag ist danach weg, auch wenn das Programm abstürzt.
pub fn once() -> Vec<String> {
    let mut key = 0;
    unsafe {
        // KEY_READ, KEY_SET_VALUE
        if RegOpenKeyExW(USER, wide(ONCE).as_ptr(), 0, 0x2_001b, &mut key) != 0 {
            return Vec::new();
        }
        let all = commands(key).into_iter().filter(|(name, _)| RegDeleteValueW(key, wide(name).as_ptr()) == 0).map(|(_, command)| command).collect();
        RegCloseKey(key);
        all
    }
}
/// Fehler 5 heißt: Der Eintrag gilt für alle, dafür braucht es Administratorrechte.
pub fn switch(entry: &Entry) -> Result<(), u32> {
    let mut data = [0u8; 12];
    data[0] = if entry.on { 3 } else { 2 };
    let code = unsafe { RegSetKeyValueW(entry.root(), wide(APPROVED).as_ptr(), wide(&entry.name).as_ptr(), 3, data.as_ptr(), 12) };
    match code {
        0 => Ok(()),
        code => Err(code),
    }
}
