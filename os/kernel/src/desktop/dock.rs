// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Leiste als Dock: in der Mitte Start, Programme und Papierkorb, die Uhr auf einer eigenen Fläche in der Ecke. Unter der Maus wachsen die Symbole.
//!
//! Gerechnet wird entlang der Leiste und in der Tiefe, von ihrem äußeren Rand nach innen. So gilt für alle vier Kanten dasselbe.
use super::{bar::{COUNT_AWAY, COUNT_GAP}, news::COUNT, paint::{cut, plate, shadow, TITLE_SIZE}, *};
use alloc::{boxed::Box, collections::BTreeMap, vec};
use grafik::{around, motion::{placed, Curve, HOP, WHOLE}, pane::Inks, sign::{self, drawn, sign, LENS}, Canvas, Color, BOLD, NORMAL, TURN};
use nt::option::*;

pub const RADIUS: i32 = 20;
/// Zwischen zwei Symbolen, an den Enden, und unter ihnen für den Strich
const GAP: i32 = 10;
const PAD: i32 = 10;
const UNDER: i32 = 16;
/// So viel Platz kostet die Trennlinie zusätzlich.
const APART: i32 = 17;
/// Länge der Fläche für Netz und Uhr, wenn die Leiste liegt, bei gewöhnlicher Höhe
const STATUS: i32 = 130;
const LABEL_AWAY: i32 = 10;
/// Größer werden sie in Ruhe nicht, auch wenn beide Regler ganz rechts stehen.
const LARGEST: i32 = 80;
/// Kleiner werden Symbole auch dann nicht, wenn es eng wird.
const LEAST: i32 = 16;
/// Symbole liegen so groß bereit, wie sie höchstens gebraucht werden.
const PICTURE: i32 = 128;
const RECENT: usize = 3;
/// Ein Fenster auf dem Weg in sein Symbol: Dauer, Größe und Deckkraft am Ende
const FLIGHT: u64 = 230 * MILLISECOND;
/// So lange wächst oder schrumpft ein Fenster an seinen neuen Platz, und so lange geht danach das alte Bild in das neue über.
const GLIDE: u64 = 240 * MILLISECOND;
const BLEND: u64 = 110 * MILLISECOND;
const SMALL: i32 = WHOLE * 8 / 100;
const PALE: i32 = 64;

/// Einstellungen, Aufbau siehe `OPTION_DOCK`
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Set(pub u32);
impl Default for Set {
    fn default() -> Self {
        Set(DOCK_FIRST)
    }
}
impl Set {
    pub fn is_fine(self) -> bool {
        self.0 & !DOCK_ALL == 0 && self.0 & DOCK_SIZE <= DOCK_SIZES && (self.0 & DOCK_ZOOM) / DOCK_ZOOM_ONE <= DOCK_ZOOM_MOST
    }
    pub fn has(self, flag: u32) -> bool {
        self.0 & flag != 0
    }
    /// Seite eines Symbols bei dieser Einstellung der Leiste, mit ihrer Höhe wächst es mit.
    pub fn side(self, look: bar::Look) -> i32 {
        ((30 + 2 * (self.0 & DOCK_SIZE) as i32) * look.icon() / 24).min(LARGEST)
    }
    /// Seite des Symbols genau unter der Maus
    fn most(self, side: i32) -> i32 {
        if self.has(DOCK_ZOOMS) { (side * (11 + ((self.0 & DOCK_ZOOM) / DOCK_ZOOM_ONE) as i32) / 10).min(PICTURE) } else { side }
    }
}

