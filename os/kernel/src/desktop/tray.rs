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
const TILE: (i32, i32) = (94, 82);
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
    /// Das Symbol unter dem Zeiger wurde gerade benutzt. Sein Schild läge über dem Menü des Programms.
    pub used: bool,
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
        keys.into_iter().map(|own| own.1).chain(arrow).collect()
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
        own.or_else(|| self.control_place(Part::Tray(key)).filter(|_| self.shows_tray())).or_else(|| Some(cells.last()?.1))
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
            // Mit den Tasten gewählt: Dann zählt das Symbol und nicht, wo die Maus gerade liegt.
            let place = self.tray_place(icon.key).filter(|_| !matches!(self.under, Hit::Tray(_) | Hit::Popup(_)));
            let (x, y) = place.map_or(self.pointer, |area| ((area.left + area.right) / 2, (area.top + area.bottom) / 2));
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
        self.damage_label();
        self.tray.used = true;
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
        let wide = NORMAL.width(&name, TITLE_SIZE).min(place.width() - 4);
        canvas.text_within(cache, &NORMAL, TITLE_SIZE, place.left + (place.width() - wide) / 2, place.top + 52, place.width() - 4, &name, inks.ink);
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

/// Das Fenster gehört einem Programm von uns. Ist jedes Symbol zu treffen, und kommt an, was der Benutzer damit macht?
#[cfg(feature = "selftest")]
pub fn test(window: u32, messages: &dyn Fn() -> Vec<(u32, u32, u64, u64)>) {
    const MESSAGE: u32 = 0x8004;
    let heard = || messages().into_iter().filter(|message| message.1 == MESSAGE).map(|message| (message.2, message.3)).collect::<Vec<_>>();
    let order = |id: u32, flags: u32| Order { window, id, message: MESSAGE, flags: flags | TRAY_MESSAGE, image: Vec::new(), tip: String::new() };
    let middle = |area: Rect| ((area.left + area.right) / 2, (area.top + area.bottom) / 2);
    let (process, before, look, scale) = with(|d| (d.find(window).unwrap().process().unwrap(), d.start.memory.clone(), d.dock.look, d.scale.percent())).unwrap();
    // Fremde Fenster gehen nicht, verborgene sieht niemand, und mehr als sechzehn bekommt keiner.
    assert!(set(process + 1, order(1, 0)) == Err(Status::ACCESS_DENIED) && set(process, order(1, TRAY_HIDDEN)).is_ok());
    assert!(with(|d| (d.tray_long(), d.tray_icons().count())) == Some((0, 0)) && place(process, window, 1).is_none());
    with(|d| {
        d.close_popup();
        d.toggle_tray(true);
        assert!(!d.shows_tray());
    });
    for id in 1..=MOST_OWN as u32 {
        assert!(set(process, order(id, 0)).is_ok());
    }
    assert!(set(process, order(99, 0)) == Err(Status::QUOTA_EXCEEDED) && !drop_icon(process + 1, window, 1));
    assert!((2..=MOST_OWN as u32).all(|id| drop_icon(process, window, id)) && !drop_icon(process, window, 2));
    // Mit eigenem Bild, und der Text ohne den Namen, den das System schon nennt. Die Fassungen 3 und 4 melden mehr.
    let tip = with(|d| format!("{} - 3 neue\nNachrichten", d.start.name_of(&d.tray_icons().next().unwrap().path))).unwrap();
    assert!(set(process, Order { tip, image: alloc::vec![0xff30_80c0; (TRAY_SIDE * TRAY_SIDE) as usize], ..order(1, TRAY_ICON | TRAY_TIP) }).is_ok());
    assert!(set(process, order(3, 3 << TRAY_VERSION)).is_ok() && set(process, order(4, 4 << TRAY_VERSION)).is_ok());
    let keys: Vec<u32> = with(|d| d.tray_icons().map(|own| own.key).collect()).unwrap();
    let path = with(|d| d.tray_icons().next().unwrap().path.clone()).unwrap();
    with(|d| {
        assert!(d.tray_label(keys[0])[1].starts_with("3 neue") && d.tray_label(0) == ["Im Hintergrund", "3 Programme"], "{:?}", d.tray_label(keys[0]));
        use nt::option::*;
        let (low, high) = (bar_height_bits(BAR_LOW), bar_height_bits(BAR_HIGH));
        let looks = [(100, 0), (200, BAR_TOP | BAR_GLASS | high), (150, BAR_LEFT | BAR_GLASS), (125, BAR_RIGHT | low), (100, BAR_DOCK | BAR_GLASS), (150, BAR_DOCK | BAR_LEFT)];
        // Jedes Bild zu vergleichen dauert, deshalb jedes Mal nur zwei zufällige Lagen.
        let painted = crate::random::next() as usize % looks.len();
        for (round, (percent, bits)) in looks.into_iter().enumerate() {
            let name = format!("Infobereich {percent} {bits:#x}");
            d.rescale(Scale::new(percent)).unwrap();
            d.set_bar(super::bar::Look(bits | BAR_MOTION_NONE));
            let pinned = round % 2 == 1;
            d.pin_tray(&path, pinned);
            assert!(d.tray_keys().len() == if pinned { 4 } else { 1 }, "{name}");
            for key in d.tray_keys() {
                let (x, y) = d.tray_cell_middle(key, 0).unwrap();
                assert!(d.hit(x, y) == Hit::Tray(key), "{name}: {key} nicht zu treffen, sondern {:?}", d.hit(x, y));
            }
            assert!(d.tray_on(0).meet(&d.agents_on(0)).is_empty() && d.tray_on(0).meet(&d.signs_on(0)).is_empty(), "{name}");
            let arrow = d.tray_cell_middle(0, 0).unwrap();
            for listed in [false, true] {
                if d.start.memory.listed != listed {
                    d.turn_tray();
                }
                d.click(arrow.0, arrow.1);
                let (area, work) = (d.areas_at_bar()[0], d.work_area());
                assert!(d.shows_tray() && area.meet(&work) == area, "{name}: {area:?} in {work:?}");
                let parts = d.control_parts(&area, View::Tray);
                assert!(parts.len() == 5, "{name}: {parts:?}");
                for (i, (part, place)) in parts.iter().enumerate() {
                    assert!(place.meet(&area) == *place && parts[..i].iter().all(|other| other.1.meet(place).is_empty()), "{name}: {part:?} {place:?}");
                    let (x, y) = middle(*place);
                    assert!(d.hit(x, y) == Hit::Popup(Some(popup::Spot::Control(*part))), "{name}: {part:?}");
                }
                if round == painted && !listed || round == (painted + 1) % 6 && listed {
                    let (x, y) = middle(parts[1].1);
                    d.to(x, y);
                    d.paint();
                    assert_eq!(d.stale(&d.all()), None, "{name}");
                }
                d.click(arrow.0, arrow.1);
                assert!(!d.shows_tray() && d.popup.is_none(), "{name}");
            }
        }
        d.rescale(Scale::new(100)).unwrap();
        d.set_bar(super::bar::Look(BAR_MOTION_NONE));
        d.pin_tray(&path, true);
        if d.start.memory.listed {
            d.turn_tray();
        }
    });
    heard();
    let click = |key: u32, twice: bool| with(|d| {
        d.tray.click = if twice { (key, time::now()) } else { (0, 0) };
        let (x, y) = d.tray_cell_middle(key, 0).unwrap();
        d.click(x, y);
        u64::from(x as u16) | u64::from(y as u16) << 16
    }).unwrap();
    // Alte Programme bekommen nur die Maus, ab Fassung 3 auch die Wahl, und Fassung 4 dreht die Werte um.
    click(keys[0], false);
    assert_eq!(heard(), [(1, 0x201), (1, 0x202)]);
    click(keys[0], true);
    assert_eq!(heard(), [(1, 0x203), (1, 0x202)]);
    click(keys[1], false);
    assert_eq!(heard(), [(3, 0x201), (3, 0x202), (3, 0x400)]);
    let at = click(keys[2], false);
    assert_eq!(heard(), [0x201, 0x202, 0x400].map(|event| (at, 4 << 16 | event)));
    for (key, id, events) in [(keys[0], 1, &[0x204, 0x205][..]), (keys[1], 3, &[0x204, 0x205, 0x7b])] {
        with(|d| {
            let (x, y) = d.tray_cell_middle(key, 0).unwrap();
            d.to(x, y);
            d.buttons(2);
            d.buttons(0);
        });
        assert_eq!(heard(), events.iter().map(|&event| (id, event)).collect::<Vec<_>>());
    }
    // Mit den Tasten: Eingabe wählt, die Menütaste öffnet das Menü des Programms. Danach ist die Karte zu.
    for (steps, key, wanted) in [(0, 0x0d, &[(1, 0x201), (1, 0x202)][..]), (1, 0x0d, &[(3, 0x401)]), (1, 0x5d, &[(3, 0x204), (3, 0x205), (3, 0x7b)])] {
        with(|d| {
            d.toggle_tray(true);
            (0..steps).for_each(|_| assert!(d.control_key(0x27, false)));
            assert!(d.shows_tray() && d.control_key(key, false) && d.popup.is_none());
        });
        assert_eq!(heard(), wanted);
    }
    // Wo es liegt: angeheftet in der Leiste, sonst beim Pfeil
    let own = place(process, window, 3).unwrap();
    with(|d| d.pin_tray(&path, false));
    let arrow = place(process, window, 3).unwrap();
    assert!(own != arrow && with(|d| { let (x, y) = middle(Rect { left: arrow[0], top: arrow[1], right: arrow[2], bottom: arrow[3] }); d.hit(x, y) }) == Some(Hit::Tray(0)));
    // Mit dem Fenster verschwinden sie, auch wenn die Karte gerade offen ist.
    with(|d| {
        d.toggle_tray(false);
        assert!(d.shows_tray());
        d.forget_tray(window);
        assert!(!d.shows_tray() && d.tray_long() == 0 && d.tray.icons.is_empty());
        d.change_memory(|memory| *memory = before);
        d.set_bar(look);
        d.rescale(Scale::new(scale)).unwrap();
    });
}
