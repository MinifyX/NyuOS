// SPDX-License-Identifier: GPL-2.0-or-later
//! Der Mixer mit Kanälen: je Kanal eine Karte mit eigenem Regler und den Symbolen seiner Programme. Aufgeklappt hat jedes davon seinen
//! Regler, und mit der Maus lässt es sich auf eine andere Karte ziehen. Auf einem kleinen Bildschirm bleiben nur die vier Regler.
use super::{control::{Part, BUTTON, GAP, HEAD, PAD, ROUND, SLIDER, SMALL_GAP}, paint::{plate, TITLE_SIZE}, sound::NUMBER, *};
use crate::sound::{self, Channel};
use alloc::{format, string::String, vec, vec::Vec};
use grafik::{pane::Inks, sign::{self, sign, Stroke}, Canvas, Color, BOLD, NORMAL};

/// Ab hier meinen die Nummern der Regler Kanäle, darunter Programme.
pub const CHANNEL: usize = 1000;
/// Eine Karte zugeklappt und auf einem kleinen Bildschirm, darin eine Zeile je Programm und der Platz darum
const TALL: i32 = 78;
const FLAT: i32 = 40;
const APP: i32 = 36;
const APPS_PAD: i32 = 12;
const REST: i32 = 24;
const TILE: i32 = 32;
const APP_NAME: i32 = 104;
/// So viele Symbole stehen zugeklappt neben dem Namen, und wie weit sie auseinander sind.
const MOST_ICONS: usize = 5;
const ICON: i32 = 28;
/// Der Regler für alles im Kopf
const WHOLE: i32 = 120;
/// Ab so vielen Punkten ist es Ziehen und kein Klick.
const PULL: i32 = 6;

/// Ein Programm, das gerade an der Maus hängt
pub struct Carry {
    path: String,
    from: (i32, i32),
    /// Schon weit genug, und wo sein Symbol zuletzt lag
    seen: Option<Rect>,
}
struct Plan {
    flat: bool,
    /// Der aufgeklappte Kanal und wie viele seiner Programme Platz haben
    open: Option<(usize, usize)>,
    height: i32,
}

pub fn name(at: usize) -> &'static str {
    ["Spiel", "Gespräch", "Musik", "System"][at]
}
pub fn color(at: usize) -> Color {
    [0x9b5cff, 0x22a867, 0xff4d8d, 0x2f8fe0][at]
}
pub fn strokes(at: usize) -> &'static [Stroke] {
    [sign::GAMEPAD, sign::HEADSET, sign::NOTE, sign::SCREEN][at]
}

impl Desktop {
    pub fn has_channels(&self) -> bool {
        self.sound.board.as_ref().is_some_and(|board| board.channels.on)
    }
    /// Nummern der Programme in diesem Kanal
    fn apps(&self, at: usize) -> Vec<usize> {
        let Some(board) = &self.sound.board else { return Vec::new() };
        (0..board.voices.len()).filter(|&voice| board.channels.of(&board.voices[voice].path) as usize == at).collect()
    }
    /// Der Kanal, zu dem dieser Regler gehört. `None` ohne Kanäle und beim Regler für alles.
    pub fn channel_of(&self, at: usize) -> Option<usize> {
        let board = self.sound.board.as_ref().filter(|board| board.channels.on)?;
        if at >= CHANNEL { Some(at - CHANNEL) } else { Some(board.channels.of(&board.voices.get(at.checked_sub(1)?)?.path) as usize) }
    }
    pub fn turn_channels(&mut self) {
        let user = self.session;
        let Some(board) = &mut self.sound.board else { return };
        board.channels.on ^= true;
        sound::set_channels(user, board.channels.clone());
        self.show_sound();
    }
    pub fn fold_channel(&mut self, at: usize) {
        self.sound.open = if self.sound.open == Some(at) { None } else { Some(at) };
        self.show_sound();
    }
    fn move_voice(&mut self, path: &str, to: usize) {
        let user = self.session;
        let Some(board) = &mut self.sound.board else { return };
        board.channels.move_to(path, Channel::ALL[to]);
        sound::set_channels(user, board.channels.clone());
        self.show_sound();
    }
    /// Mit der Tastatur geht ein Programm der Reihe nach durch die Kanäle.
    pub fn next_channel(&mut self, voice: usize) {
        let (Some(now), Some(path)) = (self.channel_of(voice + 1), self.voices().get(voice).map(|voice| voice.path.clone())) else { return };
        self.move_voice(&path, (now + 1) % Channel::ALL.len());
    }

