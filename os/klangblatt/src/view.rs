// SPDX-License-Identifier: GPL-2.0-or-later
//! So sieht der Player aus: Bühne mit Leiste, die Spalte rechts daneben und die Mediathek
use crate::{art::Art, shelf, sight::{Ground, Middle, Paint, Scene, Style, STYLES}, signs, state::{time, Act, Page, Repeat, Side, Sleep, Slider, State, Switch}, tune::TONES, COLOR, ICON};
use alloc::{format, string::String, vec, vec::Vec};
use blatt::{base::{BAR, EDGE}, entry::Style as Field, ui::CROSS, Ui};
use grafik::{is_dark, mix, plate::Shadow, sign::{self, Stroke}, theme::*, tone, Canvas, Color, Path, Rect, Surface, TextCache, BOLD, NORMAL};

pub type View<'a, 'b> = Ui<'a, 'b, Act>;
pub const FIELD: Field = Field { font: &NORMAL, right: false, focused: true, wrong: false };
/// Höhe der Leiste unten und Breite der Spalte rechts
pub const LOW: i32 = 62;
const SIDE: i32 = 336;

/// Zeichnet mit `work` nur innerhalb von `area`, dort liegen auch nur die Klickstellen.
pub fn inside(ui: &mut View, area: &Rect, work: impl FnOnce(&mut View)) {
    let (hot, down, depths) = (ui.hot, ui.down, core::mem::take(&mut ui.depths));
    let (fill, link, sheet, lit) = (ui.fill, ui.link, ui.sheet, ui.lit);
    let mut canvas = ui.canvas.clipped(area);
    let mut part = Ui { canvas: &mut canvas, cache: ui.cache, hits: vec![], hot, down, depths, lit, fill, link, sheet };
    work(&mut part);
    let (hits, depths) = (part.hits, part.depths);
    ui.depths = depths;
    ui.hits.extend(hits.into_iter().map(|(place, act)| (place.meet(area), act)).filter(|hit| hit.0.width() > 0 && hit.0.height() > 0));
}
pub fn art(ui: &mut View, art: &Art, area: &Rect, radius: i32) {
    let mut part = ui.canvas.part(area);
    let scale = part.scale();
    let to = |value: i32| scale.to(value) as f32;
    art.draw(&mut part.real(), (0.0, 0.0, to(area.width()), to(area.height())), to(radius));
}
/// Mit weichem Schatten darunter
pub fn lifted(ui: &mut View, picture: &Art, area: &Rect, radius: i32) {
    ui.plate(area, radius, (picture.colors[0], 255), (0, 0), Some(Shadow { color: picture.colors[0], alpha: 70, blur: 8, down: 3 }));
    art(ui, picture, area, radius);
}
pub fn slider(ui: &mut View, track: &Rect, slider: Slider, part: i32) {
    let knob = track.left + 9 + part.clamp(0, 100) * (track.width() - 18) / 100;
    let middle = (track.top + track.bottom) / 2;
    let line = Rect::new(track.left, middle - 3, track.right, middle + 3);
    ui.canvas.rounded(&line, 3, tone(HAIRLINE));
    ui.canvas.rounded(&Rect { right: knob, ..line }, 3, ui.fill);
    ui.plate(&Rect::sized(knob - 9, middle - 9, 18, 18), 9, (WHITE, 255), (0, 0), Some(Shadow { color: 0x1b1a1f, alpha: 90, blur: 5, down: 1 }));
    ui.hit(*track, Act::Slide(slider));
}
pub fn switch(ui: &mut View, right: i32, middle: i32, act: Act, on: bool) {
    let area = Rect::sized(right - 44, middle - 13, 44, 26);
    ui.canvas.rounded(&area, 13, if on { ui.fill } else { tone(CONTROL) });
    let left = if on { area.right - 23 } else { area.left + 3 };
    ui.plate(&Rect::sized(left, area.top + 3, 20, 20), 10, (WHITE, 255), (0, 0), Some(Shadow { color: 0, alpha: 60, blur: 3, down: 1 }));
    ui.hit(area.grown(4), act);
}
/// Eine Zeile in einer Karte: links der Name, rechts bleibt Platz.
fn row(ui: &mut View, card: &Rect, y: &mut i32, name: &str, first: bool) -> Rect {
    let area = Rect::new(card.left + 14, *y, card.right - 14, *y + 42);
    if !first {
        ui.canvas.fill(&Rect::sized(area.left, area.top, area.width(), 1), tone(HAIRLINE));
    }
    ui.line(&NORMAL, 14, area.left, &area, name, tone(INK));
    *y += 42;
    area
}
/// Karte mit Überschrift. Zurück kommt die Fläche, der Inhalt fängt 42 tiefer an.
fn card(ui: &mut View, area: &Rect, y: &mut i32, high: i32, name: &str) -> Rect {
    let card = Rect::sized(area.left + 12, *y, area.width() - 24, high);
    ui.card(&card, 14);
    if !name.is_empty() {
        ui.line(&BOLD, 13, card.left + 14, &Rect { bottom: card.top + 42, ..card }, name, tone(MUTED));
    }
    *y += high + 10;
    card
}
/// Auswahl, die rechtsbündig nur so breit ist wie nötig
fn few(ui: &mut View, area: &Rect, labels: &[(&str, Act)], chosen: usize) {
    let each = labels.iter().map(|label| BOLD.width(label.0, 13)).max().unwrap_or(0) + 14;
    let wide = (each * labels.len() as i32 + 6).min(area.width() - 92);
    ui.choice(Rect::sized(area.right - wide, area.top + 5, wide, 32), labels, chosen);
}
pub fn empty(ui: &mut View, area: &Rect, strokes: &[Stroke], title: &str, text: &str) -> i32 {
    let middle = area.top + area.height() / 2 - 60;
    ui.sign(strokes, &Rect::new(area.left, middle - 34, area.right, middle + 34), 56, tone(FAINT));
    ui.middle(&BOLD, 18, &Rect::sized(area.left, middle + 44, area.width(), 26), title, tone(INK));
    ui.middle(&NORMAL, 14, &Rect::sized(area.left, middle + 72, area.width(), 22), text, tone(MUTED));
    middle + 110
}

