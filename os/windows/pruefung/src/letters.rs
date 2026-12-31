// SPDX-License-Identifier: GPL-2.0-or-later
//! Daten an ein Fenster desselben Programms in einem anderen Prozess (WM_COPYDATA), und dass sonst nichts ankommt
use crate::{api::*, wide};
use alloc::{format, string::String, vec::Vec};
use core::{ptr::null, sync::atomic::{AtomicI64, Ordering::SeqCst}};
use gui::{CreateWindowExW, DefWindowProcW, DestroyWindow, SendMessageW, SetWindowTextW};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetExitCodeProcess(process: u64, code: *mut u32) -> i32;
    fn TerminateProcess(process: u64, code: u32) -> i32;
    fn OpenProcess(access: u32, inherit: i32, id: u32) -> u64;
    fn GetCurrentProcessId() -> u32;
    fn GetProcessId(process: u64) -> u32;
    fn QueryFullProcessImageNameW(process: u64, flags: u32, buffer: *mut u16, size: *mut u32) -> i32;
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn OpenProcessToken(process: u64, access: u32, token: *mut u64) -> i32;
    fn SetTokenInformation(token: u64, class: u32, data: *const u8, size: u32) -> i32;
    fn CreateRestrictedToken(token: u64, flags: u32, deny: u32, denied: *const [nt::Word; 2], drop: u32, dropped: *const [u32; 3],
        limit: u32, limiting: *const [nt::Word; 2], new: *mut u64) -> i32;
    fn CreateProcessAsUserW(token: u64, name: *const u16, line: *mut u16, process: u64, thread: u64, inherit: i32, flags: u32,
        environment: u64, folder: *const u16, startup: *const client::Startup, result: *mut client::Started) -> i32;
    fn GetTokenInformation(token: u64, class: u32, buffer: *mut u8, length: u32, needed: *mut u32) -> i32;
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn IsWindow(window: u64) -> i32;
    fn GetWindowThreadProcessId(window: u64, process: *mut u32) -> u32;
    fn RegisterClassW(class: *const Class) -> u16;
    fn FindWindowW(class: *const u16, title: *const u16) -> u64;
    fn FindWindowExW(parent: u64, after: u64, class: *const u16, title: *const u16) -> u64;
    fn SetForegroundWindow(window: u64) -> i32;
    fn ShowWindow(window: u64, how: i32) -> i32;
    fn IsIconic(window: u64) -> i32;
    fn IsZoomed(window: u64) -> i32;
    fn IsWindowVisible(window: u64) -> i32;
    fn GetClientRect(window: u64, rect: *mut [i32; 4]) -> i32;
    fn GetWindowRect(window: u64, rect: *mut [i32; 4]) -> i32;
    fn PostMessageW(window: u64, message: u32, first: u64, second: i64) -> i32;
    fn SendMessageTimeoutW(window: u64, message: u32, first: u64, second: i64, flags: u32, milliseconds: u32, result: *mut u64) -> i64;
    fn GetWindowTextW(window: u64, text: *mut u16, size: i32) -> i32;
    fn GetDC(window: u64) -> u64;
    fn GetWindowDC(window: u64) -> u64;
    fn WindowFromDC(dc: u64) -> u64;
    fn ReleaseDC(window: u64, dc: u64) -> i32;
    fn FillRect(dc: u64, rect: *const [i32; 4], brush: u64) -> i32;
}
#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn CreateSolidBrush(color: u32) -> u64;
    fn GetPixel(dc: u64, x: i32, y: i32) -> u32;
}
#[repr(C)]
struct Class {
    style: u32,
    work: unsafe extern "system" fn(nt::Word, u32, nt::Word, nt::SignedWord) -> nt::SignedWord,
    extra: [i32; 2],
    handles: [nt::Word; 4],
    menu: *const u16,
    name: *const u16,
}
const COPYDATA: u32 = 0x4a;
const NAME: &str = "NyuBriefe";
const PROGRAM: &str = r"C:\Programme\pruefung.exe";
const COPY: &str = r"C:\Benutzer\Nutzer\kopie.exe";
/// Was außer WM_COPYDATA von außen ankam
static WRONG: AtomicI64 = AtomicI64::new(0);

