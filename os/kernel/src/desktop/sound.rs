// SPDX-License-Identifier: GPL-2.0-or-later
//! Lautstärke: das Zeichen in der Leiste, die Regler im Kontrollzentrum, die Tasten der Tastatur und die Anzeige, die dabei kurz erscheint.
//!
//! Gerechnet wird in `crate::sound`. Hier steht nur, was zuletzt gezeigt wurde. Ohne Tonkarte ist von alldem nichts zu sehen.
use super::{channels::{self, Carry, CHANNEL}, control::{Part, View}, news::{card_inks, centered}, paint::TITLE_SIZE, *};
use crate::sound::{self, Board, Heard, Voice};
use alloc::format;
use grafik::{pane::Inks, sign::{self, sign, Stroke}, slide::{self, Ink, Skin, Slide}, Canvas, Color, NORMAL};
use nt::sound::SOUND_FULL;

/// Anzeige bei den Tasten: Größe, Rand und wie lange sie nach der letzten Taste bleibt
const SHOWN: (i32, i32) = (330, 52);
const SHOWN_PAD: i32 = 16;
const LASTS: u64 = 1500 * MILLISECOND;
/// So viel ändern eine Taste, ein Schritt des Mausrads und eine Pfeiltaste, in Hundertsteln.
const STEP: i32 = 2;
const ARROW: i32 = 5;
/// So lange ruht der Regler nach Rad oder Taste, dann kommt der Hinweiston. Gehalten gibt es so nur einen.
const SETTLE: u64 = 150 * MILLISECOND;
/// Farbe des Mikrofons, solange jemand mithört, auf hellem und auf dunklem Grund
const HEARD: Color = super::rights::ORANGE;
const HEARD_DARK: Color = 0xffb257;
/// Platz für die Zahl dahinter
pub const NUMBER: i32 = 46;

#[derive(Default)]
pub struct Sound {
    /// `None` ohne Tonkarte
    pub(super) board: Option<Board>,
    /// Dieser Regler hängt gerade an der Maus: Stelle, wie weit neben der Mitte der Knopf gefasst wurde und was vorher galt. Und ob inzwischen etwas Neues kam.
    slide: Option<(usize, i32, i32)>,
    /// Der zuletzt bewegte Regler und wie er gerade aussieht
    touch: (usize, Slide),
    /// Dann kommt der Hinweiston für `touch`.
    due: Option<u64>,
    stale: bool,
    /// Bis dahin ist die Anzeige zu sehen, 0 = gar nicht
    shown: u64,
    /// Dieser Kanal ist aufgeklappt, und dieses Programm hängt an der Maus.
    pub(super) open: Option<usize>,
    pub(super) carry: Option<Carry>,
    /// Diese Programme hören gerade am Mikrofon mit, und ob es stumm ist
    ears: (Vec<String>, bool),
}
/// Ein Programm fängt an oder hört auf, oder jemand hat die Lautstärke geändert.
static CHANGED: AtomicBool = AtomicBool::new(true);
pub fn changed() {
    CHANGED.store(true, Relaxed);
    super::CHANGED.signal();
}
/// Ein Regler auf halbem Weg soll halb so laut klingen. Für das Ohr ist das ein Viertel der Höhe. Genauso rechnet `wasapi`.
fn to_loud(percent: i32) -> u32 {
    let percent = percent.clamp(0, 100) as u32;
    (percent * percent * (SOUND_FULL / 16) + 312) / 625
}
/// So weit vom Anfang des Strichs steht die Mitte des Knopfs, in 1/256 Punkten.
fn knob(width: i32, percent: i32) -> i32 {
    slide::EDGE * 256 + (width - 2 * slide::EDGE) * 256 * percent / 100
}
fn to_percent(loud: u32) -> i32 {
    (0..=100).min_by_key(|&percent| to_loud(percent).abs_diff(loud)).unwrap_or(0)
}
/// Holt nach, was sich geändert hat.
pub fn renew() {
    if !CHANGED.swap(false, Relaxed) {
        return;
    }
    let Some(user) = with(|desktop| desktop.session) else { return };
    let (board, ears) = (sound::board(user), sound::ear::listeners(user));
    with(|desktop| if desktop.session == user {
        desktop.set_ears(ears);
        desktop.set_board(board);
    } else { CHANGED.store(true, Relaxed) });
}

