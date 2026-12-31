// SPDX-License-Identifier: GPL-2.0-or-later
//! Tags in „Dateien“: laden, speichern, vergeben und mitnehmen, wenn eine Datei umzieht. Was ein Tag ist, steht in `ordner::tags`.
//! Die Liste liegt beim Benutzer. Mehrere Fenster teilen sie sich, deshalb liest jede Änderung sie vorher neu.
use crate::{archive, disk, folder::{Entry, Pane, Place}, menu::Line, shell, store, tree, ui::{self, Font, Ui}, *};
use grafik::{mix, theme::*, Canvas};
use ordner::{tags::{searched, Query, Tag, Tags}, work::{Disk, Outcome, Thrown}};

/// Steht hier eine 0, fehlen die Tags in der Seitenleiste.
const SHOWN: &str = "Tags";
/// Und hier eine 1, wenn sie dort aufgeklappt sind
const OPEN: &str = "TagsOffen";
/// Farbe des Eintrags „Tags“ in der Seitenleiste
pub const COLOR: u32 = 0xc9682b;
/// Mehr stehen nicht in der Reihe unten im Rechtsklick.
pub const ROW: usize = 9;
/// Mehr liest es nie, das wären weit über hunderttausend Dateien.
const MOST: u64 = 32 << 20;
pub const SIGN: art::Lines = &[&[(28, 32), (76, 28), (134, 86), (86, 134), (28, 76), (28, 32)], &[(56, 56), (58, 58)]];
const PLUS: art::Lines = &[&[(80, 40), (80, 120)], &[(40, 80), (120, 80)]];

/// Wofür das Feld mit den Vorschlägen gerade offen ist
#[derive(Clone, PartialEq, Debug, Default)]
pub enum Ask {
    /// Befehl suchen
    #[default]
    Command,
    /// Die Auswahl bekommt oder verliert den Tag.
    Give,
    /// Nur anlegen
    New,
    /// So hieß er bisher.
    Rename(String),
}
/// Befehle für den Tag, auf den rechts geklickt wurde
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mark {
    Open,
    Tab,
    Rename,
    /// Stelle in `ordner::tags::COLORS`
    Color(usize),
    Delete,
}
/// Zeile unter dem Feld
pub struct Choice {
    pub name: String,
    /// `None`: Den gibt es noch nicht.
    pub color: Option<u32>,
    /// Alles Ausgewählte hat ihn schon.
    pub on: bool,
}

