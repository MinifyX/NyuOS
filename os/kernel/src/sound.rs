// SPDX-License-Identifier: GPL-2.0-or-later
//! Ton: mischt, was die Programme liefern, und füllt damit den Ring der Karte, immer nur wenige Stücke im Voraus.
//!
//! Der Kernel rechnet nur mit ganzen Zahlen und kennt eine einzige Form: 48000 Paare in der Sekunde, 16 Bit. Umrechnen ist Sache
//! der Bibliotheken. Läuft kein Strom, ruht nach einer Sekunde auch die Karte.
use crate::{desktop, memory::user, object::Object, println, process::Program, scheduler::{self, Event, Mutex, FOREVER, REALTIME}, sync::SpinLock, time::{self, MILLISECOND}};
use alloc::{collections::VecDeque, format, string::String, sync::{Arc, Weak}, vec::Vec};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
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
    /// Von welchem Programm er kommt und an wessen Schreibtisch es läuft. Danach richtet sich der Regler im Mixer.
    path: String,
    seat: u32,
    /// Was dort eingestellt ist, stumm ist 0
    share: AtomicU32,
    /// Hat schon einmal gespielt. Vorher steht er nicht im Mixer, manche Programme öffnen einen nur auf Vorrat.
    used: AtomicBool,
    inner: SpinLock<Inner>,
}
impl Drop for Stream {
    fn drop(&mut self) {
        if *self.used.get_mut() {
            desktop::sound::changed();
        }
    }
}

