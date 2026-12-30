// SPDX-License-Identifier: GPL-2.0-or-later
//! Der Weg vom Sperrbild zum Schreibtisch und zurück, siehe `BAR_UNLOCK`. Hier steht nur, was wann wo ist: Der Kernel zeichnet danach den
//! ganzen Bildschirm, die Einstellungen ihre kleinen Bilder.
//!
//! Jeder Teil hat seine eigene Bewegung. Kehrt der Weg um, geht jeder von dort weiter, wo er gerade ist.
use crate::{Color, logo::{REST_ARC, TURN}, swing::{Swing, Way}, GlassRing};
use nt::option::*;

/// Der ganze Weg, ein ganzer Punkt oder die eigene Größe, je nachdem, was gemeint ist
pub const ONE: i64 = 1 << 16;
/// Millisekunde, gerechnet wird in Mikrosekunden.
const MS: i64 = 1000;

pub const RING: usize = 0;
pub const START: usize = 1;
pub const FADE: usize = 2;
pub const SLIDE: usize = 3;
pub const PIECES: usize = 4;
/// So viele bewegen sich, danach kommt nur noch „Keine“.
pub const COUNT: usize = 5;

/// Teile, die sich einzeln bewegen. Die ersten vier gehören zum Anmelden, zu `LIST` zählt alles unter dem Feld.
pub const FACE: usize = 0;
pub const FIELD: usize = 1;
pub const LIST: usize = 2;
pub const CLOCK: usize = 3;
const GLASS: usize = 4;
const BACK: usize = 5;
const WINDOWS: usize = 6;
const BAR: usize = 7;
const LOGO: usize = 8;
const PARTS: usize = 9;

#[derive(Clone, Copy)]
enum Ease {
    /// Sanft an und sanft aus
    Soft,
    /// Bremst ab, stark, und noch stärker
    Quick,
    Out,
    Glide,
    /// Holt erst Luft und wird dann schnell
    Swell,
}
#[derive(Clone, Copy)]
enum Move {
    /// Dauer, Verlauf und wann es losgeht, in Millisekunden
    Curve(i64, Ease, i64),
    /// Tempo in Zehnteln je Sekunde, Dämpfung in Hundertsteln, und wann es losgeht
    Spring(i64, i64, i64),
}
use Ease::*;
use Move::{Curve as K, Spring as F};
const AT_ONCE: Move = K(1, Soft, 0);

/// Beide Richtungen, in der Reihenfolge von `BAR_UNLOCK`
const MOVES: [[[Move; PARTS]; 2]; COUNT] = [
    [[K(130, Quick, 20), K(130, Quick, 0), K(110, Quick, 0), K(150, Quick, 20), K(760, Swell, 110), K(260, Soft, 90), K(560, Out, 260), K(520, Out, 380), AT_ONCE],
        [AT_ONCE, AT_ONCE, AT_ONCE, K(240, Quick, 360), K(600, Out, 0), K(260, Soft, 290), K(300, Quick, 0), K(300, Quick, 0), AT_ONCE]],
    [[K(130, Quick, 20), K(130, Quick, 0), K(110, Quick, 0), K(150, Quick, 20), K(620, Soft, 260), K(360, Soft, 170), K(460, Out, 240), K(360, Out, 200), F(260, 42, 840)],
        [AT_ONCE, AT_ONCE, AT_ONCE, K(240, Quick, 330), K(560, Soft, 0), K(280, Soft, 80), K(180, Quick, 0), K(260, Quick, 60), K(60, Soft, 0)]],
    [[K(150, Quick, 0), K(150, Quick, 0), K(150, Quick, 0), K(190, Quick, 0), K(280, Soft, 0), K(300, Soft, 30), K(360, Out, 40), K(300, Soft, 0), AT_ONCE],
        [AT_ONCE, AT_ONCE, AT_ONCE, K(220, Soft, 60), K(240, Soft, 0), K(240, Soft, 0), K(200, Soft, 0), K(200, Soft, 0), AT_ONCE]],
    [[K(520, Glide, 0); PARTS], [K(400, Glide, 0); PARTS]],
    [[K(140, Quick, 70), K(140, Quick, 35), K(140, Quick, 0), K(170, Quick, 105), K(220, Quick, 120), K(280, Soft, 130), F(170, 70, 230), F(170, 68, 300), AT_ONCE],
        [AT_ONCE, AT_ONCE, AT_ONCE, K(200, Quick, 190), K(240, Quick, 140), K(220, Soft, 70), K(130, Quick, 30), K(130, Quick, 0), AT_ONCE]],
];

