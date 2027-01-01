// SPDX-License-Identifier: GPL-2.0-or-later
//! Helfer für die Maus: Zeiger finden, Klicks zeigen, größer beim Schütteln und beim Tippen ausblenden. Ab Werk ist keiner an, und
//! in Spielen und bei allem, was den Bildschirm füllt, tut keiner etwas. Auf Aufnahmen vom Bildschirm sind sie nicht zu sehen.
use super::*;
use grafik::{motion::{Curve, WHOLE}, pointer_area_sized, SPOT_EDGE};
use nt::option::{MOUSE_CLICKS, MOUSE_FIND, MOUSE_SHAKE, MOUSE_TYPING};

/// Schnell los, sanft ans Ziel
const EASE: Curve = Curve([160, 1000, 300, 1000]);
/// In dieser Zeit muss Strg zum zweiten Mal kommen.
const TWICE: u64 = 450 * MILLISECOND;
/// So lange zieht sich der helle Kreis zusammen, und so lange verschwindet er.
const CLOSES: u64 = 420 * MILLISECOND;
const FADES: u64 = 220 * MILLISECOND;
/// Bewegt sich nichts, ist danach Schluss.
const RESTS: u64 = 3 * SECOND;
/// Radius des Kreises am Anfang und am Ziel, und wie dunkel es darum wird
const WIDE: i32 = 420;
const NARROW: i32 = 84;
const DARK: u32 = 150;
/// So lange läuft der Ring eines Klicks, und so weit
const RINGS: u64 = 480 * MILLISECOND;
const RING_FROM: i32 = 5;
const RING_TO: i32 = 26;
/// Mehr Ringe zugleich braucht niemand.
const MOST: usize = 8;
/// Schütteln heißt: so oft umkehren, jedes Mal nach so vielen Punkten, und das in dieser Zeit
const TURNS: usize = 4;
const STRETCH: i32 = 36;
const SHAKEN: u64 = 800 * MILLISECOND;
/// Nach dem letzten Umkehren bleibt er so lange groß.
const STAYS: u64 = 350 * MILLISECOND;
const LARGE: i32 = 340;
const GROWS: u64 = 240 * MILLISECOND;

struct Ring {
    at: (i32, i32),
    since: u64,
    right: bool,
}
/// Der helle Kreis um den Zeiger
struct Find {
    since: u64,
    moved: u64,
    leaves: Option<u64>,
}
/// Was zuletzt zu sehen war: Kreis mit Radius und Dunkelheit, Größe des Zeigers und die Plätze der Ringe
#[derive(Default)]
struct Shown {
    /// Zu dieser Zeit, damit alle Teile eines Bildes zusammenpassen
    when: u64,
    at: (i32, i32),
    spot: (i32, u32),
    size: i32,
    rings: Vec<Rect>,
}
#[derive(Default)]
pub struct Aid {
    want: u32,
    /// Strg allein gedrückt
    first: Option<u64>,
    find: Option<Find>,
    rings: Vec<Ring>,
    /// Letzte Stelle, Anfang des Wegs in diese Richtung und wann die Maus umkehrte
    way: (i32, i32, i32),
    turns: VecDeque<u64>,
    /// Von welcher Größe in welche und seit wann
    grows: (i32, i32, u64),
    hidden: bool,
    shown: Shown,
}
impl Aid {
    /// Größe des Zeigers in Prozent
    pub fn size(&self) -> i32 {
        self.shown.size.max(100)
    }
    pub fn hides(&self) -> bool {
        self.hidden
    }
    fn size_at(&self, now: u64, calm: bool) -> i32 {
        let (from, to, since) = self.grows;
        let size = from + ((to - from) as i64 * i64::from(part(now, since, GROWS, calm)) / i64::from(WHOLE)) as i32;
        // In kleinen Stufen, denn jede neue Größe wird gerechnet.
        (size.max(100) + 2) / 5 * 5
    }
}
fn part(now: u64, since: u64, long: u64, calm: bool) -> i32 {
    if calm { WHOLE } else { EASE.at((now.saturating_sub(since).min(long) * WHOLE as u64 / long) as i32) }
}
fn around((x, y): (i32, i32), far: i32) -> Rect {
    Rect::new(x - far, y - far, x + far + 1, y + far + 1)
}

