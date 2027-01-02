// SPDX-License-Identifier: GPL-2.0-or-later
//! Glyphs of one piece: which ones, how wide, and which character belongs to which
use crate::*;
use alloc::{boxed::Box, vec, vec::Vec};
use schriftsatz::{bidi, lines};
use truetype::{layout::{self, Glyph}, Font};

/// What a SCRIPT_CACHE points to: everything about the font of the DC that was given first
pub struct Cache {
    file: Vec<u8>,
    /// Width of each glyph in the units of the DC
    widths: Vec<i32>,
    metrics: Metrics,
}
impl Cache {
    unsafe fn new(dc: u64) -> Option<Cache> {
        let length = GetFontData(dc, 0, 0, core::ptr::null_mut(), 0);
        if length == u32::MAX {
            return None;
        }
        let mut file = vec![0u8; length as usize];
        GetFontData(dc, 0, 0, file.as_mut_ptr(), length);
        let mut metrics = Metrics::default();
        let mut widths = vec![0i32; Font::new(&file, 0)?.glyphs().into()];
        if GetTextMetricsW(dc, &mut metrics) == 0 || GetCharWidthI(dc, 0, widths.len() as u32, core::ptr::null(), widths.as_mut_ptr()) == 0 {
            return None;
        }
        Some(Cache { file, widths, metrics })
    }
    fn font(&self) -> Option<Font<'_>> {
        Font::new(&self.file, 0)
    }
    fn width(&self, glyph: u16) -> i32 {
        self.widths.get(usize::from(glyph)).copied().unwrap_or(0)
    }
}
/// The cache behind the pointer of the program. It is made with the first DC.
unsafe fn open<'a>(dc: u64, cache: *mut u64) -> Result<&'a Cache, Answer> {
    if cache.is_null() {
        return Err(INVALID);
    }
    if cache.read() == 0 {
        if dc == 0 {
            return Err(NEEDS_DC);
        }
        cache.write(Box::into_raw(Box::new(Cache::new(dc).ok_or(INVALID)?)) as u64);
    }
    Ok(&*(cache.read() as *const Cache))
}
#[bridge::export]
pub unsafe extern "system" fn ScriptFreeCache(cache: *mut u64) -> Answer {
    if cache.is_null() {
        return INVALID;
    }
    if cache.read() != 0 {
        drop(Box::from_raw(cache.read() as *mut Cache));
        cache.write(0);
    }
    OK
}
#[bridge::export]
pub unsafe extern "system" fn ScriptCacheGetHeight(dc: u64, cache: *mut u64, height: *mut i32) -> Answer {
    if height.is_null() {
        return INVALID;
    }
    match open(dc, cache) {
        Ok(cache) => {
            height.write(cache.metrics.height);
            OK
        }
        Err(answer) => answer,
    }
}

/// A letter with all its accents
pub struct Cluster {
    /// Place in the text and how many units it covers
    pub place: usize,
    pub length: usize,
    /// What is drawn for it, accents already merged where there is a letter with them
    pub chars: Vec<char>,
}
pub fn clusters(text: &[u16], mirrors: bool) -> Vec<Cluster> {
    let mut all: Vec<Cluster> = Vec::new();
    for (c, place) in codes(text) {
        let own = if mirrors { bidi::mirrored(c).unwrap_or(c) } else { c };
        let own = char::from_u32(own).unwrap_or('\u{fffd}');
        let length = own.len_utf16();
        if let Some(last) = all.last_mut().filter(|last| lines::is_attached(c) && last.chars.first().is_none_or(|&c| c >= ' ')) {
            last.length = place + length - last.place;
            let whole = match last.chars[..] {
                [letter] => schriftsatz::composed(letter.into(), c).and_then(char::from_u32),
                _ => None,
            };
            match whole {
                Some(whole) => last.chars[0] = whole,
                None if is_hidden(c) => {}
                None => last.chars.push(own),
            }
            continue;
        }
        all.push(Cluster { place, length, chars: vec![own] });
    }
    all
}
// SCRIPT_VISATTR: how a glyph may be stretched, whether a cluster starts here, whether it is an accent or has no width
const CHARACTER: u16 = 2;
const BLANK: u16 = 4;
const START: u16 = 0x10;
const ACCENT: u16 = 0x20;
const NO_WIDTH: u16 = 0x40;
const STRETCH: u16 = 15;

