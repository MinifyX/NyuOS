// SPDX-License-Identifier: GPL-2.0-or-later
//! `mpr`: Freigaben auf anderen Rechnern verbinden, trennen und auflisten. Den Verkehr mit ihnen macht der Kernel, siehe `kernel/src/shares.rs`.
//!
//! Hier wird aus dem Namen eines Rechners seine Adresse, und hier stehen die Laufwerke, die nach dem Anmelden wieder da sein sollen. Nach einem
//! Kennwort fragt diese Bibliothek nie selbst.
#![no_std]
#![allow(non_snake_case, clippy::missing_safety_doc, clippy::too_many_arguments)]
extern crate alloc;
mod list;
mod saved;
mod sys;

use alloc::{format, string::{String, ToString}, vec, vec::Vec};
use base::text::{from_ansi, from_utf16, slice, utf16};
use client::{letters::Letters, ntdll::*, set_last_error};
use krypto::Secret;
use nt::{net::SocketAddress, share::*, Status};
use saved::Saved;
use sys::*;

pub const PROVIDER: &str = "Microsoft Windows Network";
const OK: u32 = 0;
const BAD_NETPATH: u32 = 53;
const BAD_NET_NAME: u32 = 67;
const ALREADY_ASSIGNED: u32 = 85;
const INVALID_PARAMETER: u32 = 87;
const NOT_SUPPORTED: u32 = 50;
const MORE_DATA: u32 = 234;
const BAD_DEVICE: u32 = 1200;
const CONNECTION_UNAVAIL: u32 = 1201;
const DEVICE_ALREADY_REMEMBERED: u32 = 1202;
const INVALID_LEVEL: u32 = 124;
const NOT_CONNECTED: u32 = 2250;
const OPEN_FILES: u32 = 2401;
const NO_DRIVE_LEFT: u32 = 85;
/// Nach dem Anmelden wieder verbinden
const UPDATE_PROFILE: u32 = 1;
/// Einen freien Buchstaben nehmen
const REDIRECT: u32 = 0x80;

pub fn wide(text: &str) -> Vec<u16> {
    utf16(text.chars()).chain([0]).collect()
}
/// Ergebnis und letzter Fehler sind hier dasselbe.
fn end(error: u32) -> u32 {
    set_last_error(error);
    error
}
fn error_of(status: Status) -> u32 {
    match status {
        Status::SUCCESS => OK,
        Status::OBJECT_NAME_COLLISION => ALREADY_ASSIGNED,
        Status::OBJECT_NAME_NOT_FOUND => NOT_CONNECTED,
        Status::DEVICE_BUSY => OPEN_FILES,
        status => unsafe { RtlNtStatusToDosError(status) },
    }
}
unsafe fn from_wide(place: *const u16) -> Option<String> {
    (!place.is_null()).then(|| from_utf16(slice(place)).collect())
}
unsafe fn from_narrow(place: *const u8) -> Option<String> {
    (!place.is_null()).then(|| from_ansi(slice(place)).collect())
}
/// `Z:` oder `Z:\`
fn letter_of(name: &str) -> Option<char> {
    let mut chars = name.chars();
    let letter = chars.next().filter(char::is_ascii_alphabetic)?.to_ascii_uppercase();
    matches!(chars.as_str(), ":" | ":\\").then_some(letter)
}
/// Aus `\\server\freigabe\…` Server, Freigabe und der Rest dahinter
fn split(remote: &str) -> Option<(&str, &str, &str)> {
    let rest = remote.strip_prefix("\\\\")?;
    let (server, rest) = rest.split_once('\\').unwrap_or((rest, ""));
    let (share, below) = rest.split_once('\\').unwrap_or((rest, ""));
    (!server.is_empty()).then_some((server, share, below))
}

