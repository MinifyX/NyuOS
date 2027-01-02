// SPDX-License-Identifier: GPL-2.0-or-later
//! Inhalt der Konsole. Geschrieben wird nur in eine Tabelle, gezeichnet erst beim nächsten
//! Bildaufbau und nur, was sich geändert hat. Viel Ausgabe kostet so kaum Zeit. Steuerfolgen siehe `escape`.
use crate::input::Tab;
use super::{escape::{width, Guest, Look}, lines, mark::Mark, scheme};
use grafik::{mix, theme::TASKBAR, Canvas, Rect, Surface, TextCache, CONSOLE};
use alloc::{boxed::Box, string::String, sync::Arc, vec, vec::Vec};
use core::ops::Range;
use nt::{option::*, window::TITLE_BAR};

pub const PADDING: i32 = 12;
const COLUMNS: i32 = 104;
const ROWS: i32 = 30;
/// Markiert die Schreibstelle
const CURSOR: u32 = 1 << 31;
/// An der letzten Stelle einer Zeile: Der Text geht in der nächsten weiter. So rollt es von selbst mit.
pub const WRAPS: u32 = 1 << 30;
/// Mit der Maus markiert, steht nur in `shown`.
const MARKED: u32 = 1 << 29;
/// Die zweite Hälfte des breiten Zeichens davor, steht nur in `shown`.
const HALF: u32 = 1 << 28;
/// Mehr passt auch auf einem großen Bildschirm nicht sinnvoll hin.
const MOST: (i32, i32) = (500, 200);

pub struct Terminal {
    pub tab: Arc<Tab>,
    /// Wie ihn ein Programm benannt hat, und wie der Server oder das Programm, dessen Steuerfolgen gelten
    pub title: String,
    pub name: String,
    pub(super) columns: usize,
    pub(super) rows: usize,
    /// Unicode, 0 = leer
    pub(super) cells: Vec<u32>,
    pub(super) looks: Vec<Look>,
    /// Was davon schon im Bild ist
    shown: Vec<(u32, Look)>,
    /// Nur diese Zeilen rollen, die letzte zählt nicht mehr dazu.
    pub(super) region: (usize, usize),
    /// Das Programm, dessen Steuerfolgen gerade gelten
    pub(super) guest: Option<Box<Guest>>,
    /// Spalte darf am rechten Rand gleich hinter der letzten stehen.
    pub(super) x: usize,
    pub(super) y: usize,
    /// So viele Stellen vor der ersten steht die Schreibstelle, siehe `step`.
    above: usize,
    fresh: bool,
    pub mark: Mark,
}

pub fn cell() -> (i32, i32) {
    (CONSOLE.advance('0', scheme::size()), CONSOLE.line(scheme::size()))
}

