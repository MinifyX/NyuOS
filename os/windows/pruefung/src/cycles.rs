// SPDX-License-Identifier: GPL-2.0-or-later
//! Verbrauchte Zeit und Takte von Threads und Prozessen. Läuft genauso auf echtem Windows, `cycles.txt` ist von dort.
use alloc::{format, string::String};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
    fn CloseHandle(handle: u64) -> i32;
    fn QueryProcessCycleTime(process: u64, cycles: *mut nt::Full) -> i32;
    fn QueryThreadCycleTime(thread: u64, cycles: *mut nt::Full) -> i32;
    fn GetThreadTimes(thread: u64, start: *mut nt::Full, end: *mut nt::Full, kernel: *mut nt::Full, user: *mut nt::Full) -> i32;
    fn OpenThread(access: u32, inherit: i32, id: u32) -> u64;
    fn GetCurrentThreadId() -> u32;
}
const PROCESS: u64 = u64::MAX;
const THREAD: u64 = u64::MAX - 1;

/// Rechnet eine Weile, ohne dass der Übersetzer es wegkürzt.
fn work() {
    for i in 0..3_000_000u32 {
        core::hint::black_box(i);
    }
}
pub unsafe fn run() -> String {
    let mut out = String::new();
    macro_rules! say { ($($part:tt)*) => { { out += &format!($($part)*); out.push('\n'); } } }
    let (mut before, mut after) = (0, 0);
    say!("Prozess {}", QueryProcessCycleTime(PROCESS, &mut before));
    work();
    say!("wächst {} {}", QueryProcessCycleTime(PROCESS, &mut after), after > before && before != 0);
    let (mut first, mut second) = (0, 0);
    say!("Thread {}", QueryThreadCycleTime(THREAD, &mut first));
    work();
    say!("wächst {} {}", QueryThreadCycleTime(THREAD, &mut second), second > first && first != 0);
    QueryProcessCycleTime(PROCESS, &mut after);
    say!("höchstens der Prozess {}", second <= after);
    let mut times = [7; 4];
    let [start, end, kernel, user] = &mut times;
    say!("Zeiten {}", GetThreadTimes(THREAD, start, end, kernel, user));
    say!("  Beginn {} Ende {}", times[0] != 0, times[1]);
    for handle in [0, 0x7ffc] {
        SetLastError(0);
        let mut value = 5;
        say!("falsch: {} {} {value}", QueryProcessCycleTime(handle, &mut value), GetLastError());
        say!("falsch: {} {}", QueryThreadCycleTime(handle, &mut value), GetLastError());
    }
    for access in [0x40, 0x800, 1] {
        let thread = OpenThread(access, 0, GetCurrentThreadId());
        SetLastError(0);
        let result = QueryThreadCycleTime(thread, &mut first);
        say!("Recht {access:x}: {result} {}", GetLastError());
        CloseHandle(thread);
    }
    out
}
