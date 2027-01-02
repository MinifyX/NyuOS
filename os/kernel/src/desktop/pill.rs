// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Pille oben in der Mitte: Was sich meldet, ist dort erst groß zu lesen, dann klein, danach steht es nur noch in der Liste.
//!
//! Hierher kommt nur, was auch in der Liste steht. Knöpfe hat darin nur das System, etwa „Aufräumen“, wenn der Platz knapp wird. Fragen des Systems und Rechteabfragen bleiben Karten in `notice` und `rights`: Kommt
//! eine, ist hier nichts mehr zu sehen. Der Name des Absenders kommt immer vom System und steht immer da. Wer die Pille nicht will
//! (`BAR_NO_PILL`), bekommt alles als Karte unten rechts.
use super::{news::{self, Event}, notice::{Notice, Part}, paint::{cross, plate, TITLE_SIZE}, *};
use alloc::format;
use grafik::{mix, motion::WHOLE, Canvas, BOLD, NORMAL};
use nt::option::*;

/// Groß: Breite, Höhe, Rand links und rechts, Symbol, Knopf und Zeile
const BIG: (i32, i32) = (470, 64);
/// Mit Knöpfen. Die drei Werte sind Abstand, Rand um die Schrift und so viel Platz braucht der Text mindestens, sonst fehlt der zweite.
const WIDE: i32 = 640;
const CHOICE: (i32, i32, i32) = (8, 14, 170);
const PAD: i32 = 12;
const ICON: i32 = 42;
const BUTTON: i32 = 34;
const LINE: i32 = 19;
/// Klein: Höhe, größte Breite, Rand links, Symbol, Abstand und Rand rechts
const SMALL: i32 = 36;
const SMALL_MOST: i32 = 110;
const SMALL_ICON: i32 = 24;
const SMALL_INNER: (i32, i32, i32) = (6, 9, 13);
/// Zwischen zwei Pillen, und bis zum Rand oder zur Leiste
const GAP: i32 = 8;
const AWAY: i32 = 12;
const MOST: usize = 2;
/// So lange ist sie groß und danach noch einmal klein.
const LASTS: u64 = 6 * SECOND;
const CHANGES: u64 = 180 * MILLISECOND;

pub struct Pill {
    notice: Notice,
    /// So viel kam von diesem Absender, seit sie da ist.
    count: u32,
    big: bool,
    /// Sie verschwindet gerade und zählt nicht mehr.
    leaves: bool,
    /// Zuletzt groß oder klein geworden oder benutzt
    since: u64,
    /// Wie groß und wie deutlich sie gerade ist, bis `WHOLE`
    part: i32,
    alpha: i32,
}
#[derive(Default)]
pub struct Pills {
    all: Vec<Pill>,
    /// Ein Programm füllt den Bildschirm.
    hidden: bool,
    /// Letztes Bild der Bewegung, 0 = alles steht
    moved: u64,
}
/// Langsam los und langsam an
fn eased(part: i32) -> i32 {
    let (part, whole) = (i64::from(part), i64::from(WHOLE));
    (part * part * (3 * whole - 2 * part) / (whole * whole)) as i32
}
fn between(from: i32, to: i32, part: i32) -> i32 {
    from + (to - from) * part / WHOLE
}
/// Zeichnet etwas nur zu `part`. In Streifen, damit es wenig Speicher braucht.
pub(super) fn faded(canvas: &mut Canvas, area: &Rect, part: i32, mut draw: impl FnMut(&mut Canvas)) {
    const STRIP: i32 = 32;
    match part {
        0 => return,
        WHOLE => return draw(canvas),
        _ => {}
    }
    let (area, mut before) = (area.meet(&canvas.visible()), Vec::new());
    for top in (area.top..area.bottom).step_by(STRIP as usize) {
        let strip = Rect { top, bottom: (top + STRIP).min(area.bottom), ..area };
        before.clear();
        canvas.rows(&strip, |_, _, row| before.extend_from_slice(row));
        draw(&mut canvas.clipped(&strip));
        let mut before = before.iter();
        canvas.rows(&strip, |_, _, row| row.iter_mut().zip(&mut before).for_each(|(pixel, &old)| *pixel = mix(old, *pixel, (part * 255 / WHOLE) as u32)));
    }
}
impl Pill {
    fn text(&self) -> String {
        if self.count > 99 { "99+ neu".into() } else { format!("{} neu", self.count) }
    }
}