/// Das Zeichen an einer Stelle, `None` ist leer.
pub(super) fn letter(cell: u32) -> Option<char> {
    char::from_u32(cell & !(CURSOR | WRAPS | MARKED | HALF)).filter(|&c| c != '\0')
}
/// So viele Spalten und Zeilen passen hinein. Zwei Spalten braucht ein breites Zeichen.
fn grid(size: (i32, i32)) -> (usize, usize) {
    let (w, h) = cell();
    (((size.0 - 2 * PADDING) / w).clamp(2, MOST.0) as usize, ((size.1 - 2 * PADDING) / h).clamp(1, MOST.1) as usize)
}
/// Bringt einen Bildschirm auf eine andere Größe und liefert, wo die Schreibstelle dann ist. Wird es zu eng, fällt oben etwas
/// weg. `flows`: Umbrochene Zeilen werden neu umbrochen, sonst enden sie am Rand.
pub(super) fn refit(cells: &mut Vec<u32>, looks: &mut Vec<Look>, old: usize, (columns, rows): (usize, usize), (x, y): (usize, usize), flows: bool) -> (usize, usize) {
    let is_free = |i: usize| cells[i] & !WRAPS == 0 && looks[i] == Look::default();
    let used = (0..cells.len()).rfind(|&i| !is_free(i)).map_or(0, |i| i / old).max(y);
    let (at, mut place) = (y * old + x, (0, 0));
    // Was in jeder neuen Zeile steht, und ob es in der nächsten weitergeht
    let mut new: Vec<(Range<usize>, bool)> = Vec::new();
    let mut from = 0;
    while from <= used * old {
        let mut end = from + old;
        while flows && end < cells.len() && cells[end - 1] & WRAPS != 0 {
            end += old;
        }
        let here = (from..end).contains(&(y * old));
        let mut filled = (from..end).rfind(|&i| !is_free(i)).map_or(from, |i| i + 1).max(if here { at } else { 0 });
        if !flows {
            filled = filled.min(from + columns);
        }
        if here {
            let on = at.min(filled) - from;
            // Am Ende einer vollen Zeile steht sie noch dort, siehe `step`.
            let down = if from + on == filled { on.saturating_sub(1) / columns } else { on / columns };
            place = (on - down * columns, new.len() + down);
        }
        loop {
            let next = (from + columns).min(filled);
            new.push((from..next, next < filled));
            from = next;
            if from >= filled {
                break;
            }
        }
        from = end;
    }
    let gone = new.len().saturating_sub(rows).min(place.1);
    let (mut new_cells, mut new_looks) = (vec![0; columns * rows], vec![Look::default(); columns * rows]);
    for (row, (part, wraps)) in new.drain(..).skip(gone).take(rows).enumerate() {
        let to = row * columns..row * columns + part.len();
        new_cells[to.clone()].copy_from_slice(&cells[part.clone()]);
        new_looks[to.clone()].copy_from_slice(&looks[part]);
        new_cells[to].iter_mut().for_each(|cell| *cell &= !WRAPS);
        if wraps {
            new_cells[(row + 1) * columns - 1] |= WRAPS;
        }
    }
    (*cells, *looks) = (new_cells, new_looks);
    (place.0, place.1 - gone)
}

impl Terminal {
    /// Größe des Inhalts in Punkten, passend zum Bildschirm
    pub fn size(width: i32, height: i32) -> (i32, i32) {
        let (w, h) = cell();
        let columns = ((width - 80) / w).clamp(20, COLUMNS);
        let rows = ((height - TASKBAR - TITLE_BAR - 60) / h).clamp(5, ROWS);
        (columns * w + 2 * PADDING, rows * h + 2 * PADDING)
    }
    pub fn new(size: (i32, i32), tab: Arc<Tab>) -> Self {
        let (columns, rows) = grid(size);
        Terminal { tab, title: String::new(), name: String::new(), columns, rows, cells: vec![0; columns * rows], looks: vec![Look::default(); columns * rows],
            shown: vec![Default::default(); columns * rows], region: (0, rows), guest: None,
            x: 0, y: 0, above: 0, fresh: true, mark: Mark::default() }
    }

