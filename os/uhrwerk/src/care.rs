// SPDX-License-Identifier: GPL-2.0-or-later
//! Wohlbefinden: merkt, wenn jemand hängen bleibt, und erinnert an Pausen. Ab Werk ist alles aus. Hier wird nur gerechnet, hinsehen und
//! fragen tut der Schreibtisch. Es wird nie ein Programm geschlossen.
use crate::{clean, times::{is_private, Program}, DAY};
use alloc::{format, string::{String, ToString}, vec::Vec};

/// So lange ohne Eingabe ist es eine Pause, in Sekunden.
const PAUSE: u64 = 5 * 60;
/// Lag so viel zwischen zwei Blicken, hat der PC geschlafen.
const GAP: u64 = 60;
/// So lange am Stück gescrollt, ohne zu tippen, ist endlos.
pub const ENDLESS: u64 = 10 * 60;
/// Ohne Mausrad in dieser Zeit ist es Lesen und kein Scrollen mehr.
const STILL: u64 = 45;
/// „Noch 5 Minuten“ und „Ich brauche es kurz“
pub const MORE: u64 = 5 * 60;
pub const SHORT: u64 = 2 * 60;
/// Wie lange jemand etwas tun muss, bis der Hinweis kommt
const EYES: u64 = 20 * 60;
const STAND: u64 = 60 * 60;
const DRINK: u64 = 90 * 60;
/// Einmal ein- oder ausatmen in Millisekunden, und wie oft in einer Minute
pub const BREATH: u64 = 4000;
pub const BREATHS: u64 = 15;
const MOST_LIMITS: usize = 30;
const MOST_VIDEOS: usize = 100;
const MOST_SPANS: usize = 20;
const MOST_PLACES: usize = 100;

/// Seiten, die am Titel des Fensters zu erkennen sind: Name und woran der Titel endet
pub const SITES: [(&str, &[&str]); 12] = [("YouTube", &["YouTube"]), ("Instagram", &["Instagram", "Instagram photos and videos", "Instagram-Fotos und -Videos"]), ("TikTok", &["TikTok"]), ("Facebook", &["Facebook"]),
    ("X", &["X"]), ("Reddit", &["Reddit", "Reddit – Dive into anything", "Reddit - Dive into anything", "Reddit - The heart of the internet"]), ("Twitch", &["Twitch"]), ("Pinterest", &["Pinterest"]), ("Netflix", &["Netflix"]), ("Threads", &["Threads"]), ("Bluesky", &["Bluesky"]), ("9GAG", &["9GAG"])];
/// Browser an ihrem Programm und wie sie im Titel heißen
const BROWSERS: [(&str, &str, &[&str]); 8] = [("firefox.exe", "Firefox", &["Mozilla Firefox"]), ("chrome.exe", "Chrome", &["Google Chrome"]), ("msedge.exe", "Edge", &["Microsoft\u{200b} Edge", "Microsoft Edge"]),
    ("brave.exe", "Brave", &["Brave"]), ("vivaldi.exe", "Vivaldi", &["Vivaldi"]), ("opera.exe", "Opera", &["Opera"]), ("zen.exe", "Zen", &["Zen Browser", "Zen"]), ("chromium.exe", "Chromium", &["Chromium"])];
/// Steht so etwas im Titel, ist ein Video ziemlich sicher für die Arbeit.
const WORK: [&str; 14] = ["tutorial", "schulung", "kurs", "lektion", "vorlesung", "webinar", "training", "anleitung", "lecture", "course", "lesson", "how to", "konferenz", "keynote"];

