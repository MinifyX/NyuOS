// SPDX-License-Identifier: GPL-2.0-or-later
//! „Speicherplatz“: was ein Laufwerk belegt. Links die Ordner mit Balken, rechts dasselbe als Kacheln, nach Dateiart oder als
//! Liste der größten Dateien. Gezählt und gerechnet wird in `ordner::usage` und `ordner::tiles`, gezeichnet in `page`.
#![no_std]
#![no_main]
#![allow(clippy::missing_safety_doc)]
extern crate alloc;

mod clean;
mod disk;
mod page;
mod remove;
#[path = "../../monitor/src/ui.rs"]
#[allow(dead_code)] // Kurven und Seiten hat nur der Systemmonitor.
mod ui;
#[path = "../../einstellungen/src/store.rs"]
#[allow(dead_code)] // Hier geht es nur um Listen.
mod store;

use alloc::{format, string::String, sync::Arc, vec::Vec};
use client::{kernel32::*, Mutex};
use core::{ptr::null, sync::atomic::{AtomicU32, Ordering::Relaxed}};
use disk::Drive;
use gui::*;
use grafik::{Point, Rect};
use ordner::{names::{number, text, units}, tiles::Tile, usage::{Id, Item, Key, Part, Tree, View, HITS, ROOT}};

#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn GetMessageW(message: *mut [u64; 6], window: u64, from: u32, to: u32) -> i32;
    fn TranslateMessage(message: *const [u64; 6]) -> i32;
    fn DispatchMessageW(message: *const [u64; 6]) -> i64;
    fn PostQuitMessage(code: i32);
    fn FindWindowW(class: *const u16, title: *const u16) -> u64;
    fn SetForegroundWindow(window: u64) -> i32;
    fn CreatePopupMenu() -> u64;
    fn AppendMenuW(menu: u64, flags: u32, number: u64, text: *const u16) -> i32;
    fn TrackPopupMenu(menu: u64, flags: u32, x: i32, y: i32, reserved: i32, window: u64, area: *const Rect) -> i32;
    fn DestroyMenu(menu: u64) -> i32;
    fn ClientToScreen(window: u64, point: *mut Point) -> i32;
    fn GetDC(window: u64) -> u64;
    fn ReleaseDC(window: u64, dc: u64) -> i32;
}
#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn CreateCompatibleBitmap(dc: u64, width: i32, height: i32) -> u64;
    fn BitBlt(to: u64, x: i32, y: i32, width: i32, height: i32, from: u64, from_x: i32, from_y: i32, code: u32) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetCommandLineW() -> *const u16;
}
const CLASS: &str = "NyuSpeicherplatz";
const NAME: &str = "Speicherplatz";
/// Nur beim Zählen: das Ladesymbol drehen und ab und zu den neuen Stand zeigen
const TICK: u64 = 1;
const FIND: u64 = 2;
/// So viele Dateien stehen unter „Größte Dateien“.
const LARGEST: usize = 100;
/// Die Ansichten. „Ordner“ steht nur im schmalen Fenster zur Auswahl, sonst sind sie immer links zu sehen.
pub const PANES: [&str; 4] = ["Ordner", "Kacheln", "Dateiarten", "Größte Dateien"];
const FOLDERS: usize = 0;
const MAP: usize = 1;
const KINDS: usize = 2;
const FILES: usize = 3;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    Back,
    /// Name des Laufwerks: zeigt alle zur Auswahl.
    Drives,
    Drive(usize),
    /// Ein Ordner auf dem Weg hierher
    Crumb(u32),
    Pane(usize),
    /// Pfeil vor einer Zeile
    Fold(usize),
    Row(usize),
    Tile(usize),
    File(usize),
    /// Rollbalken links oder rechts
    Thumb(usize),
    /// Hört auf zu zählen.
    Stop,
    Show,
    Erase,
    Clean(clean::Do),
}
pub struct App {
    drives: Vec<Drive>,
    chosen: usize,
    /// Zeigt gerade alle Laufwerke zur Auswahl.
    choosing: bool,
    tree: Arc<Mutex<Tree>>,
    view: View,
    tiles: Vec<Tile>,
    /// Wo die Kacheln liegen
    ground: Rect,
    /// Größe und Zahl der Dateien je Zeile von `page::TYPES`
    kinds: [(u64, u32); page::TYPES.len()],
    largest: Vec<Item>,
    pane: usize,
    counting: bool,
    /// Der Benutzer hat das Zählen beendet.
    stopped: bool,
    /// Wann der Stand das nächste Mal erneuert wird
    next: u64,
    find: u64,
    /// Der angefangene Name beim Tippen und wann der letzte Buchstabe kam
    typed: (String, u64),
    /// Wie weit die Listen links und rechts gerollt sind
    scroll: [i32; 2],
    /// Welcher Rollbalken gezogen wird, und wie weit unter seiner Oberkante
    held: Option<(usize, i32)>,
    pub fonts: [u64; 5],
    pub hot: Option<Action>,
    pub focus: Action,
    pub keys: bool,
    pressed: Option<Action>,
    clean: clean::State,
}
pub static TINT: AtomicU32 = AtomicU32::new(0);

