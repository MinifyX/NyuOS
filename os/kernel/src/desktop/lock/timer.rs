// SPDX-License-Identifier: GPL-2.0-or-later
//! Timer und Wecker auf dem Sperrbildschirm. Die Uhr rückt zur Seite, und im großen Ring steht, was als Nächstes um ist oder gerade klingelt.
//! Anhalten, verlängern und abhaken geht ohne Anmelden, mehr nicht.
use super::*;
use crate::alarm::{self, Tells};
use grafik::{clocks, sign::drawn, GlassRing};
use uhrwerk::{Ring, MINUTE};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tap {
    /// Eine Minute mehr oder schlummern
    More,
    /// Anhalten, weiterlaufen lassen oder abhaken
    Main,
    /// Einen von mehreren abhaken, die Stelle in `Tells::finished`
    Done(usize),
    /// Alle abhaken
    All,
}
/// So kommt und geht er, und so folgt der Ring der Zeit.
const COMES: swing::Way = swing::Way::Spring(105, 80);
const RUNS: swing::Way = swing::Way::Slowing(500);
/// Maße aus dem Entwurf, von der Mitte des Rings aus: Höhe der Mitte und Größe
const SIGN: (i32, i32) = (-196, 84);
const TIME: (i32, i32) = (-62, 176);
const TITLE: (i32, i32) = (56, 30);
const BUTTONS: (i32, i32, i32) = (164, 72, 96);
/// Mehrere sind fertig: Überschrift, erste Zeile, Größe und Lücke der Zeilen, der Knopf darunter
const MANY: (i32, i32) = (-198, 96);
const ROWS_AT: (i32, (i32, i32), i32) = (-112, (400, 64), 12);
const ALL_AT: i32 = 216;
const MOST_ROWS: usize = 3;

/// Ohne eigene Akzentfarbe ist er blau wie das Programm, auf einem dunklen Bild heller.
fn accent(tint: Option<Color>, light: bool) -> Color {
    tint.map_or(if light { 0x4f6bd8 } else { 0x8197ff }, grafik::readable)
}
/// So viel ist noch übrig, von 1024. Beide Enden sind rund und zählen mit, so berühren sie sich bei vollem Ring nur. Kurz vor dem Ende bleibt es bei einem Bogen.
fn rest(part: i32, color: Color) -> Bow {
    let whole = i64::from(part.clamp(0, 1024)) * grafik::TURN / 1024;
    let cap = grafik::TURN * i64::from(GlassRing::THICK) * 100 / 628_000 * i64::from((part * 6).clamp(0, 1024)) / 1024;
    Bow { from: cap, length: (whole - 2 * cap).max(0), hue: passage::Hue::Only(color) }
}

/// Was `Lock` davon behält. Es ändert sich nur in `animate_timers`.
pub struct State {
    pub tells: Option<Tells>,
    /// Zum Ausblenden: was zuletzt da stand
    shown: Option<Tells>,
    /// Hier hat jemand etwas angeklickt, deshalb bleibt er vorn.
    front: Option<u32>,
    share: Swing,
    /// Seit wann etwas klingelt
    since: Option<u64>,
    arc: Bow,
}
impl State {
    pub const NEW: Self = State { tells: None, shown: None, front: None, share: Swing::still(true), since: None, arc: Bow { from: 0, length: 0, hue: passage::Hue::Fixed } };
    /// Der Bogen im Ring bei diesem Stand. Auf dem Weg zum Anmelden wird der eine kürzer und danach der andere länger.
    pub fn arc(&self, other: Bow, stand: Stand) -> Bow {
        let part = stand.timer.clamp(0, 1024) * (1024 - stand.ring.clamp(0, 1024)) / 1024;
        match part {
            0 => other,
            1..512 => other.shrunk(1024 - part * 2),
            _ => Bow { length: self.arc.length * i64::from(part * 2 - 1024) / 1024, ..self.arc },
        }
    }
}

