// SPDX-License-Identifier: GPL-2.0-or-later
//! WinHTTP gegen den Webserver in `gegennetz.py`, mit und ohne TLS
use crate::{api::*, say, wide};
use alloc::{string::String, vec, vec::Vec};
use core::{ptr::{null, null_mut}, sync::atomic::{AtomicU64, Ordering::SeqCst}};

#[bridge::import]
#[link(name = "winhttp", kind = "raw-dylib")]
extern "system" {
    fn WinHttpOpen(agent: *const u16, access: u32, proxy: *const u16, bypass: *const u16, flags: u32) -> u64;
    fn WinHttpConnect(session: u64, host: *const u16, port: u16, reserved: u32) -> u64;
    fn WinHttpOpenRequest(connect: u64, method: *const u16, path: *const u16, version: *const u16, referrer: *const u16, accept: *const nt::Word, flags: u32) -> u64;
    fn WinHttpCloseHandle(handle: u64) -> i32;
    fn WinHttpSetOption(handle: u64, option: u32, buffer: *const u8, length: u32) -> i32;
    fn WinHttpQueryOption(handle: u64, option: u32, buffer: *mut u8, length: *mut u32) -> i32;
    fn WinHttpSetStatusCallback(handle: u64, callback: u64, filter: u32, reserved: u64) -> u64;
    fn WinHttpSendRequest(request: u64, headers: *const u16, length: u32, optional: *const u8, optional_length: u32, total: u32, context: u64) -> i32;
    fn WinHttpReceiveResponse(request: u64, reserved: u64) -> i32;
    fn WinHttpQueryHeaders(request: u64, level: u32, name: *const u16, buffer: *mut u8, length: *mut u32, index: *mut u32) -> i32;
    fn WinHttpCrackUrl(url: *const u16, length: u32, flags: u32, parts: *mut Parts) -> i32;
    fn WinHttpCreateUrl(parts: *const Parts, flags: u32, buffer: *mut u16, length: *mut u32) -> i32;
    fn WinHttpReadData(request: u64, buffer: *mut u8, length: u32, count: *mut u32) -> i32;
}
/// URL_COMPONENTS, Feld für Feld wie in winhttp.h
#[repr(C)]
struct Parts {
    size: u32,
    scheme: nt::Word,
    scheme_length: u32,
    kind: i32,
    host: nt::Word,
    host_length: u32,
    port: u16,
    user: nt::Word,
    user_length: u32,
    password: nt::Word,
    password_length: u32,
    path: nt::Word,
    path_length: u32,
    extra: nt::Word,
    extra_length: u32,
}
const ASYNC: u32 = 0x1000_0000;
const SECURE: u32 = 0x80_0000;

/// Was der Rückruf gemeldet hat, vier Bits je Meldung: 1 gesendet, 2 Antwort da, 3 gelesen, 4 Fehler, 5 geschlossen. Auch die Verbindung meldet sich ab.
static SEEN: AtomicU64 = AtomicU64::new(0);
static FAULTS: AtomicU64 = AtomicU64::new(0);
static EVENT: AtomicU64 = AtomicU64::new(0);
static BUFFER: AtomicU64 = AtomicU64::new(0);
#[bridge::callback]
unsafe extern "system" fn status(request: u64, _context: u64, status: u32, about: *const u32, _length: u32) {
    let sign = match status {
        0x40_0000 => 1,
        0x2_0000 => 2,
        0x8_0000 => 3,
        0x20_0000 => 4,
        0x800 => 5,
        0x1_0000 => {
            FAULTS.store((*about).into(), SeqCst);
            return;
        }
        _ => return,
    };
    _ = SEEN.try_update(SeqCst, SeqCst, |seen| Some(seen << 4 | sign));
    // So arbeiten echte Programme: Der nächste Schritt beginnt im Rückruf.
    let fine = match sign {
        1 => WinHttpReceiveResponse(request, 0),
        2 => WinHttpReadData(request, BUFFER.load(SeqCst) as *mut u8, 300_000, null_mut()),
        _ => 1,
    };
    assert!(fine == 1, "Fehler {}", GetLastError());
    if sign > 2 {
        SetEvent(EVENT.load(SeqCst));
    }
}

