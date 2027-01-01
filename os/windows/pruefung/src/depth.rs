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
    fn VirtualAlloc(start: u64, size: nt::Word, kind: u32, protection: u32) -> u64;
    fn VirtualProtect(start: u64, size: nt::Word, protection: u32, old: *mut u32) -> i32;
    fn VirtualQuery(start: u64, region: *mut Region, size: nt::Word) -> nt::Word;
    fn VirtualFree(start: u64, size: nt::Word, kind: u32) -> i32;
}
#[bridge::import]
#[link(name = "ntdll", kind = "raw-dylib")]
extern "system" {
    fn NtQueryVirtualMemory(process: nt::Word, start: nt::Word, class: u32, region: *mut Region, size: nt::Word, used: *mut nt::Word) -> u32;
}
/// MEMORY_BASIC_INFORMATION
#[repr(C)]
#[derive(Default)]
struct Region {
    start: nt::Word,
    base: nt::Word,
    first: u32,
    #[cfg(target_arch = "x86_64")]
    _gap: u32,
    size: nt::Word,
    state: u32,
    protection: u32,
    kind: u32,
    #[cfg(target_arch = "x86_64")]
    _rest: u32,
}
const PAGE: u64 = 4096;
const WRITE: u32 = 4;
/// PAGE_READWRITE and PAGE_GUARD
const GUARD: u32 = 0x104;
unsafe fn protection(start: u64) -> u32 {
    let mut region = Region::default();
    VirtualQuery(start, &mut region, size_of::<Region>() as nt::Word);
    if region.state == 0x1000 { region.protection } else { 0 }
}
static WARNED: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
static FULL: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
/// Counts and lets the program try again.
unsafe extern "system" fn warned(pointers: *const *const u32) -> i32 {
    if **pointers == 0xc000_00fd {
        FULL.store(true, core::sync::atomic::Ordering::SeqCst);
        return -1;
    }
    if **pointers != 0x8000_0001 {
        return 0;
    }
    WARNED.fetch_add(1, core::sync::atomic::Ordering::SeqCst);
    -1
}
/// The stack of this thread as the TEB has it: where it ends, how far it is in use, and the lowest address it may reach
unsafe fn told(new: Option<[usize; 3]>) -> [usize; 3] {
    let mut old = [0usize; 3];
    #[cfg(target_arch = "x86_64")]
    core::arch::asm!("mov {}, gs:[8]", "mov {}, gs:[0x10]", "mov {}, gs:[0x1478]", out(reg) old[0], out(reg) old[1], out(reg) old[2]);
    #[cfg(target_arch = "x86")]
    core::arch::asm!("mov {}, fs:[4]", "mov {}, fs:[8]", "mov {}, fs:[0xe0c]", out(reg) old[0], out(reg) old[1], out(reg) old[2]);
    if let Some(new) = new {
        #[cfg(target_arch = "x86_64")]
        core::arch::asm!("mov gs:[8], {}", "mov gs:[0x10], {}", "mov gs:[0x1478], {}", in(reg) new[0], in(reg) new[1], in(reg) new[2]);
        #[cfg(target_arch = "x86")]
        core::arch::asm!("mov fs:[4], {}", "mov fs:[8], {}", "mov fs:[0xe0c], {}", in(reg) new[0], in(reg) new[1], in(reg) new[2]);
    }
    old
}
struct Stack {
    pages: u64,
    used: u64,
    guarantee: u32,
    out: String,
}
/// Makes a stack with one guard page and goes down page by page until it is full. Only the TEB says that it is one.
unsafe extern "system" fn own_stack(test: nt::Word) -> u32 {
    use core::sync::atomic::Ordering::SeqCst;
    let Stack { pages, used, guarantee, out } = &mut *(test as *mut Stack);
    let mut size = *guarantee;
    if size != 0 {
        SetThreadStackGuarantee(&mut size);
    }
    let stack = VirtualAlloc(0, (*pages * PAGE) as nt::Word, 0x2000, WRITE);
    let mut lowest = stack + (*pages - *used) * PAGE;
    VirtualAlloc(lowest, (*used * PAGE) as nt::Word, 0x1000, WRITE);
    VirtualAlloc(lowest - PAGE, PAGE as nt::Word, 0x1000, GUARD);
    loop {
        let old = told(Some([stack + *pages * PAGE, lowest, stack].map(|place| place as usize)));
        core::ptr::write_volatile((lowest - PAGE + 100) as usize as *mut u8, 1);
        lowest = told(Some(old))[1] as u64;
        let guards = (0..*pages).filter(|page| protection(stack + page * PAGE) == GUARD).count();
        if FULL.swap(false, SeqCst) {
            assert!(lowest == stack + PAGE && guards == 0);
            break;
        }
        // Without a wish there are three, with 32 bits two.
        let usual = if cfg!(target_arch = "x86") { 2 } else { 3 };
        assert!(*guarantee != 0 || guards == usual);
        if *guarantee != 0 {
            *out += &format!(" {}/{guards}", (lowest - stack) / PAGE);
        }
        // The next step is one too many. With 32 bits real Windows then ends the program without a word, so leave that out.
        if cfg!(target_arch = "x86") && (lowest - stack) / PAGE <= guards as u64 + 1 {
            break;
        }
    }
    VirtualFree(stack, 0, 0x8000);
    0
}
/// Guard pages that a program makes itself
unsafe fn guards() -> String {
    use core::sync::atomic::Ordering::SeqCst;
    let mut out = String::new();
    let handler = AddVectoredExceptionHandler(1, warned as *const () as usize);
    let start = VirtualAlloc(0, 8 * PAGE as nt::Word, 0x3000, WRITE);
    let touch = |place: u64| core::ptr::write_volatile(place as usize as *mut u8, 1);
    let mut old = 0;
    let done = VirtualProtect(start + PAGE, PAGE as nt::Word, GUARD, &mut old);
    out += &format!("Warnseite: {done} {old:x}, jetzt {:x} {:x} {:x}\n", protection(start), protection(start + PAGE), protection(start + 2 * PAGE));
    touch(start + PAGE + 5);
    touch(start + PAGE + 6);
    out += &format!("Berührt: {} Meldungen, danach {:x}\n", WARNED.swap(0, SeqCst), protection(start + PAGE));
    // The kernel stumbles over it as well, then it is open.
    VirtualProtect(start + PAGE, PAGE as nt::Word, GUARD, &mut old);
    let ask = || NtQueryVirtualMemory(nt::Word::MAX, start as nt::Word, 0, (start + PAGE) as usize as *mut Region, size_of::<Region>() as nt::Word, core::ptr::null_mut());
    out += &format!("Vom Kernel: {:x} {:x}, {} Meldungen\n", ask(), ask(), WARNED.swap(0, SeqCst));
    VirtualFree(start, 0, 0x8000);
    for (pages, used, guarantee) in [(16, 4, 0x5000), (9, 3, 0x2000), (12, 4, 0)] {
        let mut test = Stack { pages, used, guarantee, out: format!("Eigener Stapel mit {pages} Seiten:") };
        let thread = CreateThread(0, 0, own_stack, &raw mut test as u64, 0, core::ptr::null_mut());
        WaitForSingleObject(thread, 20_000);
        CloseHandle(thread);
        if guarantee != 0 {
            out += &test.out;
            out += "\n";
        }
    }
    RemoveVectoredExceptionHandler(handler);
    out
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
    out += &guards();
    out
}
