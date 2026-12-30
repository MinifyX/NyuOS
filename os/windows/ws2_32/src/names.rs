// SPDX-License-Identifier: GPL-2.0-or-later
//! Namen und Adressen. Gefragt wird der Nameserver, den das Netz nennt, wie jedes andere Ziel auch über die Firewall.
use crate::{socket::{address_size, closesocket, connect, is_link, read_address, recv, send, setsockopt, socket, InternetAddress, INTERNET, INTERNET6}, *};
use alloc::{boxed::Box, collections::BTreeMap, string::String};
use client::{kernel32::{CloseHandle, CreateFileW, GetCurrentThreadId, ReadFile}, ntdll::*, Mutex};
use core::{ffi::CStr, net::Ipv6Addr, ptr::null_mut};
use netz::{as_v4, dns, v4, V4};
use nt::net::{NetworkInfo, SocketAddress, NETWORK_CARD};

const LOCAL: u32 = 0x7f00_0001;
const LOCAL6: u128 = 1;
/// So heißt dieser PC.
pub fn own_name() -> String {
    let mut info = NetworkInfo::default();
    unsafe { NyuQueryNetwork(&mut info) };
    info.computer().into()
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetTickCount64() -> nt::Full;
}
/// So lange darf eine Antwort dauern, in Millisekunden. Danach ist der nächste Server dran, dann alle noch einmal.
const PATIENCE: [u32; 2] = [2000, 4000];

/// Name, Port, TCP und UDP
const SERVICES: [(&str, u16, bool, bool); 22] = [("ftp-data", 20, true, false), ("ftp", 21, true, false), ("ssh", 22, true, false),
    ("telnet", 23, true, false), ("smtp", 25, true, false), ("time", 37, true, true), ("domain", 53, true, true), ("tftp", 69, false, true),
    ("http", 80, true, false), ("pop3", 110, true, false), ("ntp", 123, false, true), ("imap", 143, true, false), ("snmp", 161, false, true),
    ("ldap", 389, true, false), ("https", 443, true, true), ("microsoft-ds", 445, true, false), ("submission", 587, true, false),
    ("ldaps", 636, true, false), ("ftps", 990, true, false), ("imaps", 993, true, false), ("pop3s", 995, true, false), ("ms-wbt-server", 3389, true, true)];

/// Vier Teile, dezimal, wie `inet_pton`
fn dotted(text: &str) -> Option<u32> {
    let mut parts = text.split('.');
    let mut ip = 0;
    for _ in 0..4 {
        let part = parts.next().filter(|part| (1..=3).contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_digit()))?;
        ip = ip << 8 | u32::from(part.parse::<u8>().ok()?);
    }
    parts.next().is_none().then_some(ip)
}
fn text_of(ip: u32) -> String {
    let [a, b, c, d] = ip.to_be_bytes();
    format!("{a}.{b}.{c}.{d}")
}

fn at(ip: u128, port: u16) -> SocketAddress {
    SocketAddress { ip: ip.to_be_bytes(), port: port.into(), zone: 0 }
}
/// Ohne Port. Adressen des eigenen Netzes nennen dahinter die Karte.
fn text_of_address(address: &SocketAddress, six: bool) -> String {
    match address.as_v4().filter(|_| !six) {
        Some(ip) => text_of(ip),
        None if address.zone != 0 && is_link(address) => format!("{}%{}", Ipv6Addr::from(address.ip), address.zone),
        None => format!("{}", Ipv6Addr::from(address.ip)),
    }
}
/// IPv6, dahinter darf bei Adressen des eigenen Netzes die Karte stehen.
fn sixth(text: &str) -> Option<SocketAddress> {
    let (ip, zone) = match text.split_once('%') {
        Some((ip, zone)) => (ip, zone.parse::<u32>().ok().filter(|&zone| zone == NETWORK_CARD)?),
        None => (text, 0),
    };
    let address = SocketAddress { ip: ip.parse::<Ipv6Addr>().ok()?.octets(), port: 0, zone };
    (zone == 0 || is_link(&address)).then_some(address)
}
/// Eine Adresse als Zahlen, gleich welcher Art
fn numeric(text: &str) -> Option<u128> {
    address(text.as_bytes()).map(v4).or_else(|| sixth(text).map(|address| u128::from_be_bytes(address.ip)))
}