    // ---- Wo was liegt ----
    fn plan_channels(&self) -> Plan {
        let room = self.work_on(self.dock.here).height() - 2 * calendar::AWAY;
        let fixed = HEAD + GAP + BUTTON + PAD + 3 * SMALL_GAP;
        let full = fixed + 4 * TALL;
        if full > room {
            return Plan { flat: true, open: None, height: fixed + 4 * FLAT };
        }
        let (mut open, mut more) = (None, 0);
        if let Some(at) = self.sound.open {
            let (count, left) = (self.apps(at).len(), room - full - APPS_PAD);
            let shown = if count as i32 * APP <= left { count } else { ((left - REST) / APP).max(0) as usize };
            if shown > 0 {
                open = Some((at, shown));
                more = APPS_PAD + APP * shown as i32 + if shown < count { REST } else { 0 };
            }
        }
        Plan { flat: false, open, height: full + more }
    }
    pub fn is_unfolded(&self, at: usize) -> bool {
        self.plan_channels().open.is_some_and(|open| open.0 == at)
    }
    pub fn channels_height(&self) -> i32 {
        self.plan_channels().height
    }
    fn channel_cards(&self, area: &Rect) -> Vec<Rect> {
        let (plan, mut top) = (self.plan_channels(), area.top + HEAD);
        (0..4).map(|at| {
            let apps = self.apps(at).len();
            let more = plan.open.filter(|open| open.0 == at).map_or(0, |(_, shown)| APPS_PAD + APP * shown as i32 + if shown < apps { REST } else { 0 });
            let card = Rect::sized(area.left + PAD, top, area.width() - 2 * PAD, if plan.flat { FLAT } else { TALL } + more);
            top = card.bottom + SMALL_GAP;
            card
        }).collect()
    }
    pub fn channel_parts(&self, area: &Rect) -> Vec<(Part, Rect)> {
        let (plan, right) = (self.plan_channels(), area.right - PAD - 4);
        let whole = Rect::sized(right - WHOLE, area.top + PAD + (BUTTON - SLIDER) / 2, WHOLE, SLIDER);
        let mut parts = vec![(Part::Mute(0), Rect { left: whole.left - 6 - SLIDER, right: whole.left - 6, ..whole }), (Part::Loud(0), whole)];
        for (at, card) in self.channel_cards(area).into_iter().enumerate() {
            let (left, end) = (card.left + 12, card.right - 12);
            let tile = Rect::sized(left, card.top + if plan.flat { (FLAT - TILE) / 2 } else { 8 }, TILE, TILE);
            parts.push((Part::Mute(CHANNEL + at), tile));
            let slider = |left: i32, top: i32| Rect::sized(left, top, end - 4 - NUMBER - left, SLIDER);
            if plan.flat {
                parts.push((Part::Loud(CHANNEL + at), slider(tile.right + 10, card.top + (FLAT - SLIDER) / 2)));
                continue;
            }
            let (apps, open) = (self.apps(at), plan.open.filter(|open| open.0 == at));
            if !apps.is_empty() {
                let fold = Rect::sized(end - ICON, card.top + 10, ICON, ICON);
                if open.is_none() {
                    let count = apps.len().min(MOST_ICONS) as i32;
                    parts.extend((0..).zip(&apps[..count as usize]).map(|(i, &voice)| (Part::Voice(voice), fold.moved((i - count) * ICON, 0))));
                }
                parts.push((Part::Fold(at), fold));
            }
            parts.push((Part::Loud(CHANNEL + at), slider(left, card.top + 45)));
            for (i, &voice) in (0..).zip(&apps[..open.map_or(0, |open| open.1)]) {
                let line = Rect::sized(left, card.top + TALL + 4 + APP * i + (APP - SLIDER) / 2, SLIDER, SLIDER);
                let named = Rect { left: line.right + 6, right: line.right + 6 + APP_NAME, ..line };
                parts.extend([(Part::Mute(voice + 1), line), (Part::Voice(voice), named), (Part::Loud(voice + 1), slider(named.right + 6, line.top))]);
            }
        }
        let wide = NORMAL.width("Ohne Kanäle", TITLE_SIZE) + 24;
        parts.push((Part::Channels, Rect::sized(area.left + PAD, area.bottom - PAD - BUTTON, wide, BUTTON)));
        parts
    }

