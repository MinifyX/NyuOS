// SPDX-License-Identifier: GPL-2.0-or-later
//! Das Ereignisprotokoll, wie es Programme seit Windows NT kennen. Geführt wird es im Kernel, siehe `nt::event`. Er entscheidet
//! auch, wer was sieht, und trägt ein, welches Programm für wen schreibt. Fehlernummern wie am echten Windows gemessen.
//!
//! Drei Protokolle gibt es: `Application`, `System` und `Security`. Programme schreiben immer in das erste. Eine Sicherung ist
//! eine .evt-Datei nach der Beschreibung von Microsoft.
use crate::{account::sid, *};
use alloc::{string::String, vec};
use base::text::from_ansi;
use client::{kernel32::{CloseHandle, CreateFileW, Sleep}, last_error, Mutex, NO_HANDLE};
use core::ptr::null_mut;
use ereignisse::{Entry, CHANNELS, PROGRAMS, SECURITY, SYSTEM};
use nt::event::EventHead;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetComputerNameW(name: *mut u16, size: *mut u32) -> i32;
    fn ReadFile(file: u64, buffer: *mut u8, length: u32, read: *mut u32, overlapped: u64) -> i32;
    fn WriteFile(file: u64, buffer: *const u8, length: u32, written: *mut u32, overlapped: u64) -> i32;
    fn GetFileSizeEx(file: u64, size: *mut nt::Full) -> i32;
    fn GetCurrentProcess() -> u64;
    fn DuplicateHandle(from: u64, handle: u64, to: u64, result: *mut u64, access: u32, inherit: i32, options: u32) -> i32;
    fn CreateThread(security: u64, stack: u64, entry: usize, argument: u64, flags: u32, id: *mut u32) -> u64;
    fn SetEvent(event: u64) -> i32;
}

const ACCESS_DENIED: u32 = 5;
const INVALID_HANDLE: u32 = 6;
const END: u32 = 38;
const INVALID_PARAMETER: u32 = 87;
const TOO_SMALL: u32 = 122;
const INVALID_LEVEL: u32 = 124;
const PRIVILEGE_NOT_HELD: u32 = 1314;
const FILE_CORRUPT: u32 = 1500;
const UNREACHABLE: u32 = 1722;
const INVALID_BOUND: u32 = 1734;
const BAD_STUB: u32 = 1783;

/// Sekunden zwischen 1601 und 1970
const EPOCH: u64 = 11_644_473_600;
const HEAD: usize = 56;

/// Ein Eintrag für `ReadEventLog`, die Texte in UTF-16
type Record = (u32, Vec<u8>);
enum Source {
    Channel(u32),
    /// Eine Sicherung, ganz im Speicher
    File(Vec<Record>),
}
struct Log {
    id: u64,
    /// So heißt die Quelle beim Schreiben.
    name: String,
    source: Source,
    /// Nur eine Quelle zum Schreiben hat nichts zu lesen.
    records: Vec<Record>,
    last: u32,
    /// Zwischen welchen Einträgen es weitergeht: die Nummer des nächsten nach vorn. `None`, bevor jemand gelesen hat.
    place: Option<u32>,
}
struct World {
    logs: Vec<Log>,
    next: u64,
    /// Wer bei neuen Einträgen geweckt werden will: Handle des Protokolls, eigenes Handle des Ereignisses, letzte gesehene Nummer
    waiting: Vec<(u64, u64, u32, u32)>,
    watching: bool,
}
static WORLD: Mutex<World> = Mutex::new(World { logs: Vec::new(), next: 1, waiting: Vec::new(), watching: false });

