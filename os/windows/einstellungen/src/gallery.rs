// SPDX-License-Identifier: GPL-2.0-or-later
//! Auswahl der Hintergründe, für Schreibtisch und Sperrbild dieselbe. Auf der Seite stehen nur einige, alle stehen in der Unteransicht
//! „Alle Hintergründe“. Eigene Bilder liegen im Ordner „Wallpaper“, hinzufügen heißt dorthin kopieren, umbenennen heißt die Datei umbenennen.
use crate::{card, color, disk, label, lock, look, side, storage, wallpaper, write, Action, App, Tile, EDGE, HEAD, LINE, NAME, PICTURE, RULE, TILE_GAP};
use alloc::{boxed::Box, format, string::String, vec::Vec};
use client::{kernel32::*, last_error};
use core::ptr::{null, null_mut};
use grafik::{theme::*, Rect};
use gui::*;
use ordner::names::{check, ending, free, name, units};
use papierkorb::ended;

#[bridge::import]
#[link(name = "shell32", kind = "raw-dylib")]
extern "system" {
    fn DragAcceptFiles(window: u64, accept: i32);
    fn DragQueryFileW(drop: u64, index: u32, target: *mut u16, size: u32) -> u32;
    fn DragFinish(drop: u64);
}
/// Nummern der Felder zum Suchen und Umbenennen
pub const FIND: u64 = 4;
pub const RENAME: u64 = 5;
/// Die neuen Bilder sind da, dabei steht der Fehler.
pub const ADDED: u32 = 0x8006;
/// So viele Vorschauen bleiben im Speicher, wenn sie gerade nicht zu sehen sind.
const KEPT: usize = 120;
/// So viel Platz braucht der Grund, warum ein Name nicht geht.
const TROUBLE: i32 = 42;

#[derive(Clone, Copy, PartialEq)]
pub enum Do {
    /// Zur Unteransicht und zurück
    All,
    Leave,
    /// Den Ordner in „Dateien“ zeigen
    Folder,
    Add,
    Rename(usize),
    /// Der Editor für den Schreibtisch
    Edit,
    /// Die Bilder gelten jetzt für den Abend, oder wieder für den Tag.
    Evening,
    /// Ohne eigenes Bild für den Abend
    NoEvening,
    /// Die Webseite dessen, der die Bilder aufgenommen hat
    Author,
}
pub struct Gallery {
    /// Die Unteransicht ist offen.
    pub open: bool,
    /// Ein Klick auf ein Bild nimmt es für den Abend.
    pub evening: bool,
    /// Wo die Seite davor stand
    back: i32,
    /// Steht auf der Seite vorn. Das bleibt so, bis sie neu aufgeht, sonst rutschten die Bilder unter der Maus weg.
    lead: String,
    find: u64,
    words: String,
    field: u64,
    /// Welches Bild gerade einen neuen Namen bekommt, und warum der noch nicht geht
    renaming: Option<String>,
    trouble: Option<&'static str>,
    accepts: bool,
}
#[derive(Default)]
struct Layout {
    tiles: Vec<(Rect, usize)>,
    /// Karten der Unteransicht: Gehören die Bilder dem Benutzer?
    groups: Vec<(Rect, bool)>,
    /// Zeile „Alle Hintergründe“
    more: Option<Rect>,
    /// Darunter „Im Dunkeln“
    evening: Option<Rect>,
    /// Und „Effekte und Pinsel“
    edit: Option<Rect>,
    bottom: i32,
}
/// Der Knopf rechts in einer Zeile unter den Bildern
fn on_right(row: &Rect) -> Rect {
    Rect::new(row.right - TILE_GAP - 112, row.top + 15, row.right - TILE_GAP, row.top + 47)
}
/// Der Name hinter „Bilder von“, rechts in derselben Zeile
fn author(row: &Rect) -> Rect {
    let width = unsafe { measure(GetStockObject(17), &units(wallpaper::AUTHOR[0])) }[0];
    let middle = (row.top + row.bottom) / 2;
    Rect::new(row.right - TILE_GAP - width, middle - 11, row.right - TILE_GAP, middle + 11)
}
/// Bild und Name darunter
fn grid(inner: i32) -> (i32, i32, i32) {
    let least = if inner < 480 { 130 } else { 180 };
    let columns = ((inner + TILE_GAP) / (least + TILE_GAP)).max(1);
    let width = ((inner + TILE_GAP) / columns - TILE_GAP).max(40);
    (width, width * 10 / 16, columns)
}
/// Schmaler stehen die Knöpfe der leeren Karte unter dem Text.
const STACKED: i32 = 620;
/// Knöpfe neben einer Zeile, im schmalen Fenster darunter
const BUTTONS: i32 = 112 + 8 + 112;

