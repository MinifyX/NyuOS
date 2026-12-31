// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Kacheln im Kontrollzentrum. Welche da liegen und in welcher Reihenfolge, bestimmt der Benutzer. Dazu gehören die Ansichten zum Anpassen und
//! für Timer, denn die gibt es nur dort.
use super::*;
use crate::desktop::{day::SHADE_NAMES, notice::want_ring};
use grafik::{clocks, motion::{Curve, WHOLE}, sign::drawn};
use uhrwerk::{Clock, MINUTE};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tile {
    Network,
    Energy,
    Timer,
    Quiet,
    Dark,
    Help,
    Watch,
    Alarm,
    Breath,
    Awake,
}
use Tile::*;
const ALL: [Tile; 10] = [Network, Energy, Timer, Quiet, Dark, Help, Awake, Breath, Watch, Alarm];
/// Ab Werk, und auf einem Bildschirm, der dafür zu niedrig ist
const FIRST: &[Tile] = &[Network, Energy, Timer, Quiet, Dark, Help, Awake, Breath];
const FEW: &[Tile] = &[Network, Energy, Timer, Quiet, Dark, Help];
const LOW: i32 = 480;
impl Tile {
    /// So heißt sie, auch in der Registry
    fn name(self) -> &'static str {
        match self {
            Network => "Netzwerk",
            Energy => "Energie",
            Timer => "Timer",
            Quiet => "Nicht stören",
            Dark => "Aussehen",
            Help => "Hilfen",
            Watch => "Stoppuhr",
            Alarm => "Wecker",
            Breath => "Durchatmen",
            Awake => "Wach halten",
        }
    }
    fn color(self) -> grafik::Color {
        match self {
            Network => 0x2f6bd8,
            Energy => 0x2b9160,
            Timer => 0xd6761a,
            Quiet => 0x5a5bd4,
            Dark => 0x8457de,
            Help => 0x1d8794,
            Watch => 0xc2487e,
            Alarm => 0x4f6bd8,
            Breath => 0x3f8fb8,
            Awake => 0x9a6240,
        }
    }
    pub fn part(self) -> Part {
        match self {
            Network => Part::Open(View::Network),
            Energy => Part::Open(View::Energy),
            Timer => Part::Open(View::Timer),
            Quiet => Part::Quiet,
            Dark => Part::Dark,
            Help => Part::Help,
            Watch => Part::Watch,
            Alarm => Part::Alarm,
            Breath => Part::Open(View::Breath),
            Awake => Part::Open(View::Awake),
        }
    }
    pub fn of(part: Part) -> Option<Self> {
        ALL.into_iter().find(|tile| tile.part() == part)
    }
    fn draw(self, canvas: &mut Canvas, (x, y): (i32, i32), size: i32, ink: grafik::Color) {
        let strokes = match self {
            Network => return sign::network(canvas, x, y, size, ink),
            Energy => sign::BOLT,
            Timer => clocks::TIMER,
            Quiet => sign::BELL,
            Dark => sign::MOON,
            Help => grafik::badge::HUMAN,
            Watch => clocks::WATCH,
            Alarm => clocks::ALARM,
            Breath => grafik::care::BREEZE,
            Awake => grafik::care::CUP,
        };
        sign(canvas, strokes, x, y, size, ink);
    }
}

/// Eine Kachel, und wie flach sie auf einem kleinen Bildschirm wird
const TILE_WIDE: i32 = (WIDTH - 2 * PAD - GAP) / 2;
const TILE_LOW: i32 = 44;
/// Weg damit, und zum Dazuholen: Überschrift, Feld, Kreis
const OUT: i32 = 24;
const SPARE: (i32, (i32, i32), i32) = (28, (86, 70), 44);
/// Zeiten zum Antippen, in Minuten, wie hoch ihre Felder sind, und das Feld zum Tippen
const TIMES: [u64; 8] = [1, 3, 5, 10, 15, 20, 30, 45];
const TIME: (i32, i32) = (56, 40);
const TYPE: i32 = 42;
/// So rücken Kacheln an ihren neuen Platz.
const EASE: Curve = Curve([160, 1000, 300, 1000]);
const GLIDES: u64 = 320 * time::MILLISECOND;
/// Vorher ist es noch ein Klick.
const PULL: i32 = 5;

