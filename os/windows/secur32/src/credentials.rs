// SPDX-License-Identifier: GPL-2.0-or-later
//! Womit sich ein Programm ausweist. Bei uns stehen darin nur die erlaubten Fassungen und wie streng geprüft wird.
use crate::{errors::*, never, package, Book, Handle};
use client::letters::Letters::{self, *};
use nt::Word;
use secure::allowed;

pub struct Credentials {
    /// `SP_PROT_*_CLIENT`
    pub versions: u32,
    /// `SCH_CRED_*`
    pub flags: u32,
    /// Das Programm nannte dieses Verfahren.
    pub package: usize,
}
pub static BOOK: Book<Credentials> = Book::new(0x6372_6564);

const V13: u32 = 0x2000;
const ALL: u32 = 0x2a80;

/// SCHANNEL_CRED
#[repr(C)]
struct Old {
    version: u32,
    count: u32,
    certificates: Word,
    roots: Word,
    mappers: u32,
    mapper_list: Word,
    ciphers: u32,
    cipher_list: Word,
    versions: u32,
    weakest: u32,
    strongest: u32,
    lasts: u32,
    flags: u32,
    format: u32,
}
/// SCH_CREDENTIALS
#[repr(C)]
struct New {
    version: u32,
    format: u32,
    count: u32,
    certificates: Word,
    roots: Word,
    mappers: u32,
    mapper_list: Word,
    lasts: u32,
    flags: u32,
    parameters: u32,
    parameter_list: Word,
}
/// TLS_PARAMETERS
#[repr(C)]
struct Parameters {
    protocols: u32,
    protocol_list: Word,
    disabled: u32,
    rules: u32,
    rule_list: Word,
    flags: u32,
}
/// Liefert Fassungen und Merkmale.
unsafe fn read(data: *const u32) -> Result<(u32, u32), u32> {
    // Wer die alte Form benutzt, kennt TLS 1.3 nicht und kommt mit dessen Nachrichten nach dem Handschlag nicht zurecht.
    let Some(&version) = data.as_ref() else { return Ok((allowed(0) & !V13, 0)) };
    let (versions, flags, count) = match version {
        3 | 4 => {
            let old = &*data.cast::<Old>();
            let wanted = old.versions & ALL & !V13;
            (if old.versions == 0 { allowed(0) & !V13 } else if wanted == 0 { 0 } else { allowed(wanted) }, old.flags, old.count)
        }
        5 => {
            let new = &*data.cast::<New>();
            let disabled = if new.parameters == 0 || new.parameter_list == 0 { 0 } else { (*(new.parameter_list as usize as *const Parameters)).disabled };
            // Bleibt vom Üblichen nichts übrig, will das Programm ausdrücklich etwas Älteres.
            let (usual, rest) = (allowed(0) & !disabled, ALL & !disabled);
            (if usual != 0 { usual } else if rest != 0 { allowed(rest) } else { 0 }, new.flags, new.count)
        }
        _ => return Err(UNKNOWN_CREDENTIALS),
    };
    if count != 0 {
        return Err(UNSUPPORTED); // Ein Ausweis für das Programm. Still weglassen dürfen wir ihn nicht.
    }
    if versions == 0 { Err(NOTHING_IN_COMMON) } else { Ok((versions, flags)) }
}

unsafe fn acquire(letters: Letters, name: *const u8, side: u32, data: *const u32, handle: *mut Handle, expiry: *mut [u32; 2]) -> u32 {
    const CLIENT: u32 = 2;
    let Some(package) = letters.read(name, None).and_then(|name| package::find(&name)) else { return NO_PACKAGE };
    if side != CLIENT {
        return NO_CREDENTIALS;
    }
    match read(data) {
        Ok((versions, flags)) => {
            handle.write(BOOK.add(Credentials { versions, flags, package }));
            never(expiry);
            OK
        }
        Err(code) => code,
    }
}
#[bridge::export]
pub unsafe extern "system" fn AcquireCredentialsHandleW(_user: *const u16, name: *const u16, side: u32, _logon: u64, data: *const u32, _get_key: u64, _argument: u64,
    handle: *mut Handle, expiry: *mut [u32; 2]) -> u32 {
    acquire(W, name.cast(), side, data, handle, expiry)
}
#[bridge::export]
pub unsafe extern "system" fn AcquireCredentialsHandleA(_user: *const u8, name: *const u8, side: u32, _logon: u64, data: *const u32, _get_key: u64, _argument: u64,
    handle: *mut Handle, expiry: *mut [u32; 2]) -> u32 {
    acquire(A, name, side, data, handle, expiry)
}
#[bridge::export]
pub unsafe extern "system" fn FreeCredentialsHandle(handle: *const Handle) -> u32 {
    BOOK.remove(handle)
}
unsafe fn query(handle: *const Handle, what: u32, target: *mut u32) -> u32 {
    const STRENGTHS: u32 = 0x57;
    const VERSIONS: u32 = 0x58;
    let Some(credentials) = BOOK.find(handle) else { return INVALID_HANDLE };
    match what {
        STRENGTHS => {
            target.write(128);
            target.add(1).write(256);
        }
        VERSIONS => target.write(credentials.versions),
        _ => return NO_CREDENTIALS,
    }
    OK
}
#[bridge::export]
pub unsafe extern "system" fn QueryCredentialsAttributesW(handle: *const Handle, what: u32, target: *mut u32) -> u32 {
    query(handle, what, target)
}
#[bridge::export]
pub unsafe extern "system" fn QueryCredentialsAttributesA(handle: *const Handle, what: u32, target: *mut u32) -> u32 {
    query(handle, what, target)
}
