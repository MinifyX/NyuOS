// SPDX-License-Identifier: GPL-2.0-or-later
//! Wohlbefinden auf dem Schreibtisch: die Karten, wenn jemand hängen bleibt, und das Fenster, das danach klein am Rand liegt.
//!
//! Wann es so weit ist, entscheidet `uhrwerk::care`. Hier wird nie ein Programm geschlossen und nichts beendet. Alle Zustände ändern sich
//! nur in `animate_care` und beim Klicken, nie beim Zeichnen.
use super::{hotkeys::MEDIA, news::{card_inks, centered, wrapped}, notice::{self, want_ring, Mark}, paint::{cross, plate, TITLE_SIZE}, pill::faded, *};
use crate::{care, sound};
use alloc::format;
use grafik::{care::{site, HAND}, mix, motion::{placed, Curve, WHOLE}, readable, sign::{drawn, Stroke}, Canvas, Color, Soft, BOLD, NORMAL};
use uhrwerk::care::{Ask, Hint, MORE, SHORT};

/// Karten unten und in der Mitte: Breite, Rand, Ecken, Knöpfe
const WIDTH: i32 = 440;
const STRICT: i32 = 420;
const PAD: i32 = 20;
const RADIUS: i32 = 24;
const BUTTON: i32 = 42;
const GAP: i32 = 10;
const TILE: i32 = 50;
const RING: i32 = 124;
const LINE: i32 = 20;
/// Überschrift und kleine Schrift
const TITLE: i32 = 18;
const SMALL: i32 = 13;
/// Schalter „merken“ und die Zeile mit dem Programm in der strengen Karte
const KEEP: i32 = 30;
const ROW: i32 = 60;
/// Von so weit unten kommt sie, und so lange braucht sie.
const RISE: i32 = 24;
const COMES: u64 = 340 * MILLISECOND;
const GOES: u64 = 200 * MILLISECOND;
/// Schnell los und sanft ans Ziel
const EASE: Curve = Curve([160, 1000, 300, 1000]);
/// So lange bleibt Zeit, bevor etwas zur Seite rückt.
const WAITS: u64 = 10 * SECOND;
/// So lange dauert der Weg an den Rand.
const FLIES: u64 = 460 * MILLISECOND;
/// Danach steht fest, ob das Video wirklich still ist.
const SETTLES: u64 = 1200 * MILLISECOND;
/// Das kleine Fenster am Rand: größte Breite und Höhe des Bilds, Rand, Fuß, Ecken, Abstand nach rechts und unten
const PICTURE: (i32, i32) = (172, 116);
const FRAME: i32 = 6;
const FOOT: i32 = 36;
const ASIDE_RADIUS: i32 = 16;
const AWAY: (i32, i32) = (16, 72);
/// Farbe, die über dem Fenster liegt, bis es zur Seite rückt
const VEIL: (Color, u32) = (0x1c2145, 166);
const BLUE: Color = 0x4f6bd8;
const PALE: Color = 0x8197ff;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Spot {
    Body,
    /// „Noch 5 Minuten“, „Ich brauche es kurz“ oder „Nein, Freizeit“
    Less,
    /// „Zurück“ oder „Ja, Arbeit“
    Main,
    /// Für dieses Video merken
    Keep,
    /// Das kleine Fenster am Rand, und das Kreuz darauf
    Aside,
    Cross,
}
struct Card {
    ask: Ask,
    /// Seite oder Programm, um das es geht, und bei einem Programm sein Pfad
    place: String,
    path: String,
    window: u32,
    /// Was danach nach vorn kommt: Fenster, Pfad und Name
    back: Option<(u32, String, String)>,
    title: String,
    lines: Vec<String>,
    /// Nur bei der strengen: was unter dem Namen steht, und wie lange die Fokuszeit noch geht
    about: String,
    left: Option<String>,
    keep: bool,
    /// Nur zum Ansehen, es rückt nichts zur Seite.
    example: bool,
    since: u64,
    leaves: Option<u64>,
    /// So weit ist sie da, bis `WHOLE`
    now: i32,
    /// Von hier aus kommt oder geht sie gerade.
    from: i32,
    /// Bis dahin läuft der Ring, was davon übrig ist (Millisekunden), und wann das zuletzt nachgesehen wurde
    until: u64,
    rest: u64,
    seen: u64,
    /// Seit sie da ist, war das Programm zu hören.
    heard: bool,
    /// Das Fenster dahinter, unscharf
    soft: Option<Soft>,
}
impl Card {
    fn is_strict(&self) -> bool {
        matches!(self.ask, Ask::Aside { .. })
    }
}
struct Aside {
    window: u32,
    place: String,
    path: String,
    label: String,
    /// So groß wie das Fenster, solange es fliegt, danach klein
    picture: Surface,
    frame: Rect,
    area: Rect,
    since: u64,
    /// 0 = noch am Platz des Fensters, `WHOLE` = am Rand
    now: i32,
    back: bool,
    /// Ein Video wurde angehalten. Ab dann ist zu hören, ob das geklappt hat.
    check: Option<u64>,
}
#[derive(Default)]
pub struct Care {
    card: Option<Card>,
    aside: Option<Aside>,
}

