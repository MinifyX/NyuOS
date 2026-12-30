// SPDX-License-Identifier: GPL-2.0-or-later
use crate::*;
use client::heap;
use core::ptr::null_mut;

fn checked(pointer: *mut u8) -> *mut u8 {
    if pointer.is_null() {
        set_errno(code::ENOMEM);
    }
    pointer
}
#[bridge::export]
pub unsafe extern "C" fn malloc(size: usize) -> *mut u8 {
    loop {
        let block = ntdll::RtlAllocateHeap(heap(), 0, size);
        if !block.is_null() || !ucrt::finds_memory(size) {
            return checked(block);
        }
    }
}
#[bridge::export]
pub unsafe extern "C" fn calloc(count: usize, size: usize) -> *mut u8 {
    match count.checked_mul(size) {
        Some(size) => checked(ntdll::RtlAllocateHeap(heap(), 8, size)),
        None => checked(null_mut()),
    }
}
#[bridge::export]
pub unsafe extern "C" fn free(pointer: *mut u8) {
    ntdll::RtlFreeHeap(heap(), 0, pointer);
}
#[bridge::export]
pub unsafe extern "C" fn realloc(pointer: *mut u8, size: usize) -> *mut u8 {
    if pointer.is_null() {
        return malloc(size);
    }
    if size == 0 {
        free(pointer);
        return null_mut();
    }
    checked(ntdll::RtlReAllocateHeap(heap(), 0, pointer, size))
}
#[bridge::export]
pub unsafe extern "C" fn _msize(pointer: *mut u8) -> usize {
    ntdll::RtlSizeHeap(heap(), 0, pointer)
}
/// Vor dem ausgerichteten Block steht, wo der echte beginnt.
#[bridge::export]
pub unsafe extern "C" fn _aligned_malloc(size: usize, align: usize) -> *mut u8 {
    if !align.is_power_of_two() {
        set_errno(code::EINVAL);
        return null_mut();
    }
    let align = align.max(16);
    let Some(whole) = size.checked_add(align + 8) else { return checked(null_mut()) };
    let start = malloc(whole);
    if start.is_null() {
        return start;
    }
    let block = start.add(align - start as usize % align);
    block.cast::<*mut u8>().sub(1).write(start);
    block
}
#[bridge::export]
pub unsafe extern "C" fn _aligned_free(pointer: *mut u8) {
    if !pointer.is_null() {
        free(pointer.cast::<*mut u8>().sub(1).read());
    }
}
