// SPDX-License-Identifier: GPL-2.0-or-later
//! Verschlüsselt über SSPI: Das Programm hält die Leitung selbst, wie es etwa curl unter Windows tut.
use super::{address, closesocket, connect, recv, send, socket};
use crate::{say, sspi::*, wide};
use alloc::{format, vec, vec::Vec};
use core::ptr::{null, null_mut};
use nt::Word;

const EMPTY: Buffer = Buffer { size: 0, kind: 0, data: 0 };
fn buffer(kind: u32, bytes: &mut [u8]) -> Buffer {
    Buffer { size: bytes.len() as u32, kind, data: bytes.as_mut_ptr() as usize as Word }
}
struct Line {
    socket: u64,
    credentials: [Word; 2],
    context: [Word; 2],
    /// Vom Server, noch nicht verarbeitet
    raw: Vec<u8>,
}
impl Line {
    unsafe fn more(&mut self) -> bool {
        let mut part = [0u8; 5000];
        let count = recv(self.socket, part.as_mut_ptr(), part.len() as i32, 0);
        self.raw.extend_from_slice(&part[..count.max(0) as usize]);
        count > 0
    }
    /// Der Handschlag. Liefert den Fehler, wenn er nicht zustande kommt.
    unsafe fn open(host: &str, port: u16, versions: u32, flags: u32) -> Result<Line, u32> {
        let (code, credentials) = credentials(versions, flags, versions & 0x2000 != 0);
        assert!(code == 0, "{code:x}");
        let mut line = Line { socket: socket(2, 1, 6), credentials, context: [0; 2], raw: Vec::new() };
        assert!(connect(line.socket, &address([192, 0, 2, 200], port), 16) == 0);
        let host = wide(host);
        let mut is_first = true;
        loop {
            let mut given = [buffer(2, &mut line.raw), EMPTY];
            let mut answer = [Buffer { kind: 2, ..EMPTY }];
            let list = Buffers::of(&mut given);
            let (old, input) = if is_first { (null(), null()) } else { (&raw const line.context, &raw const list) };
            let code = InitializeSecurityContextW(&line.credentials, old, host.as_ptr(), 0x811c, 0, 0, input, 0, &mut line.context, &Buffers::of(&mut answer), &mut 0, &mut [0; 2]);
            is_first = false;
            if answer[0].size != 0 {
                let place = answer[0].data as usize as *mut u8;
                assert!(send(line.socket, place, answer[0].size as i32, 0) == answer[0].size as i32);
                FreeContextBuffer(place);
            }
            match code {
                0x8009_0318 => assert!(line.more(), "Leitung zu"),
                0 | 0x9_0312 => {
                    let rest = if given[1].kind == 5 { given[1].size as usize } else { 0 };
                    line.raw.drain(..line.raw.len() - rest);
                    if code == 0 {
                        return Ok(line);
                    }
                    assert!(rest > 0 || line.more(), "Leitung zu");
                }
                _ => return Err(code),
            }
        }
    }
    unsafe fn ask(&mut self, path: &str, length: usize) -> Vec<u8> {
        let mut sizes = [0u32; 5];
        assert!(QueryContextAttributesW(&self.context, 4, sizes.as_mut_ptr().cast()) == 0);
        let mut text = format!("GET {path} HTTP/1.1\r\nHost: www.example.test\r\n\r\n").into_bytes();
        let (mut head, mut tail) = (vec![0; sizes[0] as usize], vec![0; sizes[1] as usize]);
        let mut parts = [buffer(7, &mut head), buffer(1, &mut text), buffer(6, &mut tail), EMPTY];
        assert!(EncryptMessage(&self.context, 0, &Buffers::of(&mut parts), 0) == 0);
        for part in &parts[..3] {
            assert!(send(self.socket, part.data as usize as *const u8, part.size as i32, 0) == part.size as i32);
        }
        let mut out = Vec::new();
        while out.len() < length {
            let mut parts = [buffer(1, &mut self.raw), EMPTY, EMPTY, EMPTY];
            let code = DecryptMessage(&self.context, &Buffers::of(&mut parts), 0, null_mut());
            if code == 0x8009_0318 {
                assert!(self.more(), "Leitung zu");
                continue;
            }
            assert!(code == 0 || code == 0x9_0321, "{code:x}");
            for part in parts.iter().filter(|part| part.kind == 1) {
                out.extend_from_slice(core::slice::from_raw_parts(part.data as usize as *const u8, part.size as usize));
            }
            let rest = parts.iter().find(|part| part.kind == 5).map_or(0, |part| part.size as usize);
            self.raw.drain(..self.raw.len() - rest);
            if code != 0 {
                // Eine Nachricht nach dem Handschlag
                let mut given = [buffer(2, &mut self.raw), EMPTY];
                let mut answer = [Buffer { kind: 2, ..EMPTY }];
                let code = InitializeSecurityContextW(&self.credentials, &self.context, null(), 0x811c, 0, 0, &Buffers::of(&mut given), 0, null_mut(), &Buffers::of(&mut answer),
                    &mut 0, &mut [0; 2]);
                assert!(code == 0 && answer[0].size == 0, "{code:x}");
                let rest = if given[1].kind == 5 { given[1].size as usize } else { 0 };
                self.raw.drain(..self.raw.len() - rest);
            }
        }
        out
    }
}
impl Drop for Line {
    fn drop(&mut self) {
        unsafe {
            if self.context != [0; 2] {
                assert!(DeleteSecurityContext(&self.context) == 0);
            }
            assert!(FreeCredentialsHandle(&self.credentials) == 0 && closesocket(self.socket) == 0);
        }
    }
}
pub unsafe fn outside() {
    for (port, versions, protocol) in [(443, 0x2800, 0x2000), (443, 0x800, 0x800), (444, 0x80, 0x80)] {
        let mut line = Line::open("www.example.test", port, versions, 0).unwrap_or_else(|code| panic!("{versions:x}: {code:x}"));
        let mut about = [0u32; 7];
        assert!(QueryContextAttributesW(&line.context, 0x5a, about.as_mut_ptr().cast()) == 0 && about[0] == protocol, "{about:x?}");
        let got = line.ask("/echo", 60);
        assert!(got.starts_with(b"HTTP/1.1 200 OK\r\n") && got.ends_with(b"GET /echo HTTP/1.1\r\nHost: www.example.test\r\n\r\n"), "{}", alloc::string::String::from_utf8_lossy(&got));
        let head = b"HTTP/1.1 200 OK\r\nContent-Length: 300000\r\n\r\n";
        let got = line.ask("/gross", head.len() + 300_000);
        assert!(got.starts_with(head) && got[head.len()..].iter().enumerate().all(|(at, &byte)| byte == (at % 251) as u8));
    }
    // Falscher Name, außer das Programm prüft selbst. Und ein Server, der nur Altes kann.
    let code = |host, port, flags| Line::open(host, port, 0x2800, flags).err();
    assert!(code("falsch.test", 443, 0) == Some(0x8009_0322) && code("falsch.test", 443, 8).is_none() && code("falsch.test", 443, 4).is_none());
    let refused = code("www.example.test", 444, 0);
    assert!(matches!(refused, Some(0x8009_0302 | 0x8009_0326 | 0x8009_0331)), "{refused:x?}");
    say!("SSPI: OK");
}
pub unsafe fn revoked() {
    // Zurückgezogene Zertifikate: der ganze Weg ohne die Wurzel, dasselbe, wenn Unbekanntes egal ist, nur das eigene, und ohne Prüfung
    const ALL: u32 = 0x400;
    const OWN: u32 = 0x100;
    const FORGIVE: u32 = 0x800 | 0x1000;
    let (revoked, unnamed, offline) = (Some(0x8009_2010), Some(0x8009_2012), Some(0x8009_2013));
    for (host, strict, soft, own) in [("gut", None, None, None), ("gesperrt", revoked, revoked, revoked), ("fehlt", offline, None, offline), ("ohne", unnamed, None, unnamed),
        ("gefragt-gesperrt", revoked, revoked, revoked), ("unter-tot", revoked, revoked, unnamed)] {
        let host = format!("{host}.test");
        let found = [ALL, ALL | FORGIVE, OWN, 0].map(|flags| Line::open(&host, 443, 0x2800, flags).err());
        assert!(found == [strict, soft, own, None], "{host}: {found:x?}");
    }
}
