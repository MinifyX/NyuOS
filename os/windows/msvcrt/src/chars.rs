// SPDX-License-Identifier: GPL-2.0-or-later
//! Einordnung einzelner Zeichen, Sprache "C".
fn byte(c: i32) -> Option<u8> {
    u8::try_from(c).ok()
}
macro_rules! classes {
    ($($name:ident $wide:ident $test:expr;)*) => {
        $(#[bridge::export]
        pub extern "C" fn $name(c: i32) -> i32 {
            let test: fn(u8) -> bool = $test;
            byte(c).is_some_and(test).into()
        }
        #[bridge::export]
        pub extern "C" fn $wide(c: u16) -> i32 {
            $name(c.into())
        })*
    };
}
classes! {
    isalpha iswalpha |c| c.is_ascii_alphabetic();
    isdigit iswdigit |c| c.is_ascii_digit();
    isalnum iswalnum |c| c.is_ascii_alphanumeric();
    isupper iswupper |c| c.is_ascii_uppercase();
    islower iswlower |c| c.is_ascii_lowercase();
    isspace iswspace |c| matches!(c, 9..=13 | 32);
    ispunct iswpunct |c| c.is_ascii_punctuation();
    isprint iswprint |c| (32..127).contains(&c);
    isgraph iswgraph |c| (33..127).contains(&c);
    iscntrl iswcntrl |c| c.is_ascii_control();
    isxdigit iswxdigit |c| c.is_ascii_hexdigit();
}
#[bridge::export]
pub extern "C" fn tolower(c: i32) -> i32 {
    byte(c).map_or(c, |b| b.to_ascii_lowercase().into())
}
#[bridge::export]
pub extern "C" fn toupper(c: i32) -> i32 {
    byte(c).map_or(c, |b| b.to_ascii_uppercase().into())
}
#[bridge::export]
pub extern "C" fn towlower(c: u16) -> u16 {
    u8::try_from(c).map_or(c, |b| b.to_ascii_lowercase().into())
}
#[bridge::export]
pub extern "C" fn towupper(c: u16) -> u16 {
    u8::try_from(c).map_or(c, |b| b.to_ascii_uppercase().into())
}

/// Nummer der Zeichentabelle und größte Länge eines Zeichens.
#[bridge::export]
pub extern "C" fn ___lc_codepage_func() -> u32 {
    65001
}
#[bridge::export]
pub extern "C" fn ___mb_cur_max_func() -> i32 {
    4
}
#[bridge::export]
pub extern "C" fn _ismbblead(_c: u32) -> i32 {
    0
}

/// `lconv`: zehn Texte, dann einzelne Zeichen mit 127 = keine Angabe.
#[repr(C)]
pub struct Conventions {
    texts: [*const u8; 10],
    numbers: [i8; 8],
    wide: [*const u16; 8],
}
unsafe impl Sync for Conventions {}
static CONVENTIONS: Conventions = Conventions {
    texts: {
        let mut texts = [c"".as_ptr().cast(); 10];
        texts[0] = c".".as_ptr().cast();
        texts
    },
    numbers: [127; 8],
    wide: {
        let mut texts = [(&raw const EMPTY).cast(); 8];
        texts[0] = (&raw const POINT).cast();
        texts
    },
};
static EMPTY: [u16; 1] = [0];
static POINT: [u16; 2] = [b'.' as u16, 0];
#[bridge::export]
pub extern "C" fn localeconv() -> *const Conventions {
    &CONVENTIONS
}
/// Nur die Sprache "C" gibt es.
#[bridge::export]
pub unsafe extern "C" fn setlocale(_kind: i32, name: *const u8) -> *const u8 {
    match base::text::slice(name) {
        b"" | b"C" | b"POSIX" => c"C".as_ptr().cast(),
        _ => core::ptr::null(),
    }
}