fn loud_sign_place(area: &Rect) -> Rect {
    Rect::sized(area.left + SHOWN_PAD, area.top + (area.height() - 28) / 2, 28, 28)
}

impl Desktop {
    pub fn has_sound(&self) -> bool {
        self.sound.board.is_some()
    }
    fn set_board(&mut self, mut board: Option<Board>) {
        // Wer gerade schiebt, dem rutscht nichts unter der Maus weg.
        if self.sound.slide.is_some() || self.sound.carry.is_some() {
            self.sound.stale = true;
            return;
        }
        if let Some(board) = &mut board {
            board.voices.sort_by_cached_key(|voice| (self.start.name_of(&voice.path).to_lowercase(), voice.path.to_lowercase()));
        }
        if self.sound.board == board {
            return;
        }
        board.iter().flat_map(|board| &board.voices).for_each(|voice| self.want_icon(&voice.path));
        if self.has_sound() != board.is_some() {
            // Die anderen Zeichen und Programme rücken beiseite.
            self.damage_taskbar();
            self.sound.board = board;
            self.damage_taskbar();
        } else {
            self.sound.board = board;
        }
        self.show_sound();
    }
    fn set_ears(&mut self, ears: (Vec<String>, bool)) {
        if self.sound.ears == ears {
            return;
        }
        self.damage_taskbar();
        self.sound.ears = ears;
        self.damage_taskbar();
        self.fit_control();
    }
    /// Hört gerade jemand mit, oder ist das Mikrofon stumm? Nur dann ist etwas davon zu sehen.
    pub fn shows_microphone(&self) -> bool {
        !self.sound.ears.0.is_empty() || self.sound.ears.1
    }
    pub fn turn_microphone(&mut self) {
        // Gemerkt wird es im Mischer, `renew` holt es von dort.
        sound::ear::set_deaf(!self.sound.ears.1);
    }
    /// Die Zeile im Kontrollzentrum: wer mithört. Ein Klick macht das Mikrofon stumm.
    pub fn microphone_into(&self, canvas: &mut Canvas, cache: &mut TextCache, area: &Rect, inks: &Inks) {
        let (names, deaf) = (&self.sound.ears.0, self.sound.ears.1);
        let place = Rect::sized(area.left + 12, area.top + (area.height() - 38) / 2, 38, 38);
        if deaf { paint::plate(canvas, &place, 19, inks.hair) } else { canvas.pill(&place, HEARD) }
        sign(canvas, if deaf { sign::MICROPHONE_OFF } else { sign::MICROPHONE }, place.left + 9, place.top + 9, 20, if deaf { inks.ink } else { WHITE });
        let title = match &names[..] {
            [] => "Mikrofon".into(),
            [one] => self.start.name_of(one),
            [one, rest @ ..] => format!("{} und {} weitere", self.start.name_of(one), rest.len()),
        };
        let (left, half, wide) = (place.right + 10, area.top + area.height() / 2, NORMAL.width("Stumm schalten", TITLE_SIZE));
        let room = area.right - 14 - wide - 12 - left;
        canvas.text_within(cache, &grafik::BOLD, TEXT_SIZE, left, half - 1 - grafik::BOLD.line(TEXT_SIZE), room, &title, inks.ink);
        canvas.text_within(cache, &NORMAL, TITLE_SIZE, left, half, room, if deaf { "Das Mikrofon ist stumm" } else { "Hört gerade zu" }, inks.second);
        let text = if deaf { "Einschalten" } else { "Stumm schalten" };
        canvas.text(cache, &NORMAL, TITLE_SIZE, area.right - 14 - NORMAL.width(text, TITLE_SIZE), half - NORMAL.line(TITLE_SIZE) / 2, text, inks.ink);
    }
    /// Zeichnet alles neu, was die Lautstärke zeigt.
    pub(super) fn show_sound(&mut self) {
        (0..self.count_screens()).for_each(|at| self.damage(self.sound_on(at).grown(1)));
        self.damage(self.loud_area());
        self.fit_control();
    }
    /// Die Programme im Mixer
    pub fn voices(&self) -> &[Voice] {
        self.sound.board.as_ref().map_or(&[], |board| &board.voices)
    }
    /// Lautstärke in Hundertsteln und ob es stumm ist: 0 für alles zusammen, danach die Programme, ab `CHANNEL` die Kanäle
    pub(super) fn loud(&self, at: usize) -> (i32, bool) {
        match (&self.sound.board, at.checked_sub(1)) {
            (None, _) => (0, true),
            (Some(board), _) if at >= CHANNEL => (to_percent(board.channels.set[at - CHANNEL].0), board.channels.set[at - CHANNEL].1),
            (Some(board), None) => (to_percent(board.loud), board.mute),
            (Some(board), Some(at)) => board.voices.get(at).map_or((0, true), |voice| (to_percent(voice.loud), voice.mute)),
        }
    }
    fn set_loud(&mut self, at: usize, percent: i32, mute: bool) {
        let (loud, user) = (to_loud(percent), self.session);
        if self.loud(at) == (percent.clamp(0, 100), mute) {
            return;
        }
        let Some(board) = &mut self.sound.board else { return };
        match at.checked_sub(1) {
            _ if at >= CHANNEL => {
                board.channels.set[at - CHANNEL] = (loud, mute);
                sound::set_channels(user, board.channels.clone());
            }
            None => {
                (board.loud, board.mute) = (loud, mute);
                let _ = sound::change(user, nt::sound::SOUND_LOUD, loud.into());
                let _ = sound::change(user, nt::sound::SOUND_MUTE, mute.into());
            }
            Some(at) => {
                let Some(voice) = board.voices.get_mut(at) else { return };
                (voice.loud, voice.mute) = (loud, mute);
                sound::set_voice(user, voice.clone());
            }
        }
        self.show_sound();
    }
    /// Lauter oder leiser. Wer lauter macht, will auch etwas hören.
    pub fn step_loud(&mut self, at: usize, by: i32) {
        let (percent, mute) = self.loud(at);
        self.take_slider(at);
        self.set_loud(at, (percent + by).clamp(0, 100), mute && by < 0);
        let change = self.loud(at).0 - percent;
        if change != 0 {
            self.sound.touch.1.step(time::now(), change * 10);
            self.sound.due = Some(time::now() + SETTLE);
        }
    }
    pub fn arrow_loud(&mut self, at: usize, up: bool) {
        self.step_loud(at, if up { ARROW } else { -ARROW });
    }
    pub fn mute_loud(&mut self, at: usize) {
        let (percent, mute) = self.loud(at);
        self.set_loud(at, percent, !mute);
    }

