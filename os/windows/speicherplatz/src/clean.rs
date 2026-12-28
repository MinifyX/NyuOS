// SPDX-License-Identifier: GPL-2.0-or-later
//! „Aufräumen“: temporäre Dateien, Altes im Papierkorb, Zwischenspeicher der Browser und alte Installationsdateien. Was weg kann, entscheidet
//! `ordner::clean`, hier stehen die Orte und die Ansicht. Mit `AUTO` läuft es ohne Fenster nach den Einstellungen des Benutzers.
use crate::{disk::{self, thread}, page::{self, amount}, store, ui::{tint, Font, Ui, CENTER, LEFT, RIGHT}, *};
use alloc::{boxed::Box, vec};
use client::{last_error, Found, NO_HANDLE};
use grafik::{readable, stroke, theme::*, Canvas};
use nt::space::KEY;
use ordner::{clean::{self, Disk, Entry, Plan, Rest, DAY, SETUP_DAYS, TEMP_DAYS}, names::join, Path};
use papierkorb::ended;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetSystemTimeAsFileTime(now: *mut nt::Full);
    fn FileTimeToLocalFileTime(time: *const nt::Full, local: *mut nt::Full) -> i32;
    fn FileTimeToSystemTime(time: *const nt::Full, parts: *mut [u16; 8]) -> i32;
}
#[bridge::import]
#[link(name = "shell32", kind = "raw-dylib")]
extern "system" {
    fn SHGetKnownFolderPath(folder: *const [u8; 16], flags: u32, token: u64, path: *mut *mut u16) -> i32;
}
#[bridge::import]
#[link(name = "ole32", kind = "raw-dylib")]
extern "system" {
    fn CoTaskMemFree(memory: *mut u16);
}

/// Damit startet der Kernel das Programm, wenn es von selbst aufräumen soll.
pub const AUTO: &str = "/von-selbst";
/// Öffnet diese Ansicht, dahinter kann das Laufwerk stehen.
pub const OPEN: &str = "/aufraeumen";
/// Fertig gesucht, dabei steht das Gefundene.
pub const FOUND: u32 = 0x8005;
/// Fertig gelöscht, dabei steht wie viel.
pub const ERASED: u32 = 0x8006;

const GROUP: i32 = 66;
const ITEM: i32 = 34;
const EDGE: i32 = 24;
/// So viele zeigt eine aufgeklappte Gruppe zuerst.
const FEW: usize = 5;
/// Mehr Zeilen helfen niemandem. Die größten stehen vorn, angekreuzt sind alle zusammen.
const MANY: usize = 300;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Temp,
    Bin,
    Browsers,
    Setups,
}
const KINDS: [Kind; 4] = [Kind::Temp, Kind::Bin, Kind::Browsers, Kind::Setups];
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Do {
    /// Zwischen den Ordnern und dieser Ansicht wechseln
    Show(bool),
    /// Eine ganze Gruppe ankreuzen
    Group(usize),
    Item(usize, usize),
    Unfold(usize),
    More(usize),
    Search,
    Erase,
}
#[derive(Clone)]
pub struct Thing {
    rest: Rest,
    name: String,
    on: bool,
}
pub struct Group {
    kind: Kind,
    things: Vec<Thing>,
    open: bool,
    all: bool,
}
impl Group {
    fn count(&self) -> usize {
        self.things.iter().filter(|thing| thing.on).count()
    }
    fn size(&self) -> u64 {
        self.things.iter().map(|thing| thing.rest.size).sum()
    }
    fn shown(&self) -> usize {
        self.things.len().min(if self.all { MANY } else { FEW })
    }
}
#[derive(Default)]
pub struct State {
    pub on: bool,
    groups: Vec<Group>,
    /// Sucht oder löscht gerade.
    busy: Option<bool>,
    /// Welche Suche gilt
    turn: u64,
    /// Was zuletzt gelöscht wurde: Bytes und wie viele Einträge blieben
    done: Option<(u64, usize)>,
}
impl State {
    fn chosen(&self) -> u64 {
        self.groups.iter().flat_map(|group| &group.things).filter(|thing| thing.on).map(|thing| thing.rest.size).sum()
    }
    fn any(&self) -> bool {
        self.groups.iter().any(|group| group.count() > 0)
    }
}

