// SPDX-License-Identifier: GPL-2.0-or-later
//! `waveOut`, `waveIn` und `PlaySound` aus `winmm`. Je geöffnetem Gerät füttert ein Thread den Kernel und meldet fertige Stücke.
use super::*;
use alloc::{boxed::Box, collections::VecDeque, sync::Arc, vec::Vec};
use client::{kernel32::*, Mutex};
use core::{ptr::null_mut, sync::atomic::{AtomicU32, Ordering::SeqCst}};
use nt::Word;

const ERROR: u32 = 1;
const BAD_DEVICE: u32 = 2;
const IN_USE: u32 = 4;
const BAD_HANDLE: u32 = 5;
const NO_MEMORY: u32 = 7;
const NOT_SUPPORTED: u32 = 8;
const BAD_FLAG: u32 = 10;
const BAD_PARAMETER: u32 = 11;
const BAD_FORMAT: u32 = 32;
const STILL_PLAYING: u32 = 33;
const UNPREPARED: u32 = 34;

/// WAVEHDR
#[repr(C)]
pub struct Header {
    data: Word,
    length: u32,
    recorded: u32,
    user: Word,
    flags: u32,
    loops: u32,
    next: Word,
    reserved: Word,
}
const DONE: u32 = 1;
const PREPARED: u32 = 2;
const LOOP: u32 = 4 | 8;
const QUEUED: u32 = 0x10;

const OPENED: u32 = 0x3bb;
const CLOSED: u32 = 0x3bc;
const FINISHED: u32 = 0x3bd;
/// Dieselben drei Meldungen heißen beim Aufnehmen `WIM_…` und liegen drei weiter.
const RECORDING: u32 = 3;
/// So viel liegt höchstens beim Kernel, in Tausendsteln einer Sekunde. Der Rest wartet beim Programm.
const DEEP: u32 = 100;

/// Ein Stück des Programms: noch so viele Runden, so weit übergeben, und bis zu welchem Paar es reicht, wenn alles übergeben ist
struct Piece {
    header: usize,
    rounds: u32,
    at: usize,
    end: Option<u64>,
}
enum Way {
    Out(Stream),
    In(Ear),
}
struct Inner {
    way: Way,
    pieces: VecDeque<Piece>,
    paused: bool,
    running: bool,
    closing: bool,
}
struct Wave {
    number: Word,
    records: bool,
    inner: Mutex<Inner>,
    wake: u64,
    /// Wie und wohin gemeldet wird
    how: u32,
    target: Word,
    instance: Word,
}
static WAVES: Mutex<Vec<(Arc<Wave>, u64)>> = Mutex::new(Vec::new());
static NEXT: AtomicU32 = AtomicU32::new(0);

