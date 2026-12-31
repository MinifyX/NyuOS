// SPDX-License-Identifier: GPL-2.0-or-later
//! Schrift. Es gibt die des Systems, auch unter den üblichen Namen von Windows, und die aus Dateien des Programms. Größen wie bei GDI+: die Höhe des Gevierts.
use crate::{brush::Brush, draw::Graphics, path::*, region::Region, *};
use alloc::{string::{String, ToString}, vec::Vec};
use base::text::{from_utf16, slice, utf16};
use nt::Word;
use crate::typeface::{Cut, Face};
use grafik::{Path as Shape, Rect, BOLD, CONSOLE, NORMAL};

#[derive(Clone)]
pub struct Family {
    name: String,
    /// Aus Dateien des Programms. Leer: eine des Systems
    cuts: Vec<Cut>,
}
#[derive(Clone)]
pub struct Font {
    family: Family,
    size: f32,
    unit: i32,
    /// 1 fett, 2 kursiv, 4 unterstrichen, 8 durchgestrichen
    style: i32,
}
/// Schriften, die ein Programm mitbringt, oder die des Systems
pub struct Collection(Vec<Family>);
/// Ausrichtung: 0 Anfang, 1 Mitte, 2 Ende
#[derive(Clone)]
pub struct Format {
    flags: u32,
    along: i32,
    across: i32,
    /// Zu langer Text: 0 läuft weiter, 1 und 2 enden, ab 3 mit Punkten
    trimming: i32,
    /// `&` vor einem Buchstaben: 0 steht so da, 1 unterstreicht ihn, 2 verschwindet
    hotkey: i32,
    digits: (u16, i32),
    tabs: (f32, Vec<f32>),
    ranges: Vec<[i32; 2]>,
}
impl Default for Format {
    fn default() -> Self {
        Format { flags: 0, along: 0, across: 0, trimming: 1, hotkey: 0, digits: (0, 0), tabs: (0.0, Vec::new()), ranges: Vec::new() }
    }
}
const RIGHT_TO_LEFT: u32 = 1;
const MEASURE_SPACES: u32 = 0x800;
const NO_WRAP: u32 = 0x1000;
/// Was GDI+ „typografisch“ nennt: ganze Zeilen, nichts wird abgeschnitten, kein Rand
const TYPOGRAPHIC: u32 = 0x6004;
const NO_CLIP: u32 = 0x4000;
impl Family {
    fn is_console(&self) -> bool {
        let name = self.name.to_lowercase();
        ["console", "consolas", "courier", "mono", "terminal", "lucida con"].iter().any(|part| name.contains(part))
    }
    fn own(name: &str) -> Family {
        Family { name: name.to_string(), cuts: Vec::new() }
    }
    /// Was fehlt, lässt sich aus einem einfacheren Schnitt machen: Fettes und Kursives aus Gewöhnlichem, aber nicht umgekehrt.
    fn cut(&self, style: i32) -> Option<&Cut> {
        self.cuts.iter().filter(|cut| cut.style & !style == 0).max_by_key(|cut| cut.style)
    }
    fn has(&self, style: i32) -> bool {
        self.cuts.is_empty() || self.cut(style).is_some()
    }
    fn face(&self, style: i32) -> Face {
        if let Some(cut) = self.cut(style).or(self.cuts.first()) {
            let missing = style & !cut.style;
            return Face::File { cut: cut.clone(), bold: missing & 1 != 0, slant: missing & 2 != 0 };
        }
        Face::Own(match (self.is_console(), style & 1) {
            (true, _) => &CONSOLE,
            (_, 1) => &BOLD,
            _ => &NORMAL,
        })
    }
}
unsafe fn family(name: &str, place: *mut u64) -> Status {
    if ready() { give(place, Family::own(name)) } else { NOT_STARTED }
}
/// Unsere Schriften und die Namen von Windows, für die sie einspringen, dieselben wie in `schriftnamen.py`
const KNOWN: [&str; 32] = ["UwU Sans", "UwU Console", "Arial", "Helvetica", "Segoe UI", "Tahoma", "Verdana", "Calibri", "Microsoft Sans Serif", "MS Sans Serif",
    "MS Shell Dlg", "MS Shell Dlg 2", "Consolas", "Courier New", "Courier", "Lucida Console", "Segoe Fluent Icons", "Segoe MDL2 Assets", "Yu Gothic UI",
    "Yu Gothic", "Meiryo UI", "Meiryo", "MS Gothic", "MS PGothic", "MS UI Gothic", "Microsoft YaHei UI", "Microsoft YaHei", "SimSun",
    "Microsoft JhengHei UI", "Microsoft JhengHei", "Malgun Gothic", "Segoe UI Emoji"];
