// SPDX-License-Identifier: GPL-2.0-or-later
include!("../symbol.rs");

/// Ein Blatt mit umgeschlagener Ecke und Zeilen
const SHEET: [Stroke; 4] = [Stroke::Line(&[(112, 36), (58, 36), (58, 164), (142, 164), (142, 66), (112, 36)]), Stroke::Line(&[(80, 92), (120, 92)]), Stroke::Line(&[(80, 114), (120, 114)]),
    Stroke::Line(&[(80, 136), (104, 136)])];

fn main() {
    symbol([0x4fa8ee, 0x1f74c0], &SHEET);
}
