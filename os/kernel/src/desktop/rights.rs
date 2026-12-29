// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Karte, auf der jemand etwas bestätigt, etwa Administratorrechte: mit einem Klick, der PIN oder dem Kennwort (`Way`). Der
//! Schreibtisch dahinter ist dunkel, und vor der Antwort geht nichts anderes.
//!
//! Dieselbe Karte nimmt auch eine neue PIN entgegen, zeigt ein angehaltenes Programm und stellt die Fragen der Firewall.
//!
//! Es ist kein Fenster: Programme sehen sie nicht, können nichts darüberlegen und nicht hineinklicken. Entschieden wird in
//! `crate::rights`, hier wird nur gezeigt, getippt und geklickt.
use super::{field::{Clip, Did, Place, Typed}, *};
use crate::accounts::{self, Person, Way};
use alloc::{borrow::Cow, boxed::Box, format};
use grafik::{mix, sign::{self, Stroke}, Canvas, Color, Font, BOLD, CONSOLE, NORMAL};
use netz::firewall::{DOMAIN, PRIVATE, PUBLIC};

mod package;
pub use package::{Package, Right};

const WIDTH: i32 = 500;
/// Bei KI-Agenten ist mehr zu lesen: Breite der Karte und Abstand bis zum Text in der Tabelle
const AGENT_WIDTH: i32 = 540;
const AGENT_LABEL: i32 = 121;
const BESIDE: i32 = 26;
const RADIUS: i32 = 16;
const BUTTON: i32 = 32;
const FIELD: i32 = 38;
/// Breite der linken Spalte in der Tabelle, und wie weit darin Text vom Rand weg ist
const LABEL: i32 = 106;
const INSET: i32 = 14;
const LINE: i32 = 20;
const SMALL: i32 = 13;
/// Bild des Administrators neben seinem Namen
const PORTRAIT: i32 = 24;
/// Wer gerade woandershin klicken oder tippen wollte, soll nicht aus Versehen etwas erlauben, das eben erst erschienen ist.
/// Zu frühes Klicken und Tippen lässt die Zeit neu beginnen, außer bei `Card::wished`.
const TOO_FAST: u64 = 800 * MILLISECOND;
const VEIL: (Color, u32) = (0x14121a, 115);
const WARN: Color = 0xa32626;
/// Diese Zeilen stehen in der Schrift der Konsole. Dort sieht man, wo ein Leerzeichen ist und ob l oder I.
const EXACT: [&str; 3] = ["Datei", "Befehl", "Auftrag"];

/// Was auf der Karte steht
#[derive(Default)]
pub struct Card {
    pub name: String,
    pub kind: Cow<'static, str>,
    /// Neben dem Namen
    pub sign: &'static [Stroke],
    pub question: Cow<'static, str>,
    pub about: Cow<'static, str>,
    /// Der Hersteller ist unbekannt. Steht als letzte Zeile in der Tabelle, und „Ja“ muss jemand eintippen.
    pub warning: Option<String>,
    /// Zeilenumbrüche im Text bleiben. Was von einem Programm kommt, muss vorher durch `plain`.
    pub rows: Vec<(&'static str, String)>,
    /// Unter dem Feld. Fehlt er, steht dort, was hinein soll.
    pub hint: &'static str,
    /// Erst Nein, dann Ja. Fehlen sie, heißen sie „Nicht erlauben“ und „Erlauben“.
    pub buttons: Option<[&'static str; 2]>,
    /// Statt sich auszuweisen, tippt hier jemand eine neue PIN.
    pub entry: bool,
    /// Was zuletzt im Feld stand, ging nicht.
    pub bad: bool,
    /// Eine Änderung, die gerade jemand in den Einstellungen gewählt hat. Mehr als diese eine erlaubt die Karte nicht.
    pub wished: bool,
    /// Statt einer Frage: Dieses Programm steht. Dann gelten oben nur `rows`.
    pub halted: Option<Halted>,
    /// Oder eine Frage der Firewall. Auch dann gelten oben nur `rows` und `wished`.
    pub network: Option<Choice>,
    /// Oder ein Paket zum Installieren. Dann gelten oben nur `name`, `rows`, `hint` und `buttons`.
    pub package: Option<Package>,
    /// Wer Ja sagt, wählt dazu, wie lange es gilt.
    pub lasts: Option<Lasting>,
    /// Die Tabelle zählt auf, was jemand bekommt: je Zeile ein Eintrag, und ist er zu lang, fehlt etwas aus seiner Mitte.
    pub lists: bool,
}
impl Card {
    /// Breite und Abstand bis zum Text in der Tabelle
    fn measures(&self) -> (i32, i32) {
        if self.lists || self.lasts.is_some() { (AGENT_WIDTH, AGENT_LABEL) } else { (WIDTH, LABEL) }
    }
    pub fn of_network(rows: Vec<(&'static str, String)>, wished: bool, network: Choice) -> Self {
        Card { rows, wished, network: Some(network), ..Card::default() }
    }
}
/// In welchen Netzen darf ein Programm das? Oder: Was für ein Netz ist das?
pub struct Choice {
    /// Die Nummer kennt `firewall`. 0 = es geht um die Art des Netzes
    pub number: u32,
    /// Vor dem Namen, der Name und danach. Ist er zu lang, fehlt etwas aus seiner Mitte.
    pub title: (&'static str, String, &'static str),
    pub text: String,
    pub hint: &'static str,
    /// Die angehakten Netze oder die gewählte Art
    pub nets: u8,
    /// An einem solchen hängt der Rechner gerade, 0 = an keinem
    pub here: u8,
}
impl Choice {
    fn is_place(&self) -> bool {
        self.number == 0
    }
    /// Welches Netz, wie es heißt und was damit gemeint ist
    fn lines(&self) -> &'static [(u8, &'static str, &'static str)] {
        if self.is_place() {
            &[(PRIVATE, "Privat", "Du kennst die anderen Geräte"), (PUBLIC, "Öffentlich", "Empfohlen, wenn du dir nicht sicher bist")]
        } else {
            &[(PRIVATE, "Privaten Netzwerken", "Zu Hause und bei Freunden"), (DOMAIN, "Domänen", "Das Netzwerk deiner Firma oder Schule"), (PUBLIC, "Öffentlichen Netzwerken", "Café, Hotel, Bahn")]
        }
    }
    /// Erst Nein, dann Ja
    fn buttons(&self) -> [&'static str; 2] {
        if self.is_place() { ["Trennen", "Weiter"] } else { ["Nicht erlauben", "Erlauben"] }
    }
}
/// Wie lange soll ein Ja gelten? Bis das Programm endet, oder für immer
pub struct Lasting {
    /// Die Nummer der Frage kennt, wer sie stellt.
    pub number: u32,
    pub always: bool,
}
const LASTS: [(bool, &str, &str); 2] = [(false, "Bis er beendet wird", "Beim nächsten Start fragt er wieder"), (true, "Immer", "Kommt auf die Liste seiner Ziele")];
pub struct Halted {
    pub title: String,
    pub text: String,
    /// Betroffene Dateien, und ob sie zu sehen sind
    pub files: Vec<String>,
    pub open: bool,
}
pub enum Answer {
    No,
    /// Bei einem angehaltenen Programm, der Firewall oder `Card::lasts`: Jemand hat den PC gesperrt, ohne zu antworten, oder die Frage hat sich erledigt.
    Later,
    /// Nur bei der Firewall: weggedrückt, diesmal also nicht
    Skip,
    /// In diesen Netzen, oder von dieser Art ist das Netz
    Nets(u8),
    /// Wer es womit bestätigt. `None`: ein Klick
    Yes(Option<(u32, Way, Box<Typed>)>),
    /// Nur bei `Card::lasts`: Ja, und ob für immer
    Lasts(bool),
    /// Nur bei `Card::entry`
    Typed(Box<Typed>),
}
static ANSWER: Mutex<Option<Answer>> = Mutex::new(None);
static ANSWERED: Event = Event::new(false);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Part {
    Nothing,
    /// Den nächsten Administrator nehmen, oder die betroffenen Dateien zeigen
    Other,
    /// Sich anders ausweisen
    Switch,
    /// Eins der Netze
    Net(u8),
    /// Wie lange das Ja gilt, `true` = immer
    Lasts(bool),
    Password,
    Word,
    No,
    Yes,
}
pub struct Ask {
    card: Card,
    /// Wer es bestätigen darf, einer davon ist gewählt. Leer: Ein Klick genügt.
    people: Vec<Person>,
    chosen: usize,
    /// Womit. `None`: Er hat kein Kennwort.
    way: Option<Way>,
    /// Es bestätigt der, der gerade am PC sitzt.
    own: bool,
    /// „Ja“ muss eingetippt werden.
    typing: bool,
    password: Box<Typed>,
    word: Box<Typed>,
    focus: Part,
    under: Part,
    /// Seit wann sie zu sehen ist. `None`: noch gar nicht, dann zählt auch keine Antwort.
    since: Option<u64>,
    problem: Option<&'static str>,
    waiting: bool,
}
impl Ask {
    fn has_password(&self) -> bool {
        self.card.entry || self.way.is_some()
    }
    fn choose(&mut self, at: usize) {
        self.chosen = at;
        self.way = self.people.get(at).and_then(|person| person.ways().next());
    }
    /// Was außer dem gewählten Weg noch geht. Mit einem dritten Weg wird daraus eine Reihe von Knöpfen.
    fn other_way(&self) -> Option<Way> {
        self.people.get(self.chosen)?.ways().find(|&way| Some(way) != self.way)
    }
    fn buttons(&self) -> [&'static str; 2] {
        self.card.buttons.unwrap_or(["Nicht erlauben", "Erlauben"])
    }
    fn hint(&self) -> &'static str {
        match self.way {
            _ if self.problem.is_some() => self.problem.unwrap_or_default(),
            _ if !self.card.hint.is_empty() => self.card.hint,
            Some(Way::Pin) if self.own => "Deine PIN. Das Programm bekommt sie nicht zu sehen.",
            Some(Way::Password) if self.own => "Dein Kennwort. Das Programm bekommt es nicht zu sehen.",
            _ => "",
        }
    }
    /// Lässt sich „Erlauben“ gerade drücken?
    fn is_ready(&self) -> bool {
        let word = self.word.get();
        let yes = word.len() == 2 && matches!(word[0], 'j' | 'J') && matches!(word[1], 'a' | 'A');
        !self.waiting && self.card.network.as_ref().is_none_or(|choice| choice.nets != 0) && (!self.typing || yes) && (!self.has_password() || !self.password.get().is_empty())
    }
    /// Kommt diese Antwort zu früh?
    fn is_early(&mut self) -> bool {
        let Some(since) = self.since else { return true };
        let early = time::now() < since + TOO_FAST;
        if early && !self.card.wished {
            self.since = Some(time::now());
        }
        early
    }
    /// Sie steht jetzt auf dem Bildschirm. Auf einem langsamen Rechner dauert das Zeichnen länger als `TOO_FAST`.
    pub fn mark_shown(&mut self) {
        self.since.get_or_insert_with(time::now);
    }
    /// Zeigt die Maus auf ein Feld, oder zieht sie darin?
    pub fn has_text_pointer(&self) -> bool {
        !self.waiting && matches!(self.under, Part::Password | Part::Word) || self.password.is_dragging() || self.word.is_dragging()
    }
    /// Das Feld und wo sein Text steht. `None`: kein Feld
    fn field(&mut self, part: Part, area: &Rect) -> Option<(&mut Typed, Place)> {
        match part {
            Part::Password => Some((&mut self.password, place(part, area))),
            Part::Word => Some((&mut self.word, place(part, area))),
            _ => None,
        }
    }
    fn first(&self) -> Part {
        match () {
            _ if self.typing && self.word.is_empty() => Part::Word,
            _ if self.has_password() => Part::Password,
            _ if self.typing => Part::Word,
            // „Öffentlich“ ist gewählt, damit ist „Weiter“ die vorsichtige Antwort.
            _ if self.card.network.as_ref().is_some_and(Choice::is_place) => Part::Yes,
            _ => Part::No,
        }
    }
}

fn place(part: Part, area: &Rect) -> Place {
    Place { room: Rect::new(area.left + 12, area.top, area.right - 12, area.bottom), size: TEXT_SIZE, dots: (part == Part::Password).then_some(14), font: &NORMAL }
}

/// Wie `wrap`, in kleiner Schrift
fn wrap_small(text: &str, width: i32) -> Vec<&str> {
    wrap_in(&NORMAL, SMALL, text, width)
}
pub fn wrap(text: &str, width: i32) -> Vec<&str> {
    wrap_in(&NORMAL, TEXT_SIZE, text, width)
}
/// Teilt an Leerzeichen in Zeilen. Ein zu langes Wort bekommt eine eigene und wird geteilt, wo es muss.
fn wrap_in<'a>(font: &Font, size: i32, text: &'a str, width: i32) -> Vec<&'a str> {
    let (mut lines, mut start, mut end) = (Vec::new(), 0, 0);
    for (at, _) in text.char_indices().filter(|&(_, c)| c == ' ').chain([(text.len(), ' ')]) {
        if end > start && font.width(&text[start..at], size) > width {
            lines.push(&text[start..end]);
            start = end + 1;
        }
        end = at;
    }
    lines.push(&text[start..]);
    lines.into_iter().flat_map(|line| pieces(font, size, line, width)).collect()
}
/// Teilt eine Zeile ohne passende Lücke, etwa einen langen Pfad. Es darf nichts am Rand verschwinden.
fn pieces<'a>(font: &Font, size: i32, mut line: &'a str, width: i32) -> Vec<&'a str> {
    let mut all = Vec::new();
    while font.width(line, size) > width {
        let fits = line.char_indices().skip(1).map(|(at, _)| at).take_while(|&at| font.width(&line[..at], size) <= width).last();
        let Some(at) = fits else { break };
        let (first, rest) = line.split_at(at);
        all.push(first);
        line = rest;
    }
    all.push(line);
    all
}
/// Schrift einer Zeile der Tabelle. Was die der Konsole nicht kennt, steht in der gewöhnlichen.
fn font_of(label: &str, text: &str) -> (&'static Font, i32) {
    if EXACT.contains(&label) && text.chars().all(|c| c == '\n' || CONSOLE.has(c)) { (&CONSOLE, SMALL) } else { (&NORMAL, TEXT_SIZE) }
}

