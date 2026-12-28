// SPDX-License-Identifier: GPL-2.0-or-later
//! Ereignisprotokoll über `advapi32`: öffnen, lesen, Angaben prüfen. Läuft genauso auf echtem Windows, die Zeilen sind dort dieselben.
//! Dort wird nichts geschrieben und nichts geleert, und was in den Protokollen steht, kommt in keiner Zeile vor. Schreiben prüft
//! `written`, das läuft nur unter NyuOS.
use crate::wide;
use alloc::{format, string::String, vec, vec::Vec};
use core::ptr::{null, null_mut};

#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn RegisterEventSourceW(server: *const u16, source: *const u16) -> u64;
    fn RegisterEventSourceA(server: *const u8, source: *const u8) -> u64;
    fn DeregisterEventSource(log: u64) -> i32;
    fn OpenEventLogW(server: *const u16, name: *const u16) -> u64;
    fn OpenEventLogA(server: *const u8, name: *const u8) -> u64;
    fn OpenBackupEventLogW(server: *const u16, file: *const u16) -> u64;
    fn CloseEventLog(log: u64) -> i32;
    fn ClearEventLogW(log: u64, file: *const u16) -> i32;
    fn BackupEventLogW(log: u64, file: *const u16) -> i32;
    fn GetNumberOfEventLogRecords(log: u64, count: *mut u32) -> i32;
    fn GetOldestEventLogRecord(log: u64, number: *mut u32) -> i32;
    fn NotifyChangeEventLog(log: u64, event: u64) -> i32;
    fn GetEventLogInformation(log: u64, level: u32, buffer: *mut u32, size: u32, needed: *mut u32) -> i32;
    fn ReadEventLogW(log: u64, flags: u32, from: u32, buffer: *mut u8, size: u32, read: *mut u32, needed: *mut u32) -> i32;
    fn ReadEventLogA(log: u64, flags: u32, from: u32, buffer: *mut u8, size: u32, read: *mut u32, needed: *mut u32) -> i32;
    fn ReportEventW(log: u64, kind: u16, category: u16, id: u32, user: *const u8, texts: u16, size: u32, all: *const *const u16, data: *const u8) -> i32;
    fn ReportEventA(log: u64, kind: u16, category: u16, id: u32, user: *const u8, texts: u16, size: u32, all: *const *const u8, data: *const u8) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
    fn CreateEventW(security: u64, manual: i32, set: i32, name: *const u16) -> u64;
    fn WaitForSingleObject(handle: u64, time: u32) -> u32;
    fn CloseHandle(handle: u64) -> i32;
    fn DeleteFileW(name: *const u16) -> i32;
}
const SEQUENTIAL: u32 = 1;
const SEEK: u32 = 2;
const FORWARDS: u32 = 4;
const BACKWARDS: u32 = 8;

