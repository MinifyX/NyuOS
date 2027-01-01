// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeichnen in Bilder im Speicher, gemeinsam für Kernel und `gdi32`. Rechnet nur mit
//! ganzen Zahlen, denn der Kernel benutzt keine Gleitkomma-Register.
#![cfg_attr(not(test), no_std)]
extern crate alloc;

pub mod arrange;
pub mod badge;
mod bar;
mod canvas;
pub mod care;
mod chevron;
pub mod clocks;
pub mod depth;
pub mod far;
mod font;
mod glass;
pub mod icon;
pub mod inches;
pub mod layer;
mod line;
mod logo;
pub mod motion;
pub mod pane;
pub mod parcel;
pub mod passage;
mod pointer;
mod progress;
mod scale;
pub mod scene;
pub mod shade;
pub mod jpeg;
pub mod plate;
pub mod png;
mod shape;
pub mod shift;
pub mod show;
pub mod sign;
pub mod slide;
pub mod swing;
pub mod tabs;
pub mod theme;
mod tick;
mod tint;
pub mod trail;
mod wallpaper;
pub mod wand;

pub use bar::spans;
pub use canvas::{Canvas, Pixels, Surface};
pub use chevron::{chevron, CHEVRON, CHEVRON_FINE};
pub use tick::{tick, written, TICK, TICK_LONG};
pub use font::{Font, Glyph, Image, TextCache, BOLD, CONSOLE, NORMAL};
pub use glass::{is_light, GlassRing, Soft, Veil};
pub use line::stroke;
pub use logo::{around, loading, logo, moving_logo, LogoPose, LOGO_TIME, TURN};
pub use pointer::{halo, pointer_area, pointer_area_sized, rainbow, spot, Pointers, SPOT_EDGE};
pub use progress::{progress, PASS};
pub use scale::Scale;
pub use shade::{is_dark, middle, set_shade, tone};
pub use shape::{Mask, Path};
pub use tint::{accent, glowing, on_page, liveliest, on_accent, readable, tinted, washed};
pub use wallpaper::{cover, evening, wallpaper, Ring, RINGS};

/// Farbe als 0xRRGGBB
pub type Color = u32;

/// Aufbau wie POINT bei Windows
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}
impl From<(i32, i32)> for Point {
    fn from((x, y): (i32, i32)) -> Self {
        Point { x, y }
    }
}
impl From<Point> for (i32, i32) {
    fn from(point: Point) -> Self {
        (point.x, point.y)
    }
}

/// Rechteck, rechts und unten nicht mehr dabei. Aufbau wie RECT bei Windows.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}
impl Rect {
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Rect { left, top, right, bottom }
    }
    pub const fn sized(left: i32, top: i32, width: i32, height: i32) -> Self {
        Rect { left, top, right: left.saturating_add(width), bottom: top.saturating_add(height) }
    }
    pub const fn width(&self) -> i32 {
        self.right.saturating_sub(self.left)
    }
    pub const fn height(&self) -> i32 {
        self.bottom.saturating_sub(self.top)
    }
    pub const fn is_empty(&self) -> bool {
        self.left >= self.right || self.top >= self.bottom
    }
    pub fn contains(&self, x: i32, y: i32) -> bool {
        (self.left..self.right).contains(&x) && (self.top..self.bottom).contains(&y)
    }
    /// Gemeinsamer Teil, womöglich leer
    pub fn meet(&self, other: &Rect) -> Rect {
        Rect::new(self.left.max(other.left), self.top.max(other.top), self.right.min(other.right),
            self.bottom.min(other.bottom))
    }
    /// Kleinstes Rechteck um beide
    pub fn join(&self, other: &Rect) -> Rect {
        if self.is_empty() {
            return *other;
        }
        if other.is_empty() {
            return *self;
        }
        Rect::new(self.left.min(other.left), self.top.min(other.top), self.right.max(other.right),
            self.bottom.max(other.bottom))
    }
    pub fn moved(&self, x: i32, y: i32) -> Rect {
        Rect::new(self.left.saturating_add(x), self.top.saturating_add(y), self.right.saturating_add(x),
            self.bottom.saturating_add(y))
    }
    /// Auf jeder Seite so viel größer
    pub fn grown(&self, by: i32) -> Rect {
        Rect::new(self.left.saturating_sub(by), self.top.saturating_sub(by), self.right.saturating_add(by),
            self.bottom.saturating_add(by))
    }
    /// Liegt `at` in der Fläche, die Linien von `from` zu allen vier Ecken aufspannen? So zeigt sich, ob die Maus dorthin will.
    pub fn is_toward(&self, from: (i32, i32), at: (i32, i32)) -> bool {
        let corners = [(self.left, self.top), (self.right, self.top), (self.right, self.bottom), (self.left, self.bottom)];
        let side = |a: (i32, i32), b: (i32, i32)| {
            let d = |to: i32, from: i32| i64::from(to) - i64::from(from);
            d(b.0, a.0) * d(at.1, a.1) - d(b.1, a.1) * d(at.0, a.0)
        };
        self.contains(at.0, at.1) || (0..4).any(|i| {
            let (a, b) = (corners[i], corners[(i + 1) % 4]);
            // Liegen alle drei auf einer Linie, gibt es keine Fläche.
            let flat = i64::from(b.0 - a.0) * i64::from(from.1 - a.1) == i64::from(b.1 - a.1) * i64::from(from.0 - a.0);
            let sides = [side(from, a), side(a, b), side(b, from)];
            !flat && (sides.iter().all(|&side| side >= 0) || sides.iter().all(|&side| side <= 0))
        })
    }
}

/// Mischt zwei Farben. `amount` 0 = nur `under`, 255 = nur `over`.
pub fn mix(under: Color, over: Color, amount: u32) -> Color {
    match amount {
        0 => return under,
        255.. => return over & 0xff_ffff,
        _ => {}
    }
    // Je Farbe (a * (255 - amount) + b * amount + 127) / 255. Rot und Blau passen nebeneinander in eine Zahl, und
    // (x + 1 + x / 256) / 256 ist bis 65534 genau x / 255.
    const PAIR: u32 = 0xff_00ff;
    const ONES: u32 = 0x1_0001;
    let blend = |under: u32, over: u32| {
        let sum = (under & PAIR) * (255 - amount) + (over & PAIR) * amount + 127 * ONES;
        (sum + ONES + (sum >> 8 & PAIR)) >> 8 & PAIR
    };
    blend(under, over) | blend(under >> 8, over >> 8 & 0xff) << 8 & 0xff00
}
