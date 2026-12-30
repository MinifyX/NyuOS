// SPDX-License-Identifier: GPL-2.0-or-later
//! Eine Minute durchatmen: Der Kreis wird vier Sekunden größer und vier kleiner. Sie läuft los, sobald die Ansicht aufgeht.
use super::*;
use grafik::{care::rises, motion::WHOLE, sign::drawn};
use uhrwerk::care::{BREATH, BREATHS};

const HIGH: i32 = 218;
/// Halber Kreis: klein, und so viel kommt beim Einatmen dazu
const SMALL: i32 = 48;
const GROWS: i32 = 22;
const RING: i32 = 184;

/// `gone` steht nach der Minute auf ihrem Ende. In Millisekunden
#[derive(Default)]
pub struct Breath {
    since: u64,
    gone: Option<u64>,
}

impl Desktop {
    pub(super) fn breath_height(&self) -> i32 {
        HEAD + HIGH
    }
    pub(super) fn breath_parts(&self, area: &Rect, back: Rect) -> Vec<(Part, Rect)> {
        vec![(Part::Back, back), (Part::Breathe, Rect::sized((area.left + area.right - RING) / 2, area.top + HEAD + 4, RING, RING))]
    }
    pub(super) fn start_breath(&mut self) {
        self.breath = Breath { since: time::now(), gone: Some(0) };
        self.damage_popup();
    }
    /// Ein Klick auf den Kreis: anhalten oder noch einmal
    pub(super) fn turn_breath(&mut self) {
        if self.breath.gone.is_some_and(|gone| gone < BREATH * BREATHS) { self.breath = Breath::default() } else { self.start_breath() }
        self.damage_popup();
    }
    pub fn animate_breath(&mut self) -> Option<u64> {
        let gone = self.breath.gone.filter(|&gone| gone < BREATH * BREATHS)?;
        let Some(place) = self.control_place(Part::Breathe) else {
            self.breath = Breath::default();
            return None;
        };
        let now = time::now();
        let new = (now.saturating_sub(self.breath.since) / time::MILLISECOND).min(BREATH * BREATHS);
        // Wer wenig Bewegung will, sieht nur das Wort und den Ring, jede Sekunde neu.
        let calm = self.is_calm();
        if !calm || new / 1000 != gone / 1000 {
            self.breath.gone = Some(new);
            self.damage(place.grown(2));
        }
        Some(now + if calm { time::SECOND / 4 } else { time::SECOND / 60 })
    }
    pub(super) fn breath_into(&self, canvas: &mut Canvas, cache: &mut TextCache, place: &Rect, inks: &Inks, hot: bool) {
        let color = self.tint.map_or(0x4f6bd8, grafik::readable);
        let (x, y) = ((place.left + place.right) / 2, (place.top + place.bottom) / 2);
        let (gone, whole) = (self.breath.gone.unwrap_or(0), BREATH * BREATHS);
        let part = if self.is_calm() { WHOLE / 2 } else { rises(gone, BREATH) };
        let radius = SMALL + GROWS * part / WHOLE;
        for (more, alpha) in [(16, 30), (8, 56)] {
            let size = radius + more * (WHOLE / 2 + part / 2) / WHOLE;
            plate(canvas, &Rect::new(x - size, y - size, x + size, y + size), size, (color, alpha));
        }
        canvas.pill(&Rect::new(x - radius, y - radius, x + radius, y + radius), if hot { grafik::mix(color, WHITE, 22) } else { color });
        drawn(canvas, &[Stroke::Arc((100, 100), 95, 0, 360)], place.left, place.top, RING, grafik::mix(inks.plate.0, inks.ink, 30), 5);
        let degrees = (gone * 360 / whole) as i32;
        if degrees > 0 {
            drawn(canvas, &[Stroke::Arc((100, 100), 95, 0, degrees)], place.left, place.top, RING, color, 5);
        }
        let word = match self.breath.gone {
            None => "Los geht’s",
            Some(gone) if gone >= whole => "Geschafft",
            Some(gone) if gone / BREATH % 2 == 0 => "Einatmen",
            Some(_) => "Ausatmen",
        };
        centered(canvas, cache, &Rect::new(place.left, y - 12, place.right, y + 12), &BOLD, 15, word, WHITE);
        let below = Rect::new(place.left - 40, place.bottom + 6, place.right + 40, place.bottom + 26);
        centered(canvas, cache, &below, &NORMAL, TITLE_SIZE, "Vier Sekunden ein, vier aus", inks.second);
    }
}
