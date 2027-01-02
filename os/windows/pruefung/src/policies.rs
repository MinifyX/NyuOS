// SPDX-License-Identifier: GPL-2.0-or-later
//! Schutzregeln je Prozess (Mitigation Policies), mit denen sich Browser selbst einschränken. Läuft auch auf echtem Windows.
use crate::api::{CreateProcessW, region};
use alloc::{format, string::String, vec, vec::Vec};
use core::ptr::null;

#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn GetWindowThreadProcessId(window: u64, process: *mut u32) -> u32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn SetProcessMitigationPolicy(policy: i32, buffer: *const u32, size: u64) -> i32;
    fn GetProcessMitigationPolicy(process: u64, policy: i32, buffer: *mut u32, size: u64) -> i32;
    fn InitializeProcThreadAttributeList(list: *mut nt::Word, count: u32, flags: u32, size: *mut u64) -> i32;
    fn UpdateProcThreadAttribute(list: *mut nt::Word, flags: u32, kind: u64, value: *const u8, size: u64, old: u64, old_size: u64) -> i32;
    fn GetModuleFileNameW(module: u64, name: *mut u16, size: u32) -> u32;
    fn GetExitCodeProcess(process: u64, code: *mut u32) -> i32;
    fn TerminateProcess(process: u64, code: u32) -> i32;
    fn WaitForSingleObject(handle: u64, time: u32) -> u32;
    fn CloseHandle(handle: u64) -> i32;
    fn GetCurrentThread() -> u64;
    fn SetThreadInformation(thread: u64, kind: i32, value: *const u32, size: u32) -> i32;
    fn GetThreadInformation(thread: u64, kind: i32, value: *mut u32, size: u32) -> i32;
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
    fn GetCurrentProcess() -> u64;
    fn SetEvent(event: u64) -> i32;
    fn VirtualAlloc(address: u64, size: u64, kind: u32, protection: u32) -> u64;
    fn VirtualProtect(address: u64, size: u64, protection: u32, old: *mut u32) -> i32;
    fn LoadLibraryW(name: *const u16) -> u64;
    fn GetFileAttributesW(name: *const u16) -> u32;
    fn VirtualAllocEx(process: u64, address: u64, size: usize, kind: u32, protection: u32) -> u64;
    fn VirtualFree(address: u64, size: u64, kind: u32) -> i32;
    fn GetModuleHandleW(name: *const u16) -> u64;
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: u64, disposition: u32, flags: u32, template: u64) -> u64;
}
#[bridge::import]
#[link(name = "ntdll", kind = "raw-dylib")]
extern "system" {
    fn NtCreateSection(section: *mut nt::Word, access: u32, attributes: u64, size: u64, protection: u32, kind: u32, file: u64) -> i32;
    fn NtMapViewOfSection(section: u64, process: u64, base: *mut nt::Word, zeros: u64, commit: u64, offset: u64, size: *mut nt::Word,
        inherit: u32, kind: u32, protection: u32) -> i32;
    fn NtFsControlFile(file: u64, event: u64, routine: u64, context: u64, status: *mut nt::Word, code: u32, input: u64, input_length: u32,
        output: u64, output_length: u32) -> i32;
}
const POLICY: u64 = 0x2_0007;
const CHILDREN: u64 = 0x2_000e;

