// SPDX-License-Identifier: GPL-2.0-or-later
//! Warten, Ereignisse, Semaphore, Warteschlangen.
use crate::*;
use core::ptr::null;
use nt::{access::*, Attributes, Text, OBJ_INHERIT, OBJ_OPENIF, SHARED_NAMES};

#[bridge::import]
#[link(name = "ntdll", kind = "raw-dylib")]
extern "system" {
    fn NtSignalAndWaitForSingleObject(signal: u64, wait: u64, alertable: u8, timeout: *const i64) -> Status;
}
const WAIT_FAILED: u32 = u32::MAX;

/// Millisekunden in die Zeitangabe von NT: negativ = ab jetzt, in 100 ns.
pub fn timeout(milliseconds: u32, place: &mut i64) -> *const i64 {
    if milliseconds == u32::MAX {
        return null();
    }
    *place = i64::from(milliseconds) * -10_000;
    place
}
fn waited(status: Status) -> u32 {
    if failed(status) { WAIT_FAILED } else { status.0 }
}
/// Für Warten auf Sperren: abgelaufene Zeit ist hier ein Fehler.
fn waited_bool(status: Status) -> i32 {
    if status == Status::TIMEOUT { fail(1460) } else { done(status) }
}

#[bridge::export]
pub unsafe extern "system" fn CloseHandle(handle: u64) -> i32 {
    watch::forget(handle);
    done(NtClose(handle))
}
#[bridge::export]
pub unsafe extern "system" fn DuplicateHandle(from: u64, handle: u64, to: u64, target: *mut u64,
    access: u32, inherit: i32, options: u32) -> i32 {
    done(NtDuplicateObject(from, handle, to, target, access, inherit_flag(inherit), options))
}
/// Statt eines Handles darf hier auch die Nummer der Eingabe, Ausgabe oder Fehlerausgabe stehen, mit 32 oder 64 Bit.
unsafe fn standard(handle: u64) -> u64 {
    let fits = matches!(handle as i32, -12..=-10) && matches!((handle >> 32) as i32, -1 | 0);
    if fits { console::GetStdHandle(handle as u32) } else { handle }
}
#[bridge::export]
pub unsafe extern "system" fn CompareObjectHandles(first: u64, second: u64) -> i32 {
    done(NtCompareObjects(first, second))
}
#[bridge::export]
pub unsafe extern "system" fn WaitForSingleObject(handle: u64, milliseconds: u32) -> u32 {
    waited(NtWaitForSingleObject(standard(handle), 0, timeout(milliseconds, &mut 0)))
}
#[bridge::export]
pub unsafe extern "system" fn WaitForSingleObjectEx(handle: u64, milliseconds: u32, alertable: i32) -> u32 {
    if alertable != 0 {
        // Das eigene Programm und der eigene Thread enden nicht, solange hier jemand wartet.
        let own = [nt::CURRENT_PROCESS, nt::CURRENT_THREAD].contains(&handle);
        return alert::wait_any(if own { &[] } else { core::slice::from_ref(&handle) }, milliseconds);
    }
    WaitForSingleObject(handle, milliseconds)
}
/// Meldet das eine Objekt und wartet auf das andere, siehe `NtSignalAndWaitForSingleObject`.
#[bridge::export]
pub unsafe extern "system" fn SignalObjectAndWait(signal: u64, wait: u64, milliseconds: u32, alertable: i32) -> u32 {
    if alertable == 0 {
        return waited(NtSignalAndWaitForSingleObject(signal, wait, 0, timeout(milliseconds, &mut 0)));
    }
    // Aufrufe an diesen Thread stellt `alert` zu. Deshalb hier nur melden und nachsehen, gewartet wird dort.
    match NtSignalAndWaitForSingleObject(signal, wait, 0, &0) {
        Status::TIMEOUT => WaitForSingleObjectEx(wait, milliseconds, alertable),
        status => waited(status),
    }
}
/// Wartet auf eines der Objekte oder auf alle.
pub unsafe fn wait_for(handles: &[u64], all: bool, milliseconds: u32) -> u32 {
    waited(NtWaitForMultipleObjects(handles.len() as u32, handles.as_ptr(), u32::from(!all), 0, timeout(milliseconds, &mut 0)))
}
/// Handles des Programms mit 64 Bit. Mehr als 64 nimmt auch der Kernel nicht.
unsafe fn read_handles(count: u32, handles: *const Word) -> Option<[u64; 64]> {
    let mut own = [0; 64];
    let places = own.get_mut(..count as usize)?;
    places.iter_mut().enumerate().for_each(|(i, place)| *place = standard(client::sign(handles.add(i).read())));
    Some(own)
}
#[bridge::export]
pub unsafe extern "system" fn WaitForMultipleObjects(count: u32, handles: *const nt::Word, all: i32,
    milliseconds: u32) -> u32 {
    match read_handles(count, handles) {
        Some(own) => wait_for(&own[..count as usize], all != 0, milliseconds),
        None => fail(ERROR_INVALID_PARAMETER) as u32 | u32::MAX,
    }
}
#[bridge::export]
pub unsafe extern "system" fn WaitForMultipleObjectsEx(count: u32, handles: *const nt::Word, all: i32,
    milliseconds: u32, alertable: i32) -> u32 {
    if alertable != 0 && (1..=64).contains(&count) {
        let Some(own) = read_handles(count, handles) else { return u32::MAX };
        let handles = &own[..count as usize];
        return if all != 0 && count > 1 { alert::wait_all(handles, milliseconds) } else { alert::wait_any(handles, milliseconds) };
    }
    WaitForMultipleObjects(count, handles, all, milliseconds)
}

