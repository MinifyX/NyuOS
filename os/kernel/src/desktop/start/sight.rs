// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Vorschau neben den Treffern, die Knöpfe darunter, und was Einstellungen und Browser zur Suche beitragen.
//!
//! Gelesen wird hier nichts. `turn_sight` schreibt auf, was gewählt ist, und `shell::sight` holt es. Bis dahin bleibt der Platz leer, und wenn
//! inzwischen etwas anderes gewählt ist, gilt die Antwort nicht mehr.
use super::*;
use crate::clipboard::is_visible;
use core::mem::{discriminant, Discriminant};
use dateiart::Kind;
use grafik::{badge::badge, pane::Inks, sign::{self, sign}, Canvas, Color, Path, CONSOLE};
use ordner::names;

pub const WEB: &str = "Im Web";
/// Platz für Bild oder Symbol, seine Rundung und die Seite eines Symbols darin
const FRAME: (i32, i32) = (380, 238);
const CORNER: i32 = 10;
const ICON: i32 = 80;
/// Niedriger wird das Bild nicht, dann fällt die Vorschau weg.
const LOW: i32 = 80;
/// Alles darunter: Titel, Ort, zwei Zeilen und zwei Reihen Knöpfe
const REST: i32 = 230;
const LINE: i32 = 18;
const DOOR: i32 = 32;
/// Zeilen im Text und im Ordner
const TEXT: i32 = 16;
const NAMES: i32 = 24;
/// Mehr passt nicht in den Rahmen.
pub const MOST_LINES: usize = 20;
/// So viele Einstellungen und so lange Texte nimmt der Kernel höchstens an.
const MOST: (usize, usize) = (200, 400);
/// Länger werden Adressen nicht, sonst passen sie nicht durch `oeffnen.exe`.
const LONGEST: usize = 900;

/// Eine Einstellung: Name, Bereich, was es dort gibt, andere Wörter dafür, ihre Seite und das Zeichen des Bereichs
pub struct Topic {
    pub title: String,
    pub place: String,
    pub about: String,
    pub words: String,
    page: u32,
    pub badge: usize,
    pub color: Color,
}
impl Topic {
    pub fn address(&self) -> String {
        format!("ms-settings:nyu-{}", self.page)
    }
}
/// Was `Einstellungen.exe /suche` sagt: der Browser für Links, die Suchmaschine mit ihrer Adresse und alle Einstellungen. Ist die Websuche
/// abgeschaltet, fehlt die Suchmaschine.
#[derive(Default)]
pub struct Facts {
    pub browser: Option<String>,
    pub engine: Option<(String, String)>,
    pub topics: Vec<Topic>,
}
impl Facts {
    /// Es läuft mit den Rechten des Benutzers, was nicht passt, fällt weg.
    pub fn read(text: &str) -> Self {
        let plain = |text: &str| -> String { text.chars().filter(|&c| is_visible(c)).take(MOST.1).collect() };
        let mut facts = Facts::default();
        for line in text.lines() {
            match line.split('\t').collect::<Vec<_>>()[..] {
                ["B", name] if !name.is_empty() => facts.browser = Some(plain(name)),
                ["E", name, address] => {
                    let fits = (address.starts_with("https://") || address.starts_with("http://")) && address.len() <= MOST.1
                        && address.matches("%s").count() == 1 && address.bytes().all(|c| c.is_ascii_graphic() && c != b'"');
                    facts.engine = fits.then(|| (plain(name), address.into()));
                }
                ["T", title, place, about, words, page, badge, color] if facts.topics.len() < MOST.0 && !title.is_empty() => {
                    let (Ok(page), Ok(badge), Ok(color)) = (page.parse(), badge.parse(), u32::from_str_radix(color, 16)) else { continue };
                    let [title, place, about] = [title, place, about].map(plain);
                    facts.topics.push(Topic { title, place, about, words: plain(words).to_lowercase(), page, badge, color: color & 0xff_ffff });
                }
                _ => {}
            }
        }
        facts
    }
}

