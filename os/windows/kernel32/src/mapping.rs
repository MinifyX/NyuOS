// SPDX-License-Identifier: GPL-2.0-or-later
//! Gemeinsamer Speicher und Abbildungen von Dateien.
use crate::*;
use nt::{access::*, CURRENT_PROCESS, OBJ_OPENIF, PAGE_EXECUTE_READ, PAGE_READONLY, PAGE_READWRITE, PAGE_WRITECOPY, SEC_COMMIT,
    SEC_IMAGE, SEC_IMAGE_NO_EXECUTE, SEC_RESERVE};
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
const SECTION_MAP_EXECUTE: u32 = 8;
const SECTION_EXTEND: u32 = 0x10;
/// Eine Programmdatei, wie sie im Speicher läge: jeder Abschnitt an seinem Platz. Zum Ansehen, nicht zum Ausführen. Ausführbar lädt nur
/// die `ntdll`. Chrome holt so in jedem Prozess seine größte Bibliothek, deshalb liest der Kernel nur, was jemand davon ansieht.
unsafe fn create_image(file: u64, security: u64, name: Option<Vec<u16>>) -> u64 {
    const ACCESS: u32 = SECTION_ALL & !(SECTION_MAP_WRITE | SECTION_MAP_EXECUTE | SECTION_EXTEND);
    named(name, OBJ_OPENIF | inherit(security), |attributes, handle| {
        NtCreateSection(handle, ACCESS, attributes, core::ptr::null(), PAGE_READONLY, SEC_IMAGE_NO_EXECUTE, file)
    })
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
pub unsafe extern "system" fn MapViewOfFile3(mapping: u64, process: u64, base: u64, offset: nt::Full, size: u64, kind: u32, protection: u32, wishes: *const nt::Wish, count: u32) -> u64 {
    let (mut base, mut offset, mut size) = (base, offset, size);
    let process = if process == 0 { CURRENT_PROCESS } else { process };
    match failed(nt::wishing(wishes, count, |wishes| NtMapViewOfSectionEx(mapping, process, &mut base, &mut offset, &mut size, kind, protection, wishes, count))) {
        true => 0,
        false => base,
    }
}
/// `flags` can leave a placeholder behind. A higher priority for the thread is the other one, and that changes nothing here.
#[bridge::export]
pub unsafe extern "system" fn UnmapViewOfFile2(process: u64, address: u64, flags: u32) -> i32 {
    done(NtUnmapViewOfSectionEx(if process == 0 { CURRENT_PROCESS } else { process }, address, flags))
}
#[bridge::export]
pub unsafe extern "system" fn FlushViewOfFile(address: u64, size: u64) -> i32 {
    let (mut address, mut size, mut result) = (address, size, [0; 2]);
    done(NtFlushVirtualMemory(CURRENT_PROCESS, &mut address, &mut size, &mut result))
}
