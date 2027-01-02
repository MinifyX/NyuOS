// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Taskleiste: an einem der vier Ränder, mit Startknopf, Programmen und Uhr.
//!
//! Es gibt sie auf jedem Bildschirm, mit denselben Programmen. Startmenü und Kalender öffnen sich dort, wo man gerade ist (`here`).
//! Sie schwebt mit etwas Abstand vor ihrem Rand. Klicken lässt sie sich trotzdem bis ganz außen, dorthin trifft man ohne Zielen.
//! `home` ist ihr fester Platz, `bar` der im Augenblick: Blendet sie sich von selbst aus, liegt sie draußen.
use super::{control, news::COUNT, paint::{icon_into, plate, TITLE_SIZE}, pins::Item, *};
use alloc::format;
use grafik::{mix, pane::Inks, rainbow, sign, Canvas, Color, Path, BOLD, NORMAL};
use nt::{option::*, window::{ICON_SIDE, PLAIN}};
#[cfg(feature = "selftest")]
use nt::window::BARE;

/// Platz für Datum und Uhrzeit, wenn sie liegt, bei gewöhnlicher Höhe
pub const CLOCK: i32 = 100;
/// Stehen sie nebeneinander, ist so viel dazwischen.
const BETWEEN: i32 = 12;
/// Von der Uhr zur Zahl der neuen Mitteilungen daneben, und wenn sie darüber steht
pub const COUNT_AWAY: i32 = 13;
pub const COUNT_GAP: i32 = 8;
/// Der Strich unter einem Programm, das gesehen werden möchte. Die Farbe hat auch jede Warnung, die eigene Farbe ändert daran nichts.
pub const ALERT: Color = 0xe08a2e;
/// Schild mit dem Namen: Höhe, Abstand und Platz daneben, wenn sie steht
pub const LABEL: i32 = 30;
pub const LABEL_GAP: i32 = 8;
pub const LABEL_MOST: i32 = 344;
/// So lange bleibt sie noch da, wenn der Zeiger weg ist, und so lange braucht sie hinaus oder hinein.
const STAY: u64 = SECOND / 2;
const SLIDE: u64 = SECOND / 7;

/// Rand, Anordnung und Uhr, Aufbau siehe `OPTION_BAR`
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Look(pub u32);
impl Look {
    pub fn is_fine(self) -> bool {
        self.0 & !BAR_ALL == 0 && self.0 & BAR_ORDER != BAR_ORDER && self.0 & BAR_PANE != BAR_PANE && self.0 & BAR_MOTION <= BAR_MOTION_NONE && self.0 & BAR_UNLOCK <= BAR_UNLOCK_NONE && self.0 & BAR_PACE != BAR_PACE && bar_height(self.0).is_some()
    }
    pub fn side(self) -> u32 {
        self.0 & BAR_SIDE
    }
    /// Links oder rechts steht sie.
    pub fn is_upright(self) -> bool {
        self.side() >= BAR_LEFT
    }
    pub fn has(self, flag: u32) -> bool {
        self.0 & flag != 0
    }
    /// Höhe in Punkten. Steht sie, wächst die Breite etwas weniger mit, siehe `wide`.
    pub fn height(self) -> i32 {
        bar_height(self.0).unwrap_or(BAR)
    }
    /// Seite der Symbole
    pub fn icon(self) -> i32 {
        bar_icon(self.height())
    }
    /// Länge des Platzes für den Startknopf und jedes Programm. Zu sehen ist davon etwas weniger.
    fn cell(self) -> i32 {
        self.icon() + 18 + self.icon() / 6
    }
    /// So viel gehört dem Startknopf, wenn er allein am Anfang steht, damit man nicht danebentrifft.
    fn first(self) -> i32 {
        self.cell() + 4
    }
    /// Rand über und unter dem, was in der Leiste hervorgehoben ist
    fn inset(self) -> i32 {
        if self.height() < BAR { 5 } else { 6 }
    }
    /// Eine Rundung oder Länge, die bei gewöhnlicher Höhe `usual` ist
    pub fn grown(self, usual: i32) -> i32 {
        (usual * self.height() + BAR / 2) / BAR
    }
    /// Schriftgröße der Uhrzeit
    pub fn time_size(self) -> i32 {
        TITLE_SIZE + (self.height() - BAR).max(0) * 4 / (BAR_HIGH - BAR)
    }
    fn date_size(self) -> i32 {
        if self.is_flat() { self.time_size() } else { self.time_size() - 1 - (self.height() - BAR).max(0) / 9 }
    }
    /// Datum neben der Uhrzeit statt darunter?
    pub fn is_flat(self) -> bool {
        bar_is_flat(self.0)
    }
    /// Breite der Leiste und der Fläche mit der Uhr, wenn sie stehen. Die Uhrzeit passt immer hinein.
    pub fn wide(self) -> i32 {
        let more = (self.height() - BAR).max(0);
        let least = match self.has(BAR_SECONDS) {
            true if more == 0 => (NORMAL.steady_width("00:00:00", self.time_size()) + 8).min(BAR_WIDE),
            true => NORMAL.steady_width("00:00:00", self.time_size()) + 8 + more / 3,
            false => 0,
        };
        (BAR_WIDE + if self.height() < BAR { self.height() - BAR } else { (self.height() - BAR) * 14 / 18 }).max(least)
    }
    /// So breit wird die Uhr höchstens, wenn alles nebeneinander steht. Sie bleibt gleich breit, egal wie spät es ist.
    pub fn flat_width(self) -> i32 {
        let size = self.time_size();
        let mut wide = NORMAL.steady_width(if self.has(BAR_SECONDS) { "00:00:00" } else { "00:00" }, size);
        if self.has(BAR_TWELVE) {
            wide += [" AM", " PM"].map(|half| NORMAL.steady_width(half, size)).into_iter().max().unwrap_or(0);
        }
        wide + if self.has(BAR_NO_DATE) { 0 } else { BETWEEN + NORMAL.steady_width("00.00.0000", self.date_size()) }
    }
    /// Länge des Platzes für die Uhr am Ende der liegenden Leiste
    pub fn clock(self) -> i32 {
        if self.is_flat() { self.flat_width() + 18 + 14 } else { CLOCK * self.time_size() / TITLE_SIZE }
    }
}
/// Wie eine Leiste sich gerade aus- oder einblendet
#[derive(Clone, Copy, Default)]
pub struct Slide {
    /// So weit ist sie gerade draußen, 0 = ganz da
    pub out: i32,
    /// Zuletzt gebraucht, und wann sie sich zuletzt ein Stück bewegt hat (0 = steht)
    used: u64,
    moved: u64,
}
#[derive(Default)]
pub struct Dock {
    pub look: Look,
    pub slides: [Slide; MOST_SCREENS],
    /// Bildschirm, dessen Leiste zuletzt benutzt wurde. Dort sind Startmenü und Kalender.
    pub here: usize,
    /// Bildschirm mit dem Zeiger, siehe `set_under`
    pub over: usize,
    /// Minute, zu der die Mitteilungen zuletzt nachgesehen haben, was abgelaufen ist
    news: u64,
    /// Hier steht gerade das Schild mit dem Namen, wenn sie steht. Wandert es weiter, muss es hier verschwinden.
    label: Rect,
}

/// Uhrzeit, wie sie überall im System steht
pub fn time_text(time: SystemTime, seconds: bool, twelve: bool) -> String {
    let [_, _, _, hour, minute, second] = time.parts();
    let seconds = if seconds { format!(":{second:02}") } else { String::new() };
    match twelve {
        false => format!("{hour:02}:{minute:02}{seconds}"),
        true => format!("{}:{minute:02}{seconds} {}", (hour + 11) % 12 + 1, if hour < 12 { "AM" } else { "PM" }),
    }
}

