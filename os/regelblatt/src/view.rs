// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeichnet die Seite: links Netze und Liste, rechts die gewählte Regel. Im schmalen Fenster ist nur eins davon zu sehen.
use crate::state::{file, Act, Field, State, Tab, NETS};
use alloc::{format, string::{String, ToString}, vec, vec::Vec};
use blatt::{ui::wrap, Ui};
use grafik::{is_dark, mix, plate::Shadow, readable, sign::{self, Stroke}, theme::*, tone, Color, Rect, Surface, TextCache, BOLD, NORMAL};
use netz::filter::{said, write_peers, write_ports, Filter, Protocol, Until};

type View<'a, 'b> = Ui<'a, 'b, Act>;
pub const WINDOW: &[Stroke] = &[Stroke::Line(&[(30, 44), (170, 44), (170, 156), (30, 156), (30, 44)]), Stroke::Line(&[(30, 76), (170, 76)])];
/// Breite der Regel rechts, und ab wann sie neben die Liste passt
const SIDE: i32 = 334;
const BESIDE: i32 = 900;
const PAD: i32 = 24;
const PAINTS: [Color; 6] = [0x2f8fe0, 0x5aa86a, 0x8a5ce6, 0xe58a2b, 0x1597a5, 0xe8628f];
const GREY: Color = 0x7c7a88;

