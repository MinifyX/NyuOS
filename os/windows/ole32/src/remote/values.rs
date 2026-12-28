// SPDX-License-Identifier: GPL-2.0-or-later
//! Werte einpacken und auspacken. Eingepackt ist alles gleich, egal ob ein Programm mit 32 oder 64 Bit am anderen Ende sitzt.
//! Was hier ankommt, kann verstümmelt sein: Jede Länge wird geprüft, bevor jemand dafür Speicher bekommt.
use super::{object::Sack, station::Peer, *};
use alloc::sync::Arc;
use typen::{Type, DISPATCH, VT_DISPATCH, VT_UNKNOWN};

const WORD: usize = size_of::<usize>();
const VT_TEXT: u16 = 8;
const VT_VARIANT: u16 = 12;
const VT_DECIMAL: u16 = 14;
const VT_BYTES: u16 = 30;
const VT_WIDE: u16 = 31;
const VT_ARRAY: u16 = 0x2000;
const BAD_TYPE: u32 = 0x8002_0008; // DISP_E_BADVARTYPE
/// Bis hierher und nicht weiter: Kein echter Aufruf schachtelt so tief.
const DEEPEST: usize = 32;

/// Aufrufe nach `oleaut32`. Fest verbunden sind beide nicht, `oleaut32` braucht selbst `ole32`.
unsafe fn automation(name: &core::ffi::CStr) -> Result<u64, u32> {
    static LIBRARY: Mutex<u64> = Mutex::new(0);
    let library = {
        let mut library = LIBRARY.lock();
        if *library == 0 {
            *library = LoadLibraryW(zero("oleaut32.dll").as_ptr());
        }
        *library
    };
    let address = GetProcAddress(library, name.as_ptr().cast());
    if address == 0 { Err(com::FAILED) } else { Ok(address) }
}
macro_rules! ask {
    // Alle Werte haben hier schon die Breite des Programms, also muss niemand umrechnen.
    ($name:literal($($value:expr),*) $form:ty) => {
        core::mem::transmute::<usize, $form>(automation($name)? as usize)($($value),*)
    };
}

/// Was ankam, und von wem
pub struct In<'a>(pub &'a [u8], pub &'a Arc<Peer>);
impl<'a> In<'a> {
    pub fn bytes(&mut self, count: usize) -> Result<&'a [u8], u32> {
        let (bytes, rest) = self.0.split_at_checked(count).ok_or(BAD_MESSAGE)?;
        self.0 = rest;
        Ok(bytes)
    }
    pub fn array<const N: usize>(&mut self) -> Result<[u8; N], u32> {
        Ok(*self.bytes(N)?.first_chunk().unwrap())
    }
    pub fn long(&mut self) -> Result<u32, u32> {
        self.array().map(u32::from_le_bytes)
    }
    pub fn full(&mut self) -> Result<u64, u32> {
        self.array().map(u64::from_le_bytes)
    }
    pub fn flag(&mut self) -> Result<bool, u32> {
        self.array::<1>().map(|[flag]| flag != 0)
    }
}
#[derive(Default)]
pub struct Out(pub Vec<u8>);
impl Out {
    pub fn new(first: u8) -> Self {
        Out([first].into())
    }
    pub fn bytes(&mut self, bytes: &[u8]) -> &mut Self {
        self.0.extend_from_slice(bytes);
        self
    }
    pub fn long(&mut self, value: u32) -> &mut Self {
        self.bytes(&value.to_le_bytes())
    }
    pub fn full(&mut self, value: u64) -> &mut Self {
        self.bytes(&value.to_le_bytes())
    }
    pub fn flag(&mut self, value: bool) -> &mut Self {
        self.bytes(&[value.into()])
    }
}

