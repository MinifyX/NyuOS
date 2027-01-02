// SPDX-License-Identifier: GPL-2.0-or-later
//! Steuerfolgen in der Ausgabe der Konsole, so weit wie `bash`, `less`, `nano`, `top` und `htop` sie von einem `xterm` erwarten.
//! Sie gelten nur für Programme, die sie eingeschaltet haben, und mit deren Ende ist alles wieder wie vorher.
//!
//! Was hier ankommt, bestimmt oft ein fremder Server. Jede Zahl wird deshalb auf das Fenster begrenzt, und keine Folge schreibt
//! etwas in die Eingabe: Fragen nach Schreibstelle, Titel oder Art des Terminals bleiben ohne Antwort.
use super::{scheme, terminal::Terminal, with, DESKTOP};
use crate::clipboard;
use crate::process::Process;
use alloc::{boxed::Box, string::String, vec, vec::Vec};
#[cfg(feature = "selftest")]
use alloc::format;
use grafik::{mix, Color};

const ESCAPE: char = '\u{1b}';
const MOST_NUMBERS: usize = 32;
/// Länge eines Titels
const MOST_TITLE: usize = 80;
/// Aussehen einer Stelle. 0 = wie immer, sonst `SET` und die Farbe, mit `NUMBERED` ihre Nummer wie in `scheme`
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Look {
    ink: u32,
    back: u32,
}
const SET: u32 = 1 << 24;
const UNDERLINED: u32 = 1 << 25;
const NUMBERED: u32 = 1 << 26;
const DIM: u32 = 1 << 27;
fn color(word: u32, usual: u32) -> Color {
    match word {
        _ if word & SET == 0 => scheme::color(usual),
        _ if word & NUMBERED != 0 => scheme::color(word & 0xff),
        _ => word & 0xff_ffff,
    }
}
impl Look {
    pub fn ink(self) -> Color {
        let ink = color(self.ink, scheme::INK);
        if self.ink & DIM != 0 { mix(self.back(), ink, 150) } else { ink }
    }
    pub fn back(self) -> Color {
        color(self.back, scheme::BACK)
    }
    pub fn is_underlined(self) -> bool {
        self.ink & UNDERLINED != 0
    }
}
#[derive(Clone, Copy, Default, PartialEq)]
enum Paint {
    #[default]
    Usual,
    Number(u8),
    Mixed(Color),
}
impl Paint {
    /// Wie in `Look`
    fn word(self) -> u32 {
        SET | match self {
            Paint::Usual => return 0,
            Paint::Mixed(color) => color,
            Paint::Number(n @ 0..16) => NUMBERED | u32::from(n),
            Paint::Number(n @ 16..232) => {
                let step = |n: u8| if n == 0 { 0 } else { 55 + 40 * u32::from(n) };
                let n = n - 16;
                step(n / 36) << 16 | step(n / 6 % 6) << 8 | step(n % 6)
            }
            Paint::Number(n) => (8 + 10 * u32::from(n - 232)) * 0x1_0101,
        }
    }
}
/// Womit gerade geschrieben wird
#[derive(Clone, Copy, Default)]
struct Pen {
    ink: Paint,
    back: Paint,
    bold: bool,
    dim: bool,
    underline: bool,
    reverse: bool,
    hidden: bool,
}
impl Pen {
    /// Für Stellen ohne Zeichen
    fn blank(&self) -> Look {
        Look { ink: 0, back: self.back.word() }
    }
    fn look(&self) -> Look {
        // Fette Zeichen hat die Schrift nicht, dafür werden die dunklen Farben hell.
        let ink = match self.ink {
            Paint::Number(n @ 0..8) if self.bold => Paint::Number(n + 8),
            ink => ink,
        };
        let more = if self.underline { UNDERLINED } else { 0 } | if self.dim { DIM } else { 0 };
        if !(self.reverse || self.hidden) {
            return Look { ink: ink.word() | more, back: self.back.word() };
        }
        let set = |paint: Paint, usual: u32| if paint == Paint::Usual { SET | NUMBERED | usual } else { paint.word() };
        let (mut ink, mut back) = (set(ink, scheme::INK), set(self.back, scheme::BACK));
        if self.reverse {
            (ink, back) = (back, ink);
        }
        if self.hidden {
            ink = back;
        }
        Look { ink: ink | more, back }
    }
    /// Farben und Schrift, die Folge mit `m`
    fn change(&mut self, numbers: &[u16], joined: u32) {
        let mut at = 0;
        while at < numbers.len() {
            // Mit Doppelpunkt gehört das Nächste zu dieser Angabe.
            let mut end = at + 1;
            while end < numbers.len() && joined >> end & 1 != 0 {
                end += 1;
            }
            let own = &numbers[at + 1..end];
            match numbers[at] {
                0 => *self = Pen::default(),
                1 => self.bold = true,
                2 => self.dim = true,
                4 => self.underline = own.first() != Some(&0),
                7 => self.reverse = true,
                8 => self.hidden = true,
                21 => self.underline = true,
                22 => (self.bold, self.dim) = (false, false),
                24 => self.underline = false,
                27 => self.reverse = false,
                28 => self.hidden = false,
                n @ 30..=37 => self.ink = Paint::Number(n as u8 - 30),
                39 => self.ink = Paint::Usual,
                n @ 40..=47 => self.back = Paint::Number(n as u8 - 40),
                49 => self.back = Paint::Usual,
                n @ 90..=97 => self.ink = Paint::Number(n as u8 - 82),
                n @ 100..=107 => self.back = Paint::Number(n as u8 - 92),
                n @ (38 | 48 | 58) => {
                    let more = if own.is_empty() { &numbers[end..] } else { own };
                    let byte = |at: usize| more.get(at).map_or(0, |&n| n.min(255) as u8);
                    let (paint, used) = match more.first() {
                        Some(5) => (Paint::Number(byte(1)), 2),
                        // Mit Doppelpunkten steht davor oft noch ein Farbraum.
                        Some(2) => {
                            let from = if own.len() > 4 { 2 } else { 1 };
                            (Paint::Mixed(u32::from_be_bytes([0, byte(from), byte(from + 1), byte(from + 2)])), 4)
                        }
                        _ => return,
                    };
                    match n {
                        38 => self.ink = paint,
                        48 => self.back = paint,
                        _ => {} // Farbe des Unterstrichs
                    }
                    if own.is_empty() {
                        end += used;
                    }
                }
                _ => {}
            }
            at = end;
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
enum State {
    #[default]
    Text,
    Escape,
    /// Zeichensatz 0 oder 1 wählen, 2 = nur überspringen
    Letters(usize),
    Numbers,
    /// Text bis zum Ende der Folge, `true` für den Titel
    Long(bool),
}
#[derive(Clone, Copy, Default)]
struct Place {
    at: (usize, usize),
    pen: Pen,
    letters: ([bool; 2], usize),
}
/// Der erste Bildschirm, während der zweite zu sehen ist
struct Kept {
    cells: Vec<u32>,
    looks: Vec<Look>,
    place: Place,
}
/// Zellen, Aussehen und Schreibstelle
type Screen<'a> = (&'a mut Vec<u32>, &'a mut Vec<Look>, &'a mut (usize, usize));
/// Was sich ein Programm mit seinen Steuerfolgen eingestellt hat
#[derive(Default)]
pub struct Guest {
    process: u32,
    state: State,
    numbers: Vec<u16>,
    /// Diese Zahlen folgen auf einen Doppelpunkt, je ein Bit.
    joined: u32,
    /// Zeichen vor und hinter den Zahlen, 0 = keins
    mark: char,
    between: char,
    text: String,
    pen: Pen,
    /// Zeichensätze, `true` für Striche und Ecken, und welcher gilt
    letters: ([bool; 2], usize),
    saved: Place,
    kept: Option<Kept>,
    last: Option<char>,
    title: Option<String>,
    other_keys: bool,
    pub hides_cursor: bool,
    inserts: bool,
    stays: bool,
}

impl Guest {
    /// Der erste Bildschirm, solange der zweite zu sehen ist
    pub fn first_screen(&mut self) -> Option<Screen<'_>> {
        self.kept.as_mut().map(|kept| (&mut kept.cells, &mut kept.looks, &mut kept.place.at))
    }
}

/// Stellen, die ein Zeichen belegt
pub fn width(c: char) -> usize {
    match c {
        '\u{300}'..='\u{36f}' | '\u{fe00}'..='\u{fe0f}' | '\u{20d0}'..='\u{20ff}' | '\u{1f3fb}'..='\u{1f3ff}' => 0,
        c if !clipboard::is_visible(c) && !matches!(c, '\u{e000}'..='\u{f8ff}') => 0,
        c if grafik::far::is_wide(c) => 2,
        _ => 1,
    }
}
/// Striche und Ecken, die unter den kleinen Buchstaben liegen
fn drawn(c: char) -> char {
    const SIGNS: &str = "◆▒␉␌␍␊°±␤␋┘┐┌└┼⎺⎻─⎼⎽├┤┴┬│≤≥π≠£·";
    (c as usize).checked_sub('`' as usize).and_then(|at| SIGNS.chars().nth(at)).unwrap_or(c)
}

impl Terminal {
    pub fn wants_other_keys(&self) -> bool {
        self.guest.as_ref().is_some_and(|guest| guest.other_keys)
    }
    fn place(&self, guest: &Guest) -> Place {
        Place { at: (self.x, self.y), pen: guest.pen, letters: guest.letters }
    }
    fn go_back(&mut self, guest: &mut Guest, place: Place) {
        (self.x, self.y, guest.pen, guest.letters) = (place.at.0.min(self.columns), place.at.1.min(self.rows - 1), place.pen, place.letters);
    }
    fn other_screen(&mut self, guest: &mut Guest, on: bool) {
        if on && guest.kept.is_none() {
            let blank = vec![guest.pen.blank(); self.looks.len()];
            let place = self.place(guest);
            guest.kept = Some(Kept { cells: core::mem::replace(&mut self.cells, vec![0; blank.len()]), looks: core::mem::replace(&mut self.looks, blank), place });
        } else if let Some(kept) = guest.kept.take_if(|_| !on) {
            (self.cells, self.looks) = (kept.cells, kept.looks);
            self.go_back(guest, kept.place);
        }
    }
    /// Alles wieder wie vor den Steuerfolgen
    fn leave(&mut self) {
        if let Some(mut guest) = self.guest.take() {
            if guest.kept.is_some() {
                self.tell("\u{1b}[?1049l");
            }
            self.other_screen(&mut guest, false);
            self.tell("\u{1b}[!p\u{1b}[?1l");
        }
        self.region = (0, self.rows);
    }

