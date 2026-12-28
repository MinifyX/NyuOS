// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Verbindung: ein Socket, der nie blockiert, und dahinter das Protokoll
use crate::{fail, options::Options, random, sys, Fail};
use alloc::{format, string::String, vec, vec::Vec};
use core::ptr::{null, null_mut};
use ssh::{Client, Event};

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
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateEventW(security: u64, manual: i32, set: i32, name: *const u16) -> u64;
    fn WaitForMultipleObjects(count: u32, handles: *const nt::Word, all: i32, milliseconds: u32) -> u32;
}
const WOULD_BLOCK: i32 = 10035;
const TIMED_OUT: u32 = 10060;
const READ: i32 = 1;
const WRITE: i32 = 2;
const CONNECT: i32 = 16;
const CLOSE: i32 = 32;

pub struct Session {
    pub client: Client,
    /// Adresse, mit der es geklappt hat
    pub address: String,
    socket: u64,
    event: u64,
    /// Es kann etwas zum Lesen da sein.
    readable: bool,
    buffer: Vec<u8>,
    /// Zuletzt kam etwas vom Server.
    heard: u64,
    alive: (u64, u32),
    /// Bis dahin muss die Verbindung stehen.
    pub deadline: Option<u64>,
}
impl Session {
    /// Verbindet. `known`: Arten von Schlüsseln, die für diesen Server schon bekannt sind
    pub fn open(host: &str, port: u16, user: &str, known: &[&str], options: &Options) -> Result<Session, Fail> {
        unsafe {
            WSAStartup(0x202, [0u8; 512].as_mut_ptr());
            let hints = Info { flags: 0, family: options.family, kind: 1, protocol: 6, length: 0, name: null(), address: null(), next: null() };
            let mut found = null();
            let error = GetAddrInfoW(sys::wide(host).as_ptr(), sys::wide(&format!("{port}")).as_ptr(), &hints, &mut found);
            if error != 0 {
                return fail(format!("„{host}“ wurde nicht gefunden: {}", sys::message(error as u32)));
            }
            let event = CreateEventW(0, 0, 0, null());
            let (deadline, mut last) = (sys::ticks() + options.patience.min(1 << 30) * 1000, 0);
            while let Some(info) = found.as_ref() {
                found = info.next;
                match reach(info, event, deadline) {
                    Ok(socket) => {
                        setsockopt(socket, 6, 1, &1, 4); // Tasten sollen nicht warten.
                        return Ok(Session { client: Client::new(random, user, known), address: name(info), socket, event, readable: true, buffer: vec![0; 1 << 16],
                            heard: sys::ticks(), alive: (options.alive * 1000, options.alive_most), deadline: Some(deadline) });
                    }
                    Err(error) => last = error,
                }
            }
            fail(format!("Keine Verbindung zu {host}, Port {port}: {}", sys::message(last)))
        }
    }
    /// Das nächste Ereignis, egal wie lange es dauert
    pub fn event(&mut self) -> Result<Event, Fail> {
        loop {
            if let Some(event) = self.client.next()? {
                return Ok(event);
            }
            self.step(None, None)?;
        }
    }
    /// Schickt und empfängt, was gerade geht. Gibt es nichts zu tun, wartet es, höchstens `time` Millisekunden oder auf `other`.
    pub fn step(&mut self, other: Option<u64>, time: Option<u64>) -> Result<(), Fail> {
        const LOST: &str = "Die Verbindung ist abgerissen.";
        let now = sys::ticks();
        self.client.tick(now);
        let was_full = self.client.is_full();
        let silence = now.saturating_sub(self.heard);
        if self.alive.0 > 0 && silence >= self.alive.0 {
            if self.client.ping() > self.alive.1 {
                return fail("Der Server antwortet nicht mehr.");
            }
            self.heard = now;
        }
        let out = self.client.outgoing();
        let mut sent = 0;
        while sent < out.len() {
            match unsafe { send(self.socket, out[sent..].as_ptr(), (out.len() - sent).min(1 << 20) as i32, 0) } {
                count @ 1.. => sent += count as usize,
                _ if unsafe { WSAGetLastError() } == WOULD_BLOCK => break,
                // Vielleicht hat der Server noch etwas gesagt, das sagt gleich `recv`.
                _ => {
                    sent = out.len();
                    self.readable = true;
                }
            }
        }
        out.drain(..sent);
        let is_full = self.client.is_full();
        if self.readable && !is_full {
            match unsafe { recv(self.socket, self.buffer.as_mut_ptr(), self.buffer.len() as i32, 0) } {
                count @ 1.. => {
                    self.heard = now;
                    self.client.feed(&self.buffer[..count as usize]);
                    return Ok(());
                }
                0 => return fail(LOST),
                _ => match unsafe { WSAGetLastError() } {
                    WOULD_BLOCK => self.readable = false,
                    error => return fail(format!("{LOST} {}", sys::message(error as u32))),
                },
            }
        }
        // Es hat sich gestaut, und jetzt nicht mehr: Vielleicht liegt schon etwas bereit.
        if was_full && !is_full {
            return Ok(());
        }
        // Mindestens jede Minute nachsehen, ob neue Schlüssel fällig sind
        let mut wait = time.unwrap_or(60_000).min(60_000);
        if self.alive.0 > 0 {
            wait = wait.min((self.heard + self.alive.0).saturating_sub(now));
        }
        if let Some(deadline) = self.deadline {
            if now >= deadline {
                return fail(format!("Der Server meldet sich nicht. {}", sys::message(TIMED_OUT)));
            }
            wait = wait.min(deadline - now);
        }
        let handles = [self.event as nt::Word, other.unwrap_or_default() as nt::Word];
        unsafe {
            if WaitForMultipleObjects(1 + u32::from(other.is_some()), handles.as_ptr(), 0, wait as u32) == 0 {
                let mut found = [0; 11];
                WSAEnumNetworkEvents(self.socket, self.event, &mut found);
                self.readable |= found[0] & (READ | CLOSE) != 0;
            }
        }
        Ok(())
    }
    /// Verabschiedet sich. Kommt das nicht mehr an, ist es auch gut.
    pub fn close(mut self) {
        self.client.hang_up();
        let end = sys::ticks() + 500;
        while !self.client.outgoing().is_empty() && sys::ticks() < end {
            (self.readable, self.deadline) = (false, None);
            if self.step(None, Some(50)).is_err() {
                break;
            }
        }
        unsafe { closesocket(self.socket) };
    }
}
unsafe fn name(info: &Info) -> String {
    let mut text = [0u16; 80];
    const NUMERIC: i32 = 2;
    match GetNameInfoW(info.address, info.length as i32, text.as_mut_ptr(), 80, null_mut(), 0, NUMERIC) {
        0 => sys::from_wide(text.as_ptr()),
        _ => String::new(),
    }
}
/// Verbindet mit einer Adresse. Danach blockiert der Socket nicht mehr und meldet sich über `event`.
unsafe fn reach(info: &Info, event: u64, deadline: u64) -> Result<u64, u32> {
    let socket = socket(info.family, info.kind, info.protocol);
    if socket == sys::NONE {
        return Err(WSAGetLastError() as u32);
    }
    let result = (|| {
        if WSAEventSelect(socket, event, READ | WRITE | CONNECT | CLOSE) != 0 {
            return Err(WSAGetLastError() as u32);
        }
        if connect(socket, info.address, info.length as i32) == 0 {
            return Ok(socket);
        }
        match WSAGetLastError() {
            WOULD_BLOCK => {}
            error => return Err(error as u32),
        }
        loop {
            let left = deadline.saturating_sub(sys::ticks());
            if left == 0 {
                return Err(TIMED_OUT);
            }
            WaitForMultipleObjects(1, &(event as nt::Word), 0, left.min(60_000) as u32);
            let mut found = [0; 11];
            WSAEnumNetworkEvents(socket, event, &mut found);
            if found[0] & CONNECT != 0 {
                return if found[1 + 4] == 0 { Ok(socket) } else { Err(found[1 + 4] as u32) };
            }
        }
    })();
    if result.is_err() {
        closesocket(socket);
    }
    result
}
