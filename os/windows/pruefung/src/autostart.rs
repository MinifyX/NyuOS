// SPDX-License-Identifier: GPL-2.0-or-later
//! Was beim Anmelden mitstarten soll, startet auch. Nur in NyuOS.
use crate::api::CreateProcessW;
use crate::{say, wide};
use alloc::{format, vec::Vec};
use core::ptr::null;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateEventW(security: u64, manual: i32, set: i32, name: *const u16) -> u64;
    fn OpenEventW(access: u32, inherit: i32, name: *const u16) -> u64;
    fn SetEvent(event: u64) -> i32;
    fn WaitForSingleObject(handle: u64, time: u32) -> u32;
    fn CloseHandle(handle: u64) -> i32;
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn RegSetKeyValueW(key: u64, below: *const u16, name: *const u16, kind: u32, data: *const u8, size: u32) -> u32;
    fn RegDeleteKeyValueW(key: u64, below: *const u16, name: *const u16) -> u32;
    fn RegGetValueW(key: u64, below: *const u16, name: *const u16, flags: u32, kind: *mut u32, data: *mut u8, size: *mut u32) -> u32;
}
const USER: u64 = 0xffff_ffff_8000_0001;
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const ONCE: &str = r"Software\Microsoft\Windows\CurrentVersion\RunOnce";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

pub unsafe fn run() {
    let set = |key: &str, name: &str, kind: u32, bytes: &[u8]| {
        assert_eq!(RegSetKeyValueW(USER, wide(key).as_ptr(), wide(name).as_ptr(), kind, bytes.as_ptr(), bytes.len() as u32), 0, "{key} {name}");
    };
    let text = |text: &str| wide(text).into_iter().flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
    let events = ["ja", "aus", "variable", "einmal"].map(|name| CreateEventW(0, 1, 0, wide(&format!("nyu-start-{name}")).as_ptr()));
    set(RUN, "Nyu ja", 1, &text(r#""C:\Programme\pruefung.exe" autostart-ja"#));
    set(RUN, "Nyu aus", 1, &text(r#""C:\Programme\pruefung.exe" autostart-aus"#));
    set(RUN, "Nyu fehlt", 1, &text(r"C:\Programme\gibt es nicht.exe"));
    set(RUN, "Nyu variable", 2, &text(r"%SystemDrive%\Programme\pruefung.exe autostart-variable"));
    set(ONCE, "Nyu einmal", 1, &text(r"C:\Programme\pruefung.exe autostart-einmal"));
    set(APPROVED, "Nyu aus", 3, &[3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    set(APPROVED, "Nyu ja", 3, &[2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);

    let (mut startup, mut result) = ([0u64; 13], [0u64; 3]);
    startup[0] = 104;
    let mut line = wide(r#""C:\Windows\System32\oeffnen.exe" /anmeldung"#);
    assert!(CreateProcessW(null(), line.as_mut_ptr(), 0, 0, 0, 0, 0, null(), &startup, &mut result) != 0);
    assert_eq!(WaitForSingleObject(result[0], 10_000), 0);
    result[..2].iter().for_each(|&handle| assert!(CloseHandle(handle) != 0));
    for (name, event) in [("ja", events[0]), ("variable", events[2]), ("einmal", events[3])] {
        assert_eq!(WaitForSingleObject(event, 10_000), 0, "{name} ist nicht gestartet");
    }
    assert_ne!(WaitForSingleObject(events[1], 300), 0, "Ausgeschaltetes ist gestartet");
    let mut size = 0;
    let name = wide("Nyu einmal");
    assert_eq!(RegGetValueW(USER, wide(ONCE).as_ptr(), name.as_ptr(), 0xffff, core::ptr::null_mut(), core::ptr::null_mut(), &mut size), 2, "steht noch da");
    for (key, name) in [(RUN, "Nyu ja"), (RUN, "Nyu aus"), (RUN, "Nyu fehlt"), (RUN, "Nyu variable"), (APPROVED, "Nyu ja"), (APPROVED, "Nyu aus")] {
        assert_eq!(RegDeleteKeyValueW(USER, wide(key).as_ptr(), wide(name).as_ptr()), 0);
    }
    events.iter().for_each(|&event| assert!(CloseHandle(event) != 0));
    say!("Autostart: OK");
}
/// So wurde es gestartet.
pub unsafe fn started(name: &str) {
    // EVENT_MODIFY_STATE
    let event = OpenEventW(2, 0, wide(&format!("nyu-start-{name}")).as_ptr());
    assert!(event != 0 && SetEvent(event) != 0);
    CloseHandle(event);
}
