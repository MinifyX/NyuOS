// SPDX-License-Identifier: GPL-2.0-or-later
//! Winsock für IPv4 und IPv6 mit TCP und UDP. Der Kernel wartet nie von selbst, das Warten steht hier. Ob ein Programm nach außen darf,
//! entscheidet er zusammen mit dem Benutzer, ein Nein kommt als `WSAEACCES` an.
//!
//! Rohe Pakete und Rundrufe gibt es nicht, sie werden abgelehnt. Was ein Programm fest einbindet,
//! ist trotzdem da, sonst würde es gar nicht erst starten.
#![no_std]
#![allow(non_snake_case, clippy::missing_safety_doc, clippy::too_many_arguments)]
extern crate alloc;

mod events;
mod extra;
mod names;
mod overlapped;
mod protocols;
mod socket;

use alloc::{format, vec::Vec};
use base::text::slice;
use client::{last_error, set_last_error};
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};
use nt::Status;

const ACCESS: u32 = 10013;
const FAULT: u32 = 10014;
const INVALID: u32 = 10022;
const WOULD_BLOCK: u32 = 10035;
const ALREADY: u32 = 10037;
const NOT_A_SOCKET: u32 = 10038;
const MESSAGE_SIZE: u32 = 10040;
/// Merkmal: Das Paket war größer.
const PARTIAL: u32 = 0x8000;
const PROTOCOL_TYPE: u32 = 10041;
const NO_PROTOCOL_OPTION: u32 = 10042;
const PROTOCOL_NOT_SUPPORTED: u32 = 10043;
const SOCKET_NOT_SUPPORTED: u32 = 10044;
const NOT_SUPPORTED: u32 = 10045;
const FAMILY_NOT_SUPPORTED: u32 = 10047;
const ADDRESS_NOT_AVAILABLE: u32 = 10049;
const NET_DOWN: u32 = 10050;
const TIMED_OUT: u32 = 10060;
const NOT_SUPPORTED_VERSION: u32 = 10092;
const NOT_STARTED: u32 = 10093;
const HOST_NOT_FOUND: u32 = 11001;
const TRY_AGAIN: u32 = 11002;
const NO_RECOVERY: u32 = 11003;
const NO_DATA: u32 = 11004;

type Result<T> = core::result::Result<T, u32>;

/// Fehler des Kernels mit den Nummern von Winsock
fn error_of(status: Status) -> u32 {
    match status {
        Status::DEVICE_NOT_READY => WOULD_BLOCK,
        Status::ACCESS_DENIED => ACCESS,
        Status::ACCESS_VIOLATION => FAULT,
        Status::INVALID_HANDLE | Status::OBJECT_TYPE_MISMATCH => NOT_A_SOCKET,
        Status::INVALID_BUFFER_SIZE => MESSAGE_SIZE,
        Status::ADDRESS_ALREADY_EXISTS => 10048,
        Status::NETWORK_UNREACHABLE => 10051,
        Status::CONNECTION_RESET => 10054,
        Status::INSUFFICIENT_RESOURCES | Status::NO_MEMORY => 10055,
        Status::CONNECTION_ACTIVE => 10056,
        Status::CONNECTION_INVALID => 10057,
        Status::GRACEFUL_DISCONNECT => 10058,
        Status::IO_TIMEOUT => TIMED_OUT,
        Status::CONNECTION_REFUSED => 10061,
        Status::BUFFER_OVERFLOW => MESSAGE_SIZE,
        Status::CANCELLED => 995,
        Status::END_OF_FILE => 38,
        _ => INVALID,
    }
}
fn check(status: Status) -> Result<()> {
    if status.0 >= 0x8000_0000 { Err(error_of(status)) } else { Ok(()) }
}
/// Ergebnis für Funktionen, die 1 oder 0 liefern
fn yes(result: Result<()>) -> i32 {
    result.map_or_else(|error| { set_last_error(error); 0 }, |()| 1)
}
/// Ergebnis für Funktionen, die 0 oder -1 liefern
fn answer(result: Result<()>) -> i32 {
    count(result.map(|()| 0))
}
fn count(result: Result<i32>) -> i32 {
    result.unwrap_or_else(|error| {
        set_last_error(error);
        -1
    })
}
fn handle(result: Result<u64>) -> u64 {
    result.unwrap_or_else(|error| {
        set_last_error(error);
        u64::MAX
    })
}

/// So oft läuft `WSAStartup`, ohne dass `WSACleanup` folgte.
static STARTED: AtomicU32 = AtomicU32::new(0);
/// WSADATA
#[bridge::export]
pub unsafe extern "system" fn WSAStartup(version: u16, data: *mut u8) -> u32 {
    if data.is_null() {
        return FAULT;
    }
    if version as u8 == 0 {
        return NOT_SUPPORTED_VERSION;
    }
    // Neuer als 2.2 gibt es nicht.
    let (major, minor) = (version as u8, (version >> 8) as u8);
    let used = if (major, minor) > (2, 2) { 0x202 } else { version };
    // Mit 32 Bit stehen die Texte gleich hinter den Fassungen, mit 64 Bit hinter den Zahlen und dem Zeiger.
    let (length, texts) = if size_of::<nt::Word>() == 8 { (408, 16) } else { (400, 4) };
    data.write_bytes(0, length);
    data.cast::<[u16; 2]>().write_unaligned([used, 0x202]);
    core::ptr::copy_nonoverlapping(b"WinSock 2.0".as_ptr(), data.add(texts), 11);
    core::ptr::copy_nonoverlapping(b"Running".as_ptr(), data.add(texts + 257), 7);
    STARTED.fetch_add(1, Relaxed);
    0
}
#[bridge::export]
pub extern "system" fn WSACleanup() -> i32 {
    answer(STARTED.try_update(Relaxed, Relaxed, |count| count.checked_sub(1)).map(drop).map_err(|_| NOT_STARTED))
}
#[bridge::export]
pub extern "system" fn WSAGetLastError() -> u32 {
    last_error()
}
#[bridge::export]
pub extern "system" fn WSASetLastError(error: u32) {
    set_last_error(error);
}

