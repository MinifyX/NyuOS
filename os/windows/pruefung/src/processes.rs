// SPDX-License-Identifier: GPL-2.0-or-later
//! Was läuft gerade? Prozesslisten, Zähler, Priorität, Verbindungen und blockierte Dateien. Läuft genauso auf Windows.
use crate::{api::*, say, wide, Random};
use alloc::{format, string::String, vec, vec::Vec};
use core::ptr::{null, null_mut};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateToolhelp32Snapshot(flags: u32, id: u32) -> u64;
    fn Process32FirstW(snapshot: u64, entry: *mut u8) -> i32;
    fn Process32NextW(snapshot: u64, entry: *mut u8) -> i32;
    fn Process32First(snapshot: u64, entry: *mut u8) -> i32;
    fn Process32Next(snapshot: u64, entry: *mut u8) -> i32;
    fn Thread32First(snapshot: u64, entry: *mut u8) -> i32;
    fn Thread32Next(snapshot: u64, entry: *mut u8) -> i32;
    fn Module32FirstW(snapshot: u64, entry: *mut u8) -> i32;
    fn Module32NextW(snapshot: u64, entry: *mut u8) -> i32;
    fn GetCurrentProcess() -> u64;
    fn GetCurrentThread() -> u64;
    fn GetCurrentProcessId() -> u32;
    fn OpenProcess(access: u32, inherit: i32, id: u32) -> u64;
    fn TerminateProcess(process: u64, code: u32) -> i32;
    fn GetExitCodeProcess(process: u64, code: *mut u32) -> i32;
    fn QueryFullProcessImageNameW(process: u64, flags: u32, buffer: *mut u16, size: *mut u32) -> i32;
    fn GetPriorityClass(process: u64) -> u32;
    fn SetPriorityClass(process: u64, class: u32) -> i32;
    fn GetThreadPriority(thread: u64) -> i32;
    fn SetThreadPriority(thread: u64, priority: i32) -> i32;
    fn GetProcessTimes(process: u64, start: *mut nt::Full, end: *mut nt::Full, kernel: *mut nt::Full, user: *mut nt::Full) -> i32;
    fn GetSystemTimes(idle: *mut nt::Full, kernel: *mut nt::Full, user: *mut nt::Full) -> i32;
    fn GetProcessIoCounters(process: u64, counters: *mut [nt::Full; 6]) -> i32;
    fn GetProcessHandleCount(process: u64, count: *mut u32) -> i32;
    fn GetActiveProcessorCount(group: u16) -> u32;
    fn GetCurrentProcessorNumber() -> u32;
    fn SetThreadAffinityMask(thread: u64, mask: u64) -> u64;
    fn SetProcessAffinityMask(process: u64, mask: u64) -> i32;
    fn FlushProcessWriteBuffers();
    fn GetProcessAffinityMask(process: u64, own: *mut u64, system: *mut u64) -> i32;
    fn IsWow64Process(process: u64, answer: *mut i32) -> i32;
    fn ProcessIdToSessionId(id: u32, session: *mut u32) -> i32;
    fn CreateEventW(security: u64, manual: i32, set: i32, name: *const u16) -> u64;
    fn CreateFileMappingW(file: u64, security: u64, protection: u32, high: u32, low: u32, name: *const u16) -> u64;
    fn MapViewOfFile(section: u64, access: u32, high: u32, low: u32, size: u64) -> u64;
    fn GetTempPathW(size: u32, buffer: *mut u16) -> u32;
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: u64, disposition: u32, flags: u32, template: u64) -> u64;
    fn DeleteFileW(name: *const u16) -> i32;
    fn GetTickCount64() -> nt::Full;
}
#[bridge::import]
#[link(name = "psapi", kind = "raw-dylib")]
extern "system" {
    fn EnumProcesses(ids: *mut u32, size: u32, used: *mut u32) -> i32;
    fn GetProcessMemoryInfo(process: u64, target: *mut nt::Word, size: u32) -> i32;
    fn GetPerformanceInfo(target: *mut nt::Word, size: u32) -> i32;
    fn QueryWorkingSetEx(process: u64, list: *mut [nt::Word; 2], size: u32) -> i32;
    fn EnumProcessModules(process: u64, target: *mut nt::Word, size: u32, needed: *mut u32) -> i32;
    fn GetModuleInformation(process: u64, module: u64, target: *mut [nt::Word; 3], size: u32) -> i32;
    fn GetModuleBaseNameW(process: u64, module: u64, buffer: *mut u16, size: u32) -> u32;
    fn GetProcessImageFileNameW(process: u64, buffer: *mut u16, size: u32) -> u32;
}
#[bridge::import]
#[link(name = "ntdll", kind = "raw-dylib")]
extern "system" {
    fn NtSuspendProcess(process: u64) -> u32;
    fn NtResumeProcess(process: u64) -> u32;
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn RegGetValueW(key: u64, below: *const u16, name: *const u16, flags: u32, kind: *mut u32, data: *mut u8, size: *mut u32) -> u32;
}
#[bridge::import]
#[link(name = "rstrtmgr", kind = "raw-dylib")]
extern "system" {
    fn RmStartSession(session: *mut u32, flags: u32, key: *mut u16) -> u32;
    fn RmRegisterResources(session: u32, files: u32, names: *const *const u16, processes: u32, which: u64, services: u32, service_names: u64) -> u32;
    fn RmGetList(session: u32, needed: *mut u32, count: *mut u32, target: *mut u8, reasons: *mut u32) -> u32;
    fn RmEndSession(session: u32) -> u32;
}
#[bridge::import]
#[link(name = "iphlpapi", kind = "raw-dylib")]
extern "system" {
    fn GetExtendedTcpTable(target: *mut u8, size: *mut u32, sorted: i32, family: u32, class: u32, reserved: u32) -> u32;
    fn GetExtendedUdpTable(target: *mut u8, size: *mut u32, sorted: i32, family: u32, class: u32, reserved: u32) -> u32;
    fn GetTcpTable(target: *mut u8, size: *mut u32, sorted: i32) -> u32;
}
#[bridge::import]
#[link(name = "ws2_32", kind = "raw-dylib")]
extern "system" {
    fn WSAStartup(version: u16, data: *mut u8) -> u32;
    fn socket(family: i32, kind: i32, protocol: i32) -> u64;
    fn closesocket(s: u64) -> i32;
    fn bind(s: u64, address: *const [u8; 16], length: i32) -> i32;
    fn listen(s: u64, waiting: i32) -> i32;
    fn getsockname(s: u64, address: *mut [u8; 16], length: *mut i32) -> i32;
}

