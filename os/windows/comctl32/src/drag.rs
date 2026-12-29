// SPDX-License-Identifier: GPL-2.0-or-later
//! Was beim Ziehen unter der Maus hängt: eine Karte mit Namen und Symbol oder ein Bild vom Programm
use crate::{images, images::Card};
use alloc::vec::Vec;
use client::Mutex;
use grafik::{theme, Point, Rect};
use gui::*;
use gui::own_color as color;

#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn UpdateLayeredWindow(window: u64, screen: u64, place: *const Point, extent: *const Point, source: u64, start: *const Point,
        key: u32, blend: *const [u8; 4], flags: u32) -> i32;
    fn GetActiveWindow() -> u64;
    fn GetDesktopWindow() -> u64;
}
#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn NyuCreateWindowBitmap(width: i32, height: i32, percent: i32) -> u64;
    fn NyuBitmapBits(bitmap: u64, size: *mut [i32; 2]) -> *const u32;
}

/// So weit muss die Maus mit gedrückter Taste weg sein.
const FAR: i32 = 4;
/// Platz für den Schatten um die Karte
const MARGIN: i32 = 18;
const HEIGHT: i32 = 30;
const RADIUS: i32 = 8;
/// Breiter wird kein Name, der Rest fehlt mit drei Punkten.
const WIDEST: i32 = 300;
/// Von der Spitze des Zeigers bis zur Ecke der Karte
const OFFSET: (i32, i32) = (14, 12);

// ---- Beginn ----

/// Gedrückte Stelle in einem Steuerelement, bis klar ist, ob es ein Klick wird oder ein Ziehen
#[derive(Clone, Copy)]
pub struct Press<T> {
    pub item: T,
    pub x: i32,
    pub y: i32,
}
impl<T> Press<T> {
    pub fn is_far(&self, x: i32, y: i32) -> bool {
        (x - self.x).abs() >= FAR || (y - self.y).abs() >= FAR
    }
}

// ---- Bild ----

