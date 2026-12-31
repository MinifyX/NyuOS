// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeichen fürs Wohlbefinden, im Programm und auf den Karten des Schreibtischs
use crate::{clocks as signs, sign::{self, Stroke}, Color};

/// Halt
pub const HAND: &[Stroke] = &[Stroke::Line(&[(58, 112), (58, 66)]), Stroke::Arc((70, 66), 12, 270, 180), Stroke::Line(&[(82, 96), (82, 48)]), Stroke::Arc((94, 48), 12, 270, 180), Stroke::Line(&[(106, 96), (106, 56)]),
    Stroke::Arc((118, 56), 12, 270, 180), Stroke::Line(&[(130, 98), (130, 72)]), Stroke::Arc((142, 72), 12, 270, 180), Stroke::Line(&[(154, 72), (154, 122)]), Stroke::Curve([(154, 122), (154, 172), (92, 188), (64, 148)]),
    Stroke::Line(&[(64, 148), (38, 114)]), Stroke::Curve([(38, 114), (32, 102), (48, 92), (58, 106)])];
/// Aufstehen
pub const WALK: &[Stroke] = &[Stroke::Dot((107, 36), 15), Stroke::Line(&[(100, 75), (87, 120), (115, 140), (122, 175)]), Stroke::Line(&[(87, 120), (75, 145), (55, 170)]), Stroke::Line(&[(65, 105), (75, 85), (100, 75), (115, 95), (140, 102)])];
/// Trinken
pub const DROP: &[Stroke] = &[Stroke::Curve([(100, 30), (100, 30), (150, 82), (150, 117)]), Stroke::Arc((100, 117), 50, 90, 180), Stroke::Curve([(50, 117), (50, 82), (100, 30), (100, 30)])];
pub const HEART: &[Stroke] = &[Stroke::Curve([(100, 165), (100, 165), (35, 126), (35, 82)]), Stroke::Curve([(35, 82), (35, 44), (84, 34), (100, 69)]), Stroke::Curve([(100, 69), (116, 34), (165, 44), (165, 82)]),
    Stroke::Curve([(165, 82), (165, 126), (100, 165), (100, 165)])];
/// Durchatmen: Kreise, die größer werden
pub const BREEZE: &[Stroke] = &[Stroke::Dot((100, 100), 24), Stroke::Arc((100, 100), 48, 0, 360), Stroke::Arc((100, 100), 76, 0, 360)];
/// Wach bleiben: eine Tasse, die dampft
pub const CUP: &[Stroke] = &[Stroke::Line(&[(38, 80), (142, 80), (142, 128)]), Stroke::Line(&[(38, 80), (38, 128)]), Stroke::Arc((106, 128), 36, 90, 90), Stroke::Line(&[(106, 164), (74, 164)]),
    Stroke::Arc((74, 128), 36, 180, 90), Stroke::Arc((142, 106), 22, 0, 180), Stroke::Line(&[(72, 34), (72, 56)]), Stroke::Line(&[(108, 34), (108, 56)])];
const CAMERA: &[Stroke] = &[Stroke::Line(&[(66, 32), (134, 32)]), Stroke::Arc((134, 66), 34, 0, 90), Stroke::Line(&[(168, 66), (168, 134)]), Stroke::Arc((134, 134), 34, 90, 90), Stroke::Line(&[(134, 168), (66, 168)]),
    Stroke::Arc((66, 134), 34, 180, 90), Stroke::Line(&[(32, 134), (32, 66)]), Stroke::Arc((66, 66), 34, 270, 90), Stroke::Arc((100, 100), 30, 0, 360), Stroke::Dot((139, 61), 9)];

/// Wie weit der Kreis beim Durchatmen offen ist, von 4096. Weich hin und her, ohne Ruck beim Wechsel. Gleich viel Zeit für ein und aus
pub fn rises(gone: u64, breath: u64) -> i32 {
    let half = (gone % breath) as i64 * 4096 / breath as i64;
    let soft = half * half / 4096 * (3 * 4096 - 2 * half) / 4096;
    (if gone / breath % 2 == 0 { soft } else { 4096 - soft }) as i32
}
/// Eine Seite, die ein eigenes Zeichen hat. Alles andere ist ein Programm.
pub fn is_site(name: &str) -> bool {
    ["YouTube", "Instagram", "TikTok", "Facebook", "X", "Threads", "Reddit", "Twitch", "Pinterest", "Netflix", "Bluesky", "9GAG"].contains(&name)
}
/// Farbe und Zeichen einer Seite. Es sind eigene Zeichen, nicht die Logos.
pub fn site(name: &str) -> (Color, &'static [Stroke]) {
    match name {
        "YouTube" => (0xf00000, sign::PLAY),
        "Instagram" => (0xd7327e, CAMERA),
        "TikTok" => (0x1b1a1f, sign::NOTE),
        "Facebook" => (0x1877f2, sign::PERSON),
        "X" | "Threads" => (0x1b1a1f, sign::BUBBLE),
        "Reddit" => (0xff4500, sign::BUBBLE),
        "Twitch" => (0x9146ff, sign::GAMEPAD),
        "Pinterest" => (0xe60023, sign::PIN),
        "Netflix" => (0xb20710, sign::PLAY),
        "Bluesky" => (0x1185fe, sign::BUBBLE),
        _ => (0x8a90a6, signs::WORLD),
    }
}
