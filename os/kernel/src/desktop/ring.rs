// SPDX-License-Identifier: GPL-2.0-or-later
//! Bewegung des Zeichens im Startknopf. Ein Druck dreht es eine Runde. Ab drei schnellen dreht der bunte Ring immer
//! schneller, ab sechs sprühen Funken. Hört man auf, läuft er aus und geht zurück in seine Lücke.
//!
//! Das Zeichen hängt an einer Feder: Gehalten bleibt es eingedrückt, losgelassen schwingt es zurück. `web/ring.js` macht es genauso.
//!
//! Gerechnet wird nur zwischen zwei Bildern, sonst passten Teilbilder nicht zusammen.
use crate::{random, time::{MILLISECOND, SECOND}};
use alloc::vec::Vec;
use grafik::{rainbow, Canvas, LogoPose, Rect, LOGO_TIME, TURN};

/// So lange dauert eine Runde.
const ROUND: u64 = 600 * MILLISECOND;
/// Kommt der nächste Druck eher, zählen beide zu einer Reihe.
const FAST: u64 = 450 * MILLISECOND;
/// Auch ein kurzer Tipp drückt sichtbar ein.
const LEAST: u64 = 70 * MILLISECOND;
/// Feder und Bremse beim Eindrücken und beim Loslassen
const SPRINGS: [[i64; 2]; 2] = [[2600, 95], [700, 24]];
/// Ganz eingedrückt, viel feiner als `LOGO_TIME`, damit nichts beim Runden stecken bleibt
const DEEP: i64 = 1 << 20;
const SPINS: u32 = 3;
const SPARKS: u32 = 6;
const MOST_SPARKS: usize = 160;
/// Tempo in Winkel je Sekunde: am Anfang, je Druck dazu, höchstens
const SPEED: [i64; 3] = [TURN, TURN * 45 / 100, TURN * 9 / 2];

struct Spin {
    phase: i64,
    speed: i64,
    /// Läuft aus: Anfang, Dauer, Winkel am Anfang und am Ende
    stop: Option<(u64, u64, i64, i64)>,
}
/// Maße in 1/256 Punkt ab der Mitte des Rings
struct Spark {
    place: (i64, i64),
    speed: (i64, i64),
    born: u64,
    life: u64,
    color: i64,
    /// Übrig von 256
    left: i64,
}

#[derive(Default)]
pub struct Ring {
    pub pose: LogoPose,
    /// Letzter Druck, wie viele es in dieser Reihe sind und wann zuletzt gerechnet wurde
    last: u64,
    count: u32,
    at: u64,
    /// So lange läuft die Runde schon.
    turned: Option<u64>,
    /// Druck während einer Runde: Sie läuft schneller zu Ende, danach kommt noch eine, oder ab der Hälfte dreht der Ring.
    more: Option<bool>,
    held: bool,
    depth: i64,
    speed: i64,
    spin: Option<Spin>,
    sparks: Vec<Spark>,
    moving: bool,
}
impl Ring {
    /// Liefert, ob das noch ein gewöhnlicher Druck ist und kein Trommeln.
    pub fn press(&mut self, now: u64, size: i32) -> bool {
        self.count = if self.count > 0 && now < self.last + FAST { self.count.saturating_add(1) } else { 1 };
        if !self.moving {
            self.at = now;
        }
        (self.last, self.moving) = (now, true);
        if self.count < SPINS {
            if self.turned.is_some() {
                self.more = Some(false);
            } else if self.spin.is_none() {
                self.turned = Some(0);
            }
        } else {
            match &mut self.spin {
                Some(spin) => (spin.speed, spin.stop) = ((spin.speed + SPEED[1]).min(SPEED[2]), None),
                None => {
                    self.turned.get_or_insert(0);
                    self.more = Some(true);
                }
            }
            if self.count >= SPARKS {
                self.burst(8, now, size);
            }
        }
        self.show();
        self.count < SPINS
    }
    /// Als wäre der letzte Druck eben erst gewesen, auch wenn das Zeichnen seitdem lange gedauert hat
    #[cfg(feature = "selftest")]
    pub fn hurry(&mut self) {
        self.last = crate::time::now();
    }
    /// Der Knopf der Maus ist unten geblieben.
    pub fn hold(&mut self) {
        self.held = true;
    }
    pub fn release(&mut self, now: u64) {
        if core::mem::take(&mut self.held) && !self.moving {
            (self.at, self.moving) = (now, true);
        }
    }
    fn is_down(&self, now: u64) -> bool {
        self.held || self.count > 0 && now < self.last + LEAST
    }
    /// Kleine Schritte, sonst schaukelt sich die Feder bei langsamen Bildern auf.
    fn swing(&mut self, now: u64, passed: i64) {
        let down = self.is_down(now);
        let ([pull, brake], goal) = if down { (SPRINGS[0], DEEP) } else { (SPRINGS[1], 0) };
        let mut left = passed / 1000;
        while left > 0 {
            let part = left.min(4000);
            self.speed += (pull * (goal - self.depth) - brake * self.speed) * part / 1_000_000;
            self.depth += self.speed * part / 1_000_000;
            left -= part;
        }
        if (self.depth - goal).abs() < DEEP / 500 && self.speed.abs() < DEEP / 20 {
            (self.depth, self.speed) = (goal, 0);
        }
    }
    /// Bringt eine Runde weiter.
    fn turn(&mut self, passed: u64) {
        let Some(before) = self.turned else { return };
        let after = before + if self.more.is_some() { passed * 9 / 5 } else { passed };
        self.turned = match self.more {
            // Bei der Hälfte ist der Ring ganz bunt, ab da kann er drehen.
            Some(true) if before < ROUND / 2 && after >= ROUND / 2 => {
                let speed = SPEED[0] + SPEED[1] * i64::from(self.count.clamp(SPINS, 20) - 2);
                (self.spin, self.more) = (Some(Spin { phase: 0, speed: speed.min(SPEED[2]), stop: None }), None);
                None
            }
            Some(spins) if after >= ROUND => {
                self.more = Some(true).filter(|_| spins);
                Some(0)
            }
            _ => Some(after).filter(|&after| after < ROUND),
        };
    }

