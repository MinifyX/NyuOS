// SPDX-License-Identifier: GPL-2.0-or-later
//! Das Kontrollzentrum: Klick auf das Zeichen neben der Uhr oder Windows+A. Hier steht nur, was es gibt und was wirkt.
//!
//! Neben diesem Zeichen steht ein zweites, solange KI-Agenten laufen. Es öffnet dieselbe Fläche mit einer eigenen Ansicht.
//!
//! Es ist ein Aufgeklapptes wie der Kalender, siehe `popup`. Ein Pfeil führt in dieselbe Fläche hinein, dort steht dann mehr dazu.
use super::{calendar, news::{card_inks, centered}, paint::{field, plate, TITLE_SIZE}, popup::Spot, *};
use crate::{agents, firewall, network::{self, Health}};
use alloc::{format, vec};
use core::{net::{Ipv4Addr, Ipv6Addr}, sync::atomic::AtomicU8};
use grafik::{pane::Inks, sign::{self, sign, Link, Stroke}, Canvas, BOLD, NORMAL, TURN};
use netz::firewall::PRIVATE;
use nt::energy::*;
#[cfg(feature = "selftest")]
use {super::bar::Look, nt::option::*};

mod breath;
pub use breath::Breath;
mod tiles;
pub use tiles::{Tile, Tiles};

const WIDTH: i32 = 384;
pub const PAD: i32 = 14;
pub const GAP: i32 = 10;
/// Große Kachel mit Kreis und Pfeil, auch so hoch ist eine Zeile mit zwei Texten
const BIG: i32 = 62;
const CIRCLE: i32 = 38;
const INNER: i32 = 11;
/// Abstand zwischen Kleinem
pub const SMALL_GAP: i32 = 8;
pub const ROUND: i32 = 16;
/// Runde Knöpfe unten und der Kopf einer Ansicht
pub const BUTTON: i32 = 34;
const BUTTON_GAP: i32 = 4;
pub const HEAD: i32 = PAD + BUTTON + 8;
/// Zeile zum Wählen: am liebsten und mindestens so hoch
const ROW: (i32, i32) = (44, 24);
/// Zeile, in der nur etwas steht, und die Überschrift über einer Auswahl
const LINE: i32 = 26;
/// Trennlinie mit Abstand und darunter der Weg in die Einstellungen
const LAST: (i32, i32) = (13, 40);
const TINY: i32 = 12;
/// Lautstärke: ihre Karte, wie tief darin der Regler beginnt, und wie hoch er samt den Knöpfen daneben ist
const VOLUME: i32 = 74;
const VOLUME_DOWN: i32 = 36;
/// Wer gerade mithört, darüber
const HEARS: i32 = 56;
pub const SLIDER: i32 = 28;
/// Der Mixer: Breite, Karte für alles zusammen, Zeile je Programm, sein Name und der Rand der Karte darum
const SOUND_WIDTH: i32 = 420;
const DEVICE: i32 = 98;
const VOICE: i32 = 40;
const VOICE_NAME: i32 = 104;
const VOICES_PAD: i32 = 8;
/// KI-Agenten: Breite, Abstand zum Rand, Überschrift, Zeile, Knopf darin, Knöpfe darunter und ihr Abstand nach oben
const AGENTS_WIDTH: i32 = 400;
const AGENTS_PAD: i32 = 16;
const AGENTS_HEAD: i32 = 26;
const AGENT: i32 = 58;
const STOP: (i32, i32) = (70, 28);
const FOOT: i32 = 32;
const FOOT_GAP: i32 = 12;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum View {
    Main,
    Network,
    Energy,
    Power,
    Agents,
    Sound,
    Timer,
    /// Eine Minute durchatmen
    Breath,
    /// Wach halten
    Awake,
    /// Kacheln anpassen
    Edit,
    /// Programme im Hintergrund, siehe `tray`
    Tray,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    /// Kachel, die in eine Ansicht führt, und der Knopf zum Ausschalten
    Open(View),
    /// Der Kreis mit dem Netz darin: trennt und verbindet
    Net,
    /// Dasselbe bei der Tasse: bleibt wach, bis man es ausschaltet
    Cup,
    Quiet,
    /// Hell oder dunkel
    Dark,
    Help,
    Lock,
    Settings,
    Back,
    Row(usize),
    /// Zu den Einstellungen dazu
    More,
    /// Diesen Agenten stoppen, oder alle
    Stop(u32),
    StopAll,
    /// Regler und Lautsprecher davor: 0 für alles zusammen, danach die Programme im Mixer
    Loud(usize),
    Mute(usize),
    /// Das Mikrofon für alle Programme stumm und wieder an
    Deaf,
    /// Kanäle ein- und ausschalten, einen auf- und zuklappen, und ein Programm darin
    Channels,
    Fold(usize),
    Voice(usize),
    /// Die Stoppuhr läuft los oder hält an, und der Weg zu den Weckern
    Watch,
    Alarm,
    /// Timer: einen starten, eine Minute mehr, anhalten oder abhaken, beenden, und in der Suche einen tippen
    Start(usize),
    Longer(u32),
    Hold(u32),
    End(u32),
    Type,
    /// Der Kreis beim Durchatmen
    Breathe,
    /// Beim Anpassen: eine Kachel verschieben, herausnehmen, dazuholen, und alles wie ab Werk
    Held(Tile),
    Out(Tile),
    In(Tile),
    Plain,
    /// Programm im Hintergrund, was sich damit machen lässt, und ob sie als Kacheln oder Zeilen dastehen
    Tray(u32),
    TrayMore,
    TrayTurn,
}
#[derive(Clone, Copy)]
pub struct Control {
    view: View,
    /// Der Benutzer ist mit Tasten unterwegs.
    pub keys: bool,
}
impl Control {
    pub fn is(&self, view: View) -> bool {
        self.view == view
    }
}
/// Was über das Netz zu lesen ist
#[derive(Default, PartialEq)]
pub struct Net {
    health: Health,
    /// Wie das Netz heißt
    name: String,
    lines: Vec<(&'static str, String)>,
}
impl Net {
    fn is_connected(&self) -> bool {
        matches!(self.health, Health::Connected | Health::Online | Health::Offline)
    }
    /// Trennen und verbinden geht nur mit einer Karte, die an ist.
    fn has_switch(&self) -> bool {
        !matches!(self.health, Health::NoCard | Health::PowerOff)
    }
    fn state(&self) -> &'static str {
        match self.health {
            Health::LineOff => "Ausgeschaltet",
            Health::NoCard => "Keine Karte",
            Health::Connecting => "Verbindet …",
            Health::Connected | Health::Online => "Verbunden",
            Health::Offline => "Kein Internet",
            _ => "Nicht verbunden",
        }
    }
    /// Dazu ein Satz, warum
    fn reason(&self) -> String {
        let name = if self.name.is_empty() { "Netzwerk" } else { &self.name };
        match self.health {
            Health::NoCard => "Keine Netzwerkkarte gefunden".into(),
            Health::PowerOff => "Die Netzwerkkarte ist ausgeschaltet".into(),
            Health::LineOff => "Von dir ausgeschaltet".into(),
            Health::NoCable => "Kein Kabel angeschlossen".into(),
            Health::Connecting => "Adresse wird geholt".into(),
            Health::NoAddress => "Das Netz gibt keine Adresse".into(),
            Health::Connected => name.into(),
            Health::Online => format!("{name} · Internet geht"),
            Health::Offline => format!("{name} · Internet antwortet nicht"),
        }
    }
}
/// Ein Bild des Rings, solange es verbindet, und seine Runde
const RING_STEP: u64 = 33 * time::MILLISECOND;
const RING_ROUND: u64 = 1200 * time::MILLISECOND;
/// Ein KI-Agent, der gerade läuft
#[derive(Clone, PartialEq)]
pub struct Agent {
    pub number: u32,
    pub name: String,
    /// Ordner, in dem er arbeitet, ohne den Weg dahin
    pub folder: String,
    pub programs: usize,
}
impl Agent {
    fn text(&self) -> String {
        let programs = if self.programs == 1 { "1 Programm".into() } else { format!("{} Programme", self.programs) };
        if self.folder.is_empty() { programs } else { format!("Arbeitet in „{}“, {programs}", self.folder) }
    }
}
/// Dasselbe für die KI-Agenten: Es läuft vielleicht einer mehr oder weniger.
static AGENTS_CHANGED: AtomicBool = AtomicBool::new(true);
pub fn agents_changed() {
    AGENTS_CHANGED.store(true, Relaxed);
    CHANGED.signal();
}
/// Wen der Benutzer hier gestoppt hat: Konto und Nummer, 0 = alle. Beendet wird erst, wenn der Schreibtisch frei ist, Programme zeichnen darauf.
static STOPPED: Mutex<Vec<(u32, u32)>> = Mutex::new(Vec::new());
fn renew_agents() {
    let stopped = core::mem::take(&mut *STOPPED.lock());
    stopped.into_iter().for_each(|(user, number)| agents::stop_one(user, number));
    if !AGENTS_CHANGED.swap(false, Relaxed) {
        return;
    }
    let Some(user) = with(|desktop| desktop.session) else { return };
    let agents = agents::shown(user);
    with(|desktop| if desktop.session == user && desktop.agents != agents {
        // Die anderen Zeichen und Programme rücken beiseite.
        desktop.damage_taskbar();
        desktop.agents = agents;
        desktop.damage_taskbar();
        if desktop.shows_agents() {
            if desktop.agents.is_empty() { desktop.close_popup() } else { desktop.fit_control() }
        }
    });
}
/// Das Netz soll aus (1) oder an (2). Gewartet wird darauf erst, wenn der Schreibtisch frei ist.
static LINE_WISH: AtomicU8 = AtomicU8::new(0);
/// Nach dem Zeichnen soll jemand nachsehen, wie es dem Netz geht. Solange der Schreibtisch gesperrt ist, darf darauf niemand warten.
static WANTED: AtomicBool = AtomicBool::new(true);
pub fn want() {
    WANTED.store(true, Relaxed);
    AGENTS_CHANGED.store(true, Relaxed);
}
/// Dem Netz geht es anders als eben.
pub fn network_changed() {
    want();
    CHANGED.signal();
}
pub fn renew() {
    renew_agents();
    sound::renew();
    match LINE_WISH.swap(0, Relaxed) {
        0 => {}
        // Fehlt die Karte inzwischen, zeigt das schon die Kachel.
        wish => _ = network::set_line(wish == 2),
    }
    if !WANTED.swap(false, Relaxed) {
        return;
    }
    let info = network::info();
    let four = |ip: u32| (ip != 0).then(|| format!("{}", Ipv4Addr::from(ip)));
    let six = |ip: [u8; 16]| (ip != [0; 16]).then(|| format!("{}", Ipv6Addr::from(ip)));
    let ip = four(info.ip).or_else(|| six(info.addresses[0]));
    let lines = [("Adresse", ip.clone()), ("Router", four(info.gateway).or_else(|| six(info.gateway6))), ("Namensserver", four(info.names[0]).or_else(|| six(info.names6[0])))];
    let (kind, mut name) = firewall::here();
    if name.is_empty() && kind == PRIVATE {
        name = "Heimnetz".into();
    }
    let net = Net { health: network::health(), name, lines: lines.into_iter().filter_map(|(name, value)| Some((name, value?))).collect() };
    with(|desktop| if desktop.net != net {
        desktop.net = net;
        desktop.damage_net();
        desktop.damage_label();
        desktop.fit_control();
    });
}
/// Wie lange wach bleiben, in Minuten: 0 = bis zum Ausschalten, `None` = gar nicht
const WAKES: [(Option<u32>, &str); 5] = [(None, "Aus"), (Some(30), "30 Minuten"), (Some(120), "2 Stunden"), (Some(480), "8 Stunden"), (Some(0), "Bis ich es ausschalte")];
/// Minuten, nach denen der Bildschirm ausgeht, 0 = nie
const TIMES: [u32; 5] = [5, 10, 30, 60, 0];
fn long(minutes: u32) -> String {
    match minutes {
        0 => "Nie".into(),
        1 => "Nach 1 Minute".into(),
        60 => "Nach 1 Stunde".into(),
        _ if minutes % 60 == 0 => format!("Nach {} Stunden", minutes / 60),
        _ => format!("Nach {minutes} Minuten"),
    }
}
/// Dasselbe für die Kachel
fn short(minutes: u32) -> String {
    match minutes {
        0 => "Bleibt an".into(),
        _ if minutes % 60 == 0 => format!("Nach {} Std.", minutes / 60),
        _ => format!("Nach {minutes} Min."),
    }
}
/// Der Kreis in einer Kachel ist etwas größer zu treffen, als er aussieht.
fn switch(tile: &Rect) -> Rect {
    Rect::sized(tile.left + INNER, tile.top + (tile.height() - CIRCLE) / 2, CIRCLE, CIRCLE).grown(4).meet(tile)
}
/// Name, Zeichen und Nummer für `start::wish`
const WISHES: [(&str, &[Stroke], usize); 3] = [("Ausschalten", sign::POWER, 1), ("Neustart", sign::RESTART, 0), ("Abmelden", sign::SIGN_OUT, 2)];