pub fn times(a: i64, b: i64) -> i64 {
    (a * b) >> 16
}
fn part(past: i64, long: i64) -> i64 {
    (past * ONE / long.max(1)).clamp(0, ONE)
}
fn soft(t: i64) -> i64 {
    times(times(t, t), 3 * ONE - 2 * t)
}
/// `x` hoch `parts` Zweiunddreißigstel, `x` von 0 bis `ONE`. Aus Wurzeln, denn Gleitkomma gibt es im Kernel nicht.
fn power(x: i64, parts: u32) -> i64 {
    let fine = |a: i64, b: i64| (a * b) >> 30;
    let x = x.clamp(0, ONE) << 14;
    let (mut all, mut root) = (1 << 30, x);
    for _ in 0..parts / 32 {
        all = fine(all, x);
    }
    for bit in [16, 8, 4, 2, 1] {
        root = ((root << 30) as u64).isqrt() as i64;
        if parts & bit != 0 {
            all = fine(all, root);
        }
    }
    all >> 14
}
impl Ease {
    fn at(self, t: i64) -> i64 {
        let rest = ONE - t;
        match self {
            Soft => soft(t),
            Quick => ONE - times(rest, rest),
            Out => ONE - power(rest, 128),
            Glide => ONE - power(ONE - power(t, 45), 102),
            Swell => {
                const TURNS: i64 = ONE * 35 / 100;
                if t < TURNS {
                    let t = t * ONE / TURNS;
                    return times(t, t) * 18 / 100;
                }
                ONE - power(ONE - (t - TURNS) * ONE / (ONE - TURNS), 70) * 82 / 100
            }
        }
    }
}
impl Move {
    /// Wie weit es nach dieser Zeit ist, eine Feder auch darüber hinaus, und ob es schon steht
    fn at(self, past: i64) -> (i64, bool) {
        match self {
            K(long, ease, wait) => (ease.at(part(past - wait * MS, long * MS)), past >= (wait + long) * MS),
            F(pace, damping, wait) => {
                let past = past - wait * MS;
                if past <= 0 {
                    return (0, false);
                }
                let mut swing = Swing::still(false);
                swing.send(true, Way::Spring(pace, damping), 0, 0);
                swing.advance(past as u64 * 1000);
                (i64::from(swing.part()) * ONE / 1024, !swing.is_moving())
            }
        }
    }
}

/// Wie schnell alles läuft, in Zwanzigsteln: 0 normal, 1 gemütlich, 2 flott, siehe `BAR_PACE`
pub fn pace(look: u32) -> i64 {
    match look & BAR_PACE {
        BAR_PACE_SLOW => 14,
        BAR_PACE_FAST => 29,
        _ => 20,
    }
}
/// Vergangene Nanosekunden in Mikrosekunden der Bewegung
pub fn paced(passed: u64, pace: i64) -> i64 {
    (passed / 1000).min(60_000_000) as i64 * pace / 20
}

