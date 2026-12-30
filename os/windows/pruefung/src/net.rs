// SPDX-License-Identifier: GPL-2.0-or-later
//! Winsock: erst innerhalb des Rechners, dann mit dem kleinen Netz aus `gegennetz.py`
use crate::{api::*, say, wide};
use alloc::{vec, vec::Vec};
use core::{ptr::{null, null_mut}, sync::atomic::{AtomicU32, Ordering::SeqCst}};
use gui::{CreateWindowExW, DestroyWindow};

type Address = [u8; 16];
#[bridge::import]
#[link(name = "ws2_32", kind = "raw-dylib")]
extern "system" {
    fn WSAStartup(version: u16, data: *mut u8) -> u32;
    fn WSACleanup() -> i32;
    fn WSAGetLastError() -> u32;
    fn socket(family: i32, kind: i32, protocol: i32) -> u64;
    fn closesocket(s: u64) -> i32;
    fn bind(s: u64, address: *const Address, length: i32) -> i32;
    fn listen(s: u64, waiting: i32) -> i32;
    fn accept(s: u64, address: *mut Address, length: *mut i32) -> u64;
    fn connect(s: u64, address: *const Address, length: i32) -> i32;
    fn getsockname(s: u64, address: *mut Address, length: *mut i32) -> i32;
    fn getpeername(s: u64, address: *mut Address, length: *mut i32) -> i32;
    fn send(s: u64, data: *const u8, length: i32, flags: u32) -> i32;
    fn sendto(s: u64, data: *const u8, length: i32, flags: u32, to: *const Address, to_length: i32) -> i32;
    fn recv(s: u64, data: *mut u8, room: i32, flags: u32) -> i32;
    fn recvfrom(s: u64, data: *mut u8, room: i32, flags: u32, from: *mut Address, length: *mut i32) -> i32;
    fn shutdown(s: u64, how: i32) -> i32;
    fn select(count: i32, readable: *mut Set, writable: *mut Set, failed: *mut Set, timeout: *const [i32; 2]) -> i32;
    fn WSAPoll(all: *mut Poll, number: u32, time: i32) -> i32;
    fn ioctlsocket(s: u64, command: u32, argument: *mut u32) -> i32;
    fn setsockopt(s: u64, level: i32, name: i32, value: *const u32, length: i32) -> i32;
    fn getsockopt(s: u64, level: i32, name: i32, value: *mut u32, length: *mut i32) -> i32;
    fn WSACreateEvent() -> u64;
    fn WSACloseEvent(event: u64) -> i32;
    fn WSAEventSelect(s: u64, event: u64, events: u32) -> i32;
    fn WSAEnumNetworkEvents(s: u64, event: u64, target: *mut [i32; 11]) -> i32;
    fn WSAAsyncSelect(s: u64, window: u64, message: u32, events: u32) -> i32;
    fn WSASend(s: u64, buffers: *const Part, number: u32, sent: *mut u32, flags: u32, overlapped: u64, routine: u64) -> i32;
    fn getaddrinfo(node: *const u8, port: *const u8, hints: *const Info, target: *mut *mut Info) -> u32;
    fn freeaddrinfo(list: *mut Info);
    fn getnameinfo(address: *const Address, length: i32, host: *mut u8, host_room: u32, port: *mut u8, port_room: u32, flags: u32) -> u32;
    fn gethostbyname(name: *const u8) -> *const Host;
    fn getservbyname(name: *const u8, protocol: *const u8) -> *const Service;
    fn inet_ntoa(address: u32) -> *const u8;
    fn WSAStringToAddressA(text: *const u8, family: i32, protocol: u64, address: *mut Address, length: *mut i32) -> i32;
    fn WSADuplicateSocketW(s: u64, process: u32, info: *mut u8) -> i32;
    fn WSAIoctl(s: u64, code: u32, input: *const u8, input_length: u32, output: *mut u64, output_length: u32, got: *mut u32, overlapped: u64,
        routine: u64) -> i32;
    fn inet_pton(family: i32, text: *const u8, target: *mut [u8; 4]) -> i32;
    fn inet_ntop(family: i32, address: *const [u8; 4], target: *mut u8, room: usize) -> *const u8;
}
/// Schickt je ein Byte an viele Ports einer Prüfadresse. Läuft nur in einer VM ohne Netzwerkkarte, siehe `shield::test`.
pub fn many() {
    unsafe {
        assert!(WSAStartup(0x202, [0u8; 512].as_mut_ptr()) == 0);
        let s = socket(2, 2, 17);
        assert_ne!(s, u64::MAX);
        for port in 1..=60 {
            sendto(s, c"x".as_ptr().cast(), 1, 0, &address([192, 0, 2, 1], port), 16);
        }
        // Spätestens hier steht es.
        client::kernel32::Sleep(10_000);
    }
}
#[bridge::import]
#[link(name = "mswsock", kind = "raw-dylib")]
extern "system" {
    fn TransmitFile(s: u64, file: u64, count: u32, piece: u32, overlapped: u64, around: *const Around, flags: u32) -> i32;
    fn WSARecvEx(s: u64, data: *mut u8, room: i32, flags: *mut u32) -> i32;
    fn AcceptEx(server: u64, s: u64, data: *mut u8, room: u32, local: u32, peer: u32, got: *mut u32, overlapped: u64) -> i32;
}
#[repr(C)]
struct Around(*const u8, u32, *const u8, u32);
#[repr(C)]
struct Message(*mut Address, i32, *const Part, u32, Part, u32);
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
}
#[repr(C)]
pub struct Info {
    head: [i32; 4],
    length: usize,
    name: *const u8,
    address: *const Address,
    next: *mut Info,
}
#[repr(C)]
struct Host {
    name: *const u8,
    others: *const nt::Word,
    kind: [u16; 2],
    list: *const *const [u8; 4],
}
#[repr(C)]
struct Poll(nt::Word, u16, u16);
#[repr(C)]
struct Part(u32, *const u8);
#[repr(C)]
struct Service {
    name: *const u8,
    others: nt::Word,
    #[cfg(target_pointer_width = "32")]
    port: u16,
    protocol: *const u8,
    #[cfg(target_pointer_width = "64")]
    port: u16,
}
#[repr(C)]
struct Set {
    count: u32,
    all: [nt::Word; 64],
}
fn set(all: &[u64]) -> Set {
    let mut set = Set { count: all.len() as u32, all: [0; 64] };
    set.all.iter_mut().zip(all).for_each(|(place, &s)| *place = s as nt::Word);
    set
}
const NOTHING: u64 = u64::MAX;
const LOCAL: [u8; 4] = [127, 0, 0, 1];
const NON_BLOCKING: u32 = 0x8004_667e;

