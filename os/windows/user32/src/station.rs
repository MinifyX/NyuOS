// SPDX-License-Identifier: GPL-2.0-or-later
//! Fensterstationen und Desktops. Browser stecken ihre Hilfsprozesse in eigene, damit die vom Bildschirm nichts mitbekommen.
//! Anzeigen lässt sich nur der erste, umgeschaltet wird nie.
use crate::*;
use nt::{window::*, Text};

const ERROR_INVALID_HANDLE: u32 = 6;
pub const ERROR_NOT_SUPPORTED: u32 = 50;
const ERROR_NOT_ENOUGH_ROOM: u32 = 122;
const UOI_FLAGS: i32 = 1;
const UOI_NAME: i32 = 2;
const UOI_TYPE: i32 = 3;
/// Ob Windows Abstürze in `TIMERPROC` verschluckt
const UOI_TIMER_EXCEPTIONS: i32 = 7;

type EachName = unsafe extern "system" fn(*const u16, nt::SignedWord) -> i32;
type EachNameA = unsafe extern "system" fn(*const u8, nt::SignedWord) -> i32;
type EachWindow = unsafe extern "system" fn(nt::Word, nt::SignedWord) -> i32;

unsafe fn text(text: *const u16) -> Option<Vec<u16>> {
    (!text.is_null()).then(|| slice(text).to_vec())
}
unsafe fn text_a(text: *const u8) -> Option<Vec<u16>> {
    (!text.is_null()).then(|| wide(text))
}
unsafe fn open(name: Option<Vec<u16>>, access: u32, flags: u32) -> u64 {
    let mut handle = 0;
    let name = name.as_deref().map(Text::new);
    let name = name.as_ref().map_or(core::ptr::null(), |name| &raw const *name);
    if done(NyuOpenPlace(&mut handle, access, name, flags)) != 0 { handle } else { 0 }
}
fn inherits(inherit: i32) -> u32 {
    if inherit != 0 { PLACE_INHERIT } else { 0 }
}
/// SECURITY_ATTRIBUTES
unsafe fn inherits_by(security: u64) -> u32 {
    inherits(client::inherits(security).into())
}

#[bridge::export]
pub unsafe extern "system" fn GetProcessWindowStation() -> u64 {
    let mut handle = 0;
    if done(NyuQueryPlace(&mut handle, 0)) != 0 { handle } else { 0 }
}
#[bridge::export]
pub unsafe extern "system" fn SetProcessWindowStation(station: u64) -> i32 {
    done(NyuSetPlace(station, 0, core::ptr::null_mut()))
}
#[bridge::export]
pub unsafe extern "system" fn CreateWindowStationW(name: *const u16, flags: u32, access: u32, security: u64) -> u64 {
    const CREATE_ONLY: u32 = 1;
    match flags {
        0 => open(text(name), access, PLACE_CREATE | inherits_by(security)),
        CREATE_ONLY => fail(ERROR_NOT_SUPPORTED) as u64,
        _ => fail(ERROR_INVALID_PARAMETER) as u64,
    }
}
#[bridge::export]
pub unsafe extern "system" fn CreateWindowStationA(name: *const u8, flags: u32, access: u32, security: u64) -> u64 {
    let name = text_a(name).map(zero);
    CreateWindowStationW(name.as_ref().map_or(core::ptr::null(), |name| name.as_ptr()), flags, access, security)
}
#[bridge::export]
pub unsafe extern "system" fn OpenWindowStationW(name: *const u16, inherit: i32, access: u32) -> u64 {
    open(text(name), access, inherits(inherit))
}
#[bridge::export]
pub unsafe extern "system" fn OpenWindowStationA(name: *const u8, inherit: i32, access: u32) -> u64 {
    open(text_a(name), access, inherits(inherit))
}
#[bridge::export]
pub unsafe extern "system" fn CloseWindowStation(station: u64) -> i32 {
    done(NyuClosePlace(station, 0))
}

