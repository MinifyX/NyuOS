// SPDX-License-Identifier: GPL-2.0-or-later
//! Überlappte Aufträge: Das Programm läuft weiter, der Kernel meldet das Ergebnis im OVERLAPPED, am Ereignis, am Port oder
//! mit einem Rückruf.
use crate::{socket::*, *};
use alloc::{boxed::Box, vec::Vec};
use client::{ntdll::*, Mutex};
use core::ptr::null;
use nt::{access::*, net::*, CURRENT_PROCESS, CURRENT_THREAD};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn QueueUserAPC(routine: unsafe extern "system" fn(nt::Word), thread: u64, value: u64) -> u32;
}
/// WSA_IO_PENDING und WSA_IO_INCOMPLETE
pub const PENDING: u32 = 997;
const INCOMPLETE: u32 = 996;
/// So viel Platz verlangt `AcceptEx` für jede der beiden Adressen über ihre Länge hinaus.
const MORE_ROOM: u32 = 16;

/// Wer nach dem Ergebnis aufgerufen werden will, und in welchem Thread
struct Callback {
    routine: u64,
    thread: u64,
}
struct Done {
    routine: u64,
    error: u32,
    bytes: u32,
    overlapped: u64,
}
type Routine = unsafe extern "system" fn(u32, u32, nt::Word, u32);
/// Hier kommen die Ergebnisse an, die einen Rückruf brauchen. 0 = noch keiner
static PORT: Mutex<u64> = Mutex::new(0);

fn callbacks() -> Result<u64> {
    let mut port = PORT.lock();
    if *port == 0 {
        let (mut new, mut thread) = (0, 0);
        unsafe {
            check(NtCreateIoCompletion(&mut new, IO_COMPLETION_ALL, 0, 0))?;
            if let Err(error) = check(NtCreateThreadEx(&mut thread, THREAD_ALL, 0, CURRENT_PROCESS, deliver, new, 0, 0, 0, 0, 0)) {
                NtClose(new);
                return Err(error);
            }
            NtClose(thread);
        }
        *port = new;
    }
    Ok(*port)
}
extern "system" fn deliver(port: nt::Word) -> ! {
    let port = client::sign(port);
    loop {
        let (mut key, mut overlapped, mut result) = (0, 0, [0; 2]);
        unsafe {
            if NtRemoveIoCompletion(port, &mut key, &mut overlapped, &mut result, null()) != Status::SUCCESS || key == 0 {
                continue;
            }
            let Callback { routine, thread } = *Box::from_raw(key as *mut Callback);
            let error = check(Status(result[0] as u32)).err().unwrap_or(0);
            let done = Box::into_raw(Box::new(Done { routine, error, bytes: result[1] as u32, overlapped }));
            if QueueUserAPC(call, thread, done as u64) == 0 {
                drop(Box::from_raw(done)); // Den Thread gibt es nicht mehr.
            }
            NtClose(thread);
        }
    }
}
#[bridge::callback]
unsafe extern "system" fn call(done: u64) {
    let done = *Box::from_raw(done as *mut Done);
    let flags = if done.error == MESSAGE_SIZE { PARTIAL } else { 0 };
    core::mem::transmute::<usize, Routine>(done.routine as usize)(done.error, done.bytes, done.overlapped as nt::Word, flags);
}

/// Gleich fertig: wie viele Bytes. Sonst ist `PENDING` der Fehler.
unsafe fn order(s: u64, mut request: SocketRequest, routine: u64) -> Result<u32> {
    let mut callback = core::ptr::null_mut();
    if routine != 0 {
        request.port = callbacks()?;
        let mut thread = 0;
        check(NtDuplicateObject(CURRENT_PROCESS, CURRENT_THREAD, CURRENT_PROCESS, &mut thread, THREAD_ALL, 0, 0))?;
        callback = Box::into_raw(Box::new(Callback { routine, thread }));
        request.key = callback as u64;
    }
    let mut count = 0;
    let status = NyuStartRequest(s, &request, &mut count);
    let result = check(status);
    if result.is_err() && !callback.is_null() {
        NtClose(Box::from_raw(callback).thread);
    }
    result?;
    if status == Status::PENDING { Err(PENDING) } else { Ok(count) }
}
/// Die Stücke, wie der Kernel sie liest. Mit 32 Bit ist WSABUF kürzer, zu viele lehnt der Kernel selbst ab.
pub unsafe fn buffers(buffers: *const Buffer, number: u32) -> Result<Vec<SocketBuffer>> {
    if buffers.is_null() && number > 0 {
        return Err(FAULT);
    }
    let part = |i| {
        let Buffer { length, data } = buffers.add(i).read_unaligned();
        SocketBuffer { length, unused: 0, data: data as u64 }
    };
    Ok((0..number.min(MOST_BUFFERS + 1) as usize).map(part).collect())
}

