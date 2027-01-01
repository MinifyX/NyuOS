// SPDX-License-Identifier: GPL-2.0-or-later
//! Fenster einrasten: Wer eines an den Rand oder in eine Ecke zieht, sieht vorher, welchen Platz es dort bekommt. An den Seiten ist es
//! eine Hälfte, in den Ecken ein Viertel, oben die ganze Fläche und unten ein Drittel. Wieder weggezogen hat es seine alte Größe.
use super::*;
use grafik::{motion::{Curve, WHOLE}, Canvas};

/// So nah am Rand zählt es. Liegt daneben ein weiterer Bildschirm, hält der Zeiger dort nicht von selbst an.
const NEAR: i32 = 2;
const NEAR_NEXT: i32 = 10;
/// So lang ist an jedem Rand der Teil, der zur Ecke gehört
const CORNER: i32 = 140;
/// So weit muss die Maus, bevor sich ein eingerastetes oder großes Fenster löst.
const LOOSE: i32 = 6;
const GROWS: u64 = 200 * MILLISECOND;
const EASE: Curve = Curve([160, 1000, 300, 1000]);
/// Abstand der Vorschau zum Rand ihres Platzes
const INSET: i32 = 6;

/// Ein Platz auf der Arbeitsfläche
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Zone {
    Whole,
    /// Rechts?
    Half(bool),
    /// Rechts? Unten?
    Quarter(bool, bool),
    Third(u8),
    /// Zwei Drittel. Rechts?
    Wide(bool),
}
impl Zone {
    const PARTS: [Self; 11] = [Self::Half(false), Self::Half(true), Self::Quarter(false, false), Self::Quarter(true, false),
        Self::Quarter(false, true), Self::Quarter(true, true), Self::Third(0), Self::Third(1), Self::Third(2), Self::Wide(false), Self::Wide(true)];
    pub fn of(frame: &Rect, work: &Rect, least: (i32, i32)) -> Option<Self> {
        Self::PARTS.into_iter().find(|zone| zone.fit(work, least) == *frame)
    }
    /// Was der Platz nicht hergibt, ragt nach innen, damit das ganze Fenster zu sehen bleibt.
    pub fn fit(self, work: &Rect, least: (i32, i32)) -> Rect {
        let place = self.on(work);
        let (width, height) = (place.width().max(least.0.min(work.width())), place.height().max(least.1.min(work.height())));
        Rect::sized(place.left.min(work.right - width), place.top.min(work.bottom - height), width, height)
    }
    /// Wo er liegt. Hochkant liegen die Drittel übereinander.
    pub fn on(self, work: &Rect) -> Rect {
        let (across, down) = ((work.left + work.right) / 2, (work.top + work.bottom) / 2);
        let side = |right| if right { Rect { left: across, ..*work } } else { Rect { right: across, ..*work } };
        match self {
            Self::Whole => *work,
            Self::Half(right) => side(right),
            Self::Quarter(right, low) => if low { Rect { top: down, ..side(right) } } else { Rect { bottom: down, ..side(right) } },
            Self::Wide(right) => Self::Third(u8::from(right)).on(work).join(&Self::Third(1 + u8::from(right)).on(work)),
            Self::Third(at) => {
                let part = |low: i32, high: i32, at: i32| low + (high - low) * at / 3;
                let at = i32::from(at);
                if work.width() >= work.height() {
                    Rect { left: part(work.left, work.right, at), right: part(work.left, work.right, at + 1), ..*work }
                } else {
                    Rect { top: part(work.top, work.bottom, at), bottom: part(work.top, work.bottom, at + 1), ..*work }
                }
            }
        }
    }
}

/// Die Vorschau
struct Hint {
    window: u32,
    zone: Zone,
    from: Rect,
    goal: Rect,
    now: Rect,
    since: u64,
}
#[derive(Default)]
pub struct Snap {
    /// Der Benutzer will es nicht.
    pub off: bool,
    /// Wo das Ziehen anfing, bis sich der Zeiger weit genug bewegt hat
    from: Option<(i32, i32)>,
    hint: Option<Hint>,
    /// Wie das Fenster lag, bevor es jemand anfasste: Nummer, Lage, alte Größe und ob es den Bildschirm füllte
    before: Option<(u32, Rect, Rect, bool)>,
    /// Fenster lassen sich nicht überall anfassen.
    pub no_grab: bool,
    /// Mit dieser Taste der Maus hält der Benutzer gerade eines irgendwo fest.
    pub grabbed: Option<u8>,
}

