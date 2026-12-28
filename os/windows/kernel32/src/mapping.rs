// SPDX-License-Identifier: GPL-2.0-or-later
//! Gemeinsamer Speicher und Abbildungen von Dateien.
use crate::*;
use nt::{access::*, CURRENT_PROCESS, OBJ_OPENIF, PAGE_EXECUTE_READ, PAGE_READONLY, PAGE_READWRITE, PAGE_WRITECOPY, SEC_COMMIT,
    SEC_RESERVE};
use sync::{inherit, named, opened, text_a, text_w};

unsafe fn create(file: u64, security: u64, protection: u32, size: [u32; 2], name: Option<Vec<u16>>) -> u64 {
    const NO_CACHE: u32 = 0x1000_0000;
    let (page, kind) = (protection & 0xff, protection & !0xff & !NO_CACHE);
    // PAGE_READONLY, PAGE_READWRITE, PAGE_WRITECOPY und dieselben ausführbar
    if !matches!(page, 2 | 4 | 8 | 0x20 | 0x40 | 0x80) {
        fail(ERROR_INVALID_PARAMETER);
        return 0;
    }
    if kind & !SEC_COMMIT == SEC_IMAGE {
        return create_image(file, security, name);
    }
    if kind & !(SEC_COMMIT | SEC_RESERVE) != 0 {
        fail(ERROR_NOT_SUPPORTED); // große Seiten
        return 0;
    }
    let kind = if kind & SEC_RESERVE != 0 { SEC_RESERVE } else { SEC_COMMIT };
    let size = u64::from(size[0]) << 32 | u64::from(size[1]);
    let file = if file == INVALID_HANDLE { 0 } else { file };
    // Nur so viel, wie der Schutz hergibt. Sonst scheitert erst das Einblenden, und das unverständlich.
    let access = SECTION_ALL & !SECTION_EXTEND & !if page < 0x10 { SECTION_MAP_EXECUTE } else { 0 }
        & !if matches!(page, PAGE_READWRITE | 0x40) { 0 } else { SECTION_MAP_WRITE };
    named(name, OBJ_OPENIF | inherit(security), |attributes, handle| {
        NtCreateSection(handle, access, attributes, &size, page, kind, file)
    })
}
const SEC_IMAGE: u32 = 0x100_0000;
const SECTION_MAP_EXECUTE: u32 = 8;
const SECTION_EXTEND: u32 = 0x10;
/// Eine Programmdatei, wie sie im Speicher läge: jeder Abschnitt an seinem Platz. Zum Ansehen, nicht zum Ausführen,
/// deshalb genügt eine Kopie, die niemand mehr ändern kann. Ausführbar lädt nur die `ntdll`.
unsafe fn create_image(file: u64, security: u64, name: Option<Vec<u16>>) -> u64 {
    let mut length = 0;
    if file::GetFileSizeEx(file, &mut length) == 0 {
        return 0;
    }
    let whole = create(file, 0, PAGE_READONLY, [0; 2], None);
    let source = if whole != 0 { MapViewOfFile(whole, SECTION_MAP_READ, 0, 0, 0) } else { 0 };
    let mut result = 0;
    if source != 0 {
        result = lay_out(core::slice::from_raw_parts(source as *const u8, length as usize), security, name);
        UnmapViewOfFile(source);
    }
    if whole != 0 {
        NtClose(whole);
    }
    result
}
/// Eine Programmdatei zum Ansehen, wie sie ist oder ausgebreitet. Alles andere lehnt es mit 193 ab.
pub unsafe fn program(file: u64, laid_out: bool) -> u64 {
    // Ausgebreitet wird nur, was heil ist. Danach stimmt es auch für die Datei selbst.
    let image = create_image(file, 0, None);
    if laid_out || image == 0 {
        return image;
    }
    NtClose(image);
    create(file, 0, PAGE_READONLY, [0; 2], None)
}
unsafe fn lay_out(data: &[u8], security: u64, name: Option<Vec<u16>>) -> u64 {
    let number = |at: usize, count: usize| -> Option<usize> {
        let bytes = data.get(at..at.checked_add(count)?)?;
        Some(bytes.iter().rev().fold(0, |sum, &byte| sum << 8 | usize::from(byte)))
    };
    // Kopf, Größe im Speicher und je Stück: Stelle im Speicher, Stelle in der Datei, Länge
    let parse = || -> Option<(usize, Vec<[usize; 3]>)> {
        let header = number(0x3c, 4)?;
        if number(0, 2)? != 0x5a4d || number(header, 4)? != 0x4550 {
            return None;
        }
        let (count, optional) = (number(header + 6, 2)?, header + 24);
        let (sections, size) = (optional + number(header + 20, 2)?, number(optional + 56, 4)?);
        let mut parts = alloc::vec![[0, 0, number(optional + 60, 4)?]];
        for at in (0..count).map(|i| sections + 40 * i) {
            let (virtual_size, stored) = (number(at + 8, 4)?, number(at + 16, 4)?);
            let used = if virtual_size == 0 { stored } else { stored.min(virtual_size) };
            parts.push([number(at + 12, 4)?, number(at + 20, 4)?, used]);
        }
        let fits = |&[to, from, length]: &[usize; 3]| length == 0 || to + length <= size && from + length <= data.len();
        (size > 0 && size <= 1 << 30 && parts.iter().all(fits)).then_some((size, parts))
    };
    let Some((size, parts)) = parse() else {
        fail(193); // ERROR_BAD_EXE_FORMAT
        return 0;
    };
    let section = create(0, security, PAGE_READWRITE, [0, size as u32], name);
    let existed = client::last_error() == 183;
    if section == 0 || existed {
        return section;
    }
    let target = MapViewOfFile(section, SECTION_MAP_WRITE, 0, 0, 0);
    let mut result = 0;
    if target != 0 {
        for [to, from, length] in parts.into_iter().filter(|part| part[2] != 0) {
            core::ptr::copy_nonoverlapping(data.as_ptr().add(from), (target as *mut u8).add(to), length);
        }
        UnmapViewOfFile(target);
        let access = SECTION_ALL & !(SECTION_MAP_WRITE | SECTION_MAP_EXECUTE | SECTION_EXTEND);
        let options = inherit(security);
        let status = NtDuplicateObject(CURRENT_PROCESS, section, CURRENT_PROCESS, &mut result, access, options, 0);
        if failed(status) {
            result = 0;
        } else {
            set_last_error(0);
        }
    }
    NtClose(section);
    result
}
#[bridge::export]
pub unsafe extern "system" fn CreateFileMappingW(file: u64, security: u64, protection: u32, high: u32, low: u32,
    name: *const u16) -> u64 {
    create(file, security, protection, [high, low], text_w(name))
}
#[bridge::export]
pub unsafe extern "system" fn CreateFileMappingA(file: u64, security: u64, protection: u32, high: u32, low: u32,
    name: *const u8) -> u64 {
    create(file, security, protection, [high, low], text_a(name))
}

