// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Ersteinrichtung (`/einrichten`): sechs Seiten auf einer Karte vor dem Hintergrundbild. Überall ist schon etwas Gutes gewählt, wer nur auf
//! „Weiter“ klickt, bekommt ein fertiges System.
//!
//! Der Kernel startet sie beim ersten Hochfahren mit Administratorrechten, deshalb fragt hier keine Karte nach. Tastatur, Zeitzone und Aussehen
//! gelten sofort. Alles andere sammelt `Answers`, bis der letzte Schritt bestätigt ist. Daraus kann später eine Antwortdatei werden.
use crate::{accounts::{self, Accounts}, clips, clock, keys, shade, wallpaper, *};
use client::ntdll::{NyuChangeClock, NyuChangeFirewall, NyuChangeLayout, NyuChangeShield};
use core::mem;
use grafik::{depth::{floating, Height, Tile}, mix, motion::{placed, Curve, WHOLE}, rainbow, sign::{self, Stroke}, Color, Font, Path, Pixels, Scale, TextCache, BOLD, NORMAL};
use netz::computer::{is_valid, numbered, LONGEST, SUGGESTIONS};
use nt::{account::*, clock::CLOCK_ZONE, keyboard::{Layout, LAYOUTS}, layout::LAYOUT_SET, net::NETWORK_NAME, shield::SHIELD_ON, zone::PLACES, Status};
use uhrwerk::towns;

