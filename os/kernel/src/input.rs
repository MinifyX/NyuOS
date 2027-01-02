// SPDX-License-Identifier: GPL-2.0-or-later
//! Eingabe der Konsole. Der Kernel nimmt die Tasten, zeigt die Zeile an und gibt sie erst mit der Eingabetaste weiter, wie die
//! Konsole von Windows. Befehle führt `cmd.exe` aus, ein gewöhnliches Programm ohne besondere Rechte.
//!
//! Jeder Tab hat eine eigene Eingabezeile, und ein Programm gehört immer zu dem Tab, in dem es gestartet wurde.
use crate::{accounts, agents, clipboard, console, desktop, object::Object, process::{self, Launch, Process}, pseudo::{self, Mirror}, rights, scheduler::{self, Event, Mutex, FOREVER}, time};
#[cfg(feature = "selftest")]
use crate::println;
use alloc::{collections::VecDeque, string::String, sync::Arc, vec::Vec};
use core::{ops::Range, sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed}};
use nt::{console::*, Status};

/// So viele Zeichen passen in eine Zeile.
const MAX_LINE: usize = 2000;
const SHELL: &str = r"C:\Windows\System32\cmd.exe";
/// Damit kennt `cmd.exe` auch die Befehle, die es nur hier gibt.
const NYU: &str = "/nyu";
const UNDO: char = '\u{8}';
const ESCAPE: char = '\u{1b}';
/// Strg+Z am Anfang einer Zeile meldet das Ende der Eingabe.
const END: char = '\u{1a}';

/// Gehört zu einer Taste, schreibt aber nichts. Nur wer Tasten einzeln holt, sieht davon etwas.
const NOTHING: char = '\u{fdee}';

/// Eine Taste, wie Windows sie Programmen an der Konsole meldet
#[derive(Clone, Copy)]
pub struct Stroke {
    pub code: u8,
    pub scan: u8,
    pub down: bool,
    /// Umschalttaste und Ähnliches, siehe `Keyboard::held`
    pub held: u32,
    /// Was sie schreibt, `\0` = nichts
    pub c: char,
}
#[derive(Clone, Copy)]
enum What {
    Text,
    Key(Stroke),
    /// Die Konsole hat jetzt so viele Spalten und Zeilen.
    Size(u32, u32),
}
#[derive(Clone, Copy)]
struct Typed {
    /// Das liest, wer Text liest.
    c: char,
    what: What,
    /// Dieses Programm hat es selbst hineingelegt, und nur es selbst bekommt es wieder. 0: Es kommt von der Tastatur.
    from: u32,
    /// Die zweite Hälfte eines Zeichens aus zwei Einheiten, wenn die erste schon weg ist
    half: u16,
}
impl Typed {
    fn new(c: char, what: What) -> Self {
        Typed { c, what, from: 0, half: 0 }
    }
    /// So sieht es aus, wer Tasten einzeln holt: eine oder zwei Meldungen. Siehe `NyuConsoleKeys`.
    fn records(&self) -> ([KeyRecord; 2], usize) {
        let (code, scan, down, held, c) = match self.what {
            What::Size(columns, rows) => return ([[RECORD_SIZE, columns, rows, 0]; 2], 1),
            What::Key(key) => (key.code, key.scan, key.down, key.held, key.c),
            What::Text => {
                let (code, held) = desktop::keys::code_of(self.c);
                let c = match self.c {
                    '\n' => '\r',
                    NOTHING => '\0',
                    c if desktop::keys::is_command(c) => '\0',
                    c => c,
                };
                (code, 0, true, held, c)
            }
        };
        let record = |unit: u16| [RECORD_KEY, u32::from(code) | u32::from(scan) << 16, u32::from(unit), held | if down { RECORD_DOWN } else { 0 }];
        if self.half != 0 {
            return ([record(self.half); 2], 1);
        }
        let mut units = [0; 2];
        let used = c.encode_utf16(&mut units).len();
        (units.map(record), used)
    }
}

/// Ein Programm wartet auf eine Zeile.
#[derive(Clone)]
struct Reader {
    /// Unterscheidet ihn von allen davor.
    number: u64,
    process: u32,
    /// Steht schon in der Zeile.
    given: String,
    /// Diese Steuerzeichen geben die Zeile sofort zurück, je Zeichen ein Bit.
    /// `None`: Strg+Z am Anfang einer Zeile meldet das Ende. Sonst steht es im Text, wie bei `ReadConsoleW`.
    wake: Option<u32>,
    /// Siehe `nt::console`
    mode: u32,
    /// So viele Bytes nimmt er.
    limit: usize,
}
enum Answer {
    Line(String),
    /// Mit einem Steuerzeichen aus `wake` am Ende, `true` mit der Umschalttaste
    Woken(String, bool),
    /// Einzelne Tasten, gleich weiterzugeben
    Keys(String),
    /// Strg+C
    Broken,
}
struct Input {
    /// Diese Gruppe von Programmen darf lesen. Alle anderen bekommen sofort das Ende.
    owner: Option<u64>,
    /// Ein von dort gestartetes Programm mit mehr Rechten. Solange es läuft, liest nur seine eigene Gruppe, und die anderen
    /// warten. So kann ihm keines mit weniger Rechten Eingaben wegnehmen.
    lent: Option<Arc<Process>>,
    /// Was vom letzten Mal übrig ist
    rest: VecDeque<u8>,
    reader: Option<Reader>,
    answer: Option<Answer>,
}
impl Input {
    const fn new(owner: Option<u64>) -> Self {
        Input { owner, lent: None, rest: VecDeque::new(), reader: None, answer: None }
    }
}

/// Ein Tab der Konsole. Was darin zu sehen ist, steht in `desktop::terminal`.
pub struct Tab {
    /// Kommt nie wieder vor. Der älteste zeigt auch, was der Kernel meldet.
    pub number: u32,
    input: Mutex<Input>,
    changed: Event,
    /// Das Programm, das einzelne Tasten liest, und wie: Prozess, Sitzung, Einstellung
    single: Mutex<Option<(u32, u64, u32)>>,
    /// Nummer der Eingabezeile, 0, wenn gerade keine läuft. Ihre Befehle kommen nur von der Tastatur, kein Programm kann ihr
    /// welche unterschieben.
    shell: AtomicU32,
    typed: Mutex<VecDeque<Typed>>,
    /// Gesetzt, solange etwas Getipptes wartet. Darauf warten Programme mit dem Handle ihrer Eingabe.
    pub pending: Event,
    /// Etwas wurde getippt, oder es gibt sonst etwas zu tun.
    ready: Event,
    /// Die Eingabezeile soll starten, auch wenn noch niemand tippt.
    opened: AtomicBool,
    /// Wo die nächste Eingabezeile anfängt, leer = beim Benutzer
    pub folder: Mutex<String>,
    /// Die nächste Eingabezeile soll Administratorrechte haben.
    pub admin: AtomicBool,
    /// Statt einer Eingabezeile läuft hier dieser KI-Agent, 0 = keiner.
    pub agent: AtomicU32,
    /// Jemand anderes sitzt jetzt hier.
    emptied: AtomicBool,
    closed: AtomicBool,
    served: AtomicBool,
    /// A pseudo console: nobody sees it, and its output goes here.
    pub mirror: Option<Arc<Mirror>>,
}
/// Der Tab, der vorn ist und die Tasten bekommt. Wer diese Sperre hält, nimmt keine andere.
static FRONT: Mutex<Option<Arc<Tab>>> = Mutex::new(None);

pub fn front() -> Arc<Tab> {
    FRONT.lock().get_or_insert_with(|| Tab::new(false)).clone()
}
pub fn set_front(tab: &Arc<Tab>) {
    let old = FRONT.lock().replace(tab.clone());
    drop(old);
}

/// So viele Tasten warten höchstens.
const MOST_TYPED: usize = 1024;
/// The same for a pseudo console. Programs paste there, and that comes from a pipe in one go.
const MOST_PIPED: usize = 16 * 1024;

