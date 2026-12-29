// SPDX-License-Identifier: GPL-2.0-or-later
//! Werte in Kästchen (`Windows.Foundation.PropertyValue`): So passt eine Zahl, ein Text oder eine ganze Liste dorthin, wo die Windows
//! Runtime ein Objekt erwartet. Ein Kästchen kennt seinen Wert auf zwei Arten: `IPropertyValue` für alle und `IReference` für seine eigene.
use crate::{object::{inspectable, keep, owner, Class, Face, Head, FACES, SOURCE_TABLE, WEAK_SOURCE}, runtime::{build, text as read_text, WindowsDeleteString, WindowsDuplicateString}, *};
use alloc::{boxed::Box, vec, vec::Vec};
use com::{hold, release, Table, NO_MEMORY, NULL_POINTER, OK};
use core::ptr::null;

const VALUE: Guid = guid(0x4bd6_82dd, 0x7554, 0x40e9, [0x9a, 0x9b, 0x82, 0x65, 0x4e, 0xde, 0x7e, 0x62]);
const STATICS: Guid = guid(0x629b_dbc8, 0xd932, 0x4ff4, [0x96, 0xb9, 0x8d, 0x96, 0xc5, 0xc1, 0xe8, 0x58]);
const FACTORY: Guid = guid(0x35, 0, 0, SYSTEM);
const MISMATCH: u32 = 0x8002_8ca0; // TYPE_E_TYPEMISMATCH
const NOT_AVAILABLE: u32 = 0x8004_0111; // CLASS_E_CLASSNOTAVAILABLE
const OVERFLOW: u32 = 0x8002_000a; // DISP_E_OVERFLOW

/// Arten von Werten, mit denselben Nummern wie `PropertyType`. Eine Liste davon hat 1024 mehr.
const TEXT: usize = 12;
const OBJECT: usize = 13;
const ID: usize = 16;
const MANY: u32 = 1024;
const WORD: usize = size_of::<nt::Word>();
/// Bytes eines Werts jeder Art
const SIZES: [usize; 20] = [0, 1, 2, 2, 4, 4, 8, 8, 4, 8, 2, 1, WORD, WORD, 8, 8, 16, 8, 8, 16];

#[repr(C)]
struct Boxed {
    head: Head,
    kind: usize,
    /// Eine Liste, auch wenn sie nur einen Wert hat
    many: bool,
    count: usize,
    /// Die Werte hintereinander. Texte und Objekte darin gehören dem Kästchen.
    data: Vec<u64>,
}
/// Kopiert Werte einer Art. Texte und Objekte bekommen dabei einen Besitzer mehr.
unsafe fn copy(kind: usize, from: *const u8, to: *mut u8, count: usize) -> u32 {
    if kind != TEXT {
        to.copy_from_nonoverlapping(from, count * SIZES[kind]);
        if kind == OBJECT {
            (0..count).for_each(|at| hold(client::sign(from.cast::<nt::Word>().add(at).read())));
        }
        return OK;
    }
    for at in 0..count {
        let mut text = null_mut();
        let answer = WindowsDuplicateString(from.cast::<nt::Word>().add(at).read() as usize as *mut _, &mut text);
        if answer != OK {
            drop_all(kind, to, at);
            return answer;
        }
        to.cast::<nt::Word>().add(at).write(text as usize as nt::Word);
    }
    OK
}
unsafe fn drop_all(kind: usize, data: *const u8, count: usize) {
    for at in 0..count {
        match kind {
            TEXT => {
                WindowsDeleteString(data.cast::<nt::Word>().add(at).read() as usize as *mut _);
            }
            OBJECT => release(client::sign(data.cast::<nt::Word>().add(at).read())),
            _ => return,
        }
    }
}
unsafe fn free(head: *mut Head) {
    let boxed = Box::from_raw(head.cast::<Boxed>());
    drop_all(boxed.kind, boxed.data.as_ptr().cast(), boxed.count);
}
unsafe fn make(kind: usize, many: bool, from: *const u8, count: usize, result: *mut nt::Word) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(0);
    if from.is_null() && count != 0 {
        return NULL_POINTER;
    }
    let Some(size) = count.checked_mul(SIZES[kind]).filter(|&size| size < 1 << 31) else { return NO_MEMORY };
    let mut data = vec![0u64; size.div_ceil(8)];
    let answer = copy(kind, from, data.as_mut_ptr().cast(), count);
    if answer != OK {
        return answer;
    }
    let (class, table) = if many { (&LISTS[kind - 1], &raw const LIST_TABLES[kind - 1]) } else { (&SINGLES[kind - 1], &raw const SINGLE_TABLES[kind - 1]) };
    let tables: [*const (); FACES] = [(&raw const VALUE_TABLE).cast(), table.cast(), (&raw const SOURCE_TABLE).cast()];
    let boxed = Box::leak(Box::new(Boxed { head: Head::new(class, tables), kind, many, count, data }));
    result.write(boxed.head.face(0) as nt::Word);
    OK
}

