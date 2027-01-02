// SPDX-License-Identifier: GPL-2.0-or-later
//! Tasten für die Konsole. Meist gehören sie zu einer Zeile, die der Kernel selbst bearbeitet. Ein Programm wie `ssh` oder ein
//! Editor kann sie auch einzeln lesen, dann kommen Pfeile und Ähnliches als Steuerfolgen an, wie bei Windows und `xterm`.
use super::console_char;
use crate::{clipboard, input::{self, Stroke}, keyboard::{Key, Keyboard}};
use alloc::{format, string::String};
use nt::console::{KEYS_AS_TEXT, LINES};

/// Strg+J, damit es sich von der Eingabetaste unterscheidet
pub const LINE_FEED: char = '\u{fdde}';
/// Erste Zeile der Zwischenablage
pub const PASTE: char = '\u{fddf}';
pub const MOST: usize = 1024;

/// Kein Zeichen, sondern eine Taste, die etwas tut
pub fn is_command(c: char) -> bool {
    matches!(c, '\u{fdd0}'..='\u{fddf}')
}
/// `other`: Das Programm will Pfeile in ihrer zweiten Schreibweise.
pub fn press(key: &Key, keyboard: &Keyboard, other: bool) {
    let tab = input::front();
    let Some(mode) = tab.single() else { return console_char(key, keyboard).into_iter().for_each(|c| tab.type_char(c)) };
    let written = match key.code {
        0x0d if !keyboard.control => Some('\r'),
        _ => key.c,
    };
    let stroke = Stroke { code: key.code, scan: key.scan, down: key.down, held: keyboard.held(key), c: written.unwrap_or('\0') };
    if mode & LINES != 0 {
        return tab.type_key(console_char(key, keyboard), stroke);
    }
    let (sequences, mut text) = (mode & KEYS_AS_TEXT != 0, String::new());
    write(key, keyboard, sequences, other, &mut text);
    let mut all = text.chars();
    match (all.next(), all.next()) {
        // Loslassen und Umschalttasten sieht nur, wer Tasten einzeln holt.
        (None, _) if sequences => {}
        (c, None) => tab.type_key(c, stroke),
        _ => tab.type_text(&text),
    }
}
/// Zu welcher Taste ein Zeichen gehört, das ohne sie ankam, und was dabei gehalten wird. 0: keine bestimmte
pub fn code_of(c: char) -> (u8, u32) {
    const CONTROL: u32 = 8;
    match c {
        super::EARLIER => (0x26, 0),
        super::LATER => (0x28, 0),
        super::LEFT => (0x25, 0),
        super::WORD_LEFT => (0x25, CONTROL),
        super::RIGHT => (0x27, 0),
        super::WORD_RIGHT => (0x27, CONTROL),
        super::HOME => (0x24, 0),
        super::END => (0x23, 0),
        super::DELETE => (0x2e, 0),
        '\n' | '\r' => (0x0d, 0),
        '\u{8}' | '\u{7f}' => (0x08, 0),
        '\t' => (0x09, 0),
        '\u{1b}' => (0x1b, 0),
        ' ' => (0x20, 0),
        '\u{1}'..='\u{1a}' => (c as u8 + 0x40, CONTROL),
        c if c.is_ascii_alphanumeric() => (c.to_ascii_uppercase() as u8, 0),
        _ => (0, 0),
    }
}
/// Was eine einzelne Taste schreibt
fn write(key: &Key, keyboard: &Keyboard, sequences: bool, other: bool, to: &mut String) {
    if !key.down {
        return;
    }
    let (shift, alt) = (keyboard.shift != [false; 2], keyboard.alt && !keyboard.alt_gr);
    let control = keyboard.control && !keyboard.alt_gr;
    let with = 1 + u32::from(shift) + 2 * u32::from(alt) + 4 * u32::from(control);
    // Buchstabe am Ende oder Nummer
    let special = match key.code {
        0x26 => Ok('A'),
        0x28 => Ok('B'),
        0x27 => Ok('C'),
        0x25 => Ok('D'),
        0x24 => Ok('H'),
        0x23 => Ok('F'),
        code @ 0x70..=0x73 => Ok(char::from(b'P' + code - 0x70)),
        0x2d => Err(2),
        0x2e => Err(3),
        0x21 => Err(5),
        0x22 => Err(6),
        code @ 0x74..=0x7b => Err([15, 17, 18, 19, 20, 21, 23, 24][usize::from(code - 0x74)]),
        _ => Err(0),
    };
    let is_function = matches!(key.code, 0x70..=0x73);
    match special {
        Err(2) if with == 2 => to.push(PASTE),
        Err(0) => {
            let c = match (key.code, control) {
                (0x0d, _) => Some('\r'),
                (0x08, _) if sequences && !control => Some('\u{7f}'),
                (0x08, _) => Some('\u{8}'),
                (0x20, true) => Some('\0'),
                (0x09, false) if sequences && shift => return to.push_str("\u{1b}[Z"),
                _ if key.c == Some('\n') => Some(LINE_FEED),
                _ => key.c,
            };
            if let Some(c) = c.filter(|_| sequences || !alt) {
                if alt {
                    to.push('\u{1b}');
                }
                to.push(c);
            }
        }
        _ if !sequences => {}
        Ok(end) if with > 1 => to.push_str(&format!("\u{1b}[1;{with}{end}")),
        Ok(end) => to.extend(['\u{1b}', if other || is_function { 'O' } else { '[' }, end]),
        Err(number) if with > 1 => to.push_str(&format!("\u{1b}[{number};{with}~")),
        Err(number) => to.push_str(&format!("\u{1b}[{number}~")),
    }
}
/// Ein Zeichen aus der Warteschlange für ein Programm, das einzelne Tasten liest. Manches wurde vielleicht schon davor getippt.
pub fn spell(c: char, to: &mut String) {
    match c {
        '\n' => to.push('\r'),
        LINE_FEED => to.push('\n'),
        PASTE => to.push_str(&clipboard::first_line(MOST)),
        c if is_command(c) => {}
        c => to.push(c),
    }
}

