// SPDX-License-Identifier: GPL-2.0-or-later
//! Wie der Dialog zum Öffnen und Speichern aussieht: oben der Weg, links die üblichen Orte, in der Mitte Kacheln oder eine Liste und
//! bei Bildern rechts eine große Vorschau.
//!
//! Die Mitte ist weiter ein Listenfeld mit einem Namen je Zeile, Ordner mit `\` dahinter. Programme und Hilfsmittel, die danach fragen,
//! finden also, was sie erwarten. Nur Zeichnen, Maus und Pfeiltasten übernimmt `list_proc`.
use crate::{art, file::*, store, thumbs::*, DATA};
use alloc::{format, string::String, vec::Vec};
use dateiart::Kind;
use grafik::{png::Picture, theme::*, Canvas, Path, Rect, Scale, Surface};
use gui::*;
use gui::own_color as color;
use ordner::names::{self, text};

nt::calls!(#[link(name = "ntdll", kind = "raw-dylib")]);

#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn CreateSolidBrush(color: u32) -> u64;
    fn CreateCompatibleBitmap(dc: u64, width: i32, height: i32) -> u64;
    fn BitBlt(to: u64, x: i32, y: i32, width: i32, height: i32, from: u64, from_x: i32, from_y: i32, how: u32) -> i32;
}
#[bridge::import]
#[link(name = "shell32", kind = "raw-dylib")]
extern "system" {
    fn SHGetFolderPathW(owner: u64, number: i32, token: u64, flags: u32, path: *mut u16) -> i32;
    fn SHGetKnownFolderPath(kind: *const [u8; 16], flags: u32, token: u64, path: *mut *mut u16) -> u32;
}
#[bridge::import]
#[link(name = "ole32", kind = "raw-dylib")]
extern "system" {
    fn CoTaskMemFree(block: *mut u8);
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLogicalDrives() -> u32;
    fn FileTimeToLocalFileTime(time: *const nt::Full, local: *mut nt::Full) -> i32;
    fn FileTimeToSystemTime(time: *const nt::Full, parts: *mut [u16; 8]) -> i32;
}

// ---- Maße ----

const BAR: i32 = 58;
const SIDE: i32 = 168;
const PREVIEW: i32 = 238;
const EDGE: i32 = 14;
/// So weit bleibt die Inhaltsfläche rechts vom Rand weg.
const SHEET: i32 = 10;
/// Höhe von Feldern und Knöpfen
const FIELD: i32 = 32;
const TILE: (i32, i32) = (122, 116);
/// Bild einer Kachel
const PICTURE: i32 = 76;
const GAP: i32 = 8;
const LINE: i32 = 32;
/// Das große Bild rechts
const BIG: (i32, i32) = (PREVIEW - 2 * EDGE, 158);
/// Steht hinter einem Bild, solange es fehlt oder schmaler ist.
const BLANK: u32 = HAIRLINE;
const OWNER_DRAWN: u32 = 0xb;
/// Größtes Bild, von dem „Dateien“ eine Vorschau macht
const MOST_BYTES: u64 = 128 << 20;

pub const BACK: i32 = 30;
pub const TILES: i32 = 31;
pub const LINES: i32 = 32;
/// Ab hier die Orte links
pub const PLACE: i32 = 40;
pub const LAST_PLACE: i32 = 59;
pub const TYPE_LABEL: i32 = 33;

const HOME: art::Lines = &[&[(25, 75), (80, 28), (135, 75)], &[(40, 64), (40, 130), (120, 130), (120, 64)]];
const MUSIC: art::Lines = &[&[(62, 116), (62, 42), (128, 30), (128, 104)], &[(62, 66), (128, 54)], &[(62, 116), (44, 104), (28, 118), (44, 132), (62, 116)], &[(128, 104), (110, 92), (94, 106), (110, 120), (128, 104)]];
const VIDEO: art::Lines = &[&[(25, 35), (135, 35), (135, 125), (25, 125), (25, 35)], &[(68, 58), (68, 102), (104, 80), (68, 58)]];
const IMAGE: art::Lines = &[&[(25, 35), (135, 35), (135, 125), (25, 125), (25, 35)], &[(28, 118), (62, 78), (90, 106), (106, 90), (132, 114)], &[(104, 62), (106, 62)]];
const GRID: art::Lines = &[&[(30, 30), (68, 30), (68, 68), (30, 68), (30, 30)], &[(92, 30), (130, 30), (130, 68), (92, 68), (92, 30)],
    &[(30, 92), (68, 92), (68, 130), (30, 130), (30, 92)], &[(92, 92), (130, 92), (130, 130), (92, 130), (92, 92)]];

/// Was in einem Ordner liegt
pub struct Item {
    pub name: Vec<u16>,
    pub folder: bool,
    pub size: u64,
    pub time: u64,
}
impl Item {
    fn kind(&self) -> Kind {
        Kind::of(&self.name, self.folder)
    }
    fn is_picture(&self) -> bool {
        self.kind() == Kind::Picture
    }
    /// Kann NyuOS dieses Bild lesen?
    fn is_readable(&self) -> bool {
        self.is_picture() && READABLE.iter().any(|ending| is_ending(&self.name, ending)) && self.size <= MOST_BYTES
    }
}
const READABLE: [&str; 5] = ["png", "jpg", "jpeg", "jfif", "jpe"];
fn is_ending(name: &[u16], ending: &str) -> bool {
    let name = text(name);
    name.rsplit_once('.').is_some_and(|(_, own)| own.eq_ignore_ascii_case(ending))
}
/// Verlangt jedes Muster ein Bild?
fn wants_pictures(patterns: &[u16]) -> bool {
    let patterns = text(patterns);
    let mut all = patterns.split(';').map(str::trim).filter(|pattern| !pattern.is_empty()).peekable();
    all.peek().is_some() && all.all(|pattern| Kind::of(&pattern.encode_utf16().collect::<Vec<_>>(), false) == Kind::Picture || READABLE.iter().any(|ending| {
        pattern.rsplit_once('.').is_some_and(|(_, own)| own.eq_ignore_ascii_case(ending))
    }))
}