impl Tab {
    pub fn new(admin: bool) -> Arc<Self> {
        Self::with(admin, None)
    }
    pub fn pseudo(mirror: Arc<Mirror>) -> Arc<Self> {
        Self::with(false, Some(mirror))
    }
    fn with(admin: bool, mirror: Option<Arc<Mirror>>) -> Arc<Self> {
        static NEXT: AtomicU32 = AtomicU32::new(1);
        Arc::new(Tab { number: NEXT.fetch_add(1, Relaxed), input: Mutex::new(Input::new(None)), changed: Event::new(true), single: Mutex::new(None),
            shell: AtomicU32::new(0), typed: Mutex::new(VecDeque::new()), pending: Event::new(true), ready: Event::new(false), opened: AtomicBool::new(false), folder: Mutex::new(String::new()),
            admin: AtomicBool::new(admin), agent: AtomicU32::new(0), emptied: AtomicBool::new(false), closed: AtomicBool::new(false), served: AtomicBool::new(false), mirror })
    }
    pub fn open(&self) {
        self.opened.store(true, Relaxed);
        self.ready.signal();
    }
    pub fn is_closed(&self) -> bool {
        self.closed.load(Relaxed)
    }
    /// Beendet, was darin läuft. Zu sehen ist er dann schon nicht mehr.
    pub fn close(&self) {
        self.closed.store(true, Relaxed);
        self.ready.signal();
    }
    /// Jemand anderes sitzt jetzt hier. Was darin läuft, endet, und der Nächste bekommt einen leeren.
    pub fn empty(&self) {
        self.emptied.store(true, Relaxed);
        self.ready.signal();
    }

    pub fn type_char(&self, c: char) {
        self.push(Typed::new(c, What::Text));
    }
    /// Eine Taste, und was sie schreibt. `None`: nichts
    pub fn type_key(&self, c: Option<char>, key: Stroke) {
        self.push(Typed::new(c.unwrap_or(NOTHING), What::Key(key)));
    }
    fn most(&self) -> usize {
        if self.mirror.is_some() { MOST_PIPED } else { MOST_TYPED }
    }
    /// Waits until this many more fit in.
    pub fn wait_room(&self, count: usize) {
        while !self.is_closed() && self.typed.lock().len() + count > self.most() {
            scheduler::sleep_until(time::now() + 10 * time::MILLISECOND);
        }
    }
    fn push(&self, new: Typed) {
        {
            let mut typed = self.typed.lock();
            if typed.len() >= self.most() {
                if new.c != desktop::BREAK {
                    return;
                }
                typed.clear();
            }
            typed.push_back(new);
            self.pending.set();
        }
        self.ready.signal();
    }
    /// Die Konsole hat eine andere Größe. Das erfährt nur, wer Tasten einzeln holt und es wissen will.
    pub fn resized(&self, columns: u32, rows: u32) {
        if self.single().is_none_or(|mode| mode & SIZES == 0) {
            return;
        }
        let size = Typed::new(NOTHING, What::Size(columns, rows));
        {
            let mut typed = self.typed.lock();
            // Beim Ziehen zählt nur die letzte.
            if let Some(last) = typed.back_mut().filter(|last| matches!(last.what, What::Size(..))) {
                *last = size;
                return;
            }
        }
        self.push(size);
    }
    /// Ganz oder gar nicht, eine halbe Steuerfolge wäre etwas anderes.
    pub fn type_text(&self, text: &str) {
        {
            let mut typed = self.typed.lock();
            if typed.len() + text.len() > self.most() {
                return;
            }
            typed.extend(text.chars().map(|c| Typed::new(c, What::Text)));
            if !typed.is_empty() {
                self.pending.set();
            }
        }
        self.ready.signal();
    }
    fn has_typed(&self) -> bool {
        self.typed.lock().iter().any(|typed| typed.c != NOTHING)
    }
    fn forget_typed(&self) {
        let mut typed = self.typed.lock();
        typed.clear();
        self.pending.reset();
    }
    #[cfg(feature = "selftest")]
    pub fn take_typed(&self) -> VecDeque<char> {
        self.pending.reset();
        core::mem::take(&mut *self.typed.lock()).into_iter().map(|typed| typed.c).collect()
    }
    /// Wurde Strg+C gedrückt? Was davor getippt wurde, gilt dann nicht mehr.
    fn take_break(&self) -> bool {
        let mut typed = self.typed.lock();
        let Some(at) = typed.iter().rposition(|typed| typed.c == desktop::BREAK) else { return false };
        typed.drain(..=at);
        if typed.is_empty() {
            self.pending.reset();
        }
        true
    }
    /// Das nächste Zeichen für dieses Programm
    fn next_char(&self, reader: u32) -> Option<char> {
        let mut typed = self.typed.lock();
        loop {
            let next = Self::pop(&mut typed);
            if typed.is_empty() {
                self.pending.reset();
            }
            let next = next?;
            if next.c != NOTHING && next.half == 0 && (next.from == 0 || next.from == reader) {
                return Some(next.c);
            }
        }
    }
    fn pop(typed: &mut VecDeque<Typed>) -> Option<Typed> {
        // Es könnte zu einem Kennwort gehören.
        let next = typed.front_mut().map(|next| core::mem::replace(next, Typed::new('\0', What::Text)));
        typed.pop_front();
        next
    }

    /// Wie einzelne Tasten gelesen werden. `None`: gerade gar nicht, oder von einem Programm, dem die Eingabe nicht gehört. Liest
    /// gerade ein anderes, gilt es auch nicht, sonst nähme ein Programm im Hintergrund der Eingabezeile Strg+C weg.
    pub fn single(&self) -> Option<u32> {
        let (process, session, mode) = (*self.single.lock())?;
        let input = self.input.lock();
        let turn = input.lent.as_ref().map(|lent| lent.session).or(input.owner);
        (turn == Some(session) && input.reader.as_ref().is_none_or(|reader| reader.process == process)).then_some(mode)
    }
    pub fn shell(&self) -> u32 {
        self.shell.load(Relaxed)
    }

    /// The programs that may read here
    pub fn owner(&self) -> Option<u64> {
        self.input.lock().owner
    }
    /// Ab jetzt liest diese Gruppe, `None` = niemand.
    pub fn give_to(&self, owner: Option<u64>) {
        let old = core::mem::replace(&mut *self.input.lock(), Input::new(owner));
        drop(old); // Darin steckt vielleicht das letzte Handle auf einen Prozess.
        self.changed.signal();
    }
    fn take_back(&self) {
        let old = {
            let mut input = self.input.lock();
            if input.lent.as_ref().is_none_or(|lent| !lent.finished.wait(0)) {
                return;
            }
            (input.reader, input.answer) = (None, None);
            input.rest.clear();
            input.lent.take()
        };
        drop(old);
        self.changed.signal();
    }
    fn lent(&self) -> Option<Arc<Process>> {
        self.input.lock().lent.clone()
    }
    fn answer(&self, to: u64, answer: Answer) {
        {
            let mut input = self.input.lock();
            if input.reader.as_ref().is_none_or(|reader| reader.number != to) {
                return;
            }
            input.answer = Some(answer);
        }
        self.changed.signal();
    }
}

/// Ein Programm stellt seine Eingabe ein.
pub fn set_mode(process: &Process, mode: u32) {
    if mode & LINES != 0 {
        return ended(process);
    }
    if let Some(tab) = &process.tab {
        *tab.single.lock() = Some((process.id, process.session, mode));
    }
}
/// Ab jetzt gelten wieder ganze Zeilen, wenn es dieses Programm war.
pub fn ended(process: &Process) {
    if let Some(tab) = &process.tab {
        tab.single.lock().take_if(|single| single.0 == process.id);
    }
}
/// Das Programm ist zu Ende. Was es selbst in die Eingabe gelegt hat, darf danach niemand mehr lesen.
pub fn gone(process: &Process) {
    ended(process);
    if let Some(tab) = &process.tab {
        let mut typed = tab.typed.lock();
        typed.retain(|typed| typed.from != process.id);
        if typed.is_empty() {
            tab.pending.reset();
        }
    }
}

