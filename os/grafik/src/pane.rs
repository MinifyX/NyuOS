// SPDX-License-Identifier: GPL-2.0-or-later
//! Glas für Leiste, Dock und Menüs: Was dahinter liegt, scheint durch und bricht sich am Rand wie in einer Linse. Licht fällt von oben links darauf.
//!
//! Ein Punkt der Fläche ist immer dieselbe Mischung: ein Teil weichgezeichnetes Bild, ein Teil gebrochenes, dazu Tönung und Licht. Wie viel wovon,
//! hängt nur vom Abstand zum Rand und dessen Richtung ab. Deshalb wird es je Zeile und Spalte einmal gerechnet und nur an den Ecken je Punkt.
use crate::{glass::{average, blend, is_above}, logo::length, mix, theme::*, Canvas, Color, Pixels, Rect, Scale, Surface};
use alloc::{vec, vec::Vec};

/// Farben für das, was darauf liegt. Bei Paaren steht dahinter die Deckkraft bis 255.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Inks {
    pub ink: Color,
    pub second: Color,
    /// Für das, was kaum auffallen soll
    pub faint: Color,
    /// Schrift auf einer Fläche in `ink`
    pub on_ink: Color,
    pub dot: (Color, u32),
    pub plate: (Color, u32),
    pub hover: (Color, u32),
    pub line: (Color, u32),
    /// Feine Striche zwischen Abschnitten, Felder und ihr Rand
    pub hair: (Color, u32),
    pub field: (Color, u32),
    pub edge: (Color, u32),
}
impl Inks {
    /// Auf Milchglas und allem anderen Hellen
    pub const MILK: Inks = Inks { ink: INK, second: MUTED, faint: FAINT, on_ink: ON_ACCENT, dot: (FAINT, 255), plate: (SURFACE, 255), hover: (ELEVATED, 255), line: (BORDER, 255),
        hair: (HAIRLINE, 255), field: (SURFACE, 255), edge: (BORDER, 255) };
    const LIGHT: Inks = Inks { ink: 0x1b1a1f, second: 0x4b4a52, faint: 0x4b4a52, on_ink: 0xffffff, dot: (0x1b1a1f, 153), plate: (0xffffff, 166), hover: (0xffffff, 166), line: (0x1b1a1f, 46),
        hair: (0x1b1a1f, 38), field: (0xffffff, 115), edge: (0x1b1a1f, 51) };
    const DARK: Inks = Inks { ink: 0xffffff, second: 0xe4e3ea, faint: 0xe4e3ea, on_ink: 0x1b1a1f, dot: (0xffffff, 179), plate: (0xffffff, 46), hover: (0xffffff, 26), line: (0xffffff, 61),
        hair: (0xffffff, 38), field: (0xffffff, 31), edge: (0xffffff, 64) };
    /// Auf hellem oder dunklem Glas
    pub const fn glass(light: bool) -> Self {
        if light { Self::LIGHT } else { Self::DARK }
    }
}

/// Helligkeit eines Farbteils in Zehntausendsteln, wie WCAG sie rechnet, bei 0, 8, 16 … 256
const LINEAR: [u32; 33] = [0, 24, 52, 91, 144, 212, 296, 395, 513, 648, 802, 976, 1170, 1384, 1620, 1878, 2159, 2462, 2789, 3140, 3515, 3916, 4342, 4793, 5271, 5776, 6308,
    6867, 7454, 8070, 8714, 9387, 10089];
const BRIGHT: [u32; 256] = {
    let mut all = [0; 256];
    let mut value = 0;
    while value < 256 {
        let at = value / 8;
        all[value] = LINEAR[at] + (LINEAR[at + 1] - LINEAR[at]) * (value as u32 % 8) / 8;
        value += 1;
    }
    all
};
/// Und zurück: das Grau, das so hell ist, je Tausendstel und aufgerundet
const GRAY: [u8; 1002] = {
    let mut all = [255; 1002];
    let (mut at, mut value) = (0, 0);
    while at < 1002 {
        while value < 255 && BRIGHT[value] < at as u32 * 10 {
            value += 1;
        }
        all[at] = value as u8;
        at += 1;
    }
    all
};
const fn bright(color: Color) -> u32 {
    (BRIGHT[(color >> 16 & 255) as usize] * 2126 + BRIGHT[(color >> 8 & 255) as usize] * 7152 + BRIGHT[(color & 255) as usize] * 722) / 10000
}
/// Schrift auf dunklem Glas braucht einen Grund, der höchstens so hell ist wie dieses Grau, auf hellem mindestens dieses. Dann hat auch die zweite
/// Farbe auf einem hervorgehobenen Feld mehr als 4,5 zu 1.
const MOST: u32 = 79;
const LEAST: u32 = 188;
/// Tönt so weit nach, dass Schrift darauf zu lesen ist. `strength` bis 256 blendet das ein. Es gibt keine Stufen: Je weiter etwas über der
/// Grenze liegt, desto mehr kommt dazu.
fn legible(color: Color, tint: Color, light: bool, strength: u32) -> Color {
    let need = if light {
        // Die Summe der Teile ist nie heller als die echte Helligkeit.
        let gray = ((color >> 16 & 255) * 54 + (color >> 8 & 255) * 183 + (color & 255) * 19) >> 8;
        if gray >= LEAST {
            return color;
        }
        ((LEAST - gray) * 255).div_ceil(255 - gray)
    } else {
        // Als Grau gemessen ist eine Mischung nie heller als ihre Teile zusammen.
        let gray = |color: Color| u32::from(GRAY[bright(color).div_ceil(10) as usize]);
        let own = gray(color);
        if own <= MOST {
            return color;
        }
        ((own - MOST) * 255).div_ceil(own - gray(tint))
    };
    mix(color, tint, if strength >= 256 { need } else { need * strength / 256 })
}

