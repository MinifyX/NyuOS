// SPDX-License-Identifier: GPL-2.0-or-later
//! Was die Uhr gerade zeigt und was Klicks, Tasten und das Mausrad daran ändern. Alles, was klingeln soll, geht als Auftrag an das Werk.
use crate::{book::{Book, Range}, care::{Care, Do}, land::Land, sound::{self, Sound}, view, world::{self, City}, HEIGHT, WIDTH};
use alloc::{format, string::{String, ToString}, vec::Vec};
use grafik::{motion::Curve, Rect, Surface};
use nt::{sounds::FILES, zone::PLACES};
use uhrwerk::{sheet::{Cell, Sheet}, towns, Alarm, Clock, Stopwatch, Timer, LONGEST, MINUTE, PRESETS, SECOND};

/// Schnell los und sanft ans Ziel
const EASE: Curve = Curve([160, 1000, 300, 1000]);
/// Ein Kreis des fertigen Rings
pub const LAP: u64 = 4400;
pub const FADE: u32 = 600;
/// So lange dauert es, bis Menüs und die Seitenfläche da sind.
const OPENS: u32 = 550;
const DAY: u64 = 86_400;
pub const DAYS: [&str; 7] = ["Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag", "Sonntag"];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Page {
    Timer,
    New,
    Alarm,
    Watch,
    World,
    Focus,
    Times,
}
impl Page {
    pub const TABS: [Page; 6] = [Page::Timer, Page::Alarm, Page::Watch, Page::World, Page::Focus, Page::Times];
    pub fn tab(self) -> usize {
        match self {
            Page::Timer | Page::New => 0,
            Page::Alarm => 1,
            Page::Watch => 2,
            Page::World => 3,
            Page::Focus => 4,
            Page::Times => 5,
        }
    }
}
/// Wohin eine Datei soll
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Export {
    Excel,
    Csv,
    Copy,
    Pdf,
    Json,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act {
    Minimize,
    Maximize,
    Close,
    Tab(Page),
    Gear,
    // Timer
    Cancel,
    Toggle,
    More,
    Pick(u32),
    Done(u32),
    New,
    Back,
    Go,
    Preset(usize),
    Wheel(usize),
    Name,
    // Wecker
    Choose(u32),
    Flip(u32),
    NewAlarm,
    Hour,
    Minute,
    AlarmName,
    Day(u8),
    Earlier,
    Later,
    Tone,
    Remove,
    // Stoppuhr
    Zero,
    Run,
    Lap,
    Share,
    ShareAs(Export),
    // Weltzeit
    Slide,
    /// Entfernt einen Ort, die Spalte selbst zeigt nur, wo die Maus ist.
    City(usize),
    Column(usize),
    AddCity,
    Search,
    Found(usize),
    Near(usize),
    // Fokus
    Work,
    Restart,
    Skip,
    Length(u16),
    Task(usize),
    Drop(usize),
    NewTask,
    /// Stelle wie in `Focus::bits`
    Help(u8),
    /// Runden, kurze oder lange Pause, mehr oder weniger davon
    Count(u8, bool),
    // Zeiten
    Counting(bool),
    Pauses,
    Titles,
    Only(bool),
    Range(Range),
    Step(bool),
    What,
    Give,
    GiveAs(Export),
    /// Nur dieses Projekt, Stelle in `Rules::projects`
    Filter(Option<u8>),
    Add,
    /// Nimmt ein Programm wieder aus der Liste.
    List(usize),
    Candidate(usize),
    OwnProgram,
    Forget,
    Row(usize),
    Project,
    Assign(Option<u8>),
    DropProject(u8),
    NewProject,
    /// Alles aus „Wohlbefinden“
    Care(Do),
    /// Alles aus „Klang bearbeiten“
    Sound(sound::Do),
    // Seitenfläche und Töne
    Shut,
    Rainbow(bool),
    Snooze(u8),
    /// Stelle wie in `Options::bits`, 6 ist der Unterschied zu hier
    Option(u8),
    ShutTones,
    Listen(usize),
    Take(usize),
    OwnTone,
    /// Fläche, die nur verdeckt, was darunter liegt
    Nothing,
}
/// Was das Fenster erledigen muss
#[derive(Clone, PartialEq, Debug)]
pub enum Job {
    /// An das Werk, siehe `Clock::obey`
    Order(String),
    /// Orte und eigene Einstellungen haben sich geändert.
    Save,
    /// Einen Klang vorspielen, ein leerer Name ist Stille.
    Play(String),
    OwnTone,
    Export(Export, Vec<u8>, String),
    /// Die Tage von hier bis da lesen
    Days(u64, u64),
    /// Dasselbe für „Wohlbefinden“
    CareDays(u64, u64),
    /// Symbole dieser Programme holen
    Pictures(Vec<String>),
    OwnProgram,
    /// Alle gespeicherten Tage löschen
    Forget,
    /// Fragt nach einer Aufnahme.
    OpenSound,
    /// Nimmt auf oder hört damit auf. Was ankommt, geht an `State::more_sound`.
    Record(bool),
    /// Spielt eine WAV-Datei, die nur im Speicher steht.
    PlaySound(Vec<u8>),
    /// Speichert den fertigen Klang unter diesem Namen und nimmt ihn für diese Anlässe, Stellen in `EVENTS`.
    KeepSound(Vec<u8>, String, Vec<usize>),
    /// Schließt das Fenster.
    Leave,
}

/// Eine Zahl auf dem Weg zu ihrem Ziel
#[derive(Clone, Copy, Default)]
pub struct Glide {
    from: i32,
    to: i32,
    since: u64,
    long: u32,
}
impl Glide {
    pub const fn at(value: i32) -> Self {
        Glide { from: value, to: value, since: 0, long: 0 }
    }
    pub fn now(&self, tick: u64) -> i32 {
        let gone = tick.saturating_sub(self.since);
        if gone >= u64::from(self.long) {
            return self.to;
        }
        self.from + ((i64::from(self.to) - i64::from(self.from)) * i64::from(EASE.at((gone * 4096 / u64::from(self.long)) as i32)) >> 12) as i32
    }
    pub fn goal(&self) -> i32 {
        self.to
    }
    pub fn go(&mut self, to: i32, long: u32, tick: u64) {
        if self.to != to {
            *self = Glide { from: self.now(tick), to, since: tick, long };
        }
    }
    fn moves(&self, tick: u64) -> bool {
        tick < self.since + u64::from(self.long)
    }
}

/// Eine Zeile zum Tippen
#[derive(Clone, Default)]
pub struct Field {
    pub text: String,
    /// Bytes vor der Schreibmarke
    pub at: usize,
}
impl Field {
    pub fn new(text: &str) -> Self {
        Field { text: text.into(), at: text.len() }
    }
    fn put(&mut self, c: char, most: usize) {
        if !c.is_control() && self.text.chars().count() < most {
            self.text.insert(self.at, c);
            self.at += c.len_utf8();
        }
    }
    fn before(&self) -> usize {
        self.text[..self.at].char_indices().next_back().map_or(0, |last| last.0)
    }
    fn after(&self) -> usize {
        self.text[self.at..].chars().next().map_or(self.at, |c| self.at + c.len_utf8())
    }
    /// Liefert, ob sich der Text geändert hat, oder `None` bei einer fremden Taste.
    fn key(&mut self, key: u32) -> Option<bool> {
        match key {
            0x25 => self.at = self.before(),
            0x27 => self.at = self.after(),
            0x24 => self.at = 0,
            0x23 => self.at = self.text.len(),
            8 | 0x2e => {
                let (from, to) = if key == 8 { (self.before(), self.at) } else { (self.at, self.after()) };
                self.text.replace_range(from..to, "");
                self.at = from;
                return Some(from != to);
            }
            _ => return None,
        }
        Some(false)
    }
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Typing {
    Timer,
    Alarm,
    City,
    Task,
    Project,
    Span,
}
#[derive(Clone, Copy)]
enum Drag {
    /// Rad, wo es anfing und sein Wert dort
    Wheel(usize, i32, i32),
    Hour(i32, i32),
    Minute(i32, i32),
    Slide(i32, i32),
}

pub struct State {
    pub clock: Clock,
    /// Zeit der Timer in Millisekunden, Ortszeit in Sekunden und UTC in 100 ns, beide seit 1601
    pub now: u64,
    pub wall: u64,
    pub utc: u64,
    /// Läuft gleichmäßig, für Bewegungen
    pub tick: u64,
    /// Zeitzone hier, Stelle in `PLACES`
    pub home: usize,
    /// Das Fenster ist vorn, füllt den Bildschirm, zeichnet dunkel.
    pub active: bool,
    pub dark: bool,
    /// Farbe des Benutzers für alles Wichtige. Ohne sie ist es das Blau des Entwurfs.
    pub tint: Option<grafik::Color>,
    pub jobs: Vec<Job>,
    pub page: Page,
    pub tab: Glide,
    pub hot: Option<Act>,
    pub down: Option<Act>,
    pub focus: Option<Act>,
    pub hits: Vec<crate::paint::Hit>,
    pub typing: Option<Typing>,
    pub typed: u64,
    /// Welcher Timer groß dasteht. Fertige gehen trotzdem vor.
    pub front: Option<u32>,
    /// Ringe mit ihrem Stand, `TURN` ist voll
    pub rings: Vec<(u32, i64)>,
    drawn: u64,
    /// Seit wann der fertige Ring läuft
    pub over: Option<u64>,
    pub name: Field,
    /// In 1/256 Schritten
    pub wheels: [i32; 3],
    pub preset: Option<usize>,
    pub alarm: Option<u32>,
    pub alarm_name: Field,
    /// Tausendstel Stunden
    pub hour: i64,
    pub list: i32,
    digits: Option<(Act, u32, u64)>,
    pub cities: Vec<City>,
    /// Unterschied zu hier zeigen
    pub difference: bool,
    /// Wo der Griff steht, in Minuten zu UTC
    pub slide: Glide,
    pub card: Glide,
    pub search: Glide,
    pub query: Field,
    pub found: Vec<City>,
    pub towns: String,
    pub notice: Option<(String, u64)>,
    pub settings: Glide,
    /// Wie weit die Seitenfläche nach unten geschoben ist, und wie weit es geht
    pub panel: Glide,
    pub panel_most: i32,
    /// Kann dieses System stillhalten und abdunkeln? Unter Windows nicht.
    pub helps: bool,
    pub task: Field,
    /// Stand des Rings beim Fokus
    pub focus_ring: i64,
    pub book: Book,
    pub care: Care,
    pub sound: Sound,
    pub tones: Glide,
    pub playing: Option<usize>,
    pub share: Glide,
    /// Das Fenster in echten Punkten
    pub size: (i32, i32),
    pub ground: Surface,
    pub grounds: Option<(Page, i64, bool)>,
    pub land: Land,
    /// Das Bild vor dem Wechsel der Seite
    pub old: Surface,
    pub fade: Glide,
    pub shown: bool,
    /// Die erste Seite steht fest. Von da an wechselt sie nur noch der Benutzer.
    settled: bool,
    drag: Option<Drag>,
}
/// Wecktöne: der Name in `FILES` und wie er heißt. „Fertig“ steht zuletzt, das ist sonst der Ton der Timer.
pub fn tones() -> impl Iterator<Item = (&'static str, &'static str)> {
    let own = FILES.iter().filter(|file| file.0.starts_with("Notification.Looping.Alarm")).map(|file| (file.0, file.1.splitn(3, ' ').nth(2).unwrap_or(file.1)));
    own.chain(FILES.iter().filter(|file| file.0 == "Fertig").copied())
}
/// So heißt der Ton eines Weckers.
pub fn tone_name(sound: &str) -> String {
    if let Some((_, file)) = sound.rsplit_once('\\') {
        return file.rsplit_once('.').map_or(file, |parts| parts.0).into();
    }
    tones().find(|tone| tone.0 == sound).or_else(|| tones().next()).map_or("", |tone| tone.1).into()
}

impl State {
    pub fn new(now: u64, wall: u64, utc: u64, tick: u64, home: usize) -> Self {
        let mut state = State { clock: Clock::NEW, now, wall, utc, tick, home, active: true, dark: false, tint: None, jobs: Vec::new(), page: Page::Timer, tab: Glide::at(0), hot: None, down: None,
            focus: None, hits: Vec::new(), typing: None, typed: 0, front: None, rings: Vec::new(), drawn: tick, over: None, name: Field::default(), wheels: [0, 12 << 8, 0], preset: Some(0),
            alarm: None, alarm_name: Field::default(), hour: 7000, list: 0, digits: None, cities: Vec::new(), difference: true, slide: Glide::at(0), card: Glide::at(0),
            search: Glide::at(0), query: Field::default(), found: Vec::new(), towns: String::new(), notice: None, settings: Glide::at(0), panel: Glide::at(0), panel_most: 0, helps: true, task: Field::default(), focus_ring: 0, book: Book::default(), care: Care::default(), sound: Sound::default(), tones: Glide::at(0), playing: None,
            share: Glide::at(0), size: (0, 0), ground: Surface::default(), grounds: None, land: Land::default(), old: Surface::default(), fade: Glide::at(0), shown: false, settled: false, drag: None };
        state.name = Field::new(PRESETS[0].0);
        state.cities = ["America/Los_Angeles", "America/New_York", "Asia/Tokyo"].iter().filter_map(|key| City::of(key)).collect();
        state.settle_cities();
        state.slide = Glide::at(state.minutes(home));
        state
    }
    /// Der Stand des Werks, so wie er in seiner Datei steht
    pub fn load(&mut self, clock: Clock) {
        self.clock = clock;
        if self.front.is_some_and(|front| self.clock.timer(front).is_none()) {
            self.front = None;
        }
        if self.alarm.is_none_or(|id| self.clock.alarm(id).is_none()) {
            let first = self.clock.next_alarm(self.wall).map(|found| found.0.id).or(self.clock.alarms.first().map(|alarm| alarm.id));
            self.choose(first);
            self.hour = self.wanted_hour();
        }
        if !self.settled {
            // Beim Öffnen steht gleich da, was gerade zählt.
            self.settled = true;
            self.page = if self.clock.timers.is_empty() { Page::New } else { Page::Timer };
        } else if self.page == Page::Timer && self.clock.timers.is_empty() {
            self.turn(Page::New);
        }
    }
    /// Neue Zeit für alles
    pub fn set_time(&mut self, now: u64, wall: u64, utc: u64, tick: u64) {
        (self.now, self.wall, self.utc, self.tick) = (now, wall, utc, tick);
        if self.notice.as_ref().is_some_and(|notice| tick > notice.1 + 2600) {
            self.notice = None;
        }
        if self.care.on {
            self.follow_care();
        } else if self.sound.on {
            self.follow_sound();
        } else if self.page == Page::Times {
            self.follow_book();
        }
    }
    /// Minuten vor UTC an diesem Ort
    pub fn minutes(&self, zone: usize) -> i32 {
        PLACES[zone.min(PLACES.len() - 1)].zone().minutes(self.utc)
    }
    /// Führt es gleich selbst aus und gibt es weiter. So steht das Ergebnis im selben Bild da.
    pub(crate) fn order(&mut self, order: String) -> Option<u32> {
        let id = self.clock.obey(&order, self.now, self.wall)?;
        self.jobs.push(Job::Order(order));
        Some(id)
    }
    /// Fertige zuerst, dann der gewählte, dann der, der als Nächstes um ist
    pub fn main(&self) -> Option<&Timer> {
        let first = self.clock.first(self.now);
        if first.is_some_and(|timer| timer.is_over()) {
            return first;
        }
        self.clock.timers.iter().find(|timer| Some(timer.id) == self.front).or(first)
    }
    pub fn finished(&self) -> Vec<&Timer> {
        self.clock.timers.iter().filter(|timer| timer.is_over()).collect()
    }
    /// Die übrigen, der nächste oben
    pub fn others(&self) -> Vec<&Timer> {
        let main = self.main().map(|timer| timer.id);
        let mut all: Vec<_> = self.clock.timers.iter().filter(|timer| Some(timer.id) != main && !timer.is_over()).collect();
        all.sort_by_key(|timer| (!timer.is_running(), timer.left(self.now)));
        all
    }
    pub fn chosen(&self) -> Option<&Alarm> {
        self.clock.alarms.iter().find(|alarm| Some(alarm.id) == self.alarm)
    }
    pub fn wanted_hour(&self) -> i64 {
        self.chosen().map_or(7000, |alarm| i64::from(alarm.minute) * 1000 / 60)
    }
    fn choose(&mut self, id: Option<u32>) {
        self.alarm = id;
        self.alarm_name = Field::new(self.chosen().map_or("", |alarm| &alarm.name));
        if self.typing == Some(Typing::Alarm) {
            self.typing = None;
        }
    }
    fn turn(&mut self, page: Page) {
        if page == self.page {
            return;
        }
        if self.shown {
            // Das alte Bild geht über in das neue.
            (self.fade, self.shown) = (Glide { from: 0, to: 4096, since: self.tick, long: FADE }, false);
        }
        (self.page, self.settled) = (page, true);
        self.tab.go(page.tab() as i32 * 4096, FADE, self.tick);
        (self.typing, self.focus, self.hot, self.list) = (None, None, None, 0);
        for one in [&mut self.settings, &mut self.tones, &mut self.share, &mut self.search, &mut self.book.what, &mut self.book.give] {
            *one = Glide::at(0);
        }
        self.stop_tone();
        if page == Page::Alarm {
            self.hour = self.wanted_hour();
        }
        if page == Page::Times {
            self.open_book();
        }
    }
    fn stop_tone(&mut self) {
        if self.playing.take().is_some() {
            self.jobs.push(Job::Play(String::new()));
        }
    }
    /// Ändert den gewählten Wecker.
    fn change(&mut self, work: impl FnOnce(&mut Alarm)) {
        let Some(mut alarm) = self.chosen().cloned() else { return };
        let old = alarm.clone();
        work(&mut alarm);
        if (alarm.minute, alarm.days, &alarm.sound, &alarm.name) != (old.minute, old.days, &old.sound, &old.name) {
            self.order(alarm_order(&alarm));
        }
    }
    /// Stellt Stunde oder Minute für sich, die andere bleibt.
    fn set_part(&mut self, hour: bool, value: i32) {
        self.change(|alarm| {
            let (h, m) = (alarm.minute / 60, alarm.minute % 60);
            alarm.minute = if hour { value.rem_euclid(24) as u16 * 60 + m } else { h * 60 + value.rem_euclid(60) as u16 };
        });
    }
    fn part(&self, hour: bool) -> i32 {
        let minute = self.chosen().map_or(0, |alarm| i32::from(alarm.minute));
        if hour { minute / 60 } else { minute % 60 }
    }
    /// Die Zahl auf einem Rad
    pub fn wheel_value(&self, at: usize) -> i32 {
        ((self.wheels[at] + 128) >> 8).rem_euclid([24, 60, 60][at])
    }
    fn total(&self) -> u64 {
        (self.wheel_value(0) * 3600 + self.wheel_value(1) * 60 + self.wheel_value(2)) as u64 * SECOND
    }
    fn set_preset(&mut self, at: usize) {
        let (name, total) = PRESETS[at];
        (self.preset, self.name) = (Some(at), Field::new(name));
        let seconds = (total / SECOND) as i32;
        self.wheels = [seconds / 3600 << 8, seconds / 60 % 60 << 8, seconds % 60 << 8];
        self.typing = None;
    }
    fn settle_cities(&mut self) {
        let home = self.home;
        self.cities.retain(|city| city.zone < PLACES.len() && city.zone != home);
        self.cities.truncate(world::MOST - 1);
        let utc = self.utc;
        self.cities.sort_by_key(|city| PLACES[city.zone].zone().minutes(utc));
    }
    /// Mit dem Ort hier, von West nach Ost
    pub fn columns(&self) -> Vec<(City, Option<usize>)> {
        let mut all: Vec<_> = self.cities.iter().cloned().enumerate().map(|(at, city)| (city, Some(at))).collect();
        let here = self.minutes(self.home);
        let at = all.iter().position(|(city, _)| self.minutes(city.zone) > here).unwrap_or(all.len());
        all.insert(at, (City::at(self.home), None));
        all
    }
    fn flip_city(&mut self, city: City) {
        if let Some(at) = self.cities.iter().position(|one| *one == city) {
            self.cities.remove(at);
        } else if city.zone == self.home && city.name == City::at(self.home).name {
            return;
        } else if self.cities.len() + 1 >= world::MOST {
            self.notice = Some(("Sechs Orte passen nebeneinander".into(), self.tick));
            return;
        } else {
            self.cities.push(city);
        }
        let utc = self.utc;
        self.cities.sort_by_key(|city| PLACES[city.zone].zone().minutes(utc));
        self.jobs.push(Job::Save);
    }
    fn look_up(&mut self) {
        self.found = towns::find(&self.towns, &self.query.text).into_iter().take(6).map(|hit| City { name: hit.name, zone: hit.zone }).collect();
        if self.query.text.trim().is_empty() {
            self.found = ["Europe/London", "America/Chicago", "Asia/Dubai", "Asia/Shanghai", "Australia/Sydney", "America/Sao_Paulo"].iter().filter_map(|key| City::of(key))
                .filter(|city| !self.cities.contains(city)).collect();
        }
    }
    /// Orte und was nur dieses Programm angeht, zum Speichern
    pub fn write(&self) -> String {
        let mut text = format!("NyuOS Orte 1\nU\t{}\n", u8::from(self.difference));
        for city in &self.cities {
            text += &format!("O\t{}\t{}\n", PLACES[city.zone].key, city.name);
        }
        text
    }
    pub fn read(&mut self, text: &str) {
        let mut lines = text.lines();
        if lines.next() != Some("NyuOS Orte 1") {
            return;
        }
        self.cities.clear();
        for line in lines {
            let mut parts = line.splitn(3, '\t');
            match (parts.next(), parts.next(), parts.next()) {
                (Some("U"), Some(on), _) => self.difference = on == "1",
                (Some("O"), Some(key), Some(name)) if self.cities.len() + 1 < world::MOST => {
                    if let Some(zone) = PLACES.iter().position(|place| place.key == key) {
                        self.cities.push(City { name: name.chars().filter(|c| !c.is_control()).take(60).collect(), zone });
                    }
                }
                _ => {}
            }
        }
        let utc = self.utc;
        self.cities.sort_by_key(|city| PLACES[city.zone].zone().minutes(utc));
    }
    fn set_options(&mut self, work: impl FnOnce(&mut uhrwerk::Options)) {
        let mut options = self.clock.options;
        work(&mut options);
        self.order(format!("einstellung\t{}\t{}", options.bits(), options.snooze));
    }
    fn export(&mut self, kind: Export) {
        let (year, month, day) = view::date(self.wall);
        let name = format!("Stoppuhr {year}-{month:02}-{day:02}");
        let sheet = laps(&self.clock.watch, self.now);
        let bytes = match kind {
            Export::Excel => sheet.xlsx(),
            Export::Csv => sheet.csv(),
            _ => sheet.text('\t').into_bytes(),
        };
        self.jobs.push(Job::Export(kind, bytes, name));
    }
    /// Öffnet oder schließt etwas, das sich darüberlegt.
    pub(crate) fn open(which: &mut Glide, open: bool, tick: u64) {
        which.go(if open { 4096 } else { 0 }, OPENS, tick);
    }

    pub fn act(&mut self, act: Act) {
        if let Act::Care(act) = act {
            return self.care_act(act);
        }
        if let Act::Sound(act) = act {
            return self.sound_act(act);
        }
        let tick = self.tick;
        if !matches!(act, Act::Share | Act::ShareAs(_)) {
            Self::open(&mut self.share, false, tick);
        }
        if !matches!(act, Act::Row(_) | Act::Project | Act::Assign(_) | Act::DropProject(_) | Act::NewProject | Act::Nothing) {
            self.book.menu = None;
        }
        match act {
            Act::Tab(Page::Timer) if self.clock.timers.is_empty() => self.turn(Page::New),
            Act::Tab(page) => self.turn(page),
            Act::Gear => {
                // Gleich dort, worum es auf dieser Seite geht
                self.panel = Glide::at(view::panel_place(self.page));
                Self::open(&mut self.settings, true, tick);
            }
            Act::Shut => {
                self.stop_tone();
                Self::open(&mut self.settings, false, tick);
                Self::open(&mut self.tones, false, tick);
                Self::open(&mut self.search, false, tick);
                Self::open(&mut self.book.what, false, tick);
                Self::open(&mut self.book.give, false, tick);
                self.typing = None;
            }
            Act::Cancel => {
                let over: Vec<u32> = self.finished().iter().map(|timer| timer.id).collect();
                let ids = if over.is_empty() { self.main().map(|timer| timer.id).into_iter().collect() } else { over };
                for id in ids {
                    self.order(format!("weg\t{id}"));
                }
                self.settle_timers();
            }
            Act::Toggle => match self.main().map(|timer| (timer.id, timer.is_over())) {
                Some((_, true)) => self.act(Act::Cancel),
                Some((id, false)) => {
                self.order(format!("weiter\t{id}"));
            }
                None => {}
            },
            Act::More => if let Some(id) = self.main().map(|timer| timer.id) {
                self.front = Some(id);
                self.order(format!("länger\t{id}\t{MINUTE}"));
            },
            Act::Pick(id) => self.front = Some(id),
            Act::Done(id) => {
                self.order(format!("fertig\t{id}"));
                self.settle_timers();
            }
            Act::New => self.turn(Page::New),
            Act::Back => self.turn(Page::Timer),
            Act::Go => {
                let total = self.total().min(LONGEST);
                let name = self.name.text.trim().to_string();
                if let Some(id) = self.order(format!("start\t{total}\t{name}")) {
                    self.front = Some(id);
                    self.turn(Page::Timer);
                }
            }
            Act::Preset(at) => self.set_preset(at),
            Act::Name => (self.typing, self.typed) = (Some(Typing::Timer), tick),
            Act::AlarmName => (self.typing, self.typed) = (Some(Typing::Alarm), tick),
            Act::Choose(id) => self.choose(Some(id)),
            Act::Flip(id) => {
                // Klingelt oder schlummert er gerade, hört nur das auf. Morgen weckt er wieder.
                let order = self.clock.alarm(id).map_or("an", |alarm| if alarm.rings.is_some() || alarm.again.is_some() { "fertig" } else if alarm.on { "aus" } else { "an" });
                self.order(format!("{order}\t{id}"));
                self.choose(Some(id));
            }
            Act::NewAlarm => {
                let mut alarm = Alarm::default();
                (alarm.minute, alarm.name) = (480, "Wecker".into());
                if let Some(id) = self.order(alarm_order(&alarm)) {
                    self.choose(Some(id));
                    self.list = i32::MAX;
                }
            }
            Act::Day(day) => self.change(|alarm| alarm.days ^= 1 << day),
            Act::Earlier => self.change(|alarm| alarm.minute = (alarm.minute + 1425) % 1440),
            Act::Later => self.change(|alarm| alarm.minute = (alarm.minute + 15) % 1440),
            Act::Hour | Act::Minute => (self.focus, self.typing) = (Some(act), None),
            Act::Tone => Self::open(&mut self.tones, true, tick),
            Act::ShutTones => {
                self.stop_tone();
                Self::open(&mut self.tones, false, tick);
            }
            Act::Remove => if let Some(id) = self.alarm {
                self.order(format!("weg\t{id}"));
                let first = self.clock.alarms.first().map(|alarm| alarm.id);
                self.choose(first);
            },
            Act::Listen(at) => {
                if self.playing == Some(at) {
                    return self.stop_tone();
                }
                self.playing = Some(at);
                if let Some(tone) = tones().nth(at) {
                    self.jobs.push(Job::Play(tone.0.into()));
                }
            }
            Act::Take(at) => if let Some(tone) = tones().nth(at) {
                self.change(|alarm| alarm.sound = tone.0.into());
                self.playing = Some(at);
                self.jobs.push(Job::Play(tone.0.into()));
            },
            Act::OwnTone => {
                self.stop_tone();
                self.jobs.push(Job::OwnTone);
            }
            Act::Zero => {
                self.order("null".into());
            }
            Act::Run => {
                self.order("stoppuhr".into());
            }
            Act::Lap => {
                self.order("runde".into());
            }
            Act::Share => {
                let open = self.share.goal() == 0;
                Self::open(&mut self.share, open, tick);
            }
            Act::ShareAs(kind) => {
                self.export(kind);
                Self::open(&mut self.share, false, tick);
            }
            Act::City(at) => if at < self.cities.len() {
                self.cities.remove(at);
                self.jobs.push(Job::Save);
            },
            Act::AddCity => {
                let open = self.search.goal() == 0;
                Self::open(&mut self.search, open, tick);
                Self::open(&mut self.card, false, tick);
                (self.query, self.typed, self.typing) = (Field::default(), tick, open.then_some(Typing::City));
                self.look_up();
            }
            Act::Search => (self.typing, self.typed) = (Some(Typing::City), tick),
            Act::Found(at) => if let Some(city) = self.found.get(at).cloned() {
                self.flip_city(city);
                (self.query, self.typing) = (Field::default(), Some(Typing::City));
                self.look_up();
            },
            Act::Near(at) => if let Some(city) = world::near(self).into_iter().nth(at) {
                self.flip_city(city);
            },
            Act::Work => self.focused("weiter"),
            Act::Restart => self.focused("neu"),
            Act::Skip => self.focused("nächste"),
            Act::Length(length) => self.focused(&format!("länge\t{length}")),
            Act::Task(at) => self.focused(&format!("erledigt\t{at}")),
            Act::Drop(at) => self.focused(&format!("weg\t{at}")),
            Act::NewTask => (self.typing, self.typed) = (Some(Typing::Task), tick),
            Act::Help(at) => {
                let focus = &self.clock.focus;
                self.focused(&format!("einstellung\t{}\t{}\t{}\t{}", focus.rounds, focus.breaks[0], focus.breaks[1], focus.bits() ^ 1 << at));
            }
            Act::Count(at, more) => {
                let (focus, at) = (&self.clock.focus, usize::from(at));
                let mut values = [focus.rounds, focus.breaks[0], focus.breaks[1]];
                let ((least, most), step) = (uhrwerk::focus::LIMITS[at], if at == 2 { 5 } else { 1 });
                values[at] = if more { values[at] + step } else { values[at].saturating_sub(step) }.clamp(least, most);
                self.focused(&format!("einstellung\t{}\t{}\t{}\t{}", values[0], values[1], values[2], focus.bits()));
            }
            Act::Rainbow(on) => self.set_options(|options| options.rainbow = on),
            Act::Snooze(minutes) => self.set_options(|options| options.snooze = minutes),
            Act::Option(6) => {
                self.difference ^= true;
                self.jobs.push(Job::Save);
            }
            Act::Option(at) => {
                let (bits, snooze) = (self.clock.options.bits() ^ 1 << at, self.clock.options.snooze);
                self.order(format!("einstellung\t{bits}\t{snooze}"));
            }
            Act::Wheel(_) | Act::Slide | Act::Minimize | Act::Maximize | Act::Close | Act::Nothing | Act::Column(_) => {}
            _ => self.book_act(act),
        }
    }
    /// So viele Reiter gibt es. Zeiten zählt nur NyuOS selbst.
    pub fn pages(&self) -> usize {
        Page::TABS.len() - usize::from(!self.helps)
    }
    fn focused(&mut self, what: &str) {
        self.order(format!("fokus\t{what}"));
    }
    fn settle_timers(&mut self) {
        if self.clock.timers.is_empty() && self.page == Page::Timer {
            self.turn(Page::New);
        }
    }
    /// Der eigene Ton, den jemand ausgesucht hat
    pub fn own_tone(&mut self, path: &str) {
        self.change(|alarm| alarm.sound = path.into());
    }
    pub fn exported(&mut self, text: &str) {
        self.notice = Some((text.into(), self.tick));
    }

    /// Wo ein echter Punkt des Fensters im Entwurf liegt
    pub fn place(&self, x: i32, y: i32) -> (i32, i32) {
        let (scale, left, top) = view::fit(self.size);
        (scale.from(x) - left, scale.from(y) - top)
    }
    pub fn at(&self, x: i32, y: i32) -> Option<Act> {
        let (x, y) = self.place(x, y);
        self.hits.iter().rev().find(|hit| hit.area.contains(x, y)).map(|hit| hit.act)
    }
    pub fn area_of(&self, act: Act) -> Option<Rect> {
        self.hits.iter().rev().find(|hit| hit.act == act).map(|hit| hit.area)
    }
    /// Liefert, ob sich etwas geändert hat.
    pub fn hover(&mut self, x: i32, y: i32) -> bool {
        if self.sound.on && self.drag_sound(self.place(x, y).0) {
            return true;
        }
        if let Some(drag) = self.drag {
            let (x, y) = self.place(x, y);
            match drag {
                Drag::Wheel(at, from, value) => {
                    self.wheels[at] = value - (y - from) * 256 / 70;
                    self.preset = None;
                }
                Drag::Hour(from, value) => self.set_part(true, value - (y - from) / 16),
                Drag::Minute(from, value) => self.set_part(false, value - (y - from) / 16),
                Drag::Slide(from, value) => {
                    let minutes = (value + (x - from) * world::RANGE / world::WIDE).clamp(world::FIRST + 30, world::FIRST + world::RANGE - 30);
                    self.slide = Glide::at(minutes);
                }
            }
            return true;
        }
        let hot = self.at(x, y);
        core::mem::replace(&mut self.hot, hot) != hot
    }
    pub fn press(&mut self, x: i32, y: i32) {
        let hit = self.at(x, y);
        let (x, y) = self.place(x, y);
        (self.down, self.focus) = (hit, None);
        if !matches!(hit, Some(Act::Name | Act::AlarmName | Act::Search | Act::Found(_) | Act::AddCity | Act::NewTask | Act::NewProject | Act::Care(Do::Name))) {
            self.typing = None;
        }
        match hit {
            Some(Act::Sound(what)) => self.grab_sound(what, x),
            Some(Act::Wheel(at)) => self.drag = Some(Drag::Wheel(at, y, self.wheels[at])),
            Some(Act::Hour) => self.drag = Some(Drag::Hour(y, self.part(true))),
            Some(Act::Minute) => self.drag = Some(Drag::Minute(y, self.part(false))),
            Some(Act::Slide) => {
                let now = self.slide.now(self.tick);
                let at = world::LEFT + (now - world::FIRST) * world::WIDE / world::RANGE;
                let start = if (x - at).abs() <= 52 { now } else { (world::FIRST + (x - world::LEFT) * world::RANGE / world::WIDE).clamp(world::FIRST + 30, world::FIRST + world::RANGE - 30) };
                self.slide = Glide::at(start);
                self.drag = Some(Drag::Slide(x, start));
                Self::open(&mut self.card, true, self.tick);
                Self::open(&mut self.search, false, self.tick);
            }
            None | Some(Act::Column(_)) => {
                // Daneben: alles zu, was darüberliegt
                self.book.menu = None;
                for one in [&mut self.card, &mut self.search, &mut self.share] {
                    Self::open(one, false, self.tick);
                }
            }
            _ => {}
        }
    }
    pub fn release(&mut self, x: i32, y: i32) {
        let (down, drag) = (self.down.take(), self.drag.take());
        if self.drop_sound() {
            return;
        }
        match drag {
            Some(Drag::Wheel(at, from, value)) => {
                let y = self.place(x, y).1;
                if (y - from).abs() < 4 {
                    // Ein Klick auf eine Zahl darüber oder darunter holt sie her.
                    let middle = self.area_of(Act::Wheel(at)).map_or(y, |area| (area.top + area.bottom) / 2);
                    self.wheels[at] = value + ((y - middle) * 4 / 330) * 256;
                }
                self.wheels[at] = (self.wheels[at] + 128) >> 8 << 8;
                return;
            }
            Some(Drag::Slide(..)) => {
                let near = world::nearest(self, self.slide.goal());
                return self.slide.go(near, 400, self.tick);
            }
            _ => {}
        }
        if let Some(act) = down.filter(|&act| self.at(x, y) == Some(act)) {
            self.act(act);
        }
    }
    pub fn wheel(&mut self, by: i32, x: i32, y: i32) {
        let step = -by.signum();
        if self.care.on {
            return self.care_scroll(step * 90);
        }
        if self.sound.on {
            return self.wheel_sound(step);
        }
        if self.has_panel() {
            return self.slide_panel(step * 90);
        }
        match self.at(x, y) {
            Some(Act::Wheel(at)) => self.turn_wheel(at, step),
            Some(Act::Hour) => self.set_part(true, self.part(true) - step),
            Some(Act::Minute) => self.set_part(false, self.part(false) - step),
            Some(Act::Slide) => self.next_zone(step),
            _ => self.list = self.list.saturating_add(step * 60).max(0),
        }
    }
    /// Liegt rechts eine Fläche, in der man schieben kann?
    fn has_panel(&self) -> bool {
        self.settings.goal() + self.book.what.goal() + self.book.give.goal() > 0 && self.tones.goal() == 0
    }
    fn slide_panel(&mut self, by: i32) {
        self.panel.go((self.panel.goal() + by).clamp(0, self.panel_most), 300, self.tick);
    }
    fn turn_wheel(&mut self, at: usize, step: i32) {
        (self.wheels[at], self.preset) = ((((self.wheels[at] + 128) >> 8) + step) << 8, None);
    }
    fn next_zone(&mut self, step: i32) {
        let zones = world::offsets(self);
        let now = world::nearest(self, self.slide.goal());
        let at = zones.iter().position(|&zone| zone == now).unwrap_or(0) as i32 + step;
        self.slide.go(zones[at.clamp(0, zones.len() as i32 - 1) as usize], 400, self.tick);
        Self::open(&mut self.card, true, self.tick);
    }
    pub fn letter(&mut self, c: char) {
        self.typed = self.tick;
        match self.typing {
            Some(Typing::Timer) => {
                self.name.put(c, 20);
                self.preset = None;
            }
            Some(Typing::Alarm) => {
                self.alarm_name.put(c, 22);
                self.rename();
            }
            Some(Typing::City) => {
                self.query.put(c, 40);
                self.look_up();
            }
            Some(Typing::Task) => self.task.put(c, 40),
            Some(Typing::Project) => self.book.project.put(c, 30),
            Some(Typing::Span) => self.care.name.put(c, 30),
            None if matches!(self.focus.or(self.hot), Some(Act::Wheel(_))) => if let (Some(act @ Act::Wheel(at)), Some(digit)) = (self.focus.or(self.hot), c.to_digit(10)) {
                let most = if at == 0 { 24 } else { 60 };
                let value = match self.digits {
                    Some((old, value, since)) if old == act && self.tick < since + 1300 && value < 10 && value * 10 + digit < most => value * 10 + digit,
                    _ => digit,
                };
                (self.digits, self.preset, self.wheels[at]) = (Some((act, value, self.tick)), None, (value as i32) << 8);
            },
            None => if let (Some(act @ (Act::Hour | Act::Minute)), Some(digit)) = (self.focus.or(self.hot), c.to_digit(10)) {
                let most = if act == Act::Hour { 24 } else { 60 };
                // Zwei Ziffern kurz nacheinander gehören zusammen.
                let value = match self.digits {
                    Some((old, value, since)) if old == act && self.tick < since + 1300 && value * 10 + digit < most && value < 10 => value * 10 + digit,
                    _ => digit,
                };
                self.digits = Some((act, value, self.tick));
                self.set_part(act == Act::Hour, value as i32);
                if act == Act::Hour && value > 2 {
                    (self.focus, self.digits) = (Some(Act::Minute), None);
                } else {
                    self.focus = Some(act);
                }
            },
        }
    }
    fn rename(&mut self) {
        let name = if self.alarm_name.text.trim().is_empty() { "Wecker".into() } else { self.alarm_name.text.clone() };
        self.change(|alarm| alarm.name = name);
    }
    /// Alles, was man mit der Tastatur erreicht, in der Reihenfolge, in der es dasteht
    fn stops(&self) -> Vec<Act> {
        // Liegt etwas darüber, geht es nur dort weiter.
        let from = self.hits.iter().rposition(|hit| hit.act == Act::Nothing).map_or(0, |at| at + 1);
        self.hits[from..].iter().map(|hit| hit.act).filter(|act| !matches!(act, Act::Minimize | Act::Maximize | Act::Close | Act::Shut | Act::Column(_))).collect()
    }
    /// Liefert, ob die Taste etwas bedeutet.
    pub fn key(&mut self, key: u32, ctrl: bool, shift: bool) -> bool {
        self.typed = self.tick;
        if let Some(typing) = self.typing {
            let field = match typing {
                Typing::Timer => &mut self.name,
                Typing::Alarm => &mut self.alarm_name,
                Typing::City => &mut self.query,
                Typing::Task => &mut self.task,
                Typing::Project => &mut self.book.project,
                Typing::Span => &mut self.care.name,
            };
            if let Some(changed) = field.key(key) {
                match typing {
                    Typing::Timer if changed => self.preset = None,
                    Typing::Alarm if changed => self.rename(),
                    Typing::City if changed => self.look_up(),
                    _ => {}
                }
                return true;
            }
            match key {
                0xd if typing == Typing::Timer => self.act(Act::Go),
                0xd if typing == Typing::City => self.act(Act::Found(0)),
                0xd if typing == Typing::Task && !self.task.text.trim().is_empty() => {
                    self.focused(&format!("aufgabe\t{}", self.task.text));
                    self.task = Field::default();
                    self.typing = (self.clock.focus.tasks.len() < uhrwerk::focus::MOST_TASKS).then_some(typing);
                }
                0xd if typing == Typing::Project => self.add_project(),
                0xd if typing == Typing::Span => self.act(Act::Care(Do::Keep)),
                0xd => self.typing = None,
                0x1b if typing == Typing::City => self.act(Act::Shut),
                0x1b => self.typing = None,
                9 => {
                    self.typing = None;
                    return self.key(key, ctrl, shift);
                }
                _ => return false,
            }
            return true;
        }
        if let Some(done) = self.care.on.then(|| self.care_key(key, ctrl, shift)).flatten() {
            return done;
        }
        if let Some(done) = self.sound.on.then(|| self.sound_key(key)).flatten() {
            return done;
        }
        match key {
            // Tab, mit Strg von einer Seite zur nächsten
            9 if ctrl => {
                let at = self.page.tab() + if shift { self.pages() - 1 } else { 1 };
                self.act(Act::Tab(Page::TABS[at % self.pages()]));
            }
            9 => {
                let stops = self.stops();
                if stops.is_empty() {
                    return true;
                }
                let at = self.focus.and_then(|focus| stops.iter().position(|&act| act == focus));
                // Die Seitenfläche geht unten oder oben noch weiter.
                let far = self.panel.goal();
                if self.has_panel() && at == Some(if shift { 0 } else { stops.len() - 1 }) && far != if shift { 0 } else { self.panel_most } {
                    self.slide_panel(if shift { -240 } else { 240 });
                    return true;
                }
                let next = match at {
                    Some(at) if shift => (at + stops.len() - 1) % stops.len(),
                    Some(at) => (at + 1) % stops.len(),
                    None if shift => stops.len() - 1,
                    None => 0,
                };
                self.focus = Some(stops[next]);
            }
            0x31..=0x36 if ctrl && (key as usize - 0x31) < self.pages() => self.act(Act::Tab(Page::TABS[key as usize - 0x31])),
            0x1b if self.tones.goal() > 0 => self.act(Act::ShutTones),
            0x1b if self.book.menu.is_some() => self.book.menu = None,
            0x1b if self.settings.goal() + self.search.goal() + self.book.what.goal() + self.book.give.goal() > 0 => self.act(Act::Shut),
            0x1b if self.card.goal() > 0 => Self::open(&mut self.card, false, self.tick),
            0x1b if self.page == Page::New && !self.clock.timers.is_empty() => self.act(Act::Back),
            0x26 | 0x28 if matches!(self.focus, Some(Act::Hour | Act::Minute)) => {
                let hour = self.focus == Some(Act::Hour);
                self.set_part(hour, self.part(hour) + if key == 0x26 { 1 } else { -1 });
            }
            0x26 | 0x28 if matches!(self.focus, Some(Act::Wheel(_))) => if let Some(Act::Wheel(at)) = self.focus {
                self.turn_wheel(at, if key == 0x26 { -1 } else { 1 });
            },
            0x25 | 0x27 if self.page == Page::Times => if key == 0x25 || !self.shows_today() {
                self.act(Act::Step(key == 0x27));
            },
            0x25 | 0x27 if self.page == Page::World => self.next_zone(if key == 0x27 { 1 } else { -1 }),
            0xd | 0x20 => match (self.focus, self.page) {
                (Some(act), _) => self.act(act),
                (None, Page::Timer) => self.act(Act::Toggle),
                (None, Page::New) => self.act(Act::Go),
                (None, Page::Focus) => self.act(Act::Work),
                (None, Page::Watch) if key == 0x20 => self.act(Act::Run),
                (None, Page::Watch) => self.act(Act::Lap),
                _ => return false,
            },
            _ => return false,
        }
        true
    }

    /// Bringt Ringe und Himmel ein Stück näher an ihr Ziel. Ein Mal vor jedem Bild
    pub(crate) fn step(&mut self) {
        let gone = self.tick.saturating_sub(self.drawn).min(500) as i64;
        self.drawn = self.tick;
        let mut rings = Vec::new();
        for timer in &self.clock.timers {
            let (left, goal) = (timer.left(self.now) as i64, ring_part(timer, self.now));
            // Was es schon gab, geht mit Schwung hin. Beim Öffnen steht es gleich da.
            let mut part = self.rings.iter().find(|ring| ring.0 == timer.id).map_or(if self.shown { 0 } else { goal }, |ring| ring.1);
            part = toward(part, goal, gone * 6);
            if left < 2500 {
                part = part.min(goal);
            }
            rings.push((timer.id, part));
        }
        self.rings = rings;
        let goal = focus_part(&self.clock, self.now);
        self.focus_ring = if self.shown { toward(self.focus_ring, goal, gone * 6) } else { goal };
        let running = self.clock.timers.iter().any(|timer| timer.is_over());
        self.over = if running { self.over.or(Some(self.tick)) } else { None };
        let wanted = self.wanted_hour();
        self.hour = toward(self.hour, wanted, gone * 4);
    }
    /// So viele Millisekunden ist das Bild noch richtig.
    pub fn next(&self) -> u32 {
        let glides = [&self.tab, &self.slide, &self.card, &self.search, &self.settings, &self.panel, &self.tones, &self.share, &self.fade, &self.book.what, &self.book.give, &self.care.scroll];
        let rings = self.page == Page::Timer && self.clock.timers.iter().any(|timer| {
            let ring = self.rings.iter().find(|ring| ring.0 == timer.id).map_or(0, |ring| ring.1);
            (ring - ring_part(timer, self.now)).abs() > 40
        });
        let rings = rings || self.page == Page::Focus && (self.focus_ring - focus_part(&self.clock, self.now)).abs() > 40;
        if glides.iter().any(|glide| glide.moves(self.tick)) || rings || self.page == Page::Timer && self.over.is_some() || self.page == Page::Alarm && self.hour != self.wanted_hour() {
            return 16;
        }
        if self.care.on {
            let focus = self.care.page == 2 && self.clock.focus.is_running();
            return if self.care.breath.is_some() { 16 } else if self.typing.is_some() { 265 } else if focus { 250 } else { 1000 };
        }
        if self.sound.on {
            return if self.sound.records() { 33 } else if self.sound.moves() { 16 } else { 1000 };
        }
        if self.page == Page::Watch && self.clock.watch.since.is_some() {
            return 33;
        }
        let mut wait = if self.typing.is_some() { 530 - ((self.tick - self.typed.min(self.tick)) % 530) as u32 } else { 1000 };
        if self.page == Page::Timer {
            // Genau dann, wenn die nächste Sekunde um ist
            for timer in self.clock.timers.iter().filter(|timer| timer.is_running()) {
                wait = wait.min((timer.left(self.now) % SECOND) as u32 + 1);
            }
        }
        if self.page == Page::Focus && self.clock.focus.is_running() {
            wait = wait.min((self.clock.focus.left(self.now) % SECOND) as u32 + 1);
        }
        wait.max(10)
    }
    /// Soll die Schreibmarke gerade zu sehen sein?
    pub fn blinks(&self) -> bool {
        self.active && (self.tick - self.typed.min(self.tick)) / 530 % 2 == 0
    }
    /// Zeit dort, in Minuten seit Mitternacht hier, vor oder nach ihr ist gestern oder morgen
    pub fn minute_at(&self, minutes: i32) -> i64 {
        (self.wall % DAY / 60) as i64 + i64::from(minutes - self.minutes(self.home))
    }
}
/// Nähert sich, am Anfang schnell. `speed` sind Tausendstel der Zeit, in der es fast da ist.
fn toward(from: i64, to: i64, speed: i64) -> i64 {
    // 1 - e^(-x), für kleine Schritte und genau genug
    let x = speed * 4096 / 1000;
    let part = 4096 * x / (4096 + x + x * x / 8192);
    let next = from + (to - from) * part.clamp(0, 4096) / 4096;
    if (to - next).abs() <= 3 || (next == from) { to } else { next }
}
/// So voll ist der Ring. Er bleibt bis zur letzten Sekunde sichtbar und ist erst genau bei null weg.
fn ring_part(timer: &Timer, now: u64) -> i64 {
    let (left, total) = (timer.left(now) as i64, timer.total.max(1) as i64);
    let part = (left * grafik::TURN / total).min(grafik::TURN);
    part + (grafik::TURN - part) * 6 / 100 * left.min(2500) / 2500
}
fn focus_part(clock: &Clock, now: u64) -> i64 {
    (clock.focus.left(now) as i64 * grafik::TURN / clock.focus.total().max(1) as i64).min(grafik::TURN)
}
fn alarm_order(alarm: &Alarm) -> String {
    format!("wecker\t{}\t{}\t{}\t{}\t{}", alarm.id, alarm.minute, alarm.days, alarm.sound, alarm.name)
}
/// Die Runden als Tabelle, mit der, die gerade läuft
fn laps(watch: &Stopwatch, now: u64) -> Sheet<'static> {
    let head = ["Runde", "Zeit", "Gesamt"].map(|word| Cell::Text(word.into())).to_vec();
    let (mut rows, mut sum) = (alloc::vec![head], 0);
    let last = watch.lap(now);
    for (at, &lap) in watch.laps.iter().chain((last > 0).then_some(&last)).enumerate() {
        sum += lap;
        rows.push(alloc::vec![Cell::Number(at as u64 + 1), Cell::Time(lap), Cell::Time(sum)]);
    }
    Sheet { name: "Runden", rows }
}
const _: () = assert!(WIDTH > HEIGHT);
