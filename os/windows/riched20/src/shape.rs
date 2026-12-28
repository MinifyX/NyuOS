// SPDX-License-Identifier: GPL-2.0-or-later
//! `ITextFont` und `ITextPara`: Aussehen von Zeichen und Absätzen.
//!
//! Frisch von einem Bereich geholt, gehören sie zu ihm und ändern den Text. Ein Duplikat steht für sich und wirkt erst,
//! wenn ein Programm es wieder einem Bereich gibt.
use crate::{control::*, format::*, link::{no_types, text_model, DISPATCH}, tom::*};
use alloc::{boxed::Box, vec::Vec};
use client::Mutex;
use com::{drop_count, hold, refuse, release, Guid, Table, INVALID, NO, NOT_IMPLEMENTED, NO_INTERFACE, NULL_POINTER, OK, UNKNOWN};
use core::sync::atomic::AtomicU32;

const AUTO: i32 = -9_999_997;
/// Größtes Maß in Punkten, ab hier lehnt Windows ab.
const MOST_POINTS: f32 = 1638.0;
/// Bei Abständen von Absätzen geht mehr.
const MOST_FAR: f32 = 10_000.0;
/// Alle Eigenschaften, die ein Programm setzen kann
const ALL: u32 = !LINK;
/// Kein Bereich darf gleichzeitig hoch- und tiefgestellt sein.
const RAISED: u32 = SUBSCRIPT | SUPERSCRIPT;

/// Schrift oder Absatz mit dem, was davon unbestimmt ist, weil der Bereich gemischt ist
#[repr(C)]
struct Shape<T> {
    table: *const (),
    count: AtomicU32,
    /// Der Bereich, zu dem es gehört, sonst 0. Er wird gehalten.
    range: u64,
    state: Mutex<State<T>>,
}
#[derive(Clone, PartialEq)]
struct State<T> {
    value: T,
    /// Eigenschaften ohne eindeutigen Wert, als Bits der Maske
    open: u32,
}
type Font = Shape<Look>;
type Paragraph = Shape<Para>;

/// Übliche Schrift: Segoe UI mit 9,75 Punkten, bei uns die des Systems
const EMPTY: Look = {
    let (mut name, text) = ([0; 32], b"Segoe UI");
    let mut i = 0;
    while i < text.len() {
        name[i] = text[i] as u16;
        i += 1;
    }
    Look { effects: AUTO_BACK | AUTO_COLOR, height: 195, offset: 0, color: 0, back: 0, weight: 400, charset: 1, pitch: 0, name, picture: 0,
        line: 0, animation: 0, language: 0, kerning: 0, spacing: 0 }
};