fn random() -> u16 {
    let mut bytes = [0; 2];
    let status = unsafe { NtQuerySystemInformation(nt::SYSTEM_RANDOM, bytes.as_mut_ptr(), 2, null_mut()) };
    // Ohne Zufall ließen sich Antworten fälschen.
    assert!(status == Status::SUCCESS);
    u16::from_ne_bytes(bytes)
}
/// Alle Adressen eines Namens, für `None` beide Arten. Vorn steht, was am ehesten klappt.
fn resolve_any(name: &str, six: Option<bool>) -> Result<Vec<u128>> {
    if let Some(six) = six {
        return resolve(name, six);
    }
    if let Some(ip) = numeric(name) {
        return Ok(Vec::from([ip]));
    }
    if let Some(mut all) = listed(name) {
        all.sort_by_key(|&ip| as_v4(ip).is_some());
        return Ok(all);
    }
    let mut info = NetworkInfo::default();
    check(unsafe { NyuQueryNetwork(&mut info) })?;
    // Mit einer Adresse nur für das eigene Netz (fc00::/7) kommt man nicht ins Internet.
    let has = |wide: bool| info.addresses.iter().any(|ip| ip[0] != 0 && (!wide || ip[0] >> 1 != 0x7e));
    let four = resolve(name, false);
    // Gibt es den Namen gar nicht, dann auch nicht für die andere Art.
    if matches!(four, Err(HOST_NOT_FOUND | ACCESS)) || !has(false) && !is_here(name) {
        return four;
    }
    let mut all = match (resolve(name, true), four) {
        (Ok(all), four) => all.into_iter().chain(four.unwrap_or_default()).collect(),
        (Err(_), Ok(four)) => four,
        (Err(error), Err(_)) => return Err(error),
    };
    all.sort_by_key(|&ip: &u128| as_v4(ip).map_or(if ip == LOCAL6 || has(ip >> 121 != 0x7e) { 0 } else { 2 }, |_| 1));
    Ok(all)
}
/// `localhost` und alles darunter bleibt nach RFC 6761 auf diesem Rechner.
fn is_here(name: &str) -> bool {
    let plain = name.strip_suffix('.').unwrap_or(name).to_ascii_lowercase();
    plain == "localhost" || plain.ends_with(".localhost") || plain == own_name().to_ascii_lowercase()
}
/// Was von Hand in der Datei `hosts` steht, geht vor. Ändern dürfen sie nur Administratoren. `None`: Der Name steht nicht darin.
fn listed(name: &str) -> Option<Vec<u128>> {
    /// Längeres liest niemand, sonst hielte eine kaputte Datei jede Verbindung auf.
    const MOST: usize = 4 << 20;
    const SHARE_ALL: u32 = 7;
    const OPEN_EXISTING: u32 = 3;
    let path: Vec<u16> = r"C:\Windows\System32\drivers\etc\hosts".encode_utf16().chain([0]).collect();
    let mut data = Vec::new();
    unsafe {
        let file = CreateFileW(path.as_ptr(), nt::access::FILE_READ_DATA, SHARE_ALL, 0, OPEN_EXISTING, 0, 0);
        if file == u64::MAX {
            return None;
        }
        let (mut part, mut got) = (alloc::vec![0u8; 0x4000], 0);
        while data.len() < MOST && ReadFile(file, part.as_mut_ptr(), part.len() as u32, &mut got, 0) != 0 && got != 0 {
            data.extend_from_slice(&part[..got as usize]);
        }
        CloseHandle(file);
    }
    let name = name.strip_suffix('.').unwrap_or(name);
    let all: Vec<u128> = data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&data).split(|&byte| byte == b'\n').filter_map(|line| {
        let line = core::str::from_utf8(line.split(|&byte| byte == b'#').next()?).ok()?;
        let mut words = line.split_ascii_whitespace();
        let ip = numeric(words.next()?)?;
        words.any(|word| word.strip_suffix('.').unwrap_or(word).eq_ignore_ascii_case(name)).then_some(ip)
    }).collect();
    (!all.is_empty()).then_some(all)
}
fn resolve(name: &str, six: bool) -> Result<Vec<u128>> {
    if let Some(ip) = numeric(name) {
        // Eine Adresse der falschen Art
        return if as_v4(ip).is_none() == six { Ok(Vec::from([ip])) } else { Err(HOST_NOT_FOUND) };
    }
    if is_here(name) {
        return Ok(Vec::from([if six { LOCAL6 } else { v4(LOCAL) }]));
    }
    if let Some(mut all) = listed(name) {
        all.retain(|&ip| as_v4(ip).is_none() == six);
        return if all.is_empty() { Err(NO_DATA) } else { Ok(all) };
    }
    let mut info = NetworkInfo::default();
    check(unsafe { NyuQueryNetwork(&mut info) })?;
    if info.ip == 0 && info.addresses[0] == [0; 16] {
        return Err(NET_DOWN);
    }
    if dns::question(0, name, six).is_none() {
        return Err(HOST_NOT_FOUND);
    }
    let servers: Vec<u128> = info.names.into_iter().filter(|&ip| ip != 0).map(v4)
        .chain(info.names6.map(u128::from_be_bytes).into_iter().filter(|&ip| ip != 0)).collect();
    let mut result = Err(if servers.is_empty() { NO_RECOVERY } else { TRY_AGAIN });
    for time in PATIENCE {
        for &server in &servers {
            match ask(server, name, six, time) {
                Ok(dns::Answer::Found(all)) => return Ok(all),
                Ok(dns::Answer::Unknown) => return Err(HOST_NOT_FOUND),
                Ok(dns::Answer::Empty) => return Err(NO_DATA),
                // Die Firewall sagt nein, da hilft kein zweiter Versuch.
                Err(ACCESS) => return Err(ACCESS),
                Ok(dns::Answer::Failed) | Err(_) => result = Err(TRY_AGAIN),
            }
        }
    }
    result
}
/// Für jede Frage ein neuer Port und eine neue Nummer, beides Zufall
fn ask(server: u128, name: &str, six: bool, time: u32) -> Result<dns::Answer> {
    let id = random();
    let question = dns::question(id, name, six).ok_or(HOST_NOT_FOUND)?;
    let wide = as_v4(server).is_none();
    let s = socket(if wide { INTERNET6 } else { INTERNET }.into(), 2, 0);
    if s == u64::MAX {
        return Err(last_error());
    }
    let to = InternetAddress::of(at(server, 53), wide);
    let mut buffer = [0u8; 1500];
    let result = unsafe {
        // Falsche Antworten zählen nicht, verlängern aber auch nichts.
        let end = GetTickCount64() + u64::from(time);
        if connect(s, &to, address_size(wide)) != 0 || send(s, question.as_ptr(), question.len() as i32, 0) < 0 {
            Err(last_error())
        } else {
            loop {
                let left = end.saturating_sub(GetTickCount64()) as u32;
                if left == 0 {
                    break Err(TRY_AGAIN);
                }
                setsockopt(s, 0xffff, 0x1006, (&raw const left).cast(), 4);
                match recv(s, buffer.as_mut_ptr(), buffer.len() as i32, 0) {
                    count @ 0.. => if let Some(answer) = dns::answer(id, name, six, &buffer[..count as usize]) {
                        break Ok(answer);
                    },
                    _ => break Err(last_error()),
                }
            }
        }
    };
    closesocket(s);
    result
}
fn service(name: &str, stream: Option<bool>) -> Option<u16> {
    if !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_digit()) {
        return name.parse().ok();
    }
    SERVICES.iter().find(|(own, _, tcp, udp)| own.eq_ignore_ascii_case(name) && stream.is_none_or(|stream| if stream { *tcp } else { *udp }))
        .map(|&(_, port, ..)| port)
}

