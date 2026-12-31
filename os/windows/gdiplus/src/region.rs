// SPDX-License-Identifier: GPL-2.0-or-later
//! Bereiche: Umrisse, vereinigt, geschnitten oder voneinander abgezogen. Ausgerechnet wird erst auf ganzen Punkten des Ziels.
use crate::{draw::Graphics, matrix::*, path::*, *};
use alloc::{rc::Rc, vec, vec::Vec};
use grafik::{Mask, Rect};

#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn CreateRectRgn(left: i32, top: i32, right: i32, bottom: i32) -> u64;
    fn ExtCreateRegion(transform: *const [f32; 6], size: u32, data: *const u8) -> u64;
    fn GetRegionData(region: u64, size: u32, target: *mut u8) -> u32;
}

#[derive(Clone, Default)]
pub enum Region {
    #[default]
    Everything,
    Nothing,
    Shape(Path),
    /// Was zwei Bereiche ergeben, `how` wie bei `join`
    Joined { how: i32, one: Rc<Region>, other: Rc<Region> },
}
/// Weiter reicht kein Bereich, den ein Programm als Rechtecke bekommt.
const FAR: i32 = 0x40_0000;
const SEEN: i32 = 4096;

impl Region {
    pub fn from_areas(areas: &[Rect]) -> Region {
        if areas.is_empty() {
            return Region::Nothing;
        }
        let mut path = Path::default();
        for area in areas {
            let corner = |x: i32, y: i32| at(x.into(), y.into());
            [(area.left, area.top), (area.right, area.top), (area.right, area.bottom), (area.left, area.bottom)].iter().for_each(|&(x, y)| _ = path.reach(corner(x, y)));
            path.close();
        }
        Region::Shape(path)
    }
    /// 0 ersetzt, 1 beide, 2 eins von beiden, 3 genau eins, 4 ohne das andere, 5 nur das andere
    pub fn join(&mut self, other: Region, how: i32) {
        let own = core::mem::take(self);
        *self = match (how, &own, &other) {
            (0, ..) | (1, Region::Everything, _) | (2, Region::Nothing, _) | (3, Region::Nothing, _) | (5, Region::Nothing, _) => other,
            (1, Region::Nothing, _) | (1, _, Region::Everything) | (2, Region::Everything, _) | (2..=4, _, Region::Nothing) => own,
            (1, _, Region::Nothing) | (4, Region::Nothing, _) | (4, _, Region::Everything) | (5, Region::Everything, _) | (5, _, Region::Nothing) => Region::Nothing,
            (2, _, Region::Everything) => Region::Everything,
            _ => Region::Joined { how, one: Rc::new(own), other: Rc::new(other) },
        };
    }
    pub fn mapped(&self, work: &dyn Fn(Point) -> Point) -> Region {
        match self {
            Region::Shape(path) => Region::Shape(path.mapped(work)),
            Region::Joined { how, one, other } => Region::Joined { how: *how, one: Rc::new(one.mapped(work)), other: Rc::new(other.mapped(work)) },
            _ => self.clone(),
        }
    }
    /// Welche Punkte dazugehören: 255 oder 0
    pub fn mask(&self, clip: &Rect) -> Mask {
        let size = (clip.width().max(0) * clip.height().max(0)) as usize;
        let full = |value: u8| Mask { bounds: *clip, cover: vec![value; size] };
        match self {
            Region::Everything => full(255),
            Region::Nothing => full(0),
            Region::Shape(path) => {
                let part = path.filled().mask(clip, path.even, false);
                if part.bounds == *clip {
                    return part;
                }
                let mut all = full(0);
                let width = clip.width() as usize;
                for y in part.bounds.top..part.bounds.bottom {
                    let start = (y - clip.top) as usize * width + (part.bounds.left - clip.left) as usize;
                    let row = part.row(y);
                    all.cover[start..start + row.len()].copy_from_slice(row);
                }
                all
            }
            Region::Joined { how, one, other } => {
                let (mut one, other) = (one.mask(clip), other.mask(clip));
                for (a, &b) in one.cover.iter_mut().zip(&other.cover) {
                    *a = match how {
                        1 => *a & b,
                        2 => *a | b,
                        3 => *a ^ b,
                        4 => *a & !b,
                        _ => !*a & b,
                    };
                }
                one
            }
        }
    }
    /// Rechteck, in das alles passt. `None`: unendlich
    pub fn reach(&self) -> Option<Rect> {
        match self {
            Region::Everything => None,
            Region::Nothing => Some(Rect::default()),
            Region::Shape(path) => {
                let [l, t, r, b] = path.bounds().unwrap_or_default().map(|value| value.clamp(-1e6, 1e6));
                Some(Rect::new(l as i32 - 1, t as i32 - 1, r as i32 + 2, b as i32 + 2))
            }
            Region::Joined { how, one, other } => match (how, one.reach(), other.reach()) {
                (1, Some(a), Some(b)) => Some(a.meet(&b)),
                (1, a, b) => a.or(b),
                (2 | 3, Some(a), Some(b)) => Some(a.join(&b)),
                (4, a, _) => a,
                (5, _, b) => b,
                _ => None,
            },
        }
    }
    /// Gleiche Zeilen untereinander werden ein Rechteck.
    pub fn areas(&self) -> Vec<Rect> {
        let Some(reach) = self.reach() else { return vec![Rect::new(-FAR, -FAR, FAR, FAR)] };
        let mask = self.mask(&reach.meet(&Rect::new(-SEEN, -SEEN, 2 * SEEN, 2 * SEEN)));
        areas(&mask)
    }
}
fn areas(mask: &Mask) -> Vec<Rect> {
    let (mut all, mut open): (Vec<Rect>, Vec<Rect>) = (Vec::new(), Vec::new());
    for y in mask.bounds.top..mask.bounds.bottom {
        let row = mask.row(y);
        let mut spans: Vec<Rect> = Vec::new();
        let mut x = 0;
        while x < row.len() {
            let length = row[x..].iter().take_while(|&&cover| cover > 0).count();
            if length > 0 {
                spans.push(Rect::sized(mask.bounds.left + x as i32, y, length as i32, 1));
            }
            x += length + 1;
        }
        let same = spans.len() == open.len() && spans.iter().zip(&open).all(|(a, b)| (a.left, a.right) == (b.left, b.right));
        if same {
            open.iter_mut().for_each(|area| area.bottom += 1);
        } else {
            all.append(&mut open);
            open = spans;
        }
    }
    all.append(&mut open);
    all
}
/// Bereich von GDI aus Rechtecken: ein Kopf aus acht Zahlen, dann die Rechtecke
unsafe fn to_gdi(areas: &[Rect]) -> u64 {
    if areas.is_empty() {
        return CreateRectRgn(0, 0, 0, 0);
    }
    let around = areas.iter().fold(areas[0], |all, area| all.join(area));
    let mut data = vec![32, 1, areas.len() as i32, 16 * areas.len() as i32, around.left, around.top, around.right, around.bottom];
    data.extend(areas.iter().flat_map(|area| [area.left, area.top, area.right, area.bottom]));
    ExtCreateRegion(core::ptr::null(), 4 * data.len() as u32, data.as_ptr().cast())
}
pub unsafe fn from_gdi(handle: u64) -> Option<Region> {
    let size = GetRegionData(handle, 0, core::ptr::null_mut());
    if size < 32 {
        return None;
    }
    let mut data = vec![0i32; size as usize / 4 + 1];
    if GetRegionData(handle, size, data.as_mut_ptr().cast()) == 0 {
        return None;
    }
    let count = (data[2].max(0) as usize).min((data.len() - 8) / 4);
    Some(Region::from_areas(&data[8..8 + 4 * count].chunks_exact(4).map(|p| Rect::new(p[0], p[1], p[2], p[3])).collect::<Vec<_>>()))
}