/// Voller Name eines geteilten Objekts. `Local\\` und `Global\\` meinen dasselbe, solange es nur
/// eine Sitzung gibt.
fn shared_name(name: &[u16]) -> Vec<u16> {
    if let Some(inside) = private::inside(name) {
        return SHARED_NAMES.encode_utf16().chain(inside).collect();
    }
    let folder = ["Local\\", "Global\\"].into_iter().find(|folder| name.len() > folder.len()
        && name.iter().zip(folder.bytes()).all(|(&c, wanted)| c == wanted.into()));
    SHARED_NAMES.encode_utf16().chain(name[folder.map_or(0, str::len)..].iter().copied()).collect()
}
/// Merkmal für ein neues Handle aus SECURITY_ATTRIBUTES: Größe, Rechte, vererbbar
pub unsafe fn inherit(security: u64) -> u32 {
    if client::inherits(security) { OBJ_INHERIT } else { 0 }
}
pub fn inherit_flag(inherit: i32) -> u32 {
    if inherit != 0 { OBJ_INHERIT } else { 0 }
}
/// Ruft `work` mit den Angaben für ein Objekt auf, das einen Namen haben darf.
pub unsafe fn named(name: Option<Vec<u16>>, flags: u32, work: impl FnOnce(*const Attributes, *mut u64) -> Status) -> u64 {
    let mut handle = 0;
    let full = name.map(|name| shared_name(&name));
    let text = full.as_deref().map(Text::new);
    let mut attributes = Attributes::new(text.as_ref().map_or(null(), |text| text));
    attributes.flags = flags;
    match work(&attributes, &mut handle) {
        Status::OBJECT_NAME_EXISTS => {
            set_last_error(183); // ERROR_ALREADY_EXISTS, das Handle gilt trotzdem
            handle
        }
        status => created(status, handle),
    }
}
/// Öffnet, was es unter dem Namen schon gibt. Ohne Namen gibt es nichts zu öffnen, und ohne ein einziges Recht kein Handle.
pub unsafe fn opened(name: Option<Vec<u16>>, inherit: i32, access: u32, work: impl FnOnce(*mut u64, u32, *const Attributes) -> Status) -> u64 {
    if name.is_none() {
        fail(ERROR_INVALID_PARAMETER);
        return 0;
    }
    named(name, inherit_flag(inherit), |attributes, handle| match work(handle, access, attributes) {
        Status::SUCCESS if access == 0 => {
            NtClose(handle.replace(0));
            Status::ACCESS_DENIED
        }
        status => status,
    })
}
fn created(status: Status, handle: u64) -> u64 {
    if failed(status) {
        return 0;
    }
    set_last_error(0);
    handle
}
pub unsafe fn text_w(name: *const u16) -> Option<Vec<u16>> {
    (!name.is_null()).then(|| text::slice(name).into())
}
pub unsafe fn text_a(name: *const u8) -> Option<Vec<u16>> {
    (!name.is_null()).then(|| wide(name))
}

