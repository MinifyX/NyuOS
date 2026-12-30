// SPDX-License-Identifier: GPL-2.0-or-later
//! Leiste, Startmenü, Kalender und die Menüs der Leiste aus Glas, siehe `BAR_GLASS`.
//!
//! Durch Glas ist immer nur zu sehen, was unter allem Glas liegt: Hintergrund, Fenster und Meldungen. Jede Fläche merkt sich davon ihr
//! Stück und rechnet nur neu, was sich darin ändert. Deshalb entsteht ein Bild in zwei Schritten, siehe `assemble`: zuerst alles
//! darunter, danach das Glas, auch dort, wohin eine Änderung erst durch Brechung und Weichzeichnen reicht.
use super::{motion::{CALENDAR, CONTROL, MENU, NEWS}, paint::shadow, *};
use grafik::{motion::WHOLE, pane::{self, Backdrop, Glass, Inks}, Canvas};
use nt::option::{BAR_GLASS, BAR_SOLID};

/// Rundungen: Dock, Fläche mit Netz und Uhr, Leiste, Menü und kleines Menü
const ROUND_DOCK: i32 = 26;
const ROUND_STATUS: i32 = 22;
const ROUND_BAR: i32 = 20;
const ROUND_MENU: i32 = 26;
const ROUND_SMALL: i32 = 16;
/// So viel vom Bild daneben gehört dazu, sonst wäre es am Rand falsch weichgezeichnet.
const BESIDE: i32 = 16;
/// So weit um die Uhr herum wird die Tönung schwächer.
const FALL: i32 = 28;

pub struct Pane {
    /// Wo die Fläche liegt, bei einer Leiste ihr fester Platz und der Bildschirm
    place: Rect,
    bar: Option<usize>,
    /// Bildschirm, auf dem sie liegt. In dessen echten Punkten zählt `back`.
    at: usize,
    kind: Glass,
    back: Backdrop,
    /// Heller Grund? Ein Dock hat zwei Flächen. `None`, solange noch kein Bild da ist.
    light: [Option<bool>; 2],
}

/// Was von `area` um `inner` herum übrig bleibt, `inner` liegt darin.
pub fn beside(area: &Rect, inner: &Rect) -> [Rect; 4] {
    let level = Rect { top: inner.top, bottom: inner.bottom, ..*area };
    [Rect { bottom: inner.top, ..*area }, Rect { right: inner.left, ..level }, Rect { left: inner.right, ..level }, Rect { top: inner.bottom, ..*area }]
}

/// Farben auf allem, was nicht durchscheint: im Dunkeln dieselben wie auf dunklem Glas
pub fn milk() -> Inks {
    if grafik::is_dark() {
        return Inks::glass(false);
    }
    let (milk, over) = (Inks::MILK, |(color, alpha)| (tone(color), alpha));
    Inks { ink: tone(milk.ink), second: tone(milk.second), faint: tone(milk.faint), on_ink: tone(milk.on_ink), dot: over(milk.dot), plate: over(milk.plate), hover: over(milk.hover),
        line: over(milk.line), hair: over(milk.hair), field: over(milk.field), edge: over(milk.edge) }
}
impl Pane {
    pub fn at(&self) -> usize {
        self.at
    }
    /// Was sie braucht und wo sie zu sehen ist
    pub fn reach(&self, scale: Scale) -> Rect {
        scale.around(&self.back.area()).join(&self.place.grown(SHADOW))
    }
}

