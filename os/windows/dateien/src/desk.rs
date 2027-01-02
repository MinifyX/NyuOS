// SPDX-License-Identifier: GPL-2.0-or-later
//! Der Schreibtisch: dieselbe Mechanik wie in einem Fenster von „Dateien“, nur liegen die Symbole frei auf der Fläche hinter allen Fenstern.
//! Die gibt der Kernel nur dem Programm, das er selbst dafür gestartet hat, siehe `NyuBackdrop`. Gezeichnet wird nur, was sich ändert.
use crate::{act::*, folder::*, layer::{self, Layer}, ui, *};
use alloc::string::ToString;
use grafik::{Scale, NORMAL};
use nt::option::{OPTION_SHADE_TELL, SHADE_BROWSERS, SHADE_KEY};
use nt::window::{BACKDROP_BE, BACKDROP_LIGHT, BACKDROP_MENU, MOST_SCREENS, SCREEN_WORDS};
use ordner::spots::{self, Area, Spot, CELL};

nt::calls!(#[link(name = "ntdll", kind = "raw-dylib")]);
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn PeekMessageW(message: *mut [u64; 6], window: u64, from: u32, to: u32, remove: u32) -> i32;
    fn MsgWaitForMultipleObjects(count: u32, handles: *const nt::Word, all: i32, time: u32, mask: u32) -> u32;
    fn SetForegroundWindow(window: u64) -> i32;
}
const SPOTS_KEY: &str = r"Software\NyuOS\Dateien\Schreibtisch";
/// Fenster für das Feld beim Umbenennen und für Fortschritt, Fragen und Fehler
const NAME_CLASS: &str = "NyuSchreibtischName";
const CARD_CLASS: &str = "NyuSchreibtischKarte";
/// Kein eigenes Bild in `user32`, das wäre so groß wie alle Bildschirme.
const NO_IMAGE: u32 = 0x20_0000;
const ICON_SIDE: i32 = 48;
/// So lange darf ein Auftrag dauern, bis sein Fortschritt zu sehen ist, in Millisekunden.
const SHORT: u64 = 600;
/// Gezeichnet wird in Stücken, deren Ecken in den üblichen Darstellungsgrößen genau auf einem echten Punkt liegen.
const STEP: i32 = 20;
const PIECE: i32 = 20 * STEP;

