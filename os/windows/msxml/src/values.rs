// SPDX-License-Identifier: GPL-2.0-or-later
//! Texte und VARIANTs von und zu Programmen
use alloc::{format, string::String, vec::Vec};
use com::{INVALID, NO, NO_MEMORY, NULL_POINTER, OK};
use core::ptr::{null, null_mut};

/// DISP_E_TYPEMISMATCH
const MISMATCH: u32 = 0x8002_0005;
const BYTES: u16 = 0x2011;
const BY_REFERENCE: u16 = 0x4000;

#[bridge::import]
#[link(name = "oleaut32", kind = "raw-dylib")]
extern "system" {
    fn SysAllocStringLen(text: *const u16, length: u32) -> *mut u16;
    fn SysStringLen(text: *const u16) -> u32;
    fn SafeArrayCreateVector(kind: u16, first: i32, count: u32) -> u64;
    fn SafeArrayGetDim(array: u64) -> u32;
    fn SafeArrayGetLBound(array: u64, dimension: u32, first: *mut i32) -> u32;
    fn SafeArrayGetUBound(array: u64, dimension: u32, last: *mut i32) -> u32;
    fn SafeArrayAccessData(array: u64, data: *mut *mut u8) -> u32;
    fn SafeArrayUnaccessData(array: u64) -> u32;
    fn VariantClear(value: *mut Variant) -> u32;
}

pub unsafe fn text(text: *const u16) -> String {
    if text.is_null() {
        return String::new();
    }
    String::from_utf16_lossy(core::slice::from_raw_parts(text, SysStringLen(text) as usize))
}
unsafe fn new_text(text: &str) -> Result<*mut u16, u32> {
    let units: Vec<u16> = text.encode_utf16().collect();
    let copy = SysAllocStringLen(units.as_ptr(), units.len() as u32);
    if copy.is_null() { Err(NO_MEMORY) } else { Ok(copy) }
}
pub unsafe fn give(text: &str, result: *mut *mut u16) -> Result<u32, u32> {
    if result.is_null() {
        return Err(INVALID);
    }
    result.write(null_mut());
    result.write(new_text(text)?);
    Ok(OK)
}
/// Was es nicht gibt, ist ein Nullzeiger und `S_FALSE`.
pub unsafe fn give_some(text: Option<&str>, result: *mut *mut u16) -> Result<u32, u32> {
    match text {
        Some(text) => give(text, result),
        None => tell(null_mut(), result).map(|_| NO),
    }
}
pub unsafe fn tell<T>(value: T, result: *mut T) -> Result<u32, u32> {
    if result.is_null() {
        return Err(INVALID);
    }
    result.write(value);
    Ok(OK)
}
pub unsafe fn tell_truth(value: bool, result: *mut i16) -> Result<u32, u32> {
    tell(-i16::from(value), result)
}

