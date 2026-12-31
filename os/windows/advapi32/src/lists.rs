// SPDX-License-Identifier: GPL-2.0-or-later
//! Zugriffslisten bauen, zusammenführen und als Text schreiben und lesen (SDDL, MS-DTYP 2.5.1)
use crate::security::{bytes, is_relative, part, InitializeSecurityDescriptor, IsValidSid, SetSecurityDescriptorDacl, Descriptor};
use crate::{guard::{self, Target}, *};
use alloc::string::String;
use core::{fmt::Write, ptr::{copy_nonoverlapping, null, null_mut}};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetFileType(file: u64) -> u32;
}

const INVALID_PARAMETER: u32 = 87;
const INSUFFICIENT_BUFFER: u32 = 122;
const INVALID_FLAGS: u32 = 1004;
const UNKNOWN_REVISION: u32 = 1305;
const NONE_MAPPED: u32 = 1332;
const INVALID_ACL: u32 = 1336;
const INVALID_SID: u32 = 1337;
const INVALID_DATATYPE: u32 = 1804;

const ALLOW: u8 = 0;
const DENY: u8 = 1;
const AUDIT: u8 = 2;
const LABEL: u8 = 0x11;
const INHERITED: u8 = 0x10;
const HEAD: usize = 8;

/// Kennungen mit einem Kürzel: Kürzel, Behörde, Teile
const SHORT: &[(&str, u8, &[u32])] = &[("WD", 1, &[0]), ("CO", 3, &[0]), ("CG", 3, &[1]), ("OW", 3, &[4]), ("NU", 5, &[2]), ("IU", 5, &[4]), ("SU", 5, &[6]),
    ("AN", 5, &[7]), ("ED", 5, &[9]), ("PS", 5, &[10]), ("AU", 5, &[11]), ("RC", 5, &[12]), ("SY", 5, &[18]), ("LS", 5, &[19]), ("NS", 5, &[20]), ("WR", 5, &[33]),
    ("LA", 5, &[21, 0, 0, 0, 500]), ("LG", 5, &[21, 0, 0, 0, 501]),
    ("BA", 5, &[32, 544]), ("BU", 5, &[32, 545]), ("BG", 5, &[32, 546]), ("PU", 5, &[32, 547]), ("AO", 5, &[32, 548]), ("SO", 5, &[32, 549]), ("PO", 5, &[32, 550]),
    ("BO", 5, &[32, 551]), ("RE", 5, &[32, 552]), ("RU", 5, &[32, 554]), ("RD", 5, &[32, 555]), ("NO", 5, &[32, 556]), ("MU", 5, &[32, 558]), ("LU", 5, &[32, 559]),
    ("IS", 5, &[32, 568]), ("CY", 5, &[32, 569]), ("ER", 5, &[32, 573]), ("CD", 5, &[32, 574]), ("HA", 5, &[32, 578]), ("AA", 5, &[32, 579]), ("RM", 5, &[32, 580]),
    ("AC", 15, &[2, 1]), ("LW", 16, &[4096]), ("ME", 16, &[8192]), ("MP", 16, &[8448]), ("HI", 16, &[12288]), ("SI", 16, &[16384]), ("AS", 18, &[1]), ("SS", 18, &[2])];
/// Rechte: ganze Sätze, dann einzelne Bits in aufsteigender Reihe
const SETS: &[(&str, u32)] = &[("FA", 0x1f_01ff), ("FR", 0x12_0089), ("FW", 0x12_0116), ("FX", 0x12_00a0), ("KA", 0xf_003f), ("KR", 0x2_0019), ("KW", 0x2_0006),
    ("KX", 0x2_0019)];
const BITS: &[(&str, u32)] = &[("CC", 1), ("DC", 2), ("LC", 4), ("SW", 8), ("RP", 0x10), ("WP", 0x20), ("DT", 0x40), ("LO", 0x80), ("CR", 0x100), ("SD", 0x1_0000),
    ("RC", 0x2_0000), ("WD", 0x4_0000), ("WO", 0x8_0000), ("GA", 0x1000_0000), ("GX", 0x2000_0000), ("GW", 0x4000_0000), ("GR", 0x8000_0000)];
const POLICY: &[(&str, u32)] = &[("NW", 1), ("NR", 2), ("NX", 4)];
const FLAGS: &[(&str, u32)] = &[("OI", 1), ("CI", 2), ("NP", 4), ("IO", 8), ("ID", 0x10), ("SA", 0x40), ("FA", 0x80)];
/// Merkmale einer Beschreibung: Kürzel, für die Zugriffsliste, für die andere
const CONTROL: &[(&str, u16, u16)] = &[("P", 0x1000, 0x2000), ("AR", 0x100, 0x200), ("AI", 0x400, 0x800)];
const LIST_PRESENT: u16 = 4;
const SYSTEM_PRESENT: u16 = 0x10;
const SELF_RELATIVE: u16 = 0x8000;

fn make_sid(authority: u64, parts: &[u32]) -> Vec<u8> {
    let mut sid = alloc::vec![1, parts.len() as u8];
    sid.extend(&authority.to_be_bytes()[2..]);
    parts.iter().for_each(|part| sid.extend(part.to_le_bytes()));
    sid
}
/// Zahl wie bei `strtoul`: dezimal, mit `0x` hexadezimal und, wenn `octal`, mit `0` am Anfang oktal. Zu große enden am Rand.
fn number(text: &str, octal: bool, most: u64) -> Option<u64> {
    let (digits, base) = match text.strip_prefix("0x").or(text.strip_prefix("0X")) {
        Some(rest) => (rest, 16),
        None if octal && text.len() > 1 && text.starts_with('0') => (&text[1..], 8),
        None => (text, 10),
    };
    if digits.is_empty() {
        return None;
    }
    digits.chars().try_fold(0u64, |value, c| Some(value.saturating_mul(base).saturating_add(c.to_digit(base as u32)?.into()).min(most)))
}
fn parse_sid(text: &str) -> Option<Vec<u8>> {
    if let Some((_, authority, parts)) = SHORT.iter().find(|(short, ..)| short.eq_ignore_ascii_case(text)) {
        return Some(make_sid((*authority).into(), parts));
    }
    let mut pieces = text.split('-');
    if !pieces.next()?.eq_ignore_ascii_case("S") || number(pieces.next()?, false, u64::MAX)? != 1 {
        return None;
    }
    let authority = number(pieces.next()?, false, (1 << 48) - 1)?;
    let parts = pieces.map(|piece| number(piece, false, u32::MAX.into()).map(|part| part as u32)).collect::<Option<Vec<u32>>>()?;
    (1..=15).contains(&parts.len()).then(|| make_sid(authority, &parts))
}
fn plain_sid(sid: &[u8]) -> String {
    let mut line = String::from("S-1-");
    let authority = sid[2..8].iter().fold(0u64, |value, &byte| value << 8 | u64::from(byte));
    // Ab 2^32 steht die Behörde sechzehnfach da.
    let _ = if authority >> 32 == 0 { write!(line, "{authority}") } else { write!(line, "0x{authority:012X}") };
    for part in sid[8..].chunks_exact(4) {
        let _ = write!(line, "-{}", u32::from_le_bytes([part[0], part[1], part[2], part[3]]));
    }
    line
}
fn short_sid(sid: &[u8]) -> String {
    let short = SHORT.iter().find(|(_, authority, parts)| make_sid((*authority).into(), parts) == sid);
    short.map_or_else(|| plain_sid(sid), |(short, ..)| (*short).into())
}

