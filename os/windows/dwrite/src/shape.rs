// SPDX-License-Identifier: GPL-2.0-or-later
//! Aus Text werden Zeichen einer Schrift: die Brücke zwischen den Regeln in `truetype` und `schriftsatz` und dem, was DirectWrite dazu sagt
use crate::{analysis, face::{Face, BOLD}};
use alloc::vec::Vec;
use schriftsatz::{joining, lines, Joining};
use truetype::layout::{self, Feature, Glyph};

pub struct Shaped {
    pub line: Vec<Glyph>,
    /// Für jede Stelle im Text ihr erstes Zeichen in `line`
    pub map: Vec<u16>,
}
/// Jedes Zeichen mit seiner Stelle in UTF-16
pub fn codes(text: &[u16]) -> Vec<(u32, u32)> {
    let mut at = 0;
    char::decode_utf16(text.iter().copied()).map(|c| {
        let (code, length) = c.map_or(((0xfffd), 1), |c| (u32::from(c), c.len_utf16() as u32));
        at += length;
        (code, at - length)
    }).collect()
}
/// Unsichtbar und ohne Breite: Verbinder, Schreibrichtung, Auswahl der Form, Zeilenenden
pub fn is_hidden(c: u32) -> bool {
    matches!(c, 0xa..=0xd | 0x85 | 0xad | 0x61c | 0x200b..=0x200f | 0x2028..=0x202e | 0x2060..=0x206f | 0xfe00..=0xfe0f | 0xfeff | 0xe_0100..=0xe_01ef)
}
/// Hat gar kein Zeichen, auch kein leeres: Zeilenenden, Tabulator, Trennstelle, Schreibrichtung
pub fn is_control(c: u32) -> bool {
    c < 0x20 || (0x7f..0xa0).contains(&c) || is_hidden(c) && !matches!(c, 0x200c | 0x200d | 0xfe00..=0xfe0f | 0xe_0100..=0xe_01ef)
}
/// Name einer Sprache in OpenType. Nur die, für die Schriften etwas Besonderes haben
fn language(name: &[u16]) -> [u8; 4] {
    const KNOWN: [(&str, &[u8; 4]); 18] = [("de", b"DEU "), ("tr", b"TRK "), ("az", b"AZE "), ("ro", b"ROM "), ("nl", b"NLD "), ("pl", b"PLK "), ("ca", b"CAT "), ("sr", b"SRB "), ("mk", b"MKD "), ("bg", b"BGR "), ("mo", b"MOL "),
        ("kk", b"KAZ "), ("tt", b"TAT "), ("ja", b"JAN "), ("ko", b"KOR "), ("fr", b"FRA "), ("en", b"ENG "), ("ur", b"URD ")];
    let is = |known: &str| name.len() >= 2 && name.get(2).is_none_or(|&c| c == u16::from(b'-')) && known.encode_utf16().eq(name[..2].iter().map(|&c| c | 0x20));
    KNOWN.iter().find(|known| is(known.0)).map_or(*b"dflt", |known| *known.1)
}
/// Alles, was die Form der Zeichen bestimmt
pub struct Rules<'a> {
    pub leftward: bool,
    pub script: u8,
    pub language: &'a [u16],
    pub features: &'a [Feature],
}
/// Sucht die Zeichen zusammen, noch ohne Platz.
pub fn glyphs(face: &Face, text: &[u16], rules: &Rules) -> Shaped {
    let font = &face.font;
    let codes = codes(text);
    let space = font.glyph(' '.into());
    let mut line: Vec<Glyph> = Vec::with_capacity(codes.len());
    let mut last = 0;
    for &(code, from) in &codes {
        // Buchstabe und Akzent werden ein Zeichen, wenn die Schrift es hat.
        let whole = schriftsatz::composed(last, code).filter(|&whole| font.glyph(whole) != 0);
        if let (Some(whole), Some(before)) = (whole, line.last_mut()) {
            before.glyph = font.glyph(whole);
            last = whole;
            continue;
        }
        last = code;
        let own = if rules.leftward { schriftsatz::bidi::mirrored(code).filter(|&other| font.glyph(other) != 0).unwrap_or(code) } else { code };
        let glyph = if is_hidden(code) { space } else { font.glyph(own) };
        line.push(Glyph { glyph, from, ..Glyph::default() });
    }
    let mut features = rules.features.to_vec();
    join(&codes, text.len() as u32, &mut features);
    layout::replace(font, &mut line, rules.leftward, schriftsatz::tag(rules.script), &language(rules.language), &features);
    // Was zusammengehört, bekommt dieselbe Stelle: Akzente die ihres Buchstabens.
    let mut start = 0;
    let starts: Vec<u32> = codes.iter().enumerate().map(|(i, &(code, at))| {
        if i == 0 || !lines::is_attached(code) {
            start = at;
        }
        start
    }).collect();
    let whole = |from: u32| codes.partition_point(|code| code.1 <= from).checked_sub(1).map_or(from, |at| starts[at]);
    line.iter_mut().for_each(|one| one.from = whole(one.from));
    let mut map: Vec<u16> = Vec::with_capacity(text.len());
    let mut first = 0;
    for at in 0..text.len() as u32 {
        while first + 1 < line.len() && line[first + 1..].iter().find(|one| one.from != line[first].from).is_some_and(|one| one.from <= at) {
            first += line[first..].iter().take_while(|one| one.from == line[first].from).count();
        }
        map.push(first as u16);
    }
    Shaped { line, map }
}
/// Arabische Buchstaben sehen allein, vorn, mitten im Wort und am Ende verschieden aus.
fn join(codes: &[(u32, u32)], end: u32, features: &mut Vec<Feature>) {
    let kinds: Vec<Joining> = codes.iter().map(|code| joining(code.0)).collect();
    if kinds.iter().all(|kind| *kind == Joining::None) {
        return;
    }
    // Akzente dazwischen stören die Verbindung nicht.
    let near = |i: usize, along: bool| {
        let see = |&k: &usize| !lines::is_attached(codes[k].0) || kinds[k] != Joining::None;
        if along { (i + 1..codes.len()).find(see) } else { (0..i).rev().find(see) }.map(|k| kinds[k])
    };
    for i in 0..codes.len() {
        if !matches!(kinds[i], Joining::Before | Joining::Both) {
            continue;
        }
        let before = matches!(near(i, false), Some(Joining::Both | Joining::Stretch));
        let after = kinds[i] == Joining::Both && !matches!(near(i, true), None | Some(Joining::None));
        let name = match (before, after) { (false, false) => b"isol", (false, true) => b"init", (true, true) => b"medi", (true, false) => b"fina" };
        features.push(Feature { name: *name, value: 1, from: codes[i].1, to: codes.get(i + 1).map_or(end, |next| next.1) });
    }
}
/// Rundet einen Schritt auf ganze Bildpunkte. Genau in der Mitte geht es nur mit natürlichen Breiten nach oben.
pub fn rounded(step: f32, dots: f32, natural: bool) -> f32 {
    // So viel macht das Rechnen mit Kommazahlen höchstens aus.
    const NEARLY: f32 = 1e-3;
    (if natural { truetype::paint::floor(step * dots + 0.5 + NEARLY) } else { truetype::paint::ceil(step * dots - 0.5 - NEARLY) }) / dots
}
/// Gibt den Zeichen ihren Platz und nennt Schritte und Versatz in der Größe `size`. `gdi` rundet auf ganze Bildpunkte, bei `true` mit natürlichen Breiten.
pub fn place(face: &Face, shaped: &mut Shaped, text: &[u16], rules: &Rules, size: f32, gdi: Option<(f32, bool)>) -> (Vec<f32>, Vec<[f32; 2]>) {
    // Gemessen: Nachgemachtes Fett macht ein Zeichen um ein Fünfzigstel der Größe breiter.
    let wider = if face.simulations & BOLD != 0 { i32::from(face.font.units()) / 50 } else { 0 };
    layout::place(&face.font, &mut shaped.line, wider, rules.leftward, schriftsatz::tag(rules.script), &language(rules.language), rules.features);
    // Was unsichtbar in einem zusammengesetzten Zeichen steckt, steht dort als Leerzeichen.
    let space = face.font.glyph(' '.into());
    let mut last = u32::MAX;
    for one in &mut shaped.line {
        let is_inside = core::mem::replace(&mut last, one.from) == one.from;
        if is_inside && one.glyph == space || text.get(one.from as usize).is_some_and(|&c| is_hidden(c.into())) {
            one.step = 0;
        }
    }
    let scale = size / f32::from(face.font.units());
    let exact: Vec<f32> = shaped.line.iter().map(|one| one.step as f32 * scale).collect();
    let mut offsets: Vec<[f32; 2]> = shaped.line.iter().map(|one| one.offset.map(|value| value as f32 * scale)).collect();
    let Some((dots, natural)) = gdi else { return (exact, offsets) };
    // Die Breite und was die Schrift daran ändert, rundet Windows einzeln.
    let steps: Vec<f32> = shaped.line.iter().map(|one| {
        let own = if one.step == 0 { 0 } else { i32::from(face.font.step(one.glyph).0) + wider };
        rounded(own as f32 * scale, dots, natural) + analysis::snapped((one.step - own) as f32 * scale, dots)
    }).collect();
    for i in 0..steps.len() {
        let base = usize::from(shaped.line[i].base);
        if base == 0 || base > i {
            offsets[i] = offsets[i].map(|value| analysis::snapped(value, dots));
        } else {
            // Ein Akzent bleibt über seinem Buchstaben, auch wenn der jetzt anders breit ist.
            let change = |own: core::ops::Range<usize>| own.map(|k| steps[k] - exact[k]).sum::<f32>();
            offsets[i][0] += if rules.leftward { change(i - base + 1..i + 1) } else { -change(i - base..i) };
        }
    }
    (steps, offsets)
}