const COPY: u32 = 1; // FILE_MAP_COPY
const EXECUTE: u32 = 0x20; // FILE_MAP_EXECUTE
unsafe fn open(access: u32, inherit: i32, name: Option<Vec<u16>>) -> u64 {
    let access = if access == COPY { SECTION_MAP_READ } else { access };
    opened(name, inherit, access, |handle, access, attributes| NtOpenSection(handle, access, attributes))
}
#[bridge::export]
pub unsafe extern "system" fn OpenFileMappingW(access: u32, inherit: i32, name: *const u16) -> u64 {
    open(access, inherit, text_w(name))
}
#[bridge::export]
pub unsafe extern "system" fn OpenFileMappingA(access: u32, inherit: i32, name: *const u8) -> u64 {
    open(access, inherit, text_a(name))
}

#[bridge::export]
pub unsafe extern "system" fn MapViewOfFileEx(mapping: u64, access: u32, high: u32, low: u32, size: u64, base: u64) -> u64 {
    let protection = match access {
        _ if access & EXECUTE != 0 => PAGE_EXECUTE_READ, // lehnt der Kernel ab
        COPY => PAGE_WRITECOPY,
        _ if access & SECTION_MAP_WRITE != 0 => PAGE_READWRITE,
        _ if access & SECTION_MAP_READ != 0 => PAGE_READONLY,
        _ => {
            fail(ERROR_INVALID_PARAMETER);
            return 0;
        }
    };
    let (mut base, mut offset, mut size) = (base, u64::from(high) << 32 | u64::from(low), size);
    let status = NtMapViewOfSection(mapping, CURRENT_PROCESS, &mut base, 0, 0, &mut offset, &mut size, 1, 0, protection);
    match status {
        // Gemeint ist immer: Der Abschnitt gibt das nicht her.
        Status::SECTION_PROTECTION | Status::DYNAMIC_CODE_BLOCKED => {
            fail(5);
            0
        }
        status if failed(status) => 0,
        _ => base,
    }
}
#[bridge::export]
pub unsafe extern "system" fn MapViewOfFile(mapping: u64, access: u32, high: u32, low: u32, size: u64) -> u64 {
    MapViewOfFileEx(mapping, access, high, low, size, 0)
}
#[bridge::export]
pub unsafe extern "system" fn UnmapViewOfFile(address: u64) -> i32 {
    done(NtUnmapViewOfSection(CURRENT_PROCESS, address))
}
#[bridge::export]
pub unsafe extern "system" fn FlushViewOfFile(address: u64, size: u64) -> i32 {
    let (mut address, mut size, mut result) = (address, size, [0; 2]);
    done(NtFlushVirtualMemory(CURRENT_PROCESS, &mut address, &mut size, &mut result))
}
