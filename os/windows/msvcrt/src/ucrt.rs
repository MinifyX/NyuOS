// SPDX-License-Identifier: GPL-2.0-or-later
//! Was neuere Programme anders nennen: Start und Ende über die `ucrtbase`, Hilfen des
//! Compilers aus der `vcruntime140`.
use crate::*;
use alloc::vec::Vec;
use base::text;
use core::{ptr::{null, null_mut}, sync::atomic::{AtomicPtr, AtomicUsize, Ordering::*}};
use start::Work;

/// Zeiger auf die festen Variablen der Bibliothek
macro_rules! places {
    ($($name:ident $variable:path: $kind:ty;)*) => { $(
        #[bridge::export]
        pub extern "C" fn $name() -> *mut $kind {
            &raw mut $variable
        }
    )* };
}
places! {
    __p___argc start::__argc: i32;
    __p___argv start::__argv: *mut *mut u8;
    __p___wargv start::__wargv: *mut *mut u16;
    __p__environ start::_environ: *mut *mut u8;
    __p__wenviron start::_wenviron: *mut *mut u16;
    __p__acmdln start::_acmdln: *mut u8;
    __p__wcmdln start::_wcmdln: *mut u16;
    __p__pgmptr start::_pgmptr: *mut u8;
    __p__wpgmptr start::_wpgmptr: *mut u16;
    __p__fmode start::_fmode: i32;
    __p__commode start::_commode: i32;
    __p___initenv start::__initenv: *mut *mut u8;
    __p___winitenv start::__winitenv: *mut *mut u16;
}
#[bridge::export]
pub unsafe extern "C" fn _configure_narrow_argv(_mode: i32) -> i32 {
    ABORT.store(2, Relaxed);
    start::arguments();
    0
}
#[bridge::export]
pub unsafe extern "C" fn _configure_wide_argv(_mode: i32) -> i32 {
    ABORT.store(2, Relaxed);
    start::arguments();
    0
}
#[bridge::export]
pub extern "C" fn _initialize_narrow_environment() -> i32 {
    0 // schon beim Laden erledigt
}
#[bridge::export]
pub extern "C" fn _initialize_wide_environment() -> i32 {
    0
}
#[bridge::export]
pub unsafe extern "C" fn _get_initial_narrow_environment() -> *mut *mut u8 {
    start::__initenv
}
#[bridge::export]
pub unsafe extern "C" fn _get_initial_wide_environment() -> *mut *mut u16 {
    start::__winitenv
}
#[bridge::export]
pub unsafe extern "C" fn _get_narrow_winmain_command_line() -> *const u8 {
    skip_program(start::_acmdln)
}
#[bridge::export]
pub unsafe extern "C" fn _get_wide_winmain_command_line() -> *const u16 {
    skip_program(start::_wcmdln)
}
/// `WinMain` bekommt die Befehlszeile ohne den Namen des Programms.
unsafe fn skip_program<T: Copy + Into<u32>>(line: *const T) -> *const T {
    let (mut at, mut quoted) = (line, false);
    loop {
        let c: u32 = at.read().into();
        if c == 0 || c <= 32 && !quoted {
            break;
        }
        quoted ^= c == 34;
        at = at.add(1);
    }
    while (1..=32).contains(&at.read().into()) {
        at = at.add(1);
    }
    at
}
#[bridge::export]
pub extern "C" fn _set_app_type(_kind: i32) {}
#[bridge::export]
pub extern "C" fn _query_app_type() -> i32 {
    1
}
#[bridge::export]
pub unsafe extern "C" fn _set_fmode(mode: i32) -> i32 {
    start::_fmode = mode;
    0
}
#[bridge::export]
pub unsafe extern "C" fn _get_fmode(mode: *mut i32) -> i32 {
    mode.write(start::_fmode);
    0
}
/// Merkt sich eine Einstellung und liefert die alte. `_set_error_mode` bewirkt bei uns nichts, Fehler stehen immer in der Ausgabe.
macro_rules! settings {
    ($($set:ident $get:ident;)*) => { $(
        #[bridge::export]
        pub extern "C" fn $set(value: usize) -> usize {
            static VALUE: AtomicUsize = AtomicUsize::new(0);
            VALUE.swap(value, AcqRel)
        }
        #[bridge::export]
        pub extern "C" fn $get() -> usize {
            let old = $set(0);
            $set(old);
            old
        }
    )* };
}
settings! {
    _set_invalid_parameter_handler _get_invalid_parameter_handler;
    _set_purecall_handler _get_purecall_handler;
    _set_error_mode _get_error_mode;
}
#[bridge::export]
pub extern "C" fn _set_thread_local_invalid_parameter_handler(handler: usize) -> usize {
    core::mem::replace(&mut own().wrong, handler)
}
#[bridge::export]
pub extern "C" fn _get_thread_local_invalid_parameter_handler() -> usize {
    own().wrong
}
/// Fragt auch `malloc` den Aufrufer, bevor es aufgibt?
static NEW_MODE: AtomicUsize = AtomicUsize::new(0);
#[bridge::export]
pub extern "C" fn _set_new_mode(mode: i32) -> i32 {
    if !matches!(mode, 0 | 1) {
        _invalid_parameter_noinfo();
        return -1;
    }
    NEW_MODE.swap(mode as usize, AcqRel) as i32
}
#[bridge::export]
pub extern "C" fn _query_new_mode() -> i32 {
    NEW_MODE.load(Acquire) as i32
}
/// Lohnt sich ein neuer Versuch, nachdem für `malloc` kein Speicher mehr da war?
pub unsafe fn finds_memory(size: usize) -> bool {
    _query_new_mode() != 0 && _callnewh(size) != 0
}
/// Wer noch Speicher auftreiben könnte, wenn er ausgeht
static NEW_HANDLER: AtomicUsize = AtomicUsize::new(0);
#[bridge::export]
pub extern "C" fn _set_new_handler(handler: usize) -> usize {
    NEW_HANDLER.swap(handler, AcqRel)
}
#[bridge::export]
pub extern "C" fn _query_new_handler() -> usize {
    NEW_HANDLER.load(Acquire)
}
/// Liefert 1, wenn es sich lohnt, es noch einmal zu versuchen.
#[bridge::export]
pub unsafe extern "C" fn _callnewh(size: usize) -> i32 {
    match _query_new_handler() {
        0 => 0,
        handler => (core::mem::transmute::<usize, extern "C" fn(usize) -> i32>(handler)(size) != 0).into(),
    }
}
#[bridge::export]
pub extern "C" fn _configthreadlocale(_kind: i32) -> i32 {
    2 // eine Einstellung für alle Threads
}
#[bridge::export]
pub extern "C" fn _set_abort_behavior(flags: u32, mask: u32) -> u32 {
    let old = ABORT.load(Relaxed);
    ABORT.store(old & !mask | flags & mask, Relaxed);
    old
}
/// Was `abort` tut. Ältere Laufzeiten kennen nur die Meldung und den Endcode 3.
pub static ABORT: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
#[bridge::export]
pub extern "C" fn __acrt_iob_func(number: u32) -> *mut file::File {
    if number < 3 { unsafe { file::__iob_func().add(number as usize) } } else { null_mut() }
}