impl Desktop {
    /// Auf welchem Platz seines Bildschirms dieses Fenster liegt
    pub fn zone_of(&self, frame: &Rect, least: (i32, i32)) -> Option<Zone> {
        Zone::of(frame, &self.work_on(self.screen_of(frame)), least)
    }
    /// Das Programm nennt seine kleinste Größe. Liegt das Fenster schon auf einem zu kleinen Platz, wächst es.
    pub fn set_smallest(&mut self, id: u32, new: (i32, i32)) {
        let Some(window) = self.window(id) else { return };
        let old = core::mem::replace(&mut window.smallest, new);
        let (frame, free) = (window.frame, window.has(RESIZABLE) && !window.has(MAXIMIZED));
        if old == new || !free || self.drag.is_some() {
            return;
        }
        if let Some(zone) = self.zone_of(&frame, old) {
            let work = self.work_on(self.screen_of(&frame));
            let _ = self.set_frame(id, zone.fit(&work, new));
        }
    }
    /// Legt es auf einen Platz. Reicht der Speicher nicht, bleibt es, wo es ist.
    pub fn settle(&mut self, id: u32, screen: usize, zone: Zone) {
        let Some(window) = self.find(id) else { return };
        let least = window.smallest;
        let before = if window.has(MAXIMIZED) || self.zone_of(&window.frame, least).is_some() { window.normal } else { window.frame };
        self.glide(id, |own| {
            if zone == Zone::Whole {
                // Es wird auf dem Bildschirm groß, auf dem es liegt.
                if own.find(id).is_some_and(|window| own.screen_of(&window.frame) != screen) {
                    let _ = own.set_frame(id, Zone::Half(false).on(&own.work_on(screen)));
                }
                own.fill(id, true);
            } else {
                own.fill(id, false);
                if own.set_frame(id, zone.fit(&own.work_on(screen), least)).is_err() {
                    return;
                }
            }
            if let Some(window) = own.window(id) {
                window.normal = before;
            }
        });
        self.send(id, EVENT_LEAST, 0, 0);
    }