/// Der Name eines Browsers, wenn dieses Programm einer ist
pub fn browser(path: &str) -> Option<&'static str> {
    let file = path.rsplit('\\').next().unwrap_or(path);
    BROWSERS.iter().find(|own| own.0.eq_ignore_ascii_case(file)).map(|own| own.1)
}
/// Zerlegt den Titel eines Browserfensters: die Seite, wenn NyuOS sie kennt, und was davor steht
pub fn site<'a>(path: &str, title: &'a str) -> Option<(&'static str, &'a str)> {
    let name = browser(path)?;
    let own = BROWSERS.iter().find(|own| own.1 == name)?;
    // „Seite — Mozilla Firefox“: der letzte Strich trennt den Browser ab. Edge schreibt noch das Profil dazwischen.
    let mut rest = title.trim();
    if let Some(before) = own.2.iter().find_map(|end| rest.strip_suffix(end)) {
        rest = before.trim_end().trim_end_matches(['-', '–', '—']).trim_end();
    }
    for _ in 0..2 {
        for (site, ends) in SITES {
            for end in ends {
                let Some(before) = rest.strip_suffix(end) else { continue };
                let before = before.trim_end();
                if before.is_empty() {
                    return Some((site, ""));
                }
                // „X“ endet auch „Mac OS X“, deshalb muss ein Trenner davor stehen.
                let cut = before.trim_end_matches(['-', '–', '—', '/', '•', '|', ':']);
                // „(3) YouTube“ ist die Startseite mit neuen Mitteilungen.
                if cut.len() < before.len() || before.starts_with('(') && before.ends_with(')') {
                    return Some((site, if cut.len() < before.len() { without_count(cut.trim()) } else { "" }));
                }
            }
        }
        rest = rest[..rest.rfind([' ', '\u{a0}']).filter(|_| name == "Edge").and_then(|_| rest.rfind(" - "))?].trim_end();
    }
    None
}
/// „(3) Titel“ zählt nur neue Mitteilungen mit, es ist derselbe Titel.
fn without_count(title: &str) -> &str {
    match title.strip_prefix('(').and_then(|rest| rest.split_once(") ")) {
        Some((count, rest)) if count.chars().all(|c| c.is_ascii_digit() || c == '+') => rest,
        _ => title,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Default)]
