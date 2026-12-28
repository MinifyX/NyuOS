// SPDX-License-Identifier: GPL-2.0-or-later
//! Aufteilung eines Balkens, überall dieselbe: Jeder Abschnitt hat zwei runde Enden. Gezeichnet wird er mit `Path::pill`.
use alloc::vec::Vec;

/// Abstand zwischen zwei Abschnitten
const GAP: i32 = 3;

/// Von wo bis wo die Abschnitte eines `length` langen und `thick` dicken Balkens gehen, ganz voll ist er bei `all`.
/// Was nicht 0 ist, wird mindestens so lang wie dick, sonst wären seine Enden nicht rund. Dafür geben die längsten etwas ab.
pub fn spans(length: i32, thick: i32, parts: &[u64], all: u64) -> Vec<(i32, i32)> {
    let (count, sum) = (parts.iter().filter(|&&part| part > 0).count() as i32, parts.iter().map(|&part| u128::from(part)).sum::<u128>());
    if count == 0 || length <= 0 {
        return parts.iter().map(|_| (0, 0)).collect();
    }
    // In einem sehr kurzen Balken wird alles gleich lang.
    let gap = if length > count * (GAP + 1) { GAP } else { 0 };
    let least = thick.min((length - gap * (count - 1)) / count).max(1);
    let filled = (i128::from(length) as u128 * sum / u128::from(all).max(sum)) as i32;
    let room = filled.max(count * least + gap * (count - 1)) - gap * (count - 1);
    let mut wide: Vec<i32> = parts.iter().map(|&part| if part == 0 { 0 } else { ((room as u128 * u128::from(part) / sum) as i32).max(least) }).collect();
    let mut over = wide.iter().sum::<i32>() - room;
    while over > 0 {
        let Some(most) = wide.iter_mut().max().filter(|most| **most > least) else { break };
        *most -= 1;
        over -= 1;
    }
    let mut at = 0;
    wide.into_iter().map(|wide| {
        let from = at;
        at += if wide > 0 { wide + gap } else { 0 };
        (from.min(length), (from + wide).min(length))
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Path, Rect, Scale};

    #[test]
    fn every_part_has_room_for_round_ends() {
        let sets: [&[u64]; 8] = [&[0], &[1], &[50], &[100], &[44, 24, 9, 2], &[1, 0, 1, 97], &[52, 33, 15], &[u64::MAX, 1]];
        for (parts, length, thick) in sets.iter().flat_map(|parts| (60..500).flat_map(move |length| [4, 6, 8, 10].map(|thick| (parts, length, thick)))) {
            let all = if parts[0] == u64::MAX { u64::MAX } else { 100 };
            let spans = spans(length, thick, parts, all);
            let mut end = 0;
            for (&part, &(from, to)) in parts.iter().zip(&spans) {
                assert!(if part == 0 { from == to } else { to - from >= thick && from >= end && to <= length }, "{parts:?} {length} {thick}: {spans:?}");
                end = end.max(to);
            }
            // Ganz voll reicht bis ans Ende, sonst nicht.
            let sum: u128 = parts.iter().map(|&part| u128::from(part)).sum();
            assert!(sum < u128::from(all) || (length - end) <= parts.len() as i32, "{parts:?} {length}: {spans:?}");
            assert!(sum > 50 || end <= length / 2 + 1, "{parts:?} {length}: {spans:?}");
        }
        // Zu kurz für alle: nichts steht über.
        assert!((1..40).all(|length| spans(length, 10, &[5, 5, 5, 5], 20).iter().all(|&(from, to)| from <= to && to <= length)));
        assert_eq!(spans(0, 8, &[5], 5), [(0, 0)]);
        assert_eq!(spans(100, 8, &[56], 100), [(0, 56)]);
    }
    /// Links wie rechts und oben wie unten, in jeder Größe
    #[test]
    fn both_ends_are_equally_round() {
        for (scale, thick, wide) in Scale::STEPS.map(Scale::new).into_iter().flat_map(|scale| (3..12).flat_map(move |thick| [thick, thick + 1, 50].map(|wide| (scale, thick, wide)))) {
            let area = scale.rect(&Rect::sized(7, 5, wide, thick));
            let mut path = Path::default();
            path.pill(area);
            let mask = path.fill(&area);
            let (width, height) = (area.width(), area.height());
            let at = |x: i32, y: i32| i32::from(mask.row(area.top + y)[x as usize]);
            for (x, y) in (0..width).flat_map(|x| (0..height).map(move |y| (x, y))) {
                assert!((at(x, y) - at(width - 1 - x, y)).abs() <= 24 && (at(x, y) - at(x, height - 1 - y)).abs() <= 24, "{scale:?} {thick} {wide}: {x} {y}");
            }
            // Die Ecke ist frei, die Mitte der Enden bedeckt.
            assert!(height < 4 || at(0, 0) < 90 && at(0, height / 2) > 120, "{scale:?} {thick} {wide}: {} {}", at(0, 0), at(0, height / 2));
        }
    }
}