unsafe fn create_event(security: u64, manual: bool, set: bool, access: u32, name: Option<Vec<u16>>) -> u64 {
    // 0 = bleibt gesetzt, 1 = weckt einen und setzt sich zurück
    named(name, OBJ_OPENIF | inherit(security), |attributes, handle| {
        NtCreateEvent(handle, access, attributes as u64, u32::from(!manual), set.into())
    })
}
unsafe fn create_semaphore(security: u64, count: i32, limit: i32, access: u32, name: Option<Vec<u16>>) -> u64 {
    named(name, OBJ_OPENIF | inherit(security), |attributes, handle| NtCreateSemaphore(handle, access, attributes as u64, count, limit))
}
unsafe fn create_mutex(security: u64, owned: bool, access: u32, name: Option<Vec<u16>>) -> u64 {
    named(name, OBJ_OPENIF | inherit(security), |attributes, handle| NtCreateMutant(handle, access, attributes, owned.into()))
}
#[bridge::export]
pub unsafe extern "system" fn CreateEventA(security: u64, manual: i32, set: i32, name: *const u8) -> u64 {
    create_event(security, manual != 0, set != 0, EVENT_ALL, text_a(name))
}
#[bridge::export]
pub unsafe extern "system" fn CreateEventW(security: u64, manual: i32, set: i32, name: *const u16) -> u64 {
    create_event(security, manual != 0, set != 0, EVENT_ALL, text_w(name))
}
#[bridge::export]
pub unsafe extern "system" fn CreateEventExW(security: u64, name: *const u16, flags: u32, access: u32) -> u64 {
    create_event(security, flags & 1 != 0, flags & 2 != 0, access, text_w(name))
}
#[bridge::export]
pub unsafe extern "system" fn CreateSemaphoreA(security: u64, count: i32, limit: i32, name: *const u8) -> u64 {
    create_semaphore(security, count, limit, SEMAPHORE_ALL, text_a(name))
}
#[bridge::export]
pub unsafe extern "system" fn CreateSemaphoreW(security: u64, count: i32, limit: i32, name: *const u16) -> u64 {
    create_semaphore(security, count, limit, SEMAPHORE_ALL, text_w(name))
}
#[bridge::export]
pub unsafe extern "system" fn CreateSemaphoreExW(security: u64, count: i32, limit: i32, name: *const u16, _flags: u32,
    access: u32) -> u64 {
    create_semaphore(security, count, limit, access, text_w(name))
}
#[bridge::export]
pub unsafe extern "system" fn CreateMutexA(security: u64, owned: i32, name: *const u8) -> u64 {
    create_mutex(security, owned != 0, MUTANT_ALL, text_a(name))
}
#[bridge::export]
pub unsafe extern "system" fn CreateMutexW(security: u64, owned: i32, name: *const u16) -> u64 {
    create_mutex(security, owned != 0, MUTANT_ALL, text_w(name))
}
#[bridge::export]
pub unsafe extern "system" fn CreateMutexExW(security: u64, name: *const u16, flags: u32, access: u32) -> u64 {
    create_mutex(security, flags & 1 != 0, access, text_w(name))
}
#[bridge::export]
pub unsafe extern "system" fn ReleaseMutex(mutex: u64) -> i32 {
    done(NtReleaseMutant(mutex, core::ptr::null_mut()))
}
macro_rules! open {
    ($($wide:ident $narrow:ident $call:ident;)*) => { $(
        #[bridge::export]
        pub unsafe extern "system" fn $wide(access: u32, inherit: i32, name: *const u16) -> u64 {
            opened(text_w(name), inherit, access, |handle, access, attributes| $call(handle, access, attributes))
        }
        #[bridge::export]
        pub unsafe extern "system" fn $narrow(access: u32, inherit: i32, name: *const u8) -> u64 {
            opened(text_a(name), inherit, access, |handle, access, attributes| $call(handle, access, attributes))
        }
    )* };
}
open! {
    OpenEventW OpenEventA NtOpenEvent;
    OpenSemaphoreW OpenSemaphoreA NtOpenSemaphore;
    OpenMutexW OpenMutexA NtOpenMutant;
    OpenWaitableTimerW OpenWaitableTimerA NtOpenTimer;
}