fn find(handle: u64) -> Option<Arc<Wave>> {
    WAVES.lock().iter().find(|(wave, _)| u64::from(wave.number) == handle).map(|(wave, _)| wave.clone())
}
macro_rules! wave {
    ($handle:expr) => {
        wave!($handle, false)
    };
    ($handle:expr, $records:expr) => {
        match find($handle).filter(|wave| wave.records == $records) {
            Some(wave) => wave,
            None => return BAD_HANDLE,
        }
    };
}
impl Wave {
    unsafe fn tell(&self, message: u32, first: Word) {
        let message = message + if self.records { RECORDING } else { 0 };
        match self.how {
            0x1_0000 => post(c"PostMessageW", self.target, message, self.number, first),
            0x2_0000 => post(c"PostThreadMessageW", self.target, message, self.number, first),
            0x3_0000 => {
                let call: unsafe extern "system" fn(Word, u32, Word, Word, Word) = core::mem::transmute(self.target as usize);
                call(self.number, message, self.instance, first, 0);
            }
            0x5_0000 => _ = SetEvent(client::sign(self.target)),
            _ => {}
        }
    }
    unsafe fn finish(&self, headers: Vec<usize>) {
        for header in headers {
            let place = header as *mut Header;
            let flags = &raw mut (*place).flags;
            flags.write_volatile(flags.read_volatile() & !QUEUED | DONE);
            self.tell(FINISHED, header as Word);
        }
    }
}
/// `user32` nur, wenn das Programm wirklich Nachrichten will
unsafe fn post(name: &core::ffi::CStr, target: Word, message: u32, first: Word, second: Word) {
    let user: Vec<u16> = "user32.dll\0".encode_utf16().collect();
    let send = GetProcAddress(LoadLibraryW(user.as_ptr()), name.as_ptr().cast());
    if send != 0 {
        let send: unsafe extern "system" fn(Word, u32, Word, Word) -> i32 = core::mem::transmute(send as usize);
        send(target, message, first, second);
    }
}
impl Way {
    unsafe fn control(&self, action: u32, value: u64) -> Status {
        match self { Way::Out(stream) => stream.control(action, value), Way::In(ear) => ear.control(action, value) }
    }
    unsafe fn forget(&mut self) {
        match self { Way::Out(stream) => stream.forget(), Way::In(ear) => ear.forget() }
    }
    /// Form, und so viele Bilder sind gespielt oder aufgenommen.
    unsafe fn place(&self) -> (Format, u64) {
        match self {
            Way::Out(stream) => (stream.format, stream.own(stream.state().heard)),
            Way::In(ear) => (ear.format, ear.state().written * u64::from(ear.format.rate) / u64::from(SOUND_RATE)),
        }
    }
}
impl Inner {
    /// Übergibt, so viel gerade geht, und liefert, was fertig ist.
    unsafe fn pump(&mut self) -> Vec<usize> {
        match &self.way { Way::Out(_) => self.play(), Way::In(_) => self.record() }
    }
    /// Füllt die Stücke der Reihe nach. Ist keins da, wartet das Aufgenommene.
    unsafe fn record(&mut self) -> Vec<usize> {
        let mut done = Vec::new();
        let Way::In(ear) = &mut self.way else { return done };
        if self.paused {
            return done;
        }
        ear.fetch();
        let frame = ear.format.frame();
        while let Some(piece) = self.pieces.front_mut() {
            let header = piece.header as *mut Header;
            let length = (*header).length as usize / frame * frame;
            let count = (length - piece.at).min(ear.ready.len());
            core::ptr::copy_nonoverlapping(ear.ready.as_ptr(), (client::sign((*header).data) as *mut u8).add(piece.at), count);
            ear.ready.drain(..count);
            piece.at += count;
            (*header).recorded = piece.at as u32;
            if piece.at < length {
                break;
            }
            done.push(piece.header);
            self.pieces.pop_front();
        }
        done
    }
    unsafe fn play(&mut self) -> Vec<usize> {
        let Way::Out(stream) = &mut self.way else { return Vec::new() };
        let frame = stream.format.frame();
        for piece in &mut self.pieces {
            let header = piece.header as *const Header;
            let bytes = core::slice::from_raw_parts(client::sign((*header).data) as *const u8, (*header).length as usize / frame * frame);
            while piece.end.is_none() {
                let free = (stream.frames - stream.waiting()) as usize * frame;
                let count = free.min(bytes.len() - piece.at);
                if count > 0 && stream.write(&bytes[piece.at..piece.at + count]) != Status::SUCCESS {
                    break;
                }
                piece.at += count;
                if piece.at < bytes.len() {
                    break;
                }
                piece.rounds -= 1;
                piece.at = 0;
                if piece.rounds == 0 {
                    piece.end = Some(stream.state().written);
                }
            }
            if piece.end.is_none() {
                break;
            }
        }
        let state = stream.state();
        let taken = state.written - u64::from(state.waiting);
        let count = self.pieces.iter().take_while(|piece| piece.end.is_some_and(|end| end <= taken)).count();
        let done = self.pieces.drain(..count).map(|piece| piece.header).collect();
        let run = !self.paused && !self.pieces.is_empty();
        if run != self.running {
            self.running = run;
            stream.control(SOUND_RUN, run.into());
        }
        done
    }
}
unsafe extern "system" fn feed(wave: Word) -> u32 {
    let wave = Arc::from_raw(wave as usize as *const Wave);
    SetThreadPriority(OWN_THREAD, URGENT);
    loop {
        WaitForSingleObject(wave.wake, u32::MAX);
        let done = {
            let mut inner = wave.inner.lock();
            if inner.closing {
                return 0;
            }
            inner.pump()
        };
        wave.finish(done);
    }
}
impl Drop for Wave {
    fn drop(&mut self) {
        unsafe { NtClose(self.wake) };
    }
}