fn load(channel: u32, after: u32) -> Result<Vec<Entry>, u32> {
    let (mut text, mut needed) = (vec![0u8; 4096], 0);
    loop {
        match unsafe { NyuQueryEvents(channel, after, text.as_mut_ptr(), text.len() as u32, &mut needed) } {
            Status::SUCCESS => break,
            Status::BUFFER_TOO_SMALL => text.resize(needed as usize + 4096, 0),
            status => return Err(unsafe { RtlNtStatusToDosError(status) }),
        }
    }
    Ok(core::str::from_utf8(&text[..needed as usize]).map(ereignisse::read_all).unwrap_or_default())
}
fn channel_of(name: &str) -> u32 {
    [("system", SYSTEM), ("security", SECURITY)].iter().find(|one| name.eq_ignore_ascii_case(one.0)).map_or(PROGRAMS, |one| one.1)
}
/// Der kurze Name dieses PCs, so heißt auch der Bereich seiner Konten
pub fn computer() -> Vec<u16> {
    let (mut name, mut size) = ([0u16; 64], 64);
    if unsafe { GetComputerNameW(name.as_mut_ptr(), &mut size) } == 0 { encode("PC") } else { name[..size as usize].to_vec() }
}
/// Kennung aus ihrer Schreibweise `S-1-5-…`
fn sid_of(text: &str) -> Option<Vec<u8>> {
    let mut parts = text.strip_prefix("S-1-")?.split('-').map(str::parse::<u32>);
    let authority = parts.next()?.ok()?;
    let rest: Vec<u32> = parts.collect::<Result<_, _>>().ok()?;
    Some(sid(authority as u8, &rest))
}
/// EVENTLOGRECORD: 56 Bytes, Quelle, Rechner, Kennung, Texte, Daten und noch einmal die Länge
fn record(number: u32, times: [u32; 2], numbers: [u32; 3], strings: [&[u8]; 2], user: &[u8], data: &[u8]) -> Vec<u8> {
    let [names, texts] = strings;
    let mut out = vec![0u8; HEAD];
    out.extend(names);
    if !user.is_empty() {
        out.resize(out.len().next_multiple_of(4), 0);
    }
    let user_at = out.len();
    out.extend(user);
    let texts_at = out.len();
    out.extend(texts);
    let data_at = out.len();
    out.extend(data);
    out.resize(out.len().next_multiple_of(4) + 4, 0);
    let length = out.len() as u32;
    let head = [length, u32::from_le_bytes(*b"LfLe"), number, times[0], times[1], numbers[0], numbers[1], numbers[2], 0, texts_at as u32, user.len() as u32,
        user_at as u32, data.len() as u32, data_at as u32];
    for (to, value) in out.chunks_exact_mut(4).zip(head) {
        to.copy_from_slice(&value.to_le_bytes());
    }
    out[length as usize - 4..].copy_from_slice(&length.to_le_bytes());
    out
}
fn ended<'a>(texts: impl Iterator<Item = &'a [u16]>) -> Vec<u8> {
    texts.flat_map(|text| text.iter().copied().chain([0])).flat_map(u16::to_le_bytes).collect()
}
fn from_entry(entry: &Entry, computer: &[u16]) -> Record {
    let time = (entry.time / 10_000_000).saturating_sub(EPOCH) as u32;
    let texts: Vec<Vec<u16>> = entry.texts.iter().map(|text| encode(text)).collect();
    let user = if entry.named { sid_of(&entry.user).unwrap_or_default() } else { Vec::new() };
    (entry.number, record(entry.number, [time; 2], [entry.id, entry.level & 0xffff | (texts.len() as u32) << 16, entry.category & 0xffff],
        [&ended([&encode(&entry.source)[..], computer].into_iter()), &ended(texts.iter().map(|text| &text[..]))], &user, &entry.data))
}
fn number(bytes: &[u8], at: usize) -> usize {
    bytes.get(at..at + 4).map_or(0, |four| u32::from_le_bytes([four[0], four[1], four[2], four[3]]) as usize)
}
/// Derselbe Eintrag mit Texten in der Codeseite. Er kam entweder von hier oder ist beim Öffnen der Sicherung geprüft.
fn narrowed(bytes: &[u8]) -> Vec<u8> {
    let convert = |from: usize, count: usize| {
        let units: Vec<u16> = bytes[from..].chunks_exact(2).map(|two| u16::from_le_bytes([two[0], two[1]])).collect();
        units.split(|&unit| unit == 0).take(count).flat_map(|text| narrow(text).into_iter().chain([0])).collect::<Vec<u8>>()
    };
    let part = |size: usize, at: usize| &bytes[number(bytes, at)..number(bytes, at) + number(bytes, size)];
    let word = |at: usize| number(bytes, at) as u32;
    record(word(8), [word(12), word(16)], [word(20), word(24), word(28)], [&convert(HEAD, 2), &convert(number(bytes, 36), number(bytes, 24) >> 16)], part(40, 44), part(48, 52))
}
/// Passt alles, worauf er zeigt, in ihn hinein?
fn is_sound(bytes: &[u8]) -> bool {
    let end = bytes.len() - 4;
    let texts = |from: usize, count: usize| {
        let mut left = count;
        for two in bytes[from.min(end)..end].chunks_exact(2) {
            if left == 0 {
                break;
            }
            left -= usize::from(two == [0, 0]);
        }
        left == 0
    };
    let fits = |size: usize, at: usize| number(bytes, at).checked_add(number(bytes, size)).is_some_and(|sum| sum <= end);
    number(bytes, 36) % 2 == 0 && texts(HEAD, 2) && texts(number(bytes, 36), number(bytes, 24) >> 16) && fits(40, 44) && fits(48, 52)
}

