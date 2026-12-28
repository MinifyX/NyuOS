// SPDX-License-Identifier: GPL-2.0-or-later
//! VP8, das WebP mit Verlust (RFC 6386). Ein WebP enthält davon nur einzelne ganze Bilder, nie Unterschiede zum Bild davor.
use crate::{
    filled,
    tafeln::{AC, CHANGES, DC, MODES, START},
};
use alloc::vec::Vec;
use grafik::png::Picture;

/// Der Leser der einzelnen Entscheidungen. Hinter dem Ende stehen Nullen.
struct Bools<'a> {
    rest: core::slice::Iter<'a, u8>,
    value: u64,
    range: u32,
    /// So viele Bits liegen in `value` über die acht hinaus bereit, die gerade zählen.
    bits: i32,
    missing: i32,
}
impl<'a> Bools<'a> {
    fn new(data: &'a [u8]) -> Self {
        Bools { rest: data.iter(), value: 0, range: 255, bits: -8, missing: 0 }
    }
    fn bit(&mut self, chance: u8) -> bool {
        if self.bits < 0 {
            while self.bits <= 40 {
                let byte = self.rest.next().copied().unwrap_or_else(|| {
                    self.missing = self.missing.saturating_add(8);
                    0
                });
                self.value = self.value << 8 | u64::from(byte);
                self.bits += 8;
            }
        }
        let split = 1 + ((self.range - 1) * u32::from(chance) >> 8);
        let big = u64::from(split) << self.bits;
        let is_set = self.value >= big;
        if is_set {
            self.value -= big;
            self.range -= split;
        } else {
            self.range = split;
        }
        let shift = self.range.leading_zeros() - 24;
        self.range <<= shift;
        self.bits -= shift as i32;
        is_set
    }
    fn flag(&mut self) -> bool {
        self.bit(128)
    }
    fn number(&mut self, bits: u32) -> i32 {
        (0..bits).fold(0, |all, _| all << 1 | i32::from(self.flag()))
    }
    fn signed(&mut self, bits: u32) -> i32 {
        let value = self.number(bits);
        if self.flag() { -value } else { value }
    }
    /// Steht nur da, wenn ein Bit davor es sagt
    fn maybe(&mut self, bits: u32) -> i32 {
        if self.flag() { self.signed(bits) } else { 0 }
    }
    /// Mehr gelesen als da war. Zwei Bytes sind frei, der Leser schaut etwas voraus.
    fn is_over(&self) -> bool {
        self.missing > self.bits + 24
    }
}