fn address(ip: [u8; 4], port: u16) -> Address {
    let mut address = [0; 16];
    address[0] = 2;
    address[2..4].copy_from_slice(&port.to_be_bytes());
    address[4..8].copy_from_slice(&ip);
    address
}
fn port_of(address: &Address) -> u16 {
    u16::from_be_bytes([address[2], address[3]])
}
macro_rules! fails {
    ($call:expr, $error:expr) => {{
        let result = $call as i64;
        assert!(result == -1 && WSAGetLastError() == $error, "{}: {result}, Fehler {}", stringify!($call), WSAGetLastError());
    }};
}
macro_rules! works {
    ($call:expr) => {{
        let result = $call;
        assert!(result as i64 >= 0, "{}: Fehler {}", stringify!($call), WSAGetLastError());
        result
    }};
}
mod afd;
mod overlapped;
mod six;
mod secure;
mod web;

unsafe fn begin() {
    let mut data = [0u8; 408];
    assert!(WSAStartup(0x202, data.as_mut_ptr()) == 0 && data[..4] == [2, 2, 2, 2]);
}
unsafe fn listener() -> (u64, Address) {
    let server = works!(socket(2, 1, 6));
    let (mut place, mut length) = (address(LOCAL, 0), 16);
    works!(bind(server, &place, 16));
    works!(listen(server, 5));
    works!(getsockname(server, &mut place, &mut length));
    assert!(length == 16 && port_of(&place) != 0 && place[4..8] == LOCAL);
    (server, place)
}
unsafe fn pair() -> [u64; 2] {
    let (server, place) = listener();
    let client = works!(socket(2, 1, 0));
    works!(connect(client, &place, 16));
    let (mut from, mut length) = ([0; 16], 16);
    let other = works!(accept(server, &mut from, &mut length));
    let mut own = [0; 16];
    works!(getsockname(client, &mut own, &mut length));
    assert!(own == from);
    works!(getpeername(client, &mut own, &mut length));
    assert!(own == place);
    works!(closesocket(server));
    [client, other]
}
fn pattern(at: usize) -> u8 {
    (at * 7 + at / 251) as u8
}
/// Liest bis zum Ende und liefert die Anzahl.
unsafe fn read_all(s: u64) -> usize {
    let (mut total, mut buffer) = (0, vec![0u8; 30_000]);
    loop {
        let count = works!(recv(s, buffer.as_mut_ptr(), buffer.len() as i32, 0)) as usize;
        if count == 0 {
            return total;
        }
        assert!(buffer[..count].iter().enumerate().all(|(i, &byte)| byte == pattern(total + i)), "Daten vertauscht ab {total}");
        total += count;
    }
}
#[bridge::callback]
unsafe extern "system" fn reader(s: u64) -> u32 {
    read_all(s) as u32
}

unsafe fn streams() {
    let [a, b] = pair();
    let thread = CreateThread(0, 0, reader, b, 0, null_mut());
    let all: Vec<u8> = (0..1_000_000).map(pattern).collect();
    assert!(send(a, all.as_ptr(), all.len() as i32, 0) == all.len() as i32);
    works!(shutdown(a, 1));
    fails!(send(a, all.as_ptr(), 1, 0), 10058);
    let mut count = 0;
    assert!(WaitForSingleObject(thread, 20_000) == 0 && GetExitCodeThread(thread, &mut count) != 0 && count == 1_000_000);
    CloseHandle(thread);
    // Die andere Richtung geht noch.
    works!(send(b, c"na".as_ptr().cast(), 2, 0));
    let mut buffer = [0u8; 8];
    assert!(recv(a, buffer.as_mut_ptr(), 8, 2) == 2 && recv(a, buffer.as_mut_ptr(), 8, 0) == 2 && &buffer[..2] == b"na");
    let mut wait = 60;
    works!(setsockopt(a, 0xffff, 0x1006, &wait, 4));
    let before = GetTickCount64();
    fails!(recv(a, buffer.as_mut_ptr(), 8, 0), 10060);
    assert!((50..2000).contains(&(GetTickCount64() - before)));
    works!(ioctlsocket(a, NON_BLOCKING, &mut wait));
    fails!(recv(a, buffer.as_mut_ptr(), 8, 0), 10035);
    works!(closesocket(b));
    assert!(recv(a, buffer.as_mut_ptr(), 8, 0) == 0);
    works!(closesocket(a));
    fails!(closesocket(a), 10038);
    fails!(recv(a, buffer.as_mut_ptr(), 8, 0), 10038);

    // Niemand da, belegt, falsche Adresse, was es nicht gibt
    let (server, place) = listener();
    let other = works!(socket(2, 1, 6));
    fails!(bind(other, &place, 16), 10048);
    fails!(bind(other, &address([192, 0, 2, 9], 0), 16), 10049);
    fails!(connect(other, &place, 8), 10014);
    fails!(send(other, buffer.as_ptr(), 8, 0), 10057);
    works!(closesocket(server));
    fails!(connect(other, &place, 16), 10061);
    // Läuft der Server später doch, geht es mit demselben Anschluss.
    let server = works!(socket(2, 1, 6));
    works!(bind(server, &place, 16));
    works!(listen(server, 5));
    works!(connect(other, &place, 16));
    works!(closesocket(server));
    works!(closesocket(other));
    fails!(socket(17, 1, 6), 10047);
    fails!(socket(2, 3, 1), 10044);
    fails!(socket(2, 1, 17), 10041);
    let [a, b] = pair();
    let (part, mut sent) = (Part(3, c"abc".as_ptr().cast()), 0);
    fails!(WSASend(a, &part, 1, &mut sent, 0, 8, 0), 10014);
    works!(WSASend(a, &part, 1, &mut sent, 0, 0, 0));
    assert!(sent == 3);
    fails!(setsockopt(a, 0xffff, 0x20, &1, 4), 10042); // Rundruf
    let (mut value, mut length) = (9, 4);
    works!(setsockopt(a, 6, 1, &1, 4));
    works!(getsockopt(a, 6, 1, &mut value, &mut length));
    assert!(value == 1 && length == 4);
    // Mit `CloseHandle` schließen manche Programme auch.
    CloseHandle(a);
    CloseHandle(b);
    fails!(WSADuplicateSocketW(a, 4, null_mut()), 10045);
    say!("Verbindungen: OK");
}