/// ADDRINFOA und ADDRINFOW, dahinter gleich die Adresse. Beide sehen gleich aus.
#[repr(C)]
pub struct AddressInfo {
    flags: i32,
    family: i32,
    kind: i32,
    protocol: i32,
    length: usize,
    name: *mut u8,
    address: *mut InternetAddress,
    next: *mut AddressInfo,
    place: InternetAddress,
}
fn list(node: Option<String>, port_name: Option<String>, hints: Option<&AddressInfo>, wide: bool) -> Result<*mut AddressInfo> {
    const PASSIVE: i32 = 1;
    const NAME: i32 = 2;
    const NUMERIC: i32 = 4;
    const NUMERIC_PORT: i32 = 8;
    /// Für IPv6: notfalls IPv4 als `::ffff:a.b.c.d`, oder beides zusammen
    const ALL: i32 = 0x100;
    const MAPPED: i32 = 0x800;
    let (flags, family, kind, protocol) = hints.map_or((0, 0, 0, 0), |hints| (hints.flags, hints.family, hints.kind, hints.protocol));
    if node.is_none() && port_name.is_none() {
        return Err(HOST_NOT_FOUND);
    }
    if node.is_none() && flags & NAME != 0 {
        return Err(NO_RECOVERY);
    }
    let stream = match (kind, protocol) {
        (0, 0) => None,
        (0 | 1, 6) | (1, 0) => Some(true),
        (0 | 2, 17) | (2, 0) => Some(false),
        _ => return Err(SOCKET_NOT_SUPPORTED),
    };
    let port = match &port_name {
        None => 0,
        Some(name) if flags & NUMERIC_PORT != 0 && name.parse::<u16>().is_err() => return Err(HOST_NOT_FOUND),
        Some(name) => service(name, stream).ok_or(10109u32)?,
    };
    let six = match family {
        0 => None,
        2 => Some(false),
        23 => Some(true),
        _ => return Err(FAMILY_NOT_SUPPORTED),
    };
    let own = |ips: [u128; 2]| -> Vec<u128> { ips.into_iter().filter(|&ip| six.is_none_or(|six| as_v4(ip).is_none() == six)).collect() };
    let all = match &node {
        None if flags & PASSIVE != 0 => own([0, V4]),
        None => own([LOCAL6, v4(LOCAL)]),
        Some(name) if name.is_empty() => own([LOCAL6, v4(LOCAL)]),
        Some(name) if flags & NUMERIC != 0 && numeric(name).is_none() => return Err(HOST_NOT_FOUND),
        Some(name) if six == Some(true) && flags & MAPPED != 0 => match resolve(name, true) {
            Ok(mut all) => {
                if flags & ALL != 0 {
                    all.extend(resolve(name, false).unwrap_or_default());
                }
                all
            }
            Err(_) => resolve(name, false)?,
        },
        Some(name) => resolve_any(name, six)?,
    };
    let mut first = null_mut();
    for (i, &ip) in all.iter().enumerate().rev() {
        let wide_address = six.unwrap_or(as_v4(ip).is_none());
        let place = InternetAddress::of(at(ip, port), wide_address);
        let family = if wide_address { INTERNET6 } else { INTERNET }.into();
        let name = match &node {
            Some(name) if i == 0 && flags & NAME != 0 => copy_name(name, wide),
            _ => null_mut(),
        };
        let info = Box::into_raw(Box::new(AddressInfo { flags: 0, family, kind, protocol, length: address_size(wide_address) as usize,
            name, address: null_mut(), next: first, place }));
        unsafe { (*info).address = &raw mut (*info).place };
        first = info;
    }
    Ok(first)
}
/// Eigener Block vom Heap, `free` gibt ihn zurück.
fn copy_name(name: &str, wide: bool) -> *mut u8 {
    let bytes: Vec<u8> = match wide {
        true => name.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect(),
        false => name.bytes().chain([0]).collect(),
    };
    unsafe {
        let target = RtlAllocateHeap(client::heap(), 0, bytes.len());
        if !target.is_null() {
            core::ptr::copy_nonoverlapping(bytes.as_ptr(), target, bytes.len());
        }
        target
    }
}
unsafe fn narrow(text: *const u8) -> Option<String> {
    (!text.is_null()).then(|| String::from_utf8_lossy(slice(text)).into_owned())
}
unsafe fn wide(text: *const u16) -> Option<String> {
    (!text.is_null()).then(|| String::from_utf16_lossy(slice(text)))
}
unsafe fn give(result: Result<*mut AddressInfo>, target: *mut *mut AddressInfo) -> u32 {
    if target.is_null() {
        return FAULT;
    }
    let (list, error) = match result {
        Ok(list) => (list, 0),
        Err(error) => (null_mut(), error),
    };
    target.write(list);
    set_last_error(error);
    error
}
#[bridge::export]
pub unsafe extern "system" fn getaddrinfo(node: *const u8, port: *const u8, hints: *const AddressInfo, target: *mut *mut AddressInfo) -> u32 {
    give(if target.is_null() { Err(FAULT) } else { list(narrow(node), narrow(port), hints.as_ref(), false) }, target)
}
#[bridge::export]
pub unsafe extern "system" fn GetAddrInfoW(node: *const u16, port: *const u16, hints: *const AddressInfo, target: *mut *mut AddressInfo) -> u32 {
    give(if target.is_null() { Err(FAULT) } else { list(wide(node), wide(port), hints.as_ref(), true) }, target)
}
#[bridge::export]
pub unsafe extern "system" fn freeaddrinfo(mut list: *mut AddressInfo) {
    while !list.is_null() {
        let info = Box::from_raw(list);
        if !info.name.is_null() {
            RtlFreeHeap(client::heap(), 0, info.name);
        }
        list = info.next;
    }
}
#[bridge::export]
pub unsafe extern "system" fn FreeAddrInfoW(list: *mut AddressInfo) {
    freeaddrinfo(list);
}