/// Was der Thread holen soll
#[derive(Clone, PartialEq, Debug)]
pub enum Kinds {
    /// Bild oder Text, höchstens so breit und hoch in echten Punkten
    Paper(i32, i32),
    Folder,
    /// Seite des Symbols
    Program(i32),
}
static LOOK_FOR: Mutex<(u32, Option<(String, Kinds)>)> = Mutex::new((0, None));
pub static LOOKING: Event = Event::new(false);
static WANTS_FACTS: AtomicBool = AtomicBool::new(false);
/// Nummer, Pfad und was davon gebraucht wird
pub fn look_for() -> (u32, Option<(String, Kinds)>) {
    LOOK_FOR.lock().clone()
}
pub fn is_looking(number: u32) -> bool {
    LOOK_FOR.lock().0 == number
}
pub fn ask_facts() {
    WANTS_FACTS.store(true, Relaxed);
    LOOKING.signal();
}
pub fn wants_facts() -> bool {
    WANTS_FACTS.swap(false, Relaxed)
}
/// Sind sie da, stehen auch ihre Treffer da. Gewählt bleibt, was gewählt war.
pub fn set_facts(user: u32, facts: Facts) {
    with(|desktop| if desktop.session == user {
        desktop.change_start(|start| {
            start.facts = facts;
            start.wants_best = start.selected.is_none() && start.is_searching();
        });
    });
}
pub fn set_sight(number: u32, shown: Shown) {
    with(|desktop| if is_looking(number) && desktop.start.open {
        desktop.start.sight.shown = shown;
        let area = desktop.sight_area();
        desktop.damage(area);
        desktop.renew_motion(motion::MENU);
    });
}

#[derive(Default)]
pub enum Shown {
    #[default]
    Waiting,
    /// Mit der wirklichen Größe
    Picture(Surface, (u32, u32)),
    Text(Vec<String>),
    /// Die ersten Namen, ob es Ordner sind, und wie viele es insgesamt sind
    Folder(Vec<(String, bool)>, usize),
    /// Symbol und Hersteller
    Program(Vec<u32>, Option<String>),
    /// Es gibt nichts zu zeigen.
    Nothing,
}
#[derive(Default)]
pub struct Sight {
    /// Seit dem Öffnen sind die Einstellungen schon geholt.
    pub asked: bool,
    about: Option<(Discriminant<What>, String)>,
    pub shown: Shown,
    /// Titel, Ort und was sonst feststeht
    title: String,
    place: String,
    lines: Vec<String>,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Door {
    Open,
    /// Im Ordner zeigen
    Show,
    Admin,
}

/// Text für eine Adresse, in UTF-8 und mit Prozentzeichen
fn encoded(text: &str, room: usize) -> String {
    let mut all = String::new();
    for c in text.chars() {
        let mut bytes = [0; 4];
        let part: String = c.encode_utf8(&mut bytes).bytes().map(|byte| match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => char::from(byte).into(),
            _ => format!("%{byte:02X}"),
        }).collect();
        if all.len() + part.len() > room {
            break;
        }
        all += &part;
    }
    all
}
/// Bricht an Lücken um, höchstens `most` Zeilen. Die letzte kürzt `text_within`.
fn wrapped(text: &str, width: i32, most: usize) -> Vec<&str> {
    let (mut lines, mut rest) = (Vec::new(), text);
    while lines.len() + 1 < most && NORMAL.width(rest, SMALL_SIZE) > width {
        let Some(at) = rest.match_indices(' ').map(|found| found.0).take_while(|&at| NORMAL.width(&rest[..at], SMALL_SIZE) <= width).last() else { break };
        lines.push(&rest[..at]);
        rest = &rest[at + 1..];
    }
    lines.push(rest);
    lines
}
fn kind_of(name: &str, folder: bool) -> Kind {
    Kind::of(&name.encode_utf16().collect::<Vec<_>>(), folder)
}