    fn feed(&mut self, guest: &mut Guest, c: char, only_down: bool) {
        match (guest.state, c) {
            (State::Long(title), ESCAPE | '\u{7}' | '\u{9c}' | '\u{18}' | '\u{1a}') => {
                if title && !matches!(c, '\u{18}' | '\u{1a}') {
                    if let Some(("0" | "2", text)) = guest.text.split_once(';') {
                        guest.title = Some(text.chars().filter(|&c| clipboard::is_visible(c)).take(MOST_TITLE).collect());
                    }
                }
                guest.text.clear();
                guest.state = if c == ESCAPE { State::Escape } else { State::Text };
            }
            (State::Long(title), c) => if title && guest.text.len() < 4 * MOST_TITLE {
                guest.text.push(c);
            },
            (_, ESCAPE) => guest.state = State::Escape,
            (_, '\u{18}' | '\u{1a}') => guest.state = State::Text,
            (State::Text, c) => self.show(guest, c, only_down),
            (State::Letters(which), c) => {
                if let Some(letters) = guest.letters.0.get_mut(which) {
                    *letters = c == '0';
                }
                guest.state = State::Text;
            }
            (State::Escape, c) => {
                guest.state = State::Text;
                self.escape(guest, c);
            }
            (State::Numbers, '0'..='9') => if let Some(last) = guest.numbers.last_mut() {
                *last = last.saturating_mul(10).saturating_add(c as u16 - '0' as u16);
            },
            (State::Numbers, ';' | ':') => if guest.numbers.len() < MOST_NUMBERS {
                guest.joined |= u32::from(c == ':') << guest.numbers.len();
                guest.numbers.push(0);
            },
            (State::Numbers, '<'..='?') => guest.mark = c,
            (State::Numbers, ' '..='/') => guest.between = c,
            (State::Numbers, '@'..='~') => {
                guest.state = State::Text;
                self.run(guest, c);
            }
            (State::Numbers, _) => {}
        }
    }
    fn show(&mut self, guest: &mut Guest, c: char, only_down: bool) {
        let last = self.columns - 1;
        match c {
            '\n' | '\u{b}' | '\u{c}' => {
                self.down(guest.pen.blank());
                if !only_down {
                    self.x = 0;
                }
            }
            '\r' => self.x = 0,
            '\t' => self.x = ((self.x / 8 + 1) * 8).min(last),
            '\u{8}' => self.x = self.x.min(last).saturating_sub(1),
            '\u{e}' => guest.letters.1 = 1,
            '\u{f}' => guest.letters.1 = 0,
            c if c.is_control() || c == '\u{feff}' => {}
            c => {
                let c = if guest.letters.0[guest.letters.1] { drawn(c) } else { c };
                let wide = width(c);
                if wide == 0 {
                    return;
                }
                if self.x + wide > self.columns {
                    if guest.stays {
                        self.x = self.columns - wide;
                    } else {
                        self.wrap();
                        self.x = 0;
                        self.down(guest.pen.blank());
                    }
                }
                let look = guest.pen.look();
                if guest.inserts {
                    let end = (self.y + 1) * self.columns;
                    self.shift(self.y * self.columns + self.x..end, wide, false, look);
                }
                for part in 0..wide {
                    self.set(if part == 0 && c != ' ' { c.into() } else { 0 }, look);
                    self.x += 1;
                }
                guest.last = Some(c);
            }
        }
    }
    fn escape(&mut self, guest: &mut Guest, c: char) {
        let blank = guest.pen.blank();
        match c {
            '[' => {
                (guest.state, guest.joined, guest.mark, guest.between) = (State::Numbers, 0, '\0', '\0');
                guest.numbers.clear();
                guest.numbers.push(0);
            }
            ']' => guest.state = State::Long(true),
            'P' | 'X' | '^' | '_' => guest.state = State::Long(false),
            '(' => guest.state = State::Letters(0),
            ')' => guest.state = State::Letters(1),
            ' ' | '#' | '%' | '*' | '+' => guest.state = State::Letters(2),
            '7' => guest.saved = self.place(guest),
            '8' => self.go_back(guest, guest.saved),
            'D' => self.down(blank),
            'E' => {
                self.x = 0;
                self.down(blank);
            }
            'M' if self.y == self.region.0 => self.scroll(self.region.0..self.region.1, 1, false, blank),
            'M' => self.y = self.y.saturating_sub(1),
            'c' => {
                self.other_screen(guest, false);
                *guest = Guest { process: guest.process, title: Some(String::new()), ..Default::default() };
                self.region = (0, self.rows);
                self.clear();
            }
            _ => {}
        }
    }
    /// Eine Folge mit Zahlen
    fn run(&mut self, guest: &mut Guest, c: char) {
        let number = |at: usize| usize::from(guest.numbers.get(at).copied().unwrap_or(0));
        let (n, blank) = (number(0).max(1), guest.pen.blank());
        let (columns, rows) = (self.columns, self.rows);
        let (x, y, (top, bottom)) = (self.x.min(columns - 1), self.y, self.region);
        let (at, line) = (y * columns + x, y * columns..(y + 1) * columns);
        match (guest.mark, guest.between, c) {
            ('?', '\0', 'h' | 'l') => {
                let on = c == 'h';
                for number in core::mem::take(&mut guest.numbers) {
                    match number {
                        1 => guest.other_keys = on,
                        7 => guest.stays = !on,
                        25 => guest.hides_cursor = !on,
                        47 | 1047 | 1049 => self.other_screen(guest, on),
                        1048 if on => guest.saved = self.place(guest),
                        1048 => self.go_back(guest, guest.saved),
                        _ => {}
                    }
                }
            }
            ('\0', '!', 'p') => {
                (guest.pen, guest.letters, guest.other_keys) = Default::default();
                (guest.hides_cursor, guest.inserts, guest.stays) = Default::default();
                self.region = (0, rows);
            }
            ('\0' | '?', '\0', 'J') => match number(0) {
                0 => self.erase(at..columns * rows, blank),
                1 => self.erase(0..at + 1, blank),
                2 => self.erase(0..columns * rows, blank),
                _ => {}
            },
            ('\0' | '?', '\0', 'K') => match number(0) {
                0 => self.erase(at..line.end, blank),
                1 => self.erase(line.start..at + 1, blank),
                2 => self.erase(line, blank),
                _ => {}
            },
            ('\0', '\0', c) => match c {
                'A' | 'F' => {
                    self.y = y.saturating_sub(n).max(if y >= top { top } else { 0 });
                    self.x = if c == 'F' { 0 } else { x };
                }
                'B' | 'e' | 'E' => {
                    self.y = (y + n).min(if y < bottom { bottom } else { rows } - 1);
                    self.x = if c == 'E' { 0 } else { x };
                }
                'C' | 'a' => self.x = (x + n).min(columns - 1),
                'D' => self.x = x.saturating_sub(n),
                'G' | '`' => self.x = n.min(columns) - 1,
                'd' => (self.x, self.y) = (x, n.min(rows) - 1),
                'H' | 'f' => (self.x, self.y) = (number(1).clamp(1, columns) - 1, n.min(rows) - 1),
                'I' => self.x = ((x / 8 + n) * 8).min(columns - 1),
                'Z' => self.x = (x.div_ceil(8).saturating_sub(n)) * 8,
                '@' => self.shift(at..line.end, n, false, blank),
                'P' => self.shift(at..line.end, n, true, blank),
                'X' => self.erase(at..(at + n).min(line.end), blank),
                'L' | 'M' if (top..bottom).contains(&y) => {
                    self.scroll(y..bottom, n, c == 'M', blank);
                    self.x = 0;
                }
                'S' => self.scroll(top..bottom, n, true, blank),
                'T' if guest.numbers.len() == 1 => self.scroll(top..bottom, n, false, blank),
                'b' => if let Some(last) = guest.last {
                    (0..n.min(columns * rows)).for_each(|_| self.show(guest, last, true));
                },
                'h' | 'l' => if guest.numbers.contains(&4) {
                    guest.inserts = c == 'h';
                },
                'm' => guest.pen.change(&guest.numbers, guest.joined),
                'r' => {
                    let end = if number(1) == 0 { rows } else { number(1).min(rows) };
                    if n < end {
                        self.region = (n - 1, end);
                        (self.x, self.y) = (0, 0);
                    }
                }
                's' => guest.saved = self.place(guest),
                'u' => self.go_back(guest, guest.saved),
                _ => {}
            },
            _ => {}
        }
    }
    fn control(&mut self, process: u32, bytes: &[u8], only_down: bool) -> Option<String> {
        if let Some(mirror) = &self.tab.mirror {
            // Everything as it is, whoever shows it knows more sequences than this table. Only a line feed has to say what it does.
            match only_down {
                true => mirror.add(bytes),
                false => bytes.split_inclusive(|&b| b == b'\n').for_each(|line| match line.split_last() {
                    Some((b'\n', text)) => mirror.add(&[text, b"\r\n"].concat()),
                    _ => mirror.add(line),
                }),
            }
        }
        // It stays with the first one: what a program starts writes in between, and its end must not undo what the starter has set.
        let mut guest = self.guest.take().unwrap_or_else(|| Box::new(Guest { process, ..Guest::default() }));
        for part in bytes.utf8_chunks() {
            part.valid().chars().for_each(|c| self.feed(&mut guest, c, only_down));
            if !part.invalid().is_empty() {
                self.feed(&mut guest, '\u{fffd}', only_down);
            }
        }
        let title = guest.title.take();
        self.guest = Some(guest);
        title
    }
}

/// Spalten, Zeilen, Schreibstelle und ob sie zu sehen ist
pub fn size(tab: Option<u32>) -> (u32, u32, u32, u32, bool) {
    DESKTOP.lock().as_mut().and_then(|desktop| desktop.terminal(tab)).map_or((80, 25, 0, 0, true), |terminal|
        (terminal.columns as u32, terminal.rows as u32, terminal.x.min(terminal.columns - 1) as u32, terminal.y as u32,
            terminal.guest.as_ref().is_none_or(|guest| !guest.hides_cursor)))
}
/// Ausgabe eines Programms mit Steuerfolgen. Ein Zeichen darf nicht auf zwei Aufrufe verteilt sein, eine Folge schon.
pub fn control(process: &Process, bytes: &[u8], only_down: bool) {
    with(|desktop| if let Some(terminal) = desktop.terminal(process.tab()) {
        if let Some(name) = terminal.control(process.id, bytes, only_down) {
            terminal.name = name;
            desktop.each_console(super::Desktop::name_console);
        }
    });
}
/// Dieses Programm schreibt keine Steuerfolgen mehr. Was es eingestellt hat, gilt nicht mehr.
pub fn ended(process: &Process) {
    let is_guest = |terminal: &Terminal| terminal.guest.as_ref().is_some_and(|guest| guest.process == process.id);
    if !DESKTOP.lock().as_mut().and_then(|desktop| desktop.terminal(process.tab())).is_some_and(|terminal| is_guest(terminal)) {
        return;
    }
    with(|desktop| if let Some(terminal) = desktop.terminal(process.tab()).filter(|terminal| is_guest(terminal)) {
        terminal.leave();
        terminal.name.clear();
        desktop.each_console(super::Desktop::name_console);
    });
}

#[cfg(feature = "selftest")]
pub fn test() {
    let size = Terminal::size(640, 480);
    let new = || Terminal::new(size, crate::input::Tab::new(false));
    let line = |terminal: &Terminal, y: usize| -> String {
        let text: String = terminal.cells[y * terminal.columns..][..terminal.columns].iter().map(|&c| super::terminal::letter(c).unwrap_or(' ')).collect();
        text.trim_end().into()
    };
    // Eingabe, erste drei Zeilen, Schreibstelle
    for (text, lines, place) in [
        ("abc\r\ndef\u{1b}[H\u{1b}[Kx", ["x", "def", ""], (1, 0)),
        ("a\nb\n", ["a", " b", ""], (2, 2)),
        ("abcdef\u{1b}[3D\u{1b}[2P\u{1b}[1@", ["abc f", "", ""], (3, 0)),
        ("abcdef\u{1b}[1;3H\u{1b}[1K\u{1b}[2X", ["    ef", "", ""], (2, 0)),
        ("1\r\n2\r\n3\u{1b}[2;1H\u{1b}[L", ["1", "", "2"], (0, 1)),
        ("1\r\n2\r\n3\u{1b}[2;1H\u{1b}[M", ["1", "3", ""], (0, 1)),
        // Nur der Bereich rollt.
        ("1\r\n2\r\n3\u{1b}[1;2r\u{1b}[2;1H\nx", ["2", "x", "3"], (1, 1)),
        ("1\r\n2\r\n3\u{1b}[H\u{1b}M", ["", "1", "2"], (0, 0)),
        ("eins\u{1b}[?1049h\u{1b}[Hzwei\u{1b}[?1049l!", ["eins!", "", ""], (5, 0)),
        ("a\u{1b}7bcd\u{1b}8x", ["axcd", "", ""], (2, 0)),
        ("\u{1b}(0lqk\u{1b}(Bq", ["┌─┐q", "", ""], (4, 0)),
        ("a\u{1b}]0;Titel\u{7}b\u{1b}Pabc\u{1b}\\c\u{1b}[6n\u{1b}[c\u{1b}[>0q", ["abc", "", ""], (3, 0)),
        ("a\u{1b}[4hb\u{8}\u{8}c\u{1b}[3b", ["ccccab", "", ""], (4, 0)),
        ("e\u{301}日x", ["e日 x", "", ""], (4, 0)),
        ("\u{1b}[99999;99999H\u{1b}[65535A\u{1b}[65535Dx\u{1b}[0;0r\u{1b}[5;2r", ["x", "", ""], (0, 0)),
    ] {
        // Auf einmal und Zeichen für Zeichen muss dasselbe herauskommen.
        for whole in [true, false] {
            let mut terminal = new();
            if whole {
                terminal.control(1, text.as_bytes(), true);
            } else {
                text.chars().for_each(|c| _ = terminal.control(1, c.encode_utf8(&mut [0; 4]).as_bytes(), true));
            }
            let found = [0, 1, 2].map(|y| line(&terminal, y));
            assert!(found == lines && (terminal.x, terminal.y) == place, "{text:?}: {found:?} {:?}", (terminal.x, terminal.y));
        }
    }
    // Farben: Zahl, Palette, frei mischen in beiden Schreibweisen, umgekehrt
    let color = scheme::color;
    for (text, ink, back) in [("31", color(1), color(scheme::BACK)), ("1;31", color(9), color(scheme::BACK)), ("38;5;196;44", 0xff0000, color(4)), ("38;5;244", 0x808080, color(scheme::BACK)),
        ("48;2;1;2;3;93", color(11), 0x010203), ("38:2::10:20:30", 0x0a141e, color(scheme::BACK)), ("7", color(scheme::BACK), color(scheme::INK)), ("31;4:3;0", color(scheme::INK), color(scheme::BACK))] {
        let mut terminal = new();
        terminal.control(1, format!("\u{1b}[{text}mx").as_bytes(), true);
        assert!((terminal.looks[0].ink(), terminal.looks[0].back()) == (ink, back), "Farbe {text}");
    }
    let mut terminal = new();
    assert!(terminal.control(1, "\u{1b}]2;a\u{202e}b\u{1b}\\".as_bytes(), true).as_deref() == Some("ab"));
    // Beliebiges bringt nichts durcheinander, und danach ist alles wie vorher.
    let mut terminal = new();
    let size_of_line = terminal.columns;
    terminal.write("vorher\n");
    let mut seed = 1u32;
    let mut random = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed
    };
    terminal.control(1, b"\x1b[?1049h", true);
    for _ in 0..4000 {
        let signs = b"\x1b\x1b[[[?;;:0123456789ABCDEFGHIJKLMPSTXZ@`abdefhlmrsu78cM()0\r\n\t\x08xyz \xc3\xa4";
        let mut piece: Vec<u8> = (0..random() % 24).map(|_| signs[random() as usize % signs.len()]).collect();
        // Den ersten Bildschirm lässt es in Ruhe.
        piece.retain(|&b| b != b'c' && b != b'l');
        terminal.control(1, &piece, random() % 2 == 0);
        assert!(terminal.x <= terminal.columns && terminal.y < terminal.rows && terminal.region.0 < terminal.region.1 && terminal.region.1 <= terminal.rows);
        assert!(terminal.cells.len() == terminal.columns * terminal.rows && terminal.looks.len() == terminal.cells.len());
    }
    // Auch dann passt noch alles zusammen, wenn sich mittendrin die Größe ändert.
    let mut tiny = new();
    for (terminal, sizes) in [(&mut terminal, [(200, 200), (900, 700), size]), (&mut tiny, [(0, 0), (30, 30), size])] {
        for size in sizes {
            terminal.resize(size);
            terminal.control(1, "\u{1b}[2;3r\u{1b}[99;99Hx日z\u{1b}[H日\n".as_bytes(), false);
            assert!(terminal.cells.len() == terminal.columns * terminal.rows && terminal.x <= terminal.columns && terminal.y < terminal.rows);
        }
    }
    terminal.leave();
    assert!(terminal.columns == size_of_line && line(&terminal, 0) == "vorher" && (terminal.x, terminal.y, terminal.region) == (0, 1, (0, terminal.rows)));
    terminal.write("x");
    assert!(terminal.looks[terminal.columns] == Look::default());
}
