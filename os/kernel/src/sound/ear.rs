// SPDX-License-Identifier: GPL-2.0-or-later
//! Aufnehmen: Ein Programm holt sich hier ab, was das Mikrofon gehört hat. Ohne Erlaubnis (`crate::hearing`) kommt nur Stille, genau im selben Takt.
use super::*;
use crate::{hearing, process::Process};
use hda::Microphone;
use klang::mic::{Chain, Settings};

struct Inner {
    data: VecDeque<Pair>,
    running: bool,
    /// So viele Paare sind bisher angekommen, auch die, für die kein Platz mehr war.
    captured: u64,
    peak: [u32; 2],
    event: Option<Arc<Event>>,
    /// Ob das Programm etwas hören darf, `None` vor dem ersten Start
    allowed: Option<Arc<AtomicBool>>,
}
pub struct Ear {
    room: usize,
    process: u32,
    path: String,
    seat: u32,
    /// Gets the sound as it was recorded
    raw: AtomicBool,
    inner: SpinLock<Inner>,
}
impl Drop for Ear {
    fn drop(&mut self) {
        WAKE.signal();
    }
}
impl Ear {
    pub fn run(&self, on: bool, process: &Arc<Process>) {
        let allowed = on.then(|| hearing::start(process));
        {
            let mut inner = self.inner.lock();
            inner.running = on;
            if allowed.is_some() {
                inner.allowed = allowed;
            }
        }
        WAKE.signal();
    }
    /// Holt höchstens so viele Paare ab und liefert, wie viele es waren.
    pub fn read(&self, address: u64, count: u32) -> Result<u32, Status> {
        let count = (count as usize).min(self.room);
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(count * 4).map_err(|_| Status::NO_MEMORY)?;
        {
            let mut inner = self.inner.lock();
            let count = count.min(inner.data.len());
            bytes.extend(inner.data.drain(..count).flatten().flat_map(i16::to_le_bytes));
        }
        if !bytes.is_empty() {
            user::write_bytes(address, &bytes)?;
        }
        Ok(bytes.len() as u32 / 4)
    }
    pub fn forget(&self) -> Result<(), Status> {
        let mut inner = self.inner.lock();
        if inner.running {
            return Err(Status::INVALID_DEVICE_REQUEST);
        }
        inner.data.clear();
        (inner.captured, inner.peak) = (0, [0; 2]);
        Ok(())
    }
    pub fn set_raw(&self, raw: bool) {
        self.raw.store(raw, Relaxed);
    }
    pub fn set_event(&self, event: Option<Arc<Event>>) {
        let _old = core::mem::replace(&mut self.inner.lock().event, event);
    }
    pub fn state(&self) -> SoundState {
        let inner = self.inner.lock();
        SoundState { written: inner.captured, heard: inner.captured - inner.data.len() as u64, waiting: inner.data.len() as u32, room: self.room as u32, on: inner.running.into(), peak: inner.peak,
            ..SoundState::default() }
    }
    fn is_running(&self) -> bool {
        self.inner.lock().running
    }
    /// Nimmt es gerade auf, und darf es das auch?
    fn hears(&self) -> bool {
        let inner = self.inner.lock();
        inner.running && inner.allowed.as_ref().is_some_and(|allowed| allowed.load(Relaxed))
    }
    /// Ein Stück vom Mikrofon. `here`: Sein Benutzer sitzt vor dem Bildschirm, und das Mikrofon ist nicht stumm. Ist kein Platz mehr, fällt das Älteste weg.
    pub(super) fn give(&self, sound: &[Pair; FRAMES], here: bool) {
        let event = {
            let mut inner = self.inner.lock();
            let open = here && inner.allowed.as_ref().is_some_and(|allowed| allowed.load(Relaxed));
            let over = (inner.data.len() + FRAMES).saturating_sub(self.room).min(inner.data.len());
            inner.data.drain(..over);
            // In einen sehr kleinen Strom passt kein ganzes Stück.
            let kept = &sound[FRAMES - FRAMES.min(self.room)..];
            if open {
                inner.data.extend(kept);
            } else {
                inner.data.extend(core::iter::repeat_n([0; 2], kept.len()));
            }
            inner.captured += FRAMES as u64;
            inner.peak = if open { [0, 1].map(|side| sound.iter().map(|pair| u32::from(pair[side].unsigned_abs())).max().unwrap_or(0)) } else { [0; 2] };
            inner.event.clone()
        };
        if let Some(event) = event {
            event.set();
        }
    }
}