pub unsafe fn send(s: u64, data: *const Buffer, number: u32, sent: *mut u32, flags: u32, to: Option<SocketAddress>, overlapped: u64,
    routine: u64) -> Result<()> {
    info(s)?;
    if flags != 0 || overlapped == 0 {
        return Err(NOT_SUPPORTED);
    }
    let parts = buffers(data, number)?;
    let request = SocketRequest { kind: REQUEST_SEND, overlapped, buffers: parts.as_ptr() as u64, count: parts.len() as u32, address: to.unwrap_or_default(), ..SocketRequest::default() };
    let done = order(s, request, routine)?;
    if !sent.is_null() {
        sent.write(done);
    }
    Ok(())
}
pub unsafe fn receive(s: u64, data: *const Buffer, number: u32, got: *mut u32, flags: *mut u32, from: *mut InternetAddress, length: *mut i32,
    overlapped: u64, routine: u64) -> Result<()> {
    let info = info(s)?;
    let stream = info.stream != 0;
    if flags.is_null() || !from.is_null() && !stream && (length.is_null() || length.read() < address_size(is_six(&info))) {
        return Err(FAULT);
    }
    let wanted = flags.read();
    // Alles abwarten geht nur bei einer Verbindung, und nicht zusammen mit dem Liegenlassen.
    let how = match wanted {
        0 => 0,
        PEEK => REQUEST_KEEP,
        WAIT_ALL if stream => REQUEST_ALL,
        _ => return Err(NOT_SUPPORTED),
    };
    if overlapped == 0 {
        return Err(NOT_SUPPORTED);
    }
    let parts = buffers(data, number)?;
    let mut request = SocketRequest { kind: REQUEST_RECEIVE, flags: how, overlapped, buffers: parts.as_ptr() as u64, count: parts.len() as u32,
        ..SocketRequest::default() };
    if !stream && !from.is_null() {
        (request.from, request.from_length) = (from as u64, length as u64);
    }
    let done = order(s, request, routine)?;
    if !got.is_null() {
        got.write(done);
    }
    flags.write(0);
    Ok(())
}
#[bridge::export]
pub unsafe extern "system" fn WSAGetOverlappedResult(s: u64, overlapped: *const nt::Word, count: *mut u32, wait: i32, flags: *mut u32) -> i32 {
    yes((|| {
        info(s)?;
        if overlapped.is_null() || count.is_null() || flags.is_null() {
            return Err(FAULT);
        }
        let state = || Status(overlapped.read_volatile() as u32);
        if state() == Status::PENDING && wait != 0 {
            check(NyuWaitRequest(overlapped.cast(), null()))?;
        }
        let status = state();
        if status == Status::PENDING {
            return Err(INCOMPLETE);
        }
        count.write(overlapped.add(1).read_volatile() as u32);
        flags.write(if status == Status::BUFFER_OVERFLOW { PARTIAL } else { 0 });
        check(status)
    })())
}