macro_rules! kinds {
    ($($number:literal $name:literal $one:expr, $all:expr;)*) => {
        static SINGLES: [Class; 19] = [$(Class { name: concat!("Windows.Foundation.IReference`1<", $name, ">"), kinds: &[(VALUE, 0), (WEAK_SOURCE, 2), ($one, 1)], modern: true, free }),*];
        static LISTS: [Class; 19] = [$(Class { name: concat!("Windows.Foundation.IReferenceArray`1<", $name, ">"), kinds: &[(VALUE, 0), (WEAK_SOURCE, 2), ($all, 1)], modern: true, free }),*];
        // `Value` von `IReference` ist dieselbe Frage wie die passende von `IPropertyValue`.
        static SINGLE_TABLES: [Table<7>; 19] = [$(inspectable!(get::<$number>)),*];
        static LIST_TABLES: [Table<7>; 19] = [$(inspectable!(get_all::<$number>)),*];
    };
}
kinds! {
    1 "UInt8"
        guid(0xe519_8cc8, 0x2873, 0x55f5, [0xb0, 0xa1, 0x84, 0xff, 0x9e, 0x4a, 0xad, 0x62]),
        guid(0x2af2_2683, 0x3734, 0x56d0, [0xa6, 0x0e, 0x68, 0x8c, 0xc8, 0x5d, 0x16, 0x19]);
    2 "Int16"
        guid(0x6ec9_e41b, 0x6709, 0x5647, [0x99, 0x18, 0xa1, 0x27, 0x01, 0x10, 0xfc, 0x4e]),
        guid(0x912f_8fd7, 0xadc0, 0x5d60, [0xa8, 0x96, 0x7e, 0xd7, 0x60, 0x89, 0xcc, 0x5b]);
    3 "UInt16"
        guid(0x5ab7_d2c3, 0x6b62, 0x5e71, [0xa4, 0xb6, 0x2d, 0x49, 0xc4, 0xf2, 0x38, 0xfd]),
        guid(0x6624_a2dd, 0x83f7, 0x519c, [0x9d, 0x55, 0xbb, 0x1f, 0x65, 0x60, 0x45, 0x6b]);
    4 "Int32"
        guid(0x548c_efbd, 0xbc8a, 0x5fa0, [0x8d, 0xf2, 0x95, 0x74, 0x40, 0xfc, 0x8b, 0xf4]),
        guid(0xa6d0_80a5, 0xb087, 0x5bc2, [0x9a, 0x9f, 0x5c, 0xd6, 0x87, 0xb4, 0xd1, 0xf7]);
    5 "UInt32"
        guid(0x513e_f3af, 0xe784, 0x5325, [0xa9, 0x1e, 0x97, 0xc2, 0xb8, 0x11, 0x1c, 0xf3]),
        guid(0x9737_4b68, 0xeb87, 0x56cc, [0xb1, 0x8e, 0x27, 0xef, 0x0f, 0x9c, 0xfc, 0x0c]);
    6 "Int64"
        guid(0x4dda_9e24, 0xe69f, 0x5c6a, [0xa0, 0xa6, 0x93, 0x42, 0x73, 0x65, 0xaf, 0x2a]),
        guid(0x6e33_3271, 0x2e2a, 0x5955, [0x87, 0x90, 0x83, 0x6c, 0x76, 0xee, 0x53, 0xb6]);
    7 "UInt64"
        guid(0x6755_e376, 0x53bb, 0x568b, [0xa1, 0x1d, 0x17, 0x23, 0x98, 0x68, 0x30, 0x9e]),
        guid(0x38b6_0434, 0xd67c, 0x523e, [0x9d, 0x0e, 0x24, 0xd6, 0x43, 0x41, 0x10, 0x73]);
    8 "Single"
        guid(0x719c_c2ba, 0x3e76, 0x5def, [0x9f, 0x1a, 0x38, 0xd8, 0x5a, 0x14, 0x5e, 0xa8]),
        guid(0x6ab1_ea83, 0xcb41, 0x5f99, [0x92, 0xcc, 0x23, 0xbd, 0x43, 0x36, 0xa1, 0xfb]);
    9 "Double"
        guid(0x2f2d_6c29, 0x5473, 0x5f3e, [0x92, 0xe7, 0x96, 0x57, 0x2b, 0xb9, 0x90, 0xe2]),
        guid(0xd301_f253, 0xe0a3, 0x5d2b, [0x9a, 0x41, 0xa4, 0xd6, 0x2b, 0xec, 0x46, 0x23]);
    10 "Char16"
        guid(0xfb39_3ef3, 0xbbac, 0x5bd5, [0x91, 0x44, 0x84, 0xf2, 0x35, 0x76, 0xf4, 0x15]),
        guid(0xa409_5aab, 0xeb7d, 0x5782, [0x8f, 0xad, 0x16, 0x09, 0xde, 0xa2, 0x49, 0xad]);
    11 "Boolean"
        guid(0x3c00_fd60, 0x2950, 0x5939, [0xa2, 0x1a, 0x2d, 0x12, 0xc5, 0xa0, 0x1b, 0x8a]),
        guid(0xe8e7_2666, 0x48cc, 0x593f, [0xba, 0x85, 0x26, 0x63, 0x49, 0x69, 0x56, 0xe3]);
    12 "String"
        guid(0xfd41_6dfb, 0x2a07, 0x52eb, [0xaa, 0xe3, 0xdf, 0xce, 0x14, 0x11, 0x6c, 0x05]),
        guid(0x0385_688e, 0xe3c7, 0x5c5e, [0xa3, 0x89, 0x55, 0x24, 0xed, 0xe3, 0x49, 0xf1]);
    13 "Object"
        guid(0x06dc_cc90, 0xa058, 0x5c88, [0x87, 0xb7, 0x6f, 0x33, 0x60, 0xa2, 0xfc, 0x16]),
        guid(0x9cd7_a84f, 0x0c80, 0x59c5, [0xb4, 0x4e, 0x97, 0x78, 0x41, 0xbb, 0x43, 0xd9]);
    14 "Windows.Foundation.DateTime"
        guid(0x5541_d8a7, 0x497c, 0x5aa4, [0x86, 0xfc, 0x77, 0x13, 0xad, 0xbf, 0x2a, 0x2c]),
        guid(0x1b8e_9594, 0x588e, 0x5a07, [0x9e, 0x65, 0x07, 0x31, 0xa4, 0xc9, 0xa2, 0xdb]);
    15 "Windows.Foundation.TimeSpan"
        guid(0x604d_0c4c, 0x91de, 0x5c2a, [0x93, 0x5f, 0x36, 0x2f, 0x13, 0xea, 0xf8, 0x00]),
        guid(0xad73_197d, 0x2cfa, 0x57a6, [0x89, 0x93, 0x9f, 0xac, 0x40, 0xfe, 0xb7, 0x91]);
    16 "Guid"
        guid(0x7d50_f649, 0x632c, 0x51f9, [0x84, 0x9a, 0xee, 0x49, 0x42, 0x89, 0x33, 0xea]),
        guid(0xeecf_9838, 0xc1c2, 0x5b4a, [0x97, 0x6f, 0xce, 0xc2, 0x61, 0xae, 0x1d, 0x55]);
    17 "Windows.Foundation.Point"
        guid(0x84f1_4c22, 0xa00a, 0x5272, [0x8d, 0x3d, 0x82, 0x11, 0x2e, 0x66, 0xdf, 0x00]),
        guid(0x3931_3214, 0x5c7d, 0x599d, [0xae, 0x5a, 0x17, 0xd9, 0xd6, 0x49, 0x22, 0x58]);
    18 "Windows.Foundation.Size"
        guid(0x6172_3086, 0x8e53, 0x5276, [0x9f, 0x36, 0x2a, 0x4b, 0xb9, 0x3e, 0x2b, 0x75]),
        guid(0x3b40_e9d4, 0xe0c3, 0x56f6, [0xb8, 0x8b, 0xe5, 0x05, 0xeb, 0x73, 0x75, 0x7b]);
    19 "Windows.Foundation.Rect"
        guid(0x8042_3f11, 0x054f, 0x5eac, [0xaf, 0xd3, 0x63, 0xb6, 0xce, 0x15, 0xe7, 0x7b]),
        guid(0x8a44_4256, 0xd661, 0x5e9a, [0xa7, 0x2b, 0xd8, 0xf1, 0xd7, 0x96, 0x2d, 0x0c]);
}
static VALUE_TABLE: Table<45> = inspectable!(kind, is_number,
    get::<1>, get::<2>, get::<3>, get::<4>, get::<5>, get::<6>, get::<7>, get::<8>, get::<9>, get::<10>, get::<11>, get::<12>, get::<16>, get::<14>,
    get::<15>, get::<17>, get::<18>, get::<19>,
    get_all::<1>, get_all::<2>, get_all::<3>, get_all::<4>, get_all::<5>, get_all::<6>, get_all::<7>, get_all::<8>, get_all::<9>, get_all::<10>,
    get_all::<11>, get_all::<12>, get_all::<13>, get_all::<16>, get_all::<14>, get_all::<15>, get_all::<17>, get_all::<18>, get_all::<19>);

