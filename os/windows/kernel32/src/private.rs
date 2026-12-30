// SPDX-License-Identifier: GPL-2.0-or-later
//! Private Namensräume: Objekte, die `Vorsatz\Name` heißen, gehören zu einer Grenze aus einem Namen und Kennungen (SID).
//! Zwei Programme mit derselben Grenze sehen dieselben Objekte, auch wenn jedes einen anderen Vorsatz wählt.
//!
//! Den Raum selbst hält ein Ereignis am Leben, dessen Name aus der Grenze folgt. Geschützt sind die Namen nicht: Wer sie errät, kann sie öffnen.
use crate::{sync::{named, opened, text_w}, *};
use alloc::{boxed::Box, format, string::String};
use client::Mutex;
use netz::sha256::Sha256;
use nt::{access::*, OBJ_OPENIF};

const ERROR_ALREADY_EXISTS: u32 = 183;
struct Boundary {
    name: Vec<u16>,
    members: Vec<Vec<u8>>,
}
struct Space {
    handle: u64,
    prefix: Vec<u16>,
    folder: String,
}
static SPACES: Mutex<Vec<Space>> = Mutex::new(Vec::new());

impl Boundary {
    /// Die Reihenfolge der Kennungen ist egal.
    fn folder(&self) -> String {
        let mut members = self.members.clone();
        members.sort();
        members.dedup();
        let mut hash = Sha256::default();
        self.name.iter().for_each(|unit| hash.add(&unit.to_le_bytes()));
        for member in &members {
            hash.add(&[0, 0]);
            hash.add(member);
        }
        hash.finish()[..16].iter().fold(String::from("NyuRaum-"), |all, byte| format!("{all}{byte:02x}"))
    }
}
/// Heißt das Objekt `Vorsatz\Name`, und dieses Programm hat den Raum offen? Dann liegt es dort.
pub fn inside(name: &[u16]) -> Option<Vec<u16>> {
    let cut = name.iter().position(|&unit| unit == 92)?;
    let spaces = SPACES.lock();
    let space = spaces.iter().find(|space| space.prefix == name[..cut])?;
    Some(space.folder.encode_utf16().chain([45]).chain(name[cut + 1..].iter().copied()).collect())
}
unsafe fn enter(boundary: u64, prefix: *const u16, open: impl FnOnce(Vec<u16>) -> u64) -> u64 {
    if boundary == 0 || prefix.is_null() {
        fail(ERROR_INVALID_PARAMETER);
        return 0;
    }
    let folder = (*(boundary as usize as *const Boundary)).folder();
    let prefix = text::slice(prefix).to_vec();
    let handle = open(folder.encode_utf16().collect());
    if handle != 0 {
        SPACES.lock().push(Space { handle, prefix, folder });
    }
    handle
}

#[bridge::export]
pub unsafe extern "system" fn CreateBoundaryDescriptorW(name: *const u16, _flags: u32) -> u64 {
    let Some(name) = text_w(name).filter(|name| !name.is_empty()) else {
        fail(ERROR_INVALID_PARAMETER);
        return 0;
    };
    Box::into_raw(Box::new(Boundary { name, members: Vec::new() })) as usize as u64
}
#[bridge::export]
pub unsafe extern "system" fn AddSIDToBoundaryDescriptor(boundary: *mut Word, member: *const u8) -> i32 {
    if boundary.is_null() || boundary.read() == 0 || member.is_null() {
        return fail(ERROR_INVALID_PARAMETER);
    }
    // Aufbau, Anzahl der Teile, sechs Byte für die Stelle, dann die Teile
    let size = 8 + 4 * usize::from(member.add(1).read());
    let boundary = &mut *(boundary.read() as usize as *mut Boundary);
    boundary.members.push(core::slice::from_raw_parts(member, size).to_vec());
    1
}
#[bridge::export]
pub unsafe extern "system" fn DeleteBoundaryDescriptor(boundary: u64) {
    if boundary != 0 {
        drop(Box::from_raw(boundary as usize as *mut Boundary));
    }
}
#[bridge::export]
pub unsafe extern "system" fn CreatePrivateNamespaceW(security: u64, boundary: u64, prefix: *const u16) -> u64 {
    enter(boundary, prefix, |name| {
        let handle = named(Some(name), OBJ_OPENIF | sync::inherit(security), |attributes, handle| NtCreateEvent(handle, EVENT_ALL, attributes as u64, 0, 0));
        if handle != 0 && client::last_error() == ERROR_ALREADY_EXISTS {
            NtClose(handle);
            fail(ERROR_ALREADY_EXISTS);
            return 0;
        }
        handle
    })
}
#[bridge::export]
pub unsafe extern "system" fn OpenPrivateNamespaceW(boundary: u64, prefix: *const u16) -> u64 {
    enter(boundary, prefix, |name| {
        let handle = opened(Some(name), 0, EVENT_ALL, |handle, access, attributes| NtOpenEvent(handle, access, attributes));
        if handle == 0 && client::last_error() == 2 {
            fail(3); // Unter Windows ist es ein Ordner, also ERROR_PATH_NOT_FOUND.
        }
        handle
    })
}
/// Was darin schon offen ist, bleibt es. Das Ergebnis ist ein Byte.
#[bridge::export]
pub unsafe extern "system" fn ClosePrivateNamespace(space: u64, _flags: u32) -> u8 {
    let known = {
        let mut spaces = SPACES.lock();
        let at = spaces.iter().position(|one| one.handle == space);
        at.map(|at| spaces.remove(at)).is_some()
    };
    if !known {
        return fail(6) as u8;
    }
    NtClose(space);
    1
}
