// SPDX-License-Identifier: GPL-2.0-or-later
//! DirectSound (`dsound`): the program writes into buffers that go round in circles and asks where playing is right now. One thread per
//! program feeds every playing buffer to its own kernel stream. All answers are measured on Windows.
//!
//! There is no 3D sound and there are no effects: who asks for a buffer with them is told so and can take a plain one. Buffers also keep
//! playing when their window goes to the back, Windows silences those without DSBCAPS_GLOBALFOCUS.
use super::{math::{exp, ln}, *};
use alloc::{boxed::Box, collections::VecDeque, sync::Arc};
use client::Mutex;
use com::{guid, kind, object::{hold, Ref, This}, Guid, INVALID, NOT_IMPLEMENTED, NO_INTERFACE, NULL_POINTER, OK};
use core::{cell::UnsafeCell, mem::transmute, ptr::null_mut};
use nt::Word;

const ALLOCATED: u32 = 0x8878_000a;
const NO_CONTROL: u32 = 0x8878_001e;
const INVALID_CALL: u32 = 0x8878_0032;
const PRIORITY_NEEDED: u32 = 0x8878_0046;
const NO_DRIVER: u32 = 0x8878_0078;
const INITIALIZED: u32 = 0x8878_0082;
const UNINITIALIZED: u32 = 0x8878_00aa;
const NOT_FOUND: u32 = 0x8878_1161;
const NO_AGGREGATION: u32 = 0x8004_0110;

const SOUND: Guid = guid(0x279a_fa83, 0x4981, 0x11ce, [0xa5, 0x21, 0, 0x20, 0xaf, 0x0b, 0xe5, 0x60]);
const SOUND_8: Guid = guid(0xc50a_7e93, 0xf395, 0x4834, [0x9e, 0xf6, 0x7f, 0xa9, 0x9d, 0xe5, 0x09, 0x66]);
const BUFFER: Guid = guid(0x279a_fa85, 0x4981, 0x11ce, [0xa5, 0x21, 0, 0x20, 0xaf, 0x0b, 0xe5, 0x60]);
const BUFFER_8: Guid = guid(0x6825_a449, 0x7524, 0x4d82, [0x92, 0x0f, 0x50, 0xe3, 0x6a, 0xb3, 0xab, 0x1e]);
const NOTIFY: Guid = guid(0xb021_0783, 0x89cd, 0x11d0, [0xaf, 0x08, 0, 0xa0, 0xc9, 0x25, 0xcd, 0x16]);
/// The two names for "whatever plays by default", and the device itself as in `wasapi::IDS`
const USUAL: Guid = guid(0xdef0_0000, 0x9c6d, 0x47ed, [0xaa, 0xf1, 0x4d, 0xda, 0x8f, 0x2b, 0x5c, 0x03]);
const USUAL_VOICE: Guid = guid(0xdef0_0002, 0x9c6d, 0x47ed, [0xaa, 0xf1, 0x4d, 0xda, 0x8f, 0x2b, 0x5c, 0x03]);
const SPEAKERS: Guid = guid(0x6e79_756f, 0x7300, 0x4c61, [0x80, 0, 0x74, 0x6f, 0x6e, 0, 0, 1]);
const SPEAKERS_NAME: &str = "Lautsprecher (High Definition Audio)";

// DSBCAPS_…
const PRIMARY: u32 = 1;
const IN_HARDWARE: u32 = 4;
const IN_SOFTWARE: u32 = 8;
const IN_SPACE: u32 = 0x10;
const CAN_RATE: u32 = 0x20;
const CAN_PAN: u32 = 0x40;
const CAN_LOUD: u32 = 0x80;
const CAN_NOTIFY: u32 = 0x100;
const CAN_EFFECTS: u32 = 0x200;
/// What a buffer may be as long as, and how fast it may play
const SIZES: core::ops::RangeInclusive<u32> = 4..=0x0fff_ffff;
const RATES: core::ops::RangeInclusive<u32> = 100..=200_000;
/// Event for "stopped" instead of a place in the buffer
const AT_STOP: u32 = u32::MAX;
/// This many pairs wait in the kernel at most, 50 ms. It is how far the write cursor runs ahead.
const AHEAD: u32 = 5 * SOUND_STEP;
/// After this many milliseconds the thread looks again, one step of the mixer.
const BEAT: u32 = 10;

