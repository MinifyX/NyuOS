// SPDX-License-Identifier: GPL-2.0-or-later
//! Schieberegler, überall gleich: Losgelassen läuft vom Knopf eine kleine bunte Welle dorthin, wohin er geschoben wurde, nur angeklickt nach beiden Seiten.
//!
//! Hier steht nur, wie es wann aussieht. Zeiten kommen von außen und zählen in Nanosekunden, Längen `far` in 1/256 Punkten.
use crate::{mix, motion::{Curve, WHOLE}, pointer::rainbow, Canvas, Color, Rect};

const MILLISECOND: u64 = 1_000_000;
/// So lange läuft die Farbe, und so lange braucht der Knopf.
pub const LONG: u64 = 900 * MILLISECOND;
pub const GRIP: u64 = 220 * MILLISECOND;
/// Schnell los, sanft ans Ziel. Die Welle geht ruhiger, sonst ist sie vorbei, bevor man hinsieht.
pub const EASE: Curve = Curve([160, 1000, 300, 1000]);
const EASE_LONG: Curve = Curve([330, 1000, 680, 1000]);
/// So weit laufen die Wellen, so breit und so hoch ist eine, in Punkten. Nicht weit genug für das Ende, sie verebben.
pub const REACH: i32 = 84;
const BUMP: i32 = 16;
const HIGH: i32 = 7;
/// Einmal rund um den Farbkreis
const CIRCLE: i64 = 6 * 256;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Run {
    #[default]
    Still,
    Left,
    Right,
    /// Angeklickt, ohne etwas zu verändern
    Click,
}
impl Run {
    pub fn toward(change: i64) -> Run {
        match change {
            0 => Run::Click,
            1.. => Run::Right,
            _ => Run::Left,
        }
    }
}
/// Was mit einem Regler zuletzt geschah, und wann
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Touch {
    held: bool,
    turned: Option<u64>,
    run: Run,
    began: u64,
}
/// Wie er gerade aussieht. `grip` und `gone` zählen bis `WHOLE`.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Pose {
    /// So fest ist der Knopf gepackt.
    pub grip: i32,
    run: Run,
    gone: i32,
}
fn part(gone: u64, long: u64) -> i32 {
    (gone.min(long) * WHOLE as u64 / long) as i32
}
impl Touch {
    pub fn press(&mut self, now: u64) {
        *self = Touch { held: true, turned: Some(now), ..Touch::default() };
    }
    pub fn release(&mut self, now: u64, change: i64) {
        *self = Touch { held: false, turned: Some(now), run: Run::toward(change), began: now };
    }
    /// Mit Rad oder Tasten. Kommt gleich der nächste Schritt, läuft die Welle weiter, statt immer neu anzufangen.
    pub fn step(&mut self, now: u64, change: i64) {
        let run = Run::toward(change);
        if self.run != run || now.saturating_sub(self.began) >= LONG {
            (self.run, self.began) = (run, now);
        }
    }
    /// Bei weniger Bewegung bleibt nur, ob er gehalten wird.
    pub fn pose(&self, now: u64, calm: bool) -> Pose {
        if calm {
            return Pose { grip: if self.held { WHOLE } else { 0 }, ..Pose::default() };
        }
        let grown = self.turned.map_or(WHOLE, |turned| EASE.at(part(now.saturating_sub(turned), GRIP)));
        let gone = part(now.saturating_sub(self.began), LONG);
        Pose { grip: if self.held { grown } else { WHOLE - grown }, run: if gone < WHOLE { self.run } else { Run::Still }, gone }
    }
    pub fn is_moving(&self, now: u64) -> bool {
        self.turned.is_some_and(|turned| now.saturating_sub(turned) < GRIP) || self.run != Run::Still && now.saturating_sub(self.began) < LONG
    }
}
/// Eine Farbe aus dem Kreis. Wer eine eigene gewählt hat, bekommt sie heller und dunkler.
fn bright(place: i64, tint: Option<Color>) -> Color {
    let Some(tint) = tint else { return rainbow(place) };
    let place = place.rem_euclid(CIRCLE);
    mix(tint, 0xffffff, (place.min(CIRCLE - place) * 160 / (CIRCLE / 2)) as u32)
}
impl Pose {
    /// Losgelassen, und nichts bewegt sich mehr
    pub fn is_still(&self) -> bool {
        self.grip == 0 && self.run == Run::Still
    }
    /// Die Welle so weit vom Knopf, links davon ist `far` kleiner als 0: Farbe, Deckkraft bis 255 und wie viel dicker der Strich dort ist, in 1/256 Punkten
    pub fn wave(&self, far: i32, tint: Option<Color>) -> Option<(Color, u32, i32)> {
        let far = match self.run {
            Run::Right if far >= 0 => far,
            Run::Left if far <= 0 => -far,
            Run::Click => far.abs(),
            _ => return None,
        };
        let whole = i64::from(WHOLE);
        let high = [(0, whole), (whole * 12 / 100, whole * 7 / 10)].into_iter().filter(|one| i64::from(self.gone) >= one.0).map(|(late, strong)| {
            let own = (i64::from(self.gone) - late) * whole / (whole - late);
            let front = i64::from(EASE_LONG.at(own as i32)) * i64::from(REACH * 256) / whole;
            let off = (i64::from(far) - front).abs() * whole / i64::from(BUMP * 256);
            if off >= whole {
                return 0;
            }
            let (round, rest) = (whole - off * off / whole, whole - own);
            round * round / whole * strong / whole * ((rest + rest * rest / whole) / 2) / whole
        }).max()?;
        let alpha = (high * 255 * 8 / 5 / whole).min(255) as u32;
        (alpha > 2).then(|| (bright(i64::from(far) / 14, tint), alpha, (high * i64::from(HIGH * 256) / whole) as i32))
    }
}
/// Malt die Welle über den Strich, alles in echten Punkten. `rail` ist der ganze Strich, `knob` die Mitte des Knopfs, `fine` ein Punkt in 1/256.
pub fn draw(canvas: &mut Canvas, rail: &Rect, knob: i32, fine: i32, pose: &Pose, tint: Option<Color>) {
    if pose.run == Run::Still {
        return;
    }
    let mut canvas = canvas.real();
    let reach = (REACH + BUMP) * fine / 256;
    let more = HIGH * fine / 512 + 1;
    // An den runden Enden bliebe eine Ecke stehen.
    let area = Rect { left: (knob - reach).max(rail.left + rail.height() / 2), right: (knob + reach).min(rail.right - rail.height() / 2), top: rail.top - more, bottom: rail.bottom + more };
    let middle = (rail.top + rail.bottom) * 128;
    canvas.rows(&area, |y, first, row| for (x, pixel) in (first..).zip(row) {
        let Some((color, alpha, thick)) = pose.wave((x - knob) * 256 * 256 / fine.max(1), tint) else { continue };
        let half = rail.height() * 128 + thick * fine / 512;
        let cover = (half + 128 - (y * 256 + 128 - middle).abs()).clamp(0, 256) as u32;
        *pixel = mix(*pixel, color, alpha * cover / 255);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn touch() {
        let mut touch = Touch::default();
        assert!(touch.pose(0, false) == Pose { grip: 0, run: Run::Still, gone: 0 } && !touch.is_moving(0));
        touch.press(1000);
        assert!(touch.is_moving(1000) && touch.pose(1000, false).grip == 0 && touch.pose(1000 + GRIP / 4, false).grip > WHOLE / 2);
        assert!(touch.pose(1000 + GRIP, false).grip == WHOLE && !touch.is_moving(1000 + GRIP) && touch.pose(1000, true).grip == WHOLE);
        touch.release(LONG, -3);
        assert!(touch.pose(LONG, false).run == Run::Left && touch.is_moving(2 * LONG - 1) && !touch.is_moving(2 * LONG) && touch.pose(2 * LONG, false).run == Run::Still);
        // Ein gehaltenes Rad fängt nicht immer neu an, die andere Richtung schon.
        touch.step(LONG + 5, -1);
        assert!(touch.began == LONG);
        touch.step(LONG + 5, 1);
        assert!(touch.began == LONG + 5 && touch.run == Run::Right);
    }
    #[test]
    fn waves_fade() {
        let ends = (REACH + BUMP) * 256;
        let highest = |run, gone, from: i32, to: i32| (from..to).filter_map(|far| Pose { grip: 0, run, gone }.wave(far, None)).map(|wave| wave.2).max().unwrap_or(0);
        for (run, left, right) in [(Run::Click, true, true), (Run::Right, false, true), (Run::Left, true, false), (Run::Still, false, false)] {
            for gone in [WHOLE / 10, WHOLE / 3] {
                assert!((highest(run, gone, -ends, 0) > 0) == left && (highest(run, gone, 1, ends) > 0) == right, "{run:?} {gone}");
            }
            assert!(highest(run, WHOLE - 1, -ends, ends) == 0);
            assert!((0..WHOLE).step_by(64).all(|gone| [-ends, ends].iter().all(|&far| Pose { grip: 0, run, gone }.wave(far, None).is_none())));
        }
        assert!(highest(Run::Right, WHOLE / 10, 0, ends) > highest(Run::Right, WHOLE / 2, 0, ends) && highest(Run::Right, WHOLE / 2, 0, ends) > highest(Run::Right, WHOLE * 9 / 10, 0, ends));
        // Sie beginnt am Knopf.
        assert!(highest(Run::Right, 1, BUMP * 256 + 512, ends) == 0 && highest(Run::Right, 1, 0, BUMP * 256) > 0);
    }
}