#[bridge::callback]
unsafe extern "system" fn accepter(server: u64) -> u32 {
    let mut count = 0;
    loop {
        let s = accept(server, null_mut(), null_mut());
        if s == NOTHING {
            assert!(matches!(WSAGetLastError(), 10004 | 10038), "Fehler {}", WSAGetLastError());
            return count;
        }
        works!(closesocket(s));
        count += 1;
    }
}
#[bridge::callback]
unsafe extern "system" fn blocked(s: u64) -> u32 {
    let mut buffer = [0u8; 8];
    if recv(s, buffer.as_mut_ptr(), 8, 0) == -1 { WSAGetLastError() } else { 0 }
}
#[track_caller]
unsafe fn result_of(thread: u64) -> u32 {
    let mut result = 0;
    assert!(WaitForSingleObject(thread, 5000) == 0 && GetExitCodeThread(thread, &mut result) != 0, "Thread hängt");
    CloseHandle(thread);
    result
}
/// Ein Thread wartet, ein anderer verbindet, schaltet ab oder schließt.
unsafe fn from_other_threads() {
    let (server, place) = listener();
    let thread = CreateThread(0, 0, accepter, server, 0, null_mut());
    for _ in 0..3 {
        Sleep(30); // Er soll jedes Mal wirklich warten.
        let s = works!(socket(2, 1, 6));
        works!(connect(s, &place, 16));
        assert!(recv(s, [0u8; 1].as_mut_ptr(), 1, 0) == 0);
        works!(closesocket(s));
    }
    Sleep(30);
    works!(closesocket(server));
    assert!(result_of(thread) == 3);
    // Der Port ist sofort wieder frei.
    let server = works!(socket(2, 1, 6));
    works!(bind(server, &place, 16));
    works!(closesocket(server));
    let [a, b] = pair();
    let thread = CreateThread(0, 0, blocked, a, 0, null_mut());
    Sleep(30);
    works!(shutdown(a, 0));
    assert!(result_of(thread) == 10058);
    let thread = CreateThread(0, 0, blocked, b, 0, null_mut());
    Sleep(30);
    works!(closesocket(b));
    assert!(matches!(result_of(thread), 10004 | 10038));
    works!(closesocket(a));
    say!("Mehrere Threads: OK");
}

