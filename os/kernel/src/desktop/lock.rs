// SPDX-License-Identifier: GPL-2.0-or-later
//! Sperrbild und Anmelden. Solange es da ist, sieht und bekommt kein Programm etwas von Maus und Tastatur, und von den
//! Fenstern ist nichts zu sehen.
//!
//! Erst steht nur die Uhr da, jede Taste und jeder Klick führt zum Anmelden. Ob das Kennwort stimmt, prüft ein eigener
//! Thread (`serve`), denn das dauert mit Absicht.
//!
//! Das Sperrbild steht auf jedem Bildschirm, das Anmelden nur auf dem mit der Maus (`Lock::at`). Stellen und Flächen zählen
//! hier ab der Ecke ihres Bildschirms.
use super::{field::{Clip, Did, Place, Typed}, *};
use crate::{accounts::{self, Way}, clipboard, events, power::{self, Kind}, process::Process, scheduler::FOREVER, shell};
use alloc::{boxed::Box, vec};
use grafik::{mix, passage::{self, Arc as Bow, Turn}, scene::{self, pale, sky, way_width, Crew, Edge, Fixed, Places, Scene, Stand, FIELD, FIELD_DOWN, GO, INSIDE, LABEL, POWER, ROW, WAYS}, sign::{self, sign}, swing::{self, shake, Swing}, Canvas, Color, Path, Pixels, Soft, BOLD, NORMAL};
use nt::lock::*;

mod timer;
use timer::Tap;

/// Bewegung zwischen Uhr und Anmelden, die Zahl dahinter ist die Verzögerung in Millisekunden. Erst Uhr, Ring und Schleier,
/// dann Bild, Name und Feld. Zurück räumt erst das Anmelden den Platz.
const OPEN: [(swing::Way, u64); 6] = [(swing::Way::Spring(145, 70), 0), (swing::Way::Spring(115, 64), 60), (swing::Way::Slowing(320), 0),
    (swing::Way::Spring(160, 62), 130), (swing::Way::Spring(160, 62), 165), (swing::Way::Spring(160, 62), 200)];
const CLOSE: [(swing::Way, u64); 6] = [(swing::Way::Spring(145, 72), 90), (swing::Way::Spring(115, 66), 50), (swing::Way::Slowing(320), 40),
    (swing::Way::Slowing(110), 60), (swing::Way::Slowing(110), 45), (swing::Way::Slowing(110), 30)];
/// So viele Zeilen darunter rücken einzeln nach, 35 Millisekunden nacheinander, alle weiteren mit der letzten.
const ROWS: usize = 8;
const PIECES: usize = 3 + ROWS;
const FACE: usize = 0;
const NAME: usize = 1;
const INPUT: usize = 2;
const LIST: usize = 3;
/// So weit unter seinem Platz fängt das Anmelden an.
const RISE: i32 = 52;
/// Unter dem Feld: Breite von Meldung und Hinweis, Höhe einer Zeile, und so viel Platz braucht der Hinweis
const NOTE: (i32, i32, i32) = (296, 19, 75);
/// Abstand der Meldung zum Feld
const SAID_BELOW: i32 = 12;
/// Der Ziffernblock neben dem Feld: Größe einer Taste, Lücke dazwischen, Rand, und so weit steht er vom Feld weg
const PAD: (i32, i32, i32, i32) = (78, 10, 16, 46);
/// So folgt der Ring dem Tippen. Beim Prüfen ist er danach voll.
const FILLS: swing::Way = swing::Way::Spring(100, 100);
const LEAST_FULL: u64 = 560 * MILLISECOND;
/// Durchmesser der Zahl an der Spitze des Rings
const COUNT: i32 = 38;
/// Die Schreibstelle blinkt.
const BLINK: u64 = 550 * MILLISECOND;
/// Stimmt die PIN, wird das Bild kurz größer: so viele 1024stel, so lange in Mikrosekunden
const GLAD: (i64, i64) = (72, 320_000);
const ELSE: &str = "Jemand anderes";
const FIRST_PASSWORD: &str = "Nach dem Einschalten brauchst du einmal dein Kennwort. Danach geht auch die PIN.";
const LOADING: &str = "Deine Einstellungen werden geladen";
/// So weit wackelt das Feld bei einem falschen Kennwort, und so lange stehen dabei noch Punkte darin.
const SHAKE: i64 = 12;
const GHOST: u64 = 300;
/// So lange sieht man mindestens, dass etwas geschieht. Kürzer wäre es nur ein Zucken.
const LEAST: u64 = 350 * MILLISECOND;
/// Danach verschwindet, was jemand eingetippt und stehen gelassen hat.
const LEFT_ALONE: u64 = 60 * SECOND;
const MENU: (i32, i32) = (290, 40);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Part {
    Nothing,
    Name,
    Password,
    Eye,
    Go,
    /// Öffnet den Ziffernblock.
    Pad,
    Digit(u8),
    Wipe,
    /// PIN oder Kennwort
    Way(Way),
    /// Stelle in `people`
    Person(usize),
    /// „Jemand anderes“
    Else,
    More,
    Menu(usize),
    Timer(Tap),
}

/// Was ein Bildschirm vom Sperrbild behält
#[derive(Default)]
struct View {
    /// Weichgezeichneter Hintergrund. Fehlt er, gibt es keinen Ring.
    soft: Option<Soft>,
    light: bool,
    /// Hintergrund mit Schleier für diesen Stand. So kostet ein Bild des drehenden Rings fast nichts.
    base: Option<(Stand, Surface)>,
}
/// Was sich auf einem Bildschirm zwischen Uhr und Anmelden bewegt
#[derive(Clone)]
struct Moves {
    open: bool,
    clock: Swing,
    ring: Swing,
    veil: Swing,
    timer: Swing,
    pieces: [Swing; PIECES],
}
impl Moves {
    fn still(open: bool) -> Self {
        let still = Swing::still(open);
        Moves { open, clock: still, ring: still, veil: still, timer: Swing::still(false), pieces: [still; PIECES] }
    }
    fn all(&mut self) -> impl Iterator<Item = &mut Swing> {
        [&mut self.clock, &mut self.ring, &mut self.veil].into_iter().chain(&mut self.pieces)
    }
    fn send(&mut self, open: bool, now: u64) {
        self.open = open;
        let ways = if open { &OPEN } else { &CLOSE };
        for (i, swing) in self.all().enumerate() {
            let (way, wait) = ways.get(i).copied().unwrap_or_else(|| {
                let row = (i - ways.len()) as u64;
                if open { (ways[5].0, 240 + 35 * row) } else { (ways[5].0, 15u64.saturating_sub(15 * row)) }
            });
            swing.send(open, way, wait, now);
        }
    }
    fn stand(&self) -> Stand {
        Stand { clock: self.clock.part(), ring: self.ring.part(), veil: self.veil.part(), timer: self.timer.part() }
    }
    fn parts(&self) -> [i32; PIECES] {
        self.pieces.map(|piece| piece.part())
    }
    /// So weit steht dieser Teil noch unter seinem Platz, und so stark ist er schon zu sehen.
    fn piece(&self, at: usize) -> (i32, i32) {
        let part = self.pieces[at.min(PIECES - 1)].part();
        ((1024 - part) * RISE / 1024, faded(part * 5 / 4))
    }
}
/// Deckkraft von 0 bis 255 für einen Teil von 1024
fn faded(part: i32) -> i32 {
    part.clamp(0, 1024) * 255 / 1024
}
/// Davon hängt der Hintergrund samt Schleier ab. Ist der Schleier ganz beim Anmelden, zählen Uhr und Ring nicht mehr.
fn ground_of(stand: Stand) -> Stand {
    if stand.veil == 1024 { Stand::all(1024) } else { stand }
}
pub struct Lock {
    /// Bildschirm mit dem Anmelden
    at: usize,
    views: Vec<View>,
    /// Einer je Bildschirm. Alles darin ist vom selben Augenblick, siehe `move_lock`.
    moves: Vec<Moves>,
    /// Das Anmelden ist zu sehen oder kommt gerade, sonst nur die Uhr.
    open: bool,
    people: Vec<accounts::Person>,
    chosen: usize,
    /// Wer sich anmeldet, tippt seinen Namen ein.
    named: bool,
    /// Was in das Feld kommt
    way: Way,
    /// Alle anzeigen, auch wenn sonst nur der letzte da steht
    everyone: bool,
    name: Box<Typed>,
    password: Box<Typed>,
    /// Zwischenablage nur für diese beiden Felder. An die des Benutzers kommt hier niemand.
    clip: Box<Typed>,
    focus: Part,
    under: Part,
    visible: bool,
    problem: Option<String>,
    /// Die letzte Meldung, solange sie noch zu sehen ist, und wie weit sie da ist
    said: String,
    saying: Swing,
    says: bool,
    /// Seit wann das Feld wackelt, und wie weit es gerade neben seinem Platz steht
    shaken: Option<u64>,
    aside: i32,
    /// So viele Punkte standen vor dem falschen Kennwort im Feld. Das Kennwort selbst ist dann schon weg.
    ghost: usize,
    /// Der Ziffernblock ist offen, und wie weit er da ist
    pad: bool,
    padding: Swing,
    /// Wie voll der Ring vom Tippen ist, und wie viel von seiner Farbe in Ruhe zu sehen ist
    filling: Swing,
    resting: Swing,
    /// Die PIN war falsch, der Ring leert sich in Rot.
    wrong: bool,
    /// Die PIN stimmt: Der Ring geht voll in den Übergang, und seit wann sich das Bild freut
    full: bool,
    glad: Option<u64>,
    bump: i32,
    /// Die Schreibstelle ist gerade zu sehen.
    blink: bool,
    /// Seit wann geprüft oder geladen wird
    waiting: Option<u64>,
    welcome: bool,
    menu: bool,
    /// Es sind noch Programme offen, soll es trotzdem ausgehen?
    asking: Option<Kind>,
    touched: u64,
    /// Was die Farbe im Ring gerade tut und seit wann, und wo sie in diesem Bild ist
    turn: Option<(Turn, u64)>,
    arc: Bow,
    /// Meldet sich jemand anderes an, sieht es bis zum Ende so aus wie vorher.
    frozen: Option<(LockLook, Option<Color>)>,
    /// Vor der ersten Anmeldung laden noch Bild und Einstellungen.
    ready: bool,
    timer: timer::State,
}

impl Lock {
    /// Wie weit das Anmelden auf diesem Bildschirm ist
    pub fn stand_on(&self, at: usize) -> Stand {
        self.moves.get(at).map_or(Stand::all(0), Moves::stand)
    }
    pub fn is_ready(&self) -> bool {
        self.ready
    }
    /// Zeigt die Maus dort auf ein Feld, oder zieht sie darin?
    pub fn has_text_pointer(&self) -> bool {
        matches!(self.under, Part::Name | Part::Password) || self.name.is_dragging() || self.password.is_dragging()
    }
    /// Bringt die Farbe im Ring auf den Stand von jetzt. `true`: Sie bewegt sich noch.
    pub fn turn_ring(&mut self, now: u64, calm: bool) -> bool {
        let past = |since: u64| (now.saturating_sub(since) / 1000) as i64;
        // Bei einer PIN, deren Länge feststeht, füllt er sich mit jeder Ziffer.
        let fills = self.fills().filter(|_| self.open && !self.welcome);
        self.turn = match (self.waiting.filter(|_| fills.is_none()), self.turn) {
            (Some(_), turn @ Some((Turn::Waits, _))) => turn,
            (Some(since), _) => Some((Turn::Waits, since)),
            (None, Some((Turn::Waits, since))) => (!calm).then(|| (Turn::returns(past(since)), now)),
            (None, turn) => turn,
        }.filter(|(turn, since)| !turn.is_done(past(*since)));
        let goal = fills.map_or(0, |most| if self.waiting.is_some() { 1024 } else { (self.password.get().len() * 1024 / most).min(1024) as i32 });
        self.filling.aim(goal, FILLS, now);
        self.filling.advance(now);
        if calm {
            self.filling.finish();
        }
        let empty = goal == 0 && self.filling.part() <= 0 && !self.filling.is_moving();
        self.wrong &= !empty;
        self.resting.aim(if empty && fills.is_none() { 1024 } else { 0 }, swing::Way::Slowing(260), now);
        self.resting.advance(now);
        if calm {
            self.resting.finish();
        }
        self.arc = match self.turn {
            Some((turn, since)) => turn.arc(past(since)),
            None if empty => Bow::fading(self.resting.part()),
            None => Bow::filled(self.filling.part(), self.wrong.then_some(scene::WRONG)),
        };
        self.turn.is_some() || self.filling.is_moving() || self.resting.is_moving()
    }
    /// So viele Ziffern hat die PIN, nach der letzten geht es von selbst weiter. `None`: Das steht nicht fest, oder es ist keine.
    fn fills(&self) -> Option<usize> {
        let person = self.people.get(self.chosen).filter(|person| !self.named && self.way == Way::Pin && person.pin == Some(true))?;
        person.digits.filter(|&digits| digits > 0)
    }
    fn has_pad(&self) -> bool {
        self.pad && self.open && self.way == Way::Pin
    }
    /// Ab jetzt wird der Schreibtisch daraus. Was jemand getippt hat, ist weg, seine Punkte gehen mit dem Feld.
    fn leave(&mut self) {
        let dots = self.password.get().len();
        self.drop_password();
        self.clip.clear();
        (self.ghost, self.menu, self.asking) = (dots, false, None);
    }
    /// Die Farbe läuft aus, während sich alles bewegt. Beim Sperren kommt sie so an.
    pub fn send_ring(&mut self, opens: bool, kind: usize, pace: i64, now: u64) {
        let waited = match self.turn {
            Some((Turn::Waits, since)) => (now.saturating_sub(since) / 1000) as i64,
            _ => 0,
        };
        self.full = opens && self.fills().is_some() && self.filling.part() > 0;
        if self.full {
            self.filling = Swing::still(true);
            self.glad = Some(now);
        }
        self.turn = match (opens, self.full) {
            (true, true) => Turn::empties(kind, pace),
            (true, false) => Some(Turn::leaves(waited, kind, pace)),
            _ => Turn::locks(kind, pace),
        }.map(|turn| (turn, now));
    }
    /// Die Farbe auf dem Weg zum Schreibtisch. Ist sie am Ziel, bleibt sie dort.
    pub fn follow_ring(&mut self, now: u64) {
        let past = |since: u64| (now.saturating_sub(since) / 1000) as i64;
        self.arc = self.turn.map_or(if self.full { Bow::filled(1024, None) } else { Bow::REST }, |(turn, since)| turn.arc(past(since)));
        self.bump = self.glad.map_or(0, |since| {
            let gone = past(since).min(GLAD.1);
            (GLAD.0 * 4 * gone * (GLAD.1 - gone) / (GLAD.1 * GLAD.1)) as i32
        });
    }
    #[cfg(feature = "selftest")]
    pub fn age_ring(&mut self, by: u64) {
        self.turn = self.turn.map(|(turn, since)| (turn, since.saturating_sub(by)));
    }
    pub fn screen(&self) -> usize {
        self.at
    }
    /// Wer gleich nach dem Entsperren wieder sperrt, sieht denselben Hintergrund, und Uhr und Ring kommen von dort, wo sie waren.
    pub fn take_over(&mut self, old: Lock) -> bool {
        if old.frozen.is_some() || old.views.is_empty() {
            return false;
        }
        self.views = old.views;
        self.moves = old.moves.into_iter().map(|moves| Moves { pieces: [Swing::still(false); PIECES], ..moves }).collect();
        true
    }
    /// Weichgezeichneter Hintergrund eines Bildschirms, und ob er hell ist
    pub fn soft_on(&self, at: usize) -> Option<(&Soft, bool)> {
        self.views.get(at).and_then(|view| Some((view.soft.as_ref()?, view.light)))
    }