/// Woraus eine Fläche besteht
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Glass {
    Bar,
    Dock,
    /// Innen matt, damit alles gut zu lesen bleibt. Nur der Rand ist klar.
    Menu,
}
impl Glass {
    /// Farbe und Stärke der Tönung, bis 4096
    fn tint(self, light: bool) -> (Color, i64) {
        match (self, light) {
            (Glass::Dock, true) => (0xffffff, 655),
            (Glass::Bar, true) => (0xffffff, 1229),
            (Glass::Menu, true) => (0xffffff, 2540),
            (Glass::Menu, false) => (0x181622, 2253),
            _ => (0x1c1a28, 1229),
        }
    }
    /// So weit vom Rand reicht die Brechung, in Punkten.
    fn depth(self) -> i32 {
        if self == Glass::Menu { 26 } else { 22 }
    }
    /// Seite eines Feldes, in das die Farben gemittelt werden, bei 100 %, und wie oft wie viele Nachbarn auf jeder Seite dazukommen
    fn blur(self) -> (i32, usize, usize) {
        if self == Glass::Menu { (6, 3, 2) } else { (2, 2, 1) }
    }
}
/// So weit greift der Rand nach innen, in Punkten. Rot etwas weniger und Blau etwas mehr, daher der Farbsaum.
const BEND: i64 = 34;
const SPREAD: [i64; 3] = [230, 256, 282];

/// e hoch -`x`, beides in 65536steln
fn fall(x: i64) -> i64 {
    // 8, 4, 2, 1, 1/2 …
    const PARTS: [i64; 12] = [22, 1200, 8869, 24109, 39750, 51039, 57835, 61565, 63520, 64520, 65026, 65280];
    if x >= 16 << 16 {
        return 0;
    }
    // Der kleine Rest ist fast gerade.
    PARTS.iter().enumerate().filter(|(i, _)| x >> (19 - i) & 1 != 0).fold((1 << 16) - (x & 255), |all, (_, part)| all * part >> 16)
}
/// Zwischenwert einer Kurve mit 17 Stützstellen, bis 4096
fn curve(points: &[i64; 17], at: i64) -> i64 {
    let (i, rest) = ((at / 256).clamp(0, 15) as usize, at - (at / 256).clamp(0, 15) * 256);
    points[i] + (points[i + 1] - points[i]) * rest / 256
}
const POWER_11: [i64; 17] = [0, 194, 416, 650, 891, 1139, 1392, 1650, 1911, 2175, 2442, 2712, 2985, 3260, 3536, 3815, 4096];
const POWER_16: [i64; 17] = [0, 49, 147, 281, 446, 637, 853, 1091, 1351, 1631, 1931, 2249, 2585, 2938, 3308, 3694, 4096];

/// Was in einem Abstand vom Rand gilt. Alles bis 4096, `bend` in 1/256 echten Punkten
struct Step {
    bend: i64,
    edge: i64,
    glow: i64,
    line: i64,
    rim: i64,
}
/// So fein sind die Abstände gestuft, je Punkt.
const FINE: i64 = 16;
fn steps(kind: Glass, scale: Scale) -> Vec<Step> {
    let depth = i64::from(kind.depth());
    (0..depth * FINE).map(|at| {
        let away = (at << 16) / FINE;
        let part = 4096 - at * 4096 / (depth * FINE);
        let bell = |middle: i64, wide: i64| {
            let far = (away * 100 - (middle << 16)) / wide;
            fall(far * far >> 16) >> 4
        };
        Step {
            bend: (4096 - ((4096 * 4096 - part * part) as u64).isqrt() as i64) * BEND * 256 * i64::from(scale.percent()) / 100 / 4096,
            edge: if kind == Glass::Menu { curve(&POWER_11, part) } else {
                let part = (part * 3 / 2).min(4096);
                part * part / 4096 * (3 * 4096 - 2 * part) / 4096
            },
            glow: fall(away / 5) >> 4,
            line: bell(320, 220),
            rim: bell(70, 62),
        }
    }).collect()
}
/// Mischung für einen Punkt, die Teile in 65536steln. `bent` zählt nicht mit, wenn es 0 ist.
#[derive(Clone, Copy)]
struct Blend {
    /// So weit innen wird gelesen, je Farbe in 1/256 Punkten
    from: [i32; 3],
    soft: i64,
    bent: i64,
    add: [i64; 3],
}
impl Blend {
    fn lay(&self, soft: Color, bent: [u32; 3]) -> Color {
        let part = |i: usize| ((i64::from(soft >> (16 - 8 * i) & 255) * self.soft + i64::from(bent[i]) * self.bent + self.add[i] + 32768) >> 16).clamp(0, 255) as u32;
        part(0) << 16 | part(1) << 8 | part(2)
    }
}

/// Alle drei Farben mit Platz dazwischen, Grün steht oben. So lassen sie sich mit einem Mal um bis zu 256 vervielfachen, `gather` teilt wieder
/// durch 256 und fügt sie zusammen.
fn spread(color: Color) -> u64 {
    u64::from(color & 0xff_00ff) | u64::from(color & 0xff00) << 24
}
fn gather(sum: u64) -> Color {
    (sum >> 8) as u32 & 0xff_00ff | (sum >> 32) as u32 & 0xff00
}

