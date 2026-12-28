// SPDX-License-Identifier: GPL-2.0-or-later
//! Bewegungen: Kurven wie `cubic-bezier` in CSS und ein Bild, das beim Zeichnen seine Größe ändert.
use crate::{mix, Canvas, Color, Rect, Surface};
use alloc::vec;

/// Ein Ganzes: der Verlauf einer Bewegung und jede Größe zählen in 4096steln.
pub const WHOLE: i32 = 4096;

/// Kurve von 0 bis 1 mit zwei Griffen in Tausendsteln. `time` und das Ergebnis zählen bis `WHOLE`, unterwegs darf es darüber hinausgehen.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Curve(pub [i32; 4]);
impl Curve {
    pub fn at(self, time: i32) -> i32 {
        const ONE: i64 = 1 << 14;
        if time <= 0 {
            return 0;
        }
        if time >= WHOLE {
            return WHOLE;
        }
        let [x1, y1, x2, y2] = self.0.map(|part| i64::from(part) * ONE / 1000);
        let part = |a: i64, b: i64, t: i64| {
            let s = ONE - t;
            ((3 * s * s / ONE * t / ONE) * a + (3 * s * t / ONE * t / ONE) * b) / ONE + t * t / ONE * t / ONE
        };
        // Waagerecht steigt sie immer, also lässt sich die Stelle eingrenzen.
        let (mut low, mut high, wanted) = (0, ONE, i64::from(time) * ONE / i64::from(WHOLE));
        while high - low > 1 {
            let middle = (low + high) / 2;
            if part(x1, x2, middle) < wanted { low = middle } else { high = middle }
        }
        (part(y1, y2, high) * i64::from(WHOLE) / ONE) as i32
    }
}