struct Real;
impl Disk for Real {
    fn list(&mut self, folder: &[u16]) -> Option<Vec<Entry>> {
        unsafe {
            let mut found = Found::EMPTY;
            let search = FindFirstFileW(ended(&join(folder, &[42])).as_ptr(), &mut found);
            if search == NO_HANDLE {
                return None;
            }
            let mut all = Vec::new();
            loop {
                if !matches!(found.name(), [46] | [46, 46]) {
                    let time = |at: usize| u64::from(found.times[at + 1]) << 32 | u64::from(found.times[at]);
                    all.push(Entry { name: found.name().to_vec(), folder: found.attributes & 0x10 != 0, link: found.attributes & 0x400 != 0, size: papierkorb::size_of(&found),
                        time: time(0).max(time(4)) });
                }
                if FindNextFileW(search, &mut found) == 0 {
                    break;
                }
            }
            // ERROR_NO_MORE_FILES, sonst fehlt vielleicht etwas Neues.
            let whole = last_error() == 18;
            FindClose(search);
            whole.then_some(all)
        }
    }
    fn is_free(&mut self, file: &[u16]) -> bool {
        // DELETE, mit niemandem geteilt, FILE_FLAG_OPEN_REPARSE_POINT
        let handle = unsafe { CreateFileW(ended(file).as_ptr(), 0x1_0000, 0, 0, 3, 0x20_0000, 0) };
        if handle == NO_HANDLE {
            return false;
        }
        unsafe { CloseHandle(handle) };
        true
    }
    fn remove(&mut self, path: &[u16], folder: bool) -> bool {
        unsafe { if folder { RemoveDirectoryW(ended(path).as_ptr()) != 0 } else { DeleteFileW(ended(path).as_ptr()) != 0 } }
    }
}
fn now() -> u64 {
    let mut now = 0;
    unsafe { GetSystemTimeAsFileTime(&mut now) };
    now
}
fn variable(name: &str) -> Option<Path> {
    let mut path = [0u16; 1024];
    let length = unsafe { GetEnvironmentVariableW(wide(name).as_ptr(), path.as_mut_ptr(), 1024) } as usize;
    (4..1024).contains(&length).then(|| path[..length].to_vec())
}
fn downloads() -> Option<Path> {
    // FOLDERID_Downloads
    const ID: [u8; 16] = [0x90, 0xe2, 0x4d, 0x37, 0x3f, 0x12, 0x65, 0x45, 0x91, 0x64, 0x39, 0xc4, 0x92, 0x5e, 0x46, 0x7b];
    unsafe {
        let mut found = core::ptr::null_mut();
        if SHGetKnownFolderPath(&ID, 0, 0, &mut found) != 0 {
            return None;
        }
        let path = base::text::slice(found).to_vec();
        CoTaskMemFree(found);
        Some(path)
    }
}
/// Der eigene Ordner für Temporäres. Zeigt `TEMP` woandershin, etwa auf eigene Dateien, wird dort nichts gelöscht.
fn temp() -> Option<Path> {
    let own = join(&variable("LOCALAPPDATA")?, &units("Temp"));
    variable("TEMP").filter(|path| ordner::names::same(path, &own))
}
/// Zwischenspeicher aller Browser, die gerade nicht laufen: ihr Name und ihre Ordner
fn caches() -> Vec<(String, Path)> {
    let (Some(local), Some(roaming)) = (variable("LOCALAPPDATA"), variable("APPDATA")) else { return Vec::new() };
    let mut all = Vec::new();
    let folders = |path: &Path| Real.list(path).unwrap_or_default().into_iter().filter(|entry| entry.folder && !entry.link).map(|entry| entry.name).collect::<Vec<_>>();
    let exists = |path: &Path| unsafe { GetFileAttributesW(ended(path).as_ptr()) } != u32::MAX;
    let profiles = units(r"Mozilla\Firefox\Profiles");
    for name in folders(&join(&local, &profiles)) {
        // Die Sperre liegt beim Profil. Läuft Firefox, hält er sie offen.
        let lock = join(&join(&join(&roaming, &profiles), &name), &units("parent.lock"));
        if !exists(&lock) || Real.is_free(&lock) {
            all.push((String::from("Firefox"), join(&join(&join(&local, &profiles), &name), &units("cache2"))));
        }
    }
    for (title, data) in [("Chrome", r"Google\Chrome\User Data"), ("Edge", r"Microsoft\Edge\User Data"), ("Brave", r"BraveSoftware\Brave-Browser\User Data"), ("Chromium", r"Chromium\User Data")] {
        let data = join(&local, &units(data));
        // Diese Datei gibt es nur, solange er läuft. Nach einem Absturz bleibt sie liegen, ist aber frei.
        let lock = join(&data, &units("lockfile"));
        if exists(&lock) && !Real.is_free(&lock) {
            continue;
        }
        for profile in folders(&data) {
            all.extend(["Cache", "Code Cache", "GPUCache"].map(|name| (String::from(title), join(&join(&data, &profile), &units(name)))));
        }
    }
    all.retain(|one| exists(&one.1));
    all
}
/// Bis zu welcher Zeit etwas aus dieser Gruppe als alt gilt
fn limit(kind: Kind, days: u32) -> u64 {
    match kind {
        Kind::Temp => now().saturating_sub(TEMP_DAYS * DAY),
        Kind::Bin => now().saturating_sub(u64::from(days) * DAY),
        Kind::Setups => now().saturating_sub(SETUP_DAYS * DAY),
        Kind::Browsers => u64::MAX,
    }
}
/// Sucht auf einem Laufwerk, oder ohne `drive` auf allen.
fn find(kind: Kind, drive: Option<u16>, days: u32) -> Vec<Thing> {
    let limit = limit(kind, days);
    let here = |path: &Path| drive.is_none_or(|drive| path.first().is_some_and(|&unit| (unit as u8).to_ascii_uppercase() == drive as u8));
    let named = |rest: Rest| Thing { name: text(ordner::names::name(&rest.path)), rest, on: true };
    match kind {
        Kind::Temp => temp().filter(here).map(|folder| clean::old(&mut Real, &folder, limit, |_| true).into_iter().map(named).collect()).unwrap_or_default(),
        Kind::Setups => downloads().filter(here).map(|folder| clean::old(&mut Real, &folder, limit, clean::is_setup).into_iter().map(|rest| Thing { on: false, ..named(rest) }).collect()).unwrap_or_default(),
        Kind::Browsers => caches().into_iter().filter(|cache| here(&cache.1)).filter_map(|(browser, path)| {
            let (name, parent) = (ordner::names::name(&path).to_vec(), ordner::names::parent(&path)?);
            let rest = clean::old(&mut Real, &parent, limit, |entry| entry.folder && entry.name == name).pop()?;
            (rest.files > 0).then(|| Thing { name: browser, rest, on: false })
        }).collect(),
        Kind::Bin => {
            let mut all: Vec<Thing> = unsafe { papierkorb::items() }.into_iter().filter(|item| item.when <= limit && here(&item.now)).map(|item| {
                Thing { name: text(ordner::names::name(&item.from)), rest: Rest { path: item.now, folder: item.folder, size: item.size, files: 1, time: item.when }, on: true }
            }).collect();
            all.sort_by_key(|thing| core::cmp::Reverse(thing.rest.size));
            all
        }
    }
}
/// Löscht einen Eintrag, wenn die Gründe dafür noch gelten. Liefert Bytes und Zahl der Dateien.
fn erase(kind: Kind, rest: &Rest, days: u32) -> (u64, u32) {
    let limit = limit(kind, days);
    match kind {
        Kind::Bin => match unsafe { papierkorb::find(&rest.path) } {
            Some(item) if item.when <= limit && unsafe { item.destroy() }.is_ok() => (item.size, 1),
            _ => (0, 0),
        },
        // Seit der Suche kann jemand den Browser geöffnet haben.
        Kind::Browsers if !caches().iter().any(|cache| cache.1 == rest.path) => (0, 0),
        _ => clean::erase(&mut Real, rest, limit),
    }
}
/// Räumt ohne Fenster auf und schreibt auf, was es war. Der Kernel macht daraus eine Mitteilung.
pub fn alone() {
    let plan = Plan::read(&store::lines(KEY, Plan::NAME));
    let mut sums = [(0u64, 0u32); 3];
    for (sum, (kind, on)) in sums.iter_mut().zip([(Kind::Temp, plan.temp), (Kind::Bin, plan.bin), (Kind::Browsers, plan.browsers)]) {
        for thing in if on { find(kind, None, plan.days) } else { Vec::new() } {
            let (size, files) = erase(kind, &thing.rest, plan.days);
            *sum = (sum.0 + size, sum.1 + files);
        }
    }
    if sums.iter().any(|sum| sum.1 > 0) {
        let lines: Vec<String> = sums.iter().map(|(size, files)| format!("{size} {files}")).collect();
        store::set_lines(KEY, nt::space::CLEANED, &lines);
    }
}