    /// Rechnet bis `now` weiter. `false`, wenn alles ruht.
    pub fn step(&mut self, now: u64, size: i32) -> bool {
        if !self.moving {
            return false;
        }
        // Nach einer Pause des Rechners springt nichts.
        let passed = now.saturating_sub(self.at).min(50 * MILLISECOND) as i64;
        self.at = now;
        self.swing(now, passed);
        self.turn(passed as u64);
        let mut finished = false;
        if let Some(spin) = &mut self.spin {
            if let Some((start, time, from, to)) = spin.stop {
                let rest = 4096 - (now.saturating_sub(start).min(time) as i64 * 4096 / time as i64);
                spin.phase = to - (to - from) * rest / 4096 * rest / 4096 * rest / 4096;
                if rest == 0 || to - spin.phase < TURN / 250 {
                    // Weiter wie nach einem einzelnen Druck, ab dort, wo der Ring ganz bunt ist.
                    self.turned = Some(ROUND / 2);
                    self.spin = None;
                }
            } else {
                spin.phase = (spin.phase + spin.speed * passed / SECOND as i64) % (TURN << 20);
                if now > self.last + FAST {
                    // Es bremst sanft bis zur nächsten vollen Runde.
                    let to = ((spin.phase + spin.speed * 23 / 100) / TURN + 1) * TURN;
                    let time = 3 * (to - spin.phase) * SECOND as i64 / spin.speed;
                    spin.stop = Some((now, time as u64, spin.phase, to));
                    finished = self.count >= SPARKS;
                }
            }
        }
        if finished {
            self.burst(26, now, size);
        }
        for spark in &mut self.sparks {
            let by = |speed: i64| speed * passed / SECOND as i64;
            spark.speed.1 += by(25_000);
            spark.place = (spark.place.0 + by(spark.speed.0), spark.place.1 + by(spark.speed.1));
            spark.left = 256 - (now.saturating_sub(spark.born).min(spark.life) * 256 / spark.life) as i64;
        }
        self.sparks.retain(|spark| spark.left > 0);
        self.show();
        let settled = self.speed == 0 && self.depth == if self.held { DEEP } else { 0 };
        self.moving = self.spin.is_some() || self.turned.is_some() || !self.sparks.is_empty() || !settled;
        self.moving
    }
    fn show(&mut self) {
        self.pose = LogoPose {
            turn: self.turned.map_or(0, |time| (time * LOGO_TIME as u64 / ROUND) as i64),
            push: self.depth * LOGO_TIME / DEEP,
            whole: self.spin.as_ref().map(|spin| spin.phase % TURN),
            less: 0,
        };
    }

    /// Funken fliegen vom Ring nach außen. `size` ist seine Größe in Punkten.
    fn burst(&mut self, count: usize, now: u64, size: i32) {
        for _ in 0..count.min(MOST_SPARKS - self.sparks.len()) {
            let angle = random::below(TURN as u64) as i64;
            let speed = grafik::around(angle, 7_500 + random::below(12_500) as i64);
            self.sparks.push(Spark {
                place: grafik::around(angle, i64::from(size) * 88),
                speed: (speed.0, speed.1 - 3_400),
                born: now,
                life: 450 * MILLISECOND + random::below(400) * MILLISECOND,
                color: random::below(6 * 256) as i64,
                left: 256,
            });
        }
    }
    /// Was die Funken bedecken, `middle` ist die Mitte des Rings.
    pub fn area(&self, middle: (i32, i32)) -> Rect {
        self.sparks.iter().fold(Rect::default(), |all, spark| {
            let (x, y) = ((spark.place.0 / 256) as i32, (spark.place.1 / 256) as i32);
            all.join(&Rect::sized(middle.0 + x, middle.1 + y, 1, 1).grown(4))
        })
    }
    pub fn sparks_into(&self, canvas: &mut Canvas, middle: (i32, i32)) {
        for spark in &self.sparks {
            let place = (middle.0 * 256 + spark.place.0 as i32, middle.1 * 256 + spark.place.1 as i32);
            canvas.dot(place, 230 + spark.left as i32, rainbow(spark.color), (spark.left * 2).min(255) as u32);
        }
    }
    #[cfg(feature = "selftest")]
    pub fn sparks(&self) -> usize {
        self.sparks.len()
    }
}
