// SPDX-License-Identifier: GPL-2.0-or-later
//! Rechts neben der Fläche: was die Automation darf, was sich am gewählten Schritt einstellen lässt oder welche Werte über eine Linie gingen
use crate::{signs, state::{is_field, Act, State, Target}, view::{tile, View}};
use ablauf::{bag, flow::{days, last, TROUBLES}, kind::{Sort, YES}, Node};
use alloc::{format, string::{String, ToString}, vec::Vec};
use aufgaben::words::moment;
use blatt::{parts::{hint, inside, pick, switch}, ui::wrap, Entry};
use grafik::{is_dark, sign, theme::*, tone, Color, Rect, BOLD, NORMAL};

const WEEK: [(&str, u8); 7] = [("Mo", 1), ("Di", 2), ("Mi", 3), ("Do", 4), ("Fr", 5), ("Sa", 6), ("So", 0)];

fn title(ui: &mut View, left: i32, top: i32, text: &str) {
    ui.line(&BOLD, 13, left, &Rect::sized(left, top, 1, 20), text, tone(MUTED));
}
/// Eine Karte mit Zeilen, links der Name, rechts der Wert
fn facts(ui: &mut View, area: &Rect, lines: &[(String, String)]) -> i32 {
    let card = Rect { bottom: area.top + 34 * lines.len() as i32 + 6, ..*area };
    ui.card(&card, 12);
    for (at, (name, value)) in lines.iter().enumerate() {
        let row = Rect::sized(card.left + 13, card.top + 3 + 34 * at as i32, card.width() - 26, 34);
        if at > 0 {
            ui.canvas.fill(&Rect::sized(row.left, row.top, row.width(), 1), tone(HAIRLINE));
        }
        ui.line(&NORMAL, 14, row.left, &row, name, tone(MUTED));
        let room = row.width() - NORMAL.width(name, 14) - 14;
        if NORMAL.width(value, 14) <= room { ui.right(&NORMAL, 14, &row, value, tone(INK)) } else { ui.within(&NORMAL, 14, row.right - room, &row, room, value, tone(INK)) }
    }
    card.bottom
}
/// Ein Kasten mit Text, etwa ein Fehler. Heraus kommt, wo er aufhört.
fn notice(ui: &mut View, area: &Rect, text: &str, color: Color, button: Option<(&str, Act)>) -> i32 {
    let lines = wrap(&NORMAL, 14, area.width() - 28, text);
    let card = Rect { bottom: area.top + 24 + 20 * lines.len() as i32 + if button.is_some() { 44 } else { 0 }, ..*area };
    ui.card(&card, 12);
    ui.canvas.rounded(&Rect::sized(card.left + 6, card.top + 12, 3, 20 * lines.len() as i32), 1, color);
    for (at, line) in lines.iter().enumerate() {
        ui.line(&NORMAL, 14, card.left + 16, &Rect::sized(0, card.top + 12 + 20 * at as i32, 1, 20), line, tone(INK));
    }
    if let Some((label, act)) = button {
        ui.button(Rect::new(card.left + 12, card.bottom - 46, card.right - 12, card.bottom - 12), label, act, false);
    }
    card.bottom
}
impl State {
    pub(crate) fn side(&mut self, ui: &mut View, area: &Rect) {
        let top = area.top - self.side_scroll;
        let mut end = top;
        inside(ui, area, |ui| {
            let place = Rect::new(area.left + 14, top + 14, area.right - 14, top + 14);
            end = if let Some(line) = self.line { self.data(ui, &place, line) } else if let Some(node) = self.node() { self.settings(ui, &place, node) } else { self.whole(ui, &place) };
        });
        self.side_most = (end + self.side_scroll + 16 - area.bottom).max(0);
        self.side_scroll = self.side_scroll.min(self.side_most);
    }
    fn whole(&self, ui: &mut View, place: &Rect) -> i32 {
        let Some(at) = self.at() else { return place.top };
        let auto = &self.autos[at];
        let (left, right, mut y) = (place.left, place.right, place.top);
        title(ui, left, y, "Diese Automation");
        ui.line(&NORMAL, 14, left, &Rect::sized(left, y + 28, 1, 36), "Eingeschaltet", tone(INK));
        switch(ui, right - 44, y + 46, auto.on, Act::Switch(at as u16));
        y += 74;
        let missing = auto.missing();
        if auto.on && !auto.is_ready() {
            // Eingeschaltet, aber seit der letzten Änderung wartet sie.
            let area = Rect::new(left, y, right, y);
            y = match auto.flow.problem() {
                Some((_, text)) => notice(ui, &area, &format!("Läuft gerade nicht. {text}."), tone(CAUTION), None),
                None => notice(ui, &area, &format!("Läuft gerade nicht. Neu dazugekommen: {}", missing.join(", ")), tone(CAUTION), Some(("Erlauben …", Act::Allow))),
            } + 14;
        }
        let last = self.history.iter().find(|line| line.file == auto.file);
        let lines = [("Zuletzt", last.map_or("Noch nie".into(), |line| moment(line.start, self.now))), ("Läufe", auto.runs.to_string()), ("Schritte", auto.flow.nodes.len().to_string())];
        y = facts(ui, &Rect::new(left, y, right, y), &lines.map(|(name, value)| (name.to_string(), value)));
        let rights = auto.flow.rights();
        if !rights.is_empty() {
            title(ui, left, y + 20, "Darf");
            y = rights_card(ui, &Rect::new(left, y + 46, right, y), &rights, &missing);
            y = hint(ui, left + 2, y + 10, right - left - 4, if auto.on { "Mehr als das kann sie nicht. Kommt etwas dazu, fragt NyuOS neu." } else { "Mehr als das kann sie nicht. NyuOS fragt, bevor sie das zum ersten Mal tut." }, tone(MUTED));
        }
        title(ui, left, y + 20, "Wenn etwas schiefgeht");
        let how = TROUBLES.iter().find(|one| one.0 == auto.flow.trouble).map_or("", |one| one.1);
        pick(ui, Rect::sized(left, y + 46, right - left, 38), how, Act::Trouble);
        y + 84
    }
    fn settings(&self, ui: &mut View, place: &Rect, node: &Node) -> i32 {
        let (left, right, mut y) = (place.left, place.right, place.top);
        let wide = right - left;
        tile(ui, node.kind, &Rect::sized(left, y, 36, 36), false);
        ui.within(&BOLD, 14, left + 48, &Rect::sized(0, y - 1, 1, 20), wide - 92, node.kind.title(), tone(INK));
        ui.line(&NORMAL, 13, left + 48, &Rect::sized(0, y + 19, 1, 18), node.kind.group().title(), tone(MUTED));
        ui.tool(signs::BIN, Rect::sized(right - 34, y + 1, 34, 34), Act::Drop, false);
        y += 54;
        if let Some(failure) = self.report().and_then(|report| report.failures.iter().find(|one| one.node == node.id)) {
            y = notice(ui, &Rect::new(left, y, right, y), &failure.text, tone(DANGER), (!self.dry).then_some(("Nochmal versuchen", Act::Again))) + 14;
        }
        if node.kind.needs_file() && self.flow().is_some_and(|flow| !flow.offers(node.id).contains(&"Datei")) {
            y = notice(ui, &Rect::new(left, y, right, y), "Dieser Schritt braucht eine Datei. Verbinde ihn mit „Neue Datei“ oder „Für jede Datei“.", tone(CAUTION), None) + 14;
        }
        for param in node.params() {
            let at = node.kind.params().iter().position(|one| one.name == param.name).unwrap_or(0) as u8;
            let (act, value) = (Act::Param(at), node.get(param.name));
            if param.sort == Sort::Switch {
                ui.line(&NORMAL, 14, left, &Rect::sized(left, y, 1, 36), param.name, tone(INK));
                switch(ui, right - 44, y + 18, value == YES, act);
                y += 48;
                continue;
            }
            title(ui, left, y, param.name);
            if param.sort == Sort::Filled {
                let tool = Rect::sized(right - 28, y - 5, 28, 28);
                ui.tool(signs::VALUE, tool, Act::Value(at), false);
                if ui.hot == Some(Act::Value(at)) {
                    ui.right(&NORMAL, 13, &Rect::new(left, y, tool.left - 6, y + 20), "Wert einsetzen", tone(MUTED));
                }
            }
            let area = Rect::sized(left, y + 26, wide, 38);
            match param.sort {
                Sort::Choice(_) => pick(ui, area, value, act),
                Sort::Folder | Sort::Program => {
                    let back = ui.key(area, 9, act, tone(if is_dark() { ELEVATED } else { SURFACE }));
                    ui.sign(if param.sort == Sort::Folder { signs::FOLDER } else { signs::WINDOW }, &Rect::sized(back.left + 9, back.top, 22, back.height()), 17, tone(MUTED));
                    let (text, color) = match value {
                        "" => (if param.sort == Sort::Folder { "Ordner wählen …" } else { "Programm oder Datei wählen …" }, tone(MUTED)),
                        "{Laufwerk}" => ("Das angesteckte Laufwerk", tone(INK)),
                        _ => (last(value), tone(INK)),
                    };
                    ui.within(&NORMAL, 14, back.left + 39, &back, back.width() - 50, text, color);
                    if ui.hot == Some(act) && value.contains('\\') {
                        y = hint(ui, left + 2, y + 70, wide - 4, value, tone(MUTED)) - 70;
                    }
                }
                Sort::Days => {
                    let chosen = days(value);
                    for (at, (name, day)) in WEEK.into_iter().enumerate() {
                        let cut = |at: i32| left + at * (wide + 5) / 7;
                        let place = Rect::new(cut(at as i32), area.top, cut(at as i32 + 1) - 5, area.bottom);
                        let on = chosen >> day & 1 == 1;
                        let back = if on { ui.fill } else { tone(if is_dark() { ELEVATED } else { SURFACE }) };
                        let place = ui.key(place, 9, Act::Day(day), back);
                        ui.middle(&BOLD, 13, &place, name, if on { WHITE } else { tone(INK) });
                    }
                }
                sort => {
                    let area = if matches!(sort, Sort::Time | Sort::Number(..)) { Rect::sized(left, area.top, 110, 38) } else { area };
                    debug_assert!(is_field(sort));
                    self.field(ui, area, act, Target::Param(node.id, at), if param.needed { "" } else { "Kann leer bleiben" });
                }
            }
            y += 80;
        }
        if node.kind.is_watched() || node.kind == ablauf::Kind::Idle {
            y = hint(ui, left + 2, y - 4, wide - 4, match node.kind {
                ablauf::Kind::File => "Startet für jede neue Datei, sobald sie fertig geschrieben ist.",
                ablauf::Kind::Drive => "Startet, sobald ein Laufwerk dazukommt.",
                ablauf::Kind::Idle => "Startet, wenn zehn Minuten lang niemand etwas tut.",
                _ => "Startet jedes Mal, wenn das Programm aufgeht oder endet.",
            }, tone(MUTED)) + 14;
        }
        title(ui, left, y, "Name");
        self.field(ui, Rect::sized(left, y + 26, wide, 38), Act::NodeName, Target::Name(node.id), node.kind.title());
        y += 78;
        if !node.kind.is_start() {
            let place = ui.key(Rect::sized(left, y, wide, 36), 9, Act::Only, tone(if is_dark() { ELEVATED } else { SURFACE }));
            let text = BOLD.width("Nur diesen Schritt", 14);
            let from = place.left + (place.width() - text - 26) / 2;
            ui.sign(sign::PLAY, &Rect::sized(from, place.top, 18, place.height()), 16, tone(INK));
            ui.line(&BOLD, 14, from + 26, &place, "Nur diesen Schritt", tone(INK));
            y += 36;
        }
        y
    }
    pub(crate) fn field(&self, ui: &mut View, area: Rect, act: Act, target: Target, text: &str) {
        let style = self.style(target);
        match &self.writing {
            Some((now, entry)) if *now == target => entry.draw(ui, area, act, &style, text),
            _ => {
                let mut entry = Entry::new(&self.text(target));
                entry.go(0, false);
                entry.draw(ui, area, act, &style, text);
            }
        }
    }
    fn data(&self, ui: &mut View, place: &Rect, line: usize) -> i32 {
        let (left, right, mut y) = (place.left, place.right, place.top);
        let found = self.flow().and_then(|flow| flow.links.get(line).map(|link| (flow, *link))).and_then(|(flow, link)| {
            let pass = self.report()?.passes.iter().find(|pass| pass.link == (link.from, link.port, link.to))?;
            Some((flow.node(link.from)?, pass))
        });
        let Some((node, pass)) = found else { return y };
        tile(ui, node.kind, &Rect::sized(left, y, 32, 32), false);
        ui.within(&BOLD, 14, left + 44, &Rect::sized(0, y, 1, 32), right - left - 44, &format!("Werte nach „{}“", node.name), tone(INK));
        y += 46;
        let at = self.bag.min(pass.bags.len().saturating_sub(1));
        if pass.count > 1 {
            let row = Rect::new(left, y, right, y + 32);
            ui.line(&NORMAL, 14, left + 2, &row, &format!("{} von {}", at + 1, pass.count), tone(INK));
            for (place, act, strokes, on) in [(Rect { left: right - 68, right: right - 36, ..row }, Act::More(-1), sign::BACK, at > 0), (Rect { left: right - 32, ..row }, Act::More(1), sign::FORWARD, at + 1 < pass.bags.len())] {
                if on { ui.tool(strokes, place, act, false) } else { ui.sign(strokes, &place, 17, tone(FAINT)) }
            }
            y += 40;
        }
        let lines: Vec<(String, String)> = pass.bags.get(at).map_or(Vec::new(), |bag| bag.0.iter().map(|(name, value)| {
            let text = bag::shown(name, value);
            let text = if matches!(&name[..], "Datei" | "Ordner" | "Programm") { last(&text).to_string() } else { text.lines().next().unwrap_or("").to_string() };
            (name.clone(), if text.is_empty() { "Leer".into() } else { text })
        }).collect());
        if lines.is_empty() {
            return hint(ui, left + 2, y, right - left - 4, "Hier ging es weiter, neue Werte gab es dabei keine.", tone(MUTED));
        }
        y = facts(ui, &Rect::new(left, y, right, y), &lines);
        hint(ui, left + 2, y + 12, right - left - 4, "Jeden Wert kannst du in späteren Schritten benutzen.", tone(MUTED))
    }
}
/// Was sie darf, mit Haken. Was noch nicht erlaubt ist, hat einen Punkt.
pub fn rights_card(ui: &mut View, area: &Rect, rights: &[String], missing: &[String]) -> i32 {
    let room = area.width() - 56;
    let all: Vec<Vec<String>> = rights.iter().map(|right| wrap(&NORMAL, 14, room, right)).collect();
    let tall: i32 = all.iter().map(|lines| 14 + 20 * lines.len() as i32).sum();
    let card = Rect { bottom: area.top + tall + 6, ..*area };
    ui.card(&card, 12);
    let mut y = card.top + 3;
    for (lines, right) in all.iter().zip(rights) {
        if y > card.top + 3 {
            ui.canvas.fill(&Rect::sized(card.left + 13, y, card.width() - 26, 1), tone(HAIRLINE));
        }
        let mark = Rect::sized(card.left + 12, y + 7, 20, 20);
        if missing.contains(right) { ui.canvas.rounded(&Rect::sized(mark.left + 7, mark.top + 7, 7, 7), 3, tone(CAUTION)) } else { ui.sign(sign::CHECK, &mark, 17, tone(ON)) }
        for (at, line) in lines.iter().enumerate() {
            ui.line(&NORMAL, 14, card.left + 43, &Rect::sized(0, y + 7 + 20 * at as i32, 1, 20), line, tone(INK));
        }
        y += 14 + 20 * lines.len() as i32;
    }
    card.bottom
}
