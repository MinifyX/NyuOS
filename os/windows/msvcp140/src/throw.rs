// SPDX-License-Identifier: GPL-2.0-or-later
//! Ausnahmen werfen und fangen, dazu die Fehlerarten der Ein- und Ausgabe.
use crate::{ios::IosBase, *};
use base::text;
use core::arch::global_asm;

#[bridge::import]
#[link(name = "msvcrt", kind = "raw-dylib")]
extern "C" {
    fn _CxxThrowException(object: *mut u8, description: usize) -> !;
    fn __std_exception_copy(from: *const What, to: *mut What);
    fn __std_exception_destroy(what: *mut What);
    fn __CxxFrameHandler();
}

#[repr(C)]
pub struct What {
    text: *const u8,
    owned: bool,
}
/// `std::error_code`: Nummer und wer sie versteht
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Code {
    pub value: i32,
    pub category: *const Category,
}
/// Alles, was hier geworfen wird: `std::exception`, dahinter bei manchen eine Fehlernummer
#[repr(C)]
pub struct Thrown {
    table: usize,
    what: What,
    code: Code,
}

/// Die Namen nennen die Größe mit 64 Bit, mit 32 Bit ist es die Hälfte.
const CODE: usize = core::mem::offset_of!(Thrown, code);
unsafe fn copy(this: *mut Thrown, from: *const Thrown) {
    (*this).table = (*from).table;
    __std_exception_copy(&raw const (*from).what, &raw mut (*this).what);
}
pub unsafe extern "system" fn copy24(this: *mut u8, from: *const u8) -> *mut u8 {
    copy(this.cast(), from.cast());
    this
}
pub unsafe extern "system" fn copy32(this: *mut u8, from: *const u8) -> *mut u8 {
    copy(this.cast(), from.cast());
    this.add(CODE).copy_from_nonoverlapping(from.add(CODE), size_of::<usize>());
    this
}
pub unsafe extern "system" fn copy40(this: *mut u8, from: *const u8) -> *mut u8 {
    copy(this.cast(), from.cast());
    this.add(CODE).copy_from_nonoverlapping(from.add(CODE), size_of::<Code>());
    this
}
pub unsafe extern "system" fn destroy(this: *mut u8) {
    __std_exception_destroy(this.add(size_of::<usize>()).cast());
}
pub unsafe extern "system" fn delete(this: *mut u8, flags: u32) -> *mut u8 {
    destroy(this);
    if flags & 1 != 0 {
        free(this);
    }
    this
}
pub unsafe extern "system" fn what(this: *const u8) -> *const u8 {
    let text = (*this.cast::<Thrown>()).what.text;
    if text.is_null() { c"Unknown exception".as_ptr().cast() } else { text }
}

/// Der Text wird kopiert, wenn er `owned` ist.
unsafe fn raise(table: usize, description: usize, text: *const u8, owned: bool, code: Code) -> ! {
    let mut object = Thrown { table, what: What { text: null_mut(), owned: false }, code };
    __std_exception_copy(&What { text, owned }, &mut object.what);
    _CxxThrowException((&raw mut object).cast(), description)
}
const NO_CODE: Code = Code { value: 0, category: null_mut() };

macro_rules! simple {
    ($($name:ident $table:ident $throw:ident $text:literal,)*) => { $(
        pub unsafe fn $name() -> ! {
            raise(place::$table(), place::$throw(), $text.as_ptr().cast(), false, NO_CODE)
        }
    )* };
}
simple! {
    bad_alloc vt_bad_alloc throw_bad_alloc c"bad allocation",
    bad_function_call vt_bad_function_call throw_bad_function_call c"bad function call",
}
//= ?_Xbad_alloc@std@@YAXXZ
//= 2010: ?_Nomemory@std@@YAXXZ
//= 2010: ?_Xmem@tr1@std@@YAXXZ
pub unsafe extern "C" fn x_bad_alloc() -> ! {
    bad_alloc()
}
//= ?_Xbad_function_call@std@@YAXXZ
pub unsafe extern "C" fn x_bad_function_call() -> ! {
    bad_function_call()
}
//= ?_Xinvalid_argument@std@@YAXPEBD@Z
pub unsafe extern "C" fn invalid_argument(text: *const u8) -> ! {
    raise(place::vt_invalid_argument(), place::throw_invalid_argument(), text, true, NO_CODE)
}
//= ?_Xlength_error@std@@YAXPEBD@Z
pub unsafe extern "C" fn length_error(text: *const u8) -> ! {
    raise(place::vt_length_error(), place::throw_length_error(), text, true, NO_CODE)
}
//= ?_Xout_of_range@std@@YAXPEBD@Z
pub unsafe extern "C" fn out_of_range(text: *const u8) -> ! {
    raise(place::vt_out_of_range(), place::throw_out_of_range(), text, true, NO_CODE)
}
//= ?_Xoverflow_error@std@@YAXPEBD@Z
pub unsafe extern "C" fn overflow_error(text: *const u8) -> ! {
    raise(place::vt_overflow_error(), place::throw_overflow_error(), text, true, NO_CODE)
}
//= ?_Xruntime_error@std@@YAXPEBD@Z
pub unsafe extern "C" fn runtime_error(text: *const u8) -> ! {
    raise(place::vt_runtime_error(), place::throw_runtime_error(), text, true, NO_CODE)
}