impl Gallery {
    pub unsafe fn new(window: u64) -> Self {
        // WS_CHILD, WS_CLIPSIBLINGS, WS_TABSTOP, ES_AUTOHSCROLL
        let field = |frame: u32, number: u64, most: u64| {
            let field = CreateWindowExW(frame, wide("EDIT").as_ptr(), null(), 0x4401_0080, 0, 0, 10, 10, window, number, 0, 0);
            SendMessageW(field, 0x30, GetStockObject(17), 0);
            SendMessageW(field, 0xc5, most, 0);
            field
        };
        let (find, field) = (field(0x200, FIND, 60), field(0, RENAME, 255));
        SendMessageW(find, 0x1501, 1, wide("Suchen").as_ptr() as i64);
        Gallery { open: false, evening: false, back: 0, lead: wallpaper::chosen(), find, words: String::new(), field, renaming: None, trouble: None, accepts: false }
    }
    pub fn is_find(&self, field: u64) -> bool {
        field == self.find
    }
    pub fn is_field(&self, field: u64) -> bool {
        field == self.field
    }
    /// Eine Seite geht auf, vorn steht dieses Bild.
    pub fn enter(&mut self, lead: String) {
        (self.open, self.evening, self.lead) = (false, false, lead);
    }
    /// Bekommt dieses Bild gerade einen neuen Namen? Ohne Umbenennen gilt das für jedes.
    pub fn is_renamed(&self, key: &str) -> bool {
        self.renaming.as_ref().is_none_or(|renaming| renaming == key)
    }
    pub unsafe fn search(&self) {
        SetFocus(self.find);
        SendMessageW(self.find, 0xb1, 0, -1);
    }
}
impl App {
    fn holds_gallery(&self) -> bool {
        self.gallery.open && self.page == PICTURE
    }
    /// Das gewählte Bild auf dieser Seite
    fn picked(&self) -> String {
        if self.gallery.evening { wallpaper::evening_choice(&self.chosen).unwrap_or_default() } else { self.chosen.clone() }
    }
    /// Einige für die Seite: das gewählte, die neuesten eigenen, dann welche von NyuOS
    fn some(&self, count: usize, own: usize) -> Vec<usize> {
        let broken = |tile: &Tile| tile.preview.as_ref().is_some_and(|preview| preview.2.is_empty());
        let first = self.tiles.iter().position(|tile| tile.choice.key.eq_ignore_ascii_case(&self.gallery.lead));
        let those = |own: bool| self.tiles.iter().enumerate().filter(move |(i, tile)| tile.choice.own == own && Some(*i) != first && !broken(tile)).map(|(i, _)| i);
        let ours = those(false).count();
        let own = own.max(count.saturating_sub(ours)) - usize::from(first.is_some());
        let mut all: Vec<usize> = first.into_iter().chain(those(true).take(own)).collect();
        let room = count.saturating_sub(all.len());
        all.extend(those(false).take(room));
        all.truncate(count);
        all
    }
    /// Stellt Bilder in Reihen auf. Liefert auch, wo das letzte Bild unten aufhört.
    fn lay(&self, to: &mut Vec<(Rect, usize)>, shown: &[usize], (left, top, inner): (i32, i32, i32), text: i32) -> i32 {
        let (width, height, columns) = grid(inner);
        let (mut y, mut bottom) = (top, top);
        for row in shown.chunks(columns as usize) {
            to.extend(row.iter().zip(0..).map(|(&i, column)| (Rect::sized(left + column * (width + TILE_GAP), y, width, height), i)));
            let extra = if self.gallery.trouble.is_some() && row.iter().any(|&i| self.is_renaming(i)) { TROUBLE } else { 0 };
            bottom = y + height + extra;
            y = bottom + text;
        }
        bottom
    }
    fn is_renaming(&self, i: usize) -> bool {
        self.gallery.renaming.as_ref().is_some_and(|key| self.tiles.get(i).is_some_and(|tile| tile.choice.key == *key))
    }
    fn layout(&self, client: &Rect) -> Layout {
        let mut all = Layout::default();
        let (left, right) = (side(client) + EDGE, client.right - EDGE);
        let inner = right - left - 2 * TILE_GAP;
        if self.holds_gallery() {
            let words: Vec<String> = self.gallery.words.to_lowercase().split_whitespace().map(String::from).collect();
            let mut top = HEAD - self.scroll;
            for own in [true, false] {
                let shown: Vec<usize> = (0..self.tiles.len()).filter(|&i| {
                    let choice = &self.tiles[i].choice;
                    choice.own == own && { let name = choice.name.to_lowercase(); words.iter().all(|word| name.contains(word.as_str())) }
                }).collect();
                let bottom = if !shown.is_empty() {
                    self.lay(&mut all.tiles, &shown, (left + TILE_GAP, top + 55, inner), 44) + 41
                } else if own && words.is_empty() {
                    top + 36 + if right - left < STACKED { 150 } else { 106 }
                } else {
                    top + 36 + RULE
                };
                all.groups.push((Rect::new(left, top + 36, right, bottom), own));
                top = bottom + 18;
                all.bottom = bottom;
            }
        } else if self.page == PICTURE {
            let columns = grid(inner).2 as usize;
            let shown = self.some(2 * columns, columns);
            let bottom = self.lay(&mut all.tiles, &shown, (left + TILE_GAP, HEAD + 44 - self.scroll, inner), 40) + 40;
            all.more = Some(Rect::new(left, bottom, right, bottom + 62));
            all.evening = Some(Rect::new(left, bottom + 62, right, bottom + 124));
            all.edit = Some(Rect::new(left, bottom + 124, right, bottom + 186));
            all.bottom = bottom + 186;
        }
        all
    }
    /// Unterkante der Unteransicht, `None`, wenn sie zu ist
    pub fn gallery_bottom(&self, client: &Rect) -> Option<i32> {
        self.holds_gallery().then(|| self.layout(client).bottom)
    }
    /// Unterkante der Karte auf der Seite „Hintergrundbild“
    pub fn grid_bottom(&self, client: &Rect) -> i32 {
        self.layout(client).bottom
    }
    /// Alles zum Anklicken. Ist die Unteransicht offen, gibt es daneben nichts anderes.
    pub fn gallery_items(&self, client: &Rect, items: &mut Vec<(Rect, Action)>) -> bool {
        let layout = self.layout(client);
        let open = self.holds_gallery();
        if open {
            items.push((Rect::sized(side(client) + EDGE - 6, 18 - self.scroll, 30, 32), Action::Gallery(Do::Leave)));
            if let Some((left, top)) = self.buttons(&layout) {
                items.push((Rect::sized(left, top, 112, 32), Action::Gallery(Do::Folder)));
                items.push((Rect::sized(left + 120, top, 112, 32), Action::Gallery(Do::Add)));
            }
        }
        for &(area, i) in &layout.tiles {
            items.push((area, Action::Tile(i)));
            if self.tiles[i].choice.movable && !self.is_renaming(i) {
                items.push((Rect::sized(area.right - 24, area.bottom + 5, 24, 22), Action::Gallery(Do::Rename(i))));
            }
        }
        if let Some(more) = layout.more {
            items.push((more, Action::Gallery(Do::All)));
        }
        // Was mit der Sonne wandert, bringt seine Nacht schon mit.
        if let Some(evening) = layout.evening.filter(|_| wallpaper::Series::of(&self.chosen).is_none()) {
            items.push((on_right(&evening), Action::Gallery(Do::Evening)));
            if wallpaper::evening().is_some() {
                items.push((on_right(&evening).moved(-120, 0), Action::Gallery(Do::NoEvening)));
            }
        }
        if let Some(row) = layout.evening.filter(|_| wallpaper::has_author(&self.chosen)) {
            items.push((author(&row), Action::Gallery(Do::Author)));
        }
        if let Some(edit) = layout.edit {
            items.push((on_right(&edit), Action::Gallery(Do::Edit)));
        }
        open
    }
    fn has_own(&self) -> bool {
        self.tiles.iter().any(|tile| tile.choice.own)
    }
    /// Wo die beiden Knöpfe zum Ordner anfangen
    fn buttons(&self, layout: &Layout) -> Option<(i32, i32)> {
        let card = layout.groups.first()?.0;
        let narrow = card.width() < STACKED;
        Some(if self.has_own() {
            (card.right - BUTTONS, card.top - 40)
        } else if narrow {
            (card.left + 86, card.top + 98)
        } else {
            (card.right - TILE_GAP - BUTTONS, card.top + 37)
        })
    }
    /// Das Bild in der Reihe darüber oder darunter
    pub fn beside(&self, client: &Rect, i: usize, down: bool) -> Option<usize> {
        let tiles = self.layout(client).tiles;
        let here = tiles.iter().find(|tile| tile.1 == i)?.0;
        tiles.iter().filter(|(area, _)| if down { area.top > here.top } else { area.top < here.top })
            .min_by_key(|(area, _)| ((area.top - here.top).abs(), (area.left - here.left).abs())).map(|tile| tile.1)
    }
    /// Schiebt die Felder an ihren Platz oder versteckt sie. `shown`: Der Inhalt ist zu sehen.
    pub unsafe fn arrange_gallery(&mut self, window: u64, client: &Rect, shown: bool) {
        let open = shown && self.holds_gallery();
        let place = |field: u64, area: Rect, on: bool| SetWindowPos(field, 0, area.left, area.top, area.width(), area.height(), if on { 0x54 } else { 0x94 });
        let (left, right) = (side(client) + EDGE, client.right - EDGE);
        let width = (right - left - 250).clamp(100, 188);
        place(self.gallery.find, Rect::sized(right - width, 18 - self.scroll, width, 32), open);
        let tile = if shown { self.layout(client).tiles.into_iter().find(|tile| self.is_renaming(tile.1)) } else { None };
        let area = tile.map_or(Rect::sized(0, 0, 10, 10), |(area, _)| Rect::sized(area.left + 1, area.bottom + 8, area.width() - 6, 20));
        place(self.gallery.field, area, tile.is_some());
        let accepts = open || shown && self.page == PICTURE;
        if accepts != self.gallery.accepts {
            self.gallery.accepts = accepts;
            DragAcceptFiles(window, accepts.into());
        }
    }
    /// Die nächste Vorschau, die fehlt: was zu sehen ist und gleich darunter. `None`, wenn nichts fehlt.
    pub fn missing(&mut self, client: &Rect) -> Option<(usize, (i32, i32))> {
        let (scale, layout) = (wallpaper::scale(), self.layout(client));
        let near: Vec<_> = layout.tiles.into_iter().filter(|(area, _)| area.bottom > -client.bottom / 2 && area.top < client.bottom * 3 / 2).collect();
        if self.tiles.iter().filter(|tile| tile.preview.is_some()).count() > KEPT {
            for (i, tile) in self.tiles.iter_mut().enumerate() {
                if !near.iter().any(|one| one.1 == i) {
                    tile.preview = None;
                }
            }
        }
        near.into_iter().map(|(area, i)| (i, (scale.to(area.width()), scale.to(area.height()))))
            .find(|&(i, size)| self.tiles[i].preview.as_ref().is_none_or(|preview| (preview.0, preview.1) != size))
    }

