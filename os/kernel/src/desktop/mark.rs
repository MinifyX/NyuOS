// SPDX-License-Identifier: GPL-2.0-or-later
//! Markieren und Kopieren in der Konsole. Die Markierung gilt für genau das, was beim Markieren dastand: Rollt es nach oben, geht sie mit,
//! steht dort etwas anderes, ist sie weg. So kopiert niemand etwas, das er nicht gesehen hat.
use super::{escape, terminal::{cell, letter, Terminal, PADDING, WRAPS}, *};
use crate::clipboard;
use core::ops::Range;

#[derive(Default)]
pub struct Mark {
    /// Hier fing die Maus an, gezählt in Stellen ab der ersten.
    from: usize,
    range: Range<usize>,
    /// Was dort stand
    seen: Vec<u32>,
    /// Wann und wo zuletzt geklickt wurde
    click: (u64, usize),
}
impl Mark {
    /// Der ganze Inhalt ist um so viele Stellen nach oben gerollt.
    pub fn rolled(&mut self, by: usize) {
        self.from = self.from.saturating_sub(by);
        let gone = by.saturating_sub(self.range.start).min(self.seen.len());
        self.seen.drain(..gone);
        self.range = self.range.start.saturating_sub(by)..self.range.end.saturating_sub(by);
    }
    pub fn clear(&mut self) {
        (self.range, self.seen) = Default::default();
    }
}

impl Terminal {
    /// Zwischen welchen Stellen ein Punkt im Fenster liegt, und welche darunter ist
    fn spot(&self, (x, y): (i32, i32)) -> (usize, usize) {
        let ((w, h), (x, y)) = (cell(), (x - PADDING, y - PADDING));
        let row = (y.max(0) / h).min(self.rows as i32 - 1) as usize * self.columns;
        let last = self.columns as i32;
        (row + ((x.max(0) + w / 2) / w).min(last) as usize, row + (x.max(0) / w).min(last - 1) as usize)
    }
    fn mark(&mut self, range: Range<usize>) {
        self.mark.seen = self.cells[range.clone()].iter().map(|cell| cell & !WRAPS).collect();
        self.mark.range = range;
    }
    /// Was markiert ist, leer heißt nichts.
    pub fn marked(&mut self) -> Range<usize> {
        let mark = &self.mark;
        let same = self.cells.get(mark.range.clone()).is_some_and(|cells| cells.iter().map(|cell| cell & !WRAPS).eq(mark.seen.iter().copied()));
        if !same {
            self.mark.clear();
        }
        self.mark.range.clone()
    }
    /// Ein Klick hebt die Markierung auf, der zweite auf dieselbe Stelle markiert das Wort. `true`: Jetzt lässt sich ziehen.
    pub fn press_mark(&mut self, at: (i32, i32), now: u64) -> bool {
        let (between, under) = self.spot(at);
        let double = self.mark.click.1 == under && now - self.mark.click.0 < DOUBLE_CLICK;
        self.mark = Mark { from: between, click: (if double { 0 } else { now }, under), ..Mark::default() };
        if !double {
            return true;
        }
        let columns = self.columns;
        let is_word = |i: usize| letter(self.cells[i]).is_some_and(|c| c != ' ');
        let goes_on = |i: usize| i % columns != 0 || self.cells[i - 1] & WRAPS != 0;
        if is_word(under) {
            let (mut start, mut end) = (under, under + 1);
            while start > 0 && goes_on(start) && is_word(start - 1) {
                start -= 1;
            }
            while end < self.cells.len() && goes_on(end) && is_word(end) {
                end += 1;
            }
            self.mark(start..end);
        }
        false
    }
    pub fn drag_mark(&mut self, at: (i32, i32)) {
        let (from, to) = (self.mark.from.min(self.cells.len()), self.spot(at).0);
        self.mark(from.min(to)..from.max(to));
    }
    /// Der markierte Text, danach ist nichts mehr markiert. Umbrochene Zeilen sind wieder eine, Leeres am Ende einer Zeile fällt weg.
    pub fn take_marked(&mut self) -> Option<String> {
        let range = self.marked();
        self.mark.clear();
        if range.is_empty() {
            return None;
        }
        let (mut text, mut line) = (String::new(), String::new());
        for i in range.clone() {
            match letter(self.cells[i]) {
                Some(c) => line.push(c),
                // Die zweite Hälfte eines breiten Zeichens
                None if self.guest.is_some() && i % self.columns != 0 && letter(self.cells[i - 1]).is_some_and(|c| escape::width(c) == 2) => {}
                None => line.push(' '),
            }
            if (i + 1) % self.columns == 0 && self.cells[i] & WRAPS == 0 {
                text.push_str(line.trim_end());
                line.clear();
                if i + 1 < range.end {
                    text.push_str("\r\n");
                }
            }
        }
        text.push_str(line.trim_end());
        Some(text)
    }
}