/// Nimmt eine Verbindung in einem Anschluss an, den das Programm schon hat. Hinter den ersten Daten stehen beide Adressen.
#[bridge::export]
pub unsafe extern "system" fn AcceptEx(listener: u64, target: u64, output: *mut u8, room: u32, local_room: u32, peer_room: u32,
    received: *mut u32, overlapped: u64) -> i32 {
    yes((|| {
        let info = info(listener)?;
        if info.stream == 0 || self::info(target)?.stream == 0 {
            return Err(NOT_SUPPORTED);
        }
        let least = address_size(is_six(&info)) as u32 + MORE_ROOM;
        if output.is_null() || overlapped == 0 || local_room < least || peer_room < least {
            return Err(INVALID);
        }
        let buffer = SocketBuffer { length: room, unused: 0, data: output as u64 };
        let local = (output as u64).wrapping_add(room.into());
        let request = SocketRequest { kind: REQUEST_ACCEPT, overlapped, buffers: &raw const buffer as u64, count: u32::from(room > 0), target, local,
            from: local.wrapping_add(local_room.into()), ..SocketRequest::default() };
        let done = order(listener, request, 0)?;
        if !received.is_null() {
            received.write(done);
        }
        Ok(())
    })())
}
/// Wo `AcceptEx` die Adressen hingelegt hat
#[bridge::export]
pub unsafe extern "system" fn GetAcceptExSockaddrs(output: *mut u8, room: u32, local_room: u32, _peer_room: u32, local: *mut *mut u8,
    local_length: *mut i32, peer: *mut *mut u8, peer_length: *mut i32) {
    let first = output.wrapping_add(room as usize);
    for (target, length, address) in [(local, local_length, first), (peer, peer_length, first.wrapping_add(local_room as usize))] {
        if !target.is_null() && !length.is_null() {
            target.write_unaligned(address);
            length.write_unaligned(address_size(address.cast::<u16>().read_unaligned() == INTERNET6));
        }
    }
}
/// Verbindet einen Anschluss, der schon einen Port hat, und schickt gleich die ersten Daten.
#[bridge::callback]
pub unsafe extern "system" fn ConnectEx(s: u64, address: *const InternetAddress, length: i32, data: *mut u8, size: u32, sent: *mut u32,
    overlapped: u64) -> i32 {
    yes((|| {
        let info = info(s)?;
        if info.stream == 0 {
            return Err(NOT_SUPPORTED);
        }
        let address = read_for(&info, address, length)?;
        if is_any(&address) || address.port == 0 {
            return Err(ADDRESS_NOT_AVAILABLE);
        }
        if overlapped == 0 {
            return Err(INVALID);
        }
        let buffer = SocketBuffer { length: size, unused: 0, data: data as u64 };
        let count = u32::from(!data.is_null() && size > 0);
        let request = SocketRequest { kind: REQUEST_CONNECT, overlapped, buffers: &raw const buffer as u64, count, address, ..SocketRequest::default() };
        let done = order(s, request, 0)?;
        if !sent.is_null() {
            sent.write(done);
        }
        Ok(())
    })())
}
/// Trennt. Mit `reuse` ist der Anschluss danach frei für `AcceptEx` oder `ConnectEx`.
pub unsafe fn disconnect(s: u64, overlapped: u64, reuse: bool) -> Result<()> {
    let flags = if reuse { REQUEST_REUSE } else { 0 };
    let shut = |overlapped| SocketRequest { kind: REQUEST_SHUT, flags, overlapped, ..SocketRequest::default() };
    if overlapped != 0 {
        return order(s, shut(overlapped), 0).map(drop);
    }
    // Ohne OVERLAPPED ein eigenes, das niedrigste Bit hält es vom Port fern. Erst danach darf es verschwinden.
    let mut own = [0u64, 0, 0, 1];
    let place = &raw mut own;
    match order(s, shut(place as u64), 0) {
        Err(PENDING) => {}
        result => return result.map(drop),
    }
    let state = || Status(place.cast::<u32>().read_volatile());
    while state() == Status::PENDING {
        NyuWaitRequest(place.cast(), null());
    }
    check(state())
}
/// Schickt eine Datei, `size` 0 = bis zum Ende, mit etwas davor und dahinter. Wo sie beginnt, steht im OVERLAPPED.
pub unsafe fn transmit(s: u64, file: u64, size: u64, around: [SocketBuffer; 2], overlapped: u64, leave: bool, reuse: bool) -> Result<()> {
    let flags = if leave { REQUEST_LEAVE } else { 0 } | if reuse { REQUEST_REUSE } else { 0 };
    let request = SocketRequest { kind: REQUEST_TRANSMIT, flags, overlapped, buffers: &raw const around as u64, count: 2, target: file, size,
        ..SocketRequest::default() };
    order(s, request, 0).map(drop)
}
/// Ein Paket. `length` und `cut` füllt der Kernel mit dem Ergebnis.
pub unsafe fn receive_message(s: u64, parts: &[SocketBuffer], keep: bool, from: *mut InternetAddress, length: *mut i32, cut: *mut u32, got: *mut u32,
    overlapped: u64, routine: u64) -> Result<()> {
    let mut request = SocketRequest { kind: REQUEST_RECEIVE, flags: if keep { REQUEST_KEEP } else { 0 }, overlapped, buffers: parts.as_ptr() as u64,
        count: parts.len() as u32, cut: cut as u64, ..SocketRequest::default() };
    if !from.is_null() {
        (request.from, request.from_length) = (from as u64, length as u64);
    }
    let done = order(s, request, routine)?;
    if !got.is_null() {
        got.write_unaligned(done);
    }
    Ok(())
}
