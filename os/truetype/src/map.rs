// SPDX-License-Identifier: GPL-2.0-or-later
//! Tabelle „cmap“: von Zeichen zu Umrissen
use crate::{from, u16_at, u32_at, u8_at};
use alloc::vec::Vec;

#[derive(Clone, Copy, Default)]
pub struct Map<'a> {
    data: &'a [u8],
    symbol: bool,
}
/// Eigene Zeichen von Symbolschriften stehen hier. Programme fragen meist nach den ersten 256.
const SYMBOLS: u32 = 0xf000;

impl<'a> Map<'a> {
    pub fn new(table: &'a [u8]) -> Map<'a> {
        let rank = |entry: &[u8]| match (u16_at(entry, 0), u16_at(entry, 2)) {
            (3, 10) => 6,
            (0, 4 | 6) => 5,
            (3, 1) => 4,
            (0, 0..=3) => 3,
            (3, 0) => 2,
            (1, 0) => 1,
            _ => 0,
        };
        let usable = |entry: &&[u8]| rank(entry) > 0 && matches!(u16_at(from(table, u32_at(entry, 4)), 0), 0 | 4 | 6 | 12 | 13);
        let best = from(table, 4).chunks_exact(8).take(u16_at(table, 2)).filter(usable).max_by_key(|entry| rank(entry));
        best.map_or(Map::default(), |entry| Map { data: from(table, u32_at(entry, 4)), symbol: rank(entry) == 2 })
    }
    pub fn of(table: &'a [u8], wanted: (usize, usize)) -> Option<Map<'a>> {
        let entry = from(table, 4).chunks_exact(8).take(u16_at(table, 2)).find(|entry| (u16_at(entry, 0), u16_at(entry, 2)) == wanted)?;
        Some(Map { data: from(table, u32_at(entry, 4)), symbol: wanted == (3, 0) })
    }
    pub fn is_symbol(&self) -> bool {
        self.symbol
    }
    pub fn get(&self, code: u32) -> u16 {
        match self.find(code) {
            0 if self.symbol && code < 0x100 => self.find(SYMBOLS + code),
            found => found,
        }
    }
    fn find(&self, code: u32) -> u16 {
        let data = self.data;
        let wanted = code as usize;
        match u16_at(data, 0) {
            0 if wanted < 256 => u8_at(data, 6 + wanted) as u16,
            4 if wanted < 0xffff => {
                let count = u16_at(data, 6) / 2;
                // Erster Teil, der nicht vor dem Zeichen endet
                let (mut low, mut high) = (0, count);
                while low < high {
                    let middle = (low + high) / 2;
                    if u16_at(data, 14 + 2 * middle) < wanted { low = middle + 1 } else { high = middle }
                }
                if low == count {
                    return 0;
                }
                let start = 16 + 2 * count + 2 * low;
                self.in_segment(wanted, start, count)
            }
            6 => wanted.checked_sub(u16_at(data, 6)).filter(|&at| at < u16_at(data, 8)).map_or(0, |at| u16_at(data, 10 + 2 * at) as u16),
            format @ (12 | 13) => {
                let groups = from(data, 16);
                let (mut low, mut high) = (0, u32_at(data, 12).min(groups.len() / 12));
                while low < high {
                    let middle = (low + high) / 2;
                    if u32_at(groups, 12 * middle + 4) < wanted { low = middle + 1 } else { high = middle }
                }
                let group = from(groups, 12 * low);
                match wanted.checked_sub(u32_at(group, 0)) {
                    Some(at) if group.len() >= 12 && wanted <= u32_at(group, 4) => u32_at(group, 8).wrapping_add(if format == 12 { at } else { 0 }) as u16,
                    _ => 0,
                }
            }
            _ => 0,
        }
    }
    fn in_segment(&self, wanted: usize, start: usize, count: usize) -> u16 {
        let data = self.data;
        let Some(at) = wanted.checked_sub(u16_at(data, start)) else { return 0 };
        let (shift, list) = (u16_at(data, start + 2 * count), start + 4 * count);
        let found = match u16_at(data, list) {
            0 => wanted,
            offset => match u16_at(data, list + offset + 2 * at) {
                0 => return 0,
                found => found,
            },
        };
        (found + shift) as u16
    }
    /// Zusammenhängende Bereiche der Zeichen, die einen Umriss haben
    pub fn ranges(&self) -> Vec<(u32, u32)> {
        let data = self.data;
        let mut parts: Vec<(usize, usize)> = Vec::new();
        match u16_at(data, 0) {
            0 => parts.push((0, 255)),
            4 => {
                let count = u16_at(data, 6) / 2;
                parts.extend((0..count).map(|i| (u16_at(data, 16 + 2 * count + 2 * i), u16_at(data, 14 + 2 * i).min(0xfffe))));
            }
            6 => parts.push((u16_at(data, 6), u16_at(data, 6) + u16_at(data, 8))),
            12 | 13 => parts.extend(from(data, 16).chunks_exact(12).take(u32_at(data, 12)).map(|group| (u32_at(group, 0), u32_at(group, 4).min(0x10_ffff)))),
            _ => {}
        }
        let mut found: Vec<(u32, u32)> = Vec::new();
        let mut next = 0;
        for (first, last) in parts {
            // Aufsteigend, sonst könnte eine Datei uns beliebig lange beschäftigen.
            for code in first.max(next)..=last {
                next = code + 1;
                if self.find(code as u32) == 0 {
                    continue;
                }
                match found.last_mut() {
                    Some((_, end)) if *end + 1 == code as u32 => *end += 1,
                    _ => found.push((code as u32, code as u32)),
                }
            }
        }
        found
    }
}
