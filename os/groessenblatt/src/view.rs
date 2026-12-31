// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeichnet das Fenster: links das Bild, darunter alle, wenn es mehrere sind, rechts die Regler
use crate::{paint::Shot, state::{style, Act, Field, State, FITS, OWN, QUALITIES, SIZES, UNITS}, COLOR, SIGN};
use alloc::{format, string::{String, ToString}, vec::Vec};
use blatt::{base::{BAR, EDGE}, parts::{hint, inside, switch}, ui::{wrap, CROSS}, Ui};
use grafik::{is_dark, mix, plate::Shadow, sign, theme::*, tone, Rect, Surface, TextCache, BOLD, NORMAL};
use groesse::{Fit, Format, Method, Unit};

type View<'a, 'b> = Ui<'a, 'b, Act>;
const SIDE: i32 = 316;
/// Ein kleines Bild in der Reihe
const SMALL: i32 = 64;

pub fn bytes(count: u64) -> String {
    let (unit, name) = match count { 0..=999_999 => (1000, "KB"), 1_000_000..=999_999_999 => (1_000_000, "MB"), _ => (1_000_000_000, "GB") };
    let tenth = (count * 10 + unit / 2) / unit;
    if tenth < 100 && unit > 1000 { format!("{},{} {name}", tenth / 10, tenth % 10) } else { format!("{} {name}", (count + unit / 2).max(unit) / unit) }
}
fn sides(size: (i32, i32)) -> String {
    format!("{} × {}", size.0, size.1)
}
/// Der größte Platz in `area` mit diesen Seiten, in der Mitte
fn fitted(area: &Rect, size: (i32, i32)) -> Rect {
    let (wide, high) = (i64::from(size.0.max(1)), i64::from(size.1.max(1)));
    let (room, tall) = (i64::from(area.width()), i64::from(area.height()));
    let (wide, high) = if wide * tall > high * room { (room, (high * room / wide).max(1)) } else { ((wide * tall / high).max(1), tall) };
    Rect::sized(area.left + ((room - wide) / 2) as i32, area.top + ((tall - high) / 2) as i32, wide as i32, high as i32)
}
fn whole(shot: &Shot) -> Rect {
    Rect::sized(0, 0, shot.size.0, shot.size.1)
}
impl State {
    pub fn draw(&mut self, image: &mut Surface, cache: &mut TextCache) {
        let mut base = core::mem::take(&mut self.base);
        // Die Rechnung braucht beim Zeichnen die Größe der Punkte.
        let scale = base.scale;
        base.draw(image, cache, COLOR, |ui, size| {
            self.base.scale = scale;
            self.inside(ui, size);
        });
        self.base = base;
        self.scroll = self.scroll.clamp(0, self.most);
    }
    fn inside(&mut self, ui: &mut View, (wide, high): (i32, i32)) {
        let left = ui.icon(SIGN, COLOR);
        let title = Rect::sized(0, 0, wide, BAR);
        ui.line(&BOLD, 14, left + 6, &title, "Bildgröße", tone(INK));
        let about = match (&self.items[..], self.loading) {
            ([], _) => String::new(),
            ([one], 0) => one.name().into(),
            (all, _) => format!("{} Bilder", all.len()),
        };
        let from = left + 18 + BOLD.width("Bildgröße", 14);
        let room = wide - 200 - from;
        ui.within(&NORMAL, 13, from, &title, room, &about, tone(MUTED));
        if self.items.len() == 1 && self.progress.is_none() {
            ui.tool(sign::PLUS, Rect::sized(from + NORMAL.width(&about, 13).min(room) + 8, 9, 28, 28), Act::Add, false);
        }
        let sheet = Rect::new(EDGE, BAR, wide - SIDE - EDGE, high - EDGE);
        ui.panel(&sheet);
        if self.items.is_empty() {
            self.empty(ui, &sheet);
        } else {
            let row = if self.items.len() > 1 { SMALL + 26 } else { 0 };
            self.picture(ui, &Rect::new(sheet.left + 14, sheet.top + 14, sheet.right - 14, sheet.bottom - 14 - row));
            if row > 0 {
                self.row(ui, &Rect::new(sheet.left + 14, sheet.bottom - row - 2, sheet.right - 14, sheet.bottom - 8));
            }
        }
        self.controls_into(ui, &Rect::new(sheet.right + 14, BAR, wide - 14, high - EDGE));
    }
    fn empty(&mut self, ui: &mut View, area: &Rect) {
        let middle = (area.top + area.bottom) / 2;
        let icon = Rect::sized((area.left + area.right) / 2 - 32, middle - 96, 64, 64);
        ui.plate(&icon, 18, (COLOR, 255), (mix(COLOR, 0, 40), 255), Some(Shadow { color: COLOR, alpha: 90, blur: 16, down: 5 }));
        ui.sign(SIGN, &icon, 44, WHITE);
        let text = if self.loading > 0 { "Bilder werden gelesen …" } else { "Zieh Bilder hierher" };
        ui.middle(&BOLD, 18, &Rect::new(area.left, middle - 18, area.right, middle + 10), text, tone(INK));
        if self.loading == 0 {
            let button = Rect::sized((area.left + area.right) / 2 - 80, middle + 26, 160, 36);
            ui.button(button, "Bild wählen", Act::Add, false);
        }
        if let Some((text, true)) = &self.note {
            let text = text.clone();
            self.told(ui, &Rect::new(area.left + 14, area.bottom - 64, area.right - 14, area.bottom - 14), &text);
        }
    }
    fn told(&self, ui: &mut View, area: &Rect, text: &str) {
        for (at, line) in wrap(&NORMAL, 13, area.width() - 20, text).iter().take(3).enumerate() {
            ui.middle(&NORMAL, 13, &Rect::sized(area.left, area.top + 18 * at as i32, area.width(), 18), line, tone(DANGER));
        }
    }
    fn picture(&mut self, ui: &mut View, area: &Rect) {
        self.shown = *area;
        let Some(item) = self.items.get(self.at) else { return };
        let shot = item.shot.clone();
        if self.grow {
            let fits = |zoomed: &&crate::state::Zoomed| zoomed.path == item.path;
            let part = self.zoom_part();
            let Some((zoomed, part)) = self.zoomed.as_ref().filter(fits).zip(part) else {
                let place = fitted(area, item.size);
                return shot.draw(ui.canvas, &place, &whole(&shot), &place);
            };
            // Bis das neue Stück gerechnet ist, bleibt das alte an seiner Stelle im Bild stehen.
            let real = ui.canvas.scale();
            let own = |value: i32| real.from(value * self.times);
            let middle = |low: i32, high: i32, size: i32| (low + high - size) / 2;
            let size = (own(part.width()), own(part.height()));
            let corner = (middle(area.left, area.right, size.0), middle(area.top, area.bottom, size.1));
            let place = Rect::sized(corner.0 + own(zoomed.part.left - part.left), corner.1 + own(zoomed.part.top - part.top), own(zoomed.part.width()), own(zoomed.part.height()));
            let seen = Rect::sized(corner.0, corner.1, size.0, size.1).meet(area);
            let line = area.left + area.width() * self.split / 1000;
            let (before, after) = (zoomed.before.clone(), zoomed.after.clone());
            inside(ui, &Rect { right: line, ..seen }, |ui| before.draw(ui.canvas, &place, &whole(&before), &place));
            inside(ui, &Rect { left: line, ..seen }, |ui| after.draw(ui.canvas, &place, &whole(&after), &place));
            ui.hit(*area, Act::Picture);
            for (left, text) in [(true, "Vorher"), (false, "Nachher")] {
                let wide = BOLD.width(text, 12) + 20;
                let tag = Rect::sized(if left { area.left + 10 } else { area.right - 10 - wide }, area.top + 10, wide, 24);
                // Kommt der Griff zu nah, verschwindet das Schild.
                if if left { tag.right + 4 < line } else { tag.left - 4 > line } {
                    ui.plate(&tag, 12, (0x1b1a1f, 150), (0, 0), None);
                    ui.middle(&BOLD, 12, &tag, text, WHITE);
                }
            }
            ui.canvas.fill(&Rect::new(line - 1, area.top, line + 1, area.bottom), WHITE);
            let knob = Rect::sized(line - 17, middle(area.top, area.bottom, 34), 34, 34);
            ui.plate(&knob, 17, (WHITE, 255), (0, 0), Some(Shadow { color: 0, alpha: 90, blur: 9, down: 2 }));
            ui.sign(sign::BACK, &knob.moved(-7, 0), 13, 0x3c3a44);
            ui.sign(sign::FORWARD, &knob.moved(7, 0), 13, 0x3c3a44);
            ui.hit(Rect::new(line - 17, area.top, line + 17, area.bottom).meet(area), Act::Split);
            return;
        }
        let Some(plan) = self.plan_of(item) else {
            let place = fitted(area, item.size);
            return shot.draw(ui.canvas, &place, &whole(&shot), &place);
        };
        // Was wegfällt, ist blass. Gestreckt zeigt es sich schon so, wie es wird.
        let stretched = self.size == OWN && self.fit == Fit::Stretch;
        let place = fitted(area, if stretched { plan.size } else { item.size });
        let across = |at: i32| place.left + (i64::from(at) * i64::from(place.width()) / i64::from(item.size.0)) as i32;
        let down = |at: i32| place.top + (i64::from(at) * i64::from(place.height()) / i64::from(item.size.1)) as i32;
        let bright = Rect::new(across(plan.cut.left), down(plan.cut.top), across(plan.cut.right), down(plan.cut.bottom));
        shot.draw(ui.canvas, &place, &whole(&shot), &bright);
    }
    /// Alle Bilder nebeneinander
    fn row(&mut self, ui: &mut View, area: &Rect) {
        let step = SMALL + 10;
        let most = (step * (self.items.len() as i32 + 1) - area.width()).max(0);
        self.strip = self.strip.clamp(0, most);
        inside(ui, area, |ui| {
            for (at, item) in self.items.iter().enumerate() {
                let place = Rect::sized(area.left + step * at as i32 - self.strip + 4, area.top + 8, SMALL, SMALL);
                if place.right < area.left || place.left > area.right {
                    continue;
                }
                if at == self.at {
                    ui.canvas.rounded(&place.grown(4), 9, ui.fill);
                }
                ui.canvas.rounded(&place, 6, tone(SURFACE));
                // Die Mitte des Bilds füllt das Quadrat.
                let shot = &item.shot;
                let side = shot.size.0.min(shot.size.1);
                shot.draw(ui.canvas, &place.grown(-1), &Rect::sized((shot.size.0 - side) / 2, (shot.size.1 - side) / 2, side, side), &place);
                ui.hit(place, Act::Pick(at));
                let cross = Rect::sized(place.right - 21, place.top + 3, 18, 18);
                if matches!(ui.hot, Some(Act::Pick(hot) | Act::Drop(hot)) if hot == at) {
                    ui.plate(&cross, 9, (0x1b1a1f, if ui.hot == Some(Act::Drop(at)) { 230 } else { 160 }), (0, 0), None);
                    ui.sign(CROSS, &cross, 12, WHITE);
                    ui.hit(cross, Act::Drop(at));
                }
            }
            let place = Rect::sized(area.left + step * self.items.len() as i32 - self.strip + 4, area.top + 8, SMALL, SMALL);
            let place = ui.key(place, 9, Act::Add, tone(if is_dark() { ELEVATED } else { SURFACE }));
            ui.sign(sign::PLUS, &place, 24, tone(MUTED));
        });
    }
    fn controls_into(&mut self, ui: &mut View, area: &Rect) {
        let foot = 126;
        let room = Rect::new(area.left - 6, area.top, area.right + 6, area.bottom - foot);
        self.controls = room;
        let mut down = area.top + 2 - self.scroll;
        inside(ui, &room, |ui| self.settings_into(ui, area, &mut down));
        self.most = (down + self.scroll - room.bottom).max(0);
        if self.scroll < self.most {
            // Darunter geht es noch weiter.
            let line = Rect::new(area.left, room.bottom - 1, area.right, room.bottom);
            ui.canvas.fill(&line, tone(BORDER));
        }
        self.foot(ui, &Rect::new(area.left, area.bottom - foot + 10, area.right, area.bottom));
    }
    fn settings_into(&mut self, ui: &mut View, area: &Rect, down: &mut i32) {
        let (left, wide) = (area.left, area.width());
        let mut take = |high: i32, gap: i32| {
            let place = Rect::sized(left, *down, wide, high);
            *down += high + gap;
            place
        };
        ui.choice(take(38, 14), &[("Verkleinern", Act::Grow(false)), ("Vergrößern", Act::Grow(true))], usize::from(self.grow));
        if self.grow {
            ui.choice(take(38, 10), &[("2-fach", Act::Times(2)), ("3-fach", Act::Times(3)), ("4-fach", Act::Times(4))], self.times as usize - 2);
            ui.choice(take(38, 8), &[("Scharf", Act::Method(Method::Sharp)), ("Pixelbild", Act::Method(Method::Pixel))], usize::from(self.method == Method::Pixel));
            let text = if self.method == Method::Sharp { "Glatte Kanten für Fotos und Zeichnungen" } else { "Jeder Punkt bleibt eckig, gut für Spielgrafik" };
            hint(ui, left + 2, take(19, 14).top, wide, text, tone(MUTED));
        } else {
            let both = take(2 * 54 + 8, 14);
            for (at, place) in blatt::base::grid(&both, 2, 2, 8).into_iter().enumerate() {
                let on = at == self.size;
                let back = if on { ui.fill } else { tone(if is_dark() { ELEVATED } else { SURFACE }) };
                let place = ui.key(place, 11, Act::Size(at), back);
                let (name, under) = SIZES.get(at).map_or(("Eigene", "Breite und Höhe".to_string()), |size| (size.0, format!("{} Punkte", size.1)));
                ui.line(&BOLD, 14, place.left + 13, &Rect::sized(place.left, place.top + 8, 0, 20), name, if on { WHITE } else { tone(INK) });
                ui.line(&NORMAL, 12, place.left + 13, &Rect::sized(place.left, place.top + 27, 0, 18), &under, if on { mix(ui.fill, WHITE, 210) } else { tone(MUTED) });
            }
            if self.size == OWN {
                self.own_into(ui, &mut take);
            }
        }
        let name = |format: Option<Format>| match format { None => "Original", Some(Format::Jpeg) => "JPEG", _ => "PNG" };
        let formats = [None, Some(Format::Jpeg), Some(Format::Png)];
        let labels: Vec<_> = formats.iter().map(|&format| (name(format), Act::Format(format))).collect();
        ui.line(&BOLD, 13, left + 2, &take(20, 6), "Format", tone(INK));
        ui.choice(take(38, 14), &labels, formats.iter().position(|format| *format == self.format).unwrap_or(0));
        if self.has_quality() {
            ui.line(&BOLD, 13, left + 2, &take(20, 6), "Qualität", tone(INK));
            let labels: Vec<_> = QUALITIES.iter().enumerate().map(|(at, one)| (one.0, Act::Quality(at))).collect();
            ui.choice(take(38, 12), &labels, self.quality);
        }
        for (text, on, act) in [("Aufnahmedaten behalten", self.exif, Act::Exif), ("Als Kopie speichern", self.copy, Act::Copy)] {
            let line = take(34, 2);
            ui.line(&NORMAL, 14, left + 2, &line, text, tone(INK));
            switch(ui, line.right - 48, (line.top + line.bottom) / 2, on, act);
        }
        if !self.copy {
            hint(ui, left + 2, take(19, 6).top, wide, "Originale kommen in den Papierkorb", tone(MUTED));
        }
        if self.items.iter().any(|item| item.moves) {
            hint(ui, left + 2, take(19, 6).top, wide, "Bewegte GIFs: nur das erste Bild", tone(MUTED));
        }
    }
    fn own_into(&mut self, ui: &mut View, take: &mut impl FnMut(i32, i32) -> Rect) {
        let line = take(38, 8);
        // Was für das leere Feld herauskommt, steht blass darin.
        let real = self.items.get(self.at).and_then(|item| Some((self.plan_of(item)?.size, item)));
        let guess = |field: Field| real.map_or(String::new(), |(size, item)| {
            let (new, old) = if field == Field::Wide { (size.0, item.size.0) } else { (size.1, item.size.1) };
            match self.unit {
                Unit::Pixel => new.to_string(),
                Unit::Percent => (i64::from(new) * 100 / i64::from(old.max(1))).to_string(),
                Unit::Cm => { let tenth = i64::from(new) * 254 / i64::from(item.dpi.max(1)) / 10; format!("{},{}", tenth / 10, tenth % 10) }
            }
        });
        let half = (line.width() - 28) / 2;
        for (field, left, name) in [(Field::Wide, line.left, "Breite"), (Field::High, line.right - half, "Höhe")] {
            let place = Rect::sized(left, line.top, half, line.height());
            let entry = if field == Field::Wide { &self.wide } else { &self.high };
            let empty = self.wide.text.is_empty() && self.high.text.is_empty();
            let text = if empty { name.to_string() } else { guess(field) };
            entry.draw(ui, place, Act::Field(field), &style(self.focus == Some(field), self.is_wrong(field)), if text.is_empty() { name } else { &text });
        }
        ui.sign(CROSS, &Rect::sized(line.left + half, line.top, 28, line.height()), 14, tone(MUTED));
        let labels = [("Pixel", Act::Unit(Unit::Pixel)), ("Prozent", Act::Unit(Unit::Percent)), ("cm", Act::Unit(Unit::Cm))];
        ui.choice(take(38, 8), &labels, UNITS.iter().position(|unit| *unit == self.unit).unwrap_or(0));
        let labels = [("Einpassen", Act::Fit(Fit::Inside)), ("Füllen", Act::Fit(Fit::Fill)), ("Strecken", Act::Fit(Fit::Stretch))];
        ui.choice(take(38, 14), &labels, FITS.iter().position(|fit| *fit == self.fit).unwrap_or(0));
    }
    /// Was herauskommt, und der Knopf
    fn foot(&mut self, ui: &mut View, area: &Rect) {
        let button = Rect::sized(area.left, area.bottom - 40, area.width(), 40);
        if let Some(progress) = self.progress {
            let text = if progress.all == 1 { "Wird gerechnet …".to_string() } else { format!("{} von {}", (progress.done + 1).min(progress.all), progress.all) };
            ui.line(&BOLD, 14, area.left + 2, &Rect::sized(area.left, area.top + 4, area.width(), 22), &text, tone(INK));
            let track = Rect::sized(area.left, area.top + 36, area.width(), 6);
            ui.canvas.rounded(&track, 3, tone(HAIRLINE));
            let part = (track.width() as i64 * (2 * progress.done as i64 + 1) / (2 * progress.all.max(1) as i64)) as i32;
            ui.canvas.rounded(&Rect::sized(track.left, track.top, part.clamp(6, track.width()), 6), 3, ui.fill);
            return ui.button(button, "Abbrechen", Act::Stop, false);
        }
        let card = Rect::new(area.left, area.top, area.right, button.top - 10);
        ui.card(&card, 12);
        let (first, second) = (Rect::sized(card.left, card.top + 8, card.width(), 24), Rect::sized(card.left, card.top + 32, card.width(), 24));
        let (left, wide) = (card.left + 14, card.width() - 28);
        if let Some((text, wrong)) = &self.note {
            let color = if *wrong { tone(DANGER) } else { tone(INK) };
            if self.saved.is_some() && !wrong {
                ui.within(&BOLD, 14, left, &Rect::new(card.left, card.top, card.right, card.bottom), wide - 110, text, color);
                let place = Rect::new(card.right - 112, card.top + 14, card.right - 12, card.bottom - 14);
                let place = ui.key(place, 9, Act::Folder, if is_dark() { mix(tone(ELEVATED), tone(INK), 24) } else { tone(SURFACE) });
                ui.middle(&BOLD, 13, &place, "Anzeigen", tone(INK));
            } else {
                for (line, place) in wrap(&NORMAL, 13, wide, text).iter().zip([first, second]) {
                    ui.within(&NORMAL, 13, left, &place, wide, line, color);
                }
            }
        } else if let Some(item) = self.items.get(self.at) {
            match self.plan_of(item) {
                Some(plan) => {
                    if plan.size == item.size {
                        let end = left + BOLD.width(&sides(item.size), 14) + 10;
                        ui.line(&BOLD, 14, left, &first, &sides(item.size), tone(INK));
                        ui.line(&NORMAL, 13, end, &first, "bleibt so groß", tone(MUTED));
                    }
                    let from = left + NORMAL.width(&sides(item.size), 14) + 4;
                    if plan.size != item.size {
                        ui.line(&NORMAL, 14, left, &first, &sides(item.size), tone(MUTED));
                        ui.sign(sign::FORWARD, &Rect::sized(from, first.top, 18, first.height()), 14, tone(MUTED));
                        ui.line(&BOLD, 14, from + 22, &first, &sides(plan.size), tone(INK));
                    }
                    let old: u64 = self.items.iter().map(|item| item.bytes).sum();
                    let from = left + NORMAL.width(&bytes(old), 13) + 4;
                    ui.line(&NORMAL, 13, left, &second, &bytes(old), tone(MUTED));
                    ui.sign(sign::FORWARD, &Rect::sized(from, second.top, 18, second.height()), 14, tone(MUTED));
                    let text = self.weight().map_or("…".to_string(), |(_, new, about)| if about { format!("etwa {}", bytes(new)) } else { bytes(new) });
                    ui.line(&BOLD, 13, from + 22, &second, &text, tone(INK));
                }
                None => {
                    let text = if self.grow { "Dafür ist das Bild zu groß. Mehr als 16384 Punkte je Seite gehen nicht." } else { "Trag Breite oder Höhe ein." };
                    for (line, place) in wrap(&NORMAL, 13, wide, text).iter().zip([first, second]) {
                        ui.line(&NORMAL, 13, left, &place, line, tone(MUTED));
                    }
                }
            }
        } else {
            ui.middle(&NORMAL, 13, &card, "Noch kein Bild", tone(MUTED));
        }
        if self.can_save() {
            let label = if self.items.len() == 1 { "Speichern".to_string() } else { format!("{} Bilder speichern", self.items.len()) };
            ui.button(button, &label, Act::Save, true);
        } else {
            ui.canvas.rounded(&button, 9, tone(HAIRLINE));
            ui.middle(&BOLD, 13, &button, "Speichern", tone(FAINT));
        }
    }
}
