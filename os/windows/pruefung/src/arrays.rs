// SPDX-License-Identifier: GPL-2.0-or-later
//! Felder von OLE Automation. Läuft genauso auf echtem Windows, `arrays.txt` stammt von dort.
use crate::wide;
use alloc::{format, string::String};
use core::ptr::{null, null_mut};

#[repr(C)]
struct Bound(u32, i32);
#[bridge::import]
#[link(name = "oleaut32", kind = "raw-dylib")]
extern "system" {
    #[link_ordinal(15)]
    fn SafeArrayCreate(kind: u16, dimensions: u32, bounds: *const Bound) -> *mut u8;
    #[link_ordinal(16)]
    fn SafeArrayDestroy(array: *mut u8) -> u32;
    #[link_ordinal(17)]
    fn SafeArrayGetDim(array: *mut u8) -> u32;
    #[link_ordinal(18)]
    fn SafeArrayGetElemsize(array: *mut u8) -> u32;
    #[link_ordinal(19)]
    fn SafeArrayGetUBound(array: *mut u8, dimension: u32, last: *mut i32) -> u32;
    #[link_ordinal(20)]
    fn SafeArrayGetLBound(array: *mut u8, dimension: u32, first: *mut i32) -> u32;
    #[link_ordinal(21)]
    fn SafeArrayLock(array: *mut u8) -> u32;
    #[link_ordinal(22)]
    fn SafeArrayUnlock(array: *mut u8) -> u32;
    #[link_ordinal(23)]
    fn SafeArrayAccessData(array: *mut u8, data: *mut *mut u8) -> u32;
    #[link_ordinal(24)]
    fn SafeArrayUnaccessData(array: *mut u8) -> u32;
    #[link_ordinal(25)]
    fn SafeArrayGetElement(array: *mut u8, at: *const i32, value: *mut u8) -> u32;
    #[link_ordinal(26)]
    fn SafeArrayPutElement(array: *mut u8, at: *const i32, value: *const u8) -> u32;
    #[link_ordinal(27)]
    fn SafeArrayCopy(array: *mut u8, result: *mut *mut u8) -> u32;
    #[link_ordinal(40)]
    fn SafeArrayRedim(array: *mut u8, bound: *const Bound) -> u32;
    #[link_ordinal(77)]
    fn SafeArrayGetVartype(array: *mut u8, kind: *mut u16) -> u32;
    #[link_ordinal(411)]
    fn SafeArrayCreateVector(kind: u16, first: i32, count: u32) -> *mut u8;
    #[link_ordinal(184)]
    fn SystemTimeToVariantTime(time: *const [u16; 8], days: *mut f64) -> i32;
    #[link_ordinal(2)]
    fn SysAllocString(text: *const u16) -> *mut u16;
    #[link_ordinal(6)]
    fn SysFreeString(text: *mut u16);
    #[link_ordinal(7)]
    fn SysStringLen(text: *const u16) -> u32;
    #[link_ordinal(9)]
    fn VariantClear(variant: *mut crate::system::Variant) -> u32;
    #[link_ordinal(10)]
    fn VariantCopy(target: *mut crate::system::Variant, source: *const crate::system::Variant) -> u32;
}