/// Darf es gerade lesen? `None`: nein, und daran ändert auch Warten nichts.
fn turn_of(input: &Input, process: &Process) -> Option<bool> {
    match &input.lent {
        Some(lent) if lent.session == process.session => Some(true),
        _ if input.owner != Some(process.session) => None,
        lent => Some(lent.is_none()),
    }
}
/// Holt getippte Tasten einzeln, siehe `NyuConsoleKeys`. Liefert sie und wie viele danach noch warten.
pub fn keys(process: &Process, action: u32, most: usize) -> Result<(Vec<KeyRecord>, u32), Status> {
    let Some(tab) = &process.tab else { return Err(Status::ACCESS_DENIED) };
    loop {
        let (turn, mine) = {
            let input = tab.input.lock();
            (tab.changed.turn(), turn_of(&input, process))
        };
        match mine {
            // Im Hintergrund gibt es nichts zu holen.
            None if action == KEYS_TAKE => return Err(Status::ACCESS_DENIED),
            None => return Ok((Vec::new(), 0)),
            Some(false) if action == KEYS_TAKE => _ = tab.changed.wait_change(turn, FOREVER),
            Some(false) => return Ok((Vec::new(), 0)),
            Some(true) => {
                // Ab jetzt kommen auch Tasten an, die nichts schreiben.
                tab.single.lock().get_or_insert((process.id, process.session, process.console[0].load(Relaxed)));
                let found = tab.take_keys(process.id, action, most);
                if action != KEYS_TAKE || !found.0.is_empty() || most == 0 {
                    return Ok(found);
                }
                tab.pending.wait_program(FOREVER);
            }
        }
        if scheduler::program_is_ending() {
            return Ok((Vec::new(), 0));
        }
    }
}
/// Ein Programm legt sich selbst Tasten in die Eingabe. Sonst bekommt sie niemand, auch keine Eingabezeile.
pub fn put_keys(process: &Process, records: &[KeyRecord]) -> Result<(), Status> {
    let tab = process.tab.as_ref().filter(|tab| tab.shell() != process.id).ok_or(Status::ACCESS_DENIED)?;
    if turn_of(&tab.input.lock(), process) != Some(true) {
        return Err(Status::ACCESS_DENIED);
    }
    let mut new = Vec::new();
    for &[kind, code, unit, held] in records {
        let c = char::from_u32(unit).filter(|&c| kind == RECORD_KEY && !desktop::keys::is_command(c) && c != NOTHING).ok_or(Status::INVALID_PARAMETER)?;
        let down = held & RECORD_DOWN != 0;
        let read = match c {
            '\0' => NOTHING,
            _ if !down => NOTHING,
            '\r' => '\n',
            c => c,
        };
        let key = Stroke { code: code as u8, scan: (code >> 16) as u8, down, held: held & !RECORD_DOWN, c };
        new.push(Typed { from: process.id, ..Typed::new(read, What::Key(key)) });
    }
    {
        let mut typed = tab.typed.lock();
        if typed.len() + new.len() > tab.most() {
            return Err(Status::INSUFFICIENT_RESOURCES);
        }
        typed.extend(new);
        if !typed.is_empty() {
            tab.pending.set();
        }
    }
    tab.ready.signal();
    Ok(())
}
impl Tab {
    fn take_keys(&self, process: u32, action: u32, most: usize) -> (Vec<KeyRecord>, u32) {
        // Eingefügtes kommt Zeichen für Zeichen. Die Zwischenablage hat eine eigene Sperre.
        while self.typed.lock().iter().any(|typed| typed.c == desktop::keys::PASTE) {
            let text = clipboard::first_line(desktop::keys::MOST);
            let mut typed = self.typed.lock();
            let Some(at) = typed.iter().position(|typed| typed.c == desktop::keys::PASTE) else { break };
            let behind = typed.split_off(at + 1);
            typed.pop_back();
            typed.extend(text.chars().map(|c| Typed::new(c, What::Text)));
            typed.extend(behind);
        }
        let mut typed = self.typed.lock();
        typed.retain(|typed| typed.from == 0 || typed.from == process);
        let mut found = Vec::new();
        match action {
            KEYS_FLUSH => typed.clear(),
            KEYS_TAKE => while found.len() < most {
                let Some(next) = typed.front_mut() else { break };
                let (records, count) = next.records();
                found.push(records[0]);
                if count == 2 {
                    next.half = records[1][2] as u16;
                } else {
                    Self::pop(&mut typed);
                }
            },
            _ => found.extend(typed.iter().flat_map(|typed| { let (records, count) = typed.records(); records.into_iter().take(count) }).take(most)),
        }
        if typed.is_empty() {
            self.pending.reset();
        }
        let left = typed.iter().map(|typed| typed.records().1 as u32).sum();
        (found, left)
    }
}

/// Was ein Programm liest: Bytes und ob ein Steuerzeichen sie zurückgab (1, mit der Umschalttaste 3)
pub type Read = (Vec<u8>, u32);

/// Gibt die Eingabe an ein Programm mit mehr Rechten weiter, bis es endet. Das geht nur aus der Gruppe, der sie gehört.
pub fn lend(from: &Process, to: &Arc<Process>) {
    let Some(tab) = &from.tab else { return };
    {
        let mut input = tab.input.lock();
        if input.owner != Some(from.session) || input.lent.is_some() {
            return;
        }
        input.lent = Some(to.clone());
        // Auch wer gerade liest, hat ab jetzt nichts mehr davon. Er meldet sich neu an, sobald er wieder darf.
        (input.reader, input.answer) = (None, None);
        input.rest.clear();
    }
    tab.changed.signal();
    tab.ready.signal();
}
/// Liest seine Gruppe gerade?
pub fn is_reading(process: &Process) -> bool {
    !process.token.is_confined() && process.tab.as_ref().is_some_and(|tab| {
        let input = tab.input.lock();
        input.owner == Some(process.session) || input.lent.as_ref().is_some_and(|lent| lent.session == process.session)
    })
}

/// Wartet auf Eingaben und liefert höchstens `limit` Bytes und höchstens eine Zeile. Leer heißt: Ende.
pub fn read(process: &Process, limit: usize, given: &str, wake: Option<u32>) -> Result<Read, Status> {
    static NUMBER: Mutex<u64> = Mutex::new(0);
    let Some(tab) = &process.tab else { return Ok((Vec::new(), 0)) };
    let own = {
        let mut number = NUMBER.lock();
        *number += 1;
        *number
    };
    loop {
        let turn = {
            let mut input = tab.input.lock();
            let mine = match &input.lent {
                Some(lent) if lent.session == process.session => true,
                _ if input.owner != Some(process.session) => return Ok((Vec::new(), 0)),
                Some(_) => false,
                None => true,
            };
            if limit == 0 {
                return Ok((Vec::new(), 0));
            }
            if mine && !input.rest.is_empty() {
                let line = input.rest.iter().position(|&b| b == b'\n').map_or(input.rest.len(), |at| at + 1);
                let taken: Vec<u8> = input.rest.make_contiguous()[..line.min(limit)].into();
                clipboard::wipe(&mut input.rest.make_contiguous()[..taken.len()]); // vielleicht ein Kennwort
                input.rest.drain(..taken.len());
                return Ok((taken, 0));
            }
            match &input.reader {
                None if mine => {
                    input.reader = Some(Reader { number: own, process: process.id, given: given.into(), wake, mode: process.console[0].load(Relaxed), limit });
                    input.answer = None;
                    tab.ready.signal();
                }
                Some(reader) if mine && reader.number == own => if let Some(answer) = input.answer.take() {
                    input.reader = None;
                    tab.changed.signal();
                    let is_line = matches!(answer, Answer::Line(_));
                    match answer {
                        Answer::Broken => return Err(Status::CANCELLED),
                        Answer::Line(line) if line.starts_with(END) && wake.is_none() => return Ok((Vec::new(), 0)),
                        Answer::Line(text) | Answer::Keys(text) => {
                            let mut text = text.into_bytes();
                            let end: &[u8] = if is_line { b"\r\n" } else { b"" };
                            input.rest.reserve(text.len() + 2);
                            input.rest.extend(text.iter().chain(end));
                            clipboard::wipe(&mut text);
                        }
                        Answer::Woken(line, shift) => {
                            let end = line.floor_char_boundary(limit);
                            return Ok((line.as_bytes()[..end].into(), 1 | u32::from(shift) << 1));
                        }
                    }
                    continue;
                },
                _ => {}
            }
            tab.changed.turn()
        };
        tab.changed.wait_change(turn, FOREVER);
        if scheduler::program_is_ending() {
            let mut input = tab.input.lock();
            if input.reader.as_ref().is_some_and(|reader| reader.number == own) {
                (input.reader, input.answer) = (None, None);
                tab.changed.signal();
            }
            return Ok((Vec::new(), 0));
        }
    }
}
/// Die letzten Zeilen eines Programms
#[derive(Default)]
struct History {
    process: u32,
    lines: Vec<String>,
    /// So viele Schritte zurück steht die Zeile gerade.
    back: usize,
    /// Was dort stand, bevor man zurückging
    draft: String,
}
impl History {
    const MOST: usize = 100;

