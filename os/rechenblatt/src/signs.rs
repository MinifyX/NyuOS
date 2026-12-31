// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeichen, die es nur im Rechner gibt
use grafik::sign::Stroke;

pub const CLOCK: &[Stroke] = &[Stroke::Arc((100, 100), 66, 0, 360), Stroke::Line(&[(100, 60), (100, 102), (128, 118)])];
pub const RIBBON: &[Stroke] = &[Stroke::Line(&[(62, 38), (138, 38), (138, 162), (100, 128), (62, 162), (62, 38)])];
/// Kleines Fenster in einem großen
pub const SMALL: &[Stroke] = &[Stroke::Line(&[(34, 46), (166, 46), (166, 154), (34, 154), (34, 46)]), Stroke::Line(&[(104, 100), (142, 100), (142, 130), (104, 130), (104, 100)])];
pub const LARGE: &[Stroke] = &[Stroke::Line(&[(112, 40), (160, 40), (160, 88)]), Stroke::Line(&[(160, 40), (108, 92)]), Stroke::Line(&[(88, 160), (40, 160), (40, 112)]), Stroke::Line(&[(40, 160), (92, 108)])];
pub const ROOT: &[Stroke] = &[Stroke::Line(&[(34, 108), (56, 96), (84, 156), (116, 44), (168, 44)]), Stroke::Line(&[(122, 92), (162, 140)]), Stroke::Line(&[(162, 92), (122, 140)])];
pub const CURVE: &[Stroke] = &[Stroke::Line(&[(40, 34), (40, 160), (166, 160)]), Stroke::Curve([(60, 136), (96, 132), (92, 58), (156, 52)])];
pub const SWAP: &[Stroke] = &[Stroke::Line(&[(40, 72), (156, 72)]), Stroke::Line(&[(126, 42), (156, 72), (126, 102)]), Stroke::Line(&[(160, 132), (44, 132)]), Stroke::Line(&[(74, 102), (44, 132), (74, 162)])];
pub const CALENDAR: &[Stroke] = &[Stroke::Line(&[(38, 54), (162, 54), (162, 162), (38, 162), (38, 54)]), Stroke::Line(&[(38, 90), (162, 90)]), Stroke::Line(&[(72, 36), (72, 62)]), Stroke::Line(&[(128, 36), (128, 62)])];
pub const EURO: &[Stroke] = &[Stroke::Arc((112, 100), 58, 225, 270), Stroke::Line(&[(34, 86), (112, 86)]), Stroke::Line(&[(34, 114), (104, 114)])];
