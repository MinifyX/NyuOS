// SPDX-License-Identifier: GPL-2.0-or-later
//! Was in einer Datei für .NET über sie steht
use crate::wide;
use alloc::{string::String, vec, vec::Vec};
use client::{kernel32::*, NO_HANDLE};

const NOT_FOUND: u32 = 0x8007_0002;
const BAD_FORMAT: u32 = 0x8007_000b;
const DOT_NET: usize = 14;

fn number(data: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(data.get(at..at.checked_add(4)?)?.try_into().ok()?) as usize)
}
fn short(data: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_le_bytes(data.get(at..at.checked_add(2)?)?.try_into().ok()?).into())
}
/// Stelle des Kopfes und des Eintrags für .NET darin
fn directory(data: &[u8]) -> Option<(usize, usize)> {
    let header = number(data, 0x3c)?;
    if short(data, 0)? != 0x5a4d || number(data, header)? != 0x4550 {
        return None;
    }
    let first = match short(data, header + 24)? {
        0x10b => 96,
        0x20b => 112,
        _ => return None,
    };
    let count = number(data, header + 24 + first - 4)?;
    (count > DOT_NET).then_some((header, header + 24 + first + 8 * DOT_NET))
}
/// Fassung der Laufzeit, für die eine Datei gebaut ist, zum Beispiel `v4.0.30319`
fn version(data: &[u8]) -> Option<String> {
    let (header, entry) = directory(data)?;
    let (sections, count) = (header + 24 + short(data, header + 20)?, short(data, header + 6)?);
    let place = |address: usize| {
        (0..count).map(|i| sections + 40 * i).find_map(|at| {
            let inside = address.checked_sub(number(data, at + 12)?)?;
            (inside < number(data, at + 16)?).then_some(number(data, at + 20)? + inside)
        })
    };
    let head = place(number(data, entry).filter(|&at| at != 0)?)?;
    let metadata = place(number(data, head + 8)?)?;
    const SIGNATURE: usize = 0x424a_5342;
    if number(data, metadata)? != SIGNATURE {
        return None;
    }
    let length = number(data, metadata + 12)?.min(255);
    let name = data.get(metadata + 16..metadata + 16 + length)?;
    Some(String::from_utf8_lossy(name.split(|&byte| byte == 0).next()?).into_owned())
}
pub unsafe fn version_of(path: &str) -> Result<String, u32> {
    version(&read(path).ok_or(NOT_FOUND)?).ok_or(BAD_FORMAT)
}
pub unsafe fn read(path: &str) -> Option<Vec<u8>> {
    const READ: u32 = 0x8000_0000;
    const MOST: u64 = 1 << 30;
    let file = CreateFileW(wide(path).as_ptr(), READ, 5, 0, 3, 0, 0);
    if file == NO_HANDLE {
        return None;
    }
    let (mut size, mut done) = (Default::default(), 0);
    GetFileSizeEx(file, &mut size);
    let mut data = vec![0; u64::from(size).min(MOST) as usize];
    while done < data.len() {
        let mut count = 0;
        if ReadFile(file, data[done..].as_mut_ptr(), (data.len() - done).min(1 << 20) as u32, &mut count, 0) == 0 || count == 0 {
            break;
        }
        done += count as usize;
    }
    CloseHandle(file);
    data.truncate(done);
    Some(data)
}

/// Die erste Seite eines geladenen Moduls. Dort stehen alle Köpfe.
unsafe fn loaded<'a>(base: u64) -> &'a [u8] {
    core::slice::from_raw_parts(base as *const u8, 4096)
}
pub unsafe fn is_dot_net(base: u64) -> bool {
    base != 0 && directory(loaded(base)).is_some_and(|(_, entry)| number(loaded(base), entry + 4).is_some_and(|size| size != 0))
}
/// Gehört das laufende Programm in eine Eingabezeile?
pub unsafe fn is_console() -> bool {
    const CONSOLE: usize = 3;
    let head = loaded(GetModuleHandleW(core::ptr::null()));
    number(head, 0x3c).and_then(|header| short(head, header + 24 + 68)) == Some(CONSOLE)
}