    /// Das Kennwort ist weg, seine Punkte sind es kurz danach.
    fn drop_password(&mut self) {
        self.password.clear();
        (self.shaken, self.aside, self.ghost) = (None, 0, 0);
    }
    /// Was gerade zur Wahl steht. Wer seinen Namen tippt, bekommt beides, sobald irgendwer eine PIN benutzen kann.
    fn ways(&self) -> Vec<Way> {
        if self.named {
            return if self.people.iter().any(|person| person.pin == Some(true)) { vec![Way::Pin, Way::Password] } else { Vec::new() };
        }
        self.people.get(self.chosen).map_or(Vec::new(), |person| person.ways().collect())
    }
    fn choose(&mut self, at: usize) {
        self.chosen = at;
        self.way = if self.named { Way::Password } else { self.ways().first().copied().unwrap_or(Way::Password) };
    }
    /// Die PIN gilt noch nicht, und das soll dastehen.
    fn has_note(&self) -> bool {
        !self.named && self.people.get(self.chosen).is_some_and(|person| person.secret && person.pin == Some(false))
    }
    /// So viel Platz braucht, was unter dem Feld steht.
    fn below(&self) -> i32 {
        if self.has_note() { NOTE.2 } else if self.ways().len() > 1 { WAYS.2 } else { 0 }
    }
    /// So hoch ist die Meldung unter dem Feld samt Abstand, höchstens `scene::SAID`.
    fn said_high(&self) -> i32 {
        let said = self.problem.as_ref().unwrap_or(&self.said);
        10 + NOTE.1 * super::rights::wrap(said, NOTE.0).len().min(3) as i32
    }
    /// Das Feld und wo sein Text steht. `None`: kein Feld
    fn field(&mut self, part: Part, area: &Rect) -> Option<(&mut Typed, Place)> {
        let place = self.place(part, area);
        match part {
            Part::Name => Some((&mut self.name, place)),
            Part::Password => Some((&mut self.password, place)),
            _ => None,
        }
    }
    /// Was im Feld für das Kennwort neben den Knöpfen frei ist. Mit einem Knopf stehen die Punkte in der Mitte des Felds, mit zweien
    /// in der Mitte vom Rest.
    fn free_room(&self, area: &Rect) -> Rect {
        let buttons = if self.fills().is_some() { 1 } else { 2 };
        let right = INSIDE.1 + buttons * (INSIDE.0 + 4) + 4;
        Rect::new(area.left + if buttons == 1 { right } else { 26 }, area.top, area.right - right, area.bottom)
    }
    fn place(&self, part: Part, area: &Rect) -> Place {
        let mut room = if part == Part::Password { self.free_room(area) } else { Rect::new(area.left + 22, area.top, area.right - 22, area.bottom) };
        if part == Part::Name || self.visible {
            return Place { room, size: 17, dots: None, font: &NORMAL };
        }
        let count = if self.password.is_empty() { self.ghost } else { self.password.get().len() } as i32;
        let step = (room.width() / count.max(1)).clamp(15, 26);
        let wide = step * count;
        if wide <= room.width() {
            room.left += (room.width() - wide) / 2;
            room.right = room.left + wide;
        }
        Place { room, size: 17, dots: Some(step), font: &NORMAL }
    }
    /// Nach jeder Änderung im Feld. `true`: Das war die letzte Ziffer, jetzt wird geprüft.
    fn typed(&mut self) -> bool {
        (self.problem, self.ghost, self.wrong) = (None, 0, false);
        self.focus == Part::Password && self.fills().is_some_and(|most| self.password.get().len() >= most)
    }
}

struct Request {
    /// `None`: Den Namen gibt es nicht. Geprüft wird trotzdem etwas, sonst verriete es die Zeit.
    id: Option<u32>,
    way: Way,
    /// Den Namen hat jemand getippt. Dann darf nichts verraten, wen es gibt und wer eine PIN hat.
    named: bool,
    password: Box<Typed>,
    /// So lange dauert es mindestens.
    least: u64,
}
static REQUEST: Mutex<Option<Request>> = Mutex::new(None);
static REQUESTED: Event = Event::new(false);

/// Prüft Kennwörter und lädt, was dem neuen Benutzer gehört.
pub fn serve() -> ! {
    loop {
        REQUESTED.wait(FOREVER);
        answer();
    }
}
fn answer() {
    let Some(request) = REQUEST.lock().take() else { return };
    let start = time::now();
    let result = request.password.with(|password| match request.id {
        Some(id) => match accounts::check(id, request.way, password) {
            Err(Status::NO_SUCH_LOGON_SESSION) if request.named => accounts::check_nobody(password).map_err(|_| Status::WRONG_PASSWORD),
            result => result,
        },
        None => accounts::check_nobody(password),
    });
    drop(request.password);
    scheduler::sleep_until(start + request.least);
    match (result, request.id) {
        (Ok(()), Some(id)) => enter(id),
        (Err(status), id) => {
            events::turned_away(id, status);
            with(|desktop| desktop.refuse(status));
        }
        _ => {}
    }
}
/// Lässt diesen Benutzer hinein.
fn enter(id: u32) {
    let same = with(|desktop| desktop.session == id);
    if same == Some(false) {
        accounts::sign_in(id);
    }
    crate::sound::events::play(id, nt::sounds::number(if events::arrived(id) { "WindowsLogon" } else { "WindowsUnlock" }));
    if same == Some(false) {
        with(|desktop| {
            let frozen = Some((desktop.look_of_lock, desktop.tint));
            if let Some(lock) = &mut desktop.lock {
                lock.password.clear();
                (lock.welcome, lock.frozen) = (true, frozen);
            }
            desktop.damage_login();
        });
        with(|desktop| desktop.change_session(id));
        // Was in der Konsole und der Zwischenablage steht, geht den Nächsten nichts an.
        clipboard::clear();
        super::empty_console();
        shell::apply_settings();
    }
    with(Desktop::unlock);
    super::start::WANTED.signal();
}
/// Sitzt gerade jemand am PC, und das Anmeldebild ist weg?
#[cfg_attr(feature = "selftest", allow(dead_code))]
pub fn is_open() -> bool {
    with(|desktop| desktop.lock.is_none()) == Some(true)
}
/// Gehört der Schreibtisch gerade diesem Benutzer, auch gesperrt? Weiß es niemand, gilt das als ja.
pub fn is_here(id: u32) -> bool {
    with(|desktop| desktop.session == id) != Some(false)
}
/// Sperrt. Alle Programme laufen weiter.
pub fn lock() {
    with(|desktop| desktop.lock(true));
}
/// Hintergrund und Einstellungen des letzten Benutzers sind da.
pub fn ready() {
    with(|desktop| {
        if let Some(lock) = &mut desktop.lock {
            lock.ready = true;
            desktop.prepare_lock();
        }
    });
}
/// Etwas ging schief, das Menü war hier unten rechts. `false`, wenn nicht gesperrt ist
pub fn tell(problem: &str) -> bool {
    with(|desktop| {
        let Some(lock) = &mut desktop.lock else { return false };
        (lock.problem, lock.menu, lock.asking) = (Some(problem.into()), false, None);
        desktop.open_lock(true);
        true
    }) == Some(true)
}
/// Siehe `NyuEndSession`. Nur wer für den angemeldeten Benutzer läuft, darf das, und nur, solange der am PC sitzt.
pub fn end_session(caller: &Process, kind: u32) -> Result<(), Status> {
    let here = with(|desktop| desktop.lock.is_none() && !desktop.is_away(&caller.program)).ok_or(Status::NOT_SUPPORTED)?;
    if kind & 0xff == END_OTHER {
        // Ein Administrator könnte seine Programme auch einzeln beenden.
        if !here || !caller.token.is_admin() || caller.token.is_confined() {
            return Err(Status::ACCESS_DENIED);
        }
        return power::sign_out_other(kind >> 8);
    }
    let kind = match kind {
        _ if kind > END_RESTART => return Err(Status::INVALID_PARAMETER),
        _ if !here => return Err(Status::ACCESS_DENIED),
        END_LOCK => {
            lock();
            return Ok(());
        }
        END_SIGN_OUT => Kind::SignOut,
        END_OFF => Kind::Off,
        _ => Kind::Restart,
    };
    power::start(kind).map_err(|_| Status::NOT_SUPPORTED)
}
fn greeting() -> String {
    alloc::format!("Willkommen, {}", accounts::current().name)
}
/// Siehe `NyuSetLockLook`. `read` holt, was gemalt und gezogen ist. `size` gehört zu einem eigenen Bild, `row` füllt eine Zeile davon.
pub fn set_look(process: u32, mut look: LockLook, size: Option<(u64, u64)>, read: impl FnOnce(&mut [u8]) -> Result<(), Status>, mut row: impl FnMut(i32, &mut [Color]) -> Result<(), Status>) -> Result<(), Status> {
    if !may_change(process) {
        return Err(Status::ACCESS_DENIED);
    }
    if !look.is_fine() {
        return Err(Status::INVALID_PARAMETER);
    }
    let session = DESKTOP.lock().as_ref().map(|desktop| desktop.session).ok_or(Status::NOT_SUPPORTED)?;
    let (mut cells, mut trails) = (Vec::new(), Vec::new());
    if look.cells != 0 {
        let count = PAINTED + look.trails as usize;
        cells.try_reserve_exact(count).map_err(|_| Status::NO_MEMORY)?;
        cells.resize(count, 0);
        read(&mut cells)?;
        trails = grafik::trail::unpack(&cells[PAINTED..]).ok_or(Status::INVALID_PARAMETER)?;
        cells.truncate(PAINTED);
        (look.cells, look.trails) = (0, 0);
    }
    // Das dauert auf großen Bildschirmen, und solange soll der Schreibtisch nicht stehen.
    let sizes = DESKTOP.lock().as_ref().map(|desktop| desktop.screen_sizes()).ok_or(Status::NOT_SUPPORTED)?;
    if !trails.is_empty() {
        crate::process::check_room(32 << 20)?;
    }
    let scenery = if trails.is_empty() { Vec::new() } else { super::shows::scenes(&trails, &sizes) };
    let picture = match size {
        None => None,
        Some(size) => {
            let (width, height) = DESKTOP.lock().as_ref().map(|desktop| real_size(&desktop.screen)).ok_or(Status::NOT_SUPPORTED)?;
            if size != (width as u64, height as u64) {
                return Err(Status::INVALID_PARAMETER);
            }
            crate::process::check_room(4 * width as usize * height as usize)?;
            let mut image = Surface::new(width, height, 0).ok_or(Status::NO_MEMORY)?;
            for y in 0..height {
                row(y, image.row(y))?;
                image.row(y).iter_mut().for_each(|pixel| *pixel &= 0xff_ffff);
            }
            Some(image)
        }
    };
    with(|desktop| {
        // Inzwischen hat sich jemand anderes angemeldet.
        if desktop.session != session {
            return Err(Status::ACCESS_DENIED);
        }
        (desktop.look_of_lock, desktop.lock_picture) = (look, picture);
        desktop.shows.set(look.shows, look.pace, cells);
        desktop.shows.set_trails(trails, scenery);
        desktop.damage(desktop.all());
        desktop.fit_lock_pictures();
        if desktop.lock.is_some() {
            desktop.prepare_lock();
        }
        Ok(())
    }).unwrap_or(Err(Status::NOT_SUPPORTED))
}

