// SPDX-License-Identifier: GPL-2.0-or-later
//! Der Weg vom Sperrbild zum Schreibtisch und zurück, siehe `grafik::passage` für den Verlauf und `BAR_UNLOCK` für die Wahl.
//!
//! Eingaben gehören sofort dem, der danach da ist. Nur gezeichnet wird unterwegs anders: Fenster und Leiste liegen als fertige Bilder
//! mit Deckkraft bereit (`Layer`), und jedes Bild entsteht daraus ganz neu. Beim Entsperren bleibt das alte Sperrbild bis zum Ende
//! in `Way::old`, zu bedienen ist daran nichts mehr.
use super::{lock::{fading, Lock}, *};
use alloc::{boxed::Box, vec};
use grafik::{layer::{Layer, Placed}, mix, passage::{self, paced, Passage, ONE, RING, START}, scene::Places, Canvas, LogoPose, LOGO_TIME};
use nt::option::*;

pub struct Way {
    kind: usize,
    opens: bool,
    /// Einer je Bildschirm, leer vor dem ersten Bild
    screens: Vec<Passage>,
    /// Je Bildschirm die Fenster, und was darüber liegt, in seinen eigenen Punkten
    layers: Vec<[Layer; 2]>,
    /// Seit wann es läuft. `None`, solange noch kein Bild davon gezeichnet ist
    since: Option<u64>,
    /// Sperrbild, das gerade geht
    pub old: Option<Box<Lock>>,
}
/// Kreis, in dem der Schreibtisch schon zu sehen ist, in 1/256 echten Punkten
#[derive(Clone, Copy)]
struct Hole {
    center: (i64, i64),
    radius: i64,
}
impl Hole {
    /// Von wo bis wo er in dieser Zeile reicht
    fn span(&self, y: i32) -> (i32, i32) {
        let down = i64::from(y) * 256 + 128 - self.center.1;
        if down.abs() >= self.radius {
            return (0, 0);
        }
        let half = ((self.radius * self.radius - down * down) as u64).isqrt() as i64;
        (((self.center.0 - half + 128) >> 8) as i32, ((self.center.0 + half + 128) >> 8) as i32)
    }
}

impl Desktop {
    /// Macht sich auf den Weg. `None`: Es geht ohne, sofort. Vor dem Sperren muss der Schreibtisch dafür noch da sein.
    pub fn pass(&mut self, opens: bool) -> Option<Way> {
        let (kind, before) = (((self.dock.look.0 & BAR_UNLOCK) / BAR_UNLOCK_ONE) as usize, self.passage.take());
        if kind >= passage::COUNT || self.is_calm() || self.is_dark() || self.ask.is_some() {
            return None;
        }
        // Mitten auf dem Weg kehrt alles von dort um, wo es ist.
        if let Some(mut way) = before {
            way.screens.iter_mut().for_each(|screen| screen.send(opens));
            (way.opens, way.since) = (opens, None);
            return Some(way);
        }
        // Reicht der Speicher nicht für alle, geht es ohne.
        let layers = (0..self.count_screens()).map(|at| Some([Layer::new(self.real_area(at))?, Layer::new(self.real_area(at))?])).collect::<Option<_>>()?;
        let mut way = Way { kind, opens, screens: Vec::new(), layers, since: None, old: None };
        if !opens {
            self.render_terminal();
            self.fit_panes();
            self.fill_layers(&mut way, &[self.all()]);
        }
        Some(way)
    }
    /// Ohne Übergang weiter
    #[cfg(feature = "selftest")]
    pub fn finish_passage(&mut self) {
        if self.passage.take().is_some() {
            self.damage(self.all());
        }
    }
    pub fn animate_passage(&self) -> Option<u64> {
        self.passage.as_ref().map(|_| time::now() + SECOND / 60)
    }