struct Spot {
    name: String,
    lines: art::Lines,
    color: u32,
    path: Vec<u16>,
}
#[derive(Default)]
pub struct View {
    pub items: Vec<Item>,
    pub back: Vec<Vec<u16>>,
    spots: Vec<Spot>,
    home: Vec<u16>,
    tiles: bool,
    /// Rechts steht die Vorschau.
    preview: bool,
    scroll: i32,
    hot: Option<usize>,
    /// Abstand vom Zeiger zum Anfang des Rollbalkens, solange er gezogen wird
    held: Option<i32>,
    list_proc: i64,
    bold: u64,
    label: i32,
    extras: i32,
    has_types: bool,
    thumbs: Thumbs,
}

fn scale(dc: u64) -> Scale {
    Scale::new(unsafe { NyuPercent(dc) })
}
fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}
fn special(number: i32) -> Option<Vec<u16>> {
    let mut path = [0u16; 260];
    (unsafe { SHGetFolderPathW(0, number, 0, 0, path.as_mut_ptr()) } == 0).then(|| path.split(|&unit| unit == 0).next().unwrap_or(&[]).to_vec())
}
/// Dafür gibt es keine Nummer, nur eine Kennung (FOLDERID_Downloads).
fn downloads() -> Option<Vec<u16>> {
    const DOWNLOADS: [u8; 16] = [0x90, 0xe2, 0x4d, 0x37, 0x3f, 0x12, 0x65, 0x45, 0x91, 0x64, 0x39, 0xc4, 0x92, 0x5e, 0x46, 0x7b];
    let mut path = core::ptr::null_mut();
    unsafe {
        if SHGetKnownFolderPath(&DOWNLOADS, 0, 0, &mut path) != 0 {
            return None;
        }
        let found = base::text::slice(path).to_vec();
        CoTaskMemFree(path.cast());
        Some(found)
    }
}
fn date(time: u64) -> String {
    let (mut local, mut parts) = (0, [0u16; 8]);
    let good = time != 0 && unsafe { FileTimeToLocalFileTime(&time, &mut local) != 0 && FileTimeToSystemTime(&local, &mut parts) != 0 };
    if good { format!("{:02}.{:02}.{}", parts[3], parts[1], parts[0]) } else { String::new() }
}

// ---- Zeichnen ----

pub unsafe fn write(dc: u64, font: u64, area: &Rect, ink: u32, text: &str, format: u32) {
    let text = units(text);
    SelectObject(dc, font);
    SetTextColor(dc, color(ink));
    // DT_NOPREFIX, DT_END_ELLIPSIS
    DrawTextW(dc, text.as_ptr(), text.len() as i32, &mut { *area }, format | 0x8800);
}
const LEFT: u32 = 0x24;
pub const CENTER: u32 = 0x25;
const RIGHT: u32 = 0x26;
pub unsafe fn normal() -> u64 {
    GetStockObject(17)
}
/// Selbst gezeichnetes Bild auf einer Fläche dieser Farbe
unsafe fn picture(dc: u64, area: &Rect, back: u32, work: impl FnOnce(&mut Canvas)) {
    let Some(mut image) = Surface::scaled(area.width(), area.height(), scale(dc), own(back)) else { return };
    work(&mut Canvas::new(&mut image));
    show(dc, area, &image);
}
unsafe fn show(dc: u64, area: &Rect, image: &Surface) {
    let bounds = image.bounds();
    let pixels: Vec<u32> = (0..bounds.bottom).flat_map(|y| image.read(y)).map(|&pixel| pixel | 0xff00_0000).collect();
    NyuDrawPixels(dc, area, pixels.as_ptr(), bounds.right, bounds.bottom);
}
unsafe fn sign(dc: u64, lines: art::Lines, x: i32, y: i32, side: i32, back: u32, ink: u32) {
    picture(dc, &Rect::sized(x, y, side, side), back, |canvas| art::lines(canvas, lines, 0, 0, side, own(ink)));
}
/// Ein Bild mit runden Ecken. `whole`: Es passt ganz hinein, sonst füllt es die Fläche und wird beschnitten.
unsafe fn photo(dc: u64, area: &Rect, image: &Picture, back: u32, radius: i32, whole: bool) {
    let Some(mut shape) = Surface::scaled(area.width(), area.height(), scale(dc), 0) else { return };
    let mut path = Path::default();
    path.rounded(Rect::new(0, 0, area.width(), area.height()), radius, radius);
    Canvas::new(&mut shape).path(path, 0xff_ffff);
    let Rect { right: width, bottom: height, .. } = shape.bounds();
    let (mut inner, mut place) = ((width, height), (0, 0));
    if whole {
        // Kleine Bilder werden nicht größer, sonst sähe man nur Klötze.
        let (from, to) = ((i64::from(image.width), i64::from(image.height)), (i64::from(width), i64::from(height)));
        let (up, down) = if from.0 <= to.0 && from.1 <= to.1 { (1, 1) } else if from.0 * to.1 > from.1 * to.0 { (to.0, from.0) } else { (to.1, from.1) };
        inner = ((from.0 * up / down).max(1) as i32, (from.1 * up / down).max(1) as i32);
        place = ((width - inner.0) / 2, (height - inner.1) / 2);
    }
    let pixels = grafik::cover(image, inner.0, inner.1);
    let mut all = Vec::with_capacity((width * height) as usize);
    for y in 0..height {
        for (x, &cover) in (0..width).zip(shape.read(y)) {
            let (across, down) = (x - place.0, y - place.1);
            let inside = (0..inner.0).contains(&across) && (0..inner.1).contains(&down);
            let pixel = if inside { pixels[(down * inner.0 + across) as usize] } else { own(BLANK) };
            all.push(grafik::mix(own(back), pixel, cover & 0xff) | 0xff00_0000);
        }
    }
    NyuDrawPixels(dc, area, all.as_ptr(), width, height);
}
/// Erst im Speicher, sonst flackert es.
pub unsafe fn paint(window: u64, work: impl FnOnce(u64, Rect)) {
    let mut info = Paint::default();
    let screen = BeginPaint(window, &mut info);
    let area = size(window);
    let dc = CreateCompatibleDC(screen);
    let bitmap = CreateCompatibleBitmap(screen, area.right.max(1), area.bottom.max(1));
    let old = SelectObject(dc, bitmap);
    SetBkMode(dc, 1);
    work(dc, area);
    BitBlt(screen, 0, 0, area.right, area.bottom, dc, 0, 0, 0x00cc_0020);
    SelectObject(dc, old);
    DeleteDC(dc);
    DeleteObject(bitmap);
    EndPaint(window, &info);
}

