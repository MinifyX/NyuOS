// SPDX-License-Identifier: GPL-2.0-or-later
//! Dienste einrichten, starten, beenden und abstürzen lassen. `serve` ist das Programm, das in ihnen läuft, alles andere ruft
//! der Kernel-Selbsttest als Administrator oder gewöhnlicher Benutzer auf. Fehlernummern nach der Doku von Microsoft.
use crate::services::w;
use alloc::{format, string::String, vec, vec::Vec};
use core::{ptr::{null, null_mut}, sync::atomic::{AtomicU32, AtomicU64, Ordering::SeqCst}};

#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn OpenSCManagerW(machine: *const u16, database: *const u16, access: u32) -> usize;
    fn OpenServiceW(manager: usize, name: *const u16, access: u32) -> usize;
    fn CloseServiceHandle(handle: usize) -> i32;
    fn CreateServiceW(manager: usize, name: *const u16, display: *const u16, access: u32, kind: u32, start: u32, error: u32, path: *const u16,
        group: *const u16, tag: *mut u32, needs: *const u16, account: *const u16, password: *const u16) -> usize;
    fn DeleteService(service: usize) -> i32;
    fn StartServiceW(service: usize, count: u32, words: *const *const u16) -> i32;
    fn ControlService(service: usize, code: u32, status: *mut u32) -> i32;
    fn QueryServiceStatusEx(service: usize, level: u32, buffer: *mut u8, size: u32, needed: *mut u32) -> i32;
    fn QueryServiceConfigW(service: usize, buffer: *mut u8, size: u32, needed: *mut u32) -> i32;
    fn QueryServiceConfig2W(service: usize, level: u32, buffer: *mut u8, size: u32, needed: *mut u32) -> i32;
    fn ChangeServiceConfigW(service: usize, kind: u32, start: u32, error: u32, path: *const u16, group: *const u16, tag: *mut u32,
        needs: *const u16, account: *const u16, password: *const u16, display: *const u16) -> i32;
    fn ChangeServiceConfig2W(service: usize, level: u32, info: *const u8) -> i32;
    fn EnumDependentServicesW(service: usize, state: u32, buffer: *mut u8, size: u32, needed: *mut u32, count: *mut u32) -> i32;
    fn StartServiceCtrlDispatcherW(table: *const [usize; 2]) -> i32;
    fn RegisterServiceCtrlHandlerExW(name: *const u16, handler: usize, argument: usize) -> usize;
    fn RegisterServiceCtrlHandlerW(name: *const u16, handler: usize) -> usize;
    fn SetServiceStatus(handle: usize, status: *const u32) -> i32;
    fn GetUserNameW(buffer: *mut u16, size: *mut u32) -> i32;
    fn RegCreateKeyExW(parent: u64, name: *const u16, reserved: u32, class: u64, options: u32, access: u32, security: u64, key: *mut u64,
        new: *mut u32) -> u32;
    fn RegCloseKey(key: u64) -> u32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLastError() -> u32;
    fn GetTickCount64() -> nt::Full;
    fn Sleep(milliseconds: u32);
    fn ExitProcess(code: u32) -> !;
    fn GetEnvironmentVariableW(name: *const u16, buffer: *mut u16, size: u32) -> u32;
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: u64, disposition: u32, flags: u32, template: u64) -> u64;
    fn ReadFile(file: u64, buffer: *mut u8, length: u32, count: *mut u32, overlapped: u64) -> i32;
    fn WriteFile(file: u64, buffer: *const u8, length: u32, count: *mut u32, overlapped: u64) -> i32;
    fn CloseHandle(handle: u64) -> i32;
    fn DeleteFileW(name: *const u16) -> i32;
    fn CreateNamedPipeW(name: *const u16, mode: u32, kind: u32, most: u32, out: u32, into: u32, wait: u32,
        security: *const [nt::Word; 3]) -> u64;
}

const PROGRAM: &str = r"C:\Programme\pruefung.exe";
const ALL: u32 = 0xf01ff;
const STOPPED: u32 = 1;
const START_PENDING: u32 = 2;
const STOP_PENDING: u32 = 3;
const RUNNING: u32 = 4;
const PAUSED: u32 = 7;

// ---- Das Programm im Dienst

