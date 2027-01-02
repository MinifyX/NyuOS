// SPDX-License-Identifier: GPL-2.0-or-later
//! Anfang und Ende eines Programms: Parameter, Umgebung, Aufräumer.
use crate::*;
use alloc::vec::Vec;
use base::text;
use client::Mutex;
#[cfg(not(target_arch = "x86"))]
use core::arch::global_asm;
use core::ptr::{null, null_mut};
use nt::Status;

#[no_mangle]
pub static mut _acmdln: *mut u8 = null_mut();
#[no_mangle]
pub static mut _wcmdln: *mut u16 = null_mut();
#[no_mangle]
pub static mut _environ: *mut *mut u8 = null_mut();
#[no_mangle]
pub static mut __initenv: *mut *mut u8 = null_mut();
#[no_mangle]
pub static mut __winitenv: *mut *mut u16 = null_mut();
#[no_mangle]
pub static mut _fmode: i32 = 0;
#[no_mangle]
pub static mut _commode: i32 = 0;
/// Fragt, ob die CPU den Rechenfehler der ersten Pentiums hat.
#[cfg(target_arch = "x86")]
#[no_mangle]
pub static mut _adjust_fdiv: i32 = 0;
#[no_mangle]
pub static mut __argc: i32 = 0;
#[no_mangle]
pub static mut __argv: *mut *mut u8 = null_mut();
#[no_mangle]
pub static mut __wargv: *mut *mut u16 = null_mut();
#[no_mangle]
pub static mut _wenviron: *mut *mut u16 = null_mut();
#[no_mangle]
pub static mut _pgmptr: *mut u8 = null_mut();
#[no_mangle]
pub static mut _wpgmptr: *mut u16 = null_mut();
#[bridge::export]
pub extern "C" fn __lconv_init() -> i32 {
    0 // die Angaben in `localeconv` stehen fest
}

pub unsafe fn prepare() {
    _acmdln = GetCommandLineA();
    _wcmdln = GetCommandLineW();
    let strings = GetEnvironmentStringsW();
    let mut all = Vec::new();
    let mut at = strings;
    while at.read() != 0 {
        let entry = text::slice(at);
        all.push(entry.to_vec());
        at = at.add(entry.len() + 1);
    }
    FreeEnvironmentStringsW(strings);
    _environ = narrow_list(&all);
    __initenv = _environ;
    __winitenv = wide_list(&all);
    _wenviron = __winitenv;
    let mut path = alloc::vec![0; 32768];
    let length = GetModuleFileNameW(0, path.as_mut_ptr(), path.len() as u32) as usize;
    path.truncate(length);
    _pgmptr = *narrow_list(core::slice::from_ref(&path));
    _wpgmptr = *wide_list(core::slice::from_ref(&path));
    for lock in &LOCKS.0 {
        ntdll::RtlInitializeCriticalSectionEx(lock.get().cast(), 0, 0);
    }
}

fn list<T: Default>(texts: impl Iterator<Item = Vec<T>>) -> *mut *mut T {
    let mut pointers: Vec<*mut T> = texts.map(|mut text| {
        text.push(T::default());
        text.leak().as_mut_ptr()
    }).collect();
    pointers.push(null_mut());
    pointers.leak().as_mut_ptr()
}
fn narrow_list(texts: &[Vec<u16>]) -> *mut *mut u8 {
    list(texts.iter().map(|t| text::utf8(text::from_utf16(t)).collect()))
}
fn wide_list(texts: &[Vec<u16>]) -> *mut *mut u16 {
    list(texts.iter().cloned())
}