const LIMITED: u32 = 0x1000;
const QUERY: u32 = 0x400;
const TERMINATE: u32 = 1;
const SET: u32 = 0x200;
const SUSPEND: u32 = 0x800;
const SECTION: &str = "NyuPruefungZaehler";

const IS_64: bool = size_of::<nt::Word>() == 8;
/// PROCESS_MEMORY_COUNTERS_EX wie mit 64 Bit, dort teilen sich Größe und Seitenfehler ein Feld
unsafe fn memory_of(process: u64, target: &mut [u64; 10], size: u32) -> i32 {
    let mut own = [0 as nt::Word; 11];
    let done = GetProcessMemoryInfo(process, own.as_mut_ptr(), if IS_64 { size } else { size / 2 + 4 });
    let own = own.map(|word| word as u64);
    *target = core::array::from_fn(|i| if IS_64 { own[i] } else if i == 0 { if own[0] == 44 { 80 } else { own[0] } } else { own[i + 1] });
    done
}
/// PERFORMANCE_INFORMATION wie mit 64 Bit
unsafe fn performance(target: &mut [u64; 13]) -> i32 {
    let mut own = [0 as nt::Word; 14];
    let done = GetPerformanceInfo(own.as_mut_ptr(), if IS_64 { 104 } else { 56 });
    let own = own.map(|word| word as u64);
    *target = core::array::from_fn(|i| match i {
        _ if IS_64 || i < 11 => own[i],
        11 => own[11] | own[12] << 32,
        _ => own[13],
    });
    done
}
/// Größe und Stelle des Namens: PROCESSENTRY32W, PROCESSENTRY32 und MODULEENTRY32W
const PROCESS: (usize, usize) = if IS_64 { (568, 44) } else { (556, 36) };
const NARROW_PROCESS: usize = if IS_64 { 304 } else { 296 };
const MODULE: (usize, usize) = if IS_64 { (1080, 48) } else { (1064, 32) };
macro_rules! ok {
    ($call:expr) => {{
        let result = $call;
        assert!(result != 0, "{}: Fehler {}", stringify!($call), GetLastError());
        result
    }};
}
macro_rules! fails {
    ($call:expr, $error:expr) => {{
        SetLastError(0);
        let result = $call;
        assert!(result == 0 && GetLastError() == $error, "{}: {result}, Fehler {}", stringify!($call), GetLastError());
    }};
}
fn number(entry: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(entry[at..at + 4].try_into().unwrap())
}
fn text(entry: &[u8], at: usize, room: usize) -> String {
    let units: Vec<u16> = entry[at..at + 2 * room].as_chunks::<2>().0.iter().map(|&unit| u16::from_le_bytes(unit)).take_while(|&unit| unit != 0).collect();
    String::from_utf16_lossy(&units)
}
unsafe fn list(flags: u32, id: u32, size: usize, first: impl Fn(u64, *mut u8) -> i32, next: impl Fn(u64, *mut u8) -> i32) -> Vec<Vec<u8>> {
    let snapshot = CreateToolhelp32Snapshot(flags, id);
    assert!(snapshot != u64::MAX, "Fehler {}", GetLastError());
    let mut found = Vec::new();
    let mut entry = vec![0u8; size];
    // Ohne Größe vorn geht nichts, danach fängt `first` jedes Mal von vorn an.
    fails!(first(snapshot, entry.as_mut_ptr()), 24);
    for _ in 0..2 {
        found.clear();
        entry[..4].copy_from_slice(&(size as u32).to_le_bytes());
        let mut more = first(snapshot, entry.as_mut_ptr());
        while more != 0 {
            assert!(number(&entry, 0) as usize == size);
            found.push(entry.clone());
            more = next(snapshot, entry.as_mut_ptr());
        }
        assert!(GetLastError() == 18, "Fehler {}", GetLastError());
    }
    CloseHandle(snapshot);
    found
}
unsafe fn processes() -> Vec<Vec<u8>> {
    list(2, 0, PROCESS.0, |all, entry| Process32FirstW(all, entry), |all, entry| Process32NextW(all, entry))
}
unsafe fn path_of(process: u64) -> String {
    let (mut path, mut size) = ([0u16; 520], 520);
    ok!(QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut size));
    String::from_utf16_lossy(&path[..size as usize])
}
unsafe fn temporary(name: &str) -> Vec<u16> {
    let mut folder = [0u16; 300];
    let length = GetTempPathW(300, folder.as_mut_ptr()) as usize;
    folder[..length].iter().copied().chain(wide(name)).collect()
}

