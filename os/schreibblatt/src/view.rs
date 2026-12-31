// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeichnet das ganze Fenster und merkt sich dabei, wo man klicken kann.
use crate::{card, field::Field, page::{Op, LINK}, sheet::{self, chip_width, flow, Places, BAR, FIELD, FIELD_ROW, STATUS, TOOLS}, state::{Act, Focus, Menu, Question, State, Which}};
use alloc::{format, string::String, vec::Vec};
use grafik::{is_dark, mix, plate::{plate, Shadow, Tint}, readable, glowing, sign::{self, drawn, Stroke}, tabs::Button, theme::*, tone, Canvas, Color, Font, Rect, Scale, Surface, TextCache, BOLD, CONSOLE, NORMAL};
use schreibwerk::colors::{self, Ink, Language};

const UNDO: &[Stroke] = &[Stroke::Line(&[(72, 42), (40, 74), (72, 106)]), Stroke::Line(&[(40, 74), (122, 74)]), Stroke::Arc((122, 109), 35, 0, 180), Stroke::Line(&[(122, 144), (84, 144)])];
const REDO: &[Stroke] = &[Stroke::Line(&[(128, 42), (160, 74), (128, 106)]), Stroke::Line(&[(160, 74), (78, 74)]), Stroke::Arc((78, 109), 35, 180, 180), Stroke::Line(&[(78, 144), (116, 144)])];
const BOOK: &[Stroke] = &[Stroke::Line(&[(100, 60), (84, 46), (28, 46), (28, 146), (84, 146), (100, 160), (116, 146), (172, 146), (172, 46), (116, 46), (100, 60)]), Stroke::Line(&[(100, 60), (100, 160)])];
const SHEET: &[Stroke] = &[Stroke::Line(&[(112, 34), (56, 34), (56, 166), (144, 166), (144, 66), (112, 34)]), Stroke::Line(&[(78, 92), (122, 92)]), Stroke::Line(&[(78, 114), (122, 114)]), Stroke::Line(&[(78, 136), (106, 136)])];
const PICTURE: &[Stroke] = &[Stroke::Line(&[(34, 48), (166, 48), (166, 152), (34, 152), (34, 48)]), Stroke::Line(&[(34, 136), (76, 94), (112, 130), (132, 110), (166, 142)]), Stroke::Dot((124, 80), 11)];
pub const CROSS: &[Stroke] = &[Stroke::Line(&[(58, 58), (142, 142)]), Stroke::Line(&[(142, 58), (58, 142)])];

/// Dicke der Striche in den Zeichen
const THIN: i32 = 16;

