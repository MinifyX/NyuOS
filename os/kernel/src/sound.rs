// SPDX-License-Identifier: GPL-2.0-or-later
//! Ton: mischt, was die Programme liefern, und füllt damit den Ring der Karte, immer nur wenige Stücke im Voraus.
//!
//! Der Kernel rechnet nur mit ganzen Zahlen und kennt eine einzige Form: 48000 Paare in der Sekunde, 16 Bit. Umrechnen ist Sache
//! der Bibliotheken. Läuft kein Strom, ruht nach einer Sekunde auch die Karte.
use crate::{memory::user, object::Object, println, scheduler::{self, Event, Mutex, FOREVER, REALTIME}, sync::SpinLock, time::{self, MILLISECOND}};
use alloc::{collections::VecDeque, sync::{Arc, Weak}, vec::Vec};
use nt::{sound::*, Status};

mod hda;
use hda::{Card, FRAMES, PIECES};

/// So viele Stücke sind fertig, bevor sie drankommen. Weniger, und eine kurze Verzögerung wäre zu hören.
const AHEAD: usize = 3;
/// So viele Ströme gibt es höchstens zugleich. Der Mischer hat Vorrang vor allen Programmen und darf sie nicht aufhalten.
const MOST_TOGETHER: usize = 256;
/// So lange läuft die Karte ohne Ton weiter. Jedes Einschalten kann knacken.
const PATIENCE: u32 = 100;
/// So oft wird nachgesehen, falls die Karte sich nicht selbst meldet.
const LOOK: u64 = 5 * MILLISECOND;
/// So lange wartet ein Programm höchstens, bis die Karte gefunden ist.
const SEARCH: u64 = 3000 * MILLISECOND;

pub type Pair = [i16; 2];
struct Inner {
    data: VecDeque<Pair>,
    running: bool,
    loud: [u32; 2],
    written: u64,
    played: u64,
    /// Bis hierhin reicht sein Ton, gezählt wie `Mixer::mixed`
    end: u64,
    /// So viel hat er schon als gehört gemeldet, zurück geht es nie.
    heard: u64,
    peak: [u32; 2],
    /// Das letzte Stück war voll. Auf wen schon einmal vergeblich gewartet wurde, der hält die anderen nicht weiter auf.
    steady: bool,
    event: Option<Arc<Event>>,
}
/// Ein Strom eines Programms. Mit dem letzten Handle ist er weg.
pub struct Stream {
    room: usize,
    process: u32,
    inner: SpinLock<Inner>,
}

struct Mixer {
    card: Option<Card>,
    streams: Vec<Weak<Stream>>,
    loud: u32,
    mute: bool,
    /// Dieses Stück wird als Nächstes gefüllt.
    next: usize,
    /// So viele Paare hat der Ring insgesamt bekommen.
    mixed: u64,
    silent: u32,
    peak: [u32; 2],
}
static MIXER: Mutex<Mixer> = Mutex::new(Mixer { card: None, streams: Vec::new(), loud: SOUND_FULL, mute: false, next: 0, mixed: 0, silent: 0, peak: [0; 2] });
static WAKE: Event = Event::new(false);
/// Die Suche nach einer Karte ist vorbei.
static SEARCHED: Event = Event::new(true);

pub fn interrupt() {
    WAKE.set();
    scheduler::tick();
}
/// Die Karte braucht zum Aufwachen etwas Zeit, darum sucht sie der Thread selbst.
pub fn init() {
    let started = scheduler::spawn("Ton", REALTIME, || {
        let card = Card::find();
        println!("Tonkarte: {}", if card.is_some() { "bereit" } else { "nicht gefunden" });
        let found = card.is_some();
        MIXER.lock().card = card;
        SEARCHED.signal();
        while found {
            let next = MIXER.lock().work();
            WAKE.wait(next);
        }
    });
    if started.is_none() {
        SEARCHED.signal();
    }
}

