// SPDX-License-Identifier: GPL-2.0-or-later
//! Beschreibung von TCP und UDP als WSAPROTOCOL_INFO. An der Kennung darin erkennen libuv und andere, dass sie `AFD`
//! direkt fragen dürfen.
use crate::{socket::{address_size, info, is_six}, *};

/// WSAPROTOCOL_INFOW, die Fassung mit Bytes ist hinten kürzer
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Protocol {
    /// Zuverlässig, der Reihe nach, sauberes Ende, für Dateifunktionen geeignet und so weiter
    services: [u32; 4],
    provider_flags: u32,
    provider: [u8; 16],
    entry: u32,
    chain: [u32; 8],
    version: i32,
    family: i32,
    address_sizes: [i32; 2],
    kind: i32,
    protocol: i32,
    /// Größter Abstand der Nummer, Reihenfolge der Bytes, Verschlüsselung
    others: [i32; 3],
    /// Größtes Paket, 0 = ein Strom ohne Grenzen
    message: u32,
    reserved: u32,
    name: [u16; 256],
}
const WIDE: usize = size_of::<Protocol>();
const NARROW: usize = WIDE - 256;
/// MSAFD für IPv4 und für IPv6
const PROVIDER: [u8; 16] = [0xa0, 0x1a, 0x0f, 0xe7, 0x8b, 0xab, 0xcf, 0x11, 0x8c, 0xa3, 0x00, 0x80, 0x5f, 0x48, 0xa1, 0x92];
const PROVIDER_6: [u8; 16] = [0xc0, 0xb0, 0xea, 0xf9, 0xd4, 0x26, 0xd0, 0x11, 0xbb, 0xbf, 0x00, 0xaa, 0x00, 0x6c, 0x34, 0xe4];

