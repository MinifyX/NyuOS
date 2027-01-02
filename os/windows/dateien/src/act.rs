// SPDX-License-Identifier: GPL-2.0-or-later
//! Was Knöpfe, Tasten und Menüs auslösen
use crate::{archive, disk, folder::*, net, menu::{self, Line}, peek, jobs::{self, Done, Order}, preview, shell, store, *};
use alloc::{format, vec, vec::Vec};
use nt::shortcut::Act;
use ordner::{link::{self, Link}, work::{run, Choice, Clash, Control, Info, Outcome, Progress, Step, EXISTS, NO_BIN}};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLocalTime(parts: *mut [u16; 8]);
}
const SETTINGS: &str = r"C:\Programme\Einstellungen.exe";
/// Zeigt, was auf einem Laufwerk weg kann.
const SPACE: &str = r"C:\Programme\Speicherplatz.exe";
/// Name in der Befehlssuche und Taste dazu, wenn sie fest ist. Die anderen stehen in `OWN`.
pub const COMMANDS: [(Action, &str, &str); 49] = [(Action::Open, "Öffnen", "Enter"), (Action::OpenWith, "Öffnen mit …", ""), (Action::OpenTab, "In neuem Tab öffnen", "Strg+Enter"),
    (Action::Cut, "Ausschneiden", "Strg+X"), (Action::Copy, "Kopieren", "Strg+C"), (Action::Paste, "Einfügen", "Strg+V"), (Action::CopyPath, "Pfad kopieren", ""),
    (Action::Zip, "Als ZIP packen", ""), (Action::PackWith, "Packen …", ""), (Action::Extract, "Alle extrahieren", ""), (Action::Link, "Verknüpfung erstellen", ""), (Action::Resize, "Größe ändern …", ""),
    (Action::Console, "In Konsole öffnen", ""), (Action::RunAsAdmin, "Als Administrator ausführen", ""), (Action::RunAsAgent, "Als KI-Agent öffnen", ""), (Action::Properties, "Eigenschaften", "Alt+Enter"), (Action::Rename, "Umbenennen", ""), (Action::AddLabel, "Tags …", "Strg+G"), (Action::NewLabel, "Neuer Tag …", ""), (Action::Delete, "In den Papierkorb", "Entf"), (Action::Destroy, "Für immer löschen", "Umschalt+Entf"), (Action::Undo, "Rückgängig", "Strg+Z"),
    (Action::NewFolder, "Neuer Ordner", ""), (Action::NewFile, "Neue Textdatei", ""), (Action::Templates, "Vorlagen verwalten …", ""), (Action::NewTab, "Neuer Tab", ""), (Action::NewWindow, "Neues Fenster", ""),
    (Action::Split, "Zwei Ordner nebeneinander", ""), (Action::Across(false), "Zur anderen Seite kopieren", ""), (Action::Across(true), "Zur anderen Seite verschieben", ""),
    (Action::Peek, "Schnell ansehen", "Leertaste"), (Action::Preview, "Vorschau rechts", "Alt+P"), (Action::Hidden, "Versteckte Dateien zeigen", ""), (Action::SelectAll, "Alles auswählen", "Strg+A"), (Action::Invert, "Auswahl umkehren", ""),
    (Action::Refresh, "Neu laden", ""), (Action::Address, "Pfad eingeben", ""), (Action::As(Look::List), "Liste", ""), (Action::As(Look::Small), "Kleine Kacheln", ""),
    (Action::As(Look::Medium), "Mittlere Kacheln", ""), (Action::As(Look::Large), "Große Kacheln", ""), (Action::Start, "Startseite öffnen", ""), (Action::Favor, "Zu Favoriten", ""), (Action::Reveal, "Speicherort öffnen", ""),
    (Action::Forget, "Aus der Liste entfernen", ""), (Action::Network, "Netzwerk öffnen", ""), (Action::Connect, "Mit Netzlaufwerk verbinden …", ""), (Action::Bin, "Papierkorb öffnen", ""), (Action::Empty, "Papierkorb leeren", "")];

/// Kürzel, die sich umlegen lassen
const OWN: [(Act, Action); 19] = [(Act::FilePath, Action::CopyPath), (Act::FileFolder, Action::NewFolder), (Act::FileTab, Action::NewTab), (Act::FileWindow, Action::NewWindow),
    (Act::FileRename, Action::Rename), (Act::FileSplit, Action::Split), (Act::FileCopy, Action::Across(false)), (Act::FileMove, Action::Across(true)), (Act::FileHidden, Action::Hidden),
    (Act::FileRefresh, Action::Refresh), (Act::FileAddress, Action::Address), (Act::FileList, Action::As(Look::List)), (Act::FileSmall, Action::As(Look::Small)),
    (Act::FileMedium, Action::As(Look::Medium)), (Act::FileLarge, Action::As(Look::Large)), (Act::FileStart, Action::Start), (Act::FileBack, Action::Back), (Act::FileUp, Action::Up),
    (Act::FileForward, Action::Forward)];
pub fn action_of(act: Act) -> Option<Action> {
    if act == Act::FileCommands { Some(Action::Commands) } else { OWN.iter().find(|one| one.0 == act).map(|one| one.1) }
}
/// So heißt die Taste zu einem Befehl gerade. Leer, wenn er keine hat
pub fn key_of(action: Action) -> String {
    let own = if action == Action::Commands { Some(Act::FileCommands) } else { OWN.iter().find(|one| one.1 == action).map(|one| one.0) };
    match own {
        Some(act) => client::shortcuts::text(act).unwrap_or_default(),
        None => client::shortcuts::fixed(COMMANDS.iter().find(|one| one.0 == action).map_or("", |one| one.2)),
    }
}

