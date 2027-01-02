// SPDX-License-Identifier: GPL-2.0-or-later
//! Uniscribe (`usp10`) and GDI+ streams on files. Runs the same on real Windows, `scripts.txt` comes from there.
//! Positions are counted in columns of a font with fixed width, so they do not depend on which font it is.
use alloc::{format, string::String, vec, vec::Vec};
use core::ptr::{null, null_mut};
use nt::Word;

#[bridge::import]
#[link(name = "usp10", kind = "raw-dylib")]
extern "system" {
    fn ScriptStringAnalyse(dc: u64, text: *const u16, count: i32, glyphs: i32, charset: i32, flags: u32, width: i32, control: *const u32, state: *const u16,
        steps: *const i32, tabs: *const Tabs, class: *const u8, result: *mut u64) -> u32;
    fn ScriptStringFree(analysis: *mut u64) -> u32;
    fn ScriptString_pSize(analysis: u64) -> *const [i32; 2];
    fn ScriptString_pcOutChars(analysis: u64) -> *const i32;
    fn ScriptString_pLogAttr(analysis: u64) -> *const u8;
    fn ScriptStringGetOrder(analysis: u64, order: *mut u32) -> u32;
    fn ScriptStringGetLogicalWidths(analysis: u64, widths: *mut i32) -> u32;
    fn ScriptStringCPtoX(analysis: u64, place: i32, trailing: i32, x: *mut i32) -> u32;
    fn ScriptStringXtoCP(analysis: u64, x: i32, place: *mut i32, trailing: *mut i32) -> u32;
    fn ScriptStringValidate(analysis: u64) -> u32;
    fn ScriptStringOut(analysis: u64, x: i32, y: i32, options: u32, area: *const [i32; 4], from: i32, to: i32, disabled: i32) -> u32;
    fn ScriptItemize(text: *const u16, count: i32, most: i32, control: *const u32, state: *const u16, items: *mut Item, found: *mut i32) -> u32;
    fn ScriptLayout(count: i32, levels: *const u8, seen: *mut i32, logical: *mut i32) -> u32;
    fn ScriptBreak(text: *const u16, count: i32, analysis: *const [u16; 2], marks: *mut u8) -> u32;
    fn ScriptIsComplex(text: *const u16, count: i32, flags: u32) -> u32;
    fn ScriptShape(dc: u64, cache: *mut u64, text: *const u16, count: i32, most: i32, analysis: *mut [u16; 2], glyphs: *mut u16, clusters: *mut u16, looks: *mut u16, found: *mut i32) -> u32;
    fn ScriptPlace(dc: u64, cache: *mut u64, glyphs: *const u16, count: i32, looks: *const u16, analysis: *mut [u16; 2], steps: *mut i32, offsets: *mut [i32; 2], sums: *mut [i32; 3]) -> u32;
    fn ScriptCPtoX(place: i32, trailing: i32, chars: i32, glyphs: i32, clusters: *const u16, looks: *const u16, steps: *const i32, analysis: *const [u16; 2], x: *mut i32) -> u32;
    fn ScriptXtoCP(x: i32, chars: i32, glyphs: i32, clusters: *const u16, looks: *const u16, steps: *const i32, analysis: *const [u16; 2], place: *mut i32, trailing: *mut i32) -> u32;
    fn ScriptGetCMap(dc: u64, cache: *mut u64, text: *const u16, count: i32, flags: u32, glyphs: *mut u16) -> u32;
    fn ScriptJustify(looks: *const u16, steps: *const i32, count: i32, more: i32, least: i32, result: *mut i32) -> u32;
    fn ScriptCacheGetHeight(dc: u64, cache: *mut u64, height: *mut i32) -> u32;
    fn ScriptFreeCache(cache: *mut u64) -> u32;
    fn ScriptGetFontProperties(dc: u64, cache: *mut u64, properties: *mut [i32; 4]) -> u32;
    fn ScriptGetLogicalWidths(analysis: *const [u16; 2], chars: i32, glyphs: i32, steps: *const i32, clusters: *const u16, looks: *const u16, widths: *mut i32) -> u32;
    fn ScriptApplyDigitSubstitution(digits: *const u32, control: *mut u32, state: *mut u16) -> u32;
}
#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
#[allow(clashing_extern_declarations)]
extern "system" {
    fn CreateCompatibleDC(dc: u64) -> u64;
    fn DeleteDC(dc: u64) -> i32;
    fn SelectObject(dc: u64, object: u64) -> u64;
    fn DeleteObject(object: u64) -> i32;
    fn CreateFontW(height: i32, width: i32, angle: i32, slope: i32, weight: i32, italic: u32, underline: u32, strike: u32, set: u32, a: u32, b: u32, c: u32, family: u32, name: *const u16) -> u64;
    fn CreateDIBSection(dc: u64, info: *const i32, usage: u32, bits: *mut *mut u32, section: u64, offset: u32) -> u64;
    fn GetTextExtentPoint32W(dc: u64, text: *const u16, count: i32, size: *mut [i32; 2]) -> i32;
    fn GetGlyphIndicesW(dc: u64, text: *const u16, count: i32, target: *mut u16, flags: u32) -> u32;
    fn SetBkMode(dc: u64, mode: i32) -> i32;
    fn EnumFontFamiliesExW(dc: u64, font: *const [u8; 92], work: unsafe extern "system" fn(*const u16, *const u8, u32, nt::SignedWord) -> i32, parameter: i64, flags: u32) -> i32;
}
#[bridge::import]
#[link(name = "gdiplus", kind = "raw-dylib")]
#[allow(clashing_extern_declarations)]
extern "system" {
    fn GdiplusStartup(token: *mut u64, input: *const Start, output: *mut u8) -> i32;
    fn GdiplusShutdown(token: u64);
    fn GdipCreateStreamOnFile(name: *const u16, access: u32, stream: *mut u64) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
#[allow(clashing_extern_declarations)]
extern "system" {
    fn GetTempPathW(size: u32, buffer: *mut u16) -> u32;
    fn DeleteFileW(name: *const u16) -> i32;
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Item {
    place: i32,
    analysis: [u16; 2],
}
/// SCRIPT_TABDEF
#[repr(C)]
struct Tabs {
    count: i32,
    scale: i32,
    stops: *const i32,
    origin: i32,
}
#[repr(C)]
struct Start {
    version: u32,
    debug: Word,
    flags: [i32; 2],
}
const TEXTS: [&str; 19] = ["a-b c/d", "日本。語", "a 1+2", "אב 1+2", "a (b) [c]", "Hallo Welt", "a", "ab, 12 cd.", "  x  ", "אבג", "ab אבג cd", "אב 12 (גד)", "e\u{301}a\u{308}", "a\tb", "x\r\ny", "Ж я", "漢字 かな", "a\u{1f600}b", "1+2=3"];

fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}
unsafe fn items(text: &[u16], control: *const u32, state: *const u16) -> (u32, Vec<Item>) {
    let (mut items, mut found) = (vec![Item::default(); text.len() + 2], -7);
    let answer = ScriptItemize(text.as_ptr(), text.len() as i32, items.len() as i32, control, state, items.as_mut_ptr(), &mut found);
    items.truncate(if answer == 0 { found as usize + 1 } else { 0 });
    (answer, items)
}
unsafe fn itemizing(out: &mut String) {
    for text in TEXTS {
        let text16 = units(text);
        for (name, control, state) in [("plain", null(), null()), ("left", &0u32 as *const u32, &0u16 as *const u16), ("right", &0, &1)] {
            let (answer, items) = items(&text16, control, state);
            *out += &format!("{text:?} {name}: {answer:x}");
            for item in &items {
                let [bits, state] = item.analysis;
                *out += &format!(" {}{}{}/{}", item.place, if bits & 0x400 != 0 { "r" } else { "l" }, if bits & 0x800 != 0 { "R" } else { "L" }, state & 31);
            }
            *out += "\n";
        }
    }
    let (text, mut items, mut found) = (units("ab אב"), [Item::default(); 6], 7);
    for most in [0, 1, 2, 3, 4, 5] {
        *out += &format!("most {most}: {:x} {found}\n", ScriptItemize(text.as_ptr(), 5, most, null(), null(), items.as_mut_ptr(), &mut found));
    }
    *out += &format!("wrong: {:x} {:x} {:x}\n", ScriptItemize(null(), 5, 4, null(), null(), items.as_mut_ptr(), &mut found), ScriptItemize(text.as_ptr(), 0, 4, null(), null(), items.as_mut_ptr(), &mut found),
        ScriptItemize(text.as_ptr(), 5, 4, null(), null(), null_mut(), &mut found));
}
unsafe fn breaking(out: &mut String) {
    for text in TEXTS {
        let text16 = units(text);
        let (_, items) = items(&text16, null(), null());
        *out += &format!("{text:?} breaks:");
        for pair in items.windows(2) {
            let (from, count) = (pair[0].place as usize, pair[1].place - pair[0].place);
            let mut marks = vec![0u8; count as usize];
            let answer = ScriptBreak(text16[from..].as_ptr(), count, &pair[0].analysis, marks.as_mut_ptr());
            *out += &format!(" {answer:x}{marks:x?}");
        }
        *out += &format!(", complex {:x} {:x} {:x}\n", ScriptIsComplex(text16.as_ptr(), text16.len() as i32, 1), ScriptIsComplex(text16.as_ptr(), text16.len() as i32, 2), ScriptIsComplex(text16.as_ptr(), text16.len() as i32, 4));
    }
}
unsafe fn ordering(out: &mut String) {
    for levels in [&[0u8, 0, 0][..], &[1, 1, 1], &[0, 1, 1, 0], &[1, 2, 2, 1, 1], &[0, 1, 2, 2, 3, 1, 0], &[2, 1, 2]] {
        let (mut seen, mut logical) = (vec![0i32; levels.len()], vec![0i32; levels.len()]);
        *out += &format!("order {levels:?}: {:x} {seen:?} {logical:?}\n", ScriptLayout(levels.len() as i32, levels.as_ptr(), seen.as_mut_ptr(), logical.as_mut_ptr()));
    }
    *out += &format!("order without targets: {:x} {:x}\n", ScriptLayout(1, [0u8].as_ptr(), null_mut(), null_mut()), ScriptLayout(0, [0u8].as_ptr(), null_mut(), null_mut()));
}
unsafe fn strings(dc: u64, column: i32, line: i32, pixels: *mut u32, out: &mut String) {
    const GLYPHS: u32 = 0x80;
    const FALLBACK: u32 = 0x20;
    const BREAK: u32 = 0x40;
    const CLIP: u32 = 4;
    const FIT: u32 = 8;
    const TAB: u32 = 2;
    const RTL: u32 = 0x100;
    let columns = |x: i32| if x % column == 0 { format!("{}", x / column) } else { format!("~{}", (2 * x + column) / (2 * column)) };
    let plain = |text: &str| text.chars().all(|c| c.is_ascii() || c > '\u{300}' && c < '\u{370}');
    for text in TEXTS.iter().filter(|text| plain(text)) {
        let text16 = units(text);
        for (name, flags, width) in [("plain", GLYPHS | FALLBACK, 0), ("breaks", GLYPHS | BREAK, 0), ("right", GLYPHS | FALLBACK | RTL, 0), ("clip", GLYPHS | CLIP, 3 * column + 1), ("tab", GLYPHS | TAB, 0)] {
            let mut analysis = 7;
            let answer = ScriptStringAnalyse(dc, text16.as_ptr(), text16.len() as i32, text16.len() as i32 * 3 / 2 + 16, -1, flags, width, null(), null(), null(), null(), null(), &mut analysis);
            *out += &format!("{text:?} {name}: {answer:x}");
            if answer == 0 {
                let size = ScriptString_pSize(analysis).read();
                let shown = ScriptString_pcOutChars(analysis);
                let shown = if shown.is_null() { -1 } else { shown.read() };
                *out += &format!(" size {} {}, chars {shown}, valid {:x}", columns(size[0]), size[1] == line, ScriptStringValidate(analysis));
                let count = text16.len();
                let (mut order, mut widths) = (vec![99u32; count], vec![-9i32; count]);
                let answers = [ScriptStringGetOrder(analysis, order.as_mut_ptr()), ScriptStringGetLogicalWidths(analysis, widths.as_mut_ptr())];
                *out += &format!(" {answers:x?} order {order:?} widths {:?}", widths.iter().map(|&x| columns(x)).collect::<Vec<_>>());
                let marks = ScriptString_pLogAttr(analysis);
                if !marks.is_null() && flags & BREAK != 0 {
                    *out += &format!(" marks {:x?}", core::slice::from_raw_parts(marks, count));
                }
                *out += " carets";
                for place in 0..shown.max(0) {
                    let (mut lead, mut trail) = (-9, -9);
                    ScriptStringCPtoX(analysis, place, 0, &mut lead);
                    ScriptStringCPtoX(analysis, place, 1, &mut trail);
                    *out += &format!(" {}-{}", columns(lead), columns(trail));
                }
                *out += " hits";
                for x in [-5, 1, column - 1, column * 2 + 1, size[0] + 5] {
                    let (mut place, mut trailing) = (-9, -9);
                    let answer = ScriptStringXtoCP(analysis, x, &mut place, &mut trailing);
                    *out += &format!(" {answer:x}:{place}/{trailing}");
                }
                *out += &format!(" free {:x} {}", ScriptStringFree(&mut analysis), analysis == 0);
            }
            *out += "\n";
        }
    }
    let text = units("ab cd");
    let (mut analysis, mut end) = (0, -9);
    let answer = ScriptStringAnalyse(dc, text.as_ptr(), 5, 24, -1, GLYPHS | FIT, 20 * column, null(), null(), null(), null(), null(), &mut analysis);
    ScriptStringCPtoX(analysis, 4, 1, &mut end);
    *out += &format!("fit: {answer:x} {} {}, free {:x}\n", columns(ScriptString_pSize(analysis).read()[0]), columns(end), ScriptStringFree(&mut analysis));
    let text = units("ab");
    *out += &format!("without text {:x}, without glyphs {:x}, too few {:x}, without dc {:x}\n", ScriptStringAnalyse(dc, null(), 2, 20, -1, GLYPHS, 0, null(), null(), null(), null(), null(), &mut analysis),
        ScriptStringAnalyse(dc, text.as_ptr(), 2, 0, -1, GLYPHS, 0, null(), null(), null(), null(), null(), &mut analysis), ScriptStringAnalyse(dc, text.as_ptr(), 2, 1, -1, GLYPHS, 0, null(), null(), null(), null(), null(), &mut analysis),
        ScriptStringAnalyse(0, text.as_ptr(), 2, 20, -1, GLYPHS, 0, null(), null(), null(), null(), null(), &mut analysis));
    *out += &format!("empty {:x}, free nothing {:x} {:x}\n", ScriptStringAnalyse(dc, text.as_ptr(), 0, 20, -1, GLYPHS, 0, null(), null(), null(), null(), null(), &mut analysis), ScriptStringFree(null_mut()), ScriptStringFree(&mut 0));
    // What the program prescribes: a width for each character, and its own tab stops
    let (steps, stops) = ([2 * column, 3 * column], [5 * column]);
    *out += &format!("steps {:x}", ScriptStringAnalyse(dc, text.as_ptr(), 2, 20, -1, GLYPHS, 0, null(), null(), steps.as_ptr(), null(), null(), &mut analysis));
    *out += &format!(" {}\n", columns(ScriptString_pSize(analysis).read()[0]));
    ScriptStringFree(&mut analysis);
    for (count, scale, origin) in [(1, 0, 0), (0, 0, 0), (1, 0, column), (1, 4, 0), (1, 8, 0), (1, 4, column), (1, 4, 6 * column)] {
        let (tabs, text) = (Tabs { count, scale, stops: stops.as_ptr(), origin }, units("a\tb\tc"));
        let answer = ScriptStringAnalyse(dc, text.as_ptr(), 5, 24, -1, GLYPHS | TAB, 0, null(), null(), null(), &tabs, null(), &mut analysis);
        *out += &format!("tabs {count} {scale} {}: {answer:x} {}\n", origin / column, if answer == 0 { columns(ScriptString_pSize(analysis).read()[0]) } else { String::new() });
        ScriptStringFree(&mut analysis);
    }
    // Drawing: which columns got ink
    SetBkMode(dc, 1);
    for (name, text, options, area, from, to) in [("plain", "W W", 0, None, 0, 0), ("clipped", "WWW", 4, Some([column, 0, 2 * column, line]), 0, 0), ("selected", "W W", 0, None, 2, 3)] {
        core::slice::from_raw_parts_mut(pixels, WIDE * HIGH).fill(0xff_ffff);
        let text = units(text);
        ScriptStringAnalyse(dc, text.as_ptr(), text.len() as i32, 24, -1, GLYPHS, 0, null(), null(), null(), null(), null(), &mut analysis);
        let answer = ScriptStringOut(analysis, 0, 0, options, area.as_ref().map_or(null(), |area| area), from, to, 0);
        ScriptStringFree(&mut analysis);
        // The middle of each column, a letter next to it may reach over a little.
        let inked: Vec<bool> = (0..4).map(|i| (0..line as usize).any(|y| (i * column as usize + 3..(i + 1) * column as usize - 3).any(|x| pixels.add(y * WIDE + x).read() & 0xff_ffff != 0xff_ffff))).collect();
        *out += &format!("draw {name}: {answer:x} {inked:?}\n");
    }
}
unsafe fn shaping(dc: u64, column: i32, line: i32, out: &mut String) {
    let columns = |x: i32| if x % column == 0 { format!("{}", x / column) } else { format!("~{}", (2 * x + column) / (2 * column)) };
    let mut cache = 0;
    for (text, right) in [("abc d", false), ("e\u{301}x", false), ("(ab)", true), ("12", false)] {
        let text16 = units(text);
        let (_, items) = items(&text16, &0, &right.into());
        for pair in items.windows(2) {
            let (from, count) = (pair[0].place as usize, (pair[1].place - pair[0].place) as usize);
            let mut analysis = pair[0].analysis;
            let (mut glyphs, mut clusters, mut looks, mut found) = (vec![0u16; 32], vec![77u16; count], vec![0u16; 32], -7);
            let mut first = ScriptShape(0, &mut cache, text16[from..].as_ptr(), count as i32, 32, &mut analysis, glyphs.as_mut_ptr(), clusters.as_mut_ptr(), looks.as_mut_ptr(), &mut found);
            *out += &format!("shape {text:?} {from}+{count}: {}", if first == 0x8000_000a { "asks for the dc" } else { "knows" });
            if first != 0 {
                first = ScriptShape(dc, &mut cache, text16[from..].as_ptr(), count as i32, 32, &mut analysis, glyphs.as_mut_ptr(), clusters.as_mut_ptr(), looks.as_mut_ptr(), &mut found);
            }
            *out += &format!(" {first:x} {found} {clusters:?}");
            if first != 0 {
                *out += "\n";
                continue;
            }
            let mut plain = vec![0u16; count];
            GetGlyphIndicesW(dc, text16[from..].as_ptr(), count as i32, plain.as_mut_ptr(), 0);
            let looks = &mut looks[..found as usize];
            let (mut steps, mut offsets, mut sums) = (vec![0i32; 32], vec![[0i32; 2]; 32], [0i32; 3]);
            let answer = ScriptPlace(dc, &mut cache, glyphs.as_ptr(), found, looks.as_ptr(), &mut analysis, steps.as_mut_ptr(), offsets.as_mut_ptr(), &mut sums);
            *out += &format!(" same {} starts {:?}, place {answer:x} {:?} sum {}", glyphs[..found as usize] == plain[..], looks.iter().map(|look| look >> 4 & 1).collect::<Vec<_>>(),
                steps[..found as usize].iter().map(|&x| columns(x)).collect::<Vec<_>>(), columns(sums.iter().sum()));
            for place in 0..=count as i32 {
                let (mut lead, mut trail) = (-9, -9);
                let answers = (ScriptCPtoX(place, 0, count as i32, found, clusters.as_ptr(), looks.as_ptr(), steps.as_ptr(), &analysis, &mut lead), ScriptCPtoX(place, 1, count as i32, found, clusters.as_ptr(), looks.as_ptr(), steps.as_ptr(), &analysis, &mut trail));
                *out += &format!(" {:x}{:x}:{}-{}", answers.0, answers.1, columns(lead), columns(trail));
            }
            for x in [-3, 1, column - 2, 100 * column] {
                let (mut place, mut trailing) = (-9, -9);
                let answer = ScriptXtoCP(x, count as i32, found, clusters.as_ptr(), looks.as_ptr(), steps.as_ptr(), &analysis, &mut place, &mut trailing);
                *out += &format!(" {answer:x}@{place}/{trailing}");
            }
            let mut widths = vec![0i32; count];
            ScriptGetLogicalWidths(&analysis, count as i32, found, steps.as_ptr(), clusters.as_ptr(), looks.as_ptr(), widths.as_mut_ptr());
            *out += &format!(" widths {:?}\n", widths.iter().map(|&x| columns(x)).collect::<Vec<_>>());
        }
    }
    let text = units("abc");
    let (mut analysis, mut found) = (items(&text, null(), null()).1[0].analysis, -7);
    let (mut glyphs, mut clusters, mut looks) = ([0u16; 8], [0u16; 8], [0u16; 8]);
    *out += &format!("too few glyphs {:x}\n", ScriptShape(dc, &mut cache, text.as_ptr(), 3, 2, &mut analysis, glyphs.as_mut_ptr(), clusters.as_mut_ptr(), looks.as_mut_ptr(), &mut found));
    let (mut height, mut properties) = (0, [16, 0, 0, 0]);
    *out += &format!("height {:x} {}, properties {:x} {:x}\n", ScriptCacheGetHeight(dc, &mut cache, &mut height), height == line, ScriptGetFontProperties(dc, &mut cache, &mut properties), ScriptGetFontProperties(dc, &mut cache, &mut [3, 0, 0, 0]));
    let mut plain = [0u16; 3];
    GetGlyphIndicesW(dc, text.as_ptr(), 3, plain.as_mut_ptr(), 0);
    *out += &format!("map {:x} {}", ScriptGetCMap(dc, &mut cache, text.as_ptr(), 3, 0, glyphs.as_mut_ptr()), glyphs[..3] == plain);
    *out += &format!(", unknown {:x}\n", ScriptGetCMap(dc, &mut cache, [0xe123u16].as_ptr(), 1, 0, glyphs.as_mut_ptr()));
    *out += &format!("free {:x} {} {:x}\n", ScriptFreeCache(&mut cache), cache == 0, ScriptFreeCache(&mut cache));
    for (kinds, more) in [([2u16, 4, 2, 2], 12), ([2, 4, 4, 2], 13), ([2, 2, 2, 2], 7), ([2, 4, 2, 2], -6), ([0, 4, 2, 2], 9), ([2, 2, 2, 2], -3), ([4, 1, 4, 4], 10), ([4, 1, 4, 1], 11), ([4, 4, 4, 4], 9), ([0, 0, 0, 0], 8), ([4, 1, 4, 4], -4)] {
        let mut result = [0i32; 4];
        *out += &format!("justify {kinds:?} {more}: {:x} {result:?}", ScriptJustify(kinds.as_ptr(), [10, 5, 10, 10].as_ptr(), 4, more, 2, result.as_mut_ptr()));
        *out += &format!(" {result:?}\n");
    }
    let (mut control, mut state) = (0u32, 0u16);
    for kind in 0..4u32 {
        // SCRIPT_DIGITSUBSTITUTE: two languages, the kind and a reserved number
        let answer = ScriptApplyDigitSubstitution([0x0409 | 0x0c01 << 16, kind, 0].as_ptr(), &mut control, &mut state);
        *out += &format!("digits {kind}: {answer:x} {control:x} {state:x}\n");
    }
}
unsafe fn streams(out: &mut String) {
    let (mut token, mut stream) = (0, 7);
    let mut folder = vec![0u16; 300];
    let length = GetTempPathW(300, folder.as_mut_ptr()) as usize;
    folder.truncate(length);
    let path: Vec<u16> = folder.into_iter().chain(units("nyu-strom.bin")).chain([0]).collect();
    DeleteFileW(path.as_ptr());
    *out += &format!("stream before the start {}\n", GdipCreateStreamOnFile(path.as_ptr(), 0x4000_0000, &mut stream));
    GdiplusStartup(&mut token, &Start { version: 1, debug: 0, flags: [0; 2] }, null_mut());
    for (name, access) in [("missing", 0x8000_0000u32), ("write", 0x4000_0000), ("read", 0x8000_0000), ("both", 0xc000_0000), ("none", 0), ("other", 1), ("write again", 0x4000_0000), ("read again", 0x8000_0000)] {
        stream = 7;
        let answer = GdipCreateStreamOnFile(path.as_ptr(), access, &mut stream);
        *out += &format!("stream {name}: {answer} {}", match stream { 0 => "nothing", 7 => "untouched", _ => "one" });
        if answer == 0 {
            let method = |number: usize| (stream as *const *const usize).read().add(number).read();
            let (mut done, mut data) = (77, [0u8; 8]);
            let answer = bridge::call!(method(4); unsafe extern "system" fn(u64, *const u8, u32, *mut u32) -> u32; stream, b"Hallo".as_ptr(), 5, &mut done);
            *out += &format!(" write {answer:x} {done}");
            let answer = bridge::call!(method(5); unsafe extern "system" fn(u64, nt::FullSigned, u32, *mut nt::Full) -> u32; stream, 0, 0, null_mut());
            *out += &format!(" seek {answer:x}");
            let answer = bridge::call!(method(3); unsafe extern "system" fn(u64, *mut u8, u32, *mut u32) -> u32; stream, data.as_mut_ptr(), 8, &mut done);
            *out += &format!(" read {answer:x} {done} {:?}", String::from_utf8_lossy(&data));
            bridge::call!(method(2); unsafe extern "system" fn(u64) -> u32; stream);
        }
        *out += "\n";
    }
    *out += &format!("stream wrong: {} {}\n", GdipCreateStreamOnFile(null(), 0x8000_0000, &mut stream), GdipCreateStreamOnFile(path.as_ptr(), 0x8000_0000, null_mut()));
    DeleteFileW(path.as_ptr());
    GdiplusShutdown(token);
}
const WIDE: usize = 200;
const HIGH: usize = 40;
/// Counts the fonts and adds up their names, so that two lists can be compared.
unsafe extern "system" fn count(font: *const u16, _: *const u8, _: u32, sum: nt::SignedWord) -> i32 {
    let sum = sum as usize as *mut u64;
    let name = core::slice::from_raw_parts(font.add(14), 32);
    *sum = name.iter().take_while(|&&c| c != 0).fold(*sum + 1, |sum, &c| sum.rotate_left(5) ^ u64::from(c));
    7
}
unsafe extern "system" fn differ(font: *const u16, _: *const u8, _: u32, others: nt::SignedWord) -> i32 {
    let name = core::slice::from_raw_parts(font.add(14), 13);
    *(others as usize as *mut u64) += u64::from(!name.iter().copied().eq("MS Shell Dlg\0".encode_utf16()));
    8
}
/// A terminal asks for all fonts without saying anything about them.
unsafe fn listing(dc: u64, out: &mut String) {
    let mut any = [0; 92];
    any[23] = 1; // DEFAULT_CHARSET
    let mut sums = [0u64; 2];
    let first = EnumFontFamiliesExW(dc, null(), count, &raw mut sums[0] as usize as i64, 0);
    let second = EnumFontFamiliesExW(dc, &any, count, &raw mut sums[1] as usize as i64, 0);
    // This one is no font, another one stands in for it. It is listed under the name that was asked for.
    "MS Shell Dlg".bytes().enumerate().for_each(|(i, c)| any[28 + 2 * i] = c);
    let mut others = 0u64;
    let third = EnumFontFamiliesExW(dc, &any, differ, &raw mut others as usize as i64, 0);
    *out += &format!("stand-in: {third} {others}\n");
    *out += &format!("fonts without a wish: {first} {second} {} {}\n", sums[0] == sums[1], sums[0] != 0);
}
pub unsafe fn run() -> String {
    let mut out = String::new();
    let dc = CreateCompatibleDC(0);
    let mut pixels = null_mut();
    let bitmap = CreateDIBSection(dc, [40, WIDE as i32, -(HIGH as i32), 1 | 32 << 16, 0, 0, 0, 0, 0, 0].as_ptr(), 0, &mut pixels, 0, 0);
    let old = SelectObject(dc, bitmap);
    let name: Vec<u16> = units("Courier New\0");
    let font = CreateFontW(-20, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 0, 0x31, name.as_ptr());
    let before = SelectObject(dc, font);
    let mut size = [0; 2];
    GetTextExtentPoint32W(dc, units("a").as_ptr(), 1, &mut size);
    itemizing(&mut out);
    breaking(&mut out);
    ordering(&mut out);
    strings(dc, size[0], size[1], pixels, &mut out);
    shaping(dc, size[0], size[1], &mut out);
    streams(&mut out);
    listing(dc, &mut out);
    SelectObject(dc, before);
    SelectObject(dc, old);
    [font, bitmap].into_iter().for_each(|object| { DeleteObject(object); });
    DeleteDC(dc);
    out
}