/// Wo ein Bildschirm auf dem Weg gerade ist: 0 ist gesperrt, `ONE` der Schreibtisch.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Passage {
    kind: usize,
    opens: bool,
    from: [i64; PARTS],
    now: [i64; PARTS],
    done: bool,
}
/// Was auf dem Schreibtisch dazukommt
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Lay {
    /// Deckkraft bis 255
    pub alpha: u32,
    /// Größe, `ONE` ist die eigene
    pub scale: i64,
    /// So weit ist es noch von seinem Platz weg, in `ONE`steln eines Punkts im Entwurf (1080 hoch)
    pub away: i64,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct View {
    /// So weit ist das ganze Sperrbild nach oben geschoben, `ONE` ist die Höhe des Bildschirms.
    pub up: i64,
    /// Gesicht, Feld, Liste, Uhr: Deckkraft bis 255 und wie weit sie nach oben gerückt sind, in `ONE`steln eines Punkts im Entwurf
    pub pieces: [(u32, i64); 4],
    /// Wie stark der Schreibtisch über dem Sperrbild liegt, bis 255
    pub back: u32,
    pub windows: Lay,
    pub bar: Lay,
    /// Größe des Zeichens im Startknopf, 0: noch nicht da
    pub logo: i64,
}
/// Der Ring auf seinem Weg, in 1/256 echten Punkten
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Flight {
    pub center: (i64, i64),
    pub radius: i64,
    /// Halbe Dicke, siehe `GlassRing::thick`
    pub thick: i32,
    pub alpha: u32,
}
fn strength(part: i64) -> u32 {
    (part.clamp(0, ONE) * 255 / ONE) as u32
}
fn between(a: i64, b: i64, part: i64) -> i64 {
    a + times(b - a, part)
}
impl Passage {
    /// Ganz gesperrt oder ganz offen
    pub fn still(kind: usize, open: bool) -> Self {
        let now = [if open { ONE } else { 0 }; PARTS];
        Passage { kind: kind.min(COUNT - 1), opens: open, from: now, now, done: true }
    }
    /// Schickt alles los, von dort, wo es gerade ist.
    pub fn send(&mut self, opens: bool) {
        (self.opens, self.from, self.done) = (opens, self.now, false);
    }
    /// `past`: Mikrosekunden, seit es losging, siehe `paced`
    pub fn advance(&mut self, past: i64) {
        if self.done {
            return;
        }
        let goal = if self.opens { ONE } else { 0 };
        self.done = true;
        for ((now, from), way) in self.now.iter_mut().zip(self.from).zip(&MOVES[self.kind][usize::from(!self.opens)]) {
            let (part, there) = way.at(past);
            *now = if there { goal } else { between(from, goal, part) };
            self.done &= there;
        }
    }
    pub fn kind(&self) -> usize {
        self.kind
    }
    pub fn opens(&self) -> bool {
        self.opens
    }
    pub fn is_done(&self) -> bool {
        self.done
    }
    /// Der Schreibtisch erscheint nur im Kreis des Rings.
    pub fn has_hole(&self) -> bool {
        self.kind == RING && self.now[GLASS] < ONE
    }
    pub fn view(&self) -> View {
        let (kind, now) = (self.kind, &self.now);
        let own = Lay { alpha: 255, scale: ONE, away: 0 };
        if kind == SLIDE {
            return View { up: now[BACK], pieces: [(255, 0); 4], back: 255, windows: Lay { away: 70 * (ONE - now[WINDOWS]), ..own }, bar: own, logo: ONE };
        }
        let lifts = matches!(kind, FADE | PIECES);
        let (far, low) = match kind {
            PIECES => (93, 34),
            FADE => (98, 0),
            START => (98, 18),
            _ => (95, 18),
        };
        let (windows, bar) = (now[WINDOWS], now[BAR]);
        View {
            up: 0,
            pieces: core::array::from_fn(|i| (strength(ONE - now[i]), if lifts { 22 * now[i] } else { 0 })),
            back: strength(now[BACK]),
            windows: Lay {
                alpha: if matches!(kind, PIECES | START) { strength(windows * 13 / 10) } else { 255 },
                scale: (ONE * far + windows * (100 - far)) / 100,
                away: low * (ONE - windows),
            },
            bar: Lay { away: if kind == FADE { 0 } else { 92 * (ONE - bar) }, ..own },
            logo: match now[LOGO] {
                _ if kind != START => ONE,
                ..=0 => 0,
                part => (ONE * 55 + part * 45) / 100,
            },
        }
    }
    /// Der Ring. `goal` ist Mitte und Halbmesser des Zeichens im Startknopf, und `far`, wie groß er wird, bis nichts mehr von ihm zu sehen ist.
    pub fn ring(&self, ring: &GlassRing, goal: ((i32, i32), i32), far: i64) -> Flight {
        let part = self.now[GLASS];
        let fine = |value: i32| i64::from(value) * 256;
        let (center, radius) = ((fine(ring.center.0), fine(ring.center.1)), fine(ring.radius));
        let fades = strength(ONE - part);
        // Um das Profilbild ist er dünn, das Zeichen im Startknopf ist dick.
        let thicker = between(ring.thick.into(), GlassRing::THICK.into(), part) as i32;
        let thick = ring.thick;
        match self.kind {
            RING => Flight { thick: thicker, center, radius: between(radius, far * 256, part), alpha: strength((ONE - part) * 5) },
            START => {
                let ((x, y), size) = (goal.0, fine(goal.1));
                // Erst zur Seite und dann hinunter, und schneller klein als am Ziel.
                let down = times(times(part, part), ONE * 16 / 10 - part * 6 / 10);
                let center = (between(center.0, fine(x), part), between(center.1, fine(y), down));
                Flight { thick: thicker, center, radius: between(radius, size, ONE - power(ONE - part, 48)), alpha: strength((ONE - part) * 12) }
            }
            FADE => Flight { thick, center, radius: radius + times(radius, part) / 20, alpha: fades },
            PIECES => Flight { thick, center, radius: radius - times(radius, part) * 13 / 100, alpha: fades },
            _ => Flight { thick, center, radius, alpha: 255 },
        }
    }
}

/// Der bunte Bogen im Ring, ein voller Kreis ist `TURN`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Arc {
    pub from: i64,
    /// 0: Der Ring ist nur aus Glas.
    pub length: i64,
    pub hue: Hue,
}
/// Woher ein Punkt im Bogen seine Farbe hat
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hue {
    /// Auf dem Bogen liegen immer alle Farben, egal wie lang er ist.
    Spread,
    /// Jede Farbe hat im Ring ihren festen Platz, ein längerer Bogen zeigt mehr davon.
    Fixed,
    Only(Color),
}
impl Arc {
    pub const REST: Arc = Arc { from: REST_ARC.0, length: REST_ARC.1, hue: Hue::Spread };
    /// `by` dreht alles, `grown` zieht das vordere Ende einmal herum, `shrunk` holt danach das hintere nach.
    fn new(by: i64, grown: i64, shrunk: i64) -> Arc {
        let more = TURN - REST_ARC.1;
        Arc { from: (REST_ARC.0 + by + times(more, shrunk)).rem_euclid(TURN), length: REST_ARC.1 + times(more, grown - shrunk), hue: Hue::Spread }
    }
    /// So voll ist der Ring beim Tippen einer PIN, `part` von 1024. Er füllt sich von oben im Uhrzeigersinn.
    pub fn filled(part: i32, wrong: Option<Color>) -> Arc {
        Arc { from: 0, length: i64::from(part.clamp(0, 1024)) * TURN / 1024, hue: wrong.map_or(Hue::Fixed, Hue::Only) }
    }
    /// Ein Timer ist um: Der Bogen läuft andersherum voll und in derselben Bewegung wieder leer, immer weiter. `gone` sind Millisekunden.
    pub fn ending(gone: u64, colorful: Option<Color>) -> Arc {
        const LAP: i64 = 4400;
        let turn = (gone % LAP as u64) as i64 * TURN / LAP;
        let long = (4096 + crate::around(turn, 4096).1) * TURN / 8192;
        Arc { from: (-2 * turn - long / 2).rem_euclid(TURN), length: long, hue: colorful.map_or(Hue::Fixed, Hue::Only) }
    }
    /// Davon nur `part` von 1024, die Mitte bleibt, wo sie ist.
    pub fn shrunk(self, part: i32) -> Arc {
        let length = self.length * i64::from(part.clamp(0, 1024)) / 1024;
        Arc { from: (self.from + if self.length >= TURN { 0 } else { (self.length - length) / 2 }).rem_euclid(TURN), length, ..self }
    }
    /// Der ruhende Bogen verschwindet, `part` von 1024 ist noch da.
    pub fn fading(part: i32) -> Arc {
        Arc { length: REST_ARC.1 * i64::from(part.clamp(0, 1024)) / 1024, ..Self::REST }
    }
    /// So viele Farben liegen auf dem Bogen, mal 256. Fünf sind es in Ruhe, und alle sechs schließen den Kreis ohne Kante.
    pub(crate) fn colors(&self) -> i64 {
        let length = self.length.clamp(1, TURN);
        match self.hue {
            Hue::Fixed => length * (5 * 256 + (length - TURN * 4 / 5).max(0) * 5 * 256 / TURN) / TURN,
            _ => 5 * 256 + (length - REST_ARC.1).max(0) * 256 / (TURN - REST_ARC.1),
        }
    }
}
/// Grad in Teilen eines Kreises
const fn degrees(value: i64) -> i64 {
    value * TURN / 360
}
/// So weit läuft die Farbe in einer Sekunde, während geprüft wird.
const PACE: i64 = degrees(200);
const STARTS: i64 = 300 * MS;
/// Bewegung der Farbe. Das Glas steht, und das Tempo springt nie.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Turn {
    /// Es wird geprüft: Sie läuft an und immer weiter, bis der ganze Ring bunt ist.
    Waits,
    /// Danach läuft sie aus. `rests`: Am Ende liegt sie wieder an ihrem Platz, sonst bleibt der ganze Ring bunt.
    Leaves { waited: i64, from: i64, to: i64, speed: i64, long: i64, rests: bool },
    /// Beim Sperren kommt der Ring bunt an und wird wieder zu Glas.
    Locks { long: i64, grows: bool },
    /// Nach einer PIN ist er voll und wird auf dem Weg wieder zum Zeichen.
    Empties { long: i64 },
}
impl Turn {
    /// Wie weit sie beim Prüfen nach dieser Zeit ist, und wie schnell
    fn waits(past: i64) -> (i64, i64) {
        let t = part(past, STARTS);
        if t == ONE {
            return (PACE * STARTS / 2_000_000 + PACE * (past - STARTS) / 1_000_000, PACE);
        }
        let cube = times(times(t, t), t);
        (times(PACE * STARTS / 1_000_000, cube - times(cube, t) / 2), times(PACE, soft(t)))
    }
    /// `waited`: So lange hat sie sich schon beim Prüfen gedreht.
    pub fn leaves(waited: i64, kind: usize, pace: i64) -> Turn {
        Self::after(waited, if matches!(kind, RING | START) { 900 * MS } else { 560 * MS } * 20 / pace, kind == START)
    }
    /// Das Kennwort war falsch, sie läuft zurück an ihren Platz.
    pub fn returns(waited: i64) -> Turn {
        Self::after(waited, 900 * MS, true)
    }
    fn after(waited: i64, long: i64, rests: bool) -> Turn {
        let (from, speed) = Self::waits(waited);
        // Kürzer müsste sie zwischendurch zurück.
        let least = from + speed * long / 2_200_000;
        // `from` liegt beim Ruhen um die Länge des ruhenden Bogens zurück.
        let to = if rests { (least + degrees(60)).div_euclid(TURN) * TURN + TURN + REST_ARC.1 } else { least };
        Turn::Leaves { waited, from, to, speed, long, rests }
    }
    /// `None`: Der Ring bleibt voll, bis er weg ist.
    pub fn empties(kind: usize, pace: i64) -> Option<Turn> {
        (kind == START).then(|| Turn::Empties { long: 700 * MS * 20 / pace })
    }
    pub fn locks(kind: usize, pace: i64) -> Option<Turn> {
        match kind {
            RING => Some(Turn::Locks { long: 640 * MS * 20 / pace, grows: false }),
            START => Some(Turn::Locks { long: 600 * MS * 20 / pace, grows: true }),
            _ => None,
        }
    }
    pub fn is_done(&self, past: i64) -> bool {
        match *self {
            Turn::Waits => false,
            Turn::Leaves { long, .. } | Turn::Locks { long, .. } | Turn::Empties { long } => past >= long,
        }
    }
    /// `past` Mikrosekunden, seit diese Bewegung anfing
    pub fn arc(&self, past: i64) -> Arc {
        let grown = |past: i64| soft(part(past - 40 * MS, 640 * MS));
        match *self {
            Turn::Waits => Arc::new(Self::waits(past).0, grown(past), 0),
            Turn::Leaves { waited, from, to, speed, long, rests } => {
                let t = part(past, long);
                let (square, cube) = (times(t, t), times(times(t, t), t));
                let by = from + times(to - from, 3 * square - 2 * cube) + times(speed * (long / MS) / 1000, cube - 2 * square + t);
                Arc::new(by, grown(waited + past), if rests { soft(part(past - 230 * MS, long - 230 * MS)) } else { 0 })
            }
            Turn::Empties { long } => {
                // Voll fängt die Farbe oben an, am Ende liegt sie an ihrem Platz.
                let first = -REST_ARC.0;
                let t = soft(part(past, long));
                Arc::new(first + times((REST_ARC.1 - first).rem_euclid(TURN), t), ONE, t)
            }
            Turn::Locks { long, grows } => {
                let rest = ONE - part(past, long);
                let by = -degrees(330) - times(degrees(150), times(rest, rest));
                Arc::new(by, if grows { soft(part(past, 300 * MS)) } else { ONE }, soft(part(past - 200 * MS, long - 200 * MS)))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn real(value: i64) -> f64 {
        value as f64 / ONE as f64
    }
    /// Dieselben Verläufe wie im Entwurf, `uebergabe/entwuerfe/entsperren.html`
    #[test]
    fn eases_match_the_draft() {
        for i in 0..=1000 {
            let (t, x) = (f64::from(i) / 1000., i64::from(i) * ONE / 1000);
            let swell = if t < 0.35 { (t / 0.35).powi(2) * 0.18 } else { 0.18 + 0.82 * (1. - (1. - (t - 0.35) / 0.65).powf(2.2)) };
            let wanted = [t * t * (3. - 2. * t), 1. - (1. - t).powi(2), 1. - (1. - t).powi(4), 1. - (1. - t.powf(1.4)).powf(3.2), swell];
            for (n, (ease, wanted)) in [Soft, Quick, Out, Glide, Swell].into_iter().zip(wanted).enumerate() {
                assert!((real(ease.at(x)) - wanted).abs() < 0.012, "{n} bei {t}: {} statt {wanted}", real(ease.at(x)));
            }
        }
        for ease in [Soft, Quick, Out, Glide, Swell] {
            assert!(ease.at(0) == 0 && ease.at(ONE) == ONE);
        }
    }
    /// Jede Art kommt in beiden Richtungen an, und mitten darin umgekehrt springt nichts.
    #[test]
    fn arrives_and_turns_around() {
        let ring = GlassRing { center: (1325, 583), radius: 420, thick: GlassRing::THICK, arc: Arc::REST };
        for kind in 0..COUNT {
            let mut way = Passage::still(kind, false);
            let first = way.view();
            assert!(first.pieces == [(255, 0); 4] && first.up == 0 && (kind == SLIDE || first.back == 0));
            assert_eq!(way.ring(&ring, ((46, 1038), 15), 1720), Flight { center: (1325 * 256, 583 * 256), radius: 420 * 256, thick: 146, alpha: 255 }, "{kind}");
            for (opens, pause) in [(true, 300), (false, 90), (true, 5000), (false, 200), (true, 60), (false, 5000)] {
                let before = way;
                way.send(opens);
                way.advance(0);
                assert!((way.view().back, way.view().windows, way.ring(&ring, ((46, 1038), 15), 1720)) == (before.view().back, before.view().windows, before.ring(&ring, ((46, 1038), 15), 1720)), "{kind} springt");
                let mut last = way;
                for past in 1..=pause {
                    way.advance(past * MS);
                    for i in 0..PARTS {
                        // Was auf einmal da ist, hat niemand gesehen.
                        let jumps = matches!(MOVES[kind][usize::from(!opens)][i], K(1, ..));
                        assert!(jumps || (way.now[i] - last.now[i]).abs() < ONE / 30, "{kind} {opens} {i} bei {past}: {} {}", real(last.now[i]), real(way.now[i]));
                    }
                    last = way;
                }
                if pause == 5000 {
                    assert!(way.is_done() && way.now == [if opens { ONE } else { 0 }; PARTS], "{kind}");
                    let end = way.view();
                    if opens {
                        let own = Lay { alpha: 255, scale: ONE, away: 0 };
                        assert!((end.back, end.windows, end.bar, end.logo) == (255, own, own, ONE) && !way.has_hole(), "{kind}: {end:?}");
                        assert!(kind == SLIDE && end.up == ONE || way.ring(&ring, ((46, 1038), 15), 1720).alpha == 0 && end.pieces.iter().all(|piece| piece.0 == 0), "{kind}");
                    } else {
                        assert_eq!(end, first, "{kind}");
                    }
                }
            }
        }
    }
    #[test]
    fn lands_in_the_start_button() {
        let ring = GlassRing { center: (1325, 583), radius: 420, thick: GlassRing::THICK, arc: Arc::REST };
        let flight = Passage { now: [ONE; PARTS], ..Passage::still(START, true) }.ring(&ring, ((46, 1038), 15), 1720);
        assert_eq!((flight.center, flight.radius), ((46 * 256, 1038 * 256), 15 * 256));
    }
    /// Die Farbe wird nie ruckartig schneller, läuft nur vorwärts und ruht am Ende genau dort, wo sie immer liegt.
    #[test]
    fn color_turns_smoothly() {
        let ends = |arc: Arc| [arc.from, arc.from + arc.length];
        for waited in [0, 120, 350, 351, 777, 2500, 60_000] {
            for (n, turn) in [Turn::leaves(waited * MS, RING, 20), Turn::leaves(waited * MS, START, 20), Turn::leaves(waited * MS, FADE, 20), Turn::returns(waited * MS)].into_iter().enumerate() {
                assert_eq!(turn.arc(0), Turn::Waits.arc(waited * MS), "{n} nach {waited}: springt am Anfang");
                let (mut last, mut speeds) = (ends(turn.arc(0)), [None; 2]);
                let until = 1000;
                for past in 1..until {
                    let now = ends(turn.arc(past * MS));
                    for i in 0..2 {
                        // Kürzester Weg um den Kreis
                        let by = (now[i] - last[i] + TURN / 2).rem_euclid(TURN) - TURN / 2;
                        assert!(by >= -2, "{n} nach {waited}, bei {past}: Ende {i} läuft zurück, {by}");
                        assert!(speeds[i].is_none_or(|speed: i64| (speed - by).abs() < degrees(1) / 6), "{n} nach {waited}, bei {past}: ruckt, {speeds:?} {by}");
                        speeds[i] = Some(by);
                    }
                    last = now;
                }
                assert!(turn.is_done(900 * MS));
                let rest = turn.arc(900 * MS);
                if n % 2 == 1 {
                    assert!((rest.from - Arc::REST.from).abs() <= 2 && rest.length == Arc::REST.length, "{n} nach {waited}: {rest:?}");
                } else if n == 0 {
                    assert_eq!(rest.length, TURN);
                }
            }
        }
        for kind in [RING, START] {
            let turn = Turn::locks(kind, 20).unwrap();
            let rest = turn.arc(640 * MS);
            assert!((rest.from - Arc::REST.from).abs() <= 2 && rest.length == Arc::REST.length && turn.is_done(640 * MS));
        }
        assert_eq!(Turn::Waits.arc(0), Arc::REST);
    }
}
