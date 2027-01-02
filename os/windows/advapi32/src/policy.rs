// SPDX-License-Identifier: GPL-2.0-or-later
//! The local security policy, as far as programs ask for it: what this PC and its domain are called. Git Bash and other Cygwin programs
//! need that to turn accounts into Unix users. Rights for single accounts do not exist here, so nobody gets a handle to change them.
use crate::{account::sid, *};
use alloc::vec;
use nt::Word;

/// There is only one, and nothing to remember about it.
const POLICY: u64 = 0x4e79_5000;
/// VIEW_LOCAL_INFORMATION, LOOKUP_NAMES, READ_CONTROL, MAXIMUM_ALLOWED, GENERIC_EXECUTE, GENERIC_READ
const READS: u32 = 1 | 0x800 | 0x2_0000 | 0x200_0000 | 0x2000_0000 | 0x8000_0000;
/// Every PC without a domain is in one of these.
const GROUP: &str = "WORKGROUP";

#[bridge::export]
pub unsafe extern "system" fn LsaOpenPolicy(_system: u64, _attributes: u64, access: u32, policy: *mut u64) -> Status {
    let may = access & !READS == 0;
    policy.write(if may { POLICY } else { 0 });
    if may { Status::SUCCESS } else { Status::ACCESS_DENIED }
}
#[bridge::export]
pub extern "system" fn LsaClose(policy: u64) -> Status {
    if policy == POLICY { Status::SUCCESS } else { Status::INVALID_HANDLE }
}
#[bridge::export]
pub unsafe extern "system" fn LsaFreeMemory(memory: *mut u8) -> Status {
    if !memory.is_null() {
        RtlFreeHeap(client::heap(), 0, memory);
    }
    Status::SUCCESS
}
/// LSA_UNICODE_STRING and the SID are words, everything they point to follows in the same piece.
unsafe fn give(names: &[&[u16]], rest: &[Word], sid: &[u8]) -> *mut u8 {
    const TEXT: usize = 2;
    const WORD: usize = size_of::<Word>();
    let head = names.len() * TEXT + rest.len() + 1;
    let size = head * WORD + names.iter().map(|name| 2 * name.len() + 2).sum::<usize>().next_multiple_of(8) + sid.len();
    let place = RtlAllocateHeap(client::heap(), 0, size);
    if place.is_null() {
        return place;
    }
    let (words, mut at) = (place.cast::<Word>(), place.add(head * WORD));
    for (i, name) in names.iter().enumerate() {
        // Length and room, both in bytes
        words.add(i * TEXT).write((2 * name.len() | (2 * name.len() + 2) << 16) as Word);
        words.add(i * TEXT + 1).write(at as usize as Word);
        core::ptr::copy_nonoverlapping(name.as_ptr(), at.cast(), name.len());
        at.cast::<u16>().add(name.len()).write(0);
        at = at.add(2 * name.len() + 2);
    }
    core::ptr::copy_nonoverlapping(rest.as_ptr(), words.add(names.len() * TEXT), rest.len());
    let at = place.add(size - sid.len());
    words.add(head - 1).write(if sid.is_empty() { 0 } else { at as usize as Word });
    core::ptr::copy_nonoverlapping(sid.as_ptr(), at, sid.len());
    place
}
#[bridge::export]
pub unsafe extern "system" fn LsaQueryInformationPolicy(policy: u64, class: u32, result: *mut *mut u8) -> Status {
    if policy != POLICY {
        return Status::INVALID_HANDLE;
    }
    let group: Vec<u16> = GROUP.encode_utf16().collect();
    let found = match class {
        // PolicyPrimaryDomainInformation: without a domain there is no SID.
        3 => give(&[&group], &[], &[]),
        // PolicyAccountDomainInformation: the accounts of this PC
        5 => give(&[&events::computer()], &[], &sid(5, &[21, 0, 0, 0])),
        // PolicyDnsDomainInformation, with a GUID between names and SID
        12 => give(&[&group, &[], &[]], &vec![0; 16 / size_of::<Word>()], &[]),
        _ => return Status::NOT_SUPPORTED,
    };
    result.write(found);
    if found.is_null() { Status::NO_MEMORY } else { Status::SUCCESS }
}