/// Zeigt die Karte. `asker` ist das Programm, das fragt, und `people` darf es bestätigen.
pub fn open(asker: Option<&Program>, card: Card, people: Vec<Person>, typing: bool) -> Result<&'static Event, Status> {
    let user = accounts::current().id;
    with(|desktop| {
        // Vor dem Sperrbild fragt niemand, und auch niemand, dessen Benutzer gerade nicht hier sitzt.
        if desktop.lock.is_some() || asker.is_some_and(|asker| desktop.is_away(asker)) {
            return Err(Status::ACCESS_DENIED);
        }
        ANSWER.lock().take();
        ANSWERED.reset();
        desktop.close_start();
        desktop.leave_programs();
        let own = people.first().is_some_and(|person| person.id == user);
        let mut ask = Ask { typing: typing && card.warning.is_some(), card, people, chosen: 0, way: None, own, password: Typed::password(), word: Typed::new(), focus: Part::No, under: Part::Nothing,
            since: None, problem: None, waiting: false };
        ask.choose(0);
        ask.focus = ask.first();
        desktop.ask = Some(ask);
        desktop.under = Hit::Nothing;
        desktop.damage(desktop.all());
        Ok(&ANSWERED)
    }).unwrap_or(Err(Status::NOT_SUPPORTED))
}
/// Die Antwort passte, und an derselben Stelle geht es mit dieser Karte weiter. Hat inzwischen jemand gesperrt, gibt es sie nicht mehr.
pub fn go_on(card: Card) -> Result<(), Status> {
    with(|desktop| {
        let ask = desktop.ask.as_mut().filter(|ask| ask.waiting).ok_or(Status::CANCELLED)?;
        ANSWER.lock().take();
        ANSWERED.reset();
        (ask.card, ask.typing, ask.waiting, ask.problem, ask.way) = (card, false, false, None, None);
        ask.people.clear();
        ask.password.clear();
        ask.focus = ask.first();
        desktop.damage(desktop.bounds);
        Ok(())
    }).unwrap_or(Err(Status::NOT_SUPPORTED))
}
pub fn next_answer() -> Option<Answer> {
    ANSWER.lock().take()
}
/// Kennwort oder PIN stimmten nicht. `false`: Die Karte ist schon weg.
pub fn refuse(status: Status) -> bool {
    with(|desktop| {
        let Some(ask) = &mut desktop.ask else { return false };
        ask.waiting = false;
        ask.password.clear();
        ask.focus = Part::Password;
        let pin = ask.way == Some(Way::Pin);
        ask.problem = Some(match status {
            Status::WRONG_PASSWORD if pin => "Falsche PIN. Versuch es noch einmal.",
            Status::WRONG_PASSWORD => "Falsches Kennwort. Versuch es noch einmal.",
            Status::ACCOUNT_LOCKED_OUT => "Zu viele Versuche. Warte kurz und versuch es dann noch einmal.",
            // Seit die Karte da ist, wurde sie entfernt oder das Konto abgemeldet.
            Status::NO_SUCH_LOGON_SESSION if pin => "Die PIN geht gerade nicht. Nimm das Kennwort.",
            _ if pin => "Die PIN lässt sich gerade nicht prüfen.",
            _ => "Das Kennwort lässt sich gerade nicht prüfen.",
        });
        if pin && status == Status::NO_SUCH_LOGON_SESSION {
            let chosen = ask.chosen;
            ask.people.iter_mut().skip(chosen).take(1).for_each(|person| person.pin = None);
            ask.choose(chosen);
        }
        desktop.damage(desktop.bounds);
        true
    }).unwrap_or(false)
}
pub fn close() {
    with(Desktop::close_ask);
}
/// Diese Frage der Firewall hat sich erledigt.
pub fn withdraw(number: u32) {
    with(|desktop| if desktop.ask.as_ref().and_then(|ask| ask.card.network.as_ref()).is_some_and(|choice| choice.number == number) {
        desktop.answer_ask(Answer::Later);
    });
}

/// Diese Frage mit `Card::lasts` hat sich erledigt.
pub fn withdraw_target(number: u32) {
    with(|desktop| if desktop.ask.as_ref().and_then(|ask| ask.card.lasts.as_ref()).is_some_and(|lasting| lasting.number == number) {
        desktop.answer_ask(Answer::Later);
    });
}

