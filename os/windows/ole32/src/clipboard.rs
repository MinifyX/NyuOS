// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Zwischenablage als `IDataObject`. Beim Ablegen holen wir gleich alles, was in gewöhnlichen Speicher passt, und beim Lesen gibt es
//! eine Kopie von dem, was gerade dort liegt. Ein Objekt gleich danach wieder abzugeben, ist deshalb nie ein Problem.
use crate::{files::*, Medium, ReleaseStgMedium};
use alloc::{collections::VecDeque, vec::Vec};
use client::Mutex;
use com::{method, release, INVALID, NO, OK};

const CANNOT_OPEN: u32 = 0x8004_01d0;
const CANNOT_SET: u32 = 0x8004_01d2;
const BITMAP: u32 = 2;
const PALETTE: u32 = 9;
const ENHANCED_METAFILE: u32 = 14;

#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn OpenClipboard(window: u64) -> i32;
    fn CloseClipboard() -> i32;
    fn EmptyClipboard() -> i32;
    fn SetClipboardData(format: u32, handle: u64) -> u64;
    fn GetClipboardData(format: u32) -> u64;
    fn EnumClipboardFormats(last: u32) -> u32;
    fn GetClipboardSequenceNumber() -> u32;
}
/// Zuletzt abgelegtes Objekt und der Stand der Zwischenablage danach
static CURRENT: Mutex<(u64, u32)> = Mutex::new((0, 0));

/// Alles, was dieses Objekt in Speicher liefern kann
unsafe fn collect(data: u64) -> Vec<(u16, u64)> {
    const GET: u32 = 1;
    let mut list = 0;
    if method::<unsafe extern "system" fn(nt::Word, u32, *mut nt::Word) -> u32>(data, 8)(data as nt::Word, GET, &mut list) != OK || list == 0 {
        return Vec::new();
    }
    let list = client::sign(list);
    let mut wanted = VecDeque::new();
    let mut format = FILES;
    // Mehr Formate legt niemand ab, und ein fehlerhaftes Programm hört hier sonst nie auf.
    while wanted.len() < 256 && method::<unsafe extern "system" fn(nt::Word, u32, *mut Format, *mut u32) -> u32>(list, 3)
        (list as nt::Word, 1, &mut format, core::ptr::null_mut()) == OK {
        if format.device != 0 {
            crate::CoTaskMemFree(client::sign(format.device) as *mut u8);
        }
        wanted.push_back(Format { device: 0, ..format });
    }
    release(list);
    let mut found: Vec<(u16, u64)> = Vec::new();
    for format in wanted.iter().filter(|format| format.medium & 1 != 0 && format.aspect == 1) {
        if found.iter().any(|one| one.0 == format.format) {
            continue;
        }
        let mut medium = Medium { kind: 0, value: 0, owner: 0 };
        if method::<Get>(data, 3)(data as nt::Word, &Format { medium: 1, ..*format }, &mut medium) != OK {
            continue;
        }
        if medium.kind == 1 && medium.value != 0 && medium.owner == 0 {
            found.push((format.format, client::sign(medium.value)));
            continue;
        }
        // Speicher mit einem Besitzer gibt der wieder frei, dann behalten wir eine Kopie.
        if medium.kind == 1 && medium.value != 0 {
            if let Some(copy) = block(&content(client::sign(medium.value))) {
                found.push((format.format, copy));
            }
        }
        ReleaseStgMedium(&mut medium);
    }
    found
}
#[bridge::export]
pub unsafe extern "system" fn OleSetClipboard(data: u64) -> u32 {
    let all = if data == 0 { Vec::new() } else { collect(data) };
    if OpenClipboard(0) == 0 {
        for (_, handle) in all {
            crate::GlobalFree(handle);
        }
        return CANNOT_OPEN;
    }
    EmptyClipboard();
    let mut status = OK;
    for (format, handle) in all {
        if SetClipboardData(format.into(), handle) == 0 {
            crate::GlobalFree(handle);
            status = CANNOT_SET;
        }
    }
    CloseClipboard();
    com::hold(data);
    let old = core::mem::replace(&mut *CURRENT.lock(), (data, GetClipboardSequenceNumber()));
    release(old.0);
    status
}
/// Alles liegt schon fertig dort, das Objekt braucht niemand mehr.
#[bridge::export]
pub unsafe extern "system" fn OleFlushClipboard() -> u32 {
    let old = core::mem::replace(&mut *CURRENT.lock(), (0, 0));
    release(old.0);
    OK
}
/// Liegt noch das dort, was dieses Programm mit diesem Objekt abgelegt hat?
#[bridge::export]
pub unsafe extern "system" fn OleIsCurrentClipboard(data: u64) -> u32 {
    let (current, state) = *CURRENT.lock();
    if data != 0 && data == current && GetClipboardSequenceNumber() == state { OK } else { NO }
}
#[bridge::export]
pub unsafe extern "system" fn OleGetClipboard(result: *mut u64) -> u32 {
    if result.is_null() {
        return INVALID;
    }
    result.write(0);
    if OpenClipboard(0) == 0 {
        return CANNOT_OPEN;
    }
    let (mut all, mut format) = (Vec::new(), 0);
    loop {
        format = EnumClipboardFormats(format);
        if format == 0 || all.len() >= 256 {
            break;
        }
        // Bilder, Paletten und Metadateien sind Objekte und kein Speicher.
        if matches!(format, BITMAP | PALETTE | ENHANCED_METAFILE | 0x1_0000..) {
            continue;
        }
        let handle = GetClipboardData(format);
        if handle != 0 {
            all.push((format as u16, content(handle)));
        }
    }
    CloseClipboard();
    result.write(object_of(all));
    OK
}
/// Kopiert Daten, die zu einem Format der Zwischenablage gehören. Nur Speicher, bei Bildern und Dateien kommt 0.
#[bridge::export]
pub unsafe extern "system" fn OleDuplicateData(source: u64, format: u16, _flags: u32) -> u64 {
    if source == 0 || matches!(u32::from(format), BITMAP | PALETTE | ENHANCED_METAFILE) {
        return 0;
    }
    block(&content(source)).unwrap_or(0)
}
/// Verknüpfungen auf Teile anderer Dokumente gibt es nicht.
#[bridge::export]
pub extern "system" fn OleQueryLinkFromData(_data: u64) -> u32 {
    NO
}