    /// Bilder und die Zeile darunter, auf der Seite selbst
    pub unsafe fn paint_some(&self, dc: u64, client: &Rect) {
        let layout = self.layout(client);
        for (area, i) in &layout.tiles {
            self.tile(dc, area, *i);
        }
        let Some(more) = layout.more else { return };
        let action = Action::Gallery(Do::All);
        let focus = self.keys && self.focus == action;
        if focus || self.hot == Some(action) {
            let inner = Rect::new(more.left + 1, more.top + 1, more.right - 1, more.bottom);
            fill(dc, &inner, color(if focus { CONTROL } else { ELEVATED }));
            fill(dc, &inner.grown(-1), color(ELEVATED));
        }
        fill(dc, &Rect::new(more.left + 1, more.top, more.right - 1, more.top + 1), color(HAIRLINE));
        let own = self.tiles.iter().filter(|tile| tile.choice.own).count();
        label(dc, &more, "Alle Hintergründe", &format!("{own} eigene, {} von NyuOS", self.tiles.len() - own), 70);
        write(dc, GetStockObject(17), Rect { left: more.right - TILE_GAP - 70, right: more.right - TILE_GAP - 28, ..more }, MUTED, &format!("{}", self.tiles.len()), LINE | 2);
        icon(dc, more.right - TILE_GAP - 10, (more.top + more.bottom) / 2, 16, &[&[(-2, -4), (2, 0), (-2, 4)]], MUTED);
        if let Some(evening) = layout.evening {
            fill(dc, &Rect::new(evening.left + TILE_GAP, evening.top, evening.right - TILE_GAP, evening.top + 1), color(HAIRLINE));
            let (own, thumb) = (wallpaper::evening(), Rect::sized(evening.left + TILE_GAP, evening.top + 11, 62, 39));
            look::framed(dc, &thumb, 7, SURFACE, look::day_and_night(self, (62, 39)));
            if wallpaper::Series::of(&self.chosen).is_some() {
                let still = wallpaper::screen()[27] & nt::option::SHADE_KEEPS_PICTURE != 0;
                let (from, font) = (wallpaper::has_author(&self.chosen), GetStockObject(17));
                label(dc, &Rect { left: thumb.right - TILE_GAP + 12, ..evening }, "Mit der Sonne", if still { "Immer Tag" } else { "Wandert durch den Tag" }, if from { 190 } else { 20 });
                if from {
                    let (name, action) = (author(&evening), Action::Gallery(Do::Author));
                    write(dc, font, Rect { left: name.left - 110, right: name.left - 5, ..name }, MUTED, "Bilder von", LINE | 2);
                    write(dc, font, name, INK, wallpaper::AUTHOR[0], LINE);
                    let strong = self.hot == Some(action) || self.keys && self.focus == action;
                    fill(dc, &Rect::new(name.left, name.bottom - 3, name.right, name.bottom - if strong { 1 } else { 2 }), color(INK));
                }
            } else {
            let about = if self.gallery.evening {
                "Klick oben das Bild dafür an".into()
            } else if wallpaper::screen()[27] & nt::option::SHADE_KEEPS_PICTURE != 0 {
                "Aus, das Bild bleibt immer gleich".into()
            } else {
                wallpaper::evening_of(&self.chosen).map_or("Dasselbe Bild, nur dunkler".into(), |key| format!("Geht über in „{}“", wallpaper::name(&key)))
            };
            label(dc, &Rect { left: thumb.right - TILE_GAP + 12, ..evening }, "Im Dunkeln", &about, if own.is_some() { 250 } else { 130 });
            self.button(dc, &on_right(&evening), Action::Gallery(Do::Evening), if self.gallery.evening { "Fertig" } else { "Auswählen" });
            if own.is_some() {
                self.button(dc, &on_right(&evening).moved(-120, 0), Action::Gallery(Do::NoEvening), "Entfernen");
            }
            }
        }
        if let Some(edit) = layout.edit {
            fill(dc, &Rect::new(edit.left + TILE_GAP, edit.top, edit.right - TILE_GAP, edit.top + 1), color(HAIRLINE));
            label(dc, &edit, "Effekte und Pinsel", "Schnee, Regen, Nebel und mehr auf dem Bild", 130);
            self.button(dc, &on_right(&edit), Action::Gallery(Do::Edit), "Gestalten");
        }
    }
    /// Die Unteransicht
    pub unsafe fn paint_all(&self, dc: u64, client: &Rect) {
        let (normal, [large, section], layout) = (GetStockObject(17), self.fonts, self.layout(client));
        let left = side(client) + EDGE;
        write(dc, large, Rect::new(crate::head(dc, self, client, left + 32, self.scroll), 16 - self.scroll, client.right - EDGE, HEAD - 16 - self.scroll), INK, "Alle Hintergründe", LINE);
        let searching = !self.gallery.words.trim().is_empty();
        let empty = !self.has_own() && !searching;
        for &(area, own) in &layout.groups {
            card(dc, &area);
            let name = if own { "Eigene" } else { "Von NyuOS" };
            let line = Rect::new(area.left, area.top - 36, area.right - if own && self.has_own() { BUTTONS + 8 } else { 0 }, area.top - 12);
            write(dc, section, line, INK, name, LINE);
            let wide = measure(section, &units(name))[0];
            let all = self.tiles.iter().filter(|tile| tile.choice.own == own);
            let count = |count: usize| format!("{count} {}", if count == 1 { "Bild" } else { "Bilder" });
            let about = match own {
                true if self.has_own() => {
                    let place = if area.width() < 500 { "" } else { " in „Wallpaper“" };
                    format!("{}{place}", count(all.filter(|tile| tile.choice.movable).count()))
                }
                true => String::new(),
                false => count(all.count()),
            };
            write(dc, normal, Rect { left: line.left + wide + 10, ..line }, MUTED, &about, LINE);
            if own && empty {
                let badge = Rect::sized(area.left + TILE_GAP, area.top + 24, 58, 58);
                round(dc, &badge, WINDOW_RADIUS, color(ELEVATED), color(ELEVATED));
                icon(dc, badge.left + 29, badge.top + 29, 28, &[&[(-6, -5), (6, -5), (6, 5), (-6, 5), (-6, -5)], &[(-6, 4), (-2, 0), (1, 3), (3, 1), (6, 4)]], MUTED);
                let text = Rect { left: area.left + 86, right: area.right - if area.width() < STACKED { 12 } else { BUTTONS + 22 }, ..area };
                write(dc, section, Rect { top: area.top + 32, bottom: area.top + 54, ..text }, INK, "Leg ein Bild in den Ordner „Wallpaper“", LINE);
                write(dc, normal, Rect { top: area.top + 52, bottom: area.top + 74, ..text }, MUTED, "PNG oder JPEG. Es erscheint dann hier.", LINE);
            } else if !layout.tiles.iter().any(|tile| self.tiles[tile.1].choice.own == own) {
                write(dc, normal, Rect { left: area.left + TILE_GAP, ..area }, MUTED, "Nichts gefunden", LINE);
            }
        }
        for (area, i) in &layout.tiles {
            self.tile(dc, area, *i);
        }
        for (area, action) in self.items(client) {
            match action {
                Action::Gallery(Do::Leave) => {
                    self.button(dc, &area, action, "");
                    icon(dc, (area.left + area.right) / 2, (area.top + area.bottom) / 2, 16, &[&[(2, -4), (-2, 0), (2, 4)]], INK);
                }
                Action::Gallery(Do::Folder) => self.button(dc, &area, action, "Ordner öffnen"),
                Action::Gallery(Do::Add) if empty => {
                    let focus = self.keys && self.focus == action;
                    round(dc, &area, CONTROL_RADIUS, color(ACCENT), color(if focus { INK } else { ACCENT }));
                    write(dc, normal, area, ON_ACCENT, "Hinzufügen …", LINE | 1);
                }
                Action::Gallery(Do::Add) => self.button(dc, &area, action, "Hinzufügen …"),
                _ => {}
            }
        }
    }
    unsafe fn tile(&self, dc: u64, area: &Rect, i: usize) {
        let (tile, action, pencil) = (&self.tiles[i], Action::Tile(i), Action::Gallery(Do::Rename(i)));
        let chosen = tile.choice.key.eq_ignore_ascii_case(&self.picked());
        let (focus, renaming) = (self.keys && self.focus == action, self.is_renaming(i));
        let hot = self.hot == Some(action) || self.hot == Some(pencil);
        if chosen || focus || hot || renaming {
            let edge = color(if chosen { INK } else if focus { CONTROL } else { BORDER });
            round(dc, &area.grown(4), 12, edge, edge);
            round(dc, &area.grown(2), 10, color(SURFACE), color(SURFACE));
        }
        match &tile.preview {
            Some((width, height, pixels)) if !pixels.is_empty() => NyuDrawPixels(dc, area, pixels.as_ptr(), *width, *height),
            other => {
                round(dc, area, CONTROL_RADIUS, color(ELEVATED), color(ELEVATED));
                write(dc, GetStockObject(17), *area, MUTED, if other.is_some() { "Nicht lesbar" } else { "" }, LINE | 1);
            }
        }
        if chosen {
            let badge = Rect::sized(area.right - 28, area.bottom - 28, 20, 20);
            round(dc, &badge, 10, color(INK), color(0xffffff));
            let pen = CreatePen(0, 2, color(0xffffff));
            let old = SelectObject(dc, pen);
            MoveToEx(dc, badge.left + 6, badge.top + 10, null_mut());
            LineTo(dc, badge.left + 9, badge.top + 13);
            LineTo(dc, badge.left + 14, badge.top + 7);
            SelectObject(dc, old);
            DeleteObject(pen);
        }
        if renaming {
            let frame = Rect::new(area.left - 2, area.bottom + 4, area.right + 2, area.bottom + 32);
            let edge = color(if self.gallery.trouble.is_some() { DANGER } else { ACCENT });
            round(dc, &frame, CONTROL_RADIUS, edge, edge);
            round(dc, &frame.grown(-2), CONTROL_RADIUS - 2, color(SURFACE), color(SURFACE));
            if let Some(trouble) = self.gallery.trouble {
                // DT_WORDBREAK
                write(dc, GetStockObject(17), Rect::new(area.left, frame.bottom + 3, area.right, frame.bottom + 3 + TROUBLE), DANGER, trouble, 0x10);
            }
            return;
        }
        let shown = hot && tile.choice.movable;
        write(dc, GetStockObject(17), Rect::new(area.left, area.bottom + 6, area.right - if shown { 28 } else { 0 }, area.bottom + 26), INK, &tile.choice.name, LINE);
        if shown {
            let place = Rect::sized(area.right - 24, area.bottom + 5, 24, 22);
            if self.hot == Some(pencil) {
                round(dc, &place, 6, color(ELEVATED), color(ELEVATED));
            }
            icon(dc, place.left + 12, place.top + 11, 16, &[&[(-5, 5), (-4, 1), (2, -5), (5, -2), (-1, 4), (-5, 5)], &[(0, -3), (3, 0)]], MUTED);
        }
    }
}
/// Linien um eine Mitte herum, siehe `grafik::chevron`
pub unsafe fn icon(dc: u64, x: i32, y: i32, size: i32, lines: &[&[(i32, i32)]], ink: u32) {
    let fine = grafik::CHEVRON_FINE;
    for line in lines {
        NyuDrawPixels(dc, &Rect::sized(x - size / 2, y - size / 2, size, size), grafik::chevron(line, grafik::washed(ink, crate::tint())).as_ptr(), fine, fine);
    }
}

