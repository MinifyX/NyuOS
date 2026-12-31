// SPDX-License-Identifier: GPL-2.0-or-later
//! Wem Automationen gehören, gemeinsam mit dem Admin Center: die Konten dieses PCs und wo ihre Daten liegen
use alloc::{format, string::String, vec, vec::Vec};
use base::text::slice;
use client::kernel32::CloseHandle;

#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn OpenProcessToken(process: u64, access: u32, token: *mut u64) -> i32;
    fn GetTokenInformation(token: u64, class: u32, buffer: *mut u8, length: u32, needed: *mut u32) -> i32;
    fn ConvertSidToStringSidW(sid: *const u8, text: *mut *mut u16) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn LocalFree(memory: *mut u8) -> *mut u8;
}
const USERS: &str = "S-1-5-21-0-0-0-";

pub struct Owner {
    pub id: u32,
    pub name: String,
    /// Sein Ordner `AppData\Local`
    pub local: String,
    /// Der, dem dieses Programm gehört
    pub own: bool,
}
impl Owner {
    pub fn sid(&self) -> String {
        format!("{USERS}{}", self.id)
    }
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
    LocalFree(text.cast());
    sid
}
/// Alle, die sich hier anmelden können. Das weiß nur NyuOS, unter Windows bleibt die Liste leer.
pub unsafe fn owners() -> Vec<Owner> {
    type Query = unsafe extern "system" fn(*mut u8, u32, *mut u32) -> nt::Status;
    let Some(query) = rahmen::optional::<Query>("ntdll.dll", c"NyuQueryAccounts") else { return Vec::new() };
    let (mut text, mut needed) = (vec![0u8; 1024], 0);
    // Zwischendurch kann eins dazukommen.
    while query(text.as_mut_ptr(), text.len() as u32, &mut needed) == nt::Status::BUFFER_TOO_SMALL {
        text.resize(needed as usize + 256, 0);
    }
    let own = own_sid().and_then(|sid| sid.strip_prefix(USERS)?.parse::<u32>().ok());
    let profile = rahmen::variable("USERPROFILE");
    let home = profile.rsplit_once('\\').map_or("", |parts| parts.0);
    // Nummer, Administrator, mit Kennwort, sitzt am PC, `Name/Ordner`
    core::str::from_utf8(&text[..(needed as usize).min(text.len())]).unwrap_or_default().lines().filter_map(|line| {
        let mut parts = line.splitn(5, ' ');
        let id = parts.next()?.parse().ok().filter(|&id| id >= 1000)?;
        let (name, folder) = parts.nth(3)?.split_once('/')?;
        Some(Owner { id, name: name.into(), local: format!(r"{home}\{folder}\AppData\Local"), own: own == Some(id) })
    }).collect()
}
