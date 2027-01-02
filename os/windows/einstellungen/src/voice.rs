// SPDX-License-Identifier: GPL-2.0-or-later
//! The window "Klang vom Mikrofon". What is seen and what a click does is in `mikroblatt`, here are the streams, the registry and files.
//!
//! The sample is only kept in memory and is gone with the window.
use crate::{disk, store};
use alloc::{boxed::Box, format, string::String, vec, vec::Vec};
use blatt::base::BAR;
use client::ntdll::{NyuControlSound, NyuMicrophone, NyuOpenSound, NyuQuerySound, NyuReadSound, NyuWriteSound};
use core::ptr::null_mut;
use grafik::{Surface, TextCache};
use klang::{mic::{Chain, Settings}, Pair};
use klangwerk::voice::WINDOW;
use mikroblatt::{state::{preset, LONGEST}, Act, Field, Job, Own, Recording, State};
use nt::{hearing::{HEAR_SOUND, HEAR_TUNE}, sound::*, Status};
use rahmen::{beside, clip, files::{self, Ask, Place}, window::{run as show, Held, Look, Part, Pointer, Program, Setup}};

#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn PostMessageW(window: u64, message: u32, first: u64, second: i64) -> i32;
}
/// Own presets, next to what the kernel keeps about sound
const KEY: &str = r"Software\NyuOS\Ton";
const VALUE: &str = "Mikrofonklänge";
const FILES: &str = "Mikrofonklang\0*.nyumikrofon\0Alle Dateien\0*.*\0";
/// First line of an exported preset
const HEAD: &str = "NyuOS Mikrofonklang 1";
/// After so many milliseconds of nothing it says what may be missing, and after so many it gives up.
const DOUBT: u64 = 1_500;
const PATIENCE: u64 = 30_000;
/// So many pairs are always waiting to be played, 60 ms. With fewer a busy computer could stutter, with more a change would be heard late.
const AHEAD: usize = 6 * SOUND_STEP as usize;
const STEP: usize = SOUND_STEP as usize;

/// Something of the kernel that is closed in the end
struct Stream(u64);
impl Drop for Stream {
    fn drop(&mut self) {
        unsafe { client::ntdll::NtClose(self.0) };
    }
}
impl Stream {
    fn open(room: u32) -> Result<Stream, Status> {
        let mut handle = 0;
        match unsafe { NyuOpenSound(&mut handle, room) } {
            Status::SUCCESS => Ok(Stream(handle)),
            status => Err(status),
        }
    }
    fn control(&self, action: u32, value: u64) -> bool {
        unsafe { NyuControlSound(self.0, action, value as nt::Full) == Status::SUCCESS }
    }
    fn state(&self) -> SoundState {
        let mut state = SoundState::default();
        unsafe { NyuQuerySound(self.0, &mut state) };
        state
    }
}
/// Name of the microphone and how it sounds now
fn tuned() -> Option<(String, Settings)> {
    let (mut buffer, mut needed) = (vec![0u8; 1024], 0);
    if unsafe { NyuMicrophone(HEAR_SOUND, buffer.as_mut_ptr(), buffer.len() as u32, &mut needed) } != Status::SUCCESS {
        return None;
    }
    let (name, set) = core::str::from_utf8(buffer.get(..needed as usize)?).ok()?.split_once('\n')?;
    Some((name.into(), Settings::read(set)?))
}
fn tune(set: &Settings) -> bool {
    let text = set.write();
    unsafe { NyuMicrophone(HEAR_TUNE, text.as_ptr().cast_mut(), text.len() as u32, null_mut()) == Status::SUCCESS }
}

