// SPDX-License-Identifier: GPL-2.0-or-later
//! AppContainer: Fähigkeiten, Token und das, was ein Programm darin beim Start braucht. Die Profile liegen in `userenv`.
use crate::*;
use core::ptr::{copy_nonoverlapping, null, null_mut};
use nt::{access::*, NativeText, CURRENT_PROCESS, TOKEN_APP_CONTAINER_SID, TOKEN_CAPABILITIES, TOKEN_IS_LESS_PRIVILEGED};

const NOT_FOUND: u32 = 2;
const NOT_APPCONTAINER: u32 = 4250;

/// SECURITY_CAPABILITIES
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Capabilities {
    pub container: *const u8,
    pub list: *const [Word; 2],
    pub count: u32,
    reserved: u32,
}

unsafe fn give_bytes(data: &[u8]) -> *mut u8 {
    let place = RtlAllocateHeap(client::heap(), 0, data.len());
    if !place.is_null() {
        copy_nonoverlapping(data.as_ptr(), place, data.len());
    }
    place
}
/// Zeiger auf eine Liste mit einer einzigen Kennung. Freigeben muss der Aufrufer beides.
unsafe fn list_of(sid: &[u8]) -> *mut *mut u8 {
    let place = give_bytes(sid);
    give_bytes(&(place as Word).to_le_bytes()).cast()
}
/// Aus dem Namen einer Fähigkeit die Kennung und die der Gruppe dazu, die nur Dienste brauchen
#[bridge::export]
pub unsafe extern "system" fn DeriveCapabilitySidsFromName(name: *const u16, groups: *mut *mut *mut u8, group_count: *mut u32, sids: *mut *mut *mut u8,
    sid_count: *mut u32) -> i32 {
    if name.is_null() || groups.is_null() || group_count.is_null() || sids.is_null() || sid_count.is_null() {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let (mut group, mut own) = ([0u8; 68], [0u8; 68]);
    let status = RtlDeriveCapabilitySidsFromName(&NativeText::new(text::slice(name)), group.as_mut_ptr(), own.as_mut_ptr());
    if status != Status::SUCCESS {
        return done(status);
    }
    groups.write(list_of(bytes(group.as_ptr())));
    sids.write(list_of(bytes(own.as_ptr())));
    group_count.write(1);
    sid_count.write(1);
    1
}

/// Das Token des Prozesses oder ein genanntes
struct Held(u64, bool);
impl Drop for Held {
    fn drop(&mut self) {
        if self.1 {
            unsafe { NtClose(self.0) };
        }
    }
}
unsafe fn held(token: u64, access: u32) -> Result<Held, Status> {
    if token != 0 {
        return Ok(Held(token, false));
    }
    let mut own = 0;
    match NtOpenProcessToken(CURRENT_PROCESS, access, &mut own) {
        Status::SUCCESS => Ok(Held(own, true)),
        status => Err(status),
    }
}
unsafe fn about(token: u64, class: u32) -> Result<Vec<u64>, Status> {
    let token = held(token, TOKEN_QUERY)?;
    let mut data = alloc::vec![0u64; 32];
    loop {
        let mut needed = 0;
        match NtQueryInformationToken(token.0, class, data.as_mut_ptr().cast(), 8 * data.len() as u32, &mut needed) {
            Status::SUCCESS => return Ok(data),
            Status::BUFFER_TOO_SMALL if needed as usize > 8 * data.len() => data.resize((needed as usize).div_ceil(8), 0),
            status => return Err(status),
        }
    }
}
unsafe fn length(sid: *const u8) -> usize {
    8 + 4 * usize::from(sid.add(1).read())
}
unsafe fn bytes<'a>(sid: *const u8) -> &'a [u8] {
    core::slice::from_raw_parts(sid, length(sid))
}
/// Hat es diese Fähigkeit? Wer in keinem Container steckt, hat wie bei Windows alle.
#[bridge::export]
pub unsafe extern "system" fn CheckTokenCapability(token: u64, wanted: *const u8, has: *mut i32) -> i32 {
    if wanted.is_null() || has.is_null() {
        return fail(ERROR_INVALID_PARAMETER);
    }
    match (about(token, TOKEN_APP_CONTAINER_SID), about(token, TOKEN_CAPABILITIES)) {
        (Ok(own), Ok(list)) => {
            let mut all = list[1..].chunks_exact(2).take(list[0] as u32 as usize);
            has.write((own[0] == 0 || all.any(|entry| bytes(entry[0] as *const u8) == bytes(wanted))).into());
            1
        }
        (Err(status), _) | (_, Err(status)) => done(status),
    }
}
fn show(sid: &[u8]) -> alloc::string::String {
    let mut line = alloc::format!("S-1-{}", sid[7]);
    sid[8..].chunks_exact(4).for_each(|part| line += &alloc::format!("-{}", u32::from_le_bytes([part[0], part[1], part[2], part[3]])));
    line
}
/// Eine Kennung für genau einen Container: `S-1-15-2-` und sieben Teile
unsafe fn is_container(sid: *const u8) -> bool {
    !sid.is_null() && sid.read() == 1 && sid.add(1).read() == 8 && bytes(sid)[2..12] == [0, 0, 0, 0, 0, 15, 2, 0, 0, 0]
}
/// Der Ordner, in dem die Namen der Objekte eines Containers liegen
#[bridge::export]
pub unsafe extern "system" fn GetAppContainerNamedObjectPath(token: u64, sid: *const u8, size: u32, path: *mut u16, needed: *mut u32) -> i32 {
    let own;
    let sid = if sid.is_null() {
        own = match about(token, TOKEN_APP_CONTAINER_SID) {
            Ok(own) => own,
            Err(status) => return done(status),
        };
        own[0] as *const u8
    } else {
        sid
    };
    if !is_container(sid) {
        return fail(NOT_APPCONTAINER);
    }
    let full: Vec<u16> = alloc::format!("AppContainerNamedObjects\\{}\0", show(bytes(sid))).encode_utf16().collect();
    if !needed.is_null() {
        needed.write(full.len() as u32);
    }
    if path.is_null() || (size as usize) < full.len() {
        return fail(122);
    }
    copy_nonoverlapping(full.as_ptr(), path, full.len());
    1
}

/// Das Token im Container, noch ohne nachzusehen, ob es ein Profil dazu gibt
pub unsafe fn contain(token: u64, wanted: &Capabilities, strict: bool) -> Result<u64, u32> {
    if !is_container(wanted.container) {
        return Err(NOT_APPCONTAINER);
    }
    let token = held(token, TOKEN_DUPLICATE | TOKEN_QUERY).map_err(|status| RtlNtStatusToDosError(status))?;
    let mut new = 0;
    // Mehr als 128 lehnt der Kernel ab, das entscheidet er selbst.
    let list: Vec<[u64; 2]> = if wanted.list.is_null() { Vec::new() } else {
        (0..wanted.count.min(200) as usize).map(|i| wanted.list.add(i).read_unaligned().map(u64::from)).collect()
    };
    let start = if wanted.list.is_null() { null() } else { list.as_ptr() };
    match NtCreateLowBoxToken(&mut new, token.0, TOKEN_ALL, null(), wanted.container, wanted.count, start, 0, null()) {
        Status::SUCCESS => {}
        status => return Err(RtlNtStatusToDosError(status)),
    }
    if strict && new != 0 {
        let status = NtSetInformationToken(new, TOKEN_IS_LESS_PRIVILEGED, (&raw const YES).cast(), 4);
        if status != Status::SUCCESS {
            NtClose(new);
            return Err(RtlNtStatusToDosError(status));
        }
    }
    Ok(new)
}
static YES: u32 = 1;
#[bridge::export]
pub unsafe extern "system" fn CreateAppContainerToken(token: u64, wanted: *const Capabilities, new: *mut u64) -> i32 {
    if wanted.is_null() || new.is_null() {
        return fail(ERROR_INVALID_PARAMETER);
    }
    match contain(token, &*wanted, false) {
        Ok(token) => {
            new.write(token);
            1
        }
        Err(error) => fail(error),
    }
}
/// Der Ordner des Profils. Ohne eines startet wie bei Windows nichts in dem Container.
pub unsafe fn folder(sid: *const u8) -> Result<Vec<u16>, u32> {
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let library = module::LoadLibraryW(wide("userenv.dll").as_ptr());
    let find = if library == 0 { 0 } else { module::GetProcAddress(library, c"GetAppContainerFolderPath".as_ptr().cast()) };
    if find == 0 {
        return Err(NOT_FOUND);
    }
    let find: extern "system" fn(*const u16, *mut *mut u16) -> i32 = core::mem::transmute(find as usize);
    let mut path = null_mut();
    if find(wide(&show(bytes(sid))).as_ptr(), &mut path) != 0 {
        return Err(NOT_FOUND);
    }
    let folder = text::slice(path).to_vec();
    RtlFreeHeap(client::heap(), 0, path.cast());
    Ok(folder)
}
