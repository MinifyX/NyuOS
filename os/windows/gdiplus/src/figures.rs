// SPDX-License-Identifier: GPL-2.0-or-later
//! Umrisse aus Punkten bauen und wieder als Punkte ausgeben
use crate::{draw::Graphics, matrix::*, path::*, pen::Pen, *};
use alloc::{vec, vec::Vec};
use grafik::Rect;

const START: u8 = 0;
const LINE: u8 = 1;
const CURVE: u8 = 3;
const KIND: u8 = 7;
const CLOSED: u8 = 0x80;

impl Path {
    /// Alle Punkte und was jeder bedeutet
    pub fn listed(&self) -> (Vec<Point>, Vec<u8>) {
        let (mut points, mut kinds) = (Vec::new(), Vec::new());
        for figure in &self.figures {
            points.push(figure.start);
            kinds.push(START);
            for part in &figure.parts {
                match part {
                    Part::Line(end) => (points.push(*end), kinds.push(LINE)).1,
                    Part::Curve(three) => (points.extend(three), kinds.extend([CURVE; 3])).1,
                }
            }
            if figure.closed {
                *kinds.last_mut().unwrap() |= CLOSED;
            }
        }
        (points, kinds)
    }
    pub fn from_list(points: &[Point], kinds: &[u8], even: bool) -> Option<Path> {
        let mut path = Path { even, ..Path::default() };
        let mut at = 0;
        while at < points.len() {
            let kind = kinds[at] & KIND;
            match kind {
                START => path.figures.push(Figure { start: points[at], parts: Vec::new(), closed: false }),
                LINE => path.figures.last_mut().filter(|figure| !figure.closed)?.parts.push(Part::Line(points[at])),
                CURVE => {
                    let three = points.get(at..at + 3).filter(|_| kinds[at..at + 3].iter().all(|kind| kind & KIND == CURVE))?;
                    path.figures.last_mut().filter(|figure| !figure.closed)?.parts.push(Part::Curve([three[0], three[1], three[2]]));
                    at += 2;
                }
                _ => return None,
            }
            if kinds[at] & CLOSED != 0 {
                path.close();
            }
            at += 1;
        }
        Some(path)
    }
    /// Hängt einen anderen Umriss an. `joined` verbindet seinen Anfang mit dem offenen Ende.
    fn append(&mut self, other: &Path, joined: bool) {
        for (i, figure) in other.figures.iter().enumerate() {
            if i > 0 || !joined {
                self.cut = true;
            }
            let own = self.reach(figure.start);
            own.parts.extend(&figure.parts);
            own.closed = figure.closed;
        }
    }
    pub fn lines(points: &[Point], closed: bool) -> Path {
        let mut path = Path::default();
        points.iter().for_each(|&point| _ = path.reach(point));
        if closed {
            path.close();
        }
        path
    }
    pub fn pie(corner: Point, size: Point, start: f64, sweep: f64) -> Path {
        let mut path = Path::default();
        path.reach(corner + size * 0.5);
        path.arc(corner, size, start, sweep);
        path.close();
        path
    }
    /// Weiche Linie durch alle Punkte, von Stück `from` an `count` Stücke
    pub fn curved(points: &[Point], tension: f64, closed: bool, from: usize, count: usize) -> Path {
        let all = points.len();
        let slope = |i: usize| {
            let (before, after) = if closed { ((i + all - 1) % all, (i + 1) % all) } else { (i.saturating_sub(1), (i + 1).min(all - 1)) };
            (points[after] - points[before]) * (tension / 3.0)
        };
        let mut path = Path::default();
        for i in from..from + count {
            let next = (i + 1) % all;
            path.reach(points[i]).parts.push(Part::Curve([points[i] + slope(i), points[next] - slope(next), points[next]]));
        }
        if closed {
            path.close();
        }
        path
    }
    pub fn beziers(points: &[Point]) -> Option<Path> {
        if points.len() < 4 || points.len() % 3 != 1 {
            return None;
        }
        let mut path = Path::default();
        path.reach(points[0]).parts.extend(points[1..].chunks_exact(3).map(|three| Part::Curve([three[0], three[1], three[2]])));
        Some(path)
    }
    fn flat(&self) -> Path {
        let figures = self.figures.iter().map(|figure| {
            let points = figure.points();
            Figure { start: points[0], parts: points[1..].iter().map(|&point| Part::Line(point)).collect(), closed: figure.closed }
        });
        Path { figures: figures.collect(), even: self.even, cut: self.cut }
    }
}
unsafe fn area<T: Value>([x, y, width, height]: [T; 4]) -> Option<(Point, Point)> {
    let [x, y, width, height] = [x, y, width, height].map(T::wide);
    (x + y + width + height).is_finite().then(|| (at(x, y), at(width, height)))
}
unsafe fn add(path: u64, new: Option<Path>, joined: bool) -> Status {
    let (Some(path), Some(new)) = (take::<Path>(path), new) else { return INVALID };
    path.append(&new, joined);
    OK
}
/// Jede Form gibt es mit Kommazahlen und mit ganzen.
macro_rules! forms {
    ($($float:ident $whole:ident($($name:ident: $kind:ident),*) => $joined:literal $work:expr;)*) => { $(
        forms!(@one $float f32 ($($name: $kind),*) $joined $work);
        forms!(@one $whole i32 ($($name: $kind),*) $joined $work);
    )* };
    (@one $export:ident $number:ident ($($name:ident: $kind:ident),*) $joined:literal $work:expr) => {
        #[bridge::export]
        pub unsafe extern "system" fn $export(path: u64, $($name: forms!(@kind $kind $number)),*) -> Status {
            let build = || -> Option<Path> { $work };
            add(path, build(), $joined)
        }
    };
    (@kind value $number:ident) => { $number };
    (@kind points $number:ident) => { *const [$number; 2] };
    (@kind areas $number:ident) => { *const [$number; 4] };
    (@kind real $number:ident) => { f32 };
    (@kind count $number:ident) => { i32 };
}
forms! {
    GdipAddPathLine2 GdipAddPathLine2I(list: points, count: count) => true Some(Path::lines(&points(list, count)?, false));
    GdipAddPathBeziers GdipAddPathBeziersI(list: points, count: count) => true Path::beziers(&points(list, count)?);
    GdipAddPathPolygon GdipAddPathPolygonI(list: points, count: count) => false Some(Path::lines(&points(list, count).filter(|all| all.len() > 2)?, true));
    GdipAddPathCurve GdipAddPathCurveI(list: points, count: count) => true curve(points(list, count)?, 0.5, false);
    GdipAddPathCurve2 GdipAddPathCurve2I(list: points, count: count, tension: real) => true curve(points(list, count)?, tension, false);
    GdipAddPathCurve3 GdipAddPathCurve3I(list: points, count: count, from: count, parts: count, tension: real) => true some_of_curve(points(list, count)?, tension, from, parts);
    GdipAddPathClosedCurve GdipAddPathClosedCurveI(list: points, count: count) => false curve(points(list, count)?, 0.5, true);
    GdipAddPathClosedCurve2 GdipAddPathClosedCurve2I(list: points, count: count, tension: real) => false curve(points(list, count)?, tension, true);
    GdipAddPathRectangle GdipAddPathRectangleI(x: value, y: value, width: value, height: value) => false
        area([x, y, width, height]).map(|(corner, size)| if size.x == 0.0 || size.y == 0.0 { Path::default() } else { Path::rectangle(corner, size) });
    GdipAddPathRectangles GdipAddPathRectanglesI(list: areas, count: count) => false rectangles(list, count);
    GdipAddPathEllipse GdipAddPathEllipseI(x: value, y: value, width: value, height: value) => false area([x, y, width, height]).map(|(corner, size)| Path::ellipse(corner, size));
    GdipAddPathPie GdipAddPathPieI(x: value, y: value, width: value, height: value, start: real, sweep: real) => false
        area([x, y, width, height]).filter(|_| start.is_finite() && sweep.is_finite()).map(|(corner, size)| Path::pie(corner, size, start.into(), sweep.into()));
}
pub fn curve(points: Vec<Point>, tension: f32, closed: bool) -> Option<Path> {
    let least = if closed { 3 } else { 2 };
    (points.len() >= least && tension.is_finite()).then(|| Path::curved(&points, tension.into(), closed, 0, if closed { points.len() } else { points.len() - 1 }))
}
pub fn some_of_curve(points: Vec<Point>, tension: f32, from: i32, parts: i32) -> Option<Path> {
    let (from, parts) = (usize::try_from(from).ok()?, usize::try_from(parts).ok().filter(|&parts| parts > 0)?);
    (tension.is_finite() && from.checked_add(parts)? < points.len()).then(|| Path::curved(&points, tension.into(), false, from, parts))
}
pub unsafe fn rectangles<T: Value>(list: *const [T; 4], count: i32) -> Option<Path> {
    if list.is_null() || count <= 0 {
        return None;
    }
    let mut path = Path::default();
    for i in 0..count as usize {
        let (corner, size) = area(list.add(i).read_unaligned())?;
        path.append(&Path::rectangle(corner, size), false);
    }
    Some(path)
}
#[bridge::export]
pub unsafe extern "system" fn GdipAddPathBezierI(path: u64, x1: i32, y1: i32, x2: i32, y2: i32, x3: i32, y3: i32, x4: i32, y4: i32) -> Status {
    path::GdipAddPathBezier(path, x1 as f32, y1 as f32, x2 as f32, y2 as f32, x3 as f32, y3 as f32, x4 as f32, y4 as f32)
}
#[bridge::export]
pub unsafe extern "system" fn GdipAddPathPath(path: u64, other: u64, joined: i32) -> Status {
    let other = take::<Path>(other).map(|other| other.clone());
    add(path, other, joined != 0)
}
#[bridge::export]
pub unsafe extern "system" fn GdipCreatePath2(list: *const [f32; 2], kinds: *const u8, count: i32, mode: i32, path: *mut u64) -> Status {
    from_lists(points(list, count), kinds, mode, path)
}
#[bridge::export]
pub unsafe extern "system" fn GdipCreatePath2I(list: *const [i32; 2], kinds: *const u8, count: i32, mode: i32, path: *mut u64) -> Status {
    from_lists(points(list, count), kinds, mode, path)
}
unsafe fn from_lists(points: Option<Vec<Point>>, kinds: *const u8, mode: i32, path: *mut u64) -> Status {
    let Some(points) = points.filter(|_| !kinds.is_null()) else { return INVALID };
    let kinds = core::slice::from_raw_parts(kinds, points.len());
    Path::from_list(&points, kinds, mode == 0).map_or(INVALID, |new| give(path, new))
}
#[bridge::export]
pub unsafe extern "system" fn GdipClonePath(path: u64, clone: *mut u64) -> Status {
    take::<Path>(path).map_or(INVALID, |path| give(clone, path.clone()))
}
#[bridge::export]
pub unsafe extern "system" fn GdipStartPathFigure(path: u64) -> Status {
    take::<Path>(path).map_or(INVALID, |path| (path.cut = true, OK).1)
}
#[bridge::export]
pub unsafe extern "system" fn GdipClosePathFigures(path: u64) -> Status {
    let Some(path) = take::<Path>(path) else { return INVALID };
    path.figures.iter_mut().for_each(|figure| figure.closed = true);
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GdipSetPathFillMode(path: u64, mode: i32) -> Status {
    let Some(path) = take::<Path>(path).filter(|_| (0..=1).contains(&mode)) else { return INVALID };
    path.even = mode == 0;
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetPathFillMode(path: u64, mode: *mut i32) -> Status {
    take::<Path>(path).map_or(INVALID, |path| put(mode, (!path.even).into()))
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetPointCount(path: u64, count: *mut i32) -> Status {
    take::<Path>(path).map_or(INVALID, |path| put(count, path.listed().0.len() as i32))
}
unsafe fn write_points<T: Value>(path: u64, list: *mut [T; 2], count: i32) -> Status {
    let Some(path) = take::<Path>(path).filter(|_| !list.is_null() && count > 0) else { return INVALID };
    let (points, _) = path.listed();
    if points.len() > count as usize {
        return 5; // Der Platz reicht nicht.
    }
    points.iter().enumerate().for_each(|(i, point)| list.add(i).write_unaligned([T::from_wide(point.x), T::from_wide(point.y)]));
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetPathPoints(path: u64, list: *mut [f32; 2], count: i32) -> Status {
    write_points(path, list, count)
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetPathPointsI(path: u64, list: *mut [i32; 2], count: i32) -> Status {
    write_points(path, list, count)
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetPathTypes(path: u64, kinds: *mut u8, count: i32) -> Status {
    let Some(path) = take::<Path>(path).filter(|_| !kinds.is_null() && count > 0) else { return INVALID };
    let (_, all) = path.listed();
    if all.len() > count as usize {
        return 5;
    }
    kinds.copy_from_nonoverlapping(all.as_ptr(), all.len());
    OK
}
/// GpPathData: Anzahl, dann die beiden Listen
#[repr(C)]
pub struct PathData {
    count: i32,
    points: nt::Word,
    kinds: nt::Word,
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetPathData(path: u64, data: *mut PathData) -> Status {
    let Some(data) = data.as_mut() else { return INVALID };
    match write_points(path, data.points as *mut [f32; 2], data.count) {
        OK => GdipGetPathTypes(path, data.kinds as *mut u8, data.count),
        status => status,
    }
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetPathLastPoint(path: u64, point: *mut [f32; 2]) -> Status {
    let Some(end) = take::<Path>(path).and_then(|path| path.figures.last().map(Figure::end)) else { return INVALID };
    put(point, [end.x as f32, end.y as f32])
}
/// Mit einem Stift zählt auch, wie breit er malt.
unsafe fn bounds(path: u64, matrix: u64, pen: u64) -> Option<[f64; 4]> {
    let path = take::<Path>(path)?;
    let matrix = take::<Matrix>(matrix).copied().unwrap_or(Matrix::NONE);
    let grown = take::<Pen>(pen).map_or(0.0, |pen| pen.width.abs().max(1.0) * matrix.growth() / 2.0);
    let [l, t, r, b] = path.mapped(|point| matrix.apply(point)).bounds().unwrap_or_default();
    Some([l - grown, t - grown, r + grown, b + grown])
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetPathWorldBounds(path: u64, area: *mut [f32; 4], matrix: u64, pen: u64) -> Status {
    bounds(path, matrix, pen).map_or(INVALID, |[l, t, r, b]| put(area, [l, t, r - l, b - t].map(|value| value as f32)))
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetPathWorldBoundsI(path: u64, area: *mut [i32; 4], matrix: u64, pen: u64) -> Status {
    bounds(path, matrix, pen).map_or(INVALID, |[l, t, r, b]| put(area, [round(l), round(t), round(r) - round(l), round(b) - round(t)]))
}
#[bridge::export]
pub unsafe extern "system" fn GdipFlattenPath(path: u64, matrix: u64, _flatness: f32) -> Status {
    let Some(path) = take::<Path>(path) else { return INVALID };
    let matrix = take::<Matrix>(matrix).copied().unwrap_or(Matrix::NONE);
    *path = path.mapped(|point| matrix.apply(point)).flat();
    OK
}
/// Aus der Linie wird die Fläche, die der Stift malt.
#[bridge::export]
pub unsafe extern "system" fn GdipWidenPath(path: u64, pen: u64, matrix: u64, _flatness: f32) -> Status {
    let (Some(path), Some(pen)) = (take::<Path>(path), take::<Pen>(pen)) else { return INVALID };
    let matrix = take::<Matrix>(matrix).copied().unwrap_or(Matrix::NONE);
    let outline = path.mapped(|point| matrix.apply(point)).stroked(pen.width.abs().max(1.0) * matrix.growth(), &pen.style);
    let mut new = Path::default();
    for points in outline.0 {
        new.append(&Path::lines(&points, true), false);
    }
    *path = new;
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GdipReversePath(path: u64) -> Status {
    let Some(path) = take::<Path>(path) else { return INVALID };
    for figure in &mut path.figures {
        let mut from = figure.end();
        let mut parts = vec![];
        let starts: Vec<Point> = core::iter::once(figure.start).chain(figure.parts.iter().map(Part::end)).collect();
        for (part, &before) in figure.parts.iter().zip(&starts).rev() {
            parts.push(match part {
                Part::Line(_) => Part::Line(before),
                Part::Curve([a, b, _]) => Part::Curve([*b, *a, before]),
            });
        }
        core::mem::swap(&mut figure.start, &mut from);
        figure.parts = parts;
    }
    path.figures.reverse();
    OK
}
/// Liegt der Punkt darin? Gefragt wird nach ganzen Punkten auf dem Ziel.
fn hits(outline: &Outline, even: bool, point: Point) -> bool {
    let (x, y) = (round(point.x), round(point.y));
    let mask = outline.mask(&Rect::sized(x, y, 1, 1), even, false);
    mask.cover.first().is_some_and(|&cover| cover > 0)
}
#[bridge::export]
pub unsafe extern "system" fn GdipIsVisiblePathPoint(path: u64, x: f32, y: f32, graphics: u64, result: *mut i32) -> Status {
    let Some(path) = take::<Path>(path).filter(|_| x.is_finite() && y.is_finite()) else { return INVALID };
    let place = |point: Point| take::<Graphics>(graphics).map_or(point + at(0.5, 0.5), |graphics| graphics.place(point));
    let point = place(at(x.into(), y.into())) - at(0.5, 0.5);
    put(result, hits(&path.mapped(place).filled(), path.even, point).into())
}
#[bridge::export]
pub unsafe extern "system" fn GdipIsVisiblePathPointI(path: u64, x: i32, y: i32, graphics: u64, result: *mut i32) -> Status {
    GdipIsVisiblePathPoint(path, x as f32, y as f32, graphics, result)
}
#[bridge::export]
pub unsafe extern "system" fn GdipIsOutlineVisiblePathPoint(path: u64, x: f32, y: f32, pen: u64, graphics: u64, result: *mut i32) -> Status {
    let (Some(path), Some(pen)) = (take::<Path>(path).filter(|_| x.is_finite() && y.is_finite()), take::<Pen>(pen)) else { return INVALID };
    let graphics = take::<Graphics>(graphics);
    let place = |point: Point| graphics.as_ref().map_or(point + at(0.5, 0.5), |graphics| graphics.place(point));
    let width = (pen.width.abs() * graphics.as_ref().map_or(1.0, |graphics| graphics.growth())).max(1.0);
    let point = place(at(x.into(), y.into())) - at(0.5, 0.5);
    put(result, hits(&path.mapped(place).stroked(width, &pen.style), false, point).into())
}
#[bridge::export]
pub unsafe extern "system" fn GdipIsOutlineVisiblePathPointI(path: u64, x: i32, y: i32, pen: u64, graphics: u64, result: *mut i32) -> Status {
    GdipIsOutlineVisiblePathPoint(path, x as f32, y as f32, pen, graphics, result)
}

/// Geht die Punkte eines Umrisses Stück für Stück durch.
pub struct Walk {
    points: Vec<Point>,
    kinds: Vec<u8>,
    next: usize,
}
impl Walk {
    fn figure(&mut self) -> Option<(usize, usize)> {
        let start = self.next;
        if start >= self.kinds.len() {
            return None;
        }
        self.next = self.kinds[start + 1..].iter().position(|kind| kind & KIND == START).map_or(self.kinds.len(), |at| start + 1 + at);
        Some((start, self.next - 1))
    }
}
#[bridge::export]
pub unsafe extern "system" fn GdipCreatePathIter(walk: *mut u64, path: u64) -> Status {
    let (points, kinds) = take::<Path>(path).map(|path| path.listed()).unwrap_or_default();
    give(walk, Walk { points, kinds, next: 0 })
}
#[bridge::export]
pub unsafe extern "system" fn GdipDeletePathIter(walk: u64) -> Status {
    drop_of::<Walk>(walk)
}
#[bridge::export]
pub unsafe extern "system" fn GdipPathIterRewind(walk: u64) -> Status {
    take::<Walk>(walk).map_or(INVALID, |walk| (walk.next = 0, OK).1)
}
#[bridge::export]
pub unsafe extern "system" fn GdipPathIterGetCount(walk: u64, count: *mut i32) -> Status {
    take::<Walk>(walk).map_or(INVALID, |walk| put(count, walk.points.len() as i32))
}
#[bridge::export]
pub unsafe extern "system" fn GdipPathIterGetSubpathCount(walk: u64, count: *mut i32) -> Status {
    take::<Walk>(walk).map_or(INVALID, |walk| put(count, walk.kinds.iter().filter(|&kind| kind & KIND == START).count() as i32))
}
#[bridge::export]
pub unsafe extern "system" fn GdipPathIterHasCurve(walk: u64, result: *mut i32) -> Status {
    take::<Walk>(walk).map_or(INVALID, |walk| put(result, walk.kinds.iter().any(|kind| kind & KIND == CURVE).into()))
}
#[bridge::export]
pub unsafe extern "system" fn GdipPathIterNextSubpath(walk: u64, count: *mut i32, start: *mut i32, end: *mut i32, closed: *mut i32) -> Status {
    let Some(walk) = take::<Walk>(walk).filter(|_| !count.is_null() && !start.is_null() && !end.is_null() && !closed.is_null()) else { return INVALID };
    let found = walk.figure();
    count.write(found.map_or(0, |(from, to)| (to - from + 1) as i32));
    if let Some((from, to)) = found {
        start.write(from as i32);
        end.write(to as i32);
        closed.write((walk.kinds[to] & CLOSED != 0).into());
    }
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GdipPathIterNextSubpathPath(walk: u64, count: *mut i32, path: u64, closed: *mut i32) -> Status {
    let Some(walk) = take::<Walk>(walk).filter(|_| !count.is_null() && !closed.is_null()) else { return INVALID };
    let found = walk.figure();
    count.write(found.map_or(0, |(from, to)| (to - from + 1) as i32));
    let part = found.and_then(|(from, to)| Path::from_list(&walk.points[from..=to], &walk.kinds[from..=to], true));
    closed.write(found.is_some_and(|(_, to)| walk.kinds[to] & CLOSED != 0).into());
    if let Some(path) = take::<Path>(path) {
        *path = Path { even: path.even, ..part.unwrap_or_default() };
    }
    OK
}
unsafe fn copy(walk: &Walk, count: *mut i32, points: *mut [f32; 2], kinds: *mut u8, from: usize, to: usize) -> Status {
    if count.is_null() || points.is_null() || kinds.is_null() {
        return INVALID;
    }
    for (i, at) in (from..to).enumerate() {
        points.add(i).write_unaligned([walk.points[at].x as f32, walk.points[at].y as f32]);
        kinds.add(i).write(walk.kinds[at]);
    }
    put(count, (to - from) as i32)
}
#[bridge::export]
pub unsafe extern "system" fn GdipPathIterEnumerate(walk: u64, count: *mut i32, points: *mut [f32; 2], kinds: *mut u8, room: i32) -> Status {
    take::<Walk>(walk).map_or(INVALID, |walk| copy(walk, count, points, kinds, 0, walk.points.len().min(room.max(0) as usize)))
}
#[bridge::export]
pub unsafe extern "system" fn GdipPathIterCopyData(walk: u64, count: *mut i32, points: *mut [f32; 2], kinds: *mut u8, from: i32, to: i32) -> Status {
    let Some(walk) = take::<Walk>(walk).filter(|walk| from >= 0 && to >= from && (to as usize) < walk.points.len()) else { return INVALID };
    copy(walk, count, points, kinds, from as usize, to as usize + 1)
}
// Marken im Umriss und das Verbiegen in ein Viereck gibt es noch nicht.
refused! {
    GdipSetPathMarker(1) GdipClearPathMarkers(1) GdipPathIterNextMarker(4) GdipPathIterNextMarkerPath(3) GdipPathIterNextPathType(5) GdipWindingModeOutline(3)
}
#[bridge::export]
pub unsafe extern "system" fn GdipWarpPath(path: u64, _matrix: u64, points: *const [f32; 2], _count: i32, _x: f32, _y: f32, _width: f32, _height: f32, _mode: i32, _flatness: f32) -> Status {
    if path == 0 || points.is_null() { INVALID } else { NOT_IMPLEMENTED }
}