fn pattern(length: usize) -> Vec<u8> {
    (0..length).map(|i| (i * 7 + i / 251) as u8).collect()
}
unsafe fn give(window: u64, from: u64, kind: u64, data: &[u8]) -> i64 {
    let data = [kind as nt::Word, data.len() as nt::Word, data.as_ptr() as nt::Word];
    SendMessageW(window, COPYDATA, from, data.as_ptr() as i64)
}
#[bridge::callback]
unsafe extern "system" fn work(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    match message {
        COPYDATA => {}
        0x400..=0x7fff => {
            WRONG.fetch_add(1, SeqCst);
            return 1;
        }
        _ => return DefWindowProcW(handle, message, first, second),
    }
    let [kind, length, start] = *(second as *const [nt::Word; 3]);
    match kind {
        1 => {
            assert!((length == 0) == (start == 0));
            let data = if length == 0 { &[] } else { core::slice::from_raw_parts(start as *const u8, length as usize) };
            assert!(data == pattern(length as usize));
            length as i64 + 1000
        }
        // Der andere wartet gerade auf uns und muss trotzdem antworten.
        2 => give(first, handle, 1, &pattern(5)) + 1,
        3 => TerminateProcess(u64::MAX, 5).into(),
        4 => {
            Sleep(300);
            9
        }
        5 => DestroyWindow(handle).into(),
        6 => WRONG.load(SeqCst),
        7 => {
            ShowWindow(handle, 6);
            IsIconic(handle).into()
        },
        8 => IsIconic(handle).into(),
        9 => is_trusted(first).into(),
        _ => 0,
    }
}
unsafe fn open(title: &str, style: u32) -> u64 {
    let name = wide(NAME);
    RegisterClassW(&Class { style: 0, work, extra: [0; 2], handles: [0; 4], menu: null(), name: name.as_ptr() });
    let window = CreateWindowExW(0, name.as_ptr(), wide(title).as_ptr(), style | 0xcf_0000, 50, 50, 300, 200, 0, 0, 0, 0);
    assert!(window != 0);
    window
}
/// Prüft einen Absender so, wie Notepad++ es tut: ein anderer Prozess, aber dieselbe Datei und mittlere Rechte.
unsafe fn is_trusted(window: u64) -> bool {
    let mut id = 0;
    if IsWindow(window) == 0 || GetWindowThreadProcessId(window, &mut id) == 0 || id == GetCurrentProcessId() {
        return false;
    }
    let process = OpenProcess(0x1000, 0, id);
    if process == 0 {
        return false;
    }
    let (mut token, mut label, mut needed, mut path, mut size) = (0, [0u32; 22], 0, [0u16; 260], 260);
    assert!(GetProcessId(process) == id && OpenProcessToken(process, 8, &mut token) == 1);
    assert!(GetTokenInformation(token, 25, label.as_mut_ptr().cast(), 88, &mut needed) == 1 && needed == 2 * WORD as u32 + 12);
    let sid = &label[WORD / 2..];
    assert!(label.as_ptr().cast::<nt::Word>().read() == sid.as_ptr() as nt::Word && label[WORD / 4] == 0x60 && sid[..2] == [0x101, 0x1000_0000]);
    assert!(QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut size) == 1);
    assert!(TerminateProcess(process, 1) == 0 && GetLastError() == 5);
    // In seinen Speicher sehen darf es wie bei Windows, es ist ja dasselbe Programm. Fremde dürfen es nicht.
    let memory = OpenProcess(0x10, 0, id);
    assert!(memory != 0 && CloseHandle(memory) == 1);
    CloseHandle(token);
    CloseHandle(process);
    sid[2] == 0x2000 && alloc::string::String::from_utf16_lossy(&path[..size as usize]).eq_ignore_ascii_case(PROGRAM)
}
/// Der Empfänger
pub unsafe fn wait() {
    open("Empfänger", 0x1000_0000);
    let mut message = [0; 6];
    while GetMessageW(&mut message, 0, 0, 0) > 0 {
        DispatchMessageW(&message);
    }
}
unsafe fn launch(program: &str, mode: &str) -> u64 {
    let (startup, mut result) = ([104, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], [0; 3]);
    let line = &mut wide(&format!("{program} {mode}"));
    assert!(CreateProcessW(wide(program).as_ptr(), line.as_mut_ptr(), 0, 0, 0, 0, 0, null(), &startup, &mut result) != 0, "{program} {mode}");
    CloseHandle(result[1]);
    result[0]
}
unsafe fn ended(process: u64) -> u32 {
    let mut code = 0;
    assert!(WaitForSingleObject(process, 10_000) == 0 && GetExitCodeProcess(process, &mut code) != 0);
    CloseHandle(process);
    code
}
/// Wartet auf das Fenster des anderen Prozesses. `after` ist das eigene.
unsafe fn find(after: u64) -> u64 {
    for _ in 0..2000 {
        let found = FindWindowExW(0, after, wide(NAME).as_ptr(), null());
        if found != 0 {
            return found;
        }
        Sleep(5);
    }
    panic!("Kein Fenster");
}

