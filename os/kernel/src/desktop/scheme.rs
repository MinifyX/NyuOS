// SPDX-License-Identifier: GPL-2.0-or-later
//! Aussehen der Konsole: Schriftgröße, Eingabemarke und Farben, siehe `nt::option::OPTION_CONSOLE`. Eine Stelle merkt sich nur die
//! Nummer ihrer Farbe. So wechselt auch das die Farbe, was schon dasteht.
use super::{start, Desktop};
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};
use grafik::{theme::SCHEMES, Color};
use nt::option::*;

/// Hintergrund und Text stehen hinter den 16 Farben der Programme.
pub const BACK: u32 = 16;
pub const INK: u32 = 17;
static LOOK: AtomicU32 = AtomicU32::new(CONSOLE_FIRST);
/// Die eigenen Farben des angemeldeten Benutzers
static OWN: [AtomicU32; 18] = {
    let (mut own, mut at) = ([const { AtomicU32::new(0) }; 18], 0);
    while at < 18 {
        own[at] = AtomicU32::new(SCHEMES[0].1[at]);
        at += 1;
    }
    own
};

pub fn look() -> u32 {
    LOOK.load(Relaxed)
}
pub fn color(number: u32) -> Color {
    let number = number.min(INK) as usize;
    SCHEMES.get((look() & CONSOLE_COLORS) as usize).map_or_else(|| OWN[number].load(Relaxed), |scheme| scheme.1[number])
}
/// Höhe der Schrift in Punkten
pub fn size() -> i32 {
    ((look() & CONSOLE_SIZE) / CONSOLE_SIZE_ONE) as i32
}
pub fn is_fine(look: u32) -> bool {
    look & !(CONSOLE_COLORS | CONSOLE_CURSOR | CONSOLE_SIZE) == 0 && look & CONSOLE_COLORS <= CONSOLE_OWN && look & CONSOLE_CURSOR != CONSOLE_CURSOR
        && (CONSOLE_LEAST..=CONSOLE_MOST).contains(&((look & CONSOLE_SIZE) / CONSOLE_SIZE_ONE))
}

impl Desktop {
    pub fn set_console(&mut self, look: u32) {
        if LOOK.swap(look, Relaxed) != look {
            self.each_console(|own| {
                own.fit_console();
                own.damage_title(own.console.window);
            });
        }
    }
    /// Farbe wie bei `OPTION_CONSOLE_COLOR`
    pub fn set_console_color(&mut self, value: u32) {
        OWN[(value >> 24).min(INK) as usize].store(value & 0xff_ffff, Relaxed);
        if look() & CONSOLE_COLORS == CONSOLE_OWN {
            self.each_console(|own| {
                own.fit_console();
                own.damage_title(own.console.window);
            });
        }
    }
    /// Beim Benutzerwechsel ist alles wieder wie am Anfang.
    pub fn reset_console(&mut self) {
        for (own, &color) in OWN.iter().zip(&SCHEMES[0].1) {
            own.store(color, Relaxed);
        }
        self.set_console(CONSOLE_FIRST);
    }
    /// Strg und Mausrad über der Konsole
    pub fn zoom_console(&mut self, by: i32) {
        let size = (size() + by.signum()).clamp(CONSOLE_LEAST as i32, CONSOLE_MOST as i32) as u32;
        let new = look() & !CONSOLE_SIZE | size * CONSOLE_SIZE_ONE;
        if new != look() {
            self.set_console(new);
            start::remember();
        }
    }
}

#[cfg(feature = "selftest")]
pub fn test() {
    let size = |size: u32| size * CONSOLE_SIZE_ONE;
    assert!(is_fine(CONSOLE_FIRST) && is_fine(CONSOLE_OWN | CONSOLE_LINE | size(CONSOLE_MOST)) && !is_fine(0) && !is_fine(CONSOLE_OWN + 1 | size(14)));
    assert!(!is_fine(CONSOLE_CURSOR | size(14)) && !is_fine(size(CONSOLE_LEAST - 1)) && !is_fine(size(CONSOLE_MOST + 1)) && !is_fine(1 << 31 | CONSOLE_FIRST));
    super::with(|d| {
        let text = |d: &mut Desktop| d.console.front().map(|terminal| (terminal.columns(), terminal.read().0.trim_end().is_empty()));
        let before = text(d);
        d.set_console(CONSOLE_OWN | CONSOLE_BLOCK | size(24));
        assert!(text(d) < before && color(BACK) == SCHEMES[0].1[BACK as usize]);
        d.set_console_color(BACK << 24 | 0x12_3456);
        assert!(color(BACK) == 0x12_3456);
        d.zoom_console(-3);
        assert!(self::size() == 23 && start::remembers());
        d.reset_console();
        assert!(text(d) == before && look() == CONSOLE_FIRST && color(BACK) == SCHEMES[0].1[BACK as usize]);
    });
}