impl Desktop {
    /// So hoch oder breit ist sie.
    fn thick(&self) -> i32 {
        match self.dock.look {
            _ if self.has_dock() => self.dock_thick(),
            look if look.is_upright() => look.wide(),
            look => look.height(),
        }
    }
    /// Platz, den die Leiste den Fenstern auf dem ersten Bildschirm lässt
    pub fn work_area(&self) -> Rect {
        self.work_in(self.bounds)
    }
    /// Dasselbe für einen Bildschirm mit dieser Fläche. Blendet sie sich aus, bekommen die Fenster alles.
    pub fn work_in(&self, screen: Rect) -> Rect {
        let look = self.dock.look;
        let taken = if look.has(BAR_HIDES) { 0 } else { (self.thick() + 8).max(self.status_thick()) + BAR_BELOW };
        match look.side() {
            BAR_BOTTOM => Rect { bottom: (screen.bottom - taken).max(screen.top), ..screen },
            BAR_TOP => Rect { top: (screen.top + taken).min(screen.bottom), ..screen },
            BAR_LEFT => Rect { left: (screen.left + taken).min(screen.right), ..screen },
            _ => Rect { right: (screen.right - taken).max(screen.left), ..screen },
        }
    }
    /// Die nächste Leiste, die jemand benutzt, ist die auf dem Bildschirm mit dem Zeiger.
    pub fn come_here(&mut self) {
        let at = self.screen_at(self.pointer).unwrap_or(0);
        if at != self.dock.here {
            self.damage_ring();
            self.dock.here = at;
            self.damage_ring();
        }
    }
    pub fn count_screens(&self) -> usize {
        self.others.len() + 1
    }
    /// Ihr fester Platz
    #[cfg(feature = "selftest")]
    pub fn home(&self) -> Rect {
        self.home_on(self.dock.here)
    }
    pub fn home_on(&self, at: usize) -> Rect {
        let (screen, look) = (self.area_on(at), self.dock.look);
        let (near, far) = (BAR_BELOW, BAR_BELOW + self.thick());
        match look.side() {
            BAR_BOTTOM => Rect::new(screen.left + BAR_BESIDE, screen.bottom - far, screen.right - BAR_BESIDE, screen.bottom - near),
            BAR_TOP => Rect::new(screen.left + BAR_BESIDE, screen.top + near, screen.right - BAR_BESIDE, screen.top + far),
            BAR_LEFT => Rect::new(screen.left + near, screen.top + BAR_BESIDE, screen.left + far, screen.bottom - BAR_BESIDE),
            _ => Rect::new(screen.right - far, screen.top + BAR_BESIDE, screen.right - near, screen.bottom - BAR_BESIDE),
        }
    }
    /// Wo sie gerade ist
    #[cfg(feature = "selftest")]
    pub fn bar(&self) -> Rect {
        self.bar_on(self.dock.here)
    }
    pub fn bar_on(&self, at: usize) -> Rect {
        let out = self.dock.slides[at].out;
        let (x, y) = match self.dock.look.side() {
            BAR_BOTTOM => (0, out),
            BAR_TOP => (0, -out),
            BAR_LEFT => (-out, 0),
            _ => (out, 0),
        };
        self.home_on(at).moved(x, y)
    }
    /// Von ihrer inneren Kante bis zum Rand des Bildschirms
    pub fn bar_zone(&self, at: usize) -> Rect {
        let (screen, bar) = (self.area_on(at), self.bar_on(at));
        match self.dock.look.side() {
            BAR_BOTTOM => Rect { top: bar.top, ..screen },
            BAR_TOP => Rect { bottom: bar.bottom, ..screen },
            BAR_LEFT => Rect { right: bar.right, ..screen },
            _ => Rect { left: bar.left, ..screen },
        }.meet(&screen)
    }
    /// Dazu ihr Schatten und das Schild mit dem Namen
    pub fn bar_reach(&self, at: usize) -> Rect {
        let zone = self.bar_zone(at);
        let more = if self.has_dock() { self.dock_more() } else if self.dock.look.is_upright() { LABEL_MOST + LABEL_GAP } else { LABEL + LABEL_GAP + 4 };
        match self.dock.look.side() {
            _ if zone.is_empty() => zone,
            BAR_BOTTOM => Rect { top: zone.top - more, ..zone },
            BAR_TOP => Rect { bottom: zone.bottom + more, ..zone },
            BAR_LEFT => Rect { right: zone.right + more, ..zone },
            _ => Rect { left: zone.left - more, ..zone },
        }.meet(&self.area_on(at))
    }
    pub fn damage_taskbar(&mut self) {
        (0..self.count_screens()).for_each(|at| self.damage_bar(at));
    }
    fn damage_bar(&mut self, at: usize) {
        if self.has_dock() {
            return self.damage_dock(at);
        }
        let reach = self.bar_reach(at);
        if !self.dock.look.is_upright() {
            return self.damage(reach);
        }
        // Neben der Leiste liegt fast nie etwas von ihr, das ganze Stück neu zu zeichnen wäre Verschwendung.
        let zone = self.bar_zone(at);
        let near = if zone.is_empty() { zone } else { zone.grown(SHADOW).meet(&reach) };
        self.damage(near);
        self.damage_label();
    }
    pub fn damage_label(&mut self) {
        let label = self.label().map_or(Rect::default(), |(area, _)| area);
        let old = core::mem::replace(&mut self.dock.label, label);
        self.damage(old);
        self.damage(label);
    }
    /// Meldet das Schild, wenn es jetzt woanders ist als im Bild.
    pub fn renew_label(&mut self) {
        if self.label().map_or(Rect::default(), |(area, _)| area) != self.dock.label {
            self.damage_label();
        }
    }
    /// Passt etwas so breites und hohes innen neben die Leiste, mit der Mitte möglichst bei `middle`.
    pub fn beside_bar(&self, middle: i32, size: (i32, i32), away: i32) -> Rect {
        let here = self.dock.here;
        self.beside_on(here, middle, size, if self.has_dock() { self.dock_room(here, middle, away) } else { away })
    }
    pub fn beside_on(&self, at: usize, middle: i32, (width, height): (i32, i32), away: i32) -> Rect {
        let (bar, screen) = (self.home_on(at), self.area_on(at));
        let (from, to) = self.ends(&screen);
        let along = |length: i32| (middle - length / 2).min(to - BAR_BESIDE - length).max(from + BAR_BESIDE);
        let (left, top) = match self.dock.look.side() {
            BAR_BOTTOM => (along(width), bar.top - away - height),
            BAR_TOP => (along(width), bar.bottom + away),
            BAR_LEFT => (bar.right + away, along(height)),
            _ => (bar.left - away - width, along(height)),
        };
        Rect::sized(left, top, width, height)
    }
    /// Stelle entlang der Leiste
    pub fn along(&self, (x, y): (i32, i32)) -> i32 {
        if self.dock.look.is_upright() { y } else { x }
    }
    pub fn ends(&self, area: &Rect) -> (i32, i32) {
        if self.dock.look.is_upright() { (area.top, area.bottom) } else { (area.left, area.right) }
    }