impl Desktop {
    pub fn has_glass(&self) -> bool {
        self.dock.look.has(BAR_GLASS)
    }
    /// Alles, was gerade aus Glas sein soll
    fn glass_places(&self) -> Vec<(Rect, Option<usize>, Glass)> {
        if !self.has_glass() || self.lock.is_some() {
            return Vec::new();
        }
        let kind = if self.has_dock() { Glass::Dock } else { Glass::Bar };
        let mut places: Vec<_> = (0..self.count_screens()).filter(|&at| !self.bar_zone(at).is_empty()).map(|at| (self.home_on(at), Some(at), kind)).collect();
        let [popup, sub, news] = self.areas_at_bar();
        let chips = self.chip_areas();
        for area in chips.into_iter().chain([self.menu_pane(), popup, sub, news, self.pill_zone(), self.care_zone(), self.loud_area(), self.motion_area(MENU), self.motion_area(CALENDAR), self.motion_area(NEWS), self.motion_area(CONTROL), self.ask_area()]) {
            if !area.is_empty() && places.iter().all(|place| place.0 != area) {
                places.push((area, None, Glass::Menu));
            }
        }
        places
    }
    /// Legt neue Flächen an und vergisst alte. Ohne Speicher bleibt es Milchglas.
    pub fn fit_panes(&mut self) {
        let wanted = self.glass_places();
        self.panes.retain(|pane| wanted.iter().any(|place| place.0 == pane.place));
        for (place, bar, kind) in wanted {
            if self.panes.iter().any(|pane| pane.place == place) {
                continue;
            }
            let at = bar.or_else(|| self.screen_at(((place.left + place.right) / 2, (place.top + place.bottom) / 2))).unwrap_or(0);
            let area = place.grown(BESIDE).meet(&self.area_on(at));
            if let Some(back) = self.on(at, |own| Backdrop::new(own.scale.rect(&area).meet(&own.image.bounds()), own.scale, kind)) {
                self.panes.push(Pane { place, bar, at, kind, back, light: [None; 2] });
                // Auch der Schatten ist jetzt ein anderer, und was sich bewegt, liegt gerade woanders.
                self.damage(place.grown(SHADOW));
                self.motion_reach(&place).into_iter().for_each(|reach| self.damage(reach));
            }
        }
    }
    /// Das Bild unter allem Glas ist in `areas` neu. Liefert, wo das Glas jetzt außerdem anders aussieht.
    pub fn update_panes(&mut self, areas: &[Rect]) -> Vec<Rect> {
        let (mut more, mut panes) = (Vec::new(), core::mem::take(&mut self.panes));
        for pane in &mut panes {
            self.turn_to(pane.at);
            let screen = self.area_on(pane.at);
            let areas = areas.iter().map(|area| area.meet(&screen)).filter(|area| !area.is_empty());
            let changes: Vec<Rect> = areas.map(|area| pane.back.take(&self.image, &self.scale.rect(&area))).filter(|area| !area.is_empty()).collect();
            let seen = pane.bar.map_or(pane.place, |at| self.bar_on(at));
            for change in &changes {
                pane.back.renew(change);
                more.push(self.scale.around(change).grown(pane.back.reach()).meet(&seen));
            }
            let faces = pane.bar.map_or([self.scale.rect(&pane.place), Rect::default()], |at| self.bar_faces(at));
            let light = [0, 1].map(|i| Some(pane.back.is_light(&faces[i], pane.light[i])));
            if light != pane.light {
                pane.light = light;
                more.push(pane.bar.map_or(pane.place, |at| self.bar_reach(at)));
            } else if changes.is_empty() {
                continue;
            }
            more.extend(self.motion_changed(&pane.place));
        }
        self.turn_to(0);
        self.panes = panes;
        more.retain(|area| !area.is_empty());
        more
    }
    /// Die Fläche an diesem Platz und ob sie hell ist
    fn pane_at(&self, place: &Rect) -> Option<(&Pane, bool)> {
        self.panes.iter().find(|pane| pane.place == *place).and_then(|pane| Some((pane, pane.light[0]?)))
    }
    /// Kann gleich gezeichnet werden, was hier liegt? Neues Glas hat noch kein Bild.
    pub fn is_ready(&self, place: &Rect) -> bool {
        !self.has_glass() || self.pane_at(place).is_some()
    }

