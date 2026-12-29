// SPDX-License-Identifier: GPL-2.0-or-later
//! Bewegung mit Schwung, ohne Gleitkomma. Gerechnet wird mit der Zeit, die wirklich vergangen ist, nicht mit Bildern.

/// Der ganze Weg. Ziele sind meistens 0 und `WHOLE`.
const WHOLE: i64 = 1 << 20;
const SECOND: i64 = 1_000_000_000;
const MILLISECOND: u64 = 1_000_000;
/// Feiner muss eine Feder nicht gerechnet werden.
const STEP: u64 = 2 * MILLISECOND;
/// Danach steht jede Bewegung.
const LONGEST: u64 = 4 * SECOND as u64;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Way {
    /// Tempo in Zehnteln je Sekunde, Dämpfung in Hundertsteln. Unter 100 schwingt sie über ihr Ziel und zurück.
    Spring(i64, i64),
    /// Bremst bis zum Ende ab, Dauer in Millisekunden
    Slowing(u64),
}
/// Eine Größe, die sich zwischen 0 und 1024 bewegt. Zeiten sind Nanosekunden.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Swing {
    now: i64,
    /// Weg je Sekunde
    speed: i64,
    goal: i64,
    way: Way,
    /// Wo und wann diese Bewegung anfing
    from: (i64, u64),
    /// Bis hierhin ist gerechnet.
    at: u64,
    /// Was danach kommt: Ziel, Bewegung und ab wann. Bis dahin läuft die alte weiter, so steht beim Umkehren nichts still.
    next: Option<(i64, Way, u64)>,
}
impl Swing {
    /// Steht an einem der beiden Enden.
    pub const fn still(there: bool) -> Self {
        let now = if there { WHOLE } else { 0 };
        Swing { now, speed: 0, goal: now, way: Way::Slowing(1), from: (now, 0), at: 0, next: None }
    }
    /// Schickt es nach `wait` Millisekunden los, mit dem Schwung, den es dann hat.
    pub fn send(&mut self, there: bool, way: Way, wait: u64, now: u64) {
        self.advance(now);
        self.next = Some((if there { WHOLE } else { 0 }, way, now + wait * MILLISECOND));
    }
    /// Zu irgendeiner Stelle von 0 bis 1024, den Schwung nimmt es mit. Ist es schon dorthin unterwegs, ändert sich nichts.
    pub fn aim(&mut self, part: i32, way: Way, now: u64) {
        let goal = i64::from(part) << 10;
        if self.next.is_none() && self.goal != goal {
            self.run(now);
            if matches!(way, Way::Slowing(_)) {
                self.speed = 0;
            }
            (self.goal, self.way, self.from) = (goal, way, (self.now, now));
        }
    }
    pub fn is_moving(&self) -> bool {
        self.next.is_some() || self.now != self.goal || self.speed != 0
    }
    /// Von 0 bis 1024, beim Überschwingen auch etwas darunter oder darüber
    pub fn part(&self) -> i32 {
        ((self.now + 512) >> 10) as i32
    }
    pub fn advance(&mut self, now: u64) {
        if let Some((goal, way, start)) = self.next.filter(|next| next.2 <= now) {
            self.run(start);
            if matches!(way, Way::Slowing(_)) {
                self.speed = 0;
            }
            (self.goal, self.way, self.from, self.next) = (goal, way, (self.now, start), None);
        }
        self.run(now);
    }
    fn run(&mut self, until: u64) {
        let mut left = until.saturating_sub(self.at);
        self.at = self.at.max(until);
        if self.now == self.goal && self.speed == 0 {
            return;
        }
        if left > LONGEST {
            return self.rest();
        }
        match self.way {
            Way::Slowing(time) => {
                let past = (self.at - self.from.1).min(time * MILLISECOND) as i64;
                let open = WHOLE - past * WHOLE / (time * MILLISECOND) as i64;
                self.now = self.goal - (self.goal - self.from.0) * open / WHOLE * open / WHOLE;
                if open == 0 {
                    self.rest();
                }
            }
            Way::Spring(pace, damping) => while left > 0 {
                let time = left.min(STEP) as i64;
                left -= time as u64;
                let pull = (self.goal - self.now) * pace * pace / 100 - self.speed * 2 * damping * pace / 1000;
                self.speed += pull * time / SECOND;
                self.now += self.speed * time / SECOND;
                // Näher, als man sieht, und fast ohne Schwung
                if (self.goal - self.now).abs() < WHOLE / 2500 && self.speed.abs() < WHOLE / 250 {
                    return self.rest();
                }
            }
        }
    }
    fn rest(&mut self) {
        (self.now, self.speed) = (self.goal, 0);
    }
    /// Sofort ans Ziel
    pub fn finish(&mut self) {
        if let Some((goal, ..)) = self.next.take() {
            self.goal = goal;
        }
        self.rest();
    }
}

