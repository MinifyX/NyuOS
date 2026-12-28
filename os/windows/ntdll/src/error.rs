// SPDX-License-Identifier: GPL-2.0-or-later
//! Übersetzt Status in die Fehlernummern von `GetLastError` (MS-ERREF).
use crate::{error_ranges::RANGES, *};

/// Merkt sich den Status auch, wie Windows. `RtlGetLastNtStatus` liefert ihn dann.
#[bridge::export]
pub extern "system" fn RtlNtStatusToDosError(status: Status) -> u32 {
    remember(status);
    translate(status)
}
#[bridge::export]
pub extern "system" fn RtlGetLastNtStatus() -> Status {
    unsafe { base::thread_field::<Status>(LAST_STATUS).read() }
}
/// Für Funktionen, die nur melden, dass es nicht ging
pub fn remember(status: Status) {
    unsafe { base::thread_field::<Status>(LAST_STATUS).write(status) };
}
/// Platz im TEB für den letzten Status
#[cfg(target_pointer_width = "64")]
const LAST_STATUS: u64 = 0x1250;
#[cfg(target_pointer_width = "32")]
const LAST_STATUS: u64 = 0xbf4;
fn translate(status: Status) -> u32 {
    // Statt „Fehler von NT“ steht vorn manchmal nur, woher er kam.
    let status = if status.0 >> 28 == 0xd { status.0 & 0xcfff_ffff } else { status.0 };
    if status & 0x2000_0000 != 0 {
        return status; // eigener Fehler eines Programms
    }
    if status >> 16 & 0xfff == 7 && status >> 31 != 0 {
        return status & 0xffff; // war schon eine Fehlernummer
    }
    const UNKNOWN: u32 = 317;
    let at = RANGES.partition_point(|range| range.0 <= status);
    let Some(&(first, count, error, rises)) = at.checked_sub(1).and_then(|at| RANGES.get(at)) else { return UNKNOWN };
    match status - first {
        past if past >= count.into() => UNKNOWN,
        past => error + past * u32::from(rises),
    }
}
