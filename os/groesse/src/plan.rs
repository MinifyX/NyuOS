// SPDX-License-Identifier: GPL-2.0-or-later
//! Aus dem Wunsch und der alten Größe wird die neue.
use crate::{LARGEST, MOST};
use grafik::Rect;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Unit {
    Pixel,
    Percent,
    Cm,
}
/// Eine gewünschte Seite in Hundertsteln ihrer Einheit
pub type Side = Option<u32>;
/// Was geschieht, wenn Breite und Höhe nicht zum Bild passen
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fit {
    /// Das ganze Bild passt hinein, eine Seite wird kürzer.
    Inside,
    /// Das Feld ist voll, was übersteht, fällt weg.
    Fill,
    Stretch,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Wish {
    /// So lang wird die längere Seite höchstens. Kleinere Bilder bleiben, wie sie sind.
    Longest(i32),
    Times(i32),
    Own { wide: Side, high: Side, unit: Unit, fit: Fit },
}
/// Der Ausschnitt des alten Bilds und wie groß er wird
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Plan {
    pub cut: Rect,
    pub size: (i32, i32),
}
/// Punkte je Zoll, wenn das Bild nichts dazu sagt
pub const DENSITY: i32 = 300;

/// `density` sind die Punkte je Zoll, das zählt nur bei Zentimetern. `None`, wenn nichts Brauchbares gewünscht ist.
pub fn plan(old: (i32, i32), density: i32, wish: Wish) -> Option<Plan> {
    if old.0 < 1 || old.1 < 1 {
        return None;
    }
    let whole = Rect::sized(0, 0, old.0, old.1);
    // `value * by / of`, gerundet und nie null
    let part = |value: i32, by: i64, of: i64| ((i64::from(value) * by + of / 2) / of.max(1)).clamp(1, i64::from(i32::MAX)) as i32;
    let (cut, size) = match wish {
        Wish::Longest(most) => {
            let long = old.0.max(old.1);
            (whole, if long <= most { old } else { (part(old.0, most.into(), long.into()), part(old.1, most.into(), long.into())) })
        }
        Wish::Times(times) => (whole, (old.0.checked_mul(times)?, old.1.checked_mul(times)?)),
        Wish::Own { wide, high, unit, fit } => {
            let real = |side: Side, old: i32| side.map(|value| {
                let value = i64::from(value);
                let long = match unit {
                    Unit::Pixel => (value + 50) / 100,
                    Unit::Percent => (i64::from(old) * value + 5000) / 10_000,
                    // Hundertstel Zentimeter, ein Zoll sind 2,54 cm
                    Unit::Cm => (value * i64::from(density) + 127) / 254,
                };
                long.clamp(0, i64::from(i32::MAX)) as i32
            });
            let (wide, high) = (real(wide, old.0), real(high, old.1));
            if wide == Some(0) || high == Some(0) {
                return None;
            }
            let ratio = (i64::from(old.0), i64::from(old.1));
            match (wide, high) {
                (None, None) => return None,
                (Some(wide), None) => (whole, (wide, part(wide, ratio.1, ratio.0))),
                (None, Some(high)) => (whole, (part(high, ratio.0, ratio.1), high)),
                (Some(wide), Some(high)) => {
                    // Ist das Feld breiter als das Bild?
                    let broad = i64::from(wide) * ratio.1 > i64::from(high) * ratio.0;
                    match fit {
                        Fit::Stretch => (whole, (wide, high)),
                        Fit::Inside if broad => (whole, (part(high, ratio.0, ratio.1), high)),
                        Fit::Inside => (whole, (wide, part(wide, ratio.1, ratio.0))),
                        Fit::Fill => {
                            // Der größte Ausschnitt in der Mitte mit diesen Seiten
                            let cut = if broad { (old.0, part(old.0, high.into(), wide.into()).min(old.1)) } else { (part(old.1, wide.into(), high.into()).min(old.0), old.1) };
                            (Rect::sized((old.0 - cut.0) / 2, (old.1 - cut.1) / 2, cut.0, cut.1), (wide, high))
                        }
                    }
                }
            }
        }
    };
    let fits = size.0 <= LARGEST && size.1 <= LARGEST && i64::from(size.0) * i64::from(size.1) <= MOST;
    fits.then_some(Plan { cut, size })
}
