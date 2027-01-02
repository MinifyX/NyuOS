// SPDX-License-Identifier: GPL-2.0-or-later
//! „Dateien“: der Dateimanager. Was mit Dateien geschieht, entscheidet `ordner::work`, hier steht das Fenster darum herum.
//! Das Fenster selbst wartet nie auf einen Datenträger: Gelesen, kopiert und für die Vorschau gerechnet wird in anderen Threads
//! und Prozessen.
#![allow(clashing_extern_declarations)] // CreateThread: `fetch.rs` läuft auch mit 32 Bit und gibt den Einsprung als Zahl an.
#![no_std]
#![no_main]
#![allow(clippy::missing_safety_doc)]
extern crate alloc;

mod act;
mod archive;
mod art;
mod connect;
mod desk;
mod disk;
mod fetch;
mod folder;
mod job;
mod jobs;
mod labels;
mod layer;
mod menu;
mod net;
mod peek;
mod preview;
mod real;
mod shell;
mod signs;
mod start;
#[path = "../../einstellungen/src/store.rs"]
#[allow(dead_code)] // Texte braucht nur das andere Programm.
mod store;
mod tree;
#[path = "../../monitor/src/ui.rs"]
#[allow(dead_code)] // Kurven und Seiten hat nur der Systemmonitor.
mod ui;
mod view;

use act::*;
use alloc::{boxed::Box, collections::BTreeMap, format, string::String, vec, vec::Vec};
use client::kernel32::*;
use core::{cell::RefCell, ptr::null, sync::atomic::{AtomicU32, Ordering::Relaxed}};
use folder::{Listing, Look, Pane, Place, Sort};
use grafik::{tabs::Button, Rect};
use gui::{*, size};
use nt::shortcut::{Act, IN_FILES};
use ordner::{names::*, work::{Step, Task}, Path};

#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn GetMessageW(message: *mut [u64; 6], window: u64, from: u32, to: u32) -> i32;
    fn TranslateMessage(message: *const [u64; 6]) -> i32;
    fn DispatchMessageW(message: *const [u64; 6]) -> i64;
    fn PostQuitMessage(code: i32);
    fn CreatePopupMenu() -> u64;
    fn AppendMenuW(menu: u64, flags: u32, number: u64, text: *const u16) -> i32;
    fn TrackPopupMenu(menu: u64, flags: u32, x: i32, y: i32, reserved: i32, window: u64, area: *const Rect) -> i32;
    fn DestroyMenu(menu: u64) -> i32;
    fn GetWindowTextLengthW(window: u64) -> i32;
    fn NyuSetMenuLook(menu: u64, tiles: u32) -> i32;
    fn ClientToScreen(window: u64, point: *mut grafik::Point) -> i32;
    fn MonitorFromPoint(point: grafik::Point, otherwise: u32) -> u64;
    fn GetMonitorInfoW(monitor: u64, info: *mut u32) -> i32;
}
#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn CreateCompatibleBitmap(dc: u64, width: i32, height: i32) -> u64;
    fn BitBlt(to: u64, x: i32, y: i32, width: i32, height: i32, from: u64, from_x: i32, from_y: i32, code: u32) -> i32;
}
const CLASS: &str = "NyuDateien";
const NAME: &str = "Dateien";
const KEY: &str = r"Software\NyuOS\Dateien";
const LOOKS_KEY: &str = r"Software\NyuOS\Dateien\Ansichten";
const TICK: u64 = 1;
/// Solange der Regenbogen über den Balken läuft
const SHINE: u64 = 0x4e79_7533;
/// Solange Tabs auf ihren Platz gleiten
const GLIDE: u64 = 0x4e79_7534;
/// Felder zum Tippen
const FIND: usize = 0;
const ADDRESS: usize = 1;
const RENAME: usize = 2;
const COMMAND: usize = 3;
/// Password of an archive
const SECRET: usize = 4;
/// Name of a new archive, and its password once more. The password itself goes into `SECRET`.
const PACK_NAME: usize = 5;
const PACK_AGAIN: usize = 6;
const FIELD_COUNT: usize = 7;
/// These stand on a card, on the desktop too.
const ON_CARD: [(usize, Action); 3] = [(SECRET, Action::Secret), (PACK_NAME, Action::PackName), (PACK_AGAIN, Action::PackAgain)];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    Nothing,
    Tab(usize),
    CloseTab(usize),
    NewTab,
    /// Pfeile neben vielen Tabs
    Roll(bool),
    /// Knopf des Fensters. Was er tut, weiß `user32`, siehe `border`.
    Caption(Button),
    NewWindow,
    Back,
    Forward,
    Up,
    Address,
    Crumb(usize),
    Side(usize),
    /// Der Pfeil davor
    Twist(usize),
    Branch(tree::Branch),
    /// Tag an dieser Stelle der Liste: Die Auswahl bekommt oder verliert ihn.
    Label(usize),
    /// Feld zum Tippen eines Tags für die Auswahl
    AddLabel,
    /// Einen Tag nur anlegen
    NewLabel,
    /// Tags in der Seitenleiste zeigen oder nicht
    LabelSide,
    /// Befehl für den Tag, auf den rechts geklickt wurde
    Mark(labels::Mark),
    /// Überschrift einer Gruppe
    Group(usize, usize),
    /// Leere Stelle neben den Spaltenköpfen
    Heads(usize),
    /// Spalte zeigen oder nicht
    Show(Sort),
    MoreColumns,
    GroupBy(Option<Sort>),
    Everywhere,
    Bin,
    Start,
    Network,
    /// Fenster „Verbinden“ öffnen
    Connect,
    /// Knöpfe an einem Gerät auf der Seite „Netzwerk“
    SignIn(usize, usize),
    SignOut(usize, usize),
    Shares(usize, usize),
    /// Die ausgewählte Freigabe als Laufwerk verbinden
    Attach,
    /// Ein Netzlaufwerk trennen
    Unplug,
    ForgetDevice,
    /// Im Fenster „Verbinden“
    Dialog(connect::Press),
    /// Auswahl in der Vorschau rechts
    Inside(leseblatt::view::Act),
    /// Startseite in diesem der beiden Ordner: zuletzt Benutztes oder Favoriten
    List(usize, bool),
    /// Zu den Favoriten oder wieder heraus
    Favor,
    /// Aus „Zuletzt benutzt“ nehmen
    Forget,
    /// „Zuletzt benutzt“ merken und zeigen oder nicht
    Recent,
    /// Den Ordner öffnen, in dem es liegt
    Reveal,
    /// Zeigt in „Speicherplatz“, was dieses Laufwerk belegt.
    Clean(u16),
    /// Eintrag in einem der beiden Ordner
    Row(usize, usize),
    /// Fläche eines Ordners, auf der nichts liegt
    Space(usize),
    Thumb(usize),
    Column(usize, Sort),
    Sort(Sort),
    Look,
    As(Look),
    More,
    Split,
    Preview,
    /// Die große Vorschau nach der Leertaste
    Peek,
    Hidden,
    Refresh,
    SelectAll,
    Invert,
    Open,
    OpenTab,
    OpenWith,
    Copy,
    Cut,
    Paste,
    CopyPath,
    /// In den ausgewählten Ordner einfügen, wie beim Rechtsklick darauf
    PasteInto,
    Zip,
    Extract,
    Link,
    /// Bilder kleiner oder größer machen, mit dem Programm „Bildgröße“
    Resize,
    Console,
    RunAsAdmin,
    /// Abgeschottet, siehe „KI-Agenten“ in den Einstellungen
    RunAsAgent,
    Properties,
    /// Aus `offers`, solange das Menü offen ist
    With(usize),
    Send(usize),
    Extra(usize),
    /// Auf die andere Seite, `true` = verschieben
    Across(bool),
    Rename,
    /// In den Papierkorb
    Delete,
    /// Für immer
    Destroy,
    Undo,
    NewFolder,
    NewFile,
    /// Neu nach einer eigenen Vorlage
    Fresh(usize),
    /// Die Vorlagen in den Einstellungen
    Templates,
    Restore,
    Empty,
    Pause,
    Stop,
    /// Verlauf und Einzelheiten dazu
    Unfold,
    /// Antwort auf die Frage nach gleichen Namen, `All` gilt für alle weiteren
    Answer(usize),
    All,
    /// The question for a password: the field, show what stands in it, keep it for the next archives, and the two buttons
    Secret,
    ShowSecret,
    KeepSecret,
    Unlock,
    LeaveLocked,
    /// Opens the card for a new archive, and what can be pressed on it
    PackWith,
    PackName,
    PackAgain,
    PackSeven(bool),
    PackLocked,
    PackNames,
    PackGo,
    PackLeave,
    Close,
    Again,
    Admin,
    Commands,
    Command(usize),
}
/// Was die gedrückte Maus gerade macht
pub enum Drag {
    None,
    /// Auf einem Eintrag gedrückt, noch nicht bewegt. `solo`: Beim Loslassen bleibt nur er ausgewählt.
    Ready { from: (i32, i32), at: usize, solo: bool },
    /// `away`: Die Maus ist über einem anderen Programm.
    /// `from` ist, wo es losging.
    Files { from: (i32, i32), at: (i32, i32), to: Option<Place>, copies: bool, over: Option<Action>, away: bool },
    /// Rahmen zum Auswählen, senkrecht ab dem Anfang des Inhalts.
    Band { pane: usize, from: (i32, i32), to: (i32, i32) },
    /// Der vordere Tab, bewegt wird er erst nach ein paar Punkten Weg, siehe `App::shift`.
    Tab { from: (i32, i32), moves: bool },
    /// `grab` ist der Abstand der Maus zum oberen Ende des Griffs.
    Thumb { pane: usize, grab: i32 },
}
pub enum Overlay {
    Question,
    Locked,
    Packing,
    Report,
    Commands,
}
/// A new archive before it starts
pub struct Packing {
    from: Vec<Path>,
    folder: Path,
    seven: bool,
    locked: bool,
    /// Hide the names too, only 7z can do that.
    names: bool,
    /// Can it be called like that?
    fits: bool,
    /// How good the password is
    note: &'static str,
    /// No umlauts or other signs in it, which every program reads the same way
    plain: bool,
    /// Both are the same.
    same: bool,
}
impl Packing {
    fn ready(&self, typed: bool) -> bool {
        self.fits && (!self.locked || typed && self.same)
    }
}
pub struct Report {
    failed: Vec<(Path, u32)>,
    again: Option<Task>,
}
pub struct Tab {
    panes: Vec<Pane>,
    active: usize,
}
pub struct App {
    tabs: Vec<Tab>,
    tab: usize,
    tab_scroll: i32,
    shift: grafik::shift::Shift,
    /// Vorderer Tab, Anzahl und Breite: Ändert sich davon etwas, kommt der vordere wieder ins Bild.
    tabs_seen: (usize, usize, i32),
    /// Ist es das vordere Fenster?
    front: bool,
    maximized: bool,
    letters: RefCell<grafik::TextCache>,
    /// Was das offene Menü anbietet
    offers: menu::Offers,
    side: Vec<tree::Side>,
    tree: tree::Tree,
    fields: [u64; FIELD_COUNT],
    /// Statt der Pfadleiste steht das Feld zum Tippen da.
    address: bool,
    renaming: Option<Path>,
    /// Sobald das Neue gelesen ist, bekommt es einen Namen.
    rename_next: bool,
    commands: bool,
    query: String,
    asks: labels::Ask,
    tags: ordner::tags::Tags,
    /// Größe und Zeit der Liste, als sie zuletzt gelesen wurde
    tags_state: Option<(u64, u64)>,
    chosen: usize,
    hidden: bool,
    preview_on: bool,
    preview: Option<preview::Finished>,
    peek: Option<peek::Peek>,
    /// Wofür zuletzt eine Vorschau gefragt wurde
    asked: Option<(Path, u64)>,
    icons: BTreeMap<Path, u64>,
    undo: Vec<Vec<Step>>,
    /// Ausgeschnitten, gilt nur für diesen Stand der Zwischenablage.
    cut: (u32, Vec<Path>),
    job: Option<jobs::State>,
    /// Der Verlauf dazu ist aufgeklappt.
    unfolded: bool,
    pass: job::Pass,
    all: bool,
    /// For the question for a password: is something in the field, can it be read, and does it stay for the next archives?
    secret: (bool, bool, bool),
    packing: Option<Packing>,
    /// The last archive whose name was chosen on the card
    named: Option<Path>,
    report: Option<Report>,
    notice: Option<String>,
    free: Option<(u64, u64)>,
    drag: Drag,
    /// Zuletzt getippte Buchstaben und wann
    typed: (String, u64),
    pub fonts: [u64; 3],
    pub hot: Option<Action>,
    pub focus: Action,
    pub keys: bool,
    pressed: Option<Action>,
    /// Ein Menü oder Dialog ist offen, solange geschieht nichts Neues.
    busy: bool,
    /// Nur, wenn dieses Programm den Schreibtisch zeichnet
    desk: Option<desk::Desk>,
    cache: grafik::TextCache,
    /// Wer womit verbunden war, siehe `net::state`
    net: String,
    /// Nur, wenn dies das Fenster „Verbinden“ ist
    connect: Option<connect::Connect>,
    /// Text und Neigung des Stapels, der gerade am Zeiger hängt
    carried: Option<(String, i32)>,
}
/// Wie bei `NyuSetTint`, gilt ab dem nächsten Zeichnen.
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