/// Ist gerade Platz für eine Karte?
pub fn is_free() -> bool {
    with(|desktop| desktop.lock.is_none() && desktop.ask.is_none() && desktop.care.card.is_none()) == Some(true)
}
/// Fragt oder erinnert. `left`: So lange geht die Fokuszeit noch, in Sekunden. `false`, wenn es gerade nicht passt
pub fn show(ask: Ask, parts: Vec<String>, left: Option<u64>, example: bool) -> bool {
    with(|desktop| {
        if let Ask::Hint(hint) = ask {
            let (mark, title, text) = match hint {
                Hint::Eyes => (Mark::Eye, "Ruh kurz deine Augen aus", "Schau etwa 20 Sekunden weit in die Ferne."),
                Hint::Stand => (Mark::Walk, "Steh kurz auf", "Du bist seit einer Stunde am Stück hier."),
                Hint::Drink => (Mark::Drop, "Trink einen Schluck", "Du bist seit anderthalb Stunden dran."),
            };
            if !desktop.keeps_quiet() {
                desktop.tell_care(mark, title.into(), text.into(), String::new());
            }
            return true;
        }
        desktop.open_care(ask, parts, left, example)
    }) == Some(true)
}
/// „Firefox und Chrome zusammen“
fn together(parts: &[String]) -> Option<String> {
    match parts {
        [] | [_] => None,
        [first, .., last] if parts.len() == 2 => Some(format!("{first} und {last} zusammen")),
        _ => Some("Alle Browser zusammen".into()),
    }
}
fn eased(part: u64, whole: u64) -> i32 {
    EASE.at((part.min(whole) * WHOLE as u64 / whole) as i32)
}
fn between(from: i32, to: i32, part: i32) -> i32 {
    from + (i64::from(to - from) * i64::from(part) / i64::from(WHOLE)) as i32
}

