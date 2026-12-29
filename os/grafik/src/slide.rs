// SPDX-License-Identifier: GPL-2.0-or-later
//! Schieberegler, überall gleich: Der Strich ist zähes Wasser. Der Knopf schiebt eine Welle vor sich her, und losgelassen läuft sie dorthin weiter,
//! wohin er geschoben wurde, je weiter, desto kräftiger. Nur angeklickt laufen kleine Ringe nach beiden Seiten. Gehalten wird der Knopf zur Linse.
//!
//! Hier steht nur, wie es wann aussieht. Zeiten kommen von außen und zählen in Nanosekunden, Stellen in 1/256 Punkten ab dem Anfang des Strichs.
use crate::{logo::length, mix, motion::{Curve, WHOLE}, pointer::rainbow, Canvas, Color, Rect};
use alloc::{vec, vec::Vec};

const MILLISECOND: u64 = 1_000_000;
/// So weit bleibt die Mitte des Knopfs von beiden Enden weg.
pub const EDGE: i32 = 17;
/// Dicke des Strichs
pub const LINE: i32 = 7;
/// Halbe Größe des Knopfs. Wer dort hineingreift, verschiebt ihn nicht.
pub const HALF: (i32, i32) = (15, 9);
/// So viel wächst er gehalten, auf jeder Seite.
const GROWN: (i32, i32) = (5, 3);
/// Vom Klick auf den Strich, bis der Knopf dort ist: schnell los, sanft ans Ziel
const GLIDE: u64 = 420 * MILLISECOND;
const EASE: Curve = Curve([160, 1000, 300, 1000]);
/// Einmal rund um den Farbkreis
const CIRCLE: i64 = 6 * 256;

// Das Wasser: eine Zelle alle zwei Punkte, 240 Schritte in der Sekunde. Höhen zählen in 1/65536.
const CELL: i64 = 2;
const RATE: i64 = 240;
/// So schnell läuft eine Welle, in Punkten je Sekunde.
const SPEED: i64 = 210;
const ONE: i64 = 1 << 16;
/// Darunter ist nichts mehr zu sehen.
const FLAT: i64 = ONE / 80;
/// Nach einer langen Pause rechnet es höchstens so viel nach.
const MOST: u64 = RATE as u64 * 2;