// Aufräumer am Ende

#[repr(C)]
pub struct Table {
    first: *mut Option<Work>,
    last: *mut Option<Work>,
    end: *mut Option<Work>,
}
#[bridge::export]
pub unsafe extern "C" fn _initialize_onexit_table(table: *mut Table) -> i32 {
    if table.is_null() {
        return -1;
    }
    table.write(Table { first: null_mut(), last: null_mut(), end: null_mut() });
    0
}
static TABLES: client::Mutex<()> = client::Mutex::new(());
#[bridge::export]
pub unsafe extern "C" fn _register_onexit_function(table: *mut Table, work: Option<Work>) -> i32 {
    let _guard = TABLES.lock();
    let table = &mut *table;
    if table.last == table.end {
        let used = table.last.offset_from(table.first) as usize;
        let room = (2 * used).max(32);
        let new = memory::realloc(table.first.cast(), 8 * room).cast::<Option<Work>>();
        if new.is_null() {
            return -1;
        }
        *table = Table { first: new, last: new.add(used), end: new.add(room) };
    }
    table.last.write(work);
    table.last = table.last.add(1);
    0
}
#[bridge::export]
pub unsafe extern "C" fn _execute_onexit_table(table: *mut Table) -> i32 {
    loop {
        let work = {
            let _guard = TABLES.lock();
            let table = &mut *table;
            if table.first == table.last {
                memory::free(table.first.cast());
                _initialize_onexit_table(table);
                return 0;
            }
            table.last = table.last.sub(1);
            table.last.read()
        };
        if let Some(work) = work {
            work();
        }
    }
}
#[bridge::export]
pub extern "C" fn _crt_atexit(work: Work) -> i32 {
    start::atexit(work)
}
static QUICK: client::Mutex<Vec<Work>> = client::Mutex::new(Vec::new());
#[bridge::export]
pub extern "C" fn _crt_at_quick_exit(work: Work) -> i32 {
    QUICK.lock().push(work);
    0
}
#[bridge::export]
pub unsafe extern "C" fn quick_exit(code: i32) -> ! {
    loop {
        let Some(work) = QUICK.lock().pop() else { break };
        work();
    }
    start::_exit(code)
}
#[bridge::export]
pub extern "C" fn _register_thread_local_exe_atexit_callback(callback: usize) {
    LAST_THREAD.store(callback, Release);
}
/// Räumt am Ende die `thread_local` des Threads auf, der das Programm beendet.
static LAST_THREAD: AtomicUsize = AtomicUsize::new(0);
pub unsafe fn clean_last_thread() {
    let callback = LAST_THREAD.swap(0, AcqRel);
    if callback != 0 {
        // Wie beim Ende eines Prozesses: kein Modul, DLL_PROCESS_DETACH
        core::mem::transmute::<usize, unsafe extern "system" fn(usize, u32, usize)>(callback)(0, 0, 0);
    }
}
/// Dasselbe für ältere DLLs. Sie verwalten ihre Tabelle selbst.
#[bridge::export]
pub unsafe extern "C" fn __dllonexit(work: Option<Work>, first: *mut *mut Option<Work>, end: *mut *mut Option<Work>)
    -> Option<Work> {
    let _guard = TABLES.lock();
    let used = (*end).offset_from(*first) as usize;
    let new = memory::realloc((*first).cast(), 8 * (used + 1)).cast::<Option<Work>>();
    if new.is_null() {
        return None;
    }
    new.add(used).write(work);
    *first = new;
    *end = new.add(used + 1);
    work
}
#[bridge::export]
pub extern "C" fn _invalid_parameter_noinfo() {
    set_errno(code::EINVAL);
    unsafe { tell_wrong() };
}
/// Ruft, wer sich für falsche Angaben gemeldet hat, erst für diesen Thread, dann für alle. Ohne jemanden geht es weiter, Windows beendet das Programm.
unsafe fn tell_wrong() {
    let handler = match own().wrong {
        0 => _get_invalid_parameter_handler(),
        handler => handler,
    };
    if handler != 0 {
        core::mem::transmute::<usize, unsafe extern "C" fn(usize, usize, usize, u32, usize)>(handler)(0, 0, 0, 0, 0);
    }
}
#[bridge::export]
pub extern "C" fn _invalid_parameter_noinfo_noreturn() -> ! {
    unsafe {
        tell_wrong();
        start::_exit(0xc000_0417_u32 as i32)
    }
}
#[bridge::export]
pub extern "C" fn _invoke_watson(_what: u64, _where: u64, _file: u64, _line: u32, _: usize) -> ! {
    _invalid_parameter_noinfo_noreturn()
}
#[bridge::export]
pub unsafe extern "C" fn _wassert(condition: *const u16, file: *const u16, line: u32) -> ! {
    let narrow = |text| text::utf8(text::from_utf16(text::slice(text))).chain([0]).collect::<Vec<u8>>();
    start::_assert(narrow(condition).as_ptr(), narrow(file).as_ptr(), line)
}

