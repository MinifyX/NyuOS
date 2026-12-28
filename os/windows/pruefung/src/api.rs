// SPDX-License-Identifier: GPL-2.0-or-later
//! Die benutzten Funktionen, wie sie in der Doku von Microsoft stehen.
use alloc::vec::Vec;

pub type Entry = unsafe extern "system" fn(nt::Word) -> u32;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    pub fn GetLastError() -> u32;
    pub fn SetLastError(error: u32);
    pub fn GetCommandLineA() -> *const u8;
    pub fn GetStdHandle(which: u32) -> u64;
    pub fn WriteFile(file: u64, buffer: *const u8, length: u32, count: *mut u32, overlapped: u64) -> i32;
    pub fn ReadFile(file: u64, buffer: *mut u8, length: u32, count: *mut u32, overlapped: u64) -> i32;
    pub fn CloseHandle(handle: u64) -> i32;
    pub fn GetProcessHeap() -> u64;
    pub fn HeapCreate(flags: u32, start: usize, limit: usize) -> u64;
    pub fn HeapDestroy(heap: u64) -> i32;
    pub fn HeapAlloc(heap: u64, flags: u32, size: usize) -> *mut u8;
    pub fn HeapReAlloc(heap: u64, flags: u32, pointer: *mut u8, size: usize) -> *mut u8;
    pub fn HeapFree(heap: u64, flags: u32, pointer: *mut u8) -> i32;
    pub fn HeapSize(heap: u64, flags: u32, pointer: *mut u8) -> usize;
    pub fn LocalFree(memory: *mut u8) -> *mut u8;
    pub fn VirtualAlloc(address: u64, size: u64, kind: u32, protection: u32) -> u64;
    pub fn VirtualFree(address: u64, size: u64, kind: u32) -> i32;
    pub fn VirtualProtect(address: u64, size: u64, new: u32, old: *mut u32) -> i32;
    pub fn EncodePointer(pointer: u64) -> u64;
    pub fn DecodePointer(pointer: u64) -> u64;
    pub fn MultiByteToWideChar(code: u32, flags: u32, from: *const u8, length: i32, to: *mut u16, size: i32) -> i32;
    pub fn WideCharToMultiByte(code: u32, flags: u32, from: *const u16, length: i32, to: *mut u8, size: i32,
        default: *const u8, used: *mut i32) -> i32;
    pub fn LCMapStringW(locale: u32, flags: u32, from: *const u16, length: i32, to: *mut u16, size: i32) -> i32;
    pub fn CompareStringW(locale: u32, flags: u32, a: *const u16, a_length: i32, b: *const u16, b_length: i32) -> i32;
    pub fn GetStringTypeW(kind: u32, from: *const u16, length: i32, types: *mut u16) -> i32;
    pub fn GetEnvironmentVariableA(name: *const u8, buffer: *mut u8, size: u32) -> u32;
    pub fn SetEnvironmentVariableA(name: *const u8, value: *const u8) -> i32;
    pub fn FileTimeToSystemTime(time: *const nt::Full, parts: *mut [u16; 8]) -> i32;
    pub fn SystemTimeToFileTime(parts: *const [u16; 8], time: *mut nt::Full) -> i32;
    pub fn SetLocalTime(parts: *const [u16; 8]) -> i32;
    pub fn SetTimeZoneInformation(zone: *const [u8; 172]) -> i32;
    pub fn GetTimeZoneInformation(zone: *mut [u8; 172]) -> u32;
    pub fn SystemTimeToTzSpecificLocalTime(zone: *const [u8; 172], time: *const [u16; 8], local: *mut [u16; 8]) -> i32;
    pub fn TzSpecificLocalTimeToSystemTime(zone: *const [u8; 172], local: *const [u16; 8], time: *mut [u16; 8]) -> i32;
    pub fn GetModuleHandleA(name: *const u8) -> u64;
    pub fn LoadLibraryA(name: *const u8) -> u64;
    pub fn GetProcAddress(module: u64, name: *const u8) -> u64;
    pub fn GetModuleFileNameA(module: u64, buffer: *mut u8, size: u32) -> u32;
    pub fn RaiseException(code: u32, flags: u32, count: u32, values: *const nt::Word);
    pub fn SetUnhandledExceptionFilter(filter: usize) -> usize;
    pub fn AddVectoredExceptionHandler(first: u32, handler: usize) -> usize;
    pub fn RemoveVectoredExceptionHandler(handle: usize) -> u32;
    pub fn RtlLookupFunctionEntry(pc: u64, base: *mut nt::Full, history: u64) -> u64;
    pub fn RtlVirtualUnwind(kind: u32, base: u64, pc: u64, function: u64, context: *mut u8, data: *mut u64,
        frame: *mut nt::Full, pointers: u64) -> u64;

    pub fn CreateThread(security: u64, stack: u64, entry: Entry, argument: u64, flags: u32, id: *mut u32) -> u64;
    pub fn ExitThread(code: u32) -> !;
    pub fn GetExitCodeThread(thread: u64, code: *mut u32) -> i32;
    pub fn GetCurrentThreadId() -> u32;
    pub fn WaitForSingleObject(handle: u64, milliseconds: u32) -> u32;
    pub fn WaitForMultipleObjects(count: u32, handles: *const nt::Word, all: i32, milliseconds: u32) -> u32;
    pub fn Sleep(milliseconds: u32);
    pub fn WaitOnAddress(address: *const u32, compare: *const u32, size: usize, milliseconds: u32) -> i32;
    pub fn WakeByAddressAll(address: *const u32);
    pub fn GetTickCount64() -> nt::Full;
    pub fn CreateEventA(security: u64, manual: i32, set: i32, name: *const u8) -> u64;
    pub fn SetEvent(event: u64) -> i32;
    pub fn ResetEvent(event: u64) -> i32;
    pub fn CreateSemaphoreA(security: u64, count: i32, limit: i32, name: *const u8) -> u64;
    pub fn ReleaseSemaphore(handle: u64, count: i32, previous: *mut u32) -> i32;
    pub fn CreateIoCompletionPort(file: u64, port: u64, key: u64, threads: u32) -> u64;
    pub fn PostQueuedCompletionStatus(port: u64, bytes: u32, key: u64, overlapped: u64) -> i32;
    pub fn GetQueuedCompletionStatus(port: u64, bytes: *mut u32, key: *mut u64, overlapped: *mut u64,
        milliseconds: u32) -> i32;
    pub fn InitializeCriticalSection(section: *mut Section);
    pub fn EnterCriticalSection(section: *mut Section);
    pub fn TryEnterCriticalSection(section: *mut Section) -> i32;
    pub fn LeaveCriticalSection(section: *mut Section);
    pub fn AcquireSRWLockExclusive(lock: *mut nt::Word);
    pub fn ReleaseSRWLockExclusive(lock: *mut nt::Word);
    pub fn AcquireSRWLockShared(lock: *mut nt::Word);
    pub fn ReleaseSRWLockShared(lock: *mut nt::Word);
    pub fn SleepConditionVariableCS(condition: *mut nt::Word, section: *mut Section, milliseconds: u32) -> i32;
    pub fn SleepConditionVariableSRW(condition: *mut nt::Word, lock: *mut nt::Word, milliseconds: u32, flags: u32) -> i32;
    pub fn WakeConditionVariable(condition: *mut nt::Word);
    pub fn WakeAllConditionVariable(condition: *mut nt::Word);
    pub fn InitOnceExecuteOnce(once: *mut nt::Word, work: usize, parameter: u64, context: *mut u64) -> i32;
    pub fn TlsAlloc() -> u32;
    pub fn TlsFree(index: u32) -> i32;
    pub fn TlsSetValue(index: u32, value: u64) -> i32;
    pub fn TlsGetValue(index: u32) -> u64;
    pub fn FlsAlloc(callback: usize) -> u32;
    pub fn TerminateThread(thread: u64, code: u32) -> i32;
    pub fn FlsFree(index: u32) -> i32;
    pub fn FlsSetValue(index: u32, value: u64) -> i32;
    pub fn FlsGetValue(index: u32) -> u64;

    pub fn CreateFileA(name: *const u8, access: u32, share: u32, security: u64, disposition: u32, flags: u32,
        template: u64) -> u64;
    pub fn SetFilePointerEx(file: u64, distance: nt::FullSigned, new: *mut i64, from: u32) -> i32;
    pub fn GetFileSizeEx(file: u64, size: *mut nt::Full) -> i32;
    pub fn GetFileType(file: u64) -> u32;
    pub fn GetFileAttributesA(name: *const u8) -> u32;
    pub fn GetFullPathNameA(name: *const u8, size: u32, buffer: *mut u8, last: *mut *mut u8) -> u32;
    pub fn SetCurrentDirectoryA(name: *const u8) -> i32;
    pub fn GetCurrentDirectoryA(size: u32, buffer: *mut u8) -> u32;
    pub fn FindFirstFileA(name: *const u8, data: *mut u32) -> u64;
    pub fn FindNextFileA(search: u64, data: *mut u32) -> i32;
    pub fn FindClose(search: u64) -> i32;
    pub fn GetConsoleMode(handle: u64, mode: *mut u32) -> i32;
    pub fn SetConsoleMode(handle: u64, mode: u32) -> i32;
    pub fn ReadConsoleW(handle: u64, buffer: *mut u16, length: u32, count: *mut u32, control: u64) -> i32;
    pub fn WriteConsoleW(handle: u64, buffer: *const u16, length: u32, count: *mut u32, reserved: u64) -> i32;

    pub fn DeleteFileA(name: *const u8) -> i32;
    pub fn CreateDirectoryA(name: *const u8, security: u64) -> i32;
    pub fn RemoveDirectoryA(name: *const u8) -> i32;
    pub fn MoveFileExA(from: *const u8, to: *const u8, flags: u32) -> i32;
    pub fn MoveFileA(from: *const u8, to: *const u8) -> i32;
    pub fn CopyFileA(from: *const u8, to: *const u8, keep_existing: i32) -> i32;
    pub fn SetFileAttributesA(name: *const u8, attributes: u32) -> i32;
    pub fn SetFileTime(file: u64, created: *const nt::Full, read: *const nt::Full, written: *const nt::Full) -> i32;
    pub fn GetFileTime(file: u64, created: *mut nt::Full, read: *mut nt::Full, written: *mut nt::Full) -> i32;
    pub fn SetEndOfFile(file: u64) -> i32;
    pub fn FlushFileBuffers(file: u64) -> i32;
    pub fn GetTempPathA(size: u32, buffer: *mut u8) -> u32;
    pub fn GetTempFileNameA(folder: *const u8, prefix: *const u8, number: u32, buffer: *mut u8) -> u32;
    pub fn GetDiskFreeSpaceExA(folder: *const u8, usable: *mut nt::Full, all: *mut nt::Full, free: *mut nt::Full) -> i32;
}

