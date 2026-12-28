// SPDX-License-Identifier: GPL-2.0-or-later
//! Eigene Fensterstationen und Desktops, in die Browser ihre Hilfsprozesse stecken. Läuft auch auf echtem Windows.
use crate::api::CreateProcessW;
use alloc::{format, string::String, vec::Vec};
use core::ptr::{null, null_mut};

#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn GetProcessWindowStation() -> u64;
    fn SetProcessWindowStation(station: u64) -> i32;
    fn CreateWindowStationW(name: *const u16, flags: u32, access: u32, security: u64) -> u64;
    fn OpenWindowStationW(name: *const u16, inherit: i32, access: u32) -> u64;
    fn CloseWindowStation(station: u64) -> i32;
    fn CreateDesktopW(name: *const u16, device: u64, mode: u64, flags: u32, access: u32, security: u64) -> u64;
    fn OpenDesktopW(name: *const u16, flags: u32, inherit: i32, access: u32) -> u64;
    fn OpenInputDesktop(flags: u32, inherit: i32, access: u32) -> u64;
    fn CloseDesktop(desktop: u64) -> i32;
    fn GetThreadDesktop(thread: u32) -> u64;
    fn SetThreadDesktop(desktop: u64) -> i32;
    fn GetUserObjectInformationW(object: u64, class: i32, buffer: *mut u8, size: u32, needed: *mut u32) -> i32;
    fn EnumDesktopsW(station: u64, call: unsafe extern "system" fn(*const u16, nt::Word) -> i32, value: u64) -> i32;
    fn EnumDesktopWindows(desktop: u64, call: unsafe extern "system" fn(nt::Word, nt::Word) -> i32, value: u64) -> i32;
    fn EnumWindows(call: unsafe extern "system" fn(nt::Word, nt::Word) -> i32, value: u64) -> i32;
    fn CreateWindowExW(more: u32, class: *const u16, title: *const u16, style: u32, x: i32, y: i32, width: i32, height: i32,
        parent: u64, menu: u64, module: u64, value: u64) -> u64;
    fn DestroyWindow(window: u64) -> i32;
    fn FindWindowW(class: *const u16, title: *const u16) -> u64;
    fn IsWindow(window: u64) -> i32;
    fn IsWindowVisible(window: u64) -> i32;
    fn PostMessageW(window: u64, message: u32, first: u64, second: i64) -> i32;
    fn SetUserObjectInformationW(object: u64, class: i32, buffer: *mut u32, size: u32) -> i32;
    fn SwitchDesktop(desktop: u64) -> i32;
    fn GetWindowThreadProcessId(window: u64, process: *mut u32) -> u32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateThread(security: u64, stack: u64, entry: unsafe extern "system" fn(nt::Word) -> u32, argument: u64, flags: u32, id: *mut u32) -> u64;
    fn GetModuleFileNameW(module: u64, name: *mut u16, size: u32) -> u32;
    fn GetExitCodeProcess(process: u64, code: *mut u32) -> i32;
    fn GetExitCodeThread(thread: u64, code: *mut u32) -> i32;
    fn TerminateProcess(process: u64, code: u32) -> i32;
    fn WaitForSingleObject(handle: u64, time: u32) -> u32;
    fn GetCurrentThreadId() -> u32;
    fn CloseHandle(handle: u64) -> i32;
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
}
const ALL: u32 = 0x1ff;
const ALL_STATION: u32 = 0x37f;