    // ---- Mit der Maus ----
    pub fn is_sliding(&self) -> bool {
        self.sound.slide.is_some() || self.is_carrying()
    }
    pub fn press_loud(&mut self, at: usize) {
        let Some(area) = self.control_place(Part::Loud(at)) else { return };
        let was = self.loud(at).0;
        // Wer den Knopf neben der Mitte trifft, verschiebt ihn dadurch nicht.
        let beside = self.pointer.0 - area.left - knob(area.width(), was) / 256;
        let hit = beside.abs() <= slide::HALF.0;
        self.sound.slide = Some((at, if hit { beside } else { 0 }, was));
        self.take_slider(at);
        self.sound.due = None;
        self.sound.touch.1.press(time::now(), !hit);
        self.drag_loud();
    }
    pub fn drag_loud(&mut self) {
        let Some((at, beside, _)) = self.sound.slide else { return };
        let Some(area) = self.control_place(Part::Loud(at)) else { return self.release_loud() };
        let room = area.width() - 2 * slide::EDGE;
        let percent = ((self.pointer.0 - beside - area.left - slide::EDGE) * 100 + room / 2).div_euclid(room);
        self.set_loud(at, percent.clamp(0, 100), false);
    }
    pub fn release_loud(&mut self) {
        if let Some((at, _, was)) = self.sound.slide.take() {
            self.sound.touch.1.release(time::now(), (self.loud(at).0 - was) * 10);
            self.sound.due = Some(time::now());
        }
        if core::mem::take(&mut self.sound.stale) {
            changed();
        }
    }
    /// Das Rad dreht den Regler unter dem Zeiger, sonst den für alles.
    pub fn scroll_loud(&mut self, by: i32) {
        let at = match self.chosen_control() {
            Some(Part::Loud(at) | Part::Mute(at)) => at,
            _ if self.control().is_some_and(|control| control.is(View::Sound)) => 0,
            _ => return,
        };
        self.step_loud(at, if by < 0 { STEP } else { -STEP });
    }

