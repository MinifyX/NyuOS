// SPDX-License-Identifier: GPL-2.0-or-later
//! Der Infobereich: Symbole von Programmen, die ohne Fenster weiterlaufen. Was der Benutzer anheftet, steht in der Leiste, alles andere hinter dem
//! Pfeil auf der Karte „Im Hintergrund“. Die ist eine Ansicht des Kontrollzentrums, siehe `control`.
//!
//! Jedes Symbol gehört zu einem Fenster und verschwindet mit ihm. Wie das Programm heißt, bestimmt das System, nur der Zustand kommt von ihm selbst.
use super::{control::{Part, View, GAP, HEAD, PAD}, news::clean, paint::{picture_into, plate, TITLE_SIZE}, *};
use alloc::format;
use grafik::{pane::Inks, sign::{self, sign}, Canvas, BOLD, NORMAL};
use nt::notify::*;

/// So viele Symbole darf ein Programm haben, und so viele gibt es zusammen.
const MOST_OWN: usize = 16;
const MOST: usize = 128;
/// Länger wird ein Zustand nicht, `szTip` hat 128 Zeichen.
const TIP: usize = 128;
/// Kachel: wie viele nebeneinander, Breite, Höhe, und wie groß das Symbol darin ist
pub const ACROSS: i32 = 4;
const TILE: (i32, i32) = (86, 82);
const TILE_ICON: i32 = 30;
/// Zeile in der Liste und ihr Symbol
const LINE: i32 = 48;
const LINE_ICON: i32 = 24;
/// Unten steht, was das gewählte Programm gerade tut.
const FOOT: i32 = 52;
const MORE: i32 = 30;
pub const WIDTH: i32 = 2 * PAD + ACROSS * TILE.0 + (ACROSS - 1) * 4;
const WM_CONTEXTMENU: u32 = 0x7b;
const WM_LEFT: [u32; 3] = [0x201, 0x202, 0x203];
const WM_RIGHT: [u32; 2] = [0x204, 0x205];
const NIN_SELECT: u32 = 0x400;
const NIN_KEYSELECT: u32 = 0x401;
/// Zwei Klicks in dieser Zeit sind ein Doppelklick.
const TWICE: u64 = 500 * time::MILLISECOND;

pub struct Icon {
    /// Zählt durch, 0 ist der Pfeil.
    pub key: u32,
    window: u32,
    process: u32,
    id: u32,
    message: u32,
    version: u32,
    hidden: bool,
    tip: String,
    /// `TRAY_SIDE` mal `TRAY_SIDE` Punkte, leer = das Symbol des Programms
    image: Vec<u32>,
    path: String,
}
#[derive(Default)]
pub struct Tray {
    icons: Vec<Icon>,
    last: u32,
    /// Dieses Symbol steht unten in der Karte.
    seen: u32,
    /// Letzter Klick, für den zweiten
    click: (u32, u64),
}
/// Was ein Programm an seinem Symbol ändert, siehe `NyuTray`
pub struct Order {
    pub window: u32,
    pub id: u32,
    pub message: u32,
    pub flags: u32,
    pub image: Vec<u32>,
    pub tip: String,
}
pub fn set(process: u32, order: Order) -> Result<(), Status> {
    with_own(process, order.window, |desktop| desktop.set_tray(process, order))
}
/// `false`: Das gab es nicht.
pub fn drop_icon(process: u32, window: u32, id: u32) -> bool {
    with(|desktop| desktop.drop_tray(|own| (own.process, own.window, own.id) == (process, window, id))).unwrap_or(false)
}
pub fn place(process: u32, window: u32, id: u32) -> Option<[i32; 4]> {
    with(|desktop| {
        let icon = desktop.tray.icons.iter().find(|own| (own.process, own.window, own.id) == (process, window, id) && !own.hidden)?;
        let area = desktop.tray_place(icon.key)?;
        Some([area.left, area.top, area.right, area.bottom])
    }).flatten()
}
pub fn focus(process: u32) -> bool {
    with(|desktop| {
        // Wer nicht vorn ist, darf die Tasten niemandem wegnehmen.
        let there = desktop.tray.icons.iter().find(|own| own.process == process && !own.hidden).map(|own| own.key);
        if let Some(key) = there.filter(|_| desktop.process_of(desktop.active) == Some(process)) {
            desktop.show_tray(true);
            desktop.point_tray(key);
        }
        there.is_some()
    }).unwrap_or(false)
}

