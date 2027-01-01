// SPDX-License-Identifier: GPL-2.0-or-later
//! Zugriffslisten, Beschreibungen von Rechten, Texte und Registry für Programme, die dafür gleich zur `ntdll` gehen, allen voran Git Bash.
//! Alles arbeitet an Ort und Stelle im Speicher des Aufrufers. Antworten und Fehler sind auf echtem Windows gemessen.
use crate::{basics::*, strings::Counted, *};
use alloc::{string::String, vec, vec::Vec};
use core::ptr::{copy, copy_nonoverlapping, null, null_mut};

const UNKNOWN_REVISION: Status = Status(0xc000_0058);
const REVISION_MISMATCH: Status = Status(0xc000_0059);
const INVALID_DESCRIPTOR: Status = Status(0xc000_0079);
const NO_ROOM: Status = Status(0xc000_0099);
const BAD_DESCRIPTOR: Status = Status(0xc000_00e7);

// ---- Kennungen ----
unsafe fn is_sid(sid: *const u8) -> bool {
    !sid.is_null() && sid.read() & 15 == 1 && sid.add(1).read() <= 15
}
unsafe fn sid<'a>(sid: *const u8) -> &'a [u8] {
    core::slice::from_raw_parts(sid, RtlLengthSid(sid) as usize)
}
#[bridge::export]
pub unsafe extern "system" fn RtlValidSid(sid: *const u8) -> u8 {
    is_sid(sid).into()
}
#[bridge::export]
pub unsafe extern "system" fn RtlEqualSid(a: *const u8, b: *const u8) -> u8 {
    (sid(a) == sid(b)).into()
}
/// Gleich bis auf den letzten Teil?
#[bridge::export]
pub unsafe extern "system" fn RtlEqualPrefixSid(a: *const u8, b: *const u8) -> u8 {
    let (a, b) = (sid(a), sid(b));
    (a.len() == b.len() && a[..a.len().max(12) - 4] == b[..b.len().max(12) - 4]).into()
}
#[bridge::export]
pub unsafe extern "system" fn RtlIdentifierAuthoritySid(sid: *mut u8) -> *mut u8 {
    sid.add(2)
}
#[bridge::export]
pub unsafe extern "system" fn RtlConvertSidToUnicodeString(to: *mut Counted<u16>, from: *const u8, allocate: u8) -> Status {
    if !is_sid(from) {
        return Status::INVALID_SID;
    }
    let bytes = sid(from);
    let authority = bytes[2..8].iter().fold(0u64, |value, &byte| value << 8 | u64::from(byte));
    let mut line = String::from("S-1-");
    let _ = if authority >> 32 == 0 { write!(line, "{authority}") } else { write!(line, "0x{authority:012X}") };
    for part in bytes[8..].chunks_exact(4) {
        let _ = write!(line, "-{}", u32::from_le_bytes([part[0], part[1], part[2], part[3]]));
    }
    give(&mut *to, &line.encode_utf16().collect::<Vec<_>>(), allocate != 0)
}
/// Schreibt Text mit einer Null dahinter, auf Wunsch in neuen Speicher.
unsafe fn give(to: &mut Counted<u16>, units: &[u16], allocate: bool) -> Status {
    let length = 2 * units.len();
    if length + 2 > 0xffff {
        return Status::NAME_TOO_LONG;
    }
    if allocate {
        let text: *mut u16 = heap::RtlAllocateHeap(strings::own_heap(), 0, length + 2).cast();
        if text.is_null() {
            return Status::NO_MEMORY;
        }
        *to = Counted { length: 0, most: length as u16 + 2, text };
    } else if usize::from(to.most) < length + 2 {
        return Status::BUFFER_OVERFLOW;
    }
    copy_nonoverlapping(units.as_ptr(), to.text, units.len());
    to.text.add(units.len()).write(0);
    to.length = length as u16;
    Status::SUCCESS
}