impl Desktop {
    fn in_console(&self) -> (i32, i32) {
        let client = self.find(self.console.window).map_or(Rect::default(), Window::client);
        (self.pointer.0 - client.left, self.pointer.1 - client.top)
    }
    pub fn press_console(&mut self) {
        let at = self.in_console();
        if self.console.front().is_some_and(|terminal| terminal.press_mark(at, time::now())) {
            self.drag = Some(Drag::Mark);
        }
    }
    pub fn drag_console(&mut self) {
        let at = self.in_console();
        if let Some(terminal) = self.console.front() {
            terminal.drag_mark(at);
        }
    }
    /// `true`, wenn etwas markiert war.
    pub fn copy_marked(&mut self) -> bool {
        let Some(text) = self.console.front().and_then(Terminal::take_marked) else { return false };
        if !text.is_empty() {
            clipboard::set_text(&text);
        }
        true
    }
    /// Strg+C kopiert, wenn etwas markiert ist, sonst bricht es ab. Bei der Vorlage „macOS“ kopiert nur ⌘C. Jede andere Taste hebt die
    /// Markierung auf. `true`: Das Programm in der Konsole bekommt diese Taste nicht.
    pub fn mark_key(&mut self, key: &Key, keyboard: &Keyboard) -> bool {
        if !key.down || matches!(key.code, 0x10..=0x12 | 0x14 | 0x5b | 0x5c | 0xa0..=0xa5) {
            return false;
        }
        let control = keyboard.control && !keyboard.alt && !keyboard.alt_gr;
        let copies = control && (key.code == b'C' && !shortcuts::template().is_mac() || key.code == 0x2d);
        let done = if copies {
            self.copy_marked()
        } else {
            self.console.front().is_some_and(|terminal| {
                let had = !terminal.marked().is_empty();
                terminal.mark.clear();
                had && key.code == 0x1b
            })
        };
        if done {
            // Gehalten wiederholt sie sich. Ohne Markierung bräche Strg+C dann doch ab.
            let (word, bit) = (usize::from(key.code) / 64, 1u64 << (key.code % 64));
            self.keys[word] &= !bit;
            self.seen[word] &= !bit;
            self.held[word] |= bit;
        }
        done
    }
}

#[cfg(feature = "selftest")]
pub fn test() {
    use crate::input::Tab;
    let (w, h) = cell();
    let new = |columns: i32, rows: i32| Terminal::new((columns * w + 2 * PADDING, rows * h + 2 * PADDING), Tab::new(false));
    let at = |column: i32, row: i32| (PADDING + column * w + 1, PADDING + row * h + 1);
    let second = 1000 * MILLISECOND;
    let drag = |terminal: &mut Terminal, from: (i32, i32), to: (i32, i32)| {
        terminal.mark.click = (0, 0);
        assert!(terminal.press_mark(at(from.0, from.1), second));
        terminal.drag_mark(at(to.0, to.1));
    };
    let mut terminal = new(10, 4);
    terminal.write("eins zwei\nabcdefghijklm\n");
    // Vorwärts, rückwärts, über Zeilen und über einen Umbruch
    for (from, to, wanted) in [((5, 0), (9, 0), "zwei"), ((9, 0), (5, 0), "zwei"), ((5, 0), (3, 1), "zwei\r\nabc"), ((8, 1), (3, 2), "ijklm"), ((0, 0), (30, 9), "eins zwei\r\nabcdefghijklm\r\n")] {
        drag(&mut terminal, from, to);
        assert!(terminal.take_marked().as_deref() == Some(wanted) && terminal.take_marked().is_none(), "{from:?} bis {to:?}");
    }
    // Ein Klick markiert nichts, zwei das Wort, auch über den Umbruch.
    assert!(terminal.press_mark(at(6, 0), 5 * second) && terminal.marked().is_empty());
    assert!(!terminal.press_mark(at(6, 0), 5 * second + 1) && terminal.take_marked().as_deref() == Some("zwei"));
    assert!(terminal.press_mark(at(1, 2), 9 * second) && !terminal.press_mark(at(1, 2), 9 * second + 1) && terminal.take_marked().as_deref() == Some("abcdefghijklm"));
    // Neue Zeilen schieben sie mit, bis sie oben hinaus ist. Was sich darin ändert, hebt sie auf.
    drag(&mut terminal, (0, 1), (3, 1));
    terminal.write("neu\n");
    assert!(terminal.marked() == (0..3) && terminal.take_marked().as_deref() == Some("abc"));
    drag(&mut terminal, (8, 0), (2, 1));
    terminal.write("neu\n");
    assert!(terminal.take_marked().as_deref() == Some("kl"));
    drag(&mut terminal, (0, 0), (2, 0));
    terminal.write("neu\n");
    assert!(terminal.take_marked().is_none());
    terminal.clear();
    terminal.write("50 %");
    drag(&mut terminal, (0, 0), (4, 0));
    terminal.write("\r51 %");
    assert!(terminal.take_marked().is_none());
}
