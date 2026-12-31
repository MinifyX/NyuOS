// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeichnet die Seite: links die Liste, rechts das Gewählte. Im schmalen Fenster ist nur eins davon zu sehen.
use crate::state::{folders, is_fixed, is_path, Act, Field, Kind, Row, State};
use alloc::{format, string::String};
use blatt::{parts::{hint, inside, switch}, ui::{wrap, CROSS}, Ui};
use grafik::{mix, plate::Shadow, readable, sign::{self, Stroke}, theme::*, tone, Rect, Surface, TextCache, BOLD, NORMAL};

type View<'a, 'b> = Ui<'a, 'b, Act>;
const SIDE: i32 = 334;
const BESIDE: i32 = 900;
const PAD: i32 = 24;
const ROW: i32 = 56;
const ONLY: &str = "Programme mit Administratorrechten nehmen nur, was unter „Ganzer PC“ steht.";
/// Ein Prozentzeichen, so ruft man eine Variable.
const PERCENT: &[Stroke] = &[Stroke::Line(&[(146, 48), (54, 152)]), Stroke::Arc((62, 64), 20, 0, 360), Stroke::Arc((138, 136), 20, 0, 360)];
/// Ein Name führt zu einer Adresse, wie links in der Leiste des Admin Centers.
const NAMES: &[Stroke] = &[Stroke::Line(&[(38, 56), (162, 56)]), Stroke::Line(&[(38, 100), (82, 100)]), Stroke::Line(&[(103, 84), (119, 100), (103, 116)]), Stroke::Line(&[(132, 100), (162, 100)]), Stroke::Line(&[(38, 144), (162, 144)])];

