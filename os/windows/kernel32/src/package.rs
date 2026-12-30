// SPDX-License-Identifier: GPL-2.0-or-later
//! Namen von Paketen aus dem Store zerlegen und zusammensetzen: `Name_1.2.3.4_x64_Zusatz_Herausgeber`. Installiert ist davon nichts.
use crate::*;
use alloc::{format, string::String};
use netz::sha256::Sha256;

/// PACKAGE_INFORMATION_FULL: Angaben, die nur ein installiertes Paket hat
const FULL: u32 = 0x100;
const ERROR_NOT_FOUND: u32 = 1168;
const LETTERS: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";
const KINDS: [(u32, &str); 7] = [(0, "x86"), (5, "arm"), (9, "x64"), (11, "neutral"), (12, "arm64"), (14, "x86a64"), (0xffff, "unknown")];

/// PACKAGE_ID
#[repr(C)]
pub struct Id {
    reserved: u32,
    kind: u32,
    /// Stand, Bau, Neben- und Hauptnummer
    version: [u16; 4],
    name: Word,
    publisher: Word,
    resource: Word,
    publisher_id: Word,
}

struct Parts<'a> {
    name: &'a str,
    kind: u32,
    version: [u16; 4],
    resource: &'a str,
    publisher: &'a str,
}
fn is_plain(text: &str) -> bool {
    text.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'.' || byte == b'-')
}
fn is_name(text: &str) -> bool {
    (3..=50).contains(&text.len()) && is_plain(text)
}
fn is_resource(text: &str) -> bool {
    text.len() <= 30 && is_plain(text)
}
fn is_publisher(text: &str) -> bool {
    text.len() == 13 && text.bytes().all(|byte| LETTERS.contains(&byte.to_ascii_lowercase()))
}
fn split(full: &str) -> Option<Parts<'_>> {
    let mut parts = full.split('_');
    let mut next = || parts.next();
    let (name, version, kind, resource, publisher) = (next()?, next()?, next()?, next()?, next()?);
    let kind = KINDS.iter().find(|(_, known)| known.eq_ignore_ascii_case(kind))?.0;
    let mut numbers = version.split('.').map(|part| part.parse().ok().filter(|_| part.bytes().all(|byte| byte.is_ascii_digit())));
    let version = [numbers.next()??, numbers.next()??, numbers.next()??, numbers.next()??];
    let fits = parts.next().is_none() && numbers.next().is_none() && is_name(name) && is_resource(resource) && is_publisher(publisher);
    fits.then_some(Parts { name, kind, version, resource, publisher })
}
/// Die ersten 64 Bit der Prüfsumme, fünf je Zeichen
fn publisher_id(publisher: &str) -> String {
    let mut hash = Sha256::default();
    let bytes: Vec<u8> = publisher.encode_utf16().flat_map(u16::to_le_bytes).collect();
    hash.add(&bytes);
    let bits = hash.finish()[..8].iter().fold(0u128, |all, &byte| all << 8 | u128::from(byte)) << 1;
    (0..13).rev().map(|at| char::from(LETTERS[(bits >> (5 * at)) as usize & 31])).collect()
}

/// Der Fehler ist hier überall das Ergebnis. `size` zählt Zeichen mit der 0 am Ende.
unsafe fn answer(text: &str, size: *mut u32, buffer: *mut u16) -> u32 {
    let units: Vec<u16> = text.encode_utf16().chain([0]).collect();
    let room = size.read() as usize;
    size.write(units.len() as u32);
    if room < units.len() {
        return ERROR_INSUFFICIENT_BUFFER;
    }
    core::ptr::copy_nonoverlapping(units.as_ptr(), buffer, units.len());
    0
}
unsafe fn is_wrong<T>(size: *mut u32, buffer: *mut T) -> bool {
    size.is_null() || buffer.is_null() && size.read() != 0
}
unsafe fn read(text: Word) -> Option<String> {
    (text != 0).then(|| String::from_utf16_lossy(text::slice(text as usize as *const u16)))
}