impl Desktop {
    pub fn set_aid(&mut self, want: u32) {
        let shown = core::mem::take(&mut self.aid.shown);
        self.aid = Aid { want, shown, ..Aid::default() };
        self.damage(grafik::pointer_area(self.pointer));
    }
    /// Darf dieser Helfer jetzt etwas tun?
    fn aids(&self, which: u32) -> bool {
        self.aid.want & which != 0 && self.is_open() && !self.is_full(self.screen_at(self.pointer).unwrap_or(0))
    }
    pub fn aid_moved(&mut self) {
        let (now, x) = (time::now(), self.pointer.0);
        if core::mem::take(&mut self.aid.hidden) {
            self.damage(grafik::pointer_area(self.pointer));
        }
        if let Some(find) = &mut self.aid.find {
            find.moved = now;
        }
        if !self.aids(MOUSE_SHAKE) || self.buttons != 0 {
            self.aid.turns.clear();
            self.aid.way = (x, x, 0);
            return;
        }
        let (last, from, way) = self.aid.way;
        let new = (x - last).signum();
        if new == 0 {
            return;
        }
        if new == way {
            self.aid.way.0 = x;
            return;
        }
        if (last - from).abs() >= STRETCH {
            self.aid.turns.push_back(now);
        } else {
            self.aid.turns.clear();
        }
        self.aid.way = (x, last, new);
        while self.aid.turns.len() > TURNS {
            self.aid.turns.pop_front();
        }
        if self.aid.turns.len() == TURNS && now - self.aid.turns[0] <= SHAKEN {
            self.grow_pointer(now, LARGE);
        }
    }
    fn grow_pointer(&mut self, now: u64, to: i32) {
        if self.aid.grows.1.max(100) != to {
            self.aid.grows = (self.aid.size_at(now, self.is_calm()), to, now);
        }
    }
    pub fn aid_pressed(&mut self, bit: u8) {
        self.aid.first = None;
        self.aid.hidden = false;
        self.leave_find();
        if self.aids(MOUSE_CLICKS) {
            if self.aid.rings.len() == MOST {
                self.aid.rings.remove(0);
            }
            self.aid.rings.push(Ring { at: self.pointer, since: time::now(), right: bit == 2 });
        }
    }
    pub fn aid_key(&mut self, key: &Key, repeated: bool) {
        if !key.down || repeated {
            return;
        }
        let (now, first) = (time::now(), self.aid.first.take());
        if matches!(key.code, 0x11 | 0xa2 | 0xa3) {
            if first.is_none_or(|first| now - first > TWICE) {
                self.aid.first = Some(now);
            } else if self.aid.find.as_ref().is_some_and(|find| find.leaves.is_none()) {
                self.leave_find();
            } else if self.aids(MOUSE_FIND) {
                self.aid.find = Some(Find { since: now, moved: now, leaves: None });
                self.aid.hidden = false;
            }
            return;
        }
        self.leave_find();
        if key.c.is_some_and(|c| !c.is_control()) && self.windows_key.is_none() && self.buttons == 0 && self.aids(MOUSE_TYPING) && !self.aid.hidden {
            self.aid.hidden = true;
            self.damage(grafik::pointer_area(self.pointer));
        }
    }
    fn leave_find(&mut self) {
        if let Some(find) = self.aid.find.as_mut().filter(|find| find.leaves.is_none()) {
            find.leaves = Some(time::now());
        }
    }
    /// Vor jedem Bild: Was sich geändert hat, wird neu gezeichnet.
    pub fn fit_aid(&mut self) {
        if self.aid.want == 0 && self.aid.shown.size == 0 {
            return;
        }
        let (now, calm, pointer) = (time::now(), self.is_calm(), self.pointer);
        if self.aid.want == 0 || !self.is_open() {
            let (want, shown) = (self.aid.want, core::mem::take(&mut self.aid.shown));
            self.aid = Aid { want, shown, ..Aid::default() };
        }
        if self.aid.find.as_ref().is_some_and(|find| find.leaves.is_none() && now - find.moved.max(find.since) >= RESTS) {
            self.leave_find();
        }
        self.aid.find.take_if(|find| find.leaves.is_some_and(|leaves| calm || now - leaves >= FADES));
        self.aid.rings.retain(|ring| now - ring.since < RINGS);
        if self.aid.grows.1 == LARGE && self.aid.turns.back().is_none_or(|&last| now - last >= STAYS) {
            self.aid.turns.clear();
            self.grow_pointer(now, 100);
        }
        let spot = self.aid.find.as_ref().map_or((0, 0), |find| {
            let (closed, gone) = (part(now, find.since, CLOSES, calm), find.leaves.map_or(0, |leaves| part(now, leaves, FADES, false)));
            (WIDE + (NARROW - WIDE) * (closed * 256 / WHOLE) / 256, DARK * (closed * 256 / WHOLE) as u32 / 256 * ((WHOLE - gone) * 256 / WHOLE) as u32 / 256)
        });
        let rings = self.aid.rings.iter().map(|ring| around(ring.at, RING_TO + 4)).collect();
        let new = Shown { when: now, at: pointer, spot, size: self.aid.size_at(now, calm), rings };
        let old = core::mem::replace(&mut self.aid.shown, new);
        let new = &self.aid.shown;
        let mut parts = Vec::new();
        if old.spot != new.spot {
            parts.push(self.all());
        } else if spot.1 > 0 && old.at != pointer {
            parts.extend([old.at, pointer].map(|at| around(at, spot.0 + SPOT_EDGE + 2)));
        }
        if (old.size, old.at) != (new.size, new.at) && old.size.max(new.size) > 100 {
            parts.extend([pointer_area_sized(old.at, old.size.max(100)), pointer_area_sized(pointer, new.size)]);
        }
        parts.extend(old.rings.iter().chain(&new.rings).copied());
        parts.into_iter().for_each(|part| self.damage(part));
        if self.aid.want == 0 {
            self.aid.shown = Shown::default();
        }
    }
    /// Wann das nächste Bild fällig ist
    pub fn animate_aid(&self) -> Option<u64> {
        let (now, aid) = (time::now(), &self.aid);
        let soon = now + SECOND / 60;
        let find = aid.find.as_ref().map(|find| if find.leaves.is_some() || now - find.since <= CLOSES { soon } else { find.moved.max(find.since) + RESTS });
        let rings = (!aid.rings.is_empty()).then_some(soon);
        let size = if aid.shown.size != aid.grows.1.max(100) && aid.want != 0 { Some(soon) } else { aid.turns.back().filter(|_| aid.grows.1 == LARGE).map(|last| last + STAYS) };
        [find, rings, size].into_iter().flatten().min()
    }
    /// Was davon gerade zu sehen ist, siehe `card`
    pub fn aid_parts(&self) -> Vec<Rect> {
        let shown = &self.aid.shown;
        let mut parts = shown.rings.clone();
        if shown.spot.1 > 0 {
            parts.push(self.all());
        }
        if shown.size > 100 {
            parts.push(pointer_area_sized(self.pointer, shown.size));
        }
        parts
    }
    /// Über allem, nur der Zeiger selbst kommt danach.
    pub fn aid_into(&mut self, areas: &[Rect]) {
        if self.aid.rings.is_empty() && self.aid.shown.spot.1 == 0 {
            return;
        }
        let (now, calm, [left, right]) = (self.aid.shown.when, self.is_calm(), self.drop_colors());
        self.each(areas, |own, canvas, _, area| {
            let (radius, amount) = own.aid.shown.spot;
            if amount > 0 {
                // Auf Dunklem fiele der Kreis sonst kaum auf.
                let light = if grafik::is_dark() { amount / 3 } else { 0 };
                grafik::spot(canvas, area, own.aid.shown.at, radius, amount, light);
            }
            for ring in &own.aid.rings {
                let gone = part(now, ring.since, RINGS, false);
                let (wide, color) = (if calm { (RING_FROM + RING_TO) / 2 } else { RING_FROM + (RING_TO - RING_FROM) * (gone * 256 / WHOLE) / 256 }, if ring.right { right } else { left });
                // Am Ende wird er dünn und durchsichtig, der Zeit nach und nicht dem Weg nach.
                let stays = 255 - ((now.saturating_sub(ring.since)).min(RINGS) * 255 / RINGS) as u32;
                if !ring.right {
                    grafik::halo(canvas, ring.at, 0, i64::from(wide) * 256, color, stays / 4);
                }
                grafik::halo(canvas, ring.at, i64::from(wide) * 256, 128 + i64::from(stays) * 2, color, stays);
            }
        });
    }
}