unsafe extern "system" fn kind(this: *const Face, result: *mut u32) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    let boxed = &*owner::<Boxed>(this);
    result.write(boxed.kind as u32 + if boxed.many { MANY } else { 0 });
    OK
}
/// Sagt auch bei Windows zu jedem Wert nein, selbst zu Zahlen.
unsafe extern "system" fn is_number(_this: *const Face, result: *mut u8) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(0);
    OK
}
#[derive(Clone, Copy)]
enum Number {
    Whole(i128),
    Broken(f64),
}
impl Number {
    unsafe fn read(kind: usize, from: *const u8) -> Option<Self> {
        Some(match kind {
            1 => Number::Whole(from.read().into()),
            2 => Number::Whole(from.cast::<i16>().read().into()),
            3 => Number::Whole(from.cast::<u16>().read().into()),
            4 => Number::Whole(from.cast::<i32>().read().into()),
            5 => Number::Whole(from.cast::<u32>().read().into()),
            6 => Number::Whole(from.cast::<i64>().read().into()),
            7 => Number::Whole(from.cast::<u64>().read().into()),
            8 => Number::Broken(from.cast::<f32>().read().into()),
            9 => Number::Broken(from.cast::<f64>().read()),
            _ => return None,
        })
    }
    /// Schreibt die Zahl in einer anderen Art, aber nur, wenn dabei nichts verloren geht. Sonst bleibt das Ziel, wie es war.
    unsafe fn write(self, kind: usize, to: *mut u8) -> u32 {
        macro_rules! whole {
            ($kind:ty) => {{
                let number = match self {
                    Number::Whole(number) => Some(number),
                    Number::Broken(number) => Some(number as i128).filter(|&whole| whole as f64 == number),
                };
                let Some(number) = number.and_then(|number| <$kind>::try_from(number).ok()) else { return OVERFLOW };
                to.cast::<$kind>().write_unaligned(number);
            }};
        }
        macro_rules! broken {
            ($kind:ty) => {{
                // Keine Zahl (NaN) ist auch sich selbst nicht gleich und kommt so nie hinüber.
                let (number, same) = match self {
                    Number::Whole(number) => (number as $kind, (number as $kind) as i128 == number),
                    Number::Broken(number) => (number as $kind, f64::from(number as $kind) == number),
                };
                if !same {
                    return OVERFLOW;
                }
                to.cast::<$kind>().write_unaligned(number);
            }};
        }
        match kind {
            1 => whole!(u8),
            2 => whole!(i16),
            3 => whole!(u16),
            4 => whole!(i32),
            5 => whole!(u32),
            6 => whole!(i64),
            7 => whole!(u64),
            8 => broken!(f32),
            9 => broken!(f64),
            _ => return MISMATCH,
        }
        OK
    }
}
/// Eine Kennung als Text ohne Klammern, und zurück mit oder ohne
unsafe fn identity(kind: usize, data: *const u8, target: usize, to: *mut u8) -> u32 {
    match (kind, target) {
        (ID, TEXT) => {
            let written: Vec<u16> = crate::text(&data.cast::<Guid>().read()).to_ascii_lowercase().trim_matches(['{', '}']).encode_utf16().collect();
            let mut made = null_mut();
            let answer = build(&[&written], &mut made);
            to.cast::<nt::Word>().write(made as usize as nt::Word);
            answer
        }
        (TEXT, ID) => {
            let given = read_text(data.cast::<nt::Word>().read() as usize as *const _);
            let bare = given.strip_prefix(&[b'{'.into()]).and_then(|rest| rest.strip_suffix(&[b'}'.into()])).unwrap_or(given);
            let Ok(id) = parse(&[&[b'{'.into()], bare, &[b'}'.into()]].concat()) else { return MISMATCH };
            to.cast::<Guid>().write(id);
            OK
        }
        _ => MISMATCH,
    }
}
unsafe extern "system" fn get<const KIND: usize>(this: *const Face, result: *mut u8) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    let boxed = &*owner::<Boxed>(this);
    let data = boxed.data.as_ptr().cast::<u8>();
    if boxed.many {
        return MISMATCH;
    }
    if boxed.kind == KIND {
        return copy(KIND, data, result, 1);
    }
    match Number::read(boxed.kind, data) {
        Some(number) => number.write(KIND, result),
        None => identity(boxed.kind, data, KIND, result),
    }
}
unsafe extern "system" fn get_all<const KIND: usize>(this: *const Face, count: *mut u32, result: *mut *mut u8) -> u32 {
    if count.is_null() || result.is_null() {
        return NULL_POINTER;
    }
    let boxed = &*owner::<Boxed>(this);
    // Listen von Zahlen lassen sich umwandeln, auch leere. Kennungen und Texte nicht.
    if !boxed.many || boxed.kind != KIND && (boxed.kind > 9 || KIND > 9) {
        return MISMATCH;
    }
    count.write(0);
    result.write(null_mut());
    // Auch eine leere Liste hat eine Adresse.
    let Some(size) = boxed.count.checked_mul(SIZES[KIND]) else { return NO_MEMORY };
    let list = CoTaskMemAlloc(size);
    if list.is_null() {
        return NO_MEMORY;
    }
    let data = boxed.data.as_ptr().cast::<u8>();
    let answer = if boxed.kind == KIND {
        copy(KIND, data, list, boxed.count)
    } else {
        let each = |at| Number::read(boxed.kind, data.add(at * SIZES[boxed.kind])).map_or(MISMATCH, |number| number.write(KIND, list.add(at * SIZES[KIND])));
        (0..boxed.count).map(each).find(|&answer| answer != OK).unwrap_or(OK)
    };
    if answer != OK {
        CoTaskMemFree(list);
        return answer;
    }
    count.write(boxed.count as u32);
    result.write(list);
    OK
}