    /// Startknopf und die Programme in der Reihenfolge, in der sie geöffnet wurden
    pub fn slots(&self) -> (Rect, Vec<(u32, Rect)>) {
        self.slots_on(self.dock.here)
    }
    /// Alle Fenster, die dort stehen, in dieser Reihenfolge
    pub fn listed(&self) -> Vec<u32> {
        let mut listed: Vec<u32> = self.windows.iter()
            .filter(|w| w.has(VISIBLE) && w.has(CAPTION) && w.parent == 0 && !w.away).map(|w| w.id).collect();
        listed.sort_unstable();
        listed
    }
    pub fn slots_on(&self, at: usize) -> (Rect, Vec<(u32, Rect)>) {
        if self.has_dock() {
            return self.dock_slots(at);
        }
        let (button, items) = self.cells_on(at);
        (button, items.into_iter().filter_map(|(item, area)| if let Item::Window(id) = item { Some((id, area)) } else { None }).collect())
    }
    /// Die Lupe gleich hinter dem Startknopf, wenn es kein Dock gibt
    pub fn lens_on(&self, at: usize) -> Rect {
        let (button, own) = (self.slots_on(at).0, self.dock.look.cell());
        if self.dock.look.is_upright() { button.moved(0, own) } else { button.moved(own, 0) }
    }
    /// Dazu, was angeheftet ist, und am Ende die Programme, die gerade erst starten, siehe `bar_items`
    pub fn cells_on(&self, at: usize) -> (Rect, Vec<(Item, Rect)>) {
        let (bar, look, items) = (self.bar_on(at), self.dock.look, self.bar_items());
        let (begin, end) = self.ends(&bar);
        // Hinter dem Startknopf steht die Lupe.
        let (first, last) = (begin + look.first() + look.cell() + 6, self.ends(&self.tray_on(at)).0);
        // In 1/256 Symbolen, denn neue schieben sich erst hinein.
        let count = items.iter().map(|item| item.1).sum::<i32>();
        let (own, inset) = (look.cell(), look.inset());
        let length = ((last - first) * 256 / count.max(256)).min(own);
        let all = count * length / 256;
        // Wird es eng, rücken sie von der Mitte weg, aber nie über den Startknopf.
        let centered = |all: i32, least: i32| ((begin + end - all) / 2).min(last - all).max(least);
        let (button, left) = match look.0 & BAR_ORDER {
            BAR_APART => (begin + 4, centered(all, first)),
            BAR_MIDDLE => {
                let button = centered(2 * own + all, begin + 4);
                (button, button + 2 * own)
            }
            _ => (begin + 4, begin + 4 + 2 * own),
        };
        let cell = |at: i32, length: i32| match look.is_upright() {
            false => Rect::sized(at + 2, bar.top + inset, length - 4, bar.height() - 2 * inset),
            true => Rect::sized(bar.left + 6, at + 2, bar.width() - 12, length - 4),
        };
        if length <= 8 {
            return (cell(button, own), Vec::new());
        }
        let mut next = left * 256;
        let items = items.into_iter().map(|(item, wide)| {
            let from = next;
            next += wide * length;
            (item, cell(from / 256, (next / 256 - from / 256).max(4)))
        }).collect();
        (cell(button, own), items)
    }
    /// Was sich an dieser Stelle in der Leiste anklicken lässt
    pub fn hit_bar(&self, x: i32, y: i32) -> Option<Hit> {
        if self.has_dock() {
            return self.hit_dock((x, y));
        }
        let screen = self.screen_at((x, y))?;
        if !self.bar_zone(screen).contains(x, y) {
            return None;
        }
        let at = self.along((x, y));
        let within = |area: &Rect| {
            let (from, to) = self.ends(area);
            (from..to).contains(&at)
        };
        let (button, items) = self.cells_on(screen);
        let corner = self.dock.look.0 & BAR_ORDER != BAR_MIDDLE && at < self.ends(&self.bar_on(screen)).0 + self.dock.look.first();
        Some(match items.iter().enumerate().find(|(_, (item, area))| !matches!(item, Item::Passing(_)) && within(area)) {
            _ if corner || within(&button) => Hit::Start,
            _ if within(&self.lens_on(screen)) => Hit::Search,
            Some((_, (Item::Window(id), _))) => Hit::Taskbar(*id),
            Some((i, _)) => Hit::Dock(i as u8),
            None if at >= self.ends(&self.clock_on(screen)).0 => Hit::Clock,
            None if at >= self.ends(&self.signs_on(screen)).0 => Hit::Status,
            None if at >= self.ends(&self.agents_on(screen)).0 => Hit::Agents,
            None => self.hit_tray(screen, at).unwrap_or(Hit::Bar),
        })
    }

    /// Zeilen der Uhr: Text, Größe und Farbe
    pub fn clock_lines(&self, inks: &Inks) -> Vec<(String, i32, Color)> {
        let look = self.dock.look;
        let now = SystemTime(self.second * 10_000_000).local();
        let time = time_text(now, look.has(BAR_SECONDS), look.has(BAR_TWELVE));
        let [year, month, day, ..] = now.parts();
        let mut lines = Vec::new();
        match time.split_once(' ').filter(|_| look.is_upright()) {
            Some((time, half)) => lines.extend([time, half].map(|text| (text.into(), look.time_size(), inks.ink))),
            None if self.timer.is_empty() || look.is_upright() => lines.push((time, look.time_size(), inks.ink)),
            None => lines.push((format!("{}  ·  {time}", self.timer), look.time_size(), inks.ink)),
        }
        if look.is_upright() && !self.timer.is_empty() {
            lines.insert(0, (self.timer.clone(), look.date_size(), inks.ink));
        }
        if !look.has(BAR_NO_DATE) {
            lines.push((if look.is_upright() { format!("{day:02}.{month:02}.") } else { format!("{day:02}.{month:02}.{year}") }, look.date_size(), inks.second));
        }
        lines
    }
    /// Höhe und Breite dieser Zeilen, in einer niedrigen Leiste stehen sie nebeneinander.
    pub fn clock_size(&self, lines: &[(String, i32, Color)]) -> (i32, i32) {
        let (wide, high) = (lines.iter().map(|line| NORMAL.steady_width(&line.0, line.1)), lines.iter().map(|line| NORMAL.line(line.1)));
        if self.dock.look.is_flat() {
            (high.max().unwrap_or(0), wide.sum::<i32>() + BETWEEN * (lines.len() as i32 - 1).max(0))
        } else {
            (high.sum(), wide.max().unwrap_or(0))
        }
    }
    /// Schreibt sie ab `top`, am Ende rechts bei `right`. Steht die Leiste, kommt jede in die Mitte von `area`.
    pub fn clock_into(&self, canvas: &mut Canvas, cache: &mut TextCache, area: &Rect, (mut right, mut top): (i32, i32), lines: Vec<(String, i32, Color)>) {
        let look = self.dock.look;
        for (text, size, color) in lines {
            let width = NORMAL.steady_width(&text, size);
            let x = if look.is_upright() { (area.left + area.right - width) / 2 } else { right - width };
            canvas.steady_text(cache, &NORMAL, size, x, top, &text, color);
            if look.is_flat() { right = x - BETWEEN } else { top += NORMAL.line(size) }
        }
    }
    /// Platz der Uhr am Ende der Leiste
    #[cfg(feature = "selftest")]
    pub fn clock_area(&self) -> Rect {
        self.clock_on(self.dock.here)
    }
    pub fn clock_on(&self, at: usize) -> Rect {
        if self.has_dock() {
            return self.status_on(at);
        }
        let (bar, look) = (self.bar_on(at), self.dock.look);
        let count = self.count_wide();
        if !look.is_upright() {
            let wide = match (count, self.timer.is_empty()) {
                (0, true) => 0,
                (0, false) => self.clock_wide() + 18 + 10,
                _ => self.clock_wide() + COUNT_AWAY + count + 18 + 10,
            };
            return Rect { left: bar.right - wide.max(look.clock()), ..bar };
        }
        let line = NORMAL.line(look.time_size()) * if look.has(BAR_TWELVE) { 2 } else { 1 };
        let above = if count == 0 { 0 } else { COUNT + COUNT_GAP } + if self.timer.is_empty() { 0 } else { NORMAL.line(look.date_size()) };
        Rect { top: bar.bottom - 28 - line - above - if look.has(BAR_NO_DATE) { 0 } else { NORMAL.line(look.date_size()) }, ..bar }
    }
    /// Platz des Zeichens daneben, wenn sie steht, darüber
    pub fn signs_on(&self, at: usize) -> Rect {
        if self.has_dock() {
            return self.dock_signs(at);
        }
        let (clock, long) = (self.clock_on(at), self.net_size() + 18 + self.layout_long() + self.sound_long());
        if self.dock.look.is_upright() { Rect { top: clock.top - long, bottom: clock.top, ..clock } } else { Rect { left: clock.left - long, right: clock.left, ..clock } }
    }
    /// Das Zeichen für das Netz, wenn es kein Dock gibt
    pub fn bar_net(&self, at: usize) -> Rect {
        let (signs, side, long) = (self.signs_on(at), self.net_size(), self.layout_long());
        let sound = self.sound_long();
        let own = if self.dock.look.is_upright() { Rect { top: signs.top + long, bottom: signs.bottom - sound, ..signs } } else { Rect { left: signs.left + long, right: signs.right - sound, ..signs } };
        Rect::sized((own.left + own.right - side) / 2, (own.top + own.bottom - side) / 2, side, side)
    }
    /// So viel Platz braucht davor das Kürzel des Tastaturlayouts, entlang der Leiste.
    pub fn layout_long(&self) -> i32 {
        let size = self.dock.look.time_size();
        self.layout.map_or(0, |text| if self.dock.look.is_upright() { NORMAL.line(size) + 4 } else { NORMAL.width(text, size) + 8 })
    }
    /// Schreibt es vor das Zeichen für das Netz.
    pub fn layout_into(&self, canvas: &mut Canvas, cache: &mut TextCache, net: &Rect, ink: Color) {
        let (Some(text), size) = (self.layout, self.dock.look.time_size()) else { return };
        let (wide, high) = (NORMAL.width(text, size), NORMAL.line(size));
        let (left, top) = if self.dock.look.is_upright() { ((net.left + net.right - wide) / 2, net.top - high - 4) } else { (net.left - wide - 8, (net.top + net.bottom - high) / 2) };
        canvas.text(cache, &NORMAL, size, left, top, text, ink);
    }
    /// Nach jeder Taste und jede Sekunde: Gilt noch das Layout, das dort steht?
    pub fn renew_layout(&mut self) {
        // Auch das Programm vorn soll es wissen, bevor die nächste Taste kommt. Die anderen erfahren es, wenn sie nach vorn kommen.
        let (layout, active, open) = (layouts::current(), self.active, self.lock.is_none());
        if let Some(window) = self.window(active).filter(|window| open && window.layout != layout.id) {
            window.layout = layout.id;
            self.send(active, WM_INPUTLANGCHANGE, 0, layout.hkl().into());
        }
        let new = layouts::sign();
        if new != self.layout {
            // Die Fläche ändert ihre Größe.
            self.damage_taskbar();
            self.damage_layout();
            self.layout = new;
            self.damage_layout();
            self.damage_taskbar();
        }
    }
    /// Platz für das Zeichen der KI-Agenten und wie viele es sind. Läuft keiner, ist er leer.
    pub fn agents_on(&self, at: usize) -> Rect {
        if self.has_dock() {
            return self.dock_agents(at);
        }
        let (signs, long) = (self.signs_on(at), self.agents_long());
        if self.dock.look.is_upright() { Rect { top: signs.top - long, bottom: signs.top, ..signs } } else { Rect { left: signs.left - long, right: signs.left, ..signs } }
    }
    /// Länge davon entlang der Leiste
    pub fn agents_long(&self) -> i32 {
        let side = self.net_size();
        match self.agents.len() {
            0 => 0,
            _ if self.dock.look.is_upright() => side + 2 + NORMAL.line(self.dock.look.time_size()) + 16,
            count => side + 6 + NORMAL.width(&format!("{count}"), self.dock.look.time_size()) + 24,
        }
    }
    pub fn agents_into(&self, canvas: &mut Canvas, cache: &mut TextCache, at: usize, inks: &Inks) {
        let area = self.agents_on(at);
        if area.is_empty() {
            return;
        }
        let open = self.shows_agents() && self.dock.here == at;
        // Es ist immer hinterlegt: Dass einer arbeitet, soll auffallen.
        let shown = if self.dock.look.is_upright() { Rect { left: area.left + 6, right: area.right - 6, top: area.top + 2, bottom: area.bottom - 2 } } else {
            let inset = self.dock.look.inset().min(area.height() / 6).max(4);
            Rect { left: area.left + 2, right: area.right - 2, top: area.top + inset, bottom: area.bottom - inset }
        };
        plate(canvas, &shown, 10, if open || self.is_over(Hit::Agents, at) { inks.hover } else { inks.plate });
        let (side, size, count) = (self.net_size(), self.dock.look.time_size(), format!("{}", self.agents.len()));
        let (line, wide) = (NORMAL.line(size), NORMAL.width(&count, size));
        let (x, y) = ((area.left + area.right) / 2, (area.top + area.bottom) / 2);
        if self.dock.look.is_upright() {
            let top = y - (side + 2 + line) / 2;
            sign::sign(canvas, sign::BUBBLE, x - side / 2, top, side, inks.ink);
            canvas.text(cache, &NORMAL, size, x - wide / 2, top + side + 2, &count, inks.ink);
        } else {
            let left = x - (side + 6 + wide) / 2;
            sign::sign(canvas, sign::BUBBLE, left, y - side / 2, side, inks.ink);
            canvas.text(cache, &NORMAL, size, left + side + 6, y - line / 2, &count, inks.ink);
        }
    }
    /// Breite ihrer längsten Zeile, oder aller nebeneinander
    pub fn clock_wide(&self) -> i32 {
        self.clock_size(&self.clock_lines(&Inks::MILK)).1
    }
    pub fn damage_clocks(&mut self) {
        (0..self.count_screens()).for_each(|at| self.damage(self.clock_on(at).join(&self.signs_on(at)).join(&self.agents_on(at)).join(&self.tray_on(at))));
    }
    /// Die Sekunde ist um. Neu gezeichnet wird nur, was sie zeigt.
    pub fn show_second(&mut self) {
        self.renew_layout();
        if self.lock.is_some() {
            return;
        }
        if self.dock.look.has(BAR_SECONDS) {
            self.damage_clocks();
        }
        if self.second / 60 != self.dock.news {
            self.dock.news = self.second / 60;
            self.renew_news();
            control::want();
        }
        if self.control().is_some() {
            control::want();
        }
        self.damage_calendar_time();
    }
    /// Wann sich eine sichtbare Uhr das nächste Mal ändert, wenn sie Sekunden zeigt
    pub fn animate_clock(&self) -> Option<u64> {
        let shows = self.dock.look.has(BAR_SECONDS) && (0..self.count_screens()).any(|at| !self.bar_zone(at).is_empty()) || self.has_calendar() || self.control().is_some();
        (shows && self.lock.is_none()).then(|| time::now() + (10_000_000 - SystemTime::now().0 % 10_000_000) * 100)
    }