/// Ohne Sammlung zählen die Schriften des Systems, sonst nur ihre eigenen. Einen anderen Namen lehnt GDI+ ab, das Programm nimmt dann eine andere.
#[bridge::export]
pub unsafe extern "system" fn GdipCreateFontFamilyFromName(name: *const u16, collection: u64, family: *mut u64) -> Status {
    const FAMILY_NOT_FOUND: Status = 14;
    if !ready() {
        return NOT_STARTED;
    }
    if name.is_null() || family.is_null() {
        return INVALID;
    }
    let name: String = from_utf16(slice(name)).collect();
    let is_same = |known: &str| known.to_lowercase() == name.to_lowercase();
    let found = match take::<Collection>(collection) {
        Some(collection) => collection.0.iter().find(|family| is_same(&family.name)).cloned(),
        None => KNOWN.iter().find(|known| is_same(known)).map(|known| Family::own(known)),
    };
    found.map_or(FAMILY_NOT_FOUND, |found| give(family, found))
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetGenericFontFamilySansSerif(place: *mut u64) -> Status {
    family("UwU Sans", place)
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetGenericFontFamilySerif(place: *mut u64) -> Status {
    family("UwU Sans", place)
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetGenericFontFamilyMonospace(place: *mut u64) -> Status {
    family("UwU Console", place)
}
#[bridge::export]
pub unsafe extern "system" fn GdipDeleteFontFamily(family: u64) -> Status {
    drop_of::<Family>(family)
}
#[bridge::export]
pub unsafe extern "system" fn GdipCloneFontFamily(family: u64, clone: *mut u64) -> Status {
    take::<Family>(family).map_or(INVALID, |family| give(clone, family.clone()))
}
/// Der Platz fasst 32 Zeichen.
#[bridge::export]
pub unsafe extern "system" fn GdipGetFamilyName(family: u64, name: *mut u16, _language: u16) -> Status {
    let Some(family) = take::<Family>(family).filter(|_| !name.is_null()) else { return INVALID };
    utf16(family.name.chars()).take(31).chain([0]).enumerate().for_each(|(i, unit)| name.add(i).write_unaligned(unit));
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GdipIsStyleAvailable(family: u64, style: i32, result: *mut i32) -> Status {
    take::<Family>(family).map_or(INVALID, |family| put(result, family.has(style & 3).into()))
}
const EM: i32 = 2048;
macro_rules! measures {
    ($($name:ident: |$face:ident| $value:expr;)*) => { $(
        #[bridge::export]
        pub unsafe extern "system" fn $name(family: u64, style: i32, result: *mut u16) -> Status {
            let Some($face) = take::<Family>(family).map(|family| family.face(style)) else { return INVALID };
            put(result, $value as u16)
        }
    )* };
}
measures! {
    GdipGetEmHeight: |face| face.units();
    GdipGetCellAscent: |face| face.ascent(face.units());
    GdipGetCellDescent: |face| face.descent(face.units());
    GdipGetLineSpacing: |face| face.line(face.units());
}

// ---- Sammlungen ----
/// Die des Systems wird nie weggeräumt, jeder bekommt eine eigene.
#[bridge::export]
pub unsafe extern "system" fn GdipNewInstalledFontCollection(collection: *mut u64) -> Status {
    let all = ["UwU Console", "UwU Sans"].map(Family::own);
    if ready() { give(collection, Collection(Vec::from(all))) } else { NOT_STARTED }
}
#[bridge::export]
pub unsafe extern "system" fn GdipNewPrivateFontCollection(collection: *mut u64) -> Status {
    if ready() { give(collection, Collection(Vec::new())) } else { NOT_STARTED }
}
#[bridge::export]
pub unsafe extern "system" fn GdipDeletePrivateFontCollection(collection: *mut u64) -> Status {
    if collection.is_null() {
        return INVALID;
    }
    drop_of::<Collection>(core::mem::take(&mut *collection))
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetFontCollectionFamilyCount(collection: u64, count: *mut i32) -> Status {
    take::<Collection>(collection).map_or(INVALID, |collection| put(count, collection.0.len() as i32))
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetFontCollectionFamilyList(collection: u64, room: i32, list: *mut Word, count: *mut i32) -> Status {
    let Some(collection) = take::<Collection>(collection).filter(|_| !list.is_null() && room >= 0) else { return INVALID };
    // Die Liste gehört weiter der Sammlung. Wer eine Familie behalten will, kopiert sie.
    let all = collection.0.iter().take(room as usize);
    put(count, all.enumerate().map(|(i, family)| list.add(i).write(family as *const Family as Word)).count() as i32)
}
/// Gezeichnet wird danach wirklich mit dieser Schrift, siehe `typeface`.
unsafe fn add(collection: u64, file: &[u8]) -> Status {
    const NOT_TRUE_TYPE: Status = 16;
    let cuts = Cut::all(file);
    let Some(collection) = take::<Collection>(collection).filter(|_| !cuts.is_empty()) else { return NOT_TRUE_TYPE };
    for (name, cut) in cuts {
        match collection.0.iter_mut().find(|family| family.name == name) {
            Some(family) => family.cuts.push(cut),
            None => collection.0.push(Family { name, cuts: Vec::from([cut]) }),
        }
    }
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GdipPrivateAddFontFile(collection: u64, name: *const u16) -> Status {
    const FILE_NOT_FOUND: Status = 10;
    if collection == 0 || name.is_null() {
        return INVALID;
    }
    codec::content(name).map_or(FILE_NOT_FOUND, |file| add(collection, &file))
}
#[bridge::export]
pub unsafe extern "system" fn GdipPrivateAddMemoryFont(collection: u64, file: *const u8, length: i32) -> Status {
    if collection == 0 || file.is_null() || length <= 0 {
        return INVALID;
    }
    // Ist es keine Schrift, meldet Windows hier trotzdem Erfolg, in der Sammlung steht dann nichts Neues.
    add(collection, core::slice::from_raw_parts(file, length as usize));
    OK
}

// ---- Schriften ----
#[bridge::export]
pub unsafe extern "system" fn GdipCreateFont(family: u64, size: f32, style: i32, unit: i32, font: *mut u64) -> Status {
    let Some(family) = take::<Family>(family) else { return INVALID };
    if !(size.is_finite() && size > 0.0) || unit == 1 || !(0..=6).contains(&unit) {
        return INVALID;
    }
    const STYLE_NOT_FOUND: Status = 15;
    if family.has(style & 3) { give(font, Font { family: family.clone(), size, unit, style }) } else { STYLE_NOT_FOUND }
}
#[bridge::export]
pub unsafe extern "system" fn GdipCloneFont(font: u64, clone: *mut u64) -> Status {
    take::<Font>(font).map_or(INVALID, |font| give(clone, font.clone()))
}
#[bridge::export]
pub unsafe extern "system" fn GdipDeleteFont(font: u64) -> Status {
    drop_of::<Font>(font)
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetFamily(font: u64, family: *mut u64) -> Status {
    take::<Font>(font).map_or(INVALID, |font| give(family, font.family.clone()))
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetFontSize(font: u64, size: *mut f32) -> Status {
    take::<Font>(font).map_or(INVALID, |font| put(size, font.size))
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetFontStyle(font: u64, style: *mut i32) -> Status {
    take::<Font>(font).map_or(INVALID, |font| put(style, font.style))
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetFontUnit(font: u64, unit: *mut i32) -> Status {
    take::<Font>(font).map_or(INVALID, |font| put(unit, font.unit))
}
impl Font {
    /// Höhe des Gevierts in Punkten bei dieser Auflösung
    fn pixels(&self, density: f64) -> f64 {
        f64::from(self.size) * if self.unit == 0 { 1.0 } else { draw::unit(self.unit).unwrap_or(1.0) * if self.unit == 2 { 1.0 } else { density / 96.0 } }
    }
    fn face(&self) -> Face {
        self.family.face(self.style)
    }
    fn height(&self, density: f64) -> f32 {
        (self.pixels(density) * f64::from(self.face().line(EM)) / f64::from(EM)) as f32
    }
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetFontHeightGivenDPI(font: u64, density: f32, height: *mut f32) -> Status {
    take::<Font>(font).map_or(INVALID, |font| put(height, font.height(density.into())))
}
/// In Einheiten der Seite, ohne Zeichenfläche in denen der Schrift
#[bridge::export]
pub unsafe extern "system" fn GdipGetFontHeight(font: u64, graphics: u64, height: *mut f32) -> Status {
    let Some(font) = take::<Font>(font) else { return INVALID };
    let scale = take::<Graphics>(graphics).map_or(1.0, |graphics| if font.unit == 0 { 1.0 } else { graphics.scale() });
    put(height, (f64::from(font.height(96.0)) / scale) as f32)
}
/// LOGFONT bis zum Namen, dahinter 32 Zeichen in einer der beiden Breiten
#[repr(C)]
#[derive(Clone, Copy)]
pub struct LogFont<T> {
    height: i32,
    width: i32,
    angle: [i32; 2],
    weight: i32,
    /// kursiv, unterstrichen, durchgestrichen
    looks: [u8; 3],
    set: u8,
    how: [u8; 4],
    name: [T; 32],
}
unsafe fn from_log<T: Copy>(about: *const LogFont<T>, font: *mut u64, wide: impl Fn(T) -> u16) -> Status {
    if !ready() {
        return NOT_STARTED;
    }
    let Some(about) = about.as_ref() else { return INVALID };
    let units = about.name.map(wide);
    let name: String = from_utf16(&units[..units.iter().position(|&unit| unit == 0).unwrap_or(32)]).collect();
    let family = Family::own(&name);
    let style = i32::from(about.weight >= 600) | i32::from(about.looks[0] != 0) << 1 | i32::from(about.looks[1] != 0) << 2 | i32::from(about.looks[2] != 0) << 3;
    let face = family.face(style);
    // Negativ zählt das Geviert, positiv die ganze Zeile, 0 heißt üblich.
    let size = match about.height {
        0 => 12.0,
        height if height < 0 => height.unsigned_abs() as f32,
        height => (height as f32 * EM as f32 / face.line(EM) as f32 + 0.5) as i32 as f32,
    };
    give(font, Font { family, size: size.max(1.0), unit: 0, style })
}
#[bridge::export]
pub unsafe extern "system" fn GdipCreateFontFromLogfontW(_dc: u64, about: *const LogFont<u16>, font: *mut u64) -> Status {
    from_log(about, font, |unit| unit)
}
#[bridge::export]
pub unsafe extern "system" fn GdipCreateFontFromLogfontA(_dc: u64, about: *const LogFont<u8>, font: *mut u64) -> Status {
    from_log(about, font, u16::from)
}
#[bridge::export]
pub unsafe extern "system" fn GdipCreateFontFromDC(dc: u64, font: *mut u64) -> Status {
    #[bridge::import]
    #[link(name = "gdi32", kind = "raw-dylib")]
    extern "system" {
        fn GetCurrentObject(dc: u64, kind: u32) -> u64;
        fn GetObjectW(object: u64, size: i32, target: *mut u8) -> i32;
    }
    const FONT: u32 = 6;
    let mut about: LogFont<u16> = core::mem::zeroed();
    if GetObjectW(GetCurrentObject(dc, FONT), size_of::<LogFont<u16>>() as i32, (&raw mut about).cast()) == 0 {
        return INVALID;
    }
    from_log(&about, font, |unit| unit)
}
unsafe fn to_log<T: Copy>(font: u64, graphics: u64, target: *mut LogFont<T>, unit: impl Fn(u16) -> T) -> Status {
    let (Some(font), Some(graphics), false) = (take::<Font>(font), take::<Graphics>(graphics), target.is_null()) else { return INVALID };
    let scale = if font.unit == 0 { graphics.growth() } else { graphics.state.world.growth() };
    let mut name = [unit(0); 32];
    name.iter_mut().take(31).zip(utf16(font.family.name.chars())).for_each(|(place, letter)| *place = unit(letter));
    let has = |bit: i32| u8::from(font.style & bit != 0);
    target.write_unaligned(LogFont { height: -((font.pixels(96.0) * scale + 0.5) as i32), width: 0, angle: [0; 2], weight: if has(1) != 0 { 700 } else { 400 },
        looks: [has(2), has(4), has(8)], set: 0, how: [0; 4], name });
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetLogFontW(font: u64, graphics: u64, target: *mut LogFont<u16>) -> Status {
    to_log(font, graphics, target, |unit| unit)
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetLogFontA(font: u64, graphics: u64, target: *mut LogFont<u8>) -> Status {
    to_log(font, graphics, target, |unit| if unit < 256 { unit as u8 } else { b'?' })
}

// ---- Format ----
#[bridge::export]
pub unsafe extern "system" fn GdipCreateStringFormat(flags: u32, _language: u16, format: *mut u64) -> Status {
    if ready() { give(format, Format { flags, ..Format::default() }) } else { NOT_STARTED }
}
/// Das übliche Format gehört GDI+ selbst, hier bekommt jeder ein eigenes.
#[bridge::export]
pub unsafe extern "system" fn GdipStringFormatGetGenericDefault(format: *mut u64) -> Status {
    if ready() { give(format, Format::default()) } else { NOT_STARTED }
}
#[bridge::export]
pub unsafe extern "system" fn GdipStringFormatGetGenericTypographic(format: *mut u64) -> Status {
    if ready() { give(format, Format { flags: TYPOGRAPHIC, trimming: 0, ..Format::default() }) } else { NOT_STARTED }
}
#[bridge::export]
pub unsafe extern "system" fn GdipCloneStringFormat(format: u64, clone: *mut u64) -> Status {
    take::<Format>(format).map_or(INVALID, |format| give(clone, format.clone()))
}
#[bridge::export]
pub unsafe extern "system" fn GdipDeleteStringFormat(format: u64) -> Status {
    drop_of::<Format>(format)
}
macro_rules! settings {
    ($($field:ident $kind:ty: $most:expr => $set:ident $get:ident;)*) => { $(
        #[bridge::export]
        pub unsafe extern "system" fn $set(format: u64, value: $kind) -> Status {
            let Some(format) = take::<Format>(format).filter(|_| (0..=$most).contains(&value)) else { return INVALID };
            format.$field = value;
            OK
        }
        #[bridge::export]
        pub unsafe extern "system" fn $get(format: u64, value: *mut $kind) -> Status {
            take::<Format>(format).map_or(INVALID, |format| put(value, format.$field))
        }
    )* };
}
settings! {
    flags u32: u32::MAX => GdipSetStringFormatFlags GdipGetStringFormatFlags;
    along i32: 2 => GdipSetStringFormatAlign GdipGetStringFormatAlign;
    across i32: 2 => GdipSetStringFormatLineAlign GdipGetStringFormatLineAlign;
    trimming i32: 5 => GdipSetStringFormatTrimming GdipGetStringFormatTrimming;
    hotkey i32: 2 => GdipSetStringFormatHotkeyPrefix GdipGetStringFormatHotkeyPrefix;
}
#[bridge::export]
pub unsafe extern "system" fn GdipSetStringFormatDigitSubstitution(format: u64, language: u16, how: i32) -> Status {
    take::<Format>(format).map_or(INVALID, |format| (format.digits = (language, how), OK).1)
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetStringFormatDigitSubstitution(format: u64, language: *mut u16, how: *mut i32) -> Status {
    let Some(format) = take::<Format>(format) else { return INVALID };
    put(language, format.digits.0);
    put(how, format.digits.1);
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GdipSetStringFormatTabStops(format: u64, first: f32, count: i32, stops: *const f32) -> Status {
    let Some(format) = take::<Format>(format).filter(|_| first.is_finite() && count >= 0 && (count == 0 || !stops.is_null())) else { return INVALID };
    format.tabs = (first, (0..count as usize).map(|i| stops.add(i).read_unaligned()).collect());
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetStringFormatTabStopCount(format: u64, count: *mut i32) -> Status {
    take::<Format>(format).map_or(INVALID, |format| put(count, format.tabs.1.len() as i32))
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetStringFormatTabStops(format: u64, count: i32, first: *mut f32, stops: *mut f32) -> Status {
    let Some(format) = take::<Format>(format).filter(|format| !first.is_null() && count >= 0 && count as usize <= format.tabs.1.len() && (count == 0 || !stops.is_null())) else { return INVALID };
    first.write(format.tabs.0);
    if count > 0 {
        stops.copy_from_nonoverlapping(format.tabs.1.as_ptr(), count as usize);
    }
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GdipSetStringFormatMeasurableCharacterRanges(format: u64, count: i32, ranges: *const [i32; 2]) -> Status {
    let Some(format) = take::<Format>(format).filter(|_| (0..=32).contains(&count) && (count == 0 || !ranges.is_null())) else { return INVALID };
    format.ranges = (0..count as usize).map(|i| ranges.add(i).read_unaligned()).collect();
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetStringFormatMeasurableCharacterRangeCount(format: u64, count: *mut i32) -> Status {
    take::<Format>(format).map_or(INVALID, |format| put(count, format.ranges.len() as i32))
}

// ---- Text setzen ----
/// Ein Zeichen, seine Stelle im Text des Programms, wo es anfängt und wie breit es ist
struct Letter {
    c: char,
    from: usize,
    x: i32,
    width: i32,
    underlined: bool,
}
struct Row {
    letters: Vec<Letter>,
    y: i32,
}
impl Row {
    fn left(&self) -> i32 {
        self.letters.iter().map(|letter| letter.x).min().unwrap_or(0)
    }
    /// Breite bis zum letzten Zeichen, Leerzeichen am Ende zählen nur auf Wunsch.
    fn width(&self, spaces: bool) -> i32 {
        let used = if spaces { self.letters.len() } else { self.letters.iter().rposition(|letter| letter.c != ' ').map_or(0, |at| at + 1) };
        self.letters[..used].iter().map(|letter| letter.width).sum()
    }
}
/// Gesetzter Text. Gerechnet wird in ganzen Punkten ab der Ecke des Kastens, `scale` davon sind eine Einheit des Programms.
struct Layout {
    rows: Vec<Row>,
    face: Face,
    size: i32,
    scale: f64,
    corner: [f64; 2],
    room: [i32; 2],
    /// So viele Zeichen des Programms passten hinein.
    fitted: usize,
}
fn letters(units: &[u16], hotkey: i32) -> Vec<Letter> {
    let (mut all, mut from, mut underlined) = (Vec::new(), 0, false);
    for c in from_utf16(units) {
        let start = from;
        from += c.len_utf16();
        if c == '&' && hotkey != 0 && !underlined {
            underlined = true;
            continue;
        }
        if c != '\r' {
            all.push(Letter { c, from: start, x: 0, width: 0, underlined: underlined && hotkey == 1 && c != '&' });
        }
        underlined = false;
    }
    all
}
/// Teilt an Leerzeichen. Ein zu langes Wort bekommt eine Zeile für sich.
fn lines(letters: Vec<Letter>, most: i32) -> Vec<Vec<Letter>> {
    let (mut all, mut line, mut used) = (Vec::new(), Vec::<Letter>::new(), 0);
    // Hinter welchem Leerzeichen zuletzt ein Wort anfing
    let mut last = 0;
    for letter in letters {
        if letter.c == '\n' {
            all.push(core::mem::take(&mut line));
            (used, last) = (0, 0);
            continue;
        }
        used += letter.width;
        let is_space = letter.c == ' ';
        line.push(letter);
        if used > most && !is_space && last > 0 {
            let rest = line.split_off(last);
            used = rest.iter().map(|letter| letter.width).sum();
            all.push(core::mem::replace(&mut line, rest));
            last = 0;
        }
        if is_space {
            last = line.len();
        }
    }
    all.push(line);
    all
}
unsafe fn layout(graphics: &Graphics, units: &[u16], font: &Font, area: [f32; 4], format: &Format) -> Layout {
    let scale = graphics.growth();
    let grown = if font.unit == 0 { scale } else { graphics.state.world.growth() };
    let size = ((font.pixels(96.0) * grown + 0.5) as i32).clamp(1, 2000);
    let whole = |value: f32| (f64::from(value) * scale).clamp(-1e6, 1e6) as i32;
    let (width, height, face) = (whole(area[2]), whole(area[3]), font.face());
    let wraps = width > 0 && format.flags & NO_WRAP == 0;
    let mut all = letters(units, format.hotkey);
    all.iter_mut().filter(|letter| letter.c != '\n').for_each(|letter| letter.width = if letter.c == '\t' { 4 * size } else { face.advance(letter.c, size) });
    let mut rows = lines(all, if wraps { width } else { i32::MAX });
    let line = face.line(size);
    let ends = format.trimming >= 3;
    // Was nicht mehr ganz hineinpasst, fällt mit Punkten am Ende weg.
    let fits = if height > 0 && (ends || format.flags & 0x2000 != 0) { (height / line).max(1) as usize } else { usize::MAX };
    let is_short = rows.len() > fits;
    rows.truncate(fits);
    let count = rows.len();
    if ends && width > 0 {
        for (i, row) in rows.iter_mut().enumerate() {
            let used: i32 = row.iter().map(|letter| letter.width).sum();
            if used <= width && !(is_short && i + 1 == count) {
                continue;
            }
            let dots = face.advance('…', size);
            let mut left = used;
            while left + dots > width && !row.is_empty() {
                left -= row.pop().map_or(0, |letter| letter.width);
            }
            let from = row.last().map_or(0, |letter| letter.from + 1);
            row.push(Letter { c: '…', from, x: 0, width: dots, underlined: false });
        }
    }
    let fitted = if is_short { rows.last().and_then(|row| row.last()).map_or(0, |letter| letter.from + 1) } else { units.len() };
    let aligned = |room: i32, used: i32, how: i32| (room - used) * how / 2;
    let along = if format.flags & RIGHT_TO_LEFT != 0 { 2 - format.along } else { format.along };
    // Unter dem Text lässt GDI+ ein Stück frei, je nach Schrift ein Zehntel bis ein Achtel ihrer Größe.
    let mut y = aligned(height.max(0), line * rows.len() as i32 + size / 10, format.across);
    let rows = rows.into_iter().map(|letters| {
        let mut row = Row { letters, y };
        let mut x = aligned(width.max(0), row.width(false), along);
        for letter in &mut row.letters {
            letter.x = x;
            x += letter.width;
        }
        y += line;
        row
    });
    Layout { rows: rows.collect(), face, size, scale, corner: [area[0].into(), area[1].into()], room: [width, height], fitted }
}
impl Layout {
    /// Von Punkten ab der Ecke des Kastens zu den Zahlen des Programms
    fn out(&self, x: f64, y: f64) -> Point {
        at(self.corner[0] + x / self.scale, self.corner[1] + y / self.scale)
    }
    /// Rechteck um ein Stück einer Zeile
    fn area(&self, row: &Row, from: i32, width: i32) -> [f64; 4] {
        let corner = self.out(from.into(), row.y.into());
        [corner.x, corner.y, f64::from(width) / self.scale, f64::from(self.face.line(self.size)) / self.scale]
    }
    fn shape(&self, letter: &Letter, row: &Row, slant: bool) -> Shape {
        let (dx, dy) = (letter.x * 256, (row.y + self.face.ascent(self.size)) * 256);
        self.face.outline(letter.c, self.size, slant).mapped(|(x, y)| (x + dx, y + dy))
    }
    /// Striche unter und durch den Text: links, oben, Breite und Höhe in Punkten
    fn strokes(&self, style: i32) -> Vec<[i32; 4]> {
        let (thick, base) = ((self.size / 14).max(1), self.face.ascent(self.size));
        let mut all = Vec::new();
        for row in &self.rows {
            let (left, width) = (row.left(), row.width(false));
            if style & 4 != 0 {
                all.push([left, row.y + base + thick, width, thick]);
            }
            if style & 8 != 0 {
                all.push([left, row.y + base - self.size * 3 / 10, width, thick]);
            }
            all.extend(row.letters.iter().filter(|letter| letter.underlined).map(|letter| [letter.x, row.y + base + thick, letter.width, thick]));
        }
        all
    }
}
struct Request<'a> {
    graphics: &'a mut Graphics,
    font: &'a Font,
    area: [f32; 4],
    format: Format,
    units: &'a [u16],
}
/// Prüft, was alle Funktionen für Text gemeinsam haben.
unsafe fn request<'a>(graphics: u64, text: *const u16, length: i32, font: u64, area: *const [f32; 4], format: u64) -> Option<Request<'a>> {
    let (graphics, font) = (take::<Graphics>(graphics)?, take::<Font>(font)?);
    if text.is_null() || area.is_null() || length < -1 {
        return None;
    }
    let area = Some(area.read_unaligned()).filter(|area| area.iter().all(|value| value.is_finite()))?;
    let units = if length < 0 { slice(text) } else { core::slice::from_raw_parts(text, length as usize) };
    let format = take::<Format>(format).cloned().unwrap_or_default();
    Some(Request { graphics, font, area, format, units })
}
/// `area`: links, oben, Breite, Höhe. Ohne Breite oder Höhe gibt es dort keine Grenze.
#[bridge::export]
pub unsafe extern "system" fn GdipDrawString(graphics: u64, text: *const u16, length: i32, font: u64, area: *const [f32; 4], format: u64, brush: u64) -> Status {
    let (Some(Request { graphics, font, area, format, units }), Some(brush)) = (request(graphics, text, length, font, area, format), take::<Brush>(brush)) else { return INVALID };
    let set = layout(graphics, units, font, area, &format);
    let (whole, bounds) = (graphics.whole(), graphics.bounds());
    let [a, b, c, d, ..] = whole.0;
    let is_upright = b == 0.0 && c == 0.0 && a > 0.0 && a == d;
    let start = whole.apply(set.out(0.0, 0.0));
    // Gerader Text beginnt auf ganzen Punkten, sonst wären seine Kanten unscharf.
    let (left, top) = (start.x.clamp(-1e6, 1e6) as i32, start.y.clamp(-1e6, 1e6) as i32);
    let mut clip = bounds;
    if is_upright && format.flags & NO_CLIP == 0 {
        // Was über den Kasten hinausgeht, fehlt.
        let [width, height] = set.room;
        clip = Rect::new(if width > 0 { left } else { bounds.left }, if height > 0 { top } else { bounds.top },
            if width > 0 { left + width } else { bounds.right }, if height > 0 { top + height } else { bounds.bottom }).meet(&bounds);
    }
    if clip.is_empty() {
        return OK;
    }
    let place = |(x, y): (i32, i32)| {
        if is_upright {
            return (x.saturating_add(left * 256), y.saturating_add(top * 256));
        }
        let point = whole.apply(set.out(f64::from(x) / 256.0, f64::from(y) / 256.0));
        ((point.x.clamp(-1e6, 1e6) * 256.0) as i32, (point.y.clamp(-1e6, 1e6) * 256.0) as i32)
    };
    for row in &set.rows {
        for letter in &row.letters {
            let status = graphics.fill_mask(&set.shape(letter, row, font.style & 2 != 0).mapped(place).fill(&clip), brush);
            if status != OK {
                return status;
            }
        }
    }
    for [x, y, width, height] in set.strokes(font.style) {
        let corner = |x: i32, y: i32| {
            let (x, y) = place((x * 256, y * 256));
            at(f64::from(x) / 256.0, f64::from(y) / 256.0)
        };
        let shape = Path::lines(&[corner(x, y), corner(x + width, y), corner(x + width, y + height), corner(x, y + height)], true);
        graphics.fill_mask(&shape.filled().mask(&clip, false, !is_upright), brush);
    }
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GdipMeasureString(graphics: u64, text: *const u16, length: i32, font: u64, area: *const [f32; 4], format: u64, bounds: *mut [f32; 4], fitted: *mut i32,
    rows: *mut i32) -> Status {
    let Some(Request { graphics, font, area, format, units }) = request(graphics, text, length, font, area, format).filter(|_| !bounds.is_null()) else { return INVALID };
    let set = layout(graphics, units, font, area, &format);
    let spaces = format.flags & MEASURE_SPACES != 0;
    let is_empty = units.is_empty();
    let left = set.rows.iter().map(Row::left).min().unwrap_or(0);
    let width = set.rows.iter().map(|row| row.width(spaces)).max().unwrap_or(0);
    let height = if is_empty { 0 } else { set.face.line(set.size) * set.rows.len() as i32 };
    let corner = set.out(left.into(), set.rows.first().map_or(0, |row| row.y).into());
    let mut size = [f64::from(width) / set.scale, f64::from(height) / set.scale];
    // Größer als der Kasten wird die Antwort nie, einen Rand lassen wir nicht.
    for (size, most) in size.iter_mut().zip([area[2], area[3]]) {
        if most > 0.0 {
            *size = size.min(most.into());
        }
    }
    bounds.write_unaligned([corner.x as f32, corner.y as f32, size[0] as f32, size[1] as f32]);
    put(fitted, set.fitted as i32);
    put(rows, if is_empty { 0 } else { set.rows.len() as i32 });
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GdipMeasureCharacterRanges(graphics: u64, text: *const u16, length: i32, font: u64, area: *const [f32; 4], format: u64, count: i32, regions: *const Word) -> Status {
    let Some(Request { graphics, font, area, format, units }) = request(graphics, text, length, font, area, format) else { return INVALID };
    if regions.is_null() || count < format.ranges.len() as i32 {
        return INVALID;
    }
    let set = layout(graphics, units, font, area, &format);
    for (i, &[first, length]) in format.ranges.iter().enumerate() {
        let inside = |letter: &&Letter| (i64::from(first)..i64::from(first) + i64::from(length)).contains(&(letter.from as i64));
        let mut all = Region::Nothing;
        for row in &set.rows {
            let mut wanted = row.letters.iter().filter(inside);
            let Some(start) = wanted.next() else { continue };
            let end = wanted.next_back().unwrap_or(start);
            let [x, y, width, height] = set.area(row, start.x, end.x + end.width - start.x);
            all.join(Region::Shape(Path::rectangle(at(x, y), at(width, height))), 2);
        }
        let Some(region) = take::<Region>(regions.add(i).read() as u64) else { return INVALID };
        *region = all;
    }
    OK
}
/// Fügt den Umriss von Text an. `size` zählt in den Zahlen des Umrisses. Die Bögen kommen als kurze Geraden.
#[bridge::export]
pub unsafe extern "system" fn GdipAddPathString(path: u64, text: *const u16, length: i32, family: u64, style: i32, size: f32, area: *const [f32; 4], format: u64) -> Status {
    let (Some(path), Some(family), true) = (take::<Path>(path), take::<Family>(family), size.is_finite() && size > 0.0) else { return INVALID };
    let mut graphics = Graphics::blank();
    let font = Font { family: family.clone(), size, unit: 0, style };
    // Fein genug, damit auch kleine Schrift ihre Form behält
    let fine = (256.0 / size).max(1.0);
    graphics.state.page = fine;
    let Some(Request { units, area, format, .. }) = request(&mut graphics as *mut Graphics as u64, text, length, &font as *const Font as u64, area, format) else { return INVALID };
    let set = layout(&graphics, units, &font, area, &format);
    for row in &set.rows {
        for letter in &row.letters {
            for outline in set.shape(letter, row, style & 2 != 0).figures() {
                let points: Vec<Point> = outline.iter().map(|&(x, y)| set.out(f64::from(x) / 256.0, f64::from(y) / 256.0)).collect();
                path.figures.extend(Path::lines(&points, true).figures);
            }
        }
    }
    for [x, y, width, height] in set.strokes(style) {
        let (corner, end) = (set.out(x.into(), y.into()), set.out((x + width).into(), (y + height).into()));
        path.figures.extend(Path::rectangle(corner, end - corner).figures);
    }
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GdipAddPathStringI(path: u64, text: *const u16, length: i32, family: u64, style: i32, size: f32, area: *const [i32; 4], format: u64) -> Status {
    let Some(area) = area.as_ref().map(|area| area.map(|value| value as f32)) else { return INVALID };
    GdipAddPathString(path, text, length, family, style, size, &area, format)
}
/// Zeichen an festen Stellen, je eine Stelle für die Grundlinie. Merkmal 1: Es sind Zeichen und keine Nummern der Schrift.
#[bridge::export]
pub unsafe extern "system" fn GdipDrawDriverString(graphics: u64, text: *const u16, length: i32, font: u64, brush: u64, places: *const [f32; 2], flags: i32, matrix: u64) -> Status {
    let (Some(_), Some(own), false) = (take::<Graphics>(graphics), take::<Font>(font), text.is_null() || places.is_null()) else { return INVALID };
    if flags & 1 == 0 || matrix != 0 {
        return NOT_IMPLEMENTED;
    }
    let count = if length < 0 { slice(text).len() } else { length as usize };
    let mut format = Format { flags: TYPOGRAPHIC | NO_WRAP, ..Format::default() };
    let up = f64::from(own.face().ascent(EM)) / f64::from(EM) * own.pixels(96.0);
    for i in 0..count {
        let [x, y] = places.add(i).read_unaligned();
        let status = GdipDrawString(graphics, text.add(i), 1, font, &[x, (f64::from(y) - up) as f32, 0.0, 0.0], &mut format as *mut Format as u64, brush);
        if status != OK {
            return status;
        }
    }
    OK
}
refused! { GdipMeasureDriverString(8) }