/// Ein Timer, wie er gerade dasteht
#[derive(Clone, PartialEq, Default)]
pub struct Count {
    pub id: u32,
    pub name: String,
    pub text: String,
    /// Was noch übrig ist, von 1024
    pub part: i32,
    pub running: bool,
    pub over: bool,
}
#[derive(PartialEq, Default)]
pub struct Counts {
    pub timers: Vec<Count>,
    watch: String,
    watches: bool,
    alarm: String,
}
impl Counts {
    /// Und wann sich daran etwas ändert, in Millisekunden
    fn read(clock: &Clock, now: u64, wall: u64) -> (Self, Option<u64>) {
        let mut all: Vec<_> = clock.timers.iter().collect();
        all.sort_by_key(|timer| (!timer.is_over(), !timer.is_running(), timer.left(now)));
        let next = all.iter().filter(|timer| timer.is_running()).map(|timer| (timer.left(now).max(1) - 1) % uhrwerk::SECOND + 1).min();
        let timers = all.into_iter().map(|timer| {
            let (left, over) = (timer.left(now), timer.is_over());
            let text = if over { "Fertig".into() } else { uhrwerk::left_text(left) };
            Count { id: timer.id, name: timer.name.clone(), text, part: if over { 1024 } else { (left * 1024 / timer.total.max(1)).min(1024) as i32 }, running: timer.is_running(), over }
        }).collect();
        let (time, watches) = (clock.watch.time(now), clock.watch.since.is_some());
        let watch = if time == 0 && !watches { "Aus".into() } else { uhrwerk::left_text(time / uhrwerk::SECOND * uhrwerk::SECOND) };
        let next = next.into_iter().chain(watches.then(|| uhrwerk::SECOND - time % uhrwerk::SECOND)).min();
        let alarm = clock.next_alarm(wall).map_or("Aus".into(), |(_, at)| format!("{}:{:02} Uhr", at / 3600 % 24, at / 60 % 60));
        (Counts { timers, watch, watches, alarm }, next)
    }
}

/// Diese Kachel hängt an der Maus.
struct Pull {
    tile: Tile,
    from: (i32, i32),
    /// So weit neben ihrer Ecke wurde sie gefasst.
    grab: (i32, i32),
    seen: bool,
}
/// Unterwegs: wo jede vorher lag und wie weit sie ist, von `WHOLE`
struct Glide {
    from: Vec<(Tile, Rect)>,
    since: u64,
    part: i32,
}
#[derive(Default)]
pub struct Tiles {
    pub counts: Counts,
    pull: Option<Pull>,
    glide: Option<Glide>,
    /// Mit den Tasten angehoben
    lifted: bool,
}

