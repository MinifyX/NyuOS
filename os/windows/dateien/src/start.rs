// SPDX-License-Identifier: GPL-2.0-or-later
//! Startseite: die Laufwerke mit ihrem freien Platz, darunter zuletzt Benutztes oder Favoriten. Alles darauf sind gewöhnliche Einträge,
//! deshalb gehen Auswählen, Tasten, Suchen und Ziehen wie in einem Ordner. Nur wo sie liegen, steht hier.
use crate::{art, disk, folder::{resolve, Entry, Extra, Pane}, menu::Line, shell, signs, store, tree, ui::{Font, Ui, LEFT}, view::{self, Grid}, *};
use art::Kind;
use grafik::theme::*;
use nt::space::{room, Room};

const RECENT_KEY: &str = r"Software\NyuOS\Startmenü";
const RECENT: &str = "Dateien";
/// Steht hier eine 0, merkt sich NyuOS nichts zuletzt Benutztes. Daran halten sich auch `shell32` und das Startmenü.
const KEEPS_RECENT: &str = "Zuletzt benutzt";
pub const FAVORITES: &str = r"Software\NyuOS\Dateien\Favoriten";
/// Steht hier eine 1, zeigt die Seite zuerst die Favoriten.
pub const SHOWS_FAVORITES: &str = "Favoriten zeigen";
/// So oft liest die Seite neu, solange sie vorn ist. Freien Platz meldet niemand von selbst.
pub const EVERY: u64 = 5000;

const CLEAN: &str = "Aufräumen";
const EDGE: i32 = 24;
const CARD: i32 = 86;
const GAP: i32 = 12;
const HEAD: i32 = 32;
const ROW: i32 = 34;
/// Wird es knapp
const TIGHT: u32 = 0xe58a2b;
/// Schmaler stehen die Karten untereinander.
const TWO: i32 = 560;

