// SPDX-License-Identifier: GPL-2.0-or-later
//! Farbprofile zum Mitgeben (`IWICColorContext`). Gerechnet wird damit noch nicht.
use crate::*;

const CONTEXT: Guid = guid(0x3c61_3a02, 0x34b2, 0x44ea, [0x9a, 0x7c, 0x45, 0xae, 0xa9, 0xc6, 0xfd, 0x6d]);
enum Content {
    Nothing,
    Profile(Vec<u8>),
    Number(u32),
}
pub struct Context(Mutex<Content>);
impl Default for Context {
    fn default() -> Self {
        Context(Mutex::new(Content::Nothing))
    }
}
kind!(Context, [CONTEXT], 9, [from_file, from_memory, from_number, kind_of, bytes, number]);
unsafe fn begin(this: This<Context>, new: Content) -> u32 {
    let mut content = (*this).inner.0.lock();
    // Dieselbe Art darf man noch einmal setzen, eine andere nicht mehr.
    if !matches!((&*content, &new), (Content::Nothing, _) | (Content::Profile(_), Content::Profile(_)) | (Content::Number(_), Content::Number(_))) {
        return WRONG_STATE;
    }
    *content = new;
    OK
}
unsafe extern "system" fn from_file(this: This<Context>, name: *const u16) -> u32 {
    if name.is_null() {
        return INVALID;
    }
    let stream = stream::new();
    let status = com::method::<unsafe extern "system" fn(*mut (), *const u16, u32) -> u32>(stream.raw() as u64, 15)(stream.raw(), name, 0x8000_0000);
    if status as i32 >= 0 { stream::rest(stream.raw()).map_or_else(|error| error, |bytes| begin(this, Content::Profile(bytes))) } else { status }
}
unsafe extern "system" fn from_memory(this: This<Context>, data: *const u8, count: u32) -> u32 {
    if data.is_null() {
        return INVALID;
    }
    begin(this, Content::Profile(core::slice::from_raw_parts(data, count as usize).to_vec()))
}
unsafe extern "system" fn from_number(this: This<Context>, number: u32) -> u32 {
    begin(this, Content::Number(number))
}
unsafe extern "system" fn kind_of(this: This<Context>, result: *mut u32) -> u32 {
    put(result, match *(*this).inner.0.lock() { Content::Nothing => 0, Content::Profile(_) => 1, Content::Number(_) => 2 })
}
unsafe extern "system" fn bytes(this: This<Context>, room: u32, buffer: *mut u8, done: *mut u32) -> u32 {
    if done.is_null() {
        return INVALID;
    }
    let Content::Profile(profile) = &*(*this).inner.0.lock() else { return NOT_READY };
    done.write(profile.len() as u32);
    if buffer.is_null() {
        return OK;
    }
    if (room as usize) < profile.len() {
        return BUFFER;
    }
    core::ptr::copy_nonoverlapping(profile.as_ptr(), buffer, profile.len());
    OK
}
unsafe extern "system" fn number(this: This<Context>, result: *mut u32) -> u32 {
    let Content::Number(number) = *(*this).inner.0.lock() else { return NOT_READY };
    put(result, number)
}