    /// Bringt die Restzeit in der Leiste auf den Stand von jetzt. Liefert, wann die nächste Sekunde um ist.
    pub fn animate_timer(&mut self) -> Option<u64> {
        let (text, next, [quiet, calm], evening, why) = crate::alarm::look(|clock, now| {
            let (first, focus) = (clock.timers.iter().filter(|timer| timer.is_running()).map(|timer| timer.left(now)).min(), &clock.focus);
            // Ein Timer läuft nebenbei und ist meistens früher um, der Fokus steht da, wenn es sonst keinen gibt.
            let first = first.or_else(|| focus.is_running().then(|| focus.left(now))).filter(|_| clock.options.in_bar);
            let (text, next) = first.map_or((String::new(), None), |left| (uhrwerk::left_text(left), Some(left % uhrwerk::SECOND + 1)));
            let wall = SystemTime::now().local().0 / 10_000_000;
            let evening = clock.care.is_evening(wall);
            let [quiet, calm] = [focus.quiet, focus.calm].map(|on| on && focus.works());
            let why = if quiet { "Solange du im Fokus bist" } else if evening { "Du hast Feierabend" } else if clock.care.span(wall).is_some() { "Es ist Fokuszeit" } else { "" };
            (text, next, [!why.is_empty(), calm], evening, why)
        });
        self.follow_evening(evening, why);
        self.follow_focus(quiet, calm && self.lock.is_none());
        if self.lock.is_none() {
            self.set_timer(text);
        }
        let next = next.into_iter().chain(self.renew_counts()).min();
        next.filter(|_| self.lock.is_none()).map(|next| time::now() + next * MILLISECOND)
    }
    pub fn set_timer(&mut self, text: String) {
        if text == self.timer {
            return;
        }
        // Alle Ziffern sind gleich breit, meistens ändert sich also nur die Uhr selbst.
        let moves = text.len() != self.timer.len();
        if moves { self.damage_taskbar() } else { self.damage_clocks() }
        self.timer = text;
        if moves { self.damage_taskbar() } else { self.damage_clocks() }
    }

