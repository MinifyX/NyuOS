// SPDX-License-Identifier: GPL-2.0-or-later
//! Wer eine Datei oder einen Ordner lesen und ändern darf. Durchgesetzt wird das im Kernel, hier geht es nur ums Zeigen und Ändern.
use alloc::{string::String, vec::Vec};
use base::text::{from_utf16, slice};
use core::ptr::{null, null_mut};
use papierkorb::ended;

nt::calls!(#[link(name = "ntdll", kind = "raw-dylib")]);

#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn GetNamedSecurityInfoW(name: *const u16, kind: u32, parts: u32, owner: *mut *const u8, group: *mut *const u8, access: *mut *const u8, system: *mut *const u8,
        whole: *mut *mut u8) -> u32;
    fn SetNamedSecurityInfoW(name: *const u16, kind: u32, parts: u32, owner: *const u8, group: *const u8, access: *const u8, system: *const u8) -> u32;
    fn IsValidAcl(list: *const u8) -> i32;
    fn GetLengthSid(sid: *const u8) -> u32;
    fn LookupAccountSidW(system: *const u16, sid: *const u8, name: *mut u16, name_size: *mut u32, domain: *mut u16, domain_size: *mut u32, kind: *mut u32) -> i32;
    fn LookupAccountNameW(system: *const u16, name: *const u16, sid: *mut u8, size: *mut u32, domain: *mut u16, domain_size: *mut u32, kind: *mut u32) -> i32;
    fn ConvertStringSidToSidW(text: *const u16, sid: *mut *mut u8) -> i32;
    fn ConvertSidToStringSidW(sid: *const u8, text: *mut *mut u16) -> i32;
    fn GetUserNameW(buffer: *mut u16, size: *mut u32) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn LocalFree(memory: u64) -> u64;
}

const OWNER: u32 = 1;
const LIST: u32 = 4;
/// Lesen und ausführen, dazu schreiben und löschen, dazu Rechte und Besitzer ändern
const LEVELS: [u32; 3] = [0x12_00a9, 0x13_01bf, 0x1f_01ff];
/// So stehen sie auf der Karte, die nach Administratorrechten fragt.
const WORDS: [(&str, u32); 4] = [("nichts", 0), ("lesen", LEVELS[0]), ("ändern", LEVELS[1]), ("alles", LEVELS[2])];
const EVERYONE: [u8; 12] = [1, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0];
const ONLY_INHERIT: u8 = 8;
const INHERITED: u8 = 0x10;