impl Log {
    /// Holt, was seit dem letzten Mal dazukam.
    fn refresh(&mut self) -> Result<(), u32> {
        if let Source::Channel(channel) = self.source {
            let new = load(channel, self.last)?;
            let computer = computer();
            self.last = new.last().map_or(self.last, |entry| entry.number);
            self.records.extend(new.iter().map(|entry| from_entry(entry, &computer)));
        }
        Ok(())
    }
    /// Nummern der Einträge, die es gerade gibt
    fn numbers(&self) -> Result<Vec<u32>, u32> {
        Ok(match &self.source {
            Source::Channel(channel) => load(*channel, 0)?.iter().map(|entry| entry.number).collect(),
            Source::File(records) => records.iter().map(|record| record.0).collect(),
        })
    }
}
fn with<T>(log: u64, work: impl FnOnce(&mut Log) -> Result<T, u32>) -> Result<T, u32> {
    work(WORLD.lock().logs.iter_mut().find(|other| other.id == log).ok_or(INVALID_HANDLE)?)
}
fn finish(result: Result<(), u32>) -> i32 {
    result.map_or_else(fail, |()| 1)
}
fn add(name: String, source: Source, records: Vec<Record>) -> u64 {
    let mut world = WORLD.lock();
    // Bei 32 Bit reicht dafür ein halbes Handle, und null ist es nie.
    let id = world.next * 4 + 0x7e00_0000;
    world.next += 1;
    world.logs.push(Log { id, name, source, records, last: 0, place: None });
    id
}
unsafe fn text(from: *const u16) -> Option<String> {
    (!from.is_null()).then(|| from_utf16(slice(from)).collect()).filter(|text: &String| !text.is_empty())
}
unsafe fn text_ansi(from: *const u8) -> Option<Vec<u16>> {
    (!from.is_null()).then(|| utf16(from_ansi(slice(from))).chain([0]).collect())
}
fn pointer(text: &Option<Vec<u16>>) -> *const u16 {
    text.as_ref().map_or(null_mut(), |text| text.as_ptr())
}
/// Andere Rechner lassen sich noch nicht erreichen.
unsafe fn is_here(server: *const u16) -> bool {
    text(server).is_none_or(|server| {
        let name = server.trim_start_matches('\\');
        name == "." || name.eq_ignore_ascii_case("localhost") || name.eq_ignore_ascii_case(&from_utf16(&computer()).collect::<String>())
    })
}

