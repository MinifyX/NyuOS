// SPDX-License-Identifier: GPL-2.0-or-later
//! `Windows.Data.Json`: lesen, schreiben und ändern. Was Windows dazu sagt, steht in `json.txt`.
use super::*;

const VALUE: Guid = guid(0xa321_9ecb, 0xf0b3, 0x4dcd, [0xbe, 0xee, 0x19, 0xd4, 0x8c, 0xd3, 0xed, 0x1e]);
const VALUES: Guid = guid(0x5f6b_544a, 0x2f53, 0x48e1, [0x91, 0xa3, 0xf7, 0x8b, 0x50, 0xa6, 0x34, 0x5c]);
const VALUES_2: Guid = guid(0x1d9e_cbe4, 0x3fe8, 0x4335, [0x83, 0x92, 0x93, 0xd8, 0xe3, 0x68, 0x65, 0xf0]);
const OBJECT: Guid = guid(0x064e_24dd, 0x29c2, 0x4f83, [0x9a, 0xc1, 0x9e, 0xe1, 0x15, 0x78, 0xbe, 0xb3]);
const OBJECTS: Guid = guid(0x2289_f159, 0x54de, 0x45d8, [0xab, 0xcc, 0x22, 0x60, 0x3f, 0xa0, 0x66, 0xa0]);
const DEFAULTS: Guid = guid(0xd960_d2a2, 0xb7f0, 0x4f00, [0x8e, 0x44, 0xd8, 0x2c, 0xf4, 0x15, 0xea, 0x13]);
const ARRAY: Guid = guid(0x08c1_ddb6, 0x0cbd, 0x4a9a, [0xb5, 0xd3, 0x2f, 0x85, 0x2d, 0xc3, 0x7e, 0x81]);
const ARRAYS: Guid = guid(0xdb14_34a9, 0xe164, 0x499f, [0x93, 0xe2, 0x8a, 0x8f, 0x49, 0xbb, 0x90, 0xba]);
const ERRORS: Guid = guid(0x4040_30da, 0x87d0, 0x436c, [0x83, 0xab, 0xfc, 0x7b, 0x12, 0xc0, 0xcc, 0x26]);
const MAP: Guid = guid(0xc9d9_a725, 0x786b, 0x5113, [0xb4, 0xb7, 0x9b, 0x61, 0x76, 0x4c, 0x22, 0x0b]);
const PAIRS: Guid = guid(0xdfab_b6e1, 0x0411, 0x5a8f, [0xaa, 0x87, 0x35, 0x4e, 0x71, 0x10, 0xf0, 0x99]);
const LIST: Guid = guid(0xd446_62bc, 0xdce3, 0x59a8, [0x92, 0x72, 0x4b, 0x21, 0x0f, 0x33, 0x90, 0x8b]);
const ITEMS: Guid = guid(0xcb04_92b6, 0x4113, 0x55cf, [0xb2, 0xc5, 0x99, 0xeb, 0x42, 0x8b, 0xa4, 0x93]);
const TEXTUAL: Guid = guid(0x9636_9f54, 0x8eb6, 0x48f0, [0xab, 0xce, 0xc1, 0xb2, 0x11, 0xe6, 0x27, 0xc3]);
const WEAK: Guid = system(0x38);