#[bridge::export]
pub unsafe extern "system" fn GdipCreateRegion(region: *mut u64) -> Status {
    if ready() { give(region, Region::Everything) } else { NOT_STARTED }
}
#[bridge::export]
pub unsafe extern "system" fn GdipCreateRegionPath(path: u64, region: *mut u64) -> Status {
    take::<Path>(path).map_or(INVALID, |path| give(region, Region::Shape(path.clone())))
}
fn block([x, y, width, height]: [f64; 4]) -> Option<Region> {
    let is_good = (x + y + width + height).is_finite();
    is_good.then(|| if width == 0.0 || height == 0.0 { Region::Nothing } else { Region::Shape(Path::rectangle(at(x, y), at(width, height))) })
}
#[bridge::export]
pub unsafe extern "system" fn GdipCreateRegionRect(area: *const [f32; 4], region: *mut u64) -> Status {
    area.as_ref().and_then(|area| block(area.map(f64::from))).map_or(INVALID, |new| give(region, new))
}
#[bridge::export]
pub unsafe extern "system" fn GdipCreateRegionRectI(area: *const [i32; 4], region: *mut u64) -> Status {
    area.as_ref().and_then(|area| block(area.map(f64::from))).map_or(INVALID, |new| give(region, new))
}
#[bridge::export]
pub unsafe extern "system" fn GdipCreateRegionHrgn(handle: u64, region: *mut u64) -> Status {
    from_gdi(handle).map_or(INVALID, |new| give(region, new))
}
#[bridge::export]
pub unsafe extern "system" fn GdipCloneRegion(region: u64, clone: *mut u64) -> Status {
    take::<Region>(region).map_or(INVALID, |region| give(clone, region.clone()))
}
#[bridge::export]
pub unsafe extern "system" fn GdipDeleteRegion(region: u64) -> Status {
    drop_of::<Region>(region)
}
#[bridge::export]
pub unsafe extern "system" fn GdipSetInfinite(region: u64) -> Status {
    take::<Region>(region).map_or(INVALID, |region| (*region = Region::Everything, OK).1)
}
#[bridge::export]
pub unsafe extern "system" fn GdipSetEmpty(region: u64) -> Status {
    take::<Region>(region).map_or(INVALID, |region| (*region = Region::Nothing, OK).1)
}
unsafe fn combine(region: u64, other: Option<Region>, how: i32) -> Status {
    let (Some(region), Some(other), 0..=5) = (take::<Region>(region), other, how) else { return INVALID };
    region.join(other, how);
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GdipCombineRegionRect(region: u64, area: *const [f32; 4], how: i32) -> Status {
    combine(region, area.as_ref().and_then(|area| block(area.map(f64::from))), how)
}
#[bridge::export]
pub unsafe extern "system" fn GdipCombineRegionRectI(region: u64, area: *const [i32; 4], how: i32) -> Status {
    combine(region, area.as_ref().and_then(|area| block(area.map(f64::from))), how)
}
#[bridge::export]
pub unsafe extern "system" fn GdipCombineRegionPath(region: u64, path: u64, how: i32) -> Status {
    combine(region, take::<Path>(path).map(|path| Region::Shape(path.clone())), how)
}
#[bridge::export]
pub unsafe extern "system" fn GdipCombineRegionRegion(region: u64, other: u64, how: i32) -> Status {
    let other = take::<Region>(other).map(|other| other.clone());
    combine(region, other, how)
}
#[bridge::export]
pub unsafe extern "system" fn GdipTranslateRegion(region: u64, x: f32, y: f32) -> Status {
    let Some(region) = take::<Region>(region).filter(|_| x.is_finite() && y.is_finite()) else { return INVALID };
    *region = region.mapped(&|point| point + at(x.into(), y.into()));
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GdipTranslateRegionI(region: u64, x: i32, y: i32) -> Status {
    GdipTranslateRegion(region, x as f32, y as f32)
}
#[bridge::export]
pub unsafe extern "system" fn GdipTransformRegion(region: u64, matrix: u64) -> Status {
    let (Some(region), Some(matrix)) = (take::<Region>(region), take::<Matrix>(matrix)) else { return INVALID };
    *region = region.mapped(&|point| matrix.apply(point));
    OK
}
/// So liegt er auf dem Ziel.
unsafe fn placed(region: u64, graphics: u64) -> Option<Region> {
    let (region, graphics) = (take::<Region>(region)?, take::<Graphics>(graphics)?);
    Some(region.mapped(&|point| graphics.place(point)))
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetRegionBounds(region: u64, graphics: u64, area: *mut [f32; 4]) -> Status {
    let (Some(shown), Some(region)) = (placed(region, graphics), take::<Region>(region)) else { return INVALID };
    // Ein einzelner Umriss behält seine Bruchteile.
    if let Region::Shape(path) = region {
        let [l, t, r, b] = path.bounds().unwrap_or_default();
        return put(area, [l, t, r - l, b - t].map(|value| value as f32));
    }
    let areas = shown.areas();
    let around = areas.first().map_or(Rect::default(), |&first| areas.iter().fold(first, |all, area| all.join(area)));
    let Some(graphics) = take::<Graphics>(graphics) else { return INVALID };
    put(area, graphics.back(&around))
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetRegionBoundsI(region: u64, graphics: u64, area: *mut [i32; 4]) -> Status {
    let mut exact = [0.0; 4];
    match GdipGetRegionBounds(region, graphics, &mut exact) {
        OK => put(area, exact.map(|value| round(value.into()))),
        status => status,
    }
}
#[bridge::export]
pub unsafe extern "system" fn GdipIsEmptyRegion(region: u64, graphics: u64, result: *mut i32) -> Status {
    placed(region, graphics).map_or(INVALID, |region| put(result, region.areas().is_empty().into()))
}
#[bridge::export]
pub unsafe extern "system" fn GdipIsInfiniteRegion(region: u64, graphics: u64, result: *mut i32) -> Status {
    placed(region, graphics).map_or(INVALID, |region| put(result, matches!(region, Region::Everything).into()))
}
#[bridge::export]
pub unsafe extern "system" fn GdipIsEqualRegion(region: u64, other: u64, graphics: u64, result: *mut i32) -> Status {
    let (Some(one), Some(other)) = (placed(region, graphics), placed(other, graphics)) else { return INVALID };
    put(result, (one.areas() == other.areas()).into())
}
#[bridge::export]
pub unsafe extern "system" fn GdipIsVisibleRegionPoint(region: u64, x: f32, y: f32, graphics: u64, result: *mut i32) -> Status {
    GdipIsVisibleRegionRect(region, x, y, 1.0, 1.0, graphics, result)
}
#[bridge::export]
pub unsafe extern "system" fn GdipIsVisibleRegionPointI(region: u64, x: i32, y: i32, graphics: u64, result: *mut i32) -> Status {
    GdipIsVisibleRegionPoint(region, x as f32, y as f32, graphics, result)
}
#[bridge::export]
pub unsafe extern "system" fn GdipIsVisibleRegionRect(region: u64, x: f32, y: f32, width: f32, height: f32, graphics: u64, result: *mut i32) -> Status {
    let Some(region) = take::<Region>(region).filter(|_| is_good(&[x, y, width, height])) else { return INVALID };
    let place = |point: Point| take::<Graphics>(graphics).map_or(point, |graphics| graphics.place(point) - graphics.offset());
    let shift = at(0.5, 0.5);
    let (from, to) = (place(at(x.into(), y.into())), place(at(f64::from(x + width), f64::from(y + height))));
    let area = Rect::new(round(from.x), round(from.y), round(to.x).max(round(from.x) + 1), round(to.y).max(round(from.y) + 1));
    let area = area.meet(&Rect::new(-SEEN, -SEEN, 2 * SEEN, 2 * SEEN));
    put(result, (width > 0.0 && height > 0.0 && region.mapped(&|point| place(point) + shift).mask(&area).cover.iter().any(|&cover| cover > 0)).into())
}
#[bridge::export]
pub unsafe extern "system" fn GdipIsVisibleRegionRectI(region: u64, x: i32, y: i32, width: i32, height: i32, graphics: u64, result: *mut i32) -> Status {
    GdipIsVisibleRegionRect(region, x as f32, y as f32, width as f32, height as f32, graphics, result)
}
/// Bereiche von GDI bestehen aus ganzen Punkten. Unendlich ist dort 0.
#[bridge::export]
pub unsafe extern "system" fn GdipGetRegionHRgn(region: u64, graphics: u64, handle: *mut u64) -> Status {
    let shown = if graphics == 0 { take::<Region>(region).map(|region| region.mapped(&|point| point + at(0.5, 0.5))) } else { placed(region, graphics) };
    let Some(shown) = shown.filter(|_| !handle.is_null()) else { return INVALID };
    handle.write(if matches!(shown, Region::Everything) { 0 } else { to_gdi(&shown.areas()) });
    OK
}
unsafe fn scans(region: u64, matrix: u64) -> Option<Vec<Rect>> {
    let (region, matrix) = (take::<Region>(region)?, take::<Matrix>(matrix)?);
    Some(region.mapped(&|point| matrix.apply(point) + at(0.5, 0.5)).areas())
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetRegionScansCount(region: u64, count: *mut u32, matrix: u64) -> Status {
    scans(region, matrix).map_or(INVALID, |areas| put(count, areas.len() as u32))
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetRegionScans(region: u64, list: *mut [f32; 4], count: *mut i32, matrix: u64) -> Status {
    let Some(areas) = scans(region, matrix) else { return INVALID };
    if !list.is_null() {
        areas.iter().enumerate().for_each(|(i, area)| list.add(i).write_unaligned([area.left, area.top, area.width(), area.height()].map(|value| value as f32)));
    }
    put(count, areas.len() as i32)
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetRegionScansI(region: u64, list: *mut [i32; 4], count: *mut i32, matrix: u64) -> Status {
    let Some(areas) = scans(region, matrix) else { return INVALID };
    if !list.is_null() {
        areas.iter().enumerate().for_each(|(i, area)| list.add(i).write_unaligned([area.left, area.top, area.width(), area.height()]));
    }
    put(count, areas.len() as i32)
}
// Bereiche als Daten für Dateien
refused! { GdipCreateRegionRgnData(3) GdipGetRegionDataSize(2) GdipGetRegionData(4) }
