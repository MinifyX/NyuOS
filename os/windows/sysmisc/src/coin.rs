// SPDX-License-Identifier: GPL-2.0-or-later
//! `propsys`: turns a VARIANT or PROPVARIANT of any simple kind into the kind a program asks for. What does not fit is an error and leaves 0.
use crate::{devices::{parse, show}, theme::GetProcAddress};
use alloc::{format, string::String, vec::Vec};
use base::text::slice;
use nt::Word;

#[bridge::import]
#[link(name = "ntdll", kind = "raw-dylib")]
extern "system" {
    fn RtlTimeToTimeFields(time: *const nt::Full, fields: *mut [u16; 8]);
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn LoadLibraryW(name: *const u16) -> u64;
}
const INVALID: u32 = 0x8007_0057;
/// TYPE_E_TYPEMISMATCH
const MISMATCH: u32 = 0x8002_8ca0;
/// DISP_E_TYPEMISMATCH
const NO_BOOLEAN: u32 = 0x8002_0005;
/// ERROR_ARITHMETIC_OVERFLOW and, for numbers with a fraction, DISP_E_OVERFLOW
const TOO_LARGE: u32 = 0x8007_0216;
const TOO_LARGE_FRACTION: u32 = 0x8002_000a;
const NO_MEMORY: u32 = 0x8007_000e;

const NUMBER: u16 = 5;
const BSTR: u16 = 8;
const TRUTH: u16 = 11;
const NARROW: u16 = 30;
const WIDE: u16 = 31;
const TIME: u16 = 64;
const ID: u16 = 72;