/// Was Schrift und Absatz gemeinsam haben
trait Kindred: Sized + Clone {
    const NUMBER: u32;
    /// Das ganze Aussehen in einem Bereich
    fn read(control: &Control, span: (usize, usize), own: bool) -> State<Self>;
    /// Der übliche Wert eines Felds
    fn normal(control: &Control) -> Self;
    /// Vorgabe für ein Duplikat, das kein Feld mehr kennt
    fn plain() -> Self;
    fn write(control: &mut Control, span: (usize, usize), own: bool, mask: u32, value: &Self);
    fn merge(&self, mask: u32, value: &Self) -> Self;
    fn differs(&self, other: &Self) -> u32;
}
impl Kindred for Look {
    const NUMBER: u32 = 3;
    fn read(control: &Control, (start, end): (usize, usize), own: bool) -> State<Self> {
        let document = &control.document;
        let marks = &document.marks()[start.min(document.len())..end.min(document.len())];
        let Some(&first) = marks.first() else {
            let mark = if own { control.next } else { None }.unwrap_or_else(|| document.mark_at(start.min(document.len())));
            return State { value: document.look(mark).clone(), open: 0 };
        };
        let value = document.look(first).clone();
        let (mut open, mut last) = (0, first);
        for &mark in marks.iter().filter(|&&mark| mark != first) {
            if mark != last {
                (open, last) = (open | value.difference(document.look(mark)), mark);
            }
        }
        State { value, open }
    }
    fn normal(control: &Control) -> Self {
        control.document.look(control.document.normal).clone()
    }
    fn plain() -> Self {
        EMPTY
    }
    fn write(control: &mut Control, (start, end): (usize, usize), own: bool, mask: u32, value: &Self) {
        let length = control.document.len();
        let (range, format) = (start.min(length)..end.min(length), CharFormat { mask, look: value.clone() });
        if !range.is_empty() {
            let marks = (control.anchor, control.caret);
            control.document.restyle(range, &format, marks);
        } else if own {
            // Ohne Auswahl gilt es für den nächsten Text.
            let mark = control.mark();
            let look = control.document.look(mark).apply(&format);
            control.next = Some(control.document.intern(look));
        }
    }
    fn merge(&self, mask: u32, value: &Self) -> Self {
        self.apply(&CharFormat { mask, look: value.clone() })
    }
    fn differs(&self, other: &Self) -> u32 {
        self.difference(other)
    }
}
impl Kindred for Para {
    const NUMBER: u32 = 4;
    fn read(control: &Control, (start, end): (usize, usize), _own: bool) -> State<Self> {
        let document = &control.document;
        let (first, last) = document.paras_of(start.min(document.len())..end.min(document.len()));
        let value = document.paras()[first].clone();
        let open = document.paras()[first..=last].iter().fold(0, |open, para| open | value.difference(para));
        State { value, open }
    }
    fn normal(_control: &Control) -> Self {
        Self::plain()
    }
    fn plain() -> Self {
        Para { align: 1, ..Para::default() }
    }
    fn write(control: &mut Control, (start, end): (usize, usize), _own: bool, mask: u32, value: &Self) {
        let length = control.document.len();
        let marks = (control.anchor, control.caret);
        control.document.reshape(start.min(length)..end.min(length), &ParaFormat { mask, para: value.clone() }, marks);
    }
    fn merge(&self, mask: u32, value: &Self) -> Self {
        self.apply(&ParaFormat { mask, para: value.clone() })
    }
    fn differs(&self, other: &Self) -> u32 {
        self.difference(other)
    }
}
impl<T: Kindred> Shape<T> {
    unsafe fn range(&self) -> Option<&TextRange> {
        (self.range as *const TextRange).as_ref()
    }
    unsafe fn state(&self) -> Result<State<T>, u32> {
        match self.range() {
            Some(range) => range.link.with(|control| T::read(control, range.span_in(control), range.is_selection())),
            None => Ok(self.state.lock().clone()),
        }
    }
    /// Setzt die Eigenschaften in `mask`.
    unsafe fn set(&self, mask: u32, value: &T) -> Answer {
        let Some(range) = self.range() else {
            let mut state = self.state.lock();
            state.value = state.value.merge(mask, value);
            state.open &= !mask;
            return Ok(true);
        };
        write(range, mask, value)
    }
}
unsafe fn write<T: Kindred>(range: &TextRange, mask: u32, value: &T) -> Answer {
    range.link.writable()?;
    range.link.change(false, |control| {
        T::write(control, range.span_in(control), range.is_selection(), mask, value);
        control.modified = true;
        Some(Some(0..0))
    })?;
    Ok(true)
}
unsafe fn make<T: Kindred>(table: *const (), range: u64, state: State<T>) -> u64 {
    hold(range);
    Box::into_raw(Box::new(Shape { table, count: AtomicU32::new(1), range, state: Mutex::new(state) })) as u64
}
pub unsafe fn font_of(range: *mut TextRange) -> u64 {
    make(FONT.0.as_ptr().cast(), range as u64, State { value: EMPTY, open: 0 })
}
pub unsafe fn para_of(range: *mut TextRange) -> u64 {
    make(PARAGRAPH.0.as_ptr().cast(), range as u64, State { value: Para::default(), open: 0 })
}
/// Liest eine fremde Schrift oder einen fremden Absatz. Das geht nur mit unseren eigenen.
unsafe fn known<'a, T: Kindred>(object: u64, table: *const ()) -> Option<&'a Shape<T>> {
    (object != 0 && (object as *const nt::Word).read() == table as nt::Word).then(|| &*(object as *const Shape<T>))
}
/// Überträgt, was feststeht. Was noch an einem anderen Bereich hängt, ändert bei Windows nichts.
unsafe fn transfer<T: Kindred>(range: &TextRange, object: u64, table: *const ()) -> Answer {
    let shape = known::<T>(object, table).ok_or(INVALID)?;
    if shape.range != 0 {
        range.span()?;
        return Ok(true);
    }
    let state = shape.state()?;
    write(range, ALL & !state.open, &state.value)
}
pub unsafe fn font_to(range: &TextRange, font: u64) -> Answer {
    transfer::<Look>(range, font, FONT.0.as_ptr().cast())
}
pub unsafe fn para_to(range: &TextRange, para: u64) -> Answer {
    transfer::<Para>(range, para, PARAGRAPH.0.as_ptr().cast())
}

