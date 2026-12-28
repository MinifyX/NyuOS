// SPDX-License-Identifier: GPL-2.0-or-later
//! Anordnung mehrerer Bildschirme. Jeder weitere liegt an einer Kante eines anderen, dort aber beliebig weit verschoben.
//! Gemerkt wird das als eine Zahl, siehe `Wish`. Lücken und Überlappungen gibt es nicht, sonst käme die Maus nicht hinüber.
use crate::{Rect, Scale};
use alloc::vec::Vec;

/// So lang ist die gemeinsame Kante mindestens, in den Punkten der Programme. Sonst fände die Maus sie kaum.
const SHARED: i32 = 48;

/// Seiten des Nachbarn, wie `SIDE_RIGHT` und die anderen in `nt::window`
const RIGHT: u32 = 0;
const LEFT: u32 = 1;
const ABOVE: u32 = 2;

/// Wo ein Bildschirm liegen soll. Als Zahl: Seite in den Bits 0 und 1, Nachbar in 2 und 3, Verschiebung in 16 bis 31.
/// Die Zahlen 0 bis 3 bedeuten deshalb: an dieser Seite des ersten, oben oder links gleich.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Wish {
    pub side: u32,
    /// Nummer des Bildschirms, an dem er liegt
    pub at: usize,
    /// So viele echte Punkte des Nachbarn weiter unten oder rechts als sein Anfang
    pub shift: i32,
}
impl Wish {
    pub fn pack(self) -> u32 {
        self.side & 3 | (self.at as u32 & 3) << 2 | u32::from(self.shift.clamp(i16::MIN.into(), i16::MAX.into()) as i16 as u16) << 16
    }
    /// `None`, wenn Bits gesetzt sind, die nichts bedeuten
    pub fn read(value: u32) -> Option<Self> {
        (value & 0xfff0 == 0).then_some(Wish { side: value & 3, at: (value >> 2 & 3) as usize, shift: i32::from((value >> 16) as u16 as i16) })
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Spot {
    /// In den Punkten der Programme
    pub area: Rect,
    /// Der erste echte Punkt. Jeder Bildschirm zählt in seinen eigenen, denn jeder kann eine andere Größe haben.
    pub corner: (i32, i32),
}

/// Bis zum letzten echten Punkt, der erste kann mitten in einem der Programme liegen.
fn beyond(scale: Scale, start: i32, size: i32) -> i32 {
    scale.from(scale.to(start) + size - 1) + 1
}
/// Hält auf der Kante genug Gemeinsames.
fn kept(start: i32, length: i32, (from, to): (i32, i32)) -> i32 {
    let shared = SHARED.min(length).min(to - from);
    start.clamp(from + shared - length, to - shared)
}
/// Der Reihe nach, der erste ist der Hauptbildschirm mit der Ecke im Nullpunkt. (0, 0) = nicht angeschlossen, dafür kommt `None`.
pub fn spots(scales: &[Scale], sizes: &[(i32, i32)], wishes: &[u32]) -> Vec<Option<Spot>> {
    let mut spots: Vec<Option<Spot>> = sizes.iter().map(|_| None).collect();
    let scale = |at: usize| scales.get(at).copied().unwrap_or_default();
    let there = |at: usize| sizes.get(at).is_some_and(|size| size.0 > 0 && size.1 > 0);
    let Some(first) = spots.first_mut().filter(|_| there(0)) else { return spots };
    *first = Some(Spot { area: Rect::new(0, 0, scale(0).covering(sizes[0].0), scale(0).covering(sizes[0].1)), corner: (0, 0) });
    let wish = |at: usize| wishes.get(at).and_then(|&value| Wish::read(value)).unwrap_or_default();
    loop {
        let mut open = (1..sizes.len()).filter(|&at| there(at) && spots[at].is_none());
        // Zuerst, wessen Nachbar schon liegt. Fehlt der oder geht es im Kreis, gilt der erste.
        let Some(at) = open.clone().find(|&at| spots.get(wish(at).at).is_some_and(Option::is_some)).or_else(|| open.next()) else { return spots };
        let wish = wish(at);
        let beside = if spots.get(wish.at).is_some_and(Option::is_some) { wish.at } else { 0 };
        let Some(near) = spots[beside].map(|spot| spot.area) else { return spots };
        let mut edge = match wish.side {
            RIGHT => near.right,
            LEFT => near.left,
            ABOVE => near.top,
            _ => near.bottom,
        };
        let length = scale(at).covering(if wish.side < ABOVE { sizes[at].1 } else { sizes[at].0 });
        let along = |near: &Rect| if wish.side < ABOVE { (near.top, near.bottom) } else { (near.left, near.right) };
        let mut start = kept(along(&near).0 + scale(beside).from(wish.shift), length, along(&near));
        // Liegt dort schon einer, geht es hinter ihm weiter. Jede Runde kommt an mindestens einem vorbei.
        loop {
            let spot = put(scale(at), sizes[at], wish.side, edge, start);
            let Some(other) = spots.iter().flatten().find(|other| !other.area.meet(&spot.area).is_empty()) else {
                spots[at] = Some(spot);
                break;
            };
            edge = match wish.side {
                RIGHT => other.area.right,
                LEFT => other.area.left,
                ABOVE => other.area.top,
                _ => other.area.bottom,
            };
            start = kept(start, length, along(&other.area));
        }
    }
}
/// An dieser Kante, ab `start` auf ihr
fn put(scale: Scale, size: (i32, i32), side: u32, edge: i32, start: i32) -> Spot {
    // Links und oben muss der erste echte Punkt auch einer der Programme sein. Dazwischen bleibt dann höchstens einer frei.
    let before = |size: i32| scale.from(scale.to(edge) - size);
    let (right, bottom) = (beyond(scale, start, size.0), beyond(scale, start, size.1));
    let area = match side {
        RIGHT => Rect::new(edge, start, beyond(scale, edge, size.0), bottom),
        LEFT => Rect::new(before(size.0), start, edge, bottom),
        ABOVE => Rect::new(start, before(size.1), right, edge),
        _ => Rect::new(start, edge, right, beyond(scale, edge, size.1)),
    };
    Spot { area, corner: (scale.to(area.left), scale.to(area.top)) }
}
/// Macht aus frei hingelegten Bildschirmen eine Anordnung: Jeder rückt nur so weit, bis er einen anderen berührt und keinen überdeckt.
/// `moved` ist der, den der Benutzer gerade hingelegt hat. Liegt er bis auf `pull` Punkte gleich mit einer Ecke, dann ganz.
/// Der erste behält seinen Platz, für ihn steht in der Liste nichts Brauchbares.
pub fn wishes(scales: &[Scale], areas: &[Rect], moved: usize, pull: i32) -> Vec<Wish> {
    let mut found: Vec<Wish> = areas.iter().map(|_| Wish::default()).collect();
    let mut placed: Vec<(usize, Rect)> = areas.first().map(|&area| (0, area)).into_iter().collect();
    while placed.len() < areas.len() {
        let mut best: Option<(i64, usize, Wish, Rect)> = None;
        for (at, area) in areas.iter().enumerate().filter(|(at, _)| placed.iter().all(|one| one.0 != *at)) {
            for &(other, near) in &placed {
                // Bewegt sich einer von beiden, zieht die Ecke des anderen.
                let pull = if at == moved || other == moved { pull } else { 0 };
                for side in 0..4 {
                    let (start, length, along) = if side < ABOVE { (area.top, area.height(), (near.top, near.bottom)) } else { (area.left, area.width(), (near.left, near.right)) };
                    let even = [along.0, along.1 - length].into_iter().find(|even| (even - start).abs() <= pull);
                    let start = even.unwrap_or_else(|| kept(start, length, along));
                    let place = match side {
                        RIGHT => Rect::sized(near.right, start, area.width(), area.height()),
                        LEFT => Rect::sized(near.left - area.width(), start, area.width(), area.height()),
                        ABOVE => Rect::sized(start, near.top - area.height(), area.width(), area.height()),
                        _ => Rect::sized(start, near.bottom, area.width(), area.height()),
                    };
                    if placed.iter().any(|one| !one.1.meet(&place).is_empty()) {
                        continue;
                    }
                    let (x, y) = (i64::from(place.left - area.left), i64::from(place.top - area.top));
                    let way = x * x + y * y;
                    if best.as_ref().is_none_or(|best| way < best.0) {
                        best = Some((way, at, Wish { side, at: other, shift: scales.get(other).copied().unwrap_or_default().to(start - along.0) }, place));
                    }
                }
            }
        }
        // Ganz außen ist immer etwas frei.
        let Some((_, at, wish, place)) = best else { break };
        found[at] = wish;
        placed.push((at, place));
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    const SIZES: [(i32, i32); 4] = [(1920, 1080), (1513, 929), (1024, 768), (2560, 1440)];

    fn sound(scales: &[Scale], sizes: &[(i32, i32)], spots: &[Option<Spot>]) {
        for (at, one) in spots.iter().enumerate() {
            let Some(one) = one else {
                assert!(sizes[at].0 == 0);
                continue;
            };
            let real = |spot: &Spot, at: usize| Rect::sized(spot.corner.0, spot.corner.1, sizes[at].0, sizes[at].1);
            let own = real(one, at);
            assert!(own.meet(&scales[at].rect(&one.area)) == own, "{one:?}");
            let others = || spots.iter().enumerate().filter(|(other, _)| *other != at).filter_map(|(other, spot)| Some((other, spot.as_ref()?)));
            for (other, spot) in others() {
                assert!(one.area.meet(&spot.area).is_empty() && (scales[at] != scales[other] || own.meet(&real(spot, other)).is_empty()), "{spots:?}");
            }
            // Eine gemeinsame Kante, nicht nur eine Ecke
            assert!(others().count() == 0 || others().any(|(_, spot)| {
                let both = one.area.meet(&spot.area);
                both.width() == 0 && both.height() >= SHARED || both.height() == 0 && both.width() >= SHARED
            }), "{spots:?}");
        }
    }
    #[test]
    fn numbers_come_back() {
        for side in 0..4 {
            for at in 0..4 {
                for shift in [0, 1, -1, 500, -8192, 8192, 32767, -32768] {
                    let wish = Wish { side, at, shift };
                    assert_eq!(Wish::read(wish.pack()), Some(wish));
                }
            }
            assert_eq!(Wish::read(side), Some(Wish { side, at: 0, shift: 0 }));
        }
        assert!([0x10, 0x8000, 0xfff0].into_iter().all(|value| Wish::read(value).is_none()));
    }
    #[test]
    fn any_wish_gives_a_sound_picture() {
        let mut seed = 7u32;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed
        };
        for round in 0..20_000 {
            // Alle gleich groß, oder jeder anders
            let mut scales = [Scale::new(Scale::STEPS[round % 7]); 4];
            if round % 3 > 0 {
                scales[1..].iter_mut().for_each(|scale| *scale = Scale::new([100, 101, 118, 130, 167, 225, 300][next() as usize % 7]));
            }
            let mut sizes = SIZES;
            sizes[1..].iter_mut().for_each(|size| *size = [(0, 0), (800, 600), (1513, 929), (3840, 2160)][next() as usize % 4]);
            let wishes = [0, next() & 0xffff_000f, next() & 0x07ff_000f, next() & 0x00ff_000f];
            sound(&scales, &sizes, &spots(&scales, &sizes, &wishes));
        }
    }
    /// Wohin man sie auch legt: Sie rücken an, und beim nächsten Mal liegen sie genau dort.
    #[test]
    fn dropped_screens_stay_where_they_land() {
        for scales in [[100; 4], [125; 4], [150; 4], [100, 130, 118, 141], [150, 100, 172, 100]].map(|scales| scales.map(Scale::new)) {
            for x in (-3000..4000).step_by(173) {
                for y in (-2500..2500).step_by(191) {
                    let first = spots(&scales, &SIZES, &[0, 0, 1, 3]);
                    let mut areas: Vec<Rect> = first.iter().flatten().map(|spot| spot.area).collect();
                    areas[1] = areas[1].moved(x - areas[1].left, y - areas[1].top);
                    let pack = |areas: &[Rect], moved| wishes(&scales, areas, moved, 0).into_iter().map(Wish::pack).collect::<Vec<_>>();
                    let done = spots(&scales, &SIZES, &pack(&areas, 1));
                    sound(&scales, &SIZES, &done);
                    let areas: Vec<Rect> = done.iter().flatten().map(|spot| spot.area).collect();
                    let again = spots(&scales, &SIZES, &pack(&areas, 1));
                    // Links und oben rundet es um höchstens einen Punkt.
                    done.iter().zip(&again).for_each(|(a, b)| assert!((a.unwrap().area.left - b.unwrap().area.left).abs() <= 1 && (a.unwrap().area.top - b.unwrap().area.top).abs() <= 1));
                }
            }
        }
    }
    #[test]
    fn free_along_the_edge() {
        let sizes = &SIZES[..2];
        let areas = |y: i32, x: i32| [Rect::sized(0, 0, 1920, 1080), Rect::sized(x, y, 1513, 929)];
        // Mit Lücke daneben hingelegt: Sie schließt sich, die Höhe bleibt.
        assert_eq!(wishes(&[Scale::ONE; 2], &areas(333, 2000), 1, 20)[1], Wish { side: RIGHT, at: 0, shift: 333 });
        assert_eq!(wishes(&[Scale::ONE; 2], &areas(-400, -1600), 1, 20)[1], Wish { side: LEFT, at: 0, shift: -400 });
        // Fast gleich mit einer Ecke
        assert_eq!(wishes(&[Scale::ONE; 2], &areas(12, 1950), 1, 20)[1].shift, 0);
        assert_eq!(wishes(&[Scale::ONE; 2], &areas(140, 1950), 1, 20)[1].shift, 151);
        // Der Hauptbildschirm wird kleiner: Es bleibt daneben.
        let wish = [0, Wish { side: RIGHT, at: 0, shift: 900 }.pack()];
        assert_eq!(spots(&[Scale::ONE; 3], sizes, &wish)[1].unwrap().corner, (1920, 900));
        assert_eq!(spots(&[Scale::ONE; 3], &[(1280, 720), sizes[1]], &wish)[1].unwrap().corner, (1280, 720 - SHARED));
    }
    /// Ein feiner Bildschirm mit größerer Darstellung ist für Programme kleiner, und nichts dazwischen bleibt frei.
    #[test]
    fn each_screen_has_its_own_scale() {
        let scales = [100, 130].map(Scale::new);
        let done = spots(&scales, &[(2560, 1440), (1920, 1080)], &[0, Wish { side: RIGHT, at: 0, shift: 200 }.pack()]);
        assert_eq!(done[1].unwrap(), Spot { area: Rect::new(2560, 200, 2560 + 1477, 200 + 831), corner: (3328, 260) });
    }
    /// Die alten Einstellungen: mehrere auf einer Seite hintereinander
    #[test]
    fn plain_sides_line_up() {
        let sizes = [(1280, 800), (1024, 768), (1920, 1080)];
        let corners = |wishes: [u32; 3]| spots(&[Scale::ONE; 3], &sizes, &wishes).into_iter().flatten().skip(1).map(|spot| spot.corner).collect::<Vec<_>>();
        assert_eq!(corners([0, 0, 0]), [(1280, 0), (2304, 0)]);
        assert_eq!(corners([0, 1, 1]), [(-1024, 0), (-2944, 0)]);
        assert_eq!(corners([0, 2, 2]), [(0, -768), (0, -1848)]);
        assert_eq!(corners([0, 3, 0]), [(0, 800), (1280, 0)]);
    }
}