unsafe extern "system" fn search_work(argument: u64) -> u32 {
    let (window, turn, drive) = *Box::from_raw(argument as *mut (u64, u64, u16));
    let days = Plan::read(&store::lines(KEY, Plan::NAME)).days;
    let groups: Vec<(Kind, Vec<Thing>)> = KINDS.iter().map(|&kind| (kind, find(kind, Some(drive), days))).collect();
    let groups = Box::into_raw(Box::new(groups));
    if PostMessageW(window, FOUND, turn, groups as i64) == 0 {
        drop(Box::from_raw(groups));
    }
    0
}
unsafe extern "system" fn erase_work(argument: u64) -> u32 {
    let (window, all) = *Box::from_raw(argument as *mut (u64, Vec<(Kind, Rest)>));
    let days = Plan::read(&store::lines(KEY, Plan::NAME)).days;
    let (mut size, mut left) = (0, 0);
    for (kind, rest) in &all {
        let (gone, files) = erase(*kind, rest, days);
        size += gone;
        left += i64::from(files == 0);
    }
    PostMessageW(window, ERASED, size, left);
    0
}
unsafe fn wait(window: u64, app: &mut App, erases: bool) {
    app.clean.busy = Some(erases);
    SetTimer(window, TICK, 16, 0);
}
pub unsafe fn search(window: u64) {
    let Some(app) = app(window).filter(|app| app.clean.busy != Some(true)) else { return };
    let Some(letter) = app.drive().map(|drive| drive.letter) else { return };
    app.clean.turn += 1;
    app.clean.groups.clear();
    wait(window, app, false);
    if !thread(search_work, (window, app.clean.turn, u16::from(letter))) {
        app.clean.busy = None;
    }
}
pub unsafe fn found(window: u64, turn: u64, groups: *mut Vec<(Kind, Vec<Thing>)>) {
    let groups = *Box::from_raw(groups);
    let Some(app) = app(window).filter(|app| app.clean.turn == turn) else { return };
    app.clean.busy = None;
    app.clean.groups = groups.into_iter().filter(|group| !group.1.is_empty()).map(|(kind, things)| Group { kind, things, open: false, all: false }).collect();
    // Nach dem Aufräumen steht hier nur noch, was nicht weg sollte oder nicht ging.
    if app.clean.done.is_some() {
        app.clean.groups.iter_mut().flat_map(|group| &mut group.things).for_each(|thing| thing.on = false);
    }
    update(window);
}
pub unsafe fn erased(window: u64, size: u64, left: i64) {
    let Some(app) = app(window) else { return };
    app.clean.busy = None;
    app.clean.done = Some((size, left as usize));
    let letter = app.drive().map(|drive| drive.letter);
    app.drives = disk::drives();
    app.chosen = app.drives.iter().position(|drive| Some(drive.letter) == letter).unwrap_or(0);
    search(window);
    update(window);
}
pub unsafe fn act(window: u64, what: Do) {
    let Some(app) = app(window) else { return };
    match what {
        Do::Show(on) => {
            app.clean.on = on;
            app.scroll = [0; 2];
            if on {
                app.clean.done = None;
                search(window);
            } else {
                // Hier kann inzwischen viel gelöscht sein.
                app.count(window, true);
                app.refresh();
            }
        }
        Do::Search => {
            app.clean.done = None;
            search(window);
        }
        _ if app.clean.busy.is_some() => {}
        Do::Group(at) => {
            if let Some(group) = app.clean.groups.get_mut(at) {
                let on = group.count() < group.things.len();
                group.things.iter_mut().for_each(|thing| thing.on = on);
            }
        }
        Do::Item(at, inner) => {
            if let Some(thing) = app.clean.groups.get_mut(at).and_then(|group| group.things.get_mut(inner)) {
                thing.on = !thing.on;
            }
        }
        Do::Unfold(at) => {
            if let Some(group) = app.clean.groups.get_mut(at) {
                group.open = !group.open;
            }
        }
        Do::More(at) => {
            if let Some(group) = app.clean.groups.get_mut(at) {
                group.all = true;
            }
        }
        Do::Erase => {
            let all: Vec<(Kind, Rest)> = app.clean.groups.iter().flat_map(|group| group.things.iter().filter(|thing| thing.on).map(|thing| (group.kind, thing.rest.clone()))).collect();
            let setups = all.iter().filter(|one| one.0 == Kind::Setups).count();
            // Nur diese hat jemand selbst dorthin gelegt.
            if setups > 0 {
                let what = if setups == 1 { "eine Installationsdatei".into() } else { format!("{setups} Installationsdateien") };
                let question = format!("Auch {what} aus „Downloads“ endgültig löschen?\n\nZurückholen lässt sich das nicht.");
                // MB_YESNO, MB_ICONWARNING, MB_DEFBUTTON2
                if MessageBoxW(window, wide(&question).as_ptr(), wide(NAME).as_ptr(), 0x134) != 6 {
                    return;
                }
            }
            let Some(app) = crate::app(window).filter(|app| !all.is_empty() && app.clean.busy.is_none()) else { return };
            wait(window, app, true);
            if !thread(erase_work, (window, all)) {
                app.clean.busy = None;
            }
        }
    }
}
pub fn is_busy(app: &App) -> bool {
    app.clean.on && app.clean.busy.is_some()
}

