// SPDX-License-Identifier: GPL-2.0-or-later
//! Was sich beim Malen eines Bilds an seinen Farben ändert. Das übliche Beispiel ist ein ausgegrautes Symbol.
use crate::{brush::premultiplied, image::plain, *};
use alloc::vec::Vec;

/// Fünf Zeilen für Rot, Grün, Blau, Durchsicht und einen festen Teil
type Colors = [[f32; 5]; 5];
#[derive(Clone, Default)]
struct Change {
    matrix: Option<Colors>,
    /// Farben in diesem Bereich werden durchsichtig.
    key: Option<[u32; 2]>,
    gamma: Option<f32>,
    threshold: Option<f32>,
    swaps: Vec<[u32; 2]>,
    off: bool,
}
#[derive(Clone, Default)]
pub struct Attributes {
    /// Für alles, dann für Bilder. Die übrigen Arten betreffen Metadateien.
    changes: [Change; 5],
    set: [bool; 5],
    pub wrap: i32,
    outside: u32,
}
#[link(name = "msvcrt", kind = "raw-dylib")]
extern "C" {
    fn pow(base: f64, power: f64) -> f64;
}
impl Attributes {
    /// Rechnet Farben mit eingerechneter Durchsicht um.
    pub fn painter(&self) -> impl FnMut(u32) -> u32 {
        const BITMAP: usize = 1;
        let change = self.changes[if self.set[BITMAP] { BITMAP } else { 0 }].clone();
        // Gleiche Farben liegen meist nebeneinander.
        let mut last = (0u32, change.apply(0));
        move |color| {
            if last.0 != color {
                last = (color, change.apply(color));
            }
            last.1
        }
    }
    fn change(&mut self, kind: i32) -> Option<&mut Change> {
        let kind = usize::try_from(kind).ok().filter(|&kind| kind < 5)?;
        self.set[kind] = true;
        Some(&mut self.changes[kind])
    }
}
impl Change {
    fn apply(&self, color: u32) -> u32 {
        if self.off {
            return color;
        }
        let mut color = plain(color);
        if let Some(swap) = self.swaps.iter().find(|swap| swap[0] == color) {
            color = swap[1];
        }
        if let Some([low, high]) = self.key {
            if [16, 8, 0].iter().all(|shift| (low >> shift & 255..=high >> shift & 255).contains(&(color >> shift & 255))) {
                return 0;
            }
        }
        if let Some(matrix) = &self.matrix {
            let old = [16, 8, 0, 24].map(|shift| (color >> shift & 255) as f32 / 255.0);
            let new = |to: usize| {
                let sum: f32 = (0..4).map(|from| old[from] * matrix[from][to]).sum::<f32>() + matrix[4][to];
                (sum.clamp(0.0, 1.0) * 255.0 + 0.5) as u32
            };
            color = new(3) << 24 | new(0) << 16 | new(1) << 8 | new(2);
        }
        if let Some(gamma) = self.gamma {
            color = each(color, |value| unsafe { pow(value, gamma.into()) });
        }
        if let Some(threshold) = self.threshold {
            color = each(color, |value| if value > threshold.into() { 1.0 } else { 0.0 });
        }
        premultiplied(color)
    }
}
fn each(color: u32, work: impl Fn(f64) -> f64) -> u32 {
    let part = |shift: u32| (work(f64::from(color >> shift & 255) / 255.0).clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    color & 0xff00_0000 | part(16) << 16 | part(8) << 8 | part(0)
}

#[bridge::export]
pub unsafe extern "system" fn GdipCreateImageAttributes(attributes: *mut u64) -> Status {
    if ready() { give(attributes, Attributes::default()) } else { NOT_STARTED }
}
#[bridge::export]
pub unsafe extern "system" fn GdipCloneImageAttributes(attributes: u64, clone: *mut u64) -> Status {
    take::<Attributes>(attributes).map_or(INVALID, |attributes| give(clone, attributes.clone()))
}
#[bridge::export]
pub unsafe extern "system" fn GdipDisposeImageAttributes(attributes: u64) -> Status {
    drop_of::<Attributes>(attributes)
}
unsafe fn change<'a>(attributes: u64, kind: i32) -> Option<&'a mut Change> {
    take::<Attributes>(attributes)?.change(kind)
}
#[bridge::export]
pub unsafe extern "system" fn GdipSetImageAttributesToIdentity(attributes: u64, kind: i32) -> Status {
    change(attributes, kind).map_or(INVALID, |change| (*change = Change::default(), OK).1)
}
#[bridge::export]
pub unsafe extern "system" fn GdipResetImageAttributes(attributes: u64, kind: i32) -> Status {
    let Some(attributes) = take::<Attributes>(attributes).filter(|_| (0..5).contains(&kind)) else { return INVALID };
    attributes.changes[kind as usize] = Change::default();
    attributes.set[kind as usize] = false;
    OK
}
/// Eigene Zahlen für Grautöne gelten bei uns nicht.
#[bridge::export]
pub unsafe extern "system" fn GdipSetImageAttributesColorMatrix(attributes: u64, kind: i32, on: i32, matrix: *const [[f32; 5]; 5], _gray: *const [[f32; 5]; 5], _flags: i32) -> Status {
    let Some(change) = change(attributes, kind).filter(|_| on == 0 || !matrix.is_null()) else { return INVALID };
    change.matrix = (on != 0).then(|| matrix.read_unaligned());
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GdipSetImageAttributesThreshold(attributes: u64, kind: i32, on: i32, threshold: f32) -> Status {
    change(attributes, kind).map_or(INVALID, |change| (change.threshold = (on != 0).then_some(threshold), OK).1)
}
#[bridge::export]
pub unsafe extern "system" fn GdipSetImageAttributesGamma(attributes: u64, kind: i32, on: i32, gamma: f32) -> Status {
    let Some(change) = change(attributes, kind).filter(|_| on == 0 || gamma > 0.0) else { return INVALID };
    change.gamma = (on != 0).then_some(gamma);
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GdipSetImageAttributesNoOp(attributes: u64, kind: i32, on: i32) -> Status {
    change(attributes, kind).map_or(INVALID, |change| (change.off = on != 0, OK).1)
}
#[bridge::export]
pub unsafe extern "system" fn GdipSetImageAttributesColorKeys(attributes: u64, kind: i32, on: i32, low: u32, high: u32) -> Status {
    change(attributes, kind).map_or(INVALID, |change| (change.key = (on != 0).then_some([low, high]), OK).1)
}
#[bridge::export]
pub unsafe extern "system" fn GdipSetImageAttributesRemapTable(attributes: u64, kind: i32, on: i32, count: u32, swaps: *const [u32; 2]) -> Status {
    let Some(change) = change(attributes, kind).filter(|_| on == 0 || count > 0 && !swaps.is_null()) else { return INVALID };
    change.swaps = if on != 0 { (0..count as usize).map(|i| swaps.add(i).read_unaligned()).collect() } else { Vec::new() };
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GdipSetImageAttributesWrapMode(attributes: u64, wrap: i32, outside: u32, _clamp: i32) -> Status {
    let Some(attributes) = take::<Attributes>(attributes).filter(|_| (0..=4).contains(&wrap)) else { return INVALID };
    (attributes.wrap, attributes.outside) = (wrap, outside);
    OK
}
/// Farbtabelle: Merkmale, Anzahl, Farben
#[bridge::export]
pub unsafe extern "system" fn GdipGetImageAttributesAdjustedPalette(attributes: u64, palette: *mut u32, _kind: i32) -> Status {
    let Some(attributes) = take::<Attributes>(attributes).filter(|_| !palette.is_null()) else { return INVALID };
    let mut work = attributes.painter();
    for i in 0..palette.add(1).read().min(256) as usize {
        let place = palette.add(2 + i);
        place.write(plain(work(premultiplied(place.read()))));
    }
    OK
}
// Farbauszüge für den Druck
refused! { GdipSetImageAttributesOutputChannel(4) GdipSetImageAttributesOutputChannelColorProfile(4) GdipSetImageAttributesCachedBackground(2) }
