// SPDX-License-Identifier: GPL-2.0-or-later
//! Geplante Aufgaben über `ITaskService`. `run` legt nichts an, es baut Beschreibungen nur im Speicher und lässt sie prüfen. Es läuft
//! genauso auf echtem Windows, `planer.txt` ist von dort. `own` legt wirklich an und läuft nur in NyuOS.
use crate::say;
use alloc::{format, string::String, vec::Vec};

#[bridge::import]
#[link(name = "ole32", kind = "raw-dylib")]
extern "system" {
    fn CoInitializeEx(reserved: u64, kind: u32) -> u32;
    fn CoUninitialize();
    fn CoCreateInstance(class: *const u8, outer: u64, context: u32, interface: *const u8, result: *mut u64) -> u32;
}
#[bridge::import]
#[link(name = "oleaut32", kind = "raw-dylib")]
extern "system" {
    fn SysAllocString(text: *const u16) -> *mut u16;
    fn SysFreeString(text: *mut u16);
    fn SysStringLen(text: *const u16) -> u32;
}
const CLASS: [u8; 16] = [0x9f, 0x36, 0x87, 0x0f, 0xe5, 0xa4, 0xfc, 0x4c, 0xbd, 0x3e, 0x73, 0xe6, 0x15, 0x45, 0x72, 0xdd];
const KIND: [u8; 16] = [0xc7, 0xa4, 0xab, 0x2f, 0xa9, 0x4d, 0x13, 0x40, 0x96, 0x97, 0x20, 0xcc, 0x3f, 0xd4, 0x0f, 0x85];

/// VARIANT
#[repr(C)]
#[derive(Clone, Copy)]
struct Variant {
    kind: u16,
    gap: [u16; 3],
    value: [usize; 2],
}
const NOTHING: Variant = Variant { kind: 0, gap: [0; 3], value: [0; 2] };
fn number(value: i32) -> Variant {
    Variant { kind: 3, gap: [0; 3], value: [value as usize, 0] }
}

unsafe fn method<T: Copy>(object: usize, number: usize) -> T {
    core::mem::transmute_copy(&(object as *const *const usize).read().add(number).read())
}
unsafe fn done(object: usize) {
    if object != 0 {
        method::<unsafe extern "system" fn(usize) -> u32>(object, 2)(object);
    }
}
/// Text für einen Aufruf. Er bleibt liegen, das Programm endet gleich.
unsafe fn b(text: &str) -> *mut u16 {
    SysAllocString(crate::wide(text).as_ptr())
}
unsafe fn put(object: usize, at: usize, text: &str) -> u32 {
    let text = b(text);
    let error = method::<unsafe extern "system" fn(usize, *mut u16) -> u32>(object, at)(object, text);
    SysFreeString(text);
    error
}
unsafe fn get(object: usize, at: usize) -> String {
    let mut text = core::ptr::null_mut();
    let error = method::<unsafe extern "system" fn(usize, *mut *mut u16) -> u32>(object, at)(object, &mut text);
    if error != 0 || text.is_null() {
        return if error == 0 { "leer".into() } else { format!("{error:x}") };
    }
    let all = String::from_utf16_lossy(core::slice::from_raw_parts(text, SysStringLen(text) as usize));
    SysFreeString(text);
    all
}
unsafe fn set(object: usize, at: usize, value: i32) -> u32 {
    method::<unsafe extern "system" fn(usize, i32) -> u32>(object, at)(object, value)
}
unsafe fn read(object: usize, at: usize) -> String {
    let mut value = 0;
    let error = method::<unsafe extern "system" fn(usize, *mut i32) -> u32>(object, at)(object, &mut value);
    format!("{error:x}/{value}")
}
/// Objekt ohne weitere Werte
unsafe fn open(object: usize, at: usize) -> usize {
    let mut result = 0;
    method::<unsafe extern "system" fn(usize, *mut usize) -> u32>(object, at)(object, &mut result);
    result
}
/// Objekt zu einer Zahl
unsafe fn with(object: usize, at: usize, value: i32) -> (u32, usize) {
    let mut result = 0;
    (method::<unsafe extern "system" fn(usize, i32, *mut usize) -> u32>(object, at)(object, value, &mut result), result)
}
unsafe fn named(object: usize, at: usize, name: &str) -> (u32, usize) {
    let mut result = 0;
    (method::<unsafe extern "system" fn(usize, *mut u16, *mut usize) -> u32>(object, at)(object, b(name), &mut result), result)
}
unsafe fn service() -> (u32, usize) {
    CoInitializeEx(0, 0);
    let mut service = 0;
    let error = CoCreateInstance(CLASS.as_ptr(), 0, 1, KIND.as_ptr(), &mut service);
    (error, service as usize)
}
unsafe fn connect(service: usize) -> u32 {
    method::<unsafe extern "system" fn(usize, Variant, Variant, Variant, Variant) -> u32>(service, 10)(service, NOTHING, NOTHING, NOTHING, NOTHING)
}
unsafe fn register(folder: usize, name: &str, xml: &str, flags: i32, logon: i32) -> (u32, usize) {
    type Register = unsafe extern "system" fn(usize, *mut u16, *mut u16, i32, Variant, Variant, i32, Variant, *mut usize) -> u32;
    let mut task = 0;
    (method::<Register>(folder, 16)(folder, b(name), b(xml), flags, NOTHING, NOTHING, logon, NOTHING, &mut task), task)
}
fn sheet(triggers: &str, principal: &str, settings: &str, command: &str) -> String {
    format!("<?xml version=\"1.0\" encoding=\"UTF-16\"?><Task version=\"1.2\" xmlns=\"http://schemas.microsoft.com/windows/2004/02/mit/task\"><Triggers>{triggers}</Triggers>\
        {principal}<Settings>{settings}</Settings><Actions Context=\"Author\">{command}</Actions></Task>")
}

