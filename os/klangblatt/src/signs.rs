// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeichen, die nur der Player braucht
use grafik::{sign::Stroke, Canvas, Color, Path, Rect};

pub const EFFECT: &[Stroke] = &[Stroke::Curve([(100, 67), (118, 67), (133, 82), (133, 100)]), Stroke::Curve([(133, 100), (133, 118), (118, 133), (100, 133)]), Stroke::Curve([(100, 133), (82, 133), (67, 118), (67, 100)]), Stroke::Curve([(67, 100), (67, 82), (82, 67), (100, 67)]), Stroke::Line(&[(100, 20), (100, 40)]), Stroke::Line(&[(100, 160), (100, 180)]), Stroke::Line(&[(20, 100), (40, 100)]), Stroke::Line(&[(160, 100), (180, 100)]), Stroke::Line(&[(43, 43), (58, 58)]), Stroke::Line(&[(142, 142), (157, 157)]), Stroke::Line(&[(157, 43), (142, 58)]), Stroke::Line(&[(58, 142), (43, 157)])];
pub const PREVIOUS: &[Stroke] = &[Stroke::Line(&[(56, 50), (56, 150)]), Stroke::Line(&[(156, 50), (83, 100), (156, 150), (156, 50)])];
pub const NEXT: &[Stroke] = &[Stroke::Line(&[(144, 50), (144, 150)]), Stroke::Line(&[(44, 50), (117, 100), (44, 150), (44, 50)])];
pub const LOUD: &[Stroke] = &[Stroke::Line(&[(33, 80), (61, 80), (100, 47), (100, 153), (61, 120), (33, 120), (33, 80)]), Stroke::Curve([(131, 76), (146, 90), (146, 110), (131, 124)]), Stroke::Curve([(152, 56), (178, 81), (178, 119), (152, 144)])];
pub const QUIET: &[Stroke] = &[Stroke::Line(&[(33, 80), (61, 80), (100, 47), (100, 153), (61, 120), (33, 120), (33, 80)]), Stroke::Line(&[(133, 78), (178, 122)]), Stroke::Line(&[(178, 78), (133, 122)])];
pub const TRACKS: &[Stroke] = &[Stroke::Line(&[(33, 89), (33, 111)]), Stroke::Line(&[(67, 61), (67, 139)]), Stroke::Line(&[(100, 33), (100, 167)]), Stroke::Line(&[(133, 67), (133, 133)]), Stroke::Line(&[(167, 89), (167, 111)])];
pub const TEXT: &[Stroke] = &[Stroke::Line(&[(39, 39), (161, 39)]), Stroke::Curve([(161, 39), (170, 39), (178, 46), (178, 56)]), Stroke::Line(&[(178, 56), (178, 144)]), Stroke::Curve([(178, 144), (178, 154), (170, 161), (161, 161)]), Stroke::Line(&[(161, 161), (39, 161)]), Stroke::Curve([(39, 161), (30, 161), (22, 154), (22, 144)]), Stroke::Line(&[(22, 144), (22, 56)]), Stroke::Curve([(22, 56), (22, 46), (30, 39), (39, 39)]), Stroke::Line(&[(56, 128), (94, 128)]), Stroke::Line(&[(117, 128), (144, 128)]), Stroke::Line(&[(56, 98), (111, 98)]), Stroke::Line(&[(133, 98), (144, 98)])];
pub const TUNE: &[Stroke] = &[Stroke::Line(&[(33, 56), (100, 56)]), Stroke::Line(&[(144, 56), (167, 56)]), Stroke::Line(&[(122, 37), (122, 74)]), Stroke::Line(&[(33, 100), (56, 100)]), Stroke::Line(&[(100, 100), (167, 100)]), Stroke::Line(&[(78, 81), (78, 119)]), Stroke::Line(&[(33, 144), (111, 144)]), Stroke::Line(&[(156, 144), (167, 144)]), Stroke::Line(&[(133, 126), (133, 163)])];
pub const QUEUE: &[Stroke] = &[Stroke::Line(&[(33, 50), (167, 50)]), Stroke::Line(&[(33, 94), (111, 94)]), Stroke::Line(&[(33, 139), (111, 139)]), Stroke::Line(&[(139, 100), (178, 126), (139, 151), (139, 100)])];
pub const WHOLE: &[Stroke] = &[Stroke::Line(&[(33, 78), (33, 44)]), Stroke::Curve([(33, 44), (33, 38), (38, 33), (44, 33)]), Stroke::Line(&[(44, 33), (78, 33)]), Stroke::Line(&[(122, 33), (156, 33)]), Stroke::Curve([(156, 33), (162, 33), (167, 38), (167, 44)]), Stroke::Line(&[(167, 44), (167, 78)]), Stroke::Line(&[(167, 122), (167, 156)]), Stroke::Curve([(167, 156), (167, 162), (162, 167), (156, 167)]), Stroke::Line(&[(156, 167), (122, 167)]), Stroke::Line(&[(78, 167), (44, 167)]), Stroke::Curve([(44, 167), (38, 167), (33, 162), (33, 156)]), Stroke::Line(&[(33, 156), (33, 122)])];
pub const WINDOWED: &[Stroke] = &[Stroke::Line(&[(78, 33), (78, 67)]), Stroke::Curve([(78, 67), (78, 73), (73, 78), (67, 78)]), Stroke::Line(&[(67, 78), (33, 78)]), Stroke::Line(&[(167, 78), (133, 78)]), Stroke::Curve([(133, 78), (127, 78), (122, 73), (122, 67)]), Stroke::Line(&[(122, 67), (122, 33)]), Stroke::Line(&[(122, 167), (122, 133)]), Stroke::Curve([(122, 133), (122, 127), (127, 122), (133, 122)]), Stroke::Line(&[(133, 122), (167, 122)]), Stroke::Line(&[(33, 122), (67, 122)]), Stroke::Curve([(67, 122), (73, 122), (78, 127), (78, 133)]), Stroke::Line(&[(78, 133), (78, 167)])];
pub const SHELF: &[Stroke] = &[Stroke::Line(&[(44, 33), (156, 33)]), Stroke::Curve([(156, 33), (165, 33), (172, 41), (172, 50)]), Stroke::Line(&[(172, 50), (172, 150)]), Stroke::Curve([(172, 150), (172, 159), (165, 167), (156, 167)]), Stroke::Line(&[(156, 167), (44, 167)]), Stroke::Curve([(44, 167), (35, 167), (28, 159), (28, 150)]), Stroke::Line(&[(28, 150), (28, 50)]), Stroke::Curve([(28, 50), (28, 41), (35, 33), (44, 33)]), Stroke::Line(&[(78, 33), (78, 167)])];
pub const HOME: &[Stroke] = &[Stroke::Line(&[(33, 94), (100, 39), (167, 94)]), Stroke::Line(&[(50, 83), (50, 161), (150, 161), (150, 83)]), Stroke::Line(&[(83, 161), (83, 117), (117, 117), (117, 161)])];
pub const MARK: &[Stroke] = &[Stroke::Line(&[(56, 33), (144, 33), (144, 167), (100, 133), (56, 167), (56, 33)])];
pub const REPEAT: &[Stroke] = &[Stroke::Line(&[(33, 89), (33, 78)]), Stroke::Curve([(33, 78), (33, 62), (46, 50), (61, 50)]), Stroke::Line(&[(61, 50), (167, 50)]), Stroke::Line(&[(139, 22), (167, 50), (139, 78)]), Stroke::Line(&[(167, 111), (167, 122)]), Stroke::Curve([(167, 122), (167, 138), (154, 150), (139, 150)]), Stroke::Line(&[(139, 150), (33, 150)]), Stroke::Line(&[(61, 178), (33, 150), (61, 122)])];
pub const SHUFFLE: &[Stroke] = &[Stroke::Line(&[(33, 56), (61, 56), (128, 144), (167, 144)]), Stroke::Line(&[(33, 144), (61, 144), (80, 119)]), Stroke::Line(&[(109, 81), (128, 56), (167, 56)]), Stroke::Line(&[(144, 33), (167, 56), (144, 78)]), Stroke::Line(&[(144, 122), (167, 144), (144, 167)])];
pub const TILES: &[Stroke] = &[Stroke::Line(&[(33, 33), (89, 33), (89, 89), (33, 89), (33, 33)]), Stroke::Line(&[(111, 33), (167, 33), (167, 89), (111, 89), (111, 33)]), Stroke::Line(&[(33, 111), (89, 111), (89, 167), (33, 167), (33, 111)]), Stroke::Line(&[(111, 111), (167, 111), (167, 167), (111, 167), (111, 111)])];
pub const SORT: &[Stroke] = &[Stroke::Line(&[(61, 39), (61, 161)]), Stroke::Line(&[(33, 133), (61, 161), (89, 133)]), Stroke::Line(&[(139, 161), (139, 39)]), Stroke::Line(&[(111, 67), (139, 39), (167, 67)])];
pub const KEYS: &[Stroke] = &[Stroke::Line(&[(33, 56), (167, 56)]), Stroke::Curve([(167, 56), (173, 56), (178, 61), (178, 67)]), Stroke::Line(&[(178, 67), (178, 133)]), Stroke::Curve([(178, 133), (178, 139), (173, 144), (167, 144)]), Stroke::Line(&[(167, 144), (33, 144)]), Stroke::Curve([(33, 144), (27, 144), (22, 139), (22, 133)]), Stroke::Line(&[(22, 133), (22, 67)]), Stroke::Curve([(22, 67), (22, 61), (27, 56), (33, 56)]), Stroke::Dot((56, 86), 9), Stroke::Dot((86, 86), 9), Stroke::Dot((116, 86), 9), Stroke::Dot((144, 86), 9), Stroke::Line(&[(67, 116), (133, 116)])];
pub const DISC: &[Stroke] = &[Stroke::Curve([(100, 28), (140, 28), (172, 60), (172, 100)]), Stroke::Curve([(172, 100), (172, 140), (140, 172), (100, 172)]), Stroke::Curve([(100, 172), (60, 172), (28, 140), (28, 100)]), Stroke::Curve([(28, 100), (28, 60), (60, 28), (100, 28)]), Stroke::Curve([(100, 81), (110, 81), (119, 90), (119, 100)]), Stroke::Curve([(119, 100), (119, 110), (110, 119), (100, 119)]), Stroke::Curve([(100, 119), (90, 119), (81, 110), (81, 100)]), Stroke::Curve([(81, 100), (81, 90), (90, 81), (100, 81)])];
pub const PERSON: &[Stroke] = &[Stroke::Curve([(100, 33), (117, 33), (131, 47), (131, 64)]), Stroke::Curve([(131, 64), (131, 82), (117, 96), (100, 96)]), Stroke::Curve([(100, 96), (83, 96), (69, 82), (69, 64)]), Stroke::Curve([(69, 64), (69, 47), (83, 33), (100, 33)]), Stroke::Curve([(39, 167), (47, 133), (69, 117), (100, 117)]), Stroke::Curve([(100, 117), (131, 117), (153, 133), (161, 167)])];
pub const GLASS: &[Stroke] = &[Stroke::Curve([(89, 36), (118, 36), (141, 59), (141, 88)]), Stroke::Curve([(141, 88), (141, 117), (118, 140), (89, 140)]), Stroke::Curve([(89, 140), (60, 140), (37, 117), (37, 88)]), Stroke::Curve([(37, 88), (37, 59), (60, 36), (89, 36)]), Stroke::Line(&[(128, 128), (168, 168)])];

