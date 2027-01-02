// SPDX-License-Identifier: GPL-2.0-or-later
//! Prozess, Threads, Befehlszeile, Umgebung und Angaben zum System.
use crate::*;
use alloc::boxed::Box;
use client::Mutex;
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};
use core::ptr::null_mut;
use nt::{offset::*, CURRENT_PROCESS, CURRENT_THREAD};

#[bridge::export]
pub extern "system" fn GetCurrentProcess() -> u64 {
    CURRENT_PROCESS
}
#[bridge::export]
pub extern "system" fn GetCurrentThread() -> u64 {
    CURRENT_THREAD
}
#[bridge::export]
pub extern "system" fn GetCurrentProcessId() -> u32 {
    base::thread_block(TEB_PROCESS_ID) as u32
}
#[bridge::export]
pub extern "system" fn GetCurrentThreadId() -> u32 {
    base::thread_block(TEB_THREAD_ID) as u32
}
#[bridge::export]
pub unsafe extern "system" fn TerminateProcess(process: u64, code: u32) -> i32 {
    if process == 0 {
        return fail(6); // für den Kernel hieße 0: alle anderen Threads
    }
    done(NtTerminateProcess(process, Status(code)))
}
#[bridge::export]
pub unsafe extern "system" fn GetExitCodeProcess(process: u64, code: *mut u32) -> i32 {
    let mut basic = [0; 6];
    let status = NtQueryInformationProcess(process, nt::PROCESS_BASIC_INFORMATION, basic.as_mut_ptr(), 48,
        null_mut());
    if status == Status::SUCCESS {
        code.write(basic[0] as u32);
    }
    done(status)
}
#[bridge::export]
pub unsafe extern "system" fn GetExitCodeThread(thread: u64, code: *mut u32) -> i32 {
    let mut basic = [0; 6];
    let status = NtQueryInformationThread(thread, nt::THREAD_BASIC_INFORMATION, &mut basic, 48, null_mut());
    if status == Status::SUCCESS {
        code.write(basic[0] as u32);
    }
    done(status)
}
#[bridge::export]
pub unsafe extern "system" fn GetProcessTimes(process: u64, start: *mut nt::Full, end: *mut nt::Full, kernel: *mut nt::Full,
    user: *mut nt::Full) -> i32 {
    let mut times = [0; 4];
    let status = NtQueryInformationProcess(process, nt::PROCESS_TIMES, times.as_mut_ptr(), 32, null_mut());
    if status == Status::SUCCESS {
        for (target, time) in [start, end, kernel, user].into_iter().zip(times) {
            target.write_unaligned(time);
        }
    }
    done(status)
}