    fn remember(&mut self, line: &str) {
        self.back = 0;
        self.draft.clear();
        if line.trim().is_empty() || self.lines.last().is_some_and(|last| last == line) {
            return;
        }
        if self.lines.len() == Self::MOST {
            self.lines.remove(0);
        }
        self.lines.push(line.into());
    }
    /// Einen Schritt zurück oder vor. `None`, wenn es dort nichts mehr gibt.
    fn step(&mut self, back: bool, line: &str) -> Option<String> {
        let to = if back { self.back + 1 } else { self.back.checked_sub(1)? };
        if to > self.lines.len() {
            return None;
        }
        if self.back == 0 {
            self.draft = line.into();
        }
        self.back = to;
        Some(if to == 0 { core::mem::take(&mut self.draft) } else { self.lines[self.lines.len() - to].clone() })
    }
}
/// Die Zeile, an der gerade geschrieben wird
#[derive(Default)]
struct Line {
    /// Steht in diesem Tab, `None` im ältesten.
    tab: Option<u32>,
    text: Vec<char>,
    /// Schreibstelle
    caret: usize,
    /// Je Programm eigene, damit eine Antwort an eines nicht im Verlauf der Eingabezeile landet
    histories: Vec<History>,
}
/// So viele Stellen belegt das im Fenster. Strg+Z steht als `^Z` da.
fn cells(text: &[char]) -> usize {
    text.iter().map(|&c| if c == END { 2 } else { desktop::escape::width(c) }).sum()
}
/// Anfang des nächsten oder vorigen Worts
pub fn word(text: &[char], mut at: usize, forward: bool) -> usize {
    if forward {
        at += text[at..].iter().take_while(|c| !c.is_whitespace()).count();
        return at + text[at..].iter().take_while(|c| c.is_whitespace()).count();
    }
    at -= text[..at].iter().rev().take_while(|c| c.is_whitespace()).count();
    at - text[..at].iter().rev().take_while(|c| !c.is_whitespace()).count()
}
impl Line {
    const MOST_HISTORIES: usize = 8;

    fn history(&mut self, process: u32) -> &mut History {
        let at = self.histories.iter().position(|history| history.process == process).unwrap_or_else(|| {
            if self.histories.len() == Self::MOST_HISTORIES {
                // Die älteste nach der Eingabezeile, die ganz vorn steht
                self.histories.remove(1);
            }
            self.histories.push(History { process, ..Default::default() });
            self.histories.len() - 1
        });
        &mut self.histories[at]
    }
    fn begin(&mut self, reader: &Reader) {
        self.text = reader.given.chars().collect();
        self.caret = self.text.len();
        let history = self.history(reader.process);
        // Nach einer Ergänzung geht es an derselben Stelle weiter.
        if reader.given.is_empty() {
            history.back = 0;
        }
    }
    /// Bearbeitet die Zeile. Liefert die Antwort, wenn sie fertig ist.
    fn edit(&mut self, reader: &Reader, c: char) -> Option<Answer> {
        let (left, at, end) = (MAX_LINE.saturating_sub(self.text.len()), self.caret, self.text.len());
        // Die Umschalttaste zählt bei Tab als eigenes Zeichen.
        let (sign, shift) = if c == desktop::TAB_BACK { ('\t', true) } else { (c, false) };
        match sign {
            '\n' => {
                self.leave();
                self.say(format_args!("\n"));
                let line = self.take();
                self.history(reader.process).remember(&line);
                return Some(Answer::Line(line));
            }
            sign if (sign as u32) < 32 && reader.wake.unwrap_or(0) >> sign as u32 & 1 != 0 => {
                // Wie bei `cmd` von Windows: Was hinter der Schreibstelle stand, ist weg.
                self.replace(at..end, &[]);
                let mut line = self.take();
                line.push(sign);
                return Some(Answer::Woken(line, shift));
            }
            UNDO => self.replace(at.saturating_sub(1)..at, &[]),
            desktop::DELETE => self.replace(at..(at + 1).min(end), &[]),
            desktop::BACK_WORD => self.replace(word(&self.text, at, false)..at, &[]),
            desktop::DELETE_WORD => self.replace(at..word(&self.text, at, true), &[]),
            desktop::DELETE_BEFORE => self.replace(0..at, &[]),
            desktop::DELETE_AFTER => self.replace(at..end, &[]),
            ESCAPE => self.replace(0..end, &[]),
            desktop::LEFT => self.go(at.saturating_sub(1)),
            desktop::RIGHT => self.go((at + 1).min(end)),
            desktop::WORD_LEFT => self.go(word(&self.text, at, false)),
            desktop::WORD_RIGHT => self.go(word(&self.text, at, true)),
            desktop::HOME => self.go(0),
            desktop::END => self.go(end),
            desktop::EARLIER | desktop::LATER => {
                let text: String = self.text.iter().collect();
                if let Some(line) = self.history(reader.process).step(sign == desktop::EARLIER, &text) {
                    let line: Vec<char> = line.chars().collect();
                    let same = self.text.iter().zip(&line).take_while(|(a, b)| a == b).count();
                    self.replace(same..end, &line[same..]);
                }
            }
            // Strg+V
            '\u{16}' => {
                let text: Vec<char> = clipboard::first_line(left).chars().collect();
                self.replace(at..at, &text);
            }
            sign if (sign == END || !sign.is_control()) && left > 0 => self.replace(at..at, &[sign]),
            _ => {}
        }
        None
    }
    /// Dasselbe ohne Anzeige und ohne Verlauf, für Kennwörter
    fn edit_hidden(&mut self, c: char) -> Option<Answer> {
        // Beim Wachsen bliebe sonst eine Kopie im Speicher liegen.
        self.text.reserve_exact(MAX_LINE.saturating_sub(self.text.len()));
        match c {
            '\n' => {
                let mut line = String::with_capacity(4 * self.text.len());
                line.extend(self.text.iter());
                self.forget();
                return Some(Answer::Line(line));
            }
            UNDO => _ = self.text.pop(),
            ESCAPE => self.forget(),
            // Strg+V
            '\u{16}' => self.text.extend(clipboard::first_line(MAX_LINE.saturating_sub(self.text.len())).chars()),
            c if (c == END || !c.is_control()) && !desktop::keys::is_command(c) && self.text.len() < MAX_LINE => self.text.push(c),
            _ => {}
        }
        self.caret = self.text.len();
        None
    }
    fn say(&self, text: core::fmt::Arguments) {
        console::print_in(self.tab, text);
    }
    fn forget(&mut self) {
        self.text.fill('\0');
        core::hint::black_box(&mut self.text);
        self.text.clear();
        self.caret = 0;
    }
    fn take(&mut self) -> String {
        self.caret = 0;
        core::mem::take(&mut self.text).into_iter().collect()
    }
    fn go(&mut self, to: usize) {
        let (from, to) = (cells(&self.text[..self.caret]), (to, cells(&self.text[..to])));
        self.caret = to.0;
        if to.1 != from {
            desktop::step(self.tab, to.1 as isize - from as isize);
        }
    }
    /// Vor der Eingabetaste ans Ende, damit die Ausgabe erst darunter beginnt
    fn leave(&mut self) {
        self.go(self.text.len());
        if !self.text.is_empty() {
            desktop::step(self.tab, 0);
        }
    }
    /// Ersetzt einen Teil, danach steht die Schreibstelle hinter dem Neuen. Gelöscht und geschrieben wird immer bis zum
    /// Ende, so steht auch im Protokoll die ganze Zeile.
    fn replace(&mut self, old: Range<usize>, new: &[char]) {
        if old.is_empty() && new.is_empty() {
            return;
        }
        self.go(self.text.len());
        let mut all: String = (0..cells(&self.text[old.start..])).map(|_| UNDO).collect();
        let caret = old.start + new.len();
        self.text.splice(old.clone(), new.iter().copied());
        self.text[old.start..].iter().for_each(|&c| if c == END { all.push_str("^Z") } else { all.push(c) });
        self.say(format_args!("{all}"));
        self.caret = self.text.len();
        self.go(caret);
    }
}

