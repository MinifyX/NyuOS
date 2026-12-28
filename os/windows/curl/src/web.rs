// SPDX-License-Identifier: GPL-2.0-or-later
//! Anfragen über WinHTTP, mit Rust-Typen davor
use crate::sys::{last_error, wide};
use alloc::{string::String, vec, vec::Vec};
use core::{ptr::{null, null_mut}, sync::atomic::{AtomicU32, Ordering::Relaxed}};

#[bridge::import]
#[link(name = "winhttp", kind = "raw-dylib")]
extern "system" {
    fn WinHttpOpen(agent: *const u16, access: u32, proxy: *const u16, bypass: *const u16, flags: u32) -> u64;
    fn WinHttpConnect(session: u64, host: *const u16, port: u16, reserved: u32) -> u64;
    fn WinHttpOpenRequest(connect: u64, method: *const u16, path: *const u16, version: *const u16, referrer: *const u16, accept: *const nt::Word, flags: u32) -> u64;
    fn WinHttpCloseHandle(handle: u64) -> i32;
    fn WinHttpSetOption(handle: u64, option: u32, buffer: *const u8, length: u32) -> i32;
    fn WinHttpQueryOption(handle: u64, option: u32, buffer: *mut u8, length: *mut u32) -> i32;
    fn WinHttpSetTimeouts(handle: u64, resolve: i32, connect: i32, send: i32, receive: i32) -> i32;
    fn WinHttpSetStatusCallback(handle: u64, callback: u64, filter: u32, reserved: u64) -> u64;
    fn WinHttpAddRequestHeaders(request: u64, headers: *const u16, length: u32, flags: u32) -> i32;
    fn WinHttpSendRequest(request: u64, headers: *const u16, length: u32, optional: *const u8, optional_length: u32, total: u32, context: u64) -> i32;
    fn WinHttpReceiveResponse(request: u64, reserved: u64) -> i32;
    fn WinHttpQueryHeaders(request: u64, level: u32, name: *const u16, buffer: *mut u8, length: *mut u32, index: *mut u32) -> i32;
    fn WinHttpQueryDataAvailable(request: u64, count: *mut u32) -> i32;
    fn WinHttpReadData(request: u64, buffer: *mut u8, length: u32, count: *mut u32) -> i32;
}

pub struct Handle(u64);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { WinHttpCloseHandle(self.0) };
    }
}
fn made(handle: u64) -> Result<Handle, u32> {
    if handle == 0 { Err(last_error()) } else { Ok(Handle(handle)) }
}
fn did(result: i32) -> Result<(), u32> {
    if result == 0 { Err(last_error()) } else { Ok(()) }
}
/// Mängel am Zertifikat, `WINHTTP_CALLBACK_STATUS_FLAG_*`
pub static FAULTS: AtomicU32 = AtomicU32::new(0);
const INSECURE: u32 = 0x1_0000;
#[bridge::callback]
unsafe extern "system" fn insecure(_handle: u64, _context: u64, _status: u32, about: *const u32, _length: u32) {
    FAULTS.store(about.read(), Relaxed);
}

impl Handle {
    pub fn session(agent: &str, proxy: Option<&str>) -> Result<Handle, u32> {
        let proxy = proxy.map(wide);
        const NAMED: u32 = 3;
        const NONE: u32 = 1;
        let session = made(unsafe { WinHttpOpen(wide(agent).as_ptr(), if proxy.is_some() { NAMED } else { NONE }, proxy.as_ref().map_or(null(), |proxy| proxy.as_ptr()), null(), 0) })?;
        unsafe { WinHttpSetStatusCallback(session.0, insecure as *const () as u64, INSECURE, 0) };
        Ok(session)
    }
    pub fn connect(&self, host: &str, port: u16) -> Result<Handle, u32> {
        made(unsafe { WinHttpConnect(self.0, wide(host).as_ptr(), port, 0) })
    }
    pub fn request(&self, method: &str, path: &str, version: &str, secure: bool) -> Result<Handle, u32> {
        const SECURE: u32 = 0x80_0000;
        made(unsafe { WinHttpOpenRequest(self.0, wide(method).as_ptr(), wide(path).as_ptr(), wide(version).as_ptr(), null(), null(), if secure { SECURE } else { 0 }) })
    }
    pub fn set(&self, option: u32, value: u32) -> Result<(), u32> {
        did(unsafe { WinHttpSetOption(self.0, option, (&raw const value).cast(), 4) })
    }
    pub fn set_text(&self, option: u32, text: &str) -> Result<(), u32> {
        let text = wide(text);
        did(unsafe { WinHttpSetOption(self.0, option, text.as_ptr().cast(), text.len() as u32 - 1) })
    }
    /// Millisekunden zum Verbinden und zum Warten auf Antwort
    pub fn set_times(&self, connect: i32, answer: i32) -> Result<(), u32> {
        did(unsafe { WinHttpSetTimeouts(self.0, 0, connect, answer, answer) })?;
        const ANSWER: u32 = 7;
        self.set(ANSWER, answer as u32)
    }
    pub fn add(&self, line: &str) -> Result<(), u32> {
        const ADD: u32 = 0x2000_0000;
        const REPLACE: u32 = 0x8000_0000;
        did(unsafe { WinHttpAddRequestHeaders(self.0, wide(line).as_ptr(), u32::MAX, ADD | REPLACE) })
    }
    pub fn send(&self, data: &[u8]) -> Result<(), u32> {
        did(unsafe { WinHttpSendRequest(self.0, null(), 0, data.as_ptr(), data.len() as u32, data.len() as u32, 0) })?;
        did(unsafe { WinHttpReceiveResponse(self.0, 0) })
    }
    fn text(&self, read: impl Fn(*mut u8, *mut u32) -> i32) -> Option<String> {
        let mut size = 0;
        read(null_mut(), &mut size);
        let mut text = vec![0u16; size as usize / 2 + 1];
        (read(text.as_mut_ptr().cast(), &mut size) != 0).then(|| String::from_utf16_lossy(&text[..size as usize / 2]))
    }
    /// Eine Angabe aus der Antwort, `WINHTTP_QUERY_*`
    pub fn header(&self, which: u32) -> Option<String> {
        self.text(|buffer, size| unsafe { WinHttpQueryHeaders(self.0, which, null(), buffer, size, null_mut()) })
    }
    /// Die Adresse nach allen Umleitungen
    pub fn url(&self) -> Option<String> {
        const URL: u32 = 34;
        self.text(|buffer, size| unsafe { WinHttpQueryOption(self.0, URL, buffer, size) })
    }
    /// Das nächste Stück der Antwort, leer am Ende
    pub fn read(&self, buffer: &mut Vec<u8>) -> Result<(), u32> {
        let mut count = 0;
        did(unsafe { WinHttpQueryDataAvailable(self.0, &mut count) })?;
        buffer.resize(count.min(1 << 20) as usize, 0);
        if count > 0 {
            did(unsafe { WinHttpReadData(self.0, buffer.as_mut_ptr(), buffer.len() as u32, &mut count) })?;
            buffer.truncate(count as usize);
        }
        Ok(())
    }
}
