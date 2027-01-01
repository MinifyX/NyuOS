// SPDX-License-Identifier: GPL-2.0-or-later
//! Anfang und Ende von Threads und Prozessen.
use crate::*;
use core::{arch::global_asm, sync::atomic::{AtomicBool, AtomicU32, Ordering::*}};

#[cfg(target_arch = "x86_64")]
global_asm!(
    // Hier kommt der Kernel an, siehe `process::enter` und `process::report`.
    // r8 = 0: neuer Thread, rcx = Einsprung, rdx = Argument.
    // r8 = 1: Ausnahme, rcx = Beschreibung, rdx = Zustand, 0x40 über dem Stapelzeiger.
    ".globl library_entry, exception_return",
    "library_entry:",
    "test r8d, r8d",
    "jz {thread}",
    "sub rsp, 8",
    "call {dispatch}",
    "exception_return:",
    "ud2",
    thread = sym start_thread,
    dispatch = sym unwind::dispatch,
);
#[cfg(target_arch = "x86_64")]
extern "C" {
    pub fn exception_return();
}
#[cfg(target_arch = "x86")]
global_asm!(
    // Mit 32 Bit liegt dasselbe auf dem Stapel, über einem Rücksprung ins Nichts: Einsprung und Argument oder Beschreibung und
    // Zustand, danach 0 oder 1.
    ".globl _library_entry, _nyu_call",
    "_library_entry:",
    "cmp dword ptr [esp + 12], 0",
    "je {thread}",
    "jmp {dispatch}",
    // Ruft einen Einsprung mit einem Argument auf. Manche räumen es weg und manche nicht, der Stapel stimmt danach trotzdem.
    "_nyu_call:",
    "push ebp",
    "mov ebp, esp",
    "push dword ptr [ebp + 12]",
    "call dword ptr [ebp + 8]",
    "leave",
    "ret",
    thread = sym start_thread,
    dispatch = sym unwind::dispatch,
);
#[cfg(target_arch = "x86")]
extern "C" {
    fn nyu_call(entry: u32, argument: u32) -> u32;
}
#[cfg(target_arch = "x86_64")]
unsafe fn nyu_call(entry: u64, argument: u64) -> u32 {
    core::mem::transmute::<u64, extern "system" fn(u64) -> u32>(entry)(argument)
}

/// PEB-Felder, die nur `ntdll` füllt.
#[cfg(target_arch = "x86_64")]
const PEB_PROCESSORS: u64 = 0xb8;
#[cfg(target_arch = "x86_64")]
const PEB_LOCK_FREE: [(u64, u32); 4] = [
    (0x118, 10),      // Windows 10
    (0x11c, 0),
    (0x120, 19045 | 2 << 16 << 8), // Version 22H2
    (0x124, 2),       // NT
];
#[cfg(target_arch = "x86_64")]
const PEB_HEAP: u64 = 0x30;
#[cfg(target_arch = "x86")]
const PEB_PROCESSORS: u64 = 0x64;
#[cfg(target_arch = "x86")]
const PEB_LOCK_FREE: [(u64, u32); 4] = [(0xa4, 10), (0xa8, 0), (0xac, 19045 | 2 << 16 << 8), (0xb0, 2)];
#[cfg(target_arch = "x86")]
const PEB_HEAP: u64 = 0x18;

static STARTED: AtomicBool = AtomicBool::new(false);
/// 1, sobald alle Bibliotheken geladen sind
static READY: AtomicU32 = AtomicU32::new(0);
static NOT_YET: u32 = 0;
static ENDING: AtomicBool = AtomicBool::new(false);

unsafe extern "C" fn start_thread(entry: Word, argument: Word) -> ! {
    // On Windows the place where the thread begins waits on its stack while the libraries hear of it. The one of Git Bash looks for
    // it there and puts its own start in, so it is read again at the end.
    let mut begin = entry;
    let begin = core::hint::black_box(&raw mut begin);
    // Wer zuerst da ist, bereitet das Programm vor. Das ist meist, aber nicht immer der Hauptthread: Hat ein anderer Prozess
    // hier einen gestartet, bevor der Hauptthread lief, macht es der. Den Hauptthread erkennt man an der Adresse des PEB.
    let is_main = argument == base::process_field::<u8>(0) as Word;
    local::start_thread();
    if !STARTED.swap(true, AcqRel) {
        local::start_process();
        for (offset, value) in PEB_LOCK_FREE {
            base::process_field::<u32>(offset).write(value);
        }
        let mut basic = [0u64; 8];
        crate::NtQuerySystemInformation(nt::system::SYSTEM_BASIC, basic.as_mut_ptr().cast(), 64, core::ptr::null_mut());
        base::process_field::<u32>(PEB_PROCESSORS).write(basic[7] as u32 & 0xff);
        base::process_field::<*mut heap::Heap>(PEB_HEAP).write(&raw mut heap::MAIN);
        let start = loader::start_process();
        if let (true, Some(start)) = (is_main, start) {
            begin.write_volatile(start as Word);
        }
        READY.store(1, Release);
        sync::RtlWakeAddressAll(READY.as_ptr().cast());
    } else {
        while READY.load(Acquire) == 0 {
            sync::RtlWaitOnAddress(READY.as_ptr().cast(), (&raw const NOT_YET).cast(), 4, core::ptr::null());
        }
        loader::start_thread();
    }
    // As on Windows, calls queued so far come before the program itself. Git Bash starts its thread for signals that way.
    crate::alert::NtTestAlert();
    let result = Status(nyu_call(begin.read_volatile(), argument));
    // Kehrt der Hauptthread zurück, endet unter Windows das ganze Programm.
    if is_main { RtlExitUserProcess(result) } else { RtlExitUserThread(result) }
}

#[bridge::export]
pub unsafe extern "system" fn RtlExitUserThread(status: Status) -> ! {
    loader::end_thread();
    NtTerminateThread(nt::CURRENT_THREAD, status);
    loop {}
}

#[bridge::export]
pub unsafe extern "system" fn RtlExitUserProcess(status: Status) -> ! {
    if !ENDING.swap(true, AcqRel) {
        // Erst alle anderen anhalten, dann aufräumen, wie bei Windows.
        NtTerminateProcess(0, status);
        // Ein beendeter Thread könnte sie noch halten.
        heap::forget_owners();
        sync::forget_waiters();
        loader::end_process();
    }
    NtTerminateProcess(CURRENT_PROCESS, status);
    loop {}
}

#[bridge::export]
pub unsafe extern "system" fn RtlCreateUserThread(process: u64, _security: u64, suspended: u8,
    _zero_bits: u32, reserve: u64, commit: u64, entry: u64, argument: u64, handle: *mut u64,
    id: *mut [Word; 2]) -> Status {
    let mut new = 0;
    let status = NtCreateThreadEx(&mut new, nt::access::THREAD_ALL, 0, process,
        core::mem::transmute::<Word, nt::ThreadEntry>(entry as Word), argument, u32::from(suspended != 0), 0, commit, reserve, 0);
    if status != Status::SUCCESS {
        return status;
    }
    if !id.is_null() {
        let mut basic = [0; 6];
        NtQueryInformationThread(new, nt::THREAD_BASIC_INFORMATION, &mut basic, 48, core::ptr::null_mut());
        *id = [basic[2] as Word, basic[3] as Word];
    }
    if handle.is_null() {
        NtClose(new);
    } else {
        *handle = new;
    }
    Status::SUCCESS
}