/// Zerlegt die Befehlszeile nach den dokumentierten Regeln: Leerzeichen trennen,
/// Anführungszeichen halten zusammen, 2n+1 Schrägstriche vor einem davon meinen es selbst.
fn split(line: &[u16]) -> Vec<Vec<u16>> {
    const QUOTE: u16 = b'"' as u16;
    const SLASH: u16 = b'\\' as u16;
    let blank = |c: u16| c == u16::from(b' ') || c == u16::from(b'\t');
    let mut all = Vec::new();
    // Der Programmname kennt keine Schrägstrich-Regel.
    let (mut i, mut quoted, mut current) = (0, false, Vec::new());
    while i < line.len() && (quoted || !blank(line[i])) {
        if line[i] == QUOTE { quoted = !quoted } else { current.push(line[i]) }
        i += 1;
    }
    all.push(core::mem::take(&mut current));
    loop {
        while i < line.len() && blank(line[i]) {
            i += 1;
        }
        if i == line.len() {
            return all;
        }
        quoted = false;
        while i < line.len() && (quoted || !blank(line[i])) {
            let slashes = line[i..].iter().take_while(|&&c| c == SLASH).count();
            i += slashes;
            if line.get(i) != Some(&QUOTE) {
                current.extend((0..slashes).map(|_| SLASH));
                if slashes == 0 {
                    current.push(line[i]);
                    i += 1;
                }
                continue;
            }
            current.extend((0..slashes / 2).map(|_| SLASH));
            i += 1;
            if slashes % 2 == 1 {
                current.push(QUOTE);
            } else if quoted && line.get(i) == Some(&QUOTE) {
                current.push(QUOTE);
                i += 1;
            } else {
                quoted = !quoted;
            }
        }
        all.push(core::mem::take(&mut current));
    }
}
pub unsafe fn arguments() {
    if __argv.is_null() {
        let parts = split(text::slice(_wcmdln));
        __argc = parts.len() as i32;
        __argv = narrow_list(&parts);
        __wargv = wide_list(&parts);
    }
}
#[bridge::export]
pub unsafe extern "C" fn __getmainargs(argc: *mut i32, argv: *mut *mut *mut u8, environment: *mut *mut *mut u8,
    _wildcards: i32, _start: *mut u32) -> i32 {
    arguments();
    argc.write(__argc);
    argv.write(__argv);
    environment.write(_environ);
    0
}
#[bridge::export]
pub unsafe extern "C" fn __wgetmainargs(argc: *mut i32, argv: *mut *mut *mut u16,
    environment: *mut *mut *mut u16, _wildcards: i32, _start: *mut u32) -> i32 {
    arguments();
    argc.write(__argc);
    argv.write(__wargv);
    environment.write(__winitenv);
    0
}
/// Wert hinter `NAME=`, Groß- und Kleinschreibung ist egal.
macro_rules! environment {
    ($get:ident $get_s:ident $dup_s:ident $duplicate:path, $copy:path, $list:ident $kind:ty) => {
        #[bridge::export]
        pub unsafe extern "C" fn $get(name: *const $kind) -> *const $kind {
            let name = text::slice(name);
            let mut at = $list;
            while !(*at).is_null() {
                let entry = text::slice(*at);
                let same = |(a, b): (&$kind, &$kind)| chars::toupper((*a).into()) == chars::toupper((*b).into());
                if entry.get(name.len()) == Some(&(b'=' as $kind)) && entry.iter().zip(name).all(same) {
                    return (*at).add(name.len() + 1);
                }
                at = at.add(1);
            }
            null()
        }
        #[bridge::export]
        pub unsafe extern "C" fn $get_s(needed: *mut usize, to: *mut $kind, room: usize, name: *const $kind) -> i32 {
            let value = $get(name);
            needed.write(if value.is_null() { 0 } else { text::length(value) + 1 });
            if !to.is_null() && room > 0 {
                to.write(0);
            }
            match () {
                _ if value.is_null() || to.is_null() => 0,
                _ if *needed > room => code::ERANGE,
                _ => $copy(to, room, value),
            }
        }
        #[bridge::export]
        pub unsafe extern "C" fn $dup_s(to: *mut *mut $kind, length: *mut usize, name: *const $kind) -> i32 {
            let value = $get(name);
            to.write($duplicate(value));
            if !length.is_null() {
                length.write(if value.is_null() { 0 } else { text::length(value) + 1 });
            }
            0
        }
    };
}
environment!(getenv getenv_s _dupenv_s string::_strdup, wide::strcpy_s, _environ u8);
environment!(_wgetenv _wgetenv_s _wdupenv_s string::_wcsdup, wide::wcscpy_s, _wenviron u16);