/// Platz, den der Aufrufer mit `LocalFree` freigibt
unsafe fn give(data: &[u8]) -> *mut u8 {
    let place = RtlAllocateHeap(client::heap(), 0, data.len().max(1));
    if !place.is_null() {
        copy_nonoverlapping(data.as_ptr(), place, data.len());
    }
    place
}
unsafe fn give_text(line: &str, text: *mut *mut u16, size: *mut u32) -> i32 {
    let units: Vec<u16> = line.encode_utf16().chain([0]).collect();
    let place = give(core::slice::from_raw_parts(units.as_ptr().cast(), 2 * units.len()));
    if place.is_null() {
        return fail(8);
    }
    text.write(place.cast());
    if !size.is_null() {
        size.write(units.len() as u32);
    }
    1
}
#[bridge::export]
pub unsafe extern "system" fn ConvertStringSidToSidW(text: *const u16, sid: *mut *mut u8) -> i32 {
    if text.is_null() || sid.is_null() {
        return fail(INVALID_PARAMETER);
    }
    let Some(found) = String::from_utf16(slice(text)).ok().and_then(|text| parse_sid(&text)) else { return fail(INVALID_SID) };
    let place = give(&found);
    if place.is_null() {
        return fail(8);
    }
    sid.write(place);
    1
}
/// Als `S-1-…`, freigeben muss es der Aufrufer mit `LocalFree`.
#[bridge::export]
pub unsafe extern "system" fn ConvertSidToStringSidW(sid: *const u8, text: *mut *mut u16) -> i32 {
    if text.is_null() || IsValidSid(sid) == 0 {
        return fail(if text.is_null() { INVALID_PARAMETER } else { INVALID_SID });
    }
    give_text(&plain_sid(bytes(sid)), text, null_mut())
}
#[bridge::export]
pub unsafe extern "system" fn ConvertSidToStringSidA(sid: *const u8, text: *mut *mut u8) -> i32 {
    let mut full = null_mut();
    if text.is_null() || ConvertSidToStringSidW(sid, &mut full) == 0 {
        return if text.is_null() { fail(INVALID_PARAMETER) } else { 0 };
    }
    // Eine SID besteht nur aus einfachen Zeichen. Der Platz reicht dann auch für die schmale Form.
    let length = slice(full).len();
    (0..=length).for_each(|i| full.cast::<u8>().add(i).write(full.add(i).read() as u8));
    text.write(full.cast());
    1
}
#[bridge::export]
pub unsafe extern "system" fn ConvertStringSidToSidA(text: *const u8, sid: *mut *mut u8) -> i32 {
    if text.is_null() {
        return fail(INVALID_PARAMETER);
    }
    let mut text = wide(text);
    text.push(0);
    ConvertStringSidToSidW(text.as_ptr(), sid)
}

/// WELL_KNOWN_SID_TYPE: Behörde und Teile. Was zu einem bestimmten Rechner gehört, fehlt.
fn known(kind: u32) -> Option<(u8, &'static [u32])> {
    Some(match kind {
        0 => (0, &[0]),
        1 => (1, &[0]),
        2 => (2, &[0]),
        3 => (3, &[0]),
        4 => (3, &[1]),
        5 => (3, &[2]),
        6 => (3, &[3]),
        7 => (5, &[]),
        8 => (5, &[1]),
        9 => (5, &[2]),
        10 => (5, &[3]),
        11 => (5, &[4]),
        12 => (5, &[6]),
        13 => (5, &[7]),
        14 => (5, &[8]),
        15 => (5, &[9]),
        16 => (5, &[10]),
        17 => (5, &[11]),
        18 => (5, &[12]),
        19 => (5, &[13]),
        20 => (5, &[14]),
        22 => (5, &[18]),
        23 => (5, &[19]),
        24 => (5, &[20]),
        25 => (5, &[32]),
        26 => (5, &[32, 544]),
        27 => (5, &[32, 545]),
        28 => (5, &[32, 546]),
        29 => (5, &[32, 547]),
        30 => (5, &[32, 548]),
        31 => (5, &[32, 549]),
        32 => (5, &[32, 550]),
        33 => (5, &[32, 551]),
        34 => (5, &[32, 552]),
        35 => (5, &[32, 554]),
        36 => (5, &[32, 555]),
        37 => (5, &[32, 556]),
        51 => (5, &[64, 10]),
        52 => (5, &[64, 21]),
        53 => (5, &[64, 14]),
        54 => (5, &[15]),
        55 => (5, &[1000]),
        56 => (5, &[32, 557]),
        57 => (5, &[32, 558]),
        58 => (5, &[32, 559]),
        59 => (5, &[32, 560]),
        60 => (5, &[32, 561]),
        61 => (5, &[32, 562]),
        62 => (5, &[32, 568]),
        63 => (5, &[17]),
        64 => (5, &[32, 569]),
        65 => (16, &[0]),
        66 => (16, &[4096]),
        67 => (16, &[8192]),
        68 => (16, &[12288]),
        69 => (16, &[16384]),
        70 => (5, &[33]),
        71 => (3, &[4]),
        74 => (5, &[22]),
        76 => (5, &[32, 573]),
        78 => (5, &[32, 574]),
        84 => (15, &[2, 1]),
        85 => (15, &[3, 1]),
        86 => (15, &[3, 2]),
        87 => (15, &[3, 3]),
        88 => (15, &[3, 4]),
        89 => (15, &[3, 5]),
        90 => (15, &[3, 6]),
        91 => (15, &[3, 7]),
        92 => (15, &[3, 9]),
        93 => (15, &[3, 8]),
        94 => (15, &[3, 10]),
        95 => (5, &[32, 575]),
        96 => (5, &[32, 576]),
        99 => (5, &[32, 578]),
        101 => (5, &[32, 579]),
        102 => (5, &[32, 580]),
        103 => (18, &[1]),
        104 => (18, &[2]),
        106 => (5, &[114]),
        108 => (15, &[3, 11]),
        109 => (15, &[3, 12]),
        111 => (5, &[32, 581]),
        _ => return None,
    })
}
#[bridge::export]
pub unsafe extern "system" fn CreateWellKnownSid(kind: u32, _domain: *const u8, sid: *mut u8, size: *mut u32) -> i32 {
    let Some((authority, parts)) = known(kind) else { return fail(INVALID_PARAMETER) };
    let found = make_sid(authority.into(), parts);
    let room = core::mem::replace(&mut *size, found.len() as u32);
    if sid.is_null() || (room as usize) < found.len() {
        return fail(INSUFFICIENT_BUFFER);
    }
    copy_nonoverlapping(found.as_ptr(), sid, found.len());
    1
}
#[bridge::export]
pub unsafe extern "system" fn IsWellKnownSid(sid: *const u8, kind: u32) -> i32 {
    known(kind).is_some_and(|(authority, parts)| IsValidSid(sid) != 0 && bytes(sid) == make_sid(authority.into(), parts)).into()
}
/// Gleich bis auf den letzten Teil?
#[bridge::export]
pub unsafe extern "system" fn EqualPrefixSid(a: *const u8, b: *const u8) -> i32 {
    let (a, b) = (bytes(a), bytes(b));
    (a.len() == b.len() && a[..a.len().max(12) - 4] == b[..b.len().max(12) - 4]).into()
}