// ---- Zugriffslisten: Fassung, Größe und Anzahl, dahinter die Einträge (Art, Merkmale, Länge, Rechte, Kennung) ----
const HEAD: usize = 8;
unsafe fn short(place: *const u8) -> usize {
    place.cast::<u16>().read_unaligned().into()
}
/// Wo ein Eintrag steht, beim ersten hinter dem letzten also das Ende. `None`: So viele gibt es nicht, oder die Liste ist kaputt.
unsafe fn entry(list: *const u8, wanted: usize) -> Option<*const u8> {
    let (size, count) = (short(list.add(2)), short(list.add(4)));
    let mut at = HEAD;
    if wanted > count || !(2..=4).contains(&list.read()) {
        return None;
    }
    for _ in 0..wanted {
        if at + 4 > size {
            return None;
        }
        at += short(list.add(at + 2)).max(4);
    }
    (at <= size).then(|| list.add(at))
}
#[bridge::export]
pub unsafe extern "system" fn RtlCreateAcl(list: *mut u8, size: u32, revision: u32) -> Status {
    if size < HEAD as u32 {
        return Status::BUFFER_TOO_SMALL;
    }
    if size > 0xffff || !(2..=4).contains(&revision) {
        return Status::INVALID_PARAMETER;
    }
    list.cast::<[u8; HEAD]>().write([revision as u8, 0, size as u8 & !3, (size >> 8) as u8, 0, 0, 0, 0]);
    Status::SUCCESS
}
unsafe fn add(list: *mut u8, revision: u32, kind: u8, flags: u32, mask: u32, who: *const u8) -> Status {
    if !is_sid(who) {
        return Status::INVALID_SID;
    }
    if !(2..=4).contains(&revision) || list.read() > 4 {
        return REVISION_MISMATCH;
    }
    if flags & !0x1f != 0 {
        return Status::INVALID_PARAMETER;
    }
    let Some(end) = entry(list, short(list.add(4))) else { return Status::INVALID_ACL };
    let (who, at) = (sid(who), end.offset_from(list) as usize);
    let length = HEAD + who.len();
    if at + length > short(list.add(2)) {
        return NO_ROOM;
    }
    let new = list.add(at);
    new.cast::<[u8; 2]>().write([kind, flags as u8]);
    new.add(2).cast::<u16>().write_unaligned(length as u16);
    new.add(4).cast::<u32>().write_unaligned(mask);
    copy(who.as_ptr(), new.add(HEAD), who.len());
    list.write(list.read().max(revision as u8));
    list.add(4).cast::<u16>().write_unaligned(short(list.add(4)) as u16 + 1);
    Status::SUCCESS
}
#[bridge::export]
pub unsafe extern "system" fn RtlAddAccessAllowedAce(list: *mut u8, revision: u32, mask: u32, who: *const u8) -> Status {
    add(list, revision, 0, 0, mask, who)
}
#[bridge::export]
pub unsafe extern "system" fn RtlAddAccessAllowedAceEx(list: *mut u8, revision: u32, flags: u32, mask: u32, who: *const u8) -> Status {
    add(list, revision, 0, flags, mask, who)
}
#[bridge::export]
pub unsafe extern "system" fn RtlAddAccessDeniedAce(list: *mut u8, revision: u32, mask: u32, who: *const u8) -> Status {
    add(list, revision, 1, 0, mask, who)
}
#[bridge::export]
pub unsafe extern "system" fn RtlAddAccessDeniedAceEx(list: *mut u8, revision: u32, flags: u32, mask: u32, who: *const u8) -> Status {
    add(list, revision, 1, flags, mask, who)
}
#[bridge::export]
pub unsafe extern "system" fn RtlGetAce(list: *const u8, at: u32, place: *mut *const u8) -> Status {
    match entry(list, at as usize).filter(|_| (at as usize) < short(list.add(4))) {
        Some(found) => {
            place.write(found);
            Status::SUCCESS
        }
        None => Status::INVALID_PARAMETER,
    }
}
/// Wo Platz für den nächsten Eintrag wäre, null, wenn keiner mehr hineinpasst
#[bridge::export]
pub unsafe extern "system" fn RtlFirstFreeAce(list: *const u8, place: *mut *const u8) -> u8 {
    place.write(null());
    let Some(end) = entry(list, short(list.add(4))) else { return 0 };
    if (end.offset_from(list) as usize) < short(list.add(2)) {
        place.write(end);
    }
    1
}

