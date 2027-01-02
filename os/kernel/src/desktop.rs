// SPDX-License-Identifier: GPL-2.0-or-later
//! Fenster, Maus und Tastatur.
//!
//! Rahmen, Verschieben und Größe gehören dem Kernel, der Inhalt dem Programm. Es zeichnet
//! bei sich und schickt fertige Bildteile. Ein hängendes Programm kann deshalb weder den
//! Bildaufbau aufhalten noch sein Fenster festkleben.
//!
//! Hier darf nichts mit `println!` ausgegeben werden: Auch die Konsole ist ein Fenster.
use crate::{clipboard, input, keyboard::{self, Key, Keyboard}, layouts, memory::frames, mouse::{self, Motion}, process::Program,
    scheduler::{self, Event, Mutex, INTERACTIVE}, station::Desk, time::{self, SystemTime, MILLISECOND, SECOND}};
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use alloc::{boxed::Box, collections::VecDeque, string::String, sync::Arc, vec::Vec};
use bootinfo::Framebuffer;
use grafik::{tabs::{Button, Part as Strip}, theme::*, tone, Rect, Scale, Surface, TextCache};
use nt::{shortcut::Act, window::*, Status};
use snap::Zone;
#[cfg(feature = "selftest")]
pub use snap::test_large;

mod backdrop;
mod bar;
mod calendar;
pub mod card;
pub mod care;
mod aid;
mod caret;
pub mod capture;
mod carry;
mod channels;
pub mod control;
mod day;
pub mod dock;
pub mod escape;
pub mod energy;
mod embed;
mod far;
#[cfg(feature = "selftest")]
pub use far::test as test_far;
mod field;
mod glass;
mod hung;
pub mod hotkeys;
pub mod keys;
pub mod launch;
mod letter;
mod mark;
mod lines;
pub mod mode;
mod motion;
pub mod lock;
pub mod paint;
pub mod passage;
pub mod pill;
pub mod pins;
pub mod popup;
mod ring;
pub mod run;
mod scheme;
pub mod shortcuts;
pub mod screens;
pub mod shows;
mod snap;
mod plans;
pub mod sound;
pub mod start;
mod tabs;
pub mod tray;
pub mod news;
pub mod notice;
pub mod rights;
mod terminal;
/// Nur für Messungen, sonst leer
pub mod timing;

pub use backdrop::backdrop;
pub use caret::set_caret;
pub use carry::{accept_files, give_files, may_carry, over_files, set_carried};
pub use control::{agents_changed, Agent};
pub use day::{shown_programs, Shown};
pub use tabs::{close_tab, empty_console, name_tab, add_unseen, clear_unseen, place_unseen, remove_unseen, resize_unseen, open_agent, open_console};
#[cfg(feature = "selftest")]
pub use tabs::{open_admin_tab, press_tab_key};
pub use embed::{embed, embedded, give_keys};
pub use letter::{find_window, hand_over, owner_of, send_letter, Answer, Data, Reply};

/// So weit reicht der Schatten über das Fenster hinaus.
const SHADOW: i32 = 28;
/// So breit ist der Rand zum Ändern der Größe, innen und außen.
const EDGE: i32 = 4;
const MIN_SIZE: (i32, i32) = (170, TITLE_BAR + 40);
/// Darunter passte in der Konsole kein Tab mehr neben die Knöpfe.
const MIN_CONSOLE: (i32, i32) = (360, 160);
/// Größer darf ein Fenster nie werden, egal wie groß der Bildschirm ist.
const MAX_SIZE: i32 = 8192;
/// Ihren Speicher begrenzt `new_image`, hier geht es nur um die Anzahl.
const MAX_WINDOWS: usize = 2048;
/// Je Prozess, damit für andere immer etwas übrig bleibt
const MAX_OWN_WINDOWS: usize = 512;
const DOUBLE_CLICK: u64 = 500 * MILLISECOND;
/// Öfter als so wird nicht neu gezeichnet.
const FRAME: u64 = 8 * MILLISECOND;

/// Nachrichten für einen Thread, siehe `nt::window`.
pub struct Queue {
    entries: Mutex<VecDeque<[u64; 6]>>,
    /// Von anderen Fenstern desselben Programms. Jede kündigt ein `EVENT_LETTER` an.
    letters: Mutex<VecDeque<letter::Letter>>,
    pub ready: Event,
    /// Seit dann hat der Thread nichts mehr abgeholt, zählt nur, wenn etwas da liegt.
    since: AtomicU64,
    /// Der Thread hat etwas geholt und ist noch nicht wiedergekommen.
    busy: AtomicBool,
}
/// So lange wartet auch Windows, bis ein Programm als hängend gilt.
const PATIENCE: u64 = 5 * SECOND;
impl Queue {
    const LIMIT: usize = 10_000;

    pub fn new() -> Self {
        Queue { entries: Mutex::new(VecDeque::new()), letters: Mutex::new(VecDeque::new()), ready: Event::new(true), since: AtomicU64::new(0), busy: AtomicBool::new(false) }
    }
    /// Seit fünf Sekunden liegt etwas da.
    fn is_stuck(&self) -> bool {
        !self.entries.lock().is_empty() && time::now().saturating_sub(self.since.load(Relaxed)) > PATIENCE
    }
    fn add(&self, message: [u64; 6]) -> Result<(), Status> {
        {
            let mut entries = self.entries.lock();
            // Von Bewegungen und Größen zählt nur die letzte.
            let replaceable = |m: &[u64; 6]| m[0] != 0 && matches!(m[1] as u32, WM_MOUSEMOVE | EVENT_SIZE | EVENT_MOVE);
            let mut last = entries.iter_mut().rev().take_while(|m| replaceable(m) && replaceable(&message));
            match last.find(|m| m[..2] == message[..2]) {
                Some(last) => *last = message,
                None => {
                    if entries.len() >= Self::LIMIT || entries.try_reserve(1).is_err() {
                        return Err(Status::INSUFFICIENT_RESOURCES);
                    }
                    if entries.is_empty() {
                        self.since.store(time::now(), Relaxed);
                    }
                    entries.push_back(message);
                }
            }
        }
        self.ready.signal();
        Ok(())
    }
    /// `None` bei Zeitablauf oder Ende des Programms.
    pub fn next(&self, deadline: u64) -> Option<[u64; 6]> {
        self.busy.store(false, Relaxed);
        loop {
            {
                let mut entries = self.entries.lock();
                if let Some(message) = entries.pop_front() {
                    self.since.store(time::now(), Relaxed);
                    self.busy.store(true, Relaxed);
                    return Some(message);
                }
                self.ready.reset();
            }
            if !self.ready.wait_program(deadline) || scheduler::program_is_ending() {
                return None;
            }
        }
    }
    /// Der Thread zeigt etwas an und wartet nun auf den Benutzer.
    fn forget(&self, window: u32) {
        self.entries.lock().retain(|message| message[0] != window.into());
    }
}

/// Wem ein Fenster gehört
#[derive(Clone)]
pub struct Owner {
    pub thread: u32,
    pub process: u32,
    pub queue: Arc<Queue>,
    pub program: Arc<Program>,
    pub desk: Arc<Desk>,
    /// Wer den Prozess gestartet hat, und seine Stufe, als das Fenster entstand. Höher steigt sie nie.
    pub starter: u32,
    pub level: u32,
}
/// Wer nach den Fenstern anderer fragt. Ohne `program` gibt es für ihn nur die eigenen, so schränkt es ein Job ein.
pub struct Caller<'a> {
    pub process: u32,
    /// Wer ihn gestartet hat
    pub parent: u32,
    pub program: Option<&'a Program>,
    pub desk: Arc<Desk>,
    pub level: u32,
}
impl Owner {
    /// Darf dieser Prozess ihm Daten schicken? Zwischen zwei Prozessen geht das nur auf demselben Desktop.
    fn allows(&self, caller: &Caller) -> bool {
        self.process == caller.process
            || Arc::ptr_eq(&self.desk, &caller.desk) && caller.program.is_some_and(|program| self.program.is_same(program))
    }
    /// Darf er wissen, wo das Fenster liegt, und hineinzeichnen? Browser zeichnen aus einem Hilfsprozess, den sie selbst mit
    /// weniger Rechten starten. Was im Fenster schon zu sehen ist, erfährt der nicht.
    fn shows(&self, caller: &Caller) -> bool {
        self.allows(caller) || self.process == caller.parent && Arc::ptr_eq(&self.desk, &caller.desk)
            && caller.program.is_some_and(|program| self.program.is_same_file(program))
    }
    /// Hört das Fenster auf ihn? Dann darf er es einhängen, bewegen und umgestalten. Das gilt für den, der den Prozess gestartet hat, und für dasselbe
    /// Programm, nie aber für jemanden mit weniger Rechten.
    fn obeys(&self, caller: &Caller) -> bool {
        self.level <= caller.level && (self.allows(caller) || self.starter == caller.process && Arc::ptr_eq(&self.desk, &caller.desk) && caller.program.is_some())
    }
}

struct Window {
    id: u32,
    /// Dieses Layout kennt das Programm schon.
    layout: u32,
    /// `None` = Konsole
    owner: Option<Owner>,
    /// Fenster, vor dem dieses immer liegt
    parent: u32,
    title: String,
    /// Steht für seine Fensterklasse, 0 = keine. Nur das eigene Programm kann danach suchen.
    name: u64,
    /// Mit Titelleiste und Rand
    frame: Rect,
    /// Vor dem Vergrößern
    normal: Rect,
    /// Kleiner will es das Programm nicht, siehe `MARK_LEAST`.
    smallest: (i32, i32),
    style: u32,
    cursor: u32,
    /// Symbol für die Taskleiste, leer = keines
    icon: Vec<u32>,
    /// Deckkraft des ganzen Fensters, und die Farbe, wo der Inhalt ganz durchsichtig ist
    alpha: u8,
    key: Option<u32>,
    /// Jeder Punkt hat eine eigene Deckkraft. Rahmen und Schatten gibt es dann nicht.
    deep: bool,
    /// Für diese Größe ist `image` gezeichnet.
    scale: Scale,
    /// Gehört einem anderen Benutzer als dem, der gerade hier sitzt, oder liegt auf einem eigenen Desktop. Das Programm läuft
    /// weiter und merkt nichts.
    away: bool,
    /// Nimmt Dateien aus anderen Programmen, und ob seines Administratorrechte hat
    takes: Option<bool>,
    /// Kommt gerade aus dem Dock geflogen, zu sehen ist solange nur sein Bild.
    flying: bool,
    /// Möchte gesehen werden, steht aber hinten, siehe `alert`.
    alert: bool,
    /// Nur beim Schreibtisch, siehe `backdrop`. `image` bleibt dann leer.
    sheet: Option<backdrop::Sheet>,
    /// In ein anderes Fenster eingehängt
    hosted: Option<embed::Hosted>,
    /// Sein Gast, der gerade die Tasten bekommt
    inner: u32,
    /// Wie es auf Aufnahmen erscheint, siehe `CAPTURE_SHOWN`
    capture: u32,
    /// Bleibt vor allen anderen, weil das Programm es will oder der Benutzer es angeheftet hat.
    front: bool,
    pinned: bool,
    /// Leer, solange ein verstecktes Fenster keines braucht. Viele Programme halten Dialoge bereit, die keiner öffnet.
    image: Surface,
}
impl Window {
    fn is_on_top(&self) -> bool {
        self.level() > 0
    }
    /// Kleine Karten der Programme liegen auch vor einem angehefteten Fenster, sonst sähe man sie nicht.
    fn level(&self) -> u8 {
        if self.front { 2 } else { u8::from(self.pinned) }
    }
    fn has(&self, flag: u32) -> bool {
        self.style & flag != 0
    }
    fn process(&self) -> Option<u32> {
        self.owner.as_ref().map(|owner| owner.process)
    }
    /// Offenes Fenster eines Programms, auch verkleinert. Aufgeklappte Listen und Ähnliches zählen nicht.
    fn is_program(&self) -> bool {
        self.owner.as_ref().is_some_and(|owner| owner.desk.is_first()) && self.has(VISIBLE) && !self.has(POPUP) && !self.is_backdrop()
    }
    fn is_backdrop(&self) -> bool {
        self.sheet.is_some()
    }
    /// Gerade zu sehen und etwas, das man weglegen kann
    fn is_in_the_way(&self) -> bool {
        self.is_shown() && !self.has(POPUP) && !self.is_backdrop()
    }
    fn is_shown(&self) -> bool {
        self.style & (VISIBLE | MINIMIZED) == VISIBLE && !self.away && !self.is_put_away()
    }
    /// Teil des Rahmens, der dem Programm gehört
    fn client(&self) -> Rect {
        client_of(&self.frame, self.style)
    }
    /// Farbe der Titelleiste. Liegt der Rahmen des Programms gleich darunter, gehört sie dazu.
    fn bar(&self, tint: Option<grafik::Color>) -> grafik::Color {
        let frame = grafik::washed(grafik::theme::FRAME, tint);
        let first = (!self.image.bounds().is_empty()).then(|| self.image.read(0)[0] & 0xff_ffff);
        // Im Dunkeln sagt die Farbe auch, ob das Programm mitmacht. Fremde bleiben hell.
        let own = [frame, tone(SURFACE), tone(CANVAS)];
        first.filter(|first| own[..if grafik::is_dark() { 3 } else { 1 }].contains(first)).unwrap_or(SURFACE)
    }
    /// Mit runden Ecken?
    fn is_round(&self) -> bool {
        self.has(CAPTION | POPUP) && !self.has(MAXIMIZED | PLAIN) && !self.is_hosted()
            && self.frame.width() >= 2 * WINDOW_RADIUS && self.frame.height() >= 2 * WINDOW_RADIUS
    }
    /// Lässt nichts durchscheinen.
    fn is_opaque(&self) -> bool {
        self.alpha == 255 && self.key.is_none() && !self.deep && !self.is_backdrop()
    }
    /// Ist hier nichts, was man anklicken könnte?
    fn is_open_at(&self, x: i32, y: i32) -> bool {
        if self.is_backdrop() {
            return false;
        }
        if self.is_hosted() && !self.seen().contains(x, y) {
            return true;
        }
        let client = self.client();
        let (x, y) = (x - client.left, y - client.top);
        let (x, y) = (self.scale.to(x), self.scale.to(y));
        let pixel = || self.image.bounds().contains(x, y).then(|| self.image.read(y)[x as usize]);
        self.alpha < FAINT_ALPHA || self.key.is_some_and(|key| pixel() == Some(key))
            || self.deep && pixel().is_none_or(|pixel| (pixel >> 24) * u32::from(self.alpha) / 255 < FAINT_ALPHA.into())
    }
    /// Alles, was sich beim Bewegen ändert
    fn area(&self) -> Rect {
        if self.is_hosted() { self.seen() } else if self.has(MAXIMIZED) || self.is_backdrop() { self.frame } else { self.frame.grown(SHADOW) }
    }
    /// Kleiner zieht es die Maus nicht.
    fn least(&self) -> (i32, i32) {
        let least = if self.has(TABS) { MIN_CONSOLE } else { MIN_SIZE };
        (least.0.max(self.smallest.0), least.1.max(self.smallest.1))
    }
    /// Knöpfe der Titelleiste von rechts nach links, soweit sie hineinpassen
    fn buttons(&self) -> impl Iterator<Item = (Button, Rect)> + '_ {
        let all = [(Button::Close, CLOSABLE), (Button::Maximize, MAXIMIZABLE), (Button::Minimize, MINIMIZABLE)];
        let present = all.into_iter().filter(|&(_, flag)| self.has(CAPTION) && !self.has(BARE) && self.has(flag));
        let fitting = present.enumerate().map(|(i, (button, _))| {
            let border = i32::from(!self.has(MAXIMIZED));
            let right = self.frame.right - border - 8 - i as i32 * TITLE_BUTTON;
            // Schließen reicht bis in die Ecke, dorthin trifft man ohne Zielen.
            let end = if i == 0 { self.frame.right - border } else { right };
            (button, Rect::new(right - TITLE_BUTTON, self.frame.top + border, end, self.frame.top + borders(self.style)[1] - 1))
        });
        fitting.take_while(|(_, area)| area.meet(&self.frame) == *area)
    }
    fn event(&self, message: u32, first: u64, second: u64) -> Option<(Owner, [u64; 6])> {
        let owner = self.owner.clone()?;
        Some((owner, [self.id.into(), message.into(), first, second, time::now() / MILLISECOND, 0]))
    }
}