/// „ja“ oder die Fehlernummer
unsafe fn verdict(work: impl FnOnce() -> bool) -> String {
    SetLastError(0);
    if work() { "ja".into() } else { format!("Fehler {}", GetLastError()) }
}
/// Liest einmal mit so viel Platz: gelesene und nötige Bytes und der Anfang des Puffers.
unsafe fn read(log: u64, flags: u32, from: u32, room: usize) -> (String, u32, u32, Vec<u8>) {
    let (mut buffer, mut got, mut needed) = (vec![0u64; room / 8 + 1], 7777, 7777);
    let answer = verdict(|| ReadEventLogW(log, flags, from, buffer.as_mut_ptr().cast(), room as u32, &mut got, &mut needed) != 0);
    let bytes = core::slice::from_raw_parts(buffer.as_ptr().cast::<u8>(), room).to_vec();
    (answer, got, needed, bytes)
}
fn number(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}
/// Genau ein Eintrag: erst fragen, wie groß er ist, dann holen
unsafe fn one(log: u64, flags: u32, from: u32) -> Result<Vec<u8>, String> {
    let (answer, _, needed, _) = read(log, flags, from, 0);
    if answer != "Fehler 122" {
        return Err(answer);
    }
    let (answer, got, _, mut bytes) = read(log, flags, from, needed as usize);
    bytes.truncate(got as usize);
    if answer == "ja" { Ok(bytes) } else { Err(answer) }
}
/// Stimmt der Aufbau eines Eintrags (EVENTLOGRECORD)?
fn shape(bytes: &[u8], wide: bool) -> String {
    let unit = if wide { 2 } else { 1 };
    let end = |mut at: usize| {
        while bytes[at..at + unit].iter().any(|&byte| byte != 0) {
            at += unit;
        }
        at + unit
    };
    let length = number(bytes, 0) as usize;
    let checks = [("Länge", length <= bytes.len() && length % 4 == 0 && number(bytes, length - 4) as usize == length), ("Kennzeichen", &bytes[4..8] == b"LfLe"),
        ("Zeit", number(bytes, 12) > 1_000_000_000 && number(bytes, 16) >= number(bytes, 12)),
        ("Name und Rechner", { let at = end(end(56)); at <= number(bytes, 36) as usize && at <= number(bytes, 44) as usize }),
        ("Kennung", number(bytes, 40) == 0 || number(bytes, 44) % 4 == 0 && bytes[number(bytes, 44) as usize] == 1),
        ("Daten", (number(bytes, 52) + number(bytes, 48)) as usize <= length - 4),
        ("Texte", { let count = number(bytes, 24) >> 16; (0..count).fold(number(bytes, 36) as usize, |at, _| end(at)) <= number(bytes, 52) as usize })];
    let wrong: Vec<&str> = checks.iter().filter(|check| !check.1).map(|check| check.0).collect();
    if wrong.is_empty() { "stimmt".into() } else { format!("falsch: {}", wrong.join(", ")) }
}