#[bridge::export]
pub unsafe extern "system" fn waveOutGetNumDevs() -> u32 {
    (whole().on != 0).into()
}
/// Gerät 0 oder „irgendeines“
unsafe fn known(device: u64) -> bool {
    (device as u32 == 0 || device as u32 == u32::MAX) && whole().on != 0
}
#[bridge::export]
pub unsafe extern "system" fn waveOutOpen(result: *mut u64, device: u32, format: *const u8, target: u64, instance: u64, flags: u32) -> u32 {
    if known(device.into()) { open(result, format, target, instance, flags, false) } else { BAD_DEVICE }
}
unsafe fn open(result: *mut u64, format: *const u8, target: u64, instance: u64, flags: u32, records: bool) -> u32 {
    if format.is_null() {
        return BAD_PARAMETER;
    }
    let Some(format) = Format::read(format) else { return BAD_FORMAT };
    if flags & 1 != 0 {
        return 0; // nur gefragt
    }
    let how = flags & 0x7_0000;
    if result.is_null() || how == 0x3_0000 && target == 0 {
        return BAD_PARAMETER;
    }
    if !matches!(how, 0 | 0x1_0000 | 0x2_0000 | 0x3_0000 | 0x5_0000) {
        return BAD_FLAG;
    }
    let way = if records { Ear::open(format, format.rate).map(Way::In) } else { Stream::open(format, format.rate * DEEP / 1000).map(Way::Out) };
    let way = match way {
        Ok(way) => way,
        Err(Status::INSUFFICIENT_RESOURCES) => return IN_USE,
        Err(_) => return NO_MEMORY,
    };
    let wake = CreateEventW(0, 0, 0, core::ptr::null());
    way.control(SOUND_EVENT, wake);
    let number = 0x5a00 + 4 * NEXT.fetch_add(1, SeqCst) as Word;
    let inner = Inner { way, pieces: VecDeque::new(), paused: records, running: false, closing: false };
    let wave = Arc::new(Wave { number, records, inner: Mutex::new(inner), wake, how, target: target as Word, instance: instance as Word });
    let given = Arc::into_raw(wave.clone());
    let thread = CreateThread(0, 0, feed as *const () as u64, given as u64, 0, null_mut());
    if thread == 0 {
        drop(Arc::from_raw(given));
        return NO_MEMORY;
    }
    WAVES.lock().push((wave.clone(), thread));
    result.write(number.into());
    wave.tell(OPENED, 0);
    0
}
#[bridge::export]
pub unsafe extern "system" fn waveOutClose(handle: u64) -> u32 {
    close(wave!(handle))
}
unsafe fn close(wave: Arc<Wave>) -> u32 {
    {
        let mut inner = wave.inner.lock();
        if !inner.pieces.is_empty() {
            return STILL_PLAYING;
        }
        inner.closing = true;
    }
    SetEvent(wave.wake);
    let thread = {
        let mut waves = WAVES.lock();
        let Some(at) = waves.iter().position(|(other, _)| Arc::ptr_eq(other, &wave)) else { return BAD_HANDLE };
        waves.remove(at).1
    };
    // Schließt das Programm aus seiner eigenen Meldung heraus, liefe das Warten nie ab.
    WaitForSingleObject(thread, 200);
    NtClose(thread);
    wave.tell(CLOSED, 0);
    0
}
fn is_header(header: *const Header, size: u32) -> bool {
    !header.is_null() && size as usize >= size_of::<Header>()
}
#[bridge::export]
pub unsafe extern "system" fn waveOutPrepareHeader(handle: u64, header: *mut Header, size: u32) -> u32 {
    let _ = wave!(handle);
    prepare(header, size)
}
unsafe fn prepare(header: *mut Header, size: u32) -> u32 {
    if !is_header(header, size) {
        return BAD_PARAMETER;
    }
    (*header).flags |= PREPARED;
    0
}
#[bridge::export]
pub unsafe extern "system" fn waveOutUnprepareHeader(handle: u64, header: *mut Header, size: u32) -> u32 {
    let _ = wave!(handle);
    unprepare(header, size)
}
unsafe fn unprepare(header: *mut Header, size: u32) -> u32 {
    if !is_header(header, size) {
        return BAD_PARAMETER;
    }
    if (*header).flags & QUEUED != 0 {
        return STILL_PLAYING;
    }
    (*header).flags = (*header).flags & !PREPARED | DONE;
    0
}
#[bridge::export]
pub unsafe extern "system" fn waveOutWrite(handle: u64, header: *mut Header, size: u32) -> u32 {
    queue(wave!(handle), header, size)
}
unsafe fn queue(wave: Arc<Wave>, header: *mut Header, size: u32) -> u32 {
    if !is_header(header, size) || (*header).data == 0 {
        return BAD_PARAMETER;
    }
    if (*header).flags & PREPARED == 0 {
        return UNPREPARED;
    }
    if (*header).flags & QUEUED != 0 {
        return STILL_PLAYING;
    }
    (*header).flags = (*header).flags & !DONE | QUEUED;
    let rounds = if (*header).flags & LOOP == LOOP { (*header).loops.max(1) } else { 1 };
    wave.inner.lock().pieces.push_back(Piece { header: header as usize, rounds, at: 0, end: None });
    SetEvent(wave.wake);
    0
}
#[bridge::export]
pub unsafe extern "system" fn waveOutPause(handle: u64) -> u32 {
    hold_on(handle, true)
}
#[bridge::export]
pub unsafe extern "system" fn waveOutRestart(handle: u64) -> u32 {
    hold_on(handle, false)
}
unsafe fn hold_on(handle: u64, paused: bool) -> u32 {
    let wave = wave!(handle);
    let mut inner = wave.inner.lock();
    inner.paused = paused;
    if paused && inner.running {
        inner.running = false;
        inner.way.control(SOUND_RUN, 0);
    }
    drop(inner);
    SetEvent(wave.wake);
    0
}
#[bridge::export]
pub unsafe extern "system" fn waveOutReset(handle: u64) -> u32 {
    let wave = wave!(handle);
    let done = {
        let mut inner = wave.inner.lock();
        inner.way.control(SOUND_RUN, 0);
        inner.way.forget();
        (inner.running, inner.paused) = (false, false);
        inner.pieces.drain(..).map(|piece| piece.header).collect()
    };
    wave.finish(done);
    0
}
#[bridge::export]
pub unsafe extern "system" fn waveOutBreakLoop(handle: u64) -> u32 {
    let wave = wave!(handle);
    if let Some(piece) = wave.inner.lock().pieces.iter_mut().find(|piece| piece.end.is_none()) {
        piece.rounds = 1;
    }
    0
}
/// MMTIME: gewünschte Einheit und der Wert
#[bridge::export]
pub unsafe extern "system" fn waveOutGetPosition(handle: u64, time: *mut [u32; 3], size: u32) -> u32 {
    position(wave!(handle), time, size)
}
unsafe fn position(wave: Arc<Wave>, time: *mut [u32; 3], size: u32) -> u32 {
    if time.is_null() || size < 12 {
        return BAD_PARAMETER;
    }
    let (format, heard) = wave.inner.lock().way.place();
    (*time)[1] = match (*time)[0] {
        1 => heard * 1000 / u64::from(format.rate),
        2 => heard,
        _ => {
            (*time)[0] = 4;
            heard * format.frame() as u64
        }
    } as u32;
    0
}
/// Lautstärke: links unten und rechts oben, je 16 Bit. Sie gilt wie bei Windows für das ganze Programm.
static LOUD: AtomicU32 = AtomicU32::new(u32::MAX);
#[bridge::export]
pub unsafe extern "system" fn waveOutGetVolume(_handle: u64, loud: *mut u32) -> u32 {
    if loud.is_null() {
        return BAD_PARAMETER;
    }
    loud.write(LOUD.load(SeqCst));
    0
}
#[bridge::export]
pub unsafe extern "system" fn waveOutSetVolume(_handle: u64, loud: u32) -> u32 {
    LOUD.store(loud, SeqCst);
    wasapi::set_sides([loud & 0xffff, loud >> 16].map(|side| side as f32 / 65535.0));
    let waves: Vec<_> = WAVES.lock().iter().map(|(wave, _)| wave.clone()).collect();
    waves.iter().for_each(|wave| _ = wave.inner.lock().way.control(SOUND_LOUD, own_loud()));
    0
}
fn own_loud() -> u64 {
    let loud = LOUD.load(SeqCst);
    both((loud & 0xffff) as f32 / 65535.0, (loud >> 16) as f32 / 65535.0)
}
/// Gemeinsamer Anfang von WAVEOUTCAPS und WAVEINCAPS, und wo der Name darin endet. Vom Namen passen 31 Zeichen und die 0 hinein.
fn described<T: From<u8>>(name: &str) -> ([u8; 84], usize) {
    let (mut all, width) = ([0u8; 84], size_of::<T>());
    all[..8].copy_from_slice(&[1, 0, 1, 0, 0, 10, 0, 0]);
    for (at, c) in name.bytes().take(31).enumerate() {
        all[8 + at * width] = c;
    }
    let end = 8 + 32 * width;
    // Alle Formen, die es dort zu nennen gibt, zwei Kanäle, und bei der Ausgabe noch Lautstärke je Seite und genaue Stelle
    for (at, value) in [0xf_ffffu32, 2, 0x2c].into_iter().enumerate() {
        all[end + 4 * at..end + 4 * at + 4].copy_from_slice(&value.to_le_bytes());
    }
    (all, end)
}
/// WAVEOUTCAPS. Der Name hat 32 Zeichen, davor stehen Hersteller, Gerät und Fassung, dahinter Formen, Kanäle und Können.
unsafe fn abilities<T: From<u8>>(device: u64, caps: *mut u8, size: u32) -> u32 {
    if !known(device) && find(device).is_none() {
        return BAD_DEVICE;
    }
    if caps.is_null() {
        return BAD_PARAMETER;
    }
    let (all, end) = described::<T>("Lautsprecher (High Definition Audio)");
    core::ptr::copy_nonoverlapping(all.as_ptr(), caps, (size as usize).min(end + 12));
    0
}
#[bridge::export]
pub unsafe extern "system" fn waveOutGetDevCapsW(device: u64, caps: *mut u8, size: u32) -> u32 {
    abilities::<u16>(device, caps, size)
}
#[bridge::export]
pub unsafe extern "system" fn waveOutGetDevCapsA(device: u64, caps: *mut u8, size: u32) -> u32 {
    abilities::<u8>(device, caps, size)
}
#[bridge::export]
pub unsafe extern "system" fn waveOutGetID(handle: u64, device: *mut u32) -> u32 {
    let _ = wave!(handle);
    if device.is_null() {
        return BAD_PARAMETER;
    }
    device.write(0);
    0
}
#[bridge::export]
pub extern "system" fn waveOutMessage(_handle: u64, _message: u32, _first: u64, _second: u64) -> u32 {
    NOT_SUPPORTED
}
fn words(error: u32) -> &'static str {
    match error {
        0 => "Kein Fehler.",
        ERROR => "Unbekannter Fehler.",
        BAD_DEVICE => "Dieses Gerät gibt es nicht.",
        IN_USE => "Das Gerät wird schon benutzt.",
        BAD_HANDLE => "Das Gerät ist nicht geöffnet.",
        NO_MEMORY => "Zu wenig Speicher.",
        NOT_SUPPORTED => "Das kann das Gerät nicht.",
        BAD_FLAG | BAD_PARAMETER => "Ungültiger Wert.",
        BAD_FORMAT => "Diese Form von Ton geht nicht.",
        STILL_PLAYING => "Es wird noch etwas gespielt.",
        UNPREPARED => "Das Stück ist nicht vorbereitet.",
        _ => "",
    }
}
unsafe fn explain<T: Copy>(error: u32, text: *mut T, size: u32, units: impl Iterator<Item = T>, end: T) -> u32 {
    if words(error).is_empty() || text.is_null() || size == 0 {
        return BAD_PARAMETER;
    }
    let mut at = 0;
    for unit in units.take(size as usize - 1) {
        text.add(at).write(unit);
        at += 1;
    }
    text.add(at).write(end);
    0
}
#[bridge::export]
pub unsafe extern "system" fn waveOutGetErrorTextW(error: u32, text: *mut u16, size: u32) -> u32 {
    explain(error, text, size, words(error).encode_utf16(), 0)
}
#[bridge::export]
pub unsafe extern "system" fn waveOutGetErrorTextA(error: u32, text: *mut u8, size: u32) -> u32 {
    // Alle Zeichen darin stehen in Windows-1252 an derselben Stelle wie in Unicode.
    explain(error, text, size, words(error).chars().map(|c| c as u8), 0)
}

