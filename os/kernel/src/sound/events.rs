// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Klänge des Systems. Hier steht nur, welcher kommt und wie laut, gemischt wird er in `sound`.
//!
//! Gelesen wird in einem eigenen Thread mit den Rechten des Benutzers: Wer einen Klang auslöst, hält oft Sperren und darf nicht auf den
//! Datenträger warten. Was eingestellt ist, beschreibt `nt::sounds`.
use super::*;
use crate::{accounts::{self, User}, fat, services, shell::{self, files}};
use nt::sounds::*;

/// So viele spielen höchstens zugleich, und so viele warten höchstens. Wer mehr will, piept nur noch herum.
pub const MOST: usize = 6;
/// Diese liegen fertig bereit, vor allem der Ton des Lautstärkereglers.
const KEPT: usize = 3;

pub struct Clip {
    event: usize,
    sound: Arc<Vec<Pair>>,
    at: usize,
    loud: u32,
    /// Derselbe fängt gerade von vorn an. Im nächsten Stück klingt dieser aus, sonst würde es knacken.
    ending: bool,
    /// Starts over on the very next sample, until someone hushes it
    round: bool,
}
impl Clip {
    pub fn is_on(&self) -> bool {
        self.at < self.sound.len()
    }
    pub fn mix(&mut self, sum: &mut [[i32; 2]; FRAMES]) {
        let (first, again) = (self.sound.get(self.at..).unwrap_or_default(), if self.round { &self.sound[..] } else { &[] });
        for (i, (pair, own)) in sum.iter_mut().zip(first.iter().chain(again.iter().cycle())).enumerate() {
            for side in 0..2 {
                let value = quieter(own[side].into(), self.loud);
                pair[side] += if self.ending { value * (FRAMES - i) as i32 / FRAMES as i32 } else { value };
            }
        }
        self.at = match self.at + FRAMES {
            _ if self.ending => self.sound.len(),
            at if self.round && at >= self.sound.len() => at % self.sound.len(),
            at => at,
        };
    }
}

struct Order {
    user: u32,
    event: usize,
    /// Wie laut ihn der Mixer gerade haben will. Sonst gilt der Kanal „System“.
    loud: Option<u32>,
    anyway: bool,
}
static ORDERS: SpinLock<VecDeque<Order>> = SpinLock::new(VecDeque::new());
static ORDERED: scheduler::Event = scheduler::Event::new(false);
/// Erst wenn es eine Karte gibt, lohnt sich ein Auftrag.
static READY: AtomicBool = AtomicBool::new(false);
/// Im Selbsttest hört die Prüfung genau zu, da spielt von allein nichts dazwischen.
const FREE: bool = !cfg!(feature = "selftest");

/// Etwas ist passiert, zu dem ein Klang gehört. Das darf von überall kommen, auch unter der Sperre des Schreibtischs.
pub fn play(seat: u32, event: usize) {
    if FREE {
        order(Order { user: seat, event, loud: None, anyway: false });
    }
}
/// Dasselbe auf Wunsch eines Programms
pub fn ask(seat: u32, value: u64) -> Result<(), Status> {
    let event = (value & 0xffff) as usize;
    if event >= EVENTS.len() || value & !(PLAY_ANYWAY | 0xffff) != 0 {
        return Err(Status::INVALID_PARAMETER);
    }
    order(Order { user: seat, event, loud: None, anyway: value & PLAY_ANYWAY != 0 });
    Ok(())
}
pub(super) fn play_loud(seat: u32, loud: u32) {
    order(Order { user: seat, event: number("Lautstaerke"), loud: Some(loud), anyway: false });
}
fn order(order: Order) {
    if !READY.load(Relaxed) {
        return;
    }
    let mut orders = ORDERS.lock();
    // Zehnmal derselbe klingt nicht anders als einmal.
    orders.retain(|old| old.event != order.event || old.user != order.user);
    if orders.len() < MOST {
        orders.push_back(order);
    }
    drop(orders);
    ORDERED.signal();
}
/// Spielt ihn und wartet, bis er zu Ende ist, höchstens drei Sekunden. Beim Ausschalten wäre er sonst abgeschnitten.
pub fn play_out(user: &User, event: usize) {
    if !FREE || !READY.load(Relaxed) {
        return;
    }
    let mut kept = Vec::new();
    if !start(user, &Order { user: user.id, event, loud: None, anyway: false }, &mut kept) {
        return;
    }
    let deadline = time::now() + 3000 * MILLISECOND;
    while MIXER.lock().clips.iter().any(|clip| clip.event == event) && time::now() < deadline {
        scheduler::sleep_until(time::now() + 20 * MILLISECOND);
    }
    // Die letzten Stücke liegen noch im Ring der Karte.
    scheduler::sleep_until(time::now() + 60 * MILLISECOND);
}

