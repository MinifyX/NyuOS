// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeichnen für Windows-Programme, ganz im Programm selbst. Verhalten nach der
//! öffentlichen Doku von Microsoft, Formen und Schrift haben aber weiche Kanten.
//!
//! Auch der Inhalt der Fenster ist hier ein Bild. Die `user32` holt es sich über die
//! Funktionen auf `Nyu…` und schickt es an den Kernel.
#![no_std]
#![allow(non_snake_case, clippy::missing_safety_doc, clippy::too_many_arguments)]
extern crate alloc;

mod bitmap;
mod curves;
mod dc;
mod dib;
mod kernel_mode;
mod meta;
mod object;
mod palette;
mod player;
mod print;
mod region;
mod remains;
mod space;
mod text;
mod truetype;

use alloc::{vec, vec::Vec};
use bitmap::Bitmap;
use client::{Guard, Mutex};
use dc::Dc;
use core::sync::atomic::{AtomicI32, Ordering::Relaxed};
use grafik::{Rect, Scale, TextCache};
use text::Font;

/// Farben sind bei GDI 0x00BBGGRR, in Bildern 0x00RRGGBB.
fn swap(color: u32) -> u32 {
    (color & 0xff) << 16 | color & 0xff00 | color >> 16 & 0xff
}
/// Dasselbe, aber das oberste Byte bleibt: Damit nennt eine Farbe auch ihre Nummer in einer Farbtafel. Was gemeint ist, steht erst
/// beim Zeichnen fest (`Gdi::color`).
fn turned(color: u32) -> u32 {
    swap(color) | color & 0xff00_0000
}

#[derive(Clone)]
struct Pen {
    /// Wie bei `ExtCreatePen`: unten das Muster (5 = unsichtbar), 0x10000 = Breite wird mitgestreckt
    style: u32,
    width: i32,
    color: u32,
    brush: Brush,
    /// Eigenes Muster
    user: Vec<u32>,
    /// Aus `ExtCreatePen`: was `GetObject` über den Pinsel nennt, Art, Farbe und Schraffur oder Bild
    extended: Option<(u32, u32, u64)>,
}
impl Pen {
    fn new(style: u32, width: i32, color: u32) -> Self {
        Pen { style, width, color, brush: Brush::Solid(color), user: Vec::new(), extended: None }
    }
}
#[derive(Clone)]
enum Brush {
    Solid(u32),
    Empty,
    Pattern(Pattern),
}
/// Muster aus einem Bild oder eine Schraffur
#[derive(Clone)]
struct Pattern {
    pixels: Vec<u32>,
    size: (i32, i32),
    ink: Ink,
    /// Was `GetObject` nennt: Art, Farbe, dann Schraffur oder Bild
    log: (u32, u32, u64),
}
#[derive(Clone, Copy, PartialEq)]
enum Ink {
    /// Jeder Punkt hat seine eigene Farbe.
    Own,
    /// Bild mit zwei Farben: schwarz wird die Textfarbe, weiß die Hintergrundfarbe.
    Text,
    /// Schraffur in dieser Farbe, dazwischen die Hintergrundfarbe
    Hatch(u32),
    /// Jeder Punkt ist eine Nummer aus der Farbtafel der Zeichenfläche.
    Number,
}
/// Hier bleibt die Zeichenfläche, wie sie ist.
const GAP: u32 = 1 << 24;
impl Brush {
    /// Die Stelle zählt in echten Punkten.
    fn at(&self, scale: Scale, x: i32, y: i32) -> Option<u32> {
        match self {
            Brush::Solid(color) => Some(*color),
            Brush::Empty => None,
            Brush::Pattern(Pattern { pixels, size: (width, height), .. }) =>
                Some(pixels[(scale.from(y).rem_euclid(*height) * width + scale.from(x).rem_euclid(*width)) as usize]).filter(|&color| color != GAP),
        }
    }
}
impl Pattern {
    /// Mit den Farben der Zeichenfläche und so verschoben, dass es bei `start` beginnt
    fn placed(&self, text: u32, back: u32, start: (i32, i32)) -> Self {
        let (width, height) = self.size;
        let color = |pixel: u32| match self.ink {
            Ink::Own | Ink::Number => pixel,
            Ink::Text if pixel == 0 => text,
            Ink::Hatch(line) if pixel == 0 => line,
            _ => back,
        };
        let pixels = (0..height).flat_map(|y| (0..width).map(move |x| (x, y)))
            .map(|(x, y)| color(self.pixels[((y - start.1).rem_euclid(height) * width + (x - start.0).rem_euclid(width)) as usize])).collect();
        Pattern { pixels, ..self.clone() }
    }
}

