// SPDX-License-Identifier: GPL-2.0-or-later
//! Registry, geteilte Objekte, Konten, Angaben zum System und die kleinen Bibliotheken
use crate::{api::*, say, wide, Random};
use alloc::{string::String, vec, vec::Vec};
use core::ptr::{null, null_mut};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateEventW(security: u64, manual: i32, set: i32, name: *const u16) -> u64;
    fn OpenEventW(access: u32, inherit: i32, name: *const u16) -> u64;
    fn CreateMutexA(security: u64, owned: i32, name: *const u8) -> u64;
    fn ReleaseMutex(mutex: u64) -> i32;
    fn ResumeThread(thread: u64) -> u32;
    fn SuspendThread(thread: u64) -> u32;
    fn MulDiv(a: i32, b: i32, c: i32) -> i32;
    fn GlobalMemoryStatusEx(status: *mut nt::Full) -> i32;
    fn ExpandEnvironmentStringsA(text: *const u8, buffer: *mut u8, size: u32) -> u32;
    fn GetDateFormatW(locale: u32, flags: u32, time: *const [u16; 8], format: *const u16, buffer: *mut u16, size: i32)
        -> i32;
    fn GetTimeFormatW(locale: u32, flags: u32, time: *const [u16; 8], format: *const u16, buffer: *mut u16, size: i32)
        -> i32;
    fn FileTimeToDosDateTime(time: *const nt::Full, date: *mut u16, clock: *mut u16) -> i32;
    fn DosDateTimeToFileTime(date: u16, clock: u16, time: *mut nt::Full) -> i32;
    fn GetLogicalDriveStringsW(size: u32, buffer: *mut u16) -> u32;
    fn CreateFileMappingA(file: u64, security: u64, protection: u32, high: u32, low: u32, name: *const u8) -> u64;
    fn GetCurrentProcess() -> u64;
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn RegCreateKeyExA(parent: u64, name: *const u8, reserved: u32, class: u64, options: u32, access: u32,
        security: u64, result: *mut u64, action: *mut u32) -> u32;
    fn RegOpenKeyExA(parent: u64, name: *const u8, options: u32, access: u32, result: *mut u64) -> u32;
    fn RegCloseKey(key: u64) -> u32;
    fn RegNotifyChangeKeyValue(key: u64, tree: i32, filter: u32, event: u64, later: i32) -> u32;
    fn RegSetValueExA(key: u64, name: *const u8, reserved: u32, kind: u32, data: *const u8, size: u32) -> u32;
    fn RegQueryValueExA(key: u64, name: *const u8, reserved: u64, kind: *mut u32, data: *mut u8, size: *mut u32) -> u32;
    fn RegQueryValueExW(key: u64, name: *const u16, reserved: u64, kind: *mut u32, data: *mut u8, size: *mut u32) -> u32;
    fn RegGetValueA(key: u64, below: *const u8, name: *const u8, flags: u32, kind: *mut u32, data: *mut u8,
        size: *mut u32) -> u32;
    fn RegEnumKeyA(key: u64, index: u32, name: *mut u8, size: u32) -> u32;
    fn RegEnumValueA(key: u64, index: u32, name: *mut u8, size: *mut u32, reserved: u64, kind: *mut u32, data: *mut u8,
        data_size: *mut u32) -> u32;
    fn RegDeleteKeyA(key: u64, name: *const u8) -> u32;
    fn RegDeleteTreeA(key: u64, name: *const u8) -> u32;
    fn RegDeleteValueA(key: u64, name: *const u8) -> u32;
    fn GetUserNameA(buffer: *mut u8, size: *mut u32) -> i32;
    fn OpenProcessToken(process: u64, access: u32, token: *mut u64) -> i32;
    fn LookupPrivilegeValueA(system: *const u8, name: *const u8, result: *mut nt::Full) -> i32;
    fn AdjustTokenPrivileges(token: u64, disable: i32, new: *const u32, length: u32, old: *mut u32, needed: *mut u32)
        -> i32;
    fn GetTokenInformation(token: u64, class: u32, buffer: *mut u8, length: u32, needed: *mut u32) -> i32;
    fn LookupAccountSidW(system: u64, sid: *const u8, name: *mut u16, name_size: *mut u32, domain: *mut u16,
        domain_size: *mut u32, kind: *mut u32) -> i32;
    fn GetFileSecurityW(name: *const u16, parts: u32, descriptor: *mut u8, length: u32, needed: *mut u32) -> i32;
    fn GetSecurityDescriptorOwner(descriptor: *const u8, owner: *mut *const u8, default: *mut i32) -> i32;
    fn EqualSid(a: *const u8, b: *const u8) -> i32;
    fn SystemFunction036(buffer: *mut u8, length: u32) -> u8;
}
/// VARIANT: Art, dann ab `TEXT` der Wert. Mit 32 Bit sind es 16 Bytes, mit 64 Bit 24.
#[repr(C, align(8))]
pub struct Variant([nt::Word; 4]);
const TEXT: usize = 8 / size_of::<nt::Word>();
#[bridge::import]
#[link(name = "oleaut32", kind = "raw-dylib")]
extern "system" {
    #[link_ordinal(4)]
    fn SysAllocStringLen(text: *const u16, length: u32) -> *mut u16;
    #[link_ordinal(6)]
    fn SysFreeString(text: *mut u16);
    #[link_ordinal(7)]
    fn SysStringLen(text: *const u16) -> u32;
    #[link_ordinal(9)]
    fn VariantClear(variant: *mut Variant) -> u32;
    #[link_ordinal(10)]
    fn VariantCopy(target: *mut Variant, source: *const Variant) -> u32;
}
#[bridge::import]
#[link(name = "ole32", kind = "raw-dylib")]
extern "system" {
    fn CoCreateGuid(guid: *mut [u8; 16]) -> u32;
    fn CoCreateInstance(class: *const u8, outer: u64, context: u32, interface: *const u8, result: *mut u64) -> u32;
}
#[bridge::import]
#[link(name = "ws2_32", kind = "raw-dylib")]
extern "system" {
    #[link_ordinal(115)]
    fn WSAStartup(version: u16, data: *mut u8) -> u32;
    #[link_ordinal(11)]
    fn inet_addr(text: *const u8) -> u32;
}

