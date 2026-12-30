// SPDX-License-Identifier: GPL-2.0-or-later
//! Aus Umrissen wird Deckung. Direct2D prüft je Bildpunkt 8 mal 8 Stellen, für Schrift 4 mal 4. Ohne weiche Kanten ist es nur die Mitte.
use crate::math::*;
use alloc::{vec, vec::Vec};

/// Eine Kante in Bildpunkten
pub type Edge = [V; 2];

/// So fein liegen die Ecken der Kanten, gezählt von einer Stelle bis zur nächsten.
const FINE: i64 = 256;
struct Side {
    /// Erste und letzte Zeile von Stellen, die letzte zählt nicht mehr dazu.
    rows: [i32; 2],
    /// Erste Stelle rechts der Kante, und wie weit es bis dorthin noch ist. Ganze Zahlen, sonst fielen genaue Treffer mal so, mal so aus.
    x: i64,
    rest: i64,
    /// So viel kommt je Zeile dazu.
    step: i64,
    more: i64,
    height: i64,
    way: i32,
}
fn whole(value: f64) -> i64 {
    // So weit weg ist nichts mehr zu sehen, und beim Rechnen läuft nichts über.
    down(value.clamp(-1e9, 1e9) + 0.5).into()
}

/// Was innen ist
#[derive(Clone, Copy, PartialEq)]
pub enum Rule {
    /// Jede zweite Fläche
    Alternate,
    /// Alles, was umrundet wird
    Winding,
    /// Wie `Winding`, dazu zählt eine Stelle mit, die genau auf der rechten Kante liegt. So füllt Windows Schrift.
    Letters,
}
impl Rule {
    pub fn of(winding: bool) -> Rule {
        if winding { Rule::Winding } else { Rule::Alternate }
    }
}
/// Ruft `row` für jede Zeile mit Deckung auf: Zeile, erster Punkt, Deckung je Punkt bis `fine`². `fine` ist 8, 4 oder 1.
pub fn cover(edges: &[Edge], rule: Rule, fine: i32, clip: Block, mut row: impl FnMut(i32, i32, &[u8])) {
    if clip.is_empty() {
        return;
    }
    let scale = f64::from(fine) * FINE as f64;
    let mut sides: Vec<Side> = edges.iter().filter_map(|&[a, b]| {
        let (a, b) = ([whole(a.x * scale), whole(a.y * scale)], [whole(b.x * scale), whole(b.y * scale)]);
        let (top, end, way) = if a[1] < b[1] { (a, b, 1) } else { (b, a, -1) };
        // Eine Stelle liegt immer in der Mitte. Oben zählt der Rand mit, unten nicht.
        let first = |y: i64| (y + FINE / 2 - 1).div_euclid(FINE) as i32;
        let rows = [first(top[1]).max(clip.top * fine), first(end[1]).min(clip.bottom * fine)];
        if rows[0] >= rows[1] {
            return None;
        }
        let (wide, high) = (end[0] - top[0], end[1] - top[1]);
        // Aufrunden heißt: erst den Teiler weniger eins dazu, dann abrunden.
        let (height, x) = (FINE * high, (top[0] - FINE / 2) * high + (FINE * i64::from(rows[0]) + FINE / 2 - top[1]) * wide + FINE * high - 1);
        Some(Side { rows, x: x.div_euclid(height), rest: x.rem_euclid(height), step: (FINE * wide).div_euclid(height), more: (FINE * wide).rem_euclid(height), height, way })
    }).collect();
    sides.sort_unstable_by_key(|side| side.rows[0]);
    let Some(first) = sides.first().map(|side| side.rows[0]) else { return };
    let last = sides.iter().map(|side| side.rows[1]).max().unwrap_or(0);
    let width = clip.width();
    let (mut change, mut full) = (vec![0i16; width + 1], vec![0u8; width]);
    let (mut active, mut next): (Vec<usize>, usize) = (Vec::new(), 0);
    let mut crossings: Vec<(i32, i32, i32)> = Vec::new();
    let (left, right) = (clip.left * fine, clip.right * fine);
    let shift = fine.trailing_zeros();
    // Die Punkte, die in dieser Zeile etwas abbekommen
    let mut touched = [usize::MAX, 0];
    let mut line = first;
    while line < last {
        while next < sides.len() && sides[next].rows[0] <= line {
            active.push(next);
            next += 1;
        }
        active.retain(|&i| sides[i].rows[1] > line);
        crossings.clear();
        for &i in &active {
            let side = &mut sides[i];
            // Liegt die Stelle genau auf der Kante, bleibt hier kein Rest.
            let on_edge = rule == Rule::Letters && side.rest == side.height - 1;
            let limit = |x: i64| x.clamp(left.into(), right.into()) as i32;
            crossings.push((limit(side.x), side.way, limit(side.x + i64::from(on_edge))));
            (side.x, side.rest) = (side.x + side.step, side.rest + side.more);
            if side.rest >= side.height {
                (side.x, side.rest) = (side.x + 1, side.rest - side.height);
            }
        }
        crossings.sort_unstable_by_key(|crossing| crossing.0);
        let (mut count, mut from) = (0i32, 0);
        for &(x, way, behind) in &crossings {
            let inside = |count: i32| if rule == Rule::Alternate { count & 1 != 0 } else { count != 0 };
            let before = inside(count);
            count += way;
            match (before, inside(count)) {
                (false, true) => from = x,
                (true, false) if behind > from => {
                    let (a, b) = ((from - left) as usize, (behind - left) as usize);
                    let (one, other) = (a >> shift, b >> shift);
                    let (skipped, more) = ((a - (one << shift)) as i16, (b - (other << shift)) as i16);
                    // `change` sagt, um wie viel sich die Deckung von einem Punkt zum nächsten ändert.
                    let whole = fine as i16;
                    change[one] += whole - skipped;
                    if one < width {
                        change[one + 1] += skipped;
                    }
                    change[other] -= whole - more;
                    if other < width {
                        change[other + 1] -= more;
                    }
                    touched = [touched[0].min(one), touched[1].max((other + 1).min(width))];
                }
                _ => {}
            }
        }
        let height = line.div_euclid(fine);
        line += 1;
        // Zeilen ohne Kanten überspringen
        if active.iter().all(|&i| sides[i].rows[1] <= line) && next < sides.len() {
            line = line.max(sides[next].rows[0]);
        }
        let [from, to] = touched;
        if from < to && (line >= last || line.div_euclid(fine) != height) {
            let mut sum = 0;
            for (change, full) in change[from..to].iter_mut().zip(&mut full[from..to]) {
                sum += *change;
                *change = 0;
                *full = sum as u8;
            }
            change[to] = 0;
            row(height, clip.left + from as i32, &full[from..to]);
            touched = [usize::MAX, 0];
        }
    }
}
/// So viel von den Punkten ab `first` liegt zwischen `from` und `to`.
pub fn part(first: i32, from: f64, to: f64) -> f32 {
    (to.min(f64::from(first) + 1.0) - from.max(first.into())).clamp(0.0, 1.0) as f32
}