// Threads

type Entry = unsafe extern "C" fn(usize);
#[bridge::export]
pub unsafe extern "C" fn _beginthreadex(security: u64, stack: u32, entry: usize, argument: usize, flags: u32,
    id: *mut u32) -> u64 {
    let handle = CreateThread(security, stack as usize, entry, argument, flags, id);
    if handle == 0 {
        set_system_error();
    }
    handle
}
#[bridge::export]
pub unsafe extern "C" fn _endthreadex(code: u32) -> ! {
    ExitThread(code)
}
unsafe extern "system" fn run_thread(start: *mut (Entry, usize, u64)) -> u32 {
    let (entry, argument, handle) = *alloc::boxed::Box::from_raw(start);
    own().thread = handle;
    entry(argument);
    _endthread()
}
const SUSPENDED: u32 = 4;
#[bridge::export]
pub unsafe extern "C" fn _beginthread(entry: Entry, stack: u32, argument: usize) -> u64 {
    let start = alloc::boxed::Box::into_raw(alloc::boxed::Box::new((entry, argument, 0)));
    // Er wartet, bis er sein Handle kennt. Wie dokumentiert schließt er es am Ende selbst, der Aufrufer darf es nicht.
    let handle = CreateThread(0, stack as usize, run_thread as *const () as usize, start as usize, SUSPENDED, null_mut());
    if handle == 0 {
        set_system_error();
        drop(alloc::boxed::Box::from_raw(start));
        return u64::MAX;
    }
    (*start).2 = handle;
    ResumeThread(handle);
    handle
}
#[bridge::export]
pub unsafe extern "C" fn _endthread() -> ! {
    let handle = core::mem::take(&mut own().thread);
    if handle != 0 {
        CloseHandle(handle);
    }
    ExitThread(0)
}
#[bridge::export]
pub unsafe extern "C" fn _getpid() -> i32 {
    GetCurrentProcessId() as i32
}
#[bridge::export]
pub unsafe extern "C" fn system(command: *const u8) -> i32 {
    match command.is_null() {
        true => old::_wsystem(null()),
        false => old::_wsystem(file::wide(command).into_iter().chain([0]).collect::<Vec<_>>().as_ptr()),
    }
}

