// SPDX-License-Identifier: GPL-2.0-or-later
//! Was der Player weiß und was ein Klick oder eine Taste bewirkt. Dateien und Ton kennt er nicht: Aufträge legt er in `jobs`, und was
//! klingen soll, sagt `want`.
use crate::{art::Art, ear::Ear, sight::{Ground, Middle, Paint, Style, Wish, STYLES}, tune::TONES};
use alloc::{collections::BTreeMap, format, rc::Rc, string::{String, ToString}, vec, vec::Vec};
use blatt::{base::{Acts, Base}, menu::Pressed, Entry, Item, Menu};
use grafik::Rect;
use tonleser::Tags;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    pub path: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub genre: String,
    pub year: String,
    pub number: u32,
    pub seconds: f64,
    /// Wann die Datei geändert wurde
    pub stamp: u64,
}
pub type Song = Rc<Track>;
impl Track {
    pub fn new(path: &str, tags: &Tags, seconds: f64, stamp: u64) -> Track {
        let name = path.rsplit(['\\', '/']).next().unwrap_or(path);
        let stem = name.rsplit_once('.').map_or(name, |parts| parts.0);
        let title = if tags.title.trim().is_empty() { stem } else { tags.title.trim() };
        Track { path: path.into(), title: title.into(), artist: tags.artist.trim().into(), album: tags.album.trim().into(), genre: tags.genre.trim().into(),
            year: tags.year.chars().take(4).collect(), number: tags.track, seconds, stamp }
    }
    /// Ein Album ist ein Name in einem Ordner. Ohne Album hat jedes Lied sein eigenes Bild.
    pub fn key(&self) -> String {
        if self.album.is_empty() { self.path.clone() } else { format!("{}\n{}", self.path.rsplit_once(['\\', '/']).map_or("", |parts| parts.0), self.album) }
    }
    pub fn by(&self) -> &str {
        if self.artist.is_empty() { "Unbekannt" } else { &self.artist }
    }
    /// Für die Mediathek auf dem Datenträger, eine Zeile
    pub fn line(&self) -> String {
        let clean = |text: &str| text.replace(['\t', '\r', '\n'], " ");
        format!("{}\t{}\t{}\t{}\t{}\t{}\t{}\t{:.2}\t{}", clean(&self.path), clean(&self.title), clean(&self.artist), clean(&self.album), clean(&self.genre), clean(&self.year), self.number, self.seconds, self.stamp)
    }
    pub fn read(line: &str) -> Option<Track> {
        let parts: Vec<&str> = line.split('\t').collect();
        let [path, title, artist, album, genre, year, number, seconds, stamp] = *parts.as_slice() else { return None };
        Some(Track { path: path.into(), title: title.into(), artist: artist.into(), album: album.into(), genre: genre.into(), year: year.into(), number: number.parse().ok()?, seconds: seconds.parse().ok()?, stamp: stamp.parse().ok()? })
    }
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Repeat {
    Off,
    All,
    One,
}
#[derive(Clone, PartialEq, Debug)]
pub enum Page {
    Stage,
    Home,
    Songs,
    Albums,
    Artists,
    Lists,
    Recent,
    /// Ein Album: sein Schlüssel und sein Name
    Album(String, String),
    Artist(String),
    List(usize),
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Side {
    Flow,
    Look,
    Tone,
    Words,
    Queue,
    Marks,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sort {
    Title,
    Artist,
    Album,
    New,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Slider {
    Volume,
    Time,
    Speed,
    Strong,
    Soft,
    Glow,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Switch {
    Pulse,
    Title,
    Calm,
    Every,
    Even,
}
/// Wann von selbst Schluss ist
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sleep {
    Off,
    /// Zeitpunkt in Millisekunden und die gewählten Minuten
    At(u64, u32),
    Song,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act {
    Minimize,
    Maximize,
    Close,
    Menu,
    Go(u8),
    Pin(usize),
    Back,
    ToLibrary,
    ToAlbum,
    Stage,
    Play,
    Previous,
    Next,
    Mute,
    Slide(Slider),
    Side(Side),
    CloseSide,
    Whole,
    Shuffle,
    Repeat,
    Style(usize),
    Middle(Middle),
    Paint(Paint),
    Ground(Ground),
    Switch(Switch),
    Tone(usize),
    Sleep(u32),
    SleepSong,
    PartFrom,
    PartTo,
    PartOff,
    Mark,
    MarkRow(usize),
    MarkGone(usize),
    /// Zeile in der Warteschlange
    Queued(usize),
    QueuedGone(usize),
    ClearQueue,
    /// Zeile und Kachel auf der Seite
    Row(usize),
    More(usize),
    Tile(usize),
    TilePlay(usize),
    PlayAll,
    MixAll,
    Search,
    Name,
    NewList,
    DropList,
    SortMenu,
    Sort(Sort),
    OpenFile,
    OpenFolder,
    AddFolder,
    KeepQueue,
    About,
    Keys,
    CloseCard,
    /// Nur eine Fläche, die Klicks abfängt
    Nothing,
    // Zu dem Lied, auf dem das Menü liegt
    SongPlay,
    SongNext,
    SongLast,
    SongAlbum,
    SongArtist,
    SongGone,
    SongTo(usize),
    SongToNew,
}
impl Acts for Act {
    const MINIMIZE: Self = Act::Minimize;
    const MAXIMIZE: Self = Act::Maximize;
    const CLOSE: Self = Act::Close;
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Logo,
    Back,
}
/// Was das Fenster erledigen soll
#[derive(Clone, PartialEq, Debug)]
pub enum Job {
    Seek(f64),
    /// Das aktuelle Lied: alle Angaben, Bild, Text und Wellenform
    Look(String),
    /// Kleines Bild für einen Schlüssel aus dieser Datei
    Cover(String, String),
    OpenFile,
    OpenFolder,
    /// Gehört ab jetzt zur Mediathek.
    AddFolder,
    Pick(Kind),
    Picture(Kind, String),
    Save,
}
#[derive(Clone)]
pub struct Queued {
    pub id: u32,
    pub song: Song,
}
/// Was gerade klingen soll. Der Ton richtet sich danach.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Want {
    pub now: Option<(u32, String)>,
    /// Danach geht es ohne Pause damit weiter.
    pub next: Option<(u32, String)>,
    /// Hier fängt `now` an, in Sekunden.
    pub from: f64,
    pub playing: bool,
    pub loud: f32,
    pub tone: usize,
    pub speed: f32,
}
pub struct Tile {
    pub title: String,
    pub under: String,
    pub cover: Song,
    pub page: Page,
    pub songs: Vec<Song>,
}
pub struct Card {
    pub title: String,
    pub lines: Vec<(String, String)>,
}
pub struct Cover {
    pub art: Rc<Art>,
    pub real: bool,
}
/// Wie lange die Bedienung im Vollbild ohne Maus stehen bleibt, und wie lange eine kurze Angabe
const LINGER: u64 = 2600;
const NOTE: u64 = 1200;
/// Ein zweiter Klick in dieser Zeit meint das ganze Bild, erst danach hält der erste an.
const DOUBLE: u64 = 230;
const RECENT: usize = 60;
pub const FORMATS: [&str; 6] = ["mp3", "flac", "wav", "ogg", "opus", "oga"];

pub struct State {
    pub base: Base<Act>,
    pub library: Vec<Song>,
    /// Ordner, die außer „Musik“ zur Mediathek gehören
    pub folders: Vec<String>,
    pub scanning: bool,
    pub queue: Vec<Queued>,
    pub at: Option<usize>,
    newest: u32,
    /// Das Lied, das zuletzt angefangen hat
    begun: u32,
    pub playing: bool,
    /// Stelle und Länge in Sekunden
    pub place: f64,
    pub length: f64,
    from: f64,
    pub shuffle: bool,
    pub repeat: Repeat,
    pub volume: i32,
    pub mute: bool,
    pub tone: usize,
    /// In Prozent
    pub speed: i32,
    /// Alle Lieder gleich laut, wenn in der Datei steht, wie laut sie ist
    pub even: bool,
    pub gain: f32,
    pub sleep: Sleep,
    pub part: (Option<f64>, Option<f64>),
    pub marks: Vec<(String, f64)>,
    pub lists: Vec<(String, Vec<String>)>,
    pub recent: Vec<String>,
    pub side: Option<Side>,
    pub side_scroll: i32,
    pub side_most: i32,
    pub page: Page,
    history: Vec<(Page, i32)>,
    pub scroll: i32,
    pub scroll_most: i32,
    pub sort: Sort,
    pub songs: Vec<Song>,
    pub tiles: Vec<Tile>,
    pub search: Entry,
    pub name: Entry,
    pub focus: Option<Act>,
    pub chosen: Option<Song>,
    pub every: bool,
    pub wish: Wish,
    pub own: BTreeMap<String, Wish>,
    pub paths: [String; 2],
    pub pictures: [Option<Art>; 2],
    pub art: Rc<Art>,
    pub covers: BTreeMap<String, Cover>,
    pub wave: Vec<u8>,
    pub words: Vec<(Option<f64>, String)>,
    /// Die Zeile, zu der die Spalte zuletzt gerollt ist
    pub lined: Option<usize>,
    pub ear: Ear,
    /// Für die kleinen Bilder zum Auswählen, sie stehen still.
    pub still: Ear,
    /// Läuft nur mit der Musik, für die Bilder
    pub clock: u64,
    pub card: Option<Card>,
    pub note: Option<(String, u64)>,
    pub whole: bool,
    moved: u64,
    pub pointer: (i32, i32),
    waiting: Option<u64>,
    last_click: u64,
    pub drag: Option<Slider>,
    /// Dorthin springt es beim Loslassen.
    pub aim: Option<f64>,
    pub jobs: Vec<Job>,
    /// Mehr als Bild und Zeit hat sich geändert.
    pub dirty: bool,
    /// Was zuletzt alles gezeichnet wurde
    pub drawn: (i32, i32, i32, Option<u32>, bool, bool),
    /// So lange dauert ein Bild in Millisekunden.
    pub cost: u32,
    pub stage: Rect,
    pub time_bar: Rect,
}
pub fn time(seconds: f64) -> String {
    let all = seconds.clamp(0.0, 359_999.0) as u64;
    if all >= 3600 { format!("{}:{:02}:{:02}", all / 3600, all / 60 % 60, all % 60) } else { format!("{}:{:02}", all / 60, all % 60) }
}
pub fn count(songs: usize) -> String {
    if songs == 1 { "1 Lied".into() } else { format!("{songs} Lieder") }
}
/// Groß- und Kleinschreibung ist beim Ordnen egal, „Ä“ steht bei „A“.
fn order(text: &str) -> String {
    text.chars().flat_map(char::to_lowercase).map(|c| match c { 'ä' => 'a', 'ö' => 'o', 'ü' => 'u', 'ß' => 's', c => c }).collect()
}
/// Liedtext mit oder ohne Zeitmarken: `[01:23.45]Zeile`
pub fn words(text: &str) -> Vec<(Option<f64>, String)> {
    let mut out: Vec<(Option<f64>, String)> = Vec::new();
    for line in text.lines() {
        let (mut rest, mut times) = (line.trim(), Vec::new());
        while let Some((mark, after)) = rest.strip_prefix('[').and_then(|rest| rest.split_once(']')) {
            let Some((minutes, seconds)) = mark.split_once(':').and_then(|(a, b)| Some((a.parse::<u32>().ok()?, b.replace(':', ".").parse::<f64>().ok()?))) else {
                // Angaben wie [ar:…] gehören nicht zum Text.
                if mark.contains(':') { rest = ""; times.push(-1.0) }
                break;
            };
            times.push(f64::from(minutes) * 60.0 + seconds);
            rest = after.trim();
        }
        match times.as_slice() {
            [] => out.push((None, rest.into())),
            times => out.extend(times.iter().filter(|&&time| time >= 0.0).map(|&time| (Some(time), rest.to_string()))),
        }
    }
    if out.iter().any(|line| line.0.is_some()) {
        out.retain(|line| line.0.is_some());
        out.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(core::cmp::Ordering::Equal));
    }
    while out.last().is_some_and(|line| line.1.is_empty()) {
        out.pop();
    }
    out
}
impl Default for State {
    fn default() -> Self {
        State { base: Base::default(), library: vec![], folders: vec![], scanning: false, queue: vec![], at: None, newest: 0, begun: 0, playing: false, place: 0.0, length: 0.0, from: 0.0, shuffle: false, repeat: Repeat::Off, volume: 70,
            mute: false, tone: 0, speed: 100, even: true, gain: 0.0, sleep: Sleep::Off, part: (None, None), marks: vec![], lists: vec![], recent: vec![], side: None, side_scroll: 0, side_most: 0, page: Page::Stage,
            history: vec![], scroll: 0, scroll_most: 0, sort: Sort::Title, songs: vec![], tiles: vec![], search: Entry::default(), name: Entry::default(), focus: None, chosen: None, every: true, wish: Wish::default(),
            own: BTreeMap::new(), paths: Default::default(), pictures: [None, None], art: Rc::new(Art::made("NyuOS", 256)), covers: BTreeMap::new(), wave: vec![], words: vec![], lined: None, ear: Ear::default(), still: Ear::still(), clock: 0, card: None,
            note: None, whole: false, moved: 0, pointer: (0, 0), waiting: None, last_click: 0, drag: None, aim: None, jobs: vec![], dirty: true, drawn: Default::default(), cost: 0,
            stage: Rect::default(), time_bar: Rect::default() }
    }
}
impl State {
    pub fn now(&self) -> Option<&Song> {
        self.at.and_then(|at| self.queue.get(at)).map(|item| &item.song)
    }
    pub fn wish(&self) -> &Wish {
        self.now().and_then(|song| self.own.get(&song.path)).unwrap_or(&self.wish)
    }
    fn wish_mut(&mut self) -> &mut Wish {
        match self.at.map(|at| self.queue[at].song.path.clone()) {
            Some(path) if !self.every => self.own.entry(path).or_insert(self.wish),
            _ => &mut self.wish,
        }
    }
    pub fn want(&self) -> Want {
        let name = |at: usize| (self.queue[at].id, self.queue[at].song.path.clone());
        let slider = if self.mute { 0.0 } else { self.volume as f32 / 100.0 };
        let gain = if self.even { tonleser::math::exp(f64::from(self.gain.clamp(-20.0, 6.0)) * 0.115_129) as f32 } else { 1.0 };
        let next = if self.sleep == Sleep::Song || self.part.1.is_some() { None } else { self.following(false).map(name) };
        Want { now: self.at.map(name), next, from: self.from, playing: self.playing, loud: crate::tune::loudness(slider) * gain, tone: self.tone, speed: self.speed as f32 / 100.0 }
    }
    /// Was nach dem aktuellen Lied kommt. `pressed`: Jemand hat „Weiter“ gedrückt, dann wiederholt es kein einzelnes Lied.
    fn following(&self, pressed: bool) -> Option<usize> {
        let at = self.at?;
        match self.repeat {
            Repeat::One if !pressed => Some(at),
            _ if at + 1 < self.queue.len() => Some(at + 1),
            Repeat::Off => None,
            _ => Some(0),
        }
    }
    fn add(&mut self, song: Song) -> Queued {
        self.newest += 1;
        Queued { id: self.newest, song }
    }
    /// Spielt diese Lieder ab `first`, die alte Warteschlange ist weg.
    pub fn play(&mut self, songs: &[Song], first: usize) {
        if songs.is_empty() {
            return;
        }
        self.queue = songs.iter().map(|song| self.add(song.clone())).collect();
        self.start(first.min(songs.len() - 1), 0.0, true);
        if self.shuffle {
            // Das gewählte zuerst, der Rest gemischt
            self.queue.swap(0, first.min(songs.len() - 1));
            self.at = Some(0);
            self.mix();
        }
    }
    fn start(&mut self, at: usize, from: f64, playing: bool) {
        let song = self.queue[at].song.clone();
        // Dasselbe noch einmal: Der Ton merkte sonst nicht, dass es von vorn losgeht.
        if self.at.is_some_and(|now| now == at) && self.queue[at].id == self.begun {
            self.jobs.push(Job::Seek(from));
        }
        self.begun = self.queue[at].id;
        (self.at, self.place, self.from, self.length, self.playing) = (Some(at), from, from, song.seconds, playing);
        (self.part, self.aim, self.gain) = ((None, None), None, 0.0);
        (self.wave, self.words, self.lined) = (vec![], vec![], None);
        self.art = Rc::new(Art::made(&if song.album.is_empty() { song.title.clone() } else { song.album.clone() }, 512));
        self.jobs.push(Job::Look(song.path.clone()));
        self.recent.retain(|path| *path != song.path);
        self.recent.insert(0, song.path.clone());
        self.recent.truncate(RECENT);
        if self.page == Page::Recent || self.page == Page::Home {
            self.refresh();
        }
        self.dirty = true;
    }
    fn mix(&mut self) {
        let Some(from) = self.at.map(|at| at + 1) else { return };
        let mut seed = self.base.tick.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ u64::from(self.newest) << 32 | 1;
        for at in (from + 1..self.queue.len()).rev() {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            self.queue.swap(at, from + (seed >> 16) as usize % (at + 1 - from));
        }
    }
    fn unmix(&mut self) {
        let now = self.at.map(|at| self.queue[at].id);
        self.queue.sort_by_key(|item| item.id);
        self.at = now.and_then(|id| self.queue.iter().position(|item| item.id == id));
    }
    /// Kommt von außen dazu, etwa aus „Dateien“ gezogen.
    pub fn append(&mut self, songs: Vec<Song>, play: bool) {
        let (first, count) = (self.queue.len(), songs.len());
        for song in songs {
            let item = self.add(song);
            self.queue.push(item);
        }
        if count > 0 && (play || self.at.is_none()) {
            self.start(first, 0.0, true);
        } else if count > 0 {
            self.say(format!("{} in der Warteschlange", self::count(count)));
        }
        self.dirty = true;
    }
    pub fn seek(&mut self, to: f64) {
        if self.at.is_some() {
            let most = if self.length > 0.0 { self.length } else { f64::MAX };
            self.place = to.clamp(0.0, most);
            self.jobs.push(Job::Seek(self.place));
        }
    }
    pub fn next(&mut self) {
        match self.following(true) {
            Some(at) => self.start(at, 0.0, true),
            None => self.stop(),
        }
    }
    fn stop(&mut self) {
        self.playing = false;
        self.seek(0.0);
        self.dirty = true;
    }
    pub fn previous(&mut self) {
        match self.at {
            // Mitten im Lied geht es erst an den Anfang.
            Some(at) if self.place > 4.0 || at == 0 => _ = (self.seek(0.0), at),
            Some(at) => self.start(at - 1, 0.0, true),
            None => {}
        }
    }
    fn toggle(&mut self) {
        if self.at.is_some() {
            self.playing = !self.playing;
        } else if !self.queue.is_empty() {
            self.start(0, 0.0, true);
        } else if !self.library.is_empty() {
            let mut all = self.library.clone();
            self.arrange(&mut all);
            self.play(&all, 0);
        } else {
            self.jobs.push(Job::OpenFile);
        }
        self.dirty = true;
    }
    /// Der Ton meldet, wo er ist. `id` kann schon das nächste Lied sein.
    pub fn heard(&mut self, id: u32, place: f64, length: f64, ended: bool) {
        let Some(at) = self.at else { return };
        if self.queue[at].id != id {
            // Er ist von selbst weitergegangen. Ein älteres zählt nicht mehr.
            if self.following(false).is_some_and(|next| self.queue[next].id == id) {
                let next = self.following(false).unwrap_or(at);
                self.start(next, 0.0, self.playing);
            } else {
                return;
            }
        }
        if length > 0.0 {
            self.length = length;
        }
        let line = self.line();
        if self.drag != Some(Slider::Time) {
            self.place = place;
        }
        self.dirty |= self.side == Some(Side::Words) && line != self.line();
        if let (Some(from), Some(to)) = self.part {
            if self.playing && (place >= to || ended) {
                self.seek(from);
                return;
            }
        }
        if ended && self.playing {
            match self.following(false).filter(|_| self.sleep != Sleep::Song) {
                Some(next) => self.start(next, 0.0, true),
                None => {
                    self.sleep = Sleep::Off;
                    self.stop();
                }
            }
        }
    }
    /// Das Lied ließ sich nicht öffnen.
    pub fn failed(&mut self, id: u32) {
        let Some(at) = self.at.filter(|&at| self.queue[at].id == id) else { return };
        self.say(format!("„{}“ geht nicht", self.queue[at].song.title));
        self.queue.remove(at);
        self.at = None;
        if self.queue.is_empty() {
            (self.playing, self.place, self.length) = (false, 0.0, 0.0);
        } else if at < self.queue.len() {
            self.start(at, 0.0, self.playing);
        } else {
            self.start(at - 1, 0.0, false);
        }
        self.dirty = true;
    }
    /// Alles, was erst beim genauen Lesen der Datei herauskam
    pub fn details(&mut self, track: Track, text: &str, gain: f32, art: Option<Art>) {
        let song = Rc::new(track);
        if let Some(old) = self.library.iter_mut().find(|old| old.path == song.path) {
            *old = song.clone();
        }
        self.queue.iter_mut().filter(|item| item.song.path == song.path).for_each(|item| item.song = song.clone());
        if self.now().is_some_and(|now| now.path == song.path) {
            (self.words, self.gain) = (words(text), gain);
            if song.seconds > 0.0 {
                self.length = song.seconds;
            }
            self.art = art.map_or_else(|| Rc::new(Art::made(&if song.album.is_empty() { song.title.clone() } else { song.album.clone() }, 512)), Rc::new);
        }
        self.dirty = true;
    }
    /// Es kam kein Bild dazu, dann eben ohne.
    pub fn unpicked(&mut self, kind: Kind) {
        if self.pictures[kind as usize].is_none() {
            let wish = self.wish_mut();
            match kind {
                Kind::Logo => wish.middle = Middle::Cover,
                Kind::Back => wish.ground = Ground::Color,
            }
            self.dirty = true;
        }
    }
    pub fn set_wave(&mut self, path: &str, wave: Vec<u8>) {
        if self.now().is_some_and(|now| now.path == path) {
            self.wave = wave;
        }
    }
    pub fn set_library(&mut self, tracks: Vec<Track>, done: bool) {
        self.library = tracks.into_iter().map(Rc::new).collect();
        self.scanning = !done;
        self.refresh();
    }
    pub fn set_cover(&mut self, key: String, art: Option<Art>) {
        if let Some(art) = art {
            self.covers.insert(key, Cover { art: Rc::new(art), real: true });
            self.dirty = true;
        }
    }
    /// Das kleine Bild zu einem Lied. Fehlt es noch, gibt es bis dahin eins aus dem Namen.
    pub fn cover(&mut self, song: &Song) -> Rc<Art> {
        let key = song.key();
        if let Some(cover) = self.covers.get(&key) {
            return cover.art.clone();
        }
        // Mehr passt nie zugleich ins Fenster.
        if self.covers.len() > 400 {
            self.covers.clear();
        }
        let art = Rc::new(Art::made(if song.album.is_empty() { &song.title } else { &song.album }, 192));
        self.jobs.push(Job::Cover(key.clone(), song.path.clone()));
        self.covers.insert(key, Cover { art: art.clone(), real: false });
        art
    }
    pub fn say(&mut self, text: String) {
        self.note = Some((text, self.base.tick));
        self.dirty = true;
    }
    fn find(&self, path: &str) -> Song {
        self.library.iter().find(|song| song.path == path).cloned().unwrap_or_else(|| Rc::new(Track::new(path, &Tags::default(), 0.0, 0)))
    }
    fn arrange(&self, songs: &mut [Song]) {
        match self.sort {
            Sort::Title => songs.sort_by_cached_key(|song| order(&song.title)),
            Sort::Artist => songs.sort_by_cached_key(|song| (song.artist.is_empty(), order(&song.artist), order(&song.album), song.number, order(&song.title))),
            Sort::Album => songs.sort_by_cached_key(|song| (song.album.is_empty(), order(&song.album), song.number, order(&song.title))),
            Sort::New => songs.sort_by_key(|song| core::cmp::Reverse(song.stamp)),
        }
    }
    fn albums(&self, of: &[Song]) -> Vec<Tile> {
        let mut all: BTreeMap<(String, String), Vec<Song>> = BTreeMap::new();
        for song in of.iter().filter(|song| !song.album.is_empty()) {
            all.entry((order(&song.album), song.key())).or_default().push(song.clone());
        }
        all.into_iter().map(|((_, key), mut songs)| {
            songs.sort_by_cached_key(|song| (song.number, order(&song.title)));
            let one = songs.iter().all(|song| song.artist == songs[0].artist);
            Tile { title: songs[0].album.clone(), under: if one { songs[0].by().into() } else { "Verschiedene".into() }, cover: songs[0].clone(), page: Page::Album(key, songs[0].album.clone()), songs }
        }).collect()
    }
    /// Stellt zusammen, was auf der Seite steht.
    pub fn refresh(&mut self) {
        self.dirty = true;
        (self.songs, self.tiles) = (vec![], vec![]);
        let wanted = order(self.search.text.trim());
        let mut fits: Vec<Song> = self.library.iter().filter(|song| wanted.split(' ').all(|word| order(&song.title).contains(word) || order(&song.artist).contains(word) || order(&song.album).contains(word))).cloned().collect();
        let recent = |own: &Self| -> Vec<Song> { own.recent.iter().map(|path| own.find(path)).collect() };
        match self.page.clone() {
            Page::Stage => {}
            _ if !wanted.is_empty() => {
                self.arrange(&mut fits);
                self.songs = fits;
            }
            Page::Songs => {
                self.arrange(&mut fits);
                self.songs = fits;
            }
            Page::Home => {
                self.songs = recent(self).into_iter().take(6).collect();
                fits.sort_by_key(|song| core::cmp::Reverse(song.stamp));
                let mut tiles = self.albums(&fits[..fits.len().min(200)]);
                tiles.sort_by_key(|tile| core::cmp::Reverse(tile.songs.iter().map(|song| song.stamp).max()));
                tiles.truncate(12);
                self.tiles = tiles;
            }
            Page::Albums => self.tiles = self.albums(&fits),
            Page::Artists => {
                let mut all: BTreeMap<String, Vec<Song>> = BTreeMap::new();
                fits.iter().filter(|song| !song.artist.is_empty()).for_each(|song| all.entry(order(&song.artist)).or_default().push(song.clone()));
                self.tiles = all.into_values().map(|songs| Tile { title: songs[0].artist.clone(), under: count(songs.len()), cover: songs[0].clone(), page: Page::Artist(songs[0].artist.clone()), songs }).collect();
            }
            Page::Lists => self.tiles = self.lists.iter().enumerate().map(|(at, (name, paths))| {
                let songs: Vec<Song> = paths.iter().map(|path| self.find(path)).collect();
                Tile { title: name.clone(), under: count(songs.len()), cover: songs.first().cloned().unwrap_or_else(|| Rc::new(Track { path: name.clone(), title: name.clone(), ..Track::default() })), page: Page::List(at), songs }
            }).collect(),
            Page::Recent => self.songs = recent(self),
            Page::Album(key, _) => {
                fits.retain(|song| song.key() == key);
                fits.sort_by_cached_key(|song| (song.number, order(&song.title)));
                self.songs = fits;
            }
            Page::Artist(name) => {
                fits.retain(|song| order(&song.artist) == order(&name));
                fits.sort_by_cached_key(|song| (order(&song.album), song.number, order(&song.title)));
                self.tiles = self.albums(&fits);
                self.songs = fits;
            }
            Page::List(at) => self.songs = self.lists.get(at).map_or(vec![], |list| list.1.iter().map(|path| self.find(path)).collect()),
        }
    }
    pub fn go(&mut self, page: Page) {
        if page == self.page {
            return;
        }
        self.name_done();
        self.history.push((self.page.clone(), self.scroll));
        self.show(page, 0);
    }
    fn show(&mut self, page: Page, scroll: i32) {
        if let Page::List(at) = page {
            self.name = Entry::new(self.lists.get(at).map_or("", |list| &list.0));
        }
        (self.page, self.scroll, self.focus) = (page, scroll, None);
        self.search = Entry::default();
        self.refresh();
    }
    /// Zur zuletzt gesehenen Seite
    pub fn back(&mut self) {
        self.name_done();
        let (page, scroll) = self.history.pop().unwrap_or((Page::Stage, 0));
        // Eine gelöschte Liste gibt es nicht mehr.
        if matches!(page, Page::List(at) if at >= self.lists.len()) { self.back() } else { self.show(page, scroll) }
    }
    fn name_done(&mut self) {
        if let (Page::List(at), Some(Act::Name)) = (&self.page, self.focus) {
            let name = self.name.text.trim();
            if !name.is_empty() && self.lists.len() > *at {
                self.lists[*at].0 = name.into();
                self.jobs.push(Job::Save);
            }
        }
    }
    fn new_list(&mut self, songs: Vec<String>) {
        let free = (1..).map(|at| if at == 1 { "Neue Liste".to_string() } else { format!("Neue Liste {at}") }).find(|name| self.lists.iter().all(|list| list.0 != *name));
        self.lists.push((free.unwrap_or_default(), songs));
        self.go(Page::List(self.lists.len() - 1));
        self.focus = Some(Act::Name);
        self.name.all();
        self.jobs.push(Job::Save);
    }
    pub fn slide(&mut self, slider: Slider, x: i32) {
        let Some(area) = self.base.area_of(Act::Slide(slider)) else { return };
        let area = if slider == Slider::Time || slider == Slider::Volume { area } else { area.grown(-8) };
        let part = f64::from(self.base.scale.from(x) - area.left).clamp(0.0, f64::from(area.width())) / f64::from(area.width().max(1));
        let value = (part * 100.0 + 0.5) as i32;
        match slider {
            Slider::Volume => (self.volume, self.mute) = (value, false),
            Slider::Time => self.aim = Some(part * self.length),
            // Die Mitte ist normal, dort rastet es ein.
            Slider::Speed => {
                let speed = if part < 0.5 { 50.0 + 100.0 * part } else { 100.0 + 200.0 * (part - 0.5) } as i32 / 5 * 5;
                self.speed = if (speed - 100).abs() <= 5 { 100 } else { speed };
            }
            Slider::Strong => self.wish_mut().strong = value.max(5),
            Slider::Soft => self.wish_mut().soft = value,
            Slider::Glow => self.wish_mut().glow = value,
        }
        self.dirty = true;
    }
    fn set_volume(&mut self, volume: i32) {
        (self.volume, self.mute) = (volume.clamp(0, 100), false);
        self.say(format!("Lautstärke {} %", self.volume));
    }
    fn set_speed(&mut self, speed: i32) {
        self.speed = speed.clamp(50, 200);
        self.say(format!("Tempo {} %", self.speed));
    }
    fn mark(&mut self) {
        if let Some(path) = self.now().map(|song| song.path.clone()) {
            self.marks.push((path, self.place));
            self.marks.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.partial_cmp(&b.1).unwrap_or(core::cmp::Ordering::Equal)));
            self.jobs.push(Job::Save);
            self.say(format!("Lesezeichen bei {}", time(self.place)));
        }
    }
    /// Die Lesezeichen im aktuellen Lied: Nummer in `marks` und Stelle
    pub fn own_marks(&self) -> Vec<(usize, f64)> {
        self.now().map_or(vec![], |song| self.marks.iter().enumerate().filter(|mark| mark.1.0 == song.path).map(|(at, mark)| (at, mark.1)).collect())
    }
    fn open_menu(&mut self, from: Rect, items: Vec<Item<Act>>) {
        self.base.menu = Some(Menu::new(from, items));
    }
    fn song_menu(&mut self, song: Song, from: Rect) {
        let mut items = vec![Item::new("Abspielen", "", Act::SongPlay), Item::new("Als Nächstes", "", Act::SongNext), Item::new("In die Warteschlange", "", Act::SongLast), Item::line()];
        if !song.album.is_empty() {
            items.push(Item::new("Album zeigen", "", Act::SongAlbum));
        }
        if !song.artist.is_empty() {
            items.push(Item::new("Interpret zeigen", "", Act::SongArtist));
        }
        if items.len() > 4 {
            items.push(Item::line());
        }
        items.extend(self.lists.iter().enumerate().take(8).map(|(at, list)| Item::new(&format!("In „{}“", list.0), "", Act::SongTo(at))));
        items.push(Item::new("In eine neue Liste", "", Act::SongToNew));
        if matches!(self.page, Page::List(_)) {
            items.push(Item::new("Aus dieser Liste nehmen", "", Act::SongGone));
        }
        self.chosen = Some(song);
        self.open_menu(from, items);
    }
    fn part_from(&mut self) {
        let end = self.part.1.filter(|&end| end > self.place + 0.5);
        self.part = (Some(self.place), end);
    }
    pub fn act(&mut self, act: Act) {
        self.dirty = true;
        if !matches!(act, Act::Search | Act::Name) && self.focus.is_some() {
            self.name_done();
            self.focus = None;
        }
        match act {
            Act::Minimize | Act::Maximize | Act::Close | Act::Nothing | Act::Slide(_) => {}
            Act::Menu => {
                let from = self.base.area_of(Act::Menu).unwrap_or_default();
                let mut items = vec![Item::new("Datei öffnen …", "Strg+O", Act::OpenFile), Item::new("Ordner öffnen …", "", Act::OpenFolder), Item::new("Ordner zur Mediathek …", "", Act::AddFolder), Item::line()];
                if !self.queue.is_empty() {
                    items.push(Item::new("Warteschlange als Liste", "", Act::KeepQueue));
                }
                if self.at.is_some() {
                    items.push(Item::new("Angaben zur Datei", "", Act::About));
                }
                items.push(Item::new("Tastenkürzel", "F1", Act::Keys));
                self.open_menu(from, items);
            }
            Act::Go(at) => self.go([Page::Home, Page::Songs, Page::Albums, Page::Artists, Page::Lists, Page::Recent][usize::from(at) % 6].clone()),
            Act::Pin(at) => self.go(Page::List(at)),
            Act::Back => self.back(),
            Act::ToLibrary => if self.page == Page::Stage { self.go(Page::Home) } else { self.go(Page::Stage) },
            Act::ToAlbum => if let Some(song) = self.now().cloned() {
                self.go(if song.album.is_empty() { Page::Songs } else { Page::Album(song.key(), song.album.clone()) });
            },
            Act::Stage => {
                let now = self.base.tick;
                if self.waiting.take().is_some() || now < self.last_click + 2 * DOUBLE {
                    self.whole = !self.whole;
                    self.last_click = 0;
                } else {
                    (self.waiting, self.last_click) = (Some(now + DOUBLE), now);
                }
            }
            Act::Play => self.toggle(),
            Act::Previous => self.previous(),
            Act::Next => self.next(),
            Act::Mute => self.mute = !self.mute,
            Act::Side(side) => {
                let group = |side: Side| matches!(side, Side::Queue | Side::Marks);
                // Derselbe Knopf in der Leiste schließt die Spalte wieder, ein Reiter nicht.
                let tab = self.side.is_some_and(|now| group(now) == group(side) && now != side);
                self.side = if self.side == Some(side) && !tab { None } else { Some(side) };
                self.side_scroll = 0;
                if self.page != Page::Stage {
                    self.go(Page::Stage);
                    self.side = Some(side);
                }
            }
            Act::CloseSide => self.side = None,
            Act::Whole => {
                self.whole = !self.whole;
                if self.whole && self.page != Page::Stage {
                    self.go(Page::Stage);
                }
            }
            Act::Shuffle => {
                self.shuffle = !self.shuffle;
                if self.shuffle { self.mix() } else { self.unmix() }
            }
            Act::Repeat => self.repeat = match self.repeat { Repeat::Off => Repeat::All, Repeat::All => Repeat::One, Repeat::One => Repeat::Off },
            Act::Style(at) => self.wish_mut().style = STYLES[at % STYLES.len()].0,
            Act::Middle(middle) => {
                self.wish_mut().middle = middle;
                if middle == Middle::Own {
                    self.jobs.push(Job::Pick(Kind::Logo));
                }
            }
            Act::Paint(paint) => self.wish_mut().paint = paint,
            Act::Ground(ground) => {
                self.wish_mut().ground = ground;
                if ground == Ground::Picture {
                    self.jobs.push(Job::Pick(Kind::Back));
                }
            }
            Act::Switch(switch) => match switch {
                Switch::Even => self.even = !self.even,
                Switch::Every => {
                    let wish = *self.wish();
                    self.every = !self.every;
                    if self.every {
                        self.wish = wish;
                        if let Some(path) = self.now().map(|song| song.path.clone()) {
                            self.own.remove(&path);
                        }
                    }
                }
                Switch::Pulse => self.wish_mut().pulse ^= true,
                Switch::Title => self.wish_mut().title ^= true,
                Switch::Calm => self.wish_mut().calm ^= true,
            },
            Act::Tone(tone) => self.tone = tone % TONES.len(),
            Act::Sleep(minutes) => self.sleep = if minutes == 0 { Sleep::Off } else { Sleep::At(self.base.tick + u64::from(minutes) * 60_000, minutes) },
            Act::SleepSong => self.sleep = Sleep::Song,
            Act::PartFrom => self.part_from(),
            Act::PartTo => {
                let from = self.part.0.unwrap_or(0.0);
                if self.place > from + 0.5 {
                    self.part = (Some(from), Some(self.place));
                }
            }
            Act::PartOff => self.part = (None, None),
            Act::Mark => self.mark(),
            Act::MarkRow(at) => if let Some(to) = self.marks.get(at).map(|mark| mark.1) {
                self.seek(to);
            },
            Act::MarkGone(at) => if at < self.marks.len() {
                self.marks.remove(at);
                self.jobs.push(Job::Save);
            },
            Act::Queued(at) => if at < self.queue.len() {
                self.start(at, 0.0, true);
            },
            Act::QueuedGone(at) => if at < self.queue.len() && self.at != Some(at) {
                self.queue.remove(at);
                self.at = self.at.map(|now| if now > at { now - 1 } else { now });
            },
            // Was läuft, bleibt.
            Act::ClearQueue => {
                self.queue = self.at.map_or(vec![], |at| vec![self.queue[at].clone()]);
                self.at = self.at.map(|_| 0);
            }
            Act::Row(at) => {
                let songs = self.songs.clone();
                self.play(&songs, at);
            }
            Act::More(at) => if let Some(song) = self.songs.get(at).cloned() {
                let from = self.base.area_of(act).unwrap_or_default();
                self.song_menu(song, from);
            },
            Act::Tile(at) => if let Some(page) = self.tiles.get(at).map(|tile| tile.page.clone()) {
                self.go(page);
            },
            Act::TilePlay(at) => if let Some(songs) = self.tiles.get(at).map(|tile| tile.songs.clone()) {
                self.play(&songs, 0);
            },
            Act::PlayAll => {
                let songs = self.songs.clone();
                self.shuffle = false;
                self.play(&songs, 0);
            }
            Act::MixAll => {
                let songs = self.songs.clone();
                self.shuffle = true;
                let first = self.base.tick as usize % songs.len().max(1);
                self.play(&songs, first);
            }
            Act::Search | Act::Name => self.focus = Some(act),
            Act::NewList => self.new_list(vec![]),
            Act::DropList => if let Page::List(at) = self.page {
                self.focus = None;
                self.lists.remove(at);
                self.history.retain(|page| !matches!(page.0, Page::List(_)));
                self.jobs.push(Job::Save);
                let (page, scroll) = self.history.pop().unwrap_or((Page::Lists, 0));
                self.show(page, scroll);
            },
            Act::SortMenu => {
                let items = [("Titel", Sort::Title), ("Interpret", Sort::Artist), ("Album", Sort::Album), ("Neueste", Sort::New)].map(|(name, sort)| Item::new(name, "", Act::Sort(sort)).checked(sort == self.sort));
                self.open_menu(self.base.area_of(act).unwrap_or_default(), items.into());
            }
            Act::Sort(sort) => {
                self.sort = sort;
                self.refresh();
            }
            Act::OpenFile => self.jobs.push(Job::OpenFile),
            Act::OpenFolder => self.jobs.push(Job::OpenFolder),
            Act::AddFolder => self.jobs.push(Job::AddFolder),
            Act::KeepQueue => self.new_list(self.queue.iter().map(|item| item.song.path.clone()).collect()),
            Act::About => if let Some(song) = self.now().cloned() {
                let mut lines = vec![("Titel", song.title.clone()), ("Interpret", song.artist.clone()), ("Album", song.album.clone()), ("Jahr", song.year.clone()), ("Genre", song.genre.clone()), ("Länge", time(self.length)), ("Datei", song.path.clone())];
                lines.retain(|line| !line.1.is_empty());
                self.card = Some(Card { title: "Angaben zur Datei".into(), lines: lines.into_iter().map(|(name, value)| (name.into(), value)).collect() });
            },
            Act::Keys => self.card = Some(Card { title: "Tastenkürzel".into(), lines: KEYS.iter().map(|&(name, keys)| (name.into(), keys.into())).collect() }),
            Act::CloseCard => self.card = None,
            Act::SongPlay | Act::SongNext | Act::SongLast | Act::SongAlbum | Act::SongArtist | Act::SongGone | Act::SongTo(_) | Act::SongToNew => if let Some(song) = self.chosen.take() {
                self.song(act, song);
            },
        }
    }
    fn song(&mut self, act: Act, song: Song) {
        match act {
            Act::SongPlay => self.play(&[song], 0),
            Act::SongNext if self.at.is_some() => {
                let item = self.add(song);
                self.queue.insert(self.at.map_or(0, |at| at + 1), item);
                self.say("Kommt als Nächstes".into());
            }
            Act::SongNext | Act::SongLast => self.append(vec![song], false),
            Act::SongAlbum => self.go(Page::Album(song.key(), song.album.clone())),
            Act::SongArtist => self.go(Page::Artist(song.artist.clone())),
            Act::SongTo(at) => if let Some(list) = self.lists.get_mut(at) {
                list.1.push(song.path.clone());
                let name = list.0.clone();
                self.jobs.push(Job::Save);
                self.say(format!("In „{name}“"));
                self.refresh();
            },
            Act::SongToNew => self.new_list(vec![song.path.clone()]),
            _ => if let Page::List(at) = self.page {
                if let Some(found) = self.lists[at].1.iter().position(|path| *path == song.path) {
                    self.lists[at].1.remove(found);
                    self.jobs.push(Job::Save);
                    self.refresh();
                }
            },
        }
    }
    pub fn press(&mut self, x: i32, y: i32, shift: bool) {
        self.dirty = true;
        self.moved = self.base.tick;
        match self.base.press(x, y) {
            Some(Act::Slide(slider)) => {
                self.drag = Some(slider);
                self.slide(slider, x);
            }
            Some(act @ (Act::Search | Act::Name)) => {
                self.focus = Some(act);
                self.base.blink = self.base.tick;
                let area = self.base.area_of(act).unwrap_or_default();
                let entry = if act == Act::Name { &mut self.name } else { &mut self.search };
                let at = entry.at(&area, &crate::view::FIELD, self.base.scale.from(x));
                entry.go(at, shift);
            }
            _ => {}
        }
    }
    pub fn release(&mut self, x: i32, y: i32) {
        self.dirty = true;
        let slider = self.drag.take();
        if let Some(to) = self.aim.take() {
            self.seek(to);
        }
        if slider == Some(Slider::Volume) {
            self.jobs.push(Job::Save);
        }
        match self.base.release(x, y) {
            Some(act) if slider.is_none() && !matches!(act, Act::Search | Act::Name) => self.act(act),
            _ => {}
        }
    }
    pub fn hover(&mut self, x: i32, y: i32) -> bool {
        let place = (self.base.scale.from(x), self.base.scale.from(y));
        let still = place == self.pointer;
        self.pointer = place;
        if let Some(slider) = self.drag {
            self.slide(slider, x);
            return true;
        }
        let hidden = !self.controls();
        if !still {
            self.moved = self.base.tick;
        }
        let changed = self.base.hover(x, y) || self.base.hot == Some(Act::Slide(Slider::Time)) || hidden != !self.controls();
        self.dirty |= changed;
        changed
    }
    /// Im Vollbild verschwindet die Bedienung, wenn die Maus ruht.
    pub fn controls(&self) -> bool {
        !self.whole || self.at.is_none() || self.base.menu.is_some() || self.card.is_some() || self.drag.is_some() || self.base.tick < self.moved + LINGER || self.side.is_some()
    }
    pub fn wheel(&mut self, delta: i32, x: i32, y: i32) {
        let (left, top) = (self.base.scale.from(x), self.base.scale.from(y));
        self.dirty = true;
        if self.base.menu.is_some() || self.card.is_some() {
            return;
        }
        let by = -delta * 84 / 120;
        let act = self.base.at(x, y);
        if act == Some(Act::Stage) || act == Some(Act::Slide(Slider::Volume)) || act == Some(Act::Mute) {
            self.set_volume(self.volume + delta.signum() * 4);
        } else if act == Some(Act::Slide(Slider::Time)) {
            self.seek(self.place + f64::from(delta.signum()) * 5.0);
        } else if self.page == Page::Stage {
            if left >= self.stage.right && top < self.time_bar.top {
                self.side_scroll = (self.side_scroll + by).clamp(0, self.side_most.max(0));
            }
        } else {
            self.scroll = (self.scroll + by).clamp(0, self.scroll_most.max(0));
        }
    }
    pub fn context(&mut self, x: i32, y: i32) {
        self.dirty = true;
        let song = match self.base.at(x, y) {
            Some(Act::Row(at) | Act::More(at)) => self.songs.get(at).cloned(),
            Some(Act::Queued(at)) => self.queue.get(at).map(|item| item.song.clone()),
            Some(Act::Stage) => self.now().cloned(),
            _ => None,
        };
        if let Some(song) = song {
            self.song_menu(song, Rect::sized(self.base.scale.from(x), self.base.scale.from(y), 1, 1));
        }
    }
    /// `false`: Damit fängt der Player nichts an.
    pub fn key(&mut self, code: u32, ctrl: bool, shift: bool, alt: bool) -> bool {
        self.dirty = true;
        if let Some(menu) = &mut self.base.menu {
            match menu.key(code) {
                Pressed::Closed => self.base.menu = None,
                Pressed::Chosen(act) => {
                    self.base.menu = None;
                    self.act(act);
                }
                Pressed::Nothing => {}
            }
            return true;
        }
        if self.card.is_some() && matches!(code, 0x1b | 0xd) {
            self.card = None;
            return true;
        }
        if let Some(focus) = self.focus {
            self.base.blink = self.base.tick;
            if code == 0x1b || code == 0xd {
                let old = self.search.text.is_empty();
                self.name_done();
                self.focus = None;
                if focus == Act::Search && code == 0x1b && !old {
                    self.search = Entry::default();
                    self.refresh();
                } else if focus == Act::Search && code == 0xd && !self.songs.is_empty() {
                    self.act(Act::Row(0));
                } else if focus == Act::Name {
                    self.refresh();
                }
                return true;
            }
            let entry = if focus == Act::Name { &mut self.name } else { &mut self.search };
            let before = entry.text.len();
            let used = entry.key(code, ctrl, shift);
            if focus == Act::Search && self.search.text.len() != before {
                self.scroll = 0;
                self.refresh();
            }
            // Buchstaben kommen einzeln nach.
            return used || !(ctrl || alt || (0x70..=0x87).contains(&code));
        }
        if alt {
            return match code {
                0x25 => { self.back(); true }
                _ => false,
            };
        }
        match code {
            0x4f if ctrl => self.act(Act::OpenFile),
            0x46 if ctrl => {
                if self.page == Page::Stage {
                    self.go(Page::Songs);
                }
                self.act(Act::Search);
            }
            0x25 if ctrl => self.previous(),
            0x27 if ctrl => self.next(),
            _ if ctrl => return false,
            0x20 | 0x4b | 0xb3 => {
                self.base.flash(Act::Play);
                self.toggle();
            }
            0x25 => self.jump(-10.0),
            0x27 => self.jump(10.0),
            0x26 => self.set_volume(self.volume + 5),
            0x28 => self.set_volume(self.volume - 5),
            0x24 => self.seek(0.0),
            0x46 | 0x7a => self.act(Act::Whole),
            0x4d => {
                self.mute = !self.mute;
                self.say(if self.mute { "Stumm".into() } else { format!("Lautstärke {} %", self.volume) });
            }
            0x42 => self.mark(),
            0x4e | 0xb0 => self.next(),
            0x50 | 0xb1 => self.previous(),
            0xb2 => self.stop(),
            0xbb | 0x6b => self.set_speed(self.speed + 5),
            0xbd | 0x6d => self.set_speed(self.speed - 5),
            0x51 => self.act(Act::Side(Side::Queue)),
            0x56 => {
                let at = STYLES.iter().position(|style| style.0 == self.wish().style).unwrap_or(0) + 1;
                self.act(Act::Style(at));
                self.say(STYLES[at % STYLES.len()].1.into());
            }
            0x70 => self.act(Act::Keys),
            0x8 => self.back(),
            0x1b if self.whole => self.whole = false,
            0x1b if self.side.is_some() && self.page == Page::Stage => self.side = None,
            0x1b if self.page != Page::Stage => self.back(),
            _ => return false,
        }
        true
    }
    fn jump(&mut self, by: f64) {
        if self.at.is_some() {
            self.seek(self.place + by);
            self.say(time(self.place));
        }
    }
    pub fn letter(&mut self, c: char) {
        self.dirty = true;
        let text = c.to_string();
        match self.focus {
            Some(Act::Name) => self.name.insert(&text),
            Some(_) => {
                self.search.insert(&text);
                self.scroll = 0;
                self.refresh();
            }
            None => {}
        }
    }
    pub fn set_time(&mut self, now: u64) {
        let gone = now.saturating_sub(self.base.tick);
        let (lit, before) = (self.base.is_lit(), self.controls());
        self.base.tick = now;
        if self.playing {
            self.clock += gone.min(200);
        }
        if self.waiting.is_some_and(|at| now >= at) {
            self.waiting = None;
            self.toggle();
        }
        if self.note.as_ref().is_some_and(|note| now >= note.1 + NOTE) {
            self.note = None;
            self.dirty = true;
        }
        if let Sleep::At(at, _) = self.sleep {
            if now >= at {
                (self.sleep, self.playing, self.dirty) = (Sleep::Off, false, true);
            }
        }
        self.dirty |= self.base.next() < 100 || self.focus.is_some() && lit != self.base.is_lit() || before != self.controls();
    }
    /// Bewegt sich gerade etwas zur Musik?
    pub fn moves(&self) -> bool {
        self.page == Page::Stage && self.at.is_some() && (self.playing || !self.ear.is_calm())
    }
    pub fn next_tick(&self) -> u32 {
        let mut next = if self.focus.is_some() || self.base.next() < 100 { self.base.next() } else { 500 };
        if self.moves() {
            // Auf langsamen Rechnern bleibt mindestens die halbe Zeit für anderes.
            next = next.min((2 * self.cost).clamp(16, 250));
        } else if self.playing {
            next = next.min(250);
        }
        if self.waiting.is_some() { next.min(40) } else { next }
    }
    /// Was beim nächsten Start noch da sein soll
    pub fn keep(&self) -> String {
        let wish = |wish: &Wish| format!("{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}", STYLES.iter().position(|style| style.0 == wish.style).unwrap_or(0), wish.middle as u8, wish.paint as u8, wish.ground as u8, wish.strong, wish.soft,
            wish.glow, wish.pulse as u8, wish.title as u8, wish.calm as u8);
        let mut out = format!("ton\t{}\t{}\t{}\t{}\nablauf\t{}\t{}\t{}\nordnen\t{}\nbild\t{}\nzeichen\t{}\nhintergrund\t{}\n", self.volume, self.tone, self.even as u8, self.mute as u8, self.shuffle as u8, self.repeat as u8, self.every as u8, self.sort as u8,
            wish(&self.wish), self.paths[0], self.paths[1]);
        self.own.iter().for_each(|(path, own)| out += &format!("eigen\t{path}\t{}\n", wish(own)));
        self.marks.iter().for_each(|(path, at)| out += &format!("marke\t{path}\t{at:.2}\n"));
        self.folders.iter().for_each(|folder| out += &format!("ordner\t{folder}\n"));
        for (name, paths) in &self.lists {
            out += &format!("liste\t{}\n", name.replace(['\t', '\n'], " "));
            paths.iter().for_each(|path| out += &format!("lied\t{path}\n"));
        }
        self.recent.iter().for_each(|path| out += &format!("zuletzt\t{path}\n"));
        // Sehr lange Warteschlangen fangen beim nächsten Mal von vorn an.
        let queue: Vec<_> = self.queue.iter().take(500).collect();
        queue.iter().for_each(|item| out += &format!("schlange\t{}\n", item.song.path));
        if let Some(at) = self.at.filter(|&at| at < queue.len()) {
            out += &format!("stelle\t{at}\t{:.2}\n", self.place);
        }
        out
    }
    pub fn restore(&mut self, text: &str) {
        let wish = |parts: &[&str]| -> Option<Wish> {
            let all: Vec<i32> = parts.iter().filter_map(|part| part.parse().ok()).collect();
            let [style, middle, paint, ground, strong, soft, glow, pulse, title, calm] = *all.as_slice() else { return None };
            Some(Wish { style: STYLES.get(style as usize)?.0, middle: *[Middle::Cover, Middle::Own, Middle::Nyu, Middle::Nothing].get(middle as usize)?, paint: *[Paint::Cover, Paint::Accent, Paint::White].get(paint as usize)?,
                ground: *[Ground::Color, Ground::Black, Ground::Picture].get(ground as usize)?, strong: strong.clamp(0, 100), soft: soft.clamp(0, 100), glow: glow.clamp(0, 100), pulse: pulse == 1, title: title == 1, calm: calm == 1 })
        };
        let number = |part: Option<&&str>| part.and_then(|part| part.parse::<i32>().ok()).unwrap_or(0);
        let mut place = None;
        for line in text.lines() {
            let parts: Vec<&str> = line.split('\t').collect();
            match parts[0] {
                "ton" => (self.volume, self.tone, self.even, self.mute) = (number(parts.get(1)).clamp(0, 100), number(parts.get(2)).clamp(0, 7) as usize, number(parts.get(3)) == 1, number(parts.get(4)) == 1),
                "ablauf" => (self.shuffle, self.repeat, self.every) = (number(parts.get(1)) == 1, [Repeat::Off, Repeat::All, Repeat::One][number(parts.get(2)).clamp(0, 2) as usize], number(parts.get(3)) == 1),
                "ordnen" => self.sort = [Sort::Title, Sort::Artist, Sort::Album, Sort::New][number(parts.get(1)).clamp(0, 3) as usize],
                "bild" => self.wish = wish(&parts[1..]).unwrap_or_default(),
                "zeichen" | "hintergrund" if parts.len() > 1 && !parts[1].is_empty() => {
                    let kind = if parts[0] == "zeichen" { Kind::Logo } else { Kind::Back };
                    self.paths[kind as usize] = parts[1].into();
                    self.jobs.push(Job::Picture(kind, parts[1].into()));
                }
                "eigen" if parts.len() > 2 => if let Some(own) = wish(&parts[2..]) {
                    self.own.insert(parts[1].into(), own);
                },
                "marke" if parts.len() > 2 => if let Ok(at) = parts[2].parse() {
                    self.marks.push((parts[1].into(), at));
                },
                "ordner" if parts.len() > 1 => self.folders.push(parts[1].into()),
                "liste" if parts.len() > 1 => self.lists.push((parts[1].into(), vec![])),
                "lied" if parts.len() > 1 => if let Some(list) = self.lists.last_mut() {
                    list.1.push(parts[1].into());
                },
                "zuletzt" if parts.len() > 1 => self.recent.push(parts[1].into()),
                "schlange" if parts.len() > 1 => {
                    let song = self.find(parts[1]);
                    let item = self.add(song);
                    self.queue.push(item);
                }
                "stelle" if parts.len() > 2 => place = parts[1].parse::<usize>().ok().zip(parts[2].parse::<f64>().ok()),
                _ => {}
            }
        }
        // Es geht dort weiter, wo zuletzt Schluss war, aber erst auf Wunsch.
        if let Some((at, from)) = place.filter(|place| place.0 < self.queue.len()) {
            self.start(at, from.max(0.0), false);
        }
    }
    /// Welche Zeile im Liedtext gerade dran ist
    pub fn line(&self) -> Option<usize> {
        self.words.iter().rposition(|line| line.0.is_some_and(|at| at <= self.place + 0.15))
    }
    pub fn style(&self) -> Style {
        self.wish().style
    }
}
const KEYS: [(&str, &str); 14] = [("Abspielen und anhalten", "Leertaste"), ("10 Sekunden zurück, vor", "←  →"), ("Lautstärke", "↑  ↓"), ("Stumm", "M"), ("Voriges, nächstes Lied", "P  N"), ("Langsamer, schneller", "−  +"), ("Vollbild", "F"),
    ("Warteschlange", "Q"), ("Anderes Bild zur Musik", "V"), ("Lesezeichen setzen", "B"), ("Suchen", "Strg+F"), ("Datei öffnen", "Strg+O"), ("Zurück", "Rücktaste"), ("An den Anfang", "Pos1")];