/// Sound data. Programs write into it at any time, even while it plays, so it is only touched through its address.
struct Memory(UnsafeCell<Box<[u8]>>);
unsafe impl Send for Memory {}
unsafe impl Sync for Memory {}
impl Memory {
    fn address(&self) -> *mut u8 {
        unsafe { (*self.0.get()).as_mut_ptr() }
    }
    fn size(&self) -> usize {
        unsafe { (&*self.0.get()).len() }
    }
}
/// A buffer that is playing. Places count in bytes from the start of the buffer and go on after its end.
struct Flow {
    stream: Stream,
    looping: bool,
    fed: u64,
    /// Everything was handed over, now only the rest has to be heard.
    ended: bool,
    /// So many pairs of the kernel belong to this place. With a changing rate that is no longer a plain multiplication.
    anchors: VecDeque<(u64, u64)>,
    /// Events for places before this one are set.
    told: u64,
}
struct State {
    /// Set by the program, and the WAVEFORMATEX it came in
    format: Format,
    head: Vec<u8>,
    rate: u32,
    loud: i32,
    pan: i32,
    marks: Vec<(u32, u64)>,
    /// Playing starts here next time.
    at: usize,
    flow: Option<Flow>,
    /// Only for the primary buffer, which has no sound of its own
    running: bool,
}
struct Voice {
    flags: u32,
    memory: Arc<Memory>,
    state: Mutex<State>,
}
static PLAYING: Mutex<Vec<Arc<Voice>>> = Mutex::new(Vec::new());
/// Event that wakes the thread, 0 while there is none
static WAKE: Mutex<u64> = Mutex::new(0);

