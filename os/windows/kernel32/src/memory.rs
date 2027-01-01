// SPDX-License-Identifier: GPL-2.0-or-later
//! Speicher: ganze Seiten und die alten `Global`- und `Local`-Funktionen.
use crate::*;
use core::ptr::null_mut;
use nt::CURRENT_PROCESS;

#[bridge::export]
pub unsafe extern "system" fn VirtualAlloc(address: u64, size: u64, kind: u32, protection: u32) -> u64 {
    VirtualAllocEx(CURRENT_PROCESS, address, size, kind, protection)
}
#[bridge::export]
pub unsafe extern "system" fn VirtualAllocEx(process: u64, address: u64, size: u64, kind: u32, protection: u32) -> u64 {
    let (mut address, mut size) = (address, size);
    match failed(NtAllocateVirtualMemory(process, &mut address, 0, &mut size, kind, protection)) {
        true => 0,
        false => address,
    }
}
/// Wie `VirtualAllocEx`, dazu Grenzen, wo der Speicher liegen soll. Ohne Prozess ist es der eigene.
#[bridge::export]
pub unsafe extern "system" fn VirtualAlloc2(process: u64, address: u64, size: u64, kind: u32, protection: u32, wishes: *const nt::Wish, count: u32) -> u64 {
    let (mut address, mut size) = (address, size);
    let process = if process == 0 { CURRENT_PROCESS } else { process };
    match failed(nt::wishing(wishes, count, |wishes| NtAllocateVirtualMemoryEx(process, &mut address, &mut size, kind, protection, wishes, count))) {
        true => 0,
        false => address,
    }
}
#[bridge::export]
pub unsafe extern "system" fn VirtualFree(address: u64, size: u64, kind: u32) -> i32 {
    VirtualFreeEx(CURRENT_PROCESS, address, size, kind)
}
/// Ausgelagert wird nie etwas, belegte Seiten bleiben also ohnehin im Speicher. Geprüft wird nur, ob es sie gibt.
#[bridge::export]
pub unsafe extern "system" fn VirtualLock(address: u64, size: u64) -> i32 {
    let mut region = core::mem::MaybeUninit::<Region>::uninit();
    let long = size_of::<Region>() as u64;
    if size == 0 || VirtualQuery(address, region.as_mut_ptr(), long) != long {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let region = region.assume_init();
    let end = region.start as u64 + region.size as u64;
    if region.state == nt::MEM_COMMIT && address.checked_add(size).is_some_and(|last| last <= end) { 1 } else { fail(998) }
}
/// Nur ein Hinweis, was bald gebraucht wird. Wir holen es trotzdem erst dann.
#[bridge::export]
pub extern "system" fn PrefetchVirtualMemory(_process: u64, count: u64, ranges: *const nt::Word, flags: u32) -> i32 {
    if count == 0 || ranges.is_null() || flags != 0 { fail(ERROR_INVALID_PARAMETER) } else { 1 }
}
#[bridge::export]
pub extern "system" fn VirtualUnlock(_address: u64, _size: u64) -> i32 {
    fail(158) // ERROR_NOT_LOCKED: So antwortet Windows, wenn nichts festgehalten ist.
}
#[bridge::export]
pub unsafe extern "system" fn VirtualFreeEx(process: u64, address: u64, size: u64, kind: u32) -> i32 {
    if kind == nt::MEM_RELEASE && size != 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let (mut address, mut size) = (address, size);
    done(NtFreeVirtualMemory(process, &mut address, &mut size, kind))
}
#[bridge::export]
pub unsafe extern "system" fn VirtualProtect(address: u64, size: u64, new: u32, old: *mut u32) -> i32 {
    VirtualProtectEx(CURRENT_PROCESS, address, size, new, old)
}
#[bridge::export]
pub unsafe extern "system" fn VirtualProtectEx(process: u64, address: u64, size: u64, new: u32, old: *mut u32) -> i32 {
    let (mut address, mut size) = (address, size);
    done(NtProtectVirtualMemory(process, &mut address, &mut size, new, old))
}
/// MEMORY_BASIC_INFORMATION
#[repr(C)]
pub struct Region {
    start: Word,
    pub whole: Word,
    first_protection: u32,
    #[cfg(target_arch = "x86_64")]
    _fill: u32,
    size: Word,
    state: u32,
    protection: u32,
    kind: u32,
    #[cfg(target_arch = "x86_64")]
    _more: u32,
}
#[bridge::export]
pub unsafe extern "system" fn VirtualQuery(address: u64, buffer: *mut Region, length: u64) -> u64 {
    VirtualQueryEx(CURRENT_PROCESS, address, buffer, length)
}
#[bridge::export]
pub unsafe extern "system" fn VirtualQueryEx(process: u64, address: u64, buffer: *mut Region, length: u64) -> u64 {
    let size = size_of::<Region>() as u64;
    if length < size {
        return fail(24) as u64; // ERROR_BAD_LENGTH
    }
    let Some(about) = region(process, address) else { return 0 };
    if buffer.is_null() {
        return fail(998) as u64;
    }
    buffer.write(Region { start: about[0] as Word, whole: about[1] as Word, first_protection: about[2] as u32, size: about[3] as Word,
        state: about[4] as u32, protection: (about[4] >> 32) as u32, kind: about[5] as u32,
        #[cfg(target_arch = "x86_64")]
        _fill: (about[2] >> 32) as u32,
        #[cfg(target_arch = "x86_64")]
        _more: 0 });
    size
}
pub unsafe fn region(process: u64, address: u64) -> Option<[u64; 6]> {
    let mut about = [0; 6];
    (!failed(NtQueryVirtualMemory(process, address, 0, &mut about, 48, null_mut()))).then_some(about)
}
#[bridge::export]
pub unsafe extern "system" fn ReadProcessMemory(process: u64, address: u64, buffer: *mut u8, size: u64, count: *mut u64) -> i32 {
    // Mit 32 Bit ist die obere Hälfte des Adressraums keine Adresse des Kernels, dort ist nur nichts.
    let address = if cfg!(target_arch = "x86") { address & 0xffff_ffff } else { address };
    done(NtReadVirtualMemory(process, address, buffer, size, count))
}
/// Sieht wie Windows erst nach, ob dort überhaupt jemand schreiben darf. Bei Code übernimmt der Kernel den Rest.
#[bridge::export]
pub unsafe extern "system" fn WriteProcessMemory(process: u64, address: u64, buffer: *const u8, size: u64, count: *mut u64) -> i32 {
    let Some(about) = region(process, address) else { return 0 };
    const COMMIT: u32 = 0x1000;
    let (state, protection) = (about[4] as u32, (about[4] >> 32) as u32);
    match protection {
        _ if state != COMMIT => fail(998),
        2 | 1 => fail(998),
        0x10 | 0x20 => {
            let (mut start, mut length, mut old) = (address, 1, 0);
            // Ohne das Recht dazu bleibt `count` wie bei Windows unberührt.
            if failed(NtProtectVirtualMemory(process, &mut start, &mut length, protection, &mut old)) {
                return 0;
            }
            done(NtWriteVirtualMemory(process, address, buffer, size, count))
        }
        _ => done(NtWriteVirtualMemory(process, address, buffer, size, count)),
    }
}
#[bridge::export]
pub extern "system" fn FlushInstructionCache(_process: u64, _address: u64, _size: u64) -> i32 {
    1 // hält der Prozessor bei x86 selbst aktuell
}

/// Lässt sich etwas davon nicht lesen? Gefragt wird nur nach den Rechten, angefasst wird nichts.
#[bridge::export]
pub unsafe extern "system" fn IsBadReadPtr(start: u64, length: usize) -> i32 {
    const COMMITTED: u32 = 0x1000;
    const UNREADABLE: u32 = 0x100 | 0x10 | 1; // PAGE_GUARD, PAGE_EXECUTE, PAGE_NOACCESS
    if length == 0 {
        return 0;
    }
    let Some(end) = start.checked_add(length as u64) else { return 1 };
    let mut at = start;
    while at < end {
        let Some(about) = region(CURRENT_PROCESS, at) else { return 1 };
        let (state, protection) = (about[4] as u32, (about[4] >> 32) as u32);
        if state != COMMITTED || protection == 0 || protection & UNREADABLE != 0 {
            return 1;
        }
        at = about[0] + about[3];
    }
    0
}
#[bridge::export]
pub extern "system" fn GetProcessHeap() -> u64 {
    client::heap()
}
/// Nennt nur den großen Heap. Selbst angelegte zählt niemand mit.
#[bridge::export]
pub unsafe extern "system" fn GetProcessHeaps(room: u32, heaps: *mut Word) -> u32 {
    RtlGetProcessHeaps(room, heaps)
}
#[bridge::export]
pub unsafe extern "system" fn HeapCreate(flags: u32, _start: usize, limit: usize) -> u64 {
    let heap = RtlCreateHeap(flags, 0, limit, 0, 0, 0);
    if heap == 0 {
        fail(8);
    }
    heap
}
#[bridge::export]
pub unsafe extern "system" fn HeapDestroy(heap: u64) -> i32 {
    if RtlDestroyHeap(heap) == 0 { 1 } else { fail(6) }
}
#[bridge::export]
pub unsafe extern "system" fn HeapSetInformation(heap: u64, class: u32, value: u64, length: usize) -> i32 {
    done(RtlSetHeapInformation(heap, class, value, length))
}
#[bridge::export]
pub unsafe extern "system" fn HeapQueryInformation(heap: u64, class: u32, value: u64, length: usize, needed: *mut nt::Word) -> i32 {
    done(RtlQueryHeapInformation(heap, class, value, length, needed))
}
#[bridge::export]
pub unsafe extern "system" fn HeapValidate(heap: u64, flags: u32, pointer: u64) -> i32 {
    RtlValidateHeap(heap, flags, pointer).into()
}
#[bridge::export]
pub unsafe extern "system" fn HeapLock(heap: u64) -> i32 {
    RtlLockHeap(heap).into()
}
#[bridge::export]
pub unsafe extern "system" fn HeapUnlock(heap: u64) -> i32 {
    if RtlUnlockHeap(heap) != 0 { 1 } else { fail(158) } // ERROR_NOT_LOCKED
}
/// PROCESS_HEAP_ENTRY. Hinten steht dasselbe wie in `RtlWalkHeap`.
#[repr(C)]
pub struct HeapEntry {
    data: Word,
    size: u32,
    overhead: u8,
    region: u8,
    flags: u16,
    sizes: [u32; 2],
    ends: [Word; 2],
}
#[repr(C)]
struct NativeHeapEntry {
    data: Word,
    size: Word,
    overhead: u8,
    region: u8,
    flags: u16,
    sizes: [u32; 2],
    ends: [Word; 2],
}
/// Geht alles im Heap durch, je Aufruf ein Stück. `data` 0 = von vorn
#[bridge::export]
pub unsafe extern "system" fn HeapWalk(heap: u64, entry: *mut HeapEntry) -> i32 {
    // Dieselbe Bedeutung, andere Zahlen: Bereich, nur reserviert, vergeben
    const FLAGS: [(u16, u16); 3] = [(1, 2), (2, 0x1000), (4, 1)];
    let HeapEntry { data, size, overhead, region, flags, sizes, ends } = entry.read();
    let flags = FLAGS.iter().filter(|pair| flags & pair.0 != 0).fold(0, |all, pair| all | pair.1);
    let mut native = NativeHeapEntry { data, size: size as Word, overhead, region, flags, sizes, ends };
    if failed(RtlWalkHeap(heap, (&raw mut native).cast())) {
        return 0;
    }
    let NativeHeapEntry { data, size, overhead, region, flags, sizes, ends } = native;
    let flags = FLAGS.iter().filter(|pair| flags & pair.1 != 0).fold(0, |all, pair| all | pair.0);
    entry.write(HeapEntry { data, size: size as u32, overhead, region, flags, sizes, ends });
    1
}

/// Handle und Zeiger sind bei uns dasselbe, auch wenn "beweglicher" Speicher verlangt ist.
#[bridge::export]
pub unsafe extern "system" fn GlobalAlloc(flags: u32, size: usize) -> *mut u8 {
    let zero = if flags & 0x40 != 0 { 8 } else { 0 };
    let pointer = RtlAllocateHeap(client::heap(), zero, size);
    if pointer.is_null() {
        fail(8);
    }
    pointer
}
#[bridge::export]
pub unsafe extern "system" fn GlobalFree(pointer: *mut u8) -> *mut u8 {
    const INVALID_HANDLE: u32 = 6;
    // An diesem Bit erkennt Windows Handles für beweglichen Speicher. Die gibt es hier nicht, es ist also auf jeden Fall falsch.
    if pointer as usize & size_of::<usize>() != 0 || RtlFreeHeap(client::heap(), 0, pointer) == 0 {
        fail(INVALID_HANDLE);
        return pointer;
    }
    null_mut()
}
#[bridge::export]
pub extern "system" fn GlobalLock(pointer: *mut u8) -> *mut u8 {
    pointer
}
#[bridge::export]
pub extern "system" fn GlobalUnlock(_pointer: *mut u8) -> i32 {
    set_last_error(0);
    0 // nicht mehr gesperrt
}
#[bridge::export]
pub unsafe extern "system" fn GlobalSize(pointer: *mut u8) -> usize {
    RtlSizeHeap(client::heap(), 0, pointer)
}
/// Wer nur die Merkmale ändert (0x80), behält seinen Speicher, wie er ist.
#[bridge::export]
pub unsafe extern "system" fn GlobalReAlloc(pointer: *mut u8, size: usize, flags: u32) -> *mut u8 {
    if flags & 0x80 != 0 {
        return pointer;
    }
    let new = RtlReAllocateHeap(client::heap(), if flags & 0x40 != 0 { 8 } else { 0 }, pointer, size);
    if new.is_null() {
        fail(8);
    }
    new
}
#[bridge::export]
pub extern "system" fn GlobalFlags(_pointer: *mut u8) -> u32 {
    0 // nicht gesperrt und nicht verworfen
}
#[bridge::export]
pub extern "system" fn GlobalHandle(pointer: *mut u8) -> *mut u8 {
    pointer
}
#[bridge::export]
pub unsafe extern "system" fn LocalReAlloc(pointer: *mut u8, size: usize, flags: u32) -> *mut u8 {
    GlobalReAlloc(pointer, size, flags)
}
#[bridge::export]
pub extern "system" fn LocalLock(pointer: *mut u8) -> *mut u8 {
    GlobalLock(pointer)
}
#[bridge::export]
pub extern "system" fn LocalUnlock(pointer: *mut u8) -> i32 {
    GlobalUnlock(pointer)
}
#[bridge::export]
pub unsafe extern "system" fn LocalSize(pointer: *mut u8) -> usize {
    GlobalSize(pointer)
}
#[bridge::export]
pub extern "system" fn LocalFlags(pointer: *mut u8) -> u32 {
    GlobalFlags(pointer)
}
#[bridge::export]
pub extern "system" fn LocalHandle(pointer: *mut u8) -> *mut u8 {
    pointer
}
#[bridge::export]
pub unsafe extern "system" fn LocalAlloc(flags: u32, size: usize) -> *mut u8 {
    GlobalAlloc(flags, size)
}
#[bridge::export]
pub unsafe extern "system" fn LocalFree(pointer: *mut u8) -> *mut u8 {
    GlobalFree(pointer)
}

/// Die Werte werden nur verschleiert, damit überschriebene Zeiger auffallen.
#[bridge::export]
pub extern "system" fn EncodePointer(pointer: u64) -> u64 {
    ((pointer ^ secret()) as nt::Word).rotate_right(17) as u64
}
#[bridge::export]
pub extern "system" fn DecodePointer(pointer: u64) -> u64 {
    (pointer as nt::Word).rotate_left(17) as u64 ^ secret()
}
fn secret() -> u64 {
    // Adressen liegen bei jedem Start woanders.
    base::thread_block(nt::offset::TEB_PEB).wrapping_mul(0x9e37_79b9_7f4a_7c15)
}
