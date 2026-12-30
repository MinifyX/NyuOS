// SPDX-License-Identifier: GPL-2.0-or-later
//! Haken in einem Kästchen, überall derselbe. Er schreibt sich wie mit einem Stift: kurz runter, am Knick fast stehen, dann mit Schwung hoch.
use crate::motion::{Curve, WHOLE};
use alloc::{vec, vec::Vec};

/// Seitenlänge des Bilds, das ganze Kästchen. Es wird beim Zeichnen gemittelt.
pub const TICK: i32 = 72;
/// So viele Millisekunden dauert der Haken.
pub const TICK_LONG: u64 = 380;
/// Zwei leicht gebogene Striche in 200steln der Seite: Anfang, zwei Griffe, Ende
const STROKES: [[(i64, i64); 4]; 2] = [[(50, 106), (64, 115), (76, 129), (85, 146)], [(85, 146), (100, 110), (122, 78), (154, 53)]];
const STEPS: i64 = 8;
/// Anteil des ersten Strichs an Weg und Zeit
const DOWN: (i32, i32) = (WHOLE * 315 / 1000, WHOLE * 38 / 100);

/// Wie viel nach so vielen Millisekunden geschrieben ist, von 0 bis `WHOLE`
pub fn written(millis: u64) -> i32 {
    let time = (millis.min(TICK_LONG) * WHOLE as u64 / TICK_LONG) as i32;
    let ((way, turn), part) = (DOWN, |from: i32, long: i32| (time - from) * WHOLE / long);
    if time <= turn {
        Curve([300, 100, 400, 1000]).at(part(0, turn)) * way / WHOLE
    } else {
        way + Curve([450, 0, 200, 1000]).at(part(turn, WHOLE - turn)) * (WHOLE - way) / WHOLE
    }
}
/// Der Haken, soweit er geschrieben ist. Die Deckkraft steht oben.
pub fn tick(done: i32, ink: u32) -> Vec<u32> {
    let mut pixels = vec![0u32; (TICK * TICK) as usize];
    // Der Knick liegt genau zwischen den Strichen, jeder hat gleich viele Stücke.
    let mut lines = Vec::new();
    for (stroke, (from, long)) in STROKES.iter().zip([(0, DOWN.0), (DOWN.0, WHOLE - DOWN.0)]) {
        let steps = STEPS * i64::from((done - from).clamp(0, long)) * 256 / i64::from(long);
        // In 1/256 Punkten, `t` in 1/256 eines Stücks
        let at = |t: i64| {
            let (t, s) = (t, STEPS * 256 - t);
            let whole = (STEPS * 256).pow(3);
            let part = |a: i64, b: i64, c: i64, d: i64| (s * s * s * a + 3 * s * s * t * b + 3 * s * t * t * c + t * t * t * d) * i64::from(TICK) * 256 / 200 / whole;
            let [a, b, c, d] = *stroke;
            (part(a.0, b.0, c.0, d.0), part(a.1, b.1, c.1, d.1))
        };
        let mut old = 0;
        while old < steps {
            let new = (old + 256).min(steps);
            lines.push((at(old), at(new)));
            old = new;
        }
    }
    // Halbe Breite des Strichs, so wie 2,2 auf 20
    let half = i64::from(TICK) * 256 * 11 / 200;
    for (at, pixel) in pixels.iter_mut().enumerate() {
        let place = |part: i32| i64::from(part) * 256 + 128;
        let (x, y) = (place(at as i32 % TICK), place(at as i32 / TICK));
        let near = lines.iter().any(|&((ax, ay), (bx, by))| {
            // Weit weg spart sich das Rechnen.
            if x < ax.min(bx) - half || x > ax.max(bx) + half || y < ay.min(by) - half || y > ay.max(by) + half {
                return false;
            }
            let (dx, dy) = (bx - ax, by - ay);
            let whole = (dx * dx + dy * dy).max(1);
            let along = ((x - ax) * dx + (y - ay) * dy).clamp(0, whole);
            (x - ax - dx * along / whole).pow(2) + (y - ay - dy * along / whole).pow(2) <= half * half
        });
        if near {
            *pixel = 0xff00_0000 | ink;
        }
    }
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_forward() {
        let steps: Vec<i32> = (0..=TICK_LONG).map(written).collect();
        assert!(steps[0] == 0 && *steps.last().unwrap() == WHOLE && steps.windows(2).all(|two| two[0] <= two[1]));
        // Am Knick steht der Stift fast.
        let turn = (TICK_LONG * 38 / 100) as usize;
        assert!(steps[turn + 8] - steps[turn - 8] < WHOLE / 40);
        let count = |done| tick(done, 0xffffff).iter().filter(|pixel| **pixel != 0).count();
        assert!(count(0) == 0 && count(WHOLE / 4) > 0 && count(WHOLE / 4) < count(WHOLE / 2) && count(WHOLE / 2) < count(WHOLE));
    }
}