impl App {
    fn tab(&self) -> &Tab {
        &self.tabs[self.tab]
    }
    fn tab_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.tab]
    }
    /// Der Ordner, für den Tasten und Leiste gelten
    fn pane(&self) -> &Pane {
        &self.tab().panes[self.tab().active]
    }
    fn pane_mut(&mut self) -> &mut Pane {
        let tab = &mut self.tabs[self.tab];
        &mut tab.panes[tab.active]
    }
    fn overlay(&self) -> Option<Overlay> {
        if self.job.as_ref().is_some_and(|job| job.question.is_some()) {
            Some(Overlay::Question)
        } else if self.job.as_ref().is_some_and(|job| job.locked.is_some()) {
            Some(Overlay::Locked)
        } else if self.packing.is_some() {
            Some(Overlay::Packing)
        } else if self.report.is_some() {
            Some(Overlay::Report)
        } else {
            self.commands.then_some(Overlay::Commands)
        }
    }
    fn is_cut(&self, entry: &folder::Entry) -> bool {
        !self.cut.1.is_empty() && self.cut.0 == unsafe { shell::GetClipboardSequenceNumber() } && self.cut.1.contains(&entry.path)
    }
    /// Freier Platz dort, wo man gerade ist
    fn measure(&mut self, window: u64) {
        self.free = match &self.pane().place {
            Place::Start | Place::Network | Place::Tagged(_) => None, // Dort steht es auf jeder Karte.
            // Einen anderen Rechner fragt das Fenster nie selbst.
            Place::Folder(path) if disk::is_far(path) => net::space(window, path),
            place => Some(place.folder().cloned().unwrap_or_else(|| units("C:\\"))).and_then(|path| disk::space(&path)),
        };
    }
    /// Schiebt die Felder an ihren Platz oder versteckt sie.
    unsafe fn arrange(&self, window: u64, client: Rect) {
        let (path, find) = self.bar_places(client);
        let inner = |area: Rect| Rect { left: area.left + 8, right: area.right - 6, top: area.top + 6, bottom: area.bottom - 4 };
        let over = self.overlay().is_some();
        let command = App::commands_area(client);
        let places = [(!over).then(|| inner(find)), (self.address && !over).then(|| inner(path)), self.rename_place(client).filter(|_| !over),
            matches!(self.overlay(), Some(Overlay::Commands)).then(|| Rect { left: command.left + 24, right: command.right - 24, top: command.top + 21, bottom: command.top + 43 }),
            None, None, None];
        let places: [Option<Rect>; FIELD_COUNT] = core::array::from_fn(|at| places[at].or_else(|| self.card_place(client, at)));
        for (field, place) in self.fields.into_iter().zip(places) {
            let area = place.unwrap_or_default();
            if place.is_none() && GetFocus() == field {
                SetFocus(window); // Sonst blinkt der Strich weiter.
            }
            // SWP_NOZORDER, SWP_NOACTIVATE, dazu zeigen oder verstecken
            SetWindowPos(field, 0, area.left, area.top, area.width(), area.height(), if place.is_some() { 0x54 } else { 0x97 });
        }
    }
}

