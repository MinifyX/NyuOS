// SPDX-License-Identifier: GPL-2.0-or-later
//! Kennungen, Zugriffslisten und die Rechte von Dateien, Aufbau nach MS-DTYP
use crate::*;
use client::kernel32::{CloseHandle, NyuOpenRights};
use core::ptr::{copy_nonoverlapping, null_mut, write_bytes};

const INVALID_PARAMETER: u32 = 87;
const INSUFFICIENT_BUFFER: u32 = 122;

/// SID_IDENTIFIER_AUTHORITY
type Authority = [u8; 6];

#[bridge::export]
pub extern "system" fn GetSidLengthRequired(parts: u8) -> u32 {
    8 + 4 * u32::from(parts)
}
#[bridge::export]
pub unsafe extern "system" fn IsValidSid(sid: *const u8) -> i32 {
    (!sid.is_null() && sid.read() == 1 && sid.add(1).read() <= 15).into()
}
#[bridge::export]
pub unsafe extern "system" fn GetLengthSid(sid: *const u8) -> u32 {
    GetSidLengthRequired(sid.add(1).read())
}
pub unsafe fn bytes<'a>(sid: *const u8) -> &'a [u8] {
    core::slice::from_raw_parts(sid, GetLengthSid(sid) as usize)
}
#[bridge::export]
pub unsafe extern "system" fn InitializeSid(sid: *mut u8, authority: *const Authority, parts: u8) -> i32 {
    if parts > 15 {
        return fail(INVALID_PARAMETER);
    }
    write_bytes(sid, 0, GetSidLengthRequired(parts) as usize);
    sid.write(1);
    sid.add(1).write(parts);
    copy_nonoverlapping(authority.cast(), sid.add(2), 6);
    1
}
#[bridge::export]
pub unsafe extern "system" fn GetSidSubAuthority(sid: *mut u8, index: u32) -> *mut u32 {
    sid.add(8 + 4 * index as usize).cast()
}
#[bridge::export]
pub unsafe extern "system" fn GetSidSubAuthorityCount(sid: *mut u8) -> *mut u8 {
    sid.add(1)
}
#[bridge::export]
pub unsafe extern "system" fn GetSidIdentifierAuthority(sid: *mut u8) -> *mut Authority {
    sid.add(2).cast()
}
#[bridge::export]
pub unsafe extern "system" fn AllocateAndInitializeSid(authority: *const Authority, count: u8, a: u32, b: u32, c: u32,
    d: u32, e: u32, f: u32, g: u32, h: u32, result: *mut *mut u8) -> i32 {
    if count > 8 {
        return fail(1337); // ERROR_INVALID_SID
    }
    let sid = RtlAllocateHeap(client::heap(), 0, GetSidLengthRequired(count) as usize);
    if sid.is_null() {
        return fail(8);
    }
    InitializeSid(sid, authority, count);
    for (i, part) in [a, b, c, d, e, f, g, h].into_iter().take(count.into()).enumerate() {
        GetSidSubAuthority(sid, i as u32).write_unaligned(part);
    }
    result.write(sid);
    1
}
#[bridge::export]
pub unsafe extern "system" fn FreeSid(sid: *mut u8) -> *mut u8 {
    RtlFreeHeap(client::heap(), 0, sid);
    null_mut()
}
#[bridge::export]
pub unsafe extern "system" fn CopySid(room: u32, target: *mut u8, sid: *const u8) -> i32 {
    let length = GetLengthSid(sid);
    if room < length {
        return fail(INSUFFICIENT_BUFFER);
    }
    copy_nonoverlapping(sid, target, length as usize);
    1
}
#[bridge::export]
pub unsafe extern "system" fn EqualSid(a: *const u8, b: *const u8) -> i32 {
    (bytes(a) == bytes(b)).into()
}

/// SECURITY_DESCRIPTOR mit Zeigern
#[repr(C)]
pub struct Descriptor {
    revision: u8,
    reserved: u8,
    control: u16,
    owner: *const u8,
    group: *const u8,
    system_list: *const u8,
    list: *const u8,
}
const OWNER_DEFAULTED: u16 = 1;
const GROUP_DEFAULTED: u16 = 2;
const LIST_PRESENT: u16 = 4;
const LIST_DEFAULTED: u16 = 8;
const SELF_RELATIVE: u16 = 0x8000;