/// Ändert die Umgebung für die C-Bibliothek und für Win32. Ein leerer Wert löscht den Eintrag.
unsafe fn set_environment(name: &[u16], value: &[u16]) -> i32 {
    if name.is_empty() || name.contains(&u16::from(b'=')) {
        set_errno(code::EINVAL);
        return code::EINVAL;
    }
    static CHANGE: Mutex<()> = Mutex::new(());
    let _guard = CHANGE.lock();
    let end = |part: &[u16]| part.iter().copied().chain([0]).collect::<Vec<u16>>();
    let (name, value) = (end(name), end(value));
    let gone = value.len() == 1;
    SetEnvironmentVariableW(name.as_ptr(), if gone { null() } else { value.as_ptr() });
    // Die alten Listen bleiben liegen, das Programm könnte noch auf einen Wert zeigen.
    let old = _wgetenv(name.as_ptr());
    let mut all = Vec::new();
    let mut at = _wenviron;
    while !(*at).is_null() {
        if old.is_null() || *at != old.sub(name.len()).cast_mut() {
            all.push(text::slice(*at).to_vec());
        }
        at = at.add(1);
    }
    if !gone {
        all.push([&name[..name.len() - 1], &[u16::from(b'=')], &value[..value.len() - 1]].concat());
    }
    _environ = narrow_list(&all);
    _wenviron = wide_list(&all);
    0
}
unsafe fn set_from_line(line: &[u16]) -> i32 {
    match line.iter().position(|&c| c == u16::from(b'=')) {
        Some(at) if set_environment(&line[..at], &line[at + 1..]) == 0 => 0,
        _ => {
            set_errno(code::EINVAL);
            -1
        }
    }
}
#[bridge::export]
pub unsafe extern "C" fn _putenv(line: *const u8) -> i32 {
    set_from_line(&file::wide(line))
}
#[bridge::export]
pub unsafe extern "C" fn _wputenv(line: *const u16) -> i32 {
    set_from_line(text::slice(line))
}
#[bridge::export]
pub unsafe extern "C" fn _putenv_s(name: *const u8, value: *const u8) -> i32 {
    set_environment(&file::wide(name), &file::wide(value))
}
#[bridge::export]
pub unsafe extern "C" fn _wputenv_s(name: *const u16, value: *const u16) -> i32 {
    set_environment(text::slice(name), text::slice(value))
}

