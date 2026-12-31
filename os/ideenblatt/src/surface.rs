// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Fläche selbst: verschieben und vergrößern, Linien zwischen Elementen, Werkzeuge und Übersicht
use crate::{board::{Board, Item, Kind, Place}, item::{self, soft, Paper, View}, signs, state::{Act, Drag, State, Tool}, ICON, PAINTS};
use alloc::{format, vec, vec::Vec};
use blatt::Ui;
use grafik::{is_dark, mix, plate::Shadow, sign, theme::*, tone, Canvas, Rect, Scale, Surface, TextCache, NORMAL};

/// Welche Stelle links oben liegt, in 1/256 Punkten der Fläche, und wie groß alles ist, in Prozent
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sight {
    pub x: i64,
    pub y: i64,
    pub zoom: i32,
}
pub const LEAST: i32 = 20;
pub const MOST: i32 = 300;
/// Abstand der Punkte im Hintergrund
const DOTS: i32 = 28;
pub const TOOLS: [(Tool, &[sign::Stroke], &str, u32); 6] = [(Tool::Pick, signs::ARROW, "Auswählen", 0x56), (Tool::Note, signs::PAPER, "Zettel", 0x4e), (Tool::List, signs::TASKS, "Aufgaben", 0x54),
    (Tool::Pen, signs::PENCIL, "Zeichnen", 0x50), (Tool::Picture, signs::PICTURE, "Bild oder Datei", 0x42), (Tool::Area, signs::AREA, "Bereich", 0x52)];

