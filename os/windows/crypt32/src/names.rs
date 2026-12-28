// SPDX-License-Identifier: GPL-2.0-or-later
//! Namen in Zertifikaten als Text
use crate::{cert::{bytes_of, Context}, layout::oid_text};
use alloc::{format, string::String, vec::Vec};
use base::text::{slice, utf8};
use nt::Word;
use zert::der::*;

const SET: u8 = 0x31;
const COMMON: &[u8] = &[0x55, 4, 3];
const UNIT: &[u8] = &[0x55, 4, 11];
const ORGANIZATION: &[u8] = &[0x55, 4, 10];
const MAIL: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 13, 1, 9, 1];
/// Kurze Namen, wie Windows sie schreibt
const SHORT: [(&[u8], &str); 18] = [(COMMON, "CN"), (&[0x55, 4, 4], "SN"), (&[0x55, 4, 5], "SERIALNUMBER"), (&[0x55, 4, 6], "C"), (&[0x55, 4, 7], "L"),
    (&[0x55, 4, 8], "S"), (&[0x55, 4, 9], "STREET"), (ORGANIZATION, "O"), (UNIT, "OU"), (&[0x55, 4, 12], "T"), (&[0x55, 4, 13], "Description"),
    (&[0x55, 4, 17], "PostalCode"), (&[0x55, 4, 18], "POBox"), (&[0x55, 4, 20], "Phone"), (&[0x55, 4, 42], "G"), (&[0x55, 4, 43], "I"), (MAIL, "E"),
    (&[9, 0x92, 0x26, 0x89, 0x93, 0xf2, 0x2c, 0x64, 1, 25], "DC")];

struct Part<'a> {
    oid: &'a [u8],
    tag: u8,
    value: &'a [u8],
    raw: &'a [u8],
}
/// Die Teile eines Namens. Manche stehen zusammen in einer Menge.
fn groups(name: &[u8]) -> Vec<Vec<Part<'_>>> {
    let mut list = Der(name).inside(SEQUENCE).unwrap_or(Der(&[]));
    core::iter::from_fn(|| list.inside(SET)).map(|mut set| core::iter::from_fn(|| {
        let mut one = set.inside(SEQUENCE)?;
        let oid = one.take(OID)?;
        let (tag, value, raw) = one.any()?;
        Some(Part { oid, tag, value, raw })
    }).collect()).collect()
}
fn decode(tag: u8, value: &[u8]) -> Option<String> {
    let units = |wide: usize| value.chunks_exact(wide).map(|unit| unit.iter().fold(0, |sum, &byte| sum << 8 | u32::from(byte))).map(|c| char::from_u32(c).unwrap_or('\u{fffd}'));
    Some(match tag {
        12 => String::from_utf8_lossy(value).into(),
        18..=22 | 26 | 27 => value.iter().map(|&c| char::from(c)).collect(),
        28 => units(4).collect(),
        30 => String::from_utf16_lossy(&value.chunks_exact(2).map(|unit| u16::from_be_bytes([unit[0], unit[1]])).collect::<Vec<_>>()),
        _ => return None,
    })
}
/// `kind`: 1 nur die Werte, 2 mit Kennungen, 3 mit kurzen Namen, dazu Merkmale (CERT_NAME_STR_*).
pub fn text(name: &[u8], kind: u32) -> String {
    const SEMICOLON: u32 = 0x4000_0000;
    const LINES: u32 = 0x0800_0000;
    const NO_PLUS: u32 = 0x2000_0000;
    const NO_QUOTES: u32 = 0x1000_0000;
    const REVERSED: u32 = 0x0200_0000;
    let between = if kind & LINES != 0 { "\r\n" } else if kind & SEMICOLON != 0 { "; " } else { ", " };
    let mut list = groups(name);
    if kind & REVERSED != 0 {
        list.reverse();
    }
    let show = |part: &Part| {
        let head = match kind & 0xffff {
            2 => format!("{}=", oid_text(part.oid)),
            3 => match SHORT.iter().find(|short| short.0 == part.oid) {
                Some(short) => format!("{}=", short.1),
                None => format!("OID.{}=", oid_text(part.oid)),
            },
            _ => String::new(),
        };
        let Some(value) = decode(part.tag, part.value) else {
            return part.raw.iter().fold(head + "#", |text, byte| text + &format!("{byte:02X}"));
        };
        let special = value.is_empty() || value.starts_with(' ') || value.ends_with(' ') || value.contains([',', '+', '=', '"', '\n', '<', '>', '#', ';', '\r']);
        if special && kind & NO_QUOTES == 0 { format!("{head}\"{}\"", value.replace('"', "\"\"")) } else { head + &value }
    };
    let list: Vec<String> = list.iter().map(|group| group.iter().map(show).collect::<Vec<_>>().join(if kind & NO_PLUS != 0 { " " } else { " + " })).collect();
    list.join(between)
}

