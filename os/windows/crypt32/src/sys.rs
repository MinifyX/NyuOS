// SPDX-License-Identifier: GPL-2.0-or-later
//! Dateien, Uhr und die Liste der Stammzertifikate
use alloc::{sync::Arc, vec::Vec};
use client::{kernel32::*, Mutex};
use zert::Roots;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetSystemTimeAsFileTime(time: *mut nt::Full);
    fn SetFilePointerEx(file: u64, move_by: nt::Full, place: *mut nt::Full, from: u32) -> i32;
}

/// Von 1601 bis 1970
const SECONDS: u64 = 11_644_473_600;
/// Sekunden seit 1970 als FILETIME und zurück
pub fn file_time(seconds: u64) -> u64 {
    (seconds + SECONDS) * 10_000_000
}
pub fn seconds(time: u64) -> u64 {
    (time / 10_000_000).saturating_sub(SECONDS)
}
pub fn now() -> u64 {
    let mut time = nt::Full::default();
    unsafe { GetSystemTimeAsFileTime(&mut time) };
    seconds(time)
}

/// Eine Datei zum Lesen. Gehört sie dem Programm, steht sie danach wieder dort, wo sie stand.
pub struct File {
    handle: u64,
    before: Option<u64>,
}
impl File {
    pub unsafe fn open(path: *const u16) -> Option<Self> {
        let handle = CreateFileW(path, 0x8000_0000, 5, 0, 3, 0, 0);
        (handle != client::NO_HANDLE).then_some(File { handle, before: None })
    }
    pub unsafe fn of(handle: u64) -> Option<Self> {
        let mut before = 0;
        (SetFilePointerEx(handle, 0, &mut before, 1) != 0).then_some(File { handle, before: Some(before) })
    }
    pub fn size(&self) -> Option<u64> {
        let mut size = 0;
        (unsafe { GetFileSizeEx(self.handle, &mut size) } != 0).then_some(size)
    }
    /// Reicht die Bytes ab `at` stückweise weiter.
    pub fn read(&self, at: u64, length: u64, sink: &mut dyn FnMut(&[u8])) -> Option<()> {
        if unsafe { SetFilePointerEx(self.handle, at, core::ptr::null_mut(), 0) } == 0 {
            return None;
        }
        let (mut left, mut buffer) = (length, alloc::vec![0u8; length.min(1 << 20) as usize]);
        while left > 0 {
            let (wanted, mut count) = (left.min(buffer.len() as u64) as u32, 0);
            if unsafe { ReadFile(self.handle, buffer.as_mut_ptr(), wanted, &mut count, 0) } == 0 || count == 0 {
                return None;
            }
            sink(&buffer[..count as usize]);
            left -= u64::from(count);
        }
        Some(())
    }
    pub fn load(&self, at: u64, length: u64) -> Option<Vec<u8>> {
        let mut all = Vec::new();
        all.try_reserve_exact(usize::try_from(length).ok()?).ok()?;
        self.read(at, length, &mut |bytes| all.extend_from_slice(bytes))?;
        Some(all)
    }
}
impl Drop for File {
    fn drop(&mut self) {
        unsafe {
            match self.before {
                Some(before) => SetFilePointerEx(self.handle, before, core::ptr::null_mut(), 0),
                None => CloseHandle(self.handle),
            }
        };
    }
}

/// Welchen Ausstellern NyuOS vertraut. Die Liste liegt in einem Ordner, den nur Administratoren ändern.
pub fn roots() -> Arc<Roots> {
    static ROOTS: Mutex<Option<Arc<Roots>>> = Mutex::new(None);
    ROOTS.lock().get_or_insert_with(|| Arc::new(Roots::new(read("C:\\Windows\\Stammzertifikate.bin\0")))).clone()
}
/// Dasselbe für die Unterschriften von Programmen. Hier gilt auch Microsoft, bei Verbindungen nur zu ihnen selbst (`secure`).
pub fn program_roots() -> Arc<Roots> {
    static ROOTS: Mutex<Option<Arc<Roots>>> = Mutex::new(None);
    ROOTS.lock().get_or_insert_with(|| {
        Arc::new(Roots::new(read("C:\\Windows\\Stammzertifikate.bin\0")).with_programs(&read("C:\\Windows\\Programmzertifikate.bin\0"))
            .with_stamps(read("C:\\Windows\\Zeitstempelzertifikate.bin\0")))
    }).clone()
}
/// Fehlt die Liste, gilt kein Zertifikat.
fn read(path: &str) -> Vec<u8> {
    let path: Vec<u16> = path.encode_utf16().collect();
    unsafe { File::open(path.as_ptr()) }.and_then(|file| file.load(0, file.size()?)).unwrap_or_default()
}
