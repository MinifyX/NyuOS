// SPDX-License-Identifier: GPL-2.0-or-later
//! Menüs von „Dateien“: Rechtsklick, Ansicht und Weiteres. Oben stehen beim Rechtsklick die häufigsten Befehle als Zeichen, was andere Programme
//! anbieten, steht unter „Mehr“.
use crate::{act::{key_of, perform, COMMANDS}, disk, folder::*, layer, shell, *};
use grafik::theme::{FAINT, INK};

#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn SetMenuItemInfoW(menu: u64, item: u32, by_position: i32, info: *const [u64; 10]) -> i32;
}
/// Wohin „Senden an“ führt
pub enum Send {
    /// Nur eine Verknüpfung, wie bei Windows auf den Schreibtisch
    Link(Path),
    Folder(Path),
    /// Etwas aus dem Ordner „SendTo“, meist ein Programm. Es bekommt die Dateien.
    Program(Path),
}
/// Was nicht fest im Programm steht: Programme, Ziele und Einträge aus der Registry
#[derive(Default)]
pub struct Offers {
    pub with: Vec<assoc::Application>,
    pub send: Vec<(String, Send)>,
    pub extra: Vec<assoc::Verb>,
    /// Eigene Vorlagen, voller Pfad und ob es ein Ordner ist
    pub fresh: Vec<(Path, bool)>,
}
/// Höchstens so viele Programme stehen direkt im Menü, der Rest im Fenster dahinter.
const MOST_PROGRAMS: usize = 12;