/// Teile eines Bilds in Feldern gemittelt und dann weichgezeichnet
struct Cells {
    side: i32,
    times: usize,
    reach: usize,
    width: usize,
    height: usize,
    raw: Vec<Color>,
    soft: Vec<Color>,
}
impl Cells {
    /// Ein geänderter Teil des Bilds. Gerechnet wird nur, was er erreicht, das Ergebnis ist dasselbe wie im Ganzen.
    fn renew(&mut self, sharp: &Surface, part: &Rect) {
        let (side, width) = (self.side, self.width);
        let own = Rect::new(part.left / side, part.top / side, (part.right + side - 1) / side, (part.bottom + side - 1) / side);
        // Alle drei Farben passen zusammen in eine Zahl, mit je 21 Bit reicht das für jede Feldgröße.
        const LANE: u32 = 21;
        let parts = |color: Color| u64::from(color & 255) | u64::from(color >> 8 & 255) << LANE | u64::from(color >> 16 & 255) << (2 * LANE);
        let mut sums = vec![0u64; own.width() as usize];
        for y in own.top..own.bottom {
            sums.fill(0);
            let rows = y * side..((y + 1) * side).min(sharp.bounds().bottom);
            let high = rows.len() as u32;
            for row in rows.map(|y| &sharp.read(y)[(own.left * side) as usize..]) {
                for (sum, cell) in sums.iter_mut().zip(row.chunks(side as usize)) {
                    *sum += cell.iter().map(|&color| parts(color)).sum::<u64>();
                }
            }
            for (x, (cell, &sum)) in (own.left..).zip(self.raw[y as usize * width + own.left as usize..].iter_mut().zip(&sums)) {
                // Das letzte Feld einer Zeile ist vielleicht schmaler.
                let count = side.min(sharp.bounds().right - x * side) as u32 * high;
                let part = |lane: u32| ((sum >> (lane * LANE)) as u32 % (1 << LANE) + count / 2) / count;
                *cell = part(2) << 16 | part(1) << 8 | part(0);
            }
        }
        let (all, far) = (Rect::new(0, 0, width as i32, self.height as i32), (self.times * self.reach) as i32);
        // Was weiter weg liegt als `far`, spürt nichts davon. Dafür zählt noch einmal so viel mit.
        let changed = own.grown(far).meet(&all);
        let used = changed.grown(far).meet(&all);
        let (wide, high) = (used.width() as usize, used.height() as usize);
        let mut work = Vec::with_capacity(wide * high);
        for y in used.top..used.bottom {
            work.extend_from_slice(&self.raw[y as usize * width + used.left as usize..][..wide]);
        }
        let mut line = vec![0; wide.max(high)];
        for _ in 0..self.times {
            (0..high).for_each(|y| average(&mut work, y * wide, 1, &mut line[..wide], self.reach));
            (0..wide).for_each(|x| average(&mut work, x, wide, &mut line[..high], self.reach));
        }
        for y in changed.top..changed.bottom {
            let from = &work[(y - used.top) as usize * wide + (changed.left - used.left) as usize..];
            for (to, &color) in self.soft[y as usize * width..][changed.left as usize..changed.right as usize].iter_mut().zip(from) {
                // Kräftigere Farben, sonst wirkt es grau.
                let parts = [color >> 16 & 255, color >> 8 & 255, color & 255].map(|part| part as i32);
                let gray = parts.iter().sum::<i32>();
                *to = parts.into_iter().fold(0, |all, part| all << 8 | ((435 * part - 45 * gray + 150) / 300).clamp(0, 255) as u32);
            }
        }
    }
    /// Zwischen welchen Feldern ein Punkt liegt, und zu welchem Teil von 256 im zweiten
    fn place(&self, at: i32, most: usize) -> (usize, usize, u32) {
        let at = (2 * at + 1 - self.side).max(0);
        let cell = (at / (2 * self.side)) as usize;
        (cell.min(most - 1), (cell + 1).min(most - 1), (at % (2 * self.side) * 128 / self.side) as u32)
    }
    /// Farben einer Zeile, dazwischen gemischt. `places` sind die Spalten aus `place`, `line` ist nur Platz zum Rechnen.
    fn row(&self, y: i32, places: &[(usize, usize, u32)], line: &mut Vec<u64>, row: &mut [Color]) {
        let ((top, bottom, down), whole) = (self.place(y, self.height), |y: usize| &self.soft[y * self.width..][..self.width]);
        line.clear();
        line.extend(whole(top).iter().zip(whole(bottom)).map(|(&a, &b)| spread(blend(a, b, down))));
        for (pixel, &(left, right, across)) in row.iter_mut().zip(places) {
            *pixel = gather(line[left] * u64::from(256 - across) + line[right] * u64::from(across));
        }
    }
}