/// Dasselbe Programm in einem zweiten Prozess: Nur wer nach Fenstern für Nachrichten fragt, findet eines. So merkt Chrome, dass es schon läuft.
pub unsafe fn seek(window: &str) -> u32 {
    let (class, title) = (wide(NAME), wide("Nur Nachrichten"));
    let find = |parent: i64| FindWindowExW(parent as u64, 0, class.as_ptr(), title.as_ptr());
    if find(0) == 0 && find(-3) == window.parse().unwrap() { 13 } else { 14 }
}
/// Ein anderes Programm: findet nichts und kommt auch mit der richtigen Nummer nicht heran.
/// 10, wenn es so ist, 11, wenn es das Fenster findet.
pub unsafe fn stranger(window: &str) -> u32 {
    let window: u64 = window.parse().unwrap();
    if FindWindowW(wide(NAME).as_ptr(), null()) != 0 || FindWindowW(null(), wide("Empfänger").as_ptr()) != 0 {
        return 11;
    }
    assert!(give(window, 0, 1, &pattern(5)) == 0 && GetLastError() == 1400);
    assert!(IsWindow(window) == 0 && GetWindowThreadProcessId(window, core::ptr::null_mut()) == 0);
    assert!(SetForegroundWindow(window) == 0 && PostMessageW(window, 0x400, 0, 0) == 0 && GetDC(window) == 0);
    assert!(ShowWindow(window, 0) == 0 && SetWindowTextW(window, wide("Anders").as_ptr()) == 0 && DestroyWindow(window) == 0);
    10
}