/// Wo alles auf der Karte steht
struct Places<'a> {
    area: Rect,
    /// Oberkante der Frage
    question: i32,
    title: Vec<&'a str>,
    about: Vec<&'a str>,
    /// Rahmen der Tabelle
    frame: Option<Rect>,
    /// Oberkante, Bezeichnung, Zeilen
    rows: Vec<(i32, &'static str, Vec<&'a str>)>,
    /// Oberkanten der Zeilen über den Feldern
    person: Option<i32>,
    word: Option<i32>,
    /// Oberkante und Zeilen des kleinen Texts
    hint: Option<(i32, Vec<&'a str>)>,
    parts: Vec<(Part, Rect)>,
}
impl Desktop {
    fn ask_places<'a>(&self, ask: &'a Ask) -> Places<'a> {
        if let Some(halted) = &ask.card.halted {
            return self.halted_places(&ask.card, halted);
        }
        if let Some(choice) = &ask.card.network {
            return self.choice_places(&ask.card, choice);
        }
        if let Some(package) = &ask.card.package {
            return self.package_places(&ask.card, package);
        }
        let (width, label_width) = ask.card.measures();
        let inner = width - 2 * BESIDE;
        // Erst ab 0, dann an ihren Platz
        let left = (self.bounds.right - width) / 2;
        let mut y = 24 + 36 + 14;
        let question = y;
        let title = wrap_in(&BOLD, 20, &ask.card.question, inner);
        y += 26 * title.len() as i32 + 4;
        let about = if ask.card.about.is_empty() { Vec::new() } else { wrap(&ask.card.about, inner) };
        y += LINE * about.len() as i32 + 12;
        let table = y;
        let warning = ask.card.warning.as_ref().map(|text| ("Warnung", text));
        let rows: Vec<_> = ask.card.rows.iter().map(|(label, text)| (*label, text)).chain(warning).map(|(label, text)| {
            let (font, size) = font_of(label, text);
            let lines: Vec<_> = if ask.card.lists { text.split('\n').collect() } else if label == "Datei" { alloc::vec![&**text] } else { text.split('\n').flat_map(|text| wrap_in(font, size, text, inner - INSET - label_width)).collect() };
            let top = y;
            y += 22 + LINE * lines.len() as i32;
            (top, label, lines)
        }).collect();
        let frame = (!rows.is_empty()).then(|| Rect::new(left + BESIDE, table, left + width - BESIDE, y));
        y += if frame.is_some() { 16 } else { 4 };
        let mut parts = Vec::new();
        if ask.card.lasts.is_some() {
            // Darüber steht „Erlauben“.
            y += LINE + 8;
            for (always, ..) in LASTS {
                parts.push((Part::Lasts(always), Rect::sized(left + BESIDE, y, inner, NET_ROW)));
                y += NET_ROW;
            }
            y += 16;
        }
        let mut field = |part: Part, y: &mut i32| {
            parts.push((part, Rect::sized(left + BESIDE, *y, inner, FIELD)));
            *y += FIELD;
        };
        let word = ask.typing.then(|| {
            let top = y;
            y = top + LINE + 8;
            field(Part::Word, &mut y);
            y += 16;
            top
        });
        let person = (!ask.people.is_empty() && !ask.own).then(|| {
            let top = y + 2;
            y = top + LINE + 10;
            top
        });
        if ask.has_password() {
            field(Part::Password, &mut y);
            y += 16;
        }
        let hint = Some(ask.hint()).filter(|hint| !hint.is_empty()).map(|hint| {
            let (top, lines) = (y - 4, wrap_small(hint, inner - 4));
            y = top + HINT_LINE * lines.len() as i32 + 14;
            (top, lines)
        });
        if let Some(top) = person.filter(|_| ask.people.len() > 1) {
            let other = NORMAL.width("Anderes Konto", TEXT_SIZE);
            parts.push((Part::Other, Rect::sized(left + width - BESIDE - other - 8, top - 4, other + 16, LINE + 8)));
        }
        y += 4;
        let mut right = left + width - BESIDE;
        let [no, yes] = ask.buttons();
        for (part, text) in [(Part::Yes, yes), (Part::No, no)].into_iter().chain(ask.other_way().map(|way| (Part::Switch, instead(way)))) {
            let wide = NORMAL.width(text, TEXT_SIZE) + 30;
            parts.push((part, Rect::sized(right - wide, y, wide, BUTTON)));
            right -= wide + 10;
        }
        y += BUTTON + 24;
        let top = ((self.bounds.bottom - y) / 2).max(0);
        let rows = rows.into_iter().map(|row| (row.0 + top, row.1, row.2)).collect();
        parts.iter_mut().for_each(|part| part.1 = part.1.moved(0, top));
        Places { area: Rect::sized(left, top, width, y), question: question + top, title, about, frame: frame.map(|frame| frame.moved(0, top)), rows, person: person.map(|y| y + top),
            word: word.map(|y| y + top), hint: hint.map(|(y, lines)| (y + top, lines)), parts }
    }
    fn damage_ask(&mut self) {
        let Some(ask) = &self.ask else { return };
        let area = self.ask_places(ask).area;
        self.damage(area.grown(SHADOW));
    }
    /// Die Karte ist weg, Programme bekommen wieder, was der Benutzer tut.
    fn close_ask(&mut self) {
        if self.ask.take().is_none() {
            return;
        }
        // Das Loslassen gehört noch zum Klick auf die Karte.
        if self.buttons != 0 {
            self.drag = Some(Drag::Ignore);
        }
        self.windows_key = None;
        self.send(self.active, EVENT_ACTIVE, 1, 0);
        self.damage(self.all());
        self.look();
    }
    /// Nein, zum Beispiel weil jemand den PC sperrt
    pub fn deny(&mut self) {
        if self.ask.as_ref().is_some_and(|ask| !ask.waiting) {
            return self.answer_ask(if self.ask.as_ref().is_some_and(|ask| ask.card.halted.is_some() || ask.card.network.is_some() || ask.card.lasts.is_some()) { Answer::Later } else { Answer::No });
        }
        self.close_ask();
    }
    fn answer_ask(&mut self, answer: Answer) {
        *ANSWER.lock() = Some(answer);
        ANSWERED.signal();
        self.close_ask();
    }

    pub fn ask_mouse(&mut self, buttons: u8) {
        let pressed = buttons & !self.buttons & 1 != 0;
        self.buttons = buttons;
        let Some(ask) = &self.ask else { return };
        let x = self.pointer.0;
        let (parts, shift) = (self.ask_places(ask).parts, self.has_shift());
        let part = self.point_ask();
        if pressed {
            self.press_ask(part);
        }
        for (field, area) in parts {
            let Some((typed, place)) = self.ask.as_mut().and_then(|ask| ask.field(field, &area)) else { continue };
            if pressed && field == part {
                typed.press(x, &place, shift);
            } else if buttons & 1 == 0 {
                typed.release();
                continue;
            } else if !typed.drag(x, &place) {
                continue;
            }
            self.damage_ask();
        }
    }
    /// Sieht nach, worauf die Maus zeigt.
    fn point_ask(&mut self) -> Part {
        let Some(ask) = &self.ask else { return Part::Nothing };
        let (x, y) = self.pointer;
        let part = self.ask_places(ask).parts.into_iter().find(|(_, area)| area.contains(x, y)).map_or(Part::Nothing, |found| found.0);
        if let Some(ask) = self.ask.as_mut().filter(|ask| ask.under != part) {
            ask.under = part;
            self.damage_ask();
            self.damage(grafik::pointer_area(self.pointer));
        }
        part
    }
    fn press_ask(&mut self, part: Part) {
        self.damage_ask();
        let Some(ask) = &mut self.ask else { return };
        if ask.waiting {
            return;
        }
        if ask.card.network.is_some() {
            return self.press_choice(part);
        }
        match part {
            Part::Nothing | Part::Net(_) => {}
            Part::Password | Part::Word => ask.focus = part,
            Part::Other if ask.card.halted.is_some() => {
                ask.card.halted.iter_mut().for_each(|halted| halted.open = !halted.open);
                ask.focus = Part::Other;
            }
            Part::Lasts(always) => if !ask.is_early() {
                ask.card.lasts.iter_mut().for_each(|lasting| lasting.always = always);
                ask.focus = part;
            }
            // Auch beenden soll niemand aus Versehen etwas, und ein Nein mit `lasts` bleibt eine Weile stehen.
            Part::No if ask.card.halted.is_some() || ask.card.lasts.is_some() => {
                if !ask.is_early() {
                    return self.answer_ask(Answer::No);
                }
            }
            Part::Switch => {
                ask.way = ask.other_way().or(ask.way);
                ask.password.clear();
                ask.problem = None;
                ask.focus = Part::Password;
            }
            Part::Other => {
                ask.choose((ask.chosen + 1) % ask.people.len().max(1));
                ask.password.clear();
                ask.problem = None;
                ask.focus = ask.first();
            }
            Part::No => return self.deny(),
            Part::Yes if ask.is_early() => {}
            Part::Yes if !ask.is_ready() => ask.focus = ask.first(),
            Part::Yes => {
                let typed = ask.password.copy();
                ask.password.clear();
                let answer = if ask.card.entry { Answer::Typed(typed) } else if let Some(lasting) = &ask.card.lasts { Answer::Lasts(lasting.always) } else { Answer::Yes(ask.people.get(ask.chosen).map(|person| (person.id, ask.way.unwrap_or(Way::Password), typed))) };
                let checks = !matches!(answer, Answer::Yes(None) | Answer::Lasts(_));
                (ask.waiting, ask.problem) = (checks, None);
                *ANSWER.lock() = Some(answer);
                ANSWERED.signal();
                if !checks {
                    self.close_ask();
                }
            }
        }
        // Mit und ohne Fehlermeldung ist sie verschieden hoch.
        self.damage(self.bounds);
    }
    pub fn ask_key(&mut self, key: Key, keyboard: &Keyboard) {
        if matches!(key.code, 0x5b | 0x5c) {
            self.windows_key = key.down.then_some(false);
            return;
        }
        let held = self.windows_key.is_some();
        let (word, bit) = (usize::from(key.code) / 64, 1u64 << (key.code % 64));
        let repeated = self.held[word] & bit != 0;
        if key.down { self.held[word] |= bit } else { self.held[word] &= !bit }
        let Some(ask) = &mut self.ask else { return };
        if !key.down || matches!(key.code, 0x10..=0x12 | 0x14 | 0xa0..=0xa5) {
            return;
        }
        if held {
            // Windows+L sperrt auch jetzt, und dann lautet die Antwort nein.
            if self.shortcut_of(&key, keyboard) == Some(Act::Lock) && !repeated {
                self.deny();
                self.lock(true);
                self.windows_key = Some(false);
            }
            return;
        }
        // Wer noch mitten im Tippen war, hat damit nichts gemeint.
        if ask.is_early() {
            return;
        }
        if ask.waiting {
            return;
        }
        let focus = ask.focus;
        match key.code {
            0x1b if ask.card.halted.is_some() => return,
            0x1b if ask.card.network.is_some() && !repeated => return self.answer_ask(Answer::Skip),
            0x1b if ask.card.lasts.is_some() && !repeated => return self.answer_ask(Answer::No),
            0x1b if !repeated => return self.deny(),
            0x09 => {
                let mut order = Vec::new();
                order.extend(ask.typing.then_some(Part::Word));
                order.extend((ask.people.len() > 1 || ask.card.halted.as_ref().is_some_and(|halted| !halted.files.is_empty())).then_some(Part::Other));
                order.extend(ask.card.network.iter().flat_map(|choice| choice.lines()).map(|line| Part::Net(line.0)));
                order.extend(ask.card.lasts.iter().flat_map(|_| LASTS).map(|line| Part::Lasts(line.0)));
                order.extend(ask.has_password().then_some(Part::Password));
                order.extend(ask.other_way().map(|_| Part::Switch));
                order.push(Part::No);
                order.extend(ask.is_ready().then_some(Part::Yes));
                let at = order.iter().position(|&part| part == focus).unwrap_or(0);
                let step = if keyboard.shift.contains(&true) { order.len() - 1 } else { 1 };
                ask.focus = order[(at + step) % order.len()];
            }
            0x25 | 0x27 if matches!(focus, Part::No | Part::Yes) => ask.focus = if focus == Part::No && ask.is_ready() { Part::Yes } else { Part::No },
            0x0d if repeated => return,
            0x0d => match focus {
                Part::Word if ask.has_password() && ask.password.is_empty() => ask.focus = Part::Password,
                Part::Password | Part::Word => return self.press_ask(Part::Yes),
                part => return self.press_ask(part),
            },
            _ => {
                let did = match focus {
                    Part::Password => ask.password.key(&key, keyboard, Clip::User),
                    // Das soll jemand selbst tippen.
                    Part::Word => ask.word.key(&key, keyboard, Clip::Nothing),
                    _ if key.c == Some(' ') && !keyboard.alt && !repeated => return self.press_ask(focus),
                    _ => return,
                };
                if did == Did::Nothing {
                    return;
                }
            }
        }
        self.damage_ask();
    }
    /// Dreht das Zeichen, solange ein Kennwort geprüft wird.
    pub fn animate_ask(&mut self) -> Option<u64> {
        // Auch ohne dass die Maus sich bewegt, liegt jetzt vielleicht ein Feld unter ihr.
        self.point_ask();
        if !self.ask.as_ref()?.waiting {
            return None;
        }
        self.damage_ask();
        Some(time::now() + SECOND / 30)
    }

    pub fn ask_into(&self, canvas: &mut Canvas, cache: &mut TextCache) {
        let Some(ask) = &self.ask else { return };
        canvas.rows(&self.all(), |_, _, row| row.iter_mut().for_each(|pixel| *pixel = mix(*pixel, VEIL.0, VEIL.1)));
        let places = self.ask_places(ask);
        let (area, accent) = (places.area, grafik::accent(self.tint));
        if area.grown(SHADOW).meet(&canvas.visible()).is_empty() {
            return;
        }
        let radius = if ask.card.halted.is_some() || ask.card.network.is_some() || ask.card.package.is_some() { WINDOW_RADIUS } else { RADIUS };
        paint::shadow(canvas, area, radius, 72);
        canvas.field(&area, radius, BORDER, SURFACE);
        if let Some(halted) = &ask.card.halted {
            return halted_into(canvas, cache, ask, halted, &places, accent);
        }
        if let Some(choice) = &ask.card.network {
            return choice_into(canvas, cache, ask, choice, &places, accent);
        }
        if let Some(package) = &ask.card.package {
            return package::into(canvas, cache, ask, package, &places, accent);
        }
        let (width, label_width) = ask.card.measures();
        let (left, inner) = (area.left + BESIDE, width - 2 * BESIDE);

        let tile = Rect::sized(left, area.top + 24, 36, 36);
        canvas.rounded(&tile, 10, ELEVATED);
        sign::drawn(canvas, ask.card.sign, tile.left + 8, tile.top + 8, 20, INK, 16);
        let room = inner - 48;
        let name = notice::shorten(&notice::plain(&ask.card.name), room, |text| BOLD.width(text, TEXT_SIZE));
        canvas.text(cache, &BOLD, TEXT_SIZE, tile.right + 12, tile.top - 1, &name, INK);
        let kind = notice::shorten(&notice::plain(&ask.card.kind), room, |text| NORMAL.width(text, SMALL));
        canvas.text(cache, &NORMAL, SMALL, tile.right + 12, tile.top + 19, &kind, MUTED);

        for (i, line) in places.title.iter().enumerate() {
            canvas.text(cache, &BOLD, 20, left, places.question + 26 * i as i32, line, INK);
        }
        for (i, line) in places.about.iter().enumerate() {
            canvas.text(cache, &NORMAL, TEXT_SIZE, left, places.question + 26 * places.title.len() as i32 + 4 + LINE * i as i32, line, MUTED);
        }
        if let Some(frame) = &places.frame {
            canvas.field(frame, 10, HAIRLINE, SURFACE);
        }
        for (at, (top, label, lines)) in places.rows.iter().enumerate() {
            if at > 0 {
                canvas.fill(&Rect::sized(left + INSET, *top, inner - 2 * INSET, 1), HAIRLINE);
            }
            let ink = if *label == "Warnung" { WARN } else { INK };
            // Neben einer Aufzählung steht die Bezeichnung in der Mitte.
            let beside = if ask.card.lists { LINE * (lines.len() as i32 - 1) / 2 } else { 0 };
            canvas.text(cache, &NORMAL, TEXT_SIZE, left + INSET, top + 11 + beside, label, MUTED);
            let (font, size) = if ask.card.lists { (&NORMAL, TEXT_SIZE) } else { font_of(label, &lines.concat()) };
            for (i, line) in lines.iter().enumerate() {
                // Name und Ort kommen vom Programm. Nichts davon darf anders aussehen, als es ist.
                let line = notice::shorten(&notice::plain(line), inner - INSET - label_width, |text| font.width(text, size));
                let y = top + 11 + LINE * i as i32 + (NORMAL.line(TEXT_SIZE) - font.line(size)) / 2;
                canvas.text(cache, font, size, left + label_width, y, &line, ink);
            }
        }
        if let (Some(top), Some(Person { id, name, .. })) = (places.person, ask.people.get(ask.chosen)) {
            super::lock::face(canvas, cache, (left, top - 2), PORTRAIT, (*id, name), true, true);
            let text = match ask.way {
                Some(Way::Pin) => format!("PIN von {name} (Administrator)"),
                Some(Way::Password) => format!("Kennwort von {name} (Administrator)"),
                None => format!("Du bestätigst als {name} (Administrator)"),
            };
            canvas.text_within(cache, &NORMAL, TEXT_SIZE, left + PORTRAIT + 8, top, inner - PORTRAIT - 8 - if ask.people.len() > 1 { 120 } else { 0 }, &text, INK);
        }
        if let Some(top) = places.word {
            let x = canvas.text(cache, &NORMAL, TEXT_SIZE, left, top, "Tippe ", INK);
            let x = canvas.text(cache, &BOLD, TEXT_SIZE, x, top, "Ja", INK);
            canvas.text(cache, &NORMAL, TEXT_SIZE, x, top, " ein, wenn du dem Programm vertraust", INK);
        }
        if let Some((top, lines)) = &places.hint {
            for (i, line) in lines.iter().enumerate() {
                canvas.text(cache, &NORMAL, SMALL, left + 2, top + HINT_LINE * i as i32, line, if ask.problem.is_some() { DANGER } else { MUTED });
            }
        }
        if let Some(frame) = frame_of(&places.parts) {
            canvas.text(cache, &BOLD, TEXT_SIZE, left + 2, frame.top - LINE - 8, "Erlauben", INK);
            canvas.field(&frame, 10, BORDER, SURFACE);
        }
        if ask.waiting {
            let button = places.parts.iter().find(|part| part.0 == Part::No).map_or(area.bottom, |part| part.1.top);
            grafik::loading(canvas, left, button + 4, 24, INK, time::now() / MILLISECOND);
        }
        for (part, place) in &places.parts {
            let (focus, under) = (ask.focus == *part && !ask.waiting, ask.under == *part && !ask.waiting);
            match part {
                Part::Password | Part::Word => {
                    let color = if *part == Part::Password && (ask.problem.is_some() || ask.card.bad) { DANGER } else if focus { accent } else { CONTROL };
                    let line = if focus || color == DANGER { 2 } else { 1 };
                    canvas.rounded(place, CONTROL_RADIUS, color);
                    canvas.rounded(&place.grown(-line), CONTROL_RADIUS - line, SURFACE);
                    let typed = if *part == Part::Password { &ask.password } else { &ask.word };
                    let caret = typed.draw(canvas, cache, &self::place(*part, place), focus, accent, INK);
                    if focus {
                        canvas.fill(&Rect::sized(caret + 1, place.top + 9, 1, FIELD - 18), INK);
                    }
                }
                Part::Other => {
                    if focus || under {
                        canvas.rounded(place, 6, ELEVATED);
                    }
                    canvas.text(cache, &NORMAL, TEXT_SIZE, place.left + 8, place.top + 4, "Anderes Konto", MUTED);
                }
                Part::Switch | Part::No | Part::Yes => {
                    let [no, yes] = ask.buttons();
                    let (text, main) = match part {
                        Part::Yes => (yes, true),
                        Part::No => (no, false),
                        _ => (ask.other_way().map_or("", instead), false),
                    };
                    let ready = *part != Part::Yes || ask.is_ready();
                    button_into(canvas, cache, place, text, (main, ready, focus, under), accent);
                }
                Part::Lasts(always) => {
                    let on = ask.card.lasts.as_ref().is_some_and(|lasting| lasting.always == *always);
                    let (_, name, about) = LASTS[usize::from(*always)];
                    pick_into(canvas, cache, place, (name, about), (on, true, focus || under, !always), accent);
                }
                Part::Nothing | Part::Net(_) => {}
            }
        }
    }
}

