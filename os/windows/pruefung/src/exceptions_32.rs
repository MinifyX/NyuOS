// SPDX-License-Identifier: GPL-2.0-or-later
//! Ausnahmen mit 32 Bit: Die Rahmen hängen als Kette an fs:[0], jeder mit eigener Funktion.
use crate::{api::*, say};
use core::{arch::{asm, global_asm}, sync::atomic::{AtomicU32, Ordering::*}};

/// Woran der Lader die Liste der Behandler findet: IMAGE_LOAD_CONFIG_DIRECTORY32 bis zur Liste und ihrer Länge.
#[repr(C)]
struct LoadConfig {
    size: u32,
    rest: [u32; 15],
    handlers: *const u32,
    count: *const u32,
}
unsafe impl Sync for LoadConfig {}
extern "C" {
    // Beides legt der Linker an. Die Anzahl ist die Adresse selbst.
    static __safe_se_handler_table: u32;
    static __safe_se_handler_count: u32;
}
#[no_mangle]
#[used]
static _load_config_used: LoadConfig =
    LoadConfig { size: size_of::<LoadConfig>() as u32, rest: [0; 15], handlers: &raw const __safe_se_handler_table, count: &raw const __safe_se_handler_count };

global_asm!(
    // __try { work(argument) } __except (filter(wanted)) { return Code }
    ".globl _try_call, _finally_call",
    // Ohne diese Liste erklärt der Linker, es gäbe keine Behandler, und der Lader lässt keinen zu.
    ".safeseh _try_handler",
    ".safeseh _finally_handler",
    "_try_call:",
    "push ebp",
    "mov ebp, esp",
    "push ebx",
    "push esi",
    "push edi",
    "push dword ptr [ebp + 16]",
    "mov eax, offset _try_handler",
    "push eax",
    "push dword ptr fs:[0]",
    "mov fs:[0], esp",
    "push dword ptr [ebp + 12]",
    "call dword ptr [ebp + 8]",
    "xor eax, eax",
    "_try_leave:",
    "pop dword ptr fs:[0]",
    "add esp, 8",
    "pop edi",
    "pop esi",
    "pop ebx",
    "pop ebp",
    "ret",
    "_try_handler:",
    "mov ecx, [esp + 4]",
    "test dword ptr [ecx + 4], 6",
    "jnz 2f",
    "mov edx, [esp + 8]",
    "push dword ptr [edx + 8]",
    "push dword ptr [esp + 16]",
    "push ecx",
    "call {filter}",
    "add esp, 12",
    "test eax, eax",
    "jz 2f",
    "js 3f",
    // Fangen: erst aufräumen lassen, was darüber liegt, dann im eigenen Rahmen weitermachen
    "mov ecx, [esp + 4]",
    "mov edx, [esp + 8]",
    "push dword ptr [ecx]",
    "push edx",
    "push 0",
    "push ecx",
    "mov eax, offset _try_back",
    "push eax",
    "push edx",
    "call {unwind}",
    "_try_back:",
    "pop edx",
    "pop eax",
    "mov esp, edx",
    "lea ebp, [edx + 24]",
    "jmp _try_leave",
    "2:",
    "mov eax, 1",
    "ret",
    "3:",
    "xor eax, eax",
    "ret",
    // __try { work(argument) } __finally { cleanup(abnormal) }
    "_finally_call:",
    "push ebp",
    "mov ebp, esp",
    "mov eax, offset _finally_handler",
    "push eax",
    "push dword ptr fs:[0]",
    "mov fs:[0], esp",
    "push dword ptr [ebp + 12]",
    "call dword ptr [ebp + 8]",
    "pop dword ptr fs:[0]",
    "add esp, 4",
    "push 0",
    "call {cleanup}",
    "add esp, 4",
    "pop ebp",
    "ret",
    "_finally_handler:",
    "mov ecx, [esp + 4]",
    "test dword ptr [ecx + 4], 6",
    "jz 4f",
    "push 1",
    "call {cleanup}",
    "add esp, 4",
    "4:",
    "mov eax, 1",
    "ret",
    filter = sym filter,
    cleanup = sym cleanup,
    unwind = sym unwind,
);
type Work = unsafe extern "system" fn(u32);
extern "C" {
    fn try_call(work: Work, argument: u32, wanted: i32) -> u32;
    fn finally_call(work: Work, argument: u32);
}
mod ntdll {
    #[link(name = "ntdll", kind = "raw-dylib", import_name_type = "undecorated")]
    extern "system" {
        pub fn RtlUnwind(frame: u32, target: u32, record: *mut u32, value: u32);
    }
}
unsafe extern "system" fn unwind(frame: u32, target: u32, record: *mut u32, value: u32) {
    ntdll::RtlUnwind(frame, target, record, value);
}

