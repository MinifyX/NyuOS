// SPDX-License-Identifier: GPL-2.0-or-later
//! UTF-7: alte Schreibweise nur aus ASCII, die manche Mails noch benutzen. Alles andere steht als Base64 zwischen `+` und `-`.
const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Schreibt, solange Platz ist, und zählt trotzdem alles.
struct Target<'a, T> {
    to: &'a mut [T],
    count: usize,
    /// Etwas passte nicht, danach wird nichts mehr geschrieben.
    full: bool,
}
impl<'a, T: Copy> Target<'a, T> {
    fn new(to: &'a mut [T]) -> Self {
        Target { full: to.is_empty(), to, count: 0 }
    }
    /// Ganz oder gar nicht
    fn put(&mut self, parts: &[T]) {
        if !self.full && self.count + parts.len() <= self.to.len() {
            self.to[self.count..self.count + parts.len()].copy_from_slice(parts);
        } else {
            self.full = true;
        }
        self.count += parts.len();
    }
    /// Ohne Platz am Anfang ist nur die Länge gefragt.
    fn finish(self) -> Option<usize> {
        (self.to.is_empty() || !self.full).then_some(self.count)
    }
}
fn is_direct(unit: u16) -> bool {
    u8::try_from(unit).is_ok_and(|byte| byte.is_ascii_alphanumeric() || b"\0\t\n\r '(),-./:?".contains(&byte))
}

pub fn encode(from: &[u16], to: &mut [u8]) -> Option<usize> {
    let mut target = Target::new(to);
    let mut at = 0;
    while at < from.len() {
        let unit = from[at];
        if unit == b'+'.into() {
            target.put(b"+");
            target.put(b"-");
            at += 1;
            continue;
        }
        if is_direct(unit) {
            target.put(&[unit as u8]);
            at += 1;
            continue;
        }
        target.put(b"+");
        let (mut bits, mut held) = (0u32, 0);
        while let Some(&unit) = from.get(at).filter(|&&unit| !is_direct(unit) && unit != b'+'.into()) {
            bits = bits << 16 | u32::from(unit);
            held += 16;
            while held >= 6 {
                held -= 6;
                target.put(&[LETTERS[(bits >> held) as usize & 63]]);
            }
            at += 1;
        }
        if held > 0 {
            target.put(&[LETTERS[(bits << (6 - held)) as usize & 63], b'-']);
        } else {
            target.put(b"-");
        }
    }
    target.finish()
}
/// Übrige Bits, die kein ganzes Zeichen ergeben, fallen am Ende eines Stücks weg. Nur wenn es mit einem Byte ab 128 endet, zählen sie
/// zum nächsten Stück, so an Wines Tests für Windows abzulesen.
pub fn decode(from: &[u8], to: &mut [u16]) -> Option<usize> {
    let mut target = Target::new(to);
    let (mut inside, mut fresh) = (false, false);
    let (mut bits, mut held) = (0u32, 0);
    for &byte in from {
        if !inside {
            if byte == b'+' {
                (inside, fresh) = (true, true);
            } else {
                target.put(&[byte.into()]);
            }
            continue;
        }
        if let Some(value) = LETTERS.iter().position(|&letter| letter == byte) {
            bits = bits << 6 | value as u32;
            held += 6;
            if held >= 16 {
                held -= 16;
                target.put(&[(bits >> held) as u16]);
            }
            fresh = false;
            continue;
        }
        inside = false;
        if byte < 128 {
            (bits, held) = (0, 0);
        }
        if byte != b'-' {
            target.put(&[byte.into()]);
        } else if fresh {
            target.put(&[b'+'.into()]);
        }
    }
    target.finish()
}
