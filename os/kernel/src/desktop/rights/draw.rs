// SPDX-License-Identifier: GPL-2.0-or-later
//! Wo auf der Karte was steht und wie sie aussieht. Alle Fragen haben denselben Aufbau: oben groß, wer fragt, darunter die Frage, dann
//! was zu wissen und zu wählen ist, unten zwei gleich breite Knöpfe.
//!
//! Sie ist aus Glas wie das Kontrollzentrum, wenn die Leiste es ist, und schimmert in der Farbe des Programms.
use super::*;
use crate::desktop::{news::{card_inks, centered}, paint::{icon_into, plate}};
use grafik::{motion::WHOLE, pane::Inks, readable, Path};

const WIDTH: i32 = 500;
/// Bei KI-Agenten ist mehr zu lesen: Breite der Karte und Abstand bis zum Text in der Tabelle
const AGENT_WIDTH: i32 = 540;
const AGENT_LABEL: i32 = 121;
const LABEL: i32 = 106;
const BESIDE: i32 = 24;
const RADIUS: i32 = 24;
const TITLE: i32 = 21;
const TITLE_LINE: i32 = 27;
pub(super) const LINE: i32 = 20;
const SMALL: i32 = 13;
pub(super) const SMALL_LINE: i32 = 18;
pub(super) const INSET: i32 = 14;
const CHIP: i32 = 28;
const BUTTON: i32 = 44;
const FIELD: i32 = 40;
/// Zeile mit einem Netz oder etwas anderem zum Auswählen, und eine Zeile der Liste bei einem angehaltenen Programm
const CHOICE: i32 = 56;
const FACT: i32 = 44;
/// Bild des Administrators neben seinem Namen
const PORTRAIT: i32 = 24;
const MOST_FILES: usize = 6;
/// So lang darf ein Name in der Frage höchstens sein. Er kommt vom Programm und darf sie nicht aus der Karte schieben.
const MOST_NAME: i32 = 300;

pub const BLUE: Color = 0x2f8fe0;
pub const GREEN: Color = 0x1f9d76;
pub const INDIGO: Color = 0x4f6bd8;
pub const ORANGE: Color = 0xc9731a;
pub const PURPLE: Color = 0x8a5ce6;
const CLAY: Color = 0xc4613a;

pub const HOUSE: &[Stroke] = &[Stroke::Line(&[(35, 95), (100, 40), (165, 95)]), Stroke::Line(&[(55, 85), (55, 160), (145, 160), (145, 85)]), Stroke::Line(&[(85, 160), (85, 120), (115, 120), (115, 160)])];
const CASE: &[Stroke] = &[Stroke::Line(&[(30, 70), (170, 70), (170, 160), (30, 160), (30, 70)]), Stroke::Line(&[(75, 70), (75, 45), (125, 45), (125, 70)]), Stroke::Line(&[(30, 110), (170, 110)])];
const CUP: &[Stroke] = &[Stroke::Line(&[(40, 125), (40, 80), (140, 80), (140, 125)]), Stroke::Arc((105, 125), 35, 90, 90), Stroke::Line(&[(105, 160), (75, 160)]), Stroke::Arc((75, 125), 35, 180, 90),
    Stroke::Arc((142, 108), 20, 0, 180), Stroke::Line(&[(70, 35), (70, 55)]), Stroke::Line(&[(110, 35), (110, 55)])];
const CLOCK: &[Stroke] = &[Stroke::Arc((100, 100), 65, 0, 360), Stroke::Line(&[(100, 65), (100, 100), (130, 115)])];
/// Funkwellen
const WAVES: &[Stroke] = &[Stroke::Dot((100, 150), 12), Stroke::Arc((100, 150), 40, 315, 90), Stroke::Arc((100, 150), 72, 315, 90), Stroke::Arc((100, 150), 104, 315, 90)];
const PAUSE: &[Stroke] = &[Stroke::Line(&[(75, 55), (75, 145)]), Stroke::Line(&[(125, 55), (125, 145)])];