/// Hält eine Datei offen und zählt, bis ihn jemand beendet.
pub unsafe fn child() {
    let file = CreateFileW(temporary("nyu-blockiert.txt").as_ptr(), 0x8000_0000, 7, 0, 4, 0, 0);
    assert!(file != u64::MAX);
    let section = ok!(CreateFileMappingW(u64::MAX, 0, 4, 0, 4096, wide(SECTION).as_ptr()));
    let counter = ok!(MapViewOfFile(section, 2, 0, 0, 0)) as *mut u32;
    loop {
        counter.write_volatile(counter.read_volatile() + 1);
        Sleep(1);
    }
}

pub unsafe fn run() {
    let own = GetCurrentProcessId();
    let mut name = [0u8; 300];
    let length = GetModuleFileNameA(0, name.as_mut_ptr(), 300) as usize;
    let program = String::from_utf8_lossy(&name[..length]).into_owned();
    let file = program.rsplit('\\').next().unwrap();

    lists(own, file);
    let section = ok!(CreateFileMappingW(u64::MAX, 0, 4, 0, 4096, wide(SECTION).as_ptr()));
    let counter = ok!(MapViewOfFile(section, 2, 0, 0, 0)) as *const u32;
    // Wer sich zurücknimmt, startet auch nichts Wichtigeres.
    ok!(SetPriorityClass(GetCurrentProcess(), 0x4000));
    let (startup, mut child) = ([104, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], [0; 3]);
    ok!(CreateProcessW(wide(&program).as_ptr(), wide(&format!("\"{program}\" prozesse-kind")).as_mut_ptr(), 0, 0, 0, 0, 0, null(), &startup, &mut child));
    ok!(SetPriorityClass(GetCurrentProcess(), 0x20));
    let id = child[2] as u32;
    let limit = GetTickCount64() + 10_000;
    while counter.read_volatile() < 5 {
        assert!(GetTickCount64() < limit, "Das Kind zählt nicht");
        Sleep(5);
    }
    other(own, id, &program, counter);
    blocked(id);
    let process = ok!(OpenProcess(TERMINATE | 0x10_0000 | LIMITED, 0, id));
    ok!(TerminateProcess(process, 9));
    let mut code = 0;
    assert!(WaitForSingleObject(process, 10_000) == 0 && GetExitCodeProcess(process, &mut code) != 0 && code == 9);
    assert!(!processes().iter().any(|entry| number(entry, 8) == id));
    let mut times = [0u64; 4];
    let [start, end, kernel, user] = times.each_mut().map(|time| time as *mut u64);
    ok!(GetProcessTimes(process, start, end, kernel, user));
    assert!(times[1] > times[0], "{times:?}");
    CloseHandle(process);
    CloseHandle(child[0]);
    CloseHandle(child[1]);
    CloseHandle(section);
    ok!(DeleteFileW(temporary("nyu-blockiert.txt").as_ptr()));

    counters();
    priorities();
    connections(own);
}

