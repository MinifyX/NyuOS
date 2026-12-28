// SPDX-License-Identifier: GPL-2.0-or-later
//! Wer am anderen Ende einer Pipe sitzt: `ImpersonateNamedPipeClient` und was der Client davon preisgibt. Läuft genauso auf echtem Windows,
//! `guise.txt` ist von dort.
use crate::wide;
use alloc::{format, string::String, vec};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateNamedPipeW(name: *const u16, open: u32, mode: u32, count: u32, out: u32, input: u32, time: u32,
        security: *const [nt::Word; 3]) -> u64;
    fn DisconnectNamedPipe(pipe: u64) -> i32;
    fn CreatePipe(read: *mut u64, write: *mut u64, security: *const [nt::Word; 3], size: u32) -> i32;
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: u64, how: u32, flags: u32, template: u64) -> u64;
    fn CreateEventW(security: u64, manual: i32, set: i32, name: *const u16) -> u64;
    fn ReadFile(file: u64, buffer: *mut u8, length: u32, count: *mut u32, overlapped: u64) -> i32;
    fn WriteFile(file: u64, buffer: *const u8, length: u32, count: *mut u32, overlapped: u64) -> i32;
    fn CloseHandle(handle: u64) -> i32;
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn ImpersonateNamedPipeClient(pipe: u64) -> i32;
    fn OpenProcessToken(process: u64, access: u32, token: *mut u64) -> i32;
    fn OpenThreadToken(thread: u64, access: u32, own: i32, token: *mut u64) -> i32;
    fn SetThreadToken(thread: *const u64, token: u64) -> i32;
    fn RevertToSelf() -> i32;
    fn GetSecurityInfo(handle: u64, kind: u32, parts: u32, owner: *mut *const u8, group: *mut *const u8, access: *mut *const u8,
        system: *mut *const u8, whole: *mut *mut u8) -> u32;
    fn LocalFree(memory: *mut u8) -> *mut u8;
    fn DuplicateToken(token: u64, level: u32, new: *mut u64) -> i32;
    fn CreateRestrictedToken(token: u64, flags: u32, deny: u32, denied: *const [nt::Word; 2], drop: u32, dropped: *const [u32; 3],
        limit: u32, limiting: *const [nt::Word; 2], new: *mut u64) -> i32;
    fn IsTokenRestricted(token: u64) -> i32;
    fn GetTokenInformation(token: u64, class: u32, data: *mut u8, size: u32, needed: *mut u32) -> i32;
}
const ALL: u32 = 0xf_01ff;
const ME: u64 = u64::MAX;
const THREAD: u64 = u64::MAX - 1;
const NAME: &str = r"\\.\pipe\nyu-ausweis";
/// Die Angabe, wie weit man vertreten werden darf, gilt nur zusammen mit diesem Zeichen.
const GIVEN: u32 = 0x10_0000;
const IDENTIFY: u32 = 0x1_0000;
const ACT: u32 = 0x2_0000;
const FULL: u32 = 0x3_0000;
/// Der Server sieht den Client so, wie er gerade ist, nicht so, wie er sich gemeldet hat.
const FOLLOW: u32 = 0x4_0000;
const READ: u32 = 0x8000_0000;
const WRITE: u32 = 0x4000_0000;

