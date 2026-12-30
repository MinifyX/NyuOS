// SPDX-License-Identifier: GPL-2.0-or-later
//! Eine Seite beschreibt sich von oben nach unten. Mit `dc` 0 kommt dabei nur heraus, wo was liegt, sonst wird es auch gezeichnet.
//! So können Bild und Klickflächen nie auseinanderlaufen.
use crate::{Action, App, TINT};
use alloc::vec::Vec;
use core::sync::atomic::Ordering::Relaxed;
use grafik::{mix, stroke, Path, theme::*, Canvas, Rect, Scale, Surface};
use gui::*;
use nt::window::{INFO_WORDS, TINTED};

nt::calls!(#[link(name = "ntdll", kind = "raw-dylib")]);

#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn DrawIconEx(dc: u64, x: i32, y: i32, icon: u64, width: i32, height: i32, step: u32, brush: u64, flags: u32) -> i32;
}

pub const SIDE: i32 = 232;
/// Schmaler steht entweder die Liste der Bereiche da oder einer davon.
pub const NARROW: i32 = 640;
pub const EDGE: i32 = 28;
pub const HEAD: i32 = 74;
pub const GAP: i32 = 16;
/// Höhe einer Zeile mit einer und mit zwei Zeilen Text
pub const ROW: i32 = 44;
pub const TALL: i32 = 60;
pub const LEFT: u32 = 0x24; // senkrecht in der Mitte, eine Zeile
pub const CENTER: u32 = LEFT | 1;
pub const RIGHT: u32 = LEFT | 2;
#[allow(unused_imports)] // Nur im Systemmonitor
pub use grafik::theme::{CAUTION as WARNING, CAUTION_BACK as WARNING_BACK};

#[derive(Clone, Copy)]
pub enum Font {
    Normal,
    Section,
    Number,
    Title,
    #[allow(dead_code)] // Kleine Schriften für Kacheln, nur in „Speicherplatz“
    Label,
    #[allow(dead_code)]
    Small,
    #[allow(dead_code)] // Feste Breite, nur im Admin Center
    Mono,
}

pub fn screen() -> [u32; INFO_WORDS] {
    let mut info = [0; INFO_WORDS];
    unsafe { NtUserGetDesktopInfo(&mut info) };
    info
}
pub fn tint() -> Option<u32> {
    let tint = TINT.load(Relaxed);
    (tint & TINTED != 0).then_some(tint & 0xff_ffff)
}
/// Farbe aus dem Design. Flächen nehmen etwas von der Farbe des Benutzers an.
pub fn washed(rgb: u32) -> u32 {
    grafik::washed(rgb, tint())
}
pub fn color(rgb: u32) -> u32 {
    gui::color(washed(rgb))
}

pub struct Ui<'a> {
    pub app: &'a App,
    dc: u64,
    pub client: Rect,
    pub left: i32,
    pub right: i32,
    pub y: i32,
    pub items: Vec<(Rect, Action)>,
    /// Platz des Suchfelds dieser Seite
    pub field: Option<Rect>,
    /// Wo sich eine Tabelle für sich bewegt, und wie hoch ihr Inhalt ist
    pub table: Option<(Rect, i32)>,
    clip: Option<Rect>,
}
impl<'a> Ui<'a> {
    pub fn new(app: &'a App, dc: u64, client: Rect) -> Self {
        Ui { app, dc, client, left: 0, right: client.right, y: 0, items: Vec::new(), field: None, table: None, clip: None }
    }
    pub fn width(&self) -> i32 {
        self.right - self.left
    }
    pub fn draws(&self, area: &Rect) -> bool {
        self.dc != 0 && area.bottom > 0 && area.top < self.client.bottom && self.clip.is_none_or(|clip| !clip.meet(area).is_empty())
    }
    /// Alles Weitere bleibt in dieser Fläche, bis `None` kommt.
    pub fn clip(&mut self, area: Option<Rect>) {
        if self.dc != 0 {
            unsafe {
                match area {
                    Some(area) => {
                        SaveDC(self.dc);
                        IntersectClipRect(self.dc, area.left, area.top, area.right, area.bottom);
                    }
                    None => drop(RestoreDC(self.dc, -1)),
                }
            }
        }
        self.clip = area;
    }
    pub fn item(&mut self, area: Rect, action: Action) {
        let area = self.clip.map_or(area, |clip| clip.meet(&area));
        if !area.is_empty() {
            self.items.push((area, action));
        }
    }
    pub fn hot(&self, action: Action) -> bool {
        self.app.hot == Some(action)
    }
    pub fn focused(&self, action: Action) -> bool {
        self.app.keys && self.app.focus == action
    }