/// Eine Verbindung, wie der Kernel sie nennt
pub struct Known {
    pub letter: Option<char>,
    pub remote: String,
    pub user: String,
    pub state: u32,
    net: String,
    address: Vec<u8>,
}
/// Fragt, bis der Platz reicht.
pub fn ask(server: &str) -> Result<String, Status> {
    let name: Vec<u16> = server.encode_utf16().collect();
    let mut buffer = vec![0u16; 2048];
    loop {
        let mut needed = 0;
        match unsafe { NyuQueryShares(name.as_ptr(), name.len() as u64, buffer.as_mut_ptr(), 2 * buffer.len() as u32, &mut needed) } {
            Status::SUCCESS => return Ok(String::from_utf16_lossy(&buffer[..needed as usize / 2])),
            // Bis zur nächsten Frage kann etwas dazukommen.
            Status::BUFFER_TOO_SMALL if needed < 1 << 24 => buffer = vec![0; needed as usize],
            status => return Err(status),
        }
    }
}
pub fn known() -> Vec<Known> {
    ask("").unwrap_or_default().lines().filter_map(|line| {
        let mut parts = line.split('|');
        let mut next = || parts.next();
        let (letter, remote, user, state, net, address) = (next()?, next()?, next()?, next()?, next()?, next()?);
        let address = (0..address.len() / 2).filter_map(|at| u8::from_str_radix(address.get(2 * at..2 * at + 2)?, 16).ok()).collect();
        Some(Known { letter: letter.chars().next(), remote: remote.trim_end_matches('\\').to_string(), user: user.into(), state: state.parse().ok()?, net: net.into(), address })
    }).collect()
}
/// Unter welchen Adressen der Rechner zu erreichen ist. Ein Fehler ist es nur, wenn das Programm nicht ins Netz darf, sonst bleibt es leer.
unsafe fn addresses(server: &str) -> Result<Vec<SocketAddress>, u32> {
    WSAStartup(0x202, [0u8; 512].as_mut_ptr());
    let hints = Info { flags: 0, family: 0, kind: 1, protocol: 6, length: 0, name: core::ptr::null(), address: core::ptr::null(), next: core::ptr::null() };
    let mut list = core::ptr::null();
    match GetAddrInfoW(wide(server).as_ptr(), wide("445").as_ptr(), &hints, &mut list) {
        0 => {}
        // WSAEACCES: Die Firewall oder der Benutzer hat abgelehnt.
        10013 => return Err(error_of(Status::ACCESS_DENIED)),
        _ => return Ok(Vec::new()),
    }
    let (mut all, mut next) = (Vec::new(), list);
    while let Some(info) = next.as_ref() {
        let bytes = core::slice::from_raw_parts(info.address, info.length);
        match (info.family, bytes) {
            (2, [_, _, _, _, a, b, c, d, ..]) => all.push(SocketAddress::v4(u32::from_be_bytes([*a, *b, *c, *d]), 445)),
            (23, bytes) if bytes.len() >= 24 => {
                let mut ip = [0; 16];
                ip.copy_from_slice(&bytes[8..24]);
                all.push(SocketAddress { ip, port: 445, zone: 0 });
            }
            _ => {}
        }
        next = info.next;
    }
    FreeAddrInfoW(list);
    all.dedup();
    all.truncate(2); // Jede tote kostet Zeit.
    Ok(all)
}
unsafe fn change(action: u32, letter: Option<char>, address: Option<&SocketAddress>, parts: &[&[u8]]) -> Status {
    // Einmal groß genug, damit beim Wachsen kein Stück vom Kennwort liegen bleibt.
    let mut text: Vec<u16> = Vec::with_capacity(parts.iter().map(|part| part.len() + 1).sum());
    for (at, part) in parts.iter().enumerate() {
        if at != 0 {
            text.push(0);
        }
        text.extend(core::str::from_utf8(part).unwrap_or("").encode_utf16());
    }
    let status = NyuChangeShare(action, letter.map_or(0, u32::from), address.map_or(core::ptr::null(), |address| address), text.as_ptr(), text.len() as u64);
    text.iter_mut().for_each(|unit| core::ptr::write_volatile(unit, 0));
    status
}
/// `DOMÄNE\name` getrennt. `name@domäne` bleibt ganz, so will es der Server.
fn person(user: &str) -> (&str, &str) {
    user.split_once('\\').map_or(("", user), |(domain, user)| (domain, user))
}
fn free_letter() -> Option<char> {
    let used = unsafe { GetLogicalDrives() };
    ('E'..='Z').rev().find(|&letter| used >> (letter as u32 - 65) & 1 == 0)
}
/// Verbindet und liefert den Buchstaben, falls einer gefragt war.
unsafe fn connect(local: Option<&str>, remote: &str, user: Option<&str>, password: Option<Secret>, flags: u32) -> Result<Option<char>, u32> {
    let remote = remote.trim_end_matches('\\');
    let (server, share, below) = split(remote).ok_or(BAD_NET_NAME)?;
    if !below.is_empty() {
        return Err(BAD_NET_NAME);
    }
    let letter = match local.filter(|local| !local.is_empty()) {
        Some(local) => Some(letter_of(local).ok_or(BAD_DEVICE)?),
        None if flags & REDIRECT != 0 => Some(free_letter().ok_or(NO_DRIVE_LEFT)?),
        None => None,
    };
    if letter.is_some() && share.is_empty() {
        return Err(BAD_NET_NAME);
    }
    if let Some(letter) = letter.filter(|_| flags & UPDATE_PROFILE != 0) {
        if saved::find(letter).is_some_and(|old| !old.remote.eq_ignore_ascii_case(remote)) {
            return Err(DEVICE_ALREADY_REMEMBERED);
        }
    }
    let full = user.unwrap_or("");
    let (domain, user) = person(full);
    let secret = password.as_ref().map_or(&[][..], |password| password);
    if secret.contains(&0) || user.contains('\0') || domain.contains('\0') {
        return Err(INVALID_PARAMETER);
    }
    let parts = [server.as_bytes(), share.as_bytes(), user.as_bytes(), domain.as_bytes(), secret];
    let is_known = known().iter().any(|known| split(&known.remote).is_some_and(|(other, ..)| other.to_lowercase() == server.to_lowercase()));
    let status = if is_known || user.is_empty() {
        change(SHARE_CONNECT, letter, None, &parts)
    } else {
        let mut status = Status::BAD_NETWORK_PATH;
        for address in addresses(server)? {
            status = change(SHARE_CONNECT, letter, Some(&address), &parts);
            if !matches!(status, Status::BAD_NETWORK_PATH | Status::NETWORK_UNREACHABLE) {
                break;
            }
        }
        status
    };
    if status != Status::SUCCESS {
        return Err(error_of(status));
    }
    if let Some(letter) = letter.filter(|_| flags & UPDATE_PROFILE != 0) {
        if let Some(found) = known().into_iter().find(|known| known.letter == Some(letter)) {
            let user = if full.is_empty() { found.user } else { full.into() };
            // Verbunden ist es trotzdem, wenn das Merken nicht geht.
            saved::keep(&Saved { letter, remote: remote.into(), user, password, net: found.net, address: found.address });
        }
    }
    Ok(letter)
}
unsafe fn secret_wide(place: *const u16) -> Option<Secret> {
    let units = if place.is_null() { return None } else { slice(place) };
    let mut plain = Vec::with_capacity(3 * units.len());
    from_utf16(units).for_each(|c| plain.extend(c.encode_utf8(&mut [0; 4]).as_bytes()));
    Some(Secret::from(plain))
}
unsafe fn secret_narrow(place: *const u8) -> Option<Secret> {
    let bytes = if place.is_null() { return None } else { slice(place) };
    let mut plain = Vec::with_capacity(3 * bytes.len());
    from_ansi(bytes).for_each(|c| plain.extend(c.encode_utf8(&mut [0; 4]).as_bytes()));
    Some(Secret::from(plain))
}
fn result(done: Result<Option<char>, u32>) -> u32 {
    end(done.err().unwrap_or(OK))
}
const NOT_DISKS: u32 = 2; // RESOURCETYPE_PRINT

