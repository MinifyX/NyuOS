// SPDX-License-Identifier: GPL-2.0-or-later
//! Jobs: Gruppen von Prozessen mit gemeinsamen Grenzen. Läuft genauso auf echtem Windows, die Zeilen sind dort dieselben.
use crate::api::{CreateProcessW, WORD, narrow_all};
use crate::wide;
use alloc::{format, string::String, vec};
use core::ptr::{null, null_mut};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateJobObjectW(security: *const [nt::Word; 3], name: *const u16) -> u64;
    fn OpenJobObjectW(access: u32, inherit: i32, name: *const u16) -> u64;
    fn AssignProcessToJobObject(job: u64, process: u64) -> i32;
    fn TerminateJobObject(job: u64, code: u32) -> i32;
    fn IsProcessInJob(process: u64, job: u64, result: *mut i32) -> i32;
    fn SetInformationJobObject(job: u64, class: u32, data: *const u8, size: u32) -> i32;
    fn QueryInformationJobObject(job: u64, class: u32, data: *mut u8, size: u32, needed: *mut u32) -> i32;
    fn CreateIoCompletionPort(file: u64, port: u64, key: u64, threads: u32) -> u64;
    fn GetQueuedCompletionStatus(port: u64, count: *mut u32, key: *mut u64, overlapped: *mut u64, time: u32) -> i32;
    fn InitializeProcThreadAttributeList(list: *mut nt::Word, count: u32, flags: u32, size: *mut u64) -> i32;
    fn UpdateProcThreadAttribute(list: *mut nt::Word, flags: u32, kind: u64, value: *const u8, size: u64, old: u64, old_size: u64) -> i32;
    fn GetModuleFileNameW(module: u64, path: *mut u16, size: u32) -> u32;
    fn GetExitCodeProcess(process: u64, code: *mut u32) -> i32;
    fn TerminateProcess(process: u64, code: u32) -> i32;
    fn ResumeThread(thread: u64) -> u32;
    fn WaitForSingleObject(handle: u64, time: u32) -> u32;
    fn VirtualAlloc(address: u64, size: u64, kind: u32, protection: u32) -> u64;
    fn GetCurrentProcess() -> u64;
    fn K32GetProcessMemoryInfo(process: u64, target: *mut nt::Word, size: u32) -> i32;
    fn GetPriorityClass(process: u64) -> u32;
    fn SetPriorityClass(process: u64, class: u32) -> i32;
    fn CloseHandle(handle: u64) -> i32;
    fn Sleep(time: u32);
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn OpenClipboard(window: u64) -> i32;
    fn CloseClipboard() -> i32;
    fn GetClipboardData(format: u32) -> u64;
    fn SystemParametersInfoW(action: u32, value: u32, data: *mut u32, flags: u32) -> i32;
}
static mut SEEN: String = String::new();
macro_rules! say {
    ($($text:tt)*) => {{
        let line = format!($($text)*);
        let seen = &mut *&raw mut SEEN;
        seen.push_str(&line);
        seen.push('\n');
    }};
}
/// JOBOBJECT_EXTENDED_LIMIT_INFORMATION: Zeit je Prozess und Job, Merkmale, Arbeitsspeicher, Prozesse, CPUs, Klasse,
/// Zähler, dann Grenzen für den Speicher und die Höchststände. Hier immer so aufgeteilt wie mit 64 Bit.
type Limits = [u64; 18];
/// So lang ist sie wirklich, und so lang ist der erste Teil allein.
const LONG: u32 = if WORD == 8 { 144 } else { 112 };
const SHORT: u32 = if WORD == 8 { 64 } else { 48 };
/// In der eigenen Breite
fn packed(limits: &Limits) -> [u32; 36] {
    let mut all = [0; 36];
    let mut at = 0;
    for (i, value) in limits.iter().enumerate() {
        all[at] = *value as u32;
        // Zeiten, Klasse mit Zeitanteil und Zähler haben immer 64 Bit.
        if WORD == 8 || matches!(i, 0 | 1 | 7..=13) {
            all[at + 1] = (value >> 32) as u32;
            at += 1;
        }
        at += 1;
        if WORD == 4 && i == 7 {
            at += 1; // bis zur nächsten durch 8 teilbaren Stelle
        }
    }
    all
}
/// Und zurück
unsafe fn limits_of(job: u64) -> Limits {
    let (mut all, mut limits, mut at) = ([0u32; 36], [0; 18], 0);
    QueryInformationJobObject(job, EXTENDED, all.as_mut_ptr().cast(), LONG, null_mut());
    for (i, value) in limits.iter_mut().enumerate() {
        *value = all[at].into();
        if WORD == 8 || matches!(i, 0 | 1 | 7..=13) {
            *value |= u64::from(all[at + 1]) << 32;
            at += 1;
        }
        at += if WORD == 4 && i == 7 { 2 } else { 1 };
    }
    limits
}
const EXTENDED: u32 = 9;
const SUSPENDED: u32 = 4;
const BREAKAWAY: u32 = 0x0100_0000;