unsafe fn lists(own: u32, file: &str) {
    let all = processes();
    assert!(number(&all[0], 8) == 0 && text(&all[0], PROCESS.1, 260) == "[System Process]");
    assert!(number(&all[1], 8) == 4 && text(&all[1], PROCESS.1, 260) == "System");
    let me = all.iter().find(|entry| number(entry, 8) == own).expect("fehle selbst");
    assert!(text(me, PROCESS.1, 260).eq_ignore_ascii_case(file) && number(me, PROCESS.1 - 16) >= 1 && number(me, PROCESS.1 - 8) == 8);
    let narrow = list(2, 0, NARROW_PROCESS, |all, entry| Process32First(all, entry), |all, entry| Process32Next(all, entry));
    let me = narrow.iter().find(|entry| number(entry, 8) == own).unwrap();
    assert!(String::from_utf8_lossy(&me[PROCESS.1..PROCESS.1 + file.len()]).eq_ignore_ascii_case(file) && me[PROCESS.1 + file.len()] == 0);

    let threads = list(4, 0, 28, |all, entry| Thread32First(all, entry), |all, entry| Thread32Next(all, entry));
    let me = threads.iter().find(|entry| number(entry, 8) == GetCurrentThreadId()).expect("Thread fehlt");
    assert!(number(me, 12) == own && number(me, 16) == 8);

    let modules = list(8, 0, MODULE.0, |all, entry| Module32FirstW(all, entry), |all, entry| Module32NextW(all, entry));
    let base = GetModuleHandleA(null());
    assert!(text(&modules[0], MODULE.1, 256).eq_ignore_ascii_case(file) && number(&modules[0], if IS_64 { 24 } else { 20 }) == base as u32);
    let size = number(&modules[0], if IS_64 { 32 } else { 24 });
    assert!(size >= 4096 && modules.iter().any(|entry| text(entry, MODULE.1, 256).eq_ignore_ascii_case("kernel32.dll")));
    let (mut found, mut needed, mut info, mut name) = ([0 as nt::Word; 128], 0, [0 as nt::Word; 3], [0u16; 100]);
    ok!(EnumProcessModules(GetCurrentProcess(), found.as_mut_ptr(), size_of_val(&found) as u32, &mut needed));
    assert!(needed as usize >= size_of::<nt::Word>() * modules.len() && client::sign(found[0]) == base);
    ok!(GetModuleInformation(GetCurrentProcess(), base, &mut info, size_of_val(&info) as u32));
    let info = info.map(client::sign);
    assert!(info[0] == base && info[1] as u32 == size && info[2] > base && info[2] < base + u64::from(size));
    let length = GetModuleBaseNameW(GetCurrentProcess(), 0, name.as_mut_ptr(), 100) as usize;
    assert!(String::from_utf16_lossy(&name[..length]).eq_ignore_ascii_case(file));

    let (mut ids, mut used) = ([0u32; 2048], 0);
    ok!(EnumProcesses(ids.as_mut_ptr(), 8192, &mut used));
    let ids = &ids[..used as usize / 4];
    assert!(ids[0] == 0 && ids.contains(&4) && ids.contains(&own));
    let mut info = [0u64; 13];
    ok!(performance(&mut info));
    let [memory, free, page] = [info[4], info[5], info[10]];
    assert!(free > 0 && free < memory && page == 4096 && info[12] as u32 >= 1 && info[11] >> 32 >= 3, "{info:?}");
    SetLastError(0);
    assert!(CreateToolhelp32Snapshot(0, 0) == u64::MAX || GetLastError() == 0);
    fails!(OpenProcess(LIMITED, 0, 0), 87);
    fails!(OpenProcess(LIMITED, 0, 0x7fff_fff0), 87);
    fails!(OpenProcess(0x1f_ffff, 0, 4), 5);
}

