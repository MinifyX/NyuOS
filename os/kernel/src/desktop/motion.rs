// SPDX-License-Identifier: GPL-2.0-or-later
//! Wie Startmenü und Kalender auf- und zugehen. Welche Fassung gilt, sucht sich der Benutzer aus, siehe `BAR_MOTION`.
//!
//! Bewegt wird ein Bild davon, das einmal in voller Größe entsteht. Offen oder zu sind sie sofort, nur zu sehen ist es etwas später:
//! Klicks und Tasten warten nie auf eine Bewegung. Kehrt sie um, geht es dort weiter, wo sie gerade ist.
use super::{paint, *};
use grafik::{mix, motion::{placed, row_part, State, Way, BEHIND, KINDS, ROWS_LONG, ROW_WAY, WHOLE}, Canvas, Pixels};
use nt::option::*;

pub const MENU: usize = 0;
pub const CALENDAR: usize = 1;
pub const NEWS: usize = 2;
pub const CONTROL: usize = 3;
/// Aufklappen: Damit erscheint die Suche, egal wie sich das Menü bewegt.
const SPOT: usize = 1;

pub struct Motion {
    kind: usize,
    opens: bool,
    since: u64,
    from: State,
    now: State,
    /// Wo es liegt, wenn es offen ist, von wo aus es wächst, und in welcher Richtung die Leiste liegt
    area: Rect,
    /// Dazu, was sich mit ihm zusammen bewegt: Kalender und Mitteilungen sind dabei wie eine Fläche.
    all: Rect,
    origin: (i32, i32),
    toward: (i32, i32),
    /// Sein Bild. Fehlt es oder hat sich etwas geändert, entsteht es vor dem nächsten Zeichnen neu.
    picture: Option<Surface>,
    /// Nur die Fläche, ohne das, was darauf steht, und ihre Rundung
    ground: Option<Surface>,
    radius: i32,
    /// Für diese Größe sind die Bilder gezeichnet, es ist die des Bildschirms, auf dem es am Ende liegt.
    scale: Scale,
    stale: bool,
    /// Wo im Bild jede Zeile anfängt, und das Bild, in dem sie schon so weit sind wie nach `run`
    rows: Vec<i32>,
    moved: Option<Surface>,
    run: u64,
    last: u64,
}
impl Motion {
    /// Ecke des Bilds. Durch 4 teilbar liegt sie bei jeder Darstellungsgröße genau auf einem echten Punkt.
    fn corner(area: &Rect) -> (i32, i32) {
        (area.left.div_euclid(4) * 4, area.top.div_euclid(4) * 4)
    }
    fn way(&self) -> &'static Way {
        if self.opens { &KINDS[self.kind].opens } else { &KINDS[self.kind].closes }
    }
    /// Anfang oder Ende mit dem Weg, den es hier wirklich braucht
    fn far(&self) -> State {
        let state = self.way().state;
        let length = if self.toward.0 == 0 { self.all.height() } else { self.all.width() };
        State { shift: if state.shift == BEHIND { (length + 70 + SHADOW) * 16 } else { state.shift }, ..state }
    }
    /// Wo ein Punkt gerade ist, in 1/256 Punkten eines Bildschirms dieser Größe
    fn at(&self, (x, y): (i32, i32), scale: Scale) -> (i32, i32) {
        let to = |place: i32, origin: i32, toward: i32| {
            let (place, origin) = (i64::from(scale.to(place)) * 256, i64::from(scale.to(origin)) * 256);
            let shift = i64::from(toward * self.now.shift) * 16 * i64::from(scale.percent()) / 100;
            (origin + (place + shift - origin) * i64::from(self.now.scale) / i64::from(WHOLE)) as i32
        };
        (to(x, self.origin.0, self.toward.0), to(y, self.origin.1, self.toward.1))
    }
    /// Lage im Augenblick
    fn shown(&self) -> Rect {
        let ((left, top), (right, bottom)) = (self.at((self.area.left, self.area.top), Scale::ONE), self.at((self.area.right, self.area.bottom), Scale::ONE));
        let near = |place: i32| (place + 128).div_euclid(256);
        Rect::new(near(left), near(top), near(right), near(bottom))
    }
    pub fn reach(&self) -> Rect {
        self.shown().grown(SHADOW + 1)
    }
    /// So groß muss der Kreis werden, bis alles darin liegt.
    fn radius(&self) -> i64 {
        let far = |origin: i32, from: i32, to: i32| i64::from((origin - from).abs().max((origin - to).abs()));
        let area = self.all.grown(SHADOW);
        let (x, y) = (far(self.origin.0, area.left, area.right), far(self.origin.1, area.top, area.bottom));
        ((x * x + y * y) as u64).isqrt() as i64 + 1
    }
    fn is_done(&self, now: u64) -> bool {
        now >= self.since + self.way().long && !(self.opens && KINDS[self.kind].rows && self.run < ROWS_LONG)
    }
    /// Schiebt die Zeilen im Bild dorthin, wo sie gerade sind. Ohne Speicher dafür stehen sie gleich richtig.
    fn move_rows(&mut self) {
        let scale = self.scale;
        let Some((picture, ground)) = self.picture.as_ref().zip(self.ground.as_ref()).filter(|_| KINDS[self.kind].rows && self.run < ROWS_LONG) else {
            self.moved = None;
            return;
        };
        let size = picture.bounds();
        if self.moved.as_ref().is_none_or(|image| image.bounds() != size) {
            self.moved = Surface::new(size.right, size.bottom, 0);
        }
        let Some(image) = &mut self.moved else { return };
        let (corner, line, round) = (Motion::corner(&self.area), scale.line(1), scale.size(self.radius));
        let inner = scale.rect(&self.area).moved(-scale.to(corner.0), -scale.to(corner.1)).grown(-line);
        // An den runden Ecken bleibt der Rand stehen, aber nur so weit, wie er wirklich nach innen reicht.
        let columns = |y: i32| {
            let away = round - (y - inner.top).min(inner.bottom - 1 - y);
            let edge = if away > 0 { round - ((round * round - away * away).max(0) as u32).isqrt() as i32 } else { 0 };
            (inner.left + edge) as usize..(inner.right - edge) as usize
        };
        paint::copy(ground, image);
        // Zuerst kommt, was dem Knopf am nächsten ist.
        let (count, below) = (self.rows.len(), self.origin.1 >= (self.area.top + self.area.bottom) / 2);
        for (i, &top) in self.rows.iter().enumerate() {
            let part = row_part(self.run, if below { count - 1 - i } else { i }, count);
            let alpha = (part * 255 / WHOLE) as u32;
            if alpha == 0 {
                continue;
            }
            let way = scale.size(ROW_WAY) * (WHOLE - part) / (WHOLE / 256) * if below { 1 } else { -1 };
            let (whole, rest) = (way.div_euclid(256), way.rem_euclid(256) as u32);
            let bottom = self.rows.get(i + 1).copied().unwrap_or(inner.bottom);
            for y in (top + whole).max(inner.top)..(bottom + whole).min(inner.bottom) {
                let (columns, lines) = (columns(y), [y - whole, (y - whole - 1).max(0)].map(|y| (picture.read(y), ground.read(y))));
                // Was schon angekommen ist, steht genau so im Bild. Und wo nur die Fläche ist, bleibt sie.
                if part == WHOLE {
                    image.row(y)[columns.clone()].copy_from_slice(&lines[0].0[columns]);
                    continue;
                }
                if lines.iter().all(|(all, ground)| all[columns.clone()] == ground[columns.clone()]) {
                    continue;
                }
                for (pixel, x) in image.row(y)[columns.clone()].iter_mut().zip(columns) {
                    let under = *pixel & 0xff_ffff;
                    // Die Fläche selbst bewegt sich nicht mit, durch Glas ist an jeder Stelle etwas anderes zu sehen.
                    let [now, above] = lines.map(|(all, ground)| if all[x] == ground[x] { under } else { all[x] & 0xff_ffff });
                    *pixel = *pixel & 0xff00_0000 | mix(under, mix(now, above, rest * 255 / 256), alpha);
                }
            }
        }
    }
}
/// Findet die Zeilen in einem Bild: Dazwischen ist nur die Fläche. So muss niemand wissen, was darin steht.
/// `right`: Bis dorthin zählt es, in echten Punkten. Die Vorschau daneben ist aus einem Stück.
fn rows_of(image: &Surface, ground: &Surface, right: i32, scale: Scale) -> Vec<i32> {
    let size = image.bounds();
    // Der Rand und ein Rollbalken zählen nicht.
    let across = scale.size(2) as usize..(size.right.min(right) - scale.size(8)).max(scale.size(2)) as usize;
    let (gap, least, thin) = (scale.size(3), scale.size(12), scale.size(3));
    let mut rows: Vec<i32> = Vec::new();
    let (mut from, mut empty) = (scale.size(4), gap);
    for y in scale.size(4)..size.bottom - scale.size(4) {
        if image.read(y)[across.clone()] == ground.read(y)[across.clone()] {
            empty += 1;
            continue;
        }
        // Eine dünne Linie gehört zu dem, was unter ihr steht, und die runden Ecken unten sind keine Zeile.
        if empty >= gap && (rows.is_empty() || y - from >= least && y - empty - from > thin && y + least < size.bottom) {
            // Die Lücke davor gehört schon dazu.
            rows.push(if rows.is_empty() { 0 } else { y - empty / 2 });
            from = y;
        }
        empty = 0;
    }
    rows
}