// ---- Beschreibungen (SECURITY_DESCRIPTOR): mit Zeigern oder, am Stück, mit Abständen ----
const LIST_PRESENT: u16 = 4;
const LIST_DEFAULTED: u16 = 8;
const RELATIVE: u16 = 0x8000;
const OWNER: usize = 0;
const GROUP: usize = 1;
const SYSTEM: usize = 2;
const ACCESS: usize = 3;
unsafe fn control(descriptor: *const u8) -> u16 {
    descriptor.add(2).cast::<u16>().read_unaligned()
}
unsafe fn change(descriptor: *mut u8, which: u16, bits: u16) {
    descriptor.add(2).cast::<u16>().write_unaligned(control(descriptor) & !which | bits);
}
fn slot(part: usize) -> usize {
    size_of::<usize>() * (1 + part)
}
unsafe fn part(descriptor: *const u8, part: usize) -> *const u8 {
    if control(descriptor) & RELATIVE == 0 {
        return descriptor.add(slot(part)).cast::<*const u8>().read_unaligned();
    }
    match descriptor.add(4 + 4 * part).cast::<u32>().read_unaligned() {
        0 => null(),
        at => descriptor.add(at as usize),
    }
}
#[bridge::export]
pub unsafe extern "system" fn RtlCreateSecurityDescriptor(descriptor: *mut u8, revision: u32) -> Status {
    if revision != 1 {
        return UNKNOWN_REVISION;
    }
    descriptor.write_bytes(0, slot(4));
    descriptor.write(1);
    Status::SUCCESS
}
/// Setzt einen Teil ein. Am Stück geht das nicht, dort zeigt nichts nach draußen.
unsafe fn set(descriptor: *mut u8, which: usize, to: *const u8, mask: u16, bits: u16) -> Status {
    if descriptor.read() != 1 {
        return UNKNOWN_REVISION;
    }
    if control(descriptor) & RELATIVE != 0 {
        return INVALID_DESCRIPTOR;
    }
    descriptor.add(slot(which)).cast::<*const u8>().write_unaligned(to);
    change(descriptor, mask, bits);
    Status::SUCCESS
}
#[bridge::export]
pub unsafe extern "system" fn RtlSetOwnerSecurityDescriptor(descriptor: *mut u8, owner: *const u8, usual: u8) -> Status {
    set(descriptor, OWNER, owner, 1, u16::from(usual != 0))
}
#[bridge::export]
pub unsafe extern "system" fn RtlSetGroupSecurityDescriptor(descriptor: *mut u8, group: *const u8, usual: u8) -> Status {
    set(descriptor, GROUP, group, 2, u16::from(usual != 0) << 1)
}
#[bridge::export]
pub unsafe extern "system" fn RtlSetDaclSecurityDescriptor(descriptor: *mut u8, present: u8, list: *const u8, usual: u8) -> Status {
    let bits = if present != 0 { LIST_PRESENT } else { 0 } | if usual != 0 { LIST_DEFAULTED } else { 0 };
    set(descriptor, ACCESS, if present != 0 { list } else { null() }, LIST_PRESENT | LIST_DEFAULTED, bits)
}
unsafe fn get(descriptor: *const u8, which: usize, place: *mut *const u8, usual: *mut u8, bit: u16) -> Status {
    if descriptor.read() != 1 {
        return UNKNOWN_REVISION;
    }
    place.write(part(descriptor, which));
    usual.write((control(descriptor) & bit != 0).into());
    Status::SUCCESS
}
#[bridge::export]
pub unsafe extern "system" fn RtlGetOwnerSecurityDescriptor(descriptor: *const u8, owner: *mut *const u8, usual: *mut u8) -> Status {
    get(descriptor, OWNER, owner, usual, 1)
}
#[bridge::export]
pub unsafe extern "system" fn RtlGetGroupSecurityDescriptor(descriptor: *const u8, group: *mut *const u8, usual: *mut u8) -> Status {
    get(descriptor, GROUP, group, usual, 2)
}
#[bridge::export]
pub unsafe extern "system" fn RtlGetDaclSecurityDescriptor(descriptor: *const u8, present: *mut u8, list: *mut *const u8, usual: *mut u8) -> Status {
    if descriptor.read() != 1 {
        return UNKNOWN_REVISION;
    }
    let has = control(descriptor) & LIST_PRESENT != 0;
    present.write(has.into());
    if has { get(descriptor, ACCESS, list, usual, LIST_DEFAULTED) } else { Status::SUCCESS }
}
#[bridge::export]
pub unsafe extern "system" fn RtlGetControlSecurityDescriptor(descriptor: *const u8, bits: *mut u16, revision: *mut u32) -> Status {
    revision.write(descriptor.read().into());
    if descriptor.read() != 1 {
        return UNKNOWN_REVISION;
    }
    bits.write_unaligned(control(descriptor));
    Status::SUCCESS
}
/// Nur, was mit dem Vererben zu tun hat
#[bridge::export]
pub unsafe extern "system" fn RtlSetControlSecurityDescriptor(descriptor: *mut u8, which: u16, bits: u16) -> Status {
    if which & !0x3f00 != 0 || bits & !which != 0 {
        return Status::INVALID_PARAMETER;
    }
    change(descriptor, which, bits);
    Status::SUCCESS
}
#[bridge::export]
pub unsafe extern "system" fn RtlAbsoluteToSelfRelativeSD(from: *const u8, to: *mut u8, size: *mut u32) -> Status {
    if control(from) & RELATIVE != 0 {
        return BAD_DESCRIPTOR;
    }
    let mut all = vec![0u8; 20];
    all[0] = 1;
    all[2..4].copy_from_slice(&(control(from) | RELATIVE).to_le_bytes());
    for which in [SYSTEM, ACCESS, OWNER, GROUP] {
        let place = part(from, which);
        // Was nicht gilt, kommt auch nicht mit.
        let counts = match which {
            SYSTEM => control(from) & 0x10 != 0,
            ACCESS => control(from) & LIST_PRESENT != 0,
            _ => true,
        };
        if !place.is_null() && counts {
            let length = if matches!(which, SYSTEM | ACCESS) { short(place.add(2)) } else { RtlLengthSid(place) as usize };
            let at = all.len() as u32;
            all[4 + 4 * which..8 + 4 * which].copy_from_slice(&at.to_le_bytes());
            all.extend_from_slice(core::slice::from_raw_parts(place, length));
        }
    }
    let room = core::mem::replace(&mut *size, all.len() as u32) as usize;
    if room < all.len() {
        return Status::BUFFER_TOO_SMALL;
    }
    copy_nonoverlapping(all.as_ptr(), to, all.len());
    Status::SUCCESS
}