/// Was hinter einer oder mehreren Flächen liegt. Es behält sein Bild und rechnet nur neu, was sich darin ändert.
pub struct Backdrop {
    area: Rect,
    scale: Scale,
    kind: Glass,
    /// Unverändert, und ein wenig geglättet für den Rand
    sharp: Surface,
    base: Surface,
    cells: Cells,
    steps: Vec<Step>,
}
impl Backdrop {
    /// `area` in echten Punkten, anfangs ist es schwarz. `None`, wenn der Speicher nicht reicht.
    pub fn new(area: Rect, scale: Scale, kind: Glass) -> Option<Self> {
        let (width, height, (side, times, reach)) = (area.width(), area.height(), kind.blur());
        if area.is_empty() {
            return None;
        }
        let side = (side * scale.percent() + 50) / 100;
        let (wide, high) = ((width + side - 1) / side, (height + side - 1) / side);
        let room = || {
            let mut cells = Vec::new();
            cells.try_reserve_exact((wide * high) as usize).ok()?;
            cells.resize((wide * high) as usize, 0);
            Some(cells)
        };
        let cells = Cells { side, times, reach, width: wide as usize, height: high as usize, raw: room()?, soft: room()? };
        Some(Backdrop { area, scale, kind, sharp: Surface::new(width, height, 0)?, base: Surface::new(width, height, 0)?, cells, steps: steps(kind, scale) })
    }
    /// So weit reicht etwas, das sich ändert, im Glas höchstens, in Punkten.
    pub fn reach(&self) -> i32 {
        let soft = (self.cells.times * self.cells.reach) as i32 + 2;
        (soft * self.cells.side * 100 / self.scale.percent() + 1).max((BEND * SPREAD[2] / 256) as i32 + 5)
    }
    pub fn area(&self) -> Rect {
        self.area
    }
    /// Übernimmt einen Teil aus dem Bild des ganzen Bildschirms. Liefert, was daran anders war als vorher.
    pub fn take(&mut self, image: &Surface, part: &Rect) -> Rect {
        let (part, mut changed) = (part.meet(&self.area).meet(&image.bounds()), Rect::default());
        if part.is_empty() {
            return changed;
        }
        let (left, wide) = ((part.left - self.area.left) as usize, part.width() as usize);
        for y in part.top..part.bottom {
            let (new, old) = (image.span(y, part.left, part.right), &mut self.sharp.row(y - self.area.top)[left..left + wide]);
            if new != old {
                let differs = |(new, old): (&Color, &Color)| new != old;
                let first = new.iter().zip(&*old).position(differs).unwrap_or(0) as i32;
                let last = new.iter().zip(&*old).rposition(differs).unwrap_or(0) as i32;
                changed = changed.join(&Rect::new(part.left + first, y, part.left + last + 1, y + 1));
                old.copy_from_slice(new);
            }
        }
        changed
    }
    /// Rechnet neu, was `changed` aus `take` erreicht.
    pub fn renew(&mut self, changed: &Rect) {
        let changed = changed.meet(&self.area).moved(-self.area.left, -self.area.top);
        if changed.is_empty() {
            return;
        }
        self.cells.renew(&self.sharp, &changed);
        // Glocke aus drei oder fünf Punkten, je Richtung zusammen 16
        let shares: &[u64] = if self.scale.percent() < 150 { &[4, 8, 4] } else { &[1, 4, 6, 4, 1] };
        let (all, wide) = (self.sharp.bounds(), shares.len() as i32 / 2);
        let part = changed.grown(wide).meet(&all);
        let mut sums = vec![0u64; (part.width() + 2 * wide) as usize];
        // Am Rand zählt der letzte Punkt mehrmals.
        let (first, last) = ((wide - part.left).max(0) as usize, sums.len() - 1 - (part.right + wide - all.right).max(0) as usize);
        let from = (part.left - wide).max(0) as usize;
        for y in part.top..part.bottom {
            sums.fill(0);
            for (&share, y) in shares.iter().zip(y - wide..) {
                let row = &self.sharp.read(y.clamp(0, all.bottom - 1))[from..];
                sums[first..=last].iter_mut().zip(row).for_each(|(sum, &color)| *sum += spread(color) * share);
            }
            let (low, high) = (sums[first], sums[last]);
            sums[..first].fill(low);
            sums[last..].fill(high);
            for (pixel, sums) in self.base.row(y)[part.left as usize..part.right as usize].iter_mut().zip(sums.windows(shares.len())) {
                let sum = shares.iter().zip(sums).fold(0x80_0080_0080, |all, (share, sum)| all + sum * share);
                *pixel = gather(sum);
            }
        }
    }
    /// Alles auf einmal, `row` füllt eine Zeile ab der genannten Spalte.
    pub fn fill(&mut self, mut row: impl FnMut(i32, i32, &mut [Color])) {
        (self.area.top..self.area.bottom).for_each(|y| row(y, self.area.left, self.sharp.row(y - self.area.top)));
        let all = self.area;
        self.renew(&all);
    }
    /// Ist es hinter dieser Fläche eher hell? Nahe an der Grenze bleibt es, wie es war, sonst flackerte es beim Ziehen eines Fensters.
    pub fn is_light(&self, pane: &Rect, before: Option<bool>) -> bool {
        let limit = match before {
            Some(true) => 125,
            Some(false) => 155,
            None => 140,
        };
        is_above(&self.sharp, &pane.meet(&self.area).moved(-self.area.left, -self.area.top), limit)
    }
    /// `shine`: wie weit der Rand zum Licht zeigt, von -256 bis 256
    fn blend(&self, away: i64, shine: i64, light: bool) -> Blend {
        let (tint, amount) = self.kind.tint(light);
        let tint = [16, 8, 0].map(|shift| i64::from(tint >> shift & 255));
        let at = away.max(0) * 100 * FINE / (i64::from(self.scale.percent()) * 256);
        let Some(step) = self.steps.get(at as usize) else {
            return Blend { from: [0; 3], soft: (4096 - amount) * 16, bent: 0, add: tint.map(|tint| tint * amount * 16) };
        };
        let amount = if self.kind == Glass::Menu { amount * (4096 - step.edge * 3 / 4) / 4096 } else { amount };
        let rim = step.rim * (1147 + 2949 * curve(&POWER_16, shine.abs() * 16) / 4096) / 4096 * 3768 / 4096;
        let clear = (4096 - amount) * (4096 - rim) / 4096;
        // Ein Bogen Licht innen am Rand, gegenüber schwächer, und auf hellem Glas eine feine dunkle Linie
        let lit = 255 * step.glow * if shine > 0 { shine * 41 } else { -shine * 18 } / 4096 - if light { 255 * step.line * 4 / 5 } else { 0 };
        Blend {
            from: SPREAD.map(|part| (step.bend * part / 256) as i32),
            soft: clear * (4096 - step.edge) / 256,
            bent: clear * step.edge / 256,
            add: tint.map(|tint| (tint * amount * 16 + lit) * (4096 - rim) / 4096 + 255 * rim * 16),
        }
    }
    /// Eine der Farben an einer Stelle in 1/256 Punkten, zwischen den Nachbarn gemischt
    fn at(&self, (x, y): (i32, i32), i: usize) -> u32 {
        let most = self.base.bounds();
        let (x, y) = (x.clamp(0, (most.right - 1) * 256), y.clamp(0, (most.bottom - 1) * 256));
        let line = |y: i32| {
            let (row, at) = (self.base.read(y.min(most.bottom - 1)), (x / 256) as usize);
            let part = |at: usize| row[at.min(row.len() - 1)] >> (16 - 8 * i) & 255;
            part(at) * (256 - x % 256) as u32 + part(at + 1) * (x % 256) as u32
        };
        (line(y / 256) * (256 - y % 256) as u32 + line(y / 256 + 1) * (y % 256) as u32 + 32768) >> 16
    }
    /// Zeichnet die Fläche, alles in echten Punkten. Um jedes Feld aus `words` ist Schrift zu lesen, so weit weg hört das auf,
    /// und so rund sind die Ecken des Feldes.
    pub fn draw(&self, canvas: &mut Canvas, pane: &Rect, radius: i32, light: bool, words: &[(Rect, i32, i32)]) {
        let (percent, tint, size) = (self.scale.percent(), self.kind.tint(light).0, self.base.bounds());
        let deep = self.kind.depth() * percent / 100 + 1;
        // Links, rechts, oben, unten
        let sides = [128, -128, 222, -222].map(|shine| (0..deep).map(|at| self.blend(i64::from(at) * 256 + 128, shine, light)).collect::<Vec<_>>());
        let inner = self.blend(i64::MAX >> 32, 0, light);
        // Ganz am Rand bleibt das Glas klar.
        let calm = |at: i32| ((at * 200 + 100) * 256 / percent - 640).clamp(0, 1152) * 2 / 9;
        // Innen hängt jede Farbe nur von sich ab.
        let plain = [16, 8, 0].map(|shift| core::array::from_fn::<u32, 256, _>(|part| inner.lay((part as u32) << shift, [0; 3]) & 255 << shift));
        let (mut line, mut soft) = (Vec::new(), Vec::new());
        let mut canvas = canvas.real();
        let shown = pane.meet(&self.area).meet(&canvas.visible());
        let places: Vec<_> = (shown.left..shown.right).map(|x| self.cells.place(x - self.area.left, self.cells.width)).collect();
        canvas.rows(&shown, |y, first, row| {
            let wide = row.len() as i32;
            soft.resize(row.len(), 0);
            self.cells.row(y - self.area.top, &places[(first - shown.left) as usize..], &mut line, &mut soft);
            let (own_y, upper) = (y - self.area.top, y - pane.top < pane.bottom - 1 - y);
            let along = if upper { y - pane.top } else { pane.bottom - 1 - y };
            let level = *sides[if upper { 2 } else { 3 }].get(along as usize).unwrap_or(&inner);
            // Bis hierhin ist die Seite näher als der obere oder untere Rand.
            let side = if along < radius { radius } else { along.min(deep) };
            let split = |x: i32| (x - first).clamp(0, wide) as usize;
            let (begin, end) = (split(pane.left + side), split(pane.right - side).max(split(pane.left + side)));
            if level.bent == 0 {
                let color = |soft: Color| plain[0][(soft >> 16 & 255) as usize] | plain[1][(soft >> 8 & 255) as usize] | plain[2][(soft & 255) as usize];
                row[begin..end].iter_mut().zip(&soft[begin..]).for_each(|(pixel, &soft)| *pixel = color(soft));
            } else {
                let lines = level.from.map(|from| {
                    let at = (own_y * 256 + if upper { from } else { -from }).clamp(0, (size.bottom - 1) * 256);
                    let read = |y: i32| &self.base.read(y.min(size.bottom - 1))[(first - self.area.left) as usize..];
                    (read(at / 256), read(at / 256 + 1), (at % 256) as u32)
                });
                for x in begin..end {
                    let part = |i: usize| {
                        let ((one, two, share), shift) = (lines[i], 16 - 8 * i);
                        ((one[x] >> shift & 255) * (256 - share) + (two[x] >> shift & 255) * share + 128) >> 8
                    };
                    row[x] = level.lay(soft[x], [part(0), part(1), part(2)]);
                }
            }
            for x in (0..begin).chain(end..row.len()) {
                let at = first + x as i32;
                let from_left = at - pane.left < pane.right - 1 - at;
                let across = if from_left { at - pane.left } else { pane.right - 1 - at };
                let place = ((at - self.area.left) * 256, own_y * 256);
                let bent = |blend: &Blend, (dx, dy): (i32, i32)| {
                    let part = |i: usize| self.at((place.0 + blend.from[i] * dx / 256, place.1 + blend.from[i] * dy / 256), i);
                    if blend.bent == 0 { [0; 3] } else { [part(0), part(1), part(2)] }
                };
                let toward = (if from_left { 256 } else { -256 }, if upper { 256 } else { -256 });
                if across < radius && along < radius {
                    let (dx, dy) = (i64::from(radius - across) * 256 - 128, i64::from(radius - along) * 256 - 128);
                    let far = length(dx, dy).max(1);
                    let away = i64::from(radius) * 256 - far;
                    let (dx, dy) = (dx * toward.0 / far, dy * toward.1 / far);
                    let blend = self.blend(away, (dx * 128 + dy * 222) / 256, light);
                    let color = blend.lay(soft[x], bent(&blend, (dx as i32, dy as i32)));
                    row[x] = mix(row[x], color, (128 + away).clamp(0, 255) as u32);
                } else {
                    let blend = sides[usize::from(!from_left)].get(across as usize).unwrap_or(&inner);
                    row[x] = blend.lay(soft[x], bent(blend, (toward.0 as i32, 0)));
                }
            }
            let quiet = calm(along);
            for (words, fall, round) in words {
                let down = (words.top - y).max(y - words.bottom + 1).max(0);
                if down >= *fall || quiet == 0 {
                    continue;
                }
                // In der Mitte gilt es ganz.
                let edge = if down == 0 && quiet == 256 { 5 * percent / 100 + 1 } else { i32::MAX / 4 };
                let far_end = split(words.right + fall);
                // So weit ist diese Zeile von der Mitte des Bogens weg. Daneben gehören die runden Ecken nicht zum Inneren.
                let bow = (words.top + round - y).max(y + 1 - words.bottom + round).max(0);
                let corner = if bow > 0 { *round } else { 0 };
                let edge = if along < radius { edge.max(radius) } else { edge };
                let inside = split((words.left + corner).max(pane.left + edge));
                let inside = inside..split((words.right - corner).min(pane.right - edge)).max(inside);
                row[inside.clone()].iter_mut().for_each(|pixel| *pixel = legible(*pixel, tint, light, 256));
                for x in (split(words.left - fall)..inside.start.min(far_end)).chain(inside.end..far_end) {
                    let at = first + x as i32;
                    let far = (words.left - at).max(at - words.right + 1).max(down);
                    let aside = (words.left + corner - at).max(at + 1 - words.right + corner);
                    let far = if corner > 0 && aside > 0 {
                        (length(i64::from(aside) * 256 - 128, i64::from(bow) * 256 - 128) + 255) as i32 / 256 - round
                    } else {
                        far
                    };
                    // An einer runden Ecke reicht das Rechteck weiter als der Übergang.
                    let part = if far <= 0 { 256 } else { (fall - far).max(0) * 256 / fall };
                    let across = (at - pane.left).min(pane.right - 1 - at).max(0);
                    // An den runden Ecken liegt der Rand weiter innen.
                    let across = if across < radius && along < radius {
                        let (dx, dy) = (i64::from(radius - across) * 256 - 128, i64::from(radius - along) * 256 - 128);
                        radius - (length(dx, dy) + 255) as i32 / 256
                    } else {
                        across
                    };
                    let strength = part * part / 256 * (768 - 2 * part) / 256 * quiet.min(calm(across)) / 256;
                    if strength > 0 {
                        row[x] = legible(row[x], tint, light, strength as u32);
                    }
                }
            }
        });
    }
}