impl Desktop {
    fn set_tray(&mut self, process: u32, order: Order) -> Result<(), Status> {
        let fits = |own: &Icon| (own.process, own.window, own.id) == (process, order.window, order.id);
        let own = self.tray.icons.iter().filter(|own| own.process == process).count();
        if !self.tray.icons.iter().any(fits) && (own >= MOST_OWN || self.tray.icons.len() >= MOST) {
            return Err(Status::QUOTA_EXCEEDED);
        }
        let path = self.find(order.window).map(dock::path_of).ok_or(Status::INVALID_HANDLE)?;
        self.fetch_icon(&path);
        self.change_tray(|tray| {
            let at = tray.icons.iter().position(fits).unwrap_or_else(|| {
                tray.last = tray.last.wrapping_add(1).max(1);
                tray.icons.push(Icon { key: tray.last, window: order.window, process, id: order.id, message: 0, version: 0, hidden: false, tip: String::new(), image: Vec::new(), path });
                tray.icons.len() - 1
            });
            let icon = &mut tray.icons[at];
            if order.flags & TRAY_MESSAGE != 0 {
                icon.message = order.message;
            }
            if order.flags & TRAY_ICON != 0 {
                icon.image = order.image;
            }
            if order.flags & TRAY_TIP != 0 {
                icon.tip = clean(&order.tip, TIP);
            }
            (icon.hidden, icon.version) = (order.flags & TRAY_HIDDEN != 0, order.flags >> TRAY_VERSION & 7);
        });
        Ok(())
    }
    fn drop_tray(&mut self, gone: impl Fn(&Icon) -> bool) -> bool {
        let there = self.tray.icons.iter().any(&gone);
        if there {
            self.change_tray(|tray| tray.icons.retain(|own| !gone(own)));
        }
        there
    }
    /// Ein Fenster ist weg, und mit ihm seine Symbole.
    pub fn forget_tray(&mut self, window: u32) {
        self.drop_tray(|own| own.window == window);
    }
    /// Danach ist die Leiste vielleicht anders aufgeteilt.
    fn change_tray(&mut self, work: impl FnOnce(&mut Tray)) {
        let before = self.tray_long();
        self.damage_taskbar();
        work(&mut self.tray);
        if before != self.tray_long() {
            self.damage_label();
        }
        self.damage_taskbar();
        if self.shows_tray() {
            if self.tray_icons().next().is_none() { self.close_popup() } else { self.fit_control() }
        }
        self.look();
    }