    /// Zeichnet Fenster und Leiste in diesen Teilen neu in ihre Bilder. Auf Schwarz und auf Weiß, daraus ergibt sich die Deckkraft.
    fn fill_layers(&mut self, way: &mut Way, areas: &[Rect]) {
        self.each(areas, |own, canvas, cache, area| own.scene_into(canvas, cache, area));
        let more = self.update_panes(areas);
        self.render_motions();
        // Ist das Glas auch daneben anders, ist es gleich die ganze Leiste.
        let around = more.into_iter().chain(areas.iter().copied()).fold(Rect::default(), |all, area| all.join(&area));
        // Fliegt der Ring zum Startknopf, kommt das Zeichen erst mit ihm.
        self.start.ring.pose.less = if way.kind == START { LOGO_TIME } else { 0 };
        let covers = [around];
        for (which, areas) in [areas, &covers].into_iter().enumerate() {
            for (i, area) in areas.iter().enumerate() {
                for white in [false, true] {
                    self.each(&areas[i..=i], |own, canvas, cache, area| {
                        canvas.fill(area, if white { 0xff_ffff } else { 0 });
                        if which == 0 {
                            own.windows_into(canvas, cache, area, 0);
                            if own.has_glass() {
                                own.notice_into(canvas, cache);
                            }
                            return;
                        }
                        own.cover_into(canvas, cache, area);
                        own.carried_into(canvas);
                    });
                    for (at, layers) in way.layers.iter_mut().enumerate() {
                        let (layer, part) = (&mut layers[which], area.meet(&self.area_on(at)));
                        if part.is_empty() {
                            continue;
                        }
                        self.on(at, |own| {
                            let real = own.scale.rect(&part).meet(&own.image.bounds());
                            for y in real.top..real.bottom {
                                let row = own.image.span(y, real.left, real.right);
                                if white { layer.on_white(y, real.left, row) } else { layer.on_black(y, real.left, row) }
                            }
                        });
                    }
                }
            }
        }
        self.start.ring.pose.less = 0;
    }
    /// Zeichnet das nächste Bild des Übergangs. `false`: Es gibt keinen oder er ist eben fertig, dann geht es wie immer weiter.
    pub fn paint_passage(&mut self) -> bool {
        let Some(mut way) = self.passage.take() else { return false };
        let count = self.count_screens();
        if self.ask.is_some() || self.is_calm() || self.lock.is_some() == way.opens || way.layers.len() != count {
            self.damage(self.all());
            return false;
        }
        let first = way.since.is_none();
        if way.opens {
            self.render_terminal();
            self.renew_label();
            self.fit_panes();
            let areas = core::mem::take(&mut self.dirty);
            let size = |area: &Rect| i64::from(area.width()) * i64::from(area.height());
            if first {
                self.fill_layers(&mut way, &[self.all()]);
            } else if !areas.is_empty() && areas.iter().map(size).sum::<i64>() * 4 < size(&self.all()) {
                // Ist es mehr, hielte es den Übergang auf. Danach ist ohnehin alles neu.
                self.fill_layers(&mut way, &areas);
            }
            // Zum Zeichnen steht das alte Sperrbild noch einmal da.
            self.lock = way.old.take().map(|old| *old);
        } else {
            self.dirty.clear();
        }
        self.keep_ground();
        if way.screens.is_empty() {
            way.screens = (0..count).map(|at| Passage::still(self.on(at, |own| own.kind_on(at, way.kind)), !way.opens)).collect();
            way.screens.iter_mut().for_each(|screen| screen.send(way.opens));
        }
        // Erst jetzt fängt die Zeit an, sonst fehlte der Anfang.
        let (now, pace) = (time::now(), passage::pace(self.dock.look.0));
        let since = *way.since.get_or_insert(now);
        way.screens.iter_mut().for_each(|screen| screen.advance(paced(now - since, pace)));
        if let Some(lock) = &mut self.lock {
            if first {
                let kind = way.screens.get(lock.screen()).map_or(way.kind, Passage::kind);
                lock.send_ring(way.opens, kind, pace, now);
            }
            lock.follow_ring(now);
        }
        let done = way.screens.iter().all(Passage::is_done);
        if !done {
            let all = [self.all()];
            self.each(&all, |own, canvas, cache, _| own.passage_into(canvas, cache, &way, own.view));
        }
        if way.opens {
            // Was der Schreibtisch inzwischen meldet, gilt weiter.
            way.old = self.lock.take().map(Box::new);
        }
        if done {
            self.damage(self.all());
            return false;
        }
        self.pointer_into(&[self.all()]);
        self.show_all();
        self.passage = Some(way);
        true
    }