unsafe fn result(ok: i32) -> String {
    let error = GetLastError();
    if ok != 0 { "ja".into() } else { format!("Fehler {error}") }
}
unsafe fn create() -> u64 {
    let job = CreateJobObjectW(null(), null());
    assert!(job != 0);
    job
}
unsafe fn limit(job: u64, change: impl Fn(&mut Limits)) -> String {
    let mut limits: Limits = [0; 18];
    change(&mut limits);
    SetLastError(0);
    result(SetInformationJobObject(job, EXTENDED, packed(&limits).as_ptr().cast(), LONG))
}
/// Startet dieses Programm noch einmal, angehalten, wenn `flags` es sagt. Liefert Prozess, Thread und Nummer oder den Fehler.
unsafe fn start(mode: &str, flags: u32, extra: Option<&[nt::Word]>) -> Result<[u64; 3], u32> {
    let mut path = [0u16; 512];
    let length = GetModuleFileNameW(0, path.as_mut_ptr(), 512) as usize;
    let mut line = wide(&format!("\"{}\" {mode}", String::from_utf16_lossy(&path[..length])));
    let (mut startup, mut made) = ([0u64; 14], [0u64; 3]);
    startup[0] = if extra.is_some() { 112 } else { 104 };
    startup[13] = extra.map_or(0, |list| list.as_ptr() as u64);
    let flags = flags | 8 | if extra.is_some() { 0x8_0000 } else { 0 };
    SetLastError(0);
    if CreateProcessW(null(), line.as_mut_ptr(), 0, 0, 0, flags, 0, null(), startup.as_ptr().cast(), &mut made) == 0 {
        return Err(GetLastError());
    }
    made[2] &= 0xffff_ffff;
    Ok(made)
}
unsafe fn close(made: [u64; 3]) {
    made[..2].iter().for_each(|&handle| assert!(CloseHandle(handle) != 0));
}
/// Wartet auf das Ende und liefert, womit er endete.
unsafe fn ended(process: u64) -> String {
    let mut code = 0;
    match WaitForSingleObject(process, 10_000) {
        0 => {
            GetExitCodeProcess(process, &mut code);
            format!("{code:#x}")
        }
        _ => "läuft".into(),
    }
}
unsafe fn is_in(process: u64, job: u64) -> i32 {
    let mut answer = 9;
    assert!(IsProcessInJob(process, job, &mut answer) != 0);
    answer
}
/// Prozesse insgesamt, laufende, von einer Grenze beendete
unsafe fn counts(job: u64) -> [u32; 3] {
    let mut data = [0u32; 12];
    assert!(QueryInformationJobObject(job, 1, data.as_mut_ptr().cast(), 48, null_mut()) != 0, "Fehler {}", GetLastError());
    [data[9], data[10], data[11]]
}
/// Nächste Meldung: Art, Schlüssel und von welchem der Prozesse
unsafe fn message(port: u64, known: &[u64], time: u32) -> String {
    let (mut kind, mut key, mut from) = (0, 0, 0);
    if GetQueuedCompletionStatus(port, &mut kind, &mut key, &mut from, time) == 0 {
        return "keine".into();
    }
    let who = known.iter().position(|&id| id == from).map_or_else(|| format!("{from}"), |at| format!("Prozess {at}"));
    format!("{kind}/{key} {who}")
}

