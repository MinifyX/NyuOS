// SPDX-License-Identifier: GPL-2.0-or-later
//! Das einzeilige Eingabefeld, das der Kernel selbst zeichnet: Anmelden, Karte für Rechte und Suche im Startmenü.
//! Tasten und Maus wirken wie in den Feldern der Programme, siehe `edit.rs` in `user32`.
use super::*;
use crate::{clipboard, input::word};
use alloc::boxed::Box;
use core::{cell::Cell, ops::Range};
use grafik::{Canvas, Color, Font};

/// So viel passt hinein, und so viel in ein Feld, dem niemand mehr erlaubt
const MOST: usize = 260;
const USUAL: usize = 128;
/// Durchmesser der Punkte, die ein Kennwort verdecken, bei diesem Abstand
fn dot(step: i32) -> i32 {
    if step > 18 { 14 } else { 8 }
}

fn wipe(text: &mut [char]) {
    text.iter_mut().for_each(|c| unsafe { core::ptr::write_volatile(c, '\0') });
}
/// Als UTF-8, für die Dauer von `work`
fn spell<T>(text: &[char], work: impl FnOnce(&str) -> T) -> T {
    let mut bytes = [0u8; 4 * MOST];
    let mut used = 0;
    for c in text {
        used += c.encode_utf8(&mut bytes[used..]).len();
    }
    let result = work(core::str::from_utf8(&bytes[..used]).unwrap_or_default());
    bytes.iter_mut().for_each(|byte| unsafe { core::ptr::write_volatile(byte, 0) });
    result
}

#[derive(Clone, Copy)]
struct Text {
    chars: [char; MOST],
    count: usize,
    caret: usize,
    /// Anderes Ende der Auswahl
    anchor: usize,
}
impl Text {
    const EMPTY: Self = Text { chars: ['\0'; MOST], count: 0, caret: 0, anchor: 0 };

