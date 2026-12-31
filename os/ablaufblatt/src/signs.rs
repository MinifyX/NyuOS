// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeichen und Farben der Bausteine
use ablauf::Kind;
use grafik::{sign::{self, Stroke}, Color};

pub const CLOCK: &[Stroke] = &[Stroke::Curve([(100, 33), (137, 33), (167, 63), (167, 100)]), Stroke::Curve([(167, 100), (167, 137), (137, 167), (100, 167)]), Stroke::Curve([(100, 167), (63, 167), (33, 137), (33, 100)]), Stroke::Curve([(33, 100), (33, 63), (63, 33), (100, 33)]), Stroke::Line(&[(100, 64), (100, 100), (124, 116)])];
pub const DRIVE: &[Stroke] = &[Stroke::Line(&[(44, 33), (156, 33)]), Stroke::Curve([(156, 33), (162, 33), (167, 38), (167, 44)]), Stroke::Line(&[(167, 44), (167, 83), (33, 83), (33, 44)]), Stroke::Curve([(33, 44), (33, 38), (38, 33), (44, 33)]), Stroke::Line(&[(33, 117), (167, 117), (167, 156)]), Stroke::Curve([(167, 156), (167, 162), (162, 167), (156, 167)]), Stroke::Line(&[(156, 167), (44, 167)]), Stroke::Curve([(44, 167), (38, 167), (33, 162), (33, 156)]), Stroke::Line(&[(33, 156), (33, 117)]), Stroke::Dot((61, 59), 9), Stroke::Dot((61, 142), 9)];
pub const FLOW: &[Stroke] = &[Stroke::Line(&[(33, 144), (78, 100), (111, 133), (167, 67)])];
pub const FORK: &[Stroke] = &[Stroke::Line(&[(33, 100), (72, 100)]), Stroke::Curve([(72, 100), (106, 100), (106, 50), (139, 50)]), Stroke::Line(&[(139, 50), (167, 50)]), Stroke::Curve([(72, 100), (106, 100), (106, 150), (139, 150)]), Stroke::Line(&[(139, 150), (167, 150)]), Stroke::Line(&[(144, 28), (167, 50), (144, 72)]), Stroke::Line(&[(144, 128), (167, 150), (144, 172)])];
pub const LOOP: &[Stroke] = &[Stroke::Curve([(44, 83), (53, 61), (74, 46), (98, 45)]), Stroke::Curve([(98, 45), (122, 44), (145, 56), (156, 78)]), Stroke::Curve([(156, 117), (147, 139), (126, 154), (102, 155)]), Stroke::Curve([(102, 155), (78, 156), (55, 144), (44, 122)]), Stroke::Line(&[(159, 39), (159, 78), (120, 78)]), Stroke::Line(&[(41, 161), (41, 122), (80, 122)])];
pub const WAIT: &[Stroke] = &[Stroke::Line(&[(56, 28), (144, 28)]), Stroke::Line(&[(56, 172), (144, 172)]), Stroke::Curve([(67, 28), (67, 72), (133, 78), (133, 172)]), Stroke::Curve([(133, 28), (133, 72), (67, 78), (67, 172)])];
pub const WINDOW: &[Stroke] = &[Stroke::Line(&[(33, 39), (167, 39)]), Stroke::Curve([(167, 39), (173, 39), (178, 44), (178, 50)]), Stroke::Line(&[(178, 50), (178, 150)]), Stroke::Curve([(178, 150), (178, 156), (173, 161), (167, 161)]), Stroke::Line(&[(167, 161), (33, 161)]), Stroke::Curve([(33, 161), (27, 161), (22, 156), (22, 150)]), Stroke::Line(&[(22, 150), (22, 50)]), Stroke::Curve([(22, 50), (22, 44), (27, 39), (33, 39)]), Stroke::Line(&[(22, 78), (178, 78)])];
pub const PEN: &[Stroke] = &[Stroke::Line(&[(33, 167), (41, 130), (133, 38), (162, 67), (70, 159), (33, 167)])];
pub const BIN: &[Stroke] = &[Stroke::Line(&[(39, 56), (161, 56)]), Stroke::Line(&[(78, 56), (82, 37), (118, 37), (122, 56)]), Stroke::Line(&[(52, 56), (61, 161), (139, 161), (148, 56)])];
pub const FOLDER: &[Stroke] = &[Stroke::Line(&[(29, 56), (29, 151), (171, 151), (171, 64), (96, 64), (78, 47), (29, 47), (29, 56)])];
pub const NOTE: &[Stroke] = &[Stroke::Line(&[(50, 33), (94, 33), (94, 78), (50, 78), (50, 33)]), Stroke::Line(&[(117, 61), (161, 61), (161, 106), (117, 106), (117, 61)]), Stroke::Line(&[(50, 122), (94, 122), (94, 167), (50, 167), (50, 122)]), Stroke::Line(&[(94, 56), (117, 56)]), Stroke::Line(&[(94, 144), (117, 144)]), Stroke::Curve([(117, 144), (129, 144), (139, 134), (139, 122)]), Stroke::Line(&[(139, 122), (139, 106)])];
pub const COPY: &[Stroke] = &[Stroke::Line(&[(72, 72), (161, 72), (161, 161), (72, 161), (72, 72)]), Stroke::Line(&[(128, 72), (128, 39), (39, 39), (39, 128), (72, 128)])];
pub const FIT: &[Stroke] = &[Stroke::Line(&[(33, 39), (167, 39), (167, 161), (33, 161), (33, 39)]), Stroke::Line(&[(67, 106), (67, 72), (111, 72)])];
pub const UNDO: &[Stroke] = &[Stroke::Line(&[(44, 78), (127, 78)]), Stroke::Curve([(127, 78), (147, 78), (163, 94), (163, 114)]), Stroke::Curve([(163, 114), (163, 134), (147, 150), (127, 150)]), Stroke::Line(&[(127, 150), (89, 150)]), Stroke::Line(&[(76, 47), (44, 78), (76, 109)])];
pub const PROGRAM: &[Stroke] = &[Stroke::Line(&[(33, 39), (167, 39)]), Stroke::Curve([(167, 39), (173, 39), (178, 44), (178, 50)]), Stroke::Line(&[(178, 50), (178, 150)]), Stroke::Curve([(178, 150), (178, 156), (173, 161), (167, 161)]), Stroke::Line(&[(167, 161), (33, 161)]), Stroke::Curve([(33, 161), (27, 161), (22, 156), (22, 150)]), Stroke::Line(&[(22, 150), (22, 50)]), Stroke::Curve([(22, 50), (22, 44), (27, 39), (33, 39)]), Stroke::Line(&[(83, 72), (83, 128), (128, 100), (83, 72)])];
pub const VALUE: &[Stroke] = &[Stroke::Line(&[(78, 39), (67, 39)]), Stroke::Curve([(67, 39), (57, 39), (50, 46), (50, 56)]), Stroke::Line(&[(50, 56), (50, 83), (33, 100), (50, 117), (50, 144)]), Stroke::Curve([(50, 144), (50, 154), (57, 161), (67, 161)]), Stroke::Line(&[(67, 161), (78, 161)]), Stroke::Line(&[(122, 39), (133, 39)]), Stroke::Curve([(133, 39), (143, 39), (150, 46), (150, 56)]), Stroke::Line(&[(150, 56), (150, 83), (167, 100), (150, 117), (150, 144)]), Stroke::Curve([(150, 144), (150, 154), (143, 161), (133, 161)]), Stroke::Line(&[(133, 161), (122, 161)])];
pub const STOP: &[Stroke] = &[Stroke::Line(&[(61, 61), (139, 61), (139, 139), (61, 139), (61, 61)])];