pub fn is_shell(process: &Process) -> bool {
    process.tab.as_ref().is_some_and(|tab| tab.shell() == process.id)
}
/// Startet die Eingabezeile mit den gewöhnlichen Rechten des Benutzers, oder mit mehr, wenn er das wollte und zustimmt.
fn open_shell(tab: &Arc<Tab>) -> Result<Arc<Process>, Status> {
    let agent = tab.agent.load(Relaxed);
    if agent != 0 {
        return agents::start(agent, Some(tab.clone()), "");
    }
    let user = accounts::current();
    let file = crate::fat::open(&SHELL.encode_utf16().collect::<Vec<_>>())?;
    let folder = Some(core::mem::take(&mut *tab.folder.lock())).filter(|folder| !folder.is_empty()).unwrap_or_else(|| user.home());
    let token = if tab.admin.load(Relaxed) { rights::for_program(None, &file, "")? } else { user.token() };
    Process::launch(Launch { name: "cmd", path: SHELL, file: &file, arguments: NYU, directory: &folder, token: Arc::new(token),
        tab: Some(tab.clone()), session: process::new_session(), ends: [const { None::<(Object, u32)> }; 3], chosen: false, starter: None })
}
static SERVING: AtomicBool = AtomicBool::new(false);
pub fn is_serving() -> bool {
    SERVING.load(Relaxed)
}
/// Fängt an, diesen Tab zu bedienen, wenn es noch niemand tut. Ab dem ersten Mal geht das auch bei neuen von selbst.
pub fn start(tab: &Arc<Tab>) -> bool {
    SERVING.store(true, Relaxed);
    if tab.served.swap(true, Relaxed) {
        return true;
    }
    let own = tab.clone();
    scheduler::spawn("Konsole", scheduler::NORMAL, move || serve(&own)).is_some()
}
/// Bedient einen Tab, bis er zugeht. Die Eingabezeile startet erst, wenn ihn jemand öffnet oder etwas tippt.
fn serve(tab: &Arc<Tab>) {
    let new_line = || Line { tab: Some(tab.number), ..Default::default() };
    let (mut line, mut begun, mut hidden, mut shell) = (new_line(), 0, false, None::<Arc<Process>>);
    loop {
        let closed = tab.closed.load(Relaxed);
        if tab.emptied.swap(false, Relaxed) || closed {
            if let Some(lent) = tab.lent() {
                process::terminate_session(lent.session, Status::SUCCESS);
            }
            if let Some(shell) = shell.take() {
                process::terminate_session(shell.session, Status::SUCCESS);
            }
            tab.shell.store(0, Relaxed);
            tab.give_to(None);
            tab.forget_typed();
            line.forget();
            if closed {
                if tab.mirror.is_some() {
                    pseudo::closed(tab);
                }
                return;
            }
            tab.admin.store(false, Relaxed);
            tab.agent.store(0, Relaxed);
            tab.folder.lock().clear();
            line = new_line();
            desktop::clear(tab.number);
        }
        if let Some(ended) = shell.take_if(|shell| shell.finished.wait(0)) {
            tab.shell.store(0, Relaxed);
            line.histories.retain(|history| history.process != ended.id);
            tab.give_to(None);
            let status = ended.status();
            if status.0 < 0x8000_0000 || status == Status::CONTROL_C_EXIT {
                // `exit` schließt den Tab und mit dem letzten das Fenster, wie bei Windows.
                tab.agent.store(0, Relaxed);
                desktop::close_tab(tab.number);
                if tab.closed.load(Relaxed) {
                    continue;
                }
                desktop::clear(tab.number);
            } else {
                let what = if tab.agent.load(Relaxed) == 0 { "Die Eingabezeile ist ausgefallen" } else { "Der KI-Agent ist ausgefallen" };
                line.say(format_args!("{what}: {}. Mit der nächsten Taste startet es neu.\n", status.text()));
            }
            // Mehr Rechte gab es nur für diese eine.
            tab.admin.store(false, Relaxed);
            desktop::name_tab(tab.number, String::new());
        }
        tab.take_back();
        // In a pseudo console only those run whom a program starts in it.
        if shell.is_none() && tab.mirror.is_none() && (tab.opened.swap(false, Relaxed) || tab.has_typed()) {
            match open_shell(tab) {
                Ok(started) => {
                    tab.shell.store(started.id, Relaxed);
                    line.histories.insert(0, History { process: started.id, ..Default::default() });
                    shell = Some(started);
                }
                // Ohne Zustimmung gibt es auch den Tab nicht.
                Err(_) if tab.admin.swap(false, Relaxed) => {
                    desktop::close_tab(tab.number);
                    desktop::name_tab(tab.number, String::new());
                    continue;
                }
                Err(status) => {
                    tab.forget_typed();
                    let what = if tab.agent.load(Relaxed) == 0 { "Die Eingabezeile" } else { "Der KI-Agent" };
                    line.say(format_args!("{what} startet nicht: {}\n", status.text()));
                }
            }
        }
        // Strg+C wirkt sofort, auch wenn gerade niemand liest.
        if tab.single().is_none_or(|mode| mode & PROCESSED != 0) && tab.take_break() {
            if tab.input.lock().reader.as_ref().is_none_or(|reader| reader.mode & ECHO != 0) {
                line.leave();
                line.say(format_args!("^C\n"));
            }
            line.forget();
            // Gemeint ist, wer jetzt liest. Gleich fängt vielleicht schon die nächste Zeile an.
            let (reader, owner) = {
                let input = tab.input.lock();
                (input.reader.as_ref().map(|reader| reader.number), input.owner.filter(|_| tab.mirror.is_some()))
            };
            for session in [tab.lent().map(|lent| lent.session), shell.as_ref().map(|shell| shell.session).or(owner)].into_iter().flatten() {
                process::interrupt_session(session);
            }
            if let Some(number) = reader {
                tab.answer(number, Answer::Broken);
            }
        }
        // Vorausgetipptes wartet, bis jemand liest.
        let reader = {
            let input = tab.input.lock();
            input.reader.clone().filter(|_| input.answer.is_none())
        };
        if let Some(reader) = reader {
            if reader.number != begun {
                // Der vorige ist mitten in der Zeile verschwunden. Was dort stand, war nicht für diesen gedacht.
                if !line.text.is_empty() && !hidden {
                    line.leave();
                    line.say(format_args!("\n"));
                }
                begun = reader.number;
                line.forget();
                hidden = reader.mode & ECHO == 0;
                if !hidden {
                    line.begin(&reader);
                }
            }
            if reader.mode & LINES == 0 {
                let mut keys = String::new();
                // Was nicht mehr hineinpasst, ist vielleicht schon für den nächsten Befehl.
                while keys.len() < reader.limit {
                    let Some(c) = tab.next_char(reader.process) else { break };
                    desktop::keys::spell(c, &mut keys);
                }
                if !keys.is_empty() {
                    tab.answer(reader.number, Answer::Keys(keys));
                    continue;
                }
            } else if let Some(c) = tab.next_char(reader.process) {
                if let Some(done) = if reader.mode & ECHO != 0 { line.edit(&reader, c) } else { line.edit_hidden(c) } {
                    tab.answer(reader.number, done);
                }
                continue;
            }
        }
        let lent = tab.lent();
        match (&shell, &lent) {
            (Some(shell), Some(lent)) => _ = scheduler::wait_several(&[&tab.ready, &shell.finished, &lent.finished], false, FOREVER),
            (Some(shell), None) => _ = scheduler::wait_several(&[&tab.ready, &shell.finished], false, FOREVER),
            _ => _ = tab.ready.wait(FOREVER),
        }
    }
}