static mut SEEN: String = String::new();
macro_rules! say {
    ($($text:tt)*) => {{ let seen = &mut *(&raw mut SEEN); seen.push_str(&format!($($text)*)); seen.push('\n'); }}
}
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
unsafe fn library(name: &str) -> u32 {
    SetLastError(0);
    if LoadLibraryW(wide(name).as_ptr()) != 0 { 1 } else { GetLastError() << 8 }
}
/// Eine Bibliothek, die nicht zum System gehört. Auf dem echten Windows liegt sie neben dem Programm.
unsafe fn probe() -> &'static str {
    if GetFileAttributesW(wide(r"C:\Test\probe.dll").as_ptr()) != u32::MAX { r"C:\Test\probe.dll" } else { "probe.dll" }
}
unsafe fn result(answer: i32) -> String {
    if answer != 0 { "ja".into() } else { format!("Fehler {}", GetLastError()) }
}
/// Startet sich selbst mit diesen Regeln und liefert, womit es endet.
unsafe fn start(mode: &str, rules: &[u64], children: Option<u32>) -> String {
    start_and(mode, rules, children, |_| ())
}
unsafe fn start_and(mode: &str, rules: &[u64], children: Option<u32>, then: impl FnOnce(u64)) -> String {
    let mut path = [0u16; 300];
    let length = GetModuleFileNameW(0, path.as_mut_ptr(), 300) as usize;
    let mut line: Vec<u16> = [34].into_iter().chain(path[..length].iter().copied()).chain([34, 32])
        .chain("regel ".encode_utf16()).chain(mode.encode_utf16()).chain([0]).collect();
    let (mut size, mut startup, mut made) = (0, [0u64; 14], [0u64; 3]);
    InitializeProcThreadAttributeList(core::ptr::null_mut(), 2, 0, &mut size);
    let mut list = vec![0 as nt::Word; size as usize / size_of::<nt::Word>() + 1];
    InitializeProcThreadAttributeList(list.as_mut_ptr(), 2, 0, &mut size);
    if !rules.is_empty() && UpdateProcThreadAttribute(list.as_mut_ptr(), 0, POLICY, rules.as_ptr().cast(), 8 * rules.len() as u64, 0, 0) == 0 {
        return format!("Liste: Fehler {}", GetLastError());
    }
    if let Some(children) = &children {
        if UpdateProcThreadAttribute(list.as_mut_ptr(), 0, CHILDREN, (children as *const u32).cast(), 4, 0, 0) == 0 {
            return format!("Liste: Fehler {}", GetLastError());
        }
    }
    (startup[0], startup[13]) = (112, list.as_ptr() as u64);
    if CreateProcessW(null(), line.as_mut_ptr(), 0, 0, 0, 0x8_0008, 0, null(), startup.as_ptr().cast(), &mut made) == 0 {
        return format!("Fehler {}", GetLastError());
    }
    let mut code = 0;
    then(made[0]);
    if WaitForSingleObject(made[0], 8000) != 0 {
        TerminateProcess(made[0], 99);
    }
    GetExitCodeProcess(made[0], &mut code);
    CloseHandle(made[0]);
    CloseHandle(made[1]);
    format!("{code:#x}")
}
unsafe fn get(policy: i32) -> String {
    let mut value = [0xeeee_eeeeu32; 1];
    match GetProcessMitigationPolicy(GetCurrentProcess(), policy, value.as_mut_ptr(), 4) {
        0 => format!("Fehler {}", GetLastError()),
        _ => format!("{:#x}", value[0]),
    }
}
/// Je Regel, die Browser benutzen: Nummer und Bit zum Einschalten
const RULES: [(&str, i32, u32); 9] = [("Code", 2, 1), ("Handles", 3, 3), ("Fenster", 4, 1), ("Erweiterungen", 6, 1), ("Signatur", 8, 1),
    ("Schriften", 9, 1), ("Bibliotheken", 10, 7), ("Kinder", 13, 1), ("ASLR", 1, 6)];