    /// Will der Benutzer weniger Bewegung?
    pub fn is_calm(&self) -> bool {
        self.dock.look.has(BAR_CALM)
    }
    /// Stellt die Leiste um. Fenster rücken dorthin, wo jetzt Platz ist.
    pub fn set_bar(&mut self, look: Look) {
        const EASY: u32 = BAR_CALM | BAR_NO_PILL | BAR_UNLOCK | BAR_PACE;
        if look == self.dock.look {
            return;
        }
        if (look.0 ^ self.dock.look.0) & !EASY != 0 {
            self.place_bar(|own| own.dock.look = look);
        } else {
            // Davon rückt nichts, also bleibt auch offen, was offen ist.
            self.dock.look = look;
            if look.has(BAR_CALM) {
                self.end_motions();
                self.end_flights();
            }
            self.damage_popup();
            self.tell_setting(0);
        }
        if look.has(BAR_NO_PILL) {
            self.drop_pills(|_| true, news::Event::Late, false);
        }
    }
    pub fn set_dock(&mut self, set: dock::Set) {
        if set != self.row.set {
            self.place_bar(|own| own.row.set = set);
        }
    }
    fn place_bar(&mut self, change: impl FnOnce(&mut Self)) {
        self.close_start();
        self.close_popup();
        self.end_motions();
        let before: Vec<Rect> = (0..self.count_screens()).map(|at| self.work_on(at)).collect();
        self.damage_taskbar();
        self.damage_notice();
        self.damage_pills();
        self.end_flights();
        self.panes.clear();
        change(self);
        self.dock = Dock { look: self.dock.look, slides: [Slide { used: time::now(), ..Default::default() }; MOST_SCREENS], ..Default::default() };
        self.damage_taskbar();
        self.damage_notice();
        self.damage_pills();
        let same = self.work_area() == before[0];
        for id in self.windows.iter().filter(|w| !same && !w.has(POPUP) && !w.is_backdrop()).map(|w| w.id).collect::<Vec<_>>() {
            let Some(window) = self.find(id) else { continue };
            let screen = self.screen_of(&window.frame);
            let (work, new) = (before[screen], self.work_on(screen));
            let (frame, style, least) = (window.frame, window.style, window.smallest);
            // Reicht für eines der Speicher nicht, bleibt es, wo es ist.
            let _ = if window.has(MAXIMIZED) {
                self.reshape(id, new, style)
            } else if let Some(zone) = Zone::of(&frame, &work, least) {
                self.set_frame(id, zone.fit(&new, least))
            } else {
                // Nur was sonst hinter der Leiste läge, rückt weg.
                let left = frame.left.min((new.right - frame.width()).max(frame.left.min(new.right - 60))).max(if frame.left >= work.left { new.left } else { frame.left });
                let top = frame.top.min((new.bottom - TITLE_BAR).max(new.top)).max(new.top);
                if (left, top) == (frame.left, frame.top) { Ok(()) } else { self.set_frame(id, Rect::sized(left, top, frame.width(), frame.height())) }
            };
        }
        // SPI_SETWORKAREA
        self.tell_setting(if same { 0 } else { 0x2f });
        self.look();
    }
    /// WM_SETTINGCHANGE an alle Fenster
    pub fn tell_setting(&self, what: u64) {
        self.windows.iter().filter(|w| w.owner.is_some()).for_each(|w| self.send(w.id, 0x1a, what, 0));
    }
    /// Schiebt sie hinaus, wenn sie sich ausblenden soll und niemand sie braucht, und wieder herein. Liefert, wann das nächste Bild fällig ist.
    pub fn animate_bar(&mut self) -> Option<u64> {
        if self.lock.is_some() || self.ask.is_some() {
            self.settle_launches();
            self.settle_pins();
            self.end_flights();
            return None;
        }
        let pins = self.animate_pins();
        let launches = self.animate_launches();
        let dock = if self.has_dock() { self.animate_dock() } else { self.animate_flights() };
        if !self.has_dock() && (self.dock.look.icon() != ICON_SIDE || self.has_pins()) {
            self.fetch_icons();
        }
        let net = self.animate_net();
        (0..self.count_screens()).filter_map(|at| self.slide_bar(at)).chain(pins).chain(launches).chain(dock).chain(net).min()
    }
    fn slide_bar(&mut self, at: usize) -> Option<u64> {
        let (look, now) = (self.dock.look, time::now());
        let hides = look.has(BAR_HIDES);
        let full = self.is_full(at);
        let needed = at == self.dock.here && (self.start.open && !self.start.is_spot() || self.popup_at_bar()) || !full && (!hides || self.is_at_bar(at) || self.moves_pin());
        if needed {
            self.dock.slides[at].used = now;
        }
        let most = self.thick() + BAR_BELOW + SHADOW;
        let goal = if needed || !full && now < self.dock.slides[at].used + STAY { 0 } else { most };
        let slide = &mut self.dock.slides[at];
        if slide.out == goal {
            slide.moved = 0;
            return (goal == 0 && !needed).then_some(slide.used + STAY);
        }
        let before = core::mem::replace(&mut slide.moved, now);
        if before != 0 {
            let by = if look.has(BAR_CALM) || full { most } else { ((now - before).min(SLIDE) * most as u64 / SLIDE).max(1) as i32 };
            self.damage_bar(at);
            let out = self.dock.slides[at].out;
            self.dock.slides[at].out = if goal == 0 { (out - by).max(0) } else { (out + by).min(most) };
            self.damage_bar(at);
            self.look();
        }
        Some(now + SECOND / 60)
    }
    /// Füllt das Programm vorn diesen Bildschirm ganz aus, ohne Titelleiste? Dann stört die Leiste dort nur, wie bei Windows.
    /// Der Schreibtisch selbst zählt nicht.
    pub fn is_full(&self, at: usize) -> bool {
        let screen = self.area_on(at);
        // Fragt es in einem eigenen Fenster davor etwas, füllt es ihn immer noch.
        core::iter::successors(self.find(self.active), |window| self.find(window.parent)).take(MAX_OWN_WINDOWS)
            .any(|window| window.is_shown() && (!window.has(CAPTION) || window.has(PLAIN)) && !window.is_backdrop() && window.frame.meet(&screen) == screen)
    }
    /// Zeiger auf der Leiste oder ganz am Rand, dort kommt sie wieder hervor. Wer gerade etwas zieht, meint sie nicht.
    fn is_at_bar(&self, at: usize) -> bool {
        let ((x, y), screen) = (self.pointer, self.area_on(at));
        let edge = match self.dock.look.side() {
            BAR_BOTTOM => y >= screen.bottom - 1,
            BAR_TOP => y == screen.top,
            BAR_LEFT => x == screen.left,
            _ => x >= screen.right - 1,
        };
        self.bar_zone(at).contains(x, y) || edge && screen.contains(x, y) && self.buttons == 0 && self.capture == 0
    }