const TIMER_ALL: u32 = 0x1f_0003;
unsafe fn create_timer(security: u64, manual: bool, access: u32, name: Option<Vec<u16>>) -> u64 {
    // 0 = bleibt gesetzt, 1 = weckt einen und setzt sich zurück
    named(name, OBJ_OPENIF | inherit(security), |attributes, handle| NtCreateTimer(handle, access, attributes, u32::from(!manual)))
}
#[bridge::export]
pub unsafe extern "system" fn CreateWaitableTimerW(security: u64, manual: i32, name: *const u16) -> u64 {
    create_timer(security, manual != 0, TIMER_ALL, text_w(name))
}
#[bridge::export]
pub unsafe extern "system" fn CreateWaitableTimerA(security: u64, manual: i32, name: *const u8) -> u64 {
    create_timer(security, manual != 0, TIMER_ALL, text_a(name))
}
/// `flags`: 1 = bleibt gesetzt, 2 = besonders genau. So genau sind unsere immer.
#[bridge::export]
pub unsafe extern "system" fn CreateWaitableTimerExW(security: u64, name: *const u16, flags: u32, access: u32) -> u64 {
    if flags & !3 != 0 {
        return fail(ERROR_INVALID_PARAMETER) as u64;
    }
    create_timer(security, flags & 1 != 0, access, text_w(name))
}
#[bridge::export]
pub unsafe extern "system" fn CreateWaitableTimerExA(security: u64, name: *const u8, flags: u32, access: u32) -> u64 {
    if flags & !3 != 0 {
        return fail(ERROR_INVALID_PARAMETER) as u64;
    }
    create_timer(security, flags & 1 != 0, access, text_a(name))
}
/// Rückrufe lehnt der Kernel ab.
#[bridge::export]
pub unsafe extern "system" fn SetWaitableTimer(timer: u64, due: *const i64, period: i32, routine: u64, context: u64, resume: i32) -> i32 {
    done(NtSetTimer(timer, due, routine, context, (resume != 0).into(), period, core::ptr::null_mut()))
}
#[bridge::export]
pub unsafe extern "system" fn SetWaitableTimerEx(timer: u64, due: *const i64, period: i32, routine: u64, context: u64, _reason: u64, _late: u32) -> i32 {
    done(NtSetTimer(timer, due, routine, context, 0, period, core::ptr::null_mut()))
}
#[bridge::export]
pub unsafe extern "system" fn CancelWaitableTimer(timer: u64) -> i32 {
    done(NtCancelTimer(timer, core::ptr::null_mut()))
}
#[bridge::export]
pub unsafe extern "system" fn SetEvent(event: u64) -> i32 {
    done(NtSetEvent(event, core::ptr::null_mut()))
}
#[bridge::export]
pub unsafe extern "system" fn ResetEvent(event: u64) -> i32 {
    done(NtResetEvent(event, core::ptr::null_mut()))
}
#[bridge::export]
pub unsafe extern "system" fn ReleaseSemaphore(handle: u64, count: i32, previous: *mut u32) -> i32 {
    done(NtReleaseSemaphore(handle, count, previous))
}

