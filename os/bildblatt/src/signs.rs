// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeichen für „Bildschirmfoto“ und die Werkzeuge
use crate::sheet::Tool;
use grafik::sign::{self, Stroke};

/// Vier Ecken eines Suchers um eine Linse
pub const SHOT: &[Stroke] = &[Stroke::Line(&[(31, 69), (31, 49)]), Stroke::Arc((49, 49), 18, 270, 90), Stroke::Line(&[(49, 31), (69, 31)]), Stroke::Line(&[(131, 31), (151, 31)]), Stroke::Arc((151, 49), 18, 0, 90),
    Stroke::Line(&[(169, 49), (169, 69)]), Stroke::Line(&[(169, 131), (169, 151)]), Stroke::Arc((151, 151), 18, 90, 90), Stroke::Line(&[(151, 169), (131, 169)]), Stroke::Line(&[(69, 169), (49, 169)]),
    Stroke::Arc((49, 151), 18, 180, 90), Stroke::Line(&[(31, 151), (31, 131)]), Stroke::Arc((100, 100), 30, 0, 360)];
pub const UNDO: &[Stroke] = &[Stroke::Line(&[(44, 78), (125, 78)]), Stroke::Arc((125, 114), 36, 0, 180), Stroke::Line(&[(125, 150), (78, 150)]), Stroke::Line(&[(76, 47), (44, 78), (76, 109)])];
pub const REDO: &[Stroke] = &[Stroke::Line(&[(156, 78), (75, 78)]), Stroke::Arc((75, 114), 36, 180, 180), Stroke::Line(&[(75, 150), (122, 150)]), Stroke::Line(&[(124, 47), (156, 78), (124, 109)])];
pub const CLOCK: &[Stroke] = &[Stroke::Arc((100, 100), 66, 0, 360), Stroke::Line(&[(100, 60), (100, 102), (128, 118)])];
pub const TACK: &[Stroke] = &[Stroke::Line(&[(72, 34), (128, 34)]), Stroke::Line(&[(82, 34), (78, 92), (58, 116), (142, 116), (122, 92), (118, 34)]), Stroke::Line(&[(100, 116), (100, 170)])];
pub const DISK: &[Stroke] = &[Stroke::Line(&[(39, 39), (133, 39), (161, 67), (161, 161), (39, 161), (39, 39)]), Stroke::Line(&[(67, 39), (67, 78), (122, 78), (122, 39)]), Stroke::Line(&[(67, 161), (67, 117), (133, 117), (133, 161)])];
pub const COPY: &[Stroke] = &[Stroke::Line(&[(72, 72), (164, 72), (164, 164), (72, 164), (72, 72)]), Stroke::Line(&[(50, 128), (36, 128), (36, 36), (128, 36), (128, 50)])];
pub const AREA: &[Stroke] = &[Stroke::Line(&[(34, 58), (34, 34), (58, 34)]), Stroke::Line(&[(88, 34), (112, 34)]), Stroke::Line(&[(142, 34), (166, 34), (166, 58)]), Stroke::Line(&[(166, 88), (166, 112)]),
    Stroke::Line(&[(166, 142), (166, 166), (142, 166)]), Stroke::Line(&[(112, 166), (88, 166)]), Stroke::Line(&[(58, 166), (34, 166), (34, 142)]), Stroke::Line(&[(34, 112), (34, 88)])];