#[bridge::export]
pub unsafe extern "system" fn RegisterEventSourceW(server: *const u16, source: *const u16) -> u64 {
    let Some(name) = text(source) else { return fail(INVALID_PARAMETER) as u64 };
    if !is_here(server) {
        return fail(UNREACHABLE) as u64;
    }
    if name.eq_ignore_ascii_case("Security") {
        return fail(ACCESS_DENIED) as u64;
    }
    add(name, Source::Channel(PROGRAMS), Vec::new())
}
#[bridge::export]
pub unsafe extern "system" fn RegisterEventSourceA(server: *const u8, source: *const u8) -> u64 {
    let (server, source) = (text_ansi(server), text_ansi(source));
    RegisterEventSourceW(pointer(&server), pointer(&source))
}
/// Unbekannte Namen öffnen `Application`, wie bei Windows.
#[bridge::export]
pub unsafe extern "system" fn OpenEventLogW(server: *const u16, name: *const u16) -> u64 {
    let Some(name) = text(name) else { return fail(INVALID_PARAMETER) as u64 };
    if !is_here(server) {
        return fail(UNREACHABLE) as u64;
    }
    let channel = channel_of(&name);
    if channel == SECURITY && load(channel, u32::MAX).is_err() {
        return fail(PRIVILEGE_NOT_HELD) as u64;
    }
    add(name, Source::Channel(channel), Vec::new())
}
#[bridge::export]
pub unsafe extern "system" fn OpenEventLogA(server: *const u8, name: *const u8) -> u64 {
    let (server, name) = (text_ansi(server), text_ansi(name));
    OpenEventLogW(pointer(&server), pointer(&name))
}
#[bridge::export]
pub extern "system" fn CloseEventLog(log: u64) -> i32 {
    let mut world = WORLD.lock();
    let Some(at) = world.logs.iter().position(|other| other.id == log) else { return fail(INVALID_HANDLE) };
    world.logs.remove(at);
    for gone in world.waiting.extract_if(.., |one| one.0 == log) {
        unsafe { CloseHandle(gone.1) };
    }
    1
}
#[bridge::export]
pub extern "system" fn DeregisterEventSource(log: u64) -> i32 {
    CloseEventLog(log)
}

fn report(log: u64, head: EventHead, texts: &[String], data: *const u8) -> i32 {
    let name = with(log, |log| match log.source {
        Source::Channel(_) => Ok(log.name.clone()),
        Source::File(_) => Err(INVALID_HANDLE),
    });
    let name = match name {
        Ok(name) => name,
        Err(error) => return fail(error),
    };
    let all: String = [&name].into_iter().chain(texts).flat_map(|text| [text.as_str(), "\0"]).collect();
    let head = EventHead { channel: PROGRAMS, text: all.len() as u32, ..head };
    match unsafe { NyuWriteEvent(&head, all.as_ptr(), data) } {
        // Mehr, als in einen Eintrag passt
        Status::NAME_TOO_LONG => fail(INVALID_BOUND),
        status => done(status),
    }
}
#[bridge::export]
pub unsafe extern "system" fn ReportEventW(log: u64, kind: u16, category: u16, id: u32, user: *const u8, count: u16, size: u32, all: *const nt::Word, data: *const u8) -> i32 {
    if count > 0 && all.is_null() || size > 0 && data.is_null() {
        return fail(INVALID_PARAMETER);
    }
    let texts: Vec<String> = (0..usize::from(count)).map(|at| text(u64::from(all.add(at).read_unaligned()) as *const u16).unwrap_or_default()).collect();
    report(log, EventHead { level: kind.into(), id, category: category.into(), named: (!user.is_null()).into(), data: size, ..EventHead::default() }, &texts, data)
}
#[bridge::export]
pub unsafe extern "system" fn ReportEventA(log: u64, kind: u16, category: u16, id: u32, user: *const u8, count: u16, size: u32, all: *const nt::Word, data: *const u8) -> i32 {
    if count > 0 && all.is_null() || size > 0 && data.is_null() {
        return fail(INVALID_PARAMETER);
    }
    let texts: Vec<String> = (0..usize::from(count)).map(|at| {
        let from = u64::from(all.add(at).read_unaligned()) as *const u8;
        if from.is_null() { String::new() } else { from_ansi(slice(from)).collect() }
    }).collect();
    report(log, EventHead { level: kind.into(), id, category: category.into(), named: (!user.is_null()).into(), data: size, ..EventHead::default() }, &texts, data)
}