impl Desktop {
    /// `now`: erst die Uhr zeigen. Sonst wird noch geladen.
    pub fn lock(&mut self, now: bool) {
        let people = accounts::people();
        // Ohne lesbare Konten käme niemand mehr hinein.
        if self.lock.is_some() || people.is_empty() {
            return;
        }
        self.deny();
        self.close_start();
        // Die Windows-Taste ist nach Windows+L noch unten, siehe `lock_key`.
        self.leave_programs();
        self.end_motions();
        // Solange vom Schreibtisch noch alles da ist
        self.under = Hit::Nothing;
        let mut way = if now { self.pass(false) } else { None };
        let chosen = people.iter().position(|person| person.last).unwrap_or(0);
        let mut lock = Lock { timer: timer::State::NEW, at: self.screen_at(self.pointer).unwrap_or(0), views: Vec::new(), moves: Vec::new(), open: false, chosen, named: accounts::names_hidden(), way: Way::Password, everyone: false, people, name: Typed::new(), password: Typed::password(), clip: Typed::new(),
            focus: Part::Password, under: Part::Nothing, visible: false, problem: None, said: String::new(), saying: Swing::still(false), says: false, shaken: None, aside: 0, ghost: 0,
            pad: false, padding: Swing::still(false), filling: Swing::still(false), resting: Swing::still(true), wrong: false, full: false, glad: None, bump: 0, blink: true,
            waiting: None, welcome: false, menu: false, asking: None, touched: time::now(), turn: None, arc: Bow::REST, frozen: None, ready: now };
        lock.choose(chosen);
        self.lock = Some(lock);
        self.forget_shows();
        self.damage(self.all());
        let old = way.as_mut().and_then(|way| way.old.take());
        self.passage = way;
        if !old.is_some_and(|old| self.lock.as_mut().is_some_and(|lock| lock.take_over(*old))) {
            self.prepare_lock();
        }
    }
    pub fn unlock(&mut self) {
        if let Some(mut lock) = self.lock.take() {
            (self.minute, self.windows_key) = (0, None);
            crate::alarm::hide(false);
            self.forget_shows();
            self.send(self.active, EVENT_ACTIVE, 1, 0);
            self.damage(self.all());
            self.look();
            self.passage = if lock.ready { self.pass(true) } else { None };
            if let Some(way) = &mut self.passage {
                lock.leave();
                way.old = Some(Box::new(lock));
            }
        }
    }
    /// Gehört dieses Programm jemand anderem als dem, der hier sitzt?
    pub fn is_away(&self, program: &Program) -> bool {
        program.seat != self.session
    }
    /// Bekommt dieser Desktop gerade die Eingaben?
    pub fn is_shown(&self, desk: &Desk, program: &Program) -> bool {
        self.lock.is_none() && desk.is_first() && !self.is_away(program)
    }
    /// Sind seine Fenster gerade nicht zu sehen?
    pub fn hides(&self, owner: &Owner) -> bool {
        self.is_away(&owner.program) || !owner.desk.is_first()
    }
    /// Von jetzt an sind nur noch die Fenster dieses Benutzers zu sehen.
    pub fn change_session(&mut self, id: u32) {
        self.session = id;
        // Die Agenten des anderen gehen niemanden mehr etwas an.
        self.agents.clear();
        control::want();
        for at in 0..self.windows.len() {
            self.windows[at].away = self.windows[at].owner.as_ref().is_some_and(|owner| self.hides(owner));
        }
        for at in 0..self.windows.len() {
            self.take_guests_along(self.windows[at].id);
        }
        // Die Konsole bleibt zu, bis er sie öffnet.
        self.windows.iter_mut().filter(|w| w.owner.is_none()).for_each(|w| w.style &= !(VISIBLE | MINIMIZED));
        self.drop_messages();
        self.forget_icons();
        self.active = 0;
        self.activate_next(0);
        // Von hier an gilt, was sich dieser Benutzer eingerichtet hat. Bis das geladen ist, steht alles auf Anfang.
        (self.look_of_lock, self.lock_picture) = (LockLook::FIRST, None);
        self.shows = Default::default();
        self.fit_lock_pictures();
        self.forget_day();
        self.recolor(None);
        (self.energy.plan, self.energy.button) = (super::energy::Plan::FIRST, nt::energy::BUTTON_ASK);
        self.set_bar(super::bar::Look::default());
        self.set_dock(super::dock::Set::default());
        self.caret = Default::default();
        self.reset_console();
        self.reset_dock();
        self.forget_start();
        let scale = Scale::new(recommended(&self.screen));
        let percents = core::mem::take(&mut self.percents);
        if scale != self.scale || percents != self.percents {
            let _ = self.rescale(scale);
        }
        let (width, height) = real_size(&self.screen);
        self.own_wallpaper = false;
        if let Some(image) = &mut self.wallpaper {
            grafik::wallpaper(&mut Canvas::new(image), width, height, &grafik::RINGS[0]);
        }
        (self.evening, self.coming, self.scene) = (None, None, None);
        self.others.iter_mut().for_each(|other| (other.wallpaper, other.evening, other.scene) = (None, None, None));
        self.fit_wallpapers();
        self.panes.clear();
        self.tell_backdrops();
        self.damage(self.all());
    }
    fn refuse(&mut self, status: Status) {
        let Some(lock) = &mut self.lock else { return };
        lock.waiting = None;
        let dots = if lock.visible { 0 } else { lock.password.get().len() };
        lock.drop_password();
        (lock.shaken, lock.ghost) = (Some(time::now()), dots);
        lock.focus = Part::Password;
        lock.touched = time::now();
        lock.wrong = true;
        let pin = lock.way == Way::Pin;
        lock.problem = Some(match status {
            Status::NO_SUCH_LOGON_SESSION if pin => {
                // Seit gesperrt ist, hat jemand sie entfernt.
                let chosen = lock.chosen;
                lock.people.iter_mut().skip(chosen).take(1).for_each(|person| person.pin = Some(false));
                lock.choose(chosen);
                "Die PIN gilt erst wieder nach dem Kennwort.".into()
            }
            Status::WRONG_PASSWORD | Status::NO_SUCH_USER if lock.named && pin => "Name oder PIN stimmt nicht.".into(),
            Status::WRONG_PASSWORD | Status::NO_SUCH_USER if pin => "Falsche PIN. Versuch es noch einmal.".into(),
            Status::WRONG_PASSWORD | Status::NO_SUCH_USER if lock.named => "Name oder Kennwort stimmt nicht.".into(),
            Status::WRONG_PASSWORD | Status::NO_SUCH_USER => "Falsches Kennwort. Versuch es noch einmal.".into(),
            Status::ACCOUNT_LOCKED_OUT => "Zu viele Versuche. Warte kurz und versuch es dann noch einmal.".into(),
            status => alloc::format!("Anmelden geht gerade nicht: {}", status.text()),
        });
        self.damage_login();
    }

    /// Fläche eines Bildschirms ab seiner eigenen Ecke
    fn room_on(&self, at: usize) -> Rect {
        let area = self.area_on(at);
        Rect::new(0, 0, area.width(), area.height())
    }
    /// Der Bildschirm mit dem Anmelden
    fn lock_at(&self) -> usize {
        self.lock.as_ref().map_or(0, |lock| lock.at)
    }
    fn lock_room(&self) -> Rect {
        self.room_on(self.lock_at())
    }
    /// Zeichnet dort neu, wo das Anmelden steht. `area` zählt ab der Ecke dieses Bildschirms.
    fn damage_login_part(&mut self, area: Rect) {
        let screen = self.area_on(self.lock_at());
        self.damage(area.moved(screen.left, screen.top).meet(&screen));
    }
    fn damage_login(&mut self) {
        self.damage(self.area_on(self.lock_at()));
    }
    /// Ein eigenes Bild gibt es in der Größe des ersten Bildschirms, die anderen bekommen es gestreckt.
    pub fn fit_lock_pictures(&mut self) {
        for other in &mut self.others {
            other.lock_picture = self.lock_picture.as_ref().and_then(|own| {
                let mut image = Surface::new(other.size.0, other.size.1, 0)?;
                paint::stretch(own, &mut image);
                Some(image)
            });
        }
    }
    /// Zeile des Hintergrunds, ab der Ecke dieses Bildschirms
    fn lock_back(&self, at: usize, y: i32, first: i32, row: &mut [Color]) {
        let look = &self.look_of_lock;
        let other = at.checked_sub(1).and_then(|at| self.others.get(at));
        if let Some(image) = other.map_or(&self.lock_picture, |other| &other.lock_picture) {
            super::screens::copy_row(image, y, first, row);
        } else if look.flags & LOCK_SKY != 0 {
            row.fill(sky(look.sky, y, self.real_on(at).1));
        } else {
            // Der Hintergrund des Schreibtischs ist dann schon dunkel.
            return self.wallpaper_on(at, y, first, row);
        }
        grafik::shade::darken(row, self.day.picture);
    }
    /// Zeichnet jeden Hintergrund einmal weich und sieht nach, ob er hell ist.
    pub fn prepare_lock(&mut self) {
        if self.lock.as_ref().is_some_and(|lock| lock.frozen.is_some()) {
            return;
        }
        if !self.lock.as_ref().is_some_and(|lock| lock.ready) {
            return self.damage(self.all());
        }
        let views = (0..self.count_screens()).map(|at| {
            let (width, height) = self.real_on(at);
            let mut view = View { light: true, ..View::default() };
            if let Some(mut image) = Surface::new(width, height, 0) {
                for y in 0..height {
                    self.lock_back(at, y, 0, image.row(y));
                }
                // Gefragt ist die Stelle, an der die Schrift steht.
                let scale = self.scale_on(at);
                let clock = scale.rect(&self.places(at, Stand::all(0)).clock);
                let login = self.scene(at, Stand::all(1024), |scene| scene.written());
                view.light = grafik::is_light(&image, &clock.join(&scale.rect(&login)));
                view.soft = Soft::new(&image);
            }
            view
        }).collect();
        if let Some(lock) = &mut self.lock {
            lock.views = views;
        }
        self.damage(self.all());
    }
    /// Andere Bildschirme als eben: Alles, was an ihrer Größe hing, muss neu.
    pub fn rearrange_lock(&mut self) {
        let at = self.screen_at(self.pointer).unwrap_or(0);
        if let Some(lock) = &mut self.lock {
            lock.at = at;
            lock.views.clear();
            // Stellen und Größen sind andere, unterwegs ist da nichts mehr.
            lock.moves.clear();
            lock.frozen = None;
            self.prepare_lock();
        }
    }
    /// Öffnet das Anmelden ohne Übergang.
    #[cfg(feature = "selftest")]
    pub fn show_login(&mut self) {
        self.open_lock(true);
        self.finish_lock();
    }
    /// Jede Bewegung ist am Ziel.
    #[cfg(feature = "selftest")]
    pub fn finish_lock(&mut self) {
        self.finish_passage();
        self.animate_lock();
        if let Some(lock) = &mut self.lock {
            lock.turn = lock.turn.filter(|turn| turn.0 == Turn::Waits);
            lock.turn_ring(time::now(), true);
            lock.padding.finish();
            lock.moves.iter_mut().for_each(|moves| moves.all().for_each(Swing::finish));
            lock.saying.finish();
            (lock.shaken, lock.aside, lock.ghost) = (None, 0, 0);
        }
        self.damage(self.all());
    }
    /// Auf welchen Bildschirmen etwas anderes zu sehen ist als nur die Uhr
    #[cfg(feature = "selftest")]
    pub fn login_stands(&self) -> Vec<bool> {
        self.lock.iter().flat_map(|lock| lock.moves.iter().map(|moves| moves.stand() != Stand::all(0))).collect()
    }
    /// Alles, was man beim Anmelden anklicken kann, auf seinem Bildschirm
    #[cfg(feature = "selftest")]
    pub fn login_area(&self) -> Rect {
        let screen = self.area_on(self.lock_at());
        self.lock_parts().into_iter().fold(Rect::default(), |all, part| all.join(&part.1)).moved(screen.left, screen.top)
    }
    /// Das Anmelden zieht dorthin um, wo die Maus ist. Es kommt dort neu, und auf dem alten Bildschirm geht es weg, siehe `move_lock`.
    fn follow_pointer(&mut self) {
        let at = self.screen_at(self.pointer).unwrap_or(0);
        if self.lock_at() == at {
            return;
        }
        self.damage_login();
        if let Some(lock) = &mut self.lock {
            (lock.at, lock.under) = (at, Part::Nothing);
        }
        self.damage_login();
    }

    /// Bild des Sperrbilds zu diesem Stand, ohne die Teile zum Anklicken
    fn scene<T>(&self, at: usize, part: Stand, work: impl FnOnce(&Scene) -> T) -> T {
        let (clock, date) = (self.clock_text(), self.date_text());
        // Nur beim Anmelden läuft die Farbe, auf den anderen steht sie. Beim Sperren kommt sie überall so an.
        let arc = self.lock.as_ref().filter(|lock| lock.at == at || matches!(lock.turn, Some((Turn::Locks { .. }, _)))).map_or(Bow::REST, |lock| lock.timer.arc(lock.arc, part));
        let look = self.lock.as_ref().and_then(|lock| lock.frozen.as_ref()).map_or(&self.look_of_lock, |frozen| &frozen.0);
        let room = self.room_on(at);
        work(&Scene { look, size: (room.right, room.bottom), scale: self.scale_on(at), clock: &clock, date: &date, arc, part, crew: self.crew() })
    }
    /// Wer beim Anmelden dasteht
    fn crew(&self) -> Crew {
        let Some(lock) = &self.lock else { return Crew::default() };
        if lock.named {
            return Crew { name: BOLD.width("Anmelden", scene::NAME), named: true, below: lock.below(), ..Crew::default() };
        }
        let name = lock.people.get(lock.chosen).map_or("", |person| &person.name);
        let all = accounts::shows_all() || lock.everyone;
        let others = lock.people.len() as i32 - 1;
        Crew { name: BOLD.width(name, scene::NAME), named: false, others: if all { others } else { 0 }, else_wide: if all || others < 1 { 0 } else { NORMAL.width(ELSE, 16) + 12 }, below: lock.below() }
    }
    pub fn places(&self, at: usize, part: Stand) -> Places {
        self.scene(at, part, |scene| scene.places())
    }
    /// Wie `stale`. Fängt seit `shown` gerade eine neue Minute an, darf die Uhr anders dastehen, aber sonst nichts.
    #[cfg(feature = "selftest")]
    pub fn stale_lock(&mut self, shown: &mut String) -> Option<(Rect, Color, Color)> {
        let at = self.lock_at();
        let stale = self.stale(&self.all());
        let clock = self.places(at, self.lock.as_ref().map_or(Stand::all(0), |lock| lock.stand_on(at))).clock;
        let ticked = core::mem::replace(shown, self.clock_text()) != *shown;
        stale.filter(|found| !ticked || found.0.meet(&self.scale_on(at).rect(&clock.grown(8))) != found.0)
    }
    pub fn clock_text(&self) -> String {
        let twelve = self.dock.look.has(nt::option::BAR_TWELVE);
        let time = super::bar::time_text(SystemTime::now().local(), self.look_of_lock.flags & LOCK_SECONDS != 0, twelve);
        // So groß steht nur die Zeit da, ohne AM und PM.
        time.split(' ').next().unwrap_or("").into()
    }
    fn date_text(&self) -> String {
        super::calendar::long_date(SystemTime::now().local())
    }