unsafe fn complain(window: u64, message: &str) {
    MessageBoxW(window, wide(message).as_ptr(), wide(NAME).as_ptr(), 0x30);
}
pub unsafe fn act(window: u64, what: Do) {
    let Some(app) = crate::app(window) else { return };
    match what {
        Do::All | Do::Leave => {
            let open = what == Do::All;
            app.gallery.open = open;
            if open {
                (app.gallery.back, app.scroll, app.focus) = (app.scroll, 0, Action::Gallery(Do::Leave));
                SetWindowTextW(app.gallery.find, wide("").as_ptr());
            } else {
                app.gallery.lead = app.picked();
                (app.scroll, app.focus) = (app.gallery.back, Action::Gallery(Do::All));
            }
            app.hot = None;
            crate::reread(window);
        }
        Do::Evening => {
            app.gallery.evening = !app.gallery.evening;
            app.gallery.lead = app.picked();
            crate::reread(window);
        }
        Do::NoEvening => {
            crate::complain(window, wallpaper::choose_evening(None));
            app.gallery.evening = false;
            app.gallery.lead = app.picked();
            crate::reread(window);
        }
        Do::Edit => crate::editor::open(nt::lock::ON_DESKTOP),
        Do::Author => _ = crate::editor::ShellExecuteW(window, wide("open").as_ptr(), wide(wallpaper::AUTHOR[1]).as_ptr(), null(), null(), 1),
        Do::Folder => {
            let folder = wallpaper::make_own_folder();
            if folder.is_none_or(|folder| !storage::show(&folder)) {
                complain(window, "Der Ordner „Wallpaper“ lässt sich gerade nicht öffnen.");
            }
        }
        Do::Add => {
            if let Some(file) = crate::pick(window) {
                add(window, [file].into());
            }
        }
        Do::Rename(i) => {
            let Some(choice) = app.tiles.get(i).map(|tile| &tile.choice).filter(|choice| choice.movable) else { return };
            (app.gallery.renaming, app.gallery.trouble, app.focus) = (Some(choice.key.clone()), None, Action::Tile(i));
            SetWindowTextW(app.gallery.field, wide(&choice.name).as_ptr());
            crate::scroll(window, 0);
            repaint(window);
            SetFocus(app.gallery.field);
            SendMessageW(app.gallery.field, 0xb1, 0, -1);
        }
    }
}
/// Im Suchfeld steht etwas anderes.
pub unsafe fn found(window: u64) {
    let Some(app) = crate::app(window) else { return };
    app.gallery.words = String::from_utf16_lossy(&window_text(app.gallery.find));
    app.hot = None;
    crate::scroll(window, 0);
    repaint(window);
    PostMessageW(window, crate::NEXT, 0, 0);
}
/// Am neuen Namen wird weiter getippt.
pub unsafe fn typed(window: u64) {
    let Some(app) = crate::app(window) else { return };
    if app.gallery.trouble.take().is_some() {
        crate::scroll(window, 0);
        repaint(window);
    }
}
/// Schließt das Feld für den Namen.
pub unsafe fn stop(window: u64) {
    let Some(app) = crate::app(window) else { return };
    if app.gallery.renaming.take().is_none() {
        return;
    }
    app.gallery.trouble = None;
    if GetFocus() == app.gallery.field {
        SetFocus(window);
    }
    crate::scroll(window, 0);
    repaint(window);
}
/// Übernimmt den neuen Namen. Geht er nicht, bleibt das Feld offen, es sei denn, der Benutzer ist schon woanders.
pub unsafe fn finish(window: u64, stay: bool) {
    let Some(app) = crate::app(window) else { return };
    let Some(old) = app.gallery.renaming.clone() else { return };
    match rename(&old, String::from_utf16_lossy(&window_text(app.gallery.field)).trim()) {
        Ok(new) => {
            if let Some(tile) = app.tiles.iter_mut().find(|tile| tile.choice.key == old) {
                tile.choice.key = new.clone();
            }
            if app.gallery.lead.eq_ignore_ascii_case(&old) {
                app.gallery.lead = new;
            }
            app.chosen = wallpaper::chosen();
            app.lock.reload();
            stop(window);
            crate::reread(window);
        }
        Err(message) if stay => {
            app.gallery.trouble = Some(message);
            crate::scroll(window, 0);
            repaint(window);
        }
        Err(_) => stop(window),
    }
}
/// Benennt die Datei um, die Endung bleibt. Schreibtisch und Sperrbild zeigen das Bild weiter.
unsafe fn rename(old: &str, wanted: &str) -> Result<String, &'static str> {
    const FAILED: &str = "Das Bild lässt sich gerade nicht umbenennen.";
    let path = units(old);
    let now = name(&path);
    let (stem, rest) = now.split_at(ending(now, false));
    if wanted.is_empty() || units(wanted) == stem {
        return Ok(old.into());
    }
    let full = format!("{wanted}{}", String::from_utf16_lossy(rest));
    check(&full)?;
    let new = format!("{}{full}", String::from_utf16_lossy(&path[..path.len() - now.len()]));
    if MoveFileExW(wide(old).as_ptr(), wide(&new).as_ptr(), 0) == 0 {
        return Err(match last_error() {
            80 | 183 => "So heißt schon ein Bild. Nimm einen anderen Namen.",
            2 | 3 => "Dieses Bild gibt es nicht mehr.",
            5 => "Dafür fehlen die Rechte.",
            32 | 33 => "Das Bild ist noch geöffnet.",
            _ => FAILED,
        });
    }
    if !(wallpaper::moved(old, &new) && lock::moved(old, &new)) {
        // Sonst wäre nach dem nächsten Start das Bild weg.
        MoveFileExW(wide(&new).as_ptr(), wide(old).as_ptr(), 0);
        wallpaper::moved(&new, old);
        lock::moved(&new, old);
        return Err(FAILED);
    }
    Ok(new)
}