/// So lang sind Zeiger und Handles.
pub const WORD: usize = size_of::<nt::Word>();
/// So lang ist NMHDR.
/// Länge von BITMAP
pub const PICTURE: i32 = 16 + 2 * WORD as i32;
pub const HEAD: usize = 3 * WORD;
/// Eine Zahl oder ein Zeiger mitten in einer Struktur
pub unsafe fn word_at(place: i64, at: usize) -> u64 {
    client::sign((place as *const u8).add(at).cast::<nt::Word>().read_unaligned())
}
/// NMHDR von WM_NOTIFY: das Fenster und was los ist
pub unsafe fn notice(place: i64) -> (u64, i32) {
    (word_at(place, 0), word_at(place, 2 * size_of::<nt::Word>()) as i32)
}
/// OVERLAPPED: Zustand, Bytes, Stelle (mit 32 Bit in zwei Feldern), Ereignis
pub type Overlapped = [nt::Word; EVENT + 1];
pub const EVENT: usize = if size_of::<nt::Word>() == 8 { 3 } else { 4 };
/// Ein frischer Auftrag
pub const ORDER: Overlapped = [0; EVENT + 1];
pub fn order_with(event: u64) -> Overlapped {
    let mut order = ORDER;
    order[EVENT] = event as nt::Word;
    order
}
pub fn order_at(place: u32) -> Overlapped {
    let mut order = ORDER;
    order[2] = place as nt::Word;
    order
}
/// CRITICAL_SECTION, mit 32 Bit bleibt Platz übrig
pub type Section = [u64; 5];