impl Desktop {
    /// Kommt das hierher? Neben einer Karte des Systems nie.
    pub fn takes_pill(&self, notice: &Notice) -> bool {
        notice.is_noted() && !self.dock.look.has(BAR_NO_PILL) && self.notices.is_empty()
    }
    pub fn has_pills(&self) -> bool {
        self.pills.all.iter().any(|pill| !pill.leaves)
    }
    /// Der Platz für beide, auch wenn nur eine da ist
    pub(super) fn pill_room(&self) -> Rect {
        let screen = self.bounds;
        let big = if self.pills.all.iter().any(|pill| pill.notice.choices().is_some()) { WIDE } else { BIG.0 };
        let wide = (big + GAP + SMALL_MOST).min(screen.width() - 2 * AWAY);
        let top = if self.dock.look.side() == BAR_TOP { self.home_on(0).bottom } else { screen.top } + AWAY;
        Rect::sized((screen.left + screen.right - wide) / 2, top, wide, BIG.1)
    }
    /// Leer, wenn keine zu sehen ist
    pub fn pill_zone(&self) -> Rect {
        if self.pills.all.is_empty() || self.pills.hidden || !self.is_open() { Rect::default() } else { self.pill_room() }
    }
    /// Neben einer kleinen muss auch die breite noch Platz haben.
    fn big_wide(&self, notice: &Notice) -> i32 {
        let room = self.pill_room().width();
        if notice.choices().is_some() { WIDE.min(room - GAP - SMALL_MOST) } else { BIG.0.min(room) }
    }
    /// Wo jede gerade liegt: nebeneinander in der Mitte
    fn pill_places(&self) -> Vec<Rect> {
        let zone = self.pill_zone();
        let sizes: Vec<(i32, i32, i32)> = self.pills.all.iter().map(|pill| {
            let (part, alpha) = (eased(pill.part), eased(pill.alpha));
            let (left, gap, right) = SMALL_INNER;
            let small = (left + SMALL_ICON + gap + NORMAL.width(&pill.text(), TITLE_SIZE) + right).min(SMALL_MOST);
            (between(SMALL, between(small, self.big_wide(&pill.notice), part), alpha), between(SMALL, BIG.1, part), alpha)
        }).collect();
        let gaps = sizes.windows(2).map(|two| GAP * two[0].2.min(two[1].2) / WHOLE).sum::<i32>();
        let mut left = (zone.left + zone.right - gaps - sizes.iter().map(|size| size.0).sum::<i32>()) / 2;
        sizes.iter().enumerate().map(|(at, &(wide, high, alpha))| {
            let area = Rect::sized(left, zone.top, wide, high).meet(&zone);
            left += wide + sizes.get(at + 1).map_or(0, |next| GAP * alpha.min(next.2) / WHOLE);
            area
        }).collect()
    }
    /// Symbol und Kreuz bleiben an ihrem Rand, auch solange sie noch wächst.
    fn pill_inner(&self, area: &Rect) -> Rect {
        Rect::sized(area.left, area.top + (area.height() - BIG.1) / 2, area.width(), BIG.1)
    }
    fn pill_close(&self, area: &Rect) -> Rect {
        let inner = self.pill_inner(area);
        Rect::sized(inner.right - PAD - BUTTON, inner.top + (BIG.1 - BUTTON) / 2, BUTTON, BUTTON)
    }
    /// Die Knöpfe von rechts nach links vor dem Kreuz, der wichtigere links. Ist es eng, fehlt der andere: Er steht auch in den Einstellungen.
    fn pill_choices(&self, notice: &Notice, area: &Rect) -> Vec<(Rect, Part, &'static str)> {
        let Some([yes, no]) = notice.choices() else { return Vec::new() };
        let (gap, pad, least) = CHOICE;
        let wide = |text: &str| NORMAL.width(text, TEXT_SIZE) + 2 * pad;
        let close = self.pill_close(area);
        let room = self.big_wide(notice) - 4 * PAD - ICON - BUTTON - wide(yes.1) - wide(no.1) - 2 * gap;
        let mut right = close.left;
        let mut all = Vec::new();
        for (part, text) in [no, yes].into_iter().skip(usize::from(room < least)) {
            let place = Rect::sized(right - gap - wide(text), close.top, wide(text), BUTTON);
            right = place.left;
            all.push((place, part, text));
        }
        all
    }
    pub fn damage_pills(&mut self) {
        let zone = self.pill_zone();
        if !zone.is_empty() {
            self.damage(zone.grown(SHADOW));
        }
    }
    pub fn hit_pill(&self, x: i32, y: i32) -> Option<Hit> {
        if !self.pill_zone().contains(x, y) {
            return None;
        }
        let (pill, area) = self.pills.all.iter().zip(self.pill_places()).find(|(pill, area)| !pill.leaves && area.contains(x, y))?;
        let part = if !pill.big {
            Part::Body
        } else if self.pill_close(&area).contains(x, y) {
            Part::Close
        } else {
            self.pill_choices(&pill.notice, &area).into_iter().find(|one| one.0.contains(x, y)).map_or(Part::Body, |one| one.1)
        };
        Some(Hit::Pill(pill.notice.entry, part))
    }

