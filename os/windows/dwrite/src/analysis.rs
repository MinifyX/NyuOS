// SPDX-License-Identifier: GPL-2.0-or-later
//! `IDWriteTextAnalyzer`: für Programme, die ihre Absätze selbst setzen. Text holen wir aus der Quelle des Programms, Ergebnisse gehen an seine Senke.
use crate::{face::{Face, TOO_SMALL}, format::Substitution, shape::{self, Rules}};
use alloc::{vec, vec::Vec};
use base::text::slice;
use com::{guid, kind, object::{Ref, This}, Guid, INVALID, OK};
use core::ptr::null;
use schriftsatz::{bidi, lines::{self, Between}, COMMON, INHERITED};
use truetype::layout::{is_mark, Feature};

const ANALYZER: Guid = guid(0xb7e6_163e, 0x7f46, 0x43b4, [0x84, 0xb3, 0xe4, 0xe6, 0x24, 0x9c, 0x36, 0x5d]);
pub struct Analyzer;
kind!(Analyzer, [ANALYZER], 10, [scripts, directions, digits, breaks, glyphs, places, gdi_places]);

/// DWRITE_SCRIPT_ANALYSIS
#[repr(C)]
#[derive(Clone, Copy, PartialEq)]
pub struct Script {
    pub number: u16,
    /// 1: nichts zeichnen, etwa ein Zeilenende
    pub shapes: u32,
}
/// Text aus der Quelle des Programms. Sie darf ihn in Stücken liefern.
pub unsafe fn read(source: *mut (), from: u32, length: u32) -> Result<Vec<u16>, u32> {
    let text = com::method::<unsafe extern "system" fn(*mut (), u32, *mut *const u16, *mut u32) -> u32>(source as u64, 3);
    let mut all = Vec::new();
    while all.len() < length as usize {
        let (mut part, mut count) = (null(), 0);
        let status = text(source, from.wrapping_add(all.len() as u32), &mut part, &mut count);
        if (status as i32) < 0 {
            return Err(status);
        }
        if part.is_null() || count == 0 {
            break;
        }
        all.extend_from_slice(core::slice::from_raw_parts(part, count.min(length - all.len() as u32) as usize));
    }
    Ok(all)
}
/// Gleiche Nachbarn zu Stücken zusammengefasst: Anfang, Länge, Wert. `codes` nennt Zeichen und ihre Stelle, `end` das Ende des Textes.
pub fn pieces<T: PartialEq + Copy>(codes: &[(u32, u32)], end: u32, values: &[T]) -> Vec<(u32, u32, T)> {
    let mut all: Vec<(u32, u32, T)> = Vec::new();
    for (i, (&(_, at), &value)) in codes.iter().zip(values).enumerate() {
        let next = codes.get(i + 1).map_or(end, |next| next.1);
        match all.last_mut() {
            Some(last) if last.2 == value => last.1 = next - last.0,
            _ => all.push((at, next - at, value)),
        }
    }
    all
}
/// Schriftart jedes Zeichens. Was zu keiner gehört, richtet sich nach dem Zeichen davor, am Anfang nach dem ersten danach.
pub fn scripts_of(codes: &[(u32, u32)]) -> Vec<Script> {
    let own: Vec<u8> = codes.iter().map(|code| schriftsatz::script(code.0)).collect();
    let is_plain = |script: u8| matches!(script, COMMON | INHERITED);
    let mut last = own.iter().copied().find(|&script| !is_plain(script)).unwrap_or(COMMON);
    codes.iter().zip(own).map(|(&(c, _), script)| {
        // Steuerzeichen gehören zu keiner Schriftart und ändern auch die der anderen nicht.
        if shape::is_control(c) {
            return Script { number: COMMON.into(), shapes: 1 };
        }
        if !is_plain(script) {
            last = script;
        }
        Script { number: last.into(), shapes: 0 }
    }).collect()
}
unsafe fn tell<T>(sink: *mut (), method: usize, pieces: &[(u32, u32, T)], one: impl Fn(usize, &(u32, u32, T)) -> u32) -> u32 {
    let method = com::address(sink as u64, method);
    for piece in pieces {
        let status = one(method, piece);
        if (status as i32) < 0 {
            return status;
        }
    }
    OK
}
unsafe extern "system" fn scripts(_this: This<Analyzer>, source: *mut (), from: u32, length: u32, sink: *mut ()) -> u32 {
    if source.is_null() || sink.is_null() {
        return INVALID;
    }
    let text = match read(source, from, length) { Ok(text) => text, Err(status) => return status };
    let codes = shape::codes(&text);
    tell(sink, 3, &pieces(&codes, text.len() as u32, &scripts_of(&codes)), |method, &(at, length, script)| {
        core::mem::transmute::<usize, unsafe extern "system" fn(*mut (), u32, u32, *const Script) -> u32>(method)(sink, from + at, length, &script)
    })
}
unsafe extern "system" fn directions(_this: This<Analyzer>, source: *mut (), from: u32, length: u32, sink: *mut ()) -> u32 {
    if source.is_null() || sink.is_null() {
        return INVALID;
    }
    let text = match read(source, from, length) { Ok(text) => text, Err(status) => return status };
    let base = com::method::<unsafe extern "system" fn(*mut ()) -> u32>(source as u64, 5)(source);
    let codes = shape::codes(&text);
    let levels = bidi::levels(&codes.iter().map(|code| code.0).collect::<Vec<_>>(), (base == 1).into());
    tell(sink, 5, &pieces(&codes, text.len() as u32, &levels), |method, &(at, length, (told, level))| {
        core::mem::transmute::<usize, unsafe extern "system" fn(*mut (), u32, u32, u8, u8) -> u32>(method)(sink, from + at, length, told, level)
    })
}
unsafe extern "system" fn digits(_this: This<Analyzer>, source: *mut (), from: u32, length: u32, sink: *mut ()) -> u32 {
    if source.is_null() || sink.is_null() {
        return INVALID;
    }
    let ask = com::method::<unsafe extern "system" fn(*mut (), u32, *mut u32, *mut *mut ()) -> u32>(source as u64, 7);
    let mut at = 0;
    while at < length {
        let (mut count, mut digits) = (0, core::ptr::null_mut());
        let status = ask(source, from + at, &mut count, &mut digits);
        if (status as i32) < 0 {
            return status;
        }
        let count = count.min(length - at);
        if count == 0 {
            break;
        }
        if !digits.is_null() && Ref::<Substitution>::known(digits).is_none_or(|own| own.0) {
            // Gemeldet werden nur die Ziffern selbst.
            let text = match read(source, from + at, count) { Ok(text) => text, Err(status) => return status };
            let is_digit = |c: u16| (u16::from(b'0')..=u16::from(b'9')).contains(&c);
            let mut place = 0;
            for part in text.chunk_by(|&a, &b| is_digit(a) == is_digit(b)) {
                if is_digit(part[0]) {
                    let status = com::method::<unsafe extern "system" fn(*mut (), u32, u32, *mut ()) -> u32>(sink as u64, 6)(sink, from + at + place, part.len() as u32, digits);
                    if (status as i32) < 0 {
                        return status;
                    }
                }
                place += part.len() as u32;
            }
        }
        at += count;
    }
    OK
}
/// DWRITE_LINE_BREAKPOINT für jede Stelle: davor, danach, Leerraum, weicher Trennstrich
pub fn breakpoints(text: &[u16], is_start: bool) -> Vec<u8> {
    let codes = shape::codes(text);
    let after = lines::breaks(&codes.iter().map(|code| code.0).collect::<Vec<_>>());
    const NO: u8 = 2;
    let number = |between: Between| match between { Between::May => 1, Between::MayNot => NO, Between::Must => 3 };
    let mut all = vec![0; text.len()];
    // Mitten im Text weiß niemand, was vor dem ersten Zeichen steht.
    let mut before = if is_start { NO } else { 0 };
    for (i, &(c, at)) in codes.iter().enumerate() {
        let next = codes.get(i + 1).map_or(text.len(), |next| next.1 as usize);
        let then = number(after[i]);
        let marks = u8::from(lines::is_blank(c)) << 4 | u8::from(c == 0xad) << 5;
        let at = at as usize;
        // Zwischen den Hälften eines Zeichens endet nie eine Zeile.
        for place in at..next {
            let (from, to) = (if place == at { before } else { NO }, if place + 1 == next { then } else { NO });
            all[place] = from | to << 2 | marks;
        }
        before = then;
    }
    all
}
unsafe extern "system" fn breaks(_this: This<Analyzer>, source: *mut (), from: u32, length: u32, sink: *mut ()) -> u32 {
    if source.is_null() || sink.is_null() {
        return INVALID;
    }
    let text = match read(source, from, length) { Ok(text) => text, Err(status) => return status };
    let all = breakpoints(&text, from == 0);
    if all.is_empty() {
        return OK;
    }
    com::method::<unsafe extern "system" fn(*mut (), u32, u32, *const u8) -> u32>(sink as u64, 4)(sink, from, all.len() as u32, all.as_ptr())
}