// Methoden, die bei beiden gleich sind
#[bridge::callback]
unsafe extern "system" fn query_shape<T: Kindred>(this: *mut Shape<T>, kind: *const Guid, result: *mut u64) -> u32 {
    if result.is_null() || kind.is_null() {
        return NULL_POINTER;
    }
    let fits = [UNKNOWN, DISPATCH, text_model(T::NUMBER)].contains(&*kind);
    result.write(if fits { this as u64 } else { 0 });
    if !fits {
        return NO_INTERFACE;
    }
    hold(this as u64);
    OK
}
unsafe extern "system" fn hold_shape<T: Kindred>(this: *mut Shape<T>) -> u32 {
    (*this).count.fetch_add(1, core::sync::atomic::Ordering::SeqCst) + 1
}
unsafe extern "system" fn release_shape<T: Kindred>(this: *mut Shape<T>) -> u32 {
    let left = drop_count(&(*this).count);
    if left == 0 {
        let shape = Box::from_raw(this);
        release(shape.range);
    }
    left
}
#[bridge::callback]
unsafe extern "system" fn get_copy<T: Kindred>(this: &Shape<T>, target: *mut u64) -> u32 {
    if target.is_null() {
        return INVALID;
    }
    target.write(0);
    answer(target, this.state().map(|state| make(this.table, 0, state)))
}
#[bridge::callback]
unsafe extern "system" fn set_copy<T: Kindred>(this: &Shape<T>, other: u64) -> u32 {
    let Some(other) = known::<T>(other, this.table) else { return INVALID };
    code(other.state().and_then(|state| this.set(ALL & !state.open, &state.value)))
}
unsafe extern "system" fn can_change<T: Kindred>(this: &Shape<T>, target: *mut i32) -> u32 {
    let able = match this.range() { Some(range) => range.link.with(|control| control.writable()), None => Ok(true) };
    put(target, -i32::from(able == Ok(true)));
    code(able)
}
#[bridge::callback]
unsafe extern "system" fn same<T: Kindred>(this: &Shape<T>, other: u64, target: *mut i32) -> u32 {
    let equal = match known::<T>(other, this.table) {
        Some(other) => this.state().and_then(|own| Ok({
            let other = other.state()?;
            own.open == other.open && own.value.differs(&other.value) & !own.open == 0
        })),
        None => Ok(false),
    };
    put(target, -i32::from(equal == Ok(true)));
    code(equal)
}
unsafe extern "system" fn reset<T: Kindred>(this: &Shape<T>, value: i32) -> u32 {
    match value {
        UNDEFINED => {
            // Unbestimmt kann nur sein, was zu keinem Text gehört.
            if this.range == 0 {
                this.state.lock().open = u32::MAX;
            }
            OK
        }
        DEFAULT => match this.range() {
            Some(range) => code(range.link.with(|control| T::normal(control)).and_then(|normal| this.set(ALL, &normal))),
            None => {
                *this.state.lock() = State { value: T::plain(), open: 0 };
                OK
            }
        },
        _ => INVALID,
    }
}
/// Formatvorlagen gibt es nicht.
unsafe extern "system" fn get_style<const STYLE: i32, T: Kindred>(this: &Shape<T>, target: *mut i32) -> u32 {
    answer(target, this.state().map(|_| STYLE))
}
unsafe extern "system" fn set_style<T: Kindred>(_this: &Shape<T>, _style: i32) -> u32 {
    NOT_IMPLEMENTED
}
unsafe fn get<T: Kindred, R>(this: &Shape<T>, target: *mut R, bit: u32, undefined: R, work: impl Fn(&T) -> R) -> u32 {
    answer(target, this.state().map(|state| if state.open & bit != 0 { undefined } else { work(&state.value) }))
}
/// Liest den alten Zustand, ändert ihn und setzt nur `mask`.
unsafe fn change<T: Kindred>(this: &Shape<T>, mask: u32, work: impl FnOnce(&mut T)) -> u32 {
    code(this.state().and_then(|mut state| {
        work(&mut state.value);
        this.set(mask, &state.value)
    }))
}
/// Wahrheitswert zum Setzen. `None`: Es bleibt, wie es ist.
fn truth(value: i32, now: Option<bool>) -> Result<Option<bool>, u32> {
    match value {
        TRUE => Ok(Some(true)),
        0 => Ok(Some(false)),
        // Gemischtes schaltet Windows aus.
        TOGGLE => Ok(Some(now == Some(false))),
        UNDEFINED => Ok(None),
        _ => Err(INVALID),
    }
}
/// Maß in Punkten als Twips. `None`: Es bleibt, wie es ist.
fn twips(points: f32, least: f32, most: f32) -> Result<Option<i32>, u32> {
    if points == UNDEFINED as f32 {
        return Ok(None);
    }
    if !(points >= least && points < most) {
        return Err(INVALID);
    }
    let twips = points * 20.0;
    Ok(Some((twips + if twips < 0.0 { -0.5 } else { 0.5 }) as i32))
}
fn points(twips: i32) -> f32 {
    twips as f32 / 20.0
}