    /// Nimmt die von diesem Absender heraus, damit das Neue an ihre Stelle kommt. Sein Programm erfährt, dass das Alte weg ist.
    pub fn take_pill(&mut self, notice: &Notice) -> Option<(usize, Pill)> {
        let at = self.pills.all.iter().position(|pill| pill.notice.is_from(notice))?;
        self.damage_pills();
        let mut pill = self.pills.all.remove(at);
        if pill.leaves {
            pill.count = 0;
        } else if let Some(old) = pill.notice.answer.filter(|_| pill.notice.shown) {
            self.tell_program(&old, if notice.answer.is_some_and(|new| new.is_same(&old)) { Event::Hidden } else { Event::Late });
        }
        Some((at, pill))
    }
    pub fn show_pill(&mut self, notice: Notice, old: Option<(usize, Pill)>) {
        self.damage_pills();
        let calm = self.is_calm();
        self.pills.all.retain(|pill| !pill.leaves);
        if self.pills.all.len() >= MOST {
            // Die Nummern steigen, die kleinste ist am längsten da.
            let oldest = self.pills.all.iter().map(|pill| (pill.notice.rings(), pill.notice.entry)).min().map(|oldest| oldest.1);
            self.drop_pills(|other| Some(other.entry) == oldest, Event::Late, false);
        }
        let now = time::now();
        for other in self.pills.all.iter_mut().filter(|other| other.big) {
            (other.big, other.since) = (false, now);
        }
        let (at, old) = old.map_or((usize::MAX, None), |(at, pill)| (at, Some(pill)));
        let (count, part, alpha) = old.map_or((0, WHOLE, if calm { WHOLE } else { 0 }), |old| (old.count - u32::from(old.count > 0 && old.notice == notice), old.part, old.alpha));
        let at = at.min(self.pills.all.len());
        self.pills.all.insert(at, Pill { notice, count: count + 1, big: true, leaves: false, since: now, part, alpha });
        self.settle_pills();
        self.damage_pills();
        self.look();
    }
    /// Ohne Bewegung ist alles sofort, wo es hingehört.
    fn settle_pills(&mut self) {
        if self.is_calm() {
            self.pills.all.retain(|pill| !pill.leaves);
            self.pills.all.iter_mut().for_each(|pill| (pill.part, pill.alpha) = (if pill.big { WHOLE } else { 0 }, WHOLE));
        }
    }
    /// Nimmt weg, was passt. Mit `fades` verblasst es, sonst ist es sofort weg.
    pub fn drop_pills(&mut self, fits: impl Fn(&Notice) -> bool, event: Event, fades: bool) {
        if !self.pills.all.iter().any(|pill| fits(&pill.notice)) {
            return;
        }
        self.damage_pills();
        let mut told = Vec::new();
        for pill in self.pills.all.iter_mut().filter(|pill| !pill.leaves && fits(&pill.notice)) {
            pill.leaves = true;
            told.extend(pill.notice.answer.filter(|_| pill.notice.shown));
        }
        self.pills.all.retain(|pill| fades || !fits(&pill.notice));
        self.settle_pills();
        self.damage_pills();
        self.look();
        for answer in &told {
            self.tell_program(answer, event);
        }
    }
    pub fn pill_of(&self, fits: impl Fn(&Notice) -> bool) -> Option<u32> {
        self.pills.all.iter().find(|pill| !pill.leaves && fits(&pill.notice)).map(|pill| pill.notice.entry)
    }
    pub fn pill_entries(&self) -> Vec<u32> {
        self.pills.all.iter().filter(|pill| !pill.leaves).map(|pill| pill.notice.entry).collect()
    }
    /// Klick auf eine Pille: Eine kleine wird groß, eine große öffnet, was sich gemeldet hat.
    pub fn press_pill(&mut self, entry: u32, part: Part) {
        let Some(at) = self.pills.all.iter().position(|pill| !pill.leaves && pill.notice.entry == entry) else { return };
        if !self.pills.all[at].big {
            let now = time::now();
            self.damage_pills();
            for (i, pill) in self.pills.all.iter_mut().enumerate().filter(|(i, pill)| *i == at || pill.big) {
                (pill.big, pill.since) = (i == at, now);
            }
            self.settle_pills();
            self.damage_pills();
            return self.look();
        }
        if self.pills.all[at].notice.unpins() {
            self.drop_pills(|notice| notice.entry == entry, Event::Late, true);
            return self.answer_unpinned(part);
        }
        // Es klingelt weiter, bis jemand darauf antwortet, hier oder im Programm.
        if part == Part::Body && self.pills.all[at].notice.rings() {
            return start::choose_path(start::CLOCK.into());
        }
        if part == Part::Close && !self.pills.all[at].notice.rings() || self.pills.all[at].notice.answered(part) {
            self.drop_pills(|notice| notice.entry == entry, Event::Late, true);
            return self.see_entry(entry);
        }
        if let Some(path) = self.pills.all[at].notice.opens() {
            self.drop_pills(|notice| notice.entry == entry, Event::Late, true);
            self.see_entry(entry);
            return start::choose_path(path.into());
        }
        // Dass es angeklickt wurde, erfährt das Programm gleich, nicht auch noch, dass es weg ist.
        self.pills.all[at].notice.shown = false;
        self.drop_pills(|notice| notice.entry == entry, Event::Late, true);
        self.open_entry(entry);
    }

