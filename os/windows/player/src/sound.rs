// SPDX-License-Identifier: GPL-2.0-or-later
//! Der Ton läuft in einem eigenen Thread, sonst stockte er bei jedem Bild. Er liest das Lied, ändert Klang und Tempo und füttert `waveOut`.
//! Was danach kommt, hängt er ohne Pause an.
use alloc::{boxed::Box, collections::VecDeque, string::String, sync::Arc, vec, vec::Vec};
use client::{kernel32::CloseHandle, Mutex};
use klangblatt::{state::Want, tune::{Stretch, Tune}};
use rahmen::files;
use tonleser::{Pair, Source};

#[bridge::import]
#[link(name = "winmm", kind = "raw-dylib")]
extern "system" {
    fn waveOutOpen(result: *mut u64, device: u32, format: *const u8, target: u64, instance: u64, flags: u32) -> u32;
    fn waveOutPrepareHeader(handle: u64, header: *mut Header, size: u32) -> u32;
    fn waveOutUnprepareHeader(handle: u64, header: *mut Header, size: u32) -> u32;
    fn waveOutWrite(handle: u64, header: *mut Header, size: u32) -> u32;
    fn waveOutPause(handle: u64) -> u32;
    fn waveOutRestart(handle: u64) -> u32;
    fn waveOutReset(handle: u64) -> u32;
    fn waveOutClose(handle: u64) -> u32;
    fn waveOutGetPosition(handle: u64, time: *mut [u32; 3], size: u32) -> u32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateThread(security: u64, stack: u64, start: unsafe extern "system" fn(u64) -> u32, argument: u64, flags: u32, id: *mut u32) -> u64;
    fn CreateEventW(security: u64, manual: i32, set: i32, name: *const u16) -> u64;
    fn SetEvent(event: u64) -> i32;
    fn WaitForSingleObject(handle: u64, time: u32) -> u32;
}
/// So viele Stücke liegen bereit, jedes 25 ms lang. Mehr hieße: Klang und Lautstärke folgen später.
const PARTS: usize = 8;
const EACH: u32 = 40;
/// Größer ist kein Lied.
pub const MOST: u64 = 1 << 30;

