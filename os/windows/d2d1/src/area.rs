// SPDX-License-Identifier: GPL-2.0-or-later
//! Flächen verrechnen: Alle Kanten werden an ihren Schnittpunkten geteilt. Übrig bleibt, wo auf einer Seite innen ist und auf der anderen außen.
use crate::{math::*, raster::Edge};
use alloc::{vec, vec::Vec};

/// Auf so feine Schritte rasten alle Punkte ein. Dann fallen gleiche Punkte auch wirklich zusammen.
const GRID: f64 = 1_048_576.0;
type Dot = (i64, i64);
fn snap(p: V) -> Dot {
    let one = |value: f64| below(value.clamp(-1e9, 1e9) * GRID + 0.5) as i64;
    (one(p.x), one(p.y))
}
fn loose(dot: Dot) -> V {
    v(dot.0 as f64 / GRID, dot.1 as f64 / GRID)
}
/// Von Punkt zu Punkt, der kleinere zuerst. Dahinter, wie oft jede der zwei Formen dort entlanggeht.
#[derive(Clone, Copy)]
struct Side {
    ends: [Dot; 2],
    ways: [i32; 2],
}

fn split(sides: &mut Vec<Side>) -> bool {
    // Nach dem linken Rand sortiert, dann kommt nur infrage, was sich waagerecht überdeckt.
    sides.sort_unstable_by_key(|side| side.ends);
    let mut cuts: Vec<(usize, Dot)> = Vec::new();
    for (i, one) in sides.iter().enumerate() {
        let (a, b) = (loose(one.ends[0]), loose(one.ends[1]));
        for (more, other) in sides[i + 1..].iter().enumerate() {
            if other.ends[0].0 > one.ends[1].0 {
                break;
            }
            let (low, high) = (one.ends[0].1.min(one.ends[1].1), one.ends[0].1.max(one.ends[1].1));
            if other.ends[0].1.max(other.ends[1].1) < low || other.ends[0].1.min(other.ends[1].1) > high {
                continue;
            }
            let k = i + 1 + more;
            let (c, d) = (loose(other.ends[0]), loose(other.ends[1]));
            // Endpunkte auf der anderen Kante
            let on = |p: Dot, ends: [Dot; 2]| {
                if p == ends[0] || p == ends[1] {
                    return false;
                }
                let (p, a, way) = (loose(p), loose(ends[0]), loose(ends[1]) - loose(ends[0]));
                let along = (p - a).dot(way) / way.dot(way);
                along > 0.0 && along < 1.0 && (p - a).cross(way).abs() <= way.length() * 0.75 / GRID
            };
            let mut touches = false;
            for end in other.ends {
                if on(end, one.ends) {
                    cuts.push((i, end));
                    touches = true;
                }
            }
            for end in one.ends {
                if on(end, other.ends) {
                    cuts.push((k, end));
                    touches = true;
                }
            }
            if touches || other.ends.iter().any(|end| one.ends.contains(end)) {
                continue;
            }
            let (way, across) = (b - a, d - c);
            let size = way.cross(across);
            if size == 0.0 {
                continue;
            }
            let (s, t) = ((c - a).cross(across) / size, (c - a).cross(way) / size);
            if s > 0.0 && s < 1.0 && t > 0.0 && t < 1.0 {
                let spot = snap(a + way * s);
                cuts.push((i, spot));
                cuts.push((k, spot));
            }
        }
    }
    if cuts.is_empty() {
        return false;
    }
    cuts.retain(|&(i, dot)| !sides[i].ends.contains(&dot));
    if cuts.is_empty() {
        return false;
    }
    cuts.sort_unstable();
    cuts.dedup();
    let mut new = Vec::with_capacity(sides.len() + cuts.len());
    let mut rest = &cuts[..];
    for (i, side) in sides.iter().enumerate() {
        let count = rest.iter().take_while(|cut| cut.0 == i).count();
        let (own, later) = rest.split_at(count);
        rest = later;
        let mut from = side.ends[0];
        // Sortiert liegen die Punkte auch auf der Kante in dieser Reihenfolge, bis auf das Einrasten. Das fängt der nächste Durchgang ab.
        for to in own.iter().map(|cut| cut.1).chain([side.ends[1]]) {
            push(&mut new, from, to, side.ways);
            from = to;
        }
    }
    *sides = new;
    true
}
fn push(sides: &mut Vec<Side>, from: Dot, to: Dot, ways: [i32; 2]) {
    match from.cmp(&to) {
        core::cmp::Ordering::Less => sides.push(Side { ends: [from, to], ways }),
        core::cmp::Ordering::Greater => sides.push(Side { ends: [to, from], ways: ways.map(|way| -way) }),
        core::cmp::Ordering::Equal => {}
    }
}