// ---- Aufnehmen ----
unsafe fn known_ear(device: u64) -> bool {
    (device as u32 == 0 || device as u32 == u32::MAX) && whole().hears != 0
}
#[bridge::export]
pub unsafe extern "system" fn waveInGetNumDevs() -> u32 {
    (whole().hears != 0).into()
}
#[bridge::export]
pub unsafe extern "system" fn waveInOpen(result: *mut u64, device: u32, format: *const u8, target: u64, instance: u64, flags: u32) -> u32 {
    if known_ear(device.into()) { open(result, format, target, instance, flags, true) } else { BAD_DEVICE }
}
#[bridge::export]
pub unsafe extern "system" fn waveInClose(handle: u64) -> u32 {
    close(wave!(handle, true))
}
#[bridge::export]
pub unsafe extern "system" fn waveInPrepareHeader(handle: u64, header: *mut Header, size: u32) -> u32 {
    let _ = wave!(handle, true);
    prepare(header, size)
}
#[bridge::export]
pub unsafe extern "system" fn waveInUnprepareHeader(handle: u64, header: *mut Header, size: u32) -> u32 {
    let _ = wave!(handle, true);
    unprepare(header, size)
}
#[bridge::export]
pub unsafe extern "system" fn waveInAddBuffer(handle: u64, header: *mut Header, size: u32) -> u32 {
    let wave = wave!(handle, true);
    if is_header(header, size) && (*header).flags & QUEUED == 0 {
        (*header).recorded = 0;
    }
    queue(wave, header, size)
}
#[bridge::export]
pub unsafe extern "system" fn waveInStart(handle: u64) -> u32 {
    let wave = wave!(handle, true);
    let mut inner = wave.inner.lock();
    inner.paused = false;
    if !inner.running {
        inner.running = true;
        inner.way.control(SOUND_RUN, 1);
    }
    0
}
/// Hält an. Das angefangene Stück geht so zurück, wie es ist, die übrigen warten weiter.
#[bridge::export]
pub unsafe extern "system" fn waveInStop(handle: u64) -> u32 {
    let wave = wave!(handle, true);
    let done = {
        let mut inner = wave.inner.lock();
        let mut done = inner.pump();
        inner.way.control(SOUND_RUN, 0);
        (inner.running, inner.paused) = (false, true);
        if inner.pieces.front().is_some_and(|piece| piece.at > 0) {
            done.extend(inner.pieces.pop_front().map(|piece| piece.header));
        }
        done
    };
    wave.finish(done);
    0
}
#[bridge::export]
pub unsafe extern "system" fn waveInReset(handle: u64) -> u32 {
    let wave = wave!(handle, true);
    let done = {
        let mut inner = wave.inner.lock();
        inner.way.control(SOUND_RUN, 0);
        inner.way.forget();
        (inner.running, inner.paused) = (false, true);
        inner.pieces.drain(..).map(|piece| piece.header).collect()
    };
    wave.finish(done);
    0
}
#[bridge::export]
pub unsafe extern "system" fn waveInGetPosition(handle: u64, time: *mut [u32; 3], size: u32) -> u32 {
    position(wave!(handle, true), time, size)
}
#[bridge::export]
pub unsafe extern "system" fn waveInGetID(handle: u64, device: *mut u32) -> u32 {
    let _ = wave!(handle, true);
    if device.is_null() {
        return BAD_PARAMETER;
    }
    device.write(0);
    0
}
/// WAVEINCAPS: wie bei der Ausgabe, nur ohne das Können am Ende
unsafe fn ear_abilities<T: From<u8>>(device: u64, caps: *mut u8, size: u32) -> u32 {
    if !known_ear(device) && find(device).is_none() {
        return BAD_DEVICE;
    }
    if caps.is_null() {
        return BAD_PARAMETER;
    }
    let (all, end) = described::<T>("Mikrofon (High Definition Audio)");
    core::ptr::copy_nonoverlapping(all.as_ptr(), caps, (size as usize).min(end + 8));
    0
}
#[bridge::export]
pub unsafe extern "system" fn waveInGetDevCapsW(device: u64, caps: *mut u8, size: u32) -> u32 {
    ear_abilities::<u16>(device, caps, size)
}
#[bridge::export]
pub unsafe extern "system" fn waveInGetDevCapsA(device: u64, caps: *mut u8, size: u32) -> u32 {
    ear_abilities::<u8>(device, caps, size)
}
#[bridge::export]
pub unsafe extern "system" fn waveInGetErrorTextW(error: u32, text: *mut u16, size: u32) -> u32 {
    waveOutGetErrorTextW(error, text, size)
}
#[bridge::export]
pub unsafe extern "system" fn waveInGetErrorTextA(error: u32, text: *mut u8, size: u32) -> u32 {
    waveOutGetErrorTextA(error, text, size)
}
#[bridge::export]
pub extern "system" fn waveInMessage(_handle: u64, _message: u32, _first: u64, _second: u64) -> u32 {
    NOT_SUPPORTED
}