pub type Work = unsafe extern "C" fn() -> i32;
static AT_EXIT: Mutex<Vec<Work>> = Mutex::new(Vec::new());
#[bridge::export]
pub extern "C" fn _onexit(work: Work) -> Option<Work> {
    AT_EXIT.lock().push(work);
    Some(work)
}
#[bridge::export]
pub extern "C" fn atexit(work: Work) -> i32 {
    AT_EXIT.lock().push(work);
    0
}
/// Führt alles aus, was für das Ende angemeldet ist, und kehrt zurück.
#[bridge::export]
pub unsafe extern "C" fn _cexit() {
    ucrt::clean_last_thread();
    loop {
        // Ein Aufräumer darf selbst noch etwas anmelden, deshalb ohne Sperre aufrufen.
        let next = AT_EXIT.lock().pop();
        match next {
            // Eine Bibliothek kann inzwischen weg sein, ohne sich abzumelden.
            Some(work) => {
                if ntdll::RtlPcToFileHeader(work as usize as u64, &mut 0) != 0 {
                    work();
                }
            }
            None => break,
        };
    }
    file::flush_all();
}
#[bridge::export]
pub extern "C" fn _c_exit() {}
#[bridge::export]
pub unsafe extern "C" fn exit(code: i32) -> ! {
    _cexit();
    _exit(code)
}
#[bridge::export]
pub unsafe extern "C" fn _exit(code: i32) -> ! {
    ntdll::RtlExitUserProcess(Status(code as u32))
}
#[bridge::export]
pub unsafe extern "C" fn abort() -> ! {
    let handler = core::mem::replace(&mut SIGNALS.lock()[SIGABRT], 0);
    if handler > DIE {
        core::mem::transmute::<usize, extern "C" fn(i32)>(handler)(SIGABRT as i32);
    }
    // Seit der Laufzeit von 2015 endet das Programm dabei wie nach einem Absturz.
    const REPORT: u32 = 2;
    if ucrt::ABORT.load(core::sync::atomic::Ordering::Relaxed) & REPORT != 0 {
        core::arch::asm!("int 29h", in("ecx") 7, options(noreturn));
    }
    file::error_output(b"\nabnormal program termination\n");
    _exit(3)
}
#[bridge::export]
pub unsafe extern "C" fn _amsg_exit(code: i32) -> ! {
    file::error_output(b"runtime error\n");
    _exit(if code == 0 { 255 } else { code })
}
#[bridge::export]
pub unsafe extern "C" fn _assert(condition: *const u8, file: *const u8, line: u32) -> ! {
    let show = |text| alloc::string::String::from_utf8_lossy(text::slice(text));
    let text = alloc::format!("Assertion failed: {}, file {}, line {line}\n", show(condition), show(file));
    file::error_output(text.as_bytes());
    abort()
}
#[bridge::export]
pub unsafe extern "C" fn _initterm(start: *const Option<Work>, end: *const Option<Work>) {
    let mut at = start;
    while at < end {
        if let Some(work) = at.read() {
            work();
        }
        at = at.add(1);
    }
}
#[bridge::export]
pub unsafe extern "C" fn _initterm_e(start: *const Option<Work>, end: *const Option<Work>) -> i32 {
    let mut at = start;
    while at < end {
        let result = at.read().map_or(0, |work| work());
        if result != 0 {
            return result;
        }
        at = at.add(1);
    }
    0
}
#[bridge::export]
pub extern "C" fn __set_app_type(_kind: i32) {}
#[bridge::export]
pub extern "C" fn __setusermatherr(_handler: usize) {}
const SIGABRT: usize = 22;
static SIGNALS: Mutex<[usize; 24]> = Mutex::new([0; 24]);
const INTERRUPT: i32 = 2;
const ILLEGAL: i32 = 4;
const CALCULATION: i32 = 8;
const MEMORY: i32 = 11;
const BREAK: i32 = 21;
/// Statt eines Zeigers: wie immer, nicht beachten, nur nachfragen, beenden
const DEFAULT: usize = 0;
const IGNORE: usize = 1;
const ASK: usize = 2;
const DIE: usize = 5;