fn place_is_tag(start: &Start, what: What) -> bool {
    matches!(what, What::File(at) if start.files[at].tag.is_some())
}

impl Start {
    fn subject(&self) -> Option<What> {
        self.subject.and_then(|at| self.cells.get(at)).map(|cell| cell.what)
    }
    pub fn doors(&self) -> &'static [Door] {
        match self.subject() {
            // Die Konsole liegt in keinem Ordner.
            Some(What::Program(at)) if !self.entries[at].path.is_empty() => &[Door::Open, Door::Show, Door::Admin],
            Some(What::File(at)) if self.files[at].tag.is_none() => &[Door::Open, Door::Show],
            Some(_) => &[Door::Open],
            None => &[],
        }
    }
    fn door_text(&self, door: Door) -> String {
        match (door, self.subject(), &self.facts.browser) {
            (Door::Open, Some(What::Web), Some(browser)) => format!("In {browser} öffnen"),
            (Door::Open, Some(What::Sum), _) => "Kopieren".into(),
            (Door::Open, Some(What::Clock), _) => if self.clock.as_ref().is_some_and(|clock| clock.wakes) { "Stellen" } else { "Starten" }.into(),
            (Door::Open, Some(What::Order(at)), _) => self.orders[at].button().into(),
            (Door::Open, ..) => "Öffnen".into(),
            (Door::Show, ..) => "Im Ordner zeigen".into(),
            (Door::Admin, ..) => "Als Administrator öffnen".into(),
        }
    }
    /// Die Suchmaschine mit dem, was im Feld steht. Nur wer die Zeile wählt, schickt es ab.
    pub fn web_address(&self) -> String {
        let Some((_, address)) = &self.facts.engine else { return String::new() };
        self.query.with(|query| address.replacen("%s", &encoded(query.trim(), LONGEST - address.len()), 1))
    }
}

