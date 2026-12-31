// SPDX-License-Identifier: GPL-2.0-or-later
//! Was ein ganzes Bild auf einmal ändert: Filter, Größe, Füllen und der Hintergrund
use crate::pixel::{channels, join, Ink};
use alloc::{vec, vec::Vec};

/// Helligkeit, Kontrast und Sättigung in Prozent, dann Weichzeichnen in halben Punkten
pub type Filter = [i32; 4];
pub const PLAIN: Filter = [100, 100, 100, 0];

pub fn filtered(inks: &[Ink], width: usize, filter: &Filter) -> Vec<Ink> {
    let [light, contrast, rich, soft] = *filter;
    let mut out: Vec<Ink> = inks.iter().map(|&ink| {
        let [strong, parts @ ..] = channels(ink);
        if strong == 0 {
            return 0;
        }
        let all = strong as i32;
        let parts = parts.map(|part| ((((part as i32 * light / 100).min(all) * 2 - all) * contrast / 100 + all) / 2).clamp(0, all));
        let gray = (parts[0] * 77 + parts[1] * 151 + parts[2] * 28) >> 8;
        let [red, green, blue] = parts.map(|part| (gray + (part - gray) * rich / 100).clamp(0, all) as u32);
        join([strong, red, green, blue])
    }).collect();
    if soft > 0 {
        blur(&mut out, width, (soft as usize * 47).div_ceil(100));
    }
    out
}
/// Dreimal das Mittel über `reach` Punkte nach allen Seiten. Der Rand zählt weiter, als ginge er so fort.
fn blur(inks: &mut Vec<Ink>, width: usize, reach: usize) {
    if width == 0 || inks.is_empty() {
        return;
    }
    let height = inks.len() / width;
    let span = 2 * reach as u32 + 1;
    let back = |sums: &[u32; 4]| join(sums.map(|sum| (sum + span / 2) / span));
    let add = |sums: &mut [u32; 4], new: Ink, old: Ink| sums.iter_mut().zip(channels(new)).zip(channels(old)).for_each(|((sum, new), old)| *sum = *sum + new - old);
    let first = |line: &dyn Fn(usize) -> Ink, count: usize| {
        let mut sums = channels(line(0)).map(|part| part * (reach as u32 + 1));
        (1..=reach).for_each(|at| add(&mut sums, line(at.min(count - 1)), 0));
        sums
    };
    let mut other = vec![0; inks.len()];
    for _ in 0..3 {
        for (from, to) in inks.chunks(width).zip(other.chunks_mut(width)) {
            let mut sums = first(&|at| from[at], width);
            for (x, cell) in to.iter_mut().enumerate() {
                *cell = back(&sums);
                add(&mut sums, from[(x + reach + 1).min(width - 1)], from[x.saturating_sub(reach)]);
            }
        }
        // Zeile für Zeile mit einer Summe je Spalte, so liegt alles nah beieinander.
        let mut sums: Vec<[u32; 4]> = (0..width).map(|x| first(&|y| other[y * width + x], height)).collect();
        for y in 0..height {
            let (new, old) = ((y + reach + 1).min(height - 1) * width, y.saturating_sub(reach) * width);
            for (x, sum) in sums.iter_mut().enumerate() {
                inks[y * width + x] = back(sum);
                add(sum, other[new + x], other[old + x]);
            }
        }
    }
}
/// Für jeden neuen Punkt, wo er anfängt und wie viel jeder alte zählt, zusammen 4096
fn weights(old: i32, new: i32) -> Vec<(usize, Vec<u32>)> {
    let (old, new) = (i64::from(old), i64::from(new));
    let reach = (old * 256 / new).max(256);
    (0..new).map(|at| {
        let middle = (2 * at + 1) * old * 128 / new;
        let (from, to) = (((middle - reach) >> 8).max(0), ((middle + reach >> 8) + 1).min(old));
        let raw: Vec<i64> = (from..to).map(|x| (reach - (x * 256 + 128 - middle).abs()).max(0)).collect();
        let sum = raw.iter().sum::<i64>().max(1);
        let mut out: Vec<u32> = raw.iter().map(|&one| (one * 4096 / sum) as u32).collect();
        // Was beim Runden verloren ging, bekommt der mittlere.
        let (missing, half) = (4096 - out.iter().sum::<u32>(), out.len() / 2);
        out[half] += missing;
        (from as usize, out)
    }).collect()
}
/// Eine andere Größe, mit `sharp` ohne Übergänge für Bilder aus wenigen Punkten
pub fn resized(inks: &[Ink], old: (i32, i32), new: (i32, i32), sharp: bool) -> Vec<Ink> {
    let (wide, high) = (old.0 as usize, old.1 as usize);
    if sharp {
        let from = |at: i32, old: i32, new: i32| (i64::from(at) * i64::from(old) / i64::from(new)) as usize;
        return (0..new.1).flat_map(|y| (0..new.0).map(move |x| (x, y))).map(|(x, y)| inks[from(y, old.1, new.1) * wide + from(x, old.0, new.0)]).collect();
    }
    let sum = |parts: &mut dyn Iterator<Item = (Ink, u32)>| {
        let mut all = [2048u32; 4];
        parts.for_each(|(ink, amount)| all.iter_mut().zip(channels(ink)).for_each(|(sum, part)| *sum += part * amount));
        join(all.map(|sum| sum >> 12))
    };
    let across = weights(old.0, new.0);
    let mut middle = Vec::with_capacity(new.0 as usize * high);
    for line in inks.chunks(wide) {
        middle.extend(across.iter().map(|(from, parts)| sum(&mut line[*from..].iter().copied().zip(parts.iter().copied()))));
    }
    let wide = new.0 as usize;
    let mut out = Vec::with_capacity(wide * new.1 as usize);
    for (from, parts) in weights(old.1, new.1) {
        out.extend((0..wide).map(|x| sum(&mut parts.iter().enumerate().map(|(at, &amount)| (middle[(from + at) * wide + x], amount)))));
    }
    out
}
/// Alle Punkte, die von `starts` aus zusammenhängen. `near` sagt, ob es vom ersten zum zweiten weitergeht.
fn flood(size: (i32, i32), starts: Vec<usize>, near: impl Fn(usize, usize) -> bool) -> Vec<bool> {
    let (wide, count) = (size.0 as usize, size.0 as usize * size.1 as usize);
    let mut found = vec![false; count];
    let mut open = starts;
    open.iter().for_each(|&at| found[at] = true);
    while let Some(at) = open.pop() {
        let x = at % wide;
        for next in [(x > 0).then(|| at - 1), (x + 1 < wide).then_some(at + 1), at.checked_sub(wide), Some(at + wide).filter(|&at| at < count)].into_iter().flatten() {
            if !found[next] && near(at, next) {
                found[next] = true;
                open.push(next);
            }
        }
    }
    found
}
fn apart(one: Ink, other: Ink) -> [u32; 4] {
    let (one, other) = (channels(one), channels(other));
    [0, 1, 2, 3].map(|at| one[at].abs_diff(other[at]))
}
/// Füllt eine Fläche, deren Farbe der bei `at` ähnelt, und einen Punkt darüber hinaus, damit kein heller Saum bleibt.
pub fn fill(inks: &mut [Ink], size: (i32, i32), at: (i32, i32), new: impl Fn(Ink) -> Ink) {
    let wide = size.0 as usize;
    let start = at.1 as usize * wide + at.0 as usize;
    let first = inks[start];
    let found = flood(size, vec![start], |_, next| apart(first, inks[next]).iter().all(|&by| by <= 42));
    for at in 0..inks.len() {
        let x = at % wide;
        if found[at] || x > 0 && found[at - 1] || x + 1 < wide && found[at + 1] || at >= wide && found[at - wide] || at + wide < found.len() && found[at + wide] {
            inks[at] = new(inks[at]);
        }
    }
}
/// Macht durchsichtig, was vom Rand her ohne deutliche Kante zusammenhängt.
pub fn cut_out(inks: &mut [Ink], size: (i32, i32)) {
    let (wide, high) = (size.0 as usize, size.1 as usize);
    let edge = (0..wide).flat_map(|x| [x, x + wide * (high - 1)]).chain((0..high).flat_map(|y| [y * wide, y * wide + wide - 1])).collect();
    let found = flood(size, edge, |from, next| apart(inks[from], inks[next]).iter().sum::<u32>() < 14);
    inks.iter_mut().zip(found).filter(|one| one.1).for_each(|(ink, _)| *ink = 0);
}