#[bridge::export]
pub unsafe extern "system" fn CreateThread(security: u64, stack: u64, entry: u64, argument: u64, flags: u32,
    id: *mut u32) -> u64 {
    CreateRemoteThread(CURRENT_PROCESS, security, stack, entry, argument, flags, id)
}
#[bridge::export]
pub unsafe extern "system" fn CreateRemoteThreadEx(process: u64, security: u64, stack: u64, entry: u64, argument: u64, flags: u32,
    attributes: u64, id: *mut u32) -> u64 {
    if attributes != 0 {
        return fail(ERROR_NOT_SUPPORTED) as u64;
    }
    CreateRemoteThread(process, security, stack, entry, argument, flags, id)
}
#[bridge::export]
pub unsafe extern "system" fn CreateRemoteThread(process: u64, security: u64, stack: u64, entry: u64, argument: u64, flags: u32,
    id: *mut u32) -> u64 {
    const SUSPENDED: u32 = 4;
    const STACK_IS_RESERVE: u32 = 0x10000;
    let (mut handle, mut ids) = (0, [0; 2]);
    let (reserve, commit) = if flags & STACK_IS_RESERVE != 0 { (stack, 0) } else { (0, stack) };
    let status = RtlCreateUserThread(process, 0, u8::from(flags & SUSPENDED != 0), 0, reserve, commit,
        entry, argument, &mut handle, &mut ids);
    if failed(status) {
        return 0;
    }
    if sync::inherit(security) != 0 {
        sync::SetHandleInformation(handle, 1, 1);
    }
    if !id.is_null() {
        id.write(ids[1] as u32);
    }
    handle
}
#[bridge::export]
pub unsafe extern "system" fn ResumeThread(thread: u64) -> u32 {
    let mut previous = 0;
    if failed(NtResumeThread(thread, &mut previous)) { u32::MAX } else { previous }
}
/// Nur für Threads im eigenen Prozess, siehe `registers` in der `ntdll`.
#[bridge::export]
pub unsafe extern "system" fn GetThreadContext(thread: u64, context: *mut u8) -> i32 {
    done(NtGetContextThread(thread, context))
}
#[bridge::export]
pub unsafe extern "system" fn SetThreadContext(thread: u64, context: *const u8) -> i32 {
    done(NtSetContextThread(thread, context))
}
#[bridge::export]
pub unsafe extern "system" fn SuspendThread(thread: u64) -> u32 {
    let mut previous = 0;
    if failed(NtSuspendThread(thread, &mut previous)) { u32::MAX } else { previous }
}
#[bridge::export]
pub unsafe extern "system" fn TerminateThread(thread: u64, code: u32) -> i32 {
    let mut basic = [0; 6];
    let status = NtQueryInformationThread(thread, nt::THREAD_BASIC_INFORMATION, &mut basic, 48, null_mut());
    if status == Status::SUCCESS && basic[0] == u64::from(Status::PENDING.0) && basic[2] == u64::from(GetCurrentProcessId()) {
        NyuForgetThread(basic[1] + if cfg!(target_arch = "x86") { nt::BLOCK_32 } else { 0 });
    }
    done(NtTerminateThread(thread, Status(code)))
}
#[bridge::export]
pub unsafe extern "system" fn GetThreadId(thread: u64) -> u32 {
    let mut basic = [0; 6];
    let status = NtQueryInformationThread(thread, nt::THREAD_BASIC_INFORMATION, &mut basic, 48, null_mut());
    if failed(status) { 0 } else { basic[3] as u32 }
}
#[bridge::export]
pub unsafe extern "system" fn GetProcessIdOfThread(thread: u64) -> u32 {
    let mut basic = [0; 6];
    let status = NtQueryInformationThread(thread, nt::THREAD_BASIC_INFORMATION, &mut basic, 48, null_mut());
    if failed(status) { 0 } else { basic[2] as u32 }
}
/// Unteres und oberes Ende des Stapels
#[bridge::export]
pub unsafe extern "system" fn GetCurrentThreadStackLimits(low: *mut u64, high: *mut u64) {
    let mark = 0u8;
    let mut region = core::mem::MaybeUninit::<memory::Region>::uninit();
    memory::VirtualQuery(&raw const mark as u64, region.as_mut_ptr(), size_of::<memory::Region>() as u64);
    low.write(region.assume_init().whole as u64);
    high.write((*base::thread_field::<nt::Word>(nt::offset::TEB_STACK_BASE)).into());
}
#[bridge::export]
pub unsafe extern "system" fn SetThreadStackGuarantee(size: *mut u32) -> i32 {
    /// So viel ist nach einem Überlauf in jedem Fall noch frei.
    const MOST: u32 = 32 * 1024;
    /// `GuaranteedStackBytes`
    const PLACE: u64 = if cfg!(target_pointer_width = "64") { 0x1748 } else { 0xf78 };
    let place = base::thread_field::<u32>(PLACE);
    let (wanted, old) = (size.read(), place.read());
    size.write(old);
    if wanted > MOST {
        SetLastError(87);
        return 0;
    }
    if wanted > old {
        place.write(wanted);
    }
    1
}