/// Was ein Dienst erlebt, schreibt er hierhin. Der Ordner ist seine Umgebungsvariable TEMP.
unsafe fn note(name: &str, text: &str) {
    const APPEND: u32 = 4;
    let mut folder = [0u16; 260];
    let length = GetEnvironmentVariableW(w("TEMP").as_ptr(), folder.as_mut_ptr(), 260) as usize;
    let path = w(&format!(r"{}\dienst-{name}.txt", String::from_utf16_lossy(&folder[..length])));
    let file = CreateFileW(path.as_ptr(), APPEND, 3, 0, 4, 0, 0);
    assert!(file != u64::MAX, "{name} schreibt nicht: {}", GetLastError());
    let (text, mut count) = (format!("{text}\n"), 0);
    WriteFile(file, text.as_ptr(), text.len() as u32, &mut count, 0);
    CloseHandle(file);
}
/// Zustand je Dienst: Handle, letzter Auftrag
static HANDLES: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
static ORDERS: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
unsafe fn report(which: usize, state: u32, error: u32) {
    /// Anhalten, Pause, Ausschalten und geänderte Angaben
    const ACCEPTS: u32 = 1 | 2 | 4 | 8;
    let accepts = if state == RUNNING || state == PAUSED { ACCEPTS } else { 0 };
    let pending = state == START_PENDING || state == STOP_PENDING;
    let status = [0x10 << which, state, accepts, error, 0, u32::from(pending), if pending { 1000 } else { 0 }];
    assert!(SetServiceStatus(HANDLES[which].load(SeqCst) as usize, status.as_ptr()) != 0, "Zustand {state}: {}", GetLastError());
}
#[bridge::callback]
unsafe extern "system" fn handler(code: u32, _event: u32, _data: u64, which: usize) -> u32 {
    ORDERS[which].store(code, SeqCst);
    0
}
unsafe extern "system" fn main_first(count: u32, words: *const *const u16) {
    work(0, count, words);
}
unsafe extern "system" fn main_second(count: u32, words: *const *const u16) {
    work(1, count, words);
}
unsafe fn work(which: usize, count: u32, words: *const *const u16) {
    let words: Vec<String> = (0..count as usize).map(|i| String::from_utf16_lossy(base::text::slice(words.add(i).read()))).collect();
    let name = words[0].clone();
    ORDERS[which].store(0, SeqCst);
    let handle = RegisterServiceCtrlHandlerExW(w(&name).as_ptr(), handler as *const () as usize, which);
    assert!(handle != 0, "Anmelden: {}", GetLastError());
    HANDLES[which].store(handle as u64, SeqCst);
    report(which, START_PENDING, 0);
    let (mut user, mut size) = ([0u16; 64], 64);
    GetUserNameW(user.as_mut_ptr(), &mut size);
    let user = String::from_utf16_lossy(&user[..size as usize - 1]);
    // Auch ohne Anmeldung gibt es einen eigenen Zweig der Registry. In den gemeinsamen darf nur, wer Administrator ist.
    let key = |root: u64, name: &str| {
        let (mut key, mut new) = (0, 0);
        let error = RegCreateKeyExW(root, w(name).as_ptr(), 0, 0, 0, 0x2001f, 0, &mut key, &mut new);
        if error == 0 {
            RegCloseKey(key);
        }
        error
    };
    note(&name, &format!("{} als {user}, eigene {}, gemeinsame {}", words.join("|"), key(0x8000_0001, r"Software\Dienst"), key(0x8000_0002, r"Software\Dienst")));
    report(which, RUNNING, 0);
    loop {
        match ORDERS[which].swap(0, SeqCst) {
            0 => Sleep(5),
            1 => break report(which, STOPPED, 0),
            2 => report(which, PAUSED, 0),
            3 => report(which, RUNNING, 0),
            5 => {
                note(&name, "PC geht aus");
                break report(which, STOPPED, 0);
            }
            200 => ExitProcess(3),
            201 => break report(which, STOPPED, 1234),
            code => note(&name, &format!("Auftrag {code}")),
        }
    }
}
/// `names`: ein Name oder zwei, die sich das Programm teilen
pub unsafe fn serve(names: &str) -> u32 {
    let names: Vec<Vec<u16>> = names.split_whitespace().map(w).collect();
    let mains = [main_first as *const () as usize, main_second as *const () as usize];
    let mut table: Vec<[usize; 2]> = names.iter().zip(mains).map(|(name, main)| [name.as_ptr() as usize, main]).collect();
    table.push([0; 2]);
    if StartServiceCtrlDispatcherW(table.as_ptr()) != 0 { 0 } else { GetLastError() }
}

// ---- Verwalten