unsafe fn create_desktop(name: Option<Vec<u16>>, device: u64, mode: u64, flags: u32, access: u32, security: u64) -> u64 {
    // Das eine Merkmal erlaubt Haken aus fremden Konten. Die gibt es bei uns ohnehin nicht.
    if device != 0 || mode != 0 || flags > 1 {
        return fail(ERROR_INVALID_PARAMETER) as u64;
    }
    open(name, access, PLACE_DESKTOP | PLACE_CREATE | inherits_by(security))
}
#[bridge::export]
pub unsafe extern "system" fn CreateDesktopW(name: *const u16, device: u64, mode: u64, flags: u32, access: u32, security: u64) -> u64 {
    create_desktop(text(name), device, mode, flags, access, security)
}
#[bridge::export]
pub unsafe extern "system" fn CreateDesktopA(name: *const u8, device: u64, mode: u64, flags: u32, access: u32, security: u64) -> u64 {
    create_desktop(text_a(name), device, mode, flags, access, security)
}
/// `heap` in KB. Fenster brauchen bei uns keinen gemeinsamen Speicher, also gibt es nichts einzustellen.
#[bridge::export]
pub unsafe extern "system" fn CreateDesktopExW(name: *const u16, device: u64, mode: u64, flags: u32, access: u32, security: u64,
    _heap: u32, reserved: u64) -> u64 {
    if reserved != 0 {
        return fail(ERROR_INVALID_PARAMETER) as u64;
    }
    create_desktop(text(name), device, mode, flags, access, security)
}
#[bridge::export]
pub unsafe extern "system" fn OpenDesktopW(name: *const u16, flags: u32, inherit: i32, access: u32) -> u64 {
    if flags > 1 {
        return fail(ERROR_INVALID_PARAMETER) as u64;
    }
    open(text(name), access, PLACE_DESKTOP | inherits(inherit))
}
#[bridge::export]
pub unsafe extern "system" fn OpenDesktopA(name: *const u8, flags: u32, inherit: i32, access: u32) -> u64 {
    if flags > 1 {
        return fail(ERROR_INVALID_PARAMETER) as u64;
    }
    open(text_a(name), access, PLACE_DESKTOP | inherits(inherit))
}
/// Der, auf dem gerade getippt wird. Beim Sperrbild gibt es keinen.
#[bridge::export]
pub unsafe extern "system" fn OpenInputDesktop(flags: u32, inherit: i32, access: u32) -> u64 {
    if flags > 1 {
        return fail(ERROR_INVALID_PARAMETER) as u64;
    }
    open(None, access, PLACE_DESKTOP | PLACE_INPUT | inherits(inherit))
}
#[bridge::export]
pub unsafe extern "system" fn CloseDesktop(desktop: u64) -> i32 {
    done(NyuClosePlace(desktop, PLACE_DESKTOP))
}
#[bridge::export]
pub unsafe extern "system" fn GetThreadDesktop(thread: u32) -> u64 {
    let mut handle = 0;
    if thread == 0 {
        return fail(ERROR_INVALID_PARAMETER) as u64;
    }
    if done(NyuQueryPlace(&mut handle, thread)) != 0 { handle } else { 0 }
}
#[bridge::export]
pub unsafe extern "system" fn SetThreadDesktop(desktop: u64) -> i32 {
    let mut number = 0;
    if done(NyuSetPlace(desktop, PLACE_DESKTOP, &mut number)) == 0 {
        return 0;
    }
    state().queue().desk = number;
    1
}
/// Zu sehen ist nur der erste. Den zu zeigen ist keine Arbeit, einen anderen gibt es nicht.
#[bridge::export]
pub unsafe extern "system" fn SwitchDesktop(desktop: u64) -> i32 {
    let mut shown = 0u32;
    if done(NtUserGetObjectInformation(desktop, 6, (&raw mut shown).cast(), 4, core::ptr::null_mut())) == 0 {
        return fail(ERROR_INVALID_HANDLE);
    }
    if shown != 0 { 1 } else { fail(ERROR_NOT_SUPPORTED) }
}

#[bridge::export]
pub unsafe extern "system" fn GetUserObjectInformationW(object: u64, class: i32, buffer: *mut u8, size: u32, needed: *mut u32) -> i32 {
    done(NtUserGetObjectInformation(object, class as u32, buffer, size, needed))
}
#[bridge::export]
pub unsafe extern "system" fn GetUserObjectInformationA(object: u64, class: i32, buffer: *mut u8, size: u32, needed: *mut u32) -> i32 {
    if !matches!(class, UOI_NAME | UOI_TYPE) {
        return GetUserObjectInformationW(object, class, buffer, size, needed);
    }
    let mut text = [0u16; 256];
    if GetUserObjectInformationW(object, class, text.as_mut_ptr().cast(), 512, core::ptr::null_mut()) == 0 {
        return 0;
    }
    let mut name = narrow(&text[..text.iter().position(|&unit| unit == 0).unwrap_or(0)]);
    name.push(0);
    if !needed.is_null() {
        needed.write(name.len() as u32);
    }
    if name.len() > size as usize {
        return fail(ERROR_NOT_ENOUGH_ROOM);
    }
    core::ptr::copy_nonoverlapping(name.as_ptr(), buffer, name.len());
    1
}
/// Ändern lässt sich nur, ob es vererbt wird.
#[bridge::export]
pub unsafe extern "system" fn SetUserObjectInformationW(object: u64, class: i32, buffer: *const u32, size: u32) -> i32 {
    match class {
        UOI_FLAGS if size >= 12 => {
            let mut now = [0u32; 3];
            if GetUserObjectInformationW(object, UOI_FLAGS, (&raw mut now).cast(), 12, core::ptr::null_mut()) == 0 {
                return 0;
            }
            done(NtSetInformationObject(object, nt::OBJECT_HANDLE_FLAG_INFORMATION, [(buffer.read() != 0) as u8, 0].as_ptr(), 2))
        }
        // Hier wird nie etwas verschluckt.
        UOI_TIMER_EXCEPTIONS if size == 4 && object == nt::CURRENT_PROCESS && buffer.read() == 0 => 1,
        _ => fail(ERROR_INVALID_PARAMETER),
    }
}
#[bridge::export]
pub unsafe extern "system" fn SetUserObjectInformationA(object: u64, class: i32, buffer: *const u32, size: u32) -> i32 {
    SetUserObjectInformationW(object, class, buffer, size)
}

