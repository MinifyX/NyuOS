// SPDX-License-Identifier: GPL-2.0-or-later
//! Zustand eines Threads samt AVX-Registern. Die passen nicht mehr in CONTEXT und liegen dahinter, siehe `nt::wide_place`. Browser und
//! .NET legen sich so einen Zustand selbst an.
use crate::{process::IS_32, *};
use core::ptr::null_mut;
#[cfg(target_arch = "x86")]
use nt::context_32 as own;
#[cfg(not(target_arch = "x86"))]
use nt::context as own;
use nt::{Full, CONTEXT_WIDE, WIDE_ROOM, WIDE_SIZE};

const PROCESSOR: u32 = if IS_32 { 0x1_0000 } else { 0x10_0000 };
const FLAGS: usize = if IS_32 { 0 } else { nt::context::FLAGS };
/// Gleitkomma und SSE im Format von `fxsave`
const FLOAT: usize = if IS_32 { nt::context_32::EXTENDED } else { nt::context::FLOAT };
const UPPER: Full = 4;
/// Hier sagt der Kernel, welche Teile er sichert.
const SHARED: *const Full = 0x7ffe_03d8 as *const Full;

#[bridge::export]
pub extern "system" fn GetEnabledXStateFeatures() -> Full {
    let found = unsafe { SHARED.read_volatile() };
    if found == 0 { 3 } else { found }
}
unsafe fn flags(state: *const u8) -> u32 {
    state.add(FLAGS).cast::<u32>().read()
}
/// Wo die oberen Hälften liegen, davor der Kopf. `None`: In diesem Zustand ist dafür kein Platz.
unsafe fn upper(state: *mut u8) -> Option<*mut u8> {
    if flags(state) & (PROCESSOR | CONTEXT_WIDE) != PROCESSOR | CONTEXT_WIDE {
        return None;
    }
    let [_, _, _, _, at, size] = state.add(own::SIZE).cast::<[i32; 6]>().read_unaligned();
    (size >= WIDE_SIZE as i32).then(|| state.offset(own::SIZE as isize + at as isize))
}

#[bridge::export]
pub unsafe extern "system" fn InitializeContext(buffer: *mut u8, wanted: u32, state: *mut *mut u8, length: *mut u32) -> i32 {
    begin(buffer, wanted, state, length)
}
/// Die Teile in `_parts` spielen nur bei gepackten Zuständen eine Rolle, unserer ist es nie.
#[bridge::export]
pub unsafe extern "system" fn InitializeContext2(buffer: *mut u8, wanted: u32, state: *mut *mut u8, length: *mut u32, _parts: Full) -> i32 {
    begin(buffer, wanted, state, length)
}
unsafe fn begin(buffer: *mut u8, wanted: u32, state: *mut *mut u8, length: *mut u32) -> i32 {
    let wide = wanted & CONTEXT_WIDE != 0;
    if length.is_null() || wanted & PROCESSOR == 0 || wide && GetEnabledXStateFeatures() & UPPER == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let align = if IS_32 { 4 } else { 16 };
    let needed = own::SIZE + align - 1 + if wide { WIDE_ROOM } else { 0 };
    let room = length.replace(needed as u32) as usize;
    if buffer.is_null() || room < needed {
        return fail(ERROR_INSUFFICIENT_BUFFER);
    }
    if state.is_null() {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let place = buffer.add(buffer.align_offset(align));
    place.add(FLAGS).cast::<u32>().write(wanted);
    if wide {
        let about = place.add(own::SIZE);
        let at = nt::wide_place(about as u64) - about as u64;
        let size = own::SIZE as i32;
        about.cast::<[i32; 6]>().write_unaligned([-size, size + at as i32 + WIDE_SIZE as i32, -size, size, at as i32, WIDE_SIZE as i32]);
        about.add(at as usize).write_bytes(0, WIDE_SIZE);
    }
    state.write(place);
    1
}

/// Kopiert nur, was in beiden Platz hat und gewünscht ist.
#[bridge::export]
pub unsafe extern "system" fn CopyContext(target: *mut u8, wanted: u32, source: *mut u8) -> i32 {
    let wide = wanted & CONTEXT_WIDE != 0;
    if [wanted, flags(target), flags(source)].iter().any(|flags| flags & PROCESSOR == 0) || wide && (upper(target).is_none() || upper(source).is_none()) {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let before = flags(target);
    let copy = |at: usize, length: usize| target.add(at).copy_from_nonoverlapping(source.add(at), length);
    let has = |bit: u32| wanted & bit != 0;
    if IS_32 {
        // Steuerung, Zahlen, Segmente, Gleitkomma, Debug-Register, SSE
        for (bit, at, length) in [(1, 0xb4, 24), (2, 0x9c, 24), (4, 0x8c, 16), (8, 0x1c, 112), (0x10, 4, 24), (0x20, 0xcc, 512)] {
            if has(bit) {
                copy(at, length);
            }
        }
    } else {
        for (bit, at, length) in [(1, 0x38, 2), (1, 0x42, 6), (1, 0x98, 8), (1, 0xf8, 8), (2, 0x78, 32), (2, 0xa0, 88), (4, 0x3a, 8), (8, 0x34, 4), (8, 0x100, 512),
            (0x10, 0x48, 48)] {
            if has(bit) {
                copy(at, length);
            }
        }
    }
    if let (true, Some(to), Some(from)) = (wide, upper(target), upper(source)) {
        to.copy_from_nonoverlapping(from, WIDE_SIZE);
    }
    target.add(FLAGS).cast::<u32>().write(before | wanted);
    1
}

/// 0 = Gleitkomma, 1 = SSE, 2 = obere Hälften für AVX
#[bridge::export]
pub unsafe extern "system" fn LocateXStateFeature(state: *mut u8, part: u32, length: *mut u32) -> *mut u8 {
    let (place, size) = match part {
        0 => (state.add(FLOAT), 160),
        1 => (state.add(FLOAT + 160), if IS_32 { 128 } else { 256 }),
        2 => match upper(state) {
            // Auch mit 32 Bit nennt Windows den Platz für alle 16 Register.
            Some(place) => (place.add(64), 256),
            None => return null_mut(),
        },
        _ => return null_mut(),
    };
    if flags(state) & PROCESSOR == 0 {
        return null_mut();
    }
    if !length.is_null() {
        length.write(size);
    }
    place
}
/// Welche Teile in diesem Zustand mehr als nur Nullen sind
#[bridge::export]
pub unsafe extern "system" fn GetXStateFeaturesMask(state: *mut u8, parts: *mut Full) -> i32 {
    if flags(state) & PROCESSOR == 0 {
        return 0;
    }
    let old = if flags(state) & if IS_32 { 0x20 } else { 8 } != 0 { 3 } else { 0 };
    parts.write(old | upper(state).map_or(0, |place| place.cast::<Full>().read_unaligned() & !3));
    1
}
#[bridge::export]
pub unsafe extern "system" fn SetXStateFeaturesMask(state: *mut u8, parts: Full) -> i32 {
    if flags(state) & PROCESSOR == 0 {
        return 0;
    }
    if parts & 3 != 0 {
        let place = state.add(FLAGS).cast::<u32>();
        place.write(place.read() | if IS_32 { 0x20 } else { 8 });
    }
    match upper(state) {
        Some(place) => place.cast::<Full>().write_unaligned(parts & GetEnabledXStateFeatures()),
        None if parts & !3 != 0 => return 0,
        None => {}
    }
    1
}
