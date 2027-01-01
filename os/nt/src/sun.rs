// SPDX-License-Identifier: GPL-2.0-or-later
//! Wann die Sonne auf- und untergeht, auf ein paar Minuten genau. Der Ort ist die erste Stadt der Zeitzone, mehr weiß und braucht NyuOS dafür nicht.
use crate::{option::SHADE_STEPS, zone::PLACES};

/// Breite und Länge der Orte aus `PLACES` in Zehntelgrad, nach Norden und Osten
const SPOTS: [(i16, i16); PLACES.len()] = [(-143, -1707), (213, -1579), (612, -1499), (341, -1182), (334, -1121), (397, -1050), (419, -876), (194, -991),
    (407, -740), (47, -741), (231, -824), (-165, -682), (446, -636), (-334, -707), (476, -527), (-235, -466), (-346, -584), (149, -235), (377, -257),
    (515, 0), (641, -219), (515, -1), (525, 134), (489, 24), (522, 210), (475, 190), (65, 34), (505, 305), (444, 261), (339, 355), (300, 312),
    (-262, 280), (410, 290), (558, 376), (-13, 368), (247, 467), (357, 514), (252, 553), (417, 448), (345, 692), (249, 671), (413, 692), (190, 728),
    (277, 853), (237, 904), (169, 962), (138, 1005), (399, 1164), (14, 1039), (250, 1215), (-320, 1159), (357, 1397), (376, 1270), (-125, 1308),
    (-349, 1386), (-275, 1530), (-339, 1512), (-94, 1600), (-369, 1748), (530, 1587), (-211, -1752)];
const MINUTE: u64 = 600_000_000;
const DAY: u64 = 1440 * MINUTE;
/// So viele Minuten vor und nach dem Untergang wird es dunkler, rund dreieinhalb Stunden lang gleichmäßig. Die Schrift wechselt kurz vor dem
/// Untergang. Morgens wird es ab zweieinhalb Stunden vor dem Aufgang heller, ganz hell ist es anderthalb Stunden danach, siehe `shade_morning`.
const LIGHT: i64 = 90;
const CALMER: i64 = 120;
const DUSK: i64 = 30;
const NIGHT: i64 = 95;