impl Desktop {
    fn first_tiles(&self) -> &'static [Tile] {
        if self.work_on(self.dock.here).height() < LOW { FEW } else { FIRST }
    }
    fn tiles(&self) -> Vec<Tile> {
        let Some(names) = &self.start.memory.tiles else { return self.first_tiles().to_vec() };
        let mut tiles: Vec<Tile> = Vec::new();
        for tile in names.iter().filter_map(|name| ALL.into_iter().find(|tile| tile.name() == name)) {
            if !tiles.contains(&tile) {
                tiles.push(tile);
            }
        }
        tiles
    }
    fn spare_tiles(&self) -> Vec<Tile> {
        let own = self.tiles();
        ALL.into_iter().filter(|tile| !own.contains(tile)).collect()
    }
    fn change_tiles(&mut self, work: impl FnOnce(&mut Vec<Tile>)) {
        let (from, mut tiles) = (self.shown_tiles(), self.tiles());
        work(&mut tiles);
        let names = (tiles != self.first_tiles()).then(|| tiles.iter().map(|tile| tile.name().into()).collect());
        self.change_memory(|memory| memory.tiles = names);
        if !self.is_calm() {
            self.tiles.glide = Some(Glide { from, since: time::now(), part: 0 });
        }
        self.fit_control();
    }
    /// Was zwischen den Kacheln und dem Rand liegt
    fn around_tiles(&self, view: View) -> i32 {
        if view == View::Main {
            return 2 * PAD + BUTTON + if self.has_sound() { VOLUME + GAP } else { 0 } + if self.shows_microphone() { HEARS + GAP } else { 0 };
        }
        HEAD + PAD - GAP + if self.spare_tiles().is_empty() { 0 } else { SPARE.0 + self.spare_rows() * SPARE.1.1 }
    }
    fn spare_rows(&self) -> i32 {
        (self.spare_tiles().len() as i32 + 3) / 4
    }
    /// Spalte, Reihe und wie viele Spalten breit, dazu die Zahl der Reihen. Ein laufender Timer nimmt eine ganze Reihe, davor wird die angefangene voll.
    fn flow(&self, columns: i32, view: View) -> (Vec<(Tile, i32, i32, i32)>, i32) {
        let (mut placed, mut wide, mut at) = (Vec::new(), None, 0);
        for tile in self.tiles() {
            if tile == Timer && view == View::Main && !self.tiles.counts.timers.is_empty() {
                wide = Some(tile);
            } else {
                placed.push((tile, at % columns, at / columns, 1));
                at += 1;
            }
            if at % columns == 0 {
                if let Some(tile) = wide.take() {
                    placed.push((tile, 0, at / columns, columns));
                    at += columns;
                }
            }
        }
        if let Some(tile) = wide {
            at = (at + columns - 1) / columns * columns;
            placed.push((tile, 0, at / columns, columns));
            at += columns;
        }
        (placed, (at + columns - 1) / columns)
    }
    /// Spalten und Höhe einer Kachel. Wo es knapp wird, liegen drei nebeneinander, und dann werden sie flacher.
    fn grid(&self, view: View) -> (i32, i32) {
        let work = self.work_on(self.dock.here);
        let room = work.height() - 2 * calendar::AWAY - self.around_tiles(view);
        let columns = if self.flow(2, view).1 * (BIG + GAP) <= room || work.width() - 2 * calendar::AWAY < tiles_wide(3) { 2 } else { 3 };
        (columns, (room / self.flow(columns, view).1.max(1) - GAP).clamp(TILE_LOW, BIG))
    }
    pub(super) fn tiles_size(&self, view: View) -> (i32, i32) {
        let (columns, high) = self.grid(view);
        (tiles_wide(columns), self.around_tiles(view) + self.flow(columns, view).1 * (high + GAP))
    }
    fn tile_places(&self, area: &Rect, view: View) -> Vec<(Tile, Rect)> {
        let (columns, high) = self.grid(view);
        let top = area.top + if view == View::Main { PAD } else { HEAD };
        self.flow(columns, view).0.into_iter().map(|(tile, column, row, span)|
            (tile, Rect::sized(area.left + PAD + column * (TILE_WIDE + GAP), top + row * (high + GAP), span * (TILE_WIDE + GAP) - GAP, high))).collect()
    }
    /// Unterwegs stehen sie noch woanders.
    fn shown_tiles(&self) -> Vec<(Tile, Rect)> {
        let Some(view) = self.control().map(|control| control.view).filter(|view| matches!(view, View::Main | View::Edit)) else { return Vec::new() };
        let mut places = self.tile_places(&self.areas_at_bar()[0], view);
        if let Some(glide) = &self.tiles.glide {
            for (tile, place) in &mut places {
                if let Some((_, from)) = glide.from.iter().find(|one| one.0 == *tile) {
                    let to = |from: i32, to: i32| from + (to - from) * glide.part / WHOLE;
                    *place = Rect::sized(to(from.left, place.left), to(from.top, place.top), place.width(), place.height());
                }
            }
        }
        if let Some(pull) = self.tiles.pull.as_ref().filter(|pull| pull.seen) {
            let (x, y) = (self.pointer.0 - pull.grab.0, self.pointer.1 - pull.grab.1);
            places.iter_mut().filter(|one| one.0 == pull.tile).for_each(|(_, place)| *place = place.moved(x - place.left, y - place.top));
        }
        places
    }
    /// Alles, was im Hauptbild auf oder in den Kacheln liegt, und wo es darunter weitergeht
    pub(super) fn tile_parts(&self, area: &Rect) -> (Vec<(Part, Rect)>, i32) {
        let (mut parts, mut down) = (Vec::new(), area.top + PAD);
        for (tile, place) in self.tile_places(area, View::Main) {
            // Was auf einer Kachel liegt, kommt vor ihr.
            if tile == Network && self.net.has_switch() {
                parts.push((Part::Net, switch(&place)));
            }
            if tile == Awake {
                parts.push((Part::Cup, switch(&place)));
            }
            if let Some(count) = self.tiles.counts.timers.first().filter(|_| tile == Timer) {
                parts.extend(count_parts(count, &place));
            }
            parts.push((tile.part(), place));
            down = down.max(place.bottom + GAP);
        }
        (parts, down)
    }
    pub(super) fn edit_parts(&self, area: &Rect) -> Vec<(Part, Rect)> {
        let button = |right: i32, text: &str| {
            let wide = NORMAL.width(text, TITLE_SIZE) + 26;
            Rect::sized(right - wide, area.top + PAD, wide, BUTTON)
        };
        let done = button(area.right - PAD, "Fertig");
        let mut parts = vec![(Part::Plain, button(done.left - SMALL_GAP, "Wie ab Werk")), (Part::Back, done)];
        let mut down = area.top + HEAD;
        for (tile, place) in self.tile_places(area, View::Edit) {
            parts.extend([(Part::Out(tile), Rect::sized(place.left - 7, place.top - 7, OUT, OUT)), (Part::Held(tile), place)]);
            down = place.bottom + GAP;
        }
        let four = (area.width() - 2 * PAD) / 4;
        parts.extend((0..).zip(self.spare_tiles()).map(|(at, tile)|
            (Part::In(tile), Rect::sized(area.left + PAD + at % 4 * four + (four - SPARE.1.0) / 2, down + SPARE.0 - GAP / 2 + at / 4 * SPARE.1.1, SPARE.1.0, SPARE.1.1 - 4))));
        parts
    }

    // ---- Timer ----
    /// Höhe eines Felds mit einer Zeit, und wie viele Timer darunter passen
    fn timer_room(&self) -> (i32, usize) {
        let room = self.work_on(self.dock.here).height() - 2 * calendar::AWAY - (HEAD + SMALL_GAP + 2 * GAP + TYPE + LAST.0 + LAST.1);
        let count = self.tiles.counts.timers.len();
        let fits = |high: i32| ((room - 2 * high - LINE) / (BIG + SMALL_GAP)).max(0) as usize;
        let high = if room < 2 * TIME.0 || fits(TIME.0) < count.min(1) { TIME.1 } else { TIME.0 };
        // Passen nicht alle hin, braucht auch der Satz dazu seinen Platz.
        let fit = fits(high);
        (high, if count <= fit { count } else { ((room - 2 * high - 2 * LINE) / (BIG + SMALL_GAP)).max(0) as usize })
    }
    pub(super) fn timer_rows(&self) -> usize {
        self.timer_room().1
    }
    pub(super) fn timer_height(&self) -> i32 {
        let (high, count) = self.timer_room();
        let rest = if count > 0 && count < self.tiles.counts.timers.len() { LINE } else { 0 };
        HEAD + 2 * high + SMALL_GAP + 2 * GAP + TYPE + if count > 0 { LINE + count as i32 * (BIG + SMALL_GAP) + rest } else { 0 } + LAST.0 + LAST.1
    }
    fn count_places(&self, area: &Rect) -> Vec<Rect> {
        let (high, count) = self.timer_room();
        let top = area.top + HEAD + 2 * high + SMALL_GAP + GAP + TYPE + LINE;
        (0..count as i32).map(|at| Rect::sized(area.left + PAD, top + at * (BIG + SMALL_GAP), area.width() - 2 * PAD, BIG)).collect()
    }
    pub(super) fn timer_view_parts(&self, area: &Rect) -> Vec<(Part, Rect)> {
        let (high, (left, wide)) = (self.timer_room().0, (area.left + PAD, area.width() - 2 * PAD));
        let four = (wide - 3 * SMALL_GAP) / 4;
        let mut parts = vec![(Part::Back, Rect::sized(left - 4, area.top + PAD, 46 + BOLD.width("Timer", 15), BUTTON))];
        parts.extend((0..8).map(|at| (Part::Start(at as usize), Rect::sized(left + at % 4 * (four + SMALL_GAP), area.top + HEAD + at / 4 * (high + SMALL_GAP), four, high))));
        parts.push((Part::Type, Rect::sized(left, area.top + HEAD + 2 * high + SMALL_GAP + GAP, wide, TYPE)));
        self.count_places(area).iter().zip(&self.tiles.counts.timers).for_each(|(place, count)| parts.extend(count_parts(count, place)));
        parts.push((Part::More, Rect::sized(left, area.bottom - GAP - LAST.1, wide, LAST.1)));
        parts
    }
    /// Holt den Stand der Uhr. Liefert, in wie vielen Millisekunden sich daran etwas ändert.
    pub fn renew_counts(&mut self) -> Option<u64> {
        let view = self.control()?.view;
        if !matches!(view, View::Main | View::Timer) {
            return None;
        }
        let (counts, next) = crate::alarm::look(|clock, now| Counts::read(clock, now, SystemTime::now().local().0 / 10_000_000));
        let old = core::mem::replace(&mut self.tiles.counts, counts);
        if old != self.tiles.counts {
            if old.timers.len() != self.tiles.counts.timers.len() { self.fit_control() } else { self.damage_popup() }
        }
        next
    }

    // ---- Bedienen ----
    /// `false`, wenn es nicht hierher gehört
    pub(super) fn use_tile(&mut self, part: Part) -> bool {
        match part {
            Part::Watch => want_ring("stoppuhr".into()),
            Part::Alarm => self.go_from_control(start::CLOCK),
            Part::Start(at) => want_ring(format!("start\t{}\t", TIMES[at] * MINUTE)),
            Part::Longer(id) => want_ring(format!("länger\t{id}\t{MINUTE}")),
            Part::Hold(id) => {
                let over = self.tiles.counts.timers.iter().any(|count| count.id == id && count.over);
                want_ring(format!("{}\t{id}", if over { "fertig" } else { "weiter" }));
            }
            Part::End(id) => want_ring(format!("weg\t{id}")),
            Part::Type => {
                self.close_popup();
                self.toggle_spot();
            }
            Part::Plain => self.change_tiles(|tiles| *tiles = FIRST.to_vec()),
            Part::Out(tile) => {
                self.change_tiles(|tiles| tiles.retain(|&own| own != tile));
                self.point_on(Part::In(tile));
            }
            Part::In(tile) => {
                self.change_tiles(|tiles| tiles.push(tile));
                self.point_on(Part::Held(tile));
            }
            // Mit der Maus wird gezogen, mit den Tasten angehoben.
            Part::Held(_) => if self.control().is_some_and(|control| control.keys) {
                self.tiles.lifted = !self.tiles.lifted;
                self.damage_popup();
            },
            _ => return false,
        }
        true
    }
    /// Mit den Tasten geht es dort weiter, wo die Kachel jetzt liegt.
    fn point_on(&mut self, part: Part) {
        if self.control().is_some_and(|control| control.keys) {
            self.point(Some(Spot::Control(part)));
        }
    }
    /// Tasten, die nur beim Anpassen etwas tun. `true`, wenn es eine davon war
    pub(super) fn edit_key(&mut self, code: u8) -> bool {
        let Some(Part::Held(tile)) = self.chosen_control() else {
            self.tiles.lifted = false;
            return false;
        };
        let columns = self.grid(View::Edit).0;
        let by = match code {
            0x2e => {
                self.keep_keys();
                self.tiles.lifted = false;
                return self.use_tile(Part::Out(tile));
            }
            _ if !self.tiles.lifted => return false,
            0x1b => return self.use_tile(Part::Held(tile)),
            0x25 => -1,
            0x27 => 1,
            0x26 => -columns,
            0x28 => columns,
            0x09 => {
                self.tiles.lifted = false;
                return false;
            }
            _ => return false,
        };
        let tiles = self.tiles();
        let at = tiles.iter().position(|&own| own == tile).unwrap_or(0) as i32 + by;
        if (0..tiles.len() as i32).contains(&at) {
            self.move_tile(tile, at as usize);
        }
        true
    }
    fn move_tile(&mut self, tile: Tile, to: usize) {
        self.change_tiles(|tiles| {
            tiles.retain(|&own| own != tile);
            tiles.insert(to.min(tiles.len()), tile);
        });
    }
    pub fn press_tile(&mut self, part: Part) {
        if let (Part::Held(tile), Some(place)) = (part, self.control_place(part)) {
            let (x, y) = self.pointer;
            self.tiles.pull = Some(Pull { tile, from: (x, y), grab: (x - place.left, y - place.top), seen: false });
        }
    }
    pub fn drag_tile(&mut self) {
        let (x, y) = self.pointer;
        let Some(pull) = &mut self.tiles.pull else { return };
        if !pull.seen && (x - pull.from.0).abs().max((y - pull.from.1).abs()) < PULL {
            return;
        }
        (pull.seen, self.tiles.lifted) = (true, false);
        let tile = pull.tile;
        if !self.control().is_some_and(|control| control.view == View::Edit) {
            self.tiles.pull = None;
            return;
        }
        // Wo der Zeiger ist, soll sie hin. Die anderen machen Platz.
        let places = self.tile_places(&self.areas_at_bar()[0], View::Edit);
        if let Some(to) = places.iter().position(|(own, place)| *own != tile && place.contains(x, y)) {
            self.move_tile(tile, to);
        }
        self.damage_popup();
    }
    /// Losgelassen. `true`, wenn gezogen wurde, dann ist es kein Klick mehr.
    pub fn drop_tile(&mut self) -> bool {
        let from = self.shown_tiles();
        if !self.tiles.pull.take().is_some_and(|pull| pull.seen) {
            return false;
        }
        if !self.is_calm() {
            self.tiles.glide = Some(Glide { from, since: time::now(), part: 0 });
        }
        self.damage_popup();
        true
    }
    pub fn animate_tiles(&mut self) -> Option<u64> {
        let (now, calm) = (time::now(), self.is_calm());
        let glide = self.tiles.glide.as_mut()?;
        let gone = now.saturating_sub(glide.since);
        glide.part = EASE.at((gone.min(GLIDES) * WHOLE as u64 / GLIDES) as i32);
        if calm || gone >= GLIDES || self.control().is_none() {
            self.tiles.glide = None;
        }
        self.damage_popup();
        self.tiles.glide.as_ref().map(|_| now + time::SECOND / 60)
    }
    /// Beim Wechsel der Ansicht fängt alles von vorn an.
    pub(super) fn settle_tiles(&mut self) {
        (self.tiles.pull, self.tiles.glide, self.tiles.lifted) = (None, None, false);
    }

    // ---- Zeichnen ----
    fn tile_text(&self, tile: Tile) -> (bool, String) {
        let one = |on: bool| (on, if on { "An" } else { "Aus" }.into());
        let counts = &self.tiles.counts;
        match tile {
            Network => (self.net.is_connected(), self.net.state().into()),
            Energy => (true, short(self.dark())),
            Timer => (true, "Starten".into()),
            Quiet => one(self.has_quiet()),
            Dark => (grafik::shade::shade() > 0, SHADE_NAMES[self.shade_name()].into()),
            Help => (true, "Einstellen".into()),
            Watch => (counts.watches, counts.watch.clone()),
            Breath => (true, "Eine Minute".into()),
            Awake => self.energy.awake.as_ref().map_or((false, "Aus".into()), |awake| (true, awake.text.clone())),
            Alarm => (counts.alarm != "Aus", counts.alarm.clone()),
        }
    }
    fn tile_circle(&self, canvas: &mut Canvas, tile: Tile, place: &Rect, on: bool, inks: &Inks) {
        let color = self.tint.map_or(tile.color(), grafik::readable);
        if on { canvas.pill(place, color) } else { plate(canvas, place, place.width() / 2, inks.hair) }
        tile.draw(canvas, (place.left + (place.width() - 20) / 2, place.top + (place.height() - 20) / 2), 20, if on { WHITE } else { inks.ink });
    }
    /// Eine Kachel im Hauptbild
    pub(super) fn control_tile_into(&self, canvas: &mut Canvas, cache: &mut TextCache, tile: Tile, place: &Rect, inks: &Inks, chosen: Option<Part>) {
        let hot = chosen == Some(tile.part());
        plate(canvas, place, ROUND, if hot { inks.hover } else { inks.plate });
        if let Some(count) = self.tiles.counts.timers.first().filter(|_| tile == Timer) {
            return self.timer_into(canvas, cache, count, place, inks, self.tiles.counts.timers.len() - 1);
        }
        let (on, text) = self.tile_text(tile);
        let circle = Rect::sized(place.left + INNER, place.top + (place.height() - CIRCLE) / 2, CIRCLE, CIRCLE);
        if matches!((tile, chosen), (Network, Some(Part::Net)) | (Awake, Some(Part::Cup))) {
            let place = switch(place);
            plate(canvas, &place, place.width() / 2, inks.hair);
        }
        self.tile_circle(canvas, tile, &circle, on, inks);
        let opens = matches!(tile.part(), Part::Open(_));
        let (left, half) = (circle.right + 10, (place.top + place.bottom) / 2);
        let room = place.right - if opens { 32 } else { 10 } - left;
        canvas.text_within(cache, &BOLD, TEXT_SIZE, left, half - 1 - BOLD.line(TEXT_SIZE), room, tile.name(), inks.ink);
        canvas.text_within(cache, &NORMAL, TITLE_SIZE, left, half, room, &text, inks.second);
        if opens {
            sign(canvas, sign::FORWARD, place.right - 27, half - 9, 18, inks.ink);
        }
    }
    /// Ein Timer mit Ring, Restzeit und Name. Die Knöpfe darauf kommen danach.
    fn timer_into(&self, canvas: &mut Canvas, cache: &mut TextCache, count: &Count, place: &Rect, inks: &Inks, more: usize) {
        let (left, half) = (place.left + INNER, (place.top + place.bottom) / 2);
        let color = self.tint.map_or(Timer.color(), grafik::readable);
        drawn(canvas, &[Stroke::Arc((100, 100), 88, 0, 360)], left, half - CIRCLE / 2, CIRCLE, grafik::mix(inks.plate.0, inks.ink, 30), 22);
        if count.part > 0 {
            drawn(canvas, &[Stroke::Arc((100, 100), 88, 0, (360 * count.part / 1024).max(1))], left, half - CIRCLE / 2, CIRCLE, color, 22);
        }
        sign(canvas, clocks::picture(&count.name), left + 10, half - 9, 18, inks.ink);
        let (left, room) = (left + CIRCLE + 12, place.width() - INNER - CIRCLE - 12 - 2 * BUTTON - 34);
        canvas.steady_text(cache, &BOLD, 17, left, half + 1 - BOLD.line(17), &count.text, inks.ink);
        let name = if more > 0 { format!("{} · und {more} weitere", count.name) } else { count.name.clone() };
        canvas.text_within(cache, &NORMAL, TITLE_SIZE, left, half + 1, room, &name, inks.second);
    }
    /// Alle Knöpfe, die es nur hier gibt. `None`, wenn es keiner davon ist, sonst wie rund der Ring für die Tasten wird
    pub(super) fn tile_part_into(&self, canvas: &mut Canvas, cache: &mut TextCache, (part, place): (Part, &Rect), inks: &Inks, hot: bool) -> Option<i32> {
        let (back, on_back) = self.mark_inks(inks);
        let look = if hot { inks.hover } else { inks.plate };
        let center = ((place.left + place.right) / 2, (place.top + place.bottom) / 2);
        Some(match part {
            Part::Longer(_) | Part::End(_) => {
                plate(canvas, place, BUTTON / 2, if hot { inks.edge } else { inks.hair });
                sign(canvas, if let Part::End(_) = part { clocks::CROSS } else { sign::PLUS }, center.0 - 9, center.1 - 9, 18, inks.ink);
                BUTTON / 2
            }
            Part::Hold(id) => {
                let count = self.tiles.counts.timers.iter().find(|count| count.id == id)?;
                plate(canvas, place, BUTTON / 2, (back, if hot { 215 } else { 255 }));
                if count.over {
                    sign(canvas, sign::CHECK, center.0 - 9, center.1 - 9, 18, on_back);
                } else if count.running {
                    [-5, 2].into_iter().for_each(|x| canvas.rounded(&Rect::sized(center.0 + x, center.1 - 6, 3, 12), 1, on_back));
                } else {
                    sign(canvas, sign::PLAY, center.0 - 8, center.1 - 9, 18, on_back);
                }
                BUTTON / 2
            }
            Part::Start(at) => {
                let color = self.tint.map_or(Timer.color(), grafik::readable);
                plate(canvas, place, 12, if hot { (color, 255) } else { inks.plate });
                let (ink, second) = if hot { (WHITE, WHITE) } else { (inks.ink, inks.second) };
                let (big, small) = (BOLD.line(16), NORMAL.line(TINY));
                let top = center.1 - (big + small) / 2;
                centered(canvas, cache, &Rect::sized(place.left, top, place.width(), big), &BOLD, 16, &format!("{}", TIMES[at]), ink);
                centered(canvas, cache, &Rect::sized(place.left, top + big, place.width(), small), &NORMAL, TINY, "Min.", second);
                12
            }
            Part::Type => {
                plate(canvas, place, 12, look);
                sign(canvas, sign::LENS, place.left + 12, center.1 - 9, 18, inks.second);
                canvas.text(cache, &NORMAL, TEXT_SIZE, place.left + 40, center.1 - NORMAL.line(TEXT_SIZE) / 2, "Oder tippen: Pizza 12 Minuten", inks.second);
                12
            }
            Part::Plain => {
                plate(canvas, place, BUTTON / 2, look);
                centered(canvas, cache, place, &NORMAL, TITLE_SIZE, "Wie ab Werk", inks.ink);
                BUTTON / 2
            }
            Part::In(tile) => {
                let circle = Rect::sized(center.0 - SPARE.2 / 2, place.top, SPARE.2, SPARE.2);
                plate(canvas, &circle, SPARE.2 / 2, look);
                tile.draw(canvas, (center.0 - 10, circle.top + (SPARE.2 - 20) / 2), 20, inks.ink);
                centered(canvas, cache, &Rect::sized(place.left, circle.bottom + 3, place.width(), NORMAL.line(TINY)), &NORMAL, TINY, tile.name(), inks.ink);
                10
            }
            // Die zeichnet `edit_into`, denn sie sind vielleicht gerade unterwegs.
            Part::Out(_) => OUT / 2,
            Part::Held(_) => ROUND,
            _ => return None,
        })
    }
    /// Unter den Knöpfen: Überschriften und die Timer in ihrer Ansicht
    pub(super) fn below_tiles(&self, canvas: &mut Canvas, cache: &mut TextCache, area: &Rect, view: View, inks: &Inks) {
        if view == View::Edit {
            canvas.text(cache, &BOLD, 15, area.left + PAD + 2, area.top + PAD + (BUTTON - BOLD.line(15)) / 2, "Kacheln anpassen", inks.ink);
            if !self.spare_tiles().is_empty() {
                let top = area.bottom - PAD - self.spare_rows() * SPARE.1.1 - SPARE.0 + GAP / 2;
                canvas.text(cache, &BOLD, TINY, area.left + PAD + 2, top, "Dazuholen", inks.ink);
            }
            return;
        }
        let (places, counts) = (self.count_places(area), &self.tiles.counts.timers);
        if let (Some(first), Some(last)) = (places.first(), places.last()) {
            canvas.text(cache, &BOLD, TINY, first.left + 2, first.top - LINE + 7, "Läuft", inks.ink);
            for (place, count) in places.iter().zip(counts) {
                plate(canvas, place, ROUND, inks.plate);
                self.timer_into(canvas, cache, count, place, inks, 0);
            }
            if places.len() < counts.len() {
                canvas.text(cache, &NORMAL, TITLE_SIZE, last.left + 2, last.bottom + 6, &format!("und {} weitere", counts.len() - places.len()), inks.second);
            }
        }
    }
    /// Die Kacheln beim Anpassen. Was an der Maus hängt, liegt über allem.
    pub(super) fn edit_into(&self, canvas: &mut Canvas, cache: &mut TextCache, inks: &Inks, chosen: Option<Part>) {
        let pulled = self.tiles.pull.as_ref().filter(|pull| pull.seen).map(|pull| pull.tile);
        let mut places = self.shown_tiles();
        places.sort_by_key(|one| Some(one.0) == pulled);
        for (tile, place) in places {
            let lifted = pulled == Some(tile) || self.tiles.lifted && chosen == Some(Part::Held(tile));
            if let Some(own) = self.control_place(Part::Held(tile)).filter(|_| pulled == Some(tile)) {
                field(canvas, &own, ROUND, 1, inks.edge, (inks.ink, 10));
            }
            if lifted {
                let (color, _) = inks.plate;
                (1..=5).for_each(|by| plate(canvas, &place.grown(by).moved(0, 3), ROUND + by, (0, 9)));
                plate(canvas, &place, ROUND, (if grafik::is_dark() { grafik::mix(color, WHITE, 30) } else { WHITE }, 255));
            } else {
                plate(canvas, &place, ROUND, if chosen == Some(Part::Held(tile)) { inks.hover } else { inks.plate });
            }
            let half = (place.top + place.bottom) / 2;
            let circle = Rect::sized(place.left + INNER, half - CIRCLE / 2, CIRCLE, CIRCLE);
            self.tile_circle(canvas, tile, &circle, true, inks);
            canvas.text_within(cache, &BOLD, TEXT_SIZE, circle.right + 10, half - BOLD.line(TEXT_SIZE) / 2, place.right - circle.right - 18, tile.name(), inks.ink);
            if pulled != Some(tile) {
                let out = Rect::sized(place.left - 7, place.top - 7, OUT, OUT);
                let (red, white) = (0xc62f45, chosen == Some(Part::Out(tile)));
                field(canvas, &out, OUT / 2, 1, (if white { red } else { 0xd1d1d6 }, 255), (if white { red } else { WHITE }, 255));
                canvas.rounded(&Rect::sized(out.left + 7, out.top + 11, 10, 2), 1, if white { WHITE } else { red });
            }
        }
    }
}
fn tiles_wide(columns: i32) -> i32 {
    2 * PAD - GAP + columns * (TILE_WIDE + GAP)
}
/// Die Knöpfe auf einem Timer: eine Minute mehr, oder ihn ganz beenden, wenn er steht. Und anhalten.
fn count_parts(count: &Count, place: &Rect) -> [(Part, Rect); 2] {
    let button = |right: i32| Rect::sized(right - BUTTON, (place.top + place.bottom - BUTTON) / 2, BUTTON, BUTTON);
    let first = if count.running || count.over { Part::Longer(count.id) } else { Part::End(count.id) };
    [(first, button(place.right - 14 - BUTTON - 10)), (Part::Hold(count.id), button(place.right - 14))]
}