const REGEX: [&core::ffi::CStr; 14] = [
    c"regex_error(error_collate): The expression contained an invalid collating element name.",
    c"regex_error(error_ctype): The expression contained an invalid character class name.",
    c"regex_error(error_escape): The expression contained an invalid escaped character, or a trailing escape.",
    c"regex_error(error_backref): The expression contained an invalid back reference.",
    c"regex_error(error_brack): The expression contained mismatched [ and ].",
    c"regex_error(error_paren): The expression contained mismatched ( and ).",
    c"regex_error(error_brace): The expression contained mismatched { and }.",
    #[cfg(old)]
    c"regex_error(error_badbrace): The expression contained an invalid range in a { expression }.",
    #[cfg(not(old))]
    c"regex_error(error_badbrace): The expression contained an invalid range in a {} expression.",
    c"regex_error(error_range): The expression contained an invalid character range, such as [b-a] in most encodings.",
    c"regex_error(error_space): There was insufficient memory to convert the expression into a finite state machine.",
    c"regex_error(error_badrepeat): One of *?+{ was not preceded by a valid regular expression.",
    c"regex_error(error_complexity): The complexity of an attempted match against a regular expression exceeded a pre-set level.",
    c"regex_error(error_stack): There was insufficient memory to determine whether the regular expression could match the specified character sequence.",
    c"regex_error(error_parse)",
];
//= ?_Xregex_error@std@@YAXW4error_type@regex_constants@1@@Z
pub unsafe extern "C" fn regex_error(kind: i32) -> ! {
    let text = match kind {
        14 => c"regex_error(error_syntax)",
        kind => usize::try_from(kind).ok().and_then(|at| REGEX.get(at)).copied().unwrap_or(c"regex_error"),
    };
    raise(place::vt_regex_error(), place::throw_regex_error(), text.as_ptr().cast(), true, Code { value: kind, ..NO_CODE })
}