static mut SEEN: String = String::new();
macro_rules! say {
    ($($text:tt)*) => {{
        let line = format!($($text)*);
        let seen = &mut *&raw mut SEEN;
        seen.push_str(&line);
        seen.push('\n');
    }};
}
macro_rules! result {
    ($call:expr) => {{
        SetLastError(0);
        if $call != 0 { String::from("ja") } else { format!("Fehler {}", GetLastError()) }
    }};
}
unsafe fn number(token: u64, class: u32) -> String {
    let (mut value, mut size) = (0u32, 0);
    SetLastError(0);
    if GetTokenInformation(token, class, (&raw mut value).cast(), 4, &mut size) == 0 { format!("Fehler {}", GetLastError()) } else { format!("{value}") }
}
/// Kennung des Benutzers
unsafe fn user(token: u64) -> vec::Vec<u8> {
    let (mut data, mut size) = ([0u64; 32], 0);
    if GetTokenInformation(token, 1, data.as_mut_ptr().cast(), 256, &mut size) == 0 {
        return vec![];
    }
    let sid = data[0] as nt::Word as usize as *const u8;
    core::slice::from_raw_parts(sid, 8 + 4 * usize::from(*sid.add(1))).to_vec()
}
/// Als wen der Thread gerade auftritt
unsafe fn who(own: u64) -> String {
    let mut token = 0;
    let opened = result!(OpenThreadToken(THREAD, 8, 1, &mut token));
    if opened != "ja" {
        return opened;
    }
    let mut again = 0;
    let other = result!(OpenThreadToken(THREAD, 8, 0, &mut again));
    CloseHandle(again);
    SetLastError(0);
    let limited = IsTokenRestricted(token) != 0;
    let text = format!("Art {}, Stufe {}, {}, {}, ohne eigenes Recht: {other}", number(token, 8), number(token, 9),
        if user(token) == user(own) { "derselbe" } else { "ein anderer" }, if limited { "eingeschränkt" } else { "voll" });
    CloseHandle(token);
    text
}
/// Darf er in diesem Zustand etwas Neues öffnen?
unsafe fn acts() -> String {
    SetLastError(0);
    let file = CreateFileW(wide(r"C:\Windows").as_ptr(), 0x80, 7, 0, 3, 0x200_0000, 0);
    if file == u64::MAX {
        return format!("Fehler {}", GetLastError());
    }
    CloseHandle(file);
    "ja".into()
}
unsafe fn server(mode: u32) -> u64 {
    CreateNamedPipeW(wide(NAME).as_ptr(), 3, mode, 1, 512, 512, 0, core::ptr::null())
}
unsafe fn client(flags: u32) -> u64 {
    CreateFileW(wide(NAME).as_ptr(), READ | WRITE, 0, 0, 3, flags, 0)
}
unsafe fn owner(pipe: u64, kind: u32, parts: u32, me: &[u8]) -> String {
    let (mut found, mut list, mut whole) = (core::ptr::null(), core::ptr::null(), core::ptr::null_mut());
    let error = GetSecurityInfo(pipe, kind, parts, &mut found, core::ptr::null_mut(), &mut list, core::ptr::null_mut(), &mut whole);
    if error != 0 {
        return format!("{error}");
    }
    let same = !found.is_null() && core::slice::from_raw_parts(found, me.len()) == me;
    LocalFree(whole);
    format!("ich {same}, Liste {}", !list.is_null())
}
unsafe fn put(pipe: u64) -> String {
    result!(WriteFile(pipe, b"x".as_ptr(), 1, &mut 0, 0))
}
unsafe fn get(pipe: u64) -> String {
    let mut byte = 0;
    result!(ReadFile(pipe, &mut byte, 1, &mut 0, 0))
}
/// Einmal vertreten, ansehen, wieder ablegen
unsafe fn once(pipe: u64, own: u64) -> String {
    let answer = result!(ImpersonateNamedPipeClient(pipe));
    let text = format!("{answer}; {}; öffnen {}", who(own), acts());
    RevertToSelf();
    text
}