struct Screen {
    area: Rect,
    work: Area,
    light: bool,
    scale: Scale,
    /// Das kommt zu den echten Punkten ab dem Nullpunkt dazu: Auf der Fläche liegen die Bildschirme nebeneinander.
    start: Spot,
}
/// Alles, wovon abhängt, wie ein Symbol aussieht
#[derive(Clone, PartialEq)]
struct Face {
    place: Rect,
    at: usize,
    path: Path,
    kind: art::Kind,
    icon: u64,
    light: bool,
    selected: bool,
    hot: bool,
    drop: bool,
    faint: bool,
    cursor: bool,
    renamed: bool,
}
pub struct Desk {
    /// Ab der Ecke dieses Fensters, wie alles darin
    screens: Vec<Screen>,
    /// Wo die liegt: Ein Bildschirm links oder über dem ersten fängt vor dem Nullpunkt an.
    corner: Spot,
    /// Gemerkte Plätze nach Namen
    spots: BTreeMap<String, u32>,
    cleaned: bool,
    /// Ecke jedes Symbols, in der Reihenfolge von `shown`
    places: Vec<Spot>,
    drawn: Vec<Face>,
    band: Rect,
    /// Dort gehört hin, was gerade hierher gezogen wurde.
    aim: Option<Spot>,
    naming: u64,
    pub card: u64,
    since: u64,
}
fn number(window: u64) -> u32 {
    (window >> 4) as u32
}
/// Unter diesem Namen steht der Platz in der Registry. Was allen Benutzern gehört, ist etwas anderes als ein eigenes mit gleichem Namen.
fn key(home: Option<&Path>, entry: &Entry) -> String {
    let name: String = folded(&entry.name).into_iter().collect();
    match () {
        _ if entry.is_bin() => ":papierkorb".into(),
        _ if parent(&entry.path).as_ref() != home => format!(":alle:{name}"),
        _ => name,
    }
}
impl Desk {
    pub fn new() -> Self {
        Desk { screens: Vec::new(), corner: (0, 0), spots: store::numbers(SPOTS_KEY).into_iter().collect(), cleaned: false, places: Vec::new(), drawn: Vec::new(), band: Rect::default(),
            aim: None, naming: 0, card: 0, since: 0 }
    }
    fn look_around(&mut self, window: u64) {
        let mut list = [[0i32; SCREEN_WORDS]; MOST_SCREENS];
        unsafe { NyuQueryScreens(&mut list) };
        let there = || list.iter().filter(|one| one[2] > one[0]);
        let (x, y) = there().fold((0, 0), |(x, y), one| (one[0].min(x), one[1].min(y)));
        self.corner = (x, y);
        let (mut strip, old) = (0, self.screens.iter().map(|one| (one.scale, one.start)).collect::<Vec<_>>());
        self.screens = there().map(|one| {
            let mut light = 1;
            unsafe { NyuBackdrop(number(window), BACKDROP_LIGHT, &[one[4], one[5], one[6], one[7]], &mut light) };
            let scale = Scale::new(one[10]);
            let start = (strip - scale.to(one[0]), -scale.to(one[1]));
            strip += one[8];
            Screen { area: Rect::new(one[0], one[1], one[2], one[3]).moved(-x, -y), work: [one[4] - x, one[5] - y, one[6] - x, one[7] - y], light: light != 0, scale, start }
        }).collect();
        // Auf der Fläche liegt jetzt alles woanders oder ist anders groß.
        if !old.iter().copied().eq(self.screens.iter().map(|one| (one.scale, one.start))) {
            self.drawn.clear();
            self.band = Rect::default();
        }
    }
    fn screen_at(&self, (x, y): Spot) -> usize {
        let middle = (x + CELL.0 / 2, y + CELL.1 / 2);
        self.screens.iter().position(|one| one.area.contains(middle.0, middle.1)).unwrap_or(0)
    }
    fn remember(&mut self, key: String, spot: Spot) {
        let at = self.screen_at(spot);
        let Some(screen) = self.screens.get(at) else { return };
        let value = spots::pack(at, (spot.0 - screen.work[0], spot.1 - screen.work[1]));
        if self.spots.get(&key) != Some(&value) {
            store::set_number(SPOTS_KEY, &key, value);
            self.spots.insert(key, value);
        }
    }
    /// Gibt jedem Symbol seinen Platz. Der gemerkte bleibt auch dann stehen, wenn sein Bildschirm gerade fehlt oder kleiner ist.
    fn arrange(&mut self, pane: &Pane) {
        let Some(main) = self.screens.first().map(|one| one.work) else { return };
        if pane.loading && pane.entries.is_empty() {
            return;
        }
        let home = pane.place.folder();
        let keys: Vec<String> = (0..pane.shown.len()).filter_map(|at| pane.at(at)).map(|entry| key(home, entry)).collect();
        let mut taken: Vec<Spot> = Vec::with_capacity(keys.len());
        let mut places: Vec<Option<Spot>> = keys.iter().map(|key| {
            let (at, (x, y)) = spots::unpack(*self.spots.get(key)?);
            let work = self.screens.get(at)?.work;
            let spot = spots::place(work, Some((work[0] + x, work[1] + y)), &taken);
            taken.push(spot);
            Some(spot)
        }).collect();
        for (place, key) in places.iter_mut().zip(keys).filter(|one| one.0.is_none()) {
            let work = self.aim.and_then(|aim| self.screens.get(self.screen_at(aim))).map_or(main, |screen| screen.work);
            let spot = spots::place(work, self.aim, &taken);
            taken.push(spot);
            *place = Some(spot);
            if !self.spots.contains_key(&key) {
                self.remember(key, spot);
            }
        }
        self.places = places.into_iter().flatten().collect();
    }
    /// Einmal nach dem Anmelden: Was es nicht mehr gibt, braucht keinen Platz.
    fn clean(&mut self, pane: &Pane) {
        if self.cleaned || pane.loading || pane.error.is_some() {
            return;
        }
        self.cleaned = true;
        let home = pane.place.folder();
        let there: Vec<String> = pane.entries.iter().map(|entry| key(home, entry)).collect();
        self.spots.retain(|key, _| there.contains(key) || {
            store::remove(SPOTS_KEY, key);
            false
        });
    }
}
impl App {
    fn place(&self, desk: &Desk, at: usize) -> Rect {
        let (x, y) = desk.places.get(at).copied().unwrap_or((-1000, -1000));
        let long = self.pane().at(at).filter(|entry| entry.selected).map_or(0, |entry| 68 + 17 * layer::wrapped(&entry.title(), CELL.0 - 8, 8).len() as i32);
        Rect::sized(x, y, CELL.0, CELL.1.max(long))
    }
    /// Was wo liegt, zum Anklicken. Das zuletzt Gezeichnete liegt oben.
    pub fn desk_items(&self, desk: &Desk, ui: &mut ui::Ui) {
        (0..desk.places.len()).rev().for_each(|at| ui.item(self.place(desk, at), Action::Row(0, at)));
        ui.item(ui.client, Action::Space(0));
    }
    fn faces(&self, desk: &Desk) -> Vec<Face> {
        let gone = matches!(self.drag, Drag::Files { .. });
        (0..desk.places.len()).filter_map(|at| {
            let entry = self.pane().at(at)?;
            let action = Action::Row(0, at);
            Some(Face { place: self.place(desk, at), at, path: entry.path.clone(), kind: entry.kind, icon: self.icons.get(&entry.path).copied().unwrap_or(0),
                light: desk.screens.get(desk.screen_at(desk.places[at])).is_none_or(|one| one.light), selected: entry.selected, hot: self.hot == Some(action) && !gone,
                drop: matches!(self.drag, Drag::Files { over: Some(over), .. } if over == action), faint: entry.hidden || self.is_cut(entry) || gone && entry.selected,
                cursor: self.keys && self.pane().cursor == at, renamed: self.renaming.as_ref() == Some(&entry.path) })
        }).collect()
    }
    fn picture(&mut self, face: &Face, scale: grafik::Scale) -> Layer {
        let (width, height) = (face.place.width(), face.place.height());
        let mut all = Layer::new(scale.to(width), scale.to(height));
        let Some(entry) = self.pane().at(face.at) else { return all };
        let (white, dark) = (0xff_ffff, ui::washed(grafik::theme::ACCENT));
        let back = match (face.drop, face.selected && !face.faint, face.hot, face.light) {
            (true, ..) => Some(((dark, 0x40), (if face.light { dark } else { white }, 255), 512)),
            (_, true, hot, true) => Some(((dark, if hot { 0x4d } else { 0x33 }), (dark, 255), 384)),
            (_, true, hot, false) => Some(((dark, if hot { 0xc8 } else { 0xb0 }), (white, 255), 384)),
            (_, _, true, true) => Some(((white, 0x80), (white, 0xb0), 384)),
            (_, _, true, false) => Some(((white, 0x38), (white, 0x60), 384)),
            _ if face.cursor => Some(((white, 0), (if face.light { dark } else { white }, 0xa0), 384)),
            _ => None,
        };
        if let Some((fill, border, edge)) = back.filter(|_| !face.renamed) {
            all.over(&layer::panel(width, height, scale, 10, fill, border, edge), 0, 0);
        }
        let icon = layer::icon(self, entry, ICON_SIDE, scale);
        let lines = layer::wrapped(&entry.title(), CELL.0 - 8, if face.selected { 8 } else { 2 });
        let mut front = Layer::new(all.width, all.height);
        front.over(&icon, scale.to((width - ICON_SIDE) / 2 - 1), scale.to(7));
        if !face.renamed {
            front.over(&layer::label(&mut self.cache, width, &lines, scale, face.light), 0, scale.to(58));
        }
        all.over(&if face.faint { front.faded(115) } else { front }, 0, 0);
        all
    }
}
/// Teile von `one`, die nicht in `other` liegen
fn without(one: &Rect, other: &Rect) -> [Rect; 4] {
    let both = one.meet(other);
    if both.is_empty() {
        return [*one, Rect::default(), Rect::default(), Rect::default()];
    }
    let row = Rect { top: both.top, bottom: both.bottom, ..*one };
    [Rect { bottom: both.top, ..*one }, Rect { top: both.bottom, ..*one }, Rect { right: both.left, ..row }, Rect { left: both.right, ..row }]
}
/// Zeichnet, was sich seit dem letzten Mal geändert hat.
pub unsafe fn draw(window: u64) {
    let Some(app) = app(window) else { return };
    let Some(mut desk) = app.desk.take() else { return };
    let faces = app.faces(&desk);
    let band = match app.drag {
        Drag::Band { from, to, .. } => Rect::new(from.0.min(to.0), from.1.min(to.1), from.0.max(to.0) + 1, from.1.max(to.1) + 1),
        _ => Rect::default(),
    };
    let mut dirty: Vec<Rect> = desk.drawn.iter().filter(|face| !faces.contains(face)).chain(faces.iter().filter(|face| !desk.drawn.contains(face))).map(|face| face.place).collect();
    if band != desk.band {
        // Innen bleibt beim Aufziehen alles, wie es war, nur der Rand wandert.
        let (old, new) = (desk.band, band);
        dirty.extend(without(&old, &new.grown(-2)).into_iter().chain(without(&new, &old.grown(-2))));
    }
    let client = size(window);
    // Jeder Bildschirm hat seine eigene Größe, also auch seine eigenen Bilder.
    for screen in &desk.screens {
        app.draw_on(window, screen, desk.corner, &dirty, &client, &faces, &band);
    }
    (desk.drawn, desk.band) = (faces, band);
    app.desk = Some(desk);
}
impl App {
    /// Zeichnet, was von `dirty` auf diesem Bildschirm liegt. `home` ist die Ecke des Schreibtischs.
    #[allow(clippy::too_many_arguments)]
    unsafe fn draw_on(&mut self, window: u64, screen: &Screen, home: Spot, dirty: &[Rect], client: &Rect, faces: &[Face], band: &Rect) {
        let (scale, client) = (screen.scale, client.meet(&screen.area));
        // Echte Punkte zählen ab dem Nullpunkt aller Bildschirme, sonst bliebe beim Runden mal ein Punkt übrig.
        let real = |x: i32, y: i32| (scale.to(x + home.0), scale.to(y + home.1));
        let mut ready: BTreeMap<usize, Layer> = BTreeMap::new();
        let mut done: Vec<Rect> = Vec::new();
        for area in dirty.iter().map(|area| area.meet(&client)).filter(|area| !area.is_empty()) {
            let down = |at: i32| at.div_euclid(STEP) * STEP;
            let area = Rect::new(down(area.left), down(area.top), down(area.right + STEP - 1), down(area.bottom + STEP - 1)).meet(&screen.area);
            for (left, top) in (area.top..area.bottom).step_by(PIECE as usize).flat_map(|top| (area.left..area.right).step_by(PIECE as usize).map(move |left| (left, top))) {
                let piece = Rect::new(left, top, area.right.min(left + PIECE), area.bottom.min(top + PIECE));
                if done.iter().any(|one| one.meet(&piece) == piece) {
                    continue;
                }
                let (first, last) = (real(left, top), real(piece.right, piece.bottom));
                let mut image = Layer::new(last.0 - first.0, last.1 - first.1);
                for (at, face) in faces.iter().enumerate().filter(|(_, face)| !face.place.meet(&piece).is_empty()) {
                    if ready.len() > 40 {
                        ready.clear();
                    }
                    let one = ready.entry(at).or_insert_with(|| self.picture(face, scale));
                    let place = real(face.place.left, face.place.top);
                    image.over(one, place.0 - first.0, place.1 - first.1);
                }
                if !band.meet(&piece).is_empty() {
                    let color = 0xff00_0000 | ui::washed(grafik::theme::ACCENT);
                    let mut fill = |area: Rect, by: u32| {
                        let area = area.meet(&piece);
                        let (from, to) = (real(area.left, area.top), real(area.right, area.bottom));
                        let (width, height) = (to.0 - from.0, to.1 - from.1);
                        if !area.is_empty() && width > 0 && height > 0 {
                            let solid = Layer { width, height, pixels: vec![color; (width * height) as usize] };
                            image.over(&solid.faded(by), from.0 - first.0, from.1 - first.1);
                        }
                    };
                    let band = *band;
                    fill(band, 0x26);
                    for edge in [Rect { bottom: band.top + 1, ..band }, Rect { top: band.bottom - 1, ..band }, Rect { right: band.left + 1, ..band }, Rect { left: band.right - 1, ..band }] {
                        fill(edge, 0xb0);
                    }
                }
                let (x, y) = (first.0 + screen.start.0, first.1 + screen.start.1);
                NtUserPresent(number(window), &[x, y, x + image.width, y + image.height], image.pixels.as_ptr(), image.width as u32);
                done.push(piece);
            }
        }
    }
}
/// Nach jeder Änderung, was sonst `update` macht
pub unsafe fn update(window: u64) {
    let Some(app) = app(window) else { return };
    let Some(mut desk) = app.desk.take() else { return };
    desk.clean(app.pane());
    desk.arrange(app.pane());
    if jobs::state().is_none() && !app.pane().loading {
        desk.aim = None;
    }
    let (naming, card, (x, y)) = (desk.naming, desk.card, desk.corner);
    app.desk = Some(desk);
    // Unter der ruhenden Maus kann jetzt etwas anderes liegen.
    if app.hot.is_some() && app.overlay().is_none() {
        let mut point = grafik::Point::default();
        GetCursorPos(&mut point);
        ScreenToClient(window, &mut point);
        app.hot = hit(app, size(window), point.x, point.y);
    }
    match name_place(app) {
        Some(area) => {
            // SWP_NOZORDER, SWP_NOACTIVATE, SWP_SHOWWINDOW
            SetWindowPos(naming, 0, x + area.left, y + area.top, area.width(), area.height(), 0x54);
            SetWindowPos(app.fields[RENAME], 0, 5, 3, area.width() - 10, area.height() - 6, 0x54);
        }
        None => drop(ShowWindow(naming, 0)),
    }
    show_card(window, card);
    draw(window);
}
/// Das Feld für den neuen Namen wächst mit dem Text und bleibt auf dem Bildschirm.
fn name_place(app: &App) -> Option<Rect> {
    let (path, desk) = (app.renaming.as_ref()?, app.desk.as_ref()?);
    let at = (0..desk.places.len()).find(|&at| app.pane().at(at).is_some_and(|entry| entry.path == *path))?;
    let text = String::from_utf16_lossy(&unsafe { window_text(app.fields[RENAME]) });
    let (x, y) = desk.places[at];
    let width = (NORMAL.width(&text, 13) + 20).clamp(60, 320);
    let work = desk.screens.get(desk.screen_at((x, y)))?.work;
    let left = (x + (CELL.0 - width) / 2).min(work[2] - width - 2).max(work[0] + 2);
    Some(Rect::sized(left, y + 60, width, 25))
}
/// Größe der Karte für Fortschritt, Frage oder Fehler, `None` = nichts zu zeigen
fn card_size(app: &App) -> Option<(i32, i32)> {
    match app.overlay() {
        Some(Overlay::Question) => Some((540, 262)),
        Some(Overlay::Locked) => Some((view::LOCKED_WIDTH, app.locked_height())),
        Some(Overlay::Packing) => Some((view::PACKING_WIDTH, app.packing_height())),
        Some(Overlay::Report) => Some((560, app.report_height())),
        _ => app.job.as_ref().filter(|_| app.desk.as_ref().is_some_and(|desk| unsafe { GetTickCount64() } - desk.since > SHORT)).map(|_| app.job_card()),
    }
}
unsafe fn show_card(window: u64, card: u64) {
    let Some(app) = app(window) else { return };
    let Some((width, height)) = card_size(app) else {
        ShowWindow(card, 0);
        return;
    };
    let old = size(card);
    let shown = style(card) & 0x1000_0000 != 0;
    if !shown || (old.width(), old.height()) != (width, height) {
        let mut point = grafik::Point::default();
        GetCursorPos(&mut point);
        ScreenToClient(window, &mut point);
        let (x, y) = app.desk.as_ref().map_or((0, 0), |desk| desk.corner);
        let work = app.desk.as_ref().and_then(|desk| desk.screens.get(desk.screen_at((point.x - CELL.0 / 2, point.y - CELL.1 / 2)))).map_or([0, 0, 1024, 700], |one| one.work);
        // Der Rahmen kommt dazu: WS_CAPTION, WS_SYSMENU
        let (wide, high) = (width + 2 * GetSystemMetrics(7), height + 2 * GetSystemMetrics(8) + GetSystemMetrics(4));
        let ask = app.overlay().is_some();
        SetWindowPos(card, 0, x + (work[0] + work[2] - wide) / 2, y + (work[1] + work[3] - high) / 2, wide, high, if ask { 0x44 } else { 0x54 });
        let inner = size(card);
        if (inner.width(), inner.height()) != (width, height) {
            SetWindowPos(card, 0, 0, 0, wide + width - inner.width(), high + height - inner.height(), 0x16);
        }
        if ask {
            SetForegroundWindow(card);
            SetFocus(card);
        }
    }
    for (which, _) in ON_CARD {
        let place = app.card_place(size(card), which);
        let area = place.unwrap_or_default();
        SetWindowPos(app.fields[which], 0, area.left, area.top, area.width(), area.height(), if place.is_some() { 0x54 } else { 0x97 });
    }
    repaint(card);
}
/// Während etwas läuft oder gezogen wird, schaut das Fenster öfter nach, sonst schläft es ganz.
pub unsafe fn tick(window: u64) {
    let Some(app) = app(window) else { return };
    let running = jobs::state().is_some();
    if let Some(desk) = &mut app.desk {
        if running && app.job.is_none() {
            desk.since = GetTickCount64();
        }
    }
    if running || matches!(app.drag, Drag::Files { .. }) {
        SetTimer(window, TICK, 80, 0);
    } else {
        KillTimer(window, TICK);
    }
}
/// Der neue Platz für alles Ausgewählte, nachdem es um so viel gezogen wurde
pub fn move_by(app: &mut App, by: (i32, i32)) {
    let Some(mut desk) = app.desk.take() else { return };
    let pane = app.pane();
    let chosen = |at: &usize| pane.at(*at).is_some_and(|entry| entry.selected);
    let all = 0..desk.places.len().min(pane.shown.len());
    let mut taken: Vec<Spot> = all.clone().filter(|at| !chosen(at)).map(|at| desk.places[at]).collect();
    for at in all.filter(chosen) {
        let wish = (desk.places[at].0 + by.0, desk.places[at].1 + by.1);
        let Some(work) = desk.screens.get(desk.screen_at(wish)).map(|one| one.work) else { continue };
        let spot = spots::place(work, Some(wish), &taken);
        taken.push(spot);
        if let Some(entry) = pane.at(at) {
            desk.remember(key(pane.place.folder(), entry), spot);
        }
    }
    app.desk = Some(desk);
}
/// Was gleich ankommt, landet dort, wo losgelassen wurde.
pub fn aim(app: &mut App, spot: Option<Spot>) {
    if let Some(desk) = &mut app.desk {
        desk.aim = spot.map(|(x, y)| (x - CELL.0 / 2, y - CELL.1 / 2));
    }
}
/// Ein umbenanntes Symbol bleibt, wo es war.
pub fn renamed(app: &mut App, old: &Path, new: &Path) {
    let Some(mut desk) = app.desk.take() else { return };
    let home = app.pane().place.folder();
    if let Some(entry) = app.pane().entries.iter().find(|entry| entry.path == *old) {
        let after = Entry { name: name(new).to_vec(), path: new.clone(), ..entry.clone() };
        let (from, to) = (key(home, entry), key(home, &after));
        if let Some(value) = desk.spots.remove(&from).filter(|_| from != to) {
            store::remove(SPOTS_KEY, &from);
            store::set_number(SPOTS_KEY, &to, value);
            desk.spots.insert(to, value);
        } else if from == to {
            desk.spots = store::numbers(SPOTS_KEY).into_iter().collect();
        }
    }
    app.desk = Some(desk);
}
/// Klick mit Umschalt: alles, was zwischen dem Anfang und hier liegt
pub fn choose(app: &mut App, at: usize, add: bool, range: bool) {
    let area = app.desk.as_ref().filter(|_| range).and_then(|desk| {
        let place = |at: usize| desk.places.get(at).map(|&(x, y)| Rect::sized(x, y, CELL.0, CELL.1));
        let area = place(app.pane().anchor)?.join(&place(at)?);
        Some((0..desk.places.len()).map(|at| place(at).is_some_and(|one| !one.meet(&area).is_empty())).collect::<Vec<bool>>())
    });
    let pane = app.pane_mut();
    match area {
        Some(inside) => {
            pane.select(|at, old| inside.get(at) == Some(&true) || add && old);
            pane.cursor = at;
        }
        None => pane.choose(at, add, false),
    }
}
/// Was der Rahmen berührt
pub fn band(app: &mut App, area: Rect) {
    let Some(desk) = app.desk.take() else { return };
    app.pane_mut().select(|at, _| desk.places.get(at).is_some_and(|&(x, y)| !Rect::sized(x, y, CELL.0, CELL.1).meet(&area).is_empty()));
    app.desk = Some(desk);
}
pub unsafe fn walk(window: u64, code: u32, keep: bool, range: bool) {
    let Some(app) = app(window) else { return };
    let Some(places) = app.desk.as_ref().map(|desk| desk.places.clone()).filter(|places| !places.is_empty()) else { return };
    let pane = app.pane();
    let at = pane.cursor.min(places.len() - 1);
    let fresh = pane.selected().next().is_none() && !keep;
    let next = match code {
        0x25..=0x28 if fresh => at,
        0x25 => spots::next(&places, at, (-1, 0)),
        0x26 => spots::next(&places, at, (0, -1)),
        0x27 => spots::next(&places, at, (1, 0)),
        0x28 => spots::next(&places, at, (0, 1)),
        // Bild auf und Pos1 zum ersten, Bild ab und Ende zum letzten, Spalte für Spalte gezählt
        _ => {
            let order = |&at: &usize| places[at];
            let all = 0..places.len();
            if matches!(code, 0x21 | 0x24) { all.min_by_key(order) } else { all.max_by_key(order) }.unwrap_or(0)
        }
    };
    if keep && !range {
        app.pane_mut().cursor = next;
    } else {
        choose(app, next, false, range);
    }
    app.keys = true;
    self::update(window);
}
/// Rechtsklick auf die leere Fläche: Das Menü des Schreibtischs zeigt der Kernel.
pub unsafe fn menu(window: u64) {
    NyuBackdrop(number(window), BACKDROP_MENU, null(), &mut 0);
}
/// Was auf dem Schreibtisch geht. Tabs, Ansichten und Vorschau gibt es dort nicht.
pub fn allows(action: Action) -> bool {
    matches!(action, Action::Label(_) | Action::Row(..) | Action::Space(_) | Action::Open | Action::OpenWith | Action::Copy | Action::Cut | Action::Paste | Action::CopyPath | Action::Rename
        | Action::Delete | Action::Destroy | Action::Undo | Action::NewFolder | Action::NewFile | Action::Fresh(_) | Action::Templates | Action::Refresh | Action::SelectAll | Action::Invert | Action::Empty
        | Action::PasteInto | Action::Zip | Action::Resize | Action::Extract | Action::Link | Action::Console | Action::RunAsAdmin | Action::RunAsAgent | Action::Properties | Action::With(_) | Action::Send(_) | Action::Extra(_)
        | Action::NewWindow | Action::Pause | Action::Stop | Action::Unfold | Action::Answer(_) | Action::All | Action::Secret | Action::ShowSecret | Action::KeepSecret | Action::Unlock | Action::LeaveLocked | Action::PackWith | Action::PackName | Action::PackAgain | Action::PackSeven(_) | Action::PackLocked | Action::PackNames | Action::PackGo | Action::PackLeave | Action::Close | Action::Again | Action::Admin)
}