enum Object {
    Dc(Dc),
    Bitmap(Bitmap),
    Brush(Brush),
    Pen(Pen),
    Font(Font),
    Region(Vec<Rect>),
    Palette(Vec<u32>),
    /// EMF, alle Sätze hintereinander
    Picture(Vec<u8>),
    /// WMF
    OldPicture(Vec<u8>),
}

#[derive(Default)]
struct Slot {
    generation: u16,
    object: Option<Object>,
}
struct Gdi {
    slots: Vec<Slot>,
    cache: TextCache,
}
static GDI: Mutex<Gdi> = Mutex::new(Gdi { slots: Vec::new(), cache: TextCache::new() });

const FIRST: usize = 0x20;
/// Nummern der vorbereiteten Objekte wie bei Windows
const DC_BRUSH: usize = 18;
const DC_PEN: usize = 19;
const STOCK: usize = 20;
const LIMIT: usize = 10_000;

/// Alles gesperrt. Am Ende steht in den Bildern der Programme, was gezeichnet wurde.
struct Held(Guard<'static, Gdi>);
impl core::ops::Deref for Held {
    type Target = Gdi;
    fn deref(&self) -> &Gdi {
        &self.0
    }
}
impl core::ops::DerefMut for Held {
    fn deref_mut(&mut self) -> &mut Gdi {
        &mut self.0
    }
}
impl Drop for Held {
    fn drop(&mut self) {
        if bitmap::OPEN.swap(false, Relaxed) {
            for slot in &mut self.0.slots {
                if let Some(Object::Bitmap(bitmap)) = &mut slot.object {
                    bitmap.settle();
                }
            }
        }
    }
}
fn gdi() -> Held {
    let mut gdi = GDI.lock();
    if gdi.slots.is_empty() {
        fernschrift::start();
        let brush = |gray: u32| Object::Brush(Brush::Solid(gray * 0x1_0101));
        let pen = |style, color| Object::Pen(Pen::new(style, 0, color));
        let font = |console| Object::Font(Font { console, ..Font::DEFAULT });
        let stock = vec![
            brush(255), brush(0xc0), brush(0x80), brush(0x40), brush(0), Object::Brush(Brush::Empty),
            pen(0, 0xff_ffff), pen(0, 0), Object::Pen(Pen::new(5, 1, 0)), brush(0), font(true), font(true), font(false), font(false),
            font(false), Object::Palette(palette::system()), font(true), font(false), brush(255), pen(0, 0),
            // Das 1 x 1 große Bild, das in jedem neuen Speicher-DC steckt
            Object::Bitmap(Bitmap::plain(1, 1, 1).expect("Speicher voll")),
        ];
        gdi.slots.extend(stock.into_iter().map(|object| Slot { generation: 1, object: Some(object) }));
    }
    Held(gdi)
}
fn stock(index: usize) -> u64 {
    1 << 16 | (index + FIRST) as u64
}

impl Gdi {
    fn slot(&self, handle: u64) -> Option<usize> {
        let index = (handle as usize & 0xffff).checked_sub(FIRST)?;
        (self.slots.get(index)?.generation == (handle >> 16) as u16).then_some(index)
    }
    fn get(&self, handle: u64) -> Option<&Object> {
        self.slots[self.slot(handle)?].object.as_ref()
    }
    fn get_mut(&mut self, handle: u64) -> Option<&mut Object> {
        let index = self.slot(handle)?;
        self.slots[index].object.as_mut()
    }
    /// Liefert 0, wenn es schon zu viele gibt.
    fn add(&mut self, object: Object) -> u64 {
        let free = self.slots.iter().position(|slot| slot.object.is_none()).unwrap_or(self.slots.len());
        if free >= LIMIT {
            return 0;
        }
        if free == self.slots.len() {
            self.slots.push(Slot::default());
        }
        let slot = &mut self.slots[free];
        // Ein altes Handle darf nie das neue Objekt treffen.
        slot.generation = slot.generation.wrapping_add(1).max(1);
        slot.object = Some(object);
        u64::from(slot.generation) << 16 | (free + FIRST) as u64
    }
    fn remove(&mut self, handle: u64) -> bool {
        let Some(index) = self.slot(handle) else { return false };
        if index <= STOCK {
            return true; // Vorbereitetes löscht man folgenlos.
        }
        self.slots[index].object.take().is_some()
    }
    fn dc(&mut self, handle: u64) -> Option<&mut Dc> {
        match self.get_mut(handle)? {
            Object::Dc(dc) => Some(dc),
            _ => None,
        }
    }
    fn bitmap(&mut self, handle: u64) -> Option<&mut Bitmap> {
        match self.get_mut(handle)? {
            Object::Bitmap(bitmap) => Some(bitmap),
            _ => None,
        }
    }
    fn brush(&self, handle: u64) -> Brush {
        match self.get(handle) {
            Some(Object::Brush(brush)) => brush.clone(),
            _ => Brush::Empty,
        }
    }
    fn font(&self, handle: u64) -> Font {
        match self.get(handle) {
            Some(Object::Font(font)) => *font,
            _ => Font::DEFAULT,
        }
    }
}

static SCALE: AtomicI32 = AtomicI32::new(0);
/// So fein wie das letzte Fenster des Programms, ohne Fenster wie der Hauptbildschirm
fn screen_scale() -> Scale {
    if SCALE.load(Relaxed) == 0 {
        SCALE.store(Scale::new(dc::screen()[7] as i32).percent(), Relaxed);
    }
    Scale::new(SCALE.load(Relaxed))
}
/// Größe für das Bild eines Fensters und ab jetzt für alles, was dazu passen soll. 0 = wie bisher
fn window_scale(percent: i32) -> Scale {
    if percent != 0 {
        SCALE.store(Scale::new(percent).percent(), Relaxed);
    }
    screen_scale()
}
/// Größe in Prozent, in der ein DC zeichnet. 0 = die des letzten Fensters
#[bridge::export]
pub extern "system" fn NyuPercent(dc: u64) -> i32 {
    gdi().dc(dc).map_or_else(screen_scale, |dc| dc.scale).percent()
}

/// Bild für den Inhalt eines Fensters, so fein wie der Bildschirm, auf dem es liegt
#[bridge::export]
pub extern "system" fn NyuCreateWindowBitmap(width: i32, height: i32, percent: i32) -> u64 {
    Bitmap::scaled(width, height, window_scale(percent)).map_or(0, |bitmap| gdi().add(Object::Bitmap(bitmap)))
}
/// Ändert die Größe und behält den Inhalt, außer der Bildschirm ist jetzt anders fein.
#[bridge::export]
pub extern "system" fn NyuResizeWindowBitmap(handle: u64, width: i32, height: i32, percent: i32) -> i32 {
    let mut gdi = gdi();
    let (Some(bitmap), Some(mut new)) = (gdi.bitmap(handle), Bitmap::scaled(width, height, window_scale(percent))) else { return 0 };
    for y in 0..if new.scale == bitmap.scale { new.height.min(bitmap.height) } else { 0 } {
        let width = new.width.min(bitmap.width) as usize;
        new.line(y)[..width].copy_from_slice(&bitmap.line(y)[..width]);
    }
    *bitmap = new;
    1
}
/// Ruft die `user32` beim Laden. 0, wenn sich das Programm alles mit Fenstern verboten hat, dann lädt sie nicht.
#[bridge::export]
pub unsafe extern "system" fn GdiDllInitialize(_module: u64, reason: u32) -> i32 {
    (reason != 1 || client::ntdll::NyuQueryPlace(core::ptr::null_mut(), 0) != nt::Status::INVALID_SYSTEM_SERVICE).into()
}
/// DC für einen Teil eines Fensterbilds: Ursprung, dann sichtbare Rechtecke, die sich nicht
/// überlappen, alles in den Punkten der Programme.
#[bridge::export]
pub unsafe extern "system" fn NyuCreateWindowDC(bitmap: u64, x: i32, y: i32, visible: *const Rect, count: usize)
    -> u64 {
    let visible = if count == 0 { Vec::new() } else { core::slice::from_raw_parts(visible, count).to_vec() };
    let mut gdi = gdi();
    let scale = gdi.bitmap(bitmap).map_or(Scale::ONE, |bitmap| bitmap.scale);
    gdi.add(Object::Dc(Dc { scale, ..Dc::new(bitmap, (x, y), Some(visible)) }))
}
/// Für einen DC, den das Programm behält, während sich das Fenster ändert
#[bridge::export]
pub unsafe extern "system" fn NyuMoveWindowDC(dc: u64, x: i32, y: i32, visible: *const Rect, count: usize) {
    let visible = if count == 0 { Vec::new() } else { core::slice::from_raw_parts(visible, count).to_vec() };
    let mut gdi = gdi();
    let Some(bitmap) = gdi.dc(dc).map(|dc| dc.bitmap) else { return };
    let scale = gdi.bitmap(bitmap).map_or(Scale::ONE, |bitmap| bitmap.scale);
    if let Some(dc) = gdi.dc(dc) {
        (dc.origin, dc.visible, dc.scale) = ((x, y), Some(visible), scale);
    }
}
/// Was seit dem letzten Mal verändert wurde, in echten Punkten. Liefert 0, wenn nichts.
#[bridge::export]
pub unsafe extern "system" fn NyuTakeChanged(dc: u64, bitmap: *mut u64, area: *mut Rect) -> i32 {
    let mut gdi = gdi();
    let Some(dc) = gdi.dc(dc) else { return 0 };
    let changed = core::mem::take(&mut dc.changed);
    bitmap.write(dc.bitmap);
    area.write(changed);
    i32::from(!changed.is_empty())
}
/// Alle echten Punkte eines Bilds, `size` ist seine Größe darin.
#[bridge::export]
pub unsafe extern "system" fn NyuBitmapBits(handle: u64, size: *mut [i32; 2]) -> *const u32 {
    let mut gdi = gdi();
    let Some(bitmap) = gdi.bitmap(handle) else { return core::ptr::null() };
    size.write([bitmap.width, bitmap.height]);
    bitmap.all()
}
/// Kopiert ein Bild in der Größe, die `GetObject` nennt, samt Durchsichtigkeit.
#[bridge::export]
pub unsafe extern "system" fn NyuCopyBitmap(handle: u64, pixels: *mut u32, width: i32, height: i32) -> i32 {
    let mut gdi = gdi();
    let Some(bitmap) = gdi.bitmap(handle).filter(|bitmap| bitmap.logical == (width, height)) else { return 0 };
    for (at, pixel) in (0..height).flat_map(|y| bitmap.read(y).collect::<Vec<_>>()).enumerate() {
        pixels.add(at).write(pixel);
    }
    1
}