// Die Prüfungen schreiben manche Strukturen so, wie sie mit 64 Bit aussehen. Hier werden daraus die der eigenen Breite.
/// MSG: Fenster, Nachricht, zwei Werte, Zeit, Lage der Maus
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Message {
    window: nt::Word,
    kind: u32,
    first: nt::Word,
    second: nt::SignedWord,
    time: u32,
    place: [u32; 2],
}
impl Message {
    fn from(all: &[u64; 6]) -> Self {
        Message { window: all[0] as _, kind: all[1] as u32, first: all[2] as _, second: all[3] as _, time: all[4] as u32,
            place: [(all[4] >> 32) as u32, all[5] as u32] }
    }
    fn wide(&self) -> [u64; 6] {
        let [x, y] = self.place.map(u64::from);
        [client::sign(self.window), self.kind.into(), client::sign(self.first), self.second as i64 as u64, u64::from(self.time) | x << 32, y]
    }
}
mod narrow {
    use super::Message;
    #[bridge::import]
    #[link(name = "user32", kind = "raw-dylib")]
    extern "system" {
        pub fn GetMessageW(message: *mut Message, window: u64, from: u32, to: u32) -> i32;
        pub fn PeekMessageW(message: *mut Message, window: u64, from: u32, to: u32, how: u32) -> i32;
        pub fn DispatchMessageW(message: *const Message) -> i64;
        pub fn TranslateMessage(message: *const Message) -> i32;
    }
    #[bridge::import]
    #[link(name = "kernel32", kind = "raw-dylib")]
    extern "system" {
        pub fn VirtualQueryEx(process: u64, address: u64, buffer: *mut nt::Word, length: u64) -> u64;
        pub fn CreateProcessW(name: *const u16, line: *mut u16, process: u64, thread: u64, inherit: i32, flags: u32, environment: u64,
            folder: *const u16, startup: *const client::Startup, result: *mut client::Started) -> i32;
    }
}
pub unsafe fn GetMessageW(message: *mut [u64; 6], window: u64, from: u32, to: u32) -> i32 {
    let mut own = Message::default();
    let result = narrow::GetMessageW(&mut own, window, from, to);
    message.write(own.wide());
    result
}
pub unsafe fn PeekMessageW(message: *mut [u64; 6], window: u64, from: u32, to: u32, how: u32) -> i32 {
    let mut own = Message::default();
    let result = narrow::PeekMessageW(&mut own, window, from, to, how);
    if result != 0 {
        message.write(own.wide());
    }
    result
}
pub unsafe fn DispatchMessageW(message: *const [u64; 6]) -> i64 {
    narrow::DispatchMessageW(&Message::from(&*message))
}
pub unsafe fn TranslateMessage(message: *const [u64; 6]) -> i32 {
    narrow::TranslateMessage(&Message::from(&*message))
}
/// STARTUPINFOW mit 64 Bit. Steht vorn 112, folgt dahinter noch die Attributliste.
pub unsafe fn startup(all: *const [u64; 13]) -> client::StartupMore {
    let all = all.cast::<u64>();
    let at = |i: usize| unsafe { all.add(i).read() };
    let list = if at(0) as u32 == 112 { at(13) as nt::Word } else { 0 };
    let half = |i: usize| (at(4 + i / 2) >> (i % 2 * 32)) as u32;
    let mut own = client::Startup { desktop: at(2) as _, title: at(3) as _, window: core::array::from_fn(half), show: at(8) as u16,
        standard: [at(10) as _, at(11) as _, at(12) as _], ..client::Startup::EMPTY };
    if list != 0 {
        own.size = size_of::<client::StartupMore>() as u32;
    }
    client::StartupMore { base: own, list }
}
/// MEMORY_BASIC_INFORMATION wie mit 64 Bit: Anfang, Anfang des Ganzen, Schutz am Anfang, Größe, Zustand mit Schutz, Art. `process`: 0 = eigener
pub unsafe fn region(process: u64, address: u64) -> [u64; 6] {
    const LENGTH: usize = if size_of::<nt::Word>() == 8 { 6 } else { 7 };
    let (mut all, size) = ([0 as nt::Word; LENGTH], (LENGTH * size_of::<nt::Word>()) as u64);
    let process = if process == 0 { u64::MAX } else { process };
    let given = narrow::VirtualQueryEx(process, address, all.as_mut_ptr(), size);
    if given == 0 {
        return [0; 6];
    }
    assert!(given == size);
    let all = all.map(|word| word as u64);
    if LENGTH == 6 { core::array::from_fn(|i| all[i]) } else { [all[0], all[1], all[2], all[3], all[4] | all[5] << 32, all[6]] }
}
/// Attributlisten: Platz für ein paar Einträge, Handles und SIDs in eigener Breite
pub fn narrow_all(all: &[u64]) -> Vec<nt::Word> {
    all.iter().map(|&value| value as nt::Word).collect()
}
pub fn started(made: &client::Started) -> [u64; 3] {
    [client::sign(made.process), client::sign(made.thread), u64::from(made.process_id) | u64::from(made.thread_id) << 32]
}
pub unsafe fn CreateProcessW(name: *const u16, line: *mut u16, process: u64, thread: u64, inherit: i32, flags: u32, environment: u64,
    folder: *const u16, startup: *const [u64; 13], result: *mut [u64; 3]) -> i32 {
    let (own, mut made) = (self::startup(startup), client::Started::default());
    let done = narrow::CreateProcessW(name, line, process, thread, inherit, flags, environment, folder, (&raw const own).cast(), &mut made);
    let error = GetLastError();
    if done != 0 {
        result.write(started(&made));
    }
    SetLastError(error);
    done
}
/// Manche Schleife ersetzt der Übersetzer durch diesen Aufruf.
#[no_mangle]
unsafe extern "C" fn wcslen(text: *const u16) -> usize {
    base::text::length(text)
}
