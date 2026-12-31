// SPDX-License-Identifier: GPL-2.0-or-later
//! Tabs beim Umordnen: Der gezogene klebt am Zeiger, die anderen gleiten zur Seite. Umgeordnet wird sofort, hier steht nur, wie weit jeder
//! gerade noch von seinem Platz entfernt ist. „Dateien“, die Konsole und der Editor benutzen dasselbe.
use alloc::vec::Vec;

/// So weit nach oben oder unten aus der Leiste gezogen, wird aus dem Tab ein eigenes Fenster.
pub const OUT: i32 = 44;
/// Erst ab hier zieht die Maus einen Tab.
pub const SURE: i32 = 5;

/// Linkes Ende und Breite jedes Tabs, wo er ohne Bewegung stünde
pub type Places = [(i32, i32)];

#[derive(Clone, Default, Debug)]
pub struct Shift {
    /// Abstand jedes Tabs von seinem Platz, in 256steln
    away: Vec<i32>,
    held: Option<Held>,
    last: u64,
}
#[derive(Clone, Copy, Debug)]
struct Held {
    at: usize,
    /// Wie weit rechts von seinem linken Ende er angefasst ist
    grab: i32,
    left: i32,
    /// Samt dem Abstand zum nächsten, so viel wird frei, wenn er weg ist.
    room: i32,
    out: bool,
}
impl Shift {
    /// Der Tab, der gerade bewegt wird
    pub fn held(&self) -> Option<usize> {
        self.held.map(|held| held.at)
    }
    /// Dieser Tab hängt gerade nicht mehr in der Leiste.
    pub fn is_out(&self, at: usize) -> bool {
        self.held.is_some_and(|held| held.out && held.at == at)
    }
    pub fn pulled(&self) -> bool {
        self.held.is_some_and(|held| held.out)
    }
    /// Wo der Tab gerade links anfängt
    pub fn left(&self, at: usize, usual: i32) -> i32 {
        match self.held {
            Some(held) if held.at == at => held.left,
            held => usual - held.filter(|held| held.out && at > held.at).map_or(0, |held| held.room) + (self.away.get(at).copied().unwrap_or(0) + 128 >> 8),
        }
    }
    /// Bewegt sich noch etwas von allein?
    pub fn runs(&self) -> bool {
        self.away.iter().any(|&away| away != 0)
    }
    /// Der Zeiger steht mit gedrückter Taste bei `x` und `y`, angefasst wurde der Tab bei `from`. `gap` liegt zwischen zwei Tabs, `room` ist
    /// die Leiste von links nach rechts, `bottom` ihr unteres Ende. Zurück kommt, an welche Stelle der Tab jetzt gehört.
    #[allow(clippy::too_many_arguments)]
    pub fn drag(&mut self, places: &Places, gap: i32, at: usize, from: i32, (x, y): (i32, i32), room: (i32, i32), bottom: i32, now: u64) -> usize {
        let Some(&(usual, width)) = places.get(at) else { return at };
        self.away.resize(places.len(), 0);
        if !self.runs() {
            self.last = now;
        }
        // Auch mitten im Gleiten bleibt er dort unter dem Zeiger, wo man ihn angefasst hat.
        let shown = self.left(at, usual);
        let mut held = self.held.filter(|held| held.at == at).unwrap_or(Held { at, grab: from - shown, left: shown, room: width + gap, out: false });
        self.away[at] = 0;
        held.left = (x - held.grab).clamp(room.0, (room.1 - width).max(room.0));
        // Den einzigen Tab herauszuziehen ergäbe dasselbe Fenster noch einmal.
        let out = places.len() > 1 && (y < -OUT || y >= bottom + OUT);
        if out != held.out {
            held.out = out;
            let by = if out { held.room } else { -held.room } * 256;
            self.away.iter_mut().skip(at + 1).for_each(|away| *away += by);
        }
        // Die vordere Kante zählt, nicht die Mitte: Mit der käme er bei voller Leiste nie bis ganz außen.
        let right = held.left + width;
        let half = |&(left, width): &(i32, i32)| left + width / 2;
        let mut to = at;
        if !out {
            to = places.iter().enumerate().filter(|&(other, place)| other < at && half(place) <= held.left || other > at && half(place) < right).count();
            for other in at.min(to)..=at.max(to) {
                if other != at {
                    self.away[other] += if to > at { held.room } else { -held.room } * 256;
                }
            }
            let own = self.away.remove(at);
            self.away.insert(to, own);
            self.away[to] = 0;
            held.at = to;
        }
        self.held = Some(held);
        to
    }
    /// Losgelassen: Er gleitet auf seinen Platz. War er draußen und kommt zurück, machen die anderen wieder Platz.
    pub fn release(&mut self, usual: i32, now: u64) {
        let Some(held) = self.held.take() else { return };
        if held.out {
            self.away.iter_mut().skip(held.at + 1).for_each(|away| *away -= held.room * 256);
        }
        if let Some(away) = self.away.get_mut(held.at) {
            *away = (held.left - usual) * 256;
        }
        self.last = now;
    }
    /// Der herausgezogene Tab gehört nicht mehr dazu.
    pub fn taken(&mut self) {
        if let Some(held) = self.held.take().filter(|held| held.at < self.away.len()) {
            self.away.remove(held.at);
        }
    }
    /// Alles steht sofort auf seinem Platz.
    pub fn stop(&mut self) {
        *self = Shift::default();
    }
    /// Zeit in Millisekunden. Schnell los und sanft ans Ziel, `calm` ohne Bewegung. `true`, solange noch etwas gleitet
    pub fn step(&mut self, now: u64, calm: bool) -> bool {
        let steps = now.saturating_sub(self.last) / 4;
        self.last += steps * 4;
        for away in &mut self.away {
            if calm || steps > 200 {
                *away = 0;
            }
            for _ in 0..steps.min(200) {
                *away -= *away / 15;
            }
            if away.abs() < 160 {
                *away = 0;
            }
        }
        self.runs()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn places(widths: &[i32], gap: i32) -> Vec<(i32, i32)> {
        let mut left = 10;
        let mut place = |&width: &i32| {
            left += width + gap;
            (left - width - gap, width)
        };
        widths.iter().map(&mut place).collect()
    }
    #[test]
    fn a_dragged_tab_follows_the_pointer_and_nothing_jumps() {
        for (widths, gap) in [(vec![100, 100, 100, 100], 0), (vec![64, 220, 90, 130], 3)] {
            for start in 0..widths.len() {
                let (mut widths, mut names, mut at, mut shift) = (widths.clone(), vec![0, 1, 2, 3], start, Shift::default());
                let first = places(&widths, gap);
                let end = first[3].0 + first[3].1;
                let from = first[at].0 + 20;
                let mut time = 0;
                for x in (from..600).chain((0..600).rev()).chain(0..200) {
                    let now = places(&widths, gap);
                    let before: Vec<i32> = (0..4).map(|i| shift.left(i, now[i].0)).collect();
                    let to = shift.drag(&now, gap, at, from, (x, 20), (10, end), 42, time);
                    let (width, name, old) = (widths.remove(at), names.remove(at), at);
                    widths.insert(to, width);
                    names.insert(to, name);
                    at = to;
                    let now = places(&widths, gap);
                    assert_eq!(shift.left(at, now[at].0), (x - 20).clamp(10, end - width));
                    // Die anderen stehen beim Umordnen noch da, wo sie eben waren.
                    let mut order: Vec<usize> = vec![0, 1, 2, 3];
                    let moved = order.remove(old);
                    order.insert(to, moved);
                    for i in (0..4).filter(|&i| i != at) {
                        assert_eq!(shift.left(i, now[i].0), before[order[i]], "{start} {x}");
                    }
                    // Ganz außen ist er auch wirklich der äußerste, egal wie breit er und seine Nachbarn sind.
                    assert!(x < end || at == 3, "{start} {x}: {at}");
                    assert!(x >= 30 || time < 600 * 8 || at == 0, "{start} {x}: {at}");
                    time += 8;
                    shift.step(time, false);
                }
                shift.release(places(&widths, gap)[at].0, time);
                for _ in 0..100 {
                    time += 16;
                    shift.step(time, false);
                }
                assert!(!shift.runs() && names.iter().sum::<i32>() == 6);
                assert_eq!(shift.left(at, 77), 77);
            }
        }
    }
    #[test]
    fn it_leaves_the_bar_and_comes_back() {
        let all = places(&[100; 3], 0);
        let mut shift = Shift::default();
        assert_eq!(shift.drag(&all, 0, 1, 120, (125, 20), (10, 310), 42, 0), 1);
        assert_eq!(shift.drag(&all, 0, 1, 120, (125, 90), (10, 310), 42, 0), 1);
        assert!(shift.is_out(1) && shift.left(2, 210) == 210);
        shift.step(2000, false);
        assert_eq!(shift.left(2, 210), 110);
        let mut other = shift.clone();
        other.taken();
        assert!(!other.runs() && other.left(1, 110) == 110);
        shift.drag(&all, 0, 1, 120, (125, 20), (10, 310), 42, 2000);
        assert!(!shift.pulled() && shift.left(2, 210) == 110);
        shift.step(4000, true);
        assert_eq!(shift.left(2, 210), 210);
        // Angefasst, während er noch gleitet
        let mut shift = Shift::default();
        shift.drag(&all, 0, 1, 120, (150, 20), (10, 310), 42, 0);
        shift.release(110, 0);
        assert!(shift.left(1, 110) == 140);
        shift.drag(&all, 0, 1, 150, (150, 20), (10, 310), 42, 0);
        assert!(shift.left(1, 110) == 140);
        // Der letzte Tab bleibt immer drin.
        assert_eq!(Shift::default().drag(&all[..1], 0, 0, 20, (25, 300), (10, 310), 42, 0), 0);
    }
}