fn instead(way: Way) -> &'static str {
    match way {
        Way::Pin => "Stattdessen PIN",
        Way::Password => "Stattdessen Kennwort",
    }
}
/// Der Rahmen um alles, was sich auswählen lässt
fn frame_of(parts: &[(Part, Rect)]) -> Option<Rect> {
    parts.iter().filter(|part| matches!(part.0, Part::Net(_) | Part::Lasts(_))).map(|part| part.1).reduce(|all, one| all.join(&one))
}
/// Eine Zeile zum Auswählen mit Name und Erklärung: gewählt, rund (es gilt immer genau eine), hervorgehoben, die erste
fn pick_into(canvas: &mut Canvas, cache: &mut TextCache, place: &Rect, (name, about): (&str, &str), (on, round, lit, first): (bool, bool, bool, bool), accent: Color) {
    if lit {
        canvas.rounded(&place.grown(-4), CONTROL_RADIUS, ELEVATED);
    }
    if !first {
        canvas.fill(&Rect::new(place.left + 14, place.top, place.right - 14, place.top + 1), HAIRLINE);
    }
    let tick = Rect::sized(place.left + 14, place.top + (NET_ROW - TICK) / 2, TICK, TICK);
    let radius = if round { TICK / 2 } else { 6 };
    canvas.rounded(&tick, radius, if on { accent } else { CONTROL });
    if round {
        canvas.rounded(&tick.grown(if on { -6 } else { -2 }), radius - if on { 6 } else { 2 }, SURFACE);
    } else if on {
        sign::drawn(canvas, sign::CHECK, tick.left + 3, tick.top + 3, 14, ON_ACCENT, 20);
    } else {
        canvas.rounded(&tick.grown(-2), radius - 2, SURFACE);
    }
    let x = tick.right + 14;
    canvas.text(cache, &NORMAL, TEXT_SIZE, x, place.top + 9, name, INK);
    canvas.text(cache, &NORMAL, SMALL, x, place.top + 29, about, MUTED);
}
/// Hauptknopf, geht gerade, hat den Rahmen, unter der Maus
fn button_into(canvas: &mut Canvas, cache: &mut TextCache, place: &Rect, text: &str, (main, ready, focus, under): (bool, bool, bool, bool), accent: Color) {
    if focus {
        canvas.rounded(&place.grown(4), CONTROL_RADIUS + 4, accent);
        canvas.rounded(&place.grown(2), CONTROL_RADIUS + 2, SURFACE);
    }
    let ink = if main {
        canvas.rounded(place, CONTROL_RADIUS, if !ready { ELEVATED } else if under { mix(accent, INK, 96) } else { accent });
        if ready { ON_ACCENT } else { FAINT }
    } else {
        canvas.field(place, CONTROL_RADIUS, BORDER, if under { ELEVATED } else { SURFACE });
        INK
    };
    let x = place.left + (place.width() - NORMAL.width(text, TEXT_SIZE)) / 2;
    canvas.text(cache, &NORMAL, TEXT_SIZE, x, place.top + (BUTTON - NORMAL.line(TEXT_SIZE)) / 2, text, ink);
}