struct Places {
    area: Rect,
    tile: Rect,
    /// Oberkanten von Überschrift, Text und Fußzeile
    title: i32,
    text: i32,
    foot: i32,
    keep: Rect,
    row: Rect,
    less: Rect,
    main: Rect,
}
impl Desktop {
    /// Das vorderste Fenster eines anderen Programms, auch wenn es gerade weggelegt ist
    fn way_back(&self, from: u32) -> Option<(u32, String, String)> {
        let (listed, own) = (self.listed(), self.find(from).map(dock::path_of).unwrap_or_default());
        let fits = |window: &&Window| listed.contains(&window.id) && {
            let path = dock::path_of(window);
            // Ein anderer Browser wäre nur die nächste Ablenkung.
            !path.is_empty() && !path.eq_ignore_ascii_case(&own) && !path.eq_ignore_ascii_case(start::CARE) && !care::is_browser(&path)
        };
        let open = self.windows.iter().rev().find(|window| window.is_shown() && fits(window));
        let window = open.or_else(|| self.windows.iter().rev().find(fits))?;
        let path = dock::path_of(window);
        Some((window.id, path.clone(), self.start.name_of(&path)))
    }
    fn open_care(&mut self, ask: Ask, parts: Vec<String>, left: Option<u64>, example: bool) -> bool {
        let Some(window) = self.front_window().filter(|_| self.lock.is_none() && self.ask.is_none() && self.care.card.as_ref().is_none_or(|card| example && card.example)) else { return false };
        let path = self.find(window).map(dock::path_of).unwrap_or_default();
        let back = self.way_back(window);
        let name = |most: i32, name: &str| notice::shorten(&notice::plain(name), most, |text| BOLD.width(text, TEXT_SIZE));
        let (mut about, mut keep) = (String::new(), false);
        let (place, title, text) = match &ask {
            Ask::Remind { place, minutes, endless: true } => {
                let text = match together(&parts) {
                    Some(all) => format!("Auf {place}, {all}. Lust auf eine Pause?"),
                    None => format!("Auf {place}. Lust auf eine Pause?"),
                };
                (place.clone(), format!("Du scrollst seit {minutes} Minuten"), text)
            }
            Ask::Remind { place, minutes, .. } => {
                let text = together(&parts).map_or(String::new(), |all| format!("{all}. ")) + "Mehr wolltest du heute nicht.";
                (place.clone(), format!("Heute schon {} {}", uhrwerk::long_text(u64::from(*minutes) * uhrwerk::MINUTE), name(180, place)), text)
            }
            Ask::Aside { place, minutes, endless, focus, .. } => {
                about = [Some(uhrwerk::long_text(u64::from(*minutes) * uhrwerk::MINUTE)), together(&parts)].into_iter().flatten().collect::<Vec<_>>().join(", ");
                let next = back.as_ref().map_or("Dann siehst du wieder den Schreibtisch.".into(), |back| format!("{} kommt gleich nach vorn.", name(220, &back.2)));
                (place.clone(), if *focus { "Gerade ist Fokus".into() } else if *endless { "Zeit für eine Pause".into() } else { "Für heute reicht es".into() }, next)
            }
            Ask::Work { title } => {
                keep = true;
                ("YouTube".into(), "Ist das für die Arbeit?".into(), format!("„{}“ kennt NyuOS noch nicht.", notice::shorten(&notice::plain(title), 480, |text| NORMAL.width(text, TEXT_SIZE))))
            }
            Ask::Hint(_) => return false,
        };
        let strict = matches!(ask, Ask::Aside { .. });
        let room = if strict { STRICT - 2 * PAD } else { WIDTH - 3 * PAD - TILE + 4 };
        let lines = wrapped(&text, room, 2, |text| NORMAL.width(text, TEXT_SIZE));
        if grafik::care::is_site(&place) {} else { self.fetch_icon(&path) }
        if let Some(back) = &back {
            self.fetch_icon(&back.1);
        }
        // Ohne Speicher dafür liegt nur die Farbe darüber.
        let soft = if strict { self.window_picture(window).and_then(|picture| Soft::new(&picture)) } else { None };
        let left = left.map(|left| format!("{}:{:02} Std.", left / 3600, left / 60 % 60)).filter(|_| strict);
        let (now, calm) = (time::now(), self.is_calm());
        self.damage_care(); // Ein Beispiel löst das vorige ab, und das war vielleicht größer.
        self.care.card = Some(Card { ask, place, path, window, back, title, lines, about, left, keep, example, since: now, leaves: None, now: if calm { WHOLE } else { 0 }, from: 0,
            until: now + WAITS, rest: WAITS / MILLISECOND, seen: now, heard: false, soft });
        self.sound("SystemNotification");
        self.damage_care();
        self.look();
        true
    }
    /// So liegt die Karte, wenn sie ganz da ist.
    fn care_places(&self, card: &Card) -> Places {
        let at = self.find(card.window).map_or(0, |window| self.screen_of(&window.frame));
        let (screen, work) = (self.area_on(at), self.work_on(at));
        let words = LINE * card.lines.len() as i32;
        let strict = card.is_strict();
        let wide = (if strict { STRICT } else { WIDTH }).min(screen.width() - 2 * PAD);
        let left = (screen.left + screen.right - wide) / 2;
        let inner = Rect { left: left + PAD, right: left + wide - PAD, top: 0, bottom: 0 };
        let mut y = if strict { 28 } else { PAD };
        let (tile, title, text);
        if strict {
            tile = Rect::sized((inner.left + inner.right - RING) / 2, y, RING, RING);
            title = tile.bottom + 16;
            text = title + 28;
            y = text + words + 16;
        } else {
            tile = Rect::sized(inner.left, y, TILE, TILE);
            title = y - 1;
            text = title + 25;
            y = tile.bottom.max(text + words) + 16;
        }
        let line = |y: i32, high: i32| Rect { top: y, bottom: y + high, ..inner };
        let row = if strict { line(y, ROW) } else { Rect::default() };
        y += if strict { ROW + 14 } else { 0 };
        let keep = if matches!(card.ask, Ask::Work { .. }) { line(y - 4, KEEP) } else { Rect::default() };
        y += if keep.is_empty() { 0 } else { KEEP + 8 };
        let half = (inner.width() - GAP) / 2;
        let (less, main) = (Rect::sized(inner.left, y, half, BUTTON), Rect::sized(inner.right - half, y, half, BUTTON));
        y += BUTTON;
        let foot = y + 12;
        y += if strict { 12 + LINE + 14 } else { PAD };
        // Unten bleibt Platz bis zur Leiste. Die strenge steht in der Mitte.
        let top = if strict { (screen.top + screen.bottom - y) / 2 } else { work.bottom - 20 - y }.max(screen.top);
        let down = |area: Rect| if area.is_empty() { area } else { area.moved(0, top) };
        Places { area: Rect::sized(left, top, wide, y), tile: down(tile), title: title + top, text: text + top, foot: foot + top, keep: down(keep), row: down(row), less: down(less), main: down(main) }
    }
    /// Das Stück Glas, auf dem sie sich bewegt. Leer, wenn keine da ist
    pub fn care_zone(&self) -> Rect {
        self.care.card.as_ref().filter(|_| self.lock.is_none()).map_or(Rect::default(), |card| {
            let area = self.care_places(card).area;
            Rect { bottom: area.bottom + RISE, ..area }
        })
    }
    fn damage_care(&mut self) {
        let zone = self.care_zone();
        if !zone.is_empty() {
            self.damage(zone.grown(SHADOW));
        }
        if let Some(frame) = self.care.card.as_ref().filter(|card| card.is_strict()).and_then(|card| self.find(card.window)).map(|window| window.frame) {
            self.damage(frame);
        }
    }
    fn damage_aside(&mut self) {
        if let Some(aside) = &self.care.aside {
            let area = self.aside_spot(aside).join(&aside.area);
            self.damage(area.grown(SHADOW));
        }
    }
    /// Unter diesem Fenster wartet eine strenge Karte. Klicks darin gehen das Programm nichts an.
    pub fn is_veiled(&self, window: u32) -> bool {
        self.care.card.as_ref().is_some_and(|card| card.window == window && card.is_strict() && card.leaves.is_none())
    }
    pub fn hit_care(&self, x: i32, y: i32) -> Option<Hit> {
        if let Some(card) = self.care.card.as_ref().filter(|card| card.leaves.is_none()) {
            let places = self.care_places(card);
            if places.area.contains(x, y) {
                let spots = [(Spot::Less, places.less), (Spot::Main, places.main), (Spot::Keep, places.keep)];
                return Some(Hit::Care(spots.into_iter().find(|spot| spot.1.contains(x, y)).map_or(Spot::Body, |spot| spot.0)));
            }
        }
        let aside = self.care.aside.as_ref().filter(|aside| !aside.back && aside.now == WHOLE && aside.area.contains(x, y))?;
        Some(Hit::Care(if self.cross_of(aside).contains(x, y) { Spot::Cross } else { Spot::Aside }))
    }
    fn cross_of(&self, aside: &Aside) -> Rect {
        Rect::sized(aside.area.right - FRAME - 28, aside.area.top + FRAME + 4, 24, 24)
    }
    /// Der Zeiger ist darauf oder nicht mehr.
    pub fn care_touched(&mut self, spot: Spot) {
        if matches!(spot, Spot::Aside | Spot::Cross) { self.damage_aside() } else if !self.care_zone().is_empty() { self.damage(self.care_zone()) }
    }
    /// Eine Taste, solange die strenge Karte steht. `true`: Das Programm dahinter erfährt nichts davon.
    pub fn care_key(&mut self, key: &Key, repeated: bool) -> bool {
        if !self.is_veiled(self.front_window().unwrap_or(0)) {
            return false;
        }
        if key.down && !repeated {
            match key.code {
                0x0d => self.press_care(Spot::Main),
                0x1b => self.press_care(Spot::Less),
                _ => {}
            }
        }
        true
    }
    pub fn press_care(&mut self, spot: Spot) {
        match spot {
            Spot::Aside => return self.take_aside_back(),
            Spot::Cross => return self.drop_aside(),
            Spot::Keep => {
                self.care.card.iter_mut().for_each(|card| card.keep = !card.keep);
                return self.damage_care();
            }
            Spot::Body => return,
            Spot::Less | Spot::Main => {}
        }
        let Some(card) = self.care.card.as_ref().filter(|card| card.leaves.is_none()) else { return };
        let (place, example, strict, back) = (card.place.clone(), card.example, card.is_strict(), card.back.clone());
        if let Ask::Work { title } = &card.ask {
            let (title, keep, yes) = (title.clone(), card.keep, spot == Spot::Main);
            if keep {
                want_ring(format!("wohl\tvideo\t{title}\t{}", u8::from(yes)));
            }
            self.close_care(0);
            if yes {
                return self.tell_care(Mark::Hand, "Läuft weiter".into(), if keep { "NyuOS merkt sich dieses Video.".into() } else { "Gilt nur für dieses Mal.".into() }, String::new());
            }
            // Beim nächsten Blick zählt es als Freizeit, dann kommt die richtige Karte.
            care::is_leisure(&title);
            return;
        }
        if spot == Spot::Less {
            self.close_care(if strict { SHORT } else { MORE });
            if !example {
                let (title, text) = if strict { ("Noch 2 Minuten", format!("Danach rückt {place} zur Seite.")) } else { ("Noch 5 Minuten", "Dann melde ich mich wieder.".into()) };
                self.tell_care(Mark::Clock, title.into(), text, String::new());
            }
            return;
        }
        if strict && !example {
            return self.put_aside();
        }
        let window = card.window;
        self.close_care(SHORT);
        if example {
            return;
        }
        match back {
            Some(back) => self.welcome_back(back, "Schön, dass du da bist.".into()),
            None => self.minimize(window),
        }
    }
    fn welcome_back(&mut self, (window, path, _): (u32, String, String), text: String) {
        if self.find(window).is_some() {
            self.restore(window);
        }
        self.tell_care(Mark::Hand, "Willkommen zurück".into(), text, path);
    }
    /// Die Karte geht wieder, und für diesen Ort ist so viele Sekunden Ruhe.
    fn close_care(&mut self, long: u64) {
        let Some(card) = self.care.card.as_mut().filter(|card| card.leaves.is_none()) else { return };
        if !card.example {
            care::rest(&card.place, long);
        }
        (card.leaves, card.from) = (Some(time::now()), card.now);
        self.damage_care();
        if self.is_calm() {
            self.care.card = None;
        }
        self.look();
    }
    /// Ohne Bewegung weg, etwa beim Sperren
    pub fn clear_care(&mut self) {
        self.damage_care();
        if let Some(card) = self.care.card.take().filter(|card| card.leaves.is_none() && !card.example) {
            care::rest(&card.place, 0);
        }
        self.drop_aside();
    }

