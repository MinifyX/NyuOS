// SPDX-License-Identifier: GPL-2.0-or-later
//! Stifte: Breite, Striche, Enden und Ecken
use crate::{brush::*, matrix::*, *};
use alloc::vec::Vec;

#[derive(Clone)]
pub struct Pen {
    pub brush: Brush,
    pub width: f64,
    pub unit: i32,
    /// Liegt der Strich ganz im Umriss statt mitten darauf?
    pub inside: bool,
    pub matrix: Matrix,
    pub style: Style,
    /// Wie die Werte gesetzt wurden
    caps: [i32; 3],
    dash: i32,
    parts: Vec<f32>,
}
/// Wie eine Linie aussieht, abgesehen von Farbe und Breite
#[derive(Clone)]
pub struct Style {
    /// Anfang und Ende offener Linien
    pub ends: [End; 2],
    pub dash_end: End,
    /// 0 spitz, 1 abgeschnitten, 2 rund, 3 spitz, solange es geht
    pub joint: i32,
    /// So weit steht eine Spitze höchstens vor, in halben Breiten.
    pub longest: f64,
    /// Strich, Lücke, Strich … in Breiten des Stifts. Leer: durchgezogen
    pub dashes: Vec<f64>,
    pub offset: f64,
}
#[derive(Clone, Copy, PartialEq)]
pub enum End {
    Flat,
    Square,
    Round,
    Pointed,
    SquareAnchor,
    RoundAnchor,
    DiamondAnchor,
    Arrow,
}
/// Windows nimmt jeden Wert und malt unbekannte gerade.
fn end(value: i32) -> End {
    match value {
        1 => End::Square,
        2 => End::Round,
        3 => End::Pointed,
        0x11 => End::SquareAnchor,
        0x12 => End::RoundAnchor,
        0x13 => End::DiamondAnchor,
        0x14 => End::Arrow,
        _ => End::Flat,
    }
}
/// Anker gibt es nur an den Enden der ganzen Linie, nicht an jedem Strich.
fn dash_end(value: i32) -> End {
    if value < 0x10 { end(value) } else { End::Flat }
}
impl Pen {
    pub fn new(brush: Brush, width: f32, unit: i32) -> Pen {
        Pen { brush, width: width.into(), unit, inside: false, matrix: Matrix::NONE, caps: [0; 3], dash: 0, parts: Vec::new(),
            style: Style { ends: [End::Flat; 2], dash_end: End::Flat, joint: 0, longest: 10.0, dashes: Vec::new(), offset: 0.0 } }
    }
}

