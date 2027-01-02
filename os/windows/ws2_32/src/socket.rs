// SPDX-License-Identifier: GPL-2.0-or-later
//! Verbindungen und Pakete
use crate::*;
use alloc::collections::BTreeMap;
use client::{ntdll::*, Mutex};
use core::ptr::{null, null_mut};
use nt::net::*;

pub const PEEK: u32 = 2;
pub const WAIT_ALL: u32 = 8;
/// SO_KEEPALIVE und Ähnliches hat eigene Nummern, hier nur, was es gibt.
const SOCKET_LEVEL: i32 = 0xffff;
const IPV6_LEVEL: i32 = 41;
const NON_BLOCKING: u32 = 0x8004_667e;
const READY_BYTES: u32 = 0x4004_667f;
/// SIO_GET_EXTENSION_FUNCTION_POINTER
const EXTRA_FUNCTION: u32 = 0xc800_0006;
/// SIO_KEEPALIVE_VALS
const ALIVE_VALUES: u32 = 0x9800_0004;
/// SIO_BASE_HANDLE und SIO_BSP_HANDLE, auch die für `select` und `WSAPoll`: Hier sitzt nie etwas dazwischen.
const BASE_HANDLES: [u32; 4] = [0x4800_0022, 0x4800_001b, 0x4800_001c, 0x4800_001d];

/// Was der Kernel nicht wissen muss
#[derive(Clone, Copy, Default)]
struct Own {
    non_blocking: bool,
    /// Millisekunden, 0 wartet ewig
    receive_time: u32,
    send_time: u32,
    /// Puffergrößen, die das Programm gern hätte. Der Kernel teilt sie selbst ein.
    sizes: [u32; 2],
    nodelay: bool,
    reuse: bool,
    alive: Alive,
}
/// Signs of life: on, milliseconds before the first question and between two, number of questions
#[derive(Clone, Copy)]
struct Alive {
    on: bool,
    after: u32,
    every: u32,
    tries: u32,
}
impl Default for Alive {
    fn default() -> Self {
        Alive { on: false, after: 7_200_000, every: 1000, tries: 10 }
    }
}
static OWN: Mutex<BTreeMap<u64, Own>> = Mutex::new(BTreeMap::new());

fn own(s: u64) -> Own {
    OWN.lock().get(&s).copied().unwrap_or_default()
}
pub fn send_time(s: u64) -> u32 {
    own(s).send_time
}
fn change(s: u64, change: impl FnOnce(&mut Own)) {
    change_in(&mut OWN.lock(), s, change);
}
fn change_in(all: &mut BTreeMap<u64, Own>, s: u64, change: impl FnOnce(&mut Own)) {
    change(all.entry(s).or_insert(Own { sizes: [65536; 2], ..Own::default() }));
}
pub fn set_non_blocking(s: u64, on: bool) {
    change(s, |own| own.non_blocking = on);
    // Scheitert nur, wenn es den Anschluss nicht mehr gibt.
    let _ = control(s, SOCKET_HURRIED, None, on.into());
}
fn set_alive(s: u64, alive: Alive) -> Result<()> {
    for (action, value) in [(SOCKET_ALIVE_AFTER, alive.after), (SOCKET_ALIVE_EVERY, alive.every), (SOCKET_ALIVE_TRIES, alive.tries), (SOCKET_ALIVE, alive.on.into())] {
        control(s, action, None, value)?;
    }
    change(s, |own| own.alive = alive);
    Ok(())
}
pub fn info(s: u64) -> Result<SocketInfo> {
    let mut info = SocketInfo::default();
    check(unsafe { NyuQuerySocket(s, &mut info) })?;
    Ok(info)
}

