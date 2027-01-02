// SPDX-License-Identifier: GPL-2.0-or-later
//! Draws the page, as approved in the mockup of 2 January 2027.
use crate::{state::{style, Act, Field, Recording, State, BARS, NAMES, SLIDES, SPAN}, COLOR};
use alloc::{format, vec::Vec};
use blatt::{parts::inside, trace::trace, Ui};
use grafik::{is_dark, mix, plate::Shadow, sign::{self, Stroke}, tabs::Button, theme::*, tone, Color, Mask, Path, Rect, Surface, TextCache, BOLD, NORMAL};
use klang::mic::{Band, Kind, BANDS};
use klangwerk::voice::{self, gain_text, hertz_text, LEAST, PLACES, PRESETS};

const BAR: i32 = 54;
const SIDE: i32 = 42;
const WAND: &[Stroke] = &[Stroke::Line(&[(39, 161), (124, 76)]), Stroke::Line(&[(139, 28), (139, 57)]), Stroke::Line(&[(172, 61), (143, 61)]), Stroke::Line(&[(162, 99), (151, 88)]), Stroke::Line(&[(111, 37), (121, 47)])];
const PAUSE: &[Stroke] = &[Stroke::Line(&[(70, 45), (70, 155)]), Stroke::Line(&[(130, 45), (130, 155)])];
/// A card of a preset is never narrower.
const LEAST_CARD: i32 = 148;

/// What is written on the color of this page
fn on_color() -> Color {
    if is_dark() { 0x2a0f1c } else { WHITE }
}
fn quiet_back() -> Color {
    if is_dark() { mix(tone(ELEVATED), tone(INK), 26) } else { tone(HAIRLINE) }
}
/// Something see-through, `alpha` for each row of real pixels. Nothing is drawn beyond the round corners of `card`.
fn veil(ui: &mut Ui<Act>, path: Path, card: &Mask, color: Color, alpha: impl Fn(i32) -> u32) {
    let mut real = ui.canvas.real();
    let mask = path.fill(&card.bounds.meet(&real.visible()));
    real.rows(&mask.bounds, |y, first, row| {
        let cover = &mask.row(y)[(first - mask.bounds.left) as usize..];
        let edge = &card.row(y)[(first - card.bounds.left) as usize..];
        let alpha = alpha(y);
        for (pixel, (&own, &edge)) in row.iter_mut().zip(cover.iter().zip(edge)) {
            *pixel = mix(*pixel, color, u32::from(own.min(edge)) * alpha / 255);
        }
    });
}
/// A closed shape from a soft line through `points` down to `bottom`, in 1/256 real pixels
fn hill(points: &[(i32, i32)], bottom: i32) -> Path {
    let mut path = Path::default();
    let (Some(first), Some(last)) = (points.first(), points.last()) else { return path };
    path.go(first.0, bottom);
    path.line(first.0, first.1);
    for two in points.windows(2) {
        let middle = (two[0].0 + two[1].0) / 2;
        path.curve((middle, two[0].1), (middle, two[1].1), two[1]);
    }
    path.line(last.0, bottom);
    path
}

