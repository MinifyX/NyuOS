// SPDX-License-Identifier: GPL-2.0-or-later
//! Ton: mischt, was die Programme liefern, und füllt damit den Ring der Karte, immer nur wenige Stücke im Voraus.
//!
//! Der Kernel rechnet nur mit ganzen Zahlen und kennt eine einzige Form: 48000 Paare in der Sekunde, 16 Bit. Umrechnen ist Sache
//! der Bibliotheken. Läuft kein Strom, ruht nach einer Sekunde auch die Karte.
use crate::{desktop, memory::user, object::Object, println, process::Program, scheduler::{self, Event, Mutex, FOREVER, REALTIME}, sync::SpinLock, time::{self, MILLISECOND}};
use alloc::{collections::VecDeque, format, string::String, sync::{Arc, Weak}, vec::Vec};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use nt::{sound::*, Status};

pub mod ear;
pub mod events;
mod hda;
use hda::{Card, FRAMES, PIECES};
use events::Clip;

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
    /// Nummer in `Mixer::buses` oder `STRAIGHT`
    bus: AtomicU32,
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
/// Wer will, fasst Programme zu Kanälen zusammen. Jeder hat seinen eigenen Regler, der mit dem des Programms zusammen gilt.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Channel {
    Game,
    Talk,
    Music,
    System,
}
impl Channel {
    pub const ALL: [Channel; 4] = [Channel::Game, Channel::Talk, Channel::Music, Channel::System];
    /// Wohin ein Programm gehört, solange es niemand verschoben hat. Was hier niemand kennt, etwa ein Browser, kommt zu „System“.
    pub fn guess(path: &str) -> Channel {
        const TALK: &[&str] = &["discord", "discordptb", "discordcanary", "vesktop", "teams", "ms-teams", "zoom", "skype", "ts3client_win64", "ts3client_win32", "teamspeak", "mumble", "signal", "telegram",
            "whatsapp", "element", "slack", "webex", "linphone", "microsip"];
        const MUSIC: &[&str] = &["spotify", "tidal", "deezer", "vlc", "foobar2000", "winamp", "musicbee", "aimp", "itunes", "applemusic", "mpc-hc", "mpc-hc64", "mpv", "wmplayer"];
        // Programme zum Musikmachen, manche mit Version im Namen. Aus Steam lägen sie sonst bei den Spielen.
        const STUDIO: &[&str] = &["reaper", "fl", "fl64", "ableton live", "cubase", "nuendo", "studio one", "bitwig studio", "protools", "audacity"];
        const GAME: &[&str] = &["minecraft", "minecraftlauncher", "javaw", "robloxplayerbeta"];
        const GAME_FOLDERS: &[&str] = &[r"\steamapps\common\", r"\epic games\", r"\gog galaxy\games\", r"\riot games\", r"\xboxgames\"];
        let path = path.to_lowercase();
        let file = path.rsplit('\\').next().unwrap_or(&path);
        let name = file.strip_suffix(".exe").unwrap_or(file);
        if TALK.contains(&name) {
            Channel::Talk
        } else if MUSIC.contains(&name) || STUDIO.iter().any(|studio| name.strip_prefix(studio).is_some_and(|rest| rest.chars().all(|c| !c.is_alphabetic()) || rest.starts_with(' '))) {
            Channel::Music
        } else if GAME.contains(&name) || GAME_FOLDERS.iter().any(|folder| path.contains(folder)) {
            Channel::Game
        } else {
            Channel::System
        }
    }
}
#[derive(Clone, Copy, PartialEq)]
struct Way {
    help: u32,
    loud: u32,
}
/// Ein Kanal, dessen Programme erst zusammenkommen, dann ihren Klang und dann ihre Lautstärke bekommen
struct Bus {
    way: Option<Way>,
    even: klang::Even,
    soft: klang::Soft,
    steps: klang::Steps,
    bangs: klang::Bangs,
}
impl Bus {
    const NEW: Bus = Bus { way: None, even: klang::Even::NEW, soft: klang::Soft::NEW, steps: klang::Steps::NEW, bangs: klang::Bangs::NEW };
    fn mix(&mut self, own: &mut [[i32; 2]; FRAMES], sum: &mut [[i32; 2]; FRAMES]) {
        let Some(way) = self.way else { return };
        if way.help & HELP_SOFT != 0 {
            self.soft.run(own);
        }
        if way.help & HELP_EVEN != 0 {
            self.even.run(own);
        }
        if way.help & HELP_STEPS != 0 {
            self.steps.run(own);
        }
        if way.help & HELP_BANGS != 0 {
            self.bangs.run(own);
        }
        for (sum, own) in sum.iter_mut().zip(own) {
            *sum = [0, 1].map(|side| sum[side] + quieter(own[side], way.loud));
        }
    }
}
/// Nummer für Ströme, die ohne Umweg gemischt werden
const STRAIGHT: u32 = 2;
/// Die Kanäle eines Kontos
#[derive(Clone, PartialEq, Debug)]
pub struct Channels {
    /// Aus gibt es nur die Regler der Programme.
    pub on: bool,
    /// Lautstärke und stumm, in der Reihenfolge von `Channel::ALL`
    pub set: [(u32, bool); 4],
    /// Programme, die jemand verschoben hat
    pub moved: Vec<(String, Channel)>,
    /// Was sich am Klang ändert: `HELP_EVEN`, `HELP_SOFT`, `HELP_STEPS`, `HELP_BANGS`
    pub help: u32,
}
impl Channels {
    pub const NEW: Channels = Channels { on: false, set: [(SOUND_FULL, false); 4], moved: Vec::new(), help: HELP_FIRST };
    pub fn of(&self, path: &str) -> Channel {
        self.moved.iter().find(|one| one.0.eq_ignore_ascii_case(path)).map_or_else(|| Channel::guess(path), |one| one.1)
    }
    pub fn move_to(&mut self, path: &str, channel: Channel) {
        self.moved.retain(|one| !one.0.eq_ignore_ascii_case(path));
        if channel != Channel::guess(path) {
            if self.moved.len() >= MOST_VOICES {
                self.moved.remove(0);
            }
            self.moved.push((path.into(), channel));
        }
    }
    fn share(&self, path: &str) -> u32 {
        let (loud, mute) = self.set[self.of(path) as usize];
        if !self.on { SOUND_FULL } else if mute { 0 } else { loud }
    }
    /// Klang eines Kanals und wie laut er danach ist. `None`: Seine Programme gehen gleich zu den anderen.
    fn way(&self, channel: Channel) -> Option<Way> {
        let help = self.help & match channel {
            Channel::Talk => HELP_EVEN | HELP_SOFT,
            Channel::Game => HELP_STEPS | HELP_BANGS,
            _ => 0,
        };
        let (loud, mute) = self.set[channel as usize];
        (self.on && help != 0).then_some(Way { help, loud: if mute { 0 } else { loud } })
    }
    /// Je Zeile `Kanäle|an`, `Klang|Schalter`, `Kanal|Nummer|Lautstärke|stumm` oder `Programm|Nummer|Pfad`
    fn lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        if *self != Channels::NEW {
            lines.push(format!("Kanäle|{}", u32::from(self.on)));
            lines.push(format!("Klang|{}", self.help));
            lines.extend(self.set.iter().enumerate().map(|(at, (loud, mute))| format!("Kanal|{at}|{loud}|{}", u32::from(*mute))));
            lines.extend(self.moved.iter().map(|(path, channel)| format!("Programm|{}|{path}", *channel as u32)));
        }
        lines
    }
    /// `None`, wenn es in der Zeile nicht um Kanäle geht
    fn read_line(&mut self, line: &str) -> Option<()> {
        let (kind, rest) = line.split_once('|')?;
        if kind == "Kanäle" {
            self.on = rest == "1";
            return Some(());
        }
        if kind == "Klang" {
            self.help = rest.parse().ok().filter(|help| help & !HELP_FIRST == 0)?;
            return Some(());
        }
        let (at, rest) = rest.split_once('|')?;
        let channel = *Channel::ALL.get(at.parse::<usize>().ok()?)?;
        match kind {
            "Kanal" => {
                let (loud, mute) = rest.split_once('|')?;
                self.set[channel as usize] = (loud.parse().ok().filter(|&loud| loud <= SOUND_FULL)?, mute == "1");
            }
            "Programm" if !rest.is_empty() => self.move_to(rest, channel),
            _ => return None,
        }
        Some(())
    }
}
/// Alles, was der Mixer zeigt
#[derive(Clone, PartialEq, Debug)]
pub struct Board {
    pub loud: u32,
    pub mute: bool,
    pub voices: Vec<Voice>,
    pub channels: Channels,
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
    channels: Vec<(u32, Channels)>,
    /// Klänge des Systems, die gerade zu hören sind
    clips: Vec<Clip>,
    /// Spiel und Gespräch des Kontos, dessen Einstellungen gelten. Die anderen Kanäle ändern nichts am Klang.
    buses: [Bus; 2],
    /// Wer aufnimmt, das nächste Stück vom Mikrofon, ist es stumm, und hört gerade jemand zu?
    ears: Vec<Weak<ear::Ear>>,
    /// Die Karte mit dem Mikrofon, wenn es nicht an `card` hängt
    other: Option<Card>,
    taken: usize,
    deaf: bool,
    listens: bool,
    /// What happens to the microphone, for every account and right now for the owner
    shapes: ear::Shapes,
    chain: Option<klang::mic::Chain>,
}
static MIXER: Mutex<Mixer> = Mutex::new(Mixer { card: None, streams: Vec::new(), loud: SOUND_FULL, mute: false, next: 0, mixed: 0, silent: 0, peak: [0; 2], owner: None, unsaved: false, voices: Vec::new(), channels: Vec::new(), clips: Vec::new(), buses: [Bus::NEW; 2], ears: Vec::new(), other: None, taken: 0, deaf: false, listens: false, shapes: ear::Shapes::NEW, chain: None });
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
        // Ohne Ausgabe gibt es auch keinen Mischer, der etwas abholt.
        let other = if card.as_ref().is_some_and(|card| !card.has_microphone()) { Card::find_microphone() } else { None };
        {
            let mut mixer = MIXER.lock();
            (mixer.card, mixer.other) = (card, other);
        }
        SEARCHED.signal();
        desktop::sound::changed();
        if found {
            scheduler::spawn("Klänge", scheduler::NORMAL, events::serve);
        }
        while found {
            let next = { let mut mixer = MIXER.lock(); mixer.work().min(mixer.hear()) };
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
            if all.is_empty() && self.clips.is_empty() {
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
            let mut own = [[[0i32; 2]; FRAMES]; 2];
            for stream in &all {
                stream.mix(own.get_mut(stream.bus.load(Relaxed) as usize).unwrap_or(&mut sum), self.mixed);
            }
            self.buses.iter_mut().zip(&mut own).for_each(|(bus, own)| bus.mix(own, &mut sum));
            let noted = !self.clips.is_empty();
            self.clips.iter_mut().for_each(|clip| clip.mix(&mut sum));
            self.clips.retain(Clip::is_on);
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
            self.silent = if all.is_empty() && !noted { self.silent + 1 } else { 0 };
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
    let (bus, share) = mixer.share(program.seat, &path);
    let stream = Arc::new(Stream { room: room as usize, process, path, seat: program.seat, share: AtomicU32::new(share), bus: AtomicU32::new(bus), used: AtomicBool::new(false), inner: SpinLock::new(Inner { data, running: false, loud: [SOUND_FULL; 2], written: 0, played: 0, end: 0,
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
/// Ist aus einem Programm mit diesem Pfad gerade etwas zu hören?
pub fn is_heard(path: &str) -> bool {
    let streams: Vec<Arc<Stream>> = MIXER.lock().streams.iter().filter_map(Weak::upgrade).collect();
    streams.iter().any(|stream| stream.path.trim_start_matches(r"\??\").eq_ignore_ascii_case(path) && { let inner = stream.inner.lock(); inner.running && inner.peak != [0; 2] })
}
/// Was für alle Ströme zusammen gilt
pub fn state(seat: u32) -> SoundState {
    SEARCHED.wait_program(time::now() + SEARCH);
    let mixer = MIXER.lock();
    SoundState { on: mixer.card.is_some().into(), hears: mixer.has_microphone().into(), loud: mixer.loud, mute: mixer.mute.into(), peak: mixer.peak, help: { let channels = mixer.channels(seat); channels.help | if channels.on { HELP_CHANNELS } else { 0 } }, ..SoundState::default() }
}
pub fn change(seat: u32, action: u32, value: u64) -> Result<(), Status> {
    if action == SOUND_PLAY {
        return events::ask(seat, value);
    }
    let mut mixer = MIXER.lock();
    match (action, value) {
        (SOUND_LOUD, 0..=0x1_0000) => mixer.loud = value as u32,
        (SOUND_MUTE, 0 | 1) => mixer.mute = value != 0,
        (SOUND_HELP, _) if value & !u64::from(HELP_ALL) == 0 => {
            let new = Channels { on: value as u32 & HELP_CHANNELS != 0, help: value as u32 & HELP_FIRST, ..mixer.channels(seat) };
            mixer.set_channels(seat, new);
            mixer.share_out();
        }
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
    fn channels(&self, seat: u32) -> Channels {
        self.channels.iter().find(|one| one.0 == seat).map_or(Channels::NEW, |one| one.1.clone())
    }
    fn set_channels(&mut self, seat: u32, new: Channels) {
        self.channels.retain(|one| one.0 != seat);
        if new != Channels::NEW {
            self.channels.push((seat, new));
        }
    }
    /// Wohin der Ton dieses Programms geht und wie laut. Geht er gleich zu den anderen, ist der Regler des Kanals schon dabei.
    fn share(&self, seat: u32, path: &str) -> (u32, u32) {
        let (own, channels) = (self.voice(seat, path).share(), self.channels(seat));
        let channel = channels.of(path);
        // Den Klang gibt es nur einmal, für das Konto vor dem Bildschirm.
        if self.owner == Some(seat) && channels.way(channel).is_some() {
            return (channel as u32, own);
        }
        (STRAIGHT, quieter(own as i32, channels.share(path)) as u32)
    }
    /// Gibt jedem Strom seinen Weg und seine Lautstärke.
    fn share_out(&mut self) {
        for stream in self.streams.iter().filter_map(Weak::upgrade) {
            let (bus, share) = self.share(stream.seat, &stream.path);
            stream.bus.store(bus, Relaxed);
            stream.share.store(share, Relaxed);
        }
        let channels = self.owner.map(|owner| self.channels(owner));
        for (bus, channel) in self.buses.iter_mut().zip([Channel::Game, Channel::Talk]) {
            let way = channels.as_ref().and_then(|channels| channels.way(channel));
            // Wer etwas umschaltet, fängt ohne Altes an.
            if bus.way.map(|way| way.help) != way.map(|way| way.help) {
                *bus = Bus::NEW;
            }
            bus.way = way;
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
    Some(Board { loud: mixer.loud, mute: mixer.mute, voices, channels: mixer.channels(seat) })
}
/// Von wem der Hinweiston erzählt
pub enum Heard<'a> {
    All,
    Program(&'a str),
    Channel(usize),
}
/// Spielt den kurzen Ton nach dem Einstellen, so laut, wie es dort jetzt klingt. Den Regler für alles rechnet der Mischer dazu.
pub fn play_note(seat: u32, whose: Heard) {
    let mixer = MIXER.lock();
    if mixer.card.is_none() {
        return;
    }
    let loud = match whose {
        Heard::All => SOUND_FULL,
        Heard::Program(path) => {
            let (bus, share) = mixer.share(seat, path);
            mixer.buses.get(bus as usize).and_then(|bus| bus.way).map_or(share, |way| quieter(share as i32, way.loud) as u32)
        }
        Heard::Channel(at) => mixer.channels(seat).set.get(at).map_or(0, |set| if set.1 { 0 } else { set.0 }),
    };
    if loud == 0 {
        return;
    }
    drop(mixer);
    events::play_loud(seat, loud);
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
    mixer.share_out();
}

pub fn set_channels(seat: u32, new: Channels) {
    let mut mixer = MIXER.lock();
    mixer.set_channels(seat, new);
    mixer.unsaved = true;
    mixer.share_out();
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
    let mut channels = Channels::NEW;
    let rest = lines.iter().take(2 * MOST_VOICES + 7).filter(|line| channels.read_line(line).is_none());
    let mut voices: Vec<Voice> = rest.filter_map(|line| read_line(line)).take(MOST_VOICES + 1).collect();
    let whole = voices.iter().position(|voice| voice.path.is_empty()).map(|at| voices.remove(at));
    (mixer.loud, mixer.mute) = whole.map_or((FIRST, false), |whole| (whole.loud, whole.mute));
    voices.retain(|voice| !voice.path.is_empty());
    mixer.channels.retain(|one| one.0 != user);
    mixer.channels.push((user, channels));
    mixer.voices.retain(|one| one.0 != user);
    mixer.voices.extend(voices.into_iter().map(|voice| (user, voice)));
    mixer.shapes.load(user, lines);
    mixer.chain = None;
    (mixer.owner, mixer.unsaved) = (Some(user), false);
    mixer.share_out();
    drop(mixer);
    WAKE.signal();
    crate::hearing::look();
    desktop::sound::changed();
}
/// Was zu speichern ist, wenn sich seit dem letzten Mal etwas geändert hat
pub fn unsaved(user: u32) -> Option<Vec<String>> {
    let mut mixer = MIXER.lock();
    if mixer.owner != Some(user) || !core::mem::take(&mut mixer.unsaved) {
        return None;
    }
    let whole = Voice { path: String::new(), loud: mixer.loud, mute: mixer.mute };
    Some([&whole].into_iter().chain(mixer.voices.iter().filter(|one| one.0 == user).map(|one| &one.1)).map(line).chain(mixer.channels(user).lines()).chain(mixer.shapes.lines(user)).collect())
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
    let stream = Stream { room: FRAMES, process: 0, path: String::new(), seat: 0, share: AtomicU32::new(SOUND_FULL / 2), bus: AtomicU32::new(STRAIGHT), used: AtomicBool::new(false), inner: SpinLock::new(Inner {
        data: [[1000, -1000]; FRAMES].into_iter().collect(), running: true, loud: [SOUND_FULL, SOUND_FULL / 2], written: 0, played: 0, end: 0, heard: 0, peak: [0; 2], steady: false, event: None }) };
    events::test();
    ear::test();
    crate::hearing::test();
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
    // Kanäle: vorsortiert, verschoben, mit eigenem Regler, und alles übersteht das Speichern.
    for (path, channel) in [(r"C:\Steam\steamapps\common\FL Studio\FL64.exe", Channel::Music), (r"C:\a\Ableton Live 12 Suite.exe", Channel::Music), (r"C:\a\Cubase14.exe", Channel::Music),
        (r"C:\a\reaper.exe", Channel::Music), (r"C:\a\Flash.exe", Channel::System)] {
        assert!(Channel::guess(path) == channel, "{path}");
    }
    let names = [(r"C:\Spiele\Steam\steamapps\common\Portal\portal.exe", Channel::Game), (r"C:\a\Discord.exe", Channel::Talk), ("Spotify.exe", Channel::Music), (r"C:\firefox.exe", Channel::System)];
    assert!(names.iter().all(|&(path, channel)| Channel::guess(path) == channel));
    let mut channels = Channels { on: true, help: 0, ..Channels::NEW };
    channels.move_to(r"C:\firefox.exe", Channel::Music);
    channels.set[Channel::Music as usize].0 = SOUND_FULL / 2;
    channels.set[Channel::Talk as usize].1 = true;
    load(USERS[0], &["65536|0|".into(), r"32768|0|C:\firefox.exe".into()]);
    set_channels(USERS[0], channels.clone());
    let shares = || names.map(|(path, _)| MIXER.lock().share(USERS[0], path).1);
    assert!(shares() == [SOUND_FULL, 0, SOUND_FULL / 2, SOUND_FULL / 4], "{:?}", shares());
    let lines = unsaved(USERS[0]).unwrap();
    load(USERS[0], &[]);
    assert!(shares() == [SOUND_FULL; 4]);
    load(USERS[0], &lines);
    assert!(shares() == [SOUND_FULL, 0, SOUND_FULL / 2, SOUND_FULL / 4] && MIXER.lock().channels(USERS[0]) == channels, "{lines:?}");
    // Mit Klang gehen Gespräch und Spiel ihren eigenen Weg, und der Regler des Kanals kommt erst danach.
    set_channels(USERS[0], Channels { help: HELP_FIRST, ..channels.clone() });
    let ways = names.map(|(path, _)| MIXER.lock().share(USERS[0], path));
    assert!(ways == [(0, SOUND_FULL), (1, SOUND_FULL), (STRAIGHT, SOUND_FULL / 2), (STRAIGHT, SOUND_FULL / 4)], "{ways:?}");
    assert!(MIXER.lock().buses[1].way.is_some_and(|way| way.loud == 0 && way.help == HELP_EVEN | HELP_SOFT));
    // Ein anderes Konto ändert daran nichts, auch wenn es selbst Kanäle nutzt.
    assert!(change(USERS[1], SOUND_HELP, HELP_ALL.into()).is_ok() && change(USERS[1], SOUND_HELP, 0x20).is_err() && state(USERS[1]).help == HELP_ALL && state(USERS[0]).help == HELP_ALL);
    assert!(MIXER.lock().share(USERS[1], names[1].0) == (STRAIGHT, SOUND_FULL));
    // Eine leise Stimme kommt lauter heraus, halb so laut mit halbem Regler.
    let mut bus = Bus { way: Some(Way { help: HELP_EVEN, loud: SOUND_FULL / 2 }), ..Bus::NEW };
    let mut top = 0;
    for _ in 0..300 {
        let (mut own, mut sum) = ([[2000, -2000]; FRAMES], [[0; 2]; FRAMES]);
        bus.mix(&mut own, &mut sum);
        top = sum[FRAMES - 1][0];
    }
    assert!((5_000..6_000).contains(&top), "{top}");
    // Ausgeschaltet zählen nur noch die Programme, zurückgeschoben muss es sich niemand merken.
    channels.on = false;
    channels.move_to(r"c:\FIREFOX.exe", Channel::System);
    assert!(channels.moved.is_empty());
    set_channels(USERS[0], channels);
    assert!(shares() == [SOUND_FULL, SOUND_FULL, SOUND_FULL, SOUND_FULL / 2]);
    let mut broken = Channels::NEW;
    assert!(["Kanal|4|1|0", "Kanal|0|65537|0", "Kanal|x|1|0", "Programm|1|", "Kanal", "", "Klang|16", "Klang|x", "5|0|C:\\a"].iter().all(|line| broken.read_line(line).is_none()) && broken == Channels::NEW);
    let mut mixer = MIXER.lock();
    mixer.channels.retain(|one| !USERS.contains(&one.0));
    mixer.voices.retain(|one| !USERS.contains(&one.0));
    USERS.into_iter().for_each(|user| mixer.shapes.forget(user));
    mixer.chain = None;
    (mixer.owner, mixer.loud, mixer.mute, mixer.unsaved) = (owner, loud, mute, was);
}