    /// Der Inhalt des Fensters hat jetzt diese Größe.
    pub fn resize(&mut self, size: (i32, i32)) {
        self.fit_grid(grid(size));
    }
    /// The same with columns and rows
    pub fn fit(&mut self, [columns, rows]: [u32; 2]) {
        self.fit_grid((columns.clamp(2, MOST.0 as u32) as usize, rows.clamp(1, MOST.1 as u32) as usize));
    }
    fn fit_grid(&mut self, new: (usize, usize)) {
        let old = self.columns;
        if new != (old, self.rows) {
            // Den zweiten Bildschirm zeichnet sein Programm selbst neu, umbrochen wird nur der erste.
            let kept = self.guest.as_mut().and_then(|guest| guest.first_screen());
            let flows = kept.is_none();
            if let Some((cells, looks, place)) = kept {
                *place = refit(cells, looks, old, new, *place, true);
            }
            (self.x, self.y) = refit(&mut self.cells, &mut self.looks, old, new, (self.x, self.y), flows);
            (self.columns, self.rows) = new;
            self.region = (0, self.rows);
            self.shown = vec![Default::default(); self.cells.len()];
            self.mark = Mark::default();
            self.tab.resized(new.0 as u32, new.1 as u32);
        }
        self.redraw();
    }
    /// Das Bild ist neu, also alles noch einmal zeichnen.
    pub fn redraw(&mut self) {
        self.fresh = true;
        self.shown.fill(Default::default());
    }
    pub fn clear(&mut self) {
        self.cells.fill(0);
        self.looks.fill(Look::default());
        (self.x, self.y, self.above) = (0, 0, 0);
    }
    /// Rückt die Schreibstelle weiter, auch über Umbrüche. Der Anfang einer sehr langen Zeile ist vielleicht schon
    /// nach oben hinaus. Dann bleibt sie in der Ecke, und der Rückweg stimmt trotzdem.
    pub fn step(&mut self, by: isize) {
        let at = (self.y * self.columns + self.x) as isize - self.above as isize + by;
        self.above = (-at).max(0) as usize;
        let at = (at.max(0) as usize).min(self.cells.len());
        (self.y, self.x) = (at / self.columns, at % self.columns);
        // Am Ende einer vollen Zeile steht sie noch dort, sonst wäre nach der Eingabetaste eine Zeile leer.
        let free = |row: &[u32]| row.iter().all(|&cell| cell == 0);
        if self.x == 0 && self.y > 0 && (at == self.cells.len() || by >= 0 && free(&self.cells[at..at + self.columns])) {
            (self.y, self.x) = (self.y - 1, self.columns);
        }
        if self.tab.mirror.is_some() {
            self.tell(&self.place_text());
        }
    }
    pub fn keep_line(&mut self) {
        let line = self.y * self.columns..(self.y + 1) * self.columns;
        self.cells.copy_within(line.clone(), 0);
        self.looks.copy_within(line, 0);
        self.cells[self.columns..].fill(0);
        self.looks[self.columns..].fill(Look::default());
        (self.y, self.above) = (0, 0);
    }
    /// For whoever shows a pseudo console
    pub(super) fn tell(&self, text: &str) {
        if let Some(mirror) = &self.tab.mirror {
            mirror.add(text.as_bytes());
        }
    }
    /// The cursor as a control sequence
    fn place_text(&self) -> String {
        alloc::format!("\u{1b}[{};{}H", self.y + 1, self.x.min(self.columns - 1) + 1)
    }
    pub fn write(&mut self, text: &str) {
        self.above = 0;
        if self.tab.mirror.is_none() {
            return text.chars().for_each(|c| self.put(c));
        }
        // The same for a terminal that only knows control sequences
        let mut all = String::new();
        for c in text.chars() {
            let from = self.x;
            self.put(c);
            match c {
                '\n' => all.push_str("\r\n"),
                '\u{c}' => all.push_str("\u{1b}[2J\u{1b}[H"),
                '\t' => (from % 8..8).for_each(|_| all.push(' ')),
                // Also back over a break
                '\u{8}' => all.extend([&*self.place_text(), "\u{1b}[X"]),
                '\r' => all.push(c),
                c if c.is_control() || c == '\u{feff}' => {}
                c => all.push(c),
            }
        }
        self.tell(&all);
    }
    fn put(&mut self, c: char) {
        match c {
            '\n' => self.newline(),
            '\r' => self.x = 0,
            '\u{c}' => self.clear(), // so leert `cls`
            '\t' => (self.x % 8..8).for_each(|_| self.put(' ')),
            '\u{8}' => {
                // Auch über einen Umbruch zurück
                if self.x > 0 {
                    self.x -= 1;
                } else if self.y > 0 {
                    (self.x, self.y) = (self.columns - 1, self.y - 1);
                }
                self.set(0, Look::default());
            }
            // Programme für .NET schicken vor dem ersten Text die Marke für UTF-8. Sie hat keine Breite.
            c if c.is_control() || c == '\u{feff}' => {}
            c => {
                let wide = width(c);
                if self.x + wide > self.columns {
                    self.wrap();
                    self.newline();
                }
                for part in 0..wide {
                    self.set(if part == 0 && c != ' ' { c.into() } else { 0 }, Look::default());
                    self.x += 1;
                }
            }
        }
    }
    fn newline(&mut self) {
        self.x = 0;
        self.down(Look::default());
    }
    /// Diese Zeile geht in der nächsten weiter.
    pub(super) fn wrap(&mut self) {
        self.cells[(self.y + 1) * self.columns - 1] |= WRAPS;
    }
    /// An der Schreibstelle
    pub(super) fn set(&mut self, value: u32, look: Look) {
        let at = self.y * self.columns + self.x;
        (self.cells[at], self.looks[at]) = (value, look);
    }
    /// Eine Zeile nach unten, am Ende des Bereichs rollt er. `blank`: so sehen neue Stellen aus.
    pub(super) fn down(&mut self, blank: Look) {
        if self.y + 1 == self.region.1 {
            self.scroll(self.region.0..self.region.1, 1, true, blank);
        } else if self.y + 1 < self.rows {
            self.y += 1;
        }
    }
    /// Rollt diese Zeilen um so viele nach oben oder unten.
    pub(super) fn scroll(&mut self, rows: Range<usize>, by: usize, up: bool, blank: Look) {
        let (start, end, by) = (rows.start * self.columns, rows.end * self.columns, by.min(rows.len()) * self.columns);
        self.shift(start..end, by, up, blank);
    }
    /// Verschiebt Stellen zum Anfang oder zum Ende hin, frei wird leer.
    pub(super) fn shift(&mut self, cells: Range<usize>, by: usize, back: bool, blank: Look) {
        let (start, end, by) = (cells.start, cells.end, by.min(cells.len()));
        let (from, to, free) = if back { (start + by..end, start, end - by..end) } else { (start..end - by, start + by, start..start + by) };
        if back && (start, end) == (0, self.cells.len()) {
            self.mark.rolled(by);
        }
        self.cells.copy_within(from.clone(), to);
        self.looks.copy_within(from, to);
        self.erase(free, blank);
    }
    pub(super) fn erase(&mut self, cells: Range<usize>, blank: Look) {
        self.cells[cells.clone()].fill(0);
        self.looks[cells].fill(blank);
    }

