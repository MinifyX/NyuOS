// SPDX-License-Identifier: GPL-2.0-or-later
//! Pieces of one script and one direction, and the order they are seen in
use crate::*;
use alloc::{boxed::Box, vec::Vec};
use client::Mutex;
use schriftsatz::{bidi::{self, Class}, lines};

/// SCRIPT_ITEM
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Item {
    pub place: i32,
    pub analysis: Analysis,
}
// Number 0 is SCRIPT_UNDEFINED. Then come the scripts of Unicode, and after them what belongs to none.
const SCRIPTS: u16 = 1;
const DIGITS: u16 = 0x101;
const SIGNS: u16 = 0x102;
const CONTROL: u16 = 0x103;
/// A letter with an accent behind it, whatever script it has
const ACCENTED: u16 = 0x104;
const COUNT: usize = 0x105;

fn is_control(c: u32) -> bool {
    c < 0x20 || (0x7f..0xa0).contains(&c) || matches!(c, 0x2028 | 0x2029)
}
fn script(c: u32) -> u16 {
    match schriftsatz::script(c) {
        _ if is_control(c) => CONTROL,
        _ if (0x30..=0x39).contains(&c) => DIGITS,
        schriftsatz::COMMON | schriftsatz::INHERITED => SIGNS,
        script => SCRIPTS + u16::from(script),
    }
}
/// The pieces of a text. Without `base` only the letters themselves say where they run, with it the rules of Unicode do.
pub fn split(text: &[u16], base: Option<u16>) -> Vec<Item> {
    let codes = codes(text);
    let plain: Vec<u32> = codes.iter().map(|code| code.0).collect();
    let (state, given) = (base.unwrap_or(0) & !LEVEL, (base.unwrap_or(0) & LEVEL) as u8);
    let forced = state & OVERRIDE != 0;
    let levels: Vec<u8> = match base {
        _ if forced => plain.iter().map(|_| given).collect(),
        // Tabs and line ends run like the whole line.
        Some(_) => bidi::levels(&plain, given).into_iter().zip(&plain).map(|(level, &c)| if bidi::is_separator(c) { given } else { level.1 }).collect(),
        None => plain.iter().map(|&c| matches!(bidi::class(c), Class::R | Class::AL).into()).collect(),
    };
    let mut items: Vec<Item> = Vec::new();
    // The piece so far: its script, its level and whether it has only blanks
    let (mut now, mut level, mut blank) = (0, 0, true);
    // Digits after letters that run to the left belong to these, even if they run to the right themselves.
    let mut leftward = given & 1 != 0;
    for (i, &(c, place)) in codes.iter().enumerate() {
        let class = bidi::class(c);
        match class {
            Class::L => leftward = false,
            Class::R | Class::AL => leftward = true,
            Class::B => leftward = given & 1 != 0,
            _ => {}
        }
        let is_blank = !is_control(c) && bidi::is_blank(c);
        let mut own = if plain.get(i + 1).is_some_and(|&next| lines::is_attached(next)) && !is_control(c) && !is_blank { ACCENTED } else { script(c) };
        // `1+2` inside a line that has levels is one number.
        let between = own == SIGNS && now == DIGITS && level > 0 && !forced && matches!(class, Class::ES | Class::CS) && plain.get(i + 1).is_some_and(|&next| script(next) == DIGITS);
        if between {
            own = DIGITS;
        }
        let follows = is_blank || lines::is_attached(c);
        // Without levels a blank runs like what stands before it.
        let same = (levels[i] == level || base.is_none() && is_blank) && now != CONTROL && own != CONTROL;
        if !items.is_empty() && same && (follows || blank || own == now) {
            if blank && !is_blank {
                now = own;
                blank = false;
                let analysis = &mut items.last_mut().unwrap().analysis;
                *analysis = analysis_of(own, levels[i], state, leftward && base.is_some());
            }
            continue;
        }
        (now, level, blank) = (own, levels[i], is_blank);
        items.push(Item { place: place as i32, analysis: analysis_of(own, level, state, leftward && base.is_some()) });
    }
    items
}
fn analysis_of(script: u16, level: u8, state: u16, leftward: bool) -> Analysis {
    let right_to_left = level & 1 != 0;
    let laid = right_to_left || script == DIGITS && leftward;
    Analysis { bits: script | if right_to_left { RIGHT_TO_LEFT } else { 0 } | if laid { LAID_RIGHT } else { 0 }, state: state | u16::from(level) & LEVEL }
}
#[bridge::export]
pub unsafe extern "system" fn ScriptItemize(text: *const u16, count: i32, most: i32, control: *const u32, state: *const u16, items: *mut Item, found: *mut i32) -> Answer {
    if text.is_null() || count <= 0 || items.is_null() || most < 2 {
        fill(found, [0]);
        return INVALID;
    }
    let base = if control.is_null() || state.is_null() { None } else { Some(state.read_unaligned()) };
    let pieces = split(slice(text, count), base);
    // One more marks the end. Windows wants room for yet another one.
    if pieces.len() + 1 >= most as usize {
        fill(found, [0]);
        return TOO_SMALL;
    }
    fill(found, [pieces.len() as i32]);
    let end = Item { place: count, analysis: Analysis::default() };
    fill(items, pieces.into_iter().chain([end]));
    OK
}
/// Which piece is seen where, both ways round
#[bridge::export]
pub unsafe extern "system" fn ScriptLayout(count: i32, levels: *const u8, seen: *mut i32, logical: *mut i32) -> Answer {
    if count <= 0 || levels.is_null() || seen.is_null() && logical.is_null() {
        return INVALID;
    }
    let order = bidi::order(slice(levels, count));
    if !logical.is_null() {
        order.iter().enumerate().for_each(|(at, &piece)| logical.add(piece).write(at as i32));
    }
    fill(seen, order.iter().map(|&piece| piece as i32));
    OK
}
/// Letters that need more than one glyph after the other
fn is_complex(c: u32) -> bool {
    c < 0x20 || c > 0xffff || lines::is_attached(c) || is_hidden(c) || matches!(bidi::class(c), Class::R | Class::AL | Class::AN)
        || (0x0700..0x10a0).contains(&c) || (0x1100..0x1200).contains(&c) || (0x1780..0x1e00).contains(&c) || (0x2e80..0xfb00).contains(&c)
}
#[bridge::export]
pub unsafe extern "system" fn ScriptIsComplex(text: *const u16, count: i32, flags: u32) -> Answer {
    const COMPLEX: u32 = 1;
    const ASCII_DIGIT: u32 = 2;
    const NEUTRAL: u32 = 4;
    if text.is_null() || count < 0 {
        return INVALID;
    }
    let found = codes(slice(text, count)).into_iter().any(|(c, _)| flags & COMPLEX != 0 && is_complex(c)
        || flags & ASCII_DIGIT != 0 && (0x30..=0x39).contains(&c)
        || flags & NEUTRAL != 0 && c < 0x2e80 && matches!(bidi::class(c), Class::WS | Class::ON | Class::ES | Class::ET | Class::CS));
    if found { OK } else { NO }
}