unsafe fn manager(access: u32) -> usize {
    let manager = OpenSCManagerW(null(), null(), access);
    assert!(manager != 0, "Verwaltung: {}", GetLastError());
    manager
}
struct New<'a> {
    name: &'a str,
    display: Option<&'a str>,
    kind: u32,
    start: u32,
    path: &'a str,
    needs: &'a str,
    account: Option<&'a str>,
}
impl Default for New<'_> {
    fn default() -> Self {
        New { name: "", display: None, kind: 0x10, start: 3, path: "", needs: "", account: None }
    }
}
unsafe fn create(manager: usize, new: New) -> Result<usize, u32> {
    let texts = [new.display, new.account].map(|text| text.map(w));
    let [display, account] = texts.each_ref().map(|text| text.as_ref().map_or(null(), |text| text.as_ptr()));
    let path = if new.path.is_empty() { format!("\"{PROGRAM}\" dienst {}", new.name) } else { new.path.into() };
    let needs = w(new.needs);
    let service = CreateServiceW(manager, w(new.name).as_ptr(), display, ALL, new.kind, new.start, 1, w(&path).as_ptr(), null(), null_mut(),
        needs.as_ptr(), account, null());
    if service != 0 { Ok(service) } else { Err(GetLastError()) }
}
unsafe fn result(answer: i32) -> u32 {
    if answer != 0 { 0 } else { GetLastError() }
}
unsafe fn start(service: usize, words: &[&str]) -> u32 {
    let words: Vec<Vec<u16>> = words.iter().map(|word| w(word)).collect();
    let places: Vec<*const u16> = words.iter().map(|word| word.as_ptr()).collect();
    result(StartServiceW(service, places.len() as u32, places.as_ptr()))
}
unsafe fn control(service: usize, code: u32) -> u32 {
    let mut status = [0; 7];
    result(ControlService(service, code, status.as_mut_ptr()))
}
unsafe fn status(service: usize) -> [u32; 9] {
    let (mut status, mut needed) = ([0; 9], 0);
    assert!(QueryServiceStatusEx(service, 0, status.as_mut_ptr().cast(), 36, &mut needed) != 0, "Zustand: {}", GetLastError());
    status
}
/// Wartet, bis ein Dienst so weit ist, und liefert seinen Zustand.
unsafe fn reach(service: usize, what: &str, fits: impl Fn(&[u32; 9]) -> bool) -> [u32; 9] {
    let begin = GetTickCount64();
    loop {
        let status = status(service);
        if fits(&status) {
            return status;
        }
        assert!(GetTickCount64() - begin < 8000, "{what}: {status:?}");
        Sleep(5);
    }
}
unsafe fn state(service: usize, what: &str, wanted: u32) -> [u32; 9] {
    reach(service, what, |status| status[1] == wanted)
}
/// Hält ihn an, löscht ihn und schließt ihn.
unsafe fn clear(service: usize) {
    if status(service)[1] != STOPPED {
        assert!(control(service, 1) == 0, "Anhalten: {}", GetLastError());
        state(service, "Ende", STOPPED);
    }
    assert!(DeleteService(service) != 0, "Löschen: {}", GetLastError());
    CloseServiceHandle(service);
}
unsafe fn notes(folder: &str, name: &str) -> String {
    let path = w(&format!(r"{folder}\dienst-{name}.txt"));
    let file = CreateFileW(path.as_ptr(), 0x8000_0000, 3, 0, 3, 0, 0);
    if file == u64::MAX {
        return String::new();
    }
    let (mut text, mut count) = (vec![0; 8192], 0);
    ReadFile(file, text.as_mut_ptr(), 8192, &mut count, 0);
    CloseHandle(file);
    String::from_utf8_lossy(&text[..count as usize]).into_owned()
}
const TEMP: &str = r"C:\Windows\Temp";
unsafe fn again(name: &str) {
    DeleteFileW(w(&format!(r"{TEMP}\dienst-{name}.txt")).as_ptr());
}