/// Welche Werte es gibt und wer sie erbt
pub unsafe fn values() -> String {
    for (name, policy, _) in RULES.iter().filter(|rule| rule.1 != 1) {
        say!("{name}: {}", get(*policy));
    }
    let mut value = [0u32; 4];
    for policy in [2, 3, 4, 6, 8, 9, 10, 13] {
        say!("Größe {policy}: {} {}", GetProcessMitigationPolicy(GetCurrentProcess(), policy, value.as_mut_ptr(), 3),
            GetProcessMitigationPolicy(GetCurrentProcess(), policy, value.as_mut_ptr(), 8));
    }
    say!("unbekannt: {}, {}", get(77), result(SetProcessMitigationPolicy(77, value.as_ptr(), 4)));
    // Beim Start mitgegeben: je Regel eingeschaltet, dann ausgeschaltet
    for (name, shift, policy) in [("ASLR", 8, 1), ("Handles", 24, 3), ("Fenster", 28, 4), ("Erweiterungen", 32, 6), ("Code", 36, 2),
        ("Signatur", 44, 8), ("Schriften", 48, 9), ("fern", 52, 10), ("niedrig", 56, 10), ("System32", 60, 10)] {
        let of = |value: u64| start(&format!("lesen {policy}"), &[value << shift], None);
        say!("Start {name}: {} {}", of(1), of(2));
    }
    say!("Start leer: {}, zwei Zahlen {}, vier {}", start("lesen 2", &[0], None), start("lesen 2", &[1 << 36, 0], None), start("lesen 2", &[1 << 36, 0, 0, 0], None));
    for (name, value) in [("DEP", 1u64), ("DEP mit ATL", 3), ("SEHOP", 4), ("frei", 8), ("ASLR 3", 3 << 8), ("Heap", 1 << 12), ("Heap 3", 3 << 12), ("unten", 1 << 16),
        ("weit", 1 << 20), ("Handles 3", 3 << 24), ("Fenster 3", 3 << 28), ("Erweiterungen 3", 3 << 32), ("Code 3", 3 << 36), ("fern 3", 3 << 52), ("niedrig 3", 3 << 56), ("System32 3", 3 << 60), ("vieles", 0x1111_0011_0111_0005)] {
        say!("Wert {name}: {}", start("nichts", &[value], None));
    }
    for shift in [0, 16, 28, 32, 48, 52, 56, 60] {
        say!("Zweite {shift}: {} {} {}", start("nichts", &[0, 1 << shift], None), start("nichts", &[0, 2 << shift], None), start("nichts", &[0, 3 << shift], None));
    }
    let mut long = [0u32; 8];
    let ok = GetProcessMitigationPolicy(GetCurrentProcess(), 0, long.as_mut_ptr(), 8);
    say!("DEP: {ok} {:#x} {:#x}", long[0], long[1] & 0xff);
    for size in [4, 8, 16, 24, 32] {
        long = [0; 8];
        let ok = GetProcessMitigationPolicy(GetCurrentProcess(), 5, long.as_mut_ptr(), size);
        // Welche es gibt, ist überall anders.
        say!("Maske {size}: {ok} {} {}", long[0] & 0x3300_0000 == 0x3300_0000, long[3] != 0);
    }
    say!("ASLR: {}", get(1));
    // Vererbt?
    for (name, policy, on) in RULES.iter().filter(|rule| !matches!(rule.1, 1 | 13)) {
        say!("erben {name}: {}", start(&format!("setzen {policy} {on} erben{policy}"), &[], None));
    }
    for (name, shift, policy) in [("Handles", 24, 3), ("Fenster", 28, 4), ("Erweiterungen", 32, 6), ("Code", 36, 2), ("Signatur", 44, 8), ("Schriften", 48, 9), ("System32", 60, 10)] {
        say!("erben beim Start {name}: {}", start(&format!("erben{policy}"), &[1 << shift], None));
    }
    core::mem::take(&mut *(&raw mut SEEN))
}
/// Was die Regeln verhindern. Ein eigener Durchgang, denn beide zusammen starten über 200 Programme.
pub unsafe fn effects() -> String {
    // Bibliotheken
    for (name, policy, on) in [("ohne", 0, 0), ("Code", 2, 1), ("Signatur", 8, 1), ("Bibliotheken", 10, 7)] {
        let before = if policy == 0 { String::new() } else { format!("setzen {policy} {on} ") };
        for what in ["dll", "system", "aendern", "bild"] {
            say!("{name}, {what}: {}", start(&format!("{before}{what}"), &[], None));
        }
    }
    say!("Signatur beim Start: {}", start("dll", &[1 << 44], None));
    say!("Signatur, Abschnitt davor und danach: {}", start("abschnitt", &[], None));
    for (name, rules) in [("ohne", 0), ("Code", 1 << 36)] {
        start_and("warten", &[rules], None, |process| unsafe {
            let ran = VirtualAllocEx(process, 0, 4096, 0x3000, 0x20);
            say!("von außen {name}: {}", if ran != 0 { 0 } else { GetLastError() });
        });
    }
    // Wirkung
    say!("Code beim Start: {}", start("code", &[1 << 36], None));
    say!("Code später: {}", start("setzen 2 1 code", &[], None));
    say!("Handles beim Start: {}", start("handle", &[1 << 24], None));
    say!("Handles später: {}", start("setzen 3 3 handle", &[], None));
    say!("Handles ohne: {}", start("handle", &[], None));
    say!("Handles, 0 schließen: {}", start("setzen 3 3 null", &[], None));
    say!("Handles, falsches Fenster: {}", start("setzen 3 3 keinfenster", &[], None));
    say!("Fenster später: {}", start("setzen 4 1 fenster", &[], None));
    say!("Fenster ohne: {}", start("fenster", &[], None));
    say!("Kinder beim Start: {} {}", start("kind", &[], Some(1)), start("lesen 13", &[], Some(1)));
    say!("Kinder später: {}", start("setzen 13 1 kind", &[], None));
    say!("Kinder ohne: {}", start("kind", &[], None));
    // Zweimal dasselbe geht, und falsche Werte nicht
    for (name, policy, on) in RULES.iter().filter(|rule| rule.1 != 1) {
        say!("nochmal {name}: {}", start(&format!("setzen {policy} {on} setzen {policy} {on} nichts"), &[], None));
        say!("falsch {name}: {}", start(&format!("setzen {policy} 256 nichts"), &[], None));
    }
    say!("Aufträge an Dateien: {} {}", start("steuern", &[], None), start("steuern", &[0, 1 << 56], None));
    // Einmal an, nie wieder aus
    for (name, policy, on) in RULES {
        say!("zurück {name}: {}", start(&format!("zurueck {policy} {on}"), &[], None));
    }
    // Single threads may still make code, where the rule allows that.
    for flags in [0, 1, 2, 3] {
        say!("Thread {flags}: {} {}", start(&format!("setzen 2 {flags} thread"), &[], None), start(&format!("setzen 2 {flags} lesen 2"), &[], None));
    }
    for value in [0u64, 1, 3] {
        say!("Thread beim Start {value}: {} {}", start("thread", &[value << 36], None), start("lesen 2", &[value << 36], None));
    }
    for (from, to) in [(2, 0), (2, 3), (1, 3), (3, 1), (3, 2), (3, 3)] {
        say!("Thread {from} nach {to}: {}", start(&format!("wechsel {from} {to}"), &[], None));
    }
    core::mem::take(&mut *(&raw mut SEEN))
}
/// Drei Regeln nimmt der Kernel an, ohne etwas dafür zu tun, weil es das Verbotene hier noch gar nicht gibt. Schlägt das hier fehl, hat es
/// jemand gebaut. Dann muss `rules` im Kernel die passende Regel auch durchsetzen: HOOKS, FONTS oder REMOTE.
pub unsafe fn still_missing() {
    #[bridge::import]
    #[link(name = "user32", kind = "raw-dylib")]
    extern "system" {
        fn SetWindowsHookExW(kind: i32, work: u64, module: u64, thread: u32) -> u64;
    }
    #[bridge::import]
    #[link(name = "gdi32", kind = "raw-dylib")]
    extern "system" {
        fn AddFontResourceExW(name: *const u16, flags: u32, reserved: u64) -> i32;
        fn AddFontMemResourceEx(font: *const u8, size: u32, reserved: u64, count: *mut u32) -> u64;
    }
    let work = still_missing as *const () as u64;
    for kind in 0..15 {
        assert!(SetWindowsHookExW(kind, work, GetModuleHandleW(null()), 0) == 0, "Haken {kind} in fremde Programme: HOOKS durchsetzen");
    }
    let (font, mut count) = (include_bytes!("../../../grafik/schrift/UwUZeichen.ttf"), 0);
    assert!(AddFontMemResourceEx(font.as_ptr(), font.len() as u32, 0, &mut count) == 0, "Eigene Schriften: FONTS durchsetzen");
    assert!(AddFontResourceExW(wide(r"C:\Windows\Fonts\UwUZeichen.ttf").as_ptr(), 0x10, 0) == 0, "Eigene Schriften: FONTS durchsetzen");
    for path in [r"\\127.0.0.1\C$\Test\probe.dll", r"\\?\UNC\127.0.0.1\C$\Test\probe.dll"] {
        assert!(library(path) != 1, "Bibliotheken aus dem Netz: REMOTE durchsetzen");
    }
}
pub unsafe fn child(mode: &str) -> u32 {
    let words: Vec<&str> = mode.split(' ').skip(1).collect();
    let number = |at: usize| words.get(at).and_then(|word| word.parse::<u32>().ok()).unwrap_or(0);
    match words[0] {
        "lesen" => {
            let mut value = 0;
            if GetProcessMitigationPolicy(GetCurrentProcess(), number(1) as i32, &mut value, 4) == 0 { 0x8000_0000 | GetLastError() } else { value }
        }
        "setzen" => {
            if SetProcessMitigationPolicy(number(1) as i32, &number(2), 4) == 0 {
                return 0x4000_0000 | GetLastError();
            }
            match words[3] {
                "setzen" | "lesen" => child(&format!("regel {}", words[3..].join(" "))),
                what => effect(what),
            }
        }
        // Erst an, dann aus. Unten der Fehler beim Ausschalten, oben, was danach gilt
        "zurueck" => {
            if SetProcessMitigationPolicy(number(1) as i32, &number(2), 4) == 0 {
                return 0x4000_0000 | GetLastError();
            }
            SetLastError(0);
            let answer = SetProcessMitigationPolicy(number(1) as i32, &0, 4);
            let (error, mut value) = (GetLastError(), 0);
            GetProcessMitigationPolicy(GetCurrentProcess(), number(1) as i32, &mut value, 4);
            value << 16 | if answer != 0 { 0 } else { error }
        }
        "wechsel" => {
            if SetProcessMitigationPolicy(2, &number(1), 4) == 0 {
                return 0x4000_0000 | GetLastError();
            }
            let (answer, mut value) = (SetProcessMitigationPolicy(2, &number(2), 4), 0);
            let error = if answer != 0 { 0 } else { GetLastError() };
            GetProcessMitigationPolicy(GetCurrentProcess(), 2, &mut value, 4);
            value << 16 | error
        }
        what => effect(what),
    }
}
unsafe fn effect(what: &str) -> u32 {
    let mut old = 0;
    match what {
        "code" => {
            let ran = VirtualAlloc(0, 4096, 0x3000, 0x20);
            let first = if ran != 0 { 0 } else { GetLastError() };
            let data = VirtualAlloc(0, 4096, 0x3000, 4);
            let second = if VirtualProtect(data, 4096, 0x20, &mut old) != 0 { 0 } else { GetLastError() };
            first << 16 | second
        }
        // Four bits each: what the thread hears when it asks for the exception, if code works then, whether the exception is read back, what it hears when it
        // gives it back, if code still works, and then the same for a wrong size and a wrong value.
        "thread" => {
            let (thread, mut value) = (GetCurrentThread(), 7);
            let short = |error: u32| match error { 0 => 0, 5 => 1, 24 => 2, 50 => 3, 87 => 4, 1655 => 5, _ => 15 };
            let set = |value: u32, size: u32| short(if SetThreadInformation(thread, 2, &value, size) != 0 { 0 } else { GetLastError() });
            let code = || short(if VirtualAlloc(0, 4096, 0x3000, 0x20) != 0 { 0 } else { GetLastError() });
            let mut all = alloc::vec![set(1, 4), code()];
            all.push(if GetThreadInformation(thread, 2, &mut value, 4) != 0 { value } else { 8 | short(GetLastError()) });
            all.extend([set(0, 4), code(), set(1, 8), set(2, 4)]);
            all.iter().fold(0, |sum, one| sum << 4 | one & 15)
        }
        // Ein Abschnitt von vor der Regel geht weiter, ein neuer nicht mehr.
        "abschnitt" => {
            let file = CreateFileW(wide(probe()).as_ptr(), 0x10_0020, 5, 0, 3, 0, 0);
            let make = |section: &mut nt::Word| NtCreateSection(section, 0xf, 0, 0, 0x10, 0x100_0000, file);
            let (mut before, mut after, mut base, mut size): (nt::Word, nt::Word, nt::Word, nt::Word) = (0, 0, 0, 0);
            if make(&mut before) != 0 || SetProcessMitigationPolicy(8, &1, 4) == 0 {
                return 0x4000_0000 | GetLastError();
            }
            let view = NtMapViewOfSection(before.into(), GetCurrentProcess(), &mut base, 0, 0, 0, &mut size, 1, 0, 0x10);
            u32::from(view >= 0) << 16 | u32::from(make(&mut after) == 0xc000_0428u32 as i32)
        }
        // Je Auftrag ein Bit, wenn er bis zum falschen Handle kommt: erst die, die Pipes brauchen, dann andere
        "steuern" => [0x9_0028, 0x11_0004, 0x11_0008, 0x11_0018, 0x11_001c, 0x11_0028, 0x11_0030, 0x11_0038, 0x11_2ffc, 0x11_3000, 0x11_400c,
            0x11_c017, 0, 0x9_003c, 0x9_00a8, 0x9_00c0, 0x11_0000, 0x11_0024, 0x11_002c, 0x14_0194].iter().enumerate().fold(0, |all, (at, &code)| {
            let mut status = [0; 2];
            all | u32::from(NtFsControlFile(0x7ff8, 0, 0, 0, status.as_mut_ptr(), code, 0, 0, 0, 0) == 0xc000_0008u32 as i32) << at
        }),
        "handle" => {
            SetLastError(0);
            SetEvent(0x7770);
            GetLastError()
        }
        "keinfenster" => {
            SetLastError(0);
            GetWindowThreadProcessId(0x12_3456, core::ptr::null_mut());
            GetLastError()
        }
        "null" => {
            SetLastError(0);
            CloseHandle(0);
            GetLastError()
        }
        "nichts" => 0,
        "warten" => WaitForSingleObject(GetCurrentProcess(), 300) & 0,
        "dll" => library(probe()),
        "system" => library("version.dll"),
        // Code einer Bibliothek beschreibbar machen
        "aendern" => {
            let own = LoadLibraryW(wide("version.dll").as_ptr()) + 4096;
            if VirtualProtect(own, 4096, 4, &mut old) == 0 {
                return GetLastError();
            }
            let code = if VirtualProtect(own, 4096, 0x20, &mut old) != 0 { 0 } else { GetLastError() << 16 };
            // Sonst ruft Windows beim Beenden dort noch etwas auf.
            TerminateProcess(GetCurrentProcess(), code);
            code
        }
        "bild" => {
            let base = GetModuleHandleW(wide("kernel32.dll").as_ptr());
            let info = region(0, base);
            SetLastError(0);
            let freed = VirtualFree(base, 0, 0x8000);
            info[5] as u32 | GetLastError() << 4 | freed as u32
        }
        _ if what.starts_with("erben") => u32::from_str_radix(start(&format!("lesen {}", &what[5..]), &[], None).trim_start_matches("0x"), 16).unwrap_or(0xffff),
        "fenster" => {
            library("user32.dll")
        }
        "kind" => {
            let answer = start("lesen 13", &[], None);
            if answer == "0x0" { 1 } else { answer.strip_prefix("Fehler ").and_then(|error| error.parse().ok()).unwrap_or(0xffff) }
        }
        _ => 0xfffe,
    }
}
