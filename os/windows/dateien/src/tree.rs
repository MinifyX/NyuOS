// SPDX-License-Identifier: GPL-2.0-or-later
//! Ordnerbaum links: Angeheftetes, die Laufwerke und der Papierkorb. Was in einem Ordner liegt, liest erst das Aufklappen, und zwar in
//! einem eigenen Thread.
use crate::{disk, folder::Place, menu::{self, Line}, shell, signs::{self, Sign}, store, *};
use alloc::collections::BTreeSet;
use nt::space::{room, Room};

/// Die Ordner in einem Ordner sind gelesen (`Grown`).
pub const GROWN: u32 = 0x8005;
const PINS: &str = r"Software\NyuOS\Dateien\Angeheftet";
/// Höhe einer Zeile und einer Überschrift
pub const LINE: i32 = 32;
pub const EDGE: i32 = 10;

/// Zeile des Baums
pub struct Side {
    /// Überschrift darüber
    pub section: Option<&'static str>,
    pub name: String,
    pub place: Place,
    pub depth: i32,
    /// Steht unter „Angeheftet“.
    pub pinned: bool,
    /// Aufgeklappt oder nicht, `None` = darin ist kein Ordner.
    pub open: Option<bool>,
    /// Ein Tag: seine Farbe und wie viele ihn haben
    pub mark: Option<(u32, usize)>,
}
/// Der eine Eintrag, unter dem alle Tags stehen. Ab Werk ist er zu, sonst wird die Leiste mit vielen Tags unübersichtlich.
const TAGS: &str = "Tags";
/// Name, und ob darin noch Ordner sind
type Inner = Vec<(Path, bool)>;
pub struct Grown {
    path: Path,
    inner: Result<Inner, u32>,
}
#[derive(Default)]
pub struct Tree {
    pins: Vec<Path>,
    /// Mit ihrem Namen
    drives: Vec<(Path, String)>,
    /// Die davon auf einem anderen Rechner liegen
    far: Vec<Path>,
    /// Fast volle Laufwerke
    full: Vec<Path>,
    /// Bekannte Ordner mit eigenem Zeichen
    signs: Vec<(Path, Sign)>,
    /// Derselbe Ordner kann unter „Angeheftet“ offen und beim Laufwerk zu sein.
    open: BTreeSet<(bool, Path)>,
    known: BTreeMap<Path, Inner>,
    pub scroll: i32,
    /// Tags und wie oft es sie gibt, `None` = ausgeblendet
    pub tags: Option<Vec<(ordner::tags::Tag, usize)>>,
    /// Sind sie aufgeklappt?
    pub tags_open: bool,
    /// Wofür das offene Menü gilt
    pub picked: Path,
    pub tag: String,
    /// Worüber Gezogenes gerade steht, und seit wann
    over: Option<(usize, u64)>,
}
impl Side {
    /// Der Eintrag „Tags“ selbst
    pub fn is_tags(&self) -> bool {
        matches!(&self.place, Place::Tagged(query) if query.is_empty())
    }
}
impl Tree {
    fn grow(&self, all: &mut Vec<Side>, section: Option<&'static str>, name: String, path: &Path, depth: i32, pinned: bool, inner: bool) {
        let key = (pinned, path.clone());
        let open = self.open.contains(&key);
        let known = self.known.get(path);
        let has = known.map_or(inner, |known| !known.is_empty());
        all.push(Side { section, name, place: Place::Folder(path.clone()), depth, pinned, open: has.then_some(open), mark: None });
        // So tief geht kein Pfad, den man noch lesen könnte.
        if open && depth < 100 {
            for (name, inner) in known.into_iter().flatten() {
                self.grow(all, None, text(name), &join(path, name), depth + 1, pinned, *inner);
            }
        }
    }
    fn rows(&self) -> Vec<Side> {
        let mut all = vec![Side { section: None, name: Place::Start.title(), place: Place::Start, depth: 0, pinned: false, open: None, mark: None }];
        if let Some(tags) = self.tags.as_ref().filter(|tags| !tags.is_empty()) {
            all.push(Side { section: None, name: TAGS.into(), place: Place::Tagged(String::new()), depth: 0, pinned: false, open: Some(self.tags_open), mark: None });
            for (tag, count) in tags.iter().filter(|_| self.tags_open) {
                all.push(Side { section: None, name: tag.name.clone(), place: Place::Tagged(ordner::tags::searched(&tag.name)), depth: 1, pinned: false, open: None, mark: Some((tag.color, *count)) });
            }
        }
        for (at, path) in self.pins.iter().enumerate() {
            self.grow(&mut all, (at == 0).then_some("Angeheftet"), Place::Folder(path.clone()).title(), path, 0, true, true);
        }
        let (far, near): (Vec<_>, Vec<_>) = self.drives.iter().partition(|drive| self.far.contains(&drive.0));
        for (at, (path, title)) in near.into_iter().enumerate() {
            self.grow(&mut all, (at == 0).then_some("Dieser PC"), title.clone(), path, 0, false, true);
        }
        all.push(Side { section: Some("Netzwerk"), name: Place::Network.title(), place: Place::Network, depth: 0, pinned: false, open: None, mark: None });
        for (path, title) in far {
            self.grow(&mut all, None, title.clone(), path, 0, false, true);
        }
        all.push(Side { section: Some("Gelöscht"), name: "Papierkorb".into(), place: Place::Bin, depth: 0, pinned: false, open: None, mark: None });
        all
    }
    pub fn is_pinned(&self, path: &[u16]) -> bool {
        self.pins.iter().any(|pin| same(pin, path))
    }
}
/// Was anfangs angeheftet ist
fn usual() -> Vec<Path> {
    let home = shell::special(0x28).unwrap_or_else(|| units("C:\\"));
    let wallpaper = join(&home, &units("Wallpaper"));
    [shell::special(0x10), shell::downloads(), shell::special(5), shell::special(0x27), shell::special(0xd), shell::special(0xe), Some(home), Some(wallpaper)]
        .into_iter().flatten().filter(|path| unsafe { GetFileAttributesW(papierkorb::ended(path).as_ptr()) } != u32::MAX).collect()
}
fn pins() -> Vec<Path> {
    saved(PINS).unwrap_or_else(usual)
}
/// Pfade unter einem Schlüssel, `None` = dort steht noch nichts
pub fn saved(key: &str) -> Option<Vec<Path>> {
    store::number(key, "Anzahl").map(|count| (0..count.min(1000)).map_while(|at| store::text(key, &format!("{at}"))).map(|path| units(&path)).collect())
}
pub fn save(key: &str, all: &[Path]) -> bool {
    all.iter().enumerate().all(|(at, path)| store::set_text(key, &format!("{at}"), &text(path))) && store::set_number(key, "Anzahl", all.len() as u32)
}
/// Abstand vom Anfang des Baums bis zu dieser Zeile
pub fn top(side: &[Side], at: usize) -> i32 {
    EDGE + side.iter().take(at + 1).filter(|one| one.section.is_some()).count() as i32 * LINE + at as i32 * LINE
}
/// Baut die Zeilen neu. Was die Tastatur gewählt hat, bleibt gewählt.
pub fn show(app: &mut App) {
    let key = |side: &[Side], at: usize| side.get(at).map(|one| (one.pinned, one.place.clone()));
    let kept = if let Action::Side(at) = app.focus { key(&app.side, at) } else { None };
    app.side = app.tree.rows();
    app.hot = None;
    if let Some(kept) = kept {
        // Ist die Zeile weg, geht es bei dem Ordner darüber weiter.
        let mut place = Some(kept.1);
        let found = core::iter::from_fn(|| {
            let now = place.take()?;
            place = now.folder().and_then(|path| parent(path)).map(Place::Folder);
            Some(now)
        }).find_map(|place| app.side.iter().position(|one| one.pinned == kept.0 && one.place.same(&place)));
        app.focus = found.map_or(Action::Space(app.tab().active), Action::Side);
    }
}
fn read(window: u64, path: Path, hidden: bool) {
    disk::spawn(Box::new(move || {
        let visible = |attributes: u32| attributes & disk::FOLDER != 0 && (hidden || attributes & disk::HIDDEN == 0);
        let inner = disk::read(&path).map(|found| {
            let mut all: Inner = found.iter().filter(|one| visible(one.attributes)).map(|one| {
                // In einen Verweis hinein könnte es im Kreis gehen.
                (one.name().to_vec(), one.attributes & disk::LINK == 0 && disk::any(&join(&path, one.name()), &visible))
            }).collect();
            all.sort_by(|a, b| ordner::names::order(&a.0, &b.0));
            all
        });
        let grown = Box::into_raw(Box::new(Grown { path, inner }));
        unsafe {
            if PostMessageW(window, GROWN, 0, grown as i64) == 0 {
                drop(Box::from_raw(grown));
            }
        }
    }));
}
pub unsafe fn grown(window: u64, new: Grown) {
    let Some(app) = app(window) else { return };
    let changed = match new.inner {
        Ok(inner) => app.tree.known.insert(new.path, inner.clone()) != Some(inner),
        // Ein leeres Laufwerk oder ein gesperrter Ordner. Der Grund steht da, wenn man ihn öffnet.
        Err(_) => {
            app.tree.known.remove(&new.path);
            app.tree.open.remove(&(true, new.path.clone())) | app.tree.open.remove(&(false, new.path))
        }
    };
    if changed {
        show(app);
        update(window);
    }
}
/// Zeigt den Baum und liest noch einmal, was offen ist.
pub unsafe fn refresh(window: u64) {
    let Some(app) = app(window) else { return };
    (app.tree.pins, app.tree.drives) = (pins(), disk::drives().into_iter().map(|path| (path.clone(), disk::title(&path))).collect());
    app.tree.far = app.tree.drives.iter().map(|drive| &drive.0).filter(|path| disk::is_far(path)).cloned().collect();
    app.tree.full = app.tree.drives.iter().map(|drive| &drive.0).filter(|path| !disk::is_far(path) && disk::space(path).is_some_and(|(all, free)| room(free, all) == Room::Full)).cloned().collect();
    let signs = [(shell::special(0x10), Sign::Desktop), (shell::downloads(), Sign::Downloads), (shell::special(5), Sign::Documents), (shell::special(0x27), Sign::Pictures),
        (shell::special(0xd), Sign::Music), (shell::special(0xe), Sign::Videos)];
    app.tree.signs = signs.into_iter().filter_map(|(path, sign)| Some((path?, sign))).collect();
    show(app);
    let hidden = app.hidden;
    let open: BTreeSet<Path> = app.tree.open.iter().map(|one| one.1.clone()).collect();
    open.into_iter().for_each(|path| read(window, path, hidden));
}
/// In diesem Ordner hat sich etwas geändert. Gelesen wird nur, was schon einmal zu sehen war.
pub unsafe fn changed(window: u64, path: &Path) {
    let Some(app) = app(window) else { return };
    let key = app.tree.known.keys().find(|key| same(key, path)).cloned();
    if let Some(key) = key {
        read(window, key, app.hidden);
    }
}
pub unsafe fn toggle(window: u64, at: usize) {
    let Some(app) = app(window) else { return };
    if app.side.get(at).is_some_and(Side::is_tags) {
        return labels::fold(app);
    }
    let Some((path, pinned, Some(open))) = app.side.get(at).and_then(|one| Some((one.place.folder()?.clone(), one.pinned, one.open))) else { return };
    if open {
        app.tree.open.remove(&(pinned, path));
    } else {
        app.tree.open.insert((pinned, path.clone()));
        read(window, path, app.hidden);
    }
    show(app);
}
/// Klappt auf, worüber Gezogenes eine Weile stehen bleibt.
pub unsafe fn hover(window: u64) {
    let Some(app) = app(window) else { return };
    let now = GetTickCount64();
    let over = if let Drag::Files { at, .. } = app.drag { hit(app, size(window), at.0, at.1) } else { None };
    let at = if let Some(Action::Side(at) | Action::Twist(at)) = over { Some(at) } else { None };
    match (at, app.tree.over) {
        (Some(at), Some((old, since))) if at == old => {
            if now - since > 800 && app.side.get(at).is_some_and(|one| one.open == Some(false)) {
                toggle(window, at);
                update(window);
            }
        }
        _ => app.tree.over = at.map(|at| (at, now)),
    }
}
/// Pfeile, Plus und Minus wie im Baum von Windows, dazu Anfang, Ende und Seiten. `false`: Die Taste bedeutet hier nichts.
pub unsafe fn key(window: u64, at: usize, code: u32) -> bool {
    let height = size(window).bottom;
    let Some(app) = app(window) else { return false };
    let last = app.side.len().saturating_sub(1);
    let Some(one) = app.side.get(at) else { return false };
    let page = (height / LINE / 2).max(1) as usize;
    let next = match code {
        0x26 => at.saturating_sub(1),
        0x28 => at + 1,
        0x24 => 0,
        0x23 => last,
        0x21 => at.saturating_sub(page),
        0x22 => at + page,
        0x27 | 0x6b if one.open == Some(false) => {
            toggle(window, at);
            at
        }
        0x25 | 0x6d if one.open == Some(true) => {
            toggle(window, at);
            at
        }
        0x27 if app.side.get(at + 1).is_some_and(|next| next.depth > one.depth) => at + 1,
        0x25 => app.side[..at].iter().rposition(|above| above.depth < one.depth).unwrap_or(at),
        0x27 | 0x6b | 0x6d => at,
        0x5d => {
            context(window, at);
            return true;
        }
        _ => return false,
    };
    let Some(app) = self::app(window) else { return true };
    let next = next.min(app.side.len().saturating_sub(1));
    (app.focus, app.keys) = (Action::Side(next), true);
    if let Some(area) = app.layout(size(window)).side {
        let y = top(&app.side, next);
        app.tree.scroll = app.tree.scroll.clamp((y + LINE + EDGE - area.height()).min(y - EDGE), y - EDGE);
    }
    update(window);
    true
}
/// Rechtsklick auf eine Zeile
pub unsafe fn context(window: u64, at: usize) {
    let Some(app) = app(window) else { return };
    let Some(place) = app.side.get(at).map(|one| one.place.clone()).filter(|_| !app.busy) else { return };
    if app.side[at].mark.is_some() {
        app.tree.tag = app.side[at].name.clone();
    }
    let all = match place.folder() {
        None if app.side[at].is_tags() => labels::heading(app),
        None if matches!(place, Place::Tagged(_)) => labels::context(app),
        None if place == Place::Start => vec![Line::on(Action::Start, "Öffnen", "", false), Line::on(Action::NewTab, "In neuem Tab öffnen", "", false)],
        None if place == Place::Network => vec![Line::on(Action::Network, "Öffnen", "", false), Line::GAP, Line::on(Action::Connect, "Verbinden …", "", false)],
        None => vec![Line::on(Action::Bin, "Öffnen", "", false), Line::GAP, Line::new(app, Action::Empty)],
        Some(path) => {
            app.tree.picked = path.clone();
            let mut all = vec![Line::on(Action::Branch(Branch::Open), "Öffnen", "Enter", false), Line::on(Action::Branch(Branch::Tab), "In neuem Tab öffnen", "", false),
                Line::on(Action::Branch(Branch::Console), "In Konsole öffnen", "", false), Line::GAP, pin(app), Line::GAP, Line::on(Action::Branch(Branch::Properties), "Eigenschaften", "", false).sign(art::LIST)];
            if app.tree.far.contains(&app.tree.picked) {
                all.insert(5, Line::on(Action::Branch(Branch::Unplug), "Trennen", "", false));
            }
            all
        }
    };
    app.busy = true;
    menu::show(window, None, 0, &all);
    if let Some(app) = self::app(window) {
        app.busy = false;
    }
    update(window);
}
/// Befehle für den Ordner in `picked`. Während das Menü offen ist, können sich die Zeilen verschieben.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Branch {
    Open,
    Tab,
    Console,
    Pin,
    Properties,
    /// Netzlaufwerk trennen
    Unplug,
}
/// Zeile im Menü, die `picked` anheftet oder löst
pub fn pin(app: &App) -> Line {
    Line::on(Action::Branch(Branch::Pin), if app.tree.is_pinned(&app.tree.picked) { "Nicht mehr anheften" } else { "Links anheften" }, "", false)
}
pub unsafe fn run(window: u64, what: Branch) {
    let Some(app) = app(window) else { return };
    let path = app.tree.picked.clone();
    match what {
        Branch::Open => act::go(window, Place::Folder(path)),
        Branch::Tab => new_tab(window, Place::Folder(path)),
        Branch::Console => act::console(window, &path),
        Branch::Unplug => net::unplug(window, &path),
        Branch::Properties => act::properties(window, &[path]),
        Branch::Pin => {
            // Ein anderes Fenster kann inzwischen auch etwas geändert haben.
            let mut all = pins();
            if app.tree.is_pinned(&path) { all.retain(|pin| !same(pin, &path)) } else { all.push(path) }
            if !save(PINS, &all) {
                act::tell(window, "Das ließ sich nicht merken.");
            }
            refresh(window);
        }
    }
}
impl App {
    pub fn draw_side(&self, ui: &mut ui::Ui, area: Rect) {
        use grafik::theme::*;
        ui.clip(Some(area));
        ui.fill(area, FRAME);
        // Steht ein Ordner zweimal da, gilt die Stelle beim Laufwerk.
        let here = self.side.iter().rposition(|one| one.place.same(&self.pane().place))
            .or_else(|| self.side.iter().position(|one| one.is_tags() && matches!(self.pane().place, Place::Tagged(_))));
        let mut y = area.top + EDGE - self.tree.scroll;
        for (i, one) in self.side.iter().enumerate() {
            if let Some(section) = one.section {
                ui.text(Rect::sized(area.left + 14, y, area.width() - 24, LINE), MUTED, section);
                y += LINE;
            }
            let place = Rect::sized(area.left + 8, y, area.width() - 17, LINE);
            y += LINE;
            if place.bottom <= area.top || place.top >= area.bottom {
                continue;
            }
            // Auch tief unten bleibt vom Namen noch etwas übrig.
            let left = place.left + 6 + (one.depth * 18).min(place.width() / 2);
            let action = Action::Side(i);
            let twist = Rect { left: left - 5, right: left + 18, ..place };
            if one.open.is_some() {
                ui.item(twist, Action::Twist(i));
            }
            ui.item(place, action);
            let hot = ui.hot(action) || ui.hot(Action::Twist(i));
            let back = if here == Some(i) || self.drops(action) { SURFACE } else if hot { CANVAS } else { FRAME };
            if here == Some(i) {
                ui.lift(&place, 9, SURFACE, gui::Height::Button);
            }
            if back != FRAME && here != Some(i) || ui.focused(action) || self.drops(action) {
                ui.round(&place, 9, back, if ui.focused(action) || self.drops(action) { CONTROL } else { back });
            }
            if let Some(open) = one.open {
                let ink = ui::washed(if ui.hot(Action::Twist(i)) { INK } else { MUTED });
                ui.picture(Rect::sized(left, y - LINE + 9, 14, 14), back, |canvas| art::lines(canvas, if open { art::DOWN } else { art::RIGHT }, 0, 0, 14, ink));
            }
            let sign = Rect::sized(left + 21, y - LINE + 7, 18, 18);
            let tile = |color, lines| ui.sign_in(&Rect::sized(left + 19, y - LINE + 5, 22, 22), color, lines);
            match one.place.folder() {
                _ if one.mark.is_some() => ui.picture(Rect::sized(left + 23, y - LINE + 9, 14, 14), back, |canvas| canvas.rounded(&Rect::sized(0, 0, 14, 14), 5, one.mark.map_or(0, |mark| mark.0))),
                None if one.is_tags() => tile(labels::COLOR, labels::SIGN),
                None if one.place == Place::Start => tile(ACCENT, art::HOME),
                None if one.place == Place::Network => tile(net::COLOR, net::NET),
                None => tile(CONTROL, art::BIN),
                Some(path) if self.tree.far.contains(path) => tile(net::COLOR, net::NAS),
                Some(path) if path.len() <= 3 => tile(net::DRIVE_COLOR, art::DRIVE),
                Some(path) => ui.picture(sign, back, |canvas| match self.tree.signs.iter().find(|known| same(&known.0, path)) {
                    Some(&(_, sign)) => signs::folder(canvas, sign, 0, 0, 18, ui::tint()),
                    None => art::draw(canvas, art::Kind::Folder, 0, 0, 18, ui::tint()),
                }),
            }
            let full = one.place.folder().is_some_and(|path| self.tree.full.contains(path));
            if full {
                ui.picture(Rect::sized(place.right - 24, y - LINE + 8, 16, 16), back, |canvas| art::lines(canvas, signs::WARN, 0, 0, 16, ui::washed(DANGER)));
            }
            ui.text(Rect { left: left + 46, right: place.right - if full { 28 } else if one.mark.is_some() { 44 } else { 6 }, ..place }, INK, &one.name);
            if let Some((_, count)) = one.mark.filter(|mark| mark.1 > 0) {
                ui.write(ui::Font::Normal, Rect { left: place.right - 60, right: place.right - 10, ..place }, MUTED, &ordner::names::number(count as u64), ui::LEFT | 2);
            }
        }
        ui.clip(None);
    }
}