pub fn of(kind: Kind) -> (&'static [Stroke], Color) {
    match kind {
        Kind::Clock => (CLOCK, 0xe58a2b),
        Kind::Logon => (sign::PERSON, 0x1f9d76),
        Kind::Idle => (sign::MOON, 0x5b6ad0),
        Kind::File => (FOLDER, 0x2f8fe0),
        Kind::Drive => (DRIVE, 0x6d6b76),
        Kind::Program => (PROGRAM, 0x7a48dd),
        Kind::Hand => (sign::PLAY, crate::COLOR),
        Kind::Open => (WINDOW, 0x2f8fe0),
        Kind::Command => (sign::PROMPT, 0x2a4f8f),
        Kind::Move => (FOLDER, 0x2f8fe0),
        Kind::Copy => (COPY, 0x2a9db0),
        Kind::Rename => (PEN, 0x2f8fe0),
        Kind::Bin => (BIN, 0x6d6b76),
        Kind::Notify => (sign::BELL, 0xe58a2b),
        Kind::Web => (sign::GLOBE, 0x1f9d76),
        Kind::Note => (NOTE, 0x2a9db0),
        Kind::If => (FORK, 0xc9731a),
        Kind::Each => (LOOP, 0xc9731a),
        Kind::Wait => (WAIT, 0xc9731a),
    }
}