    // ---- Zur Seite legen ----
    fn put_aside(&mut self) {
        let Some(card) = self.care.card.as_ref() else { return };
        let (window, place, path, back) = (card.window, card.place.clone(), card.path.clone(), card.back.clone());
        let plays = matches!(card.ask, Ask::Aside { .. }) && card.heard;
        self.drop_aside();
        let (picture, frame) = (self.window_picture(window), self.find(window).map(|window| window.frame));
        if plays {
            self.pause_media(window, &path);
        }
        self.close_care(0);
        self.hide(window, 0, MINIMIZED);
        self.left = None;
        if let Some((picture, frame)) = picture.zip(frame).filter(|(_, frame)| !frame.is_empty()) {
            let at = self.screen_of(&frame);
            let (work, now) = (self.work_on(at), time::now());
            // Das Bild behält seine Form.
            let part = (PICTURE.0 * 1024 / frame.width()).min(PICTURE.1 * 1024 / frame.height());
            let (wide, high) = ((frame.width() * part / 1024).max(40), (frame.height() * part / 1024).max(40));
            let whole = (wide.max(120) + 2 * FRAME, high + FRAME + FOOT);
            let area = Rect::sized(work.right - AWAY.0 - whole.0, work.bottom - AWAY.1 - whole.1, whole.0, whole.1);
            let calm = self.is_calm();
            self.care.aside = Some(Aside { window, label: place.clone(), place: place.clone(), path, picture, frame, area, since: now, now: if calm { WHOLE } else { 0 }, back: false, check: plays.then_some(now + SETTLES) });
            self.damage(frame.join(&area).grown(SHADOW));
        }
        let text = format!("{} liegt klein am Rand.", notice::shorten(&place, 200, |text| NORMAL.width(text, TEXT_SIZE)));
        match back {
            Some(back) => self.welcome_back(back, text),
            None => self.tell_care(Mark::Hand, "Geschafft".into(), text, String::new()),
        }
        self.look();
    }
    /// Klick auf das kleine Fenster: Es wird wieder groß, und kurz ist Ruhe.
    fn take_aside_back(&mut self) {
        let Some(aside) = self.care.aside.as_ref().filter(|aside| !aside.back) else { return };
        let (id, place, calm) = (aside.window, aside.place.clone(), self.is_calm());
        care::rest(&place, SHORT);
        self.damage_aside();
        if self.set_style(id, MINIMIZED, VISIBLE).is_err() {
            return self.drop_aside();
        }
        self.activate(id);
        let picture = if calm { None } else { self.window_picture(id) };
        let frame = self.find(id).map(|window| window.frame);
        let (Some(picture), Some(frame), Some(aside)) = (picture, frame, self.care.aside.as_mut()) else { return self.drop_aside() };
        (aside.picture, aside.frame, aside.since, aside.back, aside.check) = (picture, frame, time::now(), true, None);
        if let Some(window) = self.window(id) {
            window.flying = true;
        }
        self.take_guests_along(id);
        self.damage(frame.grown(SHADOW));
    }
    /// Vom Rand weg. Das Fenster selbst bleibt, wo es ist.
    fn drop_aside(&mut self) {
        self.damage_aside();
        if let Some(aside) = self.care.aside.take().filter(|aside| aside.back) {
            self.land(aside.window);
        }
        self.look();
    }
    /// Wo das Bild gerade ist
    fn aside_spot(&self, aside: &Aside) -> Rect {
        let small = Self::picture_place(aside);
        let part = |from: i32, to: i32| between(from, to, aside.now);
        let frame = aside.frame;
        Rect::new(part(frame.left, small.left), part(frame.top, small.top), part(frame.right, small.right), part(frame.bottom, small.bottom))
    }
    fn picture_place(aside: &Aside) -> Rect {
        let (area, frame) = (aside.area, aside.frame);
        let (room, high) = (area.width() - 2 * FRAME, area.height() - FRAME - FOOT);
        let wide = (frame.width() * high / frame.height().max(1)).min(room);
        Rect::sized(area.left + (area.width() - wide) / 2, area.top + FRAME, wide, high)
    }