impl Desktop {
    /// Die eigene Adresse im Netz, wenn es eine gibt
    pub fn own_address(&self) -> Option<&str> {
        self.net.lines.iter().find(|line| line.0 == "Adresse").map(|line| &*line.1)
    }
    /// Das Zeichen für das Netz in der Leiste dieses Bildschirms
    pub fn net_on(&self, at: usize) -> Rect {
        if self.has_dock() { self.dock_net(at) } else { self.bar_net(at) }
    }
    fn damage_net(&mut self) {
        // Der Punkt ragt ein wenig hinaus.
        (0..self.count_screens()).for_each(|at| self.damage(self.net_on(at).grown(5).meet(&self.area_on(at))));
    }
    pub fn net_into(&self, canvas: &mut Canvas, area: &Rect, ink: grafik::Color) {
        let link = match self.net.health {
            Health::Connected | Health::Online => Link::Fine,
            Health::Offline => Link::Blind,
            Health::Connecting if self.is_calm() => Link::Busy(0),
            Health::Connecting => Link::Busy((time::now() % RING_ROUND) as i64 * TURN / RING_ROUND as i64),
            _ => Link::Off,
        };
        sign::linked(canvas, area.left, area.top, area.width(), ink, link);
    }
    /// Dreht den Ring weiter. Liefert, wann das nächste Bild fällig ist.
    pub fn animate_net(&mut self) -> Option<u64> {
        if self.net.health != Health::Connecting || self.is_calm() {
            return None;
        }
        self.damage_net();
        Some(time::now() + RING_STEP)
    }
    /// Zwei Zeilen für das Schild über dem Zeichen
    pub fn net_label(&self) -> [String; 2] {
        [self.net.state().into(), self.net.reason()]
    }
    fn dark(&self) -> u32 {
        self.energy.plan.0 & ENERGY_DARK
    }
    /// Was anderswo eingestellt ist, steht auch zur Wahl.
    fn times(&self) -> Vec<u32> {
        let mut times = TIMES.to_vec();
        if !times.contains(&self.dark()) {
            times.push(self.dark());
            times.sort_by_key(|&minutes| if minutes == 0 { u32::MAX } else { minutes });
        }
        times
    }
    fn control_rows(&self, view: View) -> usize {
        match view {
            View::Energy => self.times().len(),
            View::Awake => WAKES.len(),
            View::Power => WISHES.len(),
            View::Agents => {
                let (count, room) = (self.agents.len(), self.agents_room());
                if count as i32 * AGENT <= room { count } else { ((room - LINE) / AGENT).max(1) as usize }
            }
            View::Timer => self.timer_rows(),
            View::Tray => self.tray_rows(),
            View::Sound => self.voices().len().min((self.voices_room() / VOICE).max(1) as usize),
            _ => 0,
        }
    }
    /// Platz für die Programme im Mixer
    fn voices_room(&self) -> i32 {
        let count = self.voices().len() as i32;
        let room = self.work_on(self.dock.here).height() - 2 * calendar::AWAY - HEAD - DEVICE - GAP - 2 * VOICES_PAD - PAD;
        if count * VOICE > room { room - LINE } else { room }
    }
    /// Platz für die Zeilen der Agenten
    fn agents_room(&self) -> i32 {
        self.work_on(self.dock.here).height() - 2 * calendar::AWAY - 2 * AGENTS_PAD - AGENTS_HEAD - FOOT
    }
    /// Höhe ohne die Zeilen zum Wählen, wie hoch jede davon ist und wie viele nebeneinander liegen: Auf einem kleinen Bildschirm rücken sie zusammen.
    fn control_heights(&self, view: View) -> (i32, i32, i32) {
        let fixed = match view {
            View::Main | View::Edit => return (self.tiles_size(view).1, 0, 1),
            View::Timer => return (self.timer_height(), 0, 1),
            View::Breath => return (self.breath_height(), 0, 1),
            View::Tray => return self.tray_heights(),
            View::Sound if self.has_channels() => return (self.channels_height(), 0, 1),
            View::Sound => {
                let count = self.control_rows(view);
                let more = if count == 0 { VOICE } else if count < self.voices().len() { LINE } else { 0 };
                return (HEAD + DEVICE + GAP + 2 * VOICES_PAD + more + PAD, VOICE, 1);
            }
            View::Network => HEAD + BIG + SMALL_GAP + LINE * self.net.lines.len() as i32 + LAST.0 + LAST.1 + GAP,
            View::Energy | View::Awake => HEAD + LINE + LAST.0 + LAST.1 + GAP,
            View::Power => HEAD + PAD,
            View::Agents => {
                let count = self.control_rows(view);
                let line = if count < self.agents.len() { LINE } else { 0 };
                // Eine Zeile mehr ist wichtiger als der Abstand vor den Knöpfen.
                let gap = (self.agents_room() - line - count as i32 * AGENT).clamp(0, FOOT_GAP);
                return (2 * AGENTS_PAD + AGENTS_HEAD + line + gap + FOOT, AGENT, 1);
            }
        };
        let (count, room) = (self.control_rows(view) as i32, self.work_on(self.dock.here).height() - 2 * calendar::AWAY - fixed);
        let across = if count * ROW.1 > room { 2 } else { 1 };
        (fixed, (room / ((count + across - 1) / across).max(1)).clamp(ROW.1, ROW.0), across)
    }
    fn control_area(&self, view: View) -> Rect {
        let (fixed, row, across) = self.control_heights(view);
        self.beside_bar(i32::MAX / 2, (match view { View::Agents => AGENTS_WIDTH, View::Tray => super::tray::WIDTH, View::Sound => SOUND_WIDTH, View::Main | View::Edit => self.tiles_size(view).0, _ => WIDTH }, fixed + row * ((self.control_rows(view) as i32 + across - 1) / across)), calendar::AWAY)
    }
    /// Alles, was sich darin wählen lässt, in der Reihenfolge der Tabulatortaste
    pub fn control_parts(&self, area: &Rect, view: View) -> Vec<(Part, Rect)> {
        let (left, top, wide) = (area.left + PAD, area.top + PAD, area.width() - 2 * PAD);
        let foot = |at: i32| Rect::sized(area.right - PAD - 2 - BUTTON * (4 - at) - BUTTON_GAP * (3 - at), area.bottom - PAD - BUTTON, BUTTON, BUTTON);
        if view == View::Main {
            let (mut parts, down) = self.tile_parts(area);
            if self.shows_microphone() {
                parts.push((Part::Deaf, Rect::sized(left, down, wide, HEARS)));
            }
            let down = down + if self.shows_microphone() { HEARS + GAP } else { 0 };
            if self.has_sound() {
                let line = Rect::sized(left + 8, down + VOLUME_DOWN, wide - 16, SLIDER);
                let more = Rect { left: line.right - SLIDER, ..line };
                parts.extend([(Part::Mute(0), Rect { right: line.left + SLIDER, ..line }), (Part::Loud(0), Rect { left: line.left + SLIDER + 8, right: more.left - 8 - sound::NUMBER, ..line }), (Part::Open(View::Sound), more)]);
            }
            parts.extend((0..).zip([Part::Open(View::Edit), Part::Settings, Part::Lock, Part::Open(View::Power)]).map(|(at, part)| (part, foot(at))));
            return parts;
        }
        if view == View::Tray {
            return self.tray_parts(area);
        }
        if view == View::Edit {
            return self.edit_parts(area);
        }
        if view == View::Timer {
            return self.timer_view_parts(area);
        }
        if view == View::Breath {
            return self.breath_parts(area, Rect::sized(left - 4, top, 46 + BOLD.width(self.control_title(view), 15), BUTTON));
        }
        if view == View::Agents {
            let foot = |right: i32, wide: i32| Rect::sized(right - wide, area.bottom - AGENTS_PAD - FOOT, wide, FOOT);
            let mut parts: Vec<_> = (0..).zip(&self.agents[..self.control_rows(view)]).map(|(at, agent)|
                (Part::Stop(agent.number), Rect::sized(area.right - AGENTS_PAD - STOP.0, area.top + AGENTS_PAD + AGENTS_HEAD + AGENT * at + (AGENT - STOP.1) / 2, STOP.0, STOP.1))).collect();
            let all = foot(area.right - AGENTS_PAD, 48 + NORMAL.width("Alles stoppen", TEXT_SIZE));
            parts.extend([(Part::More, foot(all.left - 10, 28 + NORMAL.width("Einstellungen", TEXT_SIZE))), (Part::StopAll, all)]);
            return parts;
        }
        if view == View::Sound {
            let mut parts = vec![(Part::Back, Rect::sized(left - 4, top, 46 + BOLD.width(self.control_title(view), 15), BUTTON))];
            if self.has_channels() {
                parts.extend(self.channel_parts(area));
                return parts;
            }
            let button = NORMAL.width("Kanäle nutzen", TITLE_SIZE) + 24;
            parts.push((Part::Channels, Rect::sized(area.right - PAD - button, top, button, BUTTON)));
            let mut line = |at: usize, line: Rect, from: i32| parts.extend([(Part::Mute(at), Rect { right: line.left + SLIDER, ..line }), (Part::Loud(at), Rect { left: from, right: line.right - 4 - sound::NUMBER, ..line })]);
            let first = Rect::sized(left + 12, area.top + HEAD + DEVICE - SLIDER - 10, wide - 24, SLIDER);
            line(0, first, first.left + SLIDER + 8);
            for at in 0..self.control_rows(view) {
                let own = Rect::sized(first.left, area.top + HEAD + DEVICE + GAP + VOICES_PAD + VOICE * at as i32 + (VOICE - SLIDER) / 2, first.width(), SLIDER);
                line(at + 1, own, own.left + SLIDER + 10 + VOICE_NAME);
            }
            return parts;
        }
        let ((_, row, across), more) = (self.control_heights(view), Rect::sized(left, area.bottom - GAP - LAST.1, wide, LAST.1));
        let from = area.top + HEAD + if matches!(view, View::Energy | View::Awake) { LINE } else { 0 };
        let mut parts = vec![(Part::Back, Rect::sized(left - 4, top, 46 + BOLD.width(self.control_title(view), 15), BUTTON))];
        parts.extend((view == View::Network && self.net.has_switch()).then(|| (Part::Net, switch(&Rect::sized(left, area.top + HEAD, wide, BIG)))));
        parts.extend((0..self.control_rows(view)).map(|at| {
            let (line, column) = (at as i32 / across, at as i32 % across);
            (Part::Row(at), Rect::sized(left + wide / across * column, from + row * line, wide / across, row))
        }));
        parts.extend((view != View::Power).then_some((Part::More, more)));
        parts
    }
    fn control_title(&self, view: View) -> &'static str {
        match view {
            View::Main => "",
            View::Network => "Netzwerk",
            View::Energy => "Energie",
            View::Power => "Ausschalten",
            View::Agents => "KI-Agenten",
            View::Sound => "Ton",
            View::Timer => "Timer",
            View::Breath => "Durchatmen",
            View::Awake => "Wach halten",
            View::Edit => "Kacheln anpassen",
            View::Tray => "Im Hintergrund",
        }
    }
    /// Wo dieser Teil gerade liegt, `None`, wenn er nicht zu sehen ist
    pub fn control_place(&self, part: Part) -> Option<Rect> {
        let control = self.control()?;
        self.control_parts(&self.areas_at_bar()[0], control.view).into_iter().find(|one| one.0 == part).map(|one| one.1)
    }
    pub fn control_spot(&self, area: &Rect, control: Control, x: i32, y: i32) -> Option<Spot> {
        self.control_parts(area, control.view).into_iter().find(|(_, place)| place.contains(x, y)).map(|(part, _)| Spot::Control(part))
    }
    /// Klick auf das Zeichen oder Windows+A, dann mit `keys`
    pub fn toggle_control(&mut self, keys: bool) {
        if self.control().is_some() {
            return self.close_popup();
        }
        self.close_start();
        self.come_here();
        want();
        let chosen = keys.then_some(Spot::Control(Part::Open(View::Network)));
        self.settle_tiles();
        self.show_control(self.control_area(View::Main), Control { view: View::Main, keys }, chosen);
        self.renew_counts();
    }
    /// Klick auf das Zeichen für laufende KI-Agenten
    pub fn show_agents(&mut self) {
        self.close_start();
        self.come_here();
        want();
        self.show_control(self.control_area(View::Agents), Control { view: View::Agents, keys: false }, None);
    }
    /// Öffnet gleich diese Ansicht, `first` ist mit den Tasten gewählt.
    pub fn open_view(&mut self, view: View, keys: bool, first: Option<Part>) {
        self.close_start();
        self.come_here();
        self.show_control(self.control_area(view), Control { view, keys }, first.map(Spot::Control));
    }
    pub fn shows_agents(&self) -> bool {
        self.control().is_some_and(|control| control.view == View::Agents)
    }
    /// Zeigt eine andere Ansicht in derselben Fläche. `from` ist mit den Tasten danach gewählt.
    fn turn_control(&mut self, view: View, from: Option<Part>) {
        let Some(keys) = self.control().map(|control| control.keys) else { return };
        self.damage_popup();
        self.end_center();
        self.settle_tiles();
        let area = self.control_area(view);
        let first = from.or_else(|| self.control_parts(&area, view).get(usize::from(self.control_rows(view) > 0 || matches!(view, View::Timer | View::Breath))).map(|one| one.0));
        self.set_control(area, Control { view, keys }, first.filter(|_| keys).map(Spot::Control));
        self.damage_popup();
        self.look();
        if !keys {
            // Unter dem Zeiger ist jetzt etwas anderes.
            self.move_popup();
        }
    }
    /// Das Netz hat sich geändert, vielleicht passt jetzt mehr oder weniger hinein.
    pub fn fit_control(&mut self) {
        let Some(control) = self.control() else { return };
        let (area, chosen) = (self.control_area(control.view), self.chosen_control());
        self.damage_popup();
        if self.areas_at_bar()[0] != area {
            self.end_center();
        }
        self.set_control(area, control, chosen.map(Spot::Control));
        self.damage_popup();
        self.look();
    }
    pub fn use_control(&mut self, part: Part) {
        let Some(control) = self.control() else { return };
        if self.use_tile(part) {
            return;
        }
        match (part, control.view) {
            (Part::Open(view), _) => {
                self.turn_control(view, None);
                if view == View::Breath {
                    self.start_breath();
                }
            }
            (Part::Breathe, _) => self.turn_breath(),
            (Part::Tray(key), _) => self.press_tray(key, control.keys),
            (Part::TrayMore, _) => self.tray_choices(),
            (Part::TrayTurn, _) => self.turn_tray(),
            (Part::Back, view) => self.turn_control(View::Main, Some(Part::Open(view))),
            // Den Regler bewegt schon das Drücken und Ziehen.
            (Part::Loud(_), _) => {}
            (Part::Mute(at), _) => self.mute_loud(at),
            (Part::Deaf, _) => self.turn_microphone(),
            (Part::Channels, _) => self.turn_channels(),
            (Part::Fold(at), _) => self.fold_channel(at),
            (Part::Voice(at), _) => {
                if let Some(channel) = self.channel_of(at + 1) {
                    self.fold_channel(channel);
                }
            }
            (Part::Net, _) => {
                LINE_WISH.store(if self.net.health == Health::LineOff { 2 } else { 1 }, Relaxed);
                want();
            }
            (Part::Cup, _) => self.stay_awake(if self.energy.awake.is_some() { None } else { Some(0) }),
            (Part::Quiet, _) => self.keep_quiet(!self.has_quiet()),
            (Part::Dark, _) => {
                self.turn_dark();
                start::remember();
            }
            (Part::Help, _) => self.go_from_control("ms-settings:easeofaccess"),
            (Part::Settings, _) => self.go_from_control(start::SETTINGS),
            (Part::More, View::Timer) => self.go_from_control(start::CLOCK),
            (Part::More, View::Network) => self.go_from_control("ms-settings:network"),
            (Part::More, View::Agents) => self.go_from_control("ms-settings:agents"),
            (Part::More, _) => self.go_from_control("ms-settings:powersleep"),
            // Ist er beendet, verschwindet seine Zeile von selbst.
            (Part::Stop(number), _) => STOPPED.lock().push((self.session, number)),
            (Part::StopAll, _) => STOPPED.lock().push((self.session, 0)),
            (Part::Lock, _) => {
                self.close_popup();
                self.lock(true);
            }
            (Part::Row(at), View::Energy) => {
                let Some(&minutes) = self.times().get(at) else { return };
                self.set_plan(energy::Plan(self.energy.plan.0 & !ENERGY_DARK | minutes));
                energy::remember(self.energy.plan);
                self.fit_control();
            }
            (Part::Row(at), View::Awake) => {
                if let Some(&(minutes, _)) = WAKES.get(at) {
                    self.stay_awake(minutes);
                }
            }
            (Part::Row(at), _) => {
                self.close_popup();
                WISHES.get(at).into_iter().for_each(|wish| start::wish(wish.2));
            }
            _ => {}
        }
    }
    /// Wohin ein Rechtsklick darauf führt: was da steht und die Adresse in den Einstellungen
    pub fn control_help(&self, part: Part) -> Option<(&'static str, &'static str)> {
        let view = self.control()?.view;
        Some(match (part, view) {
            (Part::Net | Part::Open(View::Network), _) | (_, View::Network) => ("Netzwerk einstellen", "ms-settings:network"),
            (Part::Quiet, _) => ("Mitteilungen einstellen", "ms-settings:notifications"),
            (Part::Dark, _) => ("Aussehen einstellen", "ms-settings:personalization"),
            (Part::Help, _) => ("Bedienungshilfen einstellen", "ms-settings:easeofaccess"),
            (Part::Lock, _) => ("Anmelden und Sperren einstellen", "ms-settings:signinoptions"),
            (Part::Settings, _) => ("Einstellungen öffnen", start::SETTINGS),
            (Part::Loud(_) | Part::Mute(_) | Part::Deaf | Part::Open(View::Sound), _) | (_, View::Sound) => ("Ton einstellen", "ms-settings:sound"),
            (Part::Watch | Part::Alarm | Part::Open(View::Timer) | Part::Longer(_) | Part::Hold(_) | Part::End(_), _) | (_, View::Timer) => ("„Uhr“ öffnen", start::CLOCK),
            (Part::Open(View::Breath), _) | (_, View::Breath) => ("„Wohlbefinden“ öffnen", start::CARE),
            (_, View::Agents) => ("KI-Agenten einstellen", "ms-settings:agents"),
            (Part::Cup | Part::Open(View::Energy | View::Power | View::Awake), _) | (_, View::Energy | View::Power | View::Awake) => ("Energie einstellen", "ms-settings:powersleep"),
            _ => return None,
        })
    }
    fn go_from_control(&mut self, path: &str) {
        self.close_popup();
        start::choose_path(path.into());
    }
    /// Eine Taste. `false`, wenn sie es schließen soll.
    pub fn control_key(&mut self, code: u8, back: bool) -> bool {
        let Some(control) = self.control() else { return false };
        let (parts, chosen) = (self.control_parts(&self.areas_at_bar()[0], control.view), self.chosen_control());
        let at = parts.iter().position(|one| Some(one.0) == chosen);
        let (count, middle) = (parts.len(), |area: &Rect| (area.left + area.right, area.top + area.bottom));
        if control.view == View::Edit && self.edit_key(code) {
            return true;
        }
        if let (0x5d, Some(Part::Tray(key))) = (code, chosen) {
            self.tray_menu(key);
            return true;
        }
        let next = match (code, at) {
            (0x1b, _) if matches!(control.view, View::Main | View::Agents | View::Tray) => return false,
            (0x1b | 0x08, _) => {
                if !matches!(control.view, View::Main | View::Agents | View::Tray) {
                    self.keep_keys();
                    self.use_control(Part::Back);
                }
                return true;
            }
            (0x25 | 0x27, Some(at)) if matches!(parts[at].0, Part::Loud(_)) => {
                self.keep_keys();
                if let Part::Loud(at) = parts[at].0 {
                    self.arrow_loud(at, code == 0x27);
                }
                return true;
            }
            (0x0d | 0x20, Some(at)) => {
                self.keep_keys();
                // Was die Maus zieht, schiebt die Tastatur einen Kanal weiter.
                if let Part::Voice(voice) = parts[at].0 { self.next_channel(voice) } else { self.use_control(parts[at].0) }
                return true;
            }
            (0x09, _) => at.map_or(if back { count - 1 } else { 0 }, |at| (at + if back { count - 1 } else { 1 }) % count),
            (0x24, _) => 0,
            (0x23, _) => count - 1,
            (0x25..=0x28, None) => 0,
            // Links und rechts geht es in derselben Reihe weiter, nach oben und unten zur nächsten Reihe und darin zum Nächsten.
            (0x25..=0x28, Some(at)) => {
                let own = parts[at].1;
                let far = |area: &Rect| {
                    let (x, y) = (middle(area).0 - middle(&own).0, middle(area).1 - middle(&own).1);
                    let beside = area.top < own.bottom && own.top < area.bottom;
                    match code {
                        0x25 | 0x27 => (beside && (x < 0) == (code == 0x25) && x != 0).then_some(x.abs()),
                        _ => (!beside && (y < 0) == (code == 0x26)).then_some(2 * y.abs() + x.abs()),
                    }
                };
                (0..count).filter_map(|i| Some((far(&parts[i].1)?, i))).min().map_or(at, |one| one.1)
            }
            _ => return true,
        };
        self.keep_keys();
        self.point(Some(Spot::Control(parts[next].0)));
        self.damage_popup();
        true
    }

    pub fn control_content(&self, canvas: &mut Canvas, cache: &mut TextCache, own: Inks) {
        let Some(control) = self.control() else { return };
        let (area, chosen, inks, net) = (self.areas_at_bar()[0], self.chosen_control(), card_inks(own), &self.net);
        let (back, on_back) = self.mark_inks(&inks);
        let middle = |place: &Rect, line: i32| place.top + (place.height() - line) / 2;
        // Zeichen in einem Kreis, gefüllt = an
        let circle = |canvas: &mut Canvas, tile: &Rect, on: bool, draw: &dyn Fn(&mut Canvas, i32, i32, grafik::Color)| {
            let place = Rect::sized(tile.left + INNER, tile.top + (tile.height() - CIRCLE) / 2, CIRCLE, CIRCLE);
            if on { canvas.pill(&place, back) } else { plate(canvas, &place, CIRCLE / 2, inks.hair) }
            draw(canvas, place.left + 9, place.top + 9, if on { on_back } else { inks.ink });
        };
        let two = |canvas: &mut Canvas, cache: &mut TextCache, tile: &Rect, title: &str, text: &str| {
            let (left, half) = (tile.left + INNER + CIRCLE + 10, tile.top + tile.height() / 2);
            let room = tile.right - 34 - left;
            canvas.text_within(cache, &BOLD, TEXT_SIZE, left, half - 1 - BOLD.line(TEXT_SIZE), room, title, inks.ink);
            canvas.text_within(cache, &NORMAL, TITLE_SIZE, left, half, room, text, inks.second);
        };
        let network = |canvas: &mut Canvas, x: i32, y: i32, ink| sign::network(canvas, x, y, 20, ink);
        // Der Schalter für das Netz. Unter der Maus wird sein Rand sichtbar.
        let line = |canvas: &mut Canvas, tile: &Rect| {
            if chosen == Some(Part::Net) {
                let place = switch(tile);
                plate(canvas, &place, place.width() / 2, inks.hair);
            }
            circle(canvas, tile, net.is_connected(), &network);
        };
        let mut ring = None;
        if control.view == View::Main && self.has_sound() {
            let card = Rect::sized(area.left + PAD, area.bottom - PAD - BUTTON - GAP - VOLUME, area.width() - 2 * PAD, VOLUME);
            plate(canvas, &card, ROUND, inks.plate);
            canvas.text(cache, &BOLD, TEXT_SIZE, card.left + 14, card.top + 10, "Lautstärke", inks.ink);
        }
        if matches!(control.view, View::Timer | View::Edit) {
            self.below_tiles(canvas, cache, &area, control.view, &inks);
        }
        if control.view == View::Edit {
            self.edit_into(canvas, cache, &inks, chosen);
        }
        if control.view == View::Sound && self.has_channels() {
            self.channels_into(canvas, cache, &area, &inks);
        } else if control.view == View::Sound {
            let card = Rect::sized(area.left + PAD, area.top + HEAD, SOUND_WIDTH - 2 * PAD, DEVICE);
            plate(canvas, &card, ROUND, inks.plate);
            circle(canvas, &Rect { bottom: card.top + BIG - 4, ..card }, true, &|canvas, x, y, ink| sign(canvas, sign::SOUND_LOUD, x, y, 20, ink));
            two(canvas, cache, &Rect { bottom: card.top + BIG - 4, ..card }, "Lautsprecher", "Hier kommt der Ton heraus");
            let card = Rect { top: card.bottom + GAP, bottom: area.bottom - PAD, ..card };
            plate(canvas, &card, ROUND, inks.plate);
            let (count, all) = (self.control_rows(control.view), self.voices());
            for (at, voice) in (0..).zip(&all[..count]) {
                let line = Rect::sized(card.left + 12 + SLIDER + 10, card.top + VOICES_PAD + VOICE * at, VOICE_NAME - 8, VOICE);
                canvas.text_within(cache, &NORMAL, TEXT_SIZE, line.left, middle(&line, NORMAL.line(TEXT_SIZE)), line.width(), &self.start.name_of(&voice.path), inks.ink);
            }
            if count == 0 {
                self.no_voices_into(canvas, cache, &card, &inks);
            } else if count < all.len() {
                canvas.text(cache, &NORMAL, TITLE_SIZE, card.left + 14, card.top + VOICES_PAD + VOICE * count as i32 + 4, &format!("und {} weitere", all.len() - count), inks.second);
            }
        }
        if control.view == View::Tray {
            self.tray_around(canvas, cache, &area, &inks);
        }
        let mut parts = self.control_parts(&area, control.view);
        // Gefunden werden die Knöpfe eines Timers vor seiner Kachel, gezeichnet danach.
        parts.sort_by_key(|one| matches!(one.0, Part::Longer(_) | Part::End(_) | Part::Hold(_)));
        for (part, place) in parts {
            let hot = chosen == Some(part);
            let look = if hot { inks.hover } else { inks.plate };
            let mut round = ROUND;
            match part {
                _ if Tile::of(part).is_some() => Tile::of(part).into_iter().for_each(|tile| self.control_tile_into(canvas, cache, tile, &place, &inks, chosen)),
                Part::Loud(at) => {
                    round = 10;
                    self.slider_into(canvas, cache, &place, at, &inks);
                }
                Part::Deaf => {
                    plate(canvas, &place, round, look);
                    self.microphone_into(canvas, cache, &place, &inks);
                }
                Part::Mute(at) => {
                    round = 8;
                    if hot {
                        plate(canvas, &place, round, inks.hover);
                    }
                    self.mute_into(canvas, cache, &place, at, &inks);
                }
                Part::Channels => {
                    round = BUTTON / 2;
                    plate(canvas, &place, round, look);
                    centered(canvas, cache, &place, &NORMAL, TITLE_SIZE, if self.has_channels() { "Ohne Kanäle" } else { "Kanäle nutzen" }, inks.ink);
                }
                Part::Fold(at) => {
                    round = 8;
                    if hot {
                        plate(canvas, &place, round, inks.hover);
                    }
                    sign(canvas, if self.is_unfolded(at) { sign::UP } else { sign::DOWN }, place.left + 5, place.top + 5, 18, inks.ink);
                }
                Part::Breathe => {
                    round = place.width() / 2;
                    self.breath_into(canvas, cache, &place, &inks, hot);
                }
                Part::Voice(at) => {
                    round = 8;
                    if hot {
                        plate(canvas, &place, round, inks.hover);
                    }
                    self.voice_into(canvas, cache, &place, at, &inks);
                }
                Part::Open(View::Sound) => {
                    round = 8;
                    if hot {
                        plate(canvas, &place, round, inks.hover);
                    }
                    sign(canvas, sign::FORWARD, place.left + 5, place.top + 5, 18, inks.ink);
                }
                // Gezeichnet wird er mit seiner Kachel.
                Part::Net | Part::Cup => round = place.width() / 2,
                Part::Lock | Part::Settings | Part::Open(_) => {
                    round = BUTTON / 2;
                    plate(canvas, &place, round, look);
                    sign(canvas, match part { Part::Lock => sign::LOCK, Part::Open(View::Edit) => sign::PEN, Part::Settings => sign::GEAR, _ => sign::POWER }, place.left + 8, place.top + 8, 18, inks.ink);
                }
                Part::Back if control.view == View::Edit => {
                    round = BUTTON / 2;
                    plate(canvas, &place, round, (back, if hot { 215 } else { 255 }));
                    centered(canvas, cache, &place, &BOLD, TITLE_SIZE, "Fertig", on_back);
                }
                Part::Back => {
                    round = BUTTON / 2;
                    if hot {
                        plate(canvas, &place, round, inks.hover);
                    }
                    sign(canvas, sign::BACK, place.left + 8, place.top + 8, 18, inks.ink);
                    canvas.text(cache, &BOLD, 15, place.left + 34, middle(&place, BOLD.line(15)), self.control_title(control.view), inks.ink);
                }
                Part::Row(at) => {
                    round = 10;
                    let on = match control.view {
                        View::Energy => self.times().get(at) == Some(&self.dark()),
                        View::Awake => WAKES.get(at).is_some_and(|wake| wake.0 == self.energy.awake.as_ref().map(|awake| awake.minutes)),
                        _ => false,
                    };
                    if on || hot {
                        plate(canvas, &place, round, look);
                    }
                    let (left, text) = match control.view {
                        View::Energy => (12, long(self.times().get(at).copied().unwrap_or(0))),
                        View::Awake => (12, WAKES[at].1.into()),
                        _ => {
                            sign(canvas, WISHES[at].1, place.left + 12, middle(&place, 20), 20, inks.ink);
                            (44, WISHES[at].0.into())
                        }
                    };
                    canvas.text(cache, &NORMAL, TEXT_SIZE, place.left + left, middle(&place, NORMAL.line(TEXT_SIZE)), &text, inks.ink);
                    if on {
                        sign(canvas, sign::CHECK, place.right - 30, middle(&place, 18), 18, inks.ink);
                    }
                }
                Part::Stop(_) | Part::StopAll | Part::More if control.view == View::Agents => {
                    round = 8;
                    let all = part == Part::StopAll;
                    let (back, on_back) = (grafik::accent(self.tint), grafik::on_accent(self.tint));
                    if all { plate(canvas, &place, round, (back, if hot { 225 } else { 255 })) } else { field(canvas, &place, round, 1, inks.edge, if hot { inks.hover } else { own.plate }) }
                    let (size, text) = match part { Part::Stop(_) => (TITLE_SIZE, "Stoppen"), Part::StopAll => (TEXT_SIZE, "Alles stoppen"), _ => (TEXT_SIZE, "Einstellungen") };
                    let text_area = if all {
                        plate(canvas, &Rect::sized(place.left + 15, middle(&place, 9), 9, 9), 2, (on_back, 255));
                        Rect { left: place.left + 20, ..place }
                    } else { place };
                    centered(canvas, cache, &text_area, &NORMAL, size, text, if all { on_back } else { inks.ink });
                }
                Part::More => {
                    round = 10;
                    plate(canvas, &Rect::sized(place.left, place.top - LAST.0 / 2 - 1, place.width(), 1), 0, inks.hair);
                    if hot {
                        plate(canvas, &place, round, inks.hover);
                    }
                    let text = match control.view { View::Network => "Netzwerk-Einstellungen", View::Timer => "„Uhr“ öffnen", _ => "Energie-Einstellungen" };
                    canvas.text(cache, &NORMAL, TEXT_SIZE, place.left + 12, middle(&place, NORMAL.line(TEXT_SIZE)), text, inks.ink);
                }
                Part::Tray(_) | Part::TrayMore | Part::TrayTurn => round = self.tray_part_into(canvas, cache, (part, &place), &inks, hot),
                _ => round = self.tile_part_into(canvas, cache, (part, &place), &inks, hot).unwrap_or(round),
            }
            if control.keys && hot {
                ring = Some((place.grown(2), round + 2));
            }
        }
        self.pulled_into(canvas, cache);
        // Wo die Tasten stehen, ist ein Ring. Er kommt zuletzt, sonst läge die nächste Zeile darauf.
        if let Some((place, round)) = ring {
            field(canvas, &place, round, 2, (inks.ink, 255), (inks.ink, 0));
        }
        let (left, wide) = (area.left + PAD, WIDTH - 2 * PAD);
        match control.view {
            View::Agents => {
                let (left, wide, top) = (area.left + AGENTS_PAD, area.width() - 2 * AGENTS_PAD, area.top + AGENTS_PAD);
                canvas.text(cache, &BOLD, 15, left, top, self.control_title(control.view), inks.ink);
                let count = self.control_rows(control.view);
                for (at, agent) in (0..).zip(&self.agents[..count]) {
                    let line = Rect::sized(left, top + AGENTS_HEAD + AGENT * at, wide, AGENT);
                    plate(canvas, &Rect { bottom: line.top + 1, ..line }, 0, inks.hair);
                    let tile = Rect::sized(left, line.top + (AGENT - CIRCLE) / 2, CIRCLE, CIRCLE);
                    plate(canvas, &tile, 10, inks.hair);
                    sign(canvas, sign::BUBBLE, tile.left + 9, tile.top + 9, 20, inks.ink);
                    let (from, half) = (tile.right + 12, line.top + AGENT / 2);
                    let room = line.right - STOP.0 - 10 - from;
                    canvas.text_within(cache, &NORMAL, TEXT_SIZE, from, half - 1 - NORMAL.line(TEXT_SIZE), room, &agent.name, inks.ink);
                    canvas.text_within(cache, &NORMAL, TITLE_SIZE, from, half, room, &agent.text(), inks.second);
                }
                if count < self.agents.len() {
                    canvas.text(cache, &NORMAL, TITLE_SIZE, left, top + AGENTS_HEAD + AGENT * count as i32 + 4, &format!("und {} weitere", self.agents.len() - count), inks.second);
                }
            }
            View::Network => {
                let tile = Rect::sized(left, area.top + HEAD, wide, BIG);
                plate(canvas, &tile, ROUND, inks.plate);
                line(canvas, &tile);
                if let Some((place, round)) = ring.filter(|_| chosen == Some(Part::Net)) {
                    field(canvas, &place, round, 2, (inks.ink, 255), (inks.ink, 0));
                }
                two(canvas, cache, &tile, if net.health != Health::NoCard { "Kabel" } else { "Kein Netzwerk" }, net.state());
                if net.is_connected() && net.health != Health::Offline {
                    sign(canvas, sign::CHECK, tile.right - 30, tile.top + (BIG - 18) / 2, 18, inks.ink);
                }
                for (at, (name, value)) in (0..).zip(&net.lines) {
                    let line = Rect::sized(left + 12, tile.bottom + SMALL_GAP + LINE * at, wide - 24, LINE);
                    let top = middle(&line, NORMAL.line(TITLE_SIZE));
                    canvas.text(cache, &NORMAL, TITLE_SIZE, line.left, top, name, inks.second);
                    let own = NORMAL.width(value, TITLE_SIZE).min(line.width() - 100);
                    canvas.text_within(cache, &NORMAL, TITLE_SIZE, line.right - own, top, own, value, inks.ink);
                }
            }
            View::Energy | View::Awake => {
                let text = if control.view == View::Energy { "Bildschirm ausschalten" } else { "Bildschirm bleibt an, sperren geht von Hand" };
                canvas.text_within(cache, &NORMAL, TITLE_SIZE, left + 12, area.top + HEAD + (LINE - NORMAL.line(TITLE_SIZE)) / 2 - 2, wide - 24, text, inks.second);
            }
            _ => {}
        }
    }
}

