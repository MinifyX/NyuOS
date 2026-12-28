// SPDX-License-Identifier: GPL-2.0-or-later
//! `rstrtmgr`: Welche Programme benutzen diese Dateien? Damit fragen Installer nach, bevor sie etwas ersetzen.
use alloc::{format, vec, vec::Vec};
use base::text;
use client::{ntdll::{NtClose, NtQueryInformationFile}, Mutex};

use nt::{access::*, system::FILE_PROCESS_IDS, Status};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn OpenProcess(access: u32, inherit: i32, id: u32) -> u64;
    fn TerminateProcess(process: u64, code: u32) -> i32;
    fn GetProcessTimes(process: u64, start: *mut nt::Full, end: *mut nt::Full, kernel: *mut nt::Full, user: *mut nt::Full) -> i32;
    fn QueryFullProcessImageNameW(process: u64, flags: u32, buffer: *mut u16, size: *mut u32) -> i32;
    fn ProcessIdToSessionId(id: u32, session: *mut u32) -> i32;
    fn GetSystemTimeAsFileTime(time: *mut nt::Full);
}
use client::kernel32::CreateFileW;

const OK: u32 = 0;
const INVALID_HANDLE: u32 = 6;
const NOT_SUPPORTED: u32 = 50;
const BAD_ARGUMENTS: u32 = 160;
const MORE_DATA: u32 = 234;
const FAIL_SHUTDOWN: u32 = 351;
const FAIL_RESTART: u32 = 352;
const MAX_SESSIONS: u32 = 353;

struct Session {
    id: u32,
    files: Vec<Vec<u16>>,
    /// Einzeln genannte Prozesse mit ihrem Start
    processes: Vec<(u32, u64)>,
}
static SESSIONS: Mutex<(u32, Vec<Session>)> = Mutex::new((0, Vec::new()));

/// Prozess und sein Start, damit eine wiederverwendete Nummer nicht als derselbe gilt
unsafe fn start_of(id: u32) -> Option<u64> {
    let process = OpenProcess(PROCESS_QUERY_LIMITED, 0, id);
    if process == 0 {
        return None;
    }
    let mut times = [0u64; 4];
    let [start, end, kernel, user] = times.each_mut().map(|time| time as *mut u64);
    let known = GetProcessTimes(process, start, end, kernel, user) != 0;
    NtClose(process);
    known.then_some(times[0])
}
unsafe fn users(file: &[u16]) -> Vec<u32> {
    const EVERYONE: u32 = 7;
    const EXISTING: u32 = 3;
    const FOLDERS_TOO: u32 = 0x200_0000;
    let handle = CreateFileW(file.as_ptr(), FILE_READ_ATTRIBUTES, EVERYONE, 0, EXISTING, FOLDERS_TOO, 0);
    if handle == u64::MAX {
        return Vec::new();
    }
    let mut list = vec![0u64; 65];
    let mut status;
    loop {
        status = NtQueryInformationFile(handle, &mut [0; 2], list.as_mut_ptr().cast(), 8 * list.len() as u32, FILE_PROCESS_IDS);
        if status != Status::INFO_LENGTH_MISMATCH || list.len() > 1 << 16 {
            break;
        }
        list = vec![0; 2 * list.len()];
    }
    NtClose(handle);
    if status != Status::SUCCESS { Vec::new() } else { list[1..][..list[0] as usize].iter().map(|&id| id as u32).collect() }
}
/// Alle, die gerade im Weg sind
unsafe fn found(files: &[Vec<u16>], processes: &[(u32, u64)]) -> Vec<(u32, u64)> {
    let mut found: Vec<(u32, u64)> = Vec::new();
    let named = processes.iter().copied().filter(|&(id, start)| start_of(id) == Some(start));
    for (id, start) in files.iter().flat_map(|file| users(file)).filter_map(|id| Some((id, start_of(id)?))).chain(named) {
        if !found.contains(&(id, start)) {
            found.push((id, start));
        }
    }
    found
}
type Wanted = (Vec<Vec<u16>>, Vec<(u32, u64)>);
fn session(id: u32) -> Option<Wanted> {
    SESSIONS.lock().1.iter().find(|session| session.id == id).map(|session| (session.files.clone(), session.processes.clone()))
}