    // ---- Bewegen ----
    pub fn animate_care(&mut self) -> Option<u64> {
        self.animate_care_at(time::now())
    }
    pub fn animate_care_at(&mut self, now: u64) -> Option<u64> {
        if self.lock.is_some() {
            if self.care.card.is_some() || self.care.aside.is_some() {
                self.clear_care();
            }
            return None;
        }
        [self.animate_card(now), self.animate_aside(now)].into_iter().flatten().min()
    }
    fn animate_card(&mut self, now: u64) -> Option<u64> {
        let card = self.care.card.as_ref()?;
        // Wer selbst weggeht oder die Seite wechselt, braucht keine Karte mehr.
        if card.leaves.is_none() && !card.example {
            let here = self.front_window() == Some(card.window) && self.find(card.window).is_some_and(|window| {
                !grafik::care::is_site(&card.place) || uhrwerk::care::site(&card.path, &window.title).is_some_and(|found| found.0 == card.place)
            });
            if !here {
                self.close_care(0);
            }
        } else if card.leaves.is_none() && self.find(card.window).is_none_or(|window| !window.is_shown()) {
            self.close_care(0);
        }
        let (busy, calm) = (self.ask.is_some(), self.is_calm());
        let card = self.care.card.as_mut()?;
        let gone = now.saturating_sub(card.leaves.unwrap_or(card.since));
        let to = match card.leaves {
            Some(_) => card.from - (i64::from(card.from) * i64::from(eased(gone, GOES)) / i64::from(WHOLE)) as i32,
            None if calm => WHOLE,
            None => eased(gone, COMES),
        };
        let moves = card.leaves.is_some() || gone < COMES && !calm;
        let mut next = moves.then_some(now + SECOND / 60);
        let changed = core::mem::replace(&mut card.now, to) != to;
        if card.leaves.is_some() && gone >= GOES {
            self.damage_care();
            self.care.card = None;
            self.look();
            return None;
        }
        if changed {
            self.damage_care();
        }
        let card = self.care.card.as_mut()?;
        if card.is_strict() && card.leaves.is_none() {
            // Solange das System etwas fragt, läuft die Zeit nicht.
            if busy {
                card.until += now.saturating_sub(card.seen);
            }
            card.seen = now;
            let rest = card.until.saturating_sub(now) / MILLISECOND;
            let (before, path) = (core::mem::replace(&mut card.rest, rest), card.path.clone());
            if before.div_ceil(1000) != rest.div_ceil(1000) {
                let heard = sound::is_heard(&path);
                self.care.card.iter_mut().for_each(|card| card.heard |= heard);
            }
            if rest == 0 {
                self.press_care(Spot::Main);
                return Some(now);
            }
            if !calm || before.div_ceil(1000) != rest.div_ceil(1000) {
                let ring = self.care.card.as_ref().map(|card| self.care_places(card).tile);
                ring.into_iter().for_each(|ring| self.damage(ring.grown(2)));
            }
            next = Some(now + if calm { (rest - 1) % 1000 + 1 } else { 1000 / 60 } * MILLISECOND);
        }
        next
    }
    fn animate_aside(&mut self, now: u64) -> Option<u64> {
        let aside = self.care.aside.as_ref()?;
        // Aus der Leiste geholt oder beendet, dann hat es hier nichts mehr verloren.
        if self.find(aside.window).is_none_or(|window| window.is_shown() != aside.back) {
            self.drop_aside();
            return None;
        }
        let gone = now.saturating_sub(aside.since);
        let part = if self.is_calm() { WHOLE } else { eased(gone, FLIES) };
        let to = if aside.back { WHOLE - part } else { part };
        if to != aside.now {
            self.damage_aside();
            self.care.aside.iter_mut().for_each(|aside| aside.now = to);
            self.damage_aside();
            if to == WHOLE {
                self.shrink_aside();
            }
        }
        if gone < FLIES && !self.is_calm() {
            return Some(now + SECOND / 60);
        }
        let aside = self.care.aside.as_mut()?;
        if aside.back {
            self.drop_aside();
            return None;
        }
        let check = aside.check?;
        if now < check {
            return Some(check);
        }
        aside.check = None;
        let path = aside.path.clone();
        // Nur wenn es wirklich still ist, steht das auch da.
        if !sound::is_heard(&path) {
            self.care.aside.iter_mut().for_each(|aside| aside.label = "Angehalten".into());
            self.damage_aside();
        }
        None
    }
    /// Angekommen reicht ein kleines Bild. Das große braucht viel Speicher und wäre bei jedem Zeichnen neu zu verkleinern.
    fn shrink_aside(&mut self) {
        let Some(aside) = self.care.aside.as_mut() else { return };
        let place = Self::picture_place(aside);
        let at = self.screen_at(((place.left + place.right) / 2, (place.top + place.bottom) / 2)).unwrap_or(0);
        let scale = self.scale_on(at);
        let Some(mut small) = Surface::scaled(place.width(), place.height(), scale, 0) else { return };
        let Some(aside) = self.care.aside.as_mut() else { return };
        let real = small.bounds();
        // Durchsichtig bleiben die Ecken nur, wenn schon das leere Bild durchsichtig ist.
        for y in 0..real.bottom {
            grafik::Pixels::row(&mut small, y).fill(tone(SURFACE));
        }
        placed(&mut Canvas::new(&mut small), &aside.picture, [0, 0, real.right * 256, real.bottom * 256], 255, |color| color);
        for y in 0..real.bottom {
            grafik::Pixels::row(&mut small, y).iter_mut().for_each(|pixel| *pixel |= 0xff00_0000);
        }
        paint::cut(&mut small, real, scale.size(10));
        aside.picture = small;
    }