/// Zeile eines Menüs
#[derive(Default)]
pub struct Line {
    action: Option<Action>,
    text: String,
    enabled: bool,
    on: bool,
    sign: Option<art::Lines>,
    /// Farbiges Feld statt eines Zeichens, mit Haken oder ohne
    swatch: Option<(u32, bool)>,
    /// Symbol einer Datei
    kind: Option<art::Kind>,
    /// Klappt daneben auf.
    below: Vec<Line>,
}
impl Line {
    pub const GAP: Self = Line { action: None, text: String::new(), enabled: false, on: false, sign: None, swatch: None, kind: None, below: Vec::new() };
    pub fn new(app: &App, action: Action) -> Self {
        let (name, key) = (COMMANDS.iter().find(|one| one.0 == action).map_or("Wiederherstellen", |one| one.1), key_of(action));
        Line { action: Some(action), text: format!("{name}\t{key}"), enabled: app.can(action), ..Self::default() }
    }
    pub fn on(action: Action, name: &str, key: &str, on: bool) -> Self {
        Line { action: Some(action), text: format!("{name}\t{key}"), enabled: true, on, ..Self::default() }
    }
    pub fn sign(mut self, sign: art::Lines) -> Self {
        self.sign = Some(sign);
        self
    }
    fn kind(mut self, kind: art::Kind) -> Self {
        self.kind = Some(kind);
        self
    }
    pub fn swatch(mut self, color: u32, on: bool) -> Self {
        self.swatch = Some((color, on));
        self
    }
    /// Ein Zeichen in der obersten Reihe
    fn tile(app: &App, action: Action, name: &str, sign: art::Lines) -> Self {
        Line { text: name.into(), ..Self::new(app, action).sign(sign) }
    }
    pub fn more(name: &str, below: Vec<Line>) -> Self {
        Line { text: name.into(), enabled: !below.is_empty(), below, ..Self::default() }
    }
}
/// Ein `&` im Namen ist sonst der Strich unter einem Buchstaben.
fn plain(name: &str) -> String {
    name.replace('&', "&&")
}
unsafe fn picture(side: i32, work: impl FnMut(&mut grafik::Canvas)) -> u64 {
    let image = layer::Layer::draw(side, side, layer::scale(), work);
    CreateBitmap(image.width, image.height, 1, 32, image.pixels.as_ptr().cast())
}
/// Baut ein Menü. Die Nummer eines Eintrags ist seine Stelle in `actions` plus eins.
unsafe fn build(all: &[Line], tiles: usize, row: usize, actions: &mut Vec<Action>, pictures: &mut Vec<u64>) -> u64 {
    let menu = CreatePopupMenu();
    for (at, line) in all.iter().enumerate() {
        let (mut flags, mut number) = (u32::from(!line.enabled) | if line.on { 8 } else { 0 }, 0);
        if !line.below.is_empty() {
            (flags, number) = (flags | 0x10, build(&line.below, 0, 0, actions, pictures));
        } else if let Some(action) = line.action {
            actions.push(action);
            number = actions.len() as u64;
        } else if line.text.is_empty() {
            flags = 0x800;
        }
        AppendMenuW(menu, flags, number, wide(&line.text).as_ptr());
        let side = if at < tiles { 18 } else if at >= all.len() - row { 24 } else { 16 };
        let drawn = match (line.sign, line.swatch) {
            _ if line.kind.is_some() => line.kind.map(|kind| picture(side, |canvas| art::draw(canvas, kind, 0, 0, side, ui::tint()))),
            (Some(sign), _) => Some(picture(side, |canvas| art::lines(canvas, sign, 0, 0, side, ui::washed(if line.enabled { INK } else { FAINT })))),
            (_, Some((color, on))) => Some(picture(side, |canvas| labels::swatch(canvas, 0, 0, side, color, on))),
            _ => None,
        };
        if let Some(bitmap) = drawn {
            pictures.push(bitmap);
            // MENUITEMINFOW mit MIIM_BITMAP
            SetMenuItemInfoW(menu, at as u32, 1, &[80 | 0x80 << 32, 0, 0, 0, 0, 0, 0, 0, 0, bitmap]);
        }
    }
    NyuSetMenuLook(menu, tiles as u32 | (row as u32) << 16);
    menu
}
/// Menü unter einem Knopf oder an der Maus. Was gewählt wurde, geschieht gleich.
pub unsafe fn show(window: u64, below: Option<Action>, tiles: usize, all: &[Line]) {
    show_with(window, below, tiles, 0, all);
}
/// Mit `row` stehen so viele der letzten Einträge als farbige Felder nebeneinander.
unsafe fn show_with(window: u64, below: Option<Action>, tiles: usize, row: usize, all: &[Line]) {
    let mut point = grafik::Point::default();
    GetCursorPos(&mut point);
    if let Some(action) = below {
        let place = app(window).and_then(|app| app.view(size(window), 0).items.iter().find(|item| item.1 == action).map(|item| item.0));
        if let Some(place) = place {
            point = grafik::Point { x: place.left, y: place.bottom + 4 };
            ClientToScreen(window, &mut point);
        }
    }
    let (mut actions, mut pictures) = (Vec::new(), Vec::new());
    let menu = build(all, tiles, row, &mut actions, &mut pictures);
    // TPM_RETURNCMD, TPM_NONOTIFY
    let chosen = TrackPopupMenu(menu, 0x180, point.x, point.y, 0, window, null());
    DestroyMenu(menu);
    for bitmap in pictures {
        DeleteObject(bitmap);
    }
    if let Some(&action) = usize::try_from(chosen - 1).ok().and_then(|at| actions.get(at)) {
        perform(window, action);
    }
}