const TLS_NONE: u32 = u32::MAX;
#[bridge::export]
pub unsafe extern "system" fn TlsAlloc() -> u32 {
    let mut index = 0;
    if failed(RtlTlsAlloc(&mut index)) { TLS_NONE } else { index }
}
#[bridge::export]
pub unsafe extern "system" fn TlsFree(index: u32) -> i32 {
    done(RtlTlsFree(index))
}
#[bridge::export]
pub unsafe extern "system" fn TlsSetValue(index: u32, value: u64) -> i32 {
    done(RtlTlsSetValue(index, value))
}
#[bridge::export]
pub unsafe extern "system" fn TlsGetValue(index: u32) -> u64 {
    // Setzt laut Doku auch bei Erfolg den Fehlercode, damit 0 eindeutig ist.
    let mut value = 0;
    if !failed(RtlTlsGetValue(index, &mut value)) {
        set_last_error(0);
    }
    value
}
#[bridge::export]
pub unsafe extern "system" fn FlsAlloc(callback: usize) -> u32 {
    let mut index = 0;
    if failed(RtlFlsAlloc(callback, &mut index)) { TLS_NONE } else { index }
}
#[bridge::export]
pub unsafe extern "system" fn FlsFree(index: u32) -> i32 {
    done(RtlFlsFree(index))
}
#[bridge::export]
pub unsafe extern "system" fn FlsSetValue(index: u32, value: u64) -> i32 {
    done(RtlFlsSetValue(index, value))
}
#[bridge::export]
pub unsafe extern "system" fn FlsGetValue(index: u32) -> u64 {
    let mut value = 0;
    if !failed(RtlFlsGetValue(index, &mut value)) {
        set_last_error(0);
    }
    value
}

/// Wann das Programm beim Herunterfahren drankommen möchte. Gemerkt, aber bisher enden alle zugleich.
static SHUTDOWN: [AtomicU32; 2] = [AtomicU32::new(0x280), AtomicU32::new(0)];
#[bridge::export]
pub extern "system" fn SetProcessShutdownParameters(level: u32, flags: u32) -> i32 {
    const NO_RETRY: u32 = 1;
    if flags & !NO_RETRY != 0 {
        return fail(641);
    }
    SHUTDOWN[0].store(level, Relaxed);
    SHUTDOWN[1].store(flags, Relaxed);
    1
}
#[bridge::export]
pub unsafe extern "system" fn GetProcessShutdownParameters(level: *mut u32, flags: *mut u32) -> i32 {
    level.write(SHUTDOWN[0].load(Relaxed));
    flags.write(SHUTDOWN[1].load(Relaxed));
    1
}
#[bridge::export]
pub unsafe extern "system" fn GetCommandLineW() -> *const u16 {
    (*base::parameters::<nt::NativeText>(PARAMETERS_COMMAND_LINE)).start
}
/// Bleibt laut Doku gültig, bis das Programm endet.
#[bridge::export]
pub unsafe extern "system" fn GetCommandLineA() -> *const u8 {
    static LINE: Mutex<Option<Box<[u8]>>> = Mutex::new(None);
    LINE.lock().get_or_insert_with(|| {
        let mut line = narrow(text::slice(GetCommandLineW()));
        line.push(0);
        line.into()
    }).as_ptr()
}