    /// Alle, die hier zu sehen sind. Die Fenster anderer Benutzer gehen hier niemanden etwas an.
    pub fn tray_icons(&self) -> impl Iterator<Item = &Icon> {
        self.tray.icons.iter().filter(|own| !own.hidden && self.find(own.window).and_then(|window| window.owner.as_ref()).is_some_and(|owner| !self.hides(owner)))
    }
    fn tray_icon(&self, key: u32) -> Option<&Icon> {
        self.tray_icons().find(|own| own.key == key)
    }
    fn is_in_bar(&self, icon: &Icon) -> bool {
        self.start.memory.tray.iter().any(|path| path.eq_ignore_ascii_case(&icon.path))
    }
    /// Was in der Leiste steht, in der Reihenfolge des Anheftens, zuletzt der Pfeil
    fn tray_keys(&self) -> Vec<u32> {
        let mut keys: Vec<(usize, u32)> = self.tray_icons().filter_map(|own| {
            Some((self.start.memory.tray.iter().position(|path| path.eq_ignore_ascii_case(&own.path))?, own.key))
        }).collect();
        keys.sort_by_key(|own| own.0);
        let arrow = self.tray_icons().next().map(|_| 0);
        arrow.into_iter().chain(keys.into_iter().map(|own| own.1)).collect()
    }
    /// So lang ist er entlang der Leiste. Läuft nichts im Hintergrund, ist er weg.
    pub fn tray_long(&self) -> i32 {
        match self.tray_keys().len() as i32 {
            0 => 0,
            count => count * self.tray_cell() + 6,
        }
    }
    fn tray_cell(&self) -> i32 {
        self.net_size() + 10
    }
    /// Sein Platz vor dem Zeichen für die KI-Agenten
    pub fn tray_on(&self, at: usize) -> Rect {
        let (next, long) = (self.agents_on(at), self.tray_long());
        if self.dock.look.is_upright() { Rect { top: next.top - long, bottom: next.top, ..next } } else { Rect { left: next.left - long, right: next.left, ..next } }
    }
    fn tray_cells(&self, at: usize) -> Vec<(u32, Rect)> {
        let (area, cell) = (self.tray_on(at), self.tray_cell());
        (0..).zip(self.tray_keys()).map(|(i, key)| (key, if self.dock.look.is_upright() {
            Rect::sized((area.left + area.right - cell) / 2, area.top + 3 + i * cell, cell, cell)
        } else {
            Rect::sized(area.left + 3 + i * cell, (area.top + area.bottom - cell) / 2, cell, cell)
        })).collect()
    }
    pub fn tray_cell_middle(&self, key: u32, at: usize) -> Option<(i32, i32)> {
        self.tray_cells(at).into_iter().find(|one| one.0 == key).map(|(_, area)| ((area.left + area.right) / 2, (area.top + area.bottom) / 2))
    }
    pub fn hit_tray(&self, at: usize, along: i32) -> Option<Hit> {
        self.tray_cells(at).into_iter().find(|(_, area)| {
            let (from, to) = self.ends(area);
            (from..to).contains(&along)
        }).map(|one| Hit::Tray(one.0))
    }
    pub fn tray_into(&self, canvas: &mut Canvas, cache: &mut TextCache, at: usize, inks: &Inks) {
        for (key, area) in self.tray_cells(at) {
            let open = key == 0 && self.shows_tray() && self.dock.here == at;
            if open || self.is_over(Hit::Tray(key), at) {
                plate(canvas, &area.grown(-1), 8, inks.hover);
            }
            let side = self.net_size();
            let place = Rect::sized(area.left + (area.width() - side) / 2, area.top + (area.height() - side) / 2, side, side);
            match self.tray_icon(key) {
                Some(icon) => self.tray_image_into(canvas, cache, icon, &place),
                None => sign(canvas, if open == (self.dock.look.side() == nt::option::BAR_TOP) { sign::UP } else { sign::DOWN }, place.left, place.top, side, inks.ink),
            }
        }
    }
    fn tray_image_into(&self, canvas: &mut Canvas, cache: &mut TextCache, icon: &Icon, place: &Rect) {
        if icon.image.is_empty() {
            return self.program_icon_into(canvas, cache, &icon.path, place);
        }
        picture_into(canvas, &icon.image, place.width(), self.tint, (place.left, place.top));
    }
    /// Name und Zustand für das Schild unter dem Zeiger
    pub fn tray_label(&self, key: u32) -> [String; 2] {
        let Some(icon) = self.tray_icon(key) else {
            let count = self.tray_icons().count();
            return ["Im Hintergrund".into(), if count == 1 { "1 Programm".into() } else { format!("{count} Programme") }];
        };
        self.tray_lines(icon)
    }
    /// Steht im Text nur noch einmal der Name, reicht der eine.
    fn tray_lines(&self, icon: &Icon) -> [String; 2] {
        let (name, tip) = (self.start.name_of(&icon.path), icon.tip.trim());
        let rest = tip.strip_prefix(&*name).map_or(tip, |rest| rest.trim_start_matches([' ', '-', '–', ':', '|', ',']));
        [name, rest.into()]
    }
    /// Wo es gerade zu sehen ist: in der Leiste, auf der Karte, sonst gilt der Pfeil.
    pub fn tray_place(&self, key: u32) -> Option<Rect> {
        let cells = self.tray_cells(self.dock.here);
        let own = cells.iter().find(|one| one.0 == key).map(|one| one.1);
        own.or_else(|| self.control_place(Part::Tray(key)).filter(|_| self.shows_tray())).or_else(|| Some(cells.first()?.1))
    }