fn file() -> Option<Path> {
    shell::special(0x1c).map(|home| join(&home, &units(r"NyuOS\Tags.txt")))
}
/// Größe und Zeit der Liste, damit niemand sie ohne Grund neu liest
fn state() -> (u64, u64) {
    file().and_then(|path| disk::Real.info(&path).ok()).map_or((0, 0), |info| (info.size, info.written))
}
/// `None`: Da liegt etwas, das keine solche Liste ist. Dann bleibt es, wie es ist.
pub fn read() -> Option<Tags> {
    let path = file()?;
    let Ok(info) = disk::Real.info(&path) else { return Some(Tags::default()) };
    let data = disk::load(&path, info.size.min(MOST) as usize).filter(|data| data.len() as u64 == info.size)?;
    Tags::read(&String::from_utf8(data).ok()?)
}
/// Erst daneben, dann an ihren Platz. So ist sie nie halb geschrieben.
fn write(tags: &Tags) -> Result<(), u32> {
    let path = file().ok_or(3u32)?;
    let folder = parent(&path).ok_or(3u32)?;
    if disk::Real.info(&folder).is_err() {
        disk::Real.make_folder(&folder)?;
    }
    let new = [&path[..], &units(".neu")].concat();
    unsafe { DeleteFileW(papierkorb::ended(&new).as_ptr()) };
    archive::save(&new, tags.write().as_bytes())?;
    // MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH
    if unsafe { MoveFileExW(papierkorb::ended(&new).as_ptr(), papierkorb::ended(&path).as_ptr(), 9) } != 0 { Ok(()) } else { Err(client::last_error().max(1)) }
}
/// Liest die Liste neu, wenn ein anderes Fenster sie geändert hat.
pub unsafe fn fresh(window: u64) {
    let now = state();
    let Some(app) = app(window).filter(|app| app.tags_state != Some(now)) else { return };
    app.tags_state = Some(now);
    if let Some(tags) = read() {
        app.tags = tags;
    }
    spread(window);
}
/// Zeigt den neuen Stand überall.
unsafe fn spread(window: u64) {
    let Some(app) = app(window) else { return };
    app.tree.tags = if store::number(KEY, SHOWN) == Some(0) { None } else { Some(app.tags.all.iter().map(|tag| (tag.clone(), app.tags.count(&tag.name))).collect()) };
    app.tree.tags_open = store::number(KEY, OPEN) == Some(1);
    let (tags, hidden) = (&app.tags, app.hidden);
    for pane in app.tabs.iter_mut().flat_map(|tab| &mut tab.panes) {
        pane.label(tags);
        pane.arrange(hidden);
        if matches!(pane.place, Place::Tagged(_)) {
            pane.load(window);
        }
    }
    if app.desk.is_none() {
        tree::show(app);
    }
}
/// Ändert die Liste und schreibt sie. Sagt selbst, wenn das nicht geht.
unsafe fn change(window: u64, work: impl FnOnce(&mut Tags)) -> bool {
    let Some(old) = read() else {
        act::tell(window, "Die Liste mit den Tags ist beschädigt. Sie liegt unter „AppData\\Local\\NyuOS\\Tags.txt“ und bleibt unverändert.");
        return false;
    };
    let mut new = old.clone();
    work(&mut new);
    if new != old {
        if let Err(error) = write(&new) {
            act::tell(window, &format!("Die Tags ließen sich nicht speichern: {}.", disk::reason(error)));
            return false;
        }
    }
    if let Some(app) = app(window) {
        (app.tags, app.tags_state) = (new, Some(state()));
    }
    spread(window);
    true
}
/// Nach jedem Auftrag: Tags gehen mit, wenn „Dateien“ etwas umbenennt, verschiebt, kopiert oder löscht.
pub unsafe fn keep(window: u64, task: &Task, outcome: &Outcome) {
    // Wer keine Tags hat, soll davon nichts merken, auch keine Meldung.
    if read().is_none_or(|tags| tags.is_unused()) {
        return;
    }
    let failed = |path: &Path| outcome.failed.iter().any(|one| same(&one.0, path));
    let gone = |path: &Path| disk::Real.info(path).is_err();
    // Was am Ziel liegt, steht in derselben Reihenfolge da wie das, was gemeint war.
    let pairs = |from: &[Path], to: &Path| -> Vec<(Path, Path)> {
        if from.len() == outcome.made.len() {
            return from.iter().cloned().zip(outcome.made.iter().cloned()).collect();
        }
        from.iter().map(|path| (path.clone(), join(to, name(path)))).filter(|pair| outcome.made.contains(&pair.1)).collect()
    };
    change(window, |tags| {
        let mut moved = |from: &Path, to: &Path| tags.moved(&text(from), &text(to));
        for step in &outcome.steps {
            match step {
                Step::Moved { from, to } => moved(from, to),
                Step::Thrown(Thrown { now, from }) => moved(from, now),
                _ => {}
            }
        }
        match task {
            Task::Move { from, to } => pairs(from, to).iter().filter(|pair| gone(&pair.0)).for_each(|pair| moved(&pair.0, &pair.1)),
            Task::Copy { from, to } => pairs(from, to).iter().filter(|pair| pair.0 != pair.1).for_each(|pair| tags.copied(&text(&pair.0), &text(&pair.1))),
            Task::Delete(all) => all.iter().filter(|path| gone(path)).for_each(|path| tags.gone(&text(path))),
            Task::Restore(all) => for (at, one) in all.iter().enumerate().filter(|one| !failed(&one.1.from) && gone(&one.1.now)) {
                moved(&one.now, if all.len() == outcome.made.len() { &outcome.made[at] } else { &one.from });
            },
            Task::Undo(steps) => for step in steps.iter().rev() {
                match step {
                    Step::Moved { from, to } if !failed(from) && gone(to) => tags.moved(&text(to), &text(from)),
                    Step::Thrown(Thrown { now, from }) if !failed(from) && gone(now) => tags.moved(&text(now), &text(from)),
                    Step::Copied { to, .. } if gone(to) => tags.gone(&text(to)),
                    Step::MadeFolder(path) if gone(path) => tags.gone(&text(path)),
                    _ => {}
                }
            },
            _ => {}
        }
    });
}
/// Aus dem Papierkorb ist etwas für immer verschwunden.
pub unsafe fn emptied(window: u64, paths: &[Path]) {
    if read().is_some_and(|tags| !tags.is_unused()) {
        change(window, |tags| paths.iter().filter(|path| disk::Real.info(path).is_err()).for_each(|path| tags.gone(&text(path))));
    }
}
/// Dateien liegen über einem Tag: Sie bekommen ihn.
pub unsafe fn give(window: u64, paths: &[Path], query: &str) {
    let Some(query) = Query::read(query) else { return };
    change(window, |tags| for name in &query.with {
        if let Some(name) = tags.position(name).map(|at| tags.all[at].name.clone()) {
            paths.iter().for_each(|path| tags.give(&text(path), &name));
        }
    });
}