    /// Alle Stellen, die man anklicken kann, mit ihrer Fläche ab der Ecke des Bildschirms mit dem Anmelden
    fn lock_parts(&self) -> Vec<(Part, Rect)> {
        let Some(lock) = &self.lock else { return Vec::new() };
        let mut parts = Vec::new();
        if lock.has_pad() && lock.waiting.is_none() && lock.ready && !lock.menu {
            // Er liegt über allem anderen.
            parts.extend(self.pad_keys(lock.at));
        }
        parts.push((Part::More, self.power_place()));
        if lock.menu {
            let area = self.lock_menu();
            let first = area.bottom - 6 - 2 * MENU.1;
            parts.extend((0..2).map(|i| (Part::Menu(i), Rect::sized(area.left + 6, first + i as i32 * MENU.1, MENU.0 - 12, MENU.1))));
        }
        if self.has_timer(lock) {
            parts.extend(self.timer_parts(lock.at).into_iter().map(|(tap, area)| (Part::Timer(tap), area)));
        }
        if lock.open && lock.waiting.is_none() && lock.ready {
            parts.extend(self.login_parts(lock, lock.at, if lock.problem.is_some() { 1024 } else { 0 }));
        }
        parts
    }
    /// Wo das Anmelden steht
    fn fixed(&self, at: usize) -> Fixed {
        self.scene(at, Stand::all(1024), |scene| scene.fixed())
    }
    /// Das Feld für Kennwort oder PIN
    fn field_place(&self, at: usize) -> Rect {
        let ((left, top), named) = (self.fixed(at).input, self.lock.as_ref().is_some_and(|lock| lock.named));
        Rect::sized(left, top + FIELD_DOWN[usize::from(named)], FIELD.0, FIELD.1)
    }
    /// Der Ziffernblock und die Größe seiner Tasten. Er steht rechts vom Feld, und wenn dort weniger Platz ist als links, dann links.
    fn pad_place(&self, at: usize) -> (Rect, i32) {
        let (field, room) = (self.field_place(at), self.room_on(at));
        let (side, gap, edge, away) = PAD;
        let whole = |side: i32| 3 * side + 2 * gap + 2 * edge;
        let (left, right) = (field.left - 12, room.right - field.right - 12);
        let is_right = right >= whole(side) + away || right >= left;
        let space = if is_right { right } else { left };
        let away = away.min(space - whole(side)).max(12);
        let side = ((space - away - 2 * gap - 2 * edge) / 3).min((room.bottom - 88 - 3 * gap - 2 * edge) / 4).clamp(36, side);
        let (wide, high) = (whole(side), 4 * side + 3 * gap + 2 * edge);
        let left = if is_right { field.right + away } else { field.left - away - wide };
        (Rect::sized(left, (field.bottom + 28 - high).clamp(12, (room.bottom - 76 - high).max(12)), wide, high), side)
    }
    fn pad_keys(&self, at: usize) -> impl Iterator<Item = (Part, Rect)> {
        let (area, side) = self.pad_place(at);
        (0..12).filter(|&key| key != 9).map(move |key| {
            let part = match key {
                10 => Part::Digit(0),
                11 => Part::Wipe,
                key => Part::Digit(key as u8 + 1),
            };
            (part, Rect::sized(area.left + PAD.2 + key % 3 * (side + PAD.1), area.top + PAD.2 + key / 3 * (side + PAD.1), side, side))
        })
    }
    /// Der Knopf zum Neustarten und Ausschalten
    fn power_place(&self) -> Rect {
        let (left, top) = self.fixed(self.lock_at()).power;
        Rect::sized(left, top, POWER, POWER)
    }
    /// Links davon steht das Kürzel des Tastaturlayouts, sonst rät man beim Kennwort.
    fn layout_place(&self) -> Rect {
        let (button, wide) = (self.power_place(), self.layout.map_or(0, |text| NORMAL.width(text, 15)));
        Rect::sized(button.left - 10 - wide, button.top, wide, button.height())
    }
    pub fn damage_layout(&mut self) {
        if self.lock.is_some() {
            self.damage(self.layout_place().grown(2));
        }
    }
    /// Was man beim Anmelden anklicken kann, auf diesem Bildschirm an seinem festen Platz. `said`: Wie weit ist die Meldung da, von 0 bis 1024? Sie rückt
    /// die Zeilen unter dem Feld tiefer.
    fn login_parts(&self, lock: &Lock, at: usize, said: i32) -> Vec<(Part, Rect)> {
        let (fixed, field) = (self.fixed(at), self.field_place(at));
        let mut parts = Vec::new();
        if lock.named {
            parts.push((Part::Name, Rect::sized(field.left, fixed.input.1, FIELD.0, FIELD.1)));
        }
        if self.needs_password() {
            // Der letzte im Feld ist der zum Anmelden. Geht es nach der letzten Ziffer von selbst weiter, braucht es ihn nicht.
            let go = lock.fills().is_none();
            let inside = |at: i32| Rect::sized(field.right - INSIDE.1 - INSIDE.0 - at * (INSIDE.0 + 4), field.top + INSIDE.1, INSIDE.0, INSIDE.0);
            if go {
                parts.push((Part::Go, inside(0)));
            }
            parts.push((if lock.way == Way::Pin { Part::Pad } else { Part::Eye }, inside(go.into())));
            parts.push((Part::Password, field));
        } else {
            parts.push((Part::Go, Rect::sized(field.left + (FIELD.0 - GO) / 2, field.top, GO, FIELD.1)));
        }
        let ways = lock.ways();
        if ways.len() > 1 {
            let wide = ways.iter().map(|&way| way_width(way_name(way))).sum::<i32>() + 8 * (ways.len() as i32 - 1);
            let mut left = field.left + (FIELD.0 - wide) / 2;
            for way in ways {
                let area = Rect::sized(left, field.bottom + WAYS.0 + lock.said_high() * said / 1024, way_width(way_name(way)), WAYS.1);
                left = area.right + 8;
                parts.push((Part::Way(way), area));
            }
        }
        if lock.named {
            return parts;
        }
        let (left, first) = fixed.list;
        if accounts::shows_all() || lock.everyone {
            let others = (0..lock.people.len()).filter(|&at| at != lock.chosen);
            parts.extend((0..fixed.rows).zip(others).map(|(row, at)| (Part::Person(at), Rect::sized(left - 6, first + ROW * row + 2, fixed.wide, 56))));
        } else if lock.people.len() > 1 {
            parts.push((Part::Else, Rect::sized(left, first, NORMAL.width(ELSE, 16) + 12, 36)));
        }
        parts
    }
    fn needs_password(&self) -> bool {
        self.lock.as_ref().is_some_and(|lock| lock.named || lock.people.get(lock.chosen).is_none_or(|person| person.secret))
    }
    fn lock_menu(&self) -> Rect {
        let height = 12 + 2 * MENU.1 + if self.lock.as_ref().is_some_and(|lock| lock.asking.is_some()) { 62 } else { 0 };
        // Über dem Knopf, und wenn dort kein Platz ist, darunter
        let (room, button) = (self.lock_room(), self.power_place());
        let top = if button.top - 8 - height >= 12 { button.top - 8 - height } else { button.bottom + 8 };
        Rect::sized((button.right - MENU.0).clamp(12, (room.right - MENU.0 - 12).max(12)), top, MENU.0, height)
    }

    pub fn lock_mouse(&mut self, buttons: u8) {
        let pressed = buttons & !self.buttons & 1 != 0;
        self.buttons = buttons;
        self.follow_pointer();
        let screen = self.area_on(self.lock_at());
        let x = self.pointer.0 - screen.left;
        let (parts, shift) = (self.lock_parts(), self.has_shift());
        let part = self.point_lock();
        if pressed {
            self.press_lock(part);
        }
        for (field, area) in parts {
            let Some((typed, place)) = self.lock.as_mut().and_then(|lock| lock.field(field, &area)) else { continue };
            if pressed && field == part {
                typed.press(x, &place, shift);
            } else if buttons & 1 == 0 {
                typed.release();
                continue;
            } else if !typed.drag(x, &place) {
                continue;
            }
            self.damage_lock();
        }
    }
    /// Sieht nach, worauf die Maus zeigt.
    fn point_lock(&mut self) -> Part {
        let screen = self.area_on(self.lock_at());
        let (x, y) = (self.pointer.0 - screen.left, self.pointer.1 - screen.top);
        let part = self.lock_parts().into_iter().find(|(_, area)| area.contains(x, y)).map_or(Part::Nothing, |found| found.0);
        if let Some(lock) = self.lock.as_mut().filter(|lock| lock.under != part) {
            let old = core::mem::replace(&mut lock.under, part);
            if matches!(old, Part::Timer(_)) || matches!(part, Part::Timer(_)) {
                let at = self.lock_at();
                self.timer_parts(at).into_iter().for_each(|(_, area)| self.damage_login_part(area.grown(2)));
            }
            self.damage_lock();
            // Über einem Feld sieht sie anders aus.
            self.damage(grafik::pointer_area(self.pointer));
        }
        part
    }
    fn press_lock(&mut self, part: Part) {
        let Some(lock) = &mut self.lock else { return };
        lock.touched = time::now();
        let had_menu = core::mem::take(&mut lock.menu);
        match part {
            Part::More => lock.menu = !had_menu,
            Part::Menu(at) => match (lock.asking.take(), at) {
                (Some(_), 0) => power::answer(true),
                (Some(_), _) => power::answer(false),
                (None, at) => start::wish(at),
            },
            Part::Name | Part::Password => lock.focus = part,
            Part::Eye => {
                lock.visible = !lock.visible;
                lock.focus = Part::Password;
            }
            Part::Go => return self.submit(),
            Part::Pad => {
                lock.pad = !lock.pad;
                lock.focus = Part::Password;
            }
            Part::Digit(_) | Part::Wipe => {
                let (code, c) = if let Part::Digit(digit) = part { (b'0' + digit, Some(char::from(b'0' + digit))) } else { (8, None) };
                lock.focus = Part::Password;
                let key = Key { code, scan: 0, extended: false, down: true, c, dead: None };
                if lock.password.key(&key, &Keyboard::default(), Clip::Nothing) == Did::Changed && lock.typed() {
                    return self.submit();
                }
                return self.damage_lock();
            }
            Part::Way(way) => {
                if way != lock.way {
                    lock.drop_password();
                    (lock.way, lock.problem, lock.visible) = (way, None, false);
                }
                lock.focus = Part::Password;
            }
            Part::Person(at) => {
                lock.choose(at);
                (lock.problem, lock.visible, lock.focus) = (None, false, Part::Password);
                lock.drop_password();
            }
            Part::Else => lock.everyone = true,
            Part::Timer(tap) => return self.tap_timer(tap),
            Part::Nothing if !had_menu => return self.open_lock(true),
            Part::Nothing => {}
        }
        self.damage_login();
    }
    /// Das Menü unten rechts, für die Ein/Aus-Taste am Gehäuse
    pub fn open_power_on_lock(&mut self) {
        self.open_lock(true);
        if let Some(lock) = self.lock.as_mut().filter(|lock| lock.ready && lock.waiting.is_none()) {
            (lock.menu, lock.touched) = (true, time::now());
        }
        self.damage_login();
    }
    fn open_lock(&mut self, open: bool) {
        let Some(lock) = &mut self.lock else { return };
        if lock.open != open && lock.ready && lock.waiting.is_none() {
            // Los geht es in `move_lock`.
            lock.open = open;
            if !open {
                lock.drop_password();
                lock.name.clear();
                lock.clip.clear();
                (lock.problem, lock.visible) = (None, false);
            } else if !lock.moves.iter().any(|moves| moves.piece(LIST).1 > 0) {
                // Erst jetzt, sonst sähe man die Liste beim Weggehen noch umspringen.
                lock.everyone = false;
            }
            lock.focus = if lock.named && lock.name.is_empty() { Part::Name } else { Part::Password };
        }
        self.damage_login();
    }
    fn submit(&mut self) {
        let Some(lock) = &mut self.lock else { return };
        if lock.waiting.is_some() || !lock.open {
            return;
        }
        // Was hier steht, prüft gleich `serve`, ohne dass das Bild stehen bleibt.
        // Weniger Ziffern sind nicht falsch, sondern noch nicht fertig.
        if lock.fills().is_some_and(|most| lock.password.get().len() < most) {
            return;
        }
        let least = if lock.fills().is_some() { LEAST_FULL } else { LEAST };
        let id = if lock.named { lock.name.with(accounts::by_name) } else { lock.people.get(lock.chosen).map(|person| person.id) };
        (lock.waiting, lock.problem, lock.menu) = (Some(time::now()), None, false);
        *REQUEST.lock() = Some(Request { id, way: lock.way, named: lock.named, password: lock.password.copy(), least });
        REQUESTED.signal();
        self.damage_login();
    }
    pub fn lock_key(&mut self, key: Key, keyboard: &Keyboard) {
        // Mit gehaltener Windows-Taste wird nichts getippt, auch nicht, wenn das L sich wiederholt.
        if matches!(key.code, 0x5b | 0x5c) {
            self.windows_key = key.down.then_some(false);
            return;
        }
        let held = self.windows_key.is_some();
        let Some(lock) = &mut self.lock else { return };
        if held || !key.down || !lock.ready || lock.waiting.is_some() {
            return;
        }
        // Umschalt, Strg, Alt, Feststelltaste und Windows allein tun nichts.
        if matches!(key.code, 0x10..=0x12 | 0x14 | 0xa0..=0xa5) {
            return self.damage_lock();
        }
        lock.touched = time::now();
        let typed = key.c.filter(|c| !c.is_control() && (!keyboard.alt || keyboard.alt_gr) && (!keyboard.control || keyboard.alt_gr));
        if !lock.open {
            self.open_lock(true);
            // Wer gleich lostippt, verliert den ersten Buchstaben nicht.
            if typed.is_none_or(|c| c == ' ') {
                return;
            }
        }
        let parts: Vec<Part> = self.lock_parts().into_iter().map(|part| part.0).collect();
        let Some(lock) = &mut self.lock else { return };
        let focus = lock.focus;
        match key.code {
            0x1b if lock.menu => (lock.menu, lock.asking) = (false, None),
            0x1b => return self.open_lock(false),
            0x09 => {
                let order = |part: &Part| match part {
                    Part::Name => 0,
                    Part::Password => 1,
                    Part::Eye | Part::Pad => 2,
                    Part::Go => 3,
                    Part::Way(way) => 4 + usize::from(*way == Way::Password),
                    Part::Person(at) => 6 + at,
                    Part::Else => 100,
                    Part::More => 101,
                    Part::Menu(at) => 102 + at,
                    Part::Digit(_) | Part::Wipe | Part::Timer(_) | Part::Nothing => 200,
                };
                // Die Ziffern tippt, wer eine Tastatur hat, gleich selbst.
                let mut sorted = parts;
                sorted.retain(|part| order(part) < 200);
                sorted.sort_unstable_by_key(order);
                let at = sorted.iter().position(|&part| part == lock.focus).unwrap_or(0);
                let step = if keyboard.shift.contains(&true) { sorted.len() - 1 } else { 1 };
                lock.focus = sorted[(at + step) % sorted.len()];
            }
            0x0d => match lock.focus {
                Part::Name if lock.password.is_empty() => lock.focus = Part::Password,
                Part::Name | Part::Password => return self.submit(),
                part => return self.press_lock(part),
            },
            _ => {
                if !matches!(focus, Part::Name | Part::Password) {
                    match typed {
                        Some(' ') => return self.press_lock(focus),
                        // Wer lostippt, meint das Kennwort.
                        None if key.code != 0x08 => return,
                        _ => lock.focus = Part::Password,
                    }
                }
                let field = if focus == Part::Name { &mut lock.name } else { &mut lock.password };
                match field.key(&key, keyboard, Clip::Own(&mut lock.clip)) {
                    Did::Nothing => return,
                    Did::Moved => {}
                    Did::Changed => if lock.typed() {
                        return self.submit();
                    },
                }
            }
        }
        self.damage_lock();
    }
    /// Dort steht das Anmelden, auch während es kommt und wackelt: in der Mitte und die Liste.
    fn login_room(&self, at: usize) -> [Rect; 2] {
        let (fixed, [person, input, list, _]) = self.scene(at, Stand::all(1024), |scene| {
            let fixed = scene.fixed();
            let areas = scene.areas(&fixed);
            (fixed, areas)
        });
        // Die Begrüßung ist breiter als der Name.
        let person = Rect::new(person.left.min(fixed.person.0 + (fixed.face - fixed.name) / 2), person.top, person.right.max(fixed.person.0 + (fixed.face + fixed.name) / 2), person.bottom);
        let mut middle = person.join(&input);
        if self.lock.as_ref().is_some_and(|lock| lock.pad || lock.padding.part() > 0) {
            middle = middle.join(&self.pad_place(at).0.grown(SHADOW));
        }
        let lower = |area: Rect| Rect { bottom: area.bottom + RISE, ..area.grown(24) };
        [lower(middle), if list.is_empty() { list } else { lower(list) }]
    }
    /// Ohne den Ring und das ganze Bild neu zu zeichnen: die Anmeldung und das Menü unten rechts
    fn damage_lock(&mut self) {
        self.login_room(self.lock_at()).into_iter().for_each(|area| self.damage_login_part(area));
        self.damage_login_part(self.lock_menu().grown(SHADOW).join(&self.power_place().grown(6)));
    }
    /// Bringt alles auf den Stand von jetzt. Nur hier ändert es sich, so passt in einem Bild alles zusammen. `true`: Es geht noch weiter.
    fn move_lock(&mut self, now: u64) -> bool {
        let (count, calm) = (self.count_screens(), self.is_calm());
        let Some(lock) = &mut self.lock else { return false };
        let (open, at) = (lock.open, lock.at);
        let known = lock.moves.len();
        for screen in known..count {
            lock.moves.push(Moves::still(open && screen == at));
        }
        let (mut moving, mut changed) = (false, Vec::new());
        for (screen, moves) in lock.moves.iter_mut().enumerate() {
            let before = (moves.stand(), moves.parts());
            if moves.open != (open && screen == at) {
                moves.send(!moves.open, now);
            }
            for swing in moves.all() {
                swing.advance(now);
                if calm {
                    swing.finish();
                }
                moving |= swing.is_moving();
            }
            moves.timer.advance(now);
            if calm {
                moves.timer.finish();
            }
            moving |= moves.timer.is_moving();
            // Neue stehen gleich am Ziel, gezeichnet war bis dahin der Anfang.
            changed.push((screen >= known && moves.open || moves.stand() != before.0, moves.parts() != before.1));
        }
        let before = (lock.saying.part(), lock.aside, lock.ghost, lock.padding.part());
        let pad = lock.has_pad();
        lock.padding.aim(if pad { 1024 } else { 0 }, if pad { swing::Way::Spring(150, 78) } else { swing::Way::Slowing(140) }, now);
        lock.padding.advance(now);
        if lock.says != lock.problem.is_some() {
            lock.says = !lock.says;
            let way = if lock.says { swing::Way::Spring(180, 70) } else { swing::Way::Slowing(100) };
            lock.saying.send(lock.says, way, 0, now);
        }
        if let Some(problem) = lock.problem.as_ref().filter(|&problem| *problem != lock.said) {
            lock.said = problem.clone();
        }
        lock.saying.advance(now);
        if calm {
            lock.saying.finish();
            lock.padding.finish();
            lock.shaken = None;
        }
        let past = lock.shaken.map(|since| now.saturating_sub(since) / MILLISECOND);
        lock.aside = past.and_then(|past| shake(past, SHAKE)).unwrap_or(0);
        if past.is_none_or(|past| past >= GHOST) {
            lock.ghost = 0;
        }
        if past.is_some_and(|past| shake(past, SHAKE).is_none()) {
            lock.shaken = None;
        }
        moving |= lock.saying.is_moving() || lock.padding.is_moving() || lock.shaken.is_some();
        if (lock.saying.part(), lock.aside, lock.ghost, lock.padding.part()) != before {
            changed[at].1 = true;
        }
        for (screen, (scene, login)) in changed.into_iter().enumerate().take(count) {
            let area = self.area_on(screen);
            if scene {
                self.damage(area);
            } else if login {
                self.login_room(screen).into_iter().for_each(|room| self.damage(room.moved(area.left, area.top).meet(&area)));
            }
        }
        moving
    }
    /// Liefert, wann das nächste Bild fällig ist.
    pub fn animate_lock(&mut self) -> Option<u64> {
        let lock = self.lock.as_ref()?;
        let now = time::now();
        if lock.open && lock.waiting.is_none() && now > lock.touched + LEFT_ALONE {
            self.open_lock(false);
        }
        let timers = self.animate_timers(now);
        let moving = self.move_lock(now);
        // Auch ohne dass die Maus sich bewegt, liegt jetzt vielleicht ein Feld unter ihr.
        self.point_lock();
        let calm = self.is_calm();
        let lock = self.lock.as_mut()?;
        let before = lock.arc;
        let turning = lock.turn_ring(now, calm) || lock.arc != before;
        let (ready, at) = (lock.ready, lock.at);
        // Die Schreibstelle steht beim Tippen still und blinkt danach.
        let blinks = now.saturating_sub(lock.touched) / BLINK;
        let shown = calm || !lock.open || lock.waiting.is_some() || blinks % 2 == 0;
        let steady = calm || !lock.open || lock.waiting.is_some();
        let turned = core::mem::replace(&mut lock.blink, shown) != shown;
        let next_blink = lock.touched + (blinks + 1) * BLINK;
        if turned {
            let field = self.field_place(at);
            self.damage_login_part(field.join(&field.moved(0, -FIELD_DOWN[1])));
        }
        if !ready {
            self.damage(self.all());
            return Some(now + SECOND / 60);
        }
        let stands: Vec<Stand> = (0..self.count_screens()).map(|screen| self.lock.as_ref().map_or(Stand::all(0), |lock| lock.stand_on(screen))).collect();
        if turning {
            match self.places(at, stands[at]).ring {
                Some(ring) => self.damage_login_part(self.scale_on(at).around(&ring.area()).grown(if self.look_of_lock.flags & LOCK_COUNT != 0 { COUNT } else { 0 })),
                None => self.damage_lock(),
            }
        }
        if turning || moving {
            return Some(now + SECOND / 60);
        }
        let lock = self.lock.as_ref()?;
        let mut next = lock.touched + LEFT_ALONE + MILLISECOND;
        // Die nächste Sekunde eines Timers. Alles andere ist hier vielleicht schon vorbei.
        if let Some(timers) = timers {
            next = if next > now { next.min(timers) } else { timers };
        }
        if !steady {
            next = next.min(next_blink);
        }
        if self.look_of_lock.flags & LOCK_SECONDS != 0 {
            for (screen, stand) in stands.into_iter().enumerate() {
                let (places, area) = (self.places(screen, stand), self.area_on(screen));
                self.damage(places.clock.grown(places.clock_size / 4).moved(area.left, area.top).meet(&area));
            }
            next = next.min(now + SECOND - SystemTime::now().0 % 10_000_000 * 100);
        }
        lock_later(next, now)
    }