/// Eine Farbebene. Links und oben ist ein Rand von einem Punkt, aus dem die Vorhersage am Bildrand liest.
struct Plane {
    line: usize,
    data: Vec<u8>,
}
impl Plane {
    fn new(width: usize, height: usize) -> Option<Plane> {
        let line = width + 1;
        let mut data = filled(line * (height + 1), 129)?;
        data[..line].fill(127);
        Some(Plane { line, data })
    }
    fn at(&self, x: usize, y: usize) -> usize {
        (y + 1) * self.line + x + 1
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Dc,
    Vertical,
    Horizontal,
    True,
}
/// Schrittweiten, jeweils für den ersten Koeffizienten und die übrigen
struct Steps {
    luma: [i32; 2],
    second: [i32; 2],
    chroma: [i32; 2],
}
/// Wie stark ein Makroblock geglättet wird
#[derive(Clone, Copy, Default)]
struct Smooth {
    limit: i32,
    inner_limit: i32,
    sharp: i32,
    inside: bool,
}

/// Breite und Höhe
pub fn size(data: &[u8]) -> Option<(usize, usize)> {
    let [tag, _, _, 0x9d, 0x01, 0x2a, a, b, c, d, ..] = *data else { return None };
    // Ein ganzes Bild, eine bekannte Fassung, zum Zeigen gedacht
    if tag & 1 != 0 || tag >> 1 & 7 > 3 || tag & 0x10 == 0 {
        return None;
    }
    let (width, height) = (u16::from_le_bytes([a, b]) & 0x3fff, u16::from_le_bytes([c, d]) & 0x3fff);
    (width > 0 && height > 0).then_some((width.into(), height.into()))
}
pub fn read(data: &[u8]) -> Option<Picture> {
    let (width, height) = size(data)?;
    let first = (usize::from(data[0]) | usize::from(data[1]) << 8 | usize::from(data[2]) << 16) >> 5;
    let (first, rest) = data[10..].split_at_checked(first)?;
    let (across, down) = (width.div_ceil(16), height.div_ceil(16));
    // Die Art der Vorhersage kostet jeden Makroblock mehr als ein Bit. So belegt eine kleine Datei auch nur wenig Speicher.
    if across * down > first.len() * 8 {
        return None;
    }
    let mut bools = Bools::new(first);
    let head = &mut bools;

    // Farbraum und ob abgeschnitten werden muss, beides ohne Folgen
    head.number(2);
    let has_segments = head.flag();
    let (mut has_map, mut absolute, mut quants, mut levels, mut map) = (false, true, [0; 4], [0; 4], [255; 3]);
    if has_segments {
        has_map = head.flag();
        if head.flag() {
            absolute = head.flag();
            quants = [(); 4].map(|_| head.maybe(7));
            levels = [(); 4].map(|_| head.maybe(6));
        }
        if has_map {
            map = [(); 3].map(|_| if head.flag() { head.number(8) as u8 } else { 255 });
        }
    }
    let is_simple = head.flag();
    let level = head.number(6);
    let sharpness = head.number(3);
    let (mut frame_delta, mut small_delta) = (0, 0);
    if head.flag() && head.flag() {
        let all = [(); 8].map(|_| head.maybe(6));
        (frame_delta, small_delta) = (all[0], all[4]);
    }
    let count = 1usize << head.number(2);
    let quant = head.number(7);
    let [luma_dc, second_dc, second_ac, chroma_dc, chroma_ac] = [(); 5].map(|_| head.maybe(4));
    let segment = |values: &[i32; 4], i: usize, usual: i32| match has_segments {
        true if absolute => values[i],
        true => values[i] + usual,
        false => usual,
    };
    let steps = [0, 1, 2, 3].map(|i| {
        let quant = segment(&quants, i, quant);
        let at = |delta: i32, most: i32| (quant + delta).clamp(0, most) as usize;
        Steps {
            luma: [DC[at(luma_dc, 127)].into(), AC[at(0, 127)].into()],
            second: [i32::from(DC[at(second_dc, 127)]) * 2, (i32::from(AC[at(second_ac, 127)]) * 155 / 100).max(8)],
            chroma: [DC[at(chroma_dc, 117)].into(), AC[at(chroma_ac, 127)].into()],
        }
    });
    let smooth = [0, 1, 2, 3].map(|i| {
        [0, small_delta].map(|small| {
            // Eine 0 für das ganze Bild schaltet das Glätten ab, auch wo ein Abschnitt etwas anderes sagt.
            let strength = (segment(&levels, i, level) + frame_delta + small).clamp(0, 63);
            if level == 0 || strength == 0 {
                return Smooth::default();
            }
            let mut inner_limit = strength;
            if sharpness > 0 {
                inner_limit = (strength >> if sharpness > 4 { 2 } else { 1 }).min(9 - sharpness);
            }
            let inner_limit = inner_limit.max(1);
            Smooth { limit: 2 * strength + inner_limit, inner_limit, sharp: i32::from(strength >= 15) + i32::from(strength >= 40), inside: false }
        })
    });
    // Ob die Wahrscheinlichkeiten für das nächste Bild bleiben
    head.flag();
    let mut chances = START;
    for (chance, &change) in chances.as_flattened_mut().as_flattened_mut().as_flattened_mut().iter_mut().zip(CHANGES.as_flattened().as_flattened().as_flattened()) {
        if head.bit(change) {
            *chance = head.number(8) as u8;
        }
    }
    let skip = if head.flag() { Some(head.number(8) as u8) } else { None };

    // Die Koeffizienten stehen in bis zu acht Teilen, reihum für jede Zeile von Makroblöcken einer.
    let (sizes, mut rest) = rest.split_at_checked(3 * (count - 1))?;
    let mut parts = Vec::new();
    for size in sizes.as_chunks::<3>().0 {
        let size = usize::from(size[0]) | usize::from(size[1]) << 8 | usize::from(size[2]) << 16;
        let (part, after) = rest.split_at(size.min(rest.len()));
        parts.push(Bools::new(part));
        rest = after;
    }
    parts.push(Bools::new(rest));

    let mut planes = [Plane::new(across * 16, down * 16)?, Plane::new(across * 8, down * 8)?, Plane::new(across * 8, down * 8)?];
    let mut smoothing = filled(across * down, Smooth::default())?;
    // Art der Vorhersage und ob es Koeffizienten gab, je Viererblock der Zeile darüber: 4 hell, 2 und 2 für die Farben, 1 für die Mittelwerte
    let mut top_modes = filled(across * 4, 0u8)?;
    let mut top_used = filled(across, [false; 9])?;
    for y in 0..down {
        let part = &mut parts[y % count];
        let (mut left_modes, mut left_used) = ([0u8; 4], [false; 9]);
        for x in 0..across {
            let segment = match has_map {
                true if head.bit(map[0]) => 2 + usize::from(head.bit(map[2])),
                true => usize::from(head.bit(map[1])),
                false => 0,
            };
            let is_skipped = skip.is_some_and(|chance| head.bit(chance));
            let whole = match head.bit(145) {
                false => None,
                true => Some(match head.bit(156) {
                    true if head.bit(128) => Mode::True,
                    true => Mode::Horizontal,
                    false if head.bit(163) => Mode::Vertical,
                    false => Mode::Dc,
                }),
            };
            let mut modes = [0u8; 16];
            let top_modes = &mut top_modes[x * 4..x * 4 + 4];
            if let Some(mode) = whole {
                let mode = match mode {
                    Mode::Dc => 0,
                    Mode::True => 1,
                    Mode::Vertical => 2,
                    Mode::Horizontal => 3,
                };
                top_modes.fill(mode);
                left_modes.fill(mode);
            } else {
                for (i, mode) in modes.iter_mut().enumerate() {
                    let (top, left) = (&mut top_modes[i % 4], &mut left_modes[i / 4]);
                    *mode = small_mode(head, &MODES[usize::from(*top)][usize::from(*left)]);
                    (*top, *left) = (*mode, *mode);
                }
            }
            let chroma = match head.bit(142) {
                false => Mode::Dc,
                true if !head.bit(114) => Mode::Vertical,
                true if head.bit(183) => Mode::True,
                true => Mode::Horizontal,
            };

            let mut blocks = [[0i16; 16]; 24];
            let mut is_used = false;
            let top_used = &mut top_used[x];
            if is_skipped {
                let kept = (top_used[8] && whole.is_none(), left_used[8] && whole.is_none());
                (*top_used, left_used) = ([false; 9], [false; 9]);
                (top_used[8], left_used[8]) = kept;
            } else {
                let steps = &steps[segment];
                let (mut kind, mut start) = (3, 0);
                if whole.is_some() {
                    let mut second = [0i16; 16];
                    let end = coefficients(part, &chances[1], usize::from(top_used[8]) + usize::from(left_used[8]), 0, steps.second, &mut second);
                    (top_used[8], left_used[8]) = (end > 0, end > 0);
                    spread(&second, &mut blocks);
                    (kind, start) = (0, 1);
                }
                for (i, block) in blocks.iter_mut().enumerate() {
                    // Stelle in der Liste darüber und in der links
                    let (kind, start, steps, top, left) = match i {
                        0..16 => (kind, start, steps.luma, i % 4, i / 4),
                        _ => (2, 0, steps.chroma, (i - 16) / 4 * 2 + 4 + i % 2, (i - 16) / 4 * 2 + 4 + i % 4 / 2),
                    };
                    let used = usize::from(top_used[top]) + usize::from(left_used[left]);
                    let end = coefficients(part, &chances[kind], used, start, steps, block);
                    (top_used[top], left_used[left]) = (end > start, end > start);
                    is_used |= end > 1 || block[0] != 0;
                }
            }
            smoothing[y * across + x] = Smooth { inside: is_used || whole.is_none(), ..smooth[segment][usize::from(whole.is_none())] };

            let [luma, others @ ..] = &mut planes;
            if let Some(mode) = whole {
                predict(luma, x, y, 16, mode);
                for (i, block) in blocks[..16].iter().enumerate() {
                    transform(luma, luma.at(x * 16 + i % 4 * 4, y * 16 + i / 4 * 4), block);
                }
            } else {
                // Rechts über dem Makroblock, gilt auch für die unteren Zeilen. Ganz rechts steht der letzte Punkt viermal da.
                let from = luma.at(x * 16 + 15, y * 16) - luma.line;
                let mut right = [if y == 0 { 127 } else { luma.data[from] }; 4];
                if x + 1 < across {
                    right.copy_from_slice(&luma.data[from + 1..from + 5]);
                }
                for (i, block) in blocks[..16].iter().enumerate() {
                    let at = luma.at(x * 16 + i % 4 * 4, y * 16 + i / 4 * 4);
                    predict_small(luma, at, modes[i], if i % 4 == 3 { Some(right) } else { None });
                    transform(luma, at, block);
                }
            }
            for (plane, blocks) in others.iter_mut().zip(blocks[16..].chunks_exact(4)) {
                predict(plane, x, y, 8, chroma);
                for (i, block) in blocks.iter().enumerate() {
                    transform(plane, plane.at(x * 8 + i % 2 * 4, y * 8 + i / 2 * 4), block);
                }
            }
        }
        if head.is_over() || part.is_over() {
            return None;
        }
    }
    // Die Vorhersage braucht die ungeglätteten Punkte, also erst jetzt.
    for (i, smooth) in smoothing.iter().enumerate().filter(|(_, smooth)| smooth.limit > 0) {
        let (x, y) = (i % across, i / across);
        for (plane, size) in planes.iter_mut().zip([16, 8, 8]).take(if is_simple { 1 } else { 3 }) {
            let (at, line) = (plane.at(x * size, y * size), plane.line);
            for (step, along, has_before) in [(1, line, x > 0), (line, 1, y > 0)] {
                if has_before {
                    edge(&mut plane.data, at, step, along, size, smooth, is_simple, true);
                }
                if smooth.inside {
                    for i in (4..size).step_by(4) {
                        edge(&mut plane.data, at + i * step, step, along, size, smooth, is_simple, false);
                    }
                }
            }
        }
    }
    colors(&planes, width, height)
}

fn small_mode(head: &mut Bools, chances: &[u8; 9]) -> u8 {
    let mut bit = |i: usize| head.bit(chances[i]);
    if !bit(0) {
        0
    } else if !bit(1) {
        1
    } else if !bit(2) {
        2
    } else if !bit(3) {
        if !bit(4) { 3 } else { 5 + u8::from(bit(5)) }
    } else if !bit(6) {
        4
    } else if !bit(7) {
        7
    } else {
        8 + u8::from(bit(8))
    }
}
/// Liest einen Viererblock und gibt zurück, vor welcher Stelle er aufhört.
fn coefficients(part: &mut Bools, chances: &[[[u8; 11]; 3]; 8], used: usize, start: usize, steps: [i32; 2], out: &mut [i16; 16]) -> usize {
    const BANDS: [usize; 17] = [0, 1, 2, 3, 6, 4, 5, 6, 6, 6, 6, 6, 6, 6, 6, 7, 0];
    const PLACES: [usize; 16] = [0, 1, 4, 8, 5, 2, 3, 6, 9, 12, 13, 10, 7, 11, 14, 15];
    let mut chance = &chances[BANDS[start]][used];
    let mut i = start;
    while i < 16 {
        if !part.bit(chance[0]) {
            return i;
        }
        while !part.bit(chance[1]) {
            i += 1;
            if i == 16 {
                return 16;
            }
            chance = &chances[BANDS[i]][0];
        }
        let value = if part.bit(chance[2]) { large(part, chance) } else { 1 };
        let value = if part.flag() { -value } else { value };
        out[PLACES[i]] = (value * steps[usize::from(i > 0)]) as i16;
        i += 1;
        chance = &chances[BANDS[i]][if value.abs() > 1 { 2 } else { 1 }];
    }
    16
}
fn large(part: &mut Bools, chance: &[u8; 11]) -> i32 {
    const MORE: [&[u8]; 4] =
        [&[173, 148, 140], &[176, 155, 140, 135], &[180, 157, 141, 134, 130], &[254, 254, 243, 230, 196, 177, 153, 140, 133, 130, 129]];
    let mut bit = |chance: u8| i32::from(part.bit(chance));
    if bit(chance[3]) == 0 {
        return if bit(chance[4]) == 0 { 2 } else { 3 + bit(chance[5]) };
    }
    if bit(chance[6]) == 0 {
        return if bit(chance[7]) == 0 { 5 + bit(159) } else { 7 + 2 * bit(165) + bit(145) };
    }
    let high = bit(chance[8]);
    let kind = 2 * high + bit(chance[9 + high as usize]);
    3 + (8 << kind) + MORE[kind as usize].iter().fold(0, |all, &chance| all << 1 | bit(chance))
}
/// Die Mittelwerte der 16 Viererblöcke sind noch einmal gemeinsam gepackt.
fn spread(second: &[i16; 16], blocks: &mut [[i16; 16]; 24]) {
    let mut half = [0i32; 16];
    for i in 0..4 {
        let [a, b, c, d] = [0, 4, 8, 12].map(|row| i32::from(second[row + i]));
        (half[i], half[4 + i], half[8 + i], half[12 + i]) = (a + d + b + c, a - d + b - c, a + d - b - c, a - d - b + c);
    }
    for (i, row) in half.as_chunks::<4>().0.iter().enumerate() {
        let [a, b, c, d] = [row[0] + 3, row[1], row[2], row[3]];
        for (j, value) in [a + d + b + c, a - d + b - c, a + d - b - c, a - d - b + c].into_iter().enumerate() {
            blocks[i * 4 + j][0] = (value >> 3) as i16;
        }
    }
}
/// Rechnet einen Viererblock zurück und zählt ihn zur Vorhersage dazu.
fn transform(plane: &mut Plane, at: usize, block: &[i16; 16]) {
    if *block == [0; 16] {
        return;
    }
    let one = |value: i32| (value.wrapping_mul(20091) >> 16) + value;
    let two = |value: i32| value.wrapping_mul(35468) >> 16;
    let turn = |[a, b, c, d]: [i32; 4]| {
        let (sum, less, inner, outer) = (a + c, a - c, two(b) - one(d), one(b) + two(d));
        [sum + outer, less + inner, less - inner, sum - outer]
    };
    let columns = [0, 1, 2, 3].map(|i| turn([0, 4, 8, 12].map(|row| i32::from(block[row + i]))));
    for y in 0..4 {
        let row = turn([columns[0][y] + 4, columns[1][y], columns[2][y], columns[3][y]]);
        for (pixel, value) in plane.data[at + y * plane.line..][..4].iter_mut().zip(row) {
            *pixel = (i32::from(*pixel) + (value >> 3)).clamp(0, 255) as u8;
        }
    }
}

/// Sagt einen ganzen Makroblock aus dem Rand darüber und links davon voraus.
fn predict(plane: &mut Plane, x: usize, y: usize, size: usize, mode: Mode) {
    let (at, line) = (plane.at(x * size, y * size), plane.line);
    let mut above = [0u8; 16];
    let above = &mut above[..size];
    above.copy_from_slice(&plane.data[at - line..][..size]);
    let corner = i32::from(plane.data[at - line - 1]);
    let mut middle = 128;
    if mode == Mode::Dc && (x > 0 || y > 0) {
        let top: usize = if y > 0 { above.iter().map(|&value| usize::from(value)).sum() } else { 0 };
        let left: usize = if x > 0 { (0..size).map(|i| usize::from(plane.data[at + i * line - 1])).sum() } else { 0 };
        let count = size * (usize::from(x > 0) + usize::from(y > 0));
        middle = ((top + left + count / 2) / count) as u8;
    }
    for i in 0..size {
        let left = plane.data[at + i * line - 1];
        let row = &mut plane.data[at + i * line..][..size];
        match mode {
            Mode::Dc => row.fill(middle),
            Mode::Vertical => row.copy_from_slice(above),
            Mode::Horizontal => row.fill(left),
            Mode::True => row.iter_mut().zip(&*above).for_each(|(pixel, &top)| *pixel = (i32::from(left) + i32::from(top) - corner).clamp(0, 255) as u8),
        }
    }
}
/// Dasselbe für einen Viererblock, hier auch schräg
fn predict_small(plane: &mut Plane, at: usize, mode: u8, right: Option<[u8; 4]>) {
    let line = plane.line;
    // Der Rand am Stück: links von unten nach oben, die Ecke, dann oben acht Punkte
    let mut edge = [0u8; 13];
    for (i, value) in edge[..4].iter_mut().enumerate() {
        *value = plane.data[at + (3 - i) * line - 1];
    }
    match right {
        Some(right) => {
            edge[4..9].copy_from_slice(&plane.data[at - line - 1..][..5]);
            edge[9..].copy_from_slice(&right);
        }
        None => edge[4..].copy_from_slice(&plane.data[at - line - 1..][..9]),
    }
    let edge = edge.map(u32::from);
    let two = |i: usize| (edge[i] + edge[i + 1] + 1) >> 1;
    // Um die Stelle herum, am Ende zählt der letzte Punkt doppelt
    let three = |i: usize| (edge[i.saturating_sub(1)] + 2 * edge[i] + edge[(i + 1).min(12)] + 2) >> 2;
    let middle = (edge[..4].iter().sum::<u32>() + edge[5..9].iter().sum::<u32>() + 4) >> 3;
    for y in 0..4 {
        for x in 0..4 {
            let value = match mode {
                0 => middle,
                1 => (edge[3 - y] + edge[5 + x]).saturating_sub(edge[4]).min(255),
                2 => three(5 + x),
                3 => three(3 - y),
                4 => three(6 + x + y),
                5 => three(4 + x - y),
                6 => match (2 * x + 1).checked_sub(y) {
                    Some(0) => three(4),
                    None => three(5 - y),
                    Some(i) if i % 2 == 1 => two(4 + i / 2),
                    Some(i) => three(4 + i / 2),
                },
                7 => match (x, y) {
                    (3, 2) => three(10),
                    (3, 3) => three(11),
                    _ if y % 2 == 0 => two(5 + x + y / 2),
                    _ => three(6 + x + y / 2),
                },
                8 => match 6 + x - 2 * y {
                    i @ 0..=6 if i % 2 == 0 => two(3 - y + x / 2),
                    7 => three(4),
                    i @ 0..=6 => three(i / 2 + 1),
                    _ => three(5 + x - 2),
                },
                _ => match x + 2 * y {
                    i @ 0..=5 if i % 2 == 0 => two(2 - i / 2),
                    i @ 0..=5 => three(2 - i / 2),
                    _ => edge[0],
                },
            };
            plane.data[at + y * line + x] = value as u8;
        }
    }
}

/// Glättet eine Kante: `step` führt über sie hinweg, `along` an ihr entlang.
#[allow(clippy::too_many_arguments)]
fn edge(data: &mut [u8], at: usize, step: usize, along: usize, size: usize, smooth: &Smooth, is_simple: bool, is_outer: bool) {
    let limit = 2 * (smooth.limit + if is_outer { 4 } else { 0 }) + 1;
    let short = |value: i32| value.clamp(-128, 127);
    for i in 0..size {
        let at = at + i * along;
        let get = |i: usize| i32::from(data[at + i * step - 4 * step]);
        let (p1, p0, q0, q1) = (get(2), get(3), get(4), get(5));
        if 4 * (p0 - q0).abs() + (p1 - q1).abs() > limit {
            continue;
        }
        let mut is_sharp = true;
        if !is_simple {
            let steps = [get(0) - get(1), get(1) - p1, p1 - p0, q0 - q1, q1 - get(6), get(6) - get(7)];
            if steps.iter().any(|step| step.abs() > smooth.inner_limit) {
                continue;
            }
            is_sharp = (p1 - p0).abs() > smooth.sharp || (q1 - q0).abs() > smooth.sharp;
        }
        let mut change = |i: usize, by: i32| {
            let pixel = &mut data[at + i * step - 4 * step];
            *pixel = (i32::from(*pixel) + by).clamp(0, 255) as u8;
        };
        let far = 3 * (q0 - p0);
        if is_outer && !is_sharp {
            let far = short(far + short(p1 - q1));
            for (i, weight) in [27, 18, 9].into_iter().enumerate() {
                let by = (weight * far + 63) >> 7;
                change(3 - i, by);
                change(4 + i, -by);
            }
            continue;
        }
        let far = short(if is_sharp { far + short(p1 - q1) } else { far });
        let (after, before) = (short(far + 4) >> 3, short(far + 3) >> 3);
        change(3, before);
        change(4, -after);
        if !is_sharp {
            change(2, (after + 1) >> 1);
            change(5, -((after + 1) >> 1));
        }
    }
}

/// Die Farben sind halb so fein aufgelöst. Jeder Punkt mischt sich aus den vier nächsten, der nächste zählt neunmal, der fernste einmal.
fn colors([luma, blue, red]: &[Plane; 3], width: usize, height: usize) -> Option<Picture> {
    let mut pixels = filled(width * height, 0u32)?;
    let (last_x, last_y) = (width.div_ceil(2) - 1, height.div_ceil(2) - 1);
    let other = |i: usize, last: usize| if i % 2 == 0 { (i / 2).saturating_sub(1) } else { (i / 2 + 1).min(last) };
    for (y, row) in pixels.chunks_exact_mut(width).enumerate() {
        let (near, far) = (blue.at(0, y / 2), blue.at(0, other(y, last_y)));
        for ((x, pixel), &light) in row.iter_mut().enumerate().zip(&luma.data[luma.at(0, y)..]) {
            let beside = other(x, last_x);
            let mixed = |plane: &Plane| {
                let get = |at: usize| i32::from(plane.data[at]);
                (9 * get(near + x / 2) + 3 * get(near + beside) + 3 * get(far + x / 2) + get(far + beside) + 8) >> 4
            };
            let (blue, red) = (mixed(blue), mixed(red));
            let light = i32::from(light) * 19077 >> 8;
            let byte = |value: i32| (value >> 6).clamp(0, 255) as u32;
            *pixel = 0xff << 24
                | byte(light + (red * 26149 >> 8) - 14234) << 16
                | byte(light - (blue * 6419 >> 8) - (red * 13320 >> 8) + 8708) << 8
                | byte(light + (blue * 33050 >> 8) - 17685);
        }
    }
    Some(Picture { width: width as i32, height: height as i32, pixels })
}