/// Der Rand von allem, wofür `inside` zustimmt. Es bekommt, wie oft jede der beiden Formen eine Stelle umläuft. Innen liegt immer rechts, y zeigt nach unten.
pub fn border(shapes: [&[Edge]; 2], inside: impl Fn([i32; 2]) -> bool) -> Vec<Edge> {
    let mut sides = Vec::with_capacity(shapes[0].len() + shapes[1].len());
    for (shape, ways) in shapes.into_iter().zip([[1, 0], [0, 1]]) {
        shape.iter().for_each(|&[a, b]| push(&mut sides, snap(a), snap(b), ways));
    }
    for _ in 0..8 {
        if !split(&mut sides) {
            break;
        }
    }
    // Gleiche Kanten zusammenlegen
    sides.sort_unstable_by_key(|side| side.ends);
    sides.dedup_by(|next, kept| {
        let same = next.ends == kept.ends;
        if same {
            kept.ways = [kept.ways[0] + next.ways[0], kept.ways[1] + next.ways[1]];
        }
        same
    });
    sides.retain(|side| side.ways != [0, 0]);
    // Von oben nach unten sortiert, für die Strahlen nach links
    let spots: Vec<[V; 2]> = sides.iter().map(|side| side.ends.map(loose)).collect();
    let mut out = Vec::new();
    for (i, (&[a, b], side)) in spots.iter().zip(&sides).enumerate() {
        let (way, middle) = (b - a, (a + b) * 0.5);
        let mut count = [0, 0];
        let flat = way.x.abs() > way.y.abs();
        for (k, (&[c, d], other)) in spots.iter().zip(&sides).enumerate() {
            // Weiter rechts beginnt alles rechts von uns.
            if c.x > middle.x {
                break;
            }
            if k == i {
                continue;
            }
            let hit = if flat {
                // Strahl nach oben
                (c.x <= middle.x) != (d.x <= middle.x) && c.y + (middle.x - c.x) * (d.y - c.y) / (d.x - c.x) < middle.y
            } else {
                (c.y <= middle.y) != (d.y <= middle.y) && c.x + (middle.y - c.y) * (d.x - c.x) / (d.y - c.y) < middle.x
            };
            if hit {
                let sign = if flat || d.y < c.y { 1 } else { -1 };
                count = [count[0] + sign * other.ways[0], count[1] + sign * other.ways[1]];
            }
        }
        let sign = if flat || way.y < 0.0 { 1 } else { -1 };
        let (near, far) = (inside(count), inside([count[0] + sign * side.ways[0], count[1] + sign * side.ways[1]]));
        if near != far {
            // Kanten nach rechts haben innen unten, Kanten nach oben haben innen rechts.
            out.push(if far == (sign > 0) { [a, b] } else { [b, a] });
        }
    }
    out
}
/// Kettet Kanten zu Ringen. Berühren sich zwei Flächen nur in einem Punkt, bleiben es zwei.
pub fn rings(edges: &[Edge]) -> Vec<Vec<V>> {
    let key = |p: V| snap(p);
    let mut starts: Vec<(Dot, usize)> = edges.iter().enumerate().map(|(i, edge)| (key(edge[0]), i)).collect();
    starts.sort_unstable();
    let mut used = vec![false; edges.len()];
    let mut out = Vec::new();
    for first in 0..edges.len() {
        if used[first] {
            continue;
        }
        let (mut ring, mut at) = (Vec::new(), first);
        loop {
            used[at] = true;
            let [from, to] = edges[at];
            ring.push(from);
            let (back, spot) = (from - to, key(to));
            let side = -back.turned();
            if spot == key(edges[first][0]) {
                break;
            }
            let begin = starts.partition_point(|start| start.0 < spot);
            let next = starts[begin..].iter().take_while(|start| start.0 == spot).filter(|start| !used[start.1]).map(|start| start.1).min_by(|&one, &other| {
                let angle = |i: usize| {
                    let way = edges[i][1] - edges[i][0];
                    let angle = unsafe { atan2(way.dot(side), way.dot(back)) };
                    if angle <= 1e-9 { angle + 2.0 * PI } else { angle }
                };
                angle(one).total_cmp(&angle(other))
            });
            match next {
                Some(next) => at = next,
                None => break,
            }
        }
        // Punkte mitten auf einer Geraden braucht niemand.
        let count = ring.len();
        let kept: Vec<V> = (0..count).filter(|&i| {
            let (before, here, after) = (ring[(i + count - 1) % count], ring[i], ring[(i + 1) % count]);
            let (one, other) = (here - before, after - here);
            one.cross(other).abs() > 1e-9 * one.length() * other.length() + 1e-12 || one.dot(other) < 0.0
        }).map(|i| ring[i]).collect();
        if kept.len() > 2 {
            out.push(kept);
        }
    }
    out
}
/// Fläche innerhalb der Ringe, Löcher abgezogen
pub fn size(edges: &[Edge]) -> f64 {
    let Some(middle) = edges.first().map(|edge| edge[0]) else { return 0.0 };
    edges.iter().map(|[a, b]| (*a - middle).cross(*b - middle)).sum::<f64>().abs() / 2.0
}
/// Zerlegt die Fläche zwischen Kanten, die sich nicht schneiden, in Dreiecke.
pub fn triangles(edges: &[Edge]) -> Vec<[V; 3]> {
    let mut sides: Vec<Edge> = edges.iter().filter(|edge| edge[0].y != edge[1].y).map(|&[a, b]| if a.y < b.y { [a, b] } else { [b, a] }).collect();
    sides.sort_unstable_by(|one, other| one[0].y.total_cmp(&other[0].y));
    let mut heights: Vec<f64> = sides.iter().flat_map(|side| [side[0].y, side[1].y]).collect();
    heights.sort_unstable_by(f64::total_cmp);
    heights.dedup();
    let (mut out, mut active, mut next) = (Vec::new(), Vec::<Edge>::new(), 0);
    for (&top, &bottom) in heights.iter().zip(heights.iter().skip(1)) {
        active.retain(|side| side[1].y > top);
        while next < sides.len() && sides[next][0].y <= top {
            active.push(sides[next]);
            next += 1;
        }
        let at = |side: &Edge, y: f64| side[0].x + (y - side[0].y) * (side[1].x - side[0].x) / (side[1].y - side[0].y);
        active.sort_unstable_by(|one, other| at(one, (top + bottom) / 2.0).total_cmp(&at(other, (top + bottom) / 2.0)));
        for pair in active.chunks_exact(2) {
            let [a, b, c, d] = [v(at(&pair[0], top), top), v(at(&pair[1], top), top), v(at(&pair[1], bottom), bottom), v(at(&pair[0], bottom), bottom)];
            if a.x < b.x {
                out.push([a, b, c]);
            }
            if d.x < c.x {
                out.push([a, c, d]);
            }
        }
    }
    out
}