    pub fn font(&self, font: Font) -> u64 {
        match font {
            Font::Normal => unsafe { GetStockObject(17) },
            other => self.app.fonts[other as usize - 1],
        }
    }
    pub fn measure(&self, font: Font, text: &str) -> i32 {
        unsafe { gui::measure(self.font(font), &text.encode_utf16().collect::<Vec<_>>())[0] }
    }
    pub fn write(&self, font: Font, area: Rect, ink: u32, text: &str, format: u32) {
        if !self.draws(&area) {
            return;
        }
        let text: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            SelectObject(self.dc, self.font(font));
            SetTextColor(self.dc, color(ink));
            // DT_NOPREFIX, DT_END_ELLIPSIS
            DrawTextW(self.dc, text.as_ptr(), text.len() as i32, &mut { area }, format | 0x8800);
        }
    }
    pub fn text(&self, area: Rect, ink: u32, text: &str) {
        self.write(Font::Normal, area, ink, text, LEFT);
    }
    /// Mehrere Zeilen, umbrochen am Rand
    /// Bricht an Leerzeichen um.
    pub fn wrapped(&mut self, text: &str, width: i32) -> Vec<alloc::string::String> {
        let mut lines: Vec<alloc::string::String> = Vec::new();
        for word in text.split(' ') {
            let longer = lines.last().map(|line| alloc::format!("{line} {word}"));
            match longer.filter(|line| self.measure(Font::Normal, line) <= width) {
                Some(line) => *lines.last_mut().unwrap() = line,
                None => lines.push(word.into()),
            }
        }
        lines
    }
    pub fn paragraph(&mut self, text: &str) {
        let width = self.width();
        for line in self.wrapped(text, width) {
            self.text(Rect::sized(self.left, self.y, width + 8, 21), MUTED, &line);
            self.y += 21;
        }
        self.y += 13;
    }
    pub fn fill(&self, area: Rect, rgb: u32) {
        if self.draws(&area) {
            unsafe { fill(self.dc, &area, color(rgb)) };
        }
    }
    pub fn round(&self, area: &Rect, radius: i32, back: u32, border: u32) {
        if self.draws(area) {
            unsafe { round(self.dc, area, radius, color(back), color(border)) };
        }
    }
    #[allow(dead_code)] // Der Systemmonitor zeigt Kurven.
    pub fn pill(&self, area: &Rect, rgb: u32) {
        if self.draws(area) {
            unsafe { pill(self.dc, area, color(rgb)) };
        }
    }
    /// Balken, ganz voll ist er bei `all`.
    #[allow(dead_code)]
    pub fn bar(&self, area: &Rect, now: u64, all: u64, rgb: u32) {
        if self.draws(area) {
            unsafe { bar(self.dc, area, color(BORDER), &[(now.min(all), color(rgb))], all) };
        }
    }
    /// Balken aus mehreren Abschnitten mit ihrer Farbe
    #[allow(dead_code)]
    pub fn parts(&self, area: &Rect, parts: &[(u64, u32)], all: u64) {
        if self.draws(area) {
            let parts: Vec<(u64, u32)> = parts.iter().map(|part| (part.0, color(part.1))).collect();
            unsafe { bar(self.dc, area, color(HAIRLINE), &parts, all) };
        }
    }
    pub fn card(&self, area: &Rect) {
        self.lift(area, CARD_RADIUS, SURFACE, Height::Card);
    }
    /// Schwebende Fläche mit Schatten statt Rahmen
    pub fn lift(&self, area: &Rect, radius: i32, rgb: u32, height: Height) {
        if self.draws(&area.grown(height.reach())) {
            unsafe { float(self.dc, area, radius, washed(rgb), height) };
        }
    }
    /// Knopf oder Karte zum Anklicken: unter der Maus etwas dunkler, mit der Tastatur gewählt ein Rahmen
    pub fn raised(&self, area: &Rect, radius: i32, action: Action, height: Height) {
        let back = gui::back(self.hot(action), height);
        self.lift(area, radius, back, height);
        if self.focused(action) {
            self.round(area, radius, back, CONTROL);
        }
    }
    /// Derselbe Knopf, solange es für ihn nichts zu tun gibt
    #[allow(dead_code)]
    pub fn resting(&self, area: &Rect, text: &str) {
        self.round(area, BUTTON_RADIUS, ELEVATED, ELEVATED);
        self.write(Font::Normal, *area, FAINT, text, CENTER);
    }
    /// Alles bis `end_sheet` liegt auf der Inhaltsfläche neben der Seitenleiste, siehe `gui::sheet`.
    #[allow(dead_code)] // Nur Programme mit Seitenleiste
    pub fn sheet(&self, left: i32) {
        if self.dc != 0 {
            unsafe { sheet(self.dc, &self.client, left, [washed(FRAME), washed(CANVAS)]) };
        }
    }
    /// Das große Symbol links neben dem Titel mit seinem Schein
    #[allow(dead_code)]
    pub fn mark(&self, x: i32, y: i32, color: u32, lines: &[&[(i32, i32)]]) {
        if self.dc != 0 {
            unsafe { shine(self.dc, (x + MARK / 2, y + MARK / 2), washed(CANVAS), tint().map_or(color, grafik::readable)) };
        }
        self.sign_in(&Rect::sized(x, y, MARK, MARK), color, lines);
    }
    #[allow(dead_code)]
    pub fn end_sheet(&self, left: i32) {
        if self.dc != 0 {
            unsafe { end_sheet(self.dc, &self.client, left, washed(FRAME)) };
        }
    }
    /// Zeile einer Seitenleiste: Die gewählte liegt als helle Karte da. Zurück kommt die Farbe unter ihrem Zeichen.
    #[allow(dead_code)]
    pub fn place(&self, area: &Rect, action: Action, here: bool) -> u32 {
        let (hot, focus) = (self.hot(action), self.focused(action));
        let back = if here { SURFACE } else if hot || focus { CANVAS } else { FRAME };
        if here {
            self.lift(area, BUTTON_RADIUS, SURFACE, Height::Button);
        }
        if focus || hot && !here {
            self.round(area, BUTTON_RADIUS, back, if focus { CONTROL } else { back });
        }
        back
    }
    /// Runde Ecken über etwas, das darunter bis an den Rand reicht: außen die Farbe daneben, auf der Kante der Rand
    #[allow(dead_code)]
    pub fn corners(&self, area: &Rect, radius: i32, outside: u32, border: u32) {
        if !self.draws(area) {
            return;
        }
        let side = Scale::new(unsafe { NyuPercent(self.dc) }).size(radius);
        // Abstand zum Mittelpunkt des Bogens in 1/256 Punkt, ganz außen deckt die Farbe, einen Punkt breit der Rand.
        let (outside, border, end, line) = (washed(outside), washed(border), side * 256, side * 256 / radius);
        let cover = |x: i32, y: i32| {
            let far = |at: i32| i64::from(end - at * 256 - 128);
            let distance = (far(x) * far(x) + far(y) * far(y)).isqrt() as i32;
            let part = |from: i32| (distance - from + 128).clamp(0, 256) as u32;
            let (all, out) = (part(end - line), part(end));
            if all == 0 { 0 } else { (all * 255 / 256) << 24 | mix(border, outside, out * 255 / all.max(1)) & 0xff_ffff }
        };
        for corner in 0..4 {
            let (right, below) = (corner & 1 != 0, corner & 2 != 0);
            let pixels: Vec<u32> = (0..side * side).map(|at| {
                let (x, y) = (at % side, at / side);
                cover(if right { side - 1 - x } else { x }, if below { side - 1 - y } else { y })
            }).collect();
            let place = Rect::sized(if right { area.right - radius } else { area.left }, if below { area.bottom - radius } else { area.top }, radius, radius);
            unsafe { NyuDrawPixels(self.dc, &place, pixels.as_ptr(), side, side) };
        }
    }
    /// Trennlinie zwischen zwei Zeilen einer Karte
    pub fn line(&self, y: i32) {
        self.fill(Rect::new(self.left + 1, y, self.right - 1, y + 1), HAIRLINE);
    }
    pub fn section(&mut self, name: &str) {
        self.y += 22;
        self.write(Font::Section, Rect::sized(self.left, self.y, self.width(), 24), INK, name, LEFT);
        self.y += 32;
    }
    pub fn button(&mut self, area: Rect, action: Action, text: &str, ink: u32) {
        self.item(area, action);
        self.raised(&area, BUTTON_RADIUS, action, Height::Button);
        self.write(Font::Normal, area, ink, text, CENTER);
    }
    /// Breite eines Knopfs mit diesem Text
    pub fn button_width(&self, text: &str) -> i32 {
        self.measure(Font::Normal, text) + 28
    }
    /// Knöpfe nebeneinander, der letzte endet bei `right`. Zurück kommt, wo der erste anfängt.
    pub fn buttons(&mut self, right: i32, top: i32, all: &[(&str, Action, bool)]) -> i32 {
        let mut at = right;
        let places: Vec<Rect> = all.iter().rev().map(|(text, ..)| {
            let width = self.button_width(text);
            at -= width + 8;
            Rect::sized(at + 8, top, width, 32)
        }).collect();
        for (area, &(text, action, danger)) in places.into_iter().rev().zip(all) {
            self.button(area, action, text, if danger { DANGER } else { INK });
        }
        at + 8
    }
    /// Unauffälliger Text zum Anklicken
    pub fn link(&mut self, x: i32, y: i32, action: Action, text: &str) -> i32 {
        let area = Rect::sized(x, y, self.measure(Font::Normal, text) + 2, 28);
        self.item(area, action);
        if self.focused(action) {
            self.round(&Rect { left: area.left - 6, right: area.right + 6, ..area }, 6, SURFACE, CONTROL);
        }
        self.text(area, if self.hot(action) { INK } else { MUTED }, text);
        area.right
    }
    pub fn switch(&mut self, area: Rect, action: Action, on: bool) {
        let place = Rect::sized(area.right - GAP - 44, (area.top + area.bottom) / 2 - 12, 44, 24);
        self.item(place, action);
        if self.focused(action) {
            self.round(&place.grown(3), 15, SURFACE, INK);
        }
        if self.draws(&place) {
            unsafe { gui::toggle(self.dc, &place, on, gui::color(tint().map_or(ON, grafik::readable)), color(CONTROL), color(SURFACE)) };
        }
    }
    #[allow(dead_code)]
    pub fn segments_width(&self, all: &[&str]) -> i32 {
        all.iter().map(|text| self.measure(Font::Normal, text) + 24).sum::<i32>() + 6
    }
    /// Auswahl aus mehreren nebeneinander, endet bei `right`
    pub fn segments(&mut self, right: i32, top: i32, all: &[(&str, Action, bool)]) -> i32 {
        let widths: Vec<i32> = all.iter().map(|one| self.measure(Font::Normal, one.0) + 24).collect();
        let whole = Rect::new(right - widths.iter().sum::<i32>() - 6, top, right, top + 34);
        self.round(&whole, 9, ELEVATED, ELEVATED);
        let mut x = whole.left + 3;
        for (&(text, action, on), width) in all.iter().zip(widths) {
            let area = Rect::sized(x, top + 3, width, 28);
            x += width;
            self.item(area, action);
            if self.focused(action) {
                self.round(&area.grown(2), 8, ELEVATED, INK);
            }
            if on {
                self.round(&area, 6, ACCENT, ACCENT);
            }
            self.write(Font::Normal, area, if on { ON_ACCENT } else { INK }, text, CENTER);
        }
        whole.left
    }
    /// Name und Erklärung einer Zeile bis `right`
    pub fn label(&self, area: &Rect, left: i32, right: i32, name: &str, about: &str) {
        let text = Rect { left, right, ..*area };
        if about.is_empty() {
            return self.text(text, INK, name);
        }
        let top = (area.top + area.bottom) / 2 - 20;
        self.text(Rect { top, bottom: top + 21, ..text }, INK, name);
        self.text(Rect { top: top + 20, bottom: top + 41, ..text }, MUTED, about);
    }
    /// Symbol eines Programms, ohne eigenes das Zeichen von NyuOS
    pub fn icon(&self, icon: u64, x: i32, y: i32, size: i32) {
        if !self.draws(&Rect::sized(x, y, size, size)) {
            return;
        }
        if icon != 0 {
            unsafe { DrawIconEx(self.dc, x, y, icon, size, size, 0, 0, 3) };
        } else {
            self.picture(Rect::sized(x, y, size, size), SURFACE, |canvas| grafik::logo(canvas, 0, 0, size, washed(INK)));
        }
    }
    /// Fertige Punkte in 0xRRGGBB, auf diese Fläche gestreckt
    #[allow(dead_code)] // Bilder zeigt nur der Dateimanager.
    pub fn pixels(&self, area: Rect, pixels: &[u32], width: i32, height: i32) {
        if self.draws(&area) && pixels.len() == (width * height) as usize {
            let pixels: Vec<u32> = pixels.iter().map(|&pixel| pixel | 0xff00_0000).collect();
            unsafe { NyuDrawPixels(self.dc, &area, pixels.as_ptr(), width, height) };
        }
    }
    /// Selbst gezeichnetes Bild auf einer Fläche dieser Farbe
    pub fn picture(&self, area: Rect, back: u32, work: impl FnOnce(&mut Canvas)) {
        if !self.draws(&area) {
            return;
        }
        let Some(mut image) = Surface::scaled(area.width(), area.height(), Scale::new(unsafe { NyuPercent(self.dc) }), washed(back)) else { return };
        work(&mut Canvas::new(&mut image));
        let bounds = image.bounds();
        let pixels: Vec<u32> = (0..bounds.bottom).flat_map(|y| image.read(y)).map(|&pixel| pixel | 0xff00_0000).collect();
        unsafe { NyuDrawPixels(self.dc, &area, pixels.as_ptr(), bounds.right, bounds.bottom) };
    }
    /// Der Haken in einem Kästchen
    #[allow(dead_code)]
    pub fn tick(&self, area: &Rect) {
        if self.draws(area) {
            unsafe { gui::tick(self.dc, area, washed(ON_ACCENT)) };
        }
    }
    /// Weißes Zeichen in einem farbigen Feld, die Striche in Zehnteln von 17 Punkten
    #[allow(dead_code)]
    pub fn sign(&self, x: i32, y: i32, color: u32, lines: &[&[(i32, i32)]]) {
        self.sign_in(&Rect::sized(x, y, 24, 24), color, lines);
    }
    fn sign_in(&self, place: &Rect, color: u32, lines: &[&[(i32, i32)]]) {
        let back = tint().map_or(color, grafik::readable);
        if !self.draws(place) {
            return;
        }
        // Entworfen ist das Feld 24 breit.
        let scale = Scale::new(unsafe { NyuPercent(self.dc) } * place.width() / 24);
        let Some(mut image) = Surface::scaled(24, 24, scale, back) else { return };
        let side = image.bounds().right;
        // Oben etwas heller wie in den Einstellungen
        Canvas::new(&mut image).rows(&Rect::sized(0, 0, 24, 24), |y, _, row| row.fill(mix(back, 0xffffff, (52 - 52 * y / side) as u32)));
        {
            let mut whole = Canvas::new(&mut image);
            let mut canvas = whole.from(4, 4);
            for line in lines {
                for pair in line.windows(2) {
                    let steps = (pair[0].0 - pair[1].0).abs().max((pair[0].1 - pair[1].1).abs()).max(1);
                    for i in 0..=steps {
                        let at = |from: i32, to: i32| (from * (steps - i) + to * i) * 256 / steps / 10;
                        canvas.dot((at(pair[0].0, pair[1].0), at(pair[0].1, pair[1].1)), 215, 0xffffff, 255);
                    }
                }
            }
        }
        let mut pixels: Vec<u32> = (0..side).flat_map(|y| image.read(y).to_vec()).collect();
        grafik::depth::cut(&mut pixels, side, scale.size(7));
        unsafe { NyuDrawPixels(self.dc, place, pixels.as_ptr(), side, side) };
    }
    /// Winkel nach rechts auf einer Fläche dieser Farbe: Hier geht es eine Ebene tiefer.
    #[allow(dead_code)] // Der Dateimanager hat keinen.
    pub fn onward(&self, x: i32, y: i32, back: u32) {
        self.arrow(x, y, back, false);
    }
    /// Winkel nach rechts, oder nach unten für etwas Aufgeklapptes und eine Auswahl
    #[allow(dead_code)]
    pub fn arrow(&self, x: i32, y: i32, back: u32, down: bool) {
        let points = [(6, 3), (11, 8), (6, 13), (6, 13)].map(|(x, y)| if down { (y * 256, x * 256) } else { (x * 256, y * 256) });
        self.picture(Rect::sized(x, y, 16, 16), back, |canvas| stroke(canvas, &points, 180, washed(MUTED), false));
    }
    /// Verlauf mit gefüllter Fläche, in den `room` Werte passen. Sind es noch weniger, bleibt links frei.
    /// Bei `u64::MAX` wurde nicht gemessen, dort reißt die Kurve ab.
    /// `share` ist ein Teil davon und liegt gestrichelt darunter.
    pub fn chart(&self, area: Rect, room: usize, values: &[u64], share: Option<&[u64]>, max: u64, back: u32) {
        self.picture(area, back, |canvas| {
            let (width, height) = (area.width() * 256, (area.height() - 2) * 256);
            for part in 0..3 {
                let y = (area.height() - 1) * part / 2;
                canvas.fill(&Rect::sized(0, y, area.width(), 1), washed(HAIRLINE));
            }
            let points = |values: &[u64], skip: usize| -> Vec<(i32, i32)> {
                let last = room.max(2) as i64 - 1;
                values.iter().enumerate().map(|(i, &value)| {
                    let x = i64::from(width) * (skip + i) as i64 / last;
                    (x as i32, 256 + height - (i64::from(height) * value.min(max) as i64 / max.max(1) as i64) as i32)
                }).collect()
            };
            let mut at = room.saturating_sub(values.len());
            for part in values.split(|&value| value == u64::MAX) {
                let all = points(part, at);
                at += part.len() + 1;
                let (Some(first), Some(last)) = (all.first(), all.last()) else { continue };
                let mut path = Path::default();
                path.polygon([(first.0, height + 512)].into_iter().chain(all.iter().copied()).chain([(last.0, height + 512)]));
                canvas.path(path, mix(washed(back), washed(ACCENT), 31));
                // In einer kleinen Kurve liegen die Punkte dichter.
                stroke(canvas, &all, if area.height() < 100 { 160 } else { 230 }, washed(ACCENT), false);
            }
            if let Some(share) = share {
                stroke(canvas, &points(share, room.saturating_sub(share.len())), 170, washed(CONTROL), true);
            }
        });
    }
}