/// Ziele für „Senden an“: Schreibtisch, Dokumente, andere Laufwerke und was im Ordner „SendTo“ liegt
fn targets() -> Vec<(String, Send)> {
    let mut all = Vec::new();
    all.extend(shell::special(0x10).map(|path| ("Schreibtisch (Verknüpfung)".into(), Send::Link(path))));
    all.extend(shell::special(5).map(|path| ("Dokumente".into(), Send::Folder(path))));
    let folder = shell::special(0x1a).map(|path| join(&path, &units(r"Microsoft\Windows\SendTo")));
    if let Some((folder, found)) = folder.and_then(|folder| disk::read(&folder).ok().map(|found| (folder, found))) {
        all.extend(found.iter().filter(|one| one.attributes & disk::HIDDEN == 0).map(|one| {
            let name = one.name();
            (text(&name[..ending(name, one.is_folder())]), if one.is_folder() { Send::Folder(join(&folder, name)) } else { Send::Program(join(&folder, name)) })
        }));
    }
    all.extend(disk::drives().into_iter().filter(|path| path[0] != 67).map(|path| (Place::Folder(path.clone()).title(), Send::Folder(path))));
    all
}
impl Offers {
    fn lines<T>(all: &[T], action: impl Fn(usize) -> Action, name: impl Fn(&T) -> String) -> Vec<Line> {
        all.iter().enumerate().map(|(at, one)| Line::on(action(at), &name(one), "", false)).collect()
    }
}
/// Alles, was im Ordner der Vorlagen liegt
fn templates() -> Vec<(Path, bool)> {
    use ordner::templates::*;
    let folder = disk::expanded(&units(&store::text(KEY, FOLDER).unwrap_or_else(|| USUAL.into())));
    // Antwortet ein Server nicht, geht das Menü trotzdem auf.
    if !disk::answers(&folder) {
        return Vec::new();
    }
    let mut all: Vec<_> = disk::read(&folder).unwrap_or_default().iter().filter(|one| one.attributes & disk::HIDDEN == 0).map(|one| (join(&folder, one.name()), one.is_folder())).collect();
    sort(&mut all, &store::lines(KEY, ORDER), |one| name(&one.0));
    all.truncate(MOST);
    all
}
/// „Neu“: Ordner, Textdatei und die eigenen Vorlagen
pub fn fresh(app: &mut App) -> Line {
    use ordner::templates::*;
    if !app.can(Action::NewFile) {
        return Line::more("Neu", Vec::new());
    }
    app.offers.fresh = templates();
    let shown = |name: &str| store::number(KEY, name) != Some(1);
    let mut all = Vec::new();
    if shown(NO_FOLDER) {
        all.push(Line { text: format!("Ordner\t{}", key_of(Action::NewFolder)), ..Line::new(app, Action::NewFolder) }.kind(art::Kind::Folder));
    }
    if shown(NO_TEXT) {
        all.push(Line { text: "Textdatei".into(), ..Line::new(app, Action::NewFile) }.kind(art::Kind::Text));
    }
    if !all.is_empty() && !app.offers.fresh.is_empty() {
        all.push(Line::GAP);
    }
    let endings = store::number(KEY, ENDINGS) == Some(1);
    all.extend(app.offers.fresh.iter().enumerate().map(|(at, (path, folder))| Line::on(Action::Fresh(at), &plain(&title(name(path), *folder, endings)), "", false).kind(art::Kind::of(name(path), *folder))));
    if !all.is_empty() {
        all.push(Line::GAP);
    }
    all.push(Line::on(Action::Templates, "Vorlagen verwalten …", "", false));
    Line::more("Neu", all)
}
/// „Gruppieren nach“ mit dem, was gerade gilt
pub fn groups(pane: &Pane) -> Line {
    let name = |sort: Option<Sort>| match sort {
        None => "Nichts",
        Some(Sort::Time) => "Datum",
        Some(sort) => SORTS[sort.number() as usize].1,
    };
    let choices = [None].into_iter().chain(SORTS.iter().take(USUAL).map(|one| Some(one.0))).chain(pane.view.group.filter(|group| group.number() as usize >= USUAL).map(Some));
    let below = choices.map(|sort| Line::on(Action::GroupBy(sort), name(sort), "", pane.view.group == sort)).collect();
    Line::more(&format!("Gruppieren nach\t{}", name(pane.view.group)), below)
}
/// Rechtsklick auf die Spaltenköpfe
pub unsafe fn heads(window: u64) {
    let Some(app) = app(window) else { return };
    let pane = app.pane();
    let mut all: Vec<Line> = columns(pane, 0..USUAL);
    all.extend([Line::GAP, groups(pane), Line::on(Action::MoreColumns, "Weitere Spalten …", "", false), Line::on(Action::Everywhere, "Für alle Ordner übernehmen", "", false)]);
    show(window, None, 0, &all);
}
fn columns(pane: &Pane, which: core::ops::Range<usize>) -> Vec<Line> {
    // Ohne Namen wüsste niemand, was da liegt.
    let useful = |sort: Sort| sort != Sort::Folder || matches!(pane.place, Place::Tagged(_));
    SORTS[which].iter().filter(|one| useful(one.0)).map(|one| Line { enabled: one.0 != Sort::Name, ..Line::on(Action::Show(one.0), one.1, "", pane.view.has(one.0)) }).collect()
}
pub unsafe fn more_columns(window: u64) {
    if let Some(app) = app(window) {
        let all = columns(app.pane(), USUAL..SORTS.len());
        show(window, None, 0, &all);
    }
}
/// Rechtsklick
pub unsafe fn context(window: u64) {
    labels::fresh(window);
    let Some(app) = app(window) else { return };
    let (selected, bin) = (app.pane().selected().count(), matches!(app.pane().place, Place::Bin | Place::Network) || app.pane().place.is_server());
    let only = app.pane().only().cloned();
    // Mit der Umschalttaste kommen wie bei Windows auch die selteneren Einträge.
    let rare = GetKeyState(0x10) < 0;
    let target = match &only {
        Some(entry) if entry.folder => assoc::Target::Folder,
        Some(entry) => assoc::Target::File(&entry.name),
        None if selected == 0 => assoc::Target::Class(&BACKGROUND),
        None => assoc::Target::Class(&EVERYTHING),
    };
    app.offers = if bin || only.as_ref().is_some_and(Entry::is_bin) { Offers::default() } else {
        let fits = only.as_ref().is_some_and(|entry| !entry.folder && entry.link.is_none() && assoc::ending(&entry.name).is_some());
        let mut extra = assoc::verbs(target, rare);
        assoc::handler::ask(&mut extra, &app.pane().meant());
        Offers { with: if fits { assoc::applications() } else { Vec::new() }, send: if selected > 0 { targets() } else { Vec::new() }, extra, fresh: Vec::new() }
    };
    app.offers.with.truncate(MOST_PROGRAMS);
    if let Some(entry) = &only {
        app.tree.picked = entry.path.clone();
    }
    let new = if selected == 0 && !bin { fresh(app) } else { Line::GAP };
    let app = &*app;
    let line = |action: Action| Line::new(app, action);
    let extra = || {
        let mut all = Offers::lines(&app.offers.extra, Action::Extra, |verb| String::from_utf16_lossy(&verb.title));
        all.iter_mut().zip(&app.offers.extra).for_each(|(line, verb)| line.enabled = verb.enabled);
        all
    };
    let (mut all, mut tiles, mut row) = (Vec::new(), 0, 0);
    let with = || {
        let mut with = Offers::lines(&app.offers.with, Action::With, |one| plain(&String::from_utf16_lossy(&one.name)));
        if with.is_empty() {
            return line(Action::OpenWith);
        }
        with.extend([Line::GAP, Line::on(Action::OpenWith, "Anderes Programm …", "", false)]);
        Line::more("Öffnen mit", with)
    };
    let send = || Line::more("Senden an", Offers::lines(&app.offers.send, Action::Send, |one| plain(&one.0)));
    if app.pane().place == Place::Network || app.pane().place.is_server() {
        all = net::context(app);
    } else if app.pane().place == Place::Start {
        all = start::context(app, app.can(Action::OpenWith).then(with), send(), if selected > 0 { extra() } else { Vec::new() });
    } else if app.desk.is_some() && only.as_ref().is_some_and(Entry::is_bin) {
        all.extend([line(Action::Open), Line::GAP, line(Action::Empty)]);
    } else if bin && selected > 0 {
        all.extend([line(Action::Restore), Line::GAP, line(Action::Destroy)]);
    } else if bin {
        all.extend([line(Action::SelectAll), Line::GAP, line(Action::Empty)]);
    } else if selected > 0 {
        let folder = only.as_ref().is_some_and(|entry| entry.folder);
        tiles = 4;
        all.extend([Line::tile(app, Action::Rename, "Name", art::PEN), Line::tile(app, Action::Copy, "Kopieren", art::PAGE),
            Line::tile(app, if folder { Action::PasteInto } else { Action::Paste }, "Einfügen", art::LOAD), Line::tile(app, Action::Delete, "Löschen", art::BIN), Line::GAP,
            line(Action::Open).sign(art::PAGE)]);
        if matches!(app.pane().place, Place::Tagged(_)) {
            all.push(line(Action::Reveal));
        }
        if app.can(Action::OpenWith) {
            all.push(with());
        } else if folder && app.desk.is_none() {
            all.push(line(Action::OpenTab));
        }
        if app.can(Action::Resize) {
            all.push(line(Action::Resize));
        }
        all.extend([Line::GAP, line(if app.can(Action::Extract) { Action::Extract } else { Action::Zip }), line(Action::PackWith), line(Action::Link),
            send(), line(Action::CopyPath), line(Action::Console), Line::GAP]);
        let mut more = vec![line(Action::Cut)];
        if app.can(Action::RunAsAdmin) {
            more.extend([line(Action::RunAsAdmin), line(Action::RunAsAgent)]);
        }
        if app.tab().panes.len() > 1 {
            more.extend([line(Action::Across(false)), line(Action::Across(true))]);
        }
        if folder && app.desk.is_none() {
            more.push(tree::pin(app));
        }
        if app.desk.is_none() {
            more.push(start::favorite(app));
        }
        let extra = extra();
        if !extra.is_empty() {
            more.push(Line::GAP);
            more.extend(extra);
        }
        all.extend([Line::more("Mehr", more), line(Action::Properties).sign(art::LIST)]);
        if app.can(Action::AddLabel) {
            let tags = labels::row(app);
            row = tags.len();
            // Auf dem Schreibtisch gibt es kein Feld zum Tippen, die Reihe geht trotzdem.
            all.extend([Line::GAP, Line { enabled: app.desk.is_none(), ..line(Action::AddLabel).sign(labels::SIGN) }]);
            all.extend(tags);
        }
    } else if matches!(app.pane().place, Place::Tagged(_)) {
        all.extend([line(Action::SelectAll), line(Action::Refresh), groups(app.pane())]);
    } else {
        all.extend([new, Line::GAP, line(Action::Paste), line(Action::Undo), Line::GAP, line(Action::SelectAll), line(Action::Refresh),
            groups(app.pane()), Line::on(Action::Hidden, "Versteckte Dateien zeigen", &key_of(Action::Hidden), app.hidden), Line::GAP, line(Action::Console)]);
        let extra = extra();
        if !extra.is_empty() {
            all.push(Line::more("Mehr", extra));
        }
        all.extend([Line::GAP, line(Action::Properties).sign(art::LIST)]);
    }
    show_with(window, None, tiles, row, &all);
    if let Some(app) = self::app(window) {
        app.offers = Offers::default();
    }
}
/// `Directory\Background` und `*`
const BACKGROUND: [u16; 20] = letters(b"Directory\\Background");
const EVERYTHING: [u16; 1] = letters(b"*");
const fn letters<const N: usize>(text: &[u8; N]) -> [u16; N] {
    let (mut all, mut at) = ([0; N], 0);
    while at < N {
        all[at] = text[at] as u16;
        at += 1;
    }
    all
}