#[derive(Clone, Copy)]
enum Row {
    Group(usize),
    Item(usize, usize),
    More(usize),
}
fn rows(app: &App) -> Vec<(i32, i32, Row)> {
    let (mut all, mut top) = (Vec::new(), 0);
    let mut add = |height: i32, row: Row| {
        all.push((top, height, row));
        top += height;
    };
    for (at, group) in app.clean.groups.iter().enumerate() {
        add(GROUP, Row::Group(at));
        if group.open {
            (0..group.shown()).for_each(|inner| add(ITEM, Row::Item(at, inner)));
            if group.shown() < group.things.len() {
                add(ITEM, Row::More(at));
            }
        }
    }
    all
}
/// Die Liste, kürzer als das Fenster, wenn weniger dasteht
pub fn body(app: &App, client: &Rect) -> Rect {
    let space = Rect::new(EDGE + 1, 193, client.right - EDGE - 1, (client.bottom - 77).max(200));
    let height = rows(app).last().map_or(GROUP, |last| last.0 + last.1);
    Rect { bottom: space.bottom.min(space.top + height), ..space }
}
pub fn most(app: &App, client: &Rect) -> i32 {
    (rows(app).last().map_or(0, |last| last.0 + last.1) - body(app, client).height()).max(0)
}
/// Schiebt so weit, dass die gewählte Zeile zu sehen ist.
pub fn show_focus(app: &mut App, client: &Rect) {
    let focus = app.focus;
    let wanted = rows(app).into_iter().find(|row| match (row.2, focus) {
        (Row::Group(at), Action::Clean(Do::Group(one) | Do::Unfold(one))) | (Row::More(at), Action::Clean(Do::More(one))) => at == one,
        (Row::Item(at, inner), Action::Clean(Do::Item(one, own))) => (at, inner) == (one, own),
        _ => false,
    });
    if let Some((top, height, _)) = wanted {
        app.scroll[0] = app.scroll[0].min(top).max(top + height - body(app, client).height());
    }
}
/// Alles, was der Tabulator erreicht, auch wenn es gerade nicht zu sehen ist
pub fn stops(app: &App) -> Vec<Action> {
    rows(app).into_iter().flat_map(|row| match row.2 {
        Row::Group(at) => vec![Do::Group(at), Do::Unfold(at)],
        Row::Item(at, inner) => vec![Do::Item(at, inner)],
        Row::More(at) => vec![Do::More(at)],
    }).map(Action::Clean).collect()
}
fn day(time: u64) -> String {
    let (mut local, mut parts) = (0, [0u16; 8]);
    let good = unsafe { FileTimeToLocalFileTime(&time, &mut local) != 0 && FileTimeToSystemTime(&local, &mut parts) != 0 };
    if good { format!("{:02}.{:02}.{}", parts[3], parts[1], parts[0]) } else { String::new() }
}
/// Farbe und Linien des Zeichens, in Zwölfteln von zwei Punkten
fn sign(canvas: &mut Canvas, kind: Kind) {
    let (color, lines): (u32, &[&[(i32, i32)]]) = match kind {
        Kind::Temp => (0xe58a2b, &[&[(17, 8), (17, 17), (23, 20)]]),
        Kind::Bin => (0xb07a2a, &[&[(9, 12), (25, 12)], &[(14, 12), (15, 9), (19, 9), (20, 12)], &[(11, 12), (12, 25), (22, 25), (23, 12)]]),
        Kind::Browsers => (0x2f8fe0, &[&[(8, 17), (26, 17)], &[(17, 8), (13, 13), (13, 21), (17, 26)], &[(17, 8), (21, 13), (21, 21), (17, 26)]]),
        Kind::Setups => (0x1f9d76, &[&[(17, 9), (17, 20)], &[(12, 16), (17, 21), (22, 16)], &[(10, 25), (24, 25)]]),
    };
    canvas.rounded(&Rect::sized(0, 0, 34, 34), 9, tint().map_or(color, readable));
    let mut draw = |points: &[(i32, i32)]| {
        points.windows(2).for_each(|two| stroke(canvas, &[(two[0].0 * 256, two[0].1 * 256), (two[1].0 * 256, two[1].1 * 256)], 270, 0xffffff, false));
        points.iter().for_each(|point| canvas.dot((point.0 * 256, point.1 * 256), 270, 0xffffff, 255));
    };
    lines.iter().for_each(|line| draw(line));
    if matches!(kind, Kind::Temp | Kind::Browsers) {
        draw(&[(26, 17), (25, 21), (23, 23), (21, 25), (17, 26), (13, 25), (11, 23), (9, 21), (8, 17), (9, 13), (11, 11), (13, 9), (17, 8), (21, 9), (23, 11), (25, 13), (26, 17)]);
    }
}
/// `half`: Nur ein Teil davon ist angekreuzt.
fn check(ui: &Ui, area: Rect, back: u32, on: bool, half: bool, focus: bool) {
    if focus {
        ui.round(&area.grown(3), 7, back, INK);
    }
    let fill = if on || half { ACCENT } else { SURFACE };
    ui.round(&area, 5, fill, if on || half { ACCENT } else { CONTROL });
    let side = area.width();
    let at = |x: i32, y: i32| (x * side * 256 / 20, y * side * 256 / 20);
    let points = if half { [at(6, 10), at(10, 10), at(14, 10)] } else { [at(5, 10), at(9, 14), at(15, 6)] };
    if on || half {
        ui.picture(area.grown(-2), fill, |canvas| {
            let points = points.map(|(x, y)| (x - 512, y - 512));
            points.windows(2).for_each(|two| stroke(canvas, &[two[0], two[1]], 230, ui::washed(ON_ACCENT), false));
        });
    }
}
fn words(kind: Kind, group: &Group) -> (&'static str, String) {
    let count = |one: &str, more: &str| if group.things.len() == 1 { format!("1 {one}") } else { format!("{} {more}", number(group.things.len() as u64)) };
    match kind {
        Kind::Temp => ("Temporäre Dateien", format!("Seit über {TEMP_DAYS} Tagen unverändert und von keinem Programm geöffnet")),
        Kind::Bin => ("Papierkorb", format!("Schon lange gelöscht, {}", count("Eintrag", "Einträge"))),
        Kind::Browsers => {
            let mut names: Vec<&str> = group.things.iter().map(|thing| &thing.name[..]).collect();
            names.dedup();
            ("Zwischenspeicher der Browser", format!("{}. Seiten laden danach einmal langsamer, Anmeldungen bleiben", names.join(" und ")))
        }
        Kind::Setups => ("Alte Installationsdateien", format!("In „Downloads“, älter als {SETUP_DAYS} Tage. Nur von Hand, nie von selbst")),
    }
}
fn row(ui: &mut Ui, area: Rect, row: Row, first: bool) {
    let state = &ui.app.clean;
    let inner = Rect { left: area.left + 16, right: area.right - 16, ..area };
    if let Row::Group(at) = row {
        let group = &state.groups[at];
        let (count, all) = (group.count(), group.things.len());
        let (tick, fold) = (Action::Clean(Do::Group(at)), Action::Clean(Do::Unfold(at)));
        ui.item(Rect { right: inner.left + 26, ..area }, tick);
        ui.item(area, fold);
        if !ui.draws(&area) {
            return;
        }
        let back = if ui.hot(fold) { CANVAS } else { SURFACE };
        ui.fill(area, back);
        if !first {
            ui.fill(Rect { bottom: area.top + 1, ..inner }, HAIRLINE);
        }
        check(ui, Rect::sized(inner.left, area.top + 23, 20, 20), back, count == all, count > 0 && count < all, ui.focused(tick));
        ui.picture(Rect::sized(inner.left + 34, area.top + 16, 34, 34), back, |canvas| sign(canvas, group.kind));
        if ui.focused(fold) {
            ui.round(&Rect::sized(inner.right - 22, area.top + 21, 24, 24), 6, back, CONTROL);
        }
        ui.arrow(inner.right - 18, area.top + 25, back, group.open);
        let (name, about) = words(group.kind, group);
        let size = Rect::new(inner.right - 110, area.top, inner.right - 30, area.bottom);
        ui.write(Font::Label, size, INK, &amount(group.size()), RIGHT);
        let words = Rect { left: inner.left + 82, right: size.left - 6, ..area };
        ui.write(Font::Label, Rect { top: area.top + 12, bottom: area.top + 34, ..words }, INK, name, LEFT);
        ui.write(Font::Normal, Rect { top: area.top + 34, bottom: area.top + 54, ..words }, MUTED, &about, LEFT);
        return;
    }
    let left = inner.left + 34;
    match row {
        Row::Item(at, own) => {
            let (group, action) = (&state.groups[at], Action::Clean(Do::Item(at, own)));
            let thing = &group.things[own];
            ui.item(area, action);
            if !ui.draws(&area) {
                return;
            }
            let back = if ui.hot(action) { CANVAS } else { SURFACE };
            ui.fill(area, back);
            check(ui, Rect::sized(left, area.top + 8, 18, 18), back, thing.on, false, ui.focused(action));
            let kind = dateiart::Kind::of(&units(&thing.name), thing.rest.folder);
            ui.picture(Rect::sized(left + 30, area.top + 7, 20, 20), back, |canvas| dateiart::draw(canvas, kind, 0, 0, 20, tint()));
            let size = Rect::new(inner.right - 80, area.top, inner.right, area.bottom);
            ui.write(Font::Normal, size, MUTED, &amount(thing.rest.size), RIGHT);
            // Wird es eng, zählt der Name mehr.
            let when = (area.width() >= 560).then(|| Rect { left: size.left - 210, right: size.left, ..area });
            if let Some(when) = when {
                ui.text(when, MUTED, &match group.kind {
                    Kind::Bin => format!("gelöscht am {}", day(thing.rest.time)),
                    Kind::Browsers => text(ordner::names::name(&thing.rest.path)),
                    _ => format!("zuletzt am {}", day(thing.rest.time)),
                });
            }
            ui.text(Rect { left: left + 60, right: when.map_or(size.left, |when| when.left) - 8, ..area }, INK, &thing.name);
        }
        Row::More(at) => {
            let group = &state.groups[at];
            let left_over = group.things.len() - group.shown();
            // Wer schon alles aufgeklappt hat, sieht nur noch die Zahl.
            if group.all {
                ui.text(Rect { left: left + 60, ..inner }, MUTED, &format!("und {} kleinere", number(left_over as u64)));
            } else {
                ui.link(left + 60, area.top + 3, Action::Clean(Do::More(at)), &format!("{} weitere anzeigen", number(left_over as u64)));
            }
        }
        Row::Group(_) => {}
    }
}
/// Alles unter dem Kopf des Fensters
pub fn view(ui: &mut Ui) {
    let (app, client) = (ui.app, ui.client);
    let state = &app.clean;
    let line = |top: i32, height: i32| Rect::sized(EDGE, top, client.right - 2 * EDGE, height);
    let sum: u64 = state.groups.iter().filter(|group| matches!(group.kind, Kind::Temp | Kind::Bin)).map(Group::size).sum();
    let (title, about): (String, String) = match (state.busy, state.done) {
        (Some(true), _) => ("Räumt auf".into(), "Das kann einen Moment dauern.".into()),
        (Some(false), None) => ("Sucht".into(), "Gleich steht hier, was weg kann.".into()),
        (_, Some((size, left))) => (format!("{} aufgeräumt", amount(size)), match left {
            0 => "Was noch dasteht, bleibt, bis du es ankreuzt.".into(),
            1 => "Ein Eintrag ist geblieben, er ist geöffnet, inzwischen geändert oder gesperrt.".into(),
            left => format!("{left} Einträge sind geblieben, sie sind geöffnet, inzwischen geändert oder gesperrt."),
        }),
        _ if state.groups.is_empty() => ("Alles aufgeräumt".into(), "Hier liegt nichts, das weg kann.".into()),
        _ if sum == 0 => ("Nichts Dringendes".into(), "Das hier kannst du von Hand auswählen.".into()),
        _ => (format!("{} können weg", amount(sum)), "Seit Tagen unbenutzt oder schon gelöscht.".into()),
    };
    ui.write(Font::Title, line(122, 32), INK, &title, LEFT);
    ui.text(line(154, 24), MUTED, &about);
    let body = body(app, &client);
    if !state.groups.is_empty() {
        ui.card(&body.grown(1));
        let shift = page::thumb(ui, 0);
        ui.clip(Some(body));
        for (at, (top, height, kind)) in rows(app).into_iter().enumerate() {
            let area = Rect::sized(body.left, body.top + top - app.scroll[0], body.width() - shift, height);
            if area.bottom > body.top && area.top < body.bottom {
                row(ui, area, kind, at == 0);
            }
        }
        ui.clip(None);
        // Zeilen sind eckig, die Karte ist rund.
        ui.corners(&body.grown(1), WINDOW_RADIUS, CANVAS, BORDER);
    }
    let top = client.bottom - 48;
    if state.busy.is_some() {
        let place = page::spinner(&client);
        ui.picture(place, CANVAS, |canvas| grafik::loading(canvas, 0, 0, place.width(), INK, unsafe { GetTickCount64() }));
        return;
    }
    let mut right = client.right - EDGE;
    if !state.groups.is_empty() {
        let (action, width) = (Action::Clean(Do::Erase), ui.measure(Font::Label, CLEAN) + 30);
        let area = Rect::sized(right - width, top, width, 32);
        if state.any() {
            ui.item(area, action);
            let accent = if ui.hot(action) { INK } else { ACCENT };
            if ui.focused(action) {
                ui.round(&area.grown(2), CONTROL_RADIUS + 2, CANVAS, INK);
            }
            ui.round(&area, CONTROL_RADIUS, accent, accent);
            ui.write(Font::Label, area, ON_ACCENT, CLEAN, CENTER);
        } else {
            ui.round(&area, CONTROL_RADIUS, SURFACE, BORDER);
            ui.write(Font::Normal, area, FAINT, CLEAN, CENTER);
        }
        right = area.left - 8;
    }
    let left = ui.buttons(right, top, &[("Neu suchen", Action::Clean(Do::Search), false)]);
    if let Some(drive) = app.drive().filter(|_| !state.groups.is_empty()) {
        let words = Rect::new(EDGE, top - 6, left - 12, top + 15);
        ui.text(words, INK, &format!("{} ausgewählt", amount(state.chosen())));
        let after = if state.any() { format!("Danach sind {} frei. Es wird endgültig gelöscht.", amount((drive.free() + state.chosen()).min(drive.all))) } else { "Kreuze an, was weg soll.".into() };
        ui.text(words.moved(0, 20), MUTED, &after);
    }
}
pub const CLEAN: &str = "Aufräumen";
