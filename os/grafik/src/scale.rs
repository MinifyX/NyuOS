// SPDX-License-Identifier: GPL-2.0-or-later
//! Umrechnung für feine Bildschirme.
//!
//! Programme und Fensterverwaltung rechnen immer in denselben Punkten. Erst beim Zeichnen werden daraus die echten des
//! Bildschirms, sonst wäre auf einem feinen alles winzig. Bei 100 % sind beide gleich.
use crate::Rect;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Scale(i32);
impl Default for Scale {
    fn default() -> Self {
        Scale::ONE
    }
}
impl Scale {
    pub const ONE: Scale = Scale(100);
    pub const STEPS: [i32; 7] = [100, 125, 150, 175, 200, 250, 300];

    pub const fn new(percent: i32) -> Self {
        Scale(if percent < 100 { 100 } else if percent > 300 { 300 } else { percent })
    }
    /// So viel Prozent davon. Für einzelne Zeichen, auch größer als jeder Bildschirm
    pub const fn part(self, percent: i32) -> Self {
        Scale(self.0 * percent / 100)
    }
    /// Verkleinert, für das Abbild eines ganzen Bildschirms
    pub const fn small(percent: i32) -> Self {
        Scale(if percent < 5 { 5 } else if percent > 300 { 300 } else { percent })
    }
    /// Bleibt auf einem Bildschirm mit so vielen echten Punkten genug Platz, um alles zu bedienen?
    pub const fn fits(self, screen: (i32, i32)) -> bool {
        self.0 == 100 || self.from(screen.0) >= 1000 && self.from(screen.1) >= 600
    }
    /// So groß wie gewünscht, aber nur, solange es auf diesen Bildschirm noch passt. Auch Größen zwischen den Stufen gelten.
    pub const fn limited(self, screen: (i32, i32)) -> Self {
        let mut percent = self.0;
        while !Scale(percent).fits(screen) {
            percent -= 1;
        }
        Scale(percent)
    }
    pub const fn percent(self) -> i32 {
        self.0
    }
    const fn times(self, value: i32, more: i64) -> i32 {
        let result = (value as i64 * self.0 as i64 + more).div_euclid(100);
        if result > i32::MAX as i64 { i32::MAX } else if result < i32::MIN as i64 { i32::MIN } else { result as i32 }
    }
    /// Erster echter Punkt zu einer Stelle. Was vorher aneinanderstieß, tut es auch danach, und ein Teil eines Bilds ist
    /// nie größer als das ganze: Deshalb immer aufgerundet.
    pub const fn to(self, value: i32) -> i32 {
        self.times(value, 99)
    }
    /// Stelle, zu der ein echter Punkt gehört
    pub const fn from(self, value: i32) -> i32 {
        (value as i64 * 100).div_euclid(self.0 as i64) as i32
    }
    /// So viele braucht es, um `value` echte zu bedecken.
    pub const fn covering(self, value: i32) -> i32 {
        self.from(value - 1) + 1
    }
    /// Größe einer Schrift oder dicken Linie, hängt nicht von der Stelle ab.
    pub const fn size(self, value: i32) -> i32 {
        self.times(value, 50)
    }
    /// Dicke eines dünnen Rands
    pub const fn line(self, value: i32) -> i32 {
        let result = self.times(value, 0);
        if result < 1 && value > 0 { 1 } else { result }
    }
    pub fn rect(self, area: &Rect) -> Rect {
        Rect::new(self.to(area.left), self.to(area.top), self.to(area.right), self.to(area.bottom))
    }
    /// Kleinstes Rechteck, das alle diese echten Punkte bedeckt
    pub fn around(self, area: &Rect) -> Rect {
        Rect::new(self.from(area.left), self.from(area.top), self.covering(area.right), self.covering(area.bottom))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_leave_enough_room() {
        assert_eq!([(1920, 1080), (1024, 768), (3840, 2160)].map(|screen| Scale::new(256).limited(screen).percent()), [180, 102, 256]);
        assert_eq!(Scale::new(130).limited((1920, 1080)).percent(), 130);
    }
    #[test]
    fn nothing_overlaps_or_gapes() {
        for scale in Scale::STEPS.into_iter().chain([101, 118, 130, 233]).map(Scale::new) {
            for at in -400..400 {
                assert!(scale.to(at) < scale.to(at + 1));
                (scale.to(at)..scale.to(at + 1)).for_each(|real| assert_eq!(scale.from(real), at));
                // Ein Bild ist nie kleiner als sein Platz auf dem Bildschirm.
                (0..50).for_each(|width| assert!(scale.to(at + width) - scale.to(at) <= scale.to(width)));
            }
            for real in 1..3000 {
                let logical = scale.covering(real);
                assert!(scale.to(logical) >= real && scale.to(logical - 1) < real);
            }
            let area = Rect::new(-7, 3, 11, 90);
            assert_eq!(scale.around(&scale.rect(&area)), area);
            assert_eq!(scale.to(i32::MAX), i32::MAX);
        }
        assert!((-50..50).all(|at| [Scale::ONE.to(at), Scale::ONE.from(at), Scale::ONE.size(at)] == [at; 3]));
    }
}
