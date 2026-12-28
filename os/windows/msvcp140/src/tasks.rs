// SPDX-License-Identifier: GPL-2.0-or-later
//! Aufträge nebenher (`concurrency::task`)
use crate::*;
use core::sync::atomic::{AtomicU32, Ordering::*};

/// `_Threadpool_chore`
#[repr(C)]
pub struct Chore {
    work: nt::Word,
    callback: unsafe extern "C" fn(*mut u8),
    data: *mut u8,
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateThreadpoolWork(callback: usize, context: u64, environment: u64) -> u64;
    fn SubmitThreadpoolWork(work: u64);
    fn CloseThreadpoolWork(work: u64);
}
pub unsafe extern "system" fn run(_instance: usize, chore: *const Chore, _work: usize) {
    ((*chore).callback)((*chore).data);
}
//= ?_Schedule_chore@details@Concurrency@@YAHPEAU_Threadpool_chore@12@@Z
pub unsafe extern "C" fn schedule(chore: *mut Chore) -> i32 {
    if (*chore).work == 0 {
        (*chore).work = CreateThreadpoolWork(run as *const () as usize, chore as u64, 0) as nt::Word;
        if (*chore).work == 0 {
            return -1;
        }
    }
    reschedule(chore)
}
//= ?_Reschedule_chore@details@Concurrency@@YAHPEBU_Threadpool_chore@12@@Z
pub unsafe extern "C" fn reschedule(chore: *const Chore) -> i32 {
    SubmitThreadpoolWork((*chore).work.into());
    0
}
//= ?_Release_chore@details@Concurrency@@YAXPEAU_Threadpool_chore@12@@Z
pub unsafe extern "C" fn release(chore: *mut Chore) {
    let work = core::mem::replace(&mut (*chore).work, 0);
    if work != 0 {
        CloseThreadpoolWork(work.into());
    }
}
/// Eine Ausnahme eines Auftrags, nach der niemand gefragt hat, beendet das Programm.
//= ?_ReportUnobservedException@details@Concurrency@@YAXXZ
pub unsafe extern "C" fn unobserved() {
    abort();
}
//= 2013: ?_GetCurrentThreadId@details@Concurrency@@YAKXZ
//= ?GetCurrentThreadId@platform@details@Concurrency@@YAJXZ
pub unsafe extern "C" fn thread_id() -> i32 {
    client::kernel32::GetCurrentThreadId() as i32
}
//= 2013: ?_GetNextAsyncId@details@Concurrency@@YAIXZ
//= ?GetNextAsyncId@platform@details@Concurrency@@YAIXZ
pub extern "C" fn next_id() -> u32 {
    static LAST: AtomicU32 = AtomicU32::new(0);
    // 0 gibt es nicht.
    LAST.fetch_add(1, Relaxed).wrapping_add(1).max(1)
}
/// Nur zum Suchen von Fehlern: wer den Auftrag erteilt hat
//= ?CaptureCallstack@platform@details@Concurrency@@YA_KPEAPEAX_K1@Z
pub extern "C" fn callstack(_frames: *mut usize, _skip: usize, _count: usize) -> usize {
    0
}
// Meldungen an einen Debugger und die Windows-Runtime, beides gibt es nicht.
//= ?ReportUnhandledError@_ExceptionHolder@details@Concurrency@@AEAAXXZ
//= ?_LogCancelTask@_TaskEventLogger@details@Concurrency@@QEAAXXZ
//= ?_LogScheduleTask@_TaskEventLogger@details@Concurrency@@QEAAX_N@Z
//= ?_LogTaskCompleted@_TaskEventLogger@details@Concurrency@@QEAAXXZ
//= ?_LogTaskExecutionCompleted@_TaskEventLogger@details@Concurrency@@QEAAXXZ
//= ?_LogWorkItemCompleted@_TaskEventLogger@details@Concurrency@@QEAAXXZ
//= ?_LogWorkItemStarted@_TaskEventLogger@details@Concurrency@@QEAAXXZ
pub extern "system" fn nothing(_this: *mut u8) {}

// Ein Auftrag könnte in einem bestimmten COM-Apartment weitergehen. Die dafür nötige Schnittstelle gibt es nicht,
// deshalb ist der Kontext immer leer.
//= ??0task_continuation_context@Concurrency@@AEAA@XZ
pub unsafe extern "system" fn context_new(this: *mut usize) -> *mut usize {
    this.write(0);
    this
}
//= ?_Capture@_ContextCallback@details@Concurrency@@AEAAXXZ
//= ?_Reset@_ContextCallback@details@Concurrency@@AEAAXXZ
pub unsafe extern "system" fn context_clear(this: *mut usize) {
    this.write(0);
}
//= ?_Assign@_ContextCallback@details@Concurrency@@AEAAXPEAX@Z
pub unsafe extern "system" fn context_assign(this: *mut usize, _context: usize) {
    this.write(0);
}
//= ?_IsCurrentOriginSTA@_ContextCallback@details@Concurrency@@CA_NXZ
//= ?_IsNonBlockingThread@_Task_impl_base@details@Concurrency@@SA_NXZ
pub extern "C" fn no() -> bool {
    false
}
/// Ruft eine `std::function<void()>` und räumt sie auf. Darin steht zuletzt der Zeiger auf das Gerufene.
//= ?_CallInContext@_ContextCallback@details@Concurrency@@QEBAXV?$function@$$A6AXXZ@std@@_N@Z
#[cfg(not(target_arch = "x86"))]
pub unsafe extern "system" fn call_in_context(_this: *const usize, function: *mut u8, _ignore: bool) {
    call_function(function, 56);
}
/// Hier liegt sie selbst auf dem Stapel, nicht nur ihre Adresse: das Objekt, die 40 Bytes und ein `bool`.
#[cfg(target_arch = "x86")]
#[unsafe(naked)]
pub unsafe extern "system" fn call_in_context() {
    core::arch::naked_asm!("lea eax, [esp + 8]", "push 36", "push eax", "call {call}", "add esp, 8", "ret 48", call = sym call_function)
}
unsafe extern "C" fn call_function(function: *mut u8, at: usize) {
    const CALL: usize = 2;
    const DELETE: usize = 4;
    let target = function.add(at).cast::<*mut u8>().read();
    if target.is_null() {
        throw::bad_function_call();
    }
    method::<this_call!(fn(*mut u8))>(target, CALL)(target);
    method::<this_call!(fn(*mut u8, bool))>(target, DELETE)(target, target != function);
}