    /// Ist der Zeiger gerade hier in der Leiste dieses Bildschirms?
    pub fn is_over(&self, hit: Hit, at: usize) -> bool {
        self.under == hit && self.screen_at(self.pointer) == Some(at) && !self.moves_pin()
    }
    pub fn taskbar_into(&self, canvas: &mut Canvas, cache: &mut TextCache, at: usize) {
        if self.bar_zone(at).is_empty() {
            return;
        }
        // Schatten und Schild bleiben auf ihrem Bildschirm.
        let canvas = &mut canvas.clipped(&self.area_on(at));
        if self.has_dock() {
            self.dock_into(canvas, cache, at);
            return self.label_into(canvas, cache, at);
        }
        let (bar, look, inks) = (self.bar_on(at), self.dock.look, self.inks(at, 0));
        self.bar_face_into(canvas, at, 0, bar, 48);
        let (button, items) = self.cells_on(at);
        self.button_into(canvas, &button, at);
        let lens = self.lens_on(at);
        if self.start.is_spot() && self.dock.here == at || self.is_over(Hit::Search, at) {
            plate(canvas, &lens, 10, inks.hover);
        }
        let side = look.icon() - 2;
        grafik::sign::sign(canvas, grafik::sign::LENS, (lens.left + lens.right - side) / 2, (lens.top + lens.bottom - side) / 2, side, inks.ink);
        // What is being dragged lies above everything else.
        let (shifts, parts) = (self.shifts(), self.bar_items());
        let mut shown: Vec<(usize, Item, Rect, bool)> = items.into_iter().enumerate().map(|(i, (item, area))| {
            let (shift, held) = match &item {
                Item::Window(id) => {
                    let path = self.find(*id).map(dock::path_of).unwrap_or_default();
                    (shifts.of_window(*id, &path), shifts.is_held(&path))
                }
                Item::Pinned(path) | Item::Passing(path) => (shifts.of_program(path), shifts.is_held(path)),
            };
            let by = (shift + 128).div_euclid(256);
            (i, item, if look.is_upright() { area.moved(0, by) } else { area.moved(by, 0) }, held)
        }).collect();
        shown.sort_by_key(|one| one.3);
        for (i, item, area, held) in shown {
            let (id, window) = match item {
                Item::Window(id) => match self.find(id) {
                    Some(window) => (id, window),
                    None => continue,
                },
                Item::Pinned(path) | Item::Passing(path) => {
                    if held || self.is_over(Hit::Dock(i as u8), at) {
                        plate(canvas, &area, 10, inks.hover);
                    }
                    self.waiting_into(canvas, cache, (&path, parts.get(i).map_or(256, |one| one.1)), &area, &inks);
                    continue;
                }
            };
            // Ein Dialog gehört zu seinem Fenster.
            let active = self.active == id || self.find(self.active).is_some_and(|w| w.parent == id);
            if active || held || self.is_over(Hit::Taskbar(id), at) {
                plate(canvas, &area, 10, if active { inks.plate } else { inks.hover });
            }
            // Der Strich steht am Rand des Bildschirms, das Symbol rückt etwas davon weg.
            let (x, y) = ((area.left + area.right) / 2, (area.top + area.bottom) / 2);
            let long = if active || window.alert { 18 } else { 6 };
            let side = look.icon();
            let away = (area.height() - side - 5) * 5 / 9;
            let (place, mark) = match look.side() {
                BAR_BOTTOM => ((x - side / 2, area.top + away), Rect::sized(x - long / 2, area.bottom - 5, long, 3)),
                BAR_TOP => ((x - side / 2, area.bottom - away - side), Rect::sized(x - long / 2, area.top + 2, long, 3)),
                BAR_LEFT => ((x - side / 2, y - side / 2), Rect::sized(area.left + 3, y - long / 2, 3, long)),
                _ => ((x - side / 2, y - side / 2), Rect::sized(area.right - 6, y - long / 2, 3, long)),
            };
            // Ist es gerade erst gekommen, geht sein letzter Hüpfer noch zu Ende.
            let up = self.window_hop(id) * bar_hop(1) / 256;
            let (place, area) = (self.inward(&Rect::sized(place.0, place.1, side, side), up), area.join(&self.inward(&area, up)));
            let (place, canvas) = ((place.left, place.top), &mut *canvas);
            // Das Symbol des Fensters ist klein. In anderer Größe wäre es unscharf, dann nimmt sie das große aus der Datei.
            if side == ICON_SIDE || !self.large_icon_into(&mut canvas.clipped(&area), window, Rect::sized(place.0, place.1, side, side)) {
                icon_into(&mut canvas.clipped(&area), cache, &window.icon, side, &window.title, window.owner.is_none(), self.tint, place);
            }
            match active {
                true => self.mark_into(canvas, self.scale.rect(&mark)),
                false if window.alert => canvas.rounded(&mark, 2, ALERT),
                false => plate(canvas, &mark, 2, inks.dot),
            }
        }
        let (clock, lines) = (self.clock_on(at), self.clock_lines(&inks));
        if self.is_over(Hit::Clock, at) || self.has_calendar() && self.dock.here == at {
            let shown = clock.grown(-look.inset());
            plate(canvas, &shown, 10, inks.hover);
        }
        let (signs, side, long) = (self.signs_on(at), self.net_size(), self.layout_long() + self.sound_long());
        if self.is_over(Hit::Status, at) || self.control().is_some() && !self.shows_agents() && !self.shows_tray() && self.dock.here == at {
            let (x, y) = ((signs.left + signs.right) / 2, (signs.top + signs.bottom) / 2);
            // Ungefähr quadratisch, in einer hohen Leiste würde daraus sonst ein Turm.
            let half = (side / 2 + 8).min(signs.height().min(signs.width()) / 2 - 1);
            let (wide, high) = if look.is_upright() { (half, half + long / 2) } else { (half + long / 2, half) };
            plate(canvas, &Rect::new(x - wide, y - high, x + wide, y + high), 10, inks.hover);
        }
        let net = self.bar_net(at);
        self.net_into(canvas, &net, inks.ink);
        self.sound_into(canvas, &net, inks.ink);
        self.layout_into(canvas, cache, &net, inks.ink);
        self.agents_into(canvas, cache, at, &inks);
        self.tray_into(canvas, cache, at, &inks);
        let (high, wide) = self.clock_size(&lines);
        let mut top = (clock.top + clock.bottom - high) / 2;
        let count = self.count_wide();
        if count > 0 {
            let place = if look.is_upright() {
                top += (COUNT + COUNT_GAP) / 2;
                ((clock.left + clock.right) / 2, top - COUNT_GAP - COUNT / 2)
            } else {
                (clock.right - 18 - wide - COUNT_AWAY - count / 2, (clock.top + clock.bottom) / 2)
            };
            self.count_into(canvas, cache, place, &inks);
        }
        self.clock_into(canvas, cache, &clock, (clock.right - 18, top), lines);
        self.label_into(canvas, cache, at);
    }
    /// The icon of a program without a window: pinned, or it is just starting. Then it hops. `wide`: how far it has grown, up to 256
    fn waiting_into(&self, canvas: &mut Canvas, cache: &mut TextCache, (path, wide): (&str, i32), area: &Rect, inks: &Inks) {
        let look = self.dock.look;
        let ([up, aside], line) = self.launch_pose(path);
        let side = look.icon();
        let (mut x, mut y) = ((area.left + area.right) * 128, (area.top + area.bottom) * 128);
        // Dieselbe Stelle wie bei einem Fenster, nur in 1/256 Punkten
        let lift = (area.height() - side) * 128 - (area.height() - side - 5) * 5 / 9 * 256;
        let up = up * bar_hop(256) / 256;
        match look.side() {
            BAR_BOTTOM => (x, y) = (x + aside, y - lift - up),
            BAR_TOP => (x, y) = (x + aside, y + lift + up),
            BAR_LEFT => (x, y) = (x + up, y + aside),
            _ => (x, y) = (x - up, y + aside),
        }
        let half = side * wide / 2;
        self.app_into(canvas, cache, path, None, [x - half, y - half, x + half, y + half]);
        let Some(line) = line.filter(|_| wide == 256) else { return };
        let (x, y) = ((area.left + area.right) * 128, (area.top + area.bottom) * 128);
        let mark = |from: i32, to: i32| self.real_spot(match look.side() {
            BAR_BOTTOM => [x + from, (area.bottom - 5) * 256, x + to, (area.bottom - 2) * 256],
            BAR_TOP => [x + from, (area.top + 2) * 256, x + to, (area.top + 5) * 256],
            BAR_LEFT => [(area.left + 3) * 256, y + from, (area.left + 6) * 256, y + to],
            _ => [(area.right - 6) * 256, y + from, (area.right - 3) * 256, y + to],
        });
        self.launch_line_into(canvas, mark, line, inks);
    }
    /// Bunter Strich unter dem Fenster, das vorn ist, `line` in echten Punkten
    pub fn mark_into(&self, canvas: &mut Canvas, line: Rect) {
        self.pale_mark_into(canvas, line, 255);
    }
    pub fn pale_mark_into(&self, canvas: &mut Canvas, line: Rect, alpha: u32) {
        self.rainbow_into(canvas, line, alpha, self.dock.look.is_upright());
    }
    /// Ein Strich in allen Farben, oder in der eigenen
    pub fn rainbow_into(&self, canvas: &mut Canvas, line: Rect, alpha: u32, upright: bool) {
        let mut path = Path::default();
        path.pill(line);
        let mut canvas = canvas.real();
        let mask = path.fill(&canvas.visible());
        canvas.rows(&mask.bounds, |y, first, row| {
            let cover = &mask.row(y)[(first - mask.bounds.left) as usize..];
            for ((x, pixel), &cover) in (first..).zip(row).zip(cover) {
                let (at, length) = if upright { (y - line.top, line.height()) } else { (x - line.left, line.width()) };
                let color = self.tint.unwrap_or_else(|| rainbow(i64::from(at) * 5 * 256 / i64::from(length - 1).max(1)));
                *pixel = mix(*pixel, color, u32::from(cover) * alpha / 255);
            }
        });
    }
    /// In der Leiste stehen nur Symbole, der Name kommt unter dem Zeiger dazu.
    fn label(&self) -> Option<(Rect, String)> {
        if self.under == Hit::Status && self.popup.is_none() && !self.start.open {
            let at = self.screen_at(self.pointer)?;
            let [title, text] = self.net_label();
            let width = BOLD.width(&title, TITLE_SIZE).max(NORMAL.width(&text, TITLE_SIZE)).min(LABEL_MOST - 24) + 24;
            let sign = if self.has_dock() { self.dock_net(at) } else { self.bar_net(at) };
            return Some((self.beside_on(at, self.along(((sign.left + sign.right) / 2, (sign.top + sign.bottom) / 2)), (width, LABEL + NORMAL.line(TITLE_SIZE)), LABEL_GAP), format!("{title}\n{text}")));
        }
        if let (Hit::Tray(key), true, false) = (self.under, self.popup.is_none(), self.start.open || self.tray.used) {
            let (at, [title, text]) = (self.screen_at(self.pointer)?, self.tray_label(key));
            let width = BOLD.width(&title, TITLE_SIZE).max(NORMAL.width(&text, TITLE_SIZE)).min(LABEL_MOST - 24) + 24;
            let more = if text.is_empty() { 0 } else { NORMAL.line(TITLE_SIZE) };
            return Some((self.beside_on(at, self.along(self.tray_cell_middle(key, at)?), (width, LABEL + more), LABEL_GAP), format!("{title}\n{text}").trim_end().into()));
        }
        if self.has_dock() {
            return self.dock_label();
        }
        let screen = self.screen_at(self.pointer)?;
        if self.under == Hit::Search && self.popup.is_none() && !self.start.open {
            let lens = self.lens_on(screen);
            let middle = self.along(((lens.left + lens.right) / 2, (lens.top + lens.bottom) / 2));
            return Some((self.beside_on(screen, middle, (NORMAL.width("Suchen", TITLE_SIZE) + 24, LABEL), LABEL_GAP), "Suchen".into()));
        }
        let (at, title) = match self.under {
            _ if self.moves_pin() => return None,
            Hit::Taskbar(id) => {
                let at = self.bar_items().iter().position(|item| item.0 == Item::Window(id))?;
                (at, self.find(id).filter(|w| !w.title.is_empty())?.title.clone())
            }
            Hit::Dock(i) if self.popup.is_none() => (i.into(), self.start.name_of(&self.slot_program(self.under)?.0)),
            _ => return None,
        };
        let (_, item) = self.cells_on(screen).1.into_iter().nth(at)?;
        let width = NORMAL.width(&title, TITLE_SIZE).min(LABEL_MOST - 24);
        let middle = self.along(((item.left + item.right) / 2, (item.top + item.bottom) / 2));
        Some((self.beside_on(screen, middle, (width + 24, LABEL), LABEL_GAP), title))
    }
    fn label_into(&self, canvas: &mut Canvas, cache: &mut TextCache, at: usize) {
        let Some((area, title)) = self.label().filter(|_| self.screen_at(self.pointer) == Some(at)) else { return };
        canvas.field(&area, CONTROL_RADIUS, tone(BORDER), tone(SURFACE));
        let y = area.top + (LABEL - NORMAL.line(TITLE_SIZE)) / 2;
        let (first, second) = title.split_once('\n').filter(|_| area.height() > LABEL).unwrap_or((&title, ""));
        canvas.text_within(cache, if second.is_empty() { &NORMAL } else { &BOLD }, TITLE_SIZE, area.left + 12, y, area.width() - 24, first, tone(INK));
        canvas.text_within(cache, &NORMAL, TITLE_SIZE, area.left + 12, y + NORMAL.line(TITLE_SIZE), area.width() - 24, second, tone(MUTED));
    }
}