#[bridge::export]
pub unsafe extern "system" fn ScriptShape(dc: u64, cache: *mut u64, text: *const u16, count: i32, most: i32, analysis: *mut Analysis, glyphs: *mut u16,
    places: *mut u16, looks: *mut u16, found: *mut i32) -> Answer {
    if cache.is_null() || text.is_null() || count <= 0 || most <= 0 || analysis.is_null() || glyphs.is_null() || places.is_null() || looks.is_null() || found.is_null() {
        return INVALID;
    }
    let cache = match open(dc, cache) {
        Ok(cache) => cache,
        Err(answer) => return answer,
    };
    let Some(font) = cache.font() else { return FAILED };
    let (text, analysis) = (slice(text, count), *analysis);
    // Glyph, look and the first unit it stands for
    let mut line: Vec<(u16, u16, usize)> = Vec::new();
    let clusters = clusters(text, analysis.mirrors());
    let space = font.glyph(' '.into());
    let mut known = false;
    for cluster in &clusters {
        // A letter with an accent stays in two parts if the font has only these.
        let mut chars = cluster.chars.clone();
        if chars.len() == 1 && font.glyph(chars[0].into()) == 0 {
            let parts: Vec<char> = char::decode_utf16(text[cluster.place..cluster.place + cluster.length].iter().copied()).flatten().collect();
            if parts.len() > 1 && parts.iter().all(|&c| font.glyph(c.into()) != 0) {
                chars = parts;
            }
        }
        for (i, &c) in chars.iter().enumerate() {
            let hidden = is_hidden(c.into());
            let glyph = if hidden { space } else { font.glyph(c.into()) };
            known |= glyph != 0;
            let look = if i > 0 { ACCENT } else { START } | if hidden { NO_WIDTH } else if c == ' ' { BLANK } else if i == 0 { CHARACTER } else { 0 };
            line.push((glyph, look, cluster.place));
        }
    }
    // For other scripts the program looks for another font when it hears that this one has nothing.
    if !known && analysis.script() != 0 {
        return NOT_IN_FONT;
    }
    if line.len() > most as usize {
        return TOO_SMALL;
    }
    let turned = !analysis.is_rightward() && analysis.bits & LOGICAL == 0;
    if turned {
        // The accents of a letter stay behind it.
        let mut from = 0;
        line.reverse();
        while from < line.len() {
            let length = line[from..].iter().take_while(|one| one.2 == line[from].2).count();
            line[from..from + length].reverse();
            from += length;
        }
    }
    for cluster in &clusters {
        let first = line.iter().position(|one| one.2 == cluster.place).unwrap_or(0) as u16;
        (cluster.place..cluster.place + cluster.length).for_each(|unit| places.add(unit).write(first));
    }
    fill(glyphs, line.iter().map(|one| one.0));
    fill(looks, line.iter().map(|one| one.1));
    found.write(line.len() as i32);
    OK
}
/// Widths, offsets and the sum of them (ABC)
#[bridge::export]
pub unsafe extern "system" fn ScriptPlace(dc: u64, cache: *mut u64, glyphs: *const u16, count: i32, looks: *const u16, analysis: *mut Analysis, steps: *mut i32,
    offsets: *mut [i32; 2], sum: *mut [i32; 3]) -> Answer {
    if cache.is_null() || glyphs.is_null() || looks.is_null() || analysis.is_null() || steps.is_null() || offsets.is_null() || count < 0 {
        return INVALID;
    }
    let cache = match open(dc, cache) {
        Ok(cache) => cache,
        Err(answer) => return answer,
    };
    let Some(font) = cache.font() else { return FAILED };
    let (glyphs, looks) = (slice(glyphs, count), slice(looks, count));
    let mut all = 0i32;
    let mut first = 0;
    for (i, (&glyph, &look)) in glyphs.iter().zip(looks).enumerate() {
        if look & START != 0 {
            first = i;
        }
        let is_accent = look & ACCENT != 0;
        let step = if look & (NO_WIDTH | ACCENT) != 0 { 0 } else { cache.width(glyph) };
        steps.add(i).write(step);
        offsets.add(i).write(if is_accent { accent(cache, &font, glyphs[first], glyph) } else { [0; 2] });
        all = all.saturating_add(step);
    }
    if !sum.is_null() {
        sum.write([0, all, 0]);
    }
    OK
}
/// How far an accent moves from behind its letter to above it, to the right and up
fn accent(cache: &Cache, font: &Font, letter: u16, accent: u16) -> [i32; 2] {
    let units = f32::from(font.units());
    let mut pair = vec![Glyph { glyph: letter, ..Glyph::default() }, Glyph { glyph: accent, from: 1, ..Glyph::default() }];
    layout::place(font, &mut pair, 0, false, b"latn", b"dflt", &[]);
    // The font counts from its own em, the DC from the width it gave the letter.
    let own = f32::from(font.step(letter).0.max(1));
    let by = if cache.width(letter) > 0 { cache.width(letter) as f32 / own } else { cache.metrics.height as f32 / units / 1.3 };
    pair[1].offset.map(|value| {
        let value = value as f32 * by;
        (if value < 0.0 { value - 0.5 } else { value + 0.5 }) as i32
    })
}
#[bridge::export]
pub unsafe extern "system" fn ScriptTextOut(dc: u64, cache: *mut u64, x: i32, y: i32, options: u32, area: *const Rect, analysis: *const Analysis, _reserved: *const u16,
    _count: i32, glyphs: *const u16, count: i32, steps: *const i32, justified: *const i32, offsets: *const [i32; 2]) -> Answer {
    const NUMBERS: u32 = 0x10;
    const CLIPPED_OR_FILLED: u32 = 6;
    if dc == 0 || cache.is_null() || analysis.is_null() || glyphs.is_null() || steps.is_null() || count <= 0 {
        return INVALID;
    }
    let steps = slice(if justified.is_null() { steps } else { justified }, count);
    let (glyphs, offsets) = (slice(glyphs, count), if offsets.is_null() { &[] } else { slice(offsets, count) });
    let turned = !(*analysis).is_rightward() && (*analysis).bits & LOGICAL != 0;
    let order: Vec<usize> = if turned { (0..glyphs.len()).rev().collect() } else { (0..glyphs.len()).collect() };
    let options = options & CLIPPED_OR_FILLED | NUMBERS;
    let plain = offsets.iter().all(|offset| *offset == [0; 2]);
    if plain {
        let line: Vec<u16> = order.iter().map(|&i| glyphs[i]).collect();
        let widths: Vec<i32> = order.iter().map(|&i| steps[i]).collect();
        return done(ExtTextOutW(dc, x, y, options, area, line.as_ptr(), line.len() as u32, widths.as_ptr()));
    }
    // Background first, then each glyph at its own place
    let all: i32 = steps.iter().sum();
    let back = ExtTextOutW(dc, x, y, options, area, [0u16].as_ptr(), 0, core::ptr::null());
    let (mut at, mut good) = (x, back != 0 && all >= 0);
    for i in order {
        let [right, up] = offsets[i];
        good &= ExtTextOutW(dc, at + right, y - up, options & !2, area, &glyphs[i], 1, &steps[i]) != 0;
        at += steps[i];
    }
    done(good.into())
}
pub fn done(good: i32) -> Answer {
    if good != 0 { OK } else { FAILED }
}
#[bridge::export]
pub unsafe extern "system" fn ScriptGetCMap(dc: u64, cache: *mut u64, text: *const u16, count: i32, flags: u32, glyphs: *mut u16) -> Answer {
    const RIGHT_TO_LEFT: u32 = 1;
    if text.is_null() || glyphs.is_null() || count < 0 {
        return INVALID;
    }
    let cache = match open(dc, cache) {
        Ok(cache) => cache,
        Err(answer) => return answer,
    };
    let Some(font) = cache.font() else { return FAILED };
    let mut all = OK;
    for (i, &unit) in slice(text, count).iter().enumerate() {
        let c = u32::from(unit);
        let c = if flags & RIGHT_TO_LEFT != 0 { bidi::mirrored(c).unwrap_or(c) } else { c };
        let glyph = font.glyph(c);
        if glyph == 0 {
            all = NO;
        }
        glyphs.add(i).write(glyph);
    }
    all
}
#[bridge::export]
pub unsafe extern "system" fn ScriptGetGlyphABCWidth(dc: u64, cache: *mut u64, glyph: u16, widths: *mut [i32; 3]) -> Answer {
    if widths.is_null() {
        return INVALID;
    }
    match open(dc, cache) {
        // `gdi32` counts the space on both sides as part of the letter too.
        Ok(cache) => {
            widths.write([0, cache.width(glyph), 0]);
            OK
        }
        Err(answer) => answer,
    }
}
/// SCRIPT_FONTPROPERTIES: size, glyphs for a blank, a missing and a wrong character and for long lines in Arabic, and the shortest of these
#[bridge::export]
pub unsafe extern "system" fn ScriptGetFontProperties(dc: u64, cache: *mut u64, properties: *mut [i32; 4]) -> Answer {
    if properties.is_null() || (*properties)[0] != 16 {
        return INVALID;
    }
    let cache = match open(dc, cache) {
        Ok(cache) => cache,
        Err(answer) => return answer,
    };
    let Some(font) = cache.font() else { return FAILED };
    let (blank, none) = (i32::from(font.glyph(' '.into())), 0xffff);
    properties.write([16, blank, blank | none << 16, 0]);
    OK
}