impl App {
    /// Kann, was gerade ausgewählt ist, Tags tragen?
    pub fn can_label(&self) -> bool {
        let pane = self.pane();
        !matches!(pane.place, Place::Bin | Place::Network) && !pane.place.is_server() && pane.selected().next().is_some() && !pane.selected().any(|entry| entry.is_drive() || entry.is_net() || entry.is_bin())
    }
    fn labelled(&self) -> Vec<String> {
        self.pane().paths().iter().map(|path| text(path)).collect()
    }
    /// Haben alle Ausgewählten diesen Tag?
    pub fn has_label(&self, name: &str) -> bool {
        self.pane().selected().all(|entry| entry.labels.iter().any(|tag| tag.name == name))
    }
    /// Was unter dem Feld steht
    pub fn choices(&self) -> Vec<Choice> {
        let typed = ordner::tags::cleaned(&self.query);
        let mut all: Vec<Choice> = match &self.asks {
            Ask::Give => self.tags.suggested(&self.query).into_iter().map(|tag| Choice { name: tag.name.clone(), color: Some(tag.color), on: self.has_label(&tag.name) }).collect(),
            Ask::New => self.tags.suggested(&self.query).into_iter().filter(|_| typed.is_some()).map(|tag| Choice { name: tag.name.clone(), color: Some(tag.color), on: true }).collect(),
            _ => Vec::new(),
        };
        all.truncate(8);
        if let Some(name) = typed.filter(|name| matches!(self.asks, Ask::Rename(_)) || self.tags.position(name).is_none()) {
            // Der neue steht vorn, wenn man ihn anlegen wollte, sonst erst nach dem, was es schon gibt.
            all.insert(if self.asks == Ask::Give { all.len() } else { 0 }, Choice { name, color: None, on: false });
        }
        all
    }
    /// Zeilen unter dem Feld, für die Pfeiltasten
    pub fn offered(&self) -> usize {
        if self.asks == Ask::Command { self.found().len() } else { self.choices().len() }
    }
}
/// Öffnet das Feld mit den Vorschlägen.
pub unsafe fn ask(window: u64, asks: Ask) {
    let Some(app) = app(window) else { return };
    let (hint, old) = match &asks {
        Ask::Command => ("Befehl suchen", String::new()),
        Ask::Give => ("Tag hinzufügen", String::new()),
        Ask::New => ("Name des neuen Tags", String::new()),
        Ask::Rename(old) => ("Neuer Name", old.clone()),
    };
    (app.commands, app.chosen, app.query, app.asks) = (true, 0, old.clone(), asks);
    let field = app.fields[COMMAND];
    SendMessageW(field, 0x1501, 1, wide(hint).as_ptr() as i64);
    SetWindowTextW(field, wide(&old).as_ptr());
    update(window);
    SetFocus(field);
    SendMessageW(field, 0xb1, 0, -1);
}
/// Eine Zeile darunter ist gewählt.
pub unsafe fn chosen(window: u64, at: usize) {
    let Some(app) = app(window) else { return };
    let (asks, choice, paths) = (app.asks.clone(), app.choices().into_iter().nth(at), app.labelled());
    let Some(Choice { name, .. }) = choice else { return };
    match asks {
        Ask::Command => {}
        Ask::Give => drop(change(window, |tags| tags.switch(&paths, &name))),
        // Den gibt es schon, dann eben dorthin.
        Ask::New if app.tags.position(&name).is_some() => act::go(window, Place::Tagged(searched(&name))),
        Ask::New => drop(change(window, |tags| drop(tags.add(&name)))),
        Ask::Rename(old) => {
            let other = app.tags.position(&name).filter(|&at| Some(at) != app.tags.position(&old)).map(|at| app.tags.all[at].name.clone());
            if other.as_ref().is_some_and(|other| !act::sure(window, &format!("„{other}“ gibt es schon. Beide zu einem Tag machen?"))) {
                return;
            }
            if change(window, |tags| tags.rename(&old, &name)) {
                renamed(window, &searched(&old), Some(&searched(&other.unwrap_or(name))));
            }
        }
    }
}
/// Offene Seiten eines Tags gehen mit, wenn er anders heißt. Gibt es ihn nicht mehr, führen sie zur Startseite.
unsafe fn renamed(window: u64, old: &str, new: Option<&str>) {
    let Some(app) = app(window) else { return };
    let place = new.map_or(Place::Start, |new| Place::Tagged(new.into()));
    for pane in app.tabs.iter_mut().flat_map(|tab| &mut tab.panes) {
        let is_old = |place: &Place| matches!(place, Place::Tagged(query) if query == old);
        pane.back.iter_mut().chain(&mut pane.forward).filter(|one| is_old(&one.0)).for_each(|one| one.0 = place.clone());
        if is_old(&pane.place) {
            pane.place = place.clone();
            pane.load(window);
        }
    }
    tree::show(app);
}
/// Reihe unten im Rechtsklick, in `all` an dieser Stelle
pub unsafe fn toggle(window: u64, at: usize) {
    let Some(app) = app(window) else { return };
    let Some(name) = app.tags.all.get(at).map(|tag| tag.name.clone()) else { return };
    let paths = app.labelled();
    if !paths.is_empty() {
        change(window, |tags| tags.switch(&paths, &name));
    }
}
pub unsafe fn show(window: u64) {
    store::set_number(KEY, SHOWN, u32::from(!shown()));
    spread(window);
}
pub fn shown() -> bool {
    store::number(KEY, SHOWN) != Some(0)
}
/// Klappt die Tags in der Seitenleiste auf oder zu und merkt sich das.
pub fn fold(app: &mut App) {
    app.tree.tags_open = !app.tree.tags_open;
    store::set_number(KEY, OPEN, u32::from(app.tree.tags_open));
    tree::show(app);
}
/// Rechtsklick auf den Eintrag „Tags“
pub fn heading(app: &App) -> Vec<Line> {
    let tags = app.side.iter().position(tree::Side::is_tags).unwrap_or(0);
    vec![Line::on(Action::Twist(tags), if app.tree.tags_open { "Zuklappen" } else { "Aufklappen" }, "", false), Line::on(Action::NewLabel, "Neuer Tag …", "", false), Line::GAP, Line::on(Action::LabelSide, "Tags ausblenden", "", false)]
}
/// Rechtsklick auf einen Tag in der Seitenleiste
pub fn context(app: &App) -> Vec<Line> {
    let on = |mark: Mark, name: &str| Line::on(Action::Mark(mark), name, "", false);
    let now = app.tags.position(&app.tree.tag).map(|at| app.tags.all[at].color);
    const NAMES: [&str; 9] = ["Orange", "Blau", "Violett", "Türkis", "Grün", "Rot", "Grau", "Rost", "Braun"];
    let colors = ordner::tags::COLORS.iter().zip(NAMES).enumerate().map(|(at, (&color, name))| on(Mark::Color(at), name).swatch(color, now == Some(color))).collect();
    vec![on(Mark::Open, "Öffnen"), on(Mark::Tab, "In neuem Tab öffnen"), Line::GAP, on(Mark::Rename, "Umbenennen …").sign(art::PEN), Line::more("Farbe", colors), on(Mark::Delete, "Löschen …").sign(art::BIN), Line::GAP,
        Line::on(Action::LabelSide, "Tags ausblenden", "", false)]
}
pub unsafe fn run(window: u64, mark: Mark) {
    let Some(app) = app(window) else { return };
    let name = app.tree.tag.clone();
    match mark {
        Mark::Open => act::go(window, Place::Tagged(searched(&name))),
        Mark::Tab => act::new_tab(window, Place::Tagged(searched(&name))),
        Mark::Rename => ask(window, Ask::Rename(name)),
        Mark::Color(at) => drop(change(window, |tags| if let Some(at_tag) = tags.position(&name) {
            tags.all[at_tag].color = ordner::tags::COLORS[at.min(8)];
        })),
        Mark::Delete => {
            let count = app.tags.count(&name);
            let about = if count > 0 { format!(" {} bleiben, wo sie sind, und verlieren nur diesen Tag.", view::count(count, "Datei oder Ordner", "Dateien und Ordner")) } else { String::new() };
            if (count == 0 || act::sure(window, &format!("Den Tag „{name}“ löschen?{about}"))) && change(window, |tags| tags.delete(&name)) {
                renamed(window, &searched(&name), None);
            }
        }
    }
}
/// Die Reihe mit den Farben unten im Rechtsklick
pub fn row(app: &App) -> Vec<Line> {
    app.tags.all.iter().take(ROW).enumerate().map(|(at, tag)| Line::on(Action::Label(at), &tag.name, "", false).swatch(tag.color, app.has_label(&tag.name))).collect()
}