unsafe fn waiting() {
    let [a, b] = pair();
    let mut readable = set(&[a, b]);
    assert!(select(0, &mut readable, null_mut(), null_mut(), &[0, 1000]) == 0 && readable.count == 0);
    works!(send(a, c"x".as_ptr().cast(), 1, 0));
    let (mut readable, mut writable) = (set(&[a, b]), set(&[a]));
    assert!(select(0, &mut readable, &mut writable, null_mut(), null()) == 2);
    assert!(readable.count == 1 && readable.all[0] == b as nt::Word && writable.count == 1 && writable.all[0] == a as nt::Word);
    let mut all = [Poll(a as nt::Word, 0x100, 9), Poll(b as nt::Word, 0x110, 9), Poll(NOTHING as nt::Word, 0x100, 9)];
    assert!(WSAPoll(all.as_mut_ptr(), 3, 1000) == 1 && all.map(|entry| entry.2) == [0, 0x110, 0]);
    fails!(select(0, null_mut(), null_mut(), null_mut(), null()), 10022);
    let mut gone = set(&[a, 0x7_7777_0000]);
    fails!(select(0, &mut gone, null_mut(), null_mut(), &[0, 0]), 10038);
    // Wer nicht verbinden kann, steht nur beim dritten Satz.
    let (server, place) = listener();
    closesocket(server);
    let (lonely, mut on) = (works!(socket(2, 1, 6)), 1);
    works!(ioctlsocket(lonely, NON_BLOCKING, &mut on));
    fails!(connect(lonely, &place, 16), 10035);
    let (mut writable, mut failed) = (set(&[lonely]), set(&[lonely]));
    assert!(select(0, null_mut(), &mut writable, &mut failed, &[5, 0]) == 1 && writable.count == 0 && failed.count == 1);
    let (mut error, mut length) = (0, 4);
    works!(getsockopt(lonely, 0xffff, 0x1007, &mut error, &mut length));
    assert!(error == 10061);
    for s in [a, b, lonely] {
        works!(closesocket(s));
    }
    // Mehr als die üblichen 64
    let many: Vec<u64> = (0..100).map(|_| works!(socket(2, 2, 17))).collect();
    let mut place = address(LOCAL, 0);
    works!(bind(many[90], &place, 16));
    works!(getsockname(many[90], &mut place, &mut 16));
    works!(sendto(many[0], c"x".as_ptr().cast(), 1, 0, &place, 16));
    let mut large = vec![many.len() as nt::Word];
    large.extend(many.iter().map(|&s| s as nt::Word));
    assert!(select(0, large.as_mut_ptr().cast(), null_mut(), null_mut(), &[5, 0]) == 1 && large[0] as u32 == 1 && large[1] == many[90] as nt::Word);
    for s in many {
        works!(closesocket(s));
    }
    // Eine getrennte Verbindung gehört nicht in den dritten Satz, und die Zeit läuft trotzdem ganz ab.
    let [a, b] = pair();
    works!(send(a, c"x".as_ptr().cast(), 1, 0));
    works!(closesocket(b)); // ungelesen, also hart getrennt
    let (mut failed, before) = (set(&[a]), GetTickCount64());
    assert!(select(0, null_mut(), null_mut(), &mut failed, &[0, 60_000]) == 0 && GetTickCount64() - before >= 50);
    fails!(recv(a, [0u8; 1].as_mut_ptr(), 1, 0), 10054);
    works!(closesocket(a));
    // Alles oder die Frist: Was schon da ist, geht nicht verloren.
    let [a, b] = pair();
    let mut buffer = [0u8; 8];
    works!(send(a, c"abc".as_ptr().cast(), 3, 0));
    works!(setsockopt(b, 0xffff, 0x1006, &60, 4));
    assert!(recv(b, buffer.as_mut_ptr(), 8, 8) == 3 && &buffer[..3] == b"abc");
    works!(closesocket(a));
    works!(closesocket(b));
    say!("Warten: OK");
}

unsafe fn datagrams() {
    let [a, b] = [0; 2].map(|_| works!(socket(2, 2, 17)));
    let (mut place, mut length) = (address(LOCAL, 0), 16);
    works!(bind(a, &place, 16));
    works!(getsockname(a, &mut place, &mut length));
    assert!(sendto(b, c"hallo".as_ptr().cast(), 5, 0, &place, 16) == 5 && sendto(b, null(), 0, 0, &place, 16) == 0);
    let (mut buffer, mut from) = ([0u8; 16], [0; 16]);
    assert!(recvfrom(a, buffer.as_mut_ptr(), 3, 2, &mut from, &mut length) == -1 && WSAGetLastError() == 10040);
    assert!(recvfrom(a, buffer.as_mut_ptr(), 16, 0, &mut from, &mut length) == 5 && &buffer[..5] == b"hallo" && from[4..8] == LOCAL);
    assert!(recvfrom(a, buffer.as_mut_ptr(), 16, 0, &mut from, &mut length) == 0);
    works!(connect(a, &from, 16));
    works!(send(a, c"zurück".as_ptr().cast(), 7, 0));
    assert!(recv(b, buffer.as_mut_ptr(), 16, 0) == 7);
    // Mit festem Ziel steht auch die eigene Adresse fest.
    works!(connect(b, &place, 16));
    works!(getsockname(b, &mut from, &mut length));
    assert!(from[4..8] == LOCAL);
    works!(shutdown(b, 1));
    fails!(send(b, buffer.as_ptr(), 1, 0), 10058);
    let b = { works!(closesocket(b)); works!(socket(2, 2, 17)) };
    let large = vec![0u8; 70_000];
    fails!(sendto(b, large.as_ptr(), 70_000, 0, &place, 16), 10040);
    fails!(sendto(b, large.as_ptr(), 1, 0, &address([255; 4], 9), 16), 10051);
    works!(closesocket(a));
    works!(closesocket(b));
    say!("Einzelne Pakete: OK");
}

unsafe fn next_event(s: u64, event: u64) -> [i32; 11] {
    assert!(WaitForSingleObject(event, 5000) == 0, "Kein Ereignis");
    let mut happened = [0; 11];
    works!(WSAEnumNetworkEvents(s, event, &mut happened));
    happened
}
unsafe fn events() {
    let (server, place) = listener();
    let event = WSACreateEvent();
    works!(WSAEventSelect(server, event, 8));
    assert!(WaitForSingleObject(event, 0) == 258);
    let client = works!(socket(2, 1, 6));
    works!(connect(client, &place, 16));
    assert!(next_event(server, event)[0] == 8);
    let other = works!(accept(server, null_mut(), null_mut()));
    // Auch die nächste Verbindung meldet sich, selbst wenn dazwischen nichts war.
    let second = works!(socket(2, 1, 6));
    works!(connect(second, &place, 16));
    assert!(next_event(server, event)[0] == 8);
    let last = works!(accept(server, null_mut(), null_mut()));
    works!(closesocket(second));
    works!(closesocket(last));
    fails!(WSAEventSelect(client, 0x7777_0000, 8), 10022);
    works!(WSAEventSelect(other, event, 0x23)); // lesen, schreiben, Ende
    assert!(next_event(other, event)[0] == 2);
    works!(send(client, c"xy".as_ptr().cast(), 2, 0));
    assert!(next_event(other, event)[0] == 1);
    assert!(WaitForSingleObject(event, 20) == 258);
    // Noch etwas übrig: Es meldet sich nach dem Lesen wieder.
    let mut buffer = [0u8; 4];
    assert!(recv(other, buffer.as_mut_ptr(), 1, 0) == 1 && next_event(other, event)[0] == 1);
    works!(closesocket(client));
    assert!(WaitForSingleObject(event, 20) == 258, "Ende gemeldet, bevor alles gelesen ist");
    assert!(recv(other, buffer.as_mut_ptr(), 4, 0) == 1);
    let end = next_event(other, event);
    assert!(end[0] == 0x20 && end[6] == 0);
    let mut off = 0;
    fails!(ioctlsocket(other, NON_BLOCKING, &mut off), 10022);
    works!(WSAEventSelect(other, 0, 0));
    works!(ioctlsocket(other, NON_BLOCKING, &mut off));
    works!(closesocket(other));
    works!(closesocket(server));
    assert!(WSACloseEvent(event) != 0);
    say!("Ereignisse: OK");
}