    pub fn animate_pills(&mut self) -> Option<u64> {
        self.animate_pills_at(time::now())
    }
    /// Macht sie klein, nimmt sie weg und bewegt sie. Liefert, wann wieder etwas zu tun ist.
    pub fn animate_pills_at(&mut self, now: u64) -> Option<u64> {
        if self.pills.all.is_empty() || !self.is_open() {
            return None;
        }
        // Vor einem Film oder Spiel ist sie nur zu sehen, wenn der Zeiger ganz oben ist.
        let ((x, y), screen) = (self.pointer, self.bounds);
        let wanted = screen.contains(x, y) && self.buttons == 0 && (y == screen.top || !self.pills.hidden && self.pill_room().contains(x, y));
        let hidden = self.is_full(0) && !wanted;
        if hidden != self.pills.hidden {
            self.damage_pills();
            self.pills.hidden = hidden;
            self.damage_pills();
            self.look();
        }
        let (under, mut told, mut old) = (self.under, Vec::new(), Vec::new());
        for pill in self.pills.all.iter_mut().filter(|pill| !pill.leaves) {
            let entry = pill.notice.entry;
            if !hidden && !core::mem::replace(&mut pill.notice.shown, true) {
                pill.since = now;
                told.extend(pill.notice.answer);
            }
            if matches!(under, Hit::Pill(id, _) if id == entry) || pill.notice.rings() {
                pill.since = now;
            }
            if now >= pill.since + LASTS {
                if core::mem::take(&mut pill.big) && !pill.notice.is_brief() { pill.since = now } else { old.push(entry) }
            }
        }
        for answer in &told {
            self.tell_program(answer, Event::Shown);
        }
        if !old.is_empty() {
            self.drop_pills(|notice| old.contains(&notice.entry), Event::Late, true);
        }
        let goals = |pill: &Pill| (if pill.big { WHOLE } else { 0 }, if pill.leaves { 0 } else { WHOLE });
        if self.pills.all.iter().any(|pill| (pill.part, pill.alpha) != goals(pill)) {
            let before = core::mem::replace(&mut self.pills.moved, now);
            if before != 0 {
                let by = if self.is_calm() { WHOLE } else { ((now.saturating_sub(before)).min(CHANGES) * WHOLE as u64 / CHANGES) as i32 };
                let toward = |from: i32, to: i32| from + (to - from).clamp(-by, by);
                self.damage_pills();
                for pill in &mut self.pills.all {
                    let (part, alpha) = goals(pill);
                    (pill.part, pill.alpha) = (toward(pill.part, part), toward(pill.alpha, alpha));
                }
                self.pills.all.retain(|pill| !pill.leaves || pill.alpha > 0);
                self.damage_pills();
                self.look();
            }
            return Some(now + SECOND / 60);
        }
        self.pills.moved = 0;
        self.pills.all.iter().map(|pill| pill.since + LASTS).min()
    }

