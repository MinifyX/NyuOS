// SPDX-License-Identifier: GPL-2.0-or-later
//! Grundlage aller Bibliotheken, die auf der `ntdll` aufbauen.
#![no_std]
#![allow(non_snake_case, clippy::missing_safety_doc)]
use base::{process_field, thread_field};
use core::{alloc::{GlobalAlloc, Layout}, cell::UnsafeCell, fmt::{self, Write}, ops::{Deref, DerefMut}};
use nt::{offset::*, Status, Word, CURRENT_PROCESS};

extern crate alloc;
pub mod letters;
pub mod resource;
pub mod shortcuts;
pub mod ntdll {
    use nt::{NativeText, Status};
    nt::calls!(#[link(name = "ntdll", kind = "raw-dylib")]);
    #[bridge::import]
    #[link(name = "ntdll", kind = "raw-dylib")]
    extern "system" {
        pub fn RtlAllocateHeap(heap: u64, flags: u32, size: usize) -> *mut u8;
        pub fn RtlReAllocateHeap(heap: u64, flags: u32, pointer: *mut u8, size: usize) -> *mut u8;
        pub fn RtlFreeHeap(heap: u64, flags: u32, pointer: *mut u8) -> u32;
        pub fn RtlSizeHeap(heap: u64, flags: u32, pointer: *mut u8) -> usize;
        pub fn RtlCreateHeap(flags: u32, base: u64, reserve: usize, commit: usize, lock: u64,
            parameters: u64) -> u64;
        pub fn RtlDestroyHeap(heap: u64) -> u64;
        pub fn RtlGetProcessHeaps(room: u32, list: *mut nt::Word) -> u32;
        pub fn RtlLockHeap(heap: u64) -> u8;
        pub fn RtlUnlockHeap(heap: u64) -> u8;
        pub fn RtlValidateHeap(heap: u64, flags: u32, pointer: u64) -> u8;
        pub fn RtlWalkHeap(heap: u64, entry: *mut u8) -> Status;
        pub fn RtlSetHeapInformation(heap: u64, class: u32, value: u64, length: usize) -> Status;
        pub fn RtlQueryHeapInformation(heap: u64, class: u32, value: u64, length: usize, needed: *mut nt::Word) -> Status;
        pub fn NtPulseEvent(event: u64, previous: *mut u32) -> Status;
        pub fn RtlNtStatusToDosError(status: Status) -> u32;
        pub fn NtUnmapViewOfSectionEx(process: u64, address: u64, flags: u32) -> Status;
        pub fn RtlAcquireSRWLockExclusive(lock: *mut usize);
        pub fn RtlReleaseSRWLockExclusive(lock: *mut usize);
        pub fn RtlInitializeCriticalSectionEx(section: *mut u8, spin: u32, flags: u32) -> Status;
        pub fn RtlDeleteCriticalSection(section: *mut u8) -> Status;
        pub fn RtlEnterCriticalSection(section: *mut u8) -> Status;
        pub fn RtlSetCurrentDirectory_U(name: *const nt::NativeText) -> Status;
        pub fn RtlLeaveCriticalSection(section: *mut u8) -> Status;
        pub fn RtlSleepConditionVariableCS(condition: *mut u32, section: *mut u8, timeout: *const i64) -> Status;
        pub fn RtlSleepConditionVariableSRW(condition: *mut u32, lock: *mut usize, timeout: *const i64,
            flags: u32) -> Status;
        pub fn RtlWaitOnAddress(address: *const u8, compare: *const u8, size: usize, timeout: *const i64)
            -> Status;
        pub fn RtlWakeAddressAll(address: *const u8);
        pub fn RtlWakeAddressSingle(address: *const u8);
        pub fn RtlRunOnceExecuteOnce(once: *mut usize, work: usize, parameter: *mut u8, context: *mut *mut u8)
            -> Status;
        pub fn NtGetContextThread(thread: u64, context: *mut u8) -> Status;
        pub fn NtSetContextThread(thread: u64, context: *const u8) -> Status;
        pub fn RtlRaiseException(record: *mut nt::Word);
        pub fn RtlExitUserProcess(status: Status) -> !;
        pub fn RtlExitUserThread(status: Status) -> !;
        pub fn RtlCreateUserThread(process: u64, security: u64, suspended: u8, zero_bits: u32, reserve: u64,
            commit: u64, entry: u64, argument: u64, handle: *mut u64, id: *mut [nt::Word; 2]) -> Status;
        /// Aufrufe für wartende Threads, siehe `alert.rs`
        pub fn NyuAlertEvent() -> u64;
        pub fn NyuRunAlerts() -> u32;
        pub fn NyuQueueAlert(thread: u32, routine: u64, first: u64, second: u64, third: u64) -> Status;
        pub fn NtQueueApcThread(thread: u64, routine: u64, first: u64, second: u64, third: u64) -> Status;
        pub fn NyuForgetThread(thread: u64);
        pub fn RtlTlsAlloc(index: *mut u32) -> Status;
        pub fn RtlTlsFree(index: u32) -> Status;
        pub fn RtlTlsSetValue(index: u32, value: u64) -> Status;
        pub fn RtlTlsGetValue(index: u32, value: *mut u64) -> Status;
        pub fn RtlFlsAlloc(callback: usize, index: *mut u32) -> Status;
        pub fn RtlFlsFree(index: u32) -> Status;
        pub fn RtlFlsSetValue(index: u32, value: u64) -> Status;
        pub fn RtlFlsGetValue(index: u32, value: *mut u64) -> Status;
        pub fn RtlDeriveCapabilitySidsFromName(name: *const NativeText, group: *mut u8, sid: *mut u8) -> Status;
        pub fn RtlGetVersion(info: *mut u32) -> Status;
        pub fn RtlVerifyVersionInfo(wanted: *const u32, parts: u32, mask: nt::Full) -> Status;
        pub fn RtlIsNameInExpression(pattern: *const NativeText, name: *const NativeText, any_case: u8, table: u64) -> u8;
        pub fn LdrLoadDll(path: *const u16, flags: *const u32, name: *const NativeText, base: *mut u64) -> Status;
        pub fn LdrGetDllHandle(path: *const u16, flags: *const u32, name: *const NativeText, base: *mut u64) -> Status;
        pub fn LdrUnloadDll(base: u64) -> Status;
        pub fn LdrSetDllDirectory(folder: *const NativeText) -> Status;
        pub fn LdrGetDllDirectory(folder: *mut NativeText) -> Status;
        pub fn LdrSetDefaultDllDirectories(places: u32) -> Status;
        pub fn LdrAddDllDirectory(folder: *const NativeText, cookie: *mut u64) -> Status;
        pub fn LdrRemoveDllDirectory(cookie: u64) -> Status;
        pub fn LdrAddRefDll(flags: u32, base: u64) -> Status;
        pub fn LdrGetProcedureAddress(base: u64, name: *const NativeText, number: u32, address: *mut u64) -> Status;
        pub fn LdrGetDllFullName(base: u64, name: *mut NativeText) -> Status;
        /// Anfang und Größe aller geladenen Module, zuerst das Programm
        pub fn NyuGetModules(target: *mut [nt::Full; 2], room: usize) -> usize;
        pub fn RtlPcToFileHeader(address: u64, base: *mut u64) -> u64;
    }
}

/// Für Bibliotheken, die auf `kernel32` aufbauen
pub mod kernel32 {
    #[bridge::import]
    #[link(name = "kernel32", kind = "raw-dylib")]
    extern "system" {
        pub fn CreateDirectoryW(name: *const u16, security: u64) -> i32;
        pub fn RemoveDirectoryW(name: *const u16) -> i32;
        pub fn DeleteFileW(name: *const u16) -> i32;
        pub fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
        pub fn CompareStringW(locale: u32, flags: u32, one: *const u16, length: i32, other: *const u16, other_length: i32) -> i32;
        pub fn CopyFileW(from: *const u16, to: *const u16, keep_existing: i32) -> i32;
        pub fn GetFileAttributesW(name: *const u16) -> u32;
        pub fn LoadLibraryW(name: *const u16) -> u64;
        pub fn GetProcAddress(module: u64, name: *const u8) -> u64;
        pub fn GetFullPathNameW(name: *const u16, size: u32, buffer: *mut u16, last: *mut *mut u16) -> u32;
        pub fn NyuOpenRights(name: *const u16, access: u32) -> u64;
        pub fn CreateFileW(name: *const u16, access: u32, share: u32, security: u64, disposition: u32, flags: u32,
            template: u64) -> u64;
        pub fn ReadFile(file: u64, buffer: *mut u8, length: u32, count: *mut u32, overlapped: u64) -> i32;
        pub fn WriteFile(file: u64, buffer: *const u8, length: u32, count: *mut u32, overlapped: u64) -> i32;
        pub fn GetFileSizeEx(file: u64, size: *mut nt::Full) -> i32;
        pub fn GetFileTime(file: u64, created: *mut nt::Full, read: *mut nt::Full, written: *mut nt::Full) -> i32;
        pub fn FindFirstFileW(name: *const u16, data: *mut super::Found) -> u64;
        pub fn FindNextFileW(search: u64, data: *mut super::Found) -> i32;
        pub fn FindClose(search: u64) -> i32;
        pub fn CloseHandle(handle: u64) -> i32;
        pub fn OpenProcess(access: u32, inherit: i32, id: u32) -> u64;
        pub fn VirtualAlloc(address: u64, size: u64, kind: u32, protect: u32) -> u64;
        pub fn VirtualFree(address: u64, size: u64, kind: u32) -> i32;
        pub fn MapViewOfFile(mapping: u64, access: u32, high: u32, low: u32, size: u64) -> u64;
        pub fn UnmapViewOfFile(address: u64) -> i32;
        pub fn CreateProcessW(name: *const u16, line: *mut u16, process: u64, thread: u64, inherit: i32, flags: u32,
            environment: u64, directory: *const u16, startup: *const super::Startup, result: *mut super::Started) -> i32;
        pub fn SearchPathW(folders: *const u16, name: *const u16, ending: *const u16, size: u32, buffer: *mut u16,
            last: *mut *mut u16) -> u32;
        pub fn GetTickCount64() -> nt::Full;
        pub fn Sleep(milliseconds: u32);
        pub fn GetCurrentThreadId() -> u32;
        pub fn GetCurrentProcessId() -> u32;
        pub fn ExpandEnvironmentStringsW(text: *const u16, buffer: *mut u16, size: u32) -> u32;
        pub fn GetEnvironmentVariableW(name: *const u16, buffer: *mut u16, size: u32) -> u32;
        pub fn GetModuleFileNameW(module: u64, buffer: *mut u16, size: u32) -> u32;
        pub fn GetModuleHandleW(name: *const u16) -> u64;
    }
}
/// STARTUPINFOW
#[repr(C)]
pub struct Startup {
    pub size: u32,
    pub reserved: Word,
    pub desktop: Word,
    pub title: Word,
    /// Lage, Größe, Zeichen, Farbe, Merkmale
    pub window: [u32; 8],
    pub show: u16,
    pub more: u16,
    pub more_data: Word,
    pub standard: [Word; 3],
}
impl Startup {
    pub const EMPTY: Self = Startup { size: size_of::<Self>() as u32, reserved: 0, desktop: 0, title: 0, window: [0; 8], show: 0, more: 0,
        more_data: 0, standard: [0; 3] };
}
/// STARTUPINFOEXW: dahinter die Attributliste
#[repr(C)]
pub struct StartupMore {
    pub base: Startup,
    pub list: Word,
}
/// PROCESS_INFORMATION
#[repr(C)]
#[derive(Default)]
pub struct Started {
    pub process: Word,
    pub thread: Word,
    pub process_id: u32,
    pub thread_id: u32,
}
/// OVERLAPPED
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Overlapped {
    pub status: Word,
    pub count: Word,
    pub offset: [u32; 2],
    pub event: Word,
}
/// Der SECURITY_DESCRIPTOR aus SECURITY_ATTRIBUTES: Größe, Rechte, vererbbar
///
/// # Safety
/// `security` muss auf eine solche Struktur zeigen.
pub unsafe fn descriptor(security: u64) -> u64 {
    (security as *const Word).add(1).read().into()
}
/// Ein SECURITY_DESCRIPTOR so, wie ihn der Kernel liest. Hat er Zeiger, sind die in einem Programm mit 32 Bit kürzer, dann entsteht er in `place` neu.
///
/// # Safety
/// `descriptor` muss 0 sein oder auf einen solchen zeigen. Das Ergebnis gilt so lange wie `place`.
pub unsafe fn for_kernel(descriptor: u64, place: &mut [u64; 5]) -> u64 {
    const SELF_RELATIVE: u32 = 0x8000 << 16;
    let from = descriptor as *const u32;
    if size_of::<Word>() == 8 || descriptor == 0 || from.read_unaligned() & SELF_RELATIVE != 0 {
        return descriptor;
    }
    *place = core::array::from_fn(|at| from.add(at).read_unaligned().into());
    place.as_ptr() as u64
}
/// Vererbt sich das neue Handle? Ohne Angabe nicht.
///
/// # Safety
/// `security` muss 0 sein oder auf SECURITY_ATTRIBUTES zeigen.
pub unsafe fn inherits(security: u64) -> bool {
    security != 0 && (security as *const Word).add(2).cast::<i32>().read() != 0
}
/// Ein Handle oder eine Zahl des Programms mit 64 Bit. Das Vorzeichen bleibt: Aus -1 wird auch hier -1.
pub fn sign(value: Word) -> u64 {
    if size_of::<Word>() == 8 { u64::from(value) } else { value as i32 as i64 as u64 }
}
/// WIN32_FIND_DATAW
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Found {
    pub attributes: u32,
    pub times: [u32; 6],
    pub size_high: u32,
    pub size_low: u32,
    reserved: [u32; 2],
    name: [u16; 260],
    short: [u16; 14],
}
impl Found {
    pub const EMPTY: Self = Found { attributes: 0, times: [0; 6], size_high: 0, size_low: 0, reserved: [0; 2],
        name: [0; 260], short: [0; 14] };
    pub fn name(&self) -> &[u16] {
        self.name.split(|&c| c == 0).next().unwrap_or(&[])
    }
    /// Zuletzt geändert, als FILETIME
    pub fn written(&self) -> u64 {
        u64::from(self.times[5]) << 32 | u64::from(self.times[4])
    }
    pub fn is_folder(&self) -> bool {
        self.attributes & 0x10 != 0
    }
}
pub const NO_HANDLE: u64 = u64::MAX;

const TEB_LAST_ERROR: u64 = if size_of::<Word>() == 8 { 0x68 } else { 0x34 };
const PEB_HEAP: u64 = if size_of::<Word>() == 8 { 0x30 } else { 0x18 };

pub fn last_error() -> u32 {
    unsafe { thread_field::<u32>(TEB_LAST_ERROR).read() }
}
pub fn set_last_error(error: u32) {
    unsafe { thread_field::<u32>(TEB_LAST_ERROR).write(error) }
}
/// Der Heap, den alle Bibliotheken des Programms gemeinsam benutzen.
pub fn heap() -> u64 {
    unsafe { process_field::<Word>(PEB_HEAP).read().into() }
}

/// Die eingestellte Zeitzone. Der Benutzer kann sie jederzeit ändern.
pub fn place() -> &'static nt::zone::Place {
    use nt::zone::{DEFAULT, PLACES};
    let mut info = nt::clock::ClockInfo::default();
    let known = unsafe { ntdll::NyuQueryClock(&mut info) } == Status::SUCCESS;
    PLACES.get(info.zone as usize).filter(|_| known).unwrap_or(&PLACES[DEFAULT])
}