impl Desktop {
    /// Die rechte Seite, leer, wenn dort nichts steht
    pub fn sight_area(&self) -> Rect {
        let area = self.menu_area();
        Rect { left: self.list_area().right, top: (area.top + if self.start.is_spot() { FIELD } else { 0 }).min(area.bottom), ..area }
    }
    /// Reicht die Höhe für ein Bild und alles darunter?
    pub fn has_sight_room(&self) -> bool {
        self.spot_room() - FIELD - PAD - REST >= LOW
    }
    pub fn sight_frame(&self) -> Rect {
        let area = self.sight_area();
        let wide = area.width() - 2 * PAD;
        Rect::sized(area.left + PAD, area.top + PAD, wide, (wide * FRAME.1 / FRAME.0).min(area.height() - PAD - REST).max(0))
    }
    /// Die Knöpfe stehen unten nebeneinander. Was nicht mehr hinpasst, kommt darunter.
    pub fn door(&self, at: usize) -> Rect {
        let area = self.sight_area();
        let (left, right) = (area.left + PAD, area.right - PAD);
        let (mut x, mut line, mut found) = (left, 0, Rect::default());
        for (i, &door) in self.start.doors().iter().enumerate() {
            let width = (BOLD.width(&self.start.door_text(door), TEXT_SIZE) + 28).min(right - left);
            if x + width > right && x > left {
                (x, line) = (left, line + 1);
            }
            if i == at {
                found = Rect::sized(x, line * (DOOR + GAP), width, DOOR);
            }
            x += width + GAP;
        }
        if found.is_empty() { found } else { found.moved(0, area.bottom - PAD - DOOR - line * (DOOR + GAP)) }
    }
    /// Etwas anderes ist gewählt: Dann zeigt auch die Vorschau etwas anderes.
    pub fn turn_sight(&mut self) {
        let room = self.start.broad && self.menu_parts().0[1] > 0;
        let start = &mut self.start;
        start.subject = if room { start.selected.filter(|&at| at < start.count()).or(start.subject) } else { None };
        if start.selected.is_some_and(|at| at >= start.count() + start.feet() + start.doors().len()) {
            start.selected = start.subject;
        }
        let about = start.subject().map(|what| (discriminant(&what), start.text_of(what).into()));
        if about == start.sight.about {
            return;
        }
        let (mut sight, wanted) = self.sight_of(self.start.subject());
        (sight.asked, sight.about) = (self.start.sight.asked, about);
        self.start.sight = sight;
        let mut look = LOOK_FOR.lock();
        *look = (look.0.wrapping_add(1), wanted);
        drop(look);
        LOOKING.signal();
        let area = self.sight_area();
        self.damage(area);
    }
    fn sight_of(&self, what: Option<What>) -> (Sight, Option<(String, Kinds)>) {
        let (start, frame) = (&self.start, self.scale_for(&self.sight_frame()).rect(&self.sight_frame()));
        let mut sight = Sight::default();
        let wanted = match what {
            Some(What::Program(at)) => {
                let entry = &start.entries[at];
                (sight.title, sight.place) = (entry.name.clone(), entry.path.rsplit_once('\\').map_or("", |parts| parts.0).into());
                sight.lines.extend((!entry.about.is_empty()).then(|| entry.about.clone()));
                let side = self.scale_for(&self.sight_frame()).size(ICON);
                if entry.path.is_empty() {
                    sight.shown = Shown::Program(dock::console_icon(side), None);
                    return (sight, None);
                }
                (entry.path.clone(), Kinds::Program(side))
            }
            Some(What::File(at)) => {
                let file = &start.files[at];
                (sight.title, sight.place) = (file.name.clone(), file.about.clone());
                if let Some((_, names, count)) = &file.tag {
                    (sight.place, sight.shown) = ("Tag".into(), Shown::Folder(names.clone(), *count));
                    return (sight, None);
                }
                let kind = kind_of(&file.name, file.folder);
                let size = names::size(file.size.into());
                match kind {
                    Kind::Folder => {}
                    Kind::Picture => sight.lines.push(size),
                    _ => sight.lines.push(format!("{}, {size}", kind.text(&file.name.encode_utf16().collect::<Vec<_>>()))),
                }
                if file.changed != 0 {
                    let [year, month, day, ..] = SystemTime(file.changed).local().parts();
                    sight.lines.push(format!("Geändert am {day:02}.{month:02}.{year}"));
                }
                if !file.tags.is_empty() {
                    sight.lines.push(format!("Tags: {}", file.tags.iter().map(|tag| &*tag.0).collect::<Vec<_>>().join(", ")));
                }
                let kinds = match kind {
                    Kind::Folder => Kinds::Folder,
                    Kind::Picture | Kind::Text | Kind::Code => Kinds::Paper(frame.width().clamp(16, 1024), frame.height().clamp(16, 1024)),
                    _ => {
                        sight.shown = Shown::Nothing;
                        return (sight, None);
                    }
                };
                (file.path.clone(), kinds)
            }
            Some(What::Setting(at)) => {
                let topic = &start.facts.topics[at];
                (sight.title, sight.place) = (topic.title.clone(), format!("Einstellungen › {}", topic.place));
                sight.lines.push(topic.about.clone());
                return (sight, None);
            }
            Some(What::Web) => {
                let engine = start.facts.engine.as_ref().map_or("", |engine| &engine.0);
                (sight.title, sight.place) = ("Im Web suchen".into(), engine.into());
                sight.lines.push(format!("Was du getippt hast, geht erst mit dem Öffnen an {engine}."));
                return (sight, None);
            }
            Some(What::Sum) => {
                (sight.title, sight.place) = (start.text_of(What::Sum).into(), "Ergebnis".into());
                return (sight, None);
            }
            Some(What::Order(at)) => {
                let order = &start.orders[at];
                sight.title = order.title.clone();
                sight.lines.push(order.about.clone());
                if start.sure.is_some() && matches!(order.go, orders::Go::Wish(_)) {
                    sight.lines.push("Nicht Gespeichertes geht verloren.".into());
                }
                return (sight, None);
            }
            Some(What::Clock) => {
                (sight.title, sight.place) = (start.text_of(What::Clock).into(), start.clock.as_ref().map_or(String::new(), Clock::about));
                return (sight, None);
            }
            _ => return (sight, None),
        };
        (sight, Some(wanted))
    }
    /// Tabulator: vom Treffer zu den Knöpfen der Vorschau, dahinter wieder zurück
    pub fn walk_doors(&mut self, by: i32) {
        let (first, count) = (self.start.count() + self.start.feet(), self.start.doors().len() as i32);
        let Some(subject) = self.start.subject.filter(|_| count > 0) else { return };
        // 0 ist der Treffer selbst.
        let now = self.start.selected.and_then(|at| at.checked_sub(first)).map_or(0, |at| at as i32 + 1);
        let next = (now + by).rem_euclid(count + 1);
        self.reach(if next == 0 { subject } else { first + next as usize - 1 });
    }
    pub fn press_door(&mut self, at: usize) {
        let (Some(&door), Some(subject)) = (self.start.doors().get(at), self.start.subject) else { return };
        if door == Door::Open {
            return self.choose(subject);
        }
        let path = self.start.text_of(self.start.cells[subject].what).into();
        self.close_start();
        if door == Door::Show { choose_show(path) } else { choose_admin(path) }
    }

