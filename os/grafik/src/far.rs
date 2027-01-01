// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeichen, die für unsere Programme zu groß sind: Chinesisch, Koreanisch und bunte Emojis. Sie stehen in zwei Dateien auf der Platte. Wer
//! zeichnet, meldet mit `supply`, woher sie kommen. Bis dahin und wenn eine Datei fehlt, steht dort ein Kasten wie für jedes fehlende Zeichen.
//!
//! Wie breit sie sind, steht hier fest. So ändert sich nichts an einem Text, während sie noch geladen werden.
use crate::{font::Image, icon, png, Path};
use alloc::{collections::BTreeMap, sync::Arc, vec::Vec};
use core::{ptr::null_mut, sync::atomic::{AtomicPtr, AtomicU32, Ordering::{Acquire, Relaxed, Release}}};
use truetype::{pieces::Pieces, Pen};

pub const FILES: [&str; 2] = ["NotoSansCJK.ttf", "Noto3D.ttf"];

#[derive(Clone)]
pub enum Far {
    /// Ein Geviert ist 1000 mal 256 breit, y zeigt nach unten.
    Outline(Arc<Path>),
    Image(Arc<Image>),
    /// Kommt gleich, dann ändert sich `turn`.
    Later,
    Missing,
}
pub type Supply = fn(char) -> Far;

static SUPPLY: AtomicPtr<Supply> = AtomicPtr::new(null_mut());
static TURN: AtomicU32 = AtomicU32::new(0);

pub fn supply(from: &'static Supply) {
    SUPPLY.store(core::ptr::from_ref(from).cast_mut(), Release);
}
/// Es sind neue Zeichen da, was vorher leer blieb, wird neu gezeichnet.
pub fn arrived() {
    TURN.fetch_add(1, Relaxed);
}
pub(crate) fn turn() -> u32 {
    TURN.load(Relaxed)
}
pub(crate) fn get(c: char) -> Far {
    // Was hier steht, kam als `&'static` herein.
    match unsafe { SUPPLY.load(Acquire).as_ref() } {
        Some(supply) if width(c).is_some() => supply(c),
        _ => Far::Missing,
    }
}

/// Emojis, die schon vor 2010 einen Platz unter den übrigen Zeichen hatten
fn is_old_emoji(c: char) -> bool {
    matches!(c, '↩' | '↪' | '⌚' | '⌛' | '⌨' | '⏏' | '⏩'..='⏳' | '⏸'..='⏺' | 'Ⓜ' | '◻'..='◾' | '☀'..='☄' | '☎' | '☑' | '☔' | '☕' | '☘' | '☝' | '☠' | '☢' | '☣' | '☦' | '☪'
        | '☮' | '☯' | '☸'..='☺' | '♀' | '♂' | '♈'..='♓' | '♟' | '♨' | '♻' | '♾' | '♿' | '⚒'..='⚗' | '⚙' | '⚛' | '⚜' | '⚠' | '⚡' | '⚧' | '⚪' | '⚫' | '⚰' | '⚱' | '⚽' | '⚾' | '⛄' | '⛅'
        | '⛈' | '⛎' | '⛏' | '⛑' | '⛓' | '⛔' | '⛩' | '⛪' | '⛰'..='⛵' | '⛷'..='⛺' | '⛽' | '✂' | '✅' | '✈'..='✍' | '✏' | '✒' | '✔' | '✝' | '✡' | '✨' | '✳' | '✴' | '❄' | '❇'
        | '❌' | '❎' | '❓'..='❕' | '❗' | '❣' | '❤' | '➗' | '➰' | '➿' | '⬅'..='⬇' | '⬛' | '⬜' | '⭐' | '⭕' | '㊗' | '㊙')
}
fn is_emoji(c: char) -> bool {
    matches!(c, '\u{1f000}'..='\u{1faff}') || is_old_emoji(c)
}
/// Braucht zwei Felder, wo alle Zeichen gleich breit sind: in der Konsole und im Editor. Programme auf der anderen Seite zählen genauso.
pub fn is_wide(c: char) -> bool {
    // Gefragt wird für jeden Buchstaben, die meisten sind hier schon fertig.
    c >= '\u{1100}' && matches!(c, '\u{1100}'..='\u{115f}' | '\u{2e80}'..='\u{303e}' | '\u{3041}'..='\u{a4cf}' | '\u{ac00}'..='\u{d7a3}' | '\u{f900}'..='\u{faff}' | '\u{fe30}'..='\u{fe6f}'
        | '\u{ff00}'..='\u{ff60}' | '\u{ffe0}'..='\u{ffe6}' | '\u{1f191}'..='\u{1f19a}' | '\u{1f200}'..='\u{1f265}' | '\u{1f300}'..='\u{1f64f}' | '\u{1f680}'..='\u{1f6ff}'
        | '\u{1f7e0}'..='\u{1f7eb}' | '\u{1f900}'..='\u{1f9ff}' | '\u{1fa70}'..='\u{1faff}' | '\u{20000}'..='\u{3fffd}'
        | '⌚' | '⌛' | '⏩'..='⏬' | '⏰' | '⏳' | '◽' | '◾' | '☔' | '☕' | '♈'..='♓' | '♿' | '⚓' | '⚡' | '⚪' | '⚫' | '⚽' | '⚾' | '⛄' | '⛅' | '⛎' | '⛔' | '⛪' | '⛲' | '⛳' | '⛵'
        | '⛺' | '⛽' | '✅' | '✊' | '✋' | '✨' | '❌' | '❎' | '❓'..='❕' | '❗' | '➕'..='➗' | '➰' | '➿' | '⬛' | '⬜' | '⭐' | '⭕')
}
/// Breite in Tausendsteln der Schriftgröße. `None`: Solche Zeichen gibt es hier nicht.
pub fn width(c: char) -> Option<i32> {
    match c {
        _ if is_emoji(c) => Some(1245),
        // Koreanisch
        '\u{1100}'..='\u{11ff}' | '\u{3130}'..='\u{318f}' | '\u{a960}'..='\u{a97f}' | '\u{ac00}'..='\u{d7ff}' => Some(920),
        '\u{2e80}'..='\u{2fdf}' | '\u{3100}'..='\u{312f}' | '\u{3190}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{fe10}'..='\u{fe1f}' | '\u{fe30}'..='\u{fe6f}'
            | '\u{20000}'..='\u{3ffff}' => Some(1000),
        _ => None,
    }
}