/// Zeigt dieser Wert auf ein Objekt, und auf welche Schnittstelle davon?
pub fn object(kind: &Type) -> Option<Guid> {
    match kind {
        Type::Plain(VT_UNKNOWN) => Some(UNKNOWN),
        Type::Plain(VT_DISPATCH) => Some(DISPATCH),
        Type::Pointer(inner) => match **inner {
            Type::Interface(guid) => Some(guid),
            _ => None,
        },
        _ => None,
    }
}
/// So viel Platz braucht ein Wert im Speicher. Was hier fehlt, kann niemand weiterreichen.
pub fn size(kind: &Type) -> Result<usize, u32> {
    Ok(match kind {
        Type::Plain(16 | 17) => 1,
        Type::Plain(2 | 11 | 18) => 2,
        Type::Plain(3 | 4 | 10 | 19 | 22 | 23 | 25) | Type::Enum => 4,
        Type::Plain(5 | 6 | 7 | 20 | 21) => 8,
        Type::Plain(VT_DECIMAL) => 16,
        Type::Plain(VT_VARIANT) => 8 + 2 * WORD,
        Type::Plain(VT_TEXT | VT_BYTES | VT_WIDE) | Type::Array(_) => WORD,
        kind if object(kind).is_some() => WORD,
        _ => return Err(BAD_TYPE),
    })
}
/// Kommt er mit 64 Bit in einem Register für Kommazahlen an?
pub fn is_float(kind: &Type) -> bool {
    matches!(kind, Type::Plain(4 | 5 | 7))
}

/// Packt den Wert ein, der bei `place` steht.
pub unsafe fn pack(kind: &Type, place: *const u8, to: &mut Out, sack: &mut Sack) -> Result<(), u32> {
    pack_deep(kind, place, to, sack, 0)
}
unsafe fn pack_deep(kind: &Type, place: *const u8, to: &mut Out, sack: &mut Sack, depth: usize) -> Result<(), u32> {
    if depth > DEEPEST {
        return Err(BAD_TYPE);
    }
    let word = || place.cast::<usize>().read_unaligned();
    if let Some(interface) = object(kind) {
        return sack.pack(word(), &interface, to);
    }
    match kind {
        Type::Plain(VT_TEXT) => {
            let text = word() as *const u8;
            to.flag(!text.is_null());
            if !text.is_null() {
                // Die Länge steht vor dem Text, gezählt in Bytes.
                let length = text.sub(4).cast::<u32>().read_unaligned();
                to.long(length).bytes(core::slice::from_raw_parts(text, length as usize));
            }
        }
        Type::Plain(VT_WIDE | VT_BYTES) => {
            let text = word() as *const u8;
            to.flag(!text.is_null());
            if !text.is_null() {
                let wide = *kind == Type::Plain(VT_WIDE);
                let length = if wide { 2 * base::text::length(text.cast::<u16>()) } else { base::text::length(text) };
                to.long(length as u32).bytes(core::slice::from_raw_parts(text, length));
            }
        }
        Type::Plain(VT_VARIANT) => {
            let inner = place.cast::<u16>().read_unaligned();
            to.bytes(&inner.to_le_bytes());
            match inner {
                0 | 1 => {}
                VT_DECIMAL => _ = to.bytes(core::slice::from_raw_parts(place, 16)),
                _ if inner & !VT_ARRAY & 0xf000 != 0 => return Err(BAD_TYPE),
                _ if inner & VT_ARRAY != 0 => pack_array(place.add(8).cast::<usize>().read_unaligned(), to, sack, depth)?,
                // Eine Variante in einer Variante geht nur als Verweis, und den nimmt keiner mit.
                VT_VARIANT | VT_BYTES | VT_WIDE => return Err(BAD_TYPE),
                _ => pack_deep(&Type::Plain(inner), place.add(8), to, sack, depth + 1)?,
            }
        }
        Type::Array(_) => pack_array(word(), to, sack, depth)?,
        _ => _ = to.bytes(core::slice::from_raw_parts(place, size(kind)?)),
    }
    Ok(())
}
unsafe fn pack_array(array: usize, to: &mut Out, sack: &mut Sack, depth: usize) -> Result<(), u32> {
    to.flag(array != 0);
    if array == 0 {
        return Ok(());
    }
    let mut kind = 0u16;
    good(ask!(c"SafeArrayGetVartype"(array, &mut kind) unsafe extern "system" fn(usize, *mut u16) -> u32))?;
    let dimensions = ask!(c"SafeArrayGetDim"(array) unsafe extern "system" fn(usize) -> u32);
    let step = ask!(c"SafeArrayGetElemsize"(array) unsafe extern "system" fn(usize) -> u32) as usize;
    let element = Type::Plain(kind);
    if step != size(&element)? || matches!(kind, VT_BYTES | VT_WIDE) {
        return Err(BAD_TYPE);
    }
    to.bytes(&kind.to_le_bytes()).long(dimensions);
    let mut count = 1usize;
    for dimension in 1..=dimensions {
        let (mut first, mut last) = (0i32, 0i32);
        good(ask!(c"SafeArrayGetLBound"(array, dimension, &mut first) unsafe extern "system" fn(usize, u32, *mut i32) -> u32))?;
        good(ask!(c"SafeArrayGetUBound"(array, dimension, &mut last) unsafe extern "system" fn(usize, u32, *mut i32) -> u32))?;
        let length = (i64::from(last) - i64::from(first) + 1) as u32;
        to.long(length).long(first as u32);
        count = count.checked_mul(length as usize).ok_or(BAD_TYPE)?;
    }
    let mut data = null_mut::<u8>();
    good(ask!(c"SafeArrayAccessData"(array, &mut data) unsafe extern "system" fn(usize, *mut *mut u8) -> u32))?;
    let result = (0..count).try_for_each(|i| pack_deep(&element, data.add(i * step), to, sack, depth + 1));
    ask!(c"SafeArrayUnaccessData"(array) unsafe extern "system" fn(usize) -> u32);
    result
}