/// Ein anderes Programm desselben Benutzers
unsafe fn other(own: u32, id: u32, program: &str, counter: *const u32) {
    let all = processes();
    let entry = all.iter().find(|entry| number(entry, 8) == id).expect("Kind fehlt");
    assert!(number(entry, PROCESS.1 - 12) == own && number(entry, PROCESS.1 - 8) == 6, "{} {}", number(entry, PROCESS.1 - 12), number(entry, PROCESS.1 - 8));
    let process = ok!(OpenProcess(LIMITED, 0, id));
    assert!(path_of(process).eq_ignore_ascii_case(program) && GetPriorityClass(process) == 0x4000);
    let mut path = [0u16; 520];
    let length = GetProcessImageFileNameW(process, path.as_mut_ptr(), 520) as usize;
    let end = program.split_once('\\').unwrap().1.to_ascii_lowercase();
    assert!(String::from_utf16_lossy(&path[..length]).to_ascii_lowercase().ends_with(&end));
    fails!(QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut 5), 122);
    // Nur ansehen heißt nur ansehen.
    fails!(TerminateProcess(process, 1), 5);
    fails!(SetPriorityClass(process, 0x40), 5);
    assert!(NtSuspendProcess(process) == 0xc000_0022);
    let mut memory = [0u64; 10];
    ok!(memory_of(process, &mut memory, 80));
    assert!(memory[0] as u32 == 80 && memory[1] >= memory[2] && memory[2] > 0x1_0000 && memory[9] > 0, "{memory:?}");
    fails!(memory_of(process, &mut memory, 40), 122);
    let (mut handles, mut wow, mut session, mut mine) = (0, 5, 77, 78);
    ok!(GetProcessHandleCount(process, &mut handles));
    ok!(IsWow64Process(process, &mut wow));
    ok!(ProcessIdToSessionId(id, &mut session));
    ok!(ProcessIdToSessionId(own, &mut mine));
    assert!(handles >= 2 && wow == i32::from(!IS_64) && session == mine);
    CloseHandle(process);

    let process = ok!(OpenProcess(QUERY | SET | SUSPEND, 0, id));
    for class in [0x40, 0x8000, 0x20] {
        ok!(SetPriorityClass(process, class));
        assert!(GetPriorityClass(process) == class);
    }
    // Es zählen einzelne Bits, der Rest ist egal.
    ok!(SetPriorityClass(process, 0x33));
    assert!(GetPriorityClass(process) == 0x20);
    fails!(SetPriorityClass(process, 3), 87);
    // Zweimal angehalten, zweimal weiter
    assert!(NtSuspendProcess(process) == 0 && NtSuspendProcess(process) == 0);
    Sleep(50);
    let before = counter.read_volatile();
    Sleep(100);
    assert!(NtResumeProcess(process) == 0);
    Sleep(50);
    assert!(counter.read_volatile() == before, "läuft trotzdem weiter");
    assert!(NtResumeProcess(process) == 0);
    let limit = GetTickCount64() + 10_000;
    while counter.read_volatile() == before {
        assert!(GetTickCount64() < limit, "bleibt stehen");
        Sleep(5);
    }
    CloseHandle(process);
}

unsafe fn blocked(id: u32) {
    let (mut session, mut key) = (77, [0u16; 33]);
    assert!(RmStartSession(&mut session, 0, key.as_mut_ptr()) == 0 && key[0] != 0 && key[32] == 0);
    let name = temporary("nyu-blockiert.txt");
    let free = temporary("nyu-frei.txt");
    CloseHandle(CreateFileW(free.as_ptr(), 0x4000_0000, 0, 0, 2, 0, 0));
    let (mut needed, mut count, mut reasons, mut info) = (0, 0, 9, vec![0u8; 5 * 668]);
    assert!(RmRegisterResources(session, 1, &free.as_ptr(), 0, 0, 0, 0) == 0);
    assert!(RmGetList(session, &mut needed, &mut count, null_mut(), &mut reasons) == 0 && needed == 0 && count == 0 && reasons == 0);
    assert!(RmRegisterResources(session, 1, &name.as_ptr(), 0, 0, 0, 0) == 0);
    assert!(RmGetList(session, &mut needed, &mut count, null_mut(), &mut reasons) == 234 && needed == 1);
    count = 5;
    assert!(RmGetList(session, &mut needed, &mut count, info.as_mut_ptr(), &mut reasons) == 0 && count == 1 && number(&info, 0) == id);
    assert!(!text(&info, 12, 256).is_empty() && number(&info, 656) == 1);
    assert!(RmEndSession(session) == 0 && RmEndSession(session) != 0);
    ok!(DeleteFileW(free.as_ptr()));
}

