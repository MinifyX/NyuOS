// SPDX-License-Identifier: GPL-2.0-or-later
//! Helpers that compilers call by themselves. LLVM looks them up in the `ntdll` by name when it translates code at run time.
use core::arch::asm;

#[bridge::import]
#[allow(clashing_extern_declarations)]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetModuleHandleA(name: *const u8) -> nt::Word;
    fn GetProcAddress(library: nt::Word, name: *const u8) -> nt::Word;
}

unsafe fn find(name: &core::ffi::CStr) -> usize {
    let found = GetProcAddress(GetModuleHandleA(c"ntdll.dll".as_ptr().cast()), name.as_ptr().cast()) as usize;
    assert!(found != 0, "{name:?} is missing");
    found
}

/// Touches the stack and leaves the registers alone, the caller moves the stack pointer.
#[cfg(target_pointer_width = "64")]
pub unsafe fn run() {
    let (size, moved): (usize, usize);
    asm!("mov {before}, rsp", "call {probe}", "sub {before}, rsp", probe = in(reg) find(c"__chkstk"), before = out(reg) moved, inout("rax") 0x5008usize => size, out("r10") _, out("r11") _);
    assert_eq!((size, moved), (0x5008, 0));
}

/// Moves the stack pointer itself. Returns by how much and where it ended.
#[cfg(target_pointer_width = "32")]
unsafe fn probe(name: &core::ffi::CStr, size: usize) -> (usize, usize) {
    let (moved, end): (usize, usize);
    asm!("mov edi, esp", "call edx", "mov ecx, esp", "mov esp, edi", "sub edi, ecx", in("edx") find(name), inout("eax") size => _, out("ecx") end, out("edi") moved);
    (moved, end)
}
#[cfg(target_pointer_width = "32")]
unsafe fn shift(name: &core::ffi::CStr, value: u64, by: u32) -> u64 {
    let (low, high): (u32, u32);
    asm!("call {shift}", shift = in(reg) find(name), inout("eax") value as u32 => low, inout("edx") (value >> 32) as u32 => high, inout("ecx") by => _);
    u64::from(high) << 32 | u64::from(low)
}
#[cfg(target_pointer_width = "32")]
pub unsafe fn run() {
    for size in [4, 0x123c, 0x5004] {
        assert_eq!(probe(c"_chkstk", size).0, size);
        assert_eq!(probe(c"_alloca_probe", size).0, size);
        for (name, step) in [(c"_alloca_probe_8", 8), (c"_alloca_probe_16", 16)] {
            let (moved, end) = probe(name, size);
            assert!(end % step == 0 && moved >= size && moved < size + step, "{name:?} {size:x}: {moved:x} {end:x}");
        }
    }
    type Two = unsafe extern "system" fn(i64, i64) -> i64;
    let signed = |name| core::mem::transmute::<usize, Two>(find(name));
    let (a, b) = (-0x1234_5678_9abc_i64, 0x1_2345_i64);
    assert_eq!(signed(c"_allmul")(a, b), a.wrapping_mul(b));
    assert_eq!((signed(c"_alldiv")(a, b), signed(c"_allrem")(a, b)), (a / b, a % b));
    let (whole, rest) = (a as u64 / b as u64, a as u64 % b as u64);
    assert_eq!((signed(c"_aulldiv")(a, b) as u64, signed(c"_aullrem")(a, b) as u64), (whole, rest));
    // These two also leave the rest in ebx:ecx, here only the result counts.
    for (name, expected) in [(c"_alldvrm", a / b), (c"_aulldvrm", whole as i64)] {
        let (low, high): (u32, u32);
        asm!("push ebx", "push {bh}", "push {bl}", "push edx", "push eax", "call ecx", "pop ebx", bh = in(reg) (b >> 32) as u32, bl = in(reg) b as u32, inout("eax") a as u32 => low, inout("edx") (a >> 32) as u32 => high, inout("ecx") find(name) => _);
        assert_eq!((u64::from(high) << 32 | u64::from(low)) as i64, expected, "{name:?}");
    }
    for by in [0, 5, 32, 45] {
        assert_eq!(shift(c"_allshl", a as u64, by), (a << by) as u64);
        assert_eq!(shift(c"_allshr", a as u64, by), (a >> by) as u64);
        assert_eq!(shift(c"_aullshr", a as u64, by), a as u64 >> by);
    }
}