/// Fragt nach einer anderen Schnittstelle, die es geben muss.
unsafe fn face(object: u64, kind: &Guid) -> u64 {
    let (status, other) = query(object, kind);
    assert!(status == 0, "{status:x}");
    release(other);
    other
}
/// Eine Methode ohne Angaben
unsafe fn plain(object: u64, number: usize) -> u32 {
    bridge::call!((object as usize as *const *const usize).read().add(number).read(); unsafe extern "system" fn(u64) -> u32; object)
}
unsafe fn factory(class: &str, kind: &Guid) -> u64 {
    let (name, mut result) = (string(class), 0);
    let status = RoGetActivationFactory(name, kind, &mut result);
    WindowsDeleteString(name);
    assert!(status == 0, "{class}: {status:x}");
    result
}
/// Der Text eines Werts, oder warum es keinen gibt
unsafe fn written(value: u64) -> String {
    if value == 0 {
        return "nichts".into();
    }
    let mut text = 7;
    let status = call!(face(value, &VALUE), 7; (*mut u64); &mut text);
    if status == 0 { take(text) } else { format!("{status:x}") }
}
/// Dasselbe und gleich freigeben
unsafe fn gone(value: u64) -> String {
    // Mit 7 ging die Frage hinein, dann hat niemand etwas hingeschrieben.
    if value == 7 {
        return "unberührt".into();
    }
    let text = written(value);
    if value != 0 {
        release(value);
    }
    text
}
unsafe fn parse(factory: u64, text: &str) -> (u32, u64) {
    let (name, mut result) = (string(text), 7);
    let status = call!(factory, 6; (u64, *mut u64); name, &mut result);
    WindowsDeleteString(name);
    (status, if status == 0 { result } else { assert!(result == 0 || result == 7); 0 })
}
unsafe fn try_parse(factory: u64, text: &str) -> (u32, u64, u8) {
    let (name, mut result, mut fine) = (string(text), 7, 7u8);
    let status = call!(factory, 7; (u64, *mut u64, *mut u8); name, &mut result, &mut fine);
    WindowsDeleteString(name);
    (status, result, fine)
}
/// Alle fünf Fragen nach dem Inhalt
unsafe fn contents(value: u64) -> String {
    let (mut kind, mut text, mut number, mut truth, mut array, mut object) = (7u32, 7, 7.0f64, 7u8, 7, 7);
    let first = call!(value, 6; (*mut u32); &mut kind);
    let two = call!(value, 8; (*mut u64); &mut text);
    let three = call!(value, 9; (*mut f64); &mut number);
    let four = call!(value, 10; (*mut u8); &mut truth);
    let five = call!(value, 11; (*mut u64); &mut array);
    let six = call!(value, 12; (*mut u64); &mut object);
    let text = if two == 0 { take(text) } else { String::new() };
    let array = if five == 0 { gone(array) } else { format!("{array}") };
    let object = if six == 0 { gone(object) } else { format!("{object}") };
    format!("{first:x} {kind}, {two:x} {text:?}, {three:x} {number:?}, {four:x} {truth}, {five:x} {array}, {six:x} {object}")
}

unsafe fn classes() {
    for class in ["Object", "Array", "Value", "Error"] {
        let name = string(&format!("Windows.Data.Json.Json{class}"));
        let mut made = 7;
        let status = RoActivateInstance(name, &mut made);
        say!("Json{class}: {status:x} {}", if status == 0 { gone(made) } else { format!("{made}") });
        let mut factory = 7;
        let status = RoGetActivationFactory(name, &FACTORY, &mut factory);
        // `JsonError` hat bei Windows eine Schnittstelle mehr, die nirgends beschrieben ist.
        say!("  Fabrik: {status:x} {}", if class == "Error" { String::new() } else { about(factory) });
        say!("  kennt: {:x?}", [OBJECTS, ARRAYS, VALUES, VALUES_2, ERRORS, AGILE, WEAK].map(|kind| knows(factory, &kind)));
        release(factory);
        WindowsDeleteString(name);
    }
    let errors = factory("Windows.Data.Json.JsonError", &ERRORS);
    for code in [0u32, 0x8000_4005, 0x8007_0057, 0x83750001, 0x83750002, 0x83750003, 0x83750004, 0x83750005, 0x83750006, 0x83750007, 0x83750008, 0x83750009, 0x8375000a, 0x8375000b] {
        let mut kind = 7u32;
        let status = call!(errors, 6; (u32, *mut u32); code, &mut kind);
        say!("  Fehler {code:x}: {status:x} {kind}");
    }
    release(errors);
}