fn name_info(address: SocketAddress, six: bool, flags: u32) -> Result<(String, String)> {
    const NAME_REQUIRED: u32 = 4;
    const NUMERIC_PORT: u32 = 8;
    const DATAGRAM: u32 = 16;
    // Rückwärts fragen gibt es nicht, dann steht dort die Nummer. Nur wer ausdrücklich einen Namen will, geht leer aus.
    if flags & NAME_REQUIRED != 0 && address.as_v4() != Some(LOCAL) && address.ip != LOCAL6.to_be_bytes() {
        return Err(HOST_NOT_FOUND);
    }
    let host = if flags & NAME_REQUIRED != 0 { own_name() } else { text_of_address(&address, six) };
    let known = SERVICES.iter().find(|(_, port, tcp, udp)| u32::from(*port) == address.port && if flags & DATAGRAM != 0 { *udp } else { *tcp });
    Ok((host, match known {
        Some((name, ..)) if flags & NUMERIC_PORT == 0 => (*name).into(),
        _ => format!("{}", address.port),
    }))
}
unsafe fn put<T: Copy>(units: impl Iterator<Item = T>, end: T, target: *mut T, room: usize) -> Result<()> {
    if target.is_null() || room == 0 {
        return Ok(()); // nicht gefragt
    }
    let all: Vec<T> = units.chain([end]).collect();
    if all.len() > room {
        return Err(122);
    }
    core::ptr::copy_nonoverlapping(all.as_ptr(), target, all.len());
    Ok(())
}
/// Nur nach `read_address`
unsafe fn is_six(address: *const InternetAddress) -> bool {
    address.cast::<u16>().read_unaligned() == INTERNET6
}
fn error(result: Result<()>) -> u32 {
    let error = result.err().unwrap_or(0);
    set_last_error(error);
    error
}
#[bridge::export]
pub unsafe extern "system" fn getnameinfo(address: *const InternetAddress, length: i32, host: *mut u8, host_room: u32, port: *mut u8,
    port_room: u32, flags: u32) -> u32 {
    error(read_address(address, length).and_then(|read| name_info(read, is_six(address), flags)).and_then(|(name, service)| {
        put(name.bytes(), 0, host, host_room as usize)?;
        put(service.bytes(), 0, port, port_room as usize)
    }))
}
#[bridge::export]
pub unsafe extern "system" fn GetNameInfoW(address: *const InternetAddress, length: i32, host: *mut u16, host_room: u32, port: *mut u16,
    port_room: u32, flags: u32) -> u32 {
    error(read_address(address, length).and_then(|read| name_info(read, is_six(address), flags)).and_then(|(name, service)| {
        put(name.encode_utf16(), 0, host, host_room as usize)?;
        put(service.encode_utf16(), 0, port, port_room as usize)
    }))
}