/// Zeichnet einen Teil, der nicht über `area` hinausragt. Auch klicken lässt sich nur, was darin liegt.
fn inside(ui: &mut View, area: &Rect, work: impl FnOnce(&mut View)) {
    let (hot, down, depths) = (ui.hot, ui.down, core::mem::take(&mut ui.depths));
    let (fill, link, sheet, lit) = (ui.fill, ui.link, ui.sheet, ui.lit);
    let mut canvas = ui.canvas.clipped(area);
    let mut part = Ui { canvas: &mut canvas, cache: ui.cache, hits: vec![], hot, down, depths, lit, fill, link, sheet };
    work(&mut part);
    let (hits, depths) = (part.hits, part.depths);
    ui.depths = depths;
    ui.hits.extend(hits.into_iter().map(|(place, act)| (place.meet(area), act)).filter(|hit| hit.0.width() > 0 && hit.0.height() > 0));
}
fn icon(ui: &mut View, area: &Rect, path: &str) {
    let color = if path.is_empty() { GREY } else { PAINTS[file(path).bytes().fold(0usize, |sum, byte| sum.wrapping_mul(31).wrapping_add(byte.to_ascii_lowercase().into())) % PAINTS.len()] };
    ui.plate(area, area.width() / 4, (color, 255), (mix(color, 0, 40), 255), Some(Shadow { color, alpha: 70, blur: 5, down: 2 }));
    ui.sign(if path.is_empty() { sign::GLOBE } else { WINDOW }, area, area.width() * 5 / 8, WHITE);
}
fn switch(ui: &mut View, x: i32, middle: i32, on: bool, act: Act) {
    let area = Rect::sized(x, middle - 12, 44, 25);
    let back = if on { ui.fill } else { mix(tone(CONTROL), tone(SURFACE), 90) };
    ui.canvas.rounded(&area, 12, if ui.hot == Some(act) { mix(back, tone(INK), 16) } else { back });
    let knob = Rect::sized(if on { area.right - 22 } else { area.left + 3 }, area.top + 3, 19, 19);
    ui.plate(&knob, 9, (WHITE, 255), (0, 0), Some(Shadow { color: 0, alpha: 50, blur: 3, down: 1 }));
    ui.hit(area.grown(4), act);
}
/// Ein Feld, das ein Menü öffnet
fn pick(ui: &mut View, area: Rect, text: &str, act: Act) {
    let place = ui.key(area, 9, act, tone(if is_dark() { ELEVATED } else { SURFACE }));
    ui.within(&NORMAL, 14, place.left + 12, &place, place.width() - 44, text, tone(INK));
    ui.sign(sign::DOWN, &Rect::new(place.right - 32, place.top, place.right - 6, place.bottom), 15, tone(MUTED));
}
/// Farbige Karte mit einem Satz darin. Zurück kommt ihr unterer Rand.
fn said_card(ui: &mut View, left: i32, top: i32, wide: i32, title: &str, text: &str, color: Color) -> i32 {
    let lines = wrap(&NORMAL, 14, wide - 28, text);
    let head = if title.is_empty() { 0 } else { 24 };
    let area = Rect::sized(left, top, wide, 24 + head + 21 * lines.len() as i32);
    ui.canvas.rounded(&area, 12, mix(ui.sheet, color, 34));
    let ink = mix(tone(INK), color, if is_dark() { 90 } else { 120 });
    if head != 0 {
        ui.line(&BOLD, 14, left + 14, &Rect::sized(left, top + 11, wide, 21), title, ink);
    }
    for (at, line) in lines.iter().enumerate() {
        ui.line(&NORMAL, 14, left + 14, &Rect::sized(left, top + 12 + head + 21 * at as i32, wide, 21), line, ink);
    }
    area.bottom
}
fn hint(ui: &mut View, left: i32, top: i32, wide: i32, text: &str, color: Color) -> i32 {
    let lines = wrap(&NORMAL, 13, wide, text);
    for (at, line) in lines.iter().enumerate() {
        ui.line(&NORMAL, 13, left, &Rect::sized(left, top + 19 * at as i32, wide, 19), line, color);
    }
    top + 19 * lines.len() as i32
}
/// Tag im Jahr 1970 und die Minute darin, zur Ortszeit
fn local(time: u64, zone: i64) -> (i64, i64) {
    let time = time as i64 + zone;
    (time.div_euclid(86_400), time.rem_euclid(86_400) / 60)
}
fn date(day: i64) -> (i64, i64) {
    // Tage seit dem 1.3.0000, dann zählt der Schalttag zuletzt.
    let days = day + 719_468;
    let of_era = days.rem_euclid(146_097);
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * of_year + 2) / 153;
    (of_year - (153 * month + 2) / 5 + 1, if month < 10 { month + 3 } else { month - 9 })
}
pub fn when(time: u64, now: u64, zone: i64) -> String {
    let (day, minute) = local(time, zone);
    let gone = now.saturating_sub(time) / 60;
    let ago = local(now, zone).0 - day;
    match (time, gone, ago) {
        (0, ..) => "Noch nie".into(),
        (_, 0, _) => "Gerade eben".into(),
        (_, 1, _) => "Vor einer Minute".into(),
        (_, 2..=59, _) => format!("Vor {gone} Minuten"),
        (_, _, 0) => format!("Heute, {:02}:{:02}", minute / 60, minute % 60),
        (_, _, 1) => "Gestern".into(),
        _ => {
            let (day, month) = date(day);
            format!("{day}.{month}.")
        }
    }
}
fn peers(filter: &Filter) -> String {
    match write_peers(&filter.peers) {
        text if text.is_empty() => "Überall".into(),
        text if text == "eigenes Netz" => "Eigenes Netz".into(),
        text => text,
    }
}
fn program(path: &str) -> &str {
    if path.is_empty() { "Alle Programme" } else { file(path) }
}
impl State {
    pub fn draw(&mut self, image: &mut Surface, cache: &mut TextCache) {
        let mut base = core::mem::take(&mut self.base);
        self.mark = readable(base.tint.unwrap_or(crate::COLOR));
        base.draw_bare(image, cache, ACCENT, |ui, size| self.page(ui, size));
        self.base = base;
        (self.scroll, self.side_scroll) = (self.scroll.clamp(0, self.most.0), self.side_scroll.clamp(0, self.most.1));
    }
    fn page(&mut self, ui: &mut View, (wide, high): (i32, i32)) {
        let has_side = wide >= BESIDE;
        self.narrow = !has_side;
        let whole = Rect::sized(0, 0, wide + 1, high + 1);
        ui.canvas.fill(&whole, tone(FRAME));
        ui.sheet = tone(CANVAS);
        let shows_rule = !has_side && self.detail && self.draft.is_some() && matches!(self.tab, Tab::In | Tab::Out);
        self.side = if has_side { wide - SIDE } else if shows_rule { 0 } else { i32::MAX };
        // Links reicht die Fläche bis an die Leiste, dort malt das Admin Center weiter.
        let sheet = Rect::new(0, 0, if has_side { wide - SIDE } else { wide - 10 }, high - 10);
        ui.canvas.rounded(&sheet, 14, ui.sheet);
        if shows_rule {
            ui.tool(sign::BACK, Rect::sized(PAD - 8, 20, 34, 34), Act::Back, false);
            ui.line(&BOLD, 22, PAD + 34, &Rect::sized(0, 20, wide, 34), "Regel", tone(INK));
            let area = Rect::new(PAD, 66, (PAD + 480).min(sheet.right - PAD), sheet.bottom);
            self.rule(ui, &area);
        } else {
            self.main(ui, &sheet);
            if has_side {
                let area = Rect::new(sheet.right + 16, 18, wide - 16, high - 10);
                match self.tab {
                    Tab::In | Tab::Out => self.rule(ui, &area),
                    Tab::Blocked => self.about(ui, &area, "Gerade blockiert", "Das Plus legt eine passende Regel an. Sie ist erst aktiv, wenn du sie einschaltest."),
                    Tab::Test => self.about(ui, &area, "So wird entschieden", "Blockieren geht immer vor Erlauben, und ein Nein zu einem Programm hebt keine Regel auf. Passt keine Regel, gilt, was du dem Programm erlaubt hast, und sonst die Voreinstellung des Netzes."),
                }
            }
        }
        if let Some((text, gone)) = &self.note {
            let undo = if gone.is_some() { 104 } else { 0 };
            let most = (wide - 80).clamp(120, 620) - undo - 32;
            let lines = wrap(&NORMAL, 14, most, text);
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
    fn about(&mut self, ui: &mut View, area: &Rect, title: &str, text: &str) {
        self.most.1 = 0;
        ui.line(&BOLD, 13, area.left, &Rect::sized(0, area.top, 1, 24), title, tone(MUTED));
        for (at, line) in wrap(&NORMAL, 14, area.width(), text).iter().enumerate() {
            ui.line(&NORMAL, 14, area.left, &Rect::sized(0, area.top + 30 + 21 * at as i32, 1, 21), line, tone(INK));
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
        let wide = right - left >= 480;
        let mark = Rect::sized(left + back, head.top - 1, 36, 36);
        if wide {
            ui.plate(&mark, 10, (color, 255), (mix(color, 0, 40), 255), Some(Shadow { color, alpha: 90, blur: 16, down: 3 }));
            ui.sign(sign::NET, &mark, 23, WHITE);
        }
        ui.line(&BOLD, 22, left + back + if wide { 50 } else { 0 }, &head, "Firewall", tone(INK));
        let new = Rect::new(right - 128, head.top, right, head.bottom);
        let place = ui.key(new, 9, Act::New, ui.fill);
        ui.sign(sign::PLUS, &Rect::sized(place.left + 8, place.top, 20, place.height()), 15, WHITE);
        ui.line(&BOLD, 13, place.left + 33, &place, "Neue Regel", WHITE);
        ui.button(Rect::new(new.left - 98, head.top, new.left - 8, head.bottom), "Sichern …", Act::Keep, false);
        let tabs = [("Eingehend", Tab::In), ("Ausgehend", Tab::Out), ("Blockiert", Tab::Blocked), ("Prüfen", Tab::Test)];
        ui.choice(Rect::sized(left, 68, (right - left).min(420), 34), &tabs.map(|(name, tab)| (name, Act::Tab(tab))), tabs.iter().position(|one| one.1 == self.tab).unwrap_or(0));
        let area = Rect::new(sheet.left, 112, sheet.right, sheet.bottom);
        let top = area.top + 4 - self.scroll;
        let mut end = top;
        inside(ui, &area, |ui| end = match self.tab {
            Tab::In | Tab::Out => self.rules(ui, left, right, top),
            Tab::Blocked => self.stopped(ui, left, right, top),
            Tab::Test => self.trial(ui, left, right, top),
        });
        self.most.0 = (end + self.scroll + 20 - area.bottom).max(0);
    }
    fn rules(&mut self, ui: &mut View, left: i32, right: i32, top: i32) -> i32 {
        let incoming = self.tab == Tab::In;
        let texts = self.defaults.map(|one| match (incoming, one.closed, one.strict) {
            (true, false, _) => "Von außen: zu, außer es gibt eine Regel",
            (true, true, _) => "Von außen: alles zu, auch bei einer Regel",
            (false, _, false) => "Nach außen: jedes Programm fragt einmal",
            (false, _, true) => "Nach außen: zu, außer es gibt eine Regel",
        });
        let cards = blatt::base::grid(&Rect::new(left, top, right, top + 100), 3, 1, 12);
        let lines: Vec<Vec<String>> = cards.iter().zip(texts).map(|(card, text)| wrap(&NORMAL, 13, card.width() - 30, text)).collect();
        let tall = 44 + 19 * lines.iter().map(Vec::len).max().unwrap_or(1) as i32 + 12;
        for (at, card) in cards.iter().enumerate() {
            let (card, act, here) = (Rect { bottom: top + tall, ..*card }, Act::Net(at), at == self.slot());
            if here {
                ui.plate(&card.grown(2), 16, (tone(ON), 255), (0, 0), None);
            }
            ui.card(&card, 14);
            ui.hover(&card, 14, act);
            let line = Rect::sized(card.left, card.top + 12, card.width() - 15, 24);
            let end = ui.line(&BOLD, 14, card.left + 15, &line, NETS[at].0, tone(INK));
            if here && line.right - end > BOLD.width("Gerade aktiv", 13) + 10 {
                ui.right(&BOLD, 13, &line, "Gerade aktiv", mix(tone(ON), tone(INK), 40));
            }
            for (row, text) in lines[at].iter().enumerate() {
                ui.line(&NORMAL, 13, card.left + 15, &Rect::sized(0, card.top + 40 + 19 * row as i32, 1, 19), text, tone(MUTED));
            }
            ui.hit(card, act);
        }
        let top = top + tall + 14;
        let shown: Vec<Filter> = self.shown().cloned().collect();
        if shown.is_empty() {
            let text = match (self.loaded, incoming) {
                (false, _) => "Einen Moment …",
                (_, true) => "Noch keine eigene Regel. Von außen kommt nur an, was du einem Programm erlaubt hast.",
                _ => "Noch keine eigene Regel. Programme fragen, bevor sie das erste Mal ins Netz gehen.",
            };
            return self.nothing(ui, left, right, top, text);
        }
        let full = right - left >= 620;
        let (wide, room) = (right - left, right - left - 60);
        let columns = if full { [left + 16, left + 16 + room * 34 / 100, left + 16 + room * 53 / 100, left + 16 + room * 79 / 100] } else { [left + 16, 0, left + 16 + room * 54 / 100, 0] };
        let area = Rect::sized(left, top, wide, 38 + 60 * shown.len() as i32);
        ui.card(&area, 14);
        let head = Rect::sized(left, top, wide, 38);
        for (x, text) in columns.into_iter().zip(["Regel", if incoming { "Von" } else { "Nach" }, "Ports", "Zuletzt"]).filter(|one| one.0 != 0) {
            ui.line(&BOLD, 13, x, &head, text, tone(MUTED));
        }
        for (at, filter) in shown.iter().enumerate() {
            let row = Rect::sized(left, top + 38 + 60 * at as i32, wide, 60);
            let act = Act::Rule(filter.id);
            let is_last = at + 1 == shown.len();
            if self.chosen == Some(filter.id) && !self.narrow {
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
            let ink = tone(if filter.on { INK } else { MUTED });
            icon(ui, &Rect::sized(columns[0], row.top + 14, 32, 32), &filter.path);
            let next = if full { columns[1] } else { columns[2] };
            let (x, room) = (columns[0] + 44, next - columns[0] - 56);
            ui.within(&BOLD, 14, x, &Rect::sized(x, row.top + 10, room, 21), room, &filter.name, ink);
            let (below, color) = if self.stale.contains(&filter.id) { ("Programm hat sich geändert", mix(tone(CAUTION), tone(INK), 0)) } else { (program(&filter.path), tone(MUTED)) };
            ui.within(&NORMAL, 13, x, &Rect::sized(x, row.top + 31, room, 19), room, below, color);
            let ports = write_ports(&filter.ports);
            let text = format!("{}{}{ports}", if filter.blocks { "Blockiert" } else { "Erlaubt" }, if ports.is_empty() { "" } else { ", " });
            ui.canvas.dot((columns[2] * 256 + 1100, (row.top + 30) * 256), 1120, if filter.blocks { tone(DANGER) } else { tone(ON) }, if filter.on { 255 } else { 110 });
            let end = if full { columns[3] } else { right - 72 };
            ui.within(&NORMAL, 14, columns[2] + 16, &row, end - columns[2] - 28, &text, ink);
            if full {
                ui.within(&NORMAL, 14, columns[1], &row, columns[2] - columns[1] - 12, &peers(filter), ink);
                ui.within(&NORMAL, 14, columns[3], &row, right - 72 - columns[3], &when(filter.last, self.now, self.zone), ink);
            }
            switch(ui, right - 60, row.top + 30, filter.on, Act::Switch(filter.id));
        }
        area.bottom
    }
    fn nothing(&self, ui: &mut View, left: i32, right: i32, top: i32, text: &str) -> i32 {
        let lines = wrap(&NORMAL, 14, right - left - 60, text);
        let area = Rect::new(left, top, right, top + 116 + 21 * lines.len() as i32);
        ui.card(&area, 14);
        ui.sign(sign::SHIELD, &Rect::sized(left, top + 24, right - left, 44), 40, tone(FAINT));
        for (at, line) in lines.iter().enumerate() {
            ui.middle(&NORMAL, 14, &Rect::sized(left, top + 84 + 21 * at as i32, right - left, 21), line, tone(MUTED));
        }
        area.bottom
    }
    fn stopped(&mut self, ui: &mut View, left: i32, right: i32, top: i32) -> i32 {
        let top = hint(ui, left, top, right - left, "Läuft mit, solange du hier bist. Gespeichert wird nichts.", tone(MUTED)) + 12;
        if self.blocked.is_empty() {
            return self.nothing(ui, left, right, top, "Seit du hier bist, wurde nichts blockiert.");
        }
        let (wide, room) = (right - left, right - left - 60);
        let full = wide >= 620;
        let columns = if full { [left + 16, left + 16 + room * 32 / 100, left + 16 + room * 57 / 100, left + 16 + room * 86 / 100] } else { [left + 16, 0, left + 16 + room * 54 / 100, 0] };
        let area = Rect::sized(left, top, wide, 38 + 56 * self.blocked.len() as i32);
        ui.card(&area, 14);
        for (x, text) in columns.into_iter().zip(["Programm", "Ziel", "Warum", "Wann"]).filter(|one| one.0 != 0) {
            ui.line(&BOLD, 13, x, &Rect::sized(left, top, wide, 38), text, tone(MUTED));
        }
        for (at, one) in self.blocked.iter().enumerate() {
            let row = Rect::sized(left, top + 38 + 56 * at as i32, wide, 56);
            ui.canvas.fill(&Rect { bottom: row.top + 1, ..row }, tone(HAIRLINE));
            icon(ui, &Rect::sized(columns[0], row.top + 13, 30, 30), &one.path);
            let x = columns[0] + 42;
            let room = if full { columns[1] } else { columns[2] } - x - 12;
            ui.within(&BOLD, 14, x, &Rect::sized(x, row.top + 8, room, 21), room, if one.path.is_empty() { "Unbekannt" } else { file(&one.path) }, tone(INK));
            let target = if one.incoming { format!("Port {}", one.port) } else if one.ip.contains(':') { format!("[{}]:{}", one.ip, one.port) } else { format!("{}:{}", one.ip, one.port) };
            let way = if one.incoming { "Von außen" } else { "Nach außen" };
            let below = if full { way.to_string() } else { format!("{way}, {target}") };
            ui.within(&NORMAL, 13, x, &Rect::sized(x, row.top + 29, room, 19), room, &below, tone(MUTED));
            let end = if full { columns[3] } else { right - 60 };
            let why = self.reason(&one.why, one.incoming);
            let why = if one.count > 1 { format!("{why}, {}-mal", one.count) } else { why };
            ui.within(&NORMAL, 14, columns[2], &row, end - columns[2] - 12, &why, tone(INK));
            if full {
                ui.within(&NORMAL, 14, columns[1], &row, columns[2] - columns[1] - 12, &target, tone(INK));
                let minute = local(one.at, self.zone).1;
                ui.line(&NORMAL, 14, columns[3], &row, &format!("{:02}:{:02}", minute / 60, minute % 60), tone(INK));
            }
            ui.tool(sign::PLUS, Rect::sized(right - 50, row.top + 11, 34, 34), Act::Blocked(at), false);
        }
        area.bottom
    }
    fn trial(&mut self, ui: &mut View, left: i32, right: i32, top: i32) -> i32 {
        let wide = (right - left).min(640);
        let answer = self.test.answer.clone().map(|(what, why)| {
            let reason = match &why[..] {
                "ja" => "Du hast es diesem Programm erlaubt.".into(),
                "nein" => "Du hast es diesem Programm in diesem Netz nicht erlaubt.".into(),
                "vorgabe" | "nichts" => format!("Keine Regel passt, deshalb gilt die Voreinstellung für „{}“.", NETS[self.slot()].0),
                _ => format!("Es entscheidet die Regel {}.", self.reason(&why, self.test.incoming)),
            };
            match what {
                Some(true) => ("Kommt durch", reason, ON),
                Some(false) => ("Wird blockiert", reason, DANGER),
                None => ("NyuOS fragt dich", "Dieses Programm war noch nicht im Netz.".into(), CAUTION),
            }
        });
        // Wie hoch die Karte wird, hängt vom Text ab.
        let below = answer.as_ref().map_or(0, |(_, text, _)| 64 + 21 * wrap(&NORMAL, 14, wide - 68, text).len() as i32);
        let area = Rect::sized(left, top, wide, 246 + below);
        ui.card(&area, 14);
        let (x, inner) = (left + 20, wide - 40);
        let half = (inner - 12) / 2;
        ui.choice(Rect::sized(x, top + 20, half, 36), &[("Von außen", Act::TestIn(true)), ("Nach außen", Act::TestIn(false))], usize::from(!self.test.incoming));
        ui.choice(Rect::sized(x + half + 12, top + 20, half, 36), &[("TCP", Act::TestTcp(true)), ("UDP", Act::TestTcp(false))], usize::from(!self.test.tcp));
        let label = |ui: &mut View, x: i32, text: &str| ui.line(&BOLD, 13, x, &Rect::sized(x, top + 68, 1, 22), text, tone(MUTED));
        let port = 90;
        let part = (inner - port - 24) / 2;
        label(ui, x, "Programm");
        pick(ui, Rect::sized(x, top + 92, part, 38), program(&self.test.path), Act::TestProgram);
        label(ui, x + part + 12, if self.test.incoming { "Anfrage von" } else { "Ziel" });
        self.field(ui, Rect::sized(x + part + 12, top + 92, part, 38), Field::TestIp, "192.168.1.20");
        label(ui, x + 2 * part + 24, "Port");
        self.field(ui, Rect::sized(x + 2 * part + 24, top + 92, port, 38), Field::TestPort, "443");
        ui.button(Rect::sized(x, top + 146, 110, 36), "Prüfen", Act::Test, true);
        let mut y = top + 198;
        if let Some((title, text, color)) = answer {
            y = said_card(ui, x, y, inner, title, &text, tone(color)) + 14;
        }
        hint(ui, x, y, inner, "Es wird nur gerechnet, nichts wird verschickt.", tone(MUTED));
        area.bottom
    }
    fn field(&self, ui: &mut View, area: Rect, field: Field, hint: &str) {
        self.entries[field as usize].draw(ui, area, Act::Field(field), &self.style(field), hint);
    }
    /// Die gewählte Regel zum Ändern
    fn rule(&mut self, ui: &mut View, area: &Rect) {
        self.most.1 = 0;
        let Some(draft) = self.draft.clone() else { return };
        let changed = self.is_changed() && self.saved().is_some_and(|saved| saved.on) || self.busy;
        let bar = if changed { 58 } else { 0 };
        let room = Rect::new(area.left - 8, area.top, area.right + 8, area.bottom - bar);
        let (left, wide, top) = (area.left, area.width(), area.top - self.side_scroll);
        let mut y = top + 4;
        inside(ui, &room, |ui| {
            icon(ui, &Rect::sized(left, y + 1, 36, 36), &draft.path);
            self.field(ui, Rect::sized(left + 46, y, wide - 46 - 42, 38), Field::Name, "Name");
            ui.tool(sign::BIN, Rect::sized(left + wide - 36, y + 1, 36, 36), Act::Delete, false);
            y = said_card(ui, left, y + 50, wide, "", &said(&draft), tone(if draft.blocks { DANGER } else { ON })) + 10;
            if self.stale.contains(&draft.id) {
                y = hint(ui, left, y, wide, "Das Programm ist seitdem ein anderes, zum Beispiel nach einem Update. Die Regel gilt deshalb gerade nicht.", tone(CAUTION)) + 8;
                ui.button(Rect::sized(left, y, 150, 34), "Wieder erlauben", Act::Renew, false);
                y += 46;
            }
            let against = self.filters.iter().find(|other| other.id != draft.id && other.on && other.incoming == draft.incoming && other.blocks != draft.blocks && (other.is_at(&draft.path) || other.path.is_empty() || draft.path.is_empty())
                && other.nets & draft.nets != 0 && meets(other, &draft));
            if let Some(other) = against {
                y = hint(ui, left, y, wide, &format!("„{}“ sagt das Gegenteil. Blockieren gewinnt.", other.name), tone(CAUTION)) + 10;
            }
            ui.choice(Rect::sized(left, y, wide, 38), &[("Blockieren", Act::Blocks(true)), ("Erlauben", Act::Blocks(false))], usize::from(!draft.blocks));
            y += 50;
            let label = |ui: &mut View, y: &mut i32, text: &str| {
                ui.line(&BOLD, 13, left, &Rect::sized(left, *y, wide, 24), text, tone(MUTED));
                *y += 28;
            };
            label(ui, &mut y, "Programm");
            pick(ui, Rect::sized(left, y, wide, 38), program(&draft.path), Act::Program);
            y += 48;
            label(ui, &mut y, "Protokoll und Ports");
            ui.choice(Rect::sized(left, y, wide, 38), &[("TCP", Act::Protocol(Protocol::Tcp)), ("UDP", Act::Protocol(Protocol::Udp)), ("Alle", Act::Protocol(Protocol::Any))],
                match draft.protocol { Protocol::Tcp => 0, Protocol::Udp => 1, Protocol::Any => 2 });
            y += 46;
            self.field(ui, Rect::sized(left, y, wide, 38), Field::Ports, "Alle Ports");
            y += 46;
            if !self.is_right(Field::Ports) {
                y = hint(ui, left, y - 2, wide, "Ports sind Zahlen bis 65535, zum Beispiel 80, 8000-8010", tone(DANGER)) + 6;
            }
            label(ui, &mut y, if draft.incoming { "Von wo" } else { "Wohin" });
            pick(ui, Rect::sized(left, y, wide, 38), if self.typed { "Bestimmte Adressen" } else if draft.peers.near { "Eigenes Netz" } else { "Überall" }, Act::Peers);
            y += 46;
            if self.typed {
                self.field(ui, Rect::sized(left, y, wide, 38), Field::Peers, "192.168.1.20, 203.0.113.0/24");
                y += 46;
                if !self.is_right(Field::Peers) {
                    y = hint(ui, left, y - 2, wide, "Eine Adresse, ein Netz wie 203.0.113.0/24 oder ein Bereich wie 10.0.0.1-10.0.0.9", tone(DANGER)) + 6;
                }
            }
            label(ui, &mut y, "Gilt im Netz");
            for (name, net) in NETS {
                ui.line(&NORMAL, 14, left, &Rect::sized(left, y, wide, 36), name, tone(INK));
                switch(ui, left + wide - 44, y + 18, draft.nets & net != 0, Act::InNet(net));
                y += 38;
            }
            y += 4;
            label(ui, &mut y, "Wie lange");
            let until = match draft.until {
                Until::Always => "Immer".into(),
                Until::Restart => "Bis zum Neustart".into(),
                Until::Time(end) => {
                    let minute = local(end, self.zone).1;
                    format!("Bis {:02}:{:02}", minute / 60, minute % 60)
                }
            };
            pick(ui, Rect::sized(left, y, wide, 38), &until, Act::Until);
            y += 54;
        });
        self.most.1 = (y + self.side_scroll - room.bottom).max(0);
        if changed {
            let line = Rect::sized(left, room.bottom + 11, wide, 36);
            if self.busy {
                ui.middle(&NORMAL, 14, &line, "Wartet auf deine Antwort …", tone(MUTED));
            } else {
                let half = (wide - 10) / 2;
                ui.button(Rect::sized(left, line.top, half, 36), "Verwerfen", Act::Discard, false);
                ui.button(Rect::sized(left + half + 10, line.top, half, 36), "Übernehmen", Act::Apply, true);
            }
        }
    }
}
/// Können beide Regeln dieselbe Anfrage meinen? Nach Protokoll und Port
fn meets(a: &Filter, b: &Filter) -> bool {
    (a.protocol == b.protocol || a.protocol == Protocol::Any || b.protocol == Protocol::Any)
        && (a.ports.is_empty() || b.ports.is_empty() || a.ports.iter().any(|one| b.ports.iter().any(|two| one.0 <= two.1 && two.0 <= one.1)))
}
