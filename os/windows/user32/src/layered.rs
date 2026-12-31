// SPDX-License-Identifier: GPL-2.0-or-later
//! Fenster mit eigener Form: Das Programm legt fertige Bilder vor, in denen jeder Punkt seine Deckkraft mitbringt.
use crate::position::{SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER};
use crate::{about::NOT_SUPPORTED, gdi::*, window::*, *};
use grafik::Scale;
use nt::window::PER_PIXEL;

/// Bild eines noch versteckten Fensters, so fein wie bei `scale`. Ein sichtbares hat der Kernel schon, dann ist es leer.
#[derive(Default)]
pub struct Picture {
    size: (i32, i32),
    scale: Scale,
    pixels: Vec<u32>,
    alpha: u8,
}
/// UPDATELAYEREDWINDOWINFO
#[repr(C)]
pub struct Update {
    size: u32,
    screen: nt::Word,
    place: *const Point,
    extent: *const Point,
    source: nt::Word,
    start: *const Point,
    key: u32,
    /// BLENDFUNCTION: Verfahren, 0, Deckkraft, 1 = Deckkraft je Punkt
    blend: *const [u8; 4],
    flags: u32,
    changed: *const Rect,
}
const COLOR_KEY: u32 = 1;
const ALPHA: u32 = 2;
const OPAQUE: u32 = 4;
const SAME_SIZE: u32 = 8;

/// `area` und `size` in den Punkten des Programms
unsafe fn present(window: u32, area: &Rect, size: (i32, i32), scale: Scale, pixels: &[u32]) -> i32 {
    let (area, size) = (scale.rect(area), (scale.to(size.0), scale.to(size.1)));
    let first = (area.top * size.0 + area.left) as usize;
    done(NtUserPresent(window, &[area.left, area.top, area.right, area.bottom], pixels[first..].as_ptr(), size.0 as u32))
}
/// Das Fenster ist jetzt zu sehen.
pub unsafe fn shown(handle: u64) {
    let mut state = state();
    let Some(window) = state.windows.get_mut(&handle) else { return };
    let Some(picture) = window.picture.as_mut().filter(|picture| !picture.pixels.is_empty()) else { return };
    let (mut pixels, (old, new), size) = (core::mem::take(&mut picture.pixels), (picture.scale, Scale::new(window.percent)), picture.size);
    if old != new {
        let find = |at: i32| old.to(new.from(at)) as usize;
        pixels = (0..new.to(size.1)).flat_map(|y| (0..new.to(size.0)).map(move |x| find(y) * old.to(size.0) as usize + find(x)))
            .map(|at| pixels[at]).collect();
    }
    present(window.kernel, &Rect::new(0, 0, size.0, size.1), size, new, &pixels);
}

/// Für `dcomp` und `dxgi`: legt einen Teil eines fertigen Bildes in ein Fenster, das kein eigenes hat (`WS_EX_NOREDIRECTIONBITMAP`). `size` ist das
/// ganze Bild, leer nimmt es wieder weg. Ohne `pixels` ist es nur die Frage, ob das ginge. Liefert 0 oder einen Fehler.
#[bridge::export]
pub unsafe extern "system" fn NyuShowSurface(handle: u64, pixels: *const u32, size: *const [i32; 2], area: *const Rect, opaque: i32) -> u32 {
    {
        let mut state = state();
        let Some(window) = state.windows.get_mut(&handle) else {
            drop(state);
            return if IsWindow(handle) != 0 { ERROR_ACCESS_DENIED } else { ERROR_INVALID_WINDOW };
        };
        // Bei allen anderen läge das Bild über dem, was sie selbst zeichnen. Das kann der Kernel nicht mischen.
        if window.kernel == 0 || window.ex_style & WS_EX_NOREDIRECTIONBITMAP == 0 || window.layer.is_some() || window.shape.is_some() {
            return NOT_SUPPORTED;
        }
        if pixels.is_null() {
            return 0;
        }
        if window.picture.is_none() {
            if NyuSetWindowOpacity(window.kernel, 255, PER_PIXEL) != Status::SUCCESS {
                return NOT_SUPPORTED;
            }
            window.picture = Some(Picture { alpha: 255, ..Picture::default() });
        }
        let ([width, height], scale) = (*size, Scale::new(window.percent));
        let gone = width <= 0 || height <= 0;
        let (width, height) = if gone { (window.surface.width(), window.surface.height()) } else { (width, height) };
        let count = width as usize * height as usize;
        if !gone && opaque == 0 && scale.percent() == 100 && window.has(WS_VISIBLE) {
            present(window.kernel, &(*area).meet(&Rect::new(0, 0, width, height)), (width, height), scale, core::slice::from_raw_parts(pixels, count));
            return 0;
        }
        let whole = if gone { alloc::vec![0; count] } else {
            core::slice::from_raw_parts(pixels, count).iter().map(|&pixel| if opaque != 0 { pixel | 0xff00_0000 } else { pixel }).collect()
        };
        let picture = window.picture.get_or_insert_default();
        (picture.size, picture.scale, picture.pixels) = ((width, height), Scale::new(100), whole);
        if !window.has(WS_VISIBLE) {
            return 0;
        }
    }
    shown(handle);
    0
}

