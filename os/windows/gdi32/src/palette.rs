// SPDX-License-Identifier: GPL-2.0-or-later
//! Farbtabellen für Bildschirme mit 256 Farben. Unsere haben immer alle Farben, deshalb merkt
//! sich eine Farbtabelle nur ihre Einträge und ändert am Bild nichts.
use crate::{dib::Format, *};

/// Die 20 Farben des Systems, wie Programme sie nennen
pub fn system() -> Vec<u32> {
    let all = dib::table(8);
    all[..10].iter().chain(&all[246..]).copied().map(swap).collect()
}
impl Gdi {
    /// Farbe eines Programms auf dieser Zeichenfläche. Statt der Farbe selbst kann es auch eine Nummer nennen: aus der Farbtafel des
    /// Bilds (0x10ff....) oder der des DC (oberstes Byte ungerade).
    pub fn color(&mut self, dc: u64, color: u32) -> u32 {
        let number = color as usize & 0xffff;
        if color >> 24 == 0 {
            return swap(color);
        }
        if color >> 16 == 0x10ff {
            return self.table(dc).and_then(|table| table.get(number).or(table.first()).copied()).unwrap_or(0);
        }
        if color >> 24 & 1 == 0 {
            return swap(color);
        }
        let entries = self.entries(dc);
        entries.get(number).or(entries.first()).map_or(0, |&color| swap(color))
    }
    /// Text- und Hintergrundfarbe
    pub fn inks(&mut self, dc: u64) -> [u32; 2] {
        let Some(state) = self.dc(dc).map(|dc| &dc.state) else { return [0, 0xff_ffff] };
        [state.text_color, state.back_color].map(|color| self.color(dc, color))
    }
    /// Farbtafel des DC, ohne ihn die des Systems
    pub fn entries(&mut self, dc: u64) -> &[u32] {
        let palette = self.dc(dc).map_or(stock(15), |dc| dc.palette);
        match self.get(palette) {
            Some(Object::Palette(entries)) => entries,
            _ => &[],
        }
    }
    /// Farbtafel des Bilds in diesem DC
    fn table(&mut self, dc: u64) -> Option<&[u32]> {
        let bitmap = self.dc(dc).filter(|dc| dc.paper.is_none())?.bitmap;
        match &self.bitmap(bitmap)?.dib.as_ref()?.format {
            Format::Table(_, table) => Some(table),
            _ => None,
        }
    }
    /// Nur bei einem Bild mit zwei Farben: die ähnlichere davon
    pub fn nearer(&mut self, dc: u64, color: u32) -> u32 {
        if self.table(dc).is_some_and(|table| table.len() == 2) { self.near(dc, color) } else { color }
    }
    /// Was von einer Farbe übrig bleibt, wenn das Bild nur eine Farbtafel hat
    pub fn near(&mut self, dc: u64, color: u32) -> u32 {
        self.table(dc).map_or(color, |table| table[usize::from(dib::nearest(table, color))])
    }
}

/// LOGPALETTE: Fassung, Anzahl, dann je Farbe vier Bytes
#[bridge::export]
pub unsafe extern "system" fn CreatePalette(palette: *const u16) -> u64 {
    let count = usize::from(palette.add(1).read());
    let entries = (0..count).map(|i| palette.add(2).cast::<u32>().add(i).read_unaligned()).collect();
    gdi().add(Object::Palette(entries))
}
#[bridge::export]
pub extern "system" fn SelectPalette(dc: u64, palette: u64, _background: i32) -> u64 {
    let mut gdi = gdi();
    if !matches!(gdi.get(palette), Some(Object::Palette(_))) {
        return 0;
    }
    let Some(old) = gdi.dc(dc).map(|dc| core::mem::replace(&mut dc.palette, palette)) else { return curves::missing() as u64 };
    gdi.note_object(dc, palette);
    old
}
#[bridge::export]
pub extern "system" fn RealizePalette(dc: u64) -> u32 {
    meta::note(dc, 52, &[]);
    0 // so viele Farben mussten angepasst werden
}
#[bridge::export]
pub extern "system" fn UnrealizeObject(object: u64) -> i32 {
    (object != 0).into()
}
#[bridge::export]
pub extern "system" fn UpdateColors(_dc: u64) -> i32 {
    1
}
/// Neue Einträge sind schwarz.
#[bridge::export]
pub extern "system" fn ResizePalette(palette: u64, count: u32) -> i32 {
    match gdi().get_mut(palette) {
        Some(Object::Palette(entries)) if (1..=1024).contains(&count) => {
            entries.resize(count as usize, 0);
            1
        }
        _ => 0,
    }
}
#[bridge::export]
pub unsafe extern "system" fn SetPaletteEntries(palette: u64, start: u32, count: u32, colors: *const u32) -> u32 {
    let mut gdi = gdi();
    let Some(Object::Palette(entries)) = gdi.get_mut(palette).filter(|_| palette != stock(15)) else { return 0 };
    let places = entries.iter_mut().skip(start as usize).take(count as usize);
    places.enumerate().map(|(i, place)| *place = colors.add(i).read_unaligned()).count() as u32
}
#[bridge::export]
pub unsafe extern "system" fn GetPaletteEntries(palette: u64, start: u32, count: u32, colors: *mut u32) -> u32 {
    let gdi = gdi();
    let Some(Object::Palette(entries)) = gdi.get(palette) else { return 0 };
    if colors.is_null() {
        return entries.len() as u32;
    }
    let found = entries.iter().skip(start as usize).take(count as usize);
    found.enumerate().map(|(i, &color)| colors.add(i).write_unaligned(color)).count() as u32
}
#[bridge::export]
pub extern "system" fn GetNearestColor(dc: u64, color: u32) -> u32 {
    let mut gdi = gdi();
    if gdi.dc(dc).is_none() {
        return u32::MAX;
    }
    let color = gdi.color(dc, color);
    swap(gdi.near(dc, color))
}
#[bridge::export]
pub unsafe extern "system" fn GetNearestPaletteIndex(palette: u64, color: u32) -> u32 {
    let gdi = gdi();
    let Some(Object::Palette(entries)) = gdi.get(palette) else { return u32::MAX };
    if color >> 24 & 1 != 0 && color >> 16 != 0x10ff {
        let number = color & 0xffff;
        return if (number as usize) < entries.len() { number } else { 0 };
    }
    let far = |entry: u32| (0..3).map(|i| {
        let part = |color: u32| (color >> (8 * i) & 255) as i32;
        (part(entry) - part(color)).pow(2)
    }).sum::<i32>();
    (0..entries.len()).min_by_key(|&i| far(entries[i])).unwrap_or(0) as u32
}
