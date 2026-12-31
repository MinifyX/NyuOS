// SPDX-License-Identifier: GPL-2.0-or-later
//! `IWICStream`: ein Strom über einem anderen, über einer Datei oder über Speicher vom Programm. Und das Lesen fremder Ströme.
use crate::*;
use com::{SEQUENTIAL, STREAM};

const OWN_STREAM: Guid = guid(0x135f_f860, 0x22b7, 0x4ddf, [0xb0, 0xf6, 0x21, 0x8f, 0x4f, 0x29, 0x9a, 0x43]);
const TOO_FAR: u32 = 0x8007_0216; // Überlauf
#[bridge::import]
#[link(name = "shlwapi", kind = "raw-dylib")]
extern "system" {
    fn SHCreateStreamOnFileEx(name: *const u16, mode: u32, attributes: u32, create: i32, template: u64, result: *mut u64) -> u32;
}

enum Below {
    None,
    Memory { start: *mut u8, size: usize, at: usize },
    /// Vielleicht nur ein Stück davon: Anfang und Länge
    Other(Held, Option<(u64, u64)>),
}
pub struct Stream(Mutex<Below>);
kind!(Stream, [OWN_STREAM, STREAM, SEQUENTIAL], 18, [read, write, seek, set_size, copy_to, commit, revert, lock_region, lock_region, stat, clone,
    over_stream, over_file, over_memory, over_part]);
pub fn new() -> Ref<Stream> {
    Ref::new(Stream(Mutex::new(Below::None)))
}

type Move = unsafe extern "system" fn(*mut (), *mut u8, u32, *mut u32) -> u32;
unsafe fn seek_in(stream: &Held, to: i64, from: u32) -> Result<u64, u32> {
    let mut place = 0;
    check(stream.method::<unsafe extern "system" fn(*mut (), i64, u32, *mut u64) -> u32>(5)(stream.raw(), to, from, &mut place)).map(|()| place)
}
/// Alles ab der Stelle, an der der Strom gerade steht
pub unsafe fn rest(stream: *mut ()) -> Result<Vec<u8>, u32> {
    let stream = Held::new(stream);
    let (mut all, mut part) = (Vec::new(), vec![0u8; 1 << 16]);
    loop {
        let mut count = 0;
        check(stream.method::<Move>(3)(stream.raw(), part.as_mut_ptr(), part.len() as u32, &mut count))?;
        if count == 0 {
            return Ok(all);
        }
        if all.len() > source::MOST_BYTES || all.try_reserve(count as usize).is_err() {
            return Err(NO_MEMORY);
        }
        all.extend_from_slice(&part[..(count as usize).min(part.len())]);
    }
}
pub unsafe fn write_all(stream: &Held, data: &[u8]) -> Result<(), u32> {
    for part in data.chunks(1 << 20) {
        let mut done = 0;
        check(stream.method::<Move>(4)(stream.raw(), part.as_ptr().cast_mut(), part.len() as u32, &mut done))?;
        if done as usize != part.len() {
            return Err(NOT_WRITTEN);
        }
    }
    Ok(())
}