const USER: u64 = 0xffff_ffff_8000_0001;
const MACHINE: u64 = 0xffff_ffff_8000_0002;
const ALL: u32 = 0xf_003f;
const READ: u32 = 0x2_0019;

fn z(text: &str) -> Vec<u8> {
    text.bytes().chain([0]).collect()
}
unsafe fn create(parent: u64, name: &str) -> (u64, u32) {
    let (mut key, mut action) = (0, 0);
    let error = RegCreateKeyExA(parent, z(name).as_ptr(), 0, 0, 0, ALL, 0, &mut key, &mut action);
    assert!(error == 0, "{name}: Fehler {error}");
    (key, action)
}
unsafe fn open(parent: u64, name: &str, access: u32) -> Result<u64, u32> {
    let mut key = 0;
    match RegOpenKeyExA(parent, z(name).as_ptr(), 0, access, &mut key) {
        0 => Ok(key),
        error => Err(error),
    }
}
unsafe fn set(key: u64, name: &str, kind: u32, data: &[u8]) {
    let error = RegSetValueExA(key, z(name).as_ptr(), 0, kind, data.as_ptr(), data.len() as u32);
    assert!(error == 0, "{name}: Fehler {error}");
}
unsafe fn get(key: u64, name: &str) -> Result<(u32, Vec<u8>), u32> {
    let (name, mut kind, mut size) = (z(name), 0, 0);
    match RegQueryValueExA(key, name.as_ptr(), 0, &mut kind, null_mut(), &mut size) {
        0 => {}
        error => return Err(error),
    }
    let mut data = vec![0; size as usize];
    match RegQueryValueExA(key, name.as_ptr(), 0, &mut kind, data.as_mut_ptr(), &mut size) {
        0 => Ok((kind, data)),
        error => Err(error),
    }
}