    /// Ohne Ring oder ohne Startknopf auf diesem Bildschirm wird dort übergeblendet. Er muss gerade dran sein, wie bei `logo_on`.
    fn kind_on(&self, at: usize, kind: usize) -> usize {
        let fits = match kind {
            RING => self.ring_on(at).is_some(),
            START => self.ring_on(at).is_some() && self.logo_on(at).is_some(),
            _ => true,
        };
        if fits { kind } else { passage::FADE }
    }
    fn ring_on(&self, at: usize) -> Option<(Places, grafik::GlassRing)> {
        let lock = self.lock.as_ref()?;
        lock.soft_on(at)?;
        let places = self.places(at, lock.stand_on(at));
        let ring = places.ring?;
        Some((places, ring))
    }
    /// Das Zeichen im Startknopf, in echten Punkten. `None`, wenn es dort gerade keines gibt
    fn logo_on(&self, at: usize) -> Option<Rect> {
        if self.bar_zone(at).is_empty() {
            return None;
        }
        let area = if self.has_dock() { self.dock_logo(at) } else {
            let ((x, y), side) = (self.ring_middle(at), self.logo());
            Rect::sized(self.scale.to(x - side / 2), self.scale.to(y - side / 2), self.scale.size(side), self.scale.size(side))
        };
        (area.meet(&self.real_area(at)) == area).then_some(area)
    }
    /// Fläche eines Bildschirms in seinen echten Punkten
    fn real_area(&self, at: usize) -> Rect {
        let ((left, top), (width, height)) = (self.corner_on(at), self.real_on(at));
        Rect::sized(left, top, width, height)
    }
    /// Der Bildschirm, der gerade dran ist, auf dem Weg. Der Ursprung von `canvas` ist die Ecke von allem.
    fn passage_into(&self, canvas: &mut Canvas, cache: &mut TextCache, way: &Way, at: usize) {
        let (Some(lock), Some(now)) = (&self.lock, way.screens.get(at)) else { return };
        let (room, real, view) = (self.area_on(at), self.real_area(at), now.view());
        // Maße im Entwurf in echte Punkte, beides in `ONE`steln
        let sized = |away: i64| away * i64::from(real.height()) / 1080;
        let gone = ((i64::from(real.height()) * view.up + ONE / 2) >> 16) as i32;
        if gone > 0 || now.kind() == passage::SLIDE {
            // Hier gleitet das ganze Sperrbild, der Schreibtisch liegt nur darunter.
            let edge = room.bottom - self.scale.from(gone);
            let canvas = &mut canvas.clipped(&Rect { bottom: edge, ..room });
            self.lock_into(&mut canvas.from(room.left, room.top - (room.bottom - edge)), cache, at);
        }
        let shown = if now.kind() == passage::SLIDE { Rect { top: self.scale.to(room.bottom - self.scale.from(gone)).min(real.bottom), ..real } } else { real };
        let ring = self.ring_on(at).map(|(_, ring)| ring).filter(|_| now.kind() != passage::SLIDE);
        let flight = ring.as_ref().map(|ring| {
            let goal = self.logo_on(at).map_or((ring.center, ring.radius), |logo| (((logo.left + logo.right) / 2 - real.left, (logo.top + logo.bottom) / 2 - real.top), logo.width() * 22 / 64));
            let far = |place: i32, size: i32| i64::from(place.max(size - place));
            let (x, y) = (far(ring.center.0, real.width()), far(ring.center.1, real.height()));
            now.ring(ring, goal, ((x * x + y * y) as u64).isqrt() as i64 * 119 / 100)
        });
        let hole = flight.filter(|_| now.has_hole()).map(|flight| Hole { center: (flight.center.0 + i64::from(real.left) * 256, flight.center.1 + i64::from(real.top) * 256), radius: flight.radius });
        let within = |y: i32| hole.map_or((real.left, real.right), |hole| hole.span(y));
        let canvas = &mut canvas.clipped(&room);
        if now.kind() != passage::SLIDE && (view.back < 255 || hole.is_some()) {
            self.lock_ground_into(&mut canvas.part(&room), at);
        }
        {
            let canvas = &mut canvas.real();
            let mut line = vec![0; if view.back < 255 { real.width() as usize } else { 0 }];
            canvas.rows(&if view.back == 0 { Rect::default() } else { shown }, |y, first, row| {
                let (left, right) = within(y);
                let place = |x: i32| (x - first).clamp(0, row.len() as i32) as usize;
                let (left, right) = (place(left), place(right));
                if left >= right {
                    return;
                }
                let (first, row) = (first + left as i32, &mut row[left..right]);
                if view.back == 255 {
                    return self.wallpaper_row(y, first, row);
                }
                let line = &mut line[..row.len()];
                self.wallpaper_row(y, first, line);
                row.iter_mut().zip(line).for_each(|(pixel, new)| *pixel = mix(*pixel, *new, view.back));
            });
        }
        // Beim Entsperren sind das schon die Effekte vom Schreibtisch. Im Kreis kämen sie an seinem Rand heraus.
        if self.count_flakes() > 0 && hole.is_none() && now.kind() != passage::SLIDE {
            let strength = if way.opens { view.back } else { 255 - view.back };
            fading(canvas, strength as i32, &room, |canvas| self.shows_into(&mut canvas.part(&room), at));
        }
        {
            let canvas = &mut canvas.real();
            let canvas = &mut canvas.clipped(&shown);
            let center = ((real.left + real.right) / 2, (real.top + real.bottom) / 2);
            let [windows, over] = &way.layers[at];
            let place = Placed { center, scale: view.windows.scale, shift: (0, sized(view.windows.away)), alpha: view.windows.alpha * view.back / 255 };
            windows.draw(canvas, &real, &place, within);
            let away = sized(view.bar.away);
            let shift = match self.dock.look.side() {
                BAR_BOTTOM => (0, away),
                BAR_TOP => (0, -away),
                BAR_LEFT => (-away, 0),
                _ => (away, 0),
            };
            let bar = Placed { center, scale: ONE, shift, alpha: view.bar.alpha * view.back / 255 };
            over.draw(canvas, &real, &bar, within);
            if let Some(logo) = self.logo_on(at).filter(|_| way.kind == START && view.logo > 0) {
                let (x, y) = (((shift.0 + ONE / 2) >> 16) as i32, ((shift.1 + ONE / 2) >> 16) as i32);
                let pose = LogoPose { less: LOGO_TIME * (ONE - view.logo) / ONE, ..self.start.ring.pose };
                let logo = logo.moved(x, y);
                let ink = self.inks(at, 0).ink;
                fading(canvas, bar.alpha as i32, &logo, |canvas| grafik::moving_logo(canvas, logo.left, logo.top, logo.width(), ink, pose));
            }
        }
        if now.kind() == passage::SLIDE {
            return;
        }
        let canvas = &mut canvas.part(&room);
        if let (Some(ring), Some(flight), Some((soft, light))) = (ring, flight, lock.soft_on(at)) {
            ring.draw_at(canvas, soft, light, flight.alpha, flight.center, flight.radius);
        }
        self.lock_front(canvas, cache, at, &view.pieces);
    }
}