pub unsafe fn run() -> String {
    let mut own = 0;
    assert!(OpenProcessToken(ME, ALL, &mut own) != 0);
    // Eingeschränkt auf den eigenen Benutzer und jeden, kommt also noch an die Pipe.
    let everyone = [0x101u32, 0x100_0000, 0];
    let me = user(own);
    let mut aligned = [0u64; 12];
    core::ptr::copy_nonoverlapping(me.as_ptr(), aligned.as_mut_ptr().cast(), me.len());
    let limits = [[aligned.as_ptr() as nt::Word, 0], [everyone.as_ptr() as nt::Word, 0]];
    let (mut limited, mut mask) = (0, 0);
    assert!(CreateRestrictedToken(own, 0, 0, core::ptr::null(), 0, core::ptr::null(), 2, limits.as_ptr(), &mut limited) != 0);
    assert!(DuplicateToken(limited, 2, &mut mask) != 0);

    for (name, flags) in [("ohne Angabe", 0), ("namenlos", GIVEN), ("ausweisen", GIVEN | IDENTIFY), ("vertreten", GIVEN | ACT), ("weiterreichen", GIVEN | FULL),
        ("ausweisen, folgen", GIVEN | IDENTIFY | FOLLOW), ("Stufe ohne Zeichen", IDENTIFY), ("nur das Nötige", GIVEN | ACT | 0x8_0000)] {
        let pipe = server(0);
        let waiting = once(pipe, own);
        let other = client(flags);
        say!("{name}: ohne Client {waiting}");
        say!("  verbunden {}", once(pipe, own));
        say!("  geschrieben {}: {}", put(other), once(pipe, own));
        say!("  gelesen {}: {}", get(pipe), once(pipe, own));
        say!("  am Client {}", once(other, own));
        say!("  Client schreibt eingeschränkt: anziehen {}, {}", result!(SetThreadToken(core::ptr::null(), mask)), put(other));
        RevertToSelf();
        say!("  davor {}", once(pipe, own));
        say!("  gelesen {}: {}", get(pipe), once(pipe, own));
        put(other);
        get(pipe);
        say!("  danach {}", once(pipe, own));
        CloseHandle(other);
        say!("  Client weg {}", once(pipe, own));
        DisconnectNamedPipe(pipe);
        say!("  getrennt {}", once(pipe, own));
        CloseHandle(pipe);
    }
    // Wem die Pipe gehört, sagt sie beiden Seiten. Nur wer lesen darf, darf auch danach fragen.
    let pipe = server(0);
    let other = client(0);
    for (kind, parts) in [(1, 1), (1, 4), (1, 5), (6, 1), (6, 4), (6, 5)] {
        say!("Besitzer, Art {kind}, Teile {parts}: {} / {}", owner(pipe, kind, parts, &me), owner(other, kind, parts, &me));
    }
    CloseHandle(other);
    CloseHandle(pipe);
    // Der Client meldet sich schon eingeschränkt.
    for (name, flags) in [("fest", GIVEN | ACT), ("folgt", GIVEN | ACT | FOLLOW)] {
        let pipe = server(0);
        SetThreadToken(core::ptr::null(), mask);
        let other = client(flags);
        let error = GetLastError();
        RevertToSelf();
        say!("eingeschränkt gemeldet, {name}: {}", if other == ME { error } else { 0 });
        put(other);
        get(pipe);
        say!("  voll geschrieben {}", once(pipe, own));
        CloseHandle(other);
        CloseHandle(pipe);
    }
    // Der Client weist sich nur aus und öffnet dabei die Pipe.
    let (pipe, mut weak) = (server(0), 0);
    DuplicateToken(own, 1, &mut weak);
    SetThreadToken(core::ptr::null(), weak);
    let other = client(GIVEN | ACT);
    let error = GetLastError();
    RevertToSelf();
    say!("mit Ausweis gemeldet: {}", if other == ME { error } else { 0 });
    CloseHandle(other);
    CloseHandle(pipe);
    // Nachrichten: Reicht es, einen Teil gelesen zu haben? Und nachsehen, ohne zu lesen?
    let pipe = server(6);
    let other = client(0);
    WriteFile(other, b"abc".as_ptr(), 3, &mut 0, 0);
    say!("Nachricht {}: {}", get(pipe), once(pipe, own));
    // Wer schon jemanden vertritt, legt ihn bei einem Fehler nicht ab.
    SetThreadToken(core::ptr::null(), mask);
    say!("anderer: {}; {}", result!(ImpersonateNamedPipeClient(0x7ff0)), who(own));
    say!("eingeschränkt vertritt voll: {}; {}", result!(ImpersonateNamedPipeClient(pipe)), who(own));
    RevertToSelf();
    CloseHandle(other);
    CloseHandle(pipe);
    // Nur in eine Richtung
    let pipe = CreateNamedPipeW(wide(NAME).as_ptr(), 2, 0, 1, 512, 512, 0, core::ptr::null());
    let other = CreateFileW(wide(NAME).as_ptr(), READ, 0, 0, 3, 0, 0);
    say!("nur hinaus: {}", once(pipe, own));
    put(pipe);
    say!("  geschrieben {}", once(pipe, own));
    CloseHandle(other);
    CloseHandle(pipe);
    // Ohne Namen, und was keine Pipe ist
    let (mut read, mut write) = (0, 0);
    CreatePipe(&mut read, &mut write, core::ptr::null(), 0);
    put(write);
    get(read);
    say!("ohne Namen: {}, {}", once(read, own), once(write, own));
    CloseHandle(read);
    CloseHandle(write);
    let event = CreateEventW(0, 0, 0, core::ptr::null());
    let file = CreateFileW(wide(r"C:\Windows\System32\kernel32.dll").as_ptr(), READ, 7, 0, 3, 0, 0);
    say!("Ereignis {}, Datei {}, nichts {}", result!(ImpersonateNamedPipeClient(event)), result!(ImpersonateNamedPipeClient(file)), result!(ImpersonateNamedPipeClient(0)));
    for handle in [event, file, own, limited, mask, weak] {
        CloseHandle(handle);
    }
    (*&raw const SEEN).clone()
}