    pub fn sight_into(&self, canvas: &mut Canvas, cache: &mut TextCache, inks: &Inks) {
        let (area, sight) = (self.sight_area(), &self.start.sight);
        if area.is_empty() {
            return;
        }
        // Ohne Glas ist der Knopf so gefärbt wie überall.
        let mark = if self.has_glass() { self.mark_inks(inks) } else { (grafik::accent(self.tint), grafik::on_accent(self.tint)) };
        if !self.has_glass() {
            // Die runden Ecken links liegen unter der Liste, der Rand bleibt frei.
            let radius = self.menu_round();
            let round = Rect { left: area.left - radius, top: area.top - radius, ..area }.grown(-1);
            paint::plate(&mut canvas.clipped(&area), &round, radius - 1, if *inks == Inks::glass(false) { (0, 70) } else { inks.plate });
        }
        paint::plate(canvas, &Rect::new(area.left, area.top + 1, area.left + 1, area.bottom - 1), 0, inks.hair);
        let Some(what) = self.start.subject() else { return };
        let frame = self.sight_frame();
        let symbol = ICON.min(frame.height());
        let place = ((frame.left + frame.right - symbol) / 2, (frame.top + frame.bottom - symbol) / 2);
        let mut lines: Vec<&str> = sight.lines.iter().flat_map(|line| wrapped(line, frame.width(), 3)).collect();
        let extra = match (&sight.shown, lines.first()) {
            // Steht in derselben Zeile wie die Größe der Datei.
            (Shown::Picture(_, (width, height)), Some(_)) => format!("{width} × {height}, {}", lines.remove(0)),
            (Shown::Folder(_, 1), _) => "1 Element".into(),
            (Shown::Folder(_, count), _) => format!("{} Elemente", names::number(*count as u64)),
            (Shown::Program(_, Some(maker)), _) => maker.clone(),
            _ => String::new(),
        };
        if !extra.is_empty() && !lines.contains(&&*extra) {
            lines.insert(if let What::Program(_) = what { lines.len() } else { 0 }, &extra);
        }
        match (what, &sight.shown) {
            (_, Shown::Picture(image, _)) => self.image_into(&mut canvas.clipped(&area), image, &frame),
            (What::File(at), Shown::Text(text)) => {
                self.paper_into(canvas, &frame, inks);
                let code = kind_of(&self.start.files[at].name, false) == Kind::Code;
                let (font, canvas) = (if code { &CONSOLE } else { &NORMAL }, &mut canvas.clipped(&frame.grown(-1)));
                for (top, line) in (frame.top + 12..frame.bottom).step_by(TEXT as usize).zip(text) {
                    canvas.text_within(cache, font, 12, frame.left + 14, top, frame.width() - 28, line, tone(INK));
                }
            }
            (_, Shown::Folder(all, count)) => {
                self.paper_into(canvas, &frame, inks);
                let rows = ((frame.height() - 16) / NAMES).max(0) as usize;
                // Passt nicht alles hin, sagt die letzte Zeile, wie viel noch kommt.
                let fits = if *count > rows { rows.saturating_sub(1) } else { rows }.min(all.len());
                let line = |at: usize| frame.top + 8 + NAMES * at as i32 + (NAMES + 1 - NORMAL.line(SMALL_SIZE)) / 2;
                for (at, (name, folder)) in all.iter().take(fits).enumerate() {
                    dateiart::draw(canvas, kind_of(name, *folder), frame.left + 12, frame.top + 8 + NAMES * at as i32 + 4, MINI, self.tint);
                    canvas.text_within(cache, &NORMAL, SMALL_SIZE, frame.left + 36, line(at), frame.width() - 48, name, tone(INK));
                }
                if *count > fits || all.is_empty() {
                    let text = if all.is_empty() { if place_is_tag(&self.start, what) { "Noch keine Datei damit" } else { "Der Ordner ist leer" }.into() } else { format!("und {} weitere", names::number((count - fits) as u64)) };
                    canvas.text(cache, &NORMAL, SMALL_SIZE, frame.left + if all.is_empty() { 14 } else { 36 }, line(fits), &text, tone(MUTED));
                }
            }
            (_, Shown::Program(icon, _)) if !icon.is_empty() => paint::picture_into(canvas, icon, symbol, self.tint, place),
            (What::Program(_), Shown::Program(..) | Shown::Nothing) => dateiart::draw(canvas, Kind::Program, place.0, place.1, symbol, self.tint),
            (What::Setting(at), _) => {
                let topic = &self.start.facts.topics[at];
                badge(canvas, topic.badge, place.0, place.1, symbol, self.tint.map_or(topic.color, grafik::readable));
            }
            (What::Web, _) => globe_into(canvas, place, symbol, mark),
            (What::Sum, _) => sum_into(canvas, place, symbol),
            (What::Order(at), _) => order_into(canvas, place, symbol, &self.start.orders[at], self.tint),
            (What::Clock, _) => self.start.clock.iter().for_each(|clock| clock_into(canvas, place, symbol, clock.strokes())),
            (What::File(at), Shown::Nothing) => {
                let file = &self.start.files[at];
                let kind = kind_of(&file.name, file.folder);
                dateiart::draw(canvas, kind, place.0, place.1 - 14, symbol, self.tint);
                let (text, top) = ("Keine Vorschau möglich", place.1 + symbol + 2);
                if top + LINE <= frame.bottom {
                    canvas.text(cache, &NORMAL, SMALL_SIZE, (frame.left + frame.right - NORMAL.width(text, SMALL_SIZE)) / 2, top, text, inks.second);
                }
            }
            // Bis Bild oder Text da sind, liegt dort schon ihr Platz.
            _ => {}
        }
        let mut top = frame.bottom + 16;
        canvas.text_within(cache, &BOLD, 18, frame.left, top + (24 - BOLD.line(18)) / 2, frame.width(), &sight.title, inks.ink);
        top += 25;
        canvas.text_within(cache, &NORMAL, SMALL_SIZE, frame.left, top, frame.width(), &sight.place, inks.second);
        top += LINE + if sight.place.is_empty() { 0 } else { 8 };
        let end = self.door(0).top - 4;
        for line in lines {
            if top + LINE > end {
                break;
            }
            canvas.text_within(cache, &NORMAL, SMALL_SIZE, frame.left, top, frame.width(), line, inks.ink);
            top += LINE;
        }
        for (at, &door) in self.start.doors().iter().enumerate() {
            let (place, (fill, ink)) = (self.door(at), mark);
            let ink = if door == Door::Open {
                paint::plate(canvas, &place, CONTROL_RADIUS, (fill, 255));
                ink
            } else {
                paint::field(canvas, &place, CONTROL_RADIUS, 1, inks.edge, inks.field);
                inks.ink
            };
            if self.start.selected == Some(self.start.count() + self.start.feet() + at) {
                paint::field(canvas, &place.grown(4), CONTROL_RADIUS + 4, 2, (inks.ink, 255), (0, 0));
            }
            let text = notice::shorten(&self.start.door_text(door), place.width() - 16, |text| BOLD.width(text, TEXT_SIZE));
            canvas.text(cache, &BOLD, TEXT_SIZE, place.left + (place.width() - BOLD.width(&text, TEXT_SIZE)) / 2, place.top + (DOOR + 1 - BOLD.line(TEXT_SIZE)) / 2, &text, ink);
        }
    }
    /// Weißes Blatt für Text und Namen, auch auf dunklem Glas
    fn paper_into(&self, canvas: &mut Canvas, frame: &Rect, inks: &Inks) {
        paint::field(canvas, frame, CORNER, 1, if *inks == Inks::glass(false) { (tone(BORDER), 255) } else { inks.edge }, (tone(SURFACE), 255));
    }
    /// Mitten im Rahmen, mit runden Ecken und etwas Schatten
    fn image_into(&self, canvas: &mut Canvas, image: &Surface, frame: &Rect) {
        let (scale, size) = (self.scale, image.bounds());
        let room = scale.rect(frame);
        let real = size.moved(room.left + (room.width() - size.right) / 2, room.top + (room.height() - size.bottom) / 2);
        let radius = scale.size(CORNER).min(size.right.min(size.bottom) / 4);
        let mut path = Path::default();
        path.rounded(real, radius, radius);
        let seen = real.meet(&room).meet(&canvas.real().visible());
        if seen.is_empty() {
            return;
        }
        let part = |length: i32| length * frame.width() / room.width().max(1);
        let (wide, high) = (part(size.right), part(size.bottom));
        paint::shadow(canvas, Rect::sized(frame.left + (frame.width() - wide) / 2, frame.top + (frame.height() - high) / 2, wide, high), CORNER, 24);
        let mask = path.fill(&seen);
        canvas.real().rows(&seen, |y, first, row| {
            let (from, cover) = (&image.read(y - real.top)[(first - real.left) as usize..], &mask.row(y)[(first - seen.left) as usize..]);
            for ((pixel, &color), &part) in row.iter_mut().zip(from).zip(cover) {
                *pixel = grafik::mix(*pixel, color, part.into());
            }
        });
    }
}
/// Steht für eine Rechnung.
pub fn sum_into(canvas: &mut Canvas, (left, top): (i32, i32), side: i32) {
    grafik::badge::plate(canvas, sign::SUM, (left, top), side, 0x4f6bd8, 20);
}
pub fn order_into(canvas: &mut Canvas, (left, top): (i32, i32), side: i32, order: &orders::Order, tint: Option<Color>) {
    grafik::badge::plate(canvas, order.strokes, (left, top), side, tint.map_or(order.color, grafik::readable), 18);
}
/// So blau wie das Programm „Uhr“
pub fn clock_into(canvas: &mut Canvas, (left, top): (i32, i32), side: i32, strokes: &[Stroke]) {
    grafik::badge::plate(canvas, strokes, (left, top), side, 0x4f6bd8, 12);
}
/// Steht für das Web.
fn globe_into(canvas: &mut Canvas, (left, top): (i32, i32), side: i32, (fill, ink): (Color, Color)) {
    paint::plate(canvas, &Rect::sized(left, top, side, side), side * 3 / 10, (fill, 255));
    let inner = side * 2 / 3;
    sign(canvas, sign::GLOBE, left + (side - inner) / 2, top + (side - inner) / 2, inner, ink);
}