// `new` und `delete`

//= ??2@YAPEAX_K@Z
pub unsafe extern "C" fn new(size: usize) -> *mut u8 {
    throw::allocate(size)
}
//= ??_U@YAPEAX_K@Z
pub unsafe extern "C" fn new_array(size: usize) -> *mut u8 {
    new(size)
}
//= ??3@YAXPEAX@Z
pub unsafe extern "C" fn delete(block: *mut u8) {
    memory::free(block);
}
//= ??_V@YAXPEAX@Z
pub unsafe extern "C" fn delete_array(block: *mut u8) {
    memory::free(block);
}

// `std::exception` und `type_info`

#[repr(C)]
pub struct What {
    pub text: *mut u8,
    pub owned: bool,
}
#[bridge::export]
pub unsafe extern "C" fn __std_exception_copy(from: *const What, to: *mut What) {
    let from = &*from;
    let owned = from.owned && !from.text.is_null();
    to.write(What { text: if owned { string::_strdup(from.text) } else { from.text }, owned });
}
#[bridge::export]
pub unsafe extern "C" fn __std_exception_destroy(what: *mut What) {
    if (*what).owned {
        memory::free((*what).text);
    }
    what.write(What { text: null_mut(), owned: false });
}
#[bridge::export]
pub unsafe extern "C" fn __std_terminate() -> ! {
    cpp::terminate()
}
/// Der Name fängt mit einem Punkt an, der nicht dazugehört.
const DATA_NAME: usize = size_of::<usize>();
/// Beide zeigen auf den Platz für den lesbaren Namen, der Name selbst steht dahinter.
#[bridge::export]
pub unsafe extern "C" fn __std_type_info_compare(a: *const u8, b: *const u8) -> i32 {
    if a == b { 0 } else { string::strcmp(a.add(DATA_NAME + 1), b.add(DATA_NAME + 1)) }
}
#[bridge::export]
pub unsafe extern "C" fn __std_type_info_hash(data: *const u8) -> usize {
    // FNV-1a, je nach Breite mit anderen Zahlen
    let name = text::slice(data.add(DATA_NAME + 1));
    if size_of::<usize>() == 4 {
        return name.iter().fold(0x811c_9dc5u32, |hash, &c| (hash ^ u32::from(c)).wrapping_mul(0x100_0193)) as usize;
    }
    let hash = name.iter().fold(0xcbf2_9ce4_8422_2325u64, |hash, &c| (hash ^ u64::from(c)).wrapping_mul(0x100_0000_01b3));
    (hash ^ hash >> 32) as usize
}
/// Der lesbare Name. Er entsteht beim ersten Mal und bleibt dann, am Anfang der Daten ist Platz dafür.
#[bridge::export]
pub unsafe extern "C" fn __std_type_info_name(data: *const u8, _list: u64) -> *const u8 {
    let known = &*data.cast::<AtomicPtr<u8>>();
    let name = known.load(Acquire);
    if !name.is_null() {
        return name;
    }
    let Some(text) = names::readable(text::slice(data.add(DATA_NAME))) else { return data.add(DATA_NAME + 1) };
    let name = memory::malloc(text.len() + 1);
    if name.is_null() {
        return data.add(DATA_NAME + 1);
    }
    string::put(name, text.as_bytes(), Some(0));
    match known.compare_exchange(null_mut(), name, AcqRel, Acquire) {
        Ok(_) => name,
        Err(other) => {
            memory::free(name); // ein anderer Thread war schneller
            other
        }
    }
}
#[bridge::export]
pub extern "C" fn __std_type_info_destroy_list(_list: u64) {}
#[bridge::export]
pub extern "C" fn __uncaught_exceptions() -> i32 {
    own().uncaught
}
#[bridge::export]
pub extern "C" fn __uncaught_exception() -> bool {
    own().uncaught > 0
}
#[bridge::export]
pub extern "C" fn __vcrt_InitializeCriticalSectionEx(section: *mut u8, spin: u32, flags: u32) -> i32 {
    unsafe { (ntdll::RtlInitializeCriticalSectionEx(section, spin, flags) == nt::Status::SUCCESS).into() }
}