/// Wackelt kurz nach links und rechts, `past` Millisekunden nach dem Anstoß. `None`: vorbei
pub fn shake(past: u64, width: i64) -> Option<i32> {
    const ROUND: i64 = 105;
    if past >= 640 {
        return None;
    }
    // Klingt mit 150 Millisekunden ab.
    let strength = (0..past).fold(WHOLE, |strength, _| strength - strength / 150);
    let side = crate::around(past as i64 % ROUND * crate::TURN / ROUND, 4096).0;
    let moved = width * strength * side;
    Some(((moved + moved.signum() * (WHOLE * 2048)) / (WHOLE * 4096)) as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Kommt die nächste Ziffer, bevor die Feder steht, geht es im selben Zug weiter.
    #[test]
    fn aims_without_a_stop() {
        let mut swing = Swing::still(false);
        let (mut last, mut fastest) = (0, 0);
        for past in 0..2000u64 {
            let now = START + past * MILLISECOND;
            swing.aim(256 * (past / 150 + 1).min(4) as i32, Way::Spring(100, 100), now);
            swing.advance(now);
            assert!(swing.part() >= last && swing.part() <= 1024 && swing.part() - last < 12, "{past}: {last} {}", swing.part());
            assert!(!(100..600).contains(&past) || swing.speed > 0, "Bleibt bei {past} stehen");
            (last, fastest) = (swing.part(), fastest.max(swing.part() - last));
        }
        assert!(last == 1024 && fastest > 1 && !swing.is_moving());
    }

    const START: u64 = 77 * SECOND as u64;
    /// So rechnet der Entwurf: Feder in Schritten von 2 Millisekunden.
    fn wanted(way: Way, past: f64) -> f64 {
        match way {
            Way::Slowing(time) => 1.0 - (1.0 - (past / time as f64).min(1.0)).powi(2),
            Way::Spring(pace, damping) => {
                let (w, z) = (pace as f64 / 10.0, damping as f64 / 100.0);
                let (mut x, mut v) = (0.0, 0.0);
                let mut left = past;
                while left > 0.0 {
                    let time = left.min(2.0) / 1000.0;
                    left -= 2.0;
                    v += (w * w * (1.0 - x) - 2.0 * z * w * v) * time;
                    x += v * time;
                }
                x
            }
        }
    }
    #[test]
    fn moves_like_the_draft() {
        for (way, wait) in [(Way::Spring(145, 70), 0), (Way::Spring(115, 64), 60), (Way::Spring(160, 62), 275), (Way::Slowing(320), 40), (Way::Slowing(110), 0)] {
            for frame in [2, 16, 50] {
                let mut swing = Swing::still(false);
                swing.send(true, way, wait, START);
                let mut most = 0;
                for past in (0..2000).step_by(frame) {
                    swing.advance(START + past * MILLISECOND);
                    let there = wanted(way, past.saturating_sub(wait) as f64) * 1024.0;
                    assert!((f64::from(swing.part()) - there).abs() < 3.0, "{way:?} nach {past}: {} statt {there}", swing.part());
                    most = most.max(swing.part());
                }
                assert!(!swing.is_moving() && swing.part() == 1024);
                assert_eq!(most > 1030, matches!(way, Way::Spring(..)), "{way:?}: {most}");
            }
        }
    }
    #[test]
    fn turns_around_without_a_jump() {
        let (open, close) = (Way::Spring(145, 70), Way::Spring(145, 72));
        for turn in (10..900).step_by(10) {
            let mut swing = Swing::still(false);
            swing.send(true, open, 0, START);
            let (mut last, mut speed, mut there) = (0, 0, true);
            for past in 0..4000 {
                if past % turn == 0 && past > 0 && past < 2000 {
                    there = !there;
                    swing.send(there, if there { open } else { close }, if there { 0 } else { 90 }, START + past * MILLISECOND);
                }
                swing.advance(START + past * MILLISECOND);
                // In einer Millisekunde ändern sich weder Stelle noch Tempo spürbar.
                assert!((swing.now - last).abs() < WHOLE / 50 && (swing.speed - speed).abs() < WHOLE, "Sprung nach {past} bei {turn}");
                (last, speed) = (swing.now, swing.speed);
            }
            assert!(!swing.is_moving() && swing.part() == if there { 1024 } else { 0 });
        }
    }
    #[test]
    fn long_pauses_and_finish() {
        let mut swing = Swing::still(false);
        swing.send(true, Way::Spring(145, 70), 100, START);
        swing.advance(START + 3600 * SECOND as u64);
        assert!(!swing.is_moving() && swing.part() == 1024);
        swing.send(false, Way::Slowing(110), 60, START + 3601 * SECOND as u64);
        assert!(swing.is_moving());
        swing.finish();
        assert_eq!((swing.is_moving(), swing.part()), (false, 0));
    }
    #[test]
    fn shakes_and_calms_down() {
        for past in 0..640 {
            let t = past as f64;
            let there = 12.0 * (-t / 150.0).exp() * (core::f64::consts::TAU * t / 105.0).sin();
            assert!((f64::from(shake(past, 12).unwrap()) - there).abs() < 0.8, "{past}");
        }
        assert_eq!(shake(640, 12), None);
    }
}
