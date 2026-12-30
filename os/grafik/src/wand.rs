// SPDX-License-Identifier: GPL-2.0-or-later
//! Zauberstab: teilt ein Bild in Flächen, die zusammengehören, etwa Himmel, Wasser oder einen Berg. Es zählen nur die Farben, was es ist,
//! weiß er nicht.
//!
//! Nachbarn werden der Reihe nach zusammengelegt, die ähnlichsten zuerst (nach Felzenszwalb und Huttenlocher). Je größer eine Fläche schon
//! ist, desto ähnlicher muss ihr das Nächste sein. So bleibt ein Verlauf ganz und eine Kante trotzdem stehen.
use crate::{trail::{MASK_BYTES, MASK_COLUMNS, MASK_ROWS}, Color};
use alloc::{vec, vec::Vec};

const CELLS: usize = MASK_COLUMNS * MASK_ROWS;
/// Größer heißt größere Flächen.
const LOOSE: u32 = 420;
/// So kleine Schritte sind nie eine Kante, sonst zerfiele ein sanfter Verlauf in Streifen.
const SMOOTH: u32 = 10;
/// Sehen zwei Flächen nebeneinander im Mittel so gleich aus, sind sie eine, etwa Wasser mit Wellen.
const ALIKE: u32 = 60;
/// Kleinere gehen in ihrem ähnlichsten Nachbarn auf.
const LEAST: u32 = 110;