    /// Kommt als Erstes, damit Leiste und Menüs davor liegen.
    pub fn pills_into(&self, canvas: &mut Canvas, cache: &mut TextCache) {
        let zone = self.pill_zone();
        if zone.grown(SHADOW).meet(&canvas.visible()).is_empty() {
            return;
        }
        for (pill, area) in self.pills.all.iter().zip(self.pill_places()) {
            let round = area.height() / 2;
            faded(canvas, &area.grown(SHADOW), eased(pill.alpha), |canvas| {
                self.shade(canvas, &zone, &area, round);
                let own = self.face_part(canvas, &zone, &area, round);
                let (inks, mark) = (news::card_inks(own), self.mark_inks(&own));
                let part = eased(pill.part);
                // Erst verblasst das eine, dann erscheint das andere.
                let canvas = &mut canvas.clipped(&area);
                faded(canvas, &area, (WHOLE - 2 * part).max(0), |canvas| {
                    let (left, gap, right) = SMALL_INNER;
                    let text = pill.text();
                    let wide = NORMAL.width(&text, TITLE_SIZE);
                    // Beim Verschwinden wird sie schmaler als ihr Inhalt, das Symbol bleibt dann am Rand.
                    let (left, middle) = (((area.left + area.right - left - SMALL_ICON - gap - wide - right) / 2).max(area.left) + left, (area.top + area.bottom) / 2);
                    self.sender_into(canvas, cache, &pill.notice, &Rect::sized(left, middle - SMALL_ICON / 2, SMALL_ICON, SMALL_ICON));
                    canvas.text(cache, &NORMAL, TITLE_SIZE, left + SMALL_ICON + gap, middle - NORMAL.line(TITLE_SIZE) / 2, &text, inks.ink);
                });
                faded(canvas, &area, (2 * part - WHOLE).max(0), |canvas| {
                    let (inner, close) = (self.pill_inner(&area), self.pill_close(&area));
                    self.sender_into(canvas, cache, &pill.notice, &Rect::sized(inner.left + PAD, inner.top + (BIG.1 - ICON) / 2, ICON, ICON));
                    let (left, top) = (inner.left + 2 * PAD + ICON, inner.top + BIG.1 / 2 - LINE);
                    // Gekürzt ist der Text wie in voller Breite, sonst liefen die Punkte beim Wachsen mit. Dazwischen endet er vor dem Kreuz.
                    let notice = &pill.notice;
                    let choices = self.pill_choices(notice, &area);
                    let end = choices.last().map_or(close.left, |one| one.0.left);
                    let room = end - PAD - left + self.big_wide(notice) - area.width();
                    let whole = &mut *canvas;
                    let canvas = &mut whole.clipped(&Rect { right: end - PAD / 2, ..area });
                    // Von wem es kommt, weiß nur das System. Kein Programm kann sich darüber mit einer anderen Überschrift hinwegschummeln.
                    let name = if notice.is_system() { "NyuOS" } else { notice.more.as_str() };
                    // Knöpfe hat nur das System, da braucht es seinen Namen nicht.
                    let own = if name == notice.title || !choices.is_empty() { 0 } else { NORMAL.width(name, TITLE_SIZE).min(room / 3) + GAP };
                    let title = BOLD.width(&notice.title, TEXT_SIZE).min(room - own);
                    canvas.text_within(cache, &BOLD, TEXT_SIZE, left, top + (LINE - BOLD.line(TEXT_SIZE)) / 2, title, &notice.title, inks.ink);
                    if own > 0 {
                        canvas.text_within(cache, &NORMAL, TITLE_SIZE, left + title + GAP, top + (LINE - NORMAL.line(TITLE_SIZE)) / 2, own - GAP, name, inks.second);
                    }
                    let mut text = notice.text.replace('\n', " ");
                    if !notice.short.is_empty() {
                        text = notice.short.clone();
                    } else if notice.is_system() && !notice.more.is_empty() {
                        text = format!("{text} {}", notice.more);
                    }
                    canvas.text_within(cache, &NORMAL, TEXT_SIZE, left, top + LINE + (LINE - NORMAL.line(TEXT_SIZE)) / 2, room, &text, inks.second);
                    let canvas = whole;
                    for (place, part, text) in choices {
                        let under = self.under == Hit::Pill(notice.entry, part);
                        let ink = if part == Part::Yes {
                            let (fill, ink) = mark;
                            canvas.rounded(&place, BUTTON / 2, if under { mix(fill, ink, 32) } else { fill });
                            ink
                        } else {
                            plate(canvas, &place, BUTTON / 2, if under { inks.hover } else { inks.plate });
                            inks.ink
                        };
                        news::centered(canvas, cache, &place, &NORMAL, TEXT_SIZE, text, ink);
                    }
                    plate(canvas, &close, BUTTON / 2, if self.under == Hit::Pill(notice.entry, Part::Close) { inks.hover } else { inks.plate });
                    cross(canvas, &close, 11, inks.ink);
                });
            });
        }
    }
    /// Symbol des Programms, beim System ein Laufwerk oder ein Ausrufezeichen
    fn sender_into(&self, canvas: &mut Canvas, cache: &mut TextCache, notice: &Notice, area: &Rect) {
        if !notice.is_system() || !notice.path.is_empty() {
            return self.program_icon_into(canvas, cache, &notice.path, area);
        }
        if notice.is_drive() {
            return self.drive_into(canvas, area);
        }
        if notice.rings() {
            return self.sign_into(canvas, area, grafik::sign::TIMER);
        }
        if let Some(sign) = notice.mark() {
            return self.sign_into(canvas, area, sign);
        }
        if notice.is_keyboard() {
            return self.keyboard_into(canvas, area);
        }
        if notice.is_good() {
            return self.good_into(canvas, area);
        }
        let size = area.width() * 4 / 7;
        canvas.rounded(area, area.width() * 3 / 10, DANGER);
        news::centered(canvas, cache, area, &BOLD, size, "!", WHITE);
    }
    /// Ohne Bewegung und ohne Rücksicht auf die Zeit weg
    pub fn clear_pills(&mut self) {
        self.damage_pills();
        self.pills = Pills::default();
        self.look();
    }
}