/// Wie der Inhaber heißt
pub fn common(name: &[u8]) -> Option<String> {
    groups(name).into_iter().flatten().filter(|part| part.oid == COMMON).last().and_then(|part| decode(part.tag, part.value))
}
/// Namen anderer Art aus der Erweiterung dafür, `kind` ist ihre Kennung
fn other(context: &Context, issuer: bool, kind: u8) -> Option<String> {
    let list = context.parts().extension(&[0x55, 0x1d, if issuer { 18 } else { 17 }])?;
    let mut list = Der(list).inside(SEQUENCE)?;
    core::iter::from_fn(|| list.any()).find(|one| one.0 == kind).map(|one| one.1.iter().map(|&c| char::from(c)).collect())
}
/// Eine Anmeldung an einer Domäne: Kennung 1.3.6.1.4.1.311.20.2.3 und dahinter der Text
fn login(context: &Context, issuer: bool) -> Option<String> {
    let list = context.parts().extension(&[0x55, 0x1d, if issuer { 18 } else { 17 }])?;
    let mut list = Der(list).inside(SEQUENCE)?;
    core::iter::from_fn(|| list.any()).filter(|one| one.0 == 0xa0).find_map(|one| {
        let mut one = Der(one.1);
        let fits = one.take(OID)? == [0x2b, 6, 1, 4, 1, 0x82, 0x37, 20, 2, 3];
        let (tag, value, _) = one.inside(0xa0)?.any()?;
        fits.then(|| decode(tag, value)).flatten()
    })
}
unsafe fn name(context: &Context, kind: u32, flags: u32, about: *const u8) -> String {
    const DNS: u8 = 0x82;
    const ADDRESS: u8 = 0x81;
    const LINK: u8 = 0x86;
    let issuer = flags & 1 != 0;
    let parts = context.parts();
    let whole = if issuer { parts.issuer } else { parts.subject };
    let find = |oid: &[u8]| groups(whole).into_iter().flatten().filter(|part| part.oid == oid).last().and_then(|part| decode(part.tag, part.value));
    let simple = || {
        [COMMON, UNIT, ORGANIZATION, MAIL].into_iter().find_map(find).or_else(|| other(context, issuer, ADDRESS))
            .or_else(|| groups(whole).into_iter().flatten().find_map(|part| decode(part.tag, part.value)))
    };
    match kind {
        1 => other(context, issuer, ADDRESS).or_else(|| find(MAIL)),
        2 => Some(text(whole, if about.is_null() { 1 } else { about.cast::<u32>().read() })),
        3 if about.is_null() => Some(text(whole, 1)),
        3 => {
            let wanted = slice(about);
            groups(whole).into_iter().flatten().filter(|part| oid_text(part.oid).as_bytes() == wanted).last().and_then(|part| decode(part.tag, part.value))
        }
        4 => simple(),
        // Der Anzeigename, den jemand dem Zertifikat gab
        5 => context.property(11).filter(|_| !issuer).map(|name| {
            let name: Vec<u16> = name.chunks_exact(2).map(|two| u16::from_le_bytes([two[0], two[1]])).take_while(|&c| c != 0).collect();
            String::from_utf16_lossy(&name)
        }).or_else(simple),
        6 => other(context, issuer, DNS).or_else(|| find(COMMON)),
        7 => other(context, issuer, LINK),
        8 => login(context, issuer),
        _ => None,
    }.unwrap_or_default()
}
/// Schreibt den Text mit seiner Null. Was nicht passt, fehlt am Ende.
unsafe fn put(text: &str, target: *mut u16, room: u32) -> u32 {
    let mut units: Vec<u16> = text.encode_utf16().chain([0]).collect();
    if target.is_null() || room == 0 {
        return units.len() as u32;
    }
    if units.len() > room as usize {
        units.truncate(room as usize);
        units[room as usize - 1] = 0;
    }
    core::ptr::copy_nonoverlapping(units.as_ptr(), target, units.len());
    units.len() as u32
}
/// Hier bleibt ein zu kleiner Puffer leer.
unsafe fn put_narrow(text: &str, target: *mut u8, room: u32) -> u32 {
    let bytes: Vec<u8> = utf8(text.chars()).chain([0]).collect();
    if target.is_null() || room == 0 {
        return bytes.len() as u32;
    }
    let bytes = if bytes.len() > room as usize { &[0][..] } else { &bytes };
    core::ptr::copy_nonoverlapping(bytes.as_ptr(), target, bytes.len());
    bytes.len() as u32
}
#[bridge::export]
pub unsafe extern "system" fn CertGetNameStringW(context: *const Context, kind: u32, flags: u32, about: *const u8, target: *mut u16, room: u32) -> u32 {
    put(&name(&*context, kind, flags, about), target, room)
}
#[bridge::export]
pub unsafe extern "system" fn CertGetNameStringA(context: *const Context, kind: u32, flags: u32, about: *const u8, target: *mut u8, room: u32) -> u32 {
    put_narrow(&name(&*context, kind, flags, about), target, room)
}
#[bridge::export]
pub unsafe extern "system" fn CertNameToStrW(_encoding: u32, name: *const Word, kind: u32, target: *mut u16, room: u32) -> u32 {
    put(&text(bytes_of(name), kind), target, room)
}
#[bridge::export]
pub unsafe extern "system" fn CertNameToStrA(_encoding: u32, name: *const Word, kind: u32, target: *mut u8, room: u32) -> u32 {
    put_narrow(&text(bytes_of(name), kind), target, room)
}

/// Vergleicht einen Schlüssel mit einem CERT_PUBLIC_KEY_INFO.
pub unsafe fn same_key(key: &[u8], info: *const Word) -> bool {
    let same = || {
        let mut parts = Der(key).inside(SEQUENCE)?;
        let oid = parts.inside(SEQUENCE)?.take(OID)?;
        let bits = parts.take(BITS)?.get(1..)?;
        Some(oid_text(oid).as_bytes() == slice(info.read() as *const u8) && bits == bytes_of(info.add(3)))
    };
    same().unwrap_or(false)
}
/// CERT_PUBLIC_KEY_INFO: Verfahren und Bits
#[bridge::export]
pub unsafe extern "system" fn CertComparePublicKeyInfo(_encoding: u32, one: *const Word, two: *const Word) -> i32 {
    i32::from(slice(one.read() as *const u8) == slice(two.read() as *const u8) && bytes_of(one.add(3)) == bytes_of(two.add(3)))
}