unsafe fn counters() {
    let process = GetCurrentProcess();
    let (mut before, mut after) = ([0u64; 6], [0u64; 6]);
    let name = temporary("nyu-zaehler.txt");
    let file = CreateFileW(name.as_ptr(), 0xc000_0000, 0, 0, 2, 0, 0);
    assert!(file != u64::MAX);
    ok!(GetProcessIoCounters(process, &mut before));
    let (data, mut done) = ([7u8; 5000], 0);
    ok!(WriteFile(file, data.as_ptr(), 5000, &mut done, 0));
    ok!(GetProcessIoCounters(process, &mut after));
    assert!(after[1] == before[1] + 1 && after[4] == before[4] + 5000 && after[3] == before[3], "{before:?} {after:?}");
    CloseHandle(file);
    ok!(DeleteFileW(name.as_ptr()));

    let (mut first, mut second) = (0, 0);
    ok!(GetProcessHandleCount(process, &mut first));
    let events = [(); 7].map(|_| ok!(CreateEventW(0, 0, 0, null())));
    ok!(GetProcessHandleCount(process, &mut second));
    assert!(second == first + 7);
    events.iter().for_each(|&event| { CloseHandle(event); });

    let times = || {
        let (mut own, mut all) = ([0u64; 4], [0u64; 3]);
        let [start, end, kernel, user] = own.each_mut().map(|time| time as *mut u64);
        ok!(GetProcessTimes(process, start, end, kernel, user));
        let [idle, kernel, user] = all.each_mut().map(|time| time as *mut u64);
        ok!(GetSystemTimes(idle, kernel, user));
        (own[2] + own[3], all)
    };
    let (own, all) = times();
    let (end, mut random) = (GetTickCount64() + 200, Random(5));
    while GetTickCount64() < end {
        core::hint::black_box(random.below(9));
    }
    let (own_later, later) = times();
    // Windows zählt in Schritten von 15,6 ms.
    assert!(own_later >= own + 500_000, "{own} {own_later}");
    assert!((0..3).all(|i| later[i] >= all[i]) && later[1] >= later[0] && later[2] >= all[2] + 500_000, "{all:?} {later:?}");
    // Speicher, den niemand anfasst, kostet auch nichts. Angefasster zählt.
    let (mut empty, mut full) = ([0u64; 10], [0u64; 10]);
    resident();
    let block = ok!(VirtualAlloc(0, 8 << 20, 0x3000, 4));
    ok!(memory_of(process, &mut empty, 80));
    (0..8u64 << 20).step_by(4096).for_each(|at| ((block + at) as *mut u8).write_volatile(1));
    ok!(memory_of(process, &mut full, 80));
    assert!(full[9] >= empty[9] && full[2] >= 8 << 20 && full[1] >= full[2], "{empty:?} {full:?}");
    ok!(VirtualFree(block, 0, 0x8000));
    ok!(memory_of(process, &mut empty, 80));
    assert!(empty[9] + (7 << 20) < full[9] && empty[1] >= full[2], "{empty:?} {full:?}");
}

