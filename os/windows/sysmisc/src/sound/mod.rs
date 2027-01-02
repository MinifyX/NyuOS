// SPDX-License-Identifier: GPL-2.0-or-later
//! Ton für Programme: `wasapi` ist WASAPI (`mmdevapi`), `direct` DirectSound, `wave` das ältere `waveOut` und `PlaySound` aus `winmm`.
//! Der Kernel mischt nur eine einzige Form, umgerechnet wird hier. Aufnehmen läuft denselben Weg andersherum.
mod convert;
mod direct;
mod math;
mod wasapi;
mod wave;

use alloc::{vec, vec::Vec};
use client::ntdll::*;
use convert::{Converter, Format, Giver};
use nt::{sound::*, Status};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateThread(security: u64, stack: u64, entry: u64, argument: u64, flags: u32, id: *mut u32) -> u64;
    fn CreateEventW(security: u64, manual: i32, set: i32, name: *const u16) -> u64;
    fn SetEvent(event: u64) -> i32;
    fn GetCurrentThreadId() -> u32;
    fn WaitForSingleObject(handle: u64, milliseconds: u32) -> u32;
    fn QueryPerformanceCounter(value: *mut nt::Full) -> i32;
    fn QueryPerformanceFrequency(value: *mut nt::Full) -> i32;
    fn SetThreadPriority(thread: u64, priority: i32) -> i32;
}
const OWN_THREAD: u64 = -2i64 as u64;
const URGENT: i32 = 15;