unsafe fn registry() {
    RegDeleteTreeA(USER, c"Software\\Prüfung".as_ptr().cast());
    let (key, action) = create(USER, r"Software\Prüfung\Eins");
    assert!(action == 1 && create(USER, r"SOFTWARE\prüfung\EINS").1 == 2);
    assert!(open(USER, r"Software\Prüfung\Zwei", READ) == Err(2) && get(key, "fehlt") == Err(2));
    // Jeder Name geht, auch einer, den das Dateisystem nicht mag.
    let names = ["", "Text", r"C:\Ordner\Datei?.txt", "a/b*c|d<e>\"f\"", "100%25", "Punkt.", "Leer ", "ü€😀", "=~x"];
    for (i, name) in names.iter().enumerate() {
        set(key, name, 4, &(i as u32).to_le_bytes());
    }
    for (i, name) in names.iter().enumerate() {
        assert!(get(key, name) == Ok((4, (i as u32).to_le_bytes().into())), "{name}");
    }
    let mut seen: Vec<String> = Vec::new();
    loop {
        let (mut name, mut size, mut kind) = ([0; 100], 100, 0);
        match RegEnumValueA(key, seen.len() as u32, name.as_mut_ptr(), &mut size, 0, &mut kind, null_mut(), null_mut()) {
            0 => seen.push(String::from_utf8(name[..size as usize].into()).unwrap()),
            error => {
                assert!(error == 259);
                break;
            }
        }
    }
    assert!(seen.len() == names.len() && names.iter().all(|name| seen.iter().any(|other| other == name)), "{seen:?}");
    // Text wird als UTF-16 abgelegt, Bytes bleiben Bytes. Überschreiben ersetzt alles.
    set(key, "Text", 1, "Grüße\0".as_bytes());
    assert!(get(key, "Text") == Ok((1, "Grüße\0".into())));
    let (mut units, mut size, name) = ([0u16; 16], 32, wide("text"));
    assert!(RegQueryValueExW(key, name.as_ptr(), 0, null_mut(), units.as_mut_ptr().cast(), &mut size) == 0);
    assert!(size == 12 && units[..6] == wide("Grüße")[..]);
    let mut small = 5;
    assert!(RegQueryValueExW(key, name.as_ptr(), 0, null_mut(), units.as_mut_ptr().cast(), &mut small) == 234);
    assert!(small == 12);
    let mut random = Random(77);
    let block: Vec<u8> = (0..100_000).map(|_| random.below(256) as u8).collect();
    set(key, "Block", 3, &block);
    assert!(get(key, "Block") == Ok((3, block)));
    set(key, "Block", 3, &[]);
    assert!(get(key, "Block") == Ok((3, vec![])));
    // `RegGetValue` ergänzt die 0, setzt Variablen ein und prüft die Art.
    set(key, "Pfad", 2, b"%SystemRoot%\\x");
    let (mut text, mut size, mut kind) = ([0u8; 64], 64, 0);
    let get_value = |flags, text: &mut [u8], size: &mut u32, kind: &mut u32| RegGetValueA(USER,
        c"Software\\Prüfung\\Eins".as_ptr().cast(), c"Pfad".as_ptr().cast(), flags, kind, text.as_mut_ptr(), size);
    assert!(get_value(2, &mut text, &mut size, &mut kind) == 0 && kind == 1);
    assert!(text[..size as usize].eq_ignore_ascii_case(b"C:\\Windows\\x\0"), "{:?}", String::from_utf8_lossy(&text));
    assert!(get_value(0x10, &mut text, &mut 64, &mut kind) == 1630);

    // Schlüssel aufzählen und löschen
    for name in ["Drei", "Vier", "Vier\\Fünf"] {
        RegCloseKey(create(key, name).0);
    }
    let mut keys: Vec<String> = Vec::new();
    let mut name = [0; 64];
    while RegEnumKeyA(key, keys.len() as u32, name.as_mut_ptr(), 64) == 0 {
        keys.push(String::from_utf8_lossy(base::text::slice(name.as_ptr())).into_owned());
    }
    keys.sort();
    assert!(keys == ["Drei", "Vier"], "{keys:?}");
    assert!(RegDeleteKeyA(key, c"Vier".as_ptr().cast()) == 5 && RegDeleteKeyA(key, c"Drei".as_ptr().cast()) == 0);
    // Ein leerer Name meint den Schlüssel selbst, `RegDeleteTree` lässt ihn dann stehen. Gemessen unter Windows.
    let four = open(key, "Vier", READ | 0x1_0000).unwrap();
    assert!(RegDeleteKeyA(four, null()) == 87 && RegDeleteKeyA(four, c"".as_ptr().cast()) == 5);
    assert!(RegDeleteTreeA(four, c"".as_ptr().cast()) == 0 && open(key, "Vier", READ).is_ok() && open(key, r"Vier\Fünf", READ) == Err(2));
    assert!(RegDeleteKeyA(four, c"".as_ptr().cast()) == 0 && open(key, "Vier", READ) == Err(2));
    RegCloseKey(four);
    RegCloseKey(create(key, r"Vier\Fünf").0);
    assert!(RegDeleteTreeA(key, c"Vier".as_ptr().cast()) == 0 && open(key, "Vier", READ) == Err(2));
    // Den gibt es immer.
    assert!(open(USER, r"Software\Microsoft\Windows\CurrentVersion\Run", READ).is_ok());
    assert!(RegDeleteValueA(key, c"Text".as_ptr().cast()) == 0 && get(key, "Text") == Err(2));
    assert!(RegDeleteValueA(key, c"Text".as_ptr().cast()) == 2);
    // Ein Handle nur zum Lesen kann nicht mehr, und ins System schreibt hier niemand.
    let weak = open(USER, r"Software\Prüfung\Eins", READ).unwrap();
    assert!(RegSetValueExA(weak, c"x".as_ptr().cast(), 0, 4, [0; 4].as_ptr(), 4) == 5 && get(weak, "Punkt.").is_ok());
    let mut result = 0;
    let error = RegCreateKeyExA(MACHINE, c"Software\\Prüfung".as_ptr().cast(), 0, 0, 0, ALL, 0, &mut result, null_mut());
    assert!(error == 5, "{error}");
    // `..` und Laufwerke führen nicht aus der Registry hinaus.
    for name in ["..", r"..\..\..\Windows", "C:", r"\\?\C:\Windows"] {
        assert!(open(key, name, READ).is_err(), "{name}");
    }
    assert!(RegCloseKey(weak) == 0 && RegCloseKey(weak) == 6 && RegCloseKey(USER) == 0 && get(weak, "") == Err(6));
    // Mehrere schreiben denselben Wert, gelesen wird immer ein ganzer.
    let threads: Vec<u64> = (1..=4).map(|i| CreateThread(0, 0, writer, i, 0, null_mut())).collect();
    assert!(WaitForMultipleObjects(4, narrow_all(&threads).as_ptr(), 1, 20_000) == 0);
    for thread in threads {
        let mut code = 0;
        assert!(GetExitCodeThread(thread, &mut code) == 1 && code == 7);
    }
    set(key, "bleibt", 1, b"ja\0");
    notices(key);
    say!("Registry: OK");
}
/// Ein anderer Thread schreibt gleich etwas.
#[bridge::callback]
unsafe extern "system" fn soon(key: u64) -> u32 {
    Sleep(50);
    set(key, "später", 4, &[1; 4]);
    7
}
unsafe fn notices(key: u64) {
    const NAMES: u32 = 1;
    const VALUES: u32 = 4;
    let event = CreateEventW(0, 0, 0, null());
    let came = |wait: u32| WaitForSingleObject(event, wait) == 0;
    let ask = |key, tree, filter| assert!(RegNotifyChangeKeyValue(key, tree, filter, event, 1) == 0);
    let watched = open(USER, r"Software\Prüfung\Eins", READ).unwrap();
    for (filter, wait, wanted) in [(0, event, 87), (0x20, event, 87), (VALUES, 0, 6), (VALUES, 0x7654_3210, 6)] {
        assert!(RegNotifyChangeKeyValue(watched, 0, filter, wait, 1) == wanted, "{filter} {wait:x}");
    }
    let blind = open(USER, r"Software\Prüfung\Eins", 1).unwrap();
    assert!(RegNotifyChangeKeyValue(blind, 0, VALUES, event, 1) == 5, "Ohne KEY_NOTIFY");
    // Nur Werte, nur hier: Ein neuer Unterschlüssel und was darin steht, zählen nicht.
    ask(watched, 0, VALUES);
    let (below, _) = create(key, "Unten");
    set(below, "x", 4, &[1; 4]);
    assert!(!came(60), "Meldung ohne Anlass");
    set(key, "x", 4, &[1; 4]);
    assert!(came(5000), "Neuer Wert");
    // Gemeldet wird erst, was man auch lesen kann.
    for i in 0..50u32 {
        ask(watched, 0, VALUES);
        while came(0) {
            ask(watched, 0, VALUES);
        }
        set(key, &alloc::format!("neu {i}"), 4, &[1; 4]);
        assert!(came(5000) && get(key, &alloc::format!("neu {i}")).is_ok(), "Zu früh gemeldet");
    }
    // Was zwischen zwei Aufrufen geschieht, geht nicht verloren.
    set(key, "x", 4, &[2; 4]);
    Sleep(60);
    ask(watched, 0, VALUES);
    assert!(came(5000), "Zwischendurch");
    // Alles darunter, und nur Schlüssel
    let deep = open(USER, r"Software\Prüfung", READ).unwrap();
    ask(deep, 1, NAMES);
    set(below, "x", 4, &[3; 4]);
    assert!(!came(60));
    RegCloseKey(create(below, "Tiefer").0);
    assert!(came(5000), "Schlüssel weiter unten");
    // Wird der Schlüssel geschlossen, bleibt niemand hängen.
    let last = open(USER, r"Software\Prüfung\Eins\Unten", READ).unwrap();
    ask(last, 0, VALUES);
    assert!(!came(30) && RegCloseKey(last) == 0 && came(5000), "Geschlossen");
    // Hier warten, bis der andere Thread schreibt
    let (waiting, thread) = (open(USER, r"Software\Prüfung\Eins", READ).unwrap(), CreateThread(0, 0, soon, key, 0, null_mut()));
    assert!(RegNotifyChangeKeyValue(waiting, 0, VALUES, 0, 0) == 0 && get(key, "später").is_ok());
    assert!(WaitForSingleObject(thread, 5000) == 0);
    // Immer wieder, auch über die Grenze für gleichzeitige Beobachter hinaus
    for i in 0..200u32 {
        let again = open(USER, r"Software\Prüfung\Eins\Unten", READ).unwrap();
        ask(again, 0, VALUES);
        if i % 4 == 0 {
            set(below, "x", 4, &i.to_le_bytes());
        }
        assert!(RegCloseKey(again) == 0 && came(5000), "Runde {i}");
    }
    // Beim Löschen kommt noch eine Meldung. Danach bleibt das Handle unbrauchbar, auch wenn es den Schlüssel wieder gibt.
    ask(below, 0, VALUES);
    assert!(RegDeleteTreeA(key, c"Unten".as_ptr().cast()) == 0 && came(5000), "Beim Löschen");
    assert!(RegNotifyChangeKeyValue(below, 0, VALUES, event, 1) == 1018, "Gelöscht");
    let (new, _) = create(key, "Unten");
    assert!(RegNotifyChangeKeyValue(below, 0, VALUES, event, 1) == 1018, "Gelöscht und neu angelegt");
    ask(new, 0, VALUES);
    set(new, "x", 4, &[4; 4]);
    assert!(came(5000), "Wieder da");
    RegCloseKey(new);
    [below, watched, blind, deep, waiting].iter().for_each(|&key| assert!(RegCloseKey(key) == 0));
    CloseHandle(thread);
    CloseHandle(event);
}
#[bridge::callback]
unsafe extern "system" fn writer(number: u64) -> u32 {
    let key = open(USER, r"Software\Prüfung\Eins", ALL).unwrap();
    for _ in 0..15 {
        set(key, "gemeinsam", 3, &vec![number as u8; 100 * number as usize]);
        let (_, data) = get_whole(key, "gemeinsam");
        assert!(data.len() == 100 * usize::from(data[0]) && data.iter().all(|&byte| byte == data[0]));
    }
    7
}
/// Ohne vorher nach der Größe zu fragen, die ändert sich ständig.
unsafe fn get_whole(key: u64, name: &str) -> (u32, Vec<u8>) {
    let (mut data, mut size, mut kind) = (vec![0; 4096], 4096, 0);
    assert!(RegQueryValueExA(key, z(name).as_ptr(), 0, &mut kind, data.as_mut_ptr(), &mut size) == 0);
    data.truncate(size as usize);
    (kind, data)
}
/// Ein anderer Prozess sieht die Werte auch.
pub unsafe fn foreign() {
    let key = open(USER, r"Software\Prüfung\Eins", READ).unwrap();
    assert!(get(key, "bleibt") == Ok((1, b"ja\0".into())));
    assert!(RegDeleteTreeA(USER, c"Software\\Prüfung".as_ptr().cast()) == 0);
    assert!(open(USER, r"Software\Prüfung", READ) == Err(2) && get(key, "bleibt").is_err());
}