// ---- Mitte ----

impl View {
    fn columns(&self, area: &Rect) -> i32 {
        if self.tiles { ((area.width() - 2 * EDGE + GAP) / (TILE.0 + GAP)).max(1) } else { 1 }
    }
    /// Lage eines Eintrags, schon gerollt
    fn cell(&self, at: usize, area: &Rect) -> Rect {
        let (at, columns) = (at as i32, self.columns(area));
        if self.tiles {
            let width = (area.width() - 2 * EDGE - GAP * (columns - 1)) / columns;
            return Rect::sized(EDGE + at % columns * (width + GAP), EDGE + at / columns * (TILE.1 + GAP) - self.scroll, width, TILE.1);
        }
        Rect::sized(10, 8 + at * LINE - self.scroll, area.width() - 20, LINE)
    }
    fn height(&self, area: &Rect) -> i32 {
        let Some(last) = self.items.len().checked_sub(1) else { return 0 };
        self.cell(last, area).bottom + self.scroll + if self.tiles { EDGE } else { 8 }
    }
    fn at(&self, x: i32, y: i32, area: &Rect) -> Option<usize> {
        (0..self.items.len()).find(|&at| self.cell(at, area).contains(x, y))
    }
    fn visible(&self, area: &Rect) -> core::ops::Range<usize> {
        let columns = self.columns(area) as usize;
        let (first, step) = if self.tiles { (EDGE, TILE.1 + GAP) } else { (8, LINE) };
        let top = ((self.scroll - first).max(0) / step) as usize * columns;
        let bottom = ((self.scroll + area.bottom - first).max(0) / step + 1) as usize * columns;
        top.min(self.items.len())..bottom.min(self.items.len())
    }
    /// Balken zum Rollen, wenn nicht alles hineinpasst
    fn thumb(&self, area: &Rect) -> Option<Rect> {
        let (all, room) = (self.height(area), area.bottom);
        (all > room && room > 40).then(|| {
            let long = (i64::from(room) * i64::from(room) / i64::from(all)).max(36) as i32;
            let top = (i64::from(self.scroll) * i64::from(room - long) / i64::from(all - room)) as i32;
            Rect::sized(area.right - 9, top, 6, long)
        })
    }
    fn roll(&mut self, to: i32, area: &Rect) {
        self.scroll = to.clamp(0, (self.height(area) - area.bottom).max(0));
    }
    fn reveal(&mut self, at: usize, area: &Rect) {
        if at < self.items.len() {
            let (cell, edge) = (self.cell(at, area), if self.tiles { EDGE } else { 8 });
            let to = if cell.top < edge { self.scroll + cell.top - edge } else { self.scroll + (cell.bottom + edge - area.bottom).max(0) };
            self.roll(to, area);
        }
    }
    unsafe fn draw(&self, dc: u64, area: &Rect, chosen: Option<usize>, folder: &[u16], focus: bool) {
        fill(dc, area, color(CANVAS));
        if self.items.is_empty() {
            write(dc, normal(), &Rect { top: area.top + 20, bottom: area.top + 44, ..*area }, MUTED, "Hier ist nichts, was dazu passt.", CENTER);
        }
        for at in self.visible(area) {
            let (item, cell) = (&self.items[at], self.cell(at, area));
            let on = chosen == Some(at);
            let back = if on { SURFACE } else if self.hot == Some(at) { ELEVATED } else { CANVAS };
            if self.tiles {
                self.draw_tile(dc, item, &cell, folder, back, on);
            } else {
                Self::draw_line(dc, item, &cell, back, on && focus);
            }
        }
        if let Some(thumb) = self.thumb(area) {
            pill(dc, &thumb, color(if self.held.is_some() { MUTED } else { CONTROL }));
        }
    }
    unsafe fn draw_tile(&self, dc: u64, item: &Item, cell: &Rect, folder: &[u16], back: u32, on: bool) {
        if back != CANVAS {
            if on {
                float(dc, cell, 9, own(back), Height::Button);
            }
            round(dc, cell, 9, color(back), if on { GetSysColor(13) } else { color(back) });
        }
        let place = Rect { left: cell.left + 7, right: cell.right - 7, top: cell.top + 8, bottom: cell.top + 8 + PICTURE };
        if item.is_picture() {
            match self.thumbs.get(&(join(folder, &item.name), item.time)) {
                Some(Thumb::Ready(image, _)) => photo(dc, &place, image, back, 6, false),
                found => {
                    round(dc, &place, 6, color(BLANK), color(if back == CANVAS { BLANK } else { BORDER }));
                    // Fehlt es nur noch, bleibt die Fläche leer.
                    if found.is_some() || !item.is_readable() {
                        sign(dc, IMAGE, (place.left + place.right) / 2 - 15, place.top + PICTURE / 2 - 15, 30, BLANK, FAINT);
                    }
                }
            }
        } else {
            let side = 56;
            let icon = Rect::sized((place.left + place.right - side) / 2, place.top + (PICTURE - side) / 2, side, side);
            picture(dc, &icon, back, |canvas| dateiart::draw(canvas, item.kind(), 0, 0, side, None));
        }
        write(dc, normal(), &Rect { top: place.bottom + 5, bottom: place.bottom + 25, ..place }, INK, &text(&item.name), CENTER);
    }
    unsafe fn draw_line(dc: u64, item: &Item, cell: &Rect, back: u32, ring: bool) {
        if back != CANVAS {
            if back == SURFACE {
                float(dc, cell, 7, own(back), Height::Button);
            }
            round(dc, cell, 7, color(back), color(if ring { CONTROL } else { back }));
        }
        picture(dc, &Rect::sized(cell.left + 10, cell.top + 6, 20, 20), back, |canvas| dateiart::draw(canvas, item.kind(), 0, 0, 20, None));
        // Ist es eng, fällt erst das Datum weg und dann die Größe.
        let mut right = cell.right - 10;
        for (value, room) in [(date(item.time), 380), (if item.folder { String::new() } else { names::size(item.size) }, 280)] {
            if cell.width() >= room {
                write(dc, normal(), &Rect { left: right - 92, right, ..*cell }, MUTED, &value, RIGHT);
                right -= 102;
            }
        }
        write(dc, normal(), &Rect { left: cell.left + 40, right, ..*cell }, INK, &text(&item.name), LEFT);
    }