// `dynamic_cast` und `typeid`. Vor der Tabelle der Methoden steht ein Verweis auf die
// Beschreibung der Klasse, alle Angaben darin sind relativ zum Modul.

unsafe fn load<T: Copy>(address: u64) -> T {
    (address as *const T).read_unaligned()
}
struct Class {
    module: u64,
    /// Anfang des ganzen Objekts
    whole: u64,
    type_info: u64,
    hierarchy: u64,
}
impl Class {
    unsafe fn of(object: u64) -> Class {
        let place = cpp::word(load(cpp::word(load(object)) - size_of::<nt::Word>() as u64));
        let [_, offset, moved, type_info, hierarchy]: [u32; 5] = load(place);
        // Mit 64 Bit steht dahinter noch, wie weit die Beschreibung selbst vom Anfang des Moduls weg ist.
        let module = if cfg!(target_pointer_width = "64") { place - u64::from(load::<u32>(place + 20)) } else { 0 };
        let moved = if moved == 0 { 0 } else { i64::from(load::<i32>(object - u64::from(moved))) };
        Class {
            module,
            whole: (object - u64::from(offset)).wrapping_add_signed(-moved),
            type_info: module + u64::from(type_info),
            hierarchy: module + u64::from(hierarchy),
        }
    }
}
unsafe fn same_type(a: u64, b: u64) -> bool {
    a == b || text::slice((a + cpp::NAME) as *const u8) == text::slice((b + cpp::NAME) as *const u8)
}
#[bridge::export]
pub unsafe extern "C" fn __RTtypeid(object: u64) -> u64 {
    if object == 0 { throw::bad_typeid() } else { Class::of(object).type_info }
}
#[bridge::export]
pub unsafe extern "C" fn __RTCastToVoid(object: u64) -> u64 {
    if object == 0 { 0 } else { Class::of(object).whole }
}
#[bridge::export]
pub unsafe extern "C" fn __RTDynamicCast(object: u64, _offset: i32, from: u64, to: u64, reference: i32) -> u64 {
    if object == 0 {
        return 0;
    }
    let class = Class::of(object);
    let [_, _, count, list]: [u32; 4] = load(class.hierarchy);
    let base = |i: u32| {
        let at = class.module + u64::from(load::<u32>(class.module + u64::from(list) + 4 * u64::from(i)));
        let [type_info, contained, _, _, _, attributes]: [u32; 6] = load(at);
        (class.module + u64::from(type_info), contained, cpp::part_of(class.whole, at), attributes)
    };
    let (mut only, mut several) = (0, false);
    for i in 0..count {
        let (type_info, contained, address, attributes) = base(i);
        if !same_type(type_info, to) {
            continue;
        }
        // Enthält dieser Teil genau das Objekt, von dem wir ausgehen, ist er gemeint.
        let inside = (i + 1..=i + contained).map(base).any(|(t, _, at, hidden)| at == object && hidden & 1 == 0
            && same_type(t, from));
        if inside {
            return address;
        }
        if attributes & 1 == 0 {
            several |= only != 0 && only != address;
            only = address;
        }
    }
    if only != 0 && !several {
        return only;
    }
    if reference != 0 {
        throw::bad_cast();
    }
    0
}

