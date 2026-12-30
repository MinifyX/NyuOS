// SPDX-License-Identifier: GPL-2.0-or-later
//! Das Programm „Klang bearbeiten“: Irgendeine Aufnahme hineinwerfen, und daraus wird ein Klang fürs System. Was darin zu hören ist, sucht
//! `klangwerk`. Hier steht, was man davon sieht und nachziehen kann. Die Aufnahme selbst bleibt, wie sie ist.
use crate::{paint::{Shadow, Ui}, state::{Act, Job, State}, view::{rainbow, INK}, WIDTH};
use alloc::{format, string::{String, ToString}, vec::Vec};
use core::ops::Range;
use grafik::{sign::{self, Stroke}, Rect, BOLD, NORMAL};
use klangwerk::{bars, write, Pair, Set, Take, LONGEST_SOUND, RATE};
use nt::sounds::EVENTS;

const LEFT: i32 = 84;
const WIDE: i32 = WIDTH - 2 * LEFT;
/// Die Welle: Oberkante, Höhe, Abstand der Striche und Breite eines Griffs
const TOP: i32 = 186;
const TALL: i32 = 268;
const STEP: i32 = 5;
const GRIP: i32 = 12;
/// Länger zeigt die Welle nicht auf einmal, sonst wäre ein kurzer Klang nur ein Strich.
const SHOWN: usize = 12 * RATE;
/// Kürzer lässt sich ein Klang nicht ziehen.
const LEAST: usize = RATE / 20;
/// Länger nimmt NyuOS nicht am Stück auf, ein Strich zeigt davon so viele Paare.
const LONGEST_RECORD: usize = 60 * RATE;
const PIECE: usize = RATE / 20;
/// So viele Funde stehen zur Wahl.
const MOST: usize = 6;
const GREEN: (u32, u32) = (0xdcf5e6, 0x1f6b43);
/// Zwei dicke Balken
const PAUSE: &[Stroke] = &[Stroke::Line(&[(72, 56), (72, 144)]), Stroke::Line(&[(128, 56), (128, 144)])];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Do {
    Open,
    /// Ins Mikrofon, und fertig damit
    Record,
    Stop,
    /// Anfang und Ende des Klangs
    Start,
    End,
    /// Hier in der Welle einen neuen Bereich aufziehen
    Wave,
    /// Rauschen, Lautstärke, Ausklingen
    Slide(u8),
    Listen,
    Before,
    Found(u8),
    Cancel,
    Use,
    /// Auch für diesen Anlass, Stelle in `EVENTS`
    Also(u8),
    More,
    Back,
    Finish,
}
#[derive(Clone, Copy, PartialEq, Default)]
enum Step {
    #[default]
    Empty,
    Record,
    Edit,
    Done,
}
#[derive(Default)]
pub struct Sound {
    /// Dieses Fenster ist „Klang bearbeiten“.
    pub on: bool,
    /// Für diesen Anlass, Stelle in `EVENTS`
    pub event: Option<usize>,
    step: Step,
    file: String,
    take: Take,
    part: Range<usize>,
    /// Was von der Aufnahme zu sehen ist
    view: Range<usize>,
    set: Option<Set>,
    bars: Vec<f32>,
    cut: Vec<Pair>,
    /// Muss er neu gerechnet werden?
    stale: bool,
    held: Option<(Do, i32)>,
    /// Was zu hören ist, seit wann und wie viele Millisekunden lang
    heard: Option<(Do, u64, u64)>,
    also: Vec<usize>,
    more: bool,
    /// Der fertige Klang liegt hier.
    pub path: String,
    record: Vec<Pair>,
    trouble: Option<&'static str>,
}
/// „1,1 Sekunden“
fn seconds(count: usize) -> String {
    let tenths = (count * 10 + RATE / 2) / RATE;
    if tenths == 0 { "0,1 Sekunden".into() } else if tenths == 10 { "1 Sekunde".into() } else { format!("{},{} Sekunden", tenths / 10, tenths % 10) }
}
impl Sound {
    fn set(&self) -> Set {
        self.set.unwrap_or(Set::FIRST)
    }
    /// Kam bisher gar nichts an, nicht einmal Rauschen?
    fn is_mute(&self) -> bool {
        self.record.iter().all(|pair| *pair == [0.0; 2])
    }
    fn found(&self) -> &[Range<usize>] {
        &self.take.found
    }
    /// Die deutlichsten Funde, in der Reihenfolge der Aufnahme
    fn choices(&self) -> Range<usize> {
        let count = self.found().len();
        let from = self.take.best.saturating_sub(MOST / 2).min(count.saturating_sub(MOST));
        from..(from + MOST).min(count)
    }
    /// Stelle in der Aufnahme zu einer Stelle im Bild und zurück
    fn at(&self, x: i32) -> usize {
        self.view.start + (i64::from((x - LEFT).clamp(0, WIDE)) * self.view.len() as i64 / i64::from(WIDE)) as usize
    }
    fn x(&self, at: usize) -> i32 {
        let gone = at as i64 - self.view.start as i64;
        LEFT + (gone * i64::from(WIDE) / self.view.len().max(1) as i64).clamp(-1000, 1000 + i64::from(WIDE)) as i32
    }
    /// Zeigt den Bereich in der Mitte, wenn nicht alles auf einmal passt.
    fn look(&mut self) {
        let (all, long) = (self.take.len(), (self.part.len() * 2).max(SHOWN).min(self.take.len()));
        let from = (self.part.start + self.part.len() / 2).saturating_sub(long / 2).min(all - long);
        self.show(from..from + long);
    }
    fn show(&mut self, view: Range<usize>) {
        if self.view != view || self.bars.is_empty() {
            self.bars = self.take.bars(view.clone(), (WIDE / STEP) as usize);
            self.view = view;
        }
    }
    fn slider(&self, at: u8) -> i32 {
        let set = self.set();
        let part = match at { 0 => set.clean, 1 => set.loud / 2.0, _ => set.ends };
        (part * 1000.0) as i32
    }
    fn slide(&mut self, at: u8, value: i32) {
        let (mut set, part) = (self.set(), value.clamp(0, 1000) as f32 / 1000.0);
        match at {
            0 => set.clean = part,
            // In der Mitte rastet er ein.
            1 => set.loud = if (part - 0.5).abs() < 0.03 { 1.0 } else { part * 2.0 },
            _ => set.ends = part,
        }
        (self.stale, self.set) = (self.stale || self.set != Some(set), Some(set));
    }
    fn rest(&mut self) {
        if core::mem::take(&mut self.stale) {
            self.cut = self.take.cut(self.part.clone(), &self.set());
        }
    }
    /// Nimmt es gerade auf?
    pub fn records(&self) -> bool {
        self.step == Step::Record
    }
    pub fn moves(&self) -> bool {
        self.heard.is_some()
    }
}
impl State {
    /// `event`: der Anlass, wie er in der Registry heißt. Fehlt er, wird erst am Ende gewählt.
    pub fn open_sound(&mut self, event: &str) {
        (self.sound.on, self.shown) = (true, true);
        self.sound.event = EVENTS.iter().position(|own| own.key == event);
        self.sound.also = self.sound.event.into_iter().collect();
    }
    /// Die Datei, die jemand gewählt oder ins Fenster gezogen hat. `None`: Sie ließ sich nicht öffnen oder ist zu groß.
    pub fn give_sound(&mut self, name: &str, bytes: Option<&[u8]>) {
        self.hush();
        let Some(bytes) = bytes else {
            self.sound.trouble = Some("Die Datei ließ sich nicht lesen, oder sie ist größer als 200 MB.");
            return;
        };
        let Some(take) = Take::read(bytes) else {
            self.sound.trouble = Some("Das kann NyuOS noch nicht lesen. Nimm WAV oder FLAC.");
            return;
        };
        self.edit_take(take, name);
    }
    fn edit_take(&mut self, take: Take, name: &str) {
        let own = &mut self.sound;
        (own.trouble, own.file, own.set, own.part) = (None, name.into(), None, take.found[take.best].clone());
        (own.take, own.step, own.stale, own.path) = (take, Step::Edit, true, String::new());
        own.bars.clear();
        own.look();
        own.rest();
        self.focus = None;
    }
    /// Das Mikrofon hat mehr gehört. `None`: Es gibt keins, oder es ging unterwegs verloren.
    pub fn more_sound(&mut self, pairs: Option<&[[i16; 2]]>) {
        if !self.sound.records() {
            return;
        }
        let Some(pairs) = pairs else {
            (self.sound.step, self.sound.record) = (Step::Empty, Vec::new());
            self.sound.trouble = Some("NyuOS findet gerade kein Mikrofon.");
            return;
        };
        self.sound.record.extend(pairs.iter().map(|pair| pair.map(|side| f32::from(side) / 32_768.0)));
        // Bis zum Ja auf der Karte kommt nur Stille. Die zählt nicht mit.
        if self.sound.is_mute() {
            self.sound.record.clear();
        }
        if self.sound.record.len() >= LONGEST_RECORD {
            self.sound_act(Do::Stop);
        }
    }
    fn end_record(&mut self) {
        self.jobs.push(Job::Record(false));
        (self.sound.step, self.focus) = (Step::Empty, None);
        match Take::new(core::mem::take(&mut self.sound.record)) {
            Some(take) => self.edit_take(take, "Aufnahme"),
            None => self.sound.trouble = Some("Es war nichts zu hören. Darf dieses Programm dein Mikrofon benutzen?"),
        }
    }
    /// Das Fenster hat den Klang gespeichert, und bei den Anlässen gilt er jetzt.
    pub fn sound_kept(&mut self, path: Option<String>) {
        match path {
            Some(path) => (self.sound.path, self.sound.trouble) = (path, None),
            None => self.sound.trouble = Some("Das ließ sich nicht speichern."),
        }
    }
    fn hush(&mut self) {
        if self.sound.heard.take().is_some() {
            self.jobs.push(Job::Play(String::new()));
        }
    }
    pub(crate) fn follow_sound(&mut self) {
        if self.sound.heard.is_some_and(|heard| self.tick >= heard.1 + heard.2) {
            self.sound.heard = None;
        }
    }
    fn hear(&mut self, what: Do) {
        if self.sound.heard.is_some_and(|heard| heard.0 == what) {
            return self.hush();
        }
        self.sound.rest();
        let whole = self.sound.step == Step::Done && self.sound.take.len() <= LONGEST_SOUND;
        let pairs = if what == Do::Before && whole { &self.sound.take.pairs[..] } else if what == Do::Before { &self.sound.take.pairs[self.sound.part.clone()] } else { &self.sound.cut };
        self.sound.heard = Some((what, self.tick, (pairs.len() * 1000 / RATE) as u64));
        self.jobs.push(Job::PlaySound(write(pairs)));
    }
    fn keep(&mut self, events: Vec<usize>) {
        self.sound.rest();
        let name = self.sound.file.rsplit_once('.').map_or(&*self.sound.file, |parts| parts.0).to_string();
        self.jobs.push(Job::KeepSound(write(&self.sound.cut), name, events));
    }
    pub(crate) fn sound_act(&mut self, act: Do) {
        match act {
            Do::Open => self.jobs.push(Job::OpenSound),
            Do::Record => {
                self.hush();
                (self.sound.step, self.sound.trouble, self.focus) = (Step::Record, None, None);
                self.sound.record.clear();
                self.jobs.push(Job::Record(true));
            }
            Do::Stop => self.end_record(),
            Do::Listen | Do::Before => self.hear(act),
            Do::Found(at) => {
                self.hush();
                let own = &mut self.sound;
                if let Some(part) = own.take.found.get(usize::from(at)).cloned() {
                    (own.part, own.stale) = (part, true);
                    own.look();
                    self.hear(Do::Listen);
                }
            }
            Do::Cancel => {
                self.hush();
                if self.sound.records() {
                    self.jobs.push(Job::Record(false));
                }
                self.sound.record = Vec::new();
                (self.sound.step, self.sound.take, self.sound.cut) = (Step::Empty, Take::default(), Vec::new());
            }
            Do::Use => {
                self.hush();
                if let Some(event) = self.sound.event {
                    self.keep(alloc::vec![event]);
                }
                (self.sound.step, self.focus) = (Step::Done, None);
            }
            Do::Also(at) => {
                let at = usize::from(at);
                match self.sound.also.iter().position(|&own| own == at) {
                    // Für den ersten gilt er schon.
                    Some(_) if self.sound.event == Some(at) => {}
                    Some(place) => _ = self.sound.also.remove(place),
                    None => self.sound.also.push(at),
                }
            }
            Do::More => self.sound.more = !self.sound.more,
            Do::Back => {
                self.hush();
                self.sound.step = Step::Edit;
            }
            Do::Finish => {
                self.hush();
                let more: Vec<usize> = self.sound.also.iter().copied().filter(|&at| self.sound.event != Some(at)).collect();
                if !more.is_empty() {
                    self.keep(more);
                }
                self.jobs.push(Job::Leave);
            }
            Do::Start | Do::End | Do::Wave | Do::Slide(_) => {}
        }
    }
    /// Die Maus packt etwas in der Welle oder einen Regler, `x` zählt im Entwurf.
    pub(crate) fn grab_sound(&mut self, what: Do, x: i32) {
        let beside = match what {
            Do::Start => x - self.sound.x(self.sound.part.start),
            Do::End => x - self.sound.x(self.sound.part.end),
            Do::Wave => x,
            Do::Slide(at) => {
                let knob = card(at).left + 24 + self.sound.slider(at) * (card(at).width() - 48) / 1000;
                if (x - knob).abs() <= 14 { x - knob } else { 0 }
            }
            _ => return,
        };
        if !matches!(what, Do::Slide(_)) {
            self.hush();
        }
        self.sound.held = Some((what, beside));
        if what != Do::Wave {
            self.drag_sound(x);
        }
    }
    /// Liefert, ob gerade etwas gezogen wird.
    pub(crate) fn drag_sound(&mut self, x: i32) -> bool {
        let own = &mut self.sound;
        let Some((what, beside)) = own.held else { return false };
        let (all, old) = (own.take.len(), own.part.clone());
        match what {
            Do::Start => own.part.start = own.at(x - beside).max(own.part.end.saturating_sub(LONGEST_SOUND)).min(own.part.end.saturating_sub(LEAST)),
            Do::End => own.part.end = own.at(x - beside).max(own.part.start + LEAST).min(own.part.start + LONGEST_SOUND).min(all),
            // Erst ein Stück weit gezogen ist es ein neuer Bereich, sonst nur ein Klick.
            Do::Wave if (x - beside).abs() > 6 => {
                let (one, two) = (own.at(x.min(beside)), own.at(x.max(beside)));
                own.part = one..two.max(one + LEAST).min(one + LONGEST_SOUND).min(all);
            }
            Do::Slide(at) => own.slide(at, (x - beside - card(at).left - 24) * 1000 / (card(at).width() - 48)),
            _ => {}
        }
        own.stale |= own.part != old;
        true
    }
    pub(crate) fn drop_sound(&mut self) -> bool {
        let Some((what, _)) = self.sound.held.take() else { return false };
        if self.sound.stale {
            self.sound.rest();
            // Was sich geändert hat, will man gleich hören.
            if matches!(what, Do::Slide(_)) {
                self.hush();
                self.hear(Do::Listen);
            }
        }
        true
    }
    pub(crate) fn wheel_sound(&mut self, step: i32) {
        let own = &mut self.sound;
        if own.step == Step::Edit {
            let (long, all) = (own.view.len(), own.take.len());
            let from = (own.view.start as i64 + i64::from(step) * long as i64 / 8).clamp(0, (all - long) as i64) as usize;
            own.show(from..from + long);
        }
    }
    pub(crate) fn sound_key(&mut self, key: u32) -> Option<bool> {
        let (left, right) = (key == 0x25, key == 0x27);
        match (key, self.sound.step, self.focus) {
            (0x25 | 0x27, Step::Edit, Some(Act::Sound(what @ (Do::Start | Do::End)))) => {
                let own = &mut self.sound;
                let (by, all) = (own.view.len() / 100, own.take.len());
                let shift = |at: usize| if left { at.saturating_sub(by) } else { at + by };
                if what == Do::Start {
                    own.part.start = shift(own.part.start).max(own.part.end.saturating_sub(LONGEST_SOUND)).min(own.part.end - LEAST.min(own.part.end));
                } else {
                    own.part.end = shift(own.part.end).max(own.part.start + LEAST).min(own.part.start + LONGEST_SOUND).min(all);
                }
                own.stale = true;
                own.rest();
            }
            (0x25 | 0x27, Step::Edit, Some(Act::Sound(Do::Slide(at)))) => {
                let value = self.sound.slider(at) + if right { 50 } else { -50 };
                // Aus der Mitte heraus, in der er einrastet, reicht ein Schritt.
                self.sound.slide(at, value);
                self.sound.rest();
            }
            (0x1b, Step::Edit | Step::Record, _) => self.sound_act(Do::Cancel),
            (0x1b, Step::Done, _) => self.sound_act(Do::Back),
            (0x20, Step::Record, None) => self.sound_act(Do::Stop),
            (0x20, Step::Edit, None) => self.sound_act(Do::Listen),
            (0xd, step, None) => self.sound_act(match step { Step::Empty => Do::Open, Step::Record => Do::Stop, Step::Edit => Do::Use, Step::Done => Do::Finish }),
            (9 | 0xd | 0x20, ..) => return None,
            _ => return Some(false),
        }
        Some(true)
    }
}