const CLASS: &str = "NyuEinrichten";
const NAME: &str = "Einrichten";
/// Steht darin etwas anderes als `OPEN`, startet der Kernel sie nicht mehr.
const STATE: &str = r"C:\Windows\Einrichtung.txt";
const DONE: &str = "fertig";
/// Alles ist übernommen, dabei steht, ob es geklappt hat.
const APPLIED: u32 = 0x8001;
const MOVE: u64 = 1;
const BLINK: u64 = 2;
const CARD: (i32, i32) = (680, 640);
const RADIUS: i32 = 24;
const SIDE: i32 = 34;
/// Darunter stehen die Knöpfe und die Punkte.
const FOOT: i32 = 104;
const EASE: Curve = Curve([160, 1000, 300, 1000]);
/// Für Farben auf einem langen Weg
const LONG: Curve = Curve([330, 1000, 680, 1000]);
/// Seitenwechsel, Flug eines Vorschlags und das Leuchten danach, in Millisekunden
const TURN: u64 = 560;
const FLIGHT: u64 = 620;
const GLOW: u64 = 900;
/// Zeilen einer Auswahl, und wie viele auf die Karte passen
const HIT: i32 = 44;
const SHOWN: usize = 8;
const BLUE: Color = 0x4f6bd8;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Step {
    Hello,
    Account,
    Name,
    Look,
    Care,
    Done,
}
const STEPS: [Step; 6] = [Step::Hello, Step::Account, Step::Name, Step::Look, Step::Care, Step::Done];
/// Felder zum Tippen
const TRY: usize = 0;
const USER: usize = 1;
const PASSWORD: usize = 2;
const AGAIN: usize = 3;
const COMPUTER: usize = 4;
const SEARCH: usize = 5;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Do {
    Next,
    Back,
    Field(usize),
    /// Öffnet eine der beiden Auswahlen.
    Open(Pick),
    Detect,
    Hit(usize),
    Suggest(usize),
    Mode(usize),
    Picture(usize),
    /// Akzentfarbe, 0 ist keine
    Swatch(usize),
    Pin,
    Shield,
    Recent,
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Pick {
    Keyboard,
    Zone,
}

/// Einzeiliges Feld. Der Schreibstrich steht vor dem Zeichen mit dieser Nummer.
#[derive(Default)]
struct Field {
    text: Vec<char>,
    at: usize,
    all: bool,
    hidden: bool,
    most: usize,
}
impl Field {
    fn new(text: &str, most: usize, hidden: bool) -> Self {
        let text: Vec<char> = text.chars().collect();
        Field { at: text.len(), text, all: false, hidden, most }
    }
    fn set(&mut self, text: &str) {
        self.text = text.chars().take(self.most).collect();
        (self.at, self.all) = (self.text.len(), false);
    }
    fn string(&self) -> String {
        self.text.iter().collect()
    }
    fn shown(&self) -> String {
        if self.hidden { "•".repeat(self.text.len()) } else { self.string() }
    }
    fn letter(&mut self, letter: char) {
        self.cut();
        if !letter.is_control() && self.text.len() < self.most {
            self.text.insert(self.at, letter);
            self.at += 1;
        }
    }
    /// Nimmt weg, was gewählt ist.
    fn cut(&mut self) -> bool {
        let all = mem::take(&mut self.all);
        if all {
            self.text.clear();
            self.at = 0;
        }
        all
    }
    fn key(&mut self, code: u32, control: bool) -> bool {
        match code {
            0x41 if control => {
                self.all = !self.text.is_empty();
                return true;
            }
            0x08 => if !self.cut() && self.at > 0 {
                let from = if control { 0 } else { self.at - 1 };
                self.text.drain(from..self.at);
                self.at = from;
            },
            0x2e => if !self.cut() && self.at < self.text.len() {
                self.text.remove(self.at);
            },
            0x25 => self.at = self.at.saturating_sub(1),
            0x27 => self.at = (self.at + 1).min(self.text.len()),
            0x24 => self.at = 0,
            0x23 => self.at = self.text.len(),
            _ => return false,
        }
        self.all = false;
        true
    }
}
/// Was erst am Ende gilt
#[derive(Clone, PartialEq)]
struct Answers {
    user: String,
    password: String,
    pin: bool,
    computer: String,
    shield: bool,
    recent: bool,
}
struct Order {
    window: u64,
    new: Answers,
    /// So steht es gerade, damit ein zweiter Versuch nicht noch einmal dasselbe ändert.
    old: Answers,
}
struct Answer {
    /// Was davon jetzt gilt
    now: Answers,
    trouble: Option<(Step, String)>,
}
/// Ein Vorschlag fliegt ins Feld.
struct Flight {
    text: String,
    from: Rect,
    since: u64,
}
struct State {
    window: u64,
    size: (i32, i32),
    scale: Scale,
    place: Rect,
    step: usize,
    pick: Option<(Pick, Vec<(String, String, u32)>)>,
    slid: usize,
    fields: Vec<Field>,
    pin: bool,
    shield: bool,
    recent: bool,
    ideas: Vec<String>,
    towns: String,
    pictures: Vec<wallpaper::Choice>,
    small: Vec<Option<Vec<Color>>>,
    old: Answers,
    trouble: Option<String>,
    working: bool,
    hot: Option<Do>,
    focus: Option<Do>,
    /// Bedient mit der Tastatur? Nur dann ist zu sehen, wo sie steht.
    keys: bool,
    blink: bool,
    hits: Vec<(Rect, Do)>,
    cache: TextCache,
    floats: Vec<Floating>,
    /// Hintergrund mit Schatten und leerer Karte, und die Karte, wie sie gerade aussieht
    back: Surface,
    card: Surface,
    turn: Option<(Surface, u64, i32)>,
    flight: Option<Flight>,
    glow: Option<u64>,
}
type Floating = ([i32; 3], Color, Height, Tile);

fn own(color: Color) -> Color {
    grafik::washed(color, tint())
}
fn accent() -> Color {
    grafik::readable(tint().unwrap_or(BLUE))
}
fn now() -> u64 {
    unsafe { GetTickCount64() }
}
/// Wie weit etwas nach dieser Kurve ist, bis `WHOLE`. `None`, wenn es vorbei ist.
fn along(curve: Curve, since: u64, long: u64) -> Option<i32> {
    let gone = now().saturating_sub(since);
    (gone < long).then(|| curve.at((gone * WHOLE as u64 / long) as i32))
}

struct Paper<'a> {
    canvas: Canvas<'a>,
    cache: &'a mut TextCache,
    floats: &'a mut Vec<Floating>,
    hits: Vec<(Rect, Do)>,
    hot: Option<Do>,
    focus: Option<Do>,
    keys: bool,
    blink: bool,
}
impl Paper<'_> {
    fn float(&mut self, area: &Rect, radius: i32, fill: Color, height: Height) {
        let size = [area.width(), area.height(), radius];
        let at = self.floats.iter().position(|one| one.0 == size && one.1 == fill && one.2 == height).unwrap_or_else(|| {
            if self.floats.len() >= 40 {
                self.floats.remove(0);
            }
            self.floats.push((size, fill, height, floating((size[0], size[1]), radius, self.canvas.scale(), fill, height)));
            self.floats.len() - 1
        });
        let (tile, scale) = (&self.floats[at].3, self.canvas.scale());
        let (left, top) = (scale.to(area.left - height.reach()), scale.to(area.top - height.reach()));
        self.canvas.real().rows(&Rect::sized(left, top, tile.width, tile.height), |y, first, row| {
            let pixels = &tile.pixels[((y - top) * tile.width + first - left) as usize..];
            row.iter_mut().zip(pixels).for_each(|(pixel, &new)| *pixel = mix(*pixel, new & 0xff_ffff, new >> 24));
        });
    }
    /// `side`: 0 links, 1 Mitte, 2 rechts
    fn text(&mut self, font: &'static Font, size: i32, area: &Rect, side: i32, text: &str, color: Color) {
        let left = area.left + side * (area.width() - font.width(text, size)).max(0) / 2;
        let top = area.top + (area.height() - font.line(size)) / 2;
        self.canvas.text_within(self.cache, font, size, left, top, area.right - left, text, color);
    }
    /// Überschrift einer Seite, darunter ein Satz
    fn head(&mut self, title: &str, about: &str) {
        self.text(&BOLD, 27, &Rect::sized(SIDE, 30, CARD.0 - 2 * SIDE, 36), 0, title, own(INK));
        self.text(&NORMAL, 15, &Rect::sized(SIDE, 70, CARD.0 - 2 * SIDE, 24), 0, about, own(MUTED));
    }
    fn is_hot(&self, what: Do) -> bool {
        self.hot == Some(what)
    }
    /// Merkt sich, was hier anzuklicken ist, und zeigt, ob die Tastatur dort steht.
    fn hit(&mut self, area: &Rect, radius: i32, what: Do) {
        self.hits.push((*area, what));
        if self.keys && self.focus == Some(what) && !matches!(what, Do::Field(_)) {
            self.canvas.rounded(&area.grown(4), radius + 4, own(INK));
            self.canvas.rounded(&area.grown(2), radius + 2, own(CANVAS));
        }
    }
    fn mark(&mut self, strokes: &[Stroke], left: i32, middle: i32, size: i32, color: Color) {
        self.float(&Rect::sized(left, middle - size / 2, size, size), size * 3 / 10, color, Height::Button);
        let inner = size * 11 / 20;
        sign::sign(&mut self.canvas, strokes, left + (size - inner) / 2, middle - inner / 2, inner, 0xffffff);
    }
    fn button(&mut self, area: Rect, what: Do, text: &str, main: bool) {
        self.hit(&area, 12, what);
        let hot = self.is_hot(what);
        let fill = if main { if hot { mix(accent(), 0, 34) } else { accent() } } else { own(grafik::depth::back(hot, Height::Button)) };
        self.float(&area, 12, fill, Height::Button);
        self.text(if main { &BOLD } else { &NORMAL }, 15, &area, 1, text, if main { 0xffffff } else { own(INK) });
    }
    fn chip(&mut self, right: i32, middle: i32, what: Do, text: &str) -> i32 {
        let width = NORMAL.width(text, 15).min(280) + 28;
        let area = Rect::sized(right - width, middle - 18, width, 36);
        self.hit(&area, 11, what);
        let fill = own(if self.is_hot(what) { BORDER } else { ELEVATED });
        self.canvas.rounded(&area, 11, fill);
        self.text(&NORMAL, 15, &area.grown(-6), 1, text, own(INK));
        area.left
    }
    /// Zeichen, Name und was damit ist. Liefert die Mitte der Zeile.
    fn row(&mut self, card: &Rect, top: i32, high: i32, (strokes, color): (&[Stroke], Color), name: &str, about: &str, room: i32) -> i32 {
        let middle = top + high / 2;
        if top > card.top {
            self.canvas.fill(&Rect::new(card.left + 20, top, card.right - 20, top + 1), own(HAIRLINE));
        }
        self.mark(strokes, card.left + 20, middle, 36, color);
        let text = Rect::new(card.left + 72, middle - 21, card.right - room, middle + 1);
        if about.is_empty() {
            self.text(&BOLD, 15, &text.moved(0, 10), 0, name, own(INK));
        } else {
            self.text(&BOLD, 15, &text, 0, name, own(INK));
            self.text(&NORMAL, 14, &text.moved(0, 21), 0, about, own(MUTED));
        }
        middle
    }
    fn switch(&mut self, right: i32, middle: i32, what: Do, on: bool) {
        let area = Rect::sized(right - 50, middle - 14, 50, 28);
        self.hit(&area, 14, what);
        self.canvas.pill(&area, if on { accent() } else { own(CONTROL) });
        self.canvas.pill(&Rect::sized(if on { area.right - 25 } else { area.left + 3 }, area.top + 3, 22, 22), 0xffffff);
    }
    /// Feld zum Tippen. `flying`: Der Text ist noch unterwegs.
    fn field(&mut self, area: &Rect, at: usize, field: &Field, hint: &str, large: bool, flying: bool) {
        let what = Do::Field(at);
        let lit = self.focus == Some(what);
        let (font, size, side, radius) = if large { (&BOLD, 24, 1, 22) } else { (&NORMAL, 16, 0, 13) };
        self.hits.push((*area, what));
        self.float(area, radius, own(SURFACE), if large { Height::Card } else { Height::Button });
        if lit {
            self.canvas.rounded(area, radius, accent());
            self.canvas.rounded(&area.grown(-2), radius - 2, own(SURFACE));
        }
        if flying {
            return;
        }
        let inner = Rect { left: area.left + 18, right: area.right - 18, ..*area };
        let text = field.shown();
        let wide = |upto: usize| font.width(&text.chars().take(upto).collect::<String>(), size);
        let (whole, before) = (wide(usize::MAX), wide(field.at));
        // Ist der Text länger als das Feld, bleibt der Strich zu sehen.
        let from = if whole <= inner.width() { inner.left + side * (inner.width() - whole) / 2 } else { inner.left - (before - inner.width() + 4).max(0) };
        let top = inner.top + (inner.height() - font.line(size)) / 2;
        if field.all && lit {
            self.canvas.clipped(&inner).rounded(&Rect::sized(from - 3, top - 2, whole + 6, font.line(size) + 4), 5, mix(own(SURFACE), accent(), 70));
        }
        if text.is_empty() {
            self.text(font, size, &inner, side, hint, own(FAINT));
        } else {
            self.canvas.clipped(&Rect { left: inner.left - 1, right: inner.right + 2, ..inner }).text(self.cache, font, size, from, top, &text, own(INK));
        }
        if lit && self.blink && !field.all {
            let left = if text.is_empty() && side == 1 { inner.left + (inner.width() - font.width(hint, size)) / 2 - 3 } else if text.is_empty() { from - 3 } else { from + before };
            self.canvas.rounded(&Rect::sized(left, top + 1, 2, font.line(size) - 2), 1, accent());
        }
    }
}