/// Dasselbe als Nachrichten an ein Fenster, so macht es PuTTY.
unsafe fn messages() {
    const MESSAGE: u32 = 0x8005;
    let window = CreateWindowExW(0, wide("STATIC").as_ptr(), null(), 0, 0, 0, 0, 0, 0, 0, 0, 0);
    assert!(window != 0);
    let next = |s: u64, wanted: u32| {
        let start = GetTickCount64();
        let mut message = [0u64; 6];
        while PeekMessageW(&mut message, window, MESSAGE, MESSAGE, 1) == 0 {
            assert!(GetTickCount64() < start + 5000, "Nachricht {wanted} fehlt");
            Sleep(5);
        }
        assert!(message[2] == s && message[3] as u32 & 0xffff == wanted, "Nachricht {:x} statt {wanted}", message[3]);
        message[3] as u32 >> 16
    };
    let (server, place) = listener();
    works!(WSAAsyncSelect(server, window, MESSAGE, 8));
    let client = works!(socket(2, 1, 6));
    works!(WSAAsyncSelect(client, window, MESSAGE, 0x37)); // alles, wie PuTTY
    fails!(connect(client, &place, 16), 10035);
    let (mut early, mut message) = (0, [0u64; 6]);
    // Welcher sich zuerst meldet, ist offen.
    let start = GetTickCount64();
    while early != 0x1a && GetTickCount64() < start + 5000 {
        if PeekMessageW(&mut message, window, MESSAGE, MESSAGE, 1) != 0 {
            assert!(message[3] >> 16 == 0);
            early |= message[3] as u32;
        } else {
            Sleep(5);
        }
    }
    assert!(early == 0x1a, "Nur {early:x} gemeldet");
    let other = works!(accept(server, null_mut(), null_mut()));
    works!(WSAAsyncSelect(other, window, MESSAGE, 0));
    let mut buffer = [0u8; 9];
    fails!(recv(client, buffer.as_mut_ptr(), 9, 0), 10035);
    works!(send(other, c"nachricht".as_ptr().cast(), 9, 0));
    next(client, 1);
    assert!(recv(client, buffer.as_mut_ptr(), 9, 0) == 9 && &buffer == b"nachricht");
    works!(closesocket(other));
    assert!(next(client, 0x20) == 0);
    works!(closesocket(client));
    works!(closesocket(server));
    // Abgelehnt: Der Fehler steht in der Nachricht.
    let client = works!(socket(2, 1, 6));
    works!(WSAAsyncSelect(client, window, MESSAGE, 0x37));
    fails!(connect(client, &place, 16), 10035);
    assert!(next(client, 16) == 10061);
    works!(closesocket(client));
    DestroyWindow(window);
    say!("Nachrichten: OK");
}

unsafe fn look_up(name: &str, port: &str) -> Result<Vec<Address>, u32> {
    let [name, port] = [name, port].map(|text| text.bytes().chain([0]).collect::<Vec<u8>>());
    let hints = Info { head: [0, 2, 1, 6], length: 0, name: null(), address: null(), next: null_mut() };
    let mut list = null_mut();
    let error = getaddrinfo(name.as_ptr(), port.as_ptr(), &hints, &mut list);
    if error != 0 {
        assert!(list.is_null());
        return Err(error);
    }
    let (mut all, mut at) = (Vec::new(), list);
    while let Some(info) = at.as_ref() {
        assert!(info.head[1..] == [2, 1, 6] && info.length == 16);
        all.push(*info.address);
        at = info.next;
    }
    freeaddrinfo(list);
    Ok(all)
}
unsafe fn names() {
    assert!(look_up("192.0.2.7", "80") == Ok(vec![address([192, 0, 2, 7], 80)]));
    assert!(look_up("localhost", "https") == Ok(vec![address(LOCAL, 443)]));
    assert!(look_up("localhost", "kein-dienst") == Err(10109));
    // Steht nur auf dem Datenträger für die Tests in der Datei `hosts`, unter Windows nicht.
    if GetFileAttributesA(c"C:\\Windows\\Registry".as_ptr().cast()) != u32::MAX {
        for name in ["hosts.test", "HOSTS.test.", "zweiter.hosts.test"] {
            assert!(look_up(name, "80") == Ok(vec![address([192, 0, 2, 77], 80)]), "{name}");
        }
    }
    let (mut ip, mut text) = ([0; 4], [0u8; 16]);
    assert!(inet_pton(2, c"192.0.2.45".as_ptr().cast(), &mut ip) == 1 && ip == [192, 0, 2, 45]);
    for bad in [c"192.0.2", c"192.0.2.256", c"0x7f.0.0.1", c"1.2.3.4 ", c""] {
        assert!(inet_pton(2, bad.as_ptr().cast(), &mut ip) == 0);
    }
    assert!(!inet_ntop(2, &ip, text.as_mut_ptr(), 16).is_null() && base::text::slice(text.as_ptr()) == b"192.0.2.45");
    assert!(inet_ntop(2, &ip, text.as_mut_ptr(), 10).is_null());
    assert!(base::text::slice(inet_ntoa(u32::from_ne_bytes([192, 0, 2, 7]))) == b"192.0.2.7");
    let mut place = [0; 16];
    works!(WSAStringToAddressA(c"192.0.2.7:80".as_ptr().cast(), 2, 0, &mut place, &mut 16));
    assert!(place == address([192, 0, 2, 7], 80));
    fails!(WSAStringToAddressA(c"192.0.2.7:+80".as_ptr().cast(), 2, 0, &mut place, &mut 16), 10022);
    let (mut host, mut port) = ([0u8; 32], [0u8; 32]);
    assert!(getnameinfo(&address([192, 0, 2, 3], 22), 16, host.as_mut_ptr(), 32, port.as_mut_ptr(), 32, 0) == 0);
    assert!(base::text::slice(host.as_ptr()) == b"192.0.2.3" && base::text::slice(port.as_ptr()) == b"ssh");
    let found = &*gethostbyname(c"localhost".as_ptr().cast());
    assert!(found.kind == [2, 4] && **found.list == LOCAL && (*found.list.add(1)).is_null());
    let service = getservbyname(c"http".as_ptr().cast(), c"tcp".as_ptr().cast());
    assert!((*service).port == 80u16.to_be());
    say!("Namen: OK");
}