/// Neuer Strom vom Mikrofon, der höchstens so viele Paare aufhebt
pub fn open(process: u32, program: &Program, room: u32) -> Result<Object, Status> {
    SEARCHED.wait_program(time::now() + SEARCH);
    if !(1..=MOST_SOUND).contains(&room) {
        return Err(Status::INVALID_PARAMETER);
    }
    let mut data = VecDeque::new();
    // Nichts darf wachsen, während der Mischer wartet.
    data.try_reserve_exact(room as usize).map_err(|_| Status::NO_MEMORY)?;
    let mut mixer = MIXER.lock();
    if !mixer.has_microphone() {
        return Err(Status::NO_SUCH_DEVICE);
    }
    mixer.ears.retain(|ear| ear.strong_count() > 0);
    if mixer.ears.len() >= MOST_TOGETHER || mixer.ears.iter().filter_map(Weak::upgrade).filter(|ear| ear.process == process).count() >= MOST_STREAMS {
        return Err(Status::INSUFFICIENT_RESOURCES);
    }
    let path = String::from_utf16_lossy(&program.path);
    let path = path.strip_prefix(r"\??\").map(String::from).unwrap_or(path);
    let ear = Arc::new(Ear { room: room as usize, process, path, seat: program.seat, raw: AtomicBool::new(false), inner: SpinLock::new(Inner { data, running: false, captured: 0, peak: [0; 2], event: None, allowed: None }) });
    mixer.ears.push(Arc::downgrade(&ear));
    Ok(Object::Ear(ear))
}
impl Mixer {
    pub(super) fn has_microphone(&self) -> bool {
        self.card.iter().chain(&self.other).any(Card::has_microphone)
    }
    /// Verteilt, was das Mikrofon inzwischen gehört hat. Will niemand etwas hören, ist es aus.
    pub(super) fn hear(&mut self) -> u64 {
        let Some(card) = self.card.iter_mut().chain(&mut self.other).find(|card| card.has_microphone()) else { return FOREVER };
        self.ears.retain(|ear| ear.strong_count() > 0);
        let all: Vec<Arc<Ear>> = self.ears.iter().filter_map(Weak::upgrade).filter(|ear| ear.is_running()).collect();
        let listeners = all.iter().any(|ear| Some(ear.seat) == self.owner && ear.hears());
        if self.listens != listeners {
            self.listens = listeners;
            desktop::sound::changed();
        }
        if all.is_empty() {
            card.record(false);
            return FOREVER;
        }
        if !card.is_recording() {
            card.record(true);
            self.taken = card.heard_piece();
            // Nothing from the last recording may echo in this one.
            self.chain = None;
        }
        if self.chain.is_none() {
            let set = card.microphone().zip(self.owner).and_then(|(microphone, owner)| self.shapes.of(owner, &name(microphone)));
            self.chain = Some(Chain::new(SOUND_RATE, set.unwrap_or(Settings::NEW)));
        }
        let now = card.heard_piece();
        while self.taken != now {
            let sound = card.take(self.taken);
            let tuned = self.chain.as_mut().and_then(|chain| run(chain, &sound));
            for ear in &all {
                let own = tuned.as_ref().filter(|_| !ear.raw.load(Relaxed)).unwrap_or(&sound);
                ear.give(own, !self.deaf && Some(ear.seat) == self.owner);
            }
            self.taken = (self.taken + 1) % PIECES;
        }
        time::now() + LOOK
    }
}
/// Sends a piece through the chain. `None`: It stays exactly as it is.
fn run(chain: &mut Chain, sound: &[Pair; FRAMES]) -> Option<[Pair; FRAMES]> {
    if chain.is_idle() {
        return None;
    }
    let mut wide = sound.map(|pair| pair.map(i32::from));
    chain.run(&mut wide);
    Some(wide.map(|pair| pair.map(|value| value.clamp(i16::MIN.into(), i16::MAX.into()) as i16)))
}
/// Under this name its settings are kept.
fn name(microphone: Microphone) -> String {
    format!("{:08x} {}", microphone.chip, microphone.socket)
}
/// How the microphones of each account sound
pub(super) struct Shapes(Vec<(u32, String, Settings)>);
impl Shapes {
    pub(super) const NEW: Shapes = Shapes(Vec::new());
    /// So many microphones are remembered for each account, the one not touched for the longest time has to go.
    const MOST: usize = 20;
    fn of(&self, user: u32, name: &str) -> Option<Settings> {
        self.0.iter().find(|one| one.0 == user && one.1 == name).map(|one| one.2)
    }
    fn set(&mut self, user: u32, name: &str, set: Settings) {
        self.0.retain(|one| one.0 != user || one.1 != name);
        if set == Settings::NEW {
            return;
        }
        if self.0.iter().filter(|one| one.0 == user).count() >= Self::MOST {
            let oldest = self.0.iter().position(|one| one.0 == user);
            oldest.map(|at| self.0.remove(at));
        }
        self.0.push((user, name.into(), set));
    }
    /// One line for each: `Mikrofon|name|settings`
    pub(super) fn lines(&self, user: u32) -> impl Iterator<Item = String> + '_ {
        self.0.iter().filter(move |one| one.0 == user).map(|(_, name, set)| format!("{LINE}{name}|{}", set.write()))
    }
    pub(super) fn load(&mut self, user: u32, lines: &[String]) {
        self.forget(user);
        for (name, set) in lines.iter().filter_map(|line| line.strip_prefix(LINE)?.split_once('|')) {
            if let Some(set) = Settings::read(set).filter(|_| !name.is_empty()) {
                self.set(user, name, set);
            }
        }
    }
    pub(super) fn forget(&mut self, user: u32) {
        self.0.retain(|one| one.0 != user);
    }
}
const LINE: &str = "Mikrofon|";
impl Mixer {
    fn microphone(&self) -> Option<Microphone> {
        self.card.iter().chain(&self.other).find_map(Card::microphone)
    }
}
/// What the microphone in use is called and how it sounds for this account
pub fn tuned(seat: u32) -> Option<(&'static str, Settings)> {
    SEARCHED.wait_program(time::now() + SEARCH);
    let mixer = MIXER.lock();
    let microphone = mixer.microphone()?;
    Some((if microphone.built_in { "Eingebautes Mikrofon" } else { "Angestecktes Mikrofon" }, mixer.shapes.of(seat, &name(microphone)).unwrap_or(Settings::NEW)))
}
/// Changes it, heard at once by every program that is listening.
pub fn tune(seat: u32, set: Settings) -> Result<(), Status> {
    let mut mixer = MIXER.lock();
    let name = name(mixer.microphone().ok_or(Status::NO_SUCH_DEVICE)?);
    mixer.shapes.set(seat, &name, set);
    if mixer.owner == Some(seat) {
        if let Some(chain) = &mut mixer.chain {
            chain.set(set);
        }
    }
    mixer.unsaved = true;
    Ok(())
}
/// Welche Programme dieses Kontos gerade zuhören, und ob das Mikrofon stumm ist
pub fn listeners(seat: u32) -> (Vec<String>, bool) {
    let mixer = MIXER.lock();
    let mut names: Vec<String> = Vec::new();
    for ear in mixer.ears.iter().filter_map(Weak::upgrade).filter(|ear| ear.seat == seat && mixer.owner == Some(seat) && ear.hears()) {
        if !names.iter().any(|name| name.eq_ignore_ascii_case(&ear.path)) {
            names.push(ear.path.clone());
        }
    }
    (names, mixer.deaf)
}
/// Schaltet das Mikrofon für alle Programme stumm. Das kann nur, wer am PC sitzt, kein Programm.
pub fn set_deaf(on: bool) {
    MIXER.lock().deaf = on;
    desktop::sound::changed();
}