    // ---- Vorschau rechts ----

    fn preview_area(&self, client: &Rect) -> Rect {
        Rect::new(client.right - SHEET - PREVIEW, BAR, client.right - SHEET, client.bottom - self.foot())
    }
    unsafe fn draw_preview(&self, dc: u64, area: &Rect, chosen: Option<usize>, folder: &[u16]) {
        fill(dc, area, color(CANVAS));
        fill(dc, &Rect { right: area.left + 1, ..*area }, color(HAIRLINE));
        let (left, width) = (area.left + EDGE, BIG.0);
        let Some(item) = chosen.and_then(|at| self.items.get(at)) else {
            return write(dc, normal(), &Rect::sized(left, area.top + EDGE, width, 44), MUTED, "Wähle ein Bild, dann steht es hier groß.", 0x10);
        };
        SaveDC(dc);
        IntersectClipRect(dc, area.left, area.top, area.right, area.bottom);
        let big = Rect::sized(left, area.top + EDGE, width, BIG.1);
        let found = if item.is_picture() { self.thumbs.get(&(join(folder, &item.name), item.time)) } else { None };
        let mut facts = Vec::new();
        let mut trouble = "";
        if let Some(Thumb::Ready(image, real)) = found {
            photo(dc, &big, image, CANVAS, 9, true);
            facts.push(("Maße", format!("{} × {}", real.0, real.1)));
        } else {
            round(dc, &big, 9, color(BLANK), color(BLANK));
            let (x, y) = ((big.left + big.right) / 2, (big.top + big.bottom) / 2);
            if !item.is_picture() {
                picture(dc, &Rect::sized(x - 40, y - 40, 80, 80), BLANK, |canvas| dateiart::draw(canvas, item.kind(), 0, 0, 80, None));
            } else if found.is_some() || !item.is_readable() {
                sign(dc, IMAGE, x - 22, y - 22, 44, BLANK, FAINT);
                trouble = match found {
                    Some(Thumb::Broken) => "Von diesem Bild lässt sich keine Vorschau zeigen. Die Datei ist beschädigt.",
                    Some(_) => "Von diesem Bild lässt sich gerade keine Vorschau zeigen.",
                    None if item.size > MOST_BYTES => "Dieses Bild ist zu groß für eine Vorschau.",
                    None => "Für diese Art von Bild gibt es noch keine Vorschau.",
                };
            }
        }
        if !item.folder {
            facts.push(("Größe", names::size(item.size)));
        }
        facts.push(("Geändert", date(item.time)));
        let mut y = big.bottom + 11;
        // Bis zu drei Zeilen, auch mitten im Wort umbrochen
        let name = units(&text(&item.name));
        let mut name_area = Rect::sized(left, y, width, 66);
        SelectObject(dc, self.bold);
        DrawTextW(dc, name.as_ptr(), name.len() as i32, &mut name_area, 0x2c10);
        name_area.bottom = name_area.bottom.min(y + 66);
        write(dc, self.bold, &Rect { right: left + width, ..name_area }, INK, &text(&item.name), 0x2010);
        y = name_area.bottom + 6;
        if !trouble.is_empty() {
            write(dc, normal(), &Rect::sized(left, y, width, 80), MUTED, trouble, 0x10);
            y += 64;
        }
        for (what, value) in facts {
            write(dc, normal(), &Rect::sized(left, y, 66, 22), MUTED, what, LEFT);
            write(dc, normal(), &Rect::sized(left + 70, y, width - 70, 22), INK, &value, LEFT);
            y += 23;
        }
        RestoreDC(dc, -1);
    }

    // ---- Weg oben ----

    /// Teile des Wegs mit ihrem Ordner. Der eigene Ordner heißt wie der Benutzer, alles darüber zählt dann nicht.
    fn crumbs(&self, folder: &[u16]) -> Vec<(String, Vec<u16>)> {
        let same = |a: &[u16], b: &[u16]| text(a).to_lowercase() == text(b).to_lowercase();
        let mut all = Vec::new();
        let mut path = folder.to_vec();
        loop {
            let at = path.iter().rposition(|&c| c == SLASH);
            let (is_home, name) = (same(&path, &self.home), at.map_or(&path[..], |at| &path[at + 1..]));
            let is_top = path.len() <= 3 || at.is_none();
            all.push((if is_top { text(&path).trim_end_matches('\\').into() } else { text(name) }, path.clone()));
            if is_home || is_top {
                break;
            }
            path.truncate(at.unwrap_or(0));
            if path.last() == Some(&u16::from(b':')) {
                path.push(SLASH);
            }
        }
        all.reverse();
        all
    }
    /// Lage der Teile im Feld. Ist es zu lang, fehlt vorn etwas.
    unsafe fn trail(&self, folder: &[u16], area: &Rect) -> (Vec<(Rect, String, Vec<u16>)>, bool) {
        let width = |text: &str| measure(normal(), &units(text))[0];
        let gap = width(" › ");
        let crumbs = self.crumbs(folder);
        let widths: Vec<i32> = crumbs.iter().map(|crumb| width(&crumb.0)).collect();
        let whole = |from: usize| widths[from..].iter().map(|width| width + gap).sum::<i32>() - gap + if from > 0 { width("…") + gap } else { 0 };
        let from = (0..crumbs.len()).find(|&from| whole(from) <= area.width() - 20).unwrap_or(crumbs.len() - 1);
        let mut x = area.left + 10 + if from > 0 { width("…") + gap } else { 0 };
        let trail = crumbs.into_iter().zip(widths).skip(from).map(|((name, path), width)| {
            let place = Rect { left: x, right: (x + width + 1).min(area.right - 8), ..*area };
            x += width + gap;
            (place, name, path)
        }).collect();
        (trail, from > 0)
    }