#[cfg(feature = "selftest")]
impl Desktop {
    /// Je Pille: ob sie groß ist, wie viel darin steht, und wo sie liegt
    pub fn pills(&self) -> Vec<(bool, u32, Rect)> {
        self.pills.all.iter().zip(self.pill_places()).filter(|(pill, _)| !pill.leaves).map(|(pill, area)| (pill.big, pill.count, area)).collect()
    }
    /// Lässt so viel Zeit vergehen und dann alles zur Ruhe kommen.
    pub fn age_pills(&mut self, by: u64) {
        let mut now = time::now() + by;
        self.pills.moved = 0;
        for _ in 0..40 {
            self.animate_pills_at(now);
            now += SECOND / 60;
        }
        // Was daran neu ist, zählt wieder ab jetzt.
        self.pills.all.iter_mut().for_each(|pill| pill.since = time::now());
    }
}
/// Bei verschieden großen Bildschirmen: Die Warnung bei wenig Platz steht als Pille und als Karte auf dem ersten in dessen Größe, und ihre Knöpfe sind genau dort, wo sie zu sehen sind.
#[cfg(feature = "selftest")]
pub(super) fn test_mixed(d: &mut Desktop) {
    let (look, pointer) = (d.dock.look, d.pointer);
    news::start_over(d);
    while notice::next_space().is_some() {}
    for set in [0, BAR_NO_PILL] {
        d.set_bar(bar::Look(set));
        for (part, order) in [(Part::Yes, notice::Space::Clean(b'D')), (Part::No, notice::Space::Mute(b'D'))] {
            d.to(5, d.bounds.bottom / 2);
            d.show_notice(Notice::drive(7, b'D'));
            d.age_pills(0);
            d.paint();
            let all: Vec<(Rect, Part)> = if set == 0 {
                d.pill_choices(&d.pills.all[0].notice, &d.pills()[0].2).into_iter().map(|one| (one.0, one.1)).collect()
            } else {
                d.answer_buttons().unwrap().map(|one| (one.0, one.1)).into()
            };
            let place = all.iter().find(|one| one.1 == part).unwrap().0;
            let middle = (place.top + place.bottom) / 2;
            // Unter der Maus ändert sich die Farbe bis an den Rand des Knopfs, daneben nicht. Gemessen wird am anderen Ende, denn der Zeiger steht mit im Bild.
            let (left, right) = ([place.left + 3, place.left - 3], [place.right - 4, place.right + 3]);
            for (own, [on, off]) in [(left, right), (right, left)] {
                d.to(off, middle);
                d.paint();
                let before = own.map(|x| d.seen((x, middle)));
                d.to(on, middle);
                d.paint();
                let after = own.map(|x| d.seen((x, middle)));
                assert!(before[0] != after[0] && before[1] == after[1], "{set:#x} {order:?} bei {own:?}: {before:x?} {after:x?}");
            }
            d.click(place.right - 4, middle);
            assert!(notice::next_space() == Some(order) && notice::next_space().is_none(), "{set:#x} {order:?}");
            d.age_pills(0);
            d.paint();
            assert!(d.pills().is_empty() && d.notices.is_empty(), "{set:#x} {order:?} ist weg");
        }
        assert_eq!(d.stale(&d.all()), None, "{set:#x}: Davon bleibt etwas stehen");
    }
    news::start_over(d);
    d.set_bar(look);
    d.to(pointer.0, pointer.1);
    d.paint();
}
/// Mit `only` nur eine der Lagen, denn jede zeichnet mehrmals den ganzen Bildschirm.
#[cfg(feature = "selftest")]
pub fn test(only: Option<usize>) {
    let scale = with(|d| d.scale.percent()).unwrap();
    with(|d| {
        let (look, pointer) = (d.dock.look, d.pointer);
        news::start_over(d);
        let new = Notice::noted;
        let middle = |area: Rect| ((area.left + area.right) / 2, (area.top + area.bottom) / 2);
        let looks = [(100, 0), (100, BAR_TOP | BAR_GLASS), (150, BAR_LEFT | BAR_GLASS), (200, BAR_TOP | BAR_DOCK), (125, BAR_RIGHT | BAR_CALM), (100, BAR_DOCK | BAR_GLASS)];
        for &(percent, set) in only.map_or(&looks[..], |at| &looks[at % looks.len()..][..1]) {
            d.rescale(Scale::new(percent)).unwrap();
            d.set_bar(bar::Look(set));
            d.to(5, d.bounds.bottom / 2);
            let name = |what: &str| format!("Pille {percent} {set:#x}: {what}");
            // Erscheint groß, beim zweiten Absender rückt die erste klein daneben.
            d.show_notice(new(1, "Fertig", "a"));
            assert!(d.notices.is_empty() && d.pills().len() == 1 && d.pills()[0].0);
            d.paint();
            d.animate_pills();
            d.animate_pills_at(time::now() + CHANGES / 2);
            d.paint();
            assert_eq!(d.stale(&d.all()), None, "{}", name("auf dem Weg"));
            d.age_pills(0);
            d.show_notice(new(2, "Noch etwas mit einer langen Überschrift, die nicht ganz hineinpasst", "b"));
            d.age_pills(0);
            d.paint();
            let shown = d.pills();
            let work = d.work_area();
            assert!(shown.len() == 2 && !shown[0].0 && shown[1].0 && shown[0].2.meet(&shown[1].2).is_empty(), "{}", name("zwei"));
            assert!(shown.iter().all(|one| one.2.meet(&work) == one.2) && shown[0].2.height() == SMALL && shown[1].2.height() == BIG.1, "{} {shown:?}", name("Lage"));
            assert_eq!(d.stale(&d.all()), None, "{}", name("bleibt stehen"));
            // Dasselbe noch einmal zählt nicht, etwas Neues schon. Mehr als zwei gibt es nie.
            d.show_notice(new(3, "Fertig", "a"));
            assert!(d.pills()[0].1 == 1 && d.pills()[0].0 && !d.pills()[1].0);
            d.show_notice(new(4, "Mehr", "a"));
            assert!(d.pills()[0].1 == 2);
            d.show_notice(new(5, "Dritte", "c"));
            assert!(d.pills().len() == 2 && d.pills().iter().filter(|one| one.0).count() == 1 && d.pill_entries() == [4, 5], "{}", name("mehr als zwei"));
            // Unter dem Zeiger bleibt sie groß, danach wird sie klein und verschwindet.
            d.age_pills(0);
            let at = middle(d.pills()[1].2);
            d.to(at.0, at.1);
            assert!(d.under == Hit::Pill(5, Part::Body));
            d.age_pills(LASTS + SECOND);
            assert!(d.pills().len() == 1 && d.pills()[0].0, "{}", name("unter dem Zeiger"));
            d.to(5, d.bounds.bottom / 2);
            d.age_pills(LASTS + SECOND);
            assert!(d.pills().len() == 1 && !d.pills()[0].0, "{}", name("wird nicht klein"));
            d.paint();
            // Ein Klick macht sie wieder groß, das Kreuz schließt sie.
            let at = middle(d.pills()[0].2);
            d.click(at.0, at.1);
            d.age_pills(0);
            assert!(d.pills()[0].0);
            let at = middle(d.pill_close(&d.pills()[0].2));
            d.click(at.0, at.1);
            assert!(d.pills().is_empty());
            d.age_pills(0);
            d.to(5, d.bounds.bottom / 2);
            d.paint();
            assert!(d.pill_zone().is_empty() && d.stale(&d.all()).is_none(), "{}", name("nach dem Schließen"));
            // Mit Knöpfen ist sie breiter, bleibt aber neben einer kleinen auf dem Bildschirm. Jeder tut nur seins.
            while notice::next_space().is_some() {}
            let choices = |d: &Desktop| d.pill_choices(&d.pills.all[1].notice, &d.pills()[1].2);
            for (part, order) in [(Part::Yes, notice::Space::Clean(b'D')), (Part::No, notice::Space::Mute(b'D'))] {
                d.show_notice(new(6, "Neben", "a"));
                d.show_notice(Notice::drive(7, b'D'));
                d.age_pills(0);
                d.paint();
                let shown = d.pills();
                assert!(shown.len() == 2 && shown.iter().all(|one| one.2.meet(&d.bounds) == one.2) && shown[0].2.meet(&shown[1].2).is_empty(), "{} {shown:?}", name("mit Knöpfen"));
                let all = choices(d);
                assert!(all.iter().all(|one| one.0.left > shown[1].2.left + 2 * PAD + ICON && one.0.right < d.pill_close(&shown[1].2).left), "{}", name("Lage der Knöpfe"));
                assert_eq!(d.stale(&d.all()), None, "{}", name("Knöpfe bleiben stehen"));
                // Ist es eng, fehlt der zweite, „Aufräumen“ nie.
                assert!(all.iter().any(|one| one.1 == Part::Yes) && (percent > 100 || all.len() == 2), "{}", name("Knöpfe"));
                if let Some(one) = all.iter().find(|one| one.1 == part) {
                    let at = middle(one.0);
                    d.to(at.0, at.1);
                    assert!(d.under == Hit::Pill(7, part));
                    d.click(at.0, at.1);
                    let (first, second) = (notice::next_space(), notice::next_space());
                    assert!(first == Some(order) && second.is_none() && !d.pill_entries().contains(&7), "{} {first:?} {second:?} {:?}", name("Wahl"), d.pill_entries());
                }
                d.to(5, d.bounds.bottom / 2);
                news::start_over(d);
            }
            d.show_notice(new(6, "Alt", "a"));
            d.age_pills(0);
            d.age_pills(LASTS);
            d.age_pills(LASTS);
            assert!(d.pills().is_empty(), "{}", name("geht nicht von selbst"));
        }
        // Eine Frage räumt sie sofort weg, und daneben kommt keine neue.
        d.set_bar(bar::Look::default());
        d.show_notice(new(7, "Vorher", "a"));
        d.show_notice(Notice::question(1));
        assert!(d.pill_zone().is_empty() && d.pills().is_empty() && d.notices.len() == 1, "Pille neben einer Frage");
        d.show_notice(new(8, "Danach", "a"));
        assert!(d.pills().is_empty() && d.notices.len() == 2);
        news::start_over(d);
        // Gesperrt ist nichts davon zu sehen oder zu treffen.
        d.show_notice(new(9, "Geheim", "a"));
        d.age_pills(0);
        let at = middle(d.pills()[0].2);
        d.lock(false);
        assert!(d.pill_zone().is_empty() && d.hit_pill(at.0, at.1).is_none() && d.animate_pills().is_none());
        d.unlock();
        // Füllt ein Programm den Bildschirm, ist sie nur da, wenn der Zeiger ganz oben ist.
        news::start_over(d);
        d.show_notice(new(10, "Film", "a"));
        d.to(d.bounds.right / 2, d.bounds.bottom / 2);
        let full = d.add(None, 0, "Ganz".into(), d.bounds, VISIBLE).unwrap();
        d.activate(full);
        d.animate_pills();
        assert!(d.pill_zone().is_empty() && !d.pills.all[0].notice.shown);
        d.to(d.bounds.right / 2, 0);
        d.animate_pills();
        assert!(!d.pill_zone().is_empty() && d.pills.all[0].notice.shown);
        d.remove(full);
        // Abgeschaltet verschwindet sie, und das Nächste kommt als Karte.
        d.set_bar(bar::Look(BAR_NO_PILL));
        assert!(d.pills().is_empty());
        d.show_notice(new(11, "Karte", "a"));
        assert!(d.pills().is_empty() && d.notices.len() == 1);
        news::start_over(d);
        d.set_bar(look);
        d.to(pointer.0, pointer.1);
        d.rescale(Scale::new(scale)).unwrap();
        d.damage(d.all());
        d.paint();
    });
    crate::println!("Test Pille: OK");
}