impl State {
    fn new(window: u64) -> Option<Self> {
        let accounts = Accounts::read();
        let user = accounts.own().map_or(String::new(), |account| account.name.clone());
        let random = (now() as u32).wrapping_mul(0x9e37_79b1) >> 7;
        let mut info = nt::net::NetworkInfo::default();
        unsafe { client::ntdll::NyuQueryNetwork(&mut info) };
        // Den Namen von sich aus trägt jeder PC. Damit sich zwei nicht verwechseln, schlägt die Einrichtung immer einen eigenen vor.
        let automatic = numbered(random);
        let mut ideas = vec![automatic.clone()];
        ideas.extend((0..3).map(|at| SUGGESTIONS[(random as usize + at) % SUGGESTIONS.len()].into()));
        let old = Answers { user: user.clone(), password: String::new(), pin: false, computer: info.computer().into(), shield: true, recent: true };
        let fields = vec![Field::new("", 40, false), Field::new(if user == "Nutzer" { "" } else { &user }, 20, false), Field::new("", 120, true), Field::new("", 120, true),
            Field::new(&automatic, LONGEST, false), Field::new("", 40, false)];
        let mut new = State { window, size: (0, 0), scale: Scale::ONE, place: Rect::default(), step: 0, pick: None, slid: 0, fields, pin: true, shield: true, recent: true, ideas,
            towns: String::new(), pictures: wallpaper::all(&[]).into_iter().filter(|one| !one.own).collect(), small: Vec::new(), old, trouble: None, working: false, hot: None, focus: Some(Do::Next), keys: false, blink: true, hits: Vec::new(),
            cache: TextCache::default(), floats: Vec::new(), back: Surface::new(1, 1, 0)?, card: Surface::new(1, 1, 0)?, turn: None, flight: None, glow: None };
        new.pictures.truncate(5);
        new.small.resize_with(new.pictures.len(), || None);
        new.measure()?;
        Some(new)
    }
    /// Der Bildschirm ist jetzt so groß, oder das Bild dahinter ist ein anderes.
    fn measure(&mut self) -> Option<()> {
        let info = wallpaper::screen();
        gui::use_shade(info[26]);
        TINT.store(info[19], Relaxed);
        self.scale = Scale::new(info[7] as i32);
        self.size = (self.scale.covering(info[16] as i32), self.scale.covering(info[17] as i32));
        let (width, height) = self.size;
        self.place = Rect::sized((width - CARD.0) / 2, (height - CARD.1) / 2, CARD.0, CARD.1);
        self.back = Surface::scaled(width, height, self.scale, own(FRAME))?;
        let (real, chosen) = (self.back.bounds(), wallpaper::chosen());
        if let Some(pixels) = wallpaper::picture(&chosen, real.right, real.bottom) {
            for (y, row) in (0..real.bottom).zip(pixels.chunks_exact(real.right as usize)) {
                self.back.row(y).copy_from_slice(row);
            }
            look::at_night(&mut self.back);
        }
        let mut canvas = Canvas::new(&mut self.back);
        grafik::pane::shadow(&mut canvas, &self.scale.rect(&self.place), self.scale.size(RADIUS), self.scale, 255);
        canvas.rounded(&self.place, RADIUS, own(CANVAS));
        self.floats.clear();
        self.turn = None;
        self.render();
        Some(())
    }
    fn at(&self) -> Step {
        STEPS[self.step]
    }
    fn field(&self) -> Option<usize> {
        self.focus.and_then(|focus| if let Do::Field(at) = focus { Some(at) } else { None })
    }
    /// Alles auf der Karte über den Knöpfen
    fn draw_page(&mut self) -> Option<Surface> {
        let mut image = Surface::scaled(CARD.0, CARD.1 - FOOT, self.scale, own(CANVAS))?;
        let (mut cache, mut floats) = (mem::take(&mut self.cache), mem::take(&mut self.floats));
        let mut paper = Paper { canvas: Canvas::new(&mut image), cache: &mut cache, floats: &mut floats, hits: Vec::new(), hot: self.hot, focus: self.focus, keys: self.keys, blink: self.blink };
        if self.pick.is_some() {
            self.draw_pick(&mut paper);
        } else {
            match self.at() {
                Step::Hello => self.draw_hello(&mut paper),
                Step::Account => self.draw_account(&mut paper),
                Step::Name => self.draw_name(&mut paper),
                Step::Look => self.draw_look(&mut paper),
                Step::Care => self.draw_care(&mut paper),
                Step::Done => self.draw_done(&mut paper),
            }
        }
        if let Some(trouble) = &self.trouble {
            let area = Rect::sized(SIDE, CARD.1 - FOOT - 32, CARD.0 - 2 * SIDE, 24);
            sign::sign(&mut paper.canvas, sign::WARNING, area.left, area.top + 3, 18, own(DANGER));
            paper.text(&NORMAL, 14, &Rect { left: area.left + 26, ..area }, 0, trouble, own(DANGER));
        }
        self.hits = paper.hits;
        (self.cache, self.floats) = (cache, floats);
        (0..image.bounds().bottom).for_each(|y| image.row(y).iter_mut().for_each(|pixel| *pixel |= 0xff00_0000));
        Some(image)
    }
    fn draw_hello(&self, paper: &mut Paper) {
        paper.head("Hallo!", "Tastatur und Zeitzone hat NyuOS schon gewählt. Stimmt das?");
        grafik::logo(&mut paper.canvas, CARD.0 / 2 - 48, 118, 96, own(INK));
        let card = Rect::sized(SIDE, 242, CARD.0 - 2 * SIDE, 3 * 62);
        paper.float(&card, 17, own(SURFACE), Height::Card);
        let middle = paper.row(&card, card.top, 62, (sign::GLOBE, 0x2f8fe0), "Sprache", "Weitere kommen noch", 140);
        paper.text(&NORMAL, 15, &Rect::new(card.right - 180, middle - 14, card.right - 20, middle + 14), 2, "Deutsch", own(MUTED));
        let layout = layout();
        let middle = paper.row(&card, card.top + 62, 62, (sign::KEYBOARD, 0xc2527f), "Tastatur", "", 320);
        let left = paper.chip(card.right - 20, middle, Do::Open(Pick::Keyboard), layout.name);
        paper.chip(left - 8, middle, Do::Detect, "Erkennen");
        let middle = paper.row(&card, card.top + 124, 62, (sign::TIMER, 0xe58a2b), "Zeitzone", "", 320);
        paper.chip(card.right - 20, middle, Do::Open(Pick::Zone), &zone_name(unsafe { clock::here() }.0));
        paper.field(&Rect::sized(SIDE, card.bottom + 20, card.width(), 46), TRY, &self.fields[TRY], "Hier kannst du die Tastatur ausprobieren", false, false);
    }
    fn draw_account(&self, paper: &mut Paper) {
        paper.head("Wer bist du?", "Das Konto liegt nur auf diesem PC. Eine Anmeldung im Internet braucht es nicht.");
        let place = |top: i32| Rect::sized(SIDE, top, CARD.0 - 2 * SIDE, 50);
        let mut label = |top: i32, text: &str| paper.text(&BOLD, 14, &Rect::sized(SIDE + 4, top, 400, 22), 0, text, own(INK));
        label(120, "Dein Name");
        label(212, "Kennwort");
        paper.field(&place(146), USER, &self.fields[USER], "So spricht NyuOS dich an", false, false);
        let half = (CARD.0 - 2 * SIDE - 14) / 2;
        let first = Rect { right: SIDE + half, ..place(238) };
        paper.field(&first, PASSWORD, &self.fields[PASSWORD], "Kennwort", false, false);
        paper.field(&first.moved(half + 14, 0), AGAIN, &self.fields[AGAIN], "Noch einmal", false, false);
        let card = Rect::sized(SIDE, 316, CARD.0 - 2 * SIDE, 66);
        paper.float(&card, 17, own(SURFACE), Height::Card);
        if self.fields[PASSWORD].text.is_empty() {
            paper.row(&card, card.top, 66, (sign::LOCK, 0x8a5ce6), "Ohne Kennwort", "Dann kommt jeder hinein, der den PC einschaltet. Du kannst es später nachholen.", 20);
        } else {
            let middle = paper.row(&card, card.top, 66, (sign::PIN, 0x4f6bd8), "Zusätzlich eine PIN", "Zum schnellen Entsperren. Du wählst sie gleich auf einer Karte.", 90);
            paper.switch(card.right - 20, middle, Do::Pin, self.pin);
        }
    }
    fn draw_name(&self, paper: &mut Paper) {
        let whole = Rect::sized(SIDE, 92, CARD.0 - 2 * SIDE, 42);
        paper.text(&BOLD, 32, &whole, 1, "Wie soll dein PC heißen?", own(INK));
        paper.text(&NORMAL, 16, &Rect::sized(SIDE, 142, whole.width(), 26), 1, "So findest du ihn im Netzwerk wieder. In fremden Netzen sagt er ihn nicht.", own(MUTED));
        let field = name_field();
        if let Some(glow) = self.glow.and_then(|since| along(LONG, since, GLOW)) {
            draw_glow(&mut paper.canvas, &field, ((WHOLE - glow) * 255 / WHOLE) as u32);
        }
        paper.field(&field, COMPUTER, &self.fields[COMPUTER], "Name eintippen", true, self.flight.is_some());
        for (at, (area, idea)) in chips(&self.ideas).into_iter().zip(&self.ideas).enumerate() {
            let what = Do::Suggest(at);
            paper.hit(&area, 22, what);
            let fill = own(grafik::depth::back(paper.is_hot(what), Height::Button));
            paper.float(&area, 22, fill, Height::Button);
            let used = self.flight.as_ref().map_or(self.fields[COMPUTER].string() == *idea, |flight| flight.text == *idea);
            paper.text(&BOLD, 16, &area, 1, idea, if used { own(FAINT) } else { own(INK) });
        }
        paper.text(&NORMAL, 14, &Rect::sized(SIDE, 354, whole.width(), 24), 1, "Klick einen Vorschlag an und tippe gleich weiter.", own(MUTED));
    }
    fn draw_look(&self, paper: &mut Paper) {
        paper.head("Wie soll es aussehen?", "Du siehst es sofort. Alles lässt sich später in den Einstellungen ändern.");
        let mode = shade::mode();
        for (at, area) in modes().into_iter().enumerate() {
            let what = Do::Mode(at);
            let picture = Rect { bottom: area.bottom - 28, ..area };
            choice(paper, &picture, what, at == mode);
            if let Some(image) = shade::tile_picture((picture.width(), picture.height()), shade::number(at)) {
                stamp(&mut paper.canvas, &picture, 12, |x, y| {
                    let row = image.read(y.min(image.bounds().bottom - 1));
                    row[(x as usize).min(row.len() - 1)]
                });
            }
            paper.text(if at == mode { &BOLD } else { &NORMAL }, 14, &Rect { top: picture.bottom + 6, ..area }, 1, shade::mode_name(at), own(INK));
        }
        paper.text(&BOLD, 14, &Rect::sized(SIDE + 2, 254, 300, 22), 0, "Hintergrund", own(INK));
        let chosen = wallpaper::chosen();
        for (at, area) in pictures(self.pictures.len()).into_iter().enumerate() {
            choice(paper, &area, Do::Picture(at), self.pictures[at].key.eq_ignore_ascii_case(&chosen));
            let wide = self.scale.rect(&area).width();
            match &self.small[at] {
                Some(pixels) if !pixels.is_empty() => stamp(&mut paper.canvas, &area, 12, |x, y| pixels[((y * wide + x) as usize).min(pixels.len() - 1)]),
                _ => paper.canvas.rounded(&area, 12, own(ELEVATED)),
            }
        }
        paper.text(&BOLD, 14, &Rect::sized(SIDE + 2, 386, 300, 22), 0, "Farbe", own(INK));
        let now = tint();
        for (at, area) in swatches().into_iter().enumerate() {
            let what = Do::Swatch(at);
            let color = at.checked_sub(1).map(|at| wallpaper::SWATCHES[at]);
            let middle = ((area.left + area.right) * 128, (area.top + area.bottom) * 128);
            paper.hits.push((area, what));
            if color == now || paper.is_hot(what) || paper.keys && paper.focus == Some(what) {
                let ring = if paper.keys && paper.focus == Some(what) { own(INK) } else if color == now { color.map_or(own(MUTED), grafik::readable) } else { own(BORDER) };
                paper.canvas.dot(middle, 23 * 256, ring, 255);
                paper.canvas.dot(middle, 20 * 256, own(CANVAS), 255);
            }
            paper.canvas.dot(middle, 17 * 256, color.unwrap_or(own(BORDER)), 255);
            if color.is_none() {
                // Ein Schrägstrich heißt überall „keine“.
                sign::sign(&mut paper.canvas, &[Stroke::Line(&[(40, 160), (160, 40)])], area.left + 13, area.top + 13, 20, own(MUTED));
            } else if color == now {
                sign::sign(&mut paper.canvas, sign::CHECK, area.left + 14, area.top + 14, 18, 0xffffff);
            }
        }
    }
    fn draw_care(&self, paper: &mut Paper) {
        paper.head("Wie viel Schutz möchtest du?", "Empfohlen ist alles an.");
        let card = Rect::sized(SIDE, 120, CARD.0 - 2 * SIDE, 2 * 74);
        paper.float(&card, 17, own(SURFACE), Height::Card);
        let middle = paper.row(&card, card.top, 74, (sign::SHIELD, 0x1f9d76), "Virenschutz", "Prüft Programme vor dem Start. Kostet etwas Tempo und Speicher.", 90);
        paper.switch(card.right - 20, middle, Do::Shield, self.shield);
        let middle = paper.row(&card, card.top + 74, 74, (sign::TIMER, 0x2f8fe0), "Zuletzt benutzte Dateien merken", "Du findest sie dann schneller wieder. Die Liste bleibt auf diesem PC.", 90);
        paper.switch(card.right - 20, middle, Do::Recent, self.recent);
        let card = Rect::sized(SIDE, card.bottom + 20, card.width(), 2 * 74);
        paper.float(&card, 17, own(SURFACE), Height::Card);
        paper.row(&card, card.top, 74, (sign::NET, 0x5a63d8), "Firewall", "Läuft immer. Von außen kommt nur herein, was du erlaubst.", 20);
        paper.row(&card, card.top + 74, 74, (sign::MICROPHONE, 0xd9534f), "Mikrofon", "Jedes Programm muss dich vorher einmal fragen.", 20);
    }
    fn draw_done(&self, paper: &mut Paper) {
        let hello = if self.old.user.is_empty() || self.old.user == "Nutzer" { String::from("Fertig!") } else { format!("Fertig, {}!", self.old.user) };
        paper.head(&hello, "NyuOS gehört jetzt dir. Alles hier findest du später in den Einstellungen wieder.");
        grafik::logo(&mut paper.canvas, CARD.0 / 2 - 60, 124, 120, own(INK));
        let card = Rect::sized(SIDE, 280, CARD.0 - 2 * SIDE, 3 * 66);
        paper.float(&card, 17, own(SURFACE), Height::Card);
        let way = match (self.old.password.is_empty(), self.old.pin) {
            (true, _) => "Ohne Kennwort",
            (_, true) => "Mit Kennwort und PIN",
            _ => "Mit Kennwort",
        };
        paper.row(&card, card.top, 66, (sign::PERSON, 0x4f6bd8), &self.old.user, way, 20);
        paper.row(&card, card.top + 66, 66, (sign::SCREEN, 0x1597a5), &self.old.computer, "So heißt dieser PC", 20);
        let (name, about, color) = if self.old.shield { ("Virenschutz an", "Prüft alles, bevor es startet", 0x1f9d76) } else { ("Virenschutz aus", "Einschalten geht unter „Datenschutz & Sicherheit“", 0xe58a2b) };
        paper.row(&card, card.top + 132, 66, (sign::SHIELD, color), name, about, 20);
    }
    fn draw_pick(&self, paper: &mut Paper) {
        let Some((pick, hits)) = &self.pick else { return };
        match pick {
            Pick::Keyboard => paper.head("Welche Tastatur hast du?", "Tipp einen Teil des Namens."),
            Pick::Zone => paper.head("Wo bist du?", "Tipp eine Stadt, ein Land oder ein Kürzel wie MEZ."),
        }
        paper.field(&Rect::sized(SIDE, 106, CARD.0 - 2 * SIDE, 48), SEARCH, &self.fields[SEARCH], "Suchen", false, false);
        if hits.is_empty() {
            let text = if self.fields[SEARCH].text.is_empty() { "" } else { "Nichts gefunden" };
            return paper.text(&NORMAL, 15, &Rect::sized(SIDE, 190, CARD.0 - 2 * SIDE, 30), 1, text, own(MUTED));
        }
        let shown = hits.len().min(SHOWN);
        let card = Rect::sized(SIDE, 168, CARD.0 - 2 * SIDE, HIT * shown as i32);
        paper.float(&card, 17, own(SURFACE), Height::Card);
        for (row, (name, about, _)) in hits.iter().skip(self.slid).take(shown).enumerate() {
            let area = Rect::sized(card.left, card.top + HIT * row as i32, card.width(), HIT);
            let what = Do::Hit(self.slid + row);
            paper.hits.push((area, what));
            if paper.is_hot(what) || paper.focus == Some(what) {
                paper.canvas.rounded(&Rect::new(area.left + 6, area.top + 4, area.right - 6, area.bottom - 4), 11, own(ELEVATED));
            }
            let right = NORMAL.width(about, 14).min(280);
            paper.text(&NORMAL, 15, &Rect { left: area.left + 20, right: area.right - 36 - right, ..area }, 0, name, own(INK));
            paper.text(&NORMAL, 14, &Rect { left: area.right - 20 - right, right: area.right - 20, ..area }, 2, about, own(MUTED));
        }
    }
    /// Setzt die Karte neu zusammen.
    fn render(&mut self) {
        let turn = self.turn.as_ref().and_then(|turn| along(EASE, turn.1, TURN));
        if turn.is_none() {
            self.turn = None;
        }
        let Some(page) = self.draw_page() else { return };
        let real = self.scale.rect(&self.place);
        if self.card.bounds() != Rect::sized(0, 0, real.width(), real.height()) {
            let Some(mut new) = Surface::new(real.width(), real.height(), 0) else { return };
            new.set_scale(self.scale);
            self.card = new;
        }
        for y in 0..real.height() {
            self.card.row(y).copy_from_slice(self.back.span(real.top + y, real.left, real.right));
        }
        let (scale, mut hits) = (self.scale, mem::take(&mut self.hits));
        let mut canvas = Canvas::new(&mut self.card);
        let size = (page.bounds().right * 256, page.bounds().bottom * 256);
        // Die Ecken der Karte gehören nicht zur Seite.
        let inner = Rect::new(RADIUS / 2, RADIUS / 2, CARD.0 - RADIUS / 2, CARD.1 - FOOT);
        let mut room = canvas.clipped(&inner);
        match (turn, &self.turn) {
            (Some(done), Some((old, _, way))) => {
                let far = scale.size(70) * 256;
                let part = |share: i32| (i64::from(far) * i64::from(share) / i64::from(WHOLE)) as i32 * way;
                // Das Alte ist weg, bevor das Neue ganz da ist. So liest man nie beides zugleich.
                placed(&mut room, old, [-part(done), 0, size.0, size.1], ((WHOLE - done * 2).max(0) * 255 / WHOLE) as u32, |color| color);
                placed(&mut room, &page, [part(WHOLE - done), 0, size.0, size.1], ((done * 2 - WHOLE).max(0) * 255 / WHOLE) as u32, |color| color);
            }
            _ => placed(&mut room, &page, [0, 0, size.0, size.1], 255, |color| color),
        }
        let mut paper = Paper { canvas, cache: &mut self.cache, floats: &mut self.floats, hits: Vec::new(), hot: self.hot, focus: self.focus, keys: self.keys, blink: self.blink };
        let top = CARD.1 - FOOT + 8;
        let picks = self.pick.is_some();
        if picks || self.step > 0 && STEPS[self.step] != Step::Done {
            paper.button(Rect::sized(SIDE, top, 104, 42), Do::Back, "Zurück", false);
        }
        if !picks {
            let text = match STEPS[self.step] {
                _ if self.working => "Moment …",
                Step::Done => "Los geht’s",
                Step::Care => "Fertigstellen",
                _ => "Weiter",
            };
            let width = BOLD.width(text, 15) + 48;
            paper.button(Rect::sized(CARD.0 - SIDE - width, top, width, 42), Do::Next, text, true);
            // Der Punkt der Seite wird lang, der vorige wieder rund.
            let done = turn.unwrap_or(WHOLE);
            let from = self.turn.as_ref().map_or(self.step as i32, |turn| self.step as i32 - turn.2);
            let mut left = CARD.0 / 2 - (5 * 18 + 26) / 2;
            for at in 0..STEPS.len() as i32 {
                let part = if at == self.step as i32 { done } else if at == from { WHOLE - done } else { 0 };
                let area = Rect::sized(left, CARD.1 - 30, 8 + 18 * part / WHOLE, 8);
                paper.canvas.pill(&area, mix(own(BORDER), accent(), (part * 255 / WHOLE) as u32));
                left = area.right + 10;
            }
        }
        hits.extend(paper.hits);
        self.hits = hits;
        self.draw_flight();
    }
    fn draw_flight(&mut self) {
        let Some(flight) = &self.flight else { return };
        let gone = now().saturating_sub(flight.since).min(FLIGHT);
        let time = (gone * WHOLE as u64 / FLIGHT) as i32;
        // Quer und hoch geht es verschieden schnell, so entsteht ein Bogen.
        let (across, up) = (Curve([300, 900, 300, 1000]).at(time), EASE.at(time));
        let to = name_field();
        let between = |from: i32, to: i32, part: i32| from + (to - from) * part / WHOLE;
        let (x, y) = (between(flight.from.left + flight.from.right, to.left + to.right, across) / 2, between(flight.from.top + flight.from.bottom, to.top + to.bottom, up) / 2);
        let (wide, high) = (between(flight.from.width(), BOLD.width(&flight.text, 24) + 40, up), between(flight.from.height(), 58, up));
        let area = Rect::sized(x - wide / 2, y - high / 2, wide, high);
        let mut canvas = Canvas::new(&mut self.card);
        let fade = (WHOLE - LONG.at(time)) * 255 / WHOLE;
        let mut path = Path::default();
        path.rounded(self.scale.rect(&area), self.scale.size(22), self.scale.size(22));
        let mut mask = path.fill(&canvas.real().visible());
        mask.cover.iter_mut().for_each(|cover| *cover = (i32::from(*cover) * fade / 255) as u8);
        canvas.mask(&mask, 0, 0, own(SURFACE));
        let size = between(16, 24, up);
        canvas.text(&mut self.cache, &BOLD, size, x - BOLD.width(&flight.text, size) / 2, y - BOLD.line(size) / 2, &flight.text, own(INK));
    }
    fn is_moving(&self) -> bool {
        self.turn.is_some() || self.flight.is_some() || self.glow.is_some()
    }
    /// Der nächste Schritt aller Bewegungen
    fn tick(&mut self) {
        let landed = self.flight.take_if(|flight| now().saturating_sub(flight.since) >= FLIGHT);
        if let Some(flight) = landed {
            self.fields[COMPUTER].set(&flight.text);
            self.focus = Some(Do::Field(COMPUTER));
        }
        if self.glow.is_some_and(|since| now().saturating_sub(since) >= GLOW && now() >= since) {
            self.glow = None;
        }
        self.redraw();
    }
    fn redraw(&mut self) {
        self.render();
        unsafe {
            InvalidateRect(self.window, &self.place, 0);
            if self.is_moving() { SetTimer(self.window, MOVE, 15, 0); } else { KillTimer(self.window, MOVE); }
        }
    }
    /// Wechselt die Seite. `way`: 1 vor, -1 zurück
    fn go(&mut self, way: i32, change: impl FnOnce(&mut Self)) {
        self.turn = None;
        let old = self.draw_page();
        change(self);
        (self.trouble, self.hot, self.slid) = (None, None, 0);
        self.focus = Some(match self.at() {
            _ if self.pick.is_some() => Do::Field(SEARCH),
            Step::Account => Do::Field(USER),
            Step::Name => Do::Field(COMPUTER),
            _ => Do::Next,
        });
        self.turn = old.map(|old| (old, now(), way));
        self.redraw();
    }
    fn search(&mut self) {
        let text = self.fields[SEARCH].string();
        self.slid = 0;
        let Some((pick, hits)) = &mut self.pick else { return };
        *hits = match pick {
            Pick::Zone => {
                let mut time = 0;
                unsafe { client::ntdll::NtQuerySystemTime(&mut time) };
                towns::find(&self.towns, &text).into_iter().map(|hit| {
                    let minutes = PLACES[hit.zone].zone().minutes(time);
                    let here = PLACES[hit.zone].zone().to_local(time) / 600_000_000 % 1440;
                    let sign = if minutes < 0 { '−' } else { '+' };
                    let more = if minutes % 60 == 0 { String::new() } else { format!(":{:02}", minutes.abs() % 60) };
                    (hit.name, format!("jetzt {}:{:02}, UTC{sign}{}{more}", here / 60, here % 60, minutes.abs() / 60), hit.zone as u32)
                }).collect()
            }
            Pick::Keyboard => {
                let wanted = towns::plain(&text);
                let mut all: Vec<&Layout> = LAYOUTS.iter().filter(|one| towns::plain(&format!("{} {}", one.name, one.kind)).contains(&wanted)).collect();
                // Was hier am häufigsten ist, steht oben.
                all.sort_by_key(|one| [0x407, 0xc07, 0x807, 0x409, 0x809].iter().position(|id| *id == one.id).unwrap_or(9));
                all.into_iter().map(|one| (String::from(one.name), String::from(one.kind), one.id)).collect()
            }
        };
    }
    /// Stimmt auf dieser Seite alles? Sonst, was nicht.
    fn check(&self) -> Result<(), (usize, &'static str)> {
        match self.at() {
            Step::Account if self.fields[PASSWORD].text != self.fields[AGAIN].text => Err((AGAIN, "Die beiden Kennwörter sind verschieden.")),
            Step::Account if self.fields[USER].string().chars().any(|c| r#""/\[]:;|=,+*?<>@%"#.contains(c)) => Err((USER, "In deinem Namen steht ein Zeichen, das hier nicht geht.")),
            Step::Name if !is_valid(self.fields[COMPUTER].string().trim()) => Err((COMPUTER, "Es gehen Buchstaben ohne Umlaute, Ziffern und Bindestriche, aber nicht nur Ziffern.")),
            _ => Ok(()),
        }
    }
    fn answers(&self) -> Answers {
        let user = self.fields[USER].string();
        let password = self.fields[PASSWORD].string();
        Answers { user: if user.trim().is_empty() { self.old.user.clone() } else { user.trim().into() }, pin: self.pin && !password.is_empty(), password,
            computer: self.fields[COMPUTER].string().trim().into(), shield: self.shield, recent: self.recent }
    }
    fn act(&mut self, what: Do) {
        if self.working {
            return;
        }
        match what {
            Do::Next if self.pick.is_some() => {}
            Do::Next => {
                if let Err((field, trouble)) = self.check() {
                    (self.trouble, self.focus) = (Some(trouble.into()), Some(Do::Field(field)));
                    return self.redraw();
                }
                match self.at() {
                    Step::Done => {
                        let done = unsafe { finish() };
                        if done { unsafe { DestroyWindow(self.window) }; } else { self.trouble = Some("Das ließ sich nicht merken. NyuOS fragt beim nächsten Start noch einmal.".into()) }
                        return;
                    }
                    Step::Care => {
                        self.working = unsafe { disk::thread(work, Order { window: self.window, new: self.answers(), old: self.old.clone() }) };
                        if !self.working {
                            self.trouble = Some("Der Speicher reicht nicht.".into());
                        }
                    }
                    _ => return self.go(1, |state| state.step += 1),
                }
            }
            Do::Back if self.pick.is_some() => return self.go(-1, |state| state.pick = None),
            Do::Back => return if self.step > 0 && self.at() != Step::Done { self.go(-1, |state| state.step -= 1) },
            Do::Field(at) => {
                self.focus = Some(what);
                self.fields[at].at = self.fields[at].text.len();
            }
            Do::Open(pick) => {
                if pick == Pick::Zone && self.towns.is_empty() {
                    self.towns = wallpaper::read_file(towns::FILE).and_then(|bytes| String::from_utf8(bytes).ok()).unwrap_or_default();
                }
                return self.go(1, |state| {
                    state.fields[SEARCH].set("");
                    state.pick = Some((pick, Vec::new()));
                    state.search();
                });
            }
            Do::Detect => _ = unsafe { editor::ShellExecuteW(0, wide("open").as_ptr(), wide(editor::PROGRAM).as_ptr(), wide("/erkennen").as_ptr(), null(), 1) },
            Do::Hit(at) => {
                let Some((pick, id)) = self.pick.as_ref().and_then(|(pick, hits)| Some((*pick, hits.get(at)?.2))) else { return };
                let done = match pick {
                    Pick::Keyboard => keys::read().0.iter().map(|board| unsafe { NyuChangeLayout(LAYOUT_SET, board.board, id) }).fold(Status::SUCCESS, |all, one| if one == Status::SUCCESS { all } else { one }),
                    Pick::Zone => unsafe { NyuChangeClock(CLOCK_ZONE, id.into(), null(), 0) },
                };
                if done == Status::SUCCESS {
                    return self.go(-1, |state| state.pick = None);
                }
                self.trouble = Some("Das ließ sich nicht ändern.".into());
            }
            Do::Suggest(at) => {
                let Some(from) = chips(&self.ideas).get(at).copied() else { return };
                (self.flight, self.glow, self.trouble) = (Some(Flight { text: self.ideas[at].clone(), from, since: now() }), Some(now() + 230), None);
                self.focus = Some(Do::Field(COMPUTER));
            }
            Do::Mode(at) => self.looks(shade::choose_mode(at)),
            Do::Picture(at) => if let Some(key) = self.pictures.get(at).map(|one| one.key.clone()) {
                self.looks(wallpaper::choose(&key));
            },
            Do::Swatch(0) => self.looks(wallpaper::set_tint(wallpaper::tint().0, false)),
            Do::Swatch(at) => self.looks(wallpaper::set_tint(wallpaper::SWATCHES[at - 1], true)),
            Do::Pin => self.pin = !self.pin,
            Do::Shield => self.shield = !self.shield,
            Do::Recent => self.recent = !self.recent,
        }
        self.redraw();
    }
    fn looks(&mut self, done: Result<(), &'static str>) {
        self.trouble = done.err().map(String::from);
        self.measure();
        unsafe { repaint(self.window) };
    }
    fn applied(&mut self, answer: Answer) {
        (self.working, self.old) = (false, answer.now);
        match answer.trouble {
            None => {
                // Das Kennwort steht nicht länger im Speicher als nötig. Für die letzte Seite zählt nur, ob es eins gibt.
                for at in [PASSWORD, AGAIN] {
                    self.fields[at].text.fill(' ');
                    self.fields[at].set("");
                }
                if !self.old.password.is_empty() {
                    self.old.password = "•".into();
                }
                self.go(1, |state| state.step += 1);
            }
            Some((step, text)) => {
                let to = STEPS.iter().position(|one| *one == step).unwrap_or(self.step);
                if to != self.step {
                    self.go(-1, |state| state.step = to);
                }
                self.trouble = Some(text);
                self.redraw();
            }
        }
    }
    /// Lädt das nächste kleine Hintergrundbild. Liefert, ob noch eins fehlt.
    fn load(&mut self) -> bool {
        let areas = pictures(self.pictures.len());
        let Some(at) = self.small.iter().position(Option::is_none) else { return false };
        let real = self.scale.rect(&areas[at]);
        self.small[at] = Some(wallpaper::picture(&self.pictures[at].key, real.width(), real.height()).unwrap_or_default());
        true
    }
    fn over(&self, (x, y): (i32, i32)) -> Option<Do> {
        let (x, y) = (x - self.place.left, y - self.place.top);
        self.hits.iter().rev().find(|hit| hit.0.contains(x, y)).map(|hit| hit.1)
    }
    fn key(&mut self, code: u32, shift: bool, control: bool) {
        (self.keys, self.blink) = (self.keys || matches!(code, 0x09 | 0x25..=0x28), true);
        let field = self.field();
        match code {
            0x1b => return self.act(Do::Back),
            0x09 => {
                let mut all: Vec<Do> = self.hits.iter().map(|hit| hit.1).collect();
                // „Weiter“ kommt vor „Zurück“, sonst ginge es nach dem letzten Feld rückwärts.
                all.sort_by_key(|one| match one { Do::Next => 1, Do::Back => 2, _ => 0 });
                let at = self.focus.and_then(|focus| all.iter().position(|one| *one == focus));
                let count = all.len().max(1);
                let next = at.map_or(0, |at| (at + if shift { count - 1 } else { 1 }) % count);
                self.focus = all.get(next).copied();
            }
            0x28 | 0x26 if self.pick.is_some() => {
                let count = self.pick.as_ref().map_or(0, |pick| pick.1.len());
                let at = if let Some(Do::Hit(at)) = self.focus { Some(at) } else { None };
                let next = if code == 0x28 { at.map_or(0, |at| at + 1).min(count.saturating_sub(1)) } else { at.map_or(0, |at| at.saturating_sub(1)) };
                if count > 0 {
                    self.focus = Some(if code == 0x26 && at == Some(0) { Do::Field(SEARCH) } else { Do::Hit(next) });
                    self.slid = self.slid.clamp((next + 1).saturating_sub(SHOWN), next);
                }
            }
            0x0d => return match self.focus {
                Some(Do::Field(SEARCH)) => self.act(Do::Hit(0)),
                Some(Do::Field(USER)) => self.key(0x09, false, false),
                Some(Do::Field(PASSWORD)) if !self.fields[PASSWORD].text.is_empty() => self.key(0x09, false, false),
                Some(Do::Field(_)) | None => self.act(Do::Next),
                Some(what) => self.act(what),
            },
            0x20 if field.is_none() => if let Some(what) = self.focus {
                return self.act(what);
            },
            _ => {
                let Some(at) = field.filter(|_| !self.working && self.flight.is_none()) else { return };
                if !self.fields[at].key(code, control) {
                    return;
                }
                self.typed(at);
            }
        }
        self.redraw();
    }
    fn typed(&mut self, at: usize) {
        self.trouble = None;
        if at == SEARCH {
            self.search();
        }
    }
    fn letter(&mut self, letter: char) {
        let Some(at) = self.field().filter(|_| !self.working && self.flight.is_none()) else { return };
        if !letter.is_control() {
            self.fields[at].letter(letter);
            self.blink = true;
            self.typed(at);
            self.redraw();
        }
    }
}
fn layout() -> &'static Layout {
    let boards = keys::read().0;
    keys::find(boards.first().map_or(LAYOUTS[0].id, |board| board.layout))
}
fn zone_name(at: usize) -> String {
    PLACES[at].cities.split(',').next().unwrap_or("").trim().into()
}
fn name_field() -> Rect {
    Rect::sized(CARD.0 / 2 - 240, 200, 480, 66)
}
fn chips(ideas: &[String]) -> Vec<Rect> {
    let wide: Vec<i32> = ideas.iter().map(|idea| BOLD.width(idea, 16) + 36).collect();
    let mut left = (CARD.0 - wide.iter().sum::<i32>() - 12 * (ideas.len() as i32 - 1)) / 2;
    wide.into_iter().map(|wide| {
        left += wide + 12;
        Rect::sized(left - wide - 12, 292, wide, 44)
    }).collect()
}
/// `count` gleich breite Flächen nebeneinander
fn beside(count: i32, top: i32, high: i32) -> Vec<Rect> {
    let wide = (CARD.0 - 2 * SIDE - 14 * (count - 1)) / count.max(1);
    (0..count).map(|at| Rect::sized(SIDE + at * (wide + 14), top, wide, high)).collect()
}
fn modes() -> Vec<Rect> {
    beside(4, 116, 118)
}
fn pictures(count: usize) -> Vec<Rect> {
    beside(count as i32, 284, 78)
}
fn swatches() -> Vec<Rect> {
    (0..=wallpaper::SWATCHES.len() as i32).map(|at| Rect::sized(SIDE - 6 + at * 54, 416, 46, 46)).collect()
}
/// Rahmen um etwas zum Auswählen
fn choice(paper: &mut Paper, area: &Rect, what: Do, chosen: bool) {
    paper.hits.push((*area, what));
    let focus = paper.keys && paper.focus == Some(what);
    if chosen || focus || paper.is_hot(what) {
        paper.canvas.rounded(&area.grown(5), 17, if focus { own(INK) } else if chosen { accent() } else { own(CONTROL) });
        paper.canvas.rounded(&area.grown(3), 15, own(CANVAS));
    }
}
/// Ein Bild mit runden Ecken. `pixel` nennt die Farbe an einem echten Punkt.
fn stamp(canvas: &mut Canvas, area: &Rect, radius: i32, pixel: impl Fn(i32, i32) -> Color) {
    let (real, round) = (canvas.scale().rect(area), canvas.scale().size(radius));
    let mut path = Path::default();
    path.rounded(real, round, round);
    let mut canvas = canvas.real();
    let mask = path.fill(&canvas.visible());
    canvas.rows(&mask.bounds, |y, first, row| {
        let cover = &mask.row(y)[(first - mask.bounds.left) as usize..];
        for (x, (under, &amount)) in (first..).zip(row.iter_mut().zip(cover)) {
            *under = mix(*under, pixel((x - real.left).clamp(0, real.width() - 1), (y - real.top).clamp(0, real.height() - 1)) & 0xff_ffff, amount.into());
        }
    });
}
/// Regenbogen um das Feld, wenn der Vorschlag darin landet
fn draw_glow(canvas: &mut Canvas, area: &Rect, amount: u32) {
    let (real, round) = (canvas.scale().rect(&area.grown(4)), canvas.scale().size(26));
    let mut path = Path::default();
    path.rounded(real, round, round);
    let mut canvas = canvas.real();
    let mask = path.fill(&canvas.visible());
    let wide = i64::from(real.width().max(1));
    canvas.rows(&mask.bounds, |y, first, row| {
        let cover = &mask.row(y)[(first - mask.bounds.left) as usize..];
        for (x, (under, &part)) in (first..).zip(row.iter_mut().zip(cover)) {
            *under = mix(*under, rainbow(i64::from(x - real.left) * 5 * 256 / wide), u32::from(part) * amount / 255);
        }
    });
}