static mut SEEN: String = String::new();
macro_rules! say {
    ($($text:tt)*) => {{ let seen = &mut *(&raw mut SEEN); seen.push_str(&format!($($text)*)); seen.push('\n'); }}
}
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
unsafe fn result(answer: i32) -> String {
    if answer != 0 { "ja".into() } else { format!("Fehler {}", GetLastError()) }
}
/// Handle oder Fehler
unsafe fn made(handle: u64) -> String {
    if handle != 0 { "ja".into() } else { format!("Fehler {}", GetLastError()) }
}
unsafe fn text(object: u64, class: i32) -> String {
    let (mut buffer, mut needed) = ([0u16; 128], 0);
    if GetUserObjectInformationW(object, class, buffer.as_mut_ptr().cast(), 256, &mut needed) == 0 {
        return format!("Fehler {}", GetLastError());
    }
    let length = buffer.iter().position(|&unit| unit == 0).unwrap();
    format!("{} ({needed})", String::from_utf16_lossy(&buffer[..length]))
}
unsafe fn number(object: u64, class: i32, size: u32) -> String {
    let (mut buffer, mut needed) = ([0xeeeeeeeeu32; 4], 77);
    let answer = result(GetUserObjectInformationW(object, class, buffer.as_mut_ptr().cast(), size, &mut needed));
    format!("{answer} {:x?} {needed}", &buffer[..size as usize / 4])
}
unsafe fn window(title: &str, style: u32) -> u64 {
    CreateWindowExW(0, wide("STATIC").as_ptr(), wide(title).as_ptr(), style, 0, 0, 50, 50, 0, 0, 0, 0)
}
unsafe fn find(title: &str) -> u64 {
    FindWindowW(null(), wide(title).as_ptr())
}
#[bridge::callback]
unsafe extern "system" fn collect(name: *const u16, to: u64) -> i32 {
    unsafe {
        let length = (0..).position(|at| *name.add(at) == 0).unwrap();
        (*(to as *mut Vec<_>)).push(String::from_utf16_lossy(core::slice::from_raw_parts(name, length)));
    }
    1
}
#[bridge::callback]
unsafe extern "system" fn count(window: u64, to: u64) -> i32 {
    unsafe { (*(to as *mut Vec<_>)).push(window) };
    1
}
/// Auf dem Desktop `value`: Fenster dort sieht der andere Thread nicht, und umgekehrt.
#[bridge::callback]
unsafe extern "system" fn elsewhere(value: u64) -> u32 {
    let [desktop, outside] = *(value as *const [u64; 2]);
    let mut bits = 0;
    if SetThreadDesktop(desktop) != 0 { bits |= 1 }
    if GetThreadDesktop(GetCurrentThreadId()) == desktop { bits |= 2 }
    let own = window("nyu drinnen", 0x1000_0000);
    if own != 0 { bits |= 4 }
    if find("nyu drinnen") == own { bits |= 8 }
    if find("nyu draussen") == 0 { bits |= 16 }
    if IsWindow(outside) != 0 { bits |= 32 }
    if IsWindowVisible(own) != 0 { bits |= 64 }
    SetLastError(0);
    if PostMessageW(outside, 0x8000, 0, 0) == 0 { bits |= GetLastError() << 16 }
    // Mit einem Fenster lässt sich der Desktop nicht mehr wechseln.
    if SetThreadDesktop(desktop) == 0 && GetLastError() == 170 { bits |= 128 }
    let mut all = Vec::new();
    EnumDesktopWindows(desktop, count, &raw mut all as u64);
    if all.contains(&own) && !all.contains(&outside) { bits |= 256 }
    DestroyWindow(own);
    bits
}
#[bridge::callback]
unsafe extern "system" fn moves(value: u64) -> u32 {
    if SetThreadDesktop(*(value as *const u64)) != 0 { 1000 } else { GetLastError() }
}
unsafe fn start(mode: &str, desktop: &str) -> String {
    let mut path = [0u16; 300];
    let length = GetModuleFileNameW(0, path.as_mut_ptr(), 300) as usize;
    let mut line: Vec<u16> = [34].into_iter().chain(path[..length].iter().copied()).chain([34, 32]).chain(mode.encode_utf16()).chain([0]).collect();
    let (mut startup, mut made, name) = ([0u64; 13], [0u64; 3], wide(desktop));
    startup[0] = 104;
    if !desktop.is_empty() {
        startup[2] = name.as_ptr() as u64;
    }
    if CreateProcessW(null(), line.as_mut_ptr(), 0, 0, 0, 8, 0, null(), &startup, &mut made) == 0 {
        return format!("Fehler {}", GetLastError());
    }
    let mut code = 0;
    if WaitForSingleObject(made[0], 8000) != 0 {
        TerminateProcess(made[0], 99);
    }
    GetExitCodeProcess(made[0], &mut code);
    CloseHandle(made[0]);
    CloseHandle(made[1]);
    format!("{code:#x}")
}