struct Heap;
unsafe impl GlobalAlloc for Heap {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // Mehr garantiert der Heap nicht. Größeres braucht hier niemand.
        assert!(layout.align() <= 16);
        ntdll::RtlAllocateHeap(heap(), 0, layout.size())
    }
    unsafe fn dealloc(&self, pointer: *mut u8, _layout: Layout) {
        ntdll::RtlFreeHeap(heap(), 0, pointer);
    }
}
#[global_allocator]
static HEAP: Heap = Heap;

struct Errors;
impl Write for Errors {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        unsafe {
            let handle = base::parameters::<Word>(PARAMETERS_STDERR).read().into();
            ntdll::NtWriteFile(handle, 0, 0, 0, &mut [0; 2], text.as_ptr(), text.len() as u32, 0, 0);
        }
        Ok(())
    }
}
/// Platz im TEB für den letzten Status
#[cfg(target_pointer_width = "64")]
const LAST_STATUS: u64 = 0x1250;
#[cfg(target_pointer_width = "32")]
const LAST_STATUS: u64 = 0xbf4;
struct Words([u8; 300], usize);
impl Write for Words {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        for (to, &byte) in self.0[self.1..].iter_mut().zip(text.as_bytes()) {
            *to = byte;
            self.1 += 1;
        }
        Ok(())
    }
}
#[cfg(not(feature = "auch-windows"))]
use ntdll::NyuLastWords as last_words;
/// Unter Windows gibt es das nicht, und mit einer festen Bindung startete das Programm dort gar nicht erst.
#[cfg(feature = "auch-windows")]
unsafe fn last_words(text: *const u8, length: u64, place: u64) {
    let module: [u16; 10] = core::array::from_fn(|at| b"ntdll.dll\0"[at].into());
    let found = kernel32::GetProcAddress(kernel32::GetModuleHandleW(module.as_ptr()), c"NyuLastWords".as_ptr().cast()) as usize;
    if found != 0 {
        core::mem::transmute::<usize, unsafe extern "system" fn(*const u8, u64, u64)>(found)(text, length, place);
    }
}
#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    let _ = writeln!(Errors, "Fehler in einer Systembibliothek: {info}");
    // Ohne Heap, der kann gerade gesperrt sein. Was nicht passt, fehlt.
    let mut words = Words([0; 300], 0);
    // Fehlt Speicher, steht hier der Grund.
    let status = unsafe { base::thread_field::<Status>(LAST_STATUS).read() };
    let _ = write!(words, "0x{:08x}, {info}", status.0);
    unsafe { last_words(words.0.as_ptr(), words.1 as u64, panic as *const () as u64) };
    unsafe { ntdll::NtTerminateProcess(CURRENT_PROCESS, Status(0xe000_0001)) };
    loop {}
}

/// Gemeinsam benutzte Daten, die nur ein Thread gleichzeitig anfasst.
pub struct Mutex<T> {
    lock: UnsafeCell<usize>,
    value: UnsafeCell<T>,
}
unsafe impl<T> Sync for Mutex<T> {}
impl<T> Mutex<T> {
    pub const fn new(value: T) -> Self {
        Mutex { lock: UnsafeCell::new(0), value: UnsafeCell::new(value) }
    }
    pub fn lock(&self) -> Guard<'_, T> {
        unsafe { ntdll::RtlAcquireSRWLockExclusive(self.lock.get()) };
        Guard(self)
    }
}
pub struct Guard<'a, T>(&'a Mutex<T>);
impl<T> Deref for Guard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        unsafe { &*self.0.value.get() }
    }
}
impl<T> DerefMut for Guard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        unsafe { &mut *self.0.value.get() }
    }
}
impl<T> Drop for Guard<'_, T> {
    fn drop(&mut self) {
        unsafe { ntdll::RtlReleaseSRWLockExclusive(self.0.lock.get()) };
    }
}