/// Ändert, was noch nicht so ist. Was klappt, steht danach in `now`.
unsafe fn apply(new: &Answers, now: &mut Answers) -> Result<(), (Step, String)> {
    let id = Accounts::read().own().map(|account| account.id).ok_or((Step::Account, String::from("Das Konto ist nicht zu finden.")))?;
    let account = |what: u32, text: &str| accounts::change(what, id, text).map_err(|text| (Step::Account, text));
    if new.user != now.user {
        account(ACCOUNT_RENAME, &new.user)?;
        now.user = new.user.clone();
    }
    if new.password != now.password {
        account(ACCOUNT_PASSWORD, &format!("{}\0{}", now.password, new.password))?;
        (now.password, now.pin) = (new.password.clone(), false);
    }
    if new.computer != now.computer {
        let name = wide(&new.computer);
        if NyuChangeFirewall(name.as_ptr(), name.len() as u64 - 1, NETWORK_NAME) != Status::SUCCESS {
            return Err((Step::Name, "So kann der PC nicht heißen.".into()));
        }
        now.computer = new.computer.clone();
    }
    if new.shield != now.shield {
        if NyuChangeShield(SHIELD_ON, new.shield.into(), null(), 0) != Status::SUCCESS {
            return Err((Step::Care, "Der Virenschutz ließ sich nicht umstellen.".into()));
        }
        now.shield = new.shield;
    }
    if new.recent != now.recent {
        if !clips::keep_recent(new.recent) {
            return Err((Step::Care, "Das ließ sich nicht merken.".into()));
        }
        now.recent = new.recent;
    }
    // Zuletzt, denn dafür kommt eine Karte vom Kernel. Wer dort abbricht, hat eben keine, das ist kein Fehler.
    if new.pin && !now.pin {
        now.pin = accounts::change(ACCOUNT_PIN, id, "").is_ok();
    }
    Ok(())
}
unsafe extern "system" fn work(order: u64) -> u32 {
    let mut order = Box::from_raw(order as *mut Order);
    let trouble = apply(&order.new, &mut order.old).err();
    let answer = Box::into_raw(Box::new(Answer { now: order.old, trouble }));
    if PostMessageW(order.window, APPLIED, 0, answer as i64) == 0 {
        drop(Box::from_raw(answer));
    }
    0
}
/// Ab jetzt startet der Kernel sie nicht mehr.
unsafe fn finish() -> bool {
    let file = CreateFileW(wide(STATE).as_ptr(), 0x4000_0000, 0, 0, 2, 0x80, 0);
    if file == client::NO_HANDLE {
        return false;
    }
    let mut count = 0;
    let done = WriteFile(file, DONE.as_ptr(), DONE.len() as u32, &mut count, 0) != 0 && count as usize == DONE.len();
    CloseHandle(file);
    done
}