pub struct Ui<'a, 'b> {
    pub canvas: &'a mut Canvas<'b>,
    pub cache: &'a mut TextCache,
    pub hits: Vec<(Rect, Act)>,
    pub hot: Option<Act>,
    pub down: Option<Act>,
    /// Gefüllte Knöpfe, darauf ist Schrift immer weiß
    pub fill: Color,
    /// Dieselbe Farbe als Schrift auf der Fläche
    pub link: Color,
    /// Die Fläche unter dem Text
    pub sheet: Color,
}
impl Ui<'_, '_> {
    pub fn hit(&mut self, area: Rect, act: Act) {
        self.hits.push((area, act));
    }
    pub fn text(&mut self, font: &'static Font, size: i32, x: i32, y: i32, text: &str, color: Color) -> i32 {
        self.canvas.text(self.cache, font, size, x, y, text, color)
    }
    /// Text in der Mitte zwischen `top` und `bottom`
    pub fn line(&mut self, font: &'static Font, size: i32, x: i32, area: &Rect, text: &str, color: Color) -> i32 {
        self.text(font, size, x, area.top + (area.height() - font.line(size)) / 2, text, color)
    }
    pub fn within(&mut self, font: &'static Font, size: i32, x: i32, area: &Rect, width: i32, text: &str, color: Color) {
        self.canvas.text_within(self.cache, font, size, x, area.top + (area.height() - font.line(size)) / 2, width, text, color);
    }
    pub fn plate(&mut self, area: &Rect, radius: i32, fill: Tint, edge: Tint, shadow: Option<Shadow>) {
        plate(self.canvas, area, radius, fill, edge, shadow);
    }
    /// Eine Karte, die über allem anderen liegt
    pub fn raised(&mut self, area: &Rect, radius: i32) {
        self.plate(area, radius, (tone(SURFACE), 255), (tone(if is_dark() { BORDER } else { HAIRLINE }), 255), Some(Shadow { color: 0x1b1a1f, alpha: if is_dark() { 150 } else { 60 }, blur: 26, down: 10 }));
    }
    /// Zeichen in der Mitte von `area`
    pub fn sign(&mut self, strokes: &[Stroke], area: &Rect, size: i32, color: Color) {
        drawn(self.canvas, strokes, area.left + (area.width() - size) / 2, area.top + (area.height() - size) / 2, size, color, THIN);
    }
    /// Knopf nur aus einem Zeichen, der erst unter der Maus eine Fläche bekommt
    pub fn tool(&mut self, strokes: &[Stroke], area: Rect, act: Act, on: bool) {
        if on {
            self.hover(&area, 8, act);
            self.hit(area, act);
        }
        self.sign(strokes, &area, 18, tone(if on { INK } else { FAINT }));
    }
    pub fn hover(&mut self, area: &Rect, radius: i32, act: Act) {
        if self.hot == Some(act) {
            let strong = if self.down == Some(act) { 34 } else { 20 };
            self.plate(area, radius, (tone(INK), strong), (0, 0), None);
        }
    }
    /// Knopf mit Tiefe, gefüllt ist er die wichtigste Aktion.
    pub fn button(&mut self, area: Rect, label: &str, act: Act, filled: bool, sign: Option<(&[Stroke], bool)>) {
        let hot = self.hot == Some(act);
        let down = hot && self.down == Some(act);
        let back = if filled { self.fill } else if is_dark() { tone(ELEVATED) } else { tone(SURFACE) };
        let back = if hot { mix(back, if filled { 0xffffff } else { tone(INK) }, if down { 34 } else { 18 }) } else { back };
        let shadow = Shadow { color: if filled { self.fill } else { 0x1b1a1f }, alpha: if filled { 90 } else { 38 }, blur: 8, down: 2 };
        self.plate(&area, 9, (back, 255), if filled { (0, 0) } else { (tone(HAIRLINE), 255) }, Some(shadow).filter(|_| !down));
        let ink = if filled { WHITE } else { tone(INK) };
        let wide = BOLD.width(label, 13) + if sign.is_some() { 24 } else { 0 };
        let mut x = area.left + (area.width() - wide) / 2;
        if let Some((strokes, front)) = sign {
            let left = if front { x - 2 } else { x + wide - 16 };
            self.sign(strokes, &Rect::sized(left, area.top, 16, area.height()), 16, ink);
            x += if front { 24 } else { 0 };
        }
        self.line(&BOLD, 13, x, &area, label, ink);
        self.hit(area, act);
    }
    pub fn check(&mut self, x: i32, y: i32, on: bool) {
        let area = Rect::sized(x, y, 18, 18);
        if on {
            self.canvas.rounded(&area, 5, self.fill);
            self.sign(sign::CHECK, &area, 15, WHITE);
        } else {
            self.canvas.field(&area, 5, tone(CONTROL), tone(SURFACE));
        }
    }
    /// Wörter, die auch schräg oder durchgestrichen sein können
    fn slanted(&mut self, font: &'static Font, size: i32, x: i32, y: i32, text: &str, color: Color) {
        let scale = self.canvas.scale();
        let (big, base) = (scale.size(size), scale.to(y + font.ascent(size)));
        let (mut real, cache) = (self.canvas.real(), &mut *self.cache);
        font.spread(scale, x, text.chars().map(|c| (c, font.advance(c, size))), |c, x| real.mask(&cache.glyph(font, big, true, c).mask, x, base, color));
    }
    /// Ein Feld zum Tippen samt Marken und Schreibstelle
    pub fn field(&mut self, area: Rect, field: &Field, which: Focus, focused: bool, lit: bool, hint: &str) {
        let border = if focused { self.link } else { tone(CONTROL) };
        self.canvas.rounded(&area, 9, border);
        self.canvas.rounded(&area.grown(if focused { -2 } else { -1 }), if focused { 7 } else { 8 }, tone(SURFACE));
        self.hit(area, Act::Field(which));
        let spots = flow(field, area.width());
        let (_, first) = sheet::field_rows(&spots, field.caret);
        let inside = area.grown(-3);
        let marked = field.selected();
        if spots.is_empty() {
            self.line(&NORMAL, 14, area.left + 12, &Rect::sized(0, area.top + 6, 1, FIELD_ROW), hint, tone(MUTED));
        }
        let mut chips = 0;
        for spot in &spots {
            let place = spot.area.moved(area.left, area.top - first * FIELD_ROW);
            let seen = place.top >= inside.top && place.bottom <= inside.bottom + 3;
            let within = marked.start <= spot.at.start && spot.at.end <= marked.end;
            if let Some(chip) = &spot.chip {
                let at = chips;
                chips += 1;
                if !seen {
                    continue;
                }
                let place = Rect::sized(place.left, place.top + 2, chip_width(chip).min(place.width() - 4), FIELD_ROW - 4);
                let act = Act::Chip(which, at);
                let strong = if within { 110 } else if self.hot == Some(act) { 66 } else { 40 };
                self.chip(&place, &chip.label, chip.number, strong);
                self.hit(place, act);
            } else if seen {
                if within && focused {
                    let back = mix(tone(SURFACE), self.fill, if is_dark() { 130 } else { 70 });
                    self.canvas.fill(&Rect::new(place.left, place.top + 2, place.right, place.bottom - 2), back);
                }
                self.line(&CONSOLE, FIELD, place.left, &place, &field.text[spot.at.clone()], tone(INK));
            }
        }
        if focused && lit {
            let (x, row) = sheet::caret(&spots, field.caret);
            self.canvas.fill(&Rect::sized(area.left + x - 1, area.top + 6 + (row - first) * FIELD_ROW + 4, 2, FIELD_ROW - 8), tone(INK));
        }
    }
    pub fn chip(&mut self, area: &Rect, label: &str, number: Option<usize>, strong: u32) {
        self.canvas.rounded(area, 8, mix(tone(SURFACE), self.fill, if is_dark() { strong + 40 } else { strong }));
        let mut x = area.left + 10;
        if let Some(number) = number {
            let badge = Rect::sized(area.left + 7, area.top + (area.height() - 16) / 2, 17, 16);
            self.canvas.rounded(&badge, 5, self.fill);
            let text = format!("{number}");
            self.line(&BOLD, 11, badge.left + (badge.width() - BOLD.width(&text, 11)) / 2, &badge, &text, WHITE);
            x = badge.right + 6;
        }
        self.within(&BOLD, 13, x, area, area.right - 6 - x, label, self.link);
    }
}

