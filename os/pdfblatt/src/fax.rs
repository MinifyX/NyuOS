// SPDX-License-Identifier: GPL-2.0-or-later
//! Schwarzweiße Bilder, gepackt wie beim Fax (Gruppe 3 und 4). So speichern viele Scanner.
use crate::object::Dict;
use alloc::{vec, vec::Vec};

/// Zeile für Weiß und Schwarz: Läufe von 0 bis 63, dann in Schritten von 64 bis 2560
static CODES: &str = include_str!("../daten/fax.txt");
const WIDE: u32 = 13;

struct Bits<'a> {
    data: &'a [u8],
    at: usize,
}
impl Bits<'_> {
    fn peek(&self, count: u32) -> u32 {
        let first = self.at / 8;
        let all = (0..4).fold(0u32, |all, i| all << 8 | u32::from(self.data.get(first + i).copied().unwrap_or(0)));
        all << (self.at % 8) >> (32 - count)
    }
    fn take(&mut self, count: u32) -> u32 {
        let value = self.peek(count);
        self.at += count as usize;
        value
    }
    fn is_over(&self) -> bool {
        self.at >= 8 * self.data.len()
    }
}
/// Zu jeden 13 Bits, wie lang der Code vorn ist und welcher Lauf
fn tables() -> [Vec<(u8, u16)>; 2] {
    let mut lines = CODES.lines();
    [(); 2].map(|_| {
        let mut table = vec![(0, 0); 1 << WIDE];
        for (i, code) in lines.next().unwrap_or("").split(' ').enumerate() {
            let size = code.len() as u32;
            let first = usize::from_str_radix(code, 2).unwrap_or(0) << (WIDE - size);
            let run = if i < 64 { i } else { 64 * (i - 63) };
            table[first..first + (1 << (WIDE - size))].fill((size as u8, run as u16));
        }
        table
    })
}
/// Liefert Zeilen mit einem Bit je Punkt, 1 ist weiß, wie es ein Bild in Graustufen braucht.
pub fn unpack(data: &[u8], params: Option<&Dict>, height: usize) -> Vec<u8> {
    let whole = |name: &str, usual: i64| params.and_then(|all| all.get(name)?.whole()).unwrap_or(usual);
    let flag = |name: &str| params.and_then(|all| all.get(name)) == Some(&crate::Object::Bool(true));
    let (kind, wide) = (whole("K", 0), whole("Columns", 1728).clamp(1, 1 << 16) as usize);
    let rows = match whole("Rows", 0) { 0 => height, rows => rows.max(0) as usize }.min(1 << 17);
    let (aligned, black) = (flag("EncodedByteAlign"), flag("BlackIs1"));
    let tables = tables();
    let mut bits = Bits { data, at: 0 };
    let mut out = Vec::new();
    // Stellen, an denen die Farbe wechselt. Die Zeile über der ersten ist weiß.
    let mut above: Vec<usize> = Vec::new();
    for _ in 0..rows {
        if aligned {
            bits.at = bits.at.next_multiple_of(8);
        }
        let mut flat = kind == 0;
        // Vor einer Zeile kann ein Zeichen für ihren Anfang stehen, auch mit Füllung.
        if kind >= 0 {
            let kept = bits.at;
            let mut zeros = 0;
            while !bits.is_over() && bits.peek(1) == 0 {
                (bits.at, zeros) = (bits.at + 1, zeros + 1);
            }
            if zeros >= 11 {
                bits.at += 1;
                if kind > 0 {
                    flat = bits.take(1) == 1;
                }
            } else {
                bits.at = kept;
            }
        } else if bits.peek(12) == 1 {
            break;
        }
        if bits.is_over() {
            break;
        }
        let row = if flat { flat_row(&mut bits, &tables, wide) } else { row(&mut bits, &tables, wide, &above) };
        let start = out.len();
        out.resize(start + wide.div_ceil(8), if black { 0u8 } else { 0xff });
        for pair in row.chunks(2) {
            for x in pair[0]..pair.get(1).copied().unwrap_or(wide).min(wide) {
                out[start + x / 8] ^= 0x80 >> (x % 8);
            }
        }
        above = row;
    }
    out.resize(rows * wide.div_ceil(8), if black { 0 } else { 0xff });
    out
}
/// Ein Lauf in einer Farbe. Lange bestehen aus mehreren Teilen.
fn run(bits: &mut Bits, table: &[(u8, u16)]) -> Option<usize> {
    let mut all = 0;
    loop {
        let (size, run) = table[bits.peek(WIDE) as usize];
        if size == 0 {
            return None;
        }
        bits.at += usize::from(size);
        all += usize::from(run);
        if run < 64 {
            return Some(all);
        }
    }
}
fn flat_row(bits: &mut Bits, tables: &[Vec<(u8, u16)>; 2], wide: usize) -> Vec<usize> {
    let (mut out, mut at, mut color) = (Vec::new(), 0, 0);
    while at < wide {
        let Some(run) = run(bits, &tables[color]) else { break };
        at = (at + run).min(wide);
        out.push(at);
        color ^= 1;
    }
    out
}
/// Beschreibt, wo sich etwas gegenüber der Zeile darüber verschiebt.
fn row(bits: &mut Bits, tables: &[Vec<(u8, u16)>; 2], wide: usize, above: &[usize]) -> Vec<usize> {
    let (mut out, mut at, mut color): (Vec<usize>, usize, usize) = (Vec::new(), 0, 0);
    let mut started = false;
    while at < wide {
        // Der nächste Wechsel darüber in die andere Farbe
        let mut first = above.iter().position(|&x| x > at || !started && x == 0).unwrap_or(above.len());
        if first % 2 != color {
            first += 1;
        }
        let place = |i: usize| above.get(i).copied().unwrap_or(wide);
        let (b1, b2) = (place(first), place(first + 1));
        let mut turn = |to: i64, at: &mut usize, bits: &mut Bits, size: usize| {
            bits.at += size;
            *at = to.clamp(0, wide as i64) as usize;
            out.push(*at);
            color ^= 1;
        };
        let near = b1 as i64;
        started = true;
        match bits.peek(7) {
            64.. => turn(near, &mut at, bits, 1),
            48..=63 => turn(near + 1, &mut at, bits, 3),
            32..=47 => turn(near - 1, &mut at, bits, 3),
            16..=31 => {
                bits.at += 3;
                for _ in 0..2 {
                    let Some(run) = run(bits, &tables[color]) else { return out };
                    at = (at + run).min(wide);
                    out.push(at);
                    color ^= 1;
                }
            }
            8..=15 => {
                bits.at += 4;
                at = b2;
            }
            6 | 7 => turn(near + 2, &mut at, bits, 6),
            4 | 5 => turn(near - 2, &mut at, bits, 6),
            3 => turn(near + 3, &mut at, bits, 7),
            2 => turn(near - 3, &mut at, bits, 7),
            _ => break,
        }
    }
    out
}
