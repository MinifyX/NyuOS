// SPDX-License-Identifier: GPL-2.0-or-later
//! `IDWriteTextFormat`: womit ein Absatz anfängt. Dazu `IDWriteTypography` und `IDWriteNumberSubstitution`
use crate::fonts::Collection;
use alloc::vec::Vec;
use base::text::slice;
use client::Mutex;
use com::{guid, kind, object::{Held, Kind, Ref, This}, Guid, INVALID, OK};
use core::ptr::null_mut;

pub const FORMAT: Guid = guid(0x9c90_6818, 0x31d7, 0x4fd3, [0xa1, 0x51, 0x7c, 0x5e, 0x22, 0x5d, 0xb5, 0x5a]);
const FORMAT_1: Guid = guid(0x5f17_4b49, 0x0d8b, 0x4cfb, [0x8b, 0xca, 0xf1, 0xcc, 0xe9, 0xd0, 0x6c, 0x67]);
const FORMAT_2: Guid = guid(0xf67e_0edd, 0x9e3d, 0x4ecc, [0x8c, 0x32, 0x41, 0x83, 0x25, 0x3d, 0xfe, 0x70]);
const TYPOGRAPHY: Guid = guid(0x55f1_112b, 0x1dc2, 0x4b3c, [0x95, 0x41, 0xf4, 0x68, 0x94, 0xed, 0x85, 0xb6]);
const SUBSTITUTION: Guid = guid(0x1488_5cc9, 0xbab0, 0x4f90, [0xb6, 0xed, 0x5c, 0x36, 0x6a, 0x2c, 0xd0, 0x3d]);

/// DWRITE_TEXT_ALIGNMENT
pub const RIGHT: u32 = 1;
pub const CENTER: u32 = 2;
pub const JUSTIFIED: u32 = 3;
/// DWRITE_WORD_WRAPPING
pub const NO_WRAP: u32 = 1;
pub const WHOLE_WORD: u32 = 3;
pub const CHARACTER: u32 = 4;
/// DWRITE_LINE_SPACING
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Spacing {
    pub method: u32,
    pub height: f32,
    pub base: f32,
    pub before: f32,
    pub usage: u32,
}
/// DWRITE_TRIMMING
#[repr(C)]
#[derive(Clone, Copy, PartialEq)]
pub struct Trimming {
    pub how: u32,
    pub delimiter: u32,
    pub count: u32,
}
#[derive(Clone)]
pub struct Values {
    pub fonts: Ref<Collection>,
    pub family: Vec<u16>,
    pub language: Vec<u16>,
    pub weight: u32,
    pub style: u32,
    pub stretch: u32,
    pub size: f32,
    pub align: u32,
    pub paragraph: u32,
    pub wrap: u32,
    pub reading: u32,
    pub flow: u32,
    pub tab: f32,
    pub trimming: Trimming,
    pub sign: Option<Held>,
    pub spacing: Spacing,
    pub upright: u32,
    pub wraps_last: bool,
    pub optical: u32,
    pub fallback: Option<Held>,
}
pub struct Format(Mutex<Values>);
/// Format und Absatz haben dieselben Methoden dafür.
pub trait Holder: Kind {
    fn values(&self) -> &Mutex<Values>;
    /// Der Absatz muss danach neu gesetzt werden.
    fn changed(&self) {}
}
impl Holder for Format {
    fn values(&self) -> &Mutex<Values> {
        &self.0
    }
}
/// Die 25 Methoden von `IDWriteTextFormat`
#[macro_export]
macro_rules! format_table {
    ($name:ty, [$($guid:expr),*], $count:literal, [$($method:expr),* $(,)?] $(, $more:path)?) => {
        com::kind!($name, [$($guid),*], $count, [$crate::format::set_align::<$name>, $crate::format::set_paragraph::<$name>, $crate::format::set_wrap::<$name>, $crate::format::set_reading::<$name>,
            $crate::format::set_flow::<$name>, $crate::format::set_tab::<$name>, $crate::format::set_trimming::<$name>, $crate::format::set_spacing::<$name>, $crate::format::align::<$name>,
            $crate::format::paragraph::<$name>, $crate::format::wrap::<$name>, $crate::format::reading::<$name>, $crate::format::flow::<$name>, $crate::format::tab::<$name>, $crate::format::trimming::<$name>,
            $crate::format::spacing::<$name>, $crate::format::fonts::<$name>, $crate::format::family_length::<$name>, $crate::format::family::<$name>, $crate::format::weight::<$name>,
            $crate::format::style::<$name>, $crate::format::stretch::<$name>, $crate::format::size::<$name>, $crate::format::language_length::<$name>, $crate::format::language::<$name>, $($method),*] $(, $more)?);
    };
}
format_table!(Format, [FORMAT, FORMAT_1, FORMAT_2], 38, [set_upright::<Format>, upright::<Format>, set_wraps_last::<Format>, wraps_last::<Format>, set_optical::<Format>, optical::<Format>, set_fallback::<Format>,
    fallback::<Format>, set_spacing_2::<Format>, spacing_2::<Format>]);

