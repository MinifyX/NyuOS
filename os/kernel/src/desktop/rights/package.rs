// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Karte, bevor ein Paket installiert wird: was es ist, wer dafür bürgt und was es dann darf
use super::*;

pub struct Package {
    /// Fassung und Größe
    pub about: String,
    /// Kantenlänge und Punkte. Ohne Bild steht dort das Zeichen für ein Programm.
    pub picture: Option<(i32, Vec<Color>)>,
    pub rights: Vec<Right>,
}
/// Etwas, das es dann darf
pub struct Right {
    pub sign: &'static [Stroke],
    pub title: Cow<'static, str>,
    pub about: Cow<'static, str>,
}