// ---- Places inside a piece ----

/// Where each cluster starts and ends in the text and its width, in the order of the text
unsafe fn spans(chars: i32, glyphs: i32, places: *const u16, steps: *const i32) -> Vec<(usize, usize, i32)> {
    let (places, steps) = (slice(places, chars), slice(steps, glyphs));
    let mut all: Vec<(usize, usize, i32)> = Vec::new();
    let mut from = 0;
    while from < places.len() {
        let to = from + places[from..].iter().take_while(|&&place| place == places[from]).count();
        // Its glyphs go on until the next one that starts a cluster.
        let first = usize::from(places[from]);
        let next = places.iter().map(|&place| usize::from(place)).filter(|&place| place > first).min().unwrap_or(steps.len());
        all.push((from, to, steps.get(first..next).unwrap_or_default().iter().sum()));
        from = to;
    }
    all
}
/// Left edge or, with `trailing`, the other one. `spans` says what each cluster covers.
pub fn to_x(spans: &[(usize, usize, i32)], rightward: bool, place: i32, trailing: bool) -> i32 {
    let all: i32 = spans.iter().map(|span| span.2).sum();
    let mut before = 0;
    for &(_, to, width) in spans {
        if place < to as i32 {
            before += if trailing && place >= 0 { width } else { 0 };
            break;
        }
        before += width;
    }
    if rightward { before } else { all - before }
}
pub fn to_place(spans: &[(usize, usize, i32)], rightward: bool, x: i32) -> (i32, i32) {
    let all: i32 = spans.iter().map(|span| span.2).sum();
    let x = if rightward { x } else { all - x };
    if x < 0 {
        return (-1, 1);
    }
    let mut before = 0;
    for &(from, to, width) in spans {
        if x < before + width {
            let second = 2 * (x - before) >= width;
            return (from as i32, if second { (to - from) as i32 } else { 0 });
        }
        before += width;
    }
    (spans.last().map_or(0, |span| span.1) as i32, 0)
}
#[bridge::export]
pub unsafe extern "system" fn ScriptCPtoX(place: i32, trailing: i32, chars: i32, glyphs: i32, places: *const u16, _looks: *const u16, steps: *const i32, analysis: *const Analysis, x: *mut i32) -> Answer {
    if places.is_null() || steps.is_null() || analysis.is_null() || x.is_null() {
        return INVALID;
    }
    x.write(to_x(&spans(chars, glyphs, places, steps), (*analysis).is_rightward(), place, trailing != 0));
    OK
}
#[bridge::export]
pub unsafe extern "system" fn ScriptXtoCP(x: i32, chars: i32, glyphs: i32, places: *const u16, _looks: *const u16, steps: *const i32, analysis: *const Analysis, place: *mut i32, trailing: *mut i32) -> Answer {
    if places.is_null() || steps.is_null() || analysis.is_null() || place.is_null() || trailing.is_null() {
        return INVALID;
    }
    let found = to_place(&spans(chars, glyphs, places, steps), (*analysis).is_rightward(), x);
    (place.write(found.0), trailing.write(found.1));
    OK
}
/// Shares a width between the characters of a cluster.
pub fn shares(width: i32, count: usize) -> impl Iterator<Item = i32> {
    let count = count as i32;
    (0..count).map(move |i| width * (i + 1) / count - width * i / count)
}
#[bridge::export]
pub unsafe extern "system" fn ScriptGetLogicalWidths(analysis: *const Analysis, chars: i32, glyphs: i32, steps: *const i32, places: *const u16, _looks: *const u16, widths: *mut i32) -> Answer {
    if analysis.is_null() || steps.is_null() || places.is_null() || widths.is_null() {
        return INVALID;
    }
    fill(widths, spans(chars, glyphs, places, steps).into_iter().flat_map(|(from, to, width)| shares(width, to - from)));
    OK
}
/// The other way round: widths for characters become widths for glyphs.
#[bridge::export]
pub unsafe extern "system" fn ScriptApplyLogicalWidth(wanted: *const i32, chars: i32, glyphs: i32, places: *const u16, _looks: *const u16, steps: *const i32, analysis: *const Analysis,
    sum: *mut [i32; 3], result: *mut i32) -> Answer {
    if wanted.is_null() || places.is_null() || steps.is_null() || analysis.is_null() || result.is_null() {
        return INVALID;
    }
    let (wanted, given) = (slice(wanted, chars), slice(places, chars));
    fill(result, slice(steps, glyphs).iter().copied());
    let mut all = 0;
    for (from, to, width) in spans(chars, glyphs, places, steps) {
        let own: i32 = wanted[from..to].iter().sum();
        let first = result.add(given[from].into());
        first.write(first.read() + own - width);
        all += own;
    }
    if !sum.is_null() {
        (*sum)[1] = all - (*sum)[0] - (*sum)[2];
    }
    OK
}
/// Makes a line wider or narrower by `more`, no glyph gets narrower than `least`.
pub fn justified(looks: &[u16], steps: &[i32], more: i32, least: i32) -> Option<Vec<i32>> {
    let kind = |i: usize| match looks[i] & STRETCH {
        1 | BLANK => 2,
        0 => 0,
        _ => 1,
    };
    let mut result = steps.to_vec();
    if more >= 0 {
        // Blanks first, letters only if there are none. What is at the end stays.
        let last = looks.len().saturating_sub(1);
        let best = (0..last).map(kind).max().filter(|&kind| kind > 0)?;
        let places: Vec<usize> = (0..last).filter(|&i| kind(i) == best).collect();
        shares(more, places.len()).zip(&places).for_each(|(share, &i)| result[i] += share);
        return Some(result);
    }
    let places: Vec<usize> = (0..looks.len()).filter(|&i| kind(i) > 0).collect();
    if places.is_empty() {
        return None;
    }
    // Letters give way by their width, a line of blanks evenly.
    let weight = |i: usize| if places.iter().all(|&i| kind(i) == 2) { 1 } else { i64::from(steps[i].max(0)) };
    let all: i64 = places.iter().map(|&i| weight(i)).sum::<i64>().max(1);
    let (mut before, mut taken) = (0, 0);
    for &i in &places {
        before += weight(i);
        let upto = i64::from(-more) * before / all;
        result[i] = (steps[i] - (upto - taken) as i32).max(least.min(steps[i]));
        taken = upto;
    }
    Some(result)
}
#[bridge::export]
pub unsafe extern "system" fn ScriptJustify(looks: *const u16, steps: *const i32, count: i32, more: i32, least: i32, result: *mut i32) -> Answer {
    if looks.is_null() || steps.is_null() || result.is_null() || count <= 0 {
        return INVALID;
    }
    let steps = slice(steps, count);
    let new = justified(slice(looks, count), steps, more, least);
    fill(result, new.as_deref().unwrap_or(steps).iter().copied());
    if new.is_some() { OK } else { NO }
}