/// Eine Zeile zum Auswählen: Name, Erklärung, Zeichen und dessen Farbe
type Line = (&'static str, &'static str, &'static [Stroke], Color);

/// Wer es ist, und ob man dem trauen kann
struct Chip<'a> {
    sign: &'static [Stroke],
    trust: Option<bool>,
    text: Cow<'a, str>,
}
impl Card {
    pub fn row(&self, wanted: &str) -> Option<&str> {
        self.rows.iter().find(|row| row.0 == wanted).map(|row| &row.1[..])
    }
    pub(super) fn has_file(&self) -> bool {
        self.network.is_some() && self.row("Datei").is_some()
    }
    /// Ist bei der Firewall unbekannt, von wem das Programm ist, steht gleich da, wo es liegt.
    pub(super) fn is_unknown(&self) -> bool {
        self.network.is_some() && self.row("Hersteller") == Some("Unbekannt")
    }
    fn chip(&self) -> Option<Chip<'_>> {
        if self.has_facts() {
            return None;
        }
        if self.network.is_some() {
            return Some(match self.row("Hersteller")? {
                "Unbekannt" => Chip { sign: sign::WARNING, trust: Some(false), text: "Hersteller unbekannt".into() },
                "NyuOS" => Chip { sign: sign::SHIELD, trust: Some(true), text: "Gehört zu NyuOS".into() },
                name => Chip { sign: sign::SHIELD, trust: Some(true), text: format!("Geprüft: {name}").into() },
            });
        }
        let text = [&self.name[..], &self.kind].into_iter().filter(|text| !text.is_empty()).collect::<Vec<_>>().join(" · ");
        let trust = if self.warning.is_some() { Some(false) } else { self.kind.starts_with("Gehört zu NyuOS").then_some(true) };
        Some(Chip { sign: match trust { Some(true) => sign::SHIELD, Some(false) => sign::WARNING, None => self.sign }, trust, text: text.into() }).filter(|chip| !chip.text.is_empty())
    }
    /// Das kleine Zeichen am großen: worum es geht
    fn badge(&self) -> Option<(&'static [Stroke], Color)> {
        match () {
            _ if self.has_facts() || self.wished && self.network.is_none() || self.entry || self.lists => None,
            _ if self.network.as_ref().is_some_and(Choice::is_place) => None,
            _ if self.network.as_ref().is_some_and(|choice| choice.microphone) => Some((sign::MICROPHONE, PURPLE)),
            _ if self.network.is_some() || self.lasts.is_some() => Some((sign::NET, GREEN)),
            _ => Some((sign::SHIELD, ORANGE)),
        }
    }
    fn strokes(&self) -> &'static [Stroke] {
        match &self.network {
            _ if self.halted.is_some() => PAUSE,
            Some(choice) if choice.is_place() => WAVES,
            Some(_) => WINDOW,
            None => self.sign,
        }
    }
    fn title(&self) -> String {
        let short = |text: &str, room: i32| notice::shorten(&notice::plain(text), room, |text| BOLD.width(text, TITLE));
        match (&self.halted, &self.network) {
            (Some(halted), _) => short(&halted.title, WIDTH - 2 * BESIDE),
            (_, Some(Choice { title: (before, name, after), .. })) => format!("{before}{}{after}", short(name, MOST_NAME)),
            _ if self.package.is_some() => {
                let rest = " installieren?";
                short(&self.name, AGENT_WIDTH - 2 * BESIDE - BOLD.width(rest, TITLE)) + rest
            }
            _ => self.question.clone().into_owned(),
        }
    }
    fn text(&self) -> &str {
        match (&self.halted, &self.network) {
            (Some(halted), _) => &halted.text,
            (_, Some(choice)) => &choice.text,
            _ => self.package.as_ref().map_or(&self.about, |package| &package.about),
        }
    }
    /// Kurze Angaben, die Werte stehen rechts
    fn has_facts(&self) -> bool {
        self.halted.is_some() || self.package.is_some()
    }
}
fn net_line(net: u8, place: bool) -> Line {
    match net {
        PRIVATE if place => ("Privat", "Du kennst die anderen Geräte", HOUSE, GREEN),
        PRIVATE => ("Zu Hause", "Private Netzwerke", HOUSE, GREEN),
        DOMAIN => ("Firma oder Schule", "Domänen", CASE, INDIGO),
        _ if place => ("Öffentlich", "Empfohlen, wenn du dir nicht sicher bist", CUP, ORANGE),
        _ => ("Unterwegs", "Öffentliche Netzwerke, zum Beispiel Café oder Bahn", CUP, ORANGE),
    }
}
fn lasts_line(always: bool) -> Line {
    if always { ("Immer", "Kommt auf die Liste seiner Ziele", sign::SHIELD, GREEN) } else { ("Bis er beendet wird", "Beim nächsten Start fragt er wieder", CLOCK, PURPLE) }
}