impl Desktop {
    /// Bringt Timer und Wecker auf den Stand von jetzt. Liefert, wann sich daran wieder etwas ändert.
    pub(super) fn animate_timers(&mut self, now: u64) -> Option<u64> {
        let (session, calm, tint) = (self.session, self.is_calm(), self.tint);
        let resting = self.passage.is_none();
        let at = self.lock_at();
        let lock = self.lock.as_mut().filter(|lock| lock.ready)?;
        let (found, next) = alarm::tells(session, lock.timer.front).filter(|_| !lock.welcome).unzip();
        let next = next.flatten().map(|next| now + next.max(1) * MILLISECOND);
        let state = &mut lock.timer;
        let before = (state.arc, state.tells != found);
        let (is_over, share, colorful) = found.as_ref().map_or((false, 0, true), |tells| (!tells.finished.is_empty(), tells.part, tells.rainbow));
        state.since = is_over.then(|| state.since.unwrap_or(now));
        if state.tells.is_none() {
            state.share = Swing::still(true);
        }
        if found.is_some() {
            state.share.aim(share, RUNS, now);
            state.shown = found.clone();
        }
        state.tells = found;
        state.share.advance(now);
        if calm {
            state.share.finish();
        }
        let accent = accent(tint, lock.views.get(at).is_none_or(|view| view.light));
        state.arc = match state.since {
            Some(_) if calm => Bow { hue: if colorful { passage::Hue::Fixed } else { passage::Hue::Only(accent) }, ..Bow::filled(1024, None) },
            Some(since) => Bow::ending(now.saturating_sub(since) / MILLISECOND, (!colorful).then_some(accent)),
            None if state.tells.is_some() => rest(state.share.part(), accent),
            None => state.arc,
        };
        let moves = state.share.is_moving() || state.since.is_some() && !calm;
        let changed = (state.arc, false) != before;
        // Beim Sperren kommt zuerst die Uhr an ihren Platz.
        let there = lock.timer.tells.is_some() && resting && !matches!(lock.turn, Some((Turn::Locks { .. }, _)));
        for (screen, moves) in lock.moves.iter_mut().enumerate() {
            moves.timer.aim(if there && screen == at { 1024 } else { 0 }, COMES, now);
        }
        let stand = lock.stand_on(at);
        if changed && stand.timer > 0 && stand.ring < 1024 {
            if let Some(ring) = self.places(at, stand).ring {
                self.damage_login_part(self.scale_on(at).around(&ring.area()));
            }
            if before.1 {
                let (aside, high) = self.scene(at, Stand::all(0), |scene| (scene.aside(), scene.to(64).max(34)));
                let left = aside.others.0 - if aside.middle { aside.wide / 2 } else { 0 };
                self.damage_login_part(Rect::sized(left, aside.others.1, aside.wide, high).grown(2));
            }
        }
        if moves && stand.ring < 1024 { Some(now + SECOND / 60) } else { next }
    }
    /// Die Knöpfe im Ring, solange dort die Zeit steht
    pub(super) fn timer_parts(&self, at: usize) -> Vec<(Tap, Rect)> {
        let Some(tells) = self.lock.as_ref().and_then(|lock| lock.timer.shown.as_ref()) else { return Vec::new() };
        self.scene(at, Stand::all(0), |scene| {
            let ((x, y), to) = (scene.aside().center, |value: i32| scene.aside().radius * value / 420);
            let round = |left: i32, top: i32, side: i32| Rect::sized(x + to(left) - to(side) / 2, y + to(top) - to(side) / 2, to(side), to(side));
            if tells.finished.len() < 2 {
                let (top, small, large) = BUTTONS;
                return vec![(Tap::More, round(-58, top, small)), (Tap::Main, round(46, top, large))];
            }
            let (first, (wide, high), gap) = ROWS_AT;
            let count = if tells.finished.len() > MOST_ROWS { MOST_ROWS - 1 } else { tells.finished.len() };
            let mut parts: Vec<_> = (0..count).map(|row| (Tap::Done(row), Rect::sized(x - to(wide) / 2, y + to(first + row as i32 * (high + gap)), to(wide), to(high)))).collect();
            parts.push((Tap::All, round(0, ALL_AT, BUTTONS.2)));
            parts
        })
    }
    /// Lässt sich im Ring gerade etwas anklicken?
    pub(super) fn has_timer(&self, lock: &Lock) -> bool {
        let stand = lock.stand_on(lock.at);
        !lock.open && lock.ready && !lock.menu && lock.timer.tells.is_some() && stand.timer > 700 && stand.clock < 200
    }
    pub(super) fn tap_timer(&mut self, tap: Tap) {
        let Some(tells) = self.lock.as_ref().and_then(|lock| lock.timer.tells.as_ref()) else { return };
        let done = |ring: Ring| match ring { Ring::Timer(id) | Ring::Alarm(id) => alloc::format!("fertig\t{id}") };
        let orders = match (tap, tells.ring) {
            (Tap::More, Ring::Timer(id)) => vec![alloc::format!("länger\t{id}\t{MINUTE}")],
            (Tap::More, Ring::Alarm(id)) => vec![alloc::format!("schlummern\t{id}")],
            (Tap::Main, ring) if !tells.finished.is_empty() => vec![done(ring)],
            (Tap::Main, Ring::Timer(id) | Ring::Alarm(id)) => vec![alloc::format!("weiter\t{id}")],
            (Tap::Done(at), _) => tells.finished.get(at).map(|one| done(one.0)).into_iter().collect(),
            (Tap::All, _) => tells.finished.iter().map(|one| done(one.0)).collect(),
        };
        let front = match tells.ring {
            Ring::Timer(id) if tells.finished.is_empty() => Some(id),
            _ => None,
        };
        orders.into_iter().for_each(notice::want_ring);
        if let Some(lock) = &mut self.lock {
            lock.timer.front = front;
        }
    }
    /// Alles im Ring und die übrigen Timer neben der Uhr. Es verblasst auf dem Weg zum Anmelden.
    pub(super) fn timers_into(&self, canvas: &mut Canvas, cache: &mut TextCache, lock: &Lock, at: usize, light: bool, left: i32) {
        let stand = lock.stand_on(at);
        let amount = faded(stand.timer * 2 - 1024) * faded(1024 - stand.clock * 3) / 255 * left / 255;
        let Some(tells) = lock.timer.shown.as_ref().filter(|_| amount > 0) else { return };
        let (aside, chip) = self.scene(at, Stand::all(0), |scene| (scene.aside(), [scene.to(64).max(34), scene.to(24).max(14), scene.to(14)]));
        let ((x, y), ink) = (aside.center, Scene::inks(light).0);
        let to = |value: i32| aside.radius * value / 420;
        let accent = accent(lock.frozen.as_ref().map_or(self.tint, |frozen| frozen.1), light);
        let around = Rect::new(x - aside.radius, y - aside.radius, x + aside.radius, y + aside.radius);
        let middle = |canvas: &mut Canvas, cache: &mut TextCache, font: &'static grafik::Font, size: i32, top: i32, text: &str, ink: Color| {
            let wide = font.width(text, size).min(to(560));
            canvas.text_within(cache, font, size, x - wide / 2, y + top - font.line(size) / 2, to(560), text, ink);
        };
        let symbol = |canvas: &mut Canvas, strokes: &[sign::Stroke], (x, y): (i32, i32), size: i32, color: Color, wide: i32| drawn(canvas, strokes, x - size / 2, y - size / 2, size, color, wide);
        fading(canvas, amount, &around, |canvas| {
            if tells.finished.len() > 1 {
                let count = alloc::format!("{} fertig", tells.finished.len());
                middle(canvas, cache, &NORMAL, to(MANY.1), to(MANY.0), &count, ink);
            } else {
                let picture = if let Ring::Alarm(_) = tells.ring { clocks::ALARM } else { clocks::picture(&tells.name) };
                symbol(canvas, picture, (x, y + to(SIGN.0)), to(SIGN.1), ink, 11);
                if tells.text.starts_with(|c: char| c.is_ascii_digit()) {
                    // Mit Stunden wird sie kleiner und bleibt im Ring.
                    let whole = scene::digits_wide(&NORMAL, to(TIME.1), &tells.text);
                    let size = to(TIME.1) * to(590).min(whole) / whole.max(1);
                    let wide = scene::digits_wide(&NORMAL, size, &tells.text);
                    scene::digits(canvas, cache, &NORMAL, size, (x - wide / 2, y + to(TIME.0) - NORMAL.line(size) / 2), &tells.text, ink);
                } else {
                    middle(canvas, cache, &NORMAL, to(TIME.1 * 3 / 4), to(TIME.0), &tells.text, ink);
                }
                middle(canvas, cache, &BOLD, to(TITLE.1).max(14), to(TITLE.0), &tells.name, ink);
            }
            for (tap, area) in self.timer_parts(at) {
                let (lit, center) = (lock.under == Part::Timer(tap), ((area.left + area.right) / 2, (area.top + area.bottom) / 2));
                let half = area.height() / 2;
                match tap {
                    Tap::Done(row) => {
                        let Some((ring, name)) = tells.finished.get(row) else { continue };
                        pale(canvas, &area, half, ink, if lit { 77 } else { 41 });
                        let picture = if let Ring::Alarm(_) = ring { clocks::ALARM } else { clocks::picture(name) };
                        symbol(canvas, picture, (area.left + half, center.1), to(32), ink, 14);
                        let size = to(23).max(14);
                        canvas.text_within(cache, &BOLD, size, area.left + 2 * half, center.1 - BOLD.line(size) / 2, area.width() - 4 * half, name, ink);
                        symbol(canvas, sign::CHECK, (area.right - half, center.1), to(26), ink, 18);
                    }
                    Tap::More => {
                        pale(canvas, &area, half, ink, if lit { 77 } else { 41 });
                        match tells.ring {
                            Ring::Alarm(_) => symbol(canvas, clocks::NAP, center, to(32), ink, 15),
                            Ring::Timer(_) => {
                                let size = to(22).max(12);
                                canvas.text(cache, &BOLD, size, center.0 - BOLD.width("+1", size) / 2, center.1 - BOLD.line(size) / 2, "+1", ink);
                            }
                        }
                    }
                    Tap::Main | Tap::All => {
                        canvas.rounded(&area, half, if lit { mix(accent, 0xffffff, 40) } else { accent });
                        let ink = grafik::on_accent(Some(accent));
                        if !tells.finished.is_empty() {
                            symbol(canvas, sign::CHECK, center, to(42), ink, 18);
                        } else if tells.running {
                            for side in [-1, 1] {
                                canvas.rounded(&Rect::sized(center.0 + side * to(9) - to(4), center.1 - to(15), to(8).max(2), to(30)), to(3), ink);
                            }
                        } else {
                            // Ein Dreieck wirkt in der Mitte erst, wenn es etwas weiter rechts steht.
                            let point = |left: i32, top: i32| (center.0 * 256 + to(left * 256), center.1 * 256 + to(top * 256));
                            let mut path = Path::default();
                            path.polygon([point(-10, -17), point(18, 0), point(-10, 17)]);
                            canvas.path(path, ink);
                        }
                    }
                }
            }
            if tells.finished.len() > MOST_ROWS {
                let more = alloc::format!("und {} weitere", tells.finished.len() - MOST_ROWS + 1);
                middle(canvas, cache, &NORMAL, to(22).max(13), to(ROWS_AT.0 + 2 * (ROWS_AT.1.1 + ROWS_AT.2) + 26), &more, ink);
            }
        });
        // Die übrigen als kleine Schilder
        let [high, size, gap] = chip;
        let texts: Vec<_> = tells.others.iter().map(|(name, time)| (alloc::format!("{name} "), time)).collect();
        let wide = |(name, time): &(String, &String)| high + NORMAL.width(name, size).min(aside.wide / 3) + scene::digits_wide(&BOLD, size, time) + high / 3;
        let mut sum = -gap;
        let count = texts.iter().take_while(|text| { sum += wide(text) + gap; sum <= aside.wide }).count();
        let whole = texts[..count].iter().map(wide).sum::<i32>() + gap * (count as i32 - 1).max(0);
        let (mut left, top) = (aside.others.0 - if aside.middle { whole / 2 } else { 0 }, aside.others.1);
        fading(canvas, amount, &Rect::sized(left, top, whole.max(1), high), |canvas| for text in &texts[..count] {
            let area = Rect::sized(left, top, wide(text), high);
            pale(canvas, &area, high / 2, ink, 41);
            symbol(canvas, clocks::picture(&text.0), (area.left + high / 2, top + high / 2), high * 7 / 16, ink, 15);
            let room = NORMAL.width(&text.0, size).min(aside.wide / 3);
            canvas.text_within(cache, &NORMAL, size, area.left + high * 7 / 8, top + (high - NORMAL.line(size)) / 2, room, &text.0, ink);
            scene::digits(canvas, cache, &BOLD, size, (area.left + high * 7 / 8 + room, top + (high - BOLD.line(size)) / 2), text.1, ink);
            left = area.right + gap;
        });
    }
}