const HALTED: i32 = 480;
/// Zeile der Liste, und so viele Dateien sind höchstens zu sehen
const HALTED_ROW: i32 = 44;
const MOST_FILES: usize = 6;
const FILE_LINE: i32 = 19;
impl Desktop {
    /// `about` ist der Text neben dem Zeichen, `frame` der Rahmen der Liste, `rows` haben nur ihre Oberkante.
    fn halted_places<'a>(&self, card: &'a Card, halted: &'a Halted) -> Places<'a> {
        let left = (self.bounds.right - HALTED) / 2;
        let about = wrap(&halted.text, HALTED - 48 - 50);
        let list = 22 + 30 + LINE * about.len() as i32 + 14;
        let rows: Vec<_> = card.rows.iter().enumerate().map(|(at, (label, text))| (list + HALTED_ROW * at as i32, *label, alloc::vec![&**text])).collect();
        let mut y = list + HALTED_ROW * rows.len() as i32;
        let mut parts = Vec::new();
        if !halted.files.is_empty() {
            parts.push((Part::Other, Rect::sized(left + 24, y, HALTED - 48, HALTED_ROW)));
            y += HALTED_ROW;
            if halted.open {
                y += FILE_LINE * halted.files.len().min(MOST_FILES + 1) as i32 + 12;
            }
        }
        let frame = Rect::new(left + 24, list, left + HALTED - 24, y);
        y += 18;
        let mut right = left + HALTED - 24;
        for (part, text) in [(Part::No, "Beenden"), (Part::Yes, "Weiterlaufen lassen")] {
            let width = NORMAL.width(text, TEXT_SIZE) + 30;
            parts.push((part, Rect::sized(right - width, y, width, BUTTON)));
            right -= width + 10;
        }
        y += BUTTON + 22;
        let top = (self.bounds.bottom * 2 / 5 - y / 2).min(self.bounds.bottom - y - 8).max(0);
        parts.iter_mut().for_each(|part| part.1 = part.1.moved(0, top));
        Places { area: Rect::sized(left, top, HALTED, y), question: top + 22, about, title: Vec::new(), frame: Some(frame.moved(0, top)), rows: rows.into_iter().map(|row| (row.0 + top, row.1, row.2)).collect(),
            person: None, word: None, hint: None, parts }
    }
}
fn halted_into(canvas: &mut Canvas, cache: &mut TextCache, ask: &Ask, halted: &Halted, places: &Places, accent: Color) {
    let (left, right) = (places.area.left + 24, places.area.right - 24);
    let sign = Rect::sized(left, places.question, 36, 36);
    canvas.rounded(&sign, 10, DANGER);
    [14, 20].iter().for_each(|x| canvas.fill(&Rect::sized(sign.left + x, sign.top + 11, 2, 14), ON_ACCENT));
    let text = sign.right + 14;
    let title = notice::shorten(&notice::plain(&halted.title), right - text, |text| BOLD.width(text, 18));
    canvas.text(cache, &BOLD, 18, text, places.question, &title, INK);
    for (i, line) in places.about.iter().enumerate() {
        canvas.text(cache, &NORMAL, TEXT_SIZE, text, places.question + 30 + LINE * i as i32, line, MUTED);
    }
    if let Some(frame) = &places.frame {
        canvas.field(frame, 10, BORDER, SURFACE);
    }
    let row = |canvas: &mut Canvas, cache: &mut TextCache, top: i32, label: &str, value: &str, first: bool, room: i32| {
        if !first {
            canvas.fill(&Rect::new(left + 14, top, right - 14, top + 1), HAIRLINE);
        }
        let y = top + (HALTED_ROW - NORMAL.line(TEXT_SIZE)) / 2;
        let end = canvas.text(cache, &NORMAL, TEXT_SIZE, left + 14, y, label, INK);
        let value = notice::shorten(&notice::plain(value), right - 14 - room - end - 20, |text| NORMAL.width(text, TEXT_SIZE));
        canvas.text(cache, &NORMAL, TEXT_SIZE, right - 14 - room - NORMAL.width(&value, TEXT_SIZE), y, &value, MUTED);
    };
    for (at, (top, label, lines)) in places.rows.iter().enumerate() {
        row(canvas, cache, *top, label, lines.first().copied().unwrap_or(""), at == 0, 0);
    }
    for (part, place) in &places.parts {
        let (focus, under) = (ask.focus == *part, ask.under == *part);
        if *part == Part::Other {
            if focus || under {
                canvas.rounded(&place.grown(-4), CONTROL_RADIUS, ELEVATED);
            }
            row(canvas, cache, place.top, "Betroffene Dateien", &format!("{}", halted.files.len()), places.rows.is_empty() || focus || under, 22);
            let (x, y) = (right - 14 - 6, place.top + HALTED_ROW / 2);
            let sign = if halted.open { &DOWN } else { grafik::sign::FORWARD };
            grafik::sign::drawn(canvas, sign, x - 8, y - 8, 16, MUTED, 18);
            if halted.open {
                for (i, path) in halted.files.iter().take(MOST_FILES + 1).enumerate() {
                    let more = halted.files.len() - i;
                    let text = if i == MOST_FILES && more > 1 { format!("und {more} weitere") } else { notice::plain(path) };
                    let text = notice::shorten(&text, right - left - 28, |text| NORMAL.width(text, SMALL));
                    canvas.text(cache, &NORMAL, SMALL, left + 14, place.bottom + FILE_LINE * i as i32, &text, MUTED);
                }
            }
            continue;
        }
        let ends = *part == Part::No;
        button_into(canvas, cache, place, if ends { "Beenden" } else { "Weiterlaufen lassen" }, (ends, true, focus, under), accent);
    }
}
const DOWN: [Stroke; 1] = [Stroke::Line(&[(55, 80), (100, 125), (145, 80)])];

