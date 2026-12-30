// SPDX-License-Identifier: GPL-2.0-or-later
//! Was jede verschlüsselte Verbindung vom System braucht: Zufall, Uhr, Stammzertifikate und die erlaubten Fassungen von TLS
#![no_std]
#![allow(clippy::missing_safety_doc)]
extern crate alloc;
use alloc::{format, sync::Arc, vec, vec::Vec};
use client::{kernel32::*, Mutex};
use core::{ops::RangeInclusive, ptr::null_mut};
use krypto::hash::{Hash, Sha256};
use tls::{Roots, V10, V11, V12, V13};
pub use zert::revoked::State;
use zert::revoked::Answer;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetSystemTimeAsFileTime(time: *mut nt::Full);
    fn GetLastError() -> u32;
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn SystemFunction036(buffer: *mut u8, length: u32) -> u8;
    fn RegGetValueW(key: u64, below: *const u16, name: *const u16, flags: u32, kind: *mut u32, data: *mut u8, size: *mut u32) -> u32;
}

pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
/// Sekunden seit 1970
pub fn now() -> u64 {
    let mut time = nt::Full::default();
    unsafe { GetSystemTimeAsFileTime(&mut time) };
    (u64::from(time) / 10_000_000).saturating_sub(11_644_473_600)
}
pub fn random(out: &mut [u8]) {
    // Ohne sicheren Zufall gibt es keine sichere Verbindung.
    assert!(unsafe { SystemFunction036(out.as_mut_ptr(), out.len() as u32) } != 0);
}

/// Welchen Ausstellern NyuOS vertraut. Die Liste liegt in einem Ordner, den nur Administratoren ändern.
pub fn roots() -> Arc<Roots> {
    static ROOTS: Mutex<Option<Arc<Roots>>> = Mutex::new(None);
    let mut roots = ROOTS.lock();
    if roots.is_none() {
        // Fehlt sie, gilt kein Zertifikat.
        let general = Roots::new(general_roots());
        *roots = Some(Arc::new(general.with_limited(microsoft(), "microsoft.com").with_blocked(blocked())));
    }
    roots.clone().unwrap_or_else(|| Arc::new(Roots::new(Vec::new())))
}
/// Bei Microsoft selbst gilt auch dessen eigene Wurzel, denn ihre Server für Aktualisierungen nutzen keine andere. Sie steht bei denen für
/// Unterschriften von Programmen. Was dort sonst noch liegt oder dazukommt, gilt für Verbindungen nicht.
fn microsoft() -> Vec<u8> {
    const MICROSOFT: [u8; 32] = [0x84, 0x7d, 0xf6, 0xa7, 0x84, 0x97, 0x94, 0x3f, 0x27, 0xfc, 0x72, 0xeb, 0x93, 0xf9, 0xa6, 0x37,
        0x32, 0x0a, 0x02, 0xb5, 0x61, 0xd0, 0xa9, 0x1b, 0x09, 0xe8, 0x7a, 0x78, 0x07, 0xed, 0x7c, 0x61];
    /// So lang ist es. Von allen die Prüfsumme zu bilden, dauerte bei jedem Programm mit einer Verbindung spürbar.
    const LENGTH: usize = 1521;
    let all = Roots::for_programs(program_roots());
    let own = all.raw().find(|root| root.len() == LENGTH && Sha256::of(&[root]) == MICROSOFT);
    own.map_or(Vec::new(), |root| [&(root.len() as u32).to_le_bytes(), root].concat())
}
fn read(name: &str) -> Option<Vec<u8>> {
    /// ERROR_SHARING_VIOLATION
    const BUSY: u32 = 32;
    unsafe {
        let open = || CreateFileW(wide(name).as_ptr(), 0x8000_0000, 1, 0, 3, 0, 0);
        let mut file = open();
        // Der Kernel setzt gerade eine neue Fassung ein, das ist gleich vorbei.
        for _ in 0..100 {
            if file != client::NO_HANDLE || GetLastError() != BUSY {
                break;
            }
            Sleep(10);
            file = open();
        }
        if file == client::NO_HANDLE {
            return None;
        }
        let mut size = nt::Full::default();
        let mut bytes = Vec::new();
        if GetFileSizeEx(file, &mut size) != 0 && u64::from(size) < 1 << 24 {
            bytes = vec![0; u64::from(size) as usize];
            let mut count = 0;
            if ReadFile(file, bytes.as_mut_ptr(), bytes.len() as u32, &mut count, 0) == 0 || count as usize != bytes.len() {
                bytes.clear();
            }
        }
        CloseHandle(file);
        (!bytes.is_empty()).then_some(bytes)
    }
}