/// Ein Strom des Kernels, gefüttert in der Form des Programms
struct Stream {
    handle: u64,
    format: Format,
    convert: Converter,
    /// So viele Bilder des Programms passen hinein. Ein Bild ist ein Wert je Kanal.
    frames: u32,
}
/// Ein Strom vom Mikrofon, abgeholt in der Form des Programms
struct Ear {
    handle: u64,
    format: Format,
    convert: Giver,
    /// So viele Bilder hebt der Kernel höchstens auf.
    frames: u32,
    /// Schon umgerechnet, aber noch nicht abgeholt
    ready: Vec<u8>,
    /// So viele Paare kamen bisher aus dem Kernel, verlorene mitgezählt.
    taken: u64,
    /// Seit dem letzten Nachsehen ging etwas verloren.
    lost: bool,
}
impl Ear {
    unsafe fn open(format: Format, frames: u32) -> Result<Self, Status> {
        let mut handle = 0;
        let room = (u64::from(frames) * u64::from(SOUND_RATE)).div_ceil(format.rate.into()) as u32 + SPARE;
        match NyuOpenSound(&mut handle, room.min(MOST_SOUND) | SOUND_HEAR) {
            Status::SUCCESS => Ok(Ear { handle, format, convert: Giver::new(format), frames, ready: Vec::new(), taken: 0, lost: false }),
            status => Err(status),
        }
    }
    unsafe fn control(&self, action: u32, value: u64) -> Status {
        NyuControlSound(self.handle, action, value)
    }
    unsafe fn state(&self) -> SoundState {
        let mut state = SoundState::default();
        NyuQuerySound(self.handle, &mut state);
        state
    }
    /// Holt alles, was der Kernel hat, und liefert, wie viele Bilder bereitliegen.
    unsafe fn fetch(&mut self) -> usize {
        let mut pairs = vec![[0i16; 2]; 480];
        loop {
            let mut count = 0;
            if NyuReadSound(self.handle, pairs.as_mut_ptr(), pairs.len() as u32, &mut count) != Status::SUCCESS || count == 0 {
                break;
            }
            self.taken += u64::from(count);
            self.convert.convert(&pairs[..count as usize], &mut self.ready);
        }
        // Holt es lange niemand ab, zählt nur das Neueste.
        let frame = self.format.frame();
        let over = (self.ready.len() / frame).saturating_sub(self.frames as usize);
        self.ready.drain(..over * frame);
        let heard = self.state().heard;
        self.lost |= over > 0 || heard > self.taken;
        self.taken = self.taken.max(heard);
        self.ready.len() / frame
    }
    /// An dieser Stelle der Aufnahme steht das älteste, was bereitliegt.
    fn place(&self) -> u64 {
        (self.taken * u64::from(self.format.rate) / u64::from(SOUND_RATE)).saturating_sub((self.ready.len() / self.format.frame()) as u64)
    }
    unsafe fn forget(&mut self) {
        (self.convert, self.taken, self.lost) = (Giver::new(self.format), 0, false);
        self.ready.clear();
        self.control(SOUND_FORGET, 0);
    }
}
impl Drop for Ear {
    fn drop(&mut self) {
        unsafe { NtClose(self.handle) };
    }
}
/// Beim Umrechnen kommen mal ein paar Paare mehr heraus.
const SPARE: u32 = 64;
impl Stream {
    unsafe fn open(format: Format, frames: u32) -> Result<Self, Status> {
        let mut handle = 0;
        let room = (u64::from(frames) * u64::from(SOUND_RATE)).div_ceil(format.rate.into()) as u32 + SPARE;
        match NyuOpenSound(&mut handle, room.min(MOST_SOUND)) {
            Status::SUCCESS => Ok(Stream { handle, format, convert: Converter::new(format), frames }),
            status => Err(status),
        }
    }
    unsafe fn control(&self, action: u32, value: u64) -> Status {
        NyuControlSound(self.handle, action, value)
    }
    unsafe fn state(&self) -> SoundState {
        let mut state = SoundState::default();
        NyuQuerySound(self.handle, &mut state);
        state
    }
    /// Paare des Kernels in Bilder des Programms
    fn own(&self, pairs: u64) -> u64 {
        pairs * u64::from(self.format.rate) / u64::from(SOUND_RATE)
    }
    /// So viele Bilder warten noch, aufgerundet.
    unsafe fn waiting(&self) -> u32 {
        (u64::from(self.state().waiting) * u64::from(self.format.rate)).div_ceil(SOUND_RATE.into()).min(self.frames.into()) as u32
    }
    unsafe fn write(&mut self, bytes: &[u8]) -> Status {
        let pairs = self.convert.convert(bytes);
        if pairs.is_empty() { Status::SUCCESS } else { NyuWriteSound(self.handle, pairs.as_ptr(), pairs.len() as u32) }
    }
    /// Wirft weg, was noch wartet. Danach zählt er wieder ab 0.
    unsafe fn forget(&mut self) {
        self.convert = Converter::new(self.format);
        self.control(SOUND_FORGET, 0);
    }
}
impl Drop for Stream {
    fn drop(&mut self) {
        unsafe { NtClose(self.handle) };
    }
}
/// Was für den ganzen PC gilt
unsafe fn whole() -> SoundState {
    let mut state = SoundState::default();
    NyuQuerySound(0, &mut state);
    state
}
/// Uhr in Schritten von 100 ns, wie Programme sie neben einer Stelle im Ton erwarten
unsafe fn clock() -> u64 {
    let (mut now, mut rate) = (0, 1);
    QueryPerformanceCounter(&mut now);
    QueryPerformanceFrequency(&mut rate);
    (u128::from(now) * 10_000_000 / u128::from(rate.max(1))) as u64
}
/// Lautstärken beider Seiten, 0 bis 1, als Wert für `SOUND_LOUD`
fn both(left: f32, right: f32) -> u64 {
    let one = |side: f32| (side.clamp(0.0, 1.0) * SOUND_FULL as f32) as u64;
    one(left) | one(right) << 32
}

// ---- avrt: Threads für Ton bevorzugen ----
#[bridge::export]
pub unsafe extern "system" fn AvSetMmThreadCharacteristicsW(_task: *const u16, index: *mut u32) -> u64 {
    prefer(index)
}
#[bridge::export]
pub unsafe extern "system" fn AvSetMmThreadCharacteristicsA(_task: *const u8, index: *mut u32) -> u64 {
    prefer(index)
}
/// Das Handle steht für den Thread selbst, mehr als dessen Vorrang gibt es hier nicht.
const PREFERRED: u64 = 0x2a4;
unsafe fn prefer(index: *mut u32) -> u64 {
    if index.is_null() {
        client::set_last_error(87);
        return 0;
    }
    if index.read() == 0 {
        index.write(1);
    }
    if SetThreadPriority(OWN_THREAD, URGENT) == 0 { 0 } else { PREFERRED }
}
#[bridge::export]
pub unsafe extern "system" fn AvRevertMmThreadCharacteristics(handle: u64) -> i32 {
    if handle != PREFERRED {
        client::set_last_error(6);
        return 0;
    }
    SetThreadPriority(OWN_THREAD, 0)
}
#[bridge::export]
pub unsafe extern "system" fn AvSetMmThreadPriority(handle: u64, _priority: i32) -> i32 {
    if handle != PREFERRED {
        client::set_last_error(6);
        return 0;
    }
    1
}