/// Ein Eintrag einer Liste, so wie er im Speicher steht
#[derive(Clone)]
struct Ace(Vec<u8>);
impl Ace {
    fn new(kind: u8, flags: u8, mask: u32, sid: &[u8]) -> Self {
        let mut entry = alloc::vec![kind, flags];
        entry.extend((HEAD as u16 + sid.len() as u16).to_le_bytes());
        entry.extend(mask.to_le_bytes());
        entry.extend(sid);
        Ace(entry)
    }
    fn kind(&self) -> u8 {
        self.0[0]
    }
    fn flags(&self) -> u8 {
        self.0[1]
    }
    fn mask(&self) -> u32 {
        u32::from_le_bytes([self.0[4], self.0[5], self.0[6], self.0[7]])
    }
    fn set_mask(&mut self, mask: u32) {
        self.0[4..8].copy_from_slice(&mask.to_le_bytes());
    }
    fn sid(&self) -> &[u8] {
        let end = HEAD + 8 + 4 * self.0.get(HEAD + 1).map_or(0, |&count| usize::from(count));
        self.0.get(HEAD..end).unwrap_or(&[])
    }
    /// Nur diese haben Rechte und eine Kennung an den bekannten Stellen.
    fn is_simple(&self) -> bool {
        matches!(self.kind(), ALLOW | DENY | AUDIT | LABEL) && !self.sid().is_empty()
    }
}
struct Head {
    revision: u8,
    size: usize,
    count: usize,
}
unsafe fn head(list: *const u8) -> Head {
    let short = |at: usize| usize::from(list.add(at).cast::<u16>().read_unaligned());
    Head { revision: list.read(), size: short(2), count: short(4) }
}
/// Alle Einträge und wo sie enden. `None`: Die Liste ist kaputt.
unsafe fn entries(list: *const u8) -> Option<(Vec<Ace>, usize)> {
    let Head { revision, size, count } = head(list);
    if !(2..=4).contains(&revision) || size < HEAD {
        return None;
    }
    let mut at = HEAD;
    let mut all = Vec::new();
    for _ in 0..count {
        let length = if at + 4 <= size { usize::from(list.add(at + 2).cast::<u16>().read_unaligned()) } else { 0 };
        if length < 8 || length % 4 != 0 || at + length > size {
            return None;
        }
        all.push(Ace(core::slice::from_raw_parts(list.add(at), length).to_vec()));
        at += length;
    }
    Some((all, at))
}
fn build(revision: u8, all: &[Ace]) -> Vec<u8> {
    let size = HEAD + all.iter().map(|ace| ace.0.len()).sum::<usize>();
    let mut list = alloc::vec![revision, 0];
    list.extend((size as u16).to_le_bytes());
    list.extend((all.len() as u16).to_le_bytes());
    list.extend([0; 2]);
    all.iter().for_each(|ace| list.extend(&ace.0));
    list
}
/// Schreibt die Einträge zurück, wenn der Platz reicht.
unsafe fn store(list: *mut u8, revision: u8, all: &[Ace]) -> i32 {
    let (new, room) = (build(revision, all), head(list).size);
    if new.len() > room {
        return fail(1344); // ERROR_ALLOTTED_SPACE_EXCEEDED
    }
    copy_nonoverlapping(new.as_ptr(), list, new.len());
    list.add(2).cast::<u16>().write_unaligned(room as u16);
    1
}

#[bridge::export]
pub unsafe extern "system" fn InitializeAcl(list: *mut u8, size: u32, revision: u32) -> i32 {
    if size < HEAD as u32 {
        return fail(INSUFFICIENT_BUFFER);
    }
    if size > 0xffff || !(2..=4).contains(&revision) {
        return fail(INVALID_PARAMETER);
    }
    list.cast::<[u8; HEAD]>().write([revision as u8, 0, size as u8 & !3, (size >> 8) as u8, 0, 0, 0, 0]);
    1
}
#[bridge::export]
pub unsafe extern "system" fn IsValidAcl(list: *const u8) -> i32 {
    (!list.is_null() && entries(list).is_some()).into()
}
unsafe fn add(list: *mut u8, revision: u32, kind: u8, flags: u32, mask: u32, sid: *const u8) -> i32 {
    if IsValidSid(sid) == 0 {
        return fail(INVALID_SID);
    }
    if !(2..=4).contains(&revision) || head(list).revision > 4 {
        return fail(1306); // ERROR_REVISION_MISMATCH
    }
    if flags & !(0x1f | if kind == AUDIT { 0xc0 } else { 0 }) != 0 {
        return fail(INVALID_FLAGS);
    }
    let Some((mut all, _)) = entries(list) else { return fail(INVALID_ACL) };
    all.push(Ace::new(kind, flags as u8, mask, bytes(sid)));
    store(list, head(list).revision.max(revision as u8), &all)
}
#[bridge::export]
pub unsafe extern "system" fn AddAccessAllowedAce(list: *mut u8, revision: u32, mask: u32, sid: *const u8) -> i32 {
    add(list, revision, ALLOW, 0, mask, sid)
}
#[bridge::export]
pub unsafe extern "system" fn AddAccessAllowedAceEx(list: *mut u8, revision: u32, flags: u32, mask: u32, sid: *const u8) -> i32 {
    add(list, revision, ALLOW, flags, mask, sid)
}
#[bridge::export]
pub unsafe extern "system" fn AddAccessDeniedAce(list: *mut u8, revision: u32, mask: u32, sid: *const u8) -> i32 {
    add(list, revision, DENY, 0, mask, sid)
}
#[bridge::export]
pub unsafe extern "system" fn AddAccessDeniedAceEx(list: *mut u8, revision: u32, flags: u32, mask: u32, sid: *const u8) -> i32 {
    add(list, revision, DENY, flags, mask, sid)
}
pub unsafe fn add_audit(list: *mut u8, revision: u32, flags: u32, mask: u32, sid: *const u8) -> i32 {
    add(list, revision, AUDIT, flags, mask, sid)
}
/// Eine Stufe der Integrität
#[bridge::export]
pub unsafe extern "system" fn AddMandatoryAce(list: *mut u8, revision: u32, flags: u32, policy: u32, sid: *const u8) -> i32 {
    if IsValidSid(sid) == 0 || bytes(sid)[2..8] != [0, 0, 0, 0, 0, 16] || policy & !7 != 0 {
        return fail(INVALID_PARAMETER);
    }
    add(list, revision, LABEL, flags, policy, sid)
}
/// Fertige Einträge an eine Stelle, hinter der letzten ans Ende
#[bridge::export]
pub unsafe extern "system" fn AddAce(list: *mut u8, revision: u32, at: u32, new: *const u8, size: u32) -> i32 {
    let Some((mut all, _)) = entries(list) else { return fail(INVALID_PARAMETER) };
    if !(2..=4).contains(&revision) || new.is_null() {
        return fail(INVALID_PARAMETER);
    }
    let mut rest = core::slice::from_raw_parts(new, size as usize);
    let mut place = (at as usize).min(all.len());
    while !rest.is_empty() {
        let length = if rest.len() < 8 { 0 } else { usize::from(u16::from_le_bytes([rest[2], rest[3]])) };
        if length < 8 || length % 4 != 0 || length > rest.len() {
            return fail(INVALID_PARAMETER);
        }
        all.insert(place, Ace(rest[..length].to_vec()));
        place += 1;
        rest = &rest[length..];
    }
    store(list, head(list).revision.max(revision as u8), &all)
}
#[bridge::export]
pub unsafe extern "system" fn DeleteAce(list: *mut u8, at: u32) -> i32 {
    let Some((mut all, _)) = entries(list).filter(|(all, _)| (at as usize) < all.len()) else { return fail(INVALID_PARAMETER) };
    all.remove(at as usize);
    store(list, head(list).revision, &all)
}
#[bridge::export]
pub unsafe extern "system" fn GetAce(list: *const u8, at: u32, entry: *mut *const u8) -> i32 {
    let Some((all, _)) = entries(list).filter(|(all, _)| (at as usize) < all.len()) else { return fail(INVALID_PARAMETER) };
    entry.write(list.add(HEAD + all[..at as usize].iter().map(|ace| ace.0.len()).sum::<usize>()));
    1
}
/// Wo Platz für den nächsten Eintrag wäre
#[bridge::export]
pub unsafe extern "system" fn FindFirstFreeAce(list: *const u8, entry: *mut *const u8) -> i32 {
    let Some((_, end)) = entries(list) else { return fail(INVALID_ACL) };
    entry.write(if end < head(list).size { list.add(end) } else { null() });
    1
}
#[bridge::export]
pub unsafe extern "system" fn GetAclInformation(list: *const u8, info: *mut u32, size: u32, class: u32) -> i32 {
    let Some((all, end)) = entries(list) else { return fail(INVALID_PARAMETER) };
    let head = head(list);
    match class {
        1 if size >= 4 => info.write(head.revision.into()),
        2 if size >= 12 => info.cast::<[u32; 3]>().write([all.len() as u32, end as u32, (head.size - end) as u32]),
        1 | 2 => return fail(INSUFFICIENT_BUFFER),
        _ => return fail(INVALID_PARAMETER),
    }
    1
}