    // ---- Ziehen ----
    /// Hier fing jemand an zu drücken. Ob es ein Klick wird, zeigt sich noch.
    pub fn press_voice(&mut self, part: Part) {
        let voice = match part {
            Part::Voice(at) => at,
            Part::Mute(at @ 1..CHANNEL) => at - 1,
            _ => return,
        };
        if let Some(path) = self.voices().get(voice).filter(|_| self.has_channels()).map(|voice| voice.path.clone()) {
            self.sound.carry = Some(Carry { path, from: self.pointer, seen: None });
        }
    }
    pub fn is_carrying(&self) -> bool {
        self.sound.carry.as_ref().is_some_and(|carry| carry.seen.is_some())
    }
    fn mixer_area(&self) -> Option<Rect> {
        self.control().filter(|control| control.is(control::View::Sound) && self.has_channels()).map(|_| self.areas_at_bar()[0])
    }
    fn aimed(&self) -> Option<usize> {
        let area = self.mixer_area()?;
        self.channel_cards(&area).iter().position(|card| card.contains(self.pointer.0, self.pointer.1))
    }
    pub fn drag_voice(&mut self) {
        let (Some(area), (x, y)) = (self.mixer_area(), self.pointer) else {
            self.sound.carry = None;
            return;
        };
        let Some(carry) = &mut self.sound.carry else { return };
        if carry.seen.is_none() && (x - carry.from.0).abs().max((y - carry.from.1).abs()) < PULL {
            return;
        }
        // Es bleibt im Mixer, auch wenn der Zeiger ihn verlässt.
        let side = ICON;
        let place = Rect::sized((x - side / 2).max(area.left + 4).min(area.right - 4 - side), (y - side / 2).max(area.top + 4).min(area.bottom - 4 - side), side, side);
        let old = carry.seen.replace(place);
        if old != Some(place) {
            self.damage_popup();
        }
    }
    /// Losgelassen. `true`, wenn gezogen wurde, dann ist es kein Klick mehr.
    pub fn drop_voice(&mut self) -> bool {
        let (aimed, carry) = (self.aimed(), self.sound.carry.take());
        let Some(carry) = carry.filter(|carry| carry.seen.is_some()) else { return false };
        if let Some(to) = aimed {
            self.move_voice(&carry.path, to);
        }
        self.damage_popup();
        true
    }