/// Wie Startmenü und Kalender auf- und zugehen. Alles bis `WHOLE`, nur der Weg zur Leiste hin zählt in 1/16 Punkten.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct State {
    pub scale: i32,
    pub alpha: i32,
    pub shift: i32,
    /// Radius des Kreises, in dem es zu sehen ist, `WHOLE` = alles
    pub circle: i32,
}
impl State {
    pub const DONE: State = State { scale: WHOLE, alpha: WHOLE, shift: 0, circle: WHOLE };
}
/// Als Weg: ganz hinter die Leiste
pub const BEHIND: i32 = -1;
pub struct Way {
    /// In Nanosekunden
    pub long: u64,
    curve: Curve,
    /// So fängt es an oder hört es auf.
    pub state: State,
}
impl Way {
    /// Stand nach dieser Zeit
    pub fn between(&self, from: State, to: State, gone: u64) -> State {
        let part = self.curve.at((gone.min(self.long) * WHOLE as u64 / self.long) as i32);
        let between = |from: i32, to: i32| from + ((i64::from(to) - i64::from(from)) * i64::from(part) / i64::from(WHOLE)) as i32;
        State { scale: between(from.scale, to.scale), alpha: between(from.alpha, to.alpha).clamp(0, WHOLE), shift: between(from.shift, to.shift),
            circle: between(from.circle, to.circle).clamp(0, WHOLE) }
    }
}
pub struct Kind {
    pub opens: Way,
    pub closes: Way,
    /// Die Zeilen rücken nacheinander nach.
    pub rows: bool,
}
const MILLISECOND: u64 = 1_000_000;
const fn way(millis: u64, curve: [i32; 4], scale: i32, alpha: i32, shift: i32, circle: i32) -> Way {
    Way { long: millis * MILLISECOND, curve: Curve(curve), state: State { scale: WHOLE * scale / 100, alpha, shift, circle } }
}
const OUT: [i32; 4] = [200, 900, 300, 1000];
const IN: [i32; 4] = [400, 0, 1000, 1000];
/// In der Reihenfolge von `BAR_MOTION`: Nacheinander, Aufklappen, Hochgleiten, Kreis
pub const KINDS: [Kind; 4] = [
    Kind { opens: way(200, OUT, 94, 0, 10 * 16, WHOLE), closes: way(130, IN, 96, 0, 6 * 16, WHOLE), rows: true },
    Kind { opens: way(180, [200, 900, 300, 1300], 90, 0, 0, WHOLE), closes: way(120, IN, 95, 0, 0, WHOLE), rows: false },
    Kind { opens: way(240, OUT, 100, WHOLE, BEHIND, WHOLE), closes: way(170, IN, 100, WHOLE, BEHIND, WHOLE), rows: false },
    Kind { opens: way(320, [300, 600, 300, 1000], 100, WHOLE, 0, 0), closes: way(200, [500, 0, 800, 500], 100, WHOLE, 0, 0), rows: false },
];
/// Zeilen: Dauer, Weg in Punkten, wann die erste losläuft und wie viel später jede weitere. Bei vielen rücken sie zusammen, damit es nie länger dauert.
const ROW_LONG: u64 = 190 * MILLISECOND;
pub const ROW_WAY: i32 = 14;
const ROW_FIRST: u64 = 30 * MILLISECOND;
const ROW_NEXT: u64 = 13 * MILLISECOND;
const ROW_MOST: u64 = 8 * ROW_NEXT;
pub const ROWS_LONG: u64 = ROW_FIRST + ROW_MOST + ROW_LONG;
/// Wie weit eine Zeile nach dieser Zeit ist. `at` zählt vom Knopf aus.
pub fn row_part(run: u64, at: usize, count: usize) -> i32 {
    let start = ROW_FIRST + ROW_NEXT.min(ROW_MOST / (count.max(2) as u64 - 1)) * at as u64;
    Curve(OUT).at((run.saturating_sub(start).min(ROW_LONG) * WHOLE as u64 / ROW_LONG) as i32)
}
/// So lange hüpft ein Symbol im Dock und so weit, in Punkten.
pub const HOP_LONG: u64 = 620 * MILLISECOND;
pub const HOP: i32 = 24;
/// Wie hoch es dabei gerade ist, in 1/256 Punkten
pub fn hop(gone: u64) -> i32 {
    const UP: Curve = Curve([200, 700, 400, 1000]);
    const DOWN: Curve = Curve([600, 0, 800, 400]);
    let time = (gone.min(HOP_LONG) * 100 * WHOLE as u64 / HOP_LONG) as i32;
    for (from, to, curve, low, high) in [(0, 30, UP, 0, HOP), (30, 60, DOWN, HOP, 0), (60, 78, UP, 0, 9), (78, 100, DOWN, 9, 0)] {
        if time < to * WHOLE {
            return (low * 256) + (high - low) * curve.at((time - from * WHOLE) / (to - from)) / (WHOLE / 256);
        }
    }
    0
}