/// Tippt an der Konsole wie jemand davor. Was dabei herauskam, steht danach in Dateien.
#[cfg(feature = "selftest")]
pub fn test_console() {
    use crate::{fat, time::{self, MILLISECOND, SECOND}};
    const HOME: &str = r"C:\Benutzer\Nutzer";
    let open = |name: &str| fat::open(&alloc::format!("{HOME}\\{name}").encode_utf16().collect::<Vec<_>>());
    let load = |name: &str| open(name).ok().and_then(|file| file.load().ok()).map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
    let until = |what: &str, done: &mut dyn FnMut() -> bool| {
        let end = time::now() + 20 * SECOND;
        while !done() {
            assert!(time::now() < end, "Konsole: {what}");
            scheduler::sleep_until(time::now() + 5 * MILLISECOND);
        }
    };
    let tab = front();
    let press = |keys: &str| keys.chars().for_each(|c| front().type_char(c));
    let holds = |name: &str, wanted: &str| until(&alloc::format!("{name} enthält {:?} statt {wanted:?}", load(name)), &mut || load(name).as_deref() == Some(wanted));
    let running = |name: &str| {
        let mut found = None;
        // Wer schon fertig ist, steht noch kurz in der Liste.
        scheduler::visit_programs(|thread| if *thread.process.name == *name && thread.process.status() == Status::PENDING { found = Some(thread.process.clone()) });
        found
    };
    let started = |name: &str| {
        let mut found = None;
        until(&alloc::format!("{name} läuft nicht"), &mut || { found = running(name); found.is_some() });
        found.unwrap()
    };
    assert!(start(&tab));
    // Schon vor dem Start getippt. Danach der Verlauf und das Bearbeiten.
    press("echo eins>> kx.txt\n");
    holds("kx.txt", "eins\r\n");
    press(&alloc::format!("{0}\n{0}{UNDO}{UNDO}{UNDO}{UNDO}{UNDO}{UNDO}ky.txt\n", desktop::EARLIER));
    holds("ky.txt", "eins\r\n");
    holds("kx.txt", "eins\r\neins\r\n");
    // Mitten in der Zeile ändern
    press(&alloc::format!("eco drei> kx.txt{}{}{}h{}zwei \n", desktop::HOME, desktop::RIGHT, desktop::RIGHT, desktop::WORD_RIGHT));
    holds("kx.txt", "zwei drei\r\n");
    // Ergänzen, auch rückwärts und mit Leerzeichen im Namen
    press("echo x> \"kz eins.txt\"\necho y> \"kz zwei.txt\"\ntype kz\t> k1.txt\n");
    holds("k1.txt", "x\r\n");
    press(&alloc::format!("type kz\t\t> k2.txt\ntype kz{}> k3.txt\ntype kz\t\t\t> k4.txt\n", desktop::TAB_BACK));
    for (name, wanted) in [("k2.txt", "y\r\n"), ("k3.txt", "y\r\n"), ("k4.txt", "x\r\n")] {
        holds(name, wanted);
    }
    // Mitten in der Zeile: Was dahinter steht, ist weg.
    press(&alloc::format!("type kz falsch{}{}\t> k5.txt\n", desktop::WORD_LEFT, desktop::LEFT));
    holds("k5.txt", "x\r\n");
    // Strg+C beendet das Programm und alles dahinter, nicht aber die Eingabezeile. Was vorher getippt war, zählt nicht mehr.
    press("endlos & echo falsch> ka.txt\n");
    let endless = started("endlos");
    press("echo falsch> ka.txt\u{3}echo %errorlevel%> kb.txt\n");
    holds("kb.txt", "-1073741510\r\n");
    assert!(endless.finished.wait(0) && endless.status() == Status::CONTROL_C_EXIT && load("ka.txt").is_none());
    // Oft, denn der Rest der Zeile darf auch dann nicht laufen, wenn das Programm schneller endet, als `cmd` davon erfährt.
    for i in 0..20 {
        press("endlos & echo falsch> ka.txt\n");
        started("endlos");
        press(&alloc::format!("\u{3}echo Runde {i}x> kb.txt\n"));
        holds("kb.txt", &alloc::format!("Runde {i}x\r\n"));
        assert!(load("ka.txt").is_none(), "Runde {i}");
    }
    press("echo halb> ka.txt\u{3}echo gut> kc.txt\n");
    holds("kc.txt", "gut\r\n");
    assert!(load("ka.txt").is_none());
    // Strg+C bei Leitungen trifft alle zusammen.
    press("endlos | find \"x\" | find \"y\"\n");
    let endless = started("endlos");
    let finder = started("find");
    press("\u{3}echo gut> kd.txt\n");
    holds("kd.txt", "gut\r\n");
    assert!(endless.finished.wait(0) && finder.finished.wait(0));
    // In Skripten fragt es nach.
    press("(echo @endlos& echo @echo weiter)> kq.bat\nkq> ke.txt\n");
    started("endlos");
    press("\u{3}n\necho gut> kf.txt\n");
    holds("kf.txt", "gut\r\n");
    assert!(load("ke.txt").is_some_and(|text| text.ends_with("weiter\r\n")), "{:?}", load("ke.txt"));
    press("kq> kg.txt\n");
    started("endlos");
    press("\u{3}j\necho gut> kh.txt\n");
    holds("kh.txt", "gut\r\n");
    assert!(load("kg.txt").is_some_and(|text| !text.contains("weiter")), "{:?}", load("kg.txt"));
    // Ein Programm liest mit. Strg+Z am Anfang einer Zeile beendet die Eingabe, und Antworten landen nicht im Verlauf der Eingabezeile.
    press(&alloc::format!("pruefung eingabe> ki.txt\nviel\nmehr\n{END}\necho gut> kj.txt\n"));
    holds("kj.txt", "gut\r\n");
    assert!(load("ki.txt").is_some_and(|text| text.starts_with("Gelesen: viel\r\nGelesen: mehr\r\n!")), "{:?}", load("ki.txt"));
    press(&alloc::format!("{0}{0}{1}{1}{1}{1}{1}{1}kk.txt\n", desktop::EARLIER, UNDO));
    until("Verlauf mit fremden Antworten", &mut || load("kk.txt").is_some_and(|text| text.contains("!")) || {
        // Das Programm liest wieder, diesmal ist gleich Schluss.
        if tab.input.lock().reader.is_some() && running("pruefung").is_some() { press(&alloc::format!("{END}\n")); }
        false
    });
    // Verdeckt lesen und einzelne Tasten, auch Strg+C. Danach gelten wieder ganze Zeilen.
    let reads = |mode: u32| until("Tasten", &mut || tab.input.lock().reader.as_ref().is_some_and(|reader| reader.mode == mode));
    press("pruefung tasten> kv.txt\n");
    reads(3);
    press("Geheum\u{8}\u{8}imnis\n");
    reads(KEYS_AS_TEXT);
    assert!(!desktop::read_console().0.contains("Geh"), "Ein Kennwort steht in der Konsole");
    press("\u{3}\n\u{fdde}q");
    press("echo gut> kw.txt\n");
    holds("kw.txt", "gut\r\n");
    // Das gelesene Zeilenende wird beim Schreiben als Text noch einmal umgesetzt, wie unter Windows.
    assert!(load("kv.txt").is_some_and(|text| text.contains("Verdeckt: Geheimnis\r\r\nTasten: 3 d a 71\r\n")), "{:?}", load("kv.txt"));
    assert!(tab.single().is_none());
    // Tasten einzeln, so wie Windows sie meldet
    press("pruefung einzeln> kv.txt\n");
    until("einzelne Tasten", &mut || load("kv.txt").is_some_and(|text| text.contains("Bereit")));
    let key = |code: u8, scan: u8, c: Option<char>, keyboard: &crate::keyboard::Keyboard| [true, false].into_iter().for_each(|down|
        desktop::keys::press(&crate::keyboard::Key { code, scan, extended: matches!(code, 0x25..=0x28), down, c: c.filter(|_| down), dead: None }, keyboard, false));
    let (plain, control) = (crate::keyboard::Keyboard::default(), crate::keyboard::Keyboard::control());
    key(0x41, 0x1e, Some('a'), &plain);
    key(0x0d, 0x1c, Some('\n'), &plain);
    key(0x26, 0x48, None, &plain);
    key(0x43, 0x2e, Some('\u{3}'), &control);
    press("ä");
    key(0x51, 0x10, Some('q'), &plain);
    key(0x26, 0x48, None, &plain);
    press("öß");
    until("einzelne Tasten fertig", &mut || load("kv.txt").is_some_and(|text| text.contains("Fertig")));
    press("echo gut> kw3.txt\n");
    holds("kw3.txt", "gut\r\n");
    assert!(load("ka.txt").is_none(), "Ein Programm hat der Eingabezeile etwas untergeschoben");
    let text = load("kv.txt").unwrap();
    assert!(text == "Bereit\r\n1 41 1e 61 0\r\n0 41 1e 0 0\r\n1 d 1c d 0\r\n0 d 1c d 0\r\n1 26 48 0 100\r\n0 26 48 0 100\r\n1 43 2e 3 8\r\n0 43 2e 0 8\r\n1 0 0 e4 0\r\n\
        1 51 10 71 0\r\ngetch e0 48 f6 c3 9f\r\nFertig\r\neinzeln: OK\n", "{text:?}");
    // Der Name einer Datei öffnet ihr Programm. Dieses hinterlässt eine Datei, wenn es den richtigen Pfad bekommt.
    for command in ["ein name.nyuauf\n", "\"Ein Name.nyuauf\"\n"] {
        press(command);
        until(command, &mut || load("geöffnet.txt").is_some());
        until("geöffnet.txt bleibt liegen", &mut || {
            press("del geöffnet.txt\n");
            scheduler::sleep_until(time::now() + 200 * MILLISECOND);
            open("geöffnet.txt").is_err()
        });
    }
    // Auf ein Fensterprogramm wartet die Konsole nicht. Dieses bleibt offen, bis jemand es schließt.
    press("C:\\Windows\\System32\\oeffnen.exe \"C:\\x.unbekannt\"\necho gut> kl.txt\n");
    holds("kl.txt", "gut\r\n");
    let window = started("oeffnen");
    press(&alloc::format!("beenden {}\n", window.id));
    until("beenden", &mut || window.finished.wait(0));
    // Jedes Fenster kommt vor die Konsole, nicht nur das erste.
    for _ in 0..2 {
        desktop::show_console();
        press("C:\\Windows\\System32\\oeffnen.exe \"C:\\x.unbekannt\"\n");
        let window = started("oeffnen");
        until("Fenster bleibt hinter der Konsole", &mut || desktop::front() == Some(window.id));
        window.terminate(Status::SUCCESS);
        until("Fenster endet nicht", &mut || window.finished.wait(0));
    }
    // Mit Administratorrechten: Es fragt jeden, und ohne Zustimmung passiert nichts.
    crate::rights::forget_refusals();
    let answer = |keys: &[(u8, Option<char>)]| keys.iter().for_each(|&(code, c)| until("keine Frage nach Rechten", &mut || desktop::rights::test_key(code, c)));
    press("admin mkdir C:\\Windows\\kadmin\n");
    answer(&[(0x1b, None)]);
    press("echo gut> km.txt\n");
    holds("km.txt", "gut\r\n");
    assert!(fat::open(&r"C:\Windows\kadmin".encode_utf16().collect::<Vec<_>>()).is_err());
    // Getippt an der Konsole reicht ein Knopfdruck. Kommt der Befehl von woanders, muss man `Ja` eintippen.
    let (easy, hard) = ([(0x09, None), (0x0d, None)], [(0x4a, Some('J')), (0x41, Some('a')), (0x0d, None)]);
    press("cmd /nyu\nadmin mkdir C:\\Windows\\kadmin\n");
    answer(&hard);
    until("admin mkdir", &mut || fat::open(&r"C:\Windows\kadmin".encode_utf16().collect::<Vec<_>>()).is_ok());
    press("exit\nadmin rmdir /s C:\\Windows\\kadmin\n");
    // Liest in dem Moment noch ein Programm ohne die Rechte, kommt es danach nicht mehr dran. Sonst stünde sein `given` in der Zeile.
    answer(&easy[..1]);
    tab.input.lock().reader = Some(Reader { number: u64::MAX, process: 0, given: "falsch".into(), wake: None, mode: USUAL_INPUT, limit: usize::MAX });
    answer(&easy[1..]);
    // Die Rückfrage liest das Programm mit den Rechten.
    until("niemand liest", &mut || tab.lent().is_some_and(|lent| tab.input.lock().reader.as_ref().is_some_and(|reader| reader.process == lent.id)));
    press("j\n");
    until("admin rmdir", &mut || fat::open(&r"C:\Windows\kadmin".encode_utf16().collect::<Vec<_>>()).is_err());
    crate::rights::forget_refusals();
    // Ein zweiter Tab hat seine eigene Eingabezeile. Verlauf, Strg+C und Ausgabe bleiben jeweils dort.
    desktop::press_tab_key(0x54, true);
    let second = front();
    assert!(second.number != tab.number);
    press("echo zwei> kt.txt\necho im zweiten\nendlos\n");
    holds("kt.txt", "zwei\r\n");
    let endless = started("endlos");
    assert!(endless.tab() == Some(second.number) && tab.shell() != 0 && tab.shell() != second.shell());
    until("Titel und Ausgabe", &mut || desktop::read_console().0.contains("im zweiten"));
    desktop::press_tab_key(0x09, false);
    assert!(front().number == tab.number && !desktop::read_console().0.contains("im zweiten"));
    press("echo eins> ku.txt\n\u{3}echo gut> kw.txt\n");
    holds("kw.txt", "gut\r\n");
    assert!(!endless.finished.wait(0) && endless.status() == Status::PENDING, "Strg+C trifft einen anderen Tab");
    press(&alloc::format!("{}{}echo hier\n", desktop::EARLIER, ESCAPE));
    until("Ausgabe", &mut || desktop::read_console().0.contains("echo hier"));
    desktop::press_tab_key(0x09, true);
    assert!(front().number == second.number && !desktop::read_console().0.contains("echo hier"));
    press(&alloc::format!("\u{3}{0}{0}{0}{1}{1}{1}{1}{1}{1}kx.txt\n", desktop::EARLIER, UNDO));
    until("Strg+C im zweiten Tab", &mut || endless.finished.wait(0));
    holds("kx.txt", "zwei\r\n");
    // Schließen beendet, was darin läuft, und nur das.
    press("endlos\n");
    let (endless, first) = (started("endlos"), tab.shell());
    desktop::press_tab_key(0x57, true);
    until("Schließen", &mut || endless.finished.wait(0) && second.shell() == 0);
    assert!(front().number == tab.number && tab.shell() == first);
    // `exit` schließt nur den eigenen Tab.
    desktop::press_tab_key(0x31, true);
    let third = front();
    press("exit\n");
    until("exit im Tab", &mut || third.closed.load(Relaxed) && front().number == tab.number);
    // Als Administrator: Ohne Zustimmung verschwindet der Tab wieder, mit ihr gelten die Rechte nur dort.
    desktop::open_admin_tab();
    let refused = front();
    answer(&[(0x1b, None)]);
    until("abgelehnter Tab", &mut || refused.closed.load(Relaxed) && front().number == tab.number);
    desktop::open_admin_tab();
    let admin = front();
    answer(&easy);
    press("mkdir C:\\Windows\\kadmin\nrmdir C:\\Windows\\kadmin\necho gut> ky.txt\n");
    holds("ky.txt", "gut\r\n");
    let is_admin = |number: u32| { let mut found = false; scheduler::visit_programs(|thread| found |= thread.process.id == number && thread.process.token.is_admin()); found };
    assert!(is_admin(admin.shell()) && !is_admin(tab.shell()));
    press("exit\n");
    until("exit als Administrator", &mut || admin.closed.load(Relaxed) && front().number == tab.number);
    // Nach `exit` startet sie neu, sobald wieder jemand tippt.
    let first = started("cmd");
    press("del k*.txt kq.bat\nexit\n");
    until("exit", &mut || first.finished.wait(0));
    press("cd > kx.txt\n");
    holds("kx.txt", &alloc::format!("{HOME}\r\n"));
    press("del kx.txt\nexit\n");
    until("exit", &mut || running("cmd").is_none());
    println!("Test Konsole: OK");
}