#[cfg(feature = "selftest")]
pub fn test() {
    let ear = |room: usize, allowed: bool| Ear { room, process: 0, path: String::new(), seat: 0, raw: AtomicBool::new(false), inner: SpinLock::new(Inner { data: VecDeque::with_capacity(room), running: true, captured: 0, peak: [0; 2], event: None,
        allowed: Some(Arc::new(AtomicBool::new(allowed))) }) };
    let loud: [Pair; FRAMES] = core::array::from_fn(|at| [at as i16, -(at as i16)]);
    // Ohne Ja, mit stummem Mikrofon und vor einem fremden Bildschirm kommt nur Stille, aber gleich viel davon.
    for (allowed, here, hears) in [(true, true, true), (false, true, false), (true, false, false)] {
        let ear = ear(2 * FRAMES, allowed);
        ear.give(&loud, here);
        let (state, inner) = (ear.state(), ear.inner.lock());
        assert!((state.written, state.waiting, state.heard) == (FRAMES as u64, FRAMES as u32, 0) && inner.data.iter().eq(if hears { &loud } else { &[[0; 2]; FRAMES] }), "{allowed} {here}");
        assert!(state.peak == if hears { [FRAMES as u32 - 1; 2] } else { [0; 2] } && ear.room == 2 * FRAMES);
    }
    // Wer nicht abholt, verliert das Älteste, und an der Zahl sieht er es.
    for (room, waiting) in [(2 * FRAMES, 2 * FRAMES), (FRAMES + 7, FRAMES + 7), (5, 5)] {
        let ear = ear(room, true);
        (0..3).for_each(|_| ear.give(&loud, true));
        let state = ear.state();
        assert!((state.written, state.waiting as usize) == (3 * FRAMES as u64, waiting) && state.heard == (3 * FRAMES - waiting) as u64, "{state:?}");
        assert!(ear.inner.lock().data.back() == loud.last() && ear.forget().is_err());
    }
    // Tuned while it runs: louder with more bass, and off again every bit is as it came.
    let mut chain = Chain::new(SOUND_RATE, Settings::NEW);
    let deep: [Pair; FRAMES] = core::array::from_fn(|at| [if at / 240 % 2 == 0 { 3000 } else { -3000 }; 2]);
    assert!(run(&mut chain, &deep).is_none());
    let mut set = Settings { on: true, ..Settings::NEW };
    set.bands[1].gain = 120;
    chain.set(set);
    let last = (0..50).filter_map(|_| run(&mut chain, &deep)).last().unwrap();
    assert!((8_000..16_000).contains(&last.iter().map(|pair| pair[0]).max().unwrap()), "{:?}", last[200]);
    chain.set(Settings { on: false, ..set });
    (0..10).for_each(|_| _ = run(&mut chain, &deep));
    assert!(run(&mut chain, &deep).is_none());
    // Each account has its own, and for each microphone.
    let mut shapes = Shapes::NEW;
    shapes.set(1, "a", set);
    shapes.set(1, "b", Settings { noise: true, ..set });
    shapes.set(2, "a", Settings { even: true, ..set });
    let lines: Vec<String> = shapes.lines(1).collect();
    let mut again = Shapes::NEW;
    again.load(1, &lines);
    assert!(lines.len() == 2 && again.of(1, "a") == Some(set) && again.of(1, "b") == shapes.of(1, "b") && again.of(2, "a").is_none(), "{lines:?}");
    again.load(1, &["Mikrofon|a|kaputt".into(), format!("Mikrofon||{}", set.write()), "Mikrofon|".into(), lines[1].clone()]);
    assert!(again.of(1, "a").is_none() && again.0.len() == 1);
    // What is as it was at first nobody has to remember.
    again.set(1, "b", Settings::NEW);
    assert!(again.0.is_empty());
    (0..Shapes::MOST + 3).for_each(|at| shapes.set(1, &format!("{at}"), set));
    assert!(shapes.lines(1).count() == Shapes::MOST && shapes.of(1, "2").is_none() && shapes.of(1, "3").is_some() && shapes.of(2, "a").is_some());
}