pub unsafe fn run() -> String {
    let mut out = String::new();
    let mut line = |name: &str, value: String| out += &format!("{name}: {value}\n");
    let [application, security, nowhere, empty] = ["Application", "Security", "Nyu gibt es nicht", ""].map(wide);
    // Quellen anmelden
    for (name, source) in [("Quelle", nowhere.as_ptr()), ("Quelle ohne Name", null()), ("Quelle mit leerem Namen", empty.as_ptr()), ("Quelle Security", security.as_ptr())] {
        let mut log = 0;
        line(name, verdict(|| {
            log = RegisterEventSourceW(null(), source);
            log != 0
        }));
        if log != 0 {
            line("  abmelden", verdict(|| DeregisterEventSource(log) != 0));
        }
    }
    let log = RegisterEventSourceA(null(), c"Nyu gibt es nicht".as_ptr().cast());
    line("Quelle A", format!("{}", log != 0));
    line("Quelle schließen", verdict(|| CloseEventLog(log) != 0));
    // Ohne gültiges Handle
    let mut value = 7777;
    line("abmelden ohne", verdict(|| DeregisterEventSource(0) != 0));
    line("schließen ohne", verdict(|| CloseEventLog(0) != 0));
    line("leeren ohne", verdict(|| ClearEventLogW(0, null()) != 0));
    line("sichern ohne", verdict(|| BackupEventLogW(0, nowhere.as_ptr()) != 0));
    line("zählen ohne", verdict(|| GetNumberOfEventLogRecords(0, &mut value) != 0));
    line("ältester ohne", verdict(|| GetOldestEventLogRecord(0, &mut value) != 0));
    line("melden ohne", verdict(|| ReportEventW(0, 4, 0, 1, null(), 0, 0, null(), null()) != 0));
    line("melden A ohne", verdict(|| ReportEventA(0, 4, 0, 1, null(), 0, 0, null(), null()) != 0));
    line("lesen ohne", read(0, SEQUENTIAL | FORWARDS, 0, 100).0);
    line("Benachrichtigung ohne", verdict(|| NotifyChangeEventLog(0, 0) != 0));
    line("Auskunft ohne", verdict(|| GetEventLogInformation(0, 0, &mut value, 4, &mut 0) != 0));
    // Protokolle öffnen
    for (name, wanted) in [("öffnen Application", application.as_ptr()), ("öffnen unbekannt", nowhere.as_ptr()), ("öffnen ohne Name", null()), ("öffnen leer", empty.as_ptr()),
        ("öffnen System", wide("System").as_ptr())] {
        let mut log = 0;
        line(name, verdict(|| {
            log = OpenEventLogW(null(), wanted);
            log != 0
        }));
        if log != 0 {
            line("  zählen", verdict(|| GetNumberOfEventLogRecords(log, &mut value) != 0));
            line("  schließen", verdict(|| CloseEventLog(log) != 0));
        }
    }
    line("Sicherung, die es nicht gibt", verdict(|| OpenBackupEventLogW(null(), wide(r"C:\Nyu gibt es nicht.evt").as_ptr()) != 0));
    let log = OpenEventLogA(null(), c"Application".as_ptr().cast());
    // Angaben beim Lesen
    for flags in [0, SEQUENTIAL, SEEK, FORWARDS, BACKWARDS, SEQUENTIAL | SEEK | FORWARDS, SEQUENTIAL | FORWARDS | BACKWARDS, 16 | SEQUENTIAL | FORWARDS] {
        let (answer, got, needed, _) = read(log, flags, 0, 0);
        line(&format!("Angaben {flags}"), format!("{answer}, gelesen {got}, nötig {}", if needed > 55 && needed != 7777 { "mehr als 55".into() } else { format!("{needed}") }));
    }
    line("lesen ohne Puffer", verdict(|| ReadEventLogW(log, SEQUENTIAL | FORWARDS, 0, null_mut(), 0, &mut value, &mut 0) != 0));
    let (mut oldest, mut count) = (0, 0);
    line("ältester", verdict(|| GetOldestEventLogRecord(log, &mut oldest) != 0 && oldest > 0));
    line("Anzahl", verdict(|| GetNumberOfEventLogRecords(log, &mut count) != 0 && count > 4));
    line("ältester ohne Ziel", verdict(|| GetOldestEventLogRecord(log, null_mut()) != 0));
    line("Anzahl ohne Ziel", verdict(|| GetNumberOfEventLogRecords(log, null_mut()) != 0));
    // Der Reihe nach und dann andersherum
    let place = |record: &Result<Vec<u8>, String>| record.as_ref().map_or_else(Clone::clone, |bytes| format!("{}", number(bytes, 8).wrapping_sub(oldest)));
    for (name, flags) in [("vor", SEQUENTIAL | FORWARDS), ("vor", SEQUENTIAL | FORWARDS), ("vor", SEQUENTIAL | FORWARDS), ("zurück", SEQUENTIAL | BACKWARDS), ("zurück", SEQUENTIAL | BACKWARDS),
        ("vor", SEQUENTIAL | FORWARDS), ("zurück", SEQUENTIAL | BACKWARDS), ("zurück", SEQUENTIAL | BACKWARDS), ("zurück", SEQUENTIAL | BACKWARDS), ("vor", SEQUENTIAL | FORWARDS)] {
        let record = one(log, flags, 0);
        line(name, format!("{}, Aufbau {}", place(&record), record.as_ref().map_or("–".into(), |bytes| shape(bytes, true))));
    }
    for (name, flags, from) in [("Stelle 2 vor", SEEK | FORWARDS, oldest + 2), ("danach vor", SEQUENTIAL | FORWARDS, 0), ("Stelle 3 zurück", SEEK | BACKWARDS, oldest + 3),
        ("danach zurück", SEQUENTIAL | BACKWARDS, 0), ("Stelle 0", SEEK | FORWARDS, 0), ("davor", SEEK | FORWARDS, oldest.wrapping_sub(1)), ("weit dahinter", SEEK | FORWARDS, 0xffff_fff0),
        ("weit dahinter zurück", SEEK | BACKWARDS, 0xffff_fff0)] {
        line(name, place(&one(log, flags, from)));
    }
    // Von hinten steht der neueste zuerst da.
    let other = OpenEventLogW(null(), application.as_ptr());
    let newest = one(other, SEQUENTIAL | BACKWARDS, 0).map(|bytes| number(&bytes, 8));
    line("neuester zuerst", format!("{}", newest.is_ok_and(|newest| newest >= oldest + count - 1)));
    // Ein großer Puffer nimmt mehrere.
    let (answer, got, needed, bytes) = read(other, SEEK | FORWARDS, oldest, 0x8000);
    let (mut at, mut found) = (0, Vec::new());
    while at + 56 < got as usize {
        found.push(number(&bytes, at + 8).wrapping_sub(oldest));
        at += number(&bytes, at) as usize;
    }
    line("viele auf einmal", format!("{answer}, nötig {needed}, ganz {}, mehrere {}, lückenlos {}", at == got as usize, found.len() > 1, found.iter().enumerate().all(|(i, &one)| one == i as u32)));
    let (mut buffer, mut got) = (vec![0u64; 0x2000], 0);
    line("lesen A", verdict(|| ReadEventLogA(other, SEEK | FORWARDS, oldest, buffer.as_mut_ptr().cast(), 0x10000, &mut got, &mut 0) != 0));
    line("Aufbau A", shape(core::slice::from_raw_parts(buffer.as_ptr().cast(), got as usize), false));
    line("zu groß", verdict(|| ReadEventLogW(other, SEEK | FORWARDS, oldest, buffer.as_mut_ptr().cast(), 0x80000, &mut got, &mut 0) != 0));
    // Auskunft und Benachrichtigung
    let mut needed = 7777;
    line("Auskunft", verdict(|| GetEventLogInformation(other, 0, &mut value, 4, &mut needed) != 0) + &format!(", nötig {needed}, voll {value}"));
    needed = 7777;
    line("Auskunft, zu klein", verdict(|| GetEventLogInformation(other, 0, &mut value, 3, &mut needed) != 0) + &format!(", nötig {needed}"));
    line("Auskunft 1", verdict(|| GetEventLogInformation(other, 1, &mut value, 4, &mut needed) != 0));
    let event = CreateEventW(0, 1, 0, null());
    line("Benachrichtigung", verdict(|| NotifyChangeEventLog(other, event) != 0));
    line("Benachrichtigung ohne Ereignis", verdict(|| NotifyChangeEventLog(other, 0) != 0));
    CloseEventLog(log);
    CloseEventLog(other);
    CloseHandle(event);
    out
}