pub unsafe fn is_relative(descriptor: *const Descriptor) -> bool {
    (*descriptor).control & SELF_RELATIVE != 0
}
/// Teil einer Beschreibung, egal ob dort Zeiger oder Abstände stehen
pub unsafe fn part(descriptor: *const Descriptor, index: usize) -> *const u8 {
    let start = descriptor.cast::<u8>();
    if !is_relative(descriptor) {
        return start.add((1 + index) * size_of::<nt::Word>()).cast::<*const u8>().read_unaligned();
    }
    match start.add(4 + 4 * index).cast::<u32>().read_unaligned() {
        0 => core::ptr::null(),
        distance => start.add(distance as usize),
    }
}
unsafe fn mark(descriptor: *mut Descriptor, bit: u16, on: bool) {
    let control = (*descriptor).control & !bit;
    (*descriptor).control = if on { control | bit } else { control };
}
#[bridge::export]
pub unsafe extern "system" fn InitializeSecurityDescriptor(descriptor: *mut Descriptor, revision: u32) -> i32 {
    if revision != 1 {
        return fail(1305); // ERROR_UNKNOWN_REVISION
    }
    write_bytes(descriptor, 0, 1);
    (*descriptor).revision = 1;
    1
}
#[bridge::export]
pub unsafe extern "system" fn IsValidSecurityDescriptor(descriptor: *const Descriptor) -> i32 {
    (!descriptor.is_null() && (*descriptor).revision == 1).into()
}
#[bridge::export]
pub unsafe extern "system" fn SetSecurityDescriptorOwner(descriptor: *mut Descriptor, owner: *const u8, default: i32)
    -> i32 {
    if is_relative(descriptor) {
        return fail(1338); // ERROR_INVALID_SECURITY_DESCR
    }
    (*descriptor).owner = owner;
    mark(descriptor, OWNER_DEFAULTED, default != 0);
    1
}
#[bridge::export]
pub unsafe extern "system" fn SetSecurityDescriptorGroup(descriptor: *mut Descriptor, group: *const u8, default: i32)
    -> i32 {
    if is_relative(descriptor) {
        return fail(1338);
    }
    (*descriptor).group = group;
    mark(descriptor, GROUP_DEFAULTED, default != 0);
    1
}
#[bridge::export]
pub unsafe extern "system" fn SetSecurityDescriptorDacl(descriptor: *mut Descriptor, present: i32, list: *const u8,
    default: i32) -> i32 {
    if is_relative(descriptor) {
        return fail(1338);
    }
    (*descriptor).list = if present != 0 { list } else { core::ptr::null() };
    mark(descriptor, LIST_PRESENT, present != 0);
    mark(descriptor, LIST_DEFAULTED, present != 0 && default != 0);
    1
}
#[bridge::export]
pub unsafe extern "system" fn GetSecurityDescriptorOwner(descriptor: *const Descriptor, owner: *mut *const u8,
    default: *mut i32) -> i32 {
    owner.write(part(descriptor, 0));
    default.write(((*descriptor).control & OWNER_DEFAULTED != 0).into());
    1
}
#[bridge::export]
pub unsafe extern "system" fn GetSecurityDescriptorGroup(descriptor: *const Descriptor, group: *mut *const u8,
    default: *mut i32) -> i32 {
    group.write(part(descriptor, 1));
    default.write(((*descriptor).control & GROUP_DEFAULTED != 0).into());
    1
}
#[bridge::export]
pub unsafe extern "system" fn GetSecurityDescriptorDacl(descriptor: *const Descriptor, present: *mut i32,
    list: *mut *const u8, default: *mut i32) -> i32 {
    let has = (*descriptor).control & LIST_PRESENT != 0;
    present.write(has.into());
    if has {
        list.write(part(descriptor, 3));
        default.write(((*descriptor).control & LIST_DEFAULTED != 0).into());
    }
    1
}
#[bridge::export]
pub unsafe extern "system" fn GetSecurityDescriptorLength(descriptor: *const Descriptor) -> u32 {
    let sids = [0, 1].map(|index| part(descriptor, index)).into_iter().filter(|sid| !sid.is_null());
    let lists = [2, 3].map(|index| part(descriptor, index)).into_iter().filter(|list| !list.is_null());
    20 + sids.map(|sid| GetLengthSid(sid)).sum::<u32>()
        + lists.map(|list| u32::from(list.add(2).cast::<u16>().read_unaligned())).sum::<u32>()
}

const SACL: u32 = 8;
pub unsafe fn open(name: *const u16, access: u32) -> Option<u64> {
    let file = NyuOpenRights(name, access);
    (file != client::NO_HANDLE).then_some(file)
}
#[bridge::export]
pub unsafe extern "system" fn GetFileSecurityW(name: *const u16, parts: u32, descriptor: *mut u8, length: u32,
    needed: *mut u32) -> i32 {
    if parts & SACL != 0 {
        return fail(1314); // Dafür braucht man ein Privileg, das hier niemand hat.
    }
    let Some(file) = open(name, 0x2_0000) else { return 0 };
    let status = NtQuerySecurityObject(file, parts, descriptor, length, needed);
    CloseHandle(file);
    done(status)
}
#[bridge::export]
pub unsafe extern "system" fn SetFileSecurityW(name: *const u16, parts: u32, descriptor: *const u8) -> i32 {
    if parts & SACL != 0 {
        return fail(1314);
    }
    let access = if parts & 0x13 != 0 { 0x8_0000 } else { 0 } | if parts & 4 != 0 { 0x4_0000 } else { 0 };
    let Some(file) = open(name, access) else { return 0 };
    let status = NtSetSecurityObject(file, parts, client::for_kernel(descriptor as u64, &mut [0; 5]) as *const u8);
    CloseHandle(file);
    done(status)
}