#[bridge::export]
pub unsafe extern "system" fn RmStartSession(target: *mut u32, _flags: u32, key: *mut u16) -> u32 {
    if target.is_null() || key.is_null() {
        return BAD_ARGUMENTS;
    }
    let mut now = 0;
    GetSystemTimeAsFileTime(&mut now);
    let mut sessions = SESSIONS.lock();
    if sessions.1.len() >= 64 {
        return MAX_SESSIONS;
    }
    let id = sessions.0;
    sessions.0 = id.wrapping_add(1);
    sessions.1.push(Session { id, files: Vec::new(), processes: Vec::new() });
    target.write(id);
    for (i, unit) in format!("{now:016x}{id:016x}\0").encode_utf16().enumerate() {
        key.add(i).write(unit);
    }
    OK
}
/// Eine Sitzung gilt nur in dem Programm, das sie angefangen hat.
#[bridge::export]
pub extern "system" fn RmJoinSession(_target: *mut u32, _key: *const u16) -> u32 {
    NOT_SUPPORTED
}
#[bridge::export]
pub extern "system" fn RmEndSession(id: u32) -> u32 {
    let mut sessions = SESSIONS.lock();
    let before = sessions.1.len();
    sessions.1.retain(|session| session.id != id);
    if sessions.1.len() == before { INVALID_HANDLE } else { OK }
}
#[bridge::export]
pub unsafe extern "system" fn RmRegisterResources(id: u32, file_count: u32, files: *const *const u16, process_count: u32,
    processes: *const [u32; 3], _service_count: u32, _services: u64) -> u32 {
    if file_count > 0 && files.is_null() || process_count > 0 && processes.is_null() {
        return BAD_ARGUMENTS;
    }
    let mut sessions = SESSIONS.lock();
    let Some(session) = sessions.1.iter_mut().find(|session| session.id == id) else { return INVALID_HANDLE };
    for i in 0..file_count as usize {
        let name = files.add(i).read();
        if name.is_null() {
            return BAD_ARGUMENTS;
        }
        session.files.push([text::slice(name), &[0]].concat());
    }
    for i in 0..process_count as usize {
        let [process, low, high] = processes.add(i).read();
        session.processes.push((process, u64::from(high) << 32 | u64::from(low)));
    }
    OK
}
/// RM_PROCESS_INFO: Prozess mit Start, Name, Dienst, Art, Zustand, Sitzung, neu startbar
const INFO: usize = 668;
#[bridge::export]
pub unsafe extern "system" fn RmGetList(id: u32, needed: *mut u32, count: *mut u32, target: *mut u8, reasons: *mut u32) -> u32 {
    if needed.is_null() || count.is_null() || reasons.is_null() {
        return BAD_ARGUMENTS;
    }
    let Some((files, processes)) = session(id) else { return INVALID_HANDLE };
    let found = found(&files, &processes);
    needed.write(found.len() as u32);
    reasons.write(0);
    if (count.read() as usize) < found.len() || !found.is_empty() && target.is_null() {
        return MORE_DATA;
    }
    count.write(found.len() as u32);
    for (i, &(id, start)) in found.iter().enumerate() {
        let mut info = [0u8; INFO];
        let mut put = |at: usize, value: u32| info[at..at + 4].copy_from_slice(&value.to_le_bytes());
        let mut seat = 0;
        ProcessIdToSessionId(id, &mut seat);
        // Art unbekannt, läuft
        for (at, value) in [(0, id), (4, start as u32), (8, (start >> 32) as u32), (656, 1), (660, seat)] {
            put(at, value);
        }
        let (mut path, mut size) = ([0u16; 520], 520);
        let process = OpenProcess(PROCESS_QUERY_LIMITED, 0, id);
        if process != 0 && QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut size) != 0 {
            let name = path[..size as usize].rsplit(|&unit| unit == u16::from(b'\\')).next().unwrap_or(&[]);
            for (i, unit) in name.iter().take(255).enumerate() {
                info[12 + 2 * i..14 + 2 * i].copy_from_slice(&unit.to_le_bytes());
            }
        }
        if process != 0 {
            NtClose(process);
        }
        core::ptr::copy_nonoverlapping(info.as_ptr(), target.add(i * INFO), INFO);
    }
    OK
}
/// Freundlich bitten geht noch nicht. Nur wer ausdrücklich das harte Beenden verlangt, bekommt es.
#[bridge::export]
pub unsafe extern "system" fn RmShutdown(id: u32, flags: u32, _progress: u64) -> u32 {
    const FORCE: u32 = 1;
    let Some((files, processes)) = session(id) else { return INVALID_HANDLE };
    let found = found(&files, &processes);
    if found.is_empty() {
        return OK;
    }
    if flags & FORCE == 0 {
        return FAIL_SHUTDOWN;
    }
    let mut result = OK;
    for (id, _) in found {
        let process = OpenProcess(PROCESS_TERMINATE, 0, id);
        if process == 0 || TerminateProcess(process, 1) == 0 {
            result = FAIL_SHUTDOWN;
        }
        if process != 0 {
            NtClose(process);
        }
    }
    result
}
#[bridge::export]
pub extern "system" fn RmRestart(id: u32, _flags: u32, _progress: u64) -> u32 {
    if session(id).is_none() { INVALID_HANDLE } else { FAIL_RESTART }
}
#[bridge::export]
pub extern "system" fn RmCancelCurrentTask(id: u32) -> u32 {
    if session(id).is_none() { INVALID_HANDLE } else { OK }
}