/// `mswsock`: ganze Dateien schicken und die Funktionen, die es nur über ihre Kennung gibt
unsafe fn extras() {
    const NAME: *const u8 = c"C:\\Benutzer\\Nutzer\\senden.bin".as_ptr().cast();
    const SIZE: usize = 300_000;
    let all: Vec<u8> = (0..SIZE).map(pattern).collect();
    let file = CreateFileA(NAME, 0xc000_0000, 3, 0, 2, 0x400_0000, 0); // verschwindet beim Schließen
    let mut count = 0;
    assert!(file != NOTHING && WriteFile(file, all[2..].as_ptr(), SIZE as u32 - 4, &mut count, 0) == 1);
    let rewind = |to| assert!(SetFilePointerEx(file, to, null_mut(), 0) == 1);
    rewind(0);
    // Kopf, Datei und Ende ergeben zusammen wieder das Muster. Auch ein Anschluss, der sonst nie wartet, schickt alles.
    let around = Around(all.as_ptr(), 2, all[SIZE - 2..].as_ptr(), 2);
    let [a, b] = pair();
    works!(ioctlsocket(a, NON_BLOCKING, &mut 1));
    let thread = CreateThread(0, 0, reader, b, 0, null_mut());
    assert!(TransmitFile(a, file, 0, 0, 0, &around, 1) == 1, "Fehler {}", WSAGetLastError());
    assert!(result_of(thread) == SIZE as u32);
    fails!(send(a, all.as_ptr(), 1, 0), 10058); // Danach ist diese Richtung zu.
    let refused = |s, file, count, around: *const Around, overlapped, flags, error: u32| {
        assert!(TransmitFile(s, file, count, 0, overlapped, around, flags) == 0 && WSAGetLastError() == error, "Fehler {} statt {error}", WSAGetLastError());
    };
    works!(closesocket(a));
    works!(closesocket(b));
    let [a, b] = pair();
    let mut buffer = [0u8; 16];
    // Nur ein Stück ab der jetzigen Stelle, dann gar keine Datei
    rewind(100);
    assert!(TransmitFile(a, file, 5, 0, 0, null(), 0) == 1 && recv(b, buffer.as_mut_ptr(), 16, 0) == 5 && buffer[..5] == all[102..107]);
    assert!(TransmitFile(a, 0, 0, 0, 0, &around, 4) == 1 && recv(b, buffer.as_mut_ptr(), 4, 8) == 4 && buffer[2..4] == all[SIZE - 2..]);
    refused(a, file, 0, null(), 8, 0, 10014);
    refused(a, file, 0, null(), 0, 2, 10022);
    refused(a, file, 0, null(), 0, 0x100, 10022);
    refused(a, file, 0x7fff_ffff, null(), 0, 0, 10022);
    refused(a, 0, 0, &Around(null(), 1, null(), 0), 0, 0, 10014);
    refused(file, file, 0, null(), 0, 0, 10038);
    refused(a, a, 1, null(), 0, 0, 6);
    let lonely = works!(socket(2, 1, 6));
    refused(lonely, file, 0, null(), 0, 0, 10057);
    let [open, other] = [0; 2].map(|_| works!(socket(2, 2, 17)));
    refused(open, file, 0, null(), 0, 0, 10022);
    CloseHandle(file);

    let function = |low: [u8; 8], high: [u8; 8]| {
        let (mut target, mut got) = (0, 0);
        let result = WSAIoctl(a, 0xc800_0006, [low, high].as_ptr().cast(), 16, &mut target, WORD as u32, &mut got, 0, 0);
        assert!(if result == 0 { target != 0 && got as usize == WORD } else { target == 0 && WSAGetLastError() == 10045 });
        target
    };
    const TAIL: [u8; 8] = [0x95, 0xca, 0, 0x80, 0x5f, 0x48, 0xa1, 0x92];
    assert!(function([0xf0, 0x7d, 0x36, 0xb5, 0xac, 0xcb, 0xcf, 0x11], TAIL) != 0);
    assert!(function([0xf9, 0x7d, 0x36, 0xb5, 0xac, 0xcb, 0xcf, 0x11], TAIL) == 0);
    assert!(AcceptEx(lonely, a, null_mut(), 0, 32, 32, &mut count, 8) == 0 && WSAGetLastError() == 10022);
    fails!(WSAIoctl(a, 0xc800_0006, [0u8; 16].as_ptr(), 15, &mut 0, WORD as u32, &mut count, 0, 0), 10014);

    // Zu große Pakete: einmal als Hinweis, einmal als Fehler, über zwei Puffer verteilt
    let mut to = address(LOCAL, 0);
    works!(bind(open, &to, 16));
    works!(getsockname(open, &mut to, &mut 16));
    for text in [c"abcdefgh", c"abcdefgh", c"abc", c"abc"] {
        works!(sendto(other, text.as_ptr().cast(), text.count_bytes() as i32, 0, &to, 16));
    }
    let mut flags = 7;
    assert!(WSARecvEx(open, buffer.as_mut_ptr(), 4, &mut flags) == 4 && flags == 0x8000 && &buffer[..4] == b"abcd");
    let address_of = function([0xc8, 0xd7, 0x89, 0xf6, 0x1f, 0x6f, 0x6b, 0x43], [0x8a, 0x53, 0xe5, 0x4f, 0xe3, 0x51, 0xc3, 0x22]);
    assert!(address_of != 0);
    let receive: unsafe extern "system" fn(nt::Word, *mut Message, *mut u32, nt::Word, nt::Word) -> i32 = core::mem::transmute(address_of as usize);
    let (mut from, mut parts) = ([0; 16], [[0u8; 3]; 2]);
    let buffers = parts.each_mut().map(|part| Part(3, part.as_mut_ptr()));
    let mut message = Message(&mut from, 16, buffers.as_ptr(), 2, Part(0, null()), 0);
    fails!(receive(open as nt::Word, &mut message, &mut count, 0, 0), 10040);
    assert!(message.5 == 0x100 && count == 6 && buffers[1].1.cast::<[u8; 3]>().read() == *b"def");
    message.5 = 0;
    works!(receive(open as nt::Word, &mut message, &mut count, 0, 0));
    assert!(message.5 == 0 && count == 3 && from[4..8] == LOCAL && port_of(&from) != 0);
    assert!(WSARecvEx(open, buffer.as_mut_ptr(), 4, &mut flags) == 3 && flags == 0);
    fails!(receive(open as nt::Word, null_mut(), &mut count, 0, 0), 10014);
    fails!(receive(open as nt::Word, &mut message, &mut count, 8, 0), 10014);
    fails!(receive(a as nt::Word, &mut message, &mut count, 0, 0), 10045);
    fails!(WSARecvEx(open, buffer.as_mut_ptr(), 4, null_mut()), 10014);
    for s in [a, b, lonely, open, other] {
        works!(closesocket(s));
    }
    say!("Zusätze: OK");
}