    /// Merkt sich den Grund, sobald sich an ihm nichts mehr bewegt.
    pub fn keep_ground(&mut self) {
        for at in 0..self.count_screens() {
            let Some(lock) = self.lock.as_ref().filter(|lock| lock.ready) else { return };
            let Some(view) = lock.views.get(at) else { return };
            let (part, light) = (ground_of(lock.stand_on(at)), view.light);
            if part != Stand::all(1024) && (Stand { timer: 0, ..part } != Stand::all(0) || !matches!(part.timer, 0 | 1024)) || view.base.as_ref().is_some_and(|base| base.0 == part) {
                continue;
            }
            let (width, height) = self.real_on(at);
            // Ohne den Speicher dafür wird jedes Mal neu gezeichnet.
            let Some(mut image) = Surface::new(width, height, 0) else { return };
            image.set_scale(self.scale_on(at));
            self.lock_ground(&mut Canvas::new(&mut image), at, light, part);
            if let Some(view) = self.lock.as_mut().and_then(|lock| lock.views.get_mut(at)) {
                view.base = Some((part, image));
            }
        }
    }
    /// Hintergrund und Schleier
    fn lock_ground(&self, canvas: &mut Canvas, at: usize, light: bool, part: Stand) {
        canvas.rows(&self.room_on(at), |y, first, row| self.lock_back(at, y, first, row));
        self.scene(at, part, |scene| scene.veil(canvas, light));
    }
    /// Hintergrund und Schleier, wie sie für jetzt gemerkt sind
    pub fn lock_base(&self, at: usize) -> Option<&Surface> {
        let lock = self.lock.as_ref()?;
        let (of, image) = lock.views.get(at)?.base.as_ref()?;
        (*of == ground_of(lock.stand_on(at))).then_some(image)
    }
    /// Dasselbe, wenn es geht aus dem Gemerkten
    pub fn lock_ground_into(&self, canvas: &mut Canvas, at: usize) {
        let Some((lock, view)) = self.lock.as_ref().and_then(|lock| Some((lock, lock.views.get(at)?))) else { return };
        let part = lock.stand_on(at);
        match &view.base {
            Some((of, image)) if *of == ground_of(part) => canvas.rows(&self.room_on(at), |y, first, row| super::screens::copy_row(image, y, first, row)),
            _ => self.lock_ground(canvas, at, view.light, part),
        }
    }
    /// Das Sperrbild eines Bildschirms. Der Ursprung von `canvas` ist seine Ecke.
    pub fn lock_into(&self, canvas: &mut Canvas, cache: &mut TextCache, at: usize) {
        let Some(lock) = &self.lock else { return };
        let area = self.room_on(at);
        let Some(view) = lock.views.get(at).filter(|_| lock.ready) else {
            canvas.fill(&area, 0x16151a);
            if lock.at == at {
                grafik::loading(canvas, area.right / 2 - 48, area.bottom / 2 - 48, 96, 0xffffff, time::now() / MILLISECOND);
            }
            return;
        };
        let (places, light) = (self.places(at, lock.stand_on(at)), view.light);
        self.lock_ground_into(canvas, at);
        self.shows_into(canvas, at);
        if let (Some(ring), Some(soft)) = (places.ring, &view.soft) {
            // Ohne Ring im Sperrbild kommt er nur für den Timer.
            let own = self.look_of_lock.flags & LOCK_RING != 0 || lock.stand_on(at).ring > 0;
            ring.draw(canvas, soft, light, if own { 255 } else { faded(lock.stand_on(at).timer) as u32 });
        }
        self.lock_front(canvas, cache, at, &[(255, 0); 4]);
    }
    /// Uhr, Anmelden und der Knopf zum Ausschalten. `pieces` sagt, wie viel davon noch da ist, siehe `passage::View`.
    pub fn lock_front(&self, canvas: &mut Canvas, cache: &mut TextCache, at: usize, pieces: &[(u32, i64); 4]) {
        let Some(lock) = &self.lock else { return };
        let (part, light) = (lock.stand_on(at), lock.views.get(at).is_none_or(|view| view.light));
        let (places, (ink, quiet)) = (self.places(at, part), Scene::inks(light));
        let (left, lift) = self.piece(at, pieces[passage::CLOCK]);
        {
            let canvas = &mut canvas.from(0, -lift);
            self.scene(at, part, |scene| {
                let [clock, date] = scene.shown();
                fading(canvas, clock * left / 255, &places.clock.grown(places.clock_size), |canvas| scene.clock(canvas, cache, light));
                fading(canvas, date * left / 255, &scene.date_area().grown(places.date_size), |canvas| scene.date(canvas, cache, light));
            });
            self.timers_into(canvas, cache, lock, at, light, left);
            // Ausschalten geht von dort, wo auch das Anmelden ist.
            if lock.at == at {
                let around = self.power_place().join(&if lock.menu { self.lock_menu() } else { Rect::default() }).grown(SHADOW);
                fading(canvas, left, &around, |canvas| self.more_into(canvas, cache, lock, light, ink));
            }
        }
        if let Some(moves) = lock.moves.get(at) {
            self.login_into(canvas, cache, lock, moves, at, ink, quiet, pieces);
        }
    }
    /// Deckkraft bis 255 und wie viele Punkte höher
    fn piece(&self, at: usize, (alpha, lift): (u32, i64)) -> (i32, i32) {
        (alpha as i32, ((lift * i64::from(self.room_on(at).height()) / 1080 + passage::ONE / 2) >> 16) as i32)
    }
    /// Bild, Name, Feld und jede Zeile darunter kommen einzeln. Angeklickt werden sie an ihrem festen Platz.
    #[allow(clippy::too_many_arguments)]
    fn login_into(&self, canvas: &mut Canvas, cache: &mut TextCache, lock: &Lock, moves: &Moves, at: usize, ink: Color, quiet: Color, pieces: &[(u32, i64); 4]) {
        let (fixed, room, field) = (self.fixed(at), self.room_on(at), self.field_place(at));
        let view = lock.views.get(at);
        let (light, soft) = (view.is_none_or(|view| view.light), view.and_then(|view| view.soft.as_ref()));
        let accent = lock.frozen.as_ref().map_or(self.tint, |frozen| frozen.1).map_or(ACCENT, grafik::readable);
        let piece = |one: usize| {
            let (rise, amount) = moves.piece(one);
            let (left, lift) = self.piece(at, pieces[match one {
                FACE | NAME => passage::FACE,
                INPUT => passage::FIELD,
                _ => passage::LIST,
            }]);
            (rise - lift, amount * left / 255)
        };
        // Eine Zeile in der Mitte unter dem Bild. Steht es weit am Rand, rückt sie so weit wie nötig herein.
        let line = |canvas: &mut Canvas, cache: &mut TextCache, font: &'static grafik::Font, size: i32, (middle, top): (i32, i32), text: &str, ink: Color| {
            let wide = font.width(text, size).min(fixed.name);
            canvas.text_within(cache, font, size, (middle - wide / 2).clamp(12, (room.right - 12 - wide).max(12)), top, fixed.name, text, ink);
        };
        let middle = fixed.person.0 + fixed.face / 2;
        let below = fixed.person.1 + fixed.face + fixed.face / 6 + 8;
        let wide = |top: i32, height: i32| Rect::new(0, top, room.right, top + height);
        let welcome = lock.waiting.is_some() && lock.welcome;
        let user = welcome.then(accounts::current);
        let (id, name) = match &user {
            Some(user) => (user.id, user.name.as_str()),
            None => lock.people.get(lock.chosen).map_or((0, ""), |person| (person.id, &person.name)),
        };
        let (rise, amount) = piece(FACE);
        let part = moves.pieces[FACE].part();
        // Es wächst beim Kommen noch ein Stück, und kurz auch, wenn die PIN stimmt.
        let side = (fixed.face - fixed.face * 14 * (1024 - part) / (100 * 1024)) * (1024 + lock.bump) / 1024;
        let (left, top) = (middle - side / 2, fixed.person.1 + rise + (fixed.face - side) / 2);
        fading(canvas, amount, &Rect::sized(left, top, side, side).grown(2), |canvas| if lock.named && !welcome {
            let area = Rect::sized(left, top, side, side);
            pale(canvas, &area, side / 2, if light { 0xffffff } else { 0xe8e6ee }, if light { 200 } else { 46 });
            sign(canvas, sign::PERSON, left + side / 4, top + side / 4, side / 2, ink);
        } else {
            face(canvas, cache, (left, top), side, (id, name), light, true);
        });
        let (rise, amount) = piece(NAME);
        fading(canvas, amount, &wide(below + rise - 2, 36), |canvas| {
            let text = if welcome { greeting() } else if lock.named { "Anmelden".into() } else { String::from(name) };
            line(canvas, cache, &BOLD, scene::NAME, (middle, below + rise), &text, ink);
        });
        if welcome {
            return fading(canvas, amount, &wide(below + rise + 38, 30), |canvas| line(canvas, cache, &NORMAL, 16, (middle, below + rise + 40), LOADING, quiet));
        }
        let parts = self.login_parts(lock, at, lock.saying.part());
        let find = |wanted: Part| parts.iter().find(|part| part.0 == wanted).map(|part| part.1);
        let label = |canvas: &mut Canvas, cache: &mut TextCache, area: &Rect, text: &str| canvas.text(cache, &NORMAL, 15, area.left + 22, area.top - LABEL, text, quiet);
        if let Some(area) = find(Part::Name) {
            let area = area.moved(0, rise);
            fading(canvas, amount, &Rect { top: area.top - LABEL, ..area }.grown(2), |canvas| {
                label(canvas, cache, &area, "Benutzername");
                self.field_into(canvas, cache, lock, Part::Name, &area, (soft, light), accent);
            });
        }
        let (rise, amount) = piece(INPUT);
        let around = Rect { top: field.top - if lock.named { LABEL } else { 0 }, bottom: field.bottom + lock.below() + scene::SAID, ..field }.moved(0, rise).grown(16);
        fading(canvas, amount, &around, |canvas| {
            let moved = |part: Part| find(part).map(|area| area.moved(lock.aside, rise));
            if let Some(area) = moved(Part::Password) {
                if lock.named {
                    label(canvas, cache, &area, way_name(lock.way));
                }
                self.field_into(canvas, cache, lock, Part::Password, &area, (soft, light), accent);
            }
            for (part, strokes, on) in [(Part::Eye, sign::EYE, lock.visible), (Part::Pad, sign::PIN, lock.pad)] {
                if let Some(area) = moved(part) {
                    scene::round(canvas, &area, strokes, light, false, on || lock.under == part || lock.focus == part);
                }
            }
            for (part, area) in &parts {
                let Part::Way(way) = *part else { continue };
                let area = area.moved(0, rise);
                let lit = lock.under == *part || lock.focus == *part;
                scene::way(canvas, cache, &area, (if way == Way::Pin { sign::PIN } else { sign::KEYBOARD }, way_name(way)), (way == lock.way, lit), light, accent);
            }
            if lock.has_note() {
                let top = field.bottom + rise + WAYS.0 + lock.said_high() * lock.saying.part() / 1024;
                let lines = super::rights::wrap(FIRST_PASSWORD, NOTE.0);
                let left = field.left + (FIELD.0 - 34 - lines.iter().map(|line| NORMAL.width(line, TEXT_SIZE)).max().unwrap_or(0)) / 2;
                sign(canvas, sign::LOCK, left, top + (NOTE.1 * lines.len() as i32 - 20) / 2, 20, quiet);
                for (i, line) in lines.iter().enumerate() {
                    canvas.text(cache, &NORMAL, TEXT_SIZE, left + 34, top + NOTE.1 * i as i32, line, quiet);
                }
            }
            if let Some(area) = moved(Part::Go) {
                let lit = lock.under == Part::Go || lock.focus == Part::Go;
                if area.width() > INSIDE.0 {
                    canvas.rounded(&area, area.height() / 2, if lit { mix(accent, 0, 48) } else { accent });
                    canvas.text(cache, &BOLD, 17, area.left + (area.width() - BOLD.width("Anmelden", 17)) / 2, area.top + (area.height() - BOLD.line(17)) / 2, "Anmelden", ON_ACCENT);
                } else {
                    scene::round(canvas, &area, sign::FORWARD, light, true, lit);
                }
            }
            // Die Meldung rutscht unter dem Feld hervor und wackelt nicht mit.
            let said = lock.saying.part();
            let lines = super::rights::wrap(&lock.said, NOTE.0);
            let place = Rect::sized(field.left, field.bottom + rise + SAID_BELOW - (1024 - said) * 8 / 1024, FIELD.0, NOTE.1 * lines.len() as i32);
            fading(canvas, faded(said), &place, |canvas| for (i, line) in lines.iter().take(3).enumerate() {
                canvas.text(cache, &NORMAL, TEXT_SIZE, place.left + (FIELD.0 - NORMAL.width(line, TEXT_SIZE)) / 2, place.top + NOTE.1 * i as i32, line, if light { DANGER } else { 0xff9ba8 });
            });
        });
        let left = fixed.list.0;
        let rows = parts.iter().filter(|part| matches!(part.0, Part::Person(_) | Part::Else));
        for (i, (part, area)) in rows.enumerate() {
            let (rise, amount) = piece(LIST + i);
            let area = area.moved(0, rise);
            let lit = lock.under == *part || lock.focus == *part;
            fading(canvas, amount, &area, |canvas| match part {
                Part::Person(at) => {
                    if lit {
                        pale(canvas, &area, 14, if light { 0x5f5d66 } else { 0xffffff }, 40);
                    }
                    let accounts::Person { id, name, .. } = &lock.people[*at];
                    face(canvas, cache, (left, area.top + 4), 48, (*id, name), light, false);
                    canvas.text_within(cache, &NORMAL, 17, left + 62, area.top + (56 - NORMAL.line(17)) / 2, fixed.wide - 70, name, ink);
                }
                _ => {
                    canvas.text(cache, &NORMAL, 16, left, area.top + (area.height() - NORMAL.line(16)) / 2, ELSE, quiet);
                    if lit {
                        canvas.fill(&Rect::sized(left, area.bottom - 7, area.width() - 12, 1), quiet);
                    }
                }
            });
        }
        let (rise, amount) = piece(INPUT);
        if self.look_of_lock.flags & LOCK_COUNT != 0 {
            self.typed_into(canvas, cache, lock, at, amount);
        }
        if lock.padding.part() > 0 {
            self.pad_into(canvas, cache, lock, at, rise, amount * faded(lock.padding.part()) / 255, (soft, light), ink);
        }
    }
    /// Wie viele Ziffern schon getippt sind, an der Spitze des Rings
    fn typed_into(&self, canvas: &mut Canvas, cache: &mut TextCache, lock: &Lock, at: usize, amount: i32) {
        let count = lock.password.get().len();
        let Some(ring) = self.places(at, lock.stand_on(at)).ring else { return };
        if count == 0 || lock.fills().is_none() || lock.waiting.is_some() {
            return;
        }
        let scale = self.scale_on(at);
        let tip = grafik::around(i64::from(lock.filling.part().clamp(0, 1024)) * grafik::TURN / 1024, ring.radius.into());
        let (x, y) = (scale.from(ring.center.0 + tip.0 as i32), scale.from(ring.center.1 + tip.1 as i32));
        let area = Rect::sized(x - COUNT / 2, y - COUNT / 2, COUNT, COUNT);
        fading(canvas, amount, &area, |canvas| {
            canvas.rounded(&area, COUNT / 2, 0xffffff);
            let text = alloc::format!("{count}");
            canvas.text(cache, &BOLD, 16, x - BOLD.width(&text, 16) / 2, y - BOLD.line(16) / 2, &text, INK);
        });
    }
    /// Der Ziffernblock kommt vom Feld her.
    #[allow(clippy::too_many_arguments)]
    fn pad_into(&self, canvas: &mut Canvas, cache: &mut TextCache, lock: &Lock, at: usize, rise: i32, amount: i32, (soft, light): (Option<&Soft>, bool), ink: Color) {
        let (area, side) = self.pad_place(at);
        let from = if area.left < self.field_place(at).left { 26 } else { -26 };
        let by = (from * (1024 - lock.padding.part()) / 1024, rise);
        let area = area.moved(by.0, by.1);
        fading(canvas, amount, &area.grown(1), |canvas| {
            let tint = if light { (0xffffff, 150) } else { (0x2a2e59, 170) };
            scene::glass(canvas, soft, &area, 34 * side / PAD.0, tint, (0xffffff, if light { 220 } else { 46 }, 1));
            for (part, place) in self.pad_keys(at) {
                let place = place.moved(by.0, by.1);
                let under = lock.under == part;
                let strength = if under && self.buttons & 1 != 0 { 112 } else if under { 51 } else if part == Part::Wipe { 0 } else { 31 };
                pale(canvas, &place, side / 2, ink, if light { strength * 2 / 3 } else { strength });
                match part {
                    Part::Digit(digit) => {
                        let (text, size) = (char::from(b'0' + digit), side * 29 / PAD.0);
                        let wide = NORMAL.advance(text, size);
                        canvas.text(cache, &NORMAL, size, place.left + (side - wide) / 2, place.top + (side - NORMAL.line(size)) / 2, text.encode_utf8(&mut [0; 4]), ink);
                    }
                    _ => sign(canvas, sign::WIPE, place.left + (side - 28) / 2, place.top + (side - 28) / 2, 28, ink),
                }
            }
        });
    }
    #[allow(clippy::too_many_arguments)]
    fn field_into(&self, canvas: &mut Canvas, cache: &mut TextCache, lock: &Lock, part: Part, area: &Rect, (soft, light): (Option<&Soft>, bool), accent: Color) {
        let (focus, ink) = (lock.focus == part, Scene::inks(light).0);
        let edge = if part == Part::Password && lock.problem.is_some() { Edge::Wrong } else if focus && lock.waiting.is_none() { Edge::Focus } else { Edge::Quiet };
        scene::glass_field(canvas, soft, area, light, edge);
        let (typed, place) = (if part == Part::Name { &lock.name } else { &lock.password }, lock.place(part, area));
        let mut caret = typed.draw(canvas, cache, &place, focus, accent, ink);
        if part == Part::Password && typed.is_empty() {
            caret = super::field::dots(canvas, &place, lock.ghost, ink);
            if lock.ghost == 0 {
                let (room, text) = (lock.free_room(area), if lock.way == Way::Pin { "PIN eingeben" } else { "Kennwort eingeben" });
                let left = room.left + (room.width() - NORMAL.width(text, 17)).max(0) / 2;
                canvas.text_within(cache, &NORMAL, 17, left, area.top + (area.height() - NORMAL.line(17)) / 2, room.width(), text, mix(ink, if light { 0xffffff } else { 0x2a2e59 }, 70));
                caret = left - 7;
            }
        }
        if focus && lock.blink && lock.waiting.is_none() {
            canvas.fill(&Rect::sized(caret, area.top + 15, 2, area.height() - 30), ink);
        }
    }
    /// Drei Punkte unten rechts und das Menü darüber
    fn more_into(&self, canvas: &mut Canvas, cache: &mut TextCache, lock: &Lock, light: bool, ink: Color) {
        let button = self.power_place();
        if let Some(text) = self.layout {
            let place = self.layout_place();
            canvas.text(cache, &NORMAL, 15, place.left, place.top + (place.height() - NORMAL.line(15)) / 2, text, ink);
        }
        if lock.menu {
            canvas.field(&button, CONTROL_RADIUS, BORDER, SURFACE);
        } else if lock.under == Part::More || lock.focus == Part::More {
            pale(canvas, &button, CONTROL_RADIUS, if light { 0x5f5d66 } else { 0xffffff }, 48);
        }
        sign(canvas, sign::MORE, button.left + 10, button.top + 10, 20, if lock.menu { INK } else { ink });
        if !lock.menu {
            return;
        }
        let area = self.lock_menu();
        paint::shadow(canvas, area, WINDOW_RADIUS, 60);
        canvas.field(&area, WINDOW_RADIUS, BORDER, SURFACE);
        let rows = match lock.asking {
            Some(kind) => {
                canvas.text(cache, &BOLD, 15, area.left + 18, area.top + 16, "Es sind noch Programme offen.", INK);
                canvas.text(cache, &NORMAL, 13, area.left + 18, area.top + 38, "Ungespeichertes ist sonst weg.", MUTED);
                let now = if kind == Kind::Off { ("Trotzdem ausschalten", sign::POWER) } else { ("Trotzdem neu starten", sign::RESTART) };
                [now, ("Abbrechen", &[][..])]
            }
            None => [("Neustart", sign::RESTART), ("Ausschalten", sign::POWER)],
        };
        for (i, (text, symbol)) in rows.into_iter().enumerate() {
            let row = Rect::sized(area.left + 6, area.bottom - 6 - (2 - i as i32) * MENU.1, MENU.0 - 12, MENU.1);
            if lock.under == Part::Menu(i) || lock.focus == Part::Menu(i) {
                canvas.rounded(&row, CONTROL_RADIUS, ELEVATED);
            }
            sign(canvas, symbol, row.left + 12, row.top + 10, 20, INK);
            canvas.text(cache, &NORMAL, 15, row.left + 44, row.top + (MENU.1 - NORMAL.line(15)) / 2, text, INK);
        }
    }
    /// Beim Ausschalten sind noch Fenster offen. Wessen und welche, geht hier niemanden etwas an.
    pub fn ask_on_lock(&mut self, kind: Kind) -> bool {
        let Some(lock) = &mut self.lock else { return false };
        if lock.asking != Some(kind) {
            (lock.asking, lock.menu) = (Some(kind), true);
            self.damage_login();
        }
        true
    }
    pub fn stop_asking_on_lock(&mut self) {
        if let Some(lock) = &mut self.lock {
            if lock.asking.take().is_some() {
                lock.menu = false;
                self.damage_login();
            }
        }
    }
}
fn lock_later(next: u64, now: u64) -> Option<u64> {
    (next > now).then_some(next)
}

