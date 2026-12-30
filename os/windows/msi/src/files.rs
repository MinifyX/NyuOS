// SPDX-License-Identifier: GPL-2.0-or-later
//! Dateien lesen und schreiben
use alloc::{string::String, sync::Arc, vec::Vec};
use client::{kernel32::*, last_error, Overlapped, NO_HANDLE};
use core::ptr::null_mut;
use verbund::{Fault, Result, Source};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn SetFilePointerEx(file: u64, distance: nt::FullSigned, new: *mut nt::Full, from: u32) -> i32;
    fn SetEndOfFile(file: u64) -> i32;
    fn FlushFileBuffers(file: u64) -> i32;
}
pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
pub struct File(pub u64);
impl Drop for File {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}
fn last() -> Fault {
    Fault(match last_error() {
        112 => Fault::FULL.0,
        5 | 19 | 32 => Fault::DENIED.0,
        _ => Fault::READ.0,
    })
}
pub const READ: u32 = 0x8000_0000;
pub const WRITE: u32 = 0x4000_0000;
pub const OPEN: u32 = 3;
pub const CREATE: u32 = 2;
impl File {
    /// Der Fehler ist die Zahl, die Windows dafür hat. Andere dürfen nur lesen.
    pub fn open(path: &str, access: u32, how: u32) -> core::result::Result<File, u32> {
        File::shared(path, access, how, 1)
    }
    pub fn shared(path: &str, access: u32, how: u32, share: u32) -> core::result::Result<File, u32> {
        match unsafe { CreateFileW(wide(path).as_ptr(), access, share, 0, how, 0x80, 0) } {
            NO_HANDLE => Err(last_error()),
            file => Ok(File(file)),
        }
    }
}
impl Source for File {
    fn size(&self) -> Result<u64> {
        let mut size = 0;
        unsafe { if GetFileSizeEx(self.0, &mut size) != 0 { Ok(size) } else { Err(last()) } }
    }
    fn read(&self, place: u64, target: &mut [u8]) -> Result<usize> {
        const END_OF_FILE: u32 = 38;
        let mut done = 0;
        while done < target.len() {
            let from = place + done as u64;
            let mut place = Overlapped { offset: [from as u32, (from >> 32) as u32], ..Default::default() };
            let mut count = 0;
            let length = (target.len() - done).min(1 << 24) as u32;
            if unsafe { ReadFile(self.0, target[done..].as_mut_ptr(), length, &mut count, &raw mut place as u64) } == 0 && last_error() != END_OF_FILE {
                return Err(last());
            }
            if count == 0 {
                break;
            }
            done += count as usize;
        }
        Ok(done)
    }
    fn write(&self, place: u64, data: &[u8]) -> Result<()> {
        for (at, part) in data.chunks(1 << 24).enumerate() {
            let to = place + ((at as u64) << 24);
            let mut place = Overlapped { offset: [to as u32, (to >> 32) as u32], ..Default::default() };
            let mut count = 0;
            if unsafe { WriteFile(self.0, part.as_ptr(), part.len() as u32, &mut count, &raw mut place as u64) } == 0 {
                return Err(last());
            }
            if count as usize != part.len() {
                return Err(Fault::FULL);
            }
        }
        Ok(())
    }
    fn resize(&self, size: u64) -> Result<()> {
        if unsafe { SetFilePointerEx(self.0, size as i64, null_mut(), 0) != 0 && SetEndOfFile(self.0) != 0 } { Ok(()) } else { Err(last()) }
    }
    fn flush(&self) -> Result<()> {
        if unsafe { FlushFileBuffers(self.0) } != 0 { Ok(()) } else { Err(last()) }
    }
}
pub fn source(path: &str, access: u32, how: u32) -> core::result::Result<Arc<dyn Source>, u32> {
    File::open(path, access, how).map(|file| Arc::new(file) as Arc<dyn Source>)
}
/// Eine ganze Datei. Größer als `most` darf sie nicht sein.
pub fn read(path: &str, most: u64) -> Option<Vec<u8>> {
    let file = File::open(path, READ, OPEN).ok()?;
    let size = file.size().ok().filter(|&size| size <= most)?;
    let mut data = alloc::vec![0; size as usize];
    let count = file.read(0, &mut data).ok()?;
    data.truncate(count);
    Some(data)
}
pub fn write(path: &str, data: &[u8]) -> bool {
    File::open(path, WRITE, CREATE).is_ok_and(|file| file.write(0, data).is_ok())
}
/// Ein Pfad, wie ihn das Programm meint, vom aktuellen Ordner aus
pub fn full(path: &str) -> String {
    let (name, mut buffer) = (wide(path), [0u16; 1024]);
    match unsafe { GetFullPathNameW(name.as_ptr(), 1024, buffer.as_mut_ptr(), null_mut()) } as usize {
        length @ 1..1024 => String::from_utf16_lossy(&buffer[..length]),
        _ => path.into(),
    }
}