unsafe fn priorities() {
    let (process, thread) = (GetCurrentProcess(), GetCurrentThread());
    assert!(GetPriorityClass(process) == 0x20 && GetThreadPriority(thread) == 0);
    for class in [0x20, 0x8000, 0x4000, 0x20] {
        ok!(SetPriorityClass(process, class));
        for wanted in [-15, -2, -1, 1, 2, 15, 0] {
            ok!(SetThreadPriority(thread, wanted));
            assert!(GetThreadPriority(thread) == wanted, "{class:x} {wanted}: {}", GetThreadPriority(thread));
        }
    }
    ok!(SetThreadPriority(thread, 1));
    ok!(SetPriorityClass(process, 0x8000));
    assert!(GetThreadPriority(thread) == 1);
    let threads = list(4, 0, 28, |all, entry| Thread32First(all, entry), |all, entry| Thread32Next(all, entry));
    assert!(threads.iter().any(|entry| number(entry, 8) == GetCurrentThreadId() && number(entry, 16) == 11));
    ok!(SetPriorityClass(process, 0x20));
    ok!(SetThreadPriority(thread, 0));
    fails!(SetThreadPriority(thread, 3), 87);
    let (mut own, mut system) = (0, 0);
    ok!(GetProcessAffinityMask(process, &mut own, &mut system));
    assert!(own != 0 && own & !system == 0, "{own:x} {system:x}");
    cores(process, own);
    described(own.count_ones());
}
/// Welche Seiten liegen im Speicher? Alle Antworten so an Windows 11 gemessen, bis auf die Zahl der Mitbenutzer.
unsafe fn resident() {
    let (pages, empty) = (ok!(VirtualAlloc(0, 0x4000, 0x3000, 4)), ok!(VirtualAlloc(0, 0x4000, 0x2000, 4)));
    for page in 0..4 {
        ((pages + page * 4096) as *mut u8).write_volatile(1);
    }
    let section = ok!(CreateFileMappingW(u64::MAX, 0, 4, 0, 4096, null()));
    let view = ok!(MapViewOfFile(section, 2, 0, 0, 0));
    (view as *mut u8).write_volatile(1);
    const ENTRY: u32 = size_of::<[nt::Word; 2]>() as u32;
    let ask = |list: &mut [[nt::Word; 2]], size: u32| QueryWorkingSetEx(u64::MAX as nt::Word as u64, list.as_mut_ptr(), size);
    let mut list = [pages, pages + 4096 + 5, empty, 0, view, resident as *const () as u64].map(|at| [at as nt::Word, 0x1234]);
    assert!(ask(&mut list, 6 * ENTRY) == 1);
    let answers = list.map(|entry| entry[1] as u32 & 0xfff1);
    assert!(answers == [0x41, 0x41, 0, 0, 0x8041, 0x201], "{answers:x?}");
    let mut old = 0;
    for (rights, answer) in [(2, 0x21), (1, 0), (0x20, 0x201)] {
        ok!(VirtualProtect(pages, 4096, rights, &mut old));
        assert!(ask(&mut list, ENTRY) == 1 && list[0][1] as u32 & 0xfff1 == answer && list[1][1] as u32 & 0xfff1 == 0x41);
    }
    // Ein angefangener Eintrag zählt nicht, gar keiner ist ein Fehler.
    list[1][1] = 0x1234;
    assert!(ask(&mut list, 2 * ENTRY - 1) == 1 && list[1][1] == 0x1234);
    fails!(ask(&mut list, ENTRY - 1), 24);
    fails!(QueryWorkingSetEx(u64::MAX as nt::Word as u64, null_mut(), ENTRY), 998);
    fails!(QueryWorkingSetEx(0x9999, list.as_mut_ptr(), ENTRY), 6);
}

/// The registry says for every core which processor it is. Node.js counts them there.
unsafe fn described(count: u32) {
    const ENDS: [(&str, u32); 4] = [("Identifier", 1), ("ProcessorNameString", 1), ("VendorIdentifier", 1), ("~MHz", 4)];
    for core in 0..=count {
        let key = wide(&format!(r"HARDWARE\DESCRIPTION\System\CentralProcessor\{core}"));
        for (name, wanted) in ENDS {
            let (mut kind, mut data, mut size) = (0, [0u16; 128], 256);
            let error = RegGetValueW(0xffff_ffff_8000_0002, key.as_ptr(), wide(name).as_ptr(), 0xffff, &mut kind, data.as_mut_ptr().cast(), &mut size);
            if core == count {
                assert!(error == 2, "{core} {name}: {error}");
                continue;
            }
            assert!(error == 0 && kind == wanted, "{core} {name}: {error}, {kind}");
            let text = String::from_utf16_lossy(&data[..size as usize / 2]);
            assert!(match name {
                "~MHz" => size == 4 && data[0] > 100,
                "VendorIdentifier" => text.trim_end_matches('\0').len() == 12,
                "Identifier" => text.contains(" Family ") && text.contains(" Model ") && text.contains(" Stepping "),
                _ => text.len() > 2,
            }, "{core} {name}: {text}");
        }
    }
}
/// Auf welchen Kernen es läuft, bestimmt ein Programm selbst.
unsafe fn cores(process: u64, all: u64) {
    let (thread, count) = (GetCurrentThread(), all.count_ones());
    assert!(GetActiveProcessorCount(0) == count && GetCurrentProcessorNumber() < count);
    for core in 0..count {
        assert!(SetThreadAffinityMask(thread, 1 << core) == if core == 0 { all } else { 1 << (core - 1) });
        assert!(GetCurrentProcessorNumber() == core);
    }
    assert!(SetThreadAffinityMask(thread, all) == 1 << (count - 1));
    let (mut own, mut system) = (0, 0);
    ok!(SetProcessAffinityMask(process, 1));
    ok!(GetProcessAffinityMask(process, &mut own, &mut system));
    assert!(own == 1 && system == all && GetCurrentProcessorNumber() == 0);
    ok!(SetProcessAffinityMask(process, all));
    fails!(SetProcessAffinityMask(process, 0), 87);
    fails!(SetThreadAffinityMask(thread, 0), 87);
    if count < usize::BITS {
        fails!(SetProcessAffinityMask(process, all | 1 << count), 87);
    }
    FlushProcessWriteBuffers();
}