/// WAVEHDR
#[repr(C)]
#[derive(Clone, Copy)]
struct Header {
    data: u64,
    length: u32,
    recorded: u32,
    user: u64,
    flags: u32,
    loops: u32,
    rest: [u64; 2],
}
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Report {
    pub id: u32,
    pub place: f64,
    pub length: f64,
    pub ended: bool,
    pub failed: Option<u32>,
    /// Es gibt kein Gerät, das Ton ausgibt.
    pub silent: bool,
}
#[derive(Default)]
struct Shared {
    want: Want,
    seek: Option<f64>,
    report: Report,
    /// Was zuletzt hinausging, `end` ist die Stelle dahinter in Paaren des Geräts
    ring: VecDeque<Pair>,
    end: u64,
    heard: u64,
    rate: u32,
    quit: bool,
}
struct Inner {
    shared: Mutex<Shared>,
    wake: u64,
}
pub struct Sound {
    inner: Arc<Inner>,
    thread: u64,
}
impl Sound {
    pub unsafe fn start() -> Sound {
        let inner = Arc::new(Inner { shared: Mutex::new(Shared::default()), wake: CreateEventW(0, 0, 0, core::ptr::null()) });
        let own = Box::into_raw(Box::new(inner.clone()));
        let thread = CreateThread(0, 0, run, own as u64, 0, core::ptr::null_mut());
        if thread == 0 {
            drop(Box::from_raw(own));
            inner.shared.lock().report.silent = true;
        }
        Sound { inner, thread }
    }
    pub unsafe fn want(&self, want: Want) {
        self.inner.shared.lock().want = want;
        SetEvent(self.inner.wake);
    }
    pub unsafe fn seek(&self, to: f64) {
        self.inner.shared.lock().seek = Some(to);
        SetEvent(self.inner.wake);
    }
    /// Ein Lied, das nicht ging, meldet er nur einmal.
    pub fn report(&self) -> Report {
        let mut shared = self.inner.shared.lock();
        // Nach einem Sprung stimmt die alte Stelle nicht mehr.
        let report = if shared.seek.is_some() { Report { id: 0, ..shared.report } } else { shared.report };
        shared.report.failed = None;
        report
    }
    /// Die letzten `count` Paare vor der Stelle, die gerade zu hören ist, und wie viele es je Sekunde sind
    pub fn listen(&self, count: usize) -> (Vec<Pair>, u32) {
        let shared = self.inner.shared.lock();
        let back = shared.end.saturating_sub(shared.heard) as usize;
        let end = shared.ring.len().saturating_sub(back);
        (shared.ring.range(end.saturating_sub(count)..end).copied().collect(), shared.rate)
    }
    pub unsafe fn stop(&self) {
        self.inner.shared.lock().quit = true;
        SetEvent(self.inner.wake);
        if self.thread != 0 {
            WaitForSingleObject(self.thread, 1500);
            CloseHandle(self.thread);
        }
    }
}
/// Ein offenes Lied. `source` liest aus `data` und geht deshalb zuerst.
struct Song {
    source: Box<dyn Source>,
    _data: Box<[u8]>,
    id: u32,
    rate: u32,
    length: f64,
    /// Bis hier ist es gelesen, in Sekunden.
    time: f64,
}
impl Song {
    unsafe fn open(id: u32, path: &str) -> Option<Song> {
        let data = files::read(path, MOST).ok()?.into_boxed_slice();
        // Die Bytes bleiben liegen, wo sie sind, solange `_data` lebt.
        let bytes: &'static [u8] = core::slice::from_raw_parts(data.as_ptr(), data.len());
        let source = tonleser::open(bytes)?;
        let about = source.about();
        (about.rate > 0).then(|| Song { source, _data: data, id, rate: about.rate, length: about.length as f64 / f64::from(about.rate), time: 0.0 })
    }
}
/// Ab dieser Stelle des Geräts kommt diese Stelle im Lied.
#[derive(Clone, Copy)]
struct Mark {
    at: u64,
    id: u32,
    time: f64,
    speed: f32,
    length: f64,
}
struct Player {
    inner: Arc<Inner>,
    wave: u64,
    rate: u32,
    headers: Box<[Header; PARTS]>,
    data: Vec<Vec<Pair>>,
    busy: [bool; PARTS],
    paused: bool,
    written: u64,
    marks: VecDeque<Mark>,
    song: Option<Song>,
    /// Hat eine andere Abtastrate, dafür geht das Gerät erst zu und wieder auf.
    later: Option<Song>,
    rest: VecDeque<Pair>,
    tune: Tune,
    stretch: Option<Stretch>,
    asked: Option<(u32, String)>,
    heard: Option<Mark>,
    ended: bool,
    silent: bool,
}
#[bridge::callback]
unsafe extern "system" fn run(own: u64) -> u32 {
    let inner = *Box::from_raw(own as *mut Arc<Inner>);
    let header = Header { data: 0, length: 0, recorded: 0, user: 0, flags: 0, loops: 0, rest: [0; 2] };
    let mut player = Player { inner, wave: 0, rate: 0, headers: Box::new([header; PARTS]), data: vec![Vec::new(); PARTS], busy: [false; PARTS], paused: false, written: 0, marks: VecDeque::new(), song: None, later: None, rest: VecDeque::new(),
        tune: Tune::default(), stretch: None, asked: None, heard: None, ended: false, silent: false };
    while player.step() {}
    player.close();
    0
}
impl Player {
    unsafe fn step(&mut self) -> bool {
        let (want, seek) = {
            let mut shared = self.inner.shared.lock();
            if shared.quit {
                return false;
            }
            (shared.want.clone(), shared.seek.take())
        };
        self.follow(&want, seek);
        if want.playing && self.wave != 0 && !self.silent {
            self.feed(&want);
        }
        if self.wave != 0 && self.paused == want.playing {
            if want.playing { waveOutRestart(self.wave) } else { waveOutPause(self.wave) };
            self.paused = !want.playing;
        }
        self.tell(&want);
        WaitForSingleObject(self.inner.wake, if want.playing { 12 } else { 200 });
        true
    }
    /// Macht, was gerade verlangt wird: anderes Lied, andere Stelle, anderes danach
    unsafe fn follow(&mut self, want: &Want, seek: Option<f64>) {
        let heard = self.heard.map(|mark| mark.id);
        let Some(now) = &want.now else {
            if self.asked.take().is_some() {
                (self.song, self.later) = (None, None);
                self.clear();
            }
            return;
        };
        if self.asked.as_ref() != Some(now) {
            // Meist ist er von selbst schon dort.
            let there = heard == Some(now.0) && self.song.as_ref().is_some_and(|song| song.id == now.0);
            self.asked = Some(now.clone());
            if !there {
                self.load(now, seek.unwrap_or(want.from));
                return;
            }
        }
        // Das nächste liegt schon bereit, soll es aber nicht mehr sein.
        let ahead = [&self.song, &self.later].into_iter().flatten().any(|song| Some(song.id) != heard && want.next.as_ref().is_none_or(|next| next.0 != song.id));
        if let Some(to) = seek.or(self.heard.filter(|mark| ahead && mark.id == now.0).map(|mark| mark.time)) {
            match self.song.as_mut().filter(|song| song.id == now.0 && self.later.is_none()) {
                Some(song) => {
                    song.source.seek((to * f64::from(song.rate)) as u64);
                    song.time = to;
                    self.clear();
                }
                None => self.load(now, to),
            }
        }
    }
    unsafe fn load(&mut self, (id, path): &(u32, String), from: f64) {
        (self.song, self.later) = (None, None);
        self.clear();
        let Some(mut song) = Song::open(*id, path) else {
            self.inner.shared.lock().report.failed = Some(*id);
            return;
        };
        if from > 0.0 {
            song.source.seek((from * f64::from(song.rate)) as u64);
            song.time = from;
        }
        self.heard = Some(Mark { at: 0, id: *id, time: from, speed: 1.0, length: song.length });
        self.device(song.rate);
        self.song = Some(song);
    }
    unsafe fn device(&mut self, rate: u32) {
        if self.wave != 0 && self.rate == rate {
            return;
        }
        self.close();
        // WAVEFORMATEX: Kommazahlen mit 32 Bit, zwei Kanäle
        let mut format = [0u8; 18];
        for (at, part) in [(0, 3u32 | 2 << 16), (4, rate), (8, 8 * rate), (12, 8 | 32 << 16)] {
            format[at..at + 4].copy_from_slice(&part.to_le_bytes());
        }
        // WAVE_MAPPER, CALLBACK_EVENT
        self.silent = waveOutOpen(&mut self.wave, u32::MAX, format.as_ptr(), self.inner.wake, 0, 0x5_0000) != 0;
        if self.silent {
            self.wave = 0;
        }
        self.rate = rate;
    }
    unsafe fn close(&mut self) {
        if self.wave != 0 {
            self.clear();
            waveOutClose(self.wave);
            self.wave = 0;
        }
    }
    /// Wirft weg, was noch nicht zu hören war. Das Gerät zählt danach wieder ab 0.
    unsafe fn clear(&mut self) {
        if self.wave != 0 {
            waveOutReset(self.wave);
            for at in 0..PARTS {
                self.reclaim(at);
            }
            // Manche laufen nach dem Zurücksetzen von selbst weiter.
            self.paused = false;
        }
        (self.written, self.ended, self.stretch) = (0, false, None);
        self.marks.clear();
        self.rest.clear();
        let mut shared = self.inner.shared.lock();
        shared.ring.clear();
        (shared.end, shared.heard) = (0, 0);
    }
    unsafe fn reclaim(&mut self, at: usize) {
        if core::mem::take(&mut self.busy[at]) {
            waveOutUnprepareHeader(self.wave, &mut self.headers[at], size_of::<Header>() as u32);
        }
    }
    unsafe fn feed(&mut self, want: &Want) {
        self.tune.set(want.tone, self.rate);
        for at in 0..PARTS {
            // WHDR_DONE
            if self.busy[at] && (&raw const self.headers[at].flags).read_volatile() & 1 != 0 {
                self.reclaim(at);
            }
        }
        let count = (self.rate / EACH) as usize;
        // Der Reihe nach, sonst kämen Stücke durcheinander.
        while let Some(at) = self.busy.iter().position(|busy| !busy) {
            while self.rest.len() < count && self.read(want) {}
            if self.rest.is_empty() {
                break;
            }
            let mut piece: Vec<Pair> = self.rest.drain(..self.rest.len().min(count)).collect();
            self.tune.pass(&mut piece, want.loud);
            self.written += piece.len() as u64;
            {
                let mut shared = self.inner.shared.lock();
                shared.ring.extend(&piece);
                let old = shared.ring.len().saturating_sub(self.rate as usize);
                shared.ring.drain(..old);
                (shared.end, shared.rate) = (self.written, self.rate);
            }
            self.data[at] = piece;
            self.headers[at] = Header { data: self.data[at].as_ptr() as u64, length: 8 * self.data[at].len() as u32, recorded: 0, user: 0, flags: 0, loops: 0, rest: [0; 2] };
            let (header, size) = (&raw mut self.headers[at], size_of::<Header>() as u32);
            if waveOutPrepareHeader(self.wave, header, size) != 0 || waveOutWrite(self.wave, header, size) != 0 {
                // Etwa weil jemand das Gerät herausgezogen hat
                self.silent = true;
                return;
            }
            self.busy[at] = true;
        }
        if self.busy.iter().all(|busy| !busy) {
            match self.later.take() {
                Some(song) => {
                    self.device(song.rate);
                    self.clear();
                    self.song = Some(song);
                }
                None => self.ended = self.song.is_none() && self.asked.is_some(),
            }
        }
    }
    /// Liest das nächste Stück. `false`: Vorerst kommt nichts mehr.
    unsafe fn read(&mut self, want: &Want) -> bool {
        let Some(song) = &mut self.song else { return false };
        let mut new = Vec::new();
        let more = song.source.more(&mut new);
        let waiting = self.stretch.as_ref().map_or(0.0, Stretch::waiting) / f64::from(song.rate);
        self.marks.push_back(Mark { at: self.written + self.rest.len() as u64, id: song.id, time: song.time - waiting, speed: want.speed, length: song.length });
        song.time += new.len() as f64 / f64::from(song.rate);
        let mut out = Vec::new();
        if want.speed != 1.0 || self.stretch.is_some() {
            // Einmal an, bleibt es an: Umschalten mitten im Lied knackte.
            let stretch = self.stretch.get_or_insert_with(|| Stretch::new(song.rate));
            stretch.pass(&new, want.speed, &mut out);
            if !more {
                stretch.end(want.speed, &mut out);
            }
        } else {
            out = new;
        }
        self.rest.extend(out);
        if !more {
            self.song = None;
            self.stretch = None;
            if let Some(next) = want.next.as_ref().and_then(|(id, path)| Song::open(*id, path)) {
                if next.rate == self.rate { self.song = Some(next) } else { self.later = Some(next) }
            }
        }
        true
    }
    /// Meldet, was gerade zu hören ist.
    unsafe fn tell(&mut self, want: &Want) {
        let mut heard = 0;
        if self.wave != 0 {
            // TIME_SAMPLES
            let mut time = [2u32, 0, 0];
            if waveOutGetPosition(self.wave, &mut time, 12) == 0 && time[0] == 2 {
                heard = u64::from(time[1]).min(self.written);
            }
        }
        while self.marks.len() > 1 && self.marks[1].at <= heard {
            self.marks.pop_front();
        }
        if let Some(mark) = self.marks.front().filter(|mark| mark.at <= heard) {
            let time = mark.time + (heard - mark.at) as f64 / f64::from(self.rate.max(1)) * f64::from(mark.speed);
            self.heard = Some(Mark { time: time.max(0.0), ..*mark });
        }
        let mut shared = self.inner.shared.lock();
        shared.heard = heard;
        if let Some(mark) = self.heard {
            let place = if mark.length > 0.0 { mark.time.min(mark.length) } else { mark.time };
            shared.report = Report { id: mark.id, place, length: mark.length, ended: self.ended && want.playing, silent: self.silent, ..shared.report };
        }
    }
}