/// Unter dieser Nummer klingelt ein Wecker. Einen Anlass gibt es dazu nicht.
const RINGS: usize = EVENTS.len();
/// Lässt es klingeln, zu `percent` von dem, was „System“ laut ist. Spielt es schon, wird es nur so laut gestellt. Es läuft ohne Lücke im Kreis, bis `hush` kommt.
/// Gelesen wird mit den Rechten des Benutzers, deshalb ruft das nur der Thread der Wecker auf. Wer alle Klänge ausgeschaltet hat, wird trotzdem wach.
pub fn ring(user: &User, path: &str, percent: u32) {
    /// Was zuletzt klingelte, damit nicht jede Runde von der Platte kommt
    static LAST: Mutex<Option<(String, Arc<Vec<Pair>>)>> = Mutex::new(None);
    if !FREE || !READY.load(Relaxed) {
        return;
    }
    let mut last = LAST.lock();
    let same = last.as_ref().is_some_and(|last| last.0 == path);
    if !same {
        hush();
        let read = |path: &str| files::open(path, &user.token()).and_then(|file| file.load().ok()).and_then(|bytes| klang::wave::read(&bytes)).filter(|sound| !sound.is_empty());
        // Die eigene Datei ist weg oder kaputt. Verschlafen soll deshalb niemand.
        let sound = read(path).or_else(|| read(&format!(r"{MEDIA}\Fertig.wav")));
        *last = sound.map(|sound| (path.into(), Arc::new(sound)));
    }
    let Some((_, sound)) = &*last else { return };
    let mut mixer = MIXER.lock();
    let loud = quieter(mixer.system_loud(user.id) as i32, SOUND_FULL * percent * percent / (LOUDEST * LOUDEST)) as u32;
    if let Some(clip) = mixer.clips.iter_mut().find(|clip| clip.event == RINGS && !clip.ending && clip.is_on()) {
        clip.loud = loud;
        return;
    }
    mixer.play(Clip { event: RINGS, sound: sound.clone(), at: 0, loud, ending: false, round: true });
    drop(mixer);
    WAKE.signal();
}
/// Still, aber ohne zu knacken
pub fn hush() {
    MIXER.lock().clips.iter_mut().filter(|clip| clip.event == RINGS).for_each(|clip| clip.ending = true);
}

/// Arbeitet die Aufträge ab. Als Erstes kommt der Startton, so laut wie es der eingestellt hat, der zuletzt am PC war.
pub(super) fn serve() {
    READY.store(true, Relaxed);
    if FREE {
        let user = accounts::current();
        if MIXER.lock().owner.is_none() {
            shell::keep_sound(&user);
        }
        play(user.id, number("SystemStart"));
    }
    let mut kept = Vec::new();
    loop {
        while let Some(order) = { let next = ORDERS.lock().pop_front(); next } {
            let user = accounts::current();
            // Wer gerade nicht hier sitzt, ist auch nicht zu hören. Dienste melden sich bei dem, der da ist.
            if order.user == user.id || order.user == services::SEAT {
                start(&user, &order, &mut kept);
            }
        }
        ORDERED.wait(FOREVER);
    }
}
/// Was für diesen Anlass gilt: der Pfad und wie viele Prozent. `None`: still
fn wanted(event: &nt::sounds::Event, anyway: bool, text: impl Fn(&str, &str) -> Option<String>) -> Option<(String, u32)> {
    if !anyway && text(OWN, SILENT).as_deref() == Some("1") {
        return None;
    }
    let usual = || (!event.file.is_empty()).then(|| format!(r"{MEDIA}\{}.wav", event.file));
    let path = match text(&format!(r"{SCHEME}\{}\{}\.Current", event.app, event.key), "") {
        Some(path) if path.is_empty() => if anyway { usual() } else { None },
        Some(path) => Some(path),
        None => usual().filter(|_| event.on || anyway),
    };
    let percent = text(OWN, event.key).and_then(|text| text.parse().ok()).unwrap_or(LOUDEST);
    path.map(|path| (path, percent.min(LOUDEST)))
}
/// Kommt etwas aus dem Lautsprecher?
fn start(user: &User, order: &Order, kept: &mut Vec<(String, u32, Arc<Vec<Pair>>)>) -> bool {
    let (who, home) = (user.token(), user.home());
    let text = |key: &str, name: &str| fat::text_value(&format!(r"{home}\Registry\{key}\={name}"), Some(&who));
    let Some((path, percent)) = wanted(&EVENTS[order.event], order.anyway, text) else { return false };
    let path = if path.contains('%') { files::expand(&path, &accounts::environment(&who, true)) } else { path };
    let Some(file) = files::open(&path, &who) else { return false };
    let known = kept.iter().position(|one| one.0 == path && one.1 == file.size());
    let sound = match known {
        Some(at) => kept[at].2.clone(),
        None => {
            let Some(sound) = file.load().ok().and_then(|bytes| klang::wave::read(&bytes)) else { return false };
            let sound = Arc::new(sound);
            kept.truncate(KEPT - 1);
            kept.insert(0, (path, file.size(), sound.clone()));
            sound
        }
    };
    let mut mixer = MIXER.lock();
    let loud = order.loud.unwrap_or_else(|| mixer.system_loud(user.id));
    // Unser Gehör braucht für „halb so laut“ viel weniger als die Hälfte, wie bei allen Reglern.
    let loud = quieter(loud as i32, SOUND_FULL * percent * percent / (LOUDEST * LOUDEST)) as u32;
    if loud == 0 || sound.is_empty() {
        return false;
    }
    mixer.play(Clip { event: order.event, sound, at: 0, loud, ending: false, round: false });
    drop(mixer);
    WAKE.signal();
    true
}
impl Mixer {
    /// So laut ist der Kanal „System“.
    fn system_loud(&self, user: u32) -> u32 {
        let channels = self.channels(user);
        let (loud, mute) = channels.set[Channel::System as usize];
        if !channels.on { SOUND_FULL } else if mute { 0 } else { loud }
    }
    fn play(&mut self, clip: Clip) {
        self.clips.iter_mut().filter(|old| old.event == clip.event).for_each(|old| old.ending = true);
        if self.clips.len() >= MOST {
            self.clips.remove(0);
        }
        self.clips.push(clip);
    }
}