/// Sinus mal 65536 nach Bhaskara, der Winkel zählt in Hundertstelgrad.
fn sine(angle: i64) -> i64 {
    let angle = angle.rem_euclid(36_000);
    let half = angle % 18_000;
    let product = half * (18_000 - half);
    let value = 4 * product * 65_536 / (405_000_000 - product);
    if angle < 18_000 { value } else { -value }
}
fn cosine(angle: i64) -> i64 {
    sine(angle + 9_000)
}
/// Auf- und Untergang in Minuten nach Mitternacht, nach der Uhr an der Wand. Sie können davor oder nach dem Ende des Tages liegen.
/// Wo die Sonne gerade gar nicht unter- oder aufgeht, gilt ein sehr langer oder sehr kurzer Tag.
pub fn rise_and_set(place: usize, time: u64) -> (i64, i64) {
    let at = place.min(PLACES.len() - 1);
    let (north, east) = (i64::from(SPOTS[at].0) * 10, i64::from(SPOTS[at].1) * 10);
    // Tage seit dem 1. Januar 2001, das Jahr hat 365,2425 davon. Bezugspunkt ist der Frühlingsanfang.
    let days = (time / DAY) as i64 - 146_097;
    let year = ((days - 79) * 10_000).rem_euclid(3_652_425) * 36_000 / 3_652_425;
    let tilt = 2_344 * sine(year) / 65_536;
    // Die Sonne geht im Lauf des Jahres vor und nach, in Hundertstelminuten.
    let ahead = (987 * sine(2 * year) - 753 * cosine(year) - 150 * sine(year)) / 65_536;
    let zone = PLACES[at].zone();
    let noon = 720 - east / 25 - ahead / 100 + i64::from(zone.minutes(time));
    // Der Rand der Sonne ist schon zu sehen, wenn ihre Mitte 0,83 Grad unter dem Horizont steht.
    let (base, swing) = (sine(north) * sine(tilt), cosine(north) * cosine(tilt));
    let (mut low, mut high) = (60, 620);
    while low < high {
        let middle = (low + high + 1) / 2;
        // Eine Minute sind 0,25 Grad.
        if base + swing / 65_536 * cosine(middle * 25) > sine(-83) * 65_536 { low = middle } else { high = middle - 1 }
    }
    (noon - low, noon + low)
}
/// Die vier Zeiten wie bei `OPTION_SHADE_TIMES`, passend zum Lauf der Sonne an diesem Tag
pub fn times(place: usize, time: u64) -> [u32; 4] {
    let (rise, set) = rise_and_set(place, time);
    let calmer = (set - CALMER).max((rise + set) / 2);
    // An sehr kurzen Tagen bleibt zwischen hell und ruhiger wenigstens etwas.
    let light = (rise + LIGHT).min(calmer - 20);
    [light, calmer, set + DUSK, set + NIGHT].map(|minute| ((minute + 5).div_euclid(10)).rem_euclid(SHADE_STEPS.into()) as u32)
}
/// Bilder vom selben Ort, die mit der Sonne durch den Tag wandern
pub const SCENES: usize = 5;
const NIGHT_SCENE: u32 = 0;
const MORNING: u32 = 1;
pub const NOON: u32 = 2;
const EVENING: u32 = 3;
const TWILIGHT: u32 = 4;
/// Welches dieser Bilder gerade zu sehen ist, in welches es übergeht und wie viel davon schon da ist, 0 bis 255. Der Anteil wächst in
/// kleinen Schritten, höchstens ein paar je Minute. So lange muss niemand neu zeichnen.
pub fn scene(place: usize, time: u64) -> (u32, u32, u32) {
    let at = place.min(PLACES.len() - 1);
    let (rise, set) = rise_and_set(at, time);
    let noon = (rise + set) / 2;
    // Morgens geht es auch über die Dämmerung, sonst stünden Mond und Sonne zugleich am Himmel.
    let stops = [(rise - 95, NIGHT_SCENE), (rise - 35, TWILIGHT), (rise + 10, MORNING), ((rise + 100).min(noon - 10), NOON), ((set - 130).max(noon + 10), NOON), (set - 20, EVENING),
        (set + 32, TWILIGHT), (set + 95, NIGHT_SCENE)];
    let second = (PLACES[at].zone().to_local(time) / 10_000_000 % 86_400) as i64;
    let now = (second - stops[0].0 * 60).rem_euclid(86_400);
    for pair in stops.windows(2) {
        let [start, end] = [pair[0].0, pair[1].0].map(|minute| (minute - stops[0].0) * 60);
        if now < end {
            let (from, to) = (pair[0].1, pair[1].1);
            return (from, to, if from == to { 0 } else { ((now - start) * 85 / (end - start) * 3) as u32 });
        }
    }
    (NIGHT_SCENE, NIGHT_SCENE, 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::option::{shade_parts, shade_times};

    fn place(key: &str) -> usize {
        PLACES.iter().position(|place| place.key == key).unwrap()
    }
    /// Mittag UTC an diesem Tag, gezählt ab dem 1.1.2026
    fn day(of_year: u64) -> u64 {
        (155_227 + of_year) * DAY + DAY / 2
    }

    #[test]
    fn sun_rises_and_sets_when_the_almanac_says() {
        for (key, at, rise, set) in [("Europe/Berlin", 362, 8 * 60 + 17, 16 * 60), ("Europe/Berlin", 171, 4 * 60 + 43, 21 * 60 + 33), ("Europe/Berlin", 78, 6 * 60 + 11, 18 * 60 + 17),
            ("Australia/Sydney", 355, 5 * 60 + 41, 20 * 60 + 5), ("Asia/Singapore", 78, 7 * 60 + 9, 19 * 60 + 15)] {
            let found = rise_and_set(place(key), day(at));
            assert!((found.0 - rise).abs() <= 6 && (found.1 - set).abs() <= 6, "{key}, Tag {at}: {found:?} statt {:?}", (rise, set));
        }
    }
    #[test]
    fn pictures_follow_the_sun_without_a_jump() {
        for place in 0..PLACES.len() {
            for at in (0..366).step_by(7) {
                // Anteil jedes Bilds. Von einer Minute zur nächsten darf sich keiner spürbar ändern.
                let parts = |minute: u64| {
                    let (from, to, share) = scene(place, day(at) + minute * MINUTE);
                    let mut parts = [0i64; SCENES];
                    parts[from as usize] += 255 - i64::from(share);
                    parts[to as usize] += i64::from(share);
                    parts
                };
                let (mut before, mut seen) = (parts(0), [false; SCENES]);
                for minute in 1..1440 {
                    let now = parts(minute);
                    assert!(before.iter().zip(&now).all(|(a, b)| (a - b).abs() <= 24), "{}, Tag {at}, Minute {minute}: {before:?} {now:?}", PLACES[place].key);
                    seen.iter_mut().zip(&now).for_each(|(seen, &part)| *seen |= part >= 230);
                    before = now;
                }
                assert!(seen == [true; SCENES], "{}, Tag {at}: {seen:?}", PLACES[place].key);
            }
        }
        // Mittags in Berlin ist Tag, um Mitternacht Nacht, eine Viertelstunde nach Sonnenaufgang fast nur Morgen.
        let berlin = crate::sun::tests::place("Europe/Berlin");
        assert!(scene(berlin, day(171)) == (NOON, NOON, 0) && scene(berlin, day(171) + DAY / 2) == (NIGHT_SCENE, NIGHT_SCENE, 0));
        let (from, to, share) = scene(berlin, day(171) - DAY / 2 + (2 * 60 + 58) * MINUTE);
        assert!((from, to) == (MORNING, NOON) && share < 40, "{from} {to} {share}");
    }
    #[test]
    fn times_are_in_order_everywhere() {
        for place in 0..PLACES.len() {
            for at in 0..366 {
                let times = times(place, day(at));
                assert!(shade_parts(shade_times(times)).is_some(), "{}, Tag {at}: {times:?}", PLACES[place].key);
            }
        }
    }
}