unsafe fn open(session: u64, host: &str, port: u16, method: &str, path: &str) -> [u64; 2] {
    let connect = WinHttpConnect(session, wide(host).as_ptr(), port, 0);
    let request = WinHttpOpenRequest(connect, wide(method).as_ptr(), wide(path).as_ptr(), null(), null(), null(), if port == 80 { 0 } else { SECURE });
    assert!(connect != 0 && request != 0, "Fehler {}", GetLastError());
    [request, connect]
}
unsafe fn close(handles: [u64; 2]) {
    assert!(handles.iter().all(|&handle| WinHttpCloseHandle(handle) == 1));
}
unsafe fn ask(request: u64, headers: &str, body: &[u8]) -> Result<Vec<u8>, u32> {
    let headers = wide(headers);
    let count = headers.len() as u32 - 1;
    if WinHttpSendRequest(request, if count > 0 { headers.as_ptr() } else { null() }, count, body.as_ptr(), body.len() as u32, body.len() as u32, 0) == 0 || WinHttpReceiveResponse(request, 0) == 0 {
        return Err(GetLastError());
    }
    let (mut all, mut part) = (Vec::new(), vec![0; 70_000]);
    loop {
        let mut count = 0;
        if WinHttpReadData(request, part.as_mut_ptr(), part.len() as u32, &mut count) == 0 {
            return Err(GetLastError());
        }
        if count == 0 {
            return Ok(all);
        }
        all.extend_from_slice(&part[..count as usize]);
    }
}
unsafe fn code(request: u64) -> u32 {
    let mut code = 0u32;
    assert!(WinHttpQueryHeaders(request, 0x2000_0000 | 19, null(), (&raw mut code).cast(), &mut 4, null_mut()) == 1);
    code
}
unsafe fn set(handle: u64, option: u32, value: u32) {
    assert!(WinHttpSetOption(handle, option, (&raw const value).cast(), 4) == 1, "Fehler {}", GetLastError());
}

unsafe fn urls() {
    let url = wide("https://nutzer@www.example.test:444/a/b?c#d");
    let mut parts: Parts = core::mem::zeroed();
    parts.size = size_of::<Parts>() as u32;
    (parts.scheme_length, parts.host_length, parts.user_length, parts.password_length, parts.path_length, parts.extra_length) = (1, 1, 1, 1, 1, 1);
    assert!(WinHttpCrackUrl(url.as_ptr(), 0, 0, &mut parts) == 1, "Fehler {}", GetLastError());
    let start = url.as_ptr() as nt::Word;
    assert!([(parts.scheme, parts.scheme_length), (parts.user, parts.user_length), (parts.host, parts.host_length), (parts.path, parts.path_length), (parts.extra, parts.extra_length)]
        == [(start, 5), (start + 16, 6), (start + 30, 16), (start + 70, 4), (start + 78, 4)] && (parts.kind, parts.port, parts.password_length) == (2, 444, 0));
    let (mut text, mut length) = ([0u16; 100], 100);
    assert!(WinHttpCreateUrl(&parts, 0, text.as_mut_ptr(), &mut length) == 1 && length == 43 && text[..44] == url[..]);
}

/// Zurückgezogene Zertifikate: ohne zu fragen, genau und so, dass Unbekanntes durchgeht. Was dabei falsch ist, sagt der Rückruf.
pub unsafe fn revoked() {
    let session = WinHttpOpen(wide("Probe/1").as_ptr(), 1, null(), null(), 0);
    assert!(session != 0 && WinHttpSetStatusCallback(session, status as *const () as u64, 0x1_0000, 0) == 0);
    const REVOKED: u64 = 4;
    const UNKNOWN: u64 = 1;
    for (host, strict, soft) in [("gut", 0, 0), ("gesperrt", REVOKED, REVOKED), ("fehlt", UNKNOWN, 0), ("ohne", UNKNOWN, 0), ("gefragt-gut", 0, 0),
        ("gefragt-gesperrt", REVOKED, REVOKED), ("unter-tot", REVOKED, REVOKED)] {
        // Die Leitung vom ersten Mal ist noch offen. Nehmen darf sie nur, wer auch nicht fragt.
        for (options, wanted) in [(&[][..], 0), (&[79][..], strict), (&[79, 155][..], soft)] {
            let request = open(session, &alloc::format!("{host}.test"), 443, "GET", "/echo");
            options.iter().for_each(|&option| set(request[0], option, 1));
            FAULTS.store(0, SeqCst);
            let result = ask(request[0], "", b"").map(drop);
            assert!(result == if wanted == 0 { Ok(()) } else { Err(12175) } && FAULTS.load(SeqCst) == wanted, "{host} {options:?}: {result:?} {:x}", FAULTS.load(SeqCst));
            close(request);
        }
    }
    assert!(WinHttpCloseHandle(session) == 1);
}