#[bridge::export]
pub unsafe extern "system" fn inet_pton(family: i32, text: *const u8, target: *mut u32) -> i32 {
    parse(family, narrow(text), target)
}
#[bridge::export]
pub unsafe extern "system" fn InetPtonW(family: i32, text: *const u16, target: *mut u32) -> i32 {
    parse(family, wide(text), target)
}
unsafe fn parse(family: i32, text: Option<String>, target: *mut u32) -> i32 {
    if family != INTERNET.into() && family != INTERNET6.into() {
        return count(Err(FAMILY_NOT_SUPPORTED));
    }
    let Some(text) = text.filter(|_| !target.is_null()) else { return count(Err(FAULT)) };
    if family == INTERNET6.into() {
        let Ok(ip) = text.parse::<Ipv6Addr>() else { return 0 };
        target.cast::<[u8; 16]>().write(ip.octets());
        return 1;
    }
    match dotted(&text) {
        Some(ip) => {
            target.write_unaligned(ip.to_be());
            1
        }
        None => 0,
    }
}
#[bridge::export]
pub unsafe extern "system" fn inet_ntop(family: i32, address: *const u32, target: *mut u8, room: usize) -> *mut u8 {
    match show(family, address).and_then(|text| put(text.bytes(), 0, target, room)) {
        Ok(()) if !target.is_null() && room > 0 => target,
        result => {
            set_last_error(result.err().unwrap_or(FAULT));
            null_mut()
        }
    }
}
#[bridge::export]
pub unsafe extern "system" fn InetNtopW(family: i32, address: *const u32, target: *mut u16, room: usize) -> *mut u16 {
    match show(family, address).and_then(|text| put(text.encode_utf16(), 0, target, room)) {
        Ok(()) if !target.is_null() && room > 0 => target,
        result => {
            set_last_error(result.err().unwrap_or(FAULT));
            null_mut()
        }
    }
}
unsafe fn show(family: i32, address: *const u32) -> Result<String> {
    match family {
        2 | 23 if address.is_null() => Err(FAULT),
        2 => Ok(text_of(u32::from_be(address.read_unaligned()))),
        23 => Ok(format!("{}", Ipv6Addr::from(address.cast::<[u8; 16]>().read()))),
        _ => Err(FAMILY_NOT_SUPPORTED),
    }
}
/// Mit Port, wenn er nicht 0 ist. `room` ist erst der Platz, danach die Länge samt Nullzeichen.
unsafe fn whole<T: Copy>(address: *const InternetAddress, length: u32, units: impl Fn(&str) -> Vec<T>, target: *mut T, room: *mut u32) -> i32 {
    answer((|| {
        let read = read_address(address, length as i32)?;
        if target.is_null() || room.is_null() {
            return Err(FAULT);
        }
        let six = is_six(address);
        let text = text_of_address(&read, six);
        let all = units(&match read.port {
            0 => format!("{text}\0"),
            port if six => format!("[{text}]:{port}\0"),
            port => format!("{text}:{port}\0"),
        });
        let fits = all.len() <= room.read() as usize;
        room.write(all.len() as u32);
        if !fits {
            return Err(FAULT);
        }
        core::ptr::copy_nonoverlapping(all.as_ptr(), target, all.len());
        Ok(())
    })())
}
#[bridge::export]
pub unsafe extern "system" fn WSAAddressToStringA(address: *const InternetAddress, length: u32, _protocol: u64, target: *mut u8, room: *mut u32) -> i32 {
    whole(address, length, |text| text.bytes().collect(), target, room)
}
#[bridge::export]
pub unsafe extern "system" fn WSAAddressToStringW(address: *const InternetAddress, length: u32, _protocol: u64, target: *mut u16, room: *mut u32) -> i32 {
    whole(address, length, |text| text.encode_utf16().collect(), target, room)
}