#[bridge::export]
pub unsafe extern "system" fn WNetAddConnection2W(resource: *const Resource<u16>, password: *const u16, user: *const u16, flags: u32) -> u32 {
    let Some(resource) = resource.as_ref() else { return end(INVALID_PARAMETER) };
    let Some(remote) = from_wide(resource.remote) else { return end(BAD_NET_NAME) };
    if resource.kind == NOT_DISKS {
        return end(NOT_SUPPORTED);
    }
    result(connect(from_wide(resource.local).as_deref(), &remote, from_wide(user).as_deref(), secret_wide(password), flags))
}
#[bridge::export]
pub unsafe extern "system" fn WNetAddConnection2A(resource: *const Resource<u8>, password: *const u8, user: *const u8, flags: u32) -> u32 {
    let Some(resource) = resource.as_ref() else { return end(INVALID_PARAMETER) };
    let Some(remote) = from_narrow(resource.remote) else { return end(BAD_NET_NAME) };
    if resource.kind == NOT_DISKS {
        return end(NOT_SUPPORTED);
    }
    result(connect(from_narrow(resource.local).as_deref(), &remote, from_narrow(user).as_deref(), secret_narrow(password), flags))
}
/// `window` wäre der Besitzer eines Fensters, das nach dem Kennwort fragt. Das gibt es hier nicht.
#[bridge::export]
pub unsafe extern "system" fn WNetAddConnection3W(_window: u64, resource: *const Resource<u16>, password: *const u16, user: *const u16, flags: u32) -> u32 {
    WNetAddConnection2W(resource, password, user, flags)
}
#[bridge::export]
pub unsafe extern "system" fn WNetAddConnection3A(_window: u64, resource: *const Resource<u8>, password: *const u8, user: *const u8, flags: u32) -> u32 {
    WNetAddConnection2A(resource, password, user, flags)
}
#[bridge::export]
pub unsafe extern "system" fn WNetAddConnectionW(remote: *const u16, password: *const u16, local: *const u16) -> u32 {
    let Some(remote) = from_wide(remote) else { return end(BAD_NET_NAME) };
    result(connect(from_wide(local).as_deref(), &remote, None, secret_wide(password), UPDATE_PROFILE))
}
#[bridge::export]
pub unsafe extern "system" fn WNetAddConnectionA(remote: *const u8, password: *const u8, local: *const u8) -> u32 {
    let Some(remote) = from_narrow(remote) else { return end(BAD_NET_NAME) };
    result(connect(from_narrow(local).as_deref(), &remote, None, secret_narrow(password), UPDATE_PROFILE))
}
/// Verbindet und nennt danach, worüber es geht: das Laufwerk oder die Freigabe selbst.
#[bridge::export]
pub unsafe extern "system" fn WNetUseConnectionW(_window: u64, resource: *const Resource<u16>, password: *const u16, user: *const u16, flags: u32,
    access: *mut u16, size: *mut u32, how: *mut u32) -> u32 {
    let Some(resource) = resource.as_ref() else { return end(INVALID_PARAMETER) };
    let Some(remote) = from_wide(resource.remote) else { return end(BAD_NET_NAME) };
    let letter = match connect(from_wide(resource.local).as_deref(), &remote, from_wide(user).as_deref(), secret_wide(password), flags) {
        Ok(letter) => letter,
        Err(error) => return end(error),
    };
    if !how.is_null() {
        how.write(if letter.is_some() { REDIRECT } else { 0 }); // CONNECT_LOCALDRIVE wäre dasselbe wie CONNECT_REDIRECT
    }
    if access.is_null() || size.is_null() {
        return end(OK);
    }
    end(give(Letters::W, &letter.map_or(remote, |letter| format!("{letter}:")), access.cast(), size))
}

