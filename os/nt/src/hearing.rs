// SPDX-License-Identifier: GPL-2.0-or-later
//! Wer ans Mikrofon darf. Gefragt wird der Benutzer, sobald ein Programm zum ersten Mal aufnimmt. Bis zu seinem Ja hört es nur Stille.

/// Für `NyuMicrophone`: Ein Programm soll wieder dürfen, dafür kommt die Karte noch einmal, oder nicht mehr, oder NyuOS vergisst die Antwort.
pub const HEAR_YES: u32 = 1;
pub const HEAR_NO: u32 = 2;
pub const HEAR_FORGET: u32 = 3;
/// Die Antworten des eigenen Kontos als Text in UTF-8, je Zeile `1|Pfad` oder `0|Pfad`
pub const HEAR_LIST: u32 = 0;
/// Which microphone is in use and how its sound is changed, as text in UTF-8: the name, a line break, then what `HEAR_TUNE` takes. Only for the settings.
pub const HEAR_SOUND: u32 = 4;
/// From now on the microphone in use sounds like this for the own account, `klang::mic::Settings` as text. Only for the settings.
pub const HEAR_TUNE: u32 = 5;