/// Macht ein Fenster zu Glas oder wieder zu einem gewöhnlichen. Das geht nur ohne Titelleiste, den Rahmen zeichnet der Kernel deckend.
/// Für `dwmapi`, liefert 0 oder einen Fehler.
#[bridge::export]
pub unsafe extern "system" fn NyuSetGlass(handle: u64, on: i32) -> u32 {
    let mut state = state();
    let Some(window) = state.windows.get_mut(&handle) else { return ERROR_INVALID_WINDOW };
    if window.is_child() || on != 0 && window.has(WS_CAPTION) {
        return NOT_SUPPORTED;
    }
    let on = on != 0;
    if window.glass == on {
        return 0;
    }
    let before = window.depth();
    window.glass = on;
    // Mit eigenen Bildern oder einer durchsichtigen Farbe gilt schon etwas anderes.
    if window.depth() != before && window.picture.is_none() && window.layer.is_none_or(|layer| layer.2 & 1 == 0) {
        let alpha = window.layer.filter(|layer| layer.2 & 2 != 0).map_or(255, |layer| layer.1);
        if done(NyuSetWindowOpacity(window.kernel, alpha.into(), window.depth())) == 0 {
            window.glass = !on;
            return NOT_SUPPORTED;
        }
        state.invalidate_tree(handle);
    }
    0
}