unsafe fn state<'a>(window: u64) -> Option<&'a mut State> {
    (GetWindowLongPtrW(window, -21) as *mut State).as_mut()
}
unsafe fn paint(window: u64) {
    let mut paint = Paint::default();
    let dc = BeginPaint(window, &mut paint);
    if let Some(state) = state(window) {
        let draw = |image: &Surface, area: &Rect| {
            let real = image.bounds();
            let mut pixels = Vec::with_capacity((real.right * real.bottom) as usize);
            (0..real.bottom).for_each(|y| pixels.extend(image.read(y).iter().map(|pixel| pixel | 0xff00_0000)));
            NyuDrawPixels(dc, area, pixels.as_ptr(), real.right, real.bottom);
        };
        if paint.area.join(&state.place) != state.place {
            draw(&state.back, &Rect::new(0, 0, state.size.0, state.size.1));
        }
        draw(&state.card, &state.place);
    }
    EndPaint(window, &paint);
}
unsafe extern "system" fn proc(window: u64, message: u32, first: u64, second: i64) -> i64 {
    let at = (low(second), high(second));
    match message {
        0x2 => {
            let old = SetWindowLongPtrW(window, -21, 0) as *mut State;
            if !old.is_null() {
                drop(Box::from_raw(old));
            }
            PostQuitMessage(0);
        }
        // WM_CLOSE: Dann kommt sie beim nächsten Start wieder.
        0x10 => if state(window).is_none_or(|state| !state.working) {
            DestroyWindow(window);
        },
        0xf => paint(window),
        0x14 => return 1,
        // WM_ACTIVATE, WM_DISPLAYCHANGE und WM_SETTINGCHANGE: Danach kann alles anders aussehen.
        0x6 | 0x7e | 0x1a => {
            let info = wallpaper::screen();
            if let Some(state) = state(window) {
                let same = (info[16] as i32, info[17] as i32) == (state.back.bounds().right, state.back.bounds().bottom) && info[26] == grafik::shade::shade() && info[19] == TINT.load(Relaxed);
                if !same {
                    state.small.iter_mut().for_each(|small| *small = None);
                    state.measure();
                    SetWindowPos(window, 0, 0, 0, state.size.0, state.size.1, 0x14);
                    repaint(window);
                } else {
                    state.redraw();
                }
            }
            return DefWindowProcW(window, message, first, second);
        }
        0x100 => if let Some(state) = state(window) {
            state.key(first as u32, GetKeyState(0x10) < 0, GetKeyState(0x11) < 0);
        },
        0x102 => if let (Some(state), Some(letter)) = (state(window), char::from_u32(first as u32)) {
            // Das Leerzeichen hat sonst schon den Knopf gedrückt.
            state.letter(letter);
        },
        0x113 => if let Some(state) = state(window) {
            if first == MOVE {
                state.tick();
            } else {
                state.blink = !state.blink;
                let loaded = state.at() == Step::Look && state.load();
                if loaded || state.field().is_some() && !state.is_moving() {
                    state.redraw();
                }
            }
        },
        0x200 => if let Some(state) = state(window) {
            let hot = state.over(at);
            if state.hot != hot {
                state.hot = hot;
                state.redraw();
            }
        },
        0x201 => if let Some(state) = state(window) {
            state.keys = false;
            if let Some(what) = state.over(at) {
                state.act(what);
            }
        },
        0x20a => if let Some(state) = state(window) {
            let most = state.pick.as_ref().map_or(0, |pick| pick.1.len().saturating_sub(SHOWN));
            state.slid = if high(first as i64) < 0 { (state.slid + 2).min(most) } else { state.slid.saturating_sub(2) };
            state.redraw();
        },
        APPLIED => {
            let answer = Box::from_raw(second as *mut Answer);
            if let Some(state) = state(window) {
                state.applied(*answer);
                SetForegroundWindow(window);
            }
        }
        _ => return DefWindowProcW(window, message, first, second),
    }
    0
}
pub unsafe fn run(order: &str) -> u32 {
    if order == "pruefen" {
        check().unwrap_or_else(|message| panic!("{message}"));
        return 0;
    }
    let (class, name) = (wide(CLASS), wide(NAME));
    let old = FindWindowW(class.as_ptr(), null());
    if old != 0 {
        SetForegroundWindow(old);
        return 0;
    }
    let module = GetModuleHandleW(null());
    let icon = |side: i32| LoadImageW(module, 1 as *const u16, 1, side, side, 0);
    let new = Class { size: size_of::<Class>() as u32, style: 0, proc, class_extra: 0, window_extra: 0, instance: module, icon: icon(32), cursor: LoadCursorW(0, 32512 as *const u16),
        background: 0, menu: null(), name: class.as_ptr(), small_icon: icon(16) };
    RegisterClassExW(&new);
    // WS_POPUP, ohne Rand über den ganzen Bildschirm
    let window = CreateWindowExW(0, class.as_ptr(), name.as_ptr(), 0x8000_0000, 0, 0, GetSystemMetrics(0), GetSystemMetrics(1), 0, 0, module, 0);
    let Some(new) = State::new(window).filter(|_| window != 0) else { return 1 };
    SetWindowLongPtrW(window, -21, Box::into_raw(Box::new(new)) as i64);
    ShowWindow(window, 5);
    SetForegroundWindow(window);
    SetTimer(window, BLINK, 530, 0);
    let mut message = [0; 6];
    while GetMessageW(&mut message, 0, 0, 0) > 0 {
        TranslateMessage(&message);
        DispatchMessageW(&message);
    }
    0
}

