// SPDX-License-Identifier: GPL-2.0-or-later
//! IP-Adressen lesen und schreiben. Verhalten auf echtem Windows gemessen (`pruefung/src/words.txt`), auch wo es überrascht.
use crate::*;
use alloc::{format, string::{String, ToString}, vec::Vec};
use core::{fmt::Write, net::{Ipv4Addr, Ipv6Addr}, ptr::null_mut};

const BAD: Status = Status::INVALID_PARAMETER;

/// Zahl wie in C: mit 0x davor hexadezimal, mit 0 oktal. Sonst die Stelle, an der es nicht weitergeht.
fn number(at: &dyn Fn(usize) -> u8, i: &mut usize, strict: bool) -> Option<u32> {
    let (mut base, mut value, mut any) = (10, 0u32, false);
    if at(*i) == b'0' {
        (base, any) = (8, true);
        *i += 1;
        if at(*i) | 0x20 == b'x' {
            (base, any) = (16, false);
            *i += 1;
        }
        if strict && (base == 16 || at(*i).is_ascii_digit()) {
            return None;
        }
    }
    loop {
        let c = char::from(at(*i));
        let Some(digit) = c.to_digit(base) else {
            return (any && !c.is_ascii_digit()).then_some(value);
        };
        value = value.checked_mul(base)?.checked_add(digit)?;
        any = true;
        *i += 1;
    }
}
/// Ohne `strict` dürfen Teile fehlen, der letzte füllt dann den Rest. Geschrieben wird auch das Ende bei Fehlern.
fn read_v4(at: &dyn Fn(usize) -> u8, i: &mut usize, strict: bool) -> Option<Ipv4Addr> {
    let (mut whole, mut count) = (0u32, 0);
    let last = loop {
        if at(*i) == b'.' {
            *i += 1;
            return None;
        }
        let part = number(at, i, strict)?;
        if at(*i) != b'.' {
            break part;
        }
        if count == 3 || part > 255 {
            return None;
        }
        whole |= part << (24 - 8 * count);
        count += 1;
        *i += 1;
    };
    (!(strict && count != 3) && last <= u32::MAX >> (8 * count)).then(|| Ipv4Addr::from(whole | last))
}
/// Am Ende einer IPv6-Adresse: immer vier Teile, immer dezimal
fn read_tail(at: &dyn Fn(usize) -> u8, i: &mut usize) -> Option<[u16; 2]> {
    let mut parts = [0u8; 4];
    for (count, part) in parts.iter_mut().enumerate() {
        if count > 0 {
            if at(*i) != b'.' {
                return None;
            }
            *i += 1;
        }
        let start = *i;
        while let Some(digit) = char::from(at(*i)).to_digit(10) {
            *part = part.checked_mul(10)?.checked_add(digit as u8)?;
            *i += 1;
        }
        if *i == start {
            return None;
        }
    }
    let [a, b, c, d] = parts;
    Some([u16::from_be_bytes([a, b]), u16::from_be_bytes([c, d])])
}
/// Fehlt das Ende, sagt Windows bei diesem Fehler nicht, wo er war.
fn read_v6(at: &dyn Fn(usize) -> u8) -> (Option<Ipv6Addr>, Option<usize>) {
    let (mut words, mut gap, mut i) = (Vec::new(), None, 0);
    if at(0) == b':' {
        if at(1) != b':' {
            return (None, Some(0));
        }
        (gap, i) = (Some(0), 2);
    }
    let bad = |i| (None, Some(i));
    loop {
        let (start, most) = (i, if gap.is_some() { 7 } else { 8 });
        let mut value = 0u32;
        while let Some(digit) = char::from(at(i)).to_digit(16) {
            value = value << 4 | digit;
            i += 1;
        }
        if i == start {
            // Nach zwei Doppelpunkten darf nichts mehr kommen.
            if gap == Some(words.len()) { break } else { return bad(i) }
        }
        if at(i) == b'.' && words.len() + 2 <= most {
            i = start;
            let Some(tail) = read_tail(at, &mut i) else { return bad(i) };
            words.extend(tail);
            break;
        }
        if i - start > 4 {
            return (None, (at(i) != b':').then_some(i));
        }
        words.push(value as u16);
        if at(i) != b':' {
            break;
        }
        if at(i + 1) == b':' {
            if gap.is_some() {
                break;
            }
            gap = Some(words.len());
            i += 2;
        } else if words.len() == most {
            break;
        } else {
            i += 1;
        }
    }
    let missing = 8 - words.len();
    match gap {
        Some(gap) => words.splice(gap..gap, core::iter::repeat_n(0, missing)).for_each(drop),
        None if missing > 0 => return bad(i),
        None => {}
    }
    (<[u16; 8]>::try_from(words).ok().map(Ipv6Addr::from), Some(i))
}
/// Dahinter vielleicht ein Port, danach muss Schluss sein.
fn read_port(at: &dyn Fn(usize) -> u8, i: &mut usize) -> Option<u16> {
    let port = u16::try_from(number(at, i, false)?).ok()?;
    (at(*i) == 0).then_some(port)
}
fn read_whole_v6(at: &dyn Fn(usize) -> u8) -> Option<(Ipv6Addr, u32, u16)> {
    let open = usize::from(at(0) == b'[');
    let (address, end) = read_v6(&|i| at(open + i));
    let (address, mut i, mut scope) = (address?, open + end?, 0u32);
    if at(i) == b'%' {
        i += 1;
        let start = i;
        while let Some(digit) = char::from(at(i)).to_digit(10) {
            scope = scope.checked_mul(10)?.checked_add(digit)?;
            i += 1;
        }
        if i == start {
            return None;
        }
    }
    if open == 0 {
        return (at(i) == 0).then_some((address, scope, 0));
    }
    if at(i) != b']' {
        return None;
    }
    match at(i + 1) {
        0 => Some((address, scope, 0)),
        b':' if at(i + 2) == 0 => Some((address, scope, 0)),
        b':' => read_port(at, &mut (i + 2)).map(|port| (address, scope, port)),
        _ => None,
    }
}
/// Der längste Lauf von Nullen wird zu `::`. Steckt eine IPv4-Adresse darin, steht sie auch so da.
fn show_v6(address: Ipv6Addr) -> String {
    let words = address.segments();
    let holds = match words[..6] {
        [0, 0, 0, 0, 0 | 0xffff, 0] | [0, 0, 0, 0, 0, 0xffff] => words[6] != 0,
        [.., 0 | 0x200, 0x5efe] => true,
        _ => false,
    };
    if !holds {
        return address.to_string();
    }
    let [.., a, b, c, d] = address.octets();
    let mut start = words;
    // Eins hinten hält die Nullen davor zusammen und fällt danach weg.
    (start[6], start[7]) = (1, 1);
    let mut text = Ipv6Addr::from(start).to_string();
    if words[..6] == [0, 0, 0, 0, 0, 0xffff] {
        text = String::from("::ffff:1:1");
    }
    text.truncate(text.len() - 3);
    let _ = write!(text, "{a}.{b}.{c}.{d}");
    text
}