pub fn draw(state: &mut State, image: &mut Surface, cache: &mut TextCache) {
    let bounds = image.bounds();
    state.size = (bounds.width(), bounds.height());
    image.set_scale(state.scale);
    state.dark = is_dark();
    state.search();
    let fill = readable(state.tint.unwrap_or(0x2373bd));
    let sheet_color = mix(tone(CANVAS), tone(SURFACE), 150);
    let mut canvas = Canvas::new(image);
    let link = if state.dark { glowing(fill) } else { fill };
    let mut ui = Ui { canvas: &mut canvas, cache, hits: Vec::new(), hot: state.hot, down: state.down, fill, link, sheet: sheet_color };
    let places = sheet::places(state);
    let (light, frame) = (mix(tone(FRAME), tone(SURFACE), if state.dark { 0 } else { 170 }), tone(FRAME));
    let high = state.size.1.max(1);
    ui.canvas.rows(&Rect::sized(0, 0, places.width + 1, places.height + 1), |y, _, row| row.fill(mix(light, frame, (y * 255 / high).clamp(0, 255) as u32)));
    title(&mut ui, state, &places);
    ui.plate(&places.sheet, 14, (sheet_color, 255), (0, 0), Some(Shadow { color: 0x1b1a1f, alpha: if state.dark { 70 } else { 26 }, blur: 8, down: 1 }));
    tools(&mut ui, state, &places);
    text(&mut ui, state, &places);
    if let Some(area) = places.page {
        page(&mut ui, state, area);
    }
    status(&mut ui, state, &places);
    if let Some(area) = places.card {
        card::draw(&mut ui, state, area);
    }
    if let Some(menu) = &state.menu {
        list(&mut ui, menu, &places);
    }
    if let Some(question) = &state.question {
        asked(&mut ui, question, &places, state.focus == Focus::Ask, state.is_lit());
    }
    state.hits = ui.hits;
}

/// Abstand zwischen zwei Tabs
pub const GAP: i32 = 3;
/// Anfang und Breite jedes Tabs, und wo Platz für sie ist
pub fn strip(state: &State) -> (Vec<(i32, i32)>, Rect) {
    let natural: Vec<i32> = state.tabs.iter().map(|tab| BOLD.width(&tab.name, 13) + 50).collect();
    let (left, room) = (49, sheet::places(state).width - 114 - 40 - 49);
    let sum = |most: i32| natural.iter().map(|wide| wide.clamp(&64, &most) + GAP).sum::<i32>();
    // Wird es eng, geben zuerst die breitesten Tabs Platz ab.
    let most = (64..=320).rev().find(|most| sum(*most) <= room).unwrap_or(64);
    let widths: Vec<i32> = natural.iter().map(|wide| *wide.clamp(&64, &most)).collect();
    let start: i32 = widths[..state.active].iter().map(|wide| wide + GAP).sum();
    let mut x = left - (start + widths[state.active] - room).max(0);
    let places = widths.into_iter().map(|wide| {
        x += wide + GAP;
        (x - wide - GAP, wide)
    }).collect();
    (places, Rect::new(left - 4, 0, left + room.max(0), BAR))
}
/// So hängt ein herausgezogener Tab am Zeiger. Jeder Punkt ist mit seiner Deckkraft malgenommen, dazu Breite, Höhe und die Ecke ab dem Zeiger.
pub fn loose(state: &State, title: &str, scale: Scale, cache: &mut TextCache) -> Option<(Vec<u32>, (i32, i32), (i32, i32))> {
    const ROOM: i32 = 20;
    let place = Rect::sized(ROOM, ROOM, 236, 52);
    let mut draw = |back: u32| {
        let mut image = Surface::scaled(place.right + ROOM, place.bottom + ROOM, scale, back)?;
        let mut canvas = Canvas::new(&mut image);
        let fill = readable(state.tint.unwrap_or(0x2373bd));
        let mut ui = Ui { canvas: &mut canvas, cache, hits: Vec::new(), hot: None, down: None, fill, link: fill, sheet: tone(SURFACE) };
        ui.plate(&place, 12, (tone(SURFACE), 255), (tone(BORDER), 255), Some(Shadow { color: 0x1b1a1f, alpha: 90, blur: 14, down: 5 }));
        let icon = Rect::sized(place.left + 12, place.top + 11, 30, 30);
        ui.plate(&icon, 8, (0x2f8fe0, 255), (0x1f78c4, 255), None);
        ui.sign(SHEET, &icon, 22, WHITE);
        for (font, text, top, color) in [(&BOLD, title, 9, INK), (&NORMAL, "Neues Fenster", 27, MUTED)] {
            ui.within(font, 13, place.left + 53, &Rect::sized(place.left + 53, place.top + top, place.width() - 66, 17), place.width() - 66, text, tone(color));
        }
        Some(image)
    };
    // Vor Schwarz steht jede Farbe schon mit ihrer Deckkraft malgenommen da, und wie viel vor Weiß heller ist, scheint durch.
    let (dark, light) = (draw(0)?, draw(0xff_ffff)?);
    let size = (dark.bounds().right, dark.bounds().bottom);
    let mut all = Vec::with_capacity(size.0 as usize * size.1 as usize);
    for y in 0..size.1 {
        all.extend(dark.read(y).iter().zip(light.read(y)).map(|(dark, light)| dark & 0xff_ffff | (255 - (light & 255).saturating_sub(dark & 255)) << 24));
    }
    Some((all, size, (-ROOM - 24, -ROOM - 18)))
}