const CHOICE: i32 = 500;
/// Zeile mit Hersteller oder Datei, Zeile mit einem Netz
const CHOICE_ROW: i32 = 46;
const NET_ROW: i32 = 56;
const TICK: i32 = 20;
const HINT_LINE: i32 = 18;
/// Fenster eines Programms
pub const WINDOW: &[Stroke] = &[Stroke::Line(&[(26, 38), (174, 38), (174, 162), (26, 162), (26, 38)]), Stroke::Line(&[(26, 70), (174, 70)]), Stroke::Line(&[(84, 94), (122, 116), (84, 138), (84, 94)])];
/// Funkwellen
const WAVES: [Stroke; 4] = [Stroke::Dot((100, 150), 12), Stroke::Arc((100, 150), 40, 315, 90), Stroke::Arc((100, 150), 72, 315, 90), Stroke::Arc((100, 150), 104, 315, 90)];
impl Desktop {
    /// `about` ist der Text neben dem Zeichen, `frame` der Rahmen um `rows`. Die Netze stehen in `parts`.
    fn choice_places<'a>(&self, card: &'a Card, choice: &'a Choice) -> Places<'a> {
        let (left, inner) = ((self.bounds.right - CHOICE) / 2, CHOICE - 48);
        let about = wrap(&choice.text, inner - 50);
        let mut y = 22 + 30 + LINE * about.len() as i32 + 14;
        let rows: Vec<_> = card.rows.iter().enumerate().map(|(at, (label, text))| (y + CHOICE_ROW * at as i32, *label, alloc::vec![&**text])).collect();
        let frame = (!rows.is_empty()).then(|| Rect::sized(left + 24, y, inner, CHOICE_ROW * rows.len() as i32));
        if let Some(frame) = &frame {
            // Dazwischen steht „Erlauben in“.
            y = frame.bottom + 16 + LINE + 8;
        }
        let mut parts = Vec::new();
        for (net, ..) in choice.lines() {
            parts.push((Part::Net(*net), Rect::sized(left + 24, y, inner, NET_ROW)));
            y += NET_ROW;
        }
        y += 12;
        let hint = (y, wrap_small(choice.hint, inner - 4));
        y += HINT_LINE * hint.1.len() as i32 + 18;
        let mut right = left + CHOICE - 24;
        let [no, yes] = choice.buttons();
        for (part, text) in [(Part::Yes, yes), (Part::No, no)] {
            let width = NORMAL.width(text, TEXT_SIZE) + 30;
            parts.push((part, Rect::sized(right - width, y, width, BUTTON)));
            right -= width + 10;
        }
        y += BUTTON + 22;
        let top = ((self.bounds.bottom - y) / 2).max(0);
        parts.iter_mut().for_each(|part| part.1 = part.1.moved(0, top));
        Places { area: Rect::sized(left, top, CHOICE, y), question: top + 22, about, title: Vec::new(), frame: frame.map(|frame| frame.moved(0, top)),
            rows: rows.into_iter().map(|row| (row.0 + top, row.1, row.2)).collect(), person: None, word: None, hint: Some((hint.0 + top, hint.1)), parts }
    }
    fn press_choice(&mut self, part: Part) {
        let Some(ask) = &mut self.ask else { return };
        // Auch ein Nein bleibt stehen, bis sich das Programm ändert. Deshalb zählt hier kein Klick zu früh.
        if part == Part::Nothing || ask.is_early() {
            return;
        }
        let ready = ask.is_ready();
        let Some(choice) = &mut ask.card.network else { return };
        match part {
            Part::Net(net) => {
                choice.nets = if choice.is_place() { net } else { choice.nets ^ net };
                ask.focus = part;
            }
            Part::No => return self.answer_ask(Answer::No),
            Part::Yes if ready => {
                let nets = choice.nets;
                return self.answer_ask(Answer::Nets(nets));
            }
            _ => {}
        }
        self.damage_ask();
    }
}
fn choice_into(canvas: &mut Canvas, cache: &mut TextCache, ask: &Ask, choice: &Choice, places: &Places, accent: Color) {
    let (left, right) = (places.area.left + 24, places.area.right - 24);
    let tile = Rect::sized(left, places.question, 36, 36);
    canvas.rounded(&tile, 10, ELEVATED);
    let (strokes, ink): (&[Stroke], Color) = if choice.is_place() { (&WAVES, INK) } else { (WINDOW, MUTED) };
    sign::drawn(canvas, strokes, tile.left + 7, tile.top + 7, 22, ink, 16);
    let text = tile.right + 14;
    // Der Name kommt vom Programm oder vom Router. Er darf die Frage nicht aus der Karte schieben und nicht anders aussehen, als er ist.
    let (before, name, after) = &choice.title;
    let width = |text: &str| BOLD.width(text, 18);
    let title = format!("{before}{}{after}", notice::shorten(&notice::plain(name), right - text - width(before) - width(after), width));
    canvas.text(cache, &BOLD, 18, text, places.question, &title, INK);
    for (i, line) in places.about.iter().enumerate() {
        canvas.text(cache, &NORMAL, TEXT_SIZE, text, places.question + 30 + LINE * i as i32, line, MUTED);
    }
    let middle = |top: i32, height: i32, font: &grafik::Font, size: i32| top + (height - font.line(size)) / 2;
    if let Some(frame) = &places.frame {
        canvas.field(frame, 10, BORDER, SURFACE);
        canvas.text(cache, &BOLD, TEXT_SIZE, left + 2, frame.bottom + 16, "Erlauben in", INK);
    }
    for (at, (top, label, lines)) in places.rows.iter().enumerate() {
        if at > 0 {
            canvas.fill(&Rect::new(left + 14, *top, right - 14, top + 1), HAIRLINE);
        }
        let y = middle(*top, CHOICE_ROW, &NORMAL, TEXT_SIZE);
        let end = canvas.text(cache, &NORMAL, TEXT_SIZE, left + 14, y, label, INK);
        let value = notice::shorten(&notice::plain(lines.first().copied().unwrap_or("")), right - 14 - end - 20, |text| NORMAL.width(text, TEXT_SIZE));
        canvas.text(cache, &NORMAL, TEXT_SIZE, right - 14 - NORMAL.width(&value, TEXT_SIZE), y, &value, MUTED);
    }
    if let Some(frame) = frame_of(&places.parts) {
        canvas.field(&frame, 10, BORDER, SURFACE);
    }
    for (at, ((part, place), (net, name, about))) in places.parts.iter().zip(choice.lines()).enumerate() {
        pick_into(canvas, cache, place, (name, about), (choice.nets & net != 0, choice.is_place(), ask.focus == *part || ask.under == *part, at == 0), accent);
        if choice.here & net != 0 {
            let text = "Gerade verbunden";
            let width = NORMAL.width(text, 12) + 18;
            let pill = Rect::sized(right - 14 - width, place.top + (NET_ROW - 20) / 2, width, 20);
            canvas.rounded(&pill, 10, ELEVATED);
            canvas.text(cache, &NORMAL, 12, pill.left + 9, middle(pill.top, 20, &NORMAL, 12), text, MUTED);
        }
    }
    if let Some((top, lines)) = &places.hint {
        for (i, line) in lines.iter().enumerate() {
            canvas.text(cache, &NORMAL, SMALL, left + 2, top + HINT_LINE * i as i32, line, MUTED);
        }
    }
    let [no, yes] = choice.buttons();
    for (part, place) in places.parts.iter().filter(|part| matches!(part.0, Part::No | Part::Yes)) {
        let main = *part == Part::Yes;
        button_into(canvas, cache, place, if main { yes } else { no }, (main, !main || ask.is_ready(), ask.focus == *part, ask.under == *part), accent);
    }
}