#[cfg(feature = "selftest")]
pub fn test() {
    let tone: Vec<Pair> = (0..FRAMES as i16 * 2 + 100).map(|at| [at, -at]).collect();
    let new = |event| Clip { event, sound: Arc::new(tone.clone()), at: 0, loud: SOUND_FULL / 2, ending: false, round: false };
    let mut clip = new(0);
    let mut heard = Vec::new();
    while clip.is_on() {
        let mut sum = [[5; 2]; FRAMES];
        clip.mix(&mut sum);
        heard.extend(sum);
    }
    assert!(heard.len() == 3 * FRAMES && heard.iter().enumerate().all(|(at, pair)| *pair == if at < tone.len() { [5 + at as i32 / 2, 5 - (at as i32 + 1) / 2] } else { [5; 2] }));
    // Klingt aus, ohne am Ende zu springen
    let mut last = Clip { at: FRAMES, ending: true, ..new(0) };
    let mut sum = [[0; 2]; FRAMES];
    last.mix(&mut sum);
    assert!(!last.is_on() && sum[0][0] == FRAMES as i32 / 2 && sum[FRAMES - 1][0].abs() <= 2, "{:?} {:?}", sum[0], sum[FRAMES - 1]);
    // An alarm goes round without a gap, also when it is shorter than one piece.
    for length in [FRAMES * 2 + 100, 100] {
        let mut clip = Clip { round: true, sound: Arc::new(tone[..length].to_vec()), loud: SOUND_FULL, ..new(0) };
        for piece in 0..7 {
            let mut sum = [[0; 2]; FRAMES];
            clip.mix(&mut sum);
            assert!(clip.is_on() && sum.iter().enumerate().all(|(at, pair)| pair[0] == ((piece * FRAMES + at) % length) as i32), "{length} {piece}");
        }
        clip.ending = true;
        clip.mix(&mut [[0; 2]; FRAMES]);
        assert!(!clip.is_on());
    }
    // Eigenes, Ausgeschaltetes und was ab Werk gilt
    let [hand, open, ask] = [number("SystemHand"), number("Open"), number("SystemQuestion")];
    let none = |_: &str, _: &str| None;
    assert!(wanted(&EVENTS[hand], false, none) == Some((r"C:\Windows\Media\Fehler.wav".into(), 100)));
    assert!(wanted(&EVENTS[open], false, none).is_none() && wanted(&EVENTS[open], true, none).is_some() && wanted(&EVENTS[ask], true, none).is_none());
    let own = |key: &str, name: &str| match (key, name) {
        (r"AppEvents\Schemes\Apps\.Default\Open\.Current", "") => Some(r"C:\a.wav".into()),
        (r"AppEvents\Schemes\Apps\.Default\SystemHand\.Current", "") => Some(String::new()),
        (OWN, "Open") => Some("40".into()),
        _ => None,
    };
    assert!(wanted(&EVENTS[open], false, own) == Some((r"C:\a.wav".into(), 40)) && wanted(&EVENTS[hand], false, own).is_none());
    assert!(wanted(&EVENTS[hand], false, |key: &str, name: &str| (key == OWN && name == SILENT).then(|| "1".into())).is_none());
    assert!(ask_all_wrong());
}
#[cfg(feature = "selftest")]
fn ask_all_wrong() -> bool {
    [EVENTS.len() as u64, 0xffff, 0x2_0000, u64::MAX].iter().all(|&value| ask(0, value) == Err(Status::INVALID_PARAMETER))
}