fn card(at: u8) -> Rect {
    let wide = (WIDE - 40) / 3;
    Rect::sized(LEFT + i32::from(at) * (wide + 20), 596, wide, 138)
}
fn button(ui: &mut Ui, area: Rect, strokes: Option<&[Stroke]>, word: &str, main: bool, act: Do) {
    let (look, act) = (ui.look, Act::Sound(act));
    if main {
        let alpha = if ui.is_hot(act) { 150 } else { 105 };
        ui.plate(&area, area.height() / 2, (look.accent, 255), (0, 0), Some(Shadow { color: look.accent, alpha, blur: 18, down: 8 }));
    } else {
        ui.glass(&area, area.height() / 2, Some(act));
    }
    let (ink, middle) = (if main { look.on_accent } else { look.ink }, (area.top + area.bottom) / 2);
    let room = if strokes.is_some() { 30 } else { 0 };
    let left = (area.left + area.right - BOLD.width(word, 16) - room) / 2;
    if let Some(strokes) = strokes {
        ui.sign(strokes, (left + 10, middle), 22, ink);
    }
    ui.text(&BOLD, 16, left + room, middle, word, ink);
    ui.hit(area, act);
}
fn wide(word: &str, sign: bool) -> i32 {
    BOLD.width(word, 16) + if sign { 78 } else { 52 }
}
/// Striche einer Welle in `area`. Was `shown` nicht will, ist grau.
fn wave(ui: &mut Ui, area: &Rect, values: &[f32], shown: impl Fn(i32) -> bool) {
    let (look, middle) = (ui.look, (area.top + area.bottom) / 2);
    let top = values.iter().copied().fold(0.02f32, f32::max);
    for (at, value) in values.iter().enumerate() {
        let x = area.left + at as i32 * STEP + 1;
        let half = ((value / top * (area.height() / 2) as f32) as i32).max(2);
        // Einmal durch den Regenbogen, von vorn nach hinten
        let fill = if shown(x) { (rainbow(at as i64 * grafik::TURN * 5 / 6 / values.len() as i64), 255) } else { (look.ink, 44) };
        ui.plate(&Rect::new(x, middle - half, x + 3, middle + half), 1, fill, (0, 0), None);
    }
}
pub(crate) fn draw(state: &mut State, ui: &mut Ui) {
    match state.sound.step {
        Step::Empty => empty(state, ui),
        Step::Record => record(state, ui),
        Step::Edit => edit(state, ui),
        Step::Done => done(state, ui),
    }
    if let Some(trouble) = state.sound.trouble {
        let area = Rect::sized((WIDTH - NORMAL.width(trouble, 15) - 48) / 2, 794, NORMAL.width(trouble, 15) + 48, 42);
        ui.plate(&area, 21, (0xc8344a, 255), (0, 0), Some(Shadow { color: 0xc8344a, alpha: 90, blur: 16, down: 6 }));
        ui.center(&NORMAL, 15, (WIDTH / 2, area.top + 21), trouble, 0xffffff);
    }
}
fn empty(state: &State, ui: &mut Ui) {
    let look = ui.look;
    let title = state.sound.event.map_or("Eigener Klang", |event| EVENTS[event].name);
    ui.text(&BOLD, 34, LEFT, 112, title, look.ink);
    ui.soft(17, LEFT, 150, "Die Aufnahme muss nicht perfekt sein, der Klang muss nur drin sein.");
    let (area, open) = (Rect::sized(LEFT, 196, 600, 450), Act::Sound(Do::Open));
    ui.plate(&area, 32, if ui.is_hot(open) { look.glass_hot } else { look.glass }, (look.accent, 90), Some(Shadow { color: INK, alpha: look.shadow, blur: 24, down: 10 }));
    ui.hit(area, open);
    let middle = (area.left + area.right) / 2;
    ui.plate(&Rect::sized(middle - 48, 280, 96, 96), 28, (look.accent, 255), (0, 0), Some(Shadow { color: look.accent, alpha: 120, blur: 24, down: 12 }));
    ui.sign(sign::SOUND, (middle, 328), 56, look.on_accent);
    ui.center(&BOLD, 22, (middle, 422), "Datei hier ablegen", look.ink);
    let color = ui.faded(middle, 454, look.ink, look.muted);
    ui.center(&NORMAL, 16, (middle, 454), "WAV oder FLAC, bis drei Minuten", color);
    let words = [("Auswählen …", sign::DIRECTORY, Do::Open), ("Aufnehmen", sign::MICROPHONE, Do::Record)];
    let mut left = middle - (words.iter().map(|word| wide(word.0, true)).sum::<i32>() + 14) / 2;
    for (at, (word, strokes, act)) in words.into_iter().enumerate() {
        button(ui, Rect::sized(left, 500, wide(word, true), 52), Some(strokes), word, at == 0, act);
        left += wide(word, true) + 14;
    }
    let left = area.right + 64;
    ui.text(&BOLD, 20, left, 226, "Das passiert von selbst", look.ink);
    let steps = [("Klang suchen", "Findet alles, was sich vom Rauschen abhebt"), ("Zuschneiden", "Ohne Stille davor und danach"), ("Säubern", "Rauschen und Brummen weg"), ("Angleichen", "So laut wie deine anderen Klänge")];
    for (at, (word, below)) in steps.into_iter().enumerate() {
        let y = 296 + 84 * at as i32;
        ui.glass(&Rect::sized(left, y - 24, 48, 48), 24, None);
        ui.center(&BOLD, 18, (left + 24, y), &format!("{}", at + 1), look.accent);
        ui.text(&BOLD, 17, left + 66, y - 12, word, look.ink);
        ui.soft(15, left + 66, y + 13, below);
    }
}
fn record(state: &State, ui: &mut Ui) {
    let (look, own) = (ui.look, &state.sound);
    let title = own.event.map_or("Eigener Klang", |event| EVENTS[event].name);
    ui.text(&BOLD, 34, LEFT, 112, title, look.ink);
    let waits = own.record.is_empty();
    ui.soft(17, LEFT, 150, if waits { "Es geht los, sobald dein Mikrofon etwas hört. Fragt NyuOS vorher, sag Ja." } else { "Mach das Geräusch ruhig ein paarmal, danach suchst du dir das beste aus." });
    let area = Rect::sized(LEFT, 196, WIDE, 330);
    ui.glass(&area, 32, None);
    // Das Neueste steht rechts und schiebt den Rest nach links hinaus.
    let (inner, middle) = (area.grown(-36), (area.top + area.bottom) / 2);
    let room = (inner.width() / STEP) as usize;
    let count = own.record.len() / PIECE;
    for at in 0..room {
        let value = (count + at).checked_sub(room).map_or(0.0, |piece| own.record[piece * PIECE..(piece + 1) * PIECE].iter().flatten().fold(0.0f32, |most, side| most.max(side.abs())));
        // Auch Leises soll man sehen.
        let half = ((value * (2.0 - value).max(1.0) * (inner.height() / 2) as f32) as i32).clamp(2, inner.height() / 2);
        let x = inner.left + at as i32 * STEP;
        ui.plate(&Rect::new(x, middle - half, x + 3, middle + half), 1, if value > 0.0 { (look.accent, 255) } else { (look.ink, 44) }, (0, 0), None);
    }
    let tenths = own.record.len() * 10 / RATE;
    ui.center(&BOLD, 44, (WIDTH / 2, 584), &format!("{},{} s", tenths / 10, tenths % 10), look.ink);
    let words = [("Fertig", true, Do::Stop), ("Abbrechen", false, Do::Cancel)];
    let mut left = WIDTH / 2 - (wide(words[0].0, true) + 14 + wide(words[1].0, false)) / 2;
    for (word, main, act) in words {
        button(ui, Rect::sized(left, 650, wide(word, main), 52), main.then_some(sign::CHECK), word, main, act);
        left += wide(word, main) + 14;
    }
}
fn edit(state: &mut State, ui: &mut Ui) {
    let (look, own) = (ui.look, &state.sound);
    let title = own.event.map_or("Eigener Klang", |event| EVENTS[event].name);
    ui.text(&BOLD, 34, LEFT, 106, title, look.ink);
    let below = ui.faded(LEFT, 144, look.ink, look.muted);
    ui.within(&NORMAL, 16, (LEFT, 144), 640, &format!("{}, {}", own.file, seconds(own.take.len())), below);
    let word = format!("{}, {}", if own.found().contains(&own.part) { "Klang gefunden" } else { "Dein Ausschnitt" }, seconds(own.part.len()));
    let long = BOLD.width(&word, 16) + 44;
    let (fill, ink) = if state.dark { (0x1f4a35, 0xb9f0d0) } else { GREEN };
    ui.plate(&Rect::sized(LEFT + WIDE - long, 104, long, 44), 16, (fill, 255), (0, 0), None);
    ui.center(&BOLD, 16, (LEFT + WIDE - long / 2, 126), &word, ink);
    // Die Welle, darauf der gewählte Teil
    let area = Rect::sized(LEFT, TOP, WIDE, TALL);
    ui.hit(area, Act::Sound(Do::Wave));
    let (from, to) = (own.x(own.part.start), own.x(own.part.end).max(own.x(own.part.start) + 2));
    let (inside, all) = (from.max(LEFT)..to.min(LEFT + WIDE), Rect::new(from.max(LEFT), TOP, to.min(LEFT + WIDE), TOP + TALL));
    if !inside.is_empty() {
        ui.plate(&all, 4, (look.card, 255), (0, 0), Some(Shadow { color: INK, alpha: 46, blur: 26, down: 10 }));
    }
    wave(ui, &Rect::new(area.left, area.top + 26, area.right, area.bottom - 26), &own.bars, |x| x + 2 >= from && x + 1 <= to);
    if let Some((_, since, long)) = own.heard {
        let x = from + (i64::from(to - from) * (state.tick - since.min(state.tick)) as i64 / long.max(1) as i64) as i32;
        if inside.contains(&x) {
            ui.plate(&Rect::sized(x - 1, TOP + 10, 3, TALL - 20), 1, (look.accent, 255), (0, 0), None);
        }
    }
    for (x, left, what) in [(from, -GRIP, Do::Start), (to, 0, Do::End)] {
        if !(LEFT - 1..=LEFT + WIDE + 1).contains(&x) {
            continue;
        }
        let (grip, act) = (Rect::sized(x + left, TOP, GRIP, TALL), Act::Sound(what));
        let held = own.held.is_some_and(|held| held.0 == what) || ui.is_hot(act);
        ui.plate(&grip, 6, if held { (look.accent, 255) } else { (look.text, 255) }, (0, 0), None);
        ui.plate(&Rect::sized(grip.left + 5, TOP + TALL / 2 - 14, 2, 28), 1, (look.card, 180), (0, 0), None);
        ui.hit(Rect::new(grip.left - 8, TOP, grip.right + 8, TOP + TALL), act);
    }
    // Zeiten darunter
    let shown = own.view.len() / RATE;
    let each = [1, 2, 5, 10, 20].into_iter().find(|each| shown / each <= 12).unwrap_or(30);
    for second in (own.view.start.div_ceil(RATE)..=own.view.end / RATE).filter(|second| second % each == 0) {
        let x = own.x(second * RATE);
        if x < LEFT + WIDE - 24 {
            ui.soft(14, x, TOP + TALL + 24, &format!("{second} s"));
        }
    }
    let middle = 532;
    let playing = |what: Do| own.heard.is_some_and(|heard| heard.0 == what);
    let word = "Anhören";
    let first = Rect::sized(LEFT, middle - 26, wide(word, true), 52);
    button(ui, first, Some(if playing(Do::Listen) { PAUSE } else { sign::PLAY }), word, true, Do::Listen);
    let word = "Vorher";
    button(ui, Rect::sized(first.right + 14, middle - 26, wide(word, true), 52), Some(if playing(Do::Before) { PAUSE } else { sign::PLAY }), word, false, Do::Before);
    let choices = own.choices();
    if choices.len() > 1 {
        let left = LEFT + WIDE - choices.len() as i32 * 62 + 10;
        let color = ui.faded(left - 20, middle, look.ink, look.muted);
        ui.right(&NORMAL, 16, (left - 16, middle), "Gefunden:", color);
        for (at, index) in choices.enumerate() {
            let (area, act) = (Rect::sized(left + 62 * at as i32, middle - 26, 52, 52), Act::Sound(Do::Found(index as u8)));
            ui.glass(&area, 26, Some(act));
            if own.found()[index] == own.part {
                ui.plate(&area, 26, (0, 0), (look.accent, 255), None);
                ui.plate(&area.grown(-1), 25, (0, 0), (look.accent, 255), None);
            }
            ui.center(&BOLD, 17, (area.left + 26, middle), &format!("{}", index + 1), look.ink);
            ui.hit(area, act);
        }
    }
    let set = own.set();
    let clean = if set.clean < 0.02 { "aus" } else if set.clean < 0.4 { "leicht" } else if set.clean < 0.67 { "mittel" } else { "stark" };
    let loud = if set.loud < 0.02 { "wie in der Datei" } else if set.loud < 1.0 { "fast angeglichen" } else if set.loud == 1.0 { "angeglichen" } else { "lauter" };
    let ends = format!("{},{} s", (set.ends * 10.0 + 0.5) as i32 / 10, (set.ends * 10.0 + 0.5) as i32 % 10);
    for (at, (word, value, below)) in [("Rauschen weg", clean, "Gelernt aus den stillen Stellen"), ("Lautstärke", loud, "So laut wie die anderen Klänge"), ("Ausklingen", &ends, "Kein Knacken am Ende")].into_iter().enumerate() {
        let (area, act) = (card(at as u8), Act::Sound(Do::Slide(at as u8)));
        ui.plate(&area, 24, look.glass, look.edge, Some(Shadow { color: INK, alpha: look.shadow, blur: 12, down: 5 }));
        ui.text(&BOLD, 17, area.left + 24, area.top + 32, word, look.ink);
        let color = ui.faded(area.right - 12, area.top + 32, look.ink, look.muted);
        ui.right(&NORMAL, 16, (area.right - 24, area.top + 32), value, color);
        let track = Rect::sized(area.left + 24, area.top + 60, area.width() - 48, 16);
        let knob = track.left + own.slider(at as u8) * track.width() / 1000;
        ui.plate(&track, 8, look.track, (0, 0), None);
        ui.plate(&Rect { right: (knob + 8).min(track.right), ..track }, 8, (look.accent, 255), (0, 0), None);
        let half = if ui.is_hot(act) || own.held.is_some_and(|held| held.0 == Do::Slide(at as u8)) { 15 } else { 13 };
        ui.plate(&Rect::sized(knob - half, track.top + 8 - half, 2 * half, 2 * half), half, (0xffffff, 255), (0, 0), Some(Shadow { color: 0, alpha: 80, blur: 6, down: 2 }));
        ui.hit(Rect::new(track.left - 14, track.top - 14, track.right + 14, track.bottom + 14), act);
        ui.soft(15, area.left + 24, area.top + 108, below);
    }
    let (use_it, cancel) = (wide("Verwenden", false), wide("Abbrechen", false));
    button(ui, Rect::sized(LEFT + WIDE - use_it, 764, use_it, 52), None, "Verwenden", true, Do::Use);
    button(ui, Rect::sized(LEFT + WIDE - use_it - cancel - 14, 764, cancel, 52), None, "Abbrechen", false, Do::Cancel);
    ui.soft(15, LEFT, 790, "Deine Datei bleibt, wie sie ist.");
}
fn done(state: &State, ui: &mut Ui) {
    let (look, own) = (ui.look, &state.sound);
    ui.text(&BOLD, 34, LEFT, 106, if own.event.is_some() && !own.path.is_empty() { "Fertig" } else { "Fast fertig" }, look.ink);
    let about = own.event.filter(|_| !own.path.is_empty()).map_or("Such dir aus, wann er zu hören ist.".into(), |event| format!("„{}“ klingt ab jetzt so.", EVENTS[event].name));
    ui.soft(17, LEFT, 144, &about);
    let half = (WIDE - 28) / 2;
    if !own.more {
        for (at, (word, pairs, long, what)) in [("Vorher", &own.take.pairs[..], own.take.len(), Do::Before), ("Nachher", &own.cut[..], own.cut.len(), Do::Listen)].into_iter().enumerate() {
            let area = Rect::sized(LEFT + at as i32 * (half + 28), 190, half, 280);
            ui.plate(&area, 26, look.glass, look.edge, Some(Shadow { color: INK, alpha: look.shadow, blur: 16, down: 7 }));
            ui.text(&BOLD, 18, area.left + 26, area.top + 38, word, look.ink);
            let color = ui.faded(area.right - 12, area.top + 38, look.ink, look.muted);
            let play = Rect::sized(area.right - 66, area.top + 16, 44, 44);
            ui.right(&NORMAL, 16, (play.left - 14, area.top + 38), &seconds(long), color);
            ui.glass(&play, 22, Some(Act::Sound(what)));
            let strokes = if own.heard.is_some_and(|heard| heard.0 == what) { PAUSE } else { sign::PLAY };
            ui.sign(strokes, (play.left + 22, play.top + 22), 20, look.ink);
            ui.hit(play, Act::Sound(what));
            let inner = Rect::new(area.left + 26, area.top + 78, area.right - 26, area.bottom - 24);
            wave(ui, &inner, &bars(pairs, (inner.width() / STEP) as usize), |_| at == 1);
        }
    }
    let mut top = if own.more { 214 } else { 520 };
    ui.text(&BOLD, 20, LEFT, top, if own.event.is_some() { "Auch verwenden für" } else { "Verwenden für" }, look.ink);
    top += 32;
    let usual = ["SystemNotification", "Notification.Default", "EmptyRecycleBin", "MailBeep"];
    let mut listed: Vec<usize> = own.event.into_iter().collect();
    for at in own.also.iter().copied().chain(usual.iter().filter_map(|key| EVENTS.iter().position(|event| event.key == *key))).chain(if own.more { 0..EVENTS.len() } else { 0..0 }) {
        if !listed.contains(&at) {
            listed.push(at);
        }
    }
    let mut left = LEFT;
    for at in listed.into_iter().map(Some).chain([None]) {
        let (word, act) = at.map_or((if own.more { "Weniger" } else { "Mehr" }, Do::More), |at| (EVENTS[at].name, Do::Also(at as u8)));
        let chosen = at.is_some_and(|at| own.also.contains(&at));
        let long = BOLD.width(word, 15) + if at.is_none() || chosen { 64 } else { 40 };
        if left + long > LEFT + WIDE {
            (left, top) = (LEFT, top + 52);
        }
        let area = Rect::sized(left, top, long, 44);
        left = area.right + 10;
        let ink = if chosen {
            ui.plate(&area, 22, (look.accent, 255), (0, 0), Some(Shadow { color: look.accent, alpha: 90, blur: 12, down: 5 }));
            look.on_accent
        } else {
            ui.glass(&area, 22, Some(Act::Sound(act)));
            look.ink
        };
        let room = if at.is_none() || chosen { 24 } else { 0 };
        if room > 0 {
            ui.sign(if chosen { sign::CHECK } else if own.more { sign::UP } else { sign::PLUS }, (area.left + 26, area.top + 22), 20, ink);
        }
        ui.text(&BOLD, 15, area.left + 20 + room, area.top + 22, word, ink);
        ui.hit(area, Act::Sound(act));
    }
    let (finish, back) = (wide("Fertig", false), wide("Zurück", false));
    button(ui, Rect::sized(LEFT + WIDE - finish, 764, finish, 52), None, "Fertig", true, Do::Finish);
    button(ui, Rect::sized(LEFT + WIDE - finish - back - 14, 764, back, 52), None, "Zurück", false, Do::Back);
    if !own.more {
        ui.soft(15, LEFT, 790, "Deine Datei bleibt, wie sie ist.");
    }
}