/// Fehlernummern der C-Bibliothek und ihre Texte
const ERRORS: [(i32, &core::ffi::CStr); if cfg!(old) { 78 } else { 79 }] = [
    #[cfg(not(old))]
    (0, c"success"),
    (1, c"operation not permitted"),
    (2, c"no such file or directory"),
    (3, c"no such process"),
    (4, c"interrupted"),
    (5, c"io error"),
    (6, c"no such device or address"),
    (7, c"argument list too long"),
    (8, c"executable format error"),
    (9, c"bad file descriptor"),
    (10, c"no child process"),
    (11, c"resource unavailable try again"),
    (12, c"not enough memory"),
    (13, c"permission denied"),
    (14, c"bad address"),
    (16, c"device or resource busy"),
    (17, c"file exists"),
    (18, c"cross device link"),
    (19, c"no such device"),
    (20, c"not a directory"),
    (21, c"is a directory"),
    (22, c"invalid argument"),
    (23, c"too many files open in system"),
    (24, c"too many files open"),
    (25, c"inappropriate io control operation"),
    (27, c"file too large"),
    (28, c"no space on device"),
    (29, c"invalid seek"),
    (30, c"read only file system"),
    (31, c"too many links"),
    (32, c"broken pipe"),
    (33, c"argument out of domain"),
    (34, c"result out of range"),
    (36, c"resource deadlock would occur"),
    (38, c"filename too long"),
    (39, c"no lock available"),
    (40, c"function not supported"),
    (41, c"directory not empty"),
    (42, c"illegal byte sequence"),
    (100, c"address in use"),
    (101, c"address not available"),
    (102, c"address family not supported"),
    (103, c"connection already in progress"),
    (104, c"bad message"),
    (105, c"operation canceled"),
    (106, c"connection aborted"),
    (107, c"connection refused"),
    (108, c"connection reset"),
    (109, c"destination address required"),
    (110, c"host unreachable"),
    (111, c"identifier removed"),
    (112, c"operation in progress"),
    (113, c"already connected"),
    (114, c"too many symbolic link levels"),
    (115, c"message size"),
    (116, c"network down"),
    (117, c"network reset"),
    (118, c"network unreachable"),
    (119, c"no buffer space"),
    (120, c"no message available"),
    (121, c"no link"),
    (122, c"no message"),
    (123, c"no protocol option"),
    (124, c"no stream resources"),
    (125, c"not a stream"),
    (126, c"not connected"),
    (127, c"state not recoverable"),
    (128, c"not a socket"),
    (129, c"not supported"),
    (130, c"operation not supported"),
    (132, c"value too large"),
    (133, c"owner dead"),
    (134, c"protocol error"),
    (135, c"protocol not supported"),
    (136, c"wrong protocol type"),
    (137, c"stream timeout"),
    (138, c"timed out"),
    (139, c"text file busy"),
    (140, c"operation would block"),
];
#[cfg(not(old))]
const UNKNOWN: *const u8 = c"unknown error".as_ptr().cast();
#[cfg(old)]
const UNKNOWN: *const u8 = core::ptr::null();
//= ?_Syserror_map@std@@YAPEBDH@Z
pub extern "C" fn error_text(error: i32) -> *const u8 {
    ERRORS.iter().find(|known| known.0 == error).map_or(UNKNOWN, |known| known.1.as_ptr().cast())
}