/// Was die Seite zeigt. Läuft in einem eigenen Thread.
pub fn list(favorites: bool) -> Vec<Entry> {
    let drives = disk::drives().into_iter().filter_map(|path| {
        // Schweigt ein Server, steht sein Laufwerk trotzdem da, nur ohne Zahlen.
        let (all, free) = if disk::is_near(&path) { disk::space(&path) } else { None }.or_else(|| disk::is_far(&path).then_some((0, 0)))?; // `None`: etwa ein leeres CD-Laufwerk
        Some(Entry { name: units(&disk::title(&path)), path, from: None, folder: true, hidden: false, size: 0, time: 0, more: [0; 3], attributes: 0, kind: Kind::Folder, selected: false, labels: Vec::new(), link: None,
            extra: Extra::Drive { all, free } })
    });
    let mut all: Vec<Entry> = drives.collect();
    let homes = homes();
    let files = if favorites { tree::saved(FAVORITES).unwrap_or_default().into_iter().map(|path| (None, path)).collect() } else { recent() };
    for (used, path) in files {
        // Nur ansehen darf kein anderer Rechner auslösen.
        if disk::is_near(&path) {
            all.extend(entry(path, used, &homes));
        }
    }
    all
}
/// Ein Eintrag für eine Datei, egal wo sie liegt. `None`: Es gibt sie nicht.
fn entry(path: Path, used: Option<u64>, homes: &[(Path, String)]) -> Option<Entry> {
    let found = ordner::work::Disk::info(&mut disk::Real, &path).ok()?;
    let name = name(&path).to_vec();
    let origin = origin(&parent(&path).unwrap_or_default(), homes);
    let mut entry = Entry { kind: Kind::of(&name, found.folder), name, path, from: None, folder: found.folder, hidden: false, size: found.size, time: used.unwrap_or(found.written), more: [0; 3],
        attributes: 0, selected: false, labels: Vec::new(), link: None, extra: Extra::Listed(origin) };
    if !entry.folder && ordner::link::is_link(&entry.name) {
        resolve(&mut entry);
    }
    Some(entry)
}
/// Alles, was zu dieser Suche nach Tags passt. Läuft in einem eigenen Thread.
pub fn tagged(query: &str) -> Result<Vec<Entry>, u32> {
    let (Some(query), Some(tags)) = (ordner::tags::Query::read(query), labels::read()) else { return Ok(Vec::new()) };
    let homes = homes();
    let mut all: Vec<Entry> = Vec::new();
    // Schweigt ein Server einmal, wird er für den Rest nicht noch einmal gefragt.
    let mut silent: Vec<Path> = Vec::new();
    for path in tags.matching(&query) {
        let root = path[..path.len().min(3)].to_vec();
        if silent.contains(&root) {
            continue;
        }
        if disk::answers(&path) { all.extend(entry(path, None, &homes)) } else { silent.push(root) }
    }
    Ok(all)
}
/// Wann was zuletzt geöffnet wurde, das Neueste zuerst. `shell32` schreibt es auf, je Zeile Zeit und Pfad.
fn recent() -> Vec<(Option<u64>, Path)> {
    store::lines(RECENT_KEY, RECENT).iter().filter_map(|line| line.split_once('|')).map(|(time, path)| (time.parse().ok(), units(path))).collect()
}
/// Ab Werk an
pub fn keeps_recent() -> bool {
    store::number(RECENT_KEY, KEEPS_RECENT) != Some(0)
}
/// Beim Ausschalten ist auch weg, was schon in der Liste stand.
pub fn keep_recent(on: bool) -> bool {
    if on {
        store::remove(RECENT_KEY, KEEPS_RECENT);
        return keeps_recent();
    }
    // Erst der Schalter, sonst schriebe `shell32` dazwischen wieder etwas hinein.
    store::set_number(RECENT_KEY, KEEPS_RECENT, 0) && (store::lines(RECENT_KEY, RECENT).is_empty() || store::set_lines(RECENT_KEY, RECENT, &[]))
}
/// Ordner mit einem Namen, den jeder kennt, und die Laufwerke
fn homes() -> Vec<(Path, String)> {
    let own = [shell::special(0x10), shell::downloads(), shell::special(5), shell::special(0x27), shell::special(0xd), shell::special(0xe), shell::special(0x28)];
    let own = own.into_iter().flatten().map(|path| (text(name(&path)), path)).map(|(name, path)| (path, name));
    own.chain(disk::drives().into_iter().map(|path| (path.clone(), disk::title(&path)))).collect()
}
pub fn is_favorite(path: &[u16]) -> bool {
    tree::saved(FAVORITES).is_some_and(|all| all.iter().any(|one| same(one, path)))
}
/// Nimmt alle dazu, oder alle weg, wenn schon alle dabei sind.
pub fn favor(paths: &[Path]) -> bool {
    let mut all = tree::saved(FAVORITES).unwrap_or_default();
    let has = |all: &[Path], path: &Path| all.iter().any(|one| same(one, path));
    if paths.iter().all(|path| has(&all, path)) {
        all.retain(|one| !has(paths, one));
    } else {
        for path in paths {
            if !has(&all, path) {
                all.push(path.clone());
            }
        }
    }
    tree::save(FAVORITES, &all)
}
/// Ein Favorit bleibt einer, wenn er oder ein Ordner darüber anders heißt oder woanders liegt.
pub fn moved(from: &[u16], to: &[u16]) {
    let Some(mut all) = tree::saved(FAVORITES).filter(|all| all.iter().any(|one| inside(from, one))) else { return };
    all.iter_mut().for_each(|one| *one = relocated(one, from, to));
    tree::save(FAVORITES, &all);
}
/// Nimmt es aus „Zuletzt benutzt“, die Datei bleibt.
pub fn forget(paths: &[Path]) -> bool {
    let mut all = store::lines(RECENT_KEY, RECENT);
    all.retain(|line| line.split_once('|').is_none_or(|(_, old)| !paths.iter().any(|path| same(path, &units(old)))));
    store::set_lines(RECENT_KEY, RECENT, &all)
}