pub const INTERNET: u16 = 2;
pub const INTERNET6: u16 = 23;
/// So lang ist SOCKADDR_IN, und so lang SOCKADDR_IN6.
pub fn address_size(six: bool) -> i32 {
    if six { 28 } else { 16 }
}
/// Platz für beide
#[repr(C, align(4))]
#[derive(Clone, Copy)]
pub struct InternetAddress([u8; 28]);
impl InternetAddress {
    pub fn of(address: SocketAddress, six: bool) -> Self {
        let mut name = [0; 28];
        name[..2].copy_from_slice(&if six { INTERNET6 } else { INTERNET }.to_le_bytes());
        name[2..4].copy_from_slice(&(address.port as u16).to_be_bytes());
        if six {
            name[8..24].copy_from_slice(&address.ip);
            name[24..].copy_from_slice(&if is_link(&address) { NETWORK_CARD } else { 0 }.to_le_bytes());
        } else {
            name[4..8].copy_from_slice(&address.ip[12..]);
        }
        InternetAddress(name)
    }
    /// Schreibt nur so viel, wie zu dieser Art gehört.
    pub unsafe fn write(self, target: *mut InternetAddress, six: bool) {
        core::ptr::copy_nonoverlapping(self.0.as_ptr(), target.cast(), address_size(six) as usize);
    }
}
/// Gilt nur im eigenen Netz.
pub fn is_link(address: &SocketAddress) -> bool {
    address.ip[0] == 0xfe && address.ip[1] >> 6 == 2
}
/// Keine bestimmte Adresse
pub fn is_any(address: &SocketAddress) -> bool {
    address.ip == [0; 16] || address.as_v4() == Some(0)
}
pub fn is_six(info: &SocketInfo) -> bool {
    info.family != FAMILY_FOUR
}
pub unsafe fn read_address(address: *const InternetAddress, length: i32) -> Result<SocketAddress> {
    if address.is_null() || length < address_size(false) {
        return Err(FAULT);
    }
    let bytes = address.cast::<u8>();
    let port = u16::from_be_bytes(bytes.add(2).cast::<[u8; 2]>().read()).into();
    match bytes.cast::<u16>().read_unaligned() {
        INTERNET => Ok(SocketAddress::v4(u32::from_be_bytes(bytes.add(4).cast::<[u8; 4]>().read()), port)),
        INTERNET6 if length < address_size(true) => Err(FAULT),
        INTERNET6 => {
            let address = SocketAddress { ip: bytes.add(8).cast::<[u8; 16]>().read(), port, zone: bytes.add(24).cast::<u32>().read_unaligned() };
            // Eine Karte, die es nicht gibt
            if is_link(&address) && !matches!(address.zone, 0 | NETWORK_CARD) { Err(ADDRESS_NOT_AVAILABLE) } else { Ok(address) }
        }
        _ => Err(FAMILY_NOT_SUPPORTED),
    }
}
/// Die Adresse muss zur Art des Anschlusses passen.
pub unsafe fn read_for(info: &SocketInfo, address: *const InternetAddress, length: i32) -> Result<SocketAddress> {
    if length < address_size(is_six(info)) {
        return Err(FAULT);
    }
    let read = read_address(address, length)?;
    if (address.cast::<u16>().read_unaligned() == INTERNET6) != is_six(info) {
        return Err(FAMILY_NOT_SUPPORTED);
    }
    Ok(read)
}
/// `length` ist erst der Platz, danach die echte Länge.
unsafe fn write_address(address: SocketAddress, six: bool, target: *mut InternetAddress, length: *mut i32) -> Result<()> {
    if target.is_null() {
        return Ok(()); // nicht gefragt
    }
    if length.is_null() || length.read() < address_size(six) {
        return Err(FAULT);
    }
    InternetAddress::of(address, six).write(target, six);
    length.write(address_size(six));
    Ok(())
}

/// Wartezeit für den Kernel. `None` wartet ewig.
fn wait_until(time: Option<u32>) -> i64 {
    -i64::from(time.unwrap_or(0)) * 10_000
}
fn poll(entries: &mut [SocketPoll], time: Option<u32>) -> Result<bool> {
    let wait = wait_until(time);
    let status = unsafe { NyuPollSockets(entries.as_mut_ptr(), entries.len() as u32, if time.is_some() { &wait } else { null() }) };
    check(status)?;
    Ok(status != Status::TIMEOUT)
}
/// Wartet auf einen Zustand. 0 wartet ewig.
pub fn wait(s: u64, wanted: u32, time: u32) -> Result<u32> {
    let mut entry = [SocketPoll { socket: s, wanted, state: 0 }];
    if poll(&mut entry, (time != 0).then_some(time))? { Ok(entry[0].state) } else { Err(TIMED_OUT) }
}

pub fn control(s: u64, action: u32, address: Option<SocketAddress>, value: u32) -> Result<()> {
    check(unsafe { NyuControlSocket(s, action, address.as_ref().map_or(null(), |address| address), value) })
}