/// Rund, mit dem Bild des Kontos oder dem Anfangsbuchstaben. `large` ist, wer sich gerade anmeldet.
pub fn face(canvas: &mut Canvas, cache: &mut TextCache, (left, top): (i32, i32), side: i32, (id, name): (u32, &str), light: bool, large: bool) {
    let area = Rect::sized(left, top, side, side);
    let real = canvas.scale().rect(&area);
    if let Some(pixels) = accounts::face(id, real.width().max(real.height())) {
        let side = real.width().max(real.height());
        let mut path = Path::default();
        path.rounded(real, side, side);
        let canvas = &mut canvas.real();
        let mask = path.fill(&canvas.visible());
        canvas.rows(&mask.bounds, |y, first, row| {
            let cover = &mask.row(y)[(first - mask.bounds.left) as usize..];
            // Die Maske darf rechts und unten einen leeren Punkt überstehen.
            let own = &pixels[((y - real.top).min(side - 1) * side) as usize..][..side as usize][(first - real.left) as usize..];
            row.iter_mut().zip(own).zip(cover).for_each(|((pixel, &own), &cover)| *pixel = mix(*pixel, own, cover.into()));
        });
        return;
    }
    let color = match (light, large) {
        (true, true) => {
            canvas.rounded(&area, side / 2, ACCENT);
            ON_ACCENT
        }
        (false, true) => {
            canvas.rounded(&area, side / 2, 0xffffff);
            ACCENT
        }
        (true, false) => {
            canvas.field(&area, side / 2, BORDER, SURFACE);
            ACCENT
        }
        (false, false) => {
            pale(canvas, &area, side / 2, 0xffffff, 56);
            0xffffff
        }
    };
    let (size, first) = (side * 42 / 100, name.chars().next().map(|c| c.to_uppercase().collect::<String>()).unwrap_or_default());
    canvas.text(cache, &BOLD, size, left + (side - BOLD.width(&first, size)) / 2, top + (side - BOLD.line(size)) / 2, &first, color);
}
fn way_name(way: Way) -> &'static str {
    match way {
        Way::Pin => "PIN",
        Way::Password => "Kennwort",
    }
}
/// Zeichnet in diesem Bereich und nimmt davon nur `amount` von 255.
pub fn fading(canvas: &mut Canvas, amount: i32, area: &Rect, work: impl FnOnce(&mut Canvas)) {
    match amount {
        ..=0 => return,
        255.. => return work(canvas),
        _ => {}
    }
    let area = canvas.scale().rect(area).meet(&canvas.real().visible());
    if area.is_empty() {
        return;
    }
    // Als Bild, denn am Stück gibt es so viel Speicher nicht. Reicht er gar nicht, ist es eben gleich ganz da.
    let Some(mut before) = Surface::new(area.width(), area.height(), 0) else { return work(canvas) };
    canvas.real().rows(&area, |y, first, row| before.row(y - area.top)[(first - area.left) as usize..][..row.len()].copy_from_slice(row));
    work(canvas);
    canvas.real().rows(&area, |y, first, row| {
        let before = &before.read(y - area.top)[(first - area.left) as usize..];
        row.iter_mut().zip(before).for_each(|(pixel, &old)| *pixel = mix(old, *pixel, amount as u32));
    });
}