fn describe(stream: bool, six: bool) -> Protocol {
    let (services, kind, protocol, message) = if stream { (0x2_0026, 1, 6, 0) } else { (0x2_0009, 2, 17, if six { 1452 } else { 1472 }) };
    let text = match (stream, six) {
        (true, false) => "MSAFD Tcpip [TCP/IP]",
        (false, false) => "MSAFD Tcpip [UDP/IP]",
        (true, true) => "MSAFD Tcpip [TCP/IPv6]",
        (false, true) => "MSAFD Tcpip [UDP/IPv6]",
    };
    let mut name = [0; 256];
    name.iter_mut().zip(text.bytes()).for_each(|(to, from)| *to = from.into());
    Protocol { services: [services, 0, 0, 0], provider_flags: 8, provider: if six { PROVIDER_6 } else { PROVIDER }, entry: 1000 + kind as u32 + 3 * u32::from(six), chain: [1, 0, 0, 0, 0, 0, 0, 0],
        version: 2, family: if six { 23 } else { 2 }, address_sizes: [address_size(six); 2], kind, protocol, others: [0; 3], message, reserved: 0, name }
}
unsafe fn write(protocol: &Protocol, target: *mut u8, wide: bool) {
    core::ptr::copy_nonoverlapping((&raw const *protocol).cast::<u8>(), target, if wide { WIDE } else { NARROW - 256 });
    if !wide {
        for (i, &c) in protocol.name.iter().enumerate() {
            target.add(NARROW - 256 + i).write(c as u8);
        }
    }
}
/// Für SO_PROTOCOL_INFO
pub unsafe fn of_socket(s: u64, target: *mut u8, length: *mut i32, wide: bool) -> Result<()> {
    let info = info(s)?;
    let size = if wide { WIDE } else { NARROW };
    if (length.read().max(0) as usize) < size {
        length.write(size as i32);
        return Err(FAULT);
    }
    write(&describe(info.stream != 0, is_six(&info)), target, wide);
    length.write(size as i32);
    Ok(())
}
/// Art und Protokoll für `WSASocket`, wenn das Programm eine Beschreibung mitgibt. -1 heißt: wie dort
pub unsafe fn resolve(protocol: *const Protocol, asked: [i32; 3]) -> Result<[i32; 3]> {
    let given = protocol.read_unaligned();
    // Aus `WSADuplicateSocket` kann sie nicht sein, das gibt es nicht.
    if ![PROVIDER, PROVIDER_6].contains(&given.provider) || given.reserved != 0 {
        return Err(INVALID);
    }
    let own = [given.family, given.kind, given.protocol];
    Ok([0, 1, 2].map(|i| if asked[i] == -1 { own[i] } else { asked[i] }))
}
unsafe fn list(wanted: *const i32, target: *mut u8, length: *mut u32, wide: bool) -> Result<i32> {
    if length.is_null() {
        return Err(FAULT);
    }
    let is_wanted = |protocol| wanted.is_null() || (0..).map(|i| wanted.add(i).read()).take_while(|&number| number != 0).any(|number| number == protocol);
    let found = [(true, 6, false), (false, 17, false), (true, 6, true), (false, 17, true)].into_iter().filter(|&(_, protocol, _)| is_wanted(protocol));
    let size = if wide { WIDE } else { NARROW };
    let needed = found.clone().count() * size;
    if target.is_null() || (length.read() as usize) < needed {
        length.write(needed as u32);
        return Err(10055);
    }
    for (i, (stream, _, six)) in found.enumerate() {
        write(&describe(stream, six), target.add(i * size), wide);
    }
    Ok((needed / size) as i32)
}
#[bridge::export]
pub unsafe extern "system" fn WSAEnumProtocolsW(wanted: *const i32, target: *mut u8, length: *mut u32) -> i32 {
    count(list(wanted, target, length, true))
}
#[bridge::export]
pub unsafe extern "system" fn WSAEnumProtocolsA(wanted: *const i32, target: *mut u8, length: *mut u32) -> i32 {
    count(list(wanted, target, length, false))
}
/// Die Aufrufe zum Einrichten melden ihren Fehler in `error` statt bei `WSAGetLastError`.
unsafe fn told(result: Result<i32>, error: *mut i32) -> i32 {
    result.unwrap_or_else(|code| {
        if !error.is_null() {
            error.write(code as i32);
        }
        -1
    })
}
#[bridge::export]
pub unsafe extern "system" fn WSCEnumProtocols(wanted: *const i32, target: *mut u8, length: *mut u32, error: *mut i32) -> i32 {
    told(list(wanted, target, length, true), error)
}
unsafe fn knows(provider: *const [u8; 16]) -> Result<()> {
    if provider.is_null() {
        return Err(FAULT);
    }
    if [PROVIDER, PROVIDER_6].contains(&provider.read_unaligned()) { Ok(()) } else { Err(INVALID) }
}
/// Wo die Bibliothek dazu liegt. `length` zählt Zeichen.
#[bridge::export]
pub unsafe extern "system" fn WSCGetProviderPath(provider: *const [u8; 16], path: *mut u16, length: *mut i32, error: *mut i32) -> i32 {
    let find = || {
        knows(provider)?;
        if path.is_null() || length.is_null() {
            return Err(FAULT);
        }
        let text = "%SystemRoot%\\system32\\mswsock.dll\0";
        let needed = text.len() as i32;
        if length.read() < needed {
            length.write(needed);
            return Err(FAULT);
        }
        length.write(needed - 1);
        text.encode_utf16().enumerate().for_each(|(i, c)| path.add(i).write(c));
        Ok(0)
    };
    told(find(), error)
}
/// Art der Erweiterung. Nach ihr gefragt werden nur zwischengeschaltete Anbieter, und die gibt es hier nicht.
#[bridge::export]
pub unsafe extern "system" fn WSCGetProviderInfo(provider: *const [u8; 16], kind: i32, _info: *mut u8, _length: *mut usize, _flags: u32, error: *mut i32) -> i32 {
    // So antwortet Windows für seinen eigenen Anbieter.
    told(Err(match kind {
        0 if knows(provider).is_ok() => 10105,
        1 if knows(provider).is_ok() => 120,
        _ => 11003,
    }), error)
}