// Speicher

#[bridge::export]
pub unsafe extern "C" fn _recalloc(block: *mut u8, count: usize, size: usize) -> *mut u8 {
    let old = if block.is_null() { 0 } else { memory::_msize(block) };
    let Some(whole) = count.checked_mul(size) else {
        set_errno(code::ENOMEM);
        return null_mut();
    };
    let new = memory::realloc(block, whole);
    if !new.is_null() && whole > old {
        new.add(old).write_bytes(0, whole - old);
    }
    new
}
#[bridge::export]
pub unsafe extern "C" fn _aligned_realloc(block: *mut u8, size: usize, align: usize) -> *mut u8 {
    if block.is_null() {
        return memory::_aligned_malloc(size, align);
    }
    if size == 0 {
        memory::_aligned_free(block);
        return null_mut();
    }
    let new = memory::_aligned_malloc(size, align);
    if !new.is_null() {
        let start = block.cast::<*mut u8>().sub(1).read();
        let old = memory::_msize(start) - block.offset_from(start) as usize;
        core::ptr::copy_nonoverlapping(block, new, old.min(size));
        memory::_aligned_free(block);
    }
    new
}
#[bridge::export]
pub extern "C" fn _get_heap_handle() -> u64 {
    client::heap()
}
#[bridge::export]
pub extern "C" fn _heapmin() -> i32 {
    0
}

// Rechnen und Suchen