/// GUID, zwei und vier Zahlen: Sie kommen als ganze Struktur, nicht als Zeiger.
#[repr(C)]
struct Id(u32, u16, u16, [u8; 8]);
#[repr(C)]
struct Two(f32, f32);
#[repr(C)]
struct Four(f32, f32, f32, f32);
static STATICS_TABLE: Table<45> = inspectable!(create_empty,
    create::<1, u8>, create::<2, i16>, create::<3, u16>, create::<4, i32>, create::<5, u32>, create::<6, nt::FullSigned>, create::<7, nt::Full>, create::<8, f32>,
    create::<9, f64>, create::<10, u16>, create::<11, u8>, create::<12, nt::Word>, create_object, create::<16, Id>, create::<14, nt::FullSigned>,
    create::<15, nt::FullSigned>, create::<17, Two>, create::<18, Two>, create::<19, Four>,
    create_all::<1>, create_all::<2>, create_all::<3>, create_all::<4>, create_all::<5>, create_all::<6>, create_all::<7>, create_all::<8>, create_all::<9>,
    create_all::<10>, create_all::<11>, create_all::<12>, create_all::<13>, create_all::<16>, create_all::<14>, create_all::<15>, create_all::<17>,
    create_all::<18>, create_all::<19>);
static FACTORY_TABLE: Table<7> = inspectable!(activate);
static CLASS: Class = Class { name: "Windows.Foundation.PropertyValue", kinds: &[(FACTORY, 0), (STATICS, 1)], modern: true, free: keep };
static MAKER: Head = Head::new(&CLASS, [(&raw const FACTORY_TABLE).cast(), (&raw const STATICS_TABLE).cast(), null()]);
pub fn factory() -> u64 {
    MAKER.lend()
}
/// Ein Kästchen ohne Inhalt gibt es nicht zu kaufen, es entsteht immer mit einem Wert.
unsafe extern "system" fn activate(_this: *const Face, result: *mut nt::Word) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(0);
    NOT_AVAILABLE
}
/// Der leere Wert ist kein Objekt.
unsafe extern "system" fn create_empty(_this: *const Face, result: *mut nt::Word) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(0);
    OK
}
unsafe extern "system" fn create<const KIND: usize, T>(_this: *const Face, value: T, result: *mut nt::Word) -> u32 {
    const { assert!(size_of::<T>() == SIZES[KIND]) };
    make(KIND, false, (&raw const value).cast(), 1, result)
}
/// Ein Objekt ist schon eines, es braucht kein Kästchen.
unsafe extern "system" fn create_object(_this: *const Face, object: nt::Word, result: *mut nt::Word) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    hold(client::sign(object));
    result.write(object);
    OK
}
unsafe extern "system" fn create_all<const KIND: usize>(_this: *const Face, count: u32, values: *const u8, result: *mut nt::Word) -> u32 {
    make(KIND, true, values, count as usize, result)
}
