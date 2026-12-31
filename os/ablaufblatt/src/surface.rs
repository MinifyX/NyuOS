// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Fläche mit den Bausteinen, den Linien dazwischen und der Auswahl neuer Schritte
use crate::{signs, state::{Act, Drag, State, Target}, view::{tile, View}};
use ablauf::{kind::Group, Flow, Link, Node};
use alloc::{format, vec::Vec};
use blatt::{parts::inside, sight::{curve, stage}, Sight};
use grafik::{is_dark, mix, plate::Shadow, sign, theme::*, tone, Color, Rect, BOLD, NORMAL};

pub const WIDE: i32 = 232;
pub const HIGH: i32 = 72;

pub fn node_area(node: &Node) -> Rect {
    Rect::sized(node.x, node.y, WIDE, HIGH)
}
pub fn bounds(flow: &Flow) -> Option<Rect> {
    flow.nodes.iter().map(node_area).reduce(|a, b| a.join(&b))
}
/// Mitte eines Anschlusses
fn port(node: &Node, port: u8) -> (i32, i32) {
    (node.x + WIDE, node.y + match (node.kind.ports().len(), port) { (1, _) => HIGH / 2, (_, 0) => 20, _ => 52 })
}
fn line(ui: &mut View, a: (i32, i32), b: (i32, i32), color: Color) {
    let bend = ((b.0 - a.0).abs() * 45 / 100).max(46);
    let half = |x: i32, y: i32| (i64::from(x) * 2, i64::from(y) * 2);
    curve(ui, [half(a.0, a.1), half(a.0 + bend, a.1), half(b.0 - bend, b.1), half(b.0, b.1)], 600, color);
}
impl State {
    pub(crate) fn surface(&mut self, ui: &mut View, pane: &Rect) {
        self.pane = *pane;
        let Some(at) = self.at() else { return };
        if self.sight.is_none() {
            self.sight = Some(bounds(&self.autos[at].flow).map_or(Sight { x: 0, y: 0, zoom: 100 }, |all| Sight::fit(&all, (pane.width(), pane.height()))));
        }
        ui.hit(*pane, Act::Pane);
        let sight = self.sight();
        let this = &*self;
        let hits = stage(ui, pane, sight, |part| this.contents(part, &this.autos[at].flow));
        if self.picker.is_none() {
            ui.hits.extend(hits);
        }
        if self.autos[at].flow.nodes.is_empty() && self.picker.is_none() {
            let line = Rect::sized(pane.left, pane.top + pane.height() / 2 - 40, pane.width(), 30);
            ui.middle(&BOLD, 19, &line, "Noch leer", tone(MUTED));
            ui.middle(&NORMAL, 15, &line.moved(0, 32), "Mit „Schritt“ suchst du dir aus, womit sie losgeht.", tone(MUTED));
        }
        self.tools(ui, pane);
        if self.picker.is_some() {
            self.pick_list(ui, pane);
        }
    }
    fn contents(&self, ui: &mut View, flow: &Flow) {
        let plain = mix(tone(MUTED), ui.sheet, 90);
        let report = self.report();
        let live = self.live();
        let mut counts = Vec::new();
        for (at, link) in flow.links.iter().enumerate() {
            let (Some(from), Some(to)) = (flow.node(link.from), flow.node(link.to)) else { continue };
            let (a, b) = (port(from, link.port), (to.x, to.y + HIGH / 2));
            let count = passed(report, link);
            let color = if self.line == Some(at) { ui.link } else if count.is_some() { tone(ON) } else { plain };
            line(ui, a, b, color);
            counts.push((at, ((a.0 + b.0) / 2, (a.1 + b.1) / 2), count));
        }
        if let Drag::Link(id, from, to) = self.drag {
            if let Some(node) = flow.node(id) {
                line(ui, port(node, from), to, ui.link);
            }
        }
        for (at, (x, y), count) in counts {
            let act = Act::Link(at as u16);
            let text = count.map(|count| format!("{count}"));
            let wide = text.as_ref().map_or(22, |text| (BOLD.width(text, 12) + 14).max(24));
            let area = Rect::sized(x - wide / 2, y - 12, wide, 24);
            let on = self.line == Some(at);
            match text {
                Some(text) => {
                    let back = if on { ui.fill } else { tone(SURFACE) };
                    ui.plate(&area, 12, (back, 255), (if on { back } else { tone(HAIRLINE) }, 255), Some(Shadow { color: 0x1b1a1f, alpha: 40, blur: 6, down: 2 }));
                    ui.middle(&BOLD, 12, &area, &text, if on { WHITE } else { tone(INK) });
                }
                None if ui.hot == Some(act) => {
                    ui.plate(&area, 11, (tone(SURFACE), 255), (tone(BORDER), 255), None);
                    ui.sign(sign::PLUS, &area, 14, tone(INK));
                }
                None => ui.canvas.rounded(&Rect::sized(x - 4, y - 4, 8, 8), 4, plain),
            }
            ui.hit(area.grown(3), act);
        }
        // Der gewählte liegt oben.
        for node in flow.nodes.iter().filter(|node| self.picked != Some(node.id)).chain(self.node()) {
            let state = match live {
                Some(live) if live.now == Some(node.id) => Mark::Now,
                Some(live) => live.done.iter().find(|one| one.0 == node.id).map_or(Mark::None, |one| if one.1 { Mark::Good } else { Mark::Bad }),
                None => report.and_then(|report| report.marks.iter().find(|mark| mark.node == node.id)).map_or(Mark::None, |mark| if mark.bad > 0 { Mark::Bad } else { Mark::Good }),
            };
            self.block(ui, node, state);
        }
    }
    fn block(&self, ui: &mut View, node: &Node, state: Mark) {
        let area = node_area(node);
        let picked = self.picked == Some(node.id);
        let dark = is_dark();
        let shadow = Some(Shadow { color: 0x1b1a1f, alpha: if dark { 90 } else { 34 }, blur: 16, down: 5 });
        let (back, edge) = (if dark { ELEVATED } else { SURFACE }, if picked { ui.link } else if state == Mark::Now { 0x2f8fe0 } else { tone(if dark { BORDER } else { HAIRLINE }) });
        let act = Act::Node(node.id);
        // Auslöser sind links rund.
        let round = if node.kind.is_start() { HIGH / 2 } else { 18 };
        for (grown, color, shadow) in [(if picked || state == Mark::Now { 2 } else { 1 }, edge, shadow), (0, if ui.hot == Some(act) { mix(tone(back), tone(INK), 6) } else { tone(back) }, None)] {
            let area = area.grown(grown);
            // Zwei halbe Formen nebeneinander: links vielleicht ganz rund, rechts wie die anderen
            let (all, middle) = (area.grown(40), area.left + area.width() / 2);
            for (half, radius) in [(Rect { right: middle, ..all }, round), (Rect { left: middle, ..all }, 18)] {
                inside(ui, &half, |ui| ui.plate(&area, radius + grown, (color, 255), (0, 0), shadow));
            }
        }
        ui.hit(area, act);
        let icon = Rect::sized(node.x + if node.kind.is_start() { 18 } else { 14 }, node.y + 16, 40, 40);
        tile(ui, node.kind, &icon, false);
        let left = icon.right + 12;
        let wide = area.right - 16 - left;
        ui.within(&BOLD, 14, left, &Rect::sized(left, node.y + 16, wide, 20), wide, &node.name, tone(INK));
        let problem = node.problem().is_some();
        ui.within(&NORMAL, 12, left, &Rect::sized(left, node.y + 37, wide, 18), wide, &node.about(), if problem { tone(CAUTION) } else { tone(MUTED) });
        for (at, name) in node.kind.ports().iter().enumerate() {
            let (x, y) = port(node, at as u8);
            let act = Act::Port(node.id, at as u8);
            let hot = ui.hot == Some(act);
            let place = Rect::sized(x - 9, y - 9, 18, 18);
            ui.canvas.rounded(&place, 9, if hot { ui.link } else { mix(tone(MUTED), tone(SURFACE), 40) });
            ui.canvas.rounded(&place.grown(-2), 7, if hot { ui.link } else { tone(SURFACE) });
            if hot {
                ui.sign(sign::PLUS, &place, 12, WHITE);
            }
            if !name.is_empty() {
                ui.text(&BOLD, 12, x + 13, if at == 0 { y - 21 } else { y + 6 }, name, tone(MUTED));
            }
            ui.hit(place.grown(5), act);
        }
        let color = match state { Mark::Good => tone(ON), Mark::Bad => tone(DANGER), _ => return };
        let badge = Rect::sized(area.right - 18, area.top - 10, 22, 22);
        ui.canvas.rounded(&badge, 11, color);
        ui.sign(if state == Mark::Good { sign::CHECK } else { blatt::ui::CROSS }, &badge, 15, WHITE);
    }
    fn tools(&self, ui: &mut View, pane: &Rect) {
        let runs = self.live().is_some();
        let small = pane.width() < 560;
        let run = if runs { "Anhalten" } else { "Ausprobieren" };
        let text = |text: &str| if small { 42 } else { 46 + NORMAL.width(text, 14) };
        let widths = [text("Schritt"), 58 + BOLD.width(run, 14), text("Probelauf"), 42];
        let wide = widths.iter().sum::<i32>() + 12 + 3 * 6;
        let bar = Rect::sized(pane.left + (pane.width() - wide) / 2, pane.bottom - 72, wide, 56);
        ui.raised(&bar, 18);
        ui.hit(bar, Act::Nothing);
        let mut x = bar.left + 6;
        for (at, (act, strokes, name)) in [(Act::Step, sign::PLUS, "Schritt"), (Act::Run, if runs { signs::STOP } else { sign::PLAY }, run), (Act::Dry, sign::CHECK, "Probelauf"), (Act::Fit, signs::FIT, "")].into_iter().enumerate() {
            let area = Rect::sized(x, bar.top + 7, widths[at], 42);
            x = area.right + 6;
            if act == Act::Run {
                let place = ui.key(area, 12, act, ui.fill);
                ui.sign(strokes, &Rect::sized(place.left + 10, place.top, 24, place.height()), 17, WHITE);
                ui.line(&BOLD, 14, place.left + 40, &place, name, WHITE);
                continue;
            }
            ui.hover(&area, 12, act);
            ui.hit(area, act);
            let sign_at = Rect::sized(area.left + 9, area.top, 24, area.height());
            if act == Act::Dry {
                ui.check(sign_at.left + 3, area.top + 12, self.dry);
            } else {
                ui.sign(strokes, &sign_at, 18, tone(INK));
            }
            if !small && !name.is_empty() {
                ui.line(&NORMAL, 14, area.left + 38, &area, name, tone(INK));
            }
        }
        let tip = match ui.hot {
            Some(Act::Dry) if self.dry => "Nichts wird verschoben, gelöscht oder gestartet",
            Some(Act::Dry) => "Alle Schritte wirken jetzt echt",
            Some(Act::Fit) => "Alles zeigen (Strg+0)",
            Some(Act::Step) if small => "Schritt",
            _ => return,
        };
        let wide = NORMAL.width(tip, 13) + 22;
        let area = Rect::sized(pane.left + (pane.width() - wide) / 2, bar.top - 36, wide, 28);
        ui.raised(&area, 9);
        ui.middle(&NORMAL, 13, &area, tip, tone(INK));
    }
    fn pick_list(&mut self, ui: &mut View, pane: &Rect) {
        let kinds = self.kinds();
        let wide = (pane.width() - 24).min(560);
        let columns = if wide >= 430 { 2 } else { 1 };
        // Überschriften und je Gruppe die Zeilen
        let groups: Vec<_> = [Group::Start, Group::Pc, Group::Flow].into_iter().map(|group| (group, kinds.iter().copied().filter(|kind| kind.group() == group).collect::<Vec<_>>())).filter(|one| !one.1.is_empty()).collect();
        let tall = groups.iter().map(|one| 34 + 45 * ((one.1.len() as i32 + columns - 1) / columns)).sum::<i32>().max(60) + 8;
        let high = (tall + 64).min(pane.height() - 100).max(120);
        let area = Rect::sized(pane.left + (pane.width() - wide) / 2, (pane.bottom - 84 - high).max(pane.top + 8), wide, high);
        ui.raised(&area, 18);
        ui.hit(area, Act::Picker);
        let field = Rect::sized(area.left + 13, area.top + 13, wide - 26, 40);
        if let Some((Target::Search, entry)) = &self.writing {
            entry.draw(ui, field, Act::Search, &self.style(Target::Search), "Schritt suchen");
        }
        let list = Rect::new(area.left + 8, field.bottom + 5, area.right - 8, area.bottom - 6);
        let Some(picker) = &mut self.picker else { return };
        let most = (tall - list.height()).max(0);
        // Was die Tasten wählen, bleibt zu sehen.
        let hot = kinds.get(picker.hot).copied();
        picker.scroll = picker.scroll.clamp(0, most);
        let scroll = picker.scroll;
        if groups.is_empty() {
            ui.middle(&NORMAL, 14, &list, "So etwas gibt es noch nicht.", tone(MUTED));
        }
        let mut shift = 0;
        inside(ui, &list, |ui| {
            let mut y = list.top - scroll;
            for (group, kinds) in &groups {
                ui.line(&BOLD, 13, list.left + 11, &Rect::sized(0, y + 6, 1, 24), group.title(), tone(MUTED));
                y += 34;
                for (at, &kind) in kinds.iter().enumerate() {
                    let at = at as i32;
                    let cell = list.width() / columns;
                    let place = Rect::sized(list.left + at % columns * cell + 3, y + at / columns * 45, cell - 6, 43);
                    let act = Act::Kind(kind);
                    if hot == Some(kind) {
                        ui.canvas.rounded(&place, 11, tone(if is_dark() { ELEVATED } else { SELECTED }));
                        shift = if place.top < list.top { place.top - list.top } else { (place.bottom - list.bottom).max(0) };
                    }
                    ui.hover(&place, 11, act);
                    tile(ui, kind, &Rect::sized(place.left + 10, place.top + 7, 29, 29), false);
                    ui.within(&NORMAL, 14, place.left + 50, &place, place.width() - 56, kind.title(), tone(INK));
                    ui.hit(place, act);
                }
                y += 45 * ((kinds.len() as i32 + columns - 1) / columns);
            }
        });
        if picker.hot > 0 && shift != 0 {
            picker.scroll = (picker.scroll + shift).clamp(0, most);
        }
    }
}
#[derive(Clone, Copy, PartialEq)]
enum Mark {
    None,
    Now,
    Good,
    Bad,
}
/// Wie oft etwas über eine Linie ging
fn passed(report: Option<&ablauf::run::Report>, link: &Link) -> Option<u32> {
    report?.passes.iter().find(|pass| pass.link == (link.from, link.port, link.to)).map(|pass| pass.count)
}