/// Drückt irgendetwas darin, das kein Programm startet und den PC nicht ausschaltet.
#[cfg(feature = "selftest")]
pub(super) fn stir(d: &mut Desktop, below: &mut impl FnMut(i32) -> i32) {
    let Some(control) = d.control() else { return d.toggle_control(below(2) == 0) };
    let mut parts: Vec<Part> = d.control_parts(&d.areas_at_bar()[0], control.view).into_iter().map(|one| one.0).collect();
    parts.retain(|part| matches!(part, Part::Open(_) | Part::Quiet | Part::Dark | Part::Back));
    match below(3) {
        0 => drop(d.control_key([0x09, 0x25, 0x26, 0x27, 0x28][below(5) as usize], below(2) == 0)),
        _ => d.use_control(parts[below(parts.len() as i32) as usize]),
    }
    start::remembers();
}
/// Mit `only` nur eine der Lagen, denn jede zeichnet mehrmals den ganzen Bildschirm.
#[cfg(feature = "selftest")]
pub fn test(only: Option<usize>) {
    let scale = with(|d| d.scale.percent()).unwrap();
    with(|d| {
        let (look, pointer, plan) = (d.dock.look, d.pointer, d.energy.plan);
        news::start_over(d);
        let middle = |area: Rect| ((area.left + area.right) / 2, (area.top + area.bottom) / 2);
        let (low, high) = (bar_height_bits(BAR_LOW), bar_height_bits(BAR_HIGH));
        let looks = [(100, 0), (200, BAR_TOP | BAR_GLASS | high), (150, BAR_LEFT | BAR_GLASS), (125, BAR_RIGHT | low), (200, BAR_DOCK | high), (100, BAR_DOCK | BAR_TOP | BAR_GLASS | low),
            (150, BAR_DOCK | BAR_LEFT), (100, BAR_DOCK | BAR_RIGHT | BAR_GLASS | BAR_TWELVE | BAR_NO_DATE)];
        let looks = only.map_or(&looks[..], |at| &looks[at % looks.len()..][..1]);
        for (round, &(percent, set)) in looks.iter().enumerate() {
            d.rescale(Scale::new(percent)).unwrap();
            d.set_bar(Look(set | BAR_MOTION_NONE));
            d.net = Net { health: [Health::Online, Health::Offline, Health::NoCable][round % 3], name: "Heimnetz".into(), lines: vec![("Adresse", "10.0.2.15".into()), ("Router", "10.0.2.2".into()), ("Namensserver", "fe80:1234:5678:9abc:def0:1234:5678:9abc".into())] };
            d.energy.plan = energy::Plan(7);
            // Einer, ein paar und mehr, als Platz haben. Ganz ohne ist auch das Zeichen weg.
            assert!(d.agents_on(0).is_empty());
            // In jeder zweiten Lage steht auch das Kürzel des Layouts da.
            let layouts = layouts::pretend(if round % 2 == 1 { vec![0x409] } else { Vec::new() });
            d.renew_layout();
            assert_eq!(d.layout, (round % 2 == 1).then_some("DE"));
            let places = [d.signs_on(0), d.clock_on(0)];
            for count in [1, 3, 40] {
                let name = format!("KI-Agenten {percent} {set:#x} {count}");
                d.damage_taskbar();
                d.agents = (1..=count).map(|number| Agent { number, name: format!("Agent {number}"), folder: "webseite".into(), programs: number as usize }).collect();
                d.damage_taskbar();
                // Im Dock gehört das Zeichen mit auf die Fläche der Uhr, sie wächst genau darum.
                let more = match (d.has_dock(), d.dock.look.is_upright()) {
                    (false, _) => (0, 0),
                    (_, true) => (0, d.agents_long()),
                    _ => (d.agents_long(), 0),
                };
                let [signs, clock] = places.map(|area| (area.width(), area.height()));
                assert_eq!([d.signs_on(0), d.clock_on(0)].map(|area| (area.width(), area.height())), [signs, (clock.0 + more.0, clock.1 + more.1)], "{name}: Uhr anders groß");
                let sign = middle(d.agents_on(0));
                assert!(d.hit(sign.0, sign.1) == Hit::Agents && d.agents_on(0).meet(&d.signs_on(0)).is_empty(), "{name}: Zeichen nicht zu treffen");
                d.click(sign.0, sign.1);
                let (area, work) = (d.areas_at_bar()[0], d.work_area());
                assert!(d.shows_agents() && area.meet(&work) == area, "{name}: {area:?} in {work:?}");
                let parts = d.control_parts(&area, View::Agents);
                let rows = d.control_rows(View::Agents);
                assert!(rows > 0 && parts.len() == rows + 2 && (count == 40 || rows == count as usize), "{name}: {rows} Zeilen");
                for (i, (part, place)) in parts.iter().enumerate() {
                    assert!(place.meet(&area) == *place && parts[..i].iter().all(|other| other.1.meet(place).is_empty()), "{name}: {part:?} {place:?}");
                    let (x, y) = middle(*place);
                    assert!(d.hit(x, y) == Hit::Popup(Some(Spot::Control(*part))), "{name}: {part:?}");
                }
                // Gestoppt wird genau der, dessen Knopf es ist, und offen bleibt es, bis er weg ist.
                let (x, y) = middle(parts[rows - 1].1);
                d.click(x, y);
                assert!(core::mem::take(&mut *STOPPED.lock()) == [(d.session, rows as u32)] && d.shows_agents(), "{name}");
                let (x, y) = middle(parts[rows + 1].1);
                d.click(x, y);
                assert!(core::mem::take(&mut *STOPPED.lock()) == [(d.session, 0)], "{name}");
                if count == [1, 3, 40][round % 3] {
                    d.paint();
                    assert_eq!(d.stale(&d.all()), None, "{name}");
                }
                d.click(sign.0, sign.1);
                assert!(d.popup.is_none(), "{name}");
            }
            d.damage_taskbar();
            d.agents.truncate(2);
            d.damage_taskbar();
            let sign = middle(d.signs_on(0));
            assert!(d.hit(sign.0, sign.1) == Hit::Status, "{percent} {set:#x}: Zeichen nicht zu treffen");
            d.click(sign.0, sign.1);
            for (at, view) in [View::Main, View::Network, View::Energy, View::Power, View::Timer, View::Breath, View::Awake, View::Edit].into_iter().enumerate() {
                let name = format!("Kontrollzentrum {percent} {set:#x} {view:?}");
                if view != View::Main {
                    d.use_control(Part::Open(view));
                }
                // Ohne, mit einem und mit mehr Timern, als Platz haben
                d.pretend_counts([0, 1, 9][(round + usize::from(view == View::Timer)) % 3]);
                let (area, work) = (d.areas_at_bar()[0], d.work_area());
                assert!(d.control().is_some_and(|control| control.view == view) && area.meet(&work) == area, "{name}: {area:?} in {work:?}");
                let parts = d.control_parts(&area, view);
                for (i, (part, place)) in parts.iter().enumerate() {
                    // Der Kreis des Netzes und die Knöpfe eines Timers liegen ganz auf ihrer Kachel, das Minus auf einer Ecke.
                    let apart = |other: &(Part, Rect)| match (other.0, *part) {
                        (Part::Net, Part::Open(View::Network)) | (Part::Cup, Part::Open(View::Awake)) | (Part::Longer(_) | Part::End(_) | Part::Hold(_), Part::Open(View::Timer)) => other.1.meet(place) == other.1,
                        (Part::Out(own), Part::Held(tile)) if own == tile => true,
                        _ => other.1.meet(place).is_empty(),
                    };
                    assert!(place.meet(&area) == *place && place.width().min(place.height()) >= 24 && parts[..i].iter().all(apart), "{name}: {part:?} {place:?}");
                    let (x, y) = middle(*place);
                    assert!(d.hit(x, y) == Hit::Popup(Some(Spot::Control(*part))), "{name}: {part:?}");
                }
                let (x, y) = middle(parts[parts.len() - 1].1);
                d.to(x, y);
                // Alles zu zeichnen dauert, deshalb in jeder Lage nur eine der Ansichten.
                if at == (round + only.unwrap_or(0) / looks.len().max(8)) % 7 {
                    d.paint();
                    assert_eq!(d.stale(&d.all()), None, "{name}");
                }
                if view != View::Main {
                    d.use_control(Part::Back);
                }
            }
            // Ein Klick auf das Zeichen schließt es wieder, einer daneben auch.
            d.click(sign.0, sign.1);
            assert!(d.popup.is_none());
            d.click(sign.0, sign.1);
            let area = d.areas_at_bar()[0];
            d.click(area.left - 5, (area.top + area.bottom) / 2);
            assert!(d.popup.is_none());
            d.paint();
            assert_eq!(d.stale(&d.all()), None, "Kontrollzentrum {percent} {set:#x}: danach");
            d.damage_taskbar();
            d.agents.clear();
            d.damage_taskbar();
            layouts::pretend(layouts);
            d.renew_layout();
        }
        // Nur mit Tasten
        d.rescale(Scale::ONE).unwrap();
        d.set_bar(Look::default());
        d.held = [0; 4];
        let press = |d: &mut Desktop, code: u8| for down in [true, false] {
            d.key(Key { code, scan: 1, extended: false, down, c: None, dead: None }, &Keyboard::default());
        };
        let windows_a = |d: &mut Desktop| for (code, down) in [(0x5b, true), (0x41, true), (0x41, false), (0x5b, false)] {
            d.key(Key { code, scan: 1, extended: false, down, c: None, dead: None }, &Keyboard::default());
        };
        windows_a(d);
        assert!(d.chosen_control() == Some(Part::Open(View::Network)) && !d.start.open);
        for (code, wanted) in [(0x27, Part::Open(View::Energy)), (0x28, Part::Quiet), (0x25, Part::Open(View::Timer)), (0x28, Part::Dark), (0x27, Part::Help), (0x26, Part::Quiet), (0x26, Part::Open(View::Energy)), (0x25, Part::Open(View::Network)), (0x25, Part::Net), (0x27, Part::Open(View::Network)), (0x23, Part::Open(View::Power)),
            (0x09, Part::Net), (0x09, Part::Open(View::Network)), (0x09, Part::Open(View::Energy))] {
            press(d, code);
            assert!(d.chosen_control() == Some(wanted), "{code:#x}: {:?} statt {wanted:?}", d.chosen_control());
        }
        d.paint();
        // Hinein, wählen, zurück, schließen
        press(d, 0x0d);
        assert!(d.control().is_some_and(|control| control.view == View::Energy) && d.times() == [5, 7, 10, 30, 60, 0]);
        press(d, 0x23);
        press(d, 0x26);
        press(d, 0x20);
        assert!(d.dark() == 0 && energy::changed() == Some(d.energy.plan.0) && start::remembers(), "{}", d.dark());
        press(d, 0x1b);
        assert!(d.chosen_control() == Some(Part::Open(View::Energy)));
        // Der Kreis trennt das Netz und verbindet es wieder, in der Kachel und in der Ansicht dahinter.
        for (view, health, wish) in [(View::Main, Health::Online, 1), (View::Main, Health::LineOff, 2), (View::Network, Health::LineOff, 2), (View::Network, Health::NoCable, 1)] {
            d.net.health = health;
            d.damage_net();
            d.turn_control(view, None);
            let place = d.control_place(Part::Net).unwrap();
            d.click((place.left + place.right) / 2, (place.top + place.bottom) / 2);
            assert!(LINE_WISH.swap(0, Relaxed) == wish && d.control().is_some_and(|control| control.view == view), "{view:?}, {health:?}");
            d.paint();
            assert_eq!(d.stale(&d.all()), None, "{view:?}, {health:?}");
        }
        d.net.health = Health::NoCard;
        assert!(d.control_place(Part::Net).is_none());
        d.net.health = Health::Online;
        d.turn_control(View::Main, None);
        // Die Schalter wirken und lassen es offen.
        for _ in 0..2 {
            let before = d.has_quiet();
            d.use_control(Part::Quiet);
            assert!(d.has_quiet() != before && d.control().is_some());
        }
        for dark in [true, false] {
            d.use_control(Part::Dark);
            assert!(grafik::is_dark() == dark && d.control().is_some() && start::remembers());
            d.paint();
            assert_eq!(d.stale(&d.all()), None, "Dunkel: {dark}");
        }
        // Ein Rechtsklick schaltet nichts um, sondern führt in die passenden Einstellungen.
        for (part, address) in [(Part::Quiet, "ms-settings:notifications"), (Part::Net, "ms-settings:network"), (Part::Open(View::Energy), "ms-settings:powersleep"), (Part::Lock, "ms-settings:signinoptions")] {
            let (quiet, place) = (d.has_quiet(), d.control_place(part).unwrap());
            d.to((place.left + place.right) / 2, (place.top + place.bottom) / 2);
            d.buttons(2);
            d.buttons(0);
            assert!(d.control().is_none() && d.popup.is_some() && d.lock.is_none() && d.has_quiet() == quiet && LINE_WISH.load(Relaxed) == 0, "{part:?}: Rechtsklick");
            d.paint();
            assert_eq!(d.stale(&d.all()), None, "{part:?}: Menü");
            d.use_popup(Spot::Row(0));
            assert!(d.popup.is_none() && start::next_chosen().as_deref() == Some(address), "{part:?}: falsche Einstellungen");
            windows_a(d);
        }
        press(d, 0x1b);
        assert!(d.popup.is_none());
        windows_a(d);
        windows_a(d);
        assert!(d.popup.is_none());
        windows_a(d);
        d.use_control(Part::Lock);
        assert!(d.lock.is_some() && d.popup.is_none());
        d.unlock();
        d.finish_passage();
        tiles::test(d);
        news::start_over(d);
        d.energy.plan = plan;
        d.held = [0; 4];
        d.set_bar(look);
        d.to(pointer.0, pointer.1);
        d.rescale(Scale::new(scale)).unwrap();
        d.damage(d.all());
        d.paint();
    });
    want();
    crate::println!("Test Kontrollzentrum: OK");
}
/// Bei verschieden großen Bildschirmen: Das Zeichen der KI-Agenten steht auf jedem in dessen Größe, und die Knöpfe sind genau dort, wo sie zu sehen sind.
#[cfg(feature = "selftest")]
pub(super) fn test_mixed(d: &mut Desktop) {
    let (look, pointer) = (d.dock.look, d.pointer);
    let middle = |area: Rect| ((area.left + area.right) / 2, (area.top + area.bottom) / 2);
    let accent = grafik::accent(d.tint);
    for set in [0, BAR_DOCK, BAR_LEFT] {
        d.set_bar(Look(set));
        d.damage_taskbar();
        d.agents = (1..=2).map(|number| Agent { number, name: format!("Agent {number}"), folder: "webseite".into(), programs: 1 }).collect();
        d.damage_taskbar();
        for at in 0..d.count_screens() {
            let name = format!("KI-Agenten {set:#x} auf {at}");
            let sign = middle(d.agents_on(at));
            d.click(sign.0, sign.1);
            d.end_motions();
            d.paint();
            let area = d.areas_at_bar()[0];
            assert!(d.shows_agents() && area.meet(&d.area_on(at)) == area, "{name}: {area:?}");
            assert_eq!(d.stale(&d.all()), None, "{name}");
            let parts = d.control_parts(&area, View::Agents);
            let all = parts.iter().find(|part| part.0 == Part::StopAll).unwrap().1;
            let y = middle(all).1;
            assert!([all.left + 3, all.right - 4].map(|x| d.seen((x, y))) == [accent; 2] && [all.left - 3, all.right + 3].iter().all(|&x| d.seen((x, y)) != accent), "{name}: Knopf nicht an seiner Stelle");
            for (x, stopped) in [(all.left + 1, &[(d.session, 0)][..]), (all.left - 2, &[]), (all.right - 2, &[(d.session, 0)]), (all.right + 1, &[])] {
                d.click(x, y);
                assert!(core::mem::take(&mut *STOPPED.lock()) == stopped && d.shows_agents(), "{name}: Klick bei {x} in {all:?}");
            }
            d.click(sign.0, sign.1);
            assert!(d.popup.is_none(), "{name}");
        }
        d.damage_taskbar();
        d.agents.clear();
        d.damage_taskbar();
        d.paint();
        assert_eq!(d.stale(&d.all()), None, "Zeichen bleibt stehen, {set:#x}");
    }
    d.set_bar(look);
    d.to(pointer.0, pointer.1);
}