pub unsafe fn run() -> String {
    // Anlegen, zuordnen, zählen
    let job = create();
    say!("leer: {:?}", counts(job));
    let one = start("job-warten", 0, None).unwrap();
    say!("vorher darin: {}, zuordnen: {}, danach: {}", is_in(one[0], job), result(AssignProcessToJobObject(job, one[0])), is_in(one[0], job));
    say!("noch einmal: {}", result(AssignProcessToJobObject(job, one[0])));
    say!("Zähler: {:?}", counts(job));
    let mut list = [0 as nt::Word; 4];
    let mut needed = 0;
    SetLastError(0);
    let ok = QueryInformationJobObject(job, 3, list.as_mut_ptr().cast(), 8 + 3 * WORD as u32, &mut needed);
    let (head, id) = ((&raw const list).cast::<u64>().read_unaligned(), list[8 / WORD]);
    say!("Liste: {} {head:x} {} {}", result(ok), u64::from(id) == one[2], needed as usize + 8 - WORD);
    say!("beenden: {}, Ergebnis: {}", result(TerminateJobObject(job, 77)), ended(one[0]));
    Sleep(50);
    say!("Zähler danach: {:?}", counts(job));
    say!("fertigen zuordnen: {}", result(AssignProcessToJobObject(job, one[0])));
    close(one);
    CloseHandle(job);

    // Falsche Angaben
    let job = create();
    let limits: Limits = [0; 18];
    for (class, size) in [(9, 143), (9, 145), (2, 64), (2, 63), (4, 4), (4, 3), (7, 16), (7, 8), (0, 8), (1, 48), (77, 4)] {
        let named = size;
        let size = match class {
            9 => size + LONG - 144,
            2 => size + SHORT - 64,
            7 => size * WORD as u32 / 8,
            _ => size,
        };
        SetLastError(0);
        let set = result(SetInformationJobObject(job, class, limits.as_ptr().cast(), size));
        let mut data = [0u64; 32];
        SetLastError(0);
        let ok = QueryInformationJobObject(job, class, data.as_mut_ptr().cast(), size, null_mut());
        say!("Klasse {class} mit {named}: setzen {set}, lesen {}", result(ok));
    }
    for flags in [0x1u64, 0x8, 0x20, 0x100, 0x200, 0x400, 0x800, 0x1000, 0x2000, 0x4000, 0x8000, 0x1_0000, 0x8000_0000] {
        let set = limit(job, |limits| {
            limits[2] = flags;
            limits[5] = 3;
            limits[7] = 0x20;
            limits[14] = 64 << 20;
            limits[15] = 64 << 20;
        });
        let back = limits_of(job);
        say!("Merkmal {flags:#x}: {set}, danach {:#x} {:x?}", back[2] & 0xffff_ffff, [back[5], back[7], back[14], back[15]]);
    }
    // Bleibt nach der kurzen Angabe etwas von der langen?
    limit(job, |limits| (limits[2], limits[14]) = (0x2100, 64 << 20));
    let mut short: Limits = [0; 18];
    (short[2], short[5]) = (8, 3);
    SetLastError(0);
    let set = result(SetInformationJobObject(job, 2, packed(&short).as_ptr().cast(), SHORT));
    let back = limits_of(job);
    say!("kurz nach lang: {set}, danach {:#x} {:x?}", back[2] & 0xffff_ffff, [back[5], back[14]]);
    short[2] = 0x2000;
    SetLastError(0);
    say!("lang in kurz: {}", result(SetInformationJobObject(job, 2, packed(&short).as_ptr().cast(), SHORT)));
    CloseHandle(job);

    // Höchstens ein Prozess
    let job = create();
    say!("Grenze eins: {}", limit(job, |limits| (limits[2], limits[5]) = (8, 1)));
    let (one, two) = (start("job-warten", 0, None).unwrap(), start("job-warten", 0, None).unwrap());
    say!("erster: {}, zweiter: {}", result(AssignProcessToJobObject(job, one[0])), result(AssignProcessToJobObject(job, two[0])));
    say!("zweiter: {}, Zähler: {:?}", { Sleep(100); let mut code = 0; GetExitCodeProcess(two[0], &mut code); code }, counts(job));
    TerminateProcess(two[0], 1);
    // Der letzte Zugang zu: Ohne das Merkmal laufen sie weiter.
    CloseHandle(job);
    say!("ohne Zugang: {}", { Sleep(100); let mut code = 0; GetExitCodeProcess(one[0], &mut code); code });
    TerminateProcess(one[0], 1);
    [one, two].into_iter().for_each(|made| close(made));

    // Alles beenden, sobald niemand mehr Zugang hat. Kinder gehören dazu.
    let job = create();
    say!("Ende mit dem Zugang: {}", limit(job, |limits| limits[2] = 0x2000));
    let one = start("job-eltern", SUSPENDED, None).unwrap();
    say!("angehalten zuordnen: {}", result(AssignProcessToJobObject(job, one[0])));
    ResumeThread(one[1]);
    let mut turns = 0;
    while counts(job)[1] != 2 && turns < 200 {
        Sleep(20);
        turns += 1;
    }
    say!("mit Kind: {:?}", counts(job));
    CloseHandle(job);
    say!("danach: {}", ended(one[0]));
    close(one);

    // Meldungen
    let (job, port) = (create(), CreateIoCompletionPort(u64::MAX, 0, 0, 1));
    SetLastError(0);
    say!("Port: {}", result(SetInformationJobObject(job, 7, [5, port as nt::Word].as_ptr().cast(), 2 * WORD as u32)));
    let (one, two, three) = (start("job-warten", 0, None).unwrap(), start("job-warten", 0, None).unwrap(), start("job-warten", 0, None).unwrap());
    let known = [one[2], two[2], three[2]];
    AssignProcessToJobObject(job, one[0]);
    AssignProcessToJobObject(job, two[0]);
    say!("neu: {}, {}", message(port, &known, 5000), message(port, &known, 5000));
    TerminateProcess(one[0], 3);
    say!("Ende: {}", message(port, &known, 5000));
    TerminateProcess(two[0], 0xc000_0005);
    say!("Absturz: {}, {}, {}", message(port, &known, 5000), message(port, &known, 5000), message(port, &known, 200));
    limit(job, |limits| (limits[2], limits[5]) = (8, 1));
    AssignProcessToJobObject(job, three[0]);
    say!("wieder: {}", message(port, &known, 5000));
    let four = start("job-warten", 0, None).unwrap();
    let four_in = result(AssignProcessToJobObject(job, four[0]));
    say!("zu viele: {four_in}, {}", message(port, &[four[2]], 5000));
    TerminateJobObject(job, 9);
    say!("alles aus: {}, {}, {}", message(port, &known, 5000), message(port, &known, 5000), message(port, &known, 200));
    TerminateProcess(four[0], 1);
    [one, two, three, four].into_iter().for_each(|made| close(made));
    CloseHandle(port);
    CloseHandle(job);

    // Verschachtelt
    let (outer, inner, other) = (create(), create(), create());
    let (one, two) = (start("job-warten", 0, None).unwrap(), start("job-warten", 0, None).unwrap());
    say!("außen: {}, innen: {}", result(AssignProcessToJobObject(outer, one[0])), result(AssignProcessToJobObject(inner, one[0])));
    say!("darin: {} {} {}, Zähler {:?} {:?}", is_in(one[0], outer), is_in(one[0], inner), is_in(one[0], 0), counts(outer), counts(inner));
    say!("fremder gleich nach innen: {}, darin: {} {}", result(AssignProcessToJobObject(inner, two[0])), is_in(two[0], outer), is_in(two[0], inner));
    say!("belegter Job: {}", { let three = start("job-warten", 0, None).unwrap(); AssignProcessToJobObject(other, three[0]); SetLastError(0);
        let answer = result(AssignProcessToJobObject(other, one[0])); TerminateProcess(three[0], 1); close(three); answer });
    say!("innen beenden: {}, {}, Zähler {:?} {:?}", result(TerminateJobObject(inner, 5)), ended(one[0]), { Sleep(100); counts(outer) }, counts(inner));
    TerminateProcess(two[0], 1);
    [one, two].into_iter().for_each(|made| close(made));
    [outer, inner, other].into_iter().for_each(|job| assert!(CloseHandle(job) != 0));

    // Ausbrechen nur mit Erlaubnis
    for flags in [0u64, 0x800, 0x1000] {
        let job = create();
        limit(job, |limits| limits[2] = flags | 0x2000);
        let one = start("job-ausbruch", SUSPENDED, None).unwrap();
        AssignProcessToJobObject(job, one[0]);
        ResumeThread(one[1]);
        say!("Ausbruch mit {flags:#x}: {}", ended(one[0]));
        say!("  Zähler {:?}", counts(job));
        close(one);
        CloseHandle(job);
    }

    // Speicher
    let job = create();
    limit(job, |limits| (limits[2], limits[14]) = (0x2100, 64 << 20));
    let one = start("job-speicher", SUSPENDED, None).unwrap();
    AssignProcessToJobObject(job, one[0]);
    ResumeThread(one[1]);
    say!("Speicher: {}", ended(one[0]));
    close(one);
    CloseHandle(job);

    // Priorität
    let job = create();
    let one = start("job-warten", 0, None).unwrap();
    AssignProcessToJobObject(job, one[0]);
    say!("Klasse: {}, {:#x}", limit(job, |limits| (limits[2], limits[7]) = (0x20, 0x4000)), GetPriorityClass(one[0]));
    say!("selbst ändern: {}, {:#x}", result(SetPriorityClass(one[0], 0x20)), GetPriorityClass(one[0]));
    TerminateJobObject(job, 0);
    close(one);
    CloseHandle(job);

    // Fenster und Zwischenablage
    let job = create();
    let all = 0xffu32;
    SetLastError(0);
    say!("Oberfläche: {}", result(SetInformationJobObject(job, 4, (&raw const all).cast(), 4)));
    let one = start("job-fenster", SUSPENDED, None).unwrap();
    AssignProcessToJobObject(job, one[0]);
    ResumeThread(one[1]);
    say!("in Schranken: {}", ended(one[0]));
    close(one);
    CloseHandle(job);

    // Gleich im Job starten
    let (one_job, two_job) = (create(), create());
    let (mut list, mut size) = (vec![0 as nt::Word; 64], size_of::<[nt::Word; 64]>() as u64);
    assert!(InitializeProcThreadAttributeList(list.as_mut_ptr(), 1, 0, &mut size) != 0);
    let jobs = narrow_all(&[one_job, two_job]);
    SetLastError(0);
    say!("Liste der Jobs: {}", result(UpdateProcThreadAttribute(list.as_mut_ptr(), 0, 0x2_000d, jobs.as_ptr().cast(), size_of::<[nt::Word; 2]>() as u64, 0, 0)));
    let one = start("job-warten", 0, Some(&list)).unwrap();
    say!("darin: {} {}", is_in(one[0], one_job), is_in(one[0], two_job));
    TerminateJobObject(one_job, 4);
    say!("Ende: {}", ended(one[0]));
    close(one);
    limit(one_job, |limits| (limits[2], limits[5]) = (8, 0));
    say!("Grenze null: {:?}", limits_of(one_job)[5]);
    limit(one_job, |limits| (limits[2], limits[5]) = (8, 1));
    let full = start("job-warten", 0, None).unwrap();
    AssignProcessToJobObject(one_job, full[0]);
    match start("job-warten", 0, Some(&list)) {
        Ok(made) => {
            say!("über der Grenze: läuft");
            TerminateProcess(made[0], 1);
            close(made);
        }
        Err(error) => say!("über der Grenze: Fehler {error}"),
    }
    TerminateProcess(full[0], 1);
    close(full);
    [one_job, two_job].into_iter().for_each(|job| assert!(CloseHandle(job) != 0));

    // Mit Namen
    let name = wide("Local\\nyu-job");
    let job = CreateJobObjectW(null(), name.as_ptr());
    SetLastError(0);
    let again = CreateJobObjectW(null(), name.as_ptr());
    say!("noch einmal angelegt: {} {}", again != 0, GetLastError());
    let seen = OpenJobObjectW(4, 0, name.as_ptr());
    SetLastError(0);
    say!("geöffnet: {}, beenden damit: {}", seen != 0, result(TerminateJobObject(seen, 1)));
    [job, again, seen].into_iter().for_each(|job| assert!(CloseHandle(job) != 0));
    SetLastError(0);
    say!("nach dem Schließen: {} {}", OpenJobObjectW(4, 0, name.as_ptr()), GetLastError());
    core::mem::take(&mut *&raw mut SEEN)
}
/// Was dieses Programm als Kind tut
pub unsafe fn child(mode: &str) -> u32 {
    match mode {
        "job-warten" => Sleep(15_000),
        "job-eltern" => {
            start("job-warten", 0, None).unwrap();
            Sleep(15_000);
        }
        "job-ausbruch" => {
            let mut code = 0;
            for flags in [BREAKAWAY, 0] {
                code = code * 0x1_0000 + match start("job-ende", flags, None) {
                    Ok(made) => {
                        WaitForSingleObject(made[0], 5000);
                        close(made);
                        // Ob es noch im Job ist, zeigen dort die Zähler.
                        0x100
                    }
                    Err(error) => error,
                };
            }
            return code;
        }
        "job-speicher" => {
            // Was das Programm selbst braucht, zählt mit. PROCESS_MEMORY_COUNTERS: zwei Zahlen, dann Größen, die siebte ist der belegte Speicher.
            let mut own = [0 as nt::Word; 10];
            assert!(K32GetProcessMemoryInfo(GetCurrentProcess(), own.as_mut_ptr(), if WORD == 8 { 72 } else { 40 }) != 0);
            let own = own[if WORD == 8 { 7 } else { 8 }] as u64;
            let mut got = 0u32;
            while got < 100 && VirtualAlloc(0, 1 << 20, 0x3000, 4) != 0 {
                got += 1;
            }
            // Genau bis zur Grenze: Eins mehr passt nicht hinein. Auf ein MiB für die Verwaltung kommt es nicht an.
            return GetLastError() * 0x1_0000 + u32::from((62 << 20..=64 << 20).contains(&(own + (u64::from(got) << 20))));
        }
        "job-fenster" => {
            // Je ein Byte: öffnen, lesen, abfragen, ändern. 0 = ging, sonst der Fehler
            let mut code = 0;
            let mut note = |ok: bool| {
                code = code << 8 | if ok { 0 } else { GetLastError().min(255) };
                SetLastError(0);
            };
            SetLastError(0);
            note(OpenClipboard(0) != 0);
            note(GetClipboardData(13) != 0);
            CloseClipboard();
            let mut value = 0u32;
            note(SystemParametersInfoW(0x68, 0, (&raw mut value).cast(), 0) != 0);
            note(SystemParametersInfoW(0x69, value, null_mut(), 0) != 0);
            return code;
        }
        _ => {}
    }
    0
}