#[bridge::export]
pub unsafe extern "system" fn GetNumberOfEventLogRecords(log: u64, count: *mut u32) -> i32 {
    if count.is_null() {
        return fail(INVALID_PARAMETER);
    }
    finish(with(log, |log| log.numbers()).map(|all| count.write_unaligned(all.len() as u32)))
}
/// In einem leeren Protokoll ist es 0.
#[bridge::export]
pub unsafe extern "system" fn GetOldestEventLogRecord(log: u64, number: *mut u32) -> i32 {
    if number.is_null() {
        return fail(INVALID_PARAMETER);
    }
    finish(with(log, |log| log.numbers()).map(|all| number.write_unaligned(all.first().copied().unwrap_or(0))))
}
/// Voll wird keins, das Älteste macht Platz.
#[bridge::export]
pub unsafe extern "system" fn GetEventLogInformation(log: u64, level: u32, buffer: *mut u32, size: u32, needed: *mut u32) -> i32 {
    if level != 0 {
        return fail(INVALID_LEVEL);
    }
    finish(with(log, |_| {
        if buffer.is_null() || needed.is_null() {
            return Err(1780); // RPC_X_NULL_REF_POINTER
        }
        needed.write_unaligned(4);
        if size < 4 {
            return Err(TOO_SMALL);
        }
        buffer.write_unaligned(0);
        Ok(())
    }))
}

unsafe fn read(log: u64, flags: u32, from: u32, buffer: *mut u8, room: u32, got: *mut u32, needed: *mut u32, narrow: bool) -> i32 {
    const SEQUENTIAL: u32 = 1;
    const SEEK: u32 = 2;
    const FORWARDS: u32 = 4;
    const BACKWARDS: u32 = 8;
    const MOST: u32 = 0x7_ffff;
    let (way, order) = (flags & (SEQUENTIAL | SEEK), flags & (FORWARDS | BACKWARDS));
    if buffer.is_null() || got.is_null() || needed.is_null() || !matches!(way, SEQUENTIAL | SEEK) || !matches!(order, FORWARDS | BACKWARDS) {
        return fail(INVALID_PARAMETER);
    }
    if room > MOST {
        return fail(BAD_STUB);
    }
    finish(with(log, |log| {
        log.refresh()?;
        let Log { source, records, place, .. } = log;
        let all = if let Source::File(all) = source { all } else { records };
        // Zwischen zwei Einträgen kann einer fehlen. `at` = so viele liegen davor
        let mut at = match (*place, way, order) {
            (_, SEEK, _) => {
                let at = all.iter().position(|one| one.0 == from).ok_or(INVALID_PARAMETER)?;
                at + usize::from(order == BACKWARDS)
            }
            (Some(place), ..) => all.partition_point(|one| one.0 < place),
            (None, _, FORWARDS) => 0,
            _ => all.len(),
        };
        (got.write_unaligned(0), needed.write_unaligned(0));
        let mut written = 0;
        loop {
            let next = if order == FORWARDS { all.get(at) } else { at.checked_sub(1).map(|at| &all[at]) };
            let Some((number, record)) = next else { break };
            let shorter = narrow.then(|| narrowed(record));
            let record = shorter.as_ref().unwrap_or(record);
            if record.len() > room as usize - written {
                if written == 0 {
                    needed.write_unaligned(record.len() as u32);
                    return Err(TOO_SMALL);
                }
                break;
            }
            buffer.add(written).copy_from_nonoverlapping(record.as_ptr(), record.len());
            written += record.len();
            (at, *place) = if order == FORWARDS { (at + 1, Some(number + 1)) } else { (at - 1, Some(*number)) };
        }
        got.write_unaligned(written as u32);
        if written == 0 { Err(END) } else { Ok(()) }
    }))
}
#[bridge::export]
pub unsafe extern "system" fn ReadEventLogW(log: u64, flags: u32, from: u32, buffer: *mut u8, room: u32, got: *mut u32, needed: *mut u32) -> i32 {
    read(log, flags, from, buffer, room, got, needed, false)
}
#[bridge::export]
pub unsafe extern "system" fn ReadEventLogA(log: u64, flags: u32, from: u32, buffer: *mut u8, room: u32, got: *mut u32, needed: *mut u32) -> i32 {
    read(log, flags, from, buffer, room, got, needed, true)
}