pub unsafe fn outside() {
    urls();
    let began = GetTickCount64();
    let session = WinHttpOpen(wide("Probe/1").as_ptr(), 1, null(), null(), 0);
    assert!(session != 0 && WinHttpSetStatusCallback(session, status as *const () as u64, 0x1_0000, 0) == 0);
    for port in [80, 443] {
        let request = open(session, "www.example.test", port, "POST", "/echo?a b");
        let got = ask(request[0], "X-Probe: 1", b"hallo").unwrap();
        assert!(String::from_utf8_lossy(&got) == "POST /echo?a%20b HTTP/1.1\r\nConnection: Keep-Alive\r\nUser-Agent: Probe/1\r\nX-Probe: 1\r\nContent-Length: 5\r\nHost: www.example.test\r\n\r\nhallo",
            "{}", String::from_utf8_lossy(&got));
        assert!(code(request[0]) == 200);
        close(request);
        let request = open(session, "www.example.test", port, "GET", "/gross");
        let got = ask(request[0], "", b"").unwrap();
        assert!(got.len() == 300_000 && got.iter().enumerate().all(|(at, &byte)| byte == (at % 251) as u8));
        close(request);
    }
    // Von offen zu verschlüsselt, mit Keks, gepackt und in Stücken
    let request = open(session, "www.example.test", 80, "GET", "/um");
    set(request[0], 118, 3);
    let got = String::from_utf8(ask(request[0], "", b"").unwrap()).unwrap();
    assert!(got.starts_with("GET /stueck HTTP/1.1\r\n") && got.contains("Cookie: weg=1\r\n"), "{got}");
    let mut url = [0u16; 100];
    assert!(WinHttpQueryOption(request[0], 34, url.as_mut_ptr().cast(), &mut 200) == 1 && url.starts_with(&wide("https://www.example.test/stueck")));
    close(request);
    // Ein Zertifikat für jemand anderen gilt nicht, außer das Programm will es so.
    let request = open(session, "falsch.test", 443, "GET", "/echo");
    assert!(ask(request[0], "", b"") == Err(12175) && FAULTS.load(SeqCst) == 0x10, "{:x}", FAULTS.load(SeqCst));
    close(request);
    let request = open(session, "falsch.test", 443, "GET", "/echo");
    set(request[0], 31, 0x1000);
    assert!(ask(request[0], "", b"").is_ok());
    close(request);
    // TLS 1.0 gibt es nur für den, der danach fragt.
    let request = open(session, "www.example.test", 444, "GET", "/echo");
    assert!(ask(request[0], "", b"") == Err(12175));
    close(request);
    let old = WinHttpOpen(null(), 1, null(), null(), 0);
    set(old, 84, 0x80);
    let request = open(old, "www.example.test", 444, "GET", "/echo");
    assert!(ask(request[0], "", b"").is_ok(), "Fehler {}", GetLastError());
    close(request);
    // Keine Antwort
    let request = open(session, "www.example.test", 443, "GET", "/lahm");
    set(request[0], 6, 300);
    assert!(ask(request[0], "", b"") == Err(12002));
    close(request);
    assert!(WinHttpCloseHandle(session) == 1 && WinHttpCloseHandle(old) == 1);

    let session = WinHttpOpen(null(), 1, null(), null(), ASYNC);
    WinHttpSetStatusCallback(session, status as *const () as u64, u32::MAX, 0);
    let mut buffer = vec![0u8; 300_000];
    EVENT.store(CreateEventA(0, 0, 0, null()), SeqCst);
    BUFFER.store(buffer.as_mut_ptr() as u64, SeqCst);
    let wait = || assert!(WaitForSingleObject(EVENT.load(SeqCst), 30_000) == 0, "{:x}", SEEN.load(SeqCst));
    for (path, seen, after) in [("/gross", 0x123, 0x1235), ("/lahm", 1, 0x145)] {
        SEEN.store(0, SeqCst);
        let request = open(session, "www.example.test", 443, "GET", path);
        assert!(WinHttpSendRequest(request[0], null(), 0, null(), 0, 0, 0) == 1);
        if path == "/gross" {
            wait();
        } else {
            while SEEN.load(SeqCst) != 1 {
                Sleep(10);
            }
            Sleep(50);
        }
        assert!(SEEN.load(SeqCst) == seen, "{:x}", SEEN.load(SeqCst));
        // Erst die Anfrage, dann die Verbindung: Untereinander haben die beiden keine feste Reihenfolge.
        assert!(WinHttpCloseHandle(request[0]) == 1);
        while SEEN.load(SeqCst) != after {
            wait();
        }
        assert!(WinHttpCloseHandle(request[1]) == 1 && SEEN.load(SeqCst) == after << 4 | 5, "{:x}", SEEN.load(SeqCst));
    }
    assert!(buffer.iter().enumerate().all(|(at, &byte)| byte == (at % 251) as u8));
    assert!(WinHttpCloseHandle(session) == 1);
    CloseHandle(EVENT.load(SeqCst));
    say!("Web: OK, {} ms", GetTickCount64() - began);
}