/// VARIANT
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Variant {
    pub kind: u16,
    gap: [u16; 3],
    pub value: [usize; 2],
}
impl Variant {
    pub const EMPTY: Variant = Variant { kind: 0, gap: [0; 3], value: [0; 2] };
    pub const NULL: Variant = Variant { kind: 1, ..Self::EMPTY };
    pub fn number(value: i32) -> Self {
        Variant { kind: 3, value: [value as u32 as usize, 0], ..Self::EMPTY }
    }
    pub fn truth(value: bool) -> Self {
        Variant { kind: 11, value: [if value { 0xffff } else { 0 }, 0], ..Self::EMPTY }
    }
    pub unsafe fn from_text(text: &str) -> Result<Self, u32> {
        Ok(Variant { kind: 8, value: [new_text(text)? as usize, 0], ..Self::EMPTY })
    }
    pub unsafe fn from_bytes(bytes: &[u8]) -> Result<Self, u32> {
        let array = SafeArrayCreateVector(17, 0, bytes.len() as u32);
        let mut data = null_mut();
        if array == 0 || SafeArrayAccessData(array, &mut data) != 0 {
            return Err(NO_MEMORY);
        }
        core::ptr::copy_nonoverlapping(bytes.as_ptr(), data, bytes.len());
        SafeArrayUnaccessData(array);
        Ok(Variant { kind: BYTES, value: [array as usize, 0], ..Self::EMPTY })
    }
    pub unsafe fn free(mut self) {
        VariantClear(&mut self);
    }
    /// Folgt einem Verweis auf einen anderen VARIANT oder auf einen einfachen Wert.
    pub unsafe fn direct(self) -> Self {
        let at = self.value[0];
        if self.kind & BY_REFERENCE == 0 || at == 0 {
            return self;
        }
        let kind = self.kind & !BY_REFERENCE;
        let value = match kind {
            12 => return (at as *const Variant).read(),
            2 | 11 | 18 => (at as *const u16).read().into(),
            3 | 4 | 10 | 19 | 22 | 23 => (at as *const u32).read() as usize,
            8 | 9 | 13 | BYTES => (at as *const usize).read(),
            16 | 17 => (at as *const u8).read().into(),
            _ => return self,
        };
        Variant { kind, value: [value, 0], ..Self::EMPTY }
    }
    /// Leer, Null, oder weggelassen (VT_ERROR)
    pub fn is_nothing(&self) -> bool {
        matches!(self.kind, 0 | 1 | 10)
    }
    fn wide(&self) -> u64 {
        // Bei 32 Bit liegt der Wert in zwei Hälften.
        if size_of::<usize>() == 8 { self.value[0] as u64 } else { self.value[0] as u64 | (self.value[1] as u64) << 32 }
    }
    /// Der Wert als Text, wie `VariantChangeType` ihn schreibt
    pub unsafe fn text(self) -> Result<String, u32> {
        let this = self.direct();
        let low = this.value[0];
        Ok(match this.kind {
            0 => String::new(),
            8 => text(low as *const u16),
            2 => format!("{}", low as i16),
            3 | 22 => format!("{}", low as i32),
            16 => format!("{}", low as i8),
            17 => format!("{}", low as u8),
            18 => format!("{}", low as u16),
            19 | 23 => format!("{}", low as u32),
            20 => format!("{}", this.wide() as i64),
            21 => format!("{}", this.wide()),
            11 => (if low as u16 != 0 { "-1" } else { "0" }).into(),
            4 => format!("{}", f32::from_bits(low as u32)),
            5 => format!("{}", f64::from_bits(this.wide())),
            _ => return Err(MISMATCH),
        })
    }
    pub unsafe fn integer(self) -> Option<i32> {
        let this = self.direct();
        match this.kind {
            2 => Some((this.value[0] as i16).into()),
            3 | 19 | 22 | 23 => Some(this.value[0] as i32),
            11 => Some((this.value[0] as i16).into()),
            16 | 17 | 18 | 8 => this.text().ok()?.trim().parse().ok(),
            _ => None,
        }
    }
    pub unsafe fn is_true(self) -> Option<bool> {
        match self.direct() {
            Variant { kind: 8, value, .. } => match &*text(value[0] as *const u16).to_ascii_lowercase() {
                "true" => Some(true),
                "false" => Some(false),
                _ => None,
            },
            this => this.integer().map(|value| value != 0),
        }
    }
    /// Ein COM-Objekt
    pub unsafe fn object(self) -> Option<usize> {
        let this = self.direct();
        (matches!(this.kind, 9 | 13) && this.value[0] != 0).then_some(this.value[0])
    }
    pub unsafe fn bytes(self) -> Option<Vec<u8>> {
        let this = self.direct();
        let array = this.value[0] as u64;
        if this.kind != BYTES || array == 0 || SafeArrayGetDim(array) != 1 {
            return None;
        }
        let (mut first, mut last, mut data) = (0, 0, null_mut());
        if SafeArrayGetLBound(array, 1, &mut first) | SafeArrayGetUBound(array, 1, &mut last) | SafeArrayAccessData(array, &mut data) != 0 {
            return None;
        }
        let length = (i64::from(last) - i64::from(first) + 1).max(0) as usize;
        let bytes = if length == 0 { Vec::new() } else { core::slice::from_raw_parts(data, length).to_vec() };
        SafeArrayUnaccessData(array);
        Some(bytes)
    }
}
/// Mit Null am Ende, für Funktionen auf `W`
pub fn zero(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
pub const NOWHERE: *const u16 = null();
pub fn need<T>(pointer: *mut T) -> Result<*mut T, u32> {
    if pointer.is_null() { Err(NULL_POINTER) } else { Ok(pointer) }
}