/// Karte mit `text` und dem Bild `icon` aus einer Liste, samt Schatten. Das Ergebnis ist eine Bilderliste mit einem Bild.
pub unsafe fn card(font: u64, text: &[u16], icon: Option<(u64, i32)>) -> u64 {
    let icon = icon.and_then(|(list, index)| Some((list, index, images::size_of(list)?)))
        .filter(|(list, index, _)| (0..images::ImageList_GetImageCount(*list)).contains(index));
    let before = icon.map_or(10, |(_, _, side)| 10 + side.0 + 6);
    let [width, high] = measure(font, text);
    let inner = (before + width.min(WIDEST) + 12, HEIGHT.max(high + 10).max(icon.map_or(0, |icon| icon.2.1 + 8)));
    let (wide, tall) = (inner.0 + 2 * MARGIN, inner.1 + 2 * MARGIN);
    let bitmap = NyuCreateWindowBitmap(wide, tall, 0);
    if bitmap == 0 {
        return 0;
    }
    let dc = CreateCompatibleDC(0);
    let old = SelectObject(dc, bitmap);
    fill(dc, &Rect::sized(0, 0, wide, tall), color(theme::SURFACE));
    SelectObject(dc, font);
    SetBkMode(dc, 1);
    SetTextColor(dc, color(theme::INK));
    let area = Rect::sized(MARGIN, MARGIN, inner.0, inner.1);
    if let Some((list, index, side)) = icon {
        images::draw(dc, list, index, area.left + 10, area.top + (inner.1 - side.1) / 2, false);
    }
    let mut place = Rect { left: area.left + before, right: area.right - 10, ..area };
    DrawTextW(dc, text.as_ptr(), text.len() as i32, &mut place, 0x8824);
    SelectObject(dc, old);
    DeleteDC(dc);
    let mut size = [0; 2];
    let bits = NyuBitmapBits(bitmap, &mut size);
    // Das Bild gehört bis hier nur uns.
    shape(core::slice::from_raw_parts_mut(bits.cast_mut(), (size[0] * size[1]) as usize), size, (wide, tall), &area);
    let mut pixels = alloc::vec![0; (wide * tall) as usize];
    NyuCopyBitmap(bitmap, pixels.as_mut_ptr(), wide, tall);
    images::from_card(Card { bitmap }, (wide, tall), pixels.into_iter().map(plain).collect())
}
/// Nimmt die Deckkraft wieder aus den Farben heraus, so erwarten es Bilderlisten.
fn plain(pixel: u32) -> u32 {
    let own = pixel >> 24;
    [0, 8, 16].into_iter().fold(own << 24, |all, shift| all | ((pixel >> shift & 255) * 255 / own.max(1)).min(255) << shift)
}
/// Abstand zum Rand einer Fläche mit runden Ecken, innen negativ. Alles in Vierundsechzigsteln eines Punkts.
fn distance((x, y): (i64, i64), area: &Rect, radius: i32) -> i64 {
    let (radius, half) = (i64::from(radius) * 64, |from: i32, to: i32| i64::from(to - from) * 32);
    let middle = |from: i32, to: i32| i64::from(from + to) * 32;
    let across = (x - middle(area.left, area.right)).abs() - half(area.left, area.right) + radius;
    let down = (y - middle(area.top, area.bottom)).abs() - half(area.top, area.bottom) + radius;
    (across.max(0).pow(2) + down.max(0).pow(2)).isqrt() + across.max(down).min(0) - radius
}
/// Schneidet die Karte aus der deckenden Fläche und legt Rand und Schatten dazu. `size` ist das Bild in echten Punkten.
fn shape(pixels: &mut [u32], size: [i32; 2], (wide, tall): (i32, i32), area: &Rect) {
    // So groß ist ein echter Punkt.
    let unit = (64 * i64::from(wide) / i64::from(size[0])).max(1);
    let below = area.moved(0, 4);
    let blend = |under: u32, over: u32, share: i64| [0, 8, 16].into_iter().fold(0, |all, shift| {
        let part = |color: u32| i64::from(color >> shift & 255);
        all | (((part(under) * (255 - share) + part(over) * share + 127) / 255) as u32) << shift
    });
    for (at, pixel) in pixels.iter_mut().enumerate() {
        let (x, y) = (at as i64 % i64::from(size[0]), at as i64 / i64::from(size[0]));
        let place = ((2 * x + 1) * 32 * i64::from(wide) / i64::from(size[0]), (2 * y + 1) * 32 * i64::from(tall) / i64::from(size[1]));
        let far = distance(place, area, RADIUS);
        let cover = |far: i64| (unit / 2 - far).clamp(0, unit) * 255 / unit;
        let own = cover(far);
        let ink = blend(gui::own(theme::BORDER), *pixel & 0xff_ffff, cover(far + 64));
        // Der Schatten läuft auf beiden Seiten seiner Kante 14 Punkte weit aus.
        let soft = ((14 * 64 - distance(place, &below, RADIUS)) * 255 / (28 * 64)).clamp(0, 255);
        let dark = 51 * (soft * soft * (3 * 255 - 2 * soft) / (255 * 255)) / 255;
        let alpha = own + dark * (255 - own) / 255;
        *pixel = (alpha as u32) << 24 | blend(0, ink, own);
    }
}

// ---- Bewegen ----

struct Drag {
    window: u64,
    bitmap: u64,
    size: (i32, i32),
    /// Abstand von der Maus bis zur Ecke des Bilds
    offset: (i32, i32),
    alpha: u8,
    /// Auf wessen Ecke sich die Stellen beziehen, 0 = Bildschirm
    lock: u64,
    place: (i32, i32),
    shown: bool,
}
static DRAG: Mutex<Option<Drag>> = Mutex::new(None);