fn create(family: i32, kind: i32, protocol: i32) -> Result<u64> {
    let six = family == INTERNET6.into();
    if family != INTERNET.into() && !six && (family != 0 || protocol == 0) {
        return Err(FAMILY_NOT_SUPPORTED);
    }
    let stream = match (kind, protocol) {
        (1, 0 | 6) | (0, 6) => SOCKET_STREAM,
        (2, 0 | 17) | (0, 17) => 0,
        (1 | 2, 6 | 17) => return Err(PROTOCOL_TYPE),
        (0..=2, _) => return Err(PROTOCOL_NOT_SUPPORTED),
        _ => return Err(SOCKET_NOT_SUPPORTED),
    };
    let mut handle = 0;
    check(unsafe { NyuCreateSocket(&mut handle, stream | if six { SOCKET_SIX } else { 0 }) })?;
    // Unter dieser Nummer könnte noch etwas Altes stehen, wenn jemand sie mit `CloseHandle` geschlossen hat.
    events::forget(handle);
    OWN.lock().remove(&handle);
    change(handle, |_| {});
    Ok(handle)
}
#[bridge::export]
pub extern "system" fn socket(family: i32, kind: i32, protocol: i32) -> u64 {
    handle(create(family, kind, protocol))
}
#[bridge::export]
pub unsafe extern "system" fn WSASocketW(family: i32, kind: i32, protocol: i32, info: u64, group: u32, flags: u32) -> u64 {
    // Merkmale für überlappt und nicht vererbbar, beides ändert hier nichts.
    if group != 0 || flags & !0x81 != 0 {
        return handle(Err(NOT_SUPPORTED));
    }
    let asked = [family, kind, protocol];
    let resolved = if info == 0 { Ok(asked) } else { protocols::resolve(info as *const protocols::Protocol, asked) };
    handle(resolved.and_then(|[family, kind, protocol]| create(family, kind, protocol)))
}
#[bridge::export]
pub unsafe extern "system" fn WSASocketA(family: i32, kind: i32, protocol: i32, info: u64, group: u32, flags: u32) -> u64 {
    WSASocketW(family, kind, protocol, info, group, flags)
}
#[bridge::export]
pub extern "system" fn closesocket(s: u64) -> i32 {
    answer(info(s).and_then(|_| {
        events::forget(s);
        OWN.lock().remove(&s);
        check(unsafe { NtClose(s) })
    }))
}

#[bridge::export]
pub unsafe extern "system" fn bind(s: u64, address: *const InternetAddress, length: i32) -> i32 {
    answer(info(s).and_then(|info| read_for(&info, address, length)).and_then(|address| {
        control(s, SOCKET_BIND, Some(address), 0).map_err(|error| if error == 10051 { ADDRESS_NOT_AVAILABLE } else { error })
    }))
}
#[bridge::export]
pub extern "system" fn listen(s: u64, waiting: i32) -> i32 {
    // SOMAXCONN ist die größte Zahl, die Hinweise für noch mehr sind negativ.
    let most = if waiting < 0 { waiting.unsigned_abs() } else { waiting as u32 };
    answer(match info(s) {
        Ok(info) if info.stream == 0 => Err(NOT_SUPPORTED),
        Ok(_) => control(s, SOCKET_LISTEN, None, most),
        Err(error) => Err(error),
    })
}
unsafe fn start(s: u64, address: *const InternetAddress, length: i32) -> Result<()> {
    let before = info(s)?;
    let address = read_for(&before, address, length)?;
    if before.stream != 0 && (is_any(&address) || address.port == 0) {
        return Err(ADDRESS_NOT_AVAILABLE);
    }
    let result = control(s, SOCKET_CONNECT, Some(address), 0);
    if before.stream == 0 {
        return result;
    }
    if result == Err(WOULD_BLOCK) {
        return Err(ALREADY);
    }
    result?;
    if own(s).non_blocking {
        return Err(WOULD_BLOCK);
    }
    if wait(s, STATE_CONNECTED | STATE_FAILED, 0)? & STATE_CONNECTED == 0 {
        return check(Status(info(s)?.error));
    }
    Ok(())
}
#[bridge::export]
pub unsafe extern "system" fn connect(s: u64, address: *const InternetAddress, length: i32) -> i32 {
    answer(start(s, address, length))
}
#[bridge::export]
pub unsafe extern "system" fn WSAConnect(s: u64, address: *const InternetAddress, length: i32, data: u64, back: u64, quality: u64,
    group: u64) -> i32 {
    if [data, back, quality, group] != [0; 4] {
        return answer(Err(NOT_SUPPORTED));
    }
    connect(s, address, length)
}
#[bridge::export]
pub unsafe extern "system" fn accept(s: u64, address: *mut InternetAddress, length: *mut i32) -> u64 {
    handle(loop {
        let (mut new, mut from) = (0, SocketAddress::default());
        match check(NyuAcceptSocket(s, &mut new, &mut from)) {
            Ok(()) => {
                // Übernimmt die Einstellungen des wartenden.
                let own = own(s);
                change(new, |new| *new = own);
                events::forget(new);
                events::inherit(s, new);
                let six = info(s).is_ok_and(|info| is_six(&info));
                if let Err(error) = write_address(from, six, address, length) {
                    closesocket(new);
                    break Err(error);
                }
                break Ok(new);
            }
            Err(WOULD_BLOCK) if !own(s).non_blocking => if let Err(error) = wait(s, STATE_INCOMING, 0) {
                break Err(error);
            },
            Err(error) => break Err(error),
        }
    })
}
#[bridge::export]
pub unsafe extern "system" fn WSAAccept(s: u64, address: *mut InternetAddress, length: *mut i32, condition: u64, _data: u64) -> u64 {
    if condition != 0 {
        return handle(Err(NOT_SUPPORTED));
    }
    accept(s, address, length)
}
#[bridge::export]
pub unsafe extern "system" fn getsockname(s: u64, address: *mut InternetAddress, length: *mut i32) -> i32 {
    answer(info(s).and_then(|info| match info.local.port {
        _ if address.is_null() => Err(FAULT),
        0 => Err(INVALID), // noch keine
        _ => write_address(info.local, is_six(&info), address, length),
    }))
}
#[bridge::export]
pub unsafe extern "system" fn getpeername(s: u64, address: *mut InternetAddress, length: *mut i32) -> i32 {
    answer(info(s).and_then(|info| match info.peer.port {
        0 => Err(10057),
        _ if address.is_null() => Err(FAULT),
        _ => write_address(info.peer, is_six(&info), address, length),
    }))
}
/// Mit Daten zum Abschied geht es bei TCP auch unter Windows nicht.
#[bridge::export]
pub extern "system" fn WSASendDisconnect(s: u64, data: u64) -> i32 {
    if data != 0 { answer(Err(NO_PROTOCOL_OPTION)) } else { shutdown(s, 1) }
}
#[bridge::export]
pub extern "system" fn WSARecvDisconnect(s: u64, data: u64) -> i32 {
    if data != 0 { answer(Err(NO_PROTOCOL_OPTION)) } else { shutdown(s, 0) }
}
#[bridge::export]
pub extern "system" fn shutdown(s: u64, how: i32) -> i32 {
    answer(match how {
        0..=2 => control(s, SOCKET_SHUT, None, how as u32 + 1),
        _ => info(s).and(Err(INVALID)),
    })
}