#[derive(Clone, PartialEq, Debug)]
enum Thing {
    Start,
    Search,
    /// Pfad, leer ist die Konsole
    Program(String),
    /// Verkleinertes Fenster neben dem Papierkorb
    Parked(u32),
    Bin,
}
struct Cell {
    thing: Thing,
    /// Davor steht die Trennlinie.
    line: bool,
    /// So viel seines Platzes hat es, bis 256. Neue schieben sich erst hinein.
    part: i32,
    /// Offene Fenster, das vorderste zuerst
    windows: Vec<u32>,
    /// Entlang der Leiste in 1/256 Punkten
    from: i32,
    to: i32,
}
/// Wo gerade alles liegt
struct Plan {
    cells: Vec<Cell>,
    pane: (i32, i32),
    most: i32,
}
/// Wie weit die Symbole gerade gewachsen sind. Beides zieht weich nach.
#[derive(Clone, Copy, Default)]
struct Zoom {
    /// Entlang der Leiste in 1/65536 Punkten
    mouse: i64,
    goal: i64,
    /// Bis `FULL`
    amount: i64,
    wants: bool,
    last: u64,
}
const FULL: i64 = 1 << 24;
pub struct Flight {
    id: u32,
    into: bool,
    since: u64,
    /// So weit ist es im Symbol, bis `WHOLE`, am Anfang und jetzt
    from: i32,
    now: i32,
    picture: Surface,
    frame: Rect,
    /// Mitte des Symbols
    goal: (i32, i32),
    /// Bleibt es offen und wird nur größer oder kleiner, liegt hier sein neuer Platz, siehe `glide`.
    place: Option<Rect>,
    /// Deckkraft beim Übergang in das neue Bild
    left: i32,
}
#[derive(Default)]
pub struct Row {
    pub set: Set,
    zooms: [Zoom; crate::virtio::gpu::MOST_SCREENS],
    pub flights: Vec<Flight>,
    /// Pfade geschlossener Programme, das neueste zuerst
    recent: Vec<String>,
    /// Symbole nach Pfad, `None` = noch nicht geholt oder keines da
    icons: BTreeMap<String, Option<Surface>>,
    console: Option<Surface>,
    bin: Option<Surface>,
    pub pins: pins::Pins,
}
impl Row {
    /// Bei anderer Farbe entstehen sie neu.
    pub fn forget_signs(&mut self) {
        (self.bin, self.console) = (None, None);
        // Im Dunkeln haben dunkle Symbole einen hellen Rand.
        self.icons.clear();
    }
}
/// Symbole, die jemand vom Datenträger holen soll, siehe `shell::serve`
static MISSING: Mutex<Vec<String>> = Mutex::new(Vec::new());
pub fn next_missing() -> Option<String> {
    MISSING.lock().pop().or_else(news::next_missing)
}
/// `icon` hat `PICTURE` mal `PICTURE` Punkte oder ist leer.
pub fn set_icon(path: String, icon: &[u32]) {
    let (image, other) = (picture(icon), picture(icon));
    with(|desktop| {
        desktop.set_news_icon(&path, other, icon);
        if let Some(place) = desktop.row.icons.get_mut(&path) {
            *place = image;
            desktop.damage_taskbar();
        }
    });
}
pub const ICON: i32 = PICTURE;
fn picture(icon: &[u32]) -> Option<Surface> {
    let side = icon.len().isqrt();
    let mut image = Surface::new(side as i32, side as i32, 0).filter(|_| side > 0)?;
    let mut icon = icon.to_vec();
    if grafik::is_dark() {
        grafik::icon::rim(&mut icon);
    }
    (0..side).for_each(|y| grafik::Pixels::row(&mut image, y as i32).copy_from_slice(&icon[y * side..][..side]));
    Some(image)
}
/// Eigene Symbole für das, wozu es keine Datei mit einem gibt
fn tile(back: Color, edge: Option<Color>, strokes: &[sign::Stroke], wide: i32, ink: Color) -> Option<Surface> {
    let mut image = Surface::new(PICTURE, PICTURE, edge.unwrap_or(back))?;
    let (all, radius) = (image.bounds(), PICTURE * 225 / 1000);
    if edge.is_some() {
        Canvas::new(&mut image).rounded(&all.grown(-2), radius - 2, back);
    }
    drawn(&mut Canvas::new(&mut image), strokes, 0, 0, PICTURE, ink, wide);
    cut(&mut image, all, radius);
    Some(image)
}
/// Das Symbol der Konsole so groß, wie es jemand braucht, in echten Punkten
pub fn console_icon(side: i32) -> Vec<u32> {
    let Some(image) = tile(TERMINAL, None, sign::PROMPT, 14, 0xececf0) else { return Vec::new() };
    let pixels: Vec<u32> = (0..PICTURE).flat_map(|y| image.read(y)).copied().collect();
    grafik::icon::scaled(PICTURE, PICTURE, &pixels, side)
}
pub(super) fn path_of(window: &Window) -> String {
    let path = window.owner.as_ref().map_or(String::new(), |owner| String::from_utf16_lossy(&owner.program.path));
    path.strip_prefix(r"\??\").map(String::from).unwrap_or(path)
}
impl Desktop {
    pub fn has_dock(&self) -> bool {
        self.dock.look.has(BAR_DOCK)
    }
    pub fn dock_thick(&self) -> i32 {
        self.dock_side() + PAD + UNDER
    }
    fn dock_side(&self) -> i32 {
        self.row.set.side(self.dock.look)
    }
    /// Wie hoch oder breit die Fläche mit Netz und Uhr ist, ohne Dock 0
    pub fn status_thick(&self) -> i32 {
        match self.dock.look {
            _ if !self.has_dock() => 0,
            look if look.is_upright() => look.wide(),
            look => look.height(),
        }
    }
    /// Seite des Zeichens für das Netz
    pub fn net_size(&self) -> i32 {
        self.dock.look.time_size() + 5
    }
    /// Alles darin, ohne Lage
    fn things(&self) -> Vec<Cell> {
        let cell = |thing, line, windows| Cell { thing, line, part: 256, windows, from: 0, to: 0 };
        let mut cells = vec![cell(Thing::Start, false, Vec::new()), cell(Thing::Search, false, Vec::new())];
        cells.extend(self.pinned_row().into_iter().map(|(path, part, _)| Cell { part, ..cell(Thing::Program(path), false, Vec::new()) }));
        let mut listed = self.listed();
        for &id in &listed {
            let path = self.find(id).map(path_of).unwrap_or_default();
            let found = cells.iter().position(|cell| matches!(&cell.thing, Thing::Program(other) if other.eq_ignore_ascii_case(&path)));
            let at = found.unwrap_or_else(|| {
                cells.push(cell(Thing::Program(path), false, Vec::new()));
                cells.len() - 1
            });
            cells[at].windows.push(id);
        }
        for (path, part) in self.launching() {
            if !cells.iter().any(|cell| matches!(&cell.thing, Thing::Program(other) if other.eq_ignore_ascii_case(path))) {
                cells.push(Cell { part, ..cell(Thing::Program(path.into()), false, Vec::new()) });
            }
        }
        // Vorn steht, was ein Klick meint: das vorderste, das zu sehen ist.
        let set = self.row.set;
        for cell in &mut cells {
            cell.windows.sort_by_key(|&id| (self.find(id).is_some_and(|w| w.has(MINIMIZED)), core::cmp::Reverse(self.at(id))));
        }
        let mut last = Vec::new();
        if set.has(DOCK_RECENT) {
            let open = |path: &String| cells.iter().any(|cell| matches!(&cell.thing, Thing::Program(other) if other.eq_ignore_ascii_case(path)));
            last.extend(self.row.recent.iter().filter(|path| !open(path)).take(RECENT).map(|path| cell(Thing::Program(path.clone()), false, Vec::new())));
        }
        if !set.has(DOCK_INTO) {
            listed.retain(|&id| self.find(id).is_some_and(|w| w.has(MINIMIZED)));
            last.extend(listed.iter().map(|&id| cell(Thing::Parked(id), false, vec![id])));
        }
        if set.has(DOCK_BIN) {
            last.push(cell(Thing::Bin, false, Vec::new()));
        }
        if let Some(first) = last.first_mut() {
            first.line = true;
        }
        cells.extend(last);
        cells
    }
    fn plan(&self, at: usize) -> Plan {
        self.plan_with(at, self.row.zooms[at])
    }
    fn plan_with(&self, at: usize, zoom: Zoom) -> Plan {
        let mut cells = self.things();
        let (from, to) = self.ends(&self.area_on(at));
        // Links und rechts bleibt gleich viel frei, außer die Uhr ist im Weg.
        let (from, end) = (from + BAR_BESIDE, self.ends(&self.status_on(at)).0 - GAP);
        let (mut side, set) = (self.dock_side(), self.row.set);
        let length = |side: i32, cells: &[Cell]| 2 * PAD - GAP + cells.iter().map(|cell| (side + GAP) * cell.part / 256 + if cell.line { APART } else { 0 }).sum::<i32>();
        // So weit kann ein Ende hinauswachsen.
        let growth = |side: i32| (set.most(side) - side) * 135 / 88 + 1;
        while side > LEAST && length(side, &cells) + 2 * growth(side) > end - from {
            side -= 1;
        }
        let most = if length(side, &cells) + 2 * growth(side) > end - from { side } else { set.most(side) };
        while length(side, &cells) > end - from && cells.len() > 2 {
            // Erst das Neueste, Start und Papierkorb bleiben.
            let last = cells.iter().rposition(|cell| cell.thing != Thing::Bin).unwrap_or(1);
            let line = cells.remove(last).line;
            if let Some(next) = cells.get_mut(last) {
                next.line |= line;
            }
        }
        let (long, grown) = (length(side, &cells), if most > side { growth(side) } else { 0 });
        let left = ((from - BAR_BESIDE + to - long) / 2).min(end - grown - long).max(from + grown);
        let moved = |x: i32| -> i32 {
            if zoom.amount == 0 {
                return x * 256;
            }
            let (mouse, reach) = (zoom.mouse / 256, i64::from(side) * 256 * 135 / 44);
            let v = i64::from(x) * 256 - mouse;
            let c = v.clamp(-reach, reach);
            // Wie viel es dort größer ist, mal der Weg bis dahin: in der Mitte am meisten, am Rand nichts mehr
            let wave = around(c * (TURN / 2) / reach, reach * 113 / 710).0;
            (mouse + v + (c / 2 + wave) * i64::from(most - side) / i64::from(side) * zoom.amount / FULL) as i32
        };
        let mut x = left + PAD;
        for cell in &mut cells {
            x += if cell.line { APART } else { 0 };
            (cell.from, cell.to) = (moved(x), moved(x + side * cell.part / 256));
            x += (side + GAP) * cell.part / 256;
        }
        Plan { cells, pane: (moved(left), moved(left + long)), most }
    }
    /// Lage auf dem Bildschirm, alles in 1/256 Punkten: links, oben, rechts, unten
    fn spot(&self, at: usize, (from, to): (i32, i32), (low, high): (i32, i32)) -> [i32; 4] {
        let screen = self.area_on(at);
        let away = (BAR_BELOW - self.dock.slides[at].out) * 256;
        match self.dock.look.side() {
            BAR_BOTTOM => [from, screen.bottom * 256 - away - high, to, screen.bottom * 256 - away - low],
            BAR_TOP => [from, screen.top * 256 + away + low, to, screen.top * 256 + away + high],
            BAR_LEFT => [screen.left * 256 + away + low, from, screen.left * 256 + away + high, to],
            _ => [screen.right * 256 - away - high, from, screen.right * 256 - away - low, to],
        }
    }
    /// Ein Symbol, `up` 1/256 Punkte aus seiner Ruhe
    fn icon_spot(&self, at: usize, cell: &Cell, up: i32) -> [i32; 4] {
        self.spot(at, (cell.from, cell.to), (UNDER * 256 + up, UNDER * 256 + up + cell.to - cell.from))
    }
    /// Fläche für Netz und Uhr
    pub fn status_on(&self, at: usize) -> Rect {
        let (_, end) = self.ends(&self.area_on(at));
        let (look, thick, net, count) = (self.dock.look, self.status_thick(), self.net_size(), self.count_wide());
        let agents = self.tray_long() + self.agents_long() + self.layout_long() + self.sound_long();
        let beside = if count > 0 { COUNT_AWAY + count } else { 0 };
        let long = if look.is_upright() {
            self.clock_size(&self.clock_lines(&Inks::MILK)).0 + net + 8 + 20 + if count > 0 { COUNT + COUNT_GAP } else { 0 } + agents
        } else if look.is_flat() {
            15 + net + 12 + beside + look.flat_width() + 15 + agents
        } else { STATUS + 8 * (look.time_size() - TITLE_SIZE) + beside + agents };
        near(self.spot(at, ((end - BAR_BESIDE - long) * 256, (end - BAR_BESIDE) * 256), (0, thick * 256)))
    }
    /// Das Zeichen für das Netz
    pub fn dock_net(&self, at: usize) -> Rect {
        let (status, side, count) = (self.status_on(at), self.net_size(), self.count_wide());
        let (left, top) = if self.dock.look.is_upright() { ((status.left + status.right - side) / 2, status.top + 10 + self.tray_long() + self.agents_long() + self.layout_long()) } else {
            let beside = if count > 0 { COUNT_AWAY + count } else { 0 };
            (status.right - 15 - self.clock_wide() - beside - 12 - self.sound_long() - side, (status.top + status.bottom - side) / 2)
        };
        Rect::sized(left, top, side, side)
    }
    /// Der Teil der Fläche, der zu ihm gehört. Der Rest ist die Uhr.
    pub fn dock_signs(&self, at: usize) -> Rect {
        let (status, net) = (self.status_on(at), self.dock_net(at));
        let agents = self.tray_long() + self.agents_long();
        if self.dock.look.is_upright() { Rect { top: status.top + agents, bottom: net.bottom + 2 + self.sound_long(), ..status } } else { Rect { left: status.left + agents, right: net.right + 6 + self.sound_long(), ..status } }
    }
    /// Davor steht, wie viele KI-Agenten laufen.
    pub fn dock_agents(&self, at: usize) -> Rect {
        let (status, before, long) = (self.status_on(at), self.tray_long(), self.agents_long());
        if self.dock.look.is_upright() { Rect { top: status.top + before, bottom: status.top + before + long, ..status } } else { Rect { left: status.left + before, right: status.left + before + long, ..status } }
    }
    /// Startknopf und je Programm sein vorderstes Fenster
    pub fn dock_slots(&self, at: usize) -> (Rect, Vec<(u32, Rect)>) {
        let cells = self.plan(at).cells;
        let area = |cell: &Cell| near(self.icon_spot(at, cell, 0));
        (area(&cells[0]), cells.iter().filter_map(|cell| Some((*cell.windows.first()?, area(cell)))).collect())
    }
    /// Das Zeichen im Startknopf, in echten Punkten
    pub fn dock_logo(&self, at: usize) -> Rect {
        self.real_spot(self.icon_spot(at, &self.plan(at).cells[0], 0))
    }
    /// Mitte des Startknopfs, wenn nichts gewachsen ist
    pub fn start_middle(&self) -> i32 {
        let first = &self.plan_with(self.dock.here, Zoom::default()).cells[0];
        (first.from + first.to) / 512
    }
    /// So weit muss etwas über der Stelle `middle` vom Dock wegbleiben.
    pub fn dock_room(&self, at: usize, middle: i32, away: i32) -> i32 {
        let ((from, _), side) = (self.ends(&self.status_on(at)), self.dock_side());
        away + if middle >= from { 0 } else { self.row.set.most(side) - side }
    }
    /// Stelle entlang, und wie weit innen, in Punkten
    fn depth(&self, at: usize, (x, y): (i32, i32)) -> i32 {
        let ([left, top, right, bottom], x, y) = (self.spot(at, (0, 0), (0, 0)), x * 256 + 128, y * 256 + 128);
        match self.dock.look.side() {
            BAR_BOTTOM => bottom - y,
            BAR_TOP => y - top,
            BAR_LEFT => x - left,
            _ => right - x,
        }.div_euclid(256)
    }
    /// Zeiger auf dem Dock, auch auf dem, was darüber hinausragt
    fn is_on_dock(&self, at: usize, plan: &Plan, place: (i32, i32)) -> bool {
        let (along, depth) = (self.along(place) * 256 + 128, self.depth(at, place));
        let over = if self.row.zooms[at].wants { plan.most - self.dock_side() } else { 0 };
        (plan.pane.0..plan.pane.1).contains(&along) && depth < self.dock_thick() + over.max(0)
    }
    fn cell_at(&self, at: usize, plan: &Plan, place: (i32, i32)) -> Option<usize> {
        let along = self.along(place) * 256 + 128;
        let on = self.is_on_dock(at, plan, place);
        plan.cells.iter().position(|cell| on && (cell.from - 5 * 256..cell.to + 5 * 256).contains(&along))
    }
    pub fn hit_dock(&self, place: (i32, i32)) -> Option<Hit> {
        let at = self.screen_at(place)?;
        let (status, along) = (self.status_on(at), self.along(place));
        let thick = if self.dock.look.is_upright() { status.width() } else { status.height() };
        if self.bar_zone(at).is_empty() {
            return None;
        }
        if along >= self.ends(&status).0 && self.depth(at, place) < thick {
            return Some(if along < self.ends(&self.tray_on(at)).1 { self.hit_tray(at, along).unwrap_or(Hit::Bar) } else if along < self.ends(&self.dock_agents(at)).1 { Hit::Agents } else if along < self.ends(&self.dock_signs(at)).1 { Hit::Status } else { Hit::Clock });
        }
        let plan = self.plan(at);
        if !self.is_on_dock(at, &plan, place) {
            return None;
        }
        Some(self.cell_at(at, &plan, place).map_or(Hit::Bar, |i| match (&plan.cells[i].thing, plan.cells[i].windows.first()) {
            (Thing::Start, _) => Hit::Start,
            (Thing::Search, _) => Hit::Search,
            (_, Some(&id)) => Hit::Taskbar(id),
            _ => Hit::Dock(i as u8),
        }))
    }
    pub fn press_dock(&mut self, i: u8) {
        match self.things().into_iter().nth(i.into()).map(|cell| cell.thing) {
            Some(Thing::Program(path)) => {
                if path.is_empty() { self.show_console() } else { start::choose_path(path) }
            }
            Some(Thing::Bin) => start::choose_path(start::BIN.into()),
            _ => {}
        }
    }
    /// Path of the program in this cell
    pub fn dock_program(&self, i: usize) -> Option<String> {
        match self.things().into_iter().nth(i)?.thing {
            Thing::Program(path) => Some(path),
            _ => None,
        }
    }
    /// The programs in their order, as the mouse would hit them
    pub fn dock_programs(&self) -> impl Iterator<Item = Hit> {
        self.things().into_iter().enumerate().filter(|(_, cell)| matches!(cell.thing, Thing::Program(_))).map(|(i, cell)| cell.windows.first().map_or(Hit::Dock(i as u8), |&id| Hit::Taskbar(id)))
    }
    /// Each program with the place of its icon while nothing is grown, along the bar in 1/256 points
    pub fn dock_spans(&self, at: usize) -> Vec<(String, i32, i32)> {
        self.plan_with(at, Zoom::default()).cells.into_iter().filter_map(|cell| match cell.thing {
            Thing::Program(path) => Some((path, cell.from, cell.to)),
            _ => None,
        }).collect()
    }
    /// An icon can be hit this far beside it.
    pub fn dock_grip(&self) -> i32 {
        if self.has_dock() { GAP / 2 } else { 2 }
    }
    /// Fenster des Programms, zu dem dieses gehört
    pub fn group_of(&self, id: u32) -> Vec<u32> {
        self.things().into_iter().map(|cell| cell.windows).find(|all| all.contains(&id)).unwrap_or_default()
    }

    /// Dock samt Schatten, Schild und allem, was herausragt
    fn dock_reach(&self, at: usize, plan: &Plan) -> Rect {
        let high = UNDER + plan.most.max(self.dock_side() + PAD) + HOP;
        near(self.spot(at, plan.pane, (0, high * 256))).grown(SHADOW)
    }
    /// Was sich ändert, wenn Symbole hüpfen
    pub fn dock_part(&self, at: usize) -> Rect {
        self.dock_reach(at, &self.plan(at)).meet(&self.area_on(at))
    }
    /// Mitte des Symbols entlang der Leiste, und wie weit ein Schild darüber von ihr wegbleibt
    pub fn dock_middle(&self, at: usize, path: &str) -> Option<(i32, i32)> {
        let plan = self.plan(at);
        let cell = plan.cells.iter().find(|cell| matches!(&cell.thing, Thing::Program(other) if other.eq_ignore_ascii_case(path)))?;
        Some(((cell.from + cell.to) / 512, UNDER + (cell.to - cell.from) / 256 + LABEL_AWAY - self.dock_thick()))
    }
    fn damage_row(&mut self, at: usize) {
        if self.bar_zone(at).is_empty() {
            return;
        }
        let (reach, screen) = (self.dock_reach(at, &self.plan(at)), self.area_on(at));
        self.damage(reach.meet(&screen));
        self.damage_label();
    }
    pub fn damage_dock(&mut self, at: usize) {
        self.damage_row(at);
        let status = self.status_on(at).grown(SHADOW).meet(&self.area_on(at));
        self.damage(status);
    }
    /// Was herausragt, zählt beim Zeichnen mit.
    pub fn dock_more(&self) -> i32 {
        let set = self.row.set;
        let label = if self.dock.look.is_upright() { bar::LABEL_MOST } else { bar::LABEL };
        set.most(self.dock_side()) - self.dock_side() + HOP.max(LABEL_AWAY + label) + SHADOW
    }

    /// Name und Platz des Schilds zum Symbol unter dem Zeiger
    pub fn dock_label(&self) -> Option<(Rect, String)> {
        let at = self.screen_at(self.pointer).filter(|_| self.popup.is_none() && !self.moves_pin() && !self.start.open && matches!(self.under, Hit::Start | Hit::Search | Hit::Taskbar(_) | Hit::Dock(_)))?;
        let plan = self.plan(at);
        let cell = &plan.cells[self.cell_at(at, &plan, self.pointer)?];
        let name = match &cell.thing {
            Thing::Start => "Start".into(),
            Thing::Search => "Suchen".into(),
            Thing::Bin => "Papierkorb".into(),
            Thing::Program(path) => self.start.name_of(path),
            Thing::Parked(id) => self.find(*id)?.title.clone(),
        };
        let width = NORMAL.width(&name, TITLE_SIZE).min(bar::LABEL_MOST - 24) + 24;
        let away = UNDER + (cell.to - cell.from) / 256 + LABEL_AWAY - self.dock_thick();
        (!name.is_empty()).then(|| (self.beside_on(at, (cell.from + cell.to) / 512, (width, bar::LABEL), away), name))
    }

    /// Zoom und Flüge. Liefert, wann das nächste Bild fällig ist.
    pub fn animate_dock(&mut self) -> Option<u64> {
        if !self.has_dock() || self.lock.is_some() {
            return None;
        }
        self.fetch_icons();
        let now = time::now();
        let mut next = self.animate_flights();
        for at in 0..self.count_screens() {
            let zoom = self.row.zooms[at];
            let plan = self.plan(at);
            let wants = self.row.set.has(DOCK_ZOOMS) && !self.moves_pin() && self.lock.is_none() && self.ask.is_none() && self.popup.is_none()
                && self.screen_at(self.pointer) == Some(at) && self.is_on_dock(at, &plan, self.pointer);
            let mut new = Zoom { wants, ..zoom };
            if wants {
                new.goal = (i64::from(self.along(self.pointer)) << 16) + (1 << 15);
                if zoom.amount < FULL / 50 {
                    new.mouse = new.goal;
                }
            }
            let want = if wants { FULL } else { 0 };
            if (new.amount, new.mouse) == (want, new.goal) || !wants && new.amount == 0 {
                (new.mouse, new.last) = (new.goal, 0);
                self.row.zooms[at] = new;
                continue;
            }
            // In Schritten von einer Millisekunde, dann sieht es bei jeder Bildrate gleich aus.
            let steps = if zoom.last == 0 { 8 } else { ((now - zoom.last) / MILLISECOND).min(50) };
            for _ in 0..steps {
                new.mouse += (new.goal - new.mouse) * 45 / 1000;
                new.amount += (want - new.amount) * 22 / 1000;
            }
            if (want - new.amount).abs() < FULL * 3 / 1000 && (new.goal - new.mouse).abs() < 6554 {
                (new.amount, new.mouse) = (want, new.goal);
            }
            new.last = if steps == 0 { zoom.last } else { now };
            self.damage_row(at);
            self.row.zooms[at] = new;
            self.damage_row(at);
            next = Some(now + SECOND / 120);
        }
        if next.is_some() {
            self.look();
        }
        next
    }
    /// Lässt fehlende Symbole vom Datenträger holen und vergisst, was niemand mehr braucht.
    pub fn fetch_icons(&mut self) {
        if self.row.bin.is_none() {
            self.row.console = tile(TERMINAL, grafik::is_dark().then_some(tone(BORDER)), sign::PROMPT, 14, 0xececf0);
            self.row.bin = tile(tone(SURFACE), Some(tone(BORDER)), sign::BIN, 12, tone(MUTED));
            self.damage_taskbar();
        }
        let paths: Vec<String> = self.things().into_iter().filter_map(|cell| match cell.thing {
            Thing::Program(path) if !path.is_empty() => Some(path),
            Thing::Parked(id) => self.find(id).map(path_of).filter(|path| !path.is_empty()),
            _ => None,
        }).collect();
        for path in &paths {
            if !self.row.icons.contains_key(path) {
                self.row.icons.insert(path.clone(), None);
                MISSING.lock().push(path.clone());
                start::WANTED.signal();
            }
        }
        if self.row.icons.len() > paths.len() + 32 {
            self.row.icons.retain(|path, _| paths.contains(path));
        }
    }
    /// Ein Programm hat sein Fenster geschlossen.
    pub fn note_recent(&mut self, id: u32) {
        let Some(path) = self.find(id).filter(|w| w.is_program() && w.has(CAPTION) && w.parent == 0 && !w.away).map(path_of).filter(|path| !path.is_empty()) else { return };
        self.row.recent.retain(|old| *old != path);
        self.row.recent.insert(0, path);
        self.row.recent.truncate(8);
    }
    /// Für einen anderen Benutzer fängt alles von vorn an.
    pub fn reset_dock(&mut self) {
        self.row = Row { set: self.row.set, ..Row::default() };
        self.forget_launches();
        MISSING.lock().clear();
    }

    fn may_fly(&self, window: &Window) -> bool {
        !self.is_calm() && window.has(CAPTION) && window.parent == 0 && !window.away && self.lock.is_none()
    }
    /// Ein offenes Fenster bekommt in `work` einen anderen Platz und wächst oder schrumpft dorthin. Für Klicks und Tasten ist es sofort da.
    pub fn glide<T>(&mut self, id: u32, work: impl FnOnce(&mut Self) -> T) -> T {
        let Some(window) = self.find(id).filter(|w| w.is_shown() && self.may_fly(w)) else { return work(self) };
        let before = window.frame;
        // Kehrt es um, geht es dort weiter, wo es gerade ist.
        let old = self.row.flights.iter().position(|flight| flight.id == id && flight.place.is_some() && flight.now < WHOLE);
        let old = old.map(|at| self.row.flights.remove(at));
        self.end_flight(id);
        let (start, picture) = match old {
            Some(flight) => {
                self.damage(Self::flight_area(&flight));
                (near(Self::flight_spot(&flight).0), Some(flight.picture))
            }
            None => (before, self.window_picture(id)),
        };
        let done = work(self);
        let place = self.find(id).filter(|w| w.is_shown()).map(|w| w.frame);
        let (Some(place), Some(picture)) = (place.filter(|place| *place != start), picture) else {
            self.land(id);
            return done;
        };
        if let Some(window) = self.window(id) {
            window.flying = true;
        }
        let flight = Flight { id, into: false, since: time::now(), from: 0, now: 0, picture, frame: start, goal: (0, 0), place: Some(place), left: 255 };
        self.damage(Self::flight_area(&flight));
        self.row.flights.push(flight);
        done
    }
    /// Sein Platz hat sich noch einmal geändert, dahin zeigt das Bild nicht mehr.
    pub fn drop_glide(&mut self, id: u32) {
        if self.row.flights.iter().any(|flight| flight.id == id && flight.place.is_some()) {
            self.end_flight(id);
        }
    }
    /// Ein Fenster fliegt zu seinem Symbol in Leiste oder Dock oder kommt von dort. `into` ruft es, solange es noch zu sehen ist.
    pub fn begin_flight(&mut self, id: u32, work: impl FnOnce(&mut Self)) {
        let into = self.find(id).is_some_and(Window::is_shown);
        let Some(window) = self.find(id).filter(|w| self.may_fly(w)) else { return work(self) };
        let at = self.screen_of(&window.frame);
        self.drop_glide(id);
        let goal = |own: &Self| {
            if !own.has_dock() {
                let slot = own.slots_on(at).1.into_iter().find(|slot| slot.0 == id)?.1;
                return Some(((slot.left + slot.right) / 2, (slot.top + slot.bottom) / 2));
            }
            let cells = own.plan_with(at, Zoom::default()).cells;
            let cell = cells.iter().rfind(|cell| cell.windows.contains(&id))?;
            let area = near(own.icon_spot(at, cell, 0));
            Some(((area.left + area.right) / 2, (area.top + area.bottom) / 2))
        };
        let before = goal(self);
        let old = self.row.flights.iter().position(|flight| flight.id == id).map(|at| self.row.flights.remove(at));
        // Beim Umkehren kann das Symbol inzwischen woanders stehen.
        let left = old.as_ref().map_or(Rect::default(), Self::flight_area);
        self.damage(left);
        let (now, mut picture) = old.map_or((if into { 0 } else { WHOLE }, None), |old| (old.now, Some(old.picture)));
        if into && picture.is_none() {
            picture = self.window_picture(id);
        }
        work(self);
        if !into && picture.is_none() {
            picture = self.window_picture(id);
        }
        let goal = if into { goal(self) } else { before };
        let (Some(goal), Some(picture)) = (goal, picture) else { return self.land(id) };
        let Some(window) = self.window(id).filter(|w| w.is_shown() != into) else { return };
        window.flying = !into;
        let frame = window.frame;
        self.take_guests_along(id);
        let flight = Flight { id, into, since: time::now(), from: now, now, picture, frame, goal, place: None, left: 255 };
        self.damage(Self::flight_area(&flight));
        self.row.flights.push(flight);
    }
    pub fn land(&mut self, id: u32) {
        if let Some(window) = self.window(id) {
            window.flying = false;
            let area = window.area();
            self.damage(area);
        }
        self.take_guests_along(id);
    }
    pub fn end_flight(&mut self, id: u32) {
        if let Some(at) = self.row.flights.iter().position(|flight| flight.id == id) {
            let flight = self.row.flights.remove(at);
            self.damage(Self::flight_area(&flight));
            self.land(id);
        }
    }
    pub fn end_flights(&mut self) {
        for flight in core::mem::take(&mut self.row.flights) {
            self.damage(Self::flight_area(&flight).grown(2));
            self.land(flight.id);
        }
    }
    fn flight_spot(flight: &Flight) -> ([i32; 4], i32) {
        let part = |from: i32, to: i32| from + (i64::from(to - from) * i64::from(flight.now) / i64::from(WHOLE)) as i32;
        if let Some(place) = flight.place {
            let edge = |from: i32, to: i32| part(from * 256, to * 256);
            let frame = flight.frame;
            return ([edge(frame.left, place.left), edge(frame.top, place.top), edge(frame.right, place.right), edge(frame.bottom, place.bottom)], flight.left);
        }
        let (frame, scale) = (flight.frame, part(WHOLE, SMALL));
        let (x, y) = (part((frame.left + frame.right) * 128, flight.goal.0 * 256), part((frame.top + frame.bottom) * 128, flight.goal.1 * 256));
        let half = |length: i32| (i64::from(length) * 128 * i64::from(scale) / i64::from(WHOLE)) as i32;
        let (width, height) = (half(frame.width()), half(frame.height()));
        ([x - width, y - height, x + width, y + height], part(255, PALE))
    }
    fn flight_area(flight: &Flight) -> Rect {
        near(Self::flight_spot(flight).0).grown(if flight.place.is_some() { SHADOW + 2 } else { 2 })
    }
    pub fn animate_flights(&mut self) -> Option<u64> {
        let now = time::now();
        for i in (0..self.row.flights.len()).rev() {
            let flight = &mut self.row.flights[i];
            let before = Self::flight_area(flight);
            if flight.place.is_some() {
                let (gone, landed) = (now.saturating_sub(flight.since), flight.now == WHOLE);
                flight.now = Curve([160, 1000, 300, 1000]).at((gone.min(GLIDE) * WHOLE as u64 / GLIDE) as i32);
                if gone >= GLIDE {
                    // Jetzt steht das echte Fenster da, das alte Bild verblasst darüber.
                    flight.now = WHOLE;
                    flight.left = 255 - ((gone - GLIDE).min(BLEND) * 255 / BLEND) as i32;
                }
                let (id, area, done) = (flight.id, before.join(&Self::flight_area(flight)), flight.left == 0);
                if flight.now == WHOLE && !landed {
                    self.land(id);
                }
                self.damage(area);
                if done {
                    self.row.flights.remove(i);
                }
                continue;
            }
            let (curve, to) = if flight.into { (Curve([500, 0, 800, 400]), WHOLE) } else { (Curve([200, 900, 300, 1000]), 0) };
            let gone = (now - flight.since).min(FLIGHT);
            flight.now = flight.from + (to - flight.from) * curve.at((gone * WHOLE as u64 / FLIGHT) as i32) / WHOLE;
            let area = before.join(&Self::flight_area(flight));
            self.damage(area);
            if gone == FLIGHT {
                let id = self.row.flights.remove(i).id;
                self.land(id);
            }
        }
        (!self.row.flights.is_empty()).then_some(now + SECOND / 120)
    }
    #[cfg(feature = "selftest")]
    pub fn age_flights(&mut self) {
        self.row.flights.iter_mut().for_each(|flight| flight.since -= GLIDE / 12);
    }
    pub fn flights_into(&self, canvas: &mut Canvas) {
        for flight in &self.row.flights {
            let ([left, top, right, bottom], alpha) = Self::flight_spot(flight);
            if flight.place.is_some() && flight.now < WHOLE {
                shadow(canvas, near([left, top, right, bottom]), WINDOW_RADIUS, 72);
            }
            let real = |place: i32| self.fine(place);
            placed(canvas, &flight.picture, [real(left), real(top), real(right) - real(left), real(bottom) - real(top)], alpha as u32, |color| color);
        }
    }
    /// 1/256 Punkte in 1/256 echte
    pub fn fine(&self, place: i32) -> i32 {
        (i64::from(place) * i64::from(self.scale.percent())).div_euclid(100) as i32
    }
    pub fn real_spot(&self, spot: [i32; 4]) -> Rect {
        let [left, top, right, bottom] = spot.map(|place| (self.fine(place) + 128).div_euclid(256));
        Rect::new(left, top, right, bottom)
    }

    /// Die Fläche mit den Symbolen und die mit Netz und Uhr, in echten Punkten
    pub fn dock_faces(&self, at: usize) -> [Rect; 2] {
        [self.real_spot(self.spot(at, self.plan(at).pane, (0, self.dock_thick() * 256))), self.scale.rect(&self.status_on(at))]
    }
    pub fn dock_into(&self, canvas: &mut Canvas, cache: &mut TextCache, at: usize) {
        let (inks, plan, look) = (self.inks(at, 0), self.plan(at), self.dock.look);
        let thick = self.dock_thick() * 256;
        let pane = self.spot(at, plan.pane, (0, thick));
        self.bar_face_into(canvas, at, 0, near(pane), 56);
        // What is being dragged lies above everything else.
        let (shifts, mut cells) = (self.shifts(), plan.cells);
        let is_held = |cell: &Cell| matches!(&cell.thing, Thing::Program(path) if shifts.is_held(path));
        for i in 0..cells.len() {
            let before = if i == 0 { 0 } else { cells[i - 1].to };
            let cell = &cells[i];
            if cell.line {
                // 13 Punkte hinter dem Symbol davor, 14 vor dem nächsten
                let x = before + (cell.from - before) * 13 / 27;
                let mut line = self.real_spot(self.spot(at, (x, x + 256), (12 * 256, thick - 12 * 256)));
                let wide = self.scale.line(1);
                if look.is_upright() { line.bottom = line.top + wide } else { line.right = line.left + wide }
                plate(&mut canvas.real(), &line, 0, inks.line);
            }
        }
        for cell in &mut cells {
            let shift = if let Thing::Program(path) = &cell.thing { shifts.of_program(path) } else { 0 };
            (cell.from, cell.to) = (cell.from + shift, cell.to + shift);
        }
        for cell in cells.iter().filter(|cell| !is_held(cell)).chain(cells.iter().filter(|cell| is_held(cell))) {
            let ([up, aside], busy) = if let Thing::Program(path) = &cell.thing { self.launch_pose(path) } else { Default::default() };
            let [left, top, right, bottom] = self.icon_spot(at, cell, up);
            let (x, y) = if look.is_upright() { (0, aside) } else { (aside, 0) };
            self.cell_into(canvas, cache, cell, [left + x, top + y, right + x, bottom + y], inks.ink);
            let middle = (cell.from + cell.to) / 2;
            if let Some(line) = busy.filter(|_| cell.part == 256) {
                self.launch_line_into(canvas, |from, to| self.real_spot(self.spot(at, (middle + from, middle + to), (8 * 256, 11 * 256))), line, &inks);
                continue;
            }
            if cell.windows.is_empty() || matches!(cell.thing, Thing::Parked(_)) {
                continue;
            }
            // Ein Dialog gehört zu seinem Fenster.
            let parent = self.find(self.active).map_or(0, |w| w.parent);
            let active = cell.windows.iter().any(|&id| self.active == id || parent == id) && self.active != 0;
            let mark = |long: i32, thick: i32| self.real_spot(self.spot(at, (middle - long * 128, middle + long * 128), ((11 - thick) * 256, 11 * 256)));
            // Eines davon kann vorn sein und ein anderes sich trotzdem melden.
            let alert = cell.windows.iter().any(|&id| self.find(id).is_some_and(|w| w.alert));
            match active {
                _ if alert => canvas.real().rounded(&mark(18, 3), self.scale.size(3) / 2, bar::ALERT),
                true => self.mark_into(canvas, mark(18, 3)),
                false => plate(&mut canvas.real(), &mark(5, 5), self.scale.size(3), inks.dot),
            }
        }
        let (status, inks) = (self.status_on(at), self.inks(at, 1));
        self.bar_face_into(canvas, at, 1, status, 56);
        let (signs, inner) = (self.dock_signs(at), status.grown(-5));
        let (first, last) = if look.is_upright() { (Rect { top: inner.top.max(signs.top), bottom: signs.bottom - 1, ..inner }, Rect { top: signs.bottom + 1, ..inner }) }
            else { (Rect { left: inner.left.max(signs.left), right: signs.right - 1, ..inner }, Rect { left: signs.right + 1, ..inner }) };
        for (hit, open, area) in [(Hit::Status, self.control().is_some() && !self.shows_agents() && !self.shows_tray(), first), (Hit::Clock, self.has_calendar(), last)] {
            if self.is_over(hit, at) || open && self.dock.here == at {
                plate(canvas, &area, look.grown(15).min(area.width().min(area.height()) / 2), inks.hover);
            }
        }
        let (lines, upright) = (self.clock_lines(&inks), look.is_upright());
        let ((high, wide), side, count) = (self.clock_size(&lines), self.net_size(), self.count_wide());
        let mut top = if upright { status.top + self.tray_long() + self.agents_long() + self.layout_long() + self.sound_long() + 10 + side + 8 } else { (status.top + status.bottom - high) / 2 };
        if count > 0 {
            let place = if upright { ((status.left + status.right) / 2, top + COUNT / 2) } else { (status.right - 15 - wide - COUNT_AWAY - count / 2, (status.top + status.bottom) / 2) };
            if upright { top += COUNT + COUNT_GAP }
            self.count_into(canvas, cache, place, &inks);
        }
        let net = self.dock_net(at);
        self.net_into(canvas, &net, inks.ink);
        self.sound_into(canvas, &net, inks.ink);
        self.layout_into(canvas, cache, &net, inks.ink);
        self.agents_into(canvas, cache, at, &inks);
        self.tray_into(canvas, cache, at, &inks);
        self.clock_into(canvas, cache, &status, (status.right - 15, top), lines);
    }
    /// Das große Symbol des Programms zu diesem Fenster. `false`, solange keines da ist
    pub fn large_icon_into(&self, canvas: &mut Canvas, window: &Window, area: Rect) -> bool {
        let path = path_of(window);
        let Some(image) = (if path.is_empty() { self.row.console.as_ref() } else { self.row.icons.iter().find(|icon| icon.0.eq_ignore_ascii_case(&path)).and_then(|icon| icon.1.as_ref()) }) else { return false };
        let [left, top, right, bottom] = [area.left, area.top, area.right, area.bottom].map(|place| self.fine(place * 256));
        placed(canvas, image, [left, top, right - left, bottom - top], 255, |color| self.tint.map_or(color, |tint| grafik::tinted(color, tint)));
        true
    }
    fn cell_into(&self, canvas: &mut Canvas, cache: &mut TextCache, cell: &Cell, spot: [i32; 4], ink: Color) {
        let path = match &cell.thing {
            Thing::Start => {
                let area = self.real_spot(spot);
                return grafik::moving_logo(&mut canvas.real(), area.left, area.top, area.width(), ink, self.start.ring.pose);
            }
            Thing::Search => {
                let area = self.real_spot(spot);
                let side = area.width() * 3 / 4;
                return sign(&mut canvas.real(), LENS, area.left + (area.width() - side) / 2, area.top + (area.height() - side) / 2, side, ink);
            }
            Thing::Program(path) => path.clone(),
            Thing::Parked(id) => self.find(*id).map(path_of).unwrap_or_default(),
            Thing::Bin => String::new(),
        };
        if let (Thing::Bin, Some(image)) = (&cell.thing, &self.row.bin) {
            return self.placed_into(canvas, image, spot);
        }
        let window = cell.windows.first().and_then(|&id| self.find(id));
        self.app_into(canvas, cache, &path, window.and_then(|window| picture(&window.icon)), spot);
    }
    fn placed_into(&self, canvas: &mut Canvas, image: &Surface, spot: [i32; 4]) {
        let [left, top, right, bottom] = spot.map(|place| self.fine(place));
        placed(canvas, image, [left, top, right - left, bottom - top], 255, |color| self.tint.map_or(color, |tint| grafik::tinted(color, tint)));
    }
    /// Symbol eines Programms, `own` ist das seines Fensters. `spot` in 1/256 Punkten
    pub fn app_into(&self, canvas: &mut Canvas, cache: &mut TextCache, path: &str, own: Option<Surface>, spot: [i32; 4]) {
        let large = if path.is_empty() { self.row.console.as_ref() } else { self.row.icons.iter().find(|icon| icon.0.eq_ignore_ascii_case(path)).and_then(|icon| icon.1.as_ref()) };
        if let Some(image) = large {
            return self.placed_into(canvas, image, spot);
        }
        // Bis das große vom Datenträger da ist, reicht das aus dem Startmenü.
        if let Some(image) = own.or_else(|| self.start.icon_of(path).and_then(picture)) {
            return self.placed_into(canvas, &image, spot);
        }
        // Ohne Symbol steht dort der Anfangsbuchstabe.
        let (area, name) = (near(spot), self.start.name_of(path));
        let (side, text) = (area.width(), name.chars().next().map(|c| Box::from(c.to_uppercase().collect::<String>())).unwrap_or(Box::from("")));
        let size = side * 14 / 24;
        canvas.rounded(&area, side * 9 / 40, grafik::accent(self.tint));
        canvas.text(cache, &BOLD, size, area.left + (side - BOLD.width(&text, size)) / 2, area.top + (side - BOLD.line(size)) / 2, &text, grafik::on_accent(self.tint));
    }
}
/// Nächste ganze Punkte
fn near(spot: [i32; 4]) -> Rect {
    let [left, top, right, bottom] = spot.map(|place| (place + 128).div_euclid(256));
    Rect::new(left, top, right, bottom)
}

#[cfg(feature = "selftest")]
fn move_to(d: &mut Desktop, place: (i32, i32)) {
    d.damage(grafik::pointer_area(d.pointer));
    d.pointer = place;
    d.damage(grafik::pointer_area(place));
    d.look();
}
/// Lässt Zeit vergehen, bis alles ruht. Gezeichnet wird nur ein Bild mittendrin und das letzte.
#[cfg(feature = "selftest")]
fn settle(d: &mut Desktop) {
    for i in 0..200 {
        d.row.zooms.iter_mut().for_each(|zoom| zoom.last = zoom.last.min(time::now() - 20 * MILLISECOND));
        d.row.flights.iter_mut().for_each(|flight| flight.since -= FLIGHT / 8);
        let next = d.animate_dock();
        if i == 3 || next.is_none() {
            d.paint();
        }
        if next.is_none() {
            return;
        }
    }
    panic!("Das Dock kommt nicht zur Ruhe");
}
/// Auf jedem Bildschirm und in jeder Größe steht ein ganzes Dock, und nur das unter der Maus wächst.
#[cfg(feature = "selftest")]
fn test_places() {
    let old = with(|d| (d.scale.percent(), d.dock.look)).unwrap();
    for (percent, sides) in [(100, [BAR_BOTTOM, BAR_RIGHT]), (150, [BAR_TOP, BAR_LEFT]), (200, [BAR_BOTTOM, BAR_LEFT])] {
        test_scale(percent);
        plug(&[(1024, 768)]);
        with(|d| for side in sides {
            d.set_bar(bar::Look(BAR_DOCK | BAR_GLASS | side));
            d.set_dock(Set::default());
            for at in 0..2 {
                let (area, name) = (d.area_on(at), [percent, side as i32, at as i32]);
                // Das erste Programm. Davor stehen Start und Lupe.
                let first = d.things().iter().position(|cell| !matches!(cell.thing, Thing::Start | Thing::Search)).unwrap();
                let icon = near(d.icon_spot(at, &d.plan_with(at, Zoom::default()).cells[first], 0));
                move_to(d, ((icon.left + icon.right) / 2, (icon.top + icon.bottom) / 2));
                settle(d);
                let (plan, status) = (d.plan(at), d.status_on(at));
                let pane = near(d.spot(at, plan.pane, (0, d.dock_thick() * 256)));
                assert!(pane.meet(&area) == pane && status.meet(&area) == status && pane.meet(&status).is_empty(), "{name:?}: {pane:?} {status:?}");
                assert!(d.hit_dock(d.pointer) == Some(Hit::Dock(first as u8)) && d.row.zooms[1 - at].amount == 0, "{name:?}");
            }
            assert_eq!(d.stale(&d.all()), None, "{percent} {side}: etwas bleibt stehen");
        });
        plug(&[]);
    }
    test_scale(old.0);
    with(|d| d.set_bar(old.1));
}

#[cfg(feature = "selftest")]
pub fn test() {
    use crate::println;
    let begun = time::now();
    assert!(Set::default().is_fine() && Set(0).is_fine() && Set(DOCK_ALL & !(DOCK_SIZE | DOCK_ZOOM)).is_fine() && !Set(DOCK_SIZES + 1).is_fine() && !Set(DOCK_ALL + 1).is_fine());
    // Auch ein sehr großes Fenster fliegt ins Dock. Eine Maske dafür wäre größer als alles, was es am Stück gibt.
    let [large, small] = [(2048, 1200), (64, 64)].map(|(width, height)| {
        let mut image = Surface::new(width, height, 0x123456).unwrap();
        cut(&mut image, Rect::new(0, 0, width, height), 20);
        image
    });
    assert!(large.read(0)[0] >> 24 == 0 && large.read(1199)[2047] >> 24 == 0 && large.read(0)[1000] == 0xff12_3456 && large.read(600)[0] == 0xff12_3456);
    for (y, own) in (0..32).map(|y| (y, y)).chain((1168..1200).map(|y| (y, y - 1136))) {
        assert!(large.read(y)[..32] == small.read(own)[..32] && large.read(y)[2016..] == small.read(own)[32..], "{y}");
    }
    drop((large, small));
    assert!(Set::default().side(bar::Look::default()) == 44 && Set::default().most(44) == 70 && !Set(9 * DOCK_ZOOM_ONE).is_fine());
    with(|d| {
        let (old, pointer, screen) = (d.dock.look, d.pointer, d.bounds);
        d.show_console();
        let console = d.active;
        let most = DOCK_ALL & !(DOCK_SIZE | DOCK_ZOOM) | DOCK_SIZES | DOCK_ZOOM_MOST * DOCK_ZOOM_ONE;
        let (low, high) = (bar_height_bits(BAR_LOW), bar_height_bits(BAR_HIGH));
        for (side, set, height) in [(BAR_BOTTOM, DOCK_FIRST, 0), (BAR_TOP, DOCK_FIRST, low), (BAR_LEFT, most, 0), (BAR_RIGHT, most, high), (BAR_BOTTOM, most, high), (BAR_RIGHT, 0, 0),
            (BAR_BOTTOM, DOCK_FIRST, high), (BAR_LEFT, 0, low), (BAR_RIGHT, 0, high)] {
            let set = Set(set);
            let glass = if set.0 == 0 { 0 } else { BAR_GLASS };
            d.set_bar(bar::Look(BAR_DOCK | glass | side | height | BAR_SECONDS | BAR_TWELVE | BAR_MOTION_NONE));
            d.set_dock(set);
            let name = [side, set.0, height];
            move_to(d, (screen.right / 2, screen.bottom / 2));
            settle(d);
            assert!(d.panes.is_empty() == (glass == 0));
            let status = d.status_on(0);
            let (count, work) = (d.plan(0).cells.len(), d.work_area());
            let (tall, wide) = d.clock_size(&d.clock_lines(&Inks::MILK));
            assert!(if d.dock.look.is_upright() { wide <= status.width() - 4 } else { wide + d.net_size() + 12 + 15 <= status.width() - 4 && tall <= status.height() - 4 }, "{name:?}: {tall} x {wide} in {status:?}");
            assert!(count >= 5 && status.meet(&screen) == status && status.meet(&work).is_empty(), "{name:?}");
            for i in 0..count {
                // Genau unter der Maus bleibt die Mitte, wo sie in Ruhe ist.
                let area = near(d.icon_spot(0, &d.plan_with(0, Zoom::default()).cells[i], 0));
                move_to(d, ((area.left + area.right) / 2, (area.top + area.bottom) / 2));
                settle(d);
                let plan = d.plan(0);
                let (icon, pane) = (near(d.icon_spot(0, &plan.cells[i], 0)), near(d.spot(0, plan.pane, (0, d.dock_thick() * 256))));
                let wide = icon.width();
                assert!((wide - plan.most).abs() <= 2 && icon.width() - icon.height() <= 1, "{name:?} {i}: {icon:?}");
                assert!(icon.meet(&screen) == icon && pane.meet(&screen) == pane && pane.meet(&status).is_empty(), "{name:?} {i}: {pane:?} {status:?}");
                assert!(plan.cells.windows(2).all(|two| two[0].to <= two[1].from));
                // Zu treffen ist es auch ganz außen am Bildschirm.
                let (x, y) = d.pointer;
                let edge = match side { BAR_BOTTOM => (x, screen.bottom - 1), BAR_TOP => (x, 0), BAR_LEFT => (0, y), _ => (screen.right - 1, y) };
                let wanted = match (&plan.cells[i].thing, plan.cells[i].windows.first()) {
                    (Thing::Start, _) => Hit::Start,
                    (Thing::Search, _) => Hit::Search,
                    (_, Some(&id)) => Hit::Taskbar(id),
                    _ => Hit::Dock(i as u8),
                };
                assert!([d.pointer, edge].iter().all(|&(x, y)| d.hit(x, y) == wanted), "{name:?} {i}: {:?}", d.hit(x, y));
                let label = d.dock_label().unwrap_or_else(|| panic!("{name:?} {i}: kein Schild bei {:?}", d.under)).0;
                assert!(label.meet(&screen) == label && label.meet(&icon).is_empty(), "{name:?} {i}: {label:?}");
                assert_eq!(if i == count / 2 { d.stale(&screen) } else { None }, None, "{name:?} {i}: etwas bleibt stehen");
            }
            assert!(d.hit((status.left + status.right) / 2, (status.top + status.bottom) / 2) == Hit::Clock && d.hit(screen.right - 1, if side == BAR_TOP { 0 } else { screen.bottom - 1 }) == Hit::Clock || side == BAR_LEFT);
            for _ in 0..2 {
                d.toggle_start();
                let menu = d.menu_area();
                let plan = d.plan(0);
                let zoomed = near(d.spot(0, plan.pane, (0, (UNDER + plan.most) * 256)));
                assert!(!d.start.open || menu.meet(&screen) == menu && menu.meet(&zoomed).is_empty(), "{name:?}: {menu:?} {zoomed:?}");
            }
            // Ein Fenster fliegt weg und kehrt mitten im Flug um.
            d.restore(console);
            settle(d);
            d.minimize(console);
            assert!(d.row.flights.len() == 1 && !d.find(console).unwrap().is_shown());
            d.row.flights[0].since -= FLIGHT / 2;
            d.animate_dock();
            let half = d.row.flights[0].now;
            d.restore(console);
            assert!(half > 0 && half < WHOLE && d.row.flights[0].from == half && d.active == console && d.find(console).unwrap().flying, "{name:?}: {half}");
            settle(d);
            assert!(!d.find(console).unwrap().flying);
            assert_eq!(d.stale(&screen), None, "{name:?}: nach dem Flug");
            d.minimize(console);
            settle(d);
            let parked = d.things().iter().any(|cell| cell.thing == Thing::Parked(console));
            assert!(parked != set.has(DOCK_INTO), "{name:?}");
            assert_eq!(d.stale(&screen), None, "{name:?}: verkleinert");
            d.restore(console);
            settle(d);
        }
        // Ein Klick startet. Wie das Symbol dabei hüpft, prüft `launch`.
        d.set_dock(Set::default());
        let bin = d.things().len() - 1;
        let files = d.things().iter().position(|cell| cell.thing == Thing::Program(start::FILES.into())).unwrap();
        d.press_dock(files as u8);
        d.press_dock(bin as u8);
        d.forget_launches();
        settle(d);
        assert!(start::next_chosen().as_deref() == Some(start::FILES) && start::next_chosen().as_deref() == Some(start::BIN));
        d.set_bar(old);
        d.pointer = pointer;
        d.damage(d.all());
        d.look();
    }).unwrap();
    test_places();
    println!("Test Dock: OK ({} ms)", (time::now() - begun) / MILLISECOND);
}