/// Umkehrung davon
unsafe fn read_text(family: i32, text: Option<String>, target: *mut InternetAddress, length: *mut i32) -> i32 {
    answer((|| {
        let text = text.filter(|_| !target.is_null() && !length.is_null()).ok_or(FAULT)?;
        let six = match family {
            2 => false,
            23 => true,
            _ => return Err(FAMILY_NOT_SUPPORTED),
        };
        // Bei IPv6 stehen Klammern um die Adresse, wenn ein Port folgt.
        let (ip, port) = match text.strip_prefix('[').filter(|_| six) {
            Some(rest) => match rest.split_once(']').ok_or(INVALID)? {
                (ip, "") => (ip, "0"),
                (ip, port) => (ip, port.strip_prefix(':').ok_or(INVALID)?),
            },
            None if six => (&*text, "0"),
            None => text.split_once(':').unwrap_or((&text, "0")),
        };
        let digits = port.bytes().all(|byte| byte.is_ascii_digit());
        let ip = if six { sixth(ip) } else { address(ip.as_bytes()).map(|ip| SocketAddress::v4(ip, 0)) };
        let (Some(ip), Ok(port), true) = (ip, port.parse::<u16>(), digits) else { return Err(INVALID) };
        let fits = length.read() >= address_size(six);
        length.write(address_size(six));
        if !fits {
            return Err(FAULT);
        }
        InternetAddress::of(SocketAddress { port: port.into(), ..ip }, six).write(target, six);
        Ok(())
    })())
}
#[bridge::export]
pub unsafe extern "system" fn WSAStringToAddressA(text: *const u8, family: i32, _protocol: u64, target: *mut InternetAddress, length: *mut i32) -> i32 {
    read_text(family, narrow(text), target, length)
}
#[bridge::export]
pub unsafe extern "system" fn WSAStringToAddressW(text: *const u16, family: i32, _protocol: u64, target: *mut InternetAddress, length: *mut i32) -> i32 {
    read_text(family, wide(text), target, length)
}