pub unsafe fn put(s: u64, data: *const u8, length: usize, flags: u32, to: Option<SocketAddress>) -> Result<usize> {
    if flags != 0 {
        return Err(NOT_SUPPORTED);
    }
    let kind = info(s)?;
    if data.is_null() && length > 0 {
        return Err(FAULT);
    }
    let to = to.filter(|_| kind.stream == 0);
    if kind.stream == 0 && length > 65507 {
        return Err(MESSAGE_SIZE);
    }
    let own = own(s);
    let mut done = 0;
    loop {
        let part = (length - done).min(65536) as u32;
        let mut sent = 0;
        match check(NyuSendSocket(s, data.wrapping_add(done), part, to.as_ref().map_or(null(), |to| to), &mut sent)) {
            Ok(()) => {
                done += sent as usize;
                if done >= length || kind.stream == 0 {
                    return Ok(done);
                }
            }
            Err(WOULD_BLOCK) if done > 0 && own.non_blocking => return Ok(done),
            Err(WOULD_BLOCK) if !own.non_blocking => match wait(s, STATE_WRITABLE | STATE_FAILED, own.send_time) {
                Err(TIMED_OUT) if done > 0 => return Ok(done),
                result => drop(result?),
            },
            Err(error) => return Err(error),
        }
    }
}
/// Länge, Absender, und ob ein Paket zu groß war. Sein Rest ist dann verloren.
pub unsafe fn take(s: u64, data: *mut u8, room: usize, flags: u32) -> Result<(usize, SocketAddress, bool)> {
    let kind = info(s)?;
    let known = if kind.stream != 0 { PEEK | WAIT_ALL } else { PEEK };
    if flags & !known != 0 || flags == PEEK | WAIT_ALL {
        return Err(NOT_SUPPORTED);
    }
    if data.is_null() && room > 0 {
        return Err(FAULT);
    }
    let own = own(s);
    let (mut done, mut from) = (0, SocketAddress::default());
    loop {
        let part = (room - done).min(65536) as u32;
        let mut length = 0;
        match check(NyuReceiveSocket(s, data.wrapping_add(done), part, flags & PEEK, &mut from, &mut length)) {
            Ok(()) if kind.stream == 0 && length > part => return Ok((part as usize, from, true)),
            Ok(()) => {
                done += length as usize;
                if length == 0 || done == room || flags & WAIT_ALL == 0 {
                    return Ok((done, from, false));
                }
            }
            Err(WOULD_BLOCK) if done > 0 && own.non_blocking => return Ok((done, from, false)),
            Err(WOULD_BLOCK) if !own.non_blocking => match wait(s, STATE_READABLE, own.receive_time) {
                Err(TIMED_OUT) if done > 0 => return Ok((done, from, false)),
                result => drop(result?),
            },
            // Was schon da ist, geht nicht verloren. Der Fehler kommt beim nächsten Aufruf.
            Err(_) if done > 0 => return Ok((done, from, false)),
            Err(error) => return Err(error),
        }
    }
}
/// Ziel eines Pakets, falls eins genannt ist
unsafe fn target(s: u64, to: *const InternetAddress, length: i32) -> Result<Option<SocketAddress>> {
    if to.is_null() { Ok(None) } else { read_for(&info(s)?, to, length).map(Some) }
}
#[bridge::export]
pub unsafe extern "system" fn send(s: u64, data: *const u8, length: i32, flags: u32) -> i32 {
    count(put(s, data, length.max(0) as usize, flags, None).map(|count| count as i32))
}
#[bridge::export]
pub unsafe extern "system" fn sendto(s: u64, data: *const u8, length: i32, flags: u32, to: *const InternetAddress, to_length: i32) -> i32 {
    let to = target(s, to, to_length);
    count(to.and_then(|to| put(s, data, length.max(0) as usize, flags, to)).map(|count| count as i32))
}
#[bridge::export]
pub unsafe extern "system" fn recv(s: u64, data: *mut u8, room: i32, flags: u32) -> i32 {
    recvfrom(s, data, room, flags, null_mut(), null_mut())
}
#[bridge::export]
pub unsafe extern "system" fn recvfrom(s: u64, data: *mut u8, room: i32, flags: u32, from: *mut InternetAddress, length: *mut i32) -> i32 {
    count((|| {
        let info = info(s)?;
        // Bei einer Verbindung steht der Absender ohnehin fest. Vorher prüfen, sonst wäre das Paket verloren.
        let wanted = info.stream == 0 && !from.is_null();
        if wanted && (length.is_null() || length.read() < address_size(is_six(&info))) {
            return Err(FAULT);
        }
        let (count, address, cut) = take(s, data, room.max(0) as usize, flags)?;
        if wanted {
            write_address(address, is_six(&info), from, length)?;
        }
        if cut { Err(MESSAGE_SIZE) } else { Ok(count as i32) }
    })())
}