// ---- Texte ----
unsafe fn units<'a>(text: *const Counted<u16>) -> &'a [u16] {
    match text.as_ref() {
        Some(text) if !text.text.is_null() => core::slice::from_raw_parts(text.text, usize::from(text.length) / 2),
        _ => &[],
    }
}
/// Was nicht hineinpasst, fällt weg.
#[bridge::export]
pub unsafe extern "system" fn RtlCopyUnicodeString(to: *mut Counted<u16>, from: *const Counted<u16>) {
    let (from, to) = (units(from), &mut *to);
    let used = from.len().min(usize::from(to.most) / 2);
    copy(from.as_ptr(), to.text, used);
    to.length = 2 * used as u16;
    if 2 * used + 2 <= usize::from(to.most) {
        to.text.add(used).write(0);
    }
}
unsafe fn append(to: *mut Counted<u16>, more: &[u16]) -> Status {
    let to = &mut *to;
    let (used, length) = (usize::from(to.length) / 2, usize::from(to.length) + 2 * more.len());
    if length > to.most.into() {
        return Status::BUFFER_TOO_SMALL;
    }
    copy(more.as_ptr(), to.text.add(used), more.len());
    to.length = length as u16;
    if length + 2 <= to.most.into() {
        to.text.add(length / 2).write(0);
    }
    Status::SUCCESS
}
#[bridge::export]
pub unsafe extern "system" fn RtlAppendUnicodeStringToString(to: *mut Counted<u16>, more: *const Counted<u16>) -> Status {
    append(to, units(more))
}
#[bridge::export]
pub unsafe extern "system" fn RtlAppendUnicodeToString(to: *mut Counted<u16>, more: *const u16) -> Status {
    if more.is_null() {
        return Status::SUCCESS;
    }
    append(to, base::text::slice(more))
}
#[bridge::export]
pub unsafe extern "system" fn RtlPrefixUnicodeString(start: *const Counted<u16>, text: *const Counted<u16>, fold: u8) -> u8 {
    let (start, text) = (units(start), units(text));
    let same = |(&a, &b): (&u16, &u16)| a == b || fold != 0 && nt::upper(a) == nt::upper(b);
    (start.len() <= text.len() && start.iter().zip(text).all(same)).into()
}
unsafe fn fold(to: *mut Counted<u16>, from: *const Counted<u16>, allocate: u8, with: fn(u16) -> u16) -> Status {
    let changed: Vec<u16> = units(from).iter().map(|&unit| with(unit)).collect();
    let length = 2 * changed.len();
    let to = &mut *to;
    if allocate != 0 {
        let text: *mut u16 = heap::RtlAllocateHeap(strings::own_heap(), 0, length.max(1)).cast();
        if text.is_null() {
            return Status::NO_MEMORY;
        }
        *to = Counted { length: 0, most: length as u16, text };
    } else if length > to.most.into() {
        return Status::BUFFER_OVERFLOW;
    }
    copy_nonoverlapping(changed.as_ptr(), to.text, changed.len());
    to.length = length as u16;
    Status::SUCCESS
}
#[bridge::export]
pub unsafe extern "system" fn RtlUpcaseUnicodeString(to: *mut Counted<u16>, from: *const Counted<u16>, allocate: u8) -> Status {
    fold(to, from, allocate, nt::upper)
}
/// Nur, was hin und zurück gleich bleibt, sonst passte es nicht mehr zu `nt::upper`.
fn lower(unit: u16) -> u16 {
    let Some(old) = char::from_u32(unit.into()) else { return unit };
    let mut all = old.to_lowercase();
    match (all.next(), all.next()) {
        (Some(c), None) if (c as u32) < 0x1_0000 && nt::upper(c as u16) == unit => c as u16,
        _ => unit,
    }
}
#[bridge::export]
pub unsafe extern "system" fn RtlDowncaseUnicodeString(to: *mut Counted<u16>, from: *const Counted<u16>, allocate: u8) -> Status {
    fold(to, from, allocate, lower)
}
#[bridge::export]
pub extern "system" fn RtlDowncaseUnicodeChar(unit: u16) -> u16 {
    lower(unit)
}
/// Die Zeichenart der Programme ist hier UTF-8, siehe `RtlAnsiStringToUnicodeString`.
#[bridge::export]
pub unsafe extern "system" fn RtlUnicodeStringToAnsiSize(from: *const Counted<u16>) -> u32 {
    String::from_utf16_lossy(units(from)).len() as u32 + 1
}
#[bridge::export]
pub unsafe extern "system" fn RtlUnicodeStringToAnsiString(to: *mut Counted<u8>, from: *const Counted<u16>, allocate: u8) -> Status {
    let text = String::from_utf16_lossy(units(from));
    let needed = text.len() + 1;
    if needed > 0xffff {
        return Status(0xc000_00f0); // STATUS_INVALID_PARAMETER_2
    }
    let to = &mut *to;
    if allocate != 0 {
        let place: *mut u8 = heap::RtlAllocateHeap(strings::own_heap(), 0, needed).cast();
        if place.is_null() {
            return Status::NO_MEMORY;
        }
        *to = Counted { length: 0, most: needed as u16, text: place };
    }
    // Passt es nicht ganz, kommt an, was geht, mit der Null am Ende und nie mit einem halben Zeichen.
    if to.most == 0 {
        return Status::BUFFER_OVERFLOW;
    }
    let used = text.floor_char_boundary(text.len().min(usize::from(to.most) - 1));
    copy_nonoverlapping(text.as_ptr(), to.text, used);
    to.text.add(used).write(0);
    to.length = used as u16;
    if used < text.len() { Status::BUFFER_OVERFLOW } else { Status::SUCCESS }
}

