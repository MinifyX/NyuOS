// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeichnet die Seite: links der Text der Datei, rechts was sie ändert. Im schmalen Fenster ist nur eins davon zu sehen.
use crate::state::{name_of, Act, Row, State};
use alloc::{borrow::Cow, format, string::String, vec::Vec};
use blatt::{parts::inside, ui::wrap, Ui};
use grafik::{is_dark, mix, plate::Shadow, readable, sign::{self, Stroke}, theme::*, tone, Color, Rect, Surface, TextCache, BOLD, CONSOLE, NORMAL};
use regwerk::{kind_name, shown, Before, What, ROOTS};
use schreibwerk::colors::{self, Ink, Language};

type View<'a, 'b> = Ui<'a, 'b, Act>;
const BESIDE: i32 = 820;
const PAD: i32 = 24;
const HEAD: i32 = 74;
/// Eine Zeile Text links
const LINE: i32 = 20;
const SIZE: i32 = 13;
const ROW: i32 = 54;
/// Zwei Schieber übereinander: Werte tief im System
pub(crate) const SIGN: &[Stroke] = &[Stroke::Line(&[(46, 46), (46, 154)]), Stroke::Line(&[(46, 72), (92, 72)]), Stroke::Line(&[(46, 128), (92, 128)]), Stroke::Arc((118, 72), 24, 0, 360), Stroke::Arc((118, 128), 24, 0, 360)];

