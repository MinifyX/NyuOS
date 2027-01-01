// SPDX-License-Identifier: GPL-2.0-or-later
//! Zwei Tropfen in der Farbe des Benutzers, ohne eigene Farbe in zweien aus dem Regenbogen, zeigen auf die Stelle, an der gerade geschrieben wird, einer von oben und einer von unten. Viele
//! Programme zeichnen ihren Strich nur einen Punkt breit, und wie er aussieht, bestimmen sie selbst. Die Tropfen sind überall gleich.
//!
//! Wo die Stelle ist, meldet das Programm mit `NyuCaret`. Zu sehen sind sie nur in dem Fenster, das die Tastatur hat.
use super::*;
use grafik::{motion::{Curve, WHOLE}, Canvas, Color, Path};

/// Halbe Breite eines Tropfens, seine Höhe, sein Abstand zum Strich und der Rand darum in der Farbe der Fläche
const HALF: i32 = 4;
const TALL: i32 = 11;
const GAP: i32 = 1;
const RIM: i32 = 1;
/// So lange wachsen sie. Schnell los, sanft ans Ziel
const GROWS: u64 = 180 * MILLISECOND;
const EASE: Curve = Curve([160, 1000, 300, 1000]);
/// Manche Programme legen den Strich bei jeder Taste neu an. So lange bleibt stehen, was gleich wiederkommt.
const LINGERS: u64 = 60 * MILLISECOND;
/// Weiter außen oder größer ist kein Strich.
const FARTHEST: i32 = 0x4000;

/// Was gerade gezeichnet ist: der Strich auf dem Bildschirm, wie weit die Tropfen gewachsen sind und welche davon frei liegen
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Drops {
    line: Rect,
    part: i32,
    above: bool,
    below: bool,
}
impl Drops {
    /// Alles, was sie brauchen können
    pub fn area(&self) -> Rect {
        let (middle, side) = (self.line.left + self.line.width() / 2, HALF + RIM + 2);
        Rect::new(middle - side, self.line.top - GAP - TALL - RIM - 1, middle + side, self.line.bottom + GAP + TALL + RIM + 1)
    }
}
#[derive(Default)]
pub struct Caret {
    /// Der Benutzer will sie nicht.
    pub off: bool,
    /// Fenster und die Stelle ab der Ecke seines Inhalts
    window: u32,
    line: Rect,
    since: u64,
    /// Seit wann es sie nicht mehr gibt
    gone: Option<u64>,
    /// Seitdem wurde gerollt. Wer das nicht meldet, dessen Stelle stimmt nicht mehr.
    scrolled: bool,
    pub drops: Option<Drops>,
}