/// WSABUF
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Buffer {
    pub length: u32,
    pub data: *mut u8,
}
/// Verteilt Bytes der Reihe nach auf die Puffer.
pub unsafe fn scatter(buffers: &[Buffer], mut bytes: &[u8]) {
    for part in buffers {
        let (now, later) = bytes.split_at(bytes.len().min(part.length as usize));
        core::ptr::copy_nonoverlapping(now.as_ptr(), part.data, now.len());
        bytes = later;
    }
}
unsafe fn gather(buffers: *const Buffer, count: u32) -> Result<Vec<u8>> {
    if buffers.is_null() {
        return Err(FAULT);
    }
    let buffers = core::slice::from_raw_parts(buffers, count as usize);
    Ok(buffers.iter().filter(|part| part.length > 0).flat_map(|part| core::slice::from_raw_parts(part.data, part.length as usize)).copied().collect())
}
#[bridge::export]
pub unsafe extern "system" fn WSASendTo(s: u64, buffers: *const Buffer, number: u32, sent: *mut u32, flags: u32, to: *const InternetAddress,
    to_length: i32, overlapped: u64, routine: u64) -> i32 {
    if overlapped != 0 || routine != 0 {
        return answer(target(s, to, to_length).and_then(|to| overlapped::send(s, buffers, number, sent, flags, to, overlapped, routine)));
    }
    answer((|| {
        let to = target(s, to, to_length)?;
        if sent.is_null() {
            return Err(FAULT); // vorher, sonst schickt das Programm es noch einmal
        }
        // Ein einzelner Puffer ist der häufigste Fall, der braucht keine Kopie.
        let count = match (number, buffers.is_null()) {
            (1, false) => put(s, (*buffers).data, (*buffers).length as usize, flags, to)?,
            _ => {
                let bytes = gather(buffers, number)?;
                put(s, bytes.as_ptr(), bytes.len(), flags, to)?
            }
        };
        sent.write(count as u32);
        Ok(())
    })())
}
#[bridge::export]
pub unsafe extern "system" fn WSASend(s: u64, buffers: *const Buffer, number: u32, sent: *mut u32, flags: u32, overlapped: u64,
    routine: u64) -> i32 {
    WSASendTo(s, buffers, number, sent, flags, null(), 0, overlapped, routine)
}
#[bridge::export]
pub unsafe extern "system" fn WSARecvFrom(s: u64, buffers: *const Buffer, number: u32, got: *mut u32, flags: *mut u32,
    from: *mut InternetAddress, length: *mut i32, overlapped: u64, routine: u64) -> i32 {
    if overlapped != 0 || routine != 0 {
        return answer(overlapped::receive(s, buffers, number, got, flags, from, length, overlapped, routine));
    }
    if buffers.is_null() || got.is_null() || flags.is_null() {
        return answer(Err(FAULT));
    }
    let buffers = core::slice::from_raw_parts(buffers, number as usize);
    if let [one] = buffers {
        let count = recvfrom(s, one.data, one.length.min(i32::MAX as u32) as i32, flags.read(), from, length);
        if count < 0 {
            return -1;
        }
        got.write(count as u32);
        flags.write(0);
        return 0;
    }
    let room: usize = buffers.iter().map(|part| part.length as usize).sum();
    let mut all = alloc::vec![0; room.min(1 << 20)];
    let count = recvfrom(s, all.as_mut_ptr(), all.len() as i32, flags.read(), from, length);
    if count < 0 {
        return -1;
    }
    scatter(buffers, &all[..count as usize]);
    got.write(count as u32);
    flags.write(0);
    0
}
#[bridge::export]
pub unsafe extern "system" fn WSARecv(s: u64, buffers: *const Buffer, number: u32, got: *mut u32, flags: *mut u32, overlapped: u64,
    routine: u64) -> i32 {
    WSARecvFrom(s, buffers, number, got, flags, null_mut(), null_mut(), overlapped, routine)
}