impl Flow {
    /// The place that is heard right now
    fn place(&mut self, heard: u64, frame: usize) -> u64 {
        while self.anchors.len() > 1 && self.anchors[1].0 <= heard {
            self.anchors.pop_front();
        }
        let (pairs, bytes) = self.anchors[0];
        let Some(&(next_pairs, next_bytes)) = self.anchors.get(1) else { return bytes };
        let passed = (heard.max(pairs) - pairs) * (next_bytes - bytes) / (next_pairs - pairs).max(1);
        bytes + passed / frame as u64 * frame as u64
    }
    /// Hands over as much as fits.
    unsafe fn feed(&mut self, memory: &Memory) {
        let (frame, size, waiting) = (self.stream.format.frame(), memory.size(), self.stream.state().waiting);
        let mut room = (AHEAD.saturating_sub(waiting) as usize * self.stream.format.rate as usize).div_ceil(SOUND_RATE as usize) * frame;
        while room > 0 && !self.ended {
            let at = (self.fed % size as u64) as usize;
            let count = room.min(size - at);
            let bytes = core::slice::from_raw_parts(memory.address().add(at), count).to_vec();
            if self.stream.write(&bytes) != Status::SUCCESS {
                return;
            }
            self.fed += count as u64;
            room -= count;
            self.anchors.push_back((self.stream.state().written, self.fed));
            if at + count == size && !self.looping {
                self.ended = true;
                // Changing the rate holds back the last few values until more come.
                let silence = vec![self.stream.format.silence(); 32 * frame];
                self.stream.write(&silence);
            }
        }
    }
}
/// Hundredths of a decibel as a factor. The quietest value is silence.
fn factor(loud: i32) -> f32 {
    if loud <= -10_000 { 0.0 } else { exp(f64::from(loud) * ln(10.0) / 2000.0) as f32 }
}
impl State {
    unsafe fn set_loud(&self) {
        if let Some(flow) = &self.flow {
            let [left, right] = wasapi::together();
            let loud = factor(self.loud);
            flow.stream.control(SOUND_LOUD, both(left * loud * factor(-self.pan.max(0)), right * loud * factor(self.pan.min(0))));
        }
    }
    unsafe fn tell_stop(&self) {
        self.marks.iter().filter(|mark| mark.0 == AT_STOP).for_each(|mark| _ = SetEvent(mark.1));
    }
    /// Sets the events of all places that were passed.
    unsafe fn tell(&mut self, size: u64) -> u64 {
        let frame = self.format.frame();
        let Some(flow) = &mut self.flow else { return self.at as u64 };
        let place = flow.place(flow.stream.state().heard, frame);
        for &(offset, event) in self.marks.iter().filter(|mark| mark.0 != AT_STOP) {
            // The first time this place comes up from where we looked last
            let next = flow.told + (u64::from(offset) + size - flow.told % size) % size;
            if next < place {
                SetEvent(event);
            }
        }
        flow.told = flow.told.max(place);
        place
    }
    /// Starts at `self.at`. The stream is there already when only the place changes.
    unsafe fn start(&mut self, memory: &Memory, looping: bool, stream: Option<Stream>) -> u32 {
        let stream = match stream {
            Some(stream) => stream,
            None => match Stream::open(Format { rate: self.rate, ..self.format }, (self.rate / 10).max(1)) {
                Ok(stream) => stream,
                Err(Status::INSUFFICIENT_RESOURCES) => return ALLOCATED,
                Err(_) => return com::NO_MEMORY,
            },
        };
        let at = self.at as u64;
        let mut flow = Flow { stream, looping, fed: at, ended: false, anchors: [(0, at)].into(), told: at };
        flow.feed(memory);
        self.flow = Some(flow);
        self.set_loud();
        if let Some(flow) = &self.flow {
            flow.stream.control(SOUND_RUN, 1);
        }
        OK
    }
}
impl Voice {
    fn is_primary(&self) -> bool {
        self.flags & PRIMARY != 0
    }
    /// One step. `false`: nothing plays any more.
    unsafe fn step(&self) -> bool {
        let (mut state, size) = (self.state.lock(), self.memory.size() as u64);
        state.tell(size);
        let Some(flow) = &mut state.flow else { return false };
        if flow.ended && flow.stream.state().waiting == 0 {
            (state.flow, state.at) = (None, 0);
            state.tell_stop();
            return false;
        }
        flow.feed(&self.memory);
        true
    }
    unsafe fn stop(&self) {
        let mut state = self.state.lock();
        let size = self.memory.size() as u64;
        state.running = false;
        if state.flow.is_some() {
            let place = state.tell(size);
            (state.flow, state.at) = (None, (place % size) as usize);
            state.tell_stop();
        }
    }
}
/// A new volume for the whole program
pub unsafe fn refresh() {
    let all = PLAYING.lock().clone();
    for voice in all {
        voice.state.lock().set_loud();
    }
}
#[bridge::callback]
unsafe extern "system" fn feed_all(wake: u64) -> u32 {
    SetThreadPriority(OWN_THREAD, URGENT);
    loop {
        let all = PLAYING.lock().clone();
        WaitForSingleObject(wake, if all.is_empty() { u32::MAX } else { BEAT });
        for voice in all {
            if !voice.step() {
                // It may have been started again just now.
                let mut playing = PLAYING.lock();
                if voice.state.lock().flow.is_none() {
                    playing.retain(|other| !Arc::ptr_eq(other, &voice));
                }
            }
        }
    }
}
/// Puts a voice in the care of the thread.
unsafe fn attend(voice: &Arc<Voice>) -> bool {
    let mut wake = WAKE.lock();
    if *wake == 0 {
        let event = CreateEventW(0, 0, 0, core::ptr::null());
        let thread = CreateThread(0, 0, feed_all as *const () as u64, event, 0, null_mut());
        if thread == 0 {
            NtClose(event);
            return false;
        }
        NtClose(thread);
        *wake = event;
    }
    let mut playing = PLAYING.lock();
    if !playing.iter().any(|other| Arc::ptr_eq(other, voice)) {
        playing.push(voice.clone());
    }
    SetEvent(*wake);
    true
}

// ---- IDirectSoundBuffer8 ----
struct Buffer(Arc<Voice>);
impl Drop for Buffer {
    fn drop(&mut self) {
        unsafe { self.0.stop() };
        PLAYING.lock().retain(|other| !Arc::ptr_eq(other, &self.0));
    }
}
kind!(Buffer, [BUFFER, BUFFER_8], 24, [buffer_caps, buffer_position, buffer_format, buffer_loud, buffer_pan, buffer_rate, buffer_status, buffer_initialize, buffer_lock,
    buffer_play, buffer_set_position, buffer_set_format, buffer_set_loud, buffer_set_pan, buffer_set_rate, buffer_stop, buffer_unlock, buffer_restore, buffer_effects,
    buffer_acquire, buffer_in_path], buffer_more);