    pub fn shows_tray(&self) -> bool {
        self.control().is_some_and(|control| control.is(View::Tray))
    }
    /// Klick auf den Pfeil oder Starttaste+B, dann mit `keys`
    pub fn toggle_tray(&mut self, keys: bool) {
        if self.shows_tray() { self.close_popup() } else { self.show_tray(keys) }
    }
    fn show_tray(&mut self, keys: bool) {
        let Some(first) = self.tray_icons().next().map(|own| own.key) else { return };
        self.tray.seen = first;
        self.open_view(View::Tray, keys, keys.then_some(Part::Tray(first)));
    }
    fn point_tray(&mut self, key: u32) {
        self.tray.seen = key;
        self.point(Some(popup::Spot::Control(Part::Tray(key))));
    }
    /// Zeiger oder Tasten stehen jetzt darauf. Auf dem Weg zu den drei Punkten bleibt unten stehen, was dort stand.
    pub fn see_tray(&mut self, part: Option<Part>) {
        if let Some(Part::Tray(key)) = part {
            self.tray.seen = key;
        }
    }
    fn tell_tray(&self, icon: &Icon, event: u32) {
        let Some(owner) = self.find(icon.window).filter(|window| window.process() == Some(icon.process)).and_then(|window| window.owner.as_ref()) else { return };
        let (first, second) = if icon.version >= 4 {
            let (x, y) = self.pointer;
            (u64::from(x as u16) | u64::from(y as u16) << 16, u64::from(event) | u64::from(icon.id & 0xffff) << 16)
        } else {
            (icon.id.into(), event.into())
        };
        let _ = post_thread(&owner.queue, u64::from(icon.message) | u64::from(icon.window) << 36, first, second);
    }
    /// Schickt dem Programm diese Ereignisse. Danach darf es einmal nach vorn, sonst ginge sein Menü beim Klick daneben nicht zu.
    fn send_tray(&mut self, key: u32, events: &[u32]) {
        let Some(icon) = self.tray_icon(key).filter(|icon| icon.message != 0) else { return };
        events.iter().for_each(|&event| self.tell_tray(icon, event));
        let process = icon.process;
        self.kin.retain(|kin| kin.0 != process);
        self.known.retain(|&own| own != process);
    }
    /// Linksklick, oder mit `keys` die Eingabetaste
    pub fn press_tray(&mut self, key: u32, keys: bool) {
        if key == 0 {
            return self.toggle_tray(false);
        }
        let Some(version) = self.tray_icon(key).map(|icon| icon.version) else { return };
        let now = time::now();
        let twice = !keys && self.tray.click.0 == key && now - self.tray.click.1 < TWICE;
        self.tray.click = if twice { (0, 0) } else { (key, now) };
        match (keys, version) {
            (true, 3..) => self.send_tray(key, &[NIN_KEYSELECT]),
            _ if twice => self.send_tray(key, &[WM_LEFT[2], WM_LEFT[1]]),
            (_, 3..) => self.send_tray(key, &[WM_LEFT[0], WM_LEFT[1], NIN_SELECT]),
            _ => self.send_tray(key, &WM_LEFT[..2]),
        }
        // Mit der Maus kann noch ein zweiter Klick kommen.
        if keys {
            self.close_popup();
        }
    }
    /// Rechtsklick oder Menütaste. Das Menü zeichnet das Programm, unsere Karte läge darüber.
    pub fn tray_menu(&mut self, key: u32) {
        let Some(version) = self.tray_icon(key).map(|icon| icon.version) else { return };
        self.close_popup();
        self.send_tray(key, if version >= 3 { &[WM_RIGHT[0], WM_RIGHT[1], WM_CONTEXTMENU] } else { &WM_RIGHT });
    }
    /// Pfad des Programms, um das es unten geht, und ob es in der Leiste steht
    pub fn tray_choice(&self) -> Option<(String, bool)> {
        let icon = self.tray_icon(self.tray.seen)?;
        Some((icon.path.clone(), self.is_in_bar(icon)))
    }
    pub fn pin_tray(&mut self, path: &str, on: bool) {
        self.damage_taskbar();
        self.change_memory(|memory| {
            memory.tray.retain(|own| !own.eq_ignore_ascii_case(path));
            if on {
                memory.tray.push(path.into());
            }
        });
        self.damage_taskbar();
        start::remember();
    }
    pub fn turn_tray(&mut self) {
        self.change_memory(|memory| memory.listed = !memory.listed);
        start::remember();
        self.fit_control();
    }