pub const WINDOW: &[Stroke] = &[Stroke::Line(&[(34, 40), (166, 40), (166, 160), (34, 160), (34, 40)]), Stroke::Line(&[(34, 72), (166, 72)])];
pub const ALL: &[Stroke] = &[Stroke::Line(&[(24, 50), (116, 50), (116, 126), (24, 126), (24, 50)]), Stroke::Line(&[(52, 150), (88, 150)]), Stroke::Line(&[(138, 70), (176, 70), (176, 126), (138, 126)]), Stroke::Line(&[(142, 150), (172, 150)])];
pub const POINTER: &[Stroke] = &[Stroke::Line(&[(58, 36), (58, 150), (88, 122), (108, 166), (128, 157), (109, 114), (148, 114), (58, 36)])];
const ARROW: &[Stroke] = &[Stroke::Line(&[(39, 161), (161, 39)]), Stroke::Line(&[(94, 39), (161, 39), (161, 106)])];
const FRAME: &[Stroke] = &[Stroke::Line(&[(33, 50), (167, 50), (167, 150), (33, 150), (33, 50)])];
const MARKER: &[Stroke] = &[Stroke::Line(&[(61, 117), (128, 39), (167, 72), (100, 150), (61, 150), (61, 117)]), Stroke::Line(&[(33, 172), (167, 172)])];
const TEXT: &[Stroke] = &[Stroke::Line(&[(44, 56), (44, 40), (156, 40), (156, 56)]), Stroke::Line(&[(100, 40), (100, 160)]), Stroke::Line(&[(78, 160), (122, 160)])];
const NUMBER: &[Stroke] = &[Stroke::Arc((100, 100), 67, 0, 360), Stroke::Line(&[(87, 80), (103, 69), (103, 131)])];
const RULER: &[Stroke] = &[Stroke::Line(&[(31, 131), (131, 31), (169, 69), (69, 169), (31, 131)]), Stroke::Line(&[(61, 102), (76, 117)]), Stroke::Line(&[(86, 78), (107, 99)]), Stroke::Line(&[(110, 53), (124, 68)])];
pub const DROPPER: &[Stroke] = &[Stroke::Line(&[(117, 50), (150, 83)]), Stroke::Line(&[(128, 61), (148, 41)]), Stroke::Curve([(148, 41), (162, 28), (182, 48), (169, 62)]), Stroke::Line(&[(169, 62), (149, 82)]),
    Stroke::Line(&[(120, 69), (42, 147), (36, 169), (58, 162), (136, 84)])];
const BLACK: &[Stroke] = &[Stroke::Line(&[(33, 56), (167, 56), (167, 144), (33, 144), (33, 56)]), Stroke::Line(&[(33, 106), (83, 56)]), Stroke::Line(&[(50, 144), (139, 56)]), Stroke::Line(&[(100, 144), (167, 78)])];
const PIXELS: &[Stroke] = &[Stroke::Line(&[(40, 40), (100, 40), (100, 100), (40, 100), (40, 40)]), Stroke::Line(&[(100, 100), (160, 100), (160, 160), (100, 160), (100, 100)]), Stroke::Dot((130, 70), 11), Stroke::Dot((70, 130), 11)];
/// Ein Tropfen
const BLUR: &[Stroke] = &[Stroke::Curve([(100, 30), (62, 76), (46, 98), (46, 118)]), Stroke::Arc((100, 118), 54, 90, 180), Stroke::Curve([(154, 118), (154, 98), (138, 76), (100, 30)])];
const CROP: &[Stroke] = &[Stroke::Line(&[(60, 28), (60, 140), (172, 140)]), Stroke::Line(&[(28, 60), (140, 60), (140, 172)])];

impl Tool {
    pub fn sign(self) -> &'static [Stroke] {
        match self {
            Tool::Arrow => ARROW,
            Tool::Frame => FRAME,
            Tool::Marker => MARKER,
            Tool::Pen => sign::PEN,
            Tool::Text => TEXT,
            Tool::Number => NUMBER,
            Tool::Ruler => RULER,
            Tool::Dropper => DROPPER,
            Tool::Black => BLACK,
            Tool::Pixels => PIXELS,
            Tool::Blur => BLUR,
            Tool::Crop => CROP,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Tool::Arrow => "Pfeil",
            Tool::Frame => "Rahmen",
            Tool::Marker => "Marker",
            Tool::Pen => "Stift",
            Tool::Text => "Text",
            Tool::Number => "Nummern",
            Tool::Ruler => "Lineal",
            Tool::Dropper => "Farbe aufnehmen",
            Tool::Black => "Schwärzen",
            Tool::Pixels => "Verpixeln",
            Tool::Blur => "Weichzeichnen",
            Tool::Crop => "Zuschneiden",
        }
    }
}
