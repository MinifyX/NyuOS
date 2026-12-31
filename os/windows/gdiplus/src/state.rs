// SPDX-License-Identifier: GPL-2.0-or-later
//! Einstellungen einer Zeichenfläche: Güte, Verzerrung, Ausschnitt, merken und zurücknehmen
use crate::{draw::*, matrix::*, path::*, region::*, *};
use grafik::Rect;

macro_rules! settings {
    ($($field:ident $kind:ty: $good:pat => $set:ident $get:ident;)*) => { $(
        #[bridge::export]
        pub unsafe extern "system" fn $set(graphics: u64, value: $kind) -> Status {
            #[allow(unreachable_patterns, clippy::match_like_matches_macro)]
            let is_good = match value { $good => true, _ => false };
            let Some(graphics) = take::<Graphics>(graphics).filter(|_| is_good) else { return INVALID };
            graphics.state.$field = value;
            OK
        }
        #[bridge::export]
        pub unsafe extern "system" fn $get(graphics: u64, value: *mut $kind) -> Status {
            take::<Graphics>(graphics).map_or(INVALID, |graphics| put(value, graphics.state.$field))
        }
    )* };
}
settings! {
    smoothing i32: 0..=5 => GdipSetSmoothingMode GdipGetSmoothingMode;
    offset i32: 0..=4 => GdipSetPixelOffsetMode GdipGetPixelOffsetMode;
    // 1 ersetzt, was schon da ist. Unbekannte Werte nimmt auch Windows an.
    mode i32: _ => GdipSetCompositingMode GdipGetCompositingMode;
    // Gemischt wird immer gleich gut.
    quality i32: _ => GdipSetCompositingQuality GdipGetCompositingQuality;
    // 5 nimmt den nächsten Punkt, alle anderen mitteln zwischen den vier nächsten.
    zoom i32: 0..=7 => GdipSetInterpolationMode GdipGetInterpolationMode;
    // Die Kanten sind immer weich, der Wunsch ändert daran nichts.
    hint i32: 0..=5 => GdipSetTextRenderingHint GdipGetTextRenderingHint;
    contrast u32: 0..=12 => GdipSetTextContrast GdipGetTextContrast;
    unit i32: 1..=6 => GdipSetPageUnit GdipGetPageUnit;
}
#[bridge::export]
pub unsafe extern "system" fn GdipSetPageScale(graphics: u64, scale: f32) -> Status {
    let Some(graphics) = take::<Graphics>(graphics).filter(|_| scale.is_finite() && scale > 0.0) else { return INVALID };
    graphics.state.page = scale;
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetPageScale(graphics: u64, scale: *mut f32) -> Status {
    take::<Graphics>(graphics).map_or(INVALID, |graphics| put(scale, graphics.state.page))
}
#[bridge::export]
pub unsafe extern "system" fn GdipSetRenderingOrigin(graphics: u64, x: i32, y: i32) -> Status {
    take::<Graphics>(graphics).map_or(INVALID, |graphics| (graphics.state.origin = [x, y], OK).1)
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetRenderingOrigin(graphics: u64, x: *mut i32, y: *mut i32) -> Status {
    let Some(graphics) = take::<Graphics>(graphics).filter(|_| !y.is_null()) else { return INVALID };
    y.write(graphics.state.origin[1]);
    put(x, graphics.state.origin[0])
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetDpiX(graphics: u64, result: *mut f32) -> Status {
    take::<Graphics>(graphics).map_or(INVALID, |graphics| put(result, graphics.density()[0]))
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetDpiY(graphics: u64, result: *mut f32) -> Status {
    take::<Graphics>(graphics).map_or(INVALID, |graphics| put(result, graphics.density()[1]))
}
/// Jeder Bildschirm zeigt alle Farben.
#[bridge::export]
pub unsafe extern "system" fn GdipGetNearestColor(graphics: u64, color: *mut u32) -> Status {
    if graphics == 0 || color.is_null() { INVALID } else { OK }
}
/// Gemalt wird immer sofort.
#[bridge::export]
pub unsafe extern "system" fn GdipFlush(graphics: u64, _how: i32) -> Status {
    if graphics == 0 { INVALID } else { OK }
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetDC(graphics: u64, dc: *mut u64) -> Status {
    let Some(graphics) = take::<Graphics>(graphics).filter(|_| !dc.is_null()) else { return INVALID };
    match graphics.lend() {
        Ok(new) => put(dc, new),
        Err(status) => status,
    }
}
#[bridge::export]
pub unsafe extern "system" fn GdipReleaseDC(graphics: u64, dc: u64) -> Status {
    let Some(graphics) = take::<Graphics>(graphics) else { return INVALID };
    if graphics.take_back() == Some(dc) { OK } else { INVALID }
}

// ---- merken und zurücknehmen ----
#[bridge::export]
pub unsafe extern "system" fn GdipSaveGraphics(graphics: u64, number: *mut u32) -> Status {
    let Some(graphics) = take::<Graphics>(graphics).filter(|_| !number.is_null()) else { return INVALID };
    put(number, graphics.save())
}
#[bridge::export]
pub unsafe extern "system" fn GdipRestoreGraphics(graphics: u64, number: u32) -> Status {
    take::<Graphics>(graphics).map_or(INVALID, |graphics| (graphics.restore(number), OK).1)
}
#[bridge::export]
pub unsafe extern "system" fn GdipBeginContainer2(graphics: u64, number: *mut u32) -> Status {
    let Some(graphics) = take::<Graphics>(graphics).filter(|_| !number.is_null()) else { return INVALID };
    put(number, graphics.enclose(Matrix::NONE))
}
unsafe fn enclose(graphics: u64, to: Option<[f64; 4]>, from: Option<[f64; 4]>, unit: i32, number: *mut u32) -> Status {
    let (Some(graphics), Some([x, y, width, height]), Some(from)) = (take::<Graphics>(graphics), to, from) else { return INVALID };
    let (Some(scale), false) = (draw::unit(unit).filter(|_| unit >= 2), number.is_null()) else { return INVALID };
    let from = from.map(|value| value * scale);
    let Some(inside) = Matrix::between(from, [at(x, y), at(x + width, y), at(x, y + height)]) else { return INVALID };
    put(number, graphics.enclose(inside))
}
#[bridge::export]
pub unsafe extern "system" fn GdipBeginContainer(graphics: u64, to: *const [f32; 4], from: *const [f32; 4], unit: i32, number: *mut u32) -> Status {
    enclose(graphics, to.as_ref().map(|to| to.map(f64::from)), from.as_ref().map(|from| from.map(f64::from)), unit, number)
}
#[bridge::export]
pub unsafe extern "system" fn GdipBeginContainerI(graphics: u64, to: *const [i32; 4], from: *const [i32; 4], unit: i32, number: *mut u32) -> Status {
    enclose(graphics, to.as_ref().map(|to| to.map(f64::from)), from.as_ref().map(|from| from.map(f64::from)), unit, number)
}
#[bridge::export]
pub unsafe extern "system" fn GdipEndContainer(graphics: u64, number: u32) -> Status {
    GdipRestoreGraphics(graphics, number)
}

// ---- Verzerrung ----
#[bridge::export]
pub unsafe extern "system" fn GdipSetWorldTransform(graphics: u64, matrix: u64) -> Status {
    let (Some(graphics), Some(matrix)) = (take::<Graphics>(graphics), take::<Matrix>(matrix)) else { return INVALID };
    if matrix.inverse().is_none() {
        return INVALID;
    }
    graphics.state.world = *matrix;
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetWorldTransform(graphics: u64, matrix: u64) -> Status {
    let (Some(graphics), Some(matrix)) = (take::<Graphics>(graphics), take::<Matrix>(matrix)) else { return INVALID };
    *matrix = graphics.state.world;
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GdipResetWorldTransform(graphics: u64) -> Status {
    take::<Graphics>(graphics).map_or(INVALID, |graphics| (graphics.state.world = Matrix::NONE, OK).1)
}
#[bridge::export]
pub unsafe extern "system" fn GdipMultiplyWorldTransform(graphics: u64, matrix: u64, order: i32) -> Status {
    let (Some(graphics), Some(matrix)) = (take::<Graphics>(graphics), take::<Matrix>(matrix)) else { return INVALID };
    if matrix.inverse().is_none() { INVALID } else { graphics.state.world.join(matrix, order) }
}
#[bridge::export]
pub unsafe extern "system" fn GdipTranslateWorldTransform(graphics: u64, x: f32, y: f32, order: i32) -> Status {
    take::<Graphics>(graphics).map_or(INVALID, |graphics| graphics.state.world.join(&Matrix::moved(x, y), order))
}
#[bridge::export]
pub unsafe extern "system" fn GdipScaleWorldTransform(graphics: u64, x: f32, y: f32, order: i32) -> Status {
    let Some(graphics) = take::<Graphics>(graphics).filter(|_| x != 0.0 && y != 0.0) else { return INVALID };
    graphics.state.world.join(&Matrix::scaled(x, y), order)
}
#[bridge::export]
pub unsafe extern "system" fn GdipRotateWorldTransform(graphics: u64, angle: f32, order: i32) -> Status {
    let Some(graphics) = take::<Graphics>(graphics).filter(|_| angle.is_finite()) else { return INVALID };
    graphics.state.world.join(&Matrix::turned(angle), order)
}
/// 0 die Zahlen des Programms, 1 die Seite, 2 Punkte auf dem Ziel
unsafe fn change<T: Value>(graphics: u64, to: i32, from: i32, points: *mut [T; 2], count: i32) -> Status {
    let (Some(graphics), 0..=2, 0..=2) = (take::<Graphics>(graphics), to, from) else { return INVALID };
    let up_to = |space: i32| match space {
        0 => graphics.whole(),
        1 => graphics.state.world.inverse().map_or(Matrix::NONE, |back| back.then(&graphics.whole())),
        _ => Matrix::NONE,
    };
    let Some(back) = up_to(to).inverse() else { return INVALID };
    let way = up_to(from).then(&back);
    convert(points, count, |point| way.apply(point))
}
#[bridge::export]
pub unsafe extern "system" fn GdipTransformPoints(graphics: u64, to: i32, from: i32, points: *mut [f32; 2], count: i32) -> Status {
    change(graphics, to, from, points, count)
}
#[bridge::export]
pub unsafe extern "system" fn GdipTransformPointsI(graphics: u64, to: i32, from: i32, points: *mut [i32; 2], count: i32) -> Status {
    change(graphics, to, from, points, count)
}

// ---- Ausschnitt ----
unsafe fn clip(graphics: u64, new: Option<Region>, how: i32) -> Status {
    let (Some(graphics), Some(new), 0..=5) = (take::<Graphics>(graphics), new, how) else { return INVALID };
    let new = new.mapped(&|point| graphics.place(point));
    graphics.state.clip.join(new, how);
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GdipSetClipRect(graphics: u64, x: f32, y: f32, width: f32, height: f32, how: i32) -> Status {
    if !is_good(&[x, y, width, height]) {
        return INVALID;
    }
    let area = if width == 0.0 || height == 0.0 { Region::Nothing } else { Region::Shape(Path::rectangle(at(x.into(), y.into()), at(width.into(), height.into()))) };
    clip(graphics, Some(area), how)
}
#[bridge::export]
pub unsafe extern "system" fn GdipSetClipRectI(graphics: u64, x: i32, y: i32, width: i32, height: i32, how: i32) -> Status {
    GdipSetClipRect(graphics, x as f32, y as f32, width as f32, height as f32, how)
}
#[bridge::export]
pub unsafe extern "system" fn GdipSetClipPath(graphics: u64, path: u64, how: i32) -> Status {
    clip(graphics, take::<Path>(path).map(|path| Region::Shape(path.clone())), how)
}
#[bridge::export]
pub unsafe extern "system" fn GdipSetClipRegion(graphics: u64, region: u64, how: i32) -> Status {
    clip(graphics, take::<Region>(region).map(|region| region.clone()), how)
}
#[bridge::export]
pub unsafe extern "system" fn GdipSetClipGraphics(graphics: u64, other: u64, how: i32) -> Status {
    let (Some(other), Some(graphics), 0..=5) = (take::<Graphics>(other).map(|other| other.state.clip.clone()), take::<Graphics>(graphics), how) else { return INVALID };
    graphics.state.clip.join(other, how);
    OK
}
/// Bereiche von GDI zählen immer in Punkten des Ziels.
#[bridge::export]
pub unsafe extern "system" fn GdipSetClipHrgn(graphics: u64, handle: u64, how: i32) -> Status {
    let (Some(graphics), Some(new), 0..=5) = (take::<Graphics>(graphics), from_gdi(handle), how) else { return INVALID };
    graphics.state.clip.join(new, how);
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GdipResetClip(graphics: u64) -> Status {
    take::<Graphics>(graphics).map_or(INVALID, |graphics| (graphics.state.clip = Region::Everything, OK).1)
}
#[bridge::export]
pub unsafe extern "system" fn GdipTranslateClip(graphics: u64, x: f32, y: f32) -> Status {
    let Some(graphics) = take::<Graphics>(graphics).filter(|_| is_good(&[x, y])) else { return INVALID };
    let way = graphics.whole().turn(at(x.into(), y.into()));
    graphics.state.clip = graphics.state.clip.mapped(&|point| point + way);
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GdipTranslateClipI(graphics: u64, x: i32, y: i32) -> Status {
    GdipTranslateClip(graphics, x as f32, y as f32)
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetClip(graphics: u64, region: u64) -> Status {
    let (Some(graphics), Some(region)) = (take::<Graphics>(graphics), take::<Region>(region)) else { return INVALID };
    let (offset, back) = (graphics.offset(), graphics.whole().inverse().unwrap_or(Matrix::NONE));
    *region = graphics.state.clip.mapped(&|point| back.apply(point - offset));
    OK
}
/// So groß meldet Windows einen Bereich ohne Grenzen.
const ENDLESS: [f32; 4] = [-4_194_304.0, -4_194_304.0, 8_388_608.0, 8_388_608.0];
unsafe fn around(graphics: &Graphics, region: &Region) -> [f32; 4] {
    if matches!(region, Region::Everything) {
        return ENDLESS;
    }
    let areas = region.areas();
    let area = areas.first().map_or(Rect::default(), |&first| areas.iter().fold(first, |all, area| all.join(area)));
    if area.is_empty() { [0.0; 4] } else { graphics.back(&area) }
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetClipBounds(graphics: u64, area: *mut [f32; 4]) -> Status {
    take::<Graphics>(graphics).map_or(INVALID, |graphics| put(area, around(graphics, &graphics.state.clip)))
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetClipBoundsI(graphics: u64, area: *mut [i32; 4]) -> Status {
    take::<Graphics>(graphics).map_or(INVALID, |graphics| put(area, around(graphics, &graphics.state.clip).map(|value| round(value.into()))))
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetVisibleClipBounds(graphics: u64, area: *mut [f32; 4]) -> Status {
    take::<Graphics>(graphics).map_or(INVALID, |graphics| put(area, around(graphics, &graphics.visible())))
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetVisibleClipBoundsI(graphics: u64, area: *mut [i32; 4]) -> Status {
    take::<Graphics>(graphics).map_or(INVALID, |graphics| put(area, around(graphics, &graphics.visible()).map(|value| round(value.into()))))
}
#[bridge::export]
pub unsafe extern "system" fn GdipIsClipEmpty(graphics: u64, result: *mut i32) -> Status {
    take::<Graphics>(graphics).map_or(INVALID, |graphics| put(result, graphics.state.clip.areas().is_empty().into()))
}
#[bridge::export]
pub unsafe extern "system" fn GdipIsVisibleClipEmpty(graphics: u64, result: *mut i32) -> Status {
    take::<Graphics>(graphics).map_or(INVALID, |graphics| put(result, graphics.visible().areas().is_empty().into()))
}
#[bridge::export]
pub unsafe extern "system" fn GdipIsVisibleRect(graphics: u64, x: f32, y: f32, width: f32, height: f32, result: *mut i32) -> Status {
    let Some(graphics) = take::<Graphics>(graphics).filter(|_| is_good(&[x, y, width, height])) else { return INVALID };
    let whole = graphics.whole();
    let (from, to) = (whole.apply(at(x.into(), y.into())), whole.apply(at(f64::from(x + width), f64::from(y + height))));
    let area = Rect::new(round(from.x), round(from.y), round(to.x), round(to.y)).meet(&graphics.bounds());
    let is_seen = !area.is_empty() && graphics.visible().mask(&area).cover.iter().any(|&cover| cover > 0);
    put(result, is_seen.into())
}
#[bridge::export]
pub unsafe extern "system" fn GdipIsVisibleRectI(graphics: u64, x: i32, y: i32, width: i32, height: i32, result: *mut i32) -> Status {
    GdipIsVisibleRect(graphics, x as f32, y as f32, width as f32, height as f32, result)
}
#[bridge::export]
pub unsafe extern "system" fn GdipIsVisiblePoint(graphics: u64, x: f32, y: f32, result: *mut i32) -> Status {
    let Some(graphics) = take::<Graphics>(graphics).filter(|_| is_good(&[x, y])) else { return INVALID };
    let point = graphics.whole().apply(at(x.into(), y.into()));
    let area = Rect::sized(round(point.x), round(point.y), 1, 1).meet(&graphics.bounds());
    let is_seen = !area.is_empty() && graphics.visible().mask(&area).cover.iter().any(|&cover| cover > 0);
    put(result, is_seen.into())
}
#[bridge::export]
pub unsafe extern "system" fn GdipIsVisiblePointI(graphics: u64, x: i32, y: i32, result: *mut i32) -> Status {
    GdipIsVisiblePoint(graphics, x as f32, y as f32, result)
}
