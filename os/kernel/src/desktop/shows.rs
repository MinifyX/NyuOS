// SPDX-License-Identifier: GPL-2.0-or-later
//! Bewegte Effekte hinter Symbolen, Fenstern und Leiste, auf dem Sperrbild und beim Anmelden, siehe `grafik::show`. Ab Werk ist keiner an.
//!
//! Zwischen zwei Bildern ändert sich nichts: `animate_shows` rechnet aus, wo alles ist, und meldet, was neu gezeichnet werden muss. Das
//! Zeichnen nimmt nur, was dort gemerkt ist. Was ganz hinter Fenstern liegt, wird weder gemeldet noch gerechnet.
use super::*;
use grafik::{show::{flakes, pause, Flake}, Canvas};
use nt::lock::*;

/// Ist alles verdeckt, reicht es, ab und zu nachzusehen.
const LOOK_AGAIN: u64 = SECOND / 4;
/// So viele einzelne Flächen darf es dafür geben. Zusammengelegt wären es schnell der ganze Bildschirm.
const MOST_PARTS: usize = 260;

pub struct Shows {
    shows: [[Show; MOST_SHOWS]; 3],
    pace: [u32; 3],
    /// Leer oder `PAINTED` lang
    cells: Vec<u8>,
    /// Zeit nur für die Effekte in Millisekunden, sie steht, solange nichts zu sehen ist.
    clock: u64,
    last: u64,
    next: u64,
    /// Was auf jedem Bildschirm gerade zu sehen ist, ab seiner Ecke
    shown: Vec<Vec<Flake>>,
}
impl Default for Shows {
    fn default() -> Self {
        // Mitten drin, am Anfang wäre manches noch nicht unterwegs.
        Shows { shows: LockLook::FIRST.shows, pace: LockLook::FIRST.pace, cells: Vec::new(), clock: 60_000, last: 0, next: 0, shown: Vec::new() }
    }
}
impl Shows {
    pub fn set(&mut self, shows: [[Show; MOST_SHOWS]; 3], pace: [u32; 3], cells: Vec<u8>) {
        (self.shows, self.pace, self.next) = (shows, pace, 0);
        self.cells = if cells.iter().any(|&cell| cell != 0) { cells } else { Vec::new() };
    }
    fn cells(&self, on: usize) -> &[u8] {
        self.cells.get(on * CELLS..(on + 1) * CELLS).unwrap_or(&[])
    }
    fn pause(&self, on: usize) -> Option<u64> {
        pause(&self.shows[on], self.cells(on))
    }
}

impl Desktop {
    /// Was auf diesem Bildschirm läuft und wie stark es zu sehen ist
    fn shows_on(&self, at: usize) -> [(usize, u32); 2] {
        let Some(lock) = &self.lock else { return [(ON_DESKTOP, 255), (ON_DESKTOP, 0)] };
        if !lock.is_ready() {
            return [(ON_LOCK, 0), (ON_LOGIN, 0)];
        }
        let part = lock.stand_on(at).veil.clamp(0, 1024) as u32 * 255 / 1024;
        [(ON_LOCK, 255 - part), (ON_LOGIN, part)]
    }
    /// Verdeckt ein Fenster diese Stelle ganz?
    fn is_behind(&self, area: &Rect) -> bool {
        self.lock.is_none() && self.windows.iter().any(|window| Self::solid(window).meet(area) == *area)
    }
    /// Bringt die Effekte weiter und liefert, wann das nächste Bild fällig ist.
    pub fn animate_shows(&mut self) -> Option<u64> {
        let now = time::now();
        let on: Vec<_> = (0..self.count_screens()).map(|at| self.shows_on(at)).collect();
        let pause = on.iter().flatten().filter(|one| one.1 > 0).filter_map(|one| self.shows.pause(one.0)).min();
        let Some(pause) = pause.filter(|_| !self.is_calm()) else {
            // Bei „Weniger Bewegung“ gibt es keine, stehen gebliebene Tropfen sähen aus wie Kratzer.
            if !self.shows.shown.is_empty() {
                self.move_shows(Vec::new());
            }
            return None;
        };
        if now < self.shows.next && self.shows.shown.len() == on.len() {
            return Some(self.shows.next);
        }
        if !self.shows.shown.is_empty() && (0..on.len()).all(|at| self.is_behind(&self.area_on(at))) {
            (self.shows.last, self.shows.next) = (0, now + LOOK_AGAIN);
            return Some(self.shows.next);
        }
        // Nach einer Pause geht es dort weiter, wo es stand.
        let passed = if self.shows.last == 0 { 0 } else { (now.saturating_sub(self.shows.last) / MILLISECOND).min(200) };
        // Was unter einer Millisekunde liegt, kommt beim nächsten Mal dazu.
        self.shows.last = if self.shows.last == 0 || passed == 200 { now } else { self.shows.last + passed * MILLISECOND };
        self.shows.clock += passed;
        self.shows.next = now + pause * MILLISECOND;
        let new = on.into_iter().enumerate().map(|(at, on)| {
            let (room, mut all) = (self.area_on(at), Vec::new());
            for (on, strength) in on.into_iter().filter(|one| one.1 > 0) {
                flakes(&self.shows.shows[on], self.shows.cells(on), self.shows.pace[on], (room.width(), room.height()), self.shows.clock, strength, &mut all);
            }
            all
        }).collect();
        self.move_shows(new);
        Some(self.shows.next)
    }
    /// Von jetzt an ist das zu sehen.
    fn move_shows(&mut self, new: Vec<Vec<Flake>>) {
        let old = core::mem::replace(&mut self.shows.shown, new);
        let mut areas: Vec<Rect> = Vec::new();
        for (at, all) in old.iter().chain(&self.shows.shown).enumerate().map(|(i, all)| (if i < old.len() { i } else { i - old.len() }, all)) {
            let room = if at < self.count_screens() { self.area_on(at) } else { continue };
            areas.extend(all.iter().map(|flake| flake.area().moved(room.left, room.top).meet(&room)).filter(|area| !area.is_empty() && !self.is_behind(area)));
        }
        for area in areas {
            self.damage_within(area, MOST_PARTS);
        }
    }
    /// Nichts davon gilt noch, etwa weil die Bildschirme andere sind.
    pub fn forget_shows(&mut self) {
        (self.shows.next, self.shows.shown) = (0, Vec::new());
    }
    /// Zeichnet, was sich auf diesem Bildschirm bewegt. Der Ursprung von `canvas` ist seine Ecke.
    pub fn shows_into(&self, canvas: &mut Canvas, at: usize) {
        if let Some(shown) = self.shows.shown.get(at) {
            shown.iter().for_each(|flake| flake.draw(canvas));
        }
    }
    pub fn count_flakes(&self) -> usize {
        self.shows.shown.iter().map(Vec::len).sum()
    }
}