/// Dreieck oder zwei Balken, ausgefüllt, `size` hoch in der Mitte von `area`
pub fn play(canvas: &mut Canvas, area: &Rect, size: i32, runs: bool, color: Color) {
    let (x, y) = ((area.left + area.right) * 128, (area.top + area.bottom) * 128);
    let to = |part: i32| part * size * 256 / 200;
    let mut path = Path::default();
    if runs {
        for left in [-62, 18] {
            let (left, right, top, bottom, soft) = (x + to(left), x + to(left + 44), y - to(76), y + to(76), to(14));
            path.go(left + soft, top);
            path.line(right - soft, top);
            path.quad((right, top), (right, top + soft));
            path.line(right, bottom - soft);
            path.quad((right, bottom), (right - soft, bottom));
            path.line(left + soft, bottom);
            path.quad((left, bottom), (left, bottom - soft));
            path.line(left, top + soft);
            path.quad((left, top), (left + soft, top));
        }
    } else {
        // Etwas nach rechts, sonst wirkt es verrutscht.
        path.go(x - to(46), y - to(68));
        path.quad((x - to(46), y - to(86)), (x - to(30), y - to(77)));
        path.line(x + to(76), y - to(12));
        path.quad((x + to(94), y), (x + to(76), y + to(12)));
        path.line(x - to(30), y + to(77));
        path.quad((x - to(46), y + to(86)), (x - to(46), y + to(68)));
    }
    path.close();
    canvas.path(path, color);
}