pub unsafe fn run() {
    begin();
    streams();
    from_other_threads();
    waiting();
    datagrams();
    events();
    messages();
    names();
    extras();
    overlapped::run();
    afd::run();
    six::run();
    crate::adapters::run(false);
    // Ohne Netzwerkkarte kommt niemand hinaus, und keiner wird deshalb gefragt.
    let s = works!(socket(2, 1, 6));
    fails!(connect(s, &address([192, 0, 2, 200], 7), 16), 10051);
    works!(closesocket(s));
    assert!(look_up("example.com", "80") == Err(10050));
    assert!(WSACleanup() == 0);
    fails!(WSACleanup(), 10093);
}

/// Wartet auf die Adresse vom Router.
unsafe fn online() {
    let mut info = nt::net::NetworkInfo::default();
    let start = GetTickCount64();
    while info.ip == 0 || info.addresses[0] == [0; 16] {
        assert!(GetTickCount64() < start + 10_000, "Keine Adresse bekommen");
        client::ntdll::NyuQueryNetwork(&mut info);
        Sleep(20);
    }
    assert!(info.ip == 0xc000_0232 && info.mask == 0xffff_ff80 && info.gateway == 0xc000_0201 && info.names == [0xc000_0201, 0x0a00_0035]);
    six::check(&info);
    crate::adapters::run(true);
}
/// Der Benutzer sagt nein oder hat es schon.
pub unsafe fn denied() {
    begin();
    online();
    // Wer nicht warten will, wartet auch nicht auf den Benutzer. Beim zweiten Mal steht das Nein schon fest.
    let far = address([192, 0, 2, 200], 7);
    let [quick, packets] = [works!(socket(2, 1, 6)), works!(socket(2, 2, 17))];
    works!(connect(packets, &far, 16));
    for s in [quick, packets] {
        works!(ioctlsocket(s, NON_BLOCKING, &mut 1));
    }
    // Das Nein kommt auch dann erst mit dem Ergebnis der Verbindung. Ein Paket scheitert dagegen gleich.
    fails!(connect(quick, &far, 16), 10035);
    if send(packets, c"raus".as_ptr().cast(), 4, 0) == 4 {
        say!("Verbindet, ohne zu warten");
    } else {
        assert!(WSAGetLastError() == 10013);
    }
    say!("Will ins Netzwerk");
    let s = works!(socket(2, 1, 6));
    fails!(connect(s, &far, 16), 10013);
    works!(closesocket(s));
    let (mut error, mut size) = (0, 4);
    works!(getsockopt(quick, 0xffff, 0x1007, &mut error, &mut size));
    assert!(error == 10013, "Fehler {error}");
    works!(closesocket(quick));
    works!(closesocket(packets));
    let s = works!(socket(2, 2, 17));
    fails!(sendto(s, c"raus".as_ptr().cast(), 4, 0, &address([192, 0, 2, 1], 53), 16), 10013);
    works!(closesocket(s));
    six::denied();
    assert!(look_up("example.com", "80") == Err(10013));
    // Im eigenen Rechner geht es trotzdem.
    streams();
}
/// Wartet auf ein Gerät im eigenen Netz, über IPv4 und IPv6. Vorher muss der Benutzer Ja sagen.
pub unsafe fn serve() {
    begin();
    online();
    let server = works!(socket(2, 1, 6));
    works!(bind(server, &address([0; 4], 4000), 16));
    works!(listen(server, 9));
    // Ohne Antwort geht es hier weiter, das Programm hängt nicht an der Frage.
    say!("Wartet auf Geräte");
    for server in [server, six::server()] {
        let s = works!(accept(server, null_mut(), null_mut()));
        let mut buffer = [0u8; 64];
        let mut count = 0;
        while count < 5 {
            let more = recv(s, buffer.as_mut_ptr().add(count), 5 - count as i32, 0);
            assert!(more > 0);
            count += more as usize;
        }
        assert!(&buffer[..5] == b"hallo");
        works!(send(s, c"zurueck".as_ptr().cast(), 7, 0));
        works!(shutdown(s, 1));
        assert!(recv(s, buffer.as_mut_ptr(), 64, 0) == 0);
        works!(closesocket(s));
        works!(closesocket(server));
        say!("Gerät bedient");
    }
    say!("netz-server: OK");
}
static LEFT: AtomicU32 = AtomicU32::new(0);
#[bridge::callback]
unsafe extern "system" fn echo_reader(s: u64) -> u32 {
    let count = read_all(s) as u32;
    LEFT.fetch_sub(1, SeqCst);
    count
}
/// Zurückgezogene Zertifikate. Das sind viele Verbindungen, darum für sich.
pub unsafe fn revoked() {
    begin();
    crate::certs::known();
    web::revoked();
    secure::revoked();
    crate::certs::outside();
}
pub unsafe fn outside() {
    begin();
    online();
    assert!(look_up("gibtsnicht.test", "7") == Err(11001));
    let place = address([192, 0, 2, 200], 7);
    assert!(look_up("example.com", "7") == Ok(vec![place]));
    let refused = works!(socket(2, 1, 6));
    fails!(connect(refused, &address([192, 0, 2, 200], 9), 16), 10061);
    works!(closesocket(refused));
    // Zwei Verbindungen gleichzeitig über eine Leitung, die Pakete verliert
    let all: Vec<u8> = (0..150_000).map(pattern).collect();
    let threads = [0; 2].map(|_| {
        let s = works!(socket(2, 1, 6));
        works!(connect(s, &place, 16));
        LEFT.fetch_add(1, SeqCst);
        (s, CreateThread(0, 0, echo_reader, s, 0, null_mut()))
    });
    for (s, _) in threads {
        for part in all.chunks(9000) {
            assert!(send(s, part.as_ptr(), part.len() as i32, 0) == part.len() as i32);
        }
        works!(shutdown(s, 1));
    }
    for (s, thread) in threads {
        let mut count = 0;
        assert!(WaitForSingleObject(thread, 30_000) == 0 && GetExitCodeThread(thread, &mut count) != 0 && count == 150_000);
        works!(closesocket(s));
    }
    six::outside();
    web::outside();
    secure::outside();
    say!("Server: OK");

    // Wer hier wartet, bekommt von außen trotzdem nichts, auch wenn es das Programm nach außen darf.
    let (server, open, own) = (works!(socket(2, 1, 6)), works!(socket(2, 2, 17)), works!(socket(2, 2, 17)));
    works!(bind(server, &address([0; 4], 4000), 16));
    works!(listen(server, 9));
    works!(bind(open, &address([0; 4], 4001), 16));
    let [server6, open6] = six::waiting();
    for s in [server, open, server6, open6] {
        works!(ioctlsocket(s, NON_BLOCKING, &mut 1));
    }
    works!(setsockopt(own, 0xffff, 0x1006, &1000, 4));
    works!(connect(own, &address([192, 0, 2, 200], 5000), 16));
    let mut buffer = [0u8; 64];
    let mut answered = false;
    for _ in 0..10 {
        works!(send(own, c"angriff".as_ptr().cast(), 7, 0));
        let count = recv(own, buffer.as_mut_ptr(), 64, 0);
        if count == 6 && &buffer[..6] == b"fertig" {
            answered = true;
            break;
        }
    }
    assert!(answered, "Der Server antwortet nicht");
    Sleep(100);
    fails!(accept(server, null_mut(), null_mut()), 10035);
    fails!(recv(open, buffer.as_mut_ptr(), 64, 0), 10035);
    fails!(accept(server6, null_mut(), null_mut()), 10035);
    fails!(recv(open6, buffer.as_mut_ptr(), 64, 0), 10035);
    let mut info = nt::net::NetworkInfo::default();
    client::ntdll::NyuQueryNetwork(&mut info);
    six::check(&info);
    // 549 der Angriffspakete sind heiles IPv4: 86 gezielte und 463 zufällige. Der Rest scheitert schon vor den Regeln. Auf dem
    // Weg in die VM gehen manchmal ein paar verloren, ganz genau zählt der Test der Kiste `netz`.
    say!("{} Pakete abgewiesen", info.refused);
    assert!(info.refused >= 500, "Nur {} Pakete abgewiesen", info.refused);
    // Es geht danach noch.
    assert!(look_up("server.test", "7") == Ok(vec![place]));
    say!("Von außen: OK");
}