fn title(ui: &mut Ui, state: &State, places: &Places) {
    let icon = Rect::sized(15, 11, 24, 24);
    ui.plate(&icon, 7, (0x2f8fe0, 255), (0x1f78c4, 255), Some(Shadow { color: 0x2f8fe0, alpha: 80, blur: 6, down: 2 }));
    ui.sign(SHEET, &icon, 18, WHITE);
    for (at, (button, act)) in [(Button::Close, Act::Close), (Button::Maximize, Act::Maximize), (Button::Minimize, Act::Minimize)].into_iter().enumerate() {
        let area = Rect::sized(places.width - 32 - 31 * at as i32 - 15, 8, 30, 30);
        ui.hover(&area, 8, act);
        button.draw(ui.canvas, state.maximized, &area, button.color(state.front || ui.hot == Some(act)));
        ui.hit(area, act);
    }
    let (tabs, view) = strip(state);
    // Der vordere kommt zuletzt, beim Ziehen liegt er über den anderen.
    let order = (0..tabs.len()).filter(|&at| at != state.active).chain([state.active]);
    for at in order.filter(|&at| !state.shift.is_out(at)) {
        let (tab, (left, width)) = (&state.tabs[at], tabs[at]);
        if left < view.left || left + width > view.right + 2 {
            continue;
        }
        let area = Rect::sized(state.shift.left(at, left), 7, width, 32);
        let (active, act, close) = (at == state.active, Act::Tab(at), Act::CloseTab(at));
        if active {
            let back = if state.dark { tone(ELEVATED) } else { tone(SURFACE) };
            ui.plate(&area, 10, (back, 255), (0, 0), Some(Shadow { color: 0x1b1a1f, alpha: 40, blur: 8, down: 2 }));
        } else {
            ui.hover(&area, 10, act);
        }
        ui.hit(area, act);
        let font = if active { &BOLD } else { &NORMAL };
        ui.within(font, 13, area.left + 12, &area, area.width() - 40, &tab.name, tone(if active { INK } else { MUTED }));
        let cross = Rect::sized(area.right - 27, area.top + 6, 20, 20);
        // Ungespeichert steht dort ein Punkt, bis man darauf zeigt.
        if tab.doc.is_changed() && !matches!(ui.hot, Some(hot) if hot == close || hot == act && active) {
            ui.canvas.dot(((cross.left + 10) * 256, (cross.top + 10) * 256), 4 * 256, ui.link, 255);
        } else {
            ui.hover(&cross, 6, close);
            ui.sign(CROSS, &cross, 14, tone(MUTED));
        }
        ui.hit(cross, close);
    }
    // Das Plus steht hinter dem letzten Tab und geht mit ihm mit, nur nicht mit einem gezogenen.
    let (last, held) = (tabs.len() - 1, state.shift.held());
    let at = if held == Some(last) && state.shift.pulled() && last > 0 { last - 1 } else { last };
    let x = if held == Some(at) { tabs[at].0 } else { state.shift.left(at, tabs[at].0) } + tabs[at].1 + GAP;
    ui.tool(sign::PLUS, Rect::sized((x + 2).min(view.right + 4), 8, 30, 30), Act::New, true);
}