    /// Höhe ohne die Zeilen, Höhe einer Zeile und wie viele nebeneinander liegen
    pub fn tray_heights(&self) -> (i32, i32, i32) {
        let fixed = HEAD + GAP + FOOT;
        if self.start.memory.listed { (fixed, LINE, 1) } else { (fixed, TILE.1 + 4, ACROSS) }
    }
    /// So viele passen auf den Bildschirm.
    pub fn tray_rows(&self) -> usize {
        let (fixed, row, across) = self.tray_heights();
        let room = self.work_on(self.dock.here).height() - 2 * calendar::AWAY - fixed;
        self.tray_icons().count().min(((room / row).max(1) * across) as usize)
    }
    pub fn tray_parts(&self, area: &Rect) -> Vec<(Part, Rect)> {
        let (left, top, wide) = (area.left + PAD, area.top + HEAD, area.width() - 2 * PAD);
        let listed = self.start.memory.listed;
        let mut parts: Vec<(Part, Rect)> = (0..).zip(self.tray_icons().take(self.tray_rows())).map(|(at, icon)| (Part::Tray(icon.key), if listed {
            Rect::sized(left, top + at * LINE, wide, LINE)
        } else {
            Rect::sized(left + at % ACROSS * (TILE.0 + 4), top + at / ACROSS * (TILE.1 + 4), TILE.0, TILE.1)
        })).collect();
        parts.push((Part::TrayMore, Rect::sized(area.right - PAD - MORE, area.bottom - (FOOT + MORE) / 2, MORE, MORE)));
        parts.push((Part::TrayTurn, Rect::sized(area.right - PAD - MORE, area.top + PAD, MORE, MORE)));
        parts
    }
    pub fn tray_part_into(&self, canvas: &mut Canvas, cache: &mut TextCache, (part, place): (Part, &Rect), inks: &Inks, hot: bool) -> i32 {
        const ROUND: i32 = 12;
        let Part::Tray(key) = part else {
            if hot {
                plate(canvas, place, 8, inks.hover);
            }
            // Auf dem Knopf oben ist zu sehen, wohin er umschaltet.
            let dot = |canvas: &mut Canvas, x: i32, y: i32, wide: i32, high: i32| plate(canvas, &Rect::sized(place.left + x, place.top + y, wide, high), 1, (inks.ink, 255));
            match part {
                Part::TrayMore => [7, 13, 19].into_iter().for_each(|x| canvas.rounded(&Rect::sized(place.left + x, place.top + 13, 4, 4), 2, inks.ink)),
                _ if self.start.memory.listed => [(8, 8), (16, 8), (8, 16), (16, 16)].into_iter().for_each(|(x, y)| dot(canvas, x, y, 6, 6)),
                _ => [9, 14, 19].into_iter().for_each(|y| dot(canvas, 8, y, 14, 2)),
            }
            return 8;
        };
        let Some(icon) = self.tray_icon(key) else { return ROUND };
        if hot || key == self.tray.seen && !self.start.memory.listed {
            plate(canvas, place, ROUND, if hot { inks.hover } else { inks.plate });
        }
        let [name, state] = self.tray_lines(icon);
        if self.start.memory.listed {
            self.tray_image_into(canvas, cache, icon, &Rect::sized(place.left + 10, place.top + (LINE - LINE_ICON) / 2, LINE_ICON, LINE_ICON));
            let (from, half) = (place.left + 20 + LINE_ICON, place.top + LINE / 2);
            let (room, alone) = (place.right - 12 - from, state.is_empty());
            canvas.text_within(cache, &BOLD, TITLE_SIZE, from, if alone { half - BOLD.line(TITLE_SIZE) / 2 } else { half - BOLD.line(TITLE_SIZE) }, room, &name, inks.ink);
            canvas.text_within(cache, &NORMAL, TITLE_SIZE, from, half, room, &state, inks.second);
            return ROUND;
        }
        self.tray_image_into(canvas, cache, icon, &Rect::sized(place.left + (place.width() - TILE_ICON) / 2, place.top + 14, TILE_ICON, TILE_ICON));
        let wide = NORMAL.width(&name, TITLE_SIZE).min(place.width() - 10);
        canvas.text_within(cache, &NORMAL, TITLE_SIZE, place.left + (place.width() - wide) / 2, place.top + 52, place.width() - 10, &name, inks.ink);
        ROUND
    }
    /// Überschrift und Fußzeile
    pub fn tray_around(&self, canvas: &mut Canvas, cache: &mut TextCache, area: &Rect, inks: &Inks) {
        let left = area.left + PAD + 4;
        canvas.text(cache, &BOLD, 15, left, area.top + PAD + (MORE - BOLD.line(15)) / 2, "Im Hintergrund", inks.ink);
        let (all, shown) = (self.tray_icons().count(), self.tray_rows());
        if shown < all {
            let text = format!("und {} weitere", all - shown);
            let wide = NORMAL.width(&text, TITLE_SIZE);
            canvas.text(cache, &NORMAL, TITLE_SIZE, area.right - PAD - MORE - 10 - wide, area.top + PAD + (MORE - NORMAL.line(TITLE_SIZE)) / 2, &text, inks.second);
        }
        let foot = Rect { top: area.bottom - FOOT, ..*area };
        plate(canvas, &Rect { left: area.left + PAD, right: area.right - PAD, bottom: foot.top + 1, ..foot }, 0, inks.hair);
        let Some(icon) = self.tray_icon(self.tray.seen) else { return };
        let ([name, state], room) = (self.tray_lines(icon), area.right - PAD - MORE - 10 - left);
        let (half, state) = (foot.top + FOOT / 2, if state.is_empty() { "Läuft im Hintergrund" } else { &state });
        canvas.text_within(cache, &BOLD, TITLE_SIZE, left, half - BOLD.line(TITLE_SIZE), room, &name, inks.ink);
        canvas.text_within(cache, &NORMAL, TITLE_SIZE, left, half, room, state, inks.second);
    }
}