unsafe fn look(window: u64) -> String {
    let (mut inner, mut outer) = ([0; 4], [0; 4]);
    let found = GetClientRect(window, &mut inner) + GetWindowRect(window, &mut outer);
    format!("{found}{inner:?}{outer:?}{}{}{}", IsWindowVisible(window), IsIconic(window), IsZoomed(window)).replace(' ', "")
}
/// Startet dieses Programm mit niedriger Schutzstufe.
unsafe fn launch_weak(mode: &str) -> u64 {
    let (mut token, mut weak, mut made) = (0, 0, client::Started::default());
    assert!(OpenProcessToken(u64::MAX, 0xf_01ff, &mut token) == 1);
    assert!(CreateRestrictedToken(token, 1, 0, null(), 0, null(), 0, null(), &mut weak) == 1);
    let sid = [0x101u32, 0x1000_0000, 0x1000];
    let label = [sid.as_ptr() as nt::Word, 0x20];
    assert!(SetTokenInformation(weak, 25, label.as_ptr().cast(), size_of_val(&label) as u32 + 12) == 1);
    let mut line = wide(&format!("{PROGRAM} {mode}"));
    assert!(CreateProcessAsUserW(weak, null(), line.as_mut_ptr(), 0, 0, 0, 0, 0, null(), &client::Startup::EMPTY, &mut made) == 1);
    CloseHandle(token);
    CloseHandle(weak);
    let [process, thread, _] = crate::api::started(&made);
    CloseHandle(thread);
    process
}
/// Hilfsprozess mit weniger Rechten: sieht, wo das Fenster seines Starters liegt, und sonst nichts.
pub unsafe fn helper(what: &str) -> u32 {
    let (window, wanted) = what.split_once(' ').unwrap();
    let window: u64 = window.parse().unwrap();
    assert!(look(window) == wanted && IsWindow(window) == 1, "{} statt {wanted}", look(window));
    assert!(FindWindowW(wide(NAME).as_ptr(), null()) == 0 && give(window, 0, 1, &pattern(5)) == 0);
    assert!(SetForegroundWindow(window) == 0 && PostMessageW(window, 0x400, 0, 0) == 0 && ShowWindow(window, 0) == 0);
    // Hineinzeichnen darf er, so machen es Browser. Was andere hineinzeichnen, sieht er nicht. Der Kernel prüft, was ankam.
    let dc = GetDC(window);
    assert!(dc != 0 && WindowFromDC(dc) == window && GetPixel(dc, 4, 4) == 0);
    let brush = CreateSolidBrush(0x56_3412);
    assert!(FillRect(dc, &[2, 2, 40, 30], brush) != 0 && GetPixel(dc, 4, 4) == 0x56_3412);
    assert!(ReleaseDC(window, dc) == 1 && GetWindowDC(window) == 0);
    12
}

/// Holt das verkleinerte Fenster des anderen Prozesses nach vorn. Das geht einmal, danach ist das eigene Recht verbraucht.
pub unsafe fn forward() {
    let other = find(0);
    assert!(give(other, 0, 7, &[]) == 1);
    assert!(SetForegroundWindow(other) == 1 && give(other, 0, 8, &[]) == 0);
    assert!(SetForegroundWindow(other) == 0 && give(other, 0, 7, &[]) == 1);
}