/// `std::error_category`. Gleiche Arten haben in verschiedenen Modulen dieselbe Nummer.
#[repr(C)]
pub struct Category {
    table: usize,
    number: usize,
}
unsafe impl Sync for Category {}
/// Vor Visual C++ 2015 hatten sie keine Nummer, und nur dieselbe war gleich.
unsafe fn alike(one: *const Category, other: *const Category) -> bool {
    if cfg!(old) { one == other } else { (*one).number == (*other).number }
}
const GENERIC: usize = 3;
const STREAMS: usize = 5;
#[cfg(any(not(old), v2010))]
const SYSTEM: usize = 7;
unsafe fn category(number: usize) -> *const Category {
    static mut CATEGORIES: [Category; 3] = [const { Category { table: 0, number: 0 } }; 3];
    let (at, table) = match number {
        GENERIC => (0, place::vt_generic()),
        STREAMS => (1, place::vt_streams()),
        #[cfg(any(not(old), v2010))]
        _ => (2, place::vt_system()),
        #[cfg(all(old, not(v2010)))]
        _ => abort(),
    };
    let place = &raw mut CATEGORIES[at];
    place.write(Category { table, number });
    place
}
// Danach sind die Arten Variablen in den Programmen.
//= 2010: ?generic_category@std@@YAAEBVerror_category@1@XZ
#[cfg(v2010)]
pub unsafe extern "C" fn generic_category() -> *const Category {
    category(GENERIC)
}
//= 2010: ?iostream_category@std@@YAAEBVerror_category@1@XZ
#[cfg(v2010)]
pub unsafe extern "C" fn stream_category() -> *const Category {
    category(STREAMS)
}
//= 2010: ?system_category@std@@YAAEBVerror_category@1@XZ
#[cfg(v2010)]
pub unsafe extern "C" fn system_category() -> *const Category {
    category(SYSTEM)
}
/// Die Arten leben immer.
pub extern "system" fn keep(this: *mut u8, _flags: u32) -> *mut u8 {
    this
}
pub extern "system" fn generic_name(_this: *const Category) -> *const u8 {
    c"generic".as_ptr().cast()
}
#[cfg(any(not(old), v2010))]
pub extern "system" fn system_name(_this: *const Category) -> *const u8 {
    c"system".as_ptr().cast()
}
pub extern "system" fn stream_name(_this: *const Category) -> *const u8 {
    c"iostream".as_ptr().cast()
}
const LONGEST: usize = 256;
/// Beschreibung der Nummer. `buffer` braucht, was erst zusammengesetzt wird.
#[cfg_attr(old, allow(unused_variables))]
unsafe fn message(category: *const Category, value: i32, buffer: &mut [u8; LONGEST]) -> &[u8] {
    match (*category).number {
        STREAMS if value == 1 => return b"iostream stream error",
        #[cfg(not(old))]
        SYSTEM => return match helpers::windows_message(value as u32, buffer.as_mut_ptr(), LONGEST as u32) {
            0 => b"unknown error",
            count => &buffer[..count as usize],
        },
        _ => {}
    }
    let text = error_text(value);
    if text.is_null() { b"unknown error" } else { text::slice(text) }
}
pub unsafe extern "system" fn category_message(this: *const Category, result: *mut crate::Text<u8>, value: i32) -> *mut crate::Text<u8> {
    result.write(crate::Text::new(message(this, value, &mut [0; LONGEST])));
    result
}
pub unsafe extern "system" fn default_condition(this: *const Category, result: *mut Code, value: i32) -> *mut Code {
    result.write(Code { value, category: this });
    result
}
#[cfg(not(old))]
/// Fehler des Systems, die es auch in der C-Bibliothek gibt, sind dort leichter zu vergleichen.
pub unsafe extern "system" fn system_condition(this: *const Category, result: *mut Code, value: i32) -> *mut Code {
    result.write(match helpers::errno_of(value) {
        0 => Code { value, category: this },
        errno => Code { value: errno, category: category(GENERIC) },
    });
    result
}
/// In der Tabelle stehen überladene Methoden in umgekehrter Reihenfolge: zuerst die mit `error_code`.
pub unsafe extern "system" fn equivalent(this: *const Category, code: *const Code, value: i32) -> bool {
    alike(this, (*code).category) && (*code).value == value
}
pub unsafe extern "system" fn equivalent_code(this: *const Category, value: i32, condition: *const Code) -> bool {
    let mut own = NO_CODE;
    method::<this_call!(fn(*const Category, *mut Code, i32) -> *mut Code)>(this.cast(), 3)(this, &mut own, value);
    alike(own.category, (*condition).category) && (*condition).value == own.value
}

/// `text: Beschreibung der Nummer`
unsafe fn with_code(table: usize, description: usize, text: &[u8], code: Code) -> ! {
    let (mut buffer, mut place) = ([0; 2 * LONGEST], [0; LONGEST]);
    let parts = [text, if text.is_empty() { b"" } else { b": " }, message(code.category, code.value, &mut place)];
    let mut used = 0;
    for part in parts {
        let count = part.len().min(buffer.len() - 1 - used);
        buffer[used..][..count].copy_from_slice(&part[..count]);
        used += count;
    }
    raise(table, description, buffer.as_ptr(), true, code)
}
//= ?_Throw_C_error@std@@YAXH@Z
pub unsafe extern "C" fn c_error(kind: i32) -> ! {
    // Nummern der Thread-Funktionen: Speicher, Zeit abgelaufen, belegt, Fehler
    #[cfg(old)]
    cpp_error(match kind {
        1 | 2 => 6,
        3 => 0,
        4 => 1,
        _ => abort(),
    });
    #[cfg(not(old))]
    system_error(match kind {
        1 | 4 => 11,
        2 => 138,
        3 => 16,
        _ => abort(),
    }, b"")
}
//= ?_Throw_Cpp_error@std@@YAXH@Z
pub unsafe extern "C" fn cpp_error(kind: i32) -> ! {
    const KINDS: [(i32, &[u8]); 7] = [
        (36, b"device or resource busy"), (22, b"invalid argument"), (3, b"no such process"), (12, b"not enough memory"),
        (1, b"operation not permitted"), (36, b"resource deadlock would occur"), (11, b"resource unavailable try again"),
    ];
    match usize::try_from(kind).ok().and_then(|at| KINDS.get(at)) {
        Some(&(value, text)) => system_error(if kind == 0 { 16 } else { value }, text),
        None => abort(),
    }
}
unsafe fn system_error(value: i32, text: &[u8]) -> ! {
    with_code(place::vt_system_error(), place::throw_system_error(), text, Code { value, category: category(GENERIC) })
}
#[cfg(not(old))]
pub unsafe fn windows_error(error: u32) -> ! {
    with_code(place::vt_system_error(), place::throw_system_error(), b"", Code { value: error as i32, category: category(SYSTEM) })
}
pub unsafe fn failure(text: &[u8]) -> ! {
    with_code(place::vt_failure(), place::throw_failure(), text, Code { value: 1, category: category(STREAMS) })
}
pub fn future_text(code: i32) -> Option<&'static core::ffi::CStr> {
    Some(match code {
        1 => c"broken promise",
        2 => c"future already retrieved",
        3 => c"promise already satisfied",
        4 => c"no state",
        _ => return None,
    })
}
//= ?_Throw_future_error@std@@YAXAEBVerror_code@1@@Z
pub unsafe extern "C" fn future_error(code: *const Code) -> ! {
    let text = future_text((*code).value).unwrap_or(c"unknown error");
    raise(place::vt_future_error(), place::throw_future_error(), text.as_ptr().cast(), true, *code)
}

