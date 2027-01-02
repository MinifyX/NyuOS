// SPDX-License-Identifier: GPL-2.0-or-later
//! Wie das Fenster aussieht. Dieselbe Beschreibung zeichnet und sagt, wo man klicken kann, siehe `ui`.
use crate::{act::{self, key_of}, art, connect, disk, folder::*, jobs::Locked, labels, layer, net, signs, start, ui::{self, Font, Ui, LEFT}, Action, App, Drag, Overlay, Tab, GetKeyState, ON_CARD};
use alloc::{format, string::String, vec::Vec};
use grafik::{tabs::{self, Colors, Part, Strip}, theme::*, Rect};
use gui::{Height, BUTTON_RADIUS};
use ordner::{link::is_link, names::*, work::Info};

pub const TABS: i32 = tabs::HEIGHT;
const BAR: i32 = 50;
const STATUS: i32 = 32;
const SIDE: i32 = 230;
const PREVIEW: i32 = 328;
/// Die Karte darin mit dem Inhalt
pub const CARD: (i32, i32) = (300, 372);
const HEAD: i32 = 32;
const LINE: i32 = 34;
/// Überschrift einer Gruppe
const GROUP: i32 = 34;
/// So viel Rahmen liegt zwischen zwei Ordnern nebeneinander.
const GAP: i32 = 12;
/// Darunter fällt die Seitenleiste weg.
const NARROW: i32 = 640;
/// The card that asks for a password, and its color
pub const LOCKED_WIDTH: i32 = 456;
pub const PACKING_WIDTH: i32 = 500;
const ARCHIVE: u32 = 0x8f6120;
const BADGE: u32 = 0x55545e;
const RIGHT: u32 = LEFT | 2;
const CENTER: u32 = LEFT | 1;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn FileTimeToLocalFileTime(time: *const nt::Full, local: *mut nt::Full) -> i32;
    fn FileTimeToSystemTime(time: *const nt::Full, parts: *mut [u16; 8]) -> i32;
    fn SystemTimeToFileTime(parts: *const [u16; 8], time: *mut nt::Full) -> i32;
    fn LocalFileTimeToFileTime(local: *const nt::Full, time: *mut nt::Full) -> i32;
}
/// Tag seit 1601 und die Teile, alles nach Ortszeit
fn local(time: u64) -> Option<(u64, [u16; 8])> {
    let (mut local, mut parts) = (0, [0u16; 8]);
    let good = time != 0 && unsafe { FileTimeToLocalFileTime(&time, &mut local) != 0 && FileTimeToSystemTime(&local, &mut parts) != 0 };
    good.then_some((local / (24 * 3600 * 10_000_000), parts))
}
pub fn day(time: u64) -> Option<ordner::group::Day> {
    local(time).map(|(day, parts)| (day, parts[0], parts[1]))
}
/// Aus Jahr, Monat, Tag, Stunde, Minute und Sekunde der Ortszeit, 0 = geht nicht
pub fn time([year, month, day, hour, minute, second]: [u16; 6]) -> u64 {
    let (mut local, mut time) = (0, 0);
    let good = unsafe { SystemTimeToFileTime(&[year, month, 0, day, hour, minute, second, 0], &mut local) != 0 && LocalFileTimeToFileTime(&local, &mut time) != 0 };
    if good { time } else { 0 }
}
/// `14:35 Uhr`
pub fn clock(time: u64) -> String {
    local(time).map_or_else(String::new, |(_, parts)| format!("{}:{:02} Uhr", parts[4], parts[5]))
}
/// `24.12.2026 01:53`
pub fn date(time: u64) -> String {
    let Some((_, [year, month, _, day, hour, minute, ..])) = local(time) else { return String::new() };
    format!("{day:02}.{month:02}.{year} {hour:02}:{minute:02}")
}
/// Für die Liste: `Heute, 01:53` oder `24.12.2026`
pub fn short(time: u64, today: u64) -> String {
    match local(time) {
        Some((day, [_, _, _, _, hour, minute, ..])) if day == today => format!("Heute, {hour:02}:{minute:02}"),
        Some((_, [year, month, _, day, ..])) => format!("{day:02}.{month:02}.{year}"),
        None => String::new(),
    }
}
/// Dasselbe, nur heißt der Tag davor `Gestern`
pub fn lately(time: u64) -> String {
    let today = day(disk::now()).map_or(0, |day| day.0);
    if day(time).is_some_and(|day| day.0 + 1 == today) { "Gestern".into() } else { short(time, today) }
}
pub fn count(number: usize, one: &str, many: &str) -> String {
    if number == 1 { format!("1 {one}") } else { format!("{} {many}", ordner::names::number(number as u64)) }
}

/// Wo in einem Ordner was liegt
pub struct Grid {
    /// Spaltenköpfe
    pub head: Rect,
    pub body: Rect,
    pub columns: i32,
    cell: (i32, i32),
    list: bool,
    count: usize,
    /// Je Gruppe die Stelle ihres ersten Eintrags und wo ihre Überschrift anfängt
    groups: Vec<(usize, i32)>,
    height: i32,
    /// Auf der Startseite liegt alles woanders.
    page: Option<start::Page>,
}
impl Grid {
    pub fn height(&self) -> i32 {
        self.height
    }
    pub fn line(&self) -> i32 {
        self.cell.1
    }
    /// Fläche eines Eintrags, noch ohne das Rollen
    pub fn cell(&self, at: usize) -> Rect {
        if let Some(page) = &self.page {
            return page.cells.get(at).copied().unwrap_or_default().moved(self.body.left, self.body.top);
        }
        // Eine zugeklappte Gruppe fängt an derselben Stelle an wie die nächste, dazu gehört der Eintrag zur letzten davon.
        let group = self.groups.partition_point(|group| group.0 <= at).checked_sub(1).map(|group| self.groups[group]);
        let (start, top) = group.map_or((0, 0), |(start, top)| (start, top + GROUP));
        let (row, column) = ((at - start) as i32 / self.columns, (at - start) as i32 % self.columns);
        let edge = if self.list { 0 } else { 10 };
        Rect::sized(self.body.left + edge + column * self.cell.0, self.body.top + edge + top + row * self.cell.1, self.cell.0, self.cell.1)
    }
    /// Einträge, die in dieser Höhe zu sehen sind
    pub fn visible(&self, scroll: i32) -> core::ops::Range<usize> {
        let find = |y: i32, after: bool| {
            let (mut low, mut high) = (0, self.count);
            while low < high {
                let middle = (low + high) / 2;
                let cell = self.cell(middle).moved(0, -self.body.top);
                if if after { cell.bottom <= y } else { cell.top < y } { low = middle + 1 } else { high = middle }
            }
            low
        };
        find(scroll, true)..find(scroll + self.body.height(), false)
    }
    /// Der Eintrag daneben. In einer Liste gibt es keinen.
    pub fn beside(&self, at: usize, forward: bool) -> Option<usize> {
        let next = if forward { (at + 1).min(self.count.saturating_sub(1)) } else { at.saturating_sub(1) };
        (self.columns > 1 || next != at && self.cell(next).top == self.cell(at).top).then_some(next)
    }
    /// Der Eintrag darunter oder darüber, auch über eine Überschrift hinweg. Gibt es keinen, bleibt es bei `at`.
    pub fn next(&self, at: usize, down: bool) -> usize {
        let here = self.cell(at);
        let other = |i: &usize| self.cell(*i).top != here.top;
        let Some(first) = (if down { (at..self.count).find(other) } else { (0..at).rev().find(other) }) else { return at };
        let top = self.cell(first).top;
        let fits = |i: &usize| self.cell(*i).top == top && self.cell(*i).left <= here.left;
        if down { (first..self.count).take_while(fits).last() } else { (0..=first).rev().find(fits) }.unwrap_or(first)
    }
}
pub struct Layout {
    pub side: Option<Rect>,
    pub panes: Vec<Rect>,
    preview: Option<Rect>,
    status: Rect,
    pub job: Option<Rect>,
}

