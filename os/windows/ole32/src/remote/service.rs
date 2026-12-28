// SPDX-License-Identifier: GPL-2.0-or-later
//! Klassen, die ein Dienst anbietet. COM startet ihn bei Bedarf und nimmt das Objekt nur aus genau diesem Dienst, sonst könnte sich ein anderes
//! Programm dafür ausgeben. Ob der Aufrufer ihn starten darf, entscheidet die Dienstverwaltung.
use super::*;

#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn OpenSCManagerW(machine: *const u16, database: *const u16, access: u32) -> u64;
    fn OpenServiceW(manager: u64, name: *const u16, access: u32) -> u64;
    fn StartServiceW(service: u64, count: u32, words: *const *const u16) -> i32;
    fn QueryServiceStatusEx(service: u64, level: u32, buffer: *mut [u32; 9], room: u32, needed: *mut u32) -> i32;
    fn CloseServiceHandle(handle: u64) -> i32;
}
const STOPPED: u32 = 1;

struct Handle(u64);
impl Handle {
    unsafe fn new(handle: u64) -> Result<Self, u32> {
        if handle == 0 { Err(failure()) } else { Ok(Handle(handle)) }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { CloseServiceHandle(self.0) };
    }
}
fn failure() -> u32 {
    0x8007_0000 | client::last_error() & 0xffff
}

pub struct Named {
    service: Vec<u16>,
    /// Was der Dienst beim Start mitbekommt
    words: Vec<Vec<u16>>,
}
/// Der Dienst, in dem diese Klasse laut Registry steckt
pub unsafe fn of(class: &Guid) -> Option<Named> {
    let app = setting(&format!(r"CLSID\{}", text(class)), "AppID").filter(|app| !app.is_empty())?;
    let path = format!(r"AppID\{}", String::from_utf16_lossy(&app));
    let service = setting(&path, "LocalService").filter(|name| !name.is_empty())?;
    let words = setting(&path, "ServiceParameters").unwrap_or_default();
    let words = words.split(|&c| c == u16::from(b' ')).filter(|word| !word.is_empty()).map(|word| word.iter().copied().chain([0]).collect()).collect();
    Some(Named { service: service.into_iter().chain([0]).collect(), words })
}
/// Holt das Klassenobjekt aus dem Dienst.
pub unsafe fn class(class: &Guid, interface: &Guid, named: &Named, result: *mut u64) -> u32 {
    match find(class, interface, named) {
        Ok(object) => {
            result.write(object);
            com::OK
        }
        Err(error) => error,
    }
}
unsafe fn find(class: &Guid, interface: &Guid, named: &Named) -> Result<u64, u32> {
    const CONNECT: u32 = 1;
    const START: u32 = 0x10;
    const QUERY: u32 = 4;
    let manager = Handle::new(OpenSCManagerW(core::ptr::null(), core::ptr::null(), CONNECT))?;
    let service = Handle::new(OpenServiceW(manager.0, named.service.as_ptr(), START | QUERY))?;
    let state = || {
        let mut status = [0; 9];
        if QueryServiceStatusEx(service.0, 0, &mut status, 36, &mut 0) == 0 { Err(failure()) } else { Ok(status[1]) }
    };
    let name = &named.service[..named.service.len() - 1];
    let end = GetTickCount64() + PATIENCE;
    let mut started = false;
    loop {
        // Bietet er die Klasse nur einmal an, kann ein anderer schneller sein.
        if let Some(peer) = station::find_in_service(class, name)? {
            match object::class(&peer, class, interface) {
                Err(CLASS_NOT_REGISTERED | station::UNAVAILABLE) => {}
                answer => return answer,
            }
        }
        if state()? == STOPPED {
            // Vielleicht endete er gerade erst, vom Aufruf davor. Einmal starten wir ihn selbst, danach ist er gescheitert.
            if core::mem::replace(&mut started, true) {
                return Err(SERVER_FAILED);
            }
            const ALREADY: u32 = 1056;
            let words: Vec<*const u16> = named.words.iter().map(|word| word.as_ptr()).collect();
            if StartServiceW(service.0, words.len() as u32, words.as_ptr()) == 0 && client::last_error() != ALREADY {
                return Err(failure());
            }
        }
        if GetTickCount64() >= end {
            return Err(SERVER_FAILED);
        }
        Sleep(20);
    }
}