unsafe extern "system" fn name_proc(window: u64, message: u32, first: u64, second: i64) -> i64 {
    let desk = GetWindowLongPtrW(window, -21) as u64;
    match message {
        0x14 => return 1,
        0xf => {
            let mut info = Paint::default();
            let dc = BeginPaint(window, &mut info);
            let area = size(window);
            let border = ui::color(grafik::theme::ACCENT);
            fill(dc, &area, border);
            fill(dc, &area.grown(-2), ui::color(grafik::theme::SURFACE));
            EndPaint(window, &info);
        }
        // EN_CHANGE: Das Feld wächst mit.
        0x111 if first >> 16 == 0x300 => {
            if app(desk).is_some_and(|app| app.renaming.is_some()) {
                self::update(desk);
            }
        }
        // EN_KILLFOCUS: Ein Klick woandershin übernimmt den Namen. Geht er nicht, bleibt der alte.
        0x111 if first >> 16 == 0x200 => {
            if !finish_rename(desk) {
                if let Some(app) = app(desk) {
                    app.renaming = None;
                }
            }
            self::update(desk);
        }
        _ => return DefWindowProcW(window, message, first, second),
    }
    0
}
unsafe extern "system" fn card_proc(window: u64, message: u32, first: u64, second: i64) -> i64 {
    let desk = GetWindowLongPtrW(window, -21) as u64;
    let Some(app) = app(desk) else { return DefWindowProcW(window, message, first, second) };
    let hit = |app: &App| app.card_view(size(window), 0).items.into_iter().find(|item| item.0.contains(low(second), high(second))).map(|item| item.1).filter(|&action| action != Action::Nothing);
    match message {
        0x14 => return 1,
        0xf => paint_with(window, |client, dc| drop(app.card_view(client, dc))),
        // Schließen heißt abbrechen oder zur Kenntnis genommen.
        0x10 => act(desk, match app.overlay() {
            Some(Overlay::Question) => Action::Answer(3),
            Some(Overlay::Locked) => Action::LeaveLocked,
            Some(Overlay::Packing) => Action::PackLeave,
            Some(_) => Action::Close,
            None => Action::Stop,
        }),
        0x100 if app.overlay().is_some() => overlay_key(desk, first as u32),
        0x111 if on_card(first) => secret_told(desk, first, first >> 16),
        0x200 => {
            let hot = hit(app);
            if app.hot != hot {
                app.hot = hot;
                TrackMouseEvent(&Track { size: size_of::<Track>() as u32, flags: 2, window: window as nt::Word, time: 0 });
                repaint(window);
            }
            SetCursor(LoadCursorW(0, if hot.is_none() { 32512 } else { 32649 } as *const u16));
        }
        0x2a3 => {
            app.hot = None;
            repaint(window);
        }
        0x201 => app.pressed = hit(app),
        0x202 => {
            let hit = hit(app);
            if let Some(action) = app.pressed.take().filter(|&action| hit == Some(action)) {
                app.focus = action;
                act(desk, action);
            }
        }
        _ => return DefWindowProcW(window, message, first, second),
    }
    0
}
/// Läuft, bis der Benutzer sich abmeldet.
pub unsafe fn run(module: u64) -> u32 {
    let class = |name: &str, proc: Proc, style: u32| {
        let name = wide(name);
        RegisterClassExW(&Class { size: size_of::<Class>() as u32, style, proc, class_extra: 0, window_extra: 0, instance: module as nt::Word, icon: LoadImageW(module, 1 as *const u16, 1, 32, 32, 0) as nt::Word,
            cursor: LoadCursorW(0, 32512 as *const u16) as nt::Word, background: 0, menu: null(), name: name.as_ptr(), small_icon: LoadImageW(module, 1 as *const u16, 1, 16, 16, 0) as nt::Word });
    };
    class(CLASS, proc, 8);
    class(NAME_CLASS, name_proc, 0);
    class(CARD_CLASS, card_proc, 0);
    // WS_POPUP
    let window = CreateWindowExW(NO_IMAGE, wide(CLASS).as_ptr(), wide("Schreibtisch").as_ptr(), 0x8000_0000, 0, 0, 1, 1, 0, 0, module, 0);
    if window == 0 || NyuBackdrop(number(window), BACKDROP_BE, null(), &mut 0) != nt::Status::SUCCESS {
        return 5; // ERROR_ACCESS_DENIED
    }
    let naming = CreateWindowExW(0, wide(NAME_CLASS).as_ptr(), null(), 0x8000_0000, 0, 0, 100, 25, window, 0, module, 0);
    let card = CreateWindowExW(0, wide(CARD_CLASS).as_ptr(), wide(NAME).as_ptr(), 0x82c8_0000, 0, 0, 460, 100, 0, 0, module, 0);
    for one in [naming, card] {
        SetWindowLongPtrW(one, -21, window as i64);
    }
    // WS_CHILD, WS_VISIBLE, ES_AUTOHSCROLL
    let field = CreateWindowExW(0, wide("EDIT").as_ptr(), null(), 0x5000_0080, 5, 3, 90, 19, naming, 10 + RENAME as u64, 0, 0);
    SendMessageW(field, 0x30, font(13, 400), 0);
    SendMessageW(field, 0xc5, 255, 0);
    // Gemerkte Netzlaufwerke stehen nach dem Anmelden wieder da. Ins Netz geht dabei noch nichts.
    disk::spawn(Box::new(|| _ = disk::WNetRestoreConnectionW(0, null())));
    let Some(app) = app(window) else { return 1 };
    app.fields[RENAME] = field;
    for (which, _) in ON_CARD {
        app.fields[which] = card_field(card, which);
    }
    let typing = app.fields;
    let mut desk = Desk::new();
    (desk.naming, desk.card) = (naming, card);
    desk.look_around(window);
    app.desk = Some(desk);
    let home = Place::Folder(shell::special(0x10).unwrap_or_default());
    app.pane_mut().desk = true;
    enter(window, home, 0);
    // Zeigen, ohne etwas anderes nach hinten zu schieben: SW_SHOWNA
    ShowWindow(window, 8);
    let mut message = [0; 6];
    loop {
        while PeekMessageW(&mut message, 0, 0, 0, 1) != 0 {
            if message[1] as u32 == 0x12 {
                return 0;
            }
            if message[1] as u32 == 0x100 && message[0] != 0 && typing.contains(&message[0]) && field_key(window, message[0], message[2] as u32) {
                continue;
            }
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        let Some(app) = self::app(window) else { return 0 };
        // Solange gelesen wird, meldet sich der Ordner gleich von selbst.
        let watches: Vec<nt::Word> = if app.pane().loading { Vec::new() } else { app.pane().watches().map(|watch| watch as nt::Word).collect() };
        // QS_ALLINPUT
        if (MsgWaitForMultipleObjects(watches.len() as u32, watches.as_ptr(), 0, u32::MAX, 0x4ff) as usize) < watches.len() {
            ticked(window);
        }
    }
}
/// Sagt Programmen von Windows, ob es dunkel ist: Browser lesen das hier und geben es an Webseiten weiter.
pub unsafe fn tell_shade() {
    const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
    let light = u32::from(ui::screen()[26] < grafik::shade::TURN || store::number(SHADE_KEY, SHADE_BROWSERS) == Some(0));
    let names = ["AppsUseLightTheme", "SystemUsesLightTheme"];
    if names.iter().any(|name| store::number(KEY, name) != Some(light)) && names.iter().all(|name| store::set_number(KEY, name, light)) {
        NyuSetOption(OPTION_SHADE_TELL, 0);
    }
}
/// Auflösung, Darstellungsgröße, Taskleiste oder Hintergrundbild sind anders. Mit `fresh` ist die Fläche danach leer.
pub unsafe fn changed(window: u64, fresh: bool) {
    let Some(app) = app(window) else { return };
    if let Some(desk) = &mut app.desk {
        desk.look_around(window);
        tell_shade();
        if fresh {
            desk.drawn.clear();
            desk.band = Rect::default();
        }
    }
    self::update(window);
}
/// Größe in Worten für den Stapel am Zeiger, von Ordnern steht sie nicht da.
pub fn note(app: &App) -> String {
    let pane = app.pane();
    let count = pane.selected().count();
    let folders = pane.selected().any(|entry| entry.folder && entry.from.is_none());
    let bytes = ordner::names::size(pane.selected().map(|entry| entry.size).sum());
    if pane.only().is_some_and(|entry| entry.link.is_some()) {
        return "Verknüpfung".into();
    }
    match (count, folders) {
        (1, true) => pane.selected().find(|entry| !entry.is_bin()).map_or(String::new(), |_| "Ordner".to_string()),
        (1, false) => bytes,
        (_, true) => format!("und {} weitere", ordner::names::number(count as u64 - 1)),
        _ => format!("und {} weitere, {bytes}", ordner::names::number(count as u64 - 1)),
    }
}
/// Hängt die gezogenen Dateien an den Zeiger. `tilt` in Zehntelgrad
/// Am Zeiger hängt nichts mehr.
pub unsafe fn carry_nothing(window: u64) {
    if let Some(app) = app(window) {
        app.carried = None;
    }
    NyuSetCarried(number(window), null(), &[0; 4]);
}
pub unsafe fn carry(window: u64, note: String, tilt: i32) {
    let Some(app) = app(window) else { return };
    if app.carried.as_ref().is_some_and(|old| old.0 == note && old.1 == tilt) {
        return;
    }
    let (image, corner) = layer::stack(app, &note, tilt.into());
    app.carried = Some((note, tilt));
    NyuSetCarried(number(window), image.pixels.as_ptr(), &[image.width, image.height, corner.0, corner.1]);
}
