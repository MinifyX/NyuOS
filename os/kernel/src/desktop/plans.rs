// SPDX-License-Identifier: GPL-2.0-or-later
//! Fertige Aufteilungen: Bleibt der Zeiger auf dem Knopf für Vergrößern stehen, klappt darunter eine kleine Karte auf. Jedes Bild darin
//! ist ein Bildschirm, ein Klick auf ein Feld legt das Fenster dorthin. Mit der Tastatur geht sie für das Fenster vorn auf.
use super::{pill::faded, snap::Zone, *};
use grafik::{motion::{Curve, WHOLE}, Canvas};

/// So lange muss der Zeiger stehen, und so lange darf er danach auf dem Weg zur Karte sein.
const WAITS: u64 = 450 * MILLISECOND;
const LINGERS: u64 = 350 * MILLISECOND;
const GROWS: u64 = 160 * MILLISECOND;
const EASE: Curve = Curve([160, 1000, 300, 1000]);
const RISE: i32 = 8;
const PAD: i32 = 14;
const GAP: i32 = 12;
/// Lange und kurze Seite eines Bilds
const MINI: (i32, i32) = (92, 58);
const ACROSS: i32 = 3;
const ROUND: i32 = 14;

const PLANS: [&[Zone]; 6] = [
    &[Zone::Half(false), Zone::Half(true)],
    &[Zone::Wide(false), Zone::Third(2)],
    &[Zone::Third(0), Zone::Wide(true)],
    &[Zone::Third(0), Zone::Third(1), Zone::Third(2)],
    &[Zone::Half(false), Zone::Quarter(true, false), Zone::Quarter(true, true)],
    &[Zone::Quarter(false, false), Zone::Quarter(true, false), Zone::Quarter(false, true), Zone::Quarter(true, true)],
];

struct Card {
    window: u32,
    area: Rect,
    screen: usize,
    since: u64,
    now: i32,
    /// Seit wann der Zeiger weg ist. Mit der Tastatur geöffnet bleibt sie, bis etwas anderes passiert.
    left: Option<u64>,
}
#[derive(Default)]
pub struct Plans {
    /// Auf diesem Knopf steht der Zeiger, seit wann
    waits: Option<(u32, u64)>,
    /// Dieses Fenster meldet, dass der Zeiger auf seinem eigenen Knopf steht, siehe `MARK_ZOOM`.
    pub zoom: Option<u32>,
    card: Option<Card>,
}