fn sort(kind: Kind) -> (&'static [Stroke], grafik::Color) {
    if kind == Kind::Vars { (PERCENT, crate::VARS) } else { (NAMES, crate::HOSTS) }
}
impl State {
    fn icon(&self, ui: &mut View, area: &Rect, row: &Row) {
        let (mut strokes, mut color) = sort(self.kind);
        if self.kind == Kind::Vars && is_path(&row.name) {
            (strokes, color) = (sign::DIRECTORY, 0x2f8fe0);
        }
        if !row.on {
            color = 0x7c7a88;
        }
        ui.plate(area, area.width() / 4, (color, 255), (mix(color, 0, 40), 255), Some(Shadow { color, alpha: 70, blur: 5, down: 2 }));
        ui.sign(strokes, area, area.width() * 5 / 8, WHITE);
    }
    pub fn draw(&mut self, image: &mut Surface, cache: &mut TextCache) {
        let mut base = core::mem::take(&mut self.base);
        self.mark = readable(base.tint.unwrap_or(sort(self.kind).1));
        base.draw_bare(image, cache, ACCENT, |ui, size| self.page(ui, size));
        self.base = base;
        (self.scroll, self.side_scroll) = (self.scroll.clamp(0, self.most.0), self.side_scroll.clamp(0, self.most.1));
    }
    fn page(&mut self, ui: &mut View, (wide, high): (i32, i32)) {
        let has_side = wide >= BESIDE;
        self.narrow = !has_side;
        ui.canvas.fill(&Rect::sized(0, 0, wide + 1, high + 1), tone(FRAME));
        ui.sheet = tone(CANVAS);
        let shows_one = !has_side && self.detail && self.draft.is_some();
        self.side = if has_side { wide - SIDE } else if shows_one { 0 } else { i32::MAX };
        // Links reicht die Fläche bis an die Leiste, dort malt das Admin Center weiter.
        let sheet = Rect::new(0, 0, if has_side { wide - SIDE } else { wide - 10 }, high - 10);
        ui.canvas.rounded(&sheet, 14, ui.sheet);
        if shows_one {
            ui.tool(sign::BACK, Rect::sized(PAD - 8, 20, 34, 34), Act::Back, false);
            ui.line(&BOLD, 22, PAD + 34, &Rect::sized(0, 20, wide, 34), if self.kind == Kind::Vars { "Variable" } else { "Eintrag" }, tone(INK));
            self.one(ui, &Rect::new(PAD, 66, (PAD + 480).min(sheet.right - PAD), sheet.bottom));
        } else {
            self.main(ui, &sheet);
            if has_side {
                self.one(ui, &Rect::new(sheet.right + 16, 18, wide - 16, high - 10));
            }
        }
        if let Some((text, back)) = &self.note {
            let undo = if back.is_some() { 104 } else { 0 };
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
        let wide = right - left >= 560;
        if wide {
            let mark = Rect::sized(left + back, head.top - 1, 36, 36);
            ui.plate(&mark, 10, (color, 255), (mix(color, 0, 40), 255), Some(Shadow { color, alpha: 90, blur: 16, down: 3 }));
            ui.sign(sort(self.kind).0, &mark, 23, WHITE);
        }
        let title = if self.kind == Kind::Vars { "Umgebungsvariablen" } else { "Hosts-Datei" };
        ui.line(&BOLD, if right - left < 440 { 18 } else { 22 }, left + back + if wide { 50 } else { 0 }, &head, title, tone(INK));
        if self.may_change() {
            ui.button(Rect::sized(right - 84, head.top, 84, 34), "Neu", Act::New, true);
        }
        let mut top = 68;
        if self.kind == Kind::Vars {
            ui.choice(Rect::sized(left, top, (right - left).min(300), 34), &[("Mein Konto", Act::All(false)), ("Ganzer PC", Act::All(true))], usize::from(self.all));
            top += 44;
        }
        let area = Rect::new(sheet.left, top, sheet.right, sheet.bottom);
        let from = area.top + 4 - self.scroll;
        let mut end = from;
        inside(ui, &area, |ui| {
            let mut y = from;
            if !self.may_change() {
                y = self.locked(ui, left, right, y) + 14;
            }
            end = self.list_into(ui, left, right, y);
        });
        self.most.0 = (end + self.scroll + 20 - area.bottom).max(0);
    }
    /// Ansehen darf es jeder, ändern nur ein Administrator.
    fn locked(&self, ui: &mut View, left: i32, right: i32, top: i32) -> i32 {
        let label = "Als Administrator öffnen";
        let button = BOLD.width(label, 13) + 32;
        let beside = right - left >= 560;
        let lines = wrap(&NORMAL, 14, right - left - 66 - if beside { button + 16 } else { 0 }, "Das gilt für alle Konten. Ändern darf es nur ein Administrator.");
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
    fn list_into(&self, ui: &mut View, left: i32, right: i32, top: i32) -> i32 {
        let wide = right - left;
        if self.rows.is_empty() {
            let text = match (self.loaded, self.kind) {
                (false, _) => "Einen Moment …",
                (_, Kind::Vars) => "Noch keine eigenen Variablen. Programme lesen daraus zum Beispiel, wo ihre Werkzeuge liegen.",
                (_, Kind::Hosts) => "Noch keine Einträge. Hier gibst du einer Adresse einen eigenen Namen.",
            };
            let lines = wrap(&NORMAL, 14, wide - 60, text);
            let area = Rect::new(left, top, right, top + 116 + 21 * lines.len() as i32);
            ui.card(&area, 14);
            ui.sign(sort(self.kind).0, &Rect::sized(left, top + 24, wide, 44), 40, tone(FAINT));
            for (at, line) in lines.iter().enumerate() {
                ui.middle(&NORMAL, 14, &Rect::sized(left, top + 84 + 21 * at as i32, wide, 21), line, tone(MUTED));
            }
            return area.bottom;
        }
        let is_hosts = self.kind == Kind::Hosts;
        let area = Rect::sized(left, top, wide, ROW * self.rows.len() as i32);
        ui.card(&area, 14);
        for (at, row) in self.rows.iter().enumerate() {
            let place = Rect::sized(left, top + ROW * at as i32, wide, ROW);
            let act = Act::Row(row.id);
            let (first, last) = (at == 0, at + 1 == self.rows.len());
            let radius = if first || last { 14 } else { 0 };
            if self.chosen == Some(row.id) && !self.narrow {
                // Die erste und letzte Zeile folgen den runden Ecken der Karte.
                ui.canvas.rounded(&place, radius, tone(SELECTED));
                if radius != 0 && !(first && last) {
                    ui.canvas.fill(&if first { Rect { top: place.bottom - 20, ..place } } else { Rect { bottom: place.top + 20, ..place } }, tone(SELECTED));
                }
            } else {
                ui.hover(&place, radius, act);
            }
            if !first {
                ui.canvas.fill(&Rect { bottom: place.top + 1, ..place }, tone(HAIRLINE));
            }
            ui.hit(place, act);
            let ink = tone(if row.on { INK } else { MUTED });
            self.icon(ui, &Rect::sized(left + 16, place.top + 13, 30, 30), row);
            let x = left + 58;
            let end = right - if is_hosts { 72 } else { 16 };
            let half = if is_hosts && wide >= 560 && !row.note.is_empty() { (end - x) * 60 / 100 } else { end - x };
            ui.within(&BOLD, 14, x, &Rect::sized(x, place.top + 8, 1, 21), half - 12, &row.name, ink);
            let below = match folders(&row.value).len() {
                1 if is_path(&row.name) && !is_hosts => "Ein Ordner".into(),
                count if is_path(&row.name) && !is_hosts => format!("{count} Ordner"),
                _ => row.value.clone(),
            };
            ui.within(&NORMAL, 13, x, &Rect::sized(x, place.top + 29, 1, 19), half - 12, &below, tone(MUTED));
            if half < end - x {
                ui.within(&NORMAL, 14, x + half, &place, end - x - half - 8, &row.note, tone(MUTED));
            }
            if is_hosts {
                switch(ui, right - 60, place.top + ROW / 2, row.on, Act::Switch(row.id));
            }
        }
        area.bottom
    }
    fn field(&self, ui: &mut View, area: Rect, field: Field, hint: &str) {
        self.entries[field as usize].draw(ui, area, Act::Field(field), &self.style(field), hint);
    }
    /// Das Gewählte zum Ändern
    fn one(&mut self, ui: &mut View, area: &Rect) {
        self.most.1 = 0;
        let Some(draft) = self.draft.clone() else { return };
        let may = self.may_change();
        let bar = if may && self.is_changed() { 58 } else { 0 };
        let room = Rect::new(area.left - 8, area.top, area.right + 8, area.bottom - bar);
        let (left, wide) = (area.left, area.width());
        let mut y = area.top - self.side_scroll + 4;
        let problem = self.problem().filter(|_| self.is_changed());
        let label = |ui: &mut View, y: &mut i32, text: &str| {
            ui.line(&BOLD, 13, left, &Rect::sized(left, *y, wide, 24), text, tone(MUTED));
            *y += 28;
        };
        let wrong = |ui: &mut View, y: &mut i32, field: Field| {
            // Ein leeres neues Feld ist noch kein Fehler.
            if let Some((_, text)) = problem.as_ref().filter(|problem| problem.0 == field && !self.entries[field as usize].text.is_empty()) {
                *y = hint(ui, left, *y - 2, wide, text, tone(DANGER)) + 8;
            }
        };
        inside(ui, &room, |ui| {
            self.icon(ui, &Rect::sized(left, y + 1, 36, 36), &draft);
            let title = if draft.id == 0 { if self.kind == Kind::Vars { "Neue Variable" } else { "Neuer Eintrag" } } else { self.saved().map_or("", |row| &row.name) };
            ui.within(&BOLD, 16, left + 48, &Rect::sized(left, y, wide, 38), wide - 92, title, tone(INK));
            if may {
                ui.tool(sign::BIN, Rect::sized(left + wide - 36, y + 1, 36, 36), Act::Delete, false);
            }
            y += 52;
            if self.kind == Kind::Hosts {
                label(ui, &mut y, "Adresse");
                self.field(ui, Rect::sized(left, y, wide, 38), Field::Value, "192.168.1.20");
                y += 46;
                wrong(ui, &mut y, Field::Value);
                label(ui, &mut y, "Namen");
                self.field(ui, Rect::sized(left, y, wide, 38), Field::Name, "nas.example nas");
                y += 46;
                wrong(ui, &mut y, Field::Name);
                if let Some(name) = self.twice() {
                    y = hint(ui, left, y - 2, wide, &format!("„{name}“ steht noch in einer anderen Zeile. Dann gelten beide Adressen."), tone(CAUTION)) + 8;
                }
                label(ui, &mut y, "Notiz");
                self.field(ui, Rect::sized(left, y, wide, 38), Field::Note, "Wofür ist er da?");
                y += 52;
                y = hint(ui, left, y, wide, "Mehrere Namen trennst du mit einem Leerzeichen. Die Datei geht vor der Frage im Netz und gilt für alle Programme.", tone(MUTED)) + 12;
                return;
            }
            label(ui, &mut y, "Name");
            self.field(ui, Rect::sized(left, y, wide, 38), Field::Name, "JAVA_HOME");
            y += 46;
            wrong(ui, &mut y, Field::Name);
            if is_fixed(&draft.name) && problem.is_none() {
                y = hint(ui, left, y - 2, wide, "Diese Variable legt NyuOS selbst fest. Was hier steht, gilt nicht.", tone(CAUTION)) + 8;
            }
            if !is_path(&draft.name) {
                label(ui, &mut y, "Wert");
                self.field(ui, Rect::sized(left, y, wide, 38), Field::Value, r"C:\Programme\Java");
                y += 46;
                wrong(ui, &mut y, Field::Value);
                let filled = self.filled(&draft.value);
                if filled != draft.value {
                    label(ui, &mut y, "Ergibt");
                    y = hint(ui, left, y - 2, wide, &filled, tone(INK)) + 12;
                }
                if !self.all {
                    y = hint(ui, left, y, wide, ONLY, tone(MUTED)) + 12;
                }
                return;
            }
            label(ui, &mut y, "Ordner, der oberste zuerst");
            let all = folders(&draft.value);
            if !all.is_empty() {
                let tools = if may { 100 } else { 14 };
                let missing = |folder: &str| self.is_missing(folder);
                let high: i32 = all.iter().map(|folder| if missing(folder) { 54 } else { 38 }).sum();
                let card = Rect::sized(left, y, wide, high);
                ui.card(&card, 12);
                for (at, folder) in all.iter().enumerate() {
                    let gone = missing(folder);
                    let row = Rect::sized(left, y, wide, if gone { 54 } else { 38 });
                    let act = Act::Folder(at);
                    if self.folder == Some(at) { ui.canvas.rounded(&row, 12, tone(SELECTED)) } else if may { ui.hover(&row, 12, act) }
                    if at > 0 {
                        ui.canvas.fill(&Rect { left: row.left + 12, right: row.right - 12, bottom: row.top + 1, ..row }, tone(HAIRLINE));
                    }
                    if may {
                        ui.hit(row, act);
                    }
                    // Hinten steht, worin sich Pfade unterscheiden.
                    ui.line(&NORMAL, 14, left + 13, &Rect::sized(left, y, wide, 38), &tail(folder, wide - tools - 18), tone(INK));
                    if gone {
                        ui.line(&NORMAL, 13, left + 13, &Rect::sized(left, y + 28, wide, 19), "Diesen Ordner gibt es nicht", tone(CAUTION));
                    }
                    if may {
                        let place = |slot: i32| Rect::sized(row.right - 96 + 30 * slot, row.top + (row.height() - 28) / 2, 28, 28);
                        if at > 0 {
                            ui.tool(sign::UP, place(0), Act::Up(at), false);
                        }
                        if at + 1 < all.len() {
                            ui.tool(sign::DOWN, place(1), Act::Down(at), false);
                        }
                        ui.tool(CROSS, place(2), Act::Drop(at), false);
                    }
                    y = row.bottom;
                }
                y += 14;
            }
            if may {
                label(ui, &mut y, if self.folder.is_some() { "Ordner ändern" } else { "Ordner hinzufügen" });
                self.field(ui, Rect::sized(left, y, wide - 48, 38), Field::Folder, r"C:\Werkzeug\bin");
                ui.tool(if self.folder.is_some() { sign::CHECK } else { sign::PLUS }, Rect::sized(left + wide - 40, y, 38, 38), Act::Put, false);
                y += 48;
                ui.button(Rect::sized(left, y, 130, 34), "Suchen …", Act::Browse, false);
                y += 48;
            }
            if draft.name.trim().eq_ignore_ascii_case("path") {
                y = hint(ui, left, y, wide, "Hier sucht NyuOS Programme, die du nur mit Namen startest. Seine eigenen Ordner stehen immer davor.", tone(MUTED)) + 12;
            }
            if !self.all {
                y = hint(ui, left, y, wide, ONLY, tone(MUTED)) + 12;
            }
        });
        self.most.1 = (y + self.side_scroll - room.bottom).max(0);
        if bar != 0 {
            let half = (wide - 10) / 2;
            let top = room.bottom + 11;
            ui.button(Rect::sized(left, top, half, 36), "Verwerfen", Act::Discard, false);
            let ready = self.problem().is_none() && !self.busy;
            if ready {
                ui.button(Rect::sized(left + half + 10, top, half, 36), "Speichern", Act::Save, true);
            } else {
                let place = Rect::sized(left + half + 10, top, half, 36);
                ui.canvas.rounded(&place, 9, mix(ui.sheet, tone(CONTROL), 90));
                ui.middle(&BOLD, 14, &place, "Speichern", tone(FAINT));
            }
        }
    }
}
/// Kürzt vorn, soweit es nicht passt.
fn tail(text: &str, room: i32) -> String {
    if NORMAL.width(text, 14) <= room {
        return text.into();
    }
    let dots = NORMAL.width("…", 14);
    let from = text.char_indices().map(|one| one.0).find(|&at| NORMAL.width(&text[at..], 14) + dots <= room).unwrap_or(text.len());
    format!("…{}", &text[from..])
}