unsafe fn buffer_more(this: This<Buffer>, interface: &Guid, result: *mut *mut ()) -> u32 {
    if *interface == NOTIFY && voice(this).flags & CAN_NOTIFY != 0 { Ref::new(Notify(Ref::of(this))).give(result) } else { NO_INTERFACE }
}
unsafe fn voice<'a>(this: This<Buffer>) -> &'a Arc<Voice> {
    &(*this).inner.0
}
/// DSBCAPS
unsafe extern "system" fn buffer_caps(this: This<Buffer>, caps: *mut [u32; 5]) -> u32 {
    if caps.is_null() || (*caps)[0] < 20 {
        return INVALID;
    }
    let voice = voice(this);
    *caps = [20, voice.flags | IN_SOFTWARE, voice.memory.size() as u32, 0, 0];
    OK
}
unsafe extern "system" fn buffer_position(this: This<Buffer>, play: *mut u32, write: *mut u32) -> u32 {
    if play.is_null() && write.is_null() {
        return INVALID;
    }
    let voice = voice(this);
    let (mut state, size) = (voice.state.lock(), voice.memory.size() as u64);
    let frame = state.format.frame();
    let at = state.at as u64;
    let places = match &mut state.flow {
        Some(flow) => [flow.place(flow.stream.state().heard, frame), flow.fed],
        None => [at; 2],
    };
    for (target, place) in [play, write].into_iter().zip(places) {
        if !target.is_null() {
            target.write((place % size) as u32);
        }
    }
    if voice.is_primary() { PRIORITY_NEEDED } else { OK }
}
unsafe extern "system" fn buffer_format(this: This<Buffer>, format: *mut u8, size: u32, written: *mut u32) -> u32 {
    let state = voice(this).state.lock();
    let length = state.head.len();
    if format.is_null() && written.is_null() || !format.is_null() && (size as usize) < length {
        return INVALID;
    }
    if !format.is_null() {
        core::ptr::copy_nonoverlapping(state.head.as_ptr(), format, length);
    }
    if !written.is_null() {
        written.write(length as u32);
    }
    OK
}
/// Reads or changes one setting, if the buffer was made for that.
unsafe fn setting<T>(this: This<Buffer>, needed: u32, work: impl FnOnce(&mut State) -> T) -> Result<T, u32> {
    let voice = voice(this);
    if voice.flags & needed == 0 { Err(NO_CONTROL) } else { Ok(work(&mut voice.state.lock())) }
}
unsafe fn read<T>(this: This<Buffer>, needed: u32, target: *mut T, work: impl FnOnce(&State) -> T) -> u32 {
    if target.is_null() {
        return INVALID;
    }
    match setting(this, needed, |state| work(state)) {
        Ok(value) => {
            target.write(value);
            OK
        }
        Err(code) => code,
    }
}
unsafe extern "system" fn buffer_loud(this: This<Buffer>, loud: *mut i32) -> u32 {
    read(this, CAN_LOUD, loud, |state| state.loud)
}
unsafe extern "system" fn buffer_pan(this: This<Buffer>, pan: *mut i32) -> u32 {
    read(this, CAN_PAN, pan, |state| state.pan)
}
unsafe extern "system" fn buffer_rate(this: This<Buffer>, rate: *mut u32) -> u32 {
    read(this, CAN_RATE, rate, |state| state.rate)
}
unsafe extern "system" fn buffer_set_loud(this: This<Buffer>, loud: i32) -> u32 {
    setting(this, CAN_LOUD, |state| {
        if !(-10_000..=0).contains(&loud) {
            return INVALID;
        }
        state.loud = loud;
        state.set_loud();
        OK
    }).unwrap_or_else(|code| code)
}
unsafe extern "system" fn buffer_set_pan(this: This<Buffer>, pan: i32) -> u32 {
    setting(this, CAN_PAN, |state| {
        if !(-10_000..=10_000).contains(&pan) {
            return INVALID;
        }
        state.pan = pan;
        state.set_loud();
        OK
    }).unwrap_or_else(|code| code)
}
/// 0 is the rate the buffer came with.
unsafe extern "system" fn buffer_set_rate(this: This<Buffer>, rate: u32) -> u32 {
    setting(this, CAN_RATE, |state| {
        let rate = if rate == 0 { state.format.rate } else { rate };
        if !RATES.contains(&rate) {
            return INVALID;
        }
        if rate != state.rate {
            state.rate = rate;
            if let Some(flow) = &mut state.flow {
                flow.stream.format.rate = rate;
                flow.stream.convert.set_rate(rate);
            }
        }
        OK
    }).unwrap_or_else(|code| code)
}
unsafe extern "system" fn buffer_status(this: This<Buffer>, status: *mut u32) -> u32 {
    if status.is_null() {
        return INVALID;
    }
    let state = voice(this).state.lock();
    status.write(match &state.flow {
        Some(flow) => 1 | if flow.looping { 4 } else { 0 },
        None => if state.running { 5 } else { 0 },
    });
    OK
}
unsafe extern "system" fn buffer_initialize(_: This<Buffer>, _: Word, _: Word) -> u32 {
    INITIALIZED
}
unsafe extern "system" fn buffer_lock(this: This<Buffer>, offset: u32, count: u32, first: *mut *mut u8, first_size: *mut u32, second: *mut *mut u8, second_size: *mut u32, flags: u32) -> u32 {
    if first.is_null() || first_size.is_null() {
        return INVALID;
    }
    first.write(null_mut());
    first_size.write(0);
    if !second.is_null() {
        second.write(null_mut());
    }
    if !second_size.is_null() {
        second_size.write(0);
    }
    let voice = voice(this);
    if voice.is_primary() {
        return PRIORITY_NEEDED;
    }
    let size = voice.memory.size();
    let offset = if flags & 1 != 0 {
        let state = voice.state.lock();
        state.flow.as_ref().map_or(state.at, |flow| (flow.fed % size as u64) as usize)
    } else {
        offset as usize
    };
    let count = if flags & 2 != 0 { size } else { count as usize };
    if offset >= size || count == 0 || count > size {
        return INVALID;
    }
    let here = count.min(size - offset);
    first.write(voice.memory.address().add(offset));
    first_size.write(here as u32);
    if here < count && !second.is_null() && !second_size.is_null() {
        second.write(voice.memory.address());
        second_size.write((count - here) as u32);
    }
    OK
}
/// Programs write straight into the buffer, there is nothing to bring back.
unsafe extern "system" fn buffer_unlock(this: This<Buffer>, _first: Word, _first_size: u32, _second: Word, _second_size: u32) -> u32 {
    if voice(this).is_primary() { PRIORITY_NEEDED } else { OK }
}
unsafe extern "system" fn buffer_play(this: This<Buffer>, _reserved: u32, _priority: u32, flags: u32) -> u32 {
    let (voice, looping) = (voice(this), flags & 1 != 0);
    if voice.is_primary() {
        if !looping {
            return INVALID;
        }
        voice.state.lock().running = true;
        return OK;
    }
    {
        let mut state = voice.state.lock();
        match &mut state.flow {
            Some(flow) if !flow.ended => flow.looping = looping,
            Some(_) if !looping => {}
            // Its end is on the way already, so it goes on from the start behind it.
            Some(flow) => (flow.looping, flow.ended) = (true, false),
            None => match state.start(&voice.memory, looping, None) {
                OK => {}
                code => return code,
            },
        }
    }
    if attend(voice) {
        return OK;
    }
    voice.stop();
    com::NO_MEMORY
}
unsafe extern "system" fn buffer_stop(this: This<Buffer>) -> u32 {
    voice(this).stop();
    OK
}
unsafe extern "system" fn buffer_set_position(this: This<Buffer>, place: u32) -> u32 {
    let voice = voice(this);
    if voice.is_primary() {
        return INVALID_CALL;
    }
    if place as usize >= voice.memory.size() {
        return INVALID;
    }
    let mut state = voice.state.lock();
    let frame = state.format.frame();
    state.at = place as usize / frame * frame;
    if let Some(mut flow) = state.flow.take() {
        flow.stream.control(SOUND_RUN, 0);
        flow.stream.forget();
        return state.start(&voice.memory, flow.looping, Some(flow.stream));
    }
    OK
}
/// Only the primary buffer can have another one. Mixing always happens in the form of the kernel, so it is just remembered.
unsafe extern "system" fn buffer_set_format(this: This<Buffer>, format: *const u8) -> u32 {
    let voice = voice(this);
    if !voice.is_primary() {
        return INVALID_CALL;
    }
    match read_format(format) {
        Ok((format, head)) => {
            let mut state = voice.state.lock();
            (state.format, state.rate, state.head) = (format, format.rate, head);
            OK
        }
        Err(code) => code,
    }
}
/// Nobody takes the memory away here.
unsafe extern "system" fn buffer_restore(_: This<Buffer>) -> u32 {
    OK
}
unsafe extern "system" fn buffer_effects(_: This<Buffer>, _count: u32, _effects: Word, _results: Word) -> u32 {
    NO_CONTROL
}
unsafe extern "system" fn buffer_acquire(_: This<Buffer>, _flags: u32, _count: u32, _results: Word) -> u32 {
    NOT_IMPLEMENTED
}
unsafe extern "system" fn buffer_in_path(_: This<Buffer>, _class: Word, _index: u32, _interface: Word, result: *mut *mut ()) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(null_mut());
    NOT_FOUND
}