/// Plays the sample over and over, changed in the same way as the kernel changes the microphone.
struct Player {
    stream: Stream,
    chain: Chain,
    at: usize,
    /// How loud the last step was, times 65536
    loud: i64,
}
impl Player {
    fn new(set: Settings, loud: f64) -> Result<Player, Status> {
        Ok(Player { stream: Stream::open(4 * AHEAD as u32)?, chain: Chain::new(SOUND_RATE, set), at: 0, loud: (loud * 65536.0) as i64 })
    }
    fn feed(&mut self, sample: &[i16], set: Settings, loud: f64) -> bool {
        if set != self.chain.settings() {
            self.chain.set(set);
        }
        let goal = (loud * 65536.0) as i64;
        while !sample.is_empty() && (self.stream.state().waiting as usize) < AHEAD {
            let mut step: [Pair; STEP] = core::array::from_fn(|at| [sample[(self.at + at) % sample.len()].into(); 2]);
            self.at = (self.at + STEP) % sample.len();
            self.chain.run(&mut step);
            let from = core::mem::replace(&mut self.loud, goal);
            let out: [[i16; 2]; STEP] = core::array::from_fn(|at| {
                let loud = from + (goal - from) * at as i64 / STEP as i64;
                step[at].map(|value| (i64::from(value) * loud >> 16).clamp(i16::MIN.into(), i16::MAX.into()) as i16)
            });
            if unsafe { NyuWriteSound(self.stream.0, out.as_ptr(), STEP as u32) } != Status::SUCCESS {
                return false;
            }
        }
        self.stream.control(SOUND_RUN, 1)
    }
}
struct Ear {
    stream: Stream,
    sound: Vec<i16>,
    begun: u64,
    heard: bool,
}
impl Ear {
    fn new(now: u64) -> Result<Ear, &'static str> {
        let stream = Stream::open(SOUND_RATE | SOUND_HEAR).map_err(|status| match status {
            Status::NO_SUCH_DEVICE => "Es ist kein Mikrofon mehr da",
            _ => "Das Mikrofon lässt sich gerade nicht öffnen",
        })?;
        // As it comes from the microphone, otherwise the curve would count twice.
        if !stream.control(SOUND_RAW, 1) || !stream.control(SOUND_RUN, 1) {
            return Err("Das Mikrofon lässt sich gerade nicht öffnen");
        }
        Ok(Ear { stream, sound: Vec::new(), begun: now, heard: false })
    }
    /// Takes what has come. `true`: That is enough.
    fn take(&mut self) -> bool {
        let mut pairs = [[0i16; 2]; STEP];
        loop {
            let mut count = 0;
            if unsafe { NyuReadSound(self.stream.0, pairs.as_mut_ptr(), STEP as u32, &mut count) } != Status::SUCCESS || count == 0 {
                return self.sound.len() >= LONGEST;
            }
            let new = &pairs[..count as usize];
            // Without a yes on the card there is only silence. That is not part of the sample.
            self.heard |= new.iter().any(|pair| *pair != [0; 2]);
            if self.heard {
                self.sound.extend(new.iter().map(|pair| ((i32::from(pair[0]) + i32::from(pair[1])) / 2) as i16).take(LONGEST - self.sound.len().min(LONGEST)));
            }
        }
    }
}
/// Start and end of the sample are soft, otherwise it would click each time it starts over.
fn soften(sound: &mut [i16]) {
    let long = (sound.len() / 2).min(STEP);
    for at in 0..long {
        let end = sound.len() - 1 - at;
        for place in [at, end] {
            sound[place] = (i32::from(sound[place]) * at as i32 / long as i32) as i16;
        }
    }
}