    // ---- Mit den Tasten ----
    pub fn loud_key(&mut self, key: &Key) {
        let (word, bit) = (usize::from(key.code) / 64, 1u64 << (key.code % 64));
        let repeated = self.keys[word] & bit != 0;
        if !key.down {
            self.keys[word] &= !bit;
            return;
        }
        self.keys[word] |= bit;
        match key.code {
            // Gehalten schaltet es nicht hin und her.
            0xad if repeated => return,
            0xad => self.mute_loud(0),
            0xae => self.step_loud(0, -STEP),
            _ => self.step_loud(0, STEP),
        }
        // Ist der Regler schon zu sehen, reicht der.
        if self.control_place(Part::Loud(0)).is_none() {
            self.sound.shown = time::now() + LASTS;
            self.damage(self.loud_area().grown(SHADOW));
        }
    }
    /// Lässt Knopf und Welle laufen und nimmt die Anzeige wieder weg. Liefert, wann es weitergeht.
    pub fn animate_loud(&mut self) -> Option<u64> {
        let now = time::now();
        [self.animate_slider_at(now), self.note_at(now), self.animate_loud_at(now)].into_iter().flatten().min()
    }
    /// Spielt den Hinweiston, sobald er dran ist.
    fn note_at(&mut self, now: u64) -> Option<u64> {
        let due = self.sound.due?;
        if now < due {
            return Some(due);
        }
        self.sound.due = None;
        let at = self.sound.touch.0;
        if self.loud(at).1 || self.loud(0).1 {
            return None;
        }
        let whose = match at.checked_sub(1) {
            None => Heard::All,
            Some(_) if at >= CHANNEL => Heard::Channel(at - CHANNEL),
            Some(voice) => Heard::Program(&self.voices().get(voice)?.path),
        };
        sound::play_note(self.session, whose);
        None
    }
    fn animate_slider_at(&mut self, now: u64) -> Option<u64> {
        let (calm, at) = (self.is_calm(), self.sound.touch.0);
        let (percent, width) = (self.loud(at).0, self.slider_wide(at));
        // Ist er nicht zu sehen, bewegt sich auch nichts mehr.
        let Some(width) = width else {
            self.sound.touch.1 = Slide::default();
            return None;
        };
        if self.sound.touch.1.advance(now, knob(width, percent), width, calm) {
            self.damage_slider();
        }
        self.sound.touch.1.is_moving().then_some(now)
    }
    /// So lang ist der Strich, wo dieser Regler gerade zu sehen ist.
    fn slider_wide(&self, at: usize) -> Option<i32> {
        let shown = (at == 0 && self.sound.shown != 0).then(|| self.loud_slider(&self.loud_room()).width());
        self.control_place(Part::Loud(at)).map(|area| area.width()).or(shown)
    }
    /// Ab jetzt bewegt sich dieser Regler, von dort, wo er gerade steht. Der vorige kommt dabei zur Ruhe.
    fn take_slider(&mut self, at: usize) {
        if self.sound.touch.0 == at && self.sound.touch.1.is_moving() {
            return;
        }
        self.damage_slider();
        let (percent, width) = (self.loud(at).0, self.slider_wide(at).unwrap_or(0));
        self.sound.touch = (at, Slide::at(knob(width, percent)));
        self.damage_slider();
    }
    /// Zeichnet den zuletzt bewegten Regler neu, wo er gerade steht.
    fn damage_slider(&mut self) {
        let at = self.sound.touch.0;
        if let Some(area) = self.control_place(Part::Loud(at)) {
            self.damage(slide::room(&area));
        }
        if at == 0 {
            self.damage(self.loud_area());
        }
    }
    fn animate_loud_at(&mut self, now: u64) -> Option<u64> {
        if self.sound.shown == 0 {
            return None;
        }
        if now < self.sound.shown && self.is_open() {
            return Some(self.sound.shown);
        }
        self.damage(self.loud_room().grown(SHADOW));
        self.sound.shown = 0;
        self.look();
        None
    }
    /// Oben in der Mitte, unter dem, was sich dort gerade meldet
    fn loud_room(&self) -> Rect {
        let (pills, room) = (self.pill_zone(), self.pill_room());
        let top = if pills.is_empty() { room.top } else { pills.bottom + 8 };
        let wide = SHOWN.0.min(room.width());
        Rect::sized((room.left + room.right - wide) / 2, top, wide, SHOWN.1)
    }
    /// Leer, solange sie nicht zu sehen ist
    pub fn loud_area(&self) -> Rect {
        if self.sound.shown == 0 || !self.is_open() { Rect::default() } else { self.loud_room() }
    }