fn tools(ui: &mut Ui, state: &State, places: &Places) {
    let area = Rect::sized(places.sheet.left, places.sheet.top + 9, places.sheet.width(), 34);
    let mut x = area.left + 10;
    for (label, which) in [("Datei", Which::File), ("Bearbeiten", Which::Edit), ("Ansicht", Which::View)] {
        let place = Rect::sized(x, area.top + 1, NORMAL.width(label, 14) + 20, 32);
        let act = Act::Menu(which);
        if state.menu.as_ref().is_some_and(|menu| menu.which == which) {
            ui.plate(&place, 8, (tone(INK), 24), (0, 0), None);
        } else {
            ui.hover(&place, 8, act);
        }
        ui.line(&NORMAL, 14, place.left + 10, &place, label, tone(INK));
        ui.hit(place, act);
        x = place.right;
    }
    let mut right = area.right - 13;
    let mut tool = |ui: &mut Ui, strokes, act, on, gap| {
        let place = Rect::sized(right - 32, area.top + 1, 32, 32);
        ui.tool(strokes, place, act, on);
        right = place.left - gap;
    };
    tool(ui, sign::LENS, Act::Find, true, 0);
    if state.tab().language() == Some(Language::Markdown) {
        // Wird es eng, reicht das Zeichen.
        let wide = if right - 104 - 90 < x { 36 } else { 100 };
        let place = Rect::sized(right - wide - 4, area.top, wide, 34);
        if state.preview {
            let back = tone(if state.dark { ELEVATED } else { SURFACE });
            ui.plate(&place, 9, (back, 255), (tone(HAIRLINE), 255), Some(Shadow { color: 0x1b1a1f, alpha: 38, blur: 8, down: 2 }));
        } else {
            ui.hover(&place, 9, Act::Preview);
        }
        let color = if state.preview { ui.link } else { tone(INK) };
        ui.sign(BOOK, &Rect::sized(place.left + 9, place.top, 18, 34), 17, color);
        if wide == 100 {
            ui.line(&NORMAL, 14, place.left + 35, &place, "Vorschau", color);
        }
        ui.hit(place, Act::Preview);
        right = place.left;
    }
    // Beides steht auch unter „Bearbeiten“, auf ganz schmalen Fenstern nur dort.
    if right - 14 - 70 < x {
        return;
    }
    ui.canvas.fill(&Rect::sized(right - 9, area.top + 8, 1, 18), tone(BORDER));
    right -= 14;
    let mut tool = |ui: &mut Ui, strokes, act, on| {
        ui.tool(strokes, Rect::sized(right - 32, area.top + 1, 32, 32), act, on);
        right -= 38;
    };
    tool(ui, REDO, Act::Redo, state.tab().doc.can_redo());
    tool(ui, UNDO, Act::Undo, state.tab().doc.can_undo());
}