    /// Mit gehaltener Starttaste lässt sich ein Fenster überall anfassen: links verschiebt es, rechts zieht es an der nächsten Ecke.
    /// Was den Bildschirm füllt, bekommt seine Klicks weiter selbst. Mit der Vorlage vom Mac gehört ⌃ dazu, denn ⌘ und Klick brauchen
    /// dort die Programme.
    pub fn grab(&mut self, bit: u8) -> bool {
        let Hit::Window(id, _) = self.under else { return false };
        if self.snap.no_grab || self.windows_key.is_none() || !matches!(bit, 1 | 2) || self.buttons != bit || self.lock.is_some() || shortcuts::template().is_mac() && self.keys[0] >> 0x11 & 1 == 0 {
            return false;
        }
        let Some(window) = self.find(id).filter(|window| window.is_shown() && !window.has(DISABLED | POPUP) && !window.is_backdrop()) else { return false };
        let (frame, (x, y)) = (window.frame, self.pointer);
        let fixed = window.has(MAXIMIZED) || !window.has(RESIZABLE);
        if !window.has(MAXIMIZED) && frame.meet(&self.area_on(self.screen_of(&frame))) == self.area_on(self.screen_of(&frame)) {
            return false;
        }
        // Das Menü geht nachher nicht auf.
        self.windows_key = Some(false);
        self.activate(id);
        self.end_capture();
        self.snap.grabbed = Some(bit);
        self.drag = Some(match bit {
            1 => {
                self.snap.from = Some(self.pointer);
                Drag::Move(id, x - frame.left, y - frame.top)
            }
            _ if fixed => Drag::Ignore,
            _ => {
                let across = if x < (frame.left + frame.right) / 2 { 1 } else { 2 };
                Drag::Resize(id, across | if y < (frame.top + frame.bottom) / 2 { 4 } else { 8 }, self.pointer, frame)
            }
        });
        self.remember_place(id);
        if matches!(self.drag, Some(Drag::Resize(..))) {
            self.send(id, EVENT_LEAST, 0, 0);
        }
        self.damage(grafik::pointer_area(self.pointer));
        true
    }
    pub fn let_grabbed_go(&mut self) {
        self.snap.grabbed = None;
        if let Some(Drag::Move(id, ..)) = self.end_drag() {
            self.release_snap(id);
        }
    }
    pub fn begin_snap(&mut self, id: u32) {
        self.snap.from = Some(self.pointer);
        self.remember_place(id);
    }
    pub fn remember_place(&mut self, id: u32) {
        self.snap.before = self.find(id).map(|window| (id, window.frame, window.normal, window.has(MAXIMIZED)));
    }
    /// Esc beim Ziehen: Das Fenster geht dorthin zurück, wo es war. `false`: Es wird keines gezogen.
    pub fn drop_back(&mut self) -> bool {
        let Some(Drag::Move(id, ..) | Drag::Resize(id, ..)) = self.drag else { return false };
        self.end_drag();
        self.hide_snap();
        self.snap.from = None;
        // Die Maustaste ist noch unten, ihr Loslassen geht niemanden mehr etwas an.
        self.drag = Some(Drag::Ignore);
        let Some((_, frame, normal, whole)) = self.snap.before.take().filter(|before| before.0 == id) else { return true };
        self.glide(id, |own| {
            let _ = own.set_frame(id, frame);
            own.fill(id, whole);
            if let Some(window) = own.window(id) {
                window.normal = normal;
            }
        });
        true
    }
    /// Ein eingerastetes oder großes Fenster bekommt beim Ziehen seine alte Größe, und der Zeiger bleibt auf der Titelleiste.
    /// `None`: Noch bewegt sich nichts.
    pub fn loosen(&mut self, id: u32, (dx, dy): (i32, i32)) -> Option<(i32, i32)> {
        let (window, (x, y)) = (self.find(id)?, self.pointer);
        let Some(from) = self.snap.from else { return Some((dx, dy)) };
        let (frame, normal, whole) = (window.frame, window.normal, window.has(MAXIMIZED));
        if !whole && self.zone_of(&frame, window.smallest).is_none() {
            self.snap.from = None;
            return Some((dx, dy));
        }
        if (x - from.0).abs().max((y - from.1).abs()) < LOOSE {
            return None;
        }
        self.snap.from = None;
        let dx = (i64::from(dx) * i64::from(normal.width()) / i64::from(frame.width().max(1))) as i32;
        // Mitten im Fenster angefasst, bleibt der Zeiger auch dort.
        let dy = if dy < TITLE_BAR { dy } else { (i64::from(dy) * i64::from(normal.height()) / i64::from(frame.height().max(1))) as i32 };
        let dy = dy.min(normal.height() - 1);
        let new = Rect::sized(x - dx, y - dy, normal.width(), normal.height());
        if whole {
            if let Some(window) = self.window(id) {
                window.normal = new;
            }
            self.fill(id, false);
        } else {
            let _ = self.set_frame(id, new);
        }
        Some((dx, dy))
    }
    /// Welcher Platz zum Zeiger gehört
    fn zone_at(&self, id: u32) -> Option<(usize, Zone)> {
        let window = self.find(id).filter(|window| !self.snap.off && window.has(RESIZABLE) && window.has(CAPTION))?;
        let (x, y) = self.pointer;
        let screen = self.screen_at((x, y))?;
        let area = self.area_on(screen);
        let near = |next: (i32, i32)| if self.screen_at(next).is_some() { NEAR_NEXT } else { NEAR };
        let left = x - area.left < near((area.left - 1, y));
        let right = area.right - x <= near((area.right, y));
        let top = y - area.top < near((x, area.top - 1));
        let bottom = area.bottom - y <= near((x, area.bottom));
        let (wide, tall) = (CORNER.min(area.width() / 5), CORNER.min(area.height() / 5));
        let (west, east, north, south) = (x - area.left < wide, area.right - x <= wide, y - area.top < tall, area.bottom - y <= tall);
        let zone = if left || right {
            if north || south { Zone::Quarter(right, south) } else { Zone::Half(right) }
        } else if (top || bottom) && (west || east) {
            Zone::Quarter(east, bottom)
        } else if top {
            Zone::Whole
        } else if bottom {
            Zone::Third(((x - area.left) * 3 / area.width().max(1)).clamp(0, 2) as u8)
        } else {
            return None;
        };
        let place = zone.on(&self.work_on(screen));
        let fits = if zone == Zone::Whole { window.has(MAXIMIZABLE) } else { place.width() >= MIN_SIZE.0 && place.height() >= MIN_SIZE.1 };
        fits.then_some((screen, zone))
    }
    /// Nach jeder Bewegung beim Ziehen
    pub fn show_snap(&mut self, id: u32) {
        let Some((screen, zone)) = self.zone_at(id) else { return self.hide_snap() };
        let least = self.find(id).map_or((0, 0), |window| window.smallest);
        let goal = zone.fit(&self.work_on(screen), least).grown(-INSET);
        if self.snap.hint.as_ref().is_some_and(|hint| hint.goal == goal && hint.window == id) {
            return;
        }
        // Von einem Platz zum nächsten geht es dort weiter, wo die Vorschau gerade ist.
        let from = self.snap.hint.take().map(|hint| hint.now).or_else(|| self.find(id).map(|window| window.frame)).unwrap_or(goal);
        self.damage(from);
        let now = if self.is_calm() { goal } else { from };
        self.damage(now);
        self.snap.hint = Some(Hint { window: id, zone, from, goal, now, since: time::now() });
    }
    pub fn hide_snap(&mut self) {
        if let Some(hint) = self.snap.hint.take() {
            self.damage(hint.now);
        }
    }
    /// Losgelassen
    pub fn release_snap(&mut self, id: u32) {
        let found = self.snap.hint.as_ref().filter(|hint| hint.window == id).map(|hint| hint.zone);
        self.hide_snap();
        if let (Some(zone), Some(screen)) = (found, self.screen_at(self.pointer)) {
            self.settle(id, screen, zone);
        }
    }
    /// Wann das nächste Bild fällig ist
    pub fn animate_snap(&mut self) -> Option<u64> {
        if !matches!(self.drag, Some(Drag::Move(..))) {
            // Ein Menü oder das Sperrbild kam dazwischen.
            self.hide_snap();
        }
        let now = time::now();
        let hint = self.snap.hint.as_mut().filter(|hint| hint.now != hint.goal)?;
        let gone = now.saturating_sub(hint.since).min(GROWS);
        let part = i64::from(EASE.at((gone * WHOLE as u64 / GROWS) as i32));
        let at = |from: i32, to: i32| from + (i64::from(to - from) * part / i64::from(WHOLE)) as i32;
        let (from, goal, old) = (hint.from, hint.goal, hint.now);
        let new = if gone == GROWS { goal } else { Rect::new(at(from.left, goal.left), at(from.top, goal.top), at(from.right, goal.right), at(from.bottom, goal.bottom)) };
        hint.now = new;
        self.damage(old);
        self.damage(new);
        (new != goal).then_some(now + SECOND / 60)
    }
    pub fn snap_area(&self) -> Option<Rect> {
        self.snap.hint.as_ref().map(|hint| hint.now)
    }
    /// Unter dem Fenster, das gezogen wird
    pub fn snap_into(&self, canvas: &mut Canvas, id: u32) {
        if let Some(hint) = self.snap.hint.as_ref().filter(|hint| hint.window == id && !self.camera.busy) {
            let color = grafik::accent(self.tint);
            paint::field(canvas, &hint.now, WINDOW_RADIUS, 2, (color, 220), (color, 72));
        }
    }
}