/// Ein Eintrag der Liste: Art, Merkmale, Rechte und wer. Was wir nicht kennen, bleibt Byte für Byte stehen.
#[derive(Clone)]
struct Ace(Vec<u8>);
impl Ace {
    fn new(kind: u8, flags: u8, mask: u32, sid: &[u8]) -> Self {
        let size = (8 + sid.len()) as u16;
        Ace([&[kind, flags][..], &size.to_le_bytes(), &mask.to_le_bytes(), sid].concat())
    }
    /// Erlaubnis oder Verbot ohne Besonderheiten
    fn simple(&self) -> bool {
        self.0[0] <= 1 && self.0.len() >= 16
    }
    fn mask(&self) -> u32 {
        let mask = u32::from_le_bytes([self.0[4], self.0[5], self.0[6], self.0[7]]);
        // GENERIC_ALL, GENERIC_READ und GENERIC_EXECUTE, GENERIC_WRITE
        [(0x1000_0000, LEVELS[2]), (0x8000_0000, 0x12_0089), (0x2000_0000, 0x12_00a0), (0x4000_0000, 0x12_0116)].iter()
            .fold(mask & 0x0fff_ffff, |all, one| if mask & one.0 != 0 { all | one.1 } else { all })
    }
}
pub struct Row {
    pub name: String,
    sid: Vec<u8>,
    mask: u32,
    first: u32,
}
impl Row {
    pub fn has(&self, column: usize) -> bool {
        // Löschen darf auch, wer den Ordner darüber ändern darf. Es gehört deshalb nicht fest zu „Ändern“.
        let wanted = LEVELS[column] & if column == 1 { !0x1_0000 } else { u32::MAX };
        self.mask & wanted == wanted
    }
}
pub struct Rights {
    pub rows: Vec<Row>,
    list: Vec<Ace>,
    owner: Vec<u8>,
    first_owner: Vec<u8>,
    folder: bool,
}
unsafe fn sid(place: *const u8) -> Vec<u8> {
    core::slice::from_raw_parts(place, GetLengthSid(place) as usize).to_vec()
}
/// Name eines Kontos oder einer Gruppe, sonst die Kennung
fn name(sid: &[u8]) -> String {
    if sid == EVERYONE {
        return "Alle anderen".into();
    }
    let (mut name, mut domain) = ([0u16; 260], [0u16; 260]);
    unsafe {
        if LookupAccountSidW(null(), sid.as_ptr(), name.as_mut_ptr(), &mut 260, domain.as_mut_ptr(), &mut 260, &mut 0) != 0 {
            return from_utf16(slice(name.as_ptr())).collect();
        }
        number(sid)
    }
}
unsafe fn number(sid: &[u8]) -> String {
    let mut place = null_mut();
    if ConvertSidToStringSidW(sid.as_ptr(), &mut place) == 0 {
        return "Unbekannt".into();
    }
    let shown = from_utf16(slice(place)).collect();
    LocalFree(place as u64);
    shown
}
/// Der Name, wenn er eindeutig zu genau diesem Konto zurückführt, sonst die Kennung
pub fn who(sid: &[u8]) -> String {
    let name = name(sid);
    if !name.contains([',', ':', '"']) && sid_from(&name).as_deref() == Some(sid) { name } else { unsafe { number(sid) } }
}
/// Das Gegenstück zu `who`
pub fn sid_from(who: &str) -> Option<Vec<u8>> {
    if who == "Alle anderen" {
        return Some(EVERYONE.to_vec());
    }
    let units: Vec<u16> = who.encode_utf16().collect();
    unsafe {
        let mut place = null_mut();
        if !who.starts_with("S-1-") || ConvertStringSidToSidW(ended(&units).as_ptr(), &mut place) == 0 {
            return sid_of(&units);
        }
        let found = sid(place);
        LocalFree(place as u64);
        Some(found)
    }
}
/// Zeilen wie `Benutzer: lesen, Gäste: nichts`
pub fn parse(line: &str) -> Option<Vec<(Vec<u8>, u32)>> {
    line.split(", ").map(|one| {
        let (who, level) = one.rsplit_once(": ")?;
        let mask = WORDS.iter().find(|word| word.0 == level).map(|word| word.1).or_else(|| u32::from_str_radix(level.strip_prefix("0x")?, 16).ok())?;
        Some((sid_from(who)?, mask))
    }).collect()
}
pub fn describe(changes: &[(Vec<u8>, u32)]) -> String {
    changes.iter().map(|(sid, mask)| {
        let level = WORDS.iter().find(|word| word.1 == *mask).map_or_else(|| alloc::format!("0x{mask:x}"), |word| word.0.into());
        alloc::format!("{}: {level}", who(sid))
    }).collect::<Vec<_>>().join(", ")
}
unsafe fn sid_of(name: &[u16]) -> Option<Vec<u8>> {
    let (mut sid, mut size, mut domain) = ([0u8; 68], 68, [0u16; 260]);
    // Bei Erfolg bleibt `size` wie unter Windows stehen, die Länge steht in der Kennung selbst.
    let found = LookupAccountNameW(null(), ended(name).as_ptr(), sid.as_mut_ptr(), &mut size, domain.as_mut_ptr(), &mut 260, &mut 0) != 0;
    found.then(|| sid[..GetLengthSid(sid.as_ptr()).min(68) as usize].to_vec())
}
unsafe fn own_sid() -> Option<Vec<u8>> {
    let mut name = [0u16; 260];
    (GetUserNameW(name.as_mut_ptr(), &mut 260) != 0).then(|| sid_of(slice(name.as_ptr()))).flatten()
}
/// Namen aller Konten auf diesem Rechner. Jede Zeile hat vorn vier Angaben, dann den Namen und nach einem `/` den Ordner.
unsafe fn accounts() -> Vec<Vec<u16>> {
    let (mut text, mut needed) = (alloc::vec![0u8; 1024], 0);
    while NyuQueryAccounts(text.as_mut_ptr(), text.len() as u32, &mut needed) == nt::Status::BUFFER_TOO_SMALL {
        text.resize(needed as usize + 128, 0);
    }
    let text = core::str::from_utf8(&text[..(needed as usize).min(text.len())]).unwrap_or_default();
    text.lines().filter_map(|line| Some(line.splitn(5, ' ').nth(4)?.split_once('/')?.0.encode_utf16().collect())).collect()
}
impl Rights {
    /// `None`: Die Rechte darf dieser Benutzer nicht sehen.
    pub unsafe fn read(path: &[u16], folder: bool) -> Option<Self> {
        let (mut owner, mut list, mut whole) = (null(), null(), null_mut());
        if GetNamedSecurityInfoW(ended(path).as_ptr(), 1, OWNER | LIST, &mut owner, null_mut(), &mut list, null_mut(), &mut whole) != 0 {
            return None;
        }
        let mut new = Rights { rows: Vec::new(), list: Vec::new(), owner: if owner.is_null() { Vec::new() } else { sid(owner) }, first_owner: Vec::new(), folder };
        new.first_owner = new.owner.clone();
        if !list.is_null() && IsValidAcl(list) != 0 {
            let size = usize::from(list.add(2).cast::<u16>().read_unaligned());
            let count = list.add(4).cast::<u16>().read_unaligned();
            let data = core::slice::from_raw_parts(list, size);
            let mut at = 8;
            for _ in 0..count {
                let Some(length) = data.get(at + 2..at + 4).map(|two| usize::from(u16::from_le_bytes([two[0], two[1]]))) else { break };
                let Some(ace) = data.get(at..at + length).filter(|ace| ace.len() >= 8) else { break };
                new.list.push(Ace(ace.to_vec()));
                at += length;
            }
        }
        LocalFree(whole as u64);
        new.build();
        Some(new)
    }
    /// Der Besitzer steht oben, alle anderen unten, dazwischen, wer in der Liste steht.
    fn build(&mut self) {
        let mut sids: Vec<Vec<u8>> = Vec::new();
        for sid in [self.owner.clone()].into_iter().filter(|sid| !sid.is_empty()).chain(self.list.iter().filter(|ace| ace.simple()).map(|ace| ace.0[8..].to_vec())) {
            if sid != EVERYONE && !sids.contains(&sid) {
                sids.push(sid);
            }
        }
        sids.push(EVERYONE.to_vec());
        self.rows = sids.into_iter().map(|sid| {
            let sum = |kind: u8| self.list.iter().filter(|ace| ace.simple() && ace.0[0] == kind && ace.0[1] & ONLY_INHERIT == 0 && ace.0[8..] == sid)
                .fold(0, |all, ace| all | ace.mask());
            let mask = sum(0) & !sum(1);
            Row { name: self.shown(&sid), mask, first: mask, sid }
        }).collect();
    }
    fn shown(&self, sid: &[u8]) -> String {
        let name = name(sid);
        if *sid == self.owner[..] { alloc::format!("{name} (Besitzer)") } else { name }
    }
    pub fn owner_name(&self) -> String {
        if self.owner.is_empty() { "Unbekannt".into() } else { name(&self.owner) }
    }
    pub fn toggle(&mut self, at: usize, column: usize) {
        let Some(row) = self.rows.get_mut(at) else { return };
        // Wer ändern darf, darf auch lesen. Ohne Lesen bleibt nichts übrig.
        row.mask = match (row.has(column), column) {
            (false, _) => row.mask | LEVELS[column],
            (true, 0) => 0,
            (true, _) => row.mask & LEVELS[column - 1],
        };
    }
    /// Konten und Gruppen, die noch nicht dastehen
    pub fn others(&self) -> Vec<Row> {
        let groups = ["Administratoren", "Benutzer", "SYSTEM"].map(|name| name.encode_utf16().collect::<Vec<u16>>());
        unsafe { accounts() }.into_iter().chain(groups).filter_map(|name| {
            let sid = unsafe { sid_of(&name) }?;
            (!self.rows.iter().any(|row| row.sid == sid)).then(|| Row { name: from_utf16(&name).collect(), sid, mask: LEVELS[0], first: 0 })
        }).collect()
    }
    pub fn add(&mut self, row: Row) {
        let last = self.rows.len().saturating_sub(1);
        self.rows.insert(last, row);
    }
    pub fn is_mine(&self) -> bool {
        unsafe { own_sid() }.is_some_and(|own| own == self.owner)
    }
    pub fn take(&mut self) {
        let Some(own) = (unsafe { own_sid() }) else { return };
        self.owner = own;
        for at in 0..self.rows.len() {
            let name = self.shown(&self.rows[at].sid);
            self.rows[at].name = name;
        }
        if let Some(at) = self.rows.iter().position(|row| row.sid == self.owner) {
            let row = self.rows.remove(at);
            self.rows.insert(0, row);
        } else {
            self.rows.insert(0, Row { name: self.shown(&self.owner), sid: self.owner.clone(), mask: 0, first: 0 });
        }
    }
    pub fn new_owner(&self) -> Option<Vec<u8>> {
        (self.owner != self.first_owner).then(|| self.owner.clone())
    }
    /// Wer ab jetzt andere Rechte hat und welche
    pub fn changes(&self) -> Vec<(Vec<u8>, u32)> {
        self.rows.iter().filter(|row| row.mask != row.first).map(|row| (row.sid.clone(), row.mask)).collect()
    }
    /// Die neue Liste, wenn sich etwas geändert hat. Wer nicht angefasst wurde, behält seine Einträge genau.
    fn changed(&self) -> Option<Vec<u8>> {
        let touched: Vec<&Row> = self.rows.iter().filter(|row| row.mask != row.first).collect();
        if touched.is_empty() {
            return None;
        }
        let mut all: Vec<Ace> = self.list.iter().filter(|ace| !ace.simple() || !touched.iter().any(|row| row.sid == ace.0[8..])).cloned().collect();
        // Eine eigene Liste gilt allein, Geerbtes gehört ab jetzt fest dazu.
        all.iter_mut().for_each(|ace| ace.0[1] &= !INHERITED);
        // In Ordnern gilt es auch für alles darin.
        all.extend(touched.iter().filter(|row| row.mask != 0).map(|row| Ace::new(0, if self.folder { 3 } else { 0 }, row.mask, &row.sid)));
        let size = 8 + all.iter().map(|ace| ace.0.len()).sum::<usize>();
        let mut data = [&[2, 0][..], &(size as u16).to_le_bytes(), &(all.len() as u16).to_le_bytes(), &[0, 0]].concat();
        all.iter().for_each(|ace| data.extend(&ace.0));
        (size <= 0xffff).then_some(data)
    }
}
/// Auf 8 ausgerichtet, wie es die Bibliothek erwartet
fn aligned(data: &[u8]) -> Vec<u64> {
    data.chunks(8).map(|part| {
        let mut eight = [0; 8];
        eight[..part.len()].copy_from_slice(part);
        u64::from_le_bytes(eight)
    }).collect()
}
unsafe fn set(path: &[u16], parts: u32, owner: *const u8, list: *const u8) -> Result<(), u32> {
    match SetNamedSecurityInfoW(ended(path).as_ptr(), 1, parts, owner, null(), list, null()) {
        0 => Ok(()),
        error => Err(error),
    }
}
/// Ändert nur diese Einträge an der Liste, wie sie jetzt ist.
pub unsafe fn apply(path: &[u16], folder: bool, changes: &[(Vec<u8>, u32)]) -> Result<(), u32> {
    let Some(mut rights) = Rights::read(path, folder) else { return Err(5) };
    for (sid, mask) in changes {
        if let Some(row) = rights.rows.iter_mut().find(|row| row.sid == *sid) {
            row.mask = *mask;
        } else {
            rights.add(Row { name: String::new(), sid: sid.clone(), mask: *mask, first: 0 });
        }
    }
    rights.changed().map_or(Ok(()), |list| set(path, LIST, null(), aligned(&list).as_ptr().cast()))
}
pub unsafe fn set_owner(path: &[u16], sid: &[u8]) -> Result<(), u32> {
    set(path, OWNER, aligned(sid).as_ptr().cast(), null())
}