impl Mixer {
    /// Füllt auf, was die Karte inzwischen gespielt hat. Liefert, wann spätestens wieder nachzusehen ist.
    fn work(&mut self) -> u64 {
        let Some(card) = &mut self.card else { return FOREVER };
        card.quiet();
        self.streams.retain(|stream| stream.strong_count() > 0);
        let all: Vec<Arc<Stream>> = self.streams.iter().filter_map(Weak::upgrade).filter(|stream| stream.inner.lock().running).collect();
        if !card.is_running() {
            if all.is_empty() {
                return FOREVER;
            }
            self.next = (card.piece() + 1) % PIECES;
            self.silent = 0;
            card.run(true);
        }
        let playing = card.piece();
        let mut ahead = (self.next + PIECES - playing) % PIECES;
        // Zu spät: Die Karte hat uns eingeholt.
        if !(1..=AHEAD + 1).contains(&ahead) {
            (self.next, ahead) = ((playing + 1) % PIECES, 1);
        }
        let loud = if self.mute { 0 } else { self.loud };
        for ahead in ahead..=AHEAD {
            // Das letzte Stück eilt noch nicht. Ist ein Programm nur gerade etwas spät dran, gibt es so keine Lücke.
            if ahead == AHEAD && all.iter().any(|stream| stream.is_late()) {
                break;
            }
            let mut sum = [[0i32; 2]; FRAMES];
            self.mixed += FRAMES as u64;
            all.iter().for_each(|stream| stream.mix(&mut sum, self.mixed));
            let mut sound = [[0i16; 2]; FRAMES];
            self.peak = [0; 2];
            for (pair, sum) in sound.iter_mut().zip(sum) {
                for side in 0..2 {
                    pair[side] = quieter(sum[side], loud).clamp(i16::MIN.into(), i16::MAX.into()) as i16;
                    self.peak[side] = self.peak[side].max(pair[side].unsigned_abs().into());
                }
            }
            card.fill(self.next, &sound);
            self.next = (self.next + 1) % PIECES;
            self.silent = if all.is_empty() { self.silent + 1 } else { 0 };
        }
        // Der ganze Ring ist dann längst still.
        if self.silent > PATIENCE {
            card.run(false);
            self.peak = [0; 2];
            return FOREVER;
        }
        time::now() + LOOK
    }
    /// Bis hierhin ist der Ton zu hören, gezählt wie `mixed`.
    fn heard(&self) -> u64 {
        let waiting = self.card.as_ref().map_or(0, |card| (self.next * FRAMES + PIECES * FRAMES - card.place()) % (PIECES * FRAMES));
        self.mixed.saturating_sub(waiting.min((AHEAD + 1) * FRAMES) as u64)
    }
}
fn quieter(value: i32, loud: u32) -> i32 {
    (i64::from(value) * i64::from(loud) >> 16) as i32
}

impl Stream {
    /// Bisher kam alles rechtzeitig, nur das nächste Stück ist noch nicht ganz da.
    fn is_late(&self) -> bool {
        let inner = self.inner.lock();
        inner.steady && inner.data.len() < FRAMES
    }
    /// Legt seinen Ton dazu. `end`: so weit reicht dieses Stück.
    fn mix(&self, sum: &mut [[i32; 2]; FRAMES], end: u64) {
        let event = {
            let mut inner = self.inner.lock();
            let count = inner.data.len().min(FRAMES);
            let (loud, mut peak) = (inner.loud, [0; 2]);
            for (sum, pair) in sum.iter_mut().zip(inner.data.drain(..count)) {
                for side in 0..2 {
                    let value = quieter(pair[side].into(), loud[side]);
                    peak[side] = peak[side].max(value.unsigned_abs());
                    sum[side] += value;
                }
            }
            inner.peak = peak;
            inner.steady = count == FRAMES;
            inner.played += count as u64;
            if count > 0 {
                inner.end = end - (FRAMES - count) as u64;
            }
            inner.event.clone()
        };
        if let Some(event) = event {
            event.set();
        }
    }
}