// ---- Registry ----
/// Wo ein Name anfängt, je nach `place`. Das oberste Bit sagt, dass es schon ein Handle ist.
unsafe fn open_key(place: u32, name: *const u16) -> Result<u64, Status> {
    let start = match place & 0x3fff_ffff {
        0 => "",
        1 => r"\Registry\Machine\System\CurrentControlSet\Services\",
        2 => r"\Registry\Machine\System\CurrentControlSet\Control\",
        3 => r"\Registry\Machine\Software\Microsoft\Windows NT\CurrentVersion\",
        4 => r"\Registry\Machine\Hardware\DeviceMap\",
        _ => return Err(Status::INVALID_PARAMETER),
    };
    let rest = if name.is_null() { &[][..] } else { base::text::slice(name) };
    let mut path: Vec<u16> = start.encode_utf16().chain(rest.iter().copied()).collect();
    while path.last() == Some(&0x5c) {
        path.pop();
    }
    let (text, mut key) = (nt::Text::new(&path), 0);
    match NtOpenKey(&mut key, nt::registry::QUERY | nt::registry::ENUMERATE, &nt::Attributes::new(&text)) {
        Status::SUCCESS => Ok(key),
        status => Err(status),
    }
}
#[bridge::export]
pub unsafe extern "system" fn RtlCheckRegistryKey(place: u32, name: *const u16) -> Status {
    match open_key(place, name) {
        Ok(key) => NtClose(key),
        Err(status) => status,
    }
}
type Query = unsafe extern "system" fn(*const u16, u32, *const u8, u32, usize, usize) -> Status;
/// RTL_QUERY_REGISTRY_TABLE
#[repr(C)]
pub struct Wanted {
    query: Option<Query>,
    flags: u32,
    name: *const u16,
    /// Bei `DIRECT` wohin damit, sonst etwas für `query`
    place: usize,
    usual_kind: u32,
    usual: *const u8,
    usual_length: u32,
}
/// Fragt mehrere Werte eines Schlüssels ab. Unterschlüssel, Löschen und Aufzählen gibt es hier nicht, `%…%` bleibt stehen.
#[bridge::export]
pub unsafe extern "system" fn RtlQueryRegistryValues(place: u32, name: *const u16, mut wanted: *const Wanted, context: usize, _environment: usize) -> Status {
    const REQUIRED: u32 = 4;
    const NO_EXPAND: u32 = 0x10;
    const DIRECT: u32 = 0x20;
    const TYPE_CHECK: u32 = 0x100;
    const IS_HANDLE: u32 = 0x4000_0000;
    const OPTIONAL: u32 = 0x8000_0000;
    let (key, own) = match place & IS_HANDLE {
        0 => match open_key(place, name) {
            Ok(key) => (key, true),
            Err(Status::OBJECT_NAME_NOT_FOUND) if place & OPTIONAL != 0 => return Status::SUCCESS,
            Err(status) => return status,
        },
        _ => (name as usize as u64, false),
    };
    let mut result = Status::SUCCESS;
    while (*wanted).query.is_some() || !(*wanted).name.is_null() {
        let one = &*wanted;
        if one.name.is_null() || one.flags & !(REQUIRED | NO_EXPAND | DIRECT | TYPE_CHECK) != 0 {
            result = Status::NOT_SUPPORTED;
            break;
        }
        let (text, mut data) = (nt::NativeText::new(base::text::slice(one.name)), vec![0u8; 64 * 1024]);
        let mut used = 0;
        // KEY_VALUE_PARTIAL_INFORMATION: Nummer, Art, Länge, Inhalt
        let status = keys::NtQueryValueKey(key, &text, 2, data.as_mut_ptr(), data.len() as u32, &mut used);
        let number = |at: usize| u32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]]);
        let (kind, content, length) = match status {
            Status::SUCCESS => (number(4), data.as_ptr().add(12), number(8) as usize),
            Status::OBJECT_NAME_NOT_FOUND if one.flags & REQUIRED == 0 && one.usual_kind & 0xff != 0 => {
                let units = one.usual.cast::<u16>();
                let long = match one.usual_kind & 0xff {
                    1 | 2 if one.usual_length == 0 => 2 * base::text::slice(units).len() + 2,
                    _ => one.usual_length as usize,
                };
                (one.usual_kind & 0xff, one.usual, long)
            }
            Status::OBJECT_NAME_NOT_FOUND if one.flags & REQUIRED == 0 => {
                wanted = wanted.add(1);
                continue;
            }
            status => {
                result = status;
                break;
            }
        };
        result = match (one.flags & DIRECT != 0, one.query) {
            (false, Some(query)) => query(one.name, kind, content, length as u32, context, one.place),
            (false, None) => Status::INVALID_PARAMETER,
            (true, _) if matches!(kind, 1 | 2) => {
                let text = core::slice::from_raw_parts(content.cast::<u16>(), length / 2);
                let text = text.strip_suffix(&[0]).unwrap_or(text);
                let to = &mut *(one.place as *mut Counted<u16>);
                let allocate = to.text.is_null();
                if !allocate && usize::from(to.most) < 2 * text.len() + 2 { Status::BUFFER_TOO_SMALL } else { give(to, text, allocate) }
            }
            // Bis vier Bytes landen einfach dort. Mehr nimmt nur, wer vorher sagt, wie viel Platz er hat.
            (true, _) if length <= 4 => {
                copy_nonoverlapping(content, one.place as *mut u8, length);
                Status::SUCCESS
            }
            (true, _) => match (one.place as *const i32).read_unaligned() {
                room if room < 0 && room.unsigned_abs() as usize >= length => {
                    copy_nonoverlapping(content, one.place as *mut u8, length);
                    Status::SUCCESS
                }
                _ => Status::BUFFER_TOO_SMALL,
            },
        };
        if result.0 >> 31 != 0 {
            break;
        }
        wanted = wanted.add(1);
    }
    if own {
        NtClose(key);
    }
    result
}