/// Text in Bytes oder 16-Bit-Einheiten
trait Unit: Copy {
    fn byte(self) -> u8;
    fn from(byte: u8) -> Self;
}
impl Unit for u8 {
    fn byte(self) -> u8 { self }
    fn from(byte: u8) -> Self { byte }
}
impl Unit for u16 {
    // Nichts jenseits von ASCII gehört in eine Adresse.
    fn byte(self) -> u8 { u8::try_from(self).unwrap_or(0xff) }
    fn from(byte: u8) -> Self { byte.into() }
}
/// Liefert die Stelle der 0 dahinter.
unsafe fn put<T: Unit>(text: &str, target: *mut T) -> *mut T {
    for (i, byte) in text.bytes().chain([0]).enumerate() {
        target.add(i).write(T::from(byte));
    }
    target.add(text.len())
}
unsafe fn put_within<T: Unit>(text: &str, target: *mut T, size: *mut u32) -> Status {
    if size.is_null() {
        return BAD;
    }
    let room = size.replace(text.len() as u32 + 1);
    if target.is_null() || room as usize <= text.len() {
        return BAD;
    }
    put(text, target);
    Status::SUCCESS
}
unsafe fn from_v4<T: Unit>(text: *const T, strict: u8, end: *mut *const T, address: *mut [u8; 4]) -> Status {
    let mut i = 0;
    let found = read_v4(&|i| text.add(i).read().byte(), &mut i, strict != 0);
    end.write(text.add(i));
    found.map_or(BAD, |found| {
        address.write(found.octets());
        Status::SUCCESS
    })
}
unsafe fn from_whole_v4<T: Unit>(text: *const T, strict: u8, address: *mut [u8; 4], port: *mut u16) -> Status {
    if text.is_null() || address.is_null() || port.is_null() {
        return BAD;
    }
    let (at, mut i) = (|i| text.add(i).read().byte(), 0);
    let found = read_v4(&at, &mut i, strict != 0).and_then(|address| match at(i) {
        0 => Some((address, 0)),
        b':' => read_port(&at, &mut (i + 1)).filter(|&port| port != 0).map(|port| (address, port)),
        _ => None,
    });
    found.map_or(BAD, |(found, number)| {
        address.write(found.octets());
        port.write_unaligned(number.to_be());
        Status::SUCCESS
    })
}
unsafe fn from_v6<T: Unit>(text: *const T, end: *mut *const T, address: *mut [u8; 16]) -> Status {
    let (found, stop) = read_v6(&|i| text.add(i).read().byte());
    if let Some(stop) = stop {
        end.write(text.add(stop));
    }
    found.map_or(BAD, |found| {
        address.write(found.octets());
        Status::SUCCESS
    })
}
unsafe fn from_whole_v6<T: Unit>(text: *const T, address: *mut [u8; 16], scope: *mut u32, port: *mut u16) -> Status {
    if text.is_null() || address.is_null() || scope.is_null() || port.is_null() {
        return BAD;
    }
    read_whole_v6(&|i| text.add(i).read().byte()).map_or(BAD, |(found, zone, number)| {
        address.write(found.octets());
        scope.write_unaligned(zone);
        port.write_unaligned(number.to_be());
        Status::SUCCESS
    })
}
fn whole_v4(address: [u8; 4], port: u16) -> String {
    let address = Ipv4Addr::from(address);
    match u16::from_be(port) {
        0 => address.to_string(),
        port => format!("{address}:{port}"),
    }
}
fn whole_v6(address: [u8; 16], scope: u32, port: u16) -> String {
    let mut text = show_v6(address.into());
    if scope != 0 {
        let _ = write!(text, "%{scope}");
    }
    match u16::from_be(port) {
        0 => text,
        port => format!("[{text}]:{port}"),
    }
}

