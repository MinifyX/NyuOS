// SPDX-License-Identifier: GPL-2.0-or-later
//! Wie die Elemente auf einer Fläche aussehen, gerechnet in den Punkten der Fläche
use crate::{board::{Item, Kind, Place, Task}, date::{self, Day}, picture::Picture, signs, state::{Act, Spot, Target}, text::{self, Look, Pen, HEAD, NOTE, SMALL, TASK, TITLE}, COLOR};
use alloc::{collections::BTreeMap, format, string::String, vec::Vec};
use blatt::{trace::trace, Ui};
use grafik::{is_dark, mix, plate::Shadow, sign, theme::*, tone, Color, Rect, BOLD, NORMAL};

pub type View<'a, 'b> = Ui<'a, 'b, Act>;
pub type Pictures = BTreeMap<String, Option<Picture>>;
/// Alles, was man zum Zeichnen eines Elements wissen muss
pub struct Paper<'a> {
    pub board: u16,
    pub today: Day,
    pub pictures: &'a Pictures,
    pub writing: Option<(Target, &'a Pen)>,
    pub picked: Option<u32>,
    /// Zum Ansehen, nicht zum Anfassen: ohne Griffe und Knöpfe
    pub still: bool,
}
const SIDE: i32 = 15;
const ROW: i32 = 34;
const TOP: i32 = 42;
const BELOW: i32 = 8;
/// Vor dem Text einer Aufgabe
const BOX: i32 = 31;
const FRAME: i32 = 6;
const CAPTION: i32 = 30;