/// Kopiert Bilder nebenher in den Ordner, danach kommt `ADDED`.
unsafe fn add(window: u64, files: Vec<String>) {
    unsafe extern "system" fn work(argument: u64) -> u32 {
        let (window, files) = *Box::from_raw(argument as *mut (u64, Vec<String>));
        let code = match wallpaper::make_own_folder() {
            Some(folder) => files.iter().map(|file| copy(file, &folder)).find(|&code| code != 0).unwrap_or(0),
            None => 5,
        };
        PostMessageW(window, ADDED, code.into(), 0);
        0
    }
    if !disk::thread(work, (window, files)) {
        PostMessageW(window, ADDED, 8, 0);
    }
}
/// Kein Bild, das sich lesen lässt: ERROR_BAD_FORMAT
const NO_PICTURE: u32 = 11;
unsafe fn copy(file: &str, folder: &str) -> u32 {
    let path = units(file);
    let own = name(&path);
    if !wallpaper::is_picture(&String::from_utf16_lossy(own)) {
        return NO_PICTURE;
    }
    if file.strip_suffix(String::from_utf16_lossy(own).as_str()).is_some_and(|place| place.trim_end_matches('\\').eq_ignore_ascii_case(folder)) {
        return 0; // liegt schon da
    }
    let inside = |name: &[u16]| ended(&ordner::names::join(&units(folder), name));
    let mut target = own.to_vec();
    loop {
        if CopyFileW(ended(&path).as_ptr(), inside(&target).as_ptr(), 1) != 0 {
            return 0;
        }
        let code = last_error().max(1);
        if !matches!(code, 80 | 183) {
            return code;
        }
        match free(own, false, false, |name| GetFileAttributesW(inside(name).as_ptr()) != u32::MAX) {
            Some(name) => target = name,
            None => return code,
        }
    }
}
pub unsafe fn added(window: u64, code: u32) {
    crate::reread(window);
    complain(window, match code {
        0 => return,
        NO_PICTURE => "Das ist kein Bild, das NyuOS lesen kann. Nimm PNG oder JPEG.",
        2 | 3 => "Das Bild gibt es nicht mehr.",
        5 => "Dafür fehlen die Rechte.",
        112 => "Auf dem Laufwerk ist kein Platz mehr.",
        _ => "Das Bild ließ sich nicht hinzufügen.",
    });
}
/// WM_DROPFILES
pub unsafe fn dropped(window: u64, list: u64) {
    let files: Vec<String> = (0..DragQueryFileW(list, u32::MAX, null_mut(), 0)).map(|at| {
        let mut name = alloc::vec![0u16; DragQueryFileW(list, at, null_mut(), 0) as usize + 1];
        let length = DragQueryFileW(list, at, name.as_mut_ptr(), name.len() as u32) as usize;
        String::from_utf16_lossy(&name[..length.min(name.len())])
    }).collect();
    DragFinish(list);
    if crate::app(window).is_some_and(|app| app.gallery.accepts) && !files.is_empty() {
        add(window, files);
    }
}