    // ---- Zeichnen ----
    /// Karten und Schrift, unter allem zum Anfassen
    pub fn channels_into(&self, canvas: &mut Canvas, cache: &mut TextCache, area: &Rect, inks: &Inks) {
        let (plan, aimed) = (self.plan_channels(), self.aimed().filter(|_| self.is_carrying()));
        for (at, card) in self.channel_cards(area).into_iter().enumerate() {
            plate(canvas, &card, ROUND, if aimed == Some(at) { inks.hover } else { inks.plate });
            if plan.flat {
                continue;
            }
            canvas.text(cache, &BOLD, TEXT_SIZE, card.left + 12 + TILE + 10, card.top + 8 + (TILE - BOLD.line(TEXT_SIZE)) / 2, name(at), inks.ink);
            if let Some((_, shown)) = plan.open.filter(|open| open.0 == at) {
                plate(canvas, &Rect::sized(card.left + 12, card.top + TALL, card.width() - 24, 1), 0, inks.hair);
                let rest = self.apps(at).len() - shown;
                if rest > 0 {
                    canvas.text(cache, &NORMAL, TITLE_SIZE, card.left + 14, card.bottom - REST, &format!("und {rest} weitere"), inks.second);
                }
            }
        }
    }
    /// Das Symbol eines Programms, aufgeklappt sein Name
    pub fn voice_into(&self, canvas: &mut Canvas, cache: &mut TextCache, place: &Rect, at: usize, inks: &Inks) {
        let Some(voice) = self.voices().get(at) else { return };
        if place.width() > ICON {
            canvas.text_within(cache, &NORMAL, TEXT_SIZE, place.left + 4, place.top + (place.height() - NORMAL.line(TEXT_SIZE)) / 2, place.width() - 8, &self.start.name_of(&voice.path), inks.ink);
        } else {
            self.voice_icon_into(canvas, cache, place, &voice.path);
        }
    }
    fn voice_icon_into(&self, canvas: &mut Canvas, cache: &mut TextCache, place: &Rect, path: &str) {
        let (icon, name) = (self.start.icon_of(path).unwrap_or(&[]), self.start.name_of(path));
        paint::icon_into(canvas, cache, icon, 24, &name, false, self.tint, (place.left + (place.width() - 24) / 2, place.top + (place.height() - 24) / 2));
    }
    /// Was an der Maus hängt, über allem anderen
    pub fn pulled_into(&self, canvas: &mut Canvas, cache: &mut TextCache) {
        if let Some((carry, place)) = self.sound.carry.as_ref().and_then(|carry| Some((carry, carry.seen?))) {
            self.voice_icon_into(canvas, cache, &place, &carry.path);
        }
    }
    pub fn channel_tile(&self, canvas: &mut Canvas, area: &Rect, at: usize, mute: bool) {
        canvas.rounded(area, 10, if mute { 0x5f5d66 } else { color(at) });
        sign(canvas, if mute { sign::SOUND_OFF } else { strokes(at) }, area.left + (area.width() - 20) / 2, area.top + (area.height() - 20) / 2, 20, 0xff_ffff);
    }
}