unsafe fn connections(own: u32) {
    let mut data = [0u64; 64];
    assert!(WSAStartup(0x202, data.as_mut_ptr().cast()) == 0);
    let mut address = [0u8; 16];
    address[0] = 2;
    address[4..8].copy_from_slice(&[127, 0, 0, 1]);
    let open = |kind| {
        let s = socket(2, kind, 0);
        let (mut name, mut length) = ([0u8; 16], 16);
        assert!(s != u64::MAX && bind(s, &address, 16) == 0 && getsockname(s, &mut name, &mut length) == 0);
        (s, u16::from_ne_bytes([name[2], name[3]]))
    };
    let ((server, port), (single, single_port)) = (open(1), open(2));
    assert!(listen(server, 5) == 0);
    let local = u32::from_ne_bytes([127, 0, 0, 1]);
    let table = |call: &dyn Fn(*mut u8, *mut u32) -> u32, row: usize| -> Vec<Vec<u32>> {
        let mut size = 0;
        assert!(call(null_mut(), &mut size) == 122 && size >= 4);
        let mut words = vec![0u32; size as usize / 4 + 1000];
        size = 4 * words.len() as u32;
        assert!(call(words.as_mut_ptr().cast(), &mut size) == 0);
        words[1..].chunks(row).take(words[0] as usize).map(<[u32]>::to_vec).collect()
    };
    let has = |rows: &[Vec<u32>], wanted: &dyn Fn(&[u32]) -> bool| rows.iter().any(|row| wanted(row));
    let own_row = |row: &[u32]| row[0] == 2 && row[1] == local && row[2] as u16 == port;
    for (class, there) in [(3, true), (4, false), (5, true)] {
        let rows = table(&|target, size| GetExtendedTcpTable(target, size, 1, 2, class, 0), 6);
        assert!(has(&rows, &|row| own_row(row) && row[5] == own) == there, "Klasse {class}");
    }
    assert!(has(&table(&|target, size| GetTcpTable(target, size, 1), 5), &own_row));
    let rows = table(&|target, size| GetExtendedUdpTable(target, size, 1, 2, 1, 0), 3);
    assert!(has(&rows, &|row| row[0] == local && row[1] as u16 == single_port && row[2] == own));
    assert!(GetExtendedTcpTable(null_mut(), &mut 0, 0, 5, 5, 0) == 87);
    closesocket(server);
    closesocket(single);
    let rows = table(&|target, size| GetExtendedTcpTable(target, size, 1, 2, 3, 0), 6);
    assert!(!has(&rows, &|row| own_row(row) && row[5] == own));
}

/// Als gewöhnlicher Benutzer neben einem Programm eines Administrators, das `name` heißt
pub unsafe fn foreign(id: &str) {
    let id: u32 = id.trim().parse().unwrap();
    let process = ok!(OpenProcess(LIMITED, 0, id));
    ok!(GetPriorityClass(process));
    CloseHandle(process);
    for access in [TERMINATE, 2, 8, 0x10, 0x20, 0x40, SET, QUERY, SUSPEND, 0x4_0000, 0x1f_ffff] {
        fails!(OpenProcess(access, 0, id), 5);
    }
    say!("Fremde Prozesse: OK");
}