/// Jeder Effekt auf jedem der drei Bildschirme: Was sich bewegt, ist gemeldet, und verdeckt oder ohne Bewegung ruht alles.
/// `one` wählt einen aus, wo die VM sehr langsam läuft. Die anderen Läufe prüfen alle.
#[cfg(feature = "selftest")]
pub fn test(one: Option<u32>) {
    use crate::println;
    let step = |d: &mut Desktop| {
        d.shows.next = 0;
        // Als wären 50 Millisekunden vergangen
        d.shows.last = time::now().saturating_sub(50 * MILLISECOND).max(1);
        d.animate_shows()
    };
    let painted: Vec<u8> = (0..PAINTED).map(|at| ((at / 9 % 8) << 5 | at % 32) as u8).collect();
    let counts = with(|d| {
        d.animate_shows();
        d.paint();
        let all = d.all();
        let mut counts = Vec::new();
        for kind in (0..=SHOW_SPARKS).filter(|kind| one.is_none_or(|one| one % (SHOW_SPARKS + 1) == *kind)) {
            let show = Show { kind, amount: 60, wind: 40, speed: 50 };
            d.shows.set([[show, Show::default(), Show::default()]; 3], [50; 3], if kind == 0 { painted.clone() } else { Vec::new() });
            for _ in 0..3 {
                assert!(step(d).is_some());
                d.paint();
            }
            counts.push(d.count_flakes());
            assert_eq!(d.stale(&all), None, "Effekt {kind}: etwas bleibt stehen");
        }
        // Ein Fenster darüber verdeckt es, danach ist alles wieder da.
        d.shows.set([[Show { kind: SHOW_SNOW, amount: 100, wind: 0, speed: 50 }; MOST_SHOWS]; 3], [50; 3], Vec::new());
        step(d);
        d.paint();
        d.forget_shows();
        d.damage(all);
        d.paint();
        assert!(d.count_flakes() == 0 && d.stale(&all).is_none(), "Vergessen bleibt etwas stehen");
        // Weniger Bewegung: keine Teilchen
        step(d);
        d.paint();
        let look = d.dock.look;
        d.dock.look = bar::Look(look.0 | nt::option::BAR_CALM);
        assert!(step(d).is_none() && d.count_flakes() == 0);
        d.paint();
        assert_eq!(d.stale(&all), None, "Weniger Bewegung: etwas bleibt stehen");
        d.dock.look = look;
        counts
    }).unwrap();
    assert!(counts.iter().all(|&count| count > 4), "{counts:?}");
    // Auf dem Sperrbild und beim Anmelden, auch auf dem Weg dazwischen
    with(|d| {
        let all = d.all();
        if d.lock.is_none() {
            d.lock(true);
        }
        for open in [false, true] {
            if open {
                d.show_login();
            } else {
                d.finish_lock();
            }
            let mut shown = d.clock_text();
            d.damage(all);
            d.paint();
            for _ in 0..2 {
                step(d);
                d.animate_lock();
                d.paint();
            }
            assert!(d.count_flakes() > 0);
            assert_eq!(d.stale_lock(&mut shown), None, "Sperrbild {open}: etwas bleibt stehen");
        }
        d.shows = Shows::default();
        d.animate_shows();
        d.unlock();
        d.finish_passage();
        d.paint();
        assert!(d.count_flakes() == 0 && d.animate_shows().is_none());
    });
    println!("Test Effekte: OK");
}