#[cfg(feature = "selftest")]
pub fn test() {
    let held = |shift: bool, control: bool, alt: bool| {
        let mut keyboard = if control { Keyboard::control() } else { Keyboard::default() };
        (keyboard.shift[0], keyboard.alt) = (shift, alt);
        keyboard
    };
    let (none, shift, control, alt) = (held(false, false, false), held(true, false, false), held(false, true, false), held(false, false, true));
    for (code, c, keyboard, sequences, other, wanted) in [
        (0x41, Some('a'), &none, true, false, "a"), (0x41, Some('a'), &alt, true, false, "\u{1b}a"), (0x43, Some('\u{3}'), &control, true, false, "\u{3}"),
        (0x0d, Some('\n'), &none, true, false, "\r"), (0x4a, Some('\n'), &control, true, false, "\u{fdde}"), (0x08, Some('\u{8}'), &none, true, false, "\u{7f}"),
        (0x08, Some('\u{8}'), &none, false, false, "\u{8}"), (0x26, None, &none, true, false, "\u{1b}[A"), (0x26, None, &none, true, true, "\u{1b}OA"),
        (0x25, None, &control, true, true, "\u{1b}[1;5D"), (0x23, None, &shift, true, false, "\u{1b}[1;2F"), (0x09, Some('\t'), &shift, true, false, "\u{1b}[Z"),
        (0x70, None, &none, true, false, "\u{1b}OP"), (0x74, None, &none, true, false, "\u{1b}[15~"), (0x7b, None, &shift, true, false, "\u{1b}[24;2~"),
        (0x2e, None, &none, true, false, "\u{1b}[3~"), (0x2d, None, &shift, true, false, "\u{fddf}"), (0x20, None, &control, true, false, "\0"),
        (0x26, None, &none, false, false, ""), (0x10, None, &shift, true, false, "")] {
        let mut text = String::new();
        write(&Key { code, scan: 0, extended: false, down: true, c, dead: None }, keyboard, sequences, other, &mut text);
        assert!(text == wanted, "Taste {code:#x}: {text:?} statt {wanted:?}");
    }
}