/// Schreibt eine Frage der Firewall ins Protokoll, sobald sie zu sehen ist. Vorher zählt keine Antwort, auch kein Klick von `run.py`.
#[cfg(feature = "selftest")]
pub fn tell_shown() {
    while with(|d| d.ask.as_ref().is_some_and(|ask| ask.since.is_none())) == Some(true) {
        crate::scheduler::sleep_until(time::now() + 10 * MILLISECOND);
    }
    let question = with(|d| {
        let (before, name, after) = &d.ask.as_ref()?.card.network.as_ref()?.title;
        Some(format!("{before}{name}{after}"))
    }).flatten();
    if let Some(question) = question {
        crate::println!("Frage: {question}");
    }
}
/// Drückt eine Taste auf der Karte, sobald sie zählt. `false`, solange es keine gibt.
#[cfg(feature = "selftest")]
pub fn test_key(code: u8, c: Option<char>) -> bool {
    with(|d| {
        let Some(ask) = &mut d.ask else { return false };
        if ask.waiting {
            return false;
        }
        ask.since = Some(time::now().saturating_sub(TOO_FAST));
        type_key(d, code, c);
        true
    }).unwrap()
}
/// Mehrere Tasten auf einmal, schneller als jedes Programm sie holt
#[cfg(feature = "selftest")]
pub fn test_keys(keys: &[(u8, char)]) {
    with(|d| keys.iter().for_each(|&(code, c)| type_key(d, code, Some(c))));
}
#[cfg(feature = "selftest")]
fn type_key(d: &mut Desktop, code: u8, c: Option<char>) {
    for down in [true, false] {
        d.key(Key { code, scan: 1, extended: false, down, c: c.filter(|_| down), dead: None }, &Keyboard::default());
    }
}
/// Tippt ein Wort und Enter.
#[cfg(feature = "selftest")]
fn type_line(d: &mut Desktop, word: &str) {
    word.chars().for_each(|c| type_key(d, c.to_ascii_uppercase() as u8, Some(c)));
    type_key(d, 0x0d, None);
}
/// Zeichnet die Karte und liefert ihre Höhe.
#[cfg(feature = "selftest")]
pub fn test_picture() -> i32 {
    with(|d| {
        d.paint();
        d.ask_places(d.ask.as_ref().unwrap()).area.height()
    }).unwrap()
}
#[cfg(feature = "selftest")]
pub fn test() {
    use crate::println;
    let card = |warning: bool| Card { name: "Ein Programm\u{202e} mit einem Namen, der nie und nimmer auf eine einzige Zeile passt.exe".into(), kind: "Klassisches Programm".into(), sign: WINDOW,
        question: "Administratorrechte geben?".into(), about: "Damit darf das Programm alles am System ändern.".into(),
        warning: warning.then(|| "Niemand hat dieses Programm unterschrieben.".into()),
        rows: alloc::vec![("Hersteller", "Unbekannt".into()), ("Datei", format!("C:\\{}", "lang".repeat(100))),
            ("Auftrag", format!("/auftrag {}", "W".repeat(290)))], ..Card::default() };
    let admins = |count: u32| -> Vec<_> { (0..count).map(|i| Person { id: 5000 + i, name: format!("Admin {i}"), secret: i % 2 == 0, ..Person::default() }).collect() };
    let show = |warning, count| {
        open(None, card(warning), admins(count), true).unwrap();
    };
    let click = |d: &mut Desktop, part: Part, late: bool| {
        // Beides ausdrücklich: Das Zeichnen davor kann länger dauern als diese Zeit.
        if let Some(ask) = &mut d.ask {
            ask.since = Some(if late { time::now().saturating_sub(TOO_FAST) } else { time::now() });
        }
        let area = d.ask_places(d.ask.as_ref().unwrap()).parts.into_iter().find(|found| found.0 == part).unwrap().1;
        d.mouse(mouse::Event { motion: Motion::By((area.left + area.right) / 2 - d.pointer.0, (area.top + area.bottom) / 2 - d.pointer.1), buttons: 0, wheel: 0 });
        for buttons in [1, 0] {
            d.mouse(mouse::Event { motion: Motion::By(0, 0), buttons, wheel: 0 });
        }
    };
    let late = |d: &mut Desktop| if let Some(ask) = &mut d.ask {
        ask.since = Some(time::now().saturating_sub(TOO_FAST));
    };
    assert!(wrap("eins zwei", 1) == ["eins", "zwei"] && wrap("eins zwei", 1000) == ["eins zwei"] && wrap("", 9) == [""]);
    let long = "W".repeat(290);
    let lines = wrap(&long, 200);
    assert!(lines.len() > 5 && lines.concat() == long && lines.iter().all(|line| NORMAL.width(line, TEXT_SIZE) <= 200));

    // Eine Änderung, die jemand in den Einstellungen gewählt hat: Auch dauerndes Klicken hält sie nicht auf, bei einem Programm schon.
    for wished in [true, false] {
        open(None, Card { wished, ..card(false) }, Vec::new(), true).unwrap();
        with(|d| {
            let since = time::now();
            d.ask.as_mut().unwrap().since = Some(since);
            d.press_ask(Part::Yes);
            assert!(d.ask.as_ref().is_some_and(|ask| (ask.since == Some(since)) == wished) && ANSWER.lock().is_none(), "Zu früh erlaubt");
            late(d);
            d.press_ask(Part::Yes);
            assert!(d.ask.is_none() && matches!(next_answer(), Some(Answer::Yes(None))));
        }).unwrap();
    }

    // Solange die Karte noch nicht gezeichnet ist, zählt nichts, egal wie lange das dauert. Erst danach beginnt die Sperre.
    open(None, Card { wished: true, ..card(false) }, Vec::new(), true).unwrap();
    with(|d| {
        d.ask.as_mut().unwrap().since = None;
        d.press_ask(Part::Yes);
        type_key(d, 0x0d, None);
        assert!(d.ask.as_ref().is_some_and(|ask| ask.since.is_none()) && ANSWER.lock().is_none(), "Blind erlaubt");
        let before = time::now();
        d.paint();
        assert!(d.ask.as_ref().unwrap().since.is_some_and(|since| since > before), "Zählt nicht ab dem Bild");
    }).unwrap();
    close();

    // Ein Administrator und ein bekannter Hersteller: Es genügt ein Klick, aber nicht sofort, und vorausgewählt ist das Nein.
    show(false, 0);
    with(|d| {
        assert!(d.ask.as_ref().unwrap().focus == Part::No && !d.is_open() && d.pointer_kind() == CURSOR_ARROW);
        d.paint();
        click(d, Part::Yes, false);
        assert!(d.ask.is_some() && ANSWER.lock().is_none(), "Zu früh erlaubt");
        click(d, Part::Yes, true);
        assert!(d.ask.is_none() && matches!(next_answer(), Some(Answer::Yes(None))));
    }).unwrap();
    for (code, c) in [(0x1b, None), (0x0d, None), (0x20, Some(' '))] {
        show(false, 0);
        with(|d| {
            d.ask.as_mut().unwrap().since = Some(time::now());
            type_key(d, code, c);
            assert!(d.ask.is_some() && ANSWER.lock().is_none(), "Zu früh geantwortet");
            late(d);
            type_key(d, code, c);
            assert!(d.ask.is_none() && matches!(next_answer(), Some(Answer::No)));
        }).unwrap();
    }
    // Unbekannt: Erst „Ja“ eintippen.
    show(true, 0);
    with(|d| {
        d.paint();
        late(d);
        type_key(d, b'N', Some('n'));
        click(d, Part::Yes, true);
        type_key(d, 0x0d, None);
        assert!(d.ask.is_some() && ANSWER.lock().is_none(), "Ohne Ja erlaubt");
        for (code, c) in [(8, None), (b'J', Some('j')), (b'A', Some('A')), (0x0d, None)] {
            type_key(d, code, c);
        }
        assert!(d.ask.is_none() && matches!(next_answer(), Some(Answer::Yes(None))));
    }).unwrap();
    // „Ja“ lässt sich nicht einfügen, ein Kennwort schon. Heraus kommt es nicht.
    crate::clipboard::set_text("Ja");
    show(true, 1);
    with(|d| {
        late(d);
        let control = |d: &mut Desktop, letter: u8| for down in [true, false] {
            let c = down.then(|| char::from(letter & 31));
            d.key(Key { code: letter, scan: 1, extended: false, down, c, dead: None }, &Keyboard::control());
        };
        control(d, b'V');
        assert!(d.ask.as_ref().unwrap().word.is_empty(), "Ja eingefügt");
        d.press_ask(Part::Password);
        control(d, b'V');
        type_key(d, b'X', Some('x'));
        control(d, b'A');
        control(d, b'X');
        // Über den Feldern steht der Textzeiger, auch wenn die Maus dort schon lag, daneben der Pfeil.
        for (part, kind) in [(Part::Password, CURSOR_TEXT), (Part::No, CURSOR_ARROW), (Part::Word, CURSOR_TEXT)] {
            let area = d.ask_places(d.ask.as_ref().unwrap()).parts.into_iter().find(|found| found.0 == part).unwrap().1;
            d.pointer = (area.left + 20, area.top + 10);
            d.animate_ask();
            assert!(d.pointer_kind() == kind, "{part:?}");
        }
        assert!(d.ask.as_ref().unwrap().password.get() == ['J', 'a', 'x'] && crate::clipboard::first_line(9) == "Ja");
        type_key(d, 0x0d, None);
        assert!(d.ask.as_ref().unwrap().focus == Part::Word);
        d.paint();
        type_key(d, 0x1b, None);
        assert!(d.ask.is_none() && matches!(next_answer(), Some(Answer::No)));
    }).unwrap();
    crate::clipboard::clear();
    // Fremdes Kennwort, einmal falsch. Danach das andere Konto, das keines hat.
    show(true, 2);
    with(|d| {
        late(d);
        for (code, c) in [(b'J', Some('J')), (b'A', Some('a')), (0x0d, None), (b'X', Some('x')), (0x0d, None)] {
            type_key(d, code, c);
        }
        assert!(d.ask.as_ref().unwrap().waiting && d.ask.as_ref().unwrap().password.get().is_empty());
        assert!(matches!(next_answer(), Some(Answer::Yes(Some((5000, Way::Password, password)))) if password.with(|text| text == "x")));
        type_key(d, 0x1b, None);
        assert!(d.ask.is_some(), "Mitten im Prüfen weg");
        d.animate_ask();
        d.paint();
    }).unwrap();
    assert!(refuse(Status::WRONG_PASSWORD));
    with(|d| {
        assert!(!d.ask.as_ref().unwrap().is_ready());
        d.paint();
        click(d, Part::Other, true);
        d.paint();
        click(d, Part::Yes, true);
        assert!(matches!(next_answer(), Some(Answer::Yes(Some((5001, Way::Password, _))))));
    }).unwrap();
    close();
    // PIN: Sie steht vorn, ein Knopf wechselt zum Kennwort und zurück. Was im Feld stand, ist dann weg.
    let own = |pin| alloc::vec![Person { id: accounts::current().id, name: "Mia".into(), secret: true, pin, ..Person::default() }];
    open(None, card(false), own(Some(true)), true).unwrap();
    with(|d| {
        d.paint();
        let state = |d: &Desktop| {
            let ask = d.ask.as_ref().unwrap();
            (ask.way, ask.focus, ask.password.get().len())
        };
        assert!(state(d) == (Some(Way::Pin), Part::Password, 0));
        // Das Zeichnen oben kann ohne KVM länger dauern als die Sperre.
        d.ask.as_mut().unwrap().since = Some(time::now());
        type_key(d, b'7', Some('7'));
        assert!(state(d).2 == 0, "Getippt, bevor die Karte da war");
        late(d);
        type_key(d, b'7', Some('7'));
        click(d, Part::Switch, true);
        assert!(state(d) == (Some(Way::Password), Part::Password, 0));
        d.paint();
        click(d, Part::Switch, true);
        type_line(d, "730264");
        assert!(matches!(next_answer(), Some(Answer::Yes(Some((_, Way::Pin, pin)))) if pin.with(|text| text == "730264")));
    }).unwrap();
    assert!(refuse(Status::WRONG_PASSWORD) && with(|d| d.ask.as_ref().unwrap().way == Some(Way::Pin)).unwrap());
    // Inzwischen entfernt: Es bleibt das Kennwort.
    with(|d| type_line(d, "730264")).unwrap();
    assert!(refuse(Status::NO_SUCH_LOGON_SESSION));
    with(|d| {
        let ask = d.ask.as_ref().unwrap();
        assert!(ask.way == Some(Way::Password) && ask.other_way().is_none() && ask.problem.is_some());
        d.paint();
        type_line(d, "geheim");
    }).unwrap();
    // Danach eine neue PIN auf derselben Karte. Sie kommt nur, solange die Antwort davor geprüft wird, und zählt ab sofort.
    let entry = || Card { name: "Neue PIN".into(), sign: sign::PIN, question: "Welche PIN willst du nehmen?".into(), buttons: Some(["Abbrechen", "Weiter"]), entry: true, bad: true, ..Card::default() };
    assert!(go_on(entry()) == Ok(()) && go_on(entry()) == Err(Status::CANCELLED));
    with(|d| {
        assert!(next_answer().is_none(), "Alte Antwort gilt weiter");
        d.paint();
        type_key(d, 0x0d, None);
        assert!(d.ask.as_ref().is_some_and(|ask| !ask.waiting) && next_answer().is_none(), "Leere PIN");
        type_line(d, "482913");
        assert!(matches!(next_answer(), Some(Answer::Typed(pin)) if pin.with(|text| text == "482913")));
        // Mitten im Prüfen gesperrt
        d.deny();
        assert!(d.ask.is_none() && next_answer().is_none());
    }).unwrap();
    assert!(go_on(entry()) == Err(Status::CANCELLED) && !refuse(Status::WRONG_PASSWORD), "Karte nach dem Sperren");
    // Gilt sie noch nicht, geht nur das Kennwort.
    open(None, card(false), own(Some(false)), true).unwrap();
    with(|d| assert!(d.ask.as_ref().is_some_and(|ask| ask.way == Some(Way::Password) && ask.other_way().is_none()))).unwrap();
    close();
    // Die Firewall fragt nach einem Programm: Kein Klick zählt sofort, vorausgewählt ist das Nein, und ohne Haken geht es nicht weiter.
    let network = |number: u32, nets: u8| Card::of_network(if number == 0 { Vec::new() } else { alloc::vec![("Hersteller", "Unbekannt".into()), ("Datei", format!("C:\\{}", "lang".repeat(100)))] }, false,
        Choice { number, title: ("Dürfen andere Geräte ", format!("{}\u{202e}.exe", "lang".repeat(20)), " erreichen?"), text: format!("Es greift in {0} ein. Ohne dein Ja ist auch {0} nicht erreichbar.", "W".repeat(32)),
            hint: "Eine Domäne erkennt NyuOS selbst. In den Einstellungen kannst du die Art jederzeit ändern.", nets, here: PRIVATE });
    let ask_about = |number, nets| {
        open(None, network(number, nets), Vec::new(), true).unwrap();
    };
    ask_about(7, PRIVATE | DOMAIN);
    with(|d| {
        d.paint();
        assert!(d.ask.as_ref().unwrap().focus == Part::No);
        let area = d.ask_places(d.ask.as_ref().unwrap()).area;
        assert!(d.bounds.meet(&area) == area || d.bounds.height() < area.height(), "Karte ragt hinaus: {area:?}");
        for part in [Part::No, Part::Yes, Part::Net(PUBLIC)] {
            click(d, part, false);
            assert!(d.ask.as_ref().is_some_and(|ask| ask.card.network.as_ref().unwrap().nets == PRIVATE | DOMAIN) && ANSWER.lock().is_none(), "{part:?} zu früh");
        }
        for (net, left) in [(PRIVATE, DOMAIN), (DOMAIN, 0)] {
            click(d, Part::Net(net), true);
            d.paint();
            assert!(d.ask.as_ref().unwrap().card.network.as_ref().unwrap().nets == left);
        }
        click(d, Part::Yes, true);
        assert!(d.ask.is_some() && ANSWER.lock().is_none(), "Ohne Haken erlaubt");
        click(d, Part::Net(PUBLIC), true);
        click(d, Part::Yes, true);
        assert!(d.ask.is_none() && matches!(next_answer(), Some(Answer::Nets(PUBLIC))));
    }).unwrap();
    // Mit der Tastatur: Umschalten mit der Leertaste, Nein mit Enter, Esc heißt nur diesmal nicht.
    for (keys, expected) in [(&[(0x0d, None)][..], Some(Answer::No)), (&[(0x1b, None)], Some(Answer::Skip)), (&[(0x27, None), (0x0d, None)], Some(Answer::Nets(PRIVATE))),
        (&[(9, None), (9, None), (0x20, Some(' ')), (9, None), (9, None), (9, None), (9, None), (0x0d, None)], None)] {
        ask_about(7, PRIVATE);
        with(|d| {
            late(d);
            keys.iter().for_each(|&(code, c)| type_key(d, code, c));
            // Ohne Haken überspringt der Tabulator „Erlauben“ und landet wieder beim ersten.
            assert!(d.ask.as_ref().map(|ask| ask.card.network.as_ref().unwrap().nets) == expected.is_none().then_some(PRIVATE), "{keys:?}");
            let answer = next_answer();
            assert!(match (&answer, &expected) {
                (Some(Answer::Nets(one)), Some(Answer::Nets(two))) => one == two,
                (Some(one), Some(two)) => core::mem::discriminant(one) == core::mem::discriminant(two),
                (one, two) => one.is_none() && two.is_none(),
            }, "{keys:?}");
        }).unwrap();
        // Hat es sich erledigt, verschwindet nur genau diese Karte.
        withdraw(8);
        assert!(with(|d| d.ask.is_some()).unwrap() == expected.is_none());
        withdraw(7);
        assert!(with(|d| d.ask.is_none()).unwrap() && matches!(next_answer(), Some(Answer::Later)) == expected.is_none());
    }
    // Die Art des Netzes: Es gilt immer genau eine, und „Weiter“ ist vorausgewählt.
    ask_about(0, PUBLIC);
    with(|d| {
        d.paint();
        assert!(d.ask.as_ref().unwrap().focus == Part::Yes);
        for _ in 0..2 {
            click(d, Part::Net(PRIVATE), true);
            assert!(d.ask.as_ref().unwrap().card.network.as_ref().unwrap().nets == PRIVATE);
        }
        d.paint();
        click(d, Part::Yes, true);
        assert!(matches!(next_answer(), Some(Answer::Nets(PRIVATE))));
    }).unwrap();
    // Wer sperrt, hat nicht geantwortet.
    ask_about(0, PUBLIC);
    with(|d| {
        d.deny();
        assert!(d.ask.is_none() && matches!(next_answer(), Some(Answer::Later)));
    }).unwrap();
    // Wie lange soll es gelten? Auch hier zählt kein Klick sofort, vorausgewählt ist das Nein, und ohne eigene Wahl gilt es nur bis zum Ende.
    let ask_target = || {
        open(None, Card { warning: None, lasts: Some(Lasting { number: 3, always: false }), ..card(false) }, Vec::new(), true).unwrap();
    };
    for always in [false, true] {
        ask_target();
        with(|d| {
            d.paint();
            assert!(d.ask.as_ref().unwrap().focus == Part::No);
            for part in [Part::Lasts(true), Part::No, Part::Yes] {
                click(d, part, false);
                assert!(d.ask.as_ref().is_some_and(|ask| !ask.card.lasts.as_ref().unwrap().always) && ANSWER.lock().is_none(), "{part:?} zu früh");
            }
            if always {
                click(d, Part::Lasts(true), true);
                d.paint();
            }
            click(d, Part::Yes, true);
            assert!(d.ask.is_none() && matches!(next_answer(), Some(Answer::Lasts(long)) if long == always));
        }).unwrap();
    }
    // Vom Nein führt der Tabulator über „Erlauben“ und „Bis er beendet wird“ zu „Immer“.
    for (keys, expected) in [(&[(0x0d, None)][..], None), (&[(0x1b, None)], None), (&[(0x27, None), (0x0d, None)], Some(false)),
        (&[(9, None), (9, None), (9, None), (0x20, Some(' ')), (9, None), (9, None), (0x0d, None)], Some(true))] {
        ask_target();
        with(|d| {
            late(d);
            keys.iter().for_each(|&(code, c)| type_key(d, code, c));
            let answer = next_answer();
            assert!(d.ask.is_none() && match expected {
                None => matches!(answer, Some(Answer::No)),
                Some(always) => matches!(answer, Some(Answer::Lasts(long)) if long == always),
            }, "{keys:?}");
        }).unwrap();
    }
    ask_target();
    withdraw_target(4);
    assert!(with(|d| d.ask.is_some()).unwrap());
    withdraw_target(3);
    assert!(with(|d| d.ask.is_none()).unwrap() && matches!(next_answer(), Some(Answer::Later)));
    // Zurückgezogen, und die nächste folgt sofort: Dass die erste schon lange zu sehen war, zählt für die zweite nicht.
    ask_target();
    with(|d| {
        d.paint();
        late(d);
    }).unwrap();
    withdraw_target(3);
    let before = time::now();
    ask_target();
    with(|d| {
        let ask = d.ask.as_mut().unwrap();
        assert!(ask.since.is_none_or(|since| since >= before), "Zeit der vorigen Karte");
        ask.since = None;
        [Part::Lasts(true), Part::No, Part::Yes].into_iter().for_each(|part| d.press_ask(part));
        [0x0d, 0x1b].into_iter().for_each(|code| type_key(d, code, None));
        assert!(d.ask.as_ref().is_some_and(|ask| ask.since.is_none() && !ask.card.lasts.as_ref().unwrap().always) && ANSWER.lock().is_none(), "Nächste Karte blind beantwortet");
        d.paint();
        assert!(d.ask.as_ref().unwrap().since.is_some());
    }).unwrap();
    with(|d| {
        d.deny();
        assert!(d.ask.is_none() && matches!(next_answer(), Some(Answer::Later)), "Sperren ist keine Antwort");
    }).unwrap();
    // Windows+L sperrt, und die Antwort ist nein.
    show(true, 3);
    with(|d| {
        // Von der echten Tastatur kann noch eine Taste unten sein: War ihr Puffer voll, ist das Loslassen verloren gegangen.
        (d.held, d.keys) = ([0; 4], [0; 4]);
        for (code, down) in [(0x5b, true), (0x4c, true), (0x4c, false), (0x5b, false)] {
            d.key(Key { code, scan: 1, extended: false, down, c: None, dead: None }, &Keyboard::default());
        }
        assert!(d.ask.is_none() && d.lock.is_some() && d.held == [0; 4] && matches!(next_answer(), Some(Answer::No)));
    }).unwrap();
    assert!(open(None, card(true), Vec::new(), true).err() == Some(Status::ACCESS_DENIED), "Frage vor dem Sperrbild");
    with(|d| {
        d.lock = None;
        d.damage(d.bounds);
    });
    println!("Test Rechte-Abfrage: OK");
}
/// Bei verschieden großen Bildschirmen: Die Karte steht auf dem ersten in dessen Größe, und angeklickt wird, was dort zu sehen ist.
#[cfg(feature = "selftest")]
pub fn test_mixed() {
    let own = alloc::vec![Person { id: accounts::current().id, name: "Mia".into(), secret: true, pin: Some(true), ..Person::default() }];
    open(None, Card { name: "Test".into(), sign: WINDOW, question: "Administratorrechte geben?".into(), ..Card::default() }, own, false).unwrap();
    with(|d| {
        d.paint();
        let place = |d: &Desktop, part| d.ask_places(d.ask.as_ref().unwrap()).parts.into_iter().find(|found| found.0 == part).unwrap().1;
        let area = place(d, Part::Switch);
        let middle = (area.top + area.bottom) / 2;
        d.to(area.right - 3, middle);
        d.paint();
        // Unter der Maus ist genau der Knopf grau, daneben die Karte weiß.
        assert!([-3, 3].map(|x| d.seen((area.left + x, middle))) == [SURFACE, ELEVATED], "Knopf der Karte bei {:?}", d.scale);
        assert_eq!(d.stale(&d.all()), None, "Karte");
        d.click(area.left + 3, middle);
        assert!(d.ask.as_ref().unwrap().way == Some(Way::Password), "Stattdessen Kennwort");
        type_key(d, b'X', Some('x'));
        d.ask.as_mut().unwrap().since = Some(time::now().saturating_sub(TOO_FAST));
        type_key(d, b'X', Some('x'));
        let area = place(d, Part::Yes);
        d.click(area.right - 3, area.bottom - 3);
        assert!(matches!(next_answer(), Some(Answer::Yes(Some((_, Way::Password, _))))));
        // Der Ring beim Prüfen dreht sich mit der Uhr, deshalb erst danach vergleichen: Vom Schleier darf nirgends etwas bleiben.
        d.paint();
        d.close_ask();
        d.paint();
        assert_eq!(d.stale(&d.all()), None, "Karte ist weg");
    }).unwrap();
}
