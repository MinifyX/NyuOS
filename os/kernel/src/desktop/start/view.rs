// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeichnet den Startknopf und das Startmenü. Wo was steht, hat `Start::lay` schon ausgerechnet.
use super::*;
use dateiart::Kind;
use grafik::{motion::WHOLE, pane::Inks, sign::sign, Canvas, Color, BOLD};

const FACE: i32 = 28;
const LABEL: i32 = 30;
/// Ohne Glas ist die zweite Schrift dunkler als anderswo, sie ist hier sehr klein.
const SECOND: Color = 0x4b4a52;
const TILE_COLOR: Color = 0xf3f3f6;
const FIELD_EDGE: Color = 0xd1d1d2;

/// Erste und zweite Zeile neben einem Symbol, `right` steht ganz rechts.
struct Line<'a> {
    name: &'a str,
    about: &'a str,
    right: &'a str,
}

impl Desktop {
    pub fn button_into(&self, canvas: &mut Canvas, area: &Rect, at: usize) {
        let inks = self.inks(at, 0);
        if self.start.open && self.dock.here == at || self.is_over(Hit::Start, at) {
            paint::plate(canvas, area, 10, inks.hover);
        }
        let ((x, y), side) = (self.ring_middle(at), self.logo());
        grafik::moving_logo(canvas, x - side / 2, y - side / 2, side, inks.ink, self.start.ring.pose);
    }
    pub fn sparks_into(&self, canvas: &mut Canvas) {
        self.start.ring.sparks_into(canvas, self.ring_middle(self.dock.here));
    }
    pub fn menu_into(&self, canvas: &mut Canvas, cache: &mut TextCache) {
        let area = self.menu_area();
        if self.is_moving(motion::MENU) || area.meet(&canvas.visible().grown(SHADOW)).is_empty() {
            return;
        }
        self.face_shadow(canvas, &area, area, ROUND, WHOLE);
        let inks = self.face_into(canvas, &area, ROUND);
        self.menu_content(canvas, cache, inks);
    }
    /// Womit auf dieser Fläche etwas gefüllt ist, das auffallen soll, und die Schrift darauf. Glas bringt seine Farbe selbst mit.
    pub fn mark_inks(&self, inks: &Inks) -> (Color, Color) {
        if *inks != Inks::MILK && self.tint.is_none() { (inks.ink, inks.on_ink) } else { (grafik::accent(self.tint), grafik::on_accent(self.tint)) }
    }
    pub fn menu_content(&self, canvas: &mut Canvas, cache: &mut TextCache, own: Inks) {
        let (area, start) = (self.list_area(), &self.start);
        let inks = if own == Inks::MILK { Inks { second: SECOND, plate: (TILE_COLOR, 255), edge: (FIELD_EDGE, 255), ..own } } else { own };
        self.sight_into(canvas, cache, &inks);
        self.head_into(canvas, cache, &inks);
        let (content, scrolled) = (self.content_area(), self.scrolled());
        {
            let canvas = &mut canvas.clipped(&content);
            let seen = |top: i32, bottom: i32| bottom > content.top && top < content.bottom;
            for &(text, y) in &start.titles {
                let top = content.top + y - scrolled;
                if seen(top, top + TITLE.1) {
                    canvas.text(cache, &BOLD, TEXT_SIZE, area.left + PAD, top + (TITLE.1 + 1 - BOLD.line(TEXT_SIZE)) / 2, text, inks.ink);
                    if let (sight::WEB, Some((engine, _))) = (text, &start.facts.engine) {
                        let engine = notice::shorten(engine, area.width() / 2, |text| NORMAL.width(text, SMALL_SIZE));
                        let left = area.right - PAD - NORMAL.width(&engine, SMALL_SIZE);
                        canvas.text(cache, &NORMAL, SMALL_SIZE, left, top + (TITLE.1 + 1 - NORMAL.line(SMALL_SIZE)) / 2, &engine, inks.second);
                    }
                }
            }
            if start.is_searching() && start.cells.first().is_none_or(|cell| cell.what == What::Web) && !start.busy {
                canvas.text(cache, &NORMAL, TEXT_SIZE, area.left + PAD, content.top + TITLE.0 - scrolled, "Nichts gefunden", inks.second);
            }
            for (at, cell) in start.cells.iter().enumerate().filter(|(_, cell)| cell.what != What::Back) {
                let place = self.row(at);
                if seen(place.top, place.bottom) {
                    self.part_into(canvas, cache, &inks, cell, &place, start.selected == Some(at));
                }
            }
        }
        let (room, whole) = (content.height(), start.height);
        if whole > room {
            paint::plate(canvas, &Rect::new(area.left + 1, content.bottom, area.right - 1, content.bottom + 1), 0, inks.hair);
            paint::plate(canvas, &Rect::sized(area.right - 6, content.top + scrolled * room / whole, 3, room * room / whole), 1, inks.dot);
        }
        self.feet_into(canvas, cache, &inks, own != Inks::glass(false));
    }
    /// Oben: das Suchfeld, oder in einer Kategorie ihr Name mit dem Pfeil zurück
    fn head_into(&self, canvas: &mut Canvas, cache: &mut TextCache, inks: &Inks) {
        let (field, query) = (self.search_area(), &self.start.query);
        let middle = |line: i32| field.top + (field.height() + 1 - line) / 2;
        if !self.has_field() {
            let name = if let View::Group(group) = self.start.view { group.name() } else { "Alle Programme" };
            if let Some(at) = self.start.selected.filter(|&at| self.start.cells.get(at).is_some_and(|cell| cell.what == What::Back)) {
                paint::plate(canvas, &self.row(at).grown(-3), CONTROL_RADIUS, inks.hover);
            }
            sign(canvas, sign::BACK, field.left, middle(20), 20, inks.ink);
            return canvas.text_within(cache, &BOLD, 16, field.left + 30, middle(BOLD.line(16)), field.width() - 30, name, inks.ink);
        }
        let line = middle(NORMAL.line(TEXT_SIZE));
        if query.is_empty() {
            paint::field(canvas, &field, 12, 1, inks.edge, inks.field);
            canvas.text(cache, &NORMAL, TEXT_SIZE, field.left + 14, line, "Zum Suchen tippen", inks.second);
        } else {
            paint::field(canvas, &field, 12, 2, (inks.ink, 255), inks.field);
            let caret = query.draw(canvas, cache, &self.search_place(), true, grafik::accent(self.tint), inks.ink);
            canvas.fill(&Rect::sized(caret, field.top + 10, 1, SEARCH - 20), inks.ink);
        }
    }
    fn part_into(&self, canvas: &mut Canvas, cache: &mut TextCache, inks: &Inks, cell: &Cell, place: &Rect, chosen: bool) {
        let start = &self.start;
        match (cell.look, cell.what) {
            (Look::Icon, What::Program(at)) => {
                if chosen {
                    paint::plate(canvas, &Rect { left: place.left + 2, top: place.top - 6, right: place.right - 2, bottom: place.bottom + 4 }, 10, inks.hover);
                }
                let entry = &start.entries[at];
                self.program_into(canvas, entry, 0, ((place.left + place.right - LARGE) / 2, place.top));
                let name = notice::shorten(&entry.name, place.width() - 6, |text| NORMAL.width(text, SMALL_SIZE));
                let left = (place.left + place.right - NORMAL.width(&name, SMALL_SIZE)) / 2;
                canvas.text(cache, &NORMAL, SMALL_SIZE, left, place.top + LARGE + BELOW + (NAME + 1 - NORMAL.line(SMALL_SIZE)) / 2, &name, inks.ink);
            }
            (_, What::Program(at)) => {
                let entry = &start.entries[at];
                let right = match () {
                    _ if start.is_searching() => start.group(at).name(),
                    _ if start.memory.is_new(&entry.path) => "Neu",
                    _ if start.memory.is_pinned(&entry.path) => "Angeheftet",
                    _ => "",
                };
                let icon = self.row_into(canvas, cache, inks, place, chosen, Line { name: &entry.name, about: &entry.about, right });
                self.program_into(canvas, entry, 1, icon);
            }
            (_, What::File(at)) => {
                let file = &start.files[at];
                let icon = self.row_into(canvas, cache, inks, place, chosen, Line { name: &file.name, about: &file.about, right: "" });
                self.file_into(canvas, &file.name, file.folder, icon);
            }
            (_, What::Setting(at)) => {
                let topic = &start.facts.topics[at];
                let icon = self.row_into(canvas, cache, inks, place, chosen, Line { name: &topic.title, about: &topic.place, right: "" });
                grafik::badge::badge(canvas, topic.badge, icon.0, icon.1, SMALL, self.tint.map_or(topic.color, grafik::readable));
            }
            (_, What::Web) => {
                let about = format!("Öffnet {}", start.facts.browser.as_deref().unwrap_or(""));
                let icon = self.row_into(canvas, cache, inks, place, chosen, Line { name: "Im Web suchen", about: &about, right: "" });
                sign(canvas, sign::FORWARD, icon.0 + (SMALL - 20) / 2, icon.1 + (SMALL - 20) / 2, 20, inks.ink);
            }
            (_, What::Recent(at)) => {
                let recent = &start.shown[at];
                let icon = self.row_into(canvas, cache, inks, place, chosen, Line { name: &recent.name, about: &recent.when, right: "" });
                match recent.program {
                    Some(program) => self.program_into(canvas, &start.entries[program], 1, icon),
                    None => self.file_into(canvas, &recent.name, false, icon),
                }
            }
            (_, What::Group(group)) => {
                if let Some(tile) = start.tiles.iter().find(|tile| tile.group == group) {
                    self.tile_into(canvas, cache, inks, tile, place, chosen);
                }
            }
            (_, What::All | What::Back) => {
                if chosen {
                    paint::plate(canvas, place, CONTROL_RADIUS, inks.hover);
                }
                canvas.text(cache, &NORMAL, SMALL_SIZE, place.left + GAP, place.top + (place.height() + 1 - NORMAL.line(SMALL_SIZE)) / 2, "A bis Z", if chosen { inks.ink } else { inks.second });
            }
        }
    }
    fn tile_into(&self, canvas: &mut Canvas, cache: &mut TextCache, inks: &Inks, tile: &Tile, place: &Rect, chosen: bool) {
        if chosen {
            // Der Rand liegt innen und verdeckt nichts, auch durchscheinend.
            paint::field(canvas, place, 12, 2, (inks.ink, 255), inks.plate);
        } else {
            paint::plate(canvas, place, 12, inks.plate);
        }
        let (step, lines) = (MINI + 3, tile.first.len().div_ceil(2) as i32);
        let top = place.top + (TILE - lines * step + 3) / 2;
        for (i, &at) in (0..).zip(&tile.first) {
            self.program_into(canvas, &self.start.entries[at], 2, (place.left + 12 + i % 2 * step, top + i / 2 * step));
        }
        let (left, room) = (place.left + 59, place.width() - 59 - 12);
        let count = if tile.count == 1 { "1 Programm".into() } else { format!("{} Programme", tile.count) };
        canvas.text_within(cache, &BOLD, TEXT_SIZE, left, place.top + 11 + (18 + 1 - BOLD.line(TEXT_SIZE)) / 2, room, tile.group.name(), inks.ink);
        canvas.text_within(cache, &NORMAL, 12, left, place.top + 29 + (15 - NORMAL.line(12)) / 2, room, &count, inks.second);
    }
    /// Zeile ohne ihr Symbol. Liefert, wohin es gehört.
    fn row_into(&self, canvas: &mut Canvas, cache: &mut TextCache, inks: &Inks, place: &Rect, chosen: bool, line: Line) -> (i32, i32) {
        if chosen {
            paint::plate(canvas, place, 10, inks.hover);
        }
        let (left, right) = (place.left + OUT + SMALL + 12, place.right - OUT);
        let mark = NORMAL.width(line.right, SMALL_SIZE);
        canvas.text(cache, &NORMAL, SMALL_SIZE, right - mark, place.top + (ROW + 1 - NORMAL.line(SMALL_SIZE)) / 2, line.right, inks.second);
        let room = right - left - if mark > 0 { mark + 12 } else { 0 };
        let top = place.top + if line.about.is_empty() { 14 } else { 6 };
        canvas.text_within(cache, &NORMAL, TEXT_SIZE, left, top + (18 + 1 - NORMAL.line(TEXT_SIZE)) / 2, room, line.name, inks.ink);
        canvas.text_within(cache, &NORMAL, 12, left, top + 18 + (15 - NORMAL.line(12)) / 2, room, line.about, inks.second);
        (place.left + OUT, place.top + (ROW - SMALL) / 2)
    }
    /// Symbol eines Programms in einer der Größen aus `SIDES`
    pub fn program_into(&self, canvas: &mut Canvas, entry: &Entry, size: usize, (left, top): (i32, i32)) {
        match &*entry.icons[size] {
            [] => dateiart::draw(canvas, Kind::Program, left, top, SIDES[size], self.tint),
            icon => paint::picture_into(canvas, icon, SIDES[size], self.tint, (left, top)),
        }
    }
    pub fn file_into(&self, canvas: &mut Canvas, name: &str, folder: bool, (left, top): (i32, i32)) {
        let kind = Kind::of(&name.encode_utf16().collect::<Vec<_>>(), folder);
        dateiart::draw(canvas, kind, left, top, SMALL, self.tint);
    }
    /// `light`: Der Grund ist hell.
    fn feet_into(&self, canvas: &mut Canvas, cache: &mut TextCache, inks: &Inks, light: bool) {
        let area = self.list_area();
        for (i, (name, strokes, foot)) in FEET.iter().enumerate() {
            let (place, chosen) = (self.row(self.start.count() + i), self.start.selected == Some(self.start.count() + i));
            if chosen {
                paint::plate(canvas, &place, CONTROL_RADIUS, inks.hover);
            }
            if *foot == Foot::Account {
                lock::face(canvas, cache, (area.left + PAD, place.top + (BUTTON - FACE) / 2), FACE, (self.session, &self.start.user), light, true);
                let left = area.left + PAD + FACE + 10;
                canvas.text_within(cache, &BOLD, TEXT_SIZE, left, place.top + (BUTTON + 1 - BOLD.line(TEXT_SIZE)) / 2, self.row(self.start.count() + 1).left - 6 - left, &self.start.user, inks.ink);
                continue;
            }
            sign(canvas, strokes, place.left + (BUTTON - 20) / 2, place.top + (BUTTON - 20) / 2, 20, inks.ink);
            if chosen && self.popup.is_none() {
                let width = NORMAL.width(name, TEXT_SIZE) + 24;
                let left = ((place.left + place.right - width) / 2).min(area.right - GAP - width);
                let card = Rect::sized(left, area.bottom - FOOT - 4 - LABEL, width, LABEL);
                paint::shadow(canvas, card, CONTROL_RADIUS, 24);
                canvas.field(&card, CONTROL_RADIUS, tone(BORDER), tone(SURFACE));
                canvas.text(cache, &NORMAL, TEXT_SIZE, card.left + 12, card.top + (LABEL + 1 - NORMAL.line(TEXT_SIZE)) / 2, name, tone(INK));
            }
        }
    }
}
