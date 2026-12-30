// SPDX-License-Identifier: GPL-2.0-or-later
//! Laufwerke, die nach dem Anmelden wieder da sein sollen. Sie stehen wie bei Windows unter `HKEY_CURRENT_USER\Network\<Buchstabe>`.
//!
//! Das Kennwort liegt daneben, verschlüsselt mit dem Schlüssel des Kontos und nur für genau diese Freigabe zu gebrauchen. Dazu steht, in
//! welchem Netz sie liegt: Anderswo verbindet der Kernel nicht von selbst.
use crate::{sys::*, wide};
use alloc::{format, string::String, vec, vec::Vec};
use krypto::Secret;

const TEXT: u32 = 1;
const BYTES: u32 = 3;
const NUMBER: u32 = 4;

pub struct Saved {
    pub letter: char,
    pub remote: String,
    pub user: String,
    pub password: Option<Secret>,
    pub net: String,
    pub address: Vec<u8>,
}
fn place(letter: char) -> Vec<u16> {
    wide(&format!("Network\\{letter}"))
}
/// Gehört zum Kennwort. Wer den Namen der Freigabe austauscht, bekommt es damit nicht auf.
fn bound(remote: &str) -> Vec<u8> {
    format!("NyuOS {}", remote.to_lowercase()).into_bytes()
}
unsafe fn cross(bytes: &[u8], remote: &str, protect: bool) -> Option<Secret> {
    let blob = |bytes: &[u8]| Blob { size: bytes.len() as u32, data: bytes.as_ptr().cast_mut() };
    let (more, mut out) = (bound(remote), Blob { size: 0, data: core::ptr::null_mut() });
    let good = match protect {
        true => CryptProtectData(&blob(bytes), core::ptr::null(), &blob(&more), 0, 0, 0, &mut out),
        false => CryptUnprotectData(&blob(bytes), core::ptr::null_mut(), &blob(&more), 0, 0, 0, &mut out),
    };
    if good == 0 || out.data.is_null() {
        return None;
    }
    let found = core::slice::from_raw_parts_mut(out.data, out.size as usize);
    let copy = Secret::new(found);
    krypto::wipe(found);
    LocalFree(out.data as u64);
    Some(copy)
}
pub unsafe fn keep(saved: &Saved) -> u32 {
    let mut key = 0;
    match RegCreateKeyExW(USER, place(saved.letter).as_ptr(), 0, 0, 0, 0x2_0006, 0, &mut key, core::ptr::null_mut()) {
        0 => {}
        error => return error,
    }
    let bytes = |text: &str| wide(text).into_iter().flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
    let sealed = saved.password.as_ref().and_then(|password| cross(password, &saved.remote, true)).unwrap_or_else(|| Secret::new(&[]));
    let values: [(&str, u32, &[u8]); 8] = [("RemotePath", TEXT, &bytes(&saved.remote)), ("UserName", TEXT, &bytes(&saved.user)), ("ProviderName", TEXT, &bytes(crate::PROVIDER)),
        ("ProviderType", NUMBER, &0x2_0000u32.to_le_bytes()), ("ConnectionType", NUMBER, &1u32.to_le_bytes()), ("Netz", TEXT, &bytes(&saved.net)),
        ("Adresse", BYTES, &saved.address), ("Kennwort", BYTES, &sealed)];
    let error = values.iter().map(|(name, kind, data)| RegSetValueExW(key, wide(name).as_ptr(), 0, *kind, data.as_ptr(), data.len() as u32)).find(|&error| error != 0).unwrap_or(0);
    RegCloseKey(key);
    error
}
unsafe fn value(letter: char, name: &str) -> Option<Vec<u8>> {
    let (below, name) = (place(letter), wide(name));
    let mut size = 0;
    if RegGetValueW(USER, below.as_ptr(), name.as_ptr(), 0xffff, core::ptr::null_mut(), core::ptr::null_mut(), &mut size) != 0 {
        return None;
    }
    let mut data = vec![0u8; size as usize];
    (RegGetValueW(USER, below.as_ptr(), name.as_ptr(), 0xffff, core::ptr::null_mut(), data.as_mut_ptr(), &mut size) == 0).then(|| {
        data.truncate(size as usize);
        data
    })
}
unsafe fn text(letter: char, name: &str) -> Option<String> {
    let units: Vec<u16> = value(letter, name)?.chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).take_while(|&unit| unit != 0).collect();
    Some(String::from_utf16_lossy(&units))
}
pub unsafe fn find(letter: char) -> Option<Saved> {
    let remote = text(letter, "RemotePath")?;
    let password = value(letter, "Kennwort").filter(|sealed| !sealed.is_empty()).and_then(|sealed| cross(&sealed, &remote, false));
    Some(Saved { letter, user: text(letter, "UserName").unwrap_or_default(), password, net: text(letter, "Netz").unwrap_or_default(),
        address: value(letter, "Adresse").unwrap_or_default(), remote })
}
pub unsafe fn all() -> Vec<Saved> {
    ('A'..='Z').filter_map(|letter| find(letter)).collect()
}
pub unsafe fn forget(letter: char) -> bool {
    RegDeleteTreeW(USER, place(letter).as_ptr()) == 0
}