pub unsafe fn run() -> String {
    let (error, service) = service();
    let mut out = format!("erzeugen {error:x}\n");
    out += &format!("vorher: verbunden {}, Ordner {:x}\n", read(service, 11), named(service, 7, "\\").0);
    out += &format!("verbinden {:x} {}, Fassung {}\n", connect(service), read(service, 11), read(service, 15));
    let root = named(service, 7, "\\").1;
    out += &format!("oben {} {}, leer {:x}\n", get(root, 7), get(root, 8), named(service, 7, "").0);
    for name in ["NyuGibtEsNicht", "\\Nyu*", "\\NyuGibt\\Es\\Nicht"] {
        out += &format!("Ordner {name}: {:x}, Aufgabe {:x}\n", named(service, 7, name).0, named(root, 13, name).0);
    }
    out += &format!("Aufgabe ohne Namen {:x}\n", named(root, 13, "").0);
    out += &format!("neu mit Schalter {:x}\n", with(service, 9, 1).0);
    let task = with(service, 9, 0).1;
    out += &format!("{}\n", get(task, 19));

    let info = open(task, 7);
    for (at, text) in [(8, "Beschreibung mit <Klammern> & Und"), (10, "Autor"), (12, "1.0"), (14, "2030-01-02T03:04:05"), (16, "Mehr dazu"), (20, "\\Ort"), (24, "Quelle")] {
        out += &format!("Angabe {at}: {:x} {}\n", put(info, at, text), get(info, at - 1));
    }
    out += &format!("Angabe weg: {:x} {}\n", put(info, 16, ""), get(info, 15));
    let principal = open(task, 15);
    out += &format!("Konto: {} {} {} {} {} {}\n", get(principal, 7), get(principal, 9), get(principal, 11), read(principal, 13), get(principal, 15), read(principal, 17));
    out += &format!("Konto setzen: {:x} {:x} {:x} {:x}\n", put(principal, 8, "Author"), put(principal, 12, "S-1-5-18"), set(principal, 14, 3), set(principal, 18, 1));
    out += &format!("Konto: {} {} {} {}\n", get(principal, 7), get(principal, 11), read(principal, 13), read(principal, 17));

    let settings = open(task, 11);
    for at in [7, 13, 15, 17, 19, 21, 25, 29, 37, 41, 43] {
        let before = read(settings, at);
        // VARIANT_TRUE ist überall -1, nur bei den mehreren Läufen steht eine Auswahl.
        let error = set(settings, at + 1, if at == 13 { 3 } else if before.ends_with("/0") { 0xffff } else { 0 });
        out += &format!("Einstellung {at}: {before} {error:x} {}\n", read(settings, at));
    }
    for (at, text) in [(9, "PT5M"), (27, "PT1H"), (31, "P30D")] {
        out += &format!("Einstellung {at}: {} {:x} {}\n", get(settings, at), put(settings, at + 1, text), get(settings, at));
    }
    for (at, value) in [(11, 3), (33, 5)] {
        out += &format!("Einstellung {at}: {} {:x} {}\n", read(settings, at), set(settings, at + 1, value), read(settings, at));
    }
    let idle = open(settings, 39);
    out += &format!("Leerlauf: {} {} {} {}, setzen {:x} {}\n", get(idle, 7), get(idle, 9), read(idle, 11), read(idle, 13), put(idle, 8, "PT1M"), get(idle, 7));
    out += &format!("Netz: {} {}\n", get(open(settings, 45), 7), get(open(settings, 45), 9));

    let triggers = open(task, 9);
    let kinds: [(i32, &[(usize, i32)], &[(usize, &str)]); 8] = [(1, &[], &[(21, "PT1M")]), (2, &[(21, 2)], &[(23, "PT2M")]), (3, &[(21, 0x42), (23, 3)], &[]),
        (4, &[(21, 0x4000_0001), (23, 0x801), (25, 0xffff)], &[]), (5, &[(21, 2), (23, 5), (25, 3), (27, 0xffff)], &[]), (7, &[], &[(21, "PT3M")]), (8, &[], &[(21, "PT4M")]),
        (9, &[], &[(21, "PT5M"), (23, "S-1-5-18")])];
    for (kind, numbers, texts) in kinds {
        let (error, trigger) = with(triggers, 10, kind);
        out += &format!("Auslöser {kind}: {error:x} {} {}", read(trigger, 7), get(trigger, 8));
        out += &format!(" {:x} {:x} {}", put(trigger, 9, &format!("Nr{kind}")), put(trigger, 15, "2030-01-01T10:00:00"), read(trigger, 18));
        for &(at, value) in numbers {
            out += &format!(", {at}: {} {:x} {}", read(trigger, at - 1), set(trigger, at, value), read(trigger, at - 1));
        }
        for &(at, text) in texts {
            out += &format!(", {at}: {} {:x} {}", get(trigger, at - 1), put(trigger, at, text), get(trigger, at - 1));
        }
        if kind == 2 {
            let repeat = open(trigger, 10);
            out += &format!(", Wiederholung {} {:x} {:x} {}", get(repeat, 7), put(repeat, 8, "PT1H"), put(repeat, 10, "P1D"), read(repeat, 11));
        }
        out += "\n";
    }
    out += &format!("Auslöser: {}, 0 {:x}, 1 {:x}, 8 {:x}, 10 {:x}\n", read(triggers, 7), with(triggers, 8, 0).0, with(triggers, 8, 1).0, with(triggers, 8, 8).0, with(triggers, 10, 10).0);
    type Remove = unsafe extern "system" fn(usize, Variant) -> u32;
    out += &format!("entfernen {:x}, bleiben {}\n", method::<Remove>(triggers, 11)(triggers, number(1)), read(triggers, 7));

    let actions = open(task, 17);
    let (error, action) = with(actions, 12, 0);
    out += &format!("Aktion {error:x} {} {} {}\n", read(action, 9), get(action, 7), get(action, 10));
    out += &format!("setzen {:x} {:x} {:x} {:x}\n", put(action, 11, "C:\\Windows\\System32\\cmd.exe"), put(action, 13, "/c \"exit 3\""), put(action, 15, "C:\\Windows"), put(action, 8, "eins"));
    out += &format!("Zusammenhang {} {:x} {}, falsche Art {:x}\n", get(actions, 15), put(actions, 16, "Author"), get(actions, 15), with(actions, 12, 1).0);
    out += &format!("{}\n", get(task, 19));
    out += &format!("Fassung {} {:x} {}\n", read(settings, 35), set(settings, 36, 4), read(settings, 35));
    for text in ["<a/>", "kaputt", ""] {
        out += &format!("Text {text}: {:x}\n", put(task, 20, text));
    }

    // Nur prüfen, nichts anlegen
    let exec = "<Exec><Command>cmd.exe</Command></Exec>";
    let time = "<TimeTrigger><StartBoundary>2030-01-01T00:00:00</StartBoundary></TimeTrigger>";
    for (name, xml) in [("gut", sheet(time, "", "", exec)), ("ohne Aktion", sheet(time, "", "", "")), ("ohne Auslöser", sheet("", "", "", exec)),
        ("Zeit falsch", sheet(&time.replace("2030-01", "2030-13"), "", "", exec)), ("Zeit fehlt", sheet("<TimeTrigger/>", "", "", exec)),
        ("fremdes Element", sheet(time, "", "<Nyu>1</Nyu>", exec)), ("Wahrheit falsch", sheet(time, "", "<Hidden>ja</Hidden>", exec)),
        ("Dauer falsch", sheet(time, "", "<ExecutionTimeLimit>1 Stunde</ExecutionTimeLimit>", exec)), ("kein XML", "kaputt".into()),
        ("falscher Raum", sheet(time, "", "", exec).replace("mit/task", "mit/nyu"))] {
        out += &format!("prüfen, {name}: {:x}\n", register(root, "NyuPruefung", &xml, 1, 3).0);
    }
    for object in [action, actions, triggers, idle, settings, principal, info, task, root, service] {
        done(object);
    }
    CoUninitialize();
    out
}

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn Sleep(milliseconds: u32);
    fn GetTickCount() -> u32;
    fn GetLocalTime(time: *mut [u16; 8]);
    fn GetCurrentProcess() -> u64;
    fn CloseHandle(handle: u64) -> i32;
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn OpenProcessToken(process: u64, access: u32, token: *mut u64) -> i32;
    fn CreateRestrictedToken(token: u64, flags: u32, deny: u32, denied: *const [nt::Word; 2], drop: u32, dropped: *const [u32; 3],
        limit: u32, limits: *const [nt::Word; 2], new: *mut u64) -> i32;
    fn ImpersonateLoggedOnUser(token: u64) -> i32;
    fn RevertToSelf() -> i32;
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn GetLastInputInfo(info: *mut [u32; 2]) -> i32;
}
const DENIED: u32 = 0x8007_0005;
const CREATE: i32 = 2;
const EITHER: i32 = 6;
const HIGHEST: &str = "<Principals><Principal><RunLevel>HighestAvailable</RunLevel></Principal></Principals>";
const SYSTEM: &str = "<Principals><Principal><UserId>S-1-5-18</UserId></Principal></Principals>";
fn cmd(line: &str) -> String {
    format!("<Exec><Command>C:\\Windows\\System32\\cmd.exe</Command><Arguments>/c {}</Arguments></Exec>", line.replace('&', "&amp;").replace('>', "&gt;"))
}
unsafe fn state(task: usize) -> i32 {
    let mut state = 0;
    assert!(method::<unsafe extern "system" fn(usize, *mut i32) -> u32>(task, 9)(task, &mut state) == 0);
    state
}
unsafe fn result(task: usize) -> i32 {
    let mut result = 0;
    assert!(method::<unsafe extern "system" fn(usize, *mut i32) -> u32>(task, 16)(task, &mut result) == 0);
    result
}
unsafe fn start(task: usize) -> u32 {
    method::<unsafe extern "system" fn(usize, Variant, *mut usize) -> u32>(task, 12)(task, NOTHING, core::ptr::null_mut())
}
/// Wartet, bis die Aufgabe gelaufen ist, und sagt, womit sie endete.
unsafe fn ended(task: usize) -> i32 {
    for _ in 0..600 {
        // Zwischen beiden Fragen kann sie gerade starten, dann heißt das Ergebnis „läuft“.
        let (state, result) = (state(task), result(task));
        if state == 3 && !matches!(result, 0x4_1303 | 0x4_1301) {
            return result;
        }
        Sleep(20);
    }
    panic!("Die Aufgabe läuft nicht oder endet nicht: Zustand {}, {:x}", state(task), result(task));
}
unsafe fn made(folder: usize, name: &str, xml: &str) -> usize {
    let (error, task) = register(folder, name, xml, EITHER, 0);
    assert!(error == 0 && task != 0, "{name}: {error:x}");
    task
}
unsafe fn delete(folder: usize, name: &str) -> u32 {
    method::<unsafe extern "system" fn(usize, *mut u16, i32) -> u32>(folder, 15)(folder, b(name), 0)
}
unsafe fn delete_folder(folder: usize, name: &str) -> u32 {
    method::<unsafe extern "system" fn(usize, *mut u16, i32) -> u32>(folder, 12)(folder, b(name), 0)
}
unsafe fn top() -> usize {
    let service = service().1;
    let error = connect(service);
    assert!(error == 0, "{error:x}");
    named(service, 7, "\\").1
}