    /// Das breite Zeichen, dessen zweite Hälfte hier steht
    pub(super) fn half(&self, at: usize) -> Option<char> {
        let before = at.checked_sub(1).filter(|_| at % self.columns != 0 && letter(self.cells[at]).is_none())?;
        letter(self.cells[before]).filter(|&c| width(c) == 2)
    }
    /// Zeichnet Änderungen und liefert, wo welche waren.
    pub fn render(&mut self, image: &mut Surface, cache: &mut TextCache) -> Rect {
        let marked = self.marked();
        let mut canvas = Canvas::new(image);
        let mut changed = Rect::default();
        if core::mem::take(&mut self.fresh) {
            changed = canvas.visible();
            canvas.fill(&changed, scheme::color(scheme::BACK));
        }
        let (w, h) = cell();
        let cursor = self.y * self.columns + self.x.min(self.columns - 1);
        let visible = self.guest.as_ref().is_none_or(|guest| !guest.hides_cursor);
        for i in 0..self.cells.len() {
            let (value, look) = (self.half(i).map_or(self.cells[i], |c| u32::from(c) | HALF | self.cells[i] & WRAPS), self.looks[i]);
            let value = if i == cursor && visible { value | CURSOR } else { value } | if marked.contains(&i) { MARKED } else { 0 };
            if core::mem::replace(&mut self.shown[i], (value, look)) == (value, look) {
                continue;
            }
            let area = Rect::sized(PADDING + (i % self.columns) as i32 * w, PADDING + (i / self.columns) as i32 * h, w, h);
            let mut canvas = canvas.part(&area);
            let (mut ink, mut back) = (look.ink(), look.back());
            if value & MARKED != 0 {
                back = mix(back, scheme::color(scheme::INK), 80);
            }
            let cursor = (value & CURSOR != 0).then(|| scheme::look() & CONSOLE_CURSOR);
            if cursor == Some(CONSOLE_BLOCK) {
                (ink, back) = (back, scheme::color(scheme::INK));
            }
            canvas.fill(&Rect::sized(0, 0, w, h), back);
            match cursor {
                Some(CONSOLE_LINE) => canvas.fill(&Rect::sized(0, h - 2, w, 2), scheme::color(scheme::INK)),
                Some(0) => canvas.fill(&Rect::sized(0, 2, 2, h - 4), scheme::color(scheme::INK)),
                _ => {}
            }
            if let Some(c) = letter(value) {
                let left = if value & HALF != 0 { -w } else { 0 };
                match lines::parts(c, (w, h), ink, back) {
                    Some(parts) => parts.iter().for_each(|(area, color)| canvas.fill(area, *color)),
                    None => _ = canvas.text(cache, &CONSOLE, scheme::size(), left, 0, c.encode_utf8(&mut [0; 4]), ink),
                }
            }
            if look.is_underlined() {
                canvas.fill(&Rect::sized(0, h - 2, w, 1), ink);
            }
            changed = changed.join(&area);
        }
        changed
    }
}

