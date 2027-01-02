// SPDX-License-Identifier: GPL-2.0-or-later
//! Arbeit im Hintergrund (`Windows.System.Threading.ThreadPool`) und das Versprechen darauf (`IAsyncAction`): Man kann nachsehen, ob
//! sie fertig ist, sich Bescheid geben lassen und sie abbrechen. Mit `ask` beantwortet so auch NyuOS selbst eine Frage.
use crate::{classes::{CoInitializeEx, CoUninitialize}, object::{hold, inspectable, keep, leave, owner, Class, Face, Head, SOURCE_TABLE, WEAK_SOURCE}, *};
use alloc::boxed::Box;
use client::Mutex;
use com::{address, release, Table, NOT_IMPLEMENTED, NULL_POINTER, OK};
use core::{ptr::null, sync::atomic::{AtomicU32, Ordering::SeqCst}};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn TrySubmitThreadpoolCallback(callback: *const (), context: u64, environment: u64) -> i32;
}

const FACTORY: Guid = guid(0x35, 0, 0, SYSTEM);
const POOL: Guid = guid(0xb6bf_67dd, 0x84bd, 0x44f8, [0xac, 0x1c, 0x93, 0xeb, 0xcb, 0x9d, 0xba, 0x91]);
const ACTION: Guid = guid(0x5a64_8006, 0x843a, 0x4da9, [0x86, 0x5b, 0x9d, 0x26, 0xe5, 0xdf, 0xad, 0x7b]);
/// `IAsyncOperation<bool>`
const QUESTION: Guid = guid(0xcdb5_efb3, 0x5788, 0x509d, [0x9b, 0xe1, 0x71, 0xcc, 0xb8, 0xa3, 0x36, 0x2a]);
const INFO: Guid = guid(0x36, 0, 0, SYSTEM);
const BAD_CHANGE: u32 = 0x8000_000d; // E_ILLEGAL_STATE_CHANGE
const BAD_CALL: u32 = 0x8000_000e; // E_ILLEGAL_METHOD_CALL
const BAD_HANDLER: u32 = 0x8000_0018; // E_ILLEGAL_DELEGATE_ASSIGNMENT

/// AsyncStatus
#[derive(Clone, Copy, PartialEq)]
enum State {
    Started,
    Done,
    Canceled,
    Failed(u32),
}
impl State {
    fn number(self) -> u32 {
        match self {
            State::Started => 0,
            State::Done => 1,
            State::Canceled => 2,
            State::Failed(_) => 3,
        }
    }
}
struct Progress {
    state: State,
    /// Der Thread ist mit der Arbeit durch und hat Bescheid gegeben.
    over: bool,
    /// Wer Bescheid bekommen will. Das geht nur einmal.
    handler: Option<u64>,
    closed: bool,
    /// Only for a question: the answer
    yes: bool,
}
enum Work {
    /// Belongs to the program.
    Program(u64),
    Question(fn() -> Result<bool, u32>),
}
#[repr(C)]
struct Action {
    head: Head,
    number: u32,
    work: Work,
    progress: Mutex<Progress>,
}
static ACTION_TABLE: Table<9> = inspectable!(set_handler, get_handler, results);
static QUESTION_TABLE: Table<9> = inspectable!(set_handler, get_handler, answered);
static INFO_TABLE: Table<11> = inspectable!(number, state, error, cancel, close);
static ACTION_CLASS: Class = Class { name: "Windows.Foundation.IAsyncAction", kinds: &[(ACTION, 0), (WEAK_SOURCE, 2), (INFO, 1)], modern: true, free };
static QUESTION_CLASS: Class = Class { name: "Windows.Foundation.IAsyncOperation`1<Boolean>", kinds: &[(QUESTION, 0), (WEAK_SOURCE, 2), (INFO, 1)], modern: true, free };
unsafe fn free(head: *mut Head) {
    let action = Box::from_raw(head.cast::<Action>());
    if let Work::Program(work) = action.work {
        release(work);
    }
    let handler = action.progress.lock().handler;
    release(handler.unwrap_or(0));
}
unsafe fn tell(handler: u64, action: &Action, state: State) {
    bridge::call!(address(handler, 3); unsafe extern "system" fn(u64, u64, u32) -> u32; handler, action.head.face(0), state.number());
}
unsafe extern "system" fn run(_instance: *mut u8, context: nt::Word) {
    let face = context as usize as *const Face;
    let action = &*owner::<Action>(face);
    let joined = CoInitializeEx(0, 0);
    let (answer, yes) = match action.work {
        Work::Program(work) => (bridge::call!(address(work, 3); unsafe extern "system" fn(u64, u64) -> u32; work, face as u64), false),
        Work::Question(ask) => ask().map_or_else(|error| (error, false), |yes| (OK, yes)),
    };
    let (handler, state) = {
        let mut progress = action.progress.lock();
        if progress.state == State::Started {
            progress.state = if (answer as i32) < 0 { State::Failed(answer) } else { State::Done };
        }
        (progress.over, progress.yes) = (true, yes);
        (progress.handler, progress.state)
    };
    if let Some(handler) = handler.filter(|&handler| handler != 0) {
        tell(handler, action, state);
    }
    leave(face);
    if joined as i32 >= 0 {
        CoUninitialize();
    }
}
#[bridge::callback]
unsafe extern "system" fn set_handler(this: *const Face, handler: u64) -> u32 {
    let action = &*owner::<Action>(this);
    let now = {
        let mut progress = action.progress.lock();
        if progress.closed {
            return BAD_CALL;
        }
        if progress.handler.is_some() {
            return BAD_HANDLER;
        }
        com::hold(handler);
        progress.handler = Some(handler);
        progress.over.then_some(progress.state)
    };
    if let Some(state) = now.filter(|_| handler != 0) {
        tell(handler, action, state);
    }
    OK
}
#[bridge::callback]
unsafe extern "system" fn get_handler(this: *const Face, result: *mut u64) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(0);
    let progress = (*owner::<Action>(this)).progress.lock();
    if progress.closed {
        return BAD_CALL;
    }
    let handler = progress.handler.unwrap_or(0);
    com::hold(handler);
    result.write(handler);
    OK
}
unsafe extern "system" fn results(this: *const Face) -> u32 {
    let progress = (*owner::<Action>(this)).progress.lock();
    match progress.state {
        _ if progress.closed => BAD_CALL,
        State::Started | State::Canceled => BAD_CALL,
        State::Done => OK,
        State::Failed(error) => error,
    }
}
unsafe extern "system" fn answered(this: *const Face, result: *mut u8) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    let status = results(this);
    if status == OK {
        result.write((*owner::<Action>(this)).progress.lock().yes.into());
    }
    status
}
unsafe extern "system" fn number(this: *const Face, result: *mut u32) -> u32 {
    answer(this, result, |action, _| action.number)
}
unsafe extern "system" fn state(this: *const Face, result: *mut u32) -> u32 {
    let answer = answer(this, result, |_, state| state.number());
    if answer == BAD_CALL {
        result.write(4); // geschlossen, eine Zahl ohne Namen
    }
    answer
}
unsafe extern "system" fn error(this: *const Face, result: *mut u32) -> u32 {
    answer(this, result, |_, state| if let State::Failed(error) = state { error } else { OK })
}
unsafe fn answer(this: *const Face, result: *mut u32, what: fn(&Action, State) -> u32) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    let action = &*owner::<Action>(this);
    let progress = action.progress.lock();
    if progress.closed {
        return BAD_CALL;
    }
    result.write(what(action, progress.state));
    OK
}
/// Bittet nur: Anhalten muss die Arbeit selbst, sie kann dafür den Stand abfragen.
unsafe extern "system" fn cancel(this: *const Face) -> u32 {
    let mut progress = (*owner::<Action>(this)).progress.lock();
    if progress.closed {
        return BAD_CALL;
    }
    if progress.state == State::Started {
        progress.state = State::Canceled;
    }
    OK
}
unsafe extern "system" fn close(this: *const Face) -> u32 {
    let mut progress = (*owner::<Action>(this)).progress.lock();
    if progress.state == State::Started {
        return BAD_CHANGE;
    }
    progress.closed = true;
    OK
}