/// Der Regler eines Programms im Mixer
#[derive(Clone, PartialEq, Debug)]
pub struct Voice {
    pub path: String,
    pub loud: u32,
    pub mute: bool,
}
impl Voice {
    fn share(&self) -> u32 {
        if self.mute { 0 } else { self.loud }
    }
}
/// Alles, was der Mixer zeigt
#[derive(Clone, PartialEq, Debug)]
pub struct Board {
    pub loud: u32,
    pub mute: bool,
    pub voices: Vec<Voice>,
}
/// So viele Programme merkt er sich je Konto höchstens.
const MOST_VOICES: usize = 200;
/// So laut ist es, bis jemand etwas einstellt: 60 von 100. Mit Kopfhörern wäre alles andere ein Schreck.
const FIRST: u32 = if cfg!(feature = "selftest") { SOUND_FULL } else { SOUND_FULL * 36 / 100 };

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
    /// Wessen Einstellungen gelten, `None` bis sie geladen sind. Ist etwas anders als gespeichert?
    owner: Option<u32>,
    unsaved: bool,
    /// Programme, die jemand anders eingestellt hat als ganz laut
    voices: Vec<(u32, Voice)>,
}
static MIXER: Mutex<Mixer> = Mutex::new(Mixer { card: None, streams: Vec::new(), loud: SOUND_FULL, mute: false, next: 0, mixed: 0, silent: 0, peak: [0; 2], owner: None, unsaved: false, voices: Vec::new() });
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
        desktop::sound::changed();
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
            let share = self.share.load(Relaxed);
            let (loud, mut peak) = (inner.loud.map(|side| quieter(side as i32, share) as u32), [0; 2]);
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
pub fn open(process: u32, program: &Program, room: u32) -> Result<Object, Status> {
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
    let path = String::from_utf16_lossy(&program.path);
    let path = path.strip_prefix(r"\??\").map(String::from).unwrap_or(path);
    let share = mixer.voice(program.seat, &path).share();
    let stream = Arc::new(Stream { room: room as usize, process, path, seat: program.seat, share: AtomicU32::new(share), used: AtomicBool::new(false), inner: SpinLock::new(Inner { data, running: false, loud: [SOUND_FULL; 2], written: 0, played: 0, end: 0,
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
        if on && !self.used.swap(true, Relaxed) {
            desktop::sound::changed();
        }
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
    mixer.unsaved = true;
    drop(mixer);
    desktop::sound::changed();
    Ok(())
}

impl Mixer {
    /// Was für dieses Programm eingestellt ist
    fn voice(&self, seat: u32, path: &str) -> Voice {
        let known = self.voices.iter().find(|(own, voice)| *own == seat && voice.path.eq_ignore_ascii_case(path));
        known.map_or_else(|| Voice { path: path.into(), loud: SOUND_FULL, mute: false }, |known| known.1.clone())
    }
    /// Gibt jedem Strom dieses Kontos seine Lautstärke.
    fn share_out(&self, seat: u32) {
        for stream in self.streams.iter().filter_map(Weak::upgrade).filter(|stream| stream.seat == seat) {
            stream.share.store(self.voice(seat, &stream.path).share(), Relaxed);
        }
    }
}
/// Für den Mixer dieses Kontos, `None` ohne Karte
pub fn board(seat: u32) -> Option<Board> {
    let mixer = MIXER.lock();
    mixer.card.as_ref()?;
    let mut voices: Vec<Voice> = Vec::new();
    for stream in mixer.streams.iter().filter_map(Weak::upgrade).filter(|stream| stream.seat == seat && stream.used.load(Relaxed)) {
        if !voices.iter().any(|voice| voice.path.eq_ignore_ascii_case(&stream.path)) {
            voices.push(mixer.voice(seat, &stream.path));
        }
    }
    Some(Board { loud: mixer.loud, mute: mixer.mute, voices })
}
/// Stellt den Regler eines Programms.
pub fn set_voice(seat: u32, new: Voice) {
    let mut mixer = MIXER.lock();
    mixer.voices.retain(|(own, voice)| *own != seat || !voice.path.eq_ignore_ascii_case(&new.path));
    if new.mute || new.loud < SOUND_FULL {
        // Das am längsten nicht Angefasste muss weichen.
        if mixer.voices.iter().filter(|one| one.0 == seat).count() >= MOST_VOICES {
            let oldest = mixer.voices.iter().position(|one| one.0 == seat);
            oldest.map(|at| mixer.voices.remove(at));
        }
        mixer.voices.push((seat, new));
    }
    mixer.unsaved = true;
    mixer.share_out(seat);
}

/// Je Zeile Lautstärke, stumm und Pfad, die für alles zusammen hat keinen.
fn line(voice: &Voice) -> String {
    format!("{}|{}|{}", voice.loud, u32::from(voice.mute), voice.path)
}
fn read_line(line: &str) -> Option<Voice> {
    let mut parts = line.splitn(3, '|');
    let (loud, mute, path) = (parts.next()?.parse().ok()?, parts.next()?, parts.next()?);
    (loud <= SOUND_FULL && matches!(mute, "0" | "1")).then(|| Voice { path: path.into(), loud, mute: mute == "1" })
}
pub fn is_loaded(user: u32) -> bool {
    MIXER.lock().owner == Some(user)
}
/// Ab jetzt gilt, was dieser Benutzer gespeichert hat.
pub fn load(user: u32, lines: &[String]) {
    let mut mixer = MIXER.lock();
    let mut voices: Vec<Voice> = lines.iter().take(MOST_VOICES + 1).filter_map(|line| read_line(line)).collect();
    let whole = voices.iter().position(|voice| voice.path.is_empty()).map(|at| voices.remove(at));
    (mixer.loud, mixer.mute) = whole.map_or((FIRST, false), |whole| (whole.loud, whole.mute));
    voices.retain(|voice| !voice.path.is_empty());
    mixer.voices.retain(|one| one.0 != user);
    mixer.voices.extend(voices.into_iter().map(|voice| (user, voice)));
    (mixer.owner, mixer.unsaved) = (Some(user), false);
    mixer.share_out(user);
    drop(mixer);
    desktop::sound::changed();
}
/// Was zu speichern ist, wenn sich seit dem letzten Mal etwas geändert hat
pub fn unsaved(user: u32) -> Option<Vec<String>> {
    let mut mixer = MIXER.lock();
    if mixer.owner != Some(user) || !core::mem::take(&mut mixer.unsaved) {
        return None;
    }
    let whole = Voice { path: String::new(), loud: mixer.loud, mute: mixer.mute };
    Some([&whole].into_iter().chain(mixer.voices.iter().filter(|one| one.0 == user).map(|one| &one.1)).map(line).collect())
}
/// Das Speichern ging schief, beim nächsten Mal klappt es vielleicht.
pub fn save_again(user: u32) {
    let mut mixer = MIXER.lock();
    mixer.unsaved |= mixer.owner == Some(user);
}

#[cfg(feature = "selftest")]
pub fn test() {
    let voice = Voice { path: r"C:\Büro|a.exe".into(), loud: 1234, mute: true };
    assert!(read_line(&line(&voice)) == Some(voice.clone()));
    assert!(["", "1", "1|0", "65537|0|a", "-1|0|a", "1|2|a", "x|0|a"].iter().all(|line| read_line(line).is_none()));
    // Eigene Lautstärke des Stroms mal Regler des Programms
    let stream = Stream { room: FRAMES, process: 0, path: String::new(), seat: 0, share: AtomicU32::new(SOUND_FULL / 2), used: AtomicBool::new(false), inner: SpinLock::new(Inner {
        data: [[1000, -1000]; FRAMES].into_iter().collect(), running: true, loud: [SOUND_FULL, SOUND_FULL / 2], written: 0, played: 0, end: 0, heard: 0, peak: [0; 2], steady: false, event: None }) };
    let mut sum = [[7; 2]; FRAMES];
    stream.mix(&mut sum, FRAMES as u64);
    assert!(sum.iter().all(|pair| *pair == [507, -243]) && stream.state().peak == [500, 250], "{:?}", sum[0]);
    // Zwei Konten, eines davon speichert. Was wieder ganz laut ist, muss sich niemand merken.
    const USERS: [u32; 2] = [0xffff_fff0, 0xffff_fff1];
    let (owner, loud, mute, was) = { let mixer = MIXER.lock(); (mixer.owner, mixer.loud, mixer.mute, mixer.unsaved) };
    load(USERS[0], &["16384|0|".into(), line(&voice), "kaputt".into()]);
    assert!(is_loaded(USERS[0]) && unsaved(USERS[0]).is_none());
    set_voice(USERS[1], Voice { loud: 5, ..voice.clone() });
    set_voice(USERS[0], Voice { path: voice.path.to_uppercase().replace('Ü', "ü"), loud: 99, mute: false });
    let find = |user| MIXER.lock().voice(user, &voice.path);
    assert!((find(USERS[0]).share(), find(USERS[1]).share()) == (99, 0), "{:?}", find(USERS[0]));
    let lines = unsaved(USERS[0]).unwrap();
    assert!(lines.len() == 2 && lines[0] == "16384|0|" && lines[1].starts_with("99|0|") && unsaved(USERS[0]).is_none() && unsaved(USERS[1]).is_none(), "{lines:?}");
    save_again(USERS[0]);
    set_voice(USERS[0], Voice { loud: SOUND_FULL, mute: false, ..voice.clone() });
    assert!(unsaved(USERS[0]).is_some_and(|lines| lines == ["16384|0|"]));
    for at in 0..MOST_VOICES + 5 {
        set_voice(USERS[0], Voice { path: format!("{at}"), loud: 1, mute: false });
    }
    assert!(unsaved(USERS[0]).is_some_and(|lines| lines.len() == MOST_VOICES + 1 && lines[1] == "1|0|5"));
    let mut mixer = MIXER.lock();
    mixer.voices.retain(|one| !USERS.contains(&one.0));
    (mixer.owner, mixer.loud, mixer.mute, mixer.unsaved) = (owner, loud, mute, was);
}
