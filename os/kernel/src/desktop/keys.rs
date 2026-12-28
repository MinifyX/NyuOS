// SPDX-License-Identifier: GPL-2.0-or-later
//! Tasten für die Konsole. Meist gehören sie zu einer Zeile, die der Kernel selbst bearbeitet. Ein Programm wie `ssh` oder ein
//! Editor kann sie auch einzeln lesen, dann kommen Pfeile und Ähnliches als Steuerfolgen an, wie bei Windows und `xterm`.
use super::console_char;
use crate::{clipboard, input, keyboard::{Key, Keyboard}};
use alloc::{format, string::String};
use nt::console::KEYS_AS_TEXT;

/// Strg+J, damit es sich von der Eingabetaste unterscheidet
const LINE_FEED: char = '\u{fdde}';
/// Erste Zeile der Zwischenablage
const PASTE: char = '\u{fddf}';
const MOST: usize = 1024;

/// Kein Zeichen, sondern eine Taste, die etwas tut
pub fn is_command(c: char) -> bool {
    matches!(c, '\u{fdd0}'..='\u{fddf}')
}
/// `other`: Das Programm will Pfeile in ihrer zweiten Schreibweise.
pub fn press(key: &Key, keyboard: &Keyboard, other: bool) {
    let tab = input::front();
    let Some(mode) = tab.single() else { return console_char(key, keyboard).into_iter().for_each(|c| tab.type_char(c)) };
    let mut text = String::new();
    write(key, keyboard, mode & KEYS_AS_TEXT != 0, other, &mut text);
    if text.chars().count() == 1 {
        return text.chars().for_each(|c| tab.type_char(c));
    }
    tab.type_text(&text);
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