// Schrift
unsafe fn effect(this: &Font, bit: u32, value: i32) -> u32 {
    let now = match this.state() { Ok(state) => (state.open & bit == 0).then_some(state.value.effects & bit != 0), Err(error) => return error };
    match truth(value, now) {
        Ok(None) => OK,
        Ok(Some(on)) => {
            let mask = if bit & RAISED != 0 && on { RAISED } else { bit };
            change(this, mask, |look| look.effects = look.effects & !mask | if on { bit } else { 0 })
        }
        Err(error) => error,
    }
}
macro_rules! effects {
    ($($get:ident $set:ident $bit:expr),* $(,)?) => { $(
        unsafe extern "system" fn $get(this: &Font, target: *mut i32) -> u32 {
            get(this, target, $bit, UNDEFINED, |look| -i32::from(look.effects & $bit != 0))
        }
        unsafe extern "system" fn $set(this: &Font, value: i32) -> u32 {
            effect(this, $bit, value)
        }
    )* };
}
effects!(get_caps set_caps ALL_CAPS, get_bold set_bold BOLD, get_emboss set_emboss EMBOSS, get_hidden set_hidden HIDDEN, get_engrave set_engrave ENGRAVE,
    get_italic set_italic ITALIC, get_outline set_outline OUTLINE, get_protected set_protected PROTECTED, get_shadow set_shadow SHADOW,
    get_small set_small SMALL_CAPS, get_strike set_strike STRIKE, get_sub set_sub SUBSCRIPT, get_super set_super SUPERSCRIPT);
