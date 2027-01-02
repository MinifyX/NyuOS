// SPDX-License-Identifier: GPL-2.0-or-later
//! Pseudo consoles: a tab nobody sees. What its programs write goes into a pipe as text with control sequences, and what comes out of
//! another pipe counts as typed. That is how terminals in other programs work (`CreatePseudoConsole`).
//!
//! The kernel keeps the same table of characters as for a visible tab, so every question about size and cursor has an answer. Programs
//! that use control sequences are passed on unchanged, for all others the kernel writes the sequences itself.
//!
//! Locks: `Mirror::bytes` comes last, nobody takes another lock while holding it.
use crate::{desktop::{self, keys::LINE_FEED}, input::{self, Stroke, Tab}, pipe::End, process::{self, Process}, scheduler::{self, Event, Mutex, FOREVER}, time};
use alloc::{string::String, sync::Arc, vec::Vec};
use core::sync::atomic::{AtomicBool, Ordering::{Relaxed, SeqCst}};
use nt::{console::{KEYS_AS_TEXT, LINES}, Status};

/// More than this waits for the reader of the pipe.
const MOST: usize = 256 * 1024;
const ESCAPE: char = '\u{1b}';

/// What was written and is not in the pipe yet
pub struct Mirror {
    bytes: Mutex<Vec<u8>>,
    more: Event,
    room: Event,
    /// Nothing will be added, or nobody reads any more.
    over: AtomicBool,
    /// The last program takes it along.
    released: AtomicBool,
}
impl Mirror {
    pub fn add(&self, text: &[u8]) {
        if text.is_empty() || self.over.load(Relaxed) {
            return;
        }
        let mut bytes = self.bytes.lock();
        // Without room the rest is lost, but programs wait before that, see `settle`.
        if bytes.len() < 4 * MOST && bytes.try_reserve(text.len()).is_ok() {
            bytes.extend_from_slice(text);
        }
        drop(bytes);
        self.more.signal();
    }
    /// A program has written. It goes on once there is room again. Nobody may hold a lock here.
    pub fn settle(&self) {
        loop {
            let turn = self.room.turn();
            if self.bytes.lock().len() < MOST || self.over.load(Relaxed) || scheduler::program_is_ending() {
                return;
            }
            self.room.wait_change(turn, FOREVER);
        }
    }
    fn end(&self) {
        self.over.store(true, Relaxed);
        self.more.signal();
        self.room.signal();
    }
    fn pump(&self, pipe: &End) {
        loop {
            self.more.wait(FOREVER);
            loop {
                let part = core::mem::take(&mut *self.bytes.lock());
                self.room.signal();
                if part.is_empty() {
                    break;
                }
                let mut at = 0;
                let sent = pipe.write(part.len(), None, |piece| {
                    piece.copy_from_slice(&part[at..at + piece.len()]);
                    at += piece.len();
                    Ok(())
                });
                if sent.is_err() {
                    return self.end();
                }
            }
            if self.over.load(Relaxed) {
                return;
            }
        }
    }
}

/// What the handle stands for. Once nobody has it any more, the programs inside end and the pipes close.
pub struct Pseudo {
    pub tab: Arc<Tab>,
    /// Until the first program starts. Before that nobody may be connected to the pipes yet.
    pipes: Mutex<Option<[Arc<End>; 2]>>,
    /// Goes on where the cursor of the other side is.
    inherits: bool,
}
impl Drop for Pseudo {
    fn drop(&mut self) {
        self.tab.close();
    }
}

