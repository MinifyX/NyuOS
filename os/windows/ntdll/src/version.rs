// SPDX-License-Identifier: GPL-2.0-or-later
//! Als welches Windows sich das System ausgibt, und der Vergleich damit
use crate::*;

/// Haupt- und Nebenversion, Build. Dasselbe steht im PEB, siehe `start.rs`.
pub const VERSION: [u32; 3] = [10, 0, 19045];

/// OSVERSIONINFOEXW, hinter dem Text die Zusätze
#[repr(C)]
pub struct Version {
    size: u32,
    version: [u32; 3],
    platform: u32,
    text: [u16; 128],
    pack: [u16; 2],
    suite: u16,
    kind: u8,
    reserved: u8,
}
/// VER_SUITE_SINGLEUSERTS, VER_NT_WORKSTATION
const OWN: Version = Version { size: 284, version: VERSION, platform: 2, text: [0; 128], pack: [0; 2], suite: 0x100, kind: 1, reserved: 0 };

#[bridge::export]
pub unsafe extern "system" fn RtlGetVersion(info: *mut Version) -> Status {
    (*info).version = OWN.version;
    (*info).platform = OWN.platform;
    (*info).text[0] = 0;
    if (*info).size == OWN.size {
        ((*info).pack, (*info).suite, (*info).kind) = (OWN.pack, OWN.suite, OWN.kind);
    }
    Status::SUCCESS
}
#[bridge::export]
pub unsafe extern "system" fn RtlGetNtVersionNumbers(major: *mut u32, minor: *mut u32, build: *mut u32) {
    // Oben steht, dass es kein Probebau ist.
    for (place, value) in [(major, VERSION[0]), (minor, VERSION[1]), (build, VERSION[2] | 0xf000_0000)] {
        if !place.is_null() {
            place.write(value);
        }
    }
}
/// Für welche Art Gerät es ist. Edge bricht ab, wenn es diese Funktion nicht gibt.
#[bridge::export]
pub unsafe extern "system" fn RtlGetDeviceFamilyInfoEnum(version: *mut nt::Full, family: *mut u32, form: *mut u32) {
    const DESKTOP: u32 = 3;
    // Vier Zahlen mit je 16 Bit. Die letzte steht auch in der Registry als `UBR`, siehe `run.py`.
    if !version.is_null() {
        version.write_unaligned(VERSION.iter().chain(&[1]).fold(0, |all, &part| all << 16 | nt::Full::from(part)));
    }
    for (place, value) in [(family, DESKTOP), (form, 0)] {
        if !place.is_null() {
            place.write(value);
        }
    }
}
/// Je drei Bits für jede Angabe, oben ein Zeichen, dass überhaupt etwas drinsteht
#[bridge::export]
pub extern "system" fn VerSetConditionMask(mask: nt::Full, parts: u32, condition: u8) -> nt::Full {
    let highest = parts.checked_ilog2().filter(|&at| at < 8);
    highest.map_or(mask, |at| mask | nt::Full::from(condition & 7) << (3 * at) | 1 << 63)
}
#[bridge::export]
pub unsafe extern "system" fn RtlVerifyVersionInfo(wanted: *const Version, parts: u32, mask: nt::Full) -> Status {
    if parts == 0 || mask == 0 {
        return Status::INVALID_PARAMETER;
    }
    let wanted = &*wanted;
    let condition = |part: u32| (mask >> (3 * part) & 7) as u32;
    // 1 =, 2 >, 3 >=, 4 <, 5 <=
    let holds = |part, own: u32, wanted: u32| match condition(part) {
        1 => own == wanted,
        2 => own > wanted,
        3 => own >= wanted,
        4 => own < wanted,
        5 => own <= wanted,
        _ => false,
    };
    // Version und Service Pack zählen zusammen, die nächste Stelle erst bei Gleichstand davor. Es gilt die Bedingung der ersten
    // Stelle, nur nach „gleich“ hat die nächste ihre eigene. So an echtem Windows mit allen Bedingungen gemessen.
    let steps = [(1, OWN.version[0], wanted.version[0]), (0, OWN.version[1], wanted.version[1]),
        (5, OWN.pack[0].into(), wanted.pack[0].into()), (4, OWN.pack[1].into(), wanted.pack[1].into())];
    let (mut fits, mut ruling) = (true, 1);
    for (part, own, wanted) in steps.into_iter().filter(|(part, ..)| parts >> part & 1 != 0) {
        if ruling == 1 {
            ruling = condition(part);
        }
        fits = match ruling {
            2 | 3 if own > wanted => true,
            4 | 5 if own < wanted => true,
            _ if own != wanted => false,
            // Alles gleich: Nur bei der letzten Stelle muss die Bedingung das auch hergeben.
            _ => part != 4 || matches!(ruling, 1 | 3 | 5),
        };
        if own != wanted {
            break;
        }
    }
    let single = [(2, OWN.version[2], wanted.version[2]), (3, OWN.platform, wanted.platform), (7, OWN.kind.into(), wanted.kind.into())];
    fits &= single.into_iter().all(|(part, own, wanted)| parts >> part & 1 == 0 || holds(part, own, wanted));
    if parts >> 6 & 1 != 0 {
        fits &= match condition(6) {
            6 => OWN.suite & wanted.suite == wanted.suite,
            7 => OWN.suite & wanted.suite != 0,
            _ => false,
        };
    }
    if fits { Status::SUCCESS } else { Status::REVISION_MISMATCH }
}