/// Einheit 0: wie die Seite, 1 gibt es für Stifte nicht.
#[bridge::export]
pub unsafe extern "system" fn GdipCreatePen1(color: u32, width: f32, unit: i32, pen: *mut u64) -> Status {
    match unit {
        _ if !ready() => NOT_STARTED,
        0 | 2..=6 if width.is_finite() => give(pen, Pen::new(Brush::Solid(color), width, unit)),
        _ => INVALID,
    }
}
#[bridge::export]
pub unsafe extern "system" fn GdipCreatePen2(brush: u64, width: f32, unit: i32, pen: *mut u64) -> Status {
    let Some(brush) = take::<Brush>(brush) else { return INVALID };
    match unit {
        0 | 2..=6 if width.is_finite() => give(pen, Pen::new(brush.clone(), width, unit)),
        _ => INVALID,
    }
}
#[bridge::export]
pub unsafe extern "system" fn GdipClonePen(pen: u64, clone: *mut u64) -> Status {
    take::<Pen>(pen).map_or(INVALID, |pen| give(clone, pen.clone()))
}
#[bridge::export]
pub unsafe extern "system" fn GdipDeletePen(pen: u64) -> Status {
    drop_of::<Pen>(pen)
}
/// Werte, die man setzen und genauso wieder lesen kann
macro_rules! values {
    ($($set:ident $get:ident $kind:ty: |$pen:ident, $value:ident| $good:expr => $work:expr, $read:expr;)*) => { $(
        #[bridge::export]
        pub unsafe extern "system" fn $set(pen: u64, $value: $kind) -> Status {
            let Some($pen) = take::<Pen>(pen).filter(|_| $good) else { return INVALID };
            $work;
            OK
        }
        #[bridge::export]
        pub unsafe extern "system" fn $get(pen: u64, result: *mut $kind) -> Status {
            let Some($pen) = take::<Pen>(pen) else { return INVALID };
            put(result, $read)
        }
    )* };
}
values! {
    GdipSetPenWidth GdipGetPenWidth f32: |pen, value| value.is_finite() => pen.width = value.into(), pen.width as f32;
    GdipSetPenUnit GdipGetPenUnit i32: |pen, value| matches!(value, 0 | 2..=6) => pen.unit = value, pen.unit;
    GdipSetPenMode GdipGetPenMode i32: |pen, value| true => pen.inside = value == 1, pen.inside.into();
    GdipSetPenStartCap GdipGetPenStartCap i32: |pen, value| true => (pen.caps[0], pen.style.ends[0]) = (value, end(value)), pen.caps[0];
    GdipSetPenEndCap GdipGetPenEndCap i32: |pen, value| true => (pen.caps[1], pen.style.ends[1]) = (value, end(value)), pen.caps[1];
    GdipSetPenDashCap197819 GdipGetPenDashCap197819 i32: |pen, value| true => (pen.caps[2], pen.style.dash_end) = (value, dash_end(value)), pen.caps[2];
    GdipSetPenLineJoin GdipGetPenLineJoin i32: |pen, value| (0..=3).contains(&value) => pen.style.joint = value, pen.style.joint;
    GdipSetPenMiterLimit GdipGetPenMiterLimit f32: |pen, value| value.is_finite() => pen.style.longest = value.max(1.0).into(), pen.style.longest as f32;
    GdipSetPenDashOffset GdipGetPenDashOffset f32: |pen, value| value.is_finite() => pen.style.offset = value.into(), pen.style.offset as f32;
}
#[bridge::export]
pub unsafe extern "system" fn GdipSetPenLineCap197819(pen: u64, start: i32, stop: i32, dash: i32) -> Status {
    match GdipSetPenStartCap(pen, start) {
        OK => (GdipSetPenEndCap(pen, stop), GdipSetPenDashCap197819(pen, dash)).1,
        status => status,
    }
}
#[bridge::export]
pub unsafe extern "system" fn GdipSetPenColor(pen: u64, color: u32) -> Status {
    take::<Pen>(pen).map_or(INVALID, |pen| (pen.brush = Brush::Solid(color), OK).1)
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetPenColor(pen: u64, color: *mut u32) -> Status {
    match take::<Pen>(pen) {
        Some(Pen { brush: Brush::Solid(own), .. }) => put(color, *own),
        _ => INVALID,
    }
}
#[bridge::export]
pub unsafe extern "system" fn GdipSetPenBrushFill(pen: u64, brush: u64) -> Status {
    let (Some(pen), Some(brush)) = (take::<Pen>(pen), take::<Brush>(brush)) else { return INVALID };
    pen.brush = brush.clone();
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetPenBrushFill(pen: u64, brush: *mut u64) -> Status {
    take::<Pen>(pen).map_or(INVALID, |pen| give(brush, pen.brush.clone()))
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetPenFillType(pen: u64, kind: *mut i32) -> Status {
    let Some(pen) = take::<Pen>(pen) else { return INVALID };
    put(kind, pen.brush.kind())
}
/// 0 durchgezogen, 1 Striche, 2 Punkte, 3 und 4 gemischt, 5 eigene
#[bridge::export]
pub unsafe extern "system" fn GdipSetPenDashStyle(pen: u64, style: i32) -> Status {
    let Some(pen) = take::<Pen>(pen).filter(|_| (0..=5).contains(&style)) else { return INVALID };
    let parts: &[f32] = match style {
        1 => &[3.0, 1.0],
        2 => &[1.0, 1.0],
        3 => &[3.0, 1.0, 1.0, 1.0],
        4 => &[3.0, 1.0, 1.0, 1.0, 1.0, 1.0],
        5 if pen.parts.is_empty() => &[1.0],
        5 => {
            pen.dash = style;
            return OK;
        }
        _ => &[],
    };
    (pen.dash, pen.parts) = (style, parts.to_vec());
    pen.style.dashes = if parts == [1.0] { Vec::new() } else { parts.iter().map(|&part| part.into()).collect() };
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetPenDashStyle(pen: u64, style: *mut i32) -> Status {
    let Some(pen) = take::<Pen>(pen) else { return INVALID };
    put(style, pen.dash)
}
#[bridge::export]
pub unsafe extern "system" fn GdipSetPenDashArray(pen: u64, parts: *const f32, count: i32) -> Status {
    let Some(pen) = take::<Pen>(pen).filter(|_| !parts.is_null() && count > 0) else { return INVALID };
    let parts: Vec<f32> = (0..count as usize).map(|i| parts.add(i).read_unaligned()).collect();
    if !parts.iter().all(|&part| part.is_finite() && part > 0.0) {
        return INVALID;
    }
    pen.style.dashes = parts.iter().map(|&part| part.into()).collect();
    (pen.dash, pen.parts) = (5, parts);
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetPenDashCount(pen: u64, count: *mut i32) -> Status {
    let Some(pen) = take::<Pen>(pen) else { return INVALID };
    put(count, pen.parts.len() as i32)
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetPenDashArray(pen: u64, parts: *mut f32, count: i32) -> Status {
    let Some(pen) = take::<Pen>(pen).filter(|pen| !parts.is_null() && count >= 0 && count as usize <= pen.parts.len()) else { return INVALID };
    parts.copy_from_nonoverlapping(pen.parts.as_ptr(), count as usize);
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GdipSetPenTransform(pen: u64, matrix: u64) -> Status {
    let (Some(pen), Some(matrix)) = (take::<Pen>(pen), take::<Matrix>(matrix)) else { return INVALID };
    pen.matrix = *matrix;
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetPenTransform(pen: u64, matrix: u64) -> Status {
    let (Some(pen), Some(matrix)) = (take::<Pen>(pen), take::<Matrix>(matrix)) else { return INVALID };
    *matrix = pen.matrix;
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GdipResetPenTransform(pen: u64) -> Status {
    take::<Pen>(pen).map_or(INVALID, |pen| (pen.matrix = Matrix::NONE, OK).1)
}
#[bridge::export]
pub unsafe extern "system" fn GdipMultiplyPenTransform(pen: u64, matrix: u64, order: i32) -> Status {
    let (Some(pen), Some(matrix)) = (take::<Pen>(pen), take::<Matrix>(matrix)) else { return INVALID };
    pen.matrix.join(matrix, order)
}
#[bridge::export]
pub unsafe extern "system" fn GdipTranslatePenTransform(pen: u64, x: f32, y: f32, order: i32) -> Status {
    take::<Pen>(pen).map_or(INVALID, |pen| pen.matrix.join(&Matrix::moved(x, y), order))
}
#[bridge::export]
pub unsafe extern "system" fn GdipScalePenTransform(pen: u64, x: f32, y: f32, order: i32) -> Status {
    take::<Pen>(pen).map_or(INVALID, |pen| pen.matrix.join(&Matrix::scaled(x, y), order))
}
#[bridge::export]
pub unsafe extern "system" fn GdipRotatePenTransform(pen: u64, angle: f32, order: i32) -> Status {
    take::<Pen>(pen).filter(|_| angle.is_finite()).map_or(INVALID, |pen| pen.matrix.join(&Matrix::turned(angle), order))
}
/// Mehrere Linien nebeneinander in einem Stift gibt es noch nicht.
#[bridge::export]
pub unsafe extern "system" fn GdipGetPenCompoundCount(pen: u64, count: *mut i32) -> Status {
    if pen == 0 { INVALID } else { put(count, 0) }
}
refused! {
    GdipSetPenCompoundArray(3) GdipGetPenCompoundArray(3) GdipSetPenCustomStartCap(2) GdipSetPenCustomEndCap(2) GdipGetPenCustomStartCap(2) GdipGetPenCustomEndCap(2)
    GdipCreateCustomLineCap(5) GdipDeleteCustomLineCap(1) GdipCloneCustomLineCap(2) GdipGetCustomLineCapType(2) GdipSetCustomLineCapStrokeCaps(3)
    GdipGetCustomLineCapStrokeCaps(3) GdipSetCustomLineCapStrokeJoin(2) GdipGetCustomLineCapStrokeJoin(2) GdipSetCustomLineCapBaseCap(2) GdipGetCustomLineCapBaseCap(2)
    GdipSetCustomLineCapBaseInset(2) GdipGetCustomLineCapBaseInset(2) GdipSetCustomLineCapWidthScale(2) GdipGetCustomLineCapWidthScale(2) GdipCreateAdjustableArrowCap(4)
    GdipSetAdjustableArrowCapHeight(2) GdipGetAdjustableArrowCapHeight(2) GdipSetAdjustableArrowCapWidth(2) GdipGetAdjustableArrowCapWidth(2)
    GdipSetAdjustableArrowCapMiddleInset(2) GdipGetAdjustableArrowCapMiddleInset(2) GdipSetAdjustableArrowCapFillState(2) GdipGetAdjustableArrowCapFillState(2)
}