fn is_size([columns, rows]: [u32; 2]) -> bool {
    columns != 0 && rows != 0
}
impl Pseudo {
    /// The first pipe is read, the second written.
    pub fn new(size: [u32; 2], pipes: [Arc<End>; 2], inherits: bool) -> Result<Self, Status> {
        // In the background only the one who ordered something gets an answer.
        if !is_size(size) || pipes.iter().any(|pipe| pipe.is_background()) {
            return Err(Status::INVALID_PARAMETER);
        }
        let tab = Tab::pseudo(Arc::new(Mirror { bytes: Mutex::new(Vec::new()), more: Event::new(false), room: Event::new(true), over: AtomicBool::new(false), released: AtomicBool::new(false) }));
        if !desktop::add_unseen(&tab, size) {
            return Err(Status::NOT_SUPPORTED);
        }
        let new = Pseudo { tab, pipes: Mutex::new(Some(pipes)), inherits };
        // From here on closing cleans up.
        if input::start(&new.tab) { Ok(new) } else {
            desktop::remove_unseen(new.tab.number);
            Err(Status::NO_MEMORY)
        }
    }
    pub fn resize(&self, size: [u32; 2]) -> Result<(), Status> {
        if !is_size(size) {
            return Err(Status::INVALID_PARAMETER);
        }
        desktop::resize_unseen(self.tab.number, size);
        Ok(())
    }
    pub fn release(&self) {
        if let Some(mirror) = &self.tab.mirror {
            mirror.released.store(true, SeqCst);
        }
        close_empty(&self.tab);
    }
    /// For a new program. The first one starts the exchange with the pipes.
    pub fn enter(&self) -> Result<Arc<Tab>, Status> {
        let Some(mirror) = self.tab.mirror.clone().filter(|_| !self.tab.is_closed()) else { return Err(Status::INVALID_HANDLE) };
        if let Some([input, output]) = self.pipes.lock().take() {
            // Whoever shows it starts with an empty screen as well, or says where the cursor is.
            let inherits = self.inherits;
            mirror.add(if inherits { b"\x1b[6n" } else { b"\x1b[2J\x1b[m\x1b[H" });
            let tab = self.tab.clone();
            scheduler::spawn("Pseudokonsole", scheduler::NORMAL, move || mirror.pump(&output)).ok_or(Status::NO_MEMORY)?;
            scheduler::spawn("Pseudokonsole", scheduler::NORMAL, move || listen(&tab, &input, inherits)).ok_or(Status::NO_MEMORY)?;
        }
        Ok(self.tab.clone())
    }
}
/// A program has ended and has nothing more to say.
pub fn left(process: &Process) {
    process.left.store(true, SeqCst);
    if let Some(tab) = &process.tab {
        close_empty(tab);
    }
}
fn close_empty(tab: &Tab) {
    if tab.mirror.as_ref().is_none_or(|mirror| !mirror.released.load(SeqCst)) {
        return;
    }
    // Each says it is gone before it looks for others, so the last one finds nobody.
    let mut empty = true;
    scheduler::visit_programs(|thread| empty &= thread.process.tab() != Some(tab.number) || thread.process.left.load(SeqCst));
    if empty {
        tab.close();
    }
}
/// The tab was closed: nobody is left inside.
pub fn closed(tab: &Tab) {
    process::terminate_tab(tab.number, Status::CONTROL_C_EXIT);
    desktop::remove_unseen(tab.number);
    if let Some(mirror) = &tab.mirror {
        mirror.end();
    }
}