static SEEN: [AtomicU32; 4] = [const { AtomicU32::new(0) }; 4];
static CLEANED: AtomicU32 = AtomicU32::new(0);
static BREAKPOINTS: AtomicU32 = AtomicU32::new(0);
/// Befehlszeiger im CONTEXT
const EIP: usize = 0xb8;

/// `wanted`: 0 = nicht zuständig, 1 = fangen, 2 = nach der Stelle weitermachen
unsafe extern "C" fn filter(record: *const u32, state: *mut u32, wanted: i32) -> i32 {
    for (seen, at) in SEEN.iter().zip([0, 4, 5, 6]) {
        seen.store(record.add(at).read(), Relaxed);
    }
    if wanted == 2 {
        // Der Test springt mit einem 2 Byte langen Befehl ins Verbotene.
        *state.byte_add(EIP) += 2;
        return -1;
    }
    wanted
}
unsafe extern "C" fn cleanup(abnormal: u32) {
    CLEANED.fetch_add(if abnormal != 0 { 100 } else { 1 }, Relaxed);
}
pub unsafe extern "system" fn last_filter(pointers: *const [*mut u32; 2]) -> i32 {
    say!("Letzter Filter: {:x}", *(*pointers)[0]);
    1
}
unsafe extern "system" fn write_at(address: u32) {
    (address as *mut u8).write_volatile(1);
}
unsafe extern "system" fn read_at(address: u32) {
    (address as *const u8).read_volatile();
}
unsafe extern "system" fn divide(by: u32) {
    asm!("xor edx, edx", "div {}", in(reg) by, inout("eax") 5u32 => _, out("edx") _);
}
unsafe extern "system" fn raise(code: u32) {
    RaiseException(code, 0, 2, [11u32, 22].as_ptr());
}
unsafe extern "system" fn nested(depth: u32) {
    if depth == 0 {
        raise(0xe000_0001);
    }
    finally_call(nested, depth - 1);
}
unsafe extern "system" fn inner_not_responsible(_: u32) {
    try_call(raise, 0xe000_0002, 0);
    unreachable!("Der innere Filter war nicht zuständig");
}
unsafe extern "system" fn illegal(_: u32) {
    asm!("ud2");
}
unsafe extern "system" fn breakpoint(_: u32) {
    asm!("int3");
}
unsafe extern "system" fn nothing(_: u32) {}
unsafe extern "system" fn skip_and_go_on(target: u32) {
    asm!("mov byte ptr [eax], cl", in("eax") 0x10, in("cl") 1u8);
    (target as *mut u32).write(5);
}
unsafe extern "system" fn vectored(pointers: *const [*mut u32; 2]) -> i32 {
    let [record, state] = *pointers;
    if *record != 0x8000_0003 {
        return 0;
    }
    BREAKPOINTS.fetch_add(1, Relaxed);
    *state.byte_add(EIP) += 1;
    -1
}

pub unsafe fn run() {
    let seen = || [0, 1, 2, 3].map(|i| SEEN[i].load(Relaxed));
    assert!(try_call(nothing, 0, 1) == 0);
    assert!(try_call(write_at, 0x1000, 1) == 0xc000_0005 && seen() == [0xc000_0005, 2, 1, 0x1000]);
    assert!(try_call(read_at, 0x2000, 1) == 0xc000_0005 && seen() == [0xc000_0005, 2, 0, 0x2000]);
    assert!(try_call(divide, 0, 1) == 0xc000_0094);
    assert!(try_call(illegal, 0, 1) == 0xc000_001d);
    assert!(try_call(raise, 0xe000_1234, 1) == 0xe000_1234 && seen() == [0xe000_1234, 2, 11, 22]);
    assert!(try_call(inner_not_responsible, 0, 1) == 0xe000_0002);
    let mut value = 0u32;
    assert!(try_call(skip_and_go_on, &raw mut value as u32, 2) == 0 && value == 5, "nicht fortgesetzt");
    say!("Fangen: OK");

    CLEANED.store(0, Relaxed);
    finally_call(nothing, 0);
    assert!(CLEANED.swap(0, Relaxed) == 1);
    assert!(try_call(nested, 5, 1) == 0xe000_0001);
    assert!(CLEANED.load(Relaxed) == 500, "{} statt 5 Aufräumer", CLEANED.load(Relaxed));
    say!("Aufräumen: OK");

    for _ in 0..2000 {
        assert!(try_call(raise, 0xe000_0003, 1) != 0);
    }
    say!("Register: OK");

    let handle = AddVectoredExceptionHandler(1, vectored as *const () as usize);
    assert!(handle != 0);
    asm!("int3");
    asm!("int3");
    assert!(BREAKPOINTS.load(Relaxed) == 2);
    assert!(RemoveVectoredExceptionHandler(handle) != 0 && RemoveVectoredExceptionHandler(handle) == 0);
    assert!(try_call(breakpoint, 0, 1) == 0x8000_0003 && BREAKPOINTS.load(Relaxed) == 2);
    say!("Einzelschritt: OK");
}