unsafe fn transfer(this: This<Stream>, data: *mut u8, count: u32, done: *mut u32, writes: bool) -> u32 {
    if data.is_null() && count != 0 {
        return INVALID;
    }
    if !done.is_null() {
        done.write(0);
    }
    let mut below = (*this).inner.0.lock();
    match &mut *below {
        Below::None => NOT_READY,
        Below::Memory { start, size, at } => {
            let part = (count as usize).min(size.saturating_sub(*at));
            // Der Speicher wächst nicht. Was nicht ganz hineinpasst, wird gar nicht geschrieben.
            if writes && part < count as usize {
                return NOT_WRITTEN;
            }
            let place = start.add(*at);
            if writes { core::ptr::copy(data, place, part) } else { core::ptr::copy(place, data, part) }
            *at += part;
            if !done.is_null() {
                done.write(part as u32);
            }
            OK
        }
        Below::Other(stream, piece) => {
            let mut count = count;
            if let Some((start, length)) = *piece {
                match seek_in(stream, 0, 1) {
                    Ok(place) => count = u64::from(count).min((start + length).saturating_sub(place)) as u32,
                    Err(error) => return error,
                }
            }
            stream.method::<Move>(if writes { 4 } else { 3 })(stream.raw(), data, count, done)
        }
    }
}
unsafe extern "system" fn read(this: This<Stream>, data: *mut u8, count: u32, done: *mut u32) -> u32 {
    transfer(this, data, count, done, false)
}
unsafe extern "system" fn write(this: This<Stream>, data: *mut u8, count: u32, done: *mut u32) -> u32 {
    transfer(this, data, count, done, true)
}
unsafe extern "system" fn seek(this: This<Stream>, to: i64, from: u32, result: *mut u64) -> u32 {
    let mut below = (*this).inner.0.lock();
    let place = match &mut *below {
        Below::None => return NOT_READY,
        Below::Memory { size, at, .. } => {
            let base = match from { 0 => 0, 1 => *at as i64, 2 => *size as i64, _ => return INVALID };
            let Some(place) = base.checked_add(to).filter(|place| (0..=*size as i64).contains(place)) else { return TOO_FAR };
            *at = place as usize;
            place as u64
        }
        Below::Other(stream, None) => match seek_in(stream, to, from) {
            Ok(place) => place,
            Err(error) => return error,
        },
        Below::Other(stream, Some((start, length))) => {
            let base = match from { 0 => Ok(0), 1 => seek_in(stream, 0, 1).map(|place| place.saturating_sub(*start) as i64), 2 => Ok(*length as i64), _ => return INVALID };
            let place = base.and_then(|base| base.checked_add(to).filter(|place| (0..=*length as i64).contains(place)).ok_or(TOO_FAR));
            match place.and_then(|place| seek_in(stream, *start as i64 + place, 0).map(|_| place as u64)) {
                Ok(place) => place,
                Err(error) => return error,
            }
        }
    };
    if !result.is_null() {
        result.write_unaligned(place);
    }
    OK
}
/// Reicht an den Strom darunter weiter, über Speicher gibt es das nicht.
unsafe fn pass(this: This<Stream>, call: impl FnOnce(&Held) -> u32) -> u32 {
    let stream = match &*(*this).inner.0.lock() {
        Below::None => return NOT_READY,
        Below::Other(stream, None) => stream.clone(),
        _ => return com::NOT_IMPLEMENTED,
    };
    call(&stream)
}
unsafe extern "system" fn set_size(this: This<Stream>, size: u64) -> u32 {
    pass(this, |stream| stream.method::<unsafe extern "system" fn(*mut (), u64) -> u32>(6)(stream.raw(), size))
}
unsafe extern "system" fn copy_to(this: This<Stream>, target: *mut (), length: u64, got: *mut nt::Full, put: *mut nt::Full) -> u32 {
    com::pour(this as u64, target as u64, length, got, put)
}
unsafe extern "system" fn commit(this: This<Stream>, flags: u32) -> u32 {
    if matches!(&*(*this).inner.0.lock(), Below::Memory { .. }) {
        return OK;
    }
    pass(this, |stream| stream.method::<unsafe extern "system" fn(*mut (), u32) -> u32>(8)(stream.raw(), flags))
}
unsafe extern "system" fn revert(this: This<Stream>) -> u32 {
    pass(this, |stream| stream.method::<unsafe extern "system" fn(*mut ()) -> u32>(9)(stream.raw()))
}
unsafe extern "system" fn lock_region(_this: This<Stream>, _start: u64, _length: u64, _kind: u32) -> u32 {
    com::NOT_IMPLEMENTED
}
unsafe extern "system" fn stat(this: This<Stream>, result: *mut com::StreamState, flags: u32) -> u32 {
    if result.is_null() {
        return INVALID;
    }
    let size = match &*(*this).inner.0.lock() {
        Below::Memory { size, .. } => Some(*size as u64),
        Below::Other(_, Some((_, length))) => Some(*length),
        _ => None,
    };
    if let Some(size) = size {
        result.write(com::StreamState { kind: 2, size, ..Default::default() });
        return OK;
    }
    pass(this, |stream| stream.method::<unsafe extern "system" fn(*mut (), *mut com::StreamState, u32) -> u32>(12)(stream.raw(), result, flags))
}
unsafe extern "system" fn clone(this: This<Stream>, result: *mut *mut ()) -> u32 {
    pass(this, |stream| stream.method::<unsafe extern "system" fn(*mut (), *mut *mut ()) -> u32>(13)(stream.raw(), result))
}
/// Nur einmal, danach steht fest, worüber er liegt.
unsafe fn begin(this: This<Stream>, new: impl FnOnce() -> Result<Below, u32>) -> u32 {
    let mut below = (*this).inner.0.lock();
    if !matches!(*below, Below::None) {
        return WRONG_STATE;
    }
    answer(new().map(|new| *below = new))
}
unsafe extern "system" fn over_stream(this: This<Stream>, stream: *mut ()) -> u32 {
    begin(this, || if stream.is_null() { Err(INVALID) } else { Ok(Below::Other(Held::new(stream), None)) })
}
unsafe extern "system" fn over_file(this: This<Stream>, name: *const u16, access: u32) -> u32 {
    const WRITE: u32 = 0x4000_0000;
    begin(this, || {
        if name.is_null() {
            return Err(INVALID);
        }
        // Zum Lesen muss es die Datei geben, zum Schreiben entsteht sie neu.
        let writes = access & WRITE != 0;
        let mut stream = 0;
        check(SHCreateStreamOnFileEx(name, if writes { 0x1002 } else { 0x20 }, 0x80, writes.into(), 0, &mut stream))?;
        Ok(Below::Other(Held::taken(stream as *mut ()), None))
    })
}
unsafe extern "system" fn over_memory(this: This<Stream>, start: *mut u8, size: u32) -> u32 {
    begin(this, || if start.is_null() { Err(INVALID) } else { Ok(Below::Memory { start, size: size as usize, at: 0 }) })
}
unsafe extern "system" fn over_part(this: This<Stream>, stream: *mut (), start: u64, length: u64) -> u32 {
    begin(this, || {
        if stream.is_null() || start.checked_add(length).is_none_or(|end| end > i64::MAX as u64) {
            return Err(INVALID);
        }
        let stream = Held::new(stream);
        seek_in(&stream, start as i64, 0)?;
        Ok(Below::Other(stream, Some((start, length))))
    })
}
