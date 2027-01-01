// SPDX-License-Identifier: GPL-2.0-or-later
//! Tabelle „glyf“: Umrisse aus geraden Linien und quadratischen Kurven, auch aus anderen Umrissen zusammengesetzt
use crate::{from, i16_at, u16_at, u32_at, u8_at, Font, Pen};
use alloc::vec::Vec;

/// Daten eines Umrisses. `None`: keiner, zum Beispiel beim Leerzeichen
pub fn data<'a>(font: &Font<'a>, glyph: u16) -> Option<&'a [u8]> {
    let number = usize::from(glyph);
    if glyph >= font.glyphs {
        return None;
    }
    let place = |number: usize| if u16_at(font.head, 50) == 0 { 2 * u16_at(font.loca, 2 * number) } else { u32_at(font.loca, 4 * number) };
    font.glyf.get(place(number)..place(number + 1)).filter(|data| data.len() >= 10)
}
#[derive(Clone, Copy)]
struct Dot {
    x: f32,
    y: f32,
    /// Auf dem Umriss, sonst zieht er die Kurve nur an.
    on: bool,
    last: bool,
}
/// So tief stecken Umrisse ineinander, und so viele Teile hat einer höchstens.
const DEEPEST: u32 = 8;
const MOST: u32 = 512;