/// Zahl mit eigenen Grenzen
macro_rules! numbers {
    ($($get:ident $set:ident $shape:ident $bit:expr, $range:pat, $read:expr, $write:expr;)*) => { $(
        unsafe extern "system" fn $get(this: &$shape, target: *mut i32) -> u32 {
            get(this, target, $bit, UNDEFINED, $read)
        }
        unsafe extern "system" fn $set(this: &$shape, value: i32) -> u32 {
            match value {
                UNDEFINED => OK,
                $range => change(this, $bit, |shape| $write(shape, value)),
                _ => INVALID,
            }
        }
    )* };
}
numbers! {
    get_animation set_animation Font ANIMATION, 0..=18, |look| look.animation.into(), |look: &mut Look, value| look.animation = value as u8;
    get_weight set_weight Font WEIGHT, 0..=1000, |look| look.weight.into(), |look: &mut Look, value| look.weight = value as u16;
    get_align set_align Paragraph P_ALIGN, 0..=5, |para| [0, 0, 2, 1, 3, 4, 5][usize::from(para.align.min(6))],
        |para: &mut Para, value: i32| para.align = [1, 3, 2, 4, 5, 6][value as usize];
    get_list_align set_list_align Paragraph P_LIST, 0..=2, |para| para.list.into(), |para: &mut Para, value| para.list = value as u8;
    get_list_level set_list_level Paragraph P_LEVEL, 0..=8, |para| para.level.into(), |para: &mut Para, value| para.level = value as u8;
    get_list_start set_list_start Paragraph P_NUMBER_START, 0..=0xffff, |para| para.first.into(), |para: &mut Para, value| para.first = value as u16;
}
unsafe extern "system" fn get_underline(this: &Font, target: *mut i32) -> u32 {
    get(this, target, UNDERLINE | UNDERLINE_TYPE, UNDEFINED, |look| look.underline().into())
}
unsafe extern "system" fn set_underline(this: &Font, value: i32) -> u32 {
    let now = match this.state() { Ok(state) => state.value.underline(), Err(error) => return error };
    let line = match value {
        UNDEFINED => return OK,
        TRUE => 1,
        TOGGLE => u8::from(now == 0),
        0..=18 => value as u8,
        _ => return INVALID,
    };
    change(this, UNDERLINE | UNDERLINE_TYPE, |look| (look.effects, look.line) = (look.effects & !UNDERLINE | if line > 0 { UNDERLINE } else { 0 }, line))
}
unsafe extern "system" fn get_language(this: &Font, target: *mut i32) -> u32 {
    get(this, target, LANGUAGE, UNDEFINED, |look| language(look.language).into())
}
unsafe extern "system" fn set_language(this: &Font, value: i32) -> u32 {
    match value {
        0 => OK,
        1..=0xffff => change(this, LANGUAGE, |look| look.language = value as u16),
        _ => INVALID,
    }
}
unsafe fn set_color(this: &Font, auto: u32, value: i32, work: impl FnOnce(&mut Look, u32)) -> u32 {
    match value {
        UNDEFINED => OK,
        AUTO => change(this, auto, |look| look.effects |= auto),
        0..=0xff_ffff => change(this, auto, |look| {
            look.effects &= !auto;
            work(look, value as u32);
        }),
        _ => INVALID,
    }
}
unsafe extern "system" fn get_back(this: &Font, target: *mut i32) -> u32 {
    get(this, target, AUTO_BACK, UNDEFINED, |look| if look.effects & AUTO_BACK != 0 { AUTO } else { look.back as i32 })
}
unsafe extern "system" fn set_back(this: &Font, value: i32) -> u32 {
    set_color(this, AUTO_BACK, value, |look, color| look.back = color)
}
unsafe extern "system" fn get_ink(this: &Font, target: *mut i32) -> u32 {
    get(this, target, AUTO_COLOR, UNDEFINED, |look| if look.effects & AUTO_COLOR != 0 { AUTO } else { look.color as i32 })
}
unsafe extern "system" fn set_ink(this: &Font, value: i32) -> u32 {
    set_color(this, AUTO_COLOR, value, |look, color| look.color = color)
}
unsafe extern "system" fn get_name(this: &Font, target: *mut *mut u16) -> u32 {
    if target.is_null() {
        return INVALID;
    }
    match this.state() {
        Ok(state) => give_text(state.value.face(), target),
        Err(error) => error,
    }
}
unsafe extern "system" fn set_name(this: &Font, name: *const u16) -> u32 {
    let name = take_text(name);
    if name.is_empty() || name.len() > 31 {
        return INVALID;
    }
    change(this, FACE | CHARSET, |look| {
        look.name = [0; 32];
        look.name[..name.len()].copy_from_slice(&name);
        (look.charset, look.pitch) = (1, 0);
    })
}
/// Maße in Punkten
macro_rules! sizes {
    ($($get:ident $set:ident $shape:ident $bit:expr, $least:expr, $most:expr, $read:expr, $write:expr;)*) => { $(
        unsafe extern "system" fn $get(this: &$shape, target: *mut f32) -> u32 {
            get(this, target, $bit, UNDEFINED as f32, |shape| points($read(shape)))
        }
        unsafe extern "system" fn $set(this: &$shape, value: f32) -> u32 {
            match twips(value, $least, $most) {
                Ok(None) => OK,
                Ok(Some(value)) => change(this, $bit, |shape| $write(shape, value)),
                Err(error) => error,
            }
        }
    )* };
}
sizes! {
    get_kerning set_kerning Font KERNING, 0.0, MOST_POINTS, |look: &Look| look.kerning.into(), |look: &mut Look, value| look.kerning = value as u16;
    get_position set_position Font OFFSET, 0.0, MOST_POINTS, |look: &Look| look.offset, |look: &mut Look, value| look.offset = value;
    get_size set_size Font SIZE, -MOST_POINTS, MOST_POINTS, |look: &Look| look.height, |look: &mut Look, value| look.height = value;
    get_spacing set_spacing Font SPACING, -MOST_POINTS, MOST_POINTS, |look: &Look| look.spacing.into(), |look: &mut Look, value| look.spacing = value as i16;
    get_list_tab set_list_tab Paragraph P_NUMBER_TAB, 0.0, MOST_POINTS, |para: &Para| para.tab.into(), |para: &mut Para, value| para.tab = value as u16;
    get_right set_right Paragraph P_RIGHT, -MOST_FAR, MOST_FAR, |para: &Para| para.right, |para: &mut Para, value| para.right = value;
    get_after set_after Paragraph P_AFTER, 0.0, MOST_FAR, |para: &Para| para.after, |para: &mut Para, value| para.after = value;
    get_before set_before Paragraph P_BEFORE, 0.0, MOST_FAR, |para: &Para| para.before, |para: &mut Para, value| para.before = value;
}
static FONT: Table<66> = Table([query_shape::<Look> as *const (), hold_shape::<Look> as *const (), release_shape::<Look> as *const (), no_types as *const (), refuse::<4> as *const (),
    refuse::<6> as *const (), refuse::<9> as *const (), get_copy::<Look> as *const (), set_copy::<Look> as *const (), can_change::<Look> as *const (), same::<Look> as *const (),
    reset::<Look> as *const (), get_style::<0, Look> as *const (), set_style::<Look> as *const (), get_caps as *const (), set_caps as *const (), get_animation as *const (),
    set_animation as *const (), get_back as *const (), set_back as *const (), get_bold as *const (), set_bold as *const (), get_emboss as *const (), set_emboss as *const (),
    get_ink as *const (), set_ink as *const (), get_hidden as *const (), set_hidden as *const (), get_engrave as *const (), set_engrave as *const (), get_italic as *const (),
    set_italic as *const (), get_kerning as *const (), set_kerning as *const (), get_language as *const (), set_language as *const (), get_name as *const (),
    set_name as *const (), get_outline as *const (), set_outline as *const (), get_position as *const (), set_position as *const (), get_protected as *const (),
    set_protected as *const (), get_shadow as *const (), set_shadow as *const (), get_size as *const (), set_size as *const (), get_small as *const (), set_small as *const (),
    get_spacing as *const (), set_spacing as *const (), get_strike as *const (), set_strike as *const (), get_sub as *const (), set_sub as *const (), get_super as *const (),
    set_super as *const (), get_underline as *const (), set_underline as *const (), get_weight as *const (), set_weight as *const (), refuse::<2> as *const (), refuse::<2> as *const (),
    refuse::<2> as *const (), refuse::<2> as *const ()]);