/// Farbe, fett und schräg
fn ink_of(link: Color, ink: Ink) -> (Color, bool, bool) {
    let dark = is_dark();
    match ink {
        Ink::Name => (link, false, false),
        Ink::Title => (link, true, false),
        Ink::Text => (if dark { 0x74d3ae } else { 0x147a57 }, false, false),
        Ink::Number => (if dark { 0xcba6f7 } else { 0x7c44b8 }, false, false),
        Ink::Comment => (tone(MUTED), false, true),
        Ink::Bold => (tone(INK), true, false),
        Ink::Italic => (tone(INK), false, true),
    }
}
fn text(ui: &mut Ui, state: &mut State, places: &Places) {
    let area = Rect::new(places.sheet.left, places.sheet.top + TOOLS, places.sheet.right, places.sheet.bottom - STATUS);
    ui.hit(area, Act::Text);
    let lit = state.is_lit() && state.focus == Focus::Text && state.question.is_none();
    if let Some((track, thumb)) = sheet::bar(state) {
        let hot = matches!(ui.hot, Some(Act::Bar)) || matches!(ui.down, Some(Act::Bar));
        let wide = if hot { 8 } else { 5 };
        ui.canvas.pill(&Rect::new(thumb.right - wide, thumb.top, thumb.right, thumb.bottom), tone(if hot { CONTROL } else { FAINT }));
        ui.hit(track, Act::Bar);
    }
    let scale = ui.canvas.scale();
    let State { tabs, active, find, colors: colored, .. } = state;
    let tab = &mut tabs[*active];
    let language = tab.language().filter(|_| *colored);
    let numbers = tab.has_numbers();
    let (real, cell, high, size) = (places.real, places.cell, places.line, places.size);
    let selection = tab.doc.selection.range();
    let caret = tab.doc.selection.caret;
    let here = tab.doc.rope().line_at(caret);
    let rise = (high - CONSOLE.line(size)) / 2 + CONSOLE.ascent(size);
    let plain = (tone(INK), false, false);
    let marked = mix(ui.sheet, ui.fill, if is_dark() { 130 } else { 70 });
    let (found, chosen) = if is_dark() { (0x5c4a1c, 0x93701d) } else { (0xfbe5a4, 0xffcb4d) };
    let current = find.open.then(|| find.current(&selection)).flatten();
    let clip = Rect::new(real.left - scale.size(2), real.top, real.right + cell, scale.to(area.bottom) - 1);
    let (mut line, mut row) = tab.top;
    let mut y = real.top;
    let mut inks = Vec::new();
    let (mut fresh, last) = (true, tab.doc.rope().lines() - 1);
    while y < clip.bottom {
        let one = tab.line(places.columns, line);
        row = row.min(one.rows() - 1);
        if fresh {
            inks = language.filter(|_| one.text.len() < 1 << 16).map_or(Vec::new(), |language| colors::line(language, tab.open(language, line), &one.text).0);
            fresh = false;
        }
        if numbers && row == 0 {
            let text = format!("{}", line + 1);
            let x = real.left - scale.size(18) - text.len() as i32 * cell;
            let color = tone(if line == here { MUTED } else { FAINT });
            let mut canvas = ui.canvas.real();
            let mut canvas = canvas.clipped(&Rect { left: 0, ..clip });
            text.chars().zip(0..).for_each(|(c, at)| canvas.mask(&ui.cache.glyph(&CONSOLE, size, false, c).mask, x + at * cell, y + rise, color));
        }
        let (from, to) = one.row(row);
        let end = row + 1 == one.rows();
        let mut canvas = ui.canvas.real();
        let mut canvas = canvas.clipped(&clip);
        let place = |at: usize| real.left + (one.column(row, at) as i32 - tab.side as i32) * cell;
        // Was von `range` in dieser Zeile liegt. Ein Umbruch dahinter ist auch zu sehen.
        let span = |range: &core::ops::Range<usize>, tail: i32| {
            let (start, stop) = (range.start.max(one.start + from), range.end.min(one.start + to));
            let over = end && range.start <= one.start + to && range.end > one.start + to;
            (start < stop || over).then(|| Rect::new(place(start.min(one.start + to) - one.start), y, place(stop.max(start) - one.start) + if over { tail } else { 0 }, y + high))
        };
        if let Some(area) = span(&selection, cell / 2).filter(|_| !selection.is_empty()) {
            canvas.fill(&area, marked);
        }
        if find.open {
            let first = find.matches.partition_point(|one_match| one_match.whole().end < one.start + from);
            for (at, one_match) in find.matches.iter().enumerate().skip(first).take_while(|(_, found)| found.whole().start <= one.start + to) {
                if find.replace && find.off.contains(&at) {
                    continue;
                }
                if let Some(area) = span(&one_match.whole(), cell / 2) {
                    let strong = current == Some(at);
                    canvas.rounded(&Rect::new(area.left - 1, y + high / 14, area.right + 1, y + high - high / 14), scale.size(4), if strong { chosen } else { found });
                }
            }
        }
        let mut column = 0;
        let mut next = inks.partition_point(|ink: &(core::ops::Range<usize>, Ink)| ink.0.end <= from);
        for (at, c) in one.text[from..to].char_indices() {
            let at = from + at;
            let wide = crate::rows::cells(c, column);
            let x = real.left + (column as i32 - i32::from(wide == 0) - tab.side as i32) * cell;
            column += wide;
            if x > clip.right {
                break;
            }
            if x < clip.left - cell || c == ' ' || c == '\t' {
                continue;
            }
            while inks.get(next).is_some_and(|ink| ink.0.end <= at) {
                next += 1;
            }
            let (color, bold, slant) = inks.get(next).filter(|one| one.0.start <= at).map_or(plain, |one| ink_of(ui.link, one.1));
            let glyph = ui.cache.glyph(&CONSOLE, size, slant, c);
            canvas.mask(&glyph.mask, x, y + rise, color);
            if bold {
                canvas.mask(&glyph.mask, x + scale.line(1), y + rise, color);
            }
        }
        let inside = caret >= one.start + from && (caret < one.start + to || end && caret == one.start + to);
        if lit && inside {
            canvas.fill(&Rect::sized(place(caret - one.start), y + high / 10, scale.size(2), high - high / 5), tone(INK));
        }
        y += high;
        if !end {
            row += 1;
        } else if line == last {
            break;
        } else {
            (line, row, fresh) = (line + 1, 0, true);
        }
    }
}