/// Breite Zeichen belegen zwei Stellen, beim Umbrechen, Löschen und Markieren.
#[cfg(feature = "selftest")]
fn test_wide() {
    let (w, h) = cell();
    let mut terminal = Terminal::new((10 * w + 2 * PADDING, 4 * h + 2 * PADDING), Tab::new(false));
    let mut image = Surface::new(10 * w + 2 * PADDING, 4 * h + 2 * PADDING, 0).unwrap();
    let mut cache = TextCache::new();
    terminal.write("a中한b\u{200d}");
    assert!((terminal.x, terminal.y) == (6, 0) && terminal.half(2) == Some('中') && terminal.half(4) == Some('한') && [0, 1, 3, 5, 6].iter().all(|&at| terminal.half(at).is_none()));
    terminal.render(&mut image, &mut cache);
    // Verschwindet die erste Hälfte, geht auch die zweite.
    terminal.cells[1] = 'x'.into();
    let changed = terminal.render(&mut image, &mut cache);
    assert!(changed == Rect::sized(PADDING + w, PADDING, 2 * w, h), "{changed:?}");
    // Am Rand passt keine halbe mehr hin.
    terminal.write("cdef中\u{8}\u{8}z");
    assert!((terminal.x, terminal.y) == (1, 1) && letter(terminal.cells[9]) == Some('f') && letter(terminal.cells[10]) == Some('z'), "{} {}", terminal.x, terminal.y);
    terminal.clear();
    terminal.write("abcdefghi中");
    assert!((terminal.x, terminal.y) == (2, 1) && terminal.cells[9] & WRAPS != 0);
    assert!(terminal.press_mark((PADDING + w / 4, PADDING + h + h / 2), 1) && !terminal.press_mark((PADDING + w / 4, PADDING + h + h / 2), 2));
    assert!(terminal.take_marked().as_deref() == Some("中"));
}

