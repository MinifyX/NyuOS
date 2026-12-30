// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Berge hinter dem Wecker, zu der Tageszeit, zu der er klingelt. Die Bilder sind vorher gerechnet, dazwischen wird überblendet. Nur Sonne und
//! Mond stehen nicht im Bild, sonst sprängen sie von einem zum nächsten.
use crate::{HEIGHT, WIDTH};
use alloc::vec::Vec;
use grafik::{around, jpeg, mix, png::Picture, Color, Pixels, Surface, TURN};

macro_rules! pictures {
    ($(($time:literal, $file:literal)),*) => { &[$(($time, include_bytes!(concat!("../land/", $file, ".jpg")))),*] };
}
/// Tausendstel Stunden und das Bild dazu
const PICTURES: &[(i64, &[u8])] = pictures![(0, "00"), (2500, "01"), (4500, "02"), (5200, "03"), (5600, "04"), (6000, "05"), (6300, "06"), (6600, "07"), (6900, "08"),
    (7300, "09"), (7800, "10"), (8500, "11"), (9500, "12"), (11000, "13"), (13000, "14"), (15000, "15"), (16000, "16"), (16800, "17"), (17500, "18"), (18000, "19"),
    (18400, "20"), (18800, "21"), (19200, "22"), (19700, "23"), (20300, "24"), (21500, "25")];
/// Bis zu dieser Zeile reicht der Himmel, je Spalte zwei Bytes.
const RIDGE: &[u8] = include_bytes!("../land/kamm.bin");
const DAY: i64 = 24_000;
/// So viele Bilder bleiben ausgepackt. Beim Drehen an der Zeit kommt oft dasselbe wieder.
const KEPT: usize = 6;