unsafe fn app<'a>(window: u64) -> Option<&'a mut App> {
    (GetWindowLongPtrW(window, -21) as *mut App).as_mut()
}
unsafe fn font(height: i32, weight: i32) -> u64 {
    let mut bytes = [0u8; 92];
    bytes[..4].copy_from_slice(&(-height).to_le_bytes());
    bytes[16..20].copy_from_slice(&weight.to_le_bytes());
    CreateFontIndirectW(bytes.as_ptr())
}
unsafe fn tell(window: u64, text: &str) {
    MessageBoxW(window, wide(text).as_ptr(), wide(NAME).as_ptr(), 0x30);
}

impl App {
    fn drive(&self) -> Option<&Drive> {
        self.drives.get(self.chosen)
    }
    /// Welche Ansicht zu sehen ist, im breiten Fenster rechts
    fn shown(&self, client: &Rect) -> usize {
        if page::is_wide(client) { self.pane.max(MAP) } else { self.pane }
    }
    /// Zählt das gewählte Laufwerk. `same`: Es ist noch dasselbe, was offen und gewählt war, bleibt es.
    unsafe fn count(&mut self, window: u64, same: bool) {
        let letter = self.drive().map(|drive| drive.letter);
        self.drives = disk::drives();
        self.chosen = self.drives.iter().position(|drive| Some(drive.letter) == letter).unwrap_or(0);
        let Some(letter) = self.drive().map(|drive| drive.letter) else { return };
        if same {
            self.view.restart(&self.tree.lock());
        } else {
            (self.view, self.scroll) = (View::default(), [0; 2]);
            SetWindowTextW(self.find, wide("").as_ptr());
        }
        (self.tree, self.counting) = disk::count(window, letter);
        (self.stopped, self.next) = (false, 0);
        SetTimer(window, TICK, 16, 0);
    }
    /// Der Baum oder die Ansicht hat sich geändert: Zeilen, Arten und größte Dateien neu.
    fn refresh(&mut self) {
        let tree = self.tree.lock();
        self.view.refresh(&tree);
        let top = self.view.top(&tree);
        if self.pane == KINDS {
            self.kinds = tree.sums(top, page::kind_of);
        }
        if self.pane == FILES {
            self.largest = tree.largest(top, LARGEST).into_iter().map(|node| tree.item(node)).collect();
        }
        self.ground = Rect::default();
    }
    /// Legt die Kacheln, wenn sich ihr Platz oder ihr Inhalt geändert hat.
    fn lay(&mut self, client: &Rect) {
        let ground = page::ground(client);
        if self.shown(client) == MAP && self.ground != ground {
            self.tiles = ordner::tiles::map(&self.tree.lock(), &self.view.tops, [ground.left, ground.top, ground.right, ground.bottom]);
            self.ground = ground;
        }
    }
    /// Etwas mit seiner Größe. Was nur zusammen dasteht, gibt es nur, wenn es irgendwo zu sehen ist.
    fn known(&self, tree: &Tree, id: Id) -> Option<Item> {
        if id.part == Part::One {
            return Some(tree.item(id.node));
        }
        self.view.rows.iter().map(|row| row.item).chain(self.tiles.iter().map(|tile| tile.item)).find(|item| item.id == id)
    }
    /// Worauf sich Knöpfe und Menü beziehen
    fn item_of(&self, action: Action) -> Option<Item> {
        match action {
            Action::Row(at) | Action::Fold(at) => self.view.rows.get(at).map(|row| row.item),
            Action::Tile(at) => self.tiles.get(at).map(|tile| tile.item),
            Action::File(at) => self.largest.get(at).copied(),
            _ => None,
        }
    }
    /// Schiebt links so weit, dass die gewählte Zeile zu sehen ist, und rechts die gewählte Datei.
    fn show_chosen(&mut self, client: &Rect) {
        if let (Some(at), Some(body)) = (self.view.at(&self.tree.lock()), page::list(client, self.shown(client))) {
            let top = at as i32 * page::ROW;
            self.scroll[0] = self.scroll[0].min(top).max(top + page::ROW - body.height());
        }
    }
    fn file_at(&self) -> Option<usize> {
        self.largest.iter().position(|item| Some(item.id) == self.view.selected)
    }
    /// Ein Klick hier markiert dasselbe auch auf der anderen Seite.
    fn choose(&mut self, action: Action, client: &Rect) {
        let Some(item) = self.item_of(action) else { return };
        match action {
            Action::Tile(_) if self.view.is_searching() => self.view.selected = Some(item.id),
            Action::Tile(_) => self.view.reveal(&self.tree.lock(), item.id),
            Action::Row(at) => self.view.select(at),
            _ => self.view.selected = Some(item.id),
        }
        if !matches!(action, Action::Row(_)) {
            self.show_chosen(client);
        }
    }
}
/// Nach jeder Änderung: Grenzen prüfen, Suchfeld schieben, neu zeichnen
unsafe fn update(window: u64) {
    let client = size(window);
    let Some(app) = app(window) else { return };
    if !app.clean.on {
        app.lay(&client);
    }
    let most = page::most(app, &client);
    app.scroll = [0, 1].map(|at| app.scroll[at].clamp(0, most[at]));
    let area = page::field(&client);
    SetWindowPos(app.find, 0, area.left, area.top, area.width(), area.height(), if app.clean.on { 0x94 } else { 0x54 });
    repaint(window);
}
unsafe fn paint(window: u64) {
    let mut info = Paint::default();
    let screen = BeginPaint(window, &mut info);
    let client = size(window);
    let look = ui::screen();
    gui::use_shade(look[26]);
    TINT.store(look[19], Relaxed);
    // Erst im Speicher, sonst flackert es.
    let dc = CreateCompatibleDC(screen);
    let bitmap = CreateCompatibleBitmap(screen, client.right.max(1), client.bottom.max(1));
    let old = SelectObject(dc, bitmap);
    SetBkMode(dc, 1);
    if let Some(app) = app(window) {
        page::view(app, client, dc);
    }
    BitBlt(screen, 0, 0, client.right, client.bottom, dc, 0, 0, 0x00cc_0020);
    SelectObject(dc, old);
    DeleteDC(dc);
    DeleteObject(bitmap);
    EndPaint(window, &info);
}
/// Was an dieser Stelle liegt
unsafe fn hit(window: u64, x: i32, y: i32) -> Option<Action> {
    let client = size(window);
    let app = app(window)?;
    page::view(app, client, 0).items.into_iter().find(|item| item.0.contains(x, y)).map(|item| item.1)
}
/// Geht in einen Ordner hinein. Was sich nur aufklappen lässt, klappt auf, eine Datei zeigt „Dateien“.
unsafe fn enter(window: u64, item: Item) {
    let Some(app) = app(window) else { return };
    let entered = app.view.enter(&app.tree.lock(), item.id);
    if entered {
        app.scroll = [0; 2];
        // Meldet sich nur, wenn etwas im Suchfeld stand.
        SetWindowTextW(app.find, wide("").as_ptr());
        app.refresh();
    } else if matches!(item.id.part, Part::Small | Part::SmallFiles) {
        app.view.reveal(&app.tree.lock(), item.id);
        if let Some(at) = app.view.rows.iter().position(|row| row.item.id == item.id) {
            let open = app.view.is_open(&app.view.rows[at]);
            app.view.unfold(&app.tree.lock(), at, !open);
        }
        app.show_chosen(&size(window));
    } else if item.id.part == Part::One && !app.tree.lock().is_folder(item.id.node) {
        remove::show(window, item.id);
    }
}
unsafe fn back(window: u64) {
    let client = size(window);
    let Some(app) = app(window).filter(|app| !app.clean.on) else { return };
    if app.view.can_go_back() {
        app.view.back(&app.tree.lock());
        SetWindowTextW(app.find, wide("").as_ptr());
        app.refresh();
        app.scroll = [0; 2];
        app.show_chosen(&client);
        update(window);
    }
}
unsafe fn act(window: u64, action: Action) {
    let client = size(window);
    let Some(app) = app(window) else { return };
    let was_choosing = core::mem::take(&mut app.choosing);
    if matches!(action, Action::Clean(clean::Do::Group(_) | clean::Do::Item(..))) {
        if let Some((area, _)) = page::view(app, client, 0).items.into_iter().find(|item| item.1 == action) {
            gui::write_tick(window, &area, 500);
        }
    }
    if !matches!(action, Action::Stop | Action::Drive(_)) {
        app.focus = action;
    }
    match action {
        Action::Back => back(window),
        Action::Drives => {
            app.choosing = !was_choosing;
            if app.choosing {
                let letter = app.drive().map(|drive| drive.letter);
                app.drives = disk::drives();
                app.chosen = app.drives.iter().position(|drive| Some(drive.letter) == letter).unwrap_or(0);
            }
        }
        Action::Drive(at) => {
            app.focus = Action::Drives;
            if at != app.chosen {
                app.chosen = at;
                if app.clean.on {
                    (app.view, app.scroll) = (View::default(), [0; 2]);
                    clean::act(window, clean::Do::Search);
                } else {
                    app.count(window, false);
                    app.refresh();
                }
            }
        }
        Action::Crumb(node) => {
            app.view.climb(&app.tree.lock(), node);
            SetWindowTextW(app.find, wide("").as_ptr());
            app.scroll = [0; 2];
            app.refresh();
            app.show_chosen(&client);
        }
        Action::Pane(pane) => {
            (app.pane, app.scroll[1]) = (pane, 0);
            app.refresh();
        }
        Action::Fold(at) => {
            let open = app.view.rows.get(at).is_some_and(|row| !app.view.is_open(row));
            app.view.unfold(&app.tree.lock(), at, open);
            app.focus = Action::Row(at);
        }
        Action::Row(_) | Action::Tile(_) | Action::File(_) => app.choose(action, &client),
        Action::Thumb(_) => {}
        Action::Stop => stop(app),
        Action::Show => {
            let id = app.view.selected.unwrap_or_else(|| app.view.top(&app.tree.lock()));
            remove::show(window, id);
        }
        Action::Erase => remove::ask(window),
        Action::Clean(what) => clean::act(window, what),
    }
    update(window);
}
fn stop(app: &mut App) {
    if app.counting {
        disk::stop();
        (app.counting, app.stopped) = (false, true);
        app.refresh();
        app.view.settle();
    }
}
/// Zieht den Rollbalken einer Liste.
unsafe fn drag(window: u64, y: i32) {
    let client = size(window);
    let Some(app) = app(window) else { return };
    let Some((side, held)) = app.held else { return };
    let Some((body, thumb)) = page::thumbs(app, &client)[side] else { return };
    let (way, most) = (i64::from((body.height() - thumb.height()).max(1)), page::most(app, &client)[side]);
    app.scroll[side] = (i64::from(y - held - body.top) * i64::from(most) / way).clamp(0, most.into()) as i32;
    update(window);
}
/// Rechtsklick, `item` ist, was darunter liegt.
unsafe fn menu(window: u64, item: Option<Item>, mut place: Point) {
    let Some(app) = app(window).filter(|app| !app.clean.on) else { return };
    let menu = CreatePopupMenu();
    let is_bin = item.is_some_and(|item| page::is_bin(&app.tree.lock(), item.id));
    if let Some(item) = item {
        if app.tree.lock().can_enter(item.id) {
            AppendMenuW(menu, 0, 4, wide("Öffnen").as_ptr());
        }
        AppendMenuW(menu, 0, 1, wide(if is_bin { "Papierkorb öffnen" } else { "Im Dateimanager zeigen" }).as_ptr());
        if !is_bin {
            AppendMenuW(menu, u32::from(!remove::can(app, item.id)), 2, wide("Löschen …\tEntf").as_ptr());
        }
        AppendMenuW(menu, 0x800, 0, null());
    }
    AppendMenuW(menu, 0, 3, wide("Neu zählen\tF5").as_ptr());
    ClientToScreen(window, &mut place);
    // TPM_RETURNCMD, TPM_NONOTIFY
    let command = TrackPopupMenu(menu, 0x180, place.x, place.y, 0, window, null());
    DestroyMenu(menu);
    match (command, item) {
        (4, Some(item)) => enter(window, item),
        (1, Some(_)) if is_bin => drop(disk::open(disk::MANAGER, "/papierkorb")),
        (1, Some(item)) => remove::show(window, item.id),
        (2, Some(_)) => remove::ask(window),
        (3, _) => recount(window),
        _ => return,
    }
    update(window);
}
unsafe fn recount(window: u64) {
    if let Some(app) = app(window) {
        app.count(window, true);
        app.refresh();
    }
    update(window);
}
/// Tasten im Fenster. `false`: Sie gehört nicht dazu.
unsafe fn key(window: u64, code: u32) -> bool {
    let client = size(window);
    let Some(app) = app(window) else { return false };
    let (shift, control) = (GetKeyState(0x10) < 0, GetKeyState(0x11) < 0);
    if app.clean.on && !app.choosing {
        return clean_key(window, code);
    }
    match code {
        0x74 => {
            recount(window);
            return true;
        }
        0x46 if control => {
            SetFocus(app.find);
            SendMessageW(app.find, 0xb1, 0, -1); // EM_SETSEL
            return true;
        }
        0x1b => {
            if app.choosing { app.choosing = false } else if app.counting { stop(app) }
            update(window);
            return true;
        }
        0x2e => {
            remove::ask(window);
            return true;
        }
        _ => {}
    }
    let mut items: Vec<(Rect, Action)> = page::view(app, client, 0).items;
    let here = match app.focus {
        Action::Row(_) => Action::Row(app.view.at(&app.tree.lock()).unwrap_or(0)),
        Action::File(_) => Action::File(app.file_at().unwrap_or(0)),
        other => other,
    };
    // Menütaste, Umschalt+F10
    if code == 0x5d || code == 0x79 && shift {
        let place = items.iter().find(|item| item.1 == here).map_or(Point { x: 40, y: 200 }, |item| Point { x: item.0.left + 40, y: item.0.bottom });
        menu(window, app.item_of(here).filter(|_| app.view.selected.is_some()), place);
        return true;
    }
    let in_list = matches!(here, Action::Row(_)) && !app.choosing;
    if in_list {
        let pressed = match code {
            0x26 => Key::Up,
            0x28 => Key::Down,
            0x25 => Key::Left,
            0x27 => Key::Right,
            0x24 => Key::First,
            0x23 => Key::Last,
            0x21 => Key::PageUp,
            0x22 => Key::PageDown,
            0x0d => {
                app.keys = true;
                let item = app.view.at(&app.tree.lock()).map(|at| app.view.rows[at].item);
                item.into_iter().for_each(|item| enter(window, item));
                update(window);
                return true;
            }
            _ => return tab(window, code, items, here),
        };
        let page_rows = page::list(&client, app.shown(&client)).map_or(1, |body| (body.height() / page::ROW).max(1)) as usize;
        app.view.key(&app.tree.lock(), pressed, page_rows);
        app.keys = true;
        app.show_chosen(&client);
        update(window);
        return true;
    }
    if let (Action::File(at), 0x21..=0x24 | 0x26 | 0x28 | 0x0d) = (here, code) {
        if code == 0x0d {
            app.item_of(here).into_iter().for_each(|item| enter(window, item));
            return true;
        }
        let last = app.largest.len().saturating_sub(1);
        let at = match code {
            0x26 if app.file_at().is_some() => at.saturating_sub(1),
            0x28 if app.file_at().is_some() => at + 1,
            0x21 => at.saturating_sub(8),
            0x22 => at + 8,
            0x24 => 0,
            0x23 => last,
            _ => at,
        }.min(last);
        app.choose(Action::File(at), &client);
        let (top, height) = (at as i32 * page::TALL, page::right_list(&client).height());
        app.scroll[1] = app.scroll[1].min(top).max(top + page::TALL - height);
        app.keys = true;
        update(window);
        return true;
    }
    items.retain(|item| app.choosing == matches!(item.1, Action::Drive(_)));
    tab(window, code, items, here)
}
/// Tasten beim Aufräumen: Die ganze Liste ist zu erreichen, auch was gerade nicht zu sehen ist.
unsafe fn clean_key(window: u64, code: u32) -> bool {
    let client = size(window);
    let Some(app) = app(window) else { return false };
    let mut all: Vec<Action> = page::view(app, client, 0).items.into_iter().map(|item| item.1).collect();
    let list = clean::stops(app);
    let first = all.iter().position(|one| list.contains(one)).unwrap_or(all.len());
    all.retain(|one| !list.contains(one) && !matches!(one, Action::Thumb(_)));
    all.splice(first.min(all.len())..first.min(all.len()), list);
    let (at, last) = (all.iter().position(|&one| one == app.focus), all.len().saturating_sub(1));
    let next = match code {
        0x74 => {
            act(window, Action::Clean(clean::Do::Search));
            return true;
        }
        0x0d | 0x20 => {
            if at.is_some() {
                app.keys = true;
                act(window, app.focus);
            }
            return true;
        }
        0x09 if GetKeyState(0x10) < 0 => at.map_or(last, |at| if at == 0 { last } else { at - 1 }),
        0x09 => at.map_or(0, |at| if at == last { 0 } else { at + 1 }),
        0x26 => at.map_or(0, |at| at.saturating_sub(1)),
        0x28 => at.map_or(0, |at| (at + 1).min(last)),
        0x24 => 0,
        0x23 => last,
        _ => return false,
    };
    if let Some(&focus) = all.get(next) {
        (app.keys, app.focus) = (true, focus);
        clean::show_focus(app, &client);
        update(window);
    }
    true
}
/// Tabulator, Pfeile und Eingabe zwischen den Knöpfen
unsafe fn tab(window: u64, code: u32, mut items: Vec<(Rect, Action)>, here: Action) -> bool {
    let Some(app) = app(window) else { return false };
    // Von einer Liste reicht mit der Tabulatortaste eine Zeile, die übrigen kommen mit den Pfeilen. Die Kacheln zeigen dasselbe.
    let (row, file) = (app.view.at(&app.tree.lock()).unwrap_or(0), app.file_at().unwrap_or(0));
    items.retain(|item| match item.1 {
        Action::Tile(_) | Action::Fold(_) | Action::Thumb(_) => false,
        Action::Row(at) => at == row,
        Action::File(at) => at == file,
        _ => true,
    });
    let at = items.iter().position(|item| item.1 == here);
    let count = items.len() as i32;
    if count == 0 {
        return false;
    }
    let next = match code {
        0x09 => at.map_or(0, |at| at as i32 + if GetKeyState(0x10) < 0 { -1 } else { 1 }),
        0x25 | 0x26 => at.map_or(0, |at| (at as i32 - 1).max(0)),
        0x27 | 0x28 => at.map_or(0, |at| (at as i32 + 1).min(count - 1)),
        0x0d | 0x20 => {
            if at.is_some() {
                app.keys = true;
                act(window, here);
            }
            return true;
        }
        _ => return false,
    };
    (app.keys, app.focus) = (true, items[next.rem_euclid(count) as usize].1);
    update(window);
    true
}
/// Getippte Zeichen: Anfang eines Namens, + - * wie in der Baumansicht, Rücktaste geht zurück.
unsafe fn typed(window: u64, code: u32) {
    let client = size(window);
    let Some(app) = app(window) else { return };
    let Some(c) = char::from_u32(code) else { return };
    if c == '\x08' {
        return back(window);
    }
    if app.clean.on || !matches!(app.focus, Action::Row(_)) {
        return;
    }
    let tree = app.tree.lock();
    match c {
        '+' => app.view.key(&tree, Key::Open, 1),
        '-' => app.view.key(&tree, Key::Close, 1),
        '*' => app.view.key(&tree, Key::OpenAll, 1),
        c if c > ' ' || c == ' ' && !app.typed.0.is_empty() => {
            let now = GetTickCount64();
            if now - app.typed.1 > 1000 {
                app.typed.0.clear();
            }
            // Derselbe Buchstabe noch einmal geht zum nächsten.
            if *app.typed.0 != *c.encode_utf8(&mut [0; 4]) {
                app.typed.0.push(c);
            }
            app.typed.1 = now;
            app.view.typed(&tree, &app.typed.0);
        }
        _ => return,
    }
    drop(tree);
    app.keys = true;
    app.show_chosen(&client);
    update(window);
}
/// Tasten im Suchfeld, die dem Fenster gehören
unsafe fn field_key(window: u64, code: u64) -> bool {
    let Some(app) = app(window) else { return false };
    match code {
        0x74 => recount(window),
        0x1b | 0x09 | 0x0d | 0x28 => {
            if code == 0x1b {
                SetWindowTextW(app.find, wide("").as_ptr());
            }
            let row = app.view.at(&app.tree.lock());
            if row.is_none() {
                app.view.select(0);
            }
            (app.keys, app.focus) = (true, Action::Row(row.unwrap_or(0)));
            SetFocus(window);
            update(window);
        }
        _ => return false,
    }
    true
}
unsafe fn create(window: u64) {
    // WS_CHILD, WS_CLIPSIBLINGS, WS_TABSTOP, ES_AUTOHSCROLL
    let find = CreateWindowExW(0x200, wide("EDIT").as_ptr(), null(), 0x4401_0080, 0, 0, 10, 10, window, FIND, 0, 0);
    SendMessageW(find, 0x30, GetStockObject(17), 0);
    SendMessageW(find, 0xc5, 100, 0);
    SendMessageW(find, 0x1501, 1, wide("Suchen").as_ptr() as i64);
    let new = App { drives: disk::drives(), chosen: 0, choosing: false, tree: Arc::new(Mutex::new(Tree::new(&[], 0))), view: View::default(), tiles: Vec::new(), ground: Rect::default(),
        kinds: Default::default(), largest: Vec::new(), pane: MAP, counting: false, stopped: false, next: 0, find, typed: (String::new(), 0), scroll: [0; 2], held: None,
        fonts: [font(15, 600), font(20, 600), font(22, 600), font(13, 600), font(12, 400)], hot: None, focus: Action::Row(0), keys: false, pressed: None, clean: clean::State::default() };
    SetWindowLongPtrW(window, -21, alloc::boxed::Box::into_raw(alloc::boxed::Box::new(new)) as i64);
}
/// Zeigt, was auf der Befehlszeile steht: einen Pfad, oder nach `/` eine Ansicht. Ohne Pfad ist es `C:`.
unsafe fn open(window: u64, wanted: &str) {
    let Some(app) = app(window) else { return };
    let wanted = wanted.trim().trim_matches('"');
    if let Some(drive) = wanted.strip_prefix(clean::OPEN) {
        let letter = drive.trim().bytes().next().map_or(b'C', |letter| letter.to_ascii_uppercase());
        app.chosen = app.drives.iter().position(|drive| drive.letter == letter).unwrap_or(0);
        disk::stop();
        (app.counting, app.view) = (false, View::default());
        clean::act(window, clean::Do::Show(true));
        return update(window);
    }
    app.clean.on = false;
    if let Some(pane) = wanted.strip_prefix('/').and_then(|name| PANES.iter().position(|pane| *pane == name)) {
        app.pane = pane;
    }
    let path = units(&if wanted.starts_with('/') || wanted.is_empty() { r"C:\".into() } else if wanted.ends_with(':') { format!("{wanted}\\") } else { String::from(wanted) });
    let letter = path.first().map(|&unit| (unit as u8).to_ascii_uppercase());
    let at = app.drives.iter().position(|drive| Some(drive.letter) == letter).unwrap_or(0);
    // Ist das Laufwerk schon gezählt, reicht es, dorthin zu gehen.
    let known = if app.chosen == at { app.tree.lock().find(&path) } else { None };
    if let Some(node) = known.filter(|_| !app.counting) {
        app.view.climb(&app.tree.lock(), ROOT);
        if node != ROOT {
            app.view.reveal(&app.tree.lock(), Id::one(node));
            let row = app.view.at(&app.tree.lock()).unwrap_or(0);
            app.view.unfold(&app.tree.lock(), row, true);
        }
        app.refresh();
        app.show_chosen(&size(window));
    } else {
        app.chosen = at;
        app.count(window, false);
        if path.len() > 3 {
            app.view.expect(&path);
        }
        app.refresh();
    }
    update(window);
}
#[bridge::callback]
unsafe extern "system" fn proc(window: u64, message: u32, first: u64, second: i64) -> i64 {
    match message {
        0x1 => create(window),
        0x2 => PostQuitMessage(0),
        // WM_SIZE, 1 = verkleinert
        0x5 if first != 1 => {
            update(window);
            if let Some(app) = app(window) {
                app.show_chosen(&size(window));
            }
            update(window);
        }
        0x1a | 0x7e => update(window),
        0xf => paint(window),
        0x14 => return 1,
        // WM_GETMINMAXINFO
        0x24 => {
            let limits = second as *mut [i32; 10];
            ((*limits)[6], (*limits)[7]) = (460, 420);
        }
        // WM_COPYDATA: Ein zweiter Start zeigt seinen Pfad hier.
        0x4a => {
            let data = second as *const [u64; 3];
            let line = core::slice::from_raw_parts((*data)[2] as *const u16, if (*data)[2] == 0 { 0 } else { (*data)[1] as u32 as usize / 2 });
            open(window, &text(line));
            return 1;
        }
        // WM_COMMAND: Im Suchfeld steht etwas anderes.
        0x111 if first == 0x300 << 16 | FIND => {
            let Some(app) = app(window) else { return 0 };
            let words = String::from_utf16_lossy(&window_text(app.find));
            if app.view.is_searching() || !words.trim().is_empty() {
                app.view.search(&app.tree.lock(), &words);
                app.ground = Rect::default();
                app.scroll[0] = 0;
                app.show_chosen(&size(window));
                update(window);
            }
        }
        // WM_TIMER
        0x113 if first == TICK => {
            let Some(app) = app(window) else { return 0 };
            let now = GetTickCount64();
            if clean::is_busy(app) {
                let dc = GetDC(window);
                page::spin(app, size(window), dc);
                ReleaseDC(window, dc);
            } else if !app.counting {
                KillTimer(window, TICK);
            } else if now >= app.next {
                grow(app, &size(window));
                // Ein großer Baum braucht länger. Mehr als ein Viertel der Zeit nimmt das nicht.
                let done = GetTickCount64();
                app.next = done + (4 * (done - now)).max(250);
                update(window);
            } else {
                let dc = GetDC(window);
                page::spin(app, size(window), dc);
                ReleaseDC(window, dc);
            }
        }
        disk::COUNTED if disk::is_current(first) => {
            let Some(app) = app(window) else { return 0 };
            app.counting = false;
            grow(app, &size(window));
            app.view.settle();
            update(window);
        }
        clean::FOUND => clean::found(window, first, second as *mut _),
        clean::ERASED => clean::erased(window, first, second),
        remove::DONE => remove::done(window, first as u32, *alloc::boxed::Box::from_raw(second as *mut ordner::Path)),
        0x100 => drop(key(window, first as u32)),
        // Alt+Links
        0x104 if first == 0x25 => back(window),
        0x104 if first == 0x79 => drop(key(window, 0x79)),
        0x102 => typed(window, first as u32),
        0x200 => {
            if app(window).is_some_and(|app| app.held.is_some()) {
                drag(window, high(second));
                return 0;
            }
            let hot = hit(window, low(second), high(second));
            let Some(app) = app(window) else { return 0 };
            if app.hot != hot {
                app.hot = hot;
                TrackMouseEvent(&Track { size: size_of::<Track>() as u32, flags: 2, window, time: 0 });
                repaint(window);
            }
            let is_plain = matches!(hot, None | Some(Action::Row(_) | Action::File(_) | Action::Tile(_) | Action::Thumb(_) | Action::Fold(_)));
            SetCursor(LoadCursorW(0, if is_plain { 32512 } else { 32649 } as *const u16));
        }
        0x2a3 => {
            if let Some(app) = app(window) {
                app.hot = None;
            }
            repaint(window);
        }
        // 0x203 ist der zweite Klick eines Doppelklicks.
        0x201 | 0x203 | 0x204 => {
            SetFocus(window);
            let hit = hit(window, low(second), high(second));
            let client = size(window);
            let Some(app) = app(window) else { return 0 };
            app.keys = false;
            match hit {
                Some(Action::Thumb(side)) if message != 0x204 => {
                    let Some((_, thumb)) = page::thumbs(app, &client)[side] else { return 0 };
                    let y = high(second);
                    // Neben dem Balken springt er dorthin.
                    app.held = Some((side, if (thumb.top..thumb.bottom).contains(&y) { y - thumb.top } else { thumb.height() / 2 }));
                    SetCapture(window);
                    drag(window, y);
                }
                // Auswählen geht sofort, ein Knopf gilt wie überall erst beim Loslassen.
                Some(action @ (Action::Row(_) | Action::Tile(_) | Action::File(_))) => {
                    let item = app.item_of(action);
                    act(window, action);
                    if let (0x203, Some(item)) = (message, item) {
                        enter(window, item);
                        update(window);
                    }
                }
                Some(action @ Action::Fold(at)) => act(window, if message == 0x204 { Action::Row(at) } else { action }),
                Some(action) if message != 0x204 => {
                    app.pressed = Some(action);
                    SetCapture(window);
                }
                _ => {
                    app.choosing = false;
                    update(window);
                }
            }
        }
        // WM_LBUTTONUP
        0x202 => {
            let pressed = app(window).and_then(|app| {
                app.held = None;
                app.pressed.take()
            });
            let same = pressed.filter(|&pressed| hit(window, low(second), high(second)) == Some(pressed));
            ReleaseCapture();
            same.into_iter().for_each(|action| act(window, action));
            repaint(window);
        }
        0x205 => {
            let hit = hit(window, low(second), high(second));
            let Some(app) = app(window) else { return 0 };
            let item = hit.and_then(|action| app.item_of(action));
            menu(window, item, Point { x: low(second), y: high(second) });
        }
        // WM_XBUTTONUP: die Taste für zurück an der Maus
        0x20c if first >> 16 == 1 => back(window),
        // WM_CAPTURECHANGED
        0x215 => {
            if let Some(app) = app(window) {
                (app.held, app.pressed) = (None, None);
            }
        }
        0x20a => {
            let client = size(window);
            let mut point = Point::default();
            GetCursorPos(&mut point);
            ScreenToClient(window, &mut point);
            let Some(app) = app(window) else { return 0 };
            // Es rollt die Liste unter der Maus, sonst die Ordner.
            let side = usize::from(page::list(&client, app.shown(&client)).is_none_or(|body| page::is_wide(&client) && point.x > body.right));
            // Drei Zeilen je Raste, wie überall in Windows
            let side = if app.clean.on { 0 } else { side };
            app.scroll[side] -= high(first as i64) * 3 * page::ROW / 120;
            update(window);
        }
        _ => return DefWindowProcW(window, message, first, second),
    }
    0
}
/// Der Baum ist gewachsen. Die gewählte Zeile bleibt dabei an ihrer Stelle, wenn sie zu sehen ist.
fn grow(app: &mut App, client: &Rect) {
    let height = page::list(client, app.shown(client)).map_or(0, |body| body.height());
    let place = |app: &App| app.view.at(&app.tree.lock()).map(|at| at as i32 * page::ROW - app.scroll[0]);
    let before = place(app).filter(|top| (0..height).contains(top));
    let old = app.view.selected;
    app.refresh();
    if let (Some(before), Some(after)) = (before, place(app)) {
        app.scroll[0] += after - before;
    } else if old.is_none() && app.view.selected.is_some() {
        app.show_chosen(client); // Der Pfad von der Befehlszeile ist da.
    }
}

#[bridge::export]
unsafe extern "system" fn start(_peb: u64) -> u32 {
    let (class, name) = (wide(CLASS), wide(NAME));
    let line = String::from_utf16_lossy(base::text::slice(GetCommandLineW()));
    // Hinter dem Namen des Programms
    let wanted = match line.strip_prefix('"') {
        Some(rest) => rest.split_once('"').map_or("", |parts| parts.1),
        None => line.split_once(' ').map_or("", |parts| parts.1),
    };
    if wanted.trim() == clean::AUTO {
        clean::alone();
        return 0;
    }
    let open_window = FindWindowW(class.as_ptr(), null());
    if open_window != 0 {
        let wanted = units(wanted.trim());
        ShowWindow(open_window, 9);
        SetForegroundWindow(open_window);
        let data = [0u64, 2 * wanted.len() as u64, wanted.as_ptr() as u64];
        if wanted.is_empty() || SendMessageW(open_window, 0x4a, 0, &raw const data as i64) != 0 {
            return 0;
        }
    }
    let module = GetModuleHandleW(null());
    let icon = |side: i32| LoadImageW(module, 1 as *const u16, 1, side, side, 0);
    let new = Class { size: size_of::<Class>() as u32, style: 8, proc, class_extra: 0, window_extra: 0, instance: module, icon: icon(32),
        cursor: LoadCursorW(0, 32512 as *const u16), background: 0, menu: null(), name: class.as_ptr(), small_icon: icon(16) };
    RegisterClassExW(&new);
    let mut work = Rect::default();
    SystemParametersInfoW(0x30, 0, &mut work, 0);
    let (width, height) = (1120.min(work.width() - 24), 760.min(work.height() - 16));
    let (x, y) = (work.left + (work.width() - width) / 2, work.top + (work.height() - height) / 2);
    // WS_OVERLAPPEDWINDOW, WS_VISIBLE, WS_CLIPCHILDREN
    let window = CreateWindowExW(0, class.as_ptr(), name.as_ptr(), 0x12cf_0000, x, y, width, height, 0, 0, module, 0);
    if window == 0 {
        return 1;
    }
    open(window, wanted);
    let mut message = [0; 6];
    while GetMessageW(&mut message, 0, 0, 0) > 0 {
        if message[1] as u32 == 0x100 && message[0] != window && field_key(window, message[2]) {
            continue;
        }
        TranslateMessage(&message);
        DispatchMessageW(&message);
    }
    0
}