    /// Eine Leiste ist eine Fläche, ein Dock zwei. In echten Punkten
    fn bar_faces(&self, at: usize) -> [Rect; 2] {
        if self.has_dock() { self.dock_faces(at) } else { [self.scale.rect(&self.bar_on(at)), Rect::default()] }
    }
    /// Farben auf der Leiste, `part` 1 ist die Fläche mit Netz und Uhr neben einem Dock
    pub fn inks(&self, at: usize, part: usize) -> Inks {
        self.panes.iter().find(|pane| pane.bar == Some(at)).and_then(|pane| pane.light[part]).map_or_else(milk, Inks::glass)
    }
    /// Fläche der Leiste mit ihrem Schatten. `frame` und `strength` gelten für den Schatten bei Milchglas.
    pub fn bar_face_into(&self, canvas: &mut Canvas, at: usize, part: usize, frame: Rect, strength: i32) {
        let (scale, face) = (self.scale, self.bar_faces(at)[part]);
        let glass = self.panes.iter().find(|pane| pane.bar == Some(at)).and_then(|pane| Some((pane, pane.light[part]?)));
        let Some((pane, light)) = glass else {
            let round = self.dock.look.grown(if self.has_dock() { dock::RADIUS } else { BAR_RADIUS });
            shadow(canvas, frame, round, strength);
            let (radius, line) = (scale.size(round), scale.line(1));
            // Vom Rand bleibt nur zu sehen, was die Fläche darin nicht deckt. An ihren runden Ecken scheint er durch.
            let covered = face.grown(-line);
            let covered = Rect { left: covered.left + radius, right: covered.right - radius, ..covered };
            self.glass_around(canvas, &face, radius, 240, &covered);
            return self.glass(canvas, &face.grown(-line), radius - line, if self.dock.look.has(BAR_SOLID) { 255 } else { 190 });
        };
        let round = match pane.kind {
            Glass::Dock if part == 0 => ROUND_DOCK,
            Glass::Dock => ROUND_STATUS,
            _ => ROUND_BAR,
        };
        let radius = scale.size(self.dock.look.grown(round)).min(face.width().min(face.height()) / 2);
        pane::shadow(canvas, &face, radius, scale, 255);
        // Zu lesen sind nur Startzeichen und Uhr, sonst bleibt es klar.
        let (start, clock) = (scale.rect(&self.slots_on(at).0), scale.rect(&self.clock_on(at).grown(-8)));
        let words = [(if part == 0 { start } else { clock }, scale.size(FALL), 0), (clock, scale.size(FALL), 0)];
        pane.back.draw(canvas, &face, radius, light, &words[..if self.has_dock() { 1 } else { 2 }]);
    }

    /// Rundung eines Menüs, das ohne Glas `radius` hat
    pub fn face_radius(&self, area: &Rect, radius: i32) -> i32 {
        match self.pane_at(area) {
            Some(_) if radius < WINDOW_RADIUS => ROUND_SMALL,
            Some(_) => ROUND_MENU,
            None => radius,
        }
    }
    /// Fläche eines Menüs. Liefert die Farben für alles darauf.
    pub fn face_into(&self, canvas: &mut Canvas, area: &Rect, radius: i32) -> Inks {
        self.face_part(canvas, area, area, self.face_radius(area, radius))
    }
    /// Dasselbe für eine von mehreren Flächen auf demselben Stück Glas `place`
    pub fn face_part(&self, canvas: &mut Canvas, place: &Rect, area: &Rect, radius: i32) -> Inks {
        let Some((pane, light)) = self.pane_at(place) else {
            canvas.field(area, radius, tone(BORDER), tone(SURFACE));
            return milk();
        };
        let scale = self.scale;
        let real = scale.rect(area);
        // Der ruhige Grund für die Schrift hat dieselbe Mitte der Ecken wie das Menü, sonst stünde ein eckiges Feld in einem runden.
        // Auf einer Pille steht sie bis nah an den Rand.
        let inset = if place == area { radius / 2 + 1 } else { 6 };
        let words = scale.rect(&area.grown(-inset));
        let round = scale.size(radius).min(real.width().min(real.height()) / 2);
        pane.back.draw(canvas, &real, round, light, &[(words, scale.size(8), (round - scale.size(inset)).max(0))]);
        Inks::glass(light)
    }
    /// Sein Schatten. Gerade liegt es vielleicht noch woanders, bei `frame`, und ist erst zu `part` von `WHOLE` da.
    pub fn face_shadow(&self, canvas: &mut Canvas, area: &Rect, frame: Rect, radius: i32, part: i32) {
        if self.pane_at(area).is_none() {
            return shadow(canvas, frame, radius, 72 * part / WHOLE);
        }
        let real = self.scale.rect(&frame);
        let radius = self.scale.size(self.face_radius(area, radius)).min(real.width().min(real.height()) / 2);
        pane::shadow(canvas, &real, radius, self.scale, (255 * part / WHOLE) as u32);
    }
    /// Schatten zu `face_part`
    pub fn shade(&self, canvas: &mut Canvas, place: &Rect, area: &Rect, radius: i32) {
        if self.pane_at(place).is_none() {
            return shadow(canvas, *area, radius, 72);
        }
        pane::shadow(canvas, &self.scale.rect(area), self.scale.size(radius), self.scale, 255);
    }
    /// Alles Gemerkte weg, damit das nächste Bild wirklich neu gerechnet ist. Liefert, wo es fehlt.
    #[cfg(feature = "selftest")]
    pub fn forget_panes(&mut self) -> Rect {
        let scales: Vec<Scale> = (0..self.count_screens()).map(|at| self.scale_on(at)).collect();
        self.panes.iter_mut().fold(Rect::default(), |all, pane| {
            pane.back = Backdrop::new(pane.back.area(), scales[pane.at], pane.kind).unwrap();
            all.join(&scales[pane.at].around(&pane.back.area()))
        })
    }
}