#[derive(Default)]
pub struct Land {
    ready: Vec<(usize, Picture)>,
}
fn wave(part: i64) -> i64 {
    around(part * (TURN / 2) / 4096, 4096).0
}
/// Wo Sonne oder Mond im Entwurf stehen, in 1/16 Punkten. `part` von 4096 ist der Weg über den Himmel.
fn place(part: i64, side: i64, high: i64) -> (i64, i64) {
    // Dieselbe Kamera wie im gerechneten Bild
    let across = (123 + 1884 * part / 4096) * side / 1000;
    let up = wave(part) * high / 1000;
    (620 * 16 + across * 860 * 16 * 1205 / 1000 / 4096, 430 * 16 - (up * 1205 / 1000 - 366) * 860 * 16 / 4096)
}
impl Land {
    fn picture(&mut self, at: usize) -> Option<usize> {
        if let Some(found) = self.ready.iter().position(|one| one.0 == at) {
            return Some(found);
        }
        let picture = jpeg::read_up_to(PICTURES[at].1, 4096)?;
        if self.ready.len() >= KEPT {
            self.ready.remove(0);
        }
        self.ready.push((at, picture));
        Some(self.ready.len() - 1)
    }
    /// Füllt das ganze Bild mit dem Himmel um `hour` Tausendstel Stunden. `false`, wenn der Speicher nicht reicht.
    pub fn paint(&mut self, image: &mut Surface, hour: i64) -> bool {
        let hour = hour.rem_euclid(DAY);
        let at = PICTURES.iter().rposition(|one| one.0 <= hour).unwrap_or(0);
        let next = (at + 1) % PICTURES.len();
        let (from, to) = (PICTURES[at].0, if next == 0 { DAY } else { PICTURES[next].0 });
        let part = ((hour - from) * 256 / (to - from)) as u32;
        // Das zweite Auspacken kann das erste verdrängen, deshalb am Ende noch einmal nachsehen.
        if self.picture(at).is_none() || self.picture(next).is_none() {
            return false;
        }
        let (Some(first), Some(second)) = (self.picture(at), self.picture(next)) else { return false };
        let (first, second) = (&self.ready[first].1, &self.ready[second].1);
        let bounds = image.bounds();
        let (width, height) = (i64::from(bounds.right), i64::from(bounds.bottom));
        // Es füllt das Fenster, in 1/65536 Punkten des Bilds je echtem.
        let step = (i64::from(WIDTH) * 65536 / width).min(i64::from(HEIGHT) * 65536 / height);
        let (left, top) = ((i64::from(WIDTH) * 65536 - step * width) / 2, (i64::from(HEIGHT) * 65536 - step * height) / 2);
        let sun = Star::sun(hour);
        let moon = Star::moon(hour);
        for y in 0..height {
            let from = top + y * step + step / 2;
            let row = image.row(y as i32);
            let old = Row::new(first, from);
            let new = Row::new(second, from);
            for (x, pixel) in row.iter_mut().enumerate() {
                let at = left + x as i64 * step + step / 2;
                let mut color = if part == 0 { old.at(at) } else { mix(old.at(at), new.at(at), part) };
                let column = (at >> 16).clamp(0, i64::from(WIDTH) - 1) as usize * 2;
                let ridge = i64::from(u16::from_le_bytes([RIDGE[column], RIDGE[column + 1]]));
                // Hinter dem Kamm verschwinden sie, über zwei Punkte hinweg.
                let free = ((ridge << 16) - from + 65536).clamp(0, 131_072) / 512;
                if free > 0 {
                    for star in [&sun, &moon].into_iter().flatten() {
                        color = star.over(color, at >> 12, from >> 12, free);
                    }
                }
                // Links und rechts etwas dunkler, dort steht Schrift.
                let across = at / i64::from(WIDTH) * 100 >> 16;
                let shade = if across < 52 { 89 - (89 - 10) * across / 52 } else { 10 + (77 - 10) * (across - 52) / 48 };
                *pixel = mix(color, 0x070b24, shade.clamp(0, 255) as u32);
            }
        }
        true
    }
}
/// Eine Zeile des Bilds, dazwischen gemischt
struct Row<'a> {
    rows: [&'a [Color]; 2],
    part: u32,
}
impl<'a> Row<'a> {
    fn new(picture: &'a Picture, at: i64) -> Self {
        let at = (at - 32768).clamp(0, i64::from(picture.height - 1) << 16);
        let (y, wide) = ((at >> 16) as usize, picture.width as usize);
        let row = |y: usize| &picture.pixels[y.min(picture.height as usize - 1) * wide..][..wide];
        Row { rows: [row(y), row(y + 1)], part: (at >> 8 & 255) as u32 }
    }
    fn at(&self, at: i64) -> Color {
        let at = (at - 32768).clamp(0, (self.rows[0].len() as i64 - 1) << 16);
        let (x, part) = ((at >> 16) as usize, (at >> 8 & 255) as u32);
        let next = (x + 1).min(self.rows[0].len() - 1);
        let across = |row: &[Color]| if part == 0 { row[x] } else { mix(row[x], row[next], part) };
        if self.part == 0 { across(self.rows[0]) } else { mix(across(self.rows[0]), across(self.rows[1]), self.part) }
    }
}
struct Star {
    place: (i64, i64),
    /// In 1/16 Punkten
    radius: i64,
    color: Color,
    moon: bool,
    alpha: i64,
}
impl Star {
    fn sun(hour: i64) -> Option<Self> {
        let part = (hour - 6600) * 4096 / 12_400;
        (-200..=4296).contains(&part).then(|| Star { place: place(part, 800, 620), radius: 15 * 16, color: 0xfff6df, moon: false, alpha: 256 })
    }
    fn moon(hour: i64) -> Option<Self> {
        let part = (hour - 19_200).rem_euclid(DAY) * 4096 / 11_400;
        // In der Dämmerung kommt und geht er langsam.
        let alpha = part.min(4096 - part).clamp(0, 256);
        (alpha > 0).then(|| Star { place: place(part, 750, 400), radius: 31 * 16, color: 0xf0ecdc, moon: true, alpha })
    }
    fn over(&self, under: Color, x: i64, y: i64, free: i64) -> Color {
        let (dx, dy) = (x - self.place.0, y - self.place.1);
        let reach = self.radius * if self.moon { 5 } else { 9 };
        let square = dx * dx + dy * dy;
        if square > reach * reach {
            return under;
        }
        let gone = (square as u64).isqrt() as i64;
        let far = 256 - gone * 256 / reach;
        let glow = far * far * far >> 16;
        let glow = glow * if self.moon { 60 } else { 200 } >> 8;
        let mut color = mix(under, self.color, (glow * free * self.alpha >> 16) as u32);
        let inside = ((self.radius - gone) * 16 + 128).clamp(0, 256);
        if inside > 0 {
            let lit = if self.moon {
                // Eine Kugel, von rechts oben beschienen
                let up = ((self.radius * self.radius - square).max(0) as u64).isqrt() as i64;
                ((dx * 73 - dy * 25 + up * 61) * 256 / (self.radius * 100)).clamp(0, 256)
            } else { 256 };
            color = mix(color, self.color, (inside * lit * free * self.alpha >> 24) as u32);
        }
        color
    }
}