/// HOSTENT samt allem, worauf es zeigt. Gilt wie bei Windows bis zum nächsten Aufruf desselben Threads.
#[repr(C)]
pub struct Host {
    name: *const u8,
    others: *const nt::Word,
    family: i16,
    length: i16,
    list: *const *const u32,
    keep: (Vec<u8>, Vec<u32>, Vec<*const u32>, nt::Word),
}
/// SERVENT und PROTOENT: Name, andere Namen, Nummer. Bei Diensten mit 64 Bit steht das Protokoll vor der Nummer.
#[repr(C)]
pub struct Service {
    name: *const u8,
    others: *const nt::Word,
    #[cfg(target_pointer_width = "32")]
    port: i16,
    protocol: *const u8,
    #[cfg(target_pointer_width = "64")]
    port: i16,
}
#[repr(C)]
pub struct Protocol {
    name: *const u8,
    others: *const nt::Word,
    number: i16,
}
#[derive(Default)]
struct Kept {
    host: Option<Box<Host>>,
    service: Option<Box<(Service, String)>>,
    address: Option<Box<[u8; 16]>>,
}
unsafe impl Send for Kept {}
static KEPT: Mutex<BTreeMap<u32, Kept>> = Mutex::new(BTreeMap::new());
static NOTHING: nt::Word = 0;