/// EXPLICIT_ACCESS_W mit TRUSTEE_W darin
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Entry {
    mask: u32,
    mode: u32,
    flags: u32,
    multiple: nt::Word,
    operation: u32,
    form: u32,
    kind: u32,
    who: *const u8,
}
impl Entry {
    /// Der Text auf „A“, wenn dort keine Kennung steht
    pub fn name(&self) -> Option<*const u8> {
        (self.form == 1 && !self.who.is_null()).then_some(self.who)
    }
    pub fn rename(&mut self, name: *const u16) {
        self.who = name.cast();
    }
}
const GRANT: u32 = 1;
const SET: u32 = 2;
const REFUSE: u32 = 3;
const REVOKE: u32 = 4;
/// Neue Verbote kommen nach vorn, neue Erlaubnisse vor die alten. Stand schon vorher ein Verbot hinter einer Erlaubnis, kommen sie wie bei
/// Windows hinter alle. Geerbtes steht zuletzt und bleibt, wie es ist, und umgeordnet wird nichts.
#[bridge::export]
pub unsafe extern "system" fn SetEntriesInAclW(count: u32, list: *const Entry, old: *const u8, new: *mut *mut u8) -> u32 {
    let mut before = match old.is_null() {
        true => Vec::new(),
        false => match entries(old) {
            Some((all, _)) => all,
            None => return INVALID_ACL,
        },
    };
    let mut added: Vec<Ace> = Vec::new();
    let inherited = |ace: &Ace| ace.flags() & INHERITED != 0;
    let denies = |ace: &&Ace| ace.kind() == DENY;
    let ordered = before.iter().filter(|ace| !inherited(ace)).skip_while(denies).all(|ace| ace.kind() != DENY);
    for entry in (0..count as usize).map(|at| list.add(at).read()) {
        if entry.multiple != 0 || entry.operation != 0 {
            return 50;
        }
        let named;
        let sid = match entry.form {
            0 if IsValidSid(entry.who) != 0 => bytes(entry.who),
            0 => return INVALID_SID,
            // Ein Name
            1 if !entry.who.is_null() => {
                named = account::trustee_sid(slice(entry.who.cast()));
                match &named {
                    Some(sid) => sid,
                    None => return NONE_MAPPED,
                }
            }
            _ => return INVALID_PARAMETER,
        };
        if !(GRANT..=REVOKE).contains(&entry.mode) || entry.flags & !0x1f != 0 {
            return INVALID_PARAMETER;
        }
        let own = |ace: &Ace| ace.is_simple() && ace.flags() & INHERITED == 0 && ace.sid() == sid;
        let kind = if entry.mode == REFUSE { DENY } else { ALLOW };
        match entry.mode {
            SET => before.retain(|ace| !own(ace)),
            REVOKE => before.retain(|ace| !own(ace) || ace.kind() != ALLOW),
            GRANT => {
                for ace in before.iter_mut().filter(|ace| own(ace) && ace.kind() == DENY && u32::from(ace.flags()) == entry.flags) {
                    ace.set_mask(ace.mask() & !entry.mask);
                }
                before.retain(|ace| !own(ace) || ace.kind() != DENY || ace.mask() != 0);
            }
            _ => {}
        }
        if entry.mode == REVOKE {
            continue;
        }
        match before.iter_mut().rfind(|ace| entry.mode != SET && own(ace) && ace.kind() == kind && u32::from(ace.flags()) == entry.flags) {
            Some(ace) => ace.set_mask(ace.mask() | entry.mask),
            None => added.push(Ace::new(kind, entry.flags as u8, entry.mask, sid)),
        }
    }
    let mut all: Vec<Ace> = added.iter().filter(denies).cloned().collect();
    let first = all.len();
    all.extend(before.iter().filter(|ace| !inherited(ace)).cloned());
    let place = if ordered { first + all[first..].iter().take_while(denies).count() } else { all.len() };
    all.splice(place..place, added.iter().filter(|ace| !denies(ace)).cloned());
    all.extend(before.iter().filter(|ace| inherited(ace)).cloned());
    let data = build(2, &all);
    if data.len() > 0xffff {
        return INVALID_ACL;
    }
    let place = give(&data);
    if place.is_null() {
        return 8;
    }
    new.write(place);
    0
}
/// Kennung eines Kontos, das als Kennung oder mit Namen angegeben ist
unsafe fn trustee(multiple: nt::Word, operation: u32, form: u32, who: *const u8) -> Result<Vec<u8>, u32> {
    match form {
        _ if multiple != 0 || operation != 0 => Err(50),
        0 if IsValidSid(who) != 0 => Ok(bytes(who).to_vec()),
        0 => Err(INVALID_SID),
        1 if !who.is_null() => account::trustee_sid(slice(who.cast())).ok_or(NONE_MAPPED),
        _ => Err(INVALID_PARAMETER),
    }
}
/// Eine neue Beschreibung, auf Wunsch aus einer alten. Beide Listen sind danach immer da, und ohne Einträge und ohne alte Liste darf jeder alles.
#[bridge::export]
pub unsafe extern "system" fn BuildSecurityDescriptorW(owner: *const Trustee, group: *const Trustee, count: u32, list: *const Entry, audit_count: u32,
    audits: *const Entry, old: *const Descriptor, size: *mut u32, new: *mut *mut u8) -> u32 {
    let [old_owner, old_group, old_system, old_access] = if old.is_null() { [&[][..]; 4] } else { all_parts(old) };
    let mut sids = [old_owner.to_vec(), old_group.to_vec()];
    for (place, who) in sids.iter_mut().zip([owner, group]) {
        if let Some(who) = who.as_ref() {
            match trustee(who.multiple, who.operation, who.form, who.who) {
                Ok(sid) => *place = sid,
                Err(error) => return error,
            }
        }
    }
    let mut access = old_access.to_vec();
    if count != 0 {
        let mut merged = null_mut();
        let error = SetEntriesInAclW(count, list, if access.is_empty() { null() } else { access.as_ptr() }, &mut merged);
        if error != 0 {
            return error;
        }
        access = core::slice::from_raw_parts(merged, head(merged).size).to_vec();
        RtlFreeHeap(client::heap(), 0, merged);
    }
    let mut system = old_system.to_vec();
    if audit_count != 0 {
        let mut all = Vec::new();
        for entry in (0..audit_count as usize).map(|at| audits.add(at).read()) {
            // Erfolge oder Fehlschläge mitschreiben
            let when = match entry.mode {
                5 => 0x40,
                6 => 0x80,
                _ => return INVALID_PARAMETER,
            };
            match trustee(entry.multiple, entry.operation, entry.form, entry.who) {
                Ok(sid) => all.push(Ace::new(AUDIT, entry.flags as u8 & 0x1f | when, entry.mask, &sid)),
                Err(error) => return error,
            }
        }
        if !system.is_empty() {
            match entries(system.as_ptr()) {
                Some((before, _)) => all.extend(before),
                None => return INVALID_ACL,
            }
        }
        system = build(2, &all);
    }
    if access.len().max(system.len()) > 0xffff {
        return INVALID_ACL;
    }
    let data = flat(LIST_PRESENT | SYSTEM_PRESENT, &sids[0], &sids[1], &system, &access);
    let place = give(&data);
    if place.is_null() {
        return 8;
    }
    size.write(data.len() as u32);
    new.write(place);
    0
}
/// Alles, was nicht geerbt ist. Die Kennungen stehen hinter den Einträgen im selben Stück Speicher.
#[bridge::export]
pub unsafe extern "system" fn GetExplicitEntriesFromAclW(list: *const u8, count: *mut u32, found: *mut *mut Entry) -> u32 {
    let Some((mut all, _)) = entries(list) else { return INVALID_ACL };
    all.retain(|ace| ace.is_simple() && ace.kind() <= DENY && ace.flags() & INHERITED == 0);
    let start = all.len() * size_of::<Entry>();
    let place = RtlAllocateHeap(client::heap(), 0, (start + all.iter().map(|ace| ace.sid().len()).sum::<usize>()).max(1));
    if place.is_null() {
        return 8;
    }
    let mut at = place.add(start);
    for (i, ace) in all.iter().enumerate() {
        let sid = ace.sid();
        copy_nonoverlapping(sid.as_ptr(), at, sid.len());
        place.cast::<Entry>().add(i).write(Entry { mask: ace.mask(), mode: if ace.kind() == DENY { REFUSE } else { GRANT }, flags: ace.flags().into(), multiple: 0,
            operation: 0, form: 0, kind: 0, who: at });
        at = at.add(sid.len());
    }
    count.write(all.len() as u32);
    found.write(place.cast());
    0
}

