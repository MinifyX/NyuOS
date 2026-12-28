// SPDX-License-Identifier: GPL-2.0-or-later
//! Jobs: Gruppen von Prozessen mit gemeinsamen Grenzen.
use crate::*;
use crate::sync::{inherit, named, opened, text_a, text_w};
use nt::{job::JOB_ALL, OBJ_OPENIF};

unsafe fn create(security: u64, name: Option<Vec<u16>>) -> u64 {
    named(name, OBJ_OPENIF | inherit(security), |attributes, handle| NtCreateJobObject(handle, JOB_ALL, attributes))
}
#[bridge::export]
pub unsafe extern "system" fn CreateJobObjectW(security: u64, name: *const u16) -> u64 {
    create(security, text_w(name))
}
#[bridge::export]
pub unsafe extern "system" fn CreateJobObjectA(security: u64, name: *const u8) -> u64 {
    create(security, text_a(name))
}
#[bridge::export]
pub unsafe extern "system" fn OpenJobObjectW(access: u32, inherit: i32, name: *const u16) -> u64 {
    opened(text_w(name), inherit, access, |handle, access, attributes| NtOpenJobObject(handle, access, attributes))
}
#[bridge::export]
pub unsafe extern "system" fn OpenJobObjectA(access: u32, inherit: i32, name: *const u8) -> u64 {
    opened(text_a(name), inherit, access, |handle, access, attributes| NtOpenJobObject(handle, access, attributes))
}
#[bridge::export]
pub unsafe extern "system" fn AssignProcessToJobObject(job: u64, process: u64) -> i32 {
    done(NtAssignProcessToJobObject(job, process))
}
#[bridge::export]
pub unsafe extern "system" fn TerminateJobObject(job: u64, code: u32) -> i32 {
    done(NtTerminateJobObject(job, Status(code)))
}
#[bridge::export]
pub unsafe extern "system" fn IsProcessInJob(process: u64, job: u64, answer: *mut i32) -> i32 {
    let status = NtIsProcessInJob(process, job);
    if failed(status) {
        return done(status);
    }
    answer.write((status == Status::PROCESS_IN_JOB).into());
    1
}
#[bridge::export]
pub unsafe extern "system" fn SetInformationJobObject(job: u64, class: u32, data: *const u8, size: u32) -> i32 {
    #[cfg(target_arch = "x86")]
    return done(narrow::set(job, class, data, size));
    #[cfg(not(target_arch = "x86"))]
    done(NtSetInformationJobObject(job, class, data, size))
}
#[bridge::export]
pub unsafe extern "system" fn QueryInformationJobObject(job: u64, class: u32, data: *mut u8, size: u32, needed: *mut u32) -> i32 {
    #[cfg(target_arch = "x86")]
    return done(narrow::query(job, class, data, size, needed));
    #[cfg(not(target_arch = "x86"))]
    done(NtQueryInformationJobObject(job, class, data, size, needed))
}

/// Der Kernel kennt nur die Angaben mit 64 Bit.
#[cfg(target_arch = "x86")]
mod narrow {
    use super::*;
    use alloc::vec;
    use core::ptr::null_mut;
    use nt::job::*;

    /// Länge des ersten Teils der Grenzen und des Ganzen
    const SHORT: usize = 48;
    const LONG: usize = 112;
    /// Welche der 18 Zahlen es auch mit 32 Bit in voller Breite gibt: Zeiten, Klasse mit Zeitanteil und Zähler
    fn is_whole(index: usize) -> bool {
        matches!(index, 0 | 1 | 7..=13)
    }
    /// Alle Zahlen mit der Stelle, an der sie hier stehen
    fn places() -> impl Iterator<Item = (usize, usize)> {
        (0..18).scan(0, |at, index| {
            let place = *at;
            // Hinter der Klasse geht es an einer durch 8 teilbaren Stelle weiter.
            *at += if index == 7 { 12 } else if is_whole(index) { 8 } else { 4 };
            Some((index, place))
        })
    }
    pub unsafe fn set(job: u64, class: u32, data: *const u8, size: u32) -> Status {
        let word = |at: usize| data.add(at).cast::<u32>().read_unaligned();
        let long = match class {
            BASIC_LIMITS => SHORT,
            EXTENDED_LIMITS => LONG,
            PORT if size == 8 => return NtSetInformationJobObject(job, class, [u64::from(word(0)), client::sign(word(4))].as_ptr().cast(), 16),
            PORT => return Status::INFO_LENGTH_MISMATCH,
            _ => return NtSetInformationJobObject(job, class, data, size),
        };
        if size as usize != long {
            return Status::INFO_LENGTH_MISMATCH;
        }
        let mut limits = [0u64; 18];
        for (index, at) in places().filter(|&(_, at)| at < long) {
            limits[index] = u64::from(word(at)) | if is_whole(index) { u64::from(word(at + 4)) << 32 } else { 0 };
        }
        NtSetInformationJobObject(job, class, limits.as_ptr().cast(), if long == SHORT { 64 } else { 144 })
    }
    pub unsafe fn query(job: u64, class: u32, data: *mut u8, size: u32, needed: *mut u32) -> Status {
        let put = |at: usize, value: u64| data.add(at).cast::<u32>().write_unaligned(value as u32);
        let told = |length: usize| if !needed.is_null() { needed.write(length as u32) };
        let long = match class {
            BASIC_LIMITS => SHORT,
            EXTENDED_LIMITS => LONG,
            PORT => return if size == 8 { Status::INVALID_INFO_CLASS } else { Status::INFO_LENGTH_MISMATCH },
            PROCESS_LIST => {
                let Some(room) = (size as usize).checked_sub(12) else { return Status::INFO_LENGTH_MISMATCH };
                let mut all = vec![0u64; room / 4 + 2];
                let status = NtQueryInformationJobObject(job, class, all.as_mut_ptr().cast(), 8 * all.len() as u32, null_mut());
                if status == Status::SUCCESS || status == Status::BUFFER_OVERFLOW {
                    data.cast::<u64>().write_unaligned(all[0]);
                    let count = (all[0] >> 32) as usize;
                    all[1..].iter().take(count).enumerate().for_each(|(i, &id)| put(8 + 4 * i, id));
                    told(8 + 4 * count);
                }
                return status;
            }
            _ => return NtQueryInformationJobObject(job, class, data, size, needed),
        };
        if size as usize != long {
            return Status::INFO_LENGTH_MISMATCH;
        }
        let mut limits = [0u64; 18];
        let status = NtQueryInformationJobObject(job, class, limits.as_mut_ptr().cast(), if long == SHORT { 64 } else { 144 }, null_mut());
        if status == Status::SUCCESS {
            data.write_bytes(0, long);
            for (index, at) in places().filter(|&(_, at)| at < long) {
                put(at, limits[index]);
                if is_whole(index) {
                    put(at + 4, limits[index] >> 32);
                }
            }
            told(long);
        }
        status
    }
}
