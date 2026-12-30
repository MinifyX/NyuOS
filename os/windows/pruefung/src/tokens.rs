// SPDX-License-Identifier: GPL-2.0-or-later
//! Eingeschränkte Tokens und Integritätsstufen. Läuft genauso auf echtem Windows, die Zeilen sind dort dieselben.
use crate::wide;
use alloc::{format, string::String, vec, vec::Vec};
use core::ptr::null;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetCurrentProcessId() -> u32;
    fn OpenProcess(access: u32, inherit: i32, id: u32) -> u64;
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: u64, how: u32, flags: u32, template: u64) -> u64;
    fn DeleteFileW(name: *const u16) -> i32;
    fn GetTempPathW(size: u32, buffer: *mut u16) -> u32;
    fn GetModuleFileNameW(module: u64, path: *mut u16, size: u32) -> u32;
    fn GetExitCodeProcess(process: u64, code: *mut u32) -> i32;
    fn WaitForSingleObject(handle: u64, time: u32) -> u32;
    fn CloseHandle(handle: u64) -> i32;
    fn CreateEventW(security: u64, manual: i32, set: i32, name: *const u16) -> u64;
    fn OpenEventW(access: u32, inherit: i32, name: *const u16) -> u64;
    fn CreateFileMappingW(file: u64, security: u64, protection: u32, high: u32, low: u32, name: *const u16) -> u64;
    fn OpenFileMappingW(access: u32, inherit: i32, name: *const u16) -> u64;
    fn CreateNamedPipeW(name: *const u16, open: u32, mode: u32, count: u32, out: u32, input: u32, time: u32,
        security: *const [nt::Word; 3]) -> u64;
    fn TerminateProcess(process: u64, code: u32) -> i32;
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn OpenProcessToken(process: u64, access: u32, token: *mut u64) -> i32;
    fn RegOpenKeyExW(key: u64, name: *const u16, options: u32, access: u32, new: *mut u64) -> u32;
    fn RegCreateKeyW(key: u64, name: *const u16, result: *mut u64) -> u32;
    fn RegCloseKey(key: u64) -> u32;
    fn OpenThreadToken(thread: u64, access: u32, own: i32, token: *mut u64) -> i32;
    fn SetThreadToken(thread: *const u64, token: u64) -> i32;
    fn ImpersonateLoggedOnUser(token: u64) -> i32;
    fn ImpersonateSelf(level: u32) -> i32;
    fn RevertToSelf() -> i32;
    fn DuplicateToken(token: u64, level: u32, new: *mut u64) -> i32;
    fn DuplicateTokenEx(token: u64, access: u32, security: u64, level: u32, kind: u32, new: *mut u64) -> i32;
    fn CreateRestrictedToken(token: u64, flags: u32, deny: u32, denied: *const [nt::Word; 2], drop: u32, dropped: *const [u32; 3],
        limit: u32, limiting: *const [nt::Word; 2], new: *mut u64) -> i32;
    fn IsTokenRestricted(token: u64) -> i32;
    fn CheckTokenMembership(token: u64, sid: *const u8, member: *mut i32) -> i32;
    fn GetTokenInformation(token: u64, class: u32, data: *mut u8, size: u32, needed: *mut u32) -> i32;
    fn SetTokenInformation(token: u64, class: u32, data: *const u8, size: u32) -> i32;
    fn CreateProcessAsUserW(token: u64, name: *const u16, line: *mut u16, process: u64, thread: u64, inherit: i32, flags: u32,
        environment: u64, folder: *const u16, startup: *const client::Startup, result: *mut client::Started) -> i32;
}
const ALL: u32 = 0xf_01ff;
const ME: u64 = u64::MAX;
const THREAD: u64 = u64::MAX - 1;
/// Kennungen: Jeder, Benutzer, Niemand. Windows verlangt sie ausgerichtet.
#[repr(align(8))]
struct Aligned<const N: usize>([u8; N]);
static EVERYONE: Aligned<12> = Aligned([1, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0]);
static USERS: Aligned<16> = Aligned([1, 2, 0, 0, 0, 0, 0, 5, 32, 0, 0, 0, 0x21, 2, 0, 0]);
static NOBODY: Aligned<12> = Aligned([1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);

static mut SEEN: String = String::new();
macro_rules! say {
    ($($text:tt)*) => {{
        let line = format!($($text)*);
        let seen = &mut *&raw mut SEEN;
        seen.push_str(&line);
        seen.push('\n');
    }};
}
/// Erst den Fehler löschen, dann ausführen und sagen, was herauskam
macro_rules! result {
    ($call:expr) => {{
        SetLastError(0);
        if $call != 0 { String::from("ja") } else { format!("Fehler {}", GetLastError()) }
    }};
}
unsafe fn info(token: u64, class: u32) -> Result<Vec<u8>, u32> {
    let (mut data, mut size) = (vec![0u64; 1024], 0);
    SetLastError(0);
    match GetTokenInformation(token, class, data.as_mut_ptr().cast(), 8192, &mut size) {
        0 => Err(GetLastError()),
        _ => Ok(core::slice::from_raw_parts(data.as_ptr().cast::<u8>(), size as usize).to_vec()),
    }
}
unsafe fn number(token: u64, class: u32) -> String {
    match info(token, class) {
        Ok(data) if data.len() == 4 => format!("{:#x}", u32::from_le_bytes([data[0], data[1], data[2], data[3]])),
        Ok(data) => format!("{data:?}"),
        Err(error) => format!("Fehler {error}"),
    }
}
/// Stufe: 0x1000 niedrig, 0x2000 mittel
unsafe fn level(token: u64) -> String {
    let (mut data, mut size) = ([0u64; 16], 0);
    SetLastError(0);
    if GetTokenInformation(token, 25, data.as_mut_ptr().cast(), 128, &mut size) == 0 {
        return format!("Fehler {}", GetLastError());
    }
    format!("{:#x}", ((data[0] as nt::Word as u64 + 8) as *const u32).read_unaligned())
}
unsafe fn set_level(token: u64, level: u32) -> String {
    let sid = [0x101u32, 0x1000_0000, level];
    let label = [sid.as_ptr() as nt::Word, 0x20];
    result!(SetTokenInformation(token, 25, label.as_ptr().cast(), size_of_val(&label) as u32 + 12))
}
/// Merkmale einer Gruppe in der Liste
unsafe fn group(token: u64, class: u32, wanted: &[u8]) -> String {
    let (mut data, mut size) = (vec![0 as nt::Word; 8192 / size_of::<nt::Word>()], 0);
    SetLastError(0);
    if GetTokenInformation(token, class, data.as_mut_ptr().cast(), 8192, &mut size) == 0 {
        return format!("Fehler {}", GetLastError());
    }
    for entry in data[1..].chunks(2).take(data[0] as u32 as usize) {
        if core::slice::from_raw_parts(entry[0] as *const u8, wanted.len()) == wanted {
            return format!("{:#x}", entry[1] as u32);
        }
    }
    "fehlt".into()
}
unsafe fn count(token: u64, class: u32) -> String {
    match info(token, class) {
        Ok(data) => format!("{}", u32::from_le_bytes([data[0], data[1], data[2], data[3]])),
        Err(error) => format!("Fehler {error}"),
    }
}
unsafe fn member(token: u64, sid: &[u8]) -> String {
    let mut member = 9;
    let done = result!(CheckTokenMembership(token, sid.as_ptr(), &mut member));
    if done == "ja" { format!("{member}") } else { done }
}
unsafe fn open(path: &str, access: u32) -> u32 {
    SetLastError(0);
    let file = CreateFileW(wide(path).as_ptr(), access, 7, 0, 3, 0x80, 0);
    if file == u64::MAX {
        return GetLastError();
    }
    CloseHandle(file);
    0
}
const READ: u32 = 0x8000_0000;
const WRITE: u32 = 0x4000_0000;
const SYSTEM: &str = r"C:\Windows\System32\kernel32.dll";

/// Benannte Objekte eines anderen: Ereignis warten und setzen, Abschnitt lesen und schreiben, Pipe lesen und schreiben,
/// eigenes Ereignis anlegen und wieder öffnen, eigene Einstellungen lesen und schreiben. Je der Fehler
unsafe fn objects() -> [u32; 10] {
    let answer = |handle: u64| {
        if handle == 0 || handle == u64::MAX {
            return GetLastError();
        }
        CloseHandle(handle);
        0
    };
    SetLastError(0);
    let (event, section, pipe) = (wide("Local\\nyu-token-e"), wide("Local\\nyu-token-s"), wide(r"\\.\pipe\nyu-token"));
    let mut all = [0; 10];
    all[0] = answer(OpenEventW(0x10_0000, 0, event.as_ptr()));
    all[1] = answer(OpenEventW(2, 0, event.as_ptr()));
    all[2] = answer(OpenFileMappingW(4, 0, section.as_ptr()));
    all[3] = answer(OpenFileMappingW(2, 0, section.as_ptr()));
    all[4] = answer(CreateFileW(pipe.as_ptr(), READ, 0, 0, 3, 0, 0));
    all[5] = answer(CreateFileW(pipe.as_ptr(), WRITE, 0, 0, 3, 0, 0));
    let own = wide("Local\\nyu-token-own");
    let made = CreateEventW(0, 1, 0, own.as_ptr());
    all[6] = if made == 0 { GetLastError() } else { 0 };
    all[7] = answer(OpenEventW(2, 0, own.as_ptr()));
    if made != 0 {
        CloseHandle(made);
    }
    let software = wide("Software");
    for (i, access) in [(8, 0x2_0019), (9, 0x2_0006)] {
        let mut key = 0;
        all[i] = RegOpenKeyExW(0xffff_ffff_8000_0001, software.as_ptr(), 0, access, &mut key);
        if all[i] == 0 {
            RegCloseKey(key);
        }
    }
    all
}
unsafe fn restrict(token: u64, flags: u32, deny: &[&[u8]], limit: &[&[u8]]) -> Result<u64, u32> {
    let list = |all: &[&[u8]]| all.iter().map(|sid| [sid.as_ptr() as nt::Word, 0]).collect::<Vec<_>>();
    let (deny, limit) = (list(deny), list(limit));
    let place = |list: &[[nt::Word; 2]]| if list.is_empty() { null() } else { list.as_ptr() };
    let mut new = 0;
    SetLastError(0);
    match CreateRestrictedToken(token, flags, deny.len() as u32, place(&deny), 0, null(), limit.len() as u32, place(&limit), &mut new) {
        0 => Err(GetLastError()),
        _ => Ok(new),
    }
}
/// Startet dieses Programm mit einem Token.
unsafe fn launch(token: u64, mode: &str, flags: u32) -> Result<[u64; 3], u32> {
    let mut path = [0u16; 512];
    let length = GetModuleFileNameW(0, path.as_mut_ptr(), 512) as usize;
    let mut line = wide(&format!("\"{}\" {mode}", String::from_utf16_lossy(&path[..length])));
    let mut made = client::Started::default();
    SetLastError(0);
    match CreateProcessAsUserW(token, null(), line.as_mut_ptr(), 0, 0, 0, 8 | flags, 0, null(), &client::Startup::EMPTY, &mut made) {
        0 => Err(GetLastError()),
        _ => Ok(crate::api::started(&made)),
    }
}
/// Womit es endete
unsafe fn start(token: u64, mode: &str) -> String {
    let made = match launch(token, mode, 0) {
        Ok(made) => made,
        Err(error) => return format!("Fehler {error}"),
    };
    let mut code = 0;
    let done = WaitForSingleObject(made[0], 10_000);
    GetExitCodeProcess(made[0], &mut code);
    CloseHandle(made[0]);
    CloseHandle(made[1]);
    if done == 0 { format!("{code:#x}") } else { "läuft".into() }
}

pub unsafe fn run() -> String {
    let mut software = 0;
    assert!(RegCreateKeyW(0xffff_ffff_8000_0001, wide("Software").as_ptr(), &mut software) == 0);
    RegCloseKey(software);
    let mut own = 0;
    assert!(OpenProcessToken(ME, ALL, &mut own) != 0, "{}", GetLastError());
    say!("eigenes: Stufe {}, Art {}, Vertretung {}", level(own), number(own, 8), number(own, 9));
    say!("  eingeschränkt: {} {}", IsTokenRestricted(own), count(own, 11));
    say!("  Jeder {}, Benutzer {}, Mitglied {} {}", group(own, 2, &EVERYONE.0), group(own, 2, &USERS.0), member(0, &EVERYONE.0), member(0, &NOBODY.0));
    for class in [18, 26, 29] {
        say!("  Klasse {class}: {}", number(own, class));
    }

    // Ohne Platz kommt nur die Größe.
    let mut size = 0;
    let answer = result!(GetTokenInformation(own, 18, core::ptr::null_mut(), 0, &mut size));
    say!("  Klasse 18 ohne Platz: {answer} {size}");

    // Verdoppeln
    let mut token = 0;
    say!("verdoppeln: {}, Art {}, Vertretung {}", result!(DuplicateToken(own, 2, &mut token)), number(token, 8), number(token, 9));
    say!("  Mitglied damit: {} {}, mit einem anderen: {}", member(token, &USERS.0), member(token, &NOBODY.0), member(own, &USERS.0));
    let mut again = 0;
    say!("  höher als erlaubt: {}", result!(DuplicateTokenEx(token, 0, 0, 3, 2, &mut again)));
    say!("  zurück: {}, Art {}", result!(DuplicateTokenEx(token, 0, 0, 2, 1, &mut again)), number(again, 8));
    CloseHandle(again);
    say!("  falsche Art: {}, falsche Stufe: {}", result!(DuplicateTokenEx(own, 0, 0, 2, 3, &mut again)), result!(DuplicateTokenEx(own, 0, 0, 4, 2, &mut again)));
    let mut weak = 0;
    say!("  nur ansehen: {}", result!(DuplicateTokenEx(own, 8, 0, 2, 1, &mut weak)));
    say!("  damit verdoppeln: {}, einschränken: {:?}", result!(DuplicateTokenEx(weak, 0, 0, 2, 1, &mut again)), restrict(weak, 0, &[], &[]).err());
    say!("  damit senken: {}, starten: {}", set_level(weak, 0x1000), start(weak, "token-ende"));
    CloseHandle(weak);

    // Stufe senken geht, heben nicht
    let mut low = 0;
    DuplicateTokenEx(own, ALL, 0, 2, 1, &mut low);
    say!("heben: {}, senken: {}, {}", set_level(low, 0x3000), set_level(low, 0x1000), level(low));
    say!("wieder heben: {}, noch tiefer: {}, {}", set_level(low, 0x2000), set_level(low, 0), level(low));
    say!("krumme Stufe: {}, {}", set_level(low, 0x1234), level(low));
    CloseHandle(low);

    // Einschränken
    for (flags, deny, limit) in [(0u32, &[][..], &[][..]), (1, &[], &[]), (0, &[&USERS.0[..]], &[]), (0, &[&NOBODY.0[..]], &[]), (0, &[], &[&NOBODY.0[..]]),
        (1, &[&USERS.0[..], &EVERYONE.0], &[&USERS.0[..], &NOBODY.0]), (8, &[], &[&NOBODY.0[..]])] {
        match restrict(own, flags, deny, limit) {
            Err(error) => say!("einschränken {flags:#x} {} {}: Fehler {error}", deny.len(), limit.len()),
            Ok(new) => {
                let few = flags & 1 == 0 || count(new, 3).parse::<u32>().is_ok_and(|count| count <= 1);
                say!("einschränken {flags:#x} {} {}: eingeschränkt {} {}, Jeder {}, Benutzer {}, Privilegien {few}",
                    deny.len(), limit.len(), IsTokenRestricted(new), count(new, 11), group(new, 2, &EVERYONE.0), group(new, 2, &USERS.0));
                say!("  Niemand {}, Stufe {}, Art {}", group(new, 11, &NOBODY.0), level(new), number(new, 8));
                CloseHandle(new);
            }
        }
    }

    // Vertreten: nur dieser Thread, bis er damit aufhört
    let mut found = 0;
    say!("ohne Vertretung: {}", result!(OpenThreadToken(THREAD, 8, 1, &mut found)));
    let mut folder = [0u16; 300];
    let length = GetTempPathW(300, folder.as_mut_ptr()) as usize;
    let file = format!("{}nyu-token.txt", String::from_utf16_lossy(&folder[..length]));
    let made = CreateFileW(wide(&file).as_ptr(), WRITE, 0, 0, 2, 0x80, 0);
    assert!(made != u64::MAX, "{}", GetLastError());
    CloseHandle(made);
    say!("Dateien: System {} {}, eigene {} {}", open(SYSTEM, READ), open(SYSTEM, WRITE), open(&file, READ), open(&file, WRITE));
    let (event, section, pipe) = (wide("Local\\nyu-token-e"), wide("Local\\nyu-token-s"), wide(r"\\.\pipe\nyu-token"));
    let kept = [CreateEventW(0, 1, 0, event.as_ptr()), CreateFileMappingW(u64::MAX, 0, 4, 0, 4096, section.as_ptr()),
        0];
    // Für jeden Versuch ein eigenes Ende
    let pipes = [0; 10].map(|_| CreateNamedPipeW(pipe.as_ptr(), 3, 0, 20, 512, 512, 0, null()));
    say!("Objekte: {:?}", objects());
    let nobody = restrict(own, 0, &[], &[&NOBODY.0[..]]).unwrap();
    let users = restrict(own, 0, &[], &[&USERS.0[..]]).unwrap();
    let denied = restrict(own, 0, &[&USERS.0[..], &EVERYONE.0], &[]).unwrap();
    let mut low = 0;
    DuplicateTokenEx(own, ALL, 0, 2, 1, &mut low);
    set_level(low, 0x1000);
    for (name, token) in [("nur Niemand", nobody), ("nur Benutzer", users), ("ohne Gruppen", denied), ("niedrig", low)] {
        let begun = result!(ImpersonateLoggedOnUser(token));
        let files = [open(SYSTEM, READ), open(SYSTEM, WRITE), open(&file, READ), open(&file, WRITE)];
        let objects = objects();
        let mut process = 0;
        let mut seen = 0;
        let opened = result!(OpenThreadToken(THREAD, 8, 1, &mut seen));
        let as_user = result!(OpenThreadToken(THREAD, 8, 0, &mut process));
        RevertToSelf();
        say!("vertreten {name}: {begun}, Dateien {files:?}, Token {opened} {as_user}, Art {} {}, Stufe {}", number(seen, 8), number(seen, 9), level(seen));
        say!("  Objekte {objects:?}");
        CloseHandle(seen);
        CloseHandle(process);
    }
    say!("danach: {} {}", open(&file, WRITE), result!(OpenThreadToken(THREAD, 8, 1, &mut found)));
    say!("sich selbst: {}, {}", result!(ImpersonateSelf(2)), { let mut seen = 0; OpenThreadToken(THREAD, 8, 1, &mut seen); let answer = number(seen, 9); CloseHandle(seen); answer });
    say!("ablegen: {}", result!(SetThreadToken(null(), 0)));
    say!("Token zum Starten am Thread: {}", result!(SetThreadToken(null(), own)));
    let mut identify = 0;
    DuplicateToken(own, 1, &mut identify);
    say!("nur ausweisen: {}, Datei {}", result!(SetThreadToken(null(), identify)), open(&file, READ));
    RevertToSelf();
    CloseHandle(identify);

    // Dem ersten Thread eines eingeschränkten Prozesses ein anderes Token mitgeben, ehe er losläuft
    for (name, own_kind, given) in [("stärkeres", nobody, own), ("gleiches", nobody, nobody), ("stärkeres bei niedrig", low, own), ("schwächeres", own, nobody),
        ("anders eingeschränktes", nobody, users), ("nur ohne Gruppen", denied, own)] {
        let mut given_to = 0;
        DuplicateTokenEx(given, ALL, 0, 2, 2, &mut given_to);
        let Ok(made) = launch(own_kind, "token-ende", 4) else { say!("mitgeben {name}: startet nicht"); continue };
        let mut seen = 0;
        let set = result!(SetThreadToken(&made[1], given_to));
        let opened = result!(OpenThreadToken(made[1], 8, 1, &mut seen));
        say!("mitgeben {name}: {set}, {opened}, Vertretung {}", number(seen, 9));
        TerminateProcess(made[0], 0);
        [made[0], made[1], given_to, seen].into_iter().for_each(|handle| { CloseHandle(handle); });
    }

    // Als anderer starten
    let deeper = { let new = restrict(own, 1, &[&USERS.0[..]], &[]).unwrap(); set_level(new, 0x1000); new };
    for (name, token) in [("eigenes", own), ("Vertretung", token), ("niedrig", low), ("ohne Benutzer", deeper), ("nur Niemand", nobody)] {
        say!("starten mit {name}: {}", start(token, &format!("token-kind {} {file}", GetCurrentProcessId())));
    }
    kept[..2].iter().chain(&pipes).for_each(|&handle| assert!(CloseHandle(handle) != 0));
    DeleteFileW(wide(&file).as_ptr());
    [token, nobody, users, denied, low, deeper, own].into_iter().for_each(|token| assert!(CloseHandle(token) != 0));
    core::mem::take(&mut *&raw mut SEEN)
}
/// Was dieses Programm als Kind tut
pub unsafe fn child(mode: &str) -> u32 {
    let Some((id, file)) = mode.strip_prefix("token-kind ").and_then(|rest| rest.split_once(' ')) else { return 0 };
    // Von oben: eigene Stufe / 0x1000, ist es ein eingeschränktes, dann je ein Byte: Datei lesen und schreiben, Elternteil genau ansehen
    let mut own = 0;
    OpenProcessToken(ME, 8, &mut own);
    let level = level(own).trim_start_matches("0x").chars().next().and_then(|digit| digit.to_digit(16)).unwrap_or(15);
    let id = id.parse().unwrap();
    SetLastError(0);
    let parent = if OpenProcess(0x10, 0, id) != 0 { 0 } else { GetLastError() };
    level << 28 | (IsTokenRestricted(own) as u32) << 24 | open(file, READ) << 16 | open(file, WRITE) << 8 | parent
}
