// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeichen für Timer und Wecker, aus dem Entwurf. Maße wie bei `sign`.
use crate::sign::Stroke;

/// Pizza
pub const PIZZA: &[Stroke] = &[
    Stroke::Line(&[(100, 179), (27, 57)]), Stroke::Curve([(27, 57), (70, 26), (130, 26), (173, 57)]), Stroke::Line(&[(173, 57), (100, 179)]),
    Stroke::Curve([(39, 78), (77, 53), (123, 53), (161, 78)]), Stroke::Arc((81, 100), 10, 0, 360), Stroke::Arc((117, 108), 10, 0, 360),
    Stroke::Line(&[(100, 139), (100, 140)]),
];
/// Tee
pub const TEA: &[Stroke] = &[
    Stroke::Line(&[(38, 79), (142, 79), (142, 122)]), Stroke::Curve([(142, 122), (142, 146), (123, 164), (100, 164)]),
    Stroke::Line(&[(100, 164), (79, 164)]), Stroke::Curve([(79, 164), (56, 164), (38, 146), (38, 122)]), Stroke::Line(&[(38, 122), (38, 79)]),
    Stroke::Line(&[(142, 92), (154, 92)]), Stroke::Curve([(154, 92), (166, 92), (175, 101), (175, 113)]),
    Stroke::Curve([(175, 113), (175, 124), (166, 133), (154, 133)]), Stroke::Line(&[(154, 133), (140, 133)]),
    Stroke::Curve([(71, 54), (60, 43), (81, 38), (71, 25)]), Stroke::Curve([(106, 54), (95, 43), (116, 38), (106, 25)]),
];
/// Wäsche
pub const LAUNDRY: &[Stroke] = &[
    Stroke::Line(&[(54, 25), (146, 25)]), Stroke::Curve([(146, 25), (157, 25), (167, 34), (167, 46)]), Stroke::Line(&[(167, 46), (167, 154)]),
    Stroke::Curve([(167, 154), (167, 166), (157, 175), (146, 175)]), Stroke::Line(&[(146, 175), (54, 175)]),
    Stroke::Curve([(54, 175), (43, 175), (33, 166), (33, 154)]), Stroke::Line(&[(33, 154), (33, 46)]),
    Stroke::Curve([(33, 46), (33, 34), (43, 25), (54, 25)]), Stroke::Line(&[(54, 25), (54, 25)]), Stroke::Arc((100, 113), 39, 0, 360),
    Stroke::Line(&[(63, 52), (63, 52)]), Stroke::Line(&[(88, 52), (88, 52)]), Stroke::Line(&[(125, 52), (142, 52)]),
    Stroke::Curve([(67, 116), (78, 106), (88, 124), (100, 116)]), Stroke::Curve([(100, 116), (112, 108), (122, 106), (133, 116)]),
];
/// Nudeln
pub const PASTA: &[Stroke] = &[
    Stroke::Line(&[(38, 88), (162, 88), (162, 138)]), Stroke::Curve([(162, 138), (162, 154), (149, 167), (133, 167)]),
    Stroke::Line(&[(133, 167), (67, 167)]), Stroke::Curve([(67, 167), (51, 167), (38, 154), (38, 138)]), Stroke::Line(&[(38, 138), (38, 88)]),
    Stroke::Line(&[(21, 107), (38, 107)]), Stroke::Line(&[(162, 107), (179, 107)]), Stroke::Curve([(33, 88), (37, 66), (64, 54), (100, 54)]),
    Stroke::Curve([(100, 54), (136, 54), (163, 66), (167, 88)]), Stroke::Line(&[(100, 54), (100, 38)]), Stroke::Line(&[(88, 36), (112, 36)]),
];
/// Pause
pub const SOFA: &[Stroke] = &[
    Stroke::Line(&[(42, 92), (42, 67)]), Stroke::Curve([(42, 67), (42, 55), (51, 46), (62, 46)]), Stroke::Line(&[(63, 46), (138, 46)]),
    Stroke::Curve([(138, 46), (149, 46), (158, 55), (158, 67)]), Stroke::Line(&[(158, 67), (158, 92)]), Stroke::Line(&[(61, 117), (61, 107)]),
    Stroke::Curve([(61, 107), (61, 97), (53, 90), (44, 90)]), Stroke::Curve([(44, 90), (35, 90), (28, 97), (28, 107)]),
    Stroke::Line(&[(28, 107), (28, 133)]), Stroke::Curve([(28, 133), (28, 143), (35, 150), (44, 150)]), Stroke::Line(&[(44, 150), (156, 150)]),
    Stroke::Curve([(156, 150), (165, 150), (172, 143), (172, 133)]), Stroke::Line(&[(172, 133), (172, 107)]),
    Stroke::Curve([(172, 107), (172, 97), (165, 90), (156, 90)]), Stroke::Curve([(156, 90), (147, 90), (139, 97), (139, 107)]),
    Stroke::Line(&[(139, 107), (139, 117), (61, 117)]), Stroke::Line(&[(50, 150), (50, 162)]), Stroke::Line(&[(150, 150), (150, 162)]),
];
/// Besprechung
pub const TALK: &[Stroke] = &[
    Stroke::Curve([(33, 46), (33, 39), (39, 33), (46, 33)]), Stroke::Line(&[(46, 33), (113, 33)]),
    Stroke::Curve([(113, 33), (119, 33), (125, 39), (125, 46)]), Stroke::Line(&[(125, 46), (125, 88)]),
    Stroke::Curve([(125, 88), (125, 94), (119, 100), (113, 100)]), Stroke::Line(&[(113, 100), (75, 100), (50, 123), (50, 100), (46, 100)]),
    Stroke::Curve([(46, 100), (39, 100), (33, 94), (33, 88)]), Stroke::Line(&[(33, 88), (33, 46)]), Stroke::Line(&[(150, 75), (154, 75)]),
    Stroke::Curve([(154, 75), (161, 75), (167, 81), (167, 88)]), Stroke::Line(&[(167, 88), (167, 129)]),
    Stroke::Curve([(167, 129), (167, 136), (161, 142), (154, 142)]), Stroke::Line(&[(154, 142), (150, 142), (150, 165), (125, 142), (100, 142)]),
];
/// Stream
pub const STREAM: &[Stroke] = &[
    Stroke::Arc((100, 100), 18, 0, 360), Stroke::Curve([(67, 133), (48, 115), (48, 85), (67, 67)]),
    Stroke::Curve([(133, 67), (152, 85), (152, 115), (133, 133)]), Stroke::Curve([(43, 157), (28, 142), (20, 121), (20, 100)]),
    Stroke::Curve([(20, 100), (20, 79), (28, 58), (43, 43)]), Stroke::Curve([(157, 43), (172, 58), (180, 79), (180, 100)]),
    Stroke::Curve([(180, 100), (180, 121), (172, 142), (157, 157)]),
];
/// Nickerchen
pub const NAP: &[Stroke] = &[
    Stroke::Curve([(162, 121), (139, 127), (114, 120), (97, 102)]), Stroke::Curve([(97, 102), (80, 85), (74, 59), (82, 36)]),
    Stroke::Curve([(82, 36), (51, 44), (30, 73), (33, 105)]), Stroke::Curve([(33, 105), (35, 137), (59, 162), (91, 166)]),
    Stroke::Curve([(91, 166), (123, 170), (153, 151), (162, 121)]), Stroke::Line(&[(162, 121), (162, 121)]),
    Stroke::Line(&[(121, 33), (154, 33), (121, 71), (154, 71)]),
];
/// Fokus
pub const HEADPHONES: &[Stroke] = &[
    Stroke::Line(&[(33, 129), (33, 100)]), Stroke::Curve([(33, 100), (33, 63), (63, 33), (100, 33)]),
    Stroke::Curve([(100, 33), (137, 33), (167, 63), (167, 100)]), Stroke::Line(&[(167, 100), (167, 129)]), Stroke::Line(&[(33, 121), (48, 121)]),
    Stroke::Curve([(48, 121), (54, 121), (58, 125), (58, 131)]), Stroke::Line(&[(58, 131), (58, 157)]),
    Stroke::Curve([(58, 157), (58, 162), (54, 167), (48, 167)]), Stroke::Line(&[(48, 167), (43, 167)]),
    Stroke::Curve([(43, 167), (38, 167), (33, 162), (33, 157)]), Stroke::Line(&[(33, 157), (33, 121)]), Stroke::Line(&[(167, 121), (152, 121)]),
    Stroke::Curve([(152, 121), (146, 121), (142, 125), (142, 131)]), Stroke::Line(&[(142, 131), (142, 157)]),
    Stroke::Curve([(142, 157), (142, 162), (146, 167), (152, 167)]), Stroke::Line(&[(152, 167), (157, 167)]),
    Stroke::Curve([(157, 167), (162, 167), (167, 162), (167, 157)]), Stroke::Line(&[(167, 157), (167, 121)]),
];
/// Timer
pub const TIMER: &[Stroke] = &[
    Stroke::Arc((100, 113), 60, 0, 360), Stroke::Line(&[(100, 113), (100, 77)]), Stroke::Line(&[(79, 25), (121, 25)]),
    Stroke::Line(&[(148, 61), (160, 48)]),
];
/// Reiter Wecker
pub const ALARM: &[Stroke] = &[
    Stroke::Arc((100, 110), 58, 0, 360), Stroke::Line(&[(100, 80), (100, 112), (120, 124)]), Stroke::Line(&[(30, 55), (55, 32)]),
    Stroke::Line(&[(170, 55), (145, 32)]),
];
/// Reiter Timer
pub const COOK: &[Stroke] = &[
    Stroke::Arc((100, 112), 58, 0, 360), Stroke::Line(&[(100, 112), (100, 78)]), Stroke::Line(&[(80, 28), (120, 28)]),
    Stroke::Line(&[(148, 58), (160, 46)]),
];
/// Reiter Stoppuhr
pub const WATCH: &[Stroke] = &[
    Stroke::Arc((100, 100), 68, 0, 360), Stroke::Line(&[(100, 60), (100, 100), (74, 126)]),
];
/// Reiter Welt
pub const WORLD: &[Stroke] = &[
    Stroke::Arc((100, 100), 68, 0, 360), Stroke::Line(&[(32, 100), (168, 100)]), Stroke::Curve([(100, 32), (140, 72), (140, 128), (100, 168)]),
    Stroke::Curve([(100, 168), (60, 128), (60, 72), (100, 32)]),
];
/// Lautsprecher
pub const SPEAKER: &[Stroke] = &[
    Stroke::Line(&[(32, 80), (32, 120), (61, 120), (100, 152), (100, 48), (61, 80), (32, 80)]),
    Stroke::Curve([(128, 75), (141, 89), (141, 111), (128, 125)]), Stroke::Curve([(150, 53), (176, 79), (176, 121), (150, 147)]),
];
/// Pfeil zurück
pub const RETURN: &[Stroke] = &[
    Stroke::Line(&[(80, 50), (35, 95), (80, 140)]), Stroke::Line(&[(35, 95), (120, 95)]), Stroke::Curve([(120, 95), (145, 95), (165, 115), (165, 140)]),
    Stroke::Line(&[(165, 140), (165, 155)]),
];
/// Papierkorb
pub const THROW: &[Stroke] = &[
    Stroke::Line(&[(42, 58), (158, 58)]), Stroke::Line(&[(83, 33), (117, 33)]), Stroke::Line(&[(58, 58), (65, 158), (135, 158), (142, 58)]),
    Stroke::Line(&[(88, 88), (88, 129)]), Stroke::Line(&[(113, 88), (113, 129)]),
];
/// Weitergeben
pub const SHARE: &[Stroke] = &[
    Stroke::Line(&[(100, 30), (100, 120)]), Stroke::Line(&[(65, 65), (100, 30), (135, 65)]), Stroke::Line(&[(40, 115), (40, 160), (160, 160), (160, 115)]),
];
/// Von vorn
pub const AGAIN: &[Stroke] = &[
    Stroke::Curve([(155, 70), (137, 42), (102, 32), (72, 46)]), Stroke::Curve([(72, 46), (43, 60), (28, 94), (39, 125)]),
    Stroke::Curve([(39, 125), (49, 157), (81, 175), (113, 169)]), Stroke::Curve([(113, 169), (145, 162), (167, 133), (165, 100)]),
    Stroke::Line(&[(160, 35), (160, 70), (125, 70)]),
];
/// Weniger
pub const MINUS: &[Stroke] = &[
    Stroke::Line(&[(45, 100), (155, 100)]),
];
/// Kreuz
pub const CROSS: &[Stroke] = &[Stroke::Line(&[(60, 60), (140, 140)]), Stroke::Line(&[(140, 60), (60, 140)])];

/// Bild zu einem Timer. Eigene Namen, in denen eine Vorlage steckt, bekommen ihres.
pub fn picture(name: &str) -> &'static [Stroke] {
    let name = name.to_lowercase();
    const PICTURES: [(&str, &[Stroke]); 9] = [("pizza", PIZZA), ("tee", TEA), ("nudel", PASTA), ("wäsche", LAUNDRY), ("pause", SOFA),
        ("nickerchen", NAP), ("besprechung", TALK), ("stream", STREAM), ("fokus", HEADPHONES)];
    PICTURES.iter().find(|picture| name.contains(picture.0)).map_or(TIMER, |picture| picture.1)
}