/// Buchstabenpaare zu Bits. `None`: eines gibt es nicht.
fn letters(text: &str, tables: &[&[(&str, u32)]]) -> Option<u32> {
    if !text.is_ascii() || text.len() % 2 != 0 {
        return None;
    }
    (0..text.len() / 2).try_fold(0, |all, at| {
        let pair = &text[2 * at..2 * at + 2];
        tables.iter().flat_map(|table| table.iter()).find(|(name, _)| *name == pair).map(|(_, bits)| all | bits)
    })
}
fn parse_mask(text: &str, label: bool) -> Option<u32> {
    if text.is_empty() {
        return Some(0);
    }
    if let Some(rest) = text.strip_prefix('-') {
        return number(rest, true, u32::MAX.into()).map(|value| (value as u32).wrapping_neg());
    }
    match number(text, true, u32::MAX.into()) {
        Some(value) => Some(value as u32),
        None if label => letters(text, &[POLICY]),
        None => letters(text, &[SETS, BITS]),
    }
}
fn show_bits(bits: u32, table: &[(&str, u32)]) -> Option<String> {
    let known = table.iter().fold(0, |all, (_, bit)| all | bit);
    (bits & !known == 0).then(|| table.iter().filter(|(_, bit)| bits & bit != 0).map(|(name, _)| *name).collect())
}
fn show_mask(mask: u32, label: bool) -> String {
    let set = SETS.iter().find(|(_, bits)| *bits == mask && !label).map(|(name, _)| (*name).into());
    set.or_else(|| show_bits(mask, if label { POLICY } else { BITS })).unwrap_or_else(|| alloc::format!("{mask:#x}"))
}
/// `(Art;Merkmale;Rechte;;;Kennung)`
fn parse_ace(text: &str, system: bool) -> Result<Ace, u32> {
    let mut fields = [""; 6];
    let mut count = 0;
    for field in text.split(';') {
        *fields.get_mut(count).ok_or(INVALID_PARAMETER)? = field.trim_matches(' ');
        count += 1;
    }
    if count != 6 {
        return Err(INVALID_PARAMETER);
    }
    let [kind, flags, mask, object, inherited, sid] = fields;
    let kind = match (kind, system) {
        ("A", false) => ALLOW,
        ("D", false) => DENY,
        ("AU", true) => AUDIT,
        ("ML", true) => LABEL,
        _ => return Err(INVALID_DATATYPE),
    };
    let flags = letters(flags, &[FLAGS]).filter(|flags| flags & 0xc0 == 0 || kind == AUDIT).ok_or(INVALID_FLAGS)?;
    let mask = parse_mask(mask, kind == LABEL).ok_or(INVALID_ACL)?;
    if !object.is_empty() || !inherited.is_empty() {
        return Err(INVALID_ACL);
    }
    Ok(Ace::new(kind, flags as u8, mask, &parse_sid(sid).ok_or(INVALID_SID)?))
}
/// Merkmale und Liste. `None` als Liste: jeder darf alles. Dazu, was dahinter noch kommt.
fn parse_list(text: &str, system: bool) -> Result<(u16, Option<Vec<u8>>, &str), u32> {
    let (mut control, mut rest) = (0, text);
    loop {
        rest = rest.trim_start_matches(' ');
        if let Some(after) = rest.strip_prefix("NO_ACCESS_CONTROL") {
            return Ok((control, None, after));
        }
        let Some((name, access, other)) = CONTROL.iter().rev().find(|(name, ..)| rest.starts_with(name)) else { break };
        control |= if system { other } else { access };
        rest = &rest[name.len()..];
    }
    let mut all = Vec::new();
    while let Some(after) = rest.strip_prefix('(') {
        let end = after.find(')').ok_or(INVALID_ACL)?;
        all.push(parse_ace(&after[..end], system)?);
        rest = after[end + 1..].trim_start_matches(' ');
    }
    let list = build(2, &all);
    if list.len() > 0xffff { Err(INVALID_ACL) } else { Ok((control, Some(list), rest)) }
}
/// Eine zusammenhängende Beschreibung. Die Reihenfolge der Teile ist die von Windows.
fn flat(control: u16, owner: &[u8], group: &[u8], system: &[u8], access: &[u8]) -> Vec<u8> {
    let mut all = alloc::vec![1u8, 0];
    all.extend((control | SELF_RELATIVE).to_le_bytes());
    all.resize(20, 0);
    for (at, data) in [(12, system), (16, access), (4, owner), (8, group)] {
        if !data.is_empty() {
            let place = (all.len() as u32).to_le_bytes();
            all[at..at + 4].copy_from_slice(&place);
            all.extend(data);
        }
    }
    all
}
fn parse(text: &str) -> Result<Vec<u8>, u32> {
    let (mut control, mut sids, mut lists) = (0, [Vec::new(), Vec::new()], [Vec::new(), Vec::new()]);
    let mut rest = text.trim_start_matches(' ');
    while !rest.is_empty() {
        let (letter, after) = rest.split_once(':').ok_or(INVALID_PARAMETER)?;
        let after = after.trim_start_matches(' ');
        rest = match letter.trim_matches(' ') {
            which @ ("O" | "G") => {
                // Die Kennung geht bis zum Buchstaben vor dem nächsten Doppelpunkt.
                let end = after.find(':').map_or(after.len(), |at| after[..at].trim_end_matches(' ').len().saturating_sub(1));
                let sid = after[..end].trim_matches(' ');
                sids[usize::from(which == "G")] = parse_sid(sid).ok_or(if sid.is_empty() { NONE_MAPPED } else { INVALID_SID })?;
                &after[end..]
            }
            which @ ("D" | "S") => {
                let system = which == "S";
                let (more, list, after) = parse_list(after, system)?;
                control |= more | if system { SYSTEM_PRESENT } else { LIST_PRESENT };
                lists[usize::from(system)] = list.unwrap_or_default();
                after
            }
            _ => return Err(INVALID_PARAMETER),
        }.trim_start_matches(' ');
    }
    Ok(flat(control, &sids[0], &sids[1], &lists[1], &lists[0]))
}
#[bridge::export]
pub unsafe extern "system" fn ConvertStringSecurityDescriptorToSecurityDescriptorW(text: *const u16, revision: u32, descriptor: *mut *mut u8,
    size: *mut u32) -> i32 {
    if text.is_null() || descriptor.is_null() {
        return fail(INVALID_PARAMETER);
    }
    if revision != 1 {
        return fail(UNKNOWN_REVISION);
    }
    let Ok(text) = String::from_utf16(slice(text)) else { return fail(INVALID_PARAMETER) };
    match parse(&text) {
        Err(error) => fail(error),
        Ok(data) => {
            let place = give(&data);
            if place.is_null() {
                return fail(8);
            }
            descriptor.write(place);
            if !size.is_null() {
                size.write(data.len() as u32);
            }
            1
        }
    }
}
#[bridge::export]
pub unsafe extern "system" fn ConvertStringSecurityDescriptorToSecurityDescriptorA(text: *const u8, revision: u32, descriptor: *mut *mut u8,
    size: *mut u32) -> i32 {
    if text.is_null() {
        return fail(INVALID_PARAMETER);
    }
    let mut text = wide(text);
    text.push(0);
    ConvertStringSecurityDescriptorToSecurityDescriptorW(text.as_ptr(), revision, descriptor, size)
}