/// Legt einen Text samt Null ab. `size` zählt Zeichen und nennt danach, wie viele es sein müssten.
unsafe fn give(letters: Letters, text: &str, buffer: *mut u8, size: *mut u32) -> u32 {
    let bytes = letters.bytes(text);
    let needed = (bytes.len() / letters.size()) as u32;
    if size.is_null() {
        return INVALID_PARAMETER;
    }
    if size.read() < needed || buffer.is_null() {
        size.write(needed);
        return MORE_DATA;
    }
    core::ptr::copy_nonoverlapping(bytes.as_ptr(), buffer, bytes.len());
    OK
}

unsafe fn cancel(name: Option<String>, flags: u32, force: i32) -> u32 {
    let Some(name) = name else { return INVALID_PARAMETER };
    let action = SHARE_LEAVE | if force != 0 { SHARE_FORCE } else { 0 };
    if let Some(letter) = letter_of(&name) {
        let status = change(action, Some(letter), None, &[]);
        let forgot = flags & UPDATE_PROFILE != 0 && status != Status::DEVICE_BUSY && saved::forget(letter);
        return if forgot && status == Status::OBJECT_NAME_NOT_FOUND { OK } else { error_of(status) };
    }
    match split(name.trim_end_matches('\\')) {
        Some((server, share, "")) => error_of(change(action, None, None, &[server.as_bytes(), share.as_bytes()])),
        _ => NOT_CONNECTED,
    }
}
#[bridge::export]
pub unsafe extern "system" fn WNetCancelConnection2W(name: *const u16, flags: u32, force: i32) -> u32 {
    end(cancel(from_wide(name), flags, force))
}
#[bridge::export]
pub unsafe extern "system" fn WNetCancelConnection2A(name: *const u8, flags: u32, force: i32) -> u32 {
    end(cancel(from_narrow(name), flags, force))
}
#[bridge::export]
pub unsafe extern "system" fn WNetCancelConnectionW(name: *const u16, force: i32) -> u32 {
    end(cancel(from_wide(name), UPDATE_PROFILE, force))
}
#[bridge::export]
pub unsafe extern "system" fn WNetCancelConnectionA(name: *const u8, force: i32) -> u32 {
    end(cancel(from_narrow(name), UPDATE_PROFILE, force))
}

