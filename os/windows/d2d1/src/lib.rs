// SPDX-License-Identifier: GPL-2.0-or-later
//! Direct2D 1.0, gezeichnet mit dem Prozessor. Office und viele andere Programme malen damit Formen, Bilder und Text.
//! Die Fassungen ab 1.1 brauchen DXGI, danach gefragt sagt die Fabrik ehrlich, dass es sie nicht gibt.
#![no_std]
#![allow(non_snake_case, clippy::missing_safety_doc, clippy::too_many_arguments)]
extern crate alloc;

mod area;
mod bitmap;
mod brush;
mod factory;
mod geometry;
mod letters;
mod math;
mod mix;
mod path;
mod raster;
mod stroke;
mod style;
mod target;

use com::{Guid, INVALID};
use math::*;

/// Fehler von Direct2D
pub const WRONG_STATE: u32 = 0x8899_0001;
pub const WRONG_FACTORY: u32 = 0x8899_0012;
pub const POP_MISMATCH: u32 = 0x8899_0014;
pub const WRONG_DOMAIN: u32 = 0x8899_0015;
pub const UNBALANCED: u32 = 0x8899_0016;
pub const NOT_GDI: u32 = 0x8899_001a;
pub const TOO_BIG: u32 = 0x8899_001d;
/// WINCODEC_ERR_UNSUPPORTEDPIXELFORMAT
pub const PIXEL_FORMAT: u32 = 0x8898_2f80;

#[bridge::export]
pub unsafe extern "system" fn D2D1CreateFactory(kind: u32, interface: *const Guid, _options: *const u32, result: *mut *mut ()) -> u32 {
    if result.is_null() || interface.is_null() {
        return INVALID;
    }
    result.write(core::ptr::null_mut());
    if kind > 1 {
        return INVALID;
    }
    factory::create(kind == 1).query(interface, result)
}
#[bridge::export]
pub unsafe extern "system" fn D2D1MakeRotateMatrix(angle: f32, center: Spot, matrix: *mut [f32; 6]) {
    let angle = f64::from(angle) * PI / 180.0;
    let (sine, cosine) = (sin(angle), cos(angle));
    matrix.write(around(M([cosine, sine, -sine, cosine, 0.0, 0.0]), center));
}
#[bridge::export]
pub unsafe extern "system" fn D2D1MakeSkewMatrix(x: f32, y: f32, center: Spot, matrix: *mut [f32; 6]) {
    let [x, y] = [x, y].map(|angle| tan(f64::from(angle) * PI / 180.0));
    matrix.write(around(M([1.0, y, x, 1.0, 0.0, 0.0]), center));
}
/// Dieselbe Verzerrung, aber `center` bleibt, wo es ist.
fn around(matrix: M, center: Spot) -> [f32; 6] {
    let center = V::from(center);
    let move_by = center - matrix.way(center);
    M([matrix.0[0], matrix.0[1], matrix.0[2], matrix.0[3], move_by.x, move_by.y]).small()
}
#[bridge::export]
pub unsafe extern "system" fn D2D1IsMatrixInvertible(matrix: *const [f32; 6]) -> i32 {
    M::read(matrix).inverse().is_some().into()
}
#[bridge::export]
pub unsafe extern "system" fn D2D1InvertMatrix(matrix: *mut [f32; 6]) -> i32 {
    let inverse = M::read(matrix).inverse();
    if let Some(inverse) = &inverse {
        matrix.write(inverse.small());
    }
    inverse.is_some().into()
}
/// Schreibt eine Struktur an die Stelle, die der Aufrufer nennt, und gibt die Stelle zurück. So liefern Methoden in C++ Strukturen.
unsafe fn hand<T>(place: *mut T, value: T) -> *mut T {
    place.write(value);
    place
}