    // ---- Unten ----

    fn foot(&self) -> i32 {
        2 * 12 + FIELD + if self.has_types { 9 + FIELD } else { 0 } + self.extras * 32
    }
}

/// Die gewählte Zeile
unsafe fn chosen(dialog: u64) -> Option<usize> {
    usize::try_from(SendDlgItemMessageW(dialog, LIST_BOX, 0x188, 0, 0)).ok()
}
unsafe fn files_of<'a>(dialog: u64) -> Option<&'a mut Files> {
    (GetWindowLongPtrW(dialog, DATA) as *mut Files).as_mut()
}
fn pattern(files: &Files) -> &[u16] {
    files.filters.get(files.filter).map_or(&[], |filter| &filter[1])
}

// ---- Ansicht je Typ ----

const KEY: &str = r"Software\NyuOS\Dateiauswahl";
/// In einem Namen der Registry stehen nur Zeichen, die überall gehen.
fn entry(files: &Files) -> String {
    let name: String = text(pattern(files)).chars().map(|c| if c.is_alphanumeric() { c.to_ascii_lowercase() } else { '_' }).take(80).collect();
    if name.is_empty() { "alle".into() } else { name }
}
/// Bilder kommen als Kacheln, alles andere als Liste, außer man hat es für diesen Typ anders gewollt.
fn choose_look(files: &mut Files) {
    let pictures = !files.pick && wants_pictures(pattern(files));
    files.view.tiles = match store::text(KEY, &entry(files)).as_deref() {
        Some("Kacheln") => true,
        Some("Liste") => false,
        _ => pictures,
    };
    files.view.preview = pictures || files.view.tiles && !files.pick;
}
pub unsafe fn set_look(dialog: u64, tiles: bool) {
    let Some(files) = files_of(dialog) else { return };
    store::set_text(KEY, &entry(files), if tiles { "Kacheln" } else { "Liste" });
    choose_look(files);
    files.view.scroll = 0;
    // Beide Knöpfe ändern ihr Aussehen, nicht nur der angeklickte.
    for button in [TILES, LINES] {
        InvalidateRect(GetDlgItem(dialog, button), core::ptr::null(), 1);
    }
    arrange(dialog);
}

// ---- Fenster ----