// ---- Zeichnen ----

/// Farbiges Feld mit runden Ecken, auf Wunsch mit Haken
pub fn swatch(canvas: &mut Canvas, x: i32, y: i32, side: i32, color: u32, on: bool) {
    canvas.rounded(&Rect::sized(x, y, side, side), side * 3 / 10, color);
    if on {
        let at = |px: i32, py: i32| ((x * 256) + px * side * 256 / 100, (y * 256) + py * side * 256 / 100);
        for pair in [[at(30, 52), at(44, 66)], [at(44, 66), at(71, 37)]] {
            grafik::stroke(canvas, &pair, (side * 256 / 28).max(190), 0xffffff, false);
        }
    }
}
const HEIGHT: i32 = 22;
/// Breite eines Schilds
fn width(ui: &Ui, name: &str, cross: bool) -> i32 {
    8 + 9 + 6 + ui.measure(Font::Normal, name) + 9 + if cross { 17 } else { 0 }
}
/// Ein Schild mit Punkt und Namen. Zurück kommt sein rechter Rand.
fn chip(ui: &Ui, x: i32, y: i32, most: i32, tag: &Tag, back: u32, cross: Option<bool>) -> i32 {
    let area = Rect::sized(x, y, width(ui, &tag.name, cross.is_some()).min(most), HEIGHT);
    let ground = mix(ui::washed(back), tag.color, 42);
    ui.picture(area, back, |canvas| {
        canvas.rounded(&Rect::sized(0, 0, area.width(), area.height()), 7, ground);
        canvas.rounded(&Rect::sized(8, 7, 9, 9), 3, tag.color);
        if let Some(hot) = cross {
            art::lines(canvas, art::CROSS, area.width() - 20, 4, 14, if hot { ui::washed(INK) } else { mix(ground, ui::washed(INK), 170) });
        }
    });
    let right = area.right - if cross.is_some() { 21 } else { 7 };
    ui.text(Rect { left: x + 23, right, top: y - 1, bottom: area.bottom }, mix(tag.color, ui::washed(INK), 165), &tag.name);
    area.right
}
/// Alle Schilder in einer Zeile. Was nicht mehr hinpasst, steht als Zahl da.
pub fn line(ui: &Ui, tags: &[Tag], place: Rect, back: u32) {
    if !ui.draws(&place) {
        return;
    }
    let (mut x, y) = (place.left, place.top + (place.height() - HEIGHT) / 2);
    for (at, tag) in tags.iter().enumerate() {
        let left = tags.len() - at;
        let room = place.right - x - if left > 1 { 26 } else { 0 };
        if at > 0 && width(ui, &tag.name, false) > room {
            ui.text(Rect { left: x + 2, right: place.right, ..place }, MUTED, &format!("+{left}"));
            return;
        }
        x = chip(ui, x, y, room, tag, back, None) + 5;
    }
}
/// Abschnitt „Tags“ in der Vorschau rechts
pub fn card(app: &App, ui: &mut Ui, left: i32, mut y: i32, wide: i32) {
    ui.text(Rect::sized(left, y, wide, 24), MUTED, "Tags");
    y += 28;
    let Some(first) = app.pane().selected().next() else { return };
    let mut x = left;
    for tag in first.labels.iter().filter(|tag| app.has_label(&tag.name)) {
        let Some(at) = app.tags.position(&tag.name) else { continue };
        let need = width(ui, &tag.name, true).min(wide);
        if x > left && x + need > left + wide {
            (x, y) = (left, y + HEIGHT + 6);
        }
        let action = Action::Label(at);
        let right = chip(ui, x, y, wide, tag, CANVAS, Some(ui.hot(action)));
        ui.item(Rect::new(right - 23, y, right, y + HEIGHT), action);
        x = right + 6;
    }
    if x > left {
        y += HEIGHT + 10;
    }
    let (area, action) = (Rect::sized(left, y, wide, 32), Action::AddLabel);
    ui.item(area, action);
    ui.round(&area, CONTROL_RADIUS, SURFACE, if ui.hot(action) || ui.focused(action) { CONTROL } else { BORDER });
    ui.text(Rect { left: left + 11, right: area.right - 8, ..area }, MUTED, "Tag hinzufügen");
}
/// Zeilen unter dem Feld
pub fn draw_choices(app: &App, ui: &mut Ui, area: Rect, all: &[Choice]) {
    let mut y = area.top + 62;
    if all.is_empty() {
        ui.text(Rect::sized(area.left + 22, y, area.width() - 40, 34), MUTED, if app.asks == Ask::Give { "Tippe einen Namen, dann entsteht der erste Tag." } else { "Tippe einen Namen." });
    }
    for (i, choice) in all.iter().enumerate() {
        let (place, action) = (Rect::sized(area.left + 10, y, area.width() - 20, 34), Action::Command(i));
        ui.item(place, action);
        let lit = i == app.chosen || ui.hot(action);
        if lit {
            ui.round(&place, CONTROL_RADIUS, ELEVATED, ELEVATED);
        }
        let back = if lit { ELEVATED } else { SURFACE };
        ui.picture(Rect::sized(place.left + 11, place.top + 8, 18, 18), back, |canvas| match choice.color {
            Some(color) => swatch(canvas, 0, 0, 18, color, choice.on && app.asks == Ask::Give),
            None => art::lines(canvas, if matches!(app.asks, Ask::Rename(_)) { art::PEN } else { PLUS }, 1, 1, 16, ui::washed(INK)),
        });
        let about = match (&app.asks, choice.color) {
            (Ask::Give, Some(_)) => if choice.on { "Entfernen" } else { "" },
            (Ask::New, Some(_)) => "Gibt es schon",
            (Ask::Rename(_), _) => "So nennen",
            _ => "Neu anlegen",
        };
        ui.text(Rect { left: place.left + 40, right: place.right - 130, ..place }, INK, &choice.name);
        ui.write(Font::Normal, Rect { left: place.right - 140, right: place.right - 12, ..place }, MUTED, about, ui::LEFT | 2);
        y += 36;
    }
}
/// Punkte unter einer Kachel, von der Mitte aus
pub fn dots(ui: &Ui, entry: &Entry, area: Rect, back: u32) {
    let count = entry.labels.len().min(4) as i32;
    if count > 0 {
        let wide = count * 13 - 4;
        ui.picture(Rect::sized(area.left + (area.width() - wide) / 2, area.top, wide, 9), back, |canvas| for (at, tag) in entry.labels.iter().take(4).enumerate() {
            canvas.rounded(&Rect::sized(at as i32 * 13, 0, 9, 9), 3, tag.color);
        });
    }
}
impl Pane {
    /// Schreibt die Tags zu jedem Eintrag dazu.
    pub fn label(&mut self, tags: &Tags) {
        let without = tags.is_unused() || matches!(self.place, Place::Bin | Place::Network);
        self.labelled = false;
        for entry in &mut self.entries {
            entry.labels = if without { Vec::new() } else { tags.of(&text(&entry.path)).into_iter().cloned().collect() };
            self.labelled |= !entry.labels.is_empty();
        }
    }
}
