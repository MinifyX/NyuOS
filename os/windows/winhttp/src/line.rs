// SPDX-License-Identifier: GPL-2.0-or-later
//! Eine Verbindung zum Server: ein Socket, der nie blockiert, und darüber vielleicht TLS
use crate::{errors::*, sys};
use alloc::{format, string::String, vec, vec::Vec};
use core::ptr::{null, null_mut};
use tls::{Client, Fault, Setup};

/// ADDRINFOW
#[repr(C)]
struct Info {
    flags: i32,
    family: i32,
    kind: i32,
    protocol: i32,
    length: usize,
    name: *const u16,
    address: *const u8,
    next: *const Info,
}
#[bridge::import]
#[link(name = "ws2_32", kind = "raw-dylib")]
extern "system" {
    fn WSAStartup(version: u16, data: *mut u8) -> i32;
    fn WSAGetLastError() -> i32;
    fn GetAddrInfoW(name: *const u16, service: *const u16, hints: *const Info, found: *mut *const Info) -> i32;
    fn FreeAddrInfoW(list: *const Info);
    fn GetNameInfoW(address: *const u8, length: i32, host: *mut u16, room: u32, service: *mut u16, service_room: u32, flags: i32) -> i32;
    fn socket(family: i32, kind: i32, protocol: i32) -> u64;
    fn connect(socket: u64, address: *const u8, length: i32) -> i32;
    fn closesocket(socket: u64) -> i32;
    fn setsockopt(socket: u64, level: i32, name: i32, value: *const i32, length: i32) -> i32;
    fn send(socket: u64, bytes: *const u8, length: i32, flags: i32) -> i32;
    fn recv(socket: u64, bytes: *mut u8, length: i32, flags: i32) -> i32;
    fn WSAEventSelect(socket: u64, event: u64, events: i32) -> i32;
    fn WSAEnumNetworkEvents(socket: u64, event: u64, found: *mut [i32; 11]) -> i32;
}
const WOULD_BLOCK: i32 = 10035;
const READ: i32 = 1;
const WRITE: i32 = 2;
const CONNECT: i32 = 16;
const CLOSE: i32 = 32;
const BUFFER: usize = 1 << 16;