/// In der Leiste ist weniger Platz als im Dock, dort hüpft es 14 Punkte hoch.
fn bar_hop(up: i32) -> i32 {
    up * 14 / grafik::motion::HOP
}

/// Auch ohne Dock bewegen sich Fenster beim Verkleinern, Vergrößern und Anordnen, und danach ist nichts davon übrig.
#[cfg(feature = "selftest")]
fn glides(d: &mut Desktop, id: u32) {
    d.set_bar(Look::default());
    // Die Prüfung davor lässt es vergrößert zurück, dann gäbe es nichts zu bewegen.
    let filled = d.find(id).unwrap().has(MAXIMIZED);
    d.fill(id, false);
    let (screen, before) = (d.bounds(), d.find(id).unwrap().frame);
    let old = Rect { right: before.right - 200, bottom: before.bottom - 150, ..before };
    d.set_frame(id, old).unwrap();
    let settle = |d: &mut Desktop, what: &str| {
        let w = d.find(id).unwrap();
        assert!(w.flying || !w.is_shown(), "{what}: keine Bewegung");
        for step in 0..40 {
            d.age_flights();
            let next = d.animate_flights();
            if step == 2 || step == 9 || next.is_none() {
                d.paint();
                assert_eq!(d.stale(&screen), None, "{what}: etwas bleibt stehen");
            }
            if next.is_none() {
                return assert!(!d.find(id).unwrap().flying, "{what}: das Fenster fehlt");
            }
        }
        panic!("{what}: kommt nicht zur Ruhe");
    };
    d.end_flights();
    d.activate(id);
    d.maximize(id, true);
    // Für Klicks ist es sofort da.
    assert!(d.find(id).unwrap().frame == d.work_area());
    settle(d, "Vergrößern");
    d.maximize(id, false);
    d.age_flights();
    d.animate_flights();
    d.maximize(id, true);
    settle(d, "Umkehren");
    d.maximize(id, false);
    settle(d, "Zurück");
    assert!(d.find(id).unwrap().frame == old);
    d.minimize(id);
    settle(d, "Verkleinern");
    d.restore(id);
    settle(d, "Zeigen");
    d.arrange(Act::Left);
    settle(d, "Links");
    // Wer es dabei schließt oder schiebt, sieht sofort, was gilt.
    d.maximize(id, true);
    d.maximize(id, false);
    // Am Rand lag es nur vorübergehend, zurück geht es an den Platz von davor.
    assert!(d.find(id).unwrap().frame == old);
    d.set_frame(id, old.moved(30, 20)).unwrap();
    assert!(!d.find(id).unwrap().flying && d.animate_flights().is_none());
    d.set_frame(id, before).unwrap();
    d.fill(id, filled);
    d.damage(screen);
    d.paint();
}
/// Bei gewöhnlicher Höhe stimmt alles auf den Punkt mit früher überein, bei jeder anderen passt es zusammen.
#[cfg(feature = "selftest")]
fn test_heights() {
    let of = |height: i32| Look(bar_height_bits(height));
    let usual = of(BAR);
    assert!((usual.0, usual.height(), usual.icon(), usual.cell(), usual.first(), usual.inset(), usual.wide(), usual.clock()) == (0, 50, 24, 46, 50, 6, 64, 100));
    assert!((usual.time_size(), usual.date_size(), usual.grown(BAR_RADIUS)) == (13, 12, 16));
    let (low, high) = (of(BAR_LOW), of(BAR_HIGH));
    assert!([low.icon(), low.time_size(), low.date_size(), low.grown(BAR_RADIUS)] == [20, 13, 13, 13] && low.is_flat());
    assert!([high.icon(), high.time_size(), high.date_size(), high.grown(BAR_RADIUS)] == [36, 17, 14, 22] && !high.is_flat());
    for height in 0..100 {
        let look = of(height);
        assert!(look.is_fine() && look.height() == height.clamp(BAR_LOW, BAR_HIGH), "{height}");
        // Zwischen Symbol und Strich bleibt etwas frei.
        let (cell, side) = (look.height() - 2 * look.inset(), look.icon());
        assert!((cell - side - 5) * 5 / 9 + side < cell - 5, "{height}");
        for upright in [0, BAR_LEFT] {
            assert!(Look(look.0 | upright | BAR_SECONDS).wide() >= NORMAL.steady_width("00:00:00", look.time_size()) + 4, "{height}");
        }
    }
    let fine = (0..=BAR_HEIGHT / (BAR_HEIGHT & BAR_HEIGHT.wrapping_neg())).filter(|step| Look(step * (BAR_HEIGHT & BAR_HEIGHT.wrapping_neg())).is_fine()).count();
    assert!(fine as i32 == BAR_HIGH - BAR_LOW + 1, "{fine}");
}
#[cfg(feature = "selftest")]
pub fn test() {
    use crate::println;
    let at = |hour, minute, second| SystemTime::from_parts([2026, 12, 24, hour, minute, second]);
    for (time, wanted) in [(at(0, 5, 9), ["00:05", "12:05:09 AM"]), (at(12, 0, 0), ["12:00", "12:00:00 PM"]), (at(20, 47, 5), ["20:47", "8:47:05 PM"])] {
        assert!([time_text(time, false, false), time_text(time, true, true)] == wanted);
    }
    assert!(Look(BAR_ALL & !BAR_ORDER & !BAR_SOLID & !BAR_MOTION & !BAR_HEIGHT & !BAR_UNLOCK & !BAR_PACE | BAR_MOTION_NONE | BAR_UNLOCK_NONE | BAR_PACE_FAST).is_fine() && !Look(BAR_PANE).is_fine() && !Look(BAR_UNLOCK_NONE + BAR_UNLOCK_ONE).is_fine() && !Look(BAR_PACE).is_fine() && !Look(BAR_ORDER).is_fine() && !Look(BAR_MOTION).is_fine() && !Look(BAR_ALL + 1).is_fine());
    test_heights();
    with(|d| {
        d.show_console();
        let (console, pointer, screen) = (d.active, d.pointer, d.bounds);
        let old = d.find(console).unwrap().frame;
        d.maximize(console, true);
        let usual = (0..BAR_NO_WEEKS).map(Look).filter(|look| look.is_fine() && (look.0 & BAR_ORDER == 0 || look.0 >> 4 == 0));
        // Andere Höhen an jedem Rand, mit jeder Anordnung und jeder Uhr. Gezeichnet wird unten und links die niedrigste, oben und rechts die höchste.
        let others = [BAR_LOW, 43, 44, 49, 59, BAR_HIGH].into_iter().flat_map(|height| (0..BAR_HIDES).chain([BAR_SECONDS | BAR_TWELVE, BAR_NO_DATE | BAR_TWELVE])
            .map(move |look| Look(look | bar_height_bits(height)))).filter(|look| look.is_fine() && (look.0 & BAR_ORDER == 0 || look.0 >> 4 & 0xf == 0));
        for look in usual.chain(others) {
            // Das Bild für die Bewegung des Startmenüs kostet am meisten Zeit. Es entsteht nur, wo auch gezeichnet wird.
            let painted = look.0 & (BAR_ORDER | BAR_NO_DATE) == 0 && (look.height() == BAR || look.height() == if look.0 & 1 == 0 { BAR_LOW } else { BAR_HIGH } && look.has(BAR_SECONDS));
            d.set_bar(if painted { look } else { Look(look.0 | BAR_MOTION_NONE) });
            let (home, work, name) = (d.home(), d.work_area(), look.0);
            assert!(home.meet(&screen) == home && d.bar() == home && (look.has(BAR_HIDES) == (work == screen)), "{name:#x}");
            assert!(look.has(BAR_HIDES) || home.meet(&work).is_empty(), "{name:#x}: Leiste liegt auf den Fenstern");
            assert!(d.find(console).unwrap().frame == work, "{name:#x}: Vergrößertes passt nicht mehr");
            let (lines, clock) = (d.clock_lines(&Inks::MILK), d.clock_area());
            let (high, wide) = d.clock_size(&lines);
            assert!(high <= clock.height() - 4 && wide <= clock.width() - if look.is_upright() { 4 } else { 18 }, "{name:#x}: {high} x {wide} in {clock:?}");
            // Startknopf, Programme und Uhr liegen getrennt in der Leiste, und jedes ist bis zum Rand zu treffen.
            let (button, items) = d.slots();
            let mut places: Vec<(Hit, Rect)> = items.iter().map(|&(id, area)| (Hit::Taskbar(id), area)).collect();
            places.extend([(Hit::Start, button), (Hit::Search, d.lens_on(d.dock.here)), (Hit::Clock, d.clock_area()), (Hit::Status, d.signs_on(d.dock.here))]);
            for (i, (hit, area)) in places.iter().enumerate() {
                assert!(area.meet(&home) == *area && places[..i].iter().all(|other| other.1.meet(area).is_empty()), "{name:#x}: {hit:?} {area:?}");
                let (x, y) = ((area.left + area.right) / 2, (area.top + area.bottom) / 2);
                let edge = match look.side() { BAR_BOTTOM => (x, screen.bottom - 1), BAR_TOP => (x, 0), BAR_LEFT => (0, y), _ => (screen.right - 1, y) };
                for (x, y) in [(x, y), edge] {
                    assert!(d.hit(x, y) == *hit, "{name:#x}: {hit:?} bei {x}, {y}");
                }
            }
            for _ in 0..2 {
                d.toggle_start();
                let menu = d.menu_area();
                assert!(!d.start.open || menu.meet(&screen) == menu && menu.meet(&home).is_empty(), "{name:#x}: Startmenü {menu:?}");
            }
            if painted {
                d.paint();
            }
        }
        glides(d, console);
        // Von selbst weg und am Rand wieder da
        d.set_bar(Look(BAR_LEFT | BAR_HIDES));
        d.pointer = (screen.right / 2, screen.bottom / 2);
        assert!(d.animate_bar().is_some() && d.dock.slides[0].out == 0);
        let run = |d: &mut Desktop| (0..9).for_each(|_| {
            d.dock.slides[0].moved = d.dock.slides[0].moved.min(time::now() - SLIDE / 3);
            d.animate_bar();
            d.paint();
        });
        d.dock.slides[0] = Slide { moved: time::now(), ..Default::default() };
        run(d);
        assert!(d.bar_zone(0).is_empty() && d.animate_bar().is_none() && d.hit_bar(1, 1).is_none(), "Bleibt da: {}", d.dock.slides[0].out);
        d.pointer = (0, 300);
        d.animate_bar();
        run(d);
        assert!(d.bar() == d.home() && d.hit_bar(0, 14) == Some(Hit::Start), "Kommt nicht wieder: {}", d.dock.slides[0].out);
        d.set_bar(Look::default());
        d.maximize(console, false);
        assert!(d.find(console).unwrap().frame == old);
        // Füllt ein Programm den Bildschirm, ist sie sofort weg, auch solange es davor etwas fragt. Danach kommt sie wieder.
        d.pointer = (screen.right / 2, screen.bottom / 2);
        let full = d.add(None, 0, "Ganz".into(), screen, VISIBLE).unwrap();
        let ask = d.add(None, full, "Frage".into(), Rect::sized(200, 200, 200, 100), VISIBLE | CAPTION).unwrap();
        for (window, gone) in [(full, true), (ask, true), (console, false)] {
            d.activate(window);
            assert!(d.active == window);
            d.animate_bar();
            run(d);
            assert!((d.dock.slides[0].out != 0) == gone, "Vollbild: {}", d.dock.slides[0].out);
        }
        d.remove(ask);
        d.remove(full);
        // Genauso, wenn es seinen Rahmen erst später ablegt, etwa ein Browser mit einem Video.
        let late = d.add(None, 0, "Später".into(), screen, VISIBLE | CAPTION | BARE).unwrap();
        d.activate(late);
        assert!(!d.is_full(0));
        d.set_style(late, 0, PLAIN).unwrap();
        assert!(d.is_full(0) && !d.find(late).unwrap().is_round());
        d.remove(late);
        d.activate(console);
        // Ein Fenster bleibt erreichbar, wenn die Leiste dorthin zieht.
        d.set_frame(console, Rect::sized(4, 2, old.width(), old.height())).unwrap();
        for side in [BAR_TOP, BAR_LEFT, BAR_RIGHT, BAR_BOTTOM] {
            d.set_bar(Look(side));
            let (frame, work) = (d.find(console).unwrap().frame, d.work_area());
            assert!(frame.top >= work.top && frame.left >= work.left, "{side}: {frame:?} in {work:?}");
        }
        // Neben der stehenden Leiste verschwindet das Schild wieder, wenn die Maus weitergeht.
        d.set_bar(Look(BAR_LEFT));
        let item = d.slots().1.iter().find(|item| item.0 == console).unwrap().1;
        d.to(item.left + 5, item.top + 5);
        let (label, _) = d.label().unwrap();
        d.paint();
        d.to(screen.right / 2, 40);
        assert!(d.label().is_none() && d.dirty.iter().any(|area| area.meet(&label) == label), "Schild bleibt stehen");
        d.set_bar(Look::default());
        d.set_frame(console, old).unwrap();
        d.pointer = pointer;
        d.damage(d.bounds);
        d.look();
    }).unwrap();
    println!("Test Taskleiste: OK");
}