const OWNER: u32 = 1;
const GROUP: u32 = 2;
const ACCESS: u32 = 4;
const AUDITS: u32 = 8;
const LABELS: u32 = 0x10;
unsafe fn show_list(line: &mut String, control: u16, list: *const u8, wanted: impl Fn(&Ace) -> bool, system: bool) -> Result<(), u32> {
    for (name, access, other) in CONTROL {
        if control & if system { other } else { access } != 0 {
            line.push_str(name);
        }
    }
    if list.is_null() {
        line.push_str("NO_ACCESS_CONTROL");
        return Ok(());
    }
    for ace in entries(list).ok_or(INVALID_ACL)?.0.iter().filter(|ace| wanted(ace)) {
        if !ace.is_simple() {
            return Err(INVALID_ACL);
        }
        let kind = match ace.kind() {
            ALLOW => "A",
            DENY => "D",
            AUDIT => "AU",
            _ => "ML",
        };
        let flags = show_bits(ace.flags().into(), FLAGS).ok_or(INVALID_ACL)?;
        let _ = write!(line, "({kind};{flags};{};;;{})", show_mask(ace.mask(), ace.kind() == LABEL), short_sid(ace.sid()));
    }
    Ok(())
}
unsafe fn show(descriptor: *const Descriptor, parts: u32) -> Result<String, u32> {
    let (mut line, control) = (String::new(), control_of(descriptor));
    for (wanted, name, index) in [(OWNER, "O:", 0), (GROUP, "G:", 1)] {
        let sid = part(descriptor, index);
        if parts & wanted != 0 && !sid.is_null() {
            line.push_str(name);
            line.push_str(&short_sid(bytes(sid)));
        }
    }
    if parts & ACCESS != 0 && control & LIST_PRESENT != 0 {
        line.push_str("D:");
        show_list(&mut line, control, part(descriptor, 3), |_| true, false)?;
    }
    if parts & (AUDITS | LABELS) != 0 && control & SYSTEM_PRESENT != 0 {
        line.push_str("S:");
        show_list(&mut line, control, part(descriptor, 2), |ace| parts & if ace.kind() == LABEL { LABELS } else { AUDITS } != 0, true)?;
    }
    Ok(line)
}
unsafe fn control_of(descriptor: *const Descriptor) -> u16 {
    descriptor.cast::<u16>().add(1).read_unaligned()
}
#[bridge::export]
pub unsafe extern "system" fn ConvertSecurityDescriptorToStringSecurityDescriptorW(descriptor: *const Descriptor, revision: u32, parts: u32,
    text: *mut *mut u16, size: *mut u32) -> i32 {
    if descriptor.is_null() || text.is_null() {
        return fail(INVALID_PARAMETER);
    }
    if revision != 1 {
        return fail(UNKNOWN_REVISION);
    }
    match show(descriptor, parts) {
        Ok(line) => give_text(&line, text, size),
        Err(error) => fail(error),
    }
}
#[bridge::export]
pub unsafe extern "system" fn GetSecurityDescriptorSacl(descriptor: *const Descriptor, present: *mut i32, list: *mut *const u8, default: *mut i32) -> i32 {
    let has = control_of(descriptor) & SYSTEM_PRESENT != 0;
    present.write(has.into());
    if has {
        list.write(part(descriptor, 2));
        default.write((control_of(descriptor) & 0x20 != 0).into());
    }
    1
}
#[bridge::export]
pub unsafe extern "system" fn SetSecurityDescriptorSacl(descriptor: *mut Descriptor, present: i32, list: *const u8, default: i32) -> i32 {
    if is_relative(descriptor) {
        return fail(1338);
    }
    let bits = if present == 0 { 0 } else { SYSTEM_PRESENT | if default != 0 { 0x20 } else { 0 } };
    descriptor.cast::<u16>().add(1).write(control_of(descriptor) & !0x30 | bits);
    descriptor.cast::<*const u8>().add(3).write(if present != 0 { list } else { null() });
    1
}
#[bridge::export]
pub unsafe extern "system" fn GetSecurityDescriptorControl(descriptor: *const Descriptor, control: *mut u16, revision: *mut u32) -> i32 {
    revision.write(descriptor.cast::<u8>().read().into());
    control.write(control_of(descriptor));
    1
}
#[bridge::export]
pub unsafe extern "system" fn SetSecurityDescriptorControl(descriptor: *mut Descriptor, which: u16, bits: u16) -> i32 {
    // Nur, was mit dem Vererben zu tun hat
    if which & !0x3f00 != 0 || bits & !which != 0 {
        return fail(INVALID_PARAMETER);
    }
    descriptor.cast::<u16>().add(1).write_unaligned(control_of(descriptor) & !which | bits);
    1
}
/// Die Bytes der vier Teile, was fehlt, ist leer
unsafe fn all_parts(descriptor: *const Descriptor) -> [&'static [u8]; 4] {
    [0, 1, 2, 3].map(|index| match part(descriptor, index) {
        place if place.is_null() => &[][..],
        place if index < 2 => bytes(place),
        place => core::slice::from_raw_parts(place, head(place).size),
    })
}
/// Eine Beschreibung am Stück, nur mit den Teilen aus `parts`
pub unsafe fn chosen(from: *const Descriptor, parts: u32) -> Vec<u8> {
    let [owner, group, system, access] = all_parts(from);
    let mut control = control_of(from);
    let mut keep = |wanted: u32, bits: u16, data: &'static [u8]| -> &'static [u8] {
        if parts & wanted != 0 {
            return data;
        }
        control &= !bits;
        &[]
    };
    // Zu jedem Teil gehört, ob es ihn gibt, ob er üblich ist, und bei Listen, ob sie erben.
    let owner = keep(OWNER, 1, owner);
    let group = keep(GROUP, 2, group);
    let access = keep(ACCESS, 0x150c, access);
    let system = keep(AUDITS | LABELS, 0x2a30, system);
    flat(control, owner, group, system, access)
}
#[bridge::export]
pub unsafe extern "system" fn MakeSelfRelativeSD(from: *const Descriptor, to: *mut u8, size: *mut u32) -> i32 {
    if is_relative(from) {
        return fail(1361); // ERROR_BAD_DESCRIPTOR_FORMAT
    }
    let [owner, group, system, access] = all_parts(from);
    let data = flat(control_of(from), owner, group, system, access);
    let room = core::mem::replace(&mut *size, data.len() as u32);
    if (room as usize) < data.len() || to.is_null() {
        return fail(INSUFFICIENT_BUFFER);
    }
    copy_nonoverlapping(data.as_ptr(), to, data.len());
    1
}
#[bridge::export]
pub unsafe extern "system" fn MakeAbsoluteSD(from: *const Descriptor, to: *mut Descriptor, size: *mut u32, access: *mut u8, access_size: *mut u32,
    system: *mut u8, system_size: *mut u32, owner: *mut u8, owner_size: *mut u32, group: *mut u8, group_size: *mut u32) -> i32 {
    if !is_relative(from) {
        return fail(1361);
    }
    let parts = all_parts(from);
    let places = [(owner, owner_size), (group, group_size), (system, system_size), (access, access_size)];
    let mut fits = core::mem::replace(&mut *size, ABSOLUTE) >= ABSOLUTE && !to.is_null();
    for (data, (place, size)) in parts.iter().zip(places) {
        let room = core::mem::replace(&mut *size, data.len() as u32);
        fits &= room as usize >= data.len() && (data.is_empty() || !place.is_null());
    }
    if !fits {
        return fail(INSUFFICIENT_BUFFER);
    }
    InitializeSecurityDescriptor(to, 1);
    to.cast::<u16>().add(1).write(control_of(from) & !SELF_RELATIVE);
    for (index, (data, (place, _))) in parts.iter().zip(places).enumerate() {
        if !data.is_empty() {
            copy_nonoverlapping(data.as_ptr(), place, data.len());
            to.cast::<*const u8>().add(1 + index).write(place);
        }
    }
    1
}
/// Länge eines SECURITY_DESCRIPTOR mit Zeigern
const ABSOLUTE: u32 = 5 * size_of::<nt::Word>() as u32;
/// Übersetzt die allgemeinen Rechte in die einer Art von Objekten.
#[bridge::export]
pub unsafe extern "system" fn MapGenericMask(mask: *mut u32, mapping: *const [u32; 4]) {
    let old = mask.read();
    let general = [0x8000_0000, 0x4000_0000, 0x2000_0000, 0x1000_0000];
    let own = general.iter().zip(*mapping).filter(|(bit, _)| old & **bit != 0).fold(0, |all, (_, own)| all | own);
    mask.write(old & 0xfff_ffff | own);
}
#[bridge::export]
pub extern "system" fn AreAllAccessesGranted(granted: u32, wanted: u32) -> i32 {
    (granted & wanted == wanted).into()
}
#[bridge::export]
pub extern "system" fn AreAnyAccessesGranted(granted: u32, wanted: u32) -> i32 {
    (granted & wanted != 0).into()
}