/// Anfang und Ende einer .evt-Datei: ELF_LOGFILE_HEADER und ELF_EOF_RECORD, dazwischen die Einträge
fn file_of(records: &[Record]) -> Vec<u8> {
    const START: u32 = 0x30;
    let size: usize = records.iter().map(|record| record.1.len()).sum();
    let (oldest, next) = (records.first().map_or(0, |record| record.0), records.last().map_or(1, |record| record.0 + 1));
    let end = START + size as u32;
    let words = [START, u32::from_le_bytes(*b"LfLe"), 1, 1, START, end, next, oldest, end + 0x28, 0, 0, START];
    let tail = [0x28, 0x1111_1111, 0x2222_2222, 0x3333_3333, 0x4444_4444, START, end, next, oldest, 0x28];
    words.into_iter().flat_map(u32::to_le_bytes).chain(records.iter().flat_map(|record| record.1.iter().copied())).chain(tail.into_iter().flat_map(u32::to_le_bytes)).collect()
}
/// Einträge einer .evt-Datei, die nicht umläuft. So legt sie jede Sicherung an.
fn parse(bytes: &[u8]) -> Option<Vec<Record>> {
    if bytes.len() < 0x58 || number(bytes, 0) != 0x30 || &bytes[4..8] != b"LfLe" {
        return None;
    }
    let (mut at, mut all) = (0x30, Vec::new());
    loop {
        let length = number(bytes, at);
        let part = bytes.get(at..at.checked_add(length)?)?;
        if length == 0x28 && number(part, 4) == 0x1111_1111 {
            return Some(all);
        }
        if length < HEAD + 4 || length % 4 != 0 || &part[4..8] != b"LfLe" || !is_sound(part) || all.last().is_some_and(|last: &Record| last.0 as usize >= number(part, 8)) {
            return None;
        }
        all.push((number(part, 8) as u32, part.to_vec()));
        at += length;
    }
}
unsafe fn save(log: &Log, file: *const u16) -> Result<(), u32> {
    // GENERIC_WRITE, CREATE_NEW: Eine vorhandene Datei bleibt, wie sie ist.
    let records: Vec<Record> = match &log.source {
        Source::Channel(channel) => {
            let computer = computer();
            load(*channel, 0)?.iter().map(|entry| from_entry(entry, &computer)).collect()
        }
        Source::File(records) => records.clone(),
    };
    let target = CreateFileW(file, 0x4000_0000, 0, 0, 1, 0x80, 0);
    if target == NO_HANDLE {
        return Err(if last_error() == 80 { 183 } else { last_error() }); // ERROR_ALREADY_EXISTS
    }
    let bytes = file_of(&records);
    let mut written = 0;
    let done = WriteFile(target, bytes.as_ptr(), bytes.len() as u32, &mut written, 0) != 0 && written as usize == bytes.len();
    let error = last_error();
    CloseHandle(target);
    if done { Ok(()) } else { Err(error) }
}
#[bridge::export]
pub unsafe extern "system" fn BackupEventLogW(log: u64, file: *const u16) -> i32 {
    if text(file).is_none() {
        return fail(INVALID_PARAMETER);
    }
    finish(with(log, |log| save(log, file)))
}
#[bridge::export]
pub unsafe extern "system" fn BackupEventLogA(log: u64, file: *const u8) -> i32 {
    BackupEventLogW(log, pointer(&text_ansi(file)))
}
/// Leert es für alle. Das erlaubt der Kernel nur einem Administrator. Misslingt die Sicherung, bleibt alles stehen.
#[bridge::export]
pub unsafe extern "system" fn ClearEventLogW(log: u64, file: *const u16) -> i32 {
    finish(with(log, |log| {
        let Source::Channel(channel) = log.source else { return Err(INVALID_HANDLE) };
        if text(file).is_some() {
            save(log, file)?;
        }
        match NyuClearEvents(channel) {
            Status::SUCCESS => {
                (log.records, log.place) = (Vec::new(), None);
                Ok(())
            }
            status => Err(RtlNtStatusToDosError(status)),
        }
    }))
}
#[bridge::export]
pub unsafe extern "system" fn ClearEventLogA(log: u64, file: *const u8) -> i32 {
    ClearEventLogW(log, pointer(&text_ansi(file)))
}
#[bridge::export]
pub unsafe extern "system" fn OpenBackupEventLogW(server: *const u16, file: *const u16) -> u64 {
    /// Größer wird eine Sicherung von hier nie. Fremde dürfen etwas mehr haben.
    const MOST: u64 = 64 << 20;
    if text(file).is_none() {
        return fail(INVALID_PARAMETER) as u64;
    }
    if !is_here(server) {
        return fail(UNREACHABLE) as u64;
    }
    // GENERIC_READ, FILE_SHARE_READ, OPEN_EXISTING
    let source = CreateFileW(file, 0x8000_0000, 1, 0, 3, 0x80, 0);
    if source == NO_HANDLE {
        return 0;
    }
    let mut size = nt::Full::default();
    let mut bytes = Vec::new();
    if GetFileSizeEx(source, &mut size) != 0 && u64::from(size) <= MOST {
        bytes.resize(u64::from(size) as usize, 0);
        let mut got = 0;
        if ReadFile(source, bytes.as_mut_ptr(), bytes.len() as u32, &mut got, 0) == 0 || got as usize != bytes.len() {
            bytes.clear();
        }
    }
    CloseHandle(source);
    match parse(&bytes) {
        Some(records) => add(String::new(), Source::File(records), Vec::new()),
        None => fail(FILE_CORRUPT) as u64,
    }
}
#[bridge::export]
pub unsafe extern "system" fn OpenBackupEventLogA(server: *const u8, file: *const u8) -> u64 {
    let (server, file) = (text_ansi(server), text_ansi(file));
    OpenBackupEventLogW(pointer(&server), pointer(&file))
}