#[cfg(feature = "selftest")]
impl Desktop {
    /// So sähe es mit so vielen Timern aus.
    pub(super) fn pretend_counts(&mut self, count: usize) {
        self.tiles.counts = Counts { timers: (1..=count as u32).map(|id| Count { id, name: "Pizza".into(), text: "6:42".into(), part: 700, running: id != 2, over: false }).collect(), ..Counts::read(&Clock::NEW, 0, 0).0 };
        self.fit_control();
    }
}
/// Anpassen mit Maus und Tasten, und was sich NyuOS davon merkt
#[cfg(feature = "selftest")]
pub(super) fn test(d: &mut Desktop) {
    use crate::desktop::notice::next_ring;
    // Kein Name wird abgeschnitten.
    for tile in ALL {
        let room = TILE_WIDE - INNER - CIRCLE - 10 - if matches!(tile.part(), Part::Open(_)) { 32 } else { 10 };
        assert!(BOLD.width(tile.name(), TEXT_SIZE) <= room, "{} braucht {} statt {room}", tile.name(), BOLD.width(tile.name(), TEXT_SIZE));
    }
    let middle = |area: Rect| ((area.left + area.right) / 2, (area.top + area.bottom) / 2);
    let click = |d: &mut Desktop, part: Part| {
        let (x, y) = middle(d.control_place(part).unwrap());
        d.click(x, y);
    };
    let settle = |d: &mut Desktop, name: &str| {
        for _ in 0..3 {
            d.tiles.glide.iter_mut().for_each(|glide| glide.since = glide.since.saturating_sub(GLIDES / 2));
            d.animate_tiles();
            d.paint();
        }
        assert!(d.tiles.glide.is_none() && d.stale(&d.all()).is_none(), "{name}: etwas bleibt stehen");
    };
    let before = core::mem::take(&mut d.start.memory.tiles);
    while next_ring().is_some() {}
    d.close_popup();
    d.toggle_control(false);
    d.pretend_counts(3);
    for (part, order) in [(Part::Longer(1), "länger\t1\t60000"), (Part::Hold(1), "weiter\t1")] {
        click(d, part);
        assert!(next_ring().as_deref() == Some(order) && d.control().is_some(), "{part:?}");
    }
    click(d, Part::Open(View::Timer));
    d.pretend_counts(3);
    for (part, order) in [(Part::Start(2), "start\t300000\t"), (Part::End(2), "weg\t2"), (Part::Longer(3), "länger\t3\t60000")] {
        click(d, part);
        assert!(next_ring().as_deref() == Some(order) && d.control().is_some(), "{part:?}");
    }
    click(d, Part::Back);
    d.pretend_counts(0);
    click(d, Part::Open(View::Edit));
    assert!(d.tiles() == FIRST && d.spare_tiles() == [Watch, Alarm]);
    d.change_tiles(|tiles| tiles.truncate(6));
    settle(d, "nur sechs");
    assert!(d.tiles() == FEW && d.spare_tiles() == [Awake, Breath, Watch, Alarm]);
    // Ziehen: „Hilfen“ kommt auf den Platz vom Netzwerk, und die anderen rücken nach.
    let (from, to) = (middle(d.control_place(Part::Held(Help)).unwrap()), middle(d.control_place(Part::Held(Network)).unwrap()));
    d.to(from.0, from.1);
    d.buttons(1);
    d.to(from.0 - 9, from.1 - 9);
    d.paint();
    d.to(to.0, to.1);
    d.paint();
    assert_eq!(d.stale(&d.all()), None, "beim Ziehen");
    d.buttons(0);
    settle(d, "losgelassen");
    assert!(d.tiles() == [Help, Network, Energy, Timer, Quiet, Dark], "{:?}", d.tiles());
    click(d, Part::Out(Energy));
    click(d, Part::In(Watch));
    settle(d, "getauscht");
    let wanted = [Help, Network, Timer, Quiet, Dark, Watch];
    assert!(d.tiles() == wanted && d.spare_tiles() == [Energy, Awake, Breath, Alarm]);
    // Nur mit Tasten: anheben, schieben, ablegen, herausnehmen
    d.keep_keys();
    d.point(Some(Spot::Control(Part::Held(Watch))));
    for code in [0x0d, 0x25, 0x26, 0x0d] {
        d.control_key(code, false);
    }
    settle(d, "geschoben");
    assert!(d.tiles() == [Help, Network, Watch, Timer, Quiet, Dark] && !d.tiles.lifted, "{:?}", d.tiles());
    d.control_key(0x2e, false);
    assert!(d.tiles() == [Help, Network, Timer, Quiet, Dark] && d.chosen_control() == Some(Part::In(Watch)));
    d.control_key(0x1b, false);
    assert!(d.control().is_some_and(|control| control.view == View::Main) && d.control_place(Part::Watch).is_none() && d.control_place(Part::Help).is_some());
    // Ohne eine einzige geht es auch, und zurück kommt man immer.
    d.start.memory.tiles = Some(Vec::new());
    d.use_control(Part::Open(View::Edit));
    settle(d, "leer");
    assert!(d.tiles().is_empty() && d.spare_tiles().len() == ALL.len());
    click(d, Part::Plain);
    assert!(d.tiles() == FIRST && d.start.memory.tiles.is_none());
    d.start.memory.tiles = Some(["Timer", "Quatsch", "Timer", "Wecker"].map(String::from).into());
    assert!(d.tiles() == [Timer, Alarm]);
    d.start.memory.tiles = before;
    d.close_popup();
}
