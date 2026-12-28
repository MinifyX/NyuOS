// SPDX-License-Identifier: GPL-2.0-or-later
//! Verschachtelte Kacheln: Jeder Eintrag bekommt so viel Fläche, wie er Platz belegt. Gerechnet wird in ganzen Punkten,
//! deshalb überlappt nichts und es bleibt keine Lücke.
use crate::usage::{Item, Part, Tree};
use alloc::vec::Vec;

/// Links, oben, rechts, unten
pub type Area = [i32; 4];
/// So viele Teile hat das Ganze. Damit passen alle Rechnungen in 128 Bit.
const WHOLE: u128 = 1 << 24;
/// Kleiner wird in eine Kachel nichts gezeichnet.
const ROOM: (i32, i32) = (90, 80);
/// Rand der Kacheln in einer Kachel, oben steht ihr Name.
const EDGE: i32 = 5;
const HEAD: i32 = 26;

pub struct Tile {
    pub item: Item,
    pub area: Area,
    /// Der wievielte Eintrag der obersten Ebene
    pub group: usize,
    pub inner: bool,
}
/// Teilt eine Fläche auf, das Größte zuerst. `sizes` ist absteigend sortiert, nur „Weitere“ am Ende darf größer sein.
/// Jede Reihe nimmt so viele Einträge auf, wie die Kacheln dadurch eher quadratisch werden.
pub fn split(sizes: &[u64], [mut left, mut top, right, bottom]: Area) -> Vec<Area> {
    let all = sizes.iter().map(|&size| u128::from(size)).sum::<u128>().max(1);
    let parts: Vec<u128> = sizes.iter().map(|&size| u128::from(size) * WHOLE / all).collect();
    let mut out = Vec::with_capacity(parts.len());
    let mut rest: u128 = parts.iter().sum();
    let mut at = 0;
    while at < parts.len() {
        let (width, height) = ((right - left).max(0), (bottom - top).max(0));
        let (long, short) = (width.max(height) as u128, width.min(height) as u128);
        // Wie schmal die schmalste Kachel wird, in Tausendsteln: 1000 ist ein Quadrat.
        let worst = |row: &[u128]| {
            let sum: u128 = row.iter().sum();
            row.iter().map(|&part| {
                let (along, thick) = (short * part * rest, long * sum * sum);
                along.max(thick) * 1000 / along.min(thick).max(1)
            }).max().unwrap_or(0)
        };
        let mut end = at + 1;
        while end < parts.len() && worst(&parts[at..=end]) <= worst(&parts[at..end]) {
            end += 1;
        }
        let row = &parts[at..end];
        let sum: u128 = row.iter().sum();
        let share = |length: u128, part: u128, of: u128| ((length * part + of / 2) / of.max(1)) as i32;
        let thick = if end == parts.len() { long as i32 } else { share(long, sum, rest) };
        let mut before = 0;
        for &part in row {
            let (from, to) = (share(short, before, sum), share(short, before + part, sum));
            out.push(if width >= height { [left, top + from, left + thick, top + to] } else { [left + from, top, left + to, top + thick] });
            before += part;
        }
        if width >= height { left += thick } else { top += thick }
        rest -= sum;
        at = end;
    }
    out
}
/// Alle Kacheln für das, was in einem Ordner steht. Was in einer anderen liegt, kommt nach ihr.
pub fn map(tree: &Tree, tops: &[Item], area: Area) -> Vec<Tile> {
    let place = |items: &[Item], area: Area| split(&items.iter().map(|item| item.size).collect::<Vec<_>>(), area);
    let mut out = Vec::new();
    for (group, (&item, area)) in tops.iter().zip(place(tops, area)).enumerate() {
        let [left, top, right, bottom] = area;
        if right <= left || bottom <= top {
            continue;
        }
        out.push(Tile { item, area, group, inner: false });
        if right - left <= ROOM.0 || bottom - top <= ROOM.1 || item.id.part == Part::Rest {
            continue;
        }
        let inside = tree.contents(item.id);
        let places = place(&inside, [left + EDGE, top + HEAD, right - EDGE, bottom - EDGE]);
        out.extend(inside.into_iter().zip(places).filter(|(_, [left, top, right, bottom])| right > left && bottom > top)
            .map(|(item, area)| Tile { item, area, group, inner: true }));
    }
    out
}
/// Die innerste Kachel an dieser Stelle
pub fn hit(tiles: &[Tile], x: i32, y: i32) -> Option<&Tile> {
    tiles.iter().rev().find(|tile| (tile.area[0]..tile.area[2]).contains(&x) && (tile.area[1]..tile.area[3]).contains(&y))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{names::units, usage::{Entry, Id}};

    fn overlaps(a: &Area, b: &Area) -> bool {
        a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
    }
    fn surface(area: &Area) -> i64 {
        i64::from(area[2] - area[0]) * i64::from(area[3] - area[1])
    }
    /// Jede Fläche passt bis auf das Runden der Kanten zur Größe, nichts überlappt, nichts bleibt frei.
    fn check(sizes: &[u64], area: Area) {
        let tiles = split(sizes, area);
        let (all, whole) = (sizes.iter().map(|&size| u128::from(size)).sum::<u128>().max(1), surface(&area));
        assert_eq!(tiles.len(), sizes.len());
        assert_eq!(tiles.iter().map(surface).sum::<i64>(), whole, "{sizes:?} {area:?} {tiles:?}");
        for (at, tile) in tiles.iter().enumerate() {
            assert!(tile[0] >= area[0] && tile[1] >= area[1] && tile[2] <= area[2] && tile[3] <= area[3] && tile[0] <= tile[2] && tile[1] <= tile[3]);
            assert!(tiles[..at].iter().all(|other| !overlaps(other, tile)), "{sizes:?} {tiles:?}");
            let wanted = (whole as u128 * u128::from(sizes[at]) / all) as i64;
            // Jede der vier Kanten liegt höchstens einen Punkt daneben. Was vorher gerundet wurde, verschiebt den Rest mit.
            let edge = i64::from(area[2] - area[0] + area[3] - area[1]);
            assert!((surface(tile) - wanted).abs() <= 2 * edge, "{sizes:?} {area:?}: {} statt {wanted}", surface(tile));
        }
    }
    #[test]
    fn areas_match_sizes_and_never_overlap() {
        check(&[887, 651, 381, 351, 148, 58, 27], [0, 0, 556, 470]);
        check(&[10], [3, 4, 50, 60]);
        check(&[1, 1, 1, 1, 1, 1, 1, 9], [0, 0, 300, 200]);
        check(&[u64::MAX / 2, u64::MAX / 4, 1, 0, 0], [0, 0, 1000, 700]);
        check(&[5, 3, 2], [0, 0, 1, 1]);
        check(&[5, 3, 2], [10, 10, 10, 10]);
        assert!(split(&[], [0, 0, 9, 9]).is_empty());
        // Alles leer: Es steht trotzdem nichts übereinander.
        let empty = split(&[0, 0, 0], [0, 0, 90, 90]);
        assert!(empty.iter().enumerate().all(|(at, one)| empty[..at].iter().all(|other| !overlaps(one, other))));
        let mut chance = 7u64;
        let mut next = |most: u64| {
            chance = chance.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (chance >> 33) % most
        };
        for _ in 0..3000 {
            let scale = 1 << next(40);
            let mut sizes: Vec<u64> = (0..=next(8)).map(|_| 1 + next(1000) * scale).collect();
            sizes.sort_by_key(|&size| core::cmp::Reverse(size));
            sizes.push(1 + next(3000) * scale);
            let (x, y) = (next(50) as i32, next(50) as i32);
            check(&sizes, [x, y, x + 40 + next(1500) as i32, y + 40 + next(900) as i32]);
        }
    }
    /// Wie im Entwurf: vernünftig breite Kacheln statt Streifen
    #[test]
    fn tiles_are_close_to_squares() {
        for tile in split(&[887, 651, 381, 351, 148, 58, 27], [0, 0, 556, 470]) {
            let (width, height) = (tile[2] - tile[0], tile[3] - tile[1]);
            assert!(width.max(height) <= 3 * width.min(height), "{tile:?}");
        }
    }
    #[test]
    fn folders_lie_in_folders() {
        let mut tree = Tree::new(&units(r"C:\"), 1000);
        let put = |tree: &mut Tree, all: &[(&str, u64)]| {
            let (folder, _) = tree.next().unwrap();
            for &(name, size) in all {
                tree.put(folder, Entry { name: &units(name), size, folder: size == 0, ..Entry::default() });
            }
        };
        put(&mut tree, &[("groß", 0), ("klein", 0), ("a", 30), ("b", 20)]);
        put(&mut tree, &[("eins", 500), ("zwei", 300)]);
        put(&mut tree, &[("drei", 5)]);
        let tiles = map(&tree, &tree.contents(Id::ROOT), [0, 0, 500, 400]);
        for (at, tile) in tiles.iter().enumerate() {
            let outer = tiles[..at].iter().rfind(|one| !one.inner);
            if tile.inner {
                let (outer, area) = (outer.unwrap(), tile.area);
                assert!(outer.group == tile.group && area[0] >= outer.area[0] + EDGE && area[1] >= outer.area[1] + HEAD && area[2] <= outer.area[2] - EDGE && area[3] <= outer.area[3] - EDGE);
            }
            assert!(tiles[..at].iter().filter(|one| one.inner == tile.inner).all(|one| !overlaps(&one.area, &tile.area)));
            let middle = ((tile.area[0] + tile.area[2]) / 2, (tile.area[1] + tile.area[3]) / 2);
            assert!(!tile.inner || hit(&tiles, middle.0, middle.1).unwrap().item == tile.item);
        }
        // „groß“ mit seinen zwei Dateien, die beiden Dateien daneben zusammen, „klein“ ist zu klein für mehr.
        assert_eq!(tiles.iter().filter(|tile| !tile.inner).count(), 3);
        assert_eq!(tiles.iter().filter(|tile| tile.inner && tile.group == 0).count(), 2);
        assert!(hit(&tiles, 500, 0).is_none() && hit(&tiles, 2, 2).is_some_and(|tile| !tile.inner && tile.group == 0));
    }
}