/// Ein Dienst wie „EventLog" bei Windows, damit `services::look` dasselbe sieht
unsafe fn copy_of_windows(manager: usize) {
    let service = CreateServiceW(manager, w("EventLog").as_ptr(), w("Windows-Ereignisprotokoll").as_ptr(), ALL, 0x20, 2, 1,
        w(&format!("{PROGRAM} dienst-protokoll")).as_ptr(), w("Event Log").as_ptr(), null_mut(), null(), w(r"NT AUTHORITY\LocalService").as_ptr(), null());
    assert!(service != 0, "EventLog: {}", GetLastError());
    let steps = [[1u32, 60_000], [1, 120_000], [0, 0]];
    let about = [w("Verwaltet Ereignisse").leak().as_ptr() as usize];
    let failure = [86_400usize, 0, 0, 3, steps.as_ptr() as usize];
    let rights = w("SeChangeNotifyPrivilege\0SeImpersonatePrivilege\0SeAuditPrivilege\0");
    let rights = [rights.as_ptr() as usize];
    let one = [1usize];
    for (level, info) in [(1, about.as_ptr()), (2, failure.as_ptr()), (6, rights.as_ptr()), (4, one.as_ptr()), (5, one.as_ptr())] {
        assert!(ChangeServiceConfig2W(service, level, info.cast()) != 0, "Stufe {level}: {}", GetLastError());
    }
    let hangs = create(manager, New { name: "NyuLiest", needs: "EventLog\0", ..New::default() }).unwrap();
    assert!(start(service, &[]) == 0, "EventLog startet nicht: {}", GetLastError());
    state(service, "EventLog", RUNNING);
    CloseServiceHandle(hangs);
    CloseServiceHandle(service);
}
/// Läuft in dem nachgestellten Protokolldienst und meldet dasselbe wie das Original.
unsafe extern "system" fn main_protocol(_: u32, _: usize) {
    static HANDLE: AtomicU64 = AtomicU64::new(0);
    unsafe extern "system" fn handler(code: u32) {
        if matches!(code, 1 | 5) {
            SetServiceStatus(HANDLE.load(SeqCst) as usize, [0x30u32, STOPPED, 0, 0, 0, 0, 0].as_ptr());
        }
    }
    let handle = RegisterServiceCtrlHandlerW(w("EventLog").as_ptr(), handler as *const () as usize);
    HANDLE.store(handle as u64, SeqCst);
    SetServiceStatus(handle, [0x30u32, RUNNING, 0x205, 0, 0, 0, 0].as_ptr());
}
pub unsafe fn protocol() -> u32 {
    let name = w("EventLog");
    let table = [[name.as_ptr() as usize, main_protocol as *const () as usize], [0; 2]];
    result(StartServiceCtrlDispatcherW(table.as_ptr()))
}