unsafe fn paint(window: u64) {
    if app(window).is_some_and(|app| app.desk.is_some()) {
        let mut info = Paint::default();
        BeginPaint(window, &mut info);
        EndPaint(window, &info);
        let look = ui::screen();
    gui::use_shade(look[26]);
    TINT.store(look[19], Relaxed);
        return desk::draw(window);
    }
    paint_with(window, |client, dc| {
        if let Some(app) = app(window) {
            app.view(client, dc);
        }
    });
}
unsafe fn paint_with(window: u64, work: impl FnOnce(Rect, u64)) {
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
    work(client, dc);
    BitBlt(screen, 0, 0, client.right, client.bottom, dc, 0, 0, 0x00cc_0020);
    SelectObject(dc, old);
    DeleteDC(dc);
    DeleteObject(bitmap);
    EndPaint(window, &info);
}
/// Nach jeder Änderung: Grenzen prüfen, Felder schieben, Vorschau holen, neu zeichnen
unsafe fn update(window: u64) {
    if app(window).is_some_and(|app| app.desk.is_some()) {
        return desk::update(window);
    }
    let client = size(window);
    let Some(app) = app(window) else { return };
    let layout = app.layout(client);
    for (index, &area) in layout.panes.iter().enumerate() {
        let grid = app.grid(index, area);
        let most = (grid.height() - grid.body.height()).max(0);
        let pane = &mut app.tab_mut().panes[index];
        // Solange noch gelesen wird, bleibt die Stelle, an die es zurückgehen soll.
        if !pane.loading {
            pane.scroll = pane.scroll.clamp(0, most);
        }
    }
    if let Some(side) = layout.side {
        let height = tree::top(&app.side, app.side.len()) + tree::EDGE;
        app.tree.scroll = app.tree.scroll.clamp(0, (height - side.height()).max(0));
    }
    app.maximized = style(window) & 0x0100_0000 != 0;
    // The card for the password closes by itself, then the keys belong to the list again.
    if app.overlay().is_none() && matches!(app.focus, Action::Secret | Action::ShowSecret | Action::KeepSecret | Action::Unlock | Action::LeaveLocked) {
        app.focus = Action::Space(app.tab().active);
    }
    let (strip, seen) = (app.strip(client), (app.tab, app.tabs.len(), client.right));
    app.tab_scroll = if app.tabs_seen == seen { strip.scroll } else { strip.revealed() };
    app.tabs_seen = seen;
    app.arrange(window, client);
    ask_preview(window);
    repaint(window);
}
unsafe fn act(window: u64, action: Action) {
    let Some(app) = app(window) else { return };
    if app.busy || app.desk.is_some() && !desk::allows(action) || app.renaming.is_some() && !finish_rename(window) {
        return;
    }
    let Some(app) = self::app(window) else { return };
    app.busy = true;
    app.notice = None;
    perform(window, action);
    if let Some(app) = self::app(window) {
        app.busy = false;
        // Was es nicht mehr gibt, kann auch nicht ausgewählt sein.
        if !app.view(size(window), 0).items.iter().any(|item| item.1 == app.focus) && (app.desk.is_none() || app.overlay().is_none()) {
            app.focus = Action::Space(app.tab().active);
        }
        update(window);
    }
}
/// Während etwas läuft, schaut das Fenster öfter nach.
unsafe fn tick(window: u64) {
    if app(window).is_some_and(|app| app.desk.is_some()) {
        return desk::tick(window);
    }
    SetTimer(window, TICK, if jobs::state().is_some() { 80 } else { 400 }, 0);
}
unsafe fn ticked(window: u64) {
    let Some(app) = app(window) else { return };
    let asked = app.job.as_ref().and_then(jobs::State::locked);
    let had = (app.job.is_some(), app.job.as_ref().is_some_and(|job| job.question.is_some()));
    app.job = jobs::state();
    let asks = app.job.as_ref().and_then(jobs::State::locked);
    let has = (app.job.is_some(), app.job.as_ref().is_some_and(|job| job.question.is_some()));
    if had.0 != has.0 || app.desk.is_some() {
        tick(window);
    }
    let Some(app) = self::app(window) else { return };
    if has.1 && !had.1 {
        (app.focus, app.keys) = (Action::Answer(1), true);
        if app.desk.is_none() {
            SetFocus(window);
        }
    }
    let (front, now) = (app.front.then_some(app.tab), GetTickCount64());
    for (at, pane) in app.tabs.iter_mut().enumerate().flat_map(|(at, tab)| tab.panes.iter_mut().map(move |pane| (at, pane))) {
        // Was auf einem anderen Rechner geschieht, meldet auch niemand.
        let every = match &pane.place {
            Place::Start => start::EVERY,
            Place::Network => net::EVERY,
            Place::Tagged(_) => folder::FAR_EVERY,
            _ if pane.far => folder::FAR_EVERY,
            _ => u64::MAX,
        };
        let due = front == Some(at) && !pane.loading && now - pane.read > every;
        if due || pane.changed() {
            pane.load(window);
        }
    }
    if app.desk.is_none() {
        labels::fresh(window);
        let Some(app) = self::app(window) else { return };
        let state = net::state();
        if app.net != state {
            app.net = state;
            tree::refresh(window);
            net::changed(window);
        } else if app.pane().far {
            app.measure(window); // Alte Zahlen lässt es im Hintergrund neu messen.
        }
    }
    settle(window);
    tree::hover(window);
    let Some(app) = self::app(window) else { return };
    // Beim Ziehen an den Rand rollt der Inhalt mit.
    if app.desk.is_none() && matches!(app.drag, Drag::Files { .. } | Drag::Band { .. }) {
        let mut point = grafik::Point::default();
        GetCursorPos(&mut point);
        ScreenToClient(window, &mut point);
        let index = app.tab().active;
        let body = app.grid(index, app.layout(size(window)).panes[index]).body;
        let by = if point.y < body.top + 16 { -LINE } else if point.y > body.bottom - 16 { LINE } else { 0 };
        if by != 0 {
            app.pane_mut().scroll += by;
            moved(window, point.x, point.y);
            return update(window);
        }
    }
    if had.0 || has.0 {
        update(window);
        shine(window);
    }
    if asks.is_some() && asks != asked {
        ask_secret(window);
    }
}
/// A new question for a password: the field is empty and has the keyboard.
unsafe fn ask_secret(window: u64) {
    let Some(app) = app(window) else { return };
    let field = app.fields[SECRET];
    if let Some(locked) = app.job.as_ref().and_then(|job| job.locked.as_ref()).filter(|locked| !locked.wrong) {
        app.secret = (false, false, app.secret.2 && !locked.next.is_empty());
        // EM_SETPASSWORDCHAR
        SendMessageW(field, 0xcc, 0x2022, 0);
    }
    SetWindowTextW(field, wide("").as_ptr());
    let Some(app) = self::app(window) else { return };
    (app.focus, app.keys, app.secret.0) = (Action::Secret, true, false);
    SetFocus(field);
    update(window);
}
/// Something changed in the fields for a new archive.
unsafe fn pack_told(window: u64) {
    let Some(app) = app(window) else { return };
    let Some(packing) = &mut app.packing else { return };
    let name = String::from_utf16_lossy(&window_text(app.fields[PACK_NAME]));
    packing.fits = check(name.trim()).is_ok();
    let (one, two) = (connect::typed_secret(app.fields[SECRET]), connect::typed_secret(app.fields[PACK_AGAIN]));
    packing.note = ordner::archive::pack::strength(core::str::from_utf8(&one).unwrap_or(""));
    packing.plain = one.is_ascii();
    packing.same = krypto::same(&one, &two);
}
/// Nothing of a password stays in the fields.
unsafe fn clear_secrets(window: u64) {
    let Some(app) = app(window) else { return };
    for field in [app.fields[SECRET], app.fields[PACK_AGAIN]] {
        SetWindowTextW(field, wide("").as_ptr());
    }
}
/// Is this one of the fields on a card?
fn on_card(number: u64) -> bool {
    ON_CARD.iter().any(|one| one.0 as u64 + 10 == number & 0xffff)
}
/// Messages from the field for the password, in the window as well as on the card of the desktop
unsafe fn secret_told(window: u64, which: u64, what: u64) {
    let Some(app) = app(window) else { return };
    let Some(own) = ON_CARD.iter().find(|one| one.0 as u64 + 10 == which & 0xffff).map(|one| one.1) else { return };
    match what {
        // EN_CHANGE
        0x300 => {
            let full = GetWindowTextLengthW(app.fields[SECRET]) > 0;
            if core::mem::replace(&mut app.secret.0, full) != full || app.packing.is_some() {
                pack_told(window);
                update(window);
            }
        }
        // EN_SETFOCUS
        0x100 if app.focus != own => {
            app.focus = own;
            update(window);
        }
        _ => {}
    }
}
/// Hat jemand Bewegungen ausgeschaltet?
unsafe fn calm() -> bool {
    let mut info = [0; nt::window::INFO_WORDS];
    let _ = client::ntdll::NtUserGetDesktopInfo(&mut info);
    info[23] & nt::option::BAR_CALM != 0
}
/// Lässt Tabs auf ihren Platz gleiten. Dabei ändert sich nur ihre Leiste.
unsafe fn glide(window: u64) {
    let Some(app) = app(window) else { return };
    if app.shift.step(GetTickCount64(), calm()) {
        SetTimer(window, GLIDE, 16, 0);
    } else {
        KillTimer(window, GLIDE);
    }
    InvalidateRect(window, &Rect { bottom: view::TABS, ..size(window) }, 0);
}
/// Lässt den Regenbogen über den Balken laufen. Dabei ändert sich nur der Balken.
unsafe fn shine(window: u64) {
    let Some(app) = app(window) else { return };
    let runs = !calm() && app.job.as_ref().is_some_and(|job| app.pass.runs(job));
    if !runs {
        KillTimer(window, SHINE);
        return;
    }
    SetTimer(window, SHINE, 16, 0);
    let (target, area) = match (&app.desk, app.layout(size(window)).job) {
        (Some(desk), _) => (desk.card, size(desk.card)),
        (None, Some(area)) => (window, area),
        _ => return,
    };
    InvalidateRect(target, &App::job_bar(&area), 0);
}
/// Der Stapel am Zeiger pendelt aus, wenn die Maus steht.
unsafe fn settle(window: u64) {
    if let Some((note, tilt)) = app(window).filter(|app| matches!(app.drag, Drag::Files { .. }) || app.shift.pulled()).and_then(|app| app.carried.clone()) {
        desk::carry(window, note, tilt / 2 / 5 * 5);
    }
}
const LINE: i32 = 34;
fn hit(app: &App, client: Rect, x: i32, y: i32) -> Option<Action> {
    app.view(client, 0).items.into_iter().find(|item| item.0.contains(x, y)).map(|item| item.1)
}
/// Wohin Gezogenes an dieser Stelle käme
fn target(app: &App, client: Rect, x: i32, y: i32) -> Option<(Place, Action)> {
    let pane = app.pane();
    if pane.place == Place::Bin {
        return None;
    }
    let (place, action) = place_at(app, client, x, y)?;
    // Dorthin, wo es schon liegt, zieht man nichts. Auch nicht in sich selbst.
    // Auf der Startseite liegt nichts, und was sie zeigt, verschwindet von dort nicht in den Papierkorb.
    if matches!(place, Place::Start | Place::Network) || place.is_server() || pane.place == Place::Start && place == Place::Bin {
        return None;
    }
    let fits = !place.same(&pane.place) && place.folder().is_none_or(|to| !pane.selected().any(|entry| entry.folder && inside(&entry.path, to)));
    fits.then_some((place, action))
}
/// Ordner an dieser Stelle, und was dort hervorgehoben wird
fn place_at(app: &App, client: Rect, x: i32, y: i32) -> Option<(Place, Action)> {
    let (action, tab) = (hit(app, client, x, y)?, app.tab());
    Some(match action {
        Action::Row(index, at) => match tab.panes[index].at(at) {
            // Wird nur er selbst gezogen, bekommt er einen neuen Platz.
            Some(entry) if entry.is_bin() && !(entry.selected && tab.panes[index].only().is_some()) => (Place::Bin, action),
            Some(entry) if entry.folder && entry.from.is_none() && !(index == tab.active && entry.selected) => (Place::Folder(entry.path.clone()), action),
            _ => (tab.panes[index].place.clone(), Action::Space(index)),
        },
        Action::Space(index) => (tab.panes[index].place.clone(), action),
        // „Tags“ selbst nimmt nichts, er klappt nur auf, siehe `tree::hover`.
        Action::Side(at) | Action::Twist(at) => (app.side.get(at).filter(|one| !one.is_tags())?.place.clone(), Action::Side(at)),
        Action::Crumb(at) => (view::crumbs(&app.pane().place).into_iter().nth(at)?.1, action),
        Action::Tab(at) => (app.tabs.get(at).map(|tab| tab.panes[tab.active].place.clone())?, action),
        _ => return None,
    })
}
/// Dateien aus einem anderen Programm oder einem zweiten Fenster von „Dateien“. `allowed`: 1 kopieren, 2 verschieben
unsafe extern "system" fn arrived(window: u64, list: u64, mut place: grafik::Point, allowed: u32) -> u32 {
    ScreenToClient(window, &mut place);
    let files = shell::unpack(list);
    let Some(app) = app(window).filter(|app| !app.busy && app.overlay().is_none()) else { return 0 };
    let (Some(first), Some((to, _))) = (files.first(), place_at(app, size(window), place.x, place.y)) else { return 0 };
    let moving = match &to {
        Place::Bin => true,
        Place::Tagged(_) => false,
        Place::Start | Place::Network => return 0,
        to if to.is_server() => return 0,
        // Wie beim Ziehen im selben Fenster
        Place::Folder(to) => allowed == 2 || allowed == 3 && folded(&to[..1]) == folded(&first[..first.len().min(1)]),
    };
    let inside = |file: &Path| to.folder().is_some_and(|to| self::inside(file, to));
    if let Place::Tagged(query) = &to {
        labels::give(window, &files, query);
        return 1;
    }
    if moving && allowed & 2 == 0 || files.iter().any(inside) || moving && files.iter().any(|file| parent(file).is_some_and(|from| Place::Folder(from).same(&to))) {
        return 0;
    }
    if app.desk.is_some() && to.same(&app.pane().place) {
        desk::aim(app, Some((place.x, place.y)));
    }
    act::transfer(window, files, &to, moving);
    update(window);
    if moving { 2 } else { 1 }
}
/// Die Maus bewegt sich mit gedrückter Taste.
unsafe fn moved(window: u64, x: i32, y: i32) {
    let client = size(window);
    let Some(app) = app(window) else { return };
    match app.drag {
        Drag::Ready { from, .. } if (x - from.0).abs().max((y - from.1).abs()) < 5 => return,
        Drag::Ready { from, .. } | Drag::Files { from, .. } => {
            let before = if let Drag::Files { at, .. } = app.drag { at.0 } else { x };
            // Unter einem fremden Fenster kann auch unseres liegen, das zählt dann nicht.
            let over = shell::NyuOverFiles();
            let away = over != 0;
            let found = if away { None } else { target(app, client, x, y) };
            let refused = away && (over == 2 || app.pane().place == Place::Bin);
            SetCursor(LoadCursorW(0, if refused { 32648 } else { 32512 } as *const u16));
            // Wie überall: Auf demselben Laufwerk wird verschoben, sonst kopiert. Strg kopiert immer, Umschalt verschiebt.
            let other = match (&found, app.pane().place.folder()) {
                (Some((Place::Folder(to), _)), Some(from)) => folded(&to[..1]) != folded(&from[..1]),
                // Von der Startseite aus soll nichts aus Versehen seinen Platz verlieren.
                _ => matches!(app.pane().place, Place::Start | Place::Tagged(_)),
            };
            let copies = GetKeyState(0x11) < 0 || other && GetKeyState(0x10) >= 0;
            let (to, over) = found.map_or((None, None), |(place, action)| (Some(place), Some(action)));
            let first = matches!(app.drag, Drag::Ready { .. });
            let note = match &to {
                None => desk::note(app),
                Some(Place::Bin) => "In den Papierkorb".into(),
                Some(place @ Place::Tagged(_)) => format!("Tag „{}“ geben", place.title()),
                Some(place) => format!("Nach „{}“{}", place.title(), if copies { " kopieren" } else { "" }),
            };
            app.drag = Drag::Files { from, at: (x, y), to, copies, over, away };
            // Schnelle Bewegungen neigen den Stapel um bis zu drei Grad, in halben Grad.
            let old = app.carried.as_ref().map_or(0, |old| old.1);
            let tilt = ((old * 3 + (x - before).clamp(-30, 30) * 2) / 4).clamp(-30, 30) / 5 * 5;
            desk::carry(window, note, tilt);
            if first {
                tick(window);
            }
            let Some(app) = self::app(window) else { return };
            if app.desk.is_some() {
                return desk::draw(window);
            }
        }
        Drag::Band { pane, from, .. } if app.desk.is_some() => {
            app.drag = Drag::Band { pane, from, to: (x, y) };
            desk::band(app, Rect::new(from.0.min(x), from.1.min(y), from.0.max(x) + 1, from.1.max(y) + 1));
            return desk::draw(window);
        }
        Drag::Band { pane, from, .. } => {
            let grid = app.grid(pane, app.layout(client).panes[pane]);
            let content = y - grid.body.top + app.tab().panes[pane].scroll;
            app.drag = Drag::Band { pane, from, to: (x, content) };
            let area = Rect::new(from.0.min(x), from.1.min(content), from.0.max(x) + 1, from.1.max(content) + 1).moved(0, grid.body.top);
            app.pane_mut().select(|at, _| !grid.cell(at).meet(&area).is_empty());
        }
        Drag::Tab { from, moves } => {
            if !moves && (x - from.0).abs().max((y - from.1).abs()) < grafik::shift::SURE {
                return;
            }
            app.drag = Drag::Tab { from, moves: true };
            let strip = app.strip(client);
            let to = strip.drag(&mut app.shift, app.tab, from.0, (x, y), GetTickCount64());
            if to != app.tab {
                let tab = app.tabs.remove(app.tab);
                app.tabs.insert(to, tab);
                app.tab = to;
            }
            if app.shift.pulled() {
                let old = app.carried.as_ref().map_or(0, |old| old.1);
                desk::carry(window, "Neues Fenster".into(), old / 2 / 5 * 5);
                tick(window);
            } else if app.carried.take().is_some() {
                desk::carry_nothing(window);
            }
            update(window);
            return glide(window);
        }
        Drag::Thumb { pane, grab } => {
            let grid = app.grid(pane, app.layout(client).panes[pane]);
            if let Some(thumb) = app.thumb(pane, &grid) {
                let room = i64::from((grid.body.height() - thumb.height()).max(1));
                let most = i64::from(grid.height() - grid.body.height());
                app.tab_mut().panes[pane].scroll = (i64::from(y - grab - grid.body.top) * most / room).clamp(0, most) as i32;
            }
        }
        Drag::None => return,
    }
    update(window);
}
unsafe fn pressed(window: u64, x: i32, y: i32, double: bool) {
    let client = size(window);
    let Some(app) = app(window) else { return };
    if app.busy || app.renaming.is_some() && !finish_rename(window) {
        return;
    }
    SetFocus(window);
    let Some(app) = self::app(window) else { return };
    (app.keys, app.address, app.notice) = (false, false, None);
    let (add, range) = (GetKeyState(0x11) < 0, GetKeyState(0x10) < 0);
    let found = hit(app, client, x, y);
    match found {
        Some(Action::Row(index, at)) => {
            activate(window, index);
            let Some(app) = self::app(window) else { return };
            app.focus = Action::Space(index);
            if double && !add && !range {
                return act(window, Action::Row(index, at));
            }
            let already = app.pane().at(at).is_some_and(|entry| entry.selected);
            if already && !add && !range {
                app.pane_mut().cursor = at;
            } else if app.desk.is_some() {
                desk::choose(app, at, add, range);
            } else {
                app.pane_mut().choose(at, add, range);
            }
            // Ein ganzes Laufwerk zieht niemand irgendwohin.
            if app.pane().place != Place::Network && !app.pane().selected().any(folder::Entry::is_drive) {
                app.drag = Drag::Ready { from: (x, y), at, solo: already && !add && !range };
                SetCapture(window);
            }
        }
        Some(Action::Space(index)) => {
            activate(window, index);
            let Some(app) = self::app(window) else { return };
            app.focus = Action::Space(index);
            let grid = app.grid(index, app.layout(client).panes[index]);
            let from = if app.desk.is_some() { (x, y) } else { (x, y - grid.body.top + app.pane().scroll) };
            if !add {
                app.pane_mut().select(|_, _| false);
            }
            app.drag = Drag::Band { pane: index, from, to: from };
            SetCapture(window);
        }
        Some(Action::Thumb(index)) => {
            let grid = app.grid(index, app.layout(client).panes[index]);
            let grab = app.thumb(index, &grid).map_or(0, |thumb| y - thumb.top);
            app.drag = Drag::Thumb { pane: index, grab };
            SetCapture(window);
        }
        // „Tags“ hat schon der erste Klick aufgeklappt.
        Some(Action::Side(at)) if double => if !app.side.get(at).is_some_and(tree::Side::is_tags) { tree::toggle(window, at) },
        // Tabs wechseln sofort, ein Knopf gilt wie überall erst beim Loslassen.
        Some(Action::Tab(at)) => {
            act(window, Action::Tab(at));
            if let Some(app) = self::app(window).filter(|app| app.tab == at && !app.busy) {
                app.drag = Drag::Tab { from: (x, y), moves: false };
                SetCapture(window);
            }
            return;
        }
        Some(action) => {
            app.pressed = Some(action);
            SetCapture(window);
        }
        None => {}
    }
    update(window);
}
/// Macht einen der beiden Ordner zu dem, für den alles gilt.
unsafe fn activate(window: u64, index: usize) {
    let Some(app) = app(window) else { return };
    if app.tab().active != index && index < app.tab().panes.len() {
        app.tab_mut().active = index;
        sync(window);
    }
}
/// Der gezogene Tab gleitet auf seinen Platz.
unsafe fn settle_tab(window: u64) {
    let Some(app) = app(window) else { return };
    if app.shift.held().is_some() {
        let usual = app.strip(size(window)).place(app.tab).left;
        app.shift.release(usual, GetTickCount64());
        desk::carry_nothing(window);
        glide(window);
    }
}
unsafe fn released(window: u64, x: i32, y: i32) {
    let client = size(window);
    let Some(app) = app(window) else { return };
    let drag = core::mem::replace(&mut app.drag, Drag::None);
    app.carried = None;
    let action = app.pressed.take().filter(|&pressed| hit(app, client, x, y) == Some(pressed));
    if app.shift.pulled() {
        act::pull_out(window);
        ReleaseCapture();
        return update(window);
    }
    settle_tab(window);
    ReleaseCapture();
    let Some(app) = self::app(window) else { return };
    match drag {
        Drag::Ready { at, solo: true, .. } => app.pane_mut().choose(at, false, false),
        Drag::Files { to: Some(to), copies, .. } => {
            let paths = app.pane().paths();
            if !paths.is_empty() {
                transfer(window, paths, &to, !copies);
            }
        }
        // Auf dem Schreibtisch selbst bekommt es nur einen anderen Platz.
        Drag::Files { from, away: false, .. } if app.desk.is_some() => desk::move_by(app, (x - from.0, y - from.1)),
        Drag::Files { away: true, .. } if app.pane().place != Place::Bin => {
            let paths = app.pane().paths();
            let _ = paths.is_empty() || shell::give(&paths, if GetKeyState(0x11) < 0 || matches!(app.pane().place, Place::Start | Place::Tagged(_)) { 1 } else if GetKeyState(0x10) < 0 { 2 } else { 3 });
        }
        _ => {}
    }
    match action {
        Some(action) => {
            if !matches!(action, Action::Roll(_)) {
                app.focus = action;
            }
            act(window, action);
        }
        None => update(window),
    }
}
unsafe fn wheel(window: u64, by: i32) {
    let client = size(window);
    let mut point = grafik::Point::default();
    GetCursorPos(&mut point);
    ScreenToClient(window, &mut point);
    let Some(app) = app(window) else { return };
    if app.overlay().is_some() || app.desk.is_some() {
        return;
    }
    let layout = app.layout(client);
    if point.y < view::TABS {
        app.tab_scroll += by;
    } else if layout.side.is_some_and(|side| side.contains(point.x, point.y)) {
        app.tree.scroll += by;
    } else if let Some(index) = layout.panes.iter().position(|pane| pane.contains(point.x, point.y)) {
        app.tab_mut().panes[index].scroll += by;
    } else if let Some(Ok(view)) = app.preview.as_ref().map(|ready| &ready.shown) {
        view.borrow_mut().roll(if GetKeyState(0x10) < 0 { by } else { 0 }, if GetKeyState(0x10) < 0 { 0 } else { by });
    }
    update(window);
}
/// Kürzel, die sich umlegen lassen. `typing`: Der Benutzer steht in einem Feld, da gilt nur, was nichts mit dem Text oder der Auswahl zu tun hat. `true`: Das war eines.
unsafe fn shortcut(window: u64, code: u32, typing: bool) -> bool {
    let Some(act) = gui::pressed(IN_FILES, code) else { return false };
    let Some(app) = app(window) else { return false };
    if typing && !matches!(act, Act::FileList | Act::FileSmall | Act::FileMedium | Act::FileLarge | Act::FileHidden | Act::FileCommands | Act::FileAddress | Act::FileFolder | Act::FileWindow | Act::FileRefresh | Act::FileTab) {
        return false;
    }
    let count = app.tabs.len();
    let action = match act {
        Act::FileFind => {
            if app.desk.is_none() {
                SetFocus(app.fields[FIND]);
                SendMessageW(app.fields[FIND], 0xb1, 0, -1);
            }
            return true;
        }
        Act::FileClose => Action::CloseTab(app.tab),
        Act::FileNext => Action::Tab((app.tab + 1) % count),
        Act::FileLast => Action::Tab((app.tab + count - 1) % count),
        // Mit nur einem Ordner gibt es keine andere Seite.
        Act::FileCopy if app.tab().panes.len() < 2 => Action::Refresh,
        act => {
            if act == Act::FileRename {
                // Die Stelle, an der man steht, reicht.
                let pane = app.pane_mut();
                if pane.selected().next().is_none() {
                    let at = pane.cursor;
                    pane.choose(at, false, false);
                }
            }
            let Some(action) = action_of(act) else { return false };
            action
        }
    };
    self::act(window, action);
    true
}
unsafe fn key(window: u64, code: u32) {
    let client = size(window);
    let Some(app) = app(window) else { return };
    let (control, shift) = (GetKeyState(0x11) < 0, GetKeyState(0x10) < 0);
    // Beim Schreibtisch steht die Karte in einem eigenen Fenster.
    if app.overlay().is_some() && app.desk.is_none() {
        return overlay_key(window, code);
    }
    if shortcut(window, code, false) {
        return;
    }
    if control {
        let action = match code {
            0x41 => Action::SelectAll,
            0x43 => Action::Copy,
            0x56 => Action::Paste,
            0x58 => Action::Cut,
            0x5a => Action::Undo,
            0x47 => Action::AddLabel,
            0x0d => Action::OpenTab,
            // Nur die Stelle bewegen oder dort umschalten
            0x20 => {
                let pane = app.pane_mut();
                let at = pane.cursor;
                if pane.at(at).is_some_and(|entry| entry.selected) {
                    return act(window, Action::Peek);
                }
                pane.choose(at, true, false);
                return update(window);
            }
            0x25..=0x28 | 0x21..=0x24 => return walk(window, code, true, shift),
            _ => return,
        };
        if action == Action::AddLabel && !app.can(action) {
            return;
        }
        return act(window, action);
    }
    let inside = matches!(app.focus, Action::Space(_));
    match code {
        0x2e => act(window, if shift { Action::Destroy } else { Action::Delete }),
        0x08 => act(window, Action::Back),
        0x1b => {
            if !matches!(app.drag, Drag::None) {
                (app.drag, app.carried) = (Drag::None, None);
                settle_tab(window);
                ReleaseCapture();
            } else if !app.pane().filter.is_empty() {
                SetWindowTextW(app.fields[FIND], wide("").as_ptr());
            } else {
                app.pane_mut().select(|_, _| false);
            }
            update(window);
        }
        0x21..=0x28 | 0x5d | 0x6b | 0x6d if matches!(app.focus, Action::Side(_)) => {
            if let Action::Side(at) = app.focus {
                tree::key(window, at, code);
            }
        }
        0x0d | 0x20 if !inside => {
            let action = app.focus;
            act(window, action);
        }
        0x0d => act(window, Action::Open),
        // Während man einen Namen tippt, gehört das Leerzeichen dazu.
        0x20 if GetTickCount64() - app.typed.1 < 1000 => {}
        0x20 => act(window, Action::Peek),
        0x5d => context_key(window),
        0x25..=0x28 | 0x21..=0x24 if inside => walk(window, code, false, shift),
        0x09 => {
            // Für jeden Ordner und den Baum reicht eine Stelle, darin gehen die Pfeile.
            if app.desk.is_some() {
                return;
            }
            let view = app.view(client, 0).items;
            let is_side = |one: &Action| matches!(one, Action::Side(_));
            let stop = Some(app.focus).filter(is_side).or(view.iter().map(|item| item.1).find(is_side)).unwrap_or(Action::Nothing);
            let mut items: Vec<Action> = Vec::new();
            for (_, action) in view {
                if !matches!(action, Action::Row(..) | Action::Thumb(_) | Action::Column(..) | Action::Heads(_) | Action::Nothing | Action::CloseTab(_) | Action::Roll(_) | Action::Caption(_) | Action::Crumb(_) | Action::Twist(_))
                    && !items.contains(&action) && (!matches!(action, Action::Side(_)) || action == stop) {
                    items.push(action);
                }
            }
            let Some(at) = items.iter().position(|&one| one == app.focus).or(Some(0)).filter(|_| !items.is_empty()) else { return };
            let next = items[(at + if shift { items.len() - 1 } else { 1 }) % items.len()];
            (app.keys, app.focus) = (true, next);
            if let Action::Space(index) = next {
                activate(window, index);
            }
            update(window);
        }
        _ => {}
    }
}
unsafe fn context_key(window: u64) {
    let Some(app) = app(window) else { return };
    if !app.busy {
        app.busy = true;
        menu::context(window);
        if let Some(app) = self::app(window) {
            app.busy = false;
        }
        update(window);
    }
}
/// Pfeile, Bild auf und ab, Anfang und Ende. Mit `keep` bleibt die Auswahl, mit `range` wächst sie.
unsafe fn walk(window: u64, code: u32, keep: bool, range: bool) {
    let client = size(window);
    let Some(app) = app(window) else { return };
    if app.desk.is_some() {
        return desk::walk(window, code, keep, range);
    }
    let index = app.tab().active;
    let grid = app.grid(index, app.layout(client).panes[index]);
    let page = (grid.body.height() / grid.line()).max(1) * grid.columns;
    let pane = app.pane_mut();
    let last = pane.shown.len() as i32 - 1;
    if last < 0 {
        return;
    }
    let at = pane.cursor as i32;
    // Ist noch nichts ausgewählt, ist die erste Stelle die, an der man schon steht.
    let fresh = pane.selected().next().is_none() && !keep;
    let next = match code {
        0x26 | 0x28 if fresh => at,
        0x25 | 0x27 => match grid.beside(at as usize, code == 0x27) {
            Some(next) => next as i32,
            None => return,
        },
        0x26 | 0x28 => grid.next(at as usize, code == 0x28) as i32,
        0x21 => at - page,
        0x22 => at + page,
        0x24 => 0,
        _ => last,
    }.clamp(0, last) as usize;
    if keep && !range {
        pane.cursor = next;
    } else {
        pane.choose(next, false, range);
    }
    app.keys = true;
    reveal(window);
    update(window);
}
/// Buchstaben springen zum nächsten Eintrag, der so anfängt.
unsafe fn typed(window: u64, letter: u32) {
    let Some(app) = app(window) else { return };
    let Some(letter) = char::from_u32(letter).filter(|c| !c.is_control()) else { return };
    if app.overlay().is_some() || app.busy || !matches!(app.focus, Action::Space(_)) || GetKeyState(0x11) < 0 && GetKeyState(0x12) >= 0 {
        return;
    }
    let now = GetTickCount64();
    let old = now - app.typed.1 < 1000 && !app.typed.0.is_empty();
    if !old {
        if letter == ' ' {
            return; // Das war die Vorschau.
        }
        app.typed.0.clear();
    }
    app.typed.0.extend(letter.to_lowercase());
    app.typed.1 = now;
    // Mehrmals derselbe Buchstabe geht weiter zum nächsten.
    let first = app.typed.0.chars().next().unwrap_or(' ');
    let same_letter = app.typed.0.chars().all(|c| c == first);
    let wanted: Vec<char> = if same_letter { vec![first] } else { app.typed.0.chars().collect() };
    let pane = app.pane_mut();
    let count = pane.shown.len();
    let start = pane.cursor + usize::from(same_letter);
    let Some(at) = (0..count).map(|i| (start + i) % count).find(|&at| pane.at(at).is_some_and(|entry| folded(&entry.name).starts_with(&wanted))) else { return };
    pane.choose(at, false, false);
    reveal(window);
    update(window);
}
/// Tasten, solange eine Karte offen ist
unsafe fn overlay_key(window: u64, code: u32) {
    let client = size(window);
    let Some(app) = app(window) else { return };
    let items: Vec<Action> = if app.desk.is_some() { app.card_view(client, 0) } else { app.view(client, 0) }.items.into_iter().rev().map(|item| item.1).filter(|&action| !matches!(action, Action::Nothing | Action::Caption(_))).collect();
    let question = matches!(app.overlay(), Some(Overlay::Question));
    match code {
        0x1b => act(window, if question { Action::Answer(3) } else if matches!(app.overlay(), Some(Overlay::Locked)) { Action::LeaveLocked } else if matches!(app.overlay(), Some(Overlay::Packing)) { Action::PackLeave } else { Action::Close }),
        // Space is for the boxes, Enter goes on.
        0x0d if app.focus == Action::KeepSecret => act(window, Action::Unlock),
        0x0d if matches!(app.focus, Action::PackSeven(_) | Action::PackLocked | Action::PackNames) => act(window, Action::PackGo),
        0x0d | 0x20 => {
            let action = app.focus;
            if items.contains(&action) {
                act(window, action);
            } else if let Some(&action) = items.first() {
                // Nach einem Klick daneben ist kein Knopf gewählt. Erst zeigen, welcher es wäre.
                (app.keys, app.focus) = (true, action);
                update(window);
            }
        }
        0x09 | 0x25 | 0x27 if !items.is_empty() => {
            let at = items.iter().position(|&one| one == app.focus).unwrap_or(0);
            let back = code == 0x25 || code == 0x09 && GetKeyState(0x10) < 0;
            (app.keys, app.focus) = (true, items[(at + if back { items.len() - 1 } else { 1 }) % items.len()]);
            if matches!(app.overlay(), Some(Overlay::Locked | Overlay::Packing)) {
                let field = ON_CARD.iter().find(|one| one.1 == app.focus).map(|one| app.fields[one.0]);
                SetFocus(field.unwrap_or(app.desk.as_ref().map_or(window, |desk| desk.card)));
            }
            update(window);
        }
        _ => {}
    }
}
/// Tasten in einem Feld, die dem Fenster gehören
unsafe fn field_key(window: u64, field: u64, code: u32) -> bool {
    let Some(app) = app(window) else { return false };
    let Some(which) = app.fields.iter().position(|&one| one == field) else { return false };
    match (which, code) {
        (RENAME, 0x0d | 0x09) => {
            if finish_rename(window) {
                SetFocus(window);
            }
            update(window);
        }
        (RENAME, 0x1b) => {
            app.renaming = None;
            SetFocus(window);
            update(window);
        }
        (RENAME, _) => return false,
        (SECRET | PACK_NAME | PACK_AGAIN, 0x0d) => act(window, if matches!(app.overlay(), Some(Overlay::Locked)) { Action::Unlock } else { Action::PackGo }),
        (SECRET | PACK_NAME | PACK_AGAIN, 0x1b | 0x09) => {
            if let Some(one) = ON_CARD.iter().find(|one| one.0 == which) {
                app.focus = one.1;
            }
            overlay_key(window, code);
        }
        (SECRET | PACK_NAME | PACK_AGAIN, _) => {
            // Caps Lock changes what stands below.
            if code == 0x14 {
                update(window);
            }
            return false;
        }
        (ADDRESS, 0x0d) => {
            let line = String::from_utf16_lossy(&window_text(field));
            app.address = false;
            SetFocus(window);
            go_to(window, &line);
            update(window);
        }
        (ADDRESS, 0x1b | 0x09) => {
            app.address = false;
            SetFocus(window);
            update(window);
        }
        (COMMAND, 0x26 | 0x28) => {
            let count = app.offered().max(1);
            app.chosen = (app.chosen + if code == 0x26 { count - 1 } else { 1 }) % count;
            update(window);
        }
        (COMMAND, 0x0d) => {
            let at = app.chosen;
            act(window, Action::Command(at));
        }
        (COMMAND, 0x1b) => act(window, Action::Close),
        // Im Ordner filtert `#rechnung` schon beim Tippen, Enter sucht überall.
        (FIND, 0x0d) if ordner::tags::Query::read(&app.pane().filter).is_some() => {
            let query = app.tags.spelled(&app.pane().filter);
            SetFocus(window);
            act::go(window, Place::Tagged(query));
            update(window);
        }
        (FIND, 0x0d | 0x09 | 0x28 | 0x1b) => {
            if code == 0x1b {
                SetWindowTextW(field, wide("").as_ptr());
            }
            let Some(app) = self::app(window) else { return true };
            (app.focus, app.keys) = (Action::Space(app.tab().active), true);
            if app.pane().selected().next().is_none() && code != 0x1b {
                app.pane_mut().choose(0, false, false);
            }
            SetFocus(window);
            update(window);
        }
        _ => return which != COMMAND && shortcut(window, code, true),
    }
    true
}
/// A field on a card, hidden at first
unsafe fn card_field(window: u64, which: usize) -> u64 {
    let (secret, hint) = match which {
        PACK_NAME => (false, "Name des Archivs"),
        PACK_AGAIN => (true, "Noch einmal"),
        _ => (true, "Kennwort"),
    };
    // WS_CHILD, WS_CLIPSIBLINGS, WS_TABSTOP, ES_AUTOHSCROLL, ES_PASSWORD
    let field = CreateWindowExW(0, wide("EDIT").as_ptr(), null(), 0x4401_0080 | if secret { 0x20 } else { 0 }, 0, 0, 10, 10, window, 10 + which as u64, 0, 0);
    SendMessageW(field, 0x30, GetStockObject(17), 0);
    SendMessageW(field, 0xc5, if secret { 300 } else { 200 }, 0);
    if secret {
        SendMessageW(field, 0xcc, 0x2022, 0);
    }
    SendMessageW(field, 0x1501, 1, wide(hint).as_ptr() as i64);
    field
}
unsafe fn create(window: u64) {
    // Der Schreibtisch legt sich sein einziges Feld selbst an, WS_CAPTION hat er nicht.
    let desk = style(window) & 0xc0_0000 == 0;
    // WS_CHILD, WS_CLIPSIBLINGS, WS_TABSTOP, ES_AUTOHSCROLL. Den Rahmen zeichnet das Fenster, nur beim Umbenennen hat das Feld selbst einen.
    let field = |number: usize| {
        let field = CreateWindowExW(0, wide("EDIT").as_ptr(), null(), if number == RENAME { 0x4481_0080 } else { 0x4401_0080 }, 0, 0, 10, 10, window, 10 + number as u64, 0, 0);
        SendMessageW(field, 0x30, GetStockObject(17), 0);
        SendMessageW(field, 0xc5, if number == FIND || number == COMMAND { 100 } else { 1000 }, 0);
        field
    };
    let fields = if desk { [0; FIELD_COUNT] } else { [field(FIND), field(ADDRESS), field(RENAME), field(COMMAND), card_field(window, SECRET), card_field(window, PACK_NAME), card_field(window, PACK_AGAIN)] };
    SendMessageW(fields[FIND], 0x1501, 1, wide("Suchen, auch #Tag").as_ptr() as i64);
    SendMessageW(fields[COMMAND], 0x1501, 1, wide("Befehl suchen").as_ptr() as i64);
    SetWindowLongPtrW(window, -21, Box::into_raw(Box::new(App::new(fields))) as i64);
    shell::NyuTakeFiles(window, arrived);
    tick(window);
}
impl App {
    unsafe fn new(fields: [u64; FIELD_COUNT]) -> App {
        let on = |name: &str| store::number(KEY, name) == Some(1);
        App { tabs: vec![Tab { panes: vec![new_pane(Place::Bin)], active: 0 }], tab: 0, tab_scroll: 0, shift: Default::default(), tabs_seen: (0, 0, 0), front: false, maximized: false,
        letters: Default::default(), offers: Default::default(), side: Vec::new(), tree: Default::default(), fields, address: false, renaming: None,
        rename_next: false, commands: false, query: String::new(), asks: Default::default(), tags: Default::default(), tags_state: None, chosen: 0, hidden: on("Versteckte"), preview_on: on("Vorschau"), unfolded: on("Verlauf"), pass: job::Pass::default(), preview: None, peek: None, asked: None,
        icons: BTreeMap::new(), undo: Vec::new(), cut: (0, Vec::new()), job: None, all: false, secret: Default::default(), packing: None, named: None, report: None, notice: None, free: None, drag: Drag::None,
        typed: (String::new(), 0), fonts: [font(15, 600), font(20, 600), font(22, 600)], hot: None, focus: Action::Space(0), keys: false, pressed: None, busy: false,
        desk: None, cache: Default::default(), net: net::state(), connect: None, carried: None }
    }
}
/// Was die Befehlszeile verlangt: ein Ordner, eine Datei zum Zeigen oder der Papierkorb
fn point(text: &str) -> Option<grafik::Point> {
    let (x, y) = text.split_once(':')?;
    Some(grafik::Point { x: x.parse().ok()?, y: y.parse().ok()? })
}
unsafe fn first(window: u64, parts: &[String]) {
    let pulled = act::Pulled::read(parts);
    if !pulled.is_empty() {
        labels::fresh(window);
        tree::refresh(window);
        act::take_in(window, pulled, parts.iter().any(|part| part == "/links"));
        return update(window);
    }
    let select = parts.iter().position(|part| part == "/zeigen").and_then(|at| parts.get(at + 1)).map(|path| shell::full(path));
    let place = if parts.iter().any(|part| part == "/papierkorb") { Place::Bin } else if parts.iter().any(|part| part == "/netzwerk") { Place::Network } else if let Some(folder) = select.as_ref().and_then(|path| parent(path)) { Place::Folder(folder) } else {
        match parts.iter().find(|part| !part.starts_with('/')) {
            Some(query) if query.starts_with('#') => Place::Tagged(query.clone()),
            path => path.map_or(Place::Start, |path| Place::Folder(shell::full(path))),
        }
    };
    labels::fresh(window);
    tree::refresh(window);
    enter(window, place, 0);
    if let (Some(path), Some(app)) = (select, self::app(window)) {
        (app.pane_mut().want, app.pane_mut().show) = (vec![path], true);
    }
    update(window);
}
unsafe fn listed(window: u64, listing: Listing) {
    let Some(app) = app(window) else { return };
    let (id, hidden) = (listing.pane, app.hidden);
    let front = app.pane().id == id;
    let Some(pane) = app.tabs.iter_mut().flat_map(|tab| &mut tab.panes).find(|pane| pane.id == id) else { return };
    pane.take(listing, hidden, &app.tags);
    if pane.loading {
        return;
    }
    let show = core::mem::take(&mut pane.show);
    let changed = pane.place.folder().cloned();
    let wanted: Vec<shell::Wanted> = pane.entries.iter().filter(|entry| !app.icons.contains_key(&entry.path)).filter_map(shell::Wanted::of).take(300).collect();
    if !wanted.is_empty() {
        // Zu viele Symbole auf einmal behält es nicht.
        if app.icons.len() > 1000 {
            core::mem::take(&mut app.icons).into_values().filter(|&icon| icon != 0).for_each(|icon| {
                shell::DestroyIcon(icon);
            });
        }
        app.icons.extend(wanted.iter().map(|one| (one.path.clone(), 0)));
        shell::icons(window, wanted, app.desk.as_ref().map(|_| layer::scale().to(48)));
    }
    app.measure(window);
    if let Some(path) = changed {
        tree::changed(window, &path);
    }
    // Das Umbenannte kann inzwischen woanders stehen oder weg sein.
    if let Some(path) = app.renaming.clone().filter(|_| front) {
        let at = app.pane().shown.iter().position(|&at| app.pane().entries[at as usize].path == path);
        match at {
            Some(at) => app.pane_mut().cursor = at,
            None => app.renaming = None,
        }
    }
    if show && front {
        update(window);
        reveal(window);
        if self::app(window).is_some_and(|app| core::mem::take(&mut app.rename_next)) {
            return start_rename(window);
        }
    }
    update(window);
}
/// Tabs und Fensterknöpfe zeichnet dieses Fenster selbst. Hier erfährt `user32`, was davon Titelleiste und was Knopf ist, den Rest
/// macht es wie bei jedem Fenster: ziehen, vergrößern, schließen.
unsafe fn border(window: u64, x: i32, y: i32) -> i64 {
    let mut point = grafik::Point { x, y };
    ScreenToClient(window, &mut point);
    let client = size(window);
    let Some(app) = app(window) else { return 1 };
    if app.desk.is_some() || !Rect::new(0, 0, client.right, view::TABS).contains(point.x, point.y) {
        return 1;
    }
    match hit(app, client, point.x, point.y) {
        Some(Action::Caption(Button::Minimize)) => 8,
        Some(Action::Caption(Button::Maximize)) => 9,
        Some(Action::Caption(Button::Close)) => 20,
        Some(_) if app.overlay().is_none() => 1,
        _ => 2,
    }
}
/// Die Maus ist über einem Knopf des Fensters oder über der freien Fläche daneben.
unsafe fn over_border(window: u64, message: u32, part: u64) {
    let Some(app) = app(window) else { return };
    let hot = [(8, Button::Minimize), (9, Button::Maximize), (20, Button::Close)].into_iter().find(|one| one.0 == part).map(|one| Action::Caption(one.1));
    match message {
        0xa1 | 0xa3 => app.pressed = hot,
        0xa2 => app.pressed = None,
        _ if app.hot == hot => return,
        _ => {}
    }
    app.hot = hot;
    TrackMouseEvent(&Track { size: size_of::<Track>() as u32, flags: 2, window, time: 0 });
    repaint(window);
}
unsafe extern "system" fn proc(window: u64, message: u32, first: u64, second: i64) -> i64 {
    match message {
        0x1 => create(window),
        0x2 => PostQuitMessage(0),
        // WM_CLOSE
        0x10 => {
            // Den Schreibtisch schließt niemand, er endet mit dem Abmelden.
            if app(window).is_some_and(|app| app.desk.is_some()) {
                return 0;
            }
            if jobs::state().is_some() {
                // MB_YESNO, MB_ICONWARNING, MB_DEFBUTTON2
                if MessageBoxW(window, wide("Es läuft noch ein Auftrag. Abbrechen und schließen?").as_ptr(), wide(NAME).as_ptr(), 0x134) != 6 {
                    return 0;
                }
                jobs::stop_all();
            }
            DestroyWindow(window);
        }
        // WM_NCCALCSIZE: Der Inhalt reicht über die Titelleiste. Der Schreibtisch hat keine.
        0x83 if style(window) & 0xc0_0000 == 0xc0_0000 => {}
        0x84 => return border(window, low(second), high(second)),
        0xa0..=0xa3 if app(window).is_some_and(|app| app.desk.is_none()) => {
            over_border(window, message, first);
            return DefWindowProcW(window, message, first, second);
        }
        // WM_ACTIVATE
        0x6 => {
            if let Some(app) = app(window) {
                app.front = first & 0xffff != 0;
                // Inzwischen kann etwas geöffnet oder gelöscht worden sein.
                if app.front && app.desk.is_none() && matches!(app.pane().place, Place::Start | Place::Network) && !app.pane().loading {
                    app.pane_mut().load(window);
                }
                repaint(window);
            }
            return DefWindowProcW(window, message, first, second);
        }
        // WM_SIZE, 1 = verkleinert
        0x5 if first != 1 => update(window),
        // WM_SYSCOLORCHANGE
        0x15 if app(window).is_some_and(|app| app.desk.is_some()) => desk::tell_shade(),
        0x1a | 0x7e if app(window).is_some_and(|app| app.desk.is_some()) => desk::changed(window, message == 0x7e),
        0x1a | 0x7e => update(window),
        0xf => paint(window),
        0x14 => return 1,
        0x111 if on_card(first) => secret_told(window, first, first >> 16),
        // WM_COMMAND: In einem Feld steht etwas anderes.
        0x111 if first >> 16 == 0x300 => {
            let Some(app) = app(window) else { return 0 };
            let which = (first & 0xffff) as usize - 10;
            let text = String::from_utf16_lossy(&window_text(second as u64));
            if which == FIND && app.pane().filter != text {
                let hidden = app.hidden;
                let pane = app.pane_mut();
                (pane.filter, pane.scroll) = (text, 0);
                pane.arrange(hidden);
                update(window);
            } else if which == COMMAND {
                (app.query, app.chosen) = (text, 0);
                update(window);
            }
        }
        // EN_KILLFOCUS: Ein Klick woandershin beendet das Umbenennen oder die Pfadeingabe.
        0x111 if first >> 16 == 0x200 && first & 0xffff == 10 + ADDRESS as u64 => {
            if let Some(app) = app(window).filter(|app| app.address) {
                app.address = false;
                update(window);
            }
        }
        // WM_GETMINMAXINFO
        0x24 => {
            let limits = second as *mut [i32; 10];
            ((*limits)[6], (*limits)[7]) = (480, 380);
        }
        0x113 if first == TICK => ticked(window),
        0x113 if first == SHINE => shine(window),
        0x113 if first == GLIDE => glide(window),
        // Umschalt+F10 ist dasselbe wie die Menütaste.
        0x100 | 0x104 if first == 0x79 && GetKeyState(0x10) < 0 => key(window, 0x5d),
        0x100 => key(window, first as u32),
        0x102 => typed(window, first as u32),
        // WM_SYSKEYDOWN: Alt mit Enter, sonst was dort liegt
        0x104 if first == 0xd => act(window, Action::Properties),
        0x104 if first == 0x50 && app(window).is_some_and(|app| app.desk.is_none() && app.overlay().is_none()) => act(window, Action::Preview),
        0x104 if app(window).is_some_and(|app| app.overlay().is_none() || app.desk.is_some()) && shortcut(window, first as u32, false) => {}
        0x200 => {
            let (x, y) = (low(second), high(second));
            let client = size(window);
            let Some(app) = app(window) else { return 0 };
            if !matches!(app.drag, Drag::None) {
                moved(window, x, y);
                return 0;
            }
            let hot = hit(app, client, x, y);
            if app.hot != hot {
                app.hot = hot;
                TrackMouseEvent(&Track { size: size_of::<Track>() as u32, flags: 2, window, time: 0 });
                repaint(window);
            }
            let arrow = hot.is_none_or(|hot| matches!(hot, Action::Row(..) | Action::Space(_) | Action::Thumb(_) | Action::Heads(_) | Action::Nothing));
            SetCursor(LoadCursorW(0, if arrow { 32512 } else if hot == Some(Action::Address) { 32513 } else { 32649 } as *const u16));
        }
        0x2a3 => {
            if let Some(app) = app(window) {
                app.hot = None;
            }
            repaint(window);
        }
        0x201 | 0x203 => pressed(window, low(second), high(second), message == 0x203),
        0x202 => released(window, low(second), high(second)),
        // WM_RBUTTONDOWN wählt aus, WM_RBUTTONUP öffnet das Menü.
        0x204 => {
            pressed(window, low(second), high(second), false);
            ReleaseCapture();
        }
        0x205 => {
            let client = size(window);
            let Some(app) = app(window) else { return 0 };
            let hit = hit(app, client, low(second), high(second));
            if let Some(Action::Side(at) | Action::Twist(at)) = hit {
                tree::context(window, at);
                return 0;
            }
            if let Some(Action::Column(pane, _) | Action::Heads(pane)) = hit {
                if !app.busy {
                    activate(window, pane);
                    if let Some(app) = self::app(window) {
                        app.busy = true;
                    }
                    menu::heads(window);
                    if let Some(app) = self::app(window) {
                        app.busy = false;
                    }
                    update(window);
                }
                return 0;
            }
            if app.desk.is_some() && matches!(hit, Some(Action::Space(_))) {
                return desk_menu(window);
            }
            if matches!(hit, Some(Action::Row(..) | Action::Space(_))) {
                context_key(window);
            }
        }
        // WM_MBUTTONUP schließt einen Tab oder öffnet einen Ordner in einem.
        0x208 if app(window).is_some_and(|app| app.desk.is_none()) => {
            let client = size(window);
            let Some(app) = app(window) else { return 0 };
            match hit(app, client, low(second), high(second)) {
                Some(Action::Tab(at) | Action::CloseTab(at)) => act(window, Action::CloseTab(at)),
                Some(Action::Row(pane, at)) => {
                    let place = app.tab().panes[pane].at(at).filter(|entry| entry.folder && entry.from.is_none()).map(|entry| Place::Folder(entry.path.clone()));
                    if let Some(place) = place {
                        new_tab(window, place);
                        update(window);
                    }
                }
                Some(Action::Side(at) | Action::Twist(at)) => {
                    if let Some(place) = app.side.get(at).filter(|one| !one.is_tags()).map(|one| one.place.clone()) {
                        new_tab(window, place);
                        update(window);
                    }
                }
                _ => {}
            }
        }
        // WM_XBUTTONUP: die Tasten für vor und zurück an der Maus
        0x20c => act(window, if first >> 16 == 1 { Action::Back } else { Action::Forward }),
        // WM_CAPTURECHANGED
        0x215 => {
            if let Some(app) = app(window) {
                (app.drag, app.pressed, app.carried) = (Drag::None, None, None);
                if app.desk.is_some() {
                    repaint(window);
                }
            }
            settle_tab(window);
        }
        0x20a => wheel(window, -high(first as i64) / 2),
        jobs::FINISHED => finished(window, *Box::from_raw(second as *mut jobs::Done)),
        tree::GROWN => tree::grown(window, *Box::from_raw(second as *mut tree::Grown)),
        folder::LISTED => listed(window, *Box::from_raw(second as *mut Listing)),
        preview::READY => {
            let ready = Box::from_raw(second as *mut preview::Finished);
            if first == 1 {
                peek::ready(window, *ready);
                return 0;
            }
            let Some(app) = app(window) else { return 0 };
            if app.asked.as_ref().is_some_and(|asked| asked.0 == ready.path && asked.1 == ready.time) {
                app.preview = Some(*ready);
                repaint(window);
            }
        }
        peek::PRESSED => peek::pressed(window, first),
        net::MEASURED => net::changed(window),
        net::LEFT_DEVICE => net::left(window, *Box::from_raw(second as *mut net::Left)),
        shell::REFUSED => act::refused(window, *Box::from_raw(second as *mut shell::Refused)),
        shell::ICON => {
            let found = Box::from_raw(second as *mut shell::Icon);
            if let Some(app) = app(window) {
                app.icons.insert(found.path, found.icon);
                repaint(window);
            }
        }
        _ => return DefWindowProcW(window, message, first, second),
    }
    0
}