#[bridge::callback]
unsafe extern "system" fn leaves(mutex: u64) -> u32 {
    WaitForSingleObject(mutex, 1000)
}
unsafe fn shared() {
    let name = wide("Local\\Gemeinsam");
    let first = CreateEventW(0, 1, 0, name.as_ptr());
    assert!(first != 0 && GetLastError() == 0);
    let second = CreateEventW(0, 1, 0, wide("Gemeinsam").as_ptr());
    assert!(second != 0 && GetLastError() == 183);
    let third = OpenEventW(0x1f_0003, 0, wide("Global\\Gemeinsam").as_ptr());
    assert!(SetEvent(second) == 1 && WaitForSingleObject(first, 0) == 0 && WaitForSingleObject(third, 0) == 0);
    [first, second, third].iter().for_each(|&handle| assert!(CloseHandle(handle) == 1));
    assert!(OpenEventW(0x1f_0003, 0, name.as_ptr()) == 0 && GetLastError() == 2);
    let mutex = CreateMutexA(0, 1, null());
    let mut id = 0;
    let thread = CreateThread(0, 0, leaves, mutex, 4, &mut id); // angehalten
    assert!(ReleaseMutex(mutex) == 1 && ReleaseMutex(mutex) == 0 && GetLastError() == 288);
    assert!(WaitForSingleObject(thread, 20) == 258 && SuspendThread(thread) == 1 && ResumeThread(thread) == 2);
    assert!(WaitForSingleObject(thread, 20) == 258 && ResumeThread(thread) == 1);
    assert!(WaitForSingleObject(thread, 5000) == 0 && WaitForSingleObject(mutex, 0) == 0x80);
    assert!(SuspendThread(thread) == u32::MAX && GetLastError() == 5);
    // Mehr als 8192 gleichzeitig gibt es nicht, einen hat er noch von eben. Losgelassene zählen nicht mit.
    let mut many = [0; 8193];
    many.iter_mut().for_each(|mutex| *mutex = CreateMutexA(0, 1, null()));
    let count = many.iter().take_while(|&&mutex| mutex != 0).count();
    assert!(count == 8191 && GetLastError() == 1450, "{count} {}", GetLastError());
    assert!(ReleaseMutex(many[0]) == 1 && WaitForSingleObject(many[0], 0) == 0);
    many[..count].iter().for_each(|&mutex| assert!(CloseHandle(mutex) == 1));
    let mutex = CreateMutexA(0, 1, null());
    assert!(mutex != 0 && CloseHandle(mutex) == 1);
    say!("Geteiltes: OK");
}

