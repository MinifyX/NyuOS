// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeichnet die Seite: links die Liste, rechts die gewählte Aufgabe. Im schmalen Fenster ist nur eins davon zu sehen.
use crate::state::{name, Act, Field, Line, Only, State, Tab, RUNNING, WAITING};
use alloc::{format, string::String, vec::Vec};
use aufgaben::{edit::Plan, words::{self, End}};
use blatt::{parts::{hint, inside, pick, switch}, ui::wrap, Ui};
use grafik::{is_dark, mix, plate::Shadow, readable, sign, theme::*, tone, Color, Rect, Surface, TextCache, BOLD, NORMAL};

type View<'a, 'b> = Ui<'a, 'b, Act>;
const SIDE: i32 = 334;
const BESIDE: i32 = 900;
const PAD: i32 = 24;
const PAINTS: [Color; 6] = [0xe58a2b, 0x2f8fe0, 0x1f9d76, 0x8a5ce6, 0x1597a5, 0xe8628f];
const WEEK: [(&str, u8); 7] = [("Mo", 1), ("Di", 2), ("Mi", 3), ("Do", 4), ("Fr", 5), ("Sa", 6), ("So", 0)];

fn icon(ui: &mut View, area: &Rect, line: &Line) {
    let color = PAINTS[line.name().bytes().fold(0usize, |sum, byte| sum.wrapping_mul(31).wrapping_add(byte.into())) % PAINTS.len()];
    ui.plate(area, area.width() / 4, (color, 255), (mix(color, 0, 40), 255), Some(Shadow { color, alpha: 70, blur: 5, down: 2 }));
    let program = line.task.commands.first().map_or(String::new(), |command| name(&command.path).to_lowercase());
    let sign = if line.name().to_lowercase().contains("update") { sign::RESTART } else if matches!(&program[..], "cmd.exe" | "powershell.exe" | "pwsh.exe") { sign::CONSOLE } else { sign::TIMER };
    ui.sign(sign, area, area.width() * 5 / 8, WHITE);
}
/// Farbe des Punkts und der Text dahinter
fn outcome(line: &Line) -> (Color, &'static str) {
    match line.told.state {
        RUNNING => (0x2f8fe0, "Läuft"),
        WAITING => (tone(CAUTION), "Wartet"),
        _ => ended(line.told.result),
    }
}
fn ended(result: u32) -> (Color, &'static str) {
    match words::end(result) {
        End::Never => (tone(FAINT), "Noch nie"),
        End::Good => (tone(ON), "Fertig"),
        End::Bad => (tone(DANGER), "Fehler"),
        End::Stopped => (tone(MUTED), "Beendet"),
    }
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
        let shows_task = !has_side && self.detail && self.line().is_some();
        self.side = if has_side { wide - SIDE } else if shows_task { 0 } else { i32::MAX };
        // Links reicht die Fläche bis an die Leiste, dort malt das Admin Center weiter.
        let sheet = Rect::new(0, 0, if has_side { wide - SIDE } else { wide - 10 }, high - 10);
        ui.canvas.rounded(&sheet, 14, ui.sheet);
        if shows_task {
            ui.tool(sign::BACK, Rect::sized(PAD - 8, 20, 34, 34), Act::Back, false);
            ui.line(&BOLD, 22, PAD + 34, &Rect::sized(0, 20, wide, 34), "Aufgabe", tone(INK));
            self.task(ui, &Rect::new(PAD, 66, (PAD + 480).min(sheet.right - PAD), sheet.bottom));
        } else {
            self.main(ui, &sheet);
            if has_side {
                self.task(ui, &Rect::new(sheet.right + 16, 18, wide - 16, high - 10));
            }
        }
        if let Some((text, gone)) = &self.note {
            let undo = if gone.is_some() { 104 } else { 0 };
            let lines = wrap(&NORMAL, 14, (wide - 80).clamp(120, 620) - undo - 32, text);
            let width = lines.iter().map(|line| NORMAL.width(line, 14)).max().unwrap_or(0) + 32 + undo;
            let tall = 24 + 21 * lines.len() as i32;
            let area = Rect::sized((wide - width) / 2, high - 26 - tall, width, tall);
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
        let mark = Rect::sized(left + back, head.top - 1, 36, 36);
        if wide {
            ui.plate(&mark, 10, (color, 255), (mix(color, 0, 40), 255), Some(Shadow { color, alpha: 90, blur: 16, down: 3 }));
            ui.sign(sign::TIMER, &mark, 23, WHITE);
        }
        ui.line(&BOLD, if right - left < 440 { 18 } else { 22 }, left + back + if wide { 50 } else { 0 }, &head, "Aufgabenplaner", tone(INK));
        let new = if right - left < 440 { Rect::new(right - 38, head.top, right, head.bottom) } else { Rect::new(right - 144, head.top, right, head.bottom) };
        let place = ui.key(new, 9, Act::New, ui.fill);
        if new.width() < 60 {
            ui.sign(sign::PLUS, &place, 16, WHITE);
        } else {
            ui.sign(sign::PLUS, &Rect::sized(place.left + 8, place.top, 20, place.height()), 15, WHITE);
            ui.line(&BOLD, 13, place.left + 33, &place, "Neue Aufgabe", WHITE);
        }
        ui.button(Rect::new(new.left - 106, head.top, new.left - 8, head.bottom), "Einlesen …", Act::Load, false);
        let tabs = [("Alle", Tab::All), ("Eigene", Tab::Own), ("Programme", Tab::Programs)];
        ui.choice(Rect::sized(left, 68, (right - left).min(330), 34), &tabs.map(|(name, tab)| (name, Act::Tab(tab))), tabs.iter().position(|one| one.1 == self.tab).unwrap_or(0));
        let area = Rect::new(sheet.left, 112, sheet.right, sheet.bottom);
        let top = area.top + 4 - self.scroll;
        let mut end = top;
        inside(ui, &area, |ui| end = self.list(ui, left, right, top));
        self.most.0 = (end + self.scroll + 20 - area.bottom).max(0);
    }
    fn list(&self, ui: &mut View, left: i32, right: i32, top: i32) -> i32 {
        let shown: Vec<&Line> = self.shown().collect();
        let wide = right - left;
        if shown.is_empty() {
            let text = match (self.loaded, self.tab) {
                (false, _) => "Einen Moment …",
                (_, Tab::Programs) => "Noch hat kein Programm eine Aufgabe eingerichtet.",
                _ => "Noch keine eigene Aufgabe. „Neue Aufgabe“ startet ein Programm von selbst, wann du willst.",
            };
            let lines = wrap(&NORMAL, 14, wide - 60, text);
            let area = Rect::new(left, top, right, top + 116 + 21 * lines.len() as i32);
            ui.card(&area, 14);
            ui.sign(sign::TIMER, &Rect::sized(left, top + 24, wide, 44), 40, tone(FAINT));
            for (at, line) in lines.iter().enumerate() {
                ui.middle(&NORMAL, 14, &Rect::sized(left, top + 84 + 21 * at as i32, wide, 21), line, tone(MUTED));
            }
            return area.bottom;
        }
        let full = wide >= 620;
        let room = wide - 60;
        let columns = if full { [left + 16, left + 16 + room * 36 / 100, left + 16 + room * 64 / 100, left + 16 + room * 83 / 100] } else { [left + 16, 0, 0, right - 160] };
        let area = Rect::sized(left, top, wide, 38 + 56 * shown.len() as i32);
        ui.card(&area, 14);
        let head = Rect::sized(left, top, wide, 38);
        for (x, text) in columns.into_iter().zip(["Aufgabe", "Wann", "Zuletzt", "Ergebnis"]).filter(|one| one.0 != 0) {
            ui.line(&BOLD, 13, x, &head, text, tone(MUTED));
        }
        for (at, line) in shown.iter().enumerate() {
            let row = Rect::sized(left, top + 38 + 56 * at as i32, wide, 56);
            let act = Act::Task(line.key());
            let is_last = at + 1 == shown.len();
            if self.chosen.as_ref() == Some(&line.told.path) && !self.narrow {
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
            let ink = tone(if line.task.enabled { INK } else { MUTED });
            icon(ui, &Rect::sized(columns[0], row.top + 13, 30, 30), line);
            let when = words::when(&line.task, self.zone);
            let x = columns[0] + 42;
            let (color, text) = outcome(line);
            if full {
                ui.within(&BOLD, 14, x, &row, columns[1] - x - 12, line.name(), ink);
                ui.within(&NORMAL, 14, columns[1], &row, columns[2] - columns[1] - 12, &when, ink);
                ui.within(&NORMAL, 14, columns[2], &row, columns[3] - columns[2] - 12, &words::moment(line.told.last, self.now), ink);
            } else {
                ui.within(&BOLD, 14, x, &Rect::sized(x, row.top + 8, 1, 21), columns[3] - x - 12, line.name(), ink);
                ui.within(&NORMAL, 13, x, &Rect::sized(x, row.top + 29, 1, 19), columns[3] - x - 12, &when, tone(MUTED));
            }
            if words::end(line.told.result) != End::Never || line.told.state == RUNNING || line.told.state == WAITING {
                ui.canvas.dot((columns[3] * 256 + 1100, (row.top + 28) * 256), 1120, color, if line.task.enabled { 255 } else { 110 });
                ui.within(&NORMAL, 14, columns[3] + 16, &row, right - 72 - columns[3] - 16, text, ink);
            }
            if line.told.managed {
                switch(ui, right - 60, row.top + 28, line.task.enabled, Act::Switch(line.key()));
            } else {
                ui.sign(sign::LOCK, &Rect::sized(right - 60, row.top + 11, 44, 34), 18, tone(FAINT));
            }
        }
        area.bottom
    }
    fn field(&self, ui: &mut View, area: Rect, field: Field, hint: &str) {
        self.entries[field as usize].draw(ui, area, Act::Field(field), &self.style(field), hint);
    }
    /// Die gewählte Aufgabe
    fn task(&mut self, ui: &mut View, area: &Rect) {
        self.most.1 = 0;
        let Some(line) = self.line().cloned() else { return };
        let task = &line.task;
        let managed = line.told.managed;
        let room = Rect::new(area.left - 8, area.top, area.right + 8, area.bottom);
        let (left, wide) = (area.left, area.width());
        let mut y = area.top - self.side_scroll + 4;
        let label = |ui: &mut View, y: &mut i32, text: &str| {
            ui.line(&BOLD, 13, left, &Rect::sized(left, *y, wide, 24), text, tone(MUTED));
            *y += 28;
        };
        // Was sich nicht ändern lässt, steht auf einer ruhigen Fläche statt in einem Feld.
        let fixed = |ui: &mut View, y: &mut i32, text: &str| {
            let lines = wrap(&NORMAL, 14, wide - 24, text);
            let area = Rect::sized(left, *y, wide, 17 + 21 * lines.len() as i32);
            ui.card(&area, 9);
            for (at, line) in lines.iter().enumerate() {
                ui.line(&NORMAL, 14, left + 12, &Rect::sized(left, area.top + 8 + 21 * at as i32, wide, 21), line, tone(INK));
            }
            *y = area.bottom + 10;
        };
        inside(ui, &room, |ui| {
            icon(ui, &Rect::sized(left, y + 1, 36, 36), &line);
            if managed {
                self.field(ui, Rect::sized(left + 46, y, wide - 46, 38), Field::Name, "Name");
            } else {
                ui.within(&BOLD, 14, left + 48, &Rect::sized(left, y, wide, 38), wide - 48, line.name(), tone(INK));
            }
            y += 52;
            if managed {
                let runs = matches!(line.told.state, RUNNING | WAITING);
                let start = Rect::sized(left, y, wide - 54, 36);
                let place = ui.key(start, 9, if runs { Act::Stop } else { Act::Start }, ui.fill);
                let text = if runs { "Beenden" } else { "Jetzt starten" };
                let width = BOLD.width(text, 14) + 26;
                let x = place.left + (place.width() - width) / 2;
                ui.sign(if runs { blatt::ui::CROSS } else { sign::PLAY }, &Rect::sized(x - 2, place.top, 20, place.height()), 16, WHITE);
                ui.line(&BOLD, 14, x + 26, &place, text, WHITE);
            } else {
                ui.button(Rect::sized(left, y, wide - 54, 36), "Als Administrator öffnen", Act::Elevate, false);
            }
            let more = ui.key(Rect::sized(left + wide - 46, y, 46, 36), 9, Act::Menu, tone(if is_dark() { ELEVATED } else { SURFACE }));
            ui.sign(sign::MORE, &more, 18, tone(INK));
            y += 46;
            if line.told.state == WAITING {
                y = hint(ui, left, y, wide, "Sie ist dran, wartet aber noch, bis alles unter „Nur, wenn“ passt.", tone(MUTED)) + 8;
            } else if !managed {
                y = hint(ui, left, y, wide, "Diese Aufgabe gilt für den ganzen PC oder für jemand anderen. Ändern darf sie nur ein Administrator.", tone(MUTED)) + 8;
            }
            if line.is_automation() {
                ui.button(Rect::sized(left, y, wide, 36), "In Automationen öffnen", Act::Automation, false);
                y = hint(ui, left, y + 44, wide, "Diese Aufgabe gehört zu einer Automation. Ändere sie dort, sonst passt beides nicht mehr zusammen.", tone(MUTED)) + 8;
            }
            if !task.description.is_empty() {
                y = hint(ui, left, y, wide, &task.description, tone(MUTED)) + 8;
            }
            label(ui, &mut y, "Auslöser");
            let plan = line.plan(self.zone);
            if managed {
                let text = match plan {
                    Some(Plan::Weekly(..)) => "An Wochentagen".into(),
                    Some(Plan::Monthly(..)) => "Einmal im Monat".into(),
                    Some(Plan::Daily(_)) => "Täglich".into(),
                    Some(Plan::Once(_)) => "Nur einmal".into(),
                    _ => words::when(task, self.zone),
                };
                pick(ui, Rect::sized(left, y, wide, 38), &text, Act::When);
                y += 46;
                if let Some(Plan::Weekly(_, days)) = plan {
                    let one = (wide - 6 * 6) / 7;
                    for (at, (name, day)) in WEEK.into_iter().enumerate() {
                        let on = days >> day & 1 == 1;
                        let place = ui.key(Rect::sized(left + (one + 6) * at as i32, y, one, 34), 9, Act::Weekday(day), if on { ui.fill } else { tone(if is_dark() { ELEVATED } else { SURFACE }) });
                        ui.middle(&BOLD, 13, &place, name, if on { WHITE } else { tone(INK) });
                    }
                    y += 42;
                }
                if plan.and_then(Plan::start).is_some() {
                    let day = match plan {
                        Some(Plan::Once(_)) => Some(("Am", "31.12.2026", 120)),
                        Some(Plan::Monthly(..)) => Some(("Am Tag", "15", 60)),
                        _ => None,
                    };
                    let row = Rect::sized(left, y, wide, 38);
                    let mut x = left;
                    if let Some((before, hint, width)) = day {
                        x = ui.line(&NORMAL, 14, x, &row, before, tone(INK)) + 10;
                        self.field(ui, Rect::sized(x, y, width, 38), Field::Day, hint);
                        x += width + 12;
                    }
                    x = ui.line(&NORMAL, 14, x, &row, "um", tone(INK)) + 10;
                    self.field(ui, Rect::sized(x, y, 76, 38), Field::Time, "20:00");
                    y += 46;
                }
                if let Some(Plan::Monthly(_, 29..)) = plan {
                    y = hint(ui, left, y - 2, wide, "In kürzeren Monaten fällt sie aus.", tone(MUTED)) + 6;
                }
            } else {
                let texts: Vec<String> = task.triggers.iter().filter(|one| one.enabled).map(|one| words::trigger(one, self.zone)).collect();
                fixed(ui, &mut y, &if texts.is_empty() { "Nur von Hand".into() } else { texts.join(". ") });
            }
            if line.told.next != 0 {
                y = hint(ui, left, y - 2, wide, &format!("Nächstes Mal: {}", words::moment(line.told.next, self.now)), tone(MUTED)) + 6;
            } else if matches!(plan, Some(Plan::Once(start)) if start <= self.now) {
                y = hint(ui, left, y - 2, wide, "Dieser Zeitpunkt ist schon vorbei.", tone(CAUTION)) + 6;
            }
            label(ui, &mut y, "Startet");
            let command = task.commands.first();
            let program = command.map_or("Nichts", |command| name(command.path.trim_matches('"')));
            let program = if task.commands.len() > 1 { format!("{program} und {} weitere", task.commands.len() - 1) } else { program.into() };
            // Mehrere Programme gehen hier nur gemeinsam, sonst verschwänden die übrigen.
            if managed && task.commands.len() <= 1 {
                pick(ui, Rect::sized(left, y, wide, 38), &program, Act::Program);
                y += 46;
                self.field(ui, Rect::sized(left, y, wide, 38), Field::Words, "Angaben für das Programm");
                y += 48;
            } else {
                fixed(ui, &mut y, &program);
            }
            label(ui, &mut y, "Nur, wenn");
            for (text, only, on) in [("Am Strom", Only::Power, task.power), ("Netzwerk da", Only::Network, task.network), ("Gerade nichts los ist", Only::Idle, task.idle)] {
                let row = Rect::sized(left, y, wide, 36);
                ui.line(&NORMAL, 14, left, &row, text, tone(INK));
                if managed {
                    switch(ui, left + wide - 44, y + 18, on, Act::Only(only));
                } else {
                    ui.right(&NORMAL, 14, &row, if on { "Ja" } else { "Nein" }, tone(MUTED));
                }
                y += 38;
            }
            y += 4;
            label(ui, &mut y, "Läuft als");
            if managed && self.admin && !task.user.as_deref().is_some_and(|user| !user.starts_with("S-1-5-21-")) {
                fixed(ui, &mut y, &line.told.who);
                ui.line(&NORMAL, 14, left, &Rect::sized(left, y - 4, wide, 36), "Mit Administratorrechten", tone(INK));
                switch(ui, left + wide - 44, y + 14, task.highest, Act::Highest);
                y += 38;
            } else {
                let of_system = task.user.as_deref().is_some_and(|user| user.starts_with("S-1-5-1") || user == "S-1-5-20");
                let rights = if of_system { "" } else if task.highest { ", mit Administratorrechten" } else { ", ohne Administratorrechte" };
                fixed(ui, &mut y, &format!("{}{rights}", line.told.who));
            }
            if !line.told.history.is_empty() {
                label(ui, &mut y, "Letzte Läufe");
                let shown: Vec<(i64, u32)> = line.told.history.iter().rev().take(if self.more { 10 } else { 3 }).copied().collect();
                let area = Rect::sized(left, y, wide, 12 + 33 * shown.len() as i32);
                ui.card(&area, 12);
                for (at, (time, result)) in shown.iter().enumerate() {
                    let row = Rect::sized(left + 13, y + 6 + 33 * at as i32, wide - 26, 33);
                    if at > 0 {
                        ui.canvas.fill(&Rect { bottom: row.top + 1, ..row }, tone(HAIRLINE));
                    }
                    ui.line(&NORMAL, 14, row.left, &row, &words::moment(*time, self.now), tone(MUTED));
                    let (color, text) = ended(*result);
                    let text = if self.more && words::end(*result) == End::Bad { format!("{text} {}", words::code(*result)) } else { text.into() };
                    ui.right(&NORMAL, 14, &row, &text, tone(INK));
                    ui.canvas.dot(((row.right - NORMAL.width(&text, 14) - 12) * 256, (row.top + 17) * 256), 1120, color, 255);
                }
                y = area.bottom + 8;
                if self.more || line.told.history.len() > 3 || shown.iter().any(|run| words::end(run.1) == End::Bad) {
                    let text = if self.more { "Weniger anzeigen" } else { "Mehr anzeigen" };
                    let place = Rect::sized(left - 8, y, BOLD.width(text, 13) + 16, 28);
                    ui.hover(&place, 8, Act::More);
                    ui.middle(&BOLD, 13, &place, text, ui.link);
                    ui.hit(place, Act::More);
                    y += 34;
                }
            }
            y += 14;
        });
        self.most.1 = (y + self.side_scroll - room.bottom).max(0);
    }
}