/// `id` ist ein Fenster des Tests, das zu sehen ist und eine Titelleiste hat.
#[cfg(feature = "selftest")]
pub fn test(id: u32) {
    let work = Rect::new(0, 0, 1280, 740);
    assert!(Zone::Half(true).on(&work) == Rect::new(640, 0, 1280, 740) && Zone::Quarter(false, true).on(&work) == Rect::new(0, 370, 640, 740));
    let thirds = |work: &Rect| [0, 1, 2].map(|at| Zone::Third(at).on(work));
    for work in [work, Rect::new(5, 7, 1284, 747), Rect::new(0, 0, 700, 1281)] {
        let [one, two, three] = thirds(&work);
        assert!(one.join(&two).join(&three) == work && one.meet(&two).is_empty() && two.meet(&three).is_empty());
        assert!(if work.width() > work.height() { one.right == two.left } else { one.bottom == two.top });
    }
    // On a real 4K screen: one mask for this would need more memory in one piece than the kernel has, and that used to stop everything.
    let all = Rect::new(0, 0, 2560, 1440);
    let mut large = Surface::scaled(all.right, all.bottom, Scale::new(150), 0).unwrap();
    let canvas = &mut Canvas::new(&mut large);
    paint::field(canvas, &all.grown(-INSET), WINDOW_RADIUS, 2, (0xff_ffff, 255), (0xff_ffff, 128));
    paint::plate(canvas, &all, WINDOW_RADIUS, (0, 0));
    grafik::scene::pale(canvas, &all, WINDOW_RADIUS, 0, 0);
    assert!(large.read(0)[1920] == 0 && large.read(10)[1920] == 0xff_ffff && large.read(1080)[1920] == 0x80_8080 && large.read(2149)[1920] == 0xff_ffff);
    drop(large);
    with(|d| {
        d.end_drag();
        d.restore(id);
        d.maximize(id, false);
        d.end_flights();
        let (area, work, old, off) = (d.area_on(0), d.work_on(0), Rect::sized(200, 120, 400, 300), d.snap.off);
        d.snap.off = false;
        d.activate(id);
        d.set_frame(id, old).unwrap();
        let resizable = d.find(id).unwrap().style;
        d.window(id).unwrap().style |= RESIZABLE | MAXIMIZABLE;
        let grab = |d: &mut Desktop| {
            let frame = d.frame(id);
            d.click.1 = 0;
            d.to(frame.left + 60, frame.top + 12);
            d.buttons(1);
        };
        let (right, low) = (area.right - 1, area.bottom - 1);
        for (to, zone) in [((0, 300), Zone::Half(false)), ((right, 300), Zone::Half(true)), ((0, 0), Zone::Quarter(false, false)), ((right, 5), Zone::Quarter(true, false)),
            ((3, low), Zone::Quarter(false, true)), ((right, low), Zone::Quarter(true, true)), ((area.width() / 2, 0), Zone::Whole), ((area.width() / 3 - 20, low), Zone::Third(0)),
            ((area.width() / 2, low), Zone::Third(1)), ((area.width() * 2 / 3 + 20, low), Zone::Third(2))] {
            grab(d);
            d.to(400, 300);
            assert!(d.snap.hint.is_none() && (d.frame(id).width(), d.frame(id).height()) == (400, 300), "{zone:?}: Die alte Größe fehlt: {:?}", d.frame(id));
            d.to(to.0, to.1);
            assert!(d.snap.hint.as_ref().is_some_and(|hint| hint.zone == zone), "{zone:?}: keine Vorschau");
            for _ in 0..4 {
                d.snap.hint.as_mut().unwrap().since -= GROWS / 3;
                d.animate_snap();
                d.paint();
                assert_eq!(d.stale(&area), None, "{zone:?}: Die Vorschau lässt etwas stehen");
            }
            assert!(d.animate_snap().is_none());
            d.buttons(0);
            assert!(d.snap.hint.is_none() && d.frame(id) == zone.on(&work) && d.find(id).unwrap().has(MAXIMIZED) == (zone == Zone::Whole), "{zone:?}: {:?}", d.frame(id));
            d.end_flights();
            d.paint();
            assert_eq!(d.stale(&area), None, "{zone:?}: Nach dem Einrasten bleibt etwas stehen");
        }
        // Nur angeklickt bleibt es, wo es ist. Wer es wieder wegzieht, landet nirgends.
        let there = d.frame(id);
        grab(d);
        d.to(d.pointer.0 + 2, d.pointer.1);
        d.buttons(0);
        assert!(d.frame(id) == there);
        grab(d);
        d.to(0, 300);
        d.to(300, 300);
        d.buttons(0);
        assert!(d.snap.hint.is_none() && d.zone_of(&d.frame(id), (0, 0)).is_none());
        // Esc bricht ab, beim Verschieben wie beim Ziehen am Rand, und das Loslassen danach tut nichts.
        let escape = |d: &mut Desktop| for down in [true, false] {
            d.key(Key { code: 0x1b, scan: 1, extended: false, down, c: None, dead: None }, &Keyboard::default());
        };
        d.set_frame(id, old).unwrap();
        for zone in [None, Some(Zone::Half(true)), Some(Zone::Whole)] {
            if let Some(zone) = zone {
                d.settle(id, 0, zone);
                d.end_flights();
            }
            let (frame, normal) = (d.frame(id), d.find(id).unwrap().normal);
            grab(d);
            d.to(300, 320);
            d.to(0, 300);
            assert!(d.snap.hint.is_some() && d.frame(id) != frame);
            escape(d);
            assert!(d.snap.hint.is_none() && d.keys[0] >> 0x1b & 1 == 0 && d.held[0] >> 0x1b & 1 == 0, "Esc hängt");
            d.to(200, 200);
            d.buttons(0);
            d.end_flights();
            let window = d.find(id).unwrap();
            assert!(d.drag.is_none() && window.frame == frame && (zone.is_none() || window.normal == normal) && window.has(MAXIMIZED) == (zone == Some(Zone::Whole)), "{zone:?}: {:?}", window.frame);
        }
        d.maximize(id, false);
        d.end_flights();
        d.set_frame(id, old).unwrap();
        d.to(old.right - 1, old.bottom - 1);
        d.buttons(1);
        d.to(old.right + 40, old.bottom + 40);
        assert!(d.frame(id) != old);
        escape(d);
        d.buttons(0);
        d.end_flights();
        assert!(d.frame(id) == old && d.drag.is_none(), "{:?}", d.frame(id));
        // Mit der Starttaste überall: links verschiebt, rechts zieht an der nächsten Ecke. Das Programm merkt davon nichts.
        d.set_frame(id, old).unwrap();
        let (keyboard, hold) = (Keyboard::default(), |down| Key { code: 0x5b, scan: 1, extended: true, down, c: None, dead: None });
        d.key(hold(true), &keyboard);
        d.to(300, 250);
        d.buttons(1);
        d.to(340, 280);
        d.buttons(0);
        assert!(d.frame(id) == old.moved(40, 30), "{:?}", d.frame(id));
        d.set_frame(id, old).unwrap();
        for (from, wanted) in [((210, 130), Rect::new(190, 135, 600, 420)), ((590, 130), Rect::new(200, 135, 590, 420)), ((210, 400), Rect::new(190, 120, 600, 435)), ((590, 400), Rect::new(200, 120, 590, 435))] {
            d.to(from.0, from.1);
            d.buttons(2);
            d.to(from.0 - 10, from.1 + 15);
            d.buttons(0);
            assert!(d.frame(id) == wanted, "{from:?}: {:?}", d.frame(id));
            d.set_frame(id, old).unwrap();
        }
        d.key(hold(false), &keyboard);
        assert!(!d.start.open && d.drag.is_none() && d.snap.grabbed.is_none());
        // Mindestgröße des Programms: Die Maus zieht nicht darunter, auf einem zu kleinen Platz ragt es nach innen.
        d.set_smallest(id, (380, 290));
        assert!(d.frame(id) == old);
        d.to(old.right - 1, old.bottom - 1);
        d.buttons(1);
        d.to(old.left + 200, old.top + 200);
        d.buttons(0);
        assert!(d.frame(id) == Rect::sized(old.left, old.top, 380, 290), "{:?}", d.frame(id));
        d.set_frame(id, old).unwrap();
        d.settle(id, 0, Zone::Quarter(true, true));
        d.end_flights();
        let corner = Zone::Quarter(true, true).on(&work);
        assert!(d.frame(id) == corner);
        // Die Antwort kommt erst nach dem Einrasten.
        let large = (corner.width() + 50, corner.height() + 30);
        d.set_smallest(id, large);
        assert!(d.frame(id) == Rect::new(corner.left - 50, corner.top - 30, corner.right, corner.bottom), "{:?}", d.frame(id));
        assert!(d.zone_of(&d.frame(id), large) == Some(Zone::Quarter(true, true)) && d.find(id).unwrap().normal == old);
        d.set_smallest(id, (0, 0));
        assert!(d.frame(id) == corner);
        d.set_frame(id, old).unwrap();
        assert!(Zone::Half(false).fit(&work, (9999, 9999)) == work);
        // Ausgeschaltet, und eines mit fester Größe
        for fixed in [false, true] {
            d.snap.off = !fixed;
            if fixed {
                d.window(id).unwrap().style &= !RESIZABLE;
            }
            grab(d);
            d.to(0, 300);
            assert!(d.snap.hint.is_none());
            d.to(300, 300);
            d.buttons(0);
        }
        let window = d.window(id).unwrap();
        window.style = resizable;
        d.snap.off = off;
        d.set_frame(id, old).unwrap();
    });
}