impl Desktop {
    fn put_caret(&mut self, id: u32, line: Option<Rect>) {
        let (now, caret) = (time::now(), &mut self.caret);
        let Some(line) = line else {
            if caret.window == id && caret.gone.is_none() {
                caret.gone = Some(now);
            }
            return;
        };
        let stays = caret.window == id && caret.gone.is_none_or(|gone| now - gone < LINGERS);
        if !stays {
            caret.since = now;
        }
        (caret.window, caret.line, caret.gone, caret.scrolled) = (id, line, None, false);
    }
    pub fn scroll_caret(&mut self) {
        self.caret.scrolled = true;
    }
    /// Wo sie jetzt hingehören
    fn drops_at(&self, now: u64) -> Option<Drops> {
        let caret = &self.caret;
        if caret.off || caret.scrolled || caret.window == 0 || caret.window != self.active || !self.is_open() || self.start.open || caret.gone.is_some_and(|gone| now - gone >= LINGERS) {
            return None;
        }
        let at = self.windows.iter().position(|window| window.id == caret.window)?;
        let window = &self.windows[at];
        let (client, line) = (window.client(), &caret.line);
        let line = line.moved(client.left, client.top);
        let middle = line.left + line.width() / 2;
        // Ein Menü oder ein anderes Fenster davor verdeckt sie.
        let free = |y: i32| !self.windows[at + 1..].iter().any(|over| over.is_shown() && over.frame.contains(middle, y) && !over.is_open_at(middle, y));
        if !window.is_shown() || window.flying || !client.contains(middle, (line.top + line.bottom) / 2) || !free((line.top + line.bottom) / 2) {
            return None;
        }
        let part = if self.is_calm() { WHOLE } else { EASE.at((now.saturating_sub(caret.since).min(GROWS) * WHOLE as u64 / GROWS) as i32) };
        Some(Drops { line, part, above: free(line.top - GAP - TALL / 2), below: free(line.bottom + GAP + TALL / 2) })
    }
    /// Vor jedem Bild: Fenster können gewandert sein oder jetzt davor liegen.
    pub fn fit_caret(&mut self) {
        let new = self.drops_at(time::now());
        if new != self.caret.drops {
            for drops in [core::mem::replace(&mut self.caret.drops, new), new].into_iter().flatten() {
                self.damage(drops.area());
            }
        }
    }
    /// Wann das nächste Bild fällig ist
    pub fn animate_caret(&self) -> Option<u64> {
        let (caret, now) = (&self.caret, time::now());
        let goes = caret.gone.map(|gone| gone + LINGERS).filter(|_| caret.drops.is_some());
        let grows = caret.drops.filter(|drops| drops.part < WHOLE).map(|_| now + SECOND / 60);
        goes.into_iter().chain(grows).min()
    }
    /// Oben und unten. Die Farbe ab Werk ist fast schwarz und ginge neben Text unter.
    pub fn drop_colors(&self) -> [Color; 2] {
        // Auf dunklen Flächen leuchten sie ungedämpft.
        let clear = |color| if grafik::is_dark() { color } else { grafik::readable(color) };
        self.tint.map_or_else(|| [0, 4 * 256].map(|place| clear(grafik::rainbow(place))), |tint| [clear(tint); 2])
    }
    pub fn caret_into(&self, canvas: &mut Canvas) {
        let Some(drops) = self.caret.drops.filter(|drops| drops.part > 0 && !drops.area().meet(&canvas.visible()).is_empty()) else { return };
        let (scale, mut canvas) = (canvas.scale(), canvas.real());
        let line = scale.rect(&drops.line);
        // Ab hier in 1/256 echten Punkten
        let fine = |points: i32| scale.size(points * 100) * 256 / 100;
        let grown = |length: i32| (i64::from(length) * i64::from(drops.part) / i64::from(WHOLE)) as i32;
        let (middle, half, tall, rim) = ((line.left + line.right) * 128, grown(fine(HALF)), grown(fine(TALL)), fine(RIM));
        for ((shown, tip, down), color) in [(drops.above, line.top * 256 - fine(GAP), -1), (drops.below, line.bottom * 256 + fine(GAP), 1)].into_iter().zip(self.drop_colors()) {
            if shown {
                canvas.path(drop_shape((middle, tip), half + rim, tall + 2 * rim, down, rim), tone(SURFACE));
                canvas.path(drop_shape((middle, tip), half, tall, down, 0), color);
            }
        }
    }
}
/// Tropfen, dessen Spitze auf `tip` zeigt. `down`: 1 hängt er darunter, -1 steht er darüber. `back` rückt die Spitze näher an den Strich.
fn drop_shape(tip: (i32, i32), half: i32, tall: i32, down: i32, back: i32) -> Path {
    let at = |x: i32, y: i32| (tip.0 + x, tip.1 + down * (y - back));
    // Unten ein halber Kreis, von dort zwei Bögen zur Spitze
    let (round, bend) = (tall - half, half * 141 / 256);
    let mut path = Path::default();
    let start = at(0, 0);
    path.go(start.0, start.1);
    path.curve(at(half / 3, round / 3), at(half, round * 3 / 5), at(half, round));
    path.curve(at(half, round + bend), at(bend, tall), at(0, tall));
    path.curve(at(-bend, tall), at(-half, round + bend), at(-half, round));
    path.curve(at(-half, round * 3 / 5), at(-half / 3, round / 3), start);
    path.close();
    path
}
/// Siehe `NyuCaret`.
pub fn set_caret(process: u32, id: u32, line: Option<[i32; 4]>) -> Result<(), Status> {
    let line = match line {
        Some([left, top, right, bottom]) => {
            let near = |at: i32| (-FARTHEST..=FARTHEST).contains(&at);
            if ![left, top, right, bottom].into_iter().all(near) || left > right || top > bottom {
                return Err(Status::INVALID_PARAMETER);
            }
            Some(Rect::new(left, top, right, bottom))
        }
        None => None,
    };
    with_own(process, id, |desktop| {
        desktop.put_caret(id, line);
        Ok(())
    })
}

