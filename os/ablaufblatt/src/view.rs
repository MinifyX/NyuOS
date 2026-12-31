// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeichnet das Fenster: die Übersicht mit den Karten, den Verlauf und den Rahmen um die Fläche
use crate::{side::rights_card, signs, state::{Act, Ask, Auto, Page, State, Target}, COLOR};
use ablauf::{run::{duration, Line}, samples::{sample, Folders, SAMPLES}, Flow, Kind};
use alloc::{format, string::String, vec, vec::Vec};
use aufgaben::words::moment;
use blatt::{base::{BAR, EDGE}, parts::{inside, switch}, ui::wrap, Ui};
use grafik::{is_dark, mix, plate::Shadow, sign, theme::*, tone, Color, Rect, Surface, TextCache, BOLD, NORMAL};

pub type View<'a, 'b> = Ui<'a, 'b, Act>;
pub const SIZE: (i32, i32) = (1360, 820);
pub const LEAST: (i32, i32) = (720, 480);
const SIDE: i32 = 332;
const PAD: i32 = 26;
const GAP: i32 = 18;

/// Das farbige Zeichen eines Bausteins
pub fn tile(ui: &mut View, kind: Kind, area: &Rect, faded: bool) {
    let (strokes, color) = signs::of(kind);
    let color = if faded { mix(color, tone(MUTED), 150) } else { color };
    let back = if faded { mix(color, tone(SURFACE), 110) } else { color };
    ui.plate(area, area.width() / 4 + 1, (back, 255), (mix(back, 0, if faded { 10 } else { 40 }), 255), (!faded).then_some(Shadow { color, alpha: 70, blur: 6, down: 2 }));
    ui.sign(strokes, area, area.width() * 5 / 8, WHITE);
}
/// Farbe und Wort für das Ergebnis eines Laufs
fn outcome(line: Option<&Line>) -> (Color, String) {
    match line {
        None => (tone(FAINT), "Noch nie".into()),
        Some(line) if line.stopped => (tone(MUTED), "Angehalten".into()),
        Some(Line { failed: 0, .. }) => (tone(ON), "Fertig".into()),
        Some(line) => (tone(DANGER), format!("{} Fehler", line.failed)),
    }
}
/// Die Bausteine in der Reihenfolge, in der sie drankommen
fn chain(flow: &Flow) -> Vec<Kind> {
    let mut order: Vec<u32> = flow.start().map(|start| start.id).into_iter().collect();
    let mut at = 0;
    while at < order.len() {
        let id = order[at];
        let next: Vec<u32> = flow.links.iter().filter(|link| link.from == id && !order.contains(&link.to)).map(|link| link.to).collect();
        next.into_iter().for_each(|id| if !order.contains(&id) { order.push(id) });
        at += 1;
    }
    order.into_iter().filter_map(|id| flow.node(id)).map(|node| node.kind).collect()
}
fn chain_row(ui: &mut View, area: &Rect, kinds: &[Kind], faded: bool) {
    let most = ((area.width() + 26) / 58).max(1) as usize;
    let mut x = area.left;
    for (at, kind) in kinds.iter().take(most.min(6)).enumerate() {
        if at > 0 {
            ui.canvas.fill(&Rect::sized(x + 7, area.top + 15, 12, 2), mix(tone(MUTED), tone(SURFACE), 110));
            x += 26;
        }
        tile(ui, *kind, &Rect::sized(x, area.top, 32, 32), faded);
        x += 32;
    }
}
/// Eine Karte zum Anklicken
fn lifted(ui: &mut View, area: &Rect, act: Act) {
    ui.card(area, 18);
    ui.hover(area, 18, act);
    ui.hit(*area, act);
}
pub fn is_text(act: Option<Act>, state: &State) -> bool {
    match act {
        Some(Act::Search | Act::NodeName) => true,
        Some(Act::Rename) => state.writing.is_some(),
        Some(Act::Param(at)) => state.node().and_then(|node| node.kind.params().get(usize::from(at))).is_some_and(|param| crate::state::is_field(param.sort)),
        _ => false,
    }
}
impl State {
    pub fn draw(&mut self, image: &mut Surface, cache: &mut TextCache) {
        let mut base = core::mem::take(&mut self.base);
        // Solange gezeichnet wird, fragt manches nach Maßstab und Zeit.
        (self.base.scale, self.base.tick) = (base.scale, base.tick);
        base.draw(image, cache, COLOR, |ui, size| self.window(ui, size));
        self.base = base;
    }
    fn window(&mut self, ui: &mut View, (wide, high): (i32, i32)) {
        let mut x = ui.icon(signs::FLOW, COLOR) + 10;
        let bar = Rect::sized(0, 8, wide, 32);
        let mut right = wide - 126;
        if let Some(at) = self.at() {
            ui.tool(sign::BACK, Rect::sized(x, 8, 32, 32), Act::Back, false);
            x += 38;
            let history = Rect::sized(right - 104, 8, 104, 32);
            ui.hover(&history, 9, Act::History);
            ui.sign(signs::CLOCK, &Rect::sized(history.left + 7, 8, 24, 32), 17, tone(INK));
            ui.line(&BOLD, 13, history.left + 37, &history, "Verlauf", tone(INK));
            ui.hit(history, Act::History);
            right = history.left - 4;
            if self.can_undo() {
                right -= 34;
                ui.tool(signs::UNDO, Rect::sized(right, 8, 32, 32), Act::Undo, false);
            }
            let room = right - x - 10;
            let name = &self.autos[at].flow.name;
            if self.writing.as_ref().is_some_and(|one| one.0 == Target::Title) {
                self.field(ui, Rect::sized(x, 7, room.min(320), 34), Act::Rename, Target::Title, "Name");
            } else {
                let area = Rect::sized(x, 8, (BOLD.width(name, 14) + 36).min(room), 32);
                ui.hover(&area, 9, Act::Title);
                ui.within(&BOLD, 14, x + 8, &area, area.width() - 32, name, tone(INK));
                ui.sign(sign::DOWN, &Rect::sized(area.right - 24, 8, 18, 32), 13, tone(MUTED));
                ui.hit(area, Act::Title);
            }
            let side = Rect::new(wide - SIDE, BAR, wide - 4, high - EDGE);
            let pane = Rect::new(EDGE, BAR, side.left, high - EDGE);
            ui.panel(&pane);
            self.surface(ui, &pane);
            self.side(ui, &side);
        } else {
            ui.line(&BOLD, 14, x + 4, &bar, "Automationen", tone(INK));
            let new = Rect::sized(right - 80, 7, 80, 34);
            let place = ui.key(new, 9, Act::New, ui.fill);
            ui.sign(sign::PLUS, &Rect::sized(place.left + 10, place.top, 20, place.height()), 15, WHITE);
            ui.line(&BOLD, 13, place.left + 37, &place, "Neu", WHITE);
            let mut left = new.left - 8;
            for (text, act) in [("Einlesen …", Act::Load), ("Verlauf", Act::History)] {
                if act == Act::History && self.page == Page::History {
                    continue;
                }
                let area = Rect::sized(left - BOLD.width(text, 13) - 24, 8, BOLD.width(text, 13) + 24, 32);
                ui.hover(&area, 9, act);
                ui.middle(&BOLD, 13, &area, text, tone(INK));
                ui.hit(area, act);
                left = area.left - 2;
            }
            let pane = Rect::new(EDGE, BAR, wide - EDGE, high - EDGE);
            ui.panel(&pane);
            let top = pane.top - self.scroll;
            let mut end = top;
            inside(ui, &pane, |ui| end = if self.page == Page::History { self.history(ui, &pane, top) } else { self.list(ui, &pane, top) });
            self.most = (end + self.scroll + 24 - pane.bottom).max(0);
            self.scroll = self.scroll.min(self.most);
        }
        self.toast(ui, wide, high);
        if let Some(ask) = self.ask.clone() {
            self.question(ui, &ask, wide, high);
        }
    }
    fn list(&self, ui: &mut View, pane: &Rect, top: i32) -> i32 {
        let (left, right) = (pane.left + PAD, pane.right - PAD);
        let columns = ((right - left + GAP) / 330).clamp(1, 4);
        let cell = |at: usize, top: i32, high: i32| {
            let cut = |at: i32| left + at * (right - left + GAP) / columns;
            let (row, column) = (at as i32 / columns, at as i32 % columns);
            Rect::new(cut(column), top + row * (high + GAP), cut(column + 1) - GAP, top + row * (high + GAP) + high)
        };
        let rows = |count: usize| (count as i32 + columns - 1) / columns;
        ui.line(&BOLD, 22, left, &Rect::sized(0, top + 16, 1, 32), "Deine Automationen", tone(INK));
        let text = if self.autos.is_empty() { "Noch keine. Fang mit „Neu“ an oder pass unten eine an." } else { "Laufen auch, wenn dieses Fenster zu ist" };
        ui.line(&NORMAL, 14, left, &Rect::sized(0, top + 47, 1, 20), text, tone(MUTED));
        let mut y = top + 84;
        for (at, auto) in self.autos.iter().enumerate() {
            self.card(ui, &cell(at, y, 160), at, auto);
        }
        y += rows(self.autos.len()) * (160 + GAP) + if self.autos.is_empty() { 0 } else { 14 };
        ui.line(&BOLD, 18, left, &Rect::sized(0, y, 1, 28), "Zum Anpassen", tone(INK));
        y += 40;
        for (at, (name, text)) in SAMPLES.into_iter().enumerate() {
            let (area, act) = (cell(at, y, 122), Act::Sample(at as u8));
            lifted(ui, &area, act);
            let flow = sample(at, &Folders { downloads: "", documents: "" });
            chain_row(ui, &Rect::new(area.left + 18, area.top + 18, area.right - 18, area.top + 50), &chain(&flow), false);
            ui.within(&BOLD, 16, area.left + 18, &Rect::sized(0, area.top + 61, 1, 24), area.width() - 36, name, tone(INK));
            ui.within(&NORMAL, 14, area.left + 18, &Rect::sized(0, area.top + 84, 1, 20), area.width() - 36, text, tone(MUTED));
        }
        y + rows(SAMPLES.len()) * (122 + GAP) - GAP
    }
    fn card(&self, ui: &mut View, area: &Rect, at: usize, auto: &Auto) {
        lifted(ui, area, Act::Card(at as u16));
        let last = self.history.iter().find(|line| line.file == auto.file);
        let kinds = chain(&auto.flow);
        let (left, wide) = (area.left + 18, area.width() - 36);
        if kinds.is_empty() {
            ui.line(&NORMAL, 14, left, &Rect::sized(0, area.top + 18, 1, 32), "Noch ohne Schritte", tone(FAINT));
        }
        chain_row(ui, &Rect::sized(left, area.top + 18, wide, 32), &kinds, !auto.on);
        ui.within(&BOLD, 16, left, &Rect::sized(0, area.top + 62, 1, 24), wide, &auto.flow.name, tone(INK));
        let waits = auto.on && !auto.is_ready();
        let text = match (last, auto.flow.start()) {
            _ if waits => "Wartet auf dich".into(),
            (Some(line), _) if line.failed > 0 => line.text.clone(),
            (_, Some(start)) => start.about(),
            _ => "Es fehlt noch ein Auslöser".into(),
        };
        ui.within(&NORMAL, 14, left, &Rect::sized(0, area.top + 85, 1, 20), wide, &text, if waits { tone(CAUTION) } else { tone(MUTED) });
        let row = Rect::sized(left, area.bottom - 44, wide, 28);
        let runs = self.live.as_ref().is_some_and(|live| live.file == auto.file);
        let (color, text) = if runs { (0x2f8fe0, "Läuft gerade".into()) } else { (outcome(last).0, last.map_or("Noch nie".into(), |line| moment(line.start, self.now))) };
        ui.canvas.rounded(&Rect::sized(left, row.top + 10, 9, 9), 4, color);
        ui.line(&NORMAL, 14, left + 17, &row, &text, tone(MUTED));
        switch(ui, area.right - 62, row.top + 14, auto.on, Act::Switch(at as u16));
    }
    fn history(&self, ui: &mut View, pane: &Rect, top: i32) -> i32 {
        let (left, right) = (pane.left + PAD, pane.right - PAD);
        ui.tool(sign::BACK, Rect::sized(left - 9, top + 17, 34, 34), Act::Back, false);
        ui.line(&BOLD, 22, left + 32, &Rect::sized(0, top + 18, 1, 32), "Verlauf", tone(INK));
        let y = top + 66;
        if self.history.is_empty() {
            let area = Rect::new(left, y, right, y + 130);
            ui.card(&area, 16);
            ui.sign(signs::CLOCK, &Rect::sized(left, y + 24, right - left, 40), 36, tone(FAINT));
            ui.middle(&NORMAL, 14, &Rect::sized(left, y + 78, right - left, 22), "Noch ist keine Automation gelaufen.", tone(MUTED));
            return area.bottom;
        }
        let wide = right - left;
        let columns = [left + 16, left + wide * 40 / 100, left + wide * 61 / 100, left + wide * 76 / 100];
        let area = Rect::sized(left, y, wide, 38 + 56 * self.history.len() as i32);
        ui.card(&area, 16);
        for (x, name) in columns.into_iter().zip(["Automation", "Wann", "Dauer", "Ergebnis"]) {
            ui.line(&BOLD, 13, x, &Rect::sized(0, y, 1, 38), name, tone(MUTED));
        }
        for (at, line) in self.history.iter().enumerate() {
            let row = Rect::sized(left, y + 38 + 56 * at as i32, wide, 56);
            // Bei einem langen Verlauf ist das meiste nicht zu sehen.
            if row.bottom < pane.top || row.top > pane.bottom {
                continue;
            }
            ui.canvas.fill(&Rect::sized(left, row.top, wide, 1), tone(HAIRLINE));
            let auto = self.row(at as u16);
            if auto.is_some() {
                ui.hover(&row.grown(-4), 12, Act::Row(at as u16));
                ui.hit(row, Act::Row(at as u16));
            }
            let kind = auto.and_then(|auto| self.autos[auto].flow.start()).map_or(Kind::Hand, |start| start.kind);
            tile(ui, kind, &Rect::sized(columns[0], row.top + 13, 30, 30), auto.is_none());
            let name = auto.map_or(&line.name, |auto| &self.autos[auto].flow.name);
            ui.within(&BOLD, 14, columns[0] + 42, &row, columns[1] - columns[0] - 54, name, tone(INK));
            ui.within(&NORMAL, 14, columns[1], &row, columns[2] - columns[1] - 10, &moment(line.start, self.now), tone(INK));
            ui.within(&NORMAL, 14, columns[2], &row, columns[3] - columns[2] - 10, &duration(line.took), tone(INK));
            let (color, text) = outcome(Some(line));
            ui.canvas.rounded(&Rect::sized(columns[3], row.top + 24, 9, 9), 4, color);
            ui.within(&NORMAL, 14, columns[3] + 17, &row, right - 58 - columns[3] - 17, &text, tone(INK));
            if self.can_repeat(at as u16) {
                ui.tool(signs::LOOP, Rect::sized(right - 50, row.top + 11, 34, 34), Act::Repeat(at as u16), false);
            }
        }
        area.bottom
    }
    fn toast(&self, ui: &mut View, wide: i32, high: i32) {
        let Some(toast) = &self.toast else { return };
        let undo = if toast.gone.is_some() { 104 } else { 0 };
        let middle = if self.at().is_some() { (EDGE + wide - SIDE) / 2 } else { wide / 2 };
        let lines = wrap(&NORMAL, 14, (2 * middle - 60).clamp(120, 560) - undo - 32, &toast.text);
        let width = lines.iter().map(|line| NORMAL.width(line, 14)).max().unwrap_or(0) + 32 + undo;
        let tall = 24 + 21 * lines.len() as i32;
        let area = Rect::sized(middle - width / 2, if self.at().is_some() { BAR + 14 } else { high - 26 - tall }, width, tall);
        ui.raised(&area, 12);
        ui.hit(area, Act::Nothing);
        for (at, line) in lines.iter().enumerate() {
            ui.line(&NORMAL, 14, area.left + 16, &Rect::sized(0, area.top + 12 + 21 * at as i32, 1, 21), line, tone(INK));
        }
        if undo != 0 {
            let place = Rect::new(area.right - undo, area.top + 7, area.right - 8, area.bottom - 7);
            ui.hover(&place, 8, Act::Restore);
            ui.middle(&BOLD, 14, &place, "Rückgängig", ui.link);
            ui.hit(place, Act::Restore);
        }
    }
    /// Die Frage, ob eine Automation das alles darf
    fn question(&mut self, ui: &mut View, ask: &Ask, wide: i32, high: i32) {
        let (Ask::On(at) | Ask::Run(at, _)) = ask;
        let auto = &self.autos[*at];
        ui.plate(&Rect::sized(0, 0, wide, high), 0, (0x14131a, if is_dark() { 120 } else { 70 }), (0, 0), None);
        ui.hits = vec![(Rect::sized(0, 0, wide, high), Act::Nothing)];
        let (mut rights, missing) = (auto.flow.rights(), auto.missing());
        // Was neu ist, steht oben.
        rights.sort_by_key(|right| !missing.contains(right));
        let room = 420 - 48;
        let title = wrap(&BOLD, 18, room - 56, &format!("Darf „{}“ das?", auto.flow.name));
        let list: i32 = rights.iter().map(|right| 14 + 20 * wrap(&NORMAL, 14, room - 56, right).len() as i32).sum::<i32>() + 6;
        let head = 24 * title.len() as i32;
        let shown = list.min(high - 230 - head).max(60);
        let tall = 24 + head.max(44) + 18 + shown + 20 + 38 + 22;
        let area = Rect::sized((wide - 420) / 2, (high - tall) / 2, 420, tall);
        ui.raised(&area, 20);
        let icon = Rect::sized(area.left + 24, area.top + 24, 44, 44);
        ui.plate(&icon, 12, (COLOR, 255), (mix(COLOR, 0, 40), 255), Some(Shadow { color: COLOR, alpha: 80, blur: 8, down: 3 }));
        ui.sign(signs::FLOW, &icon, 28, WHITE);
        for (at, line) in title.iter().enumerate() {
            ui.line(&BOLD, 18, area.left + 82, &Rect::sized(0, area.top + 24 + (44 - head).max(0) / 2 + 24 * at as i32, 1, 24), line, tone(INK));
        }
        let top = area.top + 24 + head.max(44) + 18;
        let place = Rect::new(area.left + 24, top, area.right - 24, top + shown);
        self.ask_most = list - shown;
        self.ask_scroll = self.ask_scroll.clamp(0, self.ask_most);
        let scroll = self.ask_scroll;
        inside(ui, &place.grown(if self.ask_most > 0 { 0 } else { 6 }), |ui| _ = rights_card(ui, &place.moved(0, -scroll), &rights, &missing));
        if self.ask_most > scroll {
            ui.middle(&NORMAL, 12, &Rect::sized(place.left, place.bottom + 1, room, 18), "Weiter unten steht noch mehr", tone(MUTED));
        }
        let row = Rect::sized(area.left + 24, place.bottom + 20, room, 38);
        ui.button(Rect { right: row.left + room / 2 - 5, ..row }, "Nicht jetzt", Act::Deny, false);
        ui.button(Rect { left: row.left + room / 2 + 5, ..row }, if matches!(ask, Ask::On(_)) { "Einschalten" } else { "Erlauben" }, Act::Allow, true);
    }
}