impl Desktop {
    /// Größe eines Bilds. Hochkant ist es das auch.
    fn mini(&self, screen: usize) -> (i32, i32) {
        let work = self.work_on(screen);
        if work.width() >= work.height() { MINI } else { (MINI.1, MINI.0) }
    }
    fn mini_at(card: &Card, (wide, tall): (i32, i32), at: usize) -> Rect {
        let (row, column) = (at as i32 / ACROSS, at as i32 % ACROSS);
        Rect::sized(card.area.left + PAD + column * (wide + GAP), card.area.top + PAD + row * (tall + GAP), wide, tall)
    }
    pub fn plans_area(&self) -> Rect {
        self.plans.card.as_ref().map_or(Rect::default(), |card| Rect { bottom: card.area.bottom + RISE, ..card.area })
    }
    fn damage_plans(&mut self) {
        let area = self.plans_area();
        if !area.is_empty() {
            self.damage(area.grown(SHADOW));
        }
    }
    /// Klappt sie für dieses Fenster auf.
    fn open_plans(&mut self, id: u32, by_key: bool) {
        let Some(window) = self.find(id).filter(|window| window.is_shown() && window.has(RESIZABLE) && window.has(CAPTION) && !window.has(DISABLED | POPUP) && !window.is_backdrop()) else { return };
        let screen = self.screen_of(&window.frame);
        let work = self.work_on(screen);
        // Auf einem kleinen Bildschirm hätte ein Drittel keinen Platz.
        let least = Zone::Third(0).on(&work).meet(&Zone::Quarter(false, false).on(&work));
        if least.width() < MIN_SIZE.0 || least.height() < MIN_SIZE.1 {
            return;
        }
        let button = window.buttons().find(|(button, _)| *button == Button::Maximize).map(|(_, area)| area);
        // Wo ein eigener Knopf liegt, weiß nur das Programm. Der Zeiger steht aber gerade darauf.
        let (x, y) = self.pointer;
        let anchor = button.unwrap_or(if by_key { Rect::new(window.frame.right - 80, window.frame.top, window.frame.right, window.frame.top + TITLE_BAR) } else { Rect::sized(x - 16, y - 16, 32, 32) });
        let (wide, tall) = self.mini(screen);
        let rows = (PLANS.len() as i32 + ACROSS - 1) / ACROSS;
        let size = (2 * PAD + ACROSS * wide + (ACROSS - 1) * GAP, 2 * PAD + rows * tall + (rows - 1) * GAP);
        let left = ((anchor.left + anchor.right - size.0) / 2).min(work.right - size.0 - 8).max(work.left + 8);
        let top = (anchor.bottom + 4).min(work.bottom - size.1 - 8).max(work.top);
        self.close_plans();
        self.plans.waits = None;
        let now = if self.is_calm() { WHOLE } else { 0 };
        self.plans.card = Some(Card { window: id, area: Rect::sized(left, top, size.0, size.1), screen, since: time::now(), now, left: (!by_key).then_some(u64::MAX) });
        self.damage_plans();
        self.look();
    }
    pub fn toggle_plans(&mut self) {
        if self.plans.card.is_some() {
            return self.close_plans();
        }
        self.open_plans(self.active, true);
    }
    /// War sie offen?
    pub fn close_plans(&mut self) {
        self.damage_plans();
        self.plans.waits = None;
        if self.plans.card.take().is_some() {
            self.look();
        }
    }
    pub fn has_plans(&self) -> bool {
        self.plans.card.is_some()
    }
    /// Der Zeiger steht jetzt auf etwas anderem.
    pub fn plans_touched(&mut self) {
        let now = time::now();
        let on = match self.under {
            Hit::Window(id, Part::Button(Button::Maximize)) => Some(id),
            Hit::Window(id, _) if self.plans.zoom == Some(id) => Some(id),
            _ => None,
        };
        let inside = matches!(self.under, Hit::Plan(_));
        match &mut self.plans.card {
            Some(card) => {
                if card.left.is_some() {
                    card.left = Some(if inside || on == Some(card.window) { u64::MAX } else { now });
                }
                self.damage_plans();
            }
            None => self.plans.waits = on.filter(|_| self.buttons == 0 && self.drag.is_none() && !self.snap.off).map(|id| (id, now)),
        }
    }
    /// Welches Feld unter dem Zeiger liegt: Bild und Feld darin
    pub fn hit_plans(&self, x: i32, y: i32) -> Option<Hit> {
        let card = self.plans.card.as_ref().filter(|card| card.area.contains(x, y))?;
        let mini = self.mini(card.screen);
        Some(Hit::Plan(PLANS.iter().enumerate().find_map(|(at, plan)| {
            let area = Self::mini_at(card, mini, at);
            let field = plan.iter().position(|zone| zone.on(&area).contains(x, y))?;
            Some((at as u8, field as u8))
        })))
    }
    pub fn press_plan(&mut self, field: Option<(u8, u8)>) {
        let Some((plan, field)) = field else { return };
        let Some((id, screen)) = self.plans.card.as_ref().map(|card| (card.window, card.screen)) else { return };
        self.close_plans();
        self.activate(id);
        self.settle(id, screen, PLANS[usize::from(plan)][usize::from(field)]);
    }
    /// Wann das nächste Bild fällig ist
    pub fn animate_plans(&mut self) -> Option<u64> {
        let now = time::now();
        if let Some((id, since)) = self.plans.waits {
            if now - since < WAITS {
                return Some(since + WAITS);
            }
            self.plans.waits = None;
            if self.popup.is_none() && !self.start.open {
                self.open_plans(id, false);
            }
        }
        let card = self.plans.card.as_ref()?;
        let gone = card.left.is_some_and(|left| now.saturating_sub(left) >= LINGERS);
        if gone || self.lock.is_some() || !self.find(card.window).is_some_and(Window::is_shown) {
            self.close_plans();
            return None;
        }
        let card = self.plans.card.as_mut()?;
        let leaves = card.left.filter(|&left| left != u64::MAX).map(|left| left + LINGERS);
        if card.now == WHOLE {
            return leaves;
        }
        let part = now.saturating_sub(card.since).min(GROWS);
        card.now = if part == GROWS { WHOLE } else { EASE.at((part * WHOLE as u64 / GROWS) as i32).clamp(0, WHOLE) };
        let more = (card.now < WHOLE).then_some(now + SECOND / 60);
        self.damage_plans();
        more.into_iter().chain(leaves).min()
    }
    pub fn plans_into(&self, canvas: &mut Canvas) {
        let Some(card) = &self.plans.card else { return };
        let zone = self.plans_area().grown(SHADOW);
        if zone.meet(&canvas.visible()).is_empty() {
            return;
        }
        // Sie kommt von etwas weiter unten.
        let down = RISE - RISE * card.now / WHOLE;
        let mini = self.mini(card.screen);
        faded(canvas, &zone, card.now, |canvas| {
            let area = card.area.moved(0, down);
            paint::shadow(canvas, area, ROUND, 72);
            canvas.field(&area, ROUND, tone(BORDER), tone(SURFACE));
            for (at, plan) in PLANS.iter().enumerate() {
                let place = Self::mini_at(card, mini, at).moved(0, down);
                for (field, zone) in plan.iter().enumerate() {
                    let lit = self.under == Hit::Plan(Some((at as u8, field as u8)));
                    let (edge, fill) = if lit { let color = grafik::accent(self.tint); (color, color) } else { (tone(BORDER), tone(ELEVATED)) };
                    canvas.field(&zone.on(&place).grown(-1), 5, edge, fill);
                }
            }
        });
    }
}