/// `id` ist ein Fenster des Tests, das zu sehen ist.
#[cfg(feature = "selftest")]
pub fn test(process: u32, id: u32) {
    let line = Some([60, 80, 62, 100]);
    assert!(set_caret(process + 1, id, line) == Err(Status::ACCESS_DENIED));
    for wrong in [[62, 80, 60, 100], [60, 100, 62, 80], [i32::MIN, 0, i32::MAX, 0], [0, 0, 0, FARTHEST + 1]] {
        assert!(set_caret(process, id, Some(wrong)) == Err(Status::INVALID_PARAMETER));
    }
    let settled = |d: &mut Desktop| {
        d.caret.since = d.caret.since.saturating_sub(GROWS);
        d.caret.gone = d.caret.gone.map(|gone| gone.saturating_sub(LINGERS));
        d.fit_caret();
    };
    with(|d| d.activate(id)).unwrap();
    set_caret(process, id, line).unwrap();
    with(|d| {
        settled(d);
        // Von der Prüfung davor blendet noch das Startmenü aus.
        d.end_motions();
        let client = d.find(id).unwrap().client();
        let drops = d.caret.drops.expect("Keine Tropfen am Strich");
        assert!(drops == Drops { line: Rect::new(60, 80, 62, 100).moved(client.left, client.top), part: WHOLE, above: true, below: true });
        d.compose(&d.all());
        let (scale, [upper, lower]) = (d.scale, d.drop_colors());
        let color = |d: &Desktop, y: i32| d.image.read(scale.to(client.top + y))[scale.to(client.left + 61) as usize];
        // In den beiden Bäuchen steht die Farbe, der Strich selbst bleibt frei.
        let seen = [80 - GAP - TALL + HALF, 90, 100 + GAP + TALL - HALF].map(|y| color(d, y));
        assert!(seen[0] == upper && seen[2] == lower && ![upper, lower].contains(&seen[1]), "{seen:06x?} statt {upper:06x} und {lower:06x}, {drops:?}");
        d.dirty.clear();
        d.fit_caret();
        assert!(d.dirty.is_empty(), "Ohne Änderung zeichnet es neu");
        d.scroll_caret();
        d.fit_caret();
        assert!(d.caret.drops.is_none() && !d.dirty.is_empty());
        d.compose(&d.all());
        assert!(color(d, 80 - GAP - TALL + HALF) != upper, "Beim Rollen bleiben sie stehen");
    }).unwrap();
    // Gleich darauf neu angelegt: Sie wachsen nicht noch einmal.
    set_caret(process, id, line).unwrap();
    with(settled).unwrap();
    set_caret(process, id, None).unwrap();
    set_caret(process, id, Some([70, 80, 72, 100])).unwrap();
    with(|d| {
        d.fit_caret();
        assert!(d.caret.drops.is_some_and(|drops| drops.part == WHOLE), "{:?}", d.caret.drops);
        d.caret.off = true;
        d.fit_caret();
        assert!(d.caret.drops.is_none());
        d.caret.off = false;
        let active = core::mem::replace(&mut d.active, 0);
        d.fit_caret();
        assert!(d.caret.drops.is_none(), "In einem Fenster ohne Tastatur");
        d.active = active;
    }).unwrap();
    // Außerhalb des Fensters, und ganz weg
    set_caret(process, id, Some([-20, 80, -18, 100])).unwrap();
    with(|d| {
        settled(d);
        assert!(d.caret.drops.is_none());
    }).unwrap();
    set_caret(process, id, line).unwrap();
    set_caret(process, id, None).unwrap();
    with(|d| {
        settled(d);
        assert!(d.caret.drops.is_none());
        d.damage(d.all());
    }).unwrap();
    crate::println!("Test Schreibstelle: OK");
}