/// Glockenkurve, `far` in 1/256 Breiten, das Ergebnis bis `ONE`
fn bell(far: i64) -> i64 {
    let rest = ONE - far * far / 16;
    if far.abs() >= 1024 {
        return 0;
    }
    (0..3).fold(rest, |value, _| value * value / ONE)
}
/// Weich von 0 bis `ONE`
fn soft(value: i64) -> i64 {
    let value = value.clamp(0, ONE);
    value * value / ONE * (3 * ONE - 2 * value) / ONE
}
/// Mischt nach der Helligkeit fürs Auge, sonst liegt zwischen zwei bunten Farben ein schmutziges Grau.
fn blend(under: Color, over: Color, amount: i64) -> Color {
    let amount = amount.clamp(0, ONE);
    if amount == 0 || amount == ONE {
        return if amount == 0 { under } else { over };
    }
    [16, 8, 0].iter().fold(0, |all, &shift| {
        let part = |color: Color| i64::from(color >> shift & 0xff).pow(2);
        let both = (part(under) * (ONE - amount) + part(over) * amount) / ONE;
        all | u32::min((both as u64).isqrt() as u32, 255) << shift
    })
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ink {
    /// Bunt bis zum Knopf. Wer eine eigene Farbe gewählt hat, bekommt die.
    Bright(Option<Color>),
    One(Color),
}
impl Ink {
    fn at(self, x: i32, knob: i32) -> Color {
        match self {
            Ink::Bright(None) => rainbow(i64::from(x.clamp(0, knob)) * 5 * 256 / i64::from(knob.max(1))),
            Ink::Bright(Some(color)) | Ink::One(color) => color,
        }
    }
    /// Die Welle beginnt in der Farbe des Knopfs und geht von dort durch den Kreis.
    fn start(self) -> i64 {
        let Ink::One(color) = self else { return 5 * 256 };
        let part = |color: Color, shift: u32| i64::from(color >> shift & 0xff);
        // Nur der Ton zählt, nicht wie hell oder kräftig er ist.
        let tone = |color: Color| {
            let all = [16, 8, 0].map(|shift| part(color, shift));
            let (low, high) = (all.into_iter().min().unwrap_or(0), all.into_iter().max().unwrap_or(0));
            all.map(|one| (one - low) * 256 / (high - low).max(1))
        };
        let own = tone(color);
        (0..CIRCLE).step_by(64).min_by_key(|&at| tone(rainbow(at)).iter().zip(own).map(|(a, b)| (a - b) * (a - b)).sum::<i64>()).unwrap_or(0)
    }
    fn wave(self, place: i64) -> Color {
        let Ink::Bright(Some(tint)) = self else { return rainbow(place) };
        let place = (place - self.start()).rem_euclid(CIRCLE);
        mix(tint, 0xffffff, (place.min(CIRCLE - place) * 160 / (CIRCLE / 2)) as u32)
    }
}
/// Farben eines Reglers
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Skin {
    pub ink: Ink,
    /// Der Strich hinter dem Knopf und wie deckend er ist
    pub empty: (Color, u32),
    pub body: Color,
}

/// Ein Regler und was mit ihm zuletzt geschah
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Slide {
    /// Höhe und Geschwindigkeit je Zelle, leer bei ruhigem Wasser
    cells: Vec<(i64, i64)>,
    /// Hier steht der Knopf gerade.
    place: i32,
    glide: Option<(i32, u64)>,
    held: bool,
    /// So fest ist er gepackt, bis `ONE`, und so schnell schiebt es ihn gerade zusammen.
    grip: i64,
    squeeze: i64,
    /// Losgelassen, so weit wurde geschoben, in Tausendsteln. Die Welle läuft los, sobald der Knopf angekommen ist.
    due: Option<i32>,
    last: u64,
}
impl Slide {
    /// Ruht an dieser Stelle.
    pub fn at(place: i32) -> Slide {
        Slide { place, ..Slide::default() }
    }
    pub fn place(&self) -> i32 {
        self.place
    }
    pub fn is_held(&self) -> bool {
        self.held
    }
    fn wake(&mut self, now: u64) {
        if !self.is_moving() {
            self.last = now;
        }
    }
    /// Angefasst. Neben dem Knopf fährt er erst dorthin.
    pub fn press(&mut self, now: u64, beside: bool) {
        self.wake(now);
        (self.held, self.due) = (true, None);
        if beside {
            self.glide = Some((self.place, now));
        }
    }
    pub fn release(&mut self, now: u64, change: i32) {
        self.wake(now);
        (self.held, self.due) = (false, Some(change));
    }
    /// Mit Rad oder Tasten
    pub fn step(&mut self, now: u64, change: i32) {
        self.wake(now);
        (self.glide, self.due) = (Some((self.place, now)), Some(change));
    }
    pub fn is_moving(&self) -> bool {
        let grip = if self.held { ONE } else { 0 };
        self.glide.is_some() || self.due.is_some() || !self.cells.is_empty() || self.grip != grip || self.squeeze != 0
    }
    /// Rechnet bis `now` weiter. Der Knopf will nach `to`, der Strich ist so viele Punkte lang. Bei weniger Bewegung springt er, und das Wasser bleibt glatt.
    /// Liefert, ob es danach anders aussieht.
    pub fn advance(&mut self, now: u64, to: i32, width: i32, calm: bool) -> bool {
        if calm {
            let new = Slide { held: self.held, grip: if self.held { ONE } else { 0 }, last: now, ..Slide::at(to) };
            let changed = *self != Slide { last: self.last, ..new.clone() };
            *self = new;
            return changed;
        }
        let old = self.place;
        if let Some((from, began)) = self.glide {
            let part = EASE.at((now.saturating_sub(began).min(GLIDE) * WHOLE as u64 / GLIDE) as i32);
            self.place = to + (i64::from(from - to) * i64::from(WHOLE - part) / i64::from(WHOLE)) as i32;
            if part >= WHOLE {
                self.glide = None;
            }
        } else {
            self.place = to;
        }
        let steps = (now.saturating_sub(self.last) * RATE as u64 / 1_000_000_000).min(MOST);
        if steps == MOST { self.last = now } else { self.last += steps * 1_000_000_000 / RATE as u64 }
        if !self.is_moving() && self.place == old {
            return false;
        }
        let count = (width.max(2) as usize) / CELL as usize + 1;
        let moved = i64::from(self.place - old);
        if self.cells.len() != count && (moved != 0 || self.due.is_some()) {
            self.cells = vec![(0, 0); count];
        }
        if moved != 0 {
            self.push(moved);
        }
        if let Some(change) = self.due.filter(|_| !self.held && (self.place - to).abs() < 128) {
            self.due = None;
            self.let_go(change);
        }
        // Zusammengeschoben wird er, solange er schnell ist: ein Zehntel bei 420 Punkten in der Sekunde.
        let wanted = moved * ONE / 256 * RATE / steps.max(1) as i64 / 4200;
        for _ in 0..steps {
            self.flow();
            self.grip += ((if self.held { ONE } else { 0 }) - self.grip) * 18 / RATE;
            self.squeeze += (wanted.clamp(-ONE / 6, ONE / 6) - self.squeeze) * 11 / RATE;
        }
        // Der letzte Rest käme durch das Runden nie an.
        if (self.grip - if self.held { ONE } else { 0 }).abs() < ONE / 128 {
            self.grip = if self.held { ONE } else { 0 };
        }
        if moved == 0 && self.squeeze.abs() < ONE / 200 {
            self.squeeze = 0;
        }
        if !self.held && self.due.is_none() && moved == 0 && self.cells.iter().all(|&(high, fast)| high.abs() < FLAT && fast.abs() < FLAT * 20) {
            self.cells = Vec::new();
        }
        true
    }
    /// Der Knopf schiebt Wasser vor sich her, dahinter fehlt es.
    fn push(&mut self, moved: i64) {
        const WIDE: i64 = 15;
        let middle = i64::from(self.place);
        for (cell, i) in self.cells.iter_mut().zip(0..) {
            let far = (i * CELL * 256 - middle) / WIDE;
            // 0,019 mal Wurzel aus e
            cell.0 += bell(far) * far / 256 * moved / 256 * 31 / 1000;
        }
    }
    /// Die Bugwelle läuft weiter, oder ein Tropfen fällt hinein.
    fn let_go(&mut self, change: i32) {
        let strong = if change == 0 { ONE * 36 / 100 } else {
            ONE * 16 / 100 + ((i64::from(change).abs().min(1000) * ONE / 1000 * ONE) as u64).isqrt() as i64 * 8 / 10
        };
        let (wide, middle) = (13 * 256 + strong * 7 / 256, i64::from(self.place));
        for (cell, i) in self.cells.iter_mut().zip(0..) {
            let far = (i * CELL * 256 - middle) * 256 / wide;
            let high = strong * bell(far) / ONE;
            cell.0 += high;
            cell.1 += i64::from(change.signum()) * SPEED * high * far / wide;
        }
    }
    /// Ein Schritt der gedämpften Wellengleichung
    fn flow(&mut self) {
        let last = self.cells.len() as i64 - 1;
        // Zum Ende hin läuft die Welle aus, statt zurückzukommen.
        let end = |i: i64| (14 - i.min(last - i)).max(0);
        let Some(&first) = self.cells.first() else { return };
        let (mut before, mut before_high) = (first, first.0);
        for i in 0..self.cells.len() {
            let own = self.cells[i];
            let next = self.cells.get(i + 1).copied().unwrap_or(own);
            // Zäh wie Seide: Nachbarn nehmen einander mit, kurze Kräusel verschwinden.
            let fast = own.1 + (before_high + next.0 - 2 * own.0) * SPEED * SPEED / (CELL * CELL * RATE) + (before.1 + next.1 - 2 * own.1) / 5;
            self.cells[i].1 = fast - fast * (34 * 14 + 400 * end(i as i64)) / (10 * 14 * RATE);
            (before, before_high) = (own, own.0);
        }
        for (cell, i) in self.cells.iter_mut().zip(0..) {
            let high = cell.0 + cell.1 / RATE;
            cell.0 = high - high * (11 * 14 + 160 * end(i)) / (10 * 14 * RATE);
        }
    }
    /// So hoch steht das Wasser, höchstens `ONE`. Täler sind kaum zu sehen.
    fn high(&self, x: i32) -> i64 {
        if self.cells.is_empty() {
            return 0;
        }
        let (cell, rest) = ((x.max(0) / (CELL as i32 * 256)) as usize, i64::from(x.max(0)) % (CELL * 256));
        let read = |at: usize| self.cells.get(at).or(self.cells.last()).map_or(0, |cell| cell.0);
        let high = ((read(cell) * (CELL * 256 - rest) + read(cell + 1) * rest) / (CELL * 256)).clamp(-3 * ONE, 3 * ONE);
        let square = high * high / ONE;
        let high = high * (27 * ONE + square) / (27 * ONE + 9 * square);
        if high < 0 { high / 5 } else { high }
    }
    /// So stark ist es dort gefärbt. Farbe bekommen nur die Berge.
    fn bright(&self, x: i32) -> i64 {
        soft((self.high(x) - ONE * 3 / 100) * 22 / 10)
    }
}
/// Alles, was ein Regler übermalt, dessen Strich diese Fläche in der Länge füllt und in ihrer Mitte liegt
pub fn room(area: &Rect) -> Rect {
    let middle = (area.top + area.bottom) / 2;
    Rect { left: area.left - 16, right: area.right + 16, top: middle - 22, bottom: middle + 28 }
}
/// Abstand zum Rand einer Pille mit diesen halben Maßen, innen kleiner als 0
fn away(x: i64, y: i64, half: (i64, i64)) -> i64 {
    length((x.abs() - (half.0 - half.1)).max(0), y) - half.1
}
/// Malt ihn. Der Strich füllt `area` in der Länge und liegt in der Mitte.
pub fn draw(canvas: &mut Canvas, area: &Rect, slide: &Slide, skin: &Skin) {
    let scale = canvas.scale();
    let (place, all) = (scale.rect(area), scale.rect(&room(area)));
    // Ab hier zählt alles in 1/256 Punkten, nur an den Kanten kommt es auf die echten an.
    let fine = i64::from(scale.percent());
    let point = |real: i64| real * 100 / fine;
    let cover = |outside: i64| (128 - outside * fine / 100).clamp(0, 256) as u32;
    let width = point(i64::from(place.width()) * 256) as i32;
    let (knob, half_line) = (slide.place, i64::from(LINE) * 128);
    let mut canvas = canvas.real();
    let shown = canvas.visible().meet(&all);
    if shown.is_empty() {
        return;
    }
    let start = skin.ink.start();
    let own = skin.ink.at(knob, knob);
    let wave = |x: i32| skin.ink.wave(start + i64::from((x - knob).abs() / 24));
    // Der Übergang von voll zu leer ist weich, wie ein Wasserrand am Glas.
    let full = |x: i32| (i64::from(knob - x) * ONE / (9 * 256) + ONE / 2).clamp(0, ONE);
    let thick = |x: i32| {
        let end = i64::from(x.min(width - x));
        let round = if end <= 0 { 0 } else if end < half_line { ((half_line * half_line - (half_line - end).pow(2)) as u64).isqrt() as i64 } else { half_line };
        round + ((end - 3 * 256) * ONE / (18 * 256)).clamp(0, ONE) * slide.high(x) / ONE * 32 * 256 / 10 / ONE
    };
    let column = |x: i32| {
        let (full, bright) = (full(x), slide.bright(x));
        let color = if full > 0 { blend(skin.ink.at(x, knob), wave(x), bright) } else { wave(x) };
        (thick(x), i64::from(skin.empty.1) * (ONE - full) / ONE, color, full + (ONE - full) * bright / ONE)
    };
    let glass = (slide.grip * 16 / 10).min(ONE);
    let flat = slide.squeeze.abs();
    let half = ((i64::from(HALF.0) * 256 + i64::from(GROWN.0) * slide.grip / 256) * (ONE + flat) / ONE,
        (i64::from(HALF.1) * 256 + i64::from(GROWN.1) * slide.grip / 256) * (ONE - flat / 2) / ONE);
    // Die Linse: in der Mitte ruhig vergrößert, erst auf den letzten Punkten biegt sich alles zur Kante hin.
    let ground = mix(skin.body, skin.empty.0, 38);
    let lens = |x: i32| {
        let off = i64::from(x - knob);
        let side = (off * ONE / half.0).clamp(-ONE, ONE);
        let side = side * side / ONE * side / ONE * side / ONE;
        let through = knob + (off * (72 * ONE + 28 * side) / (100 * ONE)) as i32;
        let color = blend(ground, skin.ink.at(through, knob), full(through));
        (thick(through) * (17 * ONE - 7 * side) / (10 * ONE), blend(color, wave(through), slide.bright(through)))
    };
    // Der Rand nimmt die Farbe auf, die unter ihm liegt.
    let sides = [mix(skin.ink.at(knob - half.0 as i32, knob), skin.body, 26), mix(own, skin.body, 64),
        mix(blend(own, wave(knob + half.0 as i32), slide.bright(knob + half.0 as i32)), skin.body, 90)];
    let edge = |x: i64| {
        let at = ((x + half.0) * ONE / (2 * half.0)).clamp(0, ONE);
        let (from, to, part) = if at < ONE / 2 { ((sides[0], 191), (sides[1], 153), at * 2) } else { ((sides[1], 153), (sides[2], 128), at * 2 - ONE) };
        (blend(from.0, to.0, part), (from.1 * (ONE - part) + to.1 * part) / ONE)
    };
    let stand = |real: i32, from: i64| point(i64::from(real) * 256 + 128 - from) as i32;
    let left = i64::from(place.left) * 256;
    let columns: Vec<_> = (shown.left..shown.right).map(|x| {
        let x = stand(x, left);
        let near = i64::from(x - knob).abs() < half.0 + 256;
        (x, column(x), if near && glass > 0 { lens(x) } else { (0, 0) })
    }).collect();
    let middle = i64::from(place.top + place.bottom) * 128;
    // Schatten: Versatz, Weite und Deckkraft. Einer liegt eng an, der andere weich darunter.
    let dark = mix(0x2c225c, own, 76);
    let shadows = [(128, 384, 41), (3 * 256 + 2 * slide.grip / 256, 13 * 256 + 5 * slide.grip / 256, 61)];
    canvas.rows(&shown, |y, first, row| {
        let y = i64::from(stand(y, middle));
        for (pixel, &(x, (thick, empty, color, strong), seen)) in row.iter_mut().zip(&columns[(first - shown.left) as usize..]) {
            if x >= 0 && x < width {
                let line = i64::from(cover(y.abs() - thick));
                if line > 0 {
                    *pixel = mix(*pixel, skin.empty.0, (empty * line / 256) as u32);
                    *pixel = mix(*pixel, color, (strong * 255 / ONE * line / 256) as u32);
                }
            }
            let x = i64::from(x - knob);
            if x.abs() > half.0 + 14 * 256 {
                continue;
            }
            let outside = away(x, y, half);
            let body = cover(outside);
            if body < 256 {
                for (down, wide, alpha) in shadows {
                    let far = away(x, y - down, half);
                    *pixel = mix(*pixel, dark, (soft(ONE / 2 - far * ONE / wide) * alpha / ONE) as u32);
                }
            }
            if body == 0 {
                continue;
            }
            let mut inside = skin.body;
            if glass > 0 {
                inside = mix(inside, seen.1, (u32::min(cover(y.abs() - seen.0), 255) * (glass * 255 / ONE) as u32) / 255);
                // Unten innen ein weicher Schatten, wie bei einem Tropfen auf einem Blatt
                let far = away(x, y + 384, half);
                inside = mix(inside, mix(0x2c225c, own, 140), (soft(ONE / 2 + far * ONE / (8 * 256)) * 77 / ONE * glass / ONE) as u32);
            }
            // Eine einzige Linie, genau auf der Kante
            let (color, alpha) = edge(x);
            inside = mix(inside, color, (i64::from(cover((outside + 128).abs() - 128)) * alpha / 256) as u32);
            *pixel = mix(*pixel, inside, body.min(255));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    const WIDTH: i32 = 280;

    /// Höchste Stelle links und rechts vom Knopf
    fn highest(slide: &Slide) -> (i64, i64) {
        let most = |from: i32, to: i32| (from..to).map(|x| slide.high(x * 256)).max().unwrap_or(0);
        let knob = slide.place / 256;
        (most(0, knob - 20), most(knob + 20, WIDTH))
    }
    /// Schiebt wie eine Hand, in 60 Bildern je Sekunde.
    fn drag(from: i32, to: i32, frames: i32) -> (Slide, u64) {
        let (mut slide, mut now) = (Slide::at(from * 256), 1000);
        slide.press(now, false);
        for i in 1..=frames {
            now += 1_000_000_000 / 60;
            slide.advance(now, (from + (to - from) * i / frames) * 256, WIDTH, false);
        }
        slide.release(now, (to - from) * 1000 / WIDTH);
        (slide, now)
    }
    fn run(slide: &mut Slide, now: &mut u64, milliseconds: u64) {
        let (to, end) = (slide.place, *now + milliseconds * MILLISECOND);
        while *now < end {
            *now += 1_000_000_000 / 60;
            slide.advance(*now, to, WIDTH, false);
        }
    }
    #[test]
    fn waves_run_ahead() {
        for (from, to) in [(100, 160), (180, 120)] {
            let (mut slide, mut now) = drag(from, to, 15);
            run(&mut slide, &mut now, 250);
            let (left, right) = highest(&slide);
            let (ahead, behind) = if to > from { (right, left) } else { (left, right) };
            assert!(ahead > ONE / 10 && ahead > 2 * behind, "{from} {to}: {ahead} {behind}");
        }
        // Weit schiebt mehr als kurz.
        let ahead = |to| {
            let (mut slide, mut now) = drag(60, to, 15);
            run(&mut slide, &mut now, 250);
            highest(&slide).1
        };
        assert!(ahead(180) > ahead(110) && ahead(110) > ahead(66), "{} {} {}", ahead(180), ahead(110), ahead(66));
    }
    #[test]
    fn click_runs_both_ways_and_rests() {
        let (mut slide, mut now) = (Slide::at(140 * 256), 5);
        slide.press(now, false);
        slide.release(now, 0);
        run(&mut slide, &mut now, 200);
        let (left, right) = highest(&slide);
        assert!(left > ONE / 20 && (left - right).abs() < ONE / 50, "{left} {right}");
        run(&mut slide, &mut now, 4000);
        assert!(!slide.is_moving() && slide == Slide { last: slide.last, ..Slide::at(140 * 256) }, "{slide:?}");
        assert!(!slide.advance(now + 1, 140 * 256, WIDTH, false));
    }
    #[test]
    fn knob_glides() {
        let (mut slide, now) = (Slide::at(40 * 256), 5);
        slide.press(now, true);
        let mut last = slide.place;
        for part in 1..=8 {
            assert!(slide.advance(now + GLIDE * part / 8, 200 * 256, WIDTH, false) && slide.place >= last);
            // Schnell los: Nach einem Viertel der Zeit ist mehr als die Hälfte geschafft.
            assert!(part != 2 || slide.place > 120 * 256 && slide.place < 200 * 256, "{}", slide.place / 256);
            last = slide.place;
        }
        assert!(slide.place == 200 * 256 && slide.is_held());
        // Mit weniger Bewegung springt er, und nichts läuft nach.
        let mut calm = Slide::at(40 * 256);
        calm.press(now, true);
        assert!(calm.advance(now, 200 * 256, WIDTH, true) && calm.place == 200 * 256 && !calm.is_moving() && !calm.advance(now, 200 * 256, WIDTH, true));
        calm.release(now, 5);
        assert!(calm.advance(now, 200 * 256, WIDTH, true) && !calm.is_moving());
    }
    /// Ein langes Ziehen hin und her schaukelt sich nicht auf, auch nicht nach einer Pause.
    #[test]
    fn stays_calm() {
        let (mut slide, mut now) = (Slide::at(140 * 256), 5);
        slide.press(now, false);
        for i in 0..600 {
            now += if i % 97 == 0 { 3_000_000_000 } else { 16 * MILLISECOND };
            slide.advance(now, if i % 14 < 7 { 40 } else { 240 } * 256, WIDTH, false);
            assert!(slide.cells.iter().all(|cell| cell.0.abs() < 40 * ONE), "{i}");
        }
    }
    #[test]
    fn colors() {
        for (color, near) in [(0x1f9d76, 3), (0xd9467e, 0), (0x38b6ff, 4)] {
            let away = (Ink::One(color).start() - near * 256).rem_euclid(CIRCLE);
            assert!(away.min(CIRCLE - away) <= 128, "{color:x}: {}", Ink::One(color).start());
        }
        assert!(blend(0x102030, 0x405060, 0) == 0x102030 && blend(0x102030, 0x405060, ONE) == 0x405060);
        assert!(bell(0) == ONE && bell(256) > ONE * 58 / 100 && bell(256) < ONE * 62 / 100 && bell(1024) == 0);
    }
    /// Nur der angegebene Platz wird übermalt, bei jeder Feinheit. Mit `BILD=datei` kommt ein Bild zum Ansehen heraus.
    #[test]
    fn stays_in_room() {
        let mut images = vec![];
        for percent in [100, 150, 200, 300] {
            let mut image = crate::Surface::scaled(360, 330, crate::Scale::new(percent), 0xf6f3fb).unwrap();
            for (i, (ink, slide)) in [Ink::Bright(None), Ink::One(0x1f9d76), Ink::One(0xd9467e), Ink::Bright(None), Ink::Bright(Some(0x3a6fd8))].into_iter().zip([
                { let (mut slide, mut now) = drag(100, 200, 14); run(&mut slide, &mut now, 90); slide },
                { let mut slide = Slide::at(190 * 256); slide.press(5, false); let mut now = 5; run(&mut slide, &mut now, 600); slide },
                drag(70, 130, 10).0,
                Slide::at(120 * 256),
                { let (mut slide, mut now) = drag(200, 150, 12); run(&mut slide, &mut now, 250); slide },
            ]).enumerate() {
                let area = Rect::sized(40, 20 + 62 * i as i32, WIDTH, 28);
                let mut canvas = Canvas::new(&mut image);
                draw(&mut canvas, &area, &slide, &Skin { ink, empty: (0x3c3460, 33), body: 0xffffff });
            }
            let scale = crate::Scale::new(percent);
            for y in 0..scale.to(330) {
                for (x, &color) in image.read(y).iter().enumerate() {
                    let inside = (0..5).any(|i| scale.rect(&room(&Rect::sized(40, 20 + 62 * i, WIDTH, 28))).contains(x as i32, y));
                    assert!(inside || color == 0xf6f3fb, "{percent} %: {x} {y}");
                }
            }
            images.push(image);
        }
        if let Ok(name) = std::env::var("BILD") {
            let image = &images[3];
            let bounds = image.bounds();
            let mut data = std::format!("P6 {} {} 255\n", bounds.width(), bounds.height()).into_bytes();
            (0..bounds.height()).for_each(|y| image.read(y).iter().for_each(|color| data.extend([(color >> 16) as u8, (color >> 8) as u8, *color as u8])));
            std::fs::write(name, data).unwrap();
        }
    }
}