/// Wo auf der Seite was liegt, gerechnet ab der Ecke des Inhalts
pub struct Page {
    pub cells: Vec<Rect>,
    /// So viele davon sind Karten.
    pub cards: usize,
    /// Wo die Auswahl zwischen zuletzt Benutztem und Favoriten anfängt
    pub choice: i32,
    pub height: i32,
}
impl Page {
    pub fn new(pane: &Pane, width: i32) -> Self {
        let room = (width - 2 * EDGE).max(80);
        let columns = if room >= TWO { 2 } else { 1 };
        let card = (room - (columns - 1) * GAP) / columns;
        let cards = (0..pane.shown.len()).take_while(|&at| pane.at(at).is_some_and(Entry::is_drive)).count();
        let top = 16 + HEAD + 8;
        let mut cells: Vec<Rect> = (0..cards as i32).map(|at| Rect::sized(EDGE + at % columns * (card + GAP), top + at / columns * (CARD + GAP), card, CARD)).collect();
        let choice = cells.last().map_or(16, |last| last.bottom + 16);
        let rows = choice + HEAD + 2 + 8;
        cells.extend((0..(pane.shown.len() - cards) as i32).map(|at| Rect::sized(EDGE, rows + at * ROW, room, ROW)));
        let height = cells.last().map_or(0, |last| last.bottom).max(rows + 2 * ROW) + 20;
        Page { cells, cards, choice, height }
    }
}