/// Bilder in doppelter Größe einer üblichen Schrift, kleiner gerechnet sehen sie überall gut aus.
const PAINTED: i32 = 48;
/// So viele Zeichen bleiben im Speicher.
const MOST: usize = 4096;

/// Liest aus der Datei mit dieser Nummer, siehe `FILES`.
pub type Read<'a> = &'a mut dyn FnMut(usize, u64, usize) -> Option<Vec<u8>>;

/// Die beiden Dateien. `None` innen: nicht da oder nicht lesbar
#[derive(Default)]
pub struct Library {
    files: [Option<Option<Pieces>>; 2],
}
/// Was schon gelesen ist
pub struct Known(BTreeMap<char, Far>);
impl Known {
    pub const fn new() -> Self {
        Known(BTreeMap::new())
    }
    pub fn get(&self, c: char) -> Option<Far> {
        self.0.get(&c).cloned()
    }
    pub fn put(&mut self, c: char, found: Far) {
        if self.0.len() >= MOST {
            self.0.clear();
        }
        self.0.insert(c, found);
    }
}
impl Library {
    pub const fn new() -> Self {
        Library { files: [None, None] }
    }
    pub fn load(&mut self, c: char, read: Read) -> Far {
        let image = if is_emoji(c) { self.image(c, read) } else { None };
        image.or_else(|| self.outline(c, read)).unwrap_or(Far::Missing)
    }
    fn file(&mut self, number: usize, read: Read) -> Option<&Pieces> {
        self.files[number].get_or_insert_with(|| Pieces::open(&mut |start, length| read(number, start, length))).as_ref()
    }
    fn outline(&mut self, c: char, read: Read) -> Option<Far> {
        let file = self.file(0, read)?;
        let mut shape = Shape { path: Path::default(), units: file.units() as f32 };
        let number = Some(file.glyph(c.into())).filter(|&number| number != 0)?;
        file.outline(number, &mut |start, length| read(0, start, length), &mut shape).then(|| Far::Outline(Arc::new(shape.path)))
    }
    fn image(&mut self, c: char, read: Read) -> Option<Far> {
        let file = self.file(1, read)?;
        let number = Some(file.glyph(c.into())).filter(|&number| number != 0)?;
        let painted = file.image(number, PAINTED, &mut |start, length| read(1, start, length))?;
        let picture = png::read_up_to(&painted.png, 256)?;
        let top = -(painted.bottom.clamp(-256, 256) + picture.height);
        Some(Far::Image(Arc::new(Image { size: painted.size, left: painted.left.clamp(-256, 256), top, width: picture.width, height: picture.height, pixels: picture.pixels })))
    }
}

impl Image {
    /// Für eine andere Schriftgröße
    pub(crate) fn at(&self, size: i32) -> Image {
        let to = |value: i32| (value * size + self.size / 2).div_euclid(self.size);
        let (left, top) = (to(self.left), to(self.top));
        let (width, height) = ((to(self.left + self.width) - left).max(1), (to(self.top + self.height) - top).max(1));
        Image { size, left, top, width, height, pixels: icon::fitted((self.width, self.height), &self.pixels, (width, height)) }
    }
}