/// Kurzbefehle und Maus in den Feldern
#[cfg(feature = "selftest")]
fn test_fields(d: &mut Desktop, key: &dyn Fn(&mut Desktop, u8, Option<char>), finish: &dyn Fn(&mut Desktop)) {
    fn lock(d: &mut Desktop) -> &mut Lock {
        d.lock.as_mut().unwrap()
    }
    let control = |d: &mut Desktop, code: u8, c: Option<char>| {
        d.key(Key { code, scan: 1, extended: false, down: true, c, dead: None }, &Keyboard::control());
        d.key(Key { code, scan: 1, extended: false, down: false, c: None, dead: None }, &Keyboard::default());
    };
    let (people, named) = (core::mem::take(&mut lock(d).people), lock(d).named);
    lock(d).people = (0..3).map(|i| accounts::Person { id: 1000 + i, name: "Test".into(), secret: true, last: i == 0, pin: None, digits: None }).collect();
    (lock(d).chosen, lock(d).named) = (0, true);
    // Was der Benutzer zuletzt kopiert hat, liest hier niemand, auch nicht mit offenem Kennwort.
    clipboard::set_text("Kontonummer");
    d.open_lock(true);
    finish(d);
    assert!(lock(d).focus == Part::Name);
    control(d, b'V', Some('\u{16}'));
    assert!(lock(d).name.is_empty(), "Die Zwischenablage ist auf dem Sperrbild zu lesen");
    ['M', 'i', 'a'].into_iter().for_each(|c| key(d, b'A', Some(c)));
    control(d, b'A', Some('\u{1}'));
    control(d, b'C', Some('\u{3}'));
    key(d, 9, Some('\t'));
    lock(d).visible = true;
    control(d, b'V', Some('\u{16}'));
    assert!(lock(d).password.get() == ['M', 'i', 'a'] && clipboard::first_line(99) == "Kontonummer");
    // Aus dem Kennwort kommt auch dann nichts heraus.
    key(d, b'X', Some('x'));
    control(d, b'A', Some('\u{1}'));
    control(d, b'C', Some('\u{3}'));
    assert!(lock(d).clip.get() == ['M', 'i', 'a'] && lock(d).password.marked() == (0..4));
    lock(d).visible = false;
    // Mit der Maus: Punkte haben hier 26 Abstand und stehen in der Mitte.
    let screen = d.area_on(d.lock_at());
    let area = d.lock_parts().into_iter().find(|part| part.0 == Part::Password).unwrap().1.moved(screen.left, screen.top);
    let first = lock(d).place(Part::Password, &area).room.left;
    d.to(first + 27, area.top + 20);
    let hold = |d: &mut Desktop, buttons| d.mouse(mouse::Event { motion: Motion::By(0, 0), buttons, wheel: 0 });
    hold(d, 1);
    assert!(lock(d).password.marked() == (1..1));
    d.mouse(mouse::Event { motion: Motion::By(400, 200), buttons: 1, wheel: 0 });
    assert!(lock(d).password.marked() == (1..4));
    hold(d, 0);
    d.paint();
    // Ein anderes Konto: Vom Kennwort ist nichts mehr da.
    lock(d).named = false;
    d.press_lock(Part::Person(2));
    assert!(lock(d).password.is_wiped() && lock(d).chosen == 2);
    // PIN: Sie steht vorn, wenn sie gilt. Der Wechsel zum Kennwort leert das Feld, und nach dem Abmelden bleibt nur noch das Kennwort.
    for (at, pin) in [(0, Some(true)), (1, Some(false)), (2, None)] {
        lock(d).people[at].pin = pin;
    }
    d.press_lock(Part::Person(1));
    let ways = |d: &Desktop| d.lock_parts().iter().filter(|part| matches!(part.0, Part::Way(_))).count();
    assert!(lock(d).way == Way::Password && lock(d).has_note() && ways(d) == 0);
    d.paint();
    d.press_lock(Part::Person(0));
    assert!(lock(d).way == Way::Pin && !lock(d).has_note() && ways(d) == 2);
    key(d, b'7', Some('7'));
    d.paint();
    d.press_lock(Part::Way(Way::Password));
    assert!(lock(d).way == Way::Password && lock(d).password.is_wiped() && lock(d).focus == Part::Password);
    d.press_lock(Part::Way(Way::Pin));
    d.refuse(Status::WRONG_PASSWORD);
    assert!(lock(d).way == Way::Pin && lock(d).problem.as_ref().is_some_and(|problem| problem.contains("Falsche PIN")));
    d.refuse(Status::NO_SUCH_LOGON_SESSION);
    assert!(lock(d).way == Way::Password && lock(d).has_note() && ways(d) == 0);
    // Wer seinen Namen tippt, sieht nicht, wessen PIN gilt, und fängt mit dem Kennwort an.
    lock(d).people[2].pin = Some(true);
    lock(d).named = true;
    lock(d).choose(0);
    assert!(lock(d).way == Way::Password && ways(d) == 2);
    d.paint();
    lock(d).named = false;
    d.press_lock(Part::Person(2));
    test_digits(d, key);
    d.press_lock(Part::Person(2));
    // Zurück zur Uhr ist alles weg.
    key(d, b'X', Some('x'));
    key(d, 0x1b, None);
    assert!(lock(d).password.is_wiped() && lock(d).name.is_wiped() && lock(d).clip.is_wiped());
    finish(d);
    (lock(d).people, lock(d).named) = (people, named);
    lock(d).choose(0);
    clipboard::clear();
}

/// Eine PIN aus vier Ziffern: Der Ring füllt sich, die letzte Ziffer schickt sie ab, und auf dem Ziffernblock geht es genauso.
#[cfg(feature = "selftest")]
fn test_digits(d: &mut Desktop, key: &dyn Fn(&mut Desktop, u8, Option<char>)) {
    fn lock(d: &mut Desktop) -> &mut Lock {
        d.lock.as_mut().unwrap()
    }
    (lock(d).people[0].pin, lock(d).people[0].digits) = (Some(true), Some(4));
    d.press_lock(Part::Person(0));
    let has = |d: &Desktop, part: Part| d.lock_parts().iter().any(|found| found.0 == part);
    assert!(lock(d).way == Way::Pin && has(d, Part::Pad) && !has(d, Part::Go) && !has(d, Part::Digit(5)));
    let full = |d: &mut Desktop| {
        lock(d).turn_ring(time::now(), true);
        lock(d).arc.length
    };
    assert!(full(d) == 0, "Ohne Ziffer ist schon Farbe im Ring");
    for (count, c) in (1..4).zip(['7', '3', '9']) {
        key(d, c as u8, Some(c));
        assert!(full(d) == grafik::TURN * count / 4 && lock(d).waiting.is_none());
        d.paint();
    }
    // Zu früh bestätigt zählt nicht als Versuch.
    key(d, 0x0d, Some('\r'));
    assert!(lock(d).waiting.is_none() && REQUEST.lock().is_none());
    // Der Rest kommt vom Ziffernblock.
    d.press_lock(Part::Pad);
    d.finish_lock();
    d.paint();
    let room = d.lock_room();
    let keys: Vec<(Part, Rect)> = d.lock_parts().into_iter().filter(|part| matches!(part.0, Part::Digit(_) | Part::Wipe)).collect();
    assert!(keys.len() == 11 && keys.iter().all(|one| one.1.meet(&room) == one.1), "{keys:?}");
    assert!((0..keys.len()).all(|a| (0..a).all(|b| keys[a].1.meet(&keys[b].1).is_empty())) && keys.iter().all(|one| one.1.meet(&d.field_place(d.lock_at())).is_empty()));
    d.press_lock(Part::Wipe);
    d.press_lock(Part::Digit(5));
    assert!(lock(d).password.get() == ['7', '3', '5'] && lock(d).focus == Part::Password);
    d.press_lock(Part::Digit(0));
    let request = REQUEST.lock().take().unwrap();
    assert!(lock(d).waiting.is_some() && request.least == LEAST_FULL && request.way == Way::Pin && request.password.get() == ['7', '3', '5', '0'], "Die letzte Ziffer schickt nicht ab");
    assert!(full(d) == grafik::TURN && !has(d, Part::Digit(5)));
    d.paint();
    // Falsch: Er leert sich in Rot, und danach ist er wieder nur Glas.
    d.refuse(Status::WRONG_PASSWORD);
    let start = time::now();
    lock(d).turn_ring(start, false);
    assert!(lock(d).turn_ring(start + 60 * MILLISECOND, false) && lock(d).arc.hue == passage::Hue::Only(scene::WRONG) && (1..grafik::TURN).contains(&lock(d).arc.length));
    d.paint();
    for step in 0..200 {
        lock(d).turn_ring(start + (60 + 16 * step) * MILLISECOND, false);
    }
    assert!(lock(d).arc.length == 0 && !lock(d).wrong);
    // Mit einem Kennwort liegt die Farbe wieder an ihrem Platz.
    d.press_lock(Part::Way(Way::Password));
    assert!(full(d) == Bow::REST.length && !has(d, Part::Digit(5)) && has(d, Part::Go));
    lock(d).pad = false;
    d.finish_lock();
    d.paint();
}

/// Umkehren mittendrin, der Zeiger über den Feldern und das Wackeln. Die Zeit läuft dabei nicht, sie wird gesagt.
#[cfg(feature = "selftest")]
fn test_moves(d: &mut Desktop) {
    fn lock(d: &mut Desktop) -> &mut Lock {
        d.lock.as_mut().unwrap()
    }
    let people = core::mem::take(&mut lock(d).people);
    let named = core::mem::replace(&mut lock(d).named, false);
    lock(d).people = (0..3).map(|i| accounts::Person { id: 1000 + i, name: "Test".into(), secret: true, last: i == 0, pin: None, digits: None }).collect();
    lock(d).chosen = 0;
    d.open_lock(false);
    d.finish_lock();
    let at = d.lock_at();
    let start = time::now();
    let mut past = 0;
    let mut last = lock(d).stand_on(at);
    let mut most = 0;
    // Auf und zu, mal ganz am Anfang, mal mittendrin, mal ganz am Ende
    for (i, pause) in [40, 90, 200, 15, 330, 120, 700, 5, 60, 1500, 100, 1500].into_iter().enumerate() {
        d.open_lock(i % 2 == 0);
        for step in (0..pause).step_by(2) {
            past += 2;
            let moving = d.move_lock(start + past * MILLISECOND);
            let now = lock(d).stand_on(at);
            assert!((now.clock - last.clock).abs() < 24 && (now.ring - last.ring).abs() < 24 && (now.veil - last.veil).abs() < 24, "Sprung: {last:?} {now:?}");
            (last, most) = (now, most.max(now.clock));
            assert!(step < 1498 || !moving, "Kommt nicht zur Ruhe");
        }
        d.paint();
        if pause == 1500 {
            let open = i % 2 == 0;
            assert!(last == Stand::all(if open { 1024 } else { 0 }) && lock(d).moves[at].parts() == [if open { 1024 } else { 0 }; PIECES]);
        }
    }
    assert!(most > 1030, "Kein Schwung: {most}");
    // Geht das Anmelden schon vor dem ersten Bild auf, steht es gleich da, und zwar ganz.
    d.rearrange_lock();
    d.open_lock(true);
    d.paint();
    d.move_lock(time::now());
    // Springt die Uhr zwischen Zeichnen und Vergleichen um, darf nur sie anders sein.
    let mut shown = d.clock_text();
    d.paint();
    assert_eq!(d.stale_lock(&mut shown), None, "Sofort geöffnet bleibt etwas stehen");
    d.open_lock(false);
    d.finish_lock();
    // Ab hier zählt wieder die echte Zeit.
    lock(d).moves.clear();
    lock(d).saying = Swing::still(false);
    // Kommt das Feld unter die ruhende Maus, wird sie zum Textzeiger. Beim Prüfen und auf dem Weg zurück ist sie wieder ein Pfeil.
    d.open_lock(true);
    d.finish_lock();
    let screen = d.area_on(at);
    let find = |d: &Desktop, part: Part| d.lock_parts().into_iter().find(|found| found.0 == part).unwrap().1.moved(screen.left, screen.top);
    let field = find(d, Part::Password);
    d.to(field.left + 60, field.top + 20);
    assert!(d.pointer_kind() == CURSOR_TEXT);
    d.open_lock(false);
    d.finish_lock();
    assert!(d.pointer_kind() == CURSOR_ARROW);
    d.open_lock(true);
    d.finish_lock();
    assert!(d.pointer_kind() == CURSOR_TEXT, "Der Zeiger bleibt ein Pfeil");
    // Beim Ziehen bleibt sie es auch neben dem Feld, danach nicht.
    let hold = |d: &mut Desktop, by, buttons| d.mouse(mouse::Event { motion: Motion::By(0, by), buttons, wheel: 0 });
    hold(d, 0, 1);
    hold(d, -70, 1);
    assert!(d.pointer_kind() == CURSOR_TEXT);
    hold(d, 0, 0);
    assert!(d.pointer_kind() == CURSOR_ARROW);
    let eye = find(d, Part::Eye);
    d.to(eye.left + 10, eye.top + 10);
    assert!(d.pointer_kind() == CURSOR_ARROW);
    // Bei weniger Bewegung steht alles schon beim nächsten Bild an seinem Platz.
    let old = core::mem::replace(&mut d.dock.look, super::bar::Look(nt::option::BAR_CALM));
    for open in [false, true] {
        d.open_lock(open);
        d.move_lock(time::now());
        assert!(!d.move_lock(time::now()) && lock(d).moves[at].stand() == Stand::all(if open { 1024 } else { 0 }), "Bewegt sich trotzdem");
    }
    d.dock.look = old;
    d.open_lock(false);
    d.finish_lock();
    timer::test(d);
    d.open_lock(true);
    d.finish_lock();
    // Falsches Kennwort: Es ist sofort weg, nur seine Punkte wackeln noch kurz mit.
    let typed = |d: &mut Desktop| ['a', 'b', 'c'].into_iter().for_each(|c| {
        lock(d).password.key(&Key { code: b'A', scan: 1, extended: false, down: true, c: Some(c), dead: None }, &Keyboard::default(), Clip::Nothing);
    });
    typed(d);
    lock(d).waiting = Some(time::now());
    d.refuse(Status::WRONG_PASSWORD);
    assert!(lock(d).password.is_wiped() && lock(d).ghost == 3);
    let (start, mut left, mut right) = (lock(d).shaken.unwrap(), 0, 0);
    for past in 0..900 {
        d.move_lock(start + past * MILLISECOND);
        (left, right) = (left.min(lock(d).aside), right.max(lock(d).aside));
        assert!((lock(d).ghost > 0) == (past < GHOST));
        if past % 200 == 50 {
            d.paint();
        }
    }
    assert!(left < -4 && right > 6 && lock(d).aside == 0 && lock(d).shaken.is_none() && lock(d).saying.part() == 1024, "{left} {right}");
    // Wer gleich weitertippt, sieht nur noch seine eigenen Punkte. Beim Weggehen ist alles davon weg.
    typed(d);
    d.refuse(Status::WRONG_PASSWORD);
    d.key(Key { code: b'X', scan: 1, extended: false, down: true, c: Some('x'), dead: None }, &Keyboard::default());
    assert!(lock(d).ghost == 0 && lock(d).problem.is_none());
    d.refuse(Status::WRONG_PASSWORD);
    d.open_lock(false);
    assert!(lock(d).ghost == 0 && lock(d).shaken.is_none() && lock(d).password.is_wiped());
    d.finish_lock();
    (lock(d).people, lock(d).named, lock(d).chosen) = (people, named, 0);
}

