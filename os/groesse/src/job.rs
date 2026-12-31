// SPDX-License-Identifier: GPL-2.0-or-later
//! Ein ganzer Auftrag: aus einer gelesenen Datei und den Einstellungen die neue Datei machen und ihr einen Namen geben
use crate::{file::{self, Extras, Format, Source}, plan::{plan, Plan, Wish}, scale::{Method, Work}, LARGEST};
use alloc::{format, string::String, vec::Vec};
use grafik::Rect;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Settings {
    pub wish: Wish,
    pub method: Method,
    /// `None`: wie das Original
    pub format: Option<Format>,
    pub quality: i32,
    /// Aufnahmedaten wie Kamera, Zeit und Ort behalten
    pub exif: bool,
}
pub struct Made {
    pub data: Vec<u8>,
    pub size: (i32, i32),
    pub format: Format,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fault {
    /// Keine brauchbaren Maße
    Wish,
    TooLarge,
    Write,
}
/// `each` rechnet alle Zeilen, am besten mit mehreren Prozessoren. Kommt weniger zurück, wurde abgebrochen.
pub fn make(source: &Source, settings: &Settings, each: &dyn Fn(&Work) -> Vec<u32>) -> Result<Made, Fault> {
    let plan = plan(source.size, source.dpi(), settings.wish).ok_or(if matches!(settings.wish, Wish::Times(_)) { Fault::TooLarge } else { Fault::Wish })?;
    let work = Work::new(&source.pixels, source.size, plan, settings.method).ok_or(Fault::Wish)?;
    let pixels = each(&work);
    let format = file::target(source, settings.format);
    let exif = source.exif.as_deref().filter(|_| settings.exif).and_then(|exif| file::fresh_exif(exif, plan.size));
    let extras = Extras { density: source.density, profile: source.profile.as_deref(), exif: exif.as_deref() };
    let data = file::write(&pixels, plan.size, format, settings.quality, extras).ok_or(Fault::Write)?;
    Ok(Made { data, size: plan.size, format })
}
/// Vergrößert nur `part` des alten Bilds, zum Ansehen. Am Rand sieht es genauso aus wie im ganzen Bild.
pub fn sample(source: &Source, part: &Rect, times: i32, method: Method) -> Option<Vec<u32>> {
    const RIM: i32 = 5;
    let whole = Rect::sized(0, 0, source.size.0, source.size.1);
    let part = part.meet(&whole);
    let cut = part.grown(RIM).meet(&whole);
    if part.is_empty() || !(1..=8).contains(&times) || cut.width().max(cut.height()) > LARGEST / times {
        return None;
    }
    let all = Work::new(&source.pixels, source.size, Plan { cut, size: (cut.width() * times, cut.height() * times) }, method)?;
    let top = (part.top - cut.top) * times;
    let (left, wide) = (((part.left - cut.left) * times) as usize, (part.width() * times) as usize);
    let band = all.band(top, top + part.height() * times);
    Some(band.chunks_exact((cut.width() * times) as usize).flat_map(|row| &row[left..left + wide]).copied().collect())
}
/// „Foto 1920x1280.jpg“, und wenn es das schon gibt, „Foto 1920x1280 (2).jpg“
pub fn copy_name(name: &str, size: (i32, i32), format: Format, taken: &dyn Fn(&str) -> bool) -> String {
    let stem = name.rsplit_once('.').map_or(name, |parts| if parts.0.is_empty() { name } else { parts.0 });
    let base = format!("{stem} {}x{}", size.0, size.1);
    let ending = ending(name, format);
    (1..10_000).map(|at| if at == 1 { format!("{base}.{ending}") } else { format!("{base} ({at}).{ending}") }).find(|name| !taken(name)).unwrap_or(base)
}
/// Passt die alte Endung noch, bleibt sie, auch großgeschrieben.
pub fn ending(name: &str, format: Format) -> String {
    let fits: &[&str] = match format {
        Format::Jpeg => &["jpg", "jpeg", "jpe", "jfif"],
        Format::Png => &["png"],
        Format::Bmp => &["bmp", "dib"],
        Format::Webp => &["webp"],
        Format::Tiff => &["tif", "tiff"],
        Format::Gif => &["gif"],
    };
    let old = name.rsplit_once('.').map_or("", |parts| parts.1);
    if fits.iter().any(|one| one.eq_ignore_ascii_case(old)) { old.into() } else { format.ending().into() }
}