static FACTORY_TABLE: Table<7> = inspectable!(activate);
static POOL_TABLE: Table<9> = inspectable!(start, start_with_priority, start_with_options);
static POOL_CLASS: Class = Class { name: "", kinds: &[(FACTORY, 0), (POOL, 1)], modern: true, free: keep };
static MAKER: Head = Head::new(&POOL_CLASS, [(&raw const FACTORY_TABLE).cast(), (&raw const POOL_TABLE).cast(), null()]);
pub fn factory() -> u64 {
    MAKER.lend()
}
/// Den Vorrat an Threads gibt es nur einmal, Objekte davon nicht.
unsafe extern "system" fn activate(_this: *const Face, result: *mut nt::Word) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(0);
    NOT_IMPLEMENTED
}
#[bridge::callback]
unsafe extern "system" fn start(this: *const Face, work: u64, result: *mut u64) -> u32 {
    wide_start_with_options(this, work, 0, 0, result)
}
#[bridge::callback]
unsafe extern "system" fn start_with_priority(this: *const Face, work: u64, priority: i32, result: *mut u64) -> u32 {
    wide_start_with_options(this, work, priority, 0, result)
}
#[bridge::callback]
unsafe extern "system" fn start_with_options(_this: *const Face, work: u64, priority: i32, options: u32, result: *mut u64) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    // Den Vorrang prüfen wir nur, die Arbeit beginnt ohnehin sofort.
    if work == 0 || !(-1..=1).contains(&priority) || options > 1 {
        return INVALID_ARGUMENT;
    }
    result.write(0);
    com::hold(work);
    match begin(&ACTION_CLASS, (&raw const ACTION_TABLE).cast(), Work::Program(work)) {
        Ok(face) => result.write(face),
        Err(error) => return error,
    }
    OK
}
/// Lets a thread find out the answer. The program gets an `IAsyncOperation<bool>` for it.
pub unsafe fn ask(question: fn() -> Result<bool, u32>, result: *mut nt::Word) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(0);
    match begin(&QUESTION_CLASS, (&raw const QUESTION_TABLE).cast(), Work::Question(question)) {
        Ok(face) => result.write(face as nt::Word),
        Err(error) => return error,
    }
    OK
}
unsafe fn begin(class: &'static Class, table: *const (), work: Work) -> Result<u64, u32> {
    static NEXT: AtomicU32 = AtomicU32::new(1);
    let head = Head::new(class, [table, (&raw const INFO_TABLE).cast(), (&raw const SOURCE_TABLE).cast()]);
    let progress = Mutex::new(Progress { state: State::Started, over: false, handler: None, closed: false, yes: false });
    let action = Box::leak(Box::new(Action { head, number: NEXT.fetch_add(1, SeqCst), work, progress }));
    let face = action.head.face(0);
    // Einmal für den Aufrufer, einmal für den Thread
    hold(face as *const Face);
    if TrySubmitThreadpoolCallback(run as *const (), face, 0) == 0 {
        leave(face as *const Face);
        leave(face as *const Face);
        return Err(0x8007_0000 | client::last_error() & 0xffff);
    }
    Ok(face)
}