fn page(ui: &mut Ui, state: &mut State, area: Rect) {
    ui.plate(&area, 14, (tone(SURFACE), 255), if state.dark { (tone(BORDER), 255) } else { (0, 0) }, Some(Shadow { color: 0x1b1a1f, alpha: 34, blur: 12, down: 3 }));
    ui.hit(area, Act::Page);
    let last = state.last_top().0;
    let State { tabs, active, page, .. } = state;
    let tab = &tabs[*active];
    let rope = tab.doc.rope();
    page.set(tab.version, area.width() - 52, || rope.slice(0..rope.len()));
    let inside = area.grown(-1);
    let room = area.height() - 40;
    let most = (page.height - room).max(0);
    let base = page.top(tab.top.0, last, room);
    page.shift = (base + page.shift).clamp(0, most) - base;
    let (left, top) = (area.left + 26, area.top + 20 - base - page.shift);
    let color = |color: Color, link: Color| if color == LINK { link } else { tone(color) };
    let link_color = ui.link;
    let mut hits = Vec::new();
    let mut whole = ui.canvas.clipped(&inside);
    let mut ui_in = Ui { canvas: &mut whole, cache: ui.cache, hits: Vec::new(), hot: ui.hot, down: ui.down, fill: ui.fill, link: ui.link, sheet: ui.sheet };
    let seen = |y: i32, high: i32| y + high > inside.top && y < inside.bottom;
    for op in &page.ops {
        match op {
            Op::Plate { area, radius, color: fill } => {
                let area = area.moved(left, top);
                if seen(area.top, area.height()) {
                    ui_in.canvas.rounded(&area, *radius, color(*fill, link_color));
                }
            }
            Op::Word { x, y, font, size, text, slant, strike, link, color: ink } => {
                let (x, y) = (x + left, y + top);
                let high = font.line(*size);
                if !seen(y, high) {
                    continue;
                }
                let ink = color(*ink, link_color);
                if *slant { ui_in.slanted(font, *size, x, y, text, ink) } else { _ = ui_in.text(font, *size, x, y, text, ink) }
                let wide = font.width(text, *size);
                if *strike {
                    ui_in.canvas.fill(&Rect::sized(x, y + high * 11 / 20, wide, 1), ink);
                }
                if let Some(link) = link {
                    ui_in.canvas.fill(&Rect::sized(x, y + font.ascent(*size) + 2, wide, 1), ink);
                    hits.push((Rect::sized(x, y, wide, high).meet(&inside), Act::Link(*link)));
                }
            }
            Op::Check { x, y, on, line } => {
                let (x, y) = (x + left, y + top);
                if seen(y, 18) {
                    ui_in.check(x, y, *on);
                    hits.push((Rect::sized(x, y, 18, 18).meet(&inside), Act::Check(*line)));
                }
            }
            Op::Picture { x, y, link } => {
                let place = Rect::sized(x + left, y + top, 18, 18);
                if seen(place.top, 18) {
                    ui_in.sign(PICTURE, &place, 18, link_color);
                    hits.push((place.meet(&inside), Act::Link(*link)));
                }
            }
        }
    }
    ui.hits.extend(hits);
}

fn status(ui: &mut Ui, state: &mut State, places: &Places) {
    let area = Rect::new(places.sheet.left, places.sheet.bottom - STATUS, places.sheet.right, places.sheet.bottom);
    ui.canvas.fill(&Rect { bottom: area.top + 1, ..area }, tone(HAIRLINE));
    let muted = tone(MUTED);
    let zoom = format!("{} %", state.zoom);
    let mut right = area.right - 8;
    let tab = &mut state.tabs[state.active];
    for (label, which) in [(tab.doc.encoding.name(), Which::Charset), (tab.doc.ending().name(), Which::Ending), (zoom.as_str(), Which::Zoom)] {
        let place = Rect::new(right - NORMAL.width(label, 13) - 16, area.top + 5, right, area.bottom - 5);
        ui.hover(&place, 7, Act::Menu(which));
        ui.line(&NORMAL, 13, place.left + 8, &place, label, muted);
        ui.hit(place, Act::Menu(which));
        right = place.left - 2;
    }
    let rope = tab.doc.rope();
    let line = rope.line_at(tab.doc.selection.caret);
    let column = rope.parts(rope.line_start(line)..tab.doc.selection.caret).flat_map(str::chars).filter(|c| !schreibwerk::moves::joins(*c)).count() + 1;
    let marked = tab.doc.selection.range();
    let mut parts = alloc::vec![format!("Zeile {}, Spalte {column}", line + 1)];
    if !marked.is_empty() {
        parts.push(format!("{} markiert", rope.parts(marked).flat_map(str::chars).filter(|c| *c != '\r').count()));
    } else if let Some(words) = tab.words() {
        parts.push(if words == 1 { "1 Wort".into() } else { format!("{words} Wörter") });
    }
    let mut x = area.left + 16;
    for part in &parts {
        if x + NORMAL.width(part, 13) < right {
            x = ui.line(&NORMAL, 13, x, &area, part, muted) + 18;
        }
    }
    if let Some((notice, _)) = &state.notice {
        if x + BOLD.width(notice, 13) < right {
            ui.line(&BOLD, 13, x, &area, notice, ui.link);
        }
    }
}