impl Sight {
    /// So viele echte Punkte hat ein Punkt der Fläche, in Prozent.
    pub fn scale(&self, screen: Scale) -> Scale {
        Scale::small(screen.percent() * self.zoom / 100)
    }
    /// Echte Punkte ab der Ecke der Fläche in Punkte der Fläche
    pub fn world(&self, screen: Scale, x: i32, y: i32) -> Place {
        let percent = i64::from(self.scale(screen).percent());
        let to = |from: i64, at: i32| (from + i64::from(at) * 25_600 / percent).div_euclid(256) as i32;
        (to(self.x, x), to(self.y, y))
    }
    fn corner(&self, scale: Scale) -> (i32, i32) {
        let to = |value: i64| (value * i64::from(scale.percent())).div_euclid(25_600) as i32;
        (to(self.x), to(self.y))
    }
    /// Zwischen zwei Lagen, `part` bis 256
    pub fn between(self, to: Sight, part: i64) -> Sight {
        // Vergrößern wirkt gleichmäßig, wenn die Mitte mitläuft.
        let mix = |a: i64, b: i64| a + (b - a) * part / 256;
        Sight { x: mix(self.x, to.x), y: mix(self.y, to.y), zoom: mix(self.zoom.into(), to.zoom.into()) as i32 }
    }
}
/// Was alle Elemente zusammen einnehmen
pub fn bounds(board: &Board, today: i32) -> Option<Rect> {
    board.items.iter().map(|item| item.area(today, None)).reduce(|a, b| a.join(&b))
}
/// Zeigt alles in einem Feld dieser Größe, mit Platz für die Werkzeuge.
pub fn fit(board: &Board, today: i32, (wide, high): (i32, i32)) -> Sight {
    let Some(all) = bounds(board, today) else { return Sight { x: 0, y: 0, zoom: 100 } };
    let (room_x, room_y) = ((wide - 60).max(50), (high - 130).max(50));
    let zoom = (room_x * 100 / all.width().max(1)).min(room_y * 100 / all.height().max(1)).clamp(LEAST, 120);
    let start = |from: i32, length: i32, room: i32| i64::from(from) * 256 - (i64::from(30 + room / 2) * 25_600 / i64::from(zoom) - i64::from(length) * 128);
    Sight { x: start(all.left, all.width(), room_x), y: start(all.top, all.height(), room_y), zoom }
}
/// Wo eine Linie den Rand eines Elements trifft, auf dem Weg zu `to`. Beides in halben Punkten
fn edge(area: &Rect, to: (i64, i64)) -> (i64, i64) {
    let middle = (i64::from(area.left + area.right), i64::from(area.top + area.bottom));
    let (dx, dy) = (to.0 - middle.0, to.1 - middle.1);
    let (wide, high) = (i64::from(area.width()) + 16, i64::from(area.height()) + 16);
    // Bis zu der Kante, die zuerst kommt
    let part = (wide * 1024 / dx.abs().max(1)).min(high * 1024 / dy.abs().max(1)).min(1024);
    (middle.0 + dx * part / 1024, middle.1 + dy * part / 1024)
}
fn middle(area: &Rect) -> (i64, i64) {
    (i64::from(area.left + area.right), i64::from(area.top + area.bottom))
}
fn curve(ui: &mut View, a: (i64, i64), b: (i64, i64), color: u32) {
    let scale = i64::from(ui.canvas.scale().percent());
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let (one, two) = if dx.abs() > dy.abs() { ((a.0 + dx / 2, a.1), (b.0 - dx / 2, b.1)) } else { ((a.0, a.1 + dy / 2), (b.0, b.1 - dy / 2)) };
    let points: Vec<_> = (0..=24i64).map(|t| {
        let u = 24 - t;
        let part = |a: i64, one: i64, two: i64, b: i64| (u * u * u * a + 3 * u * u * t * one + 3 * u * t * t * two + t * t * t * b) * 128 / 13_824 * scale / 100;
        (part(a.0, one.0, two.0, b.0), part(a.1, one.1, two.1, b.1))
    }).collect();
    item::stroke(ui, &points, 563 * scale / 100, color);
    ui.canvas.dot((b.0 as i32 * 128, b.1 as i32 * 128), 4 * 256, color, 255);
}
/// Zeichnet alles auf einer Fläche. `faded` sagt, was gerade nicht gemeint ist.
fn contents(ui: &mut View, board: &Board, paper: &Paper, faded: impl Fn(&Item) -> bool, dragged: &Drag) {
    let seen = ui.canvas.visible().grown(40);
    let areas: Vec<Rect> = board.items.iter().map(|item| item.area(paper.today, paper.writing)).collect();
    let find = |id: u32| board.items.iter().position(|item| item.id == id).map(|at| &areas[at]);
    let is_area = |item: &Item| matches!(item.kind, Kind::Area(_));
    let line = mix(tone(MUTED), ui.sheet, 40);
    for pass in [true, false] {
        for (item, area) in board.items.iter().zip(&areas).filter(|one| is_area(one.0) == pass && !one.1.meet(&seen).is_empty()) {
            item::draw(ui, item, paper);
            if faded(item) {
                ui.plate(&area.grown(1), 15, (ui.sheet, 205), (0, 0), None);
            }
        }
        // Linien liegen auf den Bereichen, aber unter dem Rest.
        if pass {
            for &(a, b) in &board.links {
                if let (Some(a), Some(b)) = (find(a), find(b)) {
                    curve(ui, edge(a, middle(b)), edge(b, middle(a)), line);
                }
            }
        }
    }
    match dragged {
        Drag::Link(id, to) => if let Some(area) = find(*id) {
            let to = (2 * i64::from(to.0), 2 * i64::from(to.1));
            curve(ui, edge(area, to), to, ui.link);
        },
        Drag::Draw(points) => item::drawing(ui, points, (0, 0), ICON),
        Drag::Area(from, to) => {
            let area = Rect::new(from.0.min(to.0), from.1.min(to.1), from.0.max(to.0), from.1.max(to.1));
            ui.plate(&area, 20, (ICON, 30), (ICON, 140), None);
        }
        _ => {}
    }
}
/// Die ganze Fläche als Bild, doppelt so fein, solange es nicht riesig wird
pub fn image(board: &Board, paper: &Paper, cache: &mut TextCache) -> Option<Surface> {
    let all = bounds(board, paper.today)?.grown(40);
    let long = all.width().max(all.height());
    let scale = Scale::small((8000 * 100 / long.max(1)).min(200));
    let sheet = mix(tone(CANVAS), tone(SURFACE), 150);
    let mut image = Surface::scaled(all.width(), all.height(), scale, sheet)?;
    let mut canvas = Canvas::new(&mut image);
    let mut canvas = canvas.from(-all.left, -all.top);
    let mut ui = Ui { canvas: &mut canvas, cache, hits: vec![], hot: None, down: None, depths: vec![], lit: false, fill: crate::COLOR, link: crate::COLOR, sheet };
    contents(&mut ui, board, paper, |_| false, &Drag::None);
    Some(image)
}
impl State {
    /// Zeichnet die offene Fläche in `pane`.
    pub(crate) fn surface(&mut self, ui: &mut View, pane: &Rect) {
        let Some(at) = self.board() else { return };
        self.pane = *pane;
        if self.sights[at].is_none() {
            self.sights[at] = Some(fit(&self.boards[at], self.today, (pane.width(), pane.height())));
        }
        let sight = self.sight();
        let screen = ui.canvas.scale();
        let scale = sight.scale(screen);
        let corner = sight.corner(scale);
        ui.hit(*pane, Act::Pane);
        self.dots(ui, pane, scale, corner);
        let (hot, down, fill, link, sheet, lit) = (ui.hot, ui.down, ui.fill, ui.link, ui.sheet, ui.lit);
        let depths = core::mem::take(&mut ui.depths);
        let mut hits = vec![];
        let wanted = self.wanted();
        let cache = &mut *ui.cache;
        ui.canvas.zoomed(pane, scale, corner, |canvas| {
            let mut part = Ui { canvas, cache, hits: vec![], hot, down, depths: vec![], lit, fill, link, sheet };
            contents(&mut part, &self.boards[at], &self.paper(at), |item| wanted.as_ref().is_some_and(|wanted| !matches!(item.kind, Kind::Area(_)) && !item.has(wanted)), &self.drag);
            hits = part.hits;
        });
        ui.depths = depths;
        // Klickstellen gelten für das Fenster.
        let to = |value: i32, corner: i32, from: i32| screen.from(scale.to(value) - corner) + from;
        let place = |area: &Rect| Rect::new(to(area.left, corner.0, pane.left), to(area.top, corner.1, pane.top), to(area.right, corner.0, pane.left), to(area.bottom, corner.1, pane.top));
        if self.tool == Tool::Pick && matches!(self.drag, Drag::None) {
            ui.hits.extend(hits.iter().map(|(area, act)| (place(area).meet(pane), *act)).filter(|hit| hit.0.width() > 0 && hit.0.height() > 0));
        }
        if self.boards[at].items.is_empty() && matches!(self.drag, Drag::None) {
            let line = Rect::sized(pane.left, pane.top + pane.height() / 2 - 40, pane.width(), 30);
            ui.middle(&grafik::BOLD, 19, &line, "Noch leer", tone(MUTED));
            ui.middle(&NORMAL, 15, &line.moved(0, 32), "Ein Doppelklick legt einen Zettel hin.", tone(MUTED));
        }
        if let Some(item) = self.picked.and_then(|id| self.boards[at].find(id)).filter(|_| self.tool == Tool::Pick && matches!(self.drag, Drag::None) && self.writing.is_none()) {
            let area = place(&item.area(self.today, None));
            if !area.meet(pane).is_empty() {
                actions(ui, item, &area, pane);
            }
        }
        self.tools(ui, pane);
        self.overview(ui, at, pane, sight);
    }
    fn dots(&self, ui: &mut View, pane: &Rect, scale: Scale, corner: (i32, i32)) {
        let step = i64::from(DOTS * if scale.percent() * 100 / ui.canvas.scale().percent() < 50 { 3 } else { 1 }) * i64::from(scale.percent());
        let (color, area) = (mix(ui.sheet, tone(CONTROL), if is_dark() { 90 } else { 84 }), ui.canvas.scale().rect(pane));
        let wide = ui.canvas.scale().line(1).max(1) as i64 + i64::from(scale.percent() > 90);
        ui.canvas.real().rows(&area, |y, first, row| {
            let y = i64::from(y - area.top + corner.1) * 100;
            if y.rem_euclid(step) >= wide * 100 {
                return;
            }
            // Zum ersten Punkt in der Zeile und dann in ganzen Schritten
            let start = i64::from(first - area.left + corner.0) * 100;
            let mut next = start.div_euclid(step) * step;
            while next < start + row.len() as i64 * 100 {
                for x in 0..wide {
                    let at = (next - start).div_euclid(100) + x + i64::from((next - start).rem_euclid(100) > 0);
                    if let Some(pixel) = usize::try_from(at).ok().and_then(|at| row.get_mut(at)) {
                        *pixel = color;
                    }
                }
                next += step;
            }
        });
    }
    fn tools(&self, ui: &mut View, pane: &Rect) {
        let wide = TOOLS.len() as i32 * 47 + 9;
        let bar = Rect::sized(pane.left + (pane.width() - wide) / 2, pane.bottom - 70, wide, 54);
        ui.raised(&bar, 17);
        ui.hit(bar, Act::Nothing);
        for (at, (tool, strokes, name, key)) in TOOLS.into_iter().enumerate() {
            let (place, act) = (Rect::sized(bar.left + 6 + at as i32 * 47, bar.top + 6, 44, 42), Act::Tool(tool));
            if self.tool == tool {
                ui.plate(&place, 12, (ui.link, 44), (0, 0), None);
            } else {
                ui.hover(&place, 12, act);
            }
            ui.sign(strokes, &place, 20, if self.tool == tool { ui.link } else { tone(INK) });
            ui.hit(place, act);
            if ui.hot == Some(act) {
                let text = format!("{name} ({})", char::from(key as u8));
                let wide = NORMAL.width(&text, 13) + 20;
                let tip = Rect::sized((place.left + place.right - wide) / 2, bar.top - 34, wide, 27);
                ui.raised(&tip, 9);
                ui.middle(&NORMAL, 13, &tip, &text, tone(INK));
            }
        }
    }
    fn overview(&mut self, ui: &mut View, at: usize, pane: &Rect, sight: Sight) {
        let card = Rect::sized(pane.right - 190, pane.bottom - 146, 176, 130);
        ui.raised(&card, 16);
        ui.hit(card, Act::Nothing);
        let field = Rect::sized(card.left + 6, card.top + 6, 164, 88);
        ui.canvas.rounded(&field, 11, tone(if is_dark() { CANVAS } else { ELEVATED }));
        let seen = Rect::sized((sight.x >> 8) as i32, (sight.y >> 8) as i32, pane.width() * 100 / sight.zoom, pane.height() * 100 / sight.zoom);
        let all = bounds(&self.boards[at], self.today).map_or(seen, |all| all.join(&seen)).grown(20);
        // In Tausendsteln
        let part = (i64::from(field.width()) * 1000 / i64::from(all.width())).min(i64::from(field.height()) * 1000 / i64::from(all.height())).max(1);
        let shift = ((i64::from(field.width()) - i64::from(all.width()) * part / 1000) as i32 / 2, (i64::from(field.height()) - i64::from(all.height()) * part / 1000) as i32 / 2);
        let to = |x: i32, y: i32| (field.left + shift.0 + (i64::from(x - all.left) * part / 1000) as i32, field.top + shift.1 + (i64::from(y - all.top) * part / 1000) as i32);
        let small = |area: &Rect| {
            let ((left, top), (right, bottom)) = (to(area.left, area.top), to(area.right, area.bottom));
            Rect::new(left, top, right.max(left + 2), bottom.max(top + 2))
        };
        self.map = (field, all, part, shift);
        for pass in [true, false] {
            for item in self.boards[at].items.iter().filter(|item| matches!(item.kind, Kind::Area(_)) == pass) {
                let color = match item.kind { Kind::Area(_) | Kind::Note(_) => soft(item.color, if pass { 70 } else { 220 }), _ => mix(tone(CONTROL), tone(SURFACE), 60) };
                ui.plate(&small(&item.area(self.today, None)), 2, (color, 255), (0, 0), None);
            }
        }
        ui.plate(&small(&seen).meet(&field), 4, (ui.link, 16), (ui.link, 255), None);
        ui.hit(field, Act::Map);
        let row = Rect::sized(card.left + 6, field.bottom + 3, 164, 28);
        for (area, act, strokes) in [(Rect { right: row.left + 32, ..row }, Act::Smaller, signs::MINUS), (Rect { left: row.right - 32, ..row }, Act::Bigger, sign::PLUS)] {
            ui.tool(strokes, area, act, false);
        }
        let middle = Rect { left: row.left + 40, right: row.right - 40, ..row };
        ui.hover(&middle, 8, Act::Fit);
        ui.middle(&NORMAL, 13, &middle, &format!("{} %", sight.zoom), tone(INK));
        ui.hit(middle, Act::Fit);
    }
}
/// Was sich mit dem gewählten Element machen lässt, in einer Leiste darüber
fn actions(ui: &mut View, item: &Item, area: &Rect, pane: &Rect) {
    let paints = matches!(item.kind, Kind::Note(_) | Kind::Area(_) | Kind::Drawing(_));
    let mut tools: Vec<(&'static [sign::Stroke], Act, &str)> = vec![];
    match &item.kind {
        Kind::Note(_) => tools.push((signs::TASKS, Act::ToTasks, "Zu Aufgaben machen")),
        Kind::List(..) => tools.push((signs::WHEEL, Act::Wheel, "Glücksrad")),
        Kind::File(..) | Kind::Picture(..) => tools.push((signs::FOLDER, Act::Open, "Öffnen")),
        _ => {}
    }
    tools.extend([(signs::COPY, Act::Double, "Verdoppeln (Strg+D)"), (signs::TRASH, Act::Delete, "Löschen (Entf)")]);
    let wide = 12 + if paints { PAINTS.len() as i32 * 30 + 11 } else { 0 } + tools.len() as i32 * 37 - 3;
    let above = area.top - 56;
    let top = if above >= pane.top + 8 { above } else { (area.bottom + 12).clamp(pane.top + 8, pane.bottom - 130) };
    let bar = Rect::sized(area.left.clamp(pane.left + 8, (pane.right - 8 - wide).max(pane.left + 8)), top, wide, 44);
    ui.raised(&bar, 14);
    ui.hit(bar, Act::Nothing);
    let mut x = bar.left + 6;
    if paints {
        for (at, color) in PAINTS.into_iter().enumerate() {
            let place = Rect::sized(x, bar.top + 8, 28, 28);
            if item.color == color {
                ui.canvas.rounded(&place, 14, tone(INK));
                ui.canvas.rounded(&place.grown(-2), 12, tone(SURFACE));
            } else {
                ui.hover(&place, 14, Act::Color(at as u8));
            }
            ui.plate(&place.grown(-4), 10, (color, 255), (mix(color, 0, 30), 255), Some(Shadow { color, alpha: 60, blur: 4, down: 1 }));
            ui.hit(place, Act::Color(at as u8));
            x += 30;
        }
        ui.canvas.fill(&Rect::sized(x + 4, bar.top + 12, 1, 20), tone(BORDER));
        x += 11;
    }
    for (strokes, act, name) in tools {
        let place = Rect::sized(x, bar.top + 5, 34, 34);
        ui.tool(strokes, place, act, false);
        if ui.hot == Some(act) {
            let wide = NORMAL.width(name, 13) + 20;
            let tip = Rect::sized((place.left + (34 - wide) / 2).max(pane.left + 4), if bar.top >= pane.top + 40 { bar.top - 32 } else { bar.bottom + 5 }, wide, 27);
            ui.raised(&tip, 9);
            ui.middle(&NORMAL, 13, &tip, name, tone(INK));
        }
        x += 37;
    }
}