/// Mit `given` stammen die Punkte daraus, so fein wie der Bildschirm des Fensters, statt aus `source`.
unsafe fn update(handle: u64, new: &Update, given: Option<*const u32>) -> i32 {
    let (id, frame, client, known, scale) = match state().windows.get(&handle) {
        None => return fail(ERROR_INVALID_WINDOW),
        // Beides zusammen geht auch bei Windows nicht.
        Some(window) if window.ex_style & WS_EX_LAYERED == 0 || window.layer.is_some() => return fail(ERROR_INVALID_PARAMETER),
        Some(window) if window.is_child() || window.shape.is_some() => return fail(NOT_SUPPORTED),
        Some(window) => (window.kernel, window.frame, window.surface, window.picture.as_ref().map(|picture| picture.alpha), Scale::new(window.percent)),
    };
    let kind = new.flags & !SAME_SIZE;
    let blend = new.blend.as_ref().copied();
    if new.flags & !0xf != 0 || kind & ALPHA != 0 && blend.is_none_or(|blend| blend[0] != 0 || blend[1] != 0 || blend[3] > 1)
        || new.source == 0 && (!new.extent.is_null() || known.is_none() && kind != 0) {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let size = new.extent.as_ref().map_or((client.width(), client.height()), |size| (size.x, size.y));
    let resized = size != (client.width(), client.height());
    if resized && new.flags & SAME_SIZE != 0 {
        return fail(1462); // ERROR_INCORRECT_SIZE
    }
    let mut pixels = Vec::new();
    if new.source != 0 {
        if kind & (COLOR_KEY | ALPHA | OPAQUE) == 0 || size.0 <= 0 || size.1 <= 0 || i64::from(size.0) * i64::from(size.1) > 1 << 26 {
            return fail(ERROR_INVALID_PARAMETER);
        }
        let count = scale.to(size.0) as usize * scale.to(size.1) as usize;
        if pixels.try_reserve_exact(count).is_err() {
            return fail(8); // ERROR_NOT_ENOUGH_MEMORY
        }
        pixels.resize(count, 0u32);
        let start = new.start.as_ref().map_or((0, 0), |start| (start.x, start.y));
        match given {
            Some(given) => pixels.copy_from_slice(core::slice::from_raw_parts(given, count)),
            None => if NyuReadPixels(client::sign(new.source), &Rect::sized(start.0, start.1, size.0, size.1), scale.percent(), pixels.as_mut_ptr()) == 0 {
                return fail(ERROR_INVALID_PARAMETER);
            },
        }
        let own = kind & ALPHA != 0 && blend.is_some_and(|blend| blend[3] == 1);
        let key = (new.key & 0xff_ffff).swap_bytes() >> 8;
        for pixel in &mut pixels {
            if kind & COLOR_KEY != 0 && *pixel & 0xff_ffff == key {
                *pixel = 0;
            } else if !own {
                *pixel |= 0xff00_0000;
            }
        }
    }
    let alpha = match blend {
        Some(blend) if kind & ALPHA != 0 => blend[2],
        _ if new.source != 0 => 255,
        _ => known.unwrap_or(255),
    };
    if (new.source != 0 || known.is_some()) && known != Some(alpha) {
        if done(NyuSetWindowOpacity(id, alpha.into(), PER_PIXEL)) == 0 {
            return 0;
        }
        if let Some(window) = state().windows.get_mut(&handle) {
            window.picture.get_or_insert_default().alpha = alpha;
        }
    }
    let place = new.place.as_ref().map_or((frame.left, frame.top), |place| (place.x, place.y));
    if resized || place != (frame.left, frame.top) {
        let same = if resized { 0 } else { SWP_NOSIZE };
        if SetWindowPos(handle, 0, place.0, place.1, size.0, size.1, same | SWP_NOZORDER | SWP_NOACTIVATE) == 0 {
            return 0;
        }
    }
    if pixels.is_empty() {
        return 1;
    }
    let mut state = state();
    let Some(window) = state.windows.get_mut(&handle) else { return fail(ERROR_INVALID_WINDOW) };
    let all = Rect::new(0, 0, size.0, size.1);
    let Some(picture) = window.picture.as_mut() else { return fail(ERROR_INVALID_PARAMETER) };
    if window.style & WS_VISIBLE == 0 {
        (picture.size, picture.scale, picture.pixels) = (size, scale, pixels);
        return 1;
    }
    let area = new.changed.as_ref().filter(|_| !resized).map_or(all, |changed| changed.meet(&all));
    if area.is_empty() { 1 } else { present(id, &area, size, scale, &pixels) }
}
#[bridge::export]
pub unsafe extern "system" fn UpdateLayeredWindow(window: u64, screen: u64, place: *const Point, extent: *const Point, source: u64,
    start: *const Point, key: u32, blend: *const [u8; 4], flags: u32) -> i32 {
    update(window, &Update { size: size_of::<Update>() as u32, screen: screen as nt::Word, place, extent, source: source as nt::Word, start, key, blend, flags,
        changed: core::ptr::null() }, None)
}
#[bridge::export]
pub unsafe extern "system" fn UpdateLayeredWindowIndirect(window: u64, new: *const Update) -> i32 {
    match new.as_ref() {
        Some(new) if new.size == size_of::<Update>() as u32 => update(window, new, None),
        _ => fail(ERROR_INVALID_PARAMETER),
    }
}
/// Wie `UpdateLayeredWindow` mit Durchsichtigkeit je Punkt, aber die Punkte sind so fein wie der Bildschirm: `Scale::to` der Breite mal der Höhe.
#[bridge::export]
pub unsafe extern "system" fn NyuShowPixels(window: u64, area: *const Rect, pixels: *const u32) -> i32 {
    let area = area.read();
    let (place, extent, blend) = (Point { x: area.left, y: area.top }, Point { x: area.width(), y: area.height() }, [0u8, 0, 255, 1]);
    update(window, &Update { size: size_of::<Update>() as u32, screen: 0, place: &place, extent: &extent, source: 1, start: core::ptr::null(), key: 0, blend: &blend, flags: ALPHA,
        changed: core::ptr::null() }, Some(pixels))
}
