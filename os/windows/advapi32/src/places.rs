// SPDX-License-Identifier: GPL-2.0-or-later
//! Alle Zeitzonen, die das System kennt
use nt::zone::{Zone, PLACES};

/// DYNAMIC_TIME_ZONE_INFORMATION: wie `Zone`, dahinter der Name in der Registry und ob die Sommerzeit abgeschaltet ist
#[bridge::export]
pub unsafe extern "system" fn EnumDynamicTimeZoneInformation(index: u32, zone: *mut Zone) -> u32 {
    const NO_MORE_ITEMS: u32 = 259;
    const INVALID_PARAMETER: u32 = 87;
    if zone.is_null() {
        return INVALID_PARAMETER;
    }
    let Some(place) = PLACES.get(index as usize) else { return NO_MORE_ITEMS };
    zone.write_unaligned(place.zone());
    let key = zone.add(1).cast::<u16>();
    key.write_bytes(0, 130);
    for (i, unit) in place.windows.encode_utf16().enumerate() {
        key.add(i).write(unit);
    }
    0
}