enum Content {
    Nothing,
    Whole(i128),
    Fraction(f64),
    /// -1 as a small number, but the largest of its kind without a sign
    Truth(i16),
    Text(Vec<u16>),
    Id([u8; 16]),
    Time(u64),
    Other,
}
unsafe fn content(value: *const u16) -> Content {
    let place = value.cast::<u8>().add(8);
    macro_rules! whole {
        ($kind:ty) => { Content::Whole(place.cast::<$kind>().read_unaligned().into()) };
    }
    let pointer = place.cast::<Word>().read_unaligned() as usize;
    match value.read_unaligned() {
        0 | 1 => Content::Nothing,
        2 => whole!(i16),
        3 | 22 => whole!(i32),
        4 => Content::Fraction(place.cast::<f32>().read_unaligned().into()),
        NUMBER => Content::Fraction(place.cast::<f64>().read_unaligned()),
        TRUTH => Content::Truth(place.cast::<i16>().read_unaligned()),
        16 => whole!(i8),
        17 => whole!(u8),
        18 => whole!(u16),
        19 | 23 => whole!(u32),
        20 => whole!(i64),
        21 => whole!(u64),
        BSTR | WIDE if pointer == 0 => Content::Text(Vec::new()),
        BSTR | WIDE => Content::Text(slice(pointer as *const u16).to_vec()),
        NARROW if pointer != 0 => Content::Text(base::text::utf16(base::text::from_ansi(slice(pointer as *const u8))).collect()),
        ID if pointer != 0 => Content::Id((pointer as *const [u8; 16]).read_unaligned()),
        TIME => Content::Time(place.cast::<u64>().read_unaligned()),
        _ => Content::Other,
    }
}
/// A whole number with nothing around it, also as `0x…`
fn whole(text: &[u16]) -> Option<i128> {
    let text = String::from_utf16(text).ok()?;
    let (negative, digits) = text.strip_prefix('-').map_or((false, &text[..]), |rest| (true, rest));
    let (digits, base) = digits.strip_prefix("0x").or(digits.strip_prefix("0X")).map_or((digits, 10), |rest| (rest, 16));
    if digits.is_empty() || digits.len() > 24 || digits.starts_with('+') {
        return None;
    }
    i128::from_str_radix(digits, base).ok().map(|value| if negative { -value } else { value })
}
/// Halves go to the even neighbour.
fn rounded(value: f64) -> Option<i128> {
    if value.is_nan() || !(-1e19..2e19).contains(&value) {
        return None;
    }
    let below = value as i128 - i128::from(value < 0.0 && value as i128 as f64 != value);
    let rest = value - below as f64;
    Some(if rest > 0.5 || rest == 0.5 && below % 2 != 0 { below + 1 } else { below })
}
unsafe fn number(value: *const u16, least: i128, most: i128) -> Result<i128, u32> {
    let (found, error) = match content(value) {
        Content::Nothing => (0, 0),
        Content::Whole(value) => (value, TOO_LARGE),
        // Without a sign -1 is the largest one, and that always fits.
        Content::Truth(-1) => (if least < 0 { -1 } else { most }, 0),
        Content::Truth(value) => (value.into(), TOO_LARGE),
        Content::Fraction(value) => (rounded(value).ok_or(TOO_LARGE_FRACTION)?, TOO_LARGE_FRACTION),
        Content::Text(text) => (whole(&text).ok_or(MISMATCH)?, MISMATCH),
        _ => return Err(MISMATCH),
    };
    if (least..=most).contains(&found) { Ok(found) } else { Err(error) }
}
macro_rules! numbers {
    ($($name:ident $($other:ident)?: $kind:ty;)*) => { $($crate::coin::numbers!(one $name $kind); $($crate::coin::numbers!(one $other $kind);)?)* };
    (one $name:ident $kind:ty) => {
        #[bridge::export]
        pub unsafe extern "system" fn $name(value: *const u16, result: *mut $kind) -> u32 {
            if value.is_null() || result.is_null() {
                return INVALID;
            }
            let found = number(value, <$kind>::MIN.into(), <$kind>::MAX.into());
            result.write(found.map_or(0, |found| found as $kind));
            found.err().unwrap_or(0)
        }
    };
}
use numbers;
numbers! {
    PropVariantToInt16 VariantToInt16: i16;
    PropVariantToUInt16 VariantToUInt16: u16;
    PropVariantToInt32 VariantToInt32: i32;
    PropVariantToUInt32 VariantToUInt32: u32;
}
#[bridge::export]
pub unsafe extern "system" fn PropVariantToInt64(value: *const u16, result: *mut nt::FullSigned) -> u32 {
    if value.is_null() || result.is_null() {
        return INVALID;
    }
    let found = number(value, i64::MIN.into(), i64::MAX.into());
    result.write_unaligned(found.map_or(0, |found| found as i64));
    found.err().unwrap_or(0)
}
#[bridge::export]
pub unsafe extern "system" fn PropVariantToUInt64(value: *const u16, result: *mut nt::Full) -> u32 {
    if value.is_null() || result.is_null() {
        return INVALID;
    }
    let found = number(value, 0, u64::MAX.into());
    result.write_unaligned(found.map_or(0, |found| found as u64));
    found.err().unwrap_or(0)
}
unsafe fn truth(value: *const u16) -> Result<bool, u32> {
    Ok(match content(value) {
        Content::Nothing => false,
        Content::Truth(value) => value == -1,
        Content::Whole(value) => value != 0,
        Content::Fraction(value) => value != 0.0,
        Content::Text(text) => {
            let text = String::from_utf16_lossy(&text).to_ascii_lowercase();
            match text.as_str() {
                "true" | "#true#" => true,
                "false" | "#false#" => false,
                // Here blanks around the number do no harm.
                text => text.trim().parse::<f64>().ok().filter(|_| !text.contains(|c: char| c.is_ascii_alphabetic())).ok_or(NO_BOOLEAN)? != 0.0,
            }
        }
        _ => return Err(MISMATCH),
    })
}
#[bridge::export]
pub unsafe extern "system" fn PropVariantToBoolean(value: *const u16, result: *mut i32) -> u32 {
    if value.is_null() || result.is_null() {
        return INVALID;
    }
    let found = truth(value);
    result.write(found.unwrap_or(false).into());
    found.err().unwrap_or(0)
}
#[bridge::export]
pub unsafe extern "system" fn VariantToBoolean(value: *const u16, result: *mut i32) -> u32 {
    PropVariantToBoolean(value, result)
}
#[bridge::export]
pub unsafe extern "system" fn PropVariantToGUID(value: *const u16, result: *mut [u8; 16]) -> u32 {
    if value.is_null() || result.is_null() {
        return INVALID;
    }
    let found = match content(value) {
        Content::Nothing => Some([0; 16]),
        Content::Id(id) => Some(id),
        Content::Text(text) => String::from_utf16(&text).ok().and_then(|text| parse(text.strip_prefix('{')?.strip_suffix('}')?)),
        _ => None,
    };
    result.write_unaligned(found.unwrap_or_default());
    if found.is_some() { 0 } else { INVALID }
}
/// Six significant digits are not enough for a program to get its number back, so these are as many as it takes. Large ones have an exponent.
fn fraction(value: f64) -> String {
    let size = if value < 0.0 { -value } else { value };
    if size != 0.0 && !(1e-4..1e15).contains(&size) {
        let text = format!("{value:e}");
        let (digits, power) = text.split_once('e').unwrap_or((&text, "0"));
        let (sign, power) = power.strip_prefix('-').map_or(('+', power), |power| ('-', power));
        return format!("{digits}E{sign}{power:0>2}");
    }
    format!("{value}")
}
unsafe fn text(value: *const u16) -> Option<Vec<u16>> {
    let text = match content(value) {
        Content::Nothing => String::new(),
        Content::Text(text) => return Some(text),
        Content::Whole(value) => format!("{value}"),
        Content::Truth(value) => format!("{value}"),
        Content::Fraction(value) => fraction(value),
        Content::Id(id) => format!("{{{}}}", show(&id).to_ascii_uppercase()),
        Content::Time(time) => {
            let mut fields = [0u16; 8];
            i64::try_from(time).ok()?;
            RtlTimeToTimeFields(&time, &mut fields);
            let [year, month, day, hour, minute, second, thousandth, _] = fields;
            format!("{year:04}/{month:02}/{day:02}:{hour:02}:{minute:02}:{second:02}.{thousandth:03}")
        }
        Content::Other => return None,
    };
    Some(text.encode_utf16().collect())
}
#[bridge::export]
pub unsafe extern "system" fn PropVariantToBSTR(value: *const u16, result: *mut u64) -> u32 {
    if value.is_null() || result.is_null() {
        return INVALID;
    }
    result.write(0);
    let Some(text) = text(value) else { return MISMATCH };
    // Only whoever wants such a text has `oleaut32`, and that has to free it.
    let name: Vec<u16> = "oleaut32.dll\0".encode_utf16().collect();
    let make = GetProcAddress(LoadLibraryW(name.as_ptr()), c"SysAllocStringLen".as_ptr().cast());
    if make.is_null() {
        return NO_MEMORY;
    }
    result.write(bridge::call!(make; unsafe extern "system" fn(*const u16, u32) -> u64; text.as_ptr(), text.len() as u32));
    if result.read() == 0 { NO_MEMORY } else { 0 }
}