/// Neuer Strom, der höchstens so viele Paare aufnimmt
pub fn open(process: u32, room: u32) -> Result<Object, Status> {
    SEARCHED.wait_program(time::now() + SEARCH);
    if !(1..=MOST_SOUND).contains(&room) {
        return Err(Status::INVALID_PARAMETER);
    }
    let mut data = VecDeque::new();
    data.try_reserve_exact(room as usize).map_err(|_| Status::NO_MEMORY)?;
    let mut mixer = MIXER.lock();
    if mixer.card.is_none() {
        return Err(Status::NO_SUCH_DEVICE);
    }
    mixer.streams.retain(|stream| stream.strong_count() > 0);
    if mixer.streams.len() >= MOST_TOGETHER || mixer.streams.iter().filter_map(Weak::upgrade).filter(|stream| stream.process == process).count() >= MOST_STREAMS {
        return Err(Status::INSUFFICIENT_RESOURCES);
    }
    let stream = Arc::new(Stream { room: room as usize, process, inner: SpinLock::new(Inner { data, running: false, loud: [SOUND_FULL; 2], written: 0, played: 0, end: 0,
        heard: 0, peak: [0; 2], steady: false, event: None }) });
    mixer.streams.push(Arc::downgrade(&stream));
    Ok(Object::Sound(stream))
}
impl Stream {
    /// Nimmt alle Paare oder keines.
    pub fn write(&self, address: u64, count: u32) -> Result<(), Status> {
        let count = count as usize;
        if count > self.room {
            return Err(Status::INVALID_BUFFER_SIZE);
        }
        // Erst holen, dann sperren: Der Speicher des Programms kann fehlen.
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(count * 4).map_err(|_| Status::NO_MEMORY)?;
        bytes.resize(count * 4, 0);
        user::read_bytes(address, &mut bytes)?;
        let mut inner = self.inner.lock();
        if inner.data.len() + count > self.room {
            return Err(Status::BUFFER_TOO_SMALL);
        }
        inner.data.extend(bytes.chunks_exact(4).map(|four| [i16::from_le_bytes([four[0], four[1]]), i16::from_le_bytes([four[2], four[3]])]));
        inner.written += count as u64;
        Ok(())
    }
    pub fn run(&self, on: bool) {
        self.inner.lock().running = on;
        WAKE.signal();
    }
    pub fn forget(&self) -> Result<(), Status> {
        let mut inner = self.inner.lock();
        if inner.running {
            return Err(Status::INVALID_DEVICE_REQUEST);
        }
        inner.data.clear();
        (inner.written, inner.played, inner.end, inner.heard, inner.peak) = (0, 0, 0, 0, [0; 2]);
        Ok(())
    }
    pub fn set_loud(&self, loud: u64) -> Result<(), Status> {
        let loud = [loud as u32, (loud >> 32) as u32];
        if loud.iter().any(|&side| side > SOUND_FULL) {
            return Err(Status::INVALID_PARAMETER);
        }
        self.inner.lock().loud = loud;
        Ok(())
    }
    pub fn set_event(&self, event: Option<Arc<Event>>) {
        // Das alte erst nach der Sperre freigeben
        let _old = core::mem::replace(&mut self.inner.lock().event, event);
    }
    pub fn state(&self) -> SoundState {
        let heard = MIXER.lock().heard();
        let mut inner = self.inner.lock();
        inner.heard = inner.heard.max(inner.played.saturating_sub(inner.end.saturating_sub(heard)));
        SoundState { written: inner.written, heard: inner.heard, waiting: inner.data.len() as u32, room: self.room as u32, on: inner.running.into(), peak: inner.peak,
            ..SoundState::default() }
    }
}
/// Was für alle Ströme zusammen gilt
pub fn state() -> SoundState {
    SEARCHED.wait_program(time::now() + SEARCH);
    let mixer = MIXER.lock();
    SoundState { on: mixer.card.is_some().into(), loud: mixer.loud, mute: mixer.mute.into(), peak: mixer.peak, ..SoundState::default() }
}
pub fn change(action: u32, value: u64) -> Result<(), Status> {
    let mut mixer = MIXER.lock();
    match (action, value) {
        (SOUND_LOUD, 0..=0x1_0000) => mixer.loud = value as u32,
        (SOUND_MUTE, 0 | 1) => mixer.mute = value != 0,
        _ => return Err(Status::INVALID_PARAMETER),
    }
    Ok(())
}
