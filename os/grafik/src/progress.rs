// SPDX-License-Identifier: GPL-2.0-or-later
//! Fortschrittsbalken. Kommt etwas voran, läuft ein Regenbogen einmal über den gefüllten Teil.
use crate::{mix, motion::{Curve, WHOLE}, rainbow, Canvas, Color, Path, Rect};

/// So lange läuft der Regenbogen, in Millisekunden.
pub const PASS: u64 = 1100;
/// Farbe über einen langen Weg: erst zügig, dann sanft
const EASE: Curve = Curve([330, 1000, 680, 1000]);

/// `share` ist der gefüllte Teil von `whole`, `pass` die Zeit seit dem Start des Regenbogens in Millisekunden.
pub fn progress(canvas: &mut Canvas, area: &Rect, (share, whole): (u64, u64), (ink, track): (Color, Color), pass: Option<u64>) {
    let mut real = canvas.scale().rect(area);
    let mut canvas = canvas.real();
    canvas.pill(&real, track);
    if share == 0 || whole == 0 {
        return;
    }
    // Schmaler als hoch wäre es kein Balken mehr. In 1/256 Punkten, damit er nicht ruckelt.
    let wide = i64::from(real.width());
    let filled = (wide * 256 * share.min(whole) as i64 / whole as i64).max(i64::from(real.height()) * 256);
    real.right = real.left + ((filled + 255) / 256) as i32;
    let mut path = Path::default();
    path.pill(real);
    let mask = path.fill(&canvas.visible());
    let band = (filled * 2 / 5).max(1);
    let start = pass.filter(|&time| time < PASS).map(|time| i64::from(EASE.at((time * WHOLE as u64 / PASS) as _)) * (filled + band) / i64::from(WHOLE) - band);
    canvas.rows(&mask.bounds, |y, first, row| {
        let cover = &mask.row(y)[(first - mask.bounds.left) as usize..];
        for ((x, under), &cover) in (first..).zip(row).zip(cover) {
            let at = i64::from(x - real.left) * 256 + 128;
            let mut color = ink;
            if let Some(place) = start.map(|start| at - start).filter(|place| (0..band).contains(place)) {
                // An beiden Enden geht er weich in den Balken über.
                let edge = place.min(band - place) * 255 * 5 / band;
                color = mix(ink, rainbow(place * 5 * 256 / band), edge.clamp(0, 255) as u32);
            }
            *under = mix(*under, color, cover.into());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Pixels, Surface};

    fn row(share: u64, pass: Option<u64>) -> alloc::vec::Vec<Color> {
        let mut image = Surface::new(200, 6, 0xffffff).unwrap();
        progress(&mut Canvas::new(&mut image), &Rect::sized(0, 0, 200, 6), (share, 1000), (0x5f5d66, 0xd0d0d8), pass);
        image.row(3).to_vec()
    }
    #[test]
    fn fills_as_far_as_it_is() {
        assert_eq!((row(500, None)[90], row(500, None)[110]), (0x5f5d66, 0xd0d0d8));
        assert_eq!(row(1000, None)[196], 0x5f5d66);
        assert_eq!(row(0, None)[10], 0xd0d0d8);
    }
    #[test]
    fn the_rainbow_stays_inside_and_ends() {
        let colorful = |row: &[Color]| row.iter().filter(|&&color| { let [r, g, b] = [color >> 16 & 255, color >> 8 & 255, color & 255]; r.max(g).max(b) - r.min(g).min(b) > 60 }).count();
        assert!(colorful(&row(500, Some(PASS / 3))) > 10);
        assert_eq!(colorful(&row(500, Some(PASS / 3))[102..]), 0);
        assert_eq!(row(500, Some(PASS)), row(500, None));
    }
}
