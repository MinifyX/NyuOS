// SPDX-License-Identifier: GPL-2.0-or-later
//! Was es noch nicht gibt: gespeicherte Kennwörter, Anmelden mit Kennwort, Änderungen an der Registry als Ganzes.
use crate::*;

macro_rules! refused {
    ($($result:ty = $value:expr => $($name:ident($words:literal))*;)*) => { $($(
        #[bridge::export]
        pub extern "system" fn $name(_: nt::Values<$words>) -> $result {
            fail(NOT_SUPPORTED);
            $value
        }
    )*)* };
}
const NOT_SUPPORTED: u32 = 50;
refused! {
    i32 = 0 => CredReadA(4) CredReadW(4) CredWriteA(2) CredWriteW(2) CredDeleteA(3) CredDeleteW(3) LogonUserW(6) CreateProcessWithLogonW(11) CreatePrivateObjectSecurityEx(8)
        DestroyPrivateObjectSecurity(1) AddConditionalAce(8);
    u32 = NOT_SUPPORTED => GetEffectiveRightsFromAclW(3) RegCreateKeyTransactedW(11) RegOpenKeyTransactedW(7) RegRenameKey(3) InitiateShutdownW(5)
        RegLoadKeyW(3) RegUnLoadKeyW(2);
    // Handles sind hier immer 64 Bit breit, bei 32 Bit also zwei Wörter.
    u32 = NOT_SUPPORTED => RegisterTraceGuidsW(8)
        TraceEvent(3) UnregisterTraceGuids(2);
    // Ablaufprotokolle anlegen, steuern und auswerten
    u32 = NOT_SUPPORTED => StartTraceW(3) ControlTraceW(5) EnableTrace(6) ProcessTrace(4) CloseTrace(2) TraceSetInformation(5) TraceQueryInformation(6) EnableTraceEx2(11);
    u32 = NOT_SUPPORTED => EnumerateTraceGuids(3);
    // Eigene Zähler für die Leistungsüberwachung
    u32 = NOT_SUPPORTED => PerfStartProviderEx(3) PerfStopProvider(1) PerfSetCounterSetInfo(3) PerfSetCounterRefValue(4) PerfDeleteInstance(2);
    u64 = 0 => PerfCreateInstance(4);
    nt::Full = nt::Full::MAX => GetTraceLoggerHandle(1) OpenTraceW(1);
    u32 = 0 => GetTraceEnableFlags(2);
    u8 = 0 => GetTraceEnableLevel(2);
}
/// Gespeichert ist nichts, also passt auch nichts auf die Suche.
#[bridge::export]
pub unsafe extern "system" fn CredEnumerateW(_filter: *const u16, _flags: u32, count: *mut u32, list: *mut nt::Word) -> i32 {
    if count.is_null() || list.is_null() {
        return fail(87); // ERROR_INVALID_PARAMETER
    }
    count.write(0);
    list.write(0);
    fail(1168) // ERROR_NOT_FOUND
}
/// How long each kind of password may be kept. Here none of them is kept at all.
#[bridge::export]
pub unsafe extern "system" fn CredGetSessionTypes(count: u32, longest: *mut u32) -> i32 {
    if longest.is_null() {
        return fail(87);
    }
    (0..count as usize).for_each(|i| longest.add(i).write(0));
    1
}
/// Gelesen wurde nie etwas, also gibt es auch nichts freizugeben.
#[bridge::export]
pub extern "system" fn CredFree(_block: *mut u8) {}

/// Eine Nummer, die bis zum Neustart kein zweites Mal vorkommt
#[bridge::export]
pub unsafe extern "system" fn AllocateLocallyUniqueId(id: *mut [u32; 2]) -> i32 {
    if id.is_null() {
        return fail(998); // ERROR_NOACCESS
    }
    let mut random = [0u8; 8];
    if SystemFunction036(random.as_mut_ptr(), 8) == 0 {
        return fail(NOT_SUPPORTED);
    }
    // Die kleinen Nummern gehören den Privilegien.
    id.write_unaligned([u32::from_le_bytes([random[0], random[1], random[2], random[3] | 1]), u32::from_le_bytes([random[4], random[5], random[6], random[7] & 0x7f])]);
    1
}
/// HW_PROFILE_INFOW
#[repr(C)]
pub struct Profile {
    dock: u32,
    guid: [u16; 39],
    name: [u16; 80],
}
/// Programme nehmen die Kennung gern, um einen PC wiederzuerkennen. Hier ist sie auf jedem gleich, wie auf vielen mit Windows auch.
#[bridge::export]
pub unsafe extern "system" fn GetCurrentHwProfileW(profile: *mut Profile) -> i32 {
    if profile.is_null() {
        return fail(87);
    }
    let mut new = Profile { dock: 1, guid: [0; 39], name: [0; 80] };
    new.guid.iter_mut().zip("{846ee340-7039-11de-9d20-806e6f6e6963}".encode_utf16()).for_each(|(to, unit)| *to = unit);
    new.name.iter_mut().zip("NyuOS".encode_utf16()).for_each(|(to, unit)| *to = unit);
    profile.write_unaligned(new);
    1
}
