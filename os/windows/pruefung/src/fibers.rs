// SPDX-License-Identifier: GPL-2.0-or-later
//! Fasern: umschalten, eigene Plätze, aufräumen. Läuft genauso auf echtem Windows, `fibers.txt` ist von dort.
use alloc::{format, string::String};
use core::sync::atomic::{AtomicUsize, Ordering::SeqCst};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
    fn ConvertThreadToFiber(data: usize) -> usize;
    fn ConvertThreadToFiberEx(data: usize, flags: u32) -> usize;
    fn ConvertFiberToThread() -> i32;
    fn CreateFiber(size: usize, entry: usize, data: usize) -> usize;
    fn CreateFiberEx(commit: usize, reserve: usize, flags: u32, entry: usize, data: usize) -> usize;
    fn SwitchToFiber(fiber: usize);
    fn DeleteFiber(fiber: usize);
    fn IsThreadAFiber() -> i32;
    fn FlsAlloc(callback: usize) -> u32;
    fn FlsFree(index: u32) -> i32;
    fn FlsSetValue(index: u32, value: u64) -> i32;
    fn FlsGetValue(index: u32) -> u64;
    fn CreateThread(security: u64, stack: u64, entry: unsafe extern "system" fn(nt::Word) -> u32, argument: u64, flags: u32, id: *mut u32) -> u64;
    fn WaitForSingleObject(handle: u64, time: u32) -> u32;
    fn GetExitCodeThread(thread: u64, code: *mut u32) -> i32;
    fn CloseHandle(handle: u64) -> i32;
}
static MAIN: AtomicUsize = AtomicUsize::new(0);
static STEPS: AtomicUsize = AtomicUsize::new(0);
static SLOT: AtomicUsize = AtomicUsize::new(0);
static CLEANED: AtomicUsize = AtomicUsize::new(0);

unsafe extern "system" fn cleaned(value: usize) {
    CLEANED.fetch_add(value, SeqCst);
}
/// Rechnet mit vielen Werten zugleich, damit Register beim Umschalten auffallen, wenn sie verloren gehen.
#[inline(never)]
fn mix(start: usize) -> f64 {
    let mut parts = [0.0f64; 12];
    for (i, part) in parts.iter_mut().enumerate() {
        *part = (start * 10 + i) as f64;
    }
    parts.iter().sum()
}
unsafe extern "system" fn worker(data: usize) {
    let (mut sum, slot) = (mix(data), SLOT.load(SeqCst) as u32);
    let mut room = [data as u8; 5000];
    if FlsGetValue(slot) != 0 {
        STEPS.fetch_add(1_000_000, SeqCst);
    }
    FlsSetValue(slot, data as u64 * 100);
    loop {
        sum += mix(data);
        STEPS.fetch_add(1, SeqCst);
        SwitchToFiber(MAIN.load(SeqCst));
        room[STEPS.load(SeqCst) % 5000] = data as u8;
        if FlsGetValue(slot) != data as u64 * 100 || sum as u64 % mix(data) as u64 != 0 || core::hint::black_box(&room).iter().any(|&b| b != data as u8) {
            STEPS.fetch_add(1_000_000, SeqCst);
        }
    }
}
unsafe extern "system" fn returns(_data: usize) {}
/// Endet die Funktion einer Faser, endet ihr Thread. Löscht eine sich selbst, auch, aber mit 1.
unsafe extern "system" fn thread(deletes: nt::Word) -> u32 {
    let own = ConvertThreadToFiber(0);
    if deletes != 0 {
        DeleteFiber(own);
    } else {
        SwitchToFiber(CreateFiber(0, returns as *const () as usize, 0));
    }
    99
}
pub unsafe fn run() -> String {
    let mut out = String::new();
    let slot = FlsAlloc(cleaned as *const () as usize);
    SLOT.store(slot as usize, SeqCst);
    FlsSetValue(slot, 7);
    SetLastError(7);
    out += &format!("Thread {} {} {}\n", IsThreadAFiber(), ConvertFiberToThread(), GetLastError());
    SetLastError(7);
    out += &format!("falsche Wünsche {} {}\n", ConvertThreadToFiberEx(1, 8), GetLastError());
    let main = ConvertThreadToFiberEx(1234, 1);
    MAIN.store(main, SeqCst);
    SetLastError(7);
    out += &format!("Faser {} Wert {} noch einmal {} {}\n", IsThreadAFiber(), (main as *const usize).read(), ConvertThreadToFiber(1), GetLastError());
    let entry = worker as *const () as usize;
    let all = [CreateFiber(0, entry, 1), CreateFiber(0x12345, entry, 2), CreateFiberEx(0x1000, 0x20000, 1, entry, 3)];
    out += &format!("neu {} Werte {:?}\n", all.iter().all(|&fiber| fiber != 0), all.map(|fiber| (fiber as *const usize).read()));
    let before = mix(9);
    for round in 0..300 {
        SwitchToFiber(all[round % 3]);
    }
    out += &format!("Schritte {} eigener Platz {} Rechnung {}\n", STEPS.load(SeqCst), FlsGetValue(slot), before == mix(9));
    DeleteFiber(all[0]);
    out += &format!("aufgeräumt {}", CLEANED.load(SeqCst));
    DeleteFiber(all[1]);
    out += &format!(" {}", CLEANED.load(SeqCst));
    DeleteFiber(all[2]);
    out += &format!(" {} zurück {} {}", CLEANED.load(SeqCst), ConvertFiberToThread(), IsThreadAFiber());
    out += &format!(" Platz {} frei {} {}\n", FlsGetValue(slot), FlsFree(slot), CLEANED.load(SeqCst));
    for deletes in [0, 1] {
        let (handle, mut code) = (CreateThread(0, 0, thread, deletes as u64, 0, core::ptr::null_mut()), 77);
        let waited = WaitForSingleObject(handle, 10_000);
        GetExitCodeThread(handle, &mut code);
        CloseHandle(handle);
        out += &format!("Ende {waited} {code}\n");
    }
    out
}