/// Größe des Inhalts zu einem Rahmen. Dieselbe Rechnung braucht `AdjustWindowRect`.
fn client_of(frame: &Rect, style: u32) -> Rect {
    let [left, top, right, bottom] = borders(style);
    Rect::new(frame.left + left, frame.top + top, frame.right - right, frame.bottom - bottom)
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Part {
    Client,
    Title,
    Button(Button),
    /// Etwas in der Leiste mit den Tabs, das kein Knopf des Fensters ist
    Strip(Strip),
    /// Bits: 1 links, 2 rechts, 4 oben, 8 unten
    Edge(u8),
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    Nothing,
    Start,
    /// Lupe daneben
    Search,
    /// Freie Stelle in der Taskleiste
    Bar,
    Clock,
    /// Zeichen für laufende KI-Agenten, neben dem für das Netz
    Agents,
    /// Symbol im Infobereich, 0 = der Pfeil
    Tray(u32),
    /// Zeichen neben der Uhr
    Status,
    /// Offene Programmliste, vielleicht eine Zeile davon
    Menu(Option<usize>),
    /// Aufgeklapptes Menü oder der Verlauf der Zwischenablage
    Popup(Option<popup::Spot>),
    Taskbar(u32),
    /// Symbol im Dock ohne Fenster: seine Stelle dort
    Dock(u8),
    /// Meldung des Systems
    Notice(notice::Part),
    /// Pille mit dieser Nummer in der Liste, und wo darauf
    Pill(u32, notice::Part),
    /// Karte oder kleines Fenster vom Wohlbefinden
    Care(care::Spot),
    /// Karte mit den Aufteilungen, und welches Feld in welchem Bild
    Plan(Option<(u8, u8)>),
    Window(u32, Part),
}
/// Was die gedrückte linke Taste gerade tut
#[derive(Clone, Copy)]
enum Drag {
    /// Knopf der Titelleiste
    Press(u32, Button),
    /// Tab oder Zeichen daneben, wo es anfing, und ob sich der Zeiger schon bewegt hat
    Strip(Strip, (i32, i32), bool),
    /// Abstand vom Zeiger zur Ecke des Fensters
    Move(u32, i32, i32),
    /// Kanten, Anfang des Zeigers, Anfang des Fensters
    Resize(u32, u8, (i32, i32), Rect),
    /// Markiert in der Konsole.
    Mark,
    /// A pinned program in the taskbar, see `pins`
    Pin,
    /// Nichts mehr, aber auch das Loslassen geht kein Programm etwas an.
    Ignore,
}

struct Desktop {
    screen: Framebuffer,
    /// Wie `image` und `corner` vom Bildschirm `view`, siehe `screens::View`
    scale: Scale,
    /// Welcher gerade dran ist. Außerhalb des Zeichnens immer der erste, siehe `turn_to`.
    view: usize,
    /// In den Punkten, mit denen auch Programme rechnen
    bounds: Rect,
    /// Weitere Bildschirme neben diesem
    others: Vec<screens::Other>,
    /// Wo sie liegen sollen, je Ausgang der Karte eine Seite wie `SIDE_RIGHT`
    places: screens::Places,
    percents: screens::Percents,
    /// Fertiges Bild, von dem Teile in den Bildspeicher kommen
    image: Surface,
    cache: TextCache,
    /// Alle Symbole und die Auswahl in dieser Farbe, wenn der Benutzer das will
    tint: Option<grafik::Color>,
    day: day::Day,
    /// Der Zeiger fehlt im Bild, nur solange `copies_plain` eines macht.
    no_pointer: bool,
    camera: capture::Capture,
    /// Hintergrundbild, fertig gerechnet. Ohne Speicher dafür gibt es nur einen Verlauf.
    wallpaper: Option<Surface>,
    /// Dahin geht es über, wenn es dunkel wird. Fehlt es, wird der Hintergrund nur dunkler.
    evening: Option<Surface>,
    /// Das nächste `evening` mit dem Programm, das es geschickt hat. Es wird erst mit dem Bild dazu ausgetauscht, sonst wäre kurz etwas Falsches zu sehen.
    coming: Option<(u32, Surface)>,
    /// Gehören beide zu Bildern, die mit der Sonne wandern? Dann welche es sind, siehe `nt::sun::scene`.
    scene: Option<[u32; 2]>,
    /// Selbst gewählt, nicht das vom ersten Einschalten
    own_wallpaper: bool,
    /// Die Grafikkarte zeigt es, nicht der Bildspeicher der Firmware.
    on_card: bool,
    /// Die Karte setzt die Fenster zusammen, siehe `card`.
    on_3d: Option<Box<card::Card>>,
    corner: paint::Corner,
    pointers: grafik::Pointers,
    /// Von hinten nach vorn
    windows: Vec<Window>,
    next: u32,
    active: u32,
    /// Bekommt alle Mausmeldungen
    capture: u32,
    /// Hat zuletzt eine Mausbewegung bekommen
    hover: u32,
    /// Worüber der Zeiger steht, für Hervorhebungen
    under: Hit,
    pointer: (i32, i32),
    buttons: u8,
    /// Aus einem Programm über einem anderen losgelassen
    dropped: Option<carry::Dropped>,
    /// Bild, das ein Programm beim Ziehen an den Zeiger hängt
    carried: Option<carry::Carried>,
    /// Zeigt, wo gerade geschrieben wird.
    caret: caret::Caret,
    snap: snap::Snap,
    /// Helfer für die Maus
    aid: aid::Aid,
    plans: plans::Plans,
    keys: [u64; 4],
    /// Die Windows-Taste ist unten, und noch keine andere kam dazu.
    windows_key: Option<bool>,
    /// Dieses Fenster erfährt mit `WM_SHORTCUT`, was gedrückt wird, bei `true` auch Kombinationen.
    listener: Option<(u32, bool)>,
    /// Von Programmen angemeldet
    hotkeys: Vec<hotkeys::HotKey>,
    /// Das Programm vorn hält ⌘ für Strg, siehe `command_key`.
    as_control: bool,
    /// Diese Taste geht gerade als Strg weiter und ist deshalb kein Kürzel.
    passing: bool,
    /// Seit wann die Windows-Taste dabei gehalten wird
    held_since: u64,
    /// Davon gedrückt, seit das jetzige Programm vorn ist
    seen: [u64; 4],
    /// Prozesse, die sich schon einmal selbst nach vorn geholt haben, neueste zuletzt
    tray: tray::Tray,
    known: VecDeque<u32>,
    /// Kind und das Programm, mit dem es sich das eine Mal teilt, neueste zuletzt
    kin: VecDeque<(u32, u32)>,
    /// War vorn, bis es sein Fenster selbst weggenommen hat. Gilt bis zur nächsten Eingabe.
    left: Option<u32>,
    drag: Option<Drag>,
    /// Letzter Klick in eine Titelleiste
    click: (u64, u32, (i32, i32)),
    dirty: Vec<Rect>,
    console: tabs::Console,
    /// Weitere Fenster der Konsole, aus herausgezogenen Tabs
    consoles: Vec<tabs::Console>,
    /// Pseudo consoles: programs write there, and nobody sees it.
    unseen: Vec<terminal::Terminal>,
    start: start::Start,
    popup: Option<popup::Popup>,
    /// Startmenü, Kalender, Mitteilungen und Kontrollzentrum auf dem Weg hinein oder hinaus
    motions: [Option<motion::Motion>; 4],
    /// Wo die rechte Taste hinunterging
    right: Option<Hit>,
    /// Mit Windows+D ausgeblendet, von hinten nach vorn
    put_away: Vec<u32>,
    /// Alles, was sich gemeldet hat, je Benutzer
    center: news::Center,
    notices: VecDeque<notice::Notice>,
    pills: pill::Pills,
    /// Seit wann die vorderste zu sehen ist
    notice_since: u64,
    minute: u64,
    /// Gezeigte Sekunde, seit 1601
    second: u64,
    dock: bar::Dock,
    row: dock::Row,
    launches: launch::Launches,
    /// Alles, was gerade aus Glas ist
    panes: Vec<glass::Pane>,
    /// Bild des Ladezeichens, siehe `animate`
    step: u32,
    lock: Option<lock::Lock>,
    /// Gerade wird aus dem Sperrbild der Schreibtisch oder umgekehrt.
    passage: Option<passage::Way>,
    /// Frage nach Administratorrechten. Bis zur Antwort geht nichts anderes.
    ask: Option<rights::Ask>,
    /// Diese Fenster sollen zugehen, siehe `hung`.
    closing: Vec<u32>,
    look_of_lock: nt::lock::LockLook,
    /// Eigenes Bild dafür
    lock_picture: Option<Surface>,
    shows: shows::Shows,
    /// Konto, dessen Fenster zu sehen sind
    session: u32,
    /// Tasten, die beim Anmelden gedrückt wurden. Auch ihr Loslassen geht danach kein Programm etwas an.
    held: [u64; 4],
    energy: energy::Energy,
    /// Wie es dem Netz zuletzt ging, siehe `control::renew`
    net: control::Net,
    /// Lautstärke und Mixer
    sound: sound::Sound,
    /// KI-Agenten, die gerade laufen
    agents: Vec<control::Agent>,
    /// Kürzel des Tastaturlayouts, solange es mehrere zum Wechseln gibt
    layout: Option<&'static str>,
    /// Restzeit des Timers, der als Nächstes um ist, für die Leiste. Leer, wenn keiner läuft oder sie dort nicht stehen soll
    timer: String,
    tiles: control::Tiles,
    care: care::Care,
    breath: control::Breath,
}

static DESKTOP: Mutex<Option<Desktop>> = Mutex::new(None);
/// Solange `work` läuft, holt der Desktop keine Eingaben ab.
#[cfg(feature = "selftest")]
pub fn paused(work: impl FnOnce()) {
    let _held = DESKTOP.lock();
    work();
}
static CHANGED: Event = Event::new(false);

/// Pfeil hoch und runter in der Konsole
pub const EARLIER: char = '\u{fddb}';
pub const LATER: char = '\u{fddc}';

/// Umschalttaste und Tab
pub const TAB_BACK: char = '\u{fddd}';
/// Tasten zum Bearbeiten der Zeile. Diese Nummern sind in Unicode nie ein Zeichen, tippen kann sie niemand.
pub const LEFT: char = '\u{fdd0}';
pub const RIGHT: char = '\u{fdd1}';
pub const WORD_LEFT: char = '\u{fdd2}';
pub const WORD_RIGHT: char = '\u{fdd3}';
pub const HOME: char = '\u{fdd4}';
pub const END: char = '\u{fdd5}';
pub const DELETE: char = '\u{fdd6}';
pub const DELETE_WORD: char = '\u{fdd7}';
pub const BACK_WORD: char = '\u{fdd8}';
/// Strg+Pos1 und Strg+Ende löschen alles davor oder dahinter.
pub const DELETE_BEFORE: char = '\u{fdd9}';
pub const DELETE_AFTER: char = '\u{fdda}';
pub const BREAK: char = '\u{3}';

/// Was eine Taste in der Konsole schreibt oder tut
fn console_char(key: &Key, keyboard: &Keyboard) -> Option<char> {
    if !key.down || keyboard.alt && !keyboard.alt_gr {
        return None;
    }
    let (shift, control) = (keyboard.shift != [false; 2], keyboard.control && !keyboard.alt_gr);
    Some(match (key.code, control) {
        (0x26, _) => EARLIER,
        (0x28, _) => LATER,
        (0x25, false) => LEFT,
        (0x25, true) => WORD_LEFT,
        (0x27, false) => RIGHT,
        (0x27, true) => WORD_RIGHT,
        (0x24, false) => HOME,
        (0x24, true) => DELETE_BEFORE,
        (0x23, false) => END,
        (0x23, true) => DELETE_AFTER,
        (0x2e, false) => DELETE,
        (0x2e, true) => DELETE_WORD,
        (0x08, true) => BACK_WORD,
        // Wie Strg+V
        (0x2d, _) if shift => '\u{16}',
        (0x09, _) if key.c.is_some() && shift => TAB_BACK,
        _ => return key.c,
    })
}
/// Sieht dieses Programm seinen Desktop gerade auf dem Bildschirm?
pub fn is_shown(desk: &Desk, program: &Program) -> bool {
    DESKTOP.lock().as_ref().is_some_and(|desktop| desktop.is_shown(desk, program))
}
/// Sieht der Benutzer von diesem Prozess ein Fenster?
pub fn shows(process: u32) -> bool {
    DESKTOP.lock().iter().flat_map(|desktop| &desktop.windows).any(|w| w.is_program() && w.process() == Some(process))
}
pub fn has_windows(thread: u32) -> bool {
    DESKTOP.lock().iter().flat_map(|desktop| &desktop.windows).any(|w| w.owner.as_ref().is_some_and(|owner| owner.thread == thread))
}
/// Bittet jedes Fenster, das gerade etwas annimmt, zuzugehen. Ohne `all` nur die des angemeldeten Benutzers
pub fn close_all(all: bool) {
    static ROUND: AtomicU32 = AtomicU32::new(1);
    let round = u64::from(ROUND.fetch_add(1, Relaxed).max(1));
    with(|desktop| {
        let open: Vec<u32> = desktop.windows.iter().filter(|w| w.is_program() && !w.has(DISABLED) && (all || !w.away)).map(|w| w.id).collect();
        open.into_iter().for_each(|id| {
            desktop.touch(id);
            desktop.send(id, WM_CLOSE, round, 0);
        });
    });
}
/// Titel des vordersten Fensters, das ein Programm noch offen hat
pub fn open_title(all: bool) -> Option<String> {
    DESKTOP.lock().as_ref()?.windows.iter().rev().find(|w| w.is_program() && (all || !w.away)).map(|w| w.title.clone())
}

/// Führt `work` mit dem Schreibtisch aus und zeichnet danach neu.
fn with<T>(work: impl FnOnce(&mut Desktop) -> T) -> Option<T> {
    let result = DESKTOP.lock().as_mut().map(work);
    CHANGED.signal();
    result
}

/// Zeigt den Schreibtisch, falls es einen Bildschirm gibt. `log` ist, was bisher darauf stand, das kommt in die
/// Konsole. Sie bleibt zu, bis jemand sie im Startmenü öffnet. Die Tastatur geht auch ohne.
pub fn start(screen: Option<Framebuffer>, log: &str) {
    if let Some(screen) = screen {
        open(screen, log);
    }
    scheduler::spawn("Fenster", INTERACTIVE, run).expect("Speicher voll");
    hung::start();
    far::start();
}
pub fn real_size(screen: &Framebuffer) -> (i32, i32) {
    (screen.width.min(16384) as i32, screen.height.min(16384) as i32)
}
/// Eine der Stufen zum Auswählen
fn fits(screen: &Framebuffer, percent: i32) -> bool {
    Scale::STEPS.contains(&percent) && Scale::new(percent).fits(real_size(screen))
}
/// Vorschlag in Prozent, je nachdem, wie dicht die Punkte liegen
pub fn recommended(screen: &Framebuffer) -> i32 {
    let wanted = match (screen.dpi, screen.width) {
        (0, 3200..) => 200,
        (0, _) => 100,
        // Große Fernseher haben weite Punkte, stehen aber auch weit weg.
        (dpi, width) => (dpi.min(1000) as i32 * 100 / 110).max(if width >= 3840 { 150 } else { 100 }),
    };
    Scale::STEPS.into_iter().filter(|&percent| fits(screen, percent)).min_by_key(|percent| (percent - wanted).abs()).unwrap_or(100)
}
fn open(screen: Framebuffer, log: &str) {
    let real = real_size(&screen);
    let scale = Scale::new(recommended(&screen));
    let (width, height) = (scale.covering(real.0), scale.covering(real.1));
    let mut image = Surface::for_screen(real.0, real.1).expect("Zu wenig Speicher für den Bildschirm");
    image.set_scale(scale);
    let mut desktop = Desktop {
        screen,
        scale,
        view: 0,
        bounds: Rect::new(0, 0, width, height),
        others: Vec::new(),
        places: Default::default(),
        percents: Default::default(),
        image,
        cache: TextCache::new(),
        tint: None,
        day: Default::default(),
        no_pointer: false,
        camera: Default::default(),
        wallpaper: None,
        evening: None,
        coming: None,
        scene: None,
        own_wallpaper: false,
        on_card: false,
        on_3d: None,
        corner: paint::Corner::new(scale),
        pointers: grafik::Pointers::default(),
        windows: Vec::new(),
        next: 1,
        active: 0,
        capture: 0,
        dropped: None,
        carried: None,
        caret: caret::Caret::default(),
        aid: aid::Aid::default(),
        snap: snap::Snap::default(),
        plans: plans::Plans::default(),
        hover: 0,
        under: Hit::Nothing,
        pointer: (width / 2, height / 2),
        buttons: 0,
        keys: [0; 4],
        windows_key: None,
        listener: None,
        hotkeys: Vec::new(),
        as_control: false,
        passing: false,
        held_since: 0,
        seen: [0; 4],
        known: VecDeque::new(), tray: tray::Tray::default(), kin: VecDeque::new(), left: None,
        drag: None,
        click: (0, 0, (0, 0)),
        dirty: Vec::new(),
        console: tabs::Console::default(),
        consoles: Vec::new(),
        unseen: Vec::new(),
        start: start::Start::default(),
        popup: None,
        motions: Default::default(),
        right: None,
        put_away: Vec::new(),
        center: news::Center::default(),
        notices: VecDeque::new(),
        pills: Default::default(),
        notice_since: 0,
        minute: 0,
        second: 0,
        dock: bar::Dock::default(),
        row: dock::Row::default(),
        launches: launch::Launches::default(),
        panes: Vec::new(),
        step: 0,
        lock: None,
        passage: None,
        ask: None,
        closing: Vec::new(),
        look_of_lock: nt::lock::LockLook::FIRST,
        lock_picture: None,
        shows: Default::default(),
        session: crate::accounts::current().id,
        held: [0; 4],
        energy: energy::Energy::new(),
        net: Default::default(),
        sound: Default::default(),
        agents: Vec::new(),
        layout: None,
        timer: String::new(),
        tiles: control::Tiles::default(),
        care: care::Care::default(),
        breath: control::Breath::default(),
    };
    desktop.wallpaper = Surface::new(real.0, real.1, 0);
    if let Some(image) = &mut desktop.wallpaper {
        grafik::wallpaper(&mut grafik::Canvas::new(image), real.0, real.1, &grafik::RINGS[0]);
    }
    let size = terminal::Terminal::size(width, height);
    let style = CAPTION | MINIMIZABLE | MAXIMIZABLE | RESIZABLE | CLOSABLE | VISIBLE | TABS;
    let [left, top, right, bottom] = borders(style);
    let (outer_width, outer_height) = (size.0 + left + right, size.1 + top + bottom);
    let work = desktop.work_area();
    let frame = Rect::sized((work.width() - outer_width) / 2, (work.height() - outer_height) / 2,
        outer_width, outer_height);
    let console = desktop.add(None, 0, "Konsole".into(), frame, style).expect("Zu wenig Speicher für die Konsole");
    if cfg!(feature = "selftest") {
        desktop.activate(console); // Die Tests tippen gleich hinein.
    } else {
        desktop.close(console);
    }
    let terminal = terminal::Terminal::new(size, input::front());
    desktop.console = tabs::Console { window: console, terminals: alloc::vec![terminal], log: log.into(), ..Default::default() };
    desktop.damage(desktop.bounds());
    if crate::accounts::asks() {
        desktop.lock(false);
    }
    *DESKTOP.lock() = Some(desktop);
}

fn run() {
    let mut keyboard = Keyboard::default();
    let mut mouse = mouse::Decoder::default();
    let mut animation = None;
    loop {
        if keyboard::collect() {
            keyboard::INPUT.signal();
        }
        let left = 60 * SECOND - SystemTime::now().0 % (60 * SECOND / 100) * 100;
        scheduler::wait_several(&[&keyboard::INPUT, &CHANGED], false,
            (time::now() + left).min(animation.unwrap_or(u64::MAX)));
        #[cfg(feature = "measure")]
        let (oldest, begun) = (timing::begin(), time::now());
        let mut held = DESKTOP.lock();
        // Erst ab hier ist es Arbeit. Zählte das Warten auf andere mit, läge danach die Eingabe umso länger brach.
        let start = time::now();
        if let Some(desktop) = held.as_mut() {
            #[cfg(feature = "measure")]
            let buttons = desktop.buttons;
            // Ist die Zeit schon um, gilt das vor der Eingabe, die jetzt kommt.
            desktop.rest(time::now());
            while let Some(event) = mouse.next() {
                if let Some(event) = desktop.wakes_by_mouse(event) {
                    desktop.mouse(event);
                }
            }
            while let Some(key) = keyboard.next() {
                if !desktop.wakes_by_key(&key) {
                    desktop.key(key, &keyboard);
                }
            }
            let rest = desktop.rest(time::now());
            // Im Dunkeln bewegt sich nichts.
            animation = if desktop.is_dark() { rest } else { [rest, desktop.animate(), desktop.animate_start(), desktop.animate_lock(), desktop.animate_passage(), desktop.animate_fade(), desktop.animate_hung(), desktop.animate_ask(), desktop.animate_bar(),
                desktop.animate_clock(), desktop.animate_timer(), desktop.animate_tiles(), desktop.animate_motions(), desktop.animate_notice(), desktop.animate_pills(), desktop.animate_care(), desktop.animate_breath(), desktop.animate_loud(), desktop.animate_shows(), desktop.animate_caret(), desktop.animate_aid(), desktop.animate_snap(), desktop.animate_plans(), desktop.animate_tabs()].into_iter().flatten().min() };
            #[cfg(feature = "measure")]
            {
                if desktop.buttons & !buttons != 0 {
                    timing::pressed(oldest);
                }
                let handled = time::now();
                let points = desktop.dirty.iter().map(|area| area.width() as u64 * area.height() as u64).sum();
                desktop.paint();
                let popup = desktop.windows.iter().any(|w| w.is_shown() && w.has(POPUP));
                timing::frame([oldest, begun, handled], points, matches!(desktop.drag, Some(Drag::Move(..))), popup, desktop.start.open);
                animation = [animation, timing::report()].into_iter().flatten().min();
            }
            #[cfg(not(feature = "measure"))]
            desktop.paint();
        } else {
            while let Some(key) = keyboard.next() {
                keys::press(&key, &keyboard, false);
            }
        }
        drop(held);
        // Was danach kommt, wartet vielleicht auf andere, die den Schreibtisch gerade haben. Auch das ist keine Arbeit.
        let end = time::now();
        tabs::serve_new();
        energy::finish();
        control::renew();
        // Gezählt ab dem Anfang, sonst käme die Zeit zum Zeichnen noch dazu. Dauert es länger, bleibt trotzdem ein Drittel
        // der Zeit für Programme.
        scheduler::sleep_until((start + FRAME).max(end + (end - start) / 2));
    }
}

/// Wartet, bis alles gezeichnet ist. Zwischen zwei Bildern ruht der Thread, je nach dem, wie lange das letzte gedauert hat.
#[cfg(feature = "selftest")]
pub fn wait_drawn() {
    let mut quiet = 0;
    while quiet < 2 {
        scheduler::sleep_until(time::now() + SECOND / 4);
        quiet = if with(|desktop| desktop.dirty.is_empty() && desktop.passage.is_none() && desktop.row.flights.is_empty()).unwrap_or(true) { quiet + 1 } else { 0 };
    }
}

/// Solange `work` läuft, zeichnet niemand.
#[cfg(feature = "selftest")]
pub fn hold<T>(work: impl FnOnce() -> T) -> T {
    let _desktop = DESKTOP.lock();
    work()
}

/// Hält jemand die Oberfläche lange fest, geht es danach trotzdem sofort weiter.
#[cfg(feature = "selftest")]
pub fn test_pause() {
    const HELD: u64 = 900 * MILLISECOND;
    wait_drawn();
    with(|desktop| {
        desktop.damage(desktop.bounds());
        CHANGED.signal();
        scheduler::sleep_until(time::now() + HELD);
    });
    let free = time::now();
    // Das erste Bild zeigt noch nichts, die Pause käme erst danach.
    for _ in 0..2 {
        with(|desktop| desktop.damage(Rect::sized(0, 0, 9, 9)));
        while with(|desktop| !desktop.dirty.is_empty()).unwrap_or(false) {
            scheduler::sleep_until(time::now() + MILLISECOND);
        }
    }
    let late = time::now() - free;
    assert!(late < HELD / 3, "Nach langem Warten zeichnet die Oberfläche erst nach {} ms weiter", late / MILLISECOND);
}

/// Die Uhr wurde gestellt, also gleich neu zeichnen und nicht erst zur nächsten Minute.
pub fn show_time() {
    with(|desktop| {
        (desktop.minute, desktop.second) = (0, 0);
        // Bei einem Programm, das nichts abholt, ist die Warteschlange irgendwann voll, mehr passiert nicht.
        desktop.windows.iter().filter(|w| w.owner.is_some()).for_each(|w| desktop.send(w.id, WM_TIMECHANGE, 0, 0));
    });
}

/// Schreibt in einen Tab der Konsole. Ohne Tab kommt es ins Protokoll, siehe `Desktop::show_log`.
pub fn print(tab: Option<u32>, text: &str) {
    with(|desktop| if tab.is_none() { desktop.console.note(text) } else if let Some(terminal) = desktop.terminal(tab) {
        terminal.write(text);
    });
}
/// Rückt die Schreibstelle um so viele Stellen weiter, ohne etwas zu löschen.
pub fn step(tab: Option<u32>, by: isize) {
    with(|desktop| if let Some(terminal) = desktop.terminal(tab) {
        terminal.step(by);
    });
}

/// Inhalt der Konsole, Schreibstelle und Spalten. Ohne Bildschirm leer
#[cfg(feature = "selftest")]
pub fn read_console() -> (String, usize, usize) {
    with(|desktop| desktop.console.front().map(|terminal| (terminal.read().0, terminal.read().1, terminal.columns()))).flatten().unwrap_or_default()
}
#[cfg(feature = "selftest")]
pub use field::test as test_fields;
#[cfg(feature = "selftest")]
pub fn show_console() {
    with(|desktop| desktop.show_console());
}
/// Prozess, dessen Fenster vorn ist
#[cfg(feature = "selftest")]
pub fn front() -> Option<u32> {
    with(|desktop| desktop.process_of(desktop.active)).flatten()
}

/// Leert einen Tab der Konsole.
pub fn clear(tab: u32) {
    with(|desktop| if let Some(terminal) = desktop.terminal(Some(tab)) {
        terminal.clear();
    });
}

impl Desktop {
    fn bounds(&self) -> Rect {
        self.bounds
    }
    /// Gehören Maus und Tastatur gerade den Programmen?
    fn is_open(&self) -> bool {
        self.lock.is_none() && self.ask.is_none()
    }
    /// Nimmt sie ihnen weg. Was jetzt gedrückt ist, lässt für sie niemand mehr los.
    fn leave_programs(&mut self) {
        self.close_popup();
        self.end_drag();
        self.end_capture();
        for (held, keys) in self.held.iter_mut().zip(self.keys) {
            *held |= keys;
        }
        (self.buttons, self.keys, self.seen) = (0, [0; 4], [0; 4]);
        self.send(self.active, EVENT_ACTIVE, 0, 0);
    }
    /// Ist die Umschalttaste unten? Beim Anmelden und auf der Karte für Rechte zählt `held`.
    fn has_shift(&self) -> bool {
        (self.keys[0] | self.held[0]) >> 0x10 & 1 != 0
    }

    /// Merkt vor, dass dieser Teil neu gezeichnet werden muss.
    fn damage(&mut self, area: Rect) {
        self.spoil(&area);
        // Was die Effekte gemeldet haben, bleibt einzeln.
        let most = if self.dirty.len() > 16 { 280 } else { 16 };
        self.damage_within(area, most);
    }
    /// Kommen mehr als `most` Teile zusammen, wird daraus einer.
    fn damage_within(&mut self, area: Rect, most: usize) {
        let mut area = area.meet(&self.all());
        if area.is_empty() {
            return;
        }
        // Überlappendes zusammenlegen, sonst würde es mehrfach gezeichnet.
        while let Some(at) = self.dirty.iter().position(|other| !other.meet(&area).is_empty()) {
            area = area.join(&self.dirty.swap_remove(at));
        }
        if self.dirty.len() >= most {
            area = self.dirty.drain(..).fold(area, |all, one| all.join(&one));
        }
        self.dirty.push(area);
    }

    fn at(&self, id: u32) -> Option<usize> {
        self.windows.iter().position(|w| w.id == id)
    }
    fn window(&mut self, id: u32) -> Option<&mut Window> {
        self.windows.iter_mut().find(|w| w.id == id)
    }
    fn find(&self, id: u32) -> Option<&Window> {
        self.windows.iter().find(|w| w.id == id)
    }
    fn send(&self, id: u32, message: u32, first: u64, second: u64) {
        if let Some((owner, message)) = self.find(id).and_then(|w| w.event(message, first, second)) {
            let _ = owner.queue.add(message); // ist sie voll, hängt das Programm
        }
    }

    fn add(&mut self, owner: Option<Owner>, parent: u32, title: String, frame: Rect, style: u32)
        -> Result<u32, Status> {
        if self.windows.len() >= MAX_WINDOWS || self.windows.try_reserve(1).is_err() {
            return Err(Status::INSUFFICIENT_RESOURCES);
        }
        let mine = |w: &&Window| w.process().is_some() && w.process() == owner.as_ref().map(|o| o.process);
        if self.windows.iter().filter(mine).count() >= MAX_OWN_WINDOWS {
            return Err(Status::INSUFFICIENT_RESOURCES);
        }
        let scale = self.scale_for(&frame);
        let image = self.new_image(owner.as_ref(), 0, &frame, style, scale)?;
        let away = owner.as_ref().is_some_and(|owner| self.hides(owner));
        while self.next == 0 || self.at(self.next).is_some() {
            self.next = self.next.wrapping_add(1);
        }
        let id = self.next;
        self.next = self.next.wrapping_add(1);
        self.windows.push(Window { id, layout: layouts::current().id, owner, parent, title, name: 0, frame, normal: frame, smallest: (0, 0), style, cursor: 0, icon: Vec::new(), alpha: 255, key: None, deep: false, scale, away, takes: None, flying: false, alert: false, sheet: None, capture: nt::window::CAPTURE_SHOWN, front: false, pinned: false, hosted: None, inner: 0, image });
        self.settle_front(id);
        Ok(id)
    }
    /// Bild für den Inhalt eines Fensters, leer für versteckte. `old` ist das Fenster, dessen Bild es ersetzt.
    fn new_image(&self, owner: Option<&Owner>, old: u32, frame: &Rect, style: u32, scale: Scale) -> Result<Surface, Status> {
        let client = &client_of(frame, style);
        let (width, height) = (client.width().max(0), client.height().max(0));
        let hidden = style & VISIBLE == 0;
        let points = |rect: &Rect| i64::from(rect.width().max(0)) * i64::from(rect.height().max(0));
        // Ein Programm darf nicht den Speicher mit Fenstern füllen. Rahmen und Schatten zählen mit,
        // denn auch das Zeichnen kostet Zeit.
        if let Some(owner) = owner {
            // Ein verstecktes muss nur allein passen, der Rest zeigt sich beim Zeigen.
            let used: i64 = self.windows.iter()
                .filter(|w| !hidden && w.id != old && (w.has(VISIBLE) || !w.image.bounds().is_empty()))
                .filter(|w| w.owner.as_ref().is_some_and(|o| o.process == owner.process))
                .map(|w| points(&w.frame.grown(SHADOW))).sum();
            if used + points(&frame.grown(SHADOW)) > 8 * points(&self.all()).max(1 << 20) {
                return Err(Status::INSUFFICIENT_RESOURCES);
            }
        }
        if hidden {
            return Ok(Surface::default());
        }
        if (frames::user_pages() as i64) < points(&scale.rect(&Rect::new(0, 0, width, height))) / 1024 * 2 + 256 {
            return Err(Status::NO_MEMORY);
        }
        Surface::scaled(width, height, scale, SURFACE).ok_or(Status::NO_MEMORY)
    }

    /// Ändert Lage und Größe. Reicht der Speicher nicht, bleibt alles, wie es ist.
    fn set_frame(&mut self, id: u32, frame: Rect) -> Result<(), Status> {
        let style = self.find(id).ok_or(Status::INVALID_HANDLE)?.style;
        self.reshape(id, frame, style)
    }
    /// Lage und Stil zusammen, denn vom Stil hängt ab, wie groß der Inhalt ist.
    fn reshape(&mut self, id: u32, frame: Rect, style: u32) -> Result<(), Status> {
        let window = self.find(id).ok_or(Status::INVALID_HANDLE)?;
        if (window.frame, window.style) == (frame, style) {
            return Ok(());
        }
        let (old_client, client) = (window.client(), client_of(&frame, style));
        if window.frame != frame {
            self.drop_glide(id);
        }
        let window = self.find(id).ok_or(Status::INVALID_HANDLE)?;
        let size = |client: &Rect| (client.width().max(0), client.height().max(0));
        let resized = size(&old_client) != size(&client);
        // Liegt es jetzt zum größten Teil auf einem Bildschirm mit anderer Größe, zeichnet das Programm dafür neu.
        let (before, mut scale) = (window.scale, match self.find(window.outermost()) {
            _ if window.is_backdrop() => window.scale,
            // Ein Gast wird so groß gezeichnet wie das Fenster um ihn herum.
            Some(host) if window.is_hosted() => host.scale,
            _ => self.scale_for(&frame),
        });
        let new = |scale: Scale| self.new_image(window.owner.as_ref(), id, &frame, style, scale);
        let mut image = if scale == before { None } else { new(scale).ok() };
        if image.is_none() {
            // Reicht der Speicher dafür nicht, bleibt es, wie es ist, und wird beim Zeigen umgerechnet.
            scale = before;
            image = if resized { Some(new(scale)?) } else { None };
        }
        let window = self.window(id).ok_or(Status::INVALID_HANDLE)?;
        let (old_area, restyled) = (window.area(), window.style != style);
        (window.frame, window.style) = (frame, style);
        if let Some(mut image) = image {
            // Bis das Programm neu zeichnet, bleibt der alte Inhalt stehen.
            if scale == before { paint::copy(&window.image, &mut image) } else { paint::stretch(&window.image, &mut image) }
            (window.image, window.scale) = (image, scale);
        }
        let (after, shown) = (window.area(), window.is_shown());
        if shown {
            // Bleiben Größe und Stil, sieht das Fenster selbst noch genauso aus.
            if resized || restyled || scale != before {
                self.damage(old_area);
                self.damage(after);
            } else {
                self.damage_place(old_area);
                self.damage_place(after);
            }
        }
        if scale != before {
            if self.is_console(id) {
                self.with_console(id, |own| {
                    own.fit_console();
                    own.console.terminals.iter_mut().for_each(terminal::Terminal::redraw);
                });
            }
            self.send(id, EVENT_SCALE, scale.percent() as u64, 0);
        }
        if (old_client.left, old_client.top) != (client.left, client.top) {
            self.send(id, EVENT_MOVE, client.left as u32 as u64, client.top as u32 as u64);
        }
        if resized {
            if self.is_console(id) {
                self.with_console(id, Self::fit_console);
            }
            self.send(id, EVENT_SIZE, client.width() as u32 as u64, client.height() as u32 as u64);
        }
        // Bei einem Gast macht das `put_guest`, sobald auch sein Ausschnitt stimmt.
        if !self.find(id).is_some_and(Window::is_hosted) {
            self.take_guests_along(id);
        }
        Ok(())
    }
    /// Reicht der Speicher nicht, um es zu zeigen, bleibt es versteckt.
    fn set_style(&mut self, id: u32, clear: u32, set: u32) -> Result<(), Status> {
        let window = self.find(id).ok_or(Status::INVALID_HANDLE)?;
        let shown = (window.style & !clear | set) & (VISIBLE | MINIMIZED) == VISIBLE;
        if shown && window.image.bounds().is_empty() && !window.is_backdrop() {
            let image = self.new_image(window.owner.as_ref(), id, &window.frame, window.style | VISIBLE, window.scale)?;
            self.window(id).ok_or(Status::INVALID_HANDLE)?.image = image;
        }
        let window = self.window(id).ok_or(Status::INVALID_HANDLE)?;
        let (before, old) = (window.area(), window.style);
        window.style = window.style & !clear | set;
        let (after, new) = (window.area(), window.style);
        // Wer nur ein unsichtbares Fenster für Nachrichten hat, hat noch nichts gezeigt.
        if let Some(owner) = window.owner.as_ref().filter(|_| shown && !window.away && window.frame.width() >= launch::LINE && window.frame.height() >= launch::LINE) {
            owner.program.sight.show();
        }
        // Nur Fenster, die auch in der Leiste stehen
        if new & CAPTION != 0 && window.parent == 0 && !window.away {
            let event = match (old & VISIBLE != 0, new & VISIBLE != 0) {
                (false, true) => "Open",
                (true, false) => "Close",
                (true, true) if new & !old & MINIMIZED != 0 => "Minimize",
                (true, true) if old & !new & MINIMIZED != 0 => "RestoreUp",
                _ => "",
            };
            if !event.is_empty() {
                self.sound(event);
            }
        }
        self.damage(before);
        self.damage(after);
        self.damage_taskbar();
        self.take_guests_along(id);
        Ok(())
    }

    /// Holt ein Fenster nach vorn und gibt ihm die Tastatur.
    fn activate(&mut self, mut id: u32) {
        // Menüs und Ähnliches können beliebig tief verschachtelt sein, dran ist das Fenster darunter.
        while let Some(window) = self.find(id) {
            if window.away {
                return;
            }
            if !window.has(POPUP) {
                break;
            }
            id = window.parent;
        }
        // Wartet es auf ein Dialogfenster, kommt dieses dran.
        let dialog = |parent: u32| self.windows.iter().rev().find(|w| w.parent == parent && w.is_shown() && !w.has(POPUP));
        let id = match self.find(id) {
            Some(window) if window.has(DISABLED) => dialog(id).map_or(id, |w| w.id),
            Some(_) => id,
            None => return,
        };
        self.turn_console(id);
        let root = self.find(id).map_or(0, |w| w.parent);
        for next in [root, id] {
            self.raise(next);
            self.quiet(next);
        }
        if self.active != id {
            let old = core::mem::replace(&mut self.active, id);
            if self.process_of(old) != self.process_of(id) {
                self.seen = [0; 4];
                self.end_capture();
            }
            self.take_keys_back(old);
            self.send(old, EVENT_ACTIVE, 0, 0);
            self.send(id, EVENT_ACTIVE, 1, 0);
            // War es schon vorn, sieht es danach genauso aus und muss nicht neu gezeichnet werden.
            for area in [old, id].map(|id| self.find(id).filter(|w| !w.is_backdrop()).map(Window::area)).into_iter().flatten() {
                self.damage(area);
            }
            self.damage_taskbar();
        }
    }
    /// Ein Klick holt das Fenster nach vorn. Ist schon ein anderes desselben Programms vorn, entscheidet bei einem Klick in den Inhalt
    /// `user32` (WM_MOUSEACTIVATE): So bleibt ein Aufklappfenster offen, dessen Fenster die Tastatur behalten soll.
    fn click_window(&mut self, id: u32, part: Part) {
        let mut root = id;
        for _ in 0..self.windows.len() {
            match self.find(root) {
                Some(window) if window.has(POPUP) => root = window.parent,
                _ => break,
            }
        }
        let asks = part == Part::Client && root != self.active && !self.is_console(id) && self.find(root).is_some_and(|w| !w.has(DISABLED))
            && self.process_of(root).is_some() && self.process_of(root) == self.process_of(self.active);
        if !asks {
            self.activate(id);
        }
    }
    fn process_of(&self, id: u32) -> Option<u32> {
        self.find(id).and_then(Window::process)
    }
    /// Ein Programm möchte nach vorn. Das geht einmal beim Start und solange es schon vorn ist,
    /// sonst könnte es dem Benutzer mitten im Tippen die Tastatur wegnehmen.
    fn request(&mut self, id: u32) {
        let Some(process) = self.process_of(id) else { return };
        match self.may_come_forward(process) {
            true => self.activate(id),
            false => {
                self.put_behind(id);
                self.alert(id);
            }
        }
    }
    /// Das Fenster möchte gesehen werden. In der Leiste hüpft sein Symbol einmal, und der Strich darunter bleibt orange, bis es nach vorn kommt.
    fn alert(&mut self, id: u32) {
        let root = self.root_of(id);
        // Wer schon vorn ist, wird gesehen.
        if root == self.root_of(self.active) {
            return;
        }
        let Some(window) = self.window(root).filter(|w| w.is_program() && !w.alert) else { return };
        window.alert = true;
        self.hop_window(root);
        self.damage_taskbar();
    }
    fn quiet(&mut self, id: u32) {
        let root = self.root_of(id);
        if let Some(window) = self.window(root).filter(|w| w.alert) {
            window.alert = false;
            self.damage_taskbar();
        }
    }
    /// Das Fenster, zu dem ein Dialog oder Menü gehört. In der Leiste steht nur dieses.
    fn root_of(&self, mut id: u32) -> u32 {
        for _ in 0..self.windows.len() {
            match self.find(id) {
                Some(window) if window.parent != 0 => id = window.parent,
                _ => break,
            }
        }
        id
    }
    /// Nutzt das eine Mal, falls es noch da ist.
    fn may_come_forward(&mut self, process: u32) -> bool {
        let head = self.head_of(process);
        let known = self.known.contains(&head);
        if known && self.is_foreign(process) {
            return false;
        }
        if !known {
            if self.known.len() >= 1024 {
                self.known.pop_front();
            }
            self.known.push_back(head);
        }
        true
    }
    /// Unter diesem Programm zählt das eine Mal.
    fn head_of(&self, process: u32) -> u32 {
        self.kin.iter().rev().find(|kin| kin.0 == process).map_or(process, |kin| kin.1)
    }
    /// Ein Programm startet ein anderes. Wer selbst nicht nach vorn dürfte, kann es auch keinem anderen erlauben.
    /// Wer sein eines Mal noch hat, teilt es sich mit allem, was es startet: Viele starten erst einen Helfer und zeigen dann ihr Fenster.
    fn child(&mut self, parent: u32, child: u32) {
        if self.is_foreign(parent) {
            let head = self.head_of(parent);
            if self.kin.len() >= 1024 {
                self.kin.pop_front();
            }
            self.kin.push_back((child, head));
        }
    }
    /// Ist ein anderes Programm vorn? Wer gerade erst sein Fenster gegen ein neues tauscht und
    /// dazwischen keine Eingabe verpasst hat, darf noch einmal. Vor der Konsole sitzt die Eingabezeile.
    fn is_foreign(&self, process: u32) -> bool {
        // Liegt nur der Schreibtisch vorn, tippt niemand in einem Programm.
        self.active != 0 && !self.is_backdrop(self.active) && !self.is_in_front(process) && (self.process_of(self.active).is_some() || input::front().shell() != process)
            && self.left != Some(process)
    }
    /// Es erscheint hinter dem aktiven Fenster, in der Taskleiste ist es zu sehen.
    fn put_behind(&mut self, id: u32) {
        let front = self.find(self.active).map_or(0, |w| if w.parent != 0 { w.parent } else { w.id });
        if let (Some(at), Some(before)) = (self.at(id), self.at(front)) {
            let before = before.max(self.backdrops());
            if at > before {
                let window = self.windows.remove(at);
                self.damage(window.area());
                self.windows.insert(before, window);
            }
        }
        self.damage_taskbar();
    }
    /// Die Maus gehört wieder dem Fenster darunter.
    fn end_capture(&mut self) {
        self.drop_carried();
        let old = core::mem::take(&mut self.capture);
        self.send(old, EVENT_RELEASE, 0, 0);
    }
    fn raise(&mut self, id: u32) {
        // Ein Gast kommt nie ohne seinen Gastgeber nach vorn.
        let id = self.find(id).map_or(id, Window::outermost);
        let Some(at) = self.at(id) else { return };
        // Seine Dialoge und Gäste und was denen gehört
        let above: Vec<u32> = self.windows.iter().filter(|w| w.parent == id || self.find(w.parent).is_some_and(|p| p.is_hosted() && p.outermost() == id)).map(|w| w.id).collect();
        if self.windows[at].is_backdrop() || self.windows[at + 1..].iter().all(|w| above.contains(&w.id)) {
            return; // Davor liegen höchstens die eigenen Dialoge, also bleibt alles, wie es ist.
        }
        let window = self.windows.remove(at);
        self.damage(window.area());
        self.windows.push(window);
        // Dialoge bleiben vor ihrem Fenster.
        let mut at = 0;
        for _ in 0..self.windows.len() {
            if above.contains(&self.windows[at].id) {
                let child = self.windows.remove(at);
                self.damage(child.area());
                self.windows.push(child);
            } else {
                at += 1;
            }
        }
        self.settle_front(id);
    }
    /// Das aktive Fenster ist weg oder versteckt.
    fn activate_next(&mut self, parent: u32) {
        let shown = |id: u32| self.find(id).filter(|w| w.is_shown()).map(|w| w.id);
        let next = shown(parent).or_else(|| self.windows.iter().rev().find(|w| w.is_shown() && !w.has(POPUP)).map(|w| w.id));
        match next {
            Some(id) => self.activate(id),
            None => self.active = 0,
        }
        self.damage_taskbar();
    }
    fn hide(&mut self, id: u32, clear: u32, set: u32) {
        if clear & VISIBLE != 0 {
            self.note_recent(id);
        }
        let Some(window) = self.window(id) else { return };
        let (area, parent) = (window.area(), window.parent);
        window.style = window.style & !clear | set;
        self.end_flight(id);
        self.damage(area);
        self.damage_taskbar();
        self.let_go(id);
        self.take_guests_along(id);
        self.take_keys_back(id);
        if self.active == id {
            self.send(id, EVENT_ACTIVE, 0, 0);
            self.active = 0;
            self.left = self.process_of(id);
            self.activate_next(parent);
        }
    }
    /// Der Benutzer legt es weg. Dann soll das Programm auch wegbleiben.
    /// Programme entscheiden selbst, ob ihr Fenster zugeht. Die Konsole verschwindet, was darin läuft, läuft weiter.
    fn close(&mut self, id: u32) {
        match self.find(id) {
            Some(window) if window.owner.is_none() => self.close_console(id),
            _ => self.ask_to_close(id),
        }
    }
    fn minimize(&mut self, id: u32) {
        self.begin_flight(id, |own| own.hide(id, 0, MINIMIZED));
        self.left = None;
    }
    /// Zeigt es wieder und holt es nach vorn.
    fn restore(&mut self, id: u32) {
        let show = |own: &mut Self| if own.set_style(id, MINIMIZED, VISIBLE).is_ok() {
            own.activate(id);
        };
        if self.find(id).is_some_and(|w| w.has(VISIBLE) && w.has(MINIMIZED)) { self.begin_flight(id, show) } else { show(self) }
    }
    /// Ein Klang für den, der am PC sitzt
    fn sound(&self, event: &str) {
        crate::sound::events::play(self.session, nt::sounds::number(event));
    }
    fn maximize(&mut self, id: u32, on: bool) {
        self.glide(id, |own| own.fill(id, on));
    }
    /// Dasselbe ohne Bewegung
    fn fill(&mut self, id: u32, on: bool) {
        let work = self.find(id).map_or(self.bounds, |window| self.work_on(self.screen_of(&window.frame)));
        let Some(window) = self.window(id) else { return };
        if window.has(MAXIMIZED) == on {
            return;
        }
        let (old, style, least) = (window.frame, window.style, window.smallest);
        let (frame, style) = if on { (work, style | MAXIMIZED) } else { (window.normal, style & !MAXIMIZED) };
        // Reicht der Speicher nicht, bleibt alles, wie es ist.
        if self.reshape(id, frame, style).is_err() {
            return;
        }
        self.sound(if on { "Maximize" } else { "RestoreDown" });
        // Lag es auf einem Platz am Rand, gilt weiter die Größe von davor.
        if on && self.zone_of(&old, least).is_none() {
            if let Some(window) = self.window(id) {
                window.normal = old;
            }
        }
    }

    /// Zeigt alles in einer anderen Größe. Reicht der Speicher nicht, bleibt alles, wie es ist.
    fn rescale(&mut self, scale: Scale) -> Result<(), Status> {
        self.rearrange(scale, &self.sizes())?;
        self.fit_screens();
        Ok(())
    }
    /// Dasselbe mit anderen Bildschirmen. Der erste steht schon in `screen`.
    fn rearrange(&mut self, scale: Scale, sizes: &screens::Sizes) -> Result<(), Status> {
        self.turn_to(0);
        let (real, old_bounds, before) = (real_size(&self.screen), self.bounds, self.areas());
        let old: Vec<Scale> = (0..self.count_screens()).map(|at| self.scale_on(at)).collect();
        let scales = screens::scales(scale, sizes, &self.percents);
        let empty = |size: (i32, i32)| Surface::for_screen(size.0, size.1).ok_or(Status::NO_MEMORY);
        let mut others = screens::layout(&scales, sizes, &self.places, |_, size| empty(size))?;
        let now = self.image.bounds();
        let image = if (now.width(), now.height()) == real { None } else { Some(empty(real)?) };
        self.bounds = Rect::new(0, 0, scale.covering(real.0), scale.covering(real.1));
        // Fläche des Schreibtischs, siehe `strip_on`
        let whole = others.iter().fold(real, |all, other| (all.0 + other.size.0, all.1.max(other.size.1)));
        self.passage = None;
        self.forget_shows();
        // Wo jeder alte Bildschirm jetzt liegt und wie viel Platz dort ist. Fehlt er, kommt alles auf den ersten.
        let first = (self.bounds, self.work_area());
        let after: Vec<_> = core::iter::once(first)
            .chain(self.others.iter().map(|old| others.iter().find(|other| other.output == old.output).map_or(first, |other| (other.area, self.work_in(other.area))))).collect();
        let home = |frame: &Rect| if before.len() == 1 { 0 } else { screens::home(&before, frame) };
        // Kein Fenster darf größer sein als der Platz dafür, sonst käme man an den Rand nicht mehr heran.
        let place = |frame: &Rect, resizable: bool| {
            let at = home(frame);
            let (area, work) = after[at];
            let frame = frame.moved(area.left - before[at].left, area.top - before[at].top);
            let most = |now: i32, room: i32, least: i32| if resizable { now.min(room.max(least)) } else { now };
            let (width, height) = (most(frame.width(), work.width(), MIN_SIZE.0), most(frame.height(), work.height(), MIN_SIZE.1));
            Rect::sized(frame.left.min(work.right - width).max(frame.left.min(work.left)), frame.top.min(work.bottom - height).max(frame.top.min(work.top)), width, height)
        };
        let all = others.iter().fold(self.bounds, |all, other| all.join(&other.area));
        let areas: Vec<Rect> = core::iter::once(self.bounds).chain(others.iter().map(|other| other.area)).collect();
        let scale_for = |frame: &Rect| screens::home(&areas, frame).checked_sub(1).map_or(scale, |at| others[at].view.scale);
        let ready: Result<Vec<_>, Status> = self.windows.iter().map(|window| {
            if window.is_backdrop() {
                // Was darauf liegt, ordnet das Programm neu an.
                return Ok((all, all, Surface::default(), Some(backdrop::Sheet::new(whole)?), scale));
            }
            let resizable = window.has(RESIZABLE);
            let frame = if window.has(MAXIMIZED) { after[home(&window.frame)].1 } else { place(&window.frame, resizable) };
            // Auch eines ohne Fläche braucht ein Bild, sobald es vergrößert wieder eine bekommt.
            let visible = window.style & !VISIBLE | if window.is_shown() || !window.image.bounds().is_empty() { VISIBLE } else { 0 };
            let scale = scale_for(&frame);
            let mut image = self.new_image(None, window.id, &frame, visible, scale)?;
            // Bis das Programm neu zeichnet, bleibt der alte Inhalt stehen.
            paint::stretch(&window.image, &mut image);
            Ok((frame, place(&window.normal, resizable), image, None, scale))
        }).collect();
        let ready = match ready {
            Ok(ready) => ready,
            Err(status) => {
                self.bounds = old_bounds;
                return Err(status);
            }
        };
        self.end_drag();
        self.end_capture();
        self.start.hide();
        (self.popup, self.motions) = (None, Default::default());
        for (at, (frame, normal, image, sheet, scale)) in ready.into_iter().enumerate() {
            let window = &mut self.windows[at];
            let (id, before) = (window.id, window.client());
            (window.frame, window.normal, window.image, window.sheet, window.scale) = (frame, normal, image, sheet, scale);
            let after = window.client();
            self.send(id, EVENT_SCALE, scale.percent() as u64, 0);
            if (before.left, before.top) != (after.left, after.top) {
                self.send(id, EVENT_MOVE, after.left as u32 as u64, after.top as u32 as u64);
            }
            if (before.width(), before.height()) != (after.width(), after.height()) {
                self.send(id, EVENT_SIZE, after.width() as u32 as u64, after.height() as u32 as u64);
            }
        }
        let screens::View { image, scale, corner } = screens::View::new(image.unwrap_or_else(|| core::mem::take(&mut self.image)), scale, (0, 0));
        (self.image, self.scale, self.corner) = (image, scale, corner);
        self.cache = TextCache::new(); // Zeichen in der alten Größe braucht niemand mehr.
        let from = self.screen_at(self.pointer).unwrap_or(0);
        let area = after[from].0;
        let new = scale_for(&area);
        let place = |at: i32, start: i32, low: i32, high: i32| (low + new.from(old[from].to(at - start))).clamp(low, high - 1);
        self.pointer = (place(self.pointer.0, before[from].left, area.left, area.right), place(self.pointer.1, before[from].top, area.top, area.bottom));
        // Hintergründe in der richtigen Größe bleiben.
        for other in &mut others {
            if let Some(old) = self.others.iter_mut().find(|old| (old.output, old.size) == (other.output, other.size)) {
                (other.wallpaper, other.evening, other.scene) = (old.wallpaper.take(), old.evening.take(), old.scene);
            }
        }
        self.others = others;
        for at in 0..self.windows.len() {
            self.take_guests_along(self.windows[at].id);
        }
        self.dock.here = 0;
        self.end_flights();
        self.panes.clear();
        self.fit_console();
        self.dirty.clear();
        self.dirty.push(self.all());
        self.look();
        Ok(())
    }

    fn recolor(&mut self, tint: Option<grafik::Color>) {
        if self.tint == tint {
            return;
        }
        self.tint = tint;
        self.recolored();
    }
    /// Alles zeichnet sich in den neuen Farben.
    fn recolored(&mut self) {
        for at in 0..self.windows.len() {
            self.send(self.windows[at].id, EVENT_TINT, 0, 0);
        }
        (0..self.motions.len()).for_each(|which| self.renew_motion(which));
        self.dirty.clear();
        self.dirty.push(self.all());
    }

    /// Linke oder rechte Hälfte der Arbeitsfläche
    #[cfg(feature = "selftest")]
    fn half(&self, right: bool) -> Rect {
        self.half_on(0, right)
    }
    #[cfg(feature = "selftest")]
    fn half_on(&self, screen: usize, right: bool) -> Rect {
        Zone::Half(right).on(&self.work_on(screen))
    }
    /// Windows-Taste mit einem Pfeil: links, rechts oder ganz groß, nach unten wieder zurück
    fn arrange(&mut self, act: Act) {
        let id = self.active;
        let Some(window) = self.find(id).filter(|w| w.is_shown() && !w.has(POPUP | DISABLED) && !w.is_backdrop()) else { return };
        let (frame, normal) = (window.frame, window.normal);
        let screen = self.screen_of(&frame);
        let (maximized, zone) = (window.has(MAXIMIZED), self.zone_of(&frame, window.smallest));
        let can = |flag| window.has(flag);
        // Von der Hälfte geht es ins Viertel und zurück.
        let next = match (act, zone.filter(|_| !maximized)) {
            (Act::Up, Some(Zone::Half(right))) => Some(Zone::Quarter(right, false)),
            (Act::Down, Some(Zone::Half(right))) => Some(Zone::Quarter(right, true)),
            (Act::Up, Some(Zone::Quarter(right, true))) | (Act::Down, Some(Zone::Quarter(right, false))) => Some(Zone::Half(right)),
            (Act::Left | Act::Right, Some(Zone::Quarter(right, low))) if right != (act == Act::Right) => Some(Zone::Quarter(!right, low)),
            (Act::Left | Act::Right, _) => Some(Zone::Half(act == Act::Right)),
            _ => None,
        };
        if let Some(next) = next.filter(|_| can(RESIZABLE)) {
            return self.settle(id, screen, next);
        }
        match act {
            Act::ScreenLeft | Act::ScreenRight => self.carry_over(id, act == Act::ScreenRight),
            Act::Up if can(MAXIMIZABLE) => self.maximize(id, true),
            Act::Down if maximized => self.maximize(id, false),
            Act::Down if zone.is_some() && normal != frame => drop(self.glide(id, |own| own.set_frame(id, normal))),
            Act::Down if can(MINIMIZABLE) => self.minimize(id),
            _ => {}
        }
    }

    /// Vergisst alles, was auf dieses Fenster zeigt.
    fn let_go(&mut self, id: u32) {
        self.listener = self.listener.filter(|one| one.0 != id);
        if self.capture == id {
            self.end_capture();
        }
        if self.hover == id {
            self.hover = 0;
        }
        if let Some(Drag::Press(w, _) | Drag::Move(w, ..) | Drag::Resize(w, ..)) = self.drag {
            if w == id {
                self.end_drag();
            }
        }
    }
    fn end_drag(&mut self) -> Option<Drag> {
        // Knöpfe leuchten nun wieder auf, und der Zeiger kann eine andere Form haben.
        self.damage(grafik::pointer_area(self.pointer));
        if let Hit::Window(id, _) = self.under {
            self.damage_title(id);
        }
        self.settle_tab();
        self.drag.take()
    }
    fn damage_title(&mut self, id: u32) {
        if let Some((frame, style)) = self.find(id).map(|w| (w.frame, w.style)) {
            self.damage(Rect { bottom: frame.top + borders(style)[1].max(TITLE_BAR), ..frame });
        }
    }
    fn remove(&mut self, id: u32) -> Option<Window> {
        self.hide(id, VISIBLE, 0);
        self.end_flight(id);
        self.hotkeys.retain(|one| !one.is_for(id));
        self.forget_tray(id);
        self.free_guests(id);
        self.windows.iter_mut().filter(|w| w.inner == id).for_each(|w| w.inner = 0);
        let window = self.windows.remove(self.at(id)?);
        self.windows.iter_mut().filter(|w| w.parent == id).for_each(|w| w.parent = 0);
        if let Some(owner) = &window.owner {
            owner.queue.forget(id);
            owner.queue.drop_letters(id);
        }
        Some(window)
    }

    fn hit(&self, x: i32, y: i32) -> Hit {
        if let Some(hit) = self.hit_popup(x, y) {
            return hit;
        }
        if let Some(hit) = self.hit_start(x, y) {
            return hit;
        }
        if let Some(hit) = self.hit_notice(x, y) {
            return hit;
        }
        if let Some(hit) = self.hit_bar(x, y) {
            return hit;
        }
        if let Some(hit) = self.hit_pill(x, y) {
            return hit;
        }
        if let Some(hit) = self.hit_plans(x, y) {
            return hit;
        }
        if let Some(hit) = self.hit_care(x, y) {
            return hit;
        }
        for window in self.windows.iter().rev().filter(|w| w.is_shown() && !w.lets_through()) {
            let edges = window.has(RESIZABLE) && window.has(CAPTION) && !window.has(MAXIMIZED | PLAIN);
            let frame = window.frame;
            if !frame.grown(if edges { EDGE } else { 0 }).contains(x, y) || window.is_open_at(x, y) {
                continue;
            }
            if self.is_veiled(window.outermost()) {
                return Hit::Care(care::Spot::Body);
            }
            if edges {
                let near = |distance: i32| distance < EDGE;
                // An den Ecken reicht es weiter, die trifft man sonst schlecht.
                let corner = |distance: i32| distance < 3 * EDGE;
                let from = [x - frame.left, frame.right - 1 - x, y - frame.top, frame.bottom - 1 - y];
                if from.iter().any(|&d| near(d)) {
                    let bits = from.iter().enumerate().filter(|&(_, &d)| corner(d)).map(|(i, _)| 1u8 << i).sum();
                    return Hit::Window(window.id, Part::Edge(bits));
                }
            }
            if let Some((button, _)) = window.buttons().find(|(_, area)| area.contains(x, y)) {
                return Hit::Window(window.id, Part::Button(button));
            }
            if let Some(strip) = self.hit_strip(window, x, y) {
                return Hit::Window(window.id, Part::Strip(strip));
            }
            let part = if window.client().contains(x, y) { Part::Client } else { Part::Title };
            return Hit::Window(window.id, part);
        }
        Hit::Nothing
    }

    /// Dort steht der Zeiger nach dieser Bewegung.
    fn pointed(&self, motion: Motion) -> (i32, i32) {
        let screen = self.bounds();
        self.keep_on(match motion {
            Motion::By(x, y) => (self.pointer.0 + x, self.pointer.1 + y),
            // Solche Geräte meinen wie bei Windows den Hauptbildschirm.
            Motion::To(x, y) => ((x * screen.right / 65535).min(screen.right - 1), (y * screen.bottom / 65535).min(screen.bottom - 1)),
        })
    }
    fn mouse(&mut self, event: mouse::Event) {
        let screen = self.bounds();
        if screen.is_empty() {
            return;
        }
        let new = self.pointed(event.motion);
        let moved = new != self.pointer;
        if moved {
            self.damage_place(grafik::pointer_area(self.pointer));
            self.damage_carried();
            self.pointer = new;
            self.damage_place(grafik::pointer_area(new));
            self.damage_carried();
            self.aid_moved();
        }
        if self.lock.is_some() {
            return self.lock_mouse(event.buttons);
        }
        if self.ask.is_some() {
            return self.ask_mouse(event.buttons);
        }
        if moved {
            self.follow();
            self.drag_search();
            self.drag_run();
            self.drag_loud();
            self.drag_voice();
            self.drag_tile();
        }
        let hit = self.hit(new.0, new.1);
        self.set_under(hit);
        // Ein ruhender Zeiger nimmt der Tastatur nicht weg, was sie gewählt hat.
        match hit {
            Hit::Menu(Some(at)) if moved && self.popup.is_none() && !self.start.query.is_dragging() => self.point_start(at),
            Hit::Popup(_) if moved => self.move_popup(),
            _ => {}
        }
        if moved && self.drag.is_none() {
            self.deliver(WM_MOUSEMOVE, 0);
        }
        for (bit, down, up) in [(1, WM_LBUTTONDOWN, WM_LBUTTONUP), (2, WM_RBUTTONDOWN, WM_RBUTTONUP),
            (4, WM_MBUTTONDOWN, WM_MBUTTONUP)] {
            if (event.buttons ^ self.buttons) & bit == 0 {
                continue;
            }
            self.buttons ^= bit;
            if self.buttons & bit != 0 {
                self.aid_pressed(bit);
            }
            if self.buttons & bit != 0 { self.press(bit, down) } else { self.release(bit, up) }
        }
        if event.wheel != 0 {
            match self.under {
                Hit::Menu(_) => self.scroll_start(-event.wheel),
                Hit::Popup(_) => self.scroll_popup(-event.wheel),
                Hit::Window(id, Part::Strip(_)) => self.with_console(id, |own| own.scroll_tabs(-event.wheel)),
                // Strg
                Hit::Window(id, Part::Client) if self.is_console(id) && self.keys[0] >> 0x11 & 1 != 0 => self.zoom_console(event.wheel),
                _ => {
                    self.scroll_caret();
                    self.deliver(WM_MOUSEWHEEL, event.wheel * 120);
                }
            }
        }
    }

    fn set_under(&mut self, hit: Hit) {
        // Dieselbe Stelle gibt es in der Leiste jedes Bildschirms.
        let screen = self.screen_at(self.pointer).unwrap_or(0);
        let moved = core::mem::replace(&mut self.dock.over, screen) != screen && matches!(hit, Hit::Taskbar(_) | Hit::Start | Hit::Search | Hit::Clock | Hit::Status | Hit::Agents | Hit::Tray(_) | Hit::Dock(_));
        if hit == self.under && !moved {
            return;
        }
        let old = core::mem::replace(&mut self.under, hit);
        self.tray.used = false;
        for hit in [old, hit] {
            match hit {
                Hit::Taskbar(_) | Hit::Start | Hit::Search | Hit::Clock | Hit::Status | Hit::Agents | Hit::Tray(_) | Hit::Dock(_) => self.damage_taskbar(),
                Hit::Window(id, Part::Button(_) | Part::Strip(_)) => self.damage_title(id),
                Hit::Notice(_) => self.damage_notice(),
                Hit::Pill(..) => self.damage_pills(),
                Hit::Care(spot) => self.care_touched(spot),
                _ => {}
            }
        }
        self.plans_touched();
        // Der Zeiger sieht über Kanten anders aus.
        self.damage(grafik::pointer_area(self.pointer));
    }

    /// Meldung an das Fenster, dem die Maus gerade gehört.
    fn deliver(&mut self, message: u32, wheel: i32) {
        let target = match (self.capture, self.under) {
            (0, Hit::Window(id, Part::Client)) => id,
            (id, _) => id,
        };
        if self.hover != target {
            let old = core::mem::replace(&mut self.hover, target);
            self.send(old, EVENT_LEAVE, 0, 0);
        }
        let Some(window) = self.find(target).filter(|w| !w.has(DISABLED) && !self.find(w.outermost()).is_some_and(|host| host.has(DISABLED))) else { return };
        let pressed = |key: u8| self.keys[usize::from(key) / 64] >> (key % 64) & 1 != 0;
        let mut state = u32::from(self.buttons & 3) | u32::from(self.buttons & 4) << 2;
        state |= u32::from(pressed(0x10)) << 2 | u32::from(pressed(0x11)) << 3;
        let first = state | (wheel as u32) << 16;
        let place = u64::from(self.pointer.0 as u32) | u64::from(self.pointer.1 as u32) << 32;
        if let Some((owner, mut entry)) = window.event(message, first.into(), 0) {
            entry[5] = place;
            let _ = owner.queue.add(entry);
        }
    }

    /// Der Benutzer hat gerade etwas mit diesem Fenster gemacht.
    fn touch(&self, id: u32) {
        if let Some(owner) = self.find(id).and_then(|window| window.owner.as_ref()) {
            owner.program.sight.touch();
        }
    }
    fn press(&mut self, bit: u8, message: u32) {
        if self.snap.grabbed.is_some() {
            return;
        }
        self.dropped = None;
        if let Hit::Window(id, _) = self.under {
            self.touch(id);
        }
        if !matches!(self.under, Hit::Plan(_)) {
            self.close_plans();
        }
        if matches!(self.under, Hit::Popup(_)) {
            if bit == 1 {
                self.drag = Some(Drag::Ignore);
            }
            return self.press_popup(bit);
        }
        let (calendar, control, over) = (self.has_calendar(), self.control().is_some(), self.popup_over_start());
        self.close_popup();
        // Ein Klick neben ein Menü im Startmenü schließt erst einmal nur dieses.
        if over && bit == 1 && matches!(self.under, Hit::Menu(_)) {
            self.drag = Some(Drag::Ignore);
            return;
        }
        if !matches!(self.under, Hit::Start | Hit::Search | Hit::Menu(_)) {
            self.close_start();
        }
        let hit = self.under;
        self.left = None;
        if self.capture != 0 && self.buttons == bit {
            // Ein neuer Klick woandershin geht dorthin, egal wer die Maus festhält.
            let inside = matches!(hit, Hit::Window(id, Part::Client) if self.process_of(id) == self.process_of(self.capture));
            if !inside {
                self.end_capture();
            }
        }
        if self.grab(bit) {
            return;
        }
        if bit != 1 || self.capture != 0 {
            self.right = (self.capture == 0).then_some(hit);
            if let Hit::Window(id, part) = hit {
                if self.capture == 0 {
                    self.click_window(id, part);
                }
            }
            return self.deliver(message, 0);
        }
        self.drag = Some(Drag::Ignore);
        match hit {
            Hit::Nothing | Hit::Bar | Hit::Popup(_) => {}
            Hit::Menu(None) => self.press_search(),
            // Ein zweiter Klick schließt ihn, das ist oben schon passiert.
            Hit::Clock if calendar => {}
            Hit::Status | Hit::Agents | Hit::Tray(0) if control => {}
            Hit::Clock => self.toggle_calendar(),
            Hit::Status => self.toggle_control(false),
            Hit::Agents => self.show_agents(),
            Hit::Tray(key) => self.press_tray(key, false),
            Hit::Search => self.toggle_spot(),
            Hit::Start => {
                self.press_start();
                self.start.ring.hold();
            }
            Hit::Notice(part) => self.press_notice(part),
            Hit::Pill(entry, part) => self.press_pill(entry, part),
            Hit::Care(spot) => self.press_care(spot),
            Hit::Plan(field) => self.press_plan(field),
            Hit::Menu(Some(at)) => self.choose(at),
            Hit::Dock(_) | Hit::Taskbar(_) => self.press_program(hit),
            Hit::Window(id, part) => {
                self.click_window(id, part);
                let Some(window) = self.find(id) else { return };
                if window.has(DISABLED) {
                    return;
                }
                let (frame, maximizable, maximized) = (window.frame, window.has(MAXIMIZABLE), window.has(MAXIMIZED));
                match part {
                    Part::Client if id == self.console.window => self.press_console(),
                    Part::Client => {
                        self.drag = None;
                        self.deliver(message, 0);
                    }
                    Part::Button(button) => {
                        self.drag = Some(Drag::Press(id, button));
                        self.damage_title(id);
                    }
                    Part::Strip(strip) => self.press_strip(strip),
                    Part::Edge(edges) => {
                        self.drag = Some(Drag::Resize(id, edges, self.pointer, frame));
                        self.remember_place(id);
                        self.send(id, EVENT_LEAST, 0, 0);
                    }
                    Part::Title => {
                        let now = time::now();
                        // Wie bei Windows zählt nur ein zweiter Klick an fast derselben Stelle.
                        let (then, last, at) = self.click;
                        let near = (self.pointer.0 - at.0).abs() <= 2 && (self.pointer.1 - at.1).abs() <= 2;
                        let double = last == id && near && now - then < DOUBLE_CLICK;
                        self.click = (now, if double { 0 } else { id }, self.pointer);
                        if double && maximizable {
                            self.maximize(id, !maximized);
                        } else {
                            self.begin_snap(id);
                            self.drag = Some(Drag::Move(id, self.pointer.0 - frame.left, self.pointer.1 - frame.top));
                        }
                    }
                }
            }
        }
    }

    fn release(&mut self, bit: u8, message: u32) {
        if let Some(grabbed) = self.snap.grabbed {
            if grabbed == bit {
                self.let_grabbed_go();
            }
            return;
        }
        if bit == 1 {
            self.drop_carried();
            self.start.ring.release(time::now());
            self.start.query.release();
            self.release_run();
        }
        if self.release_popup() {
            self.end_drag();
            return;
        }
        // Mittelklick schließt einen Tab.
        if let (4, Some(Hit::Window(id, Part::Strip(Strip::Tab(at) | Strip::Close(at))))) = (bit, self.right.take_if(|hit| bit == 4 && *hit == self.under)) {
            return self.with_console(id, |own| own.close_tab(at));
        }
        // Wie bei Windows öffnet erst das Loslassen das Menü.
        if bit == 2 && self.right.take().is_some_and(|hit| hit == self.under) && matches!(self.under, Hit::Nothing | Hit::Bar | Hit::Start | Hit::Clock | Hit::Taskbar(_) | Hit::Tray(_) | Hit::Dock(_) | Hit::Menu(Some(_))) {
            return self.context_menu(self.under);
        }
        if bit != 1 || self.drag.is_none() {
            if bit == 1 {
                self.note_drop();
            }
            return self.deliver(message, 0);
        }
        if matches!(self.drag, Some(Drag::Strip(..))) && self.drop_tab() {
            self.end_drag();
            return;
        }
        if matches!(self.drag, Some(Drag::Pin)) {
            self.release_pin();
            self.end_drag();
            return;
        }
        let done = self.end_drag();
        if let Some(Drag::Strip(strip, ..)) = done {
            return self.release_strip(strip);
        }
        if let Some(Drag::Move(id, ..)) = done {
            self.release_snap(id);
        }
        if let Some(Drag::Press(id, button)) = done {
            self.damage_title(id);
            if self.under == Hit::Window(id, Part::Button(button)) {
                match button {
                    Button::Close => self.close(id),
                    Button::Minimize => self.minimize(id),
                    Button::Maximize => {
                        let on = self.find(id).is_some_and(|w| !w.has(MAXIMIZED));
                        self.maximize(id, on);
                    }
                }
            }
        }
    }

    /// Verschiebt oder vergrößert mit der Maus.
    fn follow(&mut self) {
        let (x, y) = self.pointer;
        // Nach oben und unten zählt der Bildschirm unter dem Zeiger, zur Seite geht es über alle.
        let mut work = self.work_on(self.screen_at(self.pointer).unwrap_or(0));
        for at in 0..=self.others.len() {
            let next = self.work_on(at);
            (work.left, work.right) = (work.left.min(next.left), work.right.max(next.right));
        }
        match self.drag {
            Some(Drag::Move(id, dx, dy)) => {
                let Some((dx, dy)) = self.loosen(id, (dx, dy)) else { return };
                self.drag = Some(Drag::Move(id, dx, dy));
                // Die Titelleiste bleibt immer erreichbar.
                let Some(frame) = self.find(id).map(|w| w.frame) else { return };
                let left = (x - dx).clamp(work.left + 60 - frame.width(), (work.right - 60).max(work.left + 60 - frame.width()));
                let top = (y - dy).clamp(work.top, (work.bottom - TITLE_BAR).max(work.top));
                let _ = self.set_frame(id, Rect::sized(left, top, frame.width(), frame.height()));
                self.click.1 = 0;
                self.show_snap(id);
            }
            Some(Drag::Resize(id, edges, from, start)) => {
                let (dx, dy) = (x - from.0, y - from.1);
                let least = self.find(id).map_or(MIN_SIZE, Window::least);
                let mut frame = start;
                if edges & 1 != 0 {
                    frame.left = (start.left + dx).min(start.right - least.0);
                }
                if edges & 2 != 0 {
                    frame.right = (start.right + dx).max(start.left + least.0);
                }
                if edges & 4 != 0 {
                    frame.top = (start.top + dy).clamp(work.top.min(start.top), (start.bottom - least.1).max(work.top.min(start.top)));
                }
                if edges & 8 != 0 {
                    frame.bottom = (start.bottom + dy).max(start.top + least.1);
                }
                let _ = self.set_frame(id, frame);
            }
            Some(Drag::Strip(strip, from, moves)) => self.drag_strip(strip, from, moves),
            Some(Drag::Mark) => self.drag_console(),
            Some(Drag::Pin) => self.drag_pin(),
            _ => {}
        }
    }

    fn key(&mut self, key: Key, keyboard: &Keyboard) {
        self.renew_layout();
        if !((self.windows_key.is_some() || self.as_control || matches!(key.code, 0x5b | 0x5c)) && shortcuts::template().is_mac() && self.command_key(&key, keyboard)) {
            self.plain_key(key, keyboard);
        }
    }
    /// Diese Taste geht niemanden sonst etwas an, auch ihr Loslassen nicht. Danach gilt sie nicht mehr als gedrückt.
    fn keep_key(&mut self, word: usize, bit: u64) {
        self.held[word] |= bit;
        self.keys[word] &= !bit;
        self.seen[word] &= !bit;
    }
    fn plain_key(&mut self, key: Key, keyboard: &Keyboard) {
        let (word, bit) = (usize::from(key.code) / 64, 1u64 << (key.code % 64));
        if self.has_sound() && matches!(key.code, 0xad..=0xaf) {
            // Die Tasten für die Lautstärke gehen immer, auch gesperrt und in jedem Programm.
            return self.loud_key(&key);
        }
        if self.lock.is_some() {
            let again = self.held[word] & bit != 0;
            if key.down { self.held[word] |= bit } else { self.held[word] &= !bit }
            // Das Layout lässt sich auch hier wechseln, sonst nichts.
            if self.shortcut_of(&key, keyboard) == Some(Act::Layout) {
                if key.down && !again {
                    layouts::next();
                    self.renew_layout();
                }
                return;
            }
            return self.lock_key(key, keyboard);
        }
        if self.ask.is_some() {
            return self.ask_key(key, keyboard);
        }
        if self.held[word] & bit != 0 {
            if !key.down {
                self.held[word] &= !bit;
            }
            return;
        }
        let repeated = self.keys[word] & bit != 0;
        let begun = self.seen[word] & bit != 0;
        self.aid_key(&key, repeated);
        if key.down {
            self.left = None;
            self.keys[word] |= bit;
            // Was ins Menü getippt wird, geht das Programm dahinter nichts an.
            self.seen[word] |= if repeated || self.start.open || self.popup.is_some() || self.windows_key.is_some() { 0 } else { bit };
        } else {
            self.keys[word] &= !bit;
            self.seen[word] &= !bit;
        }
        if key.down && !repeated && key.code == 0x1b && self.drop_back() {
            return self.keep_key(word, bit);
        }
        if key.down && self.has_plans() && !matches!(key.code, 0x10..=0x12 | 0x5b | 0x5c | 0xa0..=0xa5) && self.shortcut_of(&key, keyboard) != Some(Act::Plans) {
            self.close_plans();
            if key.code == 0x1b {
                return self.keep_key(word, bit);
            }
        }
        if self.shortcut_key(&key, keyboard, repeated) {
            return;
        }
        // Die Windows-Taste
        if matches!(key.code, 0x5b | 0x5c) {
            if !key.down {
                // Allein gedrückt öffnet sie das Menü, sonst gehörte sie zu einer anderen Taste.
                if self.windows_key.take() == Some(true) {
                    self.press_start();
                }
            } else if !repeated {
                self.windows_key = Some(true);
            }
            return;
        }
        if self.windows_key.is_some() {
            if key.down {
                self.windows_key = Some(false);
                return self.close_popup();
            }
            if !begun {
                return;
            }
        }
        if self.popup.is_some() {
            if keyboard.alt {
                self.close_popup();
            } else if key.down {
                // Eine gehaltene Taste schaltet dort nicht ständig um.
                if repeated && (self.control().is_some() && matches!(key.code, 0x08 | 0x0d | 0x1b | 0x20) || self.has_run() && matches!(key.code, 0x0d | 0x1b)) {
                    return;
                }
                return self.popup_key(&key, keyboard);
            } else if !begun {
                return;
            }
        }
        if self.start.open {
            if !keyboard.alt {
                if key.down {
                    return self.menu_key(&key, keyboard, repeated);
                }
                // Was vorher im Programm gedrückt wurde, muss es dort auch loslassen.
                if !begun {
                    return;
                }
            } else {
                self.close_start();
            }
        }
        // Was das Programm schon als gedrückt kennt, muss es auch wieder loslassen.
        if (key.down || !begun) && self.care_key(&key, repeated) {
            return;
        }
        let Some(window) = self.listener_of_keys() else { return };
        if window.owner.is_none() {
            if self.tab_key(&key, keyboard, repeated) {
                return;
            }
            if self.mark_key(&key, keyboard) {
                return;
            }
            return keys::press(&key, keyboard, self.console.front().is_some_and(|terminal| terminal.wants_other_keys()));
        }
        let control = keyboard.control || keyboard.alt_gr;
        let alt = keyboard.alt && !control;
        let message = match (alt || matches!(key.code, 0x12 | 0x79) && !control, key.down) {
            (false, true) => WM_KEYDOWN,
            (false, false) => WM_KEYUP,
            (true, true) => WM_SYSKEYDOWN,
            (true, false) => WM_SYSKEYUP,
        };
        let details = 1 | u32::from(key.scan) << 16 | u32::from(key.extended) << 24 | u32::from(alt) << 29
            | u32::from(repeated) << 30 | u32::from(!key.down) << 31;
        if let Some((owner, mut entry)) = window.event(message, key.code.into(), details.into()) {
            owner.program.sight.touch();
            // Eine Tottaste steht als verbindendes Zeichen darin, `user32` macht daraus `WM_DEADCHAR`.
            let c = match key.c.or(key.dead) {
                Some('\n') => 13,
                c => c.map_or(0, u32::from),
            };
            entry[1] |= u64::from(c) << 32;
            entry[5] = u64::from(self.pointer.0 as u32) | u64::from(self.pointer.1 as u32) << 32;
            let _ = owner.queue.add(entry);
        }
    }
}

/// Fenster eines Programms anlegen. `frame` ist Lage und Größe mit Rahmen.
pub fn create(owner: Owner, parent: u32, title: String, frame: [i32; 4], style: u32, name: u64) -> Result<u32, Status> {
    let [x, y, width, height] = frame;
    if style & !ALL_STYLES != 0 || style & POPUP != 0 && (parent == 0 || style & (CAPTION | VISIBLE) != 0)
        || style & (BARE | CAPTION) == BARE {
        return Err(Status::INVALID_PARAMETER);
    }
    with(|desktop| {
        let work = desktop.work_area();
        // Ohne Wunsch versetzt zum vorigen Fenster
        let step = (desktop.windows.len() as i32 % 8) * 32;
        let automatic = |value: i32, normal: i32| if value == AUTOMATIC { normal } else { value };
        let width = automatic(width, work.width() * 5 / 8);
        let height = automatic(height, work.height() * 5 / 8);
        // Ein großes Fenster rückt dabei so weit zurück, dass seine Knöpfe erreichbar bleiben.
        let start = |from: i32, end: i32, size: i32, offset: i32| (from + offset + step).min(end - size).max(from);
        let frame = place(automatic(x, start(work.left, work.right, width.clamp(0, MAX_SIZE), 60)), automatic(y, start(work.top, work.bottom, height.clamp(0, MAX_SIZE), 40)), width, height);
        if parent != 0 && desktop.find(parent).and_then(|w| w.owner.as_ref()).map(|o| o.process) != Some(owner.process) {
            return Err(Status::INVALID_HANDLE);
        }
        let id = desktop.add(Some(owner), parent, title, frame, style & !(VISIBLE | MAXIMIZED | MINIMIZED))?;
        if let Some(window) = desktop.window(id) {
            window.name = name;
        }
        if style & MAXIMIZED != 0 {
            desktop.maximize(id, true);
        }
        if style & MINIMIZED != 0 {
            desktop.set_style(id, 0, MINIMIZED)?;
        }
        if style & VISIBLE != 0 {
            if let Err(status) = desktop.set_style(id, 0, VISIBLE) {
                desktop.remove(id);
                return Err(status);
            }
            if style & MINIMIZED == 0 {
                desktop.request(id);
            }
        }
        Ok(id)
    }).unwrap_or(Err(Status::NOT_SUPPORTED))
}
/// Begrenzt auf vernünftige Werte, damit nirgends etwas überläuft.
fn place(x: i32, y: i32, width: i32, height: i32) -> Rect {
    Rect::sized(x.clamp(-32000, 32000), y.clamp(-32000, 32000), width.clamp(0, MAX_SIZE), height.clamp(0, MAX_SIZE))
}

/// Führt `work` mit einem Fenster des Prozesses aus.
fn with_own<T>(process: u32, id: u32, work: impl FnOnce(&mut Desktop) -> Result<T, Status>) -> Result<T, Status> {
    with(|desktop| {
        let owner = desktop.find(id).and_then(|w| w.owner.as_ref()).ok_or(Status::INVALID_HANDLE)?;
        if owner.process != process {
            return Err(Status::ACCESS_DENIED);
        }
        work(desktop)
    }).unwrap_or(Err(Status::INVALID_HANDLE))
}

/// `file`: Pfad des neuen, wenn es Fenster haben kann, und ob es jemand startet, der öffnet, was der Benutzer anklickt
pub fn child_started(parent: u32, child: u32, file: Option<(&str, bool)>) {
    with(|desktop| {
        desktop.child(parent, child);
        desktop.launch_child(parent, child, file.filter(|file| file.1 || desktop.is_opening(parent)).map(|file| file.0));
    });
}

/// Nur der Thread, der es angelegt hat, darf ein Fenster zerstören.
pub fn destroy(thread: u32, process: u32, id: u32) -> Result<(), Status> {
    let window = with_own(process, id, |desktop| {
        if desktop.find(id).and_then(|w| w.owner.as_ref()).is_none_or(|o| o.thread != thread) {
            return Err(Status::ACCESS_DENIED);
        }
        Ok(desktop.remove(id))
    })?;
    drop(window);
    Ok(())
}
/// Ein Thread ist zu Ende, seine Fenster verschwinden.
pub fn thread_gone(thread: u32) {
    energy::thread_gone(thread);
    hotkeys::thread_gone(thread);
    let of = |window: &&Window| window.owner.as_ref().is_some_and(|o| o.thread == thread);
    let next = || DESKTOP.lock().as_ref().and_then(|d| d.windows.iter().find(of).map(|w| w.id));
    while let Some(id) = next() {
        with(|desktop| desktop.remove(id));
    }
}

/// Eine Nachricht ohne Fenster, direkt an einen Thread
pub fn post_thread(queue: &Queue, message: u64, first: u64, second: u64) -> Result<(), Status> {
    queue.add([0, message, first, second, time::now() / MILLISECOND, 0])
}

pub fn set_position(process: u32, id: u32, frame: [i32; 4], flags: u32) -> Result<(), Status> {
    with_own(process, id, |desktop| {
        let window = desktop.find(id).ok_or(Status::INVALID_HANDLE)?;
        // Der Schreibtisch liegt immer hinten und überall.
        if window.is_backdrop() && flags & !(SET_SHOWN | SET_HIDDEN | SET_ACTIVE | SET_ENABLED | SET_DISABLED) != 0 {
            return Err(Status::ACCESS_DENIED);
        }
        let old = window.frame;
        let (x, y) = if flags & SET_PLACE != 0 { (frame[0], frame[1]) } else { (old.left, old.top) };
        let (width, height) = match flags & SET_SIZE {
            0 => (old.width(), old.height()),
            _ => (frame[2], frame[3]),
        };
        if flags & (SET_PLACE | SET_SIZE) != 0 && window.is_hosted() {
            // Hier zählt die Ecke des Elternfensters.
            if let Some(hosted) = desktop.window(id).and_then(|w| w.hosted.as_mut()).filter(|_| flags & SET_PLACE != 0) {
                hosted.place = (x.clamp(-32000, 32000), y.clamp(-32000, 32000));
            }
            desktop.put_guest(id, (width, height))?;
        } else if flags & (SET_PLACE | SET_SIZE) != 0 {
            desktop.set_frame(id, place(x, y, width, height))?;
        }
        let bare = flags & (SET_BARE | SET_FRAMED | SET_PLAIN);
        if bare != 0 {
            let window = desktop.find(id).ok_or(Status::INVALID_HANDLE)?;
            let kept = match bare {
                SET_FRAMED => 0,
                SET_BARE => BARE,
                _ => BARE | PLAIN,
            };
            if !matches!(bare, SET_BARE | SET_FRAMED) && bare != SET_BARE | SET_PLAIN || !window.has(CAPTION) {
                return Err(Status::INVALID_PARAMETER);
            }
            let style = window.style & !(BARE | PLAIN) | kept;
            desktop.reshape(id, window.frame, style)?;
        }
        for (_, on) in [(SET_RESTORED, false), (SET_MAXIMIZED, true)].into_iter().filter(|one| flags & one.0 != 0) {
            if desktop.find(id).is_some_and(|w| w.has(VISIBLE) && w.has(MINIMIZED)) {
                let mut shown = Ok(());
                desktop.begin_flight(id, |own| {
                    shown = own.set_style(id, MINIMIZED, 0);
                    own.fill(id, on);
                });
                shown?;
            } else {
                desktop.set_style(id, MINIMIZED, 0)?;
                desktop.maximize(id, on);
            }
        }
        if flags & SET_ENABLED != 0 {
            desktop.set_style(id, DISABLED, 0)?;
        }
        if flags & SET_DISABLED != 0 {
            desktop.set_style(id, 0, DISABLED)?;
        }
        if flags & SET_HIDDEN != 0 {
            desktop.hide(id, VISIBLE, 0);
        }
        if flags & SET_MINIMIZED != 0 {
            if desktop.find(id).is_some_and(Window::is_shown) {
                desktop.begin_flight(id, |own| own.hide(id, 0, MINIMIZED));
            } else {
                desktop.hide(id, 0, MINIMIZED | VISIBLE);
            }
        }
        if flags & SET_SHOWN != 0 {
            let foreign = desktop.is_foreign(process);
            if foreign && !desktop.find(id).is_some_and(|w| w.is_shown() || w.is_backdrop() || w.is_hosted()) {
                desktop.put_behind(id); // Nur wer vorn ist, legt etwas über alles andere.
            }
            desktop.set_style(id, 0, VISIBLE)?;
            if !foreign && desktop.find(id).is_some_and(|w| w.has(POPUP) && !w.is_hosted()) {
                desktop.raise(id);
            }
            if desktop.active == 0 && desktop.is_backdrop(id) {
                desktop.activate(id);
            }
        }
        if flags & SET_ACTIVE != 0 && desktop.find(id).is_some_and(|w| w.is_shown() || flags & SET_UNSEEN != 0 && !w.has(VISIBLE)) {
            desktop.request(id);
        }
        if flags & SET_ALERT != 0 {
            desktop.alert(id);
        }
        if flags & SET_QUIET != 0 {
            desktop.quiet(id);
        }
        Ok(())
    })
}

pub fn set_title(process: u32, id: u32, title: String) -> Result<(), Status> {
    with_own(process, id, |desktop| {
        let window = desktop.window(id).ok_or(Status::INVALID_HANDLE)?;
        window.title = title;
        desktop.damage_title(id);
        desktop.damage_taskbar();
        Ok(())
    })
}

/// Übernimmt einen Teil des Inhalts, `area` zählt in echten Punkten. `read` füllt eine Zeile, Stelle ab der Ecke von `area`.
/// In das Fenster eines anderen Prozesses zeichnet nur, wen `Owner::shows` zulässt.
pub fn present(process: u32, caller: Option<&Caller>, id: u32, area: Rect,
    mut read: impl FnMut(i32, i32, &mut [u32]) -> Result<(), Status>) -> Result<(), Status> {
    with(|desktop| {
        let owner = desktop.find(id).and_then(|w| w.owner.as_ref()).ok_or(Status::INVALID_HANDLE)?;
        let lent = owner.process != process;
        if lent && !caller.is_some_and(|caller| owner.shows(caller)) {
            return Err(Status::ACCESS_DENIED);
        }
        let tint = desktop.tint;
        let window = desktop.window(id).ok_or(Status::INVALID_HANDLE)?;
        let shown = window.is_shown();
        if let Some(sheet) = &mut window.sheet {
            let part = area.meet(&sheet.bounds());
            // Sein durchscheinendes Bild gibt der Besitzer selbst, wie bei Windows zählt daneben nichts.
            if part.is_empty() || lent {
                return Ok(());
            }
            let done = sheet.write(&part, |x, y, row| read(x.wrapping_sub(area.left), y.wrapping_sub(area.top), row));
            for at in 0..if shown { desktop.count_screens() } else { 0 } {
                let ((left, top), (width, height), strip) = (desktop.corner_on(at), desktop.real_on(at), desktop.strip_on(at));
                let part = part.meet(&Rect::sized(strip, 0, width, height));
                if !part.is_empty() {
                    desktop.damage(desktop.scale_on(at).around(&part.moved(left - strip, top)));
                }
            }
            return done;
        }
        let part = area.meet(&window.image.bounds());
        if part.is_empty() {
            return Ok(());
        }
        #[cfg(feature = "selftest")]
        if lent {
            let mut first = [0];
            read(part.left.wrapping_sub(area.left), part.top.wrapping_sub(area.top), &mut first)?;
            LENT.store(first[0] & 0xff_ffff, Relaxed);
        }
        let x = part.left.wrapping_sub(area.left);
        let bar = window.bar(tint);
        for y in part.top..part.bottom {
            use grafik::Pixels;
            let row = &mut window.image.row(y)[part.left as usize..part.right as usize];
            read(x, y.wrapping_sub(area.top), row)?;
            if !window.deep {
                row.iter_mut().for_each(|pixel| *pixel &= 0xff_ffff);
            }
        }
        let (client, scale, bar) = (window.client(), window.scale, bar != window.bar(tint));
        #[cfg(feature = "measure")]
        if window.has(POPUP) {
            timing::content();
        }
        if window.is_shown() {
            desktop.damage_part(scale, (client.left, client.top), &part, &client);
            if bar {
                desktop.damage_title(id);
            }
        }
        Ok(())
    }).unwrap_or(Err(Status::INVALID_HANDLE))
}
/// Die Farbe, die zuletzt ein anderer Prozess in ein Fenster gezeichnet hat
#[cfg(feature = "selftest")]
pub static LENT: AtomicU32 = AtomicU32::new(0);

/// So viele echte Punkte haben die Seiten der Symbole im Startmenü, siehe `start::SIDES`.
pub fn icon_sides() -> [i32; 3] {
    let scale = DESKTOP.lock().as_ref().map_or(Scale::ONE, |desktop| desktop.scale);
    start::SIDES.map(|side| scale.size(side))
}
/// Symbol für die Taskleiste, quadratisch und mit der Durchsichtigkeit oben. Leer = keines
pub fn set_icon(process: u32, id: u32, icon: Vec<u32>) -> Result<(), Status> {
    with_own(process, id, |desktop| {
        desktop.window(id).ok_or(Status::INVALID_HANDLE)?.icon = icon;
        desktop.damage_taskbar();
        Ok(())
    })
}

/// Deckkraft bis 255 und die durchsichtige Farbe, `NO_KEY` oder `PER_PIXEL`
pub fn set_opacity(process: u32, id: u32, alpha: u32, key: u32) -> Result<(), Status> {
    with_own(process, id, |desktop| {
        let alpha = u8::try_from(alpha).map_err(|_| Status::INVALID_PARAMETER)?;
        let deep = key == PER_PIXEL;
        if key != NO_KEY && !deep && key > 0xff_ffff {
            return Err(Status::INVALID_PARAMETER);
        }
        let window = desktop.window(id).ok_or(Status::INVALID_HANDLE)?;
        if deep && window.has(CAPTION) {
            return Err(Status::NOT_SUPPORTED); // Der Rahmen gehört uns, er bleibt zu sehen.
        }
        let new = (alpha, (key != NO_KEY && !deep).then_some(key), deep);
        if (window.alpha, window.key, window.deep) != new {
            if deep != window.deep {
                // Was da ist, wird ganz durchsichtig oder ganz deckend.
                for y in 0..window.image.bounds().bottom {
                    use grafik::Pixels;
                    window.image.row(y).iter_mut().for_each(|pixel| *pixel = if deep { 0 } else { *pixel & 0xff_ffff });
                }
            }
            (window.alpha, window.key, window.deep) = new;
            let (area, shown) = (window.area(), window.is_shown());
            if shown {
                desktop.damage(area);
            }
        }
        Ok(())
    })
}

/// Das Programm lässt sein Fenster ziehen, als wäre die Taste auf der Titelleiste oder am Rand gedrückt worden. Das geht nur,
/// solange der Benutzer sie wirklich über einem Fenster dieses Programms hält.
pub fn drag(process: u32, id: u32, edges: u32) -> Result<(), Status> {
    with_own(process, id, |desktop| {
        if edges > 15 || edges & 3 == 3 || edges & 12 == 12 {
            return Err(Status::INVALID_PARAMETER);
        }
        let over = matches!(desktop.under, Hit::Window(id, _) if desktop.process_of(id) == Some(process));
        let window = desktop.find(id).ok_or(Status::INVALID_HANDLE)?;
        let ready = window.is_shown() && !window.has(DISABLED | POPUP) && (edges == 0 || !window.has(MAXIMIZED)) && !window.is_backdrop();
        if !ready || !over || desktop.buttons != 1 || desktop.drag.is_some() {
            return Err(Status::ACCESS_DENIED);
        }
        let (frame, pointer) = (window.frame, desktop.pointer);
        desktop.end_capture();
        desktop.begin_snap(id);
        desktop.drag = Some(match edges {
            0 => Drag::Move(id, pointer.0 - frame.left, pointer.1 - frame.top),
            _ => Drag::Resize(id, edges as u8, pointer, frame),
        });
        if edges != 0 {
            desktop.send(id, EVENT_LEAST, 0, 0);
        }
        desktop.damage(grafik::pointer_area(pointer));
        Ok(())
    })
}

pub fn set_cursor(process: u32, id: u32, kind: u32) -> Result<(), Status> {
    with_own(process, id, |desktop| {
        if let Some(window) = desktop.window(id) {
            window.cursor = kind;
        }
        let area = grafik::pointer_area(desktop.pointer);
        desktop.damage(area);
        Ok(())
    })
}
/// Alle Mausmeldungen gehen an dieses Fenster, bei 0 wieder an das unter dem Zeiger. Das darf
/// nur, wer vorn ist.
pub fn set_capture(process: u32, id: u32) -> Result<(), Status> {
    if id != 0 {
        return with_own(process, id, |desktop| {
            if !desktop.is_in_front(process) || id != desktop.active && !desktop.find(id).is_some_and(Window::is_shown) {
                return Err(Status::ACCESS_DENIED);
            }
            if desktop.capture != id {
                desktop.end_capture();
            }
            desktop.capture = id;
            Ok(())
        });
    }
    with(|desktop| {
        if desktop.process_of(desktop.capture) == Some(process) {
            desktop.capture = 0;
            desktop.drop_carried();
            // Wie bei Windows erfährt das Fenster darunter gleich, dass die Maus auf ihm steht, und der Zeiger passt wieder.
            desktop.damage(grafik::pointer_area(desktop.pointer));
            desktop.deliver(WM_MOUSEMOVE, 0);
        }
    });
    Ok(())
}

/// Rahmen, Inhalt (beides auf dem Bildschirm), Stil, Thread, Prozess, Größe in Prozent, für die der Inhalt gezeichnet wird. Nur für eigene Fenster.
/// Von anderen Prozessen darf nur fragen, wen `Owner::shows` zulässt.
pub fn window_info(process: u32, caller: Option<&Caller>, id: u32) -> Result<[u32; 12], Status> {
    let desktop = DESKTOP.lock();
    let window = desktop.as_ref().and_then(|d| d.find(id)).ok_or(Status::INVALID_HANDLE)?;
    let (frame, client) = (window.frame, window.client());
    let owner = window.owner.as_ref().ok_or(Status::INVALID_HANDLE)?;
    if owner.process != process && !caller.is_some_and(|caller| desktop.as_ref().is_some_and(|d| d.may_see(caller, window))) {
        return Err(Status::ACCESS_DENIED);
    }
    let sides = |r: Rect| [r.left as u32, r.top as u32, r.right as u32, r.bottom as u32];
    let ([a, b, c, d], [e, f, g, h]) = (sides(frame), sides(client));
    Ok([a, b, c, d, e, f, g, h, window.style, owner.thread, owner.process, window.scale.percent() as u32])
}
/// Gehört das Fenster, das gerade die Tastatur hat, diesem Programm?
/// Prozess jedes offenen Fensters, und ob es nicht mehr reagiert
pub fn window_owners() -> Vec<(u32, bool)> {
    let desktop = DESKTOP.lock();
    let windows = desktop.iter().flat_map(|desktop| &desktop.windows).filter(|window| window.is_program());
    windows.filter_map(|window| window.owner.as_ref()).map(|owner| (owner.process, owner.queue.is_stuck())).collect()
}
pub fn is_active(process: u32) -> bool {
    DESKTOP.lock().as_ref().is_some_and(|desktop| desktop.is_open() && desktop.is_in_front(process))
}
/// Solange beim Start das gewählte Hintergrundbild kommt, hat noch niemand ein Fenster vorn.
pub static STARTING: AtomicBool = AtomicBool::new(false);
/// Nur dieses Programm darf das dann, 0 = jedes. `u32::MAX` heißt, dass seine Nummer gleich feststeht.
pub static STARTER: AtomicU32 = AtomicU32::new(0);
/// Darf es Aussehen und Größe ändern?
fn may_change(process: u32) -> bool {
    while STARTING.load(Relaxed) && STARTER.load(Relaxed) == u32::MAX {
        scheduler::sleep_until(time::now() + MILLISECOND);
    }
    let starter = STARTER.load(Relaxed);
    is_active(process) || STARTING.load(Relaxed) && (starter == 0 || starter == process)
}
/// Siehe `NyuSetOption`.
pub fn set_option(process: u32, option: u32, value: u32) -> Result<(), Status> {
    use nt::option::*;
    // Der Schreibtisch meldet das und ist nie vorn. Schaden kann es nicht: Dieselbe Nachricht darf jedes Programm an alle schicken.
    match (option, value) {
        (OPTION_SHADE_TELL, 0) => return with(|desktop| desktop.tell_setting(SHADE_TOLD)).ok_or(Status::NOT_SUPPORTED),
        (OPTION_SHADE_TELL, 1) => return with(|desktop| desktop.follows_shade(process)).ok_or(Status::NOT_SUPPORTED),
        _ => {}
    }
    if !may_change(process) {
        return Err(Status::ACCESS_DENIED);
    }
    match (option, value) {
        (OPTION_HISTORY, 0 | 1) => clipboard::want(value == 1),
        (OPTION_HISTORY_LASTS, 0..=86400) => clipboard::set_lasts(value.into()),
        (OPTION_HISTORY_CLEAR, 0) => clipboard::forget_all(),
        (OPTION_BAR, look) if bar::Look(look).is_fine() => return with(|desktop| desktop.set_bar(bar::Look(look))).ok_or(Status::NOT_SUPPORTED),
        (OPTION_ENERGY, plan) if energy::Plan(plan).is_fine() => return with(|desktop| desktop.set_plan(energy::Plan(plan))).ok_or(Status::NOT_SUPPORTED),
        (OPTION_BUTTON, choice) if choice <= nt::energy::BUTTON_NOTHING => {
            if !crate::power::has_button() {
                return Err(Status::NOT_SUPPORTED);
            }
            return with(|desktop| desktop.energy.button = choice).ok_or(Status::NOT_SUPPORTED);
        }
        (OPTION_DOCK, set) if dock::Set(set).is_fine() => return with(|desktop| desktop.set_dock(dock::Set(set))).ok_or(Status::NOT_SUPPORTED),
        (OPTION_SHADE | OPTION_SHADE_TIMES, _) => {
            return with(|desktop| desktop.set_day(option, value)).ok_or(Status::NOT_SUPPORTED)?.then_some(()).ok_or(Status::INVALID_PARAMETER);
        }
        (OPTION_CARET, 0 | 1) => return with(|desktop| desktop.caret.off = value == 0).ok_or(Status::NOT_SUPPORTED),
        (OPTION_SNAP, 0 | 1) => return with(|desktop| desktop.snap.off = value == 0).ok_or(Status::NOT_SUPPORTED),
        (OPTION_GRAB, 0 | 1) => return with(|desktop| desktop.snap.no_grab = value == 0).ok_or(Status::NOT_SUPPORTED),
        (OPTION_MOUSE, 0..=MOUSE_ALL) => return with(|desktop| desktop.set_aid(value)).ok_or(Status::NOT_SUPPORTED),
        (OPTION_CARD, 0 | 1) => card::WANTED.store(value == 1, Relaxed),
        (OPTION_CONSOLE, look) if scheme::is_fine(look) => return with(|desktop| desktop.set_console(look)).ok_or(Status::NOT_SUPPORTED),
        (OPTION_CONSOLE_COLOR, color) if color >> 24 <= scheme::INK => return with(|desktop| desktop.set_console_color(color)).ok_or(Status::NOT_SUPPORTED),
        _ => return Err(Status::INVALID_PARAMETER),
    }
    Ok(())
}
/// Neues Hintergrundbild. `row` füllt eine Zeile. Scheitert das, bleibt das alte. `kind` siehe `WALLPAPER_EVENING`, `scene` siehe `WALLPAPER_SCENE`
pub fn set_wallpaper(process: u32, size: (u64, u64), kind: u32, scene: Option<[u32; 2]>, mut row: impl FnMut(i32, &mut [grafik::Color]) -> Result<(), Status>)
    -> Result<(), Status> {
    // Wandern die Bilder mit der Sonne, kommt das nächste von selbst, auch wenn vorn gerade etwas anderes ist.
    let follows = scene.is_some() && crate::shell::draws_scene(process);
    if !follows && !may_change(process) {
        return Err(Status::ACCESS_DENIED);
    }
    if scene.is_some_and(|pair| pair.iter().any(|&one| one as usize >= nt::sun::SCENES)) {
        return Err(Status::INVALID_PARAMETER);
    }
    let [evening, pair] = [nt::option::WALLPAPER_EVENING, nt::option::WALLPAPER_PAIR].map(|flag| kind & flag != 0);
    // Für jeden Bildschirm, der genau so groß ist
    let (sizes, session) = DESKTOP.lock().as_ref().map(|desktop| (desktop.sizes(), desktop.session)).ok_or(Status::NOT_SUPPORTED)?;
    let (width, height) = sizes.into_iter().find(|&(width, height)| width > 0 && size == (width as u64, height as u64)).ok_or(Status::INVALID_PARAMETER)?;
    crate::process::check_room(4 * width as usize * height as usize)?;
    let mut image = Surface::new(width, height, 0).ok_or(Status::NO_MEMORY)?;
    for y in 0..height {
        row(y, grafik::Pixels::row(&mut image, y))?;
    }
    with(|desktop| {
        // Inzwischen hat sich jemand anderes angemeldet.
        if desktop.session != session {
            return Err(Status::ACCESS_DENIED);
        }
        // Inzwischen hat jemand ein anderes Bild gewählt, das nicht wandert.
        if follows && desktop.scene.is_none() {
            return Err(Status::ACCESS_DENIED);
        }
        if evening {
            desktop.coming = Some((process, image));
            return Ok(());
        }
        let evening = desktop.coming.take().filter(|(from, evening)| pair && *from == process && evening.bounds() == image.bounds()).map(|coming| coming.1);
        for other in desktop.others.iter_mut().filter(|other| other.size == (width, height)) {
            let copied = |image: &Surface| Surface::new(width, height, 0).map(|mut own| {
                paint::copy(image, &mut own);
                own
            });
            (other.wallpaper, other.evening, other.scene) = (copied(&image), evening.as_ref().and_then(copied), scene);
        }
        if real_size(&desktop.screen) == (width, height) {
            (desktop.wallpaper, desktop.evening, desktop.scene) = (Some(image), evening, scene);
            desktop.own_wallpaper = true;
        }
        desktop.see_scene();
        desktop.panes.clear();
        desktop.damage(desktop.all());
        desktop.tell_backdrops();
        Ok(())
    }).unwrap_or(Err(Status::NOT_SUPPORTED))
}
/// Stellt ein, wie groß alles erscheint, in Prozent. 0 = wie empfohlen
pub fn set_scale(process: u32, percent: u32) -> Result<(), Status> {
    if !may_change(process) {
        return Err(Status::ACCESS_DENIED);
    }
    with(|desktop| {
        let percent = if percent == 0 { recommended(&desktop.screen) } else { percent.min(1000) as i32 };
        if !fits(&desktop.screen, percent) {
            return Err(Status::INVALID_PARAMETER);
        }
        if Scale::new(percent) == desktop.scale { Ok(()) } else { desktop.rescale(Scale::new(percent)) }
    }).unwrap_or(Err(Status::NOT_SUPPORTED))
}
/// Siehe `NyuSetTint`.
pub fn set_tint(process: u32, tint: u32) -> Result<(), Status> {
    if !may_change(process) {
        return Err(Status::ACCESS_DENIED);
    }
    let tint = match tint {
        0 => None,
        TINTED..=0x1ff_ffff => Some(tint & 0xff_ffff),
        _ => return Err(Status::INVALID_PARAMETER),
    };
    with(|desktop| desktop.recolor(tint)).ok_or(Status::NOT_SUPPORTED)
}
/// Aufbau siehe `INFO_WORDS`. Aktives Fenster, Maustasten und gedrückte Tasten sieht ein Programm nur, solange es selbst das aktive Fenster hat, und nur
/// Tasten, die auch bei ihm gedrückt wurden.
pub fn desktop_info(process: u32) -> Result<[u32; INFO_WORDS], Status> {
    let desktop = DESKTOP.lock();
    let desktop = desktop.as_ref().ok_or(Status::NOT_SUPPORTED)?;
    let own = desktop.is_open() && desktop.is_in_front(process);
    let mut info = [0; INFO_WORDS];
    let screen = desktop.bounds();
    info[..8].copy_from_slice(&[screen.right as u32, screen.bottom as u32, desktop.work_area().bottom as u32,
        desktop.pointer.0 as u32, desktop.pointer.1 as u32, if own { desktop.active } else { 0 },
        if own { desktop.buttons.into() } else { 0 }, desktop.scale.percent() as u32]);
    let real = real_size(&desktop.screen);
    let work = desktop.work_area();
    info[16..26].copy_from_slice(&[real.0 as u32, real.1 as u32, recommended(&desktop.screen) as u32, desktop.tint.map_or(0, |tint| TINTED | tint),
        work.left as u32, work.top as u32, work.right as u32, desktop.dock.look.0, scheme::look(), layouts::current().id]);
    (info[26], info[27]) = (desktop.day.shade, desktop.day.option);
    if own {
        for (i, word) in desktop.seen.iter().enumerate() {
            info[8 + 2 * i] = *word as u32;
            info[9 + 2 * i] = (*word >> 32) as u32;
        }
    }
    Ok(info)
}

#[cfg(feature = "selftest")]
mod test;
#[cfg(feature = "selftest")]
pub fn test_bar() {
    day::test();
    calendar::test();
    bar::test();
}
/// Kostet Sekunden, darum läuft es nicht wie das andere in jedem Test mit.
#[cfg(feature = "selftest")]
pub fn test_moves() {
    // Sie stellen Anfangszeiten zurück, so lange muss es das System schon geben.
    scheduler::sleep_until(3 * SECOND);
    motion::test();
    dock::test();
    launch::test();
    glass::test();
    scheme::test();
}
#[cfg(feature = "selftest")]
pub use test::*;