/// Durch das Glas ist das Fenster dahinter zu sehen, auch wenn es sich bewegt, und gesperrt ist nichts davon da.
#[cfg(feature = "selftest")]
pub fn test() {
    use nt::option::BAR_DOCK;
    with(|d| {
        d.show_console();
        let (old, id, pointer) = (d.dock.look, d.active, d.pointer);
        let (frame, all) = (d.find(id).unwrap().frame, d.all());
        d.to(5, 5);
        let place = |d: &mut Desktop, frame: Rect| {
            d.set_frame(id, frame).unwrap();
            let window = d.window(id).unwrap();
            let all = window.image.bounds();
            Canvas::new(&mut window.image).real().fill(&all, 0);
            d.damage(frame);
            d.paint();
        };
        // Summe der Helligkeit einer Fläche
        let sum = |d: &Desktop, area: Rect| {
            let real = d.scale.rect(&area);
            (real.top..real.bottom).flat_map(|y| d.image.read(y)[real.left as usize..real.right as usize].iter()).map(|&color| u64::from(color >> 8 & 255)).sum::<u64>()
        };
        for look in [BAR_GLASS, BAR_GLASS | BAR_DOCK] {
            d.set_bar(bar::Look(look | nt::option::BAR_MOTION_NONE));
            for toggle in [None, Some(Desktop::toggle_start as fn(&mut Desktop)), Some(Desktop::toggle_calendar)] {
                if let Some(toggle) = toggle {
                    toggle(d);
                }
                place(d, Rect::sized(0, 0, 300, 100));
                let area = [d.menu_area(), d.areas_at_bar()[0], d.status_or_bar()].into_iter().find(|area| !area.is_empty()).unwrap();
                let before = sum(d, area);
                // Ein schwarzes Fenster ganz dahinter, dann nur ein Stück weit, zuletzt wieder weg
                place(d, area.grown(40));
                let dark = sum(d, area);
                assert!(dark + dark / 20 < before, "{look:#x}: Das Fenster scheint nicht durch: {dark} statt {before}");
                assert_eq!(d.stale(&all), None, "{look:#x}: ganz dahinter");
                place(d, area.moved(area.width() / 2, 30));
                assert_eq!(d.stale(&all), None, "{look:#x}: ein Stück dahinter");
                place(d, Rect::sized(0, 0, 300, 100));
                // Im Kalender steht vielleicht schon die nächste Sekunde.
                let after = sum(d, area);
                assert!(after.abs_diff(before) < before / 200, "{look:#x}: Vom Fenster bleibt etwas: {after} statt {before}");
                assert_eq!(d.stale(&all), None, "{look:#x}: wieder weg");
                if let Some(toggle) = toggle {
                    toggle(d);
                }
            }
        }
        d.lock(true);
        d.finish_passage();
        d.paint();
        assert!(d.panes.is_empty(), "Gesperrt bleibt Glas übrig");
        d.unlock();
        d.finish_passage();
        d.set_bar(old);
        d.set_frame(id, frame).unwrap();
        d.console.front().unwrap().redraw();
        d.pointer = pointer;
        d.damage(all);
        d.look();
        d.paint();
    }).unwrap();
    crate::println!("Test Glas: OK");
}
#[cfg(feature = "selftest")]
impl Desktop {
    /// Die Uhr eines Docks, sonst die ganze Leiste
    fn status_or_bar(&self) -> Rect {
        if self.has_dock() { self.status_on(0) } else { self.home() }
    }
}