/// `id` ist ein Fenster des Tests, das zu sehen ist.
#[cfg(feature = "selftest")]
pub fn test(id: u32) {
    use nt::option::MOUSE_ALL;
    let keyboard = Keyboard::default();
    let press = |d: &mut Desktop, code: u8, c: Option<char>| for down in [true, false] {
        d.key(Key { code, scan: 1, extended: false, down, c: c.filter(|_| down), dead: None }, &keyboard);
    };
    with(|d| {
        d.activate(id);
        d.end_motions();
        let (all, old) = (d.all(), d.pointer);
        let shake = |d: &mut Desktop| for at in [300, 360, 300, 360, 300, 360, 300] {
            d.to(at, 300);
        };
        d.to(300, 300);
        // Ab Werk tut keiner etwas.
        press(d, 0x11, None);
        press(d, 0x11, None);
        shake(d);
        press(d, b'A', Some('a'));
        d.fit_aid();
        assert!(d.aid.find.is_none() && d.aid.size() == 100 && !d.aid.hidden && d.animate_aid().is_none() && d.aid_parts().is_empty());

        d.set_aid(MOUSE_ALL);
        let check = |d: &mut Desktop, what: &str| {
            d.paint();
            assert_eq!(d.stale(&all), None, "{what}");
        };
        // Zweimal Strg, aber nicht mit einer Taste dazwischen
        for code in [0x11, 0x12, 0x11] {
            press(d, code, None);
        }
        assert!(d.aid.find.is_none());
        press(d, 0x11, None);
        assert!(d.aid.find.is_some() && d.animate_aid().is_some());
        d.aid.find.as_mut().unwrap().since -= CLOSES;
        d.fit_aid();
        assert!(d.aid.shown.spot == (NARROW, DARK), "{:?}", d.aid.shown.spot);
        check(d, "Der Kreis lässt etwas stehen");
        d.to(420, 340);
        check(d, "Der Kreis wandert nicht sauber");
        press(d, 0x1b, None);
        d.aid.find.as_mut().unwrap().leaves = Some(time::now() - FADES);
        check(d, "Nach dem Kreis bleibt es dunkel");
        assert!(d.aid.find.is_none() && d.aid.shown.spot.1 == 0);

        shake(d);
        assert!(d.aid.grows.1 == LARGE, "Schütteln: {} Mal umgekehrt", d.aid.turns.len());
        d.aid.grows.2 -= GROWS;
        check(d, "Der große Zeiger lässt etwas stehen");
        assert!(d.aid.size() == LARGE);
        d.to(330, 320);
        check(d, "Der große Zeiger wandert nicht sauber");
        d.aid.turns.iter_mut().for_each(|turn| *turn -= STAYS);
        d.fit_aid();
        d.aid.grows.2 -= GROWS;
        check(d, "Nach dem Schrumpfen bleibt etwas stehen");
        assert!(d.aid.size() == 100 && d.animate_aid().is_none(), "{}", d.aid.size());
        // Langsam oder nur kurz hin und her zählt nicht.
        for at in [300, 310, 300, 310, 300, 310, 300] {
            d.to(at, 300);
        }
        assert!(d.aid.grows.1 != LARGE);

        press(d, b'A', Some('a'));
        assert!(d.pointer_kind() == CURSOR_NONE);
        // Wer ihn sucht, muss ihn auch sehen.
        press(d, 0x11, None);
        press(d, 0x11, None);
        assert!(d.aid.find.take().is_some() && d.pointer_kind() != CURSOR_NONE);
        press(d, b'A', Some('a'));
        assert!(d.pointer_kind() == CURSOR_NONE);
        d.to(302, 300);
        assert!(d.pointer_kind() != CURSOR_NONE);

        d.buttons(1);
        d.buttons(0);
        assert!(d.aid.rings.len() == 1);
        check(d, "Der Ring lässt etwas stehen");
        d.aid.rings[0].since -= RINGS;
        check(d, "Nach dem Ring bleibt etwas stehen");
        assert!(d.aid.rings.is_empty() && d.aid_parts().is_empty());
        d.set_aid(0);
        check(d, "Ausgeschaltet bleibt etwas stehen");
        d.to(old.0, old.1);
    }).unwrap();
}