// ---- Ordner, Speicher, Nummern ----
/// Wie `SetCurrentDirectoryW`, und wie dort bleibt das Handle offen, damit niemand den Ordner löscht.
#[bridge::export]
pub unsafe extern "system" fn RtlSetCurrentDirectory_U(name: *const Counted<u16>) -> Status {
    let Some(mut path) = path::full_path(units(name)) else { return Status::OBJECT_NAME_INVALID };
    let whole: Vec<u16> = match path::is_share(&path) {
        true => r"\??\UNC\".encode_utf16().chain(path[2..].iter().copied()).collect(),
        false => r"\??\".encode_utf16().chain(path.iter().copied()).collect(),
    };
    let (text, mut folder) = (nt::Text::new(&whole), 0);
    let status = NtOpenFile(&mut folder, nt::access::FILE_EXECUTE | nt::access::SYNCHRONIZE, &nt::Attributes::new(&text), &mut [0; 2], 3,
        nt::FILE_DIRECTORY_FILE | nt::FILE_SYNCHRONOUS_NONALERT);
    if status != Status::SUCCESS {
        return status;
    }
    if path.len() > 3 && path.last() == Some(&0x5c) {
        path.pop();
    }
    // Der alte Text bleibt absichtlich stehen, ein anderer Thread könnte ihn noch lesen.
    let path = vec![path].leak()[0].as_slice();
    base::parameters::<nt::NativeText>(PARAMETERS_DIRECTORY).write(nt::NativeText::new(path));
    let place = base::parameters::<Word>(PARAMETERS_DIRECTORY + size_of::<nt::NativeText>() as u64);
    let old = core::sync::atomic::AtomicPtr::from_ptr(place.cast()).swap(folder as usize as *mut u8, core::sync::atomic::Ordering::AcqRel);
    if !old.is_null() {
        NtClose(old as u64);
    }
    Status::SUCCESS
}
/// Eine Nummer, die bis zum Neustart kein zweites Mal vorkommt. Die kleinen gehören den Privilegien.
#[bridge::export]
pub unsafe extern "system" fn NtAllocateLocallyUniqueId(id: *mut [u32; 2]) -> Status {
    let mut random = [0u32; 2];
    let status = NtQuerySystemInformation(nt::SYSTEM_RANDOM, random.as_mut_ptr().cast(), 8, null_mut());
    if status == Status::SUCCESS {
        id.write_unaligned([random[0], random[1] & 0x7fff_ffff | 1 << 8]);
    }
    status
}