impl App {
    /// Passt dieser Befehl gerade?
    pub fn can(&self, action: Action) -> bool {
        let pane = self.pane();
        if matches!(action, Action::AddLabel | Action::Label(_)) {
            return self.can_label();
        }
        if pane.place == Place::Start {
            return self.can_here(action);
        }
        if pane.place == Place::Network {
            return self.can_network(action);
        }
        if pane.place.is_server() && !net::can_server(action) {
            return false;
        }
        let (selected, bin) = (pane.selected().any(|entry| !entry.is_bin()), pane.place == Place::Bin);
        match action {
            Action::Open => pane.selected().next().is_some() && !bin,
            Action::OpenWith | Action::OpenTab | Action::Rename if pane.only().is_some_and(Entry::is_bin) => false,
            // Leer ist der Papierkorb auf dem Schreibtisch auch von außen zu erkennen.
            Action::Empty if self.desk.is_some() => pane.entries.iter().any(|entry| entry.kind == art::Kind::FullBin),
            Action::Copy | Action::Cut | Action::CopyPath | Action::Favor => selected && !bin,
            Action::Reveal => matches!(pane.place, Place::Tagged(_)) && pane.only().is_some(),
            Action::Forget | Action::Clean(_) => false,
            Action::NewFolder | Action::NewFile | Action::Fresh(_) | Action::Link | Action::Paste if matches!(pane.place, Place::Tagged(_)) => false,
            Action::Console if matches!(pane.place, Place::Tagged(_)) => pane.only().is_some_and(|entry| entry.folder),
            Action::OpenWith => pane.only().is_some_and(|entry| !entry.folder && entry.link.is_none()) && !bin,
            Action::OpenTab => pane.only().is_some_and(|entry| entry.folder) && !bin,
            Action::Rename => pane.only().is_some() && !bin,
            Action::PasteInto => pane.only().is_some_and(|entry| entry.folder) && !bin && shell::can_paste(),
            Action::Zip | Action::PackWith | Action::Link => selected && !bin,
            Action::Resize => !bin && pane.selected().next().is_some() && pane.selected().all(is_picture),
            Action::Extract => selected && pane.selected().all(is_archive) && !bin,
            // Von mehreren gemeint wäre keiner.
            Action::Peek => pane.selected().next().is_some(),
            Action::Properties => !bin && !pane.selected().any(Entry::is_bin),
            Action::Console => !bin && (pane.only().is_some_and(|entry| entry.folder) || !pane.selected().any(|entry| entry.folder)),
            Action::RunAsAdmin | Action::RunAsAgent => pane.only().is_some_and(|entry| entry.kind == art::Kind::Program) && !bin,
            Action::Delete => selected && !bin,
            Action::Destroy => selected,
            Action::Restore => selected && bin,
            Action::Paste => !bin && shell::can_paste(),
            Action::Undo => !self.undo.is_empty(),
            Action::NewFolder | Action::NewFile | Action::Fresh(_) => !bin,
            Action::Across(_) => selected && !bin && self.tab().panes.len() > 1 && self.tab().panes[1 - self.tab().active].place.folder().is_some(),
            Action::Empty => !bin || !pane.entries.is_empty(),
            _ => true,
        }
    }
    /// Was die Befehlssuche findet
    pub fn found(&self) -> Vec<(Action, &'static str, &'static str)> {
        let wanted = self.query.trim().to_lowercase();
        let mut found: Vec<_> = COMMANDS.iter().filter(|one| self.can(one.0) && one.1.to_lowercase().contains(&wanted)).copied().collect();
        // Was so anfängt, steht vorn.
        found.sort_by_key(|one| !one.1.to_lowercase().starts_with(&wanted));
        found.truncate(8);
        found
    }
}
/// Damit kann „Bildgröße“ umgehen.
fn is_picture(entry: &Entry) -> bool {
    const KNOWN: [&str; 10] = [".jpg", ".jpeg", ".jpe", ".jfif", ".png", ".webp", ".tif", ".tiff", ".bmp", ".gif"];
    let own = &entry.name[ending(&entry.name, false)..];
    !entry.folder && entry.link.is_none() && KNOWN.iter().any(|one| same(own, &units(one)))
}
/// Öffnet diese Bilder in „Bildgröße“. Passen nicht alle in eine Befehlszeile, stehen sie in einer Datei.
unsafe fn resize(window: u64, paths: &[Path]) {
    let program = units(r"C:\Programme\Bildgröße.exe");
    let mut line = paths.iter().map(|path| format!("\"{}\"", text(path))).collect::<Vec<_>>().join(" ");
    if line.len() > 8000 {
        let (list, all) = (format!(r"{}\nyu-bilder-{}.txt", text(&disk::expanded(&units("%TEMP%"))), disk::now()), paths.iter().map(|path| text(path)).collect::<Vec<_>>().join("\n"));
        if archive::save(&units(&list), all.as_bytes()).is_err() {
            return tell(window, "So viele Bilder auf einmal gehen gerade nicht.");
        }
        line = format!("/liste {list}");
    }
    failed_open(window, &program, shell::run(window, "open", &program, &line, &[]));
}
fn is_archive(entry: &Entry) -> bool {
    !entry.folder && entry.link.is_none() && ordner::archive::is_known(&entry.name)
}
unsafe fn extract(window: u64, path: Path) {
    order(window, format!("{} entpacken", named(core::slice::from_ref(&path))), Task::Unpack(path));
}
/// Folder and name for an archive of what is selected. As in Windows it is called like the entry that was clicked.
fn packed_name(app: &App) -> Option<(Path, Path)> {
    let pane = app.pane();
    let first = pane.at(pane.cursor).filter(|entry| entry.selected).or(pane.selected().next())?;
    Some((parent(&first.path)?, first.name[..ending(&first.name, first.folder)].to_vec()))
}
/// Für Kleines, das sofort geschieht. Gefragt wird dabei nie, also bleibt im Zweifel alles, wie es ist.
struct Quiet;
impl Control for Quiet {
    fn go(&mut self, _: &[u16], _: &Progress) -> bool {
        true
    }
    fn ask(&mut self, _: &Clash) -> Choice {
        Choice::Skip
    }
}
pub fn tell(window: u64, text: &str) {
    unsafe { MessageBoxW(window, wide(text).as_ptr(), wide(NAME).as_ptr(), 0x30) };
}
pub fn sure(window: u64, text: &str) -> bool {
    // MB_YESNO, MB_ICONWARNING, MB_DEFBUTTON2
    unsafe { MessageBoxW(window, wide(text).as_ptr(), wide(NAME).as_ptr(), 0x134) == 6 }
}
/// Geht in diesem Ordner weiter. Der bisherige kommt in den Verlauf.
pub unsafe fn go(window: u64, place: Place) {
    let Some(app) = app(window) else { return };
    let pane = app.pane_mut();
    if pane.place.same(&place) {
        return pane.load(window);
    }
    let old = (pane.place.clone(), pane.scroll);
    // Geht es nach oben, ist danach der Ordner ausgewählt, aus dem man kommt.
    let from = old.0.folder().filter(|_| net::above(&old.0).is_some_and(|up| up.same(&place))).cloned();
    pane.back.push(old);
    pane.forward.clear();
    enter(window, place, 0);
    if let (Some(from), Some(app)) = (from, self::app(window)) {
        (app.pane_mut().want, app.pane_mut().show) = (vec![from], true);
    }
}
/// Wechselt den Ordner, ohne den Verlauf zu ändern.
pub unsafe fn enter(window: u64, place: Place, scroll: i32) {
    let Some(app) = app(window) else { return };
    app.renaming = None;
    app.address = false;
    // Von der Seitenleiste geht es im Ordner weiter, Tippen sucht dann gleich darin.
    app.focus = Action::Space(app.tab().active);
    let view = remembered(&place);
    let pane = app.pane_mut();
    (pane.place, pane.scroll, pane.cursor, pane.anchor, pane.error) = (place, scroll, 0, 0, None);
    pane.view = view;
    pane.groups.clear();
    pane.closed.clear();
    pane.want.clear();
    pane.filter.clear();
    pane.entries.clear();
    pane.shown.clear();
    pane.watch();
    pane.load(window);
    sync(window);
}
/// Schreibt das Suchfeld passend zum Ordner, der vorn ist.
pub unsafe fn sync(window: u64) {
    let Some(app) = app(window) else { return };
    let filter = wide(&app.pane().filter);
    SetWindowTextW(app.fields[FIND], filter.as_ptr());
    if let Some(app) = self::app(window) {
        app.measure(window);
    }
}
/// Jeder Ordner merkt sich, wie er aussieht. Ein Pfad geht nicht als Name in die Registry, deshalb seine Prüfsumme (FNV-1a).
fn memory(place: &Place) -> String {
    // Alle Seiten mit Tags sehen gleich aus.
    let path = if let Place::Tagged(_) = place { vec!['#'] } else { place.folder().map(|path| folded(path)).unwrap_or_default() };
    let sum = path.into_iter().fold(0xcbf2_9ce4_8422_2325u64, |sum, c| (sum ^ u64::from(u32::from(c))).wrapping_mul(0x100_0000_01b3));
    format!("{sum:016x}")
}
/// Gilt für jeden Ordner, der sich selbst nichts gemerkt hat.
const ALL_FOLDERS: &str = "Alle";
fn remembered(place: &Place) -> View {
    let pictures = || place.folder().is_some_and(|path| [0x27, 0x0e].iter().filter_map(|&number| shell::special(number)).any(|own| same(&own, path)));
    if matches!(place, Place::Start | Place::Network) {
        return View::new(Look::List, Sort::Name, false);
    }
    match store::number(LOOKS_KEY, &memory(place)) {
        Some(value) => View::unpack(value),
        // Im Papierkorb steht das zuletzt Gelöschte oben, bei Bildern hilft das Aussehen mehr als die Größe.
        None if *place == Place::Bin => View::new(Look::List, Sort::Time, true),
        None => store::number(LOOKS_KEY, ALL_FOLDERS).map_or_else(|| View::new(if pictures() { Look::Medium } else { Look::List }, Sort::Name, false), View::unpack),
    }
}
fn remember(pane: &Pane) {
    store::set_number(LOOKS_KEY, &memory(&pane.place), pane.view.pack());
}
/// Welche Liste auf der Startseite steht, gilt auch für das nächste Mal.
pub fn new_pane(place: Place) -> Pane {
    let mut pane = Pane::new(place);
    pane.favorites = store::number(KEY, start::SHOWS_FAVORITES) == Some(1);
    pane
}
pub unsafe fn new_tab(window: u64, place: Place) {
    let Some(app) = app(window) else { return };
    app.tabs.insert(app.tab + 1, Tab { panes: vec![new_pane(place.clone())], active: 0 });
    app.tab += 1;
    enter(window, place, 0);
}
pub unsafe fn close_tab(window: u64, at: usize) {
    let Some(app) = app(window) else { return };
    if app.tabs.len() == 1 {
        SendMessageW(window, 0x10, 0, 0);
        return;
    }
    if at < app.tabs.len() {
        app.tabs.remove(at).panes.iter_mut().for_each(Pane::unwatch);
        app.tab = if app.tab > at { app.tab - 1 } else { app.tab.min(app.tabs.len() - 1) };
        app.renaming = None;
        sync(window);
    }
}
/// Eine Seite eines herausgezogenen Tabs: der Ort, wie weit er gerollt ist, und wohin „Zurück“ führt
pub struct Pulled {
    place: Place,
    scroll: i32,
    back: Vec<(Place, i32)>,
}
/// So viele Schritte zurück kommen mit.
const MOST_BACK: usize = 20;
impl Pulled {
    fn word(place: &Place) -> String {
        match place {
            Place::Start => "/start".into(),
            Place::Network => "/netzwerk".into(),
            Place::Bin => "/papierkorb".into(),
            Place::Folder(path) => format!("\"{}\"", text(path)),
            Place::Tagged(query) if query.is_empty() => "/tags".into(),
            Place::Tagged(query) => format!("\"{query}\""),
        }
    }
    fn line(&self) -> String {
        let back = &self.back[self.back.len().saturating_sub(MOST_BACK)..];
        let steps: Vec<String> = back.iter().map(|(place, scroll)| format!(" /davor:{scroll} {}", Self::word(place))).collect();
        format!(" /seite:{} {}{}", self.scroll, Self::word(&self.place), steps.concat())
    }
    /// Liest, was `line` geschrieben hat. Ohne herausgezogenen Tab ist es leer.
    pub fn read(parts: &[String]) -> Vec<Pulled> {
        let mut all: Vec<Pulled> = Vec::new();
        for pair in parts.windows(2) {
            let place = || match pair[1].as_str() {
                "/start" => Place::Start,
                "/netzwerk" => Place::Network,
                "/papierkorb" => Place::Bin,
                "/tags" => Place::Tagged(String::new()),
                query if query.starts_with('#') => Place::Tagged(query.into()),
                path => Place::Folder(shell::full(path)),
            };
            if let Some(scroll) = pair[0].strip_prefix("/seite:").filter(|_| all.len() < 2) {
                all.push(Pulled { place: place(), scroll: scroll.parse().unwrap_or(0), back: Vec::new() });
            } else if let (Some(scroll), Some(last)) = (pair[0].strip_prefix("/davor:"), all.last_mut()) {
                last.back.push((place(), scroll.parse().unwrap_or(0)));
            }
        }
        all
    }
}
/// Der herausgezogene Tab geht als eigenes Fenster auf, hier ist er dann weg.
pub unsafe fn pull_out(window: u64) {
    let mut at = grafik::Point::default();
    GetCursorPos(&mut at);
    let Some(app) = app(window) else { return };
    let tab = app.tab();
    let pane = |pane: &Pane| Pulled { place: pane.place.clone(), scroll: pane.scroll, back: pane.back.clone() }.line();
    let sides: Vec<String> = tab.panes.iter().map(pane).collect();
    shell::window(&format!("/bei:{}:{}{}{}", at.x, at.y, sides.concat(), if tab.active == 0 { " /links" } else { "" }));
    app.shift.taken();
    let (at, last) = (app.tab, app.tabs.len() == 1);
    if !last {
        close_tab(window, at);
    }
}
/// Zeigt in diesem neuen Fenster, was in einem anderen herausgezogen wurde.
pub unsafe fn take_in(window: u64, sides: Vec<Pulled>, left: bool) {
    let count = sides.len();
    for (at, side) in sides.into_iter().enumerate() {
        let Some(app) = app(window) else { return };
        let mut pane = new_pane(side.place.clone());
        pane.back = side.back;
        let tab = app.tab_mut();
        if at == 0 { tab.panes = vec![pane] } else { tab.panes.push(pane) }
        tab.active = at;
        enter(window, side.place, side.scroll);
    }
    if let Some(app) = app(window).filter(|_| left && count > 1) {
        app.tab_mut().active = 0;
        sync(window);
    }
}
pub unsafe fn order(window: u64, title: String, task: Task) {
    let Some(app) = app(window) else { return };
    jobs::add(Order { title, task, window, pane: app.pane().id });
    tick(window);
}
/// `dies.txt` oder `3 Einträge`
fn named(paths: &[Path]) -> String {
    match paths {
        [one] => text(name(one)),
        _ => view::count(paths.len(), "Eintrag", "Einträge"),
    }
}
pub unsafe fn transfer(window: u64, from: Vec<Path>, to: &Place, moving: bool) {
    let title = format!("{} {} nach {}", named(&from), if moving { "verschieben" } else { "kopieren" }, to.title());
    match to {
        Place::Folder(to) => order(window, title, if moving { Task::Move { from, to: to.clone() } } else { Task::Copy { from, to: to.clone() } }),
        Place::Bin => order(window, format!("{} löschen", named(&from)), Task::Throw(from)),
        Place::Tagged(query) => labels::give(window, &from, query),
        Place::Start | Place::Network => {}
    }
}
/// Favoriten und Tags gehen mit, wenn etwas woanders hinkommt.
unsafe fn keep(window: u64, task: &Task, outcome: &Outcome) {
    for step in &outcome.steps {
        if let Step::Moved { from, to } = step {
            start::moved(from, to);
        }
    }
    labels::keep(window, task, outcome);
}
/// Ein Auftrag ist fertig.
pub unsafe fn finished(window: u64, done: Done) {
    let Done { order, outcome } = done;
    keep(window, &order.task, &outcome);
    let Outcome { steps, failed, made, stopped } = outcome;
    let Some(app) = app(window) else { return };
    if !steps.is_empty() {
        app.undo.push(steps);
        if app.undo.len() > 50 {
            app.undo.remove(0);
        }
    }
    let folder = made.first().and_then(|path| parent(path)).map(Place::Folder);
    for pane in app.tabs.iter_mut().flat_map(|tab| &mut tab.panes) {
        if folder.as_ref().is_some_and(|folder| folder.same(&pane.place)) {
            (pane.want, pane.show) = (made.clone(), true);
        }
        pane.load(window);
    }
    // Ein neues Archiv bekommt wie bei Windows gleich das Feld für seinen Namen.
    // Whoever packed with the card has chosen the name there already.
    let chosen = matches!(&order.task, Task::Pack { to, .. } if app.named.as_ref() == Some(to));
    app.rename_next |= !chosen && matches!(order.task, Task::Pack { .. } | Task::Fresh { .. }) && app.renaming.is_none() && folder.is_some_and(|folder| folder.same(&app.pane().place));
    app.measure(window);
    app.job = jobs::state();
    if let (true, None) = (app.desk.is_some(), &app.job) {
        tick(window);
    }
    // Was nicht in den Papierkorb passt, lässt sich nur ganz löschen.
    let (whole, other): (Vec<_>, Vec<_>) = failed.into_iter().partition(|one| one.1 == NO_BIN && matches!(order.task, Task::Throw(_)));
    if !whole.is_empty() && !stopped {
        let paths: Vec<Path> = whole.into_iter().map(|one| one.0).collect();
        if sure(window, &format!("Für {} gibt es hier keinen Papierkorb. Für immer löschen?", named(&paths))) {
            self::order(window, format!("{} löschen", named(&paths)), Task::Delete(paths));
        }
    }
    let Some(app) = self::app(window) else { return };
    if !other.is_empty() {
        app.report = Some(Report { again: again(&order.task, &other), failed: other });
        (app.focus, app.keys) = (Action::Close, true);
    }
    update(window);
}
/// Derselbe Auftrag nur für das, was nicht ging
fn again(task: &Task, failed: &[(Path, u32)]) -> Option<Task> {
    let paths: Vec<Path> = failed.iter().map(|one| one.0.clone()).collect();
    let place = |all: &[Path], to: &Path| {
        // Lag es in einem Unterordner, gehört es am Ziel in denselben. Das geht nur, wenn alles zusammenliegt.
        let folder = parent(&paths[0])?;
        if !paths.iter().all(|path| parent(path).is_some_and(|other| same(&other, &folder))) {
            return None;
        }
        let top = all.iter().find(|top| inside(top, &paths[0]))?;
        let base = parent(top)?;
        let rest = folder.get(base.len()..).unwrap_or(&[]).strip_prefix(&[92]).unwrap_or(folder.get(base.len()..).unwrap_or(&[]));
        Some(if rest.is_empty() { to.clone() } else { join(to, rest) })
    };
    match task {
        Task::Throw(_) => Some(Task::Throw(paths)),
        Task::Delete(_) => Some(Task::Delete(paths)),
        Task::Copy { from, to } => place(from, to).map(|to| Task::Copy { from: paths, to }),
        Task::Move { from, to } => place(from, to).map(|to| Task::Move { from: paths, to }),
        // Nur wenn dort niemand etwas anlegen darf, nicht für einzelne Einträge
        Task::Fresh { from: own, .. } | Task::Pack { to: own, .. } | Task::Unpack(own) if paths == [own.clone()] => Some(task.clone()),
        _ => None,
    }
}
const ORDER: &str = "/auftrag";
/// Auftrag als Befehlszeile für dasselbe Programm mit höheren Rechten
pub fn line(task: &Task) -> Option<String> {
    let (what, to, all) = match task {
        Task::Copy { from, to } => ("kopieren", Some(to), from),
        Task::Move { from, to } => ("verschieben", Some(to), from),
        Task::Throw(all) => ("papierkorb", None, all),
        Task::Delete(all) => ("loeschen", None, all),
        Task::Pack { from, to, lock: None } => ("packen", Some(to), from),
        // A password never stands in a command line.
        Task::Pack { .. } => return None,
        Task::Unpack(from) => ("entpacken", Some(from), &Vec::new()),
        Task::Fresh { from, to } => ("vorlage", Some(to), &vec![from.clone()]),
        _ => return None,
    };
    let mut line = format!("{ORDER} {what}");
    to.into_iter().chain(all).for_each(|path| line += &format!(" \"{}\"", text(path)));
    // Länger darf eine Befehlszeile nicht sein.
    (line.encode_utf16().count() < 32_000).then_some(line)
}
/// Führt so eine Befehlszeile aus. Zurück kommt, warum das Erste nicht ging, oder 0.
pub fn serve(parts: &[String]) -> Option<u32> {
    if parts.first().map(String::as_str) != Some(ORDER) {
        return None;
    }
    let mut paths: Vec<Path> = parts.iter().skip(2).map(|part| units(part)).collect();
    let task = match parts.get(1).map(String::as_str) {
        Some("papierkorb") => Task::Throw(paths),
        Some("loeschen") => Task::Delete(paths),
        Some("entpacken") if paths.len() == 1 => Task::Unpack(paths.remove(0)),
        Some(what @ ("kopieren" | "verschieben" | "packen" | "vorlage")) if paths.len() > 1 => {
            let to = paths.remove(0);
            match what {
                "kopieren" => Task::Copy { from: paths, to },
                "vorlage" => Task::Fresh { from: paths.remove(0), to },
                "packen" => Task::Pack { from: paths, to, lock: None },
                _ => Task::Move { from: paths, to },
            }
        }
        _ => return Some(87), // ERROR_INVALID_PARAMETER
    };
    Some(run(&mut disk::Real, &mut Quiet, &task).failed.first().map_or(0, |one| one.1))
}
/// Erledigt etwas Kleines sofort und merkt es sich für Rückgängig.
unsafe fn quick(window: u64, task: Task) -> Result<(), u32> {
    let outcome = run(&mut disk::Real, &mut Quiet, &task);
    keep(window, &task, &outcome);
    let Some(app) = app(window) else { return Ok(()) };
    if !outcome.steps.is_empty() {
        app.undo.push(outcome.steps);
    }
    outcome.failed.first().map_or(Ok(()), |one| Err(one.1))
}
/// Neuer Ordner oder neue Datei, danach gleich mit dem Feld für den Namen
unsafe fn create_new(window: u64, folder: bool) {
    let Some(app) = app(window) else { return };
    let Some(place) = app.pane().place.folder().cloned() else { return };
    let name = units(if folder { "Neuer Ordner" } else { "Neue Textdatei.txt" });
    if !disk::answers(&place) {
        return tell(window, disk::SILENT);
    }
    let mut real = disk::Real;
    let mut taken = |name: &[u16]| ordner::work::Disk::info(&mut real, &join(&place, name)).is_ok();
    let name = if taken(&name) { free(&name, folder, false, taken) } else { Some(name) };
    let Some(path) = name.map(|name| join(&place, &name)) else { return };
    let done = if folder { ordner::work::Disk::make_folder(&mut disk::Real, &path) } else { disk::make_file(&path) };
    if let Err(error) = done {
        return tell(window, &format!("Das ging nicht: {}.", disk::reason(error)));
    }
    app.undo.push(vec![if folder { Step::MadeFolder(path.clone()) } else { Step::Copied { to: path.clone(), info: ordner::work::Disk::info(&mut disk::Real, &path).unwrap_or(Info::default()) } }]);
    app.rename_next = true;
    let pane = app.pane_mut();
    (pane.want, pane.show) = (vec![path], true);
    pane.load(window);
}
/// Dasselbe nach einer eigenen Vorlage. Sie kann groß sein, deshalb kopiert es nebenher.
unsafe fn create_from(window: u64, from: Path) {
    use ordner::templates::{made, Now};
    let Some(place) = app(window).and_then(|app| app.pane().place.folder().cloned()) else { return };
    let mut time = [0; 8];
    GetLocalTime(&mut time);
    let variable = |name: &str| {
        let whole = units(&format!("%{name}%"));
        Some(disk::expanded(&whole)).filter(|value| *value != whole).map(|value| text(&value))
    };
    match made(name(&from), &Now { time, folder: &text(name(&place)), variable: &variable }) {
        Ok(new) => order(window, format!("{} anlegen", text(&new)), Task::Fresh { from, to: join(&place, &new) }),
        Err(why) => tell(window, &format!("Aus dieser Vorlage wird kein gültiger Name. {why}")),
    }
}
pub unsafe fn start_rename(window: u64) {
    let Some(app) = app(window) else { return };
    let Some(entry) = app.pane().only() else { return };
    // Bei einer Verknüpfung ist die Endung nicht zu sehen, sie bleibt einfach.
    let (path, name) = (entry.path.clone(), entry.title());
    let end = if name.encode_utf16().count() < entry.name.len() { entry.name.len() } else { ending(&entry.name, entry.folder) };
    if let Some(at) = app.pane().shown.iter().position(|&at| app.pane().entries[at as usize].selected) {
        app.pane_mut().cursor = at;
    }
    reveal(window);
    let Some(app) = self::app(window) else { return };
    let field = app.fields[RENAME];
    app.renaming = None;
    SetWindowTextW(field, wide(&name).as_ptr());
    let Some(app) = self::app(window) else { return };
    app.renaming = Some(path);
    update(window);
    SetFocus(field);
    // Die Endung bleibt außen vor: EM_SETSEL
    SendMessageW(field, 0xb1, 0, end as i64);
}
/// `false`: Der Name geht so nicht, das Feld bleibt.
pub unsafe fn finish_rename(window: u64) -> bool {
    let Some(app) = app(window) else { return true };
    // Solange eine Meldung dazu offen ist, fragt das niemand noch einmal.
    let Some(path) = app.renaming.take() else { return true };
    let mut new: String = String::from_utf16_lossy(&window_text(app.fields[RENAME])).trim().into();
    if app.pane().entries.iter().any(|entry| entry.path == path && !entry.folder && link::is_link(&entry.name)) && !new.is_empty() {
        new += &text(&name(&path)[name(&path).len() - 4..]);
    }
    if units(&new) != name(&path) {
        let failed = check(&new).err().map(String::from).or_else(|| (!disk::answers(&path)).then(|| disk::SILENT.into())).or_else(|| {
            let target = join(&parent(&path)?, &units(&new));
            match quick(window, Task::Rename(vec![(path.clone(), target.clone())])) {
                Ok(()) => {
                    desk::renamed(self::app(window)?, &path, &target);
                    let pane = self::app(window)?.pane_mut();
                    (pane.want, pane.show) = (vec![target], true);
                    pane.load(window);
                    None
                }
                Err(EXISTS | 183) => Some(format!("„{new}“ gibt es hier schon.")),
                Err(error) => Some(format!("Das ging nicht: {}.", disk::reason(error))),
            }
        });
        if let Some(text) = failed {
            tell(window, &text);
            if let Some(app) = self::app(window) {
                app.renaming = Some(path);
            }
            return false;
        }
    }
    true
}
/// Zeigt die Stelle, an der man gerade ist.
pub unsafe fn reveal(window: u64) {
    let client = size(window);
    let Some(app) = app(window).filter(|app| app.desk.is_none()) else { return };
    let index = app.tab().active;
    let grid = app.grid(index, app.layout(client).panes[index]);
    let pane = app.pane_mut();
    let cell = grid.cell(pane.cursor).moved(0, -grid.body.top);
    if !pane.shown.is_empty() {
        pane.scroll = pane.scroll.clamp((cell.bottom + 4 - grid.body.height()).min(cell.top), cell.top);
    }
}
unsafe fn open(window: u64, tab: bool) {
    let Some(app) = app(window) else { return };
    let pane = app.pane();
    if pane.place == Place::Bin {
        return;
    }
    if let Some(Entry { extra: Extra::Device { state: None, .. }, path, .. }) = pane.only() {
        return net::connect(path);
    }
    // Eine Verknüpfung auf einen Ordner öffnet ihn hier, alles andere löst `shell32` auf.
    let chosen: Vec<(Path, bool)> = pane.selected().map(|entry| match &entry.link {
        Some(link) if entry.kind == art::Kind::Folder => (link.target.clone(), true),
        _ => (entry.path.clone(), entry.folder),
    }).collect();
    let desk = app.desk.is_some();
    if let ([(path, true)], false) = (&chosen[..], desk) {
        return if tab { new_tab(window, Place::Folder(path.clone())) } else { go(window, Place::Folder(path.clone())) };
    }
    if chosen.len() > 12 && !sure(window, &format!("{} auf einmal öffnen?", view::count(chosen.len(), "Eintrag", "Einträge"))) {
        return;
    }
    for (path, folder) in chosen {
        if folder && desk {
            shell::window(&if path.first() == Some(&58) { "/papierkorb".into() } else { format!("\"{}\"", text(&path)) });
        } else if folder {
            new_tab(window, Place::Folder(path));
        } else {
            open_file(window, path);
        }
    }
}
fn open_file(window: u64, path: Path) {
    shell::apart(window, &path.clone(), true, move || unsafe { shell::open(window, &path) });
}
pub unsafe fn refused(window: u64, shell::Refused { path, error, choose }: shell::Refused) {
    match error {
        // ERROR_NO_ASSOCIATION: Archive kann „Dateien“ selbst, sonst sucht man wie bei Windows ein Programm aus.
        1155 if choose && ordner::archive::is_known(name(&path)) => extract(window, path),
        1155 if choose => shell::open_with(window, &path),
        _ => failed_open(window, &path, Err(error)),
    }
}
/// Was im Feld für den Pfad steht
pub unsafe fn go_to(window: u64, line: &str) {
    let line = line.trim().trim_matches('"');
    if line.eq_ignore_ascii_case("papierkorb") {
        return go(window, Place::Bin);
    }
    if line.starts_with('#') && ordner::tags::Query::read(line).is_some() {
        let query = app(window).map_or(line.into(), |app| app.tags.spelled(line));
        return go(window, Place::Tagged(query));
    }
    if line.eq_ignore_ascii_case("start") {
        return go(window, Place::Start);
    }
    if line.eq_ignore_ascii_case("netzwerk") {
        return go(window, Place::Network);
    }
    let mut target = [0u16; 1024];
    let length = ExpandEnvironmentStringsW(wide(line).as_ptr(), target.as_mut_ptr(), 1024) as usize;
    let expanded = String::from_utf16_lossy(&target[..length.clamp(1, 1024) - 1]);
    let Some(app) = app(window) else { return };
    // Ein Name allein gilt ab dem offenen Ordner.
    let path = if expanded.contains(':') || expanded.starts_with('\\') { shell::full(&expanded) } else {
        shell::full(&format!("{}\\{expanded}", app.pane().place.folder().map(|path| text(path)).unwrap_or_default()))
    };
    if let Some(server) = net::server_of(&path).filter(|_| !line.is_empty()) {
        // Wo man noch nicht angemeldet ist, führt der Pfad erst zur Anmeldung.
        if !net::is_known(&server) {
            return net::connect(&path);
        }
        if net::is_server(&path) {
            return go(window, Place::Folder(path));
        }
    }
    if !line.is_empty() && !disk::answers(&path) {
        return tell(window, disk::SILENT);
    }
    match ordner::work::Disk::info(&mut disk::Real, &path) {
        _ if line.is_empty() => {}
        Ok(info) if info.folder => go(window, Place::Folder(path)),
        Ok(_) => open_file(window, path),
        Err(_) => tell(window, &format!("„{line}“ gibt es nicht.")),
    }
}
unsafe fn failed_open(window: u64, path: &[u16], result: Result<(), u32>) {
    let name = text(name(path));
    match result {
        // ERROR_CANCELLED: Der Benutzer hat es sich anders überlegt.
        Ok(()) | Err(1223) => {}
        // ERROR_VIRUS_INFECTED: Kommt die Datei in Quarantäne, sagt das schon die Karte vom Virenschutz.
        Err(225) => if !taken_away(path) {
            tell(window, &format!("„{name}“ wurde nicht geöffnet. Der Virenschutz hat eine Bedrohung blockiert."));
        },
        // ERROR_ACCESS_DISABLED_BY_POLICY: Er konnte sie nicht prüfen, auch das sagt er selbst.
        Err(1260) => {}
        Err(error) => gui::trouble(window, NAME, &format!("„{name}“ ließ sich nicht öffnen."), error),
    }
}
/// Verschwindet die Datei gleich? Der Virenschutz schließt sie erst nach der Absage weg.
unsafe fn taken_away(path: &[u16]) -> bool {
    (0..50).any(|_| {
        let gone = ordner::work::Disk::info(&mut disk::Real, path).is_err();
        if !gone {
            disk::Sleep(20);
        }
        gone
    })
}
pub unsafe fn console(window: u64, folder: &[u16]) {
    if let Err(status) = shell::console(folder) {
        tell(window, if status == nt::Status::INSUFFICIENT_RESOURCES { "Mehr Tabs gehen in der Konsole nicht auf." } else { "Hier lässt sich die Konsole nicht öffnen." });
    }
}
unsafe fn paste_into(window: u64, place: Place) {
    let Some((files, cut)) = shell::paste(window) else { return };
    if cut {
        shell::clear_clipboard(window);
    }
    transfer(window, files, &place, cut);
}
/// Legt für alles Ausgewählte eine Verknüpfung in diesen Ordner. Wo Schreiben nicht erlaubt ist, bietet auch Windows den Schreibtisch an.
unsafe fn link_to(window: u64, folder: &[u16]) {
    let Some(app) = app(window) else { return };
    let chosen: Vec<_> = app.pane().selected().map(|entry| (entry.path.clone(), entry.title(), entry.folder, entry.link.clone())).collect();
    if !disk::answers(folder) {
        return tell(window, disk::SILENT);
    }
    let (mut steps, mut made) = (Vec::new(), Vec::new());
    for (path, title, is_folder, link) in chosen {
        // Eine Verknüpfung auf eine Verknüpfung gibt es nicht, dann eben noch eine auf dasselbe Ziel.
        let link = link.unwrap_or_else(|| Link { target: path.clone(), folder: if is_folder { Vec::new() } else { parent(&path).unwrap_or_default() }, ..Link::default() });
        let mut real = disk::Real;
        let taken = |name: &[u16]| ordner::work::Disk::info(&mut real, &join(folder, name)).is_ok();
        let name = units(&format!("{title} - Verknüpfung.lnk"));
        let to = shell::free_or(name, taken).map(|name| join(folder, &name));
        let done = to.ok_or(EXISTS).and_then(|to| {
            let data = link::write(&link, &disk::expanded(&link.target), is_folder).ok_or(206u32)?; // ERROR_FILENAME_EXCED_RANGE
            archive::save(&to, &data).map(|()| to)
        });
        match done {
            Ok(to) => {
                steps.push(Step::Copied { info: ordner::work::Disk::info(&mut disk::Real, &to).unwrap_or_default(), to: to.clone() });
                made.push(to);
            }
            Err(5) if shell::special(0x10).is_some_and(|desk| !same(&desk, folder)) => {
                if sure(window, "Hier lässt sich keine Verknüpfung anlegen. Auf dem Schreibtisch?") {
                    link_to(window, &shell::special(0x10).unwrap_or_default());
                }
                return;
            }
            Err(error) => return tell(window, &format!("Das ging nicht: {}.", disk::reason(error))),
        }
    }
    let Some(app) = self::app(window) else { return };
    if !steps.is_empty() {
        app.undo.push(steps);
    }
    if app.pane().place.folder().is_some_and(|own| same(own, folder)) {
        let pane = app.pane_mut();
        (pane.want, pane.show) = (made, true);
        pane.load(window);
    }
}
pub unsafe fn perform(window: u64, action: Action) {
    let Some(app) = app(window) else { return };
    if (matches!(app.pane().place, Place::Start | Place::Network) || app.pane().place.is_server()) && !app.can(action) {
        return;
    }
    match action {
        Action::Nothing | Action::Thumb(_) | Action::Caption(_) => {}
        Action::Roll(forward) => app.tab_scroll = app.strip(size(window)).page(forward),
        Action::Tab(at) => {
            (app.tab, app.renaming) = (at.min(app.tabs.len() - 1), None);
            sync(window);
        }
        Action::CloseTab(at) => close_tab(window, at),
        Action::NewTab => {
            new_tab(window, Place::Start);
        }
        Action::NewWindow => {
            let line = match &app.pane().place {
                Place::Start => String::new(),
                Place::Network => "/netzwerk".into(),
                Place::Bin => "/papierkorb".into(),
                Place::Folder(path) => format!("\"{}\"", text(path)),
                Place::Tagged(query) => format!("\"{query}\""),
            };
            shell::window(&line);
        }
        Action::Back | Action::Forward => {
            let pane = app.pane_mut();
            let now = (pane.place.clone(), pane.scroll);
            let (from, to) = if action == Action::Back { (&mut pane.back, &mut pane.forward) } else { (&mut pane.forward, &mut pane.back) };
            if let Some((place, scroll)) = from.pop() {
                to.push(now);
                enter(window, place, scroll);
            }
        }
        Action::Up => {
            if let Some(up) = net::above(&app.pane().place) {
                go(window, up);
            }
        }
        Action::Crumb(at) => {
            if let Some((_, place)) = view::crumbs(&app.pane().place).into_iter().nth(at) {
                go(window, place);
            }
        }
        Action::Side(at) => {
            if app.side.get(at).is_some_and(tree::Side::is_tags) {
                tree::toggle(window, at);
            } else if let Some(place) = app.side.get(at).map(|one| one.place.clone()) {
                go(window, place);
            }
        }
        Action::Twist(at) => tree::toggle(window, at),
        Action::Branch(what) => tree::run(window, what),
        Action::Label(at) => labels::toggle(window, at),
        Action::AddLabel => labels::ask(window, labels::Ask::Give),
        Action::NewLabel => labels::ask(window, labels::Ask::New),
        Action::LabelSide => labels::show(window),
        Action::Mark(mark) => labels::run(window, mark),
        Action::Bin => go(window, Place::Bin),
        Action::Start => go(window, Place::Start),
        Action::Network => go(window, Place::Network),
        Action::Connect | Action::SignIn(..) | Action::SignOut(..) | Action::Shares(..) | Action::Attach | Action::Unplug | Action::ForgetDevice => net::run(window, action),
        Action::Dialog(press) => connect::pressed(window, press),
        Action::List(index, favorites) => {
            app.tab_mut().active = index;
            store::set_number(KEY, start::SHOWS_FAVORITES, favorites.into());
            app.pane_mut().favorites = favorites;
            app.pane_mut().load(window);
        }
        Action::Favor | Action::Forget => {
            let paths = app.pane().paths();
            if !paths.is_empty() && !(if action == Action::Favor { start::favor(&paths) } else { start::forget(&paths) }) {
                tell(window, "Das ließ sich nicht merken.");
            }
            if let Some(app) = self::app(window) {
                app.tabs.iter_mut().flat_map(|tab| &mut tab.panes).filter(|pane| pane.place == Place::Start).for_each(|pane| pane.load(window));
            }
        }
        Action::Recent => {
            if !start::keep_recent(!start::keeps_recent()) {
                tell(window, "Das ließ sich nicht merken.");
            }
            if let Some(app) = self::app(window) {
                app.tabs.iter_mut().flat_map(|tab| &mut tab.panes).filter(|pane| pane.place == Place::Start).for_each(|pane| pane.load(window));
            }
        }
        Action::Reveal => {
            let Some(path) = app.pane().only().map(|entry| entry.path.clone()) else { return };
            go(window, Place::Folder(parent(&path).unwrap_or_default()));
            if let Some(app) = self::app(window) {
                (app.pane_mut().want, app.pane_mut().show) = (vec![path], true);
            }
        }
        Action::Clean(letter) => {
            let path = units(SPACE);
            failed_open(window, &path, shell::run(window, "open", &path, &format!("/aufraeumen {}:", text(&[letter])), &[]));
        }
        Action::Address => {
            app.address = true;
            let line = app.pane().place.folder().map_or_else(|| app.pane().place.title(), |path| text(path));
            let field = app.fields[ADDRESS];
            SetWindowTextW(field, wide(&line).as_ptr());
            update(window);
            SetFocus(field);
            SendMessageW(field, 0xb1, 0, -1);
        }
        Action::Look => {
            let pane = app.pane();
            let mut all: Vec<_> = LOOKS.iter().map(|one| Line::on(Action::As(one.0), one.1, &key_of(Action::As(one.0)), pane.view.look == one.0)).collect();
            all.push(Line::GAP);
            all.extend(SORTS.iter().take(4).map(|one| Line::on(Action::Sort(one.0), &format!("Nach {}", if one.0 == Sort::Time { "Zeit" } else { one.1 }), "", pane.view.sort == one.0)));
            all.extend([Line::GAP, menu::groups(pane)]);
            menu::show(window, Some(action), 0, &all);
        }
        Action::More => {
            let new = menu::fresh(app);
            let app = &*app;
            let all = [new, Line::GAP, Line::new(app, Action::Paste), Line::new(app, Action::Undo), Line::GAP,
                Line::new(app, Action::SelectAll), Line::on(Action::Hidden, "Versteckte Dateien zeigen", &key_of(Action::Hidden), app.hidden),
                Line::on(Action::LabelSide, "Tags links zeigen", "", labels::shown()), Line::GAP, Line::new(app, Action::NewWindow),
                Line::on(Action::Commands, "Befehl suchen", &key_of(Action::Commands), false)];
            menu::show(window, Some(action), 0, &all);
        }
        Action::As(look) => {
            app.pane_mut().view.look = look;
            app.renaming = None;
            remember(app.pane());
            reveal(window);
        }
        Action::Sort(sort) | Action::Column(_, sort) => {
            if let Action::Column(at, _) = action {
                app.tab_mut().active = at;
            }
            let hidden = app.hidden;
            let pane = app.pane_mut();
            // Beim ersten Klick das Naheliegende: Namen von A an, Neues und Großes zuerst
            let view = &mut pane.view;
            view.down = if view.sort == sort { !view.down } else { sort.is_time() || sort == Sort::Size };
            view.sort = sort;
            pane.arrange(hidden);
            remember(app.pane());
        }
        Action::Group(index, at) => {
            app.tab_mut().active = index;
            let hidden = app.hidden;
            let pane = app.pane_mut();
            let Some(title) = pane.groups.get(at).map(|group| group.title.clone()) else { return };
            if !pane.closed.remove(&title) {
                pane.closed.insert(title);
            }
            pane.arrange(hidden);
        }
        Action::Heads(at) => app.tab_mut().active = at,
        Action::Show(sort) => {
            app.pane_mut().view.columns ^= 1 << sort.number();
            remember(app.pane());
            // Aufnahmezeiten liest es erst, wenn sie jemand sehen will.
            app.pane_mut().load(window);
        }
        Action::MoreColumns => menu::more_columns(window),
        Action::GroupBy(group) => {
            let hidden = app.hidden;
            let pane = app.pane_mut();
            pane.view.group = group;
            pane.closed.clear();
            pane.arrange(hidden);
            pane.load(window);
            remember(app.pane());
            reveal(window);
        }
        Action::Everywhere => {
            let view = app.pane().view;
            // Der Papierkorb bleibt, wie er ist.
            let bin = memory(&Place::Bin);
            store::numbers(LOOKS_KEY).into_iter().filter(|one| one.0 != bin).for_each(|one| store::remove(LOOKS_KEY, &one.0));
            store::set_number(LOOKS_KEY, ALL_FOLDERS, view.pack());
            let hidden = app.hidden;
            for pane in app.tabs.iter_mut().flat_map(|tab| &mut tab.panes).filter(|pane| pane.place.folder().is_some()) {
                pane.view = view;
                pane.arrange(hidden);
                pane.load(window);
            }
        }
        Action::Split => {
            let tab = app.tab_mut();
            if tab.panes.len() > 1 {
                tab.panes.remove(1 - tab.active).unwatch();
                tab.active = 0;
                sync(window);
            } else {
                let place = tab.panes[0].place.clone();
                tab.panes.push(new_pane(place.clone()));
                tab.active = 1;
                enter(window, place, 0);
            }
        }
        Action::Preview => {
            app.preview_on = !app.preview_on;
            store::set_number(KEY, "Vorschau", app.preview_on.into());
        }
        Action::Peek => return peek::toggle(window),
        Action::Inside(act) => if let Some(Ok(view)) = app.preview.as_ref().map(|ready| &ready.shown) {
            view.borrow_mut().act(act);
        },
        Action::Hidden => {
            app.hidden = !app.hidden;
            store::set_number(KEY, "Versteckte", app.hidden.into());
            let hidden = app.hidden;
            app.tabs.iter_mut().flat_map(|tab| &mut tab.panes).for_each(|pane| pane.arrange(hidden));
            tree::refresh(window);
        }
        Action::Refresh => {
            app.pane_mut().load(window);
            if app.desk.is_none() {
                tree::refresh(window);
            }
        }
        Action::SelectAll => app.pane_mut().select(|_, _| true),
        Action::Invert => app.pane_mut().select(|_, old| !old),
        Action::Row(pane, at) => {
            app.tab_mut().active = pane;
            app.pane_mut().choose(at, false, false);
            open(window, false);
        }
        Action::Space(pane) => app.tab_mut().active = pane,
        Action::Open => open(window, false),
        Action::OpenTab => open(window, true),
        Action::OpenWith => {
            if let Some(path) = app.pane().only().map(|entry| entry.path.clone()) {
                shell::open_with(window, &path);
            }
        }
        Action::Copy | Action::Cut => {
            let paths = app.pane().paths();
            if paths.is_empty() || app.pane().place == Place::Bin {
                return;
            }
            let done = shell::copy_files(window, &paths, action == Action::Cut);
            let Some(app) = self::app(window) else { return };
            app.cut = if done && action == Action::Cut { (shell::GetClipboardSequenceNumber(), paths) } else { (0, Vec::new()) };
            if !done {
                tell(window, "Die Zwischenablage ist gerade besetzt.");
            }
        }
        Action::CopyPath => {
            let lines: Vec<String> = app.pane().paths().iter().map(|path| text(path)).collect();
            if !lines.is_empty() && !shell::copy_text(window, &lines.join("\r\n")) {
                tell(window, "Die Zwischenablage ist gerade besetzt.");
            }
        }
        Action::Paste => {
            let place = app.pane().place.clone();
            if place != Place::Bin {
                paste_into(window, place);
            }
        }
        Action::PasteInto => {
            let Some(path) = app.pane().only().filter(|_| app.can(action)).map(|entry| entry.path.clone()) else { return };
            paste_into(window, Place::Folder(path));
        }
        Action::Resize => {
            let paths: Vec<Path> = app.pane().selected().map(|entry| entry.path.clone()).collect();
            resize(window, &paths);
        }
        Action::Zip => {
            let from = app.pane().paths();
            let Some((folder, stem)) = packed_name(app) else { return };
            let to = join(&folder, &[&stem[..], &units(".zip")].concat());
            order(window, format!("{} packen", named(&from)), Task::Pack { from, to, lock: None });
        }
        Action::PackWith => {
            let from = app.pane().paths();
            let Some((folder, stem)) = packed_name(app) else { return };
            app.packing = Some(Packing { from, folder, seven: false, locked: false, names: true, fits: true, note: "", plain: true, same: true });
            app.secret = (false, false, false);
            SendMessageW(app.fields[SECRET], 0xcc, 0x2022, 0);
            let [name, one, two] = [PACK_NAME, SECRET, PACK_AGAIN].map(|at| app.fields[at]);
            SendMessageW(two, 0xcc, 0x2022, 0);
            SetWindowTextW(name, papierkorb::ended(&stem).as_ptr());
            (app.focus, app.keys) = (Action::PackName, true);
            [one, two].iter().for_each(|&field| _ = SetWindowTextW(field, wide("").as_ptr()));
            pack_told(window);
            update(window);
            SetFocus(name);
            SendMessageW(name, 0xb1, 0, -1);
        }
        Action::PackName | Action::PackAgain => drop(SetFocus(app.fields[if action == Action::PackName { PACK_NAME } else { PACK_AGAIN }])),
        Action::PackSeven(seven) => if let Some(packing) = &mut app.packing {
            packing.seven = seven;
        },
        Action::PackNames => if let Some(packing) = &mut app.packing {
            packing.names = !packing.names;
        },
        Action::PackLocked => {
            let Some(packing) = &mut app.packing else { return };
            packing.locked = !packing.locked;
            if packing.locked {
                (app.focus, app.keys) = (Action::Secret, true);
                let field = app.fields[SECRET];
                update(window);
                SetFocus(field);
            }
        }
        Action::PackGo => {
            if !app.packing.as_ref().is_some_and(|packing| packing.ready(app.secret.0)) {
                return;
            }
            let Some(packing) = app.packing.take() else { return };
            let ending = if packing.seven { ".7z" } else { ".zip" };
            let name = text(&window_text(app.fields[PACK_NAME]));
            let name = name.trim();
            // Whoever typed the ending gets it only once.
            let name = name.get(name.len().saturating_sub(ending.len())..).filter(|end| end.eq_ignore_ascii_case(ending)).map_or(name, |end| &name[..name.len() - end.len()]);
            let to = join(&packing.folder, &units(&format!("{name}{ending}")));
            let lock = packing.locked.then(|| ordner::work::Lock { password: connect::typed_secret(app.fields[SECRET]), names: packing.seven && packing.names });
            clear_secrets(window);
            app.named = Some(to.clone());
            order(window, format!("{} packen", named(&packing.from)), Task::Pack { from: packing.from, to, lock });
        }
        Action::PackLeave => {
            app.packing = None;
            clear_secrets(window);
        }
        Action::Extract => {
            // One after the other, each into its own folder
            let all: Vec<Path> = app.pane().selected().filter(|entry| is_archive(entry)).map(|entry| entry.path.clone()).collect();
            all.into_iter().for_each(|path| extract(window, path));
        }
        Action::Link => {
            if let Some(folder) = app.pane().place.folder().cloned() {
                link_to(window, &folder);
            }
        }
        Action::Console => {
            let pane = app.pane();
            let Some(folder) = pane.only().filter(|entry| entry.folder).map(|entry| entry.path.clone()).or(pane.place.folder().cloned()) else { return };
            console(window, &folder);
        }
        Action::RunAsAdmin => {
            if let Some(path) = app.pane().only().map(|entry| entry.path.clone()) {
                shell::apart(window, &path.clone(), false, move || unsafe { shell::run(window, "runas", &path, "", &parent(&path).unwrap_or_default()) });
            }
        }
        Action::RunAsAgent => {
            if let Some(path) = app.pane().only().map(|entry| entry.path.clone()) {
                let line = format!("/agent \"{}\"", String::from_utf16_lossy(&path));
                failed_open(window, &path, shell::run(window, "open", &SETTINGS.encode_utf16().collect::<Vec<_>>(), &line, &[]));
            }
        }
        Action::With(at) => {
            let (Some(path), Some(class)) = (app.pane().only().map(|entry| entry.path.clone()), app.offers.with.get(at).map(|one| one.class.clone())) else { return };
            if let Some(command) = assoc::command(assoc::Target::Class(&class), &[]) {
                shell::apart(window, &path.clone(), false, move || unsafe { shell::command(window, &command, &path) });
            }
        }
        Action::Extra(at) => {
            let Some((command, together)) = app.offers.extra.get(at).map(|one| (one.command.clone(), one.together)) else { return };
            let paths = app.pane().meant();
            if together {
                for line in assoc::handler::lines(&command, &paths) {
                    let program = assoc::program(&line).to_vec();
                    let rest = text(&line[program.len() + 2..]);
                    shell::apart(window, &program.clone(), false, move || unsafe { shell::run(window, "open", &program, rest.trim_start(), &[]) });
                }
                return;
            }
            // Mehr auf einmal startet auch Windows nicht.
            for path in paths.into_iter().take(15) {
                let command = command.clone();
                shell::apart(window, &path.clone(), false, move || unsafe { shell::command(window, &command, &path) });
            }
        }
        Action::Send(at) => {
            let paths = app.pane().paths();
            let Some((_, target)) = (at < app.offers.send.len()).then(|| app.offers.send.swap_remove(at)) else { return };
            match target {
                menu::Send::Link(folder) => link_to(window, &folder),
                menu::Send::Folder(folder) => transfer(window, paths, &Place::Folder(folder), false),
                menu::Send::Program(program) => {
                    let line = paths.iter().map(|path| format!("\"{}\"", text(path))).collect::<Vec<_>>().join(" ");
                    shell::apart(window, &program.clone(), false, move || unsafe { shell::run(window, "open", &program, &line, &[]) });
                }
            }
        }
        Action::Across(moving) if app.can(action) => {
            let to = app.tab().panes[1 - app.tab().active].place.clone();
            let paths = app.pane().paths();
            transfer(window, paths, &to, moving);
        }
        Action::Across(_) => {}
        Action::Delete if app.pane().place != Place::Bin => {
            let paths = app.pane().paths();
            if !paths.is_empty() {
                transfer(window, paths, &Place::Bin, true);
            }
        }
        Action::Delete | Action::Destroy => {
            let paths = app.pane().paths();
            let names: Vec<Path> = app.pane().selected().map(|entry| entry.name.clone()).collect();
            if !paths.is_empty() && sure(window, &format!("{} für immer löschen? Das lässt sich nicht zurücknehmen.", named(&names))) {
                if self::app(window).is_some_and(|app| app.pane().place == Place::Bin) {
                    return destroy(window, &paths);
                }
                order(window, format!("{} löschen", named(&names)), Task::Delete(paths));
            }
        }
        Action::Restore => {
            let chosen: Vec<_> = app.pane().selected().filter_map(Entry::thrown).collect();
            let all = if chosen.is_empty() { app.pane().entries.iter().filter_map(Entry::thrown).collect() } else { chosen };
            if !all.is_empty() {
                let names: Vec<Path> = all.iter().map(|one: &ordner::work::Thrown| one.from.clone()).collect();
                order(window, format!("{} wiederherstellen", named(&names)), Task::Restore(all));
            }
        }
        Action::Empty => {
            if sure(window, "Den Papierkorb leeren? Was darin liegt, ist danach für immer weg.") {
                let paths: Vec<Path> = papierkorb::items().into_iter().map(|item| item.now).collect();
                let left = papierkorb::empty();
                labels::emptied(window, &paths);
                if let Some(app) = self::app(window) {
                    app.tabs.iter_mut().flat_map(|tab| &mut tab.panes).filter(|pane| pane.place == Place::Bin).for_each(|pane| pane.load(window));
                }
                if left.is_err() {
                    tell(window, "Ein Teil ließ sich nicht löschen, wahrscheinlich ist er noch geöffnet.");
                }
            }
        }
        Action::Undo => {
            if let Some(steps) = app.undo.pop() {
                order(window, "Rückgängig machen".into(), Task::Undo(steps));
            }
        }
        Action::Rename => {
            // Der Name eines Laufwerks steht in seinen Eigenschaften, ändern darf ihn nur ein Administrator.
            if let Some(path) = app.pane().only().filter(|entry| entry.is_drive()).map(|entry| entry.path.clone()) {
                properties(window, &[path]);
            } else if app.can(action) {
                start_rename(window);
            }
        }
        Action::Properties => {
            let pane = app.pane();
            let mut paths: Vec<Path> = pane.selected().map(|entry| entry.path.clone()).collect();
            if paths.is_empty() {
                paths.extend(pane.place.folder().cloned());
            }
            if app.can(action) {
                properties(window, &paths);
            }
        }
        Action::Fresh(at) => {
            if let Some((path, _)) = app.offers.fresh.get(at).cloned() {
                create_from(window, path);
            }
        }
        Action::Templates => {
            let program = units(SETTINGS);
            failed_open(window, &program, shell::run(window, "open", &program, "ms-settings:vorlagen", &[]));
        }
        Action::NewFolder | Action::NewFile => create_new(window, action == Action::NewFolder),
        Action::Pause => jobs::pause(!jobs::paused()),
        Action::Stop => jobs::stop(),
        Action::Unfold => {
            app.unfolded = !app.unfolded;
            store::set_number(KEY, "Verlauf", app.unfolded.into());
        }
        Action::All => app.all = !app.all,
        Action::Answer(at) => {
            let all = core::mem::take(&mut app.all);
            jobs::answer([Choice::Replace, Choice::Both, Choice::Skip, Choice::Stop][at.min(3)], all);
            if let Some(job) = &mut app.job {
                job.question = None;
            }
        }
        Action::Secret => drop(SetFocus(app.fields[SECRET])),
        Action::ShowSecret => {
            app.secret.1 = !app.secret.1;
            for field in [app.fields[PACK_AGAIN], app.fields[SECRET]] {
                // EM_SETPASSWORDCHAR
                SendMessageW(field, 0xcc, if app.secret.1 { 0 } else { 0x2022 }, 0);
                repaint(field);
            }
            SetFocus(app.fields[SECRET]);
        }
        Action::KeepSecret => app.secret.2 = !app.secret.2,
        Action::Unlock => {
            let (field, keep) = (app.fields[SECRET], app.secret.2);
            let secret = connect::typed_secret(field);
            if secret.is_empty() {
                return;
            }
            if let Some(locked) = app.job.as_mut().and_then(|job| job.locked.as_mut()) {
                locked.checking = true;
            }
            jobs::unlock(secret, keep);
            SetWindowTextW(field, wide("").as_ptr());
        }
        // What waits behind it comes next all the same.
        Action::LeaveLocked => {
            if let Some(job) = &mut app.job {
                job.locked = None;
            }
            SetWindowTextW(app.fields[SECRET], wide("").as_ptr());
            jobs::leave_locked();
        }
        Action::Close => (app.report, app.commands) = (None, false),
        Action::Again | Action::Admin => {
            let Some(task) = app.report.take().and_then(|report| report.again) else { return };
            if action == Action::Again {
                return order(window, "Noch einmal".into(), task);
            }
            match line(&task).and_then(|line| shell::as_admin(&line)) {
                Some(0) => {}
                Some(error) => tell(window, &format!("Auch als Administrator ging nicht alles: {}.", disk::reason(error))),
                None => return,
            }
            if let Some(app) = self::app(window) {
                app.tabs.iter_mut().flat_map(|tab| &mut tab.panes).for_each(|pane| pane.load(window));
            }
        }
        Action::Commands => labels::ask(window, labels::Ask::Command),
        Action::Command(at) if app.asks != labels::Ask::Command => {
            SetFocus(window);
            labels::chosen(window, at);
            if let Some(app) = self::app(window) {
                app.commands = false;
            }
        }
        Action::Command(at) => {
            let found = app.found().get(at).map(|one| one.0);
            app.commands = false;
            SetFocus(window);
            if let Some(action) = found {
                perform(window, action);
            }
        }
    }
}
/// Das Fenster dafür gehört `shell32`, so öffnen es auch andere Programme.
pub unsafe fn properties(window: u64, paths: &[Path]) {
    let list: Vec<u16> = paths.iter().flat_map(|path| path.iter().copied().chain([0])).chain([0]).collect();
    if shell::NyuShowProperties(window, list.as_ptr()) == 0 {
        tell(window, "Das gibt es nicht mehr.");
    }
}
/// Löscht Einträge aus dem Papierkorb, samt dem Zettel mit ihrer Herkunft.
unsafe fn destroy(window: u64, paths: &[Path]) {
    let failed = paths.iter().filter(|path| papierkorb::find(path).is_none_or(|item| item.destroy().is_err())).count();
    labels::emptied(window, paths);
    if let Some(app) = app(window) {
        app.pane_mut().load(window);
    }
    if failed > 0 {
        tell(window, &format!("{} ließ sich nicht löschen.", view::count(failed, "Eintrag", "Einträge")));
    }
}

/// Holt die Vorschau für das, was gerade ausgewählt ist.
pub unsafe fn ask_preview(window: u64) {
    let Some(app) = app(window) else { return };
    let wanted = app.pane().only().filter(|entry| app.preview_on && !entry.folder && preview::possible(entry.kind, &entry.path)).map(|entry| (entry.path.clone(), entry.time));
    if app.asked != wanted {
        app.asked = wanted.clone();
        match wanted {
            Some((path, time)) => preview::ask(window, 0, path, time, (layer::scale().to(view::CARD.0), layer::scale().to(view::CARD.1))),
            None => app.preview = None,
        }
    }
    peek::follow(window);
}