/// Zeichnet ein Bild mit eigener Deckkraft je Punkt in einer anderen Größe. `left`, `top`, `width` und `height` sind 1/256 echte
/// Punkte, dadurch wandert es ohne Ruckeln. Jeder Punkt ist gemittelt aus allem, was unter ihm liegt. `alpha` geht bis 255.
pub fn placed(canvas: &mut Canvas, image: &Surface, [left, top, width, height]: [i32; 4], alpha: u32, change: impl Fn(Color) -> Color) {
    let size = image.bounds();
    if width < 256 || height < 256 || size.is_empty() || alpha == 0 {
        return;
    }
    let mut canvas = canvas.real();
    let area = Rect::new(left.div_euclid(256), top.div_euclid(256), (left + width).div_euclid(256) + 1, (top + height).div_euclid(256) + 1);
    let shown = area.meet(&canvas.visible());
    if shown.is_empty() {
        return;
    }
    // In eigener Größe an ganzen Punkten liegt unter jedem genau einer.
    if (width, height) == (size.right * 256, size.bottom * 256) && left % 256 == 0 && top % 256 == 0 {
        let (left, top) = (left / 256, top / 256);
        return canvas.rows(&Rect::sized(left, top, size.right, size.bottom), |y, first, row| {
            for (pixel, &color) in row.iter_mut().zip(&image.read(y - top)[(first - left) as usize..]) {
                if color >> 24 > 0 {
                    *pixel = mix(*pixel, change(color & 0xff_ffff), (color >> 24) * alpha / 255);
                }
            }
        });
    }
    // Welche Punkte des Bilds unter einem liegen: der erste, und wie viel er und die nächsten zählen, zusammen 256
    let under = |at: i32, start: i32, length: i32, count: i32| {
        let real = |place: i64| (place - i64::from(start)) * i64::from(count) * 256 / i64::from(length);
        let (from, to) = (real(i64::from(at) * 256), real(i64::from(at) * 256 + 256));
        // Vergrößert wird zwischen zwei Nachbarn gemischt.
        let (from, wide) = if to - from < 256 { ((from + to) / 2 - 128, 256) } else { (from, to - from) };
        (from, from + wide)
    };
    let shares = |(from, to): (i64, i64), count: i32, mut work: &mut dyn FnMut(i32, u32)| {
        let work = &mut work;
        let (first, last, mut given) = (from.div_euclid(256), (to - 1).div_euclid(256), 0);
        for i in first..=last {
            // Gerundet wird die Summe, dann bleibt nichts übrig.
            let until = ((((i + 1) * 256).min(to) - from) * 256 / (to - from)) as u32;
            if (0..i64::from(count)).contains(&i) && until > given {
                work(i as i32, until - given);
            }
            given = until;
        }
    };
    let columns: vec::Vec<(i64, i64)> = (shown.left..shown.right).map(|x| under(x, left, width, size.right)).collect();
    let used = |at: i64| at.div_euclid(256).clamp(0, i64::from(size.right)) as usize;
    let (first, last) = (used(columns[0].0), used(columns[columns.len() - 1].1 + 255));
    let mut line = vec![[0u32; 4]; size.right as usize];
    canvas.rows(&shown, |y, _, row| {
        line[first..last].fill([0; 4]);
        shares(under(y, top, height, size.bottom), size.bottom, &mut |from, share| {
            for (sum, &color) in line[first..last].iter_mut().zip(&image.read(from)[first..last]) {
                let own = (color >> 24) * share;
                sum[0] += own;
                sum[1] += own * (color >> 16 & 255);
                sum[2] += own * (color >> 8 & 255);
                sum[3] += own * (color & 255);
            }
        });
        for (pixel, &column) in row.iter_mut().zip(&columns) {
            let mut sums = [0u32; 4];
            shares(column, size.right, &mut |from, share| (0..4).for_each(|i| sums[i] += line[from as usize][i] * share));
            let own = sums[0] >> 8;
            if own < 128 {
                continue;
            }
            let part = |sum: u32| ((sum >> 8) / own).min(255);
            let color = change(part(sums[1]) << 16 | part(sums[2]) << 8 | part(sums[3]));
            *pixel = mix(*pixel, color, ((own + 128) >> 8).min(255) * alpha / 255);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Pixels;

    #[test]
    fn curves_match() {
        // Dieselbe Rechnung mit Gleitkomma
        for [x1, y1, x2, y2] in [[200, 900, 300, 1300], [400, 0, 1000, 1000], [500, 0, 800, 400], [200, 700, 400, 1000], [0, 0, 1000, 1000]] {
            let bezier = |a: i32, b: i32, t: f64| 3. * (1. - t) * (1. - t) * t * f64::from(a) / 1000. + 3. * (1. - t) * t * t * f64::from(b) / 1000. + t * t * t;
            for time in 0..=WHOLE {
                let (mut low, mut high) = (0., 1.);
                for _ in 0..50 {
                    let middle = (low + high) / 2.;
                    if bezier(x1, x2, middle) < f64::from(time) / 4096. { low = middle } else { high = middle }
                }
                let (found, wanted) = (Curve([x1, y1, x2, y2]).at(time), bezier(y1, y2, low) * 4096.);
                assert!((f64::from(found) - wanted).abs() < 12., "{x1} {y1} {x2} {y2} bei {time}: {found} statt {wanted}");
            }
        }
        assert!((0..WHOLE).any(|time| Curve([200, 900, 300, 1300]).at(time) > WHOLE + 100), "schwingt nicht über");
    }
    fn picture(side: i32, color: impl Fn(i32, i32) -> Color) -> Surface {
        let mut image = Surface::new(side, side, 0).unwrap();
        (0..side).for_each(|y| image.row(y).iter_mut().zip(0..).for_each(|(pixel, x)| *pixel = color(x, y)));
        image
    }
    /// Der kurze Weg in eigener Größe rechnet dasselbe wie der lange, jede Deckung mit jeder Stärke.
    #[test]
    fn short_way_is_exact() {
        let image = picture(256, |x, y| (x as u32) << 24 | (y as u32) << 16 | ((x * 7 + y) as u32 & 255) << 8 | (y * 3) as u32 & 255);
        for alpha in [1, 77, 128, 254, 255] {
            let mut shown = picture(256, |_, _| 0x34a1f0);
            placed(&mut Canvas::new(&mut shown), &image, [0, 0, 65536, 65536], alpha, |color| color ^ 0x10);
            for (x, y) in (0..256).flat_map(|y| (0..256).map(move |x| (x, y))) {
                let color = image.read(y)[x as usize];
                // So rechnet der lange Weg, wenn jeder Anteil 256 ist.
                let sums = [color >> 24, (color >> 24) * (color >> 16 & 255), (color >> 24) * (color >> 8 & 255), (color >> 24) * (color & 255)].map(|sum| sum * 256 * 256);
                let own = sums[0] >> 8;
                let part = |sum: u32| (sum >> 8).checked_div(own).unwrap_or(0).min(255);
                let over = (part(sums[1]) << 16 | part(sums[2]) << 8 | part(sums[3])) ^ 0x10;
                let wanted = if own < 128 { 0x34a1f0 } else { mix(0x34a1f0, over, ((own + 128) >> 8).min(255) * alpha / 255) };
                assert_eq!(shown.read(y)[x as usize], wanted, "{x}, {y}");
            }
        }
    }
    #[test]
    fn places() {
        // In eigener Größe bleibt jeder Punkt genau gleich, auch verschoben.
        let image = picture(40, |x, y| 0xff00_0000 | (x * 6) as u32 | (y * 6) as u32 * 0x100 | 0x7f0000);
        let mut shown = picture(60, |_, _| 0x123456);
        placed(&mut Canvas::new(&mut shown), &image, [10 * 256, 5 * 256, 40 * 256, 40 * 256], 255, |color| color);
        for (x, y) in (0..60).flat_map(|y| (0..60).map(move |x| (x, y))) {
            let inside = Rect::sized(10, 5, 40, 40).contains(x, y);
            assert_eq!(shown.read(y)[x as usize], if inside { image.read(y - 5)[x as usize - 10] & 0xff_ffff } else { 0x123456 });
        }
        // Eine Fläche behält in jeder Größe ihre Farbe und ragt nicht hinaus, Durchsichtiges färbt nicht ab.
        let image = picture(50, |x, _| if x < 25 { 0xffff_ffff } else { 0x00ff_0000 });
        for size in [300, 777, 3000, 12800, 30011] {
            let mut shown = picture(200, |_, _| 0);
            placed(&mut Canvas::new(&mut shown), &image, [2570, 3333, size, size], 255, |color| color);
            for (x, y) in (0..200).flat_map(|y| (0..200).map(move |x| (x, y))) {
                let color = shown.read(y)[x as usize];
                assert!(color & 255 == color >> 16 && color & 255 == color >> 8 & 255, "{size}: {color:06x}");
                let far = (x + 1) * 256 + 256 < 2570 || x * 256 > 2570 + size / 2 + size / 50 + 256;
                assert!(!far || color == 0, "{size}: {x} {y}");
            }
            let middle = |at: i32, part: i32| ((at + size * part / 100) / 256) as usize;
            assert!(size < 2000 || shown.read(middle(3333, 50) as i32)[middle(2570, 20)] == 0xffffff, "{size}");
        }
    }
}
