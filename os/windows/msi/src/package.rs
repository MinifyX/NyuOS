// SPDX-License-Identifier: GPL-2.0-or-later
//! Kleine Auskünfte über Dateien
use crate::{both, database, files, put};
use client::letters::Letters;
use krypto::{hash::Hash, old::Md5};
use msikern::{code, Mode};

#[bridge::import]
#[link(name = "version", kind = "raw-dylib")]
extern "system" {
    fn GetFileVersionInfoSizeW(name: *const u16, unused: *mut u32) -> u32;
    fn GetFileVersionInfoW(name: *const u16, unused: u32, size: u32, target: *mut u8) -> i32;
    fn VerQueryValueW(block: *const u8, path: *const u16, value: *mut u64, length: *mut u32) -> i32;
}
/// Fassung und Sprachen einer Datei. Ohne Angaben `None`
pub fn version(path: &str) -> Option<([u16; 4], alloc::string::String)> {
    unsafe {
        let name = files::wide(path);
        let size = GetFileVersionInfoSizeW(name.as_ptr(), core::ptr::null_mut());
        let mut block = alloc::vec![0u8; size as usize];
        if size == 0 || GetFileVersionInfoW(name.as_ptr(), 0, size, block.as_mut_ptr()) == 0 {
            return None;
        }
        let (mut value, mut length) = (0, 0);
        if VerQueryValueW(block.as_ptr(), files::wide("\\").as_ptr(), &mut value, &mut length) == 0 || length < 16 {
            return None;
        }
        let [high, low] = [2, 3].map(|at| (value as *const u32).add(at).read_unaligned());
        let mut languages = alloc::string::String::new();
        if VerQueryValueW(block.as_ptr(), files::wide("\\VarFileInfo\\Translation").as_ptr(), &mut value, &mut length) != 0 {
            for at in 0..(length / 4).min(100) as usize {
                let language = (value as *const [u16; 2]).add(at).read_unaligned()[0];
                languages += &alloc::format!("{}{language}", if at > 0 { "," } else { "" });
            }
        }
        Some(([(high >> 16) as u16, high as u16, (low >> 16) as u16, low as u16], languages))
    }
}
unsafe fn file_version(letters: Letters, path: *const u8, buffer: *mut u8, size: *mut u32, languages: *mut u8, languages_size: *mut u32) -> u32 {
    let Some(path) = letters.read(path, None) else { return code::INVALID_PARAMETER };
    if files::File::open(&path, files::READ, files::OPEN).is_err() {
        return code::FILE_NOT_FOUND;
    }
    let Some((number, list)) = version(&path) else { return 1006 }; // ERROR_FILE_INVALID
    let text = alloc::format!("{}.{}.{}.{}", number[0], number[1], number[2], number[3]);
    let (one, other) = (put(letters, &text, buffer, size), put(letters, &list, languages, languages_size));
    if one != code::SUCCESS { one } else { other }
}
/// Hinter der Länge des Aufbaus steht MD5 der Datei.
unsafe fn file_hash(letters: Letters, path: *const u8, options: u32, target: *mut [u32; 5]) -> u32 {
    let Some(path) = letters.read(path, None).filter(|_| options == 0 && !target.is_null() && (*target)[0] == 20) else { return code::INVALID_PARAMETER };
    match hash(&path) {
        Some(sum) => {
            target.write([20, sum[0], sum[1], sum[2], sum[3]]);
            code::SUCCESS
        }
        None => code::FILE_NOT_FOUND,
    }
}
/// MD5 einer Datei. Eine leere hat hier vier Nullen.
pub fn hash(path: &str) -> Option<[u32; 4]> {
    use verbund::Source;
    let file = files::File::open(path, files::READ, files::OPEN).ok()?;
    let (mut sum, mut at, mut part) = (Md5::default(), 0, alloc::vec![0u8; 1 << 16]);
    loop {
        let count = file.read(at, &mut part).ok()?;
        if count == 0 {
            break;
        }
        sum.add(&part[..count]);
        at += count as u64;
    }
    let sum = sum.finish();
    Some(if at == 0 { [0; 4] } else { core::array::from_fn(|i| u32::from_le_bytes(sum[i * 4..i * 4 + 4].try_into().unwrap_or_default())) })
}
unsafe fn verify(letters: Letters, path: *const u8) -> u32 {
    let Some(path) = letters.read(path, None) else { return code::INVALID_PARAMETER };
    database::open(&files::full(&path), Mode::Read).err().map_or(code::SUCCESS, |error| if error == code::OPEN_FAILED { code::INSTALL_PACKAGE_OPEN_FAILED } else { code::INSTALL_PACKAGE_INVALID })
}
both! {
    MsiGetFileVersionA MsiGetFileVersionW file_version => (path: [*const u8], buffer: [*mut u8], size: [*mut u32], languages: [*mut u8], languages_size: [*mut u32]);
    MsiGetFileHashA MsiGetFileHashW file_hash => (path: [*const u8], options: [u32], target: [*mut [u32; 5]]);
    MsiVerifyPackageA MsiVerifyPackageW verify => (path: [*const u8]);
}