/// Ein Timer kommt, lässt sich anhalten und geht wieder. Danach steht alles wie vorher.
#[cfg(feature = "selftest")]
pub fn test(d: &mut Desktop) {
    let tells = |finished: usize| Tells { ring: Ring::Timer(7), name: "Nudeln".into(), text: if finished == 1 { "Fertig".into() } else { "06:42".into() }, part: 512, running: true, rainbow: true,
        finished: (0..finished).map(|at| (Ring::Timer(7 + at as u32), "Nudeln".into())).collect(), others: vec![("Wäsche".into(), "38:10".into())] };
    let at = d.lock_at();
    while notice::next_ring().is_some() {}
    for (finished, taps, wanted) in [(0, [Tap::Main, Tap::More], ["weiter\t7", "länger\t7\t60000"]), (1, [Tap::Main, Tap::More], ["fertig\t7", "länger\t7\t60000"]), (2, [Tap::Done(1), Tap::Done(0)], ["fertig\t8", "fertig\t7"])] {
        let lock = d.lock.as_mut().unwrap();
        (lock.timer.tells, lock.timer.shown) = (Some(tells(finished)), Some(tells(finished)));
        lock.timer.arc = Bow::filled(512, Some(ACCENT));
        for moves in &mut lock.moves {
            moves.timer = Swing::still(true);
        }
        d.damage(d.all());
        d.paint();
        let mut shown = d.clock_text();
        d.paint();
        assert_eq!(d.stale_lock(&mut shown), None, "Mit Timer bleibt etwas stehen");
        let screen = d.area_on(at);
        let parts = d.timer_parts(at);
        let ring = d.scale_on(at).around(&d.places(at, d.lock.as_ref().unwrap().stand_on(at)).ring.unwrap().area());
        assert!(parts.iter().all(|(_, area)| area.meet(&ring) == *area && area.meet(&d.room_on(at)) == *area), "{ring:?} {parts:?}");
        for (tap, wanted) in taps.into_iter().zip(wanted) {
            let area = parts.iter().find(|part| part.0 == tap).unwrap().1.moved(screen.left, screen.top);
            d.click((area.left + area.right) / 2, (area.top + area.bottom) / 2);
            assert!(notice::next_ring().as_deref() == Some(wanted) && !d.lock.as_ref().unwrap().open, "{tap:?}");
        }
    }
    let lock = d.lock.as_mut().unwrap();
    lock.timer = State::NEW;
    lock.moves.iter_mut().for_each(|moves| moves.timer = Swing::still(false));
    d.damage(d.all());
    d.paint();
}