unsafe fn desk_menu(window: u64) -> i64 {
    desk::menu(window);
    0
}

#[bridge::export]
unsafe extern "system" fn start(_peb: u64) -> u32 {
    let parts = shell::split(&shell::arguments());
    if let [mode] = &parts[..] {
        if mode == "/entpacken" {
            return archive::serve();
        }
    }
    if let [mode, side] = &parts[..] {
        if mode == "/vorschau" {
            return preview::serve(side);
        }
    }
    if parts.first().is_some_and(|part| part == "/eigenschaften") {
        return shell::NyuChangeProperties(wide(shell::arguments().split_once(' ').map_or("", |rest| rest.1)).as_ptr());
    }
    if let Some(code) = serve(&parts) {
        return code;
    }
    if parts.first().is_some_and(|part| part == "/schreibtisch") {
        return desk::run(GetModuleHandleW(null()));
    }
    if parts.first().is_some_and(|part| part == "/verbinden") {
        return connect::run(GetModuleHandleW(null()), parts.get(1).map_or("", |path| path));
    }
    let (class, name) = (wide(CLASS), wide(NAME));
    let module = GetModuleHandleW(null());
    let icon = |side: i32| LoadImageW(module, 1 as *const u16, 1, side, side, 0);
    // CS_DBLCLKS
    let new = Class { size: size_of::<Class>() as u32, style: 8, proc, class_extra: 0, window_extra: 0, instance: module, icon: icon(32),
        cursor: LoadCursorW(0, 32512 as *const u16), background: 0, menu: null(), name: class.as_ptr(), small_icon: icon(16) };
    RegisterClassExW(&new);
    let mut work = Rect::default();
    SystemParametersInfoW(0x30, 0, &mut work, 0);
    let (width, height) = (1060.min(work.width() - 24), 700.min(work.height() - 16));
    let (mut x, mut y) = (work.left + (work.width() - width) / 2, work.top + (work.height() - height) / 2);
    if let Some(at) = parts.iter().find_map(|part| point(part.strip_prefix("/bei:")?)) {
        // Ein herausgezogener Tab: Das Fenster geht dort auf, wo er losgelassen wurde, aber nie halb neben dem Bild.
        let mut info = [40u32, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        GetMonitorInfoW(MonitorFromPoint(at, 2), info.as_mut_ptr());
        let area = Rect::new(info[5] as i32, info[6] as i32, info[7] as i32, info[8] as i32);
        (x, y) = ((at.x - 80).min(area.right - width).max(area.left), (at.y - view::TABS / 2).min(area.bottom - height).max(area.top));
    }
    // WS_OVERLAPPEDWINDOW, WS_CLIPCHILDREN
    let window = CreateWindowExW(0, class.as_ptr(), name.as_ptr(), 0x02cf_0000, x, y, width, height, 0, 0, module, 0);
    if window == 0 {
        return 1;
    }
    first(window, &parts);
    ShowWindow(window, 5);
    // „Papierkorb leeren“ in der Suche. Gefragt wird hier, denn hier sieht man, was darin liegt.
    if parts.iter().any(|part| part == "/leeren") {
        act(window, Action::Empty);
    }
    let mut message = [0; 6];
    while GetMessageW(&mut message, 0, 0, 0) > 0 {
        if message[1] as u32 == 0x100 && message[0] != window && field_key(window, message[0], message[2] as u32) {
            continue;
        }
        TranslateMessage(&message);
        DispatchMessageW(&message);
    }
    0
}