/// Ein Bild mit Durchsichtigkeit, die Farben schon damit malgenommen
unsafe fn ready(size: (i32, i32), pixels: &[u32]) -> u64 {
    let pixels: Vec<u32> = pixels.iter().map(|pixel| {
        let own = pixel >> 24;
        [0, 8, 16].into_iter().fold(own << 24, |all, shift| all | ((pixel >> shift & 255) * own / 255) << shift)
    }).collect();
    CreateBitmap(size.0, size.1, 1, 32, pixels.as_ptr().cast())
}
/// Unsere Karte hängt immer gleich weit unter der Maus, damit der Zeiger den Namen nicht verdeckt.
/// Bei Bildern vom Programm gilt die Stelle, die es nennt.
#[bridge::export]
pub unsafe extern "system" fn ImageList_BeginDrag(list: u64, index: i32, x: i32, y: i32) -> i32 {
    if DRAG.lock().is_some() {
        return 0;
    }
    let Some((size, pixels)) = images::image(list, index) else { return 0 };
    // Die Liste darf schon weg sein, bevor das Ziehen endet.
    let (bitmap, offset, alpha) = match images::card_of(list) {
        Some(card) => (copy(card, size), (OFFSET.0 - MARGIN, OFFSET.1 - MARGIN), 235),
        None => (ready(size, &pixels), (x.saturating_neg(), y.saturating_neg()), 191),
    };
    if bitmap == 0 {
        return 0;
    }
    *DRAG.lock() = Some(Drag { window: 0, bitmap, size, offset, alpha, lock: 0, place: (0, 0), shown: false });
    1
}
/// Kopie, so fein wie das Vorbild
unsafe fn copy(bitmap: u64, size: (i32, i32)) -> u64 {
    let new = NyuCreateWindowBitmap(size.0, size.1, 0);
    let (mut from, mut to) = ([0; 2], [0; 2]);
    let (source, target) = (NyuBitmapBits(bitmap, &mut from), NyuBitmapBits(new, &mut to));
    if from != to || source.is_null() || target.is_null() {
        DeleteObject(new); // Der Bildschirm ist seit eben anders fein.
        return 0;
    }
    core::ptr::copy_nonoverlapping(source, target.cast_mut(), (from[0] * from[1]) as usize);
    new
}
unsafe fn open(owner: u64, bitmap: u64, size: (i32, i32), alpha: u8) -> u64 {
    // Durchsichtig, auch für Klicks, nie aktiv, immer oben
    let window = CreateWindowExW(0x0808_00a8, wide("Static").as_ptr(), core::ptr::null(), 0x8000_0000, 0, 0, size.0, size.1, owner, 0, 0, 0);
    if window != 0 {
        let dc = CreateCompatibleDC(0);
        let old = SelectObject(dc, bitmap);
        let (extent, start) = (Point { x: size.0, y: size.1 }, Point::default());
        UpdateLayeredWindow(window, 0, core::ptr::null(), &extent, dc, &start, 0, &[0, 0, alpha, 1], 2);
        SelectObject(dc, old);
        DeleteDC(dc);
    }
    window
}
unsafe fn place() {
    let Some((window, lock, (x, y), offset)) = DRAG.lock().as_ref().map(|drag| (drag.window, drag.lock, drag.place, drag.offset))
        else { return };
    let mut corner = Rect::default();
    if lock != 0 {
        GetWindowRect(lock, &mut corner);
    }
    let sum = |a: i32, b: i32, c: i32| a.saturating_add(b).saturating_add(c);
    // Nur bewegen: Größe, Reihenfolge und Aktivsein bleiben.
    SetWindowPos(window, 0, sum(corner.left, x, offset.0), sum(corner.top, y, offset.1), 0, 0, 0x15);
}
unsafe fn show(on: bool) -> i32 {
    let Some((window, change)) = DRAG.lock().as_mut().map(|drag| (drag.window, core::mem::replace(&mut drag.shown, on) != on))
        else { return 0 };
    if change && window != 0 {
        ShowWindow(window, if on { 8 } else { 0 });
    }
    1
}
#[bridge::export]
pub unsafe extern "system" fn ImageList_DragEnter(lock: u64, x: i32, y: i32) -> i32 {
    let Some((window, bitmap, size, alpha)) = DRAG.lock().as_ref().map(|drag| (drag.window, drag.bitmap, drag.size, drag.alpha))
        else { return 0 };
    let window = if window == 0 || IsWindow(window) == 0 {
        // Dem Bildschirm gehört kein Fenster von uns, dann dem aktiven.
        let owner = if IsWindow(lock) != 0 && lock != GetDesktopWindow() { lock } else { GetActiveWindow() };
        open(owner, bitmap, size, alpha)
    } else {
        window
    };
    if window == 0 {
        return 0;
    }
    if let Some(drag) = DRAG.lock().as_mut() {
        (drag.window, drag.lock, drag.place) = (window, lock, (x, y));
    }
    place();
    show(true)
}
#[bridge::export]
pub unsafe extern "system" fn ImageList_DragMove(x: i32, y: i32) -> i32 {
    let known = DRAG.lock().as_mut().map(|drag| {
        drag.place = (x, y);
        drag.window != 0
    });
    if known == Some(true) {
        place();
    }
    known.unwrap_or(false).into()
}
#[bridge::export]
pub unsafe extern "system" fn ImageList_DragLeave(_lock: u64) -> i32 {
    show(false)
}
#[bridge::export]
pub unsafe extern "system" fn ImageList_DragShowNolock(on: i32) -> i32 {
    show(on != 0)
}
#[bridge::export]
pub unsafe extern "system" fn ImageList_EndDrag() {
    let Some(drag) = DRAG.lock().take() else { return };
    if drag.window != 0 {
        DestroyWindow(drag.window);
    }
    DeleteObject(drag.bitmap);
}