/// Die Freigabe hinter einem Laufwerk. Ist es nur gemerkt und nicht verbunden, sagt der Fehler das.
unsafe fn behind(local: Option<String>, letters: Letters, buffer: *mut u8, size: *mut u32) -> u32 {
    let Some(letter) = local.as_deref().and_then(letter_of) else { return BAD_DEVICE };
    if let Some(found) = known().into_iter().find(|known| known.letter == Some(letter)) {
        return give(letters, &found.remote, buffer, size);
    }
    match saved::find(letter) {
        Some(found) => match give(letters, &found.remote, buffer, size) {
            OK => CONNECTION_UNAVAIL,
            error => error,
        },
        None => NOT_CONNECTED,
    }
}
#[bridge::export]
pub unsafe extern "system" fn WNetGetConnectionW(local: *const u16, remote: *mut u16, size: *mut u32) -> u32 {
    end(behind(from_wide(local), Letters::W, remote.cast(), size))
}
#[bridge::export]
pub unsafe extern "system" fn WNetGetConnectionA(local: *const u8, remote: *mut u8, size: *mut u32) -> u32 {
    end(behind(from_narrow(local), Letters::A, remote, size))
}
unsafe fn user_at(name: Option<String>, letters: Letters, buffer: *mut u8, size: *mut u32) -> u32 {
    let Some(name) = name.filter(|name| !name.is_empty()) else {
        // Ohne Namen ist der Benutzer dieses Rechners gemeint.
        let mut own = [0u16; 257];
        let length = client::kernel32::GetEnvironmentVariableW(wide("USERNAME").as_ptr(), own.as_mut_ptr(), 257) as usize;
        return give(letters, &String::from_utf16_lossy(&own[..length.min(256)]), buffer, size);
    };
    let (letter, name) = (letter_of(&name), name.trim_end_matches('\\').to_lowercase());
    match known().into_iter().find(|known| if letter.is_some() { known.letter == letter } else { known.remote.to_lowercase() == name }) {
        Some(found) => give(letters, &found.user, buffer, size),
        None => NOT_CONNECTED,
    }
}
#[bridge::export]
pub unsafe extern "system" fn WNetGetUserW(name: *const u16, user: *mut u16, size: *mut u32) -> u32 {
    end(user_at(from_wide(name), Letters::W, user.cast(), size))
}
#[bridge::export]
pub unsafe extern "system" fn WNetGetUserA(name: *const u8, user: *mut u8, size: *mut u32) -> u32 {
    end(user_at(from_narrow(name), Letters::A, user, size))
}
/// Aus `Z:\Ordner` wird `\\server\freigabe\Ordner`. Stufe 1 nennt nur das, Stufe 2 auch die Freigabe und den Rest. Vorne stehen Zeiger, dahinter
/// die Texte.
unsafe fn universal(path: Option<String>, level: u32, letters: Letters, buffer: *mut u8, size: *mut u32) -> u32 {
    let Some(path) = path.filter(|_| !size.is_null()) else { return INVALID_PARAMETER };
    if !matches!(level, 1 | 2) {
        return INVALID_LEVEL;
    }
    let Some(letter) = path.get(..2).and_then(letter_of) else { return BAD_DEVICE };
    let Some(found) = known().into_iter().find(|known| known.letter == Some(letter)) else { return NOT_CONNECTED };
    let rest = &path[2..];
    let all = [format!("{}{rest}", found.remote), found.remote, rest.to_string()].map(|text| letters.bytes(&text));
    let texts = if level == 1 { &all[..1] } else { &all[..] };
    let needed = (texts.len() * size_of::<usize>() + texts.iter().map(Vec::len).sum::<usize>()) as u32;
    if size.read() < needed || buffer.is_null() {
        size.write(needed);
        return MORE_DATA;
    }
    let mut at = texts.len() * size_of::<usize>();
    for (index, text) in texts.iter().enumerate() {
        core::ptr::copy_nonoverlapping(text.as_ptr(), buffer.add(at), text.len());
        buffer.cast::<usize>().add(index).write_unaligned(buffer as usize + at);
        at += text.len();
    }
    OK
}
#[bridge::export]
pub unsafe extern "system" fn WNetGetUniversalNameW(path: *const u16, level: u32, buffer: *mut u8, size: *mut u32) -> u32 {
    end(universal(from_wide(path), level, Letters::W, buffer, size))
}
#[bridge::export]
pub unsafe extern "system" fn WNetGetUniversalNameA(path: *const u8, level: u32, buffer: *mut u8, size: *mut u32) -> u32 {
    end(universal(from_narrow(path), level, Letters::A, buffer, size))
}
#[bridge::export]
pub unsafe extern "system" fn WNetGetProviderNameW(_kind: u32, name: *mut u16, size: *mut u32) -> u32 {
    end(give(Letters::W, PROVIDER, name.cast(), size))
}
/// Eigene Fehler eines Anbieters gibt es nicht, alle stehen schon in `GetLastError`.
#[bridge::export]
pub unsafe extern "system" fn WNetGetLastErrorW(error: *mut u32, text: *mut u16, text_size: u32, name: *mut u16, name_size: u32) -> u32 {
    if error.is_null() {
        return INVALID_PARAMETER;
    }
    error.write(0);
    for (place, size) in [(text, text_size), (name, name_size)] {
        if !place.is_null() && size > 0 {
            place.write(0);
        }
    }
    OK
}
/// Trägt gemerkte Laufwerke wieder ein, ohne Namen alle. Verbunden wird erst beim ersten Zugriff, und nur im selben Netz wie damals.
#[bridge::export]
pub unsafe extern "system" fn WNetRestoreConnectionW(_window: u64, local: *const u16) -> u32 {
    let only = match from_wide(local) {
        Some(local) => match letter_of(&local) {
            None => return end(BAD_DEVICE),
            letter => letter,
        },
        None => None,
    };
    let mut all: Vec<Saved> = saved::all().into_iter().filter(|saved| only.is_none_or(|only| only == saved.letter)).collect();
    if all.is_empty() {
        return end(if only.is_some() { NOT_CONNECTED } else { OK });
    }
    // Hat eines kein eigenes Kennwort, gilt für den Server das eines anderen. Das muss vorher dran sein.
    all.sort_by_key(|saved| saved.password.is_none());
    let mut last = OK;
    for saved in all {
        let Some((server, share, _)) = split(&saved.remote) else { continue };
        let Ok(ip) = <[u8; 16]>::try_from(&saved.address[..]) else { continue };
        let (domain, user) = person(&saved.user);
        let user = if saved.password.is_some() { user } else { "" };
        let secret = saved.password.as_ref().map_or(&[][..], |password| password);
        let parts = [server.as_bytes(), share.as_bytes(), user.as_bytes(), domain.as_bytes(), secret, saved.net.as_bytes()];
        match error_of(change(SHARE_REMEMBER, Some(saved.letter), Some(&SocketAddress { ip, port: 445, zone: 0 }), &parts)) {
            OK | ALREADY_ASSIGNED => {}
            error => last = error,
        }
    }
    end(last)
}
macro_rules! refuse {
    ($($name:ident($words:literal))*) => { $(
        #[bridge::export]
        pub extern "system" fn $name(_: nt::Values<$words>) -> u32 {
            end(NOT_SUPPORTED)
        }
    )* };
}
// Eigene Fenster dafür zeigt nur „Dateien“.
refuse! { WNetConnectionDialog(2) WNetConnectionDialog1W(1) WNetConnectionDialog1A(1) WNetDisconnectDialog(2) WNetDisconnectDialog1W(1) WNetDisconnectDialog1A(1)
    WNetGetNetworkInformationW(2) WNetGetNetworkInformationA(2) WNetGetResourceParentW(3) WNetGetResourceParentA(3) }