/// Verkleinert ein Bild auf das Netz der Masken. `row` liefert eine ganze Zeile.
pub fn shrunk<'a>((width, height): (i32, i32), row: impl Fn(i32) -> &'a [Color]) -> Vec<Color> {
    let (wide, high) = (width.max(1) as usize, height.max(1) as usize);
    let mut all = Vec::with_capacity(CELLS);
    for y in 0..MASK_ROWS {
        let (top, low) = (y * high / MASK_ROWS, ((y + 1) * high).div_ceil(MASK_ROWS));
        let rows: Vec<&[Color]> = (top..low.max(top + 1)).map(|y| row(y as i32)).collect();
        for x in 0..MASK_COLUMNS {
            let (left, right) = (x * wide / MASK_COLUMNS, ((x + 1) * wide).div_ceil(MASK_COLUMNS));
            let (mut sum, mut count) = ([0u32; 3], 0);
            for pixel in rows.iter().flat_map(|row| &row[left..right.max(left + 1)]) {
                (sum[0], sum[1], sum[2], count) = (sum[0] + (pixel >> 16 & 255), sum[1] + (pixel >> 8 & 255), sum[2] + (pixel & 255), count + 1);
            }
            all.push(sum[0] / count << 16 | sum[1] / count << 8 | sum[2] / count);
        }
    }
    all
}
struct Groups {
    of: Vec<u32>,
    size: Vec<u32>,
    /// Der größte Unterschied, über den schon etwas dazukam
    far: Vec<u32>,
}
impl Groups {
    fn find(&mut self, at: u32) -> u32 {
        let mut root = at;
        while self.of[root as usize] != root {
            self.of[root as usize] = self.of[self.of[root as usize] as usize];
            root = self.of[root as usize];
        }
        root
    }
    fn join(&mut self, one: u32, two: u32, far: u32) {
        let (large, small) = if self.size[one as usize] >= self.size[two as usize] { (one, two) } else { (two, one) };
        self.of[small as usize] = large;
        self.size[large as usize] += self.size[small as usize];
        self.far[large as usize] = far.max(self.far[large as usize]).max(self.far[small as usize]);
    }
}
/// Für jedes Feld die Nummer seiner Fläche. `pixels` kommt aus `shrunk`.
pub fn regions(pixels: &[Color]) -> Vec<u16> {
    if pixels.len() != CELLS {
        return vec![0; CELLS];
    }
    // Einmal über die Nachbarn gemittelt, sonst zählt jedes Korn als Kante. Mal 16
    let soft: Vec<[i32; 3]> = (0..CELLS).map(|at| {
        let (x, y) = ((at % MASK_COLUMNS) as i32, (at / MASK_COLUMNS) as i32);
        let mut sum = [0; 3];
        for (dy, by) in [(-1, 1), (0, 2), (1, 1)] {
            for (dx, across) in [(-1, 1), (0, 2), (1, 1)] {
                let (x, y) = ((x + dx).clamp(0, MASK_COLUMNS as i32 - 1), (y + dy).clamp(0, MASK_ROWS as i32 - 1));
                let pixel = pixels[y as usize * MASK_COLUMNS + x as usize];
                [16, 8, 0].iter().zip(&mut sum).for_each(|(shift, sum)| *sum += (pixel >> shift & 255) as i32 * by * across);
            }
        }
        sum
    }).collect();
    // Unterschied mal 4. Grün sieht das Auge am besten, Blau am schlechtesten.
    let between = |one: [i32; 3], two: [i32; 3]| {
        let [red, green, blue] = core::array::from_fn(|i| i64::from(one[i] - two[i]));
        (((3 * red * red + 4 * green * green + 2 * blue * blue) / 3) as u64).isqrt() as u32 / 4
    };
    let far = |one: usize, two: usize| between(soft[one], soft[two]);
    let mut edges = Vec::with_capacity(4 * CELLS);
    for y in 0..MASK_ROWS {
        for x in 0..MASK_COLUMNS {
            let at = y * MASK_COLUMNS + x;
            let mut edge = |other: usize| edges.push((far(at, other), at as u32, other as u32));
            if x + 1 < MASK_COLUMNS {
                edge(at + 1);
            }
            if y + 1 < MASK_ROWS {
                edge(at + MASK_COLUMNS);
                if x + 1 < MASK_COLUMNS {
                    edge(at + MASK_COLUMNS + 1);
                }
                if x > 0 {
                    edge(at + MASK_COLUMNS - 1);
                }
            }
        }
    }
    edges.sort_unstable();
    let mut all = Groups { of: (0..CELLS as u32).collect(), size: vec![1; CELLS], far: vec![0; CELLS] };
    for &(far, one, two) in &edges {
        let (one, two) = (all.find(one), all.find(two));
        if one != two && [one, two].iter().all(|&group| far <= SMOOTH.max(all.far[group as usize] + LOOSE / all.size[group as usize])) {
            all.join(one, two, far);
        }
    }
    for &(far, one, two) in &edges {
        let (one, two) = (all.find(one), all.find(two));
        if one != two && all.size[one as usize].min(all.size[two as usize]) < LEAST {
            all.join(one, two, far);
        }
    }
    // Zuletzt zählt, wie eine Fläche im Ganzen aussieht.
    let mut sums = vec![[0i64; 3]; CELLS];
    for (at, soft) in soft.iter().enumerate() {
        let root = all.find(at as u32) as usize;
        (0..3).for_each(|i| sums[root][i] += i64::from(soft[i]));
    }
    for &(far, one, two) in &edges {
        let (one, two) = (all.find(one), all.find(two));
        let mean = |group: u32| sums[group as usize].map(|sum| (sum / i64::from(all.size[group as usize])) as i32);
        if one != two && between(mean(one), mean(two)) < ALIKE {
            let sum = core::array::from_fn(|i| sums[one as usize][i] + sums[two as usize][i]);
            all.join(one, two, far);
            sums[all.find(one) as usize] = sum;
        }
    }
    let (mut numbers, mut next) = (vec![u16::MAX; CELLS], 0);
    (0..CELLS as u32).map(|at| {
        let root = all.find(at) as usize;
        if numbers[root] == u16::MAX {
            (numbers[root], next) = (next, next + 1);
        }
        numbers[root]
    }).collect()
}
/// Die Maske einer Fläche, siehe `trail::Shape::Mask`
pub fn mask(regions: &[u16], number: u16) -> Vec<u8> {
    let mut mask = vec![0; MASK_BYTES];
    regions.iter().take(CELLS).enumerate().filter(|one| *one.1 == number).for_each(|(at, _)| mask[at / 8] |= 1 << (at % 8));
    mask
}
/// Nummer der Fläche an dieser Stelle eines Bildschirms
pub fn at(regions: &[u16], (x, y): (i32, i32), (width, height): (i32, i32)) -> Option<u16> {
    let to = |at: i32, whole: i32, count: usize| (at * count as i32 / whole.max(1)).clamp(0, count as i32 - 1) as usize;
    regions.get(to(y, height, MASK_ROWS) * MASK_COLUMNS + to(x, width, MASK_COLUMNS)).copied()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trail::is_in;

    /// Abendhimmel mit Verlauf, Meer mit Wellen und davor ein Pfosten
    fn beach() -> Vec<Color> {
        let (width, height) = (640, 360);
        let picture: Vec<Vec<Color>> = (0..height).map(|y| (0..width).map(|x| {
            let grain = (x * 7919 + y * 104_729) as u32 % 7;
            if (300..330).contains(&x) && y > 90 { 0x3a2627 + grain * 0x01_0101 }
            else if y < 170 { 0x3c_5c9c + ((y as u32 / 2) << 16) + ((y as u32 / 4) << 8) + grain * 0x01_0101 }
            else { 0x1f_6f86 + grain * 0x02_0202 + u32::from(y % 9 < 2) * 0x06_0a0a }
        }).collect()).collect();
        shrunk((width, height), |y| &picture[y as usize])
    }
    #[test]
    fn finds_what_belongs_together() {
        let regions = regions(&beach());
        let size = (640, 360);
        let of = |x: i32, y: i32| at(&regions, (x, y), size).unwrap();
        let (sky, sea, post) = (of(20, 20), of(20, 300), of(315, 250));
        assert!(sky != sea && sea != post && sky != post, "{sky} {sea} {post}");
        // Ein Verlauf ist eins, auch rechts vom Pfosten oben herum.
        assert_eq!([of(600, 20), of(100, 140), of(600, 140)], [sky; 3]);
        assert_eq!(of(315, 120), post);
        let count = regions.iter().max().unwrap() + 1;
        assert!(count < 12, "{count} Flächen");
        let mask = mask(&regions, post);
        assert!(is_in(&mask, 126, 100) && !is_in(&mask, 20, 10) && !is_in(&mask, 20, 130));
    }
    #[test]
    fn works_with_any_picture() {
        assert_eq!(regions(&vec![0x123456; CELLS]), vec![0; CELLS]);
        // Rauschen, ein winziges Bild und gar keins
        let mut seed = 7u32;
        let noise: Vec<Color> = (0..CELLS).map(|_| { seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223); seed >> 8 }).collect();
        assert!(*regions(&noise).iter().max().unwrap() < 400);
        assert_eq!(shrunk((3, 2), |_| &[1, 2, 3]).len(), CELLS);
        assert_eq!(regions(&[]).len(), CELLS);
        assert_eq!(at(&[], (0, 0), (10, 10)), None);
    }
}