    // ---- Zeichnen ----
    fn loud_sign(&self) -> &'static [Stroke] {
        match self.loud(0) {
            (0, _) | (_, true) => sign::SOUND_OFF,
            (..=50, _) => sign::SOUND,
            _ => sign::SOUND_LOUD,
        }
    }
    /// So viel Platz brauchen Lautsprecher, Mikrofon und die Tasse fürs Wachbleiben in der Leiste hinter dem Zeichen für das Netz, entlang der Leiste.
    pub fn sound_long(&self) -> i32 {
        (i32::from(self.has_sound()) + i32::from(self.shows_microphone()) + i32::from(self.energy.awake.is_some())) * self.sign_step()
    }
    fn sign_step(&self) -> i32 {
        self.net_size() + if self.dock.look.is_upright() { 8 } else { 10 }
    }
    fn beside_net(&self, net: &Rect) -> Rect {
        let long = self.sign_step();
        if self.dock.look.is_upright() { net.moved(0, long) } else { net.moved(long, 0) }
    }
    fn sound_on(&self, at: usize) -> Rect {
        if self.has_sound() { self.beside_net(&self.net_on(at)) } else { Rect::default() }
    }
    pub fn sound_into(&self, canvas: &mut Canvas, net: &Rect, ink: Color) {
        let mut place = *net;
        if self.has_sound() {
            place = self.beside_net(&place);
            sign(canvas, self.loud_sign(), place.left, place.top, place.width(), ink);
        }
        if self.shows_microphone() {
            place = self.beside_net(&place);
            // Orange fällt neben den anderen Zeichen auf, stumm muss es das nicht.
            let (strokes, ink) = if self.sound.ears.1 { (sign::MICROPHONE_OFF, ink) } else { (sign::MICROPHONE, if ink == 0xff_ffff { HEARD_DARK } else { HEARD }) };
            sign(canvas, strokes, place.left, place.top, place.width(), ink);
        }
        if self.energy.awake.is_some() {
            place = self.beside_net(&place);
            sign(canvas, grafik::care::CUP, place.left, place.top, place.width(), ink);
        }
    }
    /// Ein Regler. `area` ist auch die Fläche, in der er sich anfassen lässt, dahinter steht die Zahl.
    pub fn slider_into(&self, canvas: &mut Canvas, cache: &mut TextCache, area: &Rect, at: usize, inks: &Inks) {
        let ((percent, mute), middle) = (self.loud(at), (area.top + area.bottom) / 2);
        let ink = if mute { Ink::One(inks.second) } else { self.channel_of(at).map_or(Ink::Bright(self.tint), |channel| Ink::One(channels::color(channel))) };
        let skin = Skin { ink, empty: inks.edge, body: 0xff_ffff };
        // In der Anzeige bei den Tasten ist der Strich anders lang als im Kontrollzentrum, dort steht er dann einfach richtig.
        let moves = self.sound.touch.0 == at && self.sound.touch.1.is_moving() && self.slider_wide(at) == Some(area.width());
        let still = Slide::at(knob(area.width(), percent));
        slide::draw(canvas, area, if moves { &self.sound.touch.1 } else { &still }, &skin);
        // Im Kopf über den Kanälen ist kein Platz für die Zahl.
        if at == 0 && self.has_channels() && self.control_place(Part::Loud(0)) == Some(*area) && self.control().is_some_and(|control| control.is(View::Sound)) {
            return;
        }
        let text = if mute { "Stumm".into() } else { format!("{percent} %") };
        let place = Rect::sized(area.right + 4, middle - 10, NUMBER, 20);
        let wide = NORMAL.width(&text, TITLE_SIZE);
        canvas.text(cache, &NORMAL, TITLE_SIZE, place.right - wide, middle - NORMAL.line(TITLE_SIZE) / 2, &text, inks.second);
    }
    /// Der Lautsprecher vor einem Regler, bei einem Programm dessen Symbol. Ein Klick schaltet stumm.
    pub fn mute_into(&self, canvas: &mut Canvas, cache: &mut TextCache, area: &Rect, at: usize, inks: &Inks) {
        if at >= CHANNEL {
            return self.channel_tile(canvas, area, at - CHANNEL, self.loud(at).1);
        }
        let Some(voice) = at.checked_sub(1).and_then(|at| self.voices().get(at)) else {
            return sign(canvas, self.loud_sign(), (area.left + area.right) / 2 - 10, (area.top + area.bottom) / 2 - 10, 20, inks.ink);
        };
        let (icon, name) = (self.start.icon_of(&voice.path).unwrap_or(&[]), self.start.name_of(&voice.path));
        let place = Rect::sized((area.left + area.right) / 2 - 13, (area.top + area.bottom) / 2 - 13, 26, 26);
        paint::icon_into(canvas, cache, icon, 26, &name, false, self.tint, (place.left, place.top));
        if voice.mute {
            canvas.rounded(&place, 7, 0x3a3942);
            sign(canvas, sign::SOUND_OFF, place.left + 4, place.top + 4, 18, WHITE);
        }
    }
    fn loud_slider(&self, area: &Rect) -> Rect {
        let sign = loud_sign_place(area);
        Rect { left: sign.right + 8, right: area.right - SHOWN_PAD - 4 - NUMBER, ..sign }
    }
    pub fn loud_into(&self, canvas: &mut Canvas, cache: &mut TextCache) {
        let area = self.loud_area();
        if area.is_empty() || area.grown(SHADOW).meet(&canvas.visible()).is_empty() {
            return;
        }
        let round = area.height() / 2;
        self.shade(canvas, &area, &area, round);
        let inks = card_inks(self.face_part(canvas, &area, &area, round));
        let sign = loud_sign_place(&area);
        self.mute_into(canvas, cache, &sign, 0, &inks);
        self.slider_into(canvas, cache, &self.loud_slider(&area), 0, &inks);
    }
    /// Steht im Mixer, solange nichts spielt.
    pub fn no_voices_into(&self, canvas: &mut Canvas, cache: &mut TextCache, area: &Rect, inks: &Inks) {
        centered(canvas, cache, area, &NORMAL, TITLE_SIZE, "Gerade spielt kein Programm Ton.", inks.second);
    }
}