/// Was beim Verbinden passiert. Programme bekommen das gemeldet.
pub enum News<'a> {
    Resolving(&'a str),
    Resolved(&'a str),
    Connecting(&'a str),
    Connected(&'a str),
}
/// Bis wann gewartet wird, und was vorher unterbricht
#[derive(Clone, Copy)]
pub struct Patience {
    pub cancel: u64,
    /// `None` wartet, so lange es dauert.
    pub until: Option<u64>,
}
impl Patience {
    /// `time` in Millisekunden, 0 oder weniger heißt ohne Grenze.
    pub fn new(cancel: u64, time: i32) -> Self {
        Patience { cancel, until: (time > 0).then(|| sys::ticks() + time as u64) }
    }
    /// Wartet, bis sich an der Verbindung etwas tut.
    fn wait(&self, event: u64) -> Result<(), u32> {
        let left = self.until.map_or(60_000, |until| until.saturating_sub(sys::ticks()).min(60_000));
        if left == 0 {
            return Err(TIMEOUT);
        }
        let handles = [self.cancel as nt::Word, event as nt::Word];
        if unsafe { sys::WaitForMultipleObjects(2, handles.as_ptr(), 0, left as u32) } == 0 { Err(OPERATION_CANCELLED) } else { Ok(()) }
    }
}

pub struct Line {
    socket: u64,
    event: u64,
    tls: Option<Client>,
    /// Angekommen und noch nicht abgeholt
    pub input: Vec<u8>,
    /// Es kann etwas zum Lesen da sein.
    readable: bool,
    /// Der Server schickt nichts mehr.
    pub ended: bool,
    buffer: Vec<u8>,
}
impl Drop for Line {
    fn drop(&mut self) {
        if let Some(tls) = &mut self.tls {
            tls.hang_up();
            let bytes = core::mem::take(tls.outgoing());
            unsafe { send(self.socket, bytes.as_ptr(), bytes.len() as i32, 0) };
        }
        unsafe {
            closesocket(self.socket);
            client::kernel32::CloseHandle(self.event);
        }
    }
}
impl Line {
    pub fn open(host: &str, port: u16, cancel: u64, time: i32, tell: &dyn Fn(News)) -> Result<Line, u32> {
        unsafe {
            WSAStartup(0x202, [0u8; 512].as_mut_ptr());
            tell(News::Resolving(host));
            let hints = Info { flags: 0, family: 0, kind: 1, protocol: 6, length: 0, name: null(), address: null(), next: null() };
            let mut list = null();
            if GetAddrInfoW(sys::wide(host).as_ptr(), sys::wide(&format!("{port}")).as_ptr(), &hints, &mut list) != 0 {
                return Err(NAME_NOT_RESOLVED);
            }
            let mut infos = Vec::new();
            let mut next = list;
            while let Some(info) = next.as_ref() {
                infos.push(info);
                next = info.next;
            }
            let result = Self::reach(&infos, cancel, time, tell);
            FreeAddrInfoW(list);
            result
        }
    }
    /// Eine Adresse nach der anderen. Jede bekommt ihren Anteil der Zeit, sonst käme nach einer toten keine mehr dran.
    unsafe fn reach(infos: &[&Info], cancel: u64, time: i32, tell: &dyn Fn(News)) -> Result<Line, u32> {
        let mut last = NAME_NOT_RESOLVED;
        for (at, info) in infos.iter().enumerate() {
            let name = name(info);
            if at == 0 {
                tell(News::Resolved(&name));
            }
            tell(News::Connecting(&name));
            let socket = socket(info.family, info.kind, info.protocol);
            if socket == client::NO_HANDLE {
                last = CANNOT_CONNECT;
                continue;
            }
            // Ab hier räumt `Drop` auf.
            let mut line = Line { socket, event: sys::CreateEventW(0, 0, 0, null()), tls: None, input: Vec::new(), readable: true, ended: false, buffer: vec![0; BUFFER] };
            match line.connect(info, Patience::new(cancel, if time > 0 { (time / infos.len() as i32).max(1) } else { 0 })) {
                Ok(()) => {
                    tell(News::Connected(&name));
                    setsockopt(socket, 6, 1, &1, 4); // Kleine Pakete sollen nicht warten.
                    return Ok(line);
                }
                Err(OPERATION_CANCELLED) => return Err(OPERATION_CANCELLED),
                Err(error) => last = error,
            }
        }
        Err(last)
    }
    unsafe fn connect(&mut self, info: &Info, patience: Patience) -> Result<(), u32> {
        if WSAEventSelect(self.socket, self.event, READ | WRITE | CONNECT | CLOSE) != 0 {
            return Err(CANNOT_CONNECT);
        }
        if connect(self.socket, info.address, info.length as i32) == 0 {
            return Ok(());
        }
        if WSAGetLastError() != WOULD_BLOCK {
            return Err(CANNOT_CONNECT);
        }
        loop {
            patience.wait(self.event)?;
            let found = self.events();
            if found[0] & CONNECT != 0 {
                return if found[1 + 4] == 0 { Ok(()) } else { Err(CANNOT_CONNECT) };
            }
        }
    }
    fn events(&mut self) -> [i32; 11] {
        let mut found = [0; 11];
        unsafe { WSAEnumNetworkEvents(self.socket, self.event, &mut found) };
        self.readable |= found[0] & (READ | CLOSE) != 0;
        found
    }
    /// Verschlüsselt ab jetzt. Im Fehler stehen auch alle Mängel am Zertifikat.
    pub fn secure(&mut self, host: &str, setup: Setup, patience: Patience) -> Result<(), (u32, Option<Fault>, Vec<zert::Fault>)> {
        let mut tls = Client::new(host, setup).map_err(|fault| (SECURE_FAILURE, Some(fault), Vec::new()))?;
        let plain = |error| (error, None, Vec::new());
        self.input.clear();
        loop {
            let out = core::mem::take(tls.outgoing());
            self.push(&out, patience).map_err(plain)?;
            if tls.is_open() {
                self.input = core::mem::take(tls.incoming());
                self.tls = Some(tls);
                return Ok(());
            }
            let count = self.pull(patience).map_err(plain)?;
            let result = if count == 0 { tls.end() } else { tls.feed(&self.buffer[..count]) };
            if let Err(fault) = result {
                // Der Server soll erfahren, woran es lag.
                let out = core::mem::take(tls.outgoing());
                let _ = self.push(&out, Patience { until: Some(sys::ticks() + 100), ..patience });
                return Err((SECURE_FAILURE, Some(fault), tls.complaints().to_vec()));
            }
        }
    }
    pub fn tls(&self) -> Option<&Client> {
        self.tls.as_ref()
    }
    pub fn send(&mut self, bytes: &[u8], patience: Patience) -> Result<(), u32> {
        // In Teilen, damit große Mengen nicht doppelt im Speicher liegen
        for part in bytes.chunks(1 << 18) {
            match &mut self.tls {
                Some(tls) => {
                    tls.write(part).map_err(|_| CONNECTION_ERROR)?;
                    let out = core::mem::take(tls.outgoing());
                    self.push(&out, patience)?;
                }
                None => self.push(part, patience)?,
            }
        }
        Ok(())
    }
    /// Wartet, bis etwas ankommt. `false`: Es kommt nichts mehr.
    pub fn fill(&mut self, patience: Patience) -> Result<bool, u32> {
        let before = self.input.len();
        while !self.ended && self.input.len() == before {
            let count = self.pull(patience)?;
            match &mut self.tls {
                None => {
                    self.ended = count == 0;
                    self.input.extend_from_slice(&self.buffer[..count]);
                }
                Some(tls) => {
                    if count > 0 {
                        tls.feed(&self.buffer[..count]).map_err(|_| CONNECTION_ERROR)?;
                    }
                    self.ended = count == 0 || tls.is_closed();
                    self.input.append(tls.incoming());
                    let out = core::mem::take(tls.outgoing());
                    if !self.ended {
                        self.push(&out, patience)?;
                    }
                }
            }
        }
        Ok(self.input.len() > before)
    }
    /// Taugt die Verbindung noch für eine weitere Anfrage? Kam von selbst etwas an, dann nicht.
    pub fn is_fresh(&mut self) -> bool {
        self.events();
        if self.readable {
            let count = unsafe { recv(self.socket, self.buffer.as_mut_ptr(), BUFFER as i32, 0) };
            if count >= 0 || unsafe { WSAGetLastError() } != WOULD_BLOCK {
                // TLS 1.3 schickt nach dem Handschlag noch Belege für später. Die gehören dazu.
                let fine = count > 0 && self.tls.as_mut().is_some_and(|tls| tls.feed(&self.buffer[..count as usize]).is_ok() && !tls.is_closed() && tls.incoming().is_empty());
                return fine && self.input.is_empty();
            }
            self.readable = false;
        }
        !self.ended && self.input.is_empty()
    }

    fn push(&mut self, bytes: &[u8], patience: Patience) -> Result<(), u32> {
        let mut at = 0;
        while at < bytes.len() {
            match unsafe { send(self.socket, bytes[at..].as_ptr(), (bytes.len() - at).min(1 << 20) as i32, 0) } {
                count @ 1.. => at += count as usize,
                _ if unsafe { WSAGetLastError() } == WOULD_BLOCK => {
                    patience.wait(self.event)?;
                    self.events();
                }
                _ => return Err(CONNECTION_ERROR),
            }
        }
        Ok(())
    }
    /// Liest in `buffer`. 0 heißt, der Server ist fertig.
    fn pull(&mut self, patience: Patience) -> Result<usize, u32> {
        loop {
            if self.readable {
                match unsafe { recv(self.socket, self.buffer.as_mut_ptr(), BUFFER as i32, 0) } {
                    count @ 0.. => return Ok(count as usize),
                    _ if unsafe { WSAGetLastError() } == WOULD_BLOCK => self.readable = false,
                    _ => return Err(CONNECTION_ERROR),
                }
            }
            patience.wait(self.event)?;
            self.events();
        }
    }
}
unsafe fn name(info: &Info) -> String {
    const NUMERIC: i32 = 2;
    let mut text = [0u16; 80];
    match GetNameInfoW(info.address, info.length as i32, text.as_mut_ptr(), 80, null_mut(), 0, NUMERIC) {
        0 => sys::text(text.as_ptr(), u32::MAX),
        _ => String::new(),
    }
}