/// Weckt bei neuen Einträgen, nach höchstens einer Sekunde. Anders als bei Windows bleibt das Ereignis gesetzt, auch wenn gerade niemand
/// wartet, sonst ginge ein Eintrag verloren.
#[bridge::export]
pub unsafe extern "system" fn NotifyChangeEventLog(log: u64, event: u64) -> i32 {
    let mut world = WORLD.lock();
    let Some(channel) = world.logs.iter().find(|other| other.id == log).map(|other| if let Source::Channel(channel) = other.source { channel } else { CHANNELS as u32 }) else {
        return fail(INVALID_HANDLE);
    };
    let mut own = 0;
    // EVENT_MODIFY_STATE
    if DuplicateHandle(GetCurrentProcess(), event, GetCurrentProcess(), &mut own, 2, 0, 0) == 0 {
        return fail(INVALID_HANDLE);
    }
    let last = load(channel, 0).ok().and_then(|all| all.last().map(|entry| entry.number)).unwrap_or(0);
    world.waiting.push((log, own, channel, last));
    if !world.watching {
        let thread = CreateThread(0, 0, watch as *const () as usize, 0, 0, null_mut());
        world.watching = thread != 0;
        if thread == 0 {
            world.waiting.pop();
            CloseHandle(own);
            return 0;
        }
        CloseHandle(thread);
    }
    1
}
#[bridge::callback]
unsafe extern "system" fn watch(_: nt::Word) -> u32 {
    loop {
        Sleep(1000);
        let mut world = WORLD.lock();
        if world.waiting.is_empty() {
            world.watching = false;
            return 0;
        }
        for (_, event, channel, last) in &mut world.waiting {
            if let Some(new) = load(*channel, *last).ok().and_then(|all| all.last().map(|entry| entry.number)) {
                *last = new;
                SetEvent(*event);
            }
        }
    }
}