impl State {
    pub fn draw(&mut self, image: &mut Surface, cache: &mut TextCache) {
        let mut base = core::mem::take(&mut self.base);
        let (front, maximized) = (base.front, base.maximized);
        base.draw_bare(image, cache, COLOR, |ui, size| {
            ui.canvas.fill(&Rect::sized(0, 0, size.0 + 1, size.1 + 1), tone(CANVAS));
            for (at, (button, act)) in [(Button::Close, Act::Close), (Button::Maximize, Act::Maximize), (Button::Minimize, Act::Minimize)].into_iter().enumerate() {
                let area = Rect::sized(size.0 - 47 - 31 * at as i32, 12, 30, 30);
                ui.hover(&area, 8, act);
                button.draw(ui.canvas, maximized, &area, button.color(front || ui.hot == Some(act)));
                ui.hit(area, act);
            }
            self.page(ui, size);
            if let Some(area) = self.focus.and_then(|focus| ui.hits.iter().rev().find(|hit| hit.1 == focus)).map(|hit| hit.0) {
                let radius = if matches!(self.focus, Some(Act::Point(_) | Act::Play)) { 30 } else { 14 };
                ui.plate(&area.grown(3), radius, (0, 0), (tone(INK), 255), None);
            }
        });
        self.base = base;
    }
    fn page(&mut self, ui: &mut Ui<Act>, (width, height): (i32, i32)) {
        let back = Rect::sized(16, 8, 36 + BOLD.width("Einstellungen", 15) + 16, 38);
        ui.hover(&back, 11, Act::Back);
        ui.sign(sign::BACK, &Rect::sized(back.left, back.top, 36, 38), 19, tone(INK));
        ui.line(&BOLD, 15, back.left + 40, &back, "Einstellungen", tone(INK));
        ui.hit(back, Act::Back);
        let (left, right) = (SIDE, width - SIDE);
        // The dimmed parts are drawn as usual and then covered with a bit of the ground.
        let on = self.set.on && self.name.is_some();
        let head = Rect::new(left, BAR + 2, right, BAR + 58);
        self.head(ui, &head);
        let cards = Rect::new(left, head.bottom + 20, right, head.bottom + 124);
        self.presets(ui, &cards);
        // What is left of the height belongs to the picture.
        let foot = height - 22;
        let sample = Rect::new(left, foot - 40 - 14 - 88, right, foot - 40 - 14);
        let tools = Rect::new(left, sample.top - 92, right, sample.top);
        let graph = Rect::new(left, cards.bottom + 18, right, (tools.top).max(cards.bottom + 110));
        self.graph = graph;
        self.picture(ui, &graph);
        self.tools(ui, &tools);
        if !on {
            ui.canvas.blend(&Rect::new(0, cards.top - 12, width, tools.bottom), tone(CANVAS), 140);
        }
        self.sample(ui, &sample);
        let note = Rect::new(left, foot - 40, right, foot);
        let about = if self.name.is_none() { "" } else { "Die Probe wird nicht gespeichert" };
        ui.right(&NORMAL, 15, &note, about, tone(MUTED));
        let hint = if self.name.is_none() { "Schließe ein Mikrofon an und öffne die Seite neu" } else { &self.hint };
        ui.within(&NORMAL, 16, left, &note, note.width() - NORMAL.width(about, 15) - 30, hint, tone(MUTED));
    }
    fn head(&self, ui: &mut Ui<Act>, area: &Rect) {
        let icon = Rect::sized(area.left, area.top, 56, 56);
        ui.plate(&icon, 17, (ui.fill, 255), (mix(ui.fill, 0xffffff, 50), 255), Some(Shadow { color: ui.fill, alpha: 90, blur: 9, down: 3 }));
        ui.sign(sign::MICROPHONE, &icon, 34, WHITE);
        let button = Rect::sized(area.right - 50 - 20 - 158, area.top + 7, 158, 42);
        let (from, room) = (icon.right + 20, button.left - icon.right - 40);
        ui.within(&BOLD, 28, from, &Rect::sized(from, area.top - 2, room, 34), room, "Klang vom Mikrofon", tone(INK));
        let about = self.name.as_ref().map_or("Kein Mikrofon gefunden".into(), |name| format!("{name}, gilt in allen Programmen"));
        ui.within(&NORMAL, 16, from, &Rect::sized(from, area.top + 33, room, 24), room, &about, tone(MUTED));
        self.button(ui, button, Some(WAND), "Vorschlagen", Act::Suggest);
        let (switch, on) = (Rect::sized(area.right - 50, area.top + 13, 50, 30), self.set.on);
        ui.canvas.pill(&switch, if on { ui.link } else { mix(tone(CANVAS), tone(MUTED), 128) });
        ui.canvas.pill(&Rect::sized(if on { switch.right - 27 } else { switch.left + 3 }, switch.top + 3, 24, 24), WHITE);
        ui.hit(switch, Act::Power);
    }
    /// A card with a sign and a word
    fn button(&self, ui: &mut Ui<Act>, area: Rect, strokes: Option<&[Stroke]>, text: &str, act: Act) {
        // On a card it has to stand out from it.
        let back = match (is_dark(), act) {
            (true, Act::Record) => mix(tone(ELEVATED), tone(CANVAS), 120),
            (true, _) => tone(ELEVATED),
            _ => tone(SURFACE),
        };
        let place = ui.key(area, 13, act, back);
        let wide = BOLD.width(text, 15) + if strokes.is_some() { 29 } else { 0 };
        let mut left = place.left + (place.width() - wide) / 2;
        if let Some(strokes) = strokes {
            ui.sign(strokes, &Rect::sized(left, place.top, 20, place.height()), 20, tone(INK));
            left += 29;
        }
        ui.line(&BOLD, 15, left, &place, text, tone(INK));
    }
    fn presets(&mut self, ui: &mut Ui<Act>, area: &Rect) {
        let count = (PRESETS.len() + self.own.len()) as i32 + i32::from(self.changed);
        let wide = ((area.width() - 12 * (count - 1)) / count).max(LEAST_CARD);
        self.most = (count * (wide + 12) - 12 - area.width()).max(0);
        // What the keyboard has reached is seen, with a bit of the next one.
        if let Some(at) = match self.focus {
            Some(Act::Preset(at)) => Some(at as i32),
            Some(Act::Save) => Some(count - 1),
            _ => None,
        } {
            let left = at * (wide + 12);
            self.slid = self.slid.clamp((left + wide + 40 - area.width()).min(left), (left - 40).max(0));
        }
        self.slid = self.slid.clamp(0, self.most);
        let (slid, naming) = (self.slid, self.naming);
        // Room for the shadows and the frame of the chosen one
        let pane = Rect::new(area.left - 10, area.top - 8, area.right + 10, area.bottom + 14);
        inside(ui, &pane, |ui| {
            for at in 0..count {
                let card = Rect::sized(area.left + at * (wide + 12) - slid, area.top, wide, area.height());
                if card.right < pane.left || card.left > pane.right {
                    continue;
                }
                let at = at as usize;
                let Some(bands) = self.bands_of(at) else {
                    self.save_card(ui, &card);
                    continue;
                };
                let chosen = self.chosen == Some(at);
                if chosen {
                    ui.canvas.rounded(&card.grown(3), 23, ui.link);
                    ui.canvas.rounded(&card.grown(1), 21, tone(CANVAS));
                }
                let place = ui.key(card, 20, Act::Preset(at), tone(if is_dark() { ELEVATED } else { SURFACE }));
                let drawn = Rect::new(place.left + 16, place.top + 14, place.right - 16, place.top + 56);
                ui.canvas.fill(&Rect::sized(drawn.left, drawn.top + 21, drawn.width(), 1), tone(HAIRLINE));
                small(ui, &drawn, &bands, if chosen { ui.link } else { tone(MUTED) });
                let name = Rect::new(place.left + 15, place.bottom - 42, place.right - 8, place.bottom - 14);
                match &self.entry {
                    Some((Field::Name, entry)) if naming == Some(at) => entry.draw(ui, Rect { left: name.left - 8, right: name.right, top: name.top - 3, bottom: name.bottom + 3 }, Act::Field(Field::Name), &style(true), ""),
                    _ => {
                        let changed = chosen && self.changed;
                        let more = if changed && name.width() > BOLD.width(self.name_of(at), 15) + 74 { NORMAL.width("Geändert", 13) + 8 } else { 0 };
                        ui.within(&BOLD, 15, name.left, &name, name.width() - more, self.name_of(at), tone(INK));
                        if more > 0 {
                            ui.right(&NORMAL, 13, &name, "Geändert", tone(MUTED));
                        }
                    }
                }
            }
        });
    }
    fn save_card(&self, ui: &mut Ui<Act>, card: &Rect) {
        ui.canvas.rounded(card, 20, mix(tone(CANVAS), ui.link, 90));
        ui.canvas.rounded(&card.grown(-1), 19, if ui.hot == Some(Act::Save) { mix(tone(CANVAS), ui.link, 20) } else { tone(CANVAS) });
        ui.sign(sign::PLUS, &Rect::sized(card.left, card.top + 20, card.width(), 30), 20, ui.link);
        ui.middle(&BOLD, 15, &Rect::new(card.left, card.top + 52, card.right, card.top + 80), "Speichern", ui.link);
        ui.hit(*card, Act::Save);
    }
    /// What the voice looks like before and after, and over it the curve with its points
    fn picture(&self, ui: &mut Ui<Act>, area: &Rect) {
        ui.card(area, 22);
        let scale = ui.canvas.scale();
        let real = scale.rect(area);
        let mut shape = Path::default();
        shape.rounded(real, scale.size(22), scale.size(22));
        let card = shape.fill(&ui.canvas.real().visible());
        if card.bounds.is_empty() {
            return;
        }
        let (wide, high) = (real.width(), real.height());
        let (ground, middle) = (real.bottom * 256, (real.top + high / 2) * 256);
        let bands = self.shown();
        let on = self.set.on;
        let live = self.live.or(self.picture.as_ref().map(|picture| picture.heights));
        if let Some(before) = live {
            let added = voice::heights(&bands, (0..PLACES).map(|at| voice::hertz(at as f64 / (PLACES - 1) as f64)));
            let point = |at: usize, height: f64| {
                let up = ((height - LEAST) / -LEAST).max(0.0) * 0.74 * f64::from(high);
                (real.left * 256 + (wide * 256 / (PLACES as i32 - 1)) * at as i32, (ground - (up * 256.0) as i32).max((real.top + scale.size(6)) * 256))
            };
            let old: Vec<_> = before.iter().enumerate().map(|(at, &height)| point(at, height)).collect();
            let new: Vec<_> = before.iter().zip(&added).enumerate().map(|(at, (&height, &more))| point(at, if height < LEAST + 1.0 || !on { height } else { height + more })).collect();
            veil(ui, hill(&old, ground), &card, tone(MUTED), |_| 51);
            // Stronger at the top
            let color = ui.link;
            veil(ui, hill(&new, ground), &card, color, |y| (107 - 82 * (y - real.top).clamp(0, high) / high.max(1)) as u32);
        }
        let half = (area.height() / 2 - 14) as f64;
        let level = |decibel: f64| area.top as f64 + area.height() as f64 / 2.0 - decibel * 10.0 / f64::from(SPAN) * half;
        for line in [12, 6, 0, -6, -12] {
            let y = level(f64::from(line)) as i32;
            ui.canvas.blend(&Rect::new(area.left, y, area.right, y + 1), tone(if line == 0 { CONTROL } else { BORDER }), if line == 0 { 90 } else { 120 });
        }
        for hertz in [100, 300, 1_000, 3_000, 10_000] {
            let text = hertz_text(hertz);
            let x = area.left + (voice::part(f64::from(hertz)) * f64::from(area.width())) as i32;
            ui.line(&NORMAL, 14, x - NORMAL.width(&text, 14) / 2, &Rect::new(area.left, area.bottom - 32, area.right, area.bottom - 8), &text, tone(MUTED));
        }
        // A point every four, in between it is straight.
        let count = (area.width() / 4).max(1);
        let most = f64::from(SPAN) / 10.0;
        let fine = f64::from(scale.percent()) * 2.56;
        let line: Vec<(i64, i64)> = voice::heights(&bands, (0..=count).map(|at| voice::hertz(f64::from(at) / f64::from(count)))).into_iter().enumerate().map(|(at, height)| {
            let height = if on { height.clamp(-most, most) } else { 0.0 };
            (i64::from(real.left) * 256 + i64::from(wide) * 256 * at as i64 / i64::from(count), (level(height) * fine) as i64)
        }).collect();
        let mut field = Path::default();
        field.go(line[0].0 as i32, middle);
        line.iter().for_each(|&(x, y)| field.line(x as i32, y as i32));
        field.line(line[line.len() - 1].0 as i32, middle);
        let (link, card_color) = (ui.link, tone(if is_dark() { ELEVATED } else { SURFACE }));
        veil(ui, field, &card, link, |_| 23);
        let points: Vec<_> = line.iter().map(|&point| Some(point)).collect();
        let seen = real.meet(&ui.canvas.real().visible());
        trace(ui.canvas, &seen, &points, i64::from(scale.percent()) * 896 / 100, link);
        for (at, band) in bands[1..].iter().enumerate() {
            let x = f64::from(area.left) + voice::part(f64::from(band.hertz)) * f64::from(area.width());
            let y = level(if on { f64::from(band.gain) / 10.0 } else { 0.0 });
            let place = ((x * 256.0) as i32, (y * 256.0) as i32);
            let (act, chosen) = (Act::Point(at), self.fine && self.point == at);
            let hot = ui.hot == Some(act) || ui.down == Some(act);
            ui.canvas.dot((place.0, place.1 + 700), 16 * 256, 0x14163c, 26);
            if chosen {
                ui.canvas.dot(place, 20 * 256, link, 255);
                ui.canvas.dot(place, 17 * 256 + 128, card_color, 255);
                ui.canvas.dot(place, 14 * 256, link, 255);
            } else {
                let more = if hot { 2 * 256 } else { 0 };
                ui.canvas.dot(place, 14 * 256 + 128 + more, link, 255);
                ui.canvas.dot(place, 11 * 256 + more, card_color, 255);
            }
            let grip = Rect::sized(x as i32 - 22, y as i32 - 22, 44, 44).meet(area);
            ui.hit(grip, act);
        }
        if live.is_some() {
            let mut right = area.right - 20;
            for (text, color) in [("Nachher", link), ("Vorher", mix(card_color, tone(MUTED), 96))] {
                let wide = NORMAL.width(text, 14);
                let row = Rect::new(right - wide, area.top + 14, right, area.top + 36);
                ui.line(&NORMAL, 14, row.left, &row, text, tone(MUTED));
                ui.canvas.rounded(&Rect::sized(row.left - 20, row.top + 5, 12, 12), 4, color);
                right = row.left - 38;
            }
        }
    }
    /// Two words next to each other, one of them is chosen.
    fn pair(&self, ui: &mut Ui<Act>, left: i32, middle: i32, both: [(&str, Act); 2], chosen: usize) -> i32 {
        let wide = both.map(|(text, _)| BOLD.width(text, 15) + 40);
        let all = Rect::sized(left, middle - 21, wide[0] + wide[1], 42);
        ui.canvas.pill(&all, quiet_back());
        let mut from = left;
        for (at, ((text, act), wide)) in both.into_iter().zip(wide).enumerate() {
            let place = Rect::sized(from, all.top, wide, 42);
            if at == chosen {
                let color = ui.link;
                ui.canvas.pill(&place, color);
            }
            ui.middle(&BOLD, 15, &place, text, if at == chosen { on_color() } else { tone(if ui.hot == Some(act) { INK } else { MUTED }) });
            ui.hit(place, act);
            from = place.right;
        }
        all.right
    }
    fn tools(&self, ui: &mut Ui<Act>, area: &Rect) {
        let middle = (area.top + area.bottom) / 2;
        let from = self.pair(ui, area.left, middle, [("Einfach", Act::Simple), ("Fein", Act::Fine)], self.fine.into()) + 28;
        let reset = Rect::sized(area.right - 128, middle - 21, 128, 42);
        self.button(ui, reset, None, "Zurücksetzen", Act::Reset);
        let room = Rect::new(from, area.top, reset.left - 28, area.bottom);
        if self.fine { self.fields(ui, &room, middle) } else { self.sliders(ui, &room, middle) }
    }
    fn sliders(&self, ui: &mut Ui<Act>, room: &Rect, middle: i32) {
        let bands = self.shown();
        let wide = (room.width() - 2 * 34) / 3;
        for (at, (name, point)) in SLIDES.into_iter().enumerate() {
            let left = room.left + at as i32 * (wide + 34);
            let text = Rect::sized(left, middle - 27, wide, 24);
            let gain = bands[point + 1].gain;
            ui.line(&BOLD, 16, left, &text, name, tone(INK));
            ui.right(&NORMAL, 16, &text, &gain_text(gain), tone(MUTED));
            let track = Rect::sized(left, middle + 9, wide, 8);
            ui.canvas.pill(&track, quiet_back());
            let place = |gain: i32| track.left + 12 + (wide - 24) * (gain + Band::MOST_GAIN) / (2 * Band::MOST_GAIN);
            let (zero, now) = (place(0), place(gain));
            let link = ui.link;
            ui.canvas.pill(&Rect::new(zero.min(now), track.top, zero.max(now).max(zero.min(now) + 1), track.bottom), link);
            let knob = (now * 256, (track.top + 4) * 256);
            ui.canvas.dot((knob.0, knob.1 + 400), 13 * 256, 0, 50);
            ui.canvas.dot(knob, 12 * 256, WHITE, 255);
            ui.canvas.dot(knob, 11 * 256 + 128, link, 255);
            ui.canvas.dot(knob, if ui.down == Some(Act::Slide(at)) { 4 } else { 5 } * 256, WHITE, 255);
            ui.hit(Rect::sized(left, middle - 3, wide, 32), Act::Slide(at));
        }
    }
    fn fields(&self, ui: &mut Ui<Act>, room: &Rect, middle: i32) {
        let mut right = room.right;
        for (field, name) in [(Field::Width, "Breite"), (Field::Gain, "Stärke"), (Field::Hertz, "Tonhöhe")] {
            let area = Rect::sized(right - 96, middle - 21, 96, 42);
            let can = field != Field::Width || self.set.bands[self.point + 1].kind == Kind::Bell;
            match &self.entry {
                Some((open, entry)) if *open == field => entry.draw(ui, area, Act::Field(field), &style(true), ""),
                _ => {
                    let back = tone(if is_dark() { ELEVATED } else { SURFACE });
                    ui.plate(&area, 13, (if can { back } else { mix(back, tone(CANVAS), 128) }, 255), (0, 0), Some(Shadow { color: 0x1b1a1f, alpha: if can { 32 } else { 12 }, blur: 7, down: 2 }));
                    ui.line(&NORMAL, 15, area.left + 14, &area, &self.value(field), tone(if can { INK } else { FAINT }));
                    if can {
                        ui.hit(area, Act::Field(field));
                    }
                }
            }
            let wide = NORMAL.width(name, 16);
            ui.line(&NORMAL, 16, area.left - 10 - wide, &area, name, tone(INK));
            right = area.left - 10 - wide - 16;
        }
        let space = right - room.left;
        let about = "Punkt ziehen, Mausrad ändert die Breite";
        let fits = NORMAL.width(about, 14) <= space;
        ui.within(&BOLD, 16, room.left, &Rect::sized(room.left, middle - if fits { 23 } else { 12 }, space, 24), space, NAMES[self.point], tone(INK));
        if fits {
            ui.line(&NORMAL, 14, room.left, &Rect::sized(room.left, middle + 1, space, 22), about, tone(MUTED));
        }
    }
    fn sample(&self, ui: &mut Ui<Act>, area: &Rect) {
        ui.card(area, 22);
        let middle = (area.top + area.bottom) / 2;
        let (link, there) = (ui.link, !self.sample.is_empty());
        let play = Rect::sized(area.left + 20, middle - 27, 54, 54);
        let center = ((play.left + 27) * 256, middle * 256);
        let card = tone(if is_dark() { ELEVATED } else { SURFACE });
        if there {
            ui.canvas.dot((center.0, center.1 + 900), 29 * 256, link, 60);
        }
        let less = if ui.down == Some(Act::Play) && ui.hot == ui.down { 400 } else { 0 };
        ui.canvas.dot(center, 27 * 256 - less, if there { link } else { mix(card, link, 90) }, 255);
        ui.sign(if self.playing.is_some() { PAUSE } else { sign::PLAY }, &play, 26, on_color());
        if there {
            ui.hit(play, Act::Play);
        }
        let (strokes, text) = match self.recording {
            Recording::No if there => (sign::RESTART, "Neu aufnehmen"),
            Recording::No => (sign::MICROPHONE, "Aufnehmen"),
            _ => (PAUSE, "Fertig"),
        };
        let record = Rect::sized(area.right - 20 - 178, middle - 21, 178, 42);
        if self.name.is_some() {
            self.button(ui, record, Some(strokes), text, Act::Record);
        }
        let wide = BOLD.width("Vorher", 15) + BOLD.width("Nachher", 15) + 80;
        let pair = record.left - 18 - wide;
        self.pair(ui, pair, middle, [("Vorher", Act::Before), ("Nachher", Act::After)], self.after.into());
        let waves = Rect::new(play.right + 18, middle - 23, pair - 18, middle + 23);
        let done = self.playing.unwrap_or(0.0);
        for at in 0..BARS {
            let cut = |at: usize| waves.left + waves.width() * at as i32 / BARS as i32;
            let high = self.waves.get(at).map_or(0.06, |own| own.max(0.06));
            let high = ((f64::from(waves.height()) * high) as i32).max(3);
            let (left, right) = (cut(at), (cut(at + 1) - 3).max(cut(at) + 2));
            let played = self.playing.is_some() && at as f64 / BARS as f64 <= done;
            ui.canvas.pill(&Rect::new(left, middle - high / 2, right, middle - high / 2 + high), if played { link } else { mix(card, tone(MUTED), 92) });
        }
        if there {
            let x = waves.left + (f64::from(waves.width()) * done) as i32;
            ui.canvas.rounded(&Rect::sized(x, waves.top - 3, 3, waves.height() + 6), 1, tone(INK));
        }
    }
}
/// The curve of a preset in its card
fn small(ui: &mut Ui<Act>, area: &Rect, bands: &[Band; BANDS], color: Color) {
    let scale = ui.canvas.scale();
    let fine = f64::from(scale.percent()) * 2.56;
    let points: Vec<_> = voice::heights(bands, (0..=40).map(|at| voice::hertz(f64::from(at) / 40.0))).into_iter().enumerate().map(|(at, height)| {
        let (x, y) = (f64::from(area.left) + f64::from(area.width()) * at as f64 / 40.0, f64::from(area.top) + (20.0 - height * 1.9) * f64::from(area.height()) / 40.0);
        Some(((x * fine) as i64, (y * fine) as i64))
    }).collect();
    let seen = scale.rect(&area.grown(3)).meet(&ui.canvas.real().visible());
    if !seen.is_empty() {
        trace(ui.canvas, &seen, &points, i64::from(scale.percent()) * 640 / 100, color);
    }
}
