// SPDX-License-Identifier: GPL-2.0-or-later
//! Kleine Zeichen aus Strichen mit runden Enden, wie sie im Design stehen: 20 mal 20 groß, Maße in Zehnteln davon.
use crate::{logo::{angle, around, length, TURN}, mix, pointer::rainbow, Canvas, Color, Path, Rect};
use alloc::vec::Vec;

type Place = (i32, i32);
#[derive(PartialEq)]
pub enum Stroke {
    Line(&'static [Place]),
    /// Anfang, zwei Griffe, Ende
    Curve([Place; 4]),
    /// Mitte, Radius, Anfang und Länge in Grad, von oben im Uhrzeigersinn
    Arc(Place, i32, i32, i32),
    /// Ausgefüllt
    Dot(Place, i32),
}
pub const EYE: &[Stroke] = &[Stroke::Curve([(20, 100), (50, 50), (70, 50), (100, 50)]), Stroke::Curve([(100, 50), (130, 50), (150, 50), (180, 100)]),
    Stroke::Curve([(180, 100), (150, 150), (130, 150), (100, 150)]), Stroke::Curve([(100, 150), (70, 150), (50, 150), (20, 100)]), Stroke::Arc((100, 100), 23, 0, 360)];
pub const FORWARD: &[Stroke] = &[Stroke::Line(&[(80, 55), (125, 100), (80, 145)])];
pub const DOWN: &[Stroke] = &[Stroke::Line(&[(55, 80), (100, 125), (145, 80)])];
pub const UP: &[Stroke] = &[Stroke::Line(&[(55, 120), (100, 75), (145, 120)])];
pub const BACK: &[Stroke] = &[Stroke::Line(&[(120, 55), (75, 100), (120, 145)])];
pub const CHECK: &[Stroke] = &[Stroke::Curve([(46, 107), (61, 116), (74, 131), (84, 148)]), Stroke::Curve([(84, 148), (100, 110), (124, 76), (156, 51)])];
pub const MORE: &[Stroke] = &[Stroke::Dot((45, 100), 16), Stroke::Dot((100, 100), 16), Stroke::Dot((155, 100), 16)];
pub const RESTART: &[Stroke] = &[Stroke::Arc((100, 100), 62, 90, 313), Stroke::Line(&[(164, 29), (164, 63), (130, 63)])];
pub const POWER: &[Stroke] = &[Stroke::Line(&[(100, 28), (100, 92)]), Stroke::Arc((100, 108), 64, 38, 284)];
pub const LOCK: &[Stroke] = &[Stroke::Line(&[(58, 88), (142, 88)]), Stroke::Arc((142, 100), 12, 0, 90), Stroke::Line(&[(154, 100), (154, 154)]),
    Stroke::Arc((142, 154), 12, 90, 90), Stroke::Line(&[(142, 166), (58, 166)]), Stroke::Arc((58, 154), 12, 180, 90), Stroke::Line(&[(46, 154), (46, 100)]),
    Stroke::Arc((58, 100), 12, 270, 90), Stroke::Line(&[(68, 86), (68, 64)]), Stroke::Arc((100, 64), 32, 270, 180), Stroke::Line(&[(132, 64), (132, 86)])];
/// Tür mit einem Pfeil hinaus
pub const SIGN_OUT: &[Stroke] = &[Stroke::Line(&[(80, 34), (50, 34), (42, 42), (42, 158), (50, 166), (80, 166)]), Stroke::Line(&[(84, 100), (164, 100)]),
    Stroke::Line(&[(134, 70), (164, 100), (134, 130)])];
/// Eingabezeile und Papierkorb, für ihre Symbole im Dock
pub const PROMPT: &[Stroke] = &[Stroke::Line(&[(48, 74), (78, 100), (48, 126)]), Stroke::Line(&[(100, 130), (148, 130)])];
pub const BIN: &[Stroke] = &[Stroke::Line(&[(52, 66), (148, 66)]), Stroke::Line(&[(84, 66), (84, 52), (116, 52), (116, 66)]),
    Stroke::Line(&[(64, 66), (71, 150), (129, 150), (136, 66)]), Stroke::Line(&[(88, 90), (88, 126)]), Stroke::Line(&[(112, 90), (112, 126)])];
pub const PLUS: &[Stroke] = &[Stroke::Line(&[(100, 50), (100, 150)]), Stroke::Line(&[(50, 100), (150, 100)])];
pub const PEN: &[Stroke] = &[Stroke::Line(&[(40, 160), (48, 126), (130, 44), (140, 40), (150, 44), (156, 50), (160, 60), (156, 70), (74, 152), (40, 160)]),
    Stroke::Line(&[(116, 58), (142, 84)])];
pub const SUN: &[Stroke] = &[Stroke::Arc((100, 100), 32, 0, 360), Stroke::Line(&[(100, 26), (100, 42)]), Stroke::Line(&[(100, 158), (100, 174)]),
    Stroke::Line(&[(26, 100), (42, 100)]), Stroke::Line(&[(158, 100), (174, 100)]), Stroke::Line(&[(48, 48), (59, 59)]),
    Stroke::Line(&[(141, 141), (152, 152)]), Stroke::Line(&[(152, 48), (141, 59)]), Stroke::Line(&[(59, 141), (48, 152)])];
pub const MOON: &[Stroke] = &[Stroke::Arc((145, 55), 68, 164, 122), Stroke::Arc((99, 101), 68, 106, 238)];
/// Pfeil auf einen Strich: herunterladen
pub const LOAD: &[Stroke] = &[Stroke::Line(&[(100, 30), (100, 118)]), Stroke::Line(&[(62, 84), (100, 122), (138, 84)]), Stroke::Line(&[(38, 162), (162, 162)])];
pub const BELL: &[Stroke] = &[Stroke::Line(&[(50, 135), (50, 90)]), Stroke::Arc((100, 90), 50, 270, 180), Stroke::Line(&[(150, 90), (150, 135), (162, 150), (38, 150), (50, 135)]),
    Stroke::Line(&[(83, 172), (117, 172)])];
/// Weltkugel: das Netz oder ein Browser ohne eigenes Zeichen
pub const GLOBE: &[Stroke] = &[Stroke::Arc((100, 100), 72, 0, 360), Stroke::Line(&[(28, 100), (172, 100)]), Stroke::Curve([(100, 28), (150, 70), (150, 130), (100, 172)]),
    Stroke::Curve([(100, 28), (50, 70), (50, 130), (100, 172)])];
/// Anhänger mit Loch: ein Tag
pub const TAG: &[Stroke] = &[Stroke::Line(&[(38, 44), (96, 38), (166, 108), (108, 166), (38, 96), (38, 44)]), Stroke::Arc((72, 72), 5, 0, 360)];
/// Drei verbundene Kästchen: ein Netzwerkadapter
pub const NET: &[Stroke] = &[Stroke::Line(&[(74, 30), (126, 30), (126, 72), (74, 72), (74, 30)]), Stroke::Line(&[(28, 128), (80, 128), (80, 170), (28, 170), (28, 128)]),
    Stroke::Line(&[(120, 128), (172, 128), (172, 170), (120, 170), (120, 128)]), Stroke::Line(&[(100, 72), (100, 100)]), Stroke::Line(&[(54, 128), (54, 100), (146, 100), (146, 128)])];
pub const INFO: &[Stroke] = &[Stroke::Arc((100, 100), 72, 0, 360), Stroke::Line(&[(100, 92), (100, 136)]), Stroke::Dot((100, 65), 9)];
pub const WARNING: &[Stroke] = &[Stroke::Arc((100, 100), 72, 0, 360), Stroke::Line(&[(100, 62), (100, 106)]), Stroke::Dot((100, 134), 9)];
/// Womit man sich anmeldet: Ziffernfeld, Finger, Gesicht, Sicherheitsschlüssel und Tastatur
/// Letztes Zeichen löschen
pub const WIPE: &[Stroke] = &[Stroke::Line(&[(72, 46), (166, 46), (166, 154), (72, 154), (26, 100), (72, 46)]), Stroke::Line(&[(98, 80), (138, 120)]), Stroke::Line(&[(138, 80), (98, 120)])];
/// Wer noch keinen Namen genannt hat
pub const PERSON: &[Stroke] = &[Stroke::Arc((100, 72), 34, 0, 360), Stroke::Curve([(38, 166), (42, 116), (158, 116), (162, 166)])];
pub const PIN: &[Stroke] = &[Stroke::Dot((50, 50), 13), Stroke::Dot((100, 50), 13), Stroke::Dot((150, 50), 13), Stroke::Dot((50, 100), 13), Stroke::Dot((100, 100), 13),
    Stroke::Dot((150, 100), 13), Stroke::Dot((50, 150), 13), Stroke::Dot((100, 150), 13), Stroke::Dot((150, 150), 13)];
pub const FINGER: &[Stroke] = &[Stroke::Arc((100, 100), 60, 287, 120), Stroke::Curve([(160, 93), (162, 112), (160, 130), (155, 146)]), Stroke::Curve([(40, 113), (40, 126), (38, 136), (34, 145)]),
    Stroke::Curve([(67, 159), (73, 144), (75, 129), (75, 105)]), Stroke::Arc((100, 105), 25, 270, 180), Stroke::Curve([(125, 105), (125, 131), (122, 151), (114, 170)]),
    Stroke::Curve([(100, 105), (100, 133), (97, 152), (88, 171)])];
pub const FACE: &[Stroke] = &[Stroke::Line(&[(35, 68), (35, 48)]), Stroke::Arc((48, 48), 13, 270, 90), Stroke::Line(&[(48, 35), (68, 35)]), Stroke::Line(&[(132, 35), (152, 35)]),
    Stroke::Arc((152, 48), 13, 0, 90), Stroke::Line(&[(165, 48), (165, 68)]), Stroke::Line(&[(165, 132), (165, 152)]), Stroke::Arc((152, 152), 13, 90, 90), Stroke::Line(&[(152, 165), (132, 165)]),
    Stroke::Line(&[(68, 165), (48, 165)]), Stroke::Arc((48, 152), 13, 180, 90), Stroke::Line(&[(35, 152), (35, 132)]), Stroke::Line(&[(74, 77), (74, 88)]), Stroke::Line(&[(126, 77), (126, 88)]),
    Stroke::Curve([(73, 123), (89, 137), (111, 137), (127, 123)])];
pub const KEY: &[Stroke] = &[Stroke::Arc((65, 100), 33, 0, 360), Stroke::Line(&[(98, 100), (170, 100)]), Stroke::Line(&[(140, 100), (140, 128)]), Stroke::Line(&[(168, 100), (168, 120)])];
pub const KEYBOARD: &[Stroke] = &[Stroke::Line(&[(48, 60), (152, 60)]), Stroke::Arc((152, 80), 20, 0, 90), Stroke::Line(&[(172, 80), (172, 120)]), Stroke::Arc((152, 120), 20, 90, 90),
    Stroke::Line(&[(152, 140), (48, 140)]), Stroke::Arc((48, 120), 20, 180, 90), Stroke::Line(&[(28, 120), (28, 80)]), Stroke::Arc((48, 80), 20, 270, 90),
    Stroke::Dot((62, 100), 11), Stroke::Dot((100, 100), 11), Stroke::Dot((138, 100), 11)];

/// Zahnrad: Einstellungen
pub const GEAR: &[Stroke] = &[Stroke::Line(&[(86, 48), (88, 26), (112, 26), (114, 48), (127, 53), (144, 39), (161, 56), (147, 73), (152, 86), (174, 88), (174, 112), (152, 114),
    (147, 127), (161, 144), (144, 161), (127, 147), (114, 152), (112, 174), (88, 174), (86, 152), (73, 147), (56, 161), (39, 144), (53, 127),
    (48, 114), (26, 112), (26, 88), (48, 86), (53, 73), (39, 56), (56, 39), (73, 53), (86, 48)]), Stroke::Arc((100, 100), 24, 0, 360)];
/// Zwei Regler: Einstellungen, wo daneben schon ein Zahnrad steht
pub const SLIDERS: &[Stroke] = &[Stroke::Line(&[(35, 60), (105, 60)]), Stroke::Arc((125, 60), 20, 0, 360), Stroke::Line(&[(145, 60), (165, 60)]),
    Stroke::Line(&[(35, 140), (55, 140)]), Stroke::Arc((75, 140), 20, 0, 360), Stroke::Line(&[(95, 140), (165, 140)])];
pub const BOLT: &[Stroke] = &[Stroke::Line(&[(110, 28), (48, 112), (92, 112), (90, 172), (152, 88), (108, 88), (110, 28)])];
/// Sprechblase mit drei Punkten, steht für KI-Agenten
pub const BUBBLE: &[Stroke] = &[Stroke::Line(&[(46, 46), (154, 46)]), Stroke::Arc((154, 62), 16, 0, 90), Stroke::Line(&[(170, 62), (170, 118)]), Stroke::Arc((154, 118), 16, 90, 90),
    Stroke::Line(&[(154, 134), (92, 134), (62, 162), (62, 134), (46, 134)]), Stroke::Arc((46, 118), 16, 180, 90), Stroke::Line(&[(30, 118), (30, 62)]), Stroke::Arc((46, 62), 16, 270, 90),
    Stroke::Dot((68, 90), 9), Stroke::Dot((100, 90), 9), Stroke::Dot((132, 90), 9)];
/// Etwas in Bewegung: ein Ball, und was er hinter sich lässt
pub const CALM: &[Stroke] = &[Stroke::Arc((126, 100), 42, 0, 360), Stroke::Line(&[(34, 68), (72, 68)]), Stroke::Line(&[(24, 100), (62, 100)]), Stroke::Line(&[(34, 132), (72, 132)])];
pub const PILL: &[Stroke] = &[Stroke::Line(&[(66, 62), (134, 62)]), Stroke::Arc((134, 100), 38, 0, 180), Stroke::Line(&[(134, 138), (66, 138)]), Stroke::Arc((66, 100), 38, 180, 180)];

/// Bildschirm auf einem Fuß
pub const SCREEN: &[Stroke] = &[Stroke::Line(&[(30, 42), (170, 42), (170, 132), (30, 132), (30, 42)]), Stroke::Line(&[(100, 132), (100, 162)]), Stroke::Line(&[(66, 162), (134, 162)])];
/// Flaches Laufwerk mit Lämpchen
pub const DRIVE: &[Stroke] = &[Stroke::Line(&[(28, 68), (172, 68), (172, 132), (28, 132), (28, 68)]), Stroke::Dot((142, 100), 11)];
/// Lautsprecher mit einer Welle
pub const SOUND: &[Stroke] = &[Stroke::Line(&[(36, 80), (66, 80), (102, 48), (102, 152), (66, 120), (36, 120), (36, 80)]), Stroke::Curve([(130, 74), (148, 90), (148, 110), (130, 126)])];
/// Dasselbe mit zwei Wellen, und stumm
pub const SOUND_LOUD: &[Stroke] = &[Stroke::Line(&[(36, 80), (66, 80), (102, 48), (102, 152), (66, 120), (36, 120), (36, 80)]), Stroke::Curve([(126, 78), (140, 91), (140, 109), (126, 122)]),
    Stroke::Curve([(146, 56), (174, 80), (174, 120), (146, 144)])];
pub const SOUND_OFF: &[Stroke] = &[Stroke::Line(&[(36, 80), (66, 80), (102, 48), (102, 152), (66, 120), (36, 120), (36, 80)]), Stroke::Line(&[(130, 82), (166, 118)]), Stroke::Line(&[(166, 82), (130, 118)])];
/// Mikrofon
pub const MICROPHONE: &[Stroke] = &[Stroke::Arc((100, 58), 24, 270, 180), Stroke::Line(&[(124, 58), (124, 96)]), Stroke::Arc((100, 96), 24, 90, 180), Stroke::Line(&[(76, 96), (76, 58)]),
    Stroke::Arc((100, 96), 48, 90, 180), Stroke::Line(&[(100, 144), (100, 172)])];
/// Dasselbe durchgestrichen
pub const MICROPHONE_OFF: &[Stroke] = &[Stroke::Arc((100, 58), 24, 270, 180), Stroke::Line(&[(124, 58), (124, 96)]), Stroke::Arc((100, 96), 24, 90, 180), Stroke::Line(&[(76, 96), (76, 58)]),
    Stroke::Arc((100, 96), 48, 90, 180), Stroke::Line(&[(100, 144), (100, 172)]), Stroke::Line(&[(44, 36), (156, 160)])];
/// Spiel, Gespräch und Musik
pub const GAMEPAD: &[Stroke] = &[Stroke::Line(&[(62, 60), (138, 60)]), Stroke::Curve([(138, 60), (172, 60), (180, 100), (180, 128)]), Stroke::Curve([(180, 128), (180, 156), (152, 152), (136, 124)]),
    Stroke::Line(&[(136, 124), (64, 124)]), Stroke::Curve([(64, 124), (48, 152), (20, 156), (20, 128)]), Stroke::Curve([(20, 128), (20, 100), (28, 60), (62, 60)]),
    Stroke::Line(&[(68, 78), (68, 106)]), Stroke::Line(&[(54, 92), (82, 92)]), Stroke::Dot((124, 100), 8), Stroke::Dot((142, 84), 8)];
pub const HEADSET: &[Stroke] = &[Stroke::Line(&[(34, 118), (34, 100)]), Stroke::Arc((100, 100), 66, 270, 180), Stroke::Line(&[(166, 100), (166, 118)]),
    Stroke::Line(&[(34, 112), (60, 112), (60, 156), (34, 156), (34, 112)]), Stroke::Line(&[(166, 112), (140, 112), (140, 156), (166, 156), (166, 112)])];
pub const NOTE: &[Stroke] = &[Stroke::Line(&[(78, 146), (78, 52), (156, 36), (156, 130)]), Stroke::Line(&[(78, 82), (156, 66)]), Stroke::Arc((58, 146), 20, 0, 360), Stroke::Arc((136, 130), 20, 0, 360)];
/// Baustein mit Beinchen
pub const CHIP: &[Stroke] = &[Stroke::Line(&[(58, 58), (142, 58), (142, 142), (58, 142), (58, 58)]), Stroke::Line(&[(82, 30), (82, 58)]), Stroke::Line(&[(118, 30), (118, 58)]),
    Stroke::Line(&[(82, 142), (82, 170)]), Stroke::Line(&[(118, 142), (118, 170)]), Stroke::Line(&[(30, 82), (58, 82)]), Stroke::Line(&[(30, 118), (58, 118)]),
    Stroke::Line(&[(142, 82), (170, 82)]), Stroke::Line(&[(142, 118), (170, 118)])];

/// Taschenrechner
pub const SUM: &[Stroke] = &[Stroke::Line(&[(52, 32), (148, 32), (148, 168), (52, 168), (52, 32)]), Stroke::Line(&[(74, 64), (126, 64)]), Stroke::Dot((76, 102), 9), Stroke::Dot((100, 102), 9),
    Stroke::Dot((124, 102), 9), Stroke::Dot((76, 136), 9), Stroke::Dot((100, 136), 9), Stroke::Dot((124, 136), 9)];
/// Lupe
pub const LENS: &[Stroke] = &[Stroke::Arc((88, 88), 48, 0, 360), Stroke::Line(&[(124, 124), (164, 164)])];
/// Küchenuhr: Ring mit Knopf und Zeiger
pub const TIMER: &[Stroke] = &[Stroke::Arc((100, 112), 58, 0, 360), Stroke::Line(&[(82, 30), (118, 30)]), Stroke::Line(&[(100, 30), (100, 54)]), Stroke::Line(&[(100, 112), (100, 78)]), Stroke::Line(&[(100, 112), (124, 124)])];
/// Drawing pin, and the same crossed out
pub const NAIL: &[Stroke] = &[Stroke::Line(&[(72, 33), (128, 33)]), Stroke::Line(&[(81, 33), (81, 80), (56, 111), (144, 111), (119, 80), (119, 33)]), Stroke::Line(&[(100, 111), (100, 167)])];
pub const NAIL_OFF: &[Stroke] = &[Stroke::Line(&[(72, 33), (128, 33)]), Stroke::Line(&[(119, 33), (119, 80), (144, 111), (94, 111)]), Stroke::Line(&[(81, 61), (81, 80), (56, 111), (72, 111)]),
    Stroke::Line(&[(100, 111), (100, 167)]), Stroke::Line(&[(33, 33), (167, 167)])];
/// Dreieck: los
pub const PLAY: &[Stroke] = &[Stroke::Line(&[(70, 48), (150, 100), (70, 152), (70, 48)])];
pub const DIRECTORY: &[Stroke] = &[Stroke::Line(&[(30, 60), (43, 47), (75, 47), (90, 65), (157, 65), (170, 78), (170, 142), (157, 155), (43, 155), (30, 142), (30, 60)])];
/// Fenster mit einer Eingabezeile
pub const CONSOLE: &[Stroke] = &[Stroke::Line(&[(48, 40), (152, 40)]), Stroke::Arc((152, 58), 18, 0, 90), Stroke::Line(&[(170, 58), (170, 142)]), Stroke::Arc((152, 142), 18, 90, 90),
    Stroke::Line(&[(152, 160), (48, 160)]), Stroke::Arc((48, 142), 18, 180, 90), Stroke::Line(&[(30, 142), (30, 58)]), Stroke::Arc((48, 58), 18, 270, 90),
    Stroke::Line(&[(60, 80), (82, 100), (60, 120)]), Stroke::Line(&[(105, 125), (140, 125)])];
pub const SHIELD: &[Stroke] = &[Stroke::Line(&[(100, 30), (160, 52), (160, 95)]), Stroke::Curve([(160, 95), (160, 132), (135, 157), (100, 170)]),
    Stroke::Curve([(100, 170), (65, 157), (40, 132), (40, 95)]), Stroke::Line(&[(40, 95), (40, 52), (100, 30)])];
/// Verlauf, wie im Systemmonitor
pub const PULSE: &[Stroke] = &[Stroke::Line(&[(28, 100), (62, 100), (84, 48), (116, 152), (138, 100), (172, 100)])];
/// Liste mit Punkten davor
pub const LIST: &[Stroke] = &[Stroke::Dot((42, 55), 9), Stroke::Dot((42, 100), 9), Stroke::Dot((42, 145), 9), Stroke::Line(&[(72, 55), (166, 55)]), Stroke::Line(&[(72, 100), (166, 100)]),
    Stroke::Line(&[(72, 145), (166, 145)])];

/// Zeichnet es `size` Punkte groß. Die Striche sind bei 20 Punkten 1,6 breit.
pub fn sign(canvas: &mut Canvas, strokes: &[Stroke], left: i32, top: i32, size: i32, color: Color) {
    drawn(canvas, strokes, left, top, size, color, 16);
}
/// Wie es dem Netz geht
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Link {
    #[default]
    Fine,
    /// Ein bunter Ring dreht sich, so weit ist er. Ein Kreis ist `TURN`.
    Busy(i64),
    /// Verbunden, aber dahinter antwortet niemand
    Blind,
    Off,
}
/// Farben der Punkte und dessen, was darin steht
const WARNS: (Color, Color) = (0xf59e0b, 0x1b1200);
const FAILS: (Color, Color) = (0xe5484d, 0xffffff);
/// Drei verbundene Rechner, das Zeichen fürs Netz
pub fn network(canvas: &mut Canvas, left: i32, top: i32, size: i32, color: Color) {
    linked(canvas, left, top, size, color, Link::Fine);
}
/// Dasselbe, und rechts oben steht, was nicht stimmt. Der Punkt ragt ein Zehntel hinaus.
pub fn linked(canvas: &mut Canvas, left: i32, top: i32, size: i32, color: Color, link: Link) {
    let scale = canvas.scale();
    let (left, top, size) = (scale.to(left), scale.to(top), scale.size(size));
    // In Zehnteln, das ganze Zeichen ist 180 breit
    let to = |(x, y): (i32, i32)| (left * 256 + x * size / 180, top * 256 + y * size / 180);
    let boxes = [(60, 20), (15, 110), (105, 110)].map(|(x, y)| {
        let mut path = Path::default();
        path.rounded(Rect::sized(x, y, 60, 50), 10, 10);
        path.mapped(to)
    });
    let mut lines = Path::default();
    lines.polygon([(83, 70), (97, 70), (97, 86), (142, 86), (142, 110), (128, 110), (128, 100), (52, 100), (52, 110), (38, 110), (38, 86), (83, 86)].map(|(x, y)| to((x * 256, y * 256))));
    let shapes = boxes.into_iter().chain([lines]);
    if link == Link::Fine {
        return shapes.for_each(|path| canvas.real().path(path, color));
    }
    let unit = |value: i32| i64::from(value) * i64::from(size) * 256 / 180;
    let middle = (i64::from(left) * 256 + unit(150), i64::from(top) * 256 + unit(42));
    let from_middle = |x: i32, y: i32| (i64::from(x) * 256 + 128 - middle.0, i64::from(y) * 256 + 128 - middle.1);
    // Wie viel eines Punktes in 256steln drin liegt, `distance` ist sein Abstand zum Rand
    let part = |distance: i64| (128 - distance).clamp(0, 256) as u32;
    let faint = match link { Link::Busy(_) => 115, Link::Off => 97, _ => 256 };
    let mut canvas = canvas.real();
    for path in shapes {
        let mask = path.fill(&canvas.visible());
        canvas.rows(&mask.bounds, |y, first, row| {
            let cover = &mask.row(y)[(first - mask.bounds.left) as usize..];
            for ((x, pixel), &cover) in (first..).zip(row).zip(cover) {
                // Rund um den Punkt bleibt es frei.
                let (x, y) = from_middle(x, y);
                let free = 256 - part(length(x, y) - unit(50));
                *pixel = mix(*pixel, color, u32::from(cover) * faint * free >> 16);
            }
        });
    }
    let round = |reach: i32| Rect::new(((middle.0 - unit(reach)) >> 8) as i32 - 1, ((middle.1 - unit(reach)) >> 8) as i32 - 1, ((middle.0 + unit(reach)) >> 8) as i32 + 2, ((middle.1 + unit(reach)) >> 8) as i32 + 2);
    let (back, ink) = match link {
        Link::Busy(turn) => {
            const LONG: i64 = TURN * 3 / 4;
            let (radius, half) = (unit(32), unit(15) / 2);
            let tips = [turn, turn + LONG].map(|at| around(at, radius));
            return canvas.rows(&round(40), |y, first, row| for (x, pixel) in (first..).zip(row) {
                let (x, y) = from_middle(x, y);
                let near = (length(x, y) - radius).abs();
                *pixel = mix(*pixel, color, part(near - half) * 41 >> 8);
                let along = (angle(x, y) - turn).rem_euclid(TURN);
                let (near, at) = if along <= LONG { (near, along) } else {
                    let [first, last] = tips.map(|tip| length(x - tip.0, y - tip.1));
                    if first < last { (first, 0) } else { (last, LONG) }
                };
                *pixel = mix(*pixel, rainbow(at * 5 * 256 / LONG), part(near - half));
            });
        }
        Link::Blind => WARNS,
        _ => FAILS,
    };
    // Abstand zu einem Strich mit runden Enden
    let line = |(x, y): (i64, i64), [(a, b), (c, d)]: [(i32, i32); 2]| {
        let ((a, b), (c, d)) = ((unit(a), unit(b)), (unit(c), unit(d)));
        let (wide, high) = (c - a, d - b);
        let along = ((x - a) * wide + (y - b) * high).clamp(0, wide * wide + high * high);
        let whole = (wide * wide + high * high).max(1);
        length(x - a - wide * along / whole, y - b - high * along / whole)
    };
    canvas.rows(&round(40), |y, first, row| for (x, pixel) in (first..).zip(row) {
        let at = from_middle(x, y);
        *pixel = mix(*pixel, back, part(length(at.0, at.1) - unit(40)));
        let inside = if link == Link::Blind { (line(at, [(0, -22), (0, 4)]) - unit(13) / 2).min(length(at.0, at.1 - unit(21)) - unit(15) / 2) }
            else { line(at, [(-15, -15), (15, 15)]).min(line(at, [(15, -15), (-15, 15)])) - unit(13) / 2 };
        *pixel = mix(*pixel, ink, part(inside));
    });
}
/// `wide` ist die Breite der Striche, wie die Maße in 200steln der Seite.
pub fn drawn(canvas: &mut Canvas, strokes: &[Stroke], left: i32, top: i32, size: i32, color: Color, wide: i32) {
    let scale = canvas.scale();
    let (left, top, size) = (scale.to(left), scale.to(top), scale.size(size));
    // In 1/256 echten Punkten, die Ecke liegt bei 0
    let to = |value: i32| i64::from(value) * i64::from(size) * 256 / 200;
    let place = |(x, y): Place| (to(x), to(y));
    let (mut lines, mut dots) = (Vec::new(), Vec::new());
    for stroke in strokes {
        let mut points = Vec::new();
        match *stroke {
            Stroke::Line(all) => points.extend(all.iter().map(|&at| place(at))),
            Stroke::Curve(all) => {
                let [a, b, c, d] = all.map(place);
                points.extend((0..=12i64).map(|t| {
                    let s = 12 - t;
                    let part = |a: i64, b: i64, c: i64, d: i64| (s * s * s * a + 3 * s * s * t * b + 3 * s * t * t * c + t * t * t * d) / 1728;
                    (part(a.0, b.0, c.0, d.0), part(a.1, b.1, c.1, d.1))
                }));
            }
            Stroke::Arc(middle, radius, from, length) => {
                let (middle, steps) = (place(middle), (length / 10).max(1));
                points.extend((0..=steps).map(|i| {
                    let (x, y) = around(i64::from(from * steps + length * i) * TURN / i64::from(360 * steps), to(radius));
                    (middle.0 + x, middle.1 + y)
                }));
            }
            Stroke::Dot(middle, radius) => dots.push((place(middle), to(radius))),
        }
        lines.extend(points.windows(2).map(|two| (two[0], two[1])));
    }
    let half = to(wide / 2).max(150);
    // Weiter weg färbt ein Strich nichts mehr. Die 2 sind Luft fürs Runden.
    let reach = half + 128 + 2;
    let mut near: Vec<(Line, i64, i64)> = Vec::with_capacity(lines.len());
    canvas.real().rows(&Rect::sized(left, top, size, size), |y, first, row| {
        let y = i64::from(y - top) * 256 + 128;
        near.clear();
        near.extend(lines.iter().filter(|(a, b)| (a.1.min(b.1) - reach..=a.1.max(b.1) + reach).contains(&y)).map(|&(a, b)| ((a, b), a.0.min(b.0) - reach, a.0.max(b.0) + reach)));
        if near.is_empty() && dots.is_empty() {
            return;
        }
        for (x, pixel) in (first..).zip(row) {
            let x = i64::from(x - left) * 256 + 128;
            // Die Wurzel braucht nur der nächste.
            let line = near.iter().filter(|one| (one.1..=one.2).contains(&x)).map(|one| away((x, y), one.0)).min().map_or(-256, |square| half - root(square));
            let dot = dots.iter().map(|&(middle, radius)| radius - length(x - middle.0, y - middle.1)).max().unwrap_or(-256);
            *pixel = mix(*pixel, color, (128 + line.max(dot)).clamp(0, 255) as u32);
        }
    });
}
type Line = ((i64, i64), (i64, i64));
/// Abstand zu einer Strecke, im Quadrat
fn away((x, y): (i64, i64), (a, b): Line) -> i64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let whole = (dx * dx + dy * dy).max(1);
    let part = ((x - a.0) * dx + (y - a.1) * dy).clamp(0, dx * dx + dy * dy);
    // An den Enden braucht es das Teilen nicht.
    let (x, y) = if part == 0 { (x - a.0, y - a.1) } else if part == whole { (x - b.0, y - b.1) } else { (x - a.0 - dx * part / whole, y - a.1 - dy * part / whole) };
    x * x + y * y
}
fn root(square: i64) -> i64 {
    (square as u64).isqrt() as i64
}