/// Geht jede Seite einmal durch. Geändert wird dabei nichts.
fn check() -> Result<(), String> {
    let mut state = State::new(0).ok_or("Der Speicher reicht nicht")?;
    let card = Rect::new(0, 0, CARD.0, CARD.1);
    for step in 0..STEPS.len() {
        state.step = step;
        state.render();
        let name = format!("{:?}", STEPS[step]);
        for (at, (area, what)) in state.hits.iter().enumerate() {
            if area.meet(&card) != *area || area.is_empty() {
                return Err(format!("{name}: {what:?} liegt nicht auf der Karte: {area:?}"));
            }
            if let Some(other) = state.hits[..at].iter().find(|other| !other.0.meet(area).is_empty()) {
                return Err(format!("{name}: {what:?} liegt auf {:?}", other.1));
            }
        }
        if !state.hits.iter().any(|hit| hit.1 == Do::Next) || state.hits.iter().any(|hit| hit.1 == Do::Back) != (1..5).contains(&step) {
            return Err(format!("{name}: Es fehlt ein Knopf oder einer ist zu viel"));
        }
    }
    // Verschiedene Kennwörter und unmögliche Namen kommen nicht durch.
    state.step = 1;
    state.fields[PASSWORD].set("eins");
    state.fields[AGAIN].set("zwei");
    if state.check().is_ok() {
        return Err("Zwei verschiedene Kennwörter gingen durch".into());
    }
    state.fields[AGAIN].set("eins");
    state.fields[USER].set("a:b");
    if state.check().is_ok() {
        return Err("Ein Doppelpunkt im Namen ging durch".into());
    }
    state.fields[USER].set("");
    if state.check().is_err() || state.answers().user != state.old.user || !state.answers().pin {
        return Err("Ohne Namen gilt nicht der bisherige".into());
    }
    state.step = 2;
    for (name, good) in [("Küche", false), ("1234", false), ("-a", false), ("Kueche-2", true)] {
        state.fields[COMPUTER].set(name);
        if state.check().is_ok() != good {
            return Err(format!("{name}: falsch geprüft"));
        }
    }
    for (pick, text, wanted) in [(Pick::Keyboard, "schweiz", "Schweiz"), (Pick::Zone, "tokio", "Tokio")] {
        state.towns = wallpaper::read_file(towns::FILE).and_then(|bytes| String::from_utf8(bytes).ok()).unwrap_or_default();
        state.pick = Some((pick, Vec::new()));
        state.fields[SEARCH].set(text);
        state.search();
        state.render();
        if !state.pick.as_ref().is_some_and(|pick| pick.1.iter().any(|hit| format!("{} {}", hit.0, hit.1).contains(wanted))) {
            return Err(format!("{text}: nicht gefunden"));
        }
    }
    let mut field = Field::new("abc", 5, false);
    field.key(0x25, false);
    field.letter('x');
    field.key(0x08, false);
    field.key(0x08, false);
    field.letter('y');
    field.letter('z');
    field.letter('q');
    field.letter('r');
    if field.string() != "ayzqc" {
        return Err(format!("Das Feld macht daraus {}", field.string()));
    }
    field.key(0x41, true);
    field.letter('n');
    if field.string() == "n" { Ok(()) } else { Err("Alles auswählen und tippen ersetzt nicht".into()) }
}