impl Format {
    pub unsafe fn create(system: impl FnOnce() -> Ref<Collection>, family: *const u16, fonts: *mut (), weight: u32, style: u32, stretch: u32, size: f32, language: *const u16) -> Result<Ref<Format>, u32> {
        if family.is_null() || language.is_null() || !is_look(weight, style, stretch) || !is_size(size) {
            return Err(INVALID);
        }
        let fonts = if fonts.is_null() { system() } else { Ref::known(fonts).ok_or(INVALID)? };
        Ok(Ref::new(Format(Mutex::new(Values { fonts, family: slice(family).to_vec(), language: lower(slice(language)), weight, style, stretch, size, align: 0, paragraph: 0, wrap: 0, reading: 0, flow: 0, tab: size * 4.0,
            trimming: Trimming { how: 0, delimiter: 0, count: 0 }, sign: None, spacing: Spacing { method: 0, height: 0.0, base: 0.0, before: 0.0, usage: 0 }, upright: 0, wraps_last: true, optical: 0,
            fallback: None }))))
    }
    /// Die Werte aus einem Format. Auch ein Absatz ist eins.
    pub unsafe fn read(format: *mut ()) -> Option<Values> {
        if let Some(format) = Ref::<Format>::known(format) {
            return Some(format.0.lock().clone());
        }
        Ref::<crate::layout::Layout>::known(format).map(|layout| layout.values().lock().clone())
    }
}
pub fn is_look(weight: u32, style: u32, stretch: u32) -> bool {
    (1..=999).contains(&weight) && style <= 2 && (1..=9).contains(&stretch)
}
pub fn is_size(size: f32) -> bool {
    size > 0.0 && size.is_finite()
}
pub fn lower(text: &[u16]) -> Vec<u16> {
    text.iter().map(|&c| if (65..=90).contains(&c) { c + 32 } else { c }).collect()
}
/// Kopiert einen Text samt Null am Ende.
pub unsafe fn copy(text: &[u16], target: *mut u16, room: u32) -> u32 {
    if target.is_null() {
        return INVALID;
    }
    if text.len() >= room as usize {
        // Was hineinpasst, steht trotzdem da.
        if room > 0 {
            target.copy_from_nonoverlapping(text.as_ptr(), room as usize - 1);
            target.add(room as usize - 1).write(0);
        }
        return crate::face::TOO_SMALL;
    }
    target.copy_from_nonoverlapping(text.as_ptr(), text.len());
    target.add(text.len()).write(0);
    OK
}
unsafe fn change<T: Holder>(this: This<T>, is_fine: bool, set: impl FnOnce(&mut Values)) -> u32 {
    if !is_fine {
        return INVALID;
    }
    let own = &(*this).inner;
    set(&mut own.values().lock());
    own.changed();
    OK
}
unsafe fn read<T: Holder, R>(this: This<T>, get: impl FnOnce(&Values) -> R) -> R {
    let own = &(*this).inner;
    let values = own.values().lock();
    get(&values)
}
macro_rules! numbers {
    ($($set:ident $get:ident $field:ident $most:literal)*) => { $(
        pub unsafe extern "system" fn $set<T: Holder>(this: This<T>, value: u32) -> u32 {
            change(this, value <= $most, |own| own.$field = value)
        }
        pub unsafe extern "system" fn $get<T: Holder>(this: This<T>) -> u32 {
            read(this, |own| own.$field)
        }
    )* };
}
numbers! { set_align align align 3 set_paragraph paragraph paragraph 2 set_wrap wrap wrap 4 set_reading reading reading 3 set_flow flow flow 3 set_upright upright upright 1 set_optical optical optical 1 }
macro_rules! readers {
    ($($get:ident $kind:ty)*) => { $(
        pub unsafe extern "system" fn $get<T: Holder>(this: This<T>) -> $kind {
            read(this, |own| own.$get)
        }
    )* };
}
readers! { tab f32 weight u32 style u32 stretch u32 size f32 }
pub unsafe extern "system" fn set_tab<T: Holder>(this: This<T>, value: f32) -> u32 {
    change(this, value > 0.0, |own| own.tab = value)
}
pub unsafe extern "system" fn set_trimming<T: Holder>(this: This<T>, value: *const Trimming, sign: *mut ()) -> u32 {
    if value.is_null() || (*value).how > 2 {
        return INVALID;
    }
    let sign = (!sign.is_null()).then(|| Held::new(sign));
    let mut old = None;
    let status = change(this, true, |own| {
        own.trimming = *value;
        old = core::mem::replace(&mut own.sign, sign);
    });
    // Fremdes erst loslassen, wenn die Sperre weg ist.
    drop(old);
    status
}
pub unsafe extern "system" fn trimming<T: Holder>(this: This<T>, value: *mut Trimming, sign: *mut *mut ()) -> u32 {
    let (how, own) = read(this, |own| (own.trimming, own.sign.clone()));
    value.write(how);
    give(own, sign)
}
pub unsafe fn give(object: Option<Held>, target: *mut *mut ()) -> u32 {
    target.write(object.map_or(null_mut(), |object| {
        let raw = object.raw();
        core::mem::forget(object);
        raw
    }));
    OK
}
pub unsafe extern "system" fn set_spacing<T: Holder>(this: This<T>, method: u32, height: f32, base: f32) -> u32 {
    change(this, method <= 2 && height >= 0.0 && base.is_finite(), |own| own.spacing = Spacing { method, height, base, ..own.spacing })
}
pub unsafe extern "system" fn spacing<T: Holder>(this: This<T>, method: *mut u32, height: *mut f32, base: *mut f32) -> u32 {
    let own = read(this, |own| own.spacing);
    method.write(own.method);
    height.write(own.height);
    base.write(own.base);
    OK
}
pub unsafe extern "system" fn set_spacing_2<T: Holder>(this: This<T>, value: *const Spacing) -> u32 {
    let is_fine = !value.is_null() && (*value).method <= 2 && (*value).height >= 0.0 && (0.0..=1.0).contains(&(*value).before) && (*value).usage <= 2;
    change(this, is_fine, |own| own.spacing = *value)
}
pub unsafe extern "system" fn spacing_2<T: Holder>(this: This<T>, value: *mut Spacing) -> u32 {
    value.write(read(this, |own| own.spacing));
    OK
}
pub unsafe extern "system" fn fonts<T: Holder>(this: This<T>, result: *mut *mut ()) -> u32 {
    read(this, |own| own.fonts.clone()).give(result)
}
pub unsafe extern "system" fn family_length<T: Holder>(this: This<T>) -> u32 {
    read(this, |own| own.family.len() as u32)
}
pub unsafe extern "system" fn family<T: Holder>(this: This<T>, target: *mut u16, room: u32) -> u32 {
    read(this, |own| copy(&own.family, target, room))
}
pub unsafe extern "system" fn language_length<T: Holder>(this: This<T>) -> u32 {
    read(this, |own| own.language.len() as u32)
}
pub unsafe extern "system" fn language<T: Holder>(this: This<T>, target: *mut u16, room: u32) -> u32 {
    read(this, |own| copy(&own.language, target, room))
}
pub unsafe extern "system" fn set_wraps_last<T: Holder>(this: This<T>, value: i32) -> u32 {
    change(this, true, |own| own.wraps_last = value != 0)
}
pub unsafe extern "system" fn wraps_last<T: Holder>(this: This<T>) -> i32 {
    read(this, |own| own.wraps_last.into())
}
pub unsafe extern "system" fn set_fallback<T: Holder>(this: This<T>, value: *mut ()) -> u32 {
    let new = (!value.is_null()).then(|| Held::new(value));
    let mut old = None;
    let status = change(this, true, |own| old = core::mem::replace(&mut own.fallback, new));
    drop(old);
    status
}
pub unsafe extern "system" fn fallback<T: Holder>(this: This<T>, result: *mut *mut ()) -> u32 {
    give(read(this, |own| own.fallback.clone()), result)
}