/// So weit reicht der Schatten einer Fläche aus Glas, in Punkten.
const SHADOW: i32 = 28;
/// Weich und nach unten versetzt, dazu eine feine dunkle Kante. `pane` und `radius` in echten Punkten, `strength` bis 255
pub fn shadow(canvas: &mut Canvas, pane: &Rect, radius: i32, scale: Scale, strength: u32) {
    let percent = i64::from(scale.percent());
    // Je Achtelpunkt: weich nach dem Abstand zum versetzten Schatten, die Kante und wie weit außen er ausläuft, nach dem zur Fläche
    let table: Vec<[i64; 3]> = (0..=i64::from(SHADOW) * 8).map(|at| {
        let rest = ((i64::from(SHADOW) * 8 - at) * 4096 / (16 * 8)).min(4096);
        [fall((at << 13) / 13) * 66, fall((at << 13) * 5 / 8) * 31, rest * rest / 4096 * (3 * 4096 - 2 * rest) / 4096]
    }).collect();
    let step = |away: i64| ((away.max(0) * 800 / (percent * 256)) as usize).min(table.len() - 1);
    let amount = |away: i64, cast: i64| {
        let soft = table[step(cast)][0] * table[step(away)][2] / 4096;
        ((soft + table[step(away)][1] * table[step(away)][2] / 4096) * i64::from(strength) / 255 >> 16) as u32
    };
    let drop = scale.size(8);
    // Abstand von einem Rechteck mit runden Ecken in einer Richtung, in 1/256 Punkten ab der Mitte der Rundung
    let beside = |at: i32, low: i32, high: i32| i64::from((low + radius - at).max(at + 1 - high + radius)) * 256 - 128;
    let away = |x: i64, y: i64| if x > 0 && y > 0 { length(x, y) } else { x.max(y) } - i64::from(radius) * 256;
    let at = |x: i32, y: i32| {
        let (across, own) = (beside(x, pane.left, pane.right), away(beside(x, pane.left, pane.right), beside(y, pane.top, pane.bottom)));
        // Darunter sieht ihn niemand.
        if own < -256 { 0 } else { amount(own, away(across, beside(y, pane.top + drop, pane.bottom + drop))) }
    };
    let area = pane.grown(scale.to(SHADOW));
    let mut real = canvas.real();
    let shown = area.meet(&real.visible());
    if shown.is_empty() {
        return;
    }
    // Neben den geraden Seiten ist er in jeder Zeile gleich, über und unter der Fläche in jeder Spalte.
    let middle = (pane.top + drop + radius + pane.bottom - radius) / 2;
    let same = pane.top + drop + radius..pane.bottom - radius;
    let beside: Vec<u32> = if same.is_empty() { Vec::new() } else { (shown.left..shown.right).map(|x| at(x, middle)).collect() };
    let inner = pane.left + radius..pane.right - radius;
    real.rows(&shown, |y, first, row| {
        let wide = row.len() as i32;
        let split = |x: i32| (x - first).clamp(0, wide) as usize;
        let (begin, end) = if inner.is_empty() { (0, 0) } else { (split(inner.start), split(inner.end)) };
        let straight = if inner.is_empty() { 0 } else { at((inner.start + inner.end) / 2, y) };
        if straight > 0 {
            row[begin..end].iter_mut().for_each(|pixel| *pixel = mix(*pixel, 0, straight));
        }
        for x in (0..begin).chain(end..row.len()) {
            let amount = if same.contains(&y) { beside[x] } else { at(first + x as i32, y) };
            row[x] = mix(row[x], 0, amount);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::boxed::Box;

    const KINDS: [Glass; 3] = [Glass::Bar, Glass::Dock, Glass::Menu];
    fn exact(color: Color) -> f64 {
        [(16, 0.2126), (8, 0.7152), (0, 0.0722)].map(|(shift, weight)| {
            let part = f64::from(color >> shift & 255) / 255.0;
            weight * if part <= 0.04045 { part / 12.92 } else { ((part + 0.055) / 1.055f64).powf(2.4) }
        }).iter().sum::<f64>() + 0.05
    }
    fn contrast(one: Color, two: Color) -> f64 {
        exact(one).max(exact(two)) / exact(one).min(exact(two))
    }
    fn next(seed: &mut u32) -> u32 {
        *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        *seed >> 8
    }
    fn image(width: i32, height: i32, color: impl Fn(i32, i32) -> Color) -> Surface {
        let mut image = Surface::new(width, height, 0).unwrap();
        (0..height).for_each(|y| image.row(y).iter_mut().zip(0..).for_each(|(pixel, x)| *pixel = color(x, y)));
        image
    }
    fn same(one: &Surface, two: &Surface) -> bool {
        (0..one.bounds().bottom).all(|y| one.read(y) == two.read(y))
    }
    #[test]
    fn curves_are_right() {
        for x in 0..4000 {
            let x = f64::from(x) / 200.0;
            assert!((fall((x * 65536.0) as i64) as f64 / 65536.0 - (-x).exp()).abs() < 0.001, "{x}");
        }
        for at in 0..=4096 {
            let x = at as f64 / 4096.0;
            assert!((curve(&POWER_11, at) as f64 / 4096.0 - x.powf(1.1)).abs() < 0.004 && (curve(&POWER_16, at) as f64 / 4096.0 - x.powf(1.6)).abs() < 0.004);
        }
        let mut seed = 1;
        for _ in 0..200_000 {
            let color = next(&mut seed);
            assert!((f64::from(bright(color)) / 10000.0 + 0.05 - exact(color)).abs() < 0.002, "{color:06x}");
        }
    }
    /// Jeder Punkt der Fläche gegen die Formel aus dem Entwurf
    #[test]
    fn follows_the_draft() {
        for (kind, light, away, shine) in KINDS.into_iter().flat_map(|kind| [false, true].map(|light| (kind, light)))
            .flat_map(|(kind, light)| (0..60).map(move |at| (kind, light, at * 128 + 64, at * 8 - 256))) {
            let scale = Scale::new(200);
            let glass = Backdrop::new(Rect::new(0, 0, 9, 9), scale, kind).unwrap();
            let blend = glass.blend(away, shine, light);
            let ((tint, amount), (soft, bent)) = (kind.tint(light), (90.0, 170.0));
            let (dd, li, menu) = (away as f64 / 512.0, shine as f64 / 256.0, kind == Glass::Menu);
            let t = (1.0 - dd / f64::from(kind.depth())).clamp(0.0, 1.0);
            let e = if menu { t.powf(1.1) } else { let t = (1.5 * t).min(1.0); t * t * (3.0 - 2.0 * t) };
            let mut c = soft * (1.0 - e) + bent * e;
            let am = amount as f64 / 4096.0 * if menu { 1.0 - 0.75 * e } else { 1.0 };
            c = c * (1.0 - am) + f64::from(tint & 255) * am + (-dd / 5.0).exp() * (0.16 * li.max(0.0) + 0.07 * (-li).max(0.0)) * 255.0;
            if light {
                c -= (-((dd - 3.2) / 2.2f64).powi(2)).exp() * 0.05 * 255.0;
            }
            let rim = (-((dd - 0.7) / 0.62f64).powi(2)).exp() * (0.28 + 0.72 * li.abs().powf(1.6)) * 0.92;
            c = (c * (1.0 - rim) + 255.0 * rim).clamp(0.0, 255.0);
            let own = blend.lay(90 * 0x1_0101, [170; 3]) & 255;
            assert!((c - f64::from(own)).abs() < 9.0, "{kind:?} {light} {dd}: {own} statt {c}");
            let bend = (1.0 - (1.0 - t * t).sqrt()) * 34.0 * 2.0;
            assert!((bend - f64::from(blend.from[1]) / 256.0).abs() < 2.0 || dd < 0.3, "{bend} {}", blend.from[1]);
        }
    }
    /// Stück für Stück geändert ist es dasselbe wie auf einmal, und weiter als `reach` ändert sich nichts.
    #[test]
    fn renews_in_parts() {
        let mut seed = 7;
        for (kind, percent) in KINDS.into_iter().flat_map(|kind| [100, 125, 150, 200, 300].map(|percent| (kind, percent))) {
            let (scale, area) = (Scale::new(percent), Rect::new(13, 7, 371, 260));
            let mut screen = image(400, 280, |x, y| (x * y) as u32 * 77 & 0xff_ffff);
            let mut parts = Backdrop::new(area, scale, kind).unwrap();
            let changed = parts.take(&screen, &screen.bounds());
            parts.renew(&changed);
            let pane = Rect::new(40, 30, 350, 240);
            for round in 0..6 {
                let (x, y) = ((next(&mut seed) % 390) as i32, (next(&mut seed) % 270) as i32);
                let part = Rect::sized(x, y, 1 + (next(&mut seed) % 90) as i32, 1 + (next(&mut seed) % 60) as i32);
                let show = |glass: &Backdrop| {
                    let mut image = image(400, 280, |_, _| 0x123456);
                    glass.draw(&mut Canvas::new(&mut image), &pane, scale.size(20).min(80), round % 2 == 0, &[(pane.grown(-30), 20, 0)]);
                    image
                };
                let before = show(&parts);
                let color = next(&mut seed);
                Canvas::new(&mut screen).fill(&part, color);
                let changed = parts.take(&screen, &part.grown(3));
                let part = part.meet(&area).meet(&screen.bounds());
                assert_eq!(changed, if part.is_empty() { Rect::default() } else { part });
                parts.renew(&changed);
                let mut whole = Backdrop::new(area, scale, kind).unwrap();
                whole.fill(|y, first, row| row.copy_from_slice(&screen.read(y)[first as usize..][..row.len()]));
                let after = show(&parts);
                assert!(same(&after, &show(&whole)), "{kind:?} {percent} {part:?}");
                let near = changed.grown(scale.to(parts.reach()));
                for y in 0..280 {
                    for x in 0..400 {
                        assert!(near.contains(x, y) || before.read(y)[x as usize] == after.read(y)[x as usize], "{kind:?} {percent} {x},{y} {near:?}");
                    }
                }
                assert!(parts.take(&screen, &screen.bounds()).is_empty());
            }
        }
    }
    /// Egal was dahinter liegt, Schrift ist überall zu lesen, auch auf einem hervorgehobenen Feld.
    #[test]
    fn words_stay_readable() {
        let looks: Vec<Box<dyn Fn(i32, i32) -> Color>> = vec![
            Box::new(|x, y| if (x / 9 + y / 9) % 2 == 0 { 0xffffff } else { 0 }), Box::new(|x, _| if x < 200 { 0xffffff } else { 0 }),
            Box::new(|x, y| (x * 255 / 399) as u32 * 0x10001 | (y as u32 * 2 & 255) << 8), Box::new(|_, _| 0x808080), Box::new(|_, _| 0), Box::new(|_, _| 0xffffff),
            Box::new(|x, _| if x % 60 < 30 { 0xffd93b } else { 0x2030ff }), Box::new(|x, y| (x as u32 * 7919 ^ y as u32 * 104_729).wrapping_mul(0x9e37_79b1) >> 8),
            Box::new(|x, _| [0xff0000, 0xff00, 0xff, 0xffff00, 0xff00ff, 0xffff][(x / 11 % 6) as usize])];
        for (kind, percent, light, (i, look)) in KINDS.into_iter().flat_map(|kind| [100, 150, 200].map(|percent| (kind, percent)))
            .flat_map(|(kind, percent)| [false, true].map(|light| (kind, percent, light))).flat_map(|(a, b, c)| looks.iter().enumerate().map(move |look| (a, b, c, look))) {
            let scale = Scale::new(percent);
            let mut glass = Backdrop::new(Rect::new(0, 0, 400, 160), scale, kind).unwrap();
            glass.fill(|y, first, row| row.iter_mut().zip(first..).for_each(|(pixel, x)| *pixel = look(x, y)));
            let (pane, inks) = (Rect::new(20, 20, 380, 140), Inks::glass(light));
            let words = pane.grown(-scale.size(8));
            let mut shown = image(400, 160, |_, _| 0);
            glass.draw(&mut Canvas::new(&mut shown), &pane, scale.size(20), light, &[(words, 10, 0)]);
            for y in words.top..words.bottom {
                for x in words.left..words.right {
                    // Ganz in den Ecken liegt keine Schrift.
                    if (x - pane.left).min(pane.right - 1 - x) < scale.size(14) && (y - pane.top).min(pane.bottom - 1 - y) < scale.size(14) {
                        continue;
                    }
                    let color = shown.read(y)[x as usize];
                    for color in [color, mix(color, inks.hover.0, inks.hover.1), mix(color, inks.field.0, inks.field.1)] {
                        let both = (contrast(color, inks.second), contrast(color, inks.ink));
                        assert!(both.0 >= 4.5 && both.1 >= 4.5, "{kind:?} {percent} {light} {i}: {color:06x} bei {x}, {y}: {both:?}");
                    }
                }
            }
        }
    }
    /// Die runden Ecken sind frei, und Stücke ergeben dasselbe wie das Ganze.
    #[test]
    fn draws_in_pieces() {
        for kind in KINDS {
            let mut glass = Backdrop::new(Rect::new(0, 0, 200, 90), Scale::ONE, kind).unwrap();
            glass.fill(|y, _, row| row.iter_mut().zip(0..).for_each(|(pixel, x)| *pixel = x << 16 | y as u32));
            let (pane, mut whole, mut parts) = (Rect::new(10, 10, 190, 80), image(200, 90, |_, _| 0x123456), image(200, 90, |_, _| 0x123456));
            let draw = |canvas: &mut Canvas| glass.draw(canvas, &pane, 20, true, &[(Rect::new(80, 20, 150, 60), 28, 12)]);
            draw(&mut Canvas::new(&mut whole));
            for (left, top) in (0..200).step_by(33).flat_map(|left| (0..90).step_by(17).map(move |top| (left, top))) {
                draw(&mut Canvas::new(&mut parts).clipped(&Rect::sized(left, top, 33, 17)));
            }
            assert!(same(&whole, &parts));
            assert!(whole.read(10)[10] == 0x123456 && whole.read(45)[100] != 0x123456 && whole.read(9)[100] == 0x123456);
            // Außerhalb der runden Ecken bleibt alles, auch wenn dort Schrift stehen dürfte.
            let mut corner = image(200, 90, |_, _| 0x123456);
            glass.draw(&mut Canvas::new(&mut corner), &pane, 20, true, &[(pane, 28, 20)]);
            assert!([(14, 14), (185, 14), (14, 75), (185, 75)].iter().all(|&(x, y)| corner.read(y)[x] == 0x123456));
        }
    }
    /// Der Schatten liegt nur außen, läuft aus und ist in Stücken derselbe, auch bei winzigen Flächen.
    #[test]
    fn shadow_ends() {
        for (percent, pane) in [(100, Rect::new(60, 60, 240, 130)), (150, Rect::new(70, 60, 240, 130)), (100, Rect::new(100, 90, 112, 99))] {
            let scale = Scale::new(percent);
            let radius = scale.size(20).min(pane.height() / 2);
            let (mut whole, mut parts) = (image(300, 220, |_, _| 0xffffff), image(300, 220, |_, _| 0xffffff));
            shadow(&mut Canvas::new(&mut whole), &pane, radius, scale, 255);
            for (left, top) in (0..300).step_by(41).flat_map(|left| (0..220).step_by(23).map(move |top| (left, top))) {
                shadow(&mut Canvas::new(&mut parts).clipped(&Rect::sized(left, top, 41, 23)), &pane, radius, scale, 255);
            }
            assert!(same(&whole, &parts));
            let at = |x: i32, y: i32| whole.read(y)[x as usize] & 255;
            let (x, y) = ((pane.left + pane.right) / 2, (pane.top + pane.bottom) / 2);
            assert!(at(x, y) == 255 && at(x, pane.bottom + 2) < 215 && at(x, pane.top - 2) < 255);
            let far = pane.grown(scale.to(SHADOW));
            assert!((0..220).all(|y| (0..300).all(|x| far.contains(x, y) || at(x, y) == 255)));
            let below: Vec<_> = (pane.bottom + 2..pane.bottom + scale.size(SHADOW)).map(|y| at(x, y)).collect();
            assert!(below.is_sorted() && below.windows(2).all(|two| two[1] - two[0] < 12), "{below:?}");
        }
    }
}
