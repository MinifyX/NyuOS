// SPDX-License-Identifier: GPL-2.0-or-later
//! Values of any kind turned into one of a certain kind (`propsys`), the hash of a public key and a list of clipboard formats.
//! Runs the same on real Windows, `coined.txt` comes from there.
use alloc::{format, string::String, vec, vec::Vec};
use core::ptr::null_mut;
use nt::Word;

#[bridge::import]
#[link(name = "propsys", kind = "raw-dylib")]
extern "system" {
    fn PropVariantToBoolean(value: *const Value, result: *mut i32) -> u32;
    fn PropVariantToInt16(value: *const Value, result: *mut i16) -> u32;
    fn PropVariantToUInt16(value: *const Value, result: *mut u16) -> u32;
    fn PropVariantToInt32(value: *const Value, result: *mut i32) -> u32;
    fn PropVariantToUInt32(value: *const Value, result: *mut u32) -> u32;
    fn PropVariantToUInt64(value: *const Value, result: *mut nt::Full) -> u32;
    fn PropVariantToGUID(value: *const Value, result: *mut [u8; 16]) -> u32;
    fn PropVariantToBSTR(value: *const Value, result: *mut *mut u16) -> u32;
    fn VariantToUInt32(value: *const Value, result: *mut u32) -> u32;
    fn VariantToInt32(value: *const Value, result: *mut i32) -> u32;
    fn VariantToBoolean(value: *const Value, result: *mut i32) -> u32;
}
#[bridge::import]
#[link(name = "oleaut32", kind = "raw-dylib")]
#[allow(clashing_extern_declarations)]
extern "system" {
    fn SysFreeString(text: *mut u16);
    fn SysAllocString(text: *const u16) -> *mut u16;
}
#[bridge::import]
#[link(name = "crypt32", kind = "raw-dylib")]
#[allow(clashing_extern_declarations)]
extern "system" {
    fn CryptHashPublicKeyInfo(provider: u64, kind: u32, flags: u32, encoding: u32, key: *const Key, hash: *mut u8, length: *mut u32) -> i32;
}
#[bridge::import]
#[link(name = "shell32", kind = "raw-dylib")]
#[allow(clashing_extern_declarations)]
extern "system" {
    fn SHCreateStdEnumFmtEtc(count: u32, formats: *const Format, result: *mut u64) -> u32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
#[allow(clashing_extern_declarations)]
extern "system" {
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
}
/// VARIANT and PROPVARIANT: the kind and, eight bytes later, the content
#[repr(C, align(8))]
#[derive(Clone, Copy)]
struct Value {
    kind: u16,
    gap: [u16; 3],
    data: [u64; 2],
}
/// CERT_PUBLIC_KEY_INFO
#[repr(C)]
struct Key {
    name: Word,
    parameters: [Word; 2],
    length: Word,
    bits: Word,
    unused: u32,
}
/// FORMATETC
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Debug, Default)]
struct Format {
    format: u16,
    device: Word,
    aspect: u32,
    index: i32,
    medium: u32,
}
unsafe fn values(out: &mut String) {
    const WIDE: u16 = 31;
    const BSTR: u16 = 8;
    const GUID: u16 = 72;
    let texts: Vec<Vec<u16>> = ["true", "FALSE", "#TRUE#", "12", "-3", "0x10", " 7 ", "abc", "", "{00112233-4455-6677-8899-AABBCCDDEEFF}"].iter().map(|text| text.encode_utf16().chain([0]).collect()).collect();
    let id: [u8; 16] = core::array::from_fn(|i| i as u8 * 17);
    let plain = |kind: u16, data: u64| (format!("{kind}:{data:x}"), Value { kind, gap: [0; 3], data: [data, 0] });
    let mut all = vec![plain(0, 0), plain(1, 0), plain(2, 5), plain(2, 0xfffe), plain(3, 70_000), plain(3, 0xffff_ffff), plain(11, 0xffff), plain(11, 0), plain(11, 1), plain(16, 0xff), plain(17, 200), plain(18, 40_000),
        plain(19, 0xffff_fff0), plain(20, 7), plain(20, u64::MAX), plain(21, 1 << 40), plain(22, 9), plain(23, 8), plain(4, 2.5f32.to_bits().into()), plain(5, 3.5f64.to_bits()), plain(5, (-1.2f64).to_bits()), plain(5, 1e20f64.to_bits()),
        plain(10, 0x8000_4005), plain(64, 5)];
    for text in &texts {
        let name = String::from_utf16_lossy(&text[..text.len() - 1]);
        all.push((format!("text {name:?}"), Value { kind: WIDE, gap: [0; 3], data: [text.as_ptr() as u64, 0] }));
    }
    let strings = [&texts[3], &texts[9]].map(|text| SysAllocString(text.as_ptr()));
    all.extend(strings.iter().map(|&text| (String::from("bstr"), Value { kind: BSTR, gap: [0; 3], data: [text as u64, 0] })));
    all.push((String::from("guid"), Value { kind: GUID, gap: [0; 3], data: [id.as_ptr() as u64, 0] }));
    for (name, value) in &all {
        *out += &format!("{name}:");
        macro_rules! ask {
            ($($function:ident $start:expr;)*) => { $(
                let mut result = $start;
                let answer = $function(value, &mut result);
                *out += &format!(" {answer:x}/{result:?}");
            )* };
        }
        ask! { PropVariantToBoolean 77; PropVariantToInt16 77; PropVariantToUInt16 77; PropVariantToInt32 77; PropVariantToUInt32 77; PropVariantToUInt64 77; }
        let mut found = [1u8; 16];
        let answer = PropVariantToGUID(value, &mut found);
        *out += &format!(" guid {answer:x}/{}", if found == id { "same" } else if found == [1; 16] { "untouched" } else if found == [0; 16] { "empty" } else { "other" });
        let mut text = null_mut();
        let answer = PropVariantToBSTR(value, &mut text);
        let seen = if text.is_null() { String::from("nothing") } else { String::from_utf16_lossy(&(0..).map(|i| *text.add(i)).take_while(|&c| c != 0).collect::<Vec<_>>()) };
        *out += &format!(" bstr {answer:x}/{seen}");
        SysFreeString(text);
        // VARIANT knows neither this kind of text nor identifiers.
        if value.kind < WIDE {
            ask! { VariantToUInt32 77; VariantToInt32 77; VariantToBoolean 77; }
        }
        *out += "\n";
    }
    strings.into_iter().for_each(|text| SysFreeString(text));
}
unsafe fn keys(out: &mut String) {
    let (bits, none) = ([4u8, 1, 2, 3, 4, 5, 6, 7], [5u8, 0]);
    for (name, kind, unused, parameters) in [("1.2.840.113549.1.1.1", 0x8004, 0, true), ("1.2.840.113549.1.1.1", 0x800c, 0, true), ("1.2.840.10045.2.1", 0, 0, false), ("1.2.840.10045.2.1", 0x8004, 3, false), ("2.5.29.15", 0x8003, 0, false), ("1.2.3", 0x1234, 0, false), ("unsinn", 0x8004, 0, false)] {
        let text: Vec<u8> = name.bytes().chain([0]).collect();
        let key = Key { name: text.as_ptr() as usize as Word, parameters: if parameters { [2, none.as_ptr() as usize as Word] } else { [0; 2] }, length: bits.len() as Word, bits: bits.as_ptr() as usize as Word, unused };
        let (mut hash, mut length) = ([0u8; 64], 64);
        SetLastError(0);
        let answer = CryptHashPublicKeyInfo(0, kind, 0, 1, &key, hash.as_mut_ptr(), &mut length);
        *out += &format!("key {name} {kind:x} {unused}: {answer}");
        if answer != 0 {
            *out += &format!(" {length} {:02x?}", &hash[..8]);
            let (mut asked, mut small) = (0, 4);
            let answers = (CryptHashPublicKeyInfo(0, kind, 0, 1, &key, null_mut(), &mut asked), CryptHashPublicKeyInfo(0, kind, 0, 1, &key, hash.as_mut_ptr(), &mut small));
            *out += &format!(", size {} {asked}, too small {} {small} {}", answers.0, answers.1, GetLastError());
        } else {
            *out += &format!(" error {:x}", GetLastError());
        }
        *out += "\n";
    }
}
unsafe fn formats(out: &mut String) {
    let list = [Format { format: 1, device: 0, aspect: 1, index: -1, medium: 1 }, Format { format: 15, device: 0, aspect: 1, index: -1, medium: 1 }, Format { format: 49999, device: 0, aspect: 4, index: 2, medium: 8 }];
    let mut lists = 0;
    *out += &format!("formats {:x}", SHCreateStdEnumFmtEtc(3, list.as_ptr(), &mut lists));
    let method = |object: u64, number: usize| (object as *const *const usize).read().add(number).read();
    let next = |object: u64, count: u32| {
        let (mut got, mut found) = ([Format::default(); 4], 77);
        let answer = bridge::call!(method(object, 3); unsafe extern "system" fn(u64, u32, *mut u8, *mut u32) -> u32; object, count, got.as_mut_ptr().cast(), &mut found);
        format!(" next {answer:x} {found} {:?}", got[..(found as usize).min(4)].iter().map(|one| list.iter().position(|other| one == other)).collect::<Vec<_>>())
    };
    *out += &next(lists, 2);
    let mut copy = 0;
    *out += &format!(" copy {:x}", bridge::call!(method(lists, 6); unsafe extern "system" fn(u64, *mut u64) -> u32; lists, &mut copy));
    *out += &(next(lists, 2) + &next(copy, 1));
    *out += &format!(" back {:x}", bridge::call!(method(lists, 5); unsafe extern "system" fn(u64) -> u32; lists));
    *out += &format!(" skip {:x}", bridge::call!(method(lists, 4); unsafe extern "system" fn(u64, u32) -> u32; lists, 2));
    *out += &next(lists, 1);
    *out += &format!(" skip {:x}", bridge::call!(method(lists, 4); unsafe extern "system" fn(u64, u32) -> u32; lists, 2));
    for object in [copy, lists] {
        *out += &format!(" free {}", bridge::call!(method(object, 2); unsafe extern "system" fn(u64) -> u32; object));
    }
    *out += "\n";
}
pub unsafe fn run() -> String {
    let mut out = String::new();
    values(&mut out);
    keys(&mut out);
    formats(&mut out);
    out
}