#[bridge::export]
pub unsafe extern "system" fn __WSAFDIsSet(s: u64, set: *const nt::Word) -> i32 {
    let count = set.cast::<u32>().read() as usize;
    // Programme dürfen mehr Platz als die üblichen 64 anlegen.
    (0..count).any(|i| set.add(1 + i).read() == s as nt::Word).into()
}
#[bridge::export]
pub unsafe extern "system" fn gethostname(buffer: *mut u8, size: i32) -> i32 {
    let name = names::own_name() + "\0";
    if buffer.is_null() || (size as isize) < name.len() as isize {
        set_last_error(FAULT);
        return -1;
    }
    core::ptr::copy_nonoverlapping(name.as_ptr(), buffer, name.len());
    0
}
#[bridge::export]
pub extern "system" fn htons(value: u16) -> u16 {
    value.to_be()
}
#[bridge::export]
pub extern "system" fn ntohs(value: u16) -> u16 {
    u16::from_be(value)
}
#[bridge::export]
pub extern "system" fn htonl(value: u32) -> u32 {
    value.to_be()
}
#[bridge::export]
pub extern "system" fn ntohl(value: u32) -> u32 {
    u32::from_be(value)
}

fn number(text: &[u8]) -> Option<u32> {
    let (digits, base) = match text {
        [b'0', b'x' | b'X', rest @ ..] => (rest, 16),
        [b'0', rest @ ..] if !rest.is_empty() => (rest, 8),
        _ => (text, 10),
    };
    if digits.is_empty() || !digits[0].is_ascii_hexdigit() {
        return None; // auch kein Vorzeichen
    }
    u32::from_str_radix(core::str::from_utf8(digits).ok()?, base).ok()
}
/// Ein bis vier Teile, der letzte füllt den Rest der Adresse.
fn address(text: &[u8]) -> Option<u32> {
    let parts = text.split(|&c| c == b'.').map(number).collect::<Option<Vec<u32>>>()?;
    let (&last, first) = parts.split_last()?;
    if first.len() > 3 || first.iter().any(|&part| part > 255) || u64::from(last) >= 1 << (32 - 8 * first.len()) {
        return None;
    }
    Some(first.iter().enumerate().fold(last, |all, (i, part)| all | part << (24 - 8 * i)))
}
#[bridge::export]
pub unsafe extern "system" fn inet_addr(text: *const u8) -> u32 {
    address(slice(text)).map_or(u32::MAX, u32::to_be)
}
unsafe fn swapped<T>(value: T, target: *mut T) -> i32 {
    if target.is_null() {
        return answer(Err(FAULT));
    }
    target.write_unaligned(value);
    0
}
#[bridge::export]
pub unsafe extern "system" fn WSAHtonl(s: u64, value: u32, target: *mut u32) -> i32 {
    socket::info(s).map_or_else(|error| answer(Err(error)), |_| swapped(value.to_be(), target))
}
#[bridge::export]
pub unsafe extern "system" fn WSANtohl(s: u64, value: u32, target: *mut u32) -> i32 {
    WSAHtonl(s, value, target)
}
#[bridge::export]
pub unsafe extern "system" fn WSAHtons(s: u64, value: u16, target: *mut u16) -> i32 {
    socket::info(s).map_or_else(|error| answer(Err(error)), |_| swapped(value.to_be(), target))
}
#[bridge::export]
pub unsafe extern "system" fn WSANtohs(s: u64, value: u16, target: *mut u16) -> i32 {
    WSAHtons(s, value, target)
}

/// Gibt es hier nicht: Ergebnis bei einem Fehler, dann die Funktionen
macro_rules! missing {
    ($($result:expr, $kind:ty: $($name:ident($words:literal))*;)*) => {$($(
        #[bridge::export]
        pub extern "system" fn $name(_: nt::Values<$words>) -> $kind {
            set_last_error(NOT_SUPPORTED);
            $result
        }
    )*)*};
}
missing! {
    -1, i32: WSADuplicateSocketA(3) WSADuplicateSocketW(3) WSACancelAsyncRequest(1)
        WSACancelBlockingCall(0) WSAUnhookBlockingHook(0)
        // mswsock: die alte Suche nach Diensten
        EnumProtocolsA(3) EnumProtocolsW(3) GetAddressByNameA(10) GetAddressByNameW(10) GetNameByTypeA(3) GetNameByTypeW(3) GetTypeByNameA(2) GetTypeByNameW(2)
        GetServiceA(7) GetServiceW(7) SetServiceA(6) SetServiceW(6);
    NOT_SUPPORTED, u32: GetAddrInfoExW(10) GetAddrInfoExA(10) GetAddrInfoExCancel(1) GetAddrInfoExOverlappedResult(1);
    0, u64: WSASetBlockingHook(1) WSAAsyncGetHostByAddr(7) WSAAsyncGetHostByName(5) WSAAsyncGetProtoByNumber(5)
        WSAAsyncGetProtoByName(5) WSAAsyncGetServByPort(6) WSAAsyncGetServByName(6);
}
/// `GetAddrInfoExW` liefert nie eine Liste, also ist auch nichts freizugeben.
#[bridge::export]
pub extern "system" fn FreeAddrInfoExW(_list: u64) {}
#[bridge::export]
pub extern "system" fn WSAIsBlocking() -> i32 {
    0
}