/// Ausgelagert wird nie etwas, belegte Seiten bleiben also ohnehin im Speicher. Geprüft wird nur, ob es sie gibt, und gerundet auf ganze.
unsafe fn held(process: u64, start: *mut Word, size: *mut Word) -> Status {
    let (first, end) = (start.read() as u64 & !0xfff, (start.read() as u64).saturating_add(size.read() as u64).next_multiple_of(4096));
    if size.read() == 0 || !matches!(process as i64, -1) {
        return if process as i64 == -1 { Status::INVALID_PARAMETER } else { Status::NOT_SUPPORTED };
    }
    let mut at = first;
    while at < end {
        let mut region = [0u64; 6]; // Anfang, Ganzes, erster Schutz, Größe, dann Zustand und Schutz in einem
        let status = NtQueryVirtualMemory(process, at, 0, &mut region, 48, null_mut());
        if status != Status::SUCCESS {
            return status;
        }
        if region[4] as u32 != nt::MEM_COMMIT {
            return Status::ACCESS_VIOLATION;
        }
        at = region[0] + region[3];
    }
    start.write(first as Word);
    size.write((end - first) as Word);
    Status::SUCCESS
}
#[bridge::export]
pub unsafe extern "system" fn NtLockVirtualMemory(process: u64, start: *mut Word, size: *mut Word, _kind: u32) -> Status {
    held(process, start, size)
}
#[bridge::export]
pub unsafe extern "system" fn NtUnlockVirtualMemory(process: u64, start: *mut Word, size: *mut Word, _kind: u32) -> Status {
    held(process, start, size)
}
/// Größter, kleinster und jetziger Abstand zwischen zwei Blicken auf die Uhr, in Schritten von 100 ns
#[bridge::export]
pub unsafe extern "system" fn NtQueryTimerResolution(longest: *mut u32, shortest: *mut u32, now: *mut u32) -> Status {
    longest.write(156_250);
    shortest.write(5_000);
    now.write(5_000);
    Status::SUCCESS
}
/// PRIVILEGE_SET: Anzahl, ob alle nötig sind, dann je Nummer (LUID) und Merkmale. Wer eines hat, das eingeschaltet ist, bekommt es
/// als benutzt vermerkt.
#[bridge::export]
pub unsafe extern "system" fn NtPrivilegeCheck(token: u64, wanted: *mut u32, result: *mut u8) -> Status {
    const ENABLED: u32 = 2;
    const USED: u32 = 0x8000_0000;
    let (mut own, mut length) = ([0u32; 256], 0);
    let status = NtQueryInformationToken(token, nt::TOKEN_PRIVILEGES, own.as_mut_ptr().cast(), size_of_val(&own) as u32, &mut length);
    if status != Status::SUCCESS {
        return status;
    }
    let (count, all) = (wanted.read() as usize, wanted.add(1).read() & 1 != 0);
    let mut found = 0;
    for index in 0..count {
        let entry = wanted.add(2 + 3 * index);
        let has = |own: &&[u32]| own[0] == entry.read() && own[1] == entry.add(1).read() && own[2] & ENABLED != 0;
        if own[1..].chunks_exact(3).take(own[0] as usize).find(has).is_some() {
            entry.add(2).write(entry.add(2).read() | USED);
            found += 1;
        }
    }
    result.write((if all { found == count } else { found > 0 }).into());
    Status::SUCCESS
}

