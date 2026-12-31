// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeichen, die nur „Malen“ braucht
use crate::state::Tool;
use grafik::sign::{self, Stroke};

pub const PALETTE: &[Stroke] = &[Stroke::Curve([(100, 31), (142, 31), (171, 58), (171, 91)]), Stroke::Curve([(171, 91), (171, 113), (154, 126), (134, 126)]), Stroke::Line(&[(134, 126), (120, 126)]), Stroke::Curve([(120, 126), (109, 126), (103, 136), (109, 144)]), Stroke::Curve([(109, 144), (114, 154), (109, 169), (96, 169)]), Stroke::Curve([(96, 169), (58, 169), (29, 139), (29, 100)]), Stroke::Curve([(29, 100), (29, 61), (61, 31), (100, 31)]), Stroke::Dot((66, 94), 9), Stroke::Dot((89, 63), 9), Stroke::Dot((124, 69), 9)];
pub const BRUSH: &[Stroke] = &[Stroke::Line(&[(164, 36), (92, 103), (109, 120), (164, 36)]), Stroke::Curve([(84, 114), (68, 111), (54, 120), (52, 136)]), Stroke::Curve([(52, 136), (51, 147), (46, 154), (34, 158)]), Stroke::Curve([(34, 158), (60, 171), (103, 167), (100, 132)])];
pub const ERASER: &[Stroke] = &[Stroke::Line(&[(78, 161), (36, 119), (110, 44), (161, 96), (96, 161), (78, 161)]), Stroke::Line(&[(73, 81), (124, 132)]), Stroke::Line(&[(89, 161), (167, 161)])];
pub const SMEAR: &[Stroke] = &[Stroke::Curve([(33, 139), (56, 94), (78, 94), (89, 122)]), Stroke::Curve([(89, 122), (100, 150), (122, 150), (133, 117)]), Stroke::Curve([(133, 117), (144, 83), (156, 72), (167, 67)])];
pub const LIQUID: &[Stroke] = &[Stroke::Curve([(33, 67), (56, 44), (78, 44), (100, 67)]), Stroke::Curve([(100, 67), (122, 89), (144, 89), (167, 67)]), Stroke::Curve([(33, 111), (56, 89), (78, 89), (100, 111)]), Stroke::Curve([(100, 111), (122, 133), (144, 133), (167, 111)]), Stroke::Curve([(33, 156), (56, 133), (78, 133), (100, 156)]), Stroke::Curve([(100, 156), (122, 178), (144, 178), (167, 156)])];
pub const FILL: &[Stroke] = &[Stroke::Line(&[(89, 40), (152, 103), (97, 159), (33, 96), (96, 33), (89, 40)]), Stroke::Line(&[(37, 98), (146, 98)]), Stroke::Curve([(167, 136), (174, 147), (179, 153), (179, 159)]), Stroke::Curve([(179, 159), (179, 166), (173, 171), (167, 171)]), Stroke::Curve([(167, 171), (160, 171), (154, 166), (154, 159)]), Stroke::Curve([(154, 159), (154, 153), (159, 147), (167, 136)])];
pub const GRADIENT: &[Stroke] = &[Stroke::Line(&[(33, 44), (167, 44), (167, 156), (33, 156), (33, 44)]), Stroke::Line(&[(67, 44), (67, 156)]), Stroke::Line(&[(92, 44), (92, 156)]), Stroke::Line(&[(111, 44), (111, 156)])];
pub const MOVE: &[Stroke] = &[Stroke::Line(&[(100, 31), (100, 169)]), Stroke::Line(&[(31, 100), (169, 100)]), Stroke::Line(&[(80, 50), (100, 31), (120, 50)]), Stroke::Line(&[(80, 150), (100, 169), (120, 150)]), Stroke::Line(&[(50, 80), (31, 100), (50, 120)]), Stroke::Line(&[(150, 80), (169, 100), (150, 120)])];
pub const ELLIPSE: &[Stroke] = &[Stroke::Curve([(100, 39), (139, 39), (167, 66), (167, 100)]), Stroke::Curve([(167, 100), (167, 134), (139, 161), (100, 161)]), Stroke::Curve([(100, 161), (61, 161), (33, 134), (33, 100)]), Stroke::Curve([(33, 100), (33, 66), (61, 39), (100, 39)])];
pub const EYE_SHUT: &[Stroke] = &[Stroke::Curve([(28, 83), (47, 111), (70, 126), (100, 126)]), Stroke::Curve([(100, 126), (130, 126), (153, 111), (172, 83)]), Stroke::Line(&[(48, 108), (33, 127)]), Stroke::Line(&[(100, 126), (100, 150)]), Stroke::Line(&[(152, 108), (167, 127)])];
pub const FILTER: &[Stroke] = &[Stroke::Line(&[(33, 56), (100, 56)]), Stroke::Line(&[(144, 56), (167, 56)]), Stroke::Line(&[(122, 37), (122, 74)]), Stroke::Line(&[(33, 100), (56, 100)]), Stroke::Line(&[(100, 100), (167, 100)]), Stroke::Line(&[(78, 81), (78, 119)]), Stroke::Line(&[(33, 144), (111, 144)]), Stroke::Line(&[(156, 144), (167, 144)]), Stroke::Line(&[(133, 126), (133, 163)])];
pub const LAYERS: &[Stroke] = &[Stroke::Line(&[(100, 31), (172, 69), (100, 107), (28, 69), (100, 31)]), Stroke::Line(&[(28, 103), (100, 141), (172, 103)]), Stroke::Line(&[(28, 137), (100, 172), (172, 137)])];
pub const COPY: &[Stroke] = &[Stroke::Line(&[(72, 72), (161, 72), (161, 161), (72, 161), (72, 72)]), Stroke::Line(&[(44, 128), (39, 128), (39, 39), (128, 39), (128, 44)])];
pub const MIRROR: &[Stroke] = &[Stroke::Line(&[(67, 39), (67, 161)]), Stroke::Line(&[(39, 67), (67, 39), (94, 67)]), Stroke::Line(&[(133, 161), (133, 39)]), Stroke::Line(&[(106, 133), (133, 161), (161, 133)])];
pub const SCISSORS: &[Stroke] = &[Stroke::Curve([(56, 36), (68, 36), (78, 46), (78, 58)]), Stroke::Curve([(78, 58), (78, 70), (68, 80), (56, 80)]), Stroke::Curve([(56, 80), (43, 80), (33, 70), (33, 58)]), Stroke::Curve([(33, 58), (33, 46), (43, 36), (56, 36)]), Stroke::Curve([(56, 120), (68, 120), (78, 130), (78, 142)]), Stroke::Curve([(78, 142), (78, 154), (68, 164), (56, 164)]), Stroke::Curve([(56, 164), (43, 164), (33, 154), (33, 142)]), Stroke::Curve([(33, 142), (33, 130), (43, 120), (56, 120)]), Stroke::Line(&[(73, 72), (162, 144)]), Stroke::Line(&[(73, 128), (162, 56)])];
pub const SIZE: &[Stroke] = &[Stroke::Line(&[(31, 42), (169, 42), (169, 158), (31, 158), (31, 42)]), Stroke::Line(&[(67, 122), (67, 78), (111, 78)])];
pub const SYMMETRY: &[Stroke] = &[Stroke::Line(&[(100, 28), (100, 172)]), Stroke::Line(&[(78, 61), (31, 144), (78, 144), (78, 61)]), Stroke::Line(&[(122, 61), (169, 144), (122, 144), (122, 61)])];