struct Shape {
    path: Path,
    units: f32,
}
impl Shape {
    fn point(&self, (x, y): (f32, f32)) -> (i32, i32) {
        let to = |value: f32| (value * 256_000.0 / self.units) as i32;
        // Weiter ragt kein Zeichen hinaus, mehr wäre eine kaputte Datei.
        let limit = |value: i32| value.clamp(-(1 << 20), 1 << 20);
        (limit(to(x)), limit(to(-y)))
    }
}
impl Pen for Shape {
    fn go(&mut self, x: f32, y: f32) {
        let (x, y) = self.point((x, y));
        self.path.go(x, y);
    }
    fn line(&mut self, x: f32, y: f32) {
        let (x, y) = self.point((x, y));
        self.path.line(x, y);
    }
    fn quad(&mut self, a: (f32, f32), end: (f32, f32)) {
        let (a, end) = (self.point(a), self.point(end));
        self.path.quad(a, end);
    }
    fn curve(&mut self, a: (f32, f32), b: (f32, f32), end: (f32, f32)) {
        let (a, b, end) = (self.point(a), self.point(b), self.point(end));
        self.path.curve(a, b, end);
    }
    fn close(&mut self) {
        self.path.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Canvas, Surface, TextCache, CONSOLE, NORMAL};
    use std::{fs::File, io::{Read, Seek, SeekFrom}, sync::Mutex};

    fn from_disk(number: usize, start: u64, length: usize) -> Option<Vec<u8>> {
        let mut file = File::open(std::format!("{}/schrift/{}", env!("CARGO_MANIFEST_DIR"), FILES[number])).ok()?;
        let mut bytes = std::vec![0; length];
        file.seek(SeekFrom::Start(start)).ok()?;
        file.read_exact(&mut bytes).ok()?;
        Some(bytes)
    }
    static LIBRARY: Mutex<Library> = Mutex::new(Library::new());
    fn ready(c: char) -> Far {
        LIBRARY.lock().unwrap().load(c, &mut from_disk)
    }

    #[test]
    fn letters_from_disk() {
        static READY: Supply = ready;
        // Ohne Nachschub steht ein Kasten da, und die Breite ist schon dieselbe.
        let before = NORMAL.width("中한😀", 16);
        let blank = |c| TextCache::new().glyph(&NORMAL, 32, false, c).mask.cover.iter().filter(|&&cover| cover > 0).count();
        let boxes = [blank('中'), blank('한')];
        assert!(boxes[0] == boxes[1] && boxes[0] > 0);
        supply(&READY);
        assert!(before == NORMAL.width("中한😀", 16) && blank('中') != boxes[0] && blank('한') != blank('中'));
        let mut cache = TextCache::new();
        assert!(cache.glyph(&NORMAL, 32, false, '😀').image.is_some() && cache.glyph(&NORMAL, 32, false, '中').image.is_none());
        // Jedes Zeichen passt ungefähr in sein Feld.
        for c in ['中', '国', '한', '글', '龍', '㈜', '𠮷'] {
            let bounds = cache.glyph(&NORMAL, 100, false, c).mask.bounds;
            assert!(bounds.left >= -5 && bounds.right <= 105 && bounds.top >= -100 && bounds.bottom <= 30 && bounds.width() > 50, "{c}: {bounds:?}");
        }
        for c in ['😀', '⭐', '✅', '🚀', '❤', '🦊'] {
            let image = cache.glyph(&NORMAL, 100, false, c).image.as_ref().unwrap_or_else(|| panic!("{c}"));
            assert!(image.left >= -5 && image.left + image.width <= 130 && image.top >= -110 && image.top + image.height <= 40, "{c}: {} {} {} {}", image.left, image.top, image.width, image.height);
        }
        // Zeichen ohne eigene Form nehmen keinen Platz.
        assert!(NORMAL.width("a\u{fe0f}\u{200d}\u{200b}b", 16) == NORMAL.width("ab", 16));
        let mut image = Surface::new(620, 250, 0xfafafc).unwrap();
        let mut canvas = Canvas::new(&mut image);
        for (at, (font, size, text)) in [(&NORMAL, 14, "你好，世界！ 안녕하세요 こんにちは Привет Γειά 😀🎉🚀❤️⭐✅"), (&NORMAL, 24, "中文 한국어 日本語 😺🦊🌈"), (&CONSOLE, 16, "dir 中文 한국어 日本 😀 ok"),
            (&NORMAL, 48, "龍 꽃 🍕🏳️")].into_iter().enumerate() {
            canvas.text(&mut cache, font, size, 20, 15 + at as i32 * 45, text, 0x202028);
        }
        if let Ok(folder) = std::env::var("BILDER") {
            let mut out = std::format!("P6 620 250 255\n").into_bytes();
            (0..250).for_each(|y| image.read(y).iter().for_each(|p| out.extend_from_slice(&p.to_be_bytes()[1..])));
            std::fs::write(std::format!("{folder}/fern.ppm"), out).unwrap();
        }
        // Kaputte Dateien bringen nichts durcheinander.
        let mut random = 7u32;
        for round in 0..300 {
            let mut library = Library::new();
            let mut broken = |number: usize, start: u64, length: usize| {
                let mut bytes = from_disk(number, start, length)?;
                for _ in 0..=round % 7 {
                    random = random.wrapping_mul(0x41c6_4e6d).wrapping_add(12345);
                    let at = (random >> 8) as usize % bytes.len().max(1);
                    bytes.get_mut(at).into_iter().for_each(|byte| *byte ^= random as u8 | 1);
                }
                Some(bytes)
            };
            for c in ['中', '한', '😀'] {
                library.load(c, &mut broken);
            }
        }
    }
}