// ---- Was es bei uns nicht gibt ----
/// Änderungen an mehreren Dateien auf einmal. Programme machen dann ohne weiter, auch Windows rät davon ab.
#[bridge::export]
pub extern "system" fn RtlGetCurrentTransaction() -> u64 {
    0
}
#[bridge::export]
pub extern "system" fn RtlSetCurrentTransaction(transaction: u64) -> u8 {
    (transaction == 0).into()
}
#[bridge::export]
pub extern "system" fn NtCreateTransaction(_: nt::Values<10>) -> Status {
    Status::NOT_SUPPORTED
}
#[bridge::export]
pub extern "system" fn NtCommitTransaction(_transaction: u64, _wait: u8) -> Status {
    Status::INVALID_HANDLE
}
#[bridge::export]
pub extern "system" fn NtRollbackTransaction(_transaction: u64, _wait: u8) -> Status {
    Status::INVALID_HANDLE
}
/// Wie viel Platz jemand auf einem Datenträger belegen darf
#[bridge::export]
pub extern "system" fn NtQueryQuotaInformationFile(_: nt::Values<9>) -> Status {
    Status::INVALID_DEVICE_REQUEST
}
#[bridge::export]
pub extern "system" fn NtSetQuotaInformationFile(_file: u64, _result: usize, _buffer: usize, _length: u32) -> Status {
    Status::INVALID_DEVICE_REQUEST
}
/// Innenleben eines anderen Prozesses, wie es ein Debugger sieht
#[bridge::export]
pub extern "system" fn RtlCreateQueryDebugBuffer(_size: u32, _paged: u8) -> *mut u8 {
    null_mut()
}
#[bridge::export]
pub extern "system" fn RtlDestroyQueryDebugBuffer(_buffer: *mut u8) -> Status {
    Status::SUCCESS
}
#[bridge::export]
pub extern "system" fn RtlQueryProcessDebugInformation(_process: usize, _flags: u32, _buffer: *mut u8) -> Status {
    Status::NOT_SUPPORTED
}