// ---- IDirectSoundNotify ----
struct Notify(Ref<Buffer>);
kind!(Notify, [NOTIFY], 4, [notify_set], notify_more);
/// Everything else belongs to the buffer.
unsafe fn notify_more(this: This<Notify>, interface: &Guid, result: *mut *mut ()) -> u32 {
    (*this).inner.0.query(interface, result)
}
/// DSBPOSITIONNOTIFY
#[repr(C)]
struct Mark {
    offset: u32,
    event: Word,
}
unsafe extern "system" fn notify_set(this: This<Notify>, count: u32, marks: *const Mark) -> u32 {
    if count > 0 && marks.is_null() {
        return INVALID;
    }
    let voice = &(&(*this).inner.0).0;
    let marks: Vec<_> = (0..count as usize).map(|at| marks.add(at).read_unaligned()).map(|mark| (mark.offset, client::sign(mark.event))).collect();
    if marks.iter().any(|mark| mark.0 != AT_STOP && mark.0 as usize >= voice.memory.size()) {
        return INVALID;
    }
    let mut state = voice.state.lock();
    if state.flow.is_some() {
        return INVALID_CALL;
    }
    state.marks = marks;
    OK
}

// ---- IDirectSound8 ----
struct Sound {
    newer: bool,
    /// From `CoCreateInstance` it still has to be told its device.
    ready: Mutex<bool>,
    primary: Mutex<Option<Ref<Buffer>>>,
}
kind!(Sound, [SOUND], 12, [sound_create, sound_caps, sound_duplicate, sound_cooperate, sound_compact, sound_speakers, sound_set_speakers, sound_initialize, sound_certified], sound_more);
unsafe fn sound_more(this: This<Sound>, interface: &Guid, result: *mut *mut ()) -> u32 {
    if *interface != SOUND_8 || !(*this).inner.newer {
        return NO_INTERFACE;
    }
    hold(this);
    result.write(this.cast());
    OK
}
macro_rules! ready {
    ($this:expr) => {
        if !*(*$this).inner.ready.lock() {
            return UNINITIALIZED;
        }
    };
}
unsafe fn read_format(at: *const u8) -> Result<(Format, Vec<u8>), u32> {
    if at.is_null() {
        return Err(INVALID);
    }
    let half = |offset: usize| at.add(offset).cast::<u16>().read_unaligned();
    if !RATES.contains(&at.add(4).cast::<u32>().read_unaligned()) {
        return Err(INVALID);
    }
    let format = Format::read(at).ok_or(NOT_IMPLEMENTED)?;
    // The size of what follows only counts for forms other than plain numbers.
    let more = if half(0) == 1 { 0 } else { usize::from(half(16)) };
    let mut head = core::slice::from_raw_parts(at, if half(0) == 1 { 16 } else { 18 + more }).to_vec();
    head.resize(18 + more, 0);
    Ok((format, head))
}
/// DSBUFFERDESC. Older programs leave out the last 16 bytes.
#[repr(C)]
struct Wish {
    size: u32,
    flags: u32,
    bytes: u32,
    reserved: u32,
    format: Word,
}
unsafe extern "system" fn sound_create(this: This<Sound>, wish: *const Wish, result: *mut *mut (), outer: Word) -> u32 {
    if result.is_null() {
        return INVALID;
    }
    result.write(null_mut());
    ready!(this);
    if outer != 0 {
        return NO_AGGREGATION;
    }
    if wish.is_null() || ![size_of::<Wish>(), size_of::<Wish>() + 16].contains(&((*wish).size as usize)) {
        return INVALID;
    }
    let (flags, bytes, format) = ((*wish).flags, (*wish).bytes, (*wish).format as usize as *const u8);
    if flags & PRIMARY != 0 {
        if bytes != 0 || !format.is_null() {
            return INVALID;
        }
        let mut primary = (*this).inner.primary.lock();
        let known = primary.as_ref().filter(|buffer| buffer.0.flags == flags).cloned();
        let buffer = known.unwrap_or_else(|| {
            let format = Format { channels: 2, rate: 44_100, bits: 16, float: false };
            let mut head = format.write()[..18].to_vec();
            (head[0], head[1], head[16]) = (1, 0, 0);
            make(flags, memory(0x8000), format, head)
        });
        *primary = Some(buffer.clone());
        return buffer.give(result);
    }
    if !SIZES.contains(&bytes) || flags & (IN_HARDWARE | IN_SOFTWARE) == IN_HARDWARE | IN_SOFTWARE {
        return INVALID;
    }
    let (format, head) = match read_format(format) {
        Ok(found) => found,
        Err(code) => return code,
    };
    if flags & IN_SPACE != 0 && format.channels != 1 {
        return INVALID;
    }
    if flags & IN_HARDWARE != 0 {
        return NOT_IMPLEMENTED;
    }
    if flags & (IN_SPACE | CAN_EFFECTS) != 0 {
        return NO_CONTROL;
    }
    make(flags, memory((bytes as usize).next_multiple_of(format.frame())), format, head).give(result)
}
fn memory(size: usize) -> Arc<Memory> {
    Arc::new(Memory(UnsafeCell::new(vec![0; size].into_boxed_slice())))
}
fn make(flags: u32, memory: Arc<Memory>, format: Format, head: Vec<u8>) -> Ref<Buffer> {
    let state = State { format, head, rate: format.rate, loud: 0, pan: 0, marks: Vec::new(), at: 0, flow: None, running: false };
    Ref::new(Buffer(Arc::new(Voice { flags, memory, state: Mutex::new(state) })))
}
/// DSCAPS: everything a mixer without hardware can do
unsafe extern "system" fn sound_caps(this: This<Sound>, caps: *mut [u32; 24]) -> u32 {
    if caps.is_null() || (&raw const (*caps)[0]).read() < 96 {
        return INVALID;
    }
    ready!(this);
    let mut all = [0; 24];
    all[..8].copy_from_slice(&[96, 0xf1f, *RATES.start(), *RATES.end(), 1, 1, 1, 1]);
    caps.write(all);
    OK
}
/// A second buffer for the same sound data
unsafe extern "system" fn sound_duplicate(this: This<Sound>, old: *mut (), result: *mut *mut ()) -> u32 {
    if result.is_null() {
        return INVALID;
    }
    result.write(null_mut());
    ready!(this);
    let Some(old) = Ref::<Buffer>::known(old) else { return INVALID };
    if old.0.is_primary() {
        return INVALID_CALL;
    }
    let state = old.0.state.lock();
    let new = make(old.0.flags, old.0.memory.clone(), state.format, state.head.clone());
    {
        let mut copy = new.0.state.lock();
        (copy.rate, copy.loud, copy.pan) = (state.rate, state.loud, state.pan);
    }
    new.give(result)
}
unsafe extern "system" fn sound_cooperate(this: This<Sound>, window: Word, level: u32) -> u32 {
    ready!(this);
    if window != 0 && (1..=4).contains(&level) { OK } else { INVALID }
}
unsafe extern "system" fn sound_compact(this: This<Sound>) -> u32 {
    ready!(this);
    OK
}
/// Two speakers, far apart
unsafe extern "system" fn sound_speakers(this: This<Sound>, speakers: *mut u32) -> u32 {
    if speakers.is_null() {
        return INVALID;
    }
    ready!(this);
    speakers.write(0x14_0004);
    OK
}
/// Windows has ignored this since Vista and agrees as well.
unsafe extern "system" fn sound_set_speakers(this: This<Sound>, _speakers: u32) -> u32 {
    ready!(this);
    OK
}
unsafe extern "system" fn sound_initialize(this: This<Sound>, device: *const Guid) -> u32 {
    let mut ready = (*this).inner.ready.lock();
    if *ready {
        return INITIALIZED;
    }
    if !is_known(device) {
        return NO_DRIVER;
    }
    *ready = true;
    OK
}
/// DS_UNCERTIFIED, as with every driver today
unsafe extern "system" fn sound_certified(this: This<Sound>, certified: *mut u32) -> u32 {
    if certified.is_null() {
        return INVALID;
    }
    ready!(this);
    certified.write(1);
    OK
}