macro_rules! texts {
    ($($unit:ty: $show4:ident $show4x:ident $read4:ident $read4x:ident $show6:ident $show6x:ident $read6:ident $read6x:ident;)*) => { $(
        #[bridge::export]
        pub unsafe extern "system" fn $show4(address: *const [u8; 4], text: *mut $unit) -> *mut $unit {
            if text.is_null() { null_mut() } else { put(&whole_v4(address.read(), 0), text) }
        }
        #[bridge::export]
        pub unsafe extern "system" fn $show4x(address: *const [u8; 4], port: u16, text: *mut $unit, size: *mut u32) -> Status {
            if address.is_null() { BAD } else { put_within(&whole_v4(address.read(), port), text, size) }
        }
        #[bridge::export]
        pub unsafe extern "system" fn $read4(text: *const $unit, strict: u8, end: *mut *const $unit, address: *mut [u8; 4]) -> Status {
            from_v4(text, strict, end, address)
        }
        #[bridge::export]
        pub unsafe extern "system" fn $read4x(text: *const $unit, strict: u8, address: *mut [u8; 4], port: *mut u16) -> Status {
            from_whole_v4(text, strict, address, port)
        }
        #[bridge::export]
        pub unsafe extern "system" fn $show6(address: *const [u8; 16], text: *mut $unit) -> *mut $unit {
            if text.is_null() { null_mut() } else { put(&show_v6(address.read().into()), text) }
        }
        #[bridge::export]
        pub unsafe extern "system" fn $show6x(address: *const [u8; 16], scope: u32, port: u16, text: *mut $unit, size: *mut u32) -> Status {
            if address.is_null() { BAD } else { put_within(&whole_v6(address.read(), scope, port), text, size) }
        }
        #[bridge::export]
        pub unsafe extern "system" fn $read6(text: *const $unit, end: *mut *const $unit, address: *mut [u8; 16]) -> Status {
            from_v6(text, end, address)
        }
        #[bridge::export]
        pub unsafe extern "system" fn $read6x(text: *const $unit, address: *mut [u8; 16], scope: *mut u32, port: *mut u16) -> Status {
            from_whole_v6(text, address, scope, port)
        }
    )* };
}
texts! {
    u8: RtlIpv4AddressToStringA RtlIpv4AddressToStringExA RtlIpv4StringToAddressA RtlIpv4StringToAddressExA
        RtlIpv6AddressToStringA RtlIpv6AddressToStringExA RtlIpv6StringToAddressA RtlIpv6StringToAddressExA;
    u16: RtlIpv4AddressToStringW RtlIpv4AddressToStringExW RtlIpv4StringToAddressW RtlIpv4StringToAddressExW
        RtlIpv6AddressToStringW RtlIpv6AddressToStringExW RtlIpv6StringToAddressW RtlIpv6StringToAddressExW;
}