#[cfg(feature = "selftest")]
pub fn test(half: Option<u32>) {
    const FACED: u32 = 999_999;
    use crate::println;
    let keyboard = Keyboard::default();
    let key = |d: &mut Desktop, code: u8, c: Option<char>| for down in [true, false] {
        d.key(Key { code, scan: 1, extended: false, down, c: c.filter(|_| down), dead: None }, &keyboard);
    };
    let finish = |d: &mut Desktop| d.finish_lock();
    let click = |d: &mut Desktop, part: Part| {
        let (_, area) = d.lock_parts().into_iter().find(|found| found.0 == part).unwrap_or_else(|| panic!("{part:?} fehlt"));
        let place = Motion::By((area.left + area.right) / 2 - d.pointer.0, (area.top + area.bottom) / 2 - d.pointer.1);
        for buttons in [0, 1, 0] {
            d.mouse(mouse::Event { motion: if buttons == 0 { place } else { Motion::By(0, 0) }, buttons, wheel: 0 });
            if buttons == 1 {
                break;
            }
        }
        d.mouse(mouse::Event { motion: Motion::By(0, 0), buttons: 0, wheel: 0 });
    };
    // Zwei Fenster von Programmen dieses Benutzers
    let queue = Arc::new(Queue::new());
    let owner = Owner { thread: 0xffff_fff1, process: 0xffff_fff1, queue, program: Program::unknown(), desk: crate::station::first(0).unwrap(), starter: 0, level: 0 };
    let style = CAPTION | CLOSABLE | VISIBLE;
    let made = [100, 200].map(|x| create(owner.clone(), 0, "Test".into(), [x, 100, 300, 200], style, 0).unwrap());
    // Was der Wechsel des Benutzers ändert, gilt nach dem Test wieder wie vorher.
    let shown: Vec<(u32, u32)> = with(|d| d.windows.iter().map(|w| (w.id, w.style)).collect()).unwrap();
    with(|d| {
        // Windows+L. Danach bekommt kein Programm mehr etwas, auch nicht das Loslassen.
        let active = d.active;
        // Beim Starten tippt vielleicht schon jemand.
        let real = d.keys;
        for (code, down) in [(0x5b, true), (0x4c, true), (0x4c, false), (0x5b, false)] {
            d.key(Key { code, scan: 1, extended: false, down, c: None, dead: None }, &keyboard);
        }
        assert!(d.lock.is_some() && d.held == real && d.active == active && d.pointer_kind() == CURSOR_ARROW);
        assert!(d.windows_key.is_none() && !d.lock.as_ref().unwrap().open, "Windows+L tippt mit");
        // Der erste Buchstabe öffnet und zählt schon.
        for c in ['g', 'e', 'x'] {
            key(d, b'A', Some(c));
        }
        key(d, 8, Some('\u{8}'));
        let lock = d.lock.as_ref().unwrap();
        assert!(lock.open && lock.password.get() == ['g', 'e'] && lock.password.with(|text| text == "ge"));
        d.refuse(Status::WRONG_PASSWORD);
        assert!(d.lock.as_ref().unwrap().password.is_wiped(), "Kennwort bleibt liegen");
        key(d, 0x1b, None);
        assert!(!d.lock.as_ref().unwrap().open);
        finish(d);
        test_fields(d, &key, &finish);
        test_moves(d);
        // Zeichnen: jede Ansicht in jeder Größe, auf hellem und dunklem Grund
        let before = d.look_of_lock;
        for flags in (0..64u32).filter(|flags| half.is_none_or(|half| flags.count_ones() % 2 == half)) {
            d.look_of_lock = LockLook { flags: flags | ((flags >> 2 ^ flags >> 3) & 1) * LOCK_NO_CLOCK, size: flags % 3, bold: flags & 1, place: [flags * 16 % 1001, flags * 100 % 1001], sky: [0xffffff * (flags >> 5 & flags & 1), 0x102040],
                spots: core::array::from_fn(|i| if flags >> 4 & 1 == 0 { [AUTO; 2] } else { let i = i as u32; [(flags * 16 + 430 * i) % 1001, (flags * 100 + 270 * i) % 1001] }), ..LockLook::FIRST };
            let accounts = 1 + flags as usize % 12;
            accounts::pretend_face(FACED, (flags % 5 < 2).then_some(0x3366cc));
            let lock = d.lock.as_mut().unwrap();
            lock.people = (0..accounts).map(|i| accounts::Person { id: FACED, name: "Ein langer Name mit W".into(), secret: i % 2 == 0, last: i == 0, pin: [None, Some(true), Some(false)][(i + flags as usize) % 3].filter(|_| i % 2 == 0), digits: (flags % 9 < 6).then_some(4 + flags as usize % 7) }).collect();
            (lock.named, lock.everyone) = (flags % 5 == 0, flags % 3 == 0);
            lock.choose(accounts - 1);
            (lock.pad, lock.wrong) = (flags % 5 < 3, flags % 6 < 2);
            if flags & 8 != 0 {
                d.look_of_lock.flags |= LOCK_COUNT;
            }
            (lock.menu, lock.asking) = (flags % 4 == 0, (flags % 8 == 0).then_some(Kind::Off));
            (lock.waiting, lock.welcome, lock.visible) = ((flags % 7 == 0).then(time::now), flags % 14 == 0, flags % 2 == 0);
            d.open_lock(flags % 3 != 0);
            if flags % 3 == 1 {
                finish(d);
                // Wo auch immer alles steht, es ist zu sehen und zu bedienen.
                let (room, parts) = (d.room_on(d.lock_at()), d.lock_parts());
                assert!(parts.iter().all(|part| part.1.meet(&room) == part.1), "{flags}: {parts:?}");
                assert!(parts.iter().any(|part| part.0 == Part::More));
                if d.lock.as_ref().is_some_and(|lock| lock.waiting.is_none() && lock.open) {
                    assert!(parts.iter().any(|part| matches!(part.0, Part::Go | Part::Pad)) && (accounts < 2 || flags % 5 == 0 || parts.iter().any(|part| matches!(part.0, Part::Person(_) | Part::Else))), "{flags}: {parts:?}");
                }
            }
            if flags % 8 == 0 {
                d.prepare_lock();
            }
            d.animate_lock();
            d.paint();
        }
        // Ein Bild füllt genau den Kreis, bei jeder Vergrößerung.
        accounts::pretend_face(FACED, Some(0x3366cc));
        for percent in [100, 125, 150, 200] {
            let mut image = Surface::scaled(40, 40, Scale::new(percent), 0xffffff).unwrap();
            face(&mut Canvas::new(&mut image), &mut d.cache, (4, 4), 32, (FACED, "Mia"), true, true);
            let at = |x: i32, y: i32| image.read(y * percent / 100)[(x * percent / 100) as usize] & 0xff_ffff;
            assert!([(20, 20), (6, 20), (33, 20), (20, 6), (20, 33)].iter().all(|&(x, y)| at(x, y) == 0x3366cc), "Bild eines Kontos bei {percent} %");
            assert!([(5, 5), (34, 34), (2, 20), (38, 20)].iter().all(|&(x, y)| at(x, y) == 0xffffff), "Neben dem Kreis bei {percent} %");
        }
        accounts::pretend_face(FACED, None);
        // Verschoben ist beim Tippen und Zeigen nichts vergessen, was neu gezeichnet werden muss.
        d.look_of_lock.spots = [[AUTO; 2], [AUTO; 2], [800, 200], [AUTO; 2], [500, 250], [500, 620], [820, 700], [60, 60]];
        let lock = d.lock.as_mut().unwrap();
        (lock.named, lock.menu, lock.asking, lock.waiting, lock.welcome) = (false, false, None, None, false);
        d.prepare_lock();
        d.open_lock(true);
        finish(d);
        let mut shown = d.clock_text();
        d.damage(d.all());
        d.paint();
        assert!(!d.fixed(d.lock_at()).usual, "Die eigenen Stellen gelten nicht");
        for part in [Part::Password, Part::More, Part::More, Part::Go] {
            let area = d.lock_parts().into_iter().find(|one| one.0 == part).map(|one| one.1);
            if let Some(area) = area {
                d.press_lock(if part == Part::Go { Part::Password } else { part });
                d.to((area.left + area.right) / 2, (area.top + area.bottom) / 2);
                d.paint();
                assert_eq!(d.stale_lock(&mut shown), None, "{part:?}: verschoben bleibt etwas stehen");
            }
        }
        d.look_of_lock = before;
        d.lock = None;
        d.lock(true);
        // Fenster anderer Benutzer sind weg und kommen wieder, dabei bleibt ihre Reihenfolge.
        let (own, order) = (d.session, d.windows.iter().map(|w| w.id).collect::<Vec<_>>());
        let programs = made.len();
        d.change_session(own + 1);
        assert!(d.windows.iter().filter(|w| w.away).count() == programs && d.active == 0 && d.slots().1.is_empty());
        let foreign = d.windows.iter().find(|w| w.away).map(|w| w.id).unwrap();
        d.activate(foreign);
        assert!(d.active == 0, "Ein fremdes Fenster kommt nach vorn");
        d.change_session(own);
        assert!(d.windows.iter().all(|w| !w.away) && d.active != 0);
        assert!(d.windows.iter().map(|w| w.id).collect::<Vec<_>>() == order && d.active == made[1]);
        d.prepare_lock();
        d.open_lock(true);
        finish(d);
        // Das Menü unten rechts, auch mit der Ein/Aus-Taste
        d.open_power_on_lock();
        assert!(d.lock.as_ref().unwrap().menu && d.lock_parts().iter().any(|part| part.0 == Part::Menu(1)));
        d.lock.as_mut().unwrap().menu = false;
        click(d, Part::More);
        assert!(d.lock.as_ref().unwrap().menu);
        click(d, Part::Menu(1));
        assert!(!d.lock.as_ref().unwrap().menu && start::next_wish() == Some(Kind::Off));
        assert!(d.ask_on_lock(Kind::Off) && d.lock.as_ref().unwrap().menu);
        d.stop_asking_on_lock();
        assert!(!d.lock.as_ref().unwrap().menu);
    }).unwrap();
    // Dieses Konto hat kein Kennwort, der Knopf genügt.
    let start = time::now();
    with(|d| click(d, Part::Go));
    answer();
    assert!(with(|d| d.lock.is_none()) == Some(true) && time::now() - start >= LEAST);
    made.into_iter().for_each(|id| destroy(0xffff_fff1, 0xffff_fff1, id).unwrap());
    with(|d| {
        // Der Weg zum Schreibtisch läuft sonst noch in den nächsten Prüfungen.
        d.finish_passage();
        for (id, style) in shown {
            d.windows.iter_mut().filter(|w| w.id == id).for_each(|w| w.style = style);
        }
        d.active = 0;
        d.activate_next(0);
        d.damage(d.bounds);
    });
    println!("Test Sperrbild: OK");
}
/// Bei verschieden großen Bildschirmen: PIN und Kennwort stehen auf jedem in seiner Größe, und angeklickt wird, was dort zu sehen ist.
#[cfg(feature = "selftest")]
pub(super) fn test_mixed(d: &mut Desktop) {
    for (at, screen) in d.areas().into_iter().enumerate() {
        d.to(screen.left + 40, screen.top + 40);
        d.lock(true);
        let lock = d.lock.as_mut().unwrap();
        lock.people = vec![accounts::Person { id: 1000, name: "Test".into(), secret: true, last: true, pin: Some(true), digits: None }];
        lock.choose(0);
        d.open_lock(true);
        d.finish_lock();
        d.paint();
        assert!(d.lock_at() == at && d.lock.as_ref().unwrap().way == Way::Pin);
        let area = d.lock_parts().into_iter().find(|part| part.0 == Part::Way(Way::Password)).unwrap().1.moved(screen.left, screen.top);
        let edge = |d: &mut Desktop| [-3, 3].map(|x| d.seen((area.left + x, (area.top + area.bottom) / 2)));
        let before = edge(d);
        d.click(area.left + 3, area.bottom - 12);
        d.to(screen.left + 40, screen.top + 40);
        d.finish_lock();
        d.paint();
        let after = edge(d);
        assert!(d.lock.as_ref().unwrap().way == Way::Password, "Kennwort statt PIN auf {at}");
        // Die gewählte Art hat einen Ring, drei Punkte um den Knopf herum. Innen bleibt er weiß.
        assert!(before[0] != after[0] && before[1] == after[1], "Knopf auf {at}: {before:x?} {after:x?}");
        let mut shown = d.clock_text();
        assert_eq!(d.stale_lock(&mut shown), None, "Sperrbild auf {at}");
        d.lock = None;
        d.damage(d.all());
    }
}
