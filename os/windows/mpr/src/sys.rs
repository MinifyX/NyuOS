// SPDX-License-Identifier: GPL-2.0-or-later
//! Was andere Bibliotheken dazu beitragen
use nt::Word;

/// ADDRINFOW
#[repr(C)]
pub struct Info {
    pub flags: i32,
    pub family: i32,
    pub kind: i32,
    pub protocol: i32,
    pub length: usize,
    pub name: *const u16,
    pub address: *const u8,
    pub next: *const Info,
}
#[bridge::import]
#[link(name = "ws2_32", kind = "raw-dylib")]
extern "system" {
    pub fn WSAStartup(version: u16, data: *mut u8) -> i32;
    pub fn GetAddrInfoW(name: *const u16, service: *const u16, hints: *const Info, found: *mut *const Info) -> i32;
    pub fn FreeAddrInfoW(list: *const Info);
}
/// DATA_BLOB
#[repr(C)]
pub struct Blob {
    pub size: u32,
    pub data: *mut u8,
}
#[bridge::import]
#[link(name = "crypt32", kind = "raw-dylib")]
extern "system" {
    pub fn CryptProtectData(data: *const Blob, about: *const u16, more: *const Blob, reserved: u64, prompt: u64, flags: u32, out: *mut Blob) -> i32;
    pub fn CryptUnprotectData(data: *const Blob, about: *mut *mut u16, more: *const Blob, reserved: u64, prompt: u64, flags: u32, out: *mut Blob) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    pub fn LocalFree(place: u64) -> u64;
    pub fn GetLogicalDrives() -> u32;
}
pub const USER: u64 = 0xffff_ffff_8000_0001;
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    pub fn RegCreateKeyExW(parent: u64, name: *const u16, reserved: u32, class: u64, options: u32, access: u32, security: u64, key: *mut u64, action: *mut u32) -> u32;
    pub fn RegSetValueExW(key: u64, name: *const u16, reserved: u32, kind: u32, data: *const u8, size: u32) -> u32;
    pub fn RegGetValueW(key: u64, below: *const u16, name: *const u16, flags: u32, kind: *mut u32, data: *mut u8, size: *mut u32) -> u32;
    pub fn RegDeleteTreeW(key: u64, name: *const u16) -> u32;
    pub fn RegCloseKey(key: u64) -> u32;
}

/// NETRESOURCEW oder NETRESOURCEA
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Resource<T> {
    pub scope: u32,
    pub kind: u32,
    pub shown: u32,
    pub usage: u32,
    pub local: *const T,
    pub remote: *const T,
    pub about: *const T,
    pub provider: *const T,
}
const _: () = assert!(size_of::<Resource<u16>>() == 16 + 4 * size_of::<Word>());
