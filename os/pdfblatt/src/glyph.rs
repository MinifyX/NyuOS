// SPDX-License-Identifier: GPL-2.0-or-later
//! Umrisse von Zeichen, egal aus welcher Art Schrift, und der gemeinsame Teil der beiden Sprachen, in denen Adobe sie beschreibt
use crate::{math::Matrix, raster::{Path, Point}};
use alloc::vec::Vec;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Piece {
    Go(Point),
    Line(Point),
    Curve(Point, Point, Point),
    Close,
}
#[derive(Clone, Debug, Default)]
pub struct Outline(pub Vec<Piece>);
impl Outline {
    pub fn put(&self, matrix: &Matrix, path: &mut Path) {
        for piece in &self.0 {
            match *piece {
                Piece::Go(to) => path.go(matrix.to(to)),
                Piece::Line(to) => path.line(matrix.to(to)),
                Piece::Curve(a, b, end) => path.curve(matrix.to(a), matrix.to(b), matrix.to(end)),
                Piece::Close => path.close(),
            }
        }
    }
    pub fn change(&mut self, matrix: &Matrix) {
        for piece in &mut self.0 {
            *piece = match *piece {
                Piece::Go(to) => Piece::Go(matrix.to(to)),
                Piece::Line(to) => Piece::Line(matrix.to(to)),
                Piece::Curve(a, b, end) => Piece::Curve(matrix.to(a), matrix.to(b), matrix.to(end)),
                Piece::Close => Piece::Close,
            };
        }
    }
}
impl truetype::Pen for Outline {
    fn go(&mut self, x: f32, y: f32) {
        self.0.push(Piece::Go((x, y)));
    }
    fn line(&mut self, x: f32, y: f32) {
        self.0.push(Piece::Line((x, y)));
    }
    fn quad(&mut self, a: Point, end: Point) {
        let from = self.0.iter().rev().find_map(|piece| match *piece {
            Piece::Go(at) | Piece::Line(at) | Piece::Curve(_, _, at) => Some(at),
            Piece::Close => None,
        }).unwrap_or_default();
        let near = |p: Point| ((p.0 + 2.0 * a.0) / 3.0, (p.1 + 2.0 * a.1) / 3.0);
        self.0.push(Piece::Curve(near(from), near(end), end));
    }
    fn curve(&mut self, a: Point, b: Point, end: Point) {
        self.0.push(Piece::Curve(a, b, end));
    }
    fn close(&mut self) {
        self.0.push(Piece::Close);
    }
}
/// Ein Stift, der immer nur sagt, wie viel weiter es geht
#[derive(Default)]
pub struct Walker {
    pub out: Outline,
    pub at: Point,
    open: bool,
}
impl Walker {
    fn step(&mut self, x: f32, y: f32) -> Point {
        self.at = (self.at.0 + x, self.at.1 + y);
        self.at
    }
    pub fn go(&mut self, x: f32, y: f32) {
        self.close();
        let to = self.step(x, y);
        self.out.0.push(Piece::Go(to));
        self.open = true;
    }
    pub fn line(&mut self, x: f32, y: f32) {
        let to = self.step(x, y);
        self.out.0.push(Piece::Line(to));
    }
    pub fn curve(&mut self, all: [f32; 6]) {
        let [a, b, c, d, e, f] = all;
        let (first, second, end) = (self.step(a, b), self.step(c, d), self.step(e, f));
        self.out.0.push(Piece::Curve(first, second, end));
    }
    pub fn close(&mut self) {
        if core::mem::take(&mut self.open) {
            self.out.0.push(Piece::Close);
        }
    }
}
