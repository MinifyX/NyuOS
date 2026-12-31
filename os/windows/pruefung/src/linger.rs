// SPDX-License-Identifier: GPL-2.0-or-later
//! Ein Fenster, auf dem die Maus verweilt. Es endet, sobald es davon erfährt. Der Kernel bewegt sie dorthin, siehe `selftest/windows.rs`.
use crate::{api::{DispatchMessageW, GetMessageW}, wide};
use core::sync::atomic::{AtomicBool, Ordering::Relaxed};
use gui::*;

static DONE: AtomicBool = AtomicBool::new(false);

#[bridge::callback]
unsafe extern "system" fn outer(window: u64, message: u32, first: u64, second: i64) -> i64 {
    let mut track = Track { size: size_of::<Track>() as u32, flags: 1, window: window as nt::Word, time: 60 };
    match message {
        0x200 if !DONE.load(Relaxed) => assert!(TrackMouseEvent(&raw mut track) == 1),
        0x2a1 => {
            assert!(first == 0 && second > 0, "{first:x} {second:x}");
            // Danach ist es vorbei, bis das Programm wieder fragt.
            track.flags = 0x4000_0000;
            assert!(TrackMouseEvent(&raw mut track) == 1 && track.flags == 0);
            DONE.store(true, Relaxed);
        }
        _ => return DefWindowProcW(window, message, first, second),
    }
    0
}
pub unsafe fn run() {
    let name = wide("Verweilen");
    RegisterClassExW(&Class { size: size_of::<Class>() as u32, style: 0, proc: outer, class_extra: 0, window_extra: 0, instance: 0, icon: 0,
        cursor: 0, background: 6, menu: core::ptr::null(), name: name.as_ptr(), small_icon: 0 });
    assert!(CreateWindowExW(0, name.as_ptr(), name.as_ptr(), 0x10cf_0000, 100, 100, 400, 300, 0, 0, 0, 0) != 0);
    let mut message = [0; 6];
    while !DONE.load(Relaxed) && GetMessageW(&mut message, 0, 0, 0) > 0 {
        DispatchMessageW(&message);
    }
}