/// Dasselbe Bild, egal ob alles auf einmal oder nach und nach gezeichnet wird.
#[cfg(feature = "selftest")]
pub fn test() {
    test_wide();
    let size = Terminal::size(640, 480);
    let show = |lines: core::ops::Range<usize>, often: bool| {
        let mut image = Surface::new(size.0, size.1, 1).unwrap();
        let (mut terminal, mut cache) = (Terminal::new(size, Tab::new(false)), TextCache::new());
        for i in lines {
            terminal.write(&alloc::format!("{}\tZeile {i}\n", "#".repeat(i % 90)));
            if often {
                terminal.render(&mut image, &mut cache);
            }
        }
        terminal.write("Fortschritt 10 %\rFortschritt 20 %x\u{8}\u{7}");
        terminal.render(&mut image, &mut cache);
        assert!(terminal.render(&mut image, &mut cache).is_empty());
        (0..size.1).flat_map(|y| image.read(y).to_vec()).collect::<Vec<_>>()
    };
    let few = show(60..100, false);
    assert!(few == show(0..100, true) && few != show(0..99, true), "Konsole zeigt etwas Falsches");
    // Rücktaste über einen Umbruch
    let mut terminal = Terminal::new(size, Tab::new(false));
    terminal.write(&"a".repeat(terminal.columns + 1));
    terminal.write("\u{8}\u{8}b");
    assert!(terminal.y == 0 && terminal.cells[terminal.columns - 1] == 'b'.into());
    assert!(terminal.cells[terminal.columns..].iter().all(|&c| c == 0));
    let mut terminal = Terminal::new(size, Tab::new(false));
    terminal.write("\u{feff}\u{feff}a");
    assert!(terminal.x == 1 && terminal.cells[0] == 'a'.into(), "Marke für UTF-8 ist zu sehen");
    // Über Umbrüche hin und her
    let mut terminal = Terminal::new(size, Tab::new(false));
    let columns = terminal.columns;
    terminal.write(&"a".repeat(2 * columns));
    terminal.step(0);
    assert!((terminal.x, terminal.y) == (columns, 1));
    for (by, place) in [(-1, (columns - 1, 1)), (1 - columns as isize, (0, 1)), (-1, (columns - 1, 0)), (1, (0, 1)), (columns as isize, (columns, 1))] {
        terminal.step(by);
        assert!((terminal.x, terminal.y) == place, "{by}: {:?}", (terminal.x, terminal.y));
    }
    // Auch über den oberen Rand hinaus und zurück
    let long = (columns * terminal.rows) as isize + 10;
    terminal.write(&"b".repeat(long as usize));
    let place = (terminal.x, terminal.y);
    terminal.step(-long);
    assert!((terminal.x, terminal.y) == (0, 0) && terminal.above > 0);
    terminal.step(long);
    assert!((terminal.x, terminal.y) == place && terminal.above == 0);
    // Andere Größe: Umbrochenes wird neu umbrochen, einzelne Zeilen bleiben welche, und die Schreibstelle bleibt an ihrem Zeichen.
    let (w, h) = cell();
    let size = |columns: i32, rows: i32| (columns * w + 2 * PADDING, rows * h + 2 * PADDING);
    let mut terminal = Terminal::new(size(10, 6), Tab::new(false));
    let lines = |terminal: &Terminal| terminal.read().0.chars().collect::<Vec<_>>().chunks(terminal.columns).map(|line| line.iter().collect::<String>().trim_end().into()).collect::<Vec<String>>();
    terminal.write("0123456789\n0123456789abcde fg\nzu");
    assert!(lines(&terminal) == ["0123456789", "0123456789", "abcde fg", "zu", "", ""]);
    for (columns, rows, wanted, place) in [(6, 6, &["012345", "6789", "012345", "6789ab", "cde fg", "zu"][..], (2, 5)),
        (20, 4, &["0123456789", "0123456789abcde fg", "zu", ""], (2, 2)), (5, 3, &["abcde", " fg", "zu"], (2, 2)), (20, 3, &["abcde fg", "zu", ""], (2, 1)), (2, 1, &["zu"], (2, 0))] {
        terminal.resize(size(columns, rows));
        assert!(lines(&terminal) == wanted && (terminal.x, terminal.y) == place, "{columns} x {rows}: {:?} {:?}", lines(&terminal), (terminal.x, terminal.y));
    }
    let mut terminal = Terminal::new(size(10, 4), Tab::new(false));
    terminal.write("abcdefghijklmn");
    terminal.step(-9);
    terminal.resize(size(4, 6));
    assert!(lines(&terminal) == ["abcd", "efgh", "ijkl", "mn", "", ""] && (terminal.x, terminal.y) == (1, 1));
    terminal.step(9);
    assert!((terminal.x, terminal.y) == (2, 3));
}
/// Was in der Konsole steht und wo die Schreibstelle ist
#[cfg(feature = "selftest")]
impl Terminal {
    pub fn read(&self) -> (alloc::string::String, usize) {
        let text = self.cells.iter().map(|&c| letter(c).unwrap_or(' ')).collect();
        (text, self.y * self.columns + self.x)
    }
    pub fn columns(&self) -> usize {
        self.columns
    }
}