/// Wo alles auf der Karte steht
pub(super) struct Places<'a> {
    pub area: Rect,
    tile: Rect,
    /// Oberkante und Zeilen
    title: (i32, Vec<String>),
    about: (i32, Vec<&'a str>),
    chip: Option<Rect>,
    file: Option<(i32, Vec<String>)>,
    /// Rahmen der Tabelle
    frame: Option<Rect>,
    /// Oberkante, Bezeichnung, Zeilen
    rows: Vec<(i32, &'static str, Vec<&'a str>)>,
    /// Betroffene Dateien eines angehaltenen Programms
    files: i32,
    /// Überschrift über den Rechten eines Pakets, und jedes davon
    rights: (i32, Vec<Rect>),
    /// Oberkanten der Zeilen über den Feldern
    person: Option<i32>,
    word: Option<i32>,
    hint: Option<(i32, Vec<&'a str>)>,
    pub parts: Vec<(Part, Rect)>,
}
impl Desktop {
    /// Fläche der Karte, leer, wenn es keine gibt
    pub fn ask_area(&self) -> Rect {
        self.ask.as_ref().map_or(Rect::default(), |ask| self.ask_places(ask).area)
    }
    pub(super) fn ask_places<'a>(&self, ask: &'a Ask) -> Places<'a> {
        let card = &ask.card;
        let (width, label) = if card.lists || card.lasts.is_some() || card.package.is_some() { (AGENT_WIDTH, AGENT_LABEL) } else { (WIDTH, LABEL) };
        let (left, inner) = ((self.bounds.right - width) / 2 + BESIDE, width - 2 * BESIDE);
        // Erst ab 0, dann an ihren Platz. Auf einem niedrigen Bildschirm ist das Bild oben kleiner.
        let small = self.bounds.height() < 700;
        let side = if small { 44 } else { 68 };
        // Ein Paket hat am meisten zu zeigen.
        let tight = small && card.package.is_some();
        let mut y = if tight { 16 } else { 26 };
        let tile = Rect::sized(left + (inner - side) / 2, y, side, side);
        y += side + 14;
        let title = (y, wrap_in(&BOLD, TITLE, &card.title(), inner).into_iter().map(String::from).collect::<Vec<_>>());
        y += TITLE_LINE * title.1.len() as i32 + 3;
        let about = (y, if card.text().is_empty() { Vec::new() } else { wrap(card.text(), inner) });
        y += LINE * about.1.len() as i32;
        let mut parts = Vec::new();
        let chip = card.chip().map(|chip| {
            let room = inner - 36 - if card.has_file() { 20 } else { 0 };
            let wide = NORMAL.width(&notice::shorten(&notice::plain(&chip.text), room, |text| NORMAL.width(text, SMALL)), SMALL) + inner - room + 8;
            let place = Rect::sized(left + (inner - wide.min(inner)) / 2, y + 12, wide.min(inner), CHIP);
            y = place.bottom;
            place
        });
        if let Some(place) = chip.filter(|_| card.has_file()) {
            parts.push((Part::File, place));
        }
        let file = card.row("Datei").filter(|_| card.has_file() && ask.file_open).map(|path| {
            // Ein langer Pfad verliert etwas aus der Mitte, Anfang und Name bleiben zu lesen.
            let path = notice::plain(path);
            let (font, size) = font_of("Datei", &path);
            let path = notice::shorten(&path, 2 * inner - 40, |text| font.width(text, size));
            let lines: Vec<String> = wrap_in(font, size, &path, inner).into_iter().map(String::from).collect();
            let top = y + 8;
            y = top + SMALL_LINE * lines.len() as i32;
            (top, lines)
        });
        y += 16;
        // Bei der Firewall steht beides schon oben.
        let table = y;
        let warning = card.warning.as_ref().map(|text| ("Warnung", text));
        let rows: Vec<_> = card.rows.iter().filter(|_| card.network.is_none()).map(|(label, text)| (*label, text)).chain(warning).map(|(name, text)| {
            let (font, size) = font_of(name, text);
            let whole = card.has_facts() || name == "Datei";
            let lines: Vec<_> = if card.lists { text.split('\n').collect() } else if whole { alloc::vec![&**text] } else { text.split('\n').flat_map(|text| wrap_in(font, size, text, inner - INSET - label)).collect() };
            let top = y;
            y += if tight { 34 } else if card.has_facts() { FACT } else { 22 + LINE * lines.len() as i32 };
            (top, name, lines)
        }).collect();
        let mut files = 0;
        if let Some(halted) = card.halted.as_ref().filter(|halted| !halted.files.is_empty()) {
            parts.push((Part::Other, Rect::sized(left, y, inner, FACT)));
            y += FACT;
            files = y;
            if halted.open {
                y += SMALL_LINE * halted.files.len().min(MOST_FILES + 1) as i32 + 12;
            }
        }
        let frame = (y > table).then(|| Rect::new(left, table, left + inner, y));
        y += if frame.is_some() { 16 } else { 0 };
        let rights = card.package.as_ref().map(|package| {
            let top = y;
            y += LINE + 8;
            let places = package.rights.iter().map(|right| {
                let place = Rect::sized(left, y, inner, right.height(inner, tight));
                y = place.bottom;
                place
            }).collect::<Vec<_>>();
            y += 16;
            (top, places)
        }).unwrap_or_default();
        let nets = card.network.iter().flat_map(|choice| choice.nets_shown()).map(|&net| Part::Net(net));
        let choices: Vec<Part> = nets.chain(card.lasts.iter().flat_map(|_| [Part::Lasts(false), Part::Lasts(true)])).collect();
        for &part in &choices {
            parts.push((part, Rect::sized(left, y, inner, CHOICE)));
            y += CHOICE;
        }
        y += if choices.is_empty() { 0 } else { 16 };
        let mut field = |part: Part, y: &mut i32| {
            parts.push((part, Rect::sized(left, *y, inner, FIELD)));
            *y += FIELD;
        };
        let word = ask.typing.then(|| {
            let top = y;
            y = top + LINE + 8;
            field(Part::Word, &mut y);
            y += 16;
            top
        });
        let person = (!ask.people.is_empty() && (!ask.own || ask.has_password())).then(|| {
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
            y = top + SMALL_LINE * lines.len() as i32 + 14;
            (top, lines)
        });
        if let Some(top) = person.filter(|_| ask.people.len() > 1) {
            let other = NORMAL.width("Anderes Konto", TEXT_SIZE);
            parts.push((Part::Other, Rect::sized(left + inner - other - 8, top - 4, other + 16, LINE + 8)));
        }
        let half = (inner - 10) / 2;
        // Bei einem angehaltenen Programm ist „Beenden“ die wichtigste Antwort, sie steht wie sonst das Ja rechts.
        let sides = if card.halted.is_some() { [Part::Yes, Part::No] } else { [Part::No, Part::Yes] };
        for (at, part) in (0..).zip(sides) {
            parts.push((part, Rect::sized(left + at * (inner - half), y, half, BUTTON)));
        }
        y += BUTTON;
        if let Some(way) = ask.other_way() {
            let wide = NORMAL.width(instead(way), TEXT_SIZE) + 28;
            parts.push((Part::Switch, Rect::sized(left + (inner - wide) / 2, y + 8, wide, 30)));
            y += 38;
        }
        y += 22;
        let top = ((self.bounds.bottom - y) / 2).max(0);
        parts.iter_mut().for_each(|part| part.1 = part.1.moved(0, top));
        Places { area: Rect::sized(left - BESIDE, top, width, y), tile: tile.moved(0, top), title: (title.0 + top, title.1), about: (about.0 + top, about.1), chip: chip.map(|chip| chip.moved(0, top)),
            file: file.map(|(y, lines)| (y + top, lines)), frame: frame.map(|frame| frame.moved(0, top)), rows: rows.into_iter().map(|row| (row.0 + top, row.1, row.2)).collect(), files: files + top, rights: (rights.0 + top, rights.1.into_iter().map(|place| place.moved(0, top)).collect()),
            person: person.map(|y| y + top), word: word.map(|y| y + top), hint: hint.map(|(y, lines)| (y + top, lines)), parts }
    }

    /// Farbe der Karte: die des Benutzers, sonst die des Programms
    fn ask_color(&self, card: &Card) -> Color {
        match () {
            _ if card.halted.is_some() => DANGER,
            _ if self.tint.is_some() => grafik::accent(self.tint),
            _ if card.sign == sign::BUBBLE => CLAY,
            _ => readable(self.ask_icon(card).and_then(strong).unwrap_or(BLUE)),
        }
    }
    fn ask_icon<'a>(&'a self, card: &'a Card) -> Option<&'a [u32]> {
        if card.halted.is_some() || card.sign == sign::BUBBLE {
            return None;
        }
        if let Some(package) = &card.package {
            return Some(&package.picture[..]).filter(|picture| !picture.is_empty());
        }
        self.start.icon_of(card.row("Datei")?).filter(|icon| !icon.is_empty())
    }
    pub fn ask_into(&self, canvas: &mut Canvas, cache: &mut TextCache) {
        let Some(ask) = &self.ask else { return };
        canvas.rows(&self.all(), |_, _, row| row.iter_mut().for_each(|pixel| *pixel = mix(*pixel, VEIL.0, VEIL.1)));
        let places = self.ask_places(ask);
        let (area, card) = (places.area, &ask.card);
        if area.grown(SHADOW).meet(&canvas.visible()).is_empty() {
            return;
        }
        self.face_shadow(canvas, &area, area, RADIUS, WHOLE);
        let inks = card_inks(self.face_into(canvas, &area, RADIUS));
        let look = Look { inks, dark: inks.ink == 0xffffff, color: self.ask_color(card) };
        glow(canvas, &area, RADIUS, &places.tile, look.color);
        let (left, right) = (area.left + BESIDE, area.right - BESIDE);
        let inner = right - left;
        let label = if card.lists || card.lasts.is_some() { AGENT_LABEL } else { LABEL };

        let side = places.tile.width();
        match self.ask_icon(card) {
            Some(icon) => icon_into(canvas, cache, icon, side, "", false, self.tint, (places.tile.left, places.tile.top)),
            None => {
                shaded(canvas, &places.tile, side * 20 / 68, look.color);
                centered_sign(canvas, card.strokes(), &places.tile, side / 2);
            }
        }
        if let Some((strokes, color)) = card.badge() {
            let place = Rect::sized(places.tile.right - 20, places.tile.bottom - 20, 28, 28);
            canvas.pill(&place.grown(3), look.solid());
            canvas.pill(&place, color);
            sign::drawn(canvas, strokes, place.left + 6, place.top + 6, 16, WHITE, 18);
        }
        for (at, line) in (0..).zip(&places.title.1) {
            centered(canvas, cache, &Rect::sized(left, places.title.0 + TITLE_LINE * at, inner, TITLE_LINE), &BOLD, TITLE, line, inks.ink);
        }
        for (at, line) in (0..).zip(&places.about.1) {
            centered(canvas, cache, &Rect::sized(left, places.about.0 + LINE * at, inner, LINE), &NORMAL, TEXT_SIZE, &notice::plain(line), if card.bad { look.on_glass(DANGER) } else { inks.second });
        }
        if let (Some(place), Some(chip)) = (&places.chip, card.chip()) {
            let lit = ask.under == Part::File || ask.focus == Part::File;
            plate(canvas, place, CHIP / 2, if card.has_file() && lit { inks.hover } else { inks.plate });
            if ask.focus == Part::File {
                paint::field(canvas, place, CHIP / 2, 2, (inks.ink, 255), (inks.ink, 0));
            }
            let color = match chip.trust {
                Some(true) => look.on_glass(GREEN),
                Some(false) => look.on_glass(DANGER),
                None => inks.second,
            };
            sign::drawn(canvas, chip.sign, place.left + 11, place.top + 6, 16, color, 18);
            let end = if card.has_file() { 28 } else { 12 };
            let text = notice::shorten(&notice::plain(&chip.text), place.width() - 32 - end, |text| NORMAL.width(text, SMALL));
            canvas.text(cache, &NORMAL, SMALL, place.left + 32, place.top + (CHIP - NORMAL.line(SMALL)) / 2, &text, inks.ink);
            if card.has_file() {
                sign::drawn(canvas, if ask.file_open { sign::UP } else { sign::DOWN }, place.right - 24, place.top + 7, 14, inks.second, 20);
            }
        }
        if let Some((top, lines)) = &places.file {
            let (font, size) = font_of("Datei", &lines.concat());
            for (at, line) in (0..).zip(lines) {
                centered(canvas, cache, &Rect::sized(left, top + SMALL_LINE * at, inner, SMALL_LINE), font, size, line, inks.second);
            }
        }
        if let Some(frame) = &places.frame {
            plate(canvas, frame, 16, inks.plate);
        }
        let hair = |canvas: &mut Canvas, top: i32| canvas.blend(&Rect::new(left + INSET, top, right - INSET, top + 1), inks.hair.0, inks.hair.1);
        for (at, (top, name, lines)) in places.rows.iter().enumerate() {
            if at > 0 {
                hair(canvas, *top);
            }
            if card.has_facts() {
                let end = places.rows.get(at + 1).map(|row| row.0).or(places.frame.map(|frame| frame.bottom)).filter(|_| card.package.is_some()).unwrap_or(top + FACT);
                self.fact_into(canvas, cache, &look, &Rect::new(left, *top, right, end), name, lines.first().copied().unwrap_or(""), 0);
                continue;
            }
            let ink = if *name == "Warnung" { look.on_glass(DANGER) } else { inks.ink };
            // Neben einer Aufzählung steht die Bezeichnung in der Mitte.
            let beside = if card.lists { LINE * (lines.len() as i32 - 1) / 2 } else { 0 };
            canvas.text(cache, &NORMAL, TEXT_SIZE, left + INSET, top + 11 + beside, name, inks.second);
            let (font, size) = if card.lists { (&NORMAL, TEXT_SIZE) } else { font_of(name, &lines.concat()) };
            for (at, line) in (0..).zip(lines) {
                // Name und Ort kommen vom Programm. Nichts davon darf anders aussehen, als es ist.
                let line = notice::shorten(&notice::plain(line), inner - INSET - label, |text| font.width(text, size));
                canvas.text(cache, font, size, left + label, top + 11 + LINE * at + (NORMAL.line(TEXT_SIZE) - font.line(size)) / 2, &line, ink);
            }
        }
        if let Some(package) = &card.package {
            super::package::into(canvas, cache, &look, package, places.rights.0, &places.rights.1);
        }
        if let (Some(top), Some(Person { id, name, .. })) = (places.person, ask.people.get(ask.chosen)) {
            crate::desktop::lock::face(canvas, cache, (left, top - 2), PORTRAIT, (*id, name), true, !look.dark);
            let text = match ask.way {
                // Hier ist noch das alte gemeint, auch wenn es gerade um eine neue PIN geht.
                Some(Way::Pin) if ask.own => "Deine jetzige PIN".into(),
                Some(Way::Password) if ask.own => "Dein Kennwort zum Anmelden".into(),
                Some(Way::Pin) => format!("PIN von {name} (Administrator)"),
                Some(Way::Password) => format!("Kennwort von {name} (Administrator)"),
                None => format!("Du bestätigst als {name} (Administrator)"),
            };
            canvas.text_within(cache, &NORMAL, TEXT_SIZE, left + PORTRAIT + 8, top, inner - PORTRAIT - 8 - if ask.people.len() > 1 { 120 } else { 0 }, &text, inks.ink);
        }
        if let Some(top) = places.word {
            let x = canvas.text(cache, &NORMAL, TEXT_SIZE, left, top, "Tippe ", inks.ink);
            let x = canvas.text(cache, &BOLD, TEXT_SIZE, x, top, "Ja", inks.ink);
            canvas.text(cache, &NORMAL, TEXT_SIZE, x, top, " ein, wenn du dem Programm vertraust", inks.ink);
        }
        if let Some((top, lines)) = &places.hint {
            for (at, line) in (0..).zip(lines) {
                centered(canvas, cache, &Rect::sized(left, top + SMALL_LINE * at, inner, SMALL_LINE), &NORMAL, SMALL, line, if ask.problem.is_some() { look.on_glass(DANGER) } else { inks.second });
            }
        }
        // Der Rahmen um alles, was sich auswählen lässt
        let choices = places.parts.iter().filter(|part| matches!(part.0, Part::Net(_) | Part::Lasts(_))).map(|part| part.1).reduce(|all, one| all.join(&one));
        if let Some(frame) = &choices {
            plate(canvas, frame, 16, inks.plate);
        }
        for (part, place) in &places.parts {
            let (focus, under) = (ask.focus == *part && !ask.waiting, ask.under == *part && !ask.waiting);
            match part {
                Part::Password | Part::Word => {
                    let color = if *part == Part::Password && (ask.problem.is_some() || card.bad) { look.on_glass(DANGER) } else if focus { look.on_glass(look.color) } else { CONTROL };
                    let line = if focus || color == look.on_glass(DANGER) { 2 } else { 1 };
                    canvas.rounded(place, 12, color);
                    canvas.rounded(&place.grown(-line), 12 - line, look.solid());
                    let typed = if *part == Part::Password { &ask.password } else { &ask.word };
                    let caret = typed.draw(canvas, cache, &self::place(*part, place), focus, look.color, inks.ink);
                    if focus {
                        canvas.fill(&Rect::sized(caret + 1, place.top + 10, 1, FIELD - 20), inks.ink);
                    }
                }
                Part::Other if card.halted.is_some() => {
                    let halted = card.halted.as_ref();
                    let (files, open) = halted.map_or((&[][..], false), |halted| (&halted.files[..], halted.open));
                    if focus || under {
                        plate(canvas, &place.grown(-4), 12, inks.hover);
                    } else if !places.rows.is_empty() {
                        hair(canvas, place.top);
                    }
                    self.fact_into(canvas, cache, &look, place, "Betroffene Dateien", &format!("{}", files.len()), 22);
                    sign::drawn(canvas, if open { sign::DOWN } else { sign::FORWARD }, place.right - INSET - 14, place.top + (FACT - 16) / 2, 16, inks.second, 18);
                    for (at, path) in files.iter().take(if open { MOST_FILES + 1 } else { 0 }).enumerate() {
                        let more = files.len() - at;
                        let text = if at == MOST_FILES && more > 1 { format!("und {more} weitere") } else { notice::plain(path) };
                        let text = notice::shorten(&text, inner - 2 * INSET, |text| NORMAL.width(text, SMALL));
                        canvas.text(cache, &NORMAL, SMALL, left + INSET, places.files + SMALL_LINE * at as i32, &text, inks.second);
                    }
                }
                Part::Other | Part::Switch => {
                    if focus || under {
                        plate(canvas, place, 10, inks.hover);
                    }
                    let text = if *part == Part::Other { "Anderes Konto" } else { ask.other_way().map_or("", instead) };
                    centered(canvas, cache, place, &NORMAL, TEXT_SIZE, text, inks.second);
                }
                Part::No | Part::Yes => {
                    // Beenden ist hier die wichtigste Antwort.
                    let main = (*part == Part::Yes) != card.halted.is_some();
                    let text = ask.buttons()[usize::from(*part == Part::Yes)];
                    let ready = *part == Part::No || ask.waiting || ask.is_ready();
                    button_into(canvas, cache, &look, place, text, (main, ready, focus, under));
                    if main && ask.waiting {
                        canvas.rounded(place, 14, look.color);
                        grafik::loading(canvas, place.left + (place.width() - 24) / 2, place.top + (BUTTON - 24) / 2, 24, WHITE, time::now() / MILLISECOND);
                    }
                }
                Part::Net(net) => if let Some(choice) = &card.network {
                    let first = choices.is_some_and(|frame| frame.top == place.top);
                    line_into(canvas, cache, &look, place, net_line(*net, choice.is_place()), (choice.nets & net != 0, choice.is_place(), focus || under, first), choice.here & net != 0);
                }
                Part::Lasts(always) => {
                    let on = card.lasts.as_ref().is_some_and(|lasting| lasting.always == *always);
                    line_into(canvas, cache, &look, place, lasts_line(*always), (on, true, focus || under, !always), false);
                }
                Part::Nothing | Part::File => {}
            }
        }
    }
    /// Bezeichnung links, Wert rechts, dahinter bleibt `room` frei.
    #[allow(clippy::too_many_arguments)]
    fn fact_into(&self, canvas: &mut Canvas, cache: &mut TextCache, look: &Look, place: &Rect, name: &str, value: &str, room: i32) {
        let y = place.top + (place.height() - NORMAL.line(TEXT_SIZE)) / 2;
        let end = canvas.text(cache, &NORMAL, TEXT_SIZE, place.left + INSET, y, name, look.inks.ink);
        let right = place.right - INSET - room;
        let value = notice::shorten(&notice::plain(value), right - end - 20, |text| NORMAL.width(text, TEXT_SIZE));
        canvas.text(cache, &NORMAL, TEXT_SIZE, right - NORMAL.width(&value, TEXT_SIZE), y, &value, look.inks.second);
    }
}

