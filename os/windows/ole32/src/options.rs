// SPDX-License-Identifier: GPL-2.0-or-later
//! `IGlobalOptions`: wie sich COM im ganzen Programm verhält. Abstürze in Aufrufen fangen wir ohnehin nie ab, und fremde
//! Programme rufen uns nicht auf. Deshalb genügt es, die Wünsche zu behalten.
use crate::*;
use com::{Table, NO_INTERFACE, OK, UNKNOWN};
use core::sync::atomic::{AtomicUsize, Ordering::SeqCst};

const INVALID: u32 = 0x8007_0057;
const TOO_LATE: u32 = 0x8001_0119;
const CANNOT_CHANGE: u32 = 0x8001_06e4;
const EXCEPTIONS: usize = 1;
const APPLICATION: usize = 2;
const THREADS: usize = 3;
const SWITCHES: usize = 4;
const UNPACKING: usize = 5;
const LAST: usize = 6;
/// Beim Auspacken gilt ab Werk die Mischung aus streng und großzügig.
static VALUES: [AtomicUsize; LAST + 1] = [AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(2),
    AtomicUsize::new(0)];

#[repr(transparent)]
struct Options(&'static Table<5>);
static OPTIONS: Options = Options(&TABLE);
static TABLE: Table<5> = Table([find as *const (), count as *const (), count as *const (), set as *const (), get as *const ()]);
pub unsafe fn object(kind: *const Guid, result: *mut u64) -> u32 {
    let known = [UNKNOWN, guid(0x15b, 0, 0, SYSTEM)].contains(&*kind);
    result.write(if known { &raw const OPTIONS as u64 } else { 0 });
    if known { OK } else { NO_INTERFACE }
}
#[bridge::callback]
unsafe extern "system" fn find(_this: u64, kind: *const Guid, result: *mut u64) -> u32 {
    object(kind, result)
}
#[bridge::callback]
extern "system" fn count(_this: u64) -> u32 {
    1
}
#[bridge::callback]
extern "system" fn set(_this: u64, what: u32, value: usize) -> u32 {
    match (what as usize, value) {
        (EXCEPTIONS | UNPACKING, 0..=2) | (SWITCHES, 0..=0xff) => VALUES[what as usize].store(value, SeqCst),
        (THREADS, 1) => return CANNOT_CHANGE,
        (LAST, _) => return TOO_LATE,
        _ => return INVALID,
    }
    OK
}
#[bridge::callback]
unsafe extern "system" fn get(_this: u64, what: u32, value: *mut usize) -> u32 {
    if what == 0 || what as usize > LAST || value.is_null() {
        return INVALID;
    }
    if what as usize == APPLICATION {
        value.cast::<Guid>().write_unaligned([0; 16]); // keine
        return OK;
    }
    value.write(VALUES[what as usize].load(SeqCst));
    OK
}