unsafe fn features(array: *mut u8) -> u16 {
    array.add(2).cast::<u16>().read()
}
pub unsafe fn run() -> String {
    let mut out = String::new();
    // Welche Arten es gibt
    for kind in (0..=38).chain([64, 72, 0x2003, 0x4003]) {
        let array = SafeArrayCreateVector(kind, 0, 2);
        if array.is_null() {
            out += &format!("Art {kind}: keine\n");
            continue;
        }
        let mut found = 0;
        let status = SafeArrayGetVartype(array, &mut found);
        // Bei Zeigern hängt die Größe von der Breite ab, hier zählt nur, ob sie stimmt.
        let (size, word) = (SafeArrayGetElemsize(array), size_of::<usize>() as u32);
        let size = match kind { 8 | 9 | 13 | 22 | 23 | 37 | 38 if size == word => 0, 12 if size == 8 + 2 * word => 1, _ => size };
        out += &format!("Art {kind}: Größe {size} Merkmale {:x} {status:x} {found} Ende {:x}\n", features(array), SafeArrayDestroy(array));
    }
    // Zwei Richtungen: welche läuft im Speicher schneller, und was gilt als außerhalb?
    let array = SafeArrayCreate(3, 2, [Bound(2, 1), Bound(3, -1)].as_ptr());
    for (i, at) in [[1, -1], [2, -1], [1, 0], [2, 1]].iter().enumerate() {
        out += &format!("Hinein {at:?}: {:x}\n", SafeArrayPutElement(array, at.as_ptr(), (&raw const i).cast()));
    }
    for at in [[0, 0], [3, 0], [1, 2], [1, -2]] {
        let mut value = 7i32;
        out += &format!("Außerhalb {at:?}: {:x} {value}\n", SafeArrayGetElement(array, at.as_ptr(), (&raw mut value).cast()));
    }
    let mut data = null_mut();
    let status = SafeArrayAccessData(array, &mut data);
    out += &format!("Werte: {status:x} {:?}\n", core::slice::from_raw_parts(data.cast::<i32>(), 6));
    out += &format!("Gesperrt: weg {:x} größer {:x}\n", SafeArrayDestroy(array), SafeArrayRedim(array, &Bound(4, 0)));
    out += &format!("Frei: {:x} {:x}\n", SafeArrayUnaccessData(array), SafeArrayUnlock(array));
    for dimension in 0..4 {
        let (mut first, mut last) = (77, 77);
        let status = (SafeArrayGetLBound(array, dimension, &mut first), SafeArrayGetUBound(array, dimension, &mut last));
        out += &format!("Grenzen {dimension}: {:x} {first} {:x} {last}\n", status.0, status.1);
    }
    out += &format!("Richtungen {} Größer {:x}\n", SafeArrayGetDim(array), SafeArrayRedim(array, &Bound(4, 0)));
    SafeArrayAccessData(array, &mut data);
    out += &format!("Danach: {:?}\n", core::slice::from_raw_parts(data.cast::<i32>(), 8));
    SafeArrayUnaccessData(array);
    out += &format!("Leeres Feld {:x}\n", { let mut none = data; SafeArrayCopy(null_mut(), &mut none) });
    out += &format!("Ohne Feld: {} {:x} {:x} {:x}\n", SafeArrayGetDim(null_mut()), SafeArrayDestroy(null_mut()), SafeArrayLock(null_mut()), SafeArrayUnlock(null_mut()));
    out += &format!("Weg {:x}\n", SafeArrayDestroy(array));

    // Texte gehören dem Feld, hinein und heraus kommen eigene Fassungen.
    let array = SafeArrayCreateVector(8, 0, 3);
    let text = SysAllocString(wide("Hallo").as_ptr());
    out += &format!("Text: {:x} {:x}\n", SafeArrayPutElement(array, &1, text.cast()), SafeArrayPutElement(array, &2, null()));
    text.write(b'X'.into());
    SysFreeString(text);
    let mut back: *mut u16 = null_mut();
    let status = SafeArrayGetElement(array, &1, (&raw mut back).cast());
    out += &format!("Zurück: {status:x} {} {}\n", SysStringLen(back), String::from_utf16_lossy(core::slice::from_raw_parts(back, 5)));
    SysFreeString(back);
    let status = SafeArrayGetElement(array, &0, (&raw mut back).cast());
    out += &format!("Leer: {status:x} {}\n", back.is_null());
    // In einem VARIANT
    let mut one = [0u64; 3];
    let mut two = [0u64; 3];
    (&raw mut one).cast::<u16>().write(0x2008);
    (&raw mut one).cast::<u8>().add(8).cast::<*mut u8>().write(array);
    let status = VariantCopy((&raw mut two).cast(), (&raw const one).cast());
    let copy = (&raw const two).cast::<u8>().add(8).cast::<*mut u8>().read();
    out += &format!("Kopie: {status:x} Art {:x} eigene {} Merkmale {:x}\n", two[0] as u16, copy != array, features(copy));
    SafeArrayLock(copy);
    out += &format!("Gesperrt: {:x} Art {:x}\n", VariantClear((&raw mut two).cast()), two[0] as u16);
    SafeArrayUnlock(copy);
    out += &format!("Weg: {:x} {:x} Art {:x}\n", VariantClear((&raw mut two).cast()), VariantClear((&raw mut one).cast()), one[0] as u16);
    out += &format!("Null Richtungen {} Null Elemente {}\n", SafeArrayCreate(3, 0, &Bound(1, 0)).is_null(), SafeArrayCreateVector(3, 0, 0).is_null());

    for time in [[2026, 12, 0, 25, 13, 30, 15, 500], [1899, 12, 0, 30, 0, 0, 0, 0], [1899, 12, 0, 29, 6, 0, 0, 0], [1900, 1, 0, 1, 12, 0, 0, 0], [2024, 2, 0, 29, 0, 0, 0, 0],
        [2023, 2, 0, 29, 0, 0, 0, 0], [2023, 13, 0, 1, 0, 0, 0, 0], [2023, 1, 0, 0, 0, 0, 0, 0], [2023, 1, 0, 1, 24, 0, 0, 0], [29, 1, 0, 1, 0, 0, 0, 0], [30, 1, 0, 1, 0, 0, 0, 0],
        [100, 1, 0, 1, 0, 0, 0, 0], [9999, 12, 0, 31, 23, 59, 59, 0], [10000, 1, 0, 1, 0, 0, 0, 0]] {
        let mut days = -7.0;
        let status = SystemTimeToVariantTime(&time, &mut days);
        out += &format!("Zeit {time:?}: {status} {:x}\n", days.to_bits());
    }
    out
}
