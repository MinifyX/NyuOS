// SPDX-License-Identifier: GPL-2.0-or-later
//! Wie groß der Stapel eines Threads wird und wie er wächst. Läuft genauso auf echtem Windows, `depth.txt` ist von dort.
use alloc::{format, string::String};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateThread(security: u64, stack: u64, entry: unsafe extern "system" fn(nt::Word) -> u32, argument: u64, flags: u32, id: *mut u32) -> u64;
    fn WaitForSingleObject(handle: u64, time: u32) -> u32;
    fn GetExitCodeThread(handle: u64, code: *mut u32) -> i32;
    fn CloseHandle(handle: u64) -> i32;
    fn GetCurrentThreadStackLimits(low: *mut nt::Full, high: *mut nt::Full);
    fn GetLastError() -> u32;
    fn AddVectoredExceptionHandler(first: u32, handler: usize) -> usize;
    fn RemoveVectoredExceptionHandler(handler: usize) -> u32;
    fn ExitThread(code: u32) -> !;
    fn SetThreadStackGuarantee(size: *mut u32) -> i32;
}
/// STACK_SIZE_PARAM_IS_A_RESERVATION
const RESERVE: u32 = 0x1_0000;

unsafe fn limits() -> (u64, u64) {
    let (mut low, mut high) = (0, 0);
    GetCurrentThreadStackLimits(&mut low, &mut high);
    (low, high)
}
/// Unterste belegte Stelle, wie sie im TEB steht
unsafe fn limit() -> u64 {
    let limit: usize;
    #[cfg(target_arch = "x86_64")]
    core::arch::asm!("mov {}, gs:[0x10]", out(reg) limit);
    #[cfg(target_arch = "x86")]
    core::arch::asm!("mov {}, fs:[8]", out(reg) limit);
    limit as u64
}
/// Geht immer tiefer und schreibt überall. Liefert, wie weit es ging.
#[inline(never)]
unsafe fn dive(floor: u64) -> u64 {
    let mut room = [0u8; 3000];
    let here = core::hint::black_box(&mut room).as_ptr() as u64;
    if here < floor {
        return u64::from(limit() <= here);
    }
    let answer = dive(floor);
    core::hint::black_box(&mut room);
    answer
}
unsafe extern "system" fn work(_: nt::Word) -> u32 {
    let (low, high) = limits();
    let fresh = limit();
    let inside = u32::from(fresh >= low && fresh < high);
    // Ganz unten bleibt etwas für den Überlauf.
    let deep = dive(low + 32 * 1024);
    let grown = u32::from(limit() < fresh || high - fresh > high - low - 64 * 1024);
    ((high - low) / 1024) as u32 | inside << 28 | (deep as u32) << 29 | grown << 30
}
/// Der Thread endet mit dem Code der Ausnahme.
unsafe extern "system" fn caught(pointers: *const *const u32) -> i32 {
    ExitThread(**pointers)
}
unsafe extern "system" fn overflow(guarantee: nt::Word) -> u32 {
    let mut size = guarantee as u32;
    if size != 0 && SetThreadStackGuarantee(&mut size) == 0 {
        return 1;
    }
    dive(0) as u32
}
/// Wer Seiten auslässt, lässt den Stapel nicht wachsen.
unsafe extern "system" fn skip(pages: nt::Word) -> u32 {
    let place = limit() - pages as u64 * 4096 - 8;
    core::ptr::read_volatile(place as usize as *const u8).into()
}
pub unsafe fn run() -> String {
    let mut out = String::new();
    for (size, flags) in [(0, 0), (0, RESERVE), (1, 0), (1, RESERVE), (4096, 0), (4096, RESERVE), (65536, 0), (65536, RESERVE), (65537, RESERVE), (100_000, 0), (100_000, RESERVE), (131_072, RESERVE),
        (262_144, 0), (262_144, RESERVE), (524_288, RESERVE), (1_048_575, 0), (1_048_576, 0), (1_048_577, 0), (1_048_576, RESERVE), (1_500_000, 0), (1_500_000, RESERVE), (2_097_152, RESERVE),
        (3_000_000, 0), (8_388_608, RESERVE), (16_777_216, RESERVE), (16_777_216, 0)] {
        let thread = CreateThread(0, size, work, 0, flags, core::ptr::null_mut());
        if thread == 0 {
            out += &format!("{size} {flags:x}: Fehler {}\n", GetLastError());
            continue;
        }
        let mut code = 0;
        WaitForSingleObject(thread, 20_000);
        GetExitCodeThread(thread, &mut code);
        CloseHandle(thread);
        out += &format!("{size} {flags:x}: {} KiB, Grenze darin {}, bis unten benutzbar {}, gewachsen {}\n", code & 0xff_ffff, code >> 28 & 1, code >> 29 & 1, code >> 30 & 1);
    }
    let handler = AddVectoredExceptionHandler(1, caught as *const () as usize);
    for (what, entry, size, argument) in [
        ("Überlauf", overflow as unsafe extern "system" fn(nt::Word) -> u32, 65536, 0), ("Überlauf", overflow, 1 << 20, 0),
        ("Überlauf mit Reserve", overflow, 1 << 20, 0x5000), ("Direkt darunter", skip, 1 << 20, 0),
        ("Weit darunter", skip, 1 << 20, 16),
    ] {
        let thread = CreateThread(0, size, entry, argument, RESERVE, core::ptr::null_mut());
        let mut code = 0;
        WaitForSingleObject(thread, 20_000);
        GetExitCodeThread(thread, &mut code);
        CloseHandle(thread);
        out += &format!("{what} bei {} KiB: {code:x}\n", size / 1024);
    }
    RemoveVectoredExceptionHandler(handler);
    out
}