/// Als Administrator, und der Benutzer ist angemeldet.
pub unsafe fn own() {
    let root = top();
    let mut folder = 0;
    type Create = unsafe extern "system" fn(usize, *mut u16, Variant, *mut usize) -> u32;
    let create = |name: &str, folder: &mut usize| method::<Create>(root, 11)(root, b(name), NOTHING, folder);
    assert!(create("Nyu", &mut folder) == 0 && create("nyu", &mut 0) == 0x8007_00b7);
    assert!(get(folder, 7) == "Nyu" && get(folder, 8) == "\\Nyu");
    // Fehlende Ordner darüber entstehen mit. Der Updater von Chrome legt seine so an.
    let mut deep = 0;
    assert!(create("Tief\\Tiefer\\Unten", &mut deep) == 0 && get(deep, 8) == "\\Tief\\Tiefer\\Unten");
    assert!(named(root, 9, "\\Tief\\Tiefer").0 == 0 && create("Tief\\Tiefer", &mut 0) == 0x8007_00b7 && delete_folder(root, "Tief") == 0x8007_0091);
    for path in ["Tief\\Tiefer\\Unten", "Tief\\Tiefer", "Tief"] {
        assert!(delete_folder(root, path) == 0, "{path}");
    }

    // Läuft und meldet, womit das Programm endete.
    let task = made(folder, "Ende", &sheet("", "", "", &cmd("exit 7")));
    assert!(get(task, 7) == "Ende" && get(task, 8) == "\\Nyu\\Ende" && result(task) == 0x4_1303 && state(task) == 3);
    assert!(get(task, 20).contains("<UserId>S-1-5-21-0-0-0-") && get(task, 20).contains("<URI>\\Nyu\\Ende</URI>"));
    assert!(start(task) == 0 && ended(task) == 7);
    assert!(register(folder, "ENDE", &sheet("", "", "", &cmd("exit 8")), CREATE, 0).0 == 0x8007_00b7);
    assert!(register(folder, "Kennwort", &sheet("", "", "", &cmd("exit 8")), CREATE, 1).0 == 0x8007_0032);

    // Mit und ohne Administratorrechte, und als System
    for (name, principal, wanted) in [("Ohne", "", 1), ("Mit", HIGHEST, 0), ("System", SYSTEM, 0)] {
        let task = made(folder, name, &sheet("", principal, "", &cmd(&format!("echo x> C:\\Windows\\planer-{name}.txt"))));
        assert!(start(task) == 0, "{name}");
        let result = ended(task);
        assert!(result == wanted, "{name}: {result:x}");
    }
    let users = r"C:\Windows\Temp\planer-benutzer.txt";
    let task = made(folder, "Wer", &sheet("", SYSTEM, "", &cmd(&format!("echo %USERNAME%> {users}"))));
    assert!(start(task) == 0 && ended(task) == 0);

    // Zu einer Zeit und beim Anlegen
    let mut time = [0; 8];
    GetLocalTime(&mut time);
    let [year, month, _, day, hour, minute, second, _] = time;
    let soon = u32::from(hour) * 3600 + u32::from(minute) * 60 + u32::from(second) + 4;
    // Kurz vor Mitternacht zählt eben gleich.
    let soon = soon.min(86399);
    let at = format!("<TimeTrigger><StartBoundary>{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}</StartBoundary></TimeTrigger>", soon / 3600, soon / 60 % 60, soon % 60);
    let timed = made(folder, "Zeit", &sheet(&at, "", "<StartWhenAvailable>true</StartWhenAvailable>", &cmd("exit 9")));
    let direct = made(folder, "Sofort", &sheet("<RegistrationTrigger/>", "", "", &cmd("exit 10")));
    assert!(ended(direct) == 10 && ended(timed) == 9);
    // Auf Ereignisse achtet hier niemand, also lässt sich so etwas auch nicht anlegen.
    let event = "<EventTrigger><Subscription>x</Subscription></EventTrigger>";
    assert!(register(folder, "Leerlauf", &sheet(event, "", "", &cmd("exit 9")), CREATE, 0).0 == 0x8007_0032);

    // Anhalten, die Zeitgrenze und abschalten
    let long = "<Exec><Command>C:\\Programme\\pruefung.exe</Command><Arguments>planer-warten</Arguments></Exec>";
    let task = made(folder, "Lang", &sheet("", "", "", long));
    assert!(start(task) == 0 && state(task) == 4 && start(task) == 0x8004_131f);
    assert!(set(task, 23, 0) == 0 && ended(task) == 0x4_1306);
    let task = made(folder, "Grenze", &sheet("", "", "<ExecutionTimeLimit>PT1S</ExecutionTimeLimit>", long));
    assert!(start(task) == 0 && ended(task) == 0x4_1306);
    assert!(read(task, 10) == "0/65535" && set(task, 11, 0) == 0 && read(task, 10) == "0/0" && state(task) == 1 && start(task) == 0x8004_1326);
    assert!(set(task, 11, 0xffff) == 0 && state(task) == 3);

    // Wer auf Ruhe wartet, läuft nicht mittendrin, außer jemand sagt ausdrücklich „jetzt“. TASK_RUN_IGNORE_CONSTRAINTS ist 2.
    let mut info = [8, 0];
    assert!(GetLastInputInfo(&mut info) != 0 && GetLastInputInfo(&mut [7, 0]) == 0);
    let quiet = GetTickCount().wrapping_sub(info[1]);
    let task = made(folder, "Ruhe", &sheet("<IdleTrigger/>", "", "<RunOnlyIfIdle>true</RunOnlyIfIdle>", &cmd("exit 11")));
    if quiet < 500_000 {
        assert!(start(task) == 0 && state(task) == 2 && result(task) == 0x4_1325);
        assert!(set(task, 23, 0) == 0 && state(task) == 3 && result(task) == 0x4_1303);
    }
    let now: unsafe extern "system" fn(usize, Variant, i32, i32, *mut u16, *mut usize) -> u32 = method(task, 13);
    assert!(now(task, NOTHING, 2, 0, core::ptr::null_mut(), core::ptr::null_mut()) == 0 && ended(task) == 11);
    assert!(delete(folder, "Ruhe") == 0);

    // Dasselbe über die Befehlszeile
    let tool = |line: &str, wanted: i32| {
        let (text, code) = crate::commands::output(&format!("schtasks.exe {line}"), "C:\\", &[]);
        let text = String::from_utf8_lossy(text.as_ref()).into_owned();
        assert!(code as i32 == wanted, "{line}: {code} {text}");
        text
    };
    tool("/create /tn Nyu\\Befehl /tr \"C:\\Windows\\System32\\cmd.exe /c exit 12\" /sc weekly /d mon,fri /st 20:00", 0);
    let task = named(folder, 13, "Befehl").1;
    let text = if task == 0 { String::new() } else { get(task, 20) };
    assert!(text.contains("<Monday />") && text.contains("T20:00:00"), "{task:x} {text}");
    tool("/run /tn \\Nyu\\Befehl", 0);
    assert!(ended(task) == 12);
    assert!(tool("/query /tn \\Nyu\\Befehl /fo csv /nh", 0).starts_with("\"\\Nyu\\Befehl\",\""));
    tool("/change /tn Nyu\\Befehl /disable", 0);
    assert!(state(task) == 1);
    tool("/create /tn Nyu\\Befehl /tr cmd.exe /sc onevent", 1);
    tool("/delete /tn Nyu\\Befehl /f", 0);
    tool("/query /tn Nyu\\Befehl", 1);

    // Zählen, löschen
    let tasks = with(folder, 14, 1).1;
    assert!(read(tasks, 7) == "0/9", "{}", read(tasks, 7));
    assert!(delete_folder(root, "Nyu") == 0x8007_0091);
    for name in ["Ende", "Ohne", "Mit", "Wer", "Zeit", "Sofort", "Lang", "Grenze"] {
        assert!(delete(folder, name) == 0, "{name}");
    }
    assert!(delete(folder, "Ende") == 0x8007_0002 && named(root, 13, "\\Nyu\\Ende").0 == 0x8007_0002);
    say!("Planer: OK");
}
/// Als gewöhnliches Programm. Vorher lief `own`, von dort gibt es noch `\Nyu\System`.
pub unsafe fn stranger() {
    let root = top();
    let boot = "<BootTrigger/>";
    let everyone = "<LogonTrigger/>";
    let group = "<Principals><Principal><GroupId>S-1-5-32-545</GroupId></Principal></Principals>";
    let two = format!("<Principals><Principal id=\"a\"/>{}", SYSTEM.trim_start_matches("<Principals>"));
    for (name, xml) in [("System", sheet("", SYSTEM, "", &cmd("exit 0"))), ("Rechte", sheet("", HIGHEST, "", &cmd("exit 0"))), ("Einschalten", sheet(boot, "", "", &cmd("exit 0"))),
        ("Anmelden", sheet(everyone, "", "", &cmd("exit 0"))), ("Alle", sheet("", group, "", &cmd("exit 0"))),
        ("Fremder", sheet("", &SYSTEM.replace("S-1-5-18", "S-1-5-21-0-0-0-4711"), "", &cmd("exit 0")))] {
        let error = register(root, name, &xml, EITHER, 0).0;
        assert!(error == DENIED || name == "Fremder" && error == 0x8007_0534, "{name}: {error:x}");
    }
    // Zwei Konten: Egal welches zählt, es darf nie das System werden.
    let error = register(root, "Zwei", &sheet("", &two, "", &cmd("exit 0")), EITHER, 0).0;
    assert!(error != 0, "Zwei Konten in einer Aufgabe gehen durch");
    // Fremdes sehen, starten, ändern, löschen
    assert!(named(root, 13, "\\Nyu\\System").0 == DENIED && delete(root, "\\Nyu\\System") == DENIED);
    assert!(register(root, "\\Nyu\\System", &sheet("", "", "", &cmd("exit 0")), EITHER, 0).0 == DENIED);
    assert!(delete_folder(root, "Nyu") == DENIED);
    // Eigenes geht.
    let task = made(root, "Eigen", &sheet("", "", "", &cmd("exit 5")));
    assert!(start(task) == 0 && ended(task) == 5 && delete(root, "Eigen") == 0);
    // Eingesperrt geht nichts, auch nicht das Eigene.
    let (mut token, mut limited) = (0, 0);
    let mut everyone: Vec<u32> = [0x0000_0101, 0x0100_0000, 0].into();
    let limit = [everyone.as_mut_ptr() as nt::Word, 0];
    assert!(OpenProcessToken(GetCurrentProcess(), 0xf01ff, &mut token) != 0);
    assert!(CreateRestrictedToken(token, 0, 0, core::ptr::null(), 0, core::ptr::null(), 1, &limit, &mut limited) != 0);
    assert!(ImpersonateLoggedOnUser(limited) != 0);
    let error = connect(service().1);
    let direct = register(root, "Eingesperrt", &sheet("", "", "", &cmd("exit 0")), EITHER, 0).0;
    RevertToSelf();
    [token, limited].iter().for_each(|&token| _ = CloseHandle(token));
    assert!(error != 0 && direct != 0, "Eingesperrte dürfen planen: {error:x} {direct:x}");
    say!("Planer fremd: OK");
}
/// Nach einem Absturz der Verwaltung. Angelegtes und das letzte Ergebnis sind noch da.
pub unsafe fn after() {
    let root = top();
    let folder = named(root, 9, "Nyu").1;
    let task = named(folder, 13, "System").1;
    assert!(task != 0 && result(task) == 0 && start(task) == 0 && ended(task) == 0);
    assert!(delete(folder, "System") == 0 && delete_folder(root, "Nyu") == 0 && named(root, 9, "Nyu").0 == 0x8007_0002);
    say!("Planer danach: OK");
}
pub unsafe fn wait() {
    Sleep(60_000);
}