#[cfg(feature = "selftest")]
pub fn test(d: &mut Desktop) {
    use super::{bar::Look, control::View};
    use crate::sound::{Board, Channels, Voice};
    use nt::{option::*, sound::SOUND_FULL};
    let look = d.dock.look;
    let voice = |path: &str| Voice { path: path.into(), loud: SOUND_FULL, mute: false };
    let paths = [r"C:\a\Discord.exe", r"C:\a\Firefox.exe", r"C:\a\Spotify.exe", r"C:\a\Teams.exe"];
    let board = Board { loud: SOUND_FULL, mute: false, voices: paths.map(voice).into(), channels: Channels { on: true, ..Channels::NEW } };
    let middle = |area: Rect| ((area.left + area.right) / 2, (area.top + area.bottom) / 2);
    let scale = d.scale.percent();
    for (percent, set) in [(100, 0), (150, BAR_DOCK | BAR_GLASS), (200, 0), (200, BAR_TOP | BAR_GLASS)] {
        let name = format!("Kanäle {percent} {set:#x}");
        d.rescale(grafik::Scale::new(percent)).unwrap();
        d.set_bar(Look(set | BAR_MOTION_NONE));
        d.sound.open = None;
        d.pretend_sound(None);
        d.pretend_sound(Some(board.clone()));
        let at = middle(d.signs_on(0));
        d.click(at.0, at.1);
        d.use_control(Part::Open(View::Sound));
        let check = |d: &mut Desktop, what: &str| {
            let (area, work) = (d.areas_at_bar()[0], d.work_area());
            assert!(area.meet(&work) == area, "{name}, {what}: {area:?} in {work:?}");
            let parts = d.control_parts(&area, View::Sound);
            for (i, (part, place)) in parts.iter().enumerate() {
                assert!(place.meet(&area) == *place && place.width() >= 24 && place.height() >= 24, "{name}, {what}: {part:?} {place:?}");
                assert!(parts[..i].iter().all(|other| other.1.meet(place).is_empty()), "{name}, {what}: {part:?} liegt auf etwas");
            }
            d.paint();
            assert_eq!(d.stale(&d.all()), None, "{name}, {what}");
        };
        check(d, "zu");
        let flat = d.plan_channels().flat;
        assert!([0, 1, 2, 3].map(|at| d.apps(at).len()) == [0, 2, 1, 1] && (percent > 100 || !flat), "{name}");
        // Der Regler eines Kanals bewegt nur diesen.
        let slider = middle(d.control_place(Part::Loud(CHANNEL + 1)).unwrap());
        d.click(slider.0, slider.1);
        assert!(d.loud(CHANNEL + 1) == (50, false) && d.loud(CHANNEL) == (100, false) && d.loud(1) == (100, false), "{name}");
        let tile = middle(d.control_place(Part::Mute(CHANNEL + 3)).unwrap());
        d.click(tile.0, tile.1);
        assert!(d.loud(CHANNEL + 3) == (100, true) && d.loud(0) == (100, false), "{name}");
        check(d, "verstellt");
        if !flat {
            // Zugeklappt: Discord vom Gespräch zur Musik. Erst ein kleines Stück, das ist noch kein Ziehen.
            let from = middle(d.control_place(Part::Voice(0)).unwrap());
            let to = middle(d.control_place(Part::Loud(CHANNEL + 2)).unwrap());
            d.to(from.0, from.1);
            d.buttons(1);
            d.to(from.0 + 2, from.1);
            assert!(!d.is_carrying(), "{name}");
            d.to(to.0, to.1);
            assert!(d.is_carrying(), "{name}");
            check(d, "gezogen");
            d.buttons(0);
            assert!(!d.is_carrying() && d.channel_of(1) == Some(2) && d.loud(CHANNEL + 2) == (100, false), "{name}: {:?}", d.channel_of(1));
            check(d, "losgelassen");
            // Neben den Karten losgelassen ändert sich nichts.
            let from = middle(d.control_place(Part::Voice(0)).unwrap());
            d.to(from.0, from.1);
            d.buttons(1);
            d.to(2, 2);
            check(d, "daneben");
            d.buttons(0);
            assert!(d.channel_of(1) == Some(2) && d.control().is_some(), "{name}");
            // Ein Klick klappt auf, soweit Platz ist.
            let icon = middle(d.control_place(Part::Voice(0)).unwrap());
            d.click(icon.0, icon.1);
            assert!(d.sound.open == Some(2), "{name}");
            check(d, "auf");
            d.next_channel(0);
            assert!(d.channel_of(1) == Some(3), "{name}");
            check(d, "weitergeschoben");
            // Mehr Programme, als hineinpassen
            let many = Board { voices: (0..40).map(|at| voice(&format!("p{at:02}"))).collect(), ..board.clone() };
            d.sound.open = Some(3);
            d.pretend_sound(Some(many));
            check(d, "viele");
            // Mitten im Ziehen geht der Mixer zu.
            let from = middle(d.control_place(Part::Voice(0)).unwrap());
            d.to(from.0, from.1);
            d.buttons(1);
            d.to(from.0 + 40, from.1);
            d.close_popup();
            d.to(from.0 + 50, from.1);
            assert!(!d.is_carrying(), "{name}");
            d.buttons(0);
            d.paint();
            assert_eq!(d.stale(&d.all()), None, "{name}: zu");
        } else {
            d.use_control(Part::Channels);
            assert!(!d.has_channels(), "{name}");
            check(d, "ohne Kanäle");
            d.close_popup();
        }
    }
    d.sound.open = None;
    d.pretend_sound(None);
    d.rescale(grafik::Scale::new(scale)).unwrap();
    d.set_bar(look);
}