const TEXTS: &[&str] = &[
    "", " ", "null", "true", "false", "True", "nul", "nullx", "null null", " \t\r\n true \n", "\u{feff}1", "\u{a0}1", "\u{b}1", "1\0", "//x\n1",
    "0", "-0", "1", "-1", "+1", "01", "-01", "1.", ".5", "-.5", "1.0", "1.50", "0.1", "1e3", "1E+3", "1e-3", "1e", "1e+", "-", "1.e3", "0e0", "0x10", "Infinity", "NaN",
    "1e20", "1e21", "1e22", "123456789012345678901234567890", "1e308", "1e309", "-1e309", "1e-323", "1e-400", "5e-324", "1.7976931348623157e308",
    "0.000001", "0.0000001", "123456.789", "3.141592653589793238462643", "9007199254740993", "4294967296", "0.30000000000000004", "100000000000000000000.5", "1e15", "1e16", "1e17", "123456789012345680",
    "1.1e-5", "0.00012", "1234567890.123", "33.333333333333336", "2.5e-10",
    "\"\"", "\"a\"", "'a'", "\"a", "a", "\"a\"b", "\"\\\"\\\\\\/\\b\\f\\n\\r\\t\"", "\"/\"", "\"\\u0041\\u00e4\\u20AC\"", "\"\\u004\"", "\"\\x\"", "\"\\U0041\"", "\"\\ud83d\\ude00\"", "\"\\ud83d\"", "\"\\ude00a\"", "\"\\u0000\"",
    "\"\t\"", "\"\n\"", "\"\u{1}\"", "\"\u{7f}\"", "\"\u{80}\"", "\"\u{2028}\u{2029}\"", "\"ä€😀\"", "\"<>&'\"", "\"\\u001f\\u0007\"",
    "[]", "[ ]", "[1]", "[1,]", "[,1]", "[,]", "[1 2]", "[1,2", "[1]]", "[", "]", "[ 1 , \"a\" , null , true , [ ] , { } ]", "[1;2]",
    "{}", "{ }", "{\"a\":1}", "{\"a\":1,}", "{,}", "{\"a\"}", "{\"a\":}", "{a:1}", "{'a':1}", "{1:1}", "{\"a\" : 1 , \"b\" : 2}", "{\"a\":1 \"b\":2}", "{\"a\":1", "{", "}", "{\"a\":1}}",
    "{\"b\":1,\"a\":2,\"C\":3,\"B\":4,\"ä\":5,\"\":6,\"10\":7,\"9\":8}", "{\"a\":1,\"a\":2}", "{\"b\":1,\"a\":2,\"b\":3}", "{\"\\u0061\":1}", "{\"a\\nb\":\"c\\nd\"}", "{\"a\":{\"b\":[1,{\"c\":null}]}}",
    "{\"a\":[1,2],\"b\":[}", "[true,fals]", "[\"a\":1]",
];
unsafe fn reading() {
    let (values, objects, arrays) = (factory("Windows.Data.Json.JsonValue", &VALUES), factory("Windows.Data.Json.JsonObject", &OBJECTS), factory("Windows.Data.Json.JsonArray", &ARRAYS));
    for text in TEXTS {
        let (status, value) = parse(values, text);
        let (tried, other, fine) = try_parse(values, text);
        say!("lesen {text:?}: {status:x} {}, {tried:x} {fine} {}", gone(value), gone(other));
    }
    for text in ["", "1", "[1]", "{\"a\":1}", "null", "[", "{", " [ 1 ] ", " { } "] {
        for (what, factory) in [("Objekt", objects), ("Liste", arrays)] {
            let (status, value) = parse(factory, text);
            let (tried, other, fine) = try_parse(factory, text);
            say!("{what} {text:?}: {status:x} {}, {tried:x} {fine} {}", gone(value), gone(other));
        }
    }
    // Wie tief darf es werden?
    let deep = |count: usize, open: &str, middle: &str, close: &str| open.repeat(count) + middle + &close.repeat(count);
    let mut limits = Vec::new();
    for (open, middle, close) in [("[", "", "]"), ("{\"a\":", "1", "}")] {
        let (mut fits, mut fails) = (1, 4096);
        while fails - fits > 1 {
            let count = (fits + fails) / 2;
            let (status, value) = parse(values, &deep(count, open, middle, close));
            if status == 0 {
                release(value);
                fits = count;
            } else {
                fails = count;
            }
        }
        limits.push((fits, parse(values, &deep(fails, open, middle, close)).0));
    }
    say!("tief: {limits:x?}");
    let (tried, other, fine) = try_parse(values, &deep(600, "[", "", "]"));
    say!("  versucht: {tried:x} {fine} {}", gone(other));
    // Von Hand geht es tiefer.
    let mut nested = parse(arrays, "[]").1;
    for _ in 0..1000 {
        let outer = parse(arrays, "[]").1;
        call!(face(outer, &LIST), 13; (u64); face(nested, &VALUE));
        release(nested);
        nested = outer;
    }
    let text = gone(nested);
    say!("  von Hand: {} {}", text.len(), &text[..8]);
    for text in ["0e999", "0.0e-999", "[1e999]", "[1e999,", "{\"a\":[1e999]}"] {
        let (status, value) = parse(values, text);
        let (tried, other, fine) = try_parse(values, text);
        say!("Grenze {text}: {status:x} {}, {tried:x} {fine} {}", gone(value), gone(other));
    }
    // Was jede Art über sich sagt
    for text in ["null", "true", "false", "-2.5", "\"zwei\"", "\"\"", "[1]", "{\"a\":1}"] {
        let value = parse(values, text).1;
        say!("Inhalt {text}: {}", contents(face(value, &VALUE)));
        say!("  {}", about(value));
        say!("  kennt: {:x?}", [VALUE, OBJECT, DEFAULTS, ARRAY, MAP, PAIRS, LIST, ITEMS, TEXTUAL, AGILE, MARSHAL, WEAK].map(|kind| knows(value, &kind)));
        let mut shown = 7;
        let status = call!(face(value, &TEXTUAL), 6; (*mut u64); &mut shown);
        say!("  als Text: {status:x} {:?}", take(shown));
        release(value);
    }
    let (status, value) = parse(objects, "{}");
    say!("leeres Objekt: {status:x} {} {}", about(value), contents(face(value, &VALUE)));
    say!("  kennt: {:x?}", [VALUE, OBJECT, DEFAULTS, ARRAY, MAP, PAIRS, LIST, ITEMS, TEXTUAL, AGILE, MARSHAL, WEAK].map(|kind| knows(value, &kind)));
    release(value);
    let (status, value) = parse(arrays, "[]");
    say!("leere Liste: {status:x} {} {}", about(value), contents(face(value, &VALUE)));
    say!("  kennt: {:x?}", [VALUE, OBJECT, DEFAULTS, ARRAY, MAP, PAIRS, LIST, ITEMS, TEXTUAL, AGILE, MARSHAL, WEAK].map(|kind| knows(value, &kind)));
    release(value);
    say!("ohne Platz: {:x} {:x}", call!(values, 6; (u64, u64); 0, 0), call!(values, 7; (u64, u64, u64); 0, 0, 0));
    RoClearError();
    parse(values, "[1,");
    show("nach falschem Text");
    parse(values, "1e999");
    show("nach falscher Zahl");
    [values, objects, arrays].into_iter().for_each(|one| { release(one); });
}
unsafe fn making() -> [u64; 4] {
    let values = factory("Windows.Data.Json.JsonValue", &VALUES);
    let mut made = 7;
    for truth in [0u8, 1, 2] {
        let status = call!(values, 8; (u8, *mut u64); truth, &mut made);
        say!("Wahrheit {truth}: {status:x} {}", contents(made));
        release(made);
    }
    for number in [0.0, -0.0, 1.0, 0.1, 1e21, 1e-7, 123456789.125, 1.0 / 3.0, 2.0 / 3.0, 1e100, f64::MAX, f64::MIN_POSITIVE, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        made = 7;
        let status = call!(values, 9; (f64, *mut u64); number, &mut made);
        say!("Zahl {number:?}: {status:x} {}", if status == 0 { gone(made) } else { format!("{made}") });
    }
    for text in ["", "a\"b\\c/d\n\u{1}\u{1f}\u{7f}\u{85}\u{2028}😀", "a\0b"] {
        let name = string(text);
        let status = call!(values, 10; (u64, *mut u64); name, &mut made);
        say!("Text {text:?}: {status:x} {}", gone(made));
        WindowsDeleteString(name);
    }
    let one = [values, factory("Windows.Data.Json.JsonValue", &VALUES_2)];
    let status = call!(one[1], 6; (*mut u64); &mut made);
    say!("nichts: {status:x} {}", contents(made));
    release(made);
    let mut result = [0; 4];
    call!(values, 9; (f64, *mut u64); 1.5, &mut result[0]);
    call!(values, 8; (u8, *mut u64); 1, &mut result[1]);
    call!(one[1], 6; (*mut u64); &mut result[2]);
    let name = string("neu");
    call!(values, 10; (u64, *mut u64); name, &mut result[3]);
    WindowsDeleteString(name);
    one.into_iter().for_each(|one| { release(one); });
    result
}
/// Alle Paare, sortiert: Windows zählt sie nach einer eigenen Rechnung auf, NyuOS so, wie sie dazukamen.
unsafe fn pairs(object: u64) -> String {
    let (mut each, mut has, mut all) = (7, 7u8, Vec::new());
    let status = call!(face(object, &PAIRS), 6; (*mut u64); &mut each);
    assert!(status == 0, "{status:x}");
    call!(each, 7; (*mut u8); &mut has);
    while has == 1 {
        let (mut pair, mut key, mut value) = (7, 7, 7);
        assert!(call!(each, 6; (*mut u64); &mut pair) == 0 && call!(pair, 6; (*mut u64); &mut key) == 0 && call!(pair, 7; (*mut u64); &mut value) == 0);
        all.push(format!("{}={} ", take(key), gone(value)));
        release(pair);
        assert!(call!(each, 8; (*mut u8); &mut has) == 0);
    }
    all.sort();
    let (mut pair, mut all) = (7, all.concat());
    all += &format!("| {:x} {pair}", call!(each, 6; (*mut u64); &mut pair));
    all += &format!(" {:x} {has}", call!(each, 8; (*mut u8); &mut has));
    release(each);
    all
}
unsafe fn objects([number, truth, none, text]: [u64; 4]) {
    let objects = factory("Windows.Data.Json.JsonObject", &OBJECTS);
    let object = parse(objects, r#"{"n":2.5,"t":"x","b":true,"z":null,"l":[1,2],"o":{"i":7}}"#).1;
    say!("Paare: {}", pairs(object));
    for name in ["n", "t", "b", "z", "l", "o", "fehlt", "N", ""] {
        let key = string(name);
        let mut line = String::new();
        for number in [6u32, 8, 9] {
            let mut found = 7;
            let status = call!(object, number as usize; (u64, *mut u64); key, &mut found);
            line += &format!("{status:x} {}, ", if status == 0 { gone(found) } else { format!("{found}") });
        }
        let (mut found, mut amount, mut truth) = (7, 7.0f64, 7u8);
        let status = call!(object, 10; (u64, *mut u64); key, &mut found);
        line += &format!("{status:x} {:?}, ", if status == 0 { take(found) } else { format!("{found}") });
        line += &format!("{:x} ", call!(object, 11; (u64, *mut f64); key, &mut amount));
        line += &format!("{amount:?}, {:x} ", call!(object, 12; (u64, *mut u8); key, &mut truth));
        say!("Name {name:?}: {line}{truth}");
        let with = face(object, &DEFAULTS);
        let (preset, mut line) = (string("sonst"), String::new());
        let nested = parse(objects, "{\"sonst\":1}").1;
        for (at, preset) in [(6, number), (7, nested), (7, 0), (6, 0)] {
            let mut found = 7;
            let status = call!(with, at; (u64, u64, *mut u64); key, preset, &mut found);
            line += &format!("{status:x} {}, ", if status == 0 { gone(found) } else { format!("{found}") });
        }
        let mut found = 7;
        let status = call!(with, 8; (u64, u64, *mut u64); key, preset, &mut found);
        line += &format!("{status:x} {:?}, ", if status == 0 { take(found) } else { format!("{found}") });
        let (mut amount, mut truth) = (7.0f64, 7u8);
        line += &format!("{:x} ", call!(with, 10; (u64, f64, *mut f64); key, 9.5, &mut amount));
        line += &format!("{amount:?}, {:x} ", call!(with, 11; (u64, u8, *mut u8); key, 1, &mut truth));
        say!("  sonst: {line}{truth}");
        release(nested);
        WindowsDeleteString(preset);
        let map = face(object, &MAP);
        let (mut found, mut has) = (7, 7u8);
        let status = call!(map, 6; (u64, *mut u64); key, &mut found);
        say!("  Karte: {status:x} {}, {:x} {has}", if status == 0 { gone(found) } else { format!("{found}") }, { call!(map, 8; (u64, *mut u8); key, &mut has) });
        WindowsDeleteString(key);
    }
    let map = face(object, &MAP);
    let mut size = 7u32;
    say!("Anzahl: {:x} ", call!(map, 7; (*mut u32); &mut size));
    say!("  {size}");
    // Ändern: neu, ersetzt, ohne Wert
    for (name, value) in [("a", number), ("a", truth), ("z", text), ("neu", none), ("", number), ("leer", 0)] {
        let (key, mut replaced) = (string(name), 7u8);
        let status = call!(map, 10; (u64, u64, *mut u8); key, value, &mut replaced);
        say!("setzen {name:?}: {status:x} {replaced} {}", written(object));
        let status = call!(object, 7; (u64, u64); key, value);
        say!("  nochmal: {status:x}");
        WindowsDeleteString(key);
    }
    say!("Paare: {}", pairs(object));
    for name in ["a", "a", "fehlt", "b"] {
        let key = string(name);
        say!("weg {name:?}: {:x} {}", call!(map, 11; (u64); key), written(object));
        WindowsDeleteString(key);
    }
    // Ist es jedes Mal dasselbe Objekt, und sieht man Änderungen darin?
    let (key, inner) = (string("o"), string("i"));
    let (mut one, mut two, mut value) = (7, 7, 7);
    call!(object, 8; (u64, *mut u64); key, &mut one);
    call!(object, 8; (u64, *mut u64); key, &mut two);
    call!(map, 6; (u64, *mut u64); key, &mut value);
    say!("gleich: {} {}", face(one, &UNKNOWN) == face(two, &UNKNOWN), face(one, &UNKNOWN) == face(value, &UNKNOWN));
    say!("innen: {:x} {}", call!(one, 7; (u64, u64); inner, truth), written(object));
    // Ein Objekt an zwei Stellen, und in sich selbst
    let twice = string("nochmal");
    let kept = face(one, &VALUE);
    say!("zweimal: {:x} {}", call!(object, 7; (u64, u64); twice, face(one, &VALUE)), written(object));
    call!(one, 7; (u64, u64); inner, text);
    say!("  geändert: {}", written(object));
    for (what, from, number) in [("Karte", map, 6), ("Wert", object, 6), ("Objekt", object, 8)] {
        let mut found = 7;
        call!(from, number; (u64, *mut u64); twice, &mut found);
        say!("  {what}: {} {}", face(found, &UNKNOWN) == face(kept, &UNKNOWN), about(found));
        release(found);
    }
    say!("in sich: {:x}", call!(one, 7; (u64, u64); twice, face(one, &VALUE)));
    call!(face(one, &MAP), 11; (u64); twice);
    [key, inner, twice].into_iter().for_each(|name| { WindowsDeleteString(name); });
    [one, two, value].into_iter().for_each(|one| { release(one); });
    // Eine Ansicht bleibt, wie sie war, oder merkt, dass sich etwas geändert hat.
    let (mut view, mut each) = (7, 7);
    let (gone_key, there, n) = (string("t"), string("o"), string("n"));
    say!("nichts setzen: {:x} {}", call!(object, 7; (u64, u64); gone_key, 0), written(object));
    say!("Ansicht: {:x} ", call!(map, 9; (*mut u64); &mut view));
    let (mut found, mut has) = (7, 7u8);
    say!("  Anzahl: {:x} {size}", call!(view, 7; (*mut u32); &mut size));
    let status = call!(view, 6; (u64, *mut u64); there, &mut found);
    say!("  finden: {status:x} {}", gone(found));
    say!("  gibt es: {:x} {has}", call!(view, 8; (u64, *mut u8); gone_key, &mut has));
    let (mut left, mut right) = (7, 7);
    say!("  teilen: {:x} {} {}", call!(view, 9; (*mut u64, *mut u64); &mut left, &mut right), left != 0, right != 0);
    [left, right].into_iter().filter(|&one| one > 7).for_each(|one| { release(one); });
    // Zählt auch das Ersetzen als Änderung?
    call!(object, 7; (u64, u64); n, truth);
    say!("  ersetzt: {:x} {size}", call!(view, 7; (*mut u32); &mut size));
    release(view);
    call!(map, 9; (*mut u64); &mut view);
    call!(map, 11; (u64); gone_key);
    say!("  nichts entfernt: {:x} {size}", call!(view, 7; (*mut u32); &mut size));
    release(view);
    call!(map, 9; (*mut u64); &mut view);
    [gone_key, there, n].into_iter().for_each(|name| { WindowsDeleteString(name); });
    say!("  {}", about(view));
    call!(face(object, &PAIRS), 6; (*mut u64); &mut each);
    say!("  {}", about(each));
    let mut pair = 7;
    call!(each, 6; (*mut u64); &mut pair);
    say!("  {}", about(pair));
    release(pair);
    let (key, mut replaced, mut found) = (string("später"), 7u8, 7);
    call!(map, 10; (u64, u64, *mut u8); key, number, &mut replaced);
    say!("  danach: {:x} {size}", call!(view, 7; (*mut u32); &mut size));
    say!("  finden: {:x}", call!(view, 6; (u64, *mut u64); key, &mut found));
    if found > 7 {
        release(found);
    }
    say!("  finden: {:x} {replaced}", call!(view, 8; (u64, *mut u8); key, &mut replaced));
    let (mut left, mut right) = (7, 7);
    say!("  teilen: {:x} {left} {right}", call!(view, 9; (*mut u64, *mut u64); &mut left, &mut right));
    [left, right].into_iter().filter(|&one| one > 7).for_each(|one| { release(one); });
    say!("  Stelle: {:x}", call!(each, 6; (*mut u64); &mut pair));
    if pair > 7 {
        release(pair);
    }
    say!("  weiter: {:x} {replaced}", call!(each, 8; (*mut u8); &mut replaced));
    WindowsDeleteString(key);
    [view, each].into_iter().for_each(|one| { release(one); });
    say!("leeren: {:x} {}", plain(map, 12), written(object));
    say!("Paare: {}", pairs(object));
    release(object);
    release(objects);
}
unsafe fn arrays([number, truth, none, text]: [u64; 4]) {
    let arrays = factory("Windows.Data.Json.JsonArray", &ARRAYS);
    let array = parse(arrays, r#"[2.5,"x",true,null,[1],{"i":7}]"#).1;
    let list = face(array, &LIST);
    for at in 0..7u32 {
        let mut line = String::new();
        for number in [6usize, 7] {
            let mut found = 7;
            let status = call!(array, number; (u32, *mut u64); at, &mut found);
            line += &format!("{status:x} {}, ", if status == 0 { gone(found) } else { format!("{found}") });
        }
        let (mut found, mut amount, mut truth) = (7, 7.0f64, 7u8);
        let status = call!(array, 8; (u32, *mut u64); at, &mut found);
        line += &format!("{status:x} {:?}, ", if status == 0 { take(found) } else { format!("{found}") });
        line += &format!("{:x} ", call!(array, 9; (u32, *mut f64); at, &mut amount));
        line += &format!("{amount:?}, {:x} ", call!(array, 10; (u32, *mut u8); at, &mut truth));
        found = 7;
        let status = call!(list, 6; (u32, *mut u64); at, &mut found);
        say!("Stelle {at}: {line}{truth}, {status:x} {}", if status == 0 { gone(found) } else { format!("{found}") });
    }
    let (mut size, mut view, mut each) = (7u32, 7, 7);
    say!("Ansicht: {:x} {}", call!(list, 8; (*mut u64); &mut view), about(view));
    call!(face(array, &ITEMS), 6; (*mut u64); &mut each);
    say!("  {}", about(each));
    let mut found = 7;
    say!("  Anzahl: {:x} {size}", call!(view, 7; (*mut u32); &mut size));
    let status = call!(view, 6; (u32, *mut u64); 1, &mut found);
    say!("  Stelle: {status:x} {}", gone(found));
    let (mut items, mut count) = ([0 as nt::Word; 9], 7u32);
    let status = call!(view, 9; (u32, u32, *mut nt::Word, *mut u32); 4, 9, items.as_mut_ptr(), &mut count);
    say!("  viele: {status:x} {count} {:?}", items.iter().filter(|&&one| one != 0).map(|&one| gone(client::sign(one))).collect::<Vec<_>>());
    for _ in 0..2 {
        let (mut items, mut count) = ([0 as nt::Word; 9], 7u32);
        let status = call!(each, 9; (u32, *mut nt::Word, *mut u32); 4, items.as_mut_ptr(), &mut count);
        say!("  Reihe: {status:x} {count} {:?}", items.iter().filter(|&&one| one != 0).map(|&one| gone(client::sign(one))).collect::<Vec<_>>());
    }
    // Suchen geht nach dem Objekt, nicht nach dem Inhalt.
    call!(list, 6; (u32, *mut u64); 2, &mut found);
    for (what, value) in [("eigenes", found), ("gleiches", truth), ("keins", 0)] {
        let (mut at, mut has) = (7u32, 7u8);
        say!("suchen {what}: {:x} ", call!(list, 9; (u64, *mut u32, *mut u8); value, &mut at, &mut has));
        say!("  {at} {has}");
    }
    release(found);
    for (what, status) in [
        ("anhängen", call!(list, 13; (u64); number)), ("ohne Wert", call!(list, 13; (u64); 0)), ("einfügen", call!(list, 11; (u32, u64); 0, truth)),
        ("am Ende einfügen", call!(list, 11; (u32, u64); 8, none)), ("dahinter", call!(list, 11; (u32, u64); 10, none)), ("setzen", call!(list, 10; (u32, u64); 1, text)),
        ("zu weit setzen", call!(list, 10; (u32, u64); 9, text)), ("weg", call!(list, 12; (u32); 2)), ("zu weit weg", call!(list, 12; (u32); 8)), ("hinten weg", plain(list, 14)),
    ] {
        say!("{what}: {status:x}");
    }
    say!("jetzt: {}", written(array));
    say!("  Ansicht: {:x} {size}", call!(view, 7; (*mut u32); &mut size));
    say!("  Stelle: {:x}", call!(view, 6; (u32, *mut u64); 0, &mut found));
    if found > 7 {
        release(found);
    }
    let mut has = 7u8;
    say!("  Reihe: {:x} {has}", call!(each, 7; (*mut u8); &mut has));
    found = 7;
    say!("  weiter: {:x} {has}", call!(each, 8; (*mut u8); &mut has));
    say!("  Wert: {:x}", call!(each, 6; (*mut u64); &mut found));
    if found > 7 {
        release(found);
    }
    [view, each].into_iter().for_each(|one| { release(one); });
    // Mehrere auf einmal
    for (start, room) in [(0u32, 3u32), (5, 9), (7, 2), (8, 2), (0, 0)] {
        let (mut items, mut count) = ([0 as nt::Word; 9], 7u32);
        let status = call!(list, 16; (u32, u32, *mut nt::Word, *mut u32); start, room, items.as_mut_ptr(), &mut count);
        let line: Vec<_> = items.iter().filter(|&&one| one != 0).map(|&one| gone(client::sign(one))).collect();
        say!("viele {start} {room}: {status:x} {count} {line:?}");
    }
    let items = [number as nt::Word, text as nt::Word];
    say!("alle neu: {:x} {}", call!(list, 17; (u32, *const nt::Word); 2, items.as_ptr()), written(array));
    plain(list, 14); plain(list, 14);
    say!("leer weg: {:x} {}", plain(list, 14), written(array));
    say!("in sich: {:x}", call!(list, 13; (u64); face(array, &VALUE)));
    say!("leeren: {:x} {}", plain(list, 15), written(array));
    call!(face(array, &ITEMS), 6; (*mut u64); &mut each);
    has = 7;
    say!("leere Reihe: {:x}", call!(each, 7; (*mut u8); &mut has));
    say!("  {has} {:x}", call!(each, 6; (*mut u64); &mut found));
    release(each);
    say!("übrig: {}", release(array));
    release(arrays);
}
pub unsafe fn run() {
    classes();
    reading();
    let values = making();
    objects(values);
    arrays(values);
    say!("übrig: {:?}", values.map(|one| release(one)));
    RoClearError();
}