/// DWRITE_TYPOGRAPHIC_FEATURES
#[repr(C)]
struct FeatureList {
    features: *const [u32; 2],
    count: u32,
}
unsafe fn features(lists: *const *const FeatureList, lengths: *const u32, count: u32) -> Vec<Feature> {
    let mut all = Vec::new();
    if lists.is_null() || lengths.is_null() {
        return all;
    }
    let mut from = 0;
    for i in 0..count as usize {
        let to = from + lengths.add(i).read();
        if let Some(list) = lists.add(i).read().as_ref().filter(|list| !list.features.is_null()) {
            all.extend(core::slice::from_raw_parts(list.features, list.count as usize).iter().map(|&[name, value]| Feature { name: name.to_le_bytes(), value, from, to }));
        }
        from = to;
    }
    all
}
unsafe fn language<'a>(name: *const u16) -> &'a [u16] {
    if name.is_null() { &[] } else { slice(name) }
}
/// DWRITE_SHAPING_GLYPH_PROPERTIES: Fängt hier etwas Neues an, ist es ein Akzent, ist es unsichtbar?
/// Vorn steht, wie Blocksatz es behandelt: 2 = Buchstabe, 4 = Leerzeichen
const STARTS: u16 = 0x10;
const LETTER: u16 = 2;
const BLANK: u16 = 4;
const IS_MARK: u16 = 0x20;
const IS_HIDDEN: u16 = 0x40;
unsafe extern "system" fn glyphs(_this: This<Analyzer>, text: *const u16, length: u32, face: *mut (), _sideways: i32, leftward: i32, script: *const Script, name: *const u16, _digits: *mut (),
    lists: *const *const FeatureList, lengths: *const u32, count: u32, room: u32, map: *mut u16, text_marks: *mut u16, target: *mut u16, marks: *mut u16, found: *mut u32) -> u32 {
    let Some(face) = Ref::<Face>::known(face) else { return INVALID };
    if text.is_null() || script.is_null() || found.is_null() {
        return INVALID;
    }
    let text = core::slice::from_raw_parts(text, length as usize);
    let own = features(lists, lengths, count);
    let shaped = shape::glyphs(&face, text, &Rules { leftward: leftward != 0, script: (*script).number as u8, language: language(name), features: &own });
    found.write(shaped.line.len() as u32);
    // Auch wenn weniger Zeichen herauskommen: Platz für eins je Buchstabe verlangt Windows immer.
    if shaped.line.len().max(text.len()) > room as usize {
        return TOO_SMALL;
    }
    map.copy_from_nonoverlapping(shaped.map.as_ptr(), shaped.map.len());
    for i in 0..text.len() {
        text_marks.add(i).write(0);
    }
    for (i, one) in shaped.line.iter().enumerate() {
        target.add(i).write(one.glyph);
        let starts = i == 0 || shaped.line[i - 1].from != one.from;
        let hidden = text.get(one.from as usize).is_some_and(|&c| shape::is_hidden(c.into()));
        let blank = text.get(one.from as usize).is_some_and(|&c| lines::is_blank(c.into()));
        let start = if starts { STARTS | if hidden { 0 } else if blank { BLANK } else { LETTER } } else { 0 };
        marks.add(i).write(start | if is_mark(&face.font, one.glyph) { IS_MARK | IS_HIDDEN } else if hidden { IS_HIDDEN } else { 0 });
    }
    OK
}
/// Was `GetGlyphPlacements` und die Fassung für GDI gemeinsam haben
struct Placing {
    text: *const u16,
    map: *const u16,
    length: u32,
    glyphs: *const u16,
    count: u32,
    face: *mut (),
    size: f32,
    leftward: bool,
    script: *const Script,
    language: *const u16,
    lists: *const *const FeatureList,
    lengths: *const u32,
    list_count: u32,
    steps: *mut f32,
    offsets: *mut [f32; 2],
}
impl Placing {
    unsafe fn run(self, gdi: Option<(f32, bool)>) -> u32 {
        let Some(face) = Ref::<Face>::known(self.face) else { return INVALID };
        if self.script.is_null() || self.count > 0 && (self.glyphs.is_null() || self.steps.is_null() || self.offsets.is_null()) {
            return INVALID;
        }
        let (text, map) = (core::slice::from_raw_parts(self.text, self.length as usize), core::slice::from_raw_parts(self.map, self.length as usize));
        let own = features(self.lists, self.lengths, self.list_count);
        let line = (0..self.count).map(|i| {
            // Die letzte Stelle, deren Zeichen nicht dahinter liegen, zurück bis zu ihrem Anfang
            let last = map.partition_point(|&first| u32::from(first) <= i).max(1) - 1;
            let from = map.get(last).map_or(0, |first| map.partition_point(|other| other < first)) as u32;
            truetype::layout::Glyph { glyph: self.glyphs.add(i as usize).read(), from, ..Default::default() }
        }).collect();
        let mut shaped = shape::Shaped { line, map: Vec::new() };
        let rules = Rules { leftward: self.leftward, script: (*self.script).number as u8, language: language(self.language), features: &own };
        let (steps, offsets) = shape::place(&face, &mut shaped, text, &rules, self.size, gdi);
        self.steps.copy_from_nonoverlapping(steps.as_ptr(), steps.len());
        self.offsets.copy_from_nonoverlapping(offsets.as_ptr(), offsets.len());
        OK
    }
}
unsafe extern "system" fn places(_this: This<Analyzer>, text: *const u16, map: *const u16, _text_marks: *mut u16, length: u32, glyphs: *const u16, _marks: *const u16, count: u32, face: *mut (), size: f32,
    _sideways: i32, leftward: i32, script: *const Script, language: *const u16, lists: *const *const FeatureList, lengths: *const u32, list_count: u32, steps: *mut f32, offsets: *mut [f32; 2]) -> u32 {
    Placing { text, map, length, glyphs, count, face, size, leftward: leftward != 0, script, language, lists, lengths, list_count, steps, offsets }
        .run(None)
}
unsafe extern "system" fn gdi_places(_this: This<Analyzer>, text: *const u16, map: *const u16, _text_marks: *mut u16, length: u32, glyphs: *const u16, _marks: *const u16, count: u32, face: *mut (), size: f32,
    scale: f32, _matrix: *const [f32; 6], natural: i32, _sideways: i32, leftward: i32, script: *const Script, language: *const u16, lists: *const *const FeatureList, lengths: *const u32, list_count: u32,
    steps: *mut f32, offsets: *mut [f32; 2]) -> u32 {
    Placing { text, map, length, glyphs, count, face, size, leftward: leftward != 0, script, language, lists, lengths, list_count, steps, offsets }
        .run(Some((scale, natural != 0)))
}
/// Rundet auf ganze Bildpunkte.
pub fn snapped(value: f32, scale: f32) -> f32 {
    truetype::paint::floor(value * scale + 0.5) / scale
}