unsafe fn accounts() {
    let (mut name, mut size) = ([0u8; 32], 32);
    assert!(GetUserNameA(name.as_mut_ptr(), &mut size) == 1 && name[..size as usize] == *b"Nutzer\0");
    let (mut token, mut privilege) = (0, 0);
    assert!(OpenProcessToken(GetCurrentProcess(), 0x28, &mut token) == 1);
    assert!(LookupPrivilegeValueA(null(), c"SeDebugPrivilege".as_ptr().cast(), &mut privilege) == 1 && privilege == 20);
    assert!(LookupPrivilegeValueA(null(), c"SeUnsinn".as_ptr().cast(), &mut privilege) == 0);
    // Erfolg, aber `GetLastError` sagt, dass es das Privileg nicht gibt.
    let wanted = [1, 20, 0, 2];
    assert!(AdjustTokenPrivileges(token, 0, wanted.as_ptr(), 0, null_mut(), null_mut()) == 1 && GetLastError() == 1300);
    let (mut user, mut needed) = ([0u64; 16], 0);
    assert!(GetTokenInformation(token, 1, user.as_mut_ptr().cast(), 128, &mut needed) == 1);
    let sid = user[0] as *const u8;
    let (mut account, mut domain, mut sizes, mut kind) = ([0u16; 32], [0u16; 32], [32, 32], 0);
    let [size, domain_size] = &mut sizes;
    assert!(LookupAccountSidW(0, sid, account.as_mut_ptr(), size, domain.as_mut_ptr(), domain_size, &mut kind) == 1);
    assert!(account[..7] == wide("Nutzer")[..] && kind == 1);
    // Eigene Dateien gehören dem Benutzer.
    let (mut rights, mut owner, mut default) = ([0u8; 512], null(), 0);
    let home = wide(r"C:\Benutzer\Nutzer\Registry");
    assert!(GetFileSecurityW(home.as_ptr(), 1, rights.as_mut_ptr(), 10, &mut needed) == 0 && GetLastError() == 122);
    assert!(GetFileSecurityW(home.as_ptr(), 1, rights.as_mut_ptr(), 512, &mut needed) == 1);
    assert!(GetSecurityDescriptorOwner(rights.as_ptr(), &mut owner, &mut default) == 1 && EqualSid(owner, sid) == 1);
    let mut random = [[0u8; 600]; 2];
    assert!(random.iter_mut().all(|bytes| SystemFunction036(bytes.as_mut_ptr(), 600) == 1) && random[0] != random[1]);
    assert!(random[0][512..].iter().any(|&byte| byte != 0));
    say!("Konten: OK");
}