/// Types what comes out of the pipe until the other side closes it.
fn listen(tab: &Tab, pipe: &End, mut asked: bool) {
    let (mut piece, mut kept) = ([0; 1024], Vec::new());
    while !tab.is_closed() {
        let count = match pipe.read(&mut piece) {
            Ok((count, _)) => count,
            // Started before anybody connected
            Err(Status::PIPE_LISTENING | Status::PIPE_EMPTY) => {
                scheduler::sleep_until(time::now() + 20 * time::MILLISECOND);
                continue;
            }
            Err(_) => return,
        };
        kept.extend_from_slice(&piece[..count]);
        let whole = match core::str::from_utf8(&kept) {
            Ok(_) => kept.len(),
            // The rest of the character comes with the next piece.
            Err(error) if error.error_len().is_none() => error.valid_up_to(),
            Err(_) => kept.len(),
        };
        let mut text = String::from_utf8_lossy(&kept[..whole]).into_owned();
        kept.drain(..whole);
        // The answer to the question about the cursor is not for the program.
        if let Some((at, end, place)) = answer(&text).filter(|_| asked) {
            desktop::place_unseen(tab.number, place);
            text.replace_range(at..end, "");
            asked = false;
        }
        enter_text(tab, &text);
    }
}
/// Where in the text a cursor position stands, and which: column and row from 0
fn answer(text: &str) -> Option<(usize, usize, [u32; 2])> {
    text.match_indices("\u{1b}[").find_map(|(at, _)| {
        let (numbers, _) = text[at + 2..].split_once('R')?;
        let (row, column) = numbers.split_once(';')?;
        let number = |text: &str| text.parse::<u32>().ok()?.checked_sub(1);
        Some((at, at + 3 + numbers.len(), [number(column)?, number(row)?]))
    })
}
/// A key by its control sequence: number, character for programs that read lines and the keys held with it
struct Special {
    code: u8,
    c: Option<char>,
    held: u32,
}
fn enter_text(tab: &Tab, mut text: &str) {
    while let Some(first) = text.chars().next() {
        if tab.single().is_some_and(|mode| mode & LINES == 0 && mode & KEYS_AS_TEXT != 0) {
            // The program knows the sequences itself. They stay in one piece.
            tab.wait_room(text.len());
            return tab.type_text(&text.replace('\n', LINE_FEED.encode_utf8(&mut [0; 4])));
        }
        let (length, special) = if first == ESCAPE { sequence(text) } else { (first.len_utf8(), None) };
        let (part, rest) = text.split_at(length);
        text = rest;
        tab.wait_room(part.len());
        match special {
            Some(Special { code, c, held }) => tab.type_key(c, Stroke { code, scan: 0, down: true, held, c: '\0' }),
            None => for c in part.chars() {
                tab.type_char(match c {
                    '\r' => '\n',
                    '\n' => LINE_FEED,
                    '\u{7f}' => '\u{8}',
                    '\u{8}' => desktop::BACK_WORD,
                    c => c,
                });
            },
        }
    }
}
/// Length of the sequence at the start and what it stands for. Alone it is the key itself.
fn sequence(text: &str) -> (usize, Option<Special>) {
    const SHIFT: u32 = 0x10;
    const CONTROL: u32 = 8;
    const ALT: u32 = 2;
    let bytes = text.as_bytes();
    let start = match bytes.get(1) {
        Some(b'[') => 2,
        Some(b'O') if bytes.len() > 2 => 2,
        _ => return (1, None),
    };
    let Some(end) = bytes[start..].iter().position(|b| (0x40..=0x7e).contains(b)).map(|at| start + at) else { return (1, None) };
    let mut numbers = text[start..end].split(';').map(|number| number.parse::<u32>().unwrap_or(0));
    let (number, with) = (numbers.next().unwrap_or(0), numbers.next().unwrap_or(1).saturating_sub(1));
    let held = if with & 1 != 0 { SHIFT } else { 0 } | if with & 2 != 0 { ALT } else { 0 } | if with & 4 != 0 { CONTROL } else { 0 };
    let control = with & 4 != 0;
    let key = |code: u8, plain: char, other: char| Some((code, Some(if control { other } else { plain })));
    let found = match (bytes[end], number) {
        (b'A', _) => key(0x26, desktop::EARLIER, desktop::EARLIER),
        (b'B', _) => key(0x28, desktop::LATER, desktop::LATER),
        (b'C', _) => key(0x27, desktop::RIGHT, desktop::WORD_RIGHT),
        (b'D', _) => key(0x25, desktop::LEFT, desktop::WORD_LEFT),
        (b'H', _) | (b'~', 1) => key(0x24, desktop::HOME, desktop::DELETE_BEFORE),
        (b'F', _) | (b'~', 4) => key(0x23, desktop::END, desktop::DELETE_AFTER),
        (b'~', 3) => key(0x2e, desktop::DELETE, desktop::DELETE_WORD),
        (b'Z', _) => return (end + 1, Some(Special { code: 9, c: Some(desktop::TAB_BACK), held: SHIFT })),
        // With another number it is where the cursor is, not F3.
        (last @ b'P'..=b'S', 0 | 1) => Some((0x70 + last - b'P', None)),
        (b'~', 2) => Some((0x2d, None)),
        (b'~', 5) => Some((0x21, None)),
        (b'~', 6) => Some((0x22, None)),
        (b'~', number) => [15, 17, 18, 19, 20, 21, 23, 24].iter().position(|&other| other == number).map(|at| (0x74 + at as u8, None)),
        _ => None,
    };
    // Answers to questions and other unknown ones are nothing a line could use.
    let (code, c) = found.unwrap_or((0, None));
    (end + 1, Some(Special { code, c, held }))
}

#[cfg(feature = "selftest")]
pub fn test() {
    for (text, length, code, c, held) in [("\u{1b}[A", 3, 0x26, Some(desktop::EARLIER), 0), ("\u{1b}[1;5Dx", 6, 0x25, Some(desktop::WORD_LEFT), 8),
        ("\u{1b}OPq", 3, 0x70, None, 0), ("\u{1b}[24;2~", 7, 0x7b, None, 0x10), ("\u{1b}[3~", 4, 0x2e, Some(desktop::DELETE), 0), ("\u{1b}[Z", 3, 9, Some(desktop::TAB_BACK), 0x10),
        ("\u{1b}[12;40R", 8, 0, None, 0)] {
        let (found, special) = sequence(text);
        let special = special.expect(text);
        assert!((found, special.code, special.c) == (length, code, c) && (text.ends_with('R') || special.held == held), "{text:?}");
    }
    assert!(answer("ab\u{1b}[3;7Rc") == Some((2, 8, [6, 2])) && answer("\u{1b}[A").is_none());
    for text in ["\u{1b}", "\u{1b}x", "\u{1b}[1;", "\u{1b}O"] {
        assert!(matches!(sequence(text), (1, None)), "{text:?}");
    }
}