pub unsafe fn run() {
    assert!(FindWindowW(wide(NAME).as_ptr(), null()) == 0);
    let own = open("Absender", 0);
    let receiver = launch(PROGRAM, "briefe-warten");
    let other = find(own);
    assert!(FindWindowW(wide("nyubriefe").as_ptr(), null()) == own && FindWindowW(null(), wide("Empfänger").as_ptr()) == other);
    assert!(FindWindowExW(0, other, wide(NAME).as_ptr(), null()) == 0 && FindWindowW(wide("Anders").as_ptr(), null()) == 0);
    for length in [0, 1, 7, 8, 5000, 256 << 10] {
        assert!(give(other, own, 1, &pattern(length)) == length as i64 + 1000, "{length}");
    }
    assert!(give(other, own, 1, &pattern((256 << 10) + 1)) == 0);
    assert!(give(other, own, 2, &[]) == 1006);
    // Auch ein Fenster nur für Nachrichten bekommt Antwort, finden kann es aber nur, wer genau danach fragt.
    let hidden = CreateWindowExW(0, wide(NAME).as_ptr(), wide("Nur Nachrichten").as_ptr(), 0, 0, 0, 0, 0, -3i64 as u64, 0, 0, 0);
    assert!(hidden != 0 && FindWindowW(null(), wide("Nur Nachrichten").as_ptr()) != hidden);
    assert!(FindWindowExW(-3i64 as u64, 0, wide(NAME).as_ptr(), wide("Nur Nachrichten").as_ptr()) == hidden);
    assert!(FindWindowExW(-3i64 as u64, 0, wide(NAME).as_ptr(), wide("Absender").as_ptr()) == 0);
    assert!(ended(launch(PROGRAM, &format!("briefe-verborgen {hidden}"))) == 13);
    assert!(give(other, hidden, 2, &[]) == 1006 && give(other, hidden, 9, &[]) == 1 && give(other, own, 9, &[]) == 1);
    assert!(DestroyWindow(hidden) == 1 && IsWindow(hidden) == 0 && give(other, hidden, 9, &[]) == 0);
    assert!(is_trusted(other) && !is_trusted(own) && !is_trusted(1 << 4));

    // Lage und Zustand sieht dasselbe Programm. Mit weniger Rechten nur, wen der Besitzer des Fensters selbst gestartet hat.
    assert!(look(other).starts_with("2[0,0,") && look(other).ends_with("]100"), "{}", look(other));
    ShowWindow(own, 4);
    assert!(ended(launch_weak(&format!("briefe-helfer {own} {}", look(own)))) == 12);
    ShowWindow(own, 0);
    assert!(look(1 << 4) == "0[0,0,0,0][0,0,0,0]000" && ended(launch_weak(&format!("briefe-fremd {other}"))) == 10);

    // Alles andere bleibt draußen.
    let mut text = [0; 20];
    assert!(SendMessageW(other, 0x400, 1, 2) == 0 && GetLastError() == 1400 && PostMessageW(other, 0x400, 0, 0) == 0);
    assert!(PostMessageW(other, COPYDATA, 0, 0) == 0 && GetWindowTextW(other, text.as_mut_ptr(), 20) == 0);
    assert!(SetWindowTextW(other, wide("Anders").as_ptr()) == 0 && DestroyWindow(other) == 0);
    // Verstecken und wieder zeigen darf es, wer das andere Programm selbst gestartet hat, wie bei Windows. Es sagt, ob es vorher zu sehen war.
    assert!(ShowWindow(other, 0) == 1 && IsWindowVisible(other) == 0 && ShowWindow(other, 4) == 0 && IsWindowVisible(other) == 1);
    assert!(give(other, own, 6, &[]) == 0);

    let mut answer = 7;
    let slow = [4u64, 0, 0];
    assert!(SendMessageTimeoutW(other, COPYDATA, own, slow.as_ptr() as i64, 0, 20, &mut answer) == 0 && GetLastError() == 1460);
    assert!(SendMessageTimeoutW(other, COPYDATA, own, slow.as_ptr() as i64, 0, 9000, &mut answer) == 1 && answer == 9);

    // Eine Kopie ist ein anderes Programm, auch mit demselben Inhalt.
    assert!(CopyFileA(format!("{PROGRAM}\0").as_ptr(), format!("{COPY}\0").as_ptr(), 0) == 1);
    let ask = |program: &str, window: u64| ended(launch(program, &format!("briefe-fremd {window}")));
    assert!(ask(PROGRAM, other) == 11 && ask(COPY, other) == 10);
    // Verschwindet der Empfänger mittendrin, wartet niemand ewig.
    assert!(give(other, own, 3, &[]) == 0 && ended(receiver) == 5);
    assert!(FindWindowExW(0, own, wide(NAME).as_ptr(), null()) == 0 && give(other, own, 1, &[]) == 0);

    // Wer die Datei eines laufenden Programms ändert, ist nicht mehr dasselbe.
    let receiver = launch(COPY, "briefe-warten");
    while ask(COPY, 16) != 11 {
        Sleep(5);
    }
    let file = CreateFileA(format!("{COPY}\0").as_ptr(), 4, 7, 0, 3, 0, 0); // FILE_APPEND_DATA
    let mut used = 0;
    assert!(file != u64::MAX && WriteFile(file, b"x".as_ptr(), 1, &mut used, 0) == 1 && CloseHandle(file) == 1);
    assert!(ask(COPY, 16) == 10);
    assert!(TerminateProcess(receiver, 3) == 1 && ended(receiver) == 3);
    assert!(DeleteFileA(format!("{COPY}\0").as_ptr()) == 1 && DestroyWindow(own) == 1);
}