#[bridge::export]
pub unsafe extern "system" fn PackageIdFromFullName(full: *const u16, flags: u32, size: *mut u32, buffer: *mut u8) -> u32 {
    if full.is_null() || is_wrong(size, buffer) {
        return ERROR_INVALID_PARAMETER;
    }
    let full = String::from_utf16_lossy(text::slice(full));
    let Some(parts) = split(&full) else { return ERROR_INVALID_PARAMETER };
    if flags & FULL != 0 {
        return ERROR_NOT_FOUND;
    }
    let texts = [parts.name, parts.resource, parts.publisher];
    let needed = size_of::<Id>() + texts.iter().map(|text| 2 * (text.len() + 1)).sum::<usize>();
    let room = size.read() as usize;
    size.write(needed as u32);
    if room < needed {
        return ERROR_INSUFFICIENT_BUFFER;
    }
    let mut at = buffer.add(size_of::<Id>()).cast::<u16>();
    let [name, resource, publisher_id] = texts.map(|text| {
        let start = at;
        for unit in text.encode_utf16().chain([0]) {
            at.write_unaligned(unit);
            at = at.add(1);
        }
        start as usize as Word
    });
    let [major, minor, build, revision] = parts.version;
    let id = Id { reserved: 0, kind: parts.kind, version: [revision, build, minor, major], name, publisher: 0, resource, publisher_id };
    buffer.cast::<Id>().write_unaligned(id);
    0
}
#[bridge::export]
pub unsafe extern "system" fn PackageFamilyNameFromFullName(full: *const u16, size: *mut u32, buffer: *mut u16) -> u32 {
    if full.is_null() || is_wrong(size, buffer) {
        return ERROR_INVALID_PARAMETER;
    }
    let full = String::from_utf16_lossy(text::slice(full));
    match split(&full) {
        Some(parts) => answer(&format!("{}_{}", parts.name, parts.publisher), size, buffer),
        None => ERROR_INVALID_PARAMETER,
    }
}
/// Zu welchem Paket gehört ein Prozess? Installiert ist keins.
#[bridge::export]
pub unsafe extern "system" fn GetPackageFamilyName(process: u64, size: *mut u32, buffer: *mut u16) -> u32 {
    const NO_PACKAGE: u32 = 15700;
    if process == 0 || is_wrong(size, buffer) { ERROR_INVALID_PARAMETER } else { NO_PACKAGE }
}
#[bridge::export]
pub unsafe extern "system" fn GetApplicationUserModelId(process: u64, size: *mut u32, buffer: *mut u16) -> u32 {
    const NO_APPLICATION: u32 = 15703;
    if process == 0 || is_wrong(size, buffer) { ERROR_INVALID_PARAMETER } else { NO_APPLICATION }
}
#[bridge::export]
pub unsafe extern "system" fn FindPackagesByPackageFamily(family: *const u16, filters: u32, count: *mut u32, _names: *mut Word, length: *mut u32, _buffer: *mut u16,
    _properties: *mut u32) -> u32 {
    if family.is_null() || filters == 0 || count.is_null() || length.is_null() {
        return ERROR_INVALID_PARAMETER;
    }
    let family = String::from_utf16_lossy(text::slice(family));
    if !family.split_once('_').is_some_and(|(name, publisher)| is_name(name) && is_publisher(publisher)) {
        return ERROR_INVALID_PARAMETER;
    }
    count.write(0);
    length.write(0);
    0
}
#[bridge::export]
pub unsafe extern "system" fn OpenPackageInfoByFullName(full: *const u16, _reserved: u32, package: *mut Word) -> u32 {
    if full.is_null() || package.is_null() || split(&String::from_utf16_lossy(text::slice(full))).is_none() { ERROR_INVALID_PARAMETER } else { ERROR_NOT_FOUND }
}
/// Ein geöffnetes Paket gibt es nicht, also ist auch keine Angabe dazu gültig.
#[bridge::export]
pub extern "system" fn GetPackageApplicationIds(_package: u64, _size: *mut u32, _buffer: *mut u8, _count: *mut u32) -> u32 {
    ERROR_INVALID_PARAMETER
}
/// Name und Kennung des Herausgebers. Fehlt sie, folgt sie aus seinem vollen Namen.
unsafe fn family(id: &Id) -> Option<(String, String)> {
    let name = read(id.name).filter(|name| is_name(name))?;
    let publisher = match read(id.publisher_id) {
        Some(known) => known,
        None => publisher_id(&read(id.publisher)?),
    };
    is_publisher(&publisher).then_some((name, publisher))
}
#[bridge::export]
pub unsafe extern "system" fn PackageFullNameFromId(id: *const Id, size: *mut u32, buffer: *mut u16) -> u32 {
    if id.is_null() || is_wrong(size, buffer) {
        return ERROR_INVALID_PARAMETER;
    }
    let id = id.read_unaligned();
    let kind = KINDS.iter().find(|(number, _)| *number == id.kind).map(|(_, kind)| kind);
    let resource = read(id.resource).unwrap_or_default();
    match (family(&id), kind) {
        (Some((name, publisher)), Some(kind)) if is_resource(&resource) => {
            let [revision, build, minor, major] = id.version;
            answer(&format!("{name}_{major}.{minor}.{build}.{revision}_{kind}_{resource}_{publisher}"), size, buffer)
        }
        _ => ERROR_INVALID_PARAMETER,
    }
}
#[bridge::export]
pub unsafe extern "system" fn PackageFamilyNameFromId(id: *const Id, size: *mut u32, buffer: *mut u16) -> u32 {
    if id.is_null() || is_wrong(size, buffer) {
        return ERROR_INVALID_PARAMETER;
    }
    match family(&id.read_unaligned()) {
        Some((name, publisher)) => answer(&format!("{name}_{publisher}"), size, buffer),
        None => ERROR_INVALID_PARAMETER,
    }
}
/// Ob ein Programm aus einem Paket gerade ruht. Für alle anderen meldet das auch Windows nicht. APPMODEL_ERROR_NO_PACKAGE
#[bridge::export]
pub extern "system" fn RegisterAppStateChangeNotification(_: nt::Values<3>) -> u32 {
    15700
}
#[bridge::export]
pub extern "system" fn UnregisterAppStateChangeNotification(_registration: u64) {}