pub unsafe fn run() -> String {
    let (own, desk) = (GetProcessWindowStation(), GetThreadDesktop(GetCurrentThreadId()));
    say!("Station {}, Desktop {}", text(own, 2), text(desk, 2));
    say!("Art {} / {}", text(own, 3), text(desk, 3));
    say!("gleich beim zweiten Mal: {} {}", GetProcessWindowStation() == own, GetThreadDesktop(GetCurrentThreadId()) == desk);
    say!("Merkmale {} / {}", number(own, 1, 12), number(desk, 1, 12));
    say!("zu klein {}, falsche Klasse {}", number(own, 1, 8), number(own, 99, 12));
    say!("Name in 4 Bytes {}", number(desk, 2, 4));
    // Den Fehler dazu setzt Windows hier nicht immer.
    let mut needed = 0;
    say!("falsches Handle {} / {}", GetUserObjectInformationW(0x7770, 2, null_mut(), 0, &mut needed), GetUserObjectInformationW(0, 2, null_mut(), 0, &mut needed));
    say!("fremder Thread: {}", GetThreadDesktop(4));
    let outside = window("nyu draussen", 0);
    say!("Fenster: {}, gefunden {}", made(outside), find("nyu draussen") == outside);

    // Ein eigener Desktop in derselben Station
    let new = CreateDesktopW(wide("nyu_probe").as_ptr(), 0, 0, 0, ALL, 0);
    say!("neu: {}, {}, {}", made(new), text(new, 2), number(new, 6, 4));
    SetLastError(0);
    let again = CreateDesktopW(wide("NYU_probe").as_ptr(), 0, 0, 0, ALL, 0);
    say!("noch einmal: {}, {}, Fehler {}", made(again), text(again, 2), GetLastError());
    say!("öffnen: {}, fehlt {}", made(OpenDesktopW(wide("nyu_probe").as_ptr(), 0, 0, 1)), made(OpenDesktopW(wide("nyu_fehlt").as_ptr(), 0, 0, 1)));
    say!("ohne Namen: {} / {}", made(CreateDesktopW(null(), 0, 0, 0, ALL, 0)), made(CreateDesktopW(wide("").as_ptr(), 0, 0, 0, ALL, 0)));
    say!("mit Strich: {}", made(CreateDesktopW(wide("a\\b").as_ptr(), 0, 0, 0, ALL, 0)));
    say!("mit Merkmal 8: {}", made(CreateDesktopW(wide("nyu_d").as_ptr(), 0, 0, 8, ALL, 0)));
    let mut names: Vec<String> = Vec::new();
    say!("Liste: {}", result(EnumDesktopsW(own, collect, &raw mut names as u64)));
    say!("  darin: {} {}", names.iter().any(|name| name == "Default"), names.iter().any(|name| name == "nyu_probe"));
    let mut all = Vec::new();
    SetLastError(0);
    say!("Fenster dort: {}, {}, Fehler {}", EnumDesktopWindows(new, count, &raw mut all as u64), all.len(), GetLastError());
    EnumDesktopWindows(0, count, &raw mut all as u64);
    say!("Fenster hier: {}", all.contains(&outside));
    all.clear();
    say!("alle Fenster: {} {}", EnumWindows(count, &raw mut all as u64), all.contains(&outside));
    say!("wechseln mit Fenster: {}", result(SetThreadDesktop(new)));
    let (value, mut code) = ([new, outside], 0);
    let thread = CreateThread(0, 0, elsewhere, value.as_ptr() as u64, 0, null_mut());
    say!("anderer Thread: {}", WaitForSingleObject(thread, 5000));
    GetExitCodeThread(thread, &mut code);
    say!("  {code:#x}");
    CloseHandle(thread);
    say!("von hier: {}", find("nyu drinnen"));

    // Programme dort
    for name in ["nyu_probe", "WinSta0\\nyu_probe", "winsta0\\DEFAULT", "", "nyu_fehlt", "nyu_fehlt\\Default"] {
        say!("starten auf {name:?}: {}", start(&format!("desk-kind {outside}"), name));
    }
    // Schließen, solange er benutzt wird
    say!("eigenen schließen: {}, {}", result(CloseDesktop(desk)), text(desk, 2));
    say!("schließen: {}", result(CloseDesktop(new)));
    say!("noch da: {}", made(OpenDesktopW(wide("nyu_probe").as_ptr(), 0, 0, 1)));
    say!("falsche Art: {}, {}", result(CloseDesktop(own)), result(CloseWindowStation(again)));
    say!("schließen: {}, {}, {}", result(CloseDesktop(again)), text(again, 2), result(CloseDesktop(again)));
    let short = CreateDesktopW(wide("nyu_kurz").as_ptr(), 0, 0, 0, ALL, 0);
    say!("kurz: {} {}", result(CloseDesktop(short)), made(OpenDesktopW(wide("nyu_kurz").as_ptr(), 0, 0, 1)));
    let short = CreateDesktopW(wide("nyu_kurz").as_ptr(), 0, 0, 0, ALL, 0);
    say!("mit CloseHandle: {}, eigener {}", result(CloseHandle(short)), result(CloseHandle(desk)));
    let weak = OpenDesktopW(wide("nyu_probe").as_ptr(), 0, 1, 1);
    say!("vererbbar: {}", number(weak, 1, 12));
    let mut flags = [0u32, 0, 0];
    say!("ändern: {}, {}", result(SetUserObjectInformationW(weak, 1, flags.as_mut_ptr(), 12)), number(weak, 1, 12));
    say!("ändern, falsche Klasse: {}", result(SetUserObjectInformationW(weak, 2, flags.as_mut_ptr(), 12)));
    say!("umschalten auf den gezeigten: {}", result(SwitchDesktop(desk)));

    // Eine eigene Station
    let station = CreateWindowStationW(null(), 0, ALL_STATION, 0);
    let name = text(station, 2);
    say!("Station: {}, {}, {}", made(station), name.starts_with("Service-0x"), number(station, 1, 12));
    say!("Station mit Namen: {}", made(CreateWindowStationW(wide("nyu_station").as_ptr(), 0, ALL_STATION, 0)));
    names.clear();
    let answer = result(EnumDesktopsW(station, collect, &raw mut names as u64));
    names.retain(|name| name.starts_with("nyu"));
    say!("Desktops darin: {answer} {names:?}");
    say!("hinein: {}", result(SetProcessWindowStation(station)));
    say!("  gleich: {}, Desktop bleibt: {}", GetProcessWindowStation() == station, GetThreadDesktop(GetCurrentThreadId()) == desk);
    let inside = CreateDesktopW(wide("nyu_innen").as_ptr(), 0, 0, 0, ALL, 0);
    say!("  Desktop darin: {}, {}", made(inside), number(inside, 6, 4));
    say!("  von draußen: {}", made(OpenDesktopW(wide("nyu_probe").as_ptr(), 0, 0, 1)));
    say!("  Fenster hier noch: {}", find("nyu draussen") == outside);
    let (value, mut code) = ([inside, 0], 0);
    let thread = CreateThread(0, 0, moves, value.as_ptr() as u64, 0, null_mut());
    WaitForSingleObject(thread, 5000);
    GetExitCodeThread(thread, &mut code);
    say!("  Thread dorthin: {code}");
    say!("zurück: {}", result(SetProcessWindowStation(own)));
    let thread = CreateThread(0, 0, moves, value.as_ptr() as u64, 0, null_mut());
    WaitForSingleObject(thread, 5000);
    GetExitCodeThread(thread, &mut code);
    say!("  Thread in die andere Station: {code}");
    say!("von hier: {}", made(OpenDesktopW(wide("nyu_innen").as_ptr(), 0, 0, 1)));
    let path = format!("{}\\nyu_innen", name.split(' ').next().unwrap());
    say!("starten darin: {}", start(&format!("desk-kind {outside}"), &path));
    say!("falsch: {}, {}", result(SetProcessWindowStation(desk)), result(SetProcessWindowStation(0)));
    say!("öffnen: {}, fehlt {}", made(OpenWindowStationW(wide("winsta0").as_ptr(), 0, 1)), made(OpenWindowStationW(wide("nyu_nichts").as_ptr(), 0, 1)));
    say!("eigene schließen: {}", result(CloseWindowStation(own)));
    say!("schließen: {} {}", result(CloseDesktop(inside)), result(CloseWindowStation(station)));
    let input = OpenInputDesktop(0, 0, 1);
    say!("Eingabe: {}, {}, {}", made(input), text(input, 2), number(input, 6, 4));
    CloseDesktop(input);
    say!("Fenster weg: {}", result(DestroyWindow(outside)));
    core::mem::take(&mut *(&raw mut SEEN))
}
/// Wo ist das Kind gelandet, und was sieht es?
pub unsafe fn child(mode: &str) -> u32 {
    let mut bits = 0;
    let (station, desk) = (text(GetProcessWindowStation(), 2), text(GetThreadDesktop(GetCurrentThreadId()), 2));
    if station.starts_with("WinSta0") { bits |= 1 }
    if station.starts_with("Service-") { bits |= 2 }
    if desk.starts_with("Default") { bits |= 4 }
    if desk.starts_with("nyu_probe") { bits |= 8 }
    if desk.starts_with("nyu_innen") { bits |= 16 }
    let outside = find("nyu draussen");
    if outside != 0 { bits |= 32 }
    let foreign = mode.split(' ').nth(1).and_then(|text| text.parse().ok()).unwrap_or(0);
    if IsWindow(foreign) != 0 { bits |= 128 }
    let mut id = 0;
    if GetWindowThreadProcessId(foreign, &mut id) != 0 { bits |= 256 }
    SetLastError(0);
    // Auf demselben Desktop käme die Nachricht bei Windows an, bei uns kommen zwischen Prozessen nur Daten an.
    if bits & 128 == 0 && PostMessageW(foreign, 0x8000, 0, 0) == 0 { bits |= GetLastError() << 16 }
    let own = window("nyu Kind", 0);
    let mut id = 0;
    if own != 0 && GetWindowThreadProcessId(own, &mut id) == GetCurrentThreadId() { bits |= 64 }
    bits
}