impl App {
    pub fn draw_start(&self, ui: &mut Ui, index: usize, grid: &Grid, page: &Page, active: bool) {
        let pane = &self.tab().panes[index];
        let (left, right, top) = (grid.body.left + EDGE, grid.body.right - EDGE, grid.body.top - pane.scroll);
        if page.cards > 0 {
            ui.write(Font::Section, Rect::new(left, top + 16, right, top + 16 + HEAD), INK, "Dieser PC", LEFT);
        }
        if pane.recent {
            let choices = [("Zuletzt benutzt", Action::List(index, false), !pane.favorites), ("Favoriten", Action::List(index, true), pane.favorites)];
            let wide = ui.segments_width(&choices.map(|one| one.0));
            ui.segments(left + wide, top + page.choice, &choices);
        } else {
            ui.write(Font::Section, Rect::new(left, top + page.choice, right, top + page.choice + HEAD), INK, "Favoriten", LEFT);
        }
        for at in grid.visible(pane.scroll) {
            let (Some(entry), area) = (pane.at(at), grid.cell(at).moved(0, -pane.scroll)) else { continue };
            if let Extra::Drive { all, free } = entry.extra { self.draw_card(ui, index, at, entry, area, active, (all, free)) } else { self.draw_file(ui, index, at, entry, area, active) }
        }
        if page.cards == page.cells.len() {
            let text = match (pane.filter.is_empty(), pane.shows_favorites()) {
                (false, _) if page.cards > 0 => return,
                (false, _) => format!("Nichts gefunden zu „{}“.", pane.filter),
                (true, true) => "Noch keine Favoriten. Rechtsklick auf eine Datei, dann „Zu Favoriten“.".into(),
                (true, false) => "Hier steht, was du zuletzt geöffnet hast.".into(),
            };
            ui.text(Rect::sized(left + 8, top + page.choice + HEAD + 10, right - left - 8, ROW), MUTED, &text);
        }
    }
    fn draw_card(&self, ui: &mut Ui, index: usize, at: usize, entry: &Entry, area: Rect, active: bool, (all, free): (u64, u64)) {
        let action = Action::Row(index, at);
        let state = room(free, all);
        let clean = Action::Clean(entry.path.first().copied().unwrap_or(0));
        // Auf einer engen Karte zählt der Name mehr. Aufräumen steht auch im Menü.
        let wide = ui.button_width(CLEAN);
        let button = (state == Room::Full && area.width() >= 320).then(|| Rect::sized(area.right - 14 - wide, area.top + (CARD - 32) / 2, wide, 32));
        if let Some(button) = button {
            ui.item(button, clean); // Was zuerst kommt, gilt.
        }
        ui.item(area, action);
        let drop = self.drops(action);
        let back = match (entry.selected || drop, active) {
            (true, true) => SELECTED,
            (true, false) => ELEVATED,
            _ if ui.hot(action) => CANVAS,
            _ => SURFACE,
        };
        let line = if drop || self.keys && active && self.tab().panes[index].cursor == at { CONTROL } else { BORDER };
        ui.round(&area, WINDOW_RADIUS, back, line);
        signs::card(ui, entry.path.first() == Some(&67), area.left + 14, area.top + (CARD - 48) / 2, back);
        let (left, right) = (area.left + 76, button.map_or(area.right, |button| button.left) - 16);
        ui.write(Font::Section, Rect::new(left, area.top + 14, right, area.top + 34), INK, &text(&entry.name), LEFT);
        let blue = ui::tint().map_or(Kind::Folder.color(), grafik::readable);
        ui.bar(&Rect::new(left, area.top + 39, right, area.top + 47), all - free.min(all), all.max(1), match state { Room::Enough => blue, Room::Tight => TIGHT, Room::Full => DANGER });
        let line = Rect::new(left, area.top + 51, right, area.top + 71);
        let unknown = all == 0;
        let (free, all) = (ordner::names::size(free), ordner::names::size(all));
        // Neben dem Knopf ist für beide Zahlen kein Platz.
        let (ink, sign, words) = match state {
            Room::Enough if unknown => (MUTED, MUTED, "Im Netz".into()),
            Room::Enough => (MUTED, MUTED, format!("{free} frei von {all}")),
            Room::Tight => (INK, TIGHT, format!("Wird knapp, {free} frei von {all}")),
            Room::Full if button.is_some() => (DANGER, DANGER, format!("Fast voll, {free} frei")),
            Room::Full => (DANGER, DANGER, format!("Fast voll, {free} frei von {all}")),
        };
        if state != Room::Enough {
            ui.picture(Rect::sized(left, line.top + 2, 16, 16), back, |canvas| art::lines(canvas, signs::WARN, 0, 0, 16, ui::washed(sign)));
        }
        ui.text(Rect { left: if state == Room::Enough { left } else { left + 22 }, ..line }, ink, &words);
        if let Some(button) = button {
            ui.button(button, clean, CLEAN, INK);
        }
    }
    fn draw_file(&self, ui: &mut Ui, index: usize, at: usize, entry: &Entry, area: Rect, active: bool) {
        let back = self.draw_back(ui, index, at, entry, Rect { top: area.top + 1, bottom: area.bottom - 1, ..area }, active);
        self.draw_icon(ui, entry, back, area.left + 9, area.top + 7, 20);
        let time = area.right - 118;
        // Wird es eng, zählt der Name mehr als der Ort.
        let place = (area.width() >= 440).then_some(time - area.width() * 3 / 10);
        ui.text(Rect { left: area.left + 40, right: place.unwrap_or(time) - 10, ..area }, INK, &entry.title());
        if let (Some(left), Extra::Listed(origin)) = (place, &entry.extra) {
            ui.text(Rect { left, right: time - 10, ..area }, MUTED, origin);
        }
        ui.write(Font::Normal, Rect { left: time, right: area.right - 10, ..area }, MUTED, &view::lately(entry.time), LEFT | 2);
    }
    /// Was auf dieser Seite geht. Gelöscht, umbenannt und angelegt wird im Ordner selbst.
    pub fn can_here(&self, action: Action) -> bool {
        let pane = self.pane();
        let (any, one, drives) = (pane.selected().next().is_some(), pane.only(), pane.selected().any(Entry::is_drive));
        match action {
            Action::Open | Action::CopyPath => any,
            Action::OpenWith => one.is_some_and(|entry| !entry.folder && entry.link.is_none()),
            Action::OpenTab | Action::Console => one.is_some_and(|entry| entry.folder),
            Action::PasteInto => one.is_some_and(|entry| entry.folder) && shell::can_paste(),
            Action::RunAsAdmin => one.is_some_and(|entry| entry.kind == Kind::Program),
            Action::Rename => one.is_some_and(Entry::is_drive),
            Action::Properties => any && (one.is_some() || !drives),
            Action::Copy | Action::Favor => any && !drives,
            Action::Clean(_) => any && drives,
            Action::Forget => any && !drives && !pane.shows_favorites(),
            Action::Reveal => one.is_some() && !drives,
            Action::Across(false) => any && !drives && self.tab().panes.len() > 1 && self.tab().panes[1 - self.tab().active].place.folder().is_some(),
            Action::Undo => !self.undo.is_empty(),
            Action::Across(true) | Action::Cut | Action::Paste | Action::Zip | Action::Extract | Action::Link | Action::Resize | Action::Delete | Action::Destroy | Action::Restore | Action::NewFolder
                | Action::NewFile | Action::Fresh(_) | Action::Look | Action::As(_) | Action::Sort(_) | Action::GroupBy(_) | Action::Show(_) | Action::MoreColumns | Action::Everywhere => false,
            _ => true,
        }
    }
}
/// Rechtsklick auf der Seite
pub fn context(app: &App, with: Option<Line>, send: Line, extra: Vec<Line>) -> Vec<Line> {
    let pane = app.pane();
    let line = |action: Action| Line::new(app, action);
    let Some(first) = pane.selected().next() else {
        return vec![Line::on(Action::Recent, "Zuletzt benutzt zeigen", "", start::keeps_recent()), Line::GAP, line(Action::Refresh)];
    };
    if pane.selected().any(Entry::is_drive) {
        let mut all = vec![line(Action::Open).sign(art::DRIVE), line(Action::OpenTab), line(Action::Console), Line::GAP];
        if app.can(Action::PasteInto) {
            all.push(Line::on(Action::PasteInto, "Einfügen", "", false).sign(art::LOAD));
        }
        if let Some(&letter) = pane.only().and_then(|entry| entry.path.first()) {
            all.push(Line::on(Action::Clean(letter), CLEAN, "", false).sign(art::BIN));
        }
        all.extend([line(Action::Rename).sign(art::PEN), Line::GAP, line(Action::CopyPath), line(Action::Properties).sign(art::LIST)]);
        return all;
    }
    let mut all = vec![line(Action::Open).sign(art::PAGE)];
    if first.folder {
        all.push(line(Action::OpenTab));
    }
    all.extend(with);
    all.extend([line(Action::Reveal), Line::GAP, line(Action::Copy), line(Action::CopyPath), send, Line::GAP, favorite(app)]);
    if app.can(Action::Forget) {
        all.push(line(Action::Forget));
    }
    if app.can(Action::AddLabel) {
        all.push(line(Action::AddLabel).sign(labels::SIGN));
    }
    all.push(Line::GAP);
    if !extra.is_empty() {
        all.push(Line::more("Mehr", extra));
    }
    all.push(line(Action::Properties).sign(art::LIST));
    all
}
/// Zeile im Menü, die alles Ausgewählte zu den Favoriten nimmt oder wieder heraus
pub fn favorite(app: &App) -> Line {
    let on = app.pane().selected().all(|entry| is_favorite(&entry.path));
    Line::on(Action::Favor, if on { "Aus Favoriten entfernen" } else { "Zu Favoriten" }, "", false)
}