/// Zettel und Bereiche in ihrer Farbe
pub fn soft(color: Color, strong: u32) -> Color {
    mix(tone(SURFACE), color, if is_dark() { strong * 3 / 4 } else { strong })
}
fn day_wide(task: &Task, today: Day) -> i32 {
    task.day.map_or(0, |day| NORMAL.width(&date::name(day, today), 13).max(BOLD.width(&date::name(day, today), 13)) + 12)
}
impl Item {
    fn pen<'a>(&self, writing: Option<(Target, &'a Pen)>) -> Option<&'a Pen> {
        writing.filter(|one| one.0 == Target::Item(self.id)).map(|one| one.1)
    }
    /// Wo sein Text steht, ab der Ecke des Elements, wie breit er sein darf und wie er aussieht
    pub fn text_place(&self) -> (Place, i32, Look) {
        match self.kind {
            Kind::Note(_) => ((SIDE, 13), self.wide - 2 * SIDE, NOTE),
            Kind::List(..) => ((SIDE, 10), self.wide - 2 * SIDE - 60, TITLE),
            Kind::Area(_) => ((18, 10), self.wide - 36, HEAD),
            Kind::Picture(..) => ((SIDE - 2, FRAME + self.high + 6), self.wide - 2 * SIDE + 4, SMALL),
            Kind::File(..) | Kind::Drawing(_) => ((SIDE + 50, 14), self.wide - 2 * SIDE - 50, TITLE),
        }
    }
    /// Oberkante, Höhe und Breite des Texts jeder Zeile einer Liste, dahinter die Zeile für eine neue Aufgabe
    pub fn rows(&self, today: Day, writing: Option<(Target, &Pen)>) -> Vec<(i32, i32, i32)> {
        let Kind::List(_, tasks) = &self.kind else { return Vec::new() };
        let mut top = TOP;
        let mut out = Vec::with_capacity(tasks.len() + 1);
        let mut push = |text: &str, wide: i32| {
            let high = (text::high(text, TASK, wide) + ROW - TASK.high).max(ROW);
            out.push((top, high, wide));
            top += high;
        };
        for (at, task) in tasks.iter().enumerate() {
            let pen = writing.filter(|one| matches!(one.0, Target::Task(spot) if spot.id == self.id && spot.task as usize == at));
            push(pen.map_or(&task.text, |one| one.1.text()), self.wide - 2 * SIDE - BOX - day_wide(task, today));
        }
        push(writing.filter(|one| one.0 == Target::New(self.id)).map_or("", |one| one.1.text()), self.wide - 2 * SIDE - BOX);
        out
    }
    /// So hoch ist es mit allem darin.
    pub fn tall(&self, today: Day, writing: Option<(Target, &Pen)>) -> i32 {
        let ((_, top), wide, look) = self.text_place();
        match &self.kind {
            Kind::Note(text) => text::high(self.pen(writing).map_or(text, Pen::text), look, wide) + top + 14,
            Kind::List(..) => self.rows(today, writing).last().map_or(TOP, |row| row.0 + row.1) + BELOW,
            Kind::Picture(name, _) => self.high + 2 * FRAME + if name.is_empty() && self.pen(writing).is_none() { 0 } else { CAPTION - FRAME },
            Kind::File(..) => 68,
            Kind::Area(_) | Kind::Drawing(_) => self.high.max(8),
        }
    }
    pub fn area(&self, today: Day, writing: Option<(Target, &Pen)>) -> Rect {
        Rect::sized(self.x, self.y, self.wide, self.tall(today, writing))
    }
}
/// Legt eine Farbe für die Schrift auf einen Bereich.
fn deep(color: Color) -> Color {
    mix(tone(INK), color, if is_dark() { 170 } else { 120 })
}
fn size(bytes: u64) -> String {
    match bytes {
        0..1000 => format!("{bytes} Byte"),
        1000..1_000_000 => format!("{} KB", bytes / 1000),
        1_000_000..1_000_000_000 => format!("{},{} MB", bytes / 1_000_000, bytes / 100_000 % 10),
        _ => format!("{},{} GB", bytes / 1_000_000_000, bytes / 100_000_000 % 10),
    }
}
pub fn draw(ui: &mut View, item: &Item, paper: &Paper) {
    let mut area = item.area(paper.today, paper.writing);
    if paper.still && matches!(item.kind, Kind::List(..)) {
        // Ohne den Platz für eine neue Aufgabe
        area.bottom -= ROW;
    }
    let picked = paper.picked == Some(item.id) && !paper.still;
    let (dark, ink) = (is_dark(), tone(INK));
    let shadow = Some(Shadow { color: 0x1b1a1f, alpha: if dark { 70 } else { 34 }, blur: 9, down: 3 });
    let ((left, top), wide, look) = item.text_place();
    let at = (area.left + left, area.top + top);
    let radius = if matches!(item.kind, Kind::Area(_)) { 20 } else { 15 };
    if picked {
        ui.plate(&area.grown(3), radius + 3, (0, 0), (0, 0), None);
        ui.canvas.rounded(&area.grown(3), radius + 3, ui.link);
        if matches!(item.kind, Kind::Area(_) | Kind::Drawing(_)) {
            ui.canvas.rounded(&area.grown(1), radius + 1, ui.sheet);
        }
    }
    if !paper.still {
        ui.hit(area, Act::Item(item.id));
    }
    match &item.kind {
        Kind::Note(text) => {
            let fill = soft(item.color, 116);
            ui.plate(&area, radius, (fill, 255), (mix(fill, item.color, 60), 255), shadow);
            match item.pen(paper.writing) {
                Some(pen) => pen.draw(ui, look, at, wide, ink, "Schreib los"),
                None => text::draw(ui, text, look, at, wide, ink),
            }
        }
        Kind::Area(name) => {
            ui.plate(&area, radius, (item.color, if dark { 34 } else { 26 }), (item.color, 110), None);
            match item.pen(paper.writing) {
                Some(pen) => pen.draw(ui, look, at, wide, deep(item.color), "Name"),
                None => ui.within(&BOLD, look.size, at.0, &Rect::sized(at.0, at.1, wide, look.high), wide, name, deep(item.color)),
            }
        }
        Kind::List(name, tasks) => {
            card(ui, &area, radius);
            let done = tasks.iter().filter(|task| task.done).count();
            match item.pen(paper.writing) {
                Some(pen) => pen.draw(ui, look, at, wide, ink, "Name der Liste"),
                None => ui.within(&BOLD, look.size, at.0, &Rect::sized(at.0, at.1, wide, look.high), wide, name, ink),
            }
            if !tasks.is_empty() {
                ui.right(&BOLD, 13, &Rect::sized(area.left, at.1, item.wide - SIDE, look.high), &format!("{done} von {}", tasks.len()), tone(MUTED));
            }
            let rows = item.rows(paper.today, paper.writing);
            for (n, (task, &(top, high, wide))) in tasks.iter().zip(&rows).enumerate() {
                let spot = Spot { board: paper.board, id: item.id, task: n as u16 };
                let row = Rect::sized(area.left, area.top + top, item.wide, high);
                let hot = !paper.still && matches!(ui.hot, Some(Act::Row(it) | Act::Check(it) | Act::Day(it)) if it == spot);
                if hot {
                    ui.plate(&Rect::new(row.left + 6, row.top + 1, row.right - 6, row.bottom - 1), 9, (ink, 12), (0, 0), None);
                }
                if !paper.still {
                    ui.hit(row, Act::Row(spot));
                    ui.hit(Rect::sized(row.left + 6, row.top, 38, high), Act::Check(spot));
                }
                checkbox(ui, row.left + SIDE, row.top + (ROW - 20) / 2, task.done);
                let at = (row.left + SIDE + BOX, row.top + (ROW - TASK.high) / 2);
                match paper.writing.filter(|one| one.0 == Target::Task(spot)) {
                    Some((_, pen)) => pen.draw(ui, TASK, at, wide, ink, ""),
                    None => task_text(ui, task, at, wide),
                }
                let line = Rect::sized(row.right - SIDE - 90, row.top, 90, ROW);
                match task.day {
                    Some(day) => {
                        let wide = day_label(ui, day, paper.today, task.done, &line);
                        if !paper.still {
                            ui.hit(Rect { left: line.right - wide - 8, right: row.right, ..line }, Act::Day(spot));
                        }
                    }
                    None if hot && paper.writing.is_none() => {
                        let place = Rect::sized(line.right - 20, line.top, 24, ROW);
                        ui.plate(&Rect::sized(place.left - 3, place.top + 4, 28, 26), 8, (mix(tone(if dark { ELEVATED } else { SURFACE }), ink, 14), 255), (0, 0), None);
                        ui.sign(signs::DAY, &Rect { left: place.left - 3, right: place.left + 25, ..place }, 16, tone(MUTED));
                        ui.hit(place.grown(3), Act::Day(spot));
                    }
                    None => {}
                }
            }
            if let Some(&(top, high, wide)) = rows.last().filter(|_| !paper.still) {
                let row = Rect::sized(area.left, area.top + top, item.wide, high);
                let at = (row.left + SIDE + BOX, row.top + (ROW - TASK.high) / 2);
                ui.hit(row, Act::Add(item.id));
                match paper.writing.filter(|one| one.0 == Target::New(item.id)) {
                    Some((_, pen)) => {
                        checkbox(ui, row.left + SIDE, row.top + (ROW - 20) / 2, false);
                        pen.draw(ui, TASK, at, wide, ink, "Neue Aufgabe");
                    }
                    None => {
                        ui.hover(&row.grown(-6), 9, Act::Add(item.id));
                        ui.sign(sign::PLUS, &Rect::sized(row.left + SIDE, row.top, 20, high), 17, tone(MUTED));
                        ui.line(&NORMAL, TASK.size, at.0, &row, "Aufgabe", tone(MUTED));
                    }
                }
            }
        }
        Kind::Picture(name, file) => {
            card(ui, &area, radius);
            let place = Rect::sized(area.left + FRAME, area.top + FRAME, item.wide - 2 * FRAME, item.high);
            match paper.pictures.get(file) {
                Some(Some(picture)) => picture.draw(ui.canvas, &place, 10),
                _ => {
                    ui.canvas.rounded(&place, 10, tone(ELEVATED));
                    ui.sign(signs::PICTURE, &place, 34, tone(FAINT));
                }
            }
            match item.pen(paper.writing) {
                Some(pen) => pen.draw(ui, look, at, wide, ink, "Unterschrift"),
                None => ui.within(&NORMAL, look.size, at.0, &Rect::sized(at.0, at.1, wide, look.high), wide, name, tone(MUTED)),
            }
        }
        Kind::File(name, _, bytes) => {
            card(ui, &area, radius);
            let icon = Rect::sized(area.left + SIDE, area.top + 14, 40, 40);
            ui.plate(&icon, 11, (COLOR, 255), (mix(COLOR, 0, 40), 255), Some(Shadow { color: COLOR, alpha: 70, blur: 6, down: 2 }));
            ui.sign(signs::PAPER, &icon, 24, WHITE);
            match item.pen(paper.writing) {
                Some(pen) => pen.draw(ui, look, at, wide, ink, "Name"),
                None => ui.within(&BOLD, look.size, at.0, &Rect::sized(at.0, at.1, wide, 20), wide, name, ink),
            }
            ui.line(&NORMAL, 13, at.0, &Rect::sized(at.0, at.1 + 20, wide, 20), &size(*bytes), tone(MUTED));
        }
        Kind::Drawing(lines) => {
            for line in lines {
                drawing(ui, line, (item.x, item.y), item.color);
            }
        }
    }
    if picked && paper.writing.is_none() {
        // Die Ecke zum Größerziehen
        let corner = Rect::sized(area.right - 7, area.bottom - 7, 14, 14);
        ui.canvas.rounded(&corner, 7, ui.link);
        ui.canvas.rounded(&corner.grown(-3), 4, tone(SURFACE));
        ui.hit(corner.grown(5), Act::Size(item.id));
    }
    if !paper.still && !matches!(item.kind, Kind::Area(_)) && paper.writing.is_none() && (picked || owner(ui.hot) == Some(item.id)) {
        let grip = Rect::sized(area.right - 7, (area.top + area.bottom) / 2 - 7, 14, 14);
        ui.canvas.rounded(&grip, 7, tone(MUTED));
        ui.canvas.rounded(&grip.grown(-3), 4, tone(SURFACE));
        ui.hit(grip.grown(6), Act::Grip(item.id));
    }
}
/// Zu welchem Element eine Stelle gehört
pub fn owner(act: Option<Act>) -> Option<u32> {
    match act? {
        Act::Item(id) | Act::Grip(id) | Act::Size(id) | Act::Add(id) => Some(id),
        Act::Check(spot) | Act::Row(spot) | Act::Day(spot) => Some(spot.id),
        _ => None,
    }
}
fn card(ui: &mut View, area: &Rect, radius: i32) {
    let dark = is_dark();
    ui.plate(area, radius, (tone(if dark { ELEVATED } else { SURFACE }), 255), (0, 0), Some(Shadow { color: 0x1b1a1f, alpha: if dark { 80 } else { 40 }, blur: 10, down: 3 }));
}
pub fn checkbox(ui: &mut View, x: i32, y: i32, on: bool) {
    let area = Rect::sized(x, y, 20, 20);
    if on {
        ui.canvas.rounded(&area, 6, ui.fill);
        ui.sign(sign::CHECK, &area, 16, WHITE);
    } else {
        ui.canvas.field(&area, 6, tone(CONTROL), tone(if is_dark() { ELEVATED } else { SURFACE }));
    }
}
/// Erledigtes ist durchgestrichen.
pub fn task_text(ui: &mut View, task: &Task, (x, y): Place, wide: i32) {
    let color = if task.done { tone(FAINT) } else { tone(INK) };
    text::draw(ui, &task.text, TASK, (x, y), wide, color);
    if task.done {
        for row in text::rows(&task.text, TASK, wide) {
            let long = row.font.width(task.text[row.range].trim_end(), TASK.size);
            ui.canvas.fill(&Rect::sized(x, y + row.top + TASK.high / 2 + 1, long, 1), color);
        }
    }
}
/// Rechtsbündig in `line`. Heute und Versäumtes fallen auf.
pub fn day_label(ui: &mut View, day: Day, today: Day, done: bool, line: &Rect) -> i32 {
    let (name, urgent) = (date::name(day, today), day <= today && !done);
    let color = if urgent { mix(tone(INK), if is_dark() { 0xff8a5c } else { 0xc8501e }, 235) } else { tone(MUTED) };
    let font = if urgent { &BOLD } else { &NORMAL };
    ui.right(font, 13, line, &name, color);
    font.width(&name, 13)
}
/// Eine Linie mit der Hand: Aus den Stellen wird eine weiche Kurve.
pub fn drawing(ui: &mut View, points: &[Place], (x, y): Place, color: Color) {
    let scale = i64::from(ui.canvas.scale().percent());
    let to = |(a, b): Place| (i64::from(2 * x + a) * 128 * scale / 100, i64::from(2 * y + b) * 128 * scale / 100);
    let mut smooth = Vec::new();
    smooth.push(to((2 * points[0].0, 2 * points[0].1)));
    for three in points.windows(3) {
        // Zwischen zwei Mitten, die Stelle selbst zieht die Kurve nur zu sich.
        let [a, b, c] = [three[0], three[1], three[2]];
        let (from, over, end) = (to((a.0 + b.0, a.1 + b.1)), to((2 * b.0, 2 * b.1)), to((b.0 + c.0, b.1 + c.1)));
        let part = |from: i64, over: i64, end: i64, t: i64| ((8 - t) * (8 - t) * from + 2 * t * (8 - t) * over + t * t * end) / 64;
        smooth.extend((0..=8).map(|t| (part(from.0, over.0, end.0, t), part(from.1, over.1, end.1, t))));
    }
    let last = points[points.len() - 1];
    smooth.push(to((2 * last.0, 2 * last.1)));
    if points.len() == 1 {
        smooth[1].0 += 1;
    }
    stroke(ui, &smooth, 3 * 256 * scale / 100, tone_of(color));
}
/// Schwarz gezeichnetes wäre im Dunkeln nicht zu sehen.
fn tone_of(color: Color) -> Color {
    if color == INK { tone(INK) } else { color }
}
/// `points` und `wide` in 1/256 echten Punkten. Belegt nur so viel Speicher, wie die Linie Platz braucht.
pub fn stroke(ui: &mut View, points: &[(i64, i64)], wide: i64, color: Color) {
    let around = |value: fn(&(i64, i64)) -> i64| (points.iter().map(value).min().unwrap_or(0) - wide, points.iter().map(value).max().unwrap_or(0) + wide);
    let ((left, right), (top, bottom)) = (around(|point| point.0), around(|point| point.1));
    let area = Rect::new((left >> 8) as i32 - 1, (top >> 8) as i32 - 1, (right >> 8) as i32 + 2, (bottom >> 8) as i32 + 2).meet(&ui.canvas.real().visible());
    if !area.is_empty() {
        let points: Vec<_> = points.iter().map(|&point| Some(point)).collect();
        trace(ui.canvas, &area, &points, wide.max(200), color);
    }
}