// Einstellungen

#[bridge::export]
pub unsafe extern "system" fn setsockopt(s: u64, level: i32, name: i32, value: *const u8, length: i32) -> i32 {
    answer(info(s).and_then(|info| {
        match (level, name) {
            // Nach `AcceptEx`: Übernimmt die Einstellungen des wartenden, wie bei `accept`.
            (SOCKET_LEVEL, 0x700b) => {
                if value.is_null() || length < size_of::<nt::Word>() as i32 {
                    return Err(FAULT);
                }
                let listener = client::sign(value.cast::<nt::Word>().read_unaligned());
                self::info(listener)?;
                let own = own(listener);
                change(s, |new| *new = own);
                set_alive(s, own.alive)?;
                return control(s, SOCKET_NODELAY, None, own.nodelay.into());
            }
            // Nach `ConnectEx`, hier fehlt dann schon nichts mehr.
            (SOCKET_LEVEL, 0x7010) => return if info.state & STATE_CONNECTED != 0 { Ok(()) } else { Err(10057) },
            _ => {}
        }
        if value.is_null() || length < 1 {
            return Err(FAULT);
        }
        // Manche Schalter kommen als einzelnes Byte.
        let number = if length < 4 { value.read().into() } else { value.cast::<u32>().read_unaligned() };
        match (level, name) {
            (SOCKET_LEVEL, 0x1001 | 0x1002) => change(s, |own| own.sizes[name as usize & 1] = number),
            (SOCKET_LEVEL, 0x1005) => change(s, |own| own.send_time = number),
            (SOCKET_LEVEL, 0x1006) => change(s, |own| own.receive_time = number),
            // Zwei Programme am selben Port gibt es nie, das meldet `bind`.
            (SOCKET_LEVEL, 4) => change(s, |own| own.reuse = number != 0),
            (SOCKET_LEVEL, -5) if number != 0 => {}
            (SOCKET_LEVEL, 0x8) if info.stream != 0 => set_alive(s, Alive { on: number != 0, ..own(s).alive })?,
            // Ausschalten, was es gar nicht gibt: Rundruf, Dringendes, Warten beim Schließen
            (SOCKET_LEVEL, 0x20 | 0x100) if number == 0 => {}
            (SOCKET_LEVEL, 0x80) if number & 0xffff == 0 => {}
            (SOCKET_LEVEL, -129) if number != 0 => {}
            (6, 1) if info.stream != 0 => {
                control(s, SOCKET_NODELAY, None, u32::from(number != 0))?;
                change(s, |own| own.nodelay = number != 0);
            }
            // TCP_KEEPIDLE, TCP_KEEPCNT and TCP_KEEPINTVL, in seconds
            (6, 3 | 16 | 17) => {
                if info.stream == 0 || number == 0 && name != 16 || number > 255 && name == 16 {
                    return Err(INVALID);
                }
                let (mut alive, time) = (own(s).alive, number.saturating_mul(1000));
                match name {
                    3 => alive.after = time,
                    16 => alive.tries = number,
                    _ => alive.every = time,
                }
                set_alive(s, alive)?;
            }
            // IPV6_V6ONLY: nur solange er keine Adresse hat
            (IPV6_LEVEL, 27) if is_six(&info) => control(s, SOCKET_BOTH, None, u32::from(number == 0))?,
            _ => return Err(NO_PROTOCOL_OPTION),
        }
        Ok(())
    }))
}
#[bridge::export]
pub unsafe extern "system" fn getsockopt(s: u64, level: i32, name: i32, value: *mut u8, length: *mut i32) -> i32 {
    answer(info(s).and_then(|info| {
        if value.is_null() || length.is_null() {
            return Err(FAULT);
        }
        if level == SOCKET_LEVEL && matches!(name, 0x2004 | 0x2005) {
            return protocols::of_socket(s, value, length, name == 0x2005);
        }
        let own = own(s);
        let mut most = 4;
        let number = match (level, name) {
            (SOCKET_LEVEL, 0x8) if info.stream != 0 => {
                most = 1;
                own.alive.on.into()
            }
            (6, 3 | 16 | 17) if info.stream == 0 => return Err(INVALID),
            (6, 3) => own.alive.after / 1000,
            (6, 16) => own.alive.tries,
            (6, 17) => own.alive.every / 1000,
            (SOCKET_LEVEL, 0x1007) if info.error != 0 => error_of(Status(info.error)),
            (SOCKET_LEVEL, 0x1007 | 0x20 | 0x100) => 0,
            (SOCKET_LEVEL, 0x1008) => if info.stream != 0 { 1 } else { 2 },
            (SOCKET_LEVEL, 0x1001 | 0x1002) => own.sizes[name as usize & 1],
            (SOCKET_LEVEL, 0x2003) => match (info.stream, is_six(&info)) { // größtes Paket
                (0, false) => 1472,
                (0, true) => 1452,
                _ => 0,
            },
            (SOCKET_LEVEL, 0x1005) => own.send_time,
            (SOCKET_LEVEL, 0x1006) => own.receive_time,
            (SOCKET_LEVEL, 4) => own.reuse.into(),
            (SOCKET_LEVEL, 0x80) => 0,
            (SOCKET_LEVEL, -129) => 1,
            (6, 1) if info.stream != 0 => own.nodelay.into(),
            (IPV6_LEVEL, 27) if is_six(&info) => u32::from(info.family == FAMILY_SIX),
            _ => return Err(NO_PROTOCOL_OPTION),
        };
        let bytes = number.to_le_bytes();
        let count = (length.read().max(0) as usize).min(most);
        if count == 0 {
            return Err(FAULT);
        }
        core::ptr::copy_nonoverlapping(bytes.as_ptr(), value, count);
        length.write(count as i32);
        Ok(())
    }))
}
#[bridge::export]
pub unsafe extern "system" fn ioctlsocket(s: u64, command: u32, argument: *mut u32) -> i32 {
    answer(info(s).and_then(|info| {
        if argument.is_null() {
            return Err(FAULT);
        }
        match command {
            // Mit Ereignissen wartet ein Anschluss nie, das lässt sich nicht zurückstellen.
            NON_BLOCKING if argument.read() == 0 && events::watches(s) => return Err(INVALID),
            NON_BLOCKING => set_non_blocking(s, argument.read() != 0),
            READY_BYTES => argument.write(info.available),
            _ => return Err(NOT_SUPPORTED),
        }
        Ok(())
    }))
}
#[bridge::export]
pub unsafe extern "system" fn WSAIoctl(s: u64, code: u32, input: *mut u32, input_length: u32, output: *mut u32, output_length: u32,
    returned: *mut u32, overlapped: u64, routine: u64) -> i32 {
    if overlapped != 0 || routine != 0 {
        return answer(Err(NOT_SUPPORTED));
    }
    const WORD: u32 = size_of::<nt::Word>() as u32;
    if code == EXTRA_FUNCTION {
        return answer(info(s).and_then(|_| {
            if input.is_null() || input_length < 16 || output.is_null() || output_length < WORD || returned.is_null() {
                return Err(FAULT);
            }
            let function = extra::function(input.cast::<[u8; 16]>().read_unaligned()).ok_or(NOT_SUPPORTED)?;
            output.cast::<nt::Word>().write_unaligned(function as nt::Word);
            returned.write(WORD);
            Ok(())
        }));
    }
    if BASE_HANDLES.contains(&code) {
        return answer(info(s).and_then(|_| {
            if output.is_null() || output_length < WORD || returned.is_null() {
                return Err(FAULT);
            }
            output.cast::<nt::Word>().write_unaligned(s as nt::Word);
            returned.write(WORD);
            Ok(())
        }));
    }
    if code == ALIVE_VALUES {
        return answer(info(s).and_then(|info| {
            if info.stream == 0 {
                return Err(NOT_SUPPORTED);
            }
            if input.is_null() || input_length < 12 || returned.is_null() {
                return Err(FAULT);
            }
            let [on, after, every] = input.cast::<[u32; 3]>().read_unaligned();
            let before = own(s).alive;
            set_alive(s, if on != 0 { Alive { on: true, after, every, ..before } } else { Alive { on: false, ..before } })?;
            returned.write(0);
            Ok(())
        }));
    }
    let (argument, size) = if code == READY_BYTES { (output, output_length) } else { (input, input_length) };
    if matches!(code, NON_BLOCKING | READY_BYTES) && (size < 4 || returned.is_null()) {
        return answer(Err(FAULT));
    }
    let mut none = 0;
    let result = ioctlsocket(s, code, if argument.is_null() { &mut none } else { argument });
    if result == 0 {
        returned.write(if code == READY_BYTES { 4 } else { 0 });
    }
    result
}