// Absatz
/// Schalter in `Para::flags`. `invert`: Das Bit steht für das Gegenteil.
unsafe fn flag(this: &Paragraph, bit: u16, invert: bool, value: i32) -> u32 {
    let mask = u32::from(bit) << 16;
    let now = match this.state() { Ok(state) => (state.open & mask == 0).then_some((state.value.flags & bit != 0) != invert), Err(error) => return error };
    match truth(value, now) {
        Ok(None) => OK,
        Ok(Some(on)) => change(this, mask, |para| para.flags = para.flags & !bit | if on != invert { bit } else { 0 }),
        Err(error) => error,
    }
}
macro_rules! flags {
    ($($get:ident $set:ident $bit:literal $invert:literal),* $(,)?) => { $(
        unsafe extern "system" fn $get(this: &Paragraph, target: *mut i32) -> u32 {
            get(this, target, $bit << 16, UNDEFINED, |para| -i32::from((para.flags & $bit != 0) != $invert))
        }
        unsafe extern "system" fn $set(this: &Paragraph, value: i32) -> u32 {
            flag(this, $bit, $invert, value)
        }
    )* };
}
flags!(get_hyphens set_hyphens 0x40 true, get_together set_together 2 false, get_next set_next 4 false, get_no_number set_no_number 0x10 false,
    get_page set_page 8 false, get_widow set_widow 0x800 false);