#[bridge::export]
pub unsafe extern "system" fn GetUserObjectSecurity(object: u64, parts: *const u32, descriptor: *mut u8, length: u32, needed: *mut u32) -> i32 {
    done(NtQuerySecurityObject(object, parts.read(), descriptor, length, needed))
}
#[bridge::export]
pub unsafe extern "system" fn SetUserObjectSecurity(object: u64, parts: *const u32, descriptor: *const u8) -> i32 {
    done(NtSetSecurityObject(object, parts.read(), client::for_kernel(descriptor as u64, &mut [0; 5]) as *const u8))
}

/// Alle Namen, je mit einer 0 dahinter
unsafe fn names(station: u64) -> Option<Vec<Vec<u16>>> {
    let (mut buffer, mut needed) = (Vec::new(), 0);
    loop {
        match NtUserBuildNameList(station, buffer.as_mut_ptr(), 2 * buffer.len() as u32, &mut needed) {
            // Zwischendurch kann einer dazukommen.
            Status::BUFFER_TOO_SMALL => buffer = alloc::vec![0u16; needed as usize / 2 + 64],
            Status::SUCCESS => break,
            status => {
                done(status);
                return None;
            }
        }
    }
    Some(buffer[..needed as usize / 2].split_inclusive(|&unit| unit == 0).map(<[u16]>::to_vec).collect())
}
unsafe fn each(station: u64, mut work: impl FnMut(Vec<u16>) -> i32) -> i32 {
    let Some(names) = names(station) else { return 0 };
    names.into_iter().map(&mut work).take_while(|&answer| answer != 0).count();
    1
}
/// Ohne Angabe die der eigenen Station
unsafe fn station_or_own(station: u64) -> u64 {
    if station == 0 { GetProcessWindowStation() } else { station }
}
#[bridge::export]
pub unsafe extern "system" fn EnumDesktopsW(station: u64, work: EachName, parameter: i64) -> i32 {
    each(station_or_own(station), |name| work(name.as_ptr(), parameter as nt::SignedWord))
}
#[bridge::export]
pub unsafe extern "system" fn EnumDesktopsA(station: u64, work: EachNameA, parameter: i64) -> i32 {
    each(station_or_own(station), |name| work(narrow(&name).as_ptr(), parameter as nt::SignedWord))
}
#[bridge::export]
pub unsafe extern "system" fn EnumWindowStationsW(work: EachName, parameter: i64) -> i32 {
    each(0, |name| work(name.as_ptr(), parameter as nt::SignedWord))
}
#[bridge::export]
pub unsafe extern "system" fn EnumWindowStationsA(work: EachNameA, parameter: i64) -> i32 {
    each(0, |name| work(narrow(&name).as_ptr(), parameter as nt::SignedWord))
}
/// Die äußeren Fenster dieses Programms auf einem Desktop, von vorn nach hinten. Andere Programme sieht man bei uns nicht.
#[bridge::export]
pub unsafe extern "system" fn EnumDesktopWindows(desktop: u64, work: EachWindow, parameter: i64) -> i32 {
    let (mut all, mut id) = (Vec::new(), 0);
    loop {
        if done(NyuFindWindow(&mut id, 0, core::ptr::null(), id, desktop)) == 0 {
            return 0;
        }
        if id == 0 {
            break;
        }
        all.push(u64::from(id) << 4);
    }
    if all.is_empty() {
        return 0; // ohne Fehler, wie bei Windows
    }
    all.into_iter().all(|window| work(window as nt::Word, parameter as nt::SignedWord) != 0).into()
}
#[bridge::export]
pub unsafe extern "system" fn EnumWindows(work: EachWindow, parameter: i64) -> i32 {
    set_last_error(0);
    // Ohne ein einziges Fenster ist es trotzdem gelungen.
    let mut id = 0;
    if NyuFindWindow(&mut id, 0, core::ptr::null(), 0, 0) == Status::SUCCESS && id == 0 { 1 } else { EnumDesktopWindows(0, work, parameter) }
}
