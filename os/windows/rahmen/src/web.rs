// SPDX-License-Identifier: GPL-2.0-or-later
//! Holt eine einzelne Datei aus dem Internet, nur über HTTPS und nebenher, damit das Fenster nicht stehen bleibt.
use alloc::{boxed::Box, sync::Arc, vec::Vec};
use client::kernel32::CloseHandle;
use core::{cell::UnsafeCell, ptr::null, sync::atomic::{AtomicBool, Ordering}};
use gui::wide;

#[bridge::import]
#[link(name = "winhttp", kind = "raw-dylib")]
extern "system" {
    fn WinHttpOpen(agent: *const u16, access: u32, proxy: *const u16, bypass: *const u16, flags: u32) -> u64;
    fn WinHttpConnect(session: u64, host: *const u16, port: u16, reserved: u32) -> u64;
    fn WinHttpOpenRequest(connect: u64, method: *const u16, path: *const u16, version: *const u16, referrer: *const u16, accept: *const u64, flags: u32) -> u64;
    fn WinHttpCloseHandle(handle: u64) -> i32;
    fn WinHttpSetTimeouts(handle: u64, resolve: i32, connect: i32, send: i32, receive: i32) -> i32;
    fn WinHttpSendRequest(request: u64, headers: *const u16, length: u32, optional: *const u8, optional_length: u32, total: u32, context: u64) -> i32;
    fn WinHttpReceiveResponse(request: u64, reserved: u64) -> i32;
    fn WinHttpQueryHeaders(request: u64, level: u32, name: *const u16, buffer: *mut u32, length: *mut u32, index: *mut u32) -> i32;
    fn WinHttpReadData(request: u64, buffer: *mut u8, length: u32, count: *mut u32) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateThread(security: u64, stack: u64, start: unsafe extern "system" fn(u64) -> u32, argument: u64, flags: u32, id: *mut u32) -> u64;
}
struct Web(u64);
impl Drop for Web {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe { WinHttpCloseHandle(self.0) };
        }
    }
}
struct Shared {
    host: &'static str,
    path: &'static str,
    most: usize,
    /// Erst danach liest der andere Thread das Ergebnis.
    done: AtomicBool,
    data: UnsafeCell<Option<Vec<u8>>>,
}
pub struct Getting(Arc<Shared>);

impl Getting {
    /// `most` = so groß darf sie höchstens sein
    pub unsafe fn start(host: &'static str, path: &'static str, most: usize) -> Getting {
        let shared = Arc::new(Shared { host, path, most, done: AtomicBool::new(false), data: UnsafeCell::new(None) });
        let own = Box::into_raw(Box::new(shared.clone()));
        let thread = CreateThread(0, 0, run, own as u64, 0, core::ptr::null_mut());
        if thread == 0 {
            drop(Box::from_raw(own));
            shared.done.store(true, Ordering::Release);
        } else {
            CloseHandle(thread);
        }
        Getting(shared)
    }
    /// `None`, solange es läuft, danach einmal das Ergebnis
    pub fn take(&self) -> Option<Option<Vec<u8>>> {
        self.0.done.load(Ordering::Acquire).then(|| unsafe { (*self.0.data.get()).take() })
    }
}
#[bridge::callback]
unsafe extern "system" fn run(own: u64) -> u32 {
    let shared = *Box::from_raw(own as *mut Arc<Shared>);
    *shared.data.get() = get(shared.host, shared.path, shared.most);
    shared.done.store(true, Ordering::Release);
    0
}
/// Wartet auf die Antwort. `None`: Es kam keine gute, oder sie ist zu groß. Hinter dem Rechner darf ein Anschluss stehen.
pub unsafe fn get(host: &str, path: &str, most: usize) -> Option<Vec<u8>> {
    let (host, port) = match host.split_once(':') {
        Some((host, port)) => (host, port.parse().ok()?),
        None => (host, 443),
    };
    // WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY
    let session = Web(WinHttpOpen(wide("NyuOS").as_ptr(), 4, null(), null(), 0));
    WinHttpSetTimeouts(session.0, 8000, 8000, 8000, 8000);
    let connect = Web(WinHttpConnect(session.0, wide(host).as_ptr(), port, 0));
    // WINHTTP_FLAG_SECURE
    let request = Web(WinHttpOpenRequest(connect.0, null(), wide(path).as_ptr(), null(), null(), null(), 0x80_0000));
    if request.0 == 0 || WinHttpSendRequest(request.0, null(), 0, null(), 0, 0, 0) == 0 || WinHttpReceiveResponse(request.0, 0) == 0 {
        return None;
    }
    // WINHTTP_QUERY_STATUS_CODE als Zahl
    let (mut status, mut size) = (0, 4);
    if WinHttpQueryHeaders(request.0, 19 | 0x2000_0000, null(), &mut status, &mut size, core::ptr::null_mut()) == 0 || status != 200 {
        return None;
    }
    let (mut out, mut block) = (Vec::new(), alloc::vec![0u8; 16384]);
    loop {
        let mut count = 0;
        if WinHttpReadData(request.0, block.as_mut_ptr(), block.len() as u32, &mut count) == 0 || out.len() + count as usize > most {
            return None;
        }
        if count == 0 {
            return Some(out);
        }
        out.extend_from_slice(&block[..count as usize]);
    }
}
