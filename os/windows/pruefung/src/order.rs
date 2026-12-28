// SPDX-License-Identifier: GPL-2.0-or-later
//! In welcher Reihenfolge Texte stehen
use alloc::{format, string::String, vec::Vec};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CompareStringW(locale: u32, flags: u32, one: *const u16, length: i32, other: *const u16, other_length: i32) -> i32;
}
const GERMAN: u32 = 0x407;
fn compare(flags: u32, one: &[u16], other: &[u16]) -> i32 {
    unsafe { CompareStringW(GERMAN, flags, one.as_ptr(), one.len() as i32, other.as_ptr(), other.len() as i32) - 2 }
}

const PAIRS: &[(&str, &str)] = &[("a-b", "ab"), ("a-b", "aa"), ("a-b", "ac"), ("co-op", "coop"), ("co-op", "cop"), ("-a", "a"), ("-a", "b"), ("--", "-"), ("a-", "a"), ("a-", "-a"),
    ("a-b", "a'b"), ("a-b", "A-b"), ("a-b", "Ab"), ("a-B", "ab"), ("it's", "its"), ("it's", "ITS"), ("it's", "it-s"), ("a-bc", "ab-c"), ("a-b-c", "abc"), ("a-b-c", "ab-c"),
    ("a_b", "ab"), ("a.b", "ab"), ("a b", "ab"), ("ä", "b"), ("äb", "ac"), ("äb", "aa"), ("ä", "ae"), ("ß", "ss"), ("ß", "st"), ("ß", "s"), ("ẞ", "SS"), ("Ä", "ä"), ("Äa", "äA"),
    ("aB", "Ab"), ("AB", "ab"), ("aä", "áa"), ("a\u{308}", "ä"), ("æ", "ae"), ("æ", "af"), ("10", "9"), ("a1", "aa"), ("²", "2"), ("½", "1"), ("a\u{ad}b", "ab"), ("a\u{1}b", "ab"),
    ("a\tb", "a b"), ("a\u{200d}b", "ab"), ("a–b", "ab"), ("a’b", "ab"), ("ø", "o"), ("ł", "l"), ("đ", "d"), ("ħ", "h"), ("ŧ", "t"), ("ð", "d"), ("þ", "th"), ("ı", "i"), ("İ", "i"),
    ("α", "z"), ("а", "ω"), ("一", "а"), ("😀", "a"), ("😀", "一"), ("Datei-1", "Datei1"), ("Datei-2", "Datei1"), ("a-ä", "aa"), ("-ä", "-a"), ("résumé", "resume"), ("côte", "coté"),
    ("a-'b", "ab"), ("a-'b", "a'-b"), ("α", "Α"), ("é", "è"), ("e\u{301}", "é"), ("o\u{30b}", "ő"), ("a\0b", "ab"), ("a\0", "a"), ("Datei 10.txt", "Datei 9.txt"), ("über", "uber"),
    ("Übung", "Uhr"), ("Straße", "Strasse"), ("Straße", "Strassen"), ("я", "Б"), ("Б", "б"), ("x²", "x2"), ("", "-"), ("", "a")];

pub fn run() -> String {
    let mut out = String::new();
    for flags in [0, 1, 0x1000] {
        let mut signs: Vec<u16> = (1..0x180).chain([0x20ac, 0x2013, 0x2014, 0x2018, 0x2019, 0x201c, 0x201d, 0x201e, 0x2026, 0x1e9e]).collect();
        signs.sort_by(|one, other| compare(flags, &[*one], &[*other]).cmp(&0).then(one.cmp(other)));
        for part in signs.chunks(16) {
            out += &format!("Zeichen {flags:x}: {part:x?}\n");
        }
    }
    for (one, other) in PAIRS {
        let [first, second] = [one, other].map(|text| text.encode_utf16().collect::<Vec<u16>>());
        out += &format!("{one:?} {other:?}:");
        for flags in [0, 1, 2, 4, 0x10, 0x1000, 0x1001] {
            out += &format!(" {}", compare(flags, &first, &second));
        }
        out += "\n";
    }
    out
}