/// SE_OBJECT_TYPE: Dateien und alles, was ein Handle hat
const FILE_OBJECT: u32 = 1;
const KERNEL_OBJECT: u32 = 6;
/// Besitzer, Gruppe, Zugriffsliste, andere Liste und das Ganze. Die Zeiger zeigen in das Ganze, das der Aufrufer freigibt.
#[bridge::export]
pub unsafe extern "system" fn GetSecurityInfo(handle: u64, kind: u32, parts: u32, owner: *mut *const u8, group: *mut *const u8, access: *mut *const u8,
    system: *mut *const u8, whole: *mut *mut u8) -> u32 {
    if kind == REGISTRY_KEY {
        return of_key(&Target::Handle(handle), parts, [owner, group, system, access], whole);
    }
    if !matches!(kind, FILE_OBJECT | KERNEL_OBJECT | WINDOW_OBJECT) {
        return 50;
    }
    if parts & AUDITS != 0 {
        return 1314; // Dafür braucht man ein Privileg, das hier niemand hat.
    }
    // Die Liste einer Pipe gibt es wie bei Windows nur, wenn man sie als Objekt des Kernels anspricht.
    const PIPE: u32 = 3;
    if kind == FILE_OBJECT && parts & ACCESS != 0 && GetFileType(handle) == PIPE {
        return 87;
    }
    let mut needed = 0;
    let status = NtQuerySecurityObject(handle, parts, null_mut(), 0, &mut needed);
    if needed == 0 {
        return RtlNtStatusToDosError(status);
    }
    let place = RtlAllocateHeap(client::heap(), 0, needed as usize);
    if place.is_null() {
        return 8;
    }
    let status = NtQuerySecurityObject(handle, parts, place, needed, &mut needed);
    if status != Status::SUCCESS {
        RtlFreeHeap(client::heap(), 0, place);
        return RtlNtStatusToDosError(status);
    }
    for (wanted, target, index) in [(OWNER, owner, 0), (GROUP, group, 1), (LABELS, system, 2), (ACCESS, access, 3)] {
        if parts & wanted != 0 && !target.is_null() {
            target.write(part(place.cast(), index));
        }
    }
    if whole.is_null() { RtlFreeHeap(client::heap(), 0, place); } else { whole.write(place) }
    0
}
/// Merkmale „nicht erben“ und „wieder erben“. Geerbte Einträge schreibt NyuOS nie fort, eine eigene Liste gilt deshalb immer allein.
const INHERITANCE: u32 = 0xe000_0000;
#[bridge::export]
pub unsafe extern "system" fn SetSecurityInfo(handle: u64, kind: u32, parts: u32, owner: *const u8, group: *const u8, access: *const u8, system: *const u8) -> u32 {
    if kind == REGISTRY_KEY {
        return guard::write(&Target::Handle(handle), parts, owner, group, access).err().unwrap_or(0);
    }
    // An Stationen und Desktops lässt sich nur die Schutzstufe ändern.
    if !matches!(kind, FILE_OBJECT | KERNEL_OBJECT) && !(kind == WINDOW_OBJECT && parts == LABELS) {
        return 50;
    }
    if parts & !INHERITANCE & !(OWNER | GROUP | ACCESS | LABELS) != 0 {
        return if parts & AUDITS != 0 { 1314 } else { 50 };
    }
    // Bei der Schutzstufe sieht Windows erst nach, was da ist, und scheitert, wenn das Handle das nicht erlaubt.
    if kind == FILE_OBJECT && parts & LABELS != 0 {
        let status = NtQuerySecurityObject(handle, parts & !INHERITANCE, null_mut(), 0, &mut 0);
        if status == Status::ACCESS_DENIED {
            return RtlNtStatusToDosError(status);
        }
    }
    let mut head = [0u64; 5];
    let descriptor = head.as_mut_ptr().cast::<Descriptor>();
    InitializeSecurityDescriptor(descriptor, 1);
    security::SetSecurityDescriptorOwner(descriptor, owner, 0);
    security::SetSecurityDescriptorGroup(descriptor, group, 0);
    SetSecurityDescriptorDacl(descriptor, i32::from(parts & ACCESS != 0), access, 0);
    SetSecurityDescriptorSacl(descriptor, i32::from(parts & LABELS != 0), system, 0);
    RtlNtStatusToDosError(NtSetSecurityObject(handle, parts & !INHERITANCE, client::for_kernel(descriptor as u64, &mut [0; 5]) as *const u8))
}
const REGISTRY_KEY: u32 = 4;
const WINDOW_OBJECT: u32 = 7;
/// Ein Schlüssel mit seinem Namen. Die Arten 12 und 13 meinen ausdrücklich die Sicht für 32 und 64 Bit.
fn key_name(name: *const u16, kind: u32) -> Option<Target> {
    let view = match kind {
        REGISTRY_KEY => 0,
        12 => 0x200,
        13 => 0x100,
        _ => return None,
    };
    Some(Target::Name(name, view))
}
unsafe fn of_key(target: &Target, parts: u32, wanted: [*mut *const u8; 4], whole: *mut *mut u8) -> u32 {
    let found = match guard::read(target, parts) {
        Ok(found) => found,
        Err(error) => return error,
    };
    let place = RtlAllocateHeap(client::heap(), 0, found.len());
    if place.is_null() {
        return 8;
    }
    copy_nonoverlapping(found.as_ptr(), place, found.len());
    for (index, target) in wanted.into_iter().enumerate().filter(|(index, target)| !target.is_null() && parts & [OWNER, GROUP, LABELS, ACCESS][*index] != 0) {
        target.write(part(place.cast(), index));
    }
    if whole.is_null() { RtlFreeHeap(client::heap(), 0, place); } else { whole.write(place) }
    0
}
unsafe fn with_file(name: *const u16, kind: u32, access: u32, work: impl FnOnce(u64) -> u32) -> u32 {
    if kind != FILE_OBJECT {
        return 50;
    }
    let Some(file) = security::open(name, access) else { return client::last_error() };
    let error = work(file);
    client::kernel32::CloseHandle(file);
    error
}
#[bridge::export]
pub unsafe extern "system" fn GetNamedSecurityInfoW(name: *const u16, kind: u32, parts: u32, owner: *mut *const u8, group: *mut *const u8,
    access: *mut *const u8, system: *mut *const u8, whole: *mut *mut u8) -> u32 {
    if let Some(key) = key_name(name, kind) {
        return of_key(&key, parts, [owner, group, system, access], whole);
    }
    with_file(name, kind, 0x2_0000, |file| GetSecurityInfo(file, kind, parts, owner, group, access, system, whole))
}
#[bridge::export]
pub unsafe extern "system" fn SetNamedSecurityInfoW(name: *const u16, kind: u32, parts: u32, owner: *const u8, group: *const u8, access: *const u8,
    system: *const u8) -> u32 {
    if let Some(key) = key_name(name, kind) {
        return guard::write(&key, parts, owner, group, access).err().unwrap_or(0);
    }
    let rights = if parts & LABELS != 0 { 0xa_0000 } else if parts & (OWNER | GROUP) != 0 { 0x8_0000 } else { 0 } | if parts & ACCESS != 0 { 0x4_0000 } else { 0 };
    with_file(name, kind, rights, |file| SetSecurityInfo(file, kind, parts, owner, group, access, system))
}
#[bridge::export]
pub unsafe extern "system" fn GetKernelObjectSecurity(handle: u64, parts: u32, descriptor: *mut u8, length: u32, needed: *mut u32) -> i32 {
    if parts & AUDITS != 0 {
        return fail(1314);
    }
    done(NtQuerySecurityObject(handle, parts, descriptor, length, needed))
}
#[bridge::export]
pub unsafe extern "system" fn SetKernelObjectSecurity(handle: u64, parts: u32, descriptor: *const u8) -> i32 {
    if parts & AUDITS != 0 {
        return fail(1314);
    }
    done(NtSetSecurityObject(handle, parts & !INHERITANCE, client::for_kernel(descriptor as u64, &mut [0; 5]) as *const u8))
}
#[bridge::export]
pub unsafe extern "system" fn BuildExplicitAccessWithNameW(entry: *mut Entry, name: *const u16, mask: u32, mode: u32, flags: u32) {
    entry.write(Entry { mask, mode, flags, multiple: 0, operation: 0, form: 1, kind: 0, who: name.cast() });
}
/// TRUSTEE: die zweite Hälfte von `Entry`
#[repr(C)]
pub struct Trustee {
    multiple: nt::Word,
    operation: u32,
    form: u32,
    kind: u32,
    who: *const u8,
}
#[bridge::export]
pub unsafe extern "system" fn BuildTrusteeWithSidW(trustee: *mut Trustee, sid: *const u8) {
    trustee.write(Trustee { multiple: 0, operation: 0, form: 0, kind: 0, who: sid });
}
#[bridge::export]
pub unsafe extern "system" fn BuildTrusteeWithNameW(trustee: *mut Trustee, name: *const u16) {
    trustee.write(Trustee { multiple: 0, operation: 0, form: 1, kind: 0, who: name.cast() });
}