#[cfg(feature = "selftest")]
pub fn test() {
    let mut history = History::default();
    ["eins", "zwei", "zwei", " "].iter().for_each(|line| history.remember(line));
    for (back, wanted) in [(false, None), (true, Some("zwei")), (true, Some("eins")), (true, None), (false, Some("zwei")),
        (false, Some("neu")), (false, None)] {
        assert!(history.step(back, "neu").as_deref() == wanted, "Verlauf falsch bei {wanted:?}");
    }
    let own = Some(front().number);
    let (mut line, reader) = (Line { tab: own, ..Default::default() }, Reader { number: 1, process: 7, given: "dir ".into(), wake: Some(1 << 9), mode: USUAL_INPUT, limit: usize::MAX });
    line.begin(&reader);
    "abc\u{8}\u{8}\u{1a}\u{8}x".chars().for_each(|c| assert!(line.edit(&reader, c).is_none()));
    let is = |line: &Line, wanted: &str, caret: usize| line.text.iter().collect::<String>() == wanted && line.caret == caret;
    assert!(is(&line, "dir ax", 6));
    assert!(matches!(line.edit(&reader, '\t'), Some(Answer::Woken(text, false)) if text == "dir ax\t"));
    line.begin(&reader);
    assert!(matches!(line.edit(&reader, desktop::TAB_BACK), Some(Answer::Woken(text, true)) if text == "dir \t"));
    line.begin(&reader);
    assert!(matches!(line.edit(&reader, '\n'), Some(Answer::Line(text)) if text == "dir "));
    line.begin(&Reader { given: String::new(), ..reader.clone() });
    assert!(line.edit(&reader, desktop::EARLIER).is_none() && is(&line, "dir ", 4));
    // Mitten in der Zeile. Nach jeder Taste muss im Fenster genau dastehen, was in der Zeile steht, auch über Umbrüche.
    use desktop::{read_console, BACK_WORD, DELETE, DELETE_WORD, EARLIER, HOME, LATER, LEFT, RIGHT, WORD_LEFT, WORD_RIGHT};
    let new_line = || console::print_in(own, format_args!("\n"));
    new_line();
    let (_, start, columns) = read_console();
    let long: String = "Straße über Köln ".chars().cycle().take(2 * columns + 7).collect();
    let steps: &[(&str, &str, usize)] = &[
        ("eins zwei drei", "eins zwei drei", 14), ("\u{fdd2}\u{fdd2}ü", "eins üzwei drei", 6), ("\u{fdd6}\u{8}", "eins wei drei", 5),
        ("\u{fdd3}\u{fdd0}\u{fdd0}\u{fdd1}", "eins wei drei", 8), ("\u{fdd4}\u{fdd0}\u{8}ß\u{fdd7}", "ßwei drei", 1),
        ("\u{fdd5}\u{fdd1}\u{fdd6}\u{1a}\u{fdd0}x", "ßwei dreix\u{1a}", 10), ("\u{fdd5}\u{fdd8}", "ßwei ", 5),
        ("ab cd\u{fdd0}\u{fdd0}\u{fdd9}", "cd", 0), ("ab \u{fdda}", "ab ", 3), ("\u{1b}", "", 0), ("\u{8}\u{fdd6}\u{fdd7}\u{fdd8}\u{fdd0}\u{fdd1}", "", 0)];
    let check = |line: &Line| {
        let (text, caret, _) = read_console();
        // `new_line` am Anfang kann gerollt haben, die Zeile endet aber immer im Fenster.
        let whole: String = line.text.iter().map(|&c| if c == END { "^Z".into() } else { String::from(c) }).collect();
        let first = caret - cells(&line.text[..line.caret]);
        let found: String = text.chars().skip(first).take(whole.chars().count() + 5).collect();
        assert!(found.trim_end() == whole.trim_end(), "Im Fenster steht {found:?} statt {whole:?}");
    };
    if columns > 0 {
        line.begin(&Reader { given: String::new(), ..reader.clone() });
        for (keys, wanted, caret) in steps {
            keys.chars().for_each(|c| {
                assert!(line.edit(&reader, c).is_none());
                check(&line);
            });
            assert!(is(&line, wanted, *caret), "{keys:?}: {:?} {}", line.text, line.caret);
        }
        assert!(read_console().1 % columns == start % columns);
        // Drei Zeilen des Fensters lang, vorn, in der Mitte und hinten bearbeitet
        long.chars().for_each(|c| assert!(line.edit(&reader, c).is_none()));
        check(&line);
        for c in [HOME, 'Ä', DELETE, WORD_RIGHT, BACK_WORD, desktop::END, WORD_LEFT, 'ö', LEFT, UNDO, DELETE_WORD, HOME, RIGHT, LATER, EARLIER] {
            assert!(line.edit(&reader, c).is_none());
            check(&line);
        }
        // Voll: Ohne Platz bleibt die Zeile, wie sie ist.
        line.begin(&Reader { given: String::new(), ..reader.clone() });
        new_line();
        line.replace(0..0, &['x'; MAX_LINE]);
        assert!(line.edit(&reader, HOME).is_none() && line.edit(&reader, 'y').is_none() && line.text == ['x'; MAX_LINE]);
        assert!(matches!(line.edit(&reader, '\n'), Some(Answer::Line(text)) if text.len() == MAX_LINE));
        assert!(line.text.is_empty() && line.caret == 0);
    }
    // Tab mitten in der Zeile ergänzt, was davor steht. Der Rest ist weg, wie bei Windows.
    line.begin(&reader);
    "abc\u{fdd0}\u{fdd0}".chars().for_each(|c| assert!(line.edit(&reader, c).is_none()));
    assert!(matches!(line.edit(&reader, '\t'), Some(Answer::Woken(text, false)) if text == "dir a\t"));
    // Viele Programme verdrängen einander, nicht aber die Eingabezeile.
    (8..40).for_each(|process| line.history(process).remember("x"));
    assert!(line.histories.len() <= Line::MOST_HISTORIES && line.histories[0].process == 7);
    new_line();
}