/// Die Liste der Aussteller, denen NyuOS überall vertraut
pub fn general_roots() -> Vec<u8> {
    read(r"C:\Windows\Stammzertifikate.bin").unwrap_or_default()
}
/// Die Liste der Aussteller, denen NyuOS nur bei Programmen, Paketen und Zeitstempeln vertraut, für `Roots::for_programs`
pub fn program_roots() -> Vec<u8> {
    read(r"C:\Windows\Aussteller.bin").unwrap_or_default()
}

/// Die Liste der Zertifikate, die nirgends gelten. Fehlt sie, gilt keins, siehe `Roots::with_blocked`.
pub fn blocked() -> Vec<u8> {
    read(r"C:\Windows\Gesperrt.bin").unwrap_or_default()
}

/// Hat jemand auf diesem Weg etwas zurückgezogen? Eine Antwort für jedes Zertifikat außer dem Stammzertifikat am Ende. `cached`: ohne ins Netz zu gehen
pub fn revoked(path: &[Vec<u8>], cached: bool) -> Vec<State> {
    let below = &path[..path.len().saturating_sub(1)];
    let named: Vec<bool> = below.iter().map(|raw| zert::Certificate::read(raw).is_ok_and(|one| one.is_listed())).collect();
    let mut states: Vec<_> = named.iter().map(|&named| if named { State::Offline } else { State::Unnamed }).collect();
    // Nennt keines eine Stelle, gibt es auch nichts zu fragen.
    if named.contains(&true) {
        let order = zert::revoked::write_order(path);
        let mut answers = vec![0; below.len() * Answer::SIZE];
        let status = unsafe { client::ntdll::NyuCheckRevoked(order.as_ptr(), order.len() as u32, cached.into(), answers.as_mut_ptr(), answers.len() as u32) };
        if status == nt::Status::SUCCESS {
            for ((state, answer), _) in states.iter_mut().zip(answers.as_chunks().0).zip(named).filter(|one| one.1) {
                *state = Answer::read(answer).map_or(State::Offline, |answer| answer.state);
            }
        }
    }
    states
}
/// Dasselbe für das, was ein Server als Ausweis geschickt hat. Bürgt niemand für ihn, lässt sich auch niemand fragen.
pub fn revoked_server(given: &[Vec<u8>], host: &str) -> State {
    zert::path_to(given, &roots(), host, now()).map_or(State::Offline, |path| zert::revoked::worst(&revoked(&path, false)))
}

/// Eine Zahl unter HKEY_LOCAL_MACHINE
pub fn number(key: &str, name: &str) -> Option<u32> {
    const MACHINE: u64 = 0xffff_ffff_8000_0002;
    const DWORD: u32 = 0x10;
    let (mut value, mut size) = (0u32, 4);
    let code = unsafe { RegGetValueW(MACHINE, wide(key).as_ptr(), wide(name).as_ptr(), DWORD, null_mut(), (&raw mut value).cast(), &mut size) };
    (code == 0).then_some(value)
}
const VERSIONS: [(u16, u32, &str); 4] = [(V10, 0x80, "TLS 1.0"), (V11, 0x200, "TLS 1.1"), (V12, 0x800, "TLS 1.2"), (V13, 0x2000, "TLS 1.3")];
/// Welche Fassungen von TLS erlaubt sind, mit den Zahlen von Windows (`SP_PROT_*_CLIENT`). `wanted` ist der Wunsch des Programms, 0 für das Übliche.
///
/// Wie unter Windows stehen die Schalter in der Registry unter `SCHANNEL\Protocols`: `Enabled` = 0 verbietet eine Fassung ganz, `DisabledByDefault`
/// sagt, ob ein Programm ausdrücklich danach fragen muss. Ab Werk muss es das bei 1.0 und 1.1.
pub fn allowed(wanted: u32) -> u32 {
    VERSIONS.into_iter().filter(|&(version, flag, name)| {
        let key = format!(r"SYSTEM\CurrentControlSet\Control\SecurityProviders\SCHANNEL\Protocols\{name}\Client");
        let enabled = number(&key, "Enabled");
        let is_off = number(&key, "DisabledByDefault").map_or(version < V12 && enabled.is_none(), |off| off != 0);
        enabled != Some(0) && if wanted == 0 { !is_off } else { wanted & flag != 0 }
    }).fold(0, |all, one| all | one.1)
}
/// Eine Lücke lässt sich mit einem Bereich nicht sagen. Dann zählt nur das Neuere.
pub fn range(allowed: u32) -> Option<RangeInclusive<u16>> {
    let last = VERSIONS.iter().rposition(|one| allowed & one.1 != 0)?;
    let first = (0..=last).rev().take_while(|&at| allowed & VERSIONS[at].1 != 0).last()?;
    Some(VERSIONS[first].0..=VERSIONS[last].0)
}