impl Tool {
    pub fn sign(self) -> &'static [Stroke] {
        use bildblatt::sheet::Tool as Shared;
        match self {
            Tool::Pen => sign::PEN,
            Tool::Brush => BRUSH,
            Tool::Eraser => ERASER,
            Tool::Smear => SMEAR,
            Tool::Liquid => LIQUID,
            Tool::Fill => FILL,
            Tool::Gradient => GRADIENT,
            Tool::Dropper => Shared::Dropper.sign(),
            Tool::Text => Shared::Text.sign(),
            Tool::Move => MOVE,
            Tool::Line => LINE,
            Tool::Arrow => Shared::Arrow.sign(),
            Tool::Frame => Shared::Frame.sign(),
            Tool::Ellipse => ELLIPSE,
            Tool::Crop => Shared::Crop.sign(),
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Tool::Pen => "Stift",
            Tool::Brush => "Pinsel",
            Tool::Eraser => "Radierer",
            Tool::Smear => "Verwischen",
            Tool::Liquid => "Verflüssigen",
            Tool::Fill => "Füllen",
            Tool::Gradient => "Farbverlauf",
            Tool::Dropper => "Farbe aufnehmen",
            Tool::Text => "Text",
            Tool::Move => "Ebene verschieben",
            Tool::Line => "Linie",
            Tool::Arrow => "Pfeil",
            Tool::Frame => "Rechteck",
            Tool::Ellipse => "Kreis",
            Tool::Crop => "Zuschneiden",
        }
    }
}
const LINE: &[Stroke] = &[Stroke::Line(&[(39, 161), (161, 39)])];
