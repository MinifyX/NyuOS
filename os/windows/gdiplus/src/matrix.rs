// SPDX-License-Identifier: GPL-2.0-or-later
//! Verzerrungen aus sechs Zahlen: verschieben, drehen, vergrößern, scheren
use crate::{path::*, *};
use alloc::vec::Vec;

/// x' = x·m0 + y·m2 + m4, y' = x·m1 + y·m3 + m5
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Matrix(pub [f32; 6]);
impl Matrix {
    pub const NONE: Matrix = Matrix([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    pub fn apply(&self, p: Point) -> Point {
        let m = self.0.map(f64::from);
        at(p.x * m[0] + p.y * m[2] + m[4], p.x * m[1] + p.y * m[3] + m[5])
    }
    /// Ohne das Verschieben
    pub fn turn(&self, p: Point) -> Point {
        self.apply(p) - self.apply(Point::default())
    }
    /// Erst diese, dann die andere
    pub fn then(&self, other: &Matrix) -> Matrix {
        let (a, b) = (self.0.map(f64::from), other.0.map(f64::from));
        Matrix([
            a[0] * b[0] + a[1] * b[2], a[0] * b[1] + a[1] * b[3],
            a[2] * b[0] + a[3] * b[2], a[2] * b[1] + a[3] * b[3],
            a[4] * b[0] + a[5] * b[2] + b[4], a[4] * b[1] + a[5] * b[3] + b[5],
        ].map(|value| value as f32))
    }
    /// `order` 0: die neue gilt zuerst, 1: danach
    pub fn join(&mut self, new: &Matrix, order: i32) -> Status {
        if !is_good(&new.0) || !(0..=1).contains(&order) {
            return INVALID;
        }
        *self = if order == 0 { new.then(self) } else { self.then(new) };
        OK
    }
    pub fn inverse(&self) -> Option<Matrix> {
        let m = self.0.map(f64::from);
        let size = m[0] * m[3] - m[1] * m[2];
        if !is_good(&self.0) || size.abs() < 1e-12 {
            return None;
        }
        Some(Matrix([m[3] / size, -m[1] / size, -m[2] / size, m[0] / size, (m[2] * m[5] - m[3] * m[4]) / size, (m[1] * m[4] - m[0] * m[5]) / size].map(|value| value as f32)))
    }
    pub fn moved(x: f32, y: f32) -> Matrix {
        Matrix([1.0, 0.0, 0.0, 1.0, x, y])
    }
    pub fn scaled(x: f32, y: f32) -> Matrix {
        Matrix([x, 0.0, 0.0, y, 0.0, 0.0])
    }
    pub fn turned(degrees: f32) -> Matrix {
        let (sine, cosine) = angle(degrees.into());
        Matrix([cosine as f32, sine as f32, -sine as f32, cosine as f32, 0.0, 0.0])
    }
    /// Bildet das Rechteck auf das schräge Viereck aus drei Ecken ab: oben links, oben rechts, unten links
    pub fn between([x, y, width, height]: [f64; 4], [origin, right, down]: [Point; 3]) -> Option<Matrix> {
        if width == 0.0 || height == 0.0 {
            return None;
        }
        let (across, along) = ((right - origin) * (1.0 / width), (down - origin) * (1.0 / height));
        Some(Matrix([across.x, across.y, along.x, along.y, origin.x - x * across.x - y * along.x, origin.y - x * across.y - y * along.y].map(|value| value as f32)))
    }
    pub fn is_plain(&self) -> bool {
        *self == Matrix::NONE
    }
    /// So viel dicker wird ein Strich im Mittel.
    pub fn growth(&self) -> f64 {
        let m = self.0.map(f64::from);
        root((m[0] * m[3] - m[1] * m[2]).abs())
    }
}

#[bridge::export]
pub unsafe extern "system" fn GdipCreateMatrix(matrix: *mut u64) -> Status {
    if ready() { give(matrix, Matrix::NONE) } else { NOT_STARTED }
}
#[bridge::export]
pub unsafe extern "system" fn GdipCreateMatrix2(m11: f32, m12: f32, m21: f32, m22: f32, dx: f32, dy: f32, matrix: *mut u64) -> Status {
    if ready() { give(matrix, Matrix([m11, m12, m21, m22, dx, dy])) } else { NOT_STARTED }
}
#[bridge::export]
pub unsafe extern "system" fn GdipCreateMatrix3(area: *const [f32; 4], corners: *const [f32; 2], matrix: *mut u64) -> Status {
    if !ready() {
        return NOT_STARTED;
    }
    let (Some(area), Some(corners)) = (area.as_ref(), points(corners, 3)) else { return INVALID };
    Matrix::between(area.map(f64::from), [corners[0], corners[1], corners[2]]).map_or(INVALID, |new| give(matrix, new))
}
#[bridge::export]
pub unsafe extern "system" fn GdipCreateMatrix3I(area: *const [i32; 4], corners: *const [i32; 2], matrix: *mut u64) -> Status {
    if !ready() {
        return NOT_STARTED;
    }
    let (Some(area), Some(corners)) = (area.as_ref(), points(corners, 3)) else { return INVALID };
    Matrix::between(area.map(f64::from), [corners[0], corners[1], corners[2]]).map_or(INVALID, |new| give(matrix, new))
}
#[bridge::export]
pub unsafe extern "system" fn GdipCloneMatrix(matrix: u64, clone: *mut u64) -> Status {
    take::<Matrix>(matrix).map_or(INVALID, |matrix| give(clone, *matrix))
}
#[bridge::export]
pub unsafe extern "system" fn GdipDeleteMatrix(matrix: u64) -> Status {
    drop_of::<Matrix>(matrix)
}
#[bridge::export]
pub unsafe extern "system" fn GdipSetMatrixElements(matrix: u64, m11: f32, m12: f32, m21: f32, m22: f32, dx: f32, dy: f32) -> Status {
    take::<Matrix>(matrix).map_or(INVALID, |matrix| (matrix.0 = [m11, m12, m21, m22, dx, dy], OK).1)
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetMatrixElements(matrix: u64, values: *mut [f32; 6]) -> Status {
    let Some(matrix) = take::<Matrix>(matrix) else { return INVALID };
    put(values, matrix.0)
}
#[bridge::export]
pub unsafe extern "system" fn GdipMultiplyMatrix(matrix: u64, other: u64, order: i32) -> Status {
    let (Some(matrix), Some(other)) = (take::<Matrix>(matrix).map(|m| m as *mut Matrix), take::<Matrix>(other).copied()) else { return INVALID };
    (*matrix).join(&other, order)
}
#[bridge::export]
pub unsafe extern "system" fn GdipTranslateMatrix(matrix: u64, x: f32, y: f32, order: i32) -> Status {
    take::<Matrix>(matrix).map_or(INVALID, |matrix| matrix.join(&Matrix::moved(x, y), order))
}
#[bridge::export]
pub unsafe extern "system" fn GdipScaleMatrix(matrix: u64, x: f32, y: f32, order: i32) -> Status {
    take::<Matrix>(matrix).map_or(INVALID, |matrix| matrix.join(&Matrix::scaled(x, y), order))
}
#[bridge::export]
pub unsafe extern "system" fn GdipRotateMatrix(matrix: u64, angle: f32, order: i32) -> Status {
    take::<Matrix>(matrix).filter(|_| angle.is_finite()).map_or(INVALID, |matrix| matrix.join(&Matrix::turned(angle), order))
}
#[bridge::export]
pub unsafe extern "system" fn GdipShearMatrix(matrix: u64, x: f32, y: f32, order: i32) -> Status {
    take::<Matrix>(matrix).map_or(INVALID, |matrix| matrix.join(&Matrix([1.0, y, x, 1.0, 0.0, 0.0]), order))
}
#[bridge::export]
pub unsafe extern "system" fn GdipInvertMatrix(matrix: u64) -> Status {
    let Some(matrix) = take::<Matrix>(matrix) else { return INVALID };
    matrix.inverse().map_or(INVALID, |new| (*matrix = new, OK).1)
}
#[bridge::export]
pub unsafe extern "system" fn GdipIsMatrixInvertible(matrix: u64, result: *mut i32) -> Status {
    let Some(matrix) = take::<Matrix>(matrix) else { return INVALID };
    put(result, matrix.inverse().is_some().into())
}
#[bridge::export]
pub unsafe extern "system" fn GdipIsMatrixIdentity(matrix: u64, result: *mut i32) -> Status {
    let Some(matrix) = take::<Matrix>(matrix) else { return INVALID };
    put(result, matrix.is_plain().into())
}
#[bridge::export]
pub unsafe extern "system" fn GdipIsMatrixEqual(matrix: u64, other: u64, result: *mut i32) -> Status {
    let (Some(matrix), Some(other)) = (take::<Matrix>(matrix).copied(), take::<Matrix>(other).copied()) else { return INVALID };
    put(result, (matrix == other).into())
}
/// Rechnet eine Liste von Punkten an Ort und Stelle um.
pub unsafe fn convert<T: Value>(points: *mut [T; 2], count: i32, work: impl Fn(Point) -> Point) -> Status {
    if points.is_null() || count <= 0 {
        return INVALID;
    }
    for place in (0..count as usize).map(|i| points.add(i)) {
        let new = work(at(place.read_unaligned()[0].wide(), place.read_unaligned()[1].wide()));
        place.write_unaligned([T::from_wide(new.x), T::from_wide(new.y)]);
    }
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GdipTransformMatrixPoints(matrix: u64, points: *mut [f32; 2], count: i32) -> Status {
    take::<Matrix>(matrix).map_or(INVALID, |matrix| convert(points, count, |point| matrix.apply(point)))
}
#[bridge::export]
pub unsafe extern "system" fn GdipTransformMatrixPointsI(matrix: u64, points: *mut [i32; 2], count: i32) -> Status {
    take::<Matrix>(matrix).map_or(INVALID, |matrix| convert(points, count, |point| matrix.apply(point)))
}
#[bridge::export]
pub unsafe extern "system" fn GdipVectorTransformMatrixPoints(matrix: u64, points: *mut [f32; 2], count: i32) -> Status {
    take::<Matrix>(matrix).map_or(INVALID, |matrix| convert(points, count, |point| matrix.turn(point)))
}
#[bridge::export]
pub unsafe extern "system" fn GdipVectorTransformMatrixPointsI(matrix: u64, points: *mut [i32; 2], count: i32) -> Status {
    take::<Matrix>(matrix).map_or(INVALID, |matrix| convert(points, count, |point| matrix.turn(point)))
}

/// Zahlen, in denen Programme ihre Punkte angeben
pub trait Value: Copy {
    fn wide(self) -> f64;
    fn from_wide(value: f64) -> Self;
}
impl Value for f32 {
    fn wide(self) -> f64 {
        self.into()
    }
    fn from_wide(value: f64) -> f32 {
        value as f32
    }
}
impl Value for i32 {
    fn wide(self) -> f64 {
        self.into()
    }
    fn from_wide(value: f64) -> i32 {
        round(value)
    }
}
/// Zur nächsten ganzen Zahl, die Mitte nach oben
pub fn round(value: f64) -> i32 {
    let value = value + 0.5;
    let whole = value.clamp(-2e9, 2e9) as i32;
    whole - i32::from(f64::from(whole) > value)
}
/// Eine Liste von Punkten des Programms
pub unsafe fn points<T: Value>(list: *const [T; 2], count: i32) -> Option<Vec<Point>> {
    if list.is_null() || count <= 0 {
        return None;
    }
    let all: Vec<Point> = (0..count as usize).map(|i| list.add(i).read_unaligned()).map(|[x, y]| at(x.wide(), y.wide())).collect();
    all.iter().all(|point| point.x.is_finite() && point.y.is_finite()).then_some(all)
}