/// Tauscht aus, was bei diesem Signal geschieht, und liefert, was vorher galt. `None`: Das Signal gibt es nicht.
fn change(number: i32, new: impl FnOnce(usize) -> usize) -> Option<usize> {
    let mut all;
    let place = match number {
        ILLEGAL => &mut own().faults[0],
        CALCULATION => &mut own().faults[1],
        MEMORY => &mut own().faults[2],
        INTERRUPT | 6 | 15 | BREAK | 22 => {
            all = SIGNALS.lock();
            // 6 heißt es auf anderen Systemen.
            &mut all[if number == 6 { SIGABRT } else { number as usize }]
        }
        _ => return None,
    };
    let old = *place;
    *place = new(old);
    Some(old)
}
#[bridge::export]
pub extern "C" fn signal(number: i32, handler: usize) -> usize {
    let old = if matches!(handler, 3 | 4) { None } else { change(number, |old| if handler == ASK { old } else { handler }) };
    let Some(old) = old else {
        // Diese gibt es auf anderen Systemen, da sagt Windows nur, dass es nicht geht.
        if !matches!(number, 1 | 3 | 13 | 16 | 17) {
            set_errno(code::EINVAL);
        }
        return usize::MAX;
    };
    if matches!(number, INTERRUPT | BREAK) && !matches!(handler, DEFAULT | ASK) && !LISTENS.swap(true, core::sync::atomic::Ordering::Relaxed) {
        unsafe { SetConsoleCtrlHandler(interrupted, 1) };
    }
    old
}
static LISTENS: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
/// Strg+C ist das eine Signal, alles andere wie Strg+Untbr oder das Schließen der Konsole das zweite.
unsafe extern "system" fn interrupted(event: u32) -> i32 {
    let number = if event == 0 { INTERRUPT } else { BREAK };
    // Ohne eigene Behandlung endet das Programm wie jedes andere.
    if change(number, |old| old) == Some(DEFAULT) {
        return 0;
    }
    raise(number);
    1
}
/// Ruft jemanden, der sich für ein Signal gemeldet hat. Solange er läuft, nennt `__pxcptinfoptrs` den Fehler und `__fpecode` seine Art.
unsafe fn tell(handler: usize, number: i32, pointers: u64, detail: i32) {
    let old = (own().signal_details, own().float_error);
    if matches!(number, ILLEGAL | CALCULATION | MEMORY) {
        own().signal_details = pointers as nt::Word;
    }
    if number == CALCULATION {
        own().float_error = detail;
    }
    core::mem::transmute::<usize, extern "C" fn(i32, i32)>(handler)(number, detail);
    (own().signal_details, own().float_error) = old;
}
#[bridge::export]
pub unsafe extern "C" fn raise(number: i32) -> i32 {
    // Wer gerufen wird, muss sich danach neu melden.
    let Some(handler) = change(number, |old| if old == IGNORE { old } else { DEFAULT }) else {
        set_errno(code::EINVAL);
        return -1;
    };
    match handler {
        DEFAULT | DIE => _exit(3),
        IGNORE => {}
        _ => tell(handler, number, 0, 0x8c), // _FPE_EXPLICITGEN
    }
    0
}
/// Filter um `main`: Ein Fehler im Code wird zum Signal, wenn sich das Programm dafür gemeldet hat. Sonst bekommt ihn das System.
#[bridge::export]
pub unsafe extern "C" fn _seh_filter_exe(code: u32, pointers: u64) -> i32 {
    const CALCULATIONS: [(u32, i32); 9] = [(0xc000_008d, 0x82), (0xc000_008e, 0x83), (0xc000_008f, 0x86), (0xc000_0090, 0x81), (0xc000_0091, 0x84),
        (0xc000_0092, 0x8a), (0xc000_0093, 0x85), (0xc000_02b4, 0x8e), (0xc000_02b5, 0x8d)];
    let (number, detail) = match (code, CALCULATIONS.iter().find(|kind| kind.0 == code)) {
        (_, Some(kind)) => (CALCULATION, kind.1),
        (0xc000_0005, _) => (MEMORY, 0),
        (0xc000_001d | 0xc000_0096, _) => (ILLEGAL, 0),
        _ => return 0,
    };
    match change(number, |old| if old == IGNORE { old } else { DEFAULT }) {
        None | Some(DEFAULT) => 0,
        Some(DIE) => 1,
        Some(IGNORE) => -1,
        Some(handler) => {
            tell(handler, number, pointers, detail);
            -1 // Es geht an derselben Stelle weiter.
        }
    }
}
/// Filter um den Anfang einer Bibliothek. Dort zählen nur C++-Ausnahmen, und für die gibt es kein Signal.
#[bridge::export]
pub extern "C" fn _seh_filter_dll(_code: u32, _pointers: u64) -> i32 {
    0
}
/// Der ältere Name
#[bridge::export]
pub unsafe extern "C" fn _XcptFilter(code: u32, pointers: u64) -> i32 {
    _seh_filter_exe(code, pointers)
}