    fn clear(&mut self) {
        wipe(&mut self.chars);
        (self.count, self.caret, self.anchor) = (0, 0, 0);
    }
}
/// Eingetipptes, das nach Gebrauch nirgends liegen bleibt
pub struct Typed {
    /// Aus einem Kennwort kommt nichts heraus, auch nicht, wo darin Leerzeichen stehen.
    secret: bool,
    now: Text,
    /// Vor der letzten Änderung, bei einem Kennwort immer leer
    before: Text,
    can_undo: bool,
    /// Zusammenhängendes Tippen ist ein Schritt.
    typing: bool,
    /// Erstes sichtbares Zeichen. Ändert sich beim Zeichnen, denn erst dort steht fest, was hineinpasst.
    first: Cell<usize>,
    /// Letzter Klick: wann und vor welchem Zeichen
    pressed: Option<(u64, usize)>,
    dragging: bool,
    /// So viele Zeichen nimmt es an, und fiel schon einmal etwas weg?
    most: usize,
    cut: bool,
}
/// Woher eingefügt und wohin kopiert wird
pub enum Clip<'a> {
    /// Zwischenablage des Benutzers
    User,
    /// Auf dem Sperrbild eine eigene. Was der Benutzer zuletzt kopiert hat, geht dort niemanden etwas an.
    Own(&'a mut Typed),
    Nothing,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Did {
    /// Diese Taste ist nicht für das Feld.
    Nothing,
    /// Höchstens Schreibstelle und Auswahl sind anders.
    Moved,
    Changed,
}
/// Wo und wie der Text steht
pub struct Place {
    pub room: Rect,
    pub size: i32,
    /// Statt der Zeichen Punkte mit diesem Abstand
    pub dots: Option<i32>,
    pub font: &'static Font,
}
impl Place {
    fn width(&self, text: &[char]) -> i32 {
        text.iter().map(|&c| self.dots.unwrap_or_else(|| self.font.advance(c, self.size))).sum()
    }
}

impl Default for Typed {
    fn default() -> Self {
        Typed { secret: false, now: Text::EMPTY, before: Text::EMPTY, can_undo: false, typing: false, first: Cell::new(0), pressed: None, dragging: false, most: USUAL, cut: false }
    }
}
impl Typed {
    /// Immer an derselben Stelle im Speicher. Beim Verschieben blieben sonst Kopien liegen.
    pub fn new() -> Box<Self> {
        Box::default()
    }
    /// Für Pfade und Befehle
    pub fn long() -> Box<Self> {
        let mut field = Self::new();
        field.most = MOST;
        field
    }
    pub fn password() -> Box<Self> {
        let mut field = Self::new();
        field.secret = true;
        field
    }
    /// Etwas passte nicht mehr hinein, seit es leer war.
    pub fn is_cut(&self) -> bool {
        self.cut
    }
    /// Steht die Schreibstelle hinter allem, und ist nichts markiert?
    pub fn at_end(&self) -> bool {
        self.selection() == (self.now.count..self.now.count)
    }
    /// Ersetzt alles.
    pub fn fill(&mut self, text: &str) {
        let text: Vec<char> = text.chars().collect();
        self.cut = false;
        self.replace(0..self.now.count, &text, false);
    }
    /// Hängt etwas an und markiert es. Wer weitertippt, überschreibt es.
    pub fn complete(&mut self, rest: &[char]) {
        let from = self.now.count;
        if from + rest.len() <= self.most {
            self.replace(from..from, rest, true);
            self.now.anchor = from;
        }
    }
    pub fn copy(&self) -> Box<Self> {
        let mut copy = Self::new();
        copy.secret = self.secret;
        copy.now.chars[..self.now.count].copy_from_slice(self.get());
        copy.now.count = self.now.count;
        copy
    }
    pub fn clear(&mut self) {
        self.now.clear();
        self.before.clear();
        (self.can_undo, self.typing, self.dragging, self.pressed) = (false, false, false, None);
        self.cut = false;
        self.first.set(0);
    }
    pub fn get(&self) -> &[char] {
        &self.now.chars[..self.now.count]
    }
    pub fn is_empty(&self) -> bool {
        self.now.count == 0
    }
    /// Als UTF-8, für die Dauer von `work`
    pub fn with<T>(&self, work: impl FnOnce(&str) -> T) -> T {
        spell(self.get(), work)
    }

    fn selection(&self) -> Range<usize> {
        self.now.caret.min(self.now.anchor)..self.now.caret.max(self.now.anchor)
    }
    fn select(&mut self, to: usize, keep: bool) -> Did {
        self.typing = false;
        self.now.caret = to;
        if !keep {
            self.now.anchor = to;
        }
        Did::Moved
    }
    fn word(&self, at: usize, forward: bool) -> usize {
        match (self.secret, forward) {
            (true, true) => self.now.count,
            (true, false) => 0,
            _ => word(self.get(), at, forward),
        }
    }
    /// Was nicht mehr hineinpasst, fällt weg.
    fn replace(&mut self, old: Range<usize>, new: &[char], typing: bool) -> Did {
        let room = self.most - (self.now.count - old.len());
        self.cut = (self.cut || new.len() > room) && !(new.is_empty() && old.len() == self.now.count);
        let new = &new[..new.len().min(room)];
        if old.is_empty() && new.is_empty() {
            return Did::Moved;
        }
        if !self.secret && !(typing && self.typing && old.is_empty()) {
            self.before = self.now;
            self.can_undo = true;
        }
        let (count, end) = (self.now.count, old.start + new.len());
        self.now.chars.copy_within(old.end..count, end);
        self.now.chars[old.start..end].copy_from_slice(new);
        self.now.count = end + count - old.end;
        wipe(&mut self.now.chars[self.now.count..]);
        self.select(end, false);
        self.typing = typing;
        Did::Changed
    }
    /// Löscht die Auswahl, ohne eine bis zu dieser Stelle.
    fn delete(&mut self, to: usize) -> Did {
        let (selection, at) = (self.selection(), self.now.caret);
        self.replace(if selection.is_empty() { at.min(to)..at.max(to) } else { selection }, &[], false)
    }
    fn copy_out(&mut self, clip: Clip, cut: bool) -> Did {
        let selection = self.selection();
        if self.secret || selection.is_empty() {
            return Did::Moved;
        }
        let text = &self.now.chars[selection.clone()];
        match clip {
            Clip::User => spell(text, clipboard::set_text),
            Clip::Own(own) => {
                own.clear();
                own.replace(0..0, text, false);
            }
            Clip::Nothing => return Did::Moved,
        }
        if cut { self.replace(selection, &[], false) } else { Did::Moved }
    }
    fn paste(&mut self, clip: Clip) -> Did {
        // Eines mehr, damit auffällt, wenn etwas fehlt
        let mut text = ['\0'; MOST + 1];
        let count = match clip {
            Clip::User => clipboard::read_line(&mut text),
            Clip::Own(own) => {
                text[..own.now.count].copy_from_slice(own.get());
                own.now.count
            }
            Clip::Nothing => 0,
        };
        let did = if count == 0 { Did::Moved } else { self.replace(self.selection(), &text[..count], false) };
        wipe(&mut text);
        did
    }

    pub fn key(&mut self, key: &Key, keyboard: &Keyboard, clip: Clip) -> Did {
        if keyboard.alt && !keyboard.alt_gr {
            return Did::Nothing;
        }
        let (shift, control) = (keyboard.shift != [false; 2], keyboard.control && !keyboard.alt_gr);
        let (at, count, selection) = (self.now.caret, self.now.count, self.selection());
        match key.code {
            0x25 | 0x27 => {
                let forward = key.code == 0x27;
                let to = match (control, selection.is_empty() || shift, forward) {
                    (true, _, _) => self.word(at, forward),
                    (_, true, true) => (at + 1).min(count),
                    (_, true, false) => at.saturating_sub(1),
                    // Ohne Umschalttaste springt es an das Ende der Auswahl.
                    (_, _, true) => selection.end,
                    _ => selection.start,
                };
                self.select(to, shift)
            }
            0x24 => self.select(0, shift),
            0x23 => self.select(count, shift),
            0x2e if shift => self.copy_out(clip, true),
            0x2e => self.delete(if control { self.word(at, true) } else { (at + 1).min(count) }),
            0x08 => self.delete(if control { self.word(at, false) } else { at.saturating_sub(1) }),
            0x2d if shift => self.paste(clip),
            0x2d if control => self.copy_out(clip, false),
            _ => match key.c {
                // Strg mit A, C, V, X und Z
                Some('\u{1}') => {
                    self.select(0, false);
                    self.select(count, true)
                }
                Some('\u{3}') => self.copy_out(clip, false),
                Some('\u{16}') => self.paste(clip),
                Some('\u{18}') => self.copy_out(clip, true),
                Some('\u{1a}') => {
                    // Noch einmal stellt es wieder her.
                    if self.can_undo {
                        core::mem::swap(&mut self.now, &mut self.before);
                        self.typing = false;
                        return Did::Changed;
                    }
                    Did::Moved
                }
                Some(c) if !c.is_control() && !control => self.replace(selection, &[c], true),
                _ => Did::Nothing,
            },
        }
    }

    /// Vor welchem Zeichen diese Stelle ist
    fn at(&self, x: i32, place: &Place) -> usize {
        let text = self.get();
        let mut left = place.room.left - place.width(&text[..self.first.get().min(text.len())]);
        text.iter().position(|&c| {
            let wide = place.width(&[c]);
            left += wide;
            x < left - wide + wide / 2
        }).unwrap_or(text.len())
    }
    pub fn press(&mut self, x: i32, place: &Place, shift: bool) {
        let (at, now) = (self.at(x, place), time::now());
        let double = !shift && self.pressed.is_some_and(|(then, there)| there == at && now - then < DOUBLE_CLICK);
        self.pressed = (!double).then_some((now, at));
        self.dragging = !double;
        self.select(at, shift);
        if double {
            // Das Wort unter der Maus
            let (text, space) = (self.get(), |c: &char| c.is_whitespace());
            let start = text[..at].iter().rposition(space).map_or(0, |i| i + 1);
            let end = text[at..].iter().position(space).map_or(text.len(), |i| at + i);
            (self.now.anchor, self.now.caret) = if self.secret { (0, self.now.count) } else { (start, end) };
        }
    }
    /// Die Maus bewegt sich mit gedrückter Taste. `true`, wenn sich die Auswahl ändert
    pub fn drag(&mut self, x: i32, place: &Place) -> bool {
        let at = self.at(x, place);
        let changes = self.dragging && at != self.now.caret;
        if changes {
            self.select(at, true);
        }
        changes
    }
    pub fn release(&mut self) {
        self.dragging = false;
    }
    pub fn is_dragging(&self) -> bool {
        self.dragging
    }

    /// Rollt, bis die Schreibstelle zu sehen ist und rechts kein Platz leer bleibt.
    fn reveal(&self, place: &Place) -> usize {
        let (text, caret, room) = (self.get(), self.now.caret, place.room.width());
        let mut first = self.first.get();
        if caret < first {
            // Etwas mehr als nötig, damit man sieht, was davor steht
            first = caret;
            while first > 0 && place.width(&text[first - 1..caret]) <= room / 4 {
                first -= 1;
            }
        }
        while first < caret && place.width(&text[first..caret]) > room {
            first += 1;
        }
        while first > 0 && place.width(&text[(first - 1).min(text.len())..]) <= room {
            first -= 1;
        }
        self.first.set(first);
        first
    }
    /// Zeichnet Text und Auswahl. Liefert, wo die Schreibstelle ist, die sieht nicht überall gleich aus.
    pub fn draw(&self, canvas: &mut Canvas, cache: &mut TextCache, place: &Place, focus: bool, accent: Color, ink: Color) -> i32 {
        let (text, first, room) = (self.get(), self.reveal(place), &place.room);
        let x = |at: usize| room.left + place.width(&text[first..at.max(first)]);
        let whole = place.dots.unwrap_or(1);
        let last = (first..text.len()).find(|&at| x(at) + whole > room.right).unwrap_or(text.len());
        let on = if accent == tone(ACCENT) { tone(ON_ACCENT) } else { WHITE };
        let height = place.font.line(place.size);
        let y = room.top + (room.height() - height) / 2;
        let selection = if focus { self.selection() } else { 0..0 };
        let (start, end) = (selection.start.clamp(first, last), selection.end.clamp(first, last));
        // Punkte stehen links in ihrem Abstand, die Auswahl soll sie in der Mitte haben.
        let aside = place.dots.map_or(0, |step| (step - dot(step)) / 2);
        let marked = Rect::new(x(start) - aside, y, x(end) - aside, y + height);
        let mut canvas = canvas.clipped(&Rect::new(room.left - 4, room.top, room.right + 4, room.bottom));
        if start < end {
            canvas.fill(&marked, accent);
        }
        if let Some(dot) = place.dots.map(dot) {
            for at in first..last {
                let color = if (start..end).contains(&at) { on } else { ink };
                canvas.rounded(&Rect::sized(x(at), room.top + room.height() / 2 - dot / 2, dot, dot), dot / 2, color);
            }
        } else {
            spell(&text[first..last], |text| {
                canvas.text(cache, place.font, place.size, room.left, y, text, ink);
                if start < end {
                    canvas.clipped(&marked).text(cache, place.font, place.size, room.left, y, text, on);
                }
            });
        }
        let caret = self.now.caret;
        // Zwischen zwei Punkten steht sie in der Lücke.
        x(caret) - if caret < text.len() { aside + place.dots.map_or(0, |_| 1) } else { 0 }
    }
}
/// Punkte ohne Text dahinter. Liefert, wo die Schreibstelle dann ist.
pub fn dots(canvas: &mut Canvas, place: &Place, count: usize, ink: Color) -> i32 {
    let (room, step) = (&place.room, place.dots.unwrap_or(8));
    let dot = dot(step);
    let count = (count as i32).min((room.width() / step).max(0));
    for at in 0..count {
        canvas.rounded(&Rect::sized(room.left + at * step, room.top + room.height() / 2 - dot / 2, dot, dot), dot / 2, ink);
    }
    room.left + count * step
}
impl Drop for Typed {
    fn drop(&mut self) {
        self.clear();
    }
}

#[cfg(feature = "selftest")]
impl Typed {
    /// Liegt nirgends mehr etwas davon?
    pub fn is_wiped(&self) -> bool {
        [&self.now, &self.before].iter().all(|text| text.chars == ['\0'; MOST] && (text.count, text.caret, text.anchor) == (0, 0, 0)) && self.first.get() == 0 && !self.can_undo
    }
    pub fn marked(&self) -> Range<usize> {
        self.selection()
    }
}
#[cfg(feature = "selftest")]
pub fn test() {
    use grafik::Pixels;
    /// Tasten als Text: `<` und `>` Pfeile, `[` und `]` Pos1 und Ende, `E` Entf, `R` Rücktaste, `I` Einfg, davor `^` Strg und
    /// `+` Umschalt. Großes mit `^` ist ein Buchstabe, alles andere schreibt sich selbst.
    fn press(field: &mut Typed, keys: &str, clip: &mut dyn FnMut() -> Clip<'static>) -> Did {
        let (mut keyboard, mut did) = (Keyboard::default(), Did::Nothing);
        for c in keys.chars() {
            let code = match c {
                '^' => {
                    keyboard.control = true;
                    continue;
                }
                '+' => {
                    keyboard.shift[0] = true;
                    continue;
                }
                '<' => 0x25,
                '>' => 0x27,
                '[' => 0x24,
                ']' => 0x23,
                'E' => 0x2e,
                'R' => 8,
                'I' => 0x2d,
                _ => 1,
            };
            let typed = match code {
                1 if keyboard.control => Some(char::from(c as u8 & 31)),
                1 => Some(c),
                8 if !keyboard.control => Some('\u{8}'),
                _ => None,
            };
            did = field.key(&Key { code, scan: 1, extended: code > 8, down: true, c: typed, dead: None }, &keyboard, clip());
            keyboard = Keyboard::default();
            let text = &field.now;
            assert!(text.count <= MOST && text.caret <= text.count && text.anchor <= text.count && text.chars[text.count..].iter().all(|&c| c == '\0'));
        }
        did
    }
    let is = |field: &Typed, text: &str, marked: Range<usize>| assert!(field.with(|now| now == text) && field.selection() == marked,
        "{:?} {:?} statt {text:?} {marked:?}", field.get(), field.selection());
    clipboard::clear();
    let user = &mut || Clip::User;
    let mut field = Typed::new();
    // Leer tut nichts etwas.
    press(&mut field, "<>^<^>[]ER^E^R^a^c^x+E^I^z+<+>", user);
    is(&field, "", 0..0);
    for (keys, text, marked) in [
        ("eins zwei drei", "eins zwei drei", 14..14), ("^<^<", "eins zwei drei", 5..5), ("+^>", "eins zwei drei", 5..10), ("<", "eins zwei drei", 5..5),
        ("+^>>", "eins zwei drei", 10..10), ("^R", "eins drei", 5..5), ("^z", "eins zwei drei", 10..10), ("^z", "eins drei", 5..5),
        ("[^E", "drei", 0..0), ("ab", "abdrei", 2..2), ("^z", "drei", 0..0), ("]+<+<", "drei", 2..4), ("^c>^v", "dreiei", 6..6),
        ("+[", "dreiei", 0..6), ("^x", "", 0..0), ("^v^v", "dreieidreiei", 12..12), ("+<^I[+I", "idreieidreiei", 1..1), ("^a", "idreieidreiei", 0..13),
        ("ö", "ö", 1..1), ("+<+E", "", 0..0), ("+I", "ö", 1..1), ("RRE", "", 0..0), ("^z", "ö", 1..1)] {
        press(&mut field, keys, user);
        is(&field, text, marked);
    }
    assert!(press(&mut field, "^b", user) == Did::Nothing && press(&mut field, "\t", user) == Did::Nothing && press(&mut field, "x", user) == Did::Changed);
    // AltGr schreibt, Alt allein nicht.
    let (mut alt, mut alt_gr) = (Keyboard::default(), Keyboard::control());
    (alt.alt, alt_gr.alt_gr) = (true, true);
    let at = |c| Key { code: b'Q', scan: 1, extended: false, down: true, c: Some(c), dead: None };
    assert!(field.key(&at('@'), &alt_gr, Clip::User) == Did::Changed);
    assert!(field.key(&at('q'), &alt, Clip::User) == Did::Nothing);
    is(&field, "öx@", 3..3);
    // Voll: Es passt nichts mehr hinein, außer anstelle der Auswahl.
    field.clear();
    assert!(field.is_wiped());
    // Das lange Feld nimmt mehr, merkt sich, wenn etwas wegfiel, und vergisst es, sobald es leer ist.
    let mut wide = Typed::long();
    wide.fill(&"ä".repeat(MOST));
    assert!(wide.now.count == MOST && !wide.is_cut() && wide.at_end());
    wide.fill(&"ä".repeat(MOST + 1));
    assert!(wide.now.count == MOST && wide.is_cut());
    wide.fill("ta");
    wide.complete(&['s', 'k']);
    assert!(!wide.is_cut() && wide.with(|text| text == "task") && wide.selection() == (2..4) && !wide.at_end());
    let long: String = "ä".repeat(USUAL);
    press(&mut field, &long, user);
    assert!(press(&mut field, "x", user) == Did::Moved);
    is(&field, &long, USUAL..USUAL);
    press(&mut field, "[x^a^c]^v", user);
    is(&field, &long, USUAL..USUAL);
    press(&mut field, "[+>+>^v", user);
    is(&field, &long, 2..2);
    press(&mut field, "^ax", user);
    is(&field, "x", 1..1);
    // Nur die erste Zeile, ohne Unsichtbares
    clipboard::set_text("eins\u{202e}\tzwei\nrm");
    press(&mut field, "^a^v", user);
    is(&field, "eins zwei", 9..9);
    assert!(press(&mut field, "^a^v", &mut || Clip::Nothing) == Did::Moved);
    is(&field, "eins zwei", 0..9);

    // Aus einem Kennwort kommt nichts heraus, hinein geht es. Strg verrät nicht, wo Wörter anfangen.
    clipboard::set_text("aus der Ablage");
    let mut password = Typed::password();
    press(&mut password, "ge heim^a^c^x+E^I", user);
    is(&password, "ge heim", 0..7);
    assert!(clipboard::first_line(99) == "aus der Ablage" && !password.can_undo);
    press(&mut password, "]^<", user);
    is(&password, "ge heim", 0..0);
    press(&mut password, "^>^z^v", user);
    is(&password, "ge heimaus der Ablage", 21..21);
    assert!(password.before.chars == ['\0'; MOST], "Kennwort liegt noch im Rückgängig");
    press(&mut password, "<^R", user);
    is(&password, "e", 0..0);
    press(&mut password, "^E", user);
    is(&password, "", 0..0);
    assert!(password.now.chars == ['\0'; MOST]);
    // Die eigene Ablage des Sperrbilds
    let mut own = Typed::new();
    let control = Keyboard::control();
    let letter = |c| Key { code: 1, scan: 1, extended: false, down: true, c: Some(c), dead: None };
    field.key(&letter('\u{3}'), &control, Clip::Own(&mut own));
    password.key(&letter('\u{16}'), &control, Clip::Own(&mut own));
    is(&password, "eins zwei", 9..9);
    password.key(&letter('\u{1}'), &control, Clip::Own(&mut own));
    password.key(&letter('\u{3}'), &control, Clip::Own(&mut own));
    assert!(own.with(|text| text == "eins zwei") && clipboard::first_line(99) == "aus der Ablage");

    // Maus: Klick, Ziehen, Doppelklick
    let place = |dots| Place { room: Rect::new(100, 0, 200, 40), size: 16, dots, font: &grafik::NORMAL };
    let x = |text: &str| 100 + grafik::NORMAL.width(text, 16);
    let letters = place(None);
    field.press(x("eins") + 1, &letters, false);
    is(&field, "eins zwei", 4..4);
    assert!(field.drag(x("eins zw") + 1, &letters) && !field.drag(x("eins zw") + 1, &letters));
    is(&field, "eins zwei", 4..7);
    field.release();
    assert!(!field.drag(0, &letters));
    field.press(0, &letters, true);
    is(&field, "eins zwei", 0..4);
    (0..2).for_each(|_| field.press(x("eins z") + 1, &letters, false));
    is(&field, "eins zwei", 5..9);
    assert!(!field.is_dragging());
    (0..2).for_each(|_| password.press(131, &place(Some(15)), false));
    is(&password, "eins zwei", 0..9);
    password.press(131, &place(Some(15)), false);
    is(&password, "eins zwei", 2..2);

    // Langes rollt: Die Schreibstelle ist immer zu sehen, und zweimal gezeichnet ist es dasselbe Bild.
    let mut image = Surface::new(300, 40, SURFACE).unwrap();
    let mut cache = TextCache::new();
    for dots in [None, Some(15)] {
        let place = place(dots);
        field.clear();
        press(&mut field, &"Wort im ".repeat(12), user);
        for keys in ["", "[", "]", "^<", "+^<", "<<<<<<<<<<<<<<<<<<<<", "+[", "]", "^a", "RRR", "a", "Wort im Satz mit mehr", "^R^R^R^R"] {
            press(&mut field, keys, user);
            let mut draw = |field: &Typed| {
                (0..40).for_each(|y| image.row(y).fill(SURFACE));
                let caret = field.draw(&mut Canvas::new(&mut image), &mut cache, &place, true, ACCENT, INK);
                (caret, field.first.get(), (0..40).flat_map(|y| image.read(y).to_vec()).collect::<Vec<_>>())
            };
            let one = draw(&field);
            assert!((96..=200).contains(&one.0) && draw(&field) == one, "{keys:?}: {} ab {}", one.0, one.1);
            let outside = |(i, &color): (usize, &Color)| !(96..204).contains(&(i % 300)) && color != SURFACE;
            assert!(!one.2.iter().enumerate().any(outside), "{keys:?}: zeichnet über den Rand");
            // Ein Klick auf die Schreibstelle trifft sie.
            assert!(field.at(one.0, &place) == field.now.caret, "{keys:?}");
            // Passt alles hinein, ist auch alles zu sehen.
            assert!(one.1 == 0 || place.width(field.get()) > 100, "{keys:?}");
        }
    }
    field.clear();
    password.clear();
    assert!(field.is_wiped() && password.is_wiped());
    clipboard::clear();
}