// ---- dsound ----
unsafe fn is_known(device: *const Guid) -> bool {
    whole().on != 0 && (device.is_null() || [USUAL, USUAL_VOICE, SPEAKERS].contains(&device.read_unaligned()))
}
unsafe fn create(device: *const Guid, result: *mut *mut (), outer: u64, newer: bool) -> u32 {
    if result.is_null() {
        return INVALID;
    }
    result.write(null_mut());
    if outer != 0 {
        return NO_AGGREGATION;
    }
    if !is_known(device) {
        return NO_DRIVER;
    }
    Ref::new(Sound { newer, ready: Mutex::new(true), primary: Mutex::new(None) }).give(result)
}
#[bridge::export]
pub unsafe extern "system" fn DirectSoundCreate(device: *const Guid, result: *mut *mut (), outer: u64) -> u32 {
    create(device, result, outer, false)
}
#[bridge::export]
pub unsafe extern "system" fn DirectSoundCreate8(device: *const Guid, result: *mut *mut (), outer: u64) -> u32 {
    create(device, result, outer, true)
}
/// For `CoCreateInstance` in `ole32`
#[bridge::export]
pub unsafe extern "system" fn NyuDirectSound(newer: i32, interface: *const Guid, result: *mut *mut ()) -> u32 {
    Ref::new(Sound { newer: newer != 0, ready: Mutex::new(false), primary: Mutex::new(None) }).query(interface, result)
}
/// Which device is behind a name like "the usual one"
#[bridge::export]
pub unsafe extern "system" fn GetDeviceID(name: *const Guid, device: *mut Guid) -> u32 {
    if name.is_null() || device.is_null() {
        return INVALID;
    }
    if !is_known(name) {
        return NO_DRIVER;
    }
    device.write_unaligned(SPEAKERS);
    OK
}
/// First "whatever is usual" without an identifier, then every device. The program can end this early.
unsafe fn list<T>(call: u64, context: u64, form: impl Fn(&str) -> Vec<T>) -> u32 {
    if call == 0 {
        return INVALID;
    }
    let call: unsafe extern "system" fn(*const Guid, *const T, *const T, Word) -> i32 = transmute(call as usize);
    if whole().on != 0 {
        for (device, name, module) in [(core::ptr::null(), "Primärer Soundtreiber", ""), (&raw const SPEAKERS_PLACE, SPEAKERS_NAME, wasapi::IDS[0])] {
            if call(device, form(name).as_ptr(), form(module).as_ptr(), context as Word) == 0 {
                break;
            }
        }
    }
    OK
}
static SPEAKERS_PLACE: Guid = SPEAKERS;
#[bridge::export]
pub unsafe extern "system" fn DirectSoundEnumerateW(call: u64, context: u64) -> u32 {
    list(call, context, |text| text.encode_utf16().chain([0]).collect::<Vec<u16>>())
}
#[bridge::export]
pub unsafe extern "system" fn DirectSoundEnumerateA(call: u64, context: u64) -> u32 {
    // Everything up to U+00FF has the same number in code page 1252.
    list(call, context, |text| text.chars().chain(['\0']).map(|c| c as u8).collect::<Vec<u8>>())
}