/// Das Zeichen eines Orts, so steht es auf dem Tab.
pub fn sign_of(canvas: &mut grafik::Canvas, place: &Place, x: i32, y: i32, side: i32) {
    match place {
        Place::Start => art::lines(canvas, art::HOME, x, y, side, ui::washed(0x2f8fe0)),
        Place::Bin => art::lines(canvas, art::BIN, x, y, side, ui::washed(ACCENT)),
        Place::Network => art::lines(canvas, net::NET, x, y, side, ui::washed(net::COLOR)),
        Place::Tagged(_) => art::lines(canvas, labels::SIGN, x, y, side, ui::washed(INK)),
        Place::Folder(path) if parent(path).is_none() && disk::is_far(path) => art::lines(canvas, net::NAS, x, y, side, ui::washed(net::COLOR)),
        Place::Folder(path) if parent(path).is_none() => art::lines(canvas, art::DRIVE, x, y, side, ui::washed(0x2f8fe0)),
        Place::Folder(_) => art::draw(canvas, art::Kind::Folder, x, y, side, ui::tint()),
    }
}
impl App {
    pub fn layout(&self, client: Rect) -> Layout {
        let mut bottom = client.bottom - STATUS;
        let status = Rect::new(0, bottom, client.right, client.bottom);
        let job = self.job.as_ref().map(|_| {
            let height = self.job_height(bottom - TABS - BAR);
            bottom -= height;
            Rect::new(0, bottom, client.right, bottom + height)
        });
        let top = TABS + BAR;
        let side = (client.right >= NARROW).then(|| Rect::new(0, top, SIDE, bottom));
        let left = side.map_or(0, |side| side.right);
        // Neben den Orten liegt der Inhalt als eigene Fläche mit etwas Luft zum Rand.
        let edge = if side.is_some() { client.right - 10 } else { client.right };
        let mut right = edge;
        let preview = (self.preview_on && right - left >= 560).then(|| {
            right -= PREVIEW;
            Rect::new(right, top, edge, bottom)
        });
        let count = self.tab().panes.len() as i32;
        if count > 1 && preview.is_some() {
            right -= GAP;
        }
        let width = (right - left - GAP * (count - 1)) / count;
        let panes = (0..count).map(|i| (i, left + i * (width + GAP))).map(|(i, left)| Rect::new(left, top, if i + 1 == count { right } else { left + width }, bottom)).collect();
        Layout { side, panes, preview, status, job }
    }
    pub fn grid(&self, pane: usize, area: Rect) -> Grid {
        let split = self.tab().panes.len() > 1;
        let pane = &self.tab().panes[pane];
        let top = area.top + if split { 34 } else { 0 } + if pane.place == Place::Bin { 52 } else { 0 };
        if matches!(pane.place, Place::Start | Place::Network) {
            let body = Rect::new(area.left, top, area.right, area.bottom.max(top));
            let page = if pane.place == Place::Network { net::page(pane, body.width()) } else { start::Page::new(pane, body.width()) };
            return Grid { head: Rect { bottom: top, ..body }, body, columns: 1, cell: (body.width(), LINE), list: true, count: pane.shown.len(), groups: Vec::new(), height: page.height, page: Some(page) };
        }
        let list = pane.view.look == Look::List;
        let head = Rect::new(area.left, top, area.right, top + if list { HEAD } else { 0 });
        let body = Rect::new(area.left, head.bottom, area.right, area.bottom.max(head.bottom));
        let (columns, cell) = match pane.view.look {
            Look::List => (1, (body.width(), LINE)),
            look => {
                let (wide, high) = match look {
                    Look::Small => (104, 88),
                    Look::Medium => (124, 118),
                    _ => (170, 172),
                };
                let columns = ((body.width() - 24) / wide).max(1);
                (columns, ((body.width() - 24) / columns, high))
            }
        };
        let count = pane.shown.len();
        let rows = |count: usize| (count as i32 + columns - 1) / columns * cell.1;
        let mut height = 0;
        let groups: Vec<_> = pane.groups.iter().map(|group| {
            let top = height;
            height += GROUP + if group.closed { 0 } else { rows(group.count) };
            (group.start, top)
        }).collect();
        if groups.is_empty() {
            height = rows(count);
        }
        Grid { head, body, columns, cell, list, count, groups, height: height + if list { 8 } else { 24 }, page: None }
    }
    /// Beschreibt das ganze Fenster und zeichnet es, wenn `dc` nicht 0 ist.
    pub fn view(&self, client: Rect, dc: u64) -> Ui<'_> {
        if let Some(connect) = &self.connect {
            return connect::view(self, connect, client, dc);
        }
        let mut ui = Ui::new(self, dc, client);
        if let Some(desk) = &self.desk {
            self.desk_items(desk, &mut ui);
            return ui;
        }
        let layout = self.layout(client);
        ui.fill(client, FRAME);
        for (i, &area) in layout.panes.iter().enumerate() {
            ui.fill(area, SURFACE);
            self.draw_pane(&mut ui, i, area);
        }
        if let Some(area) = layout.preview {
            self.draw_preview(&mut ui, area);
        }
        let sheets = layout.panes.iter().chain(&layout.preview).copied();
        if layout.panes.len() > 1 {
            // Zwei Ordner sind zwei Karten, jede mit eigenem Rand. Der dunklere gehört zu der, in der man gerade arbeitet.
            for (i, sheet) in sheets.enumerate() {
                self.draw_edge(&mut ui, &sheet, if i == self.tab().active { CONTROL } else { BORDER });
            }
        } else if layout.side.is_some() {
            sheets.reduce(|all, one| all.join(&one)).into_iter().for_each(|sheet| ui.corners(&sheet, 14, FRAME, FRAME));
        }
        if let Some(area) = layout.side {
            self.draw_side(&mut ui, area);
        }
        self.draw_status(&mut ui, layout.status);
        if let Some(area) = layout.job {
            self.draw_job(&mut ui, area);
        }
        self.draw_bar(&mut ui, Rect::new(0, TABS, client.right, TABS + BAR));
        self.draw_tabs(&mut ui, Rect::new(0, 0, client.right, TABS));
        if self.overlay().is_some() {
            ui.items.clear();
        }
        match self.overlay() {
            Some(Overlay::Question) => self.draw_question(&mut ui),
            Some(Overlay::Locked) => self.draw_locked(&mut ui),
            Some(Overlay::Packing) => self.draw_packing(&mut ui),
            Some(Overlay::Report) => self.draw_report(&mut ui),
            Some(Overlay::Commands) => self.draw_commands(&mut ui),
            None => {}
        }
        if self.overlay().is_some() {
            // Auch dann lässt sich das Fenster noch schließen.
            for (area, part) in self.strip(client).parts() {
                if let Part::Button(button) = part {
                    ui.items.insert(0, (area, Action::Caption(button)));
                }
            }
        }
        if !self.maximized {
            let Rect { right, bottom, .. } = client;
            for edge in [Rect::new(0, 0, right, 1), Rect::new(0, 0, 1, bottom), Rect::new(right - 1, 0, right, bottom), Rect::new(0, bottom - 1, right, bottom)] {
                ui.fill(edge, BORDER);
            }
        }
        ui
    }
    /// Dieselben Karten für den Schreibtisch, dort füllen sie ein eigenes Fenster.
    pub fn card_view(&self, client: Rect, dc: u64) -> Ui<'_> {
        let mut ui = Ui::new(self, dc, client);
        ui.fill(client, SURFACE);
        match self.overlay() {
            Some(Overlay::Question) => self.draw_question(&mut ui),
            Some(Overlay::Locked) => self.draw_locked(&mut ui),
            Some(Overlay::Packing) => self.draw_packing(&mut ui),
            Some(Overlay::Report) => self.draw_report(&mut ui),
            _ => self.draw_job(&mut ui, client),
        }
        ui
    }
    pub fn glyph(&self, ui: &mut Ui, area: Rect, action: Action, lines: art::Lines, on: bool, enabled: bool) {
        if enabled {
            ui.item(area, action);
        }
        let (hot, focus) = (enabled && ui.hot(action), ui.focused(action));
        let back = if on || hot { SURFACE } else { FRAME };
        if on || hot || focus {
            ui.round(&area, BUTTON_RADIUS, back, if focus { CONTROL } else { back });
        }
        let side = 18;
        let place = Rect::sized(area.left + (area.width() - side) / 2, area.top + (area.height() - side) / 2, side, side);
        ui.picture(place, back, |canvas| art::lines(canvas, lines, 0, 0, side, ui::washed(if enabled { INK } else { FAINT })));
    }
    pub fn strip(&self, client: Rect) -> Strip {
        Strip::new(client.right, self.tabs.len(), self.tab, self.tab_scroll, false, Strip::ALL)
    }
    /// Tabs und die Knöpfe des Fensters
    fn draw_tabs(&self, ui: &mut Ui, area: Rect) {
        let strip = self.strip(ui.client);
        let action = |part| match part {
            Part::Tab(at) => Action::Tab(at),
            Part::Close(at) => Action::CloseTab(at),
            Part::New => Action::NewTab,
            Part::Menu => Action::Nothing,
            Part::Back => Action::Roll(false),
            Part::Forward => Action::Roll(true),
            Part::Button(button) => Action::Caption(button),
        };
        strip.parts().for_each(|(area, part)| ui.item(area, action(part)));
        if !ui.draws(&area) {
            return;
        }
        let over = match &self.drag {
            Drag::Files { over, .. } => *over,
            _ if self.pressed.is_some() => self.pressed.filter(|&pressed| ui.hot(pressed)),
            _ => self.hot.or(self.keys.then_some(self.focus)),
        };
        let washed = |colors: Colors| Colors { back: ui::washed(colors.back), front: ui::washed(colors.front), ink: ui::washed(colors.ink), text: colors.text.map(ui::washed),
            muted: ui::washed(colors.muted), line: ui::washed(colors.line), hover: ui::washed(colors.hover) };
        let state = tabs::State { colors: washed(Colors { back: TAB_BACK, front: FRAME, ..tabs::LIGHT }), active: self.front, maximized: self.maximized, pressed: self.pressed.is_some(), shift: &self.shift,
            hot: strip.parts().map(|one| one.1).find(|&part| over == Some(action(part))) };
        // Wo ein Auftrag läuft, steht er statt des Ordners im Tab.
        let job = |tab: &Tab| self.job.as_ref().filter(|job| tab.panes.iter().any(|pane| pane.id == job.pane));
        let titles: Vec<String> = self.tabs.iter().map(|tab| job(tab).map_or_else(|| tab.panes[tab.active].place.title(), |job| job.title.clone())).collect();
        let titles: Vec<&str> = titles.iter().map(String::as_str).collect();
        ui.picture(area, TAB_BACK, |canvas| {
            tabs::draw(canvas, &mut self.letters.borrow_mut(), &strip, &state, &titles, &mut |canvas, at, x, y| {
                let tab = &self.tabs[at];
                match &tab.panes[tab.active].place {
                    _ if job(tab).is_some() => grafik::loading(canvas, x, y, 18, ui::washed(INK), unsafe { client::kernel32::GetTickCount64() }),
                    place => sign_of(canvas, place, x, y, 18),
                }
            });
        });
    }
    /// Platz der Pfadleiste und des Suchfelds
    pub fn bar_places(&self, client: Rect) -> (Rect, Rect) {
        let wide = client.right >= NARROW;
        let search = if wide { 190 } else { 130 };
        let right = client.right - 12 - if wide { 4 * 38 } else { 2 * 38 };
        let find = Rect::new(right - search - 6, TABS + 9, right - 6, TABS + 41);
        (Rect::new(12 + 3 * 36 + 6, TABS + 9, find.left - 10, TABS + 41), find)
    }
    fn draw_bar(&self, ui: &mut Ui, area: Rect) {
        let pane = self.pane();
        ui.fill(area, FRAME);
        // Über einem Laufwerk liegt die Startseite.
        let up = pane.place.folder().is_some();
        for (i, (action, lines, enabled)) in [(Action::Back, art::LEFT, !pane.back.is_empty()), (Action::Forward, art::RIGHT, !pane.forward.is_empty()), (Action::Up, art::UP, up)].into_iter().enumerate() {
            self.glyph(ui, Rect::sized(12 + 36 * i as i32, area.top + 9, 32, 32), action, lines, false, enabled);
        }
        let (path, find) = self.bar_places(ui.client);
        let wide = ui.client.right >= NARROW;
        let looks: &[(Action, art::Lines, bool)] = &[(Action::Look, art::LIST, false), (Action::Split, art::SPLIT, self.tab().panes.len() > 1), (Action::Preview, art::PREVIEW, self.preview_on), (Action::More, art::MORE, false)];
        for (i, &(action, lines, on)) in looks.iter().filter(|one| wide || matches!(one.0, Action::Look | Action::More)).enumerate() {
            self.glyph(ui, Rect::sized(find.right + 6 + 38 * i as i32, area.top + 9, 32, 32), action, lines, on, action != Action::Look || !matches!(pane.place, Place::Start | Place::Network));
        }
        // Das Feld selbst liegt darüber, hier steht sein Rahmen und der Text, solange es verdeckt ist.
        ui.lift(&find, BUTTON_RADIUS, SURFACE, Height::Button);
        if self.overlay().is_some() {
            ui.text(Rect { left: find.left + 8, ..find }, MUTED, if pane.filter.is_empty() { "Suchen, auch #Tag" } else { &pane.filter });
        }
        // Pfadleiste: leer anklicken öffnet das Feld zum Tippen
        ui.item(path, Action::Address);
        ui.lift(&path, BUTTON_RADIUS, if ui.hot(Action::Address) { SURFACE } else { CANVAS }, Height::Button);
        if self.address {
            return;
        }
        let parts = crumbs(&pane.place);
        let widths: Vec<i32> = parts.iter().map(|part| (ui.measure(Font::Normal, &part.0) + 16).min(220)).collect();
        // Passt nicht alles hin, fehlt vorn etwas.
        let mut skip = 0;
        while skip + 1 < parts.len() && widths[skip..].iter().map(|width| width + 14).sum::<i32>() + if skip > 0 { 30 } else { 0 } > path.width() - 8 {
            skip += 1;
        }
        let mut x = path.left + 4;
        if pane.place == Place::Start {
            ui.picture(Rect::sized(x + 6, path.top + 7, 18, 18), CANVAS, |canvas| art::lines(canvas, art::HOME, 0, 0, 18, ui::washed(INK)));
            x += 22;
        }
        if skip > 0 {
            ui.write(Font::Normal, Rect::sized(x, path.top, 26, 32), MUTED, "…", CENTER);
            x += 26;
        }
        for (i, (part, width)) in parts.iter().zip(widths).enumerate().skip(skip) {
            let area = Rect::sized(x, path.top + 3, width.min(path.right - x - 4), 26);
            let action = Action::Crumb(i);
            ui.items.insert(0, (area, action));
            if ui.hot(action) || self.drops(action) {
                ui.round(&area, 6, ELEVATED, ELEVATED);
            }
            let last = i + 1 == parts.len();
            ui.write(Font::Normal, area, if last { INK } else { MUTED }, &part.0, CENTER);
            x += width;
            if !last {
                ui.write(Font::Normal, Rect::sized(x, path.top, 14, 32), FAINT, "›", CENTER);
                x += 14;
            }
        }
    }
    /// Würde Gezogenes hier landen?
    pub fn drops(&self, action: Action) -> bool {
        matches!(&self.drag, Drag::Files { over: Some(over), .. } if *over == action)
    }
    /// Rand und runde Ecken einer Karte, die ihren Platz ganz ausfüllt
    fn draw_edge(&self, ui: &mut Ui, area: &Rect, color: u32) {
        for edge in [Rect { bottom: area.top + 1, ..*area }, Rect { top: area.bottom - 1, ..*area }, Rect { right: area.left + 1, ..*area }, Rect { left: area.right - 1, ..*area }] {
            ui.fill(edge, color);
        }
        ui.corners(area, 14, FRAME, color);
    }
    fn draw_pane(&self, ui: &mut Ui, index: usize, area: Rect) {
        let pane = &self.tab().panes[index];
        let grid = self.grid(index, area);
        let active = index == self.tab().active;
        ui.clip(Some(area));
        if self.tab().panes.len() > 1 {
            let title = Rect { bottom: area.top + 34, ..area };
            ui.fill(title, if active { SURFACE } else { CANVAS });
            if active {
                ui.fill(Rect { top: title.bottom - 2, ..title }, ACCENT);
            }
            ui.write(if active { Font::Section } else { Font::Normal }, Rect { left: title.left + 16, right: title.right - 8, ..title }, if active { INK } else { MUTED }, &pane.place.title(), LEFT);
        }
        if self.drops(Action::Space(index)) {
            ui.round(&Rect { left: grid.body.left + 2, right: grid.body.right - 2, bottom: grid.body.bottom - 2, ..grid.body }, 6, CANVAS, CONTROL);
        }
        if pane.place == Place::Bin {
            let band = Rect::sized(area.left, grid.head.top - 52, area.width(), 52);
            let left = ui.buttons(band.right - 14, band.top + 10, &[("Wiederherstellen", Action::Restore, false), (if area.width() < 480 { "Leeren" } else { "Papierkorb leeren" }, Action::Empty, true)]);
            let text = if pane.shown.is_empty() { "Hier landet, was du löschst." } else { "Bleibt hier, bis du ihn leerst." };
            if left - band.left > 200 {
                ui.text(Rect { left: band.left + 18, right: left - 10, ..band }, MUTED, text);
            }
            ui.fill(Rect { top: band.bottom - 1, ..band }, HAIRLINE);
        }
        if grid.list && grid.page.is_none() {
            self.draw_head(ui, index, &grid);
        }
        ui.clip(None);
        ui.clip(Some(grid.body));
        for (at, (group, &(_, top))) in pane.groups.iter().zip(&grid.groups).enumerate() {
            let y = grid.body.top + top - pane.scroll + if grid.list { 0 } else { 10 };
            let place = Rect { left: grid.body.left + 6, right: grid.body.right - 14, top: y + 1, bottom: y + GROUP - 1 };
            if place.bottom > grid.body.top && place.top < grid.body.bottom {
                self.draw_group(ui, Action::Group(index, at), group, place);
            }
        }
        if let Some(page) = grid.page.as_ref().filter(|_| !pane.loading || !pane.entries.is_empty()) {
            if pane.place == Place::Network { self.draw_network(ui, index, &grid, page, active) } else { self.draw_start(ui, index, &grid, page, active) }
        }
        for at in grid.visible(pane.scroll).filter(|_| grid.page.is_none()) {
            let cell = grid.cell(at).moved(0, -pane.scroll);
            if let Some(entry) = pane.at(at) {
                if grid.list { self.draw_line(ui, index, at, entry, cell, active) } else { self.draw_tile(ui, index, at, entry, cell, active) }
            }
        }
        if pane.shown.is_empty() && pane.groups.is_empty() && !pane.loading && grid.page.is_none() {
            let text = match pane.error {
                Some(5) => "Für diesen Ordner fehlen dir die Rechte.".into(),
                Some(53 | 59 | 64 | 121) => disk::SILENT.into(),
                Some(67) => "Diese Freigabe gibt es dort nicht.".into(),
                Some(2 | 3) => "Diesen Ordner gibt es nicht mehr.".into(),
                Some(error) => format!("Dieser Ordner {}.", disk::reason(error)),
                None if !pane.filter.is_empty() => format!("Nichts gefunden zu „{}“.", pane.filter),
                None if pane.place == Place::Bin => "Der Papierkorb ist leer.".into(),
                None if matches!(pane.place, Place::Tagged(_)) => "Damit gibt es noch keine Datei.".into(),
                None if pane.place.is_server() => "Dieses Gerät gibt keine Ordner frei.".into(),
                None => "Dieser Ordner ist leer.".into(),
            };
            ui.write(Font::Normal, Rect::sized(grid.body.left + 12, grid.body.top + 40, grid.body.width() - 24, 24), MUTED, &text, CENTER);
        }
        // Zuletzt, damit die Einträge darauf zuerst zählen
        ui.item(grid.body, Action::Space(index));
        if let Some(thumb) = self.thumb(index, &grid) {
            ui.items.insert(0, (Rect { left: thumb.left - 6, right: grid.body.right, ..thumb }, Action::Thumb(index)));
            let hot = ui.hot(Action::Thumb(index)) || matches!(self.drag, Drag::Thumb { pane, .. } if pane == index);
            ui.pill(&thumb, if hot { CONTROL } else { BORDER });
        }
        if let Drag::Band { pane: band, from, to } = self.drag {
            if band == index {
                let y = |y: i32| y + grid.body.top - pane.scroll;
                let area = Rect::new(from.0.min(to.0), y(from.1.min(to.1)), from.0.max(to.0), y(from.1.max(to.1)));
                for edge in [Rect { bottom: area.top + 1, ..area }, Rect { top: area.bottom - 1, ..area }, Rect { right: area.left + 1, ..area }, Rect { left: area.right - 1, ..area }] {
                    ui.fill(edge, CONTROL);
                }
            }
        }
        ui.clip(None);
    }
    /// Der Griff zum Rollen, wenn nicht alles hinpasst
    pub fn thumb(&self, index: usize, grid: &Grid) -> Option<Rect> {
        let (all, room) = (i64::from(grid.height()), i64::from(grid.body.height()));
        if all <= room || room < 40 {
            return None;
        }
        let height = (room * room / all).max(36);
        let top = i64::from(self.tab().panes[index].scroll) * (room - height) / (all - room);
        Some(Rect::sized(grid.body.right - 9, grid.body.top + top as i32, 6, height as i32))
    }
    /// Überschrift mit Pfeil, Name und Anzahl
    fn draw_group(&self, ui: &mut Ui, action: Action, group: &Group, place: Rect) {
        ui.item(place, action);
        let back = if ui.hot(action) { CANVAS } else { SURFACE };
        if back != SURFACE || ui.focused(action) {
            ui.round(&place, CONTROL_RADIUS, back, if ui.focused(action) { CONTROL } else { back });
        }
        ui.picture(Rect::sized(place.left + 10, place.top + 9, 14, 14), back,
            |canvas| art::lines(canvas, if group.closed { art::RIGHT } else { art::DOWN }, 0, 0, 14, ui::washed(INK)));
        let area = Rect { left: place.left + 32, right: place.right - 8, ..place };
        ui.write(Font::Section, area, INK, &group.title, LEFT);
        let width = ui.measure(Font::Section, &group.title);
        ui.text(Rect { left: area.left + width + 8, ..area }, MUTED, &ordner::names::number(group.count as u64));
    }
    /// Spalten mit linkem und rechtem Rand. Was nicht mehr hinpasst, fällt weg, das Seltenste zuerst.
    fn columns(pane: &Pane, area: &Rect) -> Vec<(Sort, i32, i32)> {
        // Von links nach rechts, die Größe steht immer am Rand.
        const ORDER: [(Sort, i32); 10] = [(Sort::Tags, 190), (Sort::Folder, 130), (Sort::Time, 130), (Sort::Created, 130), (Sort::Taken, 130), (Sort::Opened, 140), (Sort::Kind, 120), (Sort::Ending, 80), (Sort::Marks, 90), (Sort::Size, 86)];
        let mut all: Vec<_> = ORDER.into_iter().filter(|one| pane.view.has(one.0) && match one.0 {
            Sort::Tags => pane.labelled,
            Sort::Folder => matches!(pane.place, Place::Tagged(_)),
            _ => true,
        }).collect();
        while all.iter().map(|one| one.1).sum::<i32>() + 230 > area.width() {
            let Some(at) = (0..all.len()).max_by_key(|&at| match all[at].0 { Sort::Size => 0, Sort::Tags => 1, Sort::Folder => 2, sort => sort.number() + 2 }) else { break };
            all.remove(at);
        }
        let mut right = area.right - 18;
        let mut found: Vec<_> = all.into_iter().rev().map(|(sort, width)| {
            right -= width;
            (sort, right, right + width - if sort == Sort::Size { 0 } else { 8 })
        }).collect();
        found.push((Sort::Name, area.left + 44, right - 10));
        found
    }
    fn draw_head(&self, ui: &mut Ui, index: usize, grid: &Grid) {
        let pane = &self.tab().panes[index];
        ui.item(Rect { left: grid.head.right - 18, ..grid.head }, Action::Heads(index));
        for (sort, left, right) in Self::columns(pane, &grid.head) {
            let action = Action::Column(index, sort);
            let area = Rect { left: if sort == Sort::Name { grid.head.left + 14 } else { left }, right, ..grid.head };
            ui.item(area, action);
            let mut name: String = SORTS.iter().find(|one| one.0 == sort).map_or("", |one| one.1).into();
            if pane.place == Place::Bin && sort == Sort::Time {
                name = "Gelöscht".into();
            }
            let here = pane.view.sort == sort;
            if here {
                name += if pane.view.down { "  ↓" } else { "  ↑" };
            }
            ui.write(Font::Normal, area, if here || ui.hot(action) { INK } else { MUTED }, &name, if sort == Sort::Size { RIGHT } else { LEFT });
        }
        ui.fill(Rect { top: grid.head.bottom - 1, ..grid.head }, HAIRLINE);
    }
    /// Hintergrund eines Eintrags und die Farbe dahinter
    pub fn draw_back(&self, ui: &mut Ui, index: usize, at: usize, entry: &Entry, area: Rect, active: bool) -> u32 {
        let pane = &self.tab().panes[index];
        let action = Action::Row(index, at);
        ui.item(area, action);
        let drop = self.drops(action);
        let back = match (entry.selected || drop, active) {
            (true, true) => SELECTED,
            (true, false) => ELEVATED,
            _ if ui.hot(action) => CANVAS,
            _ => SURFACE,
        };
        let line = if drop || self.keys && active && pane.cursor == at { CONTROL } else { back };
        if back != SURFACE || line != back {
            ui.round(&area, CONTROL_RADIUS, back, line);
        }
        back
    }
    pub fn draw_icon(&self, ui: &Ui, entry: &Entry, back: u32, x: i32, y: i32, side: i32) {
        if entry.link.is_some() {
            return ui.picture(Rect::sized(x, y, side, side).grown(1), back, |canvas| layer::icon(self, entry, side, canvas.scale()).on(canvas));
        }
        match self.icons.get(&entry.path) {
            Some(&icon) if icon != 0 => {
                // Symbole aus Programmen sind 32 Punkte groß, größer würden sie unscharf.
                let real = side.min(48);
                ui.icon(icon, x + (side - real) / 2, y + (side - real) / 2, real);
            }
            _ => ui.picture(Rect::sized(x, y, side, side), back, |canvas| art::draw(canvas, entry.kind, 0, 0, side, ui::tint())),
        }
    }
    fn draw_line(&self, ui: &mut Ui, index: usize, at: usize, entry: &Entry, area: Rect, active: bool) {
        let back = self.draw_back(ui, index, at, entry, Rect { left: area.left + 6, right: area.right - 14, top: area.top + 1, bottom: area.bottom - 1 }, active);
        self.draw_icon(ui, entry, back, area.left + 16, area.top + 7, 20);
        let faint = entry.hidden || self.is_cut(entry);
        let today = day(disk::now()).map_or(0, |day| day.0);
        for (sort, left, right) in Self::columns(&self.tab().panes[index], &area) {
            if sort == Sort::Name && self.renames(index, at) {
                continue;
            }
            let place = Rect { left, right, ..area };
            match sort {
                Sort::Name => ui.text(place, if faint { MUTED } else { INK }, &entry.title()),
                Sort::Ending => ui.text(place, MUTED, &text(entry.ending())),
                Sort::Marks => ui.text(place, MUTED, &entry.marks()),
                Sort::Tags => labels::line(ui, &entry.labels, place, back),
                Sort::Folder => ui.text(place, MUTED, entry.origin()),
                Sort::Kind if is_link(&entry.name) && !entry.folder => ui.text(place, MUTED, "Verknüpfung"),
                Sort::Kind => ui.text(place, MUTED, &entry.kind.text(&entry.name)),
                Sort::Size if !entry.folder || entry.from.is_some() => ui.write(Font::Normal, place, MUTED, &size(entry.size), RIGHT),
                Sort::Size => {}
                time => ui.text(place, MUTED, &short(entry.time_of(time), today)),
            }
        }
    }
    fn draw_tile(&self, ui: &mut Ui, index: usize, at: usize, entry: &Entry, area: Rect, active: bool) {
        let place = Rect { left: area.left + 3, right: area.right - 3, top: area.top + 3, bottom: area.bottom - 3 };
        let back = self.draw_back(ui, index, at, entry, place, active);
        let side = match self.tab().panes[index].view.look {
            Look::Small => 32,
            Look::Medium => 56,
            _ => 104,
        };
        self.draw_icon(ui, entry, back, (area.left + area.right - side) / 2, place.top + 8, side);
        if !self.renames(index, at) {
            let area = Rect { left: place.left + 6, right: place.right - 6, top: place.top + side + 11, bottom: place.bottom - 2 };
            let faint = entry.hidden || self.is_cut(entry);
            // Bis zu zwei Zeilen, auch mitten im Wort umbrochen: DT_CENTER, DT_WORDBREAK, DT_EDITCONTROL
            ui.write(Font::Normal, area, if faint { MUTED } else { INK }, &entry.title(), 0x2011);
        }
        labels::dots(ui, entry, Rect { top: place.top + 4, ..place }, back);
    }
    fn renames(&self, index: usize, at: usize) -> bool {
        self.renaming.is_some() && index == self.tab().active && at == self.pane().cursor
    }
    /// Wo das Feld zum Umbenennen steht
    pub fn rename_place(&self, client: Rect) -> Option<Rect> {
        self.renaming.as_ref()?;
        let index = self.tab().active;
        let pane = self.pane();
        let grid = self.grid(index, self.layout(client).panes[index]);
        let cell = grid.cell(pane.cursor).moved(0, -pane.scroll);
        let place = if grid.list {
            Rect { left: cell.left + 40, right: Self::columns(pane, &cell).last().map_or(0, |name| name.2), top: cell.top + 3, bottom: cell.bottom - 3 }
        } else {
            Rect { left: cell.left + 6, right: cell.right - 6, top: cell.bottom - if pane.view.look == Look::Small { 42 } else { 46 }, bottom: cell.bottom - if pane.view.look == Look::Small { 14 } else { 18 } }
        };
        (place.top >= grid.body.top && place.bottom <= grid.body.bottom).then_some(place)
    }
    fn draw_preview(&self, ui: &mut Ui, area: Rect) {
        ui.clip(Some(area));
        ui.fill(area, CANVAS);
        ui.fill(Rect { right: area.left + 1, ..area }, HAIRLINE);
        let (left, width) = (area.left + 14, area.width() - 28);
        let mut y = area.top + 14;
        let pane = self.pane();
        let selected = pane.selected().count();
        let Some(entry) = pane.only() else {
            let text = if selected == 0 { "Wähle etwas aus, dann steht es hier." } else { "" };
            ui.write(Font::Normal, Rect::sized(left, y, width, 60), MUTED, text, 0x10);
            if selected > 1 {
                ui.write(Font::Section, Rect::sized(left, y, width, 24), INK, &count_text(selected), LEFT);
                let bytes: u64 = pane.selected().map(|entry| entry.size).sum();
                ui.text(Rect::sized(left, y + 26, width, 22), MUTED, &size(bytes));
                if self.can_label() {
                    labels::card(self, ui, left, y + 62, width);
                }
            }
            ui.clip(None);
            return;
        };
        let ready = self.preview.as_ref().filter(|ready| ready.path == entry.path && ready.time == entry.time);
        let (mut real, mut count) = (None, None);
        match ready.map(|ready| &ready.shown) {
            Some(Ok(view)) => {
                real = ready.and_then(|ready| ready.real);
                count = view.borrow().count();
                let place = Rect::sized(left, y, width, CARD.1.min(area.height() - 170).max(80));
                ui.picture(place, SURFACE, |canvas| {
                    view.borrow_mut().draw(canvas, &mut self.letters.borrow_mut(), &Rect::sized(0, 0, place.width(), place.height()), false);
                });
                // Sie merkt sich, wo beim letzten Zeichnen etwas lag.
                view.borrow().hits.iter().for_each(|(area, act)| ui.item(area.moved(place.left, place.top), Action::Inside(*act)));
                ui.corners(&place, 12, CANVAS, CANVAS);
                y = place.bottom + 14;
            }
            _ if entry.is_drive() => {
                signs::card(ui, entry.path.first() == Some(&67), left, y, CANVAS);
                y += 60;
            }
            _ if entry.is_net() && entry.extra != Extra::Offer => {
                ui.sign_in(&Rect::sized(left, y, 44, 44), net::COLOR, net::NAS);
                y += 60;
            }
            _ => {
                self.draw_icon(ui, entry, CANVAS, left + (width - 96) / 2, y + 10, 96);
                y += 126;
            }
        }
        for line in wrap(ui, &text(&entry.name), width).iter().take(4) {
            ui.write(Font::Section, Rect::sized(left, y, width + 4, 22), INK, line, LEFT);
            y += 22;
        }
        y += 8;
        let mut facts: Vec<(&str, String)> = alloc::vec![("Art", match &entry.extra {
            Extra::Drive { .. } => "Laufwerk".into(),
            Extra::Share { .. } => "Netzlaufwerk".into(),
            Extra::Device { .. } => "Gerät im Netz".into(),
            Extra::Offer => "Freigabe".into(),
            _ => entry.kind.text(&entry.name),
        })];
        if let Extra::Share { space, remote, .. } = &entry.extra {
            facts.push(("Liegt auf", remote.clone()));
            facts.extend(space.iter().flat_map(|space| [("Frei", size(space.1)), ("Ganz", size(space.0))]));
        }
        if let Extra::Drive { all, free } = entry.extra {
            if all > 0 {
                facts.extend([("Frei", size(free)), ("Ganz", size(all))]);
            }
        } else if !entry.folder || entry.from.is_some() {
            facts.push(("Größe", size(entry.size)));
        }
        facts.extend(count.map(|count| ("Umfang", count)));
        if let Some((width, height)) = real {
            facts.push(("Bild", format!("{width} × {height}")));
        }
        if !entry.is_drive() && !entry.is_net() {
            let when = if entry.from.is_some() { "Gelöscht" } else if pane.place == Place::Start && !pane.shows_favorites() { "Benutzt" } else { "Geändert" };
            facts.push((when, date(entry.time)));
        }
        if let Some(from) = entry.from.as_ref().and_then(|from| parent(from)) {
            facts.push(("Lag in", text(&from)));
        }
        for (name, value) in facts {
            ui.text(Rect::sized(left, y, 76, 24), MUTED, name);
            ui.text(Rect::sized(left + 78, y, width - 78, 24), INK, &value);
            y += 25;
        }
        if self.can_label() {
            labels::card(self, ui, left, y + 12, width);
        }
        ui.clip(None);
    }
    fn draw_status(&self, ui: &mut Ui, area: Rect) {
        ui.fill(area, FRAME);
        let pane = self.pane();
        // Auch was in einer zugeklappten Gruppe steckt, zählt mit.
        let all = if pane.groups.is_empty() { pane.shown.len() } else { pane.groups.iter().map(|group| group.count).sum() };
        let mut left = if pane.place == Place::Start { count(pane.entries.iter().filter(|entry| entry.is_drive()).count(), "Ort", "Orte") + &full(pane) } else if pane.place == Place::Network { net::summary(pane) } else { count(all, "Eintrag", "Einträge") };
        let selected = pane.selected().count();
        if selected > 0 {
            left += &format!(", {} ausgewählt", number(selected as u64));
            let bytes: u64 = pane.selected().map(|entry| entry.size).sum();
            if pane.selected().any(|entry| !entry.folder) {
                left += &format!(", {}", size(bytes));
            }
        }
        if pane.loading && pane.entries.is_empty() {
            left = "Wird gelesen …".into();
        }
        ui.text(Rect { left: area.left + 16, right: area.right - 170, ..area }, MUTED, self.notice.as_deref().unwrap_or(&left));
        if let Some((_, free)) = self.free {
            ui.write(Font::Normal, Rect { left: area.right - 170, right: area.right - 16, ..area }, MUTED, &format!("{} frei", size(free)), RIGHT);
        }
    }
    /// Karte in der Mitte, alles dahinter ist solange gesperrt.
    fn card(&self, ui: &mut Ui, width: i32, height: i32) -> Rect {
        let client = ui.client;
        if self.desk.is_some() {
            (ui.left, ui.right, ui.y) = (24, client.right - 24, 20);
            return client;
        }
        let width = width.min(client.right - 24);
        let area = Rect::sized((client.right - width) / 2, ((client.bottom - height) / 2).max(8), width, height);
        ui.item(client, Action::Nothing);
        Self::shadow(ui, &area);
        ui.card(&area);
        (ui.left, ui.right, ui.y) = (area.left + 24, area.right - 24, area.top + 20);
        area
    }
    /// Zuletzt Gezeichnetes liegt oben, also zählt es auch zuerst.
    fn on_top(ui: &mut Ui) {
        ui.items.reverse();
    }
    fn draw_question(&self, ui: &mut Ui) {
        let Some(question) = self.job.as_ref().and_then(|job| job.question.as_ref()) else { return };
        let area = self.card(ui, 540, 262);
        let (left, width) = (ui.left, ui.width());
        ui.write(Font::Number, Rect::sized(left, ui.y, width, 28), INK, "Diese Datei gibt es schon", LEFT);
        let folder = parent(&question.to).map(|folder| Place::Folder(folder).title()).unwrap_or_default();
        ui.text(Rect::sized(left, ui.y + 30, width, 24), MUTED, &format!("„{}“ liegt schon in „{folder}“.", text(name(&question.to))));
        let kind = art::Kind::of(name(&question.to), false);
        let half = (width - 14) / 2;
        for (i, (title, info, other)) in [("Neu", &question.new, &question.old), ("Schon da", &question.old, &question.new)].into_iter().enumerate() {
            let place = Rect::sized(left + i as i32 * (half + 14), ui.y + 64, half, 74);
            ui.round(&place, CONTROL_RADIUS, CANVAS, BORDER);
            ui.picture(Rect::sized(place.left + 12, place.top + 17, 40, 40), CANVAS, |canvas| art::draw(canvas, kind, 0, 0, 40, ui::tint()));
            let Info { size: bytes, written, .. } = *info;
            let newer = if written > other.written { ", neuer" } else { "" };
            for (line, (value, ink)) in [(title.into(), INK), (date(written) + newer, MUTED), (size(bytes), MUTED)].into_iter().enumerate() {
                let line: (i32, String) = (line as i32, value);
                ui.text(Rect::new(place.left + 62, place.top + 6 + 20 * line.0, place.right - 6, place.top + 28 + 20 * line.0), ink, &line.1);
            }
        }
        let row = Rect::sized(left, ui.y + 146, width, 32);
        ui.switch(Rect { right: row.left + 60, ..row }, Action::All, self.all);
        ui.text(Rect { left: row.left + 58, ..row }, INK, "Für alle weiteren genauso");
        ui.buttons(area.right - 24, area.bottom - 52, &[("Abbrechen", Action::Answer(3), false), ("Überspringen", Action::Answer(2), false), ("Beide behalten", Action::Answer(1), false),
            ("Ersetzen", Action::Answer(0), false)]);
        Self::on_top(ui);
    }
    fn locked(&self) -> Option<&Locked> {
        self.job.as_ref()?.locked.as_ref()
    }
    pub fn locked_height(&self) -> i32 {
        206 + if self.locked().is_some_and(|locked| !locked.next.is_empty()) { 52 } else { 0 }
    }
    /// Where one of the fields on a card is, `None` if it is not there now
    pub fn card_place(&self, client: Rect, which: usize) -> Option<Rect> {
        let action = ON_CARD.iter().find(|one| one.0 == which)?.1;
        let mut ui = Ui::new(self, 0, client);
        match self.overlay()? {
            Overlay::Locked => self.draw_locked(&mut ui),
            Overlay::Packing => self.draw_packing(&mut ui),
            _ => return None,
        }
        let area = ui.items.iter().find(|item| item.1 == action)?.0;
        Some(Rect::new(area.left + 12, area.top + 8, area.right - if action == Action::Secret { 42 } else { 10 }, area.bottom - 6))
    }
    /// The border around one of these fields
    fn draw_field(&self, ui: &mut Ui, field: Rect, action: Action, wrong: bool) {
        let edge = if wrong { Some(DANGER) } else { (self.focus == action).then(|| grafik::readable(ui::tint().unwrap_or(ARCHIVE))) };
        match edge {
            Some(edge) => {
                ui.round(&field, gui::BUTTON_RADIUS, edge, edge);
                ui.round(&field.grown(-2), gui::BUTTON_RADIUS - 2, SURFACE, SURFACE);
            }
            None => ui.round(&field, gui::BUTTON_RADIUS, SURFACE, CONTROL),
        }
        ui.item(field, action);
    }
    /// The eye at the end of a field shows what stands in there.
    fn draw_eye(&self, ui: &mut Ui, field: Rect) {
        let eye = Rect::new(field.right - 35, field.top + 3, field.right - 3, field.bottom - 3);
        let action = Action::ShowSecret;
        ui.item(eye, action);
        let lit = ui.hot(action) || ui.focused(action);
        if lit {
            ui.round(&eye, 6, CANVAS, if ui.focused(action) { CONTROL } else { CANVAS });
        }
        let lines = if self.secret.1 { art::EYE_SHUT } else { art::EYE };
        ui.picture(Rect::sized(eye.left + 7, eye.top + 6, 18, 18), if lit { CANVAS } else { SURFACE }, |canvas| art::lines(canvas, lines, 0, 0, 18, ui::washed(MUTED)));
    }
    fn caps() -> bool {
        unsafe { GetKeyState(0x14) & 1 != 0 }
    }
    pub fn packing_height(&self) -> i32 {
        262 + if self.packing.as_ref().is_some_and(|packing| packing.locked) { 148 } else { 0 }
    }
    fn draw_packing(&self, ui: &mut Ui) {
        let Some(packing) = &self.packing else { return };
        let area = self.card(ui, PACKING_WIDTH, self.packing_height());
        let (left, right, top) = (ui.left, ui.right, ui.y);
        let cancel = Rect::sized(left, area.bottom - 56, (right - left - 12) / 2, 36);
        ui.button(cancel, Action::PackLeave, "Abbrechen", INK);
        ui.write(Font::Number, Rect::new(left, top, right, top + 28), INK, "Packen", LEFT);
        let name = Rect::new(left + 170, top + 40, right, top + 76);
        ui.text(Rect { left, right: name.left, ..name }, INK, "Name");
        self.draw_field(ui, name, Action::PackName, !packing.fits);
        let format = Rect::new(left, top + 84, right, top + 118);
        ui.text(format, INK, "Format");
        ui.segments(right, format.top, &[("ZIP", Action::PackSeven(false), !packing.seven), ("7z", Action::PackSeven(true), packing.seven)]);
        let lock = Rect::new(left, top + 126, right, top + 170);
        ui.label(&lock, left, right - 60, "Mit Kennwort schützen", if packing.locked { "" } else { "Nur wer es kennt, kann hineinsehen" });
        ui.switch(Rect { right: right + ui::GAP, ..lock }, Action::PackLocked, packing.locked);
        if packing.locked {
            let (full, _, _) = self.secret;
            let (top, half) = (lock.bottom + 8, (right - left - 12) / 2);
            let one = Rect::sized(left, top, half, 36);
            self.draw_field(ui, one, Action::Secret, false);
            self.draw_eye(ui, one);
            self.draw_field(ui, Rect { left: one.right + 12, right, ..one }, Action::PackAgain, false);
            let note = if Self::caps() { "Die Feststelltaste ist an".into() } else if !full { String::new() } else if packing.same && !packing.plain && !packing.seven { "Umlaute im Kennwort liest bei ZIP nicht jedes Programm".into() } else {
                format!("Das Kennwort ist {}{}", packing.note, if packing.same { "" } else { ". Die beiden sind noch verschieden" })
            };
            ui.text(Rect::new(left, one.bottom + 3, right, one.bottom + 25), MUTED, &note);
            let row = Rect::new(left, one.bottom + 29, right, one.bottom + 73);
            let (ink, words, about, indent) = if packing.seven {
                ui.item(row, Action::PackNames);
                connect::tick(ui, Rect::sized(left, row.top + 2, 18, 18), Action::PackNames, packing.names, true);
                (INK, "Namen mitverschlüsseln", "Ohne Kennwort sieht man dann nicht, was drin ist", 28)
            } else {
                (MUTED, "Die Namen der Dateien bleiben sichtbar", "Verstecken kann sie nur 7z", 0)
            };
            ui.text(Rect::new(left + indent, row.top, right, row.top + 22), ink, words);
            ui.text(Rect::new(left + indent, row.top + 21, right, row.bottom), MUTED, about);
            let warning = Rect::new(left, row.bottom + 7, right, row.bottom + 29);
            ui.picture(Rect::sized(left, warning.top + 2, 18, 18), SURFACE, |canvas| art::lines(canvas, connect::TRIANGLE, 0, 0, 18, ui::washed(connect::TROUBLE)));
            ui.text(Rect { left: left + 28, ..warning }, INK, "Vergisst du das Kennwort, kann es niemand zurückholen.");
        }
        let main = Rect { left: cancel.right + 12, right, ..cancel };
        if packing.ready(self.secret.0) {
            net::filled_button(ui, main, Action::PackGo, "Packen", ARCHIVE);
        } else {
            ui.resting(&main, "Packen");
        }
        Self::on_top(ui);
    }
    fn draw_locked(&self, ui: &mut Ui) {
        let Some(locked) = self.locked() else { return };
        let area = self.card(ui, LOCKED_WIDTH, self.locked_height());
        let (left, right, top) = (ui.left, ui.right, ui.y);
        let file = name(&locked.path);
        ui.picture(Rect::sized(left, top, 48, 48), SURFACE, |canvas| art::draw(canvas, art::Kind::of(file, false), 0, 0, 48, ui::tint()));
        let badge = Rect::sized(left + 31, top + 29, 22, 22);
        ui.round(&badge.grown(2), 13, SURFACE, SURFACE);
        ui.round(&badge, 11, BADGE, BADGE);
        ui.picture(badge.grown(-4), BADGE, |canvas| art::lines(canvas, net::LOCK, 0, 0, 14, ON_ACCENT));
        ui.write(Font::Number, Rect::new(left + 68, top, right, top + 27), INK, &text(file), LEFT);
        ui.text(Rect::new(left + 68, top + 26, right, top + 48), MUTED, "Zum Entpacken braucht es ein Kennwort");
        // The field with the eye
        let (full, _, keep) = self.secret;
        let wrong = locked.wrong && !full && !locked.checking;
        let field = Rect::new(left, top + 64, right, top + 100);
        // The list is turned around at the end, so what lies on top comes last.
        let cancel = Rect::sized(left, area.bottom - 56, (right - left - 12) / 2, 36);
        ui.button(cancel, Action::LeaveLocked, "Abbrechen", INK);
        self.draw_field(ui, field, Action::Secret, wrong);
        self.draw_eye(ui, field);
        let (ink, note) = if wrong { (DANGER, "Das Kennwort stimmt nicht") } else if Self::caps() { (MUTED, "Die Feststelltaste ist an") } else if locked.names { (MUTED, "Auch die Namen darin sind verschlüsselt") } else { (MUTED, "") };
        ui.text(Rect::new(left, field.bottom + 4, right, field.bottom + 26), ink, note);
        if let Some(first) = locked.next.first() {
            let row = Rect::new(left, field.bottom + 30, right, field.bottom + 74);
            ui.item(row, Action::KeepSecret);
            connect::tick(ui, Rect::sized(left, row.top + 2, 18, 18), Action::KeepSecret, keep, true);
            ui.text(Rect::new(left + 28, row.top, right, row.top + 22), INK, "Für diesen Vorgang merken");
            let after = match locked.next.len() {
                1 => format!("Danach kommt noch {}", text(name(first))),
                more => format!("Danach kommen noch {more} Archive"),
            };
            ui.text(Rect::new(left + 28, row.top + 21, right, row.bottom), MUTED, &after);
        }
        let main = Rect { left: cancel.right + 12, right, ..cancel };
        if locked.checking {
            ui.resting(&main, "Prüft …");
        } else if full {
            net::filled_button(ui, main, Action::Unlock, "Entpacken", ARCHIVE);
        } else {
            ui.resting(&main, "Entpacken");
        }
        Self::on_top(ui);
    }
    pub fn report_height(&self) -> i32 {
        150 + 46 * self.report.as_ref().map_or(0, |report| report.failed.len().min(6)) as i32
    }
    fn draw_report(&self, ui: &mut Ui) {
        let Some(report) = &self.report else { return };
        let shown = report.failed.len().min(6);
        let area = self.card(ui, 560, self.report_height());
        let (left, width) = (ui.left, ui.width());
        let title = if report.failed.len() == 1 { "Eins ging nicht".into() } else { format!("{} Einträge gingen nicht", number(report.failed.len() as u64)) };
        ui.write(Font::Number, Rect::sized(left, ui.y, width, 28), INK, &title, LEFT);
        ui.y += 40;
        for (path, error) in report.failed.iter().take(shown) {
            ui.text(Rect::sized(left, ui.y, width, 22), INK, &text(name(path)));
            let mut reason = String::from(disk::reason(*error));
            if let Some(first) = reason.get(..1) {
                reason = first.to_uppercase() + &reason[1..];
            }
            ui.text(Rect::sized(left, ui.y + 20, width, 22), MUTED, &reason);
            ui.y += 46;
        }
        if report.failed.len() > shown {
            ui.text(Rect::sized(left, ui.y - 4, width, 22), MUTED, &format!("und {} weitere", number((report.failed.len() - shown) as u64)));
        }
        let mut buttons = alloc::vec![("Schließen", Action::Close, false)];
        if report.again.is_some() {
            buttons.push(("Noch einmal", Action::Again, false));
            if report.failed.iter().all(|one| one.1 == 5) && report.again.as_ref().is_some_and(|task| act::line(task).is_some()) {
                buttons.push(("Als Administrator", Action::Admin, false));
            }
        }
        ui.buttons(area.right - 24, area.bottom - 52, &buttons);
        Self::on_top(ui);
    }
    /// Hebt eine Karte ab, im Dunkeln mit Schwarz.
    fn shadow(ui: &mut Ui, area: &Rect) {
        for (grow, light, dark) in [(5, 0xececf0, 30), (3, 0xe0e0e6, 60), (1, 0xd0d0d8, 100)] {
            let shade = if grafik::shade::is_dark() { grafik::mix(ui::washed(SURFACE), 0, dark) } else { light };
            ui.round(&area.grown(grow), WINDOW_RADIUS + grow, shade, shade);
        }
    }
    pub fn commands_area(client: Rect) -> Rect {
        let width = 520.min(client.right - 24);
        Rect::sized((client.right - width) / 2, 60, width, 76)
    }
    fn draw_commands(&self, ui: &mut Ui) {
        let (found, choices) = if self.asks == labels::Ask::Command { (self.found(), None) } else { (Vec::new(), Some(self.choices())) };
        let area = Self::commands_area(ui.client);
        let area = Rect { bottom: area.bottom + 36 * choices.as_ref().map_or(found.len(), Vec::len).max(1) as i32, ..area };
        ui.item(ui.client, Action::Close);
        Self::shadow(ui, &area);
        ui.card(&area);
        ui.item(area, Action::Nothing);
        if let Some(choices) = choices {
            labels::draw_choices(self, ui, area, &choices);
            return Self::on_top(ui);
        }
        let mut y = area.top + 62;
        if found.is_empty() {
            ui.text(Rect::sized(area.left + 22, y, area.width() - 40, 34), MUTED, "Dazu gibt es keinen Befehl.");
        }
        for (i, command) in found.iter().enumerate() {
            let place = Rect::sized(area.left + 10, y, area.width() - 20, 34);
            let action = Action::Command(i);
            ui.item(place, action);
            if i == self.chosen || ui.hot(action) {
                ui.round(&place, CONTROL_RADIUS, ELEVATED, ELEVATED);
            }
            let (name, key) = (command.1, key_of(command.0));
            ui.text(Rect { left: place.left + 12, right: place.right - 130, ..place }, INK, name);
            ui.write(Font::Normal, Rect { left: place.right - 140, right: place.right - 12, ..place }, MUTED, &key, RIGHT);
            y += 36;
        }
        Self::on_top(ui);
    }
}
fn count_text(number: usize) -> String {
    count(number, "Eintrag", "Einträge")
}
/// Teile der Pfadleiste und wohin sie führen
pub fn crumbs(place: &Place) -> Vec<(String, Place)> {
    if let Place::Tagged(_) = place {
        return alloc::vec![("Tags".into(), place.clone()), (place.title(), place.clone())];
    }
    let Place::Folder(path) = place else { return alloc::vec![(place.title(), place.clone())] };
    let mut all: Vec<(String, Place)> = Vec::new();
    let mut at = Some(Place::Folder(path.clone()));
    while let Some(place) = at.filter(|place| *place != Place::Start) {
        at = net::above(&place);
        let title = match &place {
            Place::Folder(path) if path.len() <= 3 && path.get(1) == Some(&58) && !disk::is_far(path) => text(&path[..2]),
            place => place.title(),
        };
        all.push((title, place));
    }
    all.reverse();
    all
}
/// Bricht einen langen Namen um, auch mitten im Wort.
fn wrap(ui: &Ui, text: &str, width: i32) -> Vec<String> {
    let mut lines = alloc::vec![String::new()];
    for c in text.chars() {
        let line = lines.last_mut().unwrap();
        line.push(c);
        if ui.measure(Font::Section, line) > width {
            let last = line.pop().unwrap();
            let cut = line.rfind([' ', '-', '_']).filter(|&at| at > line.len() / 2).map(|at| line.split_off(at + 1)).unwrap_or_default();
            lines.push(cut + &alloc::string::ToString::to_string(&last));
        }
    }
    lines
}
/// Wie viele Laufwerke der Startseite fast voll sind, für die Zeile unten
fn full(pane: &Pane) -> String {
    let count = pane.entries.iter().filter(|entry| matches!(entry.extra, Extra::Drive { all, free } if nt::space::room(free, all) == nt::space::Room::Full)).count();
    if count > 0 { format!(", {count} fast voll") } else { String::new() }
}