fn list(ui: &mut Ui, menu: &Menu, places: &Places) {
    let checks = menu.items.iter().any(|item| item.check);
    let left = if checks { 34 } else { 14 };
    let wide = menu.items.iter().map(|item| NORMAL.width(&item.text, 14) + if item.hint.is_empty() { 0 } else { NORMAL.width(&item.hint, 13) + 28 }).max().unwrap_or(0) + left + 26;
    let wide = wide.clamp(150, (places.width - 16).min(520));
    let real = |item: &crate::state::Item, row: i32| if item.act.is_some() { row } else if item.text.is_empty() { 9 } else { 26 };
    let high = |row: i32| menu.items.iter().map(|item| real(item, row)).sum::<i32>() + 12;
    // Lange Menüs rücken zusammen, bis sie ganz ins Fenster passen.
    let below = menu.from.bottom + 4;
    let row = (26..=32).rev().find(|row| high(*row) <= places.height - 8 - below).or((20..=32).rev().find(|row| high(*row) <= places.height - 16)).unwrap_or(20);
    let high = high(row);
    let top = if below + high <= places.height - 8 { below } else if menu.from.top - 4 - high >= 8 { menu.from.top - 4 - high } else { (places.height - 8 - high).max(8) };
    let area = Rect::sized(menu.from.left.min(places.width - 8 - wide).max(8), top, wide, high);
    ui.raised(&area, 12);
    let mut y = area.top + 6;
    for (at, item) in menu.items.iter().enumerate() {
        let place = Rect::sized(area.left + 6, y, wide - 12, real(item, row));
        y = place.bottom;
        if item.act.is_none() {
            if item.text.is_empty() {
                ui.canvas.fill(&Rect::sized(place.left + 8, place.top + 4, place.width() - 16, 1), tone(HAIRLINE));
            } else {
                ui.line(&BOLD, 12, place.left + left - 6, &place, &item.text, tone(MUTED));
            }
            continue;
        }
        if menu.hot == Some(at) && item.on {
            ui.plate(&place, 8, (ui.fill, if is_dark() { 90 } else { 36 }), (0, 0), None);
        }
        let color = tone(if item.on { INK } else { FAINT });
        if item.check {
            ui.sign(sign::CHECK, &Rect::sized(place.left + 6, place.top, 16, place.height()), 16, ui.link);
        }
        let hint = NORMAL.width(&item.hint, 13);
        ui.within(&NORMAL, 14, place.left + left - 6, &place, place.width() - left - if hint > 0 { hint + 16 } else { 4 }, &item.text, color);
        ui.line(&NORMAL, 13, place.right - 10 - hint, &place, &item.hint, tone(if item.on { MUTED } else { FAINT }));
        ui.hit(place, Act::Item(at));
    }
}

/// Bricht Text zwischen Wörtern um.
pub fn wrap(font: &Font, size: i32, width: i32, text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let mut now = String::new();
        for word in line.split_inclusive(' ') {
            if !now.is_empty() && font.width(&now, size) + font.width(word.trim_end(), size) > width {
                out.push(core::mem::take(&mut now));
            }
            // Pfade haben keine Leerzeichen, die werden irgendwo geteilt.
            for c in word.chars() {
                if font.width(&now, size) + font.advance(c, size) > width && c != ' ' {
                    out.push(core::mem::take(&mut now));
                }
                now.push(c);
            }
        }
        out.push(now);
    }
    out
}
fn asked(ui: &mut Ui, question: &Question, places: &Places, focused: bool, lit: bool) {
    let all = Rect::sized(0, 0, places.width + 1, places.height + 1);
    ui.canvas.blend(&all, 0x101018, if is_dark() { 120 } else { 64 });
    ui.hit(all, Act::Shade);
    let wide = 420.min(places.width - 24);
    let (title, text) = (wrap(&BOLD, 18, wide - 48, &question.title), wrap(&NORMAL, 14, wide - 48, &question.text));
    let more = question.more.as_ref().filter(|_| question.open).map_or(Vec::new(), |more| wrap(&CONSOLE, 13, wide - 72, more));
    let high = 24 + 25 * title.len() as i32 + 6 + 21 * text.len() as i32 + if question.field.is_some() { 52 } else { 0 } + if question.more.is_some() { 34 } else { 0 } + if more.is_empty() { 0 } else { 20 * more.len() as i32 + 24 } + 20 + 36 + 22;
    let area = Rect::sized((places.width - wide) / 2, ((places.height - high) * 2 / 5).max(8), wide, high);
    ui.raised(&area, 16);
    ui.hit(area, Act::Card);
    let (x, mut y) = (area.left + 24, area.top + 24);
    for line in &title {
        ui.text(&BOLD, 18, x, y, line, tone(INK));
        y += 25;
    }
    y += 6;
    for line in &text {
        ui.text(&NORMAL, 14, x, y, line, tone(MUTED));
        y += 21;
    }
    if let Some(field) = &question.field {
        ui.field(Rect::sized(x, y + 12, wide - 48, FIELD_ROW + 12), field, Focus::Ask, focused, lit, "");
        y += 52;
    }
    if question.more.is_some() {
        let label = if question.open { "Weniger anzeigen" } else { "Mehr anzeigen" };
        let place = Rect::sized(x, y + 8, NORMAL.width(label, 13) + 22, 24);
        let color = ui.link;
        ui.line(&NORMAL, 13, x, &place, label, color);
        ui.sign(if question.open { sign::UP } else { sign::DOWN }, &Rect::sized(place.right - 16, place.top, 16, 24), 14, color);
        ui.hit(place, Act::More);
        y += 34;
    }
    if !more.is_empty() {
        ui.canvas.rounded(&Rect::sized(x, y + 6, wide - 48, 20 * more.len() as i32 + 16), 9, tone(ELEVATED));
        for (line, at) in more.iter().zip(0..) {
            ui.text(&CONSOLE, 13, x + 12, y + 14 + 20 * at, line, tone(INK));
        }
    }
    let mut right = area.right - 24;
    for (at, label) in question.answers.iter().enumerate() {
        let wide = (BOLD.width(label, 13) + 32).max(76);
        ui.button(Rect::sized(right - wide, area.bottom - 22 - 36, wide, 36), label, Act::Answer(at), at == 0, None);
        right -= wide + 10;
    }
}