/// `id` ist ein Fenster des Tests, das zu sehen ist und eine Titelleiste hat.
#[cfg(feature = "selftest")]
pub fn test(id: u32) {
    let work = Rect::new(0, 0, 1201, 740);
    for plan in PLANS {
        // Jede Aufteilung füllt alles, und nichts liegt übereinander.
        let sum: i32 = plan.iter().map(|zone| zone.on(&work)).map(|area| area.width() * area.height()).sum();
        assert!(sum == work.width() * work.height(), "{plan:?}");
        assert!(plan.iter().enumerate().all(|(at, one)| plan[..at].iter().all(|other| one.on(&work).meet(&other.on(&work)).is_empty())), "{plan:?}");
    }
    with(|d| {
        let (area, work, old) = (d.area_on(0), d.work_on(0), Rect::sized(200, 120, 400, 300));
        d.restore(id);
        d.maximize(id, false);
        d.end_flights();
        d.set_frame(id, old).unwrap();
        let style = d.find(id).unwrap().style;
        d.window(id).unwrap().style |= RESIZABLE | MAXIMIZABLE;
        d.activate(id);
        let wait = |d: &mut Desktop, by: u64| {
            if let Some(waits) = &mut d.plans.waits {
                waits.1 -= by;
            }
            if let Some(card) = &mut d.plans.card {
                card.since = card.since.saturating_sub(by);
                card.left = card.left.map(|left| if left == u64::MAX { left } else { left - by });
            }
            d.animate_plans();
        };
        for (at, plan) in PLANS.iter().enumerate() {
            for &zone in plan.iter() {
                let button = d.find(id).unwrap().buttons().find(|(button, _)| *button == Button::Maximize).unwrap().1;
                d.to((button.left + button.right) / 2, (button.top + button.bottom) / 2);
                wait(d, WAITS / 2);
                assert!(!d.has_plans(), "zu früh");
                wait(d, WAITS);
                for step in [0, GROWS / 2, GROWS] {
                    wait(d, step);
                    d.paint();
                    assert_eq!(d.stale(&area), None, "Die Karte lässt etwas stehen");
                }
                let card = d.plans.card.as_ref().unwrap();
                assert!(card.now == WHOLE && card.area.meet(&work) == card.area, "{:?}", card.area);
                let place = zone.on(&Desktop::mini_at(card, d.mini(0), at));
                d.click((place.left + place.right) / 2, (place.top + place.bottom) / 2);
                assert!(!d.has_plans() && d.frame(id) == zone.on(&work) && d.find(id).unwrap().normal == old, "{zone:?}: {:?}", d.frame(id));
                d.end_flights();
                d.paint();
                assert_eq!(d.stale(&area), None, "Nach der Wahl bleibt etwas stehen");
            }
        }
        // Zeichnet das Fenster seinen Knopf selbst, sagt es dem Schreibtisch, wann der Zeiger darauf steht.
        d.set_frame(id, old).unwrap();
        d.window(id).unwrap().style |= BARE;
        d.to(300, 130);
        d.plans.zoom = Some(id);
        d.plans_touched();
        wait(d, WAITS);
        assert!(d.has_plans() && d.plans.card.as_ref().unwrap().area.top == 150);
        d.plans.zoom = None;
        d.plans_touched();
        wait(d, LINGERS);
        assert!(!d.has_plans());
        d.window(id).unwrap().style &= !BARE;
        // Mit der Tastatur bleibt sie, bis daneben geklickt wird. Mit der Maus geht sie, sobald der Zeiger weg ist.
        d.to(5, 5);
        d.toggle_plans();
        wait(d, 5 * SECOND);
        assert!(d.has_plans());
        d.click(5, 5);
        assert!(!d.has_plans());
        d.activate(id);
        d.open_plans(id, false);
        d.to(30, 5);
        d.plans_touched();
        wait(d, LINGERS);
        assert!(!d.has_plans());
        d.window(id).unwrap().style = style;
        d.set_frame(id, old).unwrap();
        d.end_flights();
    });
}