#[cfg(feature = "selftest")]
impl Desktop {
    /// Als wäre es schon so viel länger unterwegs
    pub fn age_passage(&mut self, by: u64) {
        if let Some(way) = &mut self.passage {
            way.since = way.since.map(|since| since.saturating_sub(by));
        }
        if let Some(lock) = self.lock.as_mut().or(self.passage.as_mut().and_then(|way| way.old.as_deref_mut())) {
            lock.age_ring(by);
        }
    }
    /// Jeder Bildschirm sieht aus wie eben, nur gerundet wird vielleicht anders. Liefert, wo nicht.
    fn unlike(&mut self, before: &[Surface]) -> Option<(Rect, grafik::Color, grafik::Color)> {
        let far = |a: grafik::Color, b: grafik::Color| [0, 8, 16].iter().any(|&shift| (a >> shift & 255).abs_diff(b >> shift & 255) > 4);
        before.iter().enumerate().find_map(|(at, before)| self.on(at, |own| {
            let (area, mut found) = (before.bounds(), None);
            for y in area.top..area.bottom {
                for (x, (&old, &new)) in (area.left..).zip(before.read(y).iter().zip(own.image.read(y))) {
                    if far(old, new) {
                        let (area, ..) = found.get_or_insert((Rect::default(), old, new));
                        *area = area.join(&Rect::sized(x, y, 1, 1));
                    }
                }
            }
            found
        }))
    }
}
/// Jede Art hin und zurück: Das erste Bild ist das von eben, auf dem Weg geht nichts schief, und danach steht nichts mehr falsch da.
#[cfg(feature = "selftest")]
pub fn test() {
    with(|d| walk(d, &|_| true));
    // Auf jedem Bildschirm für sich, das Zeichen fliegt überall in den eigenen Startknopf.
    for (percent, kind) in [(100, RING), (125, START)] {
        with(|d| d.rescale(Scale::new(percent)).unwrap());
        super::test::plug(&[(1024, 768), (1920, 1080)]);
        with(|d| walk(d, &|other| other as usize == kind));
        super::test::plug(&[]);
    }
    with(|d| d.rescale(Scale::ONE).unwrap());
    // Jeder Bildschirm in seiner eigenen Größe
    super::test::plug(&[(1313, 800), (1920, 1080)]);
    super::test::enlarge([125, 150]);
    with(|d| {
        assert!([0, 1, 2].map(|at| d.scale_on(at).percent()) == [100, 125, 150]);
        walk(d, &|kind| [START, passage::SLIDE].contains(&(kind as usize)));
    });
    super::test::enlarge([0, 0]);
    super::test::plug(&[]);
    crate::println!("Test Entsperren: OK");
}
#[cfg(feature = "selftest")]
fn walk(d: &mut Desktop, wanted: &dyn Fn(u32) -> bool) {
    let (look, all) = (d.dock.look, d.all());
    let minute = || SystemTime::now().0 / 600_000_000;
    let with_kind = |kind: u32, pace: u32| bar::Look(look.0 & !(BAR_UNLOCK | BAR_PACE | BAR_CALM | BAR_SECONDS) | kind * BAR_UNLOCK_ONE | pace);
    let rest = |d: &mut Desktop| {
        d.finish_passage();
        d.animate_lock();
        d.damage(all);
        d.paint();
    };
    let finish = |d: &mut Desktop, name: &str| {
        for step in 0.. {
            assert!(step < 200, "{name}: kommt nicht an");
            if d.passage.is_none() {
                break;
            }
            d.age_passage(120 * MILLISECOND);
            d.paint();
        }
        let shown = minute();
        assert!(d.stale(&all).is_none() || shown != minute(), "{name}: etwas bleibt stehen");
    };
    for kind in (0..passage::COUNT as u32).filter(|&kind| wanted(kind)) {
        for pace in [0, BAR_PACE_SLOW, BAR_PACE_FAST].into_iter().skip(kind as usize % 3).take(1) {
            d.set_bar(with_kind(kind, pace));
            rest(d);
            for (locks, name) in [(true, "Sperren"), (false, "Entsperren")] {
                let start = minute();
                if !locks {
                    d.show_login();
                    d.paint();
                }
                d.damage(all);
                d.paint();
                let before = d.copies();
                if locks { d.lock(true) } else { d.unlock() }
                assert!(d.passage.is_some() && d.lock.is_some() == locks && d.is_open() != locks, "{kind} {name}: Eingaben gehören dem Falschen");
                d.paint();
                let found = d.unlike(&before);
                assert!(found.is_none() || start != minute(), "{kind} {name}: springt am Anfang, {found:x?}, {} %", d.scale.percent());
                finish(d, name);
            }
            // Mittendrin umkehren, mal früh, mal spät
            for (i, by) in [80, 300, 20, 500, 250].into_iter().enumerate() {
                if i % 2 == 0 { d.lock(true) } else { d.unlock() }
                d.paint();
                d.age_passage(by * MILLISECOND);
                d.paint();
                d.animate_lock();
            }
            finish(d, "Umkehren");
            assert!(d.lock.is_some());
            d.unlock();
            // Was sich unterwegs ändert, ist danach da.
            d.paint();
            d.damage(Rect::sized(40, 40, 60, 30));
            d.paint();
            finish(d, "Änderung unterwegs");
        }
    }
    // Ohne Übergang ist alles sofort da.
    for look in [with_kind(BAR_UNLOCK_NONE / BAR_UNLOCK_ONE, 0), bar::Look(with_kind(0, 0).0 | BAR_CALM)] {
        d.set_bar(look);
        for locks in [true, false] {
            if locks { d.lock(true) } else { d.unlock() }
            assert!(d.passage.is_none());
        }
    }
    d.set_bar(with_kind(0, 0));
    d.set_bar(look);
    rest(d);
}