impl Desktop {
    /// Es ist gerade aufgegangen, oder geht gleich zu: Dann muss es noch da sein, damit es ein Bild davon gibt.
    pub fn begin_motion(&mut self, which: usize, opens: bool) {
        let kind = ((self.dock.look.0 & BAR_MOTION) / BAR_MOTION_ONE) as usize;
        let center = [self.popup.as_ref().map_or(Rect::default(), |popup| popup.area), self.view().map_or(Rect::default(), |view| view.area)];
        let (area, all, button) = match which {
            MENU => (self.menu_area(), self.menu_area(), self.slots().0),
            CONTROL => (center[0], center[0], if self.shows_tray() { self.tray_on(self.dock.here) } else { self.signs_on(self.dock.here) }),
            _ => (center[which - CALENDAR], center[0].join(&center[1]), self.clock_on(self.dock.here)),
        };
        // Nach dem Umzug auf einen anderen Bildschirm fängt es von vorn an.
        let old = self.end_motion(which).filter(|old| old.area == area);
        if area.is_empty() || kind >= KINDS.len() || self.is_calm() || self.lock.is_some() || !opens && !self.is_ready(&area) {
            return;
        }
        let toward = match self.dock.look.side() {
            BAR_BOTTOM => (0, 1),
            BAR_TOP => (0, -1),
            BAR_LEFT => (-1, 0),
            _ => (1, 0),
        };
        // Die Suche kommt aus keiner Leiste, sie wächst aus ihrer eigenen Mitte.
        let (button, kind) = if which == MENU && self.start.is_spot() { (area, SPOT) } else { (button, kind) };
        let origin = ((button.left + button.right) / 2, (button.top + button.bottom) / 2);
        let mut motion = Motion { kind, opens, since: time::now(), from: State::DONE, now: State::DONE, area, all, origin, toward, picture: None, ground: None, radius: self.round(which), scale: self.scale_for(&area), stale: true,
            rows: Vec::new(), moved: None,
            run: if opens { 0 } else { ROWS_LONG }, last: time::now() };
        if let Some(old) = old {
            // Während es zuging, hat sich unter dem Glas vielleicht etwas geändert.
            motion = Motion { now: old.now, run: old.run, picture: old.picture, ground: old.ground, radius: old.radius, scale: old.scale, rows: old.rows, stale: old.stale || opens, ..motion };
        } else if opens {
            motion.now = motion.far();
        }
        motion.from = motion.now;
        self.motions[which] = Some(motion);
        // Auch am Anfang kann schon etwas davon zu sehen sein.
        self.damage(self.motions[which].as_ref().map_or(area, Motion::reach));
        // Gleich ist es zu, dann gäbe es davon kein Bild mehr.
        if !opens {
            self.render_motions();
            self.renew_rows(which);
        }
    }
    /// Rundung ohne Glas
    fn round(&self, which: usize) -> i32 {
        if which == MENU { self.menu_round() } else { WINDOW_RADIUS }
    }
    /// Ab hier gleitet das Menü selbst, siehe `settle_menu`.
    pub fn end_menu_motion(&mut self) {
        self.end_motion(MENU);
    }
    fn end_motion(&mut self, which: usize) -> Option<Motion> {
        let old = self.motions[which].take()?;
        self.damage(old.reach());
        Some(old)
    }
    /// Kalender, Mitteilungen oder Kontrollzentrum liegen jetzt anders, ihre Bilder passen nicht mehr.
    pub fn end_center(&mut self) {
        [CALENDAR, NEWS, CONTROL].into_iter().for_each(|which| drop(self.end_motion(which)));
    }
    /// Beim Sperren und wenn sich der Bildschirm ändert
    pub fn end_motions(&mut self) {
        (0..self.motions.len()).for_each(|which| drop(self.end_motion(which)));
    }
    /// Darin sieht jetzt etwas anders aus.
    pub fn renew_motion(&mut self, which: usize) {
        if let Some(motion) = self.motions[which].as_mut().filter(|motion| motion.opens) {
            motion.stale = true;
            // Zu sehen ist es noch woanders als dort, wo es am Ende liegt.
            let reach = motion.reach();
            self.damage(reach);
        }
    }
    fn renew_rows(&mut self, which: usize) {
        // Ist es gerade breiter geworden, passt das alte Bild nicht mehr. Das neue macht `render_motions` vor dem nächsten Zeichnen.
        if let Some(motion) = self.motions[which].as_mut().filter(|motion| !motion.stale) {
            motion.move_rows();
        }
    }
    /// Liefert, wann das nächste Bild fällig ist.
    pub fn animate_motions(&mut self) -> Option<u64> {
        let now = time::now();
        let mut next = None;
        for which in 0..self.motions.len() {
            let Some(motion) = &mut self.motions[which] else { continue };
            let before = motion.reach();
            let (way, to) = (motion.way(), if motion.opens { State::DONE } else { motion.far() });
            motion.now = way.between(motion.from, to, now - motion.since);
            if motion.opens && KINDS[motion.kind].rows {
                // Nach dem Umkehren laufen die Zeilen dort weiter, wo sie stehen geblieben sind.
                let last = core::mem::replace(&mut motion.last, now);
                motion.run += now - last;
            }
            if motion.is_done(now) {
                self.end_motion(which);
            } else {
                next = Some(now + SECOND / 120);
                self.renew_rows(which);
            }
            let after = self.motions[which].as_ref().map_or(before, Motion::reach);
            self.damage(before.join(&after));
        }
        next
    }
    /// Bringt die Bilder auf den neuesten Stand. Reicht der Speicher nicht, ist es gleich ganz da.
    pub fn render_motions(&mut self) {
        for which in 0..self.motions.len() {
            let Some(area) = self.motions[which].as_ref().filter(|motion| motion.stale).map(|motion| motion.area) else { continue };
            self.turn_to(self.screen_of(&area));
            let (picture, ground) = self.pictures_of(which, &area);
            let radius = self.face_radius(&area, self.round(which));
            let right = self.scale.to(if which == MENU { self.list_area().right } else { area.right }) - self.scale.to(Motion::corner(&area).0);
            if picture.is_none() {
                self.end_motion(which);
            }
            if let Some(motion) = &mut self.motions[which] {
                motion.rows = picture.as_ref().zip(ground.as_ref()).filter(|_| KINDS[motion.kind].rows).map_or(Vec::new(), |(picture, ground)| rows_of(picture, ground, right, self.scale));
                (motion.picture, motion.ground, motion.radius, motion.scale, motion.stale) = (picture, ground, radius, self.scale, false);
                self.renew_rows(which);
            }
        }
        self.turn_to(0);
    }
    /// Bild davon und, wenn sich seine Zeilen einzeln bewegen, die Fläche allein
    fn pictures_of(&mut self, which: usize, area: &Rect) -> (Option<Surface>, Option<Surface>) {
        let (left, top) = Motion::corner(area);
        let place = Rect::new(-left, -top, area.right - left, area.bottom - top);
        // Der Rand ist an den Ecken schon in der Farbe da, durchsichtig wird er erst danach.
        let Some(mut image) = Surface::scaled(area.right - left, area.bottom - top, self.scale, if self.has_glass() { 0xffffff } else { tone(BORDER) }) else { return (None, None) };
        let inks = self.face_into(&mut Canvas::new(&mut image).part(&place), area, self.round(which));
        let mut ground = self.motions[which].as_ref().filter(|motion| KINDS[motion.kind].rows).and_then(|_| Surface::new(image.bounds().right, image.bounds().bottom, 0));
        if let Some(ground) = &mut ground {
            paint::copy(&image, ground);
        }
        let mut cache = core::mem::take(&mut self.cache);
        {
            let mut all = Canvas::new(&mut image);
            let canvas = &mut all.part(&place);
            match which {
                MENU => self.menu_content(canvas, &mut cache, inks),
                CALENDAR => self.calendar_content(canvas, &mut cache, inks),
                CONTROL => self.control_content(canvas, &mut cache, inks),
                _ => self.news_content(canvas, &mut cache, inks),
            }
        }
        self.cache = cache;
        let real = self.scale.rect(area).moved(-self.scale.to(left), -self.scale.to(top));
        let radius = self.scale.size(self.face_radius(area, self.round(which)));
        [Some(&mut image), ground.as_mut()].into_iter().flatten().for_each(|image| paint::cut(image, real, radius));
        (Some(image), ground)
    }
    /// Wo es am Ende liegt, leer, wenn sich nichts bewegt
    pub fn motion_area(&self, which: usize) -> Rect {
        self.motions[which].as_ref().map_or(Rect::default(), |motion| motion.area)
    }
    /// Das Glas an diesem Platz sieht anders aus. Liefert, wo das zu sehen ist. Was zugeht, behält sein letztes Bild.
    pub fn motion_changed(&mut self, place: &Rect) -> Option<Rect> {
        let motion = self.motions.iter_mut().flatten().find(|motion| motion.opens && motion.area == *place)?;
        motion.stale = true;
        Some(motion.reach())
    }
    /// Wo das zu sehen ist, was am Ende an diesem Platz liegt und sich gerade bewegt
    pub fn motion_reach(&self, place: &Rect) -> Option<Rect> {
        self.motions.iter().flatten().find(|motion| motion.area == *place).map(Motion::reach)
    }
    pub fn is_moving(&self, which: usize) -> bool {
        self.motions[which].as_ref().is_some_and(|motion| motion.opens)
    }
    /// Kommt vor den Leisten an die Reihe: Was hochgleitet, kommt hinter ihnen hervor.
    pub fn motions_into(&self, canvas: &mut Canvas) {
        // Was gerade verschwindet, gehört auf keine Aufnahme, etwa die Suche, aus der das Bildschirmfoto gestartet ist.
        for motion in self.motions.iter().flatten().filter(|motion| motion.opens || !self.camera.busy) {
            let area = motion.reach().meet(&canvas.visible());
            if area.is_empty() {
                continue;
            }
            if motion.now.circle == WHOLE {
                self.motion_into(canvas, motion);
                continue;
            }
            // Erst alles zeichnen, dann außerhalb des Kreises zurückholen, was vorher da war. In Streifen, damit es wenig Speicher braucht.
            const STRIP: i32 = 32;
            let radius = motion.radius() * 256 * i64::from(motion.now.circle) / i64::from(WHOLE) * i64::from(self.scale.percent()) / 100;
            let middle = (self.scale.to(motion.origin.0), self.scale.to(motion.origin.1));
            let mut under = Vec::new();
            for top in (area.top..area.bottom).step_by(STRIP as usize) {
                let strip = Rect { top, bottom: (top + STRIP).min(area.bottom), ..area };
                under.clear();
                canvas.rows(&strip, |_, _, row| under.extend_from_slice(row));
                self.motion_into(&mut canvas.clipped(&strip), motion);
                let mut under = under.iter();
                canvas.rows(&strip, |y, first, row| for (x, pixel) in (first..).zip(row) {
                    let Some(&under) = under.next() else { return };
                    let (x, y) = (i64::from(x - middle.0) * 256 + 128, i64::from(y - middle.1) * 256 + 128);
                    let far = x * x + y * y;
                    if far > (radius - 256).max(0).pow(2) {
                        *pixel = mix(under, *pixel, (128 + radius - (far as u64).isqrt() as i64).clamp(0, 255) as u32);
                    }
                });
            }
        }
    }
    fn motion_into(&self, canvas: &mut Canvas, motion: &Motion) {
        let Some(picture) = motion.moved.as_ref().or(motion.picture.as_ref()) else { return };
        self.face_shadow(canvas, &motion.area, motion.shown(), motion.radius, motion.now.alpha);
        let (size, (left, top)) = (picture.bounds(), motion.at(Motion::corner(&motion.area), self.scale));
        // Auf dem Bildschirm daneben ist es vielleicht anders groß als dort, wofür es gezeichnet ist.
        let (own, here) = (i64::from(motion.scale.percent()), i64::from(self.scale.percent()));
        let long = |length: i32| (i64::from(length) * 256 * here / own * i64::from(motion.now.scale) / i64::from(WHOLE)) as i32;
        placed(canvas, picture, [left, top, long(size.right), long(size.bottom)], (motion.now.alpha * 255 / WHOLE) as u32, |color| color);
    }
    /// Als hätte alles vor dieser Zeit angefangen
    #[cfg(feature = "selftest")]
    pub fn age_motions(&mut self, by: u64) {
        self.motions.iter_mut().flatten().for_each(|motion| (motion.since, motion.last) = (time::now() - by, time::now() - by));
    }
}