pub fn draw(font: &Font, glyph: u16, pen: &mut dyn Pen) -> bool {
    let mut dots = Vec::new();
    let mut left = MOST;
    collect(font, glyph, 0, &mut left, &mut dots);
    for contour in dots.split_inclusive(|dot| dot.last) {
        trace(contour, pen);
    }
    !dots.is_empty()
}
/// Ein Umriss allein aus seinen Daten, ohne die Schrift. Zusammengesetzte gehen so nicht.
pub fn plain(data: &[u8], pen: &mut dyn Pen) -> bool {
    let mut dots = Vec::new();
    if let contours @ 1.. = i16_at(data, 0) {
        simple(from(data, 10), contours as usize, &mut dots);
    }
    dots.split_inclusive(|dot| dot.last).for_each(|contour| trace(contour, pen));
    !dots.is_empty()
}
fn trace(dots: &[Dot], pen: &mut dyn Pen) {
    let middle = |a: Dot, b: Dot| ((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
    let (Some(&first), Some(&last)) = (dots.first(), dots.last()) else { return };
    if dots.len() < 2 {
        return;
    }
    // Ein Umriss darf auch zwischen zwei Punkten anfangen, die nicht auf ihm liegen.
    let (start, rest) = match (first.on, last.on) {
        (true, _) => ((first.x, first.y), &dots[1..]),
        (false, true) => ((last.x, last.y), &dots[..dots.len() - 1]),
        (false, false) => (middle(first, last), dots),
    };
    pen.go(start.0, start.1);
    let mut pull: Option<Dot> = None;
    for &dot in rest {
        match (pull, dot.on) {
            (None, true) => pen.line(dot.x, dot.y),
            (Some(from), true) => pen.quad((from.x, from.y), (dot.x, dot.y)),
            (Some(from), false) => pen.quad((from.x, from.y), middle(from, dot)),
            (None, false) => {}
        }
        pull = (!dot.on).then_some(dot);
    }
    if let Some(from) = pull {
        pen.quad((from.x, from.y), start);
    }
    pen.close();
}
fn collect(font: &Font, glyph: u16, depth: u32, left: &mut u32, dots: &mut Vec<Dot>) {
    let Some(data) = data(font, glyph) else { return };
    if *left == 0 || depth > DEEPEST {
        return;
    }
    *left -= 1;
    match i16_at(data, 0) {
        contours @ 0.. => drop(simple(from(data, 10), contours as usize, dots)),
        _ => combined(font, from(data, 10), depth, left, dots),
    }
}
/// Bricht ab, wenn die Daten zu früh enden. Dann bleibt der Umriss leer.
fn simple(data: &[u8], contours: usize, dots: &mut Vec<Dot>) -> Option<()> {
    let ends = data.get(..2 * contours)?;
    let count = if contours == 0 { return None } else { u16_at(ends, 2 * contours - 2) + 1 };
    let mut at = 2 * contours + 2 + u16_at(data, 2 * contours);
    let mut flags = Vec::new();
    while flags.len() < count {
        let flag = *data.get(at)?;
        at += 1;
        let times = if flag & 8 != 0 { at += 1; 1 + u8_at(data, at - 1) } else { 1 };
        flags.extend((0..times.min(count - flags.len())).map(|_| flag));
    }
    let mut line = |short: u8, same: u8| -> Option<Vec<i32>> {
        let mut value = 0;
        flags.iter().map(|flag| {
            match (flag & short != 0, flag & same != 0) {
                (true, plus) => {
                    let step = i32::from(*data.get(at)?);
                    at += 1;
                    value += if plus { step } else { -step };
                }
                (false, true) => {}
                (false, false) => {
                    data.get(at..at + 2)?;
                    value += i16_at(data, at);
                    at += 2;
                }
            }
            Some(value)
        }).collect()
    };
    let (across, up) = (line(2, 16)?, line(4, 32)?);
    let start = dots.len();
    dots.extend(flags.iter().zip(across.iter().zip(&up)).map(|(flag, (&x, &y))| Dot { x: x as f32, y: y as f32, on: flag & 1 != 0, last: false }));
    ends.chunks_exact(2).map(|end| u16_at(end, 0)).filter(|&end| end < count).for_each(|end| dots[start + end].last = true);
    dots.last_mut()?.last = true;
    Some(())
}
/// Die Nummern der Teile, wenn der Umriss aus anderen besteht
pub fn parts(data: &[u8]) -> Vec<u16> {
    let (mut all, mut at) = (Vec::new(), 10);
    while i16_at(data, 0) < 0 && at + 4 <= data.len() && all.len() < MOST as usize {
        let flags = u16_at(data, at);
        all.push(u16_at(data, at + 2) as u16);
        at += 4 + if flags & 1 != 0 { 4 } else { 2 } + match flags & 0xc8 { 0x80.. => 8, 0x40.. => 4, 0x08.. => 2, _ => 0 };
        if flags & 0x20 == 0 {
            break;
        }
    }
    all
}
fn combined(font: &Font, data: &[u8], depth: u32, left: &mut u32, dots: &mut Vec<Dot>) {
    const WORDS: usize = 1;
    const OFFSETS: usize = 2;
    const MORE: usize = 0x20;
    let base = dots.len();
    let mut at = 0;
    loop {
        let (flags, glyph) = (u16_at(data, at), u16_at(data, at + 2) as u16);
        if at + 4 > data.len() {
            return;
        }
        at += 4;
        let (a, b) = if flags & WORDS != 0 { (i16_at(data, at), i16_at(data, at + 2)) } else { (u8_at(data, at) as u8 as i8 as i32, u8_at(data, at + 1) as u8 as i8 as i32) };
        let raw = if flags & WORDS != 0 { (u16_at(data, at), u16_at(data, at + 2)) } else { (u8_at(data, at), u8_at(data, at + 1)) };
        at += if flags & WORDS != 0 { 4 } else { 2 };
        let mut number = || {
            at += 2;
            i16_at(data, at - 2) as f32 / 16384.0
        };
        let [xx, xy, yx, yy] = if flags & 8 != 0 {
            let both = number();
            [both, 0.0, 0.0, both]
        } else if flags & 0x40 != 0 {
            [number(), 0.0, 0.0, number()]
        } else if flags & 0x80 != 0 {
            [number(), number(), number(), number()]
        } else {
            [1.0, 0.0, 0.0, 1.0]
        };
        let start = dots.len();
        collect(font, glyph, depth + 1, left, dots);
        for dot in &mut dots[start..] {
            (dot.x, dot.y) = (dot.x * xx + dot.y * yx, dot.x * xy + dot.y * yy);
        }
        // Entweder ein Abstand oder zwei Punkte, die aufeinander liegen sollen
        let (x, y) = if flags & OFFSETS != 0 {
            (a as f32, b as f32)
        } else {
            match (dots.get(base + raw.0), dots.get(start + raw.1)) {
                (Some(there), Some(here)) => (there.x - here.x, there.y - here.y),
                _ => (0.0, 0.0),
            }
        };
        dots[start..].iter_mut().for_each(|dot| (dot.x, dot.y) = (dot.x + x, dot.y + y));
        if flags & MORE == 0 || *left == 0 {
            return;
        }
    }
}