unsafe extern "system" fn get_first(this: &Paragraph, target: *mut f32) -> u32 {
    get(this, target, P_OFFSET, UNDEFINED as f32, |para| -points(para.offset))
}
unsafe extern "system" fn get_left(this: &Paragraph, target: *mut f32) -> u32 {
    get(this, target, P_START | P_OFFSET, UNDEFINED as f32, |para| points(para.start + para.offset))
}
unsafe extern "system" fn set_indents(this: &Paragraph, first: f32, left: f32, right: f32) -> u32 {
    let sizes = (twips(first, -MOST_FAR, MOST_FAR), twips(left, -MOST_FAR, MOST_FAR), twips(right, -MOST_FAR, MOST_FAR));
    let (Ok(first), Ok(left), Ok(right)) = sizes else { return INVALID };
    let mask = if first.is_some() || left.is_some() { P_START | P_OFFSET } else { 0 } | if right.is_some() { P_RIGHT } else { 0 };
    change(this, mask, |para| {
        // Gespeichert ist die erste Zeile vom Rand und der Abstand der weiteren dazu.
        let (own, all) = (first.unwrap_or(-para.offset), left.unwrap_or(para.start + para.offset));
        // Weiter links als der Rand beginnt keine Zeile.
        let own = own.max(-all.max(0));
        (para.offset, para.start, para.right) = (-own, all + own, right.unwrap_or(para.right));
    })
}
unsafe extern "system" fn get_rule(this: &Paragraph, target: *mut i32) -> u32 {
    get(this, target, P_LINE, UNDEFINED, |para| para.rule.into())
}
/// In Punkten, bei Regel 5 in Zeilen
unsafe extern "system" fn get_line(this: &Paragraph, target: *mut f32) -> u32 {
    get(this, target, P_LINE, UNDEFINED as f32, |para| if para.rule < 3 { 0.0 } else { points(para.line) })
}
unsafe extern "system" fn set_line(this: &Paragraph, rule: i32, line: f32) -> u32 {
    match (rule, twips(line, 0.0, MOST_FAR)) {
        (0..=5, Ok(Some(line))) => change(this, P_LINE, |para| (para.rule, para.line) = (rule as u8, if rule < 3 { 0 } else { line })),
        _ => INVALID,
    }
}
/// Unten die Art, darüber, wie die Zahl geschrieben wird
unsafe extern "system" fn get_list_type(this: &Paragraph, target: *mut i32) -> u32 {
    get(this, target, P_NUMBER | P_NUMBER_STYLE, UNDEFINED, |para| i32::from(para.number) | i32::from(para.style >> 8 & 0xff) << 16)
}
unsafe extern "system" fn set_list_type(this: &Paragraph, value: i32) -> u32 {
    match value {
        UNDEFINED => OK,
        0..=0xff_ffff => change(this, P_NUMBER | P_NUMBER_STYLE, |para| (para.number, para.style) = (value as u16, (value >> 16 << 8) as u16)),
        _ => INVALID,
    }
}
unsafe extern "system" fn get_tab_count(this: &Paragraph, target: *mut i32) -> u32 {
    get(this, target, P_TABS, UNDEFINED, |para| para.tabs.len() as i32)
}
unsafe extern "system" fn add_tab(this: &Paragraph, place: f32, align: i32, leader: i32) -> u32 {
    let (Ok(Some(place)), 0..=4, 0..=5) = (twips(place, 0.0, MOST_FAR), align, leader) else { return INVALID };
    let mut tabs = match this.state() { Ok(state) => state.value.tabs, Err(error) => return error };
    tabs.retain(|tab| tab & 0xff_ffff != place);
    if tabs.len() >= 32 {
        return INVALID;
    }
    tabs.push(place | align << 24 | leader << 28);
    tabs.sort_by_key(|tab| tab & 0xff_ffff);
    change(this, P_TABS, |para| para.tabs = tabs)
}
unsafe extern "system" fn clear_tabs(this: &Paragraph) -> u32 {
    change(this, P_TABS, |para| para.tabs = Vec::new())
}
unsafe extern "system" fn delete_tab(this: &Paragraph, place: f32) -> u32 {
    let Ok(Some(place)) = twips(place, 0.0, MOST_FAR) else { return INVALID };
    match this.state() {
        Ok(state) if state.value.tabs.iter().any(|tab| tab & 0xff_ffff == place) => change(this, P_TABS, |para| para.tabs.retain(|tab| tab & 0xff_ffff != place)),
        Ok(_) => NO,
        Err(error) => error,
    }
}
unsafe extern "system" fn get_tab(this: &Paragraph, number: i32, place: *mut f32, align: *mut i32, leader: *mut i32) -> u32 {
    if place.is_null() || align.is_null() || leader.is_null() {
        return INVALID;
    }
    (*place, *align, *leader) = (0.0, 0, 0);
    let tabs = match this.state() { Ok(state) => state.value.tabs, Err(error) => return error };
    // -2 fragt nach dem ersten hinter der übergebenen Stelle, -1 nach dem davor.
    let tab = match number { -2 => tabs.first(), -1 => return NO, _ => usize::try_from(number).ok().and_then(|number| tabs.get(number)) };
    let Some(&tab) = tab else { return INVALID };
    (*place, *align, *leader) = (points(tab & 0xff_ffff), tab >> 24 & 15, tab >> 28 & 15);
    OK
}
static PARAGRAPH: Table<55> = Table([query_shape::<Para> as *const (), hold_shape::<Para> as *const (), release_shape::<Para> as *const (), no_types as *const (),
    refuse::<4> as *const (), refuse::<6> as *const (), refuse::<9> as *const (), get_copy::<Para> as *const (), set_copy::<Para> as *const (), can_change::<Para> as *const (),
    same::<Para> as *const (), reset::<Para> as *const (), get_style::<-1, Para> as *const (), set_style::<Para> as *const (), get_align as *const (), set_align as *const (),
    get_hyphens as *const (), set_hyphens as *const (), get_first as *const (), get_together as *const (), set_together as *const (), get_next as *const (),
    set_next as *const (), get_left as *const (), get_line as *const (), get_rule as *const (), get_list_align as *const (), set_list_align as *const (),
    get_list_level as *const (), set_list_level as *const (), get_list_start as *const (), set_list_start as *const (), get_list_tab as *const (), set_list_tab as *const (),
    get_list_type as *const (), set_list_type as *const (), get_no_number as *const (), set_no_number as *const (), get_page as *const (), set_page as *const (),
    get_right as *const (), set_right as *const (), set_indents as *const (), set_line as *const (), get_after as *const (), set_after as *const (), get_before as *const (),
    set_before as *const (), get_widow as *const (), set_widow as *const (), get_tab_count as *const (), add_tab as *const (), clear_tabs as *const (), delete_tab as *const (),
    get_tab as *const ()]);
