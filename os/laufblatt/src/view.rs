// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeichnet die Seite: links die Liste, rechts die gewählte Automation. Im schmalen Fenster ist nur eins davon zu sehen.
use crate::state::{Act, Outcome, State, Tab, Told};
use ablauf::run::{duration, Line};
use ablaufblatt::signs;
use alloc::{format, string::{String, ToString}, vec::Vec};
use aufgaben::words::moment;
use blatt::{parts::{hint, inside, switch}, ui::wrap, Ui};
use grafik::{mix, plate::Shadow, readable, sign, theme::*, tone, Color, Rect, Surface, TextCache, BOLD, NORMAL};

type View<'a, 'b> = Ui<'a, 'b, Act>;
const SIDE: i32 = 334;
const BESIDE: i32 = 900;
const PAD: i32 = 24;
const ROW: i32 = 56;

/// Das Zeichen des Auslösers
fn icon(ui: &mut View, area: &Rect, one: &Told) {
    let (strokes, color) = one.auto.flow.start().map_or((signs::FLOW, crate::COLOR), |start| signs::of(start.kind));
    ui.plate(area, area.width() / 4, (color, 255), (mix(color, 0, 40), 255), Some(Shadow { color, alpha: 70, blur: 5, down: 2 }));
    ui.sign(strokes, area, area.width() * 5 / 8, WHITE);
}
/// Farbe des Punkts und der Text dahinter
fn outcome(what: Outcome) -> (Color, &'static str) {
    match what {
        Outcome::Never => (tone(FAINT), "Noch nie"),
        Outcome::Good => (tone(ON), "Fertig"),
        Outcome::Bad => (tone(DANGER), "Fehler"),
        Outcome::Stopped => (tone(MUTED), "Beendet"),
        Outcome::Waiting => (tone(CAUTION), "Wartet"),
    }
}
fn ended(line: &Line) -> (Color, &'static str) {
    outcome(if line.failed > 0 { Outcome::Bad } else if line.stopped { Outcome::Stopped } else { Outcome::Good })
}
fn begins(one: &Told) -> String {
    one.auto.flow.start().map_or("Kein Auslöser".into(), |start| match start.kind {
        // Dort steht „du“, hier geht es vielleicht um jemand anderen.
        ablauf::Kind::Logon => "Bei der Anmeldung".into(),
        ablauf::Kind::Hand => "Nur von Hand".into(),
        ablauf::Kind::Drive => "Neuer Datenträger".into(),
        _ => start.about(),
    })
}
impl State {
    pub fn draw(&mut self, image: &mut Surface, cache: &mut TextCache) {
        let mut base = core::mem::take(&mut self.base);
        self.mark = base.tint.map_or(crate::COLOR, readable);
        base.draw_bare(image, cache, ACCENT, |ui, size| self.page(ui, size));
        self.base = base;
        (self.scroll, self.side_scroll) = (self.scroll.clamp(0, self.most.0), self.side_scroll.clamp(0, self.most.1));
    }
    fn page(&mut self, ui: &mut View, (wide, high): (i32, i32)) {
        let has_side = wide >= BESIDE;
        self.narrow = !has_side;
        ui.canvas.fill(&Rect::sized(0, 0, wide + 1, high + 1), tone(FRAME));
        ui.sheet = tone(CANVAS);
        let shows_one = !has_side && self.detail && self.told().is_some();
        self.side = if has_side { wide - SIDE } else if shows_one { 0 } else { i32::MAX };
        // Links reicht die Fläche bis an die Leiste, dort malt das Admin Center weiter.
        let sheet = Rect::new(0, 0, if has_side { wide - SIDE } else { wide - 10 }, high - 10);
        ui.canvas.rounded(&sheet, 14, ui.sheet);
        if shows_one {
            ui.tool(sign::BACK, Rect::sized(PAD - 8, 20, 34, 34), Act::Back, false);
            ui.line(&BOLD, 22, PAD + 34, &Rect::sized(0, 20, wide, 34), "Automation", tone(INK));
            self.one(ui, &Rect::new(PAD, 66, (PAD + 480).min(sheet.right - PAD), sheet.bottom));
        } else {
            self.main(ui, &sheet);
            if has_side {
                self.one(ui, &Rect::new(sheet.right + 16, 18, wide - 16, high - 10));
            }
        }
        if let Some(text) = &self.note {
            let lines = wrap(&NORMAL, 14, (wide - 80).clamp(120, 620) - 32, text);
            let width = lines.iter().map(|line| NORMAL.width(line, 14)).max().unwrap_or(0) + 32;
            let tall = 24 + 21 * lines.len() as i32;
            let area = Rect::sized((wide - width) / 2, high - 26 - tall, width, tall);
            ui.raised(&area, 12);
            for (at, line) in lines.iter().enumerate() {
                ui.line(&NORMAL, 14, area.left + 16, &Rect::sized(0, area.top + 12 + 21 * at as i32, 1, 21), line, tone(INK));
            }
        }
    }
    fn main(&mut self, ui: &mut View, sheet: &Rect) {
        let (left, right) = (sheet.left + PAD, sheet.right - PAD);
        let head = Rect::sized(left, 20, right - left, 34);
        let color = self.mark;
        let back = if self.alone { 40 } else { 0 };
        if self.alone {
            ui.tool(sign::BACK, Rect::sized(left - 8, head.top, 34, 34), Act::Back, false);
        }
        // Ganz schmal ist nur für den Namen Platz.
        let wide = right - left >= 560;
        if wide {
            let mark = Rect::sized(left + back, head.top - 1, 36, 36);
            ui.plate(&mark, 10, (color, 255), (mix(color, 0, 40), 255), Some(Shadow { color, alpha: 90, blur: 16, down: 3 }));
            ui.sign(signs::FLOW, &mark, 23, WHITE);
        }
        ui.line(&BOLD, if right - left < 440 { 18 } else { 22 }, left + back + if wide { 50 } else { 0 }, &head, "Automationen", tone(INK));
        let tabs = [("Alle", Tab::All), ("An", Tab::On), ("Probleme", Tab::Failed)];
        ui.choice(Rect::sized(left, 68, (right - left).min(330), 34), &tabs.map(|(name, tab)| (name, Act::Tab(tab))), tabs.iter().position(|one| one.1 == self.tab).unwrap_or(0));
        let area = Rect::new(sheet.left, 112, sheet.right, sheet.bottom);
        let top = area.top + 4 - self.scroll;
        let mut end = top;
        inside(ui, &area, |ui| {
            end = self.list(ui, left, right, top);
            if self.hidden > 0 {
                end = self.others(ui, left, right, end + 14);
            }
        });
        self.most.0 = (end + self.scroll + 20 - area.bottom).max(0);
    }
    /// Hinweis auf Konten, in deren Ordner nur ein Administrator sieht
    fn others(&self, ui: &mut View, left: i32, right: i32, top: i32) -> i32 {
        let label = "Als Administrator öffnen";
        let button = BOLD.width(label, 13) + 32;
        let beside = right - left >= 560;
        let lines = wrap(&NORMAL, 14, right - left - 66 - if beside { button + 16 } else { 0 }, "Was andere Konten eingerichtet haben, sieht nur ein Administrator.");
        let text = 21 * lines.len() as i32;
        let area = Rect::new(left, top, right, top + if beside { (text + 28).max(60) } else { text + 76 });
        ui.card(&area, 14);
        let from = if beside { top + (area.height() - text) / 2 } else { top + 14 };
        ui.sign(sign::LOCK, &Rect::sized(left + 14, from, 28, text), 19, tone(MUTED));
        for (at, line) in lines.iter().enumerate() {
            ui.line(&NORMAL, 14, left + 50, &Rect::sized(0, from + 21 * at as i32, 1, 21), line, tone(INK));
        }
        let place = if beside { Rect::sized(right - 14 - button, top + (area.height() - 34) / 2, button, 34) } else { Rect::sized(left + 50, area.bottom - 48, button, 34) };
        ui.button(place, label, Act::Elevate, false);
        area.bottom
    }
    fn list(&self, ui: &mut View, left: i32, right: i32, top: i32) -> i32 {
        let shown: Vec<&Told> = self.shown().collect();
        let wide = right - left;
        if shown.is_empty() {
            let text = match (self.loaded, self.tab) {
                (false, _) => "Einen Moment …",
                (_, Tab::Failed) => "Alles in Ordnung. Zuletzt ging nichts schief.",
                (_, Tab::On) if !self.all.is_empty() => "Gerade ist keine eingeschaltet.",
                _ => "Noch keine Automation. Gebaut werden sie im Programm „Automationen“.",
            };
            let lines = wrap(&NORMAL, 14, wide - 60, text);
            let area = Rect::new(left, top, right, top + 116 + 21 * lines.len() as i32);
            ui.card(&area, 14);
            ui.sign(if self.loaded && self.tab == Tab::Failed { sign::CHECK } else { signs::FLOW }, &Rect::sized(left, top + 24, wide, 44), 40, tone(FAINT));
            for (at, line) in lines.iter().enumerate() {
                ui.middle(&NORMAL, 14, &Rect::sized(left, top + 84 + 21 * at as i32, wide, 21), line, tone(MUTED));
            }
            return area.bottom;
        }
        let full = wide >= 620;
        let room = wide - 60;
        let columns = if full { [left + 16, left + 16 + room * 48 / 100, left + 16 + room * 64 / 100, left + 16 + room * 83 / 100] } else { [left + 16, 0, 0, right - 160] };
        let area = Rect::sized(left, top, wide, 38 + ROW * shown.len() as i32);
        ui.card(&area, 14);
        let head = Rect::sized(left, top, wide, 38);
        for (x, text) in columns.into_iter().zip(["Automation", "Konto", "Zuletzt", "Ergebnis"]).filter(|one| one.0 != 0) {
            ui.line(&BOLD, 13, x, &head, text, tone(MUTED));
        }
        for (at, one) in shown.iter().enumerate() {
            let row = Rect::sized(left, top + 38 + ROW * at as i32, wide, ROW);
            let act = Act::Choose(one.key());
            let is_last = at + 1 == shown.len();
            if self.chosen == Some(one.key()) && !self.narrow {
                // Die letzte Zeile folgt der runden Ecke der Karte.
                ui.canvas.rounded(&row, if is_last { 14 } else { 0 }, tone(SELECTED));
                if is_last {
                    ui.canvas.fill(&Rect { bottom: row.top + 20, ..row }, tone(SELECTED));
                }
            } else {
                ui.hover(&row, if is_last { 14 } else { 0 }, act);
            }
            ui.canvas.fill(&Rect { bottom: row.top + 1, ..row }, tone(HAIRLINE));
            ui.hit(row, act);
            let ink = tone(if one.auto.on { INK } else { MUTED });
            icon(ui, &Rect::sized(columns[0], row.top + 13, 30, 30), one);
            let x = columns[0] + 42;
            let end = if full { columns[1] } else { columns[3] } - x - 12;
            ui.within(&BOLD, 14, x, &Rect::sized(x, row.top + 8, 1, 21), end, one.name(), ink);
            ui.within(&NORMAL, 13, x, &Rect::sized(x, row.top + 29, 1, 19), end, &if full { begins(one) } else { one.who.clone() }, tone(MUTED));
            if full {
                ui.within(&NORMAL, 14, columns[1], &row, columns[2] - columns[1] - 12, &one.who, ink);
                ui.within(&NORMAL, 14, columns[2], &row, columns[3] - columns[2] - 12, &one.history.first().map_or("Noch nie".into(), |line| moment(line.start, self.now)), ink);
            }
            let what = one.outcome();
            if what != Outcome::Never {
                let (color, text) = outcome(what);
                ui.canvas.dot((columns[3] * 256 + 1100, (row.top + ROW / 2) * 256), 1120, color, if one.auto.on { 255 } else { 110 });
                ui.within(&NORMAL, 14, columns[3] + 16, &row, right - 72 - columns[3] - 16, text, ink);
            }
            switch(ui, right - 60, row.top + ROW / 2, one.auto.on, Act::Switch(one.key()));
        }
        area.bottom
    }
    /// Die gewählte Automation
    fn one(&mut self, ui: &mut View, area: &Rect) {
        self.most.1 = 0;
        let Some(one) = self.told().cloned() else { return };
        let room = Rect::new(area.left - 8, area.top, area.right + 8, area.bottom);
        let (left, wide) = (area.left, area.width());
        let mut y = area.top - self.side_scroll + 4;
        let label = |ui: &mut View, y: &mut i32, text: &str| {
            ui.line(&BOLD, 13, left, &Rect::sized(left, *y, wide, 24), text, tone(MUTED));
            *y += 28;
        };
        inside(ui, &room, |ui| {
            icon(ui, &Rect::sized(left, y + 1, 36, 36), &one);
            ui.within(&BOLD, 16, left + 48, &Rect::sized(left, y, wide, 38), wide - 108, one.name(), tone(INK));
            switch(ui, left + wide - 44, y + 19, one.auto.on, Act::Switch(one.key()));
            y += 52;
            if one.own {
                ui.button(Rect::sized(left, y, wide, 36), "In Automationen öffnen", Act::Open, false);
                y += 48;
            }
            let missing = one.auto.missing();
            if let Some((_, problem)) = one.auto.flow.problem() {
                y = hint(ui, left, y, wide, &format!("Sie ist noch nicht fertig gebaut: {problem}."), tone(CAUTION)) + 8;
            } else if !missing.is_empty() {
                let text = if one.own { "Sie läuft erst, wenn du ihr in „Automationen“ erlaubst, was unten einen Punkt hat.".into() } else { format!("Sie läuft erst, wenn {} ihr erlaubt, was unten einen Punkt hat.", one.who) };
                y = hint(ui, left, y, wide, &text, tone(CAUTION)) + 8;
            }
            let facts = [("Konto", one.who.clone()), ("Startet", begins(&one)), ("Läufe", one.auto.runs.to_string())];
            let card = Rect::sized(left, y, wide, 10 + 34 * facts.len() as i32);
            ui.card(&card, 12);
            for (at, (name, value)) in facts.iter().enumerate() {
                let row = Rect::sized(left + 13, y + 5 + 34 * at as i32, wide - 26, 34);
                if at > 0 {
                    ui.canvas.fill(&Rect { bottom: row.top + 1, ..row }, tone(HAIRLINE));
                }
                let from = ui.line(&NORMAL, 14, row.left, &row, name, tone(MUTED)) + 14;
                let width = NORMAL.width(value, 14).min(row.right - from);
                ui.within(&NORMAL, 14, row.right - width, &row, width, value, tone(INK));
            }
            y = card.bottom + 14;
            if let Some(line) = one.history.first().filter(|line| line.failed > 0 && !line.text.is_empty()) {
                label(ui, &mut y, "Was schiefging");
                let lines = wrap(&NORMAL, 14, wide - 28, &line.text);
                let more = if line.failed > 1 { 22 } else { 0 };
                let card = Rect::sized(left, y, wide, 20 + 21 * lines.len() as i32 + more);
                ui.card(&card, 12);
                for (at, text) in lines.iter().enumerate() {
                    ui.line(&NORMAL, 14, left + 14, &Rect::sized(left, y + 10 + 21 * at as i32, wide, 21), text, tone(INK));
                }
                if more > 0 {
                    let text = if line.failed == 2 { "Dazu ein weiterer Fehler".into() } else { format!("Dazu {} weitere Fehler", line.failed - 1) };
                    ui.line(&NORMAL, 13, left + 14, &Rect::sized(left, card.bottom - 31, wide, 21), &text, tone(MUTED));
                }
                y = card.bottom + 14;
            }
            let rights = one.auto.flow.rights();
            if !rights.is_empty() {
                label(ui, &mut y, "Darf");
                let texts: Vec<Vec<String>> = rights.iter().map(|right| wrap(&NORMAL, 14, wide - 54, right)).collect();
                let card = Rect::sized(left, y, wide, 12 + texts.iter().map(|lines| 10 + 20 * lines.len() as i32).sum::<i32>());
                ui.card(&card, 12);
                let mut top = y + 6;
                for (right, lines) in rights.iter().zip(texts) {
                    let mark = Rect::sized(left + 11, top + 5, 20, 20);
                    if missing.contains(right) { ui.canvas.rounded(&Rect::sized(mark.left + 7, mark.top + 7, 7, 7), 3, tone(CAUTION)) } else { ui.sign(sign::CHECK, &mark, 17, tone(ON)) }
                    for (at, text) in lines.iter().enumerate() {
                        ui.line(&NORMAL, 14, left + 40, &Rect::sized(left, top + 5 + 20 * at as i32, wide, 20), text, tone(INK));
                    }
                    top += 10 + 20 * lines.len() as i32;
                }
                y = card.bottom + 14;
            }
            if !one.history.is_empty() {
                label(ui, &mut y, "Letzte Läufe");
                let shown: Vec<&Line> = one.history.iter().take(if self.more { 10 } else { 3 }).collect();
                let card = Rect::sized(left, y, wide, 12 + 33 * shown.len() as i32);
                ui.card(&card, 12);
                for (at, line) in shown.iter().enumerate() {
                    let row = Rect::sized(left + 13, y + 6 + 33 * at as i32, wide - 26, 33);
                    if at > 0 {
                        ui.canvas.fill(&Rect { bottom: row.top + 1, ..row }, tone(HAIRLINE));
                    }
                    ui.line(&NORMAL, 14, row.left, &row, &moment(line.start, self.now), tone(MUTED));
                    let (color, text) = ended(line);
                    let text = if self.more { format!("{text}, {}", duration(line.took)) } else { text.into() };
                    ui.right(&NORMAL, 14, &row, &text, tone(INK));
                    ui.canvas.dot(((row.right - NORMAL.width(&text, 14) - 12) * 256, (row.top + 17) * 256), 1120, color, 255);
                }
                y = card.bottom + 8;
                let text = if self.more { "Weniger anzeigen" } else { "Mehr anzeigen" };
                let place = Rect::sized(left - 8, y, BOLD.width(text, 13) + 16, 28);
                ui.hover(&place, 8, Act::More);
                ui.middle(&BOLD, 13, &place, text, ui.link);
                ui.hit(place, Act::More);
                y += 34;
            }
            y += 14;
        });
        self.most.1 = (y + self.side_scroll - room.bottom).max(0);
    }
}