/// Eigenschaften der Schrift, die ein Programm für ein Stück Text verlangt: Name und Wert
pub struct Typography(pub Mutex<Vec<[u32; 2]>>);
impl Default for Typography {
    fn default() -> Self {
        Typography(Mutex::new(Vec::new()))
    }
}
kind!(Typography, [TYPOGRAPHY], 6, [typography_add, typography_count, typography_get]);
/// DWRITE_FONT_FEATURE, als Wert übergeben
#[repr(C)]
#[derive(Clone, Copy)]
struct OneFeature {
    name: u32,
    value: u32,
}
unsafe extern "system" fn typography_add(this: This<Typography>, feature: OneFeature) -> u32 {
    (*this).inner.0.lock().push([feature.name, feature.value]);
    OK
}
unsafe extern "system" fn typography_count(this: This<Typography>) -> u32 {
    (*this).inner.0.lock().len() as u32
}
unsafe extern "system" fn typography_get(this: This<Typography>, index: u32, result: *mut [u32; 2]) -> u32 {
    match (*this).inner.0.lock().get(index as usize) {
        Some(one) => {
            result.write(*one);
            OK
        }
        None => INVALID,
    }
}
/// Ziffern anderer Schriften statt der gewohnten. Getauscht wird bei uns noch nichts, das Programm bekommt das Objekt aber zurück, wo es gilt.
/// Merkt sich, ob es etwas zu ersetzen gibt.
pub struct Substitution(pub bool);
kind!(Substitution, [SUBSTITUTION], 3, []);
pub unsafe fn substitution(method: u32, language: *const u16, result: *mut *mut ()) -> u32 {
    if result.is_null() {
        return INVALID;
    }
    result.write(null_mut());
    // Nur ohne Ersatz und mit den gewohnten Ziffern ist die Sprache egal.
    if method > 4 || language.is_null() && !matches!(method, 1 | 2) {
        return INVALID;
    }
    // Nur in diesen Sprachen ersetzt Windows von sich aus. Verlangt das Programm es, dann überall außer im Englischen.
    const OWN_DIGITS: [&str; 4] = ["ps", "bn", "my", "ks"];
    const FROM_CULTURE: u32 = 0;
    let name: &[u16] = if language.is_null() { &[] } else { slice(language) };
    let is = |known: &str| name.len() >= 2 && known.encode_utf16().eq(name[..2].iter().map(|&c| c | 0x20));
    let replaces = match method { FROM_CULTURE => OWN_DIGITS.iter().any(|known| is(known)), 1 | 2 => false, _ => !is("en") };
    Ref::new(Substitution(replaces)).give(result)
}