#[cfg(feature = "selftest")]
impl Desktop {
    /// Als gäbe es eine Tonkarte und diese Programme. Liefert, was vorher galt.
    pub fn pretend_sound(&mut self, board: Option<Board>) -> Option<Board> {
        let old = self.sound.board.clone();
        self.set_board(board);
        old
    }
}
#[cfg(feature = "selftest")]
pub fn test() {
    use super::bar::Look;
    use nt::option::*;
    assert!(to_loud(0) == 0 && to_loud(100) == SOUND_FULL && to_loud(50) == SOUND_FULL / 4 && (0..=100).all(|percent| to_percent(to_loud(percent)) == percent));
    let was = sound::board(0).map(|board| (board.loud, board.mute));
    with(|d| {
        let (look, pointer) = (d.dock.look, d.pointer);
        news::start_over(d);
        let voice = |name: &str, percent| Voice { path: format!(r"C:\Programme\{name}.exe"), loud: to_loud(percent), mute: false };
        let board = Board { loud: to_loud(40), mute: false, voices: alloc::vec![voice("Spiel", 70), voice("anruf", 100), voice("Musik", 30)], channels: sound::Channels::NEW };
        let old = d.pretend_sound(None);
        let middle = |area: Rect| ((area.left + area.right) / 2, (area.top + area.bottom) / 2);
        let press = |d: &mut Desktop, code: u8, down: bool| d.key(Key { code, scan: 1, extended: true, down, c: None, dead: None }, &Keyboard::default());
        for set in [0, BAR_TOP | BAR_GLASS, BAR_LEFT, BAR_DOCK, BAR_DOCK | BAR_RIGHT | BAR_GLASS] {
            let name = format!("Lautstärke {set:#x}");
            d.set_bar(Look(set | BAR_MOTION_NONE));
            d.paint();
            // Das Zeichen macht sich Platz neben dem für das Netz und verschwindet mit der Karte.
            let (clock, net) = (d.clock_on(0), d.net_on(0));
            d.pretend_sound(Some(board.clone()));
            let sign = d.sound_on(0);
            // Im Dock liegt die Uhr mit den Zeichen auf einer Fläche. Dort zählt, wo ihre Schrift anfängt.
            let mut words = d.clock_on(0);
            if d.has_dock() {
                if d.dock.look.is_upright() { words.top = d.dock_signs(0).bottom } else { words.left = words.right - 15 - d.clock_wide() }
            }
            assert!(sign.meet(&d.signs_on(0)) == sign && sign.meet(&d.net_on(0)).is_empty() && !words.is_empty() && sign.meet(&words).is_empty(), "{name}: {sign:?} {:?} {:?}", d.net_on(0), d.clock_on(0));
            d.paint();
            assert_eq!(d.stale(&d.all()), None, "{name}: Zeichen");
            let at = middle(sign);
            d.click(at.0, at.1);
            assert!(d.control().is_some_and(|control| control.is(View::Main)), "{name}");
            // Schieben: Wo der Zeiger ist, steht der Knopf, auch über das Ende hinaus.
            let slider = d.control_place(Part::Loud(0)).unwrap();
            let (y, half) = (middle(slider).1, middle(slider).0);
            d.to(half, y);
            d.buttons(1);
            assert!(d.loud(0) == (50, false) && d.is_sliding(), "{name}: {:?}", d.loud(0));
            d.to(slider.right + 300, y - 90);
            assert!(d.loud(0) == (100, false), "{name}: {:?}", d.loud(0));
            d.to(slider.left - 5, y);
            assert!(d.loud(0) == (0, false), "{name}: {:?}", d.loud(0));
            d.to(half, y);
            d.buttons(0);
            assert!(d.loud(0) == (50, false) && !d.is_sliding() && d.control().is_some(), "{name}");
            // Danach laufen Knopf und Welle zu Ende und lassen nichts zurück.
            let now = time::now();
            assert!(d.sound.due.is_some_and(|due| due <= now) && d.is_calm() == d.animate_slider_at(now).is_none(), "{name}");
            for later in [60, 200, 500, 1000, 2000, 4000, 8000] {
                d.animate_slider_at(now + later * MILLISECOND);
                d.paint();
                assert_eq!(d.stale(&d.all()), None, "{name}: Welle nach {later} ms");
            }
            assert!(!d.sound.touch.1.is_moving() && d.animate_slider_at(now + 8000 * MILLISECOND).is_none(), "{name}");
            // Wer den Knopf neben der Mitte anfasst, verschiebt ihn nicht.
            d.to(half + 6, y);
            d.buttons(1);
            d.to(half + 6, y + 200);
            assert!(d.loud(0) == (50, false), "{name}: {:?}", d.loud(0));
            d.to(half, y);
            d.buttons(0);
            // Mit Tasten kommt der Ton erst, wenn Ruhe ist, und nur einmal.
            let (loud, now) = (d.loud(0).0, time::now());
            d.step_loud(0, STEP);
            d.step_loud(0, -STEP);
            assert!(d.loud(0).0 == loud && d.note_at(now).is_some_and(|due| due >= now + SETTLE) && d.note_at(now + 2 * SETTLE + MILLISECOND * 100).is_none() && d.sound.due.is_none(), "{name}");
            d.set_loud(0, 50, false);
            d.paint();
            assert_eq!(d.stale(&d.all()), None, "{name}: geschoben");
            // Der Mixer: sortiert, jedes mit eigenem Regler, und ein Klick auf das Symbol schaltet nur dieses stumm.
            d.use_control(Part::Open(View::Sound));
            assert!(d.voices().iter().map(|voice| d.start.name_of(&voice.path)).eq(["anruf", "Musik", "Spiel"].map(String::from)), "{name}");
            let (area, work) = (d.areas_at_bar()[0], d.work_area());
            assert!(area.meet(&work) == area, "{name}: {area:?} in {work:?}");
            let mute = middle(d.control_place(Part::Mute(2)).unwrap());
            d.click(mute.0, mute.1);
            assert!([0, 1, 2, 3].map(|at| d.loud(at)) == [(50, false), (100, false), (30, true), (70, false)], "{name}");
            let third = middle(d.control_place(Part::Loud(3)).unwrap());
            d.click(third.0, third.1);
            assert!(d.loud(3) == (50, false) && d.loud(0) == (50, false), "{name}");
            // Etwas Neues kommt erst nach dem Loslassen an.
            d.buttons(1);
            d.set_board(Some(Board { voices: Vec::new(), ..board.clone() }));
            assert!(d.voices().len() == 3 && d.is_sliding());
            d.buttons(0);
            assert!(CHANGED.swap(false, Relaxed), "{name}: Neues ging verloren");
            d.paint();
            assert_eq!(d.stale(&d.all()), None, "{name}: Mixer");
            // Mehr, als hineinpassen, und gar keins
            for count in [40, 0] {
                d.set_board(Some(Board { voices: (0..count).map(|at| voice(&format!("p{at:02}"), 50)).collect(), ..board.clone() }));
                let area = d.areas_at_bar()[0];
                assert!(area.meet(&work) == area, "{name} {count}: {area:?} in {work:?}");
                d.paint();
                assert_eq!(d.stale(&d.all()), None, "{name}: {count} Programme");
            }
            d.close_popup();
            // Tasten: Die Anzeige erscheint, bleibt kurz und lässt nichts zurück.
            d.set_board(Some(board.clone()));
            for (code, wanted) in [(0xaf, (42, false)), (0xae, (40, false)), (0xad, (40, true)), (0xad, (40, true)), (0xaf, (42, false))] {
                // Zweimal hintereinander ohne Loslassen: gehalten
                press(d, code, true);
                assert!(d.loud(0) == wanted && !d.loud_area().is_empty(), "{name}: {code:#x} {:?}", d.loud(0));
                if code != 0xad {
                    press(d, code, false);
                }
            }
            press(d, 0xad, false);
            d.paint();
            assert_eq!(d.stale(&d.all()), None, "{name}: Anzeige");
            assert!(d.animate_loud_at(time::now()).is_some() && d.animate_loud_at(time::now() + LASTS + 1).is_none() && d.loud_area().is_empty());
            d.paint();
            assert_eq!(d.stale(&d.all()), None, "{name}: Anzeige weg");
            d.pretend_sound(None);
            assert!((d.clock_on(0), d.net_on(0)) == (clock, net) && d.sound_on(0).is_empty(), "{name}: Platz bleibt frei");
        }
        // Hört jemand mit, steht das Mikrofon in der Leiste und im Kontrollzentrum. Beides verschwindet spurlos.
        for set in [0, BAR_LEFT, BAR_DOCK] {
            d.set_bar(Look(set | BAR_MOTION_NONE));
            d.pretend_sound(Some(board.clone()));
            d.paint();
            let (long, clock) = (d.sound_long(), d.clock_on(0));
            for ears in [(alloc::vec![board.voices[0].path.clone()], false), (board.voices.iter().map(|voice| voice.path.clone()).collect(), false), (Vec::new(), true), (alloc::vec![board.voices[0].path.clone()], true)] {
                d.set_ears(ears);
                assert!(d.shows_microphone() && d.sound_long() == 2 * d.sign_step(), "Mikrofon {set:#x}");
                d.paint();
                assert_eq!(d.stale(&d.all()), None, "Mikrofon {set:#x}");
                d.toggle_control(false);
                d.paint();
                let (row, slider) = (d.control_place(Part::Deaf).unwrap(), d.control_place(Part::Loud(0)).unwrap());
                assert!(row.bottom <= slider.top && d.areas_at_bar()[0].meet(&row) == row && d.stale(&d.all()).is_none(), "Mikrofon {set:#x}: {row:?} {slider:?}");
                d.close_popup();
            }
            d.set_ears(Default::default());
            d.toggle_control(false);
            assert!((d.sound_long(), d.clock_on(0)) == (long, clock) && d.control_place(Part::Deaf).is_none());
            d.close_popup();
            d.paint();
            assert_eq!(d.stale(&d.all()), None, "Mikrofon {set:#x}: weg");
        }
        channels::test(d);
        d.sound.due = None;
        d.pretend_sound(old);
        d.set_bar(look);
        d.to(pointer.0, pointer.1);
        news::start_over(d);
        d.damage(d.all());
        d.paint();
    });
    // Das Probieren hat die echten Regler mitbewegt.
    let (loud, mute) = was.unwrap_or((SOUND_FULL, false));
    let _ = sound::change(0, nt::sound::SOUND_LOUD, loud.into());
    let _ = sound::change(0, nt::sound::SOUND_MUTE, mute.into());
    sound::set_channels(with(|d| d.session).unwrap_or(0), sound::Channels::NEW);
    crate::println!("Test Lautstärke: OK");
}