fn host(name: String, all: Vec<u32>) -> *mut Host {
    let mut host = Box::new(Host { name: null_mut(), others: null_mut(), family: INTERNET as i16, length: 4, list: null_mut(),
        keep: (name.bytes().chain([0]).collect(), all.iter().map(|ip| ip.to_be()).collect(), Vec::new(), 0) });
    host.keep.2 = host.keep.1.iter().map(|ip| ip as *const u32).chain([core::ptr::null()]).collect();
    (host.name, host.others, host.list) = (host.keep.0.as_ptr(), &raw const NOTHING, host.keep.2.as_ptr());
    let mut kept = KEPT.lock();
    let place = kept.entry(unsafe { GetCurrentThreadId() }).or_default();
    &raw mut **place.host.insert(host)
}
/// Gilt wie `HOSTENT` bis zum nächsten Aufruf desselben Threads.
#[bridge::export]
pub extern "system" fn inet_ntoa(address: u32) -> *const u8 {
    let mut text = Box::new([0; 16]);
    let all = text_of(u32::from_be(address));
    text[..all.len()].copy_from_slice(all.as_bytes());
    let mut kept = KEPT.lock();
    kept.entry(unsafe { GetCurrentThreadId() }).or_default().address.insert(text).as_ptr()
}
fn none<T>(error: u32) -> *mut T {
    set_last_error(error);
    null_mut()
}
#[bridge::export]
pub unsafe extern "system" fn gethostbyname(name: *const u8) -> *mut Host {
    let name = narrow(name).filter(|name| !name.is_empty()).unwrap_or_else(|| own_name());
    match resolve(&name, false) {
        Ok(all) => host(name, all.into_iter().filter_map(as_v4).collect()),
        Err(error) => none(error),
    }
}
#[bridge::export]
pub unsafe extern "system" fn gethostbyaddr(address: *const u32, length: i32, family: i32) -> *mut Host {
    if address.is_null() || length != 4 || family != INTERNET.into() {
        return none(FAULT);
    }
    match u32::from_be(address.read_unaligned()) {
        LOCAL => host(own_name(), Vec::from([LOCAL])),
        _ => none(HOST_NOT_FOUND),
    }
}
fn found(service: Option<&(&str, u16, bool, bool)>, protocol: Option<&str>) -> *mut Service {
    let Some(&(name, port, tcp, _)) = service else { return none(NO_DATA) };
    let text = format!("{name}\0");
    let protocol = if protocol.map_or(tcp, |protocol| protocol.eq_ignore_ascii_case("tcp")) { c"tcp" } else { c"udp" };
    let new = Service { name: text.as_ptr(), others: &raw const NOTHING, protocol: protocol.as_ptr().cast(), port: port.to_be() as i16 };
    let mut kept = KEPT.lock();
    let place = kept.entry(unsafe { GetCurrentThreadId() }).or_default();
    &raw mut place.service.insert(Box::new((new, text))).0
}
fn matches(service: &(&str, u16, bool, bool), protocol: &Option<String>) -> bool {
    protocol.as_ref().is_none_or(|protocol| protocol.eq_ignore_ascii_case("tcp") && service.2 || protocol.eq_ignore_ascii_case("udp") && service.3)
}
#[bridge::export]
pub unsafe extern "system" fn getservbyname(name: *const u8, protocol: *const u8) -> *mut Service {
    let (Some(name), protocol) = (narrow(name), narrow(protocol)) else { return none(FAULT) };
    found(SERVICES.iter().find(|service| service.0.eq_ignore_ascii_case(&name) && matches(service, &protocol)), protocol.as_deref())
}
#[bridge::export]
pub unsafe extern "system" fn getservbyport(port: i32, protocol: *const u8) -> *mut Service {
    let (port, protocol) = (u16::from_be(port as u16), narrow(protocol));
    found(SERVICES.iter().find(|service| service.1 == port && matches(service, &protocol)), protocol.as_deref())
}
struct Fixed(Protocol);
unsafe impl Sync for Fixed {}
static PROTOCOLS: [Fixed; 3] = {
    const fn protocol(name: &'static CStr, number: i16) -> Fixed {
        Fixed(Protocol { name: name.as_ptr().cast(), others: &raw const NOTHING, number })
    }
    [protocol(c"icmp", 1), protocol(c"tcp", 6), protocol(c"udp", 17)]
};
#[bridge::export]
pub unsafe extern "system" fn getprotobyname(name: *const u8) -> *const Protocol {
    let Some(name) = narrow(name) else { return none::<Protocol>(FAULT) };
    let found = PROTOCOLS.iter().find(|entry| CStr::from_ptr(entry.0.name.cast()).to_bytes().eq_ignore_ascii_case(name.as_bytes()));
    found.map_or_else(|| none::<Protocol>(NO_DATA).cast_const(), |entry| &entry.0)
}
#[bridge::export]
pub extern "system" fn getprotobynumber(number: i32) -> *const Protocol {
    let found = PROTOCOLS.iter().find(|entry| i32::from(entry.0.number) == number);
    found.map_or_else(|| none::<Protocol>(NO_DATA).cast_const(), |entry| &entry.0)
}
#[bridge::export]
pub unsafe extern "system" fn GetHostNameW(target: *mut u16, room: i32) -> i32 {
    let own = own_name();
    answer(match target.is_null() || room <= own.len() as i32 {
        true => Err(FAULT),
        false => put(own.encode_utf16(), 0, target, room as usize),
    })
}

// ---- Namensdienste ----
// Namen löst bei uns nur `getaddrinfo` auf. Andere Verzeichnisse, etwa Bluetooth oder die Liste der Netze, gibt es nicht.
macro_rules! no_services {
    ($error:expr => $($name:ident($words:literal))*) => { $(
        #[bridge::export]
        pub extern "system" fn $name(_: nt::Values<$words>) -> i32 {
            WSASetLastError($error);
            -1
        }
    )* };
}
no_services!(10045 => WSAEnumNameSpaceProvidersW(2) WSASetServiceW(3)); // WSAEOPNOTSUPP
no_services!(10108 => WSALookupServiceBeginW(3)); // WSASERVICE_NOT_FOUND
no_services!(6 => WSALookupServiceNextW(4) WSALookupServiceEnd(1)); // WSA_INVALID_HANDLE