struct Locks([core::cell::UnsafeCell<[u64; 5]>; 64]);
unsafe impl Sync for Locks {}
static LOCKS: Locks = Locks([const { core::cell::UnsafeCell::new([0; 5]) }; 64]);
#[bridge::export]
pub unsafe extern "C" fn _lock(number: i32) {
    ntdll::RtlEnterCriticalSection(LOCKS.0[number as usize % 64].get().cast());
}
#[bridge::export]
pub unsafe extern "C" fn _unlock(number: i32) {
    ntdll::RtlLeaveCriticalSection(LOCKS.0[number as usize % 64].get().cast());
}
/// The lock that `setlocale` and the C++ library share. Parts of the C library that programs bring along hold it while they read the settings for a language.
const LOCALE: i32 = 4;
#[bridge::export]
pub unsafe extern "C" fn _lock_locales() {
    _lock(LOCALE);
}
#[bridge::export]
pub unsafe extern "C" fn _unlock_locales() {
    _unlock(LOCALE);
}

// Mit 32 Bit siehe handlers_32.rs. `setjmp` merkt sich alle Register, die eine Funktion erhalten muss. `longjmp` räumt
// unterwegs auf, wenn im ersten Feld der Rahmen der Funktion steht. Bei 0 springt es einfach zurück.
#[cfg(not(target_arch = "x86"))]
global_asm!(
    ".globl _setjmp, longjmp",
    "_setjmp:",
    "mov [rcx], rdx",
    "mov [rcx + 8], rbx",
    "lea rax, [rsp + 8]",
    "mov [rcx + 16], rax",
    "mov [rcx + 24], rbp",
    "mov [rcx + 32], rsi",
    "mov [rcx + 40], rdi",
    "mov [rcx + 48], r12",
    "mov [rcx + 56], r13",
    "mov [rcx + 64], r14",
    "mov [rcx + 72], r15",
    "mov rax, [rsp]",
    "mov [rcx + 80], rax",
    "stmxcsr [rcx + 88]",
    "fnstcw [rcx + 92]",
    "movups [rcx + 96], xmm6",
    "movups [rcx + 112], xmm7",
    "movups [rcx + 128], xmm8",
    "movups [rcx + 144], xmm9",
    "movups [rcx + 160], xmm10",
    "movups [rcx + 176], xmm11",
    "movups [rcx + 192], xmm12",
    "movups [rcx + 208], xmm13",
    "movups [rcx + 224], xmm14",
    "movups [rcx + 240], xmm15",
    "xor eax, eax",
    "ret",
    "longjmp:",
    "cmp qword ptr [rcx], 0",
    "jne {over}",
    "mov eax, edx",
    "test eax, eax",
    "jnz 2f",
    "inc eax",
    "2:",
    "mov rbx, [rcx + 8]",
    "mov rsp, [rcx + 16]",
    "mov rbp, [rcx + 24]",
    "mov rsi, [rcx + 32]",
    "mov rdi, [rcx + 40]",
    "mov r12, [rcx + 48]",
    "mov r13, [rcx + 56]",
    "mov r14, [rcx + 64]",
    "mov r15, [rcx + 72]",
    "ldmxcsr [rcx + 88]",
    "fldcw [rcx + 92]",
    "movups xmm6, [rcx + 96]",
    "movups xmm7, [rcx + 112]",
    "movups xmm8, [rcx + 128]",
    "movups xmm9, [rcx + 144]",
    "movups xmm10, [rcx + 160]",
    "movups xmm11, [rcx + 176]",
    "movups xmm12, [rcx + 192]",
    "movups xmm13, [rcx + 208]",
    "movups xmm14, [rcx + 224]",
    "movups xmm15, [rcx + 240]",
    "jmp qword ptr [rcx + 80]",
    over = sym jump_over,
);
#[cfg(not(target_arch = "x86"))]
unsafe extern "C" fn jump_over(buffer: *const [u64; 32], value: i32) -> ! {
    let mut order = cpp::Record { code: cpp::LONG_JUMP, flags: cpp::NONCONTINUABLE, next: null_mut(), address: 0, count: 1, information: [0; 15] };
    order.information[0] = buffer as u64;
    let mut context = [0u128; nt::context::SIZE / 16];
    cpp::RtlUnwindEx((*buffer)[0], (*buffer)[10], &mut order, if value == 0 { 1 } else { value as u64 & 0xffff_ffff }, context.as_mut_ptr(), 0);
    unreachable!()
}