/// `throw;`
pub unsafe fn again() -> ! {
    _CxxThrowException(null_mut(), 0)
}

// `try { run(value); } catch (...) { caught(value); }`, übersetzt wie von Microsofts Compiler. Rust kann das nicht
// selbst, weil es Ausnahmen in dieser Form nicht kennt.
#[cfg(target_arch = "x86")]
global_asm!(
    ".globl _cxx_try",
    "_cxx_try:",
    "push ebp",
    "mov ebp, esp",
    "push -1", // wo in der Funktion wir sind
    "mov eax, offset _cxx_try_handler",
    "push eax",
    "push dword ptr fs:[0]",
    "push ecx", // Platz für den Stapel
    "push ebx",
    "push esi",
    "push edi",
    "mov [ebp - 0x10], esp",
    "lea eax, [ebp - 0xc]",
    "mov fs:[0], eax",
    "mov dword ptr [ebp - 4], 0",
    "push dword ptr [ebp + 12]",
    "call dword ptr [ebp + 8]",
    "add esp, 4",
    "mov eax, 1",
    "cxx_try_end:",
    "mov dword ptr [ebp - 4], -1",
    "mov ecx, [ebp - 0xc]",
    "mov fs:[0], ecx",
    "pop edi",
    "pop esi",
    "pop ebx",
    "mov esp, ebp",
    "pop ebp",
    "ret",
    "cxx_try_after:",
    "xor eax, eax",
    "jmp cxx_try_end",
    // Der `catch`-Block behält ebp und liefert, wo es weitergeht.
    "cxx_try_catch:",
    "push dword ptr [ebp + 12]",
    "call dword ptr [ebp + 16]",
    "add esp, 4",
    "mov eax, offset cxx_try_after",
    "ret",
    "_cxx_try_handler:",
    "mov eax, offset cxx_try_info",
    "jmp {handler}",
    ".def _cxx_try_handler; .scl 3; .type 32; .endef",
    ".safeseh _cxx_try_handler",
    ".pushsection .rdata,\"dr\"",
    ".balign 4",
    // Fängt alles
    "cxx_try_info: .long 0x19930522, 2, cxx_try_unwind, 1, cxx_try_blocks, 0, 0, 0, 1",
    "cxx_try_unwind: .long -1, 0, -1, 0",
    "cxx_try_blocks: .long 0, 0, 1, 1, cxx_try_catches",
    "cxx_try_catches: .long 0x40, 0, 0, cxx_try_catch",
    // Ohne diese Tabelle gälte der Behandler nicht.
    ".globl __load_config_used",
    "__load_config_used:",
    ".long 0x48",
    ".fill 15, 4, 0",
    ".long ___safe_se_handler_table, ___safe_se_handler_count",
    ".popsection",
    handler = sym __CxxFrameHandler,
);
#[cfg(not(target_arch = "x86"))]
global_asm!(
    ".globl cxx_try",
    ".seh_proc cxx_try",
    "cxx_try:",
    "sub rsp, 0x48",
    ".seh_stackalloc 0x48",
    ".seh_handler {handler}, @unwind, @except",
    ".seh_endprologue",
    "mov qword ptr [rsp + 0x30], -2", // Hilfsvariable des Behandlers
    "mov [rsp + 0x38], rdx",
    "mov [rsp + 0x40], r8",
    "mov rax, rcx",
    "mov rcx, rdx",
    "cxx_try_begin:",
    "call rax",
    "nop",
    "cxx_try_end:",
    "mov eax, 1",
    "add rsp, 0x48",
    "ret",
    "cxx_try_after:",
    "xor eax, eax",
    "add rsp, 0x48",
    "ret",
    ".seh_handlerdata",
    ".long cxx_try_info@IMGREL",
    ".text",
    ".seh_endproc",
    // Der `catch`-Block bekommt in rdx den Rahmen von oben.
    ".seh_proc cxx_try_catch",
    "cxx_try_catch:",
    "mov [rsp + 0x10], rdx",
    "sub rsp, 0x28",
    ".seh_stackalloc 0x28",
    ".seh_handler {handler}, @unwind, @except",
    ".seh_endprologue",
    "mov rcx, [rdx + 0x38]",
    "call [rdx + 0x40]",
    "nop",
    "lea rax, [rip + cxx_try_after]",
    "add rsp, 0x28",
    "ret",
    ".seh_handlerdata",
    ".long cxx_try_info@IMGREL",
    ".text",
    ".seh_endproc",
    ".pushsection .rdata,\"dr\"",
    ".balign 4",
    "cxx_try_info: .long 0x19930522, 2, cxx_try_unwind@IMGREL, 1, cxx_try_blocks@IMGREL, 4, cxx_try_places@IMGREL, 0x30, 0, 1",
    "cxx_try_unwind: .long -1, 0, -1, 0",
    "cxx_try_blocks: .long 0, 0, 1, 1, cxx_try_catches@IMGREL",
    // Fängt alles, 0x38: wo der `catch`-Block den Rahmen von oben ablegt
    "cxx_try_catches: .long 0x40, 0, 0, cxx_try_catch@IMGREL, 0x38",
    "cxx_try_places: .long cxx_try@IMGREL, -1, cxx_try_begin@IMGREL, 0, cxx_try_end@IMGREL, -1, cxx_try_catch@IMGREL, 1",
    ".popsection",
    handler = sym __CxxFrameHandler,
);
extern "C" {
    fn cxx_try(run: unsafe extern "C" fn(*mut u8), value: *mut u8, caught: unsafe extern "C" fn(*mut u8)) -> bool;
}
/// Führt `work` aus. Wirft es etwas, läuft `caught`, und das Ergebnis ist `None`.
pub unsafe fn catch<R>(work: impl FnOnce() -> R, caught: impl FnOnce()) -> Option<R> {
    struct Both<W, C, R>(Option<W>, Option<C>, Option<R>);
    unsafe extern "C" fn run<W: FnOnce() -> R, C, R>(both: *mut u8) {
        let both = &mut *both.cast::<Both<W, C, R>>();
        let work = both.0.take().unwrap();
        both.2 = Some(work());
    }
    unsafe extern "C" fn handle<W, C: FnOnce(), R>(both: *mut u8) {
        let caught = (*both.cast::<Both<W, C, R>>()).1.take().unwrap();
        caught();
    }
    fn functions<W: FnOnce() -> R, C: FnOnce(), R>(_: &Both<W, C, R>) -> (unsafe extern "C" fn(*mut u8), unsafe extern "C" fn(*mut u8)) {
        (run::<W, C, R>, handle::<W, C, R>)
    }
    let mut both = Both(Some(work), Some(caught), None);
    let (run, handle) = functions(&both);
    cxx_try(run, (&raw mut both).cast(), handle);
    both.2
}
/// Fängt, was bei der Ein- und Ausgabe geworfen wird, und merkt sich `badbit`. Will das Programm bei `badbit` eine
/// Ausnahme, fliegt sie weiter. `buffer` ist dann nicht mehr gesperrt.
pub unsafe fn guard<R>(ios: *mut IosBase, buffer: *mut u8, work: impl FnOnce() -> R) -> Option<R> {
    catch(work, || {
        (*ios).state |= ios::BAD;
        if (*ios).except & ios::BAD != 0 {
            if !buffer.is_null() {
                buf::unlock(buffer);
            }
            again()
        }
    })
}