/// Richtet alles ein. Danach hat der Dialog seine Größe und Lage.
pub unsafe fn open(dialog: u64, extras: i32) {
    let Some(files) = files_of(dialog) else { return };
    let list = GetDlgItem(dialog, LIST_BOX);
    let view = &mut files.view;
    (view.extras, view.has_types) = (extras, !files.filters.is_empty());
    let mut font = [0u8; 92];
    font[..4].copy_from_slice(&(-15i32).to_le_bytes());
    font[16..20].copy_from_slice(&600i32.to_le_bytes());
    view.bold = CreateFontIndirectW(font.as_ptr());
    view.list_proc = SetWindowLongPtrW(list, -4, list_proc as *const () as i64);
    view.thumbs.open(dialog, scale(0).to(2 * BIG.1.max(BIG.0 / 2)) as u32);
    let height = 58 + 330 + view.foot();
    if !view.has_types {
        ShowWindow(GetDlgItem(dialog, FILTER), 0);
        ShowWindow(GetDlgItem(dialog, TYPE_LABEL), 0);
    }
    SendDlgItemMessageW(dialog, FILTER, 0x153, u64::MAX, i64::from(FIELD - 8)); // CB_SETITEMHEIGHT für das Feld selbst
    choose_look(files);
    // In der Mitte über dem Fenster des Programms, aber immer ganz zu sehen
    let (mut frame, mut work, mut around) = (Rect::default(), Rect::default(), Rect::default());
    let client = size(dialog);
    GetWindowRect(dialog, &mut frame);
    SystemParametersInfoW(0x30, 0, &mut work, 0);
    if GetWindowRect(GetWindow(dialog, 4), &mut around) == 0 || around.is_empty() {
        around = work;
    }
    let width = (832 + frame.width() - client.width()).min(work.width() - 16);
    let height = (height + frame.height() - client.height()).min(work.height() - 16);
    let x = ((around.left + around.right - width) / 2).clamp(work.left + 8, (work.right - width - 8).max(work.left + 8));
    let y = ((around.top + around.bottom - height) / 2).clamp(work.top + 8, (work.bottom - height - 8).max(work.top + 8));
    SetWindowPos(dialog, 0, x, y, width, height, 0x14);
    arrange(dialog);
}
pub unsafe fn close(dialog: u64) {
    if let Some(files) = files_of(dialog) {
        files.view.thumbs.close();
        SetWindowLongPtrW(GetDlgItem(dialog, LIST_BOX), -4, files.view.list_proc);
        DeleteObject(core::mem::take(&mut files.view.bold));
    }
}
/// Schiebt alle Steuerelemente an ihren Platz.
pub unsafe fn arrange(dialog: u64) {
    let Some(files) = files_of(dialog) else { return };
    let client = size(dialog);
    if client.right <= 0 || client.bottom <= 0 {
        return;
    }
    let label = |number: i32| measure(normal(), &window_text(GetDlgItem(dialog, number)))[0];
    let wide = |number: i32| (label(number) + 34).max(if number == 1 { 112 } else { 97 });
    let view = &mut files.view;
    view.label = (label(LABEL).max(label(TYPE_LABEL)) + 8).clamp(48, 220);
    let foot = client.bottom - view.foot();
    let put = |number: i32, area: Rect| {
        SetWindowPos(GetDlgItem(dialog, number), 0, area.left, area.top, area.width().max(0), area.height().max(0), 0x14);
    };
    put(BACK, Rect::sized(EDGE, 13, FIELD, FIELD));
    put(UP, Rect::sized(EDGE + 40, 13, FIELD, FIELD));
    put(TILES, Rect::sized(client.right - EDGE - 75, 15, 36, 28));
    put(LINES, Rect::sized(client.right - EDGE - 39, 15, 36, 28));
    put(FOLDER, Rect::new(EDGE + 80, 13, client.right - EDGE - 86, 13 + FIELD));
    let end = client.right - SHEET - if view.preview { PREVIEW } else { 0 };
    put(LIST_BOX, Rect::new(SIDE, BAR, end, foot));
    // Wird es eng, rücken die Orte zusammen, bevor welche wegfallen.
    let step = ((foot - BAR - 10) / (view.spots.len() as i32).max(1)).clamp(29, 36);
    for at in 0..view.spots.len() as i32 {
        let top = BAR + 10 + step * at;
        let window = GetDlgItem(dialog, PLACE + at);
        put(PLACE + at, Rect::sized(8, top, SIDE - 16, step - 2));
        ShowWindow(window, if top + step - 2 <= foot { 5 } else { 0 });
    }
    let (ok, cancel) = (wide(1), wide(2));
    let (left, right) = (EDGE + view.label + 8, client.right - EDGE - cancel - 8 - ok - 8);
    let top = foot + 12;
    // Text eines Felds sitzt nicht in der Mitte, sondern oben. Die Beschriftung steht auf derselben Höhe.
    put(LABEL, Rect::sized(EDGE, top + 7, view.label, 20));
    put(NAME, Rect::new(left, top, right, top + FIELD));
    put(1, Rect::sized(right + 8, top, ok, FIELD));
    put(2, Rect::sized(client.right - EDGE - cancel, top, cancel, FIELD));
    let mut top = top + FIELD + 9;
    if view.has_types {
        put(TYPE_LABEL, Rect::sized(EDGE, top + 7, view.label, 20));
        put(FILTER, Rect::new(left, top, right, top + FIELD));
        top += FIELD + 9;
    }
    for at in 0..view.extras {
        put(crate::object::FIRST + at, Rect::new(left, top + 32 * at, right, top + 32 * at + 27));
    }
    let area = size(GetDlgItem(dialog, LIST_BOX));
    let (scroll, now) = (view.scroll, chosen(dialog));
    view.roll(scroll, &area);
    if let Some(now) = now {
        view.reveal(now, &area);
    }
    repaint(dialog);
    refresh(dialog);
}
/// Der Ordner ist ein anderer, oder es gelten andere Muster.
pub unsafe fn filled(dialog: u64) {
    let Some(files) = files_of(dialog) else { return };
    let before = (files.view.tiles, files.view.preview);
    choose_look(files);
    let view = &mut files.view;
    (view.scroll, view.hot) = (0, None);
    EnableWindow(GetDlgItem(dialog, BACK), (!view.back.is_empty()).into());
    for at in 0..view.spots.len() as i32 {
        InvalidateRect(GetDlgItem(dialog, PLACE + at), core::ptr::null(), 1);
    }
    if before != (view.tiles, view.preview) {
        return arrange(dialog);
    }
    refresh(dialog);
}
/// Zeichnet Mitte und Vorschau neu und bestellt, was an Bildern fehlt.
pub unsafe fn refresh(dialog: u64) {
    let now = chosen(dialog);
    let Some(files) = files_of(dialog) else { return };
    let list = GetDlgItem(dialog, LIST_BOX);
    let (area, client) = (size(list), size(dialog));
    let view = &mut files.view;
    let shown = now.into_iter().filter(|_| view.preview).chain(view.visible(&area).filter(|_| view.tiles));
    let mut keys: Vec<Key> = Vec::new();
    for item in shown.filter_map(|at| view.items.get(at)).filter(|item| item.is_readable()) {
        let key = (join(&files.folder, &item.name), item.time);
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    view.thumbs.want(keys);
    InvalidateRect(list, core::ptr::null(), 0);
    if view.preview {
        InvalidateRect(dialog, &view.preview_area(&client), 0);
    }
}
pub unsafe fn arrived(dialog: u64) {
    if let Some(files) = files_of(dialog) {
        files.view.thumbs.collect();
        refresh(dialog);
    }
}
/// Die Flächen hinter den Steuerelementen und die Vorschau
pub unsafe fn draw(dialog: u64) {
    let now = chosen(dialog);
    let Some(files) = files_of(dialog) else { return };
    paint(dialog, |dc, client| {
        let view = &files.view;
        let foot = client.bottom - view.foot();
        fill(dc, &client, color(FRAME));
        // Der Schatten der Knöpfe darauf. Sie selbst zeichnen nur ihre eigene Fläche.
        let round_part = Rect::sized(client.right - EDGE - 78, 12, 78, 34);
        for area in [Rect::sized(EDGE, 13, FIELD, FIELD), Rect::sized(EDGE + 40, 13, FIELD, FIELD), Rect::new(EDGE + 80, 13, client.right - EDGE - 86, 13 + FIELD), round_part] {
            float(dc, &area, CONTROL_RADIUS, own(back(false, Height::Button)), Height::Button);
        }
        if view.preview {
            view.draw_preview(dc, &view.preview_area(&client), now, &files.folder);
        }
        round_off(dc, &Rect::new(SIDE, BAR, client.right - SHEET, foot), own(FRAME));
    });
}

/// DRAWITEMSTRUCT
#[repr(C)]
struct Order {
    kind: u32,
    control: u32,
    item: u32,
    action: u32,
    state: u32,
    window: nt::Word,
    dc: nt::Word,
    area: Rect,
    data: nt::Word,
}
unsafe fn pointer_in(window: u64) -> Option<(i32, i32)> {
    let mut place = grafik::Point::default();
    GetCursorPos(&mut place);
    ScreenToClient(window, &mut place);
    size(window).contains(place.x, place.y).then_some((place.x, place.y))
}
/// Zeichnet einen der Knöpfe.
pub unsafe fn draw_button(dialog: u64, order: i64) {
    let order = &*(order as *const Order);
    let Some(files) = files_of(dialog) else { return };
    let (dc, area, number) = (u64::from(order.dc), order.area, order.control as i32);
    let (dead, focus, hot) = (order.state & 4 != 0, order.state & 16 != 0, pointer_in(client::sign(order.window)).is_some());
    SetBkMode(dc, 1);
    match number {
        BACK | UP => {
            fill(dc, &area, color(FRAME));
            let back = back(hot && !dead, Height::Button);
            round(dc, &area, CONTROL_RADIUS, color(back), color(if focus { CONTROL } else { back }));
            sign(dc, if number == UP { art::UP } else { art::LEFT }, area.width() / 2 - 8, area.height() / 2 - 8, 16, back, if dead { FAINT } else { INK });
        }
        TILES | LINES => {
            let ground = back(false, Height::Button);
            fill(dc, &area, color(ground));
            let on = files.view.tiles == (number == TILES);
            let accent = gui::color(GetSysColor(13));
            let back = if on { accent } else { ground };
            round(dc, &area, 6, color(back), color(if focus { INK } else { back }));
            sign(dc, if number == TILES { GRID } else { art::LIST }, area.width() / 2 - 8, area.height() / 2 - 8, 16, back, if on { ON_ACCENT } else { INK });
        }
        FOLDER => {
            let back = back(false, Height::Button);
            fill(dc, &area, color(FRAME));
            round(dc, &area, CONTROL_RADIUS, color(back), color(if focus { INK } else { back }));
            let over = pointer_in(client::sign(order.window));
            let (trail, cut) = files.view.trail(&files.folder, &area);
            if cut {
                write(dc, normal(), &Rect { left: area.left + 10, ..area }, MUTED, "… ›", LEFT);
            }
            let last = trail.len().saturating_sub(1);
            for (at, (place, name, _)) in trail.iter().enumerate() {
                let hot = at < last && over.is_some_and(|(x, y)| place.contains(x, y));
                write(dc, normal(), place, if hot { MUTED } else { INK }, name, LEFT);
                if at < last {
                    write(dc, normal(), &Rect { left: place.right - 1, right: place.right + 30, ..area }, MUTED, " ›", LEFT);
                }
            }
        }
        PLACE..=LAST_PLACE => {
            let Some(spot) = files.view.spots.get((number - PLACE) as usize) else { return };
            let on = text(&spot.path).to_lowercase() == text(&files.folder).to_lowercase();
            let back = if on { back(false, Height::Button) } else if hot { HAIRLINE } else { FRAME };
            fill(dc, &area, color(FRAME));
            round(dc, &area, CONTROL_RADIUS, color(back), color(if focus { CONTROL } else { back }));
            picture(dc, &Rect::sized(7, 5, 24, 24), back, |canvas| canvas.rounded(&Rect::sized(0, 0, 24, 24), 7, spot.color));
            sign(dc, spot.lines, 11, 9, 16, spot.color, WHITE);
            write(dc, normal(), &Rect { left: 40, right: area.right - 6, ..area }, INK, &spot.name, LEFT);
        }
        _ => {}
    }
}
/// Welcher Ordner im Weg angeklickt ist. Mit der Tastatur ist es der darüber.
pub unsafe fn clicked_crumb(dialog: u64) -> Option<Vec<u16>> {
    let files = files_of(dialog)?;
    let window = GetDlgItem(dialog, FOLDER);
    let (x, y) = pointer_in(window)?;
    let (trail, _) = files.view.trail(&files.folder, &size(window));
    trail.into_iter().find(|crumb| crumb.0.contains(x, y)).map(|crumb| crumb.2)
}
pub unsafe fn place(dialog: u64, number: i32) -> Option<Vec<u16>> {
    files_of(dialog)?.view.spots.get((number - PLACE) as usize).map(|spot| spot.path.clone())
}
/// Orte links, soweit es sie gibt
pub unsafe fn find_places(view: &mut View) -> Vec<String> {
    view.home = special(0x28).unwrap_or_default();
    let own = [("Eigener Ordner", HOME, 0x4f6bd8, Some(view.home.clone())), ("Dokumente", art::PAGE, 0x2f8fe0, special(5)), ("Bilder", IMAGE, 0xe8628f, special(0x27)),
        ("Musik", MUSIC, 0xe58a2b, special(0xd)), ("Videos", VIDEO, 0x8a5ce6, special(0xe)), ("Downloads", art::LOAD, 0x1f9d76, downloads())];
    view.spots = own.into_iter().filter_map(|(name, lines, color, path)| Some(Spot { name: name.into(), lines, color, path: path.filter(|path| !path.is_empty() && is_folder(path))? })).collect();
    let drives = GetLogicalDrives();
    let room = (LAST_PLACE - PLACE) as usize + 1 - view.spots.len();
    view.spots.extend((0..26u8).filter(|bit| drives & 1 << bit != 0).take(room).map(|bit| {
        let letter = char::from(b'A' + bit);
        Spot { name: format!("Laufwerk {letter}:"), lines: art::DRIVE, color: 0x6b6e7b, path: units(&format!("{letter}:\\")) }
    }));
    view.spots.iter().map(|spot| spot.name.clone()).collect()
}
/// So sehen die Knöpfe aus, die `draw_button` zeichnet.
pub const DRAWN: u32 = template::TAB | OWNER_DRAWN;
/// Der Pinsel für alles hinter Text und Knöpfen, passend zum Glas. Ihr Text bekommt die Farbe dazu, sonst bliebe er im Dunkeln schwarz.
pub unsafe fn glass(dc: u64) -> i64 {
    SetTextColor(dc, color(INK));
    static KEPT: client::Mutex<(u32, u64)> = client::Mutex::new((0, 0));
    let (now, mut kept) = (color(FRAME), KEPT.lock());
    if kept.0 != now || kept.1 == 0 {
        // Den alten kann noch jemand benutzen, es gibt je Stufe von Hell nach Dunkel aber nur einen.
        *kept = (now, CreateSolidBrush(now));
    }
    kept.1 as i64
}

unsafe fn select(list: u64, dialog: u64, at: usize) {
    SendMessageW(list, 0x186, at as u64, 0);
    SendMessageW(dialog, 0x111, LIST_BOX as u64 | 1 << 16, list as i64);
}
unsafe fn over(list: u64, view: &mut View, hot: Option<usize>) {
    if view.hot != hot {
        view.hot = hot;
        InvalidateRect(list, core::ptr::null(), 0);
    }
}
#[bridge::callback]
unsafe extern "system" fn list_proc(list: u64, message: u32, first: u64, second: i64) -> i64 {
    let dialog = GetParent(list);
    let Some(files) = files_of(dialog) else { return DefWindowProcW(list, message, first, second) };
    let (old, area, columns) = (files.view.list_proc, size(list), files.view.columns(&size(list)) as usize);
    let (x, y) = (low(second), high(second));
    match message {
        // WM_PAINT, WM_ERASEBKGND
        0xf => {
            let now = chosen(dialog);
            let focus = GetFocus() == list;
            paint(list, |dc, area| {
                files.view.draw(dc, &area, now, &files.folder, focus);
                round_off(dc, &Rect { right: area.right + if files.view.preview { PREVIEW } else { 0 }, ..area }, own(FRAME));
            });
            return 0;
        }
        0x14 => return 1,
        // WM_LBUTTONDOWN, WM_LBUTTONDBLCLK
        0x201 | 0x203 => {
            SetFocus(list);
            if let Some(thumb) = files.view.thumb(&area).filter(|_| x >= area.right - 14) {
                let inside = (thumb.top..thumb.bottom).contains(&y);
                files.view.held = Some(if inside { y - thumb.top } else { thumb.height() / 2 });
                SetCapture(list);
                return list_proc(list as nt::Word, 0x200, first as nt::Word, second as nt::SignedWord).into();
            }
            if let Some(at) = files.view.at(x, y, &area) {
                select(list, dialog, at);
                if message == 0x203 {
                    SendMessageW(dialog, 0x111, LIST_BOX as u64 | 2 << 16, list as i64);
                }
            }
            return 0;
        }
        // WM_MOUSEMOVE
        0x200 => {
            if let Some((held, thumb)) = files.view.held.zip(files.view.thumb(&area)) {
                let (way, far) = (i64::from((area.bottom - thumb.height()).max(1)), i64::from(files.view.height(&area) - area.bottom));
                files.view.roll((i64::from(y - held) * far / way) as i32, &area);
                refresh(dialog);
                return 0;
            }
            let hot = files.view.at(x, y, &area);
            over(list, &mut files.view, hot);
            TrackMouseEvent(&Track { size: size_of::<Track>() as u32, flags: 2, window: list as nt::Word, time: 0 });
            return 0;
        }
        // WM_LBUTTONUP, WM_CAPTURECHANGED
        0x202 | 0x215 => {
            if files.view.held.take().is_some() {
                if message == 0x202 {
                    ReleaseCapture();
                }
                InvalidateRect(list, core::ptr::null(), 0);
            }
            return 0;
        }
        // WM_MOUSELEAVE
        0x2a3 => {
            over(list, &mut files.view, None);
            return 0;
        }
        // WM_MOUSEWHEEL
        0x20a => {
            let to = files.view.scroll - i32::from((first >> 16) as i16) * 96 / 120;
            files.view.roll(to, &area);
            files.view.hot = None;
            refresh(dialog);
            return 0;
        }
        // WM_KEYDOWN
        0x100 => {
            let count = files.view.items.len();
            let now = chosen(dialog);
            let Some(last) = count.checked_sub(1) else { return 0 };
            let page = (area.bottom / if files.view.tiles { TILE.1 + GAP } else { LINE }).max(1) as usize * columns;
            let from = |step: usize, down: bool| match now {
                None => 0,
                Some(now) if down && now + step <= last => now + step,
                // Aus einer vollen Reihe in die letzte, die kürzer sein kann
                Some(now) if down => if step > 1 && now / columns < last / columns { last } else { now },
                Some(now) => if now >= step { now - step } else if step > columns { now % columns } else { now },
            };
            let to = match first {
                0x25 if files.view.tiles => from(1, false),
                0x27 if files.view.tiles => from(1, true),
                0x26 => from(columns, false),
                0x28 => from(columns, true),
                0x21 => from(page, false),
                0x22 => from(page, true),
                0x24 => 0,
                0x23 => last,
                // Rücktaste
                8 => {
                    SendMessageW(dialog, 0x111, BACK as u64, GetDlgItem(dialog, BACK) as i64);
                    return 0;
                }
                _ => return CallWindowProcW(old, list, message, first, second),
            };
            if now != Some(to) {
                select(list, dialog, to);
            }
            return 0;
        }
        // Rollen und neu ordnen will das Listenfeld nicht selbst: WM_VSCROLL, WM_HSCROLL
        0x114 | 0x115 => return 0,
        _ => {}
    }
    let before = chosen_in(old, list);
    let result = CallWindowProcW(old, list, message, first, second);
    // Auch getippte Buchstaben und das Programm selbst wählen aus.
    let now = chosen_in(old, list);
    if message != 0x188 && before != now {
        if let Some(files) = files_of(dialog) {
            if let Ok(now) = usize::try_from(now) {
                files.view.reveal(now, &area);
            }
            refresh(dialog);
        }
    } else if message == 7 || message == 8 {
        InvalidateRect(list, core::ptr::null(), 0); // Der Ring um die Auswahl zeigt den Fokus.
    }
    result
}
unsafe fn chosen_in(old: i64, list: u64) -> i64 {
    CallWindowProcW(old, list, 0x188, 0, 0)
}