unsafe fn small_things() {
    for (a, b, c, wanted) in [(7, 3, 2, 11), (-7, 3, 2, -11), (7, -3, -2, 11), (i32::MAX, 2, 2, i32::MAX), (1, 1, 3, 0),
        (2, 1, 3, 1), (i32::MAX, i32::MAX, 1, -1), (1, 1, 0, -1)] {
        assert!(MulDiv(a, b, c) == wanted, "{a} * {b} / {c}: {}", MulDiv(a, b, c));
    }
    let mut status = [0u64; 8];
    assert!(GlobalMemoryStatusEx(status.as_mut_ptr()) == 0);
    status[0] = 64;
    assert!(GlobalMemoryStatusEx(status.as_mut_ptr()) == 1 && status[1] > status[2] && status[0] >> 32 <= 100);
    let mut text = [0u8; 64];
    let used = ExpandEnvironmentStringsA(c"%x%% %SystemRoot%%".as_ptr().cast(), text.as_mut_ptr(), 64) as usize;
    assert!(text[..used].eq_ignore_ascii_case(b"%x%% C:\\Windows%\0"), "{}", String::from_utf8_lossy(&text));
    let time = [2026, 3, 0, 1, 9, 5, 7, 0]; // ein Sonntag
    for (is_time, flags, format, wanted) in [(false, 0, None, "01.03.2026"), (false, 2, None, "Sonntag, 1. März 2026"),
        (false, 0, Some("ddd, d'. Tag im' MMM ''yy"), "So, 1. Tag im Mrz 26"), (false, 0, Some("'a''b' d '''yy' ''''"), "a'b 1 'yy '"), (true, 0, None, "09:05:07"),
        (true, 2, None, "09:05"), (true, 0, Some("H.mm"), "9.05")] {
        let (mut text, format) = ([0u16; 64], format.map(wide));
        let format = format.as_ref().map_or(null(), |format| format.as_ptr());
        let call = if is_time { GetTimeFormatW } else { GetDateFormatW };
        let used = call(0x400, flags, &time, format, text.as_mut_ptr(), 64) as usize;
        assert!(text[..used] == wide(wanted)[..], "{}", String::from_utf16_lossy(&text));
        assert!(call(0x400, flags, &time, format, null_mut(), 0) as usize == used);
        assert!(call(0x400, flags, &time, format, text.as_mut_ptr(), used as i32 - 1) == 0 && GetLastError() == 122);
    }
    let (mut moment, mut date, mut clock) = (0, 0, 0);
    SystemTimeToFileTime(&time, &mut moment);
    assert!(FileTimeToDosDateTime(&moment, &mut date, &mut clock) == 1);
    assert!((date, clock) == (46 << 9 | 3 << 5 | 1, 9 << 11 | 5 << 5 | 4)); // auf 8 Sekunden gerundet
    let mut back = 0;
    assert!(DosDateTimeToFileTime(date, clock, &mut back) == 1 && back == moment + 10_000_000);
    let mut drives = [7u16; 200];
    let used = GetLogicalDriveStringsW(200, drives.as_mut_ptr()) as usize;
    assert!(used >= 4 && used % 4 == 0 && drives[..4] == [67, 58, 92, 0] && drives[used] == 0);
    // Gemeinsamer Speicher ist nie ausführbar. Alles Übrige dazu prüft fremd/prozesse.c.
    assert!(CreateFileMappingA(u64::MAX, 0, 0x40, 0, 4096, null()) == 0 && GetLastError() == 1655);

    // Texte und Werte von Automation: Kopien sind unabhängig, auch mit 0 mitten im Text.
    let text = SysAllocStringLen([65, 0, 66].as_ptr(), 3);
    assert!(SysStringLen(text) == 3 && core::slice::from_raw_parts(text, 4) == [65, 0, 66, 0] && SysStringLen(null()) == 0);
    let (mut source, mut target) = (Variant([8, 0, 0, 0]), Variant([3, 5, 0, 0]));
    source.0[TEXT] = text as nt::Word;
    assert!(VariantCopy(&mut target, &source) == 0 && target.0[TEXT] != source.0[TEXT] && target.0[0] as u16 == 8);
    SysFreeString(text);
    let copy = core::slice::from_raw_parts(target.0[TEXT] as *const u16, 4);
    assert!(copy == [65, 0, 66, 0] && VariantClear(&mut target) == 0 && target.0[0] as u16 == 0);
    let (mut guid, mut object) = ([0; 16], 7);
    assert!(CoCreateGuid(&mut guid) == 0 && guid[7] >> 4 == 4 && guid[8] >> 6 == 2);
    assert!(CoCreateInstance(guid.as_ptr(), 0, 1, guid.as_ptr(), &mut object) == 0x8004_01f0 && object == 0);

    // Verbindungen prüft `net`.
    let mut data = [0u8; 408];
    assert!(WSAStartup(0x202, data.as_mut_ptr()) == 0 && data[..4] == [2, 2, 2, 2]);
    for (text, wanted) in [(c"192.0.2.7", [192, 0, 2, 7]), (c"0x7f.1", [127, 0, 0, 1]), (c"010.0.0.1", [8, 0, 0, 1]),
        (c"256.0.0.1", [255; 4]), (c"1.2.3.4.5", [255; 4]), (c"rechner.example", [255; 4]), (c"+1", [255; 4])] {
        assert!(inet_addr(text.as_ptr().cast()).to_ne_bytes() == wanted, "{text:?}");
    }
    say!("Kleinigkeiten: OK");
}

pub unsafe fn run() {
    registry();
    shared();
    accounts();
    small_things();
}
