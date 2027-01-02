// SPDX-License-Identifier: GPL-2.0-or-later
//! `ScriptString…`: a whole line in one go, from the text to the screen. Letters go to `gdi32` as characters and not as glyphs, so those our
//! fonts lack still come from the fonts that stand in for them.
use crate::{items::{split, Item}, shape::{clusters, done, justified, shares, to_place, to_x}, *};
use alloc::{boxed::Box, string::String, vec, vec::Vec};
use core::ptr::null;
use schriftsatz::bidi;

const PASSWORD: u32 = 1;
const TAB: u32 = 2;
const CLIP: u32 = 4;
const FIT: u32 = 8;
const RIGHT: u32 = 0x100;
const HOTKEY: u32 = 0x400;
const HIDE_HOTKEY: u32 = 0x2000;

struct Cluster {
    /// Places in the text from and to
    from: usize,
    to: usize,
    width: i32,
    text: Vec<u16>,
    underlined: bool,
}
struct Piece {
    from: usize,
    to: usize,
    analysis: Analysis,
    clusters: Vec<Cluster>,
}
impl Piece {
    fn spans(&self) -> Vec<(usize, usize, i32)> {
        self.clusters.iter().map(|one| (one.from - self.from, one.to - self.from, one.width)).collect()
    }
    fn width(&self) -> i32 {
        self.clusters.iter().map(|one| one.width).sum()
    }
}
struct Line {
    dc: u64,
    pieces: Vec<Piece>,
    /// Which piece is seen where, from the left
    order: Vec<usize>,
    size: [i32; 2],
    shown: i32,
    marks: Vec<u8>,
}
impl Line {
    /// Each piece as it is seen, with its left edge
    fn seen(&self) -> Vec<(&Piece, i32)> {
        let mut x = 0;
        self.order.iter().map(|&i| {
            let piece = &self.pieces[i];
            x += piece.width();
            (piece, x - piece.width())
        }).collect()
    }
    fn units(&self) -> usize {
        self.pieces.last().map_or(0, |piece| piece.to)
    }
}
/// SCRIPT_TABDEF: how many stops, in which unit, where they are and where the line begins
#[repr(C)]
pub struct Tabs {
    count: i32,
    scale: i32,
    stops: nt::Word,
    origin: i32,
}
/// The stops in units of the DC. The last distance goes on for ever.
struct Stops {
    stops: Vec<i32>,
    origin: i32,
}
impl Stops {
    unsafe fn new(tabs: *const Tabs, average: i32) -> Stops {
        let usual = 8 * average.max(1);
        let Some(tabs) = tabs.as_ref() else { return Stops { stops: vec![usual], origin: 0 } };
        // The unit is a quarter of `scale`, without it the average width of a letter.
        let to = |value: i32| (i64::from(value) * if tabs.scale == 0 { 4 * i64::from(average) } else { tabs.scale.into() } / 4).clamp(0, 1 << 28) as i32;
        let stops: Vec<i32> = slice(tabs.stops as usize as *const i32, tabs.count).iter().map(|&stop| to(stop)).filter(|&stop| stop > 0).collect();
        Stops { stops: if stops.is_empty() { vec![usual] } else { stops }, origin: to(tabs.origin) }
    }
    fn after(&self, x: i32) -> i32 {
        let x = x + self.origin;
        let next = match self.stops[..] {
            [every] => (x / every + 1) * every,
            _ => self.stops.iter().copied().find(|&stop| stop > x).unwrap_or(x + 1),
        };
        next - self.origin
    }
}
unsafe fn width(dc: u64, text: &[u16]) -> i32 {
    let mut size = [0; 2];
    GetTextExtentPoint32W(dc, text.as_ptr(), text.len() as i32, &mut size);
    size[0]
}
unsafe fn analyse(dc: u64, text: &[u16], flags: u32, limit: i32, state: u16, steps: *const i32, tabs: *const Tabs) -> Option<Line> {
    let mut metrics = Metrics::default();
    if GetTextMetricsW(dc, &mut metrics) == 0 {
        return None;
    }
    let base = if flags & RIGHT != 0 && state & LEVEL == 0 { state | 1 } else { state };
    let items = split(text, Some(base));
    let stops = Stops::new(tabs, metrics.average);
    let (mut pieces, mut x, mut shown) = (Vec::new(), 0i32, 0);
    let mut hot = false;
    'all: for (i, Item { place, analysis }) in items.iter().enumerate() {
        let (from, to) = (*place as usize, items.get(i + 1).map_or(text.len(), |next| next.place as usize));
        let mut piece = Piece { from, to: from, analysis: *analysis, clusters: Vec::new() };
        for cluster in clusters(&text[from..to], analysis.mirrors()) {
            let range = from + cluster.place..from + cluster.place + cluster.length;
            let first = u32::from(cluster.chars[0]);
            let mut drawn: Vec<u16> = if is_hidden(first) { Vec::new() } else { cluster.chars.iter().collect::<String>().encode_utf16().collect() };
            let mut underlined = core::mem::take(&mut hot);
            if flags & HOTKEY != 0 && first == u32::from('&') {
                // Two of them are one letter, one marks the next.
                if underlined {
                    underlined = false;
                } else {
                    (hot, drawn) = (true, Vec::new());
                }
            }
            let natural = if first == 9 && flags & TAB != 0 { stops.after(x) - x } else if drawn.is_empty() { 0 } else { width(dc, &drawn) };
            let own = if steps.is_null() { natural } else { slice(steps.add(range.start), range.len() as i32).iter().sum() };
            if flags & CLIP != 0 && x.saturating_add(own) > limit {
                pieces.push(piece);
                break 'all;
            }
            x = x.saturating_add(own);
            shown = range.end;
            piece.to = range.end;
            piece.clusters.push(Cluster { from: range.start, to: range.end, width: own, text: drawn, underlined: underlined && flags & HIDE_HOTKEY == 0 });
        }
        pieces.push(piece);
    }
    pieces.retain(|piece| piece.to > piece.from);
    if flags & FIT != 0 && x < limit {
        let all: Vec<(u16, i32)> = pieces.iter().flat_map(|piece| &piece.clusters).map(|one| (if one.text == [0x20] { 4 } else { 2 }, one.width)).collect();
        let (looks, widths): (Vec<u16>, Vec<i32>) = all.into_iter().unzip();
        if let Some(new) = justified(&looks, &widths, limit - x, 0) {
            pieces.iter_mut().flat_map(|piece| &mut piece.clusters).zip(new).for_each(|(one, new)| one.width = new);
        }
    }
    let levels: Vec<u8> = pieces.iter().map(|piece| (piece.analysis.state & LEVEL) as u8).collect();
    // The size does not count what was added to fit.
    Some(Line { dc, order: bidi::order(&levels), pieces, size: [x, metrics.height], shown: shown as i32, marks: marks::of(text) })
}
#[bridge::export]
pub unsafe extern "system" fn ScriptStringAnalyse(dc: u64, text: *const u16, count: i32, glyphs: i32, _charset: i32, flags: u32, width: i32, _control: *const u32, state: *const u16,
    steps: *const i32, tabs: *const Tabs, _class: *const u8, result: *mut u64) -> Answer {
    if text.is_null() || count <= 0 || result.is_null() {
        return INVALID;
    }
    if dc == 0 {
        return NEEDS_DC;
    }
    // 0 is a wish for no limit.
    if glyphs != 0 && glyphs < count && flags & PASSWORD == 0 {
        return FAILED;
    }
    let text = if flags & PASSWORD != 0 { vec![text.read(); count as usize] } else { slice(text, count).to_vec() };
    let state = if state.is_null() { 0 } else { state.read_unaligned() };
    let Some(line) = analyse(dc, &text, flags, width, state, steps, tabs) else { return INVALID };
    result.write(Box::into_raw(Box::new(line)) as u64);
    OK
}
#[bridge::export]
pub unsafe extern "system" fn ScriptStringFree(analysis: *mut u64) -> Answer {
    if analysis.is_null() || analysis.read() == 0 {
        return INVALID;
    }
    drop(Box::from_raw(analysis.read() as *mut Line));
    analysis.write(0);
    OK
}
unsafe fn line<'a>(analysis: u64) -> Option<&'a Line> {
    (analysis as *const Line).as_ref()
}
#[bridge::export]
pub unsafe extern "system" fn ScriptString_pSize(analysis: u64) -> *const [i32; 2] {
    line(analysis).map_or(null(), |line| &line.size)
}
#[bridge::export]
pub unsafe extern "system" fn ScriptString_pcOutChars(analysis: u64) -> *const i32 {
    line(analysis).map_or(null(), |line| &line.shown)
}
#[bridge::export]
pub unsafe extern "system" fn ScriptString_pLogAttr(analysis: u64) -> *const u8 {
    line(analysis).map_or(null(), |line| line.marks.as_ptr())
}
/// Where each character is seen, counted in letters from the left
#[bridge::export]
pub unsafe extern "system" fn ScriptStringGetOrder(analysis: u64, order: *mut u32) -> Answer {
    let Some(line) = line(analysis).filter(|_| !order.is_null()) else { return INVALID };
    let mut at = 0;
    for &i in &line.order {
        let piece = &line.pieces[i];
        let mut put = |one: &Cluster| {
            (one.from..one.to).for_each(|unit| order.add(unit).write(at));
            at += 1;
        };
        if piece.analysis.is_rightward() { piece.clusters.iter().for_each(&mut put) } else { piece.clusters.iter().rev().for_each(&mut put) }
    }
    OK
}
#[bridge::export]
pub unsafe extern "system" fn ScriptStringGetLogicalWidths(analysis: u64, widths: *mut i32) -> Answer {
    let Some(line) = line(analysis).filter(|_| !widths.is_null()) else { return INVALID };
    fill(widths, line.pieces.iter().flat_map(|piece| &piece.clusters).flat_map(|one| shares(one.width, one.to - one.from)));
    OK
}
#[bridge::export]
pub unsafe extern "system" fn ScriptStringCPtoX(analysis: u64, place: i32, trailing: i32, x: *mut i32) -> Answer {
    let Some(line) = line(analysis).filter(|_| !x.is_null()) else { return INVALID };
    if place < 0 || place as usize >= line.units() {
        return INVALID;
    }
    let found = line.seen().into_iter().find(|(piece, _)| (piece.from..piece.to).contains(&(place as usize)));
    found.map_or(INVALID, |(piece, left)| {
        x.write(left + to_x(&piece.spans(), piece.analysis.is_rightward(), place - piece.from as i32, trailing != 0));
        OK
    })
}
#[bridge::export]
pub unsafe extern "system" fn ScriptStringXtoCP(analysis: u64, x: i32, place: *mut i32, trailing: *mut i32) -> Answer {
    let Some(line) = line(analysis).filter(|_| !place.is_null() && !trailing.is_null()) else { return INVALID };
    let seen = line.seen();
    let found = seen.iter().find(|(piece, left)| x < left + piece.width()).or(seen.last());
    found.map_or(INVALID, |(piece, left)| {
        let (at, second) = to_place(&piece.spans(), piece.analysis.is_rightward(), x - left);
        (place.write(piece.from as i32 + at), trailing.write(second));
        OK
    })
}
#[bridge::export]
pub unsafe extern "system" fn ScriptStringValidate(analysis: u64) -> Answer {
    if line(analysis).is_some() { OK } else { INVALID }
}
/// Draws the line. What is between `from` and `to` shows as selected.
#[bridge::export]
pub unsafe extern "system" fn ScriptStringOut(analysis: u64, x: i32, y: i32, options: u32, area: *const Rect, from: i32, to: i32, disabled: i32) -> Answer {
    const OPAQUE: u32 = 2;
    const CLIPPED: u32 = 4;
    const HORIZONTAL: u32 = 7;
    // Background and text, of COLOR_*
    const SELECTED: [i32; 2] = [13, 14];
    const DISABLED: [i32; 2] = [15, 17];
    let Some(line) = line(analysis) else { return INVALID };
    let dc = line.dc;
    // The line has its own places for everything, the DC must not move them.
    let align = SetTextAlign(dc, GetTextAlign(dc) & !HORIZONTAL);
    let mut good = true;
    if options & OPAQUE != 0 && !area.is_null() {
        good &= ExtTextOutW(dc, x, y, options & (OPAQUE | CLIPPED), area, [0].as_ptr(), 0, null()) != 0;
    }
    let clip = options & CLIPPED;
    for (piece, left) in line.seen() {
        good &= draw(dc, piece, x + left, y, clip, area, None) != 0;
    }
    if from < to {
        let colors = if disabled != 0 { DISABLED } else { SELECTED }.map(|index| GetSysColor(index));
        let chosen = from.max(0) as usize..to.max(0) as usize;
        let old = (GetTextColor(dc), SetBkColor(dc, colors[0]), SetBkMode(dc, 1));
        SetTextColor(dc, colors[1]);
        for (piece, left) in line.seen() {
            good &= draw(dc, piece, x + left, y, clip, area, Some((&chosen, line.size[1]))) != 0;
        }
        (SetTextColor(dc, old.0), SetBkColor(dc, old.1), SetBkMode(dc, old.2));
    }
    SetTextAlign(dc, align);
    done(good.into())
}
/// One piece, or only what of it is in the selection, then with a background as high as the line
unsafe fn draw(dc: u64, piece: &Piece, x: i32, y: i32, options: u32, area: *const Rect, only: Option<(&core::ops::Range<usize>, i32)>) -> i32 {
    const OPAQUE: u32 = 2;
    let rightward = piece.analysis.is_rightward();
    let order: Vec<&Cluster> = if rightward { piece.clusters.iter().collect() } else { piece.clusters.iter().rev().collect() };
    let mut at = x;
    // Letters next to each other go out together, so their edges stay as smooth as in any other text.
    let (mut text, mut steps, mut start): (Vec<u16>, Vec<i32>, i32) = (Vec::new(), Vec::new(), x);
    let mut good = true;
    let mut flush = |text: &mut Vec<u16>, steps: &mut Vec<i32>, start: i32, end: i32| {
        if start < end {
            if let Some((_, height)) = only {
                let mut back = [start, y, end, y + height];
                if let Some(area) = area.as_ref().filter(|_| options != 0) {
                    back = [back[0].max(area[0]), back[1].max(area[1]), back[2].min(area[2]), back[3].min(area[3])];
                }
                if back[0] < back[2] && back[1] < back[3] {
                    good &= ExtTextOutW(dc, start, y, OPAQUE, &back, [0].as_ptr(), 0, null()) != 0;
                }
            }
        }
        if !text.is_empty() {
            good &= ExtTextOutW(dc, start, y, options, area, text.as_ptr(), text.len() as u32, steps.as_ptr()) != 0;
        }
        (text.clear(), steps.clear());
    };
    for one in order {
        if only.is_none_or(|(range, _)| range.contains(&one.from)) {
            if one.text.is_empty() {
                // A gap, as from a tab. It still has a background.
                if let Some(last) = steps.last_mut() {
                    *last += one.width;
                } else {
                    (text.push(0x20), steps.push(one.width));
                }
            } else {
                // Accents follow their letter without a step of their own.
                let first = if (0xd800..0xdc00).contains(&one.text[0]) { 2 } else { 1 };
                text.extend(&one.text);
                steps.extend((0..one.text.len()).map(|i| if i + 1 == first { one.width } else { 0 }));
            }
            at += one.width;
        } else {
            flush(&mut text, &mut steps, start, at);
            at += one.width;
            start = at;
        }
        if one.underlined && one.width > 0 && only.is_none() {
            let mut metrics = Metrics::default();
            GetTextMetricsW(dc, &mut metrics);
            let (top, thick) = (y + metrics.ascent + 1, (metrics.height / 16).max(1));
            let (color, line) = (SetBkColor(dc, GetTextColor(dc)), [at - one.width, top, at, top + thick]);
            ExtTextOutW(dc, 0, 0, OPAQUE, &line, [0].as_ptr(), 0, null());
            SetBkColor(dc, color);
        }
    }
    flush(&mut text, &mut steps, start, at);
    good.into()
}