    // ---- Zeichnen ----
    fn care_accent(&self, dark: bool) -> Color {
        self.tint.map_or(if dark { PALE } else { BLUE }, readable)
    }
    /// Zeichen der Seite oder Symbol des Programms
    fn place_into(&self, canvas: &mut Canvas, cache: &mut TextCache, place: &str, path: &str, area: &Rect) {
        if !grafik::care::is_site(place) {
            return self.program_icon_into(canvas, cache, path, area);
        }
        let ((color, strokes), side) = (site(place), area.width());
        canvas.rounded(area, side * 3 / 10, self.tint.map_or(color, readable));
        let size = side * 3 / 5;
        drawn(canvas, strokes, area.left + (side - size) / 2, area.top + (side - size) / 2, size, WHITE, 18);
    }
    /// Liegt über dem Fenster, das gleich zur Seite rückt. Gehört zum Bild unter allem Glas.
    pub fn veil_into(&self, canvas: &mut Canvas, window: &Window) {
        // Über einem Gast liegt der Schleier seines Gastgebers.
        let Some((card, outer)) = self.care.card.as_ref().filter(|card| card.window == window.outermost() && card.is_strict()).and_then(|card| Some((card, self.find(card.window)?))) else { return };
        if window.is_hosted() {
            return self.veil_into(&mut canvas.clipped(&window.seen()), outer);
        }
        let (frame, radius) = (window.frame, if window.is_round() { WINDOW_RADIUS } else { 0 });
        faded(canvas, &frame, card.now, |canvas| {
            let canvas = &mut canvas.clipped(&frame);
            match &card.soft {
                Some(soft) => soft.pane(&mut canvas.from(frame.left, frame.top), &Rect::sized(0, 0, frame.width(), frame.height()), radius, VEIL, (VEIL.0, 0, 0)),
                None => plate(canvas, &frame, radius, VEIL),
            }
        });
    }
    pub fn care_into(&self, canvas: &mut Canvas, cache: &mut TextCache) {
        self.aside_into(canvas, cache);
        let Some(card) = &self.care.card else { return };
        let zone = self.care_zone();
        if zone.grown(SHADOW).meet(&canvas.visible()).is_empty() {
            return;
        }
        let mut places = self.care_places(card);
        let down = RISE - between(0, RISE, card.now);
        for area in [&mut places.area, &mut places.tile, &mut places.keep, &mut places.row, &mut places.less, &mut places.main] {
            *area = area.moved(0, down);
        }
        (places.title, places.text, places.foot) = (places.title + down, places.text + down, places.foot + down);
        faded(canvas, &zone.grown(SHADOW), card.now, |canvas| self.care_card_into(canvas, cache, card, &zone, &places));
    }
    fn care_card_into(&self, canvas: &mut Canvas, cache: &mut TextCache, card: &Card, zone: &Rect, places: &Places) {
        let area = places.area;
        self.shade(canvas, zone, &area, RADIUS);
        let inks = card_inks(self.face_part(canvas, zone, &area, RADIUS));
        let dark = inks.ink == 0xffffff;
        let (solid, light) = (self.care_accent(false), self.care_accent(dark));
        rights::glow(canvas, &area, RADIUS, &places.tile, solid);
        let (left, right) = (area.left + PAD, area.right - PAD);
        let lit = |spot: Spot| self.under == Hit::Care(spot);
        match &card.ask {
            Ask::Aside { .. } => {
                let ring = places.tile;
                faded(canvas, &ring.grown(2), WHOLE / 7, |canvas| drawn(canvas, &[Stroke::Arc((100, 100), 90, 0, 360)], ring.left, ring.top, RING, inks.ink, 14));
                let degrees = (card.rest * 360 / (WAITS / MILLISECOND)) as i32;
                if degrees > 0 {
                    drawn(canvas, &[Stroke::Arc((100, 100), 90, 0, degrees)], ring.left, ring.top, RING, light, 14);
                }
                centered(canvas, cache, &ring, &NORMAL, 46, &format!("{}", card.rest.div_ceil(1000)), inks.ink);
                let line = |top: i32, high: i32| Rect::new(left, top, right, top + high);
                centered(canvas, cache, &line(places.title, 26), &BOLD, 21, &card.title, inks.ink);
                for (at, text) in (0..).zip(&card.lines) {
                    centered(canvas, cache, &line(places.text + LINE * at, LINE), &NORMAL, TEXT_SIZE, text, inks.second);
                }
                let row = places.row;
                plate(canvas, &row, 16, inks.plate);
                self.place_into(canvas, cache, &card.place, &card.path, &Rect::sized(row.left + 12, row.top + 12, ROW - 24, ROW - 24));
                let (x, middle) = (row.left + ROW, row.top + ROW / 2);
                let mut end = row.right - 14;
                if let Some(rest) = &card.left {
                    let wide = BOLD.width(rest, TEXT_SIZE).max(NORMAL.width("Fokuszeit", SMALL));
                    canvas.text(cache, &BOLD, TEXT_SIZE, end - BOLD.width(rest, TEXT_SIZE), middle - BOLD.line(TEXT_SIZE), rest, inks.ink);
                    canvas.text(cache, &NORMAL, SMALL, end - NORMAL.width("Fokuszeit", SMALL), middle + 1, "Fokuszeit", inks.second);
                    end -= wide + 12;
                }
                canvas.text_within(cache, &BOLD, TEXT_SIZE, x, middle - BOLD.line(TEXT_SIZE), end - x, &format!("{} rückt zur Seite", notice::plain(&card.place)), inks.ink);
                canvas.text_within(cache, &NORMAL, SMALL, x, middle + 1, end - x, &card.about, inks.second);
                centered(canvas, cache, &line(places.foot, LINE), &NORMAL, SMALL, "Es wird nichts geschlossen.", inks.second);
            }
            _ => {
                let tile = places.tile;
                if matches!(card.ask, Ask::Work { .. }) {
                    self.place_into(canvas, cache, &card.place, &card.path, &tile);
                } else {
                    rights::shaded(canvas, &tile, 15, solid);
                    drawn(canvas, HAND, tile.left + 11, tile.top + 11, TILE - 22, WHITE, 15);
                }
                let x = tile.right + 16;
                canvas.text_within(cache, &BOLD, TITLE, x, places.title, right - x, &card.title, inks.ink);
                for (at, text) in (0..).zip(&card.lines) {
                    canvas.text_within(cache, &NORMAL, TEXT_SIZE, x, places.text + LINE * at, right - x, text, inks.second);
                }
            }
        }
        if !places.keep.is_empty() {
            let (keep, middle) = (places.keep, (places.keep.top + places.keep.bottom) / 2);
            canvas.text(cache, &NORMAL, TEXT_SIZE, keep.left, middle - NORMAL.line(TEXT_SIZE) / 2, "Für dieses Video merken", inks.ink);
            let switch = Rect::sized(keep.right - 42, middle - 12, 42, 24);
            if card.keep { canvas.pill(&switch, solid) } else { plate(canvas, &switch, 12, (inks.ink, 90)) }
            canvas.pill(&Rect::sized(if card.keep { switch.right - 21 } else { switch.left + 3 }, switch.top + 3, 18, 18), WHITE);
        }
        let less = match card.ask {
            Ask::Aside { .. } => "Ich brauche es kurz",
            Ask::Work { .. } => "Nein, Freizeit",
            _ => "Noch 5 Minuten",
        };
        plate(canvas, &places.less, 14, if lit(Spot::Less) { inks.hover } else { inks.plate });
        centered(canvas, cache, &places.less, &BOLD, TEXT_SIZE, less, inks.ink);
        let main = places.main;
        canvas.rounded(&main, 14, if lit(Spot::Main) { mix(solid, INK, 40) } else { solid });
        let (text, icon) = match (&card.ask, &card.back) {
            (Ask::Work { .. }, _) => ("Ja, Arbeit".into(), None),
            (Ask::Aside { .. }, _) => ("Jetzt zurück".into(), None),
            (_, Some((_, path, name))) => (notice::shorten(&format!("Zurück zu {}", notice::plain(name)), main.width() - 54, |text| BOLD.width(text, TEXT_SIZE)), Some(path)),
            _ => (String::from("Zum Schreibtisch"), None),
        };
        let wide = BOLD.width(&text, TEXT_SIZE) + if icon.is_some() { 26 } else { 0 };
        let (mut x, middle) = ((main.left + main.right - wide) / 2, (main.top + main.bottom) / 2);
        if let Some(path) = icon {
            self.program_icon_into(canvas, cache, path, &Rect::sized(x, middle - 9, 18, 18));
            x += 26;
        }
        canvas.text(cache, &BOLD, TEXT_SIZE, x, middle - BOLD.line(TEXT_SIZE) / 2, &text, WHITE);
    }
    fn aside_into(&self, canvas: &mut Canvas, cache: &mut TextCache) {
        let Some(aside) = &self.care.aside else { return };
        let spot = self.aside_spot(aside);
        if spot.join(&aside.area).grown(SHADOW).meet(&canvas.visible()).is_empty() {
            return;
        }
        // Der Rahmen erscheint erst auf dem letzten Stück.
        let part = ((aside.now - WHOLE * 3 / 4) * 4).max(0);
        let (area, lit) = (aside.area, matches!(self.under, Hit::Care(Spot::Aside | Spot::Cross)));
        let ink = tone(INK);
        faded(canvas, &area.grown(SHADOW), part, |canvas| {
            paint::shadow(canvas, area, ASIDE_RADIUS, 96);
            canvas.rounded(&area, ASIDE_RADIUS, tone(BORDER));
            canvas.rounded(&area.grown(-1), ASIDE_RADIUS - 1, if lit { mix(tone(SURFACE), self.care_accent(grafik::is_dark()), 24) } else { tone(SURFACE) });
            let text = notice::shorten(&notice::plain(&aside.label), area.width() - 48, |text| BOLD.width(text, TITLE_SIZE));
            let wide = BOLD.width(&text, TITLE_SIZE) + 26;
            let (x, middle) = ((area.left + area.right - wide) / 2, area.bottom - FOOT / 2);
            self.place_into(canvas, cache, &aside.place, &aside.path, &Rect::sized(x, middle - 9, 18, 18));
            canvas.text(cache, &BOLD, TITLE_SIZE, x + 26, middle - BOLD.line(TITLE_SIZE) / 2, &text, ink);
        });
        let [left, top, right, bottom] = [spot.left, spot.top, spot.right, spot.bottom].map(|place| self.fine(place * 256));
        placed(canvas, &aside.picture, [left, top, right - left, bottom - top], 255, |color| color);
        if lit && aside.now == WHOLE {
            let place = self.cross_of(aside);
            canvas.pill(&place, if self.under == Hit::Care(Spot::Cross) { DANGER } else { 0x2a2833 });
            cross(canvas, &place, 9, WHITE);
        }
    }
}