#[cfg(feature = "selftest")]
pub fn test() {
    use crate::println;
    let begun = time::now();
    with(|d| {
        let old = d.dock.look;
        type Toggle = fn(&mut Desktop);
        let state = |d: &Desktop, which: usize| d.motions[which].as_ref().map(|motion| motion.now);
        let step = |d: &mut Desktop, by: u64| {
            d.age_motions(by);
            let next = d.animate_motions();
            d.paint();
            next
        };
        // Jede Fassung einmal, und die ab Werk an jeder Kante. Alles mit allem dauerte zu lange.
        for (kind, side) in [(0, BAR_BOTTOM), (0, BAR_TOP), (0, BAR_LEFT), (0, BAR_RIGHT), (1, BAR_TOP), (2, BAR_LEFT), (3, BAR_RIGHT), (4, BAR_BOTTOM)] {
            d.set_bar(bar::Look(kind * BAR_MOTION_ONE | side));
            d.end_motions();
            for (which, toggle) in [(MENU, Desktop::toggle_start as Toggle), (CALENDAR, Desktop::toggle_calendar)] {
                let name = [kind, side, which as u32];
                let area = |d: &Desktop| if which == MENU { d.menu_area() } else { d.popup.as_ref().map_or(Rect::default(), |popup| popup.area) };
                d.paint();
                toggle(d);
                // Bedienen lässt es sich sofort.
                let open = area(d);
                assert!(!open.is_empty() && d.hit(open.left + 30, open.top + 70) != Hit::Nothing, "{name:?}");
                let Some(way) = KINDS.get(kind as usize).map(|kind| (&kind.opens, &kind.closes)) else {
                    assert!(state(d, which).is_none(), "Aus bewegt sich");
                    toggle(d);
                    assert!(state(d, which).is_none() && area(d).is_empty());
                    continue;
                };
                let first = state(d, which).unwrap();
                assert!((first.scale, first.alpha, first.circle) == (way.0.state.scale, way.0.state.alpha, way.0.state.circle), "{name:?}: {first:?}");
                assert!(step(d, way.0.long / 3).is_some());
                let half = state(d, which).unwrap();
                assert!(half != first && half != State::DONE, "{name:?}: {half:?}");
                // Mitten darin umkehren springt nicht.
                toggle(d);
                assert!(area(d).is_empty() && state(d, which) == Some(half), "{name:?}: springt beim Schließen");
                step(d, way.1.long / 3);
                let back = state(d, which).unwrap();
                assert!(back != half && back.scale <= half.scale && back.alpha <= half.alpha && back.shift >= half.shift && back.circle <= half.circle, "{name:?}: {back:?}");
                toggle(d);
                assert!(area(d) == open && state(d, which) == Some(back), "{name:?}: springt beim Öffnen");
                assert!(step(d, SECOND).is_none() && state(d, which).is_none(), "{name:?}: hört nicht auf");
                // Danach steht genau da, was ohne Bewegung dort stünde, und nach dem Schließen ist nichts übrig.
                let around = open.grown(SHADOW).meet(&d.all());
                let fits = |d: &mut Desktop, name: &str| assert_eq!(d.stale(&around), None, "{kind} {side} {which}: {name}");
                fits(d, "offen bleibt etwas stehen");
                toggle(d);
                assert!(step(d, way.1.long / 2).is_some() && step(d, SECOND).is_none(), "{name:?}");
                fits(d, "zu bleibt etwas stehen");
            }
        }
        // Eines geht zu, während das andere aufgeht. Was dabei getippt wird, sucht sofort.
        d.set_bar(bar::Look::default());
        d.toggle_calendar();
        d.toggle_start();
        assert!(d.motions.iter().take(2).all(Option::is_some) && d.start.open && !d.is_moving(CALENDAR));
        for c in "kons".chars() {
            d.key(Key { code: 1, scan: 1, extended: false, down: true, c: Some(c), dead: None }, &Keyboard::default());
        }
        assert!(d.start.query.with(|query| query == "kons") && d.start.selected == Some(0), "Tasten warten");
        d.close_start();
        d.end_motions();
        // Wer im Menü lostippt, sieht es in die Mitte zur Suche gleiten, und mit leerem Feld wieder zurück. Nichts bleibt dabei stehen.
        d.toggle_start();
        d.paint();
        let before = d.menu_area();
        "kons".chars().for_each(|c| d.key(Key { code: 1, scan: 1, extended: false, down: true, c: Some(c), dead: None }, &Keyboard::default()));
        assert!(d.menu_area() == before && d.start.is_spot(), "Springt, statt zu gleiten");
        let all = d.all();
        let glide = |d: &mut Desktop, by: u64| {
            d.age_glide(by);
            let next = d.animate_start();
            d.paint();
            assert_eq!(d.stale(&all), None, "Gleiten nach {} ms", by / time::MILLISECOND);
            next.is_some()
        };
        assert!(glide(d, 60 * time::MILLISECOND));
        let half = d.menu_area();
        glide(d, SECOND);
        let spot = d.menu_area();
        assert!(half != before && half != spot && spot.width() > before.width(), "{before:?} {half:?} {spot:?}");
        assert!((spot.left + spot.right - all.left - all.right).abs() <= 1, "Die Suche liegt nicht in der Mitte: {spot:?}");
        (0..4).for_each(|_| d.key(Key { code: 8, scan: 1, extended: false, down: true, c: Some('\u{8}'), dead: None }, &Keyboard::default()));
        // Mitten darin schon wieder getippt: Es geht von dort weiter, wo es gerade ist.
        assert!(glide(d, 60 * time::MILLISECOND) && !d.start.is_spot());
        let half = d.menu_area();
        d.key(Key { code: 1, scan: 1, extended: false, down: true, c: Some('k'), dead: None }, &Keyboard::default());
        assert!(d.menu_area() == half);
        d.key(Key { code: 8, scan: 1, extended: false, down: true, c: Some('\u{8}'), dead: None }, &Keyboard::default());
        glide(d, SECOND);
        assert!(d.menu_area() == before);
        d.close_start();
        d.end_motions();
        // Die Knöpfe der leeren Suche kommen hinter dem Feld hervor, erst wenn es da ist.
        d.toggle_spot();
        d.paint();
        assert!(d.is_moving(MENU) && d.chip_areas().is_empty());
        assert!(step(d, SECOND).is_none() && glide(d, 0));
        let field = d.menu_area();
        let hidden = d.chip_areas();
        glide(d, 60 * time::MILLISECOND);
        let half = d.chip_areas();
        glide(d, SECOND);
        let there = d.chip_areas();
        assert!(hidden.iter().all(|area| area.bottom <= field.bottom + 1) && there.iter().all(|area| area.top > field.bottom), "{field:?} {hidden:?} {there:?}");
        assert!(half[0].top > hidden[0].top && half[0].top < there[0].top && !glide(d, SECOND));
        d.close_start();
        d.end_motions();
        // Auch beim Hochgleiten: Was sich im Menü ändert, ist zu sehen, wo es gerade ist, nicht dort, wo es ankommt.
        d.set_bar(bar::Look(2 * BAR_MOTION_ONE));
        d.paint();
        d.toggle_start();
        step(d, KINDS[2].opens.long / 10);
        d.key(Key { code: 1, scan: 1, extended: false, down: true, c: Some('p'), dead: None }, &Keyboard::default());
        d.paint();
        let all = d.all();
        assert_eq!(d.stale(&all), None, "Tippen beim Hochgleiten");
        d.close_start();
        d.end_motions();
        d.keys = [0; 4];
        // Weniger Bewegung: alles ist gleich da und gleich weg, auch beim Sperrbild.
        d.set_bar(bar::Look(BAR_CALM));
        for _ in 0..2 {
            d.toggle_start();
            d.toggle_calendar();
            assert!(d.motions.iter().all(Option::is_none), "Bewegt sich trotzdem");
        }
        d.close_popup();
        // Dicht: Nichts vom Hintergrund scheint durch die Leiste.
        d.set_bar(bar::Look(BAR_SOLID));
        d.paint();
        let (bar, spot) = (d.scale.rect(&d.bar()), d.scale.size(4));
        let row = d.image.read(bar.top + spot);
        assert!(row[(bar.left + 20 * spot) as usize] == 0xffffff, "Durchsichtig trotz „Fest“");
        d.set_bar(old);
        d.start.ring = Default::default();
    }).unwrap();
    println!("Test Bewegungen: OK ({} ms)", (time::now() - begun) / MILLISECOND);
}