/// Schreiben, Benachrichtigen, Sichern und wer leeren darf. Nur für NyuOS: Auf echtem Windows bliebe es in dessen Protokollen stehen.
pub unsafe fn written() {
    let name = wide("Prüfprogramm");
    let log = RegisterEventSourceW(null(), name.as_ptr());
    let texts = [wide("Erster Text"), wide("Zweiter: äöü €")];
    let pointers = [texts[0].as_ptr(), null(), texts[1].as_ptr()];
    let user = [1u8, 1, 0, 0, 0, 0, 0, 5, 18, 0, 0, 0];
    // So viele, dass sich danach vor- und zurückblättern lässt
    for id in 0..8 {
        assert!(ReportEventW(log, 4, 0, id, null(), 0, 0, null(), null()) != 0, "Eintrag {id}: {}", GetLastError());
    }
    assert!(ReportEventW(log, 2, 7, 0xc000_1234, user.as_ptr(), 3, 5, pointers.as_ptr(), b"Daten".as_ptr()) != 0, "{}", GetLastError());
    let reader = OpenEventLogW(null(), wide("Application").as_ptr());
    let units = |bytes: &[u8], at: usize, count: usize| -> Vec<String> {
        let all: Vec<u16> = bytes[at..].chunks_exact(2).map(|two| u16::from_le_bytes([two[0], two[1]])).collect();
        all.split(|&unit| unit == 0).take(count).map(String::from_utf16_lossy).collect()
    };
    let last = one(reader, SEQUENTIAL | BACKWARDS, 0).unwrap();
    assert!(shape(&last, true) == "stimmt" && number(&last, 20) == 0xc000_1234 && number(&last, 24) == 3 << 16 | 2 && number(&last, 28) == 7, "{last:?}");
    assert!(units(&last, 56, 1) == ["Prüfprogramm"] && units(&last, number(&last, 36) as usize, 3) == ["Erster Text", "", "Zweiter: äöü €"]);
    assert!(last[number(&last, 52) as usize..].starts_with(b"Daten") && number(&last, 48) == 5);
    // Wer es war, steht fest. Für das System ausgeben kann sich niemand.
    let sid = &last[number(&last, 44) as usize..][..number(&last, 40) as usize];
    assert!(sid.len() == 28 && sid[8] == 21, "{sid:?}");
    // Dasselbe schmal: Tabelle 1252 wird verstanden, heraus kommt die eingestellte, und die ist hier UTF-8.
    let narrow = [c"alt \xe4".as_ptr().cast::<u8>()];
    assert!(ReportEventA(log, 1, 0, 9, null(), 1, 0, narrow.as_ptr(), null()) != 0);
    let (mut buffer, mut got) = (vec![0u64; 64], 0);
    let fresh = OpenEventLogW(null(), wide("Application").as_ptr());
    let size = one(fresh, SEQUENTIAL | BACKWARDS, 0).unwrap().len();
    assert!(ReadEventLogA(fresh, SEEK | FORWARDS, number(&last, 8) + 1, buffer.as_mut_ptr().cast(), 512, &mut got, &mut 0) != 0 && (got as usize) < size);
    let bytes = core::slice::from_raw_parts(buffer.as_ptr().cast::<u8>(), got as usize);
    assert!(shape(bytes, false) == "stimmt" && bytes[56..].starts_with("Prüfprogramm\0".as_bytes()) && bytes[number(bytes, 36) as usize..].starts_with("alt ä\0".as_bytes()) && number(bytes, 40) == 0);
    // Falsche Angaben
    assert!(ReportEventW(log, 3, 0, 1, null(), 0, 0, null(), null()) == 0 && GetLastError() == 87);
    assert!(ReportEventW(log, 4, 0, 1, null(), 1, 0, null(), null()) == 0 && ReportEventW(log, 4, 0, 1, null(), 0, 5, null(), null()) == 0);
    let long = [vec![b'x' as u16; 70_000].into_iter().chain([0]).collect::<Vec<u16>>()];
    assert!(ReportEventW(log, 4, 0, 1, null(), 1, 0, [long[0].as_ptr()].as_ptr(), null()) == 0, "zu langer Text");
    // Wer wartet, wird geweckt.
    let event = CreateEventW(0, 0, 0, null());
    assert!(NotifyChangeEventLog(reader, event) != 0 && WaitForSingleObject(event, 0) == 258);
    assert!(ReportEventW(log, 4, 0, 10, null(), 0, 0, null(), null()) != 0);
    assert!(WaitForSingleObject(event, 10_000) == 0, "niemand meldet den neuen Eintrag");
    // Sichern und die Sicherung lesen, eine vorhandene Datei bleibt stehen
    let file = wide(r"C:\Benutzer\Nutzer\ereignisse.evt");
    DeleteFileW(file.as_ptr());
    let mut count = [0; 2];
    assert!(BackupEventLogW(reader, file.as_ptr()) != 0 && GetNumberOfEventLogRecords(reader, &mut count[0]) != 0, "{}", GetLastError());
    assert!(BackupEventLogW(reader, file.as_ptr()) == 0 && GetLastError() == 183, "{}", GetLastError());
    let backup = OpenBackupEventLogW(null(), file.as_ptr());
    assert!(backup != 0 && GetNumberOfEventLogRecords(backup, &mut count[1]) != 0 && count[0] == count[1], "{count:?} {}", GetLastError());
    assert!(one(backup, SEEK | FORWARDS, number(&last, 8)).unwrap() == last);
    assert!(ReportEventW(backup, 4, 0, 1, null(), 0, 0, null(), null()) == 0 && ClearEventLogW(backup, null()) == 0 && CloseEventLog(backup) != 0);
    DeleteFileW(file.as_ptr());
    // Leeren darf nur ein Administrator, und Sicherheit sieht auch nur er.
    assert!(ClearEventLogW(reader, null()) == 0 && GetLastError() == 5, "{}", GetLastError());
    assert!(OpenEventLogW(null(), wide("Security").as_ptr()) == 0 && GetLastError() == 1314, "{}", GetLastError());
    for log in [reader, fresh] {
        assert!(CloseEventLog(log) != 0 && CloseEventLog(log) == 0);
    }
    assert!(DeregisterEventSource(log) != 0);
    CloseHandle(event);
}