// Auf mehrere warten

#[bridge::export]
pub unsafe extern "system" fn select(_count: i32, readable: *mut nt::Word, writable: *mut nt::Word, failed: *mut nt::Word, timeout: *const [i32; 2]) -> i32 {
    count((|| {
        // Beim dritten Satz zählt nur, was nie zustande kam. Eine getrennte Verbindung ist lesbar.
        let sets = [(readable, STATE_READABLE), (writable, STATE_WRITABLE), (failed, STATE_UNOPENED)];
        // Jeder Anschluss einmal, mit allen Wünschen zusammen
        let mut wishes = BTreeMap::new();
        for (set, wanted) in sets.into_iter().filter(|(set, _)| !set.is_null()) {
            for i in 0..set.cast::<u32>().read() as usize {
                *wishes.entry(set.add(1 + i).read()).or_insert(0) |= wanted;
                if wishes.len() > MOST_POLLED as usize {
                    return Err(INVALID);
                }
            }
        }
        if wishes.is_empty() {
            return Err(INVALID);
        }
        let time = match timeout.as_ref() {
            None => None,
            Some(&[seconds, micro]) if seconds >= 0 && micro >= 0 => {
                Some((seconds as u32).saturating_mul(1000).saturating_add((micro as u32).div_ceil(1000)))
            }
            Some(_) => return Err(INVALID),
        };
        let mut entries: Vec<_> = wishes.into_iter().map(|(socket, wanted)| SocketPoll { socket: client::sign(socket), wanted, state: 0 }).collect();
        poll(&mut entries, time)?;
        let mut total = 0;
        for (set, wanted) in sets.into_iter().filter(|(set, _)| !set.is_null()) {
            let mut left = 0;
            for i in 0..set.cast::<u32>().read() as usize {
                let socket = set.add(1 + i).read();
                if entries.binary_search_by_key(&socket, |entry| entry.socket as nt::Word).is_ok_and(|at| entries[at].state & wanted != 0) {
                    set.add(1 + left).write(socket);
                    left += 1;
                }
            }
            set.cast::<u32>().write(left as u32);
            total += left;
        }
        Ok(total as i32)
    })())
}
/// WSAPOLLFD: Anschluss, gewünschte Ereignisse, eingetretene
#[repr(C)]
pub struct PollEntry {
    socket: nt::Word,
    events: u16,
    happened: u16,
}
const POLL_IN: u16 = 0x100;
const POLL_OUT: u16 = 0x10;
#[bridge::export]
pub unsafe extern "system" fn WSAPoll(all: *mut PollEntry, number: u32, time: i32) -> i32 {
    count((|| {
        if all.is_null() || number == 0 || number > MOST_POLLED {
            return Err(if all.is_null() { FAULT } else { INVALID });
        }
        let all = core::slice::from_raw_parts_mut(all, number as usize);
        let mut entries = Vec::new();
        let mut bad = 0;
        for entry in all.iter_mut() {
            entry.happened = 0;
            if entry.socket as nt::SignedWord >= 0 && info(client::sign(entry.socket)).is_err() {
                entry.happened = 4; // kein Anschluss
                bad += 1;
            } else if entry.socket as nt::SignedWord >= 0 {
                let mut wanted = STATE_FAILED | STATE_FINISHED;
                wanted |= if entry.events & POLL_IN != 0 { STATE_READABLE } else { 0 };
                wanted |= if entry.events & POLL_OUT != 0 { STATE_WRITABLE } else { 0 };
                entries.push(SocketPoll { socket: client::sign(entry.socket), wanted, state: 0 });
            }
        }
        if entries.is_empty() {
            return if bad > 0 { Ok(bad) } else { Err(INVALID) };
        }
        let time = if bad > 0 { Some(0) } else { u32::try_from(time).ok() };
        poll(&mut entries, time)?;
        let mut entries = entries.iter();
        let mut total = bad;
        for entry in all.iter_mut().filter(|entry| entry.socket as nt::SignedWord >= 0 && entry.happened == 0) {
            let state = entries.next().map_or(0, |entry| entry.state);
            let bit = |state_bit, bit| if state & state_bit != 0 { bit } else { 0 };
            entry.happened = bit(STATE_READABLE, entry.events & POLL_IN) | bit(STATE_FAILED, 1 | 2) | bit(STATE_FINISHED, 2)
                | if state & STATE_FAILED == 0 { bit(STATE_WRITABLE, entry.events & POLL_OUT) } else { 0 };
            total += i32::from(entry.happened != 0);
        }
        Ok(total)
    })())
}