#[repr(C)]
pub struct Division<T>(T, T);
#[bridge::export]
pub extern "C" fn div(a: i32, b: i32) -> Division<i32> {
    Division(a / b, a % b)
}
#[bridge::export]
pub extern "C" fn ldiv(a: i32, b: i32) -> Division<i32> {
    Division(a / b, a % b)
}
#[bridge::export]
pub extern "C" fn lldiv(a: nt::FullSigned, b: nt::FullSigned) -> Division<nt::FullSigned> {
    Division(a / b, a % b)
}
#[bridge::export]
pub extern "C" fn llabs(value: nt::FullSigned) -> nt::FullSigned {
    value.wrapping_abs()
}
#[bridge::export]
pub extern "C" fn _abs64(value: nt::FullSigned) -> nt::FullSigned {
    value.wrapping_abs()
}
#[bridge::export]
pub extern "C" fn _byteswap_ushort(value: u16) -> u16 {
    value.swap_bytes()
}
#[bridge::export]
pub extern "C" fn _byteswap_ulong(value: u32) -> u32 {
    value.swap_bytes()
}
#[bridge::export]
pub extern "C" fn _byteswap_uint64(value: nt::Full) -> nt::Full {
    value.swap_bytes()
}
#[bridge::export]
pub extern "C" fn _rotl(value: u32, count: i32) -> u32 {
    value.rotate_left(count as u32 & 31)
}
#[bridge::export]
pub extern "C" fn _rotr(value: u32, count: i32) -> u32 {
    value.rotate_right(count as u32 & 31)
}
#[bridge::export]
pub extern "C" fn _rotl64(value: nt::Full, count: i32) -> nt::Full {
    value.rotate_left(count as u32 & 63)
}
#[bridge::export]
pub extern "C" fn _rotr64(value: nt::Full, count: i32) -> nt::Full {
    value.rotate_right(count as u32 & 63)
}
type Compare = unsafe extern "C" fn(usize, *const u8, *const u8) -> i32;
#[bridge::export]
pub unsafe extern "C" fn qsort_s(start: *mut u8, count: usize, size: usize, order: Compare, context: usize) {
    string::sort(start, count, size, |a, b| order(context, a, b));
}
#[bridge::export]
pub unsafe extern "C" fn bsearch_s(key: *const u8, start: *const u8, count: usize, size: usize, order: Compare,
    context: usize) -> *const u8 {
    string::search(start, count, size, |at| order(context, key, at))
}
#[bridge::export]
pub unsafe extern "C" fn _lfind(key: *const u8, start: *const u8, count: *const u32, size: u32,
    order: unsafe extern "C" fn(*const u8, *const u8) -> i32) -> *const u8 {
    (0..count.read() as usize).map(|i| start.add(i * size as usize)).find(|&at| order(key, at) == 0).unwrap_or(null())
}

// Fehlertexte

#[bridge::export]
pub unsafe extern "C" fn strerror_s(to: *mut u8, room: usize, error: i32) -> i32 {
    wide::strncpy_s(to, room, strerror(error), usize::MAX);
    0
}
#[bridge::export]
pub unsafe extern "C" fn _wcserror_s(to: *mut u16, room: usize, error: i32) -> i32 {
    let text: Vec<u16> = message(error).iter().map(|&c| c.into()).collect();
    wide::wcsncpy_s(to, room, text.as_ptr(), usize::MAX);
    0
}
#[bridge::export]
pub unsafe extern "C" fn _wcserror(error: i32) -> *const u16 {
    let target = &mut own().wide_text;
    _wcserror_s(target.as_mut_ptr(), target.len(), error);
    target.as_ptr()
}
#[bridge::export]
pub unsafe extern "C" fn _get_doserrno(value: *mut u32) -> i32 {
    value.write(own().system_error);
    0
}
#[bridge::export]
pub extern "C" fn _set_doserrno(value: u32) -> i32 {
    own().system_error = value;
    0
}