struct Desk {
    state: State,
    ear: Option<Ear>,
    player: Option<Player>,
    window: u64,
    now: u64,
}
impl Desk {
    fn new() -> Desk {
        let mut state = State::default();
        state.calm = crate::taskbar::look() & nt::option::BAR_CALM != 0;
        let (name, set) = tuned().map_or((None, Settings::NEW), |(name, set)| (Some(name), set));
        state.begin(name, set, store::lines(KEY, VALUE).iter().filter_map(|line| Own::read(line)).collect());
        Desk { state, ear: None, player: None, window: 0, now: 0 }
    }
    /// What the sample is played with
    fn version(&self) -> Settings {
        Settings { on: self.state.set.on && self.state.after, ..self.state.set }
    }
    unsafe fn job(&mut self, job: Job) {
        match job {
            Job::Tune => if !tune(&self.state.set) {
                self.state.hint = "Das ließ sich am Mikrofon nicht ändern".into();
            },
            Job::Keep => if !store::set_lines(KEY, VALUE, &self.state.own.iter().map(Own::write).collect::<Vec<_>>()) {
                self.state.hint = "Deine eigenen ließen sich nicht speichern".into();
            },
            Job::Play => match Player::new(self.version(), self.state.balance()) {
                Ok(player) => (self.player, self.state.playing) = (Some(player), Some(0.0)),
                Err(_) => self.state.hint = "Der Ton lässt sich gerade nicht abspielen".into(),
            },
            Job::Stop => self.stop(),
            Job::Record => {
                self.stop();
                match Ear::new(self.now) {
                    Ok(ear) => self.ear = Some(ear),
                    Err(why) => self.state.failed(why),
                }
            }
            Job::Finish => self.finish(),
            Job::Export(at) => {
                let Some(bands) = self.state.bands_of(at) else { return };
                let own = Own { name: self.state.name_of(at).into(), bands };
                let name: String = own.name.chars().map(|c| if r#"\/:*?"<>|"#.contains(c) { '-' } else { c }).collect();
                if let Some(path) = files::ask(self.window, &Ask { caption: "Mikrofonklang exportieren", filter: FILES, index: 1, name: &name, ending: Some("nyumikrofon"), folder: Place::Documents }) {
                    self.state.hint = match files::write(&path, format!("{HEAD}\r\n{}\r\n", own.write()).as_bytes()) {
                        Ok(()) => format!("{} ist exportiert", own.name),
                        Err(code) => format!("Das ließ sich nicht speichern, Fehler {code}"),
                    };
                }
            }
            Job::Import => if let Some(path) = files::ask(self.window, &Ask { caption: "Mikrofonklang importieren", filter: FILES, index: 1, name: "", ending: None, folder: Place::Documents }) {
                match files::read(&path, 4096).ok().and_then(|bytes| parse(&bytes)) {
                    Some(own) => self.state.imported(own),
                    None => self.state.hint = "Das ist kein Mikrofonklang".into(),
                }
            },
            Job::Back => {
                disk::open(&beside("Einstellungen.exe"), "ms-settings:sound");
                // WM_CLOSE
                PostMessageW(self.window, 0x10, 0, 0);
            }
        }
    }
    fn stop(&mut self) {
        self.player = None;
        self.state.stopped();
    }
    fn finish(&mut self) {
        let Some(mut ear) = self.ear.take() else { return };
        ear.take();
        if !ear.heard {
            return self.state.failed("");
        }
        soften(&mut ear.sound);
        self.state.recorded(ear.sound);
    }
    /// Everything that goes on by itself
    fn run(&mut self) {
        if let Some(ear) = &mut self.ear {
            let (done, waited) = (ear.take(), self.now.saturating_sub(ear.begun));
            if ear.heard && self.state.recording == Recording::Waits {
                (self.state.recording, self.state.hint) = (Recording::Runs, mikroblatt::state::SENTENCE.into());
            } else if !ear.heard && waited > PATIENCE {
                self.ear = None;
                self.state.failed("Vom Mikrofon kam nur Stille");
            } else if !ear.heard && waited > DOUBT {
                self.state.hint = "Noch ist es still. Sag auf der Karte Ja, oder ist das Mikrofon stumm?".into();
            }
            if done {
                self.finish();
            }
        }
        let (set, loud) = (self.version(), self.state.balance());
        let Some(player) = &mut self.player else { return };
        if !player.feed(&self.state.sample, set, loud) {
            self.stop();
            self.state.hint = "Der Ton lässt sich gerade nicht abspielen".into();
            return;
        }
        let long = self.state.sample.len().max(1);
        let heard = (player.stream.state().heard % long as u64) as usize;
        self.state.playing = Some(heard as f64 / long as f64);
        if heard >= WINDOW {
            let now = self.state.sample[heard - WINDOW..heard].to_vec();
            self.state.hears(&now);
        }
    }
}
/// What is in an exported file
fn parse(bytes: &[u8]) -> Option<Own> {
    let mut lines = core::str::from_utf8(bytes).ok()?.trim_start_matches('\u{feff}').lines();
    (lines.next()?.trim_end() == HEAD).then(|| Own::read(lines.next()?))?
}
impl Program for Desk {
    fn draw(&mut self, look: &Look, image: &mut Surface, cache: &mut TextCache) {
        let base = &mut self.state.base;
        (base.scale, base.tint, base.front, base.maximized) = (look.scale, look.tint, look.front, look.maximized);
        self.state.draw(image, cache);
    }
    fn part(&self, x: i32, y: i32) -> Part {
        match self.state.base.at(x, y) {
            Some(Act::Minimize) => Part::Minimize,
            Some(Act::Maximize) => Part::Maximize,
            Some(Act::Close) => Part::Close,
            None if self.state.base.scale.from(y) < BAR => Part::Title,
            _ => Part::Inside,
        }
    }
    fn point_at(&mut self, part: Option<Part>) {
        self.state.base.hot = match part {
            Some(Part::Minimize) => Some(Act::Minimize),
            Some(Part::Maximize) => Some(Act::Maximize),
            Some(Part::Close) => Some(Act::Close),
            _ => None,
        };
    }
    fn press(&mut self, x: i32, y: i32, held: Held) {
        self.state.press(x, y, held.shift);
    }
    fn release(&mut self, x: i32, y: i32) {
        self.state.release(x, y);
    }
    fn hover(&mut self, x: i32, y: i32) -> bool {
        self.state.hover(x, y)
    }
    fn leave(&mut self) {
        self.state.base.hot = None;
    }
    fn wheel(&mut self, delta: i32, x: i32, y: i32, _held: Held) {
        self.state.wheel(delta, x, y);
    }
    fn context(&mut self, x: i32, y: i32) {
        self.state.context(x, y);
    }
    fn key(&mut self, code: u32, held: Held) -> bool {
        if held.ctrl && !held.alt && self.state.entry.is_some() {
            // Ctrl+C, Ctrl+X and Ctrl+V
            match code {
                0x43 | 0x58 => {
                    if let Some(text) = self.state.marked() {
                        unsafe { clip::copy(self.window, text) };
                        if code == 0x58 {
                            self.state.key(8, false, false);
                        }
                    }
                    return true;
                }
                0x56 => {
                    let text = unsafe { clip::paste(self.window) };
                    self.state.paste(&text);
                    return true;
                }
                _ => {}
            }
        }
        self.state.key(code, held.ctrl, held.shift)
    }
    fn letter(&mut self, c: char) {
        self.state.letter(c);
    }
    fn pointer(&self, x: i32, y: i32) -> Pointer {
        match self.state.base.at(x, y) {
            Some(Act::Field(Field::Name | Field::Hertz | Field::Gain | Field::Width)) => Pointer::Text,
            _ => Pointer::Arrow,
        }
    }
    fn set_time(&mut self, now: u64) {
        self.now = now;
        self.state.set_time(now);
    }
    fn next(&self) -> u32 {
        self.state.next()
    }
    fn work(&mut self, window: u64) {
        self.window = window;
        for job in core::mem::take(&mut self.state.jobs) {
            unsafe { self.job(job) };
        }
        self.run();
    }
    fn close(&mut self, _window: u64) -> bool {
        // A name that is still being written counts.
        self.state.finish(true);
        for job in core::mem::take(&mut self.state.jobs) {
            if matches!(job, Job::Keep | Job::Tune) {
                unsafe { self.job(job) };
            }
        }
        true
    }
}
/// Opens the window, as a program of its own.
pub fn open() -> bool {
    unsafe { disk::open(&beside("Einstellungen.exe"), "/mikrofonklang") }
}
/// For the self-test: The whole way with a calculated tone instead of a voice
fn check() -> Result<(), String> {
    let wrong = |what: &str| Err(String::from(what));
    let own = Own { name: "Für Gespräche".into(), bands: preset(3) };
    if parse(format!("\u{feff}{HEAD}\r\n{}\r\n", own.write()).as_bytes()) != Some(own) || parse(b"Etwas anderes\nx|1").is_some() || parse(&[0xff; 40]).is_some() {
        return wrong("Exported presets are not read as they were written");
    }
    // What the microphone is set to stays as it is, whatever happens in between.
    match tuned() {
        Some((_, old)) => {
            let set = Settings { on: true, bands: preset(1), ..old };
            let kept = tune(&set) && tuned().is_some_and(|now| now.1 == set);
            if !tune(&old) || !kept || tuned().is_none_or(|now| now.1 != old) {
                return wrong("The kernel does not keep how the microphone sounds");
            }
            let ear = Ear::new(0)?;
            if ear.heard {
                return wrong("Heard something before reading");
            }
        }
        None if tune(&Settings::NEW) => return wrong("Without a microphone something was set"),
        None => {}
    }
    if unsafe { NyuMicrophone(HEAR_TUNE, c"1|2|3".as_ptr().cast_mut().cast(), 5, null_mut()) } == Status::SUCCESS {
        return wrong("Nonsense was taken for a setting");
    }
    // A hum with overtones that comes and goes
    let (mut sound, mut past) = (Vec::new(), [0i32; 2]);
    for at in 0..SOUND_RATE as i32 * 2 {
        let saw = (at % 400 - 200) * 60 * (at % 9_600).min(4_800) / 4_800;
        past = [(past[0] * 3 + saw) / 4, past[0]];
        sound.push(((past[0] + past[1]) / 2) as i16);
    }
    soften(&mut sound);
    if sound[0] != 0 || sound[sound.len() - 1] != 0 {
        return wrong("The sample does not end softly");
    }
    let mut desk = Desk::new();
    desk.state.begin(Some("Prüfung".into()), Settings { on: true, bands: preset(3), ..Settings::NEW }, Vec::new());
    desk.state.recorded(sound);
    if desk.state.picture.is_none() || desk.state.jobs != [Job::Play] {
        return wrong("Nothing was recognized in the sample");
    }
    let (mut image, mut cache) = (Surface::new(1360, 864, 0).ok_or("Not enough memory")?, TextCache::new());
    desk.state.draw(&mut image, &mut cache);
    if desk.state.base.area_of(Act::Play).is_none() || desk.state.base.area_of(Act::Point(4)).is_none() {
        return wrong("Something is missing on the page");
    }
    // Without a sound card there is nothing to play on.
    let mut all = SoundState::default();
    unsafe { NyuQuerySound(0, &mut all) };
    if all.on != 0 {
        let (set, loud) = (desk.version(), desk.state.balance());
        let mut player = Player::new(set, loud).map_err(|status| format!("No stream to play the sample: {status:?}"))?;
        if !player.feed(&desk.state.sample, set, loud) || player.stream.state().written < AHEAD as u64 {
            return wrong("The sample is not played");
        }
    }
    Ok(())
}
pub unsafe fn run(order: &str) -> u32 {
    if order == "pruefen" {
        check().unwrap_or_else(|message| panic!("{message}"));
        return 0;
    }
    let setup = Setup { class: "NyuMikrofonklang", name: "Klang vom Mikrofon", size: (1360, 864), least: (1000, 640), drops: false, prepare: |line| line };
    show(setup, || Box::new(Desk::new()))
}