/// Packt einen Wert nach `place` aus. Was dabei an Speicher und Objekten entsteht, gehört danach dem Empfänger. Bei einem Fehler bleibt dort 0.
pub unsafe fn unpack(kind: &Type, place: *mut u8, from: &mut In) -> Result<(), u32> {
    core::ptr::write_bytes(place, 0, size(kind)?);
    unpack_deep(kind, place, from, 0)
}
unsafe fn unpack_deep(kind: &Type, place: *mut u8, from: &mut In, depth: usize) -> Result<(), u32> {
    if depth > DEEPEST {
        return Err(BAD_TYPE);
    }
    let put = |value: usize| place.cast::<usize>().write_unaligned(value);
    if let Some(interface) = object(kind) {
        put(object::unpack(&interface, from)?);
        return Ok(());
    }
    match kind {
        Type::Plain(VT_TEXT) => if from.flag()? {
            let length = from.long()?;
            let text = from.bytes(length as usize)?;
            let copy = ask!(c"SysAllocStringByteLen"(text.as_ptr(), length) unsafe extern "system" fn(*const u8, u32) -> *mut u16);
            if copy.is_null() {
                return Err(com::NO_MEMORY);
            }
            put(copy as usize);
        },
        Type::Plain(VT_WIDE | VT_BYTES) => if from.flag()? {
            let length = from.long()? as usize;
            let text = from.bytes(length)?;
            let copy = CoTaskMemAlloc(length + 2);
            if copy.is_null() {
                return Err(com::NO_MEMORY);
            }
            copy.copy_from_nonoverlapping(text.as_ptr(), length);
            copy.add(length).write_bytes(0, 2);
            put(copy as usize);
        },
        Type::Plain(VT_VARIANT) => {
            let inner = u16::from_le_bytes(from.array()?);
            match inner {
                0 | 1 => {}
                VT_DECIMAL => place.copy_from_nonoverlapping(from.bytes(16)?.as_ptr(), 16),
                _ if inner & !VT_ARRAY & 0xf000 != 0 => return Err(BAD_TYPE),
                _ if inner & VT_ARRAY != 0 => place.add(8).cast::<usize>().write_unaligned(unpack_array(from, depth)?),
                VT_VARIANT | VT_BYTES | VT_WIDE => return Err(BAD_TYPE),
                _ => {
                    size(&Type::Plain(inner))?;
                    unpack_deep(&Type::Plain(inner), place.add(8), from, depth + 1)?;
                }
            }
            // Erst jetzt, sonst räumt nach einem Fehler jemand etwas weg, das es nie gab.
            place.cast::<u16>().write_unaligned(inner);
        }
        Type::Array(_) => put(unpack_array(from, depth)?),
        _ => {
            let size = size(kind)?;
            place.copy_from_nonoverlapping(from.bytes(size)?.as_ptr(), size);
        }
    }
    Ok(())
}
unsafe fn unpack_array(from: &mut In, depth: usize) -> Result<usize, u32> {
    if !from.flag()? {
        return Ok(0);
    }
    let kind = u16::from_le_bytes(from.array()?);
    let element = Type::Plain(kind);
    let step = size(&element)?;
    let dimensions = from.long()?;
    if !(1..=60).contains(&dimensions) || matches!(kind, VT_BYTES | VT_WIDE) {
        return Err(BAD_TYPE);
    }
    let bounds: Vec<[u32; 2]> = (0..dimensions).map(|_| Ok([from.long()?, from.long()?])).collect::<Result<_, u32>>()?;
    // Jeder Eintrag braucht in der Nachricht mindestens ein Byte. Mehr kann also nicht kommen.
    let count = bounds.iter().try_fold(1usize, |all, bound| all.checked_mul(bound[0] as usize)).filter(|&count| count <= from.0.len()).ok_or(BAD_MESSAGE)?;
    let array = ask!(c"SafeArrayCreate"(kind, dimensions, bounds.as_ptr()) unsafe extern "system" fn(u16, u32, *const [u32; 2]) -> usize);
    if array == 0 {
        return Err(com::NO_MEMORY);
    }
    let mut data = null_mut::<u8>();
    let mut result = good(ask!(c"SafeArrayAccessData"(array, &mut data) unsafe extern "system" fn(usize, *mut *mut u8) -> u32));
    if result.is_ok() {
        // Neu angelegt ist alles 0, also lässt es sich auch halb gefüllt aufräumen.
        result = (0..count).try_for_each(|i| unpack_deep(&element, data.add(i * step), from, depth + 1));
        ask!(c"SafeArrayUnaccessData"(array) unsafe extern "system" fn(usize) -> u32);
    }
    if let Err(error) = result {
        ask!(c"SafeArrayDestroy"(array) unsafe extern "system" fn(usize) -> u32);
        return Err(error);
    }
    Ok(array)
}
/// Gibt frei, was zu dem Wert bei `place` gehört.
pub unsafe fn clear(kind: &Type, place: *mut u8) -> Result<(), u32> {
    let word = place.cast::<usize>();
    if object(kind).is_some() {
        com::release(word.read_unaligned() as u64);
        return Ok(());
    }
    match kind {
        Type::Plain(VT_TEXT) => ask!(c"SysFreeString"(word.read_unaligned()) unsafe extern "system" fn(usize)),
        Type::Plain(VT_WIDE | VT_BYTES) => CoTaskMemFree(word.read_unaligned() as *mut u8),
        Type::Plain(VT_VARIANT) => _ = ask!(c"VariantClear"(place) unsafe extern "system" fn(*mut u8) -> u32),
        Type::Array(_) if word.read_unaligned() != 0 => _ = ask!(c"SafeArrayDestroy"(word.read_unaligned()) unsafe extern "system" fn(usize) -> u32),
        _ => {}
    }
    Ok(())
}
fn good(answer: u32) -> Result<(), u32> {
    if answer as i32 >= 0 { Ok(()) } else { Err(answer) }
}
