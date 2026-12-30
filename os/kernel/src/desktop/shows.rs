// SPDX-License-Identifier: GPL-2.0-or-later
//! Bewegte Effekte hinter Symbolen, Fenstern und Leiste, auf dem Sperrbild und beim Anmelden, siehe `grafik::show`. Ab Werk ist keiner an.
//!
//! Zwischen zwei Bildern ändert sich nichts: `animate_shows` rechnet aus, wo alles ist, und meldet, was neu gezeichnet werden muss. Das
//! Zeichnen nimmt nur, was dort gemerkt ist. Was ganz hinter Fenstern liegt, wird weder gemeldet noch gerechnet.
//!
//! Dazu gehören auch die gezogenen Effekte aus `grafik::trail`. Prisma und Schein stehen still. Auf dem Schreibtisch liegen sie schon im
//! Hintergrund (`wallpaper_row`), so sind sie auch durch Glas und in den Übergängen zu sehen. Wellen und Wind zeichnen ein Stück
//! Hintergrund jedes Mal verschoben neu.
use super::*;
use grafik::{show::{flakes, pause, Flake}, trail::{Drift, Scenery, Trail}, Canvas};
use nt::lock::*;

/// Ist alles verdeckt, reicht es, ab und zu nachzusehen.
const LOOK_AGAIN: u64 = SECOND / 4;
/// So viele einzelne Flächen darf es dafür geben. Zusammengelegt wären es schnell der ganze Bildschirm.
const MOST_PARTS: usize = 260;
/// Und so viele Teilchen aus gezogenen Effekten auf jedem Bildschirm
const MOST_DRAWN: usize = 900;
/// In so hohen und breiten Stücken wird gemeldet, was sich im Hintergrund bewegt. Was davon ganz verdeckt ist, bleibt weg.
const STEP: i32 = 96;
/// Die gezogenen Effekte eines Bildschirms für Schreibtisch, Sperrbild und Anmelden
pub type Sceneries = [Scenery; 3];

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
    trails: Vec<Trail>,
    /// Für jeden Bildschirm. Ist einer jetzt anders groß, rechnet `fit_scenery` neu.
    scenery: Vec<Sceneries>,
    /// Wie stark das Licht vom Sperrbild und vom Anmelden gerade zu sehen ist
    lights: Vec<[(usize, u32); 2]>,
    drifts: Vec<Option<Drift>>,
}
impl Default for Shows {
    fn default() -> Self {
        // Mitten drin, am Anfang wäre manches noch nicht unterwegs.
        Shows { shows: LockLook::FIRST.shows, pace: LockLook::FIRST.pace, cells: Vec::new(), clock: 60_000, last: 0, next: 0, shown: Vec::new(), trails: Vec::new(), scenery: Vec::new(), lights: Vec::new(), drifts: Vec::new() }
    }
}
impl Shows {
    /// `scenery` gehört zu `trails`. Das zu rechnen dauert, deshalb ist es schon fertig, siehe `scenes`.
    pub fn set_trails(&mut self, trails: Vec<Trail>, scenery: Vec<Sceneries>) {
        (self.trails, self.scenery, self.lights, self.drifts, self.next) = (trails, scenery, Vec::new(), Vec::new(), 0);
    }
    fn scene(&self, at: usize, on: usize) -> Option<&Scenery> {
        self.scenery.get(at)?.get(on)
    }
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
/// Rechnet die gezogenen Effekte für Bildschirme in diesen Größen, in Punkten.
pub fn scenes(trails: &[Trail], sizes: &[(i32, i32)]) -> Vec<Sceneries> {
    sizes.iter().map(|&size| core::array::from_fn(|on| Scenery::new(trails, on, size))).collect()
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
    pub fn screen_sizes(&self) -> Vec<(i32, i32)> {
        self.areas().iter().map(|area| (area.width(), area.height())).collect()
    }
    /// Rechnet neu, wenn die Bildschirme andere sind.
    fn fit_scenery(&mut self) {
        let sizes = self.screen_sizes();
        if self.shows.trails.is_empty() && self.shows.scenery.is_empty() || self.shows.scenery.len() == sizes.len() && self.shows.scenery.iter().zip(&sizes).all(|(all, &size)| all[0].is_for(size)) {
            return;
        }
        self.shows.scenery = scenes(&self.shows.trails, &sizes);
        self.damage(self.all());
    }
    /// Das Licht auf dem Sperrbild wird mit dem Weg zum Anmelden stärker oder schwächer.
    fn light_up(&mut self, on: &[[(usize, u32); 2]]) {
        let new: Vec<_> = if self.lock.is_some() && self.shows.scenery.iter().flatten().any(|scene| scene.light().is_some()) { on.into() } else { Vec::new() };
        if new == self.shows.lights {
            return;
        }
        let old = core::mem::replace(&mut self.shows.lights, new);
        for at in 0..self.count_screens() {
            let room = self.area_on(at);
            for on in [ON_LOCK, ON_LOGIN] {
                let strength = |all: &[[(usize, u32); 2]]| all.get(at).and_then(|two| two.iter().find(|one| one.0 == on)).map_or(0, |one| one.1);
                if strength(&old) != strength(&self.shows.lights) {
                    if let Some(area) = self.shows.scene(at, on).and_then(Scenery::light) {
                        self.damage(area.moved(room.left, room.top).meet(&room));
                    }
                }
            }
        }
    }
    /// Bringt die Effekte weiter und liefert, wann das nächste Bild fällig ist.
    pub fn animate_shows(&mut self) -> Option<u64> {
        let now = time::now();
        let on: Vec<_> = (0..self.count_screens()).map(|at| self.shows_on(at)).collect();
        self.fit_scenery();
        self.light_up(&on);
        let shows = &self.shows;
        let drawn = on.iter().enumerate().flat_map(|(at, two)| two.iter().filter(|one| one.1 > 0).filter_map(move |one| shows.scene(at, one.0)?.pause())).min();
        let pause = on.iter().flatten().filter(|one| one.1 > 0).filter_map(|one| self.shows.pause(one.0)).chain(drawn).min();
        let Some(pause) = pause.filter(|_| !self.is_calm()) else {
            // Bei „Weniger Bewegung“ gibt es keine, stehen gebliebene Tropfen sähen aus wie Kratzer.
            if !self.shows.shown.is_empty() {
                self.move_shows(Vec::new(), Vec::new());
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
        let drifts = on.iter().enumerate().map(|(at, two)| {
            // Zwei Bewegungen im selben Bild gehen nicht. Auf halbem Weg zum Anmelden ruht es kurz, dann übernimmt die andere.
            let &(which, strength) = two.iter().max_by_key(|one| one.1)?;
            self.shows.scene(at, which)?.drift(self.shows.clock, (2 * strength).saturating_sub(255))
        }).collect();
        let new = on.into_iter().enumerate().map(|(at, on)| {
            let (room, mut all) = (self.area_on(at), Vec::new());
            for (on, strength) in on.into_iter().filter(|one| one.1 > 0) {
                flakes(&self.shows.shows[on], self.shows.cells(on), self.shows.pace[on], (room.width(), room.height()), self.shows.clock, strength, &mut all);
                if let Some(scene) = self.shows.scene(at, on) {
                    scene.flakes(self.shows.clock, strength, MOST_DRAWN, &mut all);
                }
            }
            all
        }).collect();
        self.move_shows(new, drifts);
        Some(self.shows.next)
    }
    /// Von jetzt an ist das zu sehen.
    fn move_shows(&mut self, new: Vec<Vec<Flake>>, drifts: Vec<Option<Drift>>) {
        let (old, was) = (core::mem::replace(&mut self.shows.shown, new), core::mem::replace(&mut self.shows.drifts, drifts));
        let mut areas: Vec<Rect> = Vec::new();
        for (at, all) in old.iter().chain(&self.shows.shown).enumerate().map(|(i, all)| (if i < old.len() { i } else { i - old.len() }, all)) {
            let room = if at < self.count_screens() { self.area_on(at) } else { continue };
            areas.extend(all.iter().map(|flake| flake.area().moved(room.left, room.top).meet(&room)).filter(|area| !area.is_empty() && !self.is_behind(area)));
        }
        for at in 0..self.count_screens() {
            let room = self.area_on(at);
            let of = |all: &[Option<Drift>]| all.get(at).and_then(|drift| Some(drift.as_ref()?.area));
            let Some(whole) = of(&was).into_iter().chain(of(&self.shows.drifts)).reduce(|one, two| one.join(&two)) else { continue };
            let whole = whole.moved(room.left, room.top).meet(&room);
            for top in (whole.top..whole.bottom).step_by(STEP as usize) {
                let mut run: Option<Rect> = None;
                for left in (whole.left..whole.right).step_by(STEP as usize) {
                    let part = Rect::sized(left, top, STEP, STEP).meet(&whole);
                    if self.is_behind(&part) {
                        areas.extend(run.take());
                    } else {
                        run = Some(run.map_or(part, |run| run.join(&part)));
                    }
                }
                areas.extend(run);
            }
        }
        for area in areas {
            self.damage_within(area, MOST_PARTS);
        }
    }
    /// Nichts davon gilt noch, etwa weil die Bildschirme andere sind.
    pub fn forget_shows(&mut self) {
        (self.shows.next, self.shows.shown, self.shows.lights, self.shows.drifts) = (0, Vec::new(), Vec::new(), Vec::new());
    }
    /// Was still leuchtet, auf einer Zeile vom Hintergrund des Schreibtischs. Alles in echten Punkten ab der Ecke dieses Bildschirms
    pub fn light_row(&self, at: usize, y: i32, first: i32, row: &mut [grafik::Color]) {
        if let Some(scene) = self.shows.scene(at, ON_DESKTOP) {
            scene.light_row(self.scale_on(at), y, first, row);
        }
    }
    /// Zeichnet, was sich auf diesem Bildschirm bewegt. Der Ursprung von `canvas` ist seine Ecke.
    pub fn shows_into(&self, canvas: &mut Canvas, at: usize) {
        if let Some(Some(drift)) = self.shows.drifts.get(at) {
            if self.lock.is_none() {
                drift.draw(canvas, &|y, first, row| self.wallpaper_on(at, y, first, row));
                // Das Licht darüber bewegt sich nicht mit.
                if let Some(scene) = self.shows.scene(at, ON_DESKTOP) {
                    scene.light_into(&mut canvas.clipped(&drift.area), 255);
                }
            } else if let Some(ground) = self.lock_base(at) {
                drift.draw(canvas, &|y, first, row| screens::copy_row(ground, y, first, row));
            }
        }
        for &(on, strength) in self.shows.lights.get(at).into_iter().flatten() {
            if let Some(scene) = self.shows.scene(at, on) {
                scene.light_into(canvas, strength);
            }
        }
        if let Some(shown) = self.shows.shown.get(at) {
            shown.iter().for_each(|flake| flake.draw(canvas));
        }
    }
    /// Zeichnet `shows_into` gerade etwas?
    pub fn has_shows(&self) -> bool {
        self.count_flakes() > 0 || self.shows.drifts.iter().any(Option::is_some) || self.shows.lights.iter().flatten().any(|one| one.1 > 0)
    }
    pub fn count_flakes(&self) -> usize {
        self.shows.shown.iter().map(Vec::len).sum()
    }
}

/// Von jeder Art einer entlang einer Linie und einer auf einem Ding
#[cfg(feature = "selftest")]
fn sample() -> Vec<Trail> {
    use grafik::trail::{Anchor, Shape, GLOW, MASK_BYTES, PRISM};
    let anchors = alloc::vec![Anchor { at: (-6000, 3000), into: (0, 0), out: (2000, -2500) }, Anchor { at: (0, 5000), into: (-2000, -1500), out: (2000, 1500) }, Anchor { at: (6000, 6500), into: (-1800, 1600), out: (0, 0) }];
    // Ein Kasten in der Mitte: 16 Spalten sind 2 Bytes.
    let mask: Vec<u8> = (0..MASK_BYTES).map(|at| if (30..90).contains(&(at / 32)) && (8..20).contains(&(at % 32)) { 255 } else { 0 }).collect();
    (PRISM..=GLOW).flat_map(|kind| [Shape::Path { anchors: anchors.clone(), closed: false }, Shape::Mask(mask.clone())].map(|shape| Trail { on: ON_DESKTOP as u8, kind, mirrored: false, strength: 60, bend: 100, width: 90, number: 7, shape })).collect()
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
        // Jeder gezogene Effekt, erst einer Linie entlang, dann auf einem Ding
        let trails = sample();
        for (i, trail) in trails.iter().enumerate().filter(|(i, _)| one.is_none_or(|one| one as usize % trails.len() == *i)) {
            d.shows.set(LockLook::FIRST.shows, [50; 3], Vec::new());
            d.shows.set_trails(alloc::vec![trail.clone()], Vec::new());
            for _ in 0..3 {
                let next = step(d);
                assert_eq!(next.is_some(), !matches!(trail.kind, grafik::trail::PRISM | grafik::trail::GLOW), "Gezogen {i}");
                d.paint();
            }
            assert!(d.shows.scene(0, ON_DESKTOP).is_some_and(|scene| !scene.is_empty()));
            assert_eq!(d.stale(&all), None, "Gezogen {i}: etwas bleibt stehen");
        }
        d.shows.set_trails(Vec::new(), Vec::new());
        d.damage(all);
        step(d);
        d.paint();
        assert_eq!(d.stale(&all), None, "Ohne Gezogenes bleibt etwas stehen");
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
        let trails = [ON_LOCK, ON_LOGIN].into_iter().flat_map(|on| sample().into_iter().map(move |trail| Trail { on: on as u8, ..trail })).collect::<Vec<_>>();
        // Alle auf einmal wären in der VM zu langsam: eins, das leuchtet, und eins, das das Bild bewegt.
        d.shows.set_trails(trails.into_iter().filter(|trail| matches!(trail.kind, grafik::trail::PRISM | grafik::trail::WAVES)).collect(), Vec::new());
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
            assert!(d.count_flakes() > 0 && d.has_shows());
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