/// `HKCU\…` statt des langen Namens
fn short(key: &str) -> String {
    let (root, rest) = key.split_once('\\').unwrap_or((key, ""));
    let root = ROOTS.iter().find(|one| one.0 == root).map_or(root, |one| one.1);
    if rest.is_empty() { root.into() } else { format!("{root}\\{rest}") }
}
fn count(number: usize, one: &str, many: &str) -> String {
    if number == 1 { format!("1 {one}") } else { format!("{number} {many}") }
}
/// Kürzt vorn, soweit es nicht passt: Hinten steht, worum es geht.
fn tail(text: &str, room: i32) -> String {
    if BOLD.width(text, 13) <= room {
        return text.into();
    }
    let dots = BOLD.width("…", 13);
    let from = text.char_indices().map(|one| one.0).find(|&at| BOLD.width(&text[at..], 13) + dots <= room).unwrap_or(text.len());
    format!("…{}", &text[from..])
}
/// Wann eine Sicherung entstand und wozu. Ihr Name fängt mit `2026-12-31 08.45.12 ` an.
fn told(path: &str) -> (&str, String) {
    let name = name_of(path);
    let is_time = |when: &str| when.bytes().zip(b"0000-00-00 00.00.00 ").all(|(byte, &like)| if like == b'0' { byte.is_ascii_digit() } else { byte == like });
    match name.split_at_checked(20).filter(|(when, rest)| is_time(when) && !rest.is_empty()) {
        Some((when, rest)) => (rest, format!("{}.{}.{}, {}:{} Uhr", &when[8..10], &when[5..7], &when[..4], &when[11..13], &when[14..16])),
        None => (name, String::new()),
    }
}
/// Der Name einer Datei ohne Ordner, und bei einer Sicherung auch ohne die Zeit davor
pub fn plain_name(path: &str) -> &str {
    told(path).0
}
impl Row {
    fn title(&self) -> &str {
        match self.change.name() {
            Some("") => "Standardwert",
            Some(name) => name,
            None => self.change.key.rsplit('\\').next().unwrap_or(""),
        }
    }
    fn kind(&self) -> &'static str {
        match (&self.change.what, &self.before) {
            (What::Value { kind, .. }, _) | (What::DropValue { .. }, Before::Value(kind, _)) => kind_name(*kind),
            (What::Key | What::DropKey, _) => "Schlüssel",
            _ => "",
        }
    }
    fn now(&self) -> String {
        match &self.before {
            Before::Nothing => "gibt es nicht".into(),
            Before::Key(0, 0) => "leer".into(),
            Before::Key(keys, 0) => count(*keys, "Schlüssel", "Schlüssel"),
            Before::Key(0, values) => count(*values, "Wert", "Werte"),
            Before::Key(keys, values) => format!("{}, {}", count(*keys, "Schlüssel", "Schlüssel"), count(*values, "Wert", "Werte")),
            Before::Value(kind, data) => shown(*kind, data),
            Before::Hidden(5) => "nur für Administratoren lesbar".into(),
            Before::Hidden(code) => format!("nicht lesbar (Fehler {code})"),
        }
    }
    fn then(&self) -> String {
        match &self.change.what {
            What::Key => "neuer Schlüssel".into(),
            What::DropKey => "gelöscht, mit allem darin".into(),
            What::DropValue { .. } => "gelöscht".into(),
            What::Value { kind, data, .. } => shown(*kind, data),
        }
    }
    /// Beide Werte ganz, für die gewählte Zeile
    fn full(&self, wide: i32) -> [Vec<String>; 2] {
        [self.now(), self.then()].map(|text| {
            let mut lines = wrap(&NORMAL, 14, wide, &text);
            if lines.len() > 8 {
                lines.truncate(8);
                lines[7].push('…');
            }
            lines
        })
    }
}
/// Farbe und ob es fett ist
fn ink_of(link: Color, ink: Ink) -> (Color, bool) {
    let dark = is_dark();
    match ink {
        Ink::Name => (link, false),
        Ink::Title => (link, true),
        Ink::Text => (if dark { 0x74d3ae } else { 0x147a57 }, false),
        Ink::Number => (if dark { 0xcba6f7 } else { 0x7c44b8 }, false),
        Ink::Comment => (tone(MUTED), false),
        _ => (tone(INK), false),
    }
}
impl State {
    fn icon(&self, ui: &mut View, area: &Rect) {
        let color = self.mark;
        ui.plate(area, area.width() * 2 / 7, (color, 255), (mix(color, 0, 40), 255), Some(Shadow { color, alpha: 90, blur: area.width() * 4 / 9, down: 3 }));
        ui.sign(SIGN, area, area.width() * 5 / 8, WHITE);
    }
    pub fn draw(&mut self, image: &mut Surface, cache: &mut TextCache) {
        let mut base = core::mem::take(&mut self.base);
        self.mark = readable(base.tint.unwrap_or(crate::COLOR));
        base.draw_bare(image, cache, ACCENT, |ui, size| self.page(ui, size));
        self.base = base;
        self.scroll = self.scroll.clamp(0, self.most);
        self.text_scroll = (self.text_scroll.0.clamp(0, self.text_most.0), self.text_scroll.1.clamp(0, self.text_most.1));
    }
    fn page(&mut self, ui: &mut View, (wide, high): (i32, i32)) {
        ui.canvas.fill(&Rect::sized(0, 0, wide + 1, high + 1), tone(FRAME));
        ui.sheet = tone(CANVAS);
        self.narrow = wide < BESIDE;
        let both = !self.narrow && self.path.is_some();
        // Links reicht die Fläche bis an die Leiste, dort malt das Admin Center weiter.
        let sheet = Rect::new(0, 0, if both { wide * 46 / 100 } else { wide - 10 }, high - 10);
        ui.canvas.rounded(&sheet, 14, ui.sheet);
        self.split = if both { sheet.right } else if self.text { i32::MAX } else { 0 };
        if self.path.is_none() {
            self.start(ui, &sheet);
        } else if both {
            self.head(ui, &sheet);
            self.file(ui, &Rect { top: HEAD, ..sheet });
            self.changes(ui, &Rect::new(sheet.right + 16, 12, wide - 16, high - 10));
        } else {
            self.head(ui, &sheet);
            ui.choice(Rect::sized(PAD, HEAD - 4, (sheet.right - 2 * PAD).min(300), 34), &[("Änderungen", Act::Text(false)), ("Text", Act::Text(true))], usize::from(self.text));
            let below = Rect { top: HEAD + 40, ..sheet };
            if self.text { self.file(ui, &below) } else { self.changes(ui, &Rect::new(PAD, below.top, sheet.right - PAD, sheet.bottom)) }
        }
        if let Some((text, back)) = &self.note {
            let undo = if back.is_some() { 104 } else { 0 };
            let lines = wrap(&NORMAL, 14, (wide - 80).clamp(120, 620) - undo - 32, text);
            let width = lines.iter().map(|line| NORMAL.width(line, 14)).max().unwrap_or(0) + 32 + undo;
            let tall = 24 + 21 * lines.len() as i32;
            let area = Rect::sized((wide - width) / 2, high - 84 - tall, width, tall);
            ui.raised(&area, 12);
            for (at, line) in lines.iter().enumerate() {
                ui.line(&NORMAL, 14, area.left + 16, &Rect::sized(0, area.top + 12 + 21 * at as i32, 1, 21), line, tone(INK));
            }
            if undo != 0 {
                let place = Rect::new(area.right - undo, area.top + 7, area.right - 8, area.bottom - 7);
                ui.hover(&place, 8, Act::Undo);
                ui.middle(&BOLD, 14, &place, "Rückgängig", ui.link);
                ui.hit(place, Act::Undo);
            }
        }
    }
    fn head(&self, ui: &mut View, sheet: &Rect) {
        let (left, right) = (sheet.left + PAD, sheet.right - PAD);
        ui.tool(sign::BACK, Rect::sized(left - 8, 20, 34, 34), Act::Back, false);
        let button = 96;
        let name = plain_name(self.path.as_deref().unwrap_or(""));
        ui.within(&BOLD, 18, left + 36, &Rect::sized(left, 14, 1, 26), right - left - 48 - button, name, tone(INK));
        let active = self.rows.iter().filter(|row| !row.is_same()).count();
        let below = if active == 0 { "Ändert nichts mehr".into() } else { count(active, "Änderung", "Änderungen") };
        ui.within(&NORMAL, 13, left + 36, &Rect::sized(left, 38, 1, 20), right - left - 48 - button, &below, tone(MUTED));
        ui.button(Rect::sized(right - button, 20, button, 34), "Öffnen …", Act::Open, false);
    }
    /// Ohne Datei: was die Seite tut, und was sie früher gesichert hat
    fn start(&mut self, ui: &mut View, sheet: &Rect) {
        let (left, right) = (sheet.left + PAD, sheet.right - PAD);
        let back = if self.alone { 40 } else { 0 };
        if self.alone {
            ui.tool(sign::BACK, Rect::sized(left - 8, 20, 34, 34), Act::Back, false);
        }
        self.icon(ui, &Rect::sized(left + back, 19, 36, 36));
        ui.line(&BOLD, 22, left + back + 50, &Rect::sized(left, 20, 1, 34), "Registrierung", tone(INK));
        let area = Rect { top: HEAD - 6, ..*sheet };
        let (from, wide) = (area.top + 6 - self.scroll, right - left);
        let mut y = from;
        inside(ui, &area, |ui| {
            let lines = wrap(&NORMAL, 14, (wide - 60).min(520), "Eine .reg-Datei ändert Einstellungen tief im System. Hier siehst du vorher, was sie tut, und kannst einzelne Zeilen weglassen.");
            let card = Rect::sized(left, y, wide, 154 + 21 * lines.len() as i32);
            ui.card(&card, 14);
            ui.sign(SIGN, &Rect::sized(left, y + 24, wide, 44), 42, tone(FAINT));
            for (at, line) in lines.iter().enumerate() {
                ui.middle(&NORMAL, 14, &Rect::sized(left, y + 82 + 21 * at as i32, wide, 21), line, tone(MUTED));
            }
            ui.button(Rect::sized(left + (wide - 140) / 2, card.bottom - 56, 140, 36), "Datei öffnen …", Act::Open, true);
            y = card.bottom + 22;
            if self.saved.is_empty() {
                return;
            }
            ui.line(&BOLD, 14, left, &Rect::sized(left, y, wide, 24), "Vorher gesichert", tone(MUTED));
            y += 32;
            let card = Rect::sized(left, y, wide, ROW * self.saved.len() as i32);
            ui.card(&card, 14);
            for (at, path) in self.saved.iter().enumerate() {
                let place = Rect::sized(left, y, wide, ROW);
                let (act, last) = (Act::Saved(at), at + 1 == self.saved.len());
                ui.hover(&place, if at == 0 || last { 14 } else { 0 }, act);
                if at > 0 {
                    ui.canvas.fill(&Rect { bottom: place.top + 1, ..place }, tone(HAIRLINE));
                }
                ui.hit(place, act);
                let (name, when) = told(path);
                ui.sign(sign::RESTART, &Rect::sized(left + 14, y, 28, ROW), 20, tone(MUTED));
                ui.within(&BOLD, 14, left + 54, &Rect::sized(left, y + 8, 1, 20), wide - 110, name, tone(INK));
                ui.within(&NORMAL, 13, left + 54, &Rect::sized(left, y + 28, 1, 19), wide - 110, &when, tone(MUTED));
                ui.tool(sign::BIN, Rect::sized(right - 44, y + 10, 34, 34), Act::Forget(at), false);
                y += ROW;
            }
            y += 20;
        });
        self.most = (y + self.scroll - area.bottom).max(0);
    }
    /// Der Text der Datei. Gezeichnet wird nur, was zu sehen ist.
    fn file(&mut self, ui: &mut View, area: &Rect) {
        let cell = CONSOLE.advance('0', SIZE);
        let gutter = PAD + cell * (self.lines.len().max(100).ilog10() as i32 + 1) + 14;
        let (total, high) = (LINE * self.lines.len() as i32, area.height() - 20);
        self.text_most = ((cell * self.long + gutter + 20 - area.width()).max(0), (total - high).max(0));
        let chosen = self.chosen.and_then(|at| self.rows.get(at)).map(|row| row.change.lines.clone()).unwrap_or(0..0);
        if core::mem::take(&mut self.show.0) && !chosen.is_empty() {
            let (top, bottom) = (LINE * chosen.start as i32, LINE * chosen.end as i32);
            if top < self.text_scroll.1 || bottom > self.text_scroll.1 + high {
                self.text_scroll.1 = top - high / 3;
            }
        }
        let scroll = (self.text_scroll.0.clamp(0, self.text_most.0), self.text_scroll.1.clamp(0, self.text_most.1));
        let first = (scroll.1 / LINE) as usize;
        let row_at = |at: usize| Rect::sized(area.left, area.top + LINE * at as i32 - scroll.1, area.width(), LINE);
        let deleted: Vec<_> = self.rows.iter().filter(|row| row.change.deletes()).map(|row| &row.change.lines).filter(|lines| lines.end > first && lines.start <= first + 200).collect();
        let danger = readable(tone(DANGER));
        inside(ui, &Rect { bottom: area.bottom - 6, ..*area }, |ui| {
            let seen = |at: usize| row_at(at).top < area.bottom;
            for at in (first..self.lines.len()).take_while(|&at| seen(at)) {
                let row = row_at(at);
                if chosen.contains(&at) {
                    ui.canvas.fill(&row, tone(SELECTED));
                    ui.canvas.fill(&Rect { right: row.left + 3, ..row }, ui.link);
                }
                ui.hit(row, Act::Line(at));
            }
            // Nach rechts geschoben läuft der Text unter den Zahlen durch, nicht darüber.
            inside(ui, &Rect { left: area.left + gutter - 4, right: area.right - 8, ..*area }, |ui| {
                let left = area.left + gutter - scroll.0;
                for (at, line) in self.lines.iter().enumerate().skip(first).take_while(|(at, _)| seen(*at)) {
                    let row = row_at(at);
                    let line: Cow<str> = if line.contains('\t') { line.replace('\t', " ").into() } else { line[..].into() };
                    let wrong = self.troubles.iter().any(|one| one.0 == at);
                    if wrong || deleted.iter().any(|lines| lines.contains(&at)) {
                        ui.line(&CONSOLE, SIZE, left, &row, &line, danger);
                        if wrong {
                            ui.canvas.fill(&Rect::sized(left, row.bottom - 2, CONSOLE.width(&line, SIZE), 1), danger);
                        }
                        continue;
                    }
                    let (mut x, mut from) = (left, 0);
                    for (range, ink) in colors::line(Language::Ini, colors::START, &line).0 {
                        let (color, _) = ink_of(ui.link, ink);
                        x = ui.line(&CONSOLE, SIZE, x, &row, &line[from..range.start], tone(INK));
                        x = ui.line(&CONSOLE, SIZE, x, &row, &line[range.clone()], color);
                        from = range.end;
                    }
                    ui.line(&CONSOLE, SIZE, x, &row, &line[from..], tone(INK));
                }
            });
            for at in (first..self.lines.len()).take_while(|&at| seen(at)) {
                let row = row_at(at);
                ui.right(&CONSOLE, SIZE, &Rect { right: area.left + gutter - 14, ..row }, &format!("{}", at + 1), tone(FAINT));
            }
        });
    }
    fn changes(&mut self, ui: &mut View, area: &Rect) {
        let (left, right) = (area.left, area.right);
        let wide = right - left;
        let mut top = area.top;
        if !self.narrow {
            let row = Rect::sized(left, top, wide, 40);
            ui.line(&BOLD, 16, left, &row, "Das ändert sich", tone(INK));
            top += 46;
        }
        let bottom = area.bottom - 58;
        let list = Rect::new(left - 8, top, right + 8, bottom);
        let from = top + 2 - self.scroll;
        let mut y = from;
        let mut place = None;
        inside(ui, &list, |ui| {
            y = self.wrong(ui, left, wide, y);
            if self.rows.is_empty() {
                let card = Rect::sized(left, y, wide, 60);
                ui.card(&card, 14);
                ui.middle(&NORMAL, 14, &card, "In dieser Datei steht keine Änderung.", tone(MUTED));
                y = card.bottom;
            }
            let mut at = 0;
            while at < self.order.len() {
                let head = &self.rows[self.order[at]];
                let (key, risk) = (&head.change.key, head.risk);
                let whole = head.change.name().is_none();
                // Was zum selben Schlüssel gehört, liegt auf einer Karte. Ein Schlüssel selbst steht allein.
                let rest = &self.order[at..];
                let size = if whole { 1 } else { rest.iter().take_while(|&&at| self.rows[at].change.name().is_some() && self.rows[at].change.key == *key && self.rows[at].risk == risk).count() };
                let above = if whole { head.change.key.rsplit_once('\\').map_or("", |one| one.0) } else { key };
                ui.line(&BOLD, 13, left + 2, &Rect::sized(left, y, wide, 22), &tail(&short(above), wide - 4), tone(MUTED));
                y += 24;
                if let Some(risk) = risk {
                    let color = readable(tone(CAUTION));
                    ui.sign(sign::WARNING, &Rect::sized(left, y, 20, 20), 16, color);
                    ui.within(&BOLD, 13, left + 24, &Rect::sized(left, y, wide, 20), wide - 24, risk.text(), color);
                    y += 24;
                }
                y += 2;
                let heights: Vec<i32> = rest[..size].iter().map(|&at| self.height(at, wide)).collect();
                let card = Rect::sized(left, y, wide, heights.iter().sum());
                if card.bottom > list.top - 20 && card.top < list.bottom + 20 {
                    ui.card(&card, 14);
                }
                for (step, (&own, high)) in rest[..size].iter().zip(heights).enumerate() {
                    let row = Rect::sized(left, y, wide, high);
                    if self.chosen == Some(own) {
                        place = Some((row.top - from, row.bottom - from));
                    }
                    if row.bottom > list.top && row.top < list.bottom {
                        self.row(ui, &row, own, (step == 0, step + 1 == size));
                    }
                    y = row.bottom;
                }
                y += 18;
                at += size;
            }
        });
        let high = list.height();
        self.most = (y - from + 6 - high).max(0);
        if core::mem::take(&mut self.show.1) {
            if let Some((above, below)) = place {
                self.scroll = self.scroll.clamp((below + 12 - high).max(0), (above - 60).max(0).max(below + 12 - high));
            }
        }
        self.foot(ui, &Rect::new(left, bottom, right, area.bottom));
    }
    /// Zeilen, die niemand versteht
    fn wrong(&self, ui: &mut View, left: i32, wide: i32, top: i32) -> i32 {
        if self.troubles.is_empty() {
            return top;
        }
        let mut lines = Vec::new();
        for (line, text) in self.troubles.iter().take(3) {
            lines.extend(wrap(&NORMAL, 13, wide - 60, &format!("Zeile {}: {text}", line + 1)));
        }
        if self.troubles.len() > 3 {
            lines.push(format!("Und {}.", count(self.troubles.len() - 3, "weitere", "weitere")));
        }
        let card = Rect::sized(left, top, wide, 44 + 19 * lines.len() as i32);
        ui.card(&card, 14);
        let color = readable(tone(DANGER));
        ui.sign(sign::WARNING, &Rect::sized(left + 12, top + 10, 24, 22), 19, color);
        ui.within(&BOLD, 14, left + 46, &Rect::sized(left, top + 10, 1, 22), wide - 60, if self.troubles.len() == 1 { "Eine Zeile zählt nicht" } else { "Einige Zeilen zählen nicht" }, color);
        for (at, line) in lines.iter().enumerate() {
            ui.line(&NORMAL, 13, left + 46, &Rect::sized(left, top + 33 + 19 * at as i32, 1, 19), line, tone(MUTED));
        }
        card.bottom + 18
    }
    fn height(&self, at: usize, wide: i32) -> i32 {
        if self.chosen != Some(at) {
            return ROW;
        }
        let [now, then] = self.rows[at].full(wide - 70);
        44 + 2 * 20 + 21 * (now.len() + then.len()) as i32 + 14
    }
    fn row(&self, ui: &mut View, area: &Rect, at: usize, (first, last): (bool, bool)) {
        let row = &self.rows[at];
        let (left, right, chosen) = (area.left, area.right, self.chosen == Some(at));
        let radius = if first || last { 14 } else { 0 };
        if chosen {
            // Die erste und letzte Zeile folgen den runden Ecken der Karte.
            ui.canvas.rounded(area, radius, tone(SELECTED));
            if radius != 0 && !(first && last) {
                ui.canvas.fill(&if first { Rect { top: area.bottom - 20, ..*area } } else { Rect { bottom: area.top + 20, ..*area } }, tone(SELECTED));
            }
        } else {
            ui.hover(area, radius, Act::Row(at));
        }
        if !first {
            ui.canvas.fill(&Rect { bottom: area.top + 1, ..*area }, tone(HAIRLINE));
        }
        ui.hit(*area, Act::Row(at));
        let same = row.is_same() || row.done == Some(0);
        if same {
            ui.sign(sign::CHECK, &Rect::sized(left + 14, area.top + 17, 20, 20), 18, tone(FAINT));
        } else {
            ui.check(left + 15, area.top + 18, row.on);
            ui.hit(Rect::sized(left, area.top, 46, ROW), Act::Check(at));
        }
        let danger = readable(tone(DANGER));
        let ink = if same || !row.on { tone(MUTED) } else if row.change.deletes() { danger } else { tone(INK) };
        let (x, kind) = (left + 48, row.kind());
        let room = right - 16 - x;
        let by = NORMAL.width(kind, 13);
        let line = Rect::sized(x, area.top + 8, room, 20);
        ui.within(&BOLD, 14, x, &line, room - by - 14, row.title(), ink);
        ui.right(&NORMAL, 13, &line, kind, tone(MUTED));
        if chosen {
            let mut y = area.top + 36;
            let failed = row.done.filter(|&code| code != 0);
            for (label, lines, color) in row.full(room - 6).into_iter().zip([("Jetzt", tone(MUTED)), ("Danach", ink)]).map(|(lines, (label, color))| (label, lines, color)) {
                let label = match failed {
                    Some(code) if label == "Danach" => format!("Danach, ging nicht (Fehler {code})"),
                    _ => label.into(),
                };
                ui.line(&BOLD, 13, x, &Rect::sized(x, y, room, 20), &label, if failed.is_some() && label != "Jetzt" { danger } else { tone(MUTED) });
                y += 20;
                for line in lines {
                    ui.line(&NORMAL, 14, x, &Rect::sized(x, y, room, 21), &line, color);
                    y += 21;
                }
            }
            return;
        }
        let line = Rect::sized(x, area.top + 29, room, 19);
        if let Some(code) = row.done.filter(|&code| code != 0) {
            ui.within(&NORMAL, 13, x, &line, room, &if code == 5 { "Das ist hier nicht erlaubt".into() } else { format!("Das ging nicht (Fehler {code})") }, danger);
            return;
        }
        if same {
            ui.within(&NORMAL, 13, x, &line, room, if row.done == Some(0) { "Eingetragen" } else { "Ist schon so" }, tone(MUTED));
            return;
        }
        // Alt, ein Pfeil, neu. Ist beides lang, bekommt jedes die Hälfte.
        let (old, new) = if row.before == Before::Nothing { ("Neu".into(), row.then()) } else { (row.now(), row.then()) };
        let (one, two) = (NORMAL.width(&old, 13), NORMAL.width(&new, 13));
        let half = (room - 26) / 2;
        let one = if one + two <= room - 26 || one <= half { one } else { half.max(room - 26 - two) };
        ui.within(&NORMAL, 13, x, &line, one + 2, &old, if row.before == Before::Nothing { readable(tone(ON)) } else { tone(MUTED) });
        ui.sign(sign::FORWARD, &Rect::sized(x + one + 4, line.top, 18, 19), 13, tone(FAINT));
        ui.within(&NORMAL, 13, x + one + 26, &line, room - one - 26, &new, ink);
    }
    fn foot(&self, ui: &mut View, area: &Rect) {
        let locked = self.is_locked();
        let wanted = self.wanted().count();
        let label = if locked { "Als Administrator öffnen" } else { "Eintragen" };
        let wide = (BOLD.width(label, 13) + 36).max(120);
        let place = Rect::sized(area.right - wide, area.top + 11, wide, 36);
        if locked {
            ui.button(place, label, Act::Elevate, true);
        } else if wanted > 0 && !self.busy {
            ui.button(place, label, Act::Write, true);
        } else {
            ui.canvas.rounded(&place, 9, mix(ui.sheet, tone(CONTROL), 90));
            ui.middle(&BOLD, 13, &place, label, tone(FAINT));
        }
        if self.rows.iter().all(Row::is_same) {
            return;
        }
        let all = self.rows.iter().all(|row| row.on || row.is_same());
        let text = if all { "Alle abwählen" } else { "Alle wählen" };
        let link = Rect::sized(area.left - 8, area.top + 13, BOLD.width(text, 13) + 16, 32);
        ui.hover(&link, 8, Act::All);
        ui.middle(&BOLD, 13, &link, text, ui.link);
        ui.hit(link, Act::All);
        let from = link.right + 8;
        let told = if locked { String::from("Gilt für den ganzen PC") } else { format!("{wanted} gewählt") };
        if from + NORMAL.width(&told, 13) + 10 < place.left {
            ui.line(&NORMAL, 13, from, &link, &told, tone(MUTED));
        }
    }
}
