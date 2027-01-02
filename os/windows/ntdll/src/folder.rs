// SPDX-License-Identifier: GPL-2.0-or-later
//! The current folder, as `RtlGetCurrentDirectory_U` and `RtlSetCurrentDirectory_U` know it.
//!
//! Cygwin, and with it Git Bash, does not only ask for the folder. It reads the code of `RtlGetCurrentDirectory_U` to learn where the
//! system keeps it, and puts its own there. So with 64 bits that function takes the lock of the PEB in the way it looks for, and the place
//! exists. What counts stays in the process parameters, Cygwin writes it there too.
use crate::{strings::Counted, *};
use alloc::{vec, vec::Vec};
use core::{ptr::null_mut, sync::atomic::{AtomicPtr, Ordering::*}};
use nt::{offset::PARAMETERS_DIRECTORY, NativeText};

/// What stands in the place since Windows 8. Cygwin closes `handle` and frees the block when it puts in another one.
#[repr(C)]
struct Folder {
    users: u32,
    handle: Word,
    old_count: u32,
    path: NativeText,
    device: u32,
}
#[no_mangle]
static NYU_FOLDER: AtomicPtr<Folder> = AtomicPtr::new(null_mut());

/// Like `SetCurrentDirectoryW`, and as there the handle stays open, so nobody deletes the folder.
#[bridge::export]
pub unsafe extern "system" fn RtlSetCurrentDirectory_U(name: *const Counted<u16>) -> Status {
    let Some(mut path) = path::full_path((*name).units()) else { return Status::OBJECT_NAME_INVALID };
    let whole: Vec<u16> = match path::is_share(&path) {
        true => r"\??\UNC\".encode_utf16().chain(path[2..].iter().copied()).collect(),
        false => r"\??\".encode_utf16().chain(path.iter().copied()).collect(),
    };
    let (text, mut folder) = (nt::Text::new(&whole), 0);
    let status = NtOpenFile(&mut folder, nt::access::FILE_EXECUTE | nt::access::SYNCHRONIZE, &nt::Attributes::new(&text), &mut [0; 2], 3,
        nt::FILE_DIRECTORY_FILE | nt::FILE_SYNCHRONOUS_NONALERT);
    if status != Status::SUCCESS {
        return status;
    }
    if path.len() > 3 && path.last() == Some(&0x5c) {
        path.pop();
    }
    // The old text stays on purpose, another thread could still be reading it. So does the old block, Cygwin keeps the text in there.
    let path = vec![path].leak()[0].as_slice();
    let block = heap::RtlAllocateHeap(&raw mut heap::MAIN, 0, size_of::<Folder>()).cast::<Folder>();
    if !block.is_null() {
        block.write(Folder { users: 1, handle: folder as Word, old_count: 0, path: NativeText::new(path), device: 0 });
    }
    locks::RtlAcquirePebLock();
    base::parameters::<NativeText>(PARAMETERS_DIRECTORY).write(NativeText::new(path));
    let place = base::parameters::<Word>(PARAMETERS_DIRECTORY + size_of::<NativeText>() as u64);
    let old = AtomicPtr::from_ptr(place.cast()).swap(folder as usize as *mut u8, AcqRel);
    NYU_FOLDER.store(block, Release);
    locks::RtlReleasePebLock();
    if !old.is_null() {
        NtClose(old as u64);
    }
    Status::SUCCESS
}

/// Bytes without the 0 at the end, or if `size` does not do, how many it takes with it
#[no_mangle]
unsafe extern "system" fn nyu_give_folder(size: u32, buffer: *mut u16) -> u32 {
    let folder = path::current_directory();
    let length = size_of_val(folder) as u32;
    if buffer.is_null() || size < length + 2 {
        return length + 2;
    }
    for (i, unit) in folder.iter().copied().chain([0]).enumerate() {
        buffer.add(i).write(unit);
    }
    length
}
#[cfg(target_arch = "x86_64")]
core::arch::global_asm!(
    ".globl RtlGetCurrentDirectory_U",
    ".seh_proc RtlGetCurrentDirectory_U",
    "RtlGetCurrentDirectory_U:",
    "sub rsp, 0x38",
    ".seh_stackalloc 0x38",
    ".seh_endprologue",
    "mov [rsp + 0x20], rcx",
    "mov [rsp + 0x28], rdx",
    // The first call leads to where the lock is taken, and behind that comes the place.
    "call 2f",
    "mov rcx, [rsp + 0x20]",
    "mov rdx, [rsp + 0x28]",
    "call nyu_give_folder",
    "add rsp, 0x38",
    "ret",
    ".seh_endproc",
    ".seh_proc nyu_visit_folder",
    "nyu_visit_folder:",
    "2:",
    "push rbx",
    ".seh_pushreg rbx",
    "sub rsp, 0x20",
    ".seh_stackalloc 0x20",
    ".seh_endprologue",
    "lea rcx, [rip + {lock}]",
    "call {enter}",
    "mov rbx, [rip + {place}]",
    "test rbx, rbx",
    "lea rcx, [rip + {lock}]",
    "call {leave}",
    "add rsp, 0x20",
    "pop rbx",
    "ret",
    ".seh_endproc",
    lock = sym locks::PEB,
    place = sym NYU_FOLDER,
    enter = sym sync::RtlEnterCriticalSection,
    leave = sym sync::RtlLeaveCriticalSection,
);
#[cfg(target_arch = "x86")]
#[bridge::export]
pub unsafe extern "system" fn RtlGetCurrentDirectory_U(size: u32, buffer: *mut u16) -> u32 {
    nyu_give_folder(size, buffer)
}