/// Umgebung: Einträge "Name=Wert", jeder mit 0 am Ende, nach dem letzten noch eine 0.
pub static ENVIRONMENT: Mutex<bool> = Mutex::new(false);
/// Startet ein 64-Bit-Programm eines mit 32 Bit oder umgekehrt, stimmt der Name der CPU nicht mehr. Der Rest wird vererbt.
unsafe fn name_processor() {
    static DONE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
    const OWN: &str = "PROCESSOR_ARCHITECTURE";
    const REAL: &str = "PROCESSOR_ARCHITEW6432";
    if DONE.swap(true, core::sync::atomic::Ordering::AcqRel) {
        return;
    }
    let wide = |text: &str| text.encode_utf16().collect::<Vec<u16>>();
    let wanted = if size_of::<usize>() == 4 { [wide(OWN), wide("=x86")] } else { [wide(OWN), wide("=AMD64")] }.concat();
    let all = environment();
    let known = |entry: &&[u16]| is_name(entry, &wide(OWN));
    if all.split(|&c| c == 0).find(known).is_none_or(|entry| *entry == wanted[..]) {
        return;
    }
    let mut new = Vec::new();
    for entry in all.split(|&c| c == 0).filter(|entry| !entry.is_empty() && !is_name(entry, &wide(REAL))) {
        new.extend_from_slice(if known(&entry) { &wanted } else { entry });
        new.push(0);
        if known(&entry) && size_of::<usize>() == 4 {
            new.extend([wide(REAL), wide("=AMD64\0")].concat());
        }
    }
    new.push(0);
    base::parameters::<*mut u16>(PARAMETERS_ENVIRONMENT).write(Box::leak(new.into_boxed_slice()).as_mut_ptr());
}
pub unsafe fn environment<'a>() -> &'a [u16] {
    name_processor();
    let start = base::parameters::<*const u16>(PARAMETERS_ENVIRONMENT).read();
    let mut length = 0;
    while start.add(length).read() != 0 {
        length += text::length(start.add(length)) + 1;
    }
    core::slice::from_raw_parts(start, length + 1)
}
pub fn is_name(entry: &[u16], name: &[u16]) -> bool {
    let upper = |c: &u16| char::from_u32((*c).into()).map(|c| c.to_uppercase().next());
    entry.get(name.len()) == Some(&u16::from(b'='))
        && entry[..name.len()].iter().map(upper).eq(name.iter().map(upper))
}
pub fn variable(name: &[u16]) -> Option<Vec<u16>> {
    let _guard = ENVIRONMENT.lock();
    let entry = unsafe { environment() }.split(|&c| c == 0).find(|entry| is_name(entry, name))?;
    Some(entry[name.len() + 1..].into())
}
#[bridge::export]
pub unsafe extern "system" fn GetEnvironmentVariableW(name: *const u16, buffer: *mut u16, size: u32) -> u32 {
    match variable(text::slice(name)) {
        Some(value) => {
            if value.len() >= size as usize && size > 0 && !buffer.is_null() {
                buffer.write(0); // So sieht niemand alten Text. Bei der Fassung mit Bytes bleibt er stehen.
            }
            give(&value, buffer, size)
        }
        None => fail(203) as u32,
    }
}
#[bridge::export]
pub unsafe extern "system" fn GetEnvironmentVariableA(name: *const u8, buffer: *mut u8, size: u32) -> u32 {
    match variable(&wide(name)) {
        Some(value) => give(&narrow(&value), buffer, size),
        None => fail(203) as u32,
    }
}
unsafe fn set_variable(name: &[u16], value: Option<&[u16]>) -> i32 {
    // Ein = am Anfang ist erlaubt, so merkt sich Windows Ordner je Laufwerk.
    if name.is_empty() || name[1..].contains(&u16::from(b'=')) {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let mut owned = ENVIRONMENT.lock();
    let mut new = Vec::new();
    for entry in environment().split(|&c| c == 0).filter(|e| !e.is_empty() && !is_name(e, name)) {
        new.extend_from_slice(entry);
        new.push(0);
    }
    if let Some(value) = value {
        new.extend_from_slice(name);
        new.push(u16::from(b'='));
        new.extend_from_slice(value);
        new.push(0);
    }
    if new.is_empty() {
        new.push(0);
    }
    new.push(0);
    replace_environment(&mut owned, new);
    1
}
unsafe fn replace_environment(owned: &mut bool, new: Vec<u16>) {
    let place = base::parameters::<*mut u16>(PARAMETERS_ENVIRONMENT);
    let old = place.replace(Box::leak(new.into_boxed_slice()).as_mut_ptr());
    // Die allererste Umgebung stammt vom Kernel, nicht aus dem Heap.
    if core::mem::replace(owned, true) {
        RtlFreeHeap(client::heap(), 0, old.cast());
    }
}
#[bridge::export]
pub unsafe extern "system" fn SetEnvironmentVariableW(name: *const u16, value: *const u16) -> i32 {
    set_variable(text::slice(name), (!value.is_null()).then(|| text::slice(value)))
}
#[bridge::export]
pub unsafe extern "system" fn SetEnvironmentVariableA(name: *const u8, value: *const u8) -> i32 {
    set_variable(&wide(name), (!value.is_null()).then(|| wide(value)).as_deref())
}
#[bridge::export]
pub unsafe extern "system" fn GetEnvironmentStringsW() -> *mut u16 {
    let _guard = ENVIRONMENT.lock();
    Box::leak(Box::<[u16]>::from(environment())).as_mut_ptr()
}
#[bridge::export]
pub unsafe extern "system" fn GetEnvironmentStrings() -> *mut u8 {
    let _guard = ENVIRONMENT.lock();
    Box::leak(narrow(environment()).into_boxed_slice()).as_mut_ptr()
}
#[bridge::export]
pub unsafe extern "system" fn GetEnvironmentStringsA() -> *mut u8 {
    GetEnvironmentStrings()
}
#[bridge::export]
pub unsafe extern "system" fn FreeEnvironmentStringsW(strings: *mut u8) -> i32 {
    RtlFreeHeap(client::heap(), 0, strings) as i32
}
#[bridge::export]
pub unsafe extern "system" fn FreeEnvironmentStringsA(strings: *mut u8) -> i32 {
    FreeEnvironmentStringsW(strings)
}

/// Auf "A" und "W" gleich groß
#[bridge::export]
pub unsafe extern "system" fn GetStartupInfoW(info: *mut client::Startup) {
    // Lage, Größe, Zeichen, Farbe und Merkmale, wie sie der angegeben hat, der uns gestartet hat
    let window = base::parameters::<[u32; 8]>(PARAMETERS_WINDOW).read();
    let [title, desktop] = [PARAMETERS_TITLE, PARAMETERS_DESKTOP].map(|offset| (*base::parameters::<nt::NativeText>(offset)).start as usize as Word);
    let runtime = &*base::parameters::<nt::NativeText>(PARAMETERS_RUNTIME);
    let more_data = if runtime.length == 0 { 0 } else { runtime.start as usize as Word };
    info.write(client::Startup { window, title, desktop, more: runtime.length, more_data, show: base::parameters::<u16>(PARAMETERS_WINDOW + 32).read(),
        standard: [PARAMETERS_STDIN, PARAMETERS_STDOUT, PARAMETERS_STDERR].map(|offset| base::parameters::<nt::Word>(offset).read()), ..client::Startup::EMPTY });
}
#[bridge::export]
pub unsafe extern "system" fn GetStartupInfoA(info: *mut client::Startup) {
    GetStartupInfoW(info);
    // Beide Texte bleiben, solange das Programm läuft, wie bei Windows.
    static TEXTS: Mutex<Option<[Word; 2]>> = Mutex::new(None);
    let texts = [(*info).title, (*info).desktop];
    let [title, desktop] = *TEXTS.lock().get_or_insert_with(|| texts.map(|text| match text {
        0 => 0,
        _ => {
            let mut text = narrow(text::slice(text as usize as *const u16));
            text.push(0);
            alloc::boxed::Box::leak(text.into_boxed_slice()).as_ptr() as usize as Word
        }
    }));
    ((*info).title, (*info).desktop) = (title, desktop);
}

#[repr(C)]
pub struct SystemInfo {
    architecture: u32,
    page_size: u32,
    lowest: Word,
    highest: Word,
    processors: Word,
    count: u32,
    kind: u32,
    granularity: u32,
    level: u16,
    revision: u16,
}
#[cfg(target_arch = "x86")]
use core::arch::x86 as cpu;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as cpu;
pub const IS_32: bool = size_of::<Word>() == 4;
/// Letzte Adresse, die ein Programm benutzen kann. Mit 32 Bit hängt sie davon ab, ob das Programm mehr als 2 GiB verträgt.
#[cfg(target_arch = "x86")]
pub fn highest() -> Word {
    if takes_more() { 0xfffe_ffff } else { 0x7ffe_ffff }
}
#[cfg(target_arch = "x86")]
fn takes_more() -> bool {
    unsafe {
        let start = module::GetModuleHandleW(core::ptr::null());
        let header = start + u64::from(((start + 0x3c) as *const u32).read());
        ((header + 22) as *const u16).read() & 0x20 != 0
    }
}
#[cfg(target_arch = "x86_64")]
pub fn highest() -> Word {
    0x7fff_fffe_ffff
}
#[bridge::export]
pub unsafe extern "system" fn GetSystemInfo(info: *mut SystemInfo) {
    let version = cpu::__cpuid(1).eax;
    let (count, processors) = crate::system::processors();
    info.write(SystemInfo {
        architecture: if IS_32 { 0 } else { 9 }, // x86, x64
        page_size: 4096,
        lowest: 0x10000,
        highest: highest(),
        processors: processors as Word,
        count,
        kind: if IS_32 { 586 } else { 8664 },
        granularity: 0x10000,
        level: (version >> 8 & 15) as u16,
        revision: ((version >> 4 & 15) as u16) << 8 | (version & 15) as u16,
    });
}
#[bridge::export]
pub unsafe extern "system" fn GetNativeSystemInfo(info: *mut SystemInfo) {
    GetSystemInfo(info);
    // Mit 32 Bit fragen Programme so nach dem System darunter.
    ((*info).architecture, (*info).kind) = (9, 8664);
    if IS_32 {
        (*info).highest = 0xfffe_ffff_u32 as Word;
    }
}
#[bridge::export]
pub extern "system" fn IsProcessorFeaturePresent(feature: u32) -> i32 {
    let bits = cpu::__cpuid(1);
    let present = match feature {
        // MMX, SSE, Zeitzähler, SSE2, kein Ausführen von Daten, schneller Abbruch
        3 | 6 | 8 | 10 | 12 | 23 => true,
        13 => bits.ecx & 1 != 0,
        14 => bits.ecx >> 13 & 1 != 0,
        36 => bits.ecx >> 9 & 1 != 0,
        37 => bits.ecx >> 19 & 1 != 0,
        38 => bits.ecx >> 20 & 1 != 0,
        // XSAVE, AVX, AVX2
        17 | 39 => crate::wide::GetEnabledXStateFeatures() & 4 != 0,
        40 => crate::wide::GetEnabledXStateFeatures() & 4 != 0 && cpu::__cpuid_count(7, 0).ebx >> 5 & 1 != 0,
        _ => false,
    };
    present.into()
}
#[bridge::export]
pub extern "system" fn GetVersion() -> u32 {
    10 | 19045 << 16
}
/// OSVERSIONINFO mit oder ohne die Zusätze hinter dem Text. Die Fassung auf „A“ hat dort nur halb so viel Platz.
unsafe fn version(info: *mut u32, letters: usize) -> i32 {
    let text = 5 * size_of::<u32>();
    let (short, long) = (text + 128 * letters, text + 128 * letters + 8);
    let size = info.read() as usize;
    if size != short && size != long {
        return fail(ERROR_INSUFFICIENT_BUFFER);
    }
    let mut full = [0u32; 71];
    full[0] = 284;
    RtlGetVersion(full.as_mut_ptr());
    let source = full.as_ptr().cast::<u8>();
    info.add(1).copy_from_nonoverlapping(full.as_ptr().add(1), 4);
    info.cast::<u8>().add(text).write_bytes(0, letters);
    if size == long {
        info.cast::<u8>().add(short).copy_from_nonoverlapping(source.add(276), 8);
    }
    1
}
#[bridge::export]
pub unsafe extern "system" fn GetVersionExW(info: *mut u32) -> i32 {
    version(info, 2)
}
#[bridge::export]
pub unsafe extern "system" fn GetVersionExA(info: *mut u32) -> i32 {
    version(info, 1)
}
#[bridge::export]
pub unsafe extern "system" fn VerifyVersionInfoW(wanted: *const u32, parts: u32, mask: nt::Full) -> i32 {
    match RtlVerifyVersionInfo(wanted, parts, mask) {
        Status::REVISION_MISMATCH => fail(1150), // ERROR_OLD_WIN_VERSION
        Status::INVALID_PARAMETER => fail(160), // ERROR_BAD_ARGUMENTS
        status => done(status),
    }
}
#[bridge::export]
pub unsafe extern "system" fn VerifyVersionInfoA(wanted: *const u32, parts: u32, mask: nt::Full) -> i32 {
    // Verglichen werden nur Zahlen, sie stehen vor und hinter dem Text.
    let mut full = [0u32; 71];
    full[..5].copy_from_slice(core::slice::from_raw_parts(wanted, 5));
    full[69..].copy_from_slice(core::slice::from_raw_parts(wanted.add(37), 2));
    VerifyVersionInfoW(full.as_ptr(), parts, mask)
}
#[bridge::export]
pub extern "system" fn IsDebuggerPresent() -> i32 {
    0
}
#[bridge::export]
pub unsafe extern "system" fn CheckRemoteDebuggerPresent(process: u64, present: *mut i32) -> i32 {
    if process == 0 || present.is_null() {
        return fail(ERROR_INVALID_PARAMETER);
    }
    present.write(0);
    1
}
#[bridge::export]
pub extern "system" fn OutputDebugStringA(_text: *const u8) {}
#[bridge::export]
pub extern "system" fn OutputDebugStringW(_text: *const u16) {}
#[bridge::export]
pub extern "system" fn UnhandledExceptionFilter(_pointers: u64) -> i32 {
    0 // weitersuchen. Am Ende meldet und beendet der Kernel.
}
/// EXCEPTION_RECORD
#[repr(C)]
struct Record {
    code: u32,
    flags: u32,
    next: Word,
    address: Word,
    count: u32,
    values: [Word; 15],
}
#[bridge::export]
pub unsafe extern "system" fn RaiseException(code: u32, flags: u32, count: u32, values: *const nt::Word) {
    let count = if values.is_null() { 0 } else { count.min(15) };
    let mut record = Record { code, flags: flags & 1, next: 0, address: 0, count, values: [0; 15] };
    for (i, place) in record.values[..count as usize].iter_mut().enumerate() {
        *place = values.add(i).read();
    }
    RtlRaiseException((&raw mut record).cast());
}
/// Beendet das Programm sofort, ohne jemanden zu fragen. Übrig bleibt der Fehler, den es selbst nennt.
#[bridge::export]
pub unsafe extern "system" fn RaiseFailFastException(record: *const u32, _context: u64, _flags: u32) {
    const FAIL_FAST: u32 = 0xc000_0602;
    TerminateProcess(u64::MAX, if record.is_null() { FAIL_FAST } else { record.read() });
}
#[bridge::export]
pub unsafe extern "system" fn GetSystemDirectoryW(buffer: *mut u16, size: u32) -> u32 {
    give(&r"C:\Windows\System32".encode_utf16().collect::<Vec<_>>(), buffer, size)
}
#[bridge::export]
pub unsafe extern "system" fn GetSystemDirectoryA(buffer: *mut u8, size: u32) -> u32 {
    give(br"C:\Windows\System32", buffer, size)
}
#[bridge::export]
pub unsafe extern "system" fn GetSystemWow64DirectoryW(buffer: *mut u16, size: u32) -> u32 {
    give(&r"C:\Windows\SysWOW64".encode_utf16().collect::<Vec<_>>(), buffer, size)
}
#[bridge::export]
pub unsafe extern "system" fn GetSystemWow64DirectoryA(buffer: *mut u8, size: u32) -> u32 {
    give(br"C:\Windows\SysWOW64", buffer, size)
}
#[bridge::export]
pub unsafe extern "system" fn GetWindowsDirectoryW(buffer: *mut u16, size: u32) -> u32 {
    give(&r"C:\Windows".encode_utf16().collect::<Vec<_>>(), buffer, size)
}
/// Bei mehreren Benutzern an einem Server wäre es ein anderer Ordner.
#[bridge::export]
pub unsafe extern "system" fn GetSystemWindowsDirectoryW(buffer: *mut u16, size: u32) -> u32 {
    GetWindowsDirectoryW(buffer, size)
}
#[bridge::export]
pub unsafe extern "system" fn GetWindowsDirectoryA(buffer: *mut u8, size: u32) -> u32 {
    give(br"C:\Windows", buffer, size)
}

#[bridge::export]
pub unsafe extern "system" fn GetProcessId(process: u64) -> u32 {
    let mut basic = [0; 6];
    let status = NtQueryInformationProcess(process, nt::PROCESS_BASIC_INFORMATION, basic.as_mut_ptr(), 48,
        null_mut());
    if failed(status) { 0 } else { basic[4] as u32 }
}
#[bridge::export]
pub unsafe extern "system" fn GetComputerNameW(buffer: *mut u16, size: *mut u32) -> i32 {
    let name: Vec<u16> = crate::details::own_name().short().encode_utf16().collect();
    let used = give(&name, buffer, *size);
    let fits = used == name.len() as u32;
    size.write(used);
    if fits { 1 } else { fail(111) }
}
#[bridge::export]
pub unsafe extern "system" fn GetComputerNameA(buffer: *mut u8, size: *mut u32) -> i32 {
    let own = crate::details::own_name();
    let used = give(own.short().as_bytes(), buffer, *size);
    size.write(used);
    if used as usize == own.short().len() { 1 } else { fail(111) }
}
#[bridge::export]
pub unsafe extern "system" fn GetSystemWindowsDirectoryA(buffer: *mut u8, size: u32) -> u32 {
    GetWindowsDirectoryA(buffer, size)
}
/// Ersetzt alle Umgebungsvariablen. Jeder Eintrag braucht ein `=`, das nicht am Anfang steht.
#[bridge::export]
pub unsafe extern "system" fn SetEnvironmentStringsW(block: *const u16) -> i32 {
    if block.is_null() {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let mut length = 0;
    while block.add(length).read() != 0 {
        let entry = text::slice(block.add(length));
        if !entry[1..].contains(&u16::from(b'=')) {
            return fail(ERROR_INVALID_PARAMETER);
        }
        length += entry.len() + 1;
    }
    let mut new = core::slice::from_raw_parts(block, length).to_vec();
    new.resize(new.len() + 1 + usize::from(new.is_empty()), 0);
    let mut owned = ENVIRONMENT.lock();
    replace_environment(&mut owned, new);
    1
}
/// Daten ausführen darf bei uns kein Programm, und das lässt sich nicht ändern.
#[bridge::export]
pub unsafe extern "system" fn GetProcessDEPPolicy(_process: u64, flags: *mut u32, permanent: *mut i32) -> i32 {
    if size_of::<Word>() == 8 {
        return fail(ERROR_NOT_SUPPORTED); // Auch bei Windows nur für 32 Bit
    }
    flags.write(1);
    permanent.write(1);
    1
}