// ---- PlaySound ----
const ASYNC: u32 = 1;
const MEMORY: u32 = 4;
const REPEAT: u32 = 8;
const NO_DEFAULT: u32 = 2;
const NO_STOP: u32 = 0x10;
const FILE: u32 = 0x2_0000;
/// `SND_ALIAS_ID`
const BY_NUMBER: u32 = 0x11_0000;
const RESOURCE: u32 = 0x4_0004;
/// Nur ein Klang zugleich: Zählt weiter, sobald der laufende aufhören soll.
static TURN: AtomicU32 = AtomicU32::new(0);
static PLAYING: AtomicU32 = AtomicU32::new(0);
struct Clip {
    format: Format,
    sound: Vec<u8>,
    /// In Prozent, so steht es in den Einstellungen
    loud: u32,
    turn: u32,
    repeat: bool,
}
/// Form und Ton aus einer WAV-Datei
unsafe fn read_wave(bytes: &[u8]) -> Option<(Format, Vec<u8>)> {
    let long = |at: usize| Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?) as usize);
    if bytes.get(..4)? != b"RIFF" || bytes.get(8..12)? != b"WAVE" {
        return None;
    }
    let (mut at, mut format) = (12, None);
    loop {
        let (name, length) = (bytes.get(at..at + 4)?, long(at + 4)?);
        let part = bytes.get(at + 8..at.checked_add(8 + length)?.min(bytes.len()))?;
        match name {
            b"fmt " if part.len() >= 16 => {
                let mut head = [0; 40];
                let count = part.len().min(40);
                head[..count].copy_from_slice(&part[..count]);
                format = Some(Format::read(head.as_ptr())?);
            }
            b"data" => {
                let format = format?;
                return Some((format, part[..part.len() / format.frame() * format.frame()].to_vec()));
            }
            _ => {}
        }
        at += 8 + length + length % 2;
    }
}
unsafe fn read_file(name: &[u16]) -> Option<Vec<u8>> {
    let mut name = name.to_vec();
    name.push(0);
    let file = CreateFileW(name.as_ptr(), 0x8000_0000, 1, 0, 3, 0, 0);
    if file == client::NO_HANDLE {
        return None;
    }
    let (mut size, mut bytes, mut count) = (0, Vec::new(), 0);
    // So groß ist kein Klang.
    let good = GetFileSizeEx(file, &mut size) != 0 && size <= 256 << 20 && bytes.try_reserve_exact(size as usize).is_ok() && {
        bytes.resize(size as usize, 0);
        ReadFile(file, bytes.as_mut_ptr(), size as u32, &mut count, 0) != 0
    };
    CloseHandle(file);
    bytes.truncate(count as usize);
    good.then_some(bytes)
}
unsafe fn play(clip: &Clip) -> bool {
    let Ok(mut stream) = Stream::open(clip.format, clip.format.rate * DEEP / 1000) else { return false };
    let frame = clip.format.frame();
    let part = f64::from(clip.loud * clip.loud) / f64::from(nt::sounds::LOUDEST * nt::sounds::LOUDEST);
    let own = own_loud();
    stream.control(SOUND_LOUD, (f64::from(own as u32) * part) as u64 | ((f64::from((own >> 32) as u32) * part) as u64) << 32);
    stream.control(SOUND_RUN, 1);
    let mut at = 0;
    while TURN.load(SeqCst) == clip.turn {
        let free = (stream.frames - stream.waiting()) as usize * frame;
        let count = free.min(clip.sound.len() - at);
        if count > 0 && stream.write(&clip.sound[at..at + count]) != Status::SUCCESS {
            return false;
        }
        at += count;
        if at == clip.sound.len() {
            if clip.repeat && at > 0 {
                at = 0;
                continue;
            }
            let state = stream.state();
            if state.heard >= state.written {
                break;
            }
        }
        Sleep(5);
    }
    true
}
unsafe extern "system" fn play_later(clip: Word) -> u32 {
    let clip = Box::from_raw(clip as usize as *mut Clip);
    play(&clip);
    PLAYING.fetch_sub(1, SeqCst);
    0
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn RegGetValueW(key: u64, below: *const u16, name: *const u16, flags: u32, kind: *mut u32, data: *mut u8, size: *mut u32) -> u32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetModuleFileNameW(module: u64, path: *mut u16, size: u32) -> u32;
}
/// Ein Text dieses Benutzers. Variablen darin sind schon eingesetzt.
unsafe fn stored(key: &str, name: &str) -> Option<Vec<u16>> {
    const USER: u64 = 0x8000_0001;
    const TEXT: u32 = 2;
    let wide = |text: &str| -> Vec<u16> { text.encode_utf16().chain([0]).collect() };
    let (mut text, mut size) = (alloc::vec![0u16; 1024], 2048);
    if RegGetValueW(USER, wide(key).as_ptr(), wide(name).as_ptr(), TEXT, null_mut(), text.as_mut_ptr().cast(), &mut size) != 0 {
        return None;
    }
    text.truncate(text.iter().position(|&unit| unit == 0).unwrap_or(0));
    Some(text)
}
enum Known {
    Silent,
    /// Hier hat niemand etwas geändert, die Nummer steht in `nt::sounds::EVENTS`.
    Usual(usize),
    File(Vec<u16>, u32),
}
fn order(event: usize) -> i32 {
    unsafe { NyuControlSound(0, SOUND_PLAY, event as nt::Full) };
    1
}
fn usual(number: usize) -> Vec<u16> {
    alloc::format!(r"{}\{}.wav", nt::sounds::MEDIA, nt::sounds::EVENTS[number].file).encode_utf16().collect()
}
/// Sucht einen Anlass. Eigene stehen bei Windows unter dem Namen des Programms ohne `.exe`.
unsafe fn event(name: &[u16], flags: u32) -> Option<Known> {
    use nt::sounds::*;
    let name = alloc::string::String::from_utf16_lossy(name);
    // Diese Nummern stehen für die alten Klänge, zwei Zeichen als Zahl.
    let _ = flags;
    if name.is_empty() || name.contains(['\\', '/', ':']) {
        return None;
    }
    let name = if name.eq_ignore_ascii_case("SystemDefault") { ".Default".into() } else { name };
    let mut path = [0u16; 520];
    let count = GetModuleFileNameW(0, path.as_mut_ptr(), 520) as usize;
    let path = alloc::string::String::from_utf16_lossy(&path[..count.min(520)]);
    let own = path.rsplit('\\').next().map_or("", |file| file.rsplit_once('.').map_or(file, |parts| parts.0));
    let known = EVENTS.iter().position(|event| event.key.eq_ignore_ascii_case(&name));
    if known.is_some() && stored(OWN, SILENT).is_some_and(|text| text == [b'1'.into()]) {
        return Some(Known::Silent);
    }
    let app = known.map_or(".Default", |at| EVENTS[at].app);
    let file = [own, app].into_iter().filter(|app| !app.is_empty()).find_map(|app| stored(&alloc::format!(r"{SCHEME}\{app}\{name}\.Current"), ""));
    let percent = || stored(OWN, &name).and_then(|text| alloc::string::String::from_utf16_lossy(&text).parse().ok()).unwrap_or(LOUDEST).min(LOUDEST);
    match (file, known) {
        (Some(file), _) if file.is_empty() => Some(Known::Silent),
        (Some(file), _) => Some(Known::File(file, percent())),
        (None, Some(at)) if !EVENTS[at].on || EVENTS[at].file.is_empty() => Some(Known::Silent),
        (None, Some(at)) if percent() < LOUDEST && flags & (ASYNC | REPEAT) != ASYNC => Some(Known::File(usual(at), percent())),
        (None, Some(at)) => Some(Known::Usual(at)),
        (None, None) => None,
    }
}
/// `SND_ALIAS_ID`: Statt des Namens steht eine Zahl aus zwei Buchstaben da.
fn by_number(number: u64) -> &'static str {
    match &(number as u32).to_le_bytes() {
        b"S*\0\0" => "SystemAsterisk",
        b"S?\0\0" => "SystemQuestion",
        b"SH\0\0" => "SystemHand",
        b"SE\0\0" => "SystemExit",
        b"SS\0\0" => "SystemStart",
        b"SW\0\0" => "SystemWelcome",
        b"S!\0\0" => "SystemExclamation",
        _ => ".Default",
    }
}
unsafe fn play_sound(name: Option<Vec<u16>>, memory: u64, flags: u32) -> i32 {
    if flags & NO_STOP != 0 && PLAYING.load(SeqCst) != 0 {
        return 0;
    }
    let turn = TURN.fetch_add(1, SeqCst) + 1;
    let mut loud = nt::sounds::LOUDEST;
    let bytes = match name {
        _ if flags & RESOURCE == RESOURCE => return 0,
        None if memory == 0 => return 1, // nur anhalten
        None => {
            let head = core::slice::from_raw_parts(memory as *const u8, 8);
            let length = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
            if &head[..4] != b"RIFF" {
                return 0;
            }
            Some(core::slice::from_raw_parts(memory as *const u8, length.saturating_add(8)).to_vec())
        }
        Some(name) => {
            // Ohne eine der Angaben gilt der Name erst als Anlass und dann als Datei.
            let known = if flags & FILE == FILE { None } else { event(&name, flags) };
            let (file, percent) = match known {
                Some(Known::Silent) => return 1,
                // Der Kernel spielt ihn auch dann zu Ende, wenn das Programm gleich aufhört.
                Some(Known::Usual(number)) if flags & (ASYNC | REPEAT) == ASYNC => return order(number),
                Some(Known::Usual(number)) => (usual(number), nt::sounds::LOUDEST),
                Some(Known::File(file, percent)) => (file, percent),
                None => (name, nt::sounds::LOUDEST),
            };
            loud = percent;
            let bytes = read_file(&file);
            // Gibt es ihn nicht, kommt der Standardton, solange das Programm ihn nicht ablehnt.
            if bytes.is_none() && flags & NO_DEFAULT == 0 {
                return order(nt::sounds::number(".Default"));
            }
            bytes
        }
    };
    let Some((format, sound)) = bytes.and_then(|bytes| read_wave(&bytes)) else { return 0 };
    let clip = Clip { format, sound, loud, turn, repeat: flags & REPEAT != 0 && flags & ASYNC != 0 };
    PLAYING.fetch_add(1, SeqCst);
    if flags & ASYNC != 0 {
        let clip = Box::into_raw(Box::new(clip));
        let thread = CreateThread(0, 0, play_later as *const () as u64, clip as u64, 0, null_mut());
        if thread != 0 {
            NtClose(thread);
            return 1;
        }
        drop(Box::from_raw(clip));
        PLAYING.fetch_sub(1, SeqCst);
        return 0;
    }
    let good = play(&clip);
    PLAYING.fetch_sub(1, SeqCst);
    good.into()
}
#[bridge::export]
pub unsafe extern "system" fn PlaySoundW(name: *const u16, _module: u64, flags: u32) -> i32 {
    if name.is_null() || flags & MEMORY != 0 {
        return play_sound(None, name as u64, flags);
    }
    if flags & BY_NUMBER == BY_NUMBER {
        return play_sound(Some(by_number(name as u64).encode_utf16().collect()), 0, flags);
    }
    play_sound(Some(base::text::slice(name).to_vec()), 0, flags)
}
#[bridge::export]
pub unsafe extern "system" fn PlaySoundA(name: *const u8, _module: u64, flags: u32) -> i32 {
    if name.is_null() || flags & MEMORY != 0 {
        return play_sound(None, name as u64, flags);
    }
    if flags & BY_NUMBER == BY_NUMBER {
        return PlaySoundW(name.cast(), 0, flags);
    }
    let length = (0..).take_while(|&at| name.add(at).read() != 0).count();
    play_sound(Some(core::slice::from_raw_parts(name, length).iter().map(|&c| c.into()).collect()), 0, flags)
}
/// Die ältere Form kennt nur Dateien und Speicher und nimmt dieselben Schalter.
#[bridge::export]
pub unsafe extern "system" fn sndPlaySoundW(name: *const u16, flags: u32) -> i32 {
    PlaySoundW(name, 0, flags | if flags & MEMORY == 0 { FILE } else { 0 })
}
#[bridge::export]
pub unsafe extern "system" fn sndPlaySoundA(name: *const u8, flags: u32) -> i32 {
    PlaySoundA(name, 0, flags | if flags & MEMORY == 0 { FILE } else { 0 })
}