/// Als Administrator
pub unsafe fn manage() {
    let manager = manager(0xf003f);
    again("NyuProbe");
    let new = |name| New { name, ..New::default() };
    // Was nicht geht
    for (wanted, new) in [(123, new("")), (123, new(r"a\b")), (50, New { kind: 1, ..new("NyuTreiber") }), (87, New { kind: 0x30, ..new("NyuArt") }),
        (87, New { start: 0, ..new("NyuStart") }), (1057, New { account: Some(r".\Nutzer"), ..new("NyuKonto") }), (1059, New { needs: "NyuKreis\0", ..new("NyuKreis") })] {
        let name = new.name;
        assert!(create(manager, new) == Err(wanted), "„{name}\" sollte {wanted} sein, war {}", GetLastError());
    }

    // Einer allein: starten, fragen, anhalten
    let probe = create(manager, New { display: Some("Nyu-Probe"), ..new("NyuProbe") }).unwrap();
    assert!(create(manager, new("nyuprobe")) == Err(1073));
    assert!(create(manager, New { display: Some("NYU-PROBE"), ..new("NyuAnders") }) == Err(1078));
    assert!(status(probe)[..4] == [0x10, STOPPED, 0, 1077] && control(probe, 1) == 1062);
    assert!(start(probe, &["eins", "zwei ü", ""]) == 0, "Start: {}", GetLastError());
    let first = state(probe, "Start", RUNNING);
    assert!(first[0] == 0x10 && first[2] == 15 && first[7] != 0 && start(probe, &[]) == 1056, "{first:?}");
    assert!(notes(TEMP, "NyuProbe") == "NyuProbe|eins|zwei ü| als SYSTEM, eigene 0, gemeinsame 0\n", "{}", notes(TEMP, "NyuProbe"));
    assert!(control(probe, 2) == 0);
    state(probe, "Pause", PAUSED);
    assert!(control(probe, 3) == 0);
    state(probe, "Weiter", RUNNING);
    assert!(control(probe, 4) == 0 && control(probe, 6) == 0 && control(probe, 130) == 0);
    // Ausschalten sagt nur das System an, und diese Nachricht will er nicht.
    assert!(control(probe, 5) == 87 && control(probe, 7) == 1052, "{}", GetLastError());
    let begin = GetTickCount64();
    while !notes(TEMP, "NyuProbe").contains("Auftrag 130") {
        assert!(GetTickCount64() - begin < 5000, "Aufträge: {}", notes(TEMP, "NyuProbe"));
        Sleep(5);
    }

    // Er stürzt ab: erst ohne, dann mit Neustart
    assert!(control(probe, 200) == 0 || GetLastError() == 1067, "{}", GetLastError());
    let crashed = state(probe, "Absturz", STOPPED);
    assert!(crashed[3] == 1067 && crashed[7] == 0, "{crashed:?}");
    let steps = [[1u32, 50]];
    let failure = [60usize, 0, 0, 1, steps.as_ptr() as usize];
    assert!(ChangeServiceConfig2W(probe, 2, failure.as_ptr().cast()) != 0);
    assert!(start(probe, &[]) == 0);
    let before = state(probe, "zweiter Start", RUNNING);
    control(probe, 200);
    let after = reach(probe, "Neustart", |status| status[1] == RUNNING && status[7] != before[7]);
    assert!(after[7] != 0);
    // Mit einer Fehlernummer zu enden, ist kein Absturz.
    assert!(control(probe, 201) == 0);
    let failed = state(probe, "Fehler", STOPPED);
    Sleep(200);
    assert!(failed[3] == 1234 && status(probe)[1] == STOPPED, "{failed:?}");
    // Es sei denn, das ist so eingestellt.
    assert!(ChangeServiceConfig2W(probe, 4, [1u32].as_ptr().cast()) != 0 && start(probe, &[]) == 0);
    let before = state(probe, "dritter Start", RUNNING);
    assert!(control(probe, 201) == 0);
    reach(probe, "Neustart nach Fehler", |status| status[1] == RUNNING && status[7] != before[7]);

    // Einer braucht den anderen
    let hangs = create(manager, New { needs: "NyuProbe\0", ..new("NyuHaengt") }).unwrap();
    assert!(control(probe, 1) == 0);
    state(probe, "Halt", STOPPED);
    assert!(start(hangs, &[]) == 0, "abhängig: {}", GetLastError());
    state(hangs, "abhängig", RUNNING);
    state(probe, "davor", RUNNING);
    assert!(control(probe, 1) == 1051);
    let (mut list, mut needed, mut count) = (vec![0u64; 512], 0, 0);
    assert!(EnumDependentServicesW(probe, 1, list.as_mut_ptr().cast(), 4096, &mut needed, &mut count) != 0 && count == 1);
    assert!(String::from_utf16_lossy(base::text::slice(list[0] as *const u16)) == "NyuHaengt");
    // Andersherum wäre es ein Kreis.
    let keep = u32::MAX;
    let change = |service, needs: Option<&str>, start, display: Option<&str>| {
        let [needs, display] = [needs, display].map(|text| text.map(w));
        let place = |text: &Option<Vec<u16>>| text.as_ref().map_or(null(), |text| text.as_ptr());
        result(ChangeServiceConfigW(service, keep, start, keep, null(), null(), null_mut(), place(&needs), null(), null(), place(&display)))
    };
    assert!(change(probe, Some("NyuHaengt\0"), keep, None) == 1059);
    assert!(change(hangs, Some("NyuFehlt\0"), keep, None) == 0 && control(hangs, 1) == 0);
    state(hangs, "Halt", STOPPED);
    assert!(start(hangs, &[]) == 1075, "{}", GetLastError());
    clear(hangs);

    // Ändern und ausgeschaltet
    assert!(change(probe, None, 4, Some("Anderer Name")) == 0 && control(probe, 1) == 0);
    state(probe, "Halt", STOPPED);
    assert!(start(probe, &[]) == 1058);
    // Mit 32 Bit stehen die drei Zahlen am Anfang einzeln, die Texte also eine Stelle weiter hinten.
    let mut config: Vec<nt::Word> = vec![0; 8192 / size_of::<nt::Word>()];
    let ahead = usize::from(size_of::<nt::Word>() == 4);
    assert!(QueryServiceConfigW(probe, config.as_mut_ptr().cast(), 8192, &mut needed) != 0);
    let text = |at: usize| String::from_utf16_lossy(base::text::slice(config[at + ahead] as *const u16));
    assert!(config.as_ptr().cast::<[u32; 2]>().read() == [0x10, 4] && text(2).ends_with("dienst NyuProbe") && text(6) == "LocalSystem" && text(7) == "Anderer Name");
    assert!(QueryServiceConfig2W(probe, 2, config.as_mut_ptr().cast(), 8192, &mut needed) != 0 && config[0] as u32 == 60 && config[3] as u32 == 1);
    assert!((config[4] as *const [u32; 2]).read() == [1, 50]);

    // Gelöscht ist er erst, wenn ihn niemand mehr offen hat. Danach ist der Name sofort wieder frei.
    let second = OpenServiceW(manager, w("NyuProbe").as_ptr(), ALL);
    assert!(second != 0 && DeleteService(probe) != 0 && result(DeleteService(second)) == 1072 && start(second, &[]) == 1072);
    CloseServiceHandle(probe);
    assert!(create(manager, new("NyuProbe")) == Err(1072));
    CloseServiceHandle(second);
    assert!(OpenServiceW(manager, w("NyuProbe").as_ptr(), 4) == 0 && GetLastError() == 1060);
    clear(create(manager, new("NyuProbe")).unwrap());

    // Kein Dienst oder gar kein Programm
    let wrong = create(manager, New { path: r"C:\Programme\hallo.exe", ..new("NyuFalsch") }).unwrap();
    assert!(start(wrong, &[]) == 1053 && status(wrong)[1] == STOPPED, "{}", GetLastError());
    clear(wrong);
    let missing = create(manager, New { path: r"C:\gibt\es nicht.exe", ..new("NyuNichts") }).unwrap();
    assert!(matches!(start(missing, &[]), 2 | 3) && status(missing)[1] == STOPPED);
    clear(missing);

    // Zwei in einem Programm
    let path = format!("{PROGRAM} dienst NyuEins NyuZwei");
    let pair = ["NyuEins", "NyuZwei"].map(|name| create(manager, New { kind: 0x20, path: &path, ..new(name) }).unwrap());
    let seen = pair.map(|service| {
        assert!(start(service, &[]) == 0, "zu zweit: {}", GetLastError());
        state(service, "zu zweit", RUNNING)
    });
    assert!(seen[0][7] == seen[1][7] && seen[1][0] == 0x20, "{seen:?}");
    assert!(control(pair[0], 1) == 0);
    state(pair[0], "einer hält", STOPPED);
    assert!(status(pair[1])[1] == RUNNING);
    for service in pair {
        clear(service);
    }

    // Ein Konto mit weniger Rechten
    const HOME: &str = r"C:\Windows\ServiceProfiles\LocalService\AppData\Local\Temp";
    DeleteFileW(w(&format!(r"{HOME}\dienst-NyuWenig.txt")).as_ptr());
    // Die Vermittlung gibt es immer. Fast jeder fremde Dienst braucht sie, wie dieser.
    let small = create(manager, New { account: Some(r"NT AUTHORITY\LocalService"), needs: "RPCSS\0", ..new("NyuWenig") }).unwrap();
    let broker = OpenServiceW(manager, w("rpcss").as_ptr(), 0x8d);
    let seen = status(broker);
    assert!(broker != 0 && seen[..2] == [0x20, RUNNING] && seen[7] != 0 && control(broker, 4) == 0, "{seen:?} {}", GetLastError());
    CloseServiceHandle(broker);
    assert!(OpenServiceW(manager, w("RpcSs").as_ptr(), ALL) == 0 && GetLastError() == 5 && create(manager, new("RPCSS")) == Err(1073));
    assert!(start(small, &[]) == 0, "LocalService: {}", GetLastError());
    state(small, "LocalService", RUNNING);
    assert!(notes(HOME, "NyuWenig") == "NyuWenig als LOKALER DIENST, eigene 0, gemeinsame 5\n", "{}", notes(HOME, "NyuWenig"));
    clear(small);

    // Der läuft weiter, wenn der Kernel nach der Verwaltung sieht.
    again("NyuAuto");
    let auto = create(manager, New { start: 2, ..new("NyuAuto") }).unwrap();
    assert!(start(auto, &["von Hand"]) == 0);
    state(auto, "NyuAuto", RUNNING);
    CloseServiceHandle(auto);
    copy_of_windows(manager);
    CloseServiceHandle(manager);
    crate::say!("Dienste verwalten: OK");
}
/// `sc` und `net`, wie Installer sie aufrufen
pub unsafe fn tools() {
    let run = |line: &str| {
        let (text, code) = crate::commands::output(line, "C:\\", b"");
        (String::from_utf8_lossy(&text).into_owned(), code)
    };
    let expect = |line: &str, code: i32, parts: &[&str]| {
        let (text, found) = run(line);
        assert!(found == code && parts.iter().all(|part| text.contains(part)), "{line}: {found} statt {code}, {text}");
    };
    let path = format!("\\\"{PROGRAM}\\\" dienst NyuSc");
    expect(&format!("sc create NyuSc binPath= \"{path}\" start= delayed-auto DisplayName= \"Nyu mit sc\" depend= EventLog"), 0, &["[SC] CreateService ERFOLG"]);
    expect(&format!("sc.exe create NyuSc binPath=\"{path}\""), 1073, &["[SC] CreateService FEHLER 1073:"]);
    expect("sc qc NyuSc", 0, &["START_TYPE         : 2   AUTO_START  (DELAYED)", "DEPENDENCIES       : EventLog", "DISPLAY_NAME       : Nyu mit sc",
        r#"BINARY_PATH_NAME   : "C:\Programme\pruefung.exe" dienst NyuSc"#]);
    expect("sc description NyuSc \"Was er tut\"", 0, &["ERFOLG"]);
    expect("sc qdescription NyuSc", 0, &["BESCHREIBUNG:  Was er tut\r\n"]);
    expect("sc failure NyuSc reset= 60 actions= restart/50/run/70 command= \"cmd /c rem\"", 0, &["ERFOLG"]);
    expect("sc qfailure NyuSc", 0, &[": 60\r\n", ": cmd /c rem\r\n", ": RESTART -- Verzögerung = 50 Millisek.", "RUN PROCESS -- Verzögerung = 70 Millisek."]);
    expect("sc start NyuSc a b", 0, &["SERVICE_NAME: NyuSc", "PID"]);
    let service = OpenServiceW(manager(1), w("NyuSc").as_ptr(), 4);
    state(service, "sc start", RUNNING);
    expect("sc query NyuSc", 0, &["STATE              : 4  RUNNING", "(STOPPABLE, PAUSABLE, ACCEPTS_SHUTDOWN)"]);
    expect("sc query", 0, &["SERVICE_NAME: NyuSc\r\nDISPLAY_NAME: Nyu mit sc\r\n", "SERVICE_NAME: EventLog\r\n"]);
    expect("net start", 0, &["   Nyu mit sc\r\n"]);
    expect("net start NyuSc", 2, &[]);
    expect("net stop \"Nyu mit sc\"", 0, &["Nyu mit sc wurde beendet."]);
    assert!(status(service)[1] == STOPPED);
    expect("net stop NyuSc", 2, &[]);
    expect("net start nyusc", 0, &["Nyu mit sc wurde gestartet."]);
    assert!(status(service)[1] == RUNNING);
    expect("sc stop NyuSc", 0, &["SERVICE_NAME: NyuSc"]);
    state(service, "sc stop", STOPPED);
    expect("sc config NyuSc start= disabled", 0, &["ERFOLG"]);
    expect("sc start NyuSc", 1058, &["[SC] StartService FEHLER 1058:"]);
    CloseServiceHandle(service);
    expect("sc delete NyuSc", 0, &["[SC] DeleteService ERFOLG"]);
    expect("sc query NyuSc", 1060, &["FEHLER 1060"]);
    expect("sc quatsch NyuSc", 1, &[]);
    expect("net start NyuGibtEsNicht", 2, &[]);
    crate::say!("Dienste, sc und net: OK");
}
/// Als gewöhnlicher Benutzer
pub unsafe fn stranger() {
    assert!(OpenSCManagerW(null(), null(), 2) == 0 && GetLastError() == 5);
    let own = manager(5);
    assert!(create(own, New { name: "NyuFremd", ..New::default() }) == Err(5));
    for access in [0x10, 0x20, 2, 0x10000, 0x40000] {
        assert!(OpenServiceW(own, w("NyuAuto").as_ptr(), access) == 0 && GetLastError() == 5, "{access:x}");
    }
    // Sich als Verwaltung ausgeben oder ungefragt als Dienst melden
    for name in [r"\\.\pipe\nyu\dienste", r"\\.\pipe\NYU\neu"] {
        assert!(CreateNamedPipeW(w(name).as_ptr(), 3, 0, 255, 4096, 4096, 0, null()) == u64::MAX && GetLastError() == 5);
    }
    assert!(serve("NyuAuto") == 1063);
    // Unsinn schadet nur der eigenen Verbindung.
    let mut random = crate::Random(0x5eed_1234);
    for _ in 0..60 {
        let pipe = loop {
            let pipe = CreateFileW(w(r"\\.\pipe\nyu\dienste").as_ptr(), 0xc000_0000, 0, 0, 3, 0, 0);
            if pipe != u64::MAX {
                break pipe;
            }
            Sleep(1);
        };
        for _ in 0..8 {
            let length = 4 * random.below(12) as usize;
            let mut message: Vec<u8> = (length as u32).to_le_bytes().into();
            message.extend((0..length / 4).flat_map(|i| (if i == 0 { [random.below(24), 100 + random.below(12), 200 + random.below(6)][random.below(3) as usize] } else { [random.below(4), random.below(1 << 32)][random.below(2) as usize] } as u32).to_le_bytes()));
            // Auf den nächsten Auftrag zu warten, kann dauern, das lassen wir hier.
            let mut count = 0;
            let mut answer = [0; 4096];
            if WriteFile(pipe, message.as_ptr(), message.len() as u32, &mut count, 0) == 0 || ReadFile(pipe, answer.as_mut_ptr(), 4096, &mut count, 0) == 0 {
                break;
            }
        }
        CloseHandle(pipe);
    }
    // Ein Programm bekommt nicht beliebig viele.
    let mut many = Vec::new();
    while many.len() < 300 {
        match OpenSCManagerW(null(), null(), 1) {
            0 => break,
            handle => many.push(handle),
        }
    }
    assert!((100..200).contains(&many.len()), "{} Verbindungen", many.len());
    many.into_iter().for_each(|handle| _ = CloseServiceHandle(handle));
    // Danach geht wieder alles.
    let begin = GetTickCount64();
    let service = loop {
        match OpenServiceW(own, w("NyuAuto").as_ptr(), 4) {
            0 if GetTickCount64() - begin < 5000 => Sleep(5),
            service => break service,
        }
    };
    assert!(status(service)[1] == RUNNING);
    crate::say!("Dienste, fremd: OK");
}
/// Nach dem Neustart der Verwaltung: Läuft wieder, was von selbst laufen soll?
pub unsafe fn after() {
    let service = OpenServiceW(manager(1), w("NyuAuto").as_ptr(), 4);
    assert!(service != 0, "NyuAuto: {}", GetLastError());
    state(service, "Neustart", RUNNING);
    assert!(notes(TEMP, "NyuAuto").ends_with("NyuAuto als SYSTEM, eigene 0, gemeinsame 0\n"), "{}", notes(TEMP, "NyuAuto"));
}

// ---- Ein Dienst, der über COM zu haben ist, siehe `fern`

unsafe extern "system" fn main_fern(count: u32, _words: *const *const u16) {
    super::fern::WORDS.store(count, SeqCst);
    let handle = RegisterServiceCtrlHandlerExW(w(super::fern::SERVICE_NAME).as_ptr(), handler as *const () as usize, 0);
    assert!(handle != 0, "Anmelden: {}", GetLastError());
    HANDLES[0].store(handle as u64, SeqCst);
    super::fern::offered(|| {
        report(0, RUNNING, 0);
        while ORDERS[0].load(SeqCst) != 1 {
            Sleep(5);
        }
    });
    report(0, STOPPED, 0);
}
pub unsafe fn fern_service() -> u32 {
    let name = w(super::fern::SERVICE_NAME);
    let table = [[name.as_ptr() as usize, main_fern as *const () as usize], [0; 2]];
    if StartServiceCtrlDispatcherW(table.as_ptr()) != 0 { 0 } else { GetLastError() }
}
pub unsafe fn fern_create() {
    let path = format!("\"{PROGRAM}\" fern-dienst");
    let service = create(manager(3), New { name: super::fern::SERVICE_NAME, path: &path, ..New::default() }).unwrap();
    CloseServiceHandle(service);
}
unsafe fn fern_open() -> usize {
    OpenServiceW(manager(1), w(super::fern::SERVICE_NAME).as_ptr(), ALL)
}
pub unsafe fn fern_process() -> u32 {
    let service = fern_open();
    let id = status(service)[7];
    CloseServiceHandle(service);
    id
}
pub unsafe fn fern_delete() {
    let service = fern_open();
    assert_eq!(control(service, 1), 0);
    state(service, "Klasse im Dienst endet", STOPPED);
    clear(service);
}