pub enum Level {
    #[default]
    Off,
    Remind,
    Strict,
}
/// So viel am Tag für eine Seite oder ein Programm. Bei einer Seite ist der Pfad leer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Limit {
    pub what: Program,
    pub minutes: u32,
}
/// Eine Zeit in der Woche. Bit 0 der Tage ist Montag, die Minuten zählen ab Mitternacht.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub name: String,
    pub days: u8,
    pub from: u16,
    pub to: u16,
    pub on: bool,
}
impl Span {
    pub fn holds(&self, wall: u64) -> bool {
        let (day, minute) = (wall / DAY % 7, (wall % DAY / 60) as u16);
        let on = |day: u64| self.days >> day & 1 != 0;
        // Über Mitternacht gehört der Morgen noch zum Tag davor.
        self.on && if self.from <= self.to { on(day) && (self.from..self.to).contains(&minute) } else { on(day) && minute >= self.from || on((day + 6) % 7) && minute < self.to }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hint {
    Eyes,
    Stand,
    Drink,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Care {
    pub level: Level,
    pub limits: Vec<Limit>,
    /// Endloses Scrollen auch auf anderen Seiten erkennen
    pub endless: bool,
    /// Videos für die Arbeit laufen weiter.
    pub work: bool,
    pub only_focus: bool,
    /// Titel eines Videos und ob es für die Arbeit ist
    pub videos: Vec<(String, bool)>,
    pub spans: Vec<Span>,
    /// Was in den Fokuszeiten trotzdem melden darf
    pub allowed: Vec<Program>,
    /// Augen, Aufstehen, Trinken
    pub hints: [bool; 3],
    /// Ab dieser Minute ist Feierabend.
    pub evening: Option<u16>,
}
impl Care {
    pub const NEW: Self = Care { level: Level::Off, limits: Vec::new(), endless: true, work: true, only_focus: false, videos: Vec::new(), spans: Vec::new(), allowed: Vec::new(), hints: [false; 3], evening: None };
    /// Muss überhaupt jemand hinsehen?
    pub fn is_on(&self) -> bool {
        self.level > Level::Off || self.hints.contains(&true)
    }
    /// Läuft gerade eine Fokuszeit?
    pub fn span(&self, wall: u64) -> Option<&Span> {
        self.spans.iter().find(|span| span.holds(wall))
    }
    /// So lange dauert die laufende Fokuszeit noch, in Sekunden.
    pub fn left(&self, wall: u64) -> Option<u64> {
        let end = u64::from(self.span(wall)?.to) * 60;
        Some((end + DAY - wall % DAY - 1) % DAY + 1)
    }
    pub fn is_evening(&self, wall: u64) -> bool {
        // Bis vier Uhr früh ist noch Abend.
        self.evening.is_some_and(|from| { let minute = (wall % DAY / 60) as u16; minute >= from || minute < 240 && from >= 240 })
    }
    pub fn limit(&self, place: &Place) -> Option<&Limit> {
        self.limits.iter().find(|limit| place.is(&limit.what))
    }
    /// Ist dieses Video für die Arbeit? Weiß es niemand, wird gefragt.
    pub fn video(&self, title: &str) -> Option<bool> {
        if let Some(own) = self.videos.iter().find(|own| own.0 == clean(title)) {
            return Some(own.1);
        }
        let small = title.to_lowercase();
        WORK.iter().any(|word| small.contains(word)).then_some(true)
    }
    /// Ein Auftrag, die Teile hinter „wohl“
    pub(crate) fn obey(&mut self, parts: &[&str]) -> Option<()> {
        let number = |at: usize| parts.get(at)?.parse::<u32>().ok();
        match *parts {
            ["stufe", _] => self.level = *[Level::Off, Level::Remind, Level::Strict].get(number(1)? as usize)?,
            ["grenze", path, name, _] => {
                let (what, minutes) = (Program::new(path, name), number(3)?);
                let at = self.limits.iter().position(|own| own.what.path.eq_ignore_ascii_case(&what.path) && (!what.path.is_empty() || own.what.name == what.name));
                match at {
                    Some(at) if minutes == 0 => { self.limits.remove(at); }
                    Some(at) => self.limits[at].minutes = minutes.clamp(5, 600),
                    None if minutes == 0 || what.name.is_empty() || self.limits.len() >= MOST_LIMITS => return None,
                    None => self.limits.push(Limit { what, minutes: minutes.clamp(5, 600) }),
                }
            }
            ["endlos"] => self.endless ^= true,
            ["arbeit"] => self.work ^= true,
            ["nur-fokus"] => self.only_focus ^= true,
            ["video", title, _] => {
                let title = clean(title);
                self.videos.retain(|own| own.0 != title);
                if self.videos.len() >= MOST_VIDEOS {
                    self.videos.remove(0);
                }
                self.videos.push((title, number(2)? != 0));
            }
            ["video-weg", title] => self.videos.retain(|own| own.0 != title),
            ["zeit", _, name, _, _, _] => {
                let (at, days, from, to) = (number(1)? as usize, number(3).filter(|&days| (1..128).contains(&days))?, number(4).filter(|&at| at < 1440)?, number(5).filter(|&at| at < 1440)?);
                if clean(name).is_empty() || from == to || at > self.spans.len() || at >= MOST_SPANS {
                    return None;
                }
                let span = Span { name: clean(name), days: days as u8, from: from as u16, to: to as u16, on: true };
                if at < self.spans.len() { self.spans[at] = span } else { self.spans.push(span) }
            }
            ["zeit-an", _] => self.spans.get_mut(number(1)? as usize)?.on ^= true,
            ["zeit-weg", _] => {
                let at = number(1)? as usize;
                self.spans.get(at)?;
                self.spans.remove(at);
            }
            ["darf", path, name] => {
                let program = Program::new(path, name);
                let before = self.allowed.len();
                self.allowed.retain(|own| !own.path.eq_ignore_ascii_case(&program.path));
                if self.allowed.len() == before {
                    if program.path.is_empty() || before >= MOST_LIMITS {
                        return None;
                    }
                    self.allowed.push(program);
                }
            }
            ["hinweis", _] => *self.hints.get_mut(number(1)? as usize)? ^= true,
            ["feierabend", ""] => self.evening = None,
            ["feierabend", _] => self.evening = Some(number(1).filter(|&at| at < 1440)? as u16),
            // Speichern und löschen muss, wer die Tage hat.
            ["jetzt" | "leeren" | "zeigen"] => {}
            _ => return None,
        }
        Some(())
    }
    pub(crate) fn write(&self) -> String {
        if *self == Self::NEW {
            return String::new();
        }
        let bits = [self.endless, self.work, self.only_focus, self.hints[0], self.hints[1], self.hints[2]].iter().enumerate().fold(0, |bits, (at, &on)| bits | u32::from(on) << at);
        let mut text = format!("G\t{}\t{bits}\t{}\n", self.level as u8, self.evening.map_or("-".into(), |at| at.to_string()));
        self.limits.iter().for_each(|own| text += &format!("GL\t{}\t{}\t{}\n", own.minutes, own.what.path, own.what.name));
        self.videos.iter().for_each(|own| text += &format!("GV\t{}\t{}\n", u8::from(own.1), own.0));
        self.spans.iter().for_each(|own| text += &format!("GZ\t{}\t{}\t{}\t{}\t{}\n", u8::from(own.on), own.days, own.from, own.to, own.name));
        self.allowed.iter().for_each(|own| text += &format!("GD\t{}\t{}\n", own.path, own.name));
        text
    }
    pub(crate) fn read_line(&mut self, kind: &str, parts: &[&str]) -> Option<()> {
        let text = |at: usize| parts.get(at).copied();
        let number = |at: usize| text(at)?.parse::<u32>().ok();
        match kind {
            "G" => {
                self.level = *[Level::Off, Level::Remind, Level::Strict].get(number(0)? as usize)?;
                let bits = number(1)?;
                let on = |at: u32| bits >> at & 1 != 0;
                (self.endless, self.work, self.only_focus, self.hints) = (on(0), on(1), on(2), [on(3), on(4), on(5)]);
                self.evening = number(2).filter(|&at| at < 1440).map(|at| at as u16);
            }
            "GL" if self.limits.len() < MOST_LIMITS => self.limits.push(Limit { what: Program::new(text(1)?, text(2)?), minutes: number(0)?.clamp(5, 600) }),
            "GV" if self.videos.len() < MOST_VIDEOS => self.videos.push((clean(text(1)?), number(0)? != 0)),
            "GZ" if self.spans.len() < MOST_SPANS => {
                let minute = |at: usize| number(at).filter(|&at| at < 1440).map(|at| at as u16);
                self.spans.push(Span { on: number(0)? != 0, days: number(1).filter(|&days| (1..128).contains(&days))? as u8, from: minute(2)?, to: minute(3)?, name: clean(text(4)?) });
            }
            "GD" if self.allowed.len() < MOST_LIMITS => self.allowed.push(Program::new(text(0)?, text(1)?)),
            _ => {}
        }
        Some(())
    }
}

/// Eine Seite, über alle Browser zusammen, oder ein Programm
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Place {
    /// Leer bei einer Seite
    pub path: String,
    pub name: String,
    /// Wie lange heute, in Sekunden. Bei einer Seite steht dabei, in welchem Browser.
    pub parts: Vec<(String, u32)>,
}
impl Place {
    pub fn total(&self) -> u32 {
        self.parts.iter().map(|part| part.1).sum()
    }
    fn is(&self, what: &Program) -> bool {
        self.path.eq_ignore_ascii_case(&what.path) && (!what.path.is_empty() || self.name == what.name)
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Day {
    /// Sekunden am Bildschirm je Stunde
    pub hours: [u32; 24],
    pub places: Vec<Place>,
    pub pauses: u32,
}
impl Day {
    pub fn total(&self) -> u64 {
        self.hours.iter().map(|&hour| u64::from(hour)).sum()
    }
    fn find(&mut self, path: &str, name: &str) -> Option<usize> {
        let what = Program::new(path, name);
        let at = self.places.iter().position(|place| place.is(&what));
        if at.is_none() && self.places.len() < MOST_PLACES {
            self.places.push(Place { path: what.path, name: what.name, parts: Vec::new() });
            return Some(self.places.len() - 1);
        }
        at
    }
    fn add(&mut self, path: &str, name: &str, part: &str, long: u32) {
        let Some(at) = self.find(path, name) else { return };
        let parts = &mut self.places[at].parts;
        match parts.iter_mut().find(|own| own.0 == part) {
            Some(own) => own.1 += long,
            None => parts.push((part.into(), long)),
        }
    }
    pub fn write(&self) -> Vec<String> {
        let hours = self.hours.iter().fold(format!("H\t{}", self.pauses), |text, hour| text + &format!("\t{hour}"));
        let places = self.places.iter().flat_map(|place| place.parts.iter().map(move |part| format!("O\t{}\t{}\t{}\t{}", part.1, part.0, place.path, place.name)));
        [hours].into_iter().chain(places).collect()
    }
    pub fn read<'a>(lines: impl Iterator<Item = &'a str>) -> Self {
        let mut day = Day::default();
        for line in lines {
            let parts: Vec<&str> = line.split('\t').collect();
            match (parts[0], parts.len()) {
                ("H", 26) => {
                    day.pauses = parts[1].parse().unwrap_or(0);
                    day.hours.iter_mut().zip(&parts[2..]).for_each(|(hour, part)| *hour = part.parse::<u32>().unwrap_or(0).min(3600));
                }
                ("O", 5) => if let Ok(long) = parts[1].parse::<u32>() {
                    day.add(parts[3], parts[4], parts[2], long.min(DAY as u32));
                },
                _ => {}
            }
        }
        day
    }
}

/// Was gerade zu sehen ist. Alle Zeiten in Sekunden seit 1601.
pub struct Seen<'a> {
    pub wall: u64,
    pub touched: u64,
    pub typed: u64,
    pub scrolled: u64,
    pub front: Option<&'a Program>,
    pub title: &'a str,
    /// Läuft die Uhr „Fokus“ gerade?
    pub focus: bool,
    /// Und soll dabei Ablenkung gleich zur Seite?
    pub shut: bool,
}
/// Was der Schreibtisch jetzt tun soll
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Freundliche Karte. Die Minuten sind die von heute, bei endlosem Scrollen die am Stück.
    Remind { place: String, minutes: u32, endless: bool },
    /// Nach zehn Sekunden zur Seite legen. `focus`: weil gerade eine Runde läuft
    Aside { place: String, minutes: u32, endless: bool, video: bool, focus: bool },
    /// Ist dieses Video für die Arbeit?
    Work { title: String },
    Hint(Hint),
}
#[derive(Clone, Debug, Default)]
pub struct Watcher {
    pub date: u64,
    pub day: Day,
    last: u64,
    /// Programm, Name und Seite dessen, was vorn ist. Nichts bei einem privaten Fenster.
    front: Option<(Program, Option<&'static str>)>,
    /// So lange wird schon am Stück gescrollt.
    streak: u64,
    /// So lange am Stück am Bildschirm: Augen, Aufstehen, Trinken
    sat: [u64; 3],
    away: bool,
    /// Bis dahin ist Ruhe, für diesen Ort.
    quiet: Option<(String, u64)>,
    /// Nach diesem Video wurde schon gefragt.
    asked: String,
    /// Dieses Video ist keines für die Arbeit, auch wenn sich das niemand merken soll.
    leisure: String,
    /// Hier steht schon eine Karte. Bis jemand antwortet, kommt keine zweite.
    pub waits: bool,
}
impl Watcher {
    pub fn new(date: u64, day: Day) -> Self {
        Watcher { date, day, ..Self::default() }
    }
    /// Für diesen Ort ist erst einmal Ruhe.
    pub fn rest(&mut self, place: &str, wall: u64, long: u64) {
        (self.quiet, self.waits, self.streak) = (Some((place.into(), wall + long)), false, 0);
    }
    pub fn is_leisure(&mut self, title: &str) {
        self.leisure = title.into();
    }
    /// Liefert, was zu fragen ist, und den Tag von gestern, wenn gerade einer zu Ende ging.
    pub fn see(&mut self, care: &Care, seen: &Seen) -> (Option<Ask>, Option<(u64, Day)>) {
        let date = seen.wall / DAY;
        let gone = seen.wall.checked_sub(self.last).filter(|&gone| gone <= GAP);
        let mut done = None;
        if date != self.date {
            let old = core::mem::take(&mut self.day);
            done = (self.date != 0 && old != Day::default()).then_some((self.date, old));
            self.date = date;
        }
        self.last = seen.wall;
        let before = self.front.take();
        if !care.is_on() && !seen.shut {
            (self.streak, self.sat, self.waits) = (0, [0; 3], false);
            return (None, done);
        }
        let away = seen.wall.saturating_sub(seen.touched) >= PAUSE || seen.front.is_none() && gone.is_none();
        if away {
            if !self.away && self.sat[1] > 0 {
                self.day.pauses += 1;
            }
            (self.away, self.streak, self.sat) = (true, 0, [0; 3]);
            return (None, done);
        }
        self.away = false;
        let private = is_private(seen.title);
        let found = seen.front.and_then(|front| site(&front.path, seen.title)).filter(|_| !private);
        let now = seen.front.filter(|_| !private).map(|front| (front.clone(), found.map(|found| found.0)));
        let Some(gone) = gone else {
            self.front = now;
            return (None, done);
        };
        // Seit dem letzten Blick
        self.day.hours[(seen.wall % DAY / 3600) as usize] += gone as u32;
        self.sat.iter_mut().for_each(|sat| *sat += gone);
        if let Some((program, site)) = &before {
            self.day.add(&program.path, &program.name, "", gone as u32);
            if let (Some(site), Some(browser)) = (site, browser(&program.path)) {
                self.day.add("", site, browser, gone as u32);
            }
        }
        let same = before == now && now.is_some();
        let scrolls = same && seen.wall.saturating_sub(seen.scrolled) <= STILL && seen.typed + self.streak + gone < seen.wall;
        self.streak = if scrolls { self.streak + gone } else { 0 };
        self.front = now;
        (self.ask(care, seen, found.map(|found| found.1)).or_else(|| self.hint(care)), done)
    }
    fn ask(&mut self, care: &Care, seen: &Seen, video: Option<&str>) -> Option<Ask> {
        if self.waits || !seen.shut && (care.level == Level::Off || care.only_focus && !seen.focus && care.span(seen.wall).is_none()) {
            return None;
        }
        let (program, site) = self.front.clone()?;
        // Die Seite geht vor, sonst zählt das Programm.
        let place = site.and_then(|site| self.day.places.iter().find(|place| place.path.is_empty() && place.name == site));
        let place = place.filter(|place| seen.shut || care.limit(place).is_some()).or_else(|| self.day.places.iter().find(|place| place.path.eq_ignore_ascii_case(&program.path)))?;
        let name = if site.is_some() && !place.path.is_empty() { site?.to_string() } else { place.name.clone() };
        if self.quiet.as_ref().is_some_and(|quiet| quiet.0 == name && seen.wall < quiet.1) {
            return None;
        }
        let shut = seen.shut && (place.path.is_empty() || care.limit(place).is_some());
        let over = shut || care.limit(place).is_some_and(|limit| place.total() >= limit.minutes * 60);
        // Endlos scrollen kann man nur im Browser. Woanders liest jemand ein langes Dokument.
        let endless = !over && care.endless && self.streak >= ENDLESS && browser(&program.path).is_some();
        if !over && !endless {
            return None;
        }
        let video = video.filter(|title| over && name == "YouTube" && !title.is_empty());
        if let Some(title) = video.filter(|_| care.work) {
            match care.video(title).or((self.leisure == title).then_some(false)) {
                Some(true) => return None,
                // Im Zweifel wird gefragt und nichts angehalten.
                None if self.asked != title => {
                    (self.asked, self.waits) = (title.into(), true);
                    return Some(Ask::Work { title: title.into() });
                }
                None => return None,
                Some(false) => {}
            }
        }
        let minutes = if endless { (self.streak / 60) as u32 } else { place.total() / 60 };
        self.waits = true;
        Some(if shut || care.level == Level::Strict { Ask::Aside { place: name, minutes, endless, video: video.is_some(), focus: shut } } else { Ask::Remind { place: name, minutes, endless } })
    }
    fn hint(&mut self, care: &Care) -> Option<Ask> {
        if self.waits {
            return None;
        }
        let all = [(Hint::Stand, 1, STAND), (Hint::Drink, 2, DRINK), (Hint::Eyes, 0, EYES)];
        let (hint, at, _) = all.into_iter().find(|&(_, at, long)| care.hints[at] && self.sat[at] >= long)?;
        self.sat[at] = 0;
        // Wer aufsteht, ruht auch die Augen aus.
        if hint == Hint::Stand {
            self.sat[0] = 0;
        }
        Some(Ask::Hint(hint))
    }
}
