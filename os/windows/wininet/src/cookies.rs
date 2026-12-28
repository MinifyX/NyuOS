// SPDX-License-Identifier: GPL-2.0-or-later
//! Kekse, die das Programm selbst liest und setzt. Sie gelten für alle seine Sitzungen, aber nur, solange es läuft: Auf die Platte schreiben wir keine.
use crate::{errors::*, sys, sys::{Letters, Letters::*}, yes};
use alloc::format;
use client::Mutex;
use core::ptr::null;
use http::{cookies::Jar, uri, url::Target};

pub static JAR: Mutex<Jar> = Mutex::new(Jar::oldest_first());
const HIDDEN: u32 = 0x2000;

fn place(url: &str) -> Result<Target, u32> {
    let parts = uri::split(url).map_err(|_| UNRECOGNIZED_SCHEME)?;
    if !matches!(parts.kind, 3 | 4) {
        return Err(INVALID_PARAMETER);
    }
    Target::read(url).ok_or(INVALID_PARAMETER)
}
unsafe fn set(letters: Letters, url: *const u8, name: *const u8, data: *const u8, flags: u32) -> Result<(), u32> {
    let place = place(&letters.read(url, None).ok_or(INVALID_PARAMETER)?)?;
    let data = letters.read(data, None).ok_or(INVALID_PARAMETER)?;
    let line = match letters.read(name, None) {
        Some(name) => format!("{name}={data}"),
        None => data,
    };
    let is_hidden = line.split(';').skip(1).any(|part| part.trim().eq_ignore_ascii_case("httponly"));
    if is_hidden && flags & HIDDEN == 0 {
        return Err(INVALID_OPERATION);
    }
    if JAR.lock().take(&place, &line, sys::now()) { Ok(()) } else { Err(INVALID_PARAMETER) }
}
unsafe fn get(letters: Letters, url: *const u8, name: *const u8, buffer: *mut u8, length: *mut u32, flags: u32) -> Result<(), u32> {
    let place = place(&letters.read(url, None).ok_or(INVALID_PARAMETER)?)?;
    if length.is_null() {
        return Err(INVALID_PARAMETER);
    }
    let name = letters.read(name, None);
    let found = JAR.lock().show(&place, sys::now(), name.as_deref(), flags & HIDDEN != 0).ok_or(NO_MORE_ITEMS)?;
    // Der Platz zählt in Zeichen, was fehlt, in Bytes. So macht es Windows.
    let (bytes, fits) = letters.write(&found, buffer, length.read() as usize * letters.size());
    length.write(if fits { bytes / letters.size() as u32 } else { bytes });
    if fits || buffer.is_null() { Ok(()) } else { Err(INSUFFICIENT_BUFFER) }
}
#[bridge::export]
pub unsafe extern "system" fn InternetSetCookieA(url: *const u8, name: *const u8, data: *const u8) -> i32 {
    yes(set(A, url, name, data, 0))
}
#[bridge::export]
pub unsafe extern "system" fn InternetSetCookieW(url: *const u16, name: *const u16, data: *const u16) -> i32 {
    yes(set(W, url.cast(), name.cast(), data.cast(), 0))
}
/// Liefert `COOKIE_STATE_ACCEPT` oder 0.
fn state(result: Result<(), u32>) -> u32 {
    yes(result) as u32
}
#[bridge::export]
pub unsafe extern "system" fn InternetSetCookieExA(url: *const u8, name: *const u8, data: *const u8, flags: u32, _reserved: u64) -> u32 {
    state(set(A, url, name, data, flags))
}
#[bridge::export]
pub unsafe extern "system" fn InternetSetCookieExW(url: *const u16, name: *const u16, data: *const u16, flags: u32, _reserved: u64) -> u32 {
    state(set(W, url.cast(), name.cast(), data.cast(), flags))
}
#[bridge::export]
pub unsafe extern "system" fn InternetGetCookieA(url: *const u8, _name: *const u8, buffer: *mut u8, length: *mut u32) -> i32 {
    yes(get(A, url, null(), buffer, length, 0))
}
#[bridge::export]
pub unsafe extern "system" fn InternetGetCookieW(url: *const u16, _name: *const u16, buffer: *mut u16, length: *mut u32) -> i32 {
    yes(get(W, url.cast(), null(), buffer.cast(), length, 0))
}
#[bridge::export]
pub unsafe extern "system" fn InternetGetCookieExA(url: *const u8, name: *const u8, buffer: *mut u8, length: *mut u32, flags: u32, _reserved: u64) -> i32 {
    yes(get(A, url, name, buffer, length, flags))
}
#[bridge::export]
pub unsafe extern "system" fn InternetGetCookieExW(url: *const u16, name: *const u16, buffer: *mut u16, length: *mut u32, flags: u32, _reserved: u64) -> i32 {
    yes(get(W, url.cast(), name.cast(), buffer.cast(), length, flags))
}