impl Desktop {
    /// Drückt für dieses Fenster die Taste „Wiedergabe/Pause“. Andere Programme erfahren davon nichts, sonst liefe dort etwas los.
    fn pause_media(&mut self, window: u32, path: &str) {
        if self.tell_hotkey(path, MEDIA) {
            return;
        }
        let details = 1 | 0x22 << 16 | 1 << 24;
        self.send(window, WM_KEYDOWN, MEDIA.into(), details);
        self.send(window, WM_KEYUP, MEDIA.into(), details | 3 << 30);
    }
}

#[cfg(feature = "selftest")]
pub fn test() {
    // Gemeldet wird erst hinterher: Die Konsole braucht selbst den Schreibtisch.
    with(|d| {
        let id = d.front_window().expect("Wohlbefinden: kein Fenster offen");
        let settle = |d: &mut Desktop, from: u64| (1..=40).for_each(|step| { d.animate_care_at(from + step * SECOND / 40); });
        let middle = |area: Rect| ((area.left + area.right) / 2, (area.top + area.bottom) / 2);
        let remind = || Ask::Remind { place: "Instagram".into(), minutes: 12, endless: true };
        let strict = || Ask::Aside { place: "Instagram".into(), minutes: 12, endless: false, video: false, focus: false };
        let parts = || Vec::from(["Firefox", "Chrome"].map(String::from));
        // Jede Karte passt auf den Bildschirm, ihre Knöpfe liegen darin und nichts bleibt stehen.
        for ask in [remind(), strict(), Ask::Work { title: "Wie Licht funktioniert".into() }] {
            // Ein Beispiel löst das vorige ab, eine echte Karte drängelt sich nicht davor.
            assert!(d.open_care(remind(), parts(), None, true) && d.open_care(ask.clone(), parts(), Some(7980), true), "{ask:?}: Das Beispiel davor bleibt");
            assert!(!d.open_care(remind(), parts(), None, false), "Zwei Karten auf einmal");
            settle(d, d.care.card.as_ref().unwrap().since);
            d.paint();
            let places = d.care_places(d.care.card.as_ref().unwrap());
            assert!(d.bounds.meet(&places.area) == places.area, "{ask:?}: {:?}", places.area);
            for (spot, area) in [(Spot::Less, places.less), (Spot::Main, places.main)] {
                let (x, y) = middle(area);
                assert!(places.area.meet(&area) == area && d.hit(x, y) == Hit::Care(spot), "{ask:?}: {spot:?}");
            }
            assert!(d.stale(&places.area).is_none(), "{ask:?}: Es bleibt etwas stehen");
            let frame = d.find(id).unwrap().frame;
            assert!(d.is_veiled(id) == matches!(ask, Ask::Aside { .. }));
            let beside = (frame.left + 60, frame.top + 60);
            if d.is_veiled(id) && !places.area.contains(beside.0, beside.1) && frame.contains(beside.0, beside.1) {
                assert!(d.hit(beside.0, beside.1) == Hit::Care(Spot::Body), "Das Programm dahinter bekommt noch Klicks");
            }
            let (x, y) = middle(places.less);
            d.click(x, y);
            let since = d.care.card.as_ref().map_or(0, |card| card.leaves.unwrap());
            settle(d, since);
            assert!(d.care.card.is_none() && d.find(id).unwrap().is_shown(), "{ask:?}: Die Karte bleibt");
        }
        while notice::next_ring().is_some() {}
        // Streng: Nach zehn Sekunden liegt das Fenster klein am Rand, und ein Klick holt es zurück.
        assert!(d.open_care(strict(), parts(), None, true));
        let since = {
            let card = d.care.card.as_mut().unwrap();
            card.example = false;
            // Das Fenster hier ist kein Browser, deshalb geht es um das Programm selbst.
            card.place = "Editor".into();
            card.since
        };
        assert!(!d.open_care(remind(), parts(), None, true) && !d.open_care(remind(), parts(), None, false), "Zwei Karten auf einmal");
        d.animate_care_at(since + 5 * SECOND);
        assert!(d.care.card.as_ref().is_some_and(|card| card.rest == 5000) && d.find(id).unwrap().is_shown());
        d.animate_care_at(since + WAITS);
        assert!(d.find(id).unwrap().has(MINIMIZED) && d.care.aside.is_some(), "Nach zehn Sekunden liegt nichts am Rand");
        let from = time::now();
        settle(d, from);
        d.paint();
        let area = d.care.aside.as_ref().unwrap().area;
        assert!(d.work_area().meet(&area) == area && d.stale(&area).is_none(), "{area:?}");
        let (x, y) = middle(area);
        d.click(x, y);
        settle(d, time::now());
        assert!(d.care.aside.is_none() && d.find(id).is_some_and(|window| window.is_shown() && !window.flying) && d.front_window() == Some(id), "Es kommt nicht zurück");
        d.clear_pills();
        d.damage(d.all());
        d.paint();
    });
    crate::println!("Test Wohlbefinden: OK");
}