#[bridge::export]
pub unsafe extern "system" fn CreateIoCompletionPort(file: u64, port: u64, key: u64, threads: u32) -> u64 {
    if file != INVALID_HANDLE {
        // Anschlüsse von Winsock und alles, was mit FILE_FLAG_OVERLAPPED geöffnet ist
        let new = if port == 0 { CreateIoCompletionPort(INVALID_HANDLE, 0, 0, threads) } else { port };
        if new == 0 || for_socket(NyuBindSocket(file, new, key, 0)) == 1 && done(watch::bind(file, new, key)) == 1 {
            return new;
        }
        if port == 0 {
            NtClose(new);
        }
        return 0;
    }
    if port != 0 {
        fail(ERROR_INVALID_PARAMETER);
        return 0;
    }
    let mut handle = 0;
    created(NtCreateIoCompletion(&mut handle, IO_COMPLETION_ALL, 0, threads), handle)
}
/// Andere Arten von Objekten melden sich noch an keinem Port.
unsafe fn for_socket(status: Status) -> i32 {
    if status == Status::OBJECT_TYPE_MISMATCH { fail(ERROR_NOT_SUPPORTED) } else { done(status) }
}
#[bridge::export]
pub unsafe extern "system" fn SetFileCompletionNotificationModes(file: u64, modes: u8) -> i32 {
    for_socket(NyuBindSocket(file, 0, 0, modes.into()))
}
/// OVERLAPPED_ENTRY: Schlüssel, Auftrag, Status, Bytes
type Entry = [Word; 4];
/// Holt mehrere auf einmal, gewartet wird nur auf den ersten. Mit `alertable` enden auch Rückrufe das Warten.
#[bridge::export]
pub unsafe extern "system" fn GetQueuedCompletionStatusEx(port: u64, entries: *mut Entry, room: u32, count: *mut u32, milliseconds: u32,
    alertable: i32) -> i32 {
    if entries.is_null() || count.is_null() || room == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    count.write(0);
    let mut time = 0;
    let first = timeout(milliseconds, &mut time);
    let event = if alertable != 0 { alert::own_event() } else { None };
    for at in 0..room {
        let (mut key, mut overlapped, mut result) = (0, 0, [0; 2]);
        let status = match event {
            Some(event) if at == 0 => NyuRemoveCompletion(port, event, &mut key, &mut overlapped, &mut result, first),
            _ => NtRemoveIoCompletion(port, &mut key, &mut overlapped, &mut result, if at == 0 { first } else { &0 }),
        };
        if status == Status::USER_APC {
            alert::run();
            return fail(alert::CALLED);
        }
        if status == Status::TIMEOUT || failed(status) {
            return if at > 0 { 1 } else if status == Status::TIMEOUT { fail(258) } else { 0 };
        }
        entries.add(at as usize).write([key, overlapped, result[0], result[1]].map(|value: u64| value as Word));
        count.write(at + 1);
    }
    1
}
#[bridge::export]
pub unsafe extern "system" fn PostQueuedCompletionStatus(port: u64, bytes: u32, key: u64, overlapped: u64) -> i32 {
    done(NtSetIoCompletion(port, key, overlapped, Status::SUCCESS, bytes.into()))
}
#[bridge::export]
pub unsafe extern "system" fn GetQueuedCompletionStatus(port: u64, bytes: *mut u32, key: *mut u64,
    overlapped: *mut u64, milliseconds: u32) -> i32 {
    let (mut found, mut result) = (0, [0; 2]);
    overlapped.write(0);
    let status = NtRemoveIoCompletion(port, &mut found, overlapped, &mut result, timeout(milliseconds, &mut 0));
    if status == Status::TIMEOUT {
        return fail(258); // WAIT_TIMEOUT
    }
    if failed(status) {
        return 0;
    }
    bytes.write(result[1] as u32);
    key.write(found); // Vorher bleibt er, wie er war.
    done(Status(result[0] as u32))
}

#[bridge::export]
pub unsafe extern "system" fn InitializeCriticalSectionAndSpinCount(section: *mut u8, spin: u32) -> i32 {
    done(RtlInitializeCriticalSectionEx(section, spin, 0))
}
#[bridge::export]
pub unsafe extern "system" fn InitializeCriticalSectionEx(section: *mut u8, spin: u32, flags: u32) -> i32 {
    done(RtlInitializeCriticalSectionEx(section, spin, flags))
}
#[bridge::export]
pub unsafe extern "system" fn SleepConditionVariableCS(condition: *mut u32, section: *mut u8,
    milliseconds: u32) -> i32 {
    waited_bool(RtlSleepConditionVariableCS(condition, section, timeout(milliseconds, &mut 0)))
}
#[bridge::export]
pub unsafe extern "system" fn SleepConditionVariableSRW(condition: *mut u32, lock: *mut usize,
    milliseconds: u32, flags: u32) -> i32 {
    waited_bool(RtlSleepConditionVariableSRW(condition, lock, timeout(milliseconds, &mut 0), flags))
}
#[bridge::export]
pub unsafe extern "system" fn WaitOnAddress(address: *const u8, compare: *const u8, size: usize,
    milliseconds: u32) -> i32 {
    waited_bool(RtlWaitOnAddress(address, compare, size, timeout(milliseconds, &mut 0)))
}
#[bridge::export]
pub unsafe extern "system" fn InitOnceExecuteOnce(once: *mut usize, work: usize, parameter: *mut u8,
    context: *mut *mut u8) -> i32 {
    // Scheitert die Arbeit, hat sie den Fehlercode schon selbst gesetzt.
    i32::from(RtlRunOnceExecuteOnce(once, work, parameter, context) == Status::SUCCESS)
}
#[bridge::export]
pub unsafe extern "system" fn Sleep(milliseconds: u32) {
    // Ohne Frist hieße hier nicht ewig, sondern Fehler.
    let time = if milliseconds == u32::MAX { i64::MIN } else { i64::from(milliseconds) * -10_000 };
    NtDelayExecution(0, &time);
}
#[bridge::export]
pub unsafe extern "system" fn SleepEx(milliseconds: u32, alertable: i32) -> u32 {
    if alertable != 0 {
        return alert::sleep(milliseconds);
    }
    Sleep(milliseconds);
    0
}
/// Hält Bildschirm und PC wach. Liefert, was bisher galt, 0 = Fehler.
#[bridge::export]
pub unsafe extern "system" fn SetThreadExecutionState(flags: u32) -> u32 {
    let mut previous = 0;
    if failed(NtSetThreadExecutionState(flags, &mut previous)) { 0 } else { previous }
}
#[bridge::export]
pub unsafe extern "system" fn SwitchToThread() -> i32 {
    i32::from(NtYieldExecution() == Status::SUCCESS)
}

