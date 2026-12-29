// SPDX-License-Identifier: GPL-2.0-or-later
//! Token, Privilegien und Namen von Konten
use crate::{security::bytes, *};
use alloc::string::String;

const INSUFFICIENT_BUFFER: u32 = 122;
const NOT_ALL_ASSIGNED: u32 = 1300;
const NO_SUCH_PRIVILEGE: u32 = 1313;
const NONE_MAPPED: u32 = 1332;

/// Ein Konto auf diesem Rechner
struct Account {
    id: u32,
    name: Vec<u16>,
    folder: Vec<u16>,
}
unsafe fn accounts() -> Vec<Account> {
    let (mut text, mut needed) = (alloc::vec![0u8; 512], 0);
    // Zwischendurch kann eins dazukommen.
    while NyuQueryAccounts(text.as_mut_ptr(), text.len() as u32, &mut needed) == Status::BUFFER_TOO_SMALL {
        text.resize(needed as usize + 128, 0);
    }
    let text = core::str::from_utf8(&text[..(needed as usize).min(text.len())]).unwrap_or_default();
    text.lines().filter_map(|line| {
        let mut parts = line.splitn(5, ' ');
        let id = parts.next()?.parse().ok()?;
        let (name, folder) = parts.nth(3)?.split_once('/')?;
        Some(Account { id, name: encode(name), folder: encode(folder) })
    }).collect()
}
unsafe fn own_sid() -> Option<Vec<u8>> {
    const QUERY: u32 = 8;
    let (mut token, mut buffer, mut needed) = (0, [0u64; 16], 0);
    if NtOpenProcessToken(u64::MAX, QUERY, &mut token) != Status::SUCCESS {
        return None;
    }
    let status = NtQueryInformationToken(token, nt::TOKEN_USER, buffer.as_mut_ptr().cast(), 128, &mut needed);
    NtClose(token);
    if status != Status::SUCCESS {
        return None;
    }
    Some(bytes(buffer[0] as *const u8).to_vec())
}
/// Das Konto, für das dieses Programm läuft
unsafe fn own() -> Option<Account> {
    let user = own_sid()?;
    accounts().into_iter().find(|account| sid(5, &[21, 0, 0, 0, account.id]) == user)
}
/// Die eigene Kennung als Text
pub unsafe fn own_text() -> Option<Vec<u16>> {
    let sid = own_sid()?;
    let parts = sid[8..].as_chunks::<4>().0.iter().map(|&part| u32::from_le_bytes(part));
    Some(encode(&parts.fold(alloc::format!("S-1-{}", sid[7]), |text, part| text + &alloc::format!("-{part}"))))
}
/// Der eigene Ordner. Dienste haben keinen unter `C:\Benutzer`.
pub unsafe fn own_folder() -> Option<Vec<u16>> {
    let user = own_sid()?;
    let service = SERVICES.iter().find(|(number, _)| sid(5, &[*number]) == user);
    service.map(|(_, folder)| encode(folder)).or_else(|| Some([encode(r"C:\Benutzer\"), own()?.folder].concat()))
}
const SERVICES: [(u32, &str); 3] = [(18, r"C:\Windows\System32\config\systemprofile"), (19, r"C:\Windows\ServiceProfiles\LocalService"),
    (20, r"C:\Windows\ServiceProfiles\NetworkService")];
/// Name dessen, für den dieses Programm läuft
unsafe fn own_name() -> Option<Vec<u16>> {
    let user = own_sid()?;
    named().find(|account| account.2 == user).map(|account| account.0)
}
/// Privilegien ab Nummer 2, wie sie bei Windows heißen
const PRIVILEGES: [&str; 34] = ["CreateToken", "AssignPrimaryToken", "LockMemory", "IncreaseQuota", "MachineAccount",
    "Tcb", "Security", "TakeOwnership", "LoadDriver", "SystemProfile", "Systemtime", "ProfileSingleProcess",
    "IncreaseBasePriority", "CreatePagefile", "CreatePermanent", "Backup", "Restore", "Shutdown", "Debug", "Audit",
    "SystemEnvironment", "ChangeNotify", "RemoteShutdown", "Undock", "SyncAgent", "EnableDelegation", "ManageVolume",
    "Impersonate", "CreateGlobal", "TrustedCredManAccess", "Relabel", "IncreaseWorkingSet", "TimeZone",
    "CreateSymbolicLink"];

/// `SeDebugPrivilege` und so weiter
pub fn privilege_name(number: u64) -> Option<alloc::string::String> {
    let known = PRIVILEGES.get(usize::try_from(number.checked_sub(2)?).ok()?)?;
    Some(alloc::format!("Se{known}Privilege"))
}
unsafe fn privilege(name: &[u16], result: *mut u64) -> i32 {
    let wanted: Vec<u8> = narrow(name).to_ascii_lowercase();
    let found = PRIVILEGES.iter().position(|known| {
        wanted == alloc::format!("Se{known}Privilege").to_ascii_lowercase().as_bytes()
    });
    match found {
        Some(at) => {
            result.write_unaligned(at as u64 + 2);
            1
        }
        None => fail(NO_SUCH_PRIVILEGE),
    }
}
#[bridge::export]
pub unsafe extern "system" fn LookupPrivilegeValueW(_system: *const u16, name: *const u16, result: *mut nt::Full) -> i32 {
    privilege(slice(name), result)
}
#[bridge::export]
pub unsafe extern "system" fn LookupPrivilegeValueA(_system: *const u8, name: *const u8, result: *mut nt::Full) -> i32 {
    privilege(&wide(name), result)
}
/// TOKEN_PRIVILEGES: Anzahl, dann je Nummer (LUID) und Merkmale. Wer etwas will, was das Token nicht hat,
/// bekommt wie bei Windows Erfolg gemeldet, und `GetLastError` sagt, dass etwas fehlt.
#[bridge::export]
pub unsafe extern "system" fn AdjustTokenPrivileges(token: u64, disable_all: i32, new: *const u32, length: u32,
    old: *mut u32, needed: *mut u32) -> i32 {
    match NtAdjustPrivilegesToken(token, (disable_all != 0).into(), new, length, old, needed) {
        status @ (Status::SUCCESS | Status::NOT_ALL_ASSIGNED) => {
            set_last_error(if status == Status::SUCCESS { 0 } else { NOT_ALL_ASSIGNED });
            1
        }
        status => done(status),
    }
}

/// Schreibt einen Text mit 0. `size` zählt Zeichen und wird auch bei zu wenig Platz gesetzt.
unsafe fn put_text<T: Copy + Default>(text: &[T], buffer: *mut T, size: *mut u32, with_end: bool) -> bool {
    let room = size.read() as usize;
    if buffer.is_null() || room <= text.len() {
        size.write(text.len() as u32 + 1);
        return false;
    }
    core::ptr::copy_nonoverlapping(text.as_ptr(), buffer, text.len());
    buffer.add(text.len()).write(T::default());
    size.write(text.len() as u32 + u32::from(with_end));
    true
}
#[bridge::export]
pub unsafe extern "system" fn GetUserNameW(buffer: *mut u16, size: *mut u32) -> i32 {
    let Some(own) = own_name() else { return fail(NONE_MAPPED) };
    if put_text(&own, buffer, size, true) { 1 } else { fail(INSUFFICIENT_BUFFER) }
}
#[bridge::export]
pub unsafe extern "system" fn GetUserNameA(buffer: *mut u8, size: *mut u32) -> i32 {
    let Some(own) = own_name() else { return fail(NONE_MAPPED) };
    if put_text(&narrow(&own), buffer, size, true) { 1 } else { fail(INSUFFICIENT_BUFFER) }
}

/// Gruppen und das System: Name, Bereich, Behörde, Teile, Art (4 Gruppe, 5 bekannte Gruppe)
const GROUPS: [(&str, &str, u8, &[u32], u32); 10] = [
    ("Administratoren", "VORDEFINIERT", 5, &[32, 544], 4),
    ("Benutzer", "VORDEFINIERT", 5, &[32, 545], 4),
    ("Jeder", "", 1, &[0], 5),
    ("SYSTEM", "NT-AUTORITÄT", 5, &[18], 5),
    ("LOKALER DIENST", "NT-AUTORITÄT", 5, &[19], 5),
    ("NETZWERKDIENST", "NT-AUTORITÄT", 5, &[20], 5),
    ("DIENST", "NT-AUTORITÄT", 5, &[6], 5),
    ("Authentifizierte Benutzer", "NT-AUTORITÄT", 5, &[11], 5),
    ("ALLE ANWENDUNGSPAKETE", "ZERTIFIZIERUNGSSTELLE FÜR ANWENDUNGSPAKETE", 15, &[2, 1], 5),
    ("ALLE EINGESCHRÄNKTEN ANWENDUNGSPAKETE", "ZERTIFIZIERUNGSSTELLE FÜR ANWENDUNGSPAKETE", 15, &[2, 2], 5),
];
pub fn sid(authority: u8, parts: &[u32]) -> Vec<u8> {
    let mut sid = alloc::vec![1, parts.len() as u8, 0, 0, 0, 0, 0, authority];
    parts.iter().for_each(|part| sid.extend(part.to_le_bytes()));
    sid
}
/// Alles, was einen Namen hat: Name, Bereich, Kennung, Art
unsafe fn named() -> impl Iterator<Item = (Vec<u16>, String, Vec<u8>, u32)> {
    let computer = String::from_utf16_lossy(&crate::events::computer());
    accounts().into_iter().map(move |account| (account.name, computer.clone(), sid(5, &[21, 0, 0, 0, account.id]), 1))
        .chain(GROUPS.iter().map(|group| (encode(group.0), group.1.into(), sid(group.2, group.3), group.4)))
}
#[bridge::export]
pub unsafe extern "system" fn LookupAccountSidW(_system: *const u16, wanted: *const u8, name: *mut u16,
    name_size: *mut u32, domain: *mut u16, domain_size: *mut u32, kind: *mut u32) -> i32 {
    let Some(account) = named().find(|account| account.2 == bytes(wanted)) else {
        return fail(NONE_MAPPED);
    };
    let fits = [put_text(&account.0, name, name_size, false),
        put_text(&encode(&account.1), domain, domain_size, false)];
    if fits != [true; 2] {
        // Fehlt irgendwo Platz, nennt Windows beide Längen mit der 0.
        name_size.write(account.0.len() as u32 + 1);
        domain_size.write(encode(&account.1).len() as u32 + 1);
        return fail(INSUFFICIENT_BUFFER);
    }
    kind.write(account.3);
    1
}
unsafe fn find(name: &[u16]) -> Option<(Vec<u16>, String, Vec<u8>, u32)> {
    let name = name.rsplit(|&c| c == u16::from(b'\\')).next().unwrap_or(name);
    let lower = |name: &[u16]| from_utf16(name).flat_map(char::to_lowercase).collect::<Vec<_>>();
    named().find(|account| lower(&account.0) == lower(name))
}
/// Kennung zu einem Namen, vor dem auch der Rechner stehen darf
pub unsafe fn sid_of(name: &[u16]) -> Option<Vec<u8>> {
    find(name).map(|account| account.2)
}
/// In Zugriffslisten gibt es dazu noch einen Namen für das eigene Konto.
pub unsafe fn trustee_sid(name: &[u16]) -> Option<Vec<u8>> {
    if from_utf16(name).map(|c| c.to_ascii_uppercase()).eq("CURRENT_USER".chars()) {
        return own_sid();
    }
    // Ohne Namen meint Windows den Bereich VORDEFINIERT.
    if name.is_empty() { Some(sid(5, &[32])) } else { sid_of(name) }
}
#[bridge::export]
pub unsafe extern "system" fn LookupAccountNameW(_system: *const u16, name: *const u16, result: *mut u8,
    size: *mut u32, domain: *mut u16, domain_size: *mut u32, kind: *mut u32) -> i32 {
    let Some(account) = find(slice(name)) else { return fail(NONE_MAPPED) };
    let sid = account.2;
    let room = size.read() as usize;
    // Reicht der Platz, lässt Windows die Angabe stehen.
    if room < sid.len() {
        size.write(sid.len() as u32);
    }
    let fits = put_text(&encode(&account.1), domain, domain_size, false);
    if room < sid.len() || result.is_null() || !fits {
        return fail(INSUFFICIENT_BUFFER);
    }
    core::ptr::copy_nonoverlapping(sid.as_ptr(), result, sid.len());
    kind.write(account.3);
    1
}

/// Einzelne Rechte für Konten gibt es nicht, Konten verwalten die Einstellungen.
#[bridge::export]
pub unsafe extern "system" fn LsaOpenPolicy(_system: u64, _attributes: u64, _access: u32, policy: *mut u64) -> Status {
    policy.write(0);
    Status::ACCESS_DENIED
}
#[bridge::export]
pub extern "system" fn LsaAddAccountRights(_policy: u64, _sid: *const u8, _rights: u64, _count: u32) -> Status {
    Status::ACCESS_DENIED
}
#[bridge::export]
pub unsafe extern "system" fn LsaEnumerateAccountRights(_policy: u64, _sid: *const u8, rights: *mut u64,
    count: *mut u32) -> Status {
    rights.write(0);
    count.write(0);
    Status::ACCESS_DENIED
}
#[bridge::export]
pub extern "system" fn LsaClose(_policy: u64) -> Status {
    Status::INVALID_HANDLE
}
#[bridge::export]
pub extern "system" fn LsaFreeMemory(_memory: u64) -> Status {
    Status::SUCCESS
}
#[bridge::export]
pub unsafe extern "system" fn LsaNtStatusToWinError(status: Status) -> u32 {
    RtlNtStatusToDosError(status)
}

/// Rät, ob Bytes UTF-16 sind: an der Kennung am Anfang oder daran, dass fast jede zweite Stelle 0 ist.
#[bridge::export]
pub unsafe extern "system" fn IsTextUnicode(data: *const u8, size: i32, tests: *mut i32) -> i32 {
    const STATISTICS: i32 = 2;
    const SIGNATURE: i32 = 8;
    let data = core::slice::from_raw_parts(data, size.max(0) as usize);
    let units = data.len() / 2;
    let marked = data.starts_with(&[0xff, 0xfe]);
    let latin = data.chunks_exact(2).filter(|unit| unit[1] == 0 && unit[0] != 0).count();
    let likely = data.len() % 2 == 0 && units > 0 && latin * 10 >= units * 9;
    let mut passed = i32::from(marked) * SIGNATURE | i32::from(likely) * STATISTICS;
    if !tests.is_null() {
        passed &= tests.read();
        tests.write(passed);
    }
    (passed != 0).into()
}