pub(super) struct Look {
    pub inks: Inks,
    dark: bool,
    /// Farbe des Programms, dunkel genug für weiße Schrift
    color: Color,
}
impl Look {
    /// Fläche, die nicht durchscheint: Felder und der Knopf für Nein
    fn solid(&self) -> Color {
        if self.dark { 0x2a2833 } else { SURFACE }
    }
    /// Eine Farbe für Schrift und Zeichen, auf dunklem Glas heller
    fn on_glass(&self, color: Color) -> Color {
        if self.dark { mix(color, 0xffffff, 130) } else { readable(color) }
    }
}
/// Helles Zeichen in der Mitte einer farbigen Fläche
pub(super) fn centered_sign(canvas: &mut Canvas, strokes: &[Stroke], area: &Rect, side: i32) {
    sign::drawn(canvas, strokes, area.left + (area.width() - side) / 2, area.top + (area.height() - side) / 2, side, WHITE, 16);
}
/// Eine Zeile zum Auswählen: gewählt, es gilt immer genau eine, hervorgehoben, die erste. `here`: Daran hängt der PC gerade.
fn line_into(canvas: &mut Canvas, cache: &mut TextCache, look: &Look, place: &Rect, (name, about, strokes, color): Line, (on, single, lit, first): (bool, bool, bool, bool), here: bool) {
    let inks = &look.inks;
    if lit {
        plate(canvas, &place.grown(-4), 12, inks.hover);
    } else if !first {
        canvas.blend(&Rect::new(place.left + INSET, place.top, place.right - INSET, place.top + 1), inks.hair.0, inks.hair.1);
    }
    let tile = Rect::sized(place.left + INSET, place.top + (CHOICE - 34) / 2, 34, 34);
    canvas.rounded(&tile, 11, color);
    centered_sign(canvas, strokes, &tile, 18);
    let (x, middle) = (tile.right + 12, place.top + CHOICE / 2);
    let end = canvas.text(cache, &BOLD, TEXT_SIZE, x, middle - BOLD.line(TEXT_SIZE), name, inks.ink);
    canvas.text_within(cache, &NORMAL, SMALL, x, middle + 1, place.right - 66 - x, about, inks.second);
    if here {
        let text = "Gerade verbunden";
        let pill = Rect::sized(end + 8, middle - BOLD.line(TEXT_SIZE) - 1, NORMAL.width(text, 12) + 16, 20);
        plate(canvas, &pill, 10, (GREEN, 40));
        centered(canvas, cache, &pill, &NORMAL, 12, text, if look.dark { look.on_glass(GREEN) } else { 0x0b5c30 });
    }
    if !single {
        let switch = Rect::sized(place.right - INSET - 42, middle - 12, 42, 24);
        if on { canvas.pill(&switch, look.color) } else { plate(canvas, &switch, 12, (inks.ink, 90)) }
        canvas.pill(&Rect::sized(if on { switch.right - 21 } else { switch.left + 3 }, switch.top + 3, 18, 18), WHITE);
    } else if on {
        let tick = Rect::sized(place.right - INSET - 24, middle - 12, 24, 24);
        canvas.pill(&tick, look.color);
        sign::drawn(canvas, sign::CHECK, tick.left + 4, tick.top + 4, 16, WHITE, 20);
    }
}
/// Hauptknopf, geht gerade, hat den Rahmen, unter der Maus
fn button_into(canvas: &mut Canvas, cache: &mut TextCache, look: &Look, place: &Rect, text: &str, (main, ready, focus, under): (bool, bool, bool, bool)) {
    let inks = &look.inks;
    if focus {
        canvas.rounded(&place.grown(if main { 4 } else { 2 }), if main { 18 } else { 16 }, inks.ink);
        canvas.rounded(&place.grown(if main { 2 } else { 0 }), if main { 16 } else { 14 }, look.solid());
    }
    let ink = if main && ready {
        canvas.rounded(place, 14, if under { mix(look.color, INK, 50) } else { look.color });
        WHITE
    } else if main {
        plate(canvas, place, 14, inks.plate);
        inks.second
    } else {
        canvas.rounded(place, 14, if under { mix(look.solid(), inks.ink, 24) } else { look.solid() });
        inks.ink
    };
    centered(canvas, cache, place, &BOLD, TEXT_SIZE, text, ink);
}
/// Runde Fläche, die von oben her heller ist
pub fn shaded(canvas: &mut Canvas, area: &Rect, radius: i32, color: Color) {
    let scale = canvas.scale();
    let real = scale.rect(area);
    let mut path = Path::default();
    path.rounded(real, scale.size(radius), scale.size(radius));
    let mut canvas = canvas.real();
    let mask = path.fill(&canvas.visible());
    canvas.rows(&mask.bounds, |y, first, row| {
        let light = mix(color, 0xffffff, ((real.bottom - y) * 60 / real.height().max(1)) as u32);
        let cover = &mask.row(y)[(first - mask.bounds.left) as usize..];
        row.iter_mut().zip(cover).for_each(|(pixel, &cover)| *pixel = mix(*pixel, light, cover.into()));
    });
}
/// Schimmer um die Mitte des Symbols `tile`, nur auf der Karte mit den runden Ecken `radius`
pub fn glow(canvas: &mut Canvas, area: &Rect, radius: i32, tile: &Rect, color: Color) {
    let scale = canvas.scale();
    let real = scale.rect(area).grown(-scale.line(1));
    let (source, reach) = (scale.rect(tile), scale.size(200).max(1));
    let (middle, height) = ((source.left + source.right) / 2, (source.top + source.bottom) / 2);
    let mut path = Path::default();
    path.rounded(real, scale.size(radius), scale.size(radius));
    let mut canvas = canvas.real();
    let round = Rect::new(middle - reach, height - reach, middle + reach, height + reach);
    let mask = path.fill(&canvas.visible().meet(&round));
    let far = i64::from(reach);
    canvas.rows(&mask.bounds, |y, first, row| {
        let down = i64::from(y - height);
        let left = 65536 - down * down * 65536 / (far * far);
        let cover = &mask.row(y)[(first - mask.bounds.left) as usize..];
        for ((x, pixel), &cover) in (i64::from(first - middle)..).zip(row).zip(cover) {
            let rest = left - x * x * 65536 / (far * far);
            if rest > 0 {
                *pixel = mix(*pixel, color, ((rest * rest >> 16) * 105 * i64::from(cover) / 255 >> 16) as u32);
            }
        }
    });
}
/// Die auffälligste Farbe eines Symbols. `None`, wenn es grau ist
fn strong(icon: &[u32]) -> Option<Color> {
    let (mut sum, mut all) = ([0u64; 3], 0u64);
    for &pixel in icon {
        let parts = [16, 8, 0].map(|shift| u64::from(pixel >> shift & 255));
        let spread = parts.iter().max()? - parts.iter().min()?;
        // Kräftige Punkte zählen viel mehr als blasse.
        let weight = u64::from(pixel >> 24) * spread * spread;
        all += weight;
        sum.iter_mut().zip(parts).for_each(|(sum, part)| *sum += part * weight);
    }
    if all / (icon.len() as u64).max(1) < 255 * 24 * 24 {
        return None;
    }
    let [red, green, blue] = sum.map(|sum| (sum / all) as u32);
    Some(red << 16 | green << 8 | blue)
}
fn instead(way: Way) -> &'static str {
    match way {
        Way::Pin => "Stattdessen PIN",
        Way::Password => "Stattdessen Kennwort",
    }
}