impl State {
    pub fn draw(&mut self, image: &mut Surface, cache: &mut TextCache) {
        let bounds = image.bounds();
        let now = (bounds.width(), bounds.height(), self.base.scale.percent() as i32, self.base.tint, self.base.front, is_dark());
        let quick = !self.dirty && now == self.drawn && self.page == Page::Stage && self.base.menu.is_none() && self.card.is_none() && !self.whole;
        self.drawn = now;
        // Beim Zeichnen kann herauskommen, dass gleich noch einmal nötig ist.
        self.dirty = false;
        let controls = self.controls();
        let mut base = core::mem::take(&mut self.base);
        if quick {
            // Nur Bild und Zeit sind anders, der Rest steht noch da.
            let hits = core::mem::take(&mut base.hits);
            base.draw_bare(image, cache, COLOR, |ui, size| {
                self.stage(ui, size.1);
                let area = self.time_bar;
                ui.canvas.fill(&area.grown(5), ui.sheet);
                self.timeline(ui, &area);
            });
            base.hits = hits;
        } else if self.whole {
            base.draw_bare(image, cache, COLOR, |ui, size| self.full(ui, size, controls));
        } else {
            base.draw(image, cache, COLOR, |ui, size| self.window(ui, size));
        }
        self.base = base;
    }
    fn full(&mut self, ui: &mut View, (width, height): (i32, i32), controls: bool) {
        self.stage = Rect::sized(0, 0, width, height);
        ui.hit(self.stage, Act::Stage);
        self.stage(ui, 0);
        if controls {
            let wide = (width - 40).min(1100);
            let area = Rect::sized((width - wide) / 2, height - LOW - 24, wide, LOW);
            ui.raised(&area, 16);
            ui.canvas.rounded(&area.grown(-1), 15, ui.sheet);
            ui.hit(area, Act::Nothing);
            self.low(ui, &area);
            if self.side.is_some() {
                let side = Rect::new(width - SIDE - 20, 20, width - 20, area.top - 14);
                ui.raised(&side, 16);
                ui.canvas.rounded(&side.grown(-1), 15, ui.sheet);
                ui.hit(side, Act::Nothing);
                self.side(ui, &side);
            }
        }
        self.above(ui, (width, height));
    }
    fn window(&mut self, ui: &mut View, (width, height): (i32, i32)) {
        let x = ui.icon(sign::PLAY, ICON);
        let menu = Rect::sized(x, 8, 26, 30);
        ui.hover(&menu, 8, Act::Menu);
        ui.sign(sign::DOWN, &menu, 14, tone(INK));
        ui.hit(menu, Act::Menu);
        let own = self.page != Page::Stage;
        ui.tool(signs::SHELF, Rect::sized(menu.right + 10, 6, 34, 34), Act::ToLibrary, own);
        let title = Rect::sized(0, 0, width, BAR);
        let now = self.now().cloned();
        let mut left = menu.right + 52;
        let (word, strokes, act) = if own { ("Zurück", sign::BACK, Act::Back) } else { (now.as_ref().map_or("", |song| if song.album.is_empty() { &song.artist } else { &song.album }), sign::NOTE, Act::ToAlbum) };
        if !word.is_empty() {
            let wide = BOLD.width(word, 13).min(width / 4) + 40;
            let area = Rect::sized(left, 8, wide, 30);
            ui.hover(&area, 8, act);
            ui.sign(strokes, &Rect::sized(left + 4, 8, 24, 30), 16, tone(INK));
            ui.within(&BOLD, 13, left + 31, &area, wide - 38, word, tone(INK));
            ui.hit(area, act);
            left += wide;
        }
        let heading = match (own, &now) { (true, _) => "Mediathek", (_, Some(song)) => &song.title, _ => "Player" };
        let wide = BOLD.width(heading, 13).min(width - 2 * left.max(150) - 20);
        if wide > 60 || wide == BOLD.width(heading, 13) {
            ui.within(&BOLD, 13, (width - wide) / 2, &title, wide + 2, heading, tone(INK));
        }
        let area = Rect::new(EDGE, BAR, width - EDGE, height - EDGE);
        ui.panel(&area);
        let low = Rect { top: area.bottom - LOW, ..area };
        let side = if own || self.side.is_none() { 0 } else { SIDE.min(area.width() / 2) };
        let top = Rect { bottom: low.top, ..area };
        if own {
            self.stage = Rect::default();
            shelf::draw(ui, self, &top);
        } else {
            self.stage = Rect { right: top.right - side, ..top };
            ui.hit(self.stage, Act::Stage);
            self.stage(ui, height);
            if side > 0 {
                self.side(ui, &Rect { left: top.right - side, ..top });
            }
        }
        self.low(ui, &low);
        self.above(ui, (width, height));
    }
    /// Das Bild zur Musik. Im Fenster, `high` ist dessen Höhe, sind die Ecken oben rund.
    fn stage(&mut self, ui: &mut View, high: i32) {
        let area = self.stage;
        let wish = *self.wish();
        let picture = self.art.clone();
        let scene = Scene { wish: &wish, art: &picture, logo: self.pictures[0].as_ref(), back: self.pictures[1].as_ref(), accent: ui.fill, ear: &self.ear, time: self.clock, mini: false };
        if self.at.is_some() {
            scene.draw(ui.canvas, &area);
        } else {
            let plain = crate::sight::Wish { ground: Ground::Color, middle: Middle::Nothing, style: Style::Waves, ..wish };
            Scene { wish: &plain, ..scene }.draw(ui.canvas, &area);
        }
        match self.now() {
            Some(song) if wish.style == Style::Cover => {
                let half = (area.width().min(area.height()) * 3 / 10).min(260);
                let top = area.top + area.height() / 2 + half - area.width().min(area.height()) * 6 / 100 + 18;
                if top + 60 < area.bottom {
                    let middle = |ui: &mut View, font: &'static grafik::Font, size: i32, top: i32, text: &str, color: Color| {
                        let wide = font.width(text, size).min(area.width() - 60);
                        ui.within(font, size, area.left + (area.width() - wide) / 2, &Rect::sized(area.left, top, area.width(), size + 8), wide + 2, text, color);
                    };
                    middle(ui, &BOLD, 26, top, &song.title, WHITE);
                    middle(ui, &NORMAL, 16, top + 37, &song.artist, 0xd4d4e2);
                }
            }
            Some(song) if wish.title => {
                let left = area.left + 28;
                ui.within(&BOLD, 26, left, &Rect::new(left, area.bottom - 78, area.right, area.bottom - 46), area.width() - 56, &song.title, WHITE);
                ui.within(&NORMAL, 16, left, &Rect::new(left, area.bottom - 46, area.right, area.bottom - 22), area.width() - 56, &song.artist, 0xd4d4e2);
            }
            Some(_) => {}
            None => {
                ui.middle(&BOLD, 24, &Rect::sized(area.left, area.top + area.height() / 2 - 96, area.width(), 32), "Was möchtest du hören?", WHITE);
                let left = area.left + (area.width() - 300) / 2;
                let top = area.top + area.height() / 2 + 62;
                ui.button(Rect::sized(left, top, 145, 36), "Datei öffnen", Act::OpenFile, true);
                ui.button(Rect::sized(left + 155, top, 145, 36), "Mediathek", Act::ToLibrary, false);
            }
        }
        if let Some((text, _)) = &self.note {
            let wide = BOLD.width(text, 14) + 32;
            let pill = Rect::sized(area.left + (area.width() - wide) / 2, area.top + 22, wide, 34);
            ui.plate(&pill, 17, (0x101018, 190), (0, 0), None);
            ui.middle(&BOLD, 14, &pill, text, WHITE);
        }
        if high > 0 {
            let radius = 14;
            let frame = frame_color(high);
            round(ui.canvas, area.left, area.top, radius, false, frame);
            if self.side.is_none() {
                round(ui.canvas, area.right - radius, area.top, radius, true, frame);
            }
        }
    }
    /// Die Leiste unten
    fn low(&mut self, ui: &mut View, area: &Rect) {
        let middle = (area.top + area.bottom) / 2;
        let tool = |left: i32| Rect::sized(left, middle - 17, 34, 34);
        let wide = area.width();
        let mut x = area.left + 14;
        ui.tool(signs::PREVIOUS, tool(x), Act::Previous, false);
        let play = ui.key(Rect::sized(x + 38, middle - 19, 52, 38), 12, Act::Play, ui.fill);
        signs::play(ui.canvas, &play, 20, self.playing, WHITE);
        ui.tool(signs::NEXT, tool(x + 94), Act::Next, false);
        x += 134;
        // Von rechts: Vollbild, Warteschlange, Text, Ton, Effekt, Lautstärke. Wird es eng, fehlen die mittleren.
        let mut right = area.right - 14 - 34;
        ui.tool(if self.whole { signs::WINDOWED } else { signs::WHOLE }, tool(right), Act::Whole, false);
        let on = |side: Side| self.side == Some(side) && self.page == Page::Stage;
        let mut sides = vec![(signs::QUEUE, Side::Queue, on(Side::Queue) || on(Side::Marks))];
        if wide > 760 {
            sides.extend([(signs::TUNE, Side::Flow, on(Side::Flow)), (signs::TEXT, Side::Words, on(Side::Words)), (signs::EFFECT, Side::Look, on(Side::Look)), (signs::TRACKS, Side::Tone, on(Side::Tone))]);
        }
        for (strokes, side, on) in sides {
            right -= 38;
            ui.tool(strokes, tool(right), Act::Side(side), on);
        }
        if wide > 620 {
            right -= 96;
            self.wedge(ui, &Rect::sized(right, middle - 13, 86, 26));
            right -= 38;
            ui.tool(if self.mute || self.volume == 0 { signs::QUIET } else { signs::LOUD }, tool(right), Act::Mute, false);
        }
        self.time_bar = Rect::new(x, area.top + 6, right - 8, area.bottom - 6);
        let bar = self.time_bar;
        self.timeline(ui, &bar);
        let line = Rect::new(bar.left + 56, middle - 20, bar.right - 56, middle + 20);
        if line.width() > 30 {
            ui.hit(line, Act::Slide(Slider::Time));
        }
    }
    /// Die Lautstärke als Keil
    fn wedge(&self, ui: &mut View, area: &Rect) {
        let to = |x: i32, y: i32| (x * 256, y * 256);
        let fill = ui.fill;
        let mut shape = |right: i32, color: Color| {
            if right > area.left {
                let part = |x: i32| area.bottom - 4 - (x - area.left) * (area.height() - 8) / area.width();
                let mut path = Path::default();
                let (a, b) = (to(area.left, area.bottom - 1), to(area.left, part(area.left)));
                path.go(a.0, a.1);
                for (x, y) in [b, to(right, part(right)), to(right, area.bottom - 1)] {
                    path.line(x, y);
                }
                path.close();
                ui.canvas.path(path, color);
            }
        };
        shape(area.right, tone(BORDER));
        shape(area.left + area.width() * if self.mute { 0 } else { self.volume } / 100, fill);
        ui.hit(Rect { left: area.left - 6, right: area.right + 6, top: area.top - 4, bottom: area.bottom + 4 }, Act::Slide(Slider::Volume));
    }
    /// Zeit, Wellenform, Länge
    fn timeline(&mut self, ui: &mut View, area: &Rect) {
        let middle = (area.top + area.bottom) / 2;
        let line = Rect::new(area.left + 56, middle - 18, area.right - 56, middle + 18);
        let place = self.aim.unwrap_or(self.place);
        let left = Rect { right: line.left - 10, ..*area };
        if self.at.is_some() {
            ui.right(&NORMAL, 14, &left, &time(place), tone(MUTED));
            ui.line(&NORMAL, 14, line.right + 10, area, &time(self.length), tone(MUTED));
        }
        if line.width() <= 30 {
            return;
        }
        let part = if self.length > 0.0 { (place / self.length).clamp(0.0, 1.0) } else { 0.0 };
        let knob = line.left + (part * f64::from(line.width())) as i32;
        let (on, off) = (ui.fill, tone(BORDER));
        if self.wave.is_empty() {
            let thin = Rect::new(line.left, middle - 4, line.right, middle + 4);
            ui.canvas.rounded(&thin, 4, off);
            if self.at.is_some() && knob > line.left + 4 {
                ui.canvas.rounded(&Rect { right: knob, ..thin }, 4, on);
            }
        } else {
            let count = (line.width() / 4).max(1);
            for at in 0..count {
                let range = at as usize * self.wave.len() / count as usize..((at + 1) as usize * self.wave.len() / count as usize).max(at as usize * self.wave.len() / count as usize + 1);
                let loud = self.wave.get(range).and_then(|part| part.iter().max()).map_or(0, |&loud| i32::from(loud));
                let (x, half) = (line.left + 4 * at, 2 + loud * 14 / 255);
                ui.canvas.rounded(&Rect::new(x, middle - half, x + 3, middle + half), 1, if x < knob { on } else { off });
            }
        }
        if self.at.is_none() {
            return;
        }
        let spot = |to: f64| line.left + (to / self.length.max(0.1) * f64::from(line.width())) as i32;
        // Der Abschnitt, der sich wiederholt
        if let (Some(from), to) = self.part {
            let to = to.map_or(knob, spot);
            ui.canvas.rounded(&Rect::new(spot(from), line.bottom - 1, to.max(spot(from) + 3), line.bottom + 2), 1, 0xe8892b);
        }
        for (_, at) in self.own_marks() {
            ui.canvas.dot(((spot(at)) * 256, (line.top - 1) * 256), 3 * 256, 0xe8892b, 255);
        }
        ui.plate(&Rect::sized(knob - 3, middle - 13, 6, 26), 3, (WHITE, 255), (tone(BORDER), 255), Some(Shadow { color: 0x1b1a1f, alpha: 90, blur: 4, down: 1 }));
        if ui.hot == Some(Act::Slide(Slider::Time)) || self.aim.is_some() {
            let at = f64::from(self.pointer.0 - line.left).clamp(0.0, f64::from(line.width())) / f64::from(line.width()) * self.length;
            let text = time(self.aim.unwrap_or(at));
            let wide = NORMAL.width(&text, 13) + 16;
            let x = (self.pointer.0 - wide / 2).clamp(line.left, line.right - wide);
            let tip = Rect::sized(x, area.top - 4, wide, 22);
            ui.plate(&tip, 7, (0x22212a, 240), (0, 0), None);
            ui.middle(&NORMAL, 13, &tip, &text, WHITE);
        }
    }
    fn side(&mut self, ui: &mut View, area: &Rect) {
        let queue = matches!(self.side, Some(Side::Queue | Side::Marks));
        let tabs: &[(&'static [Stroke], &str, Side)] = if queue { &[(signs::QUEUE, "Als Nächstes", Side::Queue), (signs::MARK, "Lesezeichen", Side::Marks)] } else {
            &[(signs::TUNE, "Ablauf", Side::Flow), (signs::EFFECT, "Effekt", Side::Look), (signs::TRACKS, "Ton", Side::Tone), (signs::TEXT, "Text", Side::Words)]
        };
        let bar = Rect::sized(area.left + 12, area.top + 11, area.width() - 24, 38);
        ui.canvas.rounded(&bar, 11, tone(if is_dark() { SURFACE } else { ELEVATED }));
        let count = tabs.len() as i32;
        for (at, &(strokes, name, side)) in tabs.iter().enumerate() {
            let cut = |at: i32| bar.left + 3 + at * (bar.width() - 6) / count;
            let place = Rect::new(cut(at as i32), bar.top + 3, cut(at as i32 + 1), bar.bottom - 3);
            let on = self.side == Some(side);
            if on { ui.card(&place, 9) } else { ui.hover(&place, 9, Act::Side(side)) }
            let font = if on { &BOLD } else { &NORMAL };
            let color = if on { ui.link } else { tone(INK) };
            let left = place.left + (place.width() - 23 - font.width(name, 13)) / 2;
            ui.sign(strokes, &Rect::sized(left, place.top, 16, place.height()), 16, color);
            ui.line(font, 13, left + 23, &place, name, color);
            // Der offene Reiter tut nichts, sonst ginge die Spalte aus Versehen zu.
            ui.hit(place, if on { Act::Nothing } else { Act::Side(side) });
        }
        let below = Rect { top: bar.bottom + 8, ..*area };
        let scroll = self.side_scroll;
        let mut y = below.top + 4 - scroll;
        inside(ui, &below, |ui| match self.side {
            Some(Side::Flow) => self.flow(ui, &below, &mut y),
            Some(Side::Look) => self.look(ui, &below, &mut y),
            Some(Side::Tone) => self.tones(ui, &below, &mut y),
            Some(Side::Words) => self.text(ui, &below, &mut y),
            Some(Side::Queue) => shelf::queue(ui, self, &below, &mut y),
            Some(Side::Marks) => self.bookmarks(ui, &below, &mut y),
            None => {}
        });
        self.side_most = (y + scroll - below.bottom).max(0);
        self.side_scroll = self.side_scroll.min(self.side_most);
        shelf::scroll_mark(ui, &below, self.side_scroll, self.side_most);
    }
    fn flow(&mut self, ui: &mut View, area: &Rect, y: &mut i32) {
        let one = card(ui, area, y, 42 + 42, "Tempo");
        let mut at = one.top + 36;
        let line = Rect::new(one.left + 14, at, one.right - 14, at + 42);
        slider(ui, &Rect { right: line.right - 58, ..line }, Slider::Speed, if self.speed <= 100 { self.speed - 50 } else { 50 + (self.speed - 100) / 2 });
        ui.right(&NORMAL, 14, &line, &format!("{} %", self.speed), tone(MUTED));
        let two = card(ui, area, y, 42 + 84 + 4, "Reihenfolge");
        at = two.top + 40;
        let line = row(ui, &two, &mut at, "Gemischt", true);
        switch(ui, line.right, (line.top + line.bottom) / 2, Act::Shuffle, self.shuffle);
        let line = row(ui, &two, &mut at, "Wiederholen", false);
        // Reicht einen Klick weiter: Aus, Alle, dieses Lied
        ui.button(Rect::sized(line.right - 104, line.top + 6, 104, 30), match self.repeat { Repeat::Off => "Aus", Repeat::All => "Alle", Repeat::One => "Dieses Lied" }, Act::Repeat, self.repeat != Repeat::Off);
        let three = card(ui, area, y, 42 + 44, "Einschlafen");
        let chosen = match self.sleep { Sleep::At(_, 15) => 1, Sleep::At(..) => 2, Sleep::Song => 3, Sleep::Off => 0 };
        ui.choice(Rect::sized(three.left + 12, three.top + 40, three.width() - 24, 34), &[("Aus", Act::Sleep(0)), ("15 Min.", Act::Sleep(15)), ("30 Min.", Act::Sleep(30)), ("Lied", Act::SleepSong)], chosen);
        let four = card(ui, area, y, 42 + 44, "Abschnitt wiederholen");
        let text = |part: Option<f64>, name: &str| part.map_or(name.into(), time);
        let each = (four.width() - 24 - 12) / 3;
        for (i, (label, act, on)) in [(text(self.part.0, "Anfang"), Act::PartFrom, self.part.0.is_some()), (text(self.part.1, "Ende"), Act::PartTo, self.part.1.is_some()), ("Aus".into(), Act::PartOff, false)].into_iter().enumerate() {
            ui.button(Rect::sized(four.left + 12 + i as i32 * (each + 6), four.top + 40, each, 34), &label, act, on);
        }
    }
    fn look(&mut self, ui: &mut View, area: &Rect, y: &mut i32) {
        let wish = *self.wish();
        let picture = self.art.clone();
        let one = card(ui, area, y, 42 + 2 * 72 + 8, "Visualizer");
        let each = (one.width() - 16) / 4;
        for (at, (style, name)) in STYLES.into_iter().enumerate() {
            let place = Rect::sized(one.left + 8 + at as i32 % 4 * each, one.top + 38 + at as i32 / 4 * 72, each, 70);
            let on = style == wish.style;
            if on {
                ui.canvas.rounded(&place.grown(-1), 10, ui.fill);
                ui.canvas.rounded(&place.grown(-3), 8, tone(if is_dark() { ELEVATED } else { SURFACE }));
            } else {
                ui.hover(&place.grown(-1), 10, Act::Style(at));
            }
            let small = Rect::sized(place.left + 6, place.top + 6, place.width() - 12, 40);
            Scene { wish: &crate::sight::Wish { style, ground: if wish.ground == Ground::Picture { Ground::Color } else { wish.ground }, ..wish }, art: &picture, logo: self.pictures[0].as_ref(), back: None, accent: ui.fill, ear: &self.still, time: 9_000, mini: true }.draw(ui.canvas, &small);
            for (x, right) in [(small.left, false), (small.right - 6, true)] {
                round(ui.canvas, x, small.top, 6, right, tone(if is_dark() { ELEVATED } else { SURFACE }));
            }
            ui.middle(if on { &BOLD } else { &NORMAL }, 12, &Rect { top: small.bottom + 2, bottom: place.bottom - 3, ..place }, name, tone(INK));
            ui.hit(place, Act::Style(at));
        }
        let two = card(ui, area, y, 42 + 84 + 4, "In der Mitte");
        let mut at = two.top + 40;
        let line = Rect::new(two.left + 12, at, two.right - 12, at + 42);
        ui.choice(Rect::sized(line.left, line.top, line.width(), 34), &[("Cover", Act::Middle(Middle::Cover)), ("Eigenes", Act::Middle(Middle::Own)), ("NyuOS", Act::Middle(Middle::Nyu)), ("Ohne", Act::Middle(Middle::Nothing))], wish.middle as usize);
        at += 42;
        let line = row(ui, &two, &mut at, "Pulsiert im Takt", true);
        switch(ui, line.right, (line.top + line.bottom) / 2, Act::Switch(Switch::Pulse), wish.pulse);
        let three = card(ui, area, y, 42 + 7 * 42 + 4, "Aussehen");
        at = three.top + 38;
        let line = row(ui, &three, &mut at, "Farben", true);
        few(ui, &line, &[("Cover", Act::Paint(Paint::Cover)), ("Akzent", Act::Paint(Paint::Accent)), ("Weiß", Act::Paint(Paint::White))], wish.paint as usize);
        let line = row(ui, &three, &mut at, "Hintergrund", false);
        few(ui, &line, &[("Farbe", Act::Ground(Ground::Color)), ("Schwarz", Act::Ground(Ground::Black)), ("Bild", Act::Ground(Ground::Picture))], wish.ground as usize);
        for (name, which, value) in [("Ausschlag", Slider::Strong, wish.strong), ("Weich", Slider::Soft, wish.soft), ("Leuchten", Slider::Glow, wish.glow)] {
            let line = row(ui, &three, &mut at, name, false);
            slider(ui, &Rect { left: line.right - 178, right: line.right - 52, ..line }, which, value);
            ui.right(&NORMAL, 13, &line, &format!("{value} %"), tone(MUTED));
        }
        for (name, which, on) in [("Titel zeigen", Switch::Title, wish.title), ("Ohne Blitzen", Switch::Calm, wish.calm)] {
            let line = row(ui, &three, &mut at, name, false);
            switch(ui, line.right, (line.top + line.bottom) / 2, Act::Switch(which), on);
        }
        let four = card(ui, area, y, 50, "");
        let line = row(ui, &four, &mut (four.top + 4), "Für alle Lieder", true);
        switch(ui, line.right, (line.top + line.bottom) / 2, Act::Switch(Switch::Every), self.every);
    }
    fn tones(&mut self, ui: &mut View, area: &Rect, y: &mut i32) {
        let one = card(ui, area, y, 42 + 4 * 62 + 6, "Klangbild");
        let each = (one.width() - 20) / 2;
        for (at, (name, values)) in TONES.iter().enumerate() {
            let place = Rect::sized(one.left + 10 + at as i32 % 2 * each, one.top + 38 + at as i32 / 2 * 62, each, 60).grown(-3);
            let (act, on) = (Act::Tone(at), self.tone == at);
            ui.canvas.rounded(&place, 11, if on { ui.fill } else { tone(if is_dark() { SURFACE } else { ELEVATED }) });
            ui.hover(&place, 11, act);
            // Die Kurve als kleine Balken
            for (i, &value) in values.iter().enumerate() {
                let high = 5 + value * 3;
                ui.canvas.rounded(&Rect::sized(place.left + 12 + i as i32 * 6, place.top + 27 - high / 2, 4, high), 2, if on { WHITE } else { ui.link });
            }
            ui.within(if on { &BOLD } else { &NORMAL }, 14, place.left + 56, &place, place.width() - 62, name, if on { WHITE } else { tone(INK) });
            ui.hit(place, act);
        }
        let two = card(ui, area, y, 56, "");
        let line = row(ui, &two, &mut (two.top + 7), "Alle Lieder gleich laut", true);
        switch(ui, line.right, (line.top + line.bottom) / 2, Act::Switch(Switch::Even), self.even);
    }
    fn text(&mut self, ui: &mut View, area: &Rect, y: &mut i32) {
        if self.words.is_empty() {
            empty(ui, area, signs::TEXT, "Kein Liedtext", "In dieser Datei steht keiner.");
            return;
        }
        let now = self.line();
        *y += 6;
        for (at, (_, line)) in self.words.iter().enumerate() {
            let on = now == Some(at);
            if on && self.lined != now {
                // Die gesungene Zeile bleibt im oberen Drittel.
                (self.lined, self.dirty) = (now, true);
                self.side_scroll = (*y + self.side_scroll - area.top - area.height() / 3).max(0);
            }
            let (font, size) = if on { (&BOLD, 17) } else { (&NORMAL, 15) };
            for part in blatt::ui::wrap(font, size, area.width() - 48, if line.is_empty() { " " } else { line }) {
                ui.text(font, size, area.left + 24, *y, &part, if on { ui.link } else if now.is_some_and(|now| at < now) { tone(FAINT) } else { tone(INK) });
                *y += size + 9;
            }
            *y += 4;
        }
        *y += 20;
    }
    fn bookmarks(&mut self, ui: &mut View, area: &Rect, y: &mut i32) {
        let marks = self.own_marks();
        ui.button(Rect::sized(area.left + 12, *y, area.width() - 24, 36), "Lesezeichen setzen", Act::Mark, true);
        *y += 48;
        if marks.is_empty() {
            empty(ui, &Rect { top: *y, ..*area }, signs::MARK, "Noch keine", "Merke dir Stellen in diesem Lied.");
            return;
        }
        let one = card(ui, area, y, 8 + 42 * marks.len() as i32, "");
        let mut at = one.top + 4;
        for (i, (mark, to)) in marks.into_iter().enumerate() {
            let line = Rect::new(one.left + 6, at + 2, one.right - 6, at + 40);
            ui.hover(&line, 9, Act::MarkRow(mark));
            ui.hit(line, Act::MarkRow(mark));
            row(ui, &one, &mut at, &time(to), i == 0);
            gone(ui, &Rect::sized(line.right - 32, line.top + 4, 30, 30), Act::MarkGone(mark));
        }
    }
    /// Fenster über dem Fenster
    fn above(&mut self, ui: &mut View, (width, height): (i32, i32)) {
        let Some(card) = &self.card else { return };
        ui.canvas.blend(&Rect::sized(0, 0, width, height), 0x101018, 90);
        ui.hit(Rect::sized(0, 0, width, height), Act::CloseCard);
        let wide = 480.min(width - 40);
        let lines: Vec<(&str, Vec<_>)> = card.lines.iter().map(|(name, value)| (name.as_str(), broken(value, wide - 48 - 200))).collect();
        let high = 70 + lines.iter().map(|line| 12 + 20 * line.1.len() as i32).sum::<i32>() + 16;
        let area = Rect::sized((width - wide) / 2, ((height - high) / 2).max(10), wide, high);
        ui.raised(&area, 18);
        ui.hit(area, Act::Nothing);
        ui.text(&BOLD, 18, area.left + 24, area.top + 20, &card.title, tone(INK));
        ui.tool(CROSS, Rect::sized(area.right - 48, area.top + 14, 34, 34), Act::CloseCard, false);
        let mut y = area.top + 64;
        for (at, (name, parts)) in lines.iter().enumerate() {
            if at > 0 {
                ui.canvas.fill(&Rect::sized(area.left + 24, y - 3, wide - 48, 1), tone(HAIRLINE));
            }
            ui.text(&NORMAL, 14, area.left + 24, y + 3, name, tone(MUTED));
            for part in parts {
                ui.text(&NORMAL, 14, area.left + 24 + 200, y + 3, part, tone(INK));
                y += 20;
            }
            y += 12;
        }
    }
}
/// Bricht auch lange Pfade um, in denen es keine Leerzeichen gibt.
fn broken(text: &str, wide: i32) -> Vec<String> {
    let mut out = vec![String::new()];
    for c in text.chars() {
        let last = out.len() - 1;
        out[last].push(c);
        if NORMAL.width(&out[last], 14) > wide {
            out[last].pop();
            out.push(c.into());
        }
    }
    out
}
/// Kleines Kreuz am Ende einer Zeile
pub fn gone(ui: &mut View, area: &Rect, act: Act) {
    ui.hover(area, 8, act);
    ui.sign(CROSS, area, 14, tone(MUTED));
    ui.hit(*area, act);
}
/// Die Farbe des Rahmens dort, wo die Bühne anfängt, siehe `Base::draw`
fn frame_color(high: i32) -> Color {
    let light = mix(tone(FRAME), tone(SURFACE), if is_dark() { 0 } else { 170 });
    mix(light, tone(FRAME), ((BAR + 5) * 255 / high.max(1)).clamp(0, 255) as u32)
}
/// Macht eine Ecke oben rund, indem sie außen die Farbe von dahinter bekommt.
fn round(canvas: &mut Canvas, left: i32, top: i32, radius: i32, right: bool, color: Color) {
    let area = Rect::sized(left, top, radius, radius);
    let mut part = canvas.part(&area);
    let size = part.scale().to(radius);
    part.real().rows(&Rect::sized(0, 0, size, size), |y, first, row| {
        let down = size as f32 - y as f32 - 0.5;
        for (x, pixel) in (first..).zip(row) {
            let across = if right { x as f32 + 0.5 } else { size as f32 - x as f32 - 0.5 };
            let away = tonleser::math::root(across * across + down * down) - size as f32 + 0.5;
            if away > 0.0 {
                *pixel = mix(*pixel, color, (away.min(1.0) * 255.0) as u32);
            }
        }
    });
}