/// SCRIPT_PROPERTIES for every number that `ScriptItemize` gives out
static PROPERTIES: Mutex<Option<nt::Word>> = Mutex::new(None);
#[bridge::export]
pub unsafe extern "system" fn ScriptGetProperties(list: *mut u64, count: *mut i32) -> Answer {
    const NUMERIC: u32 = 1 << 16;
    const IS_COMPLEX: u32 = 1 << 17;
    const IS_CONTROL: u32 = 1 << 28;
    if list.is_null() && count.is_null() {
        return INVALID;
    }
    if !list.is_null() {
        let mut known = PROPERTIES.lock();
        let address = *known.get_or_insert_with(|| {
            // Complex are the scripts of letters that are complex. Every letter names its script, the first one decides.
            let mut all = [[0u32; 2]; COUNT];
            (0x80..0xffffu32).filter(|&c| is_complex(c)).for_each(|c| all[usize::from(script(c))][0] = IS_COMPLEX);
            all[0][0] = 0;
            all[usize::from(SIGNS)][0] = 0;
            all[usize::from(DIGITS)][0] = NUMERIC;
            all[usize::from(CONTROL)][0] = IS_COMPLEX | IS_CONTROL;
            all[usize::from(ACCENTED)][0] = IS_COMPLEX;
            let all: &'static [[u32; 2]] = Box::leak(Box::new(all));
            let places: Vec<nt::Word> = all.iter().map(|one| one.as_ptr() as usize as nt::Word).collect();
            Box::leak(places.into_boxed_slice()).as_ptr() as usize as nt::Word
        });
        list.write(address as u64);
    }
    fill(count, [COUNT as i32]);
    OK
}
/// SCRIPT_DIGITSUBSTITUTE: the languages of both kinds of digits, which of them, and a number for later
#[bridge::export]
pub unsafe extern "system" fn ScriptApplyDigitSubstitution(digits: *const u32, control: *mut u32, state: *mut u16) -> Answer {
    const CONTEXT: u32 = 0x1_0000;
    const SUBSTITUTE: u16 = 0x100;
    if control.is_null() || state.is_null() {
        return INVALID;
    }
    let mut own = [0u32; 3];
    if digits.is_null() {
        let answer = ScriptRecordDigitSubstitution(0x400, own.as_mut_ptr());
        if answer != OK {
            return answer;
        }
    } else {
        own = digits.cast::<[u32; 3]>().read_unaligned();
    }
    let (national, traditional) = (own[0] & 0xffff, own[0] >> 16);
    let (language, on) = match own[1] & 0xff {
        0 => (traditional | CONTEXT, true),
        1 => (national, false),
        2 => (national, true),
        3 => (traditional, true),
        _ => return INVALID,
    };
    control.write(control.read() & !0x1_ffff | language);
    state.write(state.read() & !SUBSTITUTE | if on { SUBSTITUTE } else { 0 });
    OK
}
/// What the language wants for its digits. All languages of NyuOS write 0 to 9.
#[bridge::export]
pub unsafe extern "system" fn ScriptRecordDigitSubstitution(language: u32, digits: *mut u32) -> Answer {
    const NONE: u32 = 1;
    if digits.is_null() {
        return INVALID;
    }
    let language = match language & 0xffff {
        0 | 0x400 | 0x800 => u32::from(GetUserDefaultLangID()),
        language => language,
    };
    fill(digits, [language | language << 16, NONE, 0]);
    OK
}
