// SPDX-License-Identifier: GPL-2.0-or-later
//! Wo die Symbole auf dem Schreibtisch liegen. Sie dürfen überall liegen und rasten in der Nähe eines Platzes im Raster ein.

/// Ecke oben links
pub type Spot = (i32, i32);
/// Größe eines Symbols samt Namen
pub const CELL: (i32, i32) = (96, 100);
/// Abstand von einem Platz zum nächsten, und der erste vom Rand
const STEP: (i32, i32) = (104, 106);
const EDGE: i32 = 14;
/// So nah an einem Platz rastet es ein.
const NEAR: i32 = 16;

/// Freie Fläche eines Bildschirms: links, oben, rechts, unten
pub type Area = [i32; 4];

/// Spalten und Zeilen, mindestens eine
fn slots([left, top, right, bottom]: Area) -> (i32, i32) {
    let count = |room: i32, cell: i32, step: i32| ((room - EDGE - cell) / step + 1).max(1);
    (count(right - left, CELL.0, STEP.0), count(bottom - top, CELL.1, STEP.1))
}
/// Verdecken sich zwei so weit, dass man sie nicht mehr auseinanderhält?
fn clash(a: Spot, b: Spot) -> bool {
    let (width, height) = (CELL.0 - (a.0 - b.0).abs(), CELL.1 - (a.1 - b.1).abs());
    width > 0 && height > 0 && width * height > CELL.0 * CELL.1 / 4
}
/// Platz für ein Symbol: der gewünschte, oder ist er belegt, der nächste freie im Raster. Ohne Wunsch geht es oben links los und dann nach unten.
pub fn place(area: Area, wish: Option<Spot>, taken: &[Spot]) -> Spot {
    let free = |spot: &Spot| !taken.iter().any(|&other| clash(*spot, other));
    let settled = wish.map(|(x, y)| {
        let settle = |at: i32, from: i32, to: i32, cell: i32, step: i32| {
            let at = at.clamp(from, (to - cell).max(from));
            let slot = from + EDGE + (at - from - EDGE + step / 2).div_euclid(step).max(0) * step;
            if (at - slot).abs() <= NEAR && slot + cell <= to { slot } else { at }
        };
        (settle(x, area[0], area[2], CELL.0, STEP.0), settle(y, area[1], area[3], CELL.1, STEP.1))
    });
    if let Some(spot) = settled.filter(free) {
        return spot;
    }
    let (columns, rows) = slots(area);
    let mut all = (0..columns * rows).map(|at| (area[0] + EDGE + at / rows * STEP.0, area[1] + EDGE + at % rows * STEP.1)).filter(free);
    let found = match settled {
        Some((x, y)) => all.min_by_key(|spot| (spot.0 - x).pow(2) + (spot.1 - y).pow(2)),
        None => all.next(),
    };
    // Alles voll: Dann liegen sie eben übereinander.
    found.or(settled).unwrap_or((area[0] + EDGE, area[1] + EDGE))
}
/// Wohin es mit einer Pfeiltaste geht, `way` ist die Richtung. Gibt es dort nichts, bleibt es bei `from`.
pub fn next(all: &[Spot], from: usize, way: (i32, i32)) -> usize {
    let Some(&here) = all.get(from) else { return 0 };
    let cost = |spot: &Spot| {
        let (x, y) = (spot.0 - here.0, spot.1 - here.1);
        let (along, across) = (x * way.0 + y * way.1, (x * way.1 + y * way.0).abs());
        (along > CELL.0 / 4 && across <= 3 * along).then_some(along + 3 * across)
    };
    all.iter().enumerate().filter_map(|(at, spot)| Some((cost(spot)?, at))).min().map_or(from, |found| found.1)
}
/// Bildschirm und Stelle darauf in einer Zahl, so steht es in der Registry.
pub fn pack(screen: usize, (x, y): Spot) -> u32 {
    (screen.min(15) as u32) << 28 | (x.clamp(0, 0x3fff) as u32) << 14 | y.clamp(0, 0x3fff) as u32
}
pub fn unpack(value: u32) -> (usize, Spot) {
    ((value >> 28) as usize, ((value >> 14 & 0x3fff) as i32, (value & 0x3fff) as i32))
}