const INHERIT: u32 = 1; // HANDLE_FLAG_INHERIT
#[bridge::export]
pub unsafe extern "system" fn GetHandleInformation(handle: u64, flags: *mut u32) -> i32 {
    let mut found = [0u8; 2];
    let status = NtQueryObject(handle, nt::OBJECT_HANDLE_FLAG_INFORMATION, found.as_mut_ptr(), 2, core::ptr::null_mut());
    if status == Status::SUCCESS {
        flags.write(u32::from(found[0]) | u32::from(found[1]) << 1);
    }
    done(status)
}
#[bridge::export]
pub unsafe extern "system" fn SetHandleInformation(handle: u64, mask: u32, flags: u32) -> i32 {
    let mut old = 0;
    if GetHandleInformation(handle, &mut old) == 0 {
        return 0;
    }
    let new = old & !mask | flags & mask;
    done(NtSetInformationObject(handle, nt::OBJECT_HANDLE_FLAG_INFORMATION, [(new & INHERIT) as u8, (new >> 1 & 1) as u8].as_ptr(), 2))
}

/// Bei 64 Bit macht das der Übersetzer selbst, nur alte 32-Bit-Programme holen es sich von hier.
#[cfg(target_arch = "x86")]
mod interlocked {
    use core::sync::atomic::{AtomicI32, AtomicI64, Ordering::SeqCst};

    #[bridge::export]
    pub unsafe extern "system" fn InterlockedExchange(target: *mut i32, value: i32) -> i32 {
        AtomicI32::from_ptr(target).swap(value, SeqCst)
    }
    #[bridge::export]
    pub unsafe extern "system" fn InterlockedExchangeAdd(target: *mut i32, value: i32) -> i32 {
        AtomicI32::from_ptr(target).fetch_add(value, SeqCst)
    }
    /// Liefert anders als `InterlockedExchangeAdd` den neuen Wert.
    #[bridge::export]
    pub unsafe extern "system" fn InterlockedIncrement(target: *mut i32) -> i32 {
        AtomicI32::from_ptr(target).fetch_add(1, SeqCst).wrapping_add(1)
    }
    #[bridge::export]
    pub unsafe extern "system" fn InterlockedDecrement(target: *mut i32) -> i32 {
        AtomicI32::from_ptr(target).fetch_sub(1, SeqCst).wrapping_sub(1)
    }
    #[bridge::export]
    pub unsafe extern "system" fn InterlockedCompareExchange(target: *mut i32, value: i32, wanted: i32) -> i32 {
        AtomicI32::from_ptr(target).compare_exchange(wanted, value, SeqCst, SeqCst).unwrap_or_else(|found| found)
    }
    #[bridge::export]
    pub unsafe extern "system" fn InterlockedCompareExchange64(target: *mut i64, value: i64, wanted: i64) -> i64 {
        AtomicI64::from_ptr(target).compare_exchange(wanted, value, SeqCst, SeqCst).unwrap_or_else(|found| found)
    }
}
/// Weckt nur, wer gerade wartet. Danach ist das Ereignis zurückgesetzt.
#[bridge::export]
pub unsafe extern "system" fn PulseEvent(event: u64) -> i32 {
    done(NtPulseEvent(event, core::ptr::null_mut()))
}
#[bridge::export]
pub unsafe extern "system" fn InitOnceInitialize(once: *mut usize) {
    once.write(0);
}
