// SPDX-License-Identifier: GPL-2.0-or-later
//! Aufrufe, die ein Thread ausführt, während er unterbrechbar wartet (User APC). Das Warten selbst macht `kernel32`.
use crate::{sync::Lock, *};
use alloc::{collections::VecDeque, vec::Vec};
use core::ptr::{addr_of_mut, null_mut};

type Call = (Word, [Word; 3]);
struct Alerts {
    thread: u32,
    /// Gesetzt, solange etwas ansteht
    event: u64,
    calls: VecDeque<Call>,
}
static LOCK: Lock = Lock::new();
/// Nur mit `LOCK`
static mut ALL: Vec<Alerts> = Vec::new();

/// Führt `work` mit dem Eintrag eines Threads aus, der dafür auch neu entsteht.
unsafe fn with<T>(thread: u32, work: impl FnOnce(&mut Alerts) -> T) -> Option<T> {
    let _guard = LOCK.lock();
    let all = &mut *addr_of_mut!(ALL);
    let at = match all.iter().position(|alerts| alerts.thread == thread) {
        Some(at) => at,
        None => {
            let mut event = 0;
            if NtCreateEvent(&mut event, nt::access::EVENT_ALL, 0, 0, 0) != Status::SUCCESS {
                return None;
            }
            all.push(Alerts { thread, event, calls: VecDeque::new() });
            all.len() - 1
        }
    };
    Some(work(&mut all[at]))
}
fn own() -> u32 {
    base::thread_block(TEB_THREAD_ID) as u32
}
/// Ein Thread ist zu Ende, was noch anstand, läuft nicht mehr.
pub unsafe fn end_thread() {
    let _guard = LOCK.lock();
    (*addr_of_mut!(ALL)).retain(|alerts| {
        if alerts.thread == own() {
            NtClose(alerts.event);
        }
        alerts.thread != own()
    });
}
/// Beim Beenden könnte ein angehaltener Thread die Sperre halten.
pub unsafe fn unlock() {
    (&raw const LOCK).cast_mut().write(Lock::new());
}

/// Ereignis dieses Threads, 0 = kein Speicher mehr
#[bridge::export]
pub unsafe extern "system" fn NyuAlertEvent() -> u64 {
    with(own(), |alerts| alerts.event).unwrap_or(0)
}
/// Führt aus, was für diesen Thread ansteht, auch, was dabei noch dazukommt. 1 = da war etwas
#[bridge::export]
pub unsafe extern "system" fn NyuRunAlerts() -> u32 {
    let mut any = 0;
    loop {
        let call = {
            let _guard = LOCK.lock();
            let Some(alerts) = (*addr_of_mut!(ALL)).iter_mut().find(|alerts| alerts.thread == own()) else { return any };
            let call = alerts.calls.pop_front();
            if alerts.calls.is_empty() {
                NtResetEvent(alerts.event, null_mut());
            }
            call
        };
        let Some((routine, [first, second, third])) = call else { return any };
        core::mem::transmute::<Word, unsafe extern "system" fn(Word, Word, Word)>(routine)(first, second, third);
        any = 1;
    }
}
/// Wie `NtQueueApcThread`, aber mit der Nummer eines Threads aus diesem Programm
#[bridge::export]
pub unsafe extern "system" fn NyuQueueAlert(thread: u32, routine: u64, first: u64, second: u64, third: u64) -> Status {
    let done = with(thread, |alerts| {
        alerts.calls.push_back((routine as Word, [first as Word, second as Word, third as Word]));
        NtSetEvent(alerts.event, null_mut())
    });
    done.unwrap_or(Status::NO_MEMORY)
}
/// Nur für Threads des eigenen Programms. Ohne Funktion passiert nichts.
#[bridge::export]
pub unsafe extern "system" fn NtQueueApcThread(thread: u64, routine: u64, first: u64, second: u64, third: u64) -> Status {
    let mut basic = [0; 6];
    let status = NtQueryInformationThread(thread, nt::THREAD_BASIC_INFORMATION, &mut basic, 48, null_mut());
    if status != Status::SUCCESS {
        return status;
    }
    if basic[2] != base::thread_block(TEB_PROCESS_ID) {
        return Status::NOT_SUPPORTED;
    }
    match basic[0] as u32 {
        running if running != Status::PENDING.0 => Status(0xc000_0001), // STATUS_UNSUCCESSFUL, er ist schon zu Ende
        _ if routine == 0 => Status::SUCCESS,
        _ => NyuQueueAlert(basic[3] as u32, routine, first, second, third),
    }
}
#[bridge::export]
pub unsafe extern "system" fn NtTestAlert() -> Status {
    NyuRunAlerts();
    Status::SUCCESS
}
